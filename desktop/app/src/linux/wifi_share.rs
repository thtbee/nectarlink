// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Adding a Wi-Fi network another device shared (crate::wifi_share), through
//! NetworkManager on the system bus. Not with `nmcli`: other programs can read a password in
//! a command line. It's saved for this user alone, which NetworkManager allows someone at the
//! PC without asking for an administrator.

use std::collections::HashMap;

use nectarlink_core::{WifiNetwork, WifiSecurity};
use zbus::{OwnedObjectPath, OwnedVariant, Variant};

use super::dbus::Connection;
use crate::wifi_share::{AddError, ReadError, Saved};

const NM: &str = "org.freedesktop.NetworkManager";
const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const WIFI: &str = "802-11-wireless";
const SECURITY: &str = "802-11-wireless-security";
/// `AddConnection2`: keep it after a restart.
const TO_DISK: u32 = 1;

type Settings = HashMap<String, HashMap<String, OwnedVariant>>;

/// This PC's saved networks, to share one: not read here, so the user types it.
pub fn networks() -> Vec<Saved> {
    Vec::new()
}

pub fn read(_network: &Saved, _reason: &str) -> Result<WifiNetwork, ReadError> {
    Err(ReadError::Failed)
}

/// Saves `network`, and gives what [`join`] knows it by.
pub fn add(network: &WifiNetwork) -> Result<String, AddError> {
    let bus = system_bus()?;
    let account = super::phone_unlock::own_account_name().map_err(|_| AddError::NotAllowed)?;
    add_on(&bus, network, &account)
}

/// Whether `network` is here already: `Ok` when it isn't.
pub fn check(ssid: &[u8], security: WifiSecurity) -> Result<(), AddError> {
    check_on(&system_bus()?, ssid, security)
}

fn system_bus() -> Result<Connection, AddError> {
    super::system_bus().map_err(|_| AddError::NotHere)
}

/// Joins a network [`add`] saved, and waits for the end of it.
pub fn join(uuid: &str) -> Result<(), String> {
    const JOIN_WITHIN: std::time::Duration = std::time::Duration::from_secs(60);
    super::wifi::nmcli(&["connection", "up", "uuid", uuid], JOIN_WITHIN)
        .map(drop)
        .ok_or_else(|| "NetworkManager couldn't join it".into())
}

pub fn open_settings() {
    super::doctor::open_network_settings();
}

fn key_mgmt(security: WifiSecurity) -> Option<&'static str> {
    match security {
        WifiSecurity::Psk => Some("wpa-psk"),
        WifiSecurity::Sae => Some("sae"),
        WifiSecurity::Owe => Some("owe"),
        WifiSecurity::Open => None,
    }
}

fn check_on(bus: &Connection, ssid: &[u8], security: WifiSecurity) -> Result<(), AddError> {
    let mut other_security = false;
    for saved in saved_settings(bus)? {
        let text = |group: &str, name: &str| {
            let value = saved.get(group)?.get(name)?.try_clone().ok()?;
            String::try_from(Variant::from(value)).ok()
        };
        let name = saved.get(WIFI).and_then(|wifi| wifi.get("ssid")).and_then(|v| v.try_clone().ok());
        let name = name.and_then(|v| Vec::<u8>::try_from(Variant::from(v)).ok());
        if name.as_deref() != Some(ssid) {
            continue;
        }
        if text(SECURITY, "key-mgmt").as_deref() == key_mgmt(security) {
            return Err(AddError::Exists);
        }
        other_security = true;
    }
    if other_security { Err(AddError::OtherSecurity) } else { Ok(()) }
}

/// Every saved connection's settings. NetworkManager leaves passwords out of them.
fn saved_settings(bus: &Connection) -> Result<Vec<Settings>, AddError> {
    let list = bus
        .call_method(Some(NM), SETTINGS_PATH, Some(SETTINGS), "ListConnections", &())
        .map_err(|_| AddError::NotHere)?;
    let paths: Vec<OwnedObjectPath> = list.body().deserialize().map_err(|_| AddError::NotHere)?;
    let settings = paths.iter().filter_map(|path| {
        let reply = bus.call_method(Some(NM), path.as_str(), Some(CONNECTION), "GetSettings", &()).ok()?;
        reply.body().deserialize().ok()
    });
    Ok(settings.collect())
}

