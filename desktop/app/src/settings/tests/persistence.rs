// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn changes_at_once_to_different_settings_both_stay() {
    let dir = tempfile::tempdir().unwrap();
    const ROUNDS: u32 = 50;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..ROUNDS {
                Settings::update(dir.path(), |s| s.star_prompt_minutes += 1).unwrap();
            }
        });
        scope.spawn(|| {
            for _ in 0..ROUNDS {
                Settings::update(dir.path(), |s| s.community_prompt_at += 1).unwrap();
            }
        });
    });
    let saved = Settings::load(dir.path());
    assert_eq!(saved.star_prompt_minutes, ROUNDS);
    assert_eq!(saved.community_prompt_at, u64::from(ROUNDS));
}

#[test]
fn an_update_that_changes_nothing_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    Settings::update(dir.path(), |_| {}).unwrap();
    assert!(!Settings::path(dir.path()).exists());
    Settings::update(dir.path(), |s| s.walkthrough_completed = true).unwrap();
    assert!(Settings::load(dir.path()).walkthrough_completed);
}

#[cfg(unix)]
#[test]
fn settings_and_token_files_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    // A leftover file from before keeps its mode unless it's reset.
    let leftover = dir.path().join("settings.json.tmp");
    fs::write(&leftover, "{}").unwrap();
    fs::set_permissions(&leftover, fs::Permissions::from_mode(0o644)).unwrap();
    Settings::default().save(dir.path()).unwrap();
    let mode = fs::metadata(Settings::path(dir.path())).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let token = crate::local_api::write_token_file(dir.path(), 1234, &"a".repeat(64)).unwrap();
    assert_eq!(fs::metadata(token).unwrap().permissions().mode() & 0o777, 0o600);
}

/// The settings files set aside in `dir`, by name.
pub(super) fn set_aside(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.file_name().unwrap().to_string_lossy().starts_with("desktop-settings.old-"))
        .collect();
    files.sort();
    files
}

/// The settings at the app's start, and what was wrong.
fn start(dir: &Path) -> (Settings, Option<Trouble>) {
    let _store = ScopedStore::new();
    let settings = (*saved(dir)).clone();
    let trouble = take_trouble();
    assert_eq!(take_trouble(), None, "said once");
    (settings, trouble)
}

#[test]
fn missing_fields_take_defaults() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "graphite" }"#).unwrap();
    let (loaded, trouble) = start(dir.path());
    assert_eq!((loaded.theme, trouble), (Theme::Graphite, None));
    assert_eq!(loaded.seed, "wallpaper");
    assert!(set_aside(dir.path()).is_empty());
}

#[test]
fn a_value_that_doesnt_fit_costs_that_setting_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    let rule = |id: &str| {
        serde_json::json!({
            "id": id, "phoneId": "abc", "phoneFolder": "DCIM", "pcFolder": "D:/Phone",
            "mode": "two_way", "enabled": true,
        })
    };
    let mut broken = rule("b");
    broken["enabled"] = "yes".into();
    let text = serde_json::json!({
        "theme": "graphite",
        "autoClipboard": "off",
        "clipboardHistory": false,
        "daily_count": 0,
        "agentReadOnly": null,
        "mirrorFps": "fast",
        "webcamHeight": 1080,
        "timelineRetentionDays": -1,
        "notificationHistoryDays": "week",
        "deviceNicknames": { "abc": "Work", "def": 7 },
        "pinnedApps": { "abc": ["com.example.mail", 5], "def": "all" },
        "besideOptions": { "abc": { "dwellMs": "long", "zoneHeight": 40 } },
        "shelfGeometry": [1, 2, 3],
        "folderSyncRules": [rule("a"), broken, rule("c")],
        "fromANewerVersion": { "any": "thing" },
    })
    .to_string();
    fs::write(&path, &text).unwrap();

    let read = Settings::load(dir.path());
    assert!(set_aside(dir.path()).is_empty(), "only looked at");
    assert_eq!(fs::read_to_string(&path).unwrap(), text);

    let (s, trouble) = start(dir.path());
    assert_eq!(s, read);
    assert_eq!(trouble, Some(Trouble::SomeLost));
    assert_eq!((s.theme, s.webcam_height, s.clipboard_history), (Theme::Graphite, 1080, false));
    assert_eq!((s.mirror_fps, s.shelf_geometry), (60, None), "lost: the default");
    assert!(!s.auto_clipboard && !s.daily_count && s.agent_read_only, "lost: the quieter side");
    assert_eq!((s.timeline_retention_days, s.notification_history_days), (0, 30), "nothing is deleted");
    assert_eq!(s.device_nicknames, [("abc".to_owned(), "Work".to_owned())].into());
    assert_eq!(s.pinned_apps, [("abc".to_owned(), vec!["com.example.mail".to_owned()])].into());
    assert_eq!(s.beside_options["abc"].zone_height, 40);
    let rules: Vec<&str> = s.folder_sync_rules.iter().map(|rule| rule.id.as_str()).collect();
    assert_eq!(rules, ["a", "c"], "a rule with a part missing goes whole");

    // The original stays as it was, and the next start has nothing to say.
    let aside = set_aside(dir.path());
    assert_eq!(aside.len(), 1);
    assert_eq!(fs::read_to_string(&aside[0]).unwrap(), text);
    assert_eq!(start(dir.path()), (s, None));
    assert_eq!(set_aside(dir.path()), aside);

    // The next one that can't be read doesn't replace it.
    fs::write(&path, r#"{ "uiScale": [] }"#).unwrap();
    assert_eq!(start(dir.path()).1, Some(Trouble::SomeLost));
    assert_eq!(set_aside(dir.path()).len(), 2);
    assert_eq!(fs::read_to_string(&aside[0]).unwrap(), text);
}

