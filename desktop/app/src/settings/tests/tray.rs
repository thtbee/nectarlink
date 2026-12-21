// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn tray_action_defaults_keep_existing_behavior() {
    let dir = tempfile::tempdir().unwrap();
    // Legacy settings file without any tray action keys.
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    let loaded = Settings::load(dir.path());
    assert_eq!(loaded.tray_left_click, "open");
    assert_eq!(loaded.tray_double_click, "open");
    assert_eq!(loaded.tray_middle_click, "none");
    assert_eq!(loaded.tray_middle_double_click, "none");
    assert_eq!(loaded.tray_wheel, "none");
    assert_eq!(loaded.tray_hover, "off");
    assert_eq!(Settings::default().tray_double_click, "open");
    assert_eq!(Settings::default().tray_middle_double_click, "none");

    // Unknown values sanitize back to the safe defaults.
    fs::write(
        dir.path().join(FILE_NAME),
        r#"{ "trayLeftClick": "bogus", "trayDoubleClick": "bogus", "trayMiddleClick": "bogus", "trayMiddleDoubleClick": "bogus", "trayWheel": "bogus", "trayHover": "bogus" }"#,
    )
    .unwrap();
    let sanitized = Settings::load(dir.path());
    assert_eq!(sanitized.tray_left_click, "open");
    assert_eq!(sanitized.tray_double_click, "open");
    assert_eq!(sanitized.tray_middle_click, "none");
    assert_eq!(sanitized.tray_middle_double_click, "none");
    assert_eq!(sanitized.tray_wheel, "none");
    assert_eq!(sanitized.tray_hover, "off");

    // Valid values round-trip cleanly.
    let custom = Settings {
        tray_left_click: "flyout".into(),
        tray_double_click: "send_files".into(),
        tray_middle_click: "play_pause".into(),
        tray_middle_double_click: "toggle_window".into(),
        tray_wheel: "volume".into(),
        tray_hover: "flyout".into(),
        ..Default::default()
    };
    custom.save(dir.path()).unwrap();
    let reloaded = Settings::load(dir.path());
    assert_eq!(reloaded.tray_left_click, "flyout");
    assert_eq!(reloaded.tray_double_click, "send_files");
    assert_eq!(reloaded.tray_middle_click, "play_pause");
    assert_eq!(reloaded.tray_middle_double_click, "toggle_window");
    assert_eq!(reloaded.tray_wheel, "volume");
    assert_eq!(reloaded.tray_hover, "flyout");
}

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
fn the_media_tray_hover_keeps_now_playing_and_is_its_own() {
    let dir = tempfile::tempdir().unwrap();
    // A file from before #1241: the media icon opened Now playing on hover.
    fs::write(dir.path().join(FILE_NAME), r#"{ "mediaTray": true, "trayHover": "off" }"#).unwrap();
    let old = Settings::load(dir.path());
    assert_eq!(old.media_tray_hover, "flyout");
    assert_eq!(old.tray_hover, "off", "the main icon's hover stays off");
    assert_eq!(Settings::default().media_tray_hover, "flyout");
    assert_eq!(Settings::default().tray_hover, "off");

    // Anything unknown is Now playing, as before the setting.
    fs::write(dir.path().join(FILE_NAME), r#"{ "mediaTrayHover": "bogus" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).media_tray_hover, "flyout");
    assert_eq!(normalize_media_tray_hover(""), "flyout");
    assert_eq!(normalize_media_tray_hover(" OFF "), "off");
    assert_eq!(parse_media_tray_hover("off"), TrayHoverAction::Off);
    assert_eq!(parse_media_tray_hover("flyout"), TrayHoverAction::Flyout);

    // Off round-trips, apart from the main icon's.
    let custom =
        Settings { media_tray_hover: "off".into(), tray_hover: "flyout".into(), ..Settings::default() };
    custom.save(dir.path()).unwrap();
    let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(text.contains("\"mediaTrayHover\": \"off\""), "{text}");
    let reloaded = Settings::load(dir.path());
    assert_eq!(reloaded.media_tray_hover, "off");
    assert_eq!(reloaded.tray_hover, "flyout");
}

#[test]
fn the_media_tray_clicks_keep_what_they_did_and_add_previous() {
    let dir = tempfile::tempdir().unwrap();
    // A file from before #1100: play or pause, next, and now previous on a middle double-click.
    fs::write(dir.path().join(FILE_NAME), r#"{ "mediaTray": true }"#).unwrap();
    let old = Settings::load(dir.path());
    assert_eq!(old.media_tray_left_click, "play_pause");
    assert_eq!(old.media_tray_double_click, "play_pause", "one click never waits");
    assert_eq!(old.media_tray_middle_click, "next");
    assert_eq!(old.media_tray_middle_double_click, "previous");
    let def = Settings::default();
    assert_eq!(
        [
            def.media_tray_left_click.as_str(),
            def.media_tray_double_click.as_str(),
            def.media_tray_middle_click.as_str(),
            def.media_tray_middle_double_click.as_str(),
        ],
        ["play_pause", "play_pause", "next", "previous"]
    );
    // The main icon's clicks are their own.
    assert_eq!(def.tray_left_click, "open");

    fs::write(
        dir.path().join(FILE_NAME),
        r#"{ "mediaTrayLeftClick": "bogus", "mediaTrayDoubleClick": "", "mediaTrayMiddleClick": "bogus", "mediaTrayMiddleDoubleClick": "bogus" }"#,
    )
    .unwrap();
    let sanitized = Settings::load(dir.path());
    assert_eq!(sanitized.media_tray_left_click, "play_pause");
    assert_eq!(sanitized.media_tray_double_click, "play_pause");
    assert_eq!(sanitized.media_tray_middle_click, "next");
    assert_eq!(sanitized.media_tray_middle_double_click, "previous");

    let custom = Settings {
        media_tray_left_click: "player_app".into(),
        media_tray_double_click: "flyout".into(),
        media_tray_middle_click: "next".into(),
        media_tray_middle_double_click: "none".into(),
        ..Settings::default()
    };
    custom.save(dir.path()).unwrap();
    let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(text.contains("\"mediaTrayLeftClick\": \"player_app\""), "{text}");
    let reloaded = Settings::load(dir.path());
    assert_eq!(reloaded.media_tray_left_click, "player_app");
    assert_eq!(reloaded.media_tray_double_click, "flyout");
    assert_eq!(reloaded.media_tray_middle_click, "next");
    assert_eq!(reloaded.media_tray_middle_double_click, "none");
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
