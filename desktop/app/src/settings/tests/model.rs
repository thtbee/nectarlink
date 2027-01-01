// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn fluent_backdrop_is_one_windows_draws() {
    for kind in FLUENT_BACKDROPS {
        assert_eq!(normalize_fluent_backdrop(kind), kind);
    }
    assert_eq!(normalize_fluent_backdrop("blur"), "mica");
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(old.fluent_backdrop, "mica", "settings saved before the choice existed");
    let odd = Settings { fluent_backdrop: "MICA".into(), ..Settings::default() }.sanitized();
    assert_eq!(odd.fluent_backdrop, "mica");
}

#[test]
fn saved_pc_screen_quality_falls_back_to_follow_phone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    fs::write(&path, r#"{ "pcScreenResolution": 999, "pcScreenFps": 999 }"#).unwrap();
    let settings = Settings::load(dir.path());
    assert_eq!((settings.pc_screen_resolution, settings.pc_screen_fps), (0, 0));
    fs::write(&path, r#"{ "pcScreenResolution": 1080, "pcScreenFps": 60 }"#).unwrap();
    let settings = Settings::load(dir.path());
    assert_eq!((settings.pc_screen_resolution, settings.pc_screen_fps), (1080, 60));
    fs::write(&path, r#"{ "pcScreenResolution": 1440, "pcScreenFps": 120 }"#).unwrap();
    let settings = Settings::load(dir.path());
    assert_eq!((settings.pc_screen_resolution, settings.pc_screen_fps), (1440, 0));
    fs::write(&path, r#"{ "pcScreenResolution": 1440, "pcScreenFps": 90 }"#).unwrap();
    let settings = Settings::load(dir.path());
    assert_eq!((settings.pc_screen_resolution, settings.pc_screen_fps), (1440, 90));
}

#[test]
fn a_home_layout_is_the_same_after_every_restart() {
    // #1196: cards moved to the first column went back to the default's
    // column each time the settings were read, on every phone.
    use crate::home_layout::{Catalog, DEFAULT_PHONE, Op};
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::phone();
    let place = |card: &str, index: usize, x: usize, w: usize| Op::Place {
        card: card.into(),
        index,
        x,
        w,
        size: None,
    };
    let shared = catalog.default.apply(&place("phoneControls", 1, 0, 5), &catalog).unwrap();
    let own = shared.apply(&place("chat", 7, 0, 7), &catalog).unwrap();
    let mut settings = Settings::default();
    settings.home_layouts.set(DEFAULT_PHONE, shared.clone());
    settings.home_layouts.set("a1", own.clone());
    for start in 0..3 {
        settings.save(dir.path()).unwrap();
        settings = Settings::load(dir.path());
        assert_eq!(settings.home_layouts.get("a1", &catalog), own, "start {start}");
        assert_eq!(settings.home_layouts.get("b2", &catalog), shared, "start {start}, another phone");
    }
}

#[test]
fn every_theme_keeps_its_name() {
    for theme in [Theme::Bloom, Theme::Hive, Theme::Glass, Theme::Graphite, Theme::Fluent] {
        assert_eq!(Theme::parse(theme.name()), theme);
    }
    assert_eq!(Theme::parse("Fluent "), Theme::Fluent);
    assert_eq!(Theme::parse("blurry"), Theme::Glass);
    assert_eq!(Theme::parse("unknown"), Theme::Bloom);
}

#[test]
fn the_mirror_toolbar_keeps_its_row_unless_another_layout_was_picked() {
    assert_eq!(Settings::default().mirror_toolbar_layout, MirrorToolbarLayout::Top);
    for layout in [MirrorToolbarLayout::Top, MirrorToolbarLayout::Side, MirrorToolbarLayout::Compact] {
        assert_eq!(MirrorToolbarLayout::parse(layout.name()), layout);
    }
    assert_eq!(MirrorToolbarLayout::parse(" Side"), MirrorToolbarLayout::Side);
    assert_eq!(MirrorToolbarLayout::parse("sidebar"), MirrorToolbarLayout::Top);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), r#"{ "mirrorToolbarOutside": true }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).mirror_toolbar_layout, MirrorToolbarLayout::Top);
    fs::write(dir.path().join(FILE_NAME), r#"{ "mirrorToolbarLayout": "compact" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).mirror_toolbar_layout, MirrorToolbarLayout::Compact);
    fs::write(dir.path().join(FILE_NAME), r#"{ "mirrorToolbarLayout": 3 }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).mirror_toolbar_layout, MirrorToolbarLayout::Top);
}

#[test]
fn an_update_asks_for_a_star_unless_it_was_answered() {
    let mut new = Settings::default();
    assert!(new.ask_for_star_after_update());
    assert!(new.star_prompt_updated);
    assert!(!new.ask_for_star_after_update(), "nothing more to save the next time");

    // The ask to join Discord: after an update, once a month, three times at most.
    let month = COMMUNITY_PROMPT_EVERY_SECS;
    let mut s = Settings::default();
    assert!(s.ask_to_join_after_update(month));
    assert!(!s.ask_to_join_after_update(month + 1), "already due");
    s.community_prompt_due = false;
    s.community_prompt_count = 1;
    assert!(!s.ask_to_join_after_update(month + 10), "not again within a month");
    assert!(s.ask_to_join_after_update(2 * month));
    s.community_prompt_due = false;
    s.community_prompt_count = COMMUNITY_PROMPT_TIMES;
    assert!(!s.ask_to_join_after_update(10 * month), "three times at most");
    let joined = Settings { community_prompt_done: true, ..Settings::default() };
    assert!(!{ joined }.ask_to_join_after_update(10 * month));

    let mut answered = Settings { star_prompt_done: true, ..Settings::default() };
    assert!(!answered.ask_for_star_after_update());
    assert!(!answered.star_prompt_updated);
    assert!(answered.star_prompt_done);
}

#[test]
fn round_trips_and_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let def = Settings::load(dir.path());
    assert_eq!(def, Settings::default());
    assert_eq!(def.command_palette_hotkey, "Ctrl+Alt+Space");
    assert_eq!(def.shelf_hotkey, "Ctrl+Alt+S");
    // One-time codes: cleared after copying, and no shortcut until asked for.
    assert!(def.clear_copied_otp);
    assert!(!def.type_otp_hotkey_on);
    assert_eq!(def.type_otp_hotkey, "Ctrl+Alt+O");
    assert!(!def.local_api_enabled);
    assert!(!def.screen_edge_drop);
    assert_eq!(def.screen_edge_drop_side, "right");
    assert!(!def.local_api_private);
    assert_eq!(def.local_api_port, 53320);
    assert!(!def.hide_from_screen_capture);
    assert!(!def.hide_tray_icon);
    {
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        let _tray_lock = crate::platform::tray::HIDDEN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        def.apply_runtime();
    }
    assert!(flow_follow_clipboard());
    assert!(hide_cursor_on_phone(), "the PC's cursor hides while the mouse is on the phone");
    assert!(!nectar_island());
    assert_eq!(saved_pc_audio(), (false, None));

    let settings = Settings {
        theme: Theme::Graphite,
        seed: "ocean".into(),
        color_mode: ColorMode::Dark,
        amoled: false,
        backdrop: false,
        fluent_backdrop: "mica_alt".into(),
        comb_motion: false,
        smooth_motion: !cfg!(windows),
        system_title_bar: true,
        first_phone_off: "calls,messages".into(),
        close_to_tray: false,
        close_choice_made: true,
        hide_tray_icon: true,
        tray_one_colour: true,
        tray_icon_default_applied: true,
        tray_left_click: "flyout".into(),
        tray_double_click: "mirror".into(),
        tray_middle_click: "play_pause".into(),
        tray_middle_double_click: "page:messages".into(),
        tray_wheel: "volume".into(),
        tray_hover: "flyout".into(),
        media_tray: true,
        media_tray_keep: true,
        media_tray_hover: "off".into(),
        media_tray_wheel: "skip".into(),
        media_tray_left_click: "player_app".into(),
        media_tray_double_click: "flyout".into(),
        media_tray_middle_click: "previous".into(),
        media_tray_middle_double_click: "none".into(),
        skip_seconds: 30,
        detailed_log: true,
        local_contacts_system: true,
        auto_clipboard: false,
        clipboard_history: false,
        clipboard_move_to_top: false,
        offline_clipboard_retry: "1h".into(),
        suggest_clipboard_actions: false,
        auto_copy_otp: true,
        open_notifications_in_app: true,
        app_icon_badge: false,
        clear_copied_otp: false,
        mark_read_on_phone: true,
        show_chat_apps_in_messages: false,
        pause_media_on_call: false,
        call_media: "lower".into(),
        call_media_skip_quiet: false,
        exclusive_playback: true,
        discord_presence: true,
        discord_cover: true,
        mute_while_watched: false,
        boost_phone_speaker: true,
        pc_screen_resolution: 1080,
        pc_screen_fps: 60,
        extra_monitor_follows: false,
        own_name: "Study PC".into(),
        language: "zh_CN".into(),
        layout_direction: "ltr".into(),
        media_time: "both".into(),
        media_view: "list".into(),
        media_layout: "controls".into(),
        media_show_open_app: false,
        media_active_at_bottom: true,
        media_solid_colour: true,
        media_player_order: "custom".into(),
        media_player_custom_order: vec!["Spotify.exe".into(), "AIMP".into()],
        sync_dnd: true,
        notification_media: "pause".into(),
        own_popup_seconds: 60,
        enter_sends: true,
        enter_sends_asked: true,
        right_click_long_press: true,
        mirror_mouse: true,
        phone_desktop: true,
        hide_mirror_toolbar: true,
        mirror_toolbar_bottom: true,
        mirror_toolbar_left: true,
        mirror_toolbar_outside: true,
        mirror_toolbar_layout: MirrorToolbarLayout::Side,
        quiet_when_locked: true,
        hold_when_locked: true,
        notification_sound: false,
        send_to_menu: false,
        auto_update: false,
        install_updates: false,
        daily_count: false,
        update_channel: "nightly".into(),
        battery_alerts: false,
        disconnect_alerts: true,
        battery_full_threshold: 80,
        battery_low_threshold: 10,
        phone_sound_buffer_ms: 200,
        phone_sound_volume: 60,
        ui_scale: 125,
        text_size: 112,
        font_family: "Microsoft YaHei UI".into(),
        text_rendering: "sharp".into(),
        reduce_motion: "on".into(),
        phone_picture: "wallpaper".into(),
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
        app_groups: vec![AppGroup {
            id: "updates".into(),
            device: "abc".into(),
            name: "Updates".into(),
            apps: vec!["com.example.store".into(), "com.example.radio".into()],
        }],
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
        shelf_controls: ShelfControls {
            close_on_copy: true,
            auto_close_seconds: 30,
            show_clip_device: false,
            pinned_collapsed: true,
            ..ShelfControls::default()
        },
        shelf_geometry: Some([20, 100, 440, 600]),
        start_with_windows: Some(true),
        recordings_folder: Some(PathBuf::from(r"C:\Recordings")),
        recordings_format: RecordingFormat::Flac,
        webcam_phone: Some("0101".repeat(16)),
        webcam_height: 2160,
        webcam_mirror: true,
        webcam_torch: true,
        webcam_auto_start: true,
        webcam_camera: "front".into(),
        webcam_source: "screen".into(),
        webcam_file: Some(r"C:\Videos\clip.mp4".into()),
        phone_mic_output: Some("{0.0.0.00000000}.{cable}".into()),
        phone_mic_phone: Some("abc".into()),
        phone_mic_gain: 250,
        phone_mic_auto_start: true,
        call_mic: Some("{0.0.1.00000000}.{headset}".into()),
        call_speaker: Some("{0.0.0.00000000}.{headset}".into()),
        timeline_retention_days: 30,
        chat_retention_days: 7,
        start_empty: "clipboard,chats".into(),
        continuity_photo_hotkey: "Ctrl+Alt+P".into(),
        continuity_scan_hotkey: "Ctrl+Alt+S".into(),
        command_palette_hotkey: "Ctrl+Shift+Space".into(),
        shelf_hotkey: "Ctrl+Alt+E".into(),
        type_otp_hotkey_on: true,
        type_otp_hotkey: "Ctrl+Shift+F9".into(),
        beside_switch_hotkey: "Ctrl+Alt+M".into(),
        beside_left_hotkey: "Ctrl+Alt+[".into(),
        beside_right_hotkey: "Ctrl+Alt+]".into(),
        beside_top_hotkey: "Ctrl+Alt+'".into(),
        mouse_stays_hotkey: "Ctrl+Alt+L".into(),
        lock_phone_hotkey: "Ctrl+Alt+K".into(),
        mirror_back_hotkey: "Alt+B".into(),
        mirror_home_hotkey: "Alt+H".into(),
        mirror_recents_hotkey: "Alt+R".into(),
        mirror_notifications_hotkey: "Alt+N".into(),
        local_api_enabled: true,
        local_api_port: 54321,
        local_api_private: true,
        agent_access_enabled: true,
        agent_read_only: true,
        clipboard_auto_copy_received_files: false,
        open_shared_files: true,
        received_folder: Some(PathBuf::from(r"D:\Phone")),
        phones_folder: Some(PathBuf::from("/mnt/phones")),
        screen_edge_drop: true,
        screen_edge_drop_side: "left".into(),
        sync_wifi_only: true,
        sync_passwords: true,
        smaller_copied_photo_png: true,
        clipboard_excluded_apps: vec!["KeePassXC.exe".into(), "Bitwarden.exe".into()],
        clipboard_history_excluded_apps: vec!["Signal.exe".into()],
        keep_popups_paused: true,
        popups_paused: true,
        usb_debugging: false,
        adb_commands: true,
        adb_saved_commands: vec![crate::adb_commands::SavedAdbCommand {
            id: "adb-1".into(),
            name: "Unlock".into(),
            command: "shell input text 4711".into(),
            commands: Vec::new(),
            keys: "Ctrl+Alt+1".into(),
        }],
        bluetooth_link: true,
        notification_history_days: 7,
        notification_badge_all: true,
        mirror_quality: "sharper".into(),
        mirror_fps: 120,
        flow_follow_clipboard: false,
        beside_places: Vec::new(),
        beside_left_out: Vec::new(),
        phone_beside: String::new(),
        phone_beside_side: String::new(),
        phone_beside_last: "abc".into(),
        hide_cursor_on_phone: false,
        mouse_stays_here: true,
        beside_options: std::collections::HashMap::from([(
            "abc".to_owned(),
            BesideDeviceOptions {
                zone_position: "middle".into(),
                zone_height: 25,
                dwell_ms: 0,
                drag_to_scroll: true,
                ..Default::default()
            },
        )]),
        folder_sync_rules: Vec::new(),
        folder_sync_interval_secs: 30,
        nectar_island: true,
        nectar_island_calls: true,
        nectar_island_transfers: true,
        nectar_island_media: true,
        nectar_island_notifications: false,
        nectar_island_edge: "bottom".into(),
        nectar_island_position: "right".into(),
        nectar_island_look: "theme".into(),
        nectar_island_pc_media: true,
        nectar_island_step_aside: false,
        nectar_island_show: "brief".into(),
        nectar_island_small: true,
        nectar_island_size: 125,
        menu_bar_status: false,
        automation_rules: Vec::new(),
        stream_pc_audio_to_phone: true,
        pc_audio_phone: Some("phone".into()),
        pc_audio_phones: vec!["phone".into()],
        share_pc_storage: true,
        forward_pc_notifications_to_phone: true,
        away_mode: true,
        network_interface: "wlan0".into(),
        walkthrough_completed: true,
        walkthrough_step: 4,
        whats_new_dismissed: true,
        seen_new_settings: vec!["frame-rate".into()],
        hive_invite_dismissed: true,
        star_prompt_done: true,
        star_prompt_updated: true,
        star_prompt_minutes: 3,
        community_prompt_done: false,
        community_prompt_due: true,
        community_prompt_count: 2,
        community_prompt_at: 1_700_000_000,
        obs_port: crate::obs::DEFAULT_PORT,
        obs_password: None,
        window_screen: Some("DP-1".into()),
        window_x: Some(180),
        window_y: Some(120),
        window_width: 1280,
        window_height: 820,
        window_maximized: true,
        hide_from_screen_capture: true,
        ring_sound: Some(PathBuf::from(r"C:\Sounds\bell.ogg")),
        clear_photo_thumbnails_on_disconnect: true,
        iphone_photos_as_jpeg: true,
        import_later: Unknown::new(),
        newer: Unknown::new(),
        settings_layout: SETTINGS_LAYOUT_ONE_PAGE.into(),
        settings_layout_offer: false,
        settings_layout_offer_done: true,
    };
    settings.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()), settings);
}

#[test]
fn folder_sync_interval_defaults_to_60s_round_trips_and_sanitizes() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Settings::default().folder_sync_interval_secs, 60);
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).folder_sync_interval_secs, 60);

    let settings = Settings { folder_sync_interval_secs: 15, ..Settings::default() };
    settings.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).folder_sync_interval_secs, 15);

    fs::write(dir.path().join(FILE_NAME), r#"{ "folderSyncIntervalSecs": 999 }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).folder_sync_interval_secs, 60);
}

