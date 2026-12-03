// SPDX-License-Identifier: GPL-3.0-or-later
//! This PC's Wi-Fi and Bluetooth, for phones (#636): Wi-Fi through
//! NetworkManager's `WirelessEnabled` (what `nmcli radio wifi` switches), and
//! Bluetooth through BlueZ's adapter `Powered`. Either is left out when the
//! PC has no such device or the service isn't running.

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

/// Whether `e` means the connection to the bus broke, rather than a service
/// answering with an error or not being there.
fn bus_broke(e: &zbus::Error) -> bool {
    matches!(
        e,
        zbus::Error::InputOutput(_)
            | zbus::Error::Connection(..)
            | zbus::Error::Handshake(_)
            | zbus::Error::Address(_)
    )
}

fn answer<T>(result: zbus::Result<T>) -> Look<T> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if bus_broke(&e) => Err(e),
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

/// BlueZ's first adapter, by path.
fn adapter(conn: &zbus::blocking::Connection) -> Look<OwnedObjectPath> {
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
            *bus = zbus::blocking::Connection::system().ok();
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
        None => None,
    };
    Ok((wifi, bluetooth))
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
        let conn = zbus::blocking::Connection::system().map_err(|e| e.to_string())?;
        if let Some(on) = wifi {
            set_bool(&conn, NM, NM_PATH, NM, "WirelessEnabled", on)?;
        }
        if let Some(on) = bluetooth {
            let path = adapter(&conn).map_err(|e| e.to_string())?.ok_or("no Bluetooth adapter")?;
            set_bool(&conn, BLUEZ, path.as_str(), ADAPTER, "Powered", on)?;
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
        // A PC without the service, adapter or property: an answer, the connection stays.
        assert!(matches!(answer::<()>(Err(zbus::Error::InterfaceNotFound)), Ok(None)));
        assert!(matches!(answer::<()>(Err(zbus::Error::Failure("no such property".into()))), Ok(None)));
        assert!(matches!(answer(Ok(true)), Ok(Some(true))));
    }
}
