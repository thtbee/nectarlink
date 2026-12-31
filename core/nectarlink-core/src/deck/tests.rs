// SPDX-License-Identifier: MPL-2.0

use super::*;

fn step(action: DeckAction, delay_ms: u32) -> MacroStep {
    MacroStep { action, delay_ms }
}

/// One fetch for each PC takes on the layouts that come while it runs.
#[test]
fn pictures_are_fetched_once_each_by_one_fetch_at_a_time() {
    let layout = |images: &[&str]| {
        let tile = |image: &&str| DeckTile {
            id: format!("tile-{image}"),
            label: "Tile".into(),
            icon: "star".into(),
            color: "amber".into(),
            kind: deck_kinds::SCREEN_OFF.into(),
            needs_commands: false,
            image: Some((*image).to_owned()),
        };
        let tiles = images.iter().map(tile).collect();
        DeckLayout { pages: vec![DeckPage { id: "page".into(), name: "Page".into(), tiles }] }
    };
    let (deck, pc) = (Current::default(), DeviceId([7; 32]));
    let mut tried = HashSet::new();
    let next = |tried: &mut HashSet<String>| deck.next_to_fetch(pc, 1, tried);

    deck.set_peer_layout(pc, layout(&["a", "b"]));
    assert!(deck.start_fetching(pc, 1));
    assert_eq!(next(&mut tried).as_deref(), Some("a"));
    // A layout that comes meanwhile starts nothing: this fetch goes on with it.
    deck.set_peer_layout(pc, layout(&["a", "c"]));
    assert!(!deck.start_fetching(pc, 1));
    assert_eq!(next(&mut tried).as_deref(), Some("c"), "`a` was asked for, `b` isn't wanted any more");
    assert_eq!(tried.len(), 2);
    assert_eq!(next(&mut tried), None);
    // Over now, so the next layout starts another.
    assert!(deck.start_fetching(pc, 1));
    // A new session doesn't wait for the old one's, which then ends without ending the new.
    assert!(deck.start_fetching(pc, 2));
    deck.end_fetching(&pc, 1);
    assert!(!deck.start_fetching(pc, 2));
}

#[test]
fn plain_tiles_keep_their_kinds_alone_and_inside_other_tiles() {
    for (action, kind) in [
        (DeckAction::ScreenOff, deck_kinds::SCREEN_OFF),
        (DeckAction::ZoomIn, deck_kinds::ZOOM_IN),
        (DeckAction::ZoomOut, deck_kinds::ZOOM_OUT),
        (DeckAction::MagnifierOff, deck_kinds::MAGNIFIER_OFF),
    ] {
        assert_eq!(action.kind(), kind);
        assert!(action.is_valid() && action.fits_in_macro() && !action.requires_commands_toggle());
        // Stored as its kind, and read back.
        let json = serde_json::to_string(&action).unwrap();
        assert_eq!(json, format!("{{\"kind\":\"{kind}\"}}"));
        assert_eq!(serde_json::from_str::<DeckAction>(&json).unwrap(), action);
    }
    // A step in a macro: zoom in twice, then off.
    let zoom = DeckAction::Macro {
        steps: vec![
            step(DeckAction::ZoomIn, 300),
            step(DeckAction::ZoomIn, 300),
            step(DeckAction::MagnifierOff, 0),
        ],
    };
    assert!(zoom.is_valid());
    // Nested ones go through the settings file and to the phone too.
    let off = DeckAction::ScreenOff;
    let mut config = DeckConfig::default_deck();
    for action in [
        DeckAction::Macro { steps: vec![step(DeckAction::LockPc, 500), step(off.clone(), 0)] },
        DeckAction::Toggle { on: Box::new(off), off: Box::new(DeckAction::MediaPlayPause) },
    ] {
        assert!(action.is_valid() && !action.requires_commands_toggle());
        config.pages[0].tiles[0].action = action.clone();
        let restored: DeckConfig = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert_eq!(restored.pages[0].tiles[0].action, action);
        let wire = restored.to_wire_layout().sanitized().unwrap();
        assert_eq!(wire.pages[0].tiles[0].kind, action.kind());
    }
}

