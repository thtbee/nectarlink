// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Physical keys by name (#739): the web's `KeyboardEvent.code` names
//! (`KeyW`, `Space`, `ShiftLeft`, `Digit1`) plus the mouse's buttons
//! (`MouseLeft` to `MouseX2`). A key is where it sits on the keyboard, not
//! the letter printed on it, so a profile made on QWERTY works on AZERTY.
//!
//! The window gives each key press its platform's own number (see
//! `VideoView::nativeKey`): Windows' set-1 scan code with 0x100 for the
//! extended keys, X11 and Wayland's evdev code plus 8, macOS's virtual key.

use crate::i18n::tr;

/// No such key on that platform.
const NONE: u16 = u16::MAX;

struct Key {
    name: &'static str,
    /// Windows scan code (0x100: an extended key).
    win: u16,
    /// Linux evdev code (X11 and Wayland report it plus 8).
    evdev: u16,
    /// macOS virtual key (`kVK_*`).
    mac: u16,
}

const fn key(name: &'static str, win: u16, evdev: u16, mac: u16) -> Key {
    Key { name, win, evdev, mac }
}

#[rustfmt::skip]
const KEYS: &[Key] = &[
    key("Escape", 0x01, 1, 0x35),
    key("Digit1", 0x02, 2, 0x12), key("Digit2", 0x03, 3, 0x13), key("Digit3", 0x04, 4, 0x14),
    key("Digit4", 0x05, 5, 0x15), key("Digit5", 0x06, 6, 0x17), key("Digit6", 0x07, 7, 0x16),
    key("Digit7", 0x08, 8, 0x1A), key("Digit8", 0x09, 9, 0x1C), key("Digit9", 0x0A, 10, 0x19),
    key("Digit0", 0x0B, 11, 0x1D),
    key("Minus", 0x0C, 12, 0x1B), key("Equal", 0x0D, 13, 0x18), key("Backspace", 0x0E, 14, 0x33),
    key("Tab", 0x0F, 15, 0x30),
    key("KeyQ", 0x10, 16, 0x0C), key("KeyW", 0x11, 17, 0x0D), key("KeyE", 0x12, 18, 0x0E),
    key("KeyR", 0x13, 19, 0x0F), key("KeyT", 0x14, 20, 0x11), key("KeyY", 0x15, 21, 0x10),
    key("KeyU", 0x16, 22, 0x20), key("KeyI", 0x17, 23, 0x22), key("KeyO", 0x18, 24, 0x1F),
    key("KeyP", 0x19, 25, 0x23),
    key("BracketLeft", 0x1A, 26, 0x21), key("BracketRight", 0x1B, 27, 0x1E), key("Enter", 0x1C, 28, 0x24),
    key("ControlLeft", 0x1D, 29, 0x3B),
    key("KeyA", 0x1E, 30, 0x00), key("KeyS", 0x1F, 31, 0x01), key("KeyD", 0x20, 32, 0x02),
    key("KeyF", 0x21, 33, 0x03), key("KeyG", 0x22, 34, 0x05), key("KeyH", 0x23, 35, 0x04),
    key("KeyJ", 0x24, 36, 0x26), key("KeyK", 0x25, 37, 0x28), key("KeyL", 0x26, 38, 0x25),
    key("Semicolon", 0x27, 39, 0x29), key("Quote", 0x28, 40, 0x27), key("Backquote", 0x29, 41, 0x32),
    key("ShiftLeft", 0x2A, 42, 0x38), key("Backslash", 0x2B, 43, 0x2A),
    key("KeyZ", 0x2C, 44, 0x06), key("KeyX", 0x2D, 45, 0x07), key("KeyC", 0x2E, 46, 0x08),
    key("KeyV", 0x2F, 47, 0x09), key("KeyB", 0x30, 48, 0x0B), key("KeyN", 0x31, 49, 0x2D),
    key("KeyM", 0x32, 50, 0x2E),
    key("Comma", 0x33, 51, 0x2B), key("Period", 0x34, 52, 0x2F), key("Slash", 0x35, 53, 0x2C),
    key("ShiftRight", 0x36, 54, 0x3C), key("NumpadMultiply", 0x37, 55, 0x43), key("AltLeft", 0x38, 56, 0x3A),
    key("Space", 0x39, 57, 0x31), key("CapsLock", 0x3A, 58, 0x39),
    key("F1", 0x3B, 59, 0x7A), key("F2", 0x3C, 60, 0x78), key("F3", 0x3D, 61, 0x63),
    key("F4", 0x3E, 62, 0x76), key("F5", 0x3F, 63, 0x60), key("F6", 0x40, 64, 0x61),
    key("F7", 0x41, 65, 0x62), key("F8", 0x42, 66, 0x64), key("F9", 0x43, 67, 0x65),
    key("F10", 0x44, 68, 0x6D), key("F11", 0x57, 87, 0x67), key("F12", 0x58, 88, 0x6F),
    key("Numpad7", 0x47, 71, 0x59), key("Numpad8", 0x48, 72, 0x5B), key("Numpad9", 0x49, 73, 0x5C),
    key("NumpadSubtract", 0x4A, 74, 0x4E),
    key("Numpad4", 0x4B, 75, 0x56), key("Numpad5", 0x4C, 76, 0x57), key("Numpad6", 0x4D, 77, 0x58),
    key("NumpadAdd", 0x4E, 78, 0x45),
    key("Numpad1", 0x4F, 79, 0x53), key("Numpad2", 0x50, 80, 0x54), key("Numpad3", 0x51, 81, 0x55),
    key("Numpad0", 0x52, 82, 0x52), key("NumpadDecimal", 0x53, 83, 0x41),
    key("IntlBackslash", 0x56, 86, 0x0A),
    key("NumpadEnter", 0x11C, 96, 0x4C), key("ControlRight", 0x11D, 97, 0x3E),
    key("NumpadDivide", 0x135, 98, 0x4B), key("AltRight", 0x138, 100, 0x3D),
    key("Home", 0x147, 102, 0x73), key("ArrowUp", 0x148, 103, 0x7E), key("PageUp", 0x149, 104, 0x74),
    key("ArrowLeft", 0x14B, 105, 0x7B), key("ArrowRight", 0x14D, 106, 0x7C), key("End", 0x14F, 107, 0x77),
    key("ArrowDown", 0x150, 108, 0x7D), key("PageDown", 0x151, 109, 0x79),
    key("Insert", 0x152, 110, NONE), key("Delete", 0x153, 111, 0x75),
    key("MetaLeft", 0x15B, 125, 0x37), key("MetaRight", 0x15C, 126, 0x36),
];

