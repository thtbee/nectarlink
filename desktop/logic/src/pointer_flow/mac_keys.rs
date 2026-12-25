// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which key is which on a Mac beside this PC (Discussion #432). A Mac presses
//! Command for the `ctrl` of a `remote.input`, Control for its `win` and Option
//! for its `alt` (`mac_input::mod_flag`), every version of it. So this side
//! names the modifiers by the key they are to be there, and the Mac needs to
//! know nothing of the choice.

use super::{Held, PcKey, pc_key};

/// A modifier of a Mac's keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacKey {
    Command,
    Control,
    Option,
}

impl MacKey {
    pub const ALL: [Self; 3] = [Self::Command, Self::Control, Self::Option];

    /// As the settings keep it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Control => "control",
            Self::Option => "option",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|key| key.as_str() == value.trim())
    }
}

/// What this PC's Ctrl, Win and Alt are on the Mac, the left and the right one
/// alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacKeys {
    pub ctrl: MacKey,
    pub win: MacKey,
    pub alt: MacKey,
}

impl MacKeys {
    /// Shortcuts stay on the keys they have here: Ctrl+C copies.
    pub const AS_ON_WINDOWS: Self = Self { ctrl: MacKey::Command, win: MacKey::Control, alt: MacKey::Option };
    /// Each key does what the one in its place does on a Mac's keyboard.
    pub const AS_ON_A_MAC: Self = Self { ctrl: MacKey::Control, win: MacKey::Option, alt: MacKey::Command };

    /// The modifiers `held` here, as a `remote.input` names them for the Mac.
    /// Two that are the same key there count once.
    pub fn there(self, held: Held) -> Held {
        let pressed = |key: MacKey| {
            (held.ctrl && self.ctrl == key) || (held.win && self.win == key) || (held.alt && self.alt == key)
        };
        Held {
            ctrl: pressed(MacKey::Command),
            alt: pressed(MacKey::Option),
            shift: held.shift,
            win: pressed(MacKey::Control),
        }
    }
}

/// What `code` does on a Mac whose keys aren't as on Windows, with `held` down
/// and AltGr left out. Ctrl and Alt together are a shortcut there too, such as
/// Control+Command+F: only AltGr types.
pub fn mac_key(code: u16, held: Held) -> PcKey {
    pc_key(code, Held { win: held.win || (held.ctrl && held.alt), ..held })
}
