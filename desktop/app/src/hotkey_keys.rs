// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The punctuation keys a global shortcut can use (#1281), shared by the
//! Windows and Linux shortcut parsers.
//!
//! A shortcut names a punctuation key by the character it types on a US
//! keyboard without Shift: `` Ctrl+` ``, `Ctrl+Alt+/`, `Ctrl+;`. Settings
//! records them that way whatever was held, so `Ctrl+Shift+~` is saved as
//! `` Ctrl+Shift+` ``. Each key has its Windows virtual-key code (`VK_OEM_*`,
//! the US meaning; Windows looks the character up on the PC's own layout
//! first, see `win::tray`) and its X11 keysym, which is the character's own
//! code for all of them.

use std::sync::Mutex;

/// The modifier bits a parsed shortcut carries (`MOD_*` in winuser.h; the
/// Linux parser uses the same values).
const MOD_CONTROL: u32 = 0x2;
const MOD_SHIFT: u32 = 0x4;
const MOD_ALL: u32 = 0xF;

/// Whether typing and editing need these keys in every app: Ctrl alone with a
/// letter, a digit or Space (Ctrl+C, Ctrl+A), or Shift alone with a key that
/// types. As a global shortcut they'd stop working everywhere else, so
/// neither parser takes them. The box in Settings (`HotkeyField.qml`) has the
/// same rule and says why.
pub fn needed_for_typing(mods: u32, vk: u32) -> bool {
    let plain = vk == 0x20 || (0x30..=0x39).contains(&vk) || (0x41..=0x5A).contains(&vk);
    match mods & MOD_ALL {
        MOD_CONTROL => plain,
        MOD_SHIFT => plain || us_char(vk).is_some(),
        _ => false,
    }
}

/// The shortcuts Windows refused when they were last registered, because
/// another app has them, as they're written in the settings.
static TAKEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn taken() -> Vec<String> {
    TAKEN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Replaces [`taken`]'s list; true if it changed.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn set_taken(specs: Vec<String>) -> bool {
    let mut taken = TAKEN.lock().unwrap_or_else(|e| e.into_inner());
    let changed = *taken != specs;
    *taken = specs;
    changed
}

/// One punctuation key: the character it types on a US keyboard, the one it
/// types with Shift, its `VK_OEM_*` code, and its X11 keysym name.
struct Punctuation {
    key: char,
    shifted: char,
    vk: u32,
    keysym_name: &'static str,
}

const PUNCTUATION: [Punctuation; 11] = [
    Punctuation { key: '`', shifted: '~', vk: 0xC0, keysym_name: "grave" },
    Punctuation { key: '-', shifted: '_', vk: 0xBD, keysym_name: "minus" },
    Punctuation { key: '=', shifted: '+', vk: 0xBB, keysym_name: "equal" },
    Punctuation { key: '[', shifted: '{', vk: 0xDB, keysym_name: "bracketleft" },
    Punctuation { key: ']', shifted: '}', vk: 0xDD, keysym_name: "bracketright" },
    Punctuation { key: '\\', shifted: '|', vk: 0xDC, keysym_name: "backslash" },
    Punctuation { key: ';', shifted: ':', vk: 0xBA, keysym_name: "semicolon" },
    Punctuation { key: '\'', shifted: '"', vk: 0xDE, keysym_name: "apostrophe" },
    Punctuation { key: ',', shifted: '<', vk: 0xBC, keysym_name: "comma" },
    Punctuation { key: '.', shifted: '>', vk: 0xBE, keysym_name: "period" },
    Punctuation { key: '/', shifted: '?', vk: 0xBF, keysym_name: "slash" },
];

/// Words a hand-written shortcut may use for a punctuation key, besides the
/// character itself and its keysym name.
const ALIASES: [(&str, char); 6] =
    [("backtick", '`'), ("backquote", '`'), ("tilde", '`'), ("plus", '='), ("quote", '\''), ("dot", '.')];

fn by_name(name: &str) -> Option<&'static Punctuation> {
    let mut chars = name.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        return PUNCTUATION.iter().find(|p| p.key == ch || p.shifted == ch);
    }
    let lower = name.to_ascii_lowercase();
    let ch = ALIASES.iter().find(|(alias, _)| *alias == lower).map(|&(_, ch)| ch);
    PUNCTUATION.iter().find(|p| Some(p.key) == ch || p.keysym_name == lower)
}

/// The `VK_OEM_*` code of the punctuation key `name` names (`` "`" ``,
/// `"~"`, `"grave"`, `"backtick"`), or `None` when it names none.
pub fn vk(name: &str) -> Option<u32> {
    by_name(name).map(|p| p.vk)
}

