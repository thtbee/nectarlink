// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The PC's screen magnifier, stepped from a paired phone (`input.magnifier`,
//! `docs/protocol/remote.md` §3.3) or a Deck tile: the whole screen zoomed in
//! around the pointer, the way a room-sized "zoom the monitor" remote does.
//!
//! - **Windows:** the Magnification API zooms the whole screen in smooth
//!   steps and follows the pointer, so moving the phone's touchpad pans. If
//!   the API can't be used, Windows' own Magnifier is driven with its keys
//!   (Win+Plus, Win+Minus, Win+Esc) instead.
//! - **Linux:** GNOME's magnifier (its `mag-factor` setting) or KDE's Zoom
//!   effect; other desktops don't offer it.
//! - **macOS:** not offered yet.
//!
//! The step sizes, the easing and where the zoomed view sits are worked out
//! here, apart from the platform, and tested.

use nectarlink_core::{DeviceId, MagnifyAction};

/// The zoom levels a step moves between; 1.0 is off.
#[cfg(any(windows, target_os = "linux", test))]
pub const STEPS: &[f32] = &[1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0];

/// The level one step from `current`: up to the next level for `In` (at most
/// the last), down to the one before for `Out` (off at the first), off for
/// `Off`. A level between steps (the user zoomed another way) moves to the
/// nearest step on that side.
#[cfg(any(windows, target_os = "linux", test))]
pub fn next_level(current: f32, action: MagnifyAction) -> f32 {
    let current = if current.is_finite() { current.max(1.0) } else { 1.0 };
    match action {
        MagnifyAction::Off => 1.0,
        MagnifyAction::In => {
            STEPS.iter().copied().find(|s| *s > current + 0.01).unwrap_or(STEPS[STEPS.len() - 1])
        }
        MagnifyAction::Out => STEPS.iter().rev().copied().find(|s| *s < current - 0.01).unwrap_or(1.0),
    }
}

/// A rectangle on the screen, in physical pixels. (Windows zooms by
/// itself; GNOME and KWin place and ease their own view.)
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// The top left of the part of `screen` shown at `level`, with the pointer at
/// `cursor`: the point under the pointer stays where it is on the screen, so
/// zooming happens around it, and moving the pointer to an edge brings that
/// edge into view. Always inside the screen.
#[cfg(any(windows, test))]
pub fn view_origin(level: f32, cursor: (i32, i32), screen: Screen) -> (i32, i32) {
    let level = if level.is_finite() { level.max(1.0) } else { 1.0 };
    let axis = |pointer: i32, start: i32, length: i32| {
        let length = length.max(1);
        let shown = (f64::from(length) / f64::from(level)).round() as i32;
        let pointer = pointer.clamp(start, start + length - 1);
        let origin = f64::from(start) + f64::from(pointer - start) * (1.0 - 1.0 / f64::from(level));
        (origin.round() as i32).clamp(start, start + length - shown.max(1))
    };
    (axis(cursor.0, screen.x, screen.width), axis(cursor.1, screen.y, screen.height))
}

/// The level shown one frame (`frame_ms`) after `shown`, easing towards
/// `target`: quick at first, gentle at the end, and there in about a fifth of
/// a second. Close enough is exactly there, so it settles.
#[cfg(any(windows, test))]
pub fn eased(shown: f32, target: f32, frame_ms: f32) -> f32 {
    const SETTLE_MS: f32 = 60.0;
    let k = 1.0 - (-frame_ms.max(0.0) / SETTLE_MS).exp();
    let next = shown + (target - shown) * k;
    if (target - next).abs() < 0.01 { target } else { next }
}

/// Whether this PC offers the magnifier to phones (`input.magnifier`).
#[cfg(any(windows, target_os = "linux"))]
pub fn is_available() -> bool {
    imp::is_available()
}

/// Takes one step. `Err` with [`nectarlink_core::MAGNIFIER_UNAVAILABLE`] when
/// this PC can't zoom right now, which the phone shows as not available.
pub fn apply(peer: Option<DeviceId>, action: MagnifyAction) -> Result<(), String> {
    #[cfg(windows)]
    return imp::apply(peer, action);
    #[cfg(not(windows))]
    {
        *zoomed_by() = peer;
        imp::apply(action)
    }
}

/// The phone that zoomed last, where the platform doesn't keep track itself.
#[cfg(not(windows))]
fn zoomed_by() -> std::sync::MutexGuard<'static, Option<DeviceId>> {
    static BY: std::sync::Mutex<Option<DeviceId>> = std::sync::Mutex::new(None);
    BY.lock().unwrap_or_else(|e| e.into_inner())
}

