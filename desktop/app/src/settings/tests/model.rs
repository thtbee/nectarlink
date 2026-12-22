// SPDX-License-Identifier: GPL-3.0-or-later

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
    assert!(!stream_pc_audio_to_phone());

    let settings = Settings {
        theme: Theme::Graphite,
        seed: "ocean".into(),
        color_mode: ColorMode::Dark,
        amoled: false,
        backdrop: false,
        fluent_backdrop: "mica_alt".into(),
        comb_motion: false,
        smooth_motion: !cfg!(windows),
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
        media_tray_left_click: "player_app".into(),
        media_tray_double_click: "flyout".into(),
        media_tray_middle_click: "previous".into(),
        media_tray_middle_double_click: "none".into(),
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
        mute_while_watched: false,
        boost_phone_speaker: true,
        pc_screen_resolution: 1080,
        pc_screen_fps: 60,
        own_name: "Study PC".into(),
        language: "zh_CN".into(),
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
        enter_sends: true,
        right_click_long_press: true,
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
        webcam_camera: "front".into(),
        webcam_source: "screen".into(),
        webcam_file: Some(r"C:\Videos\clip.mp4".into()),
        phone_mic_output: Some("{0.0.0.00000000}.{cable}".into()),
        phone_mic_gain: 250,
        call_mic: Some("{0.0.1.00000000}.{headset}".into()),
        timeline_retention_days: 30,
        chat_retention_days: 7,
        continuity_photo_hotkey: "Ctrl+Alt+P".into(),
        continuity_scan_hotkey: "Ctrl+Alt+S".into(),
        command_palette_hotkey: "Ctrl+Shift+Space".into(),
        shelf_hotkey: "Ctrl+Alt+E".into(),
        type_otp_hotkey_on: true,
        type_otp_hotkey: "Ctrl+Shift+F9".into(),
        local_api_enabled: true,
        local_api_port: 54321,
        local_api_private: true,
        agent_access_enabled: true,
        agent_read_only: true,
        clipboard_auto_copy_received_files: false,
        open_shared_files: true,
        received_folder: Some(PathBuf::from(r"D:\Phone")),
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
        bluetooth_link: true,
        notification_history_days: 7,
        notification_badge_all: true,
        mirror_quality: "sharper".into(),
        mirror_fps: 120,
        flow_follow_clipboard: false,
        phone_beside: String::new(),
        phone_beside_side: String::new(),
        hide_cursor_on_phone: false,
        beside_options: std::collections::HashMap::from([(
            "abc".to_owned(),
            BesideDeviceOptions {
                zone_position: "middle".into(),
                zone_height: 25,
                dwell_ms: 0,
                drag_to_scroll: true,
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
        settings_layout: SETTINGS_LAYOUT_ONE_PAGE.into(),
        settings_layout_offer: false,
        settings_layout_offer_done: true,
    };
    settings.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()), settings);
}

#[test]
fn ring_sound_defaults_to_none_and_is_left_out_of_the_file() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Settings::default().ring_sound, None);
    Settings::default().save(dir.path()).unwrap();
    let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(!text.contains("ringSound"));
    fs::write(dir.path().join(FILE_NAME), r#"{ "ringSound": "/home/me/bell.ogg" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).ring_sound, Some(PathBuf::from("/home/me/bell.ogg")));
}

#[test]
fn clear_photo_thumbnails_on_disconnect_defaults_to_false_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!Settings::default().clear_photo_thumbnails_on_disconnect);
    assert!(!Settings::load(dir.path()).clear_photo_thumbnails_on_disconnect);

    let settings = Settings { clear_photo_thumbnails_on_disconnect: true, ..Settings::default() };
    settings.save(dir.path()).unwrap();
    let loaded = Settings::load(dir.path());
    assert!(loaded.clear_photo_thumbnails_on_disconnect);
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
fn smaller_copied_photo_png_defaults_to_false_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!Settings::default().smaller_copied_photo_png);
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert!(!Settings::load(dir.path()).smaller_copied_photo_png);

    let settings = Settings { smaller_copied_photo_png: true, ..Settings::default() };
    settings.save(dir.path()).unwrap();
    assert!(Settings::load(dir.path()).smaller_copied_photo_png);
}

#[test]
fn clipboard_move_to_top_defaults_to_true_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    assert!(Settings::default().clipboard_move_to_top);
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert!(Settings::load(dir.path()).clipboard_move_to_top);

    let settings = Settings { clipboard_move_to_top: false, ..Settings::default() };
    settings.save(dir.path()).unwrap();
    assert!(!Settings::load(dir.path()).clipboard_move_to_top);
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
fn the_menu_bar_island_is_on_by_default_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    assert!(Settings::default().menu_bar_status);
    fs::write(dir.path().join(FILE_NAME), r#"{ "nectarIsland": true }"#).unwrap();
    let older = Settings::load(dir.path());
    assert!(older.menu_bar_status, "a file from before it existed");
    assert!(older.nectar_island, "the floating pill someone chose stays");

    let settings = Settings { menu_bar_status: false, ..Settings::default() };
    settings.save(dir.path()).unwrap();
    assert!(!Settings::load(dir.path()).menu_bar_status);
}

#[test]
fn the_media_tray_icon_is_off_by_default_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!Settings::default().media_tray);
    assert!(!Settings::default().media_tray_keep);
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    let old = Settings::load(dir.path());
    assert!(!old.media_tray && !old.media_tray_keep, "a file without the fields");

    let settings = Settings { media_tray: true, media_tray_keep: true, ..Settings::default() };
    settings.save(dir.path()).unwrap();
    let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(text.contains("\"mediaTray\": true") && text.contains("\"mediaTrayKeep\": true"), "{text}");
    let loaded = Settings::load(dir.path());
    assert!(loaded.media_tray && loaded.media_tray_keep);
}

