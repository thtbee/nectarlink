// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
//! The phone app's file has the same form, and `"device": "phone"`; its keys
//! are its own, so neither app takes the other's.
//!
//! Importing checks the file as a whole (JSON, `format`, `app`, a `settings`
//! object) and then each key: unknown and excluded keys are skipped, and so
//! is a value of the wrong type, one the settings wouldn't keep as given, or
//! one the app would change or ignore ([`CHECKED_KEYS`]). Keys the settings
//! keep in step ([`COUPLED_KEYS`]) are applied together or not at all. A value
//! that opens something sensitive ([`BY_HAND_KEYS`]) is left to the user. What's
//! left is applied over the current settings; nothing else changes.
//!
//! An unknown key is one of a newer version. It's kept ([`Settings::import_later`]), goes
//! into a file exported here, and is imported like any other once a version knows it
//! ([`take_kept`]). What a newer version left in this PC's own settings file
//! ([`Settings::newer`]) is never exported: it may be one of the [`EXCLUDED_KEYS`] there.

use serde_json::{Map, Value};

use super::{Settings, Unknown, within_limits};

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
    "hiddenRailPages",
    "language",
    "layoutDirection",
    "phonePicture",
    "railPages",
    "reduceMotion",
    "seed",
    "settingsLayout",
    "smoothMotion",
    "systemTitleBar",
    "textRendering",
    "textSize",
    "theme",
    "uiScale",
    // The window, the tray and the menu bar
    "closeToTray",
    "hideFromScreenCapture",
    "hideTrayIcon",
    "mediaTray",
    "mediaTrayDoubleClick",
    "mediaTrayHover",
    "mediaTrayKeep",
    "mediaTrayLeftClick",
    "mediaTrayMiddleClick",
    "mediaTrayMiddleDoubleClick",
    "mediaTrayWheel",
    "menuBarStatus",
    "skipSeconds",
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
    "ownPopupSeconds",
    "quietWhenLocked",
    "showChatAppsInMessages",
    "syncDnd",
    // Sound and media
    "boostPhoneSpeaker",
    "discordCover",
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
    "phoneMicAutoStart",
    "phoneMicGain",
    "phoneSoundBufferMs",
    "phoneSoundVolume",
    // Mirroring, control and the camera
    "enterSends",
    "extraMonitorFollows",
    "hideCursorOnPhone",
    "hideMirrorToolbar",
    "mirrorFps",
    "mirrorMouse",
    "mirrorQuality",
    "mirrorToolbarBottom",
    "mirrorToolbarLayout",
    "mirrorToolbarLeft",
    "mirrorToolbarOutside",
    "pcScreenFps",
    "pcScreenResolution",
    "phoneDesktop",
    "rightClickLongPress",
    "webcamAutoStart",
    "webcamCamera",
    "webcamHeight",
    "webcamMirror",
    "webcamSource",
    "webcamTorch",
    // Shortcuts
    "besideLeftHotkey",
    "besideRightHotkey",
    "besideSwitchHotkey",
    "besideTopHotkey",
    "commandPaletteHotkey",
    "continuityPhotoHotkey",
    "continuityScanHotkey",
    "lockPhoneHotkey",
    "mirrorBackHotkey",
    "mirrorHomeHotkey",
    "mirrorNotificationsHotkey",
    "mirrorRecentsHotkey",
    "mouseStaysHotkey",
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
    "iphonePhotosAsJpeg",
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
    ("appGroups", "devices"),
    ("appsHideOff", "devices"),
    ("besideOptions", "devices"),
    ("besidePlaces", "devices"),
    ("besideLeftOut", "this PC's monitors"),
    ("deviceNicknames", "devices"),
    ("firstPhoneOff", "devices"),
    ("folderSyncRules", "devices and folders on this PC"),
    ("hiddenApps", "devices"),
    ("sharedHiddenApps", "goes with hiddenApps"),
    ("homeLayouts", "devices"),
    ("keepScreenOff", "devices"),
    ("pcAudioPhone", "devices"),
    ("pcAudioPhones", "devices"),
    ("phoneBeside", "devices"),
    ("phoneBesideLast", "devices"),
    ("phoneBesideSide", "devices"),
    ("phoneMicPhone", "devices"),
    ("pinnedApps", "devices"),
    ("sharedPinnedApps", "goes with pinnedApps"),
    ("railDevices", "devices"),
    ("shelfDevice", "devices"),
    ("streamPcAudioToPhone", "goes with pcAudioPhone: alone it's on for any phone"),
    ("webcamPhone", "devices"),
    // This PC: its name, folders, files, sound devices, network and screens.
    ("callMic", "this PC's microphone"),
    ("callSpeaker", "this PC's sound output"),
    ("networkInterface", "this PC's network"),
    ("ownName", "this PC's name"),
    ("phoneMicOutput", "this PC's sound output"),
    ("phonesFolder", "a folder on this PC"),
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
    ("startEmpty", "deletes this PC's history: turned on here, after a question"),
    // Secrets, and what lets other programs control NectarLink or this PC.
    ("adbCommands", "runs commands on phones"),
    ("adbSavedCommands", "runs commands on phones"),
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
    ("enterSendsAsked", "state"),
    ("hiveInviteDismissed", "state"),
    ("importLater", "state"),
    ("incognitoUntil", "state"),
    ("mouseStaysHere", "state"),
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

