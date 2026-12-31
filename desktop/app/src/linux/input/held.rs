// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Keys that stay down for a phone (`crate::held_down`). The desktop repeats
//! them itself, as it does for a keyboard's.
//!
//! When this process ends, the kernel takes away its `/dev/uinput` keyboard and
//! the desktop closes its portal session, each with every key up. An X server
//! keeps what XTest pressed, so only there the second copy is needed.

use std::sync::Weak;

use nectarlink_desktop_logic::held_input::us_key;

use super::*;

/// The key codes phones have down now. Nothing else here presses or lets go of one.
static DOWN: Mutex<Vec<u16>> = Mutex::new(Vec::new());

fn down() -> std::sync::MutexGuard<'static, Vec<u16>> {
    DOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether a phone has the key `code` down.
pub(super) fn is_held(code: u16) -> bool {
    down().contains(&code)
}

/// `events` without those of keys phones have down: Ctrl of a shortcut mustn't let
/// go of the Ctrl a phone holds, which does for the shortcut too.
pub(super) fn without_held(events: &[(u16, bool)]) -> Vec<(u16, bool)> {
    let down = down();
    events.iter().filter(|(code, _)| !down.contains(code)).copied().collect()
}

/// What pressed a key, which has to let go of it too.
#[derive(Clone)]
enum Way {
    Uinput,
    Portal(Weak<RemoteDesktopPortal>),
    XTest,
}

/// A key as it's held: the code it had on the keyboard layout of that time.
#[derive(Clone)]
pub struct HeldKey {
    code: u16,
    /// Shift and AltGr that a sign needs here. Down only for the moment it's
    /// pressed, so other keys don't get them.
    around: Vec<u16>,
    way: Way,
}

/// The key called `name` (`nectarlink_core::held_keys`) on this desktop's keyboard.
pub fn held_key(name: &str) -> Option<HeldKey> {
    let (code, around) = key_and_mods(name)?;
    let way = if with_uinput(|_| true) {
        Way::Uinput
    } else if has_wayland_display() {
        // It may ask the user first: then this key isn't held.
        let Standalone::Open(portal) = super::non_tokio(standalone_portal) else { return None };
        Way::Portal(Arc::downgrade(&portal))
    } else if with_xtest(|_, _| {}) {
        Way::XTest
    } else {
        return None;
    };
    Some(HeldKey { code, around, way })
}

/// The key code of `name`, and the modifiers a sign takes on this layout.
pub(super) fn key_and_mods(name: &str) -> Option<(u16, Vec<u16>)> {
    match name {
        "ctrl" => return Some((KEY_LEFTCTRL, Vec::new())),
        "alt" => return Some((KEY_LEFTALT, Vec::new())),
        "shift" => return Some((KEY_LEFTSHIFT, Vec::new())),
        _ => {}
    }
    let mut chars = name.chars();
    let (Some(ch), None) = (chars.next(), chars.next()) else {
        return match resolve_key(name)? {
            (sym, []) => evdev_key_for_sym(&sym).map(|code| (code, Vec::new())),
            // A shortcut, not a key.
            _ => None,
        };
    };
    let Some(layout) = keymap::current() else {
        // Which layout is in use isn't known: an X server says where the key is.
        return x11_key(ch).map(|code| (code, Vec::new()));
    };
    on_layout(ch, layout.press_for(ch))
}

/// The key for `ch`, which the layout types with `press`. A digit's key is the one
/// it's printed on, whatever that types alone. A layout without `ch` (Russian, for a
/// letter) gets the key in its place on a US keyboard, which shortcuts go by.
fn on_layout(ch: char, press: Option<keymap::KeyPress>) -> Option<(u16, Vec<u16>)> {
    match press {
        Some(press) if ch.is_ascii_alphanumeric() => Some((press.code, Vec::new())),
        Some(press) => Some((press.code, press_mods(&press))),
        None => us_key(ch).map(|code| (code, Vec::new())),
    }
}

fn x11_key(ch: char) -> Option<u16> {
    if has_wayland_display() {
        return None;
    }
    let mut code = 0;
    with_xtest(|api, dpy| {
        // SAFETY: `dpy` is the open display `with_xtest` holds.
        code = unsafe { (api.keysym_to_keycode)(dpy, c_ulong::from(char_to_x11_keysym(ch))) };
    });
    u16::from(code).checked_sub(8).filter(|code| *code > 0)
}

impl HeldKey {
    /// For the second copy, where it's needed.
    pub fn code(&self) -> Option<u32> {
        matches!(self.way, Way::XTest).then(|| u32::from(self.code))
    }

    pub fn of_code(code: u32) -> Option<Self> {
        let code = u16::try_from(code).ok().filter(|code| *code > 0)?;
        Some(Self { code, around: Vec::new(), way: Way::XTest })
    }

