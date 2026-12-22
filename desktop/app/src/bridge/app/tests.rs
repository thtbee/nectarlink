// SPDX-License-Identifier: GPL-3.0-or-later
//! `AppController`'s tests, and the pins of what it shows QML.

use super::*;
use crate::bridge::pins::{bridge_members, camel, initialize_sets, owned, sorted, sources};

#[test]
fn peer_permissions_read_as_json() {
    use nectarlink_core::{PeerPermissions, PowerLevel, features::Permission};
    let p = PeerPermissions {
        power: PowerLevel::Assist,
        permissions: vec![(Permission::Contacts, false), (Permission::Phone, true)],
        allows: Some(["mic".to_owned()].into()),
        can_ask: true,
    };
    assert_eq!(
        peer_permissions_json(&p),
        serde_json::json!({
            "power": "assist",
            "permissions": [{ "id": "contacts", "allowed": false }, { "id": "phone", "allowed": true }],
            "allows": ["mic"],
            "canAsk": true,
        })
    );
    let old = PeerPermissions { power: PowerLevel::Basic, permissions: vec![], allows: None, can_ask: false };
    assert_eq!(peer_permissions_json(&old)["allows"], serde_json::Value::Null);
}

#[test]
fn a_picked_device_stays_selected_when_another_connects_first() {
    let (a, b) = (DeviceId([1; 32]), DeviceId([2; 32]));
    let rows = |a_on, b_on| [(a, a_on), (b, b_on)];
    let on_b = Some((b, 1));
    // The PC slept: both gone, then A is back a second before B.
    assert_eq!(next_selection(&rows(false, false), 1, on_b, true, false), 1);
    assert_eq!(next_selection(&rows(true, false), 1, on_b, true, true), 1);
    assert_eq!(next_selection(&rows(true, true), 1, on_b, true, true), 1);
    // Picked a moment ago, not noted as the selected one yet.
    assert_eq!(next_selection(&rows(true, false), 1, Some((a, 0)), true, true), 1);
    // Nobody picked it: the one that's there is shown.
    assert_eq!(next_selection(&rows(true, false), 1, on_b, false, true), 0);
    assert_eq!(next_selection(&rows(true, false), 1, on_b, false, false), 1, "nothing came online");
    // The list reordered: the selection follows its device.
    assert_eq!(next_selection(&[(b, false), (a, true)], 1, on_b, true, true), 0);
    // Unpaired: a device that's there.
    assert_eq!(next_selection(&[(a, true)], 1, on_b, true, false), 0);
    assert_eq!(next_selection(&[], 1, on_b, true, false), 1);
    assert_eq!(next_selection(&rows(true, true), -1, None, false, true), 0, "the first start");
}

#[test]
fn tray_summary_includes_battery_and_signal_strength() {
    let b = nectarlink_core::Battery {
        level: 85,
        charging: true,
        plugged: Some("usb".into()),
        full_in: Some(25),
        cell_bars: Some(4),
        cell_type: Some("5G".into()),
        wifi_bars: Some(3),
        unplug_at: None,
        plug_in_at: None,
    };
    assert_eq!(format_tray_device_summary("Pixel 9", &b), "Pixel 9 · 85%, charging · Wi-Fi 3/4 · 5G 4/4");

    let basic = nectarlink_core::Battery {
        level: 40,
        charging: false,
        plugged: None,
        full_in: None,
        cell_bars: Some(2),
        cell_type: None,
        wifi_bars: None,
        unplug_at: None,
        plug_in_at: None,
    };
    assert_eq!(format_tray_device_summary("Galaxy", &basic), "Galaxy · 40% · Cell 2/4");
}

// ---- What AppController shows QML (refactor characterisation) ----
//
// Splitting AppController and moving its lists to list models must keep
// every property, invokable and signal QML reads, with its type, start
// value and JSON shape, and every role of the list models. These lists are
// what AppController itself keeps: a member that moves to another
// singleton moves to that singleton's pins, and
// pins::the_split_keeps_every_member_qml_uses checks none is lost.

/// Where AppController is declared and implemented.
const APP_CONTROLLER_SOURCES: &[&str] = &["src/bridge/app.rs", "src/bridge/app"];

