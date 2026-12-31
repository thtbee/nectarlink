// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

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
pub(super) fn default_tray_one_colour() -> bool {
    cfg!(target_os = "macos")
}

/// How long NectarLink's own pop-ups can stay. A time from a newer version: until closed.
pub fn normalize_own_popup_seconds(seconds: i32) -> i32 {
    if matches!(seconds, 15 | 60) { seconds } else { 0 }
}

pub fn normalize_notification_media(value: &str) -> String {
    CallMedia::parse_or(value, CallMedia::Nothing).key().to_owned()
}

pub fn normalize_call_media(value: &str) -> String {
    CallMedia::parse(value).key().to_owned()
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

/// The sizes Settings offers, in percent.
pub const UI_SCALES: [u16; 4] = [100, 110, 125, 150];

/// How many days the Timeline keeps, as Settings offers them (0: no limit).
pub const TIMELINE_RETENTION_DAY_CHOICES: [u32; 4] = [30, 90, 365, 0];
/// How many days chat notes keep, as Settings offers them (0: no limit of
/// their own).
pub const CHAT_RETENTION_DAY_CHOICES: [u32; 4] = [0, 1, 7, 30];
/// What a playing track's time shows: what's left, its length, or both.
pub const MEDIA_TIMES: [&str; 3] = ["remaining", "total", "both"];
/// Where Nectar Island sits along its edge of the screen.
pub const ISLAND_POSITIONS: [&str; 3] = ["left", "center", "right"];
/// Nectar Island's look: always dark, or like the app.
pub const ISLAND_LOOKS: [&str; 2] = ["dark", "theme"];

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

/// The Direction setting (#1696) that lays the app out from left to right in a
/// language written from right to left. "" is the language's own.
pub const LEFT_TO_RIGHT: &str = "ltr";

fn default_smooth_motion() -> bool {
    cfg!(windows)
}

fn default_text_rendering() -> String {
    "auto".into()
}

/// One of [`TEXT_RENDERINGS`]; anything else is `auto`.
pub fn normalize_text_rendering(value: &str) -> String {
    if TEXT_RENDERINGS.contains(&value) { value.into() } else { default_text_rendering() }
}

fn default_reduce_motion() -> String {
    crate::motion::DEFAULT.into()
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

/// What can go at each start (#1810), by the words `start_empty` is made of.
pub const START_EMPTY_KINDS: [&str; 5] = ["clipboard", "transfers", "chats", "notifications", "timeline"];

/// The [`START_EMPTY_KINDS`] in `value`, in their order, with commas between them.
pub fn normalize_start_empty(value: &str) -> String {
    let chosen: Vec<&str> = value.split(',').map(str::trim).collect();
    START_EMPTY_KINDS.into_iter().filter(|kind| chosen.contains(kind)).collect::<Vec<_>>().join(",")
}

/// Whether `kind` goes at each start, for a `start_empty` setting. Nothing does for one
/// that can't be read: deleting is never a guess.
pub fn starts_without(value: &str, kind: &str) -> bool {
    value.split(',').any(|chosen| chosen.trim() == kind)
}

/// What the core deletes as it starts, for a `start_empty` setting. The notification history
/// is this app's own (`notification_store::start_empty_at`).
pub fn start_empty(value: &str) -> nectarlink_core::StartEmpty {
    let has = |kind: &str| starts_without(value, kind);
    nectarlink_core::StartEmpty {
        clipboard: has("clipboard"),
        transfers: has("transfers"),
        chats: has("chats"),
        timeline: has("timeline"),
    }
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

fn default_phone_sound_volume() -> u8 {
    100
}

fn default_battery_low_threshold() -> u8 {
    15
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
    /// Animations step at the screen's own refresh rate instead of about 60
    /// times a second. Only measured on Windows, so it starts off elsewhere.
    #[serde(default = "default_smooth_motion")]
    pub smooth_motion: bool,
    /// The desktop draws the main window's title bar on Linux (#1847).
    #[serde(default)]
    pub system_title_bar: bool,
    /// What setup turned off before a phone was paired, for the first one
    /// that pairs: names of its switches with commas between.
    #[serde(default)]
    pub first_phone_off: String,
    /// Closing the window keeps NectarLink running in the tray.
    #[serde(default = "default_close_to_tray", alias = "close_to_tray")]
    pub close_to_tray: bool,
    /// The user has said what closing the window does (#814): the first close
    /// asks until then. A file from before the question lacks the key, and
    /// those installs already live with closing to the tray, so it reads as
    /// true there; only a new install starts without it.
    #[serde(default = "default_true", alias = "close_choice_made")]
    pub close_choice_made: bool,
    /// Hide NectarLink's system tray (or menu bar) icon (#1514). Off by default;
    /// the app still runs in the background and reopens when launched again.
    #[serde(default, alias = "hide_tray_icon")]
    pub hide_tray_icon: bool,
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
    /// What scrolling over the media tray icon does (#1854): "none" (default) or
    /// "skip" (back and forward in the track, by [`Settings::skip_seconds`]).
    #[serde(default = "default_media_tray_wheel", alias = "media_tray_wheel")]
    pub media_tray_wheel: String,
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
    /// How far Skip back and Skip forward go, in seconds ([`SKIP_SECONDS`]).
    #[serde(default = "default_skip_seconds", alias = "skip_seconds")]
    pub skip_seconds: u16,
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
    /// Clicking a text or call notification in the app's own list opens its
    /// conversation in Messages or the Calls page, not the phone's app in a
    /// mirror window (off by default).
    pub open_notifications_in_app: bool,
    /// The count of unread texts and missed calls on the app's icons: the Dock,
    /// the taskbar and the tray.
    #[serde(default = "default_true")]
    pub app_icon_badge: bool,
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
    /// The song's cover in that status, found online by its title and
    /// artist. Off by default.
    #[serde(alias = "discord_cover")]
    pub discord_cover: bool,
    /// The app's language: a locale name from `i18n::LANGUAGES`, or "" for
    /// the system's.
    pub language: String,
    /// How the windows are laid out in Arabic and Persian (#1696): "" as the
    /// language reads, or [`LEFT_TO_RIGHT`].
    pub layout_direction: String,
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
    /// More bass, treble and loudness in the PC's sound on a phone, for its
    /// small speaker.
    #[serde(default)]
    pub boost_phone_speaker: bool,
    /// Outgoing PC screen share, with zero following the phone.
    pub pc_screen_resolution: i32,
    pub pc_screen_fps: i32,
    /// A virtual monitor that another PC showed leaves the desktop while nobody
    /// looks at it (#1808, Windows).
    pub extra_monitor_follows: bool,
    /// This PC's name on other devices, or "" for its hostname (#648).
    pub own_name: String,
    /// Quiet phone notification pop-ups on the PC while the phone is in Do Not Disturb.
    #[serde(alias = "sync_dnd")]
    pub sync_dnd: bool,
    /// What PC media does briefly when a phone notification sounds (#1090).
    pub notification_media: String,
    /// How long NectarLink's own pop-ups stay, in seconds; 0 until they're closed (#1732).
    pub own_popup_seconds: i32,
    /// Wherever this PC types on the phone (mirroring and app windows, Type on
    /// phone, the phone beside it), Enter sends and Shift+Enter or Ctrl+Enter
    /// makes a new line.
    #[serde(default, alias = "enter_sends")]
    pub enter_sends: bool,
    /// Whether a mirroring window asked if Enter should send, or the setting
    /// was changed by hand: either way it isn't asked again.
    #[serde(default)]
    pub enter_sends_asked: bool,
    /// In mirroring and app windows, right-click is a long press instead of Back.
    #[serde(default)]
    pub right_click_long_press: bool,
    /// In mirroring and app windows, the mouse is a mouse to the phone's apps,
    /// with hover and its own buttons, instead of a finger (#1856). Only where
    /// the phone takes one (Elevated).
    #[serde(default)]
    pub mirror_mouse: bool,
    /// Apps offers the desktop of a phone that shows it in a window (Samsung
    /// DeX, Android's desktop mode; Elevated). Off until it's tried more.
    #[serde(default)]
    pub phone_desktop: bool,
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
    /// Reduce motion (#1605): "system" follows the desktop, "on" and "off"
    /// decide for NectarLink alone (`crate::motion`).
    #[serde(default = "default_reduce_motion")]
    pub reduce_motion: String,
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
    /// The apps pinned on every phone (#1628), by app key, in order. Set while
    /// the phones share their pins: then this list stands in for each phone's
    /// own in `pinned_apps`, a phone paired later included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_pinned_apps: Option<Vec<String>>,
    /// Apps hidden from Apps (#1606), by device ID: app keys. They stay on
    /// the phone, and Apps shows them again on request.
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub hidden_apps: std::collections::HashMap<String, Vec<String>>,
    /// The apps hidden from Apps on every phone (#1628), by app key. Set
    /// while hiding an app applies to all phones: then this list stands in
    /// for each phone's own in `hidden_apps`, a phone paired later included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_hidden_apps: Option<Vec<String>>,
    /// Groups of apps that open together (#1085), each on one phone, in the
    /// order they were made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub app_groups: Vec<AppGroup>,
    /// The phones whose Apps page leaves out turned-off apps (#1606), by
    /// device ID. Shown by default, as they always were.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps_hide_off: Vec<String>,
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
    /// Movable pages hidden from the sidebar (#1608), in the default order;
    /// they stay reachable from the Command Palette and links.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_rail_pages: Vec<String>,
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
    /// Start the phone's camera when an app opens the virtual camera, and stop
    /// it when the last one closes it (#1665, Windows).
    #[serde(default)]
    pub webcam_auto_start: bool,
    /// Where a phone's microphone plays (an output endpoint ID; `None`: a
    /// virtual audio cable if there is one, else the default output).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone_mic_output: Option<String>,
    /// The phone whose microphone to use (`None`: the first connected one that lends it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone_mic_phone: Option<String>,
    /// How loud a phone's microphone plays, in percent (50 to 400).
    pub phone_mic_gain: u32,
    /// Start the phone's microphone when an app opens the one it plays into, and
    /// stop it when the last one closes it (#1665, Windows and Linux).
    #[serde(default)]
    pub phone_mic_auto_start: bool,
    /// The microphone a phone call records on this PC (an input endpoint ID;
    /// `None`: Windows' default communications microphone).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_mic: Option<String>,
    /// What a phone call plays on here (an output endpoint ID, or
    /// [`crate::call_output::COMMUNICATIONS`]; `None`: the default output).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_speaker: Option<String>,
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
    /// What's deleted from this PC each time NectarLink starts, of [`START_EMPTY_KINDS`]
    /// with commas between them ("": nothing).
    pub start_empty: String,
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
    /// Global hotkey that takes the mouse to the phone beside this PC, or back
    /// (#1411; Windows). Empty, as are the next four, until the user sets one.
    pub beside_switch_hotkey: String,
    /// Global hotkey that turns Beside this PC on or off on the left (Windows).
    pub beside_left_hotkey: String,
    /// The same on the right.
    pub beside_right_hotkey: String,
    /// The same at the top (#1450).
    pub beside_top_hotkey: String,
    /// Global hotkey that keeps the mouse on this PC, or lets it go over again (Windows).
    #[serde(default)]
    pub mouse_stays_hotkey: String,
    /// Global hotkey that locks the phone (#1633; Windows and Linux).
    pub lock_phone_hotkey: String,
    /// The keys for Back, Home, Recent apps and the notifications while a
    /// mirroring or app window has the keyboard (#1857). Never global, and
    /// empty until the user sets them.
    #[serde(default)]
    pub mirror_back_hotkey: String,
    #[serde(default)]
    pub mirror_home_hotkey: String,
    #[serde(default)]
    pub mirror_recents_hotkey: String,
    #[serde(default)]
    pub mirror_notifications_hotkey: String,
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
    /// Where the phones' folders are mounted on Linux (`None` = `~/Nectarlink`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phones_folder: Option<PathBuf>,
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
    /// When timed incognito ends (#1611), in Unix seconds: the clipboard
    /// history's incognito is turned off then, after a restart too. Unset
    /// while incognito is off, or on until it's turned off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incognito_until: Option<u64>,
    /// Pausing pop-ups lasts across restarts until it's resumed (#442).
    #[serde(default, alias = "keep_popups_paused")]
    pub keep_popups_paused: bool,
    /// Whether pop-ups were paused, kept only with `keep_popups_paused`.
    #[serde(default, alias = "popups_paused")]
    pub popups_paused: bool,
    /// Use phones' USB debugging (adb) for USB features; off, never ask (#439).
    #[serde(default = "default_true", alias = "usb_debugging")]
    pub usb_debugging: bool,
    /// The adb page and its commands on the selected phone (#1733). Off, there's no page.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adb_commands: bool,
    /// The commands and lists of them saved on that page, for it and for automation rules.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub adb_saved_commands: Vec<crate::adb_commands::SavedAdbCommand>,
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
    /// The devices around this PC's monitors, for its mouse to go over an edge
    /// to (#107, #1807).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beside_places: Vec<BesidePlace>,
    /// The monitors no device can be put at, by the ID a place has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beside_left_out: Vec<String>,
    /// The one of them that 0.1.7 and older know, which have only one: its device
    /// ID. Empty: none. Read only from a file without places, by [`Settings::sanitized`].
    #[serde(default, skip_serializing_if = "String::is_empty", alias = "phone_beside")]
    pub phone_beside: String,
    /// Its side: "left" or "right" when there's one there, which is all they know.
    #[serde(default, skip_serializing_if = "String::is_empty", alias = "phone_beside_side")]
    pub phone_beside_side: String,
    /// The device the mouse went to last, or that was put beside the PC last,
    /// for the shortcuts.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub phone_beside_last: String,
    /// Hide the PC's cursor while its mouse is on the phone (or PC) beside it (#1329).
    #[serde(default = "default_true", alias = "hide_cursor_on_phone")]
    pub hide_cursor_on_phone: bool,
    /// The mouse goes over to no device beside this PC (Discussion #432). Stays until it's
    /// turned off.
    #[serde(default)]
    pub mouse_stays_here: bool,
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
    /// The phone `stream_pc_audio_to_phone` is on for: the one that turned it on,
    /// if it may without asking. `None` when it was turned on here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pc_audio_phone: Option<String>,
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
    /// Save an iPhone's HEIC photos as JPEG, which the iPhone makes of them.
    #[serde(default)]
    pub iphone_photos_as_jpeg: bool,
    /// What an imported settings file had that this version doesn't know, for the first one
    /// that does ([`transfer::take_kept`]).
    #[serde(default, skip_serializing_if = "Unknown::is_empty")]
    pub import_later: Unknown,
    /// What a newer version saved and this one doesn't know: it stays in the file, for when
    /// that version is back.
    #[serde(flatten)]
    pub newer: Unknown,
}

/// Settings by their key in the file.
pub type Unknown = serde_json::Map<String, serde_json::Value>;

/// The most settings of a newer version that are kept, and their size together as JSON, so
/// a damaged file doesn't stay large for good.
pub const MAX_UNKNOWN: usize = 200;
pub const MAX_UNKNOWN_BYTES: usize = 64 * 1024;

/// What's kept of `unknown`: names as settings have them, up to the limits.
pub(crate) fn within_limits(unknown: Unknown) -> Unknown {
    let is_name = |key: &str| {
        key.len() <= 64
            && key.starts_with(|c: char| c.is_ascii_lowercase())
            && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    let mut room = MAX_UNKNOWN_BYTES;
    unknown
        .into_iter()
        .filter(|(key, value)| {
            let size = key.len() + value.to_string().len();
            let fits = is_name(key) && size <= room;
            if fits {
                room -= size;
            }
            fits
        })
        .take(MAX_UNKNOWN)
        .collect()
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
            smooth_motion: default_smooth_motion(),
            system_title_bar: false,
            first_phone_off: String::new(),
            close_to_tray: default_close_to_tray(),
            close_choice_made: false,
            hide_tray_icon: false,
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
            media_tray_wheel: default_media_tray_wheel(),
            media_tray_left_click: default_media_tray_left_click(),
            media_tray_double_click: default_media_tray_double_click(),
            media_tray_middle_click: default_media_tray_middle_click(),
            media_tray_middle_double_click: default_media_tray_middle_double_click(),
            skip_seconds: default_skip_seconds(),
            detailed_log: false,
            local_contacts_system: false,
            auto_clipboard: true,
            clipboard_history: true,
            clipboard_move_to_top: true,
            offline_clipboard_retry: default_offline_clipboard_retry(),
            suggest_clipboard_actions: true,
            auto_copy_otp: false,
            open_notifications_in_app: false,
            app_icon_badge: true,
            clear_copied_otp: true,
            mark_read_on_phone: false,
            show_chat_apps_in_messages: true,
            pause_media_on_call: true,
            call_media: CallMedia::Pause.key().to_owned(),
            call_media_skip_quiet: true,
            exclusive_playback: false,
            discord_presence: false,
            discord_cover: false,
            mute_while_watched: true,
            boost_phone_speaker: false,
            pc_screen_resolution: 0,
            pc_screen_fps: 0,
            extra_monitor_follows: true,
            own_name: String::new(),
            language: String::new(),
            layout_direction: String::new(),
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
            own_popup_seconds: 0,
            enter_sends: false,
            enter_sends_asked: false,
            right_click_long_press: false,
            mirror_mouse: false,
            phone_desktop: false,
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
            reduce_motion: default_reduce_motion(),
            phone_picture: default_phone_picture(),
            settings_layout: SETTINGS_LAYOUT_SIDEBAR.into(),
            settings_layout_offer: false,
            settings_layout_offer_done: false,
            keep_screen_off: Vec::new(),
            device_nicknames: std::collections::HashMap::new(),
            pinned_apps: std::collections::HashMap::new(),
            shared_pinned_apps: None,
            hidden_apps: std::collections::HashMap::new(),
            shared_hidden_apps: None,
            app_groups: Vec::new(),
            apps_hide_off: Vec::new(),
            home_layouts: crate::home_layout::HomeLayouts::default(),
            rail_devices: Vec::new(),
            rail_pages: Vec::new(),
            hidden_rail_pages: Vec::new(),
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
            webcam_auto_start: false,
            webcam_camera: default_webcam_camera(),
            webcam_source: default_webcam_source(),
            webcam_file: None,
            phone_mic_output: None,
            phone_mic_phone: None,
            phone_mic_gain: crate::phone_mic::DEFAULT_GAIN,
            phone_mic_auto_start: false,
            call_mic: None,
            call_speaker: None,
            timeline_retention_days: 90,
            chat_retention_days: 0,
            start_empty: String::new(),
            continuity_photo_hotkey: "Ctrl+Alt+C".into(),
            continuity_scan_hotkey: "Ctrl+Alt+D".into(),
            command_palette_hotkey: "Ctrl+Alt+Space".into(),
            shelf_hotkey: "Ctrl+Alt+S".into(),
            type_otp_hotkey_on: false,
            type_otp_hotkey: DEFAULT_TYPE_OTP_HOTKEY.into(),
            beside_switch_hotkey: String::new(),
            beside_left_hotkey: String::new(),
            beside_right_hotkey: String::new(),
            beside_top_hotkey: String::new(),
            mouse_stays_hotkey: String::new(),
            lock_phone_hotkey: String::new(),
            mirror_back_hotkey: String::new(),
            mirror_home_hotkey: String::new(),
            mirror_recents_hotkey: String::new(),
            mirror_notifications_hotkey: String::new(),
            local_api_enabled: false,
            local_api_port: default_local_api_port(),
            local_api_private: false,
            agent_access_enabled: false,
            agent_read_only: false,
            clipboard_auto_copy_received_files: true,
            open_shared_files: false,
            received_folder: None,
            phones_folder: None,
            screen_edge_drop: false,
            screen_edge_drop_side: default_edge_drop_side(),
            sync_wifi_only: false,
            sync_passwords: false,
            smaller_copied_photo_png: false,
            clipboard_excluded_apps: Vec::new(),
            clipboard_history_excluded_apps: Vec::new(),
            incognito_until: None,
            keep_popups_paused: false,
            popups_paused: false,
            usb_debugging: true,
            adb_commands: false,
            adb_saved_commands: Vec::new(),
            bluetooth_link: false,
            notification_history_days: 1,
            notification_badge_all: false,
            mirror_quality: String::new(),
            mirror_fps: 60,
            flow_follow_clipboard: true,
            beside_places: Vec::new(),
            beside_left_out: Vec::new(),
            phone_beside: String::new(),
            phone_beside_side: String::new(),
            phone_beside_last: String::new(),
            hide_cursor_on_phone: true,
            mouse_stays_here: false,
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
            pc_audio_phone: None,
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
            iphone_photos_as_jpeg: false,
            import_later: Unknown::new(),
            newer: Unknown::new(),
        }
    }
}

impl Settings {
    pub fn sanitized(mut self) -> Self {
        // One with a `_` is from an early version, not a newer one.
        self.newer.retain(|key, _| !key.contains('_'));
        self.newer = within_limits(self.newer);
        self.import_later = within_limits(self.import_later);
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
        if self.layout_direction != LEFT_TO_RIGHT {
            self.layout_direction = String::new();
        }
        self.reduce_motion = crate::motion::normalize(&self.reduce_motion).into();
        self.phone_picture = normalize_phone_picture(&self.phone_picture);
        self.start_empty = normalize_start_empty(&self.start_empty);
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
        self.skip_seconds = normalize_skip_seconds(self.skip_seconds);
        // A file from before #1090 says only whether calls pause media.
        if self.call_media.trim().is_empty() {
            let legacy = if self.pause_media_on_call { CallMedia::Pause } else { CallMedia::Nothing };
            self.call_media = legacy.key().to_owned();
        }
        self.call_media = normalize_call_media(&self.call_media);
        self.notification_media = normalize_notification_media(&self.notification_media);
        self.own_popup_seconds = normalize_own_popup_seconds(self.own_popup_seconds);
        self.pause_media_on_call = CallMedia::parse(&self.call_media) == CallMedia::Pause;
        self.tray_wheel = normalize_tray_wheel(&self.tray_wheel);
        self.tray_hover = normalize_tray_hover(&self.tray_hover);
        self.media_tray_hover = normalize_media_tray_hover(&self.media_tray_hover);
        self.media_tray_wheel = normalize_media_tray_wheel(&self.media_tray_wheel);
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
        self.hidden_rail_pages = normalize_hidden_rail_pages(&self.hidden_rail_pages);
        let (excluded, history_only) = normalize_clipboard_exclusion_lists(
            std::mem::take(&mut self.clipboard_excluded_apps),
            std::mem::take(&mut self.clipboard_history_excluded_apps),
        );
        self.clipboard_excluded_apps = excluded;
        self.clipboard_history_excluded_apps = history_only;
        self.shelf_device = normalize_shelf_device(self.shelf_device.take());
        self.incognito_until = self.incognito_until.filter(|&until| until > 0);
        self.shared_pinned_apps = self.shared_pinned_apps.take().map(normalize_pinned_apps);
        self.hidden_apps = normalize_hidden_apps(std::mem::take(&mut self.hidden_apps));
        self.shared_hidden_apps = self.shared_hidden_apps.take().map(normalize_app_keys);
        self.app_groups = normalize_app_groups(std::mem::take(&mut self.app_groups));
        self.apps_hide_off = normalize_device_list(std::mem::take(&mut self.apps_hide_off));
        self.shelf_controls.normalize();
        // A file from before there could be several devices has only the older fields.
        if self.beside_places.is_empty() && !self.phone_beside.is_empty() {
            self.beside_places = vec![BesidePlace {
                device: self.phone_beside.clone(),
                side: self.phone_beside_side.clone(),
                ..BesidePlace::default()
            }];
        }
        self.keep_places_in_step();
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

    /// The devices around the monitors, each at one place, and one of them in the
    /// fields older versions read: none there when the last one was taken away.
    pub(super) fn keep_places_in_step(&mut self) {
        self.beside_places = normalize_beside_places(std::mem::take(&mut self.beside_places));
        (self.phone_beside, self.phone_beside_side) = place_for_older(&self.beside_places);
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
}
