// SPDX-License-Identifier: GPL-3.0-or-later
//! The desktop app's own preferences (look and behavior), stored as JSON next
//! to the core's data. Device settings live in the core.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "desktop-settings.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Bloom,
    /// Honey on charcoal or wax, with the living comb.
    Hive,
    Glass,
    Graphite,
    /// Windows 11's own look (WinUI 3), with the system accent color.
    Fluent,
}

impl Theme {
    /// The name QML and the settings file use.
    pub fn name(self) -> &'static str {
        match self {
            Theme::Bloom => "bloom",
            Theme::Hive => "hive",
            Theme::Glass => "glass",
            Theme::Graphite => "graphite",
            Theme::Fluent => "fluent",
        }
    }

    /// A theme by name; anything unknown is Bloom, the default.
    pub fn parse(name: &str) -> Theme {
        match name.trim().to_ascii_lowercase().as_str() {
            "hive" => Theme::Hive,
            "graphite" => Theme::Graphite,
            "glass" | "blurry" => Theme::Glass,
            "fluent" => Theme::Fluent,
            _ => Theme::Bloom,
        }
    }
}

impl<'de> Deserialize<'de> for Theme {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Theme::parse(&String::deserialize(deserializer).unwrap_or_default()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    #[default]
    System,
    Light,
    Dark,
}

impl<'de> Deserialize<'de> for ColorMode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer).unwrap_or_default();
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "light" => ColorMode::Light,
            "dark" => ColorMode::Dark,
            _ => ColorMode::System,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RecordingFormat {
    #[default]
    M4a,
    Mp3,
    Wav,
    Flac,
}

impl<'de> Deserialize<'de> for RecordingFormat {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer).unwrap_or_default();
        Ok(RecordingFormat::from_str_lossy(&s))
    }
}

impl RecordingFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            RecordingFormat::M4a => "m4a",
            RecordingFormat::Mp3 => "mp3",
            RecordingFormat::Wav => "wav",
            RecordingFormat::Flac => "flac",
        }
    }

    pub fn from_str_lossy(s: &str) -> RecordingFormat {
        match s.trim().to_ascii_lowercase().as_str() {
            "mp3" => RecordingFormat::Mp3,
            "wav" => RecordingFormat::Wav,
            "flac" => RecordingFormat::Flac,
            _ => RecordingFormat::M4a,
        }
    }
}

/// How the toolbar of mirroring and app windows lays out its buttons (#729).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MirrorToolbarLayout {
    /// Every button in a row along the top or bottom.
    #[default]
    Top,
    /// The buttons down the window's left or right edge.
    Side,
    /// The most used buttons, and the rest behind More.
    Compact,
}

impl MirrorToolbarLayout {
    /// The name QML and the settings file use.
    pub fn name(self) -> &'static str {
        match self {
            MirrorToolbarLayout::Top => "top",
            MirrorToolbarLayout::Side => "side",
            MirrorToolbarLayout::Compact => "compact",
        }
    }

    /// A layout by name; anything unknown is the top bar, as before there was a choice.
    pub fn parse(name: &str) -> MirrorToolbarLayout {
        match name.trim().to_ascii_lowercase().as_str() {
            "side" => MirrorToolbarLayout::Side,
            "compact" => MirrorToolbarLayout::Compact,
            _ => MirrorToolbarLayout::Top,
        }
    }
}

impl<'de> Deserialize<'de> for MirrorToolbarLayout {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(MirrorToolbarLayout::parse(&String::deserialize(deserializer).unwrap_or_default()))
    }
}

pub const DEFAULT_LOCAL_API_PORT: u16 = 53320;
pub const DEFAULT_WINDOW_WIDTH: u32 = 1120;
pub const DEFAULT_WINDOW_HEIGHT: u32 = 740;
/// Broad sanity bounds for persisted window dimensions; the UI minimum size lives in
/// `Theme.layout.minWindow` (`Tokens.qml`) and adapts to the target screen's viewport.
pub const MIN_WINDOW_WIDTH: u32 = 320;
pub const MIN_WINDOW_HEIGHT: u32 = 240;
pub const MAX_WINDOW_WIDTH: u32 = 7680;
pub const MAX_WINDOW_HEIGHT: u32 = 4320;

fn default_local_api_port() -> u16 {
    DEFAULT_LOCAL_API_PORT
}

fn default_window_width() -> u32 {
    DEFAULT_WINDOW_WIDTH
}

fn default_window_height() -> u32 {
    DEFAULT_WINDOW_HEIGHT
}

fn default_history_days() -> u32 {
    1
}

fn default_mirror_fps() -> u32 {
    60
}

fn default_folder_sync_interval_secs() -> u32 {
    crate::folder_sync::DEFAULT_INTERVAL_SECS
}

/// A frame rate the phone is asked for: 30, 60, 90 or 120 (60 otherwise).
pub fn sane_mirror_fps(fps: u32) -> u32 {
    if matches!(fps, 30 | 60 | 90 | 120) { fps } else { 60 }
}

pub fn sane_pc_screen_resolution(resolution: i32) -> i32 {
    if matches!(resolution, 480 | 720 | 1080 | 1440) { resolution } else { 0 }
}

pub fn sane_pc_screen_fps(fps: i32) -> i32 {
    if matches!(fps, 15 | 30 | 60 | 90) { fps } else { 0 }
}

fn default_island_edge() -> String {
    "top".into()
}

/// Which edge of the screen Nectar Island sits on (`top` or `bottom`).
pub fn normalize_island_edge(value: &str) -> String {
    if value == "bottom" { "bottom".into() } else { default_island_edge() }
}

fn default_island_position() -> String {
    "center".into()
}

fn default_island_show() -> String {
    "activity".into()
}

/// When Nectar Island shows (#1310): `always`, even with nothing on;
/// `activity`, while something's on; or `brief`, a few seconds when something
/// starts, with calls shown throughout.
pub fn normalize_island_show(value: &str) -> String {
    match value {
        "always" | "brief" => value.to_owned(),
        _ => default_island_show(),
    }
}

fn default_island_look() -> String {
    "dark".into()
}

/// The keys that type the newest one-time code, until the user picks others.
pub const DEFAULT_TYPE_OTP_HOTKEY: &str = "Ctrl+Alt+O";

/// The Fluent theme's backdrops, as Windows 11 draws them.
pub const FLUENT_BACKDROPS: [&str; 4] = ["mica", "mica_alt", "acrylic", "none"];

fn default_fluent_backdrop() -> String {
    "mica".into()
}

/// One of [`FLUENT_BACKDROPS`]; anything else is Mica.
pub fn normalize_fluent_backdrop(value: &str) -> String {
    if FLUENT_BACKDROPS.contains(&value) { value.into() } else { default_fluent_backdrop() }
}

fn default_edge_drop_side() -> String {
    "right".into()
}

fn normalize_edge_drop_side(side: &str) -> String {
    if side.trim().eq_ignore_ascii_case("left") { "left".into() } else { "right".into() }
}

fn default_true() -> bool {
    true
}

fn default_close_to_tray() -> bool {
    true
}

/// The menu bar's icons are one colour, black or white; the others keep the
/// coloured tile unless asked.
fn default_tray_one_colour() -> bool {
    cfg!(target_os = "macos")
}

/// Declares a tray action setting: its choices as saved in settings.json (the first
/// is the default, which keeps how the tray behaved before #657), a parser that
/// falls back to the default, and the live value the tray reads (the runtime
/// settings' field named like the getter).
macro_rules! tray_action {
    ($(#[$doc:meta])* $name:ident, $get:ident, $set:ident, $default:ident, $normalize:ident,
     [$($variant:ident = $key:literal),+ $(,)?]) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(u8)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            const ALL: &[Self] = &[$(Self::$variant),+];

            fn key(self) -> &'static str {
                match self {
                    $(Self::$variant => $key),+
                }
            }

            fn parse(value: &str) -> Self {
                let value = value.trim();
                Self::ALL.iter().copied().find(|a| a.key().eq_ignore_ascii_case(value)).unwrap_or(Self::ALL[0])
            }
        }

        fn $default() -> String {
            $name::ALL[0].key().to_owned()
        }

        pub fn $normalize(value: &str) -> String {
            $name::parse(value).key().to_owned()
        }

        pub fn $get() -> $name {
            read_runtime(|s| $name::parse(&s.$get))
        }

        fn $set(value: &str) -> $name {
            let action = $name::parse(value);
            change_runtime(|s| s.$get = action.key().to_owned());
            action
        }
    };
}

/// What a click on the tray icon can do (#657, #914), as saved in settings.json.
/// Left-click, double-click, middle-click and middle double-click each pick one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TrayClickAction {
    /// Open the main window.
    Open,
    /// Show the main window, or hide it when it's showing (#992).
    ToggleWindow,
    /// Open the main window with the Command palette (#992).
    CommandPalette,
    /// Show or hide the Now playing flyout (#827).
    Flyout,
    /// Show or hide the File Shelf.
    Shelf,
    /// Open NectarLink with the Send files picker.
    SendFiles,
    /// Show the phone's screen.
    Mirror,
    /// The tray icon's menu, as a right-click shows it. Windows only.
    Menu,
    /// Play or pause what's playing.
    PlayPause,
    /// The previous track of what's playing (#1100).
    Previous,
    /// The next track of what's playing (#1100).
    Next,
    /// Bring up the app that's playing: a player on this PC opens or comes to
    /// the front where the system allows it; otherwise Now playing opens (#1100).
    PlayerApp,
    /// Open the main window on one of its pages (#992).
    PageMessages,
    PageCalls,
    PageNotifications,
    PagePhotos,
    PageApps,
    PageDeck,
    None,
}

impl TrayClickAction {
    const ALL: &[Self] = &[
        Self::Open,
        Self::ToggleWindow,
        Self::CommandPalette,
        Self::Flyout,
        Self::Shelf,
        Self::SendFiles,
        Self::Mirror,
        Self::Menu,
        Self::PlayPause,
        Self::Previous,
        Self::Next,
        Self::PlayerApp,
        Self::PageMessages,
        Self::PageCalls,
        Self::PageNotifications,
        Self::PagePhotos,
        Self::PageApps,
        Self::PageDeck,
        Self::None,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::ToggleWindow => "toggle_window",
            Self::CommandPalette => "command_palette",
            Self::Flyout => "flyout",
            Self::Shelf => "shelf",
            Self::SendFiles => "send_files",
            Self::Mirror => "mirror",
            Self::Menu => "menu",
            Self::PlayPause => "play_pause",
            Self::Previous => "previous",
            Self::Next => "next",
            Self::PlayerApp => "player_app",
            Self::PageMessages => "page:messages",
            Self::PageCalls => "page:calls",
            Self::PageNotifications => "page:notifications",
            Self::PagePhotos => "page:photos",
            Self::PageApps => "page:apps",
            Self::PageDeck => "page:deck",
            Self::None => "none",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        Self::ALL.iter().copied().find(|a| a.key().eq_ignore_ascii_case(value))
    }

    /// The main window's page this action opens, as `AppController.currentPage` names it.
    pub fn page(self) -> Option<&'static str> {
        match self {
            Self::PageMessages => Some("messages"),
            Self::PageCalls => Some("calls"),
            Self::PageNotifications => Some("notifications"),
            Self::PagePhotos => Some("photos"),
            Self::PageApps => Some("apps"),
            Self::PageDeck => Some("deck"),
            _ => None,
        }
    }
}

/// Declares one tray click setting: its default (what that click did before
/// #914), a parser that falls back to it, and the live value the tray reads
/// (the runtime settings' field named like the getter).
macro_rules! tray_click {
    ($(#[$doc:meta])* $get:ident, $set:ident, $default:ident, $normalize:ident, $fallback:expr) => {
        fn $default() -> String {
            $fallback.key().to_owned()
        }

        pub fn $normalize(value: &str) -> String {
            TrayClickAction::parse(value).unwrap_or($fallback).key().to_owned()
        }

        $(#[$doc])*
        #[cfg_attr(target_os = "macos", allow(dead_code))]
        pub fn $get() -> TrayClickAction {
            read_runtime(|s| TrayClickAction::parse(&s.$get)).unwrap_or($fallback)
        }

        pub fn $set(value: &str) {
            let action = TrayClickAction::parse(value).unwrap_or($fallback);
            change_runtime(|s| s.$get = action.key().to_owned());
        }
    };
}

tray_click!(
    /// What a left-click on the tray icon does.
    tray_left_click,
    set_tray_left_click,
    default_tray_left_click,
    normalize_tray_left_click,
    TrayClickAction::Open
);
tray_click!(
    /// What a double-click on the tray icon does.
    tray_double_click,
    set_tray_double_click,
    default_tray_double_click,
    normalize_tray_double_click,
    TrayClickAction::Open
);
tray_click!(
    /// What a middle-click on the tray icon does.
    tray_middle_click,
    set_tray_middle_click,
    default_tray_middle_click,
    normalize_tray_middle_click,
    TrayClickAction::None
);
tray_click!(
    /// What a middle double-click on the tray icon does. Nothing by default,
    /// which keeps a middle-click from waiting to see if a second follows.
    tray_middle_double_click,
    set_tray_middle_double_click,
    default_tray_middle_double_click,
    normalize_tray_middle_double_click,
    TrayClickAction::None
);

tray_click!(
    /// What a left-click on the media tray icon does (#1100).
    media_tray_left_click,
    set_media_tray_left_click,
    default_media_tray_left_click,
    normalize_media_tray_left_click,
    TrayClickAction::PlayPause
);
tray_click!(
    /// What a double-click on the media tray icon does. The same as its click,
    /// so one click never waits for a second.
    media_tray_double_click,
    set_media_tray_double_click,
    default_media_tray_double_click,
    normalize_media_tray_double_click,
    TrayClickAction::PlayPause
);
tray_click!(
    /// What a middle-click on the media tray icon does.
    media_tray_middle_click,
    set_media_tray_middle_click,
    default_media_tray_middle_click,
    normalize_media_tray_middle_click,
    TrayClickAction::Next
);
tray_click!(
    /// What a middle double-click on the media tray icon does: the previous
    /// track (#1100), so a middle-click waits a moment before it skips ahead.
    media_tray_middle_double_click,
    set_media_tray_middle_double_click,
    default_media_tray_middle_double_click,
    normalize_media_tray_middle_double_click,
    TrayClickAction::Previous
);

/// The double-click setting for a settings file from before it existed: a
/// double-click opened NectarLink when a left-click did, and added nothing
/// when a left-click showed Now playing. "none" keeps that, and keeps one
/// click on the flyout from waiting to see if a second follows.
fn legacy_tray_double_click(left: &str) -> String {
    if TrayClickAction::parse(left) == Some(TrayClickAction::Flyout) {
        TrayClickAction::None.key().to_owned()
    } else {
        default_tray_double_click()
    }
}

/// What media playing on this PC does while a phone call rings or goes on
/// (#1090), as saved in settings.json.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CallMedia {
    /// Paused, and played again when the call ends.
    Pause,
    /// This PC's volume goes down, and back to where it was when the call ends.
    Lower,
    /// Left alone.
    Nothing,
}

impl CallMedia {
    pub const ALL: &[Self] = &[Self::Pause, Self::Lower, Self::Nothing];

    pub fn key(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Lower => "lower",
            Self::Nothing => "nothing",
        }
    }

    /// The saved value, or Pause (what calls did before #1090) for anything else.
    pub fn parse(value: &str) -> Self {
        Self::parse_or(value, Self::Pause)
    }

    pub fn parse_or(value: &str, fallback: Self) -> Self {
        Self::ALL.iter().copied().find(|m| m.key().eq_ignore_ascii_case(value.trim())).unwrap_or(fallback)
    }
}

pub fn normalize_notification_media(value: &str) -> String {
    CallMedia::parse_or(value, CallMedia::Nothing).key().to_owned()
}

pub fn normalize_call_media(value: &str) -> String {
    CallMedia::parse(value).key().to_owned()
}
tray_action!(
    /// What scrolling over the tray icon does.
    TrayWheelAction,
    tray_wheel,
    store_tray_wheel,
    default_tray_wheel,
    normalize_tray_wheel,
    [None = "none", Volume = "volume"]
);
tray_action!(
    /// What resting the pointer on the tray icon does.
    TrayHoverAction,
    tray_hover,
    store_tray_hover,
    default_tray_hover,
    normalize_tray_hover,
    [Off = "off", Flyout = "flyout"]
);

pub fn set_tray_wheel(action: &str) {
    let on = store_tray_wheel(action) == TrayWheelAction::Volume;
    crate::platform::tray::set_wheel_enabled(on);
}

pub fn set_tray_hover(action: &str) {
    let on = store_tray_hover(action) == TrayHoverAction::Flyout;
    crate::platform::tray::set_hover_flyout(on);
}

/// What resting the pointer on the media tray icon does (#1241): the main
/// icon's choices, with Now playing by default, as it did before it had a
/// setting (#1067). Kept apart from the main icon's, which is off by default.
fn parse_media_tray_hover(value: &str) -> TrayHoverAction {
    let value = value.trim();
    TrayHoverAction::ALL
        .iter()
        .copied()
        .find(|a| a.key().eq_ignore_ascii_case(value))
        .unwrap_or(TrayHoverAction::Flyout)
}

fn default_media_tray_hover() -> String {
    TrayHoverAction::Flyout.key().to_owned()
}

pub fn normalize_media_tray_hover(value: &str) -> String {
    parse_media_tray_hover(value).key().to_owned()
}

/// What resting the pointer on the media tray icon does now.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub fn media_tray_hover() -> TrayHoverAction {
    read_runtime(|s| parse_media_tray_hover(&s.media_tray_hover))
}

/// Sets what resting the pointer on the media tray icon does; the icon
/// follows at once.
pub fn set_media_tray_hover(action: &str) {
    let action = parse_media_tray_hover(action);
    let was = change_runtime(|s| std::mem::replace(&mut s.media_tray_hover, action.key().to_owned()));
    if parse_media_tray_hover(&was) != action {
        crate::bridge::app::media_tray_settings_changed();
    }
}

/// Whether the media tray icon (#911) is on.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn media_tray() -> bool {
    read_runtime(|s| s.media_tray)
}

/// Whether the media tray icon stays when nothing plays.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn media_tray_keep() -> bool {
    read_runtime(|s| s.media_tray_keep)
}

/// Turns the media tray icon on or off, and whether it stays when nothing
/// plays; the icon follows at once.
pub fn set_media_tray(on: bool, keep: bool) {
    let was = change_runtime(|s| {
        (std::mem::replace(&mut s.media_tray, on), std::mem::replace(&mut s.media_tray_keep, keep))
    });
    if was != (on, keep) {
        crate::bridge::app::media_tray_settings_changed();
    }
}

fn default_webcam_camera() -> String {
    "back".to_owned()
}

fn default_webcam_source() -> String {
    "camera".to_owned()
}

/// The player buttons' order: "alphabetical", "custom", or "auto" for anything else.
pub fn normalize_media_player_order(order: &str) -> String {
    match order {
        "alphabetical" | "custom" => order,
        _ => "auto",
    }
    .to_owned()
}

/// Players remembered in a custom order at most.
pub const MAX_ORDERED_PLAYERS: usize = 32;

/// A custom player order, tidied: no blank or overlong IDs, each once, at
/// most [`MAX_ORDERED_PLAYERS`].
pub fn normalize_player_ids(ids: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        if id.trim().is_empty() || id.len() > 512 || out.contains(&id) {
            continue;
        }
        out.push(id);
        if out.len() == MAX_ORDERED_PLAYERS {
            break;
        }
    }
    out
}

/// Now playing's view: "list", or "player" for anything else.
pub fn normalize_media_view(view: &str) -> String {
    if view == "list" { "list" } else { "player" }.to_owned()
}

/// Now playing's default layout (#1106): "compact", "controls" (5 transport
/// buttons + progress bar, no volume slider), or "full" (with volume bar).
pub fn normalize_media_layout(layout: &str) -> String {
    match layout {
        "controls" | "full" => layout.to_owned(),
        _ => "compact".to_owned(),
    }
}

fn default_media_layout() -> String {
    "compact".into()
}

fn normalize_webcam_camera(cam: &str) -> String {
    if cam.trim().eq_ignore_ascii_case("front") { "front".to_owned() } else { "back".to_owned() }
}

pub fn normalize_webcam_source(src: &str) -> String {
    match src.trim().to_ascii_lowercase().as_str() {
        "screen" | "phone_screen" => "screen".to_owned(),
        "file" | "video_file" if cfg!(windows) => "file".to_owned(),
        "pc_window" => "pc_window".to_owned(),
        _ => "camera".to_owned(),
    }
}

/// Most apps kept out of clipboard history (#1279).
pub const MAX_CLIPBOARD_EXCLUDED_APPS: usize = 64;

/// How an app on the clipboard exclusion list is handled (#1279).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardAppExclusion {
    /// Kept out of clipboard history and never synced to other devices.
    Excluded,
    /// Kept out of clipboard history, while its latest copy still syncs.
    HistoryOnly,
}

impl ClipboardAppExclusion {
    pub fn as_str(self) -> &'static str {
        match self {
            ClipboardAppExclusion::Excluded => "excluded",
            ClipboardAppExclusion::HistoryOnly => "history_only",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "history_only" | "history-only" | "historyonly" => ClipboardAppExclusion::HistoryOnly,
            _ => ClipboardAppExclusion::Excluded,
        }
    }
}

/// Decision for a copied clipboard item (#1279).
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardPolicy {
    /// Marked sensitive / private by a password manager or OS hint. Takes
    /// precedence over a history-only rule; only full exclusion is stricter.
    Private,
    /// App is fully excluded: neither recorded in history nor synced.
    Excluded,
    /// App is history-only excluded: synced live, never recorded in history.
    SyncWithoutHistory,
    /// Normal clipboard item: synced and recorded in history as usual.
    Allow,
}

/// Held while settings are written, and while they're read for a change.
static SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The settings this process runs with, and the ones saved on disk.
///
/// `runtime` holds the value each part of the app reads through this
/// module's functions (the tray's clicks, the clipboard lists, the window's
/// place and the rest). It changes only through their setters, as each value
/// did when it had a static of its own: saving the file never changes it, as
/// some of them are only taken up at the next start (USB debugging). Fields
/// without such a function aren't kept up to date here and are never read.
///
/// `saved` is the settings file in `dir` as this process last read or wrote
/// it: read once, by the first reader at startup (see [`saved`]), and
/// replaced by every save to `dir` that goes through this module.
///
/// Every save to `dir` happens under [`SAVE_LOCK`], so saves are one at a
/// time, in order: [`Settings::update`] on the caller's thread, and the
/// changes handed to the store ([`save_changes`], [`save_in_background`])
/// on one writer thread. Each reads the file, makes its changes on it and
/// writes it whole (temp file, flush, rename), so a change made by hand or
/// by another writer in between is kept.
struct SettingsStore {
    runtime: std::sync::RwLock<Settings>,
    /// Moves whenever either clipboard exclusion list changes.
    clipboard_excluded_gen: std::sync::atomic::AtomicU64,
    /// The data folder `saved` comes from, set by the first read.
    dir: std::sync::OnceLock<PathBuf>,
    saved: std::sync::RwLock<Option<std::sync::Arc<Settings>>>,
    /// Changes the writer thread still has to save.
    writer: std::sync::Mutex<Writer>,
    /// Wakes the writer thread, and whoever waits in [`flush`].
    writer_wake: std::sync::Condvar,
    /// How many times `saved` was read from disk: once.
    startup_reads: std::sync::atomic::AtomicU32,
    /// How many times the file was read to save a change on it.
    merge_reads: std::sync::atomic::AtomicU32,
    /// How many times the file was written.
    writes: std::sync::atomic::AtomicU32,
    /// Called at the points of a save a test stops it at.
    #[cfg(test)]
    pause: std::sync::Mutex<Option<PauseHook>>,
}

impl SettingsStore {
    /// Every runtime value at its default, as before anything is applied,
    /// and nothing read yet.
    fn new() -> Self {
        SettingsStore {
            runtime: std::sync::RwLock::new(Settings::default()),
            clipboard_excluded_gen: std::sync::atomic::AtomicU64::new(0),
            dir: std::sync::OnceLock::new(),
            saved: std::sync::RwLock::new(None),
            writer: std::sync::Mutex::new(Writer::default()),
            writer_wake: std::sync::Condvar::new(),
            startup_reads: std::sync::atomic::AtomicU32::new(0),
            merge_reads: std::sync::atomic::AtomicU32::new(0),
            writes: std::sync::atomic::AtomicU32::new(0),
            #[cfg(test)]
            pause: std::sync::Mutex::new(None),
        }
    }

    /// Whether `dir` is the data folder this store keeps the saved settings of.
    fn keeps(&self, dir: &Path) -> bool {
        self.dir.get().is_some_and(|kept| kept == dir)
    }

