// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::settings::transfer::{
    EXCLUDED_KEYS, EXPORTED_KEYS, FORMAT, ImportError, Skip, export, import, is_excluded, is_exported,
};

fn file(settings: serde_json::Value) -> String {
    serde_json::json!({ "format": FORMAT, "app": "NectarLink", "version": "0.1.8", "settings": settings })
        .to_string()
}

/// Settings with a value for every field that is left out of the file when
/// empty, all of them looking like this PC's own.
fn with_everything() -> Settings {
    Settings {
        media_player_custom_order: vec!["spotify".into()],
        keep_screen_off: vec!["abc".into()],
        device_nicknames: std::collections::HashMap::from([("abc".into(), "Work phone".into())]),
        pinned_apps: std::collections::HashMap::from([("abc".into(), vec!["com.example.notes".into()])]),
        hidden_apps: std::collections::HashMap::from([("abc".into(), vec!["com.example.games".into()])]),
        apps_hide_off: vec!["abc".into()],
        incognito_until: Some(1_800_000_000),
        rail_devices: vec!["abc".into()],
        shelf_device: Some("abc".into()),
        shelf_geometry: Some([20, 100, 440, 600]),
        start_with_windows: Some(false),
        recordings_folder: Some(PathBuf::from("C:/Users/me/Recordings")),
        received_folder: Some(PathBuf::from("C:/Users/me/Received")),
        ring_sound: Some(PathBuf::from("C:/Users/me/bell.ogg")),
        webcam_phone: Some("abc".into()),
        webcam_file: Some("C:/Users/me/clip.mp4".into()),
        phone_mic_output: Some("{0.0.0.00000000}.{cable}".into()),
        call_mic: Some("{0.0.1.00000000}.{headset}".into()),
        clipboard_excluded_apps: vec!["KeePassXC.exe".into()],
        phone_beside: "abc".into(),
        phone_beside_side: "left".into(),
        pc_audio_phones: vec!["abc".into()],
        obs_password: Some("c2VjcmV0".into()),
        own_name: "Desk".into(),
        local_api_enabled: true,
        agent_access_enabled: true,
        window_screen: Some("DP-1".into()),
        window_x: Some(180),
        window_y: Some(120),
        automation_rules: vec![crate::automations::AutomationRule {
            id: "rule".into(),
            name: "Run it".into(),
            enabled: true,
            trigger: "call_ringing".into(),
            action_kind: crate::automations::ACTION_RUN_COMMAND.into(),
            action_arg: "calc.exe".into(),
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

#[test]
fn excluded_keys_are_never_exported() {
    let text = export(&with_everything(), "0.1.8");
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["format"], FORMAT);
    assert_eq!(value["app"], "NectarLink");
    assert_eq!(value["version"], "0.1.8");
    let settings = value["settings"].as_object().unwrap();
    for (key, _) in EXCLUDED_KEYS {
        assert!(!settings.contains_key(*key), "{key} is exported");
    }
    let mut keys: Vec<&str> = settings.keys().map(String::as_str).collect();
    keys.sort_unstable();
    let mut exported = EXPORTED_KEYS.to_vec();
    exported.sort_unstable();
    assert_eq!(keys, exported, "every exported key, even when empty");
    for secret in ["c2VjcmV0", "abc", "Desk", "DP-1", "C:/Users/me", "calc.exe", "cable", "headset"] {
        assert!(!text.contains(secret), "{secret} is in the file:\n{text}");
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
    assert_eq!(got.received_folder, None);
    assert_eq!(got.window_x, None);
    // Importing the same file again changes nothing.
    assert_eq!(import(&text, &got).unwrap().changed, 0);
}

// An empty list or an unset setting in the file empties or unsets it here.
#[test]
fn null_in_a_file_empties_a_list_or_unsets_a_setting() {
    let mut mine = with_everything();
    mine.clipboard_excluded_apps = Vec::new();
    mine.start_with_windows = None;
    let text = export(&mine, "0.1.8");
    assert!(text.contains("\"clipboardExcludedApps\": null"), "{text}");
    let imported = import(&text, &with_everything()).unwrap();
    assert!(imported.settings.clipboard_excluded_apps.is_empty());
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
    assert_eq!(import("{\"settings\": {}}", &current).unwrap_err(), ImportError::NotSettings);
    assert_eq!(
        import("{\"format\": \"1\", \"settings\": {}}", &current).unwrap_err(),
        ImportError::NotSettings
    );
    assert_eq!(import("{\"format\": 0, \"settings\": {}}", &current).unwrap_err(), ImportError::NotSettings);
    assert_eq!(import("{\"format\": 1, \"settings\": []}", &current).unwrap_err(), ImportError::NotSettings);
    // The app's own settings file isn't one either.
    let own = serde_json::to_string(&with_everything()).unwrap();
    assert_eq!(import(&own, &current).unwrap_err(), ImportError::NotSettings);
    assert_eq!(
        import(&format!("{{\"format\": {}, \"settings\": {{\"theme\": \"bloom\"}}}}", FORMAT + 1), &current)
            .unwrap_err(),
        ImportError::Newer
    );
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
            ("aSettingFromTheFuture".to_owned(), Skip::Unknown),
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
    let expected = Settings { ui_scale: 125, nectar_island: true, ..current.clone() };
    assert_eq!(got, expected);
    assert_eq!(got.obs_password, current.obs_password);
    assert_eq!(got.pinned_apps, current.pinned_apps);
    assert!(got.local_api_enabled, "this PC's own, not the file's");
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

#[test]
fn the_lists_say_which_keys_are_which() {
    assert!(is_exported("theme") && !is_excluded("theme"));
    assert!(is_excluded("obsPassword") && !is_exported("obsPassword"));
    assert!(!is_exported("nonsense") && !is_excluded("nonsense"));
}
