// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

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
    assert!(parse_hotkey("Ctrl+C").is_none(), "copying stays with the apps");
    assert!(parse_hotkey("Shift+H").is_none());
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
fn visibility_action_reconciles_hidden_preference_with_registration() {
    assert_eq!(visibility_action(false, false), VisibilityAction::Add);
    assert_eq!(visibility_action(true, true), VisibilityAction::Remove);
    assert_eq!(visibility_action(true, false), VisibilityAction::Keep);
    assert_eq!(visibility_action(false, true), VisibilityAction::Keep);
}

#[test]
fn hidden_flag_toggles_without_a_tray_window_and_clears_anchor() {
    let _guard = HIDDEN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_hidden(true);
    assert!(is_hidden());
    assert_eq!(tray_anchor(), None);
    set_hidden(false);
    assert!(!is_hidden());
}

/// #1923: a window of this app whose thread is busy held up the window's own thread,
/// which only looked for another one.
#[test]
fn looking_for_a_window_waits_for_no_other_thread() {
    use std::sync::mpsc;
    const BUSY: PCWSTR = w!("nl-test-window-of-a-busy-thread");
    let (made, ready) = mpsc::channel();
    let (go, busy) = mpsc::channel::<()>();
    let owner = std::thread::spawn(move || {
        // SAFETY: a hidden window of a class Windows has, which goes with this thread.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                BUSY,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
        };
        made.send(window.is_ok()).unwrap();
        // It takes no messages meanwhile.
        let _ = busy.recv_timeout(Duration::from_secs(60));
    });
    assert!(ready.recv().unwrap(), "the window is made");
    let (found, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let title = "nl-test-window-of-a-busy-thread";
        let _ = found.send(find_own_window_by_title(title).is_some());
    });
    let answered = answer.recv_timeout(Duration::from_secs(20));
    go.send(()).unwrap();
    owner.join().unwrap();
    assert_eq!(answered, Ok(true), "found, without an answer from its thread");
}