#[test]
fn an_app_group_tile_is_one_every_phone_knows() {
    let group = DeckAction::AppGroup { group: "0b1c-updates".into() };
    assert_eq!(group.kind(), deck_kinds::APP_GROUP);
    let json = serde_json::to_string(&group).unwrap();
    assert_eq!(json, r#"{"kind":"app_group","group":"0b1c-updates"}"#);
    assert_eq!(serde_json::from_str::<DeckAction>(&json).unwrap(), group);
    assert!(group.is_valid() && group.fits_in_macro() && !group.requires_commands_toggle());
    assert!(!DeckAction::AppGroup { group: "../up".into() }.is_valid());

    let mut config = DeckConfig::default_deck();
    config.pages[0].tiles[0].action = group.clone();
    config.pages[0].tiles[0].label = "Updates".into();
    let kept = config.sanitized().unwrap();
    assert_eq!(kept.pages[0].tiles[0].action, group, "the PC keeps what it is");
    let wire = kept.to_wire_layout();
    assert!(wire.is_valid());
    assert_eq!(wire.pages[0].tiles[0].kind, deck_kinds::LAUNCH_APP);
    assert_eq!(wire.pages[0].tiles[0].label, "Updates");
}

#[test]
fn a_touchpad_tile_goes_to_the_phone_and_stands_alone() {
    let pad = DeckAction::Touchpad;
    assert_eq!(pad.kind(), deck_kinds::TOUCHPAD);
    assert!(pad.is_valid() && !pad.requires_commands_toggle());
    let json = serde_json::to_string(&pad).unwrap();
    assert_eq!(json, r#"{"kind":"touchpad"}"#);
    assert_eq!(serde_json::from_str::<DeckAction>(&json).unwrap(), pad);

    let mut config = DeckConfig::default_deck();
    let tile = &mut config.pages[0].tiles[0];
    tile.icon = deck_kinds::default_icon(pad.kind()).into();
    tile.label = deck_kinds::default_label(pad.kind()).into();
    tile.action = pad.clone();
    let wire = config.to_wire_layout();
    assert!(wire.is_valid());
    let sent = &wire.sanitized().unwrap().pages[0].tiles[0];
    assert_eq!((sent.kind.as_str(), sent.icon.as_str()), (deck_kinds::TOUCHPAD, deck_icons::TOUCHPAD));

    // It opens something on the phone, so it's no step or side of another tile.
    assert!(!pad.fits_in_macro());
    assert!(!DeckAction::Macro { steps: vec![step(pad.clone(), 0)] }.is_valid());
    assert!(!DeckAction::Toggle { on: Box::new(pad), off: Box::new(DeckAction::MicMute) }.is_valid());
}

#[test]
fn a_macro_is_some_ordinary_actions_with_short_pauses() {
    let ok =
        DeckAction::Macro { steps: vec![step(DeckAction::MediaPlayPause, 500), step(DeckAction::LockPc, 0)] };
    assert!(ok.is_valid());
    assert_eq!(ok.kind(), deck_kinds::MACRO);
    assert!(!ok.requires_commands_toggle());
    assert_eq!(ok.summary(), "Play or pause media, then Lock this PC");

    assert!(!DeckAction::Macro { steps: Vec::new() }.is_valid());
    let too_many = vec![step(DeckAction::VolumeUp, 0); MAX_MACRO_STEPS + 1];
    assert!(!DeckAction::Macro { steps: too_many }.is_valid());
    let long_pause = vec![step(DeckAction::VolumeUp, MAX_MACRO_DELAY_MS + 1)];
    assert!(!DeckAction::Macro { steps: long_pause }.is_valid());
    let long_in_all = vec![step(DeckAction::VolumeUp, MAX_MACRO_DELAY_MS); 4];
    assert!(!DeckAction::Macro { steps: long_in_all }.is_valid());
    // Nothing nested, and no unconfirmed restart or shut down.
    for inner in [ok.clone(), DeckAction::RestartPc, DeckAction::ShutDownPc] {
        assert!(!DeckAction::Macro { steps: vec![step(inner, 0)] }.is_valid());
    }
    let bad_step = DeckAction::OpenUrl { url: "javascript:alert(1)".into() };
    assert!(!DeckAction::Macro { steps: vec![step(bad_step, 0)] }.is_valid());
}

#[test]
fn a_macro_with_a_command_needs_the_commands_toggle_on_the_wire() {
    let action = DeckAction::Macro {
        steps: vec![
            step(DeckAction::RunCommand { command: "echo hi".into() }, 100),
            step(DeckAction::VolumeMute, 0),
        ],
    };
    assert!(action.requires_commands_toggle());
    let tile = DeckTileConfig {
        image: None,
        id: "m1".into(),
        label: "Wind down".into(),
        icon: deck_icons::BOLT.into(),
        color: deck_colors::VIOLET.into(),
        action,
    };
    assert!(tile.is_valid());
    let wire = tile.to_wire();
    assert_eq!(wire.kind, deck_kinds::MACRO);
    assert!(wire.needs_commands);
    // The command itself never goes to the phone.
    let json = serde_json::to_string(&wire).unwrap();
    assert!(!json.contains("echo"));
    // A run_command tile says so by its kind, and the flag stays off the wire.
    let plain =
        DeckTileConfig { action: DeckAction::RunCommand { command: "echo hi".into() }, ..tile }.to_wire();
    assert!(!plain.needs_commands);
    assert!(!serde_json::to_string(&plain).unwrap().contains("needs_commands"));
}

#[test]
fn power_tiles_and_macros_keep_their_steps_on_the_pc() {
    let config = DeckConfig {
        pages: vec![DeckPageConfig {
            id: "p".into(),
            name: "Main".into(),
            tiles: vec![
                DeckTileConfig {
                    image: None,
                    id: "off".into(),
                    label: "Shut down".into(),
                    icon: deck_icons::POWER.into(),
                    color: deck_colors::RED.into(),
                    action: DeckAction::ShutDownPc,
                },
                DeckTileConfig {
                    image: None,
                    id: "m".into(),
                    label: "Pause and lock".into(),
                    icon: deck_icons::BOLT.into(),
                    color: deck_colors::VIOLET.into(),
                    action: DeckAction::Macro {
                        steps: vec![step(DeckAction::MediaPlayPause, 1000), step(DeckAction::LockPc, 0)],
                    },
                },
            ],
        }],
        toggles_on: BTreeSet::new(),
    };
    let saved = serde_json::to_string(&config).unwrap();
    let back: DeckConfig = serde_json::from_str(&saved).unwrap();
    assert_eq!(back, config);
    assert!(back.sanitized().is_some_and(|c| c.pages[0].tiles.len() == 2));
    let layout = config.to_wire_layout();
    assert!(layout.is_valid());
    assert!(deck_kinds::needs_confirmation(&layout.pages[0].tiles[0].kind));
    assert!(!deck_kinds::needs_confirmation(&layout.pages[0].tiles[1].kind));
}

fn toggle_tile(id: &str, on: DeckAction, off: DeckAction) -> DeckTileConfig {
    DeckTileConfig {
        image: None,
        id: id.into(),
        label: "Monitors".into(),
        icon: deck_icons::TOGGLE.into(),
        color: deck_colors::GREEN.into(),
        action: DeckAction::Toggle { on: Box::new(on), off: Box::new(off) },
    }
}

fn deck_with(tiles: Vec<DeckTileConfig>) -> DeckConfig {
    DeckConfig {
        pages: vec![DeckPageConfig { id: "p".into(), name: "Main".into(), tiles }],
        toggles_on: BTreeSet::new(),
    }
}

#[test]
fn a_toggle_runs_on_then_off_in_turn_and_keeps_where_it_is() {
    let on = DeckAction::RunCommand { command: "niri msg action power-on-monitors".into() };
    let off = DeckAction::RunCommand { command: "niri msg action power-off-monitors".into() };
    let mut deck = deck_with(vec![toggle_tile("mon", on.clone(), off.clone())]);
    assert!(deck.is_valid());

    let (run, after) = deck.toggle_press("mon").unwrap();
    assert_eq!((run, after), (on.clone(), true));
    deck.set_toggle("mon", after);
    assert_eq!(deck.toggles_on_list(), vec!["mon".to_owned()]);
    let (run, after) = deck.toggle_press("mon").unwrap();
    assert_eq!((run, after), (off, false));
    deck.set_toggle("mon", after);
    assert!(deck.toggles_on_list().is_empty());

    // Kept in deck.json, and only for toggles that are still there.
    deck.set_toggle("mon", true);
    deck.set_toggle("gone", true);
    let back: DeckConfig = serde_json::from_str(&serde_json::to_string(&deck).unwrap()).unwrap();
    assert_eq!(back.sanitized().unwrap().toggles_on_list(), vec!["mon".to_owned()]);
    // Any other tile isn't a toggle.
    assert!(DeckConfig::default_deck().toggle_press("play_pause").is_none());
}

#[test]
fn a_toggle_sides_are_plain_actions_and_commands_need_the_toggle() {
    let command = DeckAction::RunCommand { command: "echo on".into() };
    let toggle = |on, off| DeckAction::Toggle { on: Box::new(on), off: Box::new(off) };
    assert!(toggle(DeckAction::MicMute, DeckAction::MicMute).is_valid());
    assert!(!toggle(DeckAction::ShutDownPc, DeckAction::MicMute).is_valid());
    assert!(!toggle(DeckAction::MicMute, toggle(DeckAction::MicMute, DeckAction::MicMute)).is_valid());
    let with_command = toggle(command, DeckAction::MicMute);
    assert!(with_command.requires_commands_toggle());
    assert!(!with_command.fits_in_macro());
    let wire =
        toggle_tile("t", DeckAction::MicMute, DeckAction::RunCommand { command: "x".into() }).to_wire();
    assert_eq!(wire.kind, deck_kinds::TOGGLE);
    assert!(wire.needs_commands && wire.is_valid());
}

#[test]
fn a_phone_reads_which_toggles_are_on() {
    let state = DeckState { toggles_on: vec!["mon".into()], ..DeckState::default() };
    let back: DeckState = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
    assert!(back.is_valid() && back.is_on("mon") && !back.is_on("other"));
    // None on: left out, so older phones see what they always did.
    assert!(!serde_json::to_string(&DeckState::default()).unwrap().contains("toggles_on"));
}

#[test]
fn an_older_phone_drops_tiles_it_does_not_know_and_keeps_the_rest() {
    // What a phone from before these kinds makes of a layout with them:
    // the tile goes, the page stays.
    let json = r#"{"pages":[{"id":"p","name":"Main","tiles":[
            {"id":"a","label":"Mute","icon":"volume_off","color":"teal","kind":"volume_mute"},
            {"id":"b","label":"Later","icon":"bolt","color":"violet","kind":"some_future_kind","needs_commands":true}
        ]}]}"#;
    let layout: DeckLayout = serde_json::from_str(json).unwrap();
    let clean = layout.sanitized().unwrap();
    assert_eq!(clean.pages[0].tiles.len(), 1);
    assert_eq!(clean.pages[0].tiles[0].id, "a");
}

