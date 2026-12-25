// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS media session integration stubs.

use nectarlink_core::{MediaAction, MediaError, MediaPlayer};

pub fn start(_on_change: impl Fn(Vec<MediaPlayer>) + Send + Sync + 'static) {}

pub fn command(_player: &str, _action: MediaAction, _pos: Option<u64>) -> Result<(), MediaError> {
    Ok(())
}

pub fn pause_for_automation_now(_discard_notification_pause: bool) {}

pub fn pause_for_call_now() {}

pub fn resume_after_call_now() {}

pub const CAN_OPEN_APP: bool = false;

pub fn open_app(_player: &str, _title: &str) -> bool {
    false
}

/// Whether a player plays now, as its session says: not known here, so Play
/// or pause goes by what was last seen.
pub fn is_playing(_player: &str) -> Option<bool> {
    None
}

/// The players that play now: not known here, so Play one at a time goes by
/// what was last seen.
pub fn playing_now() -> Option<Vec<String>> {
    None
}

/// The address of the cover a player shows, when it says one: never here.
pub fn cover_url(_player: &str, _title: &str) -> Option<String> {
    None
}

#[allow(dead_code)]
pub fn says_video(_id: &str) -> bool {
    false
}