#[test]
fn offline_clipboard_retry_defaults_to_one_day_and_maps_to_policy() {
    use nectarlink_core::OfflineClipboardExpiry;
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Settings::default().offline_clipboard_retry, "1d");
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).offline_clipboard_retry, "1d");

    for (choice, expected) in [
        ("never", OfflineClipboardExpiry::Never),
        ("1h", OfflineClipboardExpiry::ExpireAfterMs(3_600_000)),
        ("1d", OfflineClipboardExpiry::ExpireAfterMs(86_400_000)),
        ("1w", OfflineClipboardExpiry::ExpireAfterMs(604_800_000)),
        ("until_sent", OfflineClipboardExpiry::UntilSent),
    ] {
        let settings = Settings { offline_clipboard_retry: choice.into(), ..Settings::default() };
        settings.save(dir.path()).unwrap();
        let loaded = Settings::load(dir.path());
        assert_eq!(loaded.offline_clipboard_retry, choice);
        assert_eq!(offline_clipboard_expiry(&loaded.offline_clipboard_retry), expected);
    }

    // Unknown values fall back to default ("1d").
    fs::write(dir.path().join(FILE_NAME), r#"{ "offlineClipboardRetry": "bogus" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).offline_clipboard_retry, "1d");
}

#[test]
fn media_player_order_defaults_to_automatic_and_is_tidied() {
    let dir = tempfile::tempdir().unwrap();
    let def = Settings::default();
    assert_eq!(def.media_player_order, "auto");
    assert!(def.media_player_custom_order.is_empty());
    assert!(
        !serde_json::to_string(&def).unwrap().contains("mediaPlayerCustomOrder"),
        "an empty order isn't written"
    );

    fs::write(
        dir.path().join(FILE_NAME),
        r#"{ "mediaPlayerOrder": "random", "mediaPlayerCustomOrder": ["aimp", "", "  ", "spotify", "aimp"] }"#,
    )
    .unwrap();
    let loaded = Settings::load(dir.path());
    assert_eq!(loaded.media_player_order, "auto", "an unknown order reads as automatic");
    assert_eq!(loaded.media_player_custom_order, ["aimp", "spotify"]);

    let many: Vec<String> = (0..40).map(|i| format!("player{i}")).collect();
    assert_eq!(normalize_player_ids(many).len(), MAX_ORDERED_PLAYERS);

    let settings = Settings {
        media_player_order: "custom".into(),
        media_player_custom_order: vec!["vlc".into(), "aimp".into()],
        ..Settings::default()
    };
    settings.save(dir.path()).unwrap();
    let loaded = Settings::load(dir.path());
    assert_eq!(loaded.media_player_order, "custom");
    assert_eq!(loaded.media_player_custom_order, ["vlc", "aimp"]);
}

