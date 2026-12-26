// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! This PC's Wi-Fi and Bluetooth, for phones (#636): Wi-Fi through
//! NetworkManager's `WirelessEnabled` (what `nmcli radio wifi` switches), and
//! Bluetooth through BlueZ's adapter `Powered`. Either is left out when the
//! PC has no such device or the service isn't running.
//!
//! Some laptops take the Bluetooth adapter away while rfkill blocks it (the
//! desktop's own Bluetooth switch does that), so BlueZ has none to show.
//! Bluetooth then reads as off rather than missing, and turning it on
//! unblocks it first, so a phone can bring it back.

use std::{collections::HashMap, sync::Mutex};

use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

type ManagedObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

/// The system bus, kept between reads: the radios are read every few seconds
/// while someone can see them. Dropped only when the bus itself fails, so a PC
/// without Wi-Fi or Bluetooth keeps its connection too.
static SYSTEM_BUS: Mutex<Option<zbus::blocking::Connection>> = Mutex::new(None);

/// What a look on the bus found: `Ok(None)` when the answer tells nothing (an
/// error reply, no such service, adapter or property), `Err` only when the
/// connection to the bus broke.
type Look<T> = Result<Option<T>, zbus::Error>;

fn answer<T>(result: zbus::Result<T>) -> Look<T> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if super::dbus_connection_broke(&e) => Err(e),
        Err(_) => Ok(None),
    }
}

/// Whether a network interface here is a Wi-Fi one.
fn has_wifi_device() -> bool {
    std::fs::read_dir("/sys/class/net")
        .map(|dir| {
            dir.flatten().any(|i| i.path().join("wireless").exists() || i.path().join("phy80211").exists())
        })
        .unwrap_or(false)
}

fn get_bool(
    conn: &zbus::blocking::Connection,
    dest: &str,
    path: &str,
    iface: &str,
    name: &str,
) -> Look<bool> {
    let Some(reply) = answer(conn.call_method(Some(dest), path, Some(PROPERTIES), "Get", &(iface, name)))?
    else {
        return Ok(None);
    };
    let value: Option<OwnedValue> = reply.body().deserialize().ok();
    Ok(value.and_then(|value| bool::try_from(value).ok()))
}

fn set_bool(
    conn: &zbus::blocking::Connection,
    dest: &str,
    path: &str,
    iface: &str,
    name: &str,
    on: bool,
) -> Result<(), String> {
    conn.call_method(Some(dest), path, Some(PROPERTIES), "Set", &(iface, name, Value::from(on)))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// BlueZ's first adapter, by path. Asks only a BlueZ that runs: a call would
/// start it, and on a PC without Bluetooth it never comes up, so the bus holds
/// the call for 25 seconds.
fn adapter(conn: &zbus::blocking::Connection) -> Look<OwnedObjectPath> {
    if !super::dbus_name_has_owner(conn, BLUEZ) {
        return Ok(None);
    }
    let Some(reply) = answer(conn.call_method(
        Some(BLUEZ),
        "/",
        Some("org.freedesktop.DBus.ObjectManager"),
        "GetManagedObjects",
        &(),
    ))?
    else {
        return Ok(None);
    };
    let Ok(objects) = reply.body().deserialize::<ManagedObjects>() else { return Ok(None) };
    Ok(objects
        .into_iter()
        .filter(|(_, ifaces)| ifaces.contains_key(ADAPTER))
        .map(|(path, _)| path)
        .min_by(|a, b| a.as_str().cmp(b.as_str())))
}

/// Whether Wi-Fi and Bluetooth are on, each `None` where it can't be told.
pub fn read() -> (Option<bool>, Option<bool>) {
    super::non_tokio(|| {
        let mut bus = SYSTEM_BUS.lock().unwrap_or_else(|e| e.into_inner());
        if bus.is_none() {
            *bus = super::system_bus().ok();
        }
        let Some(conn) = bus.as_ref() else { return (None, None) };
        match read_on(conn) {
            Ok(radios) => radios,
            Err(_) => {
                tracing::debug!("the system bus went away; connecting again on the next read");
                *bus = None;
                (None, None)
            }
        }
    })
}

fn read_on(conn: &zbus::blocking::Connection) -> Result<(Option<bool>, Option<bool>), zbus::Error> {
    let wifi = if has_wifi_device() { get_bool(conn, NM, NM_PATH, NM, "WirelessEnabled")? } else { None };
    let bluetooth = match adapter(conn)? {
        Some(path) => get_bool(conn, BLUEZ, path.as_str(), ADAPTER, "Powered")?,
        None => blocked_bluetooth(&rfkill_switches()),
    };
    Ok((wifi, bluetooth))
}

const RFKILL_SYSFS: &str = "/sys/class/rfkill";
const RFKILL_DEVICE: &str = "/dev/rfkill";
/// `RFKILL_TYPE_BLUETOOTH` and `RFKILL_OP_CHANGE_ALL` (linux/rfkill.h).
const RFKILL_TYPE_BLUETOOTH: u8 = 2;
const RFKILL_OP_CHANGE_ALL: u8 = 3;
/// How long a radio has to turn on or off.
const SWITCH_WITHIN: std::time::Duration = std::time::Duration::from_secs(15);
/// How long an unblocked adapter has to show up in BlueZ.
const ADAPTER_BACK_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

/// One rfkill switch: whether it's a Bluetooth one, and whether software
/// or a hardware switch blocks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Switch {
    bluetooth: bool,
    soft: bool,
    hard: bool,
}

