// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The PC's mouse over the edge of its screen and onto a phone beside it
//! (#107), or above it (#1450): when it's pushed against the edge facing the
//! phone, and where the phone's own pointer is while the mouse moves it.
//!
//! The phone shows a pointer of its own, moved by a virtual mouse (Elevated),
//! with pointer acceleration off where Android lets it be turned off (16 and
//! later; on 15 the phone sends fewer counts as Android speeds them up, #1225),
//! so each count moves it the same distance (`PointerScreen::scale`, measured
//! by the phone). The PC follows the pointer from that and asks the
//! phone where it really is on the way towards the PC and at the edge facing
//! it, so moving it costs few round trips. Android 13 and older can't say
//! where the pointer is and speed it up as it moves faster, so there the PC
//! keeps the furthest from that edge the pointer could be (#892). This file is
//! the arithmetic; `win::pointer_hooks` takes the mouse and keyboard.

mod accents;
mod keys;
mod known;
mod lag;
mod mac_keys;
mod motion;
mod owner;
mod pace;
mod paging;
mod pc_keys;
mod places;
mod positions;
mod watch;
mod zone;

pub use accents::*;
pub use keys::*;
pub use known::*;
pub use lag::*;
pub use mac_keys::*;
pub use motion::*;
pub use owner::*;
pub use pace::*;
pub use paging::*;
pub use pc_keys::*;
pub use places::*;
pub use positions::*;
pub use watch::*;
pub use zone::*;

/// What a key pressed on the PC does while its mouse is on the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    /// One of `mirror_keys`.
    Key(&'static str),
    /// Whatever text the key types with the modifiers held (the PC's
    /// keyboard layout says what).
    Text,
    /// Ctrl+V: types what's on the PC's clipboard.
    Paste,
    /// A new line, typed as text: Shift+Enter or Ctrl+Enter with "Enter
    /// sends messages" on.
    NewLine,
    /// Page Up or Page Down: a page up or down ([`OnPhone::page`], [`Paging`], #1633).
    Page { down: bool },
    /// Ctrl+Alt+Esc: the mouse comes back to the PC, wherever it is.
    Leave,
    /// Nothing on the phone.
    Ignore,
}

/// Windows virtual-key codes this needs (as numbers, so this file builds and
/// tests everywhere).
pub mod vk {
    pub const BACK: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const RETURN: u16 = 0x0D;
    pub const SHIFT: u16 = 0x10;
    pub const CONTROL: u16 = 0x11;
    pub const MENU: u16 = 0x12;
    pub const CAPITAL: u16 = 0x14;
    pub const ESCAPE: u16 = 0x1B;
    pub const SPACE: u16 = 0x20;
    pub const PRIOR: u16 = 0x21;
    pub const NEXT: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
    pub const DELETE: u16 = 0x2E;
    pub const A: u16 = 0x41;
    pub const C: u16 = 0x43;
    pub const V: u16 = 0x56;
    pub const X: u16 = 0x58;
    pub const LWIN: u16 = 0x5B;
    pub const RWIN: u16 = 0x5C;
    pub const LSHIFT: u16 = 0xA0;
    pub const RSHIFT: u16 = 0xA1;
    pub const LCONTROL: u16 = 0xA2;
    pub const RCONTROL: u16 = 0xA3;
    pub const LMENU: u16 = 0xA4;
    pub const RMENU: u16 = 0xA5;
    /// Not a key: a character a program types.
    pub const PACKET: u16 = 0xE7;

    pub fn is_modifier(code: u16) -> bool {
        matches!(
            code,
            SHIFT | CONTROL | MENU | LSHIFT | RSHIFT | LCONTROL | RCONTROL | LMENU | RMENU | CAPITAL
        )
    }
}

/// What the key `code`, pressed with Ctrl and/or Alt held, does on the phone.
/// Ctrl and Alt together are AltGr on many layouts, so they still type.
pub fn key_action(code: u16, ctrl: bool, alt: bool) -> KeyAction {
    use nectarlink_core::mirror_keys as keys;
    if vk::is_modifier(code) {
        return KeyAction::Ignore;
    }
    if code == vk::ESCAPE && ctrl && alt {
        return KeyAction::Leave;
    }
    if matches!(code, vk::PRIOR | vk::NEXT) {
        return if ctrl || alt { KeyAction::Ignore } else { KeyAction::Page { down: code == vk::NEXT } };
    }
    let plain = match code {
        vk::ESCAPE => Some(keys::BACK),
        vk::RETURN => Some(keys::ENTER),
        vk::BACK => Some(keys::BACKSPACE),
        vk::DELETE => Some(keys::DELETE),
        vk::LEFT => Some(keys::LEFT),
        vk::RIGHT => Some(keys::RIGHT),
        vk::UP => Some(keys::UP),
        vk::DOWN => Some(keys::DOWN),
        vk::TAB => Some(keys::TAB),
        vk::LWIN | vk::RWIN => Some(keys::HOME),
        _ => None,
    };
    if let Some(key) = plain {
        return if alt && !ctrl { KeyAction::Ignore } else { KeyAction::Key(key) };
    }
    match (ctrl, alt) {
        (true, false) => match code {
            vk::C => KeyAction::Key(keys::COPY),
            vk::X => KeyAction::Key(keys::CUT),
            vk::A => KeyAction::Key(keys::SELECT_ALL),
            vk::V => KeyAction::Paste,
            _ => KeyAction::Ignore,
        },
        // Alt shortcuts are the PC's, not text.
        (false, true) => KeyAction::Ignore,
        _ => KeyAction::Text,
    }
}