#[test]
fn walkthrough_first_run_resume_skip_and_upgrade_with_paired_device() {
    let dir = tempfile::tempdir().unwrap();

    // 1. First run: no paired devices, walkthrough_completed == false, step == 0.
    let mut first_run = Settings::load(dir.path());
    assert!(!first_run.walkthrough_completed);
    assert_eq!(first_run.walkthrough_step, 0);
    assert!(!first_run.reconcile_walkthrough_for_paired_devices(0));
    assert!(!first_run.walkthrough_completed);
    assert_eq!(first_run.walkthrough_step, 0);

    // 2. Resume: user reaches step 3 (pair step) and pairs a phone mid-walkthrough, then restarts.
    first_run.walkthrough_step = 3;
    first_run.save(dir.path()).unwrap();
    let mut resumed = Settings::load(dir.path());
    assert!(!resumed.walkthrough_completed);
    assert_eq!(resumed.walkthrough_step, 3);
    assert!(
        !resumed.reconcile_walkthrough_for_paired_devices(1),
        "mid-walkthrough user with step > 0 must resume at step 3 even after pairing"
    );
    assert!(!resumed.walkthrough_completed);
    assert_eq!(resumed.walkthrough_step, 3);

    // Out-of-bounds step in JSON is clamped to 6.
    fs::write(dir.path().join(FILE_NAME), r#"{ "walkthroughStep": 42 }"#).unwrap();
    let clamped = Settings::load(dir.path());
    assert_eq!(clamped.walkthrough_step, 6);

    // 3. Skip: user skips the walkthrough, stays completed across restarts.
    let skipped = Settings { walkthrough_completed: true, walkthrough_step: 2, ..Default::default() };
    skipped.save(dir.path()).unwrap();
    let mut reloaded_skipped = Settings::load(dir.path());
    assert!(reloaded_skipped.walkthrough_completed);
    assert!(!reloaded_skipped.reconcile_walkthrough_for_paired_devices(0));
    assert!(reloaded_skipped.walkthrough_completed);

    // 4. Upgrade with existing paired device: legacy settings JSON has no walkthrough fields,
    // so walkthrough_completed == false and walkthrough_step == 0, while paired_count > 0.
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    let mut upgraded = Settings::load(dir.path());
    assert!(!upgraded.walkthrough_completed);
    assert_eq!(upgraded.walkthrough_step, 0);
    assert!(upgraded.reconcile_walkthrough_for_paired_devices(2));
    assert!(upgraded.walkthrough_completed);
}

#[test]
fn shelf_auto_close_delay_and_device_label_defaults_and_round_trip() {
    let def = ShelfControls::default();
    assert_eq!(def.auto_close_seconds, 0);
    assert!(def.show_clip_device);
    assert!(def.paste_on_double_click);

    let dir = tempfile::tempdir().unwrap();
    // A file from before #1344, #1280 and #1414 keeps the defaults.
    fs::write(dir.path().join(FILE_NAME), r#"{ "shelfControls": { "closeOnCopy": true } }"#).unwrap();
    let legacy = Settings::load(dir.path());
    assert!(legacy.shelf_controls.close_on_copy);
    assert!(legacy.shelf_controls.paste_on_double_click);
    assert_eq!(legacy.shelf_controls.auto_close_seconds, 0);
    assert!(legacy.shelf_controls.show_clip_device);

    for seconds in [0, 5, 15, 30, 60, 300, 900] {
        let saved = Settings {
            shelf_controls: ShelfControls {
                paste_on_double_click: false,
                auto_close_seconds: seconds,
                show_clip_device: false,
                ..ShelfControls::default()
            },
            ..Settings::default()
        };
        saved.save(dir.path()).unwrap();
        let loaded = Settings::load(dir.path());
        assert!(!loaded.shelf_controls.paste_on_double_click);
        assert_eq!(loaded.shelf_controls.auto_close_seconds, seconds);
        assert!(!loaded.shelf_controls.show_clip_device);
    }

    for bogus in [1, 10, 45, 120, 3600] {
        fs::write(
            dir.path().join(FILE_NAME),
            format!(r#"{{ "shelfControls": {{ "autoCloseSeconds": {bogus} }} }}"#),
        )
        .unwrap();
        let loaded = Settings::load(dir.path());
        assert_eq!(loaded.shelf_controls.auto_close_seconds, 0, "unexpected delay {bogus}");
        assert!(loaded.shelf_controls.show_clip_device);
        assert!(!loaded.shelf_controls.pinned_collapsed);
    }
}

#[test]
fn shelf_pinned_collapsed_defaults_false_and_round_trips() {
    assert!(!ShelfControls::default().pinned_collapsed);

    let dir = tempfile::tempdir().unwrap();
    // Settings written before #1386 start with Pinned expanded.
    fs::write(dir.path().join(FILE_NAME), r#"{ "shelfControls": { "closeOnCopy": true } }"#).unwrap();
    assert!(!Settings::load(dir.path()).shelf_controls.pinned_collapsed);

    let collapsed = Settings {
        shelf_controls: ShelfControls { pinned_collapsed: true, ..ShelfControls::default() },
        ..Settings::default()
    };
    collapsed.save(dir.path()).unwrap();
    assert!(Settings::load(dir.path()).shelf_controls.pinned_collapsed);

    let expanded = Settings {
        shelf_controls: ShelfControls { pinned_collapsed: false, ..ShelfControls::default() },
        ..Settings::default()
    };
    expanded.save(dir.path()).unwrap();
    assert!(!Settings::load(dir.path()).shelf_controls.pinned_collapsed);
}

#[test]
fn only_offered_app_sizes_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    for (saved, loaded) in [(125, 125), (150, 150), (333, 100), (0, 100)] {
        fs::write(dir.path().join(FILE_NAME), format!(r#"{{ "uiScale": {saved} }}"#)).unwrap();
        assert_eq!(Settings::load(dir.path()).ui_scale, loaded);
    }
    fs::write(dir.path().join(FILE_NAME), "{}").unwrap();
    assert_eq!(Settings::load(dir.path()).ui_scale, 100);
}

#[test]
fn only_offered_text_and_island_sizes_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), "{}").unwrap();
    let old = Settings::load(dir.path());
    assert_eq!((old.text_size, old.nectar_island_size), (100, 100), "a file from before the choices");
    for (saved, loaded) in [(100, 100), (112, 112), (125, 125), (110, 100), (333, 100), (0, 100)] {
        fs::write(dir.path().join(FILE_NAME), format!(r#"{{ "textSize": {saved} }}"#)).unwrap();
        assert_eq!(Settings::load(dir.path()).text_size, loaded, "text size {saved}");
    }
    for (saved, loaded) in [(85, 85), (100, 100), (125, 125), (150, 100), (0, 100)] {
        fs::write(dir.path().join(FILE_NAME), format!(r#"{{ "nectarIslandSize": {saved} }}"#)).unwrap();
        assert_eq!(Settings::load(dir.path()).nectar_island_size, loaded, "island size {saved}");
    }
}

#[test]
fn the_direction_is_the_languages_own_unless_left_to_right() {
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(old.layout_direction, "", "settings saved before the choice existed");
    for (saved, loaded) in [("", ""), ("ltr", "ltr"), ("rtl", ""), ("LTR", "")] {
        let settings = Settings { layout_direction: saved.into(), ..Settings::default() }.sanitized();
        assert_eq!(settings.layout_direction, loaded, "{saved}");
    }
}

#[test]
fn text_drawing_is_one_of_the_three() {
    for kind in TEXT_RENDERINGS {
        assert_eq!(normalize_text_rendering(kind), kind);
    }
    assert_eq!(normalize_text_rendering("bogus"), "auto");
    assert_eq!(normalize_text_rendering("Sharp"), "auto");
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(old.text_rendering, "auto", "settings saved before the choice existed");
    let odd = Settings { text_rendering: "native".into(), ..Settings::default() }.sanitized();
    assert_eq!(odd.text_rendering, "auto");
}

#[test]
fn reduce_motion_follows_the_system_unless_on_or_off() {
    let _store = ScopedStore::new();
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(old.reduce_motion, "system", "settings saved before the choice existed");
    assert_eq!(Settings::default().reduce_motion, "system");
    let odd = Settings { reduce_motion: "always".into(), ..Settings::default() }.sanitized();
    assert_eq!(odd.reduce_motion, "system");

    let on = Settings { reduce_motion: "on".into(), ..Settings::default() };
    let text = serde_json::to_string(&on).unwrap();
    assert!(text.contains(r#""reduceMotion":"on""#), "{text}");

    set_reduce_motion_choice("on");
    assert_eq!(reduce_motion_choice(), "on");
    assert!(reduce_motion(), "On reduces motion whatever the system says");
    set_reduce_motion_choice("off");
    assert!(!reduce_motion(), "Off keeps motion whatever the system says");
    set_reduce_motion_choice("bogus");
    assert_eq!(reduce_motion_choice(), "system");
    assert_eq!(reduce_motion(), crate::platform::reduce_motion(), "System asks the desktop");
}

#[test]
fn the_phone_picture_is_the_themes_unless_one_of_the_others_is_chosen() {
    for kind in PHONE_PICTURES {
        assert_eq!(normalize_phone_picture(kind), kind);
    }
    assert_eq!(normalize_phone_picture("photo"), "theme");
    assert_eq!(normalize_phone_picture("Wallpaper"), "theme");
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(old.phone_picture, "theme", "settings saved before the choice existed");
    assert_eq!(Settings::default().phone_picture, "theme");
    let odd = Settings { phone_picture: "../x".into(), ..Settings::default() }.sanitized();
    assert_eq!(odd.phone_picture, "theme");
    let picked: Settings = serde_json::from_str(r#"{ "phonePicture": "custom" }"#).unwrap();
    assert_eq!(picked.sanitized().phone_picture, "custom");
}

#[test]
fn a_font_family_is_kept_trimmed_unless_it_cant_be_one() {
    assert_eq!(Settings::default().font_family, "", "the theme's font");
    assert_eq!(normalize_font_family(""), "");
    assert_eq!(normalize_font_family("system"), "system");
    assert_eq!(normalize_font_family("  Noto Sans SC "), "Noto Sans SC");
    assert_eq!(normalize_font_family("微软雅黑"), "微软雅黑");
    assert_eq!(normalize_font_family(&"a".repeat(200)), "a".repeat(200));
    assert_eq!(normalize_font_family(&"a".repeat(201)), "", "too long for a family name");
    assert_eq!(normalize_font_family("Arial\nBold"), "", "control characters");
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), r#"{ "fontFamily": "  Segoe UI  " }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).font_family, "Segoe UI");
}

#[test]
fn the_first_close_question_is_for_new_installs_only() {
    // No file: a new install, which asks on the first close.
    let fresh = tempfile::tempdir().unwrap();
    assert!(!Settings::load(fresh.path()).close_choice_made);
    // A file from before the question: already living with the tray.
    let old = tempfile::tempdir().unwrap();
    fs::write(old.path().join(FILE_NAME), r#"{"closeToTray": true, "theme": "bloom"}"#).unwrap();
    let s = Settings::load(old.path());
    assert!(s.close_choice_made);
    assert!(s.close_to_tray);
    // A new install's file, saved before the question was answered, still asks.
    let mut saved = Settings::load(fresh.path());
    saved.save(fresh.path()).unwrap();
    assert!(!Settings::load(fresh.path()).close_choice_made);
    // The answer is kept.
    saved.close_choice_made = true;
    saved.close_to_tray = false;
    saved.save(fresh.path()).unwrap();
    let answered = Settings::load(fresh.path());
    assert!(answered.close_choice_made);
    assert!(!answered.close_to_tray);
}

#[test]
fn window_geometry_sanitization_and_persistence() {
    let dir = tempfile::tempdir().unwrap();

    // 1. Out-of-bounds dimensions are clamped to [MIN_WINDOW_*, MAX_WINDOW_*],
    //    and screen identifiers are trimmed.
    fs::write(
        dir.path().join(FILE_NAME),
        r#"{ "windowScreen": "  HDMI-A-1  ", "windowWidth": 100, "windowHeight": 80, "windowX": 40, "windowY": 50, "windowMaximized": true }"#,
    )
    .unwrap();
    let clamped_small = Settings::load(dir.path());
    assert_eq!(clamped_small.window_screen.as_deref(), Some("HDMI-A-1"));
    assert_eq!(clamped_small.window_width, MIN_WINDOW_WIDTH);
    assert_eq!(clamped_small.window_height, MIN_WINDOW_HEIGHT);
    assert_eq!(clamped_small.window_x, Some(40));
    assert_eq!(clamped_small.window_y, Some(50));
    assert!(clamped_small.window_maximized);

    // 2. Tokens.qml minimum size (880x600) and viewport-shrunk sizes (e.g. 720x500) are preserved intact.
    fs::write(
        dir.path().join(FILE_NAME),
        r#"{ "windowScreen": "eDP-1", "windowWidth": 880, "windowHeight": 600, "windowX": 0, "windowY": 0 }"#,
    )
    .unwrap();
    let tokens_min = Settings::load(dir.path());
    assert_eq!(tokens_min.window_screen.as_deref(), Some("eDP-1"));
    assert_eq!(tokens_min.window_width, 880);
    assert_eq!(tokens_min.window_height, 600);

    fs::write(
        dir.path().join(FILE_NAME),
        r#"{ "window_screen": "   ", "window_width": 99999, "window_height": 99999 }"#,
    )
    .unwrap();
    let clamped_large = Settings::load(dir.path());
    assert_eq!(clamped_large.window_screen, None);
    assert_eq!(clamped_large.window_width, MAX_WINDOW_WIDTH);
    assert_eq!(clamped_large.window_height, MAX_WINDOW_HEIGHT);

    // 3. Partial coordinates (only X or only Y) are cleared so both are None.
    let partial = Settings {
        window_screen: Some("DP-2".into()),
        window_x: Some(120),
        window_y: None,
        ..Default::default()
    }
    .sanitized();
    assert_eq!(partial.window_screen.as_deref(), Some("DP-2"));
    assert_eq!(partial.window_x, None);
    assert_eq!(partial.window_y, None);
}

#[test]
fn own_pop_ups_stay_until_closed_unless_a_time_was_chosen() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Settings::default().own_popup_seconds, 0);
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).own_popup_seconds, 0, "files from before the setting");
    fs::write(dir.path().join(FILE_NAME), r#"{ "ownPopupSeconds": 300 }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).own_popup_seconds, 0, "a time from a newer build");
    let minute = Settings { own_popup_seconds: 60, ..Settings::default() };
    minute.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).own_popup_seconds, 60);
}

#[test]
fn notification_media_defaults_to_nothing_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Settings::default().notification_media, "nothing", "left alone unless chosen (#1090)");
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).notification_media, "nothing", "files from before the setting");
    fs::write(dir.path().join(FILE_NAME), r#"{ "notificationMedia": "bogus" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).notification_media, "nothing", "a value from a newer build");
    fs::write(dir.path().join(FILE_NAME), r#"{ "notificationMedia": "LOWER" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).notification_media, "lower");

    let pause = Settings { notification_media: "pause".into(), ..Settings::default() };
    pause.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).notification_media, "pause");
}

