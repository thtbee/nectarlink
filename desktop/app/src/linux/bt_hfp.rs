// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Paired Bluetooth device inspection and Hands-Free Profile (HFP) call audio
//! routing on Linux via BlueZ (`org.bluez` D-Bus `ObjectManager` with
//! `bluetoothctl` fallback) and PipeWire/PulseAudio (`pactl set-card-profile`).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use zbus::{OwnedObjectPath, OwnedVariant};

use crate::i18n::tr;

const UUID_HFP_AG: &str = "0000111f-0000-1000-8000-00805f9b34fb";
const UUID_HFP_HF: &str = "0000111e-0000-1000-8000-00805f9b34fb";
const UUID_A2DP_SOURCE: &str = "0000110a-0000-1000-8000-00805f9b34fb";

/// How long BlueZ may take to reach a phone; it gives up by itself before that.
const CONNECT_WITHIN: Duration = Duration::from_secs(40);

type ManagedObjectsMap = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BluezEndpoint {
    pub object_path: String,
    pub mac: String,
    pub name: String,
    pub connected: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HfpStatus {
    pub available: bool,
    pub connected: bool,
    pub device_name: String,
    pub detail: String,
}

static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);

fn active_slot() -> &'static Mutex<Option<Active>> {
    &ACTIVE
}

pub(crate) fn is_valid_bt_mac(mac: &str) -> bool {
    !mac.is_empty()
        && !mac.starts_with('-')
        && mac.bytes().all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'-')
}

/// Parses `bluetoothctl devices` / `bluetoothctl devices Paired` output lines
/// of the form `"Device AA:BB:CC:DD:EE:FF Pixel 9 Pro"` into `(mac, name)` pairs.
pub(crate) fn parse_bluetoothctl_devices(output: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for raw_line in output.lines() {
        let line = raw_line.trim();
        let Some(rest) = line.strip_prefix("Device ") else {
            continue;
        };
        let rest = rest.trim();
        let mut parts = rest.splitn(2, char::is_whitespace);
        let Some(mac) = parts.next().map(str::trim).filter(|m| is_valid_bt_mac(m)) else {
            continue;
        };
        let name = parts.next().map(str::trim).unwrap_or_default().to_owned();
        out.push((mac.to_owned(), name));
    }
    out
}

/// Parses `bluetoothctl info <mac>` output to determine whether `Connected: yes`
/// is present.
pub(crate) fn parse_bluetoothctl_connected(info_output: &str) -> bool {
    info_output.lines().any(|line| {
        let trimmed = line.trim();
        trimmed.strip_prefix("Connected:").map(|v| v.trim().eq_ignore_ascii_case("yes")).unwrap_or(false)
    })
}

/// Formats a Bluetooth MAC address (`AA:BB:CC:DD:EE:FF`) into its PipeWire /
/// PulseAudio BlueZ card name (`bluez_card.AA_BB_CC_DD_EE_FF`).
pub(crate) fn bluez_card_name_for_mac(mac: &str) -> String {
    let underscored: String =
        mac.trim().chars().map(|c| if c == ':' || c == '-' { '_' } else { c }).collect();
    format!("bluez_card.{underscored}")
}

/// Selects the paired Bluetooth `(mac, name)` endpoint whose name matches
/// `phone_name` (case-insensitive substring match in either direction).
/// Never falls back to an unrelated device (e.g. a Bluetooth mouse or headset).
pub fn match_endpoint<'a>(
    endpoints: &'a [(String, String)],
    phone_name: Option<&str>,
) -> Option<&'a (String, String)> {
    if endpoints.is_empty() {
        return None;
    }
    let needle = phone_name.map(str::trim).filter(|s| !s.is_empty())?;
    let needle_lower = needle.to_ascii_lowercase();
    endpoints.iter().find(|(_, name)| {
        let hay = name.trim().to_ascii_lowercase();
        !hay.is_empty() && (hay.contains(&needle_lower) || needle_lower.contains(&hay))
    })
}

pub(crate) fn is_phone_capable_bluez_device(paired: bool, uuids: &[String]) -> bool {
    if !paired {
        return false;
    }
    if uuids.is_empty() {
        return true;
    }
    uuids.iter().any(|u| {
        let lower = u.trim().to_ascii_lowercase();
        lower == UUID_HFP_AG || lower == UUID_HFP_HF || lower == UUID_A2DP_SOURCE
    })
}

