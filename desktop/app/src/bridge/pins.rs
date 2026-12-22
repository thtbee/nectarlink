// SPDX-License-Identifier: GPL-3.0-or-later
//! What the bridge's QML singletons give QML, read from their source, for the
//! characterisation tests that pin it (W2-BRIDGE-PIN). AppController was
//! split into several singletons: [`the_split_keeps_every_member_qml_uses`]
//! checks that together they still give QML everything AppController gave it,
//! each member once. `qml_names.rs` checks the names QML uses on every one.

/// The Rust files at `paths` (a file, or every `.rs` file under a
/// folder), relative to the crate, joined. Paths that don't exist are
/// left out.
pub(super) fn sources(paths: &[&str]) -> String {
    fn read(path: &std::path::Path, out: &mut String) {
        if path.is_dir() {
            let mut entries: Vec<_> = std::fs::read_dir(path).unwrap().flatten().map(|e| e.path()).collect();
            entries.sort();
            for entry in entries {
                read(&entry, out);
            }
        } else if path.is_file() && path.extension().is_some_and(|e| e == "rs") {
            out.push_str(&std::fs::read_to_string(path).unwrap());
            out.push('\n');
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out = String::new();
    for path in paths {
        read(&root.join(path), &mut out);
    }
    assert!(!out.is_empty(), "nothing read from {paths:?}");
    out
}

/// `snake_case` as `#[auto_cxx_name]` names it for QML.
pub(super) fn camel(snake: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in snake.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

pub(super) fn cxx_name(attributes: &[&str]) -> Option<String> {
    let attribute = attributes.iter().find(|a| a.contains("cxx_name"))?;
    Some(attribute.split('"').nth(1)?.to_owned())
}

/// `text` split at the commas outside brackets.
pub(super) fn split_top_level(text: &str) -> Vec<String> {
    let (mut parts, mut depth, mut current) = (Vec::new(), 0, String::new());
    for c in text.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            _ => {}
        }
        if c == ',' && depth == 0 {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    parts.push(current);
    parts.into_iter().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect()
}

/// `fn name(self: ..., a: A, b: B) -> R;` as QML calls it: `name(A, B) -> R`.
pub(super) fn qml_signature(declaration: &str, attributes: &[&str], auto: bool) -> String {
    let rest = declaration.strip_prefix("fn ").unwrap();
    let open = rest.find('(').unwrap();
    let rust = &rest[..open];
    let name = cxx_name(attributes).unwrap_or_else(|| if auto { camel(rust) } else { rust.to_owned() });
    let mut depth = 0;
    let (close, _) = rest
        .char_indices()
        .skip_while(|&(i, _)| i < open)
        .find(|&(_, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            depth == 0
        })
        .unwrap();
    let types: Vec<String> = split_top_level(&rest[open + 1..close])
        .iter()
        .skip(1) // self
        .map(|p| p.split_once(':').unwrap().1.trim().to_owned())
        .collect();
    let mut signature = format!("{name}({})", types.join(", "));
    if let Some(ret) = rest[close + 1..].trim().trim_end_matches(';').trim().strip_prefix("->") {
        signature = format!("{signature} -> {}", ret.trim());
    }
    signature
}

/// What the `unsafe extern "RustQt"` blocks in `source` give QML, by the
/// names QML uses.
#[derive(Debug, Default)]
pub(super) struct Members {
    /// `name: Type`, plus any flag other than `cxx_name` in brackets.
    pub(super) properties: Vec<String>,
    pub(super) invokables: Vec<String>,
    pub(super) signals: Vec<String>,
}

pub(super) fn bridge_members(source: &str) -> Members {
    let mut members = Members::default();
    let (mut in_block, mut auto, mut auto_next) = (false, false, false);
    let mut attributes: Vec<&str> = Vec::new();
    // A declaration over several lines: (invokable, text so far, its attributes).
    let mut pending: Option<(bool, String, Vec<&str>)> = None;
    for line in source.lines().map(str::trim) {
        if let Some((invokable, mut text, attrs)) = pending.take() {
            text.push(' ');
            text.push_str(line);
            if line.ends_with(';') {
                let signature = qml_signature(&text, &attrs, auto);
                if invokable { members.invokables.push(signature) } else { members.signals.push(signature) }
            } else {
                pending = Some((invokable, text, attrs));
            }
            continue;
        }
        if line == "#[auto_cxx_name]" {
            auto_next = true;
            continue;
        }
        if line.starts_with("unsafe extern \"RustQt\"") {
            in_block = true;
            auto = std::mem::take(&mut auto_next);
            continue;
        }
        if !in_block {
            continue;
        }
        if line == "}" {
            in_block = false;
            continue;
        }
        if let Some(rest) = line.strip_prefix("#[qproperty(") {
            let rest = &rest[..rest.rfind(")]").unwrap()];
            let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
            let name =
                cxx_name(&[line]).unwrap_or_else(|| if auto { camel(parts[1]) } else { parts[1].to_owned() });
            let mut entry = format!("{name}: {}", parts[0]);
            let flags: Vec<&str> =
                parts[2..].iter().copied().filter(|p| !p.starts_with("cxx_name")).collect();
            if !flags.is_empty() {
                entry = format!("{entry} ({})", flags.join(", "));
            }
            members.properties.push(entry);
            attributes.clear();
        } else if line.starts_with("#[") {
            attributes.push(line);
        } else if line.starts_with("fn ") {
            let invokable = attributes.contains(&"#[qinvokable]");
            if invokable || attributes.contains(&"#[qsignal]") {
                if line.ends_with(';') {
                    let signature = qml_signature(line, &attributes, auto);
                    if invokable {
                        members.invokables.push(signature);
                    } else {
                        members.signals.push(signature);
                    }
                } else {
                    pending = Some((invokable, line.to_owned(), attributes.clone()));
                }
            }
            attributes.clear();
        } else if !line.starts_with("//") {
            attributes.clear();
        }
    }
    members
}

pub(super) fn sorted(mut items: Vec<String>) -> Vec<String> {
    items.sort();
    items
}

pub(super) fn owned(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// The body of the first `fn name(` after `anchor`, up to its closing
/// brace (found by rustfmt's indentation).
pub(super) fn fn_body(source: &str, anchor: &str, name: &str) -> String {
    let from = source.find(anchor).unwrap_or_else(|| panic!("no {anchor:?}"));
    let at = from + source[from..].find(&format!("fn {name}(")).unwrap_or_else(|| panic!("no fn {name}"));
    let line_start = source[..at].rfind('\n').map_or(0, |i| i + 1);
    let close = format!("{}}}", &source[line_start..at]);
    let mut body = Vec::new();
    for line in source[line_start..].lines().skip(1) {
        if line == close {
            return body.join("\n");
        }
        body.push(line);
    }
    panic!("fn {name} has no end");
}

pub(super) fn parse(json: &str) -> serde_json::Value {
    serde_json::from_str(json).expect("valid JSON")
}

/// The JSON value's shape: each string, number, bool and null by its kind,
/// objects and arrays kept as they are.
pub(super) fn shape(value: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Null => "null".into(),
        Value::Bool(_) => "bool".into(),
        Value::Number(_) => "number".into(),
        Value::String(_) => "string".into(),
        Value::Array(items) => Value::Array(items.iter().map(shape).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), shape(v))).collect()),
    }
}