/// Keys the settings keep in step with each other. A file sets all of them
/// or none: with only one, an app could end up on neither clipboard list.
pub const COUPLED_KEYS: &[&[&str]] = &[&["clipboardExcludedApps", "clipboardHistoryExcludedApps"]];

/// Keys a file can only make stricter: turning one of these on, or taking an app off a
/// clipboard list, is left out and named, for the user to do.
pub const BY_HAND_KEYS: &[&str] = &[
    "clipboardExcludedApps",
    "clipboardHistoryExcludedApps",
    "dailyCount",
    "openSharedFiles",
    "sharePcStorage",
    "syncPasswords",
    "usbDebugging",
];

/// Whether going from `before` to `after` opens what `key` guards ([`BY_HAND_KEYS`]).
fn opens(key: &str, before: &Settings, after: &Settings) -> bool {
    if !BY_HAND_KEYS.contains(&key) {
        return false;
    }
    let turned_on = |on: fn(&Settings) -> bool| !on(before) && on(after);
    match key {
        "clipboardExcludedApps" | "clipboardHistoryExcludedApps" => keeps_out_less(before, after),
        "dailyCount" => turned_on(|s| s.daily_count),
        "openSharedFiles" => turned_on(|s| s.open_shared_files),
        "sharePcStorage" => turned_on(|s| s.share_pc_storage),
        "syncPasswords" => turned_on(|s| s.sync_passwords),
        "usbDebugging" => turned_on(|s| s.usb_debugging),
        _ => false,
    }
}

/// Whether an app's copies would go further than now: into the history, or to other devices.
fn keeps_out_less(before: &Settings, after: &Settings) -> bool {
    let has = |list: &[String], app: &str| list.iter().any(|other| other.eq_ignore_ascii_case(app));
    let (excluded, history_only) = (&after.clipboard_excluded_apps, &after.clipboard_history_excluded_apps);
    before.clipboard_excluded_apps.iter().any(|app| !has(excluded, app))
        || before
            .clipboard_history_excluded_apps
            .iter()
            .any(|app| !has(excluded, app) && !has(history_only, app))
}

/// Keys whose values the settings keep as they are but the app takes only
/// within its own limits, falling back or bringing them in range otherwise.
/// Each is checked here with the app's own limits ([`app_takes`]), so a file
/// can't set one the app would then use differently.
pub const CHECKED_KEYS: &[&str] = &[
    "batteryFullThreshold",
    "batteryLowThreshold",
    "besideLeftHotkey",
    "besideRightHotkey",
    "besideSwitchHotkey",
    "besideTopHotkey",
    "chatRetentionDays",
    "commandPaletteHotkey",
    "continuityPhotoHotkey",
    "continuityScanHotkey",
    "language",
    "lockPhoneHotkey",
    "mediaTime",
    "mirrorBackHotkey",
    "mirrorFps",
    "mirrorHomeHotkey",
    "mirrorNotificationsHotkey",
    "mirrorQuality",
    "mirrorRecentsHotkey",
    "mouseStaysHotkey",
    "nectarIslandLook",
    "nectarIslandPosition",
    "notificationHistoryDays",
    "obsPort",
    "phoneMicGain",
    "phoneSoundBufferMs",
    "phoneSoundVolume",
    "seed",
    "shelfHotkey",
    "timelineRetentionDays",
    "typeOtpHotkey",
    "updateChannel",
    "webcamHeight",
];