#[test]
fn default_deck_matches_wire_layout_and_is_valid() {
    let cfg = DeckConfig::default_deck();
    assert!(cfg.is_valid());
    let wire = cfg.to_wire_layout();
    assert_eq!(wire, DeckLayout::default_layout());
    assert!(wire.is_valid());
}

#[test]
fn action_validation_enforces_http_exe_lnk_and_shortcuts() {
    assert!(DeckAction::OpenUrl { url: "https://example.com/path?q=1".into() }.is_valid());
    assert!(DeckAction::OpenUrl { url: "http://localhost:8080".into() }.is_valid());
    assert!(!DeckAction::OpenUrl { url: "javascript:alert(1)".into() }.is_valid());
    assert!(!DeckAction::OpenUrl { url: "file:///C:/Windows/System32/cmd.exe".into() }.is_valid());
    assert!(!DeckAction::OpenUrl { url: "ftp://example.com".into() }.is_valid());

    assert!(DeckAction::LaunchApp { path: r"C:\Windows\System32\calc.exe".into() }.is_valid());
    assert!(DeckAction::LaunchApp { path: r"C:\Users\me\Desktop\OBS Studio.LNK".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: r"C:\scripts\evil.bat".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: r"C:\scripts\evil.ps1".into() }.is_valid());

    assert!(DeckAction::LaunchApp { path: "/usr/bin/firefox".into() }.is_valid());
    assert!(DeckAction::LaunchApp { path: "org.mozilla.firefox.desktop".into() }.is_valid());
    assert!(DeckAction::LaunchApp { path: "/opt/app/MyApp.AppImage".into() }.is_valid());
    assert!(DeckAction::LaunchApp { path: "/home/alice/.local/bin/obsidian".into() }.is_valid());
    assert!(DeckAction::LaunchApp { path: "~/.local/bin/firefox".into() }.is_valid());
    assert!(DeckAction::LaunchApp { path: "/run/current-system/sw/bin/alacritty".into() }.is_valid());
    assert!(DeckAction::LaunchApp { path: "/usr/games/steam".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "/usr/local/bin/start.sh".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "/usr/bin/sh".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "/usr/bin/bash".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "/home/alice/.local/bin/zsh".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "~/.local/bin/zsh".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "/home/alice/.local/bin/deploy.sh".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "~/.local/bin/deploy.sh".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "/etc/passwd".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "/tmp/payload".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "/var/tmp/sub/payload".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "/dev/shm/payload".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "./payload".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "/payload".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "~/payload".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "~/".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: ".exe".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: ".desktop".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "../bin/sh".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "/usr/../etc/passwd".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "~/.local/../bin/firefox".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "relative/bin/firefox".into() }.is_valid());
    assert!(!DeckAction::LaunchApp { path: "/".into() }.is_valid());

    assert!(DeckAction::Shortcut { key: "m".into(), mods: vec![KeyMod::Ctrl, KeyMod::Shift] }.is_valid());
    assert!(DeckAction::Shortcut { key: remote_keys::F5.into(), mods: vec![] }.is_valid());
    assert!(!DeckAction::Shortcut { key: "m".into(), mods: vec![KeyMod::Ctrl, KeyMod::Ctrl] }.is_valid());
    assert!(!DeckAction::Shortcut { key: "unknown".into(), mods: vec![] }.is_valid());

    assert!(DeckAction::TypeText { text: "Hello\nworld".into() }.is_valid());
    assert!(!DeckAction::TypeText { text: String::new() }.is_valid());
    assert!(!DeckAction::TypeText { text: "bad\u{0}char".into() }.is_valid());

    assert!(DeckAction::RunCommand { command: "cargo test --workspace".into() }.is_valid());
    assert!(!DeckAction::RunCommand { command: "   ".into() }.is_valid());
    assert!(!DeckAction::RunCommand { command: "line1\nline2".into() }.is_valid());
}