/// The character the punctuation key `vk` types on a US keyboard, or `None`
/// when `vk` isn't one of them.
pub fn us_char(vk: u32) -> Option<char> {
    PUNCTUATION.iter().find(|p| p.vk == vk).map(|p| p.key)
}

/// The X11 keysym name of the punctuation key `vk` (`"grave"`), for the
/// desktop portal's shortcut triggers, or `None` when `vk` isn't one of them.
pub fn keysym_name(vk: u32) -> Option<&'static str> {
    PUNCTUATION.iter().find(|p| p.vk == vk).map(|p| p.keysym_name)
}

/// The X11 keysym of the punctuation key `vk`: the code of the character it
/// types on a US keyboard (`XK_grave` is 0x60).
pub fn keysym(vk: u32) -> Option<u32> {
    us_char(vk).map(u32::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_punctuation_key_is_named_by_its_character_shifted_or_not() {
        assert_eq!(vk("`"), Some(0xC0), "VK_OEM_3, the backtick (#1281)");
        assert_eq!(vk("~"), Some(0xC0), "with Shift it's the same key");
        assert_eq!(vk("-"), Some(0xBD));
        assert_eq!(vk("="), Some(0xBB));
        assert_eq!(vk("+"), Some(0xBB));
        assert_eq!(vk("["), Some(0xDB));
        assert_eq!(vk("}"), Some(0xDD));
        assert_eq!(vk("\\"), Some(0xDC));
        assert_eq!(vk("|"), Some(0xDC));
        assert_eq!(vk(";"), Some(0xBA));
        assert_eq!(vk("'"), Some(0xDE));
        assert_eq!(vk("\""), Some(0xDE));
        assert_eq!(vk(","), Some(0xBC));
        assert_eq!(vk("."), Some(0xBE));
        assert_eq!(vk("/"), Some(0xBF));
        assert_eq!(vk("?"), Some(0xBF));
    }

    #[test]
    fn keys_every_app_types_and_edits_with_are_not_shortcuts() {
        let (alt, win, norepeat) = (0x1, 0x8, 0x4000);
        for vk in [u32::from(b'A'), u32::from(b'C'), u32::from(b'V'), u32::from(b'7'), 0x20] {
            assert!(needed_for_typing(MOD_CONTROL | norepeat, vk));
            assert!(needed_for_typing(MOD_SHIFT | norepeat, vk));
            for mods in [alt, win, MOD_CONTROL | alt, MOD_CONTROL | MOD_SHIFT, MOD_SHIFT | alt] {
                assert!(!needed_for_typing(mods | norepeat, vk));
            }
        }
        // Shift+/ types a question mark; Ctrl+` is nobody's (#1281).
        assert!(needed_for_typing(MOD_SHIFT, 0xBF));
        assert!(!needed_for_typing(MOD_CONTROL, 0xC0));
        // F keys type nothing.
        assert!(!needed_for_typing(MOD_CONTROL, 0x78));
        assert!(!needed_for_typing(MOD_SHIFT, 0x78));
    }

    #[test]
    fn keysym_names_and_aliases_name_the_same_keys() {
        assert_eq!(vk("grave"), Some(0xC0));
        assert_eq!(vk("Backtick"), Some(0xC0));
        assert_eq!(vk("PLUS"), Some(0xBB));
        assert_eq!(vk("bracketleft"), Some(0xDB));
        assert_eq!(vk("semicolon"), Some(0xBA));
        assert_eq!(vk("quote"), Some(0xDE));
        assert_eq!(vk("slash"), Some(0xBF));
    }

    #[test]
    fn letters_digits_and_other_names_are_not_punctuation() {
        for name in ["a", "Z", "1", "F1", "space", "", "``", "ö", "€", "!", "@", "#", "grav"] {
            assert_eq!(vk(name), None, "{name:?}");
        }
    }

    #[test]
    fn each_key_round_trips_through_its_code() {
        for p in &PUNCTUATION {
            assert_eq!(vk(&p.key.to_string()), Some(p.vk));
            assert_eq!(us_char(p.vk), Some(p.key));
            assert_eq!(keysym(p.vk), Some(u32::from(p.key)));
            assert_eq!(vk(keysym_name(p.vk).expect("named")), Some(p.vk));
        }
        assert_eq!(us_char(0x41), None, "a letter isn't punctuation");
        assert_eq!(keysym_name(0x20), None);
    }

    #[test]
    fn the_codes_are_distinct() {
        for (i, a) in PUNCTUATION.iter().enumerate() {
            for b in &PUNCTUATION[i + 1..] {
                assert_ne!(a.vk, b.vk);
                assert_ne!(a.key, b.key);
            }
        }
    }
}
