// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What this PC keeps about a device in files of its own, and drops when the
//! device is unpaired: which apps a phone has says a lot about its owner.

use nectarlink_core::DeviceId;

/// Deletes what's left of `device`, off the caller's thread. Not for one that
/// was paired again under another ID and whose things move along.
pub fn forget(device: DeviceId) {
    nectarlink_core::threads::spawn("device-gone", move || {
        crate::mirror::forget_apps(device);
        crate::media::forget_art(device);
        crate::calls::forget_sim(device);
    });
}