fn add_on(bus: &Connection, network: &WifiNetwork, account: &str) -> Result<String, AddError> {
    check_on(bus, network.ssid(), network.security())?;
    let settings = settings_for(network, account);
    let args: HashMap<&str, Variant<'_>> = HashMap::new();
    let added = bus.call_method(
        Some(NM),
        SETTINGS_PATH,
        Some(SETTINGS),
        "AddConnection2",
        &(settings, TO_DISK, args),
    );
    let reply = added.map_err(|error| {
        // NetworkManager's words may quote a setting, so only its error's name goes on.
        let name = match &error {
            zbus::Error::FDO(error) if matches!(**error, zbus::fdo::Error::AccessDenied(_)) => {
                return AddError::NotAllowed;
            }
            zbus::Error::MethodError(name, ..) => name.as_str().to_owned(),
            _ => "no answer".to_owned(),
        };
        if name.ends_with("PermissionDenied") || name.ends_with("AccessDenied") {
            AddError::NotAllowed
        } else {
            AddError::Failed(name)
        }
    })?;
    let failed = || AddError::Failed("an answer that can't be read".into());
    let (path, _): (OwnedObjectPath, HashMap<String, OwnedVariant>) =
        reply.body().deserialize().map_err(|_| failed())?;
    let reply = bus
        .call_method(Some(NM), path.as_str(), Some(CONNECTION), "GetSettings", &())
        .map_err(|_| failed())?;
    let saved: Settings = reply.body().deserialize().map_err(|_| failed())?;
    let uuid = saved.get("connection").and_then(|c| c.get("uuid")).and_then(|v| v.try_clone().ok());
    uuid.and_then(|v| String::try_from(Variant::from(v)).ok()).ok_or_else(failed)
}

