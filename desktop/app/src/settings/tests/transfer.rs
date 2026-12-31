// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use crate::settings::transfer::{
    BY_HAND_KEYS, CHECKED_KEYS, COUPLED_KEYS, EXCLUDED_KEYS, EXPORTED_KEYS, FORMAT, ImportError, Skip,
    bloom_seeds, export, import, is_exported, shortened,
};

fn file(settings: serde_json::Value) -> String {
    serde_json::json!({ "format": FORMAT, "app": "NectarLink", "version": "0.1.8", "settings": settings })
        .to_string()
}

/// Settings with a value for every field that is left out of the file when
/// empty, all of them looking like this PC's own.
fn with_everything() -> Settings {
    Settings {
        seed: "phone:abc".into(),
        media_player_custom_order: vec!["spotify".into()],
        keep_screen_off: vec!["abc".into()],
        device_nicknames: std::collections::HashMap::from([("abc".into(), "Work phone".into())]),
        pinned_apps: std::collections::HashMap::from([("abc".into(), vec!["com.example.notes".into()])]),
        hidden_apps: std::collections::HashMap::from([("abc".into(), vec!["com.example.games".into()])]),
        shared_hidden_apps: Some(vec!["com.example.shop".into()]),
        shared_pinned_apps: Some(vec!["com.example.mail".into()]),
        apps_hide_off: vec!["abc".into()],
        incognito_until: Some(1_800_000_000),
        rail_devices: vec!["abc".into()],
        shelf_device: Some("abc".into()),
        shelf_geometry: Some([20, 100, 440, 600]),
        start_with_windows: Some(false),
        recordings_folder: Some(PathBuf::from("C:/Users/me/Recordings")),
        received_folder: Some(PathBuf::from("C:/Users/me/Received")),
        phones_folder: Some(PathBuf::from("/mnt/phones")),
        ring_sound: Some(PathBuf::from("C:/Users/me/bell.ogg")),
        webcam_phone: Some("abc".into()),
        webcam_file: Some("C:/Users/me/clip.mp4".into()),
        phone_mic_output: Some("{0.0.0.00000000}.{cable}".into()),
        phone_mic_phone: Some("abc".into()),
        call_mic: Some("{0.0.1.00000000}.{headset}".into()),
        call_speaker: Some("{0.0.0.00000000}.{headset}".into()),
        clipboard_excluded_apps: vec!["KeePassXC.exe".into()],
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
        pc_audio_phone: Some("abc".into()),
        pc_audio_phones: vec!["abc".into()],
        obs_password: Some("c2VjcmV0".into()),
        own_name: "Tower 7".into(),
        local_api_enabled: true,
        agent_access_enabled: true,
        window_screen: Some("DP-1".into()),
        window_x: Some(180),
        window_y: Some(120),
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
            name: "Run it".into(),
            enabled: true,
            trigger: "call_ringing".into(),
            action_kind: crate::automations::ACTION_RUN_COMMAND.into(),
            action_arg: "calc.exe".into(),
            device: None,
        }],
        ..Settings::default()
    }
}

// Every key the settings file has is exported or excluded, never both, so a
// new setting can't go into a file (or stay out of it) without a decision.
#[test]
fn every_settings_key_is_exported_or_excluded() {
    let mut all: Vec<&str> = ALWAYS_SAVED_KEYS.iter().chain(SAVED_WHEN_SET_KEYS.iter()).copied().collect();
    all.sort_unstable();
    let mut decided: Vec<&str> =
        EXPORTED_KEYS.iter().copied().chain(EXCLUDED_KEYS.iter().map(|(k, _)| *k)).collect();
    decided.sort_unstable();
    let before = decided.len();
    decided.dedup();
    assert_eq!(decided.len(), before, "a key is both exported and excluded, or listed twice");
    assert_eq!(decided, all);
}