#[test]
fn exclusive_playback_is_off_by_default() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!Settings::default().exclusive_playback);
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert!(!Settings::load(dir.path()).exclusive_playback, "a file without the field");

    let settings = Settings { exclusive_playback: true, ..Settings::default() };
    settings.save(dir.path()).unwrap();
    assert!(Settings::load(dir.path()).exclusive_playback);
}

#[test]
fn the_discord_status_is_off_by_default_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!Settings::default().discord_presence);
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert!(!Settings::load(dir.path()).discord_presence, "a file without the field");

    let settings = Settings { discord_presence: true, ..Settings::default() };
    settings.save(dir.path()).unwrap();
    let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(text.contains("\"discordPresence\": true"), "{text}");
    assert!(Settings::load(dir.path()).discord_presence);
}

#[test]
fn media_view_defaults_to_one_player_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Settings::default().media_view, "player");
    fs::write(dir.path().join(FILE_NAME), r#"{ "mediaView": "grid" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).media_view, "player", "an unknown view reads as one player");

    let settings = Settings { media_view: "list".into(), ..Settings::default() };
    settings.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).media_view, "list");
}

#[test]
fn media_layout_and_options_default_and_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let def = Settings::default();
    assert_eq!(def.media_layout, "compact");
    assert!(def.media_show_open_app);
    assert!(!def.media_active_at_bottom);

    fs::write(dir.path().join(FILE_NAME), r#"{ "mediaLayout": "bogus" }"#).unwrap();
    let loaded = Settings::load(dir.path());
    assert_eq!(loaded.media_layout, "compact");
    assert!(loaded.media_show_open_app, "missing field keeps default true");
    assert!(!loaded.media_active_at_bottom);

    for layout in ["controls", "full"] {
        let s = Settings {
            media_layout: layout.into(),
            media_show_open_app: false,
            media_active_at_bottom: true,
            ..Settings::default()
        };
        s.save(dir.path()).unwrap();
        let got = Settings::load(dir.path());
        assert_eq!(got.media_layout, layout);
        assert!(!got.media_show_open_app);
        assert!(got.media_active_at_bottom);
    }
}

#[test]
fn media_solid_colour_is_off_by_default_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!Settings::default().media_solid_colour);
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert!(!Settings::load(dir.path()).media_solid_colour);

    let settings = Settings { media_solid_colour: true, ..Settings::default() };
    settings.save(dir.path()).unwrap();
    assert!(Settings::load(dir.path()).media_solid_colour);
    assert!(fs::read_to_string(dir.path().join(FILE_NAME)).unwrap().contains("\"mediaSolidColour\": true"));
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
fn hide_from_screen_capture_defaults_to_false_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!Settings::default().hide_from_screen_capture);
    assert!(!Settings::load(dir.path()).hide_from_screen_capture);

    let settings = Settings { hide_from_screen_capture: true, ..Settings::default() };
    settings.save(dir.path()).unwrap();
    let loaded = Settings::load(dir.path());
    assert!(loaded.hide_from_screen_capture);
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
fn show_chat_apps_in_messages_defaults_on_and_roundtrips() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert!(Settings::load(dir.path()).show_chat_apps_in_messages);

    let custom = Settings { show_chat_apps_in_messages: false, ..Settings::default() };
    custom.save(dir.path()).unwrap();
    assert!(!Settings::load(dir.path()).show_chat_apps_in_messages);
}

#[test]
fn notification_sound_defaults_on_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert!(Settings::load(dir.path()).notification_sound, "on, as before the switch (#1102)");

    let quiet = Settings { notification_sound: false, ..Settings::default() };
    quiet.save(dir.path()).unwrap();
    assert!(!Settings::load(dir.path()).notification_sound);
}

#[test]
fn settings_layout_defaults_to_the_sidebar_and_reads_back() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Settings::load(dir.path()).settings_layout, "sidebar", "a new install");
    let s = Settings { settings_layout: "one_page".into(), ..Settings::default() };
    s.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).settings_layout, "one_page");
    let odd = Settings { settings_layout: "cards".into(), ..Settings::default() };
    assert_eq!(odd.sanitized().settings_layout, "sidebar", "a value from a newer build");
    // A file from before #813 has no such field.
    std::fs::write(dir.path().join(FILE_NAME), r#"{"theme":"bloom"}"#).unwrap();
    assert_eq!(Settings::load(dir.path()).settings_layout, "sidebar");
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
fn disconnect_alerts_defaults_off_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert!(!Settings::load(dir.path()).disconnect_alerts, "off by default (#1245)");

    let on = Settings { disconnect_alerts: true, ..Settings::default() };
    on.save(dir.path()).unwrap();
    assert!(Settings::load(dir.path()).disconnect_alerts);

    fs::write(dir.path().join(FILE_NAME), r#"{ "disconnect_alerts": true }"#).unwrap();
    assert!(Settings::load(dir.path()).disconnect_alerts, "snake_case alias loads");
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
        },
    );
    map.insert(
        "devB".to_owned(),
        BesideDeviceOptions {
            zone_position: "bottom".into(),
            zone_height: 99,
            dwell_ms: 5000,
            drag_to_scroll: false,
        },
    );
    map.insert(
        "devDefault".to_owned(),
        BesideDeviceOptions {
            zone_position: "unknown".into(),
            zone_height: 50,
            dwell_ms: 200,
            drag_to_scroll: false,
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
        }
    );
    assert_eq!(
        loaded.beside_options["devB"],
        BesideDeviceOptions {
            zone_position: "bottom".into(),
            zone_height: 75,
            dwell_ms: 2000,
            drag_to_scroll: false,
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
