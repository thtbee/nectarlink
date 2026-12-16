// SPDX-License-Identifier: GPL-3.0-or-later
//! macOS activity detection and synthetic input stubs.

use nectarlink_core::{ButtonAction, KeyMod, MouseButton, SlideAction, TouchAction};

pub fn move_relative(_dx: f32, _dy: f32) {}
/// Not on the Mac yet: it takes no input from another device (D432).
pub fn main_screen_size() -> Option<(i32, i32)> {
    None
}
pub fn move_to_main(_x: f32, _y: f32) {}
#[allow(dead_code)]
pub fn move_absolute(_x: f32, _y: f32) {}
#[allow(dead_code)]
pub fn mirror_touch(_action: TouchAction, _x: f32, _y: f32) {}
pub fn mouse_button(_button: MouseButton, _action: ButtonAction) {}
pub fn release_held_buttons() {}
pub fn scroll(_dx: f32, _dy: f32) {}
pub fn type_text(_text: &str) {}
pub fn press_key(_key: &str, _mods: &[KeyMod]) {}
pub fn slide(_action: SlideAction) {}
/// Not offered on macOS (`input.gestures`), so never called.
pub fn gesture(_gesture: nectarlink_core::TouchGesture) {}
pub fn close_switcher() {}
// This read-only CoreGraphics function accepts value arguments and has no
// pointer or thread preconditions. It does not request Accessibility access.
#[allow(unsafe_code)]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    safe fn CGEventSourceSecondsSinceLastEventType(state_id: i32, event_type: u32) -> f64;
    fn CGEventCreateKeyboardEvent(
        source: *const std::ffi::c_void,
        virtual_key: u16,
        key_down: bool,
    ) -> *mut std::ffi::c_void;
    fn CGEventSetFlags(event: *mut std::ffi::c_void, flags: u64);
    fn CGEventPost(tap: u32, event: *mut std::ffi::c_void);
}

#[allow(unsafe_code)]
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    /// Read-only Accessibility trust check; never opens a permission prompt.
    fn AXIsProcessTrusted() -> u8;
}

#[allow(unsafe_code)]
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: *const std::ffi::c_void);
}

/// Whether macOS Accessibility permission is already granted (without
/// triggering an OS permission dialog).
#[allow(unsafe_code)]
pub fn accessibility_granted() -> bool {
    // SAFETY: read-only system query with no preconditions.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Synthesizes `Cmd+V` into the frontmost macOS app when Accessibility
/// permission is already granted (#1414).
#[allow(unsafe_code)]
pub fn send_cmd_v() -> bool {
    const VK_ANSI_V: u16 = 9;
    const FLAG_COMMAND: u64 = 1 << 20;
    const HID_EVENT_TAP: u32 = 0;

    if !accessibility_granted() {
        return false;
    }
    // SAFETY: CoreGraphics event creation, posting, and release with null-checked pointers.
    unsafe {
        let down = CGEventCreateKeyboardEvent(std::ptr::null(), VK_ANSI_V, true);
        let up = CGEventCreateKeyboardEvent(std::ptr::null(), VK_ANSI_V, false);
        if down.is_null() || up.is_null() {
            if !down.is_null() {
                CFRelease(down.cast());
            }
            if !up.is_null() {
                CFRelease(up.cast());
            }
            return false;
        }
        CGEventSetFlags(down, FLAG_COMMAND);
        CGEventSetFlags(up, FLAG_COMMAND);
        CGEventPost(HID_EVENT_TAP, down);
        CGEventPost(HID_EVENT_TAP, up);
        CFRelease(down.cast());
        CFRelease(up.cast());
        true
    }
}

/// Whether the session received keyboard, mouse or trackpad input recently.
pub fn is_user_active_within_ms(max_idle_ms: u32) -> bool {
    // kCGEventSourceStateCombinedSessionState and kCGAnyInputEventType.
    let idle_secs = CGEventSourceSecondsSinceLastEventType(0, u32::MAX);
    active_within_ms(idle_secs, max_idle_ms)
}

fn active_within_ms(idle_secs: f64, max_idle_ms: u32) -> bool {
    !idle_secs.is_finite() || idle_secs < 0.0 || idle_secs * 1000.0 <= f64::from(max_idle_ms)
}

#[cfg(test)]
mod tests {
    use super::active_within_ms;

    #[test]
    fn activity_window_includes_its_boundary() {
        assert!(active_within_ms(0.0, 0));
        assert!(active_within_ms(29.999, 30_000));
        assert!(active_within_ms(30.0, 30_000));
        assert!(!active_within_ms(30.001, 30_000));
    }

    #[test]
    fn invalid_idle_readings_count_as_activity() {
        for idle in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(active_within_ms(idle, 0));
        }
    }
}