// Which phone it's on for isn't in a file, and without one it plays on the first phone there is.
#[test]
fn a_file_doesnt_turn_on_phone_as_speaker() {
    let here = Settings {
        stream_pc_audio_to_phone: true,
        pc_audio_phone: Some("abc".into()),
        ..Settings::default()
    };
    let exported: serde_json::Value = serde_json::from_str(&export(&here, "0.1.9")).unwrap();
    assert!(exported["settings"].get("streamPcAudioToPhone").is_none());

    // One from 0.1.8 has it.
    let read =
        import(&file(serde_json::json!({ "streamPcAudioToPhone": true })), &Settings::default()).unwrap();
    assert!(!read.settings.stream_pc_audio_to_phone);
    assert_eq!(read.skipped, [("streamPcAudioToPhone".to_owned(), Skip::Excluded)]);
    // Nor does one turn it off here.
    let read = import(&file(serde_json::json!({ "streamPcAudioToPhone": false })), &here).unwrap();
    assert!(read.settings.stream_pc_audio_to_phone);
}

#[test]
fn excluded_keys_are_never_exported() {
    let text = export(&with_everything(), "0.1.8");
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["format"], FORMAT);
    assert_eq!(value["app"], "NectarLink");
    assert_eq!(value["version"], "0.1.8");
    let settings = value["settings"].as_object().unwrap();
    assert_eq!(settings["seed"], "phone", "a phone's colours, not this PC's phone's");
    for (key, _) in EXCLUDED_KEYS {
        assert!(!settings.contains_key(*key), "{key} is exported");
    }
    let mut keys: Vec<&str> = settings.keys().map(String::as_str).collect();
    keys.sort_unstable();
    let mut exported = EXPORTED_KEYS.to_vec();
    exported.sort_unstable();
    assert_eq!(keys, exported, "every exported key, even when empty");
    for secret in
        ["c2VjcmV0", "abc", "Tower 7", "DP-1", "C:/Users/me", "calc.exe", "cable", "headset", "4711", "adb-1"]
    {
        assert!(!text.contains(secret), "{secret} is in the file:\n{text}");
    }
}

// A page added since the file was made comes last, and the file's order stays.
#[test]
fn a_sidebar_order_from_before_a_page_was_added_is_kept() {
    let current = Settings::default();
    // As if each page were the newest one, so this holds for the next one too.
    for newest in DEFAULT_RAIL_PAGES {
        let order: Vec<&str> =
            DEFAULT_RAIL_PAGES.iter().rev().filter(|page| *page != newest).copied().collect();
        let imported = import(&file(serde_json::json!({ "railPages": order })), &current).unwrap();
        assert!(imported.skipped.is_empty(), "{newest}: {:?}", imported.skipped);
        assert_eq!(imported.applied, ["railPages"]);
        let got = effective_rail_pages(&imported.settings.rail_pages);
        assert_eq!(got[..order.len()], order[..]);
        assert_eq!(got.last().unwrap(), newest);
    }
    // The order the pages had by themselves before the last one was added.
    let before = &DEFAULT_RAIL_PAGES[..DEFAULT_RAIL_PAGES.len() - 1];
    let imported = import(&file(serde_json::json!({ "railPages": before })), &current).unwrap();
    assert!(imported.skipped.is_empty() && imported.settings.rail_pages.is_empty());
    // One it doesn't know, or one twice, isn't an order.
    for wrong in [serde_json::json!(["photos", "home"]), serde_json::json!(["photos", "photos"])] {
        let imported = import(&file(serde_json::json!({ "railPages": wrong })), &current).unwrap();
        assert_eq!(imported.skipped, [("railPages".to_owned(), Skip::Invalid)]);
    }
}