    /// The saved settings, when `dir` is the folder this store keeps.
    fn saved_in(&self, dir: &Path) -> Option<std::sync::Arc<Settings>> {
        if !self.keeps(dir) {
            return None;
        }
        self.saved.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// See [`saved`].
    fn saved(&self, dir: &Path) -> std::sync::Arc<Settings> {
        if let Some(saved) = self.saved_in(dir) {
            return saved;
        }
        // Under the save lock, so a save can't land between the read and
        // keeping it: it's in what's read, or it comes after and replaces it.
        let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(saved) = self.saved_in(dir) {
            return saved;
        }
        let loaded = std::sync::Arc::new(Settings::load(dir));
        if self.dir.get().is_none() {
            self.startup_reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            *self.saved.write().unwrap_or_else(|e| e.into_inner()) = Some(loaded.clone());
            // Set last: a reader that sees the folder finds the settings.
            let _ = self.dir.set(dir.to_path_buf());
        }
        loaded
    }

    /// Keeps `settings` as what's saved in `dir`, after they were written
    /// there (or found there unchanged). Called under the save lock.
    fn note_saved(&self, dir: &Path, settings: &Settings) {
        if self.keeps(dir) {
            *self.saved.write().unwrap_or_else(|e| e.into_inner()) =
                Some(std::sync::Arc::new(settings.clone()));
        }
    }

    /// The saved settings as last read or written, or the defaults before
    /// the first read.
    fn last_saved(&self) -> Settings {
        self.saved.read().unwrap_or_else(|e| e.into_inner()).as_deref().cloned().unwrap_or_default()
    }

    /// What a change to the file in `dir` (the folder this store keeps) is
    /// made on, and what the file is taken to hold now, so a change that
    /// leaves it as it is isn't written. Normally both are the file as it
    /// is, so a change made there by hand is kept. A file that's gone, can't
    /// be read or isn't settings gets the settings this process last read
    /// or wrote back, not the defaults. Called under the save lock.
    fn read_for_change(&self, dir: &Path) -> (Settings, Option<Settings>) {
        self.merge_reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match Settings::read_disk(dir) {
            OnDisk::Read(settings) => ((*settings).clone(), Some(*settings)),
            // Read as the defaults, so a change that leaves them makes no file.
            OnDisk::Missing => (self.last_saved(), Some(Settings::default())),
            OnDisk::Unreadable(e) => {
                tracing::warn!(error = %e, "can't read settings; saving the ones read before");
                (self.last_saved(), None)
            }
            OnDisk::Corrupt(e) => {
                tracing::warn!(error = %e, "settings file is corrupt and set aside; saving the ones read before");
                (self.last_saved(), None)
            }
        }
    }

    /// Makes `pending`, then `change`, on the file in `dir` (the folder this
    /// store keeps), writes it if that changed it, and keeps the result as
    /// what's saved. Called under the save lock.
    fn commit_locked(
        &self,
        dir: &Path,
        pending: &Patch,
        change: impl FnOnce(&mut Settings),
    ) -> std::io::Result<()> {
        let (base, on_disk) = self.read_for_change(dir);
        let mut settings = match pending.apply(&base) {
            Ok(settings) => settings,
            Err(e) => {
                // Only a value this build can't read back does this, and
                // trying again wouldn't change that.
                tracing::error!(error = %e, "can't make the settings changes; they're dropped");
                base
            }
        };
        change(&mut settings);
        if on_disk.as_ref() != Some(&settings) {
            settings.save_locked(dir)?;
            self.writes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        // What's saved and the changes in flight change together, under the
        // writer's lock: what's planned is never the new file with the older
        // changes it was made from on top again.
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        self.note_saved(dir, &settings);
        writer.in_flight = Patch::default();
        Ok(())
    }

    /// Takes the changes waiting for the writer, to save them now, and
    /// whether the after-save callback follows them.
    fn take_pending(&self) -> (Patch, bool) {
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        writer.busy = true;
        writer.in_flight = writer.pending.clone();
        (std::mem::take(&mut writer.pending), std::mem::take(&mut writer.notify))
    }

    /// The settings as they'll be once everything handed to the writer is
    /// saved. Called with the writer's lock.
    fn planned(&self, writer: &Writer) -> Settings {
        let saved = self.last_saved();
        let waiting = writer.in_flight.clone().then(writer.pending.clone());
        waiting.apply(&saved).unwrap_or(saved)
    }

    /// After changes taken with [`Self::take_pending`] were saved, or failed
    /// to: saved, the callback that follows them is due; failed, they wait
    /// again, before any handed over since, and are tried again later.
    /// Called under the save lock, by the save that took them: the changes
    /// in flight and the busy mark are only ever another save's after it.
    fn finish(self: &std::sync::Arc<Self>, pending: Patch, notify: bool, saved: bool) {
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        writer.busy = false;
        writer.in_flight = Patch::default();
        if saved {
            writer.retry_at = None;
            writer.retry_wait = std::time::Duration::ZERO;
            writer.after_save_due |= notify;
        } else if !pending.is_empty() {
            writer.pending = pending.then(std::mem::take(&mut writer.pending));
            writer.notify |= notify;
            writer.retry_wait = if writer.retry_wait.is_zero() {
                RETRY_FIRST
            } else {
                (writer.retry_wait * 2).min(RETRY_MOST)
            };
            writer.retry_at = Some(std::time::Instant::now() + writer.retry_wait);
        }
        if writer.after_save_due || !writer.pending.is_empty() {
            self.wake(writer);
        } else {
            drop(writer);
            self.writer_wake.notify_all();
        }
    }

    /// Saves what's waiting for the writer, under the save lock.
    fn write_pending(self: &std::sync::Arc<Self>) {
        let Some(dir) = self.dir.get() else {
            // Only a store that keeps a folder is handed changes.
            tracing::error!("settings changes with no folder to save them in; dropped");
            let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
            writer.pending = Patch::default();
            writer.notify = false;
            return;
        };
        let guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (pending, notify) = self.take_pending();
        let result = if pending.is_empty() {
            Ok(())
        } else {
            #[cfg(test)]
            self.pause_at(Pause::WriterTookChanges);
            self.commit_locked(dir, &pending, |_| {})
        };
        if let Err(e) = &result {
            tracing::warn!(error = %e, "can't save settings; trying again");
        }
        self.finish(pending, notify, result.is_ok());
        drop(guard);
    }

    /// Runs the after-save callback while it's due, on this thread. It's
    /// marked running until it returns, so [`Self::flush`] waits for it; when
    /// it's already running elsewhere, that run calls it again once done.
    fn run_after_save(&self) {
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        if writer.after_save_running {
            return;
        }
        while std::mem::take(&mut writer.after_save_due) {
            let hook = writer.after_save;
            writer.after_save_running = true;
            drop(writer);
            if let Some(hook) = hook {
                hook();
            }
            writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
            writer.after_save_running = false;
        }
        drop(writer);
        self.writer_wake.notify_all();
    }

    /// Makes sure the writer thread runs and sees what changed. False when
    /// no thread could be started.
    fn wake(self: &std::sync::Arc<Self>, mut writer: std::sync::MutexGuard<'_, Writer>) -> bool {
        if !writer.running {
            writer.running = true;
            let store = std::sync::Arc::clone(self);
            let started =
                std::thread::Builder::new().name("save-settings".into()).spawn(move || store.run_writer());
            if let Err(e) = started {
                writer.running = false;
                drop(writer);
                tracing::warn!(error = %e, "can't start the settings writer");
                return false;
            }
        }
        drop(writer);
        self.writer_wake.notify_all();
        true
    }

    /// Hands `patch` to the writer. With `after_save`, that runs once it's on disk.
    fn submit(self: &std::sync::Arc<Self>, patch: Patch, after_save: Option<fn()>) {
        if patch.is_empty() {
            return;
        }
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        writer.pending = std::mem::take(&mut writer.pending).then(patch);
        if let Some(hook) = after_save {
            writer.after_save = Some(hook);
            writer.notify = true;
        }
        self.start_writing(writer);
    }

    /// Wakes the writer for what was just handed to it; without a thread,
    /// saves it here: better a moment on this thread than a lost change.
    fn start_writing(self: &std::sync::Arc<Self>, writer: std::sync::MutexGuard<'_, Writer>) {
        if !self.wake(writer) {
            self.write_pending();
            self.run_after_save();
        }
    }

    /// The writer thread: saves what's handed to it, a failed save again
    /// after a wait, and runs the after-save callback. It ends after
    /// [`WRITER_IDLE`] with nothing to do; the next change starts another.
    fn run_writer(self: std::sync::Arc<Self>) {
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if writer.after_save_due && !writer.after_save_running {
                drop(writer);
                self.run_after_save();
                writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
                continue;
            }
            if !writer.pending.is_empty() {
                let wait = writer
                    .retry_at
                    .map(|at| at.saturating_duration_since(std::time::Instant::now()))
                    .filter(|wait| !wait.is_zero());
                if let Some(wait) = wait {
                    writer = self.writer_wake.wait_timeout(writer, wait).unwrap_or_else(|e| e.into_inner()).0;
                } else {
                    drop(writer);
                    self.write_pending();
                    writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
                }
                continue;
            }
            let (guard, waited) =
                self.writer_wake.wait_timeout(writer, WRITER_IDLE).unwrap_or_else(|e| e.into_inner());
            writer = guard;
            if waited.timed_out()
                && writer.pending.is_empty()
                && !writer.after_save_due
                && !writer.after_save_running
            {
                writer.running = false;
                return;
            }
        }
    }

    /// See [`flush`].
    fn flush(self: &std::sync::Arc<Self>, timeout: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        // A save that failed is tried again now, not after its wait.
        writer.retry_at = None;
        let mut tried_here = false;
        loop {
            if writer.pending.is_empty()
                && !writer.busy
                && !writer.after_save_due
                && !writer.after_save_running
            {
                return true;
            }
            let now = std::time::Instant::now();
            if now >= deadline {
                return false;
            }
            if !writer.running && !tried_here {
                tried_here = true;
                self.start_writing(writer);
                writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
                continue;
            }
            self.writer_wake.notify_all();
            writer =
                self.writer_wake.wait_timeout(writer, deadline - now).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

/// The points of a save a test can stop it at.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pause {
    /// A direct update has saved its file; what it took from the writer
    /// isn't marked done yet.
    UpdateSaved,
    /// The writer thread took the changes waiting for it and is about to
    /// save them.
    WriterTookChanges,
}

#[cfg(test)]
type PauseHook = std::sync::Arc<dyn Fn(Pause) + Send + Sync>;

#[cfg(test)]
impl SettingsStore {
    fn pause_at(&self, at: Pause) {
        let hook = self.pause.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(hook) = hook {
            hook(at);
        }
    }
}

/// How long the writer thread waits for more to save before it ends.
const WRITER_IDLE: std::time::Duration = std::time::Duration::from_secs(10);
/// The wait before a failed save is tried again, doubled after each
/// failure in a row up to [`RETRY_MOST`].
const RETRY_FIRST: std::time::Duration = std::time::Duration::from_millis(500);
const RETRY_MOST: std::time::Duration = std::time::Duration::from_secs(30);

/// What waits for the writer thread.
#[derive(Default)]
struct Writer {
    /// Changes not on disk yet, made on the file in this order. A key
    /// changed again holds its newest value, so a burst of changes is one
    /// save, and what waits never outgrows the settings' keys.
    pending: Patch,
    /// Whether `after_save` runs once `pending` is on disk.
    notify: bool,
    /// Runs on the writer thread after the Settings page's changes are on
    /// disk: the local API and agents follow what was saved.
    after_save: Option<fn()>,
    /// The changes `after_save` follows are on disk; it hasn't run yet.
    after_save_due: bool,
    /// `after_save` is running and hasn't returned yet.
    after_save_running: bool,
    /// A save is being written, with these changes (kept in `saved` once
    /// it's done).
    busy: bool,
    in_flight: Patch,
    /// The writer thread is running.
    running: bool,
    /// After a failed save: when it's tried again, and the wait before that.
    retry_at: Option<std::time::Instant>,
    retry_wait: std::time::Duration,
}

/// Changes to [`Settings`] by their key in the settings file: each changed
/// key's new value, or `None` for a key the file now leaves out. Saving
/// changes rather than whole settings keeps what others saved meanwhile.
#[derive(Debug, Clone, Default, PartialEq)]
struct Patch(pub(in crate::settings) std::collections::BTreeMap<String, Option<serde_json::Value>>);

impl Patch {
    /// The keys whose value differs between `base` and `new`.
    fn between(base: &Settings, new: &Settings) -> serde_json::Result<Patch> {
        let base = settings_object(base)?;
        let new = settings_object(new)?;
        let mut changes = std::collections::BTreeMap::new();
        for (key, value) in &new {
            if base.get(key) != Some(value) {
                changes.insert(key.clone(), Some(value.clone()));
            }
        }
        for key in base.keys() {
            if !new.contains_key(key) {
                changes.insert(key.clone(), None);
            }
        }
        Ok(Patch(changes))
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// These changes, then `later`'s: for a key both change, `later`'s value.
    fn then(mut self, later: Patch) -> Patch {
        self.0.extend(later.0);
        self
    }

    /// `onto` with these changes made.
    fn apply(&self, onto: &Settings) -> serde_json::Result<Settings> {
        if self.is_empty() {
            return Ok(onto.clone());
        }
        let mut object = settings_object(onto)?;
        for (key, value) in &self.0 {
            match value {
                Some(value) => {
                    object.insert(key.clone(), value.clone());
                }
                None => {
                    object.remove(key);
                }
            }
        }
        serde_json::from_value(serde_json::Value::Object(object))
    }
}

/// `settings` as the settings file holds them.
fn settings_object(settings: &Settings) -> serde_json::Result<serde_json::Map<String, serde_json::Value>> {
    match serde_json::to_value(settings)? {
        serde_json::Value::Object(object) => Ok(object),
        _ => Err(<serde_json::Error as serde::ser::Error>::custom("settings aren't a JSON object")),
    }
}

/// The store this thread uses, to hand to the writer thread.
fn current_store() -> std::sync::Arc<SettingsStore> {
    #[cfg(test)]
    if let Some(store) = SCOPED_STORE.with(|scoped| scoped.borrow().clone()) {
        return store;
    }
    std::sync::Arc::clone(&STORE)
}

/// Saves the Settings page's changes in the background: the fields that
/// differ between `settings` and `base`, what the page handed over last
/// (`None` before its first save: what's saved). Only changes are saved,
/// so a field another part of the app saved meanwhile, which the page
/// still shows as before, keeps the newer value. Changes handed over in
/// quick succession are saved together. `after_save` runs on the writer
/// thread once they're on disk.
pub fn save_changes(dir: &Path, base: Option<&Settings>, settings: &Settings, after_save: fn()) {
    let store = current_store();
    if !store.keeps(dir) {
        // Not the folder whose settings this process keeps: written whole, here.
        match Settings::update(dir, |saved| *saved = settings.clone()) {
            Ok(()) => after_save(),
            Err(e) => tracing::warn!(error = %e, "can't save preferences"),
        }
        return;
    }
    let base = match base {
        Some(base) => base.clone(),
        None => store.planned(&store.writer.lock().unwrap_or_else(|e| e.into_inner())),
    };
    match Patch::between(&base, settings) {
        Ok(patch) => store.submit(patch, Some(after_save)),
        Err(e) => {
            // Never with fields this build saves; then the whole settings, as before.
            tracing::error!(error = %e, "can't tell what changed in the preferences; saving them whole");
            match Settings::update(dir, |saved| *saved = settings.clone()) {
                Ok(()) => after_save(),
                Err(e) => tracing::warn!(error = %e, "can't save preferences"),
            }
        }
    }
}

/// Saves one change in the background, after every change handed over
/// before it. `change` is made on the settings as they'll be once those are
/// saved, under the writer's lock, so it must not call back into this module.
// The app's single values are saved with `save_value_in_background` now;
// this stays for a change that may leave the settings as planned.
#[cfg_attr(not(test), allow(dead_code))]
pub fn save_in_background(dir: &Path, change: impl FnOnce(&mut Settings)) {
    queue_change(dir, None, change);
}

/// Saves the value `change` sets for `key` (as the settings file names it)
/// in the background, in order as [`save_in_background`] does, even when
/// it's the value already planned: the file may hold another, edited there
/// meanwhile, and this one is meant.
fn save_value_in_background(dir: &Path, key: &str, change: impl FnOnce(&mut Settings)) {
    queue_change(dir, Some(key), change);
}

/// See [`save_in_background`]; with `key`, that key's value is saved
/// whether it changed or not.
fn queue_change(dir: &Path, key: Option<&str>, change: impl FnOnce(&mut Settings)) {
    let store = current_store();
    if !store.keeps(dir) {
        if let Err(e) = Settings::update(dir, change) {
            tracing::warn!(error = %e, "can't save settings");
        }
        return;
    }
    let mut writer = store.writer.lock().unwrap_or_else(|e| e.into_inner());
    let base = store.planned(&writer);
    let mut changed = base.clone();
    change(&mut changed);
    let patch = Patch::between(&base, &changed).and_then(|mut patch| {
        if let Some(key) = key {
            patch.0.insert(key.to_owned(), settings_object(&changed)?.remove(key));
        }
        Ok(patch)
    });
    match patch {
        Ok(patch) if patch.is_empty() => {}
        Ok(patch) => {
            writer.pending = std::mem::take(&mut writer.pending).then(patch);
            store.start_writing(writer);
        }
        Err(e) => tracing::error!(error = %e, "can't tell what changed in the settings; not saved"),
    }
}

/// Waits until the changes handed to the writer are on disk and their
/// callback has run, or `timeout` passes; whether they are. A save that
/// failed is tried again at once. For quitting.
pub fn flush(timeout: std::time::Duration) -> bool {
    current_store().flush(timeout)
}

/// The settings saved in `dir`, shared by everything that reads them at
/// startup: logging, the privacy cleanup before the core starts, the core's
/// configuration, the runtime values and the Settings page. The file is
/// read the first time they're asked for; after that this is what this
/// process last read or wrote there, with every save through this module
/// in it. A change made to the file by hand meanwhile is picked up by the
/// next [`Settings::update`], which reads the file, and by
/// [`Settings::load`], which always does.
///
/// Must not be called while a change is being saved (from inside an
/// update's closure): it takes the save lock.
pub fn saved(dir: &Path) -> std::sync::Arc<Settings> {
    with_store(|store| store.saved(dir))
}

/// The app's settings store.
static STORE: std::sync::LazyLock<std::sync::Arc<SettingsStore>> =
    std::sync::LazyLock::new(|| std::sync::Arc::new(SettingsStore::new()));

#[cfg(test)]
thread_local! {
    /// A test's own store, while its [`ScopedStore`] lives.
    static SCOPED_STORE: std::cell::RefCell<Option<std::sync::Arc<SettingsStore>>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs `f` with the store this thread uses: the app's, or in a test that
/// asked for one, its own.
fn with_store<R>(f: impl FnOnce(&SettingsStore) -> R) -> R {
    #[cfg(test)]
    if let Some(store) = SCOPED_STORE.with(|scoped| scoped.borrow().clone()) {
        return f(&store);
    }
    let store: &SettingsStore = &STORE;
    f(store)
}

/// Reads the runtime settings. `read` runs under the store's lock, so it
/// must not call back into this module.
fn read_runtime<R>(read: impl FnOnce(&Settings) -> R) -> R {
    with_store(|store| read(&store.runtime.read().unwrap_or_else(|e| e.into_inner())))
}

/// Changes the runtime settings. `change` runs under the store's lock, so
/// it must not call back into this module; side effects come after it.
fn change_runtime<R>(change: impl FnOnce(&mut Settings) -> R) -> R {
    with_store(|store| change(&mut store.runtime.write().unwrap_or_else(|e| e.into_inner())))
}

/// A store of its own for the test thread that holds it, so tests that set
/// runtime values never see each other's. The thread goes back to the
/// store it had when this drops.
#[cfg(test)]
struct ScopedStore {
    previous: Option<std::sync::Arc<SettingsStore>>,
}

#[cfg(test)]
impl ScopedStore {
    fn new() -> Self {
        let store = std::sync::Arc::new(SettingsStore::new());
        let previous = SCOPED_STORE.with(|scoped| scoped.borrow_mut().replace(store));
        ScopedStore { previous }
    }
}

#[cfg(test)]
impl Drop for ScopedStore {
    fn drop(&mut self) {
        let previous = self.previous.take();
        SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = previous);
    }
}

pub fn clipboard_auto_copy_received_files() -> bool {
    read_runtime(|s| s.clipboard_auto_copy_received_files)
}

pub fn set_clipboard_auto_copy_received_files(on: bool) {
    change_runtime(|s| s.clipboard_auto_copy_received_files = on);
}

/// How sharp the phone's screen and app windows are.
pub fn mirror_quality() -> crate::mirror::Quality {
    read_runtime(|s| crate::mirror::Quality::parse(&s.mirror_quality))
}

/// The frame rate mirroring asks the phone for (#442).
pub fn mirror_fps() -> u32 {
    read_runtime(|s| s.mirror_fps)
}

pub fn set_mirror_fps(fps: u32) {
    let fps = sane_mirror_fps(fps);
    change_runtime(|s| s.mirror_fps = fps);
}

/// The PC's outgoing screen quality overrides, zero to follow the phone.
#[cfg(any(windows, target_os = "linux"))]
pub fn pc_screen_quality() -> (i32, i32) {
    read_runtime(|s| (s.pc_screen_resolution, s.pc_screen_fps))
}

pub fn set_pc_screen_quality(resolution: i32, fps: i32) {
    let (resolution, fps) = (sane_pc_screen_resolution(resolution), sane_pc_screen_fps(fps));
    change_runtime(|s| {
        s.pc_screen_resolution = resolution;
        s.pc_screen_fps = fps;
    });
}

pub fn set_mirror_quality(quality: &str) {
    change_runtime(|s| quality.clone_into(&mut s.mirror_quality));
}

/// Whether NectarLink uses phones' USB debugging (adb) at all (#439). Off,
/// it never asks a phone on a cable for it: no USB connection, pairing,
/// installing or starting Elevated over USB. Read at startup.
pub fn usb_debugging() -> bool {
    read_runtime(|s| s.usb_debugging)
}

pub fn set_usb_debugging(on: bool) {
    change_runtime(|s| s.usb_debugging = on);
}

pub fn sync_passwords() -> bool {
    read_runtime(|s| s.sync_passwords)
}

pub fn set_sync_passwords(on: bool) {
    change_runtime(|s| s.sync_passwords = on);
}

/// The executable file name from a full path or bare file name, trimmed.
pub fn executable_name(path_or_name: &str) -> Option<&str> {
    let trimmed = path_or_name.trim().trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return None;
    }
    let name = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed).trim();
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 260
        || name.chars().any(char::is_control)
    {
        return None;
    }
    Some(name)
}

/// Normalizes a single excluded-app entry (path or executable file name) to
/// its executable file name.
pub fn normalize_clipboard_excluded_app(raw: &str) -> Option<String> {
    executable_name(raw).map(str::to_owned)
}

/// Tidies the user's excluded-app list: file names only, deduplicated
/// case-insensitively in order, capped at [`MAX_CLIPBOARD_EXCLUDED_APPS`].
pub fn normalize_clipboard_excluded_apps(apps: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(apps.len().min(MAX_CLIPBOARD_EXCLUDED_APPS));
    for app in apps {
        if kept.len() >= MAX_CLIPBOARD_EXCLUDED_APPS {
            break;
        }
        let Some(name) = normalize_clipboard_excluded_app(&app) else {
            continue;
        };
        if !kept.iter().any(|existing| existing.eq_ignore_ascii_case(&name)) {
            kept.push(name);
        }
    }
    kept
}

/// Tidies the full-exclusion and history-only-exclusion lists together:
/// file names only, deduplicated case-insensitively across both lists (full
/// exclusion wins if an app appears in both), with a combined cap of
/// [`MAX_CLIPBOARD_EXCLUDED_APPS`].
pub fn normalize_clipboard_exclusion_lists(
    excluded: Vec<String>,
    history_only: Vec<String>,
) -> (Vec<String>, Vec<String>) {
    let clean_excluded = normalize_clipboard_excluded_apps(excluded);
    let remaining = MAX_CLIPBOARD_EXCLUDED_APPS.saturating_sub(clean_excluded.len());
    let mut clean_history_only: Vec<String> = Vec::with_capacity(history_only.len().min(remaining));
    for app in history_only {
        if clean_history_only.len() >= remaining {
            break;
        }
        let Some(name) = normalize_clipboard_excluded_app(&app) else {
            continue;
        };
        if clean_excluded.iter().any(|existing| existing.eq_ignore_ascii_case(&name))
            || clean_history_only.iter().any(|existing| existing.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        clean_history_only.push(name);
    }
    (clean_excluded, clean_history_only)
}

/// Whether `owner_path` (from `QueryFullProcessImageNameW`, or `None` when
/// Windows reports no clipboard owner) matches any app in `excluded`, by
/// executable file name, case-insensitively.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn is_excluded_owner(owner_path: Option<&str>, excluded: &[String]) -> bool {
    if excluded.is_empty() {
        return false;
    }
    let Some(owner_name) = owner_path.and_then(executable_name) else {
        return false;
    };
    excluded
        .iter()
        .filter_map(|entry| executable_name(entry))
        .any(|entry| entry.eq_ignore_ascii_case(owner_name))
}

/// Decides how a copied item should be handled (#1279), the strictest rule
/// winning:
///
/// 1. An app set to **Excluded**: neither saved nor sent, even with **Sync
///    copied passwords** on, as before history-only rules existed.
/// 2. Password-manager and OS-sensitive markers (`is_sensitive`): never in
///    history, and sent only as a private clip by the user's choice. A
///    history-only rule never makes them sync as a normal clip.
/// 3. An app set to **History only**: synced, never saved to history.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn decide_clipboard_policy(
    is_sensitive: bool,
    owner_path: Option<&str>,
    excluded: &[String],
    history_only: &[String],
) -> ClipboardPolicy {
    if is_excluded_owner(owner_path, excluded) {
        return ClipboardPolicy::Excluded;
    }
    if is_sensitive {
        return ClipboardPolicy::Private;
    }
    if is_excluded_owner(owner_path, history_only) {
        return ClipboardPolicy::SyncWithoutHistory;
    }
    ClipboardPolicy::Allow
}

/// Apps kept out of clipboard history and clipboard sync (#1279), by
/// executable file name.
pub fn clipboard_excluded_apps() -> Vec<String> {
    read_runtime(|s| s.clipboard_excluded_apps.clone())
}

/// Apps kept out of clipboard history while still syncing their latest copy
/// (#1279), by executable file name.
pub fn clipboard_history_excluded_apps() -> Vec<String> {
    read_runtime(|s| s.clipboard_history_excluded_apps.clone())
}

/// Both live exclusion lists (`(excluded, history_only)`), read together.
pub fn clipboard_exclusion_lists() -> (Vec<String>, Vec<String>) {
    read_runtime(|s| (s.clipboard_excluded_apps.clone(), s.clipboard_history_excluded_apps.clone()))
}

/// Replaces both live exclusion lists and bumps the generation counter when
/// either changes.
pub fn set_clipboard_exclusion_lists(excluded: Vec<String>, history_only: Vec<String>) {
    let (clean_excluded, clean_history_only) = normalize_clipboard_exclusion_lists(excluded, history_only);
    with_store(|store| {
        let mut s = store.runtime.write().unwrap_or_else(|e| e.into_inner());
        if s.clipboard_excluded_apps != clean_excluded
            || s.clipboard_history_excluded_apps != clean_history_only
        {
            s.clipboard_excluded_apps = clean_excluded;
            s.clipboard_history_excluded_apps = clean_history_only;
            // Still under the lock, so whoever sees the new count reads the new lists.
            store.clipboard_excluded_gen.fetch_add(1, std::sync::atomic::Ordering::Release);
        }
    });
}

/// Increments whenever [`set_clipboard_exclusion_lists`] changes either list,
/// so cached clipboard peeks re-check the owner.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn clipboard_excluded_generation() -> u64 {
    with_store(|store| store.clipboard_excluded_gen.load(std::sync::atomic::Ordering::Acquire))
}

/// Cheap check so clipboard reads skip Win32 owner lookups when the full
/// exclusion list is empty.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn has_clipboard_excluded_apps() -> bool {
    read_runtime(|s| !s.clipboard_excluded_apps.is_empty())
}

/// Cheap check so clipboard reads skip Win32 owner lookups when both
/// exclusion lists are empty.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn has_clipboard_exclusion_rules() -> bool {
    read_runtime(|s| !s.clipboard_excluded_apps.is_empty() || !s.clipboard_history_excluded_apps.is_empty())
}

/// Adds `app` (a file name or full path) to `apps` if valid and not already
/// present (case-insensitive), keeping the cap.
#[cfg_attr(not(test), allow(dead_code))]
pub fn with_clipboard_excluded_app(mut apps: Vec<String>, app: &str) -> Vec<String> {
    if let Some(name) = normalize_clipboard_excluded_app(app) {
        apps.push(name);
    }
    normalize_clipboard_excluded_apps(apps)
}

/// Removes `app` from `apps` (case-insensitive match on executable file name).
pub fn without_clipboard_excluded_app(mut apps: Vec<String>, app: &str) -> Vec<String> {
    let Some(target) = executable_name(app) else {
        return apps;
    };
    apps.retain(|existing| executable_name(existing).is_none_or(|name| !name.eq_ignore_ascii_case(target)));
    apps
}

/// Adds `app` to the exclusion lists with `mode` if valid and not already
/// present in either list (case-insensitive), keeping the combined cap.
pub fn add_clipboard_excluded_app(
    mut excluded: Vec<String>,
    mut history_only: Vec<String>,
    app: &str,
    mode: ClipboardAppExclusion,
) -> (Vec<String>, Vec<String>) {
    let Some(name) = normalize_clipboard_excluded_app(app) else {
        return normalize_clipboard_exclusion_lists(excluded, history_only);
    };
    let already_present = excluded.iter().chain(history_only.iter()).any(|existing| {
        executable_name(existing).is_some_and(|existing_name| existing_name.eq_ignore_ascii_case(&name))
    });
    if !already_present {
        match mode {
            ClipboardAppExclusion::Excluded => excluded.push(name),
            ClipboardAppExclusion::HistoryOnly => history_only.push(name),
        }
    }
    normalize_clipboard_exclusion_lists(excluded, history_only)
}

/// Removes `app` from both exclusion lists (case-insensitive match on
/// executable file name).
pub fn remove_clipboard_excluded_app(
    excluded: Vec<String>,
    history_only: Vec<String>,
    app: &str,
) -> (Vec<String>, Vec<String>) {
    (without_clipboard_excluded_app(excluded, app), without_clipboard_excluded_app(history_only, app))
}

/// Switches an already-listed app between full exclusion and history-only
/// exclusion, preserving its stored casing.
pub fn set_clipboard_excluded_app_mode(
    excluded: Vec<String>,
    history_only: Vec<String>,
    app: &str,
    mode: ClipboardAppExclusion,
) -> (Vec<String>, Vec<String>) {
    let Some(target) = executable_name(app) else {
        return normalize_clipboard_exclusion_lists(excluded, history_only);
    };
    let existing_name = excluded
        .iter()
        .chain(history_only.iter())
        .find(|entry| executable_name(entry).is_some_and(|name| name.eq_ignore_ascii_case(target)))
        .cloned();
    let Some(name) = existing_name else {
        return normalize_clipboard_exclusion_lists(excluded, history_only);
    };
    let (mut next_excluded, mut next_history_only) =
        remove_clipboard_excluded_app(excluded, history_only, target);
    match mode {
        ClipboardAppExclusion::Excluded => next_excluded.push(name),
        ClipboardAppExclusion::HistoryOnly => next_history_only.push(name),
    }
    normalize_clipboard_exclusion_lists(next_excluded, next_history_only)
}

/// Whether pausing pop-ups lasts until it's resumed, even across restarts (#442).
pub fn keep_popups_paused() -> bool {
    read_runtime(|s| s.keep_popups_paused)
}

pub fn set_keep_popups_paused(on: bool) {
    change_runtime(|s| s.keep_popups_paused = on);
}

/// Whether the rail's Notifications badge counts everything still on the
/// phones instead of what came since the page was last open (#1104).
pub fn notification_badge_all() -> bool {
    read_runtime(|s| s.notification_badge_all)
}

pub fn set_notification_badge_all(on: bool) {
    change_runtime(|s| s.notification_badge_all = on);
}

/// Saves whether pop-ups are paused, when that's kept across restarts.
pub fn remember_popups_paused(paused: bool) {
    if !keep_popups_paused() {
        return;
    }
    save_popups_paused(&crate::core_host::host().data_dir, paused);
}

/// Saves whether pop-ups are paused in `dir`.
fn save_popups_paused(dir: &Path, paused: bool) {
    // In order with every other save, so a toggle can't undo one in between,
    // and always handed over, so it's saved over a value edited into the file.
    save_value_in_background(dir, "popupsPaused", |settings| settings.popups_paused = paused);
}

pub fn sync_wifi_only() -> bool {
    read_runtime(|s| s.sync_wifi_only)
}

pub fn set_sync_wifi_only(on: bool) {
    change_runtime(|s| s.sync_wifi_only = on);
}

/// On Linux, scale only the `image/png` clipboard offer so its longest edge is
/// at most 2048 px while keeping the original JPEG offer (#1352).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn smaller_copied_photo_png() -> bool {
    read_runtime(|s| s.smaller_copied_photo_png)
}

pub fn set_smaller_copied_photo_png(on: bool) {
    change_runtime(|s| s.smaller_copied_photo_png = on);
}

/// Whether a single file shared from the phone opens in its default app on arrival.
pub fn open_shared_files() -> bool {
    read_runtime(|s| s.open_shared_files)
}

pub fn set_open_shared_files(on: bool) {
    change_runtime(|s| s.open_shared_files = on);
}

/// "Enter sends messages": Enter presses the app's Send wherever this PC
/// types on the phone, the phone beside it too (#1191). Only Windows has
/// the phone beside it so far.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn enter_sends() -> bool {
    read_runtime(|s| s.enter_sends)
}

pub fn set_enter_sends(on: bool) {
    change_runtime(|s| s.enter_sends = on);
}

/// The sound file chosen for ringing this PC, if any (`None` is the default sound).
pub fn ring_sound() -> Option<PathBuf> {
    read_runtime(|s| s.ring_sound.clone())
}

pub fn set_ring_sound(path: Option<PathBuf>) {
    change_runtime(|s| s.ring_sound = path);
}

/// The folder the user chose for received files (`None` = `Downloads\Nectarlink`).
pub fn received_folder() -> Option<PathBuf> {
    read_runtime(|s| s.received_folder.clone())
}

pub fn set_received_folder(folder: Option<PathBuf>) {
    let folder = folder.filter(|p| !p.as_os_str().is_empty());
    change_runtime(|s| s.received_folder = folder);
    crate::core_host::wake_received_folder();
}