/// Whether the app takes `key` of `settings` as it is.
fn app_takes(key: &str, settings: &Settings) -> bool {
    let s = settings;
    match key {
        "batteryFullThreshold" => super::BATTERY_FULL_THRESHOLDS.contains(&s.battery_full_threshold),
        "batteryLowThreshold" => super::BATTERY_LOW_THRESHOLDS.contains(&s.battery_low_threshold),
        "besideLeftHotkey" => hotkey_works(&s.beside_left_hotkey),
        "besideRightHotkey" => hotkey_works(&s.beside_right_hotkey),
        "besideSwitchHotkey" => hotkey_works(&s.beside_switch_hotkey),
        "besideTopHotkey" => hotkey_works(&s.beside_top_hotkey),
        "chatRetentionDays" => super::CHAT_RETENTION_DAY_CHOICES.contains(&s.chat_retention_days),
        "commandPaletteHotkey" => hotkey_works(&s.command_palette_hotkey),
        "continuityPhotoHotkey" => hotkey_works(&s.continuity_photo_hotkey),
        "continuityScanHotkey" => hotkey_works(&s.continuity_scan_hotkey),
        "language" => crate::i18n::is_known(&s.language),
        "lockPhoneHotkey" => hotkey_works(&s.lock_phone_hotkey),
        "mirrorBackHotkey" => hotkey_works(&s.mirror_back_hotkey),
        "mirrorHomeHotkey" => hotkey_works(&s.mirror_home_hotkey),
        "mirrorRecentsHotkey" => hotkey_works(&s.mirror_recents_hotkey),
        "mirrorNotificationsHotkey" => hotkey_works(&s.mirror_notifications_hotkey),
        "mouseStaysHotkey" => hotkey_works(&s.mouse_stays_hotkey),
        "mediaTime" => super::MEDIA_TIMES.contains(&s.media_time.as_str()),
        "mirrorFps" => super::sane_mirror_fps(s.mirror_fps) == s.mirror_fps,
        "mirrorQuality" => {
            s.mirror_quality.is_empty()
                || crate::mirror::Quality::parse(&s.mirror_quality).name() == s.mirror_quality
        }
        "nectarIslandLook" => super::ISLAND_LOOKS.contains(&s.nectar_island_look.as_str()),
        "nectarIslandPosition" => super::ISLAND_POSITIONS.contains(&s.nectar_island_position.as_str()),
        "notificationHistoryDays" => crate::state::HISTORY_DAY_CHOICES.contains(&s.notification_history_days),
        "obsPort" => s.obs_port != 0,
        "phoneMicGain" => {
            (crate::phone_mic::MIN_GAIN..=crate::phone_mic::MAX_GAIN).contains(&s.phone_mic_gain)
        }
        "phoneSoundBufferMs" => super::PHONE_SOUND_BUFFERS_MS.contains(&s.phone_sound_buffer_ms),
        "phoneSoundVolume" => super::PHONE_SOUND_VOLUMES.contains(&s.phone_sound_volume),
        "seed" => seed_is_known(&s.seed),
        "shelfHotkey" => hotkey_works(&s.shelf_hotkey),
        "timelineRetentionDays" => super::TIMELINE_RETENTION_DAY_CHOICES.contains(&s.timeline_retention_days),
        "typeOtpHotkey" => hotkey_works(&s.type_otp_hotkey),
        "updateChannel" => {
            s.update_channel.is_empty()
                || crate::version::Channel::parse(&s.update_channel)
                    .is_some_and(|c| c.as_str() == s.update_channel)
        }
        "webcamHeight" => crate::webcam::normalize_height(s.webcam_height) == s.webcam_height,
        _ => true,
    }
}

/// Whether a global shortcut is off (empty or `none`) or one this PC's
/// shortcuts take.
fn hotkey_works(spec: &str) -> bool {
    let spec = spec.trim();
    if spec.is_empty() || spec.eq_ignore_ascii_case("none") {
        return true;
    }
    #[cfg(any(windows, target_os = "linux"))]
    {
        crate::platform::tray::parse_hotkey(spec).is_some()
    }
    // A Mac has no global shortcuts to check one with.
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        true
    }
}