#[test]
fn an_app_missing_from_the_ones_kept_out_stops_the_clipboard() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    fs::write(&path, r#"{ "clipboardExcludedApps": ["KeePassXC.exe", 3] }"#).unwrap();
    let (s, _) = start(dir.path());
    assert_eq!(s.clipboard_excluded_apps, ["KeePassXC.exe"]);
    assert!(!s.auto_clipboard && !s.clipboard_history);
}

#[test]
fn a_setting_under_two_names_is_the_newer_one() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join(FILE_NAME),
        r#"{ "accent": "ocean", "seed": "honey", "autoClipboard": false }"#,
    )
    .unwrap();
    let (s, trouble) = start(dir.path());
    assert_eq!((s.seed.as_str(), s.auto_clipboard, trouble), ("honey", false, None));
}

#[test]
fn half_a_file_gives_way_to_the_last_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    Settings::update(dir.path(), |s| {
        s.auto_clipboard = false;
        s.theme = Theme::Hive;
    })
    .unwrap();
    Settings::update(dir.path(), |s| s.daily_count = false).unwrap();
    let whole = fs::read(&path).unwrap();
    // What a power cut can leave: a part of it, zeros, nothing at all, or no file.
    for left in [Some(whole[..whole.len() / 2].to_vec()), Some(vec![0; whole.len()]), Some(Vec::new()), None]
    {
        match &left {
            Some(bytes) => fs::write(&path, bytes).unwrap(),
            None => fs::remove_file(&path).unwrap(),
        }
        let (s, trouble) = start(dir.path());
        assert_eq!(trouble, Some(Trouble::FromCopy));
        assert!(!s.auto_clipboard && !s.daily_count && s.theme == Theme::Hive);
        assert_eq!(fs::read(&path).unwrap(), whole, "put right");
        assert_eq!(start(dir.path()).1, None);
    }
    assert_eq!(set_aside(dir.path()).len(), 3);
}

#[test]
fn a_broken_file_without_a_copy_shares_nothing() {
    for bytes in [b"{ not json".as_slice(), b"[]", &[0xFF, 0xFE, 0x00]] {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE_NAME), bytes).unwrap();
        let (s, trouble) = start(dir.path());
        assert_eq!(trouble, Some(Trouble::StartedOver));
        assert!(!s.auto_clipboard && !s.clipboard_history && !s.daily_count);
        assert_eq!(fs::read(&set_aside(dir.path())[0]).unwrap(), bytes);
        assert_eq!(start(dir.path()), (s, None));
    }
}

#[test]
fn the_copy_follows_what_another_version_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    Settings::update(dir.path(), |s| s.theme = Theme::Hive).unwrap();
    // 0.1.7 ran meanwhile and saved the file, not the copy.
    fs::write(&path, r#"{ "theme": "glass" }"#).unwrap();
    assert_eq!(start(dir.path()).1, None);
    fs::write(&path, "{").unwrap();
    assert_eq!(start(dir.path()).0.theme, Theme::Glass);
}

#[test]
fn only_so_many_files_are_set_aside() {
    let dir = tempfile::tempdir().unwrap();
    for n in 0..15 {
        fs::write(dir.path().join(FILE_NAME), format!("{{ broken {n}")).unwrap();
        start(dir.path());
    }
    assert_eq!(set_aside(dir.path()).len(), 10);
}