/// Whether files can be saved in `dir`: it's a folder that's there, and a
/// file can be made in it.
pub fn folder_is_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".nectarlink-write-check-{}", std::process::id()));
    match fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        // Left behind by a check that was cut short: the folder takes files.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Where received files go: the folder the user chose while it's there and
/// can be written to, else `default`. The flag is true when a chosen folder
/// was passed over.
pub fn pick_received_folder(chosen: Option<&Path>, default: PathBuf) -> (PathBuf, bool) {
    match chosen.filter(|p| !p.as_os_str().is_empty()) {
        Some(dir) if folder_is_writable(dir) => (dir.to_path_buf(), false),
        Some(_) => (default, true),
        None => (default, false),
    }
}

/// Enables or disables the Windows screen-edge file drop trigger on `side` (`"left"` or `"right"`).
pub fn set_screen_edge_drop(on: bool, side: &str) {
    #[cfg(windows)]
    crate::platform::edge_drop::configure(on, side);
    #[cfg(not(windows))]
    let _ = (on, side);
}

#[allow(dead_code)]
pub fn nectar_island() -> bool {
    read_runtime(|s| s.nectar_island)
}

pub fn set_nectar_island(on: bool) {
    change_runtime(|s| s.nectar_island = on);
}

/// Whether the Island shows calls (its Calls trigger). Only a Mac asks (one
/// surface per call).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn nectar_island_calls() -> bool {
    read_runtime(|s| s.nectar_island_calls)
}

pub fn set_nectar_island_calls(on: bool) {
    change_runtime(|s| s.nectar_island_calls = on);
}

/// Whether the Island lives in the Mac's menu bar (unless the floating pill
/// is on). Only a Mac asks.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn menu_bar_status() -> bool {
    read_runtime(|s| s.menu_bar_status)
}

pub fn set_menu_bar_status(on: bool) {
    change_runtime(|s| s.menu_bar_status = on);
}

#[allow(dead_code)]
pub fn stream_pc_audio_to_phone() -> bool {
    read_runtime(|s| s.stream_pc_audio_to_phone)
}

pub fn set_stream_pc_audio_to_phone(on: bool) {
    change_runtime(|s| s.stream_pc_audio_to_phone = on);
    crate::pc_audio_stream::set_enabled(on);
    crate::deck::broadcast_live_state();
}

pub fn share_pc_storage() -> bool {
    read_runtime(|s| s.share_pc_storage)
}

pub fn set_share_pc_storage(on: bool) {
    change_runtime(|s| s.share_pc_storage = on);
}

pub fn forward_pc_notifications_to_phone() -> bool {
    read_runtime(|s| s.forward_pc_notifications_to_phone)
}

pub fn set_forward_pc_notifications_to_phone(on: bool) {
    change_runtime(|s| s.forward_pc_notifications_to_phone = on);
    #[cfg(target_os = "linux")]
    if on {
        crate::pc_notifications::start_listener();
    }
}

/// Whether the PC's clipboard goes to the phone when control moves to it (`input_share`).
pub fn flow_follow_clipboard() -> bool {
    read_runtime(|s| s.flow_follow_clipboard)
}

pub fn set_flow_follow_clipboard(on: bool) {
    change_runtime(|s| s.flow_follow_clipboard = on);
}

/// "Hide the PC pointer while it's on the phone": the cursor held on the PC
/// while its mouse is on the phone beside it (#107) isn't shown (#1329).
/// Only Windows has the phone beside it so far.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn hide_cursor_on_phone() -> bool {
    read_runtime(|s| s.hide_cursor_on_phone)
}

pub fn set_hide_cursor_on_phone(on: bool) {
    change_runtime(|s| s.hide_cursor_on_phone = on);
}

/// Sets the phone beside the PC (#107): the mouse goes over to it at that
/// side. An unknown device or side, or an empty one, turns it off.
pub fn set_phone_beside(device: &str, side: &str) {
    let target = device.parse::<nectarlink_core::DeviceId>().ok().zip(crate::pointer_flow::Side::parse(side));
    #[cfg(windows)]
    crate::platform::pointer_hooks::configure(target);
    #[cfg(not(windows))]
    let _ = target;
}

/// Per-device Beside this PC options (#1462), keyed by device ID.
pub fn beside_options_all() -> std::collections::HashMap<String, BesideDeviceOptions> {
    read_runtime(|s| s.beside_options.clone())
}

pub fn set_beside_options_all(options: std::collections::HashMap<String, BesideDeviceOptions>) {
    let options = normalize_beside_options(options);
    change_runtime(|s| s.beside_options = options);
}

pub fn set_beside_options_for(device_id: &str, mut options: BesideDeviceOptions) {
    let id = device_id.trim();
    if id.is_empty() {
        return;
    }
    options.normalize();
    change_runtime(|s| {
        if options == BesideDeviceOptions::default() {
            s.beside_options.remove(id);
        } else {
            s.beside_options.insert(id.to_owned(), options);
        }
    });
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn beside_options_for(device_id: &str) -> BesideDeviceOptions {
    read_runtime(|s| s.beside_options.get(device_id).cloned()).unwrap_or_default()
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn beside_edge_zone(device: &nectarlink_core::DeviceId) -> crate::pointer_flow::EdgeZone {
    beside_options_for(&device.to_string()).edge_zone()
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn beside_dwell_ms(device: &nectarlink_core::DeviceId) -> u32 {
    beside_options_for(&device.to_string()).dwell_ms
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn beside_drag_to_scroll(device: &nectarlink_core::DeviceId) -> bool {
    beside_options_for(&device.to_string()).drag_to_scroll
}

pub fn normalize_beside_options(
    options: std::collections::HashMap<String, BesideDeviceOptions>,
) -> std::collections::HashMap<String, BesideDeviceOptions> {
    options
        .into_iter()
        .filter_map(|(id, mut opts)| {
            let id = id.trim().to_owned();
            if id.is_empty() {
                return None;
            }
            opts.normalize();
            (opts != BesideDeviceOptions::default()).then_some((id, opts))
        })
        .collect()
}

#[allow(dead_code)]
pub fn away_mode() -> bool {
    read_runtime(|s| s.away_mode)
}

pub fn set_away_mode(on: bool) {
    change_runtime(|s| s.away_mode = on);
    if let Some(node) = crate::core_host::node() {
        node.set_away_mode(on);
    }
}

pub fn battery_full_threshold() -> u8 {
    read_runtime(|s| s.battery_full_threshold)
}

pub fn set_battery_full_threshold(threshold: u8) {
    let clamped = threshold.clamp(50, 100);
    change_runtime(|s| s.battery_full_threshold = clamped);
}

/// The sizes Settings offers, in percent.
pub const UI_SCALES: [u16; 4] = [100, 110, 125, 150];

fn default_ui_scale() -> u16 {
    100
}

/// Text sizes Settings offers (#733), in percent, on top of App size:
/// Default, Large and Larger.
pub const TEXT_SIZES: [u16; 3] = [100, 112, 125];

/// Nectar Island's sizes (#785), in percent, on top of App size: Small,
/// Normal and Large.
pub const ISLAND_SIZES: [u16; 3] = [85, 100, 125];

fn default_percent() -> u16 {
    100
}

/// How text is drawn (#785): `auto` (the system's renderer in Fluent and for
/// Chinese and Japanese on Windows below 150% scale, Qt's otherwise), `sharp`
/// (the system's, lined up with the pixels) or `smooth` (Qt's, exact shapes).
pub const TEXT_RENDERINGS: [&str; 3] = ["auto", "sharp", "smooth"];

fn default_text_rendering() -> String {
    "auto".into()
}

/// One of [`TEXT_RENDERINGS`]; anything else is `auto`.
pub fn normalize_text_rendering(value: &str) -> String {
    if TEXT_RENDERINGS.contains(&value) { value.into() } else { default_text_rendering() }
}

/// What the phone picture on Home shows (Settings › Appearance): the
/// theme's own look, each phone's home-screen wallpaper, or one picture
/// picked on this PC (see crate::phone_picture).
pub const PHONE_PICTURES: [&str; 3] = ["theme", "wallpaper", "custom"];

fn default_phone_picture() -> String {
    "theme".into()
}

/// One of [`PHONE_PICTURES`]; anything else is `theme`.
pub fn normalize_phone_picture(value: &str) -> String {
    if PHONE_PICTURES.contains(&value) { value.into() } else { default_phone_picture() }
}

/// The longest font family name kept: real ones are far shorter.
const MAX_FONT_FAMILY_CHARS: usize = 200;

/// The font setting (#733): "" for the theme's own, "system", or a
/// family name, trimmed. A name too long or with control characters to be a
/// real family is the theme's font.
pub fn normalize_font_family(value: &str) -> String {
    let value = value.trim();
    if value.chars().count() > MAX_FONT_FAMILY_CHARS || value.chars().any(char::is_control) {
        return String::new();
    }
    value.to_owned()
}

fn default_battery_full_threshold() -> u8 {
    100
}

/// Low in Settings (#321), what it always was; Medium is 100 and High 200.
fn default_sound_buffer_ms() -> u16 {
    40
}

/// How much of a phone's sound the PC holds before playing it.
pub fn phone_sound_buffer_ms() -> u32 {
    read_runtime(|s| u32::from(s.phone_sound_buffer_ms))
}

pub fn set_phone_sound_buffer_ms(ms: u16) {
    let ms = ms.clamp(20, 500);
    change_runtime(|s| s.phone_sound_buffer_ms = ms);
}

fn default_phone_sound_volume() -> u8 {
    100
}

/// Whether cached photo thumbnails and viewer previews are removed as soon as a phone disconnects (#802).
pub fn clear_photo_thumbnails_on_disconnect() -> bool {
    read_runtime(|s| s.clear_photo_thumbnails_on_disconnect)
}

pub fn set_clear_photo_thumbnails_on_disconnect(on: bool) {
    change_runtime(|s| s.clear_photo_thumbnails_on_disconnect = on);
}

/// How loud a phone's sound plays here, `0..=100` of what it sends (#577).
pub fn phone_sound_volume() -> u8 {
    read_runtime(|s| s.phone_sound_volume)
}

pub fn set_phone_sound_volume(level: u8) {
    let level = level.min(100);
    change_runtime(|s| s.phone_sound_volume = level);
}

/// Sets and saves it, for a change from the phone (its volume keys).
pub fn remember_phone_sound_volume(level: u8) {
    set_phone_sound_volume(level);
    save_phone_sound_volume(&crate::core_host::host().data_dir, phone_sound_volume());
}

/// Saves how loud a phone's sound plays here in `dir`.
fn save_phone_sound_volume(dir: &Path, level: u8) {
    save_value_in_background(dir, "phoneSoundVolume", |settings| settings.phone_sound_volume = level);
}

fn default_battery_low_threshold() -> u8 {
    15
}

/// At or under this (and not charging), a phone's battery is low (#478).
pub fn battery_low_threshold() -> u8 {
    read_runtime(|s| s.battery_low_threshold)
}

pub fn set_battery_low_threshold(threshold: u8) {
    let clamped = threshold.clamp(5, 50);
    change_runtime(|s| s.battery_low_threshold = clamped);
}

/// Most apps pinned on one phone.
pub const MAX_PINNED_APPS: usize = 24;

/// Every phone's pinned apps (#477), by device ID: package names, in order.
pub fn pinned_apps_all() -> std::collections::HashMap<String, Vec<String>> {
    read_runtime(|s| s.pinned_apps.clone())
}

pub fn set_pinned_apps_all(pins: std::collections::HashMap<String, Vec<String>>) {
    change_runtime(|s| s.pinned_apps = pins);
}

/// `device`'s pinned apps, in the order they were pinned.
pub fn pinned_apps(device: &str) -> Vec<String> {
    read_runtime(|s| s.pinned_apps.get(device).cloned()).unwrap_or_default()
}

/// Pins `pkg` on `device` (last, up to [`MAX_PINNED_APPS`]) or unpins it.
pub fn set_app_pinned(device: &str, pkg: &str, on: bool) {
    change_runtime(|s| {
        let map = &mut s.pinned_apps;
        let list = map.entry(device.to_owned()).or_default();
        list.retain(|p| p != pkg);
        if on && list.len() < MAX_PINNED_APPS {
            list.push(pkg.to_owned());
        }
        if list.is_empty() {
            map.remove(device);
        }
    });
}

/// Every phone's Home layout (#476).
pub fn home_layouts_all() -> crate::home_layout::HomeLayouts {
    read_runtime(|s| s.home_layouts.clone())
}

pub fn set_home_layouts_all(layouts: crate::home_layout::HomeLayouts) {
    change_runtime(|s| s.home_layouts = layouts);
}

/// Reads or changes the Home layouts in one go. `change` runs under the
/// settings' lock, so it must not call back into this module.
pub fn with_home_layouts<R>(change: impl FnOnce(&mut crate::home_layout::HomeLayouts) -> R) -> R {
    change_runtime(|s| change(&mut s.home_layouts))
}

/// Most devices pinned to the sidebar (#873): more than fits even in a
/// maximized window, and it keeps the list and its menu short.
pub const MAX_RAIL_DEVICES: usize = 8;

/// The devices pinned to the sidebar (#873), by device ID, in the user's order.
pub fn rail_devices() -> Vec<String> {
    read_runtime(|s| s.rail_devices.clone())
}

pub fn set_rail_devices(devices: Vec<String>) {
    let devices = normalize_rail_devices(devices);
    change_runtime(|s| s.rail_devices = devices);
}

/// The device the Shelf sends to (#1167), by device ID: `None` until one is
/// picked in the Shelf, and then the device the window shows is used.
pub fn shelf_device() -> Option<String> {
    read_runtime(|s| s.shelf_device.clone())
}

pub fn set_shelf_device(device: Option<String>) {
    let device = normalize_shelf_device(device);
    change_runtime(|s| s.shelf_device = device);
}

/// A device ID, or nothing for anything that can't be one.
pub fn normalize_shelf_device(device: Option<String>) -> Option<String> {
    device.map(|d| d.trim().to_owned()).filter(|d| is_device_id(d))
}

/// Whether `id` can be a device ID as `DeviceId` writes it (z-base-32).
fn is_device_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The pinned list as it may be kept: device IDs only, each once, in order,
/// up to [`MAX_RAIL_DEVICES`].
pub fn normalize_rail_devices(devices: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(devices.len().min(MAX_RAIL_DEVICES));
    for id in devices {
        let id = id.trim();
        if kept.len() < MAX_RAIL_DEVICES && is_device_id(id) && !kept.iter().any(|k| k == id) {
            kept.push(id.to_owned());
        }
    }
    kept
}

/// `devices` with `id` pinned last when `on` (unless it's there already or the
/// list is full), or unpinned otherwise.
pub fn with_rail_pinned(mut devices: Vec<String>, id: &str, on: bool) -> Vec<String> {
    if !on {
        devices.retain(|d| d != id);
    } else if is_device_id(id) && !devices.iter().any(|d| d == id) && devices.len() < MAX_RAIL_DEVICES {
        devices.push(id.to_owned());
    }
    devices
}

/// `devices` with `id` moved to place `to` (counted after it's taken out, and
/// kept within the list). An ID that isn't pinned changes nothing.
pub fn with_rail_moved(mut devices: Vec<String>, id: &str, to: usize) -> Vec<String> {
    if let Some(from) = devices.iter().position(|d| d == id) {
        let moved = devices.remove(from);
        let to = to.min(devices.len());
        devices.insert(to, moved);
    }
    devices
}

/// `devices` without the ones that aren't paired any more. `paired` empty
/// means the device list hasn't loaded yet, and then nothing is dropped:
/// that would unpin every device.
pub fn rail_devices_among(mut devices: Vec<String>, paired: &[String]) -> Vec<String> {
    if !paired.is_empty() {
        devices.retain(|d| paired.contains(d));
    }
    devices
}

/// An unpaired device leaves the sidebar. Changes the list kept here only;
/// returns whether it was pinned, so the caller can have it saved.
pub fn unpin_rail_device(id: &str) -> bool {
    change_runtime(|s| {
        let before = s.rail_devices.len();
        s.rail_devices.retain(|d| d != id);
        s.rail_devices.len() != before
    })
}

/// Default order of the movable pages in the navigation rail (#1062).
/// Home stays first and Settings stays last; everything in between can be
/// reordered by the user.
pub const DEFAULT_RAIL_PAGES: &[&str] =
    &["notifications", "messages", "calls", "photos", "apps", "deck", "guide"];

/// The user's order of the movable pages in the sidebar (#1062); empty means
/// [`DEFAULT_RAIL_PAGES`].
pub fn rail_pages() -> Vec<String> {
    read_runtime(|s| s.rail_pages.clone())
}

pub fn set_rail_pages(pages: Vec<String>) {
    let pages = normalize_rail_pages(pages);
    change_runtime(|s| s.rail_pages = pages);
}

/// The full list of movable rail pages in the effective order: known keys from
/// `pages` (each once, in order), followed by any missing keys from
/// [`DEFAULT_RAIL_PAGES`] in their default order.
pub fn effective_rail_pages(pages: &[String]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(DEFAULT_RAIL_PAGES.len());
    for page in pages {
        let key = page.trim().to_ascii_lowercase();
        if let Some(&canonical) = DEFAULT_RAIL_PAGES.iter().find(|&&d| d == key)
            && !kept.iter().any(|k| k == canonical)
        {
            kept.push(canonical.to_owned());
        }
    }
    for &default_key in DEFAULT_RAIL_PAGES {
        if !kept.iter().any(|k| k == default_key) {
            kept.push(default_key.to_owned());
        }
    }
    kept
}

/// Whether `pages` represents the default order (empty or equal to
/// [`DEFAULT_RAIL_PAGES`]).
pub fn is_default_rail_pages(pages: &[String]) -> bool {
    pages.is_empty() || pages.iter().map(String::as_str).eq(DEFAULT_RAIL_PAGES.iter().copied())
}

/// The rail page order as it may be stored: empty when it equals
/// [`DEFAULT_RAIL_PAGES`], otherwise all movable pages in order.
pub fn normalize_rail_pages(pages: Vec<String>) -> Vec<String> {
    let ordered = effective_rail_pages(&pages);
    if is_default_rail_pages(&ordered) { Vec::new() } else { ordered }
}

/// `pages` with `page` moved to place `to` in the movable page list. Unknown
/// or pinned keys (`"home"`, `"settings"`) change nothing.
pub fn with_rail_page_moved(pages: Vec<String>, page: &str, to: usize) -> Vec<String> {
    let mut ordered = effective_rail_pages(&pages);
    if let Some(from) = ordered.iter().position(|p| p == page) {
        let moved = ordered.remove(from);
        let to = to.min(ordered.len());
        ordered.insert(to, moved);
    }
    normalize_rail_pages(ordered)
}

/// The name the user gave this PC, or "" to go by its hostname (#648).
pub fn own_name() -> String {
    read_runtime(|s| s.own_name.clone())
}

pub fn set_own_name(name: String) {
    change_runtime(|s| s.own_name = name);
}

/// The phones whose screen stays off for mirroring and app windows, by device ID.
pub fn keep_screen_off_phones() -> Vec<String> {
    read_runtime(|s| s.keep_screen_off.clone())
}

/// `phones` with `device` in it when `on`, and out of it otherwise.
pub fn with_keep_screen_off(mut phones: Vec<String>, device: &str, on: bool) -> Vec<String> {
    phones.retain(|phone| phone != device);
    if on {
        phones.push(device.to_owned());
    }
    phones
}

pub fn set_keep_screen_off_phones(phones: Vec<String>) {
    change_runtime(|s| s.keep_screen_off = phones);
}

pub fn device_nicknames() -> std::collections::HashMap<String, String> {
    read_runtime(|s| s.device_nicknames.clone())
}

pub fn set_device_nicknames(nicknames: std::collections::HashMap<String, String>) {
    change_runtime(|s| s.device_nicknames = nicknames);
}

pub fn nickname_for(device_id: &str) -> Option<String> {
    read_runtime(|s| s.device_nicknames.get(device_id).cloned()).filter(|s| !s.trim().is_empty())
}

pub fn set_nickname(device_id: &str, nickname: Option<String>) {
    let nickname = nickname.filter(|s| !s.trim().is_empty()).map(|nick| nick.trim().to_string());
    change_runtime(|s| match nickname {
        Some(nick) => {
            s.device_nicknames.insert(device_id.to_string(), nick);
        }
        None => {
            s.device_nicknames.remove(device_id);
        }
    });
}

/// OBS port and encrypted password, as stored.
pub fn obs_settings() -> (u16, Option<String>) {
    read_runtime(|s| (s.obs_port, s.obs_password.clone()))
}

pub fn set_obs_settings(port: u16, protected_password: Option<String>) {
    change_runtime(|s| {
        s.obs_port = port;
        s.obs_password = protected_password;
    });
}

/// Encrypts an OBS password for storage (DPAPI on Windows, base64 for the file).
pub fn protect_obs_password(password: &str) -> Option<String> {
    let sealed = nectarlink_core::default_protector().protect(password.as_bytes()).ok()?;
    Some(data_encoding::BASE64.encode(&sealed))
}

/// The OBS password in clear, for one connection; `None` when unset or unreadable.
pub fn obs_password() -> Option<String> {
    let stored = obs_settings().1?;
    let sealed = data_encoding::BASE64.decode(stored.as_bytes()).ok()?;
    let plain = nectarlink_core::default_protector().unprotect(&sealed).ok()?;
    String::from_utf8(plain).ok()
}

pub fn folder_sync_rules() -> Vec<crate::folder_sync::FolderSyncRule> {
    read_runtime(|s| s.folder_sync_rules.clone())
}

pub fn set_folder_sync_rules(rules: Vec<crate::folder_sync::FolderSyncRule>) {
    change_runtime(|s| s.folder_sync_rules = rules);
    crate::folder_sync::wake_poller();
}

pub fn folder_sync_interval_secs() -> u32 {
    read_runtime(|s| s.folder_sync_interval_secs)
}

pub fn set_folder_sync_interval_secs(secs: u32) {
    let secs = crate::folder_sync::sane_interval_secs(secs);
    change_runtime(|s| s.folder_sync_interval_secs = secs);
    crate::folder_sync::on_interval_changed();
}

pub fn automation_rules() -> Vec<crate::automations::AutomationRule> {
    read_runtime(|s| s.automation_rules.clone())
}

pub fn set_automation_rules(rules: Vec<crate::automations::AutomationRule>) {
    change_runtime(|s| s.automation_rules = rules);
    // Phones judge nearness for a "moves away" rule (#862).
    crate::automations::sync_watch();
}

/// The phones allowed on this PC to start playing its sound on themselves.
pub fn pc_audio_phones() -> Vec<String> {
    read_runtime(|s| s.pc_audio_phones.clone())
}

pub fn set_pc_audio_phones(phones: Vec<String>) {
    change_runtime(|s| s.pc_audio_phones = phones);
}

pub fn window_geometry() -> (Option<String>, Option<i32>, Option<i32>, u32, u32, bool) {
    read_runtime(|s| {
        (s.window_screen.clone(), s.window_x, s.window_y, s.window_width, s.window_height, s.window_maximized)
    })
}

pub fn set_window_geometry(
    screen: Option<String>,
    x: Option<i32>,
    y: Option<i32>,
    width: u32,
    height: u32,
    maximized: bool,
) {
    let screen = screen.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let (x, y) = if x.is_some() && y.is_some() { (x, y) } else { (None, None) };
    let width = width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH);
    let height = height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT);
    change_runtime(|s| {
        s.window_screen = screen;
        s.window_x = x;
        s.window_y = y;
        s.window_width = width;
        s.window_height = height;
        s.window_maximized = maximized;
    });
}

/// Per-device options for Beside this PC (#1462, #1411, #1070).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BesideDeviceOptions {
    /// Which part of the screen edge sends the mouse over: "whole", "top", "middle", or "bottom".
    pub zone_position: String,
    /// Height of the crossing zone as a percentage of the screen edge (`15..=75`).
    pub zone_height: u8,
    /// How long to push against the edge before crossing, in milliseconds (`0..=2000`).
    pub dwell_ms: u32,
    /// While the mouse is on the phone's real screen, holding left button and dragging
    /// scrolls like a finger swipe instead of mouse dragging (#1070).
    pub drag_to_scroll: bool,
}

impl Default for BesideDeviceOptions {
    fn default() -> Self {
        Self {
            zone_position: crate::pointer_flow::ZonePosition::Whole.as_str().into(),
            zone_height: crate::pointer_flow::DEFAULT_ZONE_HEIGHT,
            dwell_ms: crate::pointer_flow::DEFAULT_DWELL_MS,
            drag_to_scroll: false,
        }
    }
}

impl BesideDeviceOptions {
    pub fn normalize(&mut self) {
        self.zone_position = crate::pointer_flow::ZonePosition::parse(&self.zone_position).as_str().into();
        self.zone_height = self
            .zone_height
            .clamp(crate::pointer_flow::MIN_ZONE_HEIGHT, crate::pointer_flow::MAX_ZONE_HEIGHT);
        self.dwell_ms = self.dwell_ms.min(crate::pointer_flow::MAX_DWELL_MS);
    }

    pub fn edge_zone(&self) -> crate::pointer_flow::EdgeZone {
        crate::pointer_flow::EdgeZone {
            position: crate::pointer_flow::ZonePosition::parse(&self.zone_position),
            height_percent: self
                .zone_height
                .clamp(crate::pointer_flow::MIN_ZONE_HEIGHT, crate::pointer_flow::MAX_ZONE_HEIGHT),
        }
    }
}

fn default_offline_clipboard_retry() -> String {
    "1d".into()
}

/// Normalizes the "Keep trying to send to offline devices for" setting (#1300).
pub fn normalize_offline_clipboard_retry(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "never" => "never",
        "1h" => "1h",
        "1w" => "1w",
        "until_sent" => "until_sent",
        _ => "1d",
    }
}

