// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The count of what's waiting (`app_badge`) on Linux: the number on the
//! launcher entry, which docks and task managers that speak the Unity launcher
//! API show (GNOME's Dash to Dock, KDE Plasma, Unity), and a dot on the tray
//! icon, drawn by Qt (`app_helpers.cpp`).

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

use zbus::Variant;

/// The launcher entry: the desktop file the dock knows NectarLink by.
const APP_URI: &str = "application://nectarlink.desktop";
/// Where the signal comes from; docks listen for the interface, whatever the path.
const PATH: &str = "/com/canonical/unity/launcherentry/1";
const INTERFACE: &str = "com.canonical.Unity.LauncherEntry";

/// What's waiting, as last given.
static COUNT: AtomicU32 = AtomicU32::new(0);
/// The session bus, once connected; held while a signal is sent, which keeps
/// two updates from arriving out of order.
static BUS: Mutex<Option<super::dbus::Connection>> = Mutex::new(None);
static BUS_FAILED: AtomicBool = AtomicBool::new(false);

/// Shows `count` on the launcher entry and the tray icon; nothing for 0.
pub fn set(count: u32) {
    COUNT.store(count, Ordering::Release);
    if cfg!(test) {
        return;
    }
    crate::bridge::native::ffi::linux_tray_set_badge(count > 0);
    // The bus can take a moment to answer: not on the caller's thread.
    let _ = std::thread::Builder::new().name("launcher-badge".into()).spawn(announce);
}

/// Whether something is waiting: the tray icon made later starts with the dot.
pub fn waiting() -> bool {
    COUNT.load(Ordering::Acquire) > 0
}

/// Tells the docks the count, as it is when this runs.
fn announce() {
    if BUS_FAILED.load(Ordering::Acquire) {
        return;
    }
    let mut bus = BUS.lock().unwrap_or_else(|e| e.into_inner());
    if bus.is_none() {
        match super::session_bus() {
            Ok(conn) => *bus = Some(conn),
            Err(e) => {
                // No session bus: no dock to tell either.
                tracing::debug!(error = %e, "no session bus for the launcher badge");
                BUS_FAILED.store(true, Ordering::Release);
                return;
            }
        }
    }
    let Some(conn) = bus.as_ref() else { return };
    let count = COUNT.load(Ordering::Acquire);
    let _ = conn.emit_signal(None::<&str>, PATH, INTERFACE, "Update", &(APP_URI, properties(count)));
}

/// The entry's properties for `count`: the number, shown only above zero.
fn properties(count: u32) -> HashMap<&'static str, Variant<'static>> {
    HashMap::from([("count", Variant::from(i64::from(count))), ("count-visible", Variant::from(count > 0))])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_shows_only_above_zero() {
        let none = properties(0);
        assert_eq!(none["count-visible"], Variant::from(false));
        let some = properties(7);
        assert_eq!(some["count"], Variant::from(7i64));
        assert_eq!(some["count-visible"], Variant::from(true));
    }
}
