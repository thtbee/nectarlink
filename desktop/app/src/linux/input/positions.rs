// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Keys of another PC's keyboard, by where they are on it (#1450): pressed
//! here as key codes, so the desktop's own keyboard layout and input method
//! say what they do.

use super::*;

/// The desktop takes a moment to act on Caps Lock, and to light it.
const LOCK_SETTLES: std::time::Duration = std::time::Duration::from_millis(40);

const KEY_CAPSLOCK: u16 = 58;
const KEY_KPDOT: u16 = 83;

/// Whether a key code can be pressed here: `wtype` and the like, which other
/// input falls back on, only take characters.
pub fn positions_available() -> bool {
    if uinput_writable() {
        return true;
    }
    if has_wayland_display() {
        has_remote_desktop_portal()
    } else {
        has_x11_display() && x11_test_api().is_some()
    }
}

/// The evdev key code at `at` (`key_positions`). The kernel numbers the main
/// part of the keyboard as the scan codes do.
pub(super) fn evdev_key_at(at: u16) -> Option<u16> {
    Some(match at {
        0x01..=0x53 | 0x56 => at,
        0x59 => 117,        // KEY_KPEQUAL
        0x70 => 93,         // KEY_KATAKANAHIRAGANA
        0x71 | 0xF1 => 123, // KEY_HANJA
        0x72 | 0xF2 => 122, // KEY_HANGEUL
        0x73 => 89,         // KEY_RO
        0x79 => 92,         // KEY_HENKAN
        0x7B => 94,         // KEY_MUHENKAN
        0x7D => 124,        // KEY_YEN
        0x7E => 121,        // KEY_KPCOMMA
        0xE035 => 98,       // KEY_KPSLASH
        key_positions::RIGHT_CTRL => 97,
        key_positions::RIGHT_ALT => super::keymap::KEY_RIGHTALT,
        _ => return None,
    })
}

/// Presses `code` with `mods` held, and lets go of all of it.
pub(super) fn press_code(code: u16, mods: &[u16]) {
    if with_uinput(|u| u.key_combo(code, mods)) {
        return;
    }
    let events: Vec<(u16, bool)> = (mods.iter().map(|&m| (m, true)))
        .chain([(code, true), (code, false)])
        .chain(mods.iter().rev().map(|&m| (m, false)))
        .collect();
    let events = without_held(&events);
    // Every release is sent, whatever became of the presses.
    if with_wayland_portal(|p| {
        events.iter().fold(true, |ok, &(key, down)| p.keycode(i32::from(key), down) && ok)
    }) {
        return;
    }
    let pressed = with_xtest(|api, dpy| {
        for &(key, down) in &events {
            // X11 counts its key codes from 8 higher.
            // SAFETY: `dpy` is the open display `with_xtest` holds.
            let _ = unsafe { (api.fake_key)(dpy, c_uint::from(key) + 8, c_int::from(down), 0) };
        }
    });
    if !pressed {
        tracing::warn!("this desktop took none of the other PC's keys");
    }
}

/// Presses the key at `at` with `mods` held, and the right Alt too with
/// `altgr`, as if it were pressed on this PC's own keyboard.
pub fn press_position(at: u16, mods: &[KeyMod], altgr: bool) {
    // The number pad types digits, which its own keys do only with this
    // desktop's Num Lock on.
    if let Some(digit) = key_positions::pad_digit(at) {
        return type_text(&digit.to_string());
    }
    if at == key_positions::PAD_POINT && led_on("numlock") != Some(true) {
        return type_text(".");
    }
    let Some(code) = (if at == key_positions::PAD_POINT { Some(KEY_KPDOT) } else { evdev_key_at(at) }) else {
        return;
    };
    let mut held: Vec<u16> = mods.iter().map(|&m| evdev_key_for_mod(m)).collect();
    if altgr {
        held.push(super::keymap::KEY_RIGHTALT);
    }
    press_code(code, &held);
    if at == key_positions::CAPS_LOCK {
        std::thread::sleep(LOCK_SETTLES);
    }
}

/// Presses a modifier with nothing else, or with one other (`mods`), which
/// switches the language. On its own only Shift, for an input method (Fcitx,
/// IBus): any other might open a menu.
pub fn press_alone(at: u16, mods: &[KeyMod]) {
    if !mods.is_empty() || matches!(at, key_positions::LEFT_SHIFT | key_positions::RIGHT_SHIFT) {
        press_position(at, mods, false);
    }
}

/// Whether Caps Lock is on; `None` when no keyboard here has a light for it.
pub fn caps_lock_on() -> Option<bool> {
    led_on("capslock")
}

/// Turns Caps Lock over.
pub fn press_caps_lock() {
    press_code(KEY_CAPSLOCK, &[]);
    std::thread::sleep(LOCK_SETTLES);
}

/// Whether the light `name` of the PC's keyboards is on: the desktop lights
/// it on all of them, on X11 and Wayland alike.
fn led_on(name: &str) -> Option<bool> {
    lit(std::path::Path::new("/sys/class/leds"), name)
}

pub(super) fn lit(leds: &std::path::Path, name: &str) -> Option<bool> {
    let mut found = None;
    for led in std::fs::read_dir(leds).ok()?.flatten() {
        if led.file_name().to_str().and_then(|n| n.rsplit_once("::")).is_none_or(|(_, kind)| kind != name) {
            continue;
        }
        let Ok(brightness) = std::fs::read_to_string(led.path().join("brightness")) else { continue };
        let on = brightness.trim().parse::<u32>().is_ok_and(|b| b > 0);
        found = Some(on || found == Some(true));
    }
    found
}
