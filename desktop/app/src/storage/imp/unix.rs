// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn start() {
    platform::storage::start();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn sync() {
    platform::storage::sync();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn on_event(event: &NodeEvent) {
    platform::storage::on_event(event);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn shutdown() {
    platform::storage::shutdown();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn unregister_all() {
    platform::storage::unregister_all();
}

/// Files opened in the phone's folder leave no copy here.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn copies_here() -> (usize, u64) {
    (0, 0)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn free_copies() -> bool {
    true
}
