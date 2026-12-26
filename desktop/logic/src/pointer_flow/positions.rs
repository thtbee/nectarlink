// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Keys for another PC by where they are on the keyboard (#1450): what they
//! type is that PC's keyboard language's to say, as if the keyboard were
//! plugged in there. Each goes as one press, let go at once, so none stays
//! held over there however the mouse comes back.

use nectarlink_core::{KeyMod, key_positions as at};

use super::{Held, vk};

/// Where the key `code` is that the keyboard hook saw with `scan` (`extended`:
/// after an `E0`), if that PC can press it by its position. `None` for one
/// that has no language, and for what a program here typed with no key at all.
pub fn key_position(code: u16, scan: u16, extended: bool) -> Option<u16> {
    // The hook says the right Shift is extended, which it isn't, and gives the
    // presses Windows makes up a scan code with a bit more: the Ctrl of AltGr.
    let position = match code {
        vk::PACKET => return None,
        _ if scan == 0 || scan > 0xFF => return None,
        vk::LSHIFT => at::LEFT_SHIFT,
        vk::RSHIFT => at::RIGHT_SHIFT,
        _ if extended => at::EXTENDED | scan,
        _ => scan,
    };
    at::is_valid(position).then_some(position)
}

/// Whether the hook's `scan` is the Ctrl that Windows makes up for AltGr on
/// the languages that have one.
pub fn is_altgr_ctrl(code: u16, scan: u16) -> bool {
    matches!(code, vk::CONTROL | vk::LCONTROL) && scan > 0xFF
}

/// Modifiers pressed with nothing else until one comes up. On their own they
/// mean something to the other PC: Alt+Shift and Ctrl+Shift switch its
/// language, Shift alone switches a Chinese input method to English and back,
/// and the right Alt is the Hangul key.
#[derive(Debug, Default)]
pub struct Lone {
    /// Those that went down over there and are still down, in order.
    down: Vec<u16>,
    still: Still,
}

/// What those still down can be for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Still {
    /// Something on their own.
    #[default]
    Alone,
    /// They were just sent: only with another one pressed is there more to
    /// send (Alt held on, and Shift for the next language each time).
    Sent,
    /// Something else, which was pressed meanwhile.
    Spoiled,
}

impl Lone {
    /// The modifier at `position` went down or came up, which leaves `held`.
    /// When it was pressed on its own, or two were: the press to send, with
    /// what's held during it.
    pub fn key(&mut self, position: u16, down: bool, held: Held) -> Option<(u16, Vec<KeyMod>)> {
        if down {
            if !self.down.contains(&position) {
                self.down.push(position);
                if self.still == Still::Sent {
                    self.still = Still::Alone;
                }
            }
            return None;
        }
        let found = self.down.iter().position(|&p| p == position)?;
        let pressed = self.down.clone();
        self.down.remove(found);
        let was = self.still;
        self.still = match was {
            _ if self.down.is_empty() => Still::Alone,
            Still::Alone => Still::Sent,
            other => other,
        };
        if was != Still::Alone {
            return None;
        }
        // One held since before the mouse came over isn't among `down`.
        let rest: Vec<Option<KeyMod>> = self.down.iter().map(|&p| key_mod(p)).collect();
        if held.mods().into_iter().map(Some).ne(rest.iter().copied()) {
            return None;
        }
        match pressed[..] {
            // The left Alt opens an app's menu on its own: seldom meant.
            [at::LEFT_ALT] => None,
            [one] => Some((one, Vec::new())),
            [first, last] => {
                let (first_mod, last_mod) = (key_mod(first)?, key_mod(last)?);
                let switches = matches!(
                    (first_mod, last_mod),
                    (KeyMod::Alt | KeyMod::Ctrl, KeyMod::Shift) | (KeyMod::Shift, KeyMod::Alt | KeyMod::Ctrl)
                );
                switches.then(|| (last, vec![first_mod]))
            }
            _ => None,
        }
    }

    /// Another key, a click or the wheel came in between.
    pub fn spoil(&mut self) {
        if !self.down.is_empty() {
            self.still = Still::Spoiled;
        }
    }
}

/// The modifier at `position`.
fn key_mod(position: u16) -> Option<KeyMod> {
    Some(match position {
        at::LEFT_CTRL | at::RIGHT_CTRL => KeyMod::Ctrl,
        at::LEFT_SHIFT | at::RIGHT_SHIFT => KeyMod::Shift,
        at::LEFT_ALT | at::RIGHT_ALT => KeyMod::Alt,
        _ => return None,
    })
}

/// How Caps Lock is once a press of it has had its time to show: looked at
/// again until it's no longer as it `was`, or `wait` says that time is over.
pub fn settled(
    was: Option<bool>,
    is_on: impl Fn() -> Option<bool>,
    mut wait: impl FnMut() -> bool,
) -> Option<bool> {
    loop {
        let now = is_on();
        if now != was || !wait() {
            return now;
        }
    }
}

/// How Caps Lock is on the keyboard another PC's typing comes from, held
/// against this PC's own.
///
/// This PC's follows it when that keyboard first types here and whenever it
/// changes there, and no more than that: it may not be ours to set (an input
/// method that takes the key for its own, a keyboard set up without it), and
/// pressing it for every letter would be worse than a wrong one.
///
/// Once the mouse leaves it goes back to how it was, or the next one to type
/// here, a password maybe, would have that keyboard's.
#[derive(Debug, Default)]
pub struct CapsThere {
    told: Option<bool>,
    /// How it was here before a key from there changed it, and how that left it.
    changed: Option<(bool, bool)>,
}

impl CapsThere {
    /// A key comes with Caps Lock `on` there. `is_on` says how it is here, if
    /// that can be known, and `turn_over` changes it, if it has to be first.
    pub fn before(&mut self, on: bool, is_on: impl Fn() -> Option<bool>, turn_over: impl FnOnce()) {
        if self.told.replace(on) == Some(on) {
            return;
        }
        let was = is_on();
        if was == Some(!on) {
            turn_over();
            self.note(was, is_on());
        }
    }

    /// Caps Lock itself was pressed there, and is `on` now: `press` does so
    /// here, and `turn_over` once more if the two weren't alike before.
    pub fn pressed(
        &mut self,
        on: bool,
        is_on: impl Fn() -> Option<bool>,
        press: impl FnOnce(),
        turn_over: impl FnOnce(),
    ) {
        self.told = Some(on);
        let was = is_on();
        press();
        if was != Some(!on) && is_on() == Some(!on) {
            turn_over();
        }
        self.note(was, is_on());
    }

    /// It went from `was` to `now` for a key from there.
    fn note(&mut self, was: Option<bool>, now: Option<bool>) {
        let (Some(was), Some(now)) = (was, now) else { return };
        if was != now {
            // Changed here since the last time: then that's how it was.
            let before = self.changed.filter(|&(_, left)| left == was).map_or(was, |(before, _)| before);
            self.changed = Some((before, now));
        }
    }

    /// Whether to turn it over as the mouse leaves: keys from there changed
    /// it, and nobody has since.
    pub fn to_put_back(&self, is_on: impl FnOnce() -> Option<bool>) -> bool {
        self.changed.is_some_and(|(before, left)| before != left && is_on() == Some(left))
    }
}
