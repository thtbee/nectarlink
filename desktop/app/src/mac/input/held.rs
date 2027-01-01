// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Keys that stay down for a phone (`crate::held_down`). A posted key stays
//! down until its release is posted, by this process or another, and macOS
//! repeats only what a real keyboard sends.

use std::time::{Duration, Instant};

use nectarlink_desktop_logic::held_input::mac_repeats;

use super::*;
use crate::mac_input::{
    FIELD_KEYBOARD_AUTOREPEAT, LET_GO_SHOWS_AFTER, MacKey, held_flags, lets_go_of_fn, media_key, mouse_flags,
    resolve_held, with_own_flags,
};

#[allow(unsafe_code)]
unsafe extern "C" {
    /// `mac_system.mm`: posts a media or volume key, which isn't a key code. Any thread.
    fn nl_mac_media_key(key: i32, down: bool, repeat: bool);
    /// `mac_system.mm`: the user's keyboard settings, -1 for one that isn't set. Any thread.
    fn nl_mac_key_repeat(delay: *mut i64, every: *mut i64);
}

/// The keys phones have down now. Nothing else here presses or lets go of one.
static DOWN: Mutex<Vec<MacKey>> = Mutex::new(Vec::new());

fn down() -> std::sync::MutexGuard<'static, Vec<MacKey>> {
    DOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// The modifiers phones have down, for every other event this app makes.
pub(super) fn flags_held() -> u64 {
    held_flags(&down())
}

/// The modifiers let go of last, and when.
static LET_GO: Mutex<Option<(u64, Instant)>> = Mutex::new(None);

/// Remembers that the modifiers `flags` are being let go of.
pub(super) fn note_let_go(flags: u64) {
    if flags == 0 {
        return;
    }
    let mut last = LET_GO.lock().unwrap_or_else(|e| e.into_inner());
    // Several at once are let go of one after the other.
    let others = last.filter(|(_, at)| at.elapsed() < LET_GO_SHOWS_AFTER).map_or(0, |(flags, _)| flags);
    *last = Some((others | flags, Instant::now()));
}

/// The flags for a mouse event macOS made with `made`.
pub(super) fn flags_for_mouse(made: u64) -> u64 {
    let let_go = *LET_GO.lock().unwrap_or_else(|e| e.into_inner());
    mouse_flags(made, flags_held(), let_go.map(|(flags, at)| (flags, at.elapsed())))
}

/// Whether a phone has the key `code` down.
pub(super) fn is_code_held(code: u16) -> bool {
    down().iter().any(|key| matches!(key, MacKey::Key { code: held, .. } if *held == code))
}

/// A key as it's held: the key code it had on the keyboard layout of that time.
#[derive(Clone, Copy, Debug)]
pub struct HeldKey(MacKey);

/// The key called `name` (`nectarlink_core::held_keys`) on this Mac's keyboard.
pub fn held_key(name: &str) -> Option<HeldKey> {
    resolve_held(name, &layout()).map(HeldKey)
}

impl HeldKey {
    /// For the second copy.
    pub fn code(&self) -> Option<u32> {
        Some(self.0.code())
    }

    pub fn of_code(code: u32) -> Option<Self> {
        MacKey::of_code(code).map(Self)
    }
}

#[allow(unsafe_code)]
fn post(key: MacKey, goes_down: bool, repeat: bool) -> bool {
    let (code, own) = match key {
        // SAFETY: plain values; it makes and posts one event.
        MacKey::Media(key) => unsafe {
            nl_mac_media_key(key, goes_down, repeat);
            return true;
        },
        MacKey::Key { code, flags } => (code, flags),
        // Its own flag is among those held while it's down.
        MacKey::Modifier { code, .. } => (code, 0),
    };
    let around = own | flags_held();
    let after = if goes_down { None } else { lets_go_of_fn(code, around) };
    let strokes = std::iter::once((code, goes_down, with_own_flags(code, around))).chain(after);
    with_event_source(|source| {
        for (code, down, flags) in strokes {
            // SAFETY: `source` is null or a live CGEventSourceRef; the event is null-checked
            // and released.
            unsafe {
                let event = CGEventCreateKeyboardEvent(source, code, down);
                if event.is_null() {
                    return false;
                }
                CGEventSetFlags(event, flags);
                if repeat {
                    CGEventSetIntegerValueField(event, FIELD_KEYBOARD_AUTOREPEAT, 1);
                }
                CGEventPost(HID_EVENT_TAP, event);
                CFRelease(event.cast_const());
            }
        }
        true
    })
}

/// Presses one of the media and volume keys, and lets go of it. False for any other key.
pub(super) fn tap_media_key(name: &str) -> bool {
    let Some(key) = media_key(name).map(MacKey::Media) else { return false };
    if !down().contains(&key) {
        post(key, true, false);
        post(key, false, false);
    }
    true
}

/// Presses `held`, which stays down.
pub fn hold_key(held: &HeldKey) -> bool {
    down().push(held.0);
    post(held.0, true, false)
}

/// Presses `held` once more while it's down, as macOS does for a keyboard's.
pub fn repeat_held_key(held: &HeldKey) {
    post(held.0, true, true);
}

/// Lets go of `held`. Always `true`: macOS doesn't say whether it took it.
pub fn let_go_of_key(held: &HeldKey) -> bool {
    down().retain(|key| *key != held.0);
    if let MacKey::Modifier { flag, .. } = held.0 {
        note_let_go(flag);
    }
    post(held.0, false, false);
    true
}

/// Lets go of a button that another copy of NectarLink pressed.
pub fn release_button_of_another_copy(button: MouseButton) {
    release_button(button);
}

/// Without Accessibility, macOS drops what's posted, releases too.
pub fn held_input_reaches() -> bool {
    accessibility_granted()
}

/// Buttons stay down too when the program that pressed them ends.
pub fn held_buttons_outlive_us() -> bool {
    true
}

/// The user's keyboard settings.
#[allow(unsafe_code)]
pub fn held_key_repeats() -> Option<(Duration, Duration)> {
    let (mut delay, mut every) = (-1i64, -1i64);
    // SAFETY: writes both numbers.
    unsafe { nl_mac_key_repeat(&raw mut delay, &raw mut every) };
    let set = |value: i64| (value >= 0).then_some(value);
    Some(mac_repeats(set(delay), set(every)))
}