fn settings_for<'a>(
    network: &'a WifiNetwork,
    account: &str,
) -> HashMap<&'static str, HashMap<&'static str, Variant<'a>>> {
    // A colon ends the name in there, and no Linux account has one.
    let only_me = vec![format!("user:{account}:")];
    let connection = HashMap::from([
        ("id", Variant::from(network.shown_name())),
        ("type", Variant::from(WIFI)),
        ("permissions", Variant::from(only_me)),
        // One without a password only when the user picks it: anyone can name theirs the same.
        ("autoconnect", Variant::from(network.security().has_key())),
    ]);
    let wifi = HashMap::from([
        ("ssid", Variant::from(network.ssid().to_vec())),
        ("mode", Variant::from("infrastructure")),
        ("hidden", Variant::from(network.hidden())),
    ]);
    let mut settings = HashMap::from([("connection", connection), (WIFI, wifi)]);
    if let Some(key_mgmt) = key_mgmt(network.security()) {
        let mut security = HashMap::from([("key-mgmt", Variant::from(key_mgmt))]);
        if let Some(key) = network.key() {
            security.insert("psk", Variant::from(key));
        }
        settings.insert(SECURITY, security);
    }
    settings
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// NetworkManager's settings, as far as this asks: one list of saved connections.
    #[derive(Clone, Default)]
    struct Store(Arc<Mutex<Vec<Settings>>>);

    struct FakeSettings(Store, bool);

    #[zbus::interface(name = "org.freedesktop.NetworkManager.Settings")]
    impl FakeSettings {
        fn list_connections(&self) -> Vec<OwnedObjectPath> {
            (0..self.0.0.lock().unwrap().len()).map(path).collect()
        }

        fn add_connection2(
            &self,
            mut settings: Settings,
            flags: u32,
            _args: HashMap<String, OwnedVariant>,
        ) -> zbus::fdo::Result<(OwnedObjectPath, HashMap<String, OwnedVariant>)> {
            if self.1 {
                return Err(zbus::fdo::Error::AccessDenied("not you, correct horse".into()));
            }
            assert_eq!(flags, TO_DISK);
            let uuid = OwnedVariant::try_from(Variant::from("0a1b-2c3d")).unwrap();
            settings.get_mut("connection").unwrap().insert("uuid".into(), uuid);
            let mut store = self.0.0.lock().unwrap();
            store.push(settings);
            Ok((path(store.len() - 1), HashMap::new()))
        }
    }

    struct FakeConnection(Store, usize);

    #[zbus::interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
    impl FakeConnection {
        fn get_settings(&self) -> Settings {
            let store = self.0.0.lock().unwrap();
            let mut settings: Settings = store[self.1]
                .iter()
                .map(|(group, values)| {
                    let copy = values.iter().map(|(k, v)| (k.clone(), v.try_clone().unwrap())).collect();
                    (group.clone(), copy)
                })
                .collect();
            // As the real one does.
            if let Some(security) = settings.get_mut(SECURITY) {
                security.remove("psk");
            }
            settings
        }
    }

    fn path(n: usize) -> OwnedObjectPath {
        OwnedObjectPath::try_from(format!("{SETTINGS_PATH}/{n}")).unwrap()
    }

    fn network(name: &str, security: WifiSecurity) -> WifiNetwork {
        let key = security.has_key().then(|| "correct horse".to_owned().into());
        WifiNetwork::new(name.into(), security, false, key).unwrap()
    }

    fn text(settings: &Settings, group: &str, name: &str) -> Option<String> {
        let value = settings.get(group)?.get(name)?.try_clone().ok()?;
        String::try_from(Variant::from(value)).ok()
    }

    #[test]
    fn a_network_is_saved_once_for_this_user_and_never_over_another() {
        let Some(bus) = crate::platform::test_bus::TestBus::start() else { return };
        let store = Store::default();
        let _nm = bus.open(|b| {
            (0..4).fold(b.name(NM).serve_at(SETTINGS_PATH, FakeSettings(store.clone(), false)), |b, n| {
                b.serve_at(format!("{SETTINGS_PATH}/{n}"), FakeConnection(store.clone(), n))
            })
        });
        let conn = bus.open(|b| b);

        let cafe = network("Cafe", WifiSecurity::Psk);
        assert_eq!(add_on(&conn, &cafe, "bee"), Ok("0a1b-2c3d".to_owned()));
        assert_eq!(add_on(&conn, &cafe, "bee"), Err(AddError::Exists));
        assert_eq!(add_on(&conn, &network("Cafe", WifiSecurity::Open), "bee"), Err(AddError::OtherSecurity));
        assert_eq!(check_on(&conn, b"Other", WifiSecurity::Psk), Ok(()));
        assert!(add_on(&conn, &network("Station", WifiSecurity::Open), "bee").is_ok());

        let store = store.0.lock().unwrap();
        assert_eq!(store.len(), 2, "nothing was written over");
        assert_eq!(text(&store[0], SECURITY, "psk").as_deref(), Some("correct horse"));
        assert_eq!(text(&store[0], SECURITY, "key-mgmt").as_deref(), Some("wpa-psk"));
        let value = |n: usize, name: &str| Variant::from(store[n]["connection"][name].try_clone().unwrap());
        assert_eq!(Vec::<String>::try_from(value(0, "permissions")).unwrap(), ["user:bee:"]);
        assert!(bool::try_from(value(0, "autoconnect")).unwrap());
        assert!(!bool::try_from(value(1, "autoconnect")).unwrap(), "nobody joins an open one by itself");
        assert!(!store[1].contains_key(SECURITY));
    }

    #[test]
    fn a_refusal_and_a_missing_networkmanager_are_told_apart_and_quote_nothing() {
        let Some(bus) = crate::platform::test_bus::TestBus::start() else { return };
        let conn = bus.open(|b| b);
        let cafe = network("Cafe", WifiSecurity::Sae);
        assert_eq!(add_on(&conn, &cafe, "bee"), Err(AddError::NotHere));
        let _nm = bus.open(|b| b.name(NM).serve_at(SETTINGS_PATH, FakeSettings(Store::default(), true)));
        assert_eq!(add_on(&conn, &cafe, "bee"), Err(AddError::NotAllowed));
    }
}