#[test]
fn loads_every_historical_settings_json_from_git_history() {
    let dir = tempfile::tempdir().unwrap();

    // 1. Commit d16a106 (initial desktop app: theme, seed, colorMode, backdrop, closeToTray)
    let snap_d16a106 = r#"{
            "theme": "bloom",
            "seed": "honey",
            "colorMode": "dark",
            "backdrop": false,
            "closeToTray": false
        }"#;
    fs::write(dir.path().join(FILE_NAME), snap_d16a106).unwrap();
    let s = Settings::load(dir.path());
    assert_eq!(s.theme, Theme::Bloom);
    assert_eq!(s.seed, "honey");
    assert_eq!(s.color_mode, ColorMode::Dark);
    assert!(!s.backdrop);
    assert!(!s.close_to_tray);
    // A file saved before the setting existed takes the platform's default.
    assert_eq!(s.tray_one_colour, cfg!(target_os = "macos"));
    assert!(s.auto_clipboard);
    assert!(!s.local_api_enabled);
    assert_eq!(s.local_api_port, 53320);

    // 2. Commit 351fa06 (+ autoClipboard) & c1a04dd (+ sendToMenu) & 4659bd9 (+ startWithWindows)
    let snap_4659bd9 = r#"{
            "theme": "graphite",
            "seed": "wallpaper",
            "colorMode": "light",
            "backdrop": true,
            "closeToTray": true,
            "autoClipboard": false,
            "sendToMenu": false,
            "startWithWindows": true
        }"#;
    fs::write(dir.path().join(FILE_NAME), snap_4659bd9).unwrap();
    let s = Settings::load(dir.path());
    assert_eq!(s.theme, Theme::Graphite);
    assert_eq!(s.color_mode, ColorMode::Light);
    assert!(!s.auto_clipboard);
    assert!(!s.send_to_menu);
    assert_eq!(s.start_with_windows, Some(true));

    // 3. Commit 636da6f (+ autoUpdate) & 7a26adf (+ batteryAlerts) & f287fb8 (+ recordingsFolder, recordingsFormat)
    let snap_f287fb8 = r#"{
            "theme": "bloom",
            "seed": "sage",
            "colorMode": "system",
            "backdrop": true,
            "closeToTray": true,
            "autoClipboard": true,
            "sendToMenu": true,
            "autoUpdate": false,
            "batteryAlerts": false,
            "recordingsFolder": "C:\\Users\\Test\\Recordings",
            "recordingsFormat": "flac"
        }"#;
    fs::write(dir.path().join(FILE_NAME), snap_f287fb8).unwrap();
    let s = Settings::load(dir.path());
    assert!(!s.auto_update);
    assert!(!s.battery_alerts);
    assert_eq!(s.recordings_folder, Some(PathBuf::from(r"C:\Users\Test\Recordings")));
    assert_eq!(s.recordings_format, RecordingFormat::Flac);

    // 4. Commit 45b5681 (+ webcamPhone, webcamHeight, webcamMirror)
    let snap_45b5681 = r#"{
            "theme": "bloom",
            "seed": "wallpaper",
            "colorMode": "system",
            "backdrop": true,
            "closeToTray": true,
            "autoClipboard": true,
            "sendToMenu": true,
            "autoUpdate": true,
            "batteryAlerts": true,
            "recordingsFormat": "mp3",
            "webcamPhone": "abababababababababababababababababababababababababababababababab",
            "webcamHeight": 1080,
            "webcamMirror": true
        }"#;
    fs::write(dir.path().join(FILE_NAME), snap_45b5681).unwrap();
    let s = Settings::load(dir.path());
    assert_eq!(s.webcam_height, 1080);
    assert!(s.webcam_mirror);
    assert_eq!(s.recordings_format, RecordingFormat::Mp3);

    // 5. Commit e9176d5 (+ clipboardHistory, autoCopyOtp, pauseMediaOnCall, syncDnd) & 9520c59 (+ suggestClipboardActions)
    let snap_9520c59 = r#"{
            "theme": "bloom",
            "seed": "lavender",
            "colorMode": "dark",
            "backdrop": true,
            "closeToTray": true,
            "autoClipboard": true,
            "clipboardHistory": false,
            "suggestClipboardActions": false,
            "autoCopyOtp": true,
            "pauseMediaOnCall": false,
            "syncDnd": true,
            "sendToMenu": true,
            "autoUpdate": true,
            "batteryAlerts": true,
            "recordingsFormat": "wav",
            "webcamHeight": 720,
            "webcamMirror": false
        }"#;
    fs::write(dir.path().join(FILE_NAME), snap_9520c59).unwrap();
    let s = Settings::load(dir.path());
    assert!(!s.clipboard_history);
    assert!(!s.suggest_clipboard_actions);
    assert!(s.auto_copy_otp);
    assert!(s.clear_copied_otp, "a code copied automatically is cleared unless turned off");
    assert!(!s.type_otp_hotkey_on);
    assert!(!s.pause_media_on_call);
    assert_eq!(s.call_media, "nothing", "media that didn't pause for calls is left alone");
    assert!(s.call_media_skip_quiet);
    assert!(s.sync_dnd);

    // 6. Commit 9e2154b (+ timelineRetentionDays) & 70da2e8 (+ continuity/palette hotkeys) & ebe0012 (+ shelfHotkey)
    let snap_ebe0012 = r#"{
            "theme": "graphite",
            "seed": "phone",
            "colorMode": "dark",
            "backdrop": false,
            "closeToTray": true,
            "autoClipboard": true,
            "clipboardHistory": true,
            "suggestClipboardActions": true,
            "autoCopyOtp": false,
            "pauseMediaOnCall": true,
            "syncDnd": false,
            "sendToMenu": true,
            "autoUpdate": true,
            "batteryAlerts": true,
            "recordingsFormat": "m4a",
            "webcamHeight": 1080,
            "webcamMirror": false,
            "timelineRetentionDays": 365,
            "continuityPhotoHotkey": "Ctrl+Shift+C",
            "continuityScanHotkey": "Ctrl+Shift+D",
            "commandPaletteHotkey": "Ctrl+Alt+Space",
            "shelfHotkey": "Ctrl+Alt+S"
        }"#;
    fs::write(dir.path().join(FILE_NAME), snap_ebe0012).unwrap();
    let s = Settings::load(dir.path());
    assert_eq!(s.theme, Theme::Graphite);
    assert_eq!(s.seed, "phone");
    assert_eq!(s.timeline_retention_days, 365);
    assert_eq!(s.continuity_photo_hotkey, "Ctrl+Shift+C");
    assert_eq!(s.continuity_scan_hotkey, "Ctrl+Shift+D");
    assert_eq!(s.command_palette_hotkey, "Ctrl+Alt+Space");
    assert_eq!(s.shelf_hotkey, "Ctrl+Alt+S");
    assert!(!s.local_api_enabled);
    assert_eq!(s.local_api_port, 53320);

    // 7. Legacy snake_case & unknown extra fields from early prototypes (f3bf03d, 7f276f2, 8d46bb6, f26b368, 0f5b58a, ef738f1, fa9ddca)
    let legacy_snake = r#"{
            "theme": "graphite",
            "accent": "ocean",
            "download_dir": "C:\\Downloads",
            "start_with_windows": true,
            "start_minimized": false,
            "close_to_tray": false,
            "clipboard_sync": false,
            "clipboard_images": true,
            "notifications": true,
            "quiet_hours_enabled": false,
            "blocked_apps": ["com.example.spam"],
            "smart_otp": true,
            "smart_otp_auto_copy": true,
            "auto_pause_media": false,
            "auto_mute_on_call": false,
            "webcam_resolution": "1080p",
            "webcam_fps": 30,
            "away_mode": true,
            "relay_url": null,
            "localsend": false,
            "shelf_enabled": true,
            "handoff_links": true,
            "universal_input_edge": "right",
            "onboarding_completed": true,
            "dismissed_banners": [],
            "collapsed_notif_apps": []
        }"#;
    fs::write(dir.path().join(FILE_NAME), legacy_snake).unwrap();
    let s = Settings::load(dir.path());
    assert_eq!(s.theme, Theme::Graphite);
    assert_eq!(s.seed, "ocean");
    assert_eq!(s.start_with_windows, Some(true));
    assert!(!s.close_to_tray);
    assert!(!s.auto_clipboard);
    assert!(s.auto_copy_otp);
    assert!(!s.pause_media_on_call);
    assert_eq!(s.call_media, "nothing");

    // 8. Empty `{}` object and unknown legacy enum values (`"theme": "sepia"`, `"accent": "ultraviolet"`)
    // A settings file, even an empty one, is an existing install: the
    // first close doesn't ask (#814).
    fs::write(dir.path().join(FILE_NAME), "{}").unwrap();
    assert_eq!(Settings::load(dir.path()), Settings { close_choice_made: true, ..Settings::default() });

    let unknown_enums = r#"{
            "theme": "sepia",
            "accent": "ultraviolet",
            "colorMode": "solarized",
            "recordingsFormat": "ogg"
        }"#;
    fs::write(dir.path().join(FILE_NAME), unknown_enums).unwrap();
    let s = Settings::load(dir.path());
    assert_eq!(s.theme, Theme::Bloom);
    assert_eq!(s.seed, "ultraviolet");
    assert_eq!(s.color_mode, ColorMode::System);
    assert_eq!(s.recordings_format, RecordingFormat::M4a);

    // 9. 0.1.7 (+ homeLayouts, #476): a layout that can't be read costs only
    // itself, and a file from before has none (every phone gets the default).
    let snap_home = r#"{
            "theme": "bloom",
            "homeLayouts": {
                "0a0b": { "v": 1, "columns": 1, "cards": [
                    { "id": "device", "lane": 0, "size": "s" },
                    { "id": "notifications", "lane": 0, "size": "l", "wide": true }
                ] },
                "0c0d": { "v": 1, "cards": "broken" }
            }
        }"#;
    fs::write(dir.path().join(FILE_NAME), snap_home).unwrap();
    let s = Settings::load(dir.path());
    assert_eq!(s.theme, Theme::Bloom);
    let catalog = crate::home_layout::Catalog::phone();
    let saved = s.home_layouts.get("0a0b", &catalog);
    assert_eq!(saved.columns, 1);
    assert_eq!(saved.card("device").unwrap().size, crate::home_layout::Size::S);
    assert!(saved.card("notifications").unwrap().wide);
    // Saved in columns, it comes onto the free-form grid as it looked:
    // one column is every column of the grid.
    assert_eq!(saved.grid, crate::home_layout::GRID_COLUMNS);
    assert!(saved.cards.iter().all(|c| (c.x, c.w) == (0, crate::home_layout::GRID_COLUMNS)));
    // The cards the file didn't have come back after their neighbors, with a New pill.
    assert!(saved.card("chat").unwrap().fresh);
    assert_eq!(saved.cards.len(), catalog.default.cards.len());
    assert_eq!(s.home_layouts.get("0c0d", &catalog), catalog.default);
    assert_eq!(s.home_layouts.corrupt.as_deref(), Some(r#"{"cards":"broken","v":1}"#));
    assert!(Settings::default().home_layouts.is_empty());
}

#[test]
fn a_saved_color_tile_moves_to_the_menu_bar_default_once_on_a_mac() {
    let dir = tempfile::tempdir().unwrap();
    // Saved before the default changed: every field was written, this one included.
    fs::write(dir.path().join(FILE_NAME), r#"{"trayOneColour": false}"#).unwrap();
    let s = Settings::load(dir.path());
    assert_eq!(s.tray_one_colour, cfg!(target_os = "macos"));
    assert!(s.tray_icon_default_applied);
    // The choice made afterwards, saved with the marker, is kept.
    fs::write(dir.path().join(FILE_NAME), r#"{"trayOneColour": false, "trayIconDefaultApplied": true}"#)
        .unwrap();
    assert!(!Settings::load(dir.path()).tray_one_colour);
    // No file: the default, already moved.
    let fresh = tempfile::tempdir().unwrap();
    let d = Settings::load(fresh.path());
    assert_eq!(d.tray_one_colour, cfg!(target_os = "macos"));
    assert!(d.tray_icon_default_applied);
}

#[test]
fn defaults_save_every_key_except_the_ones_left_out_when_empty() {
    let saved = serde_json::to_value(Settings::default()).unwrap();
    assert_eq!(sorted_keys(&saved), ALWAYS_SAVED_KEYS);
    let mut all: Vec<&str> = ALWAYS_SAVED_KEYS.iter().chain(SAVED_WHEN_SET_KEYS.iter()).copied().collect();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), ALWAYS_SAVED_KEYS.len() + SAVED_WHEN_SET_KEYS.len(), "a key is in both lists");
}

#[test]
fn a_saved_file_keeps_every_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = Settings::path(dir.path());
    // Defaults everywhere (they are what sanitizing leaves as they are),
    // plus a value for every field that is left out of the file when empty.
    let full = Settings {
        media_player_custom_order: vec!["spotify".into()],
        keep_screen_off: vec!["abc".to_owned()],
        device_nicknames: std::collections::HashMap::from([("abc".to_owned(), "Work phone".to_owned())]),
        pinned_apps: std::collections::HashMap::from([(
            "abc".to_owned(),
            vec!["com.example.notes".to_owned()],
        )]),
        hidden_apps: std::collections::HashMap::from([(
            "abc".to_owned(),
            vec!["com.example.games".to_owned()],
        )]),
        shared_hidden_apps: Some(vec!["com.example.shop".to_owned()]),
        shared_pinned_apps: Some(vec!["com.example.mail".to_owned()]),
        apps_hide_off: vec!["abc".to_owned()],
        incognito_until: Some(1_800_000_000),
        home_layouts: {
            let catalog = crate::home_layout::Catalog::phone();
            let mut layouts = crate::home_layout::HomeLayouts::default();
            let hidden = catalog
                .default
                .apply(&crate::home_layout::Op::Hide { card: "chat".into() }, &catalog)
                .unwrap();
            layouts.set("abc", hidden);
            layouts.set(crate::home_layout::DEFAULT_PHONE, catalog.default.clone());
            layouts.corrupt = Some("{\"cards\":7}".into());
            layouts
        },
        rail_devices: vec!["def".to_owned(), "abc".to_owned()],
        rail_pages: vec![
            "messages".to_owned(),
            "notifications".to_owned(),
            "calls".to_owned(),
            "photos".to_owned(),
            "apps".to_owned(),
            "deck".to_owned(),
            "guide".to_owned(),
            "adb".to_owned(),
        ],
        hidden_rail_pages: vec!["deck".to_owned()],
        shelf_device: Some("ybndrfg8".to_owned()),
        shelf_geometry: Some([20, 100, 440, 600]),
        start_with_windows: Some(true),
        recordings_folder: Some(PathBuf::from("recordings")),
        webcam_phone: Some("abc".to_owned()),
        phone_mic_output: Some("{0.0.0.00000000}.{cable}".into()),
        phone_mic_phone: Some("abc".to_owned()),
        call_mic: Some("{0.0.1.00000000}.{headset}".into()),
        call_speaker: Some("{0.0.0.00000000}.{headset}".into()),
        webcam_file: Some("clip.mp4".into()),
        received_folder: Some(PathBuf::from("received")),
        phones_folder: Some(PathBuf::from("phones")),
        clipboard_excluded_apps: vec!["KeePassXC.exe".into()],
        clipboard_history_excluded_apps: vec!["Signal.exe".into()],
        beside_places: vec![BesidePlace {
            device: "abc".into(),
            side: "left".into(),
            monitor: "monitor-1".into(),
            off: false,
        }],
        beside_left_out: vec!["monitor-2".into()],
        phone_beside: "abc".into(),
        phone_beside_side: "left".into(),
        phone_beside_last: "abc".into(),
        beside_options: std::collections::HashMap::from([(
            "abc".to_owned(),
            BesideDeviceOptions {
                zone_position: "middle".into(),
                zone_height: 25,
                dwell_ms: 0,
                drag_to_scroll: true,
                mac_keys: "own".into(),
                mac_ctrl: "control".into(),
                mac_win: "option".into(),
                mac_alt: "option".into(),
                ..Default::default()
            },
        )]),
        folder_sync_rules: vec![crate::folder_sync::FolderSyncRule {
            id: "rule".into(),
            phone_id: "abc".into(),
            phone_folder: "DCIM/Camera".into(),
            pc_folder: "photos".into(),
            mode: crate::folder_sync::MODE_TWO_WAY.into(),
            enabled: true,
            remove_deleted: true,
            ignore_patterns: vec!["*.tmp".into()],
            include_dotfiles: true,
        }],
        app_groups: vec![AppGroup {
            id: "updates".into(),
            device: "abc".into(),
            name: "Updates".into(),
            apps: vec!["com.example.a".into()],
        }],
        adb_commands: true,
        adb_saved_commands: vec![crate::adb_commands::SavedAdbCommand {
            id: "adb-1".into(),
            name: "Unlock".into(),
            command: "shell input text 4711".into(),
            commands: Vec::new(),
            keys: "Ctrl+Alt+1".into(),
        }],
        automation_rules: vec![crate::automations::AutomationRule {
            id: "rule".into(),
            name: "Quiet calls".into(),
            enabled: true,
            trigger: "call_ringing".into(),
            action_kind: "mute_pc".into(),
            action_arg: String::new(),
            device: Some("abc".into()),
        }],
        pc_audio_phone: Some("abc".into()),
        pc_audio_phones: vec!["abc".into()],
        obs_password: Some("obs".into()),
        window_screen: Some("DP-1".into()),
        window_x: Some(180),
        window_y: Some(120),
        ring_sound: Some(PathBuf::from("bell.ogg")),
        import_later: serde_json::Map::from_iter([("laterSetting".to_owned(), true.into())]),
        ..Settings::default()
    };
    let mut expected = serde_json::to_value(&full).unwrap();
    let mut all: Vec<&str> = ALWAYS_SAVED_KEYS.iter().chain(SAVED_WHEN_SET_KEYS.iter()).copied().collect();
    all.sort_unstable();
    assert_eq!(sorted_keys(&expected), all, "every field is in the file");
    assert_eq!(
        sorted_keys(&expected["shelfControls"]),
        [
            "autoCloseSeconds",
            "closeOnCopy",
            "edgeEnabled",
            "edgeHeight",
            "edgeIndicator",
            "edgeLeft",
            "edgeOffset",
            "edgeThickness",
            "pasteOnDoubleClick",
            "pinnedCollapsed",
            "showClipDevice",
        ]
    );
    assert_eq!(
        sorted_keys(&expected["besideOptions"]["abc"]),
        [
            "dragToScroll",
            "dwellMs",
            "macAlt",
            "macCtrl",
            "macKeys",
            "macWin",
            "pcKeys",
            "zoneFrom",
            "zoneHeight",
            "zonePosition",
            "zoneTo"
        ]
    );
    assert_eq!(sorted_keys(&expected["besidePlaces"][0]), ["device", "monitor", "side"]);
    assert_eq!(
        sorted_keys(&expected["folderSyncRules"][0]),
        [
            "enabled",
            "id",
            "ignorePatterns",
            "includeDotfiles",
            "mode",
            "pcFolder",
            "phoneFolder",
            "phoneId",
            "removeDeleted",
        ]
    );
    assert_eq!(
        sorted_keys(&expected["automationRules"][0]),
        ["actionArg", "actionKind", "device", "enabled", "id", "name", "trigger"]
    );

    // A newer build's keys, at the top and inside nested objects.
    let mut file = expected.clone();
    file["someFutureSetting"] = serde_json::json!(true);
    file["anotherFutureSetting"] = serde_json::json!({ "nested": [1, 2], "on": null });
    file["shelfControls"]["futureShelfOption"] = serde_json::json!(3);
    file["besideOptions"]["abc"]["futureZoneOption"] = serde_json::json!("x");
    file["folderSyncRules"][0]["futureRuleOption"] = serde_json::json!(false);
    file["automationRules"][0]["futureRuleOption"] = serde_json::json!("y");
    fs::write(&path, serde_json::to_string_pretty(&file).unwrap()).unwrap();

    // They don't stop the file from loading, and those at the top stay when it's
    // saved; every known key and value comes back exactly as it was.
    let loaded = Settings::load(dir.path());
    for key in ["someFutureSetting", "anotherFutureSetting"] {
        expected[key] = file[key].clone();
    }
    assert_eq!(loaded.newer.len(), 2);
    assert_eq!(Settings { newer: Unknown::new(), ..loaded.clone() }, full);
    assert!(set_aside(dir.path()).is_empty());
    loaded.save(dir.path()).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved, expected);

    // An update that changes nothing writes nothing, and one that does keeps
    // a newer build's key too.
    fs::write(&path, r#"{ "theme": "graphite", "someFutureSetting": 1 }"#).unwrap();
    Settings::update(dir.path(), |_| {}).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("someFutureSetting"), "{text}");
    assert!(!text.contains("seed"), "{text}");
    Settings::update(dir.path(), |s| s.amoled = true).unwrap();
    let mut saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved.as_object_mut().unwrap().remove("someFutureSetting"), Some(1.into()));
    assert_eq!(saved["theme"], "graphite");
    assert_eq!(saved["amoled"], true);
    assert_eq!(sorted_keys(&saved), ALWAYS_SAVED_KEYS);

    // A legacy snake_case name reads into its field and is saved under
    // the current name only.
    fs::write(&path, r#"{ "accent": "ocean", "close_to_tray": false, "local_api_port": 54321 }"#).unwrap();
    Settings::load(dir.path()).save(dir.path()).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["seed"], "ocean");
    assert_eq!(saved["closeToTray"], false);
    assert_eq!(saved["localApiPort"], 54321);
    for legacy in ["accent", "close_to_tray", "local_api_port"] {
        assert!(saved.get(legacy).is_none(), "{legacy}");
    }
    assert_eq!(sorted_keys(&saved), ALWAYS_SAVED_KEYS);
}

