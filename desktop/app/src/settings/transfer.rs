// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings to a file and back (#1607): the user's preferences as a small
//! JSON file, to set up another PC or this one after a reinstall.
//!
//! The file is `{ "format": 1, "app": "NectarLink", "version": "…",
//! "settings": { key: value } }`, with the keys as the settings file names
//! them. Only [`EXPORTED_KEYS`] go in it, every one of them, so importing a
//! file sets each of them as it was. [`EXCLUDED_KEYS`] never do, and are
//! skipped if a file has them: they name this PC's phones, folders and
//! hardware, hold a secret or let other programs in, or are the app's own
//! state rather than a choice. Every key the settings file has is in one of
//! the two lists (a test checks), so a new setting needs a decision.
//!
//! Importing checks the file as a whole (JSON, `format`, a `settings`
//! object) and then each key: unknown and excluded keys are skipped, and so
//! is a value of the wrong type or one the settings wouldn't keep as given.
//! What's left is applied over the current settings; nothing else changes.

use serde_json::{Map, Value};

use super::Settings;

/// The file format this build writes and reads. A file from a newer one is
/// refused whole: its keys may mean something else.
pub const FORMAT: u64 = 1;

/// Larger than any settings file: a bigger one isn't read.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// The preferences a settings file holds.
pub const EXPORTED_KEYS: &[&str] = &[
    // Appearance
    "amoled",
    "backdrop",
    "colorMode",
    "combMotion",
    "fluentBackdrop",
    "fontFamily",
    "language",
    "phonePicture",
    "railPages",
    "seed",
    "settingsLayout",
    "textRendering",
    "textSize",
    "theme",
    "uiScale",
    // The window, the tray and the menu bar
    "closeToTray",
    "hideFromScreenCapture",
    "mediaTray",
    "mediaTrayDoubleClick",
    "mediaTrayHover",
    "mediaTrayKeep",
    "mediaTrayLeftClick",
    "mediaTrayMiddleClick",
    "mediaTrayMiddleDoubleClick",
    "menuBarStatus",
    "startWithWindows",
    "trayDoubleClick",
    "trayHover",
    "trayLeftClick",
    "trayMiddleClick",
    "trayMiddleDoubleClick",
    "trayOneColour",
    "trayWheel",
    // Nectar Island
    "nectarIsland",
    "nectarIslandCalls",
    "nectarIslandEdge",
    "nectarIslandLook",
    "nectarIslandMedia",
    "nectarIslandNotifications",
    "nectarIslandPcMedia",
    "nectarIslandPosition",
    "nectarIslandShow",
    "nectarIslandSize",
    "nectarIslandSmall",
    "nectarIslandStepAside",
    "nectarIslandTransfers",
    // Clipboard and the Shelf
    "autoClipboard",
    "autoCopyOtp",
    "clearCopiedOtp",
    "clipboardAutoCopyReceivedFiles",
    "clipboardExcludedApps",
    "clipboardHistory",
    "clipboardHistoryExcludedApps",
    "clipboardMoveToTop",
    "flowFollowClipboard",
    "offlineClipboardRetry",
    "screenEdgeDrop",
    "screenEdgeDropSide",
    "shelfControls",
    "smallerCopiedPhotoPng",
    "suggestClipboardActions",
    "syncPasswords",
    // Notifications, messages and calls
    "appIconBadge",
    "batteryAlerts",
    "batteryFullThreshold",
    "batteryLowThreshold",
    "callMedia",
    "callMediaSkipQuiet",
    "disconnectAlerts",
    "holdWhenLocked",
    "keepPopupsPaused",
    "localContactsSystem",
    "markReadOnPhone",
    "notificationBadgeAll",
    "notificationHistoryDays",
    "notificationMedia",
    "notificationSound",
    "openNotificationsInApp",
    "quietWhenLocked",
    "showChatAppsInMessages",
    "syncDnd",
    // Sound and media
    "discordPresence",
    "exclusivePlayback",
    "mediaActiveAtBottom",
    "mediaLayout",
    "mediaPlayerCustomOrder",
    "mediaPlayerOrder",
    "mediaShowOpenApp",
    "mediaSolidColour",
    "mediaTime",
    "mediaView",
    "muteWhileWatched",
    "phoneMicGain",
    "phoneSoundBufferMs",
    "phoneSoundVolume",
    "streamPcAudioToPhone",
    // Mirroring, control and the camera
    "enterSends",
    "hideCursorOnPhone",
    "hideMirrorToolbar",
    "mirrorFps",
    "mirrorQuality",
    "mirrorToolbarBottom",
    "mirrorToolbarLayout",
    "mirrorToolbarLeft",
    "mirrorToolbarOutside",
    "pcScreenFps",
    "pcScreenResolution",
    "rightClickLongPress",
    "webcamCamera",
    "webcamHeight",
    "webcamMirror",
    "webcamSource",
    "webcamTorch",
    // Shortcuts
    "commandPaletteHotkey",
    "continuityPhotoHotkey",
    "continuityScanHotkey",
    "shelfHotkey",
    "typeOtpHotkey",
    "typeOtpHotkeyOn",
    // Files, storage and connection
    "awayMode",
    "bluetoothLink",
    "chatRetentionDays",
    "clearPhotoThumbnailsOnDisconnect",
    "folderSyncIntervalSecs",
    "forwardPcNotificationsToPhone",
    "obsPort",
    "openSharedFiles",
    "recordingsFormat",
    "sendToMenu",
    "sharePcStorage",
    "syncWifiOnly",
    "timelineRetentionDays",
    "usbDebugging",
    // Updates and help
    "autoUpdate",
    "dailyCount",
    "detailedLog",
    "installUpdates",
    "updateChannel",
];