/// Every property QML reads on AppController, with its type.
const APP_CONTROLLER_PROPERTIES: &[&str] = &[
    "status: QString",
    "error: QString",
    "deviceName: QString",
    "deviceId: QString",
    "hasDevices: bool",
    "capsRevision: i32",
    "notificationsPaused: bool",
    "togglesRevision: i32",
    "phoneTogglesRevision: i32",
    "version: QString",
    "onNiri: bool",
    "onHyprland: bool",
    "layerShellSupported: bool",
    "currentPage: QString",
    "currentDevice: i32",
    "pendingDial: QString",
    "commandPaletteOpen: bool",
    "commandPaletteOpenMs: f64",
    "guideDocOpen: bool",
    "guideDocTitle: QString",
    "guideDocBody: QString",
    "highlightTarget: QString",
];

#[test]
fn app_controller_keeps_every_property_qml_reads() {
    let members = bridge_members(&sources(APP_CONTROLLER_SOURCES));
    // 93 before clipboardHistory and commandPaletteResults became the
    // ClipboardHistory and PaletteResults models, 91 before the split
    // (pins::BEFORE_SPLIT_PROPERTIES). Moved out since: Updater's 8,
    // Appearance's 7, Diagnostics' 11, Prompts' 12, HomeDiscovery's 13,
    // ClipboardOverlays' 19 (18 since shelfItems became the ShelfItems
    // model). onHyprland came after the split.
    assert_eq!(APP_CONTROLLER_PROPERTIES.len(), 22);
    assert_eq!(sorted(members.properties), sorted(owned(APP_CONTROLLER_PROPERTIES)));
}

#[test]
fn app_controller_keeps_every_invokable_and_signal_qml_calls() {
    let members = bridge_members(&sources(APP_CONTROLLER_SOURCES));
    let invokables = [
        "quitApp()",
        "quitNow()",
        "liveWork() -> QString",
        "hasTray() -> bool",
        "isQuitting() -> bool",
        "setIslandHidden(bool)",
        "showIslandTransferMenu(i32, i32) -> QString",
        "workArea() -> QMap_QString_QVariant",
        "lookUnderIsland(i32, i32, i32, i32)",
        "placeIslandOnHyprland(&QString, i32, i32, &QString, &QString)",
        "pointerInside(i32, i32, i32, i32) -> bool",
        "islandAware() -> bool",
        "setIslandTakesAlerts(bool)",
        "setMenuBarLive(&QString, &QString, i32, i32, bool, &QString)",
        "menuBarPanelPosition(i32, i32) -> QMap_QString_QVariant",
        "menuBarItemShown() -> bool",
        "setMenuBarPanelShown(bool)",
        "syncNow()",
        "toggleNotificationsPaused()",
        "canAskProximityOnPhone(&QString) -> bool",
        "askProximityOnPhone(&QString)",
        "setProximityCalibrating(&QString)",
        "unpair(&QString)",
        "setReconnect(&QString, bool)",
        "featureState(&QString, &QString) -> QMap_QString_QVariant",
        "textMatches(&QString, &QString, &QString) -> bool",
        "deviceToggles(&QString) -> QList_QVariant",
        "peerPermissions(&QString) -> QString",
        "peerTakesPointer(&QString) -> bool",
        "accessibilityGranted() -> bool",
        "openAccessibilitySettings()",
        "clipboardBlocked() -> bool",
        "openClipboardSettings()",
        "sectionStatuses(&QString, &QString) -> QMap_QString_QVariant",
        "missingPermissions(&QString) -> i32",
        "askPeer(&QString, &QString)",
        "wifiNetworks() -> QString",
        "hotspotNetwork(&QString) -> QString",
        "setHotspotNetwork(&QString, &QString)",
        "setDeviceToggle(&QString, &QString, bool)",
        "unlockSetUp(&QString) -> bool",
        "unlockNeedsProgramFiles() -> bool",
        "unlockUnavailable(&QString) -> QString",
        "setUpUnlock(&QString, &QString)",
        "phoneToggles(&QString) -> QString",
        "setPhoneToggle(&QString, &QString, &QString)",
        "runClipSuggestion()",
        "openLinkOn(&QString, &QString)",
        "copiedLink() -> QString",
        "isHandoffText(&QString) -> bool",
        "openCommandPalette()",
        "closeCommandPalette()",
        "runCommandPalette(&QString)",
        "noteCommandPaletteShown()",
        "filePickerShown(&QString, &QString)",
        "openPhoneStorage(&QString)",
        "trimWorkingSet()",
        "copyText(&QString)",
        "setDockVisible(bool)",
        "openGuideDoc(&QString)",
        "closeGuideDoc()",
        "triggerHighlight(&QString)",
        "clearHighlight()",
    ];
    let signals = [
        "toast(QString)",
        "unlockResult(QString, QString)",
        "phoneToggleFailed(QString, QString)",
        "deviceToggleFailed(QString, QString, QString)",
        "toastWithAction(QString, QString)",
        "islandCoverFound(i32)",
        "activateRequested()",
        "toggleMainRequested()",
        "quitRequested()",
        "quitAsked()",
        "islandPanelToggled()",
        "islandPanelDismissed()",
        "webShareRequested()",
        "filePickerRequested()",
        "handoffFilePickerRequested()",
        "customizeHomeRequested()",
        "islandShowRequested()",
    ];
    // 140 and 21 before the split. Moved out since: Updater's 5 and 1,
    // Appearance's 1, Diagnostics' 19 and 1, Prompts' 11, HomeDiscovery's 11,
    // ClipboardOverlays' 33 and 2. placeIslandOnHyprland came after the split.
    assert_eq!((invokables.len(), signals.len()), (61, 17));
    assert_eq!(sorted(members.invokables), sorted(owned(&invokables)));
    assert_eq!(sorted(members.signals), sorted(owned(&signals)));
}