#[test]
fn wire_layout_and_debug_never_expose_paths_urls_or_commands() {
    let mut cfg = DeckConfig::default_deck();
    cfg.pages[0].tiles.push(DeckTileConfig {
        image: None,
        id: "secret_cmd".into(),
        label: "Deploy".into(),
        icon: deck_icons::TERMINAL.into(),
        color: deck_colors::CORAL.into(),
        action: DeckAction::RunCommand { command: "echo super-secret-token".into() },
    });
    cfg.pages[0].tiles.push(DeckTileConfig {
        image: None,
        id: "secret_app".into(),
        label: "Calculator".into(),
        icon: deck_icons::APP.into(),
        color: deck_colors::TEAL.into(),
        action: DeckAction::LaunchApp { path: r"C:\Private\secret_app.exe".into() },
    });
    cfg.pages[0].tiles.push(DeckTileConfig {
        image: None,
        id: "secret_url".into(),
        label: "Dashboard".into(),
        icon: deck_icons::GLOBE.into(),
        color: deck_colors::BLUE.into(),
        action: DeckAction::OpenUrl { url: "https://internal.example.com/secret".into() },
    });

    let dbg = format!("{cfg:?}");
    assert!(!dbg.contains("super-secret-token") && !dbg.contains("secret_app.exe"), "{dbg}");

    let wire = cfg.to_wire_layout();
    let cbor = Envelope::new(types::DECK_LAYOUT, &wire).unwrap().to_cbor();
    let cbor_text = String::from_utf8_lossy(&cbor);
    assert!(!cbor_text.contains("super-secret-token"));
    assert!(!cbor_text.contains("secret_app.exe"));
    assert!(!cbor_text.contains("internal.example.com"));
    assert_eq!(wire.tile("secret_cmd").unwrap().kind, deck_kinds::RUN_COMMAND);
    assert_eq!(wire.tile("secret_app").unwrap().kind, deck_kinds::LAUNCH_APP);
    assert_eq!(wire.tile("secret_url").unwrap().kind, deck_kinds::OPEN_URL);
}

