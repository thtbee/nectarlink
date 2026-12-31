// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which key is which on a PC beside this Mac (#1807, Discussion #432). The Mac's hooks
//! give Command as Ctrl, Control as the Windows key and Option as Alt (`mac_tap`), so
//! Command+C copies on a PC too. Here they can be the keys in their place instead.

use super::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, vk};

/// What this Mac's Command, Control and Option are on a PC, each side by itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PcKeys {
    /// Shortcuts stay on the keys they have here: Command is Ctrl, Control is Win and
    /// Option is Alt.
    #[default]
    AsOnAMac,
    /// Each does what the one in its place does on a PC's keyboard: Control is Ctrl,
    /// Option is Win and Command is Alt, the right one AltGr.
    AsOnAPc,
}

impl PcKeys {
    /// As the settings keep it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AsOnAMac => "mac",
            Self::AsOnAPc => "pc",
        }
    }

    pub fn parse(value: &str) -> Self {
        if value.trim() == Self::AsOnAPc.as_str() { Self::AsOnAPc } else { Self::AsOnAMac }
    }

    /// The key there for one here: its code, its scan code and whether that comes after an
    /// `E0`. Only modifiers change.
    pub fn there(self, code: u16, scan: u16, extended: bool) -> (u16, u16, bool) {
        match (self, code) {
            (Self::AsOnAPc, vk::LCONTROL) => (vk::LMENU, 0x38, false),
            (Self::AsOnAPc, vk::RCONTROL) => (vk::RMENU, 0x38, true),
            (Self::AsOnAPc, vk::LMENU) => (vk::LWIN, 0x5B, true),
            (Self::AsOnAPc, vk::RMENU) => (vk::RWIN, 0x5C, true),
            (Self::AsOnAPc, vk::LWIN) => (vk::LCONTROL, 0x1D, false),
            (Self::AsOnAPc, vk::RWIN) => (vk::RCONTROL, 0x1D, true),
            _ => (code, scan, extended),
        }
    }

    /// The same for `MOD_*` bits.
    pub fn mods(self, mods: u32) -> u32 {
        if self == Self::AsOnAMac {
            return mods;
        }
        [(MOD_CONTROL, MOD_ALT), (MOD_ALT, MOD_WIN), (MOD_WIN, MOD_CONTROL), (MOD_SHIFT, MOD_SHIFT)]
            .into_iter()
            .filter(|(here, _)| mods & here != 0)
            .fold(0, |there, (_, bit)| there | bit)
    }
}