#[test]
fn call_media_comes_from_the_old_switch_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let def = Settings::default();
    assert_eq!(def.call_media, "pause", "calls pause media, as before #1090");
    assert!(def.pause_media_on_call);
    assert!(def.call_media_skip_quiet);

    // Files from before #1090: the switch decides.
    fs::write(dir.path().join(FILE_NAME), r#"{ "pauseMediaOnCall": true }"#).unwrap();
    let on = Settings::load(dir.path());
    assert_eq!(on.call_media, "pause");
    assert!(on.call_media_skip_quiet, "quiet calls are left alone unless turned off");
    fs::write(dir.path().join(FILE_NAME), r#"{ "pauseMediaOnCall": false }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).call_media, "nothing");
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).call_media, "pause");

    // Once chosen, the choice wins, and the old switch follows it for older versions.
    fs::write(dir.path().join(FILE_NAME), r#"{ "pauseMediaOnCall": true, "callMedia": "lower" }"#).unwrap();
    let lower = Settings::load(dir.path());
    assert_eq!(lower.call_media, "lower");
    assert!(!lower.pause_media_on_call);
    fs::write(dir.path().join(FILE_NAME), r#"{ "pauseMediaOnCall": false, "callMedia": "bogus" }"#).unwrap();
    let odd = Settings::load(dir.path());
    assert_eq!(odd.call_media, "pause", "a value from a newer build");
    assert!(odd.pause_media_on_call);

    let custom = Settings {
        call_media: "nothing".into(),
        pause_media_on_call: false,
        call_media_skip_quiet: false,
        ..Settings::default()
    };
    custom.save(dir.path()).unwrap();
    let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(
        text.contains("\"callMedia\": \"nothing\"") && text.contains("\"callMediaSkipQuiet\": false"),
        "{text}"
    );
    let reloaded = Settings::load(dir.path());
    assert_eq!(reloaded.call_media, "nothing");
    assert!(!reloaded.call_media_skip_quiet);
    assert_eq!(CallMedia::parse(" LOWER "), CallMedia::Lower);
    assert_eq!(normalize_call_media(""), "pause");
}

#[test]
fn the_one_page_offer_comes_once_after_an_update() {
    let mut s = Settings::default();
    assert!(s.offer_settings_layout_after_update());
    assert!(s.settings_layout_offer);
    assert!(!s.offer_settings_layout_after_update(), "already armed");
    // Answered: never again, through every later update.
    s.settings_layout_offer = false;
    s.settings_layout_offer_done = true;
    assert!(!s.offer_settings_layout_after_update());
    assert!(!s.settings_layout_offer);
    // Already on one page: nothing to offer.
    let mut on = Settings { settings_layout: "one_page".into(), ..Settings::default() };
    assert!(on.offer_settings_layout_after_update());
    assert!(!on.settings_layout_offer && on.settings_layout_offer_done);
    // Done wins over a stale armed flag.
    let stale =
        Settings { settings_layout_offer: true, settings_layout_offer_done: true, ..Settings::default() };
    assert!(!stale.sanitized().settings_layout_offer);
}

#[test]
fn nectar_island_edge_defaults_to_top_round_trips_and_sanitizes() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Settings::default().nectar_island_edge, "top");

    // An older settings file without the field loads top.
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).nectar_island_edge, "top");

    let bottom = Settings { nectar_island_edge: "bottom".into(), ..Settings::default() };
    bottom.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).nectar_island_edge, "bottom");

    // An unknown value from a newer build or bad QML write falls back to top.
    let odd = Settings { nectar_island_edge: "middle".into(), ..Settings::default() };
    assert_eq!(odd.sanitized().nectar_island_edge, "top");
    assert_eq!(normalize_island_edge("bottom"), "bottom");
    assert_eq!(normalize_island_edge("top"), "top");
    assert_eq!(normalize_island_edge("left"), "top");
    assert_eq!(normalize_island_edge(""), "top");
}