#[test]
fn all_newer_pages_leave_a_valid_inactive_layout() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("deck.json");
    std::fs::write(&path, r#"{"pages":[{"futurePage":true}]}"#).unwrap();
    let deck = DeckConfig::load(&path);
    assert!(deck.is_valid());
    assert!(deck.pages[0].tiles.is_empty());
    deck.save(&path).unwrap();
    assert!(std::fs::read_to_string(path).unwrap().contains("futurePage"));
}

#[test]
fn newer_pages_and_actions_survive_an_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("deck.json");
    let mut raw = serde_json::to_value(DeckConfig::default_deck()).unwrap();
    raw["pages"][0]["tiles"][0]["action"] = serde_json::json!({"kind":"future","arg":42});
    raw["pages"][0]["tiles"][1]["action"] = serde_json::json!({
        "kind":"macro", "steps":[{"action":{"kind":"future"}}]
    });
    raw["pages"][0]["tiles"][3]["action"] = serde_json::json!({
        "kind":"toggle", "on":{"kind":"lock_pc"}, "off":{"kind":"future"}
    });
    raw["pages"].as_array_mut().unwrap().push(serde_json::json!({"futurePage":true}));
    std::fs::write(&path, raw.to_string()).unwrap();
    let mut config = DeckConfig::load(&path);
    assert!(config.tile("play_pause").is_none());
    for i in [1, 3] {
        assert!(config.tile(raw["pages"][0]["tiles"][i]["id"].as_str().unwrap()).is_none());
    }
    assert!(config.tile("next_track").is_some());
    config.pages[0].name = "Changed".into();
    config.save(&path).unwrap();
    raw["pages"][0]["name"] = "Changed".into();
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&std::fs::read(path).unwrap()).unwrap(), raw);
}