/// Maps the offline clipboard retry setting string to the core queue policy (#1300).
pub fn offline_clipboard_expiry(choice: &str) -> nectarlink_core::OfflineClipboardExpiry {
    use nectarlink_core::OfflineClipboardExpiry;
    match normalize_offline_clipboard_retry(choice) {
        "never" => OfflineClipboardExpiry::Never,
        "1h" => OfflineClipboardExpiry::ExpireAfterMs(60 * 60 * 1000),
        "1w" => OfflineClipboardExpiry::ExpireAfterMs(7 * 24 * 60 * 60 * 1000),
        "until_sent" => OfflineClipboardExpiry::UntilSent,
        _ => OfflineClipboardExpiry::ExpireAfterMs(OfflineClipboardExpiry::DEFAULT_MS),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ShelfControls {
    pub close_on_copy: bool,
    pub paste_on_double_click: bool,
    pub auto_close_seconds: u32,
    pub show_clip_device: bool,
    pub pinned_collapsed: bool,
    pub edge_enabled: bool,
    pub edge_left: bool,
    pub edge_offset: u8,
    pub edge_height: u8,
    pub edge_thickness: u8,
    pub edge_indicator: String,
}

impl Default for ShelfControls {
    fn default() -> Self {
        Self {
            close_on_copy: false,
            paste_on_double_click: true,
            auto_close_seconds: 0,
            show_clip_device: true,
            pinned_collapsed: false,
            edge_enabled: false,
            edge_left: false,
            edge_offset: 50,
            edge_height: 25,
            edge_thickness: 4,
            edge_indicator: "off".into(),
        }
    }
}

impl ShelfControls {
    pub fn normalize(&mut self) {
        if !matches!(self.auto_close_seconds, 0 | 5 | 15 | 30 | 60 | 300 | 900) {
            self.auto_close_seconds = 0;
        }
        self.edge_offset = self.edge_offset.min(100);
        self.edge_height = self.edge_height.clamp(10, 75);
        self.edge_thickness = self.edge_thickness.clamp(2, 12);
        if !matches!(self.edge_indicator.as_str(), "accent" | "neutral") {
            self.edge_indicator = "off".into();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub theme: Theme,
    /// Bloom colors: "wallpaper" (from the desktop wallpaper) or a preset,
    /// e.g. "honey" (see docs/design/tokens.json).
    #[serde(alias = "accent")]
    pub seed: String,
    #[serde(alias = "color_mode")]
    pub color_mode: ColorMode,
    /// Pure #000000 OLED black surfaces when in dark mode.
    #[serde(default)]
    pub amoled: bool,
    /// Use the Windows 11 Mica backdrop.
    pub backdrop: bool,
    /// The Fluent theme's backdrop on Windows 11: "mica", "mica_alt",
    /// "acrylic" or "none" (the theme's solid colors).
    #[serde(default = "default_fluent_backdrop")]
    pub fluent_backdrop: String,
    /// Hive's comb breathes and pulses (it holds still when off, and with
    /// reduced motion or battery saver whatever this says).
    #[serde(default = "default_true", alias = "comb_motion")]
    pub comb_motion: bool,
    /// Closing the window keeps NectarLink running in the tray.
    #[serde(default = "default_close_to_tray", alias = "close_to_tray")]
    pub close_to_tray: bool,
    /// The user has said what closing the window does (#814): the first close
    /// asks until then. A file from before the question lacks the key, and
    /// those installs already live with closing to the tray, so it reads as
    /// true there; only a new install starts without it.
    #[serde(default = "default_true", alias = "close_choice_made")]
    pub close_choice_made: bool,
    /// The tray icon in one colour, white or black to match the taskbar
    /// (#479) or the menu bar, instead of the coloured tile. On by default
    /// on macOS.
    #[serde(default = "default_tray_one_colour", alias = "tray_one_colour")]
    pub tray_one_colour: bool,
    /// The one-color menu bar icon has been made the default for this Mac's
    /// settings (see [`Settings::move_tray_icon_default`]). False in a file that
    /// predates it, which holds `trayOneColour: false` only because every field is saved.
    #[serde(default)]
    pub tray_icon_default_applied: bool,
    /// What left-clicking the tray icon does: a [`TrayClickAction`] key, "open" by default.
    #[serde(default = "default_tray_left_click", alias = "tray_left_click")]
    pub tray_left_click: String,
    /// What double-clicking the tray icon does: a [`TrayClickAction`] key. Empty in a
    /// file from before #914, which [`Settings::sanitized`] fills in from the left-click.
    #[serde(default, alias = "tray_double_click")]
    pub tray_double_click: String,
    /// What middle-clicking the tray icon does: a [`TrayClickAction`] key, "none" by default.
    #[serde(default = "default_tray_middle_click", alias = "tray_middle_click")]
    pub tray_middle_click: String,
    /// What a middle double-click on the tray icon does: a [`TrayClickAction`] key,
    /// "none" by default.
    #[serde(default = "default_tray_middle_double_click", alias = "tray_middle_double_click")]
    pub tray_middle_double_click: String,
    /// What scrolling the mouse wheel over the tray icon does: "none" (default) or "volume".
    #[serde(default = "default_tray_wheel", alias = "tray_wheel")]
    pub tray_wheel: String,
    /// What hovering over the tray icon does: "off" (default) or "flyout".
    #[serde(default = "default_tray_hover", alias = "tray_hover")]
    pub tray_hover: String,
    /// A second tray icon for what's playing (#911), on Windows and Linux. Off by default.
    #[serde(alias = "media_tray")]
    pub media_tray: bool,
    /// The media tray icon stays when nothing plays, instead of going away.
    #[serde(alias = "media_tray_keep")]
    pub media_tray_keep: bool,
    /// What resting the pointer on the media tray icon does (#1241, Windows):
    /// "flyout" (default, as before the setting) or "off".
    #[serde(default = "default_media_tray_hover", alias = "media_tray_hover")]
    pub media_tray_hover: String,
    /// What left-clicking the media tray icon does (#1100): a [`TrayClickAction`]
    /// key, "play_pause" by default.
    #[serde(default = "default_media_tray_left_click", alias = "media_tray_left_click")]
    pub media_tray_left_click: String,
    /// What double-clicking the media tray icon does: a [`TrayClickAction`] key,
    /// "play_pause" by default.
    #[serde(default = "default_media_tray_double_click", alias = "media_tray_double_click")]
    pub media_tray_double_click: String,
    /// What middle-clicking the media tray icon does: a [`TrayClickAction`] key,
    /// "next" by default.
    #[serde(default = "default_media_tray_middle_click", alias = "media_tray_middle_click")]
    pub media_tray_middle_click: String,
    /// What a middle double-click on the media tray icon does: a
    /// [`TrayClickAction`] key, "previous" by default.
    #[serde(default = "default_media_tray_middle_double_click", alias = "media_tray_middle_double_click")]
    pub media_tray_middle_double_click: String,
    /// Log more: the USB cable, the connection and the call's sound, for chasing a problem.
    #[serde(default, alias = "detailed_log")]
    pub detailed_log: bool,
    /// Also use this computer's own address book (the Mac's Contacts) for names,
    /// pictures and new-message suggestions, next to the phone's contacts.
    #[serde(default, alias = "local_contacts_system")]
    pub local_contacts_system: bool,
    /// Send what's copied on this PC to connected phones.
    #[serde(alias = "auto_clipboard", alias = "clipboard_sync")]
    pub auto_clipboard: bool,
    /// Keep the last 50 synced clips in encrypted local clipboard history.
    #[serde(alias = "clipboard_history")]
    pub clipboard_history: bool,
    /// Move an item already in clipboard history to the top of recent clips when
    /// it is copied again (default on; pinned clips stay where they are, #1293).
    #[serde(default = "default_true", alias = "clipboard_move_to_top")]
    pub clipboard_move_to_top: bool,
    /// How long clipboard items keep trying to send to offline devices (#1300):
    /// `"never"`, `"1h"`, `"1d"` (default), `"1w"`, or `"until_sent"`.
    #[serde(default = "default_offline_clipboard_retry", alias = "offline_clipboard_retry")]
    pub offline_clipboard_retry: String,
    /// Suggest context chips (Open, Open in Maps, Call, Track, Email) for copied text.
    #[serde(alias = "suggest_clipboard_actions")]
    pub suggest_clipboard_actions: bool,
    /// Copy one-time codes from phone notifications and SMS automatically.
    #[serde(alias = "auto_copy_otp", alias = "smart_otp_auto_copy")]
    pub auto_copy_otp: bool,
    /// Take an automatically copied one-time code off the clipboard after 45
    /// seconds, if it's still there (Discussion #744).
    #[serde(default = "default_true")]
    pub clear_copied_otp: bool,
    /// Mark a text conversation read on the phone too when it's read here
    /// (needs Elevated on the phone).
    #[serde(alias = "mark_read_on_phone")]
    pub mark_read_on_phone: bool,
    /// Show mirrored messaging-app conversations (WhatsApp, Telegram, etc.)
    /// alongside SMS in the Messages tab (#865). Notifications for those apps
    /// are unaffected when off.
    #[serde(default = "default_true", alias = "show_chat_apps_in_messages")]
    pub show_chat_apps_in_messages: bool,
    /// Pause PC media playback while a phone call is ringing or active. What
    /// versions before #1090 read; [`Settings::call_media`] is the setting now,
    /// and this follows it (true for Pause).
    #[serde(alias = "pause_media_on_call", alias = "auto_pause_media")]
    pub pause_media_on_call: bool,
    /// What PC media does during a phone call (#1090): a [`CallMedia`] key.
    /// Empty in a file from before it, which [`Settings::sanitized`] fills in
    /// from `pause_media_on_call`.
    #[serde(default, alias = "call_media")]
    pub call_media: String,
    /// Leave PC media alone while a call rings that the phone keeps quiet: its
    /// Do Not Disturb holds it back, or its ringer is on vibrate or silent
    /// (#1090). Answering the call still pauses or lowers it. On by default.
    #[serde(default = "default_true", alias = "call_media_skip_quiet")]
    pub call_media_skip_quiet: bool,
    /// Play one at a time (#867): pressing Play in NectarLink first pauses
    /// every other player it shows, this PC's and the phones'.
    #[serde(alias = "exclusive_playback")]
    pub exclusive_playback: bool,
    /// What's playing as the Discord status (#925), through the Discord app
    /// on this PC. Off by default.
    #[serde(alias = "discord_presence")]
    pub discord_presence: bool,
    /// The app's language: a locale name from `i18n::LANGUAGES`, or "" for
    /// the system's.
    pub language: String,
    /// What the right-hand time on Home's Now playing card shows (#658):
    /// "remaining", "total" or "both".
    pub media_time: String,
    /// How Now playing shows its players (#869): "player" (one, with the
    /// player switcher) or "list" (the one on top, every other one listed).
    pub media_view: String,
    /// Now playing's default layout (#1106): "compact", "controls" (extra
    /// transport buttons without volume), or "full".
    #[serde(default = "default_media_layout")]
    pub media_layout: String,
    /// Whether the Open app button shows in Now playing's header (#1105).
    #[serde(default = "default_true")]
    pub media_show_open_app: bool,
    /// In the all-players list, place the active player at the bottom (#1109).
    pub media_active_at_bottom: bool,
    /// Plain Now playing (#909): no artwork glow behind the card; it keeps
    /// the app's own colours.
    pub media_solid_colour: bool,
    /// The order of this PC's player buttons in Now playing (#910): "auto"
    /// (as the system lists the sessions), "alphabetical" or "custom".
    pub media_player_order: String,
    /// The custom order: player IDs, the first first. Players not in it go
    /// after these.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub media_player_custom_order: Vec<String>,
    /// Mute this PC's speakers while a phone plays its sound (#1082): Stream
    /// PC audio to phone, Play on phone and Sound on phone (the phone still
    /// gets the sound). The name is from when only Play on phone did.
    pub mute_while_watched: bool,
    /// Outgoing PC screen share, with zero following the phone.
    pub pc_screen_resolution: i32,
    pub pc_screen_fps: i32,
    /// This PC's name on other devices, or "" for its hostname (#648).
    pub own_name: String,
    /// Quiet phone notification pop-ups on the PC while the phone is in Do Not Disturb.
    #[serde(alias = "sync_dnd")]
    pub sync_dnd: bool,
    /// What PC media does briefly when a phone notification sounds (#1090).
    pub notification_media: String,
    /// Wherever this PC types on the phone (mirroring and app windows, Type on
    /// phone, the phone beside it), Enter sends and Shift+Enter or Ctrl+Enter
    /// makes a new line.
    #[serde(default, alias = "enter_sends")]
    pub enter_sends: bool,
    /// In mirroring and app windows, right-click is a long press instead of Back.
    #[serde(default)]
    pub right_click_long_press: bool,
    /// No floating toolbar in mirroring and app windows (D475): it sits over
    /// the app's own top corner. Ctrl+Shift+T in a window brings it back.
    #[serde(default)]
    pub hide_mirror_toolbar: bool,
    /// That toolbar's corner, so it can be moved off the app's own buttons.
    #[serde(default)]
    pub mirror_toolbar_bottom: bool,
    #[serde(default)]
    pub mirror_toolbar_left: bool,
    /// That toolbar gets a strip of the window to itself, above or below the
    /// picture, instead of floating over it (#549).
    #[serde(default)]
    pub mirror_toolbar_outside: bool,
    /// That toolbar as a row, a side bar, or a compact row with More (#729).
    #[serde(default)]
    pub mirror_toolbar_layout: MirrorToolbarLayout,
    /// No pop-ups for phone notifications while this PC is locked.
    #[serde(default, alias = "quiet_when_locked")]
    pub quiet_when_locked: bool,
    /// Phones send nothing while this PC is locked, instead of keeping quiet.
    #[serde(default, alias = "hold_when_locked")]
    pub hold_when_locked: bool,
    /// Notifications pop up with a sound (#1102). Calls ring either way.
    #[serde(default = "default_true", alias = "notification_sound")]
    pub notification_sound: bool,
    /// Paired phones in Explorer's "Send to" menu.
    #[serde(alias = "send_to_menu")]
    pub send_to_menu: bool,
    /// Check for updates on its own (installed copies).
    #[serde(alias = "auto_update")]
    pub auto_update: bool,
    /// Install a newer release by itself at a quiet moment (with `auto_update`).
    #[serde(alias = "install_updates")]
    pub install_updates: bool,
    /// Send the anonymous daily count to the report service (#534).
    #[serde(alias = "daily_count")]
    pub daily_count: bool,
    /// Which builds to update to: "stable", "nightly", or empty to follow
    /// the installed build's own channel.
    #[serde(alias = "update_channel")]
    pub update_channel: String,
    /// Tell when a phone's battery is low, or full.
    #[serde(alias = "battery_alerts")]
    pub battery_alerts: bool,
    /// Notify on this PC when a connected phone disconnects (#1245).
    #[serde(default, alias = "disconnect_alerts")]
    pub disconnect_alerts: bool,
    /// Battery charge level percent to treat as "full" for alerts (default `100`, or `80` for battery protection mode).
    #[serde(default = "default_battery_full_threshold", alias = "battery_full_threshold")]
    pub battery_full_threshold: u8,
    /// How much of a phone's sound is held before it plays, in ms: more
    /// survives a busy Wi-Fi, less is closer to live.
    #[serde(default = "default_sound_buffer_ms", alias = "phone_sound_buffer_ms")]
    pub phone_sound_buffer_ms: u16,
    /// How loud a phone's sound plays here, in percent of what it sends:
    /// the slider under Phone sound on this PC, or the phone's volume keys.
    #[serde(default = "default_phone_sound_volume")]
    pub phone_sound_volume: u8,
    /// The battery level that counts as low, in percent (default 15).
    #[serde(default = "default_battery_low_threshold", alias = "battery_low_threshold")]
    pub battery_low_threshold: u8,
    /// How Settings is laid out (#813): "sidebar" (one section at a time,
    /// the default) or "one_page" (every section as a header that opens in
    /// place). Anything else reads as "sidebar".
    pub settings_layout: String,
    /// An update armed the one-time offer to try the one-page Settings.
    pub settings_layout_offer: bool,
    /// The offer was answered or dismissed (or this is a new install): never again.
    pub settings_layout_offer_done: bool,
    /// How big the app draws, in percent of normal ([`UI_SCALES`]). Read when
    /// the app starts.
    #[serde(default = "default_ui_scale", alias = "ui_scale")]
    pub ui_scale: u16,
    /// How big text draws, in percent ([`TEXT_SIZES`]), on top of `ui_scale`.
    #[serde(default = "default_percent")]
    pub text_size: u16,
    /// The app's font: "" for the theme's, "system", or a family name.
    pub font_family: String,
    /// How text is drawn: one of [`TEXT_RENDERINGS`].
    #[serde(default = "default_text_rendering")]
    pub text_rendering: String,
    /// What the phone picture on Home shows: one of [`PHONE_PICTURES`].
    #[serde(default = "default_phone_picture")]
    pub phone_picture: String,
    /// The phones whose screen stays off for mirroring and app windows, by device ID.
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "keep_screen_off")]
    pub keep_screen_off: Vec<String>,
    /// User-assigned nicknames for paired phones by their device ID (hex string).
    #[serde(
        default,
        skip_serializing_if = "std::collections::HashMap::is_empty",
        alias = "device_nicknames"
    )]
    pub device_nicknames: std::collections::HashMap<String, String>,
    /// Apps pinned to the top of Apps (#477), by device ID: package names.
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty", alias = "pinned_apps")]
    pub pinned_apps: std::collections::HashMap<String, Vec<String>>,
    /// Each phone's Home (#476), by device ID, and `default:phone` for the
    /// phones without their own. A layout that can't be read falls back to
    /// the default and is kept once, as `corrupt`.
    #[serde(skip_serializing_if = "crate::home_layout::HomeLayouts::is_empty")]
    pub home_layouts: crate::home_layout::HomeLayouts,
    /// Devices pinned to the sidebar (#873), by device ID, in the user's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "rail_devices")]
    pub rail_devices: Vec<String>,
    /// Order of the movable pages in the sidebar (#1062); empty for the default.
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "rail_pages")]
    pub rail_pages: Vec<String>,
    /// The device the Shelf sends to (#1167), by device ID; unset, the device
    /// the window shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shelf_device: Option<String>,
    pub shelf_controls: ShelfControls,
    /// Last Shelf rectangle in Qt logical screen coordinates: x, y, width, height.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shelf_geometry: Option<[i32; 4]>,
    /// Start when the user signs in. Unset until the user chooses: then an
    /// installed copy starts with Windows and a build run from its folder
    /// doesn't.
    #[serde(skip_serializing_if = "Option::is_none", alias = "start_with_windows")]
    pub start_with_windows: Option<bool>,
    /// Where voice recordings from phones are saved (`None` = `Documents\Nectarlink Recordings`).
    #[serde(skip_serializing_if = "Option::is_none", alias = "recordings_folder")]
    pub recordings_folder: Option<PathBuf>,
    /// Output format for saved voice recordings (`m4a`, `mp3`, `wav`, or `flac`).
    #[serde(alias = "recordings_format")]
    pub recordings_format: RecordingFormat,
    /// Preferred phone for the webcam feature (`None` = first paired phone).
    #[serde(skip_serializing_if = "Option::is_none", alias = "webcam_phone")]
    pub webcam_phone: Option<String>,
    /// Webcam output resolution height (`720`, `1080`, or `2160`).
    #[serde(alias = "webcam_height")]
    pub webcam_height: u32,
    /// Horizontally mirror the webcam video.
    #[serde(alias = "webcam_mirror")]
    pub webcam_mirror: bool,
    /// Turn the phone's torch on when the webcam starts with the back camera (#353).
    #[serde(default)]
    pub webcam_torch: bool,
    /// Where a phone's microphone plays (an output endpoint ID; `None`: a
    /// virtual audio cable if there is one, else the default output).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone_mic_output: Option<String>,
    /// How loud a phone's microphone plays, in percent (50 to 400).
    pub phone_mic_gain: u32,
    /// The microphone a phone call records on this PC (an input endpoint ID;
    /// `None`: Windows' default communications microphone).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_mic: Option<String>,
    /// Which phone camera lens to stream (`"back"` or `"front"`).
    #[serde(default = "default_webcam_camera", alias = "webcam_camera")]
    pub webcam_camera: String,
    /// Webcam input source (`"camera"`, `"screen"`, `"file"` (Windows), `"pc_window"`).
    #[serde(default = "default_webcam_source")]
    pub webcam_source: String,
    /// Local video file path when `webcam_source == "file"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webcam_file: Option<String>,
    /// Days to keep timeline entries before auto-purging (`0` = keep up to max entries).
    #[serde(alias = "timeline_retention_days")]
    pub timeline_retention_days: u32,
    /// Days to keep chat notes before auto-purging (`0` disables this age limit).
    pub chat_retention_days: u32,
    /// Global hotkey to trigger "Take photo with phone" (e.g. `"Ctrl+Alt+C"`, or `""` to disable).
    #[serde(alias = "continuity_photo_hotkey")]
    pub continuity_photo_hotkey: String,
    /// Global hotkey to trigger "Scan document with phone" (e.g. `"Ctrl+Alt+D"`, or `""` to disable).
    #[serde(alias = "continuity_scan_hotkey")]
    pub continuity_scan_hotkey: String,
    /// Global hotkey to open the Command Palette (e.g. `"Ctrl+Alt+Space"`, or `""` to disable).
    #[serde(alias = "command_palette_hotkey")]
    pub command_palette_hotkey: String,
    /// Global hotkey to slide out the Shelf panel at the screen edge (e.g. `"Ctrl+Alt+S"`, or `""` to disable).
    #[serde(alias = "shelf_hotkey")]
    pub shelf_hotkey: String,
    /// The global hotkey that types the newest one-time code is on (off by
    /// default; Windows only for now).
    pub type_otp_hotkey_on: bool,
    /// Its keys (e.g. `"Ctrl+Alt+O"`).
    pub type_otp_hotkey: String,
    /// Whether the localhost HTTP/JSON automation API (`127.0.0.1:<local_api_port>`) is enabled (off by default).
    #[serde(default, alias = "local_api_enabled")]
    pub local_api_enabled: bool,
    /// TCP port on `127.0.0.1` for the localhost automation API.
    #[serde(default = "default_local_api_port", alias = "local_api_port")]
    pub local_api_port: u16,
    /// Whether the local API may also hand out the phone's notifications and
    /// conversations (`GET /v1/notifications`, `GET /v1/messages`); off by default.
    #[serde(default, alias = "local_api_private")]
    pub local_api_private: bool,
    /// Whether AI agents may use NectarLink through MCP, the CLI or the v2
    /// API (off by default; see `crate::agents`).
    pub agent_access_enabled: bool,
    /// Every agent is read-only, whatever its own permissions say.
    pub agent_read_only: bool,
    /// Automatically place small incoming received files onto the Windows clipboard (`CF_HDROP`).
    #[serde(default = "default_true", alias = "clipboard_auto_copy_received_files")]
    pub clipboard_auto_copy_received_files: bool,
    /// Open a single photo or document shared from the phone as soon as it
    /// arrives. Off by default: it's saved in Downloads\Nectarlink either way.
    #[serde(default, alias = "open_shared_files")]
    pub open_shared_files: bool,
    /// Where files received from devices are saved (`None` = `Downloads\Nectarlink`).
    #[serde(skip_serializing_if = "Option::is_none", alias = "received_folder")]
    pub received_folder: Option<PathBuf>,
    /// Show a floating drop pill when dragging files to the screen edge (Windows, off by default).
    #[serde(default, alias = "screen_edge_drop")]
    pub screen_edge_drop: bool,
    /// Which screen edge triggers the file drop pill (`"left"` or `"right"`).
    #[serde(default = "default_edge_drop_side", alias = "screen_edge_drop_side")]
    pub screen_edge_drop_side: String,
    /// Folder sync and photo backup wait while the phone is only reachable
    /// through the relay, which may be using its mobile data.
    #[serde(default, alias = "sync_wifi_only")]
    pub sync_wifi_only: bool,
    /// What password managers mark private also goes to phones.
    #[serde(default, alias = "sync_passwords")]
    pub sync_passwords: bool,
    /// On Linux, scale copied photos' `image/png` clipboard offer to at most
    /// 2048 px on the longest edge; the original JPEG offer stays intact (#1352).
    #[serde(default, alias = "smaller_copied_photo_png")]
    pub smaller_copied_photo_png: bool,
    /// Apps kept out of clipboard history and clipboard sync (#1279), by
    /// executable file name (case-insensitive, Windows).
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "clipboard_excluded_apps")]
    pub clipboard_excluded_apps: Vec<String>,
    /// Apps kept out of clipboard history while still syncing the latest copy
    /// (#1279), by executable file name (case-insensitive, Windows).
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "clipboard_history_excluded_apps")]
    pub clipboard_history_excluded_apps: Vec<String>,
    /// Pausing pop-ups lasts across restarts until it's resumed (#442).
    #[serde(default, alias = "keep_popups_paused")]
    pub keep_popups_paused: bool,
    /// Whether pop-ups were paused, kept only with `keep_popups_paused`.
    #[serde(default, alias = "popups_paused")]
    pub popups_paused: bool,
    /// Use phones' USB debugging (adb) for USB features; off, never ask (#439).
    #[serde(default = "default_true", alias = "usb_debugging")]
    pub usb_debugging: bool,
    /// Reach paired phones over Bluetooth when nothing else does (#313).
    #[serde(default)]
    pub bluetooth_link: bool,
    /// How many days notification history is kept: 1, 3, 7 or 30 (#442).
    #[serde(default = "default_history_days", alias = "notification_history_days")]
    pub notification_history_days: u32,
    /// The Notifications badge counts everything still on the phones, not
    /// only what came since the page was last open (#1104).
    pub notification_badge_all: bool,
    /// "sharper", "smoother" or "adaptive"; anything else is the balanced default. Text, so a
    /// value from a newer version can't stop this file from loading.
    #[serde(default, alias = "mirror_quality")]
    pub mirror_quality: String,
    /// Frames per second for mirroring and app windows: 30, 60, 90 or 120.
    #[serde(default = "default_mirror_fps", alias = "mirror_fps")]
    pub mirror_fps: u32,
    /// Send the PC's clipboard to the phone when control moves to it: the mouse
    /// enters the phone's window, or a remote control session starts.
    #[serde(default = "default_true", alias = "flow_follow_clipboard")]
    pub flow_follow_clipboard: bool,
    /// The phone beside this PC, for its mouse to go over the edge of the
    /// screen to (#107): its device ID. Empty: none.
    #[serde(default, skip_serializing_if = "String::is_empty", alias = "phone_beside")]
    pub phone_beside: String,
    /// Which side of the PC it's on: "left" or "right".
    #[serde(default, skip_serializing_if = "String::is_empty", alias = "phone_beside_side")]
    pub phone_beside_side: String,
    /// Hide the PC's cursor while its mouse is on the phone (or PC) beside it (#1329).
    #[serde(default = "default_true", alias = "hide_cursor_on_phone")]
    pub hide_cursor_on_phone: bool,
    /// Per-device crossing zone and behaviour options for Beside this PC (#1462).
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty", alias = "beside_options")]
    pub beside_options: std::collections::HashMap<String, BesideDeviceOptions>,
    /// Configured one-way / two-way folder synchronization rules.
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "folder_sync_rules")]
    pub folder_sync_rules: Vec<crate::folder_sync::FolderSyncRule>,
    /// How often the PC checks synced folders while files are changing, in seconds (#1335).
    #[serde(default = "default_folder_sync_interval_secs", alias = "folder_sync_interval_secs")]
    pub folder_sync_interval_secs: u32,
    /// Show the optional top-of-screen Nectar Island status pill when phone activity is ongoing.
    #[serde(default, alias = "nectar_island")]
    pub nectar_island: bool,
    /// Trigger Nectar Island for incoming and active phone calls.
    #[serde(default = "default_true", alias = "nectar_island_calls")]
    pub nectar_island_calls: bool,
    /// Trigger Nectar Island for active file transfers.
    #[serde(default = "default_true", alias = "nectar_island_transfers")]
    pub nectar_island_transfers: bool,
    /// Trigger Nectar Island for active media playback.
    #[serde(default = "default_true", alias = "nectar_island_media")]
    pub nectar_island_media: bool,
    /// Trigger Nectar Island for phone notifications.
    #[serde(default, alias = "nectar_island_notifications")]
    pub nectar_island_notifications: bool,
    /// Which edge of the screen the Island sits on (#472): `top` or `bottom`.
    #[serde(default = "default_island_edge", alias = "nectar_island_edge")]
    pub nectar_island_edge: String,
    /// Where the Island sits along its edge (#472): `left`, `center` or `right`.
    #[serde(default = "default_island_position", alias = "nectar_island_position")]
    pub nectar_island_position: String,
    /// The Island always dark (`dark`), or following the app's light or dark
    /// look (`theme`, #325).
    #[serde(default = "default_island_look", alias = "nectar_island_look")]
    pub nectar_island_look: String,
    /// The Island also shows what plays on this PC (#472).
    #[serde(default, alias = "nectar_island_pc_media")]
    pub nectar_island_pc_media: bool,
    /// The Island keeps out of the way (#949): small and letting clicks through
    /// while a window is under it, hidden behind full-screen apps.
    #[serde(default = "default_true", alias = "nectar_island_step_aside")]
    pub nectar_island_step_aside: bool,
    /// When the Island shows (#1310): `always`, `activity` or `brief`
    /// ([`normalize_island_show`]).
    #[serde(default = "default_island_show", alias = "nectar_island_show")]
    pub nectar_island_show: String,
    /// The Island stays the small pill, on any system, until the pointer
    /// rests on it (#1310).
    #[serde(default, alias = "nectar_island_small")]
    pub nectar_island_small: bool,
    /// How big the Island draws, in percent ([`ISLAND_SIZES`]), on top of `ui_scale`.
    #[serde(default = "default_percent")]
    pub nectar_island_size: u16,
    /// On a Mac, Nectar Island in the menu bar: NectarLink's menu bar item
    /// shows what's live (a call's time, a transfer's percentage, a badge for
    /// media) and opens the Island's card under it. On by default; the
    /// floating pill (`nectar_island`) takes its place while that's on.
    #[serde(default = "default_true", alias = "menu_bar_status")]
    pub menu_bar_status: bool,
    /// Configured "When X, Do Y" automation rules.
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "automation_rules")]
    pub automation_rules: Vec<crate::automations::AutomationRule>,
    /// Stream PC system audio to the connected phone (Phone as Speaker / Headphones).
    #[serde(default, alias = "stream_pc_audio_to_phone")]
    pub stream_pc_audio_to_phone: bool,
    /// Phones allowed here to start playing this PC's sound on themselves;
    /// any other asks first on the PC.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pc_audio_phones: Vec<String>,
    /// Expose PC user folders (`Downloads`, `Documents`, `Desktop`, `Pictures`) to paired phones.
    #[serde(default, alias = "share_pc_storage")]
    pub share_pc_storage: bool,
    /// Forward PC notifications to connected phones (privacy-first: off by default).
    #[serde(default, alias = "forward_pc_notifications_to_phone")]
    pub forward_pc_notifications_to_phone: bool,
    /// Allow staying connected over mobile data (LTE/5G) / relay when away from Wi-Fi.
    #[serde(default, alias = "away_mode")]
    pub away_mode: bool,
    /// Interface selected for connections on Linux. Empty uses system routing.
    #[serde(default)]
    pub network_interface: String,
    /// Whether the first-run setup walkthrough has been completed or skipped.
    #[serde(default, alias = "walkthrough_completed")]
    pub walkthrough_completed: bool,
    /// Current step index (0..=6) in the first-run setup walkthrough for resuming after a restart.
    #[serde(default, alias = "walkthrough_step")]
    pub walkthrough_step: u8,
    /// Whether the gentle "What's new" card on Home has been dismissed.
    #[serde(default, alias = "whats_new_dismissed")]
    pub whats_new_dismissed: bool,
    /// The new settings already looked at (#656, `new_settings::NEW` keys).
    pub seen_new_settings: Vec<String>,
    /// Whether the card on Home inviting to try Hive has been answered.
    #[serde(default, alias = "hive_invite_dismissed")]
    pub hive_invite_dismissed: bool,
    /// Whether the one-time ask for a star on GitHub has been answered.
    #[serde(default, alias = "star_prompt_done")]
    pub star_prompt_done: bool,
    /// Updated without having answered it: ask as soon as the window opens.
    #[serde(default, alias = "star_prompt_updated")]
    pub star_prompt_updated: bool,
    /// Minutes the window has been in use, up to when a new install is asked.
    #[serde(default, alias = "star_prompt_minutes")]
    pub star_prompt_minutes: u32,
    /// The ask to join the Discord server ended: joined, or dismissed three times.
    #[serde(default)]
    pub community_prompt_done: bool,
    /// An update armed the ask, for when the window is next in use.
    #[serde(default)]
    pub community_prompt_due: bool,
    /// How many times it was shown.
    #[serde(default)]
    pub community_prompt_count: u32,
    /// When it was last armed (Unix seconds), so it comes at most once a month.
    #[serde(default)]
    pub community_prompt_at: u64,
    /// OBS Studio's WebSocket port, for `obs:` Deck commands.
    pub obs_port: u16,
    /// OBS's WebSocket password, encrypted with Windows DPAPI (base64). Never stored in clear.
    pub obs_password: Option<String>,
    /// Target monitor/screen name or identifier where the main window was last placed.
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "window_screen")]
    pub window_screen: Option<String>,
    /// Last saved main window X offset relative to `window_screen` in logical pixels (`None` = centered default).
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "window_x")]
    pub window_x: Option<i32>,
    /// Last saved main window Y offset relative to `window_screen` in logical pixels (`None` = centered default).
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "window_y")]
    pub window_y: Option<i32>,
    /// Last saved main window normal width in logical pixels.
    #[serde(default = "default_window_width", alias = "window_width")]
    pub window_width: u32,
    /// Last saved main window normal height in logical pixels.
    #[serde(default = "default_window_height", alias = "window_height")]
    pub window_height: u32,
    /// Whether the main window was maximized when last open.
    #[serde(default, alias = "window_maximized")]
    pub window_maximized: bool,
    /// Exclude NectarLink windows from screen sharing and screenshots (Windows 10 2004+).
    #[serde(default, alias = "hide_from_screen_capture")]
    pub hide_from_screen_capture: bool,
    /// The sound file this PC rings with when a phone finds it (`None` is the default sound).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ring_sound: Option<PathBuf>,
    /// Remove cached photo thumbnails and viewer previews as soon as a phone disconnects (#802).
    #[serde(default, alias = "clear_photo_thumbnails_on_disconnect")]
    pub clear_photo_thumbnails_on_disconnect: bool,
}