#[test]
fn nectar_island_show_and_small_default_round_trip_and_sanitize() {
    let dir = tempfile::tempdir().unwrap();
    let fresh = Settings::default();
    assert_eq!((fresh.nectar_island_show.as_str(), fresh.nectar_island_small), ("activity", false));

    // An older settings file without the fields shows the Island while something's on, whole.
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    let old = Settings::load(dir.path());
    assert_eq!((old.nectar_island_show.as_str(), old.nectar_island_small), ("activity", false));

    for show in ["always", "activity", "brief"] {
        let chosen =
            Settings { nectar_island_show: show.into(), nectar_island_small: true, ..Settings::default() };
        chosen.save(dir.path()).unwrap();
        let loaded = Settings::load(dir.path());
        assert_eq!(loaded.nectar_island_show, show);
        assert!(loaded.nectar_island_small);
    }

    // An unknown value from a newer build or a bad QML write falls back to while something's on.
    let odd = Settings { nectar_island_show: "never".into(), ..Settings::default() };
    assert_eq!(odd.sanitized().nectar_island_show, "activity");
    assert_eq!(normalize_island_show("always"), "always");
    assert_eq!(normalize_island_show("brief"), "brief");
    assert_eq!(normalize_island_show(""), "activity");
}

#[test]
fn a_macs_keys_on_a_pc_are_as_on_the_mac_unless_picked() {
    use crate::pointer_flow::PcKeys;
    let read = |json: &str| {
        let mut options: BesideDeviceOptions = serde_json::from_str(json).unwrap();
        options.normalize();
        options
    };
    assert_eq!(read("{}").pc_keys(), PcKeys::AsOnAMac);
    assert_eq!(read(r#"{ "pcKeys": "amiga" }"#), BesideDeviceOptions::default());
    assert_eq!(read(r#"{ "pcKeys": "pc" }"#).pc_keys(), PcKeys::AsOnAPc);
}

#[test]
fn the_keys_on_a_mac_are_as_on_windows_unless_picked() {
    use crate::pointer_flow::{MacKey, MacKeys};
    let read = |json: &str| {
        let mut options: BesideDeviceOptions = serde_json::from_str(json).unwrap();
        options.normalize();
        options
    };
    // Saved before the choice existed, and with values this version doesn't know.
    assert_eq!(read("{}").mac_keys(), MacKeys::AS_ON_WINDOWS);
    assert_eq!(read(r#"{ "macKeys": "linux", "macAlt": "fn" }"#), BesideDeviceOptions::default());
    assert_eq!(read(r#"{ "macKeys": "mac" }"#).mac_keys(), MacKeys::AS_ON_A_MAC);
    // Your own starts as on Windows, and its picks stay when another one is in use.
    assert_eq!(read(r#"{ "macKeys": "own" }"#).mac_keys(), MacKeys::AS_ON_WINDOWS);
    let own = read(r#"{ "macKeys": "own", "macAlt": "command" }"#);
    assert_eq!(own.mac_keys(), MacKeys { alt: MacKey::Command, ..MacKeys::AS_ON_WINDOWS });
    let kept = read(r#"{ "macKeys": "mac", "macAlt": "command" }"#);
    assert_eq!((kept.mac_keys(), kept.mac_alt.as_str()), (MacKeys::AS_ON_A_MAC, "command"));
}

#[test]
fn beside_options_default_whole_and_persist_per_device() {
    let _store = ScopedStore::new();
    let dir = tempfile::tempdir().unwrap();
    // Legacy file without besideOptions keeps default whole-edge crossing.
    fs::write(dir.path().join(FILE_NAME), r#"{ "phoneBeside": "devA", "phoneBesideSide": "right" }"#)
        .unwrap();
    let legacy = Settings::load(dir.path());
    assert!(legacy.beside_options.is_empty());
    assert_eq!(BesideDeviceOptions::default().edge_zone(), crate::pointer_flow::EdgeZone::default());

    let mut map = std::collections::HashMap::new();
    map.insert(
        "devA".to_owned(),
        BesideDeviceOptions {
            zone_position: "top".into(),
            zone_height: 25,
            dwell_ms: 0,
            drag_to_scroll: true,
            ..Default::default()
        },
    );
    map.insert(
        "devB".to_owned(),
        BesideDeviceOptions {
            zone_position: "bottom".into(),
            zone_height: 99,
            dwell_ms: 5000,
            drag_to_scroll: false,
            ..Default::default()
        },
    );
    map.insert(
        "devDefault".to_owned(),
        BesideDeviceOptions {
            zone_position: "unknown".into(),
            zone_height: 50,
            dwell_ms: 200,
            drag_to_scroll: false,
            ..Default::default()
        },
    );
    let s = Settings { beside_options: map, ..Settings::default() }.sanitized();
    s.save(dir.path()).unwrap();
    let loaded = Settings::load(dir.path());
    assert_eq!(loaded.beside_options.len(), 2, "default entries are omitted");
    assert_eq!(
        loaded.beside_options["devA"],
        BesideDeviceOptions {
            zone_position: "top".into(),
            zone_height: 25,
            dwell_ms: 0,
            drag_to_scroll: true,
            ..Default::default()
        }
    );
    assert_eq!(
        loaded.beside_options["devB"],
        BesideDeviceOptions {
            zone_position: "bottom".into(),
            zone_height: 75,
            dwell_ms: 2000,
            drag_to_scroll: false,
            ..Default::default()
        }
    );

    set_beside_options_all(loaded.beside_options.clone());
    assert_eq!(beside_options_for("devA").zone_position, "top");
    assert_eq!(beside_options_for("devB").zone_height, 75);
    assert_eq!(beside_options_for("other"), BesideDeviceOptions::default());
    set_beside_options_for("devA", BesideDeviceOptions::default());
    assert!(!beside_options_all().contains_key("devA"));
    set_beside_options_all(std::collections::HashMap::new());
}

/// Settings with nothing more to them than a default: a file without the key
/// (from before the setting) and one with a value this build doesn't know
/// read as the default, and a chosen value is saved and read back.
#[test]
fn a_missing_or_unknown_value_is_the_default_and_a_chosen_one_is_kept() {
    use serde_json::{Value, json};
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(FILE_NAME);
    // The key as this build saves it after reading a file with these settings.
    let read_and_saved = |settings: Value, key: &str| -> Value {
        fs::write(&file, settings.to_string()).unwrap();
        Settings::load(dir.path()).save(dir.path()).unwrap();
        let saved: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        saved[key].clone()
    };
    // Key, default, a value from elsewhere (if text), a chosen one.
    let cases = [
        // Left out of the file until one is picked.
        ("ringSound", Value::Null, None, json!("/home/me/bell.ogg")),
        ("clearPhotoThumbnailsOnDisconnect", json!(false), None, json!(true)),
        ("iphonePhotosAsJpeg", json!(false), None, json!(true)),
        ("smallerCopiedPhotoPng", json!(false), None, json!(true)),
        ("clipboardMoveToTop", json!(true), None, json!(false)),
        ("menuBarStatus", json!(true), None, json!(false)),
        ("mediaTray", json!(false), None, json!(true)),
        ("mediaTrayKeep", json!(false), None, json!(true)),
        ("exclusivePlayback", json!(false), None, json!(true)),
        ("discordPresence", json!(false), None, json!(true)),
        ("discordCover", json!(false), None, json!(true)),
        ("mediaView", json!("player"), Some("grid"), json!("list")),
        ("mediaLayout", json!("compact"), Some("bogus"), json!("controls")),
        ("mediaLayout", json!("compact"), Some("bogus"), json!("full")),
        ("mediaShowOpenApp", json!(true), None, json!(false)),
        ("mediaActiveAtBottom", json!(false), None, json!(true)),
        ("mediaSolidColour", json!(false), None, json!(true)),
        ("hideFromScreenCapture", json!(false), None, json!(true)),
        ("showChatAppsInMessages", json!(true), None, json!(false)),
        ("notificationSound", json!(true), None, json!(false)),
        ("settingsLayout", json!("sidebar"), Some("cards"), json!("one_page")),
        ("disconnectAlerts", json!(false), None, json!(true)),
        ("trayLeftClick", json!("open"), Some("bogus"), json!("flyout")),
        ("trayDoubleClick", json!("open"), Some("bogus"), json!("send_files")),
        ("trayMiddleClick", json!("none"), Some("bogus"), json!("play_pause")),
        ("trayMiddleDoubleClick", json!("none"), Some("bogus"), json!("toggle_window")),
        ("trayWheel", json!("none"), Some("bogus"), json!("volume")),
        ("trayHover", json!("off"), Some("bogus"), json!("flyout")),
        // As before the media icon's clicks and hover were settings (#1100, #1241):
        // one click never waits for a second one.
        ("mediaTrayHover", json!("flyout"), Some("bogus"), json!("off")),
        // It did nothing before it was a setting (#1854).
        ("mediaTrayWheel", json!("none"), Some("bogus"), json!("skip")),
        ("mediaTrayLeftClick", json!("play_pause"), Some("bogus"), json!("player_app")),
        ("mediaTrayDoubleClick", json!("play_pause"), Some(""), json!("flyout")),
        ("mediaTrayMiddleClick", json!("next"), Some("bogus"), json!("play_pause")),
        ("mediaTrayMiddleDoubleClick", json!("previous"), Some("bogus"), json!("none")),
        ("skipSeconds", json!(10), None, json!(5)),
        ("skipSeconds", json!(10), None, json!(30)),
    ];
    for (key, default, unknown, chosen) in cases {
        assert_eq!(read_and_saved(json!({ "theme": "bloom" }), key), default, "{key} missing");
        if let Some(unknown) = unknown {
            assert_eq!(read_and_saved(json!({ key: unknown }), key), default, "{key} unknown");
        }
        assert_ne!(chosen, default, "{key}");
        assert_eq!(read_and_saved(json!({ key: chosen }), key), chosen, "{key} chosen");
    }
    // The main icon's hover and the media icon's are their own.
    assert_eq!(
        read_and_saved(json!({ "trayHover": "flyout", "mediaTrayHover": "off" }), "trayHover"),
        "flyout"
    );
    assert_eq!(read_and_saved(json!({ "mediaTray": true, "trayHover": "off" }), "mediaTrayHover"), "flyout");
    // Its key in snake case is read too.
    assert_eq!(read_and_saved(json!({ "disconnect_alerts": true }), "disconnectAlerts"), true);
}

#[test]
fn starting_empty_is_off_until_chosen_and_takes_only_what_it_knows() {
    use nectarlink_core::StartEmpty;
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(start_empty(&old.start_empty), StartEmpty::default());
    assert!(!start_empty(&old.start_empty).any());

    let all = StartEmpty { clipboard: true, transfers: true, chats: true, timeline: true };
    assert_eq!(start_empty(&START_EMPTY_KINDS.join(",")), all);
    for (kind, expected) in [
        ("clipboard", StartEmpty { clipboard: true, ..StartEmpty::default() }),
        ("transfers", StartEmpty { transfers: true, ..StartEmpty::default() }),
        ("chats", StartEmpty { chats: true, ..StartEmpty::default() }),
        ("timeline", StartEmpty { timeline: true, ..StartEmpty::default() }),
    ] {
        assert_eq!(start_empty(kind), expected);
    }
    // The core has no notification history: this app deletes its own.
    assert!(!start_empty("notifications").any());
    for kind in START_EMPTY_KINDS {
        assert!(starts_without(kind, kind) && !starts_without("", kind) && !starts_without("all", kind));
    }
    assert_eq!(normalize_start_empty("timeline,notifications"), "notifications,timeline");
    // A later version's kind, or a broken value, deletes nothing here.
    let odd = Settings { start_empty: "photos, timeline,,all".into(), ..Settings::default() }.sanitized();
    assert_eq!(odd.start_empty, "timeline");
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), r#"{ "startEmpty": true, "uiScale": 125 }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).start_empty, "");
}

fn beside(device: &str, side: &str, monitor: &str, off: bool) -> BesidePlace {
    BesidePlace { device: device.into(), side: side.into(), monitor: monitor.into(), off }
}

/// 0.1.7 and older have one device and a side (#1807).
#[test]
fn the_one_device_beside_the_pc_becomes_a_place_and_older_versions_still_find_it() {
    let read = |json: &str| serde_json::from_str::<Settings>(json).unwrap().sanitized();
    let old = read(r#"{ "phoneBeside": "abc", "phoneBesideSide": "top" }"#);
    assert_eq!(old.beside_places, [beside("abc", "top", "", false)], "the outermost monitor, as before");
    assert_eq!((old.phone_beside.as_str(), old.phone_beside_side.as_str()), ("abc", "top"));
    assert!(read("{}").beside_places.is_empty());
    assert!(read(r#"{ "phoneBeside": "abc" }"#).beside_places.is_empty(), "no side: it was off");

    // The first that's on is theirs.
    let places = vec![beside("a", "left", "m1", true), beside("b", "right", "m2", false)];
    let new = Settings { beside_places: places.clone(), ..Settings::default() }.sanitized();
    assert_eq!((new.phone_beside.as_str(), new.phone_beside_side.as_str()), ("b", "right"));
    let again = read(&serde_json::to_string(&new).unwrap());
    assert_eq!(again.beside_places, places);
    // An older version that saved the file left only its own.
    let mut file = serde_json::to_value(&new).unwrap();
    file.as_object_mut().unwrap().remove("besidePlaces");
    assert_eq!(read(&file.to_string()).beside_places, [beside("b", "right", "", false)]);

    // They don't know the bottom edge.
    let below = vec![beside("a", "bottom", "m1", false), beside("b", "left", "m2", false)];
    let new = Settings { beside_places: below.clone(), ..Settings::default() }.sanitized();
    assert_eq!((new.phone_beside.as_str(), new.phone_beside_side.as_str()), ("b", "left"));
    assert_eq!(new.beside_places, below);
    // Nor does 0.1.7 know the top one.
    let side = |places: &[BesidePlace]| place_for_older(places);
    let above = [beside("a", "top", "m1", false), beside("b", "left", "m2", false)];
    assert_eq!(side(&above), ("b".into(), "left".into()));
    assert_eq!(side(&above[..1]), ("a".into(), "top".into()), "Nightlies do");
    let under = [beside("a", "bottom", "m1", false), beside("b", "top", "m2", false)];
    assert_eq!(side(&under), ("b".into(), "top".into()));
}

#[test]
fn a_place_has_one_device_and_a_device_one_place() {
    let kept = normalize_beside_places(vec![
        beside(" a ", "left", "m1", false),
        beside("a", "right", "m1", false),
        beside("b", "left", "m1", false),
        beside("b", "left", "m2", false),
        beside("c", "under", "m1", false),
        beside("", "top", "m1", false),
    ]);
    assert_eq!(kept, [beside("a", "left", "m1", false), beside("b", "left", "m2", false)]);
}