/// The mouse's buttons, by Qt's `Qt::MouseButton` value.
const BUTTONS: &[(&str, i32)] =
    &[("MouseLeft", 0x01), ("MouseRight", 0x02), ("MouseMiddle", 0x04), ("MouseX1", 0x08), ("MouseX2", 0x10)];

/// The key with Windows scan code `code` (0x100 set for extended keys).
pub fn from_windows(code: i32) -> Option<&'static str> {
    KEYS.iter().find(|k| i32::from(k.win) == code).map(|k| k.name)
}

/// The key with X11 or Wayland key code `code` (evdev plus 8).
pub fn from_linux(code: i32) -> Option<&'static str> {
    let evdev = code.checked_sub(8)?;
    KEYS.iter().find(|k| k.evdev != NONE && i32::from(k.evdev) == evdev).map(|k| k.name)
}

/// The key with macOS virtual key `code`.
pub fn from_mac(code: i32) -> Option<&'static str> {
    KEYS.iter().find(|k| k.mac != NONE && i32::from(k.mac) == code).map(|k| k.name)
}

/// The key this platform's native number `code` stands for; none for a
/// negative one (a key press the window made up, not the keyboard's).
pub fn from_native(code: i32) -> Option<&'static str> {
    if code < 0 {
        return None;
    }
    if cfg!(target_os = "macos") {
        from_mac(code)
    } else if cfg!(windows) {
        from_windows(code)
    } else {
        from_linux(code)
    }
}