/// Settings layouts (#813).
pub const SETTINGS_LAYOUT_SIDEBAR: &str = "sidebar";
pub const SETTINGS_LAYOUT_ONE_PAGE: &str = "one_page";

/// The ask to join Discord comes at most once in this long.
pub const COMMUNITY_PROMPT_EVERY_SECS: u64 = 30 * 24 * 60 * 60;
/// And stops for good after it was shown this many times.
pub const COMMUNITY_PROMPT_TIMES: u32 = 3;

impl Settings {
    /// After an update, the ask to join Discord is armed: unless it ended,
    /// was shown three times, or came less than a month ago. Never on a new
    /// install. Whether anything changed.
    pub fn ask_to_join_after_update(&mut self, now_secs: u64) -> bool {
        if self.community_prompt_done
            || self.community_prompt_due
            || self.community_prompt_count >= COMMUNITY_PROMPT_TIMES
            || now_secs.saturating_sub(self.community_prompt_at) < COMMUNITY_PROMPT_EVERY_SECS
        {
            return false;
        }
        self.community_prompt_due = true;
        self.community_prompt_at = now_secs;
        true
    }

    /// After an update, offer the one-page Settings once (#813), unless the
    /// offer was answered already or it's on already. Whether anything changed.
    pub fn offer_settings_layout_after_update(&mut self) -> bool {
        if self.settings_layout_offer_done || self.settings_layout_offer {
            return false;
        }
        if self.settings_layout == SETTINGS_LAYOUT_ONE_PAGE {
            self.settings_layout_offer_done = true;
            return true;
        }
        self.settings_layout_offer = true;
        true
    }

    /// Someone who updated is asked for a star right away, unless they already
    /// answered: an answer stays through every update. Whether anything changed.
    pub fn ask_for_star_after_update(&mut self) -> bool {
        if self.star_prompt_done || self.star_prompt_updated {
            return false;
        }
        self.star_prompt_updated = true;
        true
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Theme::default(),
            seed: "wallpaper".into(),
            color_mode: ColorMode::default(),
            amoled: false,
            backdrop: true,
            fluent_backdrop: default_fluent_backdrop(),
            comb_motion: true,
            close_to_tray: default_close_to_tray(),
            close_choice_made: false,
            tray_one_colour: default_tray_one_colour(),
            tray_icon_default_applied: true,
            tray_left_click: default_tray_left_click(),
            tray_double_click: default_tray_double_click(),
            tray_middle_click: default_tray_middle_click(),
            tray_middle_double_click: default_tray_middle_double_click(),
            tray_wheel: default_tray_wheel(),
            tray_hover: default_tray_hover(),
            media_tray: false,
            media_tray_keep: false,
            media_tray_hover: default_media_tray_hover(),
            media_tray_left_click: default_media_tray_left_click(),
            media_tray_double_click: default_media_tray_double_click(),
            media_tray_middle_click: default_media_tray_middle_click(),
            media_tray_middle_double_click: default_media_tray_middle_double_click(),
            detailed_log: false,
            local_contacts_system: false,
            auto_clipboard: true,
            clipboard_history: true,
            clipboard_move_to_top: true,
            offline_clipboard_retry: default_offline_clipboard_retry(),
            suggest_clipboard_actions: true,
            auto_copy_otp: false,
            clear_copied_otp: true,
            mark_read_on_phone: false,
            show_chat_apps_in_messages: true,
            pause_media_on_call: true,
            call_media: CallMedia::Pause.key().to_owned(),
            call_media_skip_quiet: true,
            exclusive_playback: false,
            discord_presence: false,
            mute_while_watched: true,
            pc_screen_resolution: 0,
            pc_screen_fps: 0,
            own_name: String::new(),
            language: String::new(),
            media_time: "remaining".into(),
            media_view: "player".into(),
            media_layout: "compact".into(),
            media_show_open_app: true,
            media_active_at_bottom: false,
            media_solid_colour: false,
            media_player_order: "auto".into(),
            media_player_custom_order: Vec::new(),
            sync_dnd: false,
            notification_media: CallMedia::Nothing.key().to_owned(),
            enter_sends: false,
            right_click_long_press: false,
            hide_mirror_toolbar: false,
            mirror_toolbar_bottom: false,
            mirror_toolbar_left: false,
            mirror_toolbar_outside: false,
            mirror_toolbar_layout: MirrorToolbarLayout::Top,
            quiet_when_locked: false,
            hold_when_locked: false,
            notification_sound: true,
            send_to_menu: true,
            auto_update: true,
            install_updates: true,
            daily_count: true,
            update_channel: String::new(),
            battery_alerts: true,
            disconnect_alerts: false,
            battery_full_threshold: default_battery_full_threshold(),
            battery_low_threshold: default_battery_low_threshold(),
            phone_sound_buffer_ms: default_sound_buffer_ms(),
            phone_sound_volume: default_phone_sound_volume(),
            ui_scale: default_ui_scale(),
            text_size: default_percent(),
            font_family: String::new(),
            text_rendering: default_text_rendering(),
            phone_picture: default_phone_picture(),
            settings_layout: SETTINGS_LAYOUT_SIDEBAR.into(),
            settings_layout_offer: false,
            settings_layout_offer_done: false,
            keep_screen_off: Vec::new(),
            device_nicknames: std::collections::HashMap::new(),
            pinned_apps: std::collections::HashMap::new(),
            home_layouts: crate::home_layout::HomeLayouts::default(),
            rail_devices: Vec::new(),
            rail_pages: Vec::new(),
            shelf_device: None,
            shelf_controls: ShelfControls::default(),
            shelf_geometry: None,
            start_with_windows: None,
            recordings_folder: None,
            recordings_format: RecordingFormat::default(),
            webcam_phone: None,
            webcam_height: 720,
            webcam_mirror: false,
            webcam_torch: false,
            webcam_camera: default_webcam_camera(),
            webcam_source: default_webcam_source(),
            webcam_file: None,
            phone_mic_output: None,
            phone_mic_gain: crate::phone_mic::DEFAULT_GAIN,
            call_mic: None,
            timeline_retention_days: 90,
            chat_retention_days: 0,
            continuity_photo_hotkey: "Ctrl+Alt+C".into(),
            continuity_scan_hotkey: "Ctrl+Alt+D".into(),
            command_palette_hotkey: "Ctrl+Alt+Space".into(),
            shelf_hotkey: "Ctrl+Alt+S".into(),
            type_otp_hotkey_on: false,
            type_otp_hotkey: DEFAULT_TYPE_OTP_HOTKEY.into(),
            local_api_enabled: false,
            local_api_port: default_local_api_port(),
            local_api_private: false,
            agent_access_enabled: false,
            agent_read_only: false,
            clipboard_auto_copy_received_files: true,
            open_shared_files: false,
            received_folder: None,
            screen_edge_drop: false,
            screen_edge_drop_side: default_edge_drop_side(),
            sync_wifi_only: false,
            sync_passwords: false,
            smaller_copied_photo_png: false,
            clipboard_excluded_apps: Vec::new(),
            clipboard_history_excluded_apps: Vec::new(),
            keep_popups_paused: false,
            popups_paused: false,
            usb_debugging: true,
            bluetooth_link: false,
            notification_history_days: 1,
            notification_badge_all: false,
            mirror_quality: String::new(),
            mirror_fps: 60,
            flow_follow_clipboard: true,
            phone_beside: String::new(),
            phone_beside_side: String::new(),
            hide_cursor_on_phone: true,
            beside_options: std::collections::HashMap::new(),
            folder_sync_rules: Vec::new(),
            folder_sync_interval_secs: default_folder_sync_interval_secs(),
            nectar_island: false,
            nectar_island_calls: true,
            nectar_island_transfers: true,
            nectar_island_media: true,
            nectar_island_notifications: false,
            nectar_island_edge: default_island_edge(),
            nectar_island_position: default_island_position(),
            nectar_island_look: default_island_look(),
            nectar_island_pc_media: false,
            nectar_island_step_aside: true,
            nectar_island_show: default_island_show(),
            nectar_island_small: false,
            nectar_island_size: default_percent(),
            menu_bar_status: true,
            automation_rules: Vec::new(),
            stream_pc_audio_to_phone: false,
            pc_audio_phones: Vec::new(),
            share_pc_storage: false,
            forward_pc_notifications_to_phone: false,
            away_mode: false,
            network_interface: String::new(),
            walkthrough_completed: false,
            walkthrough_step: 0,
            whats_new_dismissed: false,
            seen_new_settings: Vec::new(),
            hive_invite_dismissed: false,
            star_prompt_done: false,
            star_prompt_updated: false,
            star_prompt_minutes: 0,
            community_prompt_done: false,
            community_prompt_due: false,
            community_prompt_count: 0,
            community_prompt_at: 0,
            obs_port: crate::obs::DEFAULT_PORT,
            obs_password: None,
            window_screen: None,
            window_x: None,
            window_y: None,
            window_width: DEFAULT_WINDOW_WIDTH,
            window_height: DEFAULT_WINDOW_HEIGHT,
            window_maximized: false,
            hide_from_screen_capture: false,
            ring_sound: None,
            clear_photo_thumbnails_on_disconnect: false,
        }
    }
}

impl Settings {
    fn path(dir: &Path) -> PathBuf {
        dir.join(FILE_NAME)
    }

    pub fn sanitized(mut self) -> Self {
        self.pc_screen_resolution = sane_pc_screen_resolution(self.pc_screen_resolution);
        self.pc_screen_fps = sane_pc_screen_fps(self.pc_screen_fps);
        self.folder_sync_interval_secs =
            crate::folder_sync::sane_interval_secs(self.folder_sync_interval_secs);
        if !UI_SCALES.contains(&self.ui_scale) {
            self.ui_scale = default_ui_scale();
        }
        if !TEXT_SIZES.contains(&self.text_size) {
            self.text_size = default_percent();
        }
        if !ISLAND_SIZES.contains(&self.nectar_island_size) {
            self.nectar_island_size = default_percent();
        }
        self.font_family = normalize_font_family(&self.font_family);
        self.text_rendering = normalize_text_rendering(&self.text_rendering);
        self.phone_picture = normalize_phone_picture(&self.phone_picture);
        if self.settings_layout != SETTINGS_LAYOUT_ONE_PAGE {
            self.settings_layout = SETTINGS_LAYOUT_SIDEBAR.into();
        }
        if self.settings_layout_offer_done {
            self.settings_layout_offer = false;
        }
        self.fluent_backdrop = normalize_fluent_backdrop(&self.fluent_backdrop);
        self.nectar_island_edge = normalize_island_edge(&self.nectar_island_edge);
        self.nectar_island_show = normalize_island_show(&self.nectar_island_show);
        if self.tray_double_click.trim().is_empty() {
            self.tray_double_click = legacy_tray_double_click(&self.tray_left_click);
        }
        self.tray_left_click = normalize_tray_left_click(&self.tray_left_click);
        self.tray_double_click = normalize_tray_double_click(&self.tray_double_click);
        self.tray_middle_click = normalize_tray_middle_click(&self.tray_middle_click);
        self.tray_middle_double_click = normalize_tray_middle_double_click(&self.tray_middle_double_click);
        self.media_tray_left_click = normalize_media_tray_left_click(&self.media_tray_left_click);
        self.media_tray_double_click = normalize_media_tray_double_click(&self.media_tray_double_click);
        self.media_tray_middle_click = normalize_media_tray_middle_click(&self.media_tray_middle_click);
        self.media_tray_middle_double_click =
            normalize_media_tray_middle_double_click(&self.media_tray_middle_double_click);
        // A file from before #1090 says only whether calls pause media.
        if self.call_media.trim().is_empty() {
            let legacy = if self.pause_media_on_call { CallMedia::Pause } else { CallMedia::Nothing };
            self.call_media = legacy.key().to_owned();
        }
        self.call_media = normalize_call_media(&self.call_media);
        self.notification_media = normalize_notification_media(&self.notification_media);
        self.pause_media_on_call = CallMedia::parse(&self.call_media) == CallMedia::Pause;
        self.tray_wheel = normalize_tray_wheel(&self.tray_wheel);
        self.tray_hover = normalize_tray_hover(&self.tray_hover);
        self.media_tray_hover = normalize_media_tray_hover(&self.media_tray_hover);
        self.webcam_camera = normalize_webcam_camera(&self.webcam_camera);
        self.webcam_source = normalize_webcam_source(&self.webcam_source);
        self.webcam_file = self.webcam_file.take().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty());
        self.media_view = normalize_media_view(&self.media_view);
        self.media_layout = normalize_media_layout(&self.media_layout);
        self.media_player_order = normalize_media_player_order(&self.media_player_order);
        self.media_player_custom_order =
            normalize_player_ids(std::mem::take(&mut self.media_player_custom_order));
        self.screen_edge_drop_side = normalize_edge_drop_side(&self.screen_edge_drop_side);
        self.walkthrough_step = self.walkthrough_step.min(6);
        self.rail_devices = normalize_rail_devices(std::mem::take(&mut self.rail_devices));
        self.rail_pages = normalize_rail_pages(std::mem::take(&mut self.rail_pages));
        let (excluded, history_only) = normalize_clipboard_exclusion_lists(
            std::mem::take(&mut self.clipboard_excluded_apps),
            std::mem::take(&mut self.clipboard_history_excluded_apps),
        );
        self.clipboard_excluded_apps = excluded;
        self.clipboard_history_excluded_apps = history_only;
        self.shelf_device = normalize_shelf_device(self.shelf_device.take());
        self.shelf_controls.normalize();
        self.beside_options = normalize_beside_options(std::mem::take(&mut self.beside_options));
        self.offline_clipboard_retry =
            normalize_offline_clipboard_retry(&self.offline_clipboard_retry).into();
        self.window_screen = self.window_screen.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        self.window_width = self.window_width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH);
        self.window_height = self.window_height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT);
        if self.window_x.is_none() || self.window_y.is_none() {
            self.window_x = None;
            self.window_y = None;
        }
        self
    }

    /// Auto-completes the first-run walkthrough when upgrading from an earlier build
    /// that already has at least one paired phone (`paired_count > 0`) and has not
    /// begun stepping through the walkthrough (`walkthrough_step == 0`).
    pub fn reconcile_walkthrough_for_paired_devices(&mut self, paired_count: usize) -> bool {
        if !self.walkthrough_completed && self.walkthrough_step == 0 && paired_count > 0 {
            self.walkthrough_completed = true;
            true
        } else {
            false
        }
    }

    pub fn apply_runtime(&self) {
        crate::local_contacts::configure(self.local_contacts_system);
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        crate::platform::tray::set_one_colour(self.tray_one_colour);
        set_tray_left_click(&self.tray_left_click);
        set_tray_double_click(&self.tray_double_click);
        set_tray_middle_click(&self.tray_middle_click);
        set_tray_middle_double_click(&self.tray_middle_double_click);
        set_media_tray_left_click(&self.media_tray_left_click);
        set_media_tray_double_click(&self.media_tray_double_click);
        set_media_tray_middle_click(&self.media_tray_middle_click);
        set_media_tray_middle_double_click(&self.media_tray_middle_double_click);
        set_tray_wheel(&self.tray_wheel);
        set_tray_hover(&self.tray_hover);
        set_media_tray_hover(&self.media_tray_hover);
        set_media_tray(self.media_tray, self.media_tray_keep);
        set_clipboard_auto_copy_received_files(self.clipboard_auto_copy_received_files);
        set_open_shared_files(self.open_shared_files);
        set_enter_sends(self.enter_sends);
        set_received_folder(self.received_folder.clone());
        crate::platform::toast::set_sound(self.notification_sound);
        set_screen_edge_drop(self.screen_edge_drop, &self.screen_edge_drop_side);
        set_sync_wifi_only(self.sync_wifi_only);
        set_sync_passwords(self.sync_passwords);
        set_smaller_copied_photo_png(self.smaller_copied_photo_png);
        set_clipboard_exclusion_lists(
            self.clipboard_excluded_apps.clone(),
            self.clipboard_history_excluded_apps.clone(),
        );
        set_keep_popups_paused(self.keep_popups_paused);
        set_usb_debugging(self.usb_debugging);
        crate::platform::bluetooth_link::set_enabled(self.bluetooth_link);
        crate::state::set_history_days(self.notification_history_days);
        set_notification_badge_all(self.notification_badge_all);
        set_mirror_quality(&self.mirror_quality);
        set_mirror_fps(self.mirror_fps);
        set_pc_screen_quality(self.pc_screen_resolution, self.pc_screen_fps);
        set_flow_follow_clipboard(self.flow_follow_clipboard);
        set_hide_cursor_on_phone(self.hide_cursor_on_phone);
        set_beside_options_all(self.beside_options.clone());
        set_phone_beside(&self.phone_beside, &self.phone_beside_side);
        set_folder_sync_rules(self.folder_sync_rules.clone());
        set_folder_sync_interval_secs(self.folder_sync_interval_secs);
        set_obs_settings(
            if self.obs_port == 0 { crate::obs::DEFAULT_PORT } else { self.obs_port },
            self.obs_password.clone(),
        );
        set_nectar_island(self.nectar_island);
        set_nectar_island_calls(self.nectar_island_calls);
        set_menu_bar_status(self.menu_bar_status);
        set_automation_rules(self.automation_rules.clone());
        set_pc_audio_phones(self.pc_audio_phones.clone());
        set_stream_pc_audio_to_phone(self.stream_pc_audio_to_phone);
        set_share_pc_storage(self.share_pc_storage);
        set_forward_pc_notifications_to_phone(self.forward_pc_notifications_to_phone);
        set_away_mode(self.away_mode);
        set_battery_full_threshold(self.battery_full_threshold);
        set_battery_low_threshold(self.battery_low_threshold);
        set_phone_sound_buffer_ms(self.phone_sound_buffer_ms);
        set_phone_sound_volume(self.phone_sound_volume);
        set_keep_screen_off_phones(self.keep_screen_off.clone());
        set_own_name(self.own_name.clone());
        set_device_nicknames(self.device_nicknames.clone());
        set_pinned_apps_all(self.pinned_apps.clone());
        set_home_layouts_all(self.home_layouts.clone());
        set_rail_devices(self.rail_devices.clone());
        set_rail_pages(self.rail_pages.clone());
        set_shelf_device(self.shelf_device.clone());
        set_window_geometry(
            self.window_screen.clone(),
            self.window_x,
            self.window_y,
            self.window_width,
            self.window_height,
            self.window_maximized,
        );
        crate::bridge::native::ffi::set_hide_from_screen_capture(self.hide_from_screen_capture);
        set_ring_sound(self.ring_sound.clone());
        set_clear_photo_thumbnails_on_disconnect(self.clear_photo_thumbnails_on_disconnect);
    }

    /// Loads the settings, falling back to defaults if the file is missing.
    /// A corrupt file is set aside (not deleted) so it can be inspected.
    pub fn load(dir: &Path) -> Settings {
        match Self::read_disk(dir) {
            OnDisk::Read(settings) => *settings,
            OnDisk::Missing => Settings::default(),
            OnDisk::Unreadable(e) => {
                tracing::warn!(error = %e, "can't read settings; using defaults");
                Settings::default()
            }
            OnDisk::Corrupt(e) => {
                tracing::warn!(error = %e, "settings file is corrupt; using defaults");
                Settings::default()
            }
        }
    }

    /// Reads the settings file. A corrupt one is set aside (not deleted) so
    /// it can be inspected.
    fn read_disk(dir: &Path) -> OnDisk {
        let path = Self::path(dir);
        // Security software can hold the file for a moment. Defaults now would
        // be saved over the user's settings, so it's tried again first.
        let mut read = fs::read_to_string(&path);
        for _ in 0..10 {
            match &read {
                Err(e)
                    if e.kind() != std::io::ErrorKind::NotFound
                        && e.kind() != std::io::ErrorKind::InvalidData =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    read = fs::read_to_string(&path);
                }
                _ => break,
            }
        }
        let text = match read {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return OnDisk::Missing,
            Err(e) => return OnDisk::Unreadable(e),
        };
        match serde_json::from_str::<Settings>(&text) {
            Ok(mut settings) => {
                settings.move_tray_icon_default();
                OnDisk::Read(Box::new(settings.sanitized()))
            }
            Err(e) => {
                let _ = fs::rename(&path, path.with_extension("json.corrupt"));
                OnDisk::Corrupt(e)
            }
        }
    }

    /// Settings saves every field, so a Mac that ran NectarLink before the one-color menu bar icon
    /// became the default has `trayOneColour: false` in its file without having chosen it. Once,
    /// on macOS, that is moved to the default; a choice made afterwards is kept.
    fn move_tray_icon_default(&mut self) {
        if !self.tray_icon_default_applied {
            self.tray_icon_default_applied = true;
            if cfg!(target_os = "macos") {
                self.tray_one_colour = default_tray_one_colour();
            }
        }
    }

    /// Saves these settings whole, atomically: a crash mid-write never
    /// leaves a half-written file. The app saves changes instead
    /// ([`Settings::update`], [`save_changes`]), which keep others' changes.
    #[cfg(test)]
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        self.save_locked(dir)?;
        with_store(|store| store.note_saved(dir, self));
        Ok(())
    }

    /// Changes what's saved on disk, read and written under the save lock, so
    /// two changes at once can't undo each other. Every load, change and save
    /// of the file goes through here. Nothing is written when nothing changed.
    /// Changes handed to the writer before this one are saved first, with it.
    ///
    /// Must not be called from inside another update's closure: it takes the
    /// save lock.
    pub fn update(dir: &Path, change: impl FnOnce(&mut Settings)) -> std::io::Result<()> {
        let store = current_store();
        let guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if store.keeps(dir) {
            let (pending, notify) = store.take_pending();
            let result = store.commit_locked(dir, &pending, change);
            #[cfg(test)]
            store.pause_at(Pause::UpdateSaved);
            // Still under the save lock: the writer can't take changes, and
            // have them marked done here, before this save is accounted for.
            store.finish(pending, notify, result.is_ok());
            drop(guard);
            return result;
        }
        let mut settings = Settings::load(dir);
        let before = settings.clone();
        change(&mut settings);
        if settings == before {
            return Ok(());
        }
        settings.save_locked(dir)
    }

    fn save_locked(&self, dir: &Path) -> std::io::Result<()> {
        let path = Self::path(dir);
        let tmp = path.with_extension("json.tmp");
        {
            let mut file = create_private_file(&tmp)?;
            file.write_all(serde_json::to_string_pretty(self)?.as_bytes())?;
            file.sync_all()?;
        }
        fs::rename(&tmp, &path)
    }
}

/// What reading the settings file found.
enum OnDisk {
    Read(Box<Settings>),
    Missing,
    /// It couldn't be read, even after a few tries.
    Unreadable(std::io::Error),
    /// It isn't settings; it was set aside as `.json.corrupt`.
    Corrupt(serde_json::Error),
}