    fn send(&self, events: &[(u16, bool)]) -> bool {
        match &self.way {
            Way::Uinput => with_uinput(|u| {
                events
                    .iter()
                    .fold(true, |ok, &(code, down)| u.emit(EV_KEY, code, i32::from(down)) && u.syn() && ok)
            }),
            // Never another session: it might ask the user, and what the old one had
            // down went up as it closed.
            Way::Portal(portal) => portal.upgrade().is_some_and(|portal| {
                super::non_tokio(|| {
                    let sent = events
                        .iter()
                        .fold(true, |ok, &(code, down)| portal.keycode(i32::from(code), down) && ok);
                    if !sent {
                        end_session(&portal);
                    }
                    sent
                })
            }),
            Way::XTest => {
                let mut sent = true;
                with_xtest(|api, dpy| {
                    for &(code, down) in events {
                        // X11 counts its key codes from 8 higher.
                        // SAFETY: `dpy` is the open display `with_xtest` holds.
                        sent &=
                            unsafe { (api.fake_key)(dpy, c_uint::from(code) + 8, c_int::from(down), 0) != 0 };
                    }
                }) && sent
            }
        }
    }
}

/// Presses `held`, which stays down.
pub fn hold_key(held: &HeldKey) -> bool {
    let around: Vec<u16> = held.around.iter().copied().filter(|&code| !is_held(code)).collect();
    let events: Vec<(u16, bool)> = (around.iter().map(|&code| (code, true)))
        .chain([(held.code, true)])
        .chain(around.iter().rev().map(|&code| (code, false)))
        .collect();
    down().push(held.code);
    held.send(&events)
}

/// The desktop repeats it.
pub fn repeat_held_key(_held: &HeldKey) {}

/// Lets go of `held`. Always `true`: once a way to send it is gone, so is what it held.
pub fn let_go_of_key(held: &HeldKey) -> bool {
    // First, so that a shortcut in between lets go of its own Ctrl.
    down().retain(|code| *code != held.code);
    held.send(&[(held.code, false)]);
    true
}

/// Lets go of a button that another copy of NectarLink pressed.
pub fn release_button_of_another_copy(button: MouseButton) {
    release_button(button);
}

/// Input goes to whatever is in front here, the lock screen too, and so does a release.
pub fn held_input_reaches() -> bool {
    true
}

/// Only XTest's buttons stay down when the program that pressed them ends.
pub fn held_buttons_outlive_us() -> bool {
    !has_wayland_display() && !with_uinput(|_| true)
}

/// The desktop repeats a key that's down, at the user's own rate.
pub fn held_key_repeats() -> Option<(std::time::Duration, std::time::Duration)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_leaves_a_held_ctrl_alone() {
        // Codes no other test presses, as the list is one for the process.
        let (held, other) = (240, 241);
        let events = [(held, true), (other, true), (other, false), (held, false)];
        assert_eq!(without_held(&events), events);
        down().push(held);
        assert_eq!(without_held(&events), [(other, true), (other, false)]);
        down().retain(|code| *code != held);
    }

    #[test]
    fn a_letter_is_that_letter_and_a_sign_takes_what_it_needs() {
        let press = |code, shift, altgr| Some(keymap::KeyPress { code, shift, altgr });
        // A on a French keyboard, and its 1, which types & alone.
        assert_eq!(on_layout('a', press(16, false, false)), Some((16, vec![])));
        assert_eq!(on_layout('1', press(2, true, false)), Some((2, vec![])));
        // / and [ on a German one.
        assert_eq!(on_layout('/', press(8, true, false)), Some((8, vec![KEY_LEFTSHIFT])));
        assert_eq!(on_layout('[', press(9, false, true)), Some((9, vec![keymap::KEY_RIGHTALT])));
        // A Russian one has no W: the key in its place.
        assert_eq!(on_layout('w', None), Some((17, vec![])));
    }

    #[test]
    fn every_named_key_has_a_code() {
        use nectarlink_core::remote_keys;
        for name in
            remote_keys::NAMED.iter().chain(remote_keys::NAMED_WITH_HOLD).chain(&["ctrl", "alt", "shift"])
        {
            assert!(key_and_mods(name).is_some(), "{name}");
        }
        assert!(key_and_mods("copy").is_none());
    }

    /// Holds a key on a real X server (`Xvfb`, no `/dev/uinput`): it's down there until
    /// it's let go of, and `of_code` lets go of what another process pressed.
    #[test]
    #[ignore = "needs an X server without /dev/uinput"]
    fn an_x_server_has_the_key_down_until_it_is_let_go() {
        let is_down = |code: u16| {
            let mut keys = [0u8; 32];
            with_xtest(|api, dpy| {
                // SAFETY: XQueryKeymap fills 32 bytes, on the display `with_xtest` holds.
                unsafe {
                    type Query = unsafe extern "C" fn(*mut c_void, *mut u8) -> c_int;
                    let query: Query = load_sym(api._x11_lib, c"XQueryKeymap").expect("XQueryKeymap");
                    query(dpy, keys.as_mut_ptr());
                }
            });
            let code = usize::from(code) + 8;
            keys[code / 8] & (1 << (code % 8)) != 0
        };
        let held = held_key("left").expect("the left arrow");
        assert!(held.code().is_some(), "through XTest");
        assert!(!is_down(held.code));
        assert!(hold_key(&held));
        assert!(is_down(held.code));
        press_key("left", &[]);
        assert!(is_down(held.code), "a tap of the same key leaves it down");
        let_go_of_key(&HeldKey::of_code(held.code().unwrap()).unwrap());
        assert!(!is_down(held.code));
    }
}
