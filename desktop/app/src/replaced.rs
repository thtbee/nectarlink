// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A phone whose app was reinstalled is a new device to this PC once it's
//! paired again. The core recognises it and moves its switches and Timeline.
//! What this app keeps by device ID moves here: synced folders, the photo
//! and contacts backups, the settings made for that phone, and the agents kept to it.
//!
//! This runs before anything hears that the old identity was removed, which
//! is when modules let go of what they keep for a device.

use nectarlink_core::{DeviceId, Node};

use crate::{core_host, state::Changes};

/// Moves what's still kept under an identity a phone no longer has. Also run
/// at the start and after missed events, in case the app stopped in between.
pub fn move_kept(node: &Node) {
    let replaced = match node.replaced_devices() {
        Ok(replaced) => replaced,
        Err(e) => {
            tracing::warn!(error = %e, "can't tell which devices were paired again");
            return;
        }
    };
    let moved = replaced.into_iter().filter(|(old, new)| move_one(*old, *new)).count();
    if moved > 0 {
        tracing::info!(moved, "moved what's kept for a phone that was paired again");
        core_host::host().hub.changed(Changes::PREFS | Changes::DEVICES);
        crate::folder_sync::wake_poller();
        // A rule for that phone names its new ID now: the core has to miss that one soon.
        crate::automations::sync_disconnect_waits();
    }
}

fn move_one(old: DeviceId, new: DeviceId) -> bool {
    let data_dir = &core_host::host().data_dir;
    crate::webcam::move_device(old, new);
    crate::phone_mic::move_device(old, new);
    core_host::host().hub.update(|s| s.move_app_senders(old, new));
    let mut moved = crate::photo_backup::move_device(old, new);
    moved |= crate::contacts_backup::move_device(old, new);
    moved |= crate::settings::move_device(data_dir, &old.to_string(), &new.to_string());
    moved |= crate::messages_local::move_device(old, new);
    moved |= crate::calls::move_chosen_sim(old, new);
    moved |= crate::hotspot::move_network(old, new);
    moved |= crate::keymap::move_profiles(old, new);
    moved |= crate::agents::move_device(old, new);
    moved |= crate::iphone_bridge::move_device(old, new);
    moved
}