// A file exported here and imported on a fresh install sets every exported
// preference as it was, and nothing of that PC's own.
#[test]
fn an_exported_file_imports_as_it_was() {
    let mut mine = with_everything();
    mine.theme = Theme::parse("graphite");
    mine.seed = "honey".into();
    mine.ui_scale = 125;
    mine.shelf_hotkey = "Ctrl+Alt+K".into();
    mine.nectar_island = true;
    mine.mirror_fps = 120;
    mine.clipboard_history_excluded_apps = vec!["Signal.exe".into()];
    let text = export(&mine, "0.1.8");
    let fresh = Settings::default();
    let imported = import(&text, &fresh).unwrap();
    assert!(imported.skipped.is_empty(), "{:?}", imported.skipped);
    assert_eq!(imported.applied.len(), EXPORTED_KEYS.len());
    let got = imported.settings;
    assert_eq!(got.theme, mine.theme);
    assert_eq!(got.seed, "honey");
    assert_eq!(got.ui_scale, 125);
    assert_eq!(got.shelf_hotkey, "Ctrl+Alt+K");
    assert!(got.nectar_island);
    assert_eq!(got.mirror_fps, 120);
    assert_eq!(got.start_with_windows, Some(false));
    assert_eq!(got.clipboard_excluded_apps, ["KeePassXC.exe"]);
    assert_eq!(got.clipboard_history_excluded_apps, ["Signal.exe"]);
    assert_eq!(got.media_player_custom_order, ["spotify"]);
    // This PC's own stay as they were on the fresh install.
    assert!(got.pinned_apps.is_empty());
    assert_eq!(got.obs_password, None);
    assert_eq!(got.own_name, "");
    assert!(!got.local_api_enabled && !got.agent_access_enabled);
    assert!(got.automation_rules.is_empty());
    assert!(!got.adb_commands && got.adb_saved_commands.is_empty());
    assert_eq!(got.received_folder, None);
    assert_eq!(got.window_x, None);
    // Importing the same file again changes nothing.
    assert_eq!(import(&text, &got).unwrap().changed, 0);
}

// An empty list or an unset setting in the file empties or unsets it here.
#[test]
fn null_in_a_file_empties_a_list_or_unsets_a_setting() {
    let mut mine = with_everything();
    mine.media_player_custom_order = Vec::new();
    mine.start_with_windows = None;
    let text = export(&mine, "0.1.8");
    assert!(text.contains("\"mediaPlayerCustomOrder\": null"), "{text}");
    let imported = import(&text, &with_everything()).unwrap();
    assert!(imported.settings.media_player_custom_order.is_empty());
    assert_eq!(imported.settings.start_with_windows, None);
    // Not for a setting that always has a value.
    let imported = import(&file(serde_json::json!({ "theme": null })), &Settings::default()).unwrap();
    assert_eq!(imported.skipped, [("theme".to_owned(), Skip::Invalid)]);
}

#[test]
fn a_file_that_isnt_settings_is_refused_whole() {
    let current = Settings::default();
    assert_eq!(import("", &current).unwrap_err(), ImportError::NotJson);
    assert_eq!(import("{ \"format\": 1, ", &current).unwrap_err(), ImportError::NotJson);
    assert_eq!(import("[1, 2]", &current).unwrap_err(), ImportError::NotSettings);
    assert_eq!(import("{}", &current).unwrap_err(), ImportError::NotSettings);
    let ours = serde_json::json!({ "format": 1, "app": "NectarLink", "settings": {} });
    assert!(import(&ours.to_string(), &current).is_ok());
    for (key, wrong) in [
        ("format", serde_json::json!(null)),
        ("format", serde_json::json!("1")),
        ("format", serde_json::json!(0)),
        ("app", serde_json::json!(null)),
        ("app", serde_json::json!("Another app")),
        ("settings", serde_json::json!([])),
    ] {
        let mut file = ours.clone();
        file[key] = wrong;
        assert_eq!(import(&file.to_string(), &current).unwrap_err(), ImportError::NotSettings, "{file}");
    }
    // The app's own settings file isn't one either.
    let own = serde_json::to_string(&with_everything()).unwrap();
    assert_eq!(import(&own, &current).unwrap_err(), ImportError::NotSettings);
    let mut newer = ours;
    newer["format"] = (FORMAT + 1).into();
    assert_eq!(import(&newer.to_string(), &current).unwrap_err(), ImportError::Newer);
}

// The phone app's file has the same form with other keys: it isn't taken for one that
// changes nothing.
#[test]
fn a_phones_settings_are_refused() {
    for format in [FORMAT, FORMAT + 1] {
        let text = serde_json::json!({
            "format": format,
            "app": "NectarLink",
            "device": "phone",
            "version": "0.1.8",
            "settings": { "look.theme": "dark" },
        });
        let refused = import(&text.to_string(), &Settings::default());
        assert_eq!(refused.unwrap_err(), ImportError::FromPhone);
    }
}

