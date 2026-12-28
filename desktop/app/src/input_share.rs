// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which paired device the PC is controlling (a mirror window the mouse is in,
//! or a remote control session), and the clipboard following along: with
//! `flow_follow_clipboard` on, the PC's clipboard goes to the device when
//! control moves to it. Moving the cursor across a screen edge onto the phone
//! is `pointer_flow` and `pointer_out`, which tell this.

use std::sync::{Mutex, OnceLock};

use nectarlink_core::DeviceId;

use crate::{core_host, settings};

static ACTIVE_REMOTE: OnceLock<Mutex<Option<DeviceId>>> = OnceLock::new();

fn active_slot() -> &'static Mutex<Option<DeviceId>> {
    ACTIVE_REMOTE.get_or_init(|| Mutex::new(None))
}

/// Transitions Flow cursor/keyboard focus from the PC to `peer`.
/// When `flow_follow_clipboard` is enabled (default `true`), pushes the current
/// PC clipboard to `peer`. Returns `true` if clipboard sync was triggered.
pub fn enter_remote(peer: DeviceId) -> bool {
    enter_remote_with_setting(peer, settings::flow_follow_clipboard())
}

/// Transitions Flow cursor/keyboard focus to `peer` with an explicit
/// `follow_clipboard` flag. Returns `true` if clipboard sync was triggered.
pub fn enter_remote_with_setting(peer: DeviceId, follow_clipboard: bool) -> bool {
    let changed = {
        let mut guard = active_slot().lock().unwrap_or_else(|e| e.into_inner());
        let is_new = *guard != Some(peer);
        *guard = Some(peer);
        is_new
    };
    if changed && follow_clipboard {
        if core_host::node().is_some() {
            crate::mirror::sync_clipboard_for_device(peer);
        }
        true
    } else {
        false
    }
}

/// Transitions Flow cursor/keyboard focus back from the remote phone/tablet to the PC.
pub fn leave_remote() -> Option<DeviceId> {
    active_slot().lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Whether the PC controls another device now.
pub fn is_away() -> bool {
    active_slot().lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Clears Flow cursor/keyboard focus only when `peer` is the active remote device.
pub fn leave_remote_for(peer: DeviceId) -> bool {
    let mut guard = active_slot().lock().unwrap_or_else(|e| e.into_inner());
    if *guard == Some(peer) {
        *guard = None;
        true
    } else {
        false
    }
}

/// For tests that move control: it's one for the whole process.
#[cfg(test)]
pub(crate) static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clipboard_follows_control_once_each_time_it_moves() {
        let (peer, other) = (DeviceId([0x42; 32]), DeviceId([0x99; 32]));
        let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let _ = leave_remote();
        assert!(!is_away());
        assert!(enter_remote_with_setting(peer, true));
        assert!(!enter_remote_with_setting(peer, true), "there already");
        assert_eq!(leave_remote(), Some(peer));
        assert!(!enter_remote_with_setting(peer, false), "turned off");

        // Another device leaving doesn't take control from this one.
        assert!(!leave_remote_for(other));
        assert!(leave_remote_for(peer));
        assert!(!leave_remote_for(peer));
    }
}
