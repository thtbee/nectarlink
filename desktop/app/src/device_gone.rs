// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What this PC keeps about a device, and drops when the device is unpaired, from
//! here, from the device or by a command: which apps a phone has says a lot about
//! its owner. Backups, synced folders, rules and key mapping profiles stay.

use nectarlink_core::DeviceId;

use crate::{core_host, state::Changes};

/// Deletes what's left of `device`, off the caller's thread. Not for one that
/// was paired again under another ID and whose things move along.
pub fn forget(device: DeviceId) {
    nectarlink_core::threads::spawn("device-gone", move || {
        crate::mirror::forget_apps(device);
        crate::media::forget_art(device);
        crate::calls::forget_sim(device);
        if crate::hotspot::network_for(device).is_some() {
            crate::hotspot::set_network(device, None);
        }
        let host = core_host::host();
        if crate::settings::forget_device(&host.data_dir, &device.to_string()) {
            host.hub.changed(Changes::PREFS | Changes::DEVICES);
        }
    });
}