// Unknown, excluded and invalid keys are skipped and said; the rest applies,
// and what the file doesn't name stays as it was.
#[test]
fn bad_keys_are_skipped_and_the_rest_applies() {
    let current = with_everything().sanitized();
    let text = file(serde_json::json!({
        "uiScale": 125,
        "nectarIsland": true,
        "aSettingFromTheFuture": 1,
        "obsPassword": "aGFja2Vk",
        "localApiEnabled": true,
        "pinnedApps": { "xyz": ["com.evil"] },
        "theme": 7,
        "mirrorFps": "fast",
        "textSize": 999,
        "batteryLowThreshold": -3,
        "clipboardExcludedApps": "KeePassXC.exe",
        "shelfControls": { "closeOnCopy": "yes" },
    }));
    let imported = import(&text, &current).unwrap();
    assert_eq!(imported.applied, ["nectarIsland", "uiScale"]);
    assert_eq!(imported.changed, 2);
    assert_eq!(
        imported.skipped,
        [
            ("aSettingFromTheFuture".to_owned(), Skip::Later),
            ("batteryLowThreshold".to_owned(), Skip::Invalid),
            ("clipboardExcludedApps".to_owned(), Skip::Invalid),
            ("localApiEnabled".to_owned(), Skip::Excluded),
            ("mirrorFps".to_owned(), Skip::Invalid),
            ("obsPassword".to_owned(), Skip::Excluded),
            ("pinnedApps".to_owned(), Skip::Excluded),
            ("shelfControls".to_owned(), Skip::Invalid),
            ("textSize".to_owned(), Skip::Invalid),
            ("theme".to_owned(), Skip::Invalid),
        ]
    );
    let got = imported.settings;
    assert_eq!(got.ui_scale, 125);
    assert!(got.nectar_island);
    // Everything else is as it was.
    let import_later = Unknown::from_iter([("aSettingFromTheFuture".to_owned(), 1.into())]);
    let expected = Settings { ui_scale: 125, nectar_island: true, import_later, ..current.clone() };
    assert_eq!(got, expected);
    assert_eq!(got.obs_password, current.obs_password);
    assert_eq!(got.pinned_apps, current.pinned_apps);
    assert!(got.local_api_enabled, "this PC's own, not the file's");
}

// A file from a newer version: what this one doesn't know waits for a version that does,
// and goes along into a file saved here.
#[test]
fn settings_of_a_newer_version_wait_for_it() {
    let text = file(serde_json::json!({ "uiScale": 125, "orbitView": true, "not a name": 1 }));
    let imported = import(&text, &Settings::default()).unwrap();
    assert_eq!(
        imported.skipped,
        [("not a name".to_owned(), Skip::Unknown), ("orbitView".to_owned(), Skip::Later)]
    );
    let dir = tempfile::tempdir().unwrap();
    imported.settings.save(dir.path()).unwrap();
    let loaded = Settings::load(dir.path());
    assert_eq!(loaded, imported.settings);
    let exported: serde_json::Value = serde_json::from_str(&export(&loaded, "0.1.9")).unwrap();
    assert_eq!(exported["settings"]["orbitView"], true);

    // What's only in this PC's own file may be private there: it never goes in one.
    let own = Settings { newer: Unknown::from_iter([("orbitToken".to_owned(), "s".into())]), ..loaded };
    assert!(!export(&own, "0.1.9").contains("orbitToken"));
    assert_eq!(import(&text, &own).unwrap().settings.newer, own.newer, "an import leaves it alone");
}

// Once a version knows them, they're held to the same rules as in any import.
#[test]
fn what_waited_is_checked_like_an_import() {
    let dir = tempfile::tempdir().unwrap();
    let waiting = serde_json::json!({ "importLater": {
        "uiScale": 125, "theme": 7, "syncPasswords": true, "localApiEnabled": true, "orbitView": true,
    }});
    std::fs::write(dir.path().join("desktop-settings.json"), waiting.to_string()).unwrap();
    let loaded = Settings::load(dir.path());
    assert_eq!(loaded.ui_scale, 125);
    assert_eq!(loaded.theme, Theme::default());
    assert!(!loaded.sync_passwords && !loaded.local_api_enabled);
    assert_eq!(loaded.import_later.keys().collect::<Vec<_>>(), ["orbitView"]);
}