/// Creates (or truncates) a file only this user can read: settings hold the
/// OBS password and the local API token file grants control of the app. On
/// Windows the per-user AppData folder already keeps others out.
pub(crate) fn create_private_file(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    // The mode above only applies to a new file; an older one keeps its own.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_at_once_to_different_settings_both_stay() {
        let dir = tempfile::tempdir().unwrap();
        const ROUNDS: u32 = 50;
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for _ in 0..ROUNDS {
                    Settings::update(dir.path(), |s| s.star_prompt_minutes += 1).unwrap();
                }
            });
            scope.spawn(|| {
                for _ in 0..ROUNDS {
                    Settings::update(dir.path(), |s| s.community_prompt_at += 1).unwrap();
                }
            });
        });
        let saved = Settings::load(dir.path());
        assert_eq!(saved.star_prompt_minutes, ROUNDS);
        assert_eq!(saved.community_prompt_at, u64::from(ROUNDS));
    }

    #[test]
    fn an_update_that_changes_nothing_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        Settings::update(dir.path(), |_| {}).unwrap();
        assert!(!Settings::path(dir.path()).exists());
        Settings::update(dir.path(), |s| s.walkthrough_completed = true).unwrap();
        assert!(Settings::load(dir.path()).walkthrough_completed);
    }

    #[test]
    fn pins_keep_their_order_and_unpin_cleanly() {
        let _store = ScopedStore::new();
        set_pinned_apps_all(std::collections::HashMap::new());
        set_app_pinned("phone", "com.a", true);
        set_app_pinned("phone", "com.b", true);
        set_app_pinned("phone", "com.a", true);
        assert_eq!(pinned_apps("phone"), ["com.b", "com.a"]);
        set_app_pinned("phone", "com.b", false);
        set_app_pinned("phone", "com.a", false);
        assert!(pinned_apps("phone").is_empty());
        assert!(!pinned_apps_all().contains_key("phone"));
        for i in 0..MAX_PINNED_APPS + 5 {
            set_app_pinned("phone", &format!("com.p{i}"), true);
        }
        assert_eq!(pinned_apps("phone").len(), MAX_PINNED_APPS);
        set_pinned_apps_all(std::collections::HashMap::new());
    }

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

    #[cfg(unix)]
    #[test]
    fn settings_and_token_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        // A leftover file from before keeps its mode unless it's reset.
        let leftover = dir.path().join("settings.json.tmp");
        fs::write(&leftover, "{}").unwrap();
        fs::set_permissions(&leftover, fs::Permissions::from_mode(0o644)).unwrap();
        Settings::default().save(dir.path()).unwrap();
        let mode = fs::metadata(Settings::path(dir.path())).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let token = crate::local_api::write_token_file(dir.path(), 1234, &"a".repeat(64)).unwrap();
        assert_eq!(fs::metadata(token).unwrap().permissions().mode() & 0o777, 0o600);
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
        def.apply_runtime();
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
            close_to_tray: false,
            close_choice_made: true,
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
            clear_copied_otp: false,
            mark_read_on_phone: true,
            show_chat_apps_in_messages: false,
            pause_media_on_call: false,
            call_media: "lower".into(),
            call_media_skip_quiet: false,
            exclusive_playback: true,
            discord_presence: true,
            mute_while_watched: false,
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
            phone_picture: "wallpaper".into(),
            keep_screen_off: vec!["abc".to_owned()],
            device_nicknames: std::collections::HashMap::from([("abc".to_owned(), "Work phone".to_owned())]),
            pinned_apps: std::collections::HashMap::from([(
                "abc".to_owned(),
                vec!["com.example.notes".to_owned()],
            )]),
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
        assert!(
            fs::read_to_string(dir.path().join(FILE_NAME)).unwrap().contains("\"mediaSolidColour\": true")
        );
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
    fn missing_fields_take_defaults_and_corrupt_files_are_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "graphite" }"#).unwrap();
        let loaded = Settings::load(dir.path());
        assert_eq!(loaded.theme, Theme::Graphite);
        assert_eq!(loaded.seed, "wallpaper");

        fs::write(dir.path().join(FILE_NAME), "{ not json").unwrap();
        assert_eq!(Settings::load(dir.path()), Settings::default());
        assert!(dir.path().join("desktop-settings.json.corrupt").exists());
    }

    #[test]
    fn loads_every_historical_settings_json_from_git_history() {
        let dir = tempfile::tempdir().unwrap();

        // 1. Commit d16a106 (initial desktop app: theme, seed, colorMode, backdrop, closeToTray)
        let snap_d16a106 = r#"{
            "theme": "bloom",
            "seed": "honey",
            "colorMode": "dark",
            "backdrop": false,
            "closeToTray": false
        }"#;
        fs::write(dir.path().join(FILE_NAME), snap_d16a106).unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.theme, Theme::Bloom);
        assert_eq!(s.seed, "honey");
        assert_eq!(s.color_mode, ColorMode::Dark);
        assert!(!s.backdrop);
        assert!(!s.close_to_tray);
        // A file saved before the setting existed takes the platform's default.
        assert_eq!(s.tray_one_colour, cfg!(target_os = "macos"));
        assert!(s.auto_clipboard);
        assert!(!s.local_api_enabled);
        assert_eq!(s.local_api_port, 53320);

        // 2. Commit 351fa06 (+ autoClipboard) & c1a04dd (+ sendToMenu) & 4659bd9 (+ startWithWindows)
        let snap_4659bd9 = r#"{
            "theme": "graphite",
            "seed": "wallpaper",
            "colorMode": "light",
            "backdrop": true,
            "closeToTray": true,
            "autoClipboard": false,
            "sendToMenu": false,
            "startWithWindows": true
        }"#;
        fs::write(dir.path().join(FILE_NAME), snap_4659bd9).unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.theme, Theme::Graphite);
        assert_eq!(s.color_mode, ColorMode::Light);
        assert!(!s.auto_clipboard);
        assert!(!s.send_to_menu);
        assert_eq!(s.start_with_windows, Some(true));

        // 3. Commit 636da6f (+ autoUpdate) & 7a26adf (+ batteryAlerts) & f287fb8 (+ recordingsFolder, recordingsFormat)
        let snap_f287fb8 = r#"{
            "theme": "bloom",
            "seed": "sage",
            "colorMode": "system",
            "backdrop": true,
            "closeToTray": true,
            "autoClipboard": true,
            "sendToMenu": true,
            "autoUpdate": false,
            "batteryAlerts": false,
            "recordingsFolder": "C:\\Users\\Test\\Recordings",
            "recordingsFormat": "flac"
        }"#;
        fs::write(dir.path().join(FILE_NAME), snap_f287fb8).unwrap();
        let s = Settings::load(dir.path());
        assert!(!s.auto_update);
        assert!(!s.battery_alerts);
        assert_eq!(s.recordings_folder, Some(PathBuf::from(r"C:\Users\Test\Recordings")));
        assert_eq!(s.recordings_format, RecordingFormat::Flac);

        // 4. Commit 45b5681 (+ webcamPhone, webcamHeight, webcamMirror)
        let snap_45b5681 = r#"{
            "theme": "bloom",
            "seed": "wallpaper",
            "colorMode": "system",
            "backdrop": true,
            "closeToTray": true,
            "autoClipboard": true,
            "sendToMenu": true,
            "autoUpdate": true,
            "batteryAlerts": true,
            "recordingsFormat": "mp3",
            "webcamPhone": "abababababababababababababababababababababababababababababababab",
            "webcamHeight": 1080,
            "webcamMirror": true
        }"#;
        fs::write(dir.path().join(FILE_NAME), snap_45b5681).unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.webcam_height, 1080);
        assert!(s.webcam_mirror);
        assert_eq!(s.recordings_format, RecordingFormat::Mp3);

        // 5. Commit e9176d5 (+ clipboardHistory, autoCopyOtp, pauseMediaOnCall, syncDnd) & 9520c59 (+ suggestClipboardActions)
        let snap_9520c59 = r#"{
            "theme": "bloom",
            "seed": "lavender",
            "colorMode": "dark",
            "backdrop": true,
            "closeToTray": true,
            "autoClipboard": true,
            "clipboardHistory": false,
            "suggestClipboardActions": false,
            "autoCopyOtp": true,
            "pauseMediaOnCall": false,
            "syncDnd": true,
            "sendToMenu": true,
            "autoUpdate": true,
            "batteryAlerts": true,
            "recordingsFormat": "wav",
            "webcamHeight": 720,
            "webcamMirror": false
        }"#;
        fs::write(dir.path().join(FILE_NAME), snap_9520c59).unwrap();
        let s = Settings::load(dir.path());
        assert!(!s.clipboard_history);
        assert!(!s.suggest_clipboard_actions);
        assert!(s.auto_copy_otp);
        assert!(s.clear_copied_otp, "a code copied automatically is cleared unless turned off");
        assert!(!s.type_otp_hotkey_on);
        assert!(!s.pause_media_on_call);
        assert_eq!(s.call_media, "nothing", "media that didn't pause for calls is left alone");
        assert!(s.call_media_skip_quiet);
        assert!(s.sync_dnd);

        // 6. Commit 9e2154b (+ timelineRetentionDays) & 70da2e8 (+ continuity/palette hotkeys) & ebe0012 (+ shelfHotkey)
        let snap_ebe0012 = r#"{
            "theme": "graphite",
            "seed": "phone",
            "colorMode": "dark",
            "backdrop": false,
            "closeToTray": true,
            "autoClipboard": true,
            "clipboardHistory": true,
            "suggestClipboardActions": true,
            "autoCopyOtp": false,
            "pauseMediaOnCall": true,
            "syncDnd": false,
            "sendToMenu": true,
            "autoUpdate": true,
            "batteryAlerts": true,
            "recordingsFormat": "m4a",
            "webcamHeight": 1080,
            "webcamMirror": false,
            "timelineRetentionDays": 365,
            "continuityPhotoHotkey": "Ctrl+Shift+C",
            "continuityScanHotkey": "Ctrl+Shift+D",
            "commandPaletteHotkey": "Ctrl+Alt+Space",
            "shelfHotkey": "Ctrl+Alt+S"
        }"#;
        fs::write(dir.path().join(FILE_NAME), snap_ebe0012).unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.theme, Theme::Graphite);
        assert_eq!(s.seed, "phone");
        assert_eq!(s.timeline_retention_days, 365);
        assert_eq!(s.continuity_photo_hotkey, "Ctrl+Shift+C");
        assert_eq!(s.continuity_scan_hotkey, "Ctrl+Shift+D");
        assert_eq!(s.command_palette_hotkey, "Ctrl+Alt+Space");
        assert_eq!(s.shelf_hotkey, "Ctrl+Alt+S");
        assert!(!s.local_api_enabled);
        assert_eq!(s.local_api_port, 53320);

        // 7. Legacy snake_case & unknown extra fields from early prototypes (f3bf03d, 7f276f2, 8d46bb6, f26b368, 0f5b58a, ef738f1, fa9ddca)
        let legacy_snake = r#"{
            "theme": "graphite",
            "accent": "ocean",
            "download_dir": "C:\\Downloads",
            "start_with_windows": true,
            "start_minimized": false,
            "close_to_tray": false,
            "clipboard_sync": false,
            "clipboard_images": true,
            "notifications": true,
            "quiet_hours_enabled": false,
            "blocked_apps": ["com.example.spam"],
            "smart_otp": true,
            "smart_otp_auto_copy": true,
            "auto_pause_media": false,
            "auto_mute_on_call": false,
            "webcam_resolution": "1080p",
            "webcam_fps": 30,
            "away_mode": true,
            "relay_url": null,
            "localsend": false,
            "shelf_enabled": true,
            "handoff_links": true,
            "universal_input_edge": "right",
            "onboarding_completed": true,
            "dismissed_banners": [],
            "collapsed_notif_apps": []
        }"#;
        fs::write(dir.path().join(FILE_NAME), legacy_snake).unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.theme, Theme::Graphite);
        assert_eq!(s.seed, "ocean");
        assert_eq!(s.start_with_windows, Some(true));
        assert!(!s.close_to_tray);
        assert!(!s.auto_clipboard);
        assert!(s.auto_copy_otp);
        assert!(!s.pause_media_on_call);
        assert_eq!(s.call_media, "nothing");

        // 8. Empty `{}` object and unknown legacy enum values (`"theme": "sepia"`, `"accent": "ultraviolet"`)
        // A settings file, even an empty one, is an existing install: the
        // first close doesn't ask (#814).
        fs::write(dir.path().join(FILE_NAME), "{}").unwrap();
        assert_eq!(Settings::load(dir.path()), Settings { close_choice_made: true, ..Settings::default() });

        let unknown_enums = r#"{
            "theme": "sepia",
            "accent": "ultraviolet",
            "colorMode": "solarized",
            "recordingsFormat": "ogg"
        }"#;
        fs::write(dir.path().join(FILE_NAME), unknown_enums).unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.theme, Theme::Bloom);
        assert_eq!(s.seed, "ultraviolet");
        assert_eq!(s.color_mode, ColorMode::System);
        assert_eq!(s.recordings_format, RecordingFormat::M4a);

        // 9. 0.1.7 (+ homeLayouts, #476): a layout that can't be read costs only
        // itself, and a file from before has none (every phone gets the default).
        let snap_home = r#"{
            "theme": "bloom",
            "homeLayouts": {
                "0a0b": { "v": 1, "columns": 1, "cards": [
                    { "id": "device", "lane": 0, "size": "s" },
                    { "id": "notifications", "lane": 0, "size": "l", "wide": true }
                ] },
                "0c0d": { "v": 1, "cards": "broken" }
            }
        }"#;
        fs::write(dir.path().join(FILE_NAME), snap_home).unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.theme, Theme::Bloom);
        let catalog = crate::home_layout::Catalog::phone();
        let saved = s.home_layouts.get("0a0b", &catalog);
        assert_eq!(saved.columns, 1);
        assert_eq!(saved.card("device").unwrap().size, crate::home_layout::Size::S);
        assert!(saved.card("notifications").unwrap().wide);
        // Saved in columns, it comes onto the free-form grid as it looked:
        // one column is every column of the grid.
        assert_eq!(saved.grid, crate::home_layout::GRID_COLUMNS);
        assert!(saved.cards.iter().all(|c| (c.x, c.w) == (0, crate::home_layout::GRID_COLUMNS)));
        // The cards the file didn't have come back after their neighbors, with a New pill.
        assert!(saved.card("chat").unwrap().fresh);
        assert_eq!(saved.cards.len(), catalog.default.cards.len());
        assert_eq!(s.home_layouts.get("0c0d", &catalog), catalog.default);
        assert_eq!(s.home_layouts.corrupt.as_deref(), Some(r#"{"cards":"broken","v":1}"#));
        assert!(Settings::default().home_layouts.is_empty());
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
    fn keep_screen_off_adds_and_removes_a_phone_once() {
        let on = with_keep_screen_off(vec!["a".into()], "b", true);
        assert_eq!(on, ["a", "b"]);
        assert_eq!(with_keep_screen_off(on.clone(), "b", true), ["a", "b"]);
        assert_eq!(with_keep_screen_off(on, "a", false), ["b"]);
    }

    #[test]
    fn pinning_to_the_sidebar_appends_once_up_to_the_cap() {
        let list = with_rail_pinned(Vec::new(), "aaa", true);
        let list = with_rail_pinned(list, "bbb", true);
        assert_eq!(list, ["aaa", "bbb"]);
        assert_eq!(with_rail_pinned(list.clone(), "aaa", true), ["aaa", "bbb"], "no duplicates");
        assert_eq!(with_rail_pinned(list.clone(), "aaa", false), ["bbb"]);
        assert_eq!(
            with_rail_pinned(list.clone(), "zzz", false),
            ["aaa", "bbb"],
            "unknown IDs change nothing"
        );
        assert_eq!(with_rail_pinned(list.clone(), "", true), ["aaa", "bbb"], "not a device ID");
        assert_eq!(with_rail_pinned(list, "a/b", true), ["aaa", "bbb"], "not a device ID");

        let mut full = Vec::new();
        for i in 0..MAX_RAIL_DEVICES + 3 {
            full = with_rail_pinned(full, &format!("dev{i}"), true);
        }
        assert_eq!(full.len(), MAX_RAIL_DEVICES);
        assert_eq!(full.last().map(String::as_str), Some(format!("dev{}", MAX_RAIL_DEVICES - 1).as_str()));
    }

    #[test]
    fn moving_a_pinned_device_keeps_it_inside_the_list() {
        let list = || vec!["a".to_owned(), "b".to_owned(), "c".to_owned(), "d".to_owned()];
        assert_eq!(with_rail_moved(list(), "c", 0), ["c", "a", "b", "d"]);
        assert_eq!(with_rail_moved(list(), "a", 3), ["b", "c", "d", "a"]);
        assert_eq!(with_rail_moved(list(), "a", 1), ["b", "a", "c", "d"]);
        assert_eq!(with_rail_moved(list(), "b", 99), ["a", "c", "d", "b"], "past the end goes last");
        assert_eq!(with_rail_moved(list(), "b", 1), list(), "same place");
        assert_eq!(with_rail_moved(list(), "x", 0), list(), "not pinned");
    }

    #[test]
    fn unpaired_devices_drop_out_only_once_the_device_list_is_known() {
        let list = vec!["a".to_owned(), "gone".to_owned(), "b".to_owned()];
        let paired = ["b".to_owned(), "a".to_owned()];
        assert_eq!(rail_devices_among(list.clone(), &paired), ["a", "b"], "the user's order stays");
        assert_eq!(rail_devices_among(list.clone(), &[]), list, "nothing loaded yet: nothing dropped");
    }

    #[test]
    fn the_pinned_list_is_cleaned_up_when_read() {
        let mut raw =
            vec![" abc ".to_owned(), "abc".to_owned(), String::new(), "../x".to_owned(), "x".repeat(65)];
        raw.extend((0..MAX_RAIL_DEVICES + 2).map(|i| format!("dev{i}")));
        let kept = normalize_rail_devices(raw);
        assert_eq!(kept.len(), MAX_RAIL_DEVICES);
        assert_eq!(kept[0], "abc");
        assert_eq!(kept[1], "dev0");

        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE_NAME), r#"{ "railDevices": ["b", "a", "b", "", "no spaces"] }"#)
            .unwrap();
        assert_eq!(Settings::load(dir.path()).rail_devices, ["b", "a"]);
        fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
        assert!(Settings::load(dir.path()).rail_devices.is_empty(), "a file from before #873 pins nothing");

        Settings::default().save(dir.path()).unwrap();
        let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(!text.contains("railDevices"), "nothing pinned leaves it out of the file");
        let pinned = Settings { rail_devices: vec!["b".into(), "a".into()], ..Settings::default() };
        pinned.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()).rail_devices, ["b", "a"], "order kept");
    }

    #[test]
    fn rail_pages_order_is_normalized_moved_and_persisted() {
        assert_eq!(effective_rail_pages(&[]), DEFAULT_RAIL_PAGES);
        assert!(is_default_rail_pages(&[]));
        assert!(
            normalize_rail_pages(DEFAULT_RAIL_PAGES.iter().map(|s| (*s).to_owned()).collect()).is_empty()
        );

        // Unknown, duplicate, and pinned keys are stripped; missing defaults append in order.
        let cleaned = normalize_rail_pages(vec![
            "home".into(),
            "Photos".into(),
            "photos".into(),
            "bogus".into(),
            "settings".into(),
            "messages".into(),
        ]);
        assert_eq!(cleaned, ["photos", "messages", "notifications", "calls", "apps", "deck", "guide"]);

        // Moving a movable page reorders; moving it back restores default (empty).
        let moved = with_rail_page_moved(Vec::new(), "photos", 0);
        assert_eq!(moved, ["photos", "notifications", "messages", "calls", "apps", "deck", "guide"]);
        assert!(!is_default_rail_pages(&moved));
        let back = with_rail_page_moved(moved.clone(), "photos", 3);
        assert!(back.is_empty(), "moving back to default stores empty");

        // Pinned or unknown pages do not move.
        assert_eq!(with_rail_page_moved(moved.clone(), "home", 4), moved);
        assert_eq!(with_rail_page_moved(moved.clone(), "settings", 0), moved);
        assert_eq!(with_rail_page_moved(moved.clone(), "unknown", 2), moved);

        // Disk round-trip: default omits the key, custom order persists.
        let dir = tempfile::tempdir().unwrap();
        Settings::default().save(dir.path()).unwrap();
        let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(!text.contains("railPages"), "default order stays out of the file");

        let custom = Settings { rail_pages: moved.clone(), ..Settings::default() };
        custom.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()).rail_pages, moved, "custom order survives restart");

        // Hand-edited partial list on disk fills in the rest without losing the user's order.
        fs::write(dir.path().join(FILE_NAME), r#"{ "railPages": ["deck", "home", "calls", "deck"] }"#)
            .unwrap();
        assert_eq!(
            Settings::load(dir.path()).rail_pages,
            ["deck", "calls", "notifications", "messages", "photos", "apps", "guide"]
        );
    }

    #[test]
    fn the_shelf_device_is_kept_only_when_it_can_be_a_device_id() {
        assert_eq!(normalize_shelf_device(Some(" abc ".into())), Some("abc".into()));
        assert_eq!(normalize_shelf_device(Some(String::new())), None);
        assert_eq!(normalize_shelf_device(Some("../x".into())), None);
        assert_eq!(normalize_shelf_device(Some("x".repeat(65))), None);
        assert_eq!(normalize_shelf_device(None), None);

        let dir = tempfile::tempdir().unwrap();
        Settings::default().save(dir.path()).unwrap();
        let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(!text.contains("shelfDevice"), "none picked leaves it out of the file");
        assert_eq!(Settings::load(dir.path()).shelf_device, None, "a file from before #1167 picks none");

        fs::write(dir.path().join(FILE_NAME), r#"{ "shelfDevice": "no spaces" }"#).unwrap();
        assert_eq!(Settings::load(dir.path()).shelf_device, None);
        let picked = Settings { shelf_device: Some("abc".into()), ..Settings::default() };
        picked.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()).shelf_device, Some("abc".into()));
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
    fn a_saved_color_tile_moves_to_the_menu_bar_default_once_on_a_mac() {
        let dir = tempfile::tempdir().unwrap();
        // Saved before the default changed: every field was written, this one included.
        fs::write(dir.path().join(FILE_NAME), r#"{"trayOneColour": false}"#).unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.tray_one_colour, cfg!(target_os = "macos"));
        assert!(s.tray_icon_default_applied);
        // The choice made afterwards, saved with the marker, is kept.
        fs::write(dir.path().join(FILE_NAME), r#"{"trayOneColour": false, "trayIconDefaultApplied": true}"#)
            .unwrap();
        assert!(!Settings::load(dir.path()).tray_one_colour);
        // No file: the default, already moved.
        let fresh = tempfile::tempdir().unwrap();
        let d = Settings::load(fresh.path());
        assert_eq!(d.tray_one_colour, cfg!(target_os = "macos"));
        assert!(d.tray_icon_default_applied);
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
    fn tray_action_defaults_keep_existing_behavior() {
        let dir = tempfile::tempdir().unwrap();
        // Legacy settings file without any tray action keys.
        fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
        let loaded = Settings::load(dir.path());
        assert_eq!(loaded.tray_left_click, "open");
        assert_eq!(loaded.tray_double_click, "open");
        assert_eq!(loaded.tray_middle_click, "none");
        assert_eq!(loaded.tray_middle_double_click, "none");
        assert_eq!(loaded.tray_wheel, "none");
        assert_eq!(loaded.tray_hover, "off");
        assert_eq!(Settings::default().tray_double_click, "open");
        assert_eq!(Settings::default().tray_middle_double_click, "none");

        // Unknown values sanitize back to the safe defaults.
        fs::write(
            dir.path().join(FILE_NAME),
            r#"{ "trayLeftClick": "bogus", "trayDoubleClick": "bogus", "trayMiddleClick": "bogus", "trayMiddleDoubleClick": "bogus", "trayWheel": "bogus", "trayHover": "bogus" }"#,
        )
        .unwrap();
        let sanitized = Settings::load(dir.path());
        assert_eq!(sanitized.tray_left_click, "open");
        assert_eq!(sanitized.tray_double_click, "open");
        assert_eq!(sanitized.tray_middle_click, "none");
        assert_eq!(sanitized.tray_middle_double_click, "none");
        assert_eq!(sanitized.tray_wheel, "none");
        assert_eq!(sanitized.tray_hover, "off");

        // Valid values round-trip cleanly.
        let custom = Settings {
            tray_left_click: "flyout".into(),
            tray_double_click: "send_files".into(),
            tray_middle_click: "play_pause".into(),
            tray_middle_double_click: "toggle_window".into(),
            tray_wheel: "volume".into(),
            tray_hover: "flyout".into(),
            ..Default::default()
        };
        custom.save(dir.path()).unwrap();
        let reloaded = Settings::load(dir.path());
        assert_eq!(reloaded.tray_left_click, "flyout");
        assert_eq!(reloaded.tray_double_click, "send_files");
        assert_eq!(reloaded.tray_middle_click, "play_pause");
        assert_eq!(reloaded.tray_middle_double_click, "toggle_window");
        assert_eq!(reloaded.tray_wheel, "volume");
        assert_eq!(reloaded.tray_hover, "flyout");
    }

    #[test]
    fn every_tray_click_takes_every_action() {
        let keys = [
            "open",
            "toggle_window",
            "command_palette",
            "flyout",
            "shelf",
            "send_files",
            "mirror",
            "menu",
            "play_pause",
            "previous",
            "next",
            "player_app",
            "page:messages",
            "page:calls",
            "page:notifications",
            "page:photos",
            "page:apps",
            "page:deck",
            "none",
        ];
        assert_eq!(keys.len(), TrayClickAction::ALL.len());
        for key in keys {
            assert_eq!(TrayClickAction::parse(key).map(TrayClickAction::key), Some(key));
            assert_eq!(normalize_tray_left_click(key), key);
            assert_eq!(normalize_tray_double_click(key), key);
            assert_eq!(normalize_tray_middle_click(&key.to_uppercase()), key);
            assert_eq!(normalize_tray_middle_double_click(key), key);
            assert_eq!(normalize_media_tray_left_click(key), key);
            assert_eq!(normalize_media_tray_double_click(key), key);
            assert_eq!(normalize_media_tray_middle_click(key), key);
            assert_eq!(normalize_media_tray_middle_double_click(key), key);
        }
        assert_eq!(TrayClickAction::parse(" Mirror "), Some(TrayClickAction::Mirror));
        assert_eq!(TrayClickAction::parse("volume"), None);
        assert_eq!(TrayClickAction::parse("page:settings"), None);
        assert_eq!(normalize_tray_double_click("bogus"), "open");
        assert_eq!(normalize_tray_middle_click(""), "none");
        assert_eq!(normalize_tray_middle_double_click("bogus"), "none");
        // The live value is read back by its place in the list.
        for (i, action) in TrayClickAction::ALL.iter().enumerate() {
            assert_eq!(*action as usize, i);
            // Only the page jumps name a page, and each its own.
            match action.page() {
                Some(page) => assert_eq!(action.key(), format!("page:{page}")),
                None => assert!(!action.key().starts_with("page:"), "{}", action.key()),
            }
        }
    }

    #[test]
    fn the_media_tray_hover_keeps_now_playing_and_is_its_own() {
        let dir = tempfile::tempdir().unwrap();
        // A file from before #1241: the media icon opened Now playing on hover.
        fs::write(dir.path().join(FILE_NAME), r#"{ "mediaTray": true, "trayHover": "off" }"#).unwrap();
        let old = Settings::load(dir.path());
        assert_eq!(old.media_tray_hover, "flyout");
        assert_eq!(old.tray_hover, "off", "the main icon's hover stays off");
        assert_eq!(Settings::default().media_tray_hover, "flyout");
        assert_eq!(Settings::default().tray_hover, "off");

        // Anything unknown is Now playing, as before the setting.
        fs::write(dir.path().join(FILE_NAME), r#"{ "mediaTrayHover": "bogus" }"#).unwrap();
        assert_eq!(Settings::load(dir.path()).media_tray_hover, "flyout");
        assert_eq!(normalize_media_tray_hover(""), "flyout");
        assert_eq!(normalize_media_tray_hover(" OFF "), "off");
        assert_eq!(parse_media_tray_hover("off"), TrayHoverAction::Off);
        assert_eq!(parse_media_tray_hover("flyout"), TrayHoverAction::Flyout);

        // Off round-trips, apart from the main icon's.
        let custom =
            Settings { media_tray_hover: "off".into(), tray_hover: "flyout".into(), ..Settings::default() };
        custom.save(dir.path()).unwrap();
        let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(text.contains("\"mediaTrayHover\": \"off\""), "{text}");
        let reloaded = Settings::load(dir.path());
        assert_eq!(reloaded.media_tray_hover, "off");
        assert_eq!(reloaded.tray_hover, "flyout");
    }

    #[test]
    fn the_media_tray_clicks_keep_what_they_did_and_add_previous() {
        let dir = tempfile::tempdir().unwrap();
        // A file from before #1100: play or pause, next, and now previous on a middle double-click.
        fs::write(dir.path().join(FILE_NAME), r#"{ "mediaTray": true }"#).unwrap();
        let old = Settings::load(dir.path());
        assert_eq!(old.media_tray_left_click, "play_pause");
        assert_eq!(old.media_tray_double_click, "play_pause", "one click never waits");
        assert_eq!(old.media_tray_middle_click, "next");
        assert_eq!(old.media_tray_middle_double_click, "previous");
        let def = Settings::default();
        assert_eq!(
            [
                def.media_tray_left_click.as_str(),
                def.media_tray_double_click.as_str(),
                def.media_tray_middle_click.as_str(),
                def.media_tray_middle_double_click.as_str(),
            ],
            ["play_pause", "play_pause", "next", "previous"]
        );
        // The main icon's clicks are their own.
        assert_eq!(def.tray_left_click, "open");

        fs::write(
            dir.path().join(FILE_NAME),
            r#"{ "mediaTrayLeftClick": "bogus", "mediaTrayDoubleClick": "", "mediaTrayMiddleClick": "bogus", "mediaTrayMiddleDoubleClick": "bogus" }"#,
        )
        .unwrap();
        let sanitized = Settings::load(dir.path());
        assert_eq!(sanitized.media_tray_left_click, "play_pause");
        assert_eq!(sanitized.media_tray_double_click, "play_pause");
        assert_eq!(sanitized.media_tray_middle_click, "next");
        assert_eq!(sanitized.media_tray_middle_double_click, "previous");

        let custom = Settings {
            media_tray_left_click: "player_app".into(),
            media_tray_double_click: "flyout".into(),
            media_tray_middle_click: "next".into(),
            media_tray_middle_double_click: "none".into(),
            ..Settings::default()
        };
        custom.save(dir.path()).unwrap();
        let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(text.contains("\"mediaTrayLeftClick\": \"player_app\""), "{text}");
        let reloaded = Settings::load(dir.path());
        assert_eq!(reloaded.media_tray_left_click, "player_app");
        assert_eq!(reloaded.media_tray_double_click, "flyout");
        assert_eq!(reloaded.media_tray_middle_click, "next");
        assert_eq!(reloaded.media_tray_middle_double_click, "none");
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
        fs::write(dir.path().join(FILE_NAME), r#"{ "pauseMediaOnCall": true, "callMedia": "lower" }"#)
            .unwrap();
        let lower = Settings::load(dir.path());
        assert_eq!(lower.call_media, "lower");
        assert!(!lower.pause_media_on_call);
        fs::write(dir.path().join(FILE_NAME), r#"{ "pauseMediaOnCall": false, "callMedia": "bogus" }"#)
            .unwrap();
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
    fn a_double_click_from_before_914_keeps_what_it_did() {
        let dir = tempfile::tempdir().unwrap();
        // A left-click on Now playing: a double-click added nothing, and one click mustn't wait.
        fs::write(dir.path().join(FILE_NAME), r#"{ "trayLeftClick": "flyout" }"#).unwrap();
        let old = Settings::load(dir.path());
        assert_eq!(old.tray_double_click, "none");
        // A middle-click kept running at once: a middle double-click does nothing.
        assert_eq!(old.tray_middle_double_click, "none");
        // A left-click that opened NectarLink: a double-click opened it too.
        fs::write(dir.path().join(FILE_NAME), r#"{ "trayLeftClick": "open" }"#).unwrap();
        assert_eq!(Settings::load(dir.path()).tray_double_click, "open");
        // Once chosen, the choice is kept whatever the left-click does.
        fs::write(dir.path().join(FILE_NAME), r#"{ "trayLeftClick": "flyout", "trayDoubleClick": "open" }"#)
            .unwrap();
        assert_eq!(Settings::load(dir.path()).tray_double_click, "open");
    }

    #[test]
    fn received_files_go_to_the_default_until_a_folder_is_chosen() {
        let default = PathBuf::from("Downloads").join("Nectarlink");
        assert_eq!(pick_received_folder(None, default.clone()), (default.clone(), false));
        assert_eq!(
            pick_received_folder(Some(Path::new("")), default.clone()),
            (default, false),
            "an empty path is no choice"
        );
    }

    #[test]
    fn received_files_go_to_the_chosen_folder_while_it_takes_files() {
        let dir = tempfile::tempdir().unwrap();
        let default = dir.path().join("default");
        let (picked, passed_over) = pick_received_folder(Some(dir.path()), default);
        assert_eq!(picked, dir.path());
        assert!(!passed_over);
        let left: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert!(left.is_empty(), "the check leaves nothing behind");
    }

    #[test]
    fn a_missing_or_unusable_folder_falls_back_to_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let default = dir.path().join("default");
        let missing = dir.path().join("unplugged drive");
        assert_eq!(pick_received_folder(Some(&missing), default.clone()), (default.clone(), true));

        let file = dir.path().join("notes.txt");
        fs::write(&file, b"not a folder").unwrap();
        assert_eq!(pick_received_folder(Some(&file), default.clone()), (default.clone(), true));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked = dir.path().join("locked");
            fs::create_dir(&locked).unwrap();
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
            // Root writes anywhere; the check only means something for others.
            if fs::write(locked.join("probe"), b"").is_err() {
                assert_eq!(pick_received_folder(Some(&locked), default.clone()), (default, true));
            }
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn the_received_folder_is_kept_only_when_chosen() {
        let chosen: Settings = serde_json::from_str(r#"{ "receivedFolder": "D:\\Phone" }"#).unwrap();
        assert_eq!(chosen.received_folder, Some(PathBuf::from(r"D:\Phone")));
        let json = serde_json::to_string(&Settings::default()).unwrap();
        assert!(!json.contains("receivedFolder"), "the default isn't written");
        assert_eq!(serde_json::from_str::<Settings>("{}").unwrap().received_folder, None);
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
            let chosen = Settings {
                nectar_island_show: show.into(),
                nectar_island_small: true,
                ..Settings::default()
            };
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
    fn clipboard_excluded_apps_match_case_path_null_and_empty() {
        let excluded = vec!["KeePassXC.exe".to_owned(), r"C:\Tools\Bitwarden.exe".to_owned()];

        // Empty list never excludes.
        assert!(!is_excluded_owner(Some(r"C:\Program Files\KeePassXC\KeePassXC.exe"), &[]));

        // Null / empty owner is never excluded.
        assert!(!is_excluded_owner(None, &excluded));
        assert!(!is_excluded_owner(Some(""), &excluded));
        assert!(!is_excluded_owner(Some("   "), &excluded));

        // Case-insensitive match, full path vs bare executable name.
        assert!(is_excluded_owner(Some(r"C:\Program Files\KeePassXC\keepassxc.exe"), &excluded));
        assert!(is_excluded_owner(Some("KEEPASSXC.EXE"), &excluded));
        assert!(is_excluded_owner(Some("C:/Program Files/KeePassXC/KeePassXC.exe"), &excluded));

        // Path in list matched against a different directory with the same exe name.
        assert!(is_excluded_owner(Some(r"D:\Portable\bitwarden.EXE"), &excluded));

        // Non-matching apps and folder-name traps must not match.
        assert!(!is_excluded_owner(Some(r"C:\Windows\System32\notepad.exe"), &excluded));
        assert!(!is_excluded_owner(Some(r"C:\KeePassXC.exe\other.exe"), &excluded));
        assert!(!is_excluded_owner(Some(r"C:\Tools\my_keepassxc.exe"), &excluded));
    }

    #[test]
    fn clipboard_excluded_apps_default_empty_sanitize_and_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let def = Settings::default();
        assert!(def.clipboard_excluded_apps.is_empty());
        assert!(
            !serde_json::to_string(&def).unwrap().contains("clipboardExcludedApps"),
            "an empty list isn't written"
        );

        // Older settings file without the field migrates safely to an empty list.
        fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
        assert!(Settings::load(dir.path()).clipboard_excluded_apps.is_empty());

        // Paths, blanks, duplicates (different case) and snake_case alias sanitize cleanly.
        fs::write(
            dir.path().join(FILE_NAME),
            r#"{ "clipboard_excluded_apps": ["C:\\Program Files\\KeePassXC\\KeePassXC.exe", "keepassxc.exe", "", "  ", ".", "..", "notepad.exe"] }"#,
        )
        .unwrap();
        let loaded = Settings::load(dir.path());
        assert_eq!(loaded.clipboard_excluded_apps, ["KeePassXC.exe", "notepad.exe"]);

        // Cap is respected.
        let many: Vec<String> =
            (0..MAX_CLIPBOARD_EXCLUDED_APPS + 10).map(|i| format!("app{i}.exe")).collect();
        assert_eq!(normalize_clipboard_excluded_apps(many).len(), MAX_CLIPBOARD_EXCLUDED_APPS);

        // Add / remove helpers deduplicate and match case-insensitively.
        let list = with_clipboard_excluded_app(Vec::new(), r"C:\Apps\Vault.exe");
        assert_eq!(list, ["Vault.exe"]);
        let list = with_clipboard_excluded_app(list, "vault.exe");
        assert_eq!(list, ["Vault.exe"]);
        let list = without_clipboard_excluded_app(list, "VAULT.EXE");
        assert!(list.is_empty());

        // Round-trip through save/load.
        let saved = Settings {
            clipboard_excluded_apps: vec!["KeePassXC.exe".into(), "1Password.exe".into()],
            clipboard_history_excluded_apps: vec!["Signal.exe".into()],
            ..Settings::default()
        };
        saved.save(dir.path()).unwrap();
        let reloaded = Settings::load(dir.path());
        assert_eq!(reloaded.clipboard_excluded_apps, ["KeePassXC.exe", "1Password.exe"]);
        assert_eq!(reloaded.clipboard_history_excluded_apps, ["Signal.exe"]);
    }

    #[test]
    fn clipboard_policy_decision_sensitive_always_wins_and_modes_behave() {
        let excluded = vec!["KeePassXC.exe".to_owned()];
        let history_only = vec!["Signal.exe".to_owned(), r"C:\Apps\Notes.exe".to_owned()];

        // A fully excluded app stays excluded even for its private copies, so
        // Sync copied passwords never sends them (the strictest rule wins).
        assert_eq!(
            decide_clipboard_policy(
                true,
                Some(r"C:\Program Files\KeePassXC\KeePassXC.exe"),
                &excluded,
                &history_only
            ),
            ClipboardPolicy::Excluded
        );

        // Password-manager / OS-sensitive markers win over a history-only rule
        // and over no rule at all: never a normal synced clip.
        assert_eq!(
            decide_clipboard_policy(true, Some(r"C:\Apps\Signal.exe"), &excluded, &history_only),
            ClipboardPolicy::Private
        );
        assert_eq!(
            decide_clipboard_policy(true, Some(r"C:\Windows\notepad.exe"), &excluded, &history_only),
            ClipboardPolicy::Private
        );
        assert_eq!(decide_clipboard_policy(true, None, &excluded, &history_only), ClipboardPolicy::Private);

        // Full exclusion blocks both history and sync.
        assert_eq!(
            decide_clipboard_policy(
                false,
                Some(r"C:\Program Files\KeePassXC\keepassxc.exe"),
                &excluded,
                &history_only
            ),
            ClipboardPolicy::Excluded
        );

        // History-only exclusion syncs without recording history.
        assert_eq!(
            decide_clipboard_policy(false, Some(r"C:\Apps\signal.EXE"), &excluded, &history_only),
            ClipboardPolicy::SyncWithoutHistory
        );
        assert_eq!(
            decide_clipboard_policy(false, Some(r"D:\Portable\NOTES.exe"), &excluded, &history_only),
            ClipboardPolicy::SyncWithoutHistory
        );

        // If an app appears in both lists, full exclusion wins.
        let overlap = vec!["KeePassXC.exe".to_owned()];
        assert_eq!(
            decide_clipboard_policy(false, Some("KeePassXC.exe"), &excluded, &overlap),
            ClipboardPolicy::Excluded
        );

        // Unlisted apps and unknown owners stay normal.
        assert_eq!(
            decide_clipboard_policy(false, Some(r"C:\Windows\notepad.exe"), &excluded, &history_only),
            ClipboardPolicy::Allow
        );
        assert_eq!(decide_clipboard_policy(false, None, &excluded, &history_only), ClipboardPolicy::Allow);
    }

    #[test]
    fn clipboard_exclusion_lists_normalize_disjoint_and_switch_modes() {
        let dir = tempfile::tempdir().unwrap();
        let def = Settings::default();
        assert!(def.clipboard_history_excluded_apps.is_empty());
        assert!(
            !serde_json::to_string(&def).unwrap().contains("clipboardHistoryExcludedApps"),
            "an empty history-only list isn't written"
        );

        // Overlapping app in both lists stays only in full exclusion.
        let (ex, hist) = normalize_clipboard_exclusion_lists(
            vec!["KeePassXC.exe".into()],
            vec!["keepassxc.exe".into(), r"C:\Apps\Signal.exe".into(), "signal.exe".into()],
        );
        assert_eq!(ex, ["KeePassXC.exe"]);
        assert_eq!(hist, ["Signal.exe"]);

        // Combined cap applies across both lists.
        let many_ex: Vec<String> =
            (0..MAX_CLIPBOARD_EXCLUDED_APPS - 2).map(|i| format!("ex{i}.exe")).collect();
        let many_hist: Vec<String> = (0..10).map(|i| format!("hi{i}.exe")).collect();
        let (capped_ex, capped_hist) = normalize_clipboard_exclusion_lists(many_ex, many_hist);
        assert_eq!(capped_ex.len() + capped_hist.len(), MAX_CLIPBOARD_EXCLUDED_APPS);
        assert_eq!(capped_hist.len(), 2);

        // Add, toggle mode, and remove preserve casing and keep lists disjoint.
        let (ex, hist) = add_clipboard_excluded_app(
            Vec::new(),
            Vec::new(),
            r"C:\Apps\Signal.exe",
            ClipboardAppExclusion::Excluded,
        );
        assert_eq!(ex, ["Signal.exe"]);
        assert!(hist.is_empty());

        // Adding the same app again doesn't overwrite or duplicate it.
        let (ex, hist) =
            add_clipboard_excluded_app(ex, hist, "signal.exe", ClipboardAppExclusion::HistoryOnly);
        assert_eq!(ex, ["Signal.exe"]);
        assert!(hist.is_empty());

        // Switching mode moves the app cleanly and keeps its casing.
        let (ex, hist) =
            set_clipboard_excluded_app_mode(ex, hist, "SIGNAL.EXE", ClipboardAppExclusion::HistoryOnly);
        assert!(ex.is_empty());
        assert_eq!(hist, ["Signal.exe"]);

        // Switching mode on an unlisted app is a no-op.
        let (ex, hist) =
            set_clipboard_excluded_app_mode(ex, hist, "Other.exe", ClipboardAppExclusion::Excluded);
        assert!(ex.is_empty());
        assert_eq!(hist, ["Signal.exe"]);

        // Removing removes from whichever list holds it.
        let (ex, hist) = remove_clipboard_excluded_app(ex, hist, "signal.exe");
        assert!(ex.is_empty());
        assert!(hist.is_empty());

        // snake_case alias loads and sanitizes disjointly.
        fs::write(
            dir.path().join(FILE_NAME),
            r#"{ "clipboard_excluded_apps": ["Vault.exe"], "clipboard_history_excluded_apps": ["vault.exe", "C:\\Apps\\Notes.exe"] }"#,
        )
        .unwrap();
        let loaded = Settings::load(dir.path());
        assert_eq!(loaded.clipboard_excluded_apps, ["Vault.exe"]);
        assert_eq!(loaded.clipboard_history_excluded_apps, ["Notes.exe"]);

        // A list saved before History only existed keeps every app fully
        // excluded after the upgrade, and saves back unchanged.
        fs::write(
            dir.path().join(FILE_NAME),
            r#"{ "clipboardExcludedApps": ["KeePassXC.exe", "Notes.exe"] }"#,
        )
        .unwrap();
        let upgraded = Settings::load(dir.path());
        assert_eq!(upgraded.clipboard_excluded_apps, ["KeePassXC.exe", "Notes.exe"]);
        assert!(upgraded.clipboard_history_excluded_apps.is_empty());
        assert_eq!(
            decide_clipboard_policy(
                false,
                Some(r"C:\Apps\Notes.exe"),
                &upgraded.clipboard_excluded_apps,
                &upgraded.clipboard_history_excluded_apps
            ),
            ClipboardPolicy::Excluded
        );
        upgraded.save(dir.path()).unwrap();
        let saved = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        assert!(!saved.contains("clipboardHistoryExcludedApps"));
        assert_eq!(Settings::load(dir.path()).clipboard_excluded_apps, ["KeePassXC.exe", "Notes.exe"]);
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

    /// Every key the settings file holds, as saved. Settings keys are never
    /// renamed (a file from an older or newer build must still read), so a
    /// change to this list is a change to the file format.
    const ALWAYS_SAVED_KEYS: [&str; 160] = [
        "agentAccessEnabled",
        "agentReadOnly",
        "amoled",
        "autoClipboard",
        "autoCopyOtp",
        "autoUpdate",
        "awayMode",
        "backdrop",
        "batteryAlerts",
        "batteryFullThreshold",
        "batteryLowThreshold",
        "bluetoothLink",
        "callMedia",
        "callMediaSkipQuiet",
        "chatRetentionDays",
        "clearCopiedOtp",
        "clearPhotoThumbnailsOnDisconnect",
        "clipboardAutoCopyReceivedFiles",
        "clipboardHistory",
        "clipboardMoveToTop",
        "closeChoiceMade",
        "closeToTray",
        "colorMode",
        "combMotion",
        "commandPaletteHotkey",
        "communityPromptAt",
        "communityPromptCount",
        "communityPromptDone",
        "communityPromptDue",
        "continuityPhotoHotkey",
        "continuityScanHotkey",
        "dailyCount",
        "detailedLog",
        "disconnectAlerts",
        "discordPresence",
        "enterSends",
        "exclusivePlayback",
        "flowFollowClipboard",
        "fluentBackdrop",
        "folderSyncIntervalSecs",
        "fontFamily",
        "forwardPcNotificationsToPhone",
        "hideCursorOnPhone",
        "hideFromScreenCapture",
        "hideMirrorToolbar",
        "hiveInviteDismissed",
        "holdWhenLocked",
        "installUpdates",
        "keepPopupsPaused",
        "language",
        "localApiEnabled",
        "localApiPort",
        "localApiPrivate",
        "localContactsSystem",
        "markReadOnPhone",
        "mediaActiveAtBottom",
        "mediaLayout",
        "mediaPlayerOrder",
        "mediaShowOpenApp",
        "mediaSolidColour",
        "mediaTime",
        "mediaTray",
        "mediaTrayDoubleClick",
        "mediaTrayHover",
        "mediaTrayKeep",
        "mediaTrayLeftClick",
        "mediaTrayMiddleClick",
        "mediaTrayMiddleDoubleClick",
        "mediaView",
        "menuBarStatus",
        "mirrorFps",
        "mirrorQuality",
        "mirrorToolbarBottom",
        "mirrorToolbarLayout",
        "mirrorToolbarLeft",
        "mirrorToolbarOutside",
        "muteWhileWatched",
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
        "networkInterface",
        "notificationBadgeAll",
        "notificationHistoryDays",
        "notificationMedia",
        "notificationSound",
        "obsPassword",
        "obsPort",
        "offlineClipboardRetry",
        "openSharedFiles",
        "ownName",
        "pauseMediaOnCall",
        "pcScreenFps",
        "pcScreenResolution",
        "phoneMicGain",
        "phonePicture",
        "phoneSoundBufferMs",
        "phoneSoundVolume",
        "popupsPaused",
        "quietWhenLocked",
        "recordingsFormat",
        "rightClickLongPress",
        "screenEdgeDrop",
        "screenEdgeDropSide",
        "seed",
        "seenNewSettings",
        "sendToMenu",
        "settingsLayout",
        "settingsLayoutOffer",
        "settingsLayoutOfferDone",
        "sharePcStorage",
        "shelfControls",
        "shelfHotkey",
        "showChatAppsInMessages",
        "smallerCopiedPhotoPng",
        "starPromptDone",
        "starPromptMinutes",
        "starPromptUpdated",
        "streamPcAudioToPhone",
        "suggestClipboardActions",
        "syncDnd",
        "syncPasswords",
        "syncWifiOnly",
        "textRendering",
        "textSize",
        "theme",
        "timelineRetentionDays",
        "trayDoubleClick",
        "trayHover",
        "trayIconDefaultApplied",
        "trayLeftClick",
        "trayMiddleClick",
        "trayMiddleDoubleClick",
        "trayOneColour",
        "trayWheel",
        "typeOtpHotkey",
        "typeOtpHotkeyOn",
        "uiScale",
        "updateChannel",
        "usbDebugging",
        "walkthroughCompleted",
        "walkthroughStep",
        "webcamCamera",
        "webcamHeight",
        "webcamMirror",
        "webcamSource",
        "webcamTorch",
        "whatsNewDismissed",
        "windowHeight",
        "windowMaximized",
        "windowWidth",
    ];
    const SAVED_WHEN_SET_KEYS: [&str; 28] = [
        "automationRules",
        "besideOptions",
        "callMic",
        "clipboardExcludedApps",
        "clipboardHistoryExcludedApps",
        "deviceNicknames",
        "folderSyncRules",
        "homeLayouts",
        "keepScreenOff",
        "mediaPlayerCustomOrder",
        "pcAudioPhones",
        "phoneBeside",
        "phoneBesideSide",
        "phoneMicOutput",
        "pinnedApps",
        "railDevices",
        "railPages",
        "receivedFolder",
        "recordingsFolder",
        "ringSound",
        "shelfDevice",
        "shelfGeometry",
        "startWithWindows",
        "webcamFile",
        "webcamPhone",
        "windowScreen",
        "windowX",
        "windowY",
    ];

    fn sorted_keys(value: &serde_json::Value) -> Vec<&str> {
        let mut keys: Vec<&str> =
            value.as_object().expect("a JSON object").keys().map(String::as_str).collect();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn defaults_save_every_key_except_the_ones_left_out_when_empty() {
        let saved = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(sorted_keys(&saved), ALWAYS_SAVED_KEYS);
        let mut all: Vec<&str> =
            ALWAYS_SAVED_KEYS.iter().chain(SAVED_WHEN_SET_KEYS.iter()).copied().collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), ALWAYS_SAVED_KEYS.len() + SAVED_WHEN_SET_KEYS.len(), "a key is in both lists");
    }

    #[test]
    fn a_saved_file_keeps_every_known_key_and_drops_unknown_ones() {
        let dir = tempfile::tempdir().unwrap();
        let path = Settings::path(dir.path());
        // Defaults everywhere (they are what sanitizing leaves as they are),
        // plus a value for every field that is left out of the file when empty.
        let full = Settings {
            media_player_custom_order: vec!["spotify".into()],
            keep_screen_off: vec!["abc".to_owned()],
            device_nicknames: std::collections::HashMap::from([("abc".to_owned(), "Work phone".to_owned())]),
            pinned_apps: std::collections::HashMap::from([(
                "abc".to_owned(),
                vec!["com.example.notes".to_owned()],
            )]),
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
            shelf_device: Some("ybndrfg8".to_owned()),
            shelf_geometry: Some([20, 100, 440, 600]),
            start_with_windows: Some(true),
            recordings_folder: Some(PathBuf::from("recordings")),
            webcam_phone: Some("abc".to_owned()),
            phone_mic_output: Some("{0.0.0.00000000}.{cable}".into()),
            call_mic: Some("{0.0.1.00000000}.{headset}".into()),
            webcam_file: Some("clip.mp4".into()),
            received_folder: Some(PathBuf::from("received")),
            clipboard_excluded_apps: vec!["KeePassXC.exe".into()],
            clipboard_history_excluded_apps: vec!["Signal.exe".into()],
            phone_beside: "abc".into(),
            phone_beside_side: "left".into(),
            beside_options: std::collections::HashMap::from([(
                "abc".to_owned(),
                BesideDeviceOptions {
                    zone_position: "middle".into(),
                    zone_height: 25,
                    dwell_ms: 0,
                    drag_to_scroll: true,
                },
            )]),
            folder_sync_rules: vec![crate::folder_sync::FolderSyncRule {
                id: "rule".into(),
                phone_id: "abc".into(),
                phone_folder: "DCIM/Camera".into(),
                pc_folder: "photos".into(),
                mode: crate::folder_sync::MODE_TWO_WAY.into(),
                enabled: true,
                remove_deleted: true,
                ignore_patterns: vec!["*.tmp".into()],
                include_dotfiles: true,
            }],
            automation_rules: vec![crate::automations::AutomationRule {
                id: "rule".into(),
                name: "Quiet calls".into(),
                enabled: true,
                trigger: "call_ringing".into(),
                action_kind: "mute_pc".into(),
                action_arg: String::new(),
            }],
            pc_audio_phones: vec!["abc".into()],
            obs_password: Some("obs".into()),
            window_screen: Some("DP-1".into()),
            window_x: Some(180),
            window_y: Some(120),
            ring_sound: Some(PathBuf::from("bell.ogg")),
            ..Settings::default()
        };
        let expected = serde_json::to_value(&full).unwrap();
        let mut all: Vec<&str> =
            ALWAYS_SAVED_KEYS.iter().chain(SAVED_WHEN_SET_KEYS.iter()).copied().collect();
        all.sort_unstable();
        assert_eq!(sorted_keys(&expected), all, "every field is in the file");
        assert_eq!(
            sorted_keys(&expected["shelfControls"]),
            [
                "autoCloseSeconds",
                "closeOnCopy",
                "edgeEnabled",
                "edgeHeight",
                "edgeIndicator",
                "edgeLeft",
                "edgeOffset",
                "edgeThickness",
                "pasteOnDoubleClick",
                "pinnedCollapsed",
                "showClipDevice",
            ]
        );
        assert_eq!(
            sorted_keys(&expected["besideOptions"]["abc"]),
            ["dragToScroll", "dwellMs", "zoneHeight", "zonePosition"]
        );
        assert_eq!(
            sorted_keys(&expected["folderSyncRules"][0]),
            [
                "enabled",
                "id",
                "ignorePatterns",
                "includeDotfiles",
                "mode",
                "pcFolder",
                "phoneFolder",
                "phoneId",
                "removeDeleted",
            ]
        );
        assert_eq!(
            sorted_keys(&expected["automationRules"][0]),
            ["actionArg", "actionKind", "enabled", "id", "name", "trigger"]
        );

        // A newer build's keys, at the top and inside nested objects.
        let mut file = expected.clone();
        file["someFutureSetting"] = serde_json::json!(true);
        file["anotherFutureSetting"] = serde_json::json!({ "nested": [1, 2], "on": null });
        file["shelfControls"]["futureShelfOption"] = serde_json::json!(3);
        file["besideOptions"]["abc"]["futureZoneOption"] = serde_json::json!("x");
        file["folderSyncRules"][0]["futureRuleOption"] = serde_json::json!(false);
        file["automationRules"][0]["futureRuleOption"] = serde_json::json!("y");
        fs::write(&path, serde_json::to_string_pretty(&file).unwrap()).unwrap();

        // They don't stop the file from loading, and saving drops them; every
        // known key and value comes back exactly as it was.
        let loaded = Settings::load(dir.path());
        assert_eq!(loaded, full);
        assert!(!dir.path().join("desktop-settings.json.corrupt").exists());
        loaded.save(dir.path()).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved, expected);

        // An update that changes nothing writes nothing, so a newer build's key
        // stays on disk until something really changes.
        fs::write(&path, r#"{ "theme": "graphite", "someFutureSetting": 1 }"#).unwrap();
        Settings::update(dir.path(), |_| {}).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("someFutureSetting"), "{text}");
        assert!(!text.contains("seed"), "{text}");
        Settings::update(dir.path(), |s| s.amoled = true).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(saved.get("someFutureSetting").is_none());
        assert_eq!(saved["theme"], "graphite");
        assert_eq!(saved["amoled"], true);
        assert_eq!(sorted_keys(&saved), ALWAYS_SAVED_KEYS);

        // A legacy snake_case name reads into its field and is saved under
        // the current name only.
        fs::write(&path, r#"{ "accent": "ocean", "close_to_tray": false, "local_api_port": 54321 }"#)
            .unwrap();
        Settings::load(dir.path()).save(dir.path()).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["seed"], "ocean");
        assert_eq!(saved["closeToTray"], false);
        assert_eq!(saved["localApiPort"], 54321);
        for legacy in ["accent", "close_to_tray", "local_api_port"] {
            assert!(saved.get(legacy).is_none(), "{legacy}");
        }
        assert_eq!(sorted_keys(&saved), ALWAYS_SAVED_KEYS);
    }

    #[test]
    fn a_write_cut_short_after_the_temp_file_keeps_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        Settings::update(dir.path(), |s| s.amoled = true).unwrap();
        let before = Settings::load(dir.path());
        // What a crash between writing the temp file and renaming it leaves.
        let tmp = Settings::path(dir.path()).with_extension("json.tmp");
        fs::write(&tmp, r#"{ "amoled": fal"#).unwrap();
        assert_eq!(Settings::load(dir.path()), before);
        assert!(!dir.path().join("desktop-settings.json.corrupt").exists());
        Settings::update(dir.path(), |s| s.comb_motion = false).unwrap();
        let after = Settings::load(dir.path());
        assert!(after.amoled, "the change before the crash is kept");
        assert!(!after.comb_motion, "the change after it is saved");
        assert!(!tmp.exists(), "the next save replaces the leftover");
    }

    #[test]
    fn a_failed_write_keeps_the_old_file_and_saves_when_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        Settings::update(dir.path(), |s| s.amoled = true).unwrap();
        // A folder where the temp file goes: the write fails before the
        // settings file is touched.
        let tmp = Settings::path(dir.path()).with_extension("json.tmp");
        fs::create_dir(&tmp).unwrap();
        assert!(Settings::update(dir.path(), |s| s.comb_motion = false).is_err());
        let kept = Settings::load(dir.path());
        assert!(kept.amoled, "the old file is whole");
        assert!(kept.comb_motion, "the failed change isn't on disk");
        fs::remove_dir(&tmp).unwrap();
        Settings::update(dir.path(), |s| s.comb_motion = false).unwrap();
        let saved = Settings::load(dir.path());
        assert!(saved.amoled && !saved.comb_motion);
    }

    /// Sets every runtime value that has no side effect outside this module
    /// from `s`, as [`Settings::apply_runtime`] does.
    fn set_runtime_values(s: &Settings) {
        set_tray_left_click(&s.tray_left_click);
        set_tray_double_click(&s.tray_double_click);
        set_tray_middle_click(&s.tray_middle_click);
        set_tray_middle_double_click(&s.tray_middle_double_click);
        set_media_tray_left_click(&s.media_tray_left_click);
        set_media_tray_double_click(&s.media_tray_double_click);
        set_media_tray_middle_click(&s.media_tray_middle_click);
        set_media_tray_middle_double_click(&s.media_tray_middle_double_click);
        set_clipboard_auto_copy_received_files(s.clipboard_auto_copy_received_files);
        set_open_shared_files(s.open_shared_files);
        set_enter_sends(s.enter_sends);
        set_sync_wifi_only(s.sync_wifi_only);
        set_sync_passwords(s.sync_passwords);
        set_smaller_copied_photo_png(s.smaller_copied_photo_png);
        set_clipboard_exclusion_lists(
            s.clipboard_excluded_apps.clone(),
            s.clipboard_history_excluded_apps.clone(),
        );
        set_keep_popups_paused(s.keep_popups_paused);
        set_usb_debugging(s.usb_debugging);
        set_notification_badge_all(s.notification_badge_all);
        set_mirror_quality(&s.mirror_quality);
        set_pc_screen_quality(s.pc_screen_resolution, s.pc_screen_fps);
        set_obs_settings(s.obs_port, s.obs_password.clone());
        set_nectar_island(s.nectar_island);
        set_nectar_island_calls(s.nectar_island_calls);
        set_menu_bar_status(s.menu_bar_status);
        set_pc_audio_phones(s.pc_audio_phones.clone());
        set_share_pc_storage(s.share_pc_storage);
        set_battery_full_threshold(s.battery_full_threshold);
        set_battery_low_threshold(s.battery_low_threshold);
        set_phone_sound_buffer_ms(s.phone_sound_buffer_ms);
        set_keep_screen_off_phones(s.keep_screen_off.clone());
        set_own_name(s.own_name.clone());
        set_device_nicknames(s.device_nicknames.clone());
        set_home_layouts_all(s.home_layouts.clone());
        set_rail_devices(s.rail_devices.clone());
        set_rail_pages(s.rail_pages.clone());
        set_shelf_device(s.shelf_device.clone());
        set_window_geometry(
            s.window_screen.clone(),
            s.window_x,
            s.window_y,
            s.window_width,
            s.window_height,
            s.window_maximized,
        );
        set_ring_sound(s.ring_sound.clone());
        set_clear_photo_thumbnails_on_disconnect(s.clear_photo_thumbnails_on_disconnect);
    }

    /// Every runtime value [`set_runtime_values`] sets reads back as `s` has it.
    fn assert_runtime_values(s: &Settings) {
        let click = |key: &str| TrayClickAction::parse(key).unwrap();
        assert_eq!(tray_left_click(), click(&s.tray_left_click));
        assert_eq!(tray_double_click(), click(&s.tray_double_click));
        assert_eq!(tray_middle_click(), click(&s.tray_middle_click));
        assert_eq!(tray_middle_double_click(), click(&s.tray_middle_double_click));
        assert_eq!(media_tray_left_click(), click(&s.media_tray_left_click));
        assert_eq!(media_tray_double_click(), click(&s.media_tray_double_click));
        assert_eq!(media_tray_middle_click(), click(&s.media_tray_middle_click));
        assert_eq!(media_tray_middle_double_click(), click(&s.media_tray_middle_double_click));
        assert_eq!(clipboard_auto_copy_received_files(), s.clipboard_auto_copy_received_files);
        assert_eq!(open_shared_files(), s.open_shared_files);
        assert_eq!(enter_sends(), s.enter_sends);
        assert_eq!(sync_wifi_only(), s.sync_wifi_only);
        assert_eq!(sync_passwords(), s.sync_passwords);
        assert_eq!(smaller_copied_photo_png(), s.smaller_copied_photo_png);
        assert_eq!(clipboard_excluded_apps(), s.clipboard_excluded_apps);
        assert_eq!(clipboard_history_excluded_apps(), s.clipboard_history_excluded_apps);
        assert_eq!(
            clipboard_exclusion_lists(),
            (s.clipboard_excluded_apps.clone(), s.clipboard_history_excluded_apps.clone())
        );
        assert_eq!(has_clipboard_excluded_apps(), !s.clipboard_excluded_apps.is_empty());
        assert_eq!(
            has_clipboard_exclusion_rules(),
            !s.clipboard_excluded_apps.is_empty() || !s.clipboard_history_excluded_apps.is_empty()
        );
        assert_eq!(keep_popups_paused(), s.keep_popups_paused);
        assert_eq!(usb_debugging(), s.usb_debugging);
        assert_eq!(notification_badge_all(), s.notification_badge_all);
        assert_eq!(mirror_quality(), crate::mirror::Quality::parse(&s.mirror_quality));
        #[cfg(any(windows, target_os = "linux"))]
        assert_eq!(pc_screen_quality(), (s.pc_screen_resolution, s.pc_screen_fps));
        assert_eq!(obs_settings(), (s.obs_port, s.obs_password.clone()));
        assert_eq!(nectar_island(), s.nectar_island);
        assert_eq!(nectar_island_calls(), s.nectar_island_calls);
        assert_eq!(menu_bar_status(), s.menu_bar_status);
        assert_eq!(pc_audio_phones(), s.pc_audio_phones);
        assert_eq!(share_pc_storage(), s.share_pc_storage);
        assert_eq!(battery_full_threshold(), s.battery_full_threshold);
        assert_eq!(battery_low_threshold(), s.battery_low_threshold);
        assert_eq!(phone_sound_buffer_ms(), u32::from(s.phone_sound_buffer_ms));
        assert_eq!(keep_screen_off_phones(), s.keep_screen_off);
        assert_eq!(own_name(), s.own_name);
        assert_eq!(device_nicknames(), s.device_nicknames);
        assert_eq!(home_layouts_all(), s.home_layouts);
        assert_eq!(rail_devices(), s.rail_devices);
        assert_eq!(rail_pages(), s.rail_pages);
        assert_eq!(shelf_device(), s.shelf_device);
        assert_eq!(
            window_geometry(),
            (
                s.window_screen.clone(),
                s.window_x,
                s.window_y,
                s.window_width,
                s.window_height,
                s.window_maximized
            )
        );
        assert_eq!(ring_sound(), s.ring_sound);
        assert_eq!(clear_photo_thumbnails_on_disconnect(), s.clear_photo_thumbnails_on_disconnect);
    }

    #[test]
    fn every_runtime_value_starts_at_the_default_and_reads_back_what_was_set() {
        let _store = ScopedStore::new();
        let defaults = Settings::default();
        assert_runtime_values(&defaults);

        let chosen = Settings {
            tray_left_click: "flyout".into(),
            tray_double_click: "send_files".into(),
            tray_middle_click: "play_pause".into(),
            tray_middle_double_click: "toggle_window".into(),
            media_tray_left_click: "next".into(),
            media_tray_double_click: "open".into(),
            media_tray_middle_click: "none".into(),
            media_tray_middle_double_click: "page:photos".into(),
            clipboard_auto_copy_received_files: false,
            open_shared_files: true,
            enter_sends: true,
            sync_wifi_only: true,
            sync_passwords: true,
            smaller_copied_photo_png: true,
            clipboard_excluded_apps: vec!["KeePassXC.exe".into()],
            clipboard_history_excluded_apps: vec!["Signal.exe".into()],
            keep_popups_paused: true,
            usb_debugging: false,
            notification_badge_all: true,
            mirror_quality: "sharper".into(),
            pc_screen_resolution: 1080,
            pc_screen_fps: 60,
            obs_port: 4460,
            obs_password: Some("sealed".into()),
            nectar_island: true,
            nectar_island_calls: false,
            menu_bar_status: false,
            pc_audio_phones: vec!["abc".into()],
            share_pc_storage: true,
            battery_full_threshold: 80,
            battery_low_threshold: 20,
            phone_sound_buffer_ms: 100,
            keep_screen_off: vec!["abc".into()],
            own_name: "Desk".into(),
            device_nicknames: std::collections::HashMap::from([("abc".to_owned(), "Work phone".to_owned())]),
            home_layouts: {
                let catalog = crate::home_layout::Catalog::phone();
                let mut layouts = crate::home_layout::HomeLayouts::default();
                let hidden = catalog
                    .default
                    .apply(&crate::home_layout::Op::Hide { card: "chat".into() }, &catalog)
                    .unwrap();
                layouts.set("abc", hidden);
                layouts
            },
            rail_devices: vec!["def".into(), "abc".into()],
            rail_pages: vec![
                "messages".into(),
                "notifications".into(),
                "calls".into(),
                "photos".into(),
                "apps".into(),
                "deck".into(),
                "guide".into(),
            ],
            shelf_device: Some("ybndrfg8".into()),
            window_screen: Some("DP-1".into()),
            window_x: Some(180),
            window_y: Some(120),
            window_width: 1400,
            window_height: 900,
            window_maximized: true,
            ring_sound: Some(PathBuf::from("bell.ogg")),
            clear_photo_thumbnails_on_disconnect: true,
            ..Settings::default()
        };
        set_runtime_values(&chosen);
        assert_runtime_values(&chosen);

        // The setters tidy what they're given, as loading a file does.
        let generation = clipboard_excluded_generation();
        set_clipboard_exclusion_lists(vec!["KeePassXC.exe".into()], vec!["Signal.exe".into()]);
        assert_eq!(clipboard_excluded_generation(), generation, "the same lists aren't a change");
        set_clipboard_exclusion_lists(vec![r"C:\Apps\KeePassXC.exe".into(), "keepassxc.EXE".into()], vec![]);
        assert_eq!(clipboard_excluded_apps(), ["KeePassXC.exe"]);
        assert!(clipboard_history_excluded_apps().is_empty());
        assert!(clipboard_excluded_generation() > generation);
        set_battery_full_threshold(10);
        set_battery_low_threshold(90);
        set_phone_sound_buffer_ms(5000);
        assert_eq!(
            (battery_full_threshold(), battery_low_threshold(), phone_sound_buffer_ms()),
            (50, 50, 500)
        );
        set_pc_screen_quality(999, 999);
        #[cfg(any(windows, target_os = "linux"))]
        assert_eq!(pc_screen_quality(), (0, 0));
        set_rail_devices(vec!["not an id!".into(), "abc".into(), "abc".into()]);
        assert_eq!(rail_devices(), ["abc"]);
        assert!(unpin_rail_device("abc"));
        assert!(!unpin_rail_device("abc"));
        assert!(rail_devices().is_empty());
        set_rail_pages(DEFAULT_RAIL_PAGES.iter().map(|&p| p.to_owned()).collect());
        assert!(rail_pages().is_empty(), "the default order is kept as empty");
        set_shelf_device(Some(" not an id ".into()));
        assert_eq!(shelf_device(), None);
        set_window_geometry(Some("  ".into()), Some(5), None, 1, 99_999, false);
        assert_eq!(window_geometry(), (None, None, None, MIN_WINDOW_WIDTH, MAX_WINDOW_HEIGHT, false));
        set_nickname("abc", Some("  Desk phone ".into()));
        assert_eq!(nickname_for("abc").as_deref(), Some("Desk phone"));
        set_nickname("abc", Some("   ".into()));
        assert_eq!(nickname_for("abc"), None);
        with_home_layouts(|all| all.set("def", crate::home_layout::Catalog::phone().default.clone()));
        assert!(!home_layouts_all().is_empty());

        set_runtime_values(&defaults);
        assert_runtime_values(&defaults);
    }

    #[test]
    fn a_test_store_keeps_its_runtime_values_to_its_own_thread() {
        let outer = ScopedStore::new();
        set_own_name("Outer".into());
        {
            let _inner = ScopedStore::new();
            assert_eq!(own_name(), "", "a new store starts at the defaults");
            set_own_name("Inner".into());
            assert_eq!(own_name(), "Inner");
        }
        assert_eq!(own_name(), "Outer", "the outer store comes back");
        let elsewhere = std::thread::spawn(|| {
            let _store = ScopedStore::new();
            own_name()
        });
        assert_eq!(elsewhere.join().unwrap(), "", "another thread never sees it");
        drop(outer);
        let _again = ScopedStore::new();
        assert_eq!(own_name(), "");
    }

    #[test]
    fn runtime_values_set_from_many_threads_at_once_all_stay() {
        let _store = ScopedStore::new();
        let store = SCOPED_STORE.with(|scoped| scoped.borrow().clone()).unwrap();
        const THREADS: usize = 8;
        std::thread::scope(|scope| {
            for t in 0..THREADS {
                let store = store.clone();
                scope.spawn(move || {
                    // Each thread uses the test's store, not the app's.
                    SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = Some(store));
                    for i in 0..50 {
                        set_app_pinned(&format!("phone{t}"), &format!("com.app{i}"), true);
                        set_nickname(&format!("phone{t}"), Some(format!("Phone {t}")));
                    }
                    SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = None);
                });
            }
        });
        for t in 0..THREADS {
            assert_eq!(pinned_apps(&format!("phone{t}")).len(), MAX_PINNED_APPS);
            assert_eq!(nickname_for(&format!("phone{t}")), Some(format!("Phone {t}")));
        }
    }

    fn startup_reads() -> u32 {
        with_store(|store| store.startup_reads.load(std::sync::atomic::Ordering::Relaxed))
    }

    #[test]
    fn the_settings_file_is_read_once_for_every_startup_reader() {
        let _store = ScopedStore::new();
        let dir = tempfile::tempdir().unwrap();
        Settings { amoled: true, ..Settings::default() }.save(dir.path()).unwrap();
        // Logging, the privacy cleanup, the runtime values, the core's
        // configuration and the Settings page, from threads at once.
        let store = SCOPED_STORE.with(|scoped| scoped.borrow().clone()).unwrap();
        let reads: Vec<std::sync::Arc<Settings>> = std::thread::scope(|scope| {
            let readers: Vec<_> = (0..5)
                .map(|_| {
                    let store = store.clone();
                    let dir = dir.path();
                    scope.spawn(move || store.saved(dir))
                })
                .collect();
            readers.into_iter().map(|r| r.join().unwrap()).collect()
        });
        assert!(reads.iter().all(|r| std::sync::Arc::ptr_eq(r, &reads[0])));
        assert!(reads[0].amoled);
        assert!(std::sync::Arc::ptr_eq(&saved(dir.path()), &reads[0]));
        assert_eq!(startup_reads(), 1);

        // Every save through this module is in it, without another read.
        Settings::update(dir.path(), |s| s.comb_motion = false).unwrap();
        let after = saved(dir.path());
        assert!(after.amoled && !after.comb_motion);
        assert_eq!(*after, Settings::load(dir.path()));
        Settings { theme: Theme::Graphite, ..(*after).clone() }.save(dir.path()).unwrap();
        assert_eq!(saved(dir.path()).theme, Theme::Graphite);
        assert_eq!(startup_reads(), 1);

        // A change by hand is in the next update, which reads the file.
        fs::write(Settings::path(dir.path()), r#"{ "amoled": false, "combMotion": false }"#).unwrap();
        assert!(saved(dir.path()).amoled, "the file isn't read again by itself");
        Settings::update(dir.path(), |s| s.backdrop = false).unwrap();
        let after = saved(dir.path());
        assert!(!after.amoled && !after.backdrop && !after.comb_motion);
        assert_eq!(startup_reads(), 1);

        // An update that changes nothing still takes in what it read.
        fs::write(Settings::path(dir.path()), r#"{ "enterSends": true }"#).unwrap();
        Settings::update(dir.path(), |_| {}).unwrap();
        assert!(saved(dir.path()).enter_sends);

        // Another folder is read each time and leaves this one alone.
        let other = tempfile::tempdir().unwrap();
        Settings { sync_passwords: true, ..Settings::default() }.save(other.path()).unwrap();
        assert!(saved(other.path()).sync_passwords);
        Settings::update(other.path(), |s| s.sync_passwords = false).unwrap();
        assert!(!saved(other.path()).sync_passwords);
        assert!(!saved(dir.path()).sync_passwords);
        assert!(saved(dir.path()).enter_sends);
        assert_eq!(startup_reads(), 1);
    }

    /// Settings with a value in every field, the ones left out of the file
    /// when empty included.
    fn every_field_set() -> Settings {
        Settings {
            media_player_custom_order: vec!["spotify".into()],
            keep_screen_off: vec!["abc".to_owned()],
            device_nicknames: std::collections::HashMap::from([("abc".to_owned(), "Work phone".to_owned())]),
            pinned_apps: std::collections::HashMap::from([(
                "abc".to_owned(),
                vec!["com.example.notes".to_owned()],
            )]),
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
            shelf_device: Some("ybndrfg8".to_owned()),
            shelf_geometry: Some([20, 100, 440, 600]),
            start_with_windows: Some(true),
            recordings_folder: Some(PathBuf::from("recordings")),
            webcam_phone: Some("abc".to_owned()),
            phone_mic_output: Some("{0.0.0.00000000}.{cable}".into()),
            call_mic: Some("{0.0.1.00000000}.{headset}".into()),
            webcam_file: Some("clip.mp4".into()),
            received_folder: Some(PathBuf::from("received")),
            clipboard_excluded_apps: vec!["KeePassXC.exe".into()],
            clipboard_history_excluded_apps: vec!["Signal.exe".into()],
            phone_beside: "abc".into(),
            phone_beside_side: "left".into(),
            beside_options: std::collections::HashMap::from([(
                "abc".to_owned(),
                BesideDeviceOptions {
                    zone_position: "middle".into(),
                    zone_height: 25,
                    dwell_ms: 0,
                    drag_to_scroll: true,
                },
            )]),
            folder_sync_rules: vec![crate::folder_sync::FolderSyncRule {
                id: "rule".into(),
                phone_id: "abc".into(),
                phone_folder: "DCIM/Camera".into(),
                pc_folder: "photos".into(),
                mode: crate::folder_sync::MODE_TWO_WAY.into(),
                enabled: true,
                remove_deleted: true,
                ignore_patterns: vec!["*.tmp".into()],
                include_dotfiles: true,
            }],
            automation_rules: vec![crate::automations::AutomationRule {
                id: "rule".into(),
                name: "Quiet calls".into(),
                enabled: true,
                trigger: "call_ringing".into(),
                action_kind: "mute_pc".into(),
                action_arg: String::new(),
            }],
            pc_audio_phones: vec!["abc".into()],
            obs_password: Some("obs".into()),
            window_screen: Some("DP-1".into()),
            window_x: Some(180),
            window_y: Some(120),
            ring_sound: Some(PathBuf::from("bell.ogg")),
            ..Settings::default()
        }
    }

    fn writes() -> u32 {
        with_store(|store| store.writes.load(std::sync::atomic::Ordering::Relaxed))
    }

    const FLUSH: std::time::Duration = std::time::Duration::from_secs(10);

    #[test]
    fn a_patch_holds_only_what_changed_and_makes_it_on_other_settings() {
        let base = Settings::default();
        let new = Settings {
            amoled: true,
            shelf_device: Some("abc".into()),
            keep_screen_off: vec!["x".into()],
            ..Settings::default()
        };
        let patch = Patch::between(&base, &new).unwrap();
        assert_eq!(
            patch.0.keys().map(String::as_str).collect::<Vec<_>>(),
            ["amoled", "keepScreenOff", "shelfDevice"]
        );
        assert_eq!(patch.apply(&base).unwrap(), new);
        assert!(Patch::between(&new, &new).unwrap().is_empty());

        // Made on other settings, the rest of those stays as it was.
        let other = Settings { theme: Theme::Hive, seed: "honey".into(), ..every_field_set() };
        let made = patch.apply(&other).unwrap();
        let expected = Settings {
            amoled: true,
            shelf_device: Some("abc".into()),
            keep_screen_off: vec!["x".into()],
            ..other.clone()
        };
        assert_eq!(made, expected);

        // A key the file leaves out again goes back to its default, and a
        // later change to a key wins.
        let back = Patch::between(&new, &base).unwrap();
        assert_eq!(back.0.get("shelfDevice"), Some(&None));
        assert_eq!(patch.clone().then(back.clone()).apply(&new).unwrap(), base);
        assert_eq!(back.then(patch).apply(&base).unwrap(), new);

        // Every field reads back as it was.
        let full = every_field_set();
        let all = Patch::between(&Settings::default(), &full).unwrap();
        assert_eq!(all.apply(&Settings::default()).unwrap(), full);
        assert_eq!(
            Patch::between(&full, &Settings::default()).unwrap().apply(&full).unwrap(),
            Settings::default()
        );
    }

    #[test]
    fn the_pages_changes_are_saved_and_keep_what_others_saved_meanwhile() {
        static AFTER_SAVE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        fn after_save() {
            AFTER_SAVE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let _store = ScopedStore::new();
        let dir = tempfile::tempdir().unwrap();
        // What the page started from.
        let page = (*saved(dir.path())).clone();
        // Another part of the app saves while the page still shows the old value.
        Settings::update(dir.path(), |s| s.walkthrough_completed = true).unwrap();
        let changed = Settings { amoled: true, ..page.clone() };
        save_changes(dir.path(), Some(&page), &changed, after_save);
        assert!(flush(FLUSH));
        let on_disk = Settings::load(dir.path());
        assert!(on_disk.amoled, "the page's change");
        assert!(on_disk.walkthrough_completed, "kept, though the page still had it off");
        assert_eq!(*saved(dir.path()), on_disk);
        assert_eq!(AFTER_SAVE.load(std::sync::atomic::Ordering::SeqCst), 1);

        // Nothing changed since the last save: nothing is saved, nothing runs.
        let before = writes();
        save_changes(dir.path(), Some(&changed), &changed, after_save);
        assert!(flush(FLUSH));
        assert_eq!(writes(), before);
        assert_eq!(AFTER_SAVE.load(std::sync::atomic::Ordering::SeqCst), 1);

        // Before its first save, the page is compared with what's saved.
        let first = Settings { comb_motion: false, ..on_disk.clone() };
        save_changes(dir.path(), None, &first, after_save);
        assert!(flush(FLUSH));
        assert_eq!(Settings::load(dir.path()), first);
        assert_eq!(AFTER_SAVE.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn a_queued_change_and_a_direct_update_are_saved_in_the_order_they_came() {
        let _store = ScopedStore::new();
        let dir = tempfile::tempdir().unwrap();
        saved(dir.path());
        {
            // Held, so the writer thread can't save these first.
            let _held = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            save_in_background(dir.path(), |s| s.star_prompt_minutes = 1);
            save_in_background(dir.path(), |s| s.amoled = true);
        }
        Settings::update(dir.path(), |s| {
            assert_eq!(s.star_prompt_minutes, 1, "the change queued before comes first");
            s.star_prompt_minutes = 2;
        })
        .unwrap();
        save_in_background(dir.path(), |s| {
            assert_eq!(s.star_prompt_minutes, 2, "made on what the update saved");
            s.star_prompt_minutes += 1;
        });
        assert!(flush(FLUSH));
        let on_disk = Settings::load(dir.path());
        assert_eq!(on_disk.star_prompt_minutes, 3);
        assert!(on_disk.amoled);
    }

    #[test]
    fn saves_from_two_threads_at_once_keep_both_changes() {
        let _store = ScopedStore::new();
        let store = SCOPED_STORE.with(|scoped| scoped.borrow().clone()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        saved(dir.path());
        const ROUNDS: u32 = 50;
        std::thread::scope(|scope| {
            for queued in [false, true] {
                let store = store.clone();
                let dir = dir.path();
                scope.spawn(move || {
                    SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = Some(store));
                    for _ in 0..ROUNDS {
                        if queued {
                            save_in_background(dir, |s| s.community_prompt_count += 1);
                        } else {
                            Settings::update(dir, |s| s.star_prompt_minutes += 1).unwrap();
                        }
                    }
                    SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = None);
                });
            }
        });
        assert!(flush(FLUSH));
        let on_disk = Settings::load(dir.path());
        assert_eq!(on_disk.star_prompt_minutes, ROUNDS);
        assert_eq!(on_disk.community_prompt_count, ROUNDS);
    }

    #[test]
    fn a_failed_save_waits_and_is_saved_once_the_file_can_be_written() {
        static AFTER_SAVE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        fn after_save() {
            AFTER_SAVE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let _store = ScopedStore::new();
        let dir = tempfile::tempdir().unwrap();
        Settings::update(dir.path(), |s| s.amoled = true).unwrap();
        let page = (*saved(dir.path())).clone();
        // A folder where the temp file goes: every write fails.
        let tmp = Settings::path(dir.path()).with_extension("json.tmp");
        fs::create_dir(&tmp).unwrap();
        let changed = Settings { comb_motion: false, ..page.clone() };
        save_changes(dir.path(), Some(&page), &changed, after_save);
        assert!(!flush(std::time::Duration::from_millis(300)), "it can't be saved yet");
        assert!(Settings::load(dir.path()).comb_motion, "the old file is whole");
        assert_eq!(AFTER_SAVE.load(std::sync::atomic::Ordering::SeqCst), 0, "only after a save");
        // A direct update fails and says so; the change waiting stays.
        assert!(Settings::update(dir.path(), |s| s.backdrop = false).is_err());
        save_in_background(dir.path(), |s| s.enter_sends = true);

        // Quitting with changes waiting: they're saved once the file can be written.
        fs::remove_dir(&tmp).unwrap();
        assert!(flush(FLUSH));
        let on_disk = Settings::load(dir.path());
        assert!(on_disk.amoled && !on_disk.comb_motion && on_disk.enter_sends);
        assert!(on_disk.backdrop, "the update that failed isn't saved later");
        assert_eq!(AFTER_SAVE.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(!tmp.exists());
    }

    #[test]
    fn a_burst_of_changes_from_the_page_is_one_save() {
        let _store = ScopedStore::new();
        let dir = tempfile::tempdir().unwrap();
        let mut page = (*saved(dir.path())).clone();
        {
            // Held while the burst comes, as a save in progress would be.
            let _held = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            for i in 0..100 {
                let next = Settings { amoled: i % 2 == 0, star_prompt_minutes: i, ..page.clone() };
                save_changes(dir.path(), Some(&page), &next, || {});
                page = next;
            }
        }
        assert!(flush(FLUSH));
        assert_eq!(writes(), 1, "100 changes, one save");
        let on_disk = Settings::load(dir.path());
        assert_eq!(on_disk.star_prompt_minutes, 99);
        assert!(!on_disk.amoled);
    }

    #[test]
    fn a_newer_builds_key_stays_until_a_queued_change_changes_the_file() {
        let _store = ScopedStore::new();
        let dir = tempfile::tempdir().unwrap();
        let path = Settings::path(dir.path());
        fs::write(&path, r#"{ "theme": "graphite", "someFutureSetting": 1 }"#).unwrap();
        let page = (*saved(dir.path())).clone();
        save_changes(dir.path(), Some(&page), &page, || {});
        save_in_background(dir.path(), |s| s.theme = Theme::Graphite);
        Settings::update(dir.path(), |_| {}).unwrap();
        assert!(flush(FLUSH));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("someFutureSetting"), "{text}");

        save_in_background(dir.path(), |s| s.amoled = true);
        assert!(flush(FLUSH));
        let on_disk: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(on_disk.get("someFutureSetting").is_none());
        assert_eq!(on_disk["theme"], "graphite");
        assert_eq!(on_disk["amoled"], true);
        assert_eq!(sorted_keys(&on_disk), ALWAYS_SAVED_KEYS);
    }

    #[test]
    fn a_file_gone_or_corrupt_meanwhile_gets_the_last_saved_settings_back() {
        let _store = ScopedStore::new();
        let dir = tempfile::tempdir().unwrap();
        let path = Settings::path(dir.path());
        Settings::update(dir.path(), |s| {
            s.amoled = true;
            s.theme = Theme::Graphite;
        })
        .unwrap();
        saved(dir.path());

        fs::write(&path, "{ not json").unwrap();
        save_in_background(dir.path(), |s| s.comb_motion = false);
        assert!(flush(FLUSH));
        let on_disk = Settings::load(dir.path());
        assert!(on_disk.amoled && on_disk.theme == Theme::Graphite && !on_disk.comb_motion);
        assert!(dir.path().join("desktop-settings.json.corrupt").exists(), "set aside, not deleted");

        fs::remove_file(&path).unwrap();
        Settings::update(dir.path(), |s| s.backdrop = false).unwrap();
        let on_disk = Settings::load(dir.path());
        assert!(on_disk.amoled && !on_disk.comb_motion && !on_disk.backdrop);
    }

    #[test]
    fn a_new_install_gets_no_file_until_something_changes() {
        let _store = ScopedStore::new();
        let dir = tempfile::tempdir().unwrap();
        let page = (*saved(dir.path())).clone();
        Settings::update(dir.path(), |_| {}).unwrap();
        save_changes(dir.path(), Some(&page), &page, || {});
        assert!(flush(FLUSH));
        assert!(!Settings::path(dir.path()).exists());
        assert_eq!(writes(), 0);
    }

    #[test]
    fn a_change_the_writer_takes_while_an_update_finishes_still_counts() {
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        use std::sync::mpsc;
        use std::time::Duration;
        let _store = ScopedStore::new();
        let store = SCOPED_STORE.with(|scoped| scoped.borrow().clone()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        saved(dir.path());

        // Each pause point stops once, says so, and waits to be let go.
        let (reached_tx, reached) = mpsc::channel::<Pause>();
        let (go_update_tx, go_update) = mpsc::channel::<()>();
        let (go_writer_tx, go_writer) = mpsc::channel::<()>();
        let go = [std::sync::Mutex::new(go_update), std::sync::Mutex::new(go_writer)];
        let first = [AtomicBool::new(true), AtomicBool::new(true)];
        *store.pause.lock().unwrap() = Some(std::sync::Arc::new(move |at: Pause| {
            let index = match at {
                Pause::UpdateSaved => 0,
                Pause::WriterTookChanges => 1,
            };
            if first[index].swap(false, SeqCst) {
                let _ = reached_tx.send(at);
                let _ = go[index].lock().unwrap().recv_timeout(Duration::from_secs(10));
            }
        }));

        let update = {
            let store = store.clone();
            let dir = dir.path().to_path_buf();
            std::thread::spawn(move || {
                SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = Some(store));
                Settings::update(&dir, |s| s.star_prompt_minutes = 1)
            })
        };
        // The update has saved its file and not yet marked what it took done.
        assert_eq!(reached.recv_timeout(Duration::from_secs(10)).unwrap(), Pause::UpdateSaved);
        // A change for the writer, which takes it as soon as it may save.
        save_in_background(dir.path(), |s| s.community_prompt_count += 1);
        // Whether the writer got to save it before the update was done.
        let took = reached.recv_timeout(Duration::from_millis(500));
        go_update_tx.send(()).unwrap();
        update.join().unwrap().unwrap();
        // Made on the settings as they'll be: with the first change in
        // them, whether the writer holds it or it still waits.
        save_in_background(dir.path(), |s| s.community_prompt_count += 1);
        go_writer_tx.send(()).unwrap();
        assert!(flush(FLUSH));
        let on_disk = Settings::load(dir.path());
        assert_eq!(on_disk.star_prompt_minutes, 1);
        assert_eq!(on_disk.community_prompt_count, 2, "the writer had taken the first change: {took:?}");
    }

    /// Waits until `flag` is set, for at most 10 s.
    fn wait_for(flag: &std::sync::atomic::AtomicBool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !flag.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(std::time::Instant::now() < deadline, "waited 10 s");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn flush_waits_for_the_after_save_callback_to_finish() {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
        static STARTED: AtomicBool = AtomicBool::new(false);
        static LET_GO: AtomicBool = AtomicBool::new(false);
        static DONE: AtomicU32 = AtomicU32::new(0);
        fn after_save() {
            STARTED.store(true, SeqCst);
            wait_for(&LET_GO);
            DONE.fetch_add(1, SeqCst);
        }
        let _store = ScopedStore::new();
        let dir = tempfile::tempdir().unwrap();
        let page = (*saved(dir.path())).clone();
        save_changes(dir.path(), Some(&page), &Settings { amoled: true, ..page.clone() }, after_save);
        wait_for(&STARTED);
        // The change is on disk and the callback is running: not done yet.
        let early = flush(std::time::Duration::from_millis(300));
        LET_GO.store(true, SeqCst);
        assert!(!early, "flush returned while the after-save callback was still running");
        assert!(flush(FLUSH));
        assert_eq!(DONE.load(SeqCst), 1, "flush returned before the callback finished");
    }

    #[test]
    fn a_change_made_while_an_update_finishes_is_made_on_what_the_update_saved() {
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        use std::sync::mpsc;
        use std::time::Duration;
        static IN_CALLBACK: AtomicBool = AtomicBool::new(false);
        static LET_CALLBACK_GO: AtomicBool = AtomicBool::new(false);
        fn after_save() {
            IN_CALLBACK.store(true, SeqCst);
            wait_for(&LET_CALLBACK_GO);
        }
        let _store = ScopedStore::new();
        let store = SCOPED_STORE.with(|scoped| scoped.borrow().clone()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let page = (*saved(dir.path())).clone();

        // The direct update stops once its file is saved, until let go.
        let (reached_tx, reached) = mpsc::channel::<Pause>();
        let (go_tx, go) = mpsc::channel::<()>();
        let go = std::sync::Mutex::new(go);
        *store.pause.lock().unwrap() = Some(std::sync::Arc::new(move |at: Pause| {
            if at == Pause::UpdateSaved {
                let _ = reached_tx.send(at);
                let _ = go.lock().unwrap().recv_timeout(Duration::from_secs(10));
            }
        }));

        // The writer thread is kept in its after-save callback, so the
        // changes below wait for the direct update to take them.
        save_changes(dir.path(), Some(&page), &Settings { amoled: true, ..page.clone() }, after_save);
        wait_for(&IN_CALLBACK);
        save_in_background(dir.path(), |s| {
            s.star_prompt_minutes = 1;
            s.community_prompt_count = 1;
        });
        let update = {
            let store = store.clone();
            let dir = dir.path().to_path_buf();
            std::thread::spawn(move || {
                SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = Some(store));
                Settings::update(&dir, |s| {
                    assert_eq!(s.star_prompt_minutes, 1, "takes the changes waiting first");
                    s.star_prompt_minutes = 2;
                    s.community_prompt_count = 2;
                })
            })
        };
        // The update has saved its file and not yet marked what it took done.
        assert_eq!(reached.recv_timeout(Duration::from_secs(10)).unwrap(), Pause::UpdateSaved);
        // Back to the value the update took from the writer, and one made
        // from the saved value: both come after the update.
        save_in_background(dir.path(), |s| s.star_prompt_minutes = 1);
        save_in_background(dir.path(), |s| s.community_prompt_count += 10);
        go_tx.send(()).unwrap();
        update.join().unwrap().unwrap();
        LET_CALLBACK_GO.store(true, SeqCst);
        assert!(flush(FLUSH));
        let on_disk = Settings::load(dir.path());
        assert_eq!(on_disk.star_prompt_minutes, 1, "set back after the update, so saved");
        assert_eq!(on_disk.community_prompt_count, 12, "made on the update's 2");
    }

    #[test]
    fn a_remembered_value_is_saved_over_one_edited_into_the_file() {
        let _store = ScopedStore::new();
        let dir = tempfile::tempdir().unwrap();
        let start = (*saved(dir.path())).clone();
        assert!(!start.popups_paused);
        // Edited outside this process, as this process still plans the old values.
        let edited = Settings { popups_paused: true, phone_sound_volume: 7, ..start.clone() };
        fs::write(Settings::path(dir.path()), serde_json::to_string_pretty(&edited).unwrap()).unwrap();

        save_popups_paused(dir.path(), false);
        save_phone_sound_volume(dir.path(), start.phone_sound_volume);
        assert!(flush(FLUSH));
        let on_disk = Settings::load(dir.path());
        assert!(!on_disk.popups_paused, "remembered as not paused");
        assert_eq!(on_disk.phone_sound_volume, start.phone_sound_volume);
    }
}