/// What a settings file never holds, and why.
pub const EXCLUDED_KEYS: &[(&str, &str)] = &[
    // This PC's phones and other devices, by their device IDs, which another
    // PC or a new pairing doesn't share.
    ("appsHideOff", "devices"),
    ("besideOptions", "devices"),
    ("deviceNicknames", "devices"),
    ("folderSyncRules", "devices and folders on this PC"),
    ("hiddenApps", "devices"),
    ("homeLayouts", "devices"),
    ("keepScreenOff", "devices"),
    ("pcAudioPhones", "devices"),
    ("phoneBeside", "devices"),
    ("phoneBesideSide", "devices"),
    ("pinnedApps", "devices"),
    ("railDevices", "devices"),
    ("shelfDevice", "devices"),
    ("webcamPhone", "devices"),
    // This PC: its name, folders, files, sound devices, network and screens.
    ("callMic", "this PC's microphone"),
    ("networkInterface", "this PC's network"),
    ("ownName", "this PC's name"),
    ("phoneMicOutput", "this PC's sound output"),
    ("receivedFolder", "a folder on this PC"),
    ("recordingsFolder", "a folder on this PC"),
    ("ringSound", "a file on this PC"),
    ("shelfGeometry", "this PC's screens"),
    ("webcamFile", "a file on this PC"),
    ("windowHeight", "this PC's screens"),
    ("windowMaximized", "this PC's screens"),
    ("windowScreen", "this PC's screens"),
    ("windowWidth", "this PC's screens"),
    ("windowX", "this PC's screens"),
    ("windowY", "this PC's screens"),
    // Secrets, and what lets other programs control NectarLink or this PC.
    ("agentAccessEnabled", "access for other programs"),
    ("agentReadOnly", "access for other programs"),
    ("automationRules", "runs commands and Deck tiles on this PC"),
    ("localApiEnabled", "access for other programs"),
    ("localApiPort", "access for other programs"),
    ("localApiPrivate", "access for other programs"),
    ("obsPassword", "a password, encrypted for this PC's account"),
    // The app's own state, not a choice.
    ("closeChoiceMade", "state"),
    ("communityPromptAt", "state"),
    ("communityPromptCount", "state"),
    ("communityPromptDone", "state"),
    ("communityPromptDue", "state"),
    ("hiveInviteDismissed", "state"),
    ("incognitoUntil", "state"),
    ("pauseMediaOnCall", "follows callMedia"),
    ("popupsPaused", "state"),
    ("seenNewSettings", "state"),
    ("settingsLayoutOffer", "state"),
    ("settingsLayoutOfferDone", "state"),
    ("starPromptDone", "state"),
    ("starPromptMinutes", "state"),
    ("starPromptUpdated", "state"),
    ("trayIconDefaultApplied", "state"),
    ("walkthroughCompleted", "state"),
    ("walkthroughStep", "state"),
    ("whatsNewDismissed", "state"),
];

/// Whether `key` is one a settings file holds.
pub fn is_exported(key: &str) -> bool {
    EXPORTED_KEYS.contains(&key)
}

/// Whether `key` is one a settings file never holds.
pub fn is_excluded(key: &str) -> bool {
    EXCLUDED_KEYS.iter().any(|(k, _)| *k == key)
}

/// The settings file for `settings`, made by NectarLink `version`. Every
/// exported key is in it: one left out of the settings file when empty or
/// unset is `null`, which importing reads as empty or unset again.
pub fn export(settings: &Settings, version: &str) -> String {
    let saved = settings_object(settings);
    let mut out = Map::new();
    for key in EXPORTED_KEYS {
        out.insert((*key).to_owned(), saved.get(*key).cloned().unwrap_or(Value::Null));
    }
    let file = serde_json::json!({
        "format": FORMAT,
        "app": "NectarLink",
        "version": version,
        "settings": Value::Object(out),
    });
    serde_json::to_string_pretty(&file).unwrap_or_default()
}

/// Why a file can't be imported at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportError {
    /// Not JSON.
    NotJson,
    /// JSON, but not a settings file: no `format`, or no `settings` object.
    NotSettings,
    /// From a newer NectarLink, whose format this build doesn't know.
    Newer,
}