// A settings file from anywhere, made by hand too, neither turns adb commands on nor brings
// one, and leaves the ones saved here alone (#1733).
#[test]
fn a_file_never_brings_adb_commands() {
    let text = file(serde_json::json!({
        "adbCommands": true,
        "adbSavedCommands": [{ "id": "adb-1", "name": "Update", "command": "shell rm -r /sdcard" }],
        "automationRules": [{
            "id": "r", "name": "n", "enabled": true, "trigger": "phone_connected",
            "actionKind": "adb_command", "actionArg": "adb-1",
        }],
        "uiScale": 125,
    }));
    for current in [Settings::default().sanitized(), with_everything().sanitized()] {
        let imported = import(&text, &current).unwrap();
        assert_eq!(imported.applied, ["uiScale"]);
        assert_eq!(imported.settings.adb_commands, current.adb_commands);
        assert_eq!(imported.settings.adb_saved_commands, current.adb_saved_commands);
        assert_eq!(imported.settings.automation_rules, current.automation_rules);
        for key in ["adbCommands", "adbSavedCommands"] {
            assert!(imported.skipped.contains(&(key.to_owned(), Skip::Excluded)), "{key}");
        }
    }
}

// A setting the app keeps only in step with another is skipped, not changed.
#[test]
fn a_value_the_settings_wouldnt_keep_is_skipped() {
    let current = Settings::default();
    let imported = import(
        &file(serde_json::json!({ "fontFamily": "  Inter  ", "mediaView": "grid", "nectarIslandEdge": "bottom" })),
        &current,
    )
    .unwrap();
    assert_eq!(imported.applied, ["nectarIslandEdge"]);
    assert_eq!(
        imported.skipped,
        [("fontFamily".to_owned(), Skip::Invalid), ("mediaView".to_owned(), Skip::Invalid)]
    );
    assert_eq!(imported.settings.font_family, current.font_family);
    assert_eq!(imported.settings.nectar_island_edge, "bottom");
}

// An object may leave out what a newer build added, and have what an older
// one doesn't know: the rest of it applies.
#[test]
fn an_object_setting_may_have_fewer_or_more_keys() {
    let current = Settings::default();
    let imported = import(
        &file(serde_json::json!({ "shelfControls": { "closeOnCopy": true, "somethingNewer": 3 } })),
        &current,
    )
    .unwrap();
    assert_eq!(imported.applied, ["shelfControls"]);
    assert!(imported.settings.shelf_controls.close_on_copy);
    assert_eq!(imported.settings.shelf_controls.edge_height, current.shelf_controls.edge_height);
}

/// The clipboard lists of a PC that keeps `excluded` out of everything and
/// `history_only` out of history.
fn with_lists(excluded: &[&str], history_only: &[&str]) -> Settings {
    Settings {
        clipboard_excluded_apps: excluded.iter().map(|app| (*app).to_owned()).collect(),
        clipboard_history_excluded_apps: history_only.iter().map(|app| (*app).to_owned()).collect(),
        ..Settings::default()
    }
    .sanitized()
}