/// Back from a newer version for a while: its settings are there when it's installed again.
#[test]
fn settings_of_a_newer_version_outlast_every_way_of_saving() {
    let dir = tempfile::tempdir().unwrap();
    let path = Settings::path(dir.path());
    let newer = serde_json::json!({
        "theme": "graphite",
        "orbitView": true,
        "orbitPlanets": [{ "name": "Mars", "moons": 2 }, null],
    });
    fs::write(&path, newer.to_string()).unwrap();
    let is_there = |file: &Path| {
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        ["orbitView", "orbitPlanets"].iter().all(|key| saved[*key] == newer[*key])
    };
    Settings::update(dir.path(), |s| s.amoled = true).unwrap();
    assert!(is_there(&path) && is_there(&dir.path().join("desktop-settings.last.json")));

    // The Settings page hands over its own settings, which don't have them.
    let page = Settings { amoled: true, ..Settings::default() };
    save_changes(dir.path(), None, &page, || {});
    assert!(is_there(&path));
    let loaded = Settings::load(dir.path());
    let changes = Patch::between(&loaded, &Settings { comb_motion: false, ..page }).unwrap();
    assert!(changes.0.contains_key("combMotion") && !changes.0.contains_key("orbitView"));
    let changed = changes.apply(&loaded).unwrap();
    assert_eq!(changed.newer, loaded.newer);

    // Another value that doesn't fit doesn't cost them either.
    fs::write(
        &path,
        r#"{ "amoled": "very", "orbitView": true, "orbitPlanets": [{"name":"Mars","moons":2},null] }"#,
    )
    .unwrap();
    Settings::update(dir.path(), |s| s.ui_scale = 125).unwrap();
    assert!(is_there(&path));
}