/// Whether the theme knows `seed`: the wallpaper's or the playing art's
/// colours, a phone's, or one of Bloom's presets.
fn seed_is_known(seed: &str) -> bool {
    matches!(seed, "wallpaper" | "artwork" | "phone") || bloom_seeds().iter().any(|preset| preset == seed)
}

/// Bloom's preset seeds, from the tokens the theme uses.
pub(crate) fn bloom_seeds() -> &'static [String] {
    static SEEDS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    SEEDS.get_or_init(|| {
        const TOKENS: &str = include_str!("../../qml/Tokens.qml");
        let data = TOKENS
            .find("readonly property var data: (")
            .and_then(|at| TOKENS.get(at + "readonly property var data: (".len()..TOKENS.rfind(')')?));
        let tokens: Value = data.and_then(|data| serde_json::from_str(data).ok()).unwrap_or_default();
        tokens["themes"]["bloom"]["seeds"]
            .as_object()
            .map(|seeds| seeds.keys().cloned().collect())
            .unwrap_or_default()
    })
}

/// `value` of `key` as a file holds it: a phone's colours are any phone's,
/// since the phone they name is this PC's.
fn portable(key: &str, value: Value) -> Value {
    match value {
        Value::String(seed) if key == "seed" && seed.starts_with("phone:") => Value::String("phone".into()),
        other => other,
    }
}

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
        out.insert((*key).to_owned(), portable(key, saved.get(*key).cloned().unwrap_or(Value::Null)));
    }
    for (key, value) in settings.import_later.iter().filter(|(key, _)| !is_known(key)) {
        out.insert(key.clone(), value.clone());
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
    /// JSON, but not a settings file: no `format`, not NectarLink's, or no
    /// `settings` object.
    NotSettings,
    /// The phone app's settings.
    FromPhone,
    /// From a newer NectarLink, whose format this build doesn't know.
    Newer,
}

/// Why one key of a file was skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    /// Not a setting this build knows, nor one it can keep.
    Unknown,
    /// A setting of a newer version, kept for it ([`Settings::import_later`]).
    Later,
    /// A setting a settings file never holds ([`EXCLUDED_KEYS`]).
    Excluded,
    /// The wrong type, or a value the setting doesn't take.
    Invalid,
    /// It would open something sensitive ([`BY_HAND_KEYS`]).
    ByHand,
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
    /// What importing keeps for less time than now, deleting the older
    /// part at once: see [`shortened`].
    pub shortened: Vec<(&'static str, u32)>,
}

/// The keys for how long something is kept, whose older part goes as soon
/// as they're shortened.
pub const RETENTION_KEYS: [&str; 3] =
    ["notificationHistoryDays", "timelineRetentionDays", "chatRetentionDays"];