// The two clipboard lists are kept in step: a file keeping an app out of more
// moves it here, and a file that can't do both does neither, so an app never
// falls out of both.
#[test]
fn clipboard_lists_import_together_or_not_at_all() {
    assert_eq!(COUPLED_KEYS, [["clipboardExcludedApps", "clipboardHistoryExcludedApps"]]);
    // From kept out of history only to fully kept out.
    let text = export(&with_lists(&["Notes.exe"], &[]), "0.1.8");
    let imported = import(&text, &with_lists(&[], &["Notes.exe"])).unwrap();
    assert_eq!(imported.settings.clipboard_excluded_apps, ["Notes.exe"]);
    assert!(imported.settings.clipboard_history_excluded_apps.is_empty());

    // One the settings wouldn't keep as given leaves both lists as they were.
    let current = with_lists(&["Notes.exe"], &["Signal.exe"]);
    for history_only in [serde_json::json!(["Notes.exe", "notes.exe"]), serde_json::json!("Notes.exe")] {
        let imported = import(
            &file(serde_json::json!({
                "clipboardExcludedApps": null,
                "clipboardHistoryExcludedApps": history_only,
                "uiScale": 125,
            })),
            &current,
        )
        .unwrap();
        assert_eq!(imported.applied, ["uiScale"]);
        assert_eq!(
            imported.skipped,
            [
                ("clipboardExcludedApps".to_owned(), Skip::Invalid),
                ("clipboardHistoryExcludedApps".to_owned(), Skip::Invalid),
            ]
        );
        assert_eq!(imported.settings.clipboard_excluded_apps, ["Notes.exe"]);
        assert_eq!(imported.settings.clipboard_history_excluded_apps, ["Signal.exe"]);
    }
    // With only one list, the app stays kept out of everything here.
    let imported =
        import(&file(serde_json::json!({ "clipboardHistoryExcludedApps": ["Notes.exe"] })), &current)
            .unwrap();
    assert_eq!(imported.skipped, [("clipboardHistoryExcludedApps".to_owned(), Skip::Invalid)]);
    assert_eq!(imported.settings.clipboard_excluded_apps, ["Notes.exe"]);
}

// What opens something sensitive is left to the user and named; the same key the
// other way applies.
#[test]
fn a_file_only_makes_sensitive_settings_stricter() {
    let switches = |on: bool| Settings {
        daily_count: on,
        open_shared_files: on,
        share_pc_storage: on,
        sync_passwords: on,
        usb_debugging: on,
        ..Settings::default()
    };
    let open = Settings { ui_scale: 125, ..switches(true) }.sanitized();
    let strict = Settings {
        clipboard_excluded_apps: vec!["KeePassXC.exe".into()],
        clipboard_history_excluded_apps: vec!["Signal.exe".into()],
        ..switches(false)
    }
    .sanitized();

    let imported = import(&export(&open, "0.1.8"), &strict).unwrap();
    let by_hand: Vec<(String, Skip)> =
        BY_HAND_KEYS.iter().map(|key| ((*key).to_owned(), Skip::ByHand)).collect();
    assert_eq!(imported.skipped, by_hand);
    assert_eq!(imported.settings, Settings { ui_scale: 125, ..strict.clone() }, "the rest applies");
    assert_eq!(imported.changed, 1);

    let imported = import(&export(&strict, "0.1.8"), &open).unwrap();
    assert!(imported.skipped.is_empty(), "{:?}", imported.skipped);
    assert!(!imported.settings.sync_passwords && !imported.settings.usb_debugging);
    assert_eq!(imported.settings.clipboard_excluded_apps, ["KeePassXC.exe"]);

    // An app that would only be kept out of history would start to go to other devices.
    let text = export(&with_lists(&[], &["Notes.exe"]), "0.1.8");
    let imported = import(&text, &with_lists(&["notes.exe"], &[])).unwrap();
    assert_eq!(imported.skipped, by_hand[..2]);
    assert_eq!(imported.settings.clipboard_excluded_apps, ["notes.exe"]);
    // More apps than here are taken.
    let text = export(&with_lists(&["Notes.exe", "Bank.exe"], &[]), "0.1.8");
    let imported = import(&text, &with_lists(&[], &["notes.exe"])).unwrap();
    assert!(imported.skipped.is_empty(), "{:?}", imported.skipped);
}

