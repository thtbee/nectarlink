// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Network changes on macOS, from the system's path monitor
//! (`cpp/mac_system.mm`).

#![allow(unsafe_code)]

use std::sync::OnceLock;

static CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

extern "C" fn changed() {
    if let Some(callback) = CALLBACK.get() {
        callback();
    }
}

/// Calls `callback` when the network changes, until [`stop`]. The first
/// callback given is kept for the app's life.
pub fn watch(callback: impl Fn() + Send + Sync + 'static) {
    if CALLBACK.set(Box::new(callback)).is_ok() {
        // SAFETY: `changed` takes nothing and lives as long as the app.
        unsafe { super::nl_mac_net_watch(changed) };
    }
}

pub fn stop() {
    // SAFETY: no arguments; does nothing without a watch.
    unsafe { super::nl_mac_net_stop() };
}