/// Which of [`RETENTION_KEYS`] `after` keeps for less time than `before`,
/// with the days `after` keeps: 0 days is no limit.
pub fn shortened(before: &Settings, after: &Settings) -> Vec<(&'static str, u32)> {
    let limit = |days: u32| if days == 0 { u32::MAX } else { days };
    let days = |s: &Settings| [s.notification_history_days, s.timeline_retention_days, s.chat_retention_days];
    RETENTION_KEYS
        .iter()
        .zip(days(before).into_iter().zip(days(after)))
        .filter(|(_, (was, will))| limit(*will) < limit(*was))
        .map(|(key, (_, will))| (*key, will))
        .collect()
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

/// Whether the sidebar takes the order `given` as it is. A file from before a page was added
/// doesn't name that page, which then comes after the ones it does.
fn is_rail_order(given: &Value) -> bool {
    serde_json::from_value::<Vec<String>>(given.clone())
        .is_ok_and(|pages| super::effective_rail_pages(&pages).starts_with(&pages))
}

/// Reads a settings file's `text` for importing over `current`. The file is
/// checked whole first; then each key is applied, or skipped and said why.
/// What a file doesn't name stays as it is in `current`.
pub fn import(text: &str, current: &Settings) -> Result<Imported, ImportError> {
    let file: Value = serde_json::from_str(text).map_err(|_| ImportError::NotJson)?;
    let file = file.as_object().ok_or(ImportError::NotSettings)?;
    let format = file.get("format").and_then(Value::as_u64).ok_or(ImportError::NotSettings)?;
    if format == 0 || file.get("app").and_then(Value::as_str) != Some("NectarLink") {
        return Err(ImportError::NotSettings);
    }
    if file.get("device").and_then(Value::as_str) == Some("phone") {
        return Err(ImportError::FromPhone);
    }
    if format > FORMAT {
        return Err(ImportError::Newer);
    }
    let incoming = file.get("settings").and_then(Value::as_object).ok_or(ImportError::NotSettings)?;

    let base = settings_object(current);
    let mut skipped: Vec<(String, Skip)> = Vec::new();
    // From this file and from ones before it. What's known by now isn't kept any longer.
    let mut later = current.import_later.clone();
    later.retain(|key, _| !is_known(key));
    // Each key alone over the current settings first: its type.
    let mut candidates: Vec<(&String, &Value)> = Vec::new();
    for (key, value) in incoming {
        if is_excluded(key) {
            skipped.push((key.clone(), Skip::Excluded));
            continue;
        }
        if !is_exported(key) {
            later.insert(key.clone(), value.clone());
            skipped.push((key.clone(), Skip::Unknown));
            continue;
        }
        let mut trial = base.clone();
        set_key(&mut trial, key, value);
        if read_settings(&trial).is_some() {
            candidates.push((key, value));
        } else {
            skipped.push((key.clone(), Skip::Invalid));
        }
    }
    // Then all of them together, as they'd be kept, since some settings are
    // kept in step with others and the file's values replace the current
    // ones: each must be kept as given and taken by the app as it is. One
    // that isn't is skipped, with the keys coupled to it, until the rest
    // agree.
    let (mut settings, applied) = loop {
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
        let mut wrong: Vec<&str> = candidates
            .iter()
            .filter(|(key, value)| {
                let taken = kept_as_given(value, kept.get(key.as_str()))
                    || (key.as_str() == "railPages" && is_rail_order(value));
                !taken || (CHECKED_KEYS.contains(&key.as_str()) && !app_takes(key, &read))
            })
            .map(|(key, _)| key.as_str())
            .collect();
        // A coupled key skipped already, for its type, counts too.
        for group in COUPLED_KEYS {
            let refused = group.iter().any(|key| {
                wrong.contains(key) || skipped.iter().any(|(k, why)| k == key && *why == Skip::Invalid)
            });
            if refused {
                wrong.extend(group.iter().copied());
            }
        }
        let (fine, off): (Vec<_>, Vec<_>) =
            candidates.iter().partition(|(key, _)| !wrong.contains(&key.as_str()));
        if off.is_empty() {
            let (by_hand, rest): (Vec<_>, Vec<_>) =
                candidates.iter().copied().partition(|(key, _)| opens(key, current, &read));
            if by_hand.is_empty() {
                break (read, candidates);
            }
            skipped.extend(by_hand.iter().map(|(key, _)| ((*key).clone(), Skip::ByHand)));
            candidates = rest;
            continue;
        }
        skipped.extend(off.iter().map(|(key, _)| ((*key).clone(), Skip::Invalid)));
        candidates = fine;
    };
    settings.import_later = within_limits(later);
    for (key, why) in &mut skipped {
        if *why == Skip::Unknown && settings.import_later.contains_key(key.as_str()) {
            *why = Skip::Later;
        }
    }
    let now = settings_object(&settings);
    let changed = applied.iter().filter(|(key, _)| base.get(key.as_str()) != now.get(key.as_str())).count();
    let mut applied: Vec<String> = applied.into_iter().map(|(key, _)| key.clone()).collect();
    applied.sort();
    skipped.sort_by(|a, b| a.0.cmp(&b.0));
    let shortened = shortened(current, &settings);
    Ok(Imported { settings, applied, changed, skipped, shortened })
}

fn is_known(key: &str) -> bool {
    is_exported(key) || is_excluded(key)
}

/// `settings` with what was kept of imported files that this version knows, checked as when
/// a file is imported.
pub(super) fn take_kept(settings: Settings) -> Settings {
    if !settings.import_later.keys().any(|key| is_known(key)) {
        return settings;
    }
    let file =
        serde_json::json!({ "format": FORMAT, "app": "NectarLink", "settings": &settings.import_later });
    match import(&file.to_string(), &settings) {
        Ok(imported) => imported.settings,
        Err(_) => settings,
    }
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