// Before `initialize` runs, every property holds its type's default.
#[test]
fn app_controller_properties_start_empty() {
    let c = AppControllerRust::default();
    let mut declared = Vec::new();
    for (name, value) in [
        ("status", &c.status),
        ("error", &c.error),
        ("device_name", &c.device_name),
        ("device_id", &c.device_id),
        ("version", &c.version),
        ("current_page", &c.current_page),
        ("pending_dial", &c.pending_dial),
        ("guide_doc_title", &c.guide_doc_title),
        ("guide_doc_body", &c.guide_doc_body),
        ("highlight_target", &c.highlight_target),
    ] {
        assert_eq!(*value, QString::default(), "{name}");
        declared.push(format!("{}: QString", camel(name)));
    }
    for (name, value) in [
        ("has_devices", c.has_devices),
        ("notifications_paused", c.notifications_paused),
        ("on_niri", c.on_niri),
        ("on_hyprland", c.on_hyprland),
        ("layer_shell_supported", c.layer_shell_supported),
        ("command_palette_open", c.command_palette_open),
        ("guide_doc_open", c.guide_doc_open),
    ] {
        assert!(!value, "{name}");
        declared.push(format!("{}: bool", camel(name)));
    }
    for (name, value) in [
        ("caps_revision", c.caps_revision),
        ("toggles_revision", c.toggles_revision),
        ("phone_toggles_revision", c.phone_toggles_revision),
        ("current_device", c.current_device),
    ] {
        assert_eq!(value, 0, "{name}");
        declared.push(format!("{}: i32", camel(name)));
    }
    {
        let (name, value) = ("command_palette_open_ms", c.command_palette_open_ms);
        assert_eq!(value, 0.0, "{name}");
        declared.push(format!("{}: f64", camel(name)));
    }
    // These are all of them.
    assert_eq!(sorted(declared), sorted(owned(APP_CONTROLLER_PROPERTIES)));
}

