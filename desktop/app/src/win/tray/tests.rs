// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn parses_valid_and_invalid_hotkey_specs() {
    let (mods, vk) = parse_hotkey("Ctrl+Alt+C").expect("Ctrl+Alt+C");
    assert_eq!(mods, MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0);
    assert_eq!(vk, u32::from(b'C'));

    let (mods, vk) = parse_hotkey("Ctrl+Alt+Space").expect("Ctrl+Alt+Space");
    assert_eq!(mods, MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0);
    assert_eq!(vk, 0x20);

    let (mods, vk) = parse_hotkey(" ctrl + shift + f10 ").expect("ctrl+shift+f10");
    assert_eq!(mods, MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0);
    assert_eq!(vk, 0x79);

    assert!(parse_hotkey("").is_none());
    assert!(parse_hotkey("none").is_none());
    assert!(parse_hotkey("C").is_none());
    assert!(parse_hotkey("Ctrl+Alt").is_none());
    assert!(parse_hotkey("Ctrl+Alt+C+D").is_none());
}

#[test]
fn punctuation_keys_can_be_shortcuts() {
    // Left Ctrl+` for the Shelf (#1281), and the other punctuation keys.
    assert_eq!(parse_hotkey("Ctrl+`"), Some((MOD_CONTROL.0 | MOD_NOREPEAT.0, 0xC0)));
    assert_eq!(parse_hotkey("Ctrl+Shift+`"), Some((MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0, 0xC0)));
    assert_eq!(parse_hotkey("Ctrl+Alt+/"), Some((MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0, 0xBF)));
    assert_eq!(parse_hotkey("Win+;"), Some((MOD_WIN.0 | MOD_NOREPEAT.0, 0xBA)));
    assert_eq!(parse_hotkey("Ctrl+["), Some((MOD_CONTROL.0 | MOD_NOREPEAT.0, 0xDB)));
    assert_eq!(parse_hotkey("Ctrl+\\"), Some((MOD_CONTROL.0 | MOD_NOREPEAT.0, 0xDC)));
    assert_eq!(parse_hotkey("Ctrl+grave"), Some((MOD_CONTROL.0 | MOD_NOREPEAT.0, 0xC0)));
    assert!(parse_hotkey("`").is_none(), "still needs a modifier");
    assert!(parse_hotkey("Ctrl+`+C").is_none(), "one key only");
    assert!(parse_hotkey("Ctrl++").is_none(), "+ splits the keys");
    assert!(parse_hotkey("Ctrl+@").is_none());
}

#[test]
fn a_punctuation_key_follows_the_keyboard_layout_when_it_can() {
    // The UK layout types ` with VK_OEM_8 and no modifier.
    assert_eq!(vk_from_scan(0xC0, 0x00DF), 0xDF);
    // The US layout: the same key.
    assert_eq!(vk_from_scan(0xC0, 0x00C0), 0xC0);
    // Not on this layout, or only with Shift or AltGr: the US key.
    assert_eq!(vk_from_scan(0xC0, -1), 0xC0);
    assert_eq!(vk_from_scan(0xBF, 0x0137), 0xBF, "Shift+7 types / on a German keyboard");
    assert_eq!(vk_from_scan(0xDB, 0x0638), 0xDB, "AltGr+8");
}

#[test]
fn hidden_tray_suppresses_adding_the_icon() {
    assert!(should_add_icon(false, false));
    assert!(!should_add_icon(false, true), "already added");
    assert!(!should_add_icon(true, false), "hidden");
    assert!(!should_add_icon(true, true), "hidden and already added");
}