#[test]
fn a_damaged_file_leaves_no_heap_of_unknown_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = Settings::path(dir.path());
    let mut file = serde_json::json!({ "bad name": 1, "": 1, "early_name": 1, "Upper": 1 });
    file["huge"] = "x".repeat(MAX_UNKNOWN_BYTES).into();
    for n in 0..MAX_UNKNOWN + 50 {
        file[format!("setting{n:04}")] = n.into();
    }
    fs::write(&path, file.to_string()).unwrap();
    let kept = Settings::load(dir.path()).newer;
    assert_eq!(kept.len(), MAX_UNKNOWN);
    assert!(kept.keys().all(|key| key.starts_with("setting")));
    Settings::update(dir.path(), |s| s.amoled = true).unwrap();
    assert_eq!(Settings::load(dir.path()).newer, kept, "the same ones from then on");
}

#[test]
fn a_write_cut_short_after_the_temp_file_keeps_the_old_file() {
    let dir = tempfile::tempdir().unwrap();
    Settings::update(dir.path(), |s| s.amoled = true).unwrap();
    let before = Settings::load(dir.path());
    // What a crash between writing the temp file and renaming it leaves.
    let tmp = Settings::path(dir.path()).with_extension("json.tmp");
    fs::write(&tmp, r#"{ "amoled": fal"#).unwrap();
    assert_eq!(Settings::load(dir.path()), before);
    assert!(set_aside(dir.path()).is_empty());
    Settings::update(dir.path(), |s| s.comb_motion = false).unwrap();
    let after = Settings::load(dir.path());
    assert!(after.amoled, "the change before the crash is kept");
    assert!(!after.comb_motion, "the change after it is saved");
    assert!(!tmp.exists(), "the next save replaces the leftover");
}

#[test]
fn a_failed_write_keeps_the_old_file_and_saves_when_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    Settings::update(dir.path(), |s| s.amoled = true).unwrap();
    // A folder where the temp file goes: the write fails before the
    // settings file is touched.
    let tmp = Settings::path(dir.path()).with_extension("json.tmp");
    fs::create_dir(&tmp).unwrap();
    assert!(Settings::update(dir.path(), |s| s.comb_motion = false).is_err());
    let kept = Settings::load(dir.path());
    assert!(kept.amoled, "the old file is whole");
    assert!(kept.comb_motion, "the failed change isn't on disk");
    fs::remove_dir(&tmp).unwrap();
    Settings::update(dir.path(), |s| s.comb_motion = false).unwrap();
    let saved = Settings::load(dir.path());
    assert!(saved.amoled && !saved.comb_motion);
}

#[test]
fn the_size_is_known_before_the_settings_are_read() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(peek_ui_scale(dir.path()), 100, "nothing saved yet");
    let settings = Settings { ui_scale: 125, ..Settings::default() };
    let file = dir.path().join(FILE_NAME);
    std::fs::write(&file, serde_json::to_vec(&settings).unwrap()).unwrap();
    assert_eq!(peek_ui_scale(dir.path()), 125);
    std::fs::write(&file, b"{ \"uiScale\": 130 }").unwrap();
    assert_eq!(peek_ui_scale(dir.path()), 100, "not a size the app has");
    std::fs::write(&file, b"{ \"uiScale\": ").unwrap();
    assert_eq!(peek_ui_scale(dir.path()), 100, "a broken file is said when it's read properly");
}