/// Bluetooth when BlueZ has no adapter: off while an rfkill switch blocks
/// it, unknown otherwise (no Bluetooth here, or BlueZ isn't running).
fn blocked_bluetooth(switches: &[Switch]) -> Option<bool> {
    switches.iter().any(|s| s.bluetooth && (s.soft || s.hard)).then_some(false)
}

/// Whether turning Bluetooth on needs it unblocked first, or can't happen
/// because only a hardware switch can unblock it.
fn unblock_needed(switches: &[Switch]) -> Result<bool, String> {
    let bluetooth = || switches.iter().filter(|s| s.bluetooth);
    if bluetooth().next().is_some() && bluetooth().all(|s| s.hard) {
        return Err("Bluetooth is switched off on the PC itself".into());
    }
    Ok(bluetooth().any(|s| s.soft))
}

/// The rfkill switches, from sysfs.
fn rfkill_switches() -> Vec<Switch> {
    let Ok(dir) = std::fs::read_dir(RFKILL_SYSFS) else { return Vec::new() };
    let read = |path: std::path::PathBuf| std::fs::read_to_string(path).unwrap_or_default();
    dir.flatten()
        .map(|entry| {
            let path = entry.path();
            Switch {
                bluetooth: read(path.join("type")).trim() == "bluetooth",
                soft: read(path.join("soft")).trim() == "1",
                hard: read(path.join("hard")).trim() == "1",
            }
        })
        .collect()
}

/// The `rfkill_event` that unblocks every Bluetooth switch: index, type,
/// operation, soft and hard block (the 8-byte first version, which every
/// kernel takes).
fn unblock_event() -> [u8; 8] {
    let mut event = [0u8; 8];
    event[4] = RFKILL_TYPE_BLUETOOTH;
    event[5] = RFKILL_OP_CHANGE_ALL;
    event
}

/// Unblocks Bluetooth through `/dev/rfkill`, which logind lets the signed-in
/// user write (as the desktop's own Bluetooth switch does).
fn unblock_bluetooth() -> Result<(), String> {
    use std::io::Write;
    std::fs::OpenOptions::new()
        .write(true)
        .open(RFKILL_DEVICE)
        .and_then(|mut device| device.write_all(&unblock_event()))
        .map_err(|e| format!("couldn't unblock Bluetooth: {e}"))
}

