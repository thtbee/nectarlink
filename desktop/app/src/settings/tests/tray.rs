// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn every_tray_click_takes_every_action() {
    let keys = [
        "open",
        "toggle_window",
        "command_palette",
        "flyout",
        "shelf",
        "send_files",
        "mirror",
        "menu",
        "play_pause",
        "previous",
        "next",
        "skip_back",
        "skip_forward",
        "player_app",
        "page:messages",
        "page:calls",
        "page:notifications",
        "page:photos",
        "page:apps",
        "page:deck",
        "none",
    ];
    assert_eq!(keys.len(), TrayClickAction::ALL.len());
    for key in keys {
        assert_eq!(TrayClickAction::parse(key).map(TrayClickAction::key), Some(key));
        assert_eq!(normalize_tray_left_click(key), key);
        assert_eq!(normalize_tray_double_click(key), key);
        assert_eq!(normalize_tray_middle_click(&key.to_uppercase()), key);
        assert_eq!(normalize_tray_middle_double_click(key), key);
        assert_eq!(normalize_media_tray_left_click(key), key);
        assert_eq!(normalize_media_tray_double_click(key), key);
        assert_eq!(normalize_media_tray_middle_click(key), key);
        assert_eq!(normalize_media_tray_middle_double_click(key), key);
    }
    assert_eq!(TrayClickAction::parse(" Mirror "), Some(TrayClickAction::Mirror));
    assert_eq!(TrayClickAction::parse("volume"), None);
    assert_eq!(TrayClickAction::parse("page:settings"), None);
    assert_eq!(normalize_tray_double_click("bogus"), "open");
    assert_eq!(normalize_tray_middle_click(""), "none");
    assert_eq!(normalize_tray_middle_double_click("bogus"), "none");
    // The live value is read back by its place in the list.
    for (i, action) in TrayClickAction::ALL.iter().enumerate() {
        assert_eq!(*action as usize, i);
        // Only the page jumps name a page, and each its own.
        match action.page() {
            Some(page) => assert_eq!(action.key(), format!("page:{page}")),
            None => assert!(!action.key().starts_with("page:"), "{}", action.key()),
        }
    }
}

#[test]
fn a_skip_is_one_of_the_offered_lengths() {
    for seconds in SKIP_SECONDS {
        assert_eq!(normalize_skip_seconds(seconds), seconds);
    }
    for other in [0, 7, 60, u16::MAX] {
        assert_eq!(normalize_skip_seconds(other), 10);
    }
}

#[test]
fn a_double_click_from_before_914_keeps_what_it_did() {
    let dir = tempfile::tempdir().unwrap();
    // A left-click on Now playing: a double-click added nothing, and one click mustn't wait.
    fs::write(dir.path().join(FILE_NAME), r#"{ "trayLeftClick": "flyout" }"#).unwrap();
    let old = Settings::load(dir.path());
    assert_eq!(old.tray_double_click, "none");
    // A middle-click kept running at once: a middle double-click does nothing.
    assert_eq!(old.tray_middle_double_click, "none");
    // A left-click that opened NectarLink: a double-click opened it too.
    fs::write(dir.path().join(FILE_NAME), r#"{ "trayLeftClick": "open" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).tray_double_click, "open");
    // Once chosen, the choice is kept whatever the left-click does.
    fs::write(dir.path().join(FILE_NAME), r#"{ "trayLeftClick": "flyout", "trayDoubleClick": "open" }"#)
        .unwrap();
    assert_eq!(Settings::load(dir.path()).tray_double_click, "open");
}

#[test]
fn hide_tray_icon_defaults_off_round_trips_and_updates_runtime() {
    let _store = ScopedStore::new();
    let dir = tempfile::tempdir().unwrap();

    // Off by default, and absent in older settings files.
    assert!(!Settings::default().hide_tray_icon);
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert!(!Settings::load(dir.path()).hide_tray_icon);

    // Snake-case alias is accepted too.
    fs::write(dir.path().join(FILE_NAME), r#"{ "hide_tray_icon": true }"#).unwrap();
    assert!(Settings::load(dir.path()).hide_tray_icon);

    // Round-trips as camelCase "hideTrayIcon".
    let hidden = Settings { hide_tray_icon: true, ..Settings::default() };
    hidden.save(dir.path()).unwrap();
    let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(text.contains("\"hideTrayIcon\": true"), "{text}");
    let reloaded = Settings::load(dir.path());
    assert!(reloaded.hide_tray_icon);

    // Applying settings and toggling at runtime updates the tray's hidden state at once.
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    let _tray_lock = crate::platform::tray::HIDDEN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    reloaded.apply_runtime();
    assert!(hide_tray_icon());
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    assert!(crate::platform::tray::is_hidden());

    set_hide_tray_icon(false);
    assert!(!hide_tray_icon());
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    assert!(!crate::platform::tray::is_hidden());
}

#[test]
fn the_media_trays_hover_reads_as_off_or_the_flyout() {
    assert_eq!(normalize_media_tray_hover(""), "flyout");
    assert_eq!(normalize_media_tray_hover(" OFF "), "off");
    assert_eq!(parse_media_tray_hover("off"), TrayHoverAction::Off);
    assert_eq!(parse_media_tray_hover("flyout"), TrayHoverAction::Flyout);
}