/// The mouse button with Qt value `button`.
pub fn from_button(button: i32) -> Option<&'static str> {
    BUTTONS.iter().find(|(_, b)| *b == button).map(|(name, _)| *name)
}

/// Whether `name` is a key or button this version knows.
pub fn is_known(name: &str) -> bool {
    KEYS.iter().any(|k| k.name == name) || BUTTONS.iter().any(|(b, _)| *b == name)
}

/// Whether `name` is one of the mouse's buttons.
pub fn is_button(name: &str) -> bool {
    BUTTONS.iter().any(|(b, _)| *b == name)
}

/// What a key is called on the picture and in menus, as US keyboards print
/// it: the bridge puts the user's own key caps over the ones it has seen.
pub fn label(name: &str) -> String {
    if let Some(letter) = name.strip_prefix("Key") {
        return letter.to_owned();
    }
    if let Some(digit) = name.strip_prefix("Digit") {
        return digit.to_owned();
    }
    if let Some(digit) = name.strip_prefix("Numpad").filter(|d| d.len() == 1) {
        return tr!("Keymap", "Num %1", digit);
    }
    if let Some(n) = name.strip_prefix('F')
        && (1..=2).contains(&n.len())
        && n.bytes().all(|b| b.is_ascii_digit())
    {
        return name.to_owned();
    }
    let symbol = match name {
        "Minus" => "-",
        "Equal" => "=",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Semicolon" => ";",
        "Quote" => "'",
        "Backquote" => "`",
        "Backslash" | "IntlBackslash" => "\\",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        _ => "",
    };
    if !symbol.is_empty() {
        return symbol.to_owned();
    }
    match name {
        "NumpadMultiply" => tr!("Keymap", "Num %1", "*"),
        "NumpadSubtract" => tr!("Keymap", "Num %1", "-"),
        "NumpadAdd" => tr!("Keymap", "Num %1", "+"),
        "NumpadDecimal" => tr!("Keymap", "Num %1", "."),
        "NumpadDivide" => tr!("Keymap", "Num %1", "/"),
        "NumpadEnter" => tr!("Keymap", "Num Enter"),
        "Escape" => tr!("Keymap", "Esc"),
        "Backspace" => tr!("Keymap", "Backspace"),
        "Tab" => tr!("Keymap", "Tab"),
        "Enter" => tr!("Keymap", "Enter"),
        "Space" => tr!("Keymap", "Space"),
        "CapsLock" => tr!("Keymap", "Caps Lock"),
        "ShiftLeft" => tr!("Keymap", "Left Shift"),
        "ShiftRight" => tr!("Keymap", "Right Shift"),
        "ControlLeft" => tr!("Keymap", "Left Ctrl"),
        "ControlRight" => tr!("Keymap", "Right Ctrl"),
        "AltLeft" => tr!("Keymap", "Left Alt"),
        "AltRight" => tr!("Keymap", "Right Alt"),
        "MetaLeft" if cfg!(target_os = "macos") => tr!("Keymap", "Left Cmd"),
        "MetaRight" if cfg!(target_os = "macos") => tr!("Keymap", "Right Cmd"),
        "MetaLeft" => tr!("Keymap", "Left Win"),
        "MetaRight" => tr!("Keymap", "Right Win"),
        "ArrowUp" => tr!("Keymap", "Up"),
        "ArrowDown" => tr!("Keymap", "Down"),
        "ArrowLeft" => tr!("Keymap", "Left"),
        "ArrowRight" => tr!("Keymap", "Right"),
        "Home" => tr!("Keymap", "Home"),
        "End" => tr!("Keymap", "End"),
        "PageUp" => tr!("Keymap", "Page Up"),
        "PageDown" => tr!("Keymap", "Page Down"),
        "Insert" => tr!("Keymap", "Insert"),
        "Delete" => tr!("Keymap", "Delete"),
        "MouseLeft" => tr!("Keymap", "Left click"),
        "MouseRight" => tr!("Keymap", "Right click"),
        "MouseMiddle" => tr!("Keymap", "Middle click"),
        "MouseX1" => tr!("Keymap", "Back button"),
        "MouseX2" => tr!("Keymap", "Forward button"),
        other => other.to_owned(),
    }
}