/// BlueZ's adapter, waiting for it to come back after an unblock.
fn adapter_within(
    conn: &zbus::blocking::Connection,
    wait: std::time::Duration,
) -> Result<Option<OwnedObjectPath>, String> {
    let until = std::time::Instant::now() + wait;
    loop {
        let found = adapter(conn).map_err(|e| e.to_string())?;
        if found.is_some() || std::time::Instant::now() >= until {
            return Ok(found);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Whether this PC has a radio NectarLink can report.
pub fn available() -> bool {
    let (wifi, bluetooth) = read();
    wifi.is_some() || bluetooth.is_some()
}

/// Turns Wi-Fi and/or Bluetooth on or off. NetworkManager and BlueZ decide
/// whether this user may (polkit and BlueZ's D-Bus policy).
pub fn set(wifi: Option<bool>, bluetooth: Option<bool>) -> Result<(), String> {
    super::non_tokio(|| {
        let conn = super::system_bus_within(SWITCH_WITHIN).map_err(|e| e.to_string())?;
        if let Some(on) = wifi {
            set_bool(&conn, NM, NM_PATH, NM, "WirelessEnabled", on)?;
        }
        if let Some(on) = bluetooth {
            let unblocked = on && unblock_needed(&rfkill_switches())?;
            if unblocked {
                unblock_bluetooth()?;
            }
            let wait = if unblocked { ADAPTER_BACK_WITHIN } else { std::time::Duration::ZERO };
            match adapter_within(&conn, wait)? {
                Some(path) => set_bool(&conn, BLUEZ, path.as_str(), ADAPTER, "Powered", on)?,
                // Off already: blocked, with the adapter gone with it.
                None if !on && blocked_bluetooth(&rfkill_switches()).is_some() => {}
                None => return Err("no Bluetooth adapter".into()),
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_broken_bus_drops_the_kept_connection() {
        let broken = zbus::Error::InputOutput(std::sync::Arc::new(std::io::Error::other("closed")));
        assert!(answer::<()>(Err(broken)).is_err());
        assert!(answer::<()>(Err(zbus::Error::Handshake("refused".into()))).is_err());
        // A service that takes too long: the connection itself is fine.
        let slow = std::io::Error::new(std::io::ErrorKind::TimedOut, "timed out");
        assert!(matches!(answer::<()>(Err(slow.into())), Ok(None)));
        // A PC without the service, adapter or property: an answer, the connection stays.
        assert!(matches!(answer::<()>(Err(zbus::Error::InterfaceNotFound)), Ok(None)));
        assert!(matches!(answer::<()>(Err(zbus::Error::Failure("no such property".into()))), Ok(None)));
        assert!(matches!(answer(Ok(true)), Ok(Some(true))));
    }

    #[test]
    fn a_pc_without_bluetooth_isnt_held_up_by_starting_bluez() {
        let Some(bus) = crate::platform::test_bus::TestBus::with_dead_service(BLUEZ) else { return };
        let conn = bus.connect().build().unwrap();
        let started = std::time::Instant::now();
        assert!(adapter(&conn).unwrap().is_none());
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    }

    const WIFI: Switch = Switch { bluetooth: false, soft: true, hard: false };
    const BT_ON: Switch = Switch { bluetooth: true, soft: false, hard: false };
    const BT_SOFT: Switch = Switch { bluetooth: true, soft: true, hard: false };
    const BT_HARD: Switch = Switch { bluetooth: true, soft: false, hard: true };

    #[test]
    fn bluetooth_blocked_with_its_adapter_gone_reads_as_off() {
        // No Bluetooth, or BlueZ not running: left out.
        assert_eq!(blocked_bluetooth(&[]), None);
        assert_eq!(blocked_bluetooth(&[WIFI]), None);
        assert_eq!(blocked_bluetooth(&[BT_ON]), None);
        // Blocked, so a phone can turn it back on.
        assert_eq!(blocked_bluetooth(&[WIFI, BT_SOFT]), Some(false));
        assert_eq!(blocked_bluetooth(&[BT_ON, BT_HARD]), Some(false));
    }

    #[test]
    fn turning_bluetooth_on_unblocks_it_unless_only_the_hardware_can() {
        assert_eq!(unblock_needed(&[]), Ok(false));
        assert_eq!(unblock_needed(&[WIFI]), Ok(false));
        assert_eq!(unblock_needed(&[BT_ON]), Ok(false));
        assert_eq!(unblock_needed(&[BT_SOFT]), Ok(true));
        // A laptop's platform switch and the adapter's own: one soft block is enough to lift.
        assert_eq!(unblock_needed(&[BT_SOFT, BT_HARD]), Ok(true));
        assert!(unblock_needed(&[BT_HARD]).is_err());
    }

    #[test]
    fn the_unblock_event_is_the_kernels_first_layout() {
        // idx 0 (ignored for CHANGE_ALL), type Bluetooth, op CHANGE_ALL, soft 0, hard 0.
        assert_eq!(unblock_event(), [0, 0, 0, 0, 2, 3, 0, 0]);
    }
}