// What QML sees once `initialize` has run, before any refresh: the
// properties it sets, and the fixed values among them.
#[test]
fn app_controller_initialize_sets_the_start_values_qml_reads() {
    let set = initialize_sets(&sources(APP_CONTROLLER_SOURCES), "AppController");
    let names: Vec<String> = set.iter().map(|(name, _)| name.clone()).collect();
    assert_eq!(
        sorted(names),
        sorted(owned(&[
            "version",
            "on_niri",
            "on_hyprland",
            "layer_shell_supported",
            "notifications_paused",
            "current_page",
        ]))
    );
    for (name, value) in [
        ("version", r#"QString::from(env!("CARGO_PKG_VERSION"))"#),
        ("current_page", r#"QString::from("home")"#),
    ] {
        assert!(set.iter().any(|(n, v)| n == name && v == value), "{name} starts at {value}: {set:?}");
    }
}

/// The role names a list model gives QML, in order, and its first role's
/// number.
fn list_model_roles(paths: &[&str]) -> (Vec<String>, String) {
    let source = sources(paths);
    let from = source.find("const ROLES: &[&str]").expect("ROLES");
    let end = from + source[from..].find("];").unwrap();
    let mut roles = Vec::new();
    for line in source[from..end].lines().map(str::trim) {
        if line.starts_with("//") {
            continue;
        }
        let code = line.split(" //").next().unwrap_or_default();
        roles.extend(code.split('"').skip(1).step_by(2).map(str::to_owned));
    }
    let user = source.find("const USER_ROLE: i32 = ").expect("USER_ROLE") + "const USER_ROLE: i32 = ".len();
    let first = source[user..].split(';').next().unwrap_or_default().to_owned();
    (roles, first)
}

// The list models' delegates read these roles by name.
#[test]
fn list_models_keep_every_role_qml_reads() {
    let models: [(&str, &[&str]); 11] = [
        (
            "chat",
            &[
                "entryId",
                "kind",
                "noteId",
                "text",
                "incoming",
                "timestamp",
                "prevTimestamp",
                "title",
                "size",
                "thumbUrl",
                "itemCount",
                "canOpen",
                "canShowInFolder",
                "media",
                "mediaUrl",
            ],
        ),
        (
            "clipboard_history",
            &["clipId", "kind", "text", "imageDataUrl", "deviceName", "incoming", "timestamp", "pinned"],
        ),
        (
            "devices",
            &[
                "deviceId",
                "name",
                "rawName",
                "hasNickname",
                "kind",
                "os",
                "osVersion",
                "model",
                "online",
                "path",
                "rttMs",
                "battery",
                "charging",
                "batteryPlugged",
                "batteryFullIn",
                "batteryUnplugAt",
                "batteryPlugInAt",
                "cellBars",
                "cellType",
                "wifiBars",
                "power",
                "lastSeen",
                "pairedAt",
                "accent",
                "screen",
                "reconnect",
                "proximity",
                "proximityReason",
                "notifyHeldAway",
                "awayNotify",
                "awayControl",
                "proximityLevel",
                "proximityRssi",
            ],
        ),
        (
            "history",
            &[
                "deviceId",
                "deviceName",
                "app",
                "appName",
                "title",
                "text",
                "sub",
                "when",
                "removedAt",
                "iconUrl",
            ],
        ),
        (
            "media",
            &[
                "deviceId",
                "playerId",
                "app",
                "title",
                "artist",
                "album",
                "playing",
                "duration",
                "position",
                "positionAt",
                "art",
                "canPlay",
                "canPause",
                "canNext",
                "canPrevious",
                "canSeek",
            ],
        ),
        (
            "notifications",
            &[
                "deviceId",
                "deviceName",
                "key",
                "app",
                "appName",
                "title",
                "text",
                "sub",
                "when",
                "iconUrl",
                "imageUrl",
                "actions",
                "replyAction",
                "replyLabel",
                "silent",
                "ongoing",
                "replies",
                "otpCode",
                "live",
                "groupCount",
                "groupIndex",
                "groupExpanded",
                "groupSummary",
            ],
        ),
        ("palette_results", &["itemId", "title", "subtitle", "category", "icon", "badge", "shortcut"]),
        (
            "photos",
            &[
                "kind",
                "itemId",
                "name",
                "date",
                "prevDate",
                "size",
                "itemWidth",
                "itemHeight",
                "duration",
                "isVideo",
                "album",
                "thumb",
                "fullUrl",
            ],
        ),
        ("shelf_items", &["name", "path", "size", "deviceName"]),
        (
            "timeline",
            &[
                "entryId",
                "kind",
                "direction",
                "incoming",
                "deviceId",
                "deviceName",
                "timestamp",
                "prevTimestamp",
                "title",
                "subtitle",
                "fullText",
                "sizeBytes",
                "durationSecs",
                "itemCount",
                "thumbUrl",
                "canOpen",
                "canShowInFolder",
                "canCopy",
                "canSendAgain",
            ],
        ),
        (
            "transfers",
            &[
                "transferId",
                "deviceId",
                "deviceName",
                "incoming",
                "recording",
                "title",
                "fileCount",
                "total",
                "done",
                "progress",
                "rate",
                "status",
                "reason",
                "savedPath",
            ],
        ),
    ];
    for (model, expected) in models {
        let (file, folder) = (format!("src/bridge/{model}.rs"), format!("src/bridge/{model}"));
        let (roles, first) = list_model_roles(&[file.as_str(), folder.as_str()]);
        assert_eq!(roles, owned(expected), "{model}");
        assert_eq!(first, "0x0100", "{model}: Qt::UserRole");
    }
}