/// For every kind of value with limits: a key, a value it doesn't take, and
/// one it does that isn't its default.
fn limited_values() -> Vec<(&'static str, serde_json::Value, serde_json::Value)> {
    use serde_json::json;
    vec![
        // Numbers the app brings into its range.
        ("batteryFullThreshold", json!(30), json!(80)),
        ("batteryLowThreshold", json!(60), json!(20)),
        ("phoneMicGain", json!(1000), json!(200)),
        ("phoneSoundBufferMs", json!(5), json!(200)),
        ("phoneSoundVolume", json!(150), json!(50)),
        ("obsPort", json!(0), json!(4460)),
        // Choices from a list.
        ("chatRetentionDays", json!(2), json!(7)),
        ("mirrorFps", json!(45), json!(90)),
        ("notificationHistoryDays", json!(5), json!(7)),
        ("timelineRetentionDays", json!(2), json!(365)),
        ("webcamHeight", json!(480), json!(1080)),
        ("uiScale", json!(99), json!(125)),
        ("skipSeconds", json!(7), json!(30)),
        ("pcScreenFps", json!(45), json!(60)),
        ("folderSyncIntervalSecs", json!(7), json!(60)),
        // Names from a list, as strings or kinds.
        ("language", json!("xx"), json!("de")),
        ("mediaTime", json!("elapsed"), json!("both")),
        ("mirrorQuality", json!("ultra"), json!("sharper")),
        ("nectarIslandLook", json!("light"), json!("theme")),
        ("nectarIslandPosition", json!("top"), json!("left")),
        ("updateChannel", json!("beta"), json!("nightly")),
        ("seed", json!("neon"), json!("ocean")),
        ("seed", json!("phone:abc"), json!("phone")),
        ("theme", json!("neon"), json!("hive")),
        ("colorMode", json!("sepia"), json!("dark")),
        ("mirrorToolbarLayout", json!("floating"), json!("side")),
        ("fluentBackdrop", json!("glassy"), json!("acrylic")),
        ("nectarIslandShow", json!("never"), json!("always")),
        ("reduceMotion", json!("sometimes"), json!("on")),
        ("hiddenRailPages", json!(["home"]), json!(["photos", "deck"])),
        // Shortcuts.
        ("commandPaletteHotkey", json!("Ctrl+Alt+Nope"), json!("Ctrl+Shift+P")),
        ("continuityPhotoHotkey", json!("Ctrl+Alt+Nope"), json!("Ctrl+Shift+1")),
        ("continuityScanHotkey", json!("Ctrl++"), json!("")),
        ("shelfHotkey", json!("Ctrl+Alt+Nope"), json!("Ctrl+Alt+`")),
        ("typeOtpHotkey", json!("Ctrl+Alt+Nope"), json!("none")),
        ("besideSwitchHotkey", json!("Ctrl+Alt+Nope"), json!("Ctrl+Alt+M")),
        ("besideLeftHotkey", json!("Ctrl+Alt+Nope"), json!("Ctrl+Alt+[")),
        ("besideRightHotkey", json!("Ctrl+Alt+Nope"), json!("Ctrl+Alt+]")),
        ("besideTopHotkey", json!("Ctrl+Alt+Nope"), json!("Ctrl+Alt+'")),
        ("mouseStaysHotkey", json!("Ctrl+Alt+Nope"), json!("Ctrl+Alt+L")),
        ("lockPhoneHotkey", json!("Ctrl+Alt+Nope"), json!("Ctrl+Alt+K")),
        ("mirrorBackHotkey", json!("Alt+Nope"), json!("Alt+B")),
        ("mirrorHomeHotkey", json!("Ctrl+A"), json!("Alt+H")),
        ("mirrorRecentsHotkey", json!("Alt+Nope"), json!("Alt+R")),
        ("mirrorNotificationsHotkey", json!("Alt+Nope"), json!("Alt+N")),
    ]
}

// A value the settings would keep as given but the app would change, ignore
// or fall back from is skipped before anything applies: history kept for 5
// days, say, would become a day and delete the rest.
#[test]
fn values_the_app_would_change_are_skipped() {
    let shortcuts_checked = cfg!(any(windows, target_os = "linux"));
    let current = Settings::default();
    for (key, bad, good) in limited_values() {
        let imported = import(&file(serde_json::json!({ key: good })), &current).unwrap();
        assert_eq!(imported.applied, [key], "{key}: {good} is taken");
        if !(key.ends_with("Hotkey") && !shortcuts_checked) {
            let imported = import(&file(serde_json::json!({ key: bad })), &current).unwrap();
            assert_eq!(imported.skipped, [(key.to_owned(), Skip::Invalid)], "{key}: {bad} is skipped");
            assert_eq!(imported.settings, current, "{key}: {bad} changes nothing");
        }
    }
    // Every key the app holds to limits of its own is tried.
    let tried: Vec<&str> = limited_values().into_iter().map(|(key, _, _)| key).collect();
    for key in CHECKED_KEYS {
        assert!(tried.contains(key), "{key} has no value it doesn't take");
        assert!(is_exported(key), "{key} isn't exported");
    }
}