/// Why one key of a file was skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    /// Not a setting this build knows.
    Unknown,
    /// A setting a settings file never holds ([`EXCLUDED_KEYS`]).
    Excluded,
    /// The wrong type, or a value the setting doesn't take.
    Invalid,
}

/// A file read for importing.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    /// The current settings with the file's valid keys applied.
    pub settings: Settings,
    /// The keys applied, in name order.
    pub applied: Vec<String>,
    /// How many of those change a setting.
    pub changed: usize,
    /// The keys skipped, in name order, and why.
    pub skipped: Vec<(String, Skip)>,
}

/// The settings as the settings file holds them, as a JSON object.
fn settings_object(settings: &Settings) -> Map<String, Value> {
    match serde_json::to_value(settings) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

/// `object` read as settings, as they'd be kept.
fn read_settings(object: &Map<String, Value>) -> Option<Settings> {
    serde_json::from_value::<Settings>(Value::Object(object.clone())).ok().map(Settings::sanitized)
}

/// Whether the settings keep `given` as it is: `kept` is what they hold
/// for it. An object may leave out keys the settings fill in, and keys it
/// has that the settings don't know are dropped; anything else is kept
/// exactly. `null`, or nothing, is a setting left empty or unset.
fn kept_as_given(given: &Value, kept: Option<&Value>) -> bool {
    match (given, kept) {
        (Value::Null, None | Some(Value::Null)) => true,
        (Value::Null, Some(Value::Array(a))) => a.is_empty(),
        (Value::Null, Some(Value::Object(o))) => o.is_empty(),
        (Value::Object(given), Some(Value::Object(kept))) => {
            given.iter().all(|(k, v)| kept.get(k).is_none_or(|kv| kept_as_given(v, Some(kv))))
        }
        (given, Some(kept)) => given == kept,
        (_, None) => false,
    }
}

/// Reads a settings file's `text` for importing over `current`. The file is
/// checked whole first; then each key is applied, or skipped and said why.
/// What a file doesn't name stays as it is in `current`.
pub fn import(text: &str, current: &Settings) -> Result<Imported, ImportError> {
    let file: Value = serde_json::from_str(text).map_err(|_| ImportError::NotJson)?;
    let file = file.as_object().ok_or(ImportError::NotSettings)?;
    let format = file.get("format").and_then(Value::as_u64).ok_or(ImportError::NotSettings)?;
    if format == 0 {
        return Err(ImportError::NotSettings);
    }
    if format > FORMAT {
        return Err(ImportError::Newer);
    }
    let incoming = file.get("settings").and_then(Value::as_object).ok_or(ImportError::NotSettings)?;

    let base = settings_object(current);
    let mut skipped: Vec<(String, Skip)> = Vec::new();
    // Each key alone over the current settings first: its type, and the
    // value it'd be kept as.
    let mut candidates: Vec<(&String, &Value)> = Vec::new();
    for (key, value) in incoming {
        if is_excluded(key) {
            skipped.push((key.clone(), Skip::Excluded));
            continue;
        }
        if !is_exported(key) {
            skipped.push((key.clone(), Skip::Unknown));
            continue;
        }
        let mut trial = base.clone();
        set_key(&mut trial, key, value);
        match read_settings(&trial) {
            Some(read) if kept_as_given(value, settings_object(&read).get(key)) => {
                candidates.push((key, value));
            }
            _ => skipped.push((key.clone(), Skip::Invalid)),
        }
    }
    // Then together, since some settings are kept in step with others: a
    // key the rest leaves different is skipped too, until they agree.
    let (settings, applied) = loop {
        let mut merged = base.clone();
        for (key, value) in &candidates {
            set_key(&mut merged, key, value);
        }
        let Some(read) = read_settings(&merged) else {
            // Never with keys that each read on their own; the file can't
            // be trusted then, and nothing of it is applied.
            skipped.extend(candidates.iter().map(|(key, _)| ((*key).clone(), Skip::Invalid)));
            break (current.clone(), Vec::new());
        };
        let kept = settings_object(&read);
        let (fine, off): (Vec<_>, Vec<_>) =
            candidates.iter().partition(|(key, value)| kept_as_given(value, kept.get(key.as_str())));
        if off.is_empty() {
            break (read, candidates);
        }
        skipped.extend(off.iter().map(|(key, _)| ((*key).clone(), Skip::Invalid)));
        candidates = fine;
    };
    let now = settings_object(&settings);
    let changed = applied.iter().filter(|(key, _)| base.get(key.as_str()) != now.get(key.as_str())).count();
    let mut applied: Vec<String> = applied.into_iter().map(|(key, _)| key.clone()).collect();
    applied.sort();
    skipped.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(Imported { settings, applied, changed, skipped })
}

/// Sets `key` to `value` in a settings object; `null` leaves it to its
/// default (empty or unset).
fn set_key(object: &mut Map<String, Value>, key: &str, value: &Value) {
    if value.is_null() {
        object.remove(key);
    } else {
        object.insert(key.to_owned(), value.clone());
    }
}
