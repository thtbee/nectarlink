// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whose each key of the PC's keyboard is while its mouse goes to the phone
//! beside it and back, so no key stays held on either side: the side that saw
//! it go down is the one that sees it come up (or neither does).
//!
//! Windows doesn't know about a key pressed while the mouse is on the phone,
//! so its global shortcuts can't fire there, nor while Ctrl or Alt that went
//! down over there are still held. [`KeyOwners`] finds those itself.

use super::vk;

/// Modifier bits as the shortcut parsers give them (`MOD_*` in winuser.h).
pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;
pub const MOD_WIN: u32 = 0x8;

/// The longest a held key goes without repeating, in ms: Windows' slowest
/// keyboard delay is a second. One that goes down again after more was let go
/// where the hook couldn't see it (Ctrl+Alt+Del).
const REPEAT_MS: u32 = 1_200;
/// How long a modifier that went down on the phone counts for a shortcut
/// after the mouse came back, in ms, if its release never came.
const HELD_MS: u32 = 10_000;

/// The modifier bit of the key `code`, or 0 when it isn't one.
pub fn modifier_bit(code: u16) -> u32 {
    match code {
        vk::MENU | vk::LMENU | vk::RMENU => MOD_ALT,
        vk::CONTROL | vk::LCONTROL | vk::RCONTROL => MOD_CONTROL,
        vk::SHIFT | vk::LSHIFT | vk::RSHIFT => MOD_SHIFT,
        vk::LWIN | vk::RWIN => MOD_WIN,
        _ => 0,
    }
}

/// A global shortcut that works while the mouse is on the phone too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    /// `MOD_*` bits.
    pub mods: u32,
    /// Its key's virtual-key code on the PC's layout.
    pub code: u32,
    /// What the app knows it by.
    pub id: i32,
}

/// A key event as the keyboard hook sees it.
#[derive(Debug, Clone, Copy)]
pub struct KeyEvent {
    pub code: u16,
    pub down: bool,
    /// The hook's clock.
    pub ms: u32,
    /// The mouse is on the phone.
    pub on_phone: bool,
    /// Windows has the key down already: it went down on the PC.
    pub held_here: bool,
    /// The modifiers Windows has down (`MOD_*` bits).
    pub pc_mods: u32,
}

/// Who gets a key event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyTo {
    Pc,
    Phone,
    /// A modifier held since before the mouse went over comes up: it's
    /// Windows' release, and what's typed on the phone goes without it now.
    Both,
    Nobody,
    /// The shortcut with this ID was pressed; neither side sees its key.
    Shortcut(i32),
}

/// The keys that went down while the mouse was on the phone and haven't come
/// up yet: Windows never saw them go down.
#[derive(Debug)]
pub struct KeyOwners {
    /// When each went down last, by virtual-key code.
    over_there: [Option<u32>; 256],
    /// The key whose press was a shortcut, until it comes up.
    fired: Option<u16>,
}

impl Default for KeyOwners {
    fn default() -> Self {
        KeyOwners { over_there: [None; 256], fired: None }
    }
}

impl KeyOwners {
    /// Whether a key that went down on the phone hasn't come up yet.
    pub fn any_held(&self) -> bool {
        self.over_there.iter().any(Option::is_some)
    }

    /// The modifiers held that went down on the phone.
    fn mods(&self, now: u32, on_phone: bool) -> u32 {
        (0u16..)
            .zip(&self.over_there)
            .filter(|(_, at)| at.is_some_and(|at| on_phone || now.wrapping_sub(at) <= HELD_MS))
            .fold(0, |mods, (code, _)| mods | modifier_bit(code))
    }

    /// Who gets `event`.
    pub fn key(&mut self, event: KeyEvent, shortcuts: &[Shortcut]) -> KeyTo {
        let KeyEvent { code, down, ms, on_phone, held_here, pc_mods } = event;
        let Some(&went_down) = self.over_there.get(usize::from(code)) else { return KeyTo::Pc };
        let slot = usize::from(code);
        if !down {
            self.over_there[slot] = None;
            let fired = self.fired == Some(code);
            if fired {
                self.fired = None;
            }
            return match (went_down, on_phone) {
                (Some(_), true) if !fired => KeyTo::Phone,
                (Some(_), _) => KeyTo::Nobody,
                (None, true) if modifier_bit(code) != 0 => KeyTo::Both,
                (None, _) => KeyTo::Pc,
            };
        }
        if went_down.is_some_and(|at| ms.wrapping_sub(at) <= REPEAT_MS) {
            // Still held: it repeats over there, and once the mouse is back it
            // isn't a new press on the PC.
            self.over_there[slot] = Some(ms);
            return if on_phone && self.fired != Some(code) { KeyTo::Phone } else { KeyTo::Nobody };
        }
        if self.fired == Some(code) {
            self.fired = None;
        }
        self.over_there[slot] = None;
        if on_phone && held_here {
            // A repeat after crossing the edge isn't a new press over there,
            // and Windows still gets the original release.
            return KeyTo::Nobody;
        }
        if modifier_bit(code) == 0 {
            let mods = pc_mods | self.mods(ms, on_phone);
            let pressed = shortcuts.iter().find(|s| s.code == u32::from(code) && s.mods == mods);
            // Windows fires it itself when it knows about every modifier.
            if let Some(shortcut) = pressed.filter(|s| on_phone || s.mods != pc_mods) {
                self.over_there[slot] = Some(ms);
                self.fired = Some(code);
                return KeyTo::Shortcut(shortcut.id);
            }
        }
        if on_phone {
            self.over_there[slot] = Some(ms);
            KeyTo::Phone
        } else {
            KeyTo::Pc
        }
    }
}