#[test]
fn deleting_a_page_also_drops_its_newer_tiles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("deck.json");
    let mut raw = serde_json::to_value(DeckConfig::default_deck()).unwrap();
    raw["pages"][0]["tiles"][0]["action"] = serde_json::json!({"kind":"future"});
    raw["pages"].as_array_mut().unwrap().push(serde_json::json!({"id":"keep","name":"Keep","tiles":[]}));
    std::fs::write(&path, raw.to_string()).unwrap();
    let mut config = DeckConfig::load(&path);
    config.pages.remove(0);
    config.save(&path).unwrap();
    assert_eq!(serde_json::from_slice::<DeckConfig>(&std::fs::read(path).unwrap()).unwrap(), config);
}

#[test]
fn invalid_page_names_keep_a_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("deck.json");
    let raw = r#"{"pages":[{"id":"work","name":" ","tiles":[]}]}"#;
    std::fs::write(&path, raw).unwrap();
    assert_eq!(DeckConfig::load(&path), DeckConfig::default_deck());
    assert_eq!(std::fs::read_to_string(path.with_extension("json.bad")).unwrap(), raw);
}

#[test]
fn deck_config_persists_to_disk_and_falls_back_on_corrupt_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("deck.json");

    // Missing file returns the default deck.
    assert_eq!(DeckConfig::load(&path), DeckConfig::default_deck());

    let mut custom = DeckConfig::default_deck();
    custom.pages.push(DeckPageConfig {
        id: "custom".into(),
        name: "Work".into(),
        tiles: vec![DeckTileConfig {
            image: None,
            id: "site".into(),
            label: "Docs".into(),
            icon: deck_icons::GLOBE.into(),
            color: deck_colors::BLUE.into(),
            action: DeckAction::OpenUrl { url: "https://example.com".into() },
        }],
    });
    custom.save(&path).unwrap();
    assert_eq!(DeckConfig::load(&path), custom);

    // Corrupt JSON falls back to default_deck(), keeping the file aside.
    std::fs::write(&path, b"{not valid json").unwrap();
    assert_eq!(DeckConfig::load(&path), DeckConfig::default_deck());
    assert_eq!(std::fs::read(path.with_extension("json.bad")).unwrap(), b"{not valid json");
    assert!(!dir.path().join("deck.json.tmp").exists());
}

#[test]
fn a_deck_that_cant_be_read_isnt_taken_for_a_missing_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("deck.json");
    assert!(DeckConfig::load_if_readable(&path).is_ok(), "none yet");
    // Reading a folder fails, as reading a file someone holds does.
    std::fs::create_dir(&path).unwrap();
    assert!(DeckConfig::load_if_readable(&path).is_err());
}