/// [`key_action`], with "Enter sends messages" (`enter_sends`) as in a
/// mirroring window (#1191): Enter presses the app's Send, and Shift+Enter or
/// Ctrl+Enter makes a new line. Alt+Enter stays the PC's.
pub fn phone_key_action(code: u16, ctrl: bool, alt: bool, shift: bool, enter_sends: bool) -> KeyAction {
    if enter_sends && code == vk::RETURN && !alt {
        return if ctrl || shift {
            KeyAction::NewLine
        } else {
            KeyAction::Key(nectarlink_core::mirror_keys::SEND)
        };
    }
    key_action(code, ctrl, alt)
}

/// Modifiers held on this PC, for another PC's keys (D432).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

impl Held {
    /// As `remote.input` names them.
    pub fn mods(self) -> Vec<nectarlink_core::KeyMod> {
        use nectarlink_core::KeyMod;
        [
            (self.ctrl, KeyMod::Ctrl),
            (self.alt, KeyMod::Alt),
            (self.shift, KeyMod::Shift),
            (self.win, KeyMod::Win),
        ]
        .into_iter()
        .filter_map(|(on, m)| on.then_some(m))
        .collect()
    }
}

/// What a key pressed on this PC does while its mouse is on another PC (D432).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PcKey {
    /// A named key (`remote_keys::NAMED`) or a letter or digit, with the
    /// modifiers held.
    Key(&'static str),
    /// Whatever text it types with the modifiers held (this PC's keyboard
    /// layout says what): letters, symbols, AltGr's characters.
    Text,
    /// Ctrl+Alt+Esc: the mouse comes back, wherever it is.
    Leave,
    /// Nothing over there: a modifier on its own.
    Ignore,
}

/// What `code` does on another PC with `held` down.
pub fn pc_key(code: u16, held: Held) -> PcKey {
    use nectarlink_core::remote_keys as keys;
    if vk::is_modifier(code) || code == vk::LWIN || code == vk::RWIN {
        return PcKey::Ignore;
    }
    if code == vk::ESCAPE && held.ctrl && held.alt {
        return PcKey::Leave;
    }
    let named = match code {
        vk::RETURN => Some(keys::ENTER),
        vk::BACK => Some(keys::BACKSPACE),
        vk::TAB => Some(keys::TAB),
        vk::ESCAPE => Some(keys::ESCAPE),
        vk::LEFT => Some(keys::LEFT),
        vk::RIGHT => Some(keys::RIGHT),
        vk::UP => Some(keys::UP),
        vk::DOWN => Some(keys::DOWN),
        vk::HOME => Some(keys::HOME),
        vk::END => Some(keys::END),
        vk::PRIOR => Some(keys::PAGE_UP),
        vk::NEXT => Some(keys::PAGE_DOWN),
        vk::DELETE => Some(keys::DELETE),
        0x70..=0x7B => Some(
            [
                keys::F1,
                keys::F2,
                keys::F3,
                keys::F4,
                keys::F5,
                keys::F6,
                keys::F7,
                keys::F8,
                keys::F9,
                keys::F10,
                keys::F11,
                keys::F12,
            ][(code - 0x70) as usize],
        ),
        vk::SPACE if held.ctrl || held.alt || held.win => Some(keys::SPACE),
        _ => None,
    };
    if let Some(key) = named {
        return PcKey::Key(key);
    }
    // Ctrl, Alt or Win with a letter or digit is a shortcut; Ctrl and Alt
    // together are AltGr on many layouts, which types.
    let shortcut = (held.ctrl || held.alt || held.win) && !(held.ctrl && held.alt && !held.win);
    if shortcut {
        const LETTERS: &str = "abcdefghijklmnopqrstuvwxyz";
        const DIGITS: &str = "0123456789";
        return match code {
            0x41..=0x5A => PcKey::Key(&LETTERS[(code - 0x41) as usize..=(code - 0x41) as usize]),
            0x30..=0x39 => PcKey::Key(&DIGITS[(code - 0x30) as usize..=(code - 0x30) as usize]),
            _ => PcKey::Ignore,
        };
    }
    PcKey::Text
}

/// One wheel event of `delta` (120 a notch) added to what's left over from
/// the last ones: the whole notches to scroll now. A touchpad sends small
/// steps that only make a notch together; turning the other way drops the
/// rest, so it answers at once.
pub fn wheel_notches(rest: &mut i32, delta: i32) -> i32 {
    if delta.signum() != 0 && rest.signum() == -delta.signum() {
        *rest = 0;
    }
    *rest += delta;
    let notches = *rest / 120;
    *rest -= notches * 120;
    notches
}

#[cfg(test)]
mod tests;
