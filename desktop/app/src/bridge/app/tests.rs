// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `AppController`'s tests, and the pins of what it shows QML.

use super::*;
use crate::bridge::pins::{owned, sources};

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

/// Releases show only the built-in guide, so it must say what the app does.
#[test]
fn the_built_in_guide_tells_of_the_daily_count() {
    let guide = include_str!("guide.rs");
    assert!(crate::settings::Settings::default().daily_count, "on until it's turned off");
    assert!(!guide.contains("no telemetry"));
    assert!(guide.contains("Send a daily count"), "how to turn it off");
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
        saver: false,
    };
    assert_eq!(format_tray_device_summary("Pixel 9", &b), "Pixel 9 · 85%, charging · Wi-Fi 3/4 · 5G 4/4");

    let one = TrayBatteries::One("Pixel 9".into(), b);
    assert_eq!(tray_battery_rows(Some(&one)), ["Pixel 9 · 85%, charging"]);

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
        saver: false,
    };
    assert_eq!(format_tray_device_summary("Galaxy", &basic), "Galaxy · 40% · Mobile signal 2/4");
}

fn many(devices: &[(&str, Option<(u8, bool)>)]) -> Option<TrayBatteries> {
    Some(TrayBatteries::Many(devices.iter().map(|&(name, battery)| (name.to_owned(), battery)).collect()))
}

#[test]
fn tray_menu_omits_missing_batteries_and_keeps_names_literal() {
    assert!(tray_battery_rows(None).is_empty());
    let devices = many(&[("A&B\tPhone", Some((0, false))), ("Desk PC", None), ("Tab\n2", Some((100, true)))]);
    assert_eq!(tray_battery_rows(devices.as_ref()), ["A&&B Phone · 0%", "Tab 2 · 100%, charging"]);
}

#[test]
fn the_tray_lists_every_connected_devices_battery() {
    let three = many(&[("Pixel 9", Some((64, false))), ("Tab S9", Some((100, true))), ("Desk PC", None)]);
    assert_eq!(
        tray_tooltip(4, 3, three.clone(), None, 0, 127),
        "NectarLink\nPixel 9 · 64%\nTab S9 · 100%, charging\nDesk PC"
    );
    // What waits isn't read as the last device's.
    assert_eq!(
        tray_tooltip(4, 3, three.clone(), None, 2, 127).lines().next(),
        Some("NectarLink · 2 waiting")
    );
    // A device viewing this PC comes first.
    let sharing = "NectarLink · sharing the screen with Pixel 9";
    assert_eq!(tray_tooltip(4, 3, three, Some(sharing.to_owned()), 0, 127), sharing);
}

#[test]
fn the_tray_says_the_rest_as_it_did() {
    let one = || {
        let battery = serde_json::from_str(r#"{"level":64,"charging":false}"#).unwrap();
        Some(TrayBatteries::One("Pixel 9".into(), battery))
    };
    assert_eq!(tray_tooltip(0, 0, None, None, 0, 127), "NectarLink · no devices paired");
    assert_eq!(tray_tooltip(2, 0, None, None, 0, 127), "NectarLink · not connected");
    assert_eq!(tray_tooltip(2, 1, None, None, 0, 127), "NectarLink · 1 device connected");
    assert_eq!(tray_tooltip(2, 1, one(), None, 0, 127), "NectarLink · Pixel 9 · 64%");
    assert_eq!(tray_tooltip(2, 1, one(), None, 3, 127), "NectarLink · Pixel 9 · 64% · 3 waiting");
    assert_eq!(tray_tooltip(2, 2, None, None, 0, 127), "NectarLink · 2 devices connected");
}

#[test]
fn a_full_tray_tooltip_cuts_names_before_it_leaves_devices_out() {
    let long = "The living room tablet with a very long name";
    let batteries = many(&[(long, Some((9, false))), (long, Some((80, true))), ("Pixel", Some((50, false)))]);
    assert_eq!(tray_battery_rows(batteries.as_ref())[0], format!("{long} · 9%"));
    let text = tray_tooltip(3, 3, batteries.clone(), None, 0, 127);
    assert!(text.encode_utf16().count() <= 127, "{text}");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4, "{text}");
    assert!(lines[1].starts_with("The living") && lines[1].ends_with("… · 9%"), "{text}");
    assert!(lines[2].ends_with("… · 80%, charging"), "{text}");
    assert_eq!(lines[3], "Pixel · 50%");
    // Where there's no limit nothing is cut.
    assert!(tray_tooltip(3, 3, batteries, None, 0, usize::MAX).contains(long));

    let crowd: Vec<_> = (0..12).map(|_| (long, Some((55, false)))).collect();
    let text = tray_tooltip(12, 12, many(&crowd), None, 0, 127);
    assert!(text.encode_utf16().count() <= 127, "{text}");
    let shown = text.lines().filter(|l| l.contains('%')).count();
    assert!(shown > 4, "{text}");
    assert_eq!(text.lines().last(), Some(format!("+{}", 12 - shown).as_str()));
}

// ---- What AppController shows QML ----
//
// The JSON shapes and the list models' roles, which qmllint can't see. That
// every member QML uses exists is checked for all singletons at once, in
// bridge/qml_names.rs.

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
                "noteState",
                "queueId",
                "queueState",
                "progress",
                "reason",
                "files",
                "fileCount",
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
                "removedByPeer",
                "asleep",
                "sleeps",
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
                "volumeSteps",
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
                "imageId",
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