pub(crate) fn parse_bluez_managed_objects(objects: &ManagedObjectsMap) -> Vec<BluezEndpoint> {
    let mut out = Vec::new();
    for (path, ifaces) in objects {
        let Some(dev) = ifaces.get("org.bluez.Device1") else {
            continue;
        };
        let paired = dev.get("Paired").and_then(|v| bool::try_from(v).ok()).unwrap_or(false);
        let uuids: Vec<String> = dev
            .get("UUIDs")
            .and_then(|v| v.try_clone().ok())
            .and_then(|owned| Vec::<String>::try_from(owned).ok())
            .unwrap_or_default();
        if !is_phone_capable_bluez_device(paired, &uuids) {
            continue;
        }
        let Some(mac) = dev
            .get("Address")
            .and_then(|v| <&str>::try_from(v).ok())
            .map(str::trim)
            .filter(|m| is_valid_bt_mac(m))
        else {
            continue;
        };
        let name = dev
            .get("Alias")
            .and_then(|v| <&str>::try_from(v).ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                dev.get("Name")
                    .and_then(|v| <&str>::try_from(v).ok())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_default()
            .to_owned();
        let connected = dev.get("Connected").and_then(|v| bool::try_from(v).ok()).unwrap_or(false);
        out.push(BluezEndpoint {
            object_path: path.as_str().to_owned(),
            mac: mac.to_owned(),
            name,
            connected,
        });
    }
    out.sort_by(|a, b| a.mac.cmp(&b.mac));
    out
}

fn enumerate_bluez_dbus_devices() -> Option<Vec<BluezEndpoint>> {
    super::non_tokio(|| {
        let conn = super::system_bus().ok()?;
        if !super::dbus_name_has_owner(&conn, "org.bluez") {
            return None;
        }
        let reply = conn
            .call_method(
                Some("org.bluez"),
                "/",
                Some("org.freedesktop.DBus.ObjectManager"),
                "GetManagedObjects",
                &(),
            )
            .ok()?;
        let body = reply.body();
        let objects = body
            .deserialize::<ManagedObjectsMap>()
            .ok()
            .or_else(|| body.deserialize::<(ManagedObjectsMap,)>().ok().map(|(m,)| m))?;
        Some(parse_bluez_managed_objects(&objects))
    })
}

/// Runs `bluetoothctl` with `args`; it waits for a BlueZ that isn't there.
fn bluetoothctl(args: &[&str], within: Duration) -> Option<String> {
    let out = super::run_cmd_timeout("bluetoothctl", args, within)?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

const ASK_WITHIN: Duration = Duration::from_secs(3);

fn enumerate_paired_devices() -> Vec<(String, String)> {
    if let Some(bluez) = enumerate_bluez_dbus_devices()
        && !bluez.is_empty()
    {
        return bluez.into_iter().map(|e| (e.mac, e.name)).collect();
    }
    [&["devices", "Paired"][..], &["devices"]]
        .into_iter()
        .filter_map(|args| bluetoothctl(args, ASK_WITHIN))
        .map(|out| parse_bluetoothctl_devices(&out))
        .find(|devices| !devices.is_empty())
        .unwrap_or_default()
}

fn query_device_connected(mac: &str) -> bool {
    if let Some(bluez) = enumerate_bluez_dbus_devices()
        && let Some(found) = bluez.iter().find(|e| e.mac.eq_ignore_ascii_case(mac))
    {
        return found.connected;
    }
    bluetoothctl(&["info", mac], ASK_WITHIN).is_some_and(|out| parse_bluetoothctl_connected(&out))
}

/// The profiles of the sound card `card` in what `pactl list cards` prints,
/// and the one it's on.
fn card_profiles(list: &str, card: &str) -> (Vec<String>, Option<String>) {
    let mut profiles = Vec::new();
    let mut active = None;
    let (mut ours, mut listing) = (false, false);
    for line in list.lines() {
        let text = line.trim();
        if !line.starts_with(char::is_whitespace) {
            // "Card #51": the next one.
            (ours, listing) = (false, false);
        } else if let Some(name) = text.strip_prefix("Name:") {
            ours = name.trim() == card;
        } else if !ours {
            continue;
        } else if text == "Profiles:" {
            listing = true;
        } else if let Some(profile) = text.strip_prefix("Active Profile:") {
            active = Some(profile.trim().to_owned());
            listing = false;
        } else if listing {
            // "audio-gateway: Audio Gateway (A2DP Source & HSP/HFP AG) (sinks: 1, ...)"
            match text.split_once(": ") {
                Some((profile, _)) => profiles.push(profile.to_owned()),
                None => listing = false,
            }
        }
    }
    (profiles, active)
}

/// The profile that brings a phone's calls here: to its card, the phone is the
/// gateway. PipeWire's name for it first, then PulseAudio's.
fn call_profile(profiles: &[String]) -> Option<&String> {
    ["audio-gateway", "handsfree_audio_gateway", "headset_audio_gateway"]
        .into_iter()
        .find_map(|wanted| profiles.iter().find(|p| *p == wanted))
}

fn pactl(args: &[&str]) -> Option<String> {
    let out = super::run_cmd_timeout("pactl", args, ASK_WITHIN)?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A call's sound brought here: the phone, and the profile its card had.
struct Active {
    mac: String,
    before: String,
}

/// Puts the phone's card on the call profile; false when it has none or the
/// sound server said no. The card shows a moment after the phone connects.
fn take_call_sound(mac: &str) -> bool {
    let card = bluez_card_name_for_mac(mac);
    for _ in 0..10 {
        let (profiles, active) = card_profiles(&pactl(&["list", "cards"]).unwrap_or_default(), &card);
        if let Some(profile) = call_profile(&profiles) {
            let before = active.unwrap_or_else(|| "off".into());
            if before != *profile && pactl(&["set-card-profile", &card, profile]).is_none() {
                return false;
            }
            let mut slot = active_slot().lock().unwrap_or_else(|e| e.into_inner());
            // Connected twice: what it had before the first time counts.
            if slot.as_ref().is_none_or(|a| a.mac != mac) {
                *slot = Some(Active { mac: mac.to_owned(), before });
            }
            return true;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    false
}

pub fn probe_status(phone_name: Option<&str>) -> HfpStatus {
    let endpoints = enumerate_paired_devices();
    if let Some((mac, name)) = match_endpoint(&endpoints, phone_name) {
        let display = if name.trim().is_empty() {
            phone_name.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(mac.as_str()).to_owned()
        } else {
            name.clone()
        };
        let connected = query_device_connected(mac);
        let detail = if connected {
            tr!("CallsPage", "Bluetooth connected (%1).", display)
        } else {
            tr!("CallsPage", "Bluetooth paired with %1 (not currently connected).", display)
        };
        return HfpStatus { available: true, connected, device_name: display, detail };
    }

    HfpStatus {
        available: false,
        connected: false,
        device_name: phone_name.unwrap_or_default().to_string(),
        detail: tr!("CallsPage", "Pair your phone in this PC's Bluetooth settings to hear calls on this PC."),
    }
}

pub fn connect_audio(phone_name: Option<&str>) -> Result<HfpStatus, String> {
    let bluez_devices = enumerate_bluez_dbus_devices().unwrap_or_default();
    let endpoints: Vec<(String, String)> = if !bluez_devices.is_empty() {
        bluez_devices.iter().map(|e| (e.mac.clone(), e.name.clone())).collect()
    } else {
        enumerate_paired_devices()
    };
    let Some((mac, name)) = match_endpoint(&endpoints, phone_name) else {
        return Err(tr!("CallsPage", "No phone is paired with this PC over Bluetooth."));
    };
    let display = if name.trim().is_empty() {
        phone_name.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(mac.as_str()).to_owned()
    } else {
        name.clone()
    };

    let connected_via_dbus = bluez_devices
        .iter()
        .find(|e| e.mac.eq_ignore_ascii_case(mac))
        .and_then(|e| {
            super::non_tokio(|| {
                let conn = super::system_bus_within(CONNECT_WITHIN).ok()?;
                if !super::dbus_name_has_owner(&conn, "org.bluez") {
                    return None;
                }
                conn.call_method(
                    Some("org.bluez"),
                    e.object_path.as_str(),
                    Some("org.bluez.Device1"),
                    "Connect",
                    &(),
                )
                .ok()
            })
        })
        .is_some();
    if !connected_via_dbus {
        let _ = bluetoothctl(&["connect", mac], CONNECT_WITHIN);
    }

    let linked = query_device_connected(mac);
    let connected = linked && take_call_sound(mac);
    let detail = if linked && !connected {
        tr!("CallsPage", "%1 is connected over Bluetooth, but this PC can't play its call audio.", display)
    } else if connected {
        tr!("CallsPage", "Call sound connected over Bluetooth (%1).", display)
    } else {
        tr!("CallsPage", "Bluetooth paired with %1 (not currently connected).", display)
    };
    Ok(HfpStatus { available: true, connected, device_name: display, detail })
}

/// Gives the call's sound back to the phone: its card goes to the profile it
/// had before.
pub fn disconnect_audio() {
    let Some(active) = active_slot().lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    // On the call profile already before (PipeWire turns it on by itself):
    // only turning the card off sends the sound back.
    let was_on = call_profile(std::slice::from_ref(&active.before)).is_some();
    let before = if was_on { "off" } else { &active.before };
    if pactl(&["set-card-profile", &bluez_card_name_for_mac(&active.mac), before]).is_none() {
        tracing::warn!("couldn't give the call's sound back to the phone");
    }
}

/// The microphone that's muted for a call. By its name: another one can be the default by the
/// time it's given back. More than one when that wasn't possible, as it was unplugged.
#[derive(Debug, Default)]
pub struct CallMute(Vec<Muted>);

#[derive(Debug)]
struct Muted {
    name: String,
    /// It was on before.
    was_on: bool,
}

impl CallMute {
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// Mutes this PC's microphone, or turns it on again: the user asked. Whether the sound
    /// server did.
    pub fn set(&mut self, on: bool) -> bool {
        self.set_with(on, &pactl)
    }

    /// The call is over: the microphone is as it was before.
    pub fn give_back(&mut self) {
        self.give_back_with(&pactl);
    }

    fn set_with(&mut self, on: bool, pactl: &dyn Fn(&[&str]) -> Option<String>) -> bool {
        let now = pactl(&["get-default-source"]).map(|name| name.trim().to_owned());
        let Some(now) = now.filter(|name| !name.is_empty() && !name.starts_with('-')) else { return false };
        self.give_back_but(on.then_some(now.as_str()), pactl);
        if !on {
            // Asked for, so it's on, whatever it was before.
            return mute_source(pactl, &now, false);
        }
        if !self.0.iter().any(|muted| muted.name == now) {
            let said = pactl(&["get-source-mute", &now]);
            let was_on = said.and_then(|said| super::audio::parse_pactl_mute(&said)) != Some(true);
            self.0.push(Muted { name: now.clone(), was_on });
        }
        mute_source(pactl, &now, true)
    }

    fn give_back_with(&mut self, pactl: &dyn Fn(&[&str]) -> Option<String>) {
        self.give_back_but(None, pactl);
    }

    fn give_back_but(&mut self, stays: Option<&str>, pactl: &dyn Fn(&[&str]) -> Option<String>) {
        // One that's unplugged is tried again after the next call, and as the app quits.
        self.0.retain(|muted| {
            stays == Some(muted.name.as_str()) || (muted.was_on && !mute_source(pactl, &muted.name, false))
        });
    }
}

fn mute_source(pactl: &dyn Fn(&[&str]) -> Option<String>, name: &str, on: bool) -> bool {
    pactl(&["set-source-mute", name, if on { "1" } else { "0" }]).is_some()
}

pub fn open_bluetooth_settings() {
    let kde: &[(&str, &[&str])] =
        &[("systemsettings", &["kcm_bluetooth"]), ("kcmshell6", &["kcm_bluetooth"])];
    let others: &[(&str, &[&str])] =
        &[("gnome-control-center", &["bluetooth"]), ("blueman-manager", &[]), ("overskride", &[])];
    let programs = if super::desktop_is(&["kde"]) { [kde, others] } else { [others, kde] };
    // It waits a moment to see that one opened.
    std::thread::spawn(move || {
        if !super::shell::open_first(&programs.concat()) {
            tracing::info!("no Bluetooth settings to open on this desktop");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phones_card_goes_on_its_gateway_profile() {
        let pipewire = "\
Card #45
\tName: alsa_card.pci-0000_00_1f.3
\tProfiles:
\t\toff: Off (sinks: 0, sources: 0, priority: 0, available: yes)
\tActive Profile: off
Card #51
\tName: bluez_card.AA_BB_CC_DD_EE_FF
\tDriver: module-bluez5-device.c
\tProfiles:
\t\toff: Off (sinks: 0, sources: 0, priority: 0, available: yes)
\t\taudio-gateway: Audio Gateway (A2DP Source & HSP/HFP AG) (sinks: 1, sources: 1, priority: 256, available: yes)
\tActive Profile: off
\tPorts:
\t\tphone-input: Phone (type: Phone, priority: 0)
";
        let card = bluez_card_name_for_mac("AA:BB:CC:DD:EE:FF");
        let (profiles, active) = card_profiles(pipewire, &card);
        assert_eq!(profiles, ["off", "audio-gateway"]);
        assert_eq!(active.as_deref(), Some("off"));
        assert_eq!(call_profile(&profiles).map(String::as_str), Some("audio-gateway"));

        let pulse = "\
Card #3
\tName: bluez_card.AA_BB_CC_DD_EE_FF
\tProfiles:
\t\ta2dp_source: High Fidelity Capture (A2DP Source) (sinks: 0, sources: 1, priority: 20, available: yes)
\t\thandsfree_audio_gateway: Handsfree Audio Gateway (HFP) (sinks: 1, sources: 1, priority: 20, available: yes)
\t\toff: Off (sinks: 0, sources: 0, priority: 0, available: yes)
\tActive Profile: a2dp_source
";
        let (profiles, active) = card_profiles(pulse, &card);
        assert_eq!(active.as_deref(), Some("a2dp_source"));
        assert_eq!(call_profile(&profiles).map(String::as_str), Some("handsfree_audio_gateway"));
        // Another card, or a headset: nothing for a call from a phone.
        assert_eq!(card_profiles(pulse, "bluez_card.11_22"), (Vec::new(), None));
        assert_eq!(call_profile(&["a2dp-sink".into(), "headset-head-unit".into()]), None);
    }

    #[test]
    fn a_microphone_muted_for_a_call_is_given_back_itself() {
        use std::cell::RefCell;
        // The default microphone, those there are, and which of them are muted.
        let default = RefCell::new("headset");
        let there = RefCell::new(vec!["headset", "laptop"]);
        let muted: RefCell<Vec<String>> = RefCell::new(Vec::new());
        let pactl = |args: &[&str]| -> Option<String> {
            match args {
                ["get-default-source"] => Some(format!("{}\n", default.borrow())),
                [_, name, ..] if !there.borrow().contains(name) => None,
                ["get-source-mute", name] => {
                    let is = muted.borrow().iter().any(|m| m == name);
                    Some(format!("Mute: {}\n", if is { "yes" } else { "no" }))
                }
                ["set-source-mute", name, on] => {
                    muted.borrow_mut().retain(|m| m != name);
                    if *on == "1" {
                        muted.borrow_mut().push((*name).to_owned());
                    }
                    Some(String::new())
                }
                _ => None,
            }
        };
        let now = || muted.borrow().clone();

        // Another one is the default when the call ends.
        let mut call = CallMute::new();
        assert!(call.set_with(true, &pactl));
        assert_eq!(now(), ["headset"]);
        *default.borrow_mut() = "laptop";
        call.give_back_with(&pactl);
        assert!(now().is_empty());

        // Unplugged when it ends: given back later.
        *default.borrow_mut() = "headset";
        assert!(call.set_with(true, &pactl));
        there.borrow_mut().retain(|name| *name != "headset");
        call.give_back_with(&pactl);
        // And the one of the next call beside it.
        *default.borrow_mut() = "laptop";
        assert!(call.set_with(true, &pactl));
        there.borrow_mut().push("headset");
        assert_eq!(now(), ["headset", "laptop"]);
        call.give_back_with(&pactl);
        assert!(now().is_empty());

        *default.borrow_mut() = "headset";
        // The user had it muted before the call: it stays, unless they turn it on in the call.
        assert!(pactl(&["set-source-mute", "headset", "1"]).is_some());
        assert!(call.set_with(true, &pactl));
        call.give_back_with(&pactl);
        assert_eq!(now(), ["headset"]);
        assert!(call.set_with(true, &pactl) && call.set_with(false, &pactl));
        assert!(now().is_empty());
        call.give_back_with(&pactl);
        assert!(now().is_empty());
    }

    #[test]
    fn match_endpoint_prefers_phone_name_case_insensitive() {
        let list = vec![
            ("id-1".to_string(), "Galaxy Buds".to_string()),
            ("id-2".to_string(), "Pixel 9 Pro".to_string()),
        ];
        let matched = match_endpoint(&list, Some("pixel 9")).unwrap();
        assert_eq!(matched.0, "id-2");
    }

    #[test]
    fn match_endpoint_returns_none_when_unmatched_or_missing_name() {
        let list = vec![("id-1".to_string(), "MX Master 3S".to_string())];
        assert!(match_endpoint(&list, Some("Pixel 9 Pro")).is_none());
        assert!(match_endpoint(&list, None).is_none());
        assert!(match_endpoint(&list, Some("   ")).is_none());
    }

    #[test]
    fn bluez_managed_objects_parser_filters_unpaired_and_non_audio_hid_devices() {
        use zbus::{ObjectPath, Str, Variant};

        let mut objects: ManagedObjectsMap = HashMap::new();

        // 1. Paired phone advertising HFP Audio Gateway
        let mut phone_props = HashMap::new();
        phone_props.insert(
            "Address".to_owned(),
            OwnedVariant::try_from(Variant::from(Str::from("AA:BB:CC:DD:EE:FF"))).unwrap(),
        );
        phone_props.insert(
            "Alias".to_owned(),
            OwnedVariant::try_from(Variant::from(Str::from("Pixel 9 Pro"))).unwrap(),
        );
        phone_props.insert("Paired".to_owned(), OwnedVariant::from(true));
        phone_props.insert("Connected".to_owned(), OwnedVariant::from(true));
        let phone_uuids = vec![Str::from(UUID_HFP_AG)];
        phone_props.insert("UUIDs".to_owned(), OwnedVariant::try_from(Variant::from(phone_uuids)).unwrap());
        let mut phone_ifaces = HashMap::new();
        phone_ifaces.insert("org.bluez.Device1".to_owned(), phone_props);
        objects.insert(
            OwnedObjectPath::from(ObjectPath::from_static_str_unchecked(
                "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF",
            )),
            phone_ifaces,
        );

        // 2. Paired BLE mouse advertising only HID over GATT (00001812-...)
        let mut mouse_props = HashMap::new();
        mouse_props.insert(
            "Address".to_owned(),
            OwnedVariant::try_from(Variant::from(Str::from("11:22:33:44:55:66"))).unwrap(),
        );
        mouse_props.insert(
            "Alias".to_owned(),
            OwnedVariant::try_from(Variant::from(Str::from("MX Master 3S"))).unwrap(),
        );
        mouse_props.insert("Paired".to_owned(), OwnedVariant::from(true));
        mouse_props.insert("Connected".to_owned(), OwnedVariant::from(true));
        let mouse_uuids = vec![Str::from("00001812-0000-1000-8000-00805f9b34fb")];
        mouse_props.insert("UUIDs".to_owned(), OwnedVariant::try_from(Variant::from(mouse_uuids)).unwrap());
        let mut mouse_ifaces = HashMap::new();
        mouse_ifaces.insert("org.bluez.Device1".to_owned(), mouse_props);
        objects.insert(
            OwnedObjectPath::from(ObjectPath::from_static_str_unchecked(
                "/org/bluez/hci0/dev_11_22_33_44_55_66",
            )),
            mouse_ifaces,
        );

        let parsed = parse_bluez_managed_objects(&objects);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].mac, "AA:BB:CC:DD:EE:FF");
        assert_eq!(parsed[0].name, "Pixel 9 Pro");
        assert!(parsed[0].connected);
    }

    #[test]
    fn parse_bluetoothctl_devices_extracts_mac_and_name() {
        let sample = "\
Device 11:22:33:44:55:66 Galaxy S24 Ultra
Device AA:BB:CC:DD:EE:FF Pixel 9 Pro
Invalid line
";
        let list = parse_bluetoothctl_devices(sample);
        assert_eq!(
            list,
            vec![
                ("11:22:33:44:55:66".to_string(), "Galaxy S24 Ultra".to_string()),
                ("AA:BB:CC:DD:EE:FF".to_string(), "Pixel 9 Pro".to_string()),
            ]
        );
    }

    #[test]
    fn parse_bluetoothctl_connected_detects_connection_state() {
        let connected_info = "\
Device AA:BB:CC:DD:EE:FF (public)
\tName: Pixel 9 Pro
\tPaired: yes
\tConnected: yes
";
        let disconnected_info = "\
Device AA:BB:CC:DD:EE:FF (public)
\tPaired: yes
\tConnected: no
";
        assert!(parse_bluetoothctl_connected(connected_info));
        assert!(!parse_bluetoothctl_connected(disconnected_info));
    }

    #[test]
    fn bluez_card_name_for_mac_replaces_colons_with_underscores() {
        assert_eq!(bluez_card_name_for_mac("AA:BB:CC:DD:EE:FF"), "bluez_card.AA_BB_CC_DD_EE_FF");
    }
}