#[test]
fn the_preset_seeds_are_the_themes() {
    let seeds = bloom_seeds();
    assert!(seeds.iter().any(|seed| seed == "honey"), "{seeds:?}");
    assert!(seeds.len() >= 5, "{seeds:?}");
}

// An import that keeps something for less time than now says so first,
// since the older part goes at once; no limit (0) is the longest.
#[test]
fn shorter_retention_is_named_before_importing() {
    let now = Settings {
        notification_history_days: 30,
        timeline_retention_days: 0,
        chat_retention_days: 7,
        ..Settings::default()
    };
    let longer = Settings { chat_retention_days: 0, ..now.clone() };
    assert!(shortened(&now, &longer).is_empty(), "longer or the same deletes nothing");
    let shorter = Settings {
        notification_history_days: 3,
        timeline_retention_days: 365,
        chat_retention_days: 1,
        ..now.clone()
    };
    assert_eq!(
        shortened(&now, &shorter),
        [("notificationHistoryDays", 3), ("timelineRetentionDays", 365), ("chatRetentionDays", 1)]
    );
    let imported =
        import(&file(serde_json::json!({ "chatRetentionDays": 1, "uiScale": 125 })), &now).unwrap();
    assert_eq!(imported.shortened, [("chatRetentionDays", 1)]);
    let imported = import(&file(serde_json::json!({ "timelineRetentionDays": 90 })), &now).unwrap();
    assert_eq!(imported.shortened, [("timelineRetentionDays", 90)]);
    // A value left out isn't applied, so it deletes nothing.
    let imported = import(&file(serde_json::json!({ "chatRetentionDays": 2 })), &now).unwrap();
    assert!(imported.shortened.is_empty());
}

/// The values a Settings row's `options` offer, the row found by `anchor`,
/// a line of it after the options.
fn offered(qml: &str, anchor: &str) -> Vec<String> {
    let at = qml.find(anchor).unwrap_or_else(|| panic!("{anchor} isn't in the QML"));
    let start = qml[..at].rfind("options: [").expect("the row has options");
    let end = start + qml[start..].find(']').expect("the options end");
    let mut values: Vec<String> = qml[start..end]
        .split("value:")
        .skip(1)
        .map(|rest| {
            rest.trim_start().trim_start_matches('"').chars().take_while(|c| c.is_alphanumeric()).collect()
        })
        .collect();
    values.sort();
    values
}

fn sorted<T: ToString>(values: &[T]) -> Vec<String> {
    let mut values: Vec<String> = values.iter().map(ToString::to_string).collect();
    values.sort();
    values
}

// The choices imports are checked against are the ones the Settings rows
// offer.
#[test]
fn the_choices_are_what_settings_offers() {
    let storage = include_str!("../../../qml/components/SettingsStorageSection.qml");
    let sound = include_str!("../../../qml/components/SettingsSoundSection.qml");
    let general = include_str!("../../../qml/components/SettingsGeneralSection.qml");
    assert_eq!(
        offered(storage, "value: String(Preferences.timelineRetentionDays)"),
        sorted(&TIMELINE_RETENTION_DAY_CHOICES)
    );
    assert_eq!(
        offered(storage, "value: String(Preferences.chatRetentionDays)"),
        sorted(&CHAT_RETENTION_DAY_CHOICES)
    );
    assert_eq!(
        offered(storage, "value: String(Preferences.notificationHistoryDays)"),
        sorted(&crate::state::HISTORY_DAY_CHOICES)
    );
    assert_eq!(offered(sound, "onPicked: (v) => Preferences.mediaTime = v"), sorted(&MEDIA_TIMES));
    assert_eq!(offered(general, "value: Preferences.nectarIslandPosition"), sorted(&ISLAND_POSITIONS));
    assert_eq!(offered(general, "value: Preferences.nectarIslandLook"), sorted(&ISLAND_LOOKS));
}