/// Puts the screen back to its normal size if `peer` zoomed it: it left, and
/// can't zoom out any more.
pub fn reset_for(peer: DeviceId) {
    #[cfg(windows)]
    imp::reset_for(peer);
    #[cfg(not(windows))]
    if zoomed_by().take_if(|by| *by == peer).is_some() {
        imp::reset();
    }
}

/// Puts the screen back to its normal size, as NectarLink quits.
pub fn reset() {
    imp::reset();
}

#[cfg(windows)]
use crate::platform::magnifier as imp;

#[cfg(target_os = "linux")]
use crate::platform::magnifier as imp;

#[cfg(target_os = "macos")]
mod imp {
    use nectarlink_core::MagnifyAction;

    pub fn apply(_action: MagnifyAction) -> Result<(), String> {
        Err(nectarlink_core::MAGNIFIER_UNAVAILABLE.into())
    }

    pub fn reset() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_up_and_down_and_off_from_anywhere() {
        assert_eq!(next_level(1.0, MagnifyAction::In), 1.5);
        assert_eq!(next_level(1.5, MagnifyAction::In), 2.0);
        assert_eq!(next_level(8.0, MagnifyAction::In), 8.0, "no further than the last step");
        assert_eq!(next_level(2.0, MagnifyAction::Out), 1.5);
        assert_eq!(next_level(1.5, MagnifyAction::Out), 1.0, "the last step out is off");
        assert_eq!(next_level(1.0, MagnifyAction::Out), 1.0);
        assert_eq!(next_level(6.0, MagnifyAction::Off), 1.0);
        // Zoomed some other way: to the nearest step on that side.
        assert_eq!(next_level(2.5, MagnifyAction::In), 3.0);
        assert_eq!(next_level(2.5, MagnifyAction::Out), 2.0);
        assert_eq!(next_level(f32::NAN, MagnifyAction::In), 1.5);
        assert_eq!(next_level(0.2, MagnifyAction::In), 1.5);
    }

    const SCREEN: Screen = Screen { x: 0, y: 0, width: 1920, height: 1080 };

    #[test]
    fn the_view_keeps_the_point_under_the_pointer_still() {
        // At 2x the view is 960 by 540; with the pointer in the middle, so is the view.
        assert_eq!(view_origin(2.0, (960, 540), SCREEN), (480, 270));
        // What the pointer is over (origin + pointer / level) is what it was over before.
        let (x, y) = view_origin(3.0, (300, 900), SCREEN);
        assert!((x as f32 + 300.0 / 3.0 - 300.0).abs() <= 1.0, "{x}");
        assert!((y as f32 + 900.0 / 3.0 - 900.0).abs() <= 1.0, "{y}");
    }

    #[test]
    fn the_pointer_at_an_edge_brings_that_edge_into_view() {
        assert_eq!(view_origin(4.0, (0, 0), SCREEN), (0, 0));
        let (x, y) = view_origin(4.0, (1919, 1079), SCREEN);
        assert!((1920 - 480 - x).abs() <= 1 && (1080 - 270 - y).abs() <= 1, "({x}, {y})");
        // Off the screen (another monitor): held to this one's edge.
        assert_eq!(view_origin(2.0, (5000, -40), SCREEN), (960, 0));
    }

    #[test]
    fn at_normal_size_the_view_is_the_whole_screen() {
        assert_eq!(view_origin(1.0, (700, 300), SCREEN), (0, 0));
        let second = Screen { x: -1280, y: 0, width: 1280, height: 1024 };
        assert_eq!(view_origin(1.0, (-10, 10), second), (-1280, 0));
        assert_eq!(view_origin(2.0, (-640, 512), second), (-960, 256));
        assert_eq!(view_origin(f32::INFINITY, (-640, 512), second), (-1280, 0));
    }

    #[test]
    fn the_zoom_eases_there_and_settles() {
        let mut shown = 1.0;
        let mut frames = 0;
        while shown != 2.0 {
            let next = eased(shown, 2.0, 16.0);
            assert!(next > shown && next <= 2.0, "always towards it, never past");
            shown = next;
            frames += 1;
            assert!(frames < 40, "settles");
        }
        assert!(frames >= 4, "not a jump: {frames} frames");
        // And back down the same way.
        assert!(eased(2.0, 1.0, 16.0) < 2.0);
        assert_eq!(eased(1.0, 1.0, 16.0), 1.0);
    }
}
