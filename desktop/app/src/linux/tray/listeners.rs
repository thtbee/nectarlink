// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Returns true when an `org.freedesktop.portal.Settings.SettingChanged`
/// signal (`namespace`, `key`) affects desktop appearance (`"color-scheme"`,
/// `"contrast"`, or `"accent-color"`).
pub fn is_portal_appearance_setting(namespace: &str, key: &str) -> bool {
    match (namespace.trim(), key.trim()) {
        ("org.freedesktop.appearance", key) => {
            matches!(key, "color-scheme" | "contrast" | "accent-color" | "reduced-motion")
        }
        // Animations turned off on GNOME, or KDE's animation speed (#1605).
        ("org.gnome.desktop.interface", "enable-animations") => true,
        ("org.kde.kdeglobals.KDE", "AnimationDurationFactor") => true,
        _ => false,
    }
}

pub(super) fn spawn_login1_sleep_listener(stop: Arc<AtomicBool>, handler: Arc<SharedHandler>) {
    let _ = std::thread::Builder::new().name("tray-login1-monitor".into()).spawn(move || {
        let Ok(conn) = crate::platform::system_bus() else { return };
        let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(&conn) else { return };
        for member in ["PrepareForSleep", "PrepareForShutdown"] {
            let Ok(rule) = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .sender("org.freedesktop.login1")
                .and_then(|b| b.interface("org.freedesktop.login1.Manager"))
                .and_then(|b| b.member(member))
                .map(|b| b.build())
            else {
                return;
            };
            if dbus.add_match_rule(rule).is_err() {
                return;
            }
        }
        let mut login1 = super::DbusNameOwner::new("org.freedesktop.login1");
        for msg in zbus::blocking::MessageIterator::from(&conn) {
            if stop.load(Ordering::Acquire) {
                break;
            }
            let Ok(msg) = msg else { break };
            let hdr = msg.header();
            if hdr.interface().map(|i| i.as_str()) != Some("org.freedesktop.login1.Manager")
                || !login1.sent(&conn, &msg)
            {
                continue;
            }
            // Whether it's about to happen, or over (called off, for a shutdown).
            let Ok(ahead) = msg.body().deserialize::<bool>() else { continue };
            match (hdr.member().map(|m| m.as_str()), ahead) {
                (Some("PrepareForSleep"), false) => handler.emit(TrayEvent::Resumed),
                // The desktop often goes before the app is asked to quit, and takes it along.
                (Some("PrepareForShutdown"), true) => crate::session_end::ending(),
                (Some("PrepareForShutdown"), false) => crate::session_end::called_off(),
                _ => {}
            }
        }
    });
}

pub(super) fn spawn_portal_appearance_listener(stop: Arc<AtomicBool>, handler: Arc<SharedHandler>) {
    let _ = std::thread::Builder::new().name("tray-portal-monitor".into()).spawn(move || {
        let Ok(conn) = crate::platform::session_bus() else { return };
        let Ok(rule) = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.portal.Desktop")
            .and_then(|b| b.interface("org.freedesktop.portal.Settings"))
            .and_then(|b| b.member("SettingChanged"))
            .map(|b| b.build())
        else {
            return;
        };
        let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(&conn) else { return };
        if dbus.add_match_rule(rule).is_err() {
            return;
        }
        let mut portal = super::DbusNameOwner::new("org.freedesktop.portal.Desktop");
        for msg in zbus::blocking::MessageIterator::from(&conn) {
            if stop.load(Ordering::Acquire) {
                break;
            }
            let Ok(msg) = msg else { break };
            let hdr = msg.header();
            if hdr.interface().map(|i| i.as_str()) == Some("org.freedesktop.portal.Settings")
                && hdr.member().map(|m| m.as_str()) == Some("SettingChanged")
                && portal.sent(&conn, &msg)
                && let Ok((namespace, key, _val)) =
                    msg.body().deserialize::<(String, String, zbus::zvariant::OwnedValue)>()
                && is_portal_appearance_setting(&namespace, &key)
            {
                crate::platform::forget_gsettings();
                handler.emit(TrayEvent::AppearanceChanged);
            }
        }
    });
}