/// Whether the key cap the user's keyboard prints for `name` may stand in
/// for [`label`]: a key that types one character (letters, digits,
/// punctuation), not one with a name.
pub fn takes_key_cap(name: &str) -> bool {
    name.starts_with("Key")
        || name.starts_with("Digit")
        || matches!(
            name,
            "Minus"
                | "Equal"
                | "BracketLeft"
                | "BracketRight"
                | "Semicolon"
                | "Quote"
                | "Backquote"
                | "Backslash"
                | "IntlBackslash"
                | "Comma"
                | "Period"
                | "Slash"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_platform_finds_the_keys_games_use() {
        // W, A, S, D, Space, Left Shift and the switch key, from each platform's numbers.
        let cases: &[(&str, i32, i32, i32)] = &[
            ("KeyW", 0x11, 25, 0x0D),
            ("KeyA", 0x1E, 38, 0x00),
            ("KeyS", 0x1F, 39, 0x01),
            ("KeyD", 0x20, 40, 0x02),
            ("Space", 0x39, 65, 0x31),
            ("ShiftLeft", 0x2A, 50, 0x38),
            ("Backquote", 0x29, 49, 0x32),
            ("ArrowUp", 0x148, 111, 0x7E),
            ("ControlRight", 0x11D, 105, 0x3E),
        ];
        for &(name, win, linux, mac) in cases {
            assert_eq!(from_windows(win), Some(name), "Windows {name}");
            assert_eq!(from_linux(linux), Some(name), "Linux {name}");
            assert_eq!(from_mac(mac), Some(name), "macOS {name}");
        }
        // The extended bit tells Up from Numpad 8 on Windows.
        assert_eq!(from_windows(0x48), Some("Numpad8"));
        assert_eq!(from_windows(0x148), Some("ArrowUp"));
        assert_eq!(from_windows(0x2FF), None);
        assert_eq!(from_linux(3), None);
        assert_eq!(from_mac(0xFF), None);
        assert_eq!(from_native(-1), None);
    }

    #[test]
    fn every_key_is_named_once_and_found_again() {
        let mut names = std::collections::HashSet::new();
        for k in KEYS {
            assert!(names.insert(k.name), "{} twice", k.name);
            assert!(is_known(k.name));
            assert_eq!(from_windows(i32::from(k.win)), Some(k.name), "Windows {}", k.name);
            assert_eq!(from_linux(i32::from(k.evdev) + 8), Some(k.name), "Linux {}", k.name);
            if k.mac != NONE {
                assert_eq!(from_mac(i32::from(k.mac)), Some(k.name), "macOS {}", k.name);
            }
        }
        for (name, button) in BUTTONS {
            assert!(names.insert(*name), "{name} twice");
            assert_eq!(from_button(*button), Some(*name));
            assert!(is_known(name) && is_button(name));
        }
        assert!(!is_known("KeyÄ"));
        assert!(!is_known(""));
        assert!(!is_button("KeyW"));
        assert_eq!(from_button(0x20), None);
    }

    #[test]
    fn keys_are_called_what_their_caps_say() {
        assert_eq!(label("KeyW"), "W");
        assert_eq!(label("Digit7"), "7");
        assert_eq!(label("Backquote"), "`");
        assert_eq!(label("F11"), "F11");
        assert_eq!(label("Numpad5"), "Num 5");
        assert_eq!(label("NumpadAdd"), "Num +");
        assert_eq!(label("Space"), "Space");
        assert_eq!(label("ShiftLeft"), "Left Shift");
        assert_eq!(label("MouseRight"), "Right click");
        assert!(takes_key_cap("KeyQ") && takes_key_cap("Backquote") && takes_key_cap("Digit2"));
        assert!(!takes_key_cap("Space") && !takes_key_cap("Numpad1") && !takes_key_cap("MouseX1"));
    }
}