/// The keys of each `json!({ ... })` object written in `body`, sorted, each
/// object once.
pub(super) fn json_object_keys(body: &str) -> std::collections::BTreeSet<Vec<String>> {
    let bytes = body.as_bytes();
    let mut objects = std::collections::BTreeSet::new();
    let mut from = 0;
    while let Some(at) = body[from..].find("json!({") {
        let start = from + at + "json!(".len();
        from = start;
        let (mut depth, mut keys, mut i) = (0, Vec::new(), start);
        loop {
            match bytes[i] {
                b'"' => {
                    let mut end = i + 1;
                    while bytes[end] != b'"' {
                        end += if bytes[end] == b'\\' { 2 } else { 1 };
                    }
                    let after = body[end + 1..].trim_start();
                    if depth == 1 && after.starts_with(':') && !after.starts_with("::") {
                        keys.push(body[i + 1..end].to_owned());
                    }
                    i = end;
                }
                b'{' | b'(' | b'[' => depth += 1,
                b'}' | b')' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        keys.sort();
        objects.insert(keys);
    }
    objects
}

pub(super) fn key_sets(objects: &[&[&str]]) -> std::collections::BTreeSet<Vec<String>> {
    objects.iter().map(|keys| sorted(owned(keys))).collect()
}

/// What `initialize` in `impl cxx_qt::Initialize for qobject::<type_name>`
/// sets as QML first sees it: each `self.as_mut().set_<name>(<value>)`, as
/// `(name, value)` with the whitespace taken out, in order.
pub(super) fn initialize_sets(source: &str, type_name: &str) -> Vec<(String, String)> {
    let anchor = format!("impl cxx_qt::Initialize for qobject::{type_name}");
    let body = fn_body(source, &anchor, "initialize");
    let code: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let mut set = Vec::new();
    let mut rest = code.as_str();
    while let Some(at) = rest.find("self.as_mut().set_") {
        rest = &rest[at + "self.as_mut().set_".len()..];
        let open = rest.find('(').unwrap();
        let mut depth = 0;
        let (close, _) = rest
            .char_indices()
            .skip_while(|&(i, _)| i < open)
            .find(|&(_, c)| {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                depth == 0
            })
            .unwrap();
        set.push((rest[..open].to_owned(), rest[open + 1..close].to_owned()));
        rest = &rest[close..];
    }
    set
}

/// The singletons that hold what AppController held before the split, by
/// their QML names, with the files that declare and implement each.
pub(super) const OWNERS: &[(&str, &[&str])] = &[
    ("AppController", &["src/bridge/app.rs", "src/bridge/app"]),
    ("Updater", &["src/bridge/updater.rs"]),
    ("Appearance", &["src/bridge/appearance.rs"]),
    ("Diagnostics", &["src/bridge/diagnostics.rs"]),
    ("Prompts", &["src/bridge/prompts.rs"]),
    ("HomeDiscovery", &["src/bridge/home_discovery.rs"]),
    ("ClipboardOverlays", &["src/bridge/clipboard_overlays.rs"]),
];

/// Every property QML read on AppController before the split, with its type.
pub(super) const BEFORE_SPLIT_PROPERTIES: &[&str] = &[
    "status: QString",
    "error: QString",
    "deviceName: QString",
    "deviceId: QString",
    "hasDevices: bool",
    "capsRevision: i32",
    "notificationsPaused: bool",
    "whatsNewPending: bool",
    "togglesRevision: i32",
    "phoneTogglesRevision: i32",
    "ringingFrom: QString",
    "ringingDevices: QStringList",
    "systemDark: bool",
    "reduceMotion: bool",
    "powerSaver: bool",
    "wallpaperColors: QString",
    "systemAccent: QString",
    "contrastColors: QString",
    "phoneColors: QString",
    "toastsEnabled: bool",
    "version: QString",
    "doctorChecks: QString",
    "doctorBusy: bool",
    "linkTestResults: QString",
    "linkTestBusy: bool",
    "relayProbes: QString",
    "relayCheckBusy: bool",
    "canUpdate: bool",
    "canInstallUnattended: bool",
    "pcBeacon: QString",
    "bluetoothLinkStatus: QString",
    "updateVersion: QString",
    "updateBusy: bool",
    "updateProgress: f64",
    "updateStatus: QString",
    "updateCheckedAt: f64",
    "remotePromptDeviceId: QString",
    "remotePromptDeviceName: QString",
    "pcMirrorPromptDeviceId: QString",
    "pcMirrorPromptDeviceName: QString",
    "askId: i32",
    "pcMirrorPromptCamera: bool",
    "pcAudioPromptDeviceId: QString",
    "pcAudioPromptDeviceName: QString",
    "pcMirrorActive: bool",
    "pcMirrorDeviceName: QString",
    "pcMirrorCamera: bool",
    "laserActive: bool",
    "laserX: f32",
    "laserY: f32",
    "wakeAdapter: QString",
    "wakeState: QString",
    "onNiri: bool",
    "onHyprland: bool",
    "layerShellSupported: bool",
    "currentPage: QString",
    "currentDevice: i32",
    "pendingDial: QString",
    "clipboardHistoryPolicy: QString",
    "timelinePreview: QString",
    "homeSummaryRevision: i32",
    "unreadMessagesBadge: i32",
    "missedCallsBadge: i32",
    "notificationsBadge: i32",
    "deviceBadges: QString",
    "continuityCameraBusy: bool",
    "continuityCameraStatus: QString",
    "continuityPastePromptVisible: bool",
    "continuityPastePromptTitle: QString",
    "continuityPastePromptBody: QString",
    "commandPaletteOpen: bool",
    "commandPaletteOpenMs: f64",
    "dataRetentionSummary: QString",
    "localsendEnabled: bool",
    "localsendPairedHidden: i32",
    "localsendReceiving: bool",
    "localsendPeersJson: QString",
    "shelfOpen: bool",
    "shelfItems: QString",
    "shelfNoActivate: bool",
    "mediaFlyoutOpen: bool",
    "mediaFlyoutHover: bool",
    "mediaFlyoutNoActivate: bool",
    "mediaFlyoutRevision: i32",
    "edgeDropOpen: bool",
    "edgeDropHovering: bool",
    "edgeDropSent: bool",
    "edgeDropOnline: bool",
    "edgeDropOpenOnDevice: bool",
    "edgeDropFileCount: i32",
    "edgeDropPhoneName: QString",
    "guideDocOpen: bool",
    "guideDocTitle: QString",
    "guideDocBody: QString",
    "highlightTarget: QString",
];

/// Every invokable QML called on AppController before the split, as QML calls it.
pub(super) const BEFORE_SPLIT_INVOKABLES: &[&str] = &[
    "quitApp()",
    "quitNow()",
    "liveWork() -> QString",
    "hasTray() -> bool",
    "isQuitting() -> bool",
    "setIslandHidden(bool)",
    "openNowPlaying()",
    "showIslandTransferMenu(i32, i32) -> QString",
    "toggleLocalsend(bool)",
    "refreshLocalsend()",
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
    "closeShelf()",
    "refreshShelf()",
    "openShelfFromEdge()",
    "shelfWorkArea(i32, i32, i32, i32) -> QString",
    "shelfEdgeSample() -> QString",
    "styleShelfWindow()",
    "setShelfWatchingOutside(bool)",
    "shelfPointerHeld() -> bool",
    "setShelfDevice(&QString)",
    "closeMediaFlyout(bool)",
    "mediaFlyoutPosition(i32, i32) -> QMap_QString_QVariant",
    "positionMediaFlyout(i32, i32)",
    "activateMediaFlyout()",
    "styleEdgeDropWindow()",
    "finishEdgeDropClose()",
    "startShelfDrag(&QString, &QString, &QString) -> bool",
    "dropToShelf(&QString, &QList_QVariant, &QString)",
    "activateShelfItem(&QString, &QString, &QString)",
    "ring(&QString, bool)",
    "stopRinging()",
    "allowRemoteInput(&QString)",
    "dismissRemotePrompt()",
    "allowPcMirrorOnce(&QString)",
    "allowPcMirrorDevice(&QString)",
    "dismissPcMirrorPrompt()",
    "allowPcAudioOnce(&QString)",
    "allowPcAudioDevice(&QString)",
    "dismissPcAudioPrompt()",
    "stopPcMirror()",
    "syncNow()",
    "toggleNotificationsPaused()",
    "canAskProximityOnPhone(&QString) -> bool",
    "askProximityOnPhone(&QString)",
    "turnOnBluetoothLink()",
    "pairOverBluetooth()",
    "recheckBluetoothLink()",
    "setProximityCalibrating(&QString)",
    "whatsNew() -> QString",
    "markWhatsNewSeen()",
    "openWhatsNew()",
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
    "findWifiNetworks()",
    "hotspotNetwork(&QString) -> QString",
    "setHotspotNetwork(&QString, &QString)",
    "setDeviceToggle(&QString, &QString, bool)",
    "unlockSetUp(&QString) -> bool",
    "unlockNeedsProgramFiles() -> bool",
    "unlockUnavailable(&QString) -> QString",
    "setUpUnlock(&QString, &QString)",
    "phoneToggles(&QString) -> QString",
    "setPhoneToggle(&QString, &QString, &QString)",
    "sendClipboard(&QString)",
    "sendClipboardHistory(&QString, &QString)",
    "copyClipboardHistory(&QString) -> bool",
    "pasteClipboardHistory(&QString) -> QString",
    "noteShelfTarget()",
    "pinClipboardHistory(&QString, bool)",
    "movePinnedClipboardHistory(&QString, &QString)",
    "editClipboardHistoryText(&QString, &QString)",
    "clearClipboardHistoryRange(i32)",
    "applyClipboardHistoryPolicy(bool, i32, i32)",
    "startIncognito(i32)",
    "clipboardHistoryPolicyRemoves(i32, i32) -> i32",
    "deleteClipboardHistory(&QString)",
    "clearClipboardHistory()",
    "clearUnpinnedClipboardHistory()",
    "runClipSuggestion()",
    "openLinkOn(&QString, &QString)",
    "copiedLink() -> QString",
    "isHandoffText(&QString) -> bool",
    "startContinuityCamera(&QString)",
    "cancelContinuityCamera()",
    "confirmContinuityPaste()",
    "dismissContinuityPaste()",
    "openCommandPalette()",
    "closeCommandPalette()",
    "runCommandPalette(&QString)",
    "noteCommandPaletteShown()",
    "filePickerShown(&QString, &QString)",
    "refreshToastsEnabled()",
    "tintTitleBars(&QString, &QString)",
    "runDoctor()",
    "doctorFix(&QString)",
    "testConnection()",
    "checkForUpdates()",
    "installUpdate()",
    "logsUrl() -> QString",
    "findLog(&QString)",
    "openPhoneStorage(&QString)",
    "watchHomeSummary(&QString)",
    "watchBadges(&QString)",
    "setCallsOpen(bool)",
    "setNotificationsOpen(bool)",
    "homeSummary(&QString) -> QString",
    "trimWorkingSet()",
    "refreshDataRetention()",
    "relaySnapshot() -> QString",
    "editRelay(&QString, &QString) -> QString",
    "checkRelays()",
    "networkInterfaces() -> QString",
    "selectRelayInterface(&QString) -> QString",
    "clearNotificationHistory()",
    "clearMessageCache()",
    "clearPhotoThumbnails()",
    "clearReceivedFileHistory()",
    "clearEverything()",
    "copyText(&QString)",
    "setDockVisible(bool)",
    "openGuideDoc(&QString)",
    "closeGuideDoc()",
    "triggerHighlight(&QString)",
    "clearHighlight()",
];

/// Every signal QML heard from AppController before the split.
pub(super) const BEFORE_SPLIT_SIGNALS: &[&str] = &[
    "toast(QString)",
    "shelfPressedAway()",
    "unlockResult(QString, QString)",
    "wifiNetworksFound(QString)",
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
    "doctorRequested()",
    "logFound(QString, QString)",
    "webShareRequested()",
    "whatsNewRequested()",
    "filePickerRequested()",
    "handoffFilePickerRequested()",
    "customizeHomeRequested()",
    "mediaFlyoutHoverLeft()",
    "islandShowRequested()",
];

/// Properties that became list models after the split, so no singleton
/// declares them any more: QML reads the model in their place.
const BECAME_MODELS: &[&str] = &[
    // The ShelfItems model (bridge/shelf_items.rs).
    "shelfItems: QString",
];

// The singletons together give QML every property, invokable and signal
// AppController gave it before the split, each declared by one of them only,
// less the properties that became list models since.
#[test]
fn the_split_keeps_every_member_qml_uses() {
    let (mut properties, mut invokables, mut signals) = (Vec::new(), Vec::new(), Vec::new());
    for (owner, paths) in OWNERS {
        let members = bridge_members(&sources(paths));
        assert!(!members.properties.is_empty() || !members.invokables.is_empty(), "{owner}");
        properties.extend(members.properties);
        invokables.extend(members.invokables);
        signals.extend(members.signals);
    }
    for (kind, list) in [("property", &properties), ("invokable", &invokables), ("signal", &signals)] {
        let mut seen = std::collections::BTreeSet::new();
        for member in list {
            assert!(seen.insert(member), "the {kind} {member} is declared twice");
        }
    }
    assert_eq!(
        (BEFORE_SPLIT_PROPERTIES.len(), BEFORE_SPLIT_INVOKABLES.len(), BEFORE_SPLIT_SIGNALS.len()),
        // 91, 140 and 21 at the split, then localsendPairedHidden, onHyprland and placeIslandOnHyprland,
        // startIncognito (#1611), contrastColors, askId, tintTitleBars, clipboardBlocked,
        // openClipboardSettings, wifiNetworksFound and logFound.
        (95, 145, 23)
    );
    for gone in BECAME_MODELS {
        assert!(BEFORE_SPLIT_PROPERTIES.contains(gone), "{gone} wasn't AppController's");
    }
    let kept: Vec<&str> =
        BEFORE_SPLIT_PROPERTIES.iter().copied().filter(|p| !BECAME_MODELS.contains(p)).collect();
    assert_eq!(sorted(properties), sorted(owned(&kept)));
    assert_eq!(sorted(invokables), sorted(owned(BEFORE_SPLIT_INVOKABLES)));
    assert_eq!(sorted(signals), sorted(owned(BEFORE_SPLIT_SIGNALS)));
}
