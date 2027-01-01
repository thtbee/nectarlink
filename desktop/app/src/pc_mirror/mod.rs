// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Shares the PC's display with a paired phone over `mirror` / `video` (session 0).
//! Encodes H.264 or HEVC using Media Foundation on Windows and FFmpeg or OpenH264
//! on Linux, and handles remote touch, keyboard, and pointer input.

#[cfg(any(windows, target_os = "linux"))]
mod imp;

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    #![allow(dead_code)]

    use nectarlink_core::{DeviceId, MirrorInput, MirrorStart, NodeEvent};

    pub fn active_peer() -> Option<DeviceId> {
        None
    }

    pub fn is_active() -> bool {
        false
    }

    pub fn is_anothers(_peer: &DeviceId) -> bool {
        false
    }

    pub fn is_camera_active() -> bool {
        false
    }

    pub fn is_watching() -> bool {
        false
    }

    pub fn stop_watching() {}

    pub fn start(_peer: DeviceId, _options: MirrorStart) -> Result<(), String> {
        Ok(())
    }

    pub fn stop_for(_peer: &DeviceId) {}

    pub fn stop_run(_peer: &DeviceId, _run: u64) {}

    pub fn stop_screen_for(_peer: &DeviceId) {}

    pub fn stop_camera_for(_peer: &DeviceId) {}

    pub fn stop_all() {}

    pub fn request_keyframe(_peer: &DeviceId) {}

    pub fn handle_input(_peer: &DeviceId, _session: u32, _input: MirrorInput) {}

    pub fn on_event(_event: &NodeEvent) {}
}

pub use imp::*;

/// Only Linux with Wayland has a system dialog that chooses the screens.
#[cfg(not(target_os = "linux"))]
pub fn screens_choice() -> Option<bool> {
    None
}

#[cfg(not(target_os = "linux"))]
pub fn forget_screens() {}
