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

/// A frame rate the phone is asked for: 30, 60, 90 or 120 (60 otherwise).
pub fn sane_mirror_fps(fps: u32) -> u32 {
    if matches!(fps, 30 | 60 | 90 | 120) { fps } else { 60 }
}

/// Second screen options are versioned on their own, so a backup from an
/// older build can still be read (E3).
pub const SECOND_SCREEN_SCHEMA: u32 = 1;
/// What a Second screen backup file says it is, so another JSON file isn't
/// mistaken for one.
#[allow(dead_code)] // The Second screen page exports backups (D7).
pub const SECOND_SCREEN_BACKUP_FORMAT: &str = "nectarlink.second-screen";
/// Backups are a few hundred bytes; anything this big isn't one.
#[allow(dead_code)] // The Second screen page exports backups (D7).
pub const SECOND_SCREEN_BACKUP_MAX_BYTES: usize = 64 * 1024;
/// Frame rates the PC offers for Second screen (D4): 30, 60 or 120.
pub const SECOND_SCREEN_FPS: &[u32] = &[30, 60, 120];
/// How the picture is sized for the phone (B3).
pub const SECOND_SCREEN_RESOLUTIONS: &[&str] = &["fit", "native", "scaled"];
/// Where the phone shows the picture (D2).
pub const SECOND_SCREEN_ORIENTATIONS: &[&str] = &["auto", "portrait", "landscape"];
/// Scaled resolution is a percentage of the monitor's long edge.
pub const SECOND_SCREEN_SCALE_MIN: u32 = 25;
pub const SECOND_SCREEN_SCALE_MAX: u32 = 400;

fn default_second_screen_fps() -> u32 {
    60
}

fn default_second_screen_quality() -> String {
    "balanced".into()
}

fn default_second_screen_resolution() -> String {
    "fit".into()
}

fn default_second_screen_orientation() -> String {
    "auto".into()
}

fn default_second_screen_scale() -> u32 {
    100
}

/// A frame rate Second screen asks the PC encoder for: 30, 60 or 120 (60
/// otherwise). 120 still falls back to 60 on the host when the encoder or the
/// phone can't keep up (B2, D4).
pub fn sane_second_screen_fps(fps: u32) -> u32 {
    if SECOND_SCREEN_FPS.contains(&fps) { fps } else { default_second_screen_fps() }
}

fn sane_second_screen_quality(quality: &str) -> String {
    match crate::mirror::Quality::parse(quality) {
        crate::mirror::Quality::Sharper => "sharper".into(),
        crate::mirror::Quality::Smoother => "smoother".into(),
        _ => default_second_screen_quality(),
    }
}

fn sane_second_screen_resolution(resolution: &str) -> String {
    let resolution = resolution.trim().to_ascii_lowercase();
    if SECOND_SCREEN_RESOLUTIONS.contains(&resolution.as_str()) {
        resolution
    } else {
        default_second_screen_resolution()
    }
}

fn sane_second_screen_orientation(orientation: &str) -> String {
    let orientation = orientation.trim().to_ascii_lowercase();
    if SECOND_SCREEN_ORIENTATIONS.contains(&orientation.as_str()) {
        orientation
    } else {
        default_second_screen_orientation()
    }
}

fn sane_second_screen_scale(scale: u32) -> u32 {
    scale.clamp(SECOND_SCREEN_SCALE_MIN, SECOND_SCREEN_SCALE_MAX)
}

fn default_island_position() -> String {
    "center".into()
}

fn default_island_look() -> String {
    "dark".into()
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

fn default_webcam_camera() -> String {
    "back".to_owned()
}

fn normalize_webcam_camera(cam: &str) -> String {
    if cam.trim().eq_ignore_ascii_case("front") { "front".to_owned() } else { "back".to_owned() }
}

static CLIPBOARD_AUTO_COPY_FILES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static NECTAR_ISLAND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static STREAM_PC_AUDIO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SHARE_PC_STORAGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static FORWARD_PC_NOTIFICATIONS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static AWAY_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static FLOW_FOLLOW_CLIPBOARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static MIRROR_QUALITY: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static MIRROR_FPS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(60);
static SYNC_PASSWORDS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static KEEP_POPUPS_PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Held while settings are written, and while they're read for a change.
static SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static USB_DEBUGGING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static SYNC_WIFI_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static OPEN_SHARED_FILES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static FOLDER_SYNC_RULES: std::sync::OnceLock<std::sync::Mutex<Vec<crate::folder_sync::FolderSyncRule>>> =
    std::sync::OnceLock::new();
static AUTOMATION_RULES: std::sync::OnceLock<std::sync::Mutex<Vec<crate::automations::AutomationRule>>> =
    std::sync::OnceLock::new();
/// Phones allowed on this PC to start playing its sound on themselves.
static PC_AUDIO_PHONES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
type WindowGeometryState = (Option<String>, Option<i32>, Option<i32>, u32, u32, bool);
static WINDOW_GEOMETRY: std::sync::Mutex<WindowGeometryState> =
    std::sync::Mutex::new((None, None, None, DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT, false));

pub fn clipboard_auto_copy_received_files() -> bool {
    CLIPBOARD_AUTO_COPY_FILES.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_clipboard_auto_copy_received_files(on: bool) {
    CLIPBOARD_AUTO_COPY_FILES.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether a single file shared from the phone opens in its default app on arrival.
pub fn mirror_quality() -> crate::mirror::Quality {
    crate::mirror::Quality::parse(&MIRROR_QUALITY.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The frame rate mirroring asks the phone for (#442).
pub fn mirror_fps() -> u32 {
    MIRROR_FPS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_mirror_fps(fps: u32) {
    MIRROR_FPS.store(sane_mirror_fps(fps), std::sync::atomic::Ordering::Relaxed);
}

pub fn set_mirror_quality(quality: &str) {
    quality.clone_into(&mut MIRROR_QUALITY.lock().unwrap_or_else(|e| e.into_inner()));
}

/// Whether NectarLink uses phones' USB debugging (adb) at all (#439). Off,
/// it never asks a phone on a cable for it: no USB connection, pairing,
/// installing or starting Elevated over USB. Read at startup.
pub fn usb_debugging() -> bool {
    USB_DEBUGGING.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_usb_debugging(on: bool) {
    USB_DEBUGGING.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn sync_passwords() -> bool {
    SYNC_PASSWORDS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_sync_passwords(on: bool) {
    SYNC_PASSWORDS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether pausing pop-ups lasts until it's resumed, even across restarts (#442).
pub fn keep_popups_paused() -> bool {
    KEEP_POPUPS_PAUSED.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_keep_popups_paused(on: bool) {
    KEEP_POPUPS_PAUSED.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Saves whether pop-ups are paused, when that's kept across restarts.
pub fn remember_popups_paused(paused: bool) {
    if !keep_popups_paused() {
        return;
    }
    let dir = crate::core_host::host().data_dir.clone();
    let _ = std::thread::Builder::new().name("save-popups-paused".into()).spawn(move || {
        // Read and written under one lock, so a toggle can't undo a save in between.
        if let Err(e) = Settings::update(&dir, |settings| settings.popups_paused = paused) {
            tracing::warn!(error = %e, "can't save whether pop-ups are paused");
        }
    });
}

pub fn sync_wifi_only() -> bool {
    SYNC_WIFI_ONLY.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_sync_wifi_only(on: bool) {
    SYNC_WIFI_ONLY.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn open_shared_files() -> bool {
    OPEN_SHARED_FILES.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_open_shared_files(on: bool) {
    OPEN_SHARED_FILES.store(on, std::sync::atomic::Ordering::Relaxed);
}

#[allow(dead_code)]
pub fn nectar_island() -> bool {
    NECTAR_ISLAND.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_nectar_island(on: bool) {
    NECTAR_ISLAND.store(on, std::sync::atomic::Ordering::Relaxed);
}

#[allow(dead_code)]
pub fn stream_pc_audio_to_phone() -> bool {
    STREAM_PC_AUDIO.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_stream_pc_audio_to_phone(on: bool) {
    STREAM_PC_AUDIO.store(on, std::sync::atomic::Ordering::Relaxed);
    crate::pc_audio_stream::set_enabled(on);
    crate::deck::broadcast_live_state();
}

pub fn share_pc_storage() -> bool {
    SHARE_PC_STORAGE.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_share_pc_storage(on: bool) {
    SHARE_PC_STORAGE.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn forward_pc_notifications_to_phone() -> bool {
    FORWARD_PC_NOTIFICATIONS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_forward_pc_notifications_to_phone(on: bool) {
    FORWARD_PC_NOTIFICATIONS.store(on, std::sync::atomic::Ordering::Relaxed);
    #[cfg(target_os = "linux")]
    if on {
        crate::pc_notifications::start_listener();
    }
}

/// Whether the PC's clipboard goes to the phone when control moves to it (`input_share`).
pub fn flow_follow_clipboard() -> bool {
    FLOW_FOLLOW_CLIPBOARD.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_flow_follow_clipboard(on: bool) {
    FLOW_FOLLOW_CLIPBOARD.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Sets the phone beside the PC (#107): the mouse goes over to it at that
/// side. An unknown device or side, or an empty one, turns it off.
pub fn set_phone_beside(device: &str, side: &str) {
    let target = device.parse::<nectarlink_core::DeviceId>().ok().zip(crate::pointer_flow::Side::parse(side));
    #[cfg(windows)]
    crate::win::pointer_hooks::configure(target);
    #[cfg(not(windows))]
    let _ = target;
}

#[allow(dead_code)]
pub fn away_mode() -> bool {
    AWAY_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_away_mode(on: bool) {
    AWAY_MODE.store(on, std::sync::atomic::Ordering::Relaxed);
    if let Some(node) = crate::core_host::node() {
        node.set_away_mode(on);
    }
}

static BATTERY_FULL_THRESHOLD: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(100);

pub fn battery_full_threshold() -> u8 {
    BATTERY_FULL_THRESHOLD.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_battery_full_threshold(threshold: u8) {
    let clamped = threshold.clamp(50, 100);
    BATTERY_FULL_THRESHOLD.store(clamped, std::sync::atomic::Ordering::Relaxed);
}

/// The sizes Settings offers, in percent.
pub const UI_SCALES: [u16; 4] = [100, 110, 125, 150];

fn default_ui_scale() -> u16 {
    100
}

fn default_battery_full_threshold() -> u8 {
    100
}

/// Low in Settings (#321), what it always was; Medium is 100 and High 200.
fn default_sound_buffer_ms() -> u16 {
    40
}

static PHONE_SOUND_BUFFER_MS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(40);

/// How much of a phone's sound the PC holds before playing it.
pub fn phone_sound_buffer_ms() -> u32 {
    PHONE_SOUND_BUFFER_MS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_phone_sound_buffer_ms(ms: u16) {
    PHONE_SOUND_BUFFER_MS.store(u32::from(ms.clamp(20, 500)), std::sync::atomic::Ordering::Relaxed);
}

fn default_phone_sound_volume() -> u8 {
    100
}

static PHONE_SOUND_VOLUME: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(100);

/// How loud a phone's sound plays here, `0..=100` of what it sends (#577).
pub fn phone_sound_volume() -> u8 {
    PHONE_SOUND_VOLUME.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_phone_sound_volume(level: u8) {
    PHONE_SOUND_VOLUME.store(level.min(100), std::sync::atomic::Ordering::Relaxed);
}

/// Sets and saves it, for a change from the phone (its volume keys).
pub fn remember_phone_sound_volume(level: u8) {
    set_phone_sound_volume(level);
    let level = phone_sound_volume();
    let dir = crate::core_host::host().data_dir.clone();
    let _ = std::thread::Builder::new().name("save-phone-sound-volume".into()).spawn(move || {
        if let Err(e) = Settings::update(&dir, |settings| settings.phone_sound_volume = level) {
            tracing::warn!(error = %e, "can't save the phone's sound volume");
        }
    });
}

fn default_battery_low_threshold() -> u8 {
    15
}

static BATTERY_LOW_THRESHOLD: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(15);

/// At or under this (and not charging), a phone's battery is low (#478).
pub fn battery_low_threshold() -> u8 {
    BATTERY_LOW_THRESHOLD.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_battery_low_threshold(threshold: u8) {
    BATTERY_LOW_THRESHOLD.store(threshold.clamp(5, 50), std::sync::atomic::Ordering::Relaxed);
}

static NICKNAMES: std::sync::Mutex<Option<std::collections::HashMap<String, String>>> =
    std::sync::Mutex::new(None);

/// Most apps pinned on one phone.
pub const MAX_PINNED_APPS: usize = 24;

static PINNED_APPS: std::sync::Mutex<Option<std::collections::HashMap<String, Vec<String>>>> =
    std::sync::Mutex::new(None);

/// Every phone's pinned apps (#477), by device ID: package names, in order.
pub fn pinned_apps_all() -> std::collections::HashMap<String, Vec<String>> {
    PINNED_APPS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

pub fn set_pinned_apps_all(pins: std::collections::HashMap<String, Vec<String>>) {
    *PINNED_APPS.lock().unwrap_or_else(|e| e.into_inner()) = Some(pins);
}

/// `device`'s pinned apps, in the order they were pinned.
pub fn pinned_apps(device: &str) -> Vec<String> {
    PINNED_APPS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(device).cloned())
        .unwrap_or_default()
}

/// Pins `pkg` on `device` (last, up to [`MAX_PINNED_APPS`]) or unpins it.
pub fn set_app_pinned(device: &str, pkg: &str, on: bool) {
    let mut lock = PINNED_APPS.lock().unwrap_or_else(|e| e.into_inner());
    let map = lock.get_or_insert_default();
    let list = map.entry(device.to_owned()).or_default();
    list.retain(|p| p != pkg);
    if on && list.len() < MAX_PINNED_APPS {
        list.push(pkg.to_owned());
    }
    if list.is_empty() {
        map.remove(device);
    }
}

static KEEP_SCREEN_OFF: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

static OWN_NAME: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// The name the user gave this PC, or "" to go by its hostname (#648).
pub fn own_name() -> String {
    OWN_NAME.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn set_own_name(name: String) {
    *OWN_NAME.lock().unwrap_or_else(|e| e.into_inner()) = name;
}

/// The phones whose screen stays off for mirroring and app windows, by device ID.
pub fn keep_screen_off_phones() -> Vec<String> {
    KEEP_SCREEN_OFF.lock().unwrap_or_else(|e| e.into_inner()).clone()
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
    *KEEP_SCREEN_OFF.lock().unwrap_or_else(|e| e.into_inner()) = phones;
}

pub fn device_nicknames() -> std::collections::HashMap<String, String> {
    NICKNAMES.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

pub fn set_device_nicknames(nicknames: std::collections::HashMap<String, String>) {
    *NICKNAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some(nicknames);
}

pub fn nickname_for(device_id: &str) -> Option<String> {
    let lock = NICKNAMES.lock().unwrap_or_else(|e| e.into_inner());
    lock.as_ref()?.get(device_id).cloned().filter(|s| !s.trim().is_empty())
}

pub fn set_nickname(device_id: &str, nickname: Option<String>) {
    let mut lock = NICKNAMES.lock().unwrap_or_else(|e| e.into_inner());
    let map = lock.get_or_insert_default();
    if let Some(nick) = nickname.filter(|s| !s.trim().is_empty()) {
        map.insert(device_id.to_string(), nick.trim().to_string());
    } else {
        map.remove(device_id);
    }
}

static OBS: std::sync::Mutex<(u16, Option<String>)> = std::sync::Mutex::new((crate::obs::DEFAULT_PORT, None));

/// OBS port and encrypted password, as stored.
pub fn obs_settings() -> (u16, Option<String>) {
    OBS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn set_obs_settings(port: u16, protected_password: Option<String>) {
    *OBS.lock().unwrap_or_else(|e| e.into_inner()) = (port, protected_password);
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
    FOLDER_SYNC_RULES
        .get_or_init(|| std::sync::Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn set_folder_sync_rules(rules: Vec<crate::folder_sync::FolderSyncRule>) {
    *FOLDER_SYNC_RULES
        .get_or_init(|| std::sync::Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = rules;
}

pub fn automation_rules() -> Vec<crate::automations::AutomationRule> {
    AUTOMATION_RULES
        .get_or_init(|| std::sync::Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn set_automation_rules(rules: Vec<crate::automations::AutomationRule>) {
    *AUTOMATION_RULES
        .get_or_init(|| std::sync::Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = rules;
}

/// The phones allowed on this PC to start playing its sound on themselves.
pub fn pc_audio_phones() -> Vec<String> {
    PC_AUDIO_PHONES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn set_pc_audio_phones(phones: Vec<String>) {
    *PC_AUDIO_PHONES.lock().unwrap_or_else(|e| e.into_inner()) = phones;
}

pub fn window_geometry() -> (Option<String>, Option<i32>, Option<i32>, u32, u32, bool) {
    WINDOW_GEOMETRY.lock().unwrap_or_else(|e| e.into_inner()).clone()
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
    *WINDOW_GEOMETRY.lock().unwrap_or_else(|e| e.into_inner()) = (
        screen,
        x,
        y,
        width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH),
        height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT),
        maximized,
    );
}

/// The options chosen for one phone on the Second screen page (D2–D6), saved
/// by device ID like the existing per-device switches. Options only: nothing
/// here identifies the phone or holds a key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SecondScreenDeviceSettings {
    /// 30, 60 or 120 (D4).
    #[serde(default = "default_second_screen_fps")]
    pub fps: u32,
    /// "balanced", "sharper" or "smoother".
    #[serde(default = "default_second_screen_quality")]
    pub quality: String,
    /// "fit" (the phone's long edge), "native" (the monitor's) or "scaled".
    #[serde(default = "default_second_screen_resolution")]
    pub resolution: String,
    /// The percentage of the monitor's long edge, used only with "scaled".
    #[serde(default = "default_second_screen_scale")]
    pub scale_pct: u32,
    /// "auto", "portrait" or "landscape".
    #[serde(default = "default_second_screen_orientation")]
    pub orientation: String,
    /// Touch and drag move the PC's mouse.
    pub touch: bool,
    /// The pen sends pressure and tilt.
    pub pen: bool,
    /// The PC's cursor is part of the picture.
    pub cursor: bool,
    /// Keep the phone's screen on while it shows the PC.
    pub stay_awake: bool,
    /// Extended only (G): remove the virtual display on exit.
    pub remove_virtual_display: bool,
}

impl Default for SecondScreenDeviceSettings {
    fn default() -> Self {
        SecondScreenDeviceSettings {
            fps: default_second_screen_fps(),
            quality: default_second_screen_quality(),
            resolution: default_second_screen_resolution(),
            scale_pct: default_second_screen_scale(),
            orientation: default_second_screen_orientation(),
            touch: true,
            pen: true,
            cursor: true,
            stay_awake: true,
            remove_virtual_display: true,
        }
    }
}

impl SecondScreenDeviceSettings {
    /// Everything within its bounds, so a hand-edited file can't ask an
    /// encoder for a frame rate or scale it refuses.
    pub fn sanitized(mut self) -> Self {
        // Display IDs are 0-based (`win::displays`), so 0 is the primary
        // screen and must stay valid.
        self.fps = sane_second_screen_fps(self.fps);
        self.quality = sane_second_screen_quality(&self.quality);
        self.resolution = sane_second_screen_resolution(&self.resolution);
        self.scale_pct = sane_second_screen_scale(self.scale_pct);
        self.orientation = sane_second_screen_orientation(&self.orientation);
        self
    }
}

/// The exported backup: the options only, never device IDs, names or keys
/// (D3, D7).
#[allow(dead_code)] // The Second screen page exports backups (D7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecondScreenBackup {
    /// Always [`SECOND_SCREEN_BACKUP_FORMAT`], so another JSON file isn't
    /// taken for a backup.
    pub format: String,
    pub schema: u32,
    pub options: SecondScreenDeviceSettings,
}

#[allow(dead_code)] // The Second screen page reads and writes these (D2a).
impl SecondScreenDeviceSettings {
    /// A versioned JSON file with just these options.
    pub fn to_backup_json(&self) -> String {
        let backup = SecondScreenBackup {
            format: SECOND_SCREEN_BACKUP_FORMAT.to_owned(),
            schema: SECOND_SCREEN_SCHEMA,
            options: self.clone().sanitized(),
        };
        serde_json::to_string_pretty(&backup).unwrap_or_default()
    }

    /// Reads a backup made by [`Self::to_backup_json`]. Anything unknown in
    /// the file is ignored, so a newer file still loads what it understands.
    pub fn from_backup_json(text: &str) -> Result<SecondScreenDeviceSettings, String> {
        if text.len() > SECOND_SCREEN_BACKUP_MAX_BYTES {
            return Err("this file is too big to be a Second screen backup".to_owned());
        }
        let backup: SecondScreenBackup =
            serde_json::from_str(text).map_err(|e| format!("invalid Second screen backup: {e}"))?;
        if backup.format != SECOND_SCREEN_BACKUP_FORMAT {
            return Err("this isn't a Second screen backup".to_owned());
        }
        if backup.schema > SECOND_SCREEN_SCHEMA {
            return Err(format!(
                "this backup was made by a newer version of NectarLink (schema {}; this build reads {}); update the app to import it",
                backup.schema, SECOND_SCREEN_SCHEMA
            ));
        }
        if backup.schema == 0 {
            return Err("this Second screen backup has an invalid schema".to_owned());
        }
        Ok(backup.options.sanitized())
    }
}

/// All Second screen options, by device ID (E3). A phone not in the map gets
/// the defaults, so a newly paired phone starts from a safe state. A
/// `BTreeMap` keeps the saved file stable from one run to the next.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SecondScreenSettings {
    pub schema: u32,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub per_device: std::collections::BTreeMap<String, SecondScreenDeviceSettings>,
}

impl Default for SecondScreenSettings {
    fn default() -> Self {
        SecondScreenSettings { schema: SECOND_SCREEN_SCHEMA, per_device: std::collections::BTreeMap::new() }
    }
}

#[allow(dead_code)] // The Second screen page reads and writes these (D2a).
impl SecondScreenSettings {
    pub fn for_device(&self, device: &str) -> SecondScreenDeviceSettings {
        self.per_device.get(device).cloned().unwrap_or_default()
    }

    pub fn set_device(&mut self, device: impl Into<String>, options: SecondScreenDeviceSettings) {
        let device = device.into();
        let device = device.trim();
        if !device.is_empty() {
            self.per_device.insert(device.to_owned(), options.sanitized());
        }
    }

    /// Changes one phone's options in place, creating them from the defaults
    /// the first time.
    pub fn update_device(&mut self, device: &str, change: impl FnOnce(&mut SecondScreenDeviceSettings)) {
        let mut options = self.for_device(device);
        change(&mut options);
        self.set_device(device, options);
    }

    /// Forgets a phone that was unpaired: its options don't come back if a
    /// different phone later gets the same ID.
    pub fn remove_device(&mut self, device: &str) {
        self.per_device.remove(device.trim());
    }

    pub fn sanitized(mut self) -> Self {
        self.schema = SECOND_SCREEN_SCHEMA;
        self.per_device = std::mem::take(&mut self.per_device)
            .into_iter()
            .filter_map(|(device, options)| {
                let device = device.trim();
                (!device.is_empty()).then(|| (device.to_owned(), options.sanitized()))
            })
            .collect();
        self
    }
}

static SECOND_SCREEN: std::sync::OnceLock<std::sync::Mutex<SecondScreenSettings>> =
    std::sync::OnceLock::new();

fn second_screen_lock() -> &'static std::sync::Mutex<SecondScreenSettings> {
    SECOND_SCREEN.get_or_init(|| std::sync::Mutex::new(SecondScreenSettings::default()))
}

/// The live Second screen options. The QML singleton reads this; the settings
/// file is written from it.
pub fn second_screen_settings() -> SecondScreenSettings {
    second_screen_lock().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn set_second_screen_settings(settings: SecondScreenSettings) {
    *second_screen_lock().lock().unwrap_or_else(|e| e.into_inner()) = settings.sanitized();
}

/// Removes a phone's Second screen options when it's unpaired, from memory and
/// from the settings file.
pub fn forget_second_screen_device(device: &str) {
    let device = device.trim().to_owned();
    if device.is_empty() {
        return;
    }
    second_screen_lock().lock().unwrap_or_else(|e| e.into_inner()).remove_device(&device);
    let dir = crate::core_host::host().data_dir.clone();
    let _ = std::thread::Builder::new().name("forget-second-screen".into()).spawn(move || {
        // Read and written under one lock, so a save can't put it back.
        if let Err(e) = Settings::update(&dir, |settings| settings.second_screen.remove_device(&device)) {
            tracing::warn!(error = %e, "can't forget a phone's Second screen settings");
        }
    });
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
    /// Hive's comb breathes and pulses (it holds still when off, and with
    /// reduced motion or battery saver whatever this says).
    #[serde(default = "default_true", alias = "comb_motion")]
    pub comb_motion: bool,
    /// Closing the window keeps NectarLink running in the tray.
    #[serde(default = "default_close_to_tray", alias = "close_to_tray")]
    pub close_to_tray: bool,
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
    /// Send what's copied on this PC to connected phones.
    #[serde(alias = "auto_clipboard", alias = "clipboard_sync")]
    pub auto_clipboard: bool,
    /// Keep the last 50 synced clips in encrypted local clipboard history.
    #[serde(alias = "clipboard_history")]
    pub clipboard_history: bool,
    /// Suggest context chips (Open, Open in Maps, Call, Track, Email) for copied text.
    #[serde(alias = "suggest_clipboard_actions")]
    pub suggest_clipboard_actions: bool,
    /// Copy one-time codes from phone notifications and SMS automatically.
    #[serde(alias = "auto_copy_otp", alias = "smart_otp_auto_copy")]
    pub auto_copy_otp: bool,
    /// Mark a text conversation read on the phone too when it's read here
    /// (needs Elevated on the phone).
    #[serde(alias = "mark_read_on_phone")]
    pub mark_read_on_phone: bool,
    /// Pause PC media playback while a phone call is ringing or active.
    #[serde(alias = "pause_media_on_call", alias = "auto_pause_media")]
    pub pause_media_on_call: bool,
    /// The app's language: a locale name from `i18n::LANGUAGES`, or "" for
    /// the system's.
    pub language: String,
    /// What the right-hand time on Home's Now playing card shows (#658):
    /// "remaining", "total" or "both".
    pub media_time: String,
    /// Play on phone: mute this PC's speakers while a phone watches its
    /// playback (the phone still gets the sound).
    pub mute_while_watched: bool,
    /// This PC's name on other devices, or "" for its hostname (#648).
    pub own_name: String,
    /// Quiet phone notification pop-ups on the PC while the phone is in Do Not Disturb.
    #[serde(alias = "sync_dnd")]
    pub sync_dnd: bool,
    /// In mirroring and app windows, Enter sends and Ctrl+Enter makes a new line.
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
    /// No pop-ups for phone notifications while this PC is locked.
    #[serde(default, alias = "quiet_when_locked")]
    pub quiet_when_locked: bool,
    /// Phones send nothing while this PC is locked, instead of keeping quiet.
    #[serde(default, alias = "hold_when_locked")]
    pub hold_when_locked: bool,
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
    /// How big the app draws, in percent of normal ([`UI_SCALES`]). Read when
    /// the app starts.
    #[serde(default = "default_ui_scale", alias = "ui_scale")]
    pub ui_scale: u16,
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
    /// Days to keep timeline entries before auto-purging (`0` = keep up to max entries).
    #[serde(alias = "timeline_retention_days")]
    pub timeline_retention_days: u32,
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
    /// Folder sync and photo backup wait while the phone is only reachable
    /// through the relay, which may be using its mobile data.
    #[serde(default, alias = "sync_wifi_only")]
    pub sync_wifi_only: bool,
    /// What password managers mark private also goes to phones.
    #[serde(default, alias = "sync_passwords")]
    pub sync_passwords: bool,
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
    /// "sharper", "smoother" or "adaptive"; anything else is the balanced default. Text, so a
    /// value from a newer version can't stop this file from loading.
    #[serde(default, alias = "mirror_quality")]
    pub mirror_quality: String,
    /// Frames per second for mirroring and app windows: 30, 60, 90 or 120.
    #[serde(default = "default_mirror_fps", alias = "mirror_fps")]
    pub mirror_fps: u32,
    /// Second screen options, by device ID (E3). Separate from `mirror_fps`
    /// and `mirror_quality`, which are for the phone → PC direction.
    #[serde(default)]
    pub second_screen: SecondScreenSettings,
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
    /// Configured one-way / two-way folder synchronization rules.
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "folder_sync_rules")]
    pub folder_sync_rules: Vec<crate::folder_sync::FolderSyncRule>,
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
    /// Where the Island sits along the top (#472): `left`, `center` or `right`.
    #[serde(default = "default_island_position", alias = "nectar_island_position")]
    pub nectar_island_position: String,
    /// The Island always dark (`dark`), or following the app's light or dark
    /// look (`theme`, #325).
    #[serde(default = "default_island_look", alias = "nectar_island_look")]
    pub nectar_island_look: String,
    /// The Island also shows what plays on this PC (#472).
    #[serde(default, alias = "nectar_island_pc_media")]
    pub nectar_island_pc_media: bool,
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
}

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
            comb_motion: true,
            close_to_tray: default_close_to_tray(),
            tray_one_colour: default_tray_one_colour(),
            tray_icon_default_applied: true,
            auto_clipboard: true,
            clipboard_history: true,
            suggest_clipboard_actions: true,
            auto_copy_otp: false,
            mark_read_on_phone: false,
            pause_media_on_call: true,
            mute_while_watched: true,
            own_name: String::new(),
            language: String::new(),
            media_time: "remaining".into(),
            sync_dnd: false,
            enter_sends: false,
            right_click_long_press: false,
            hide_mirror_toolbar: false,
            mirror_toolbar_bottom: false,
            mirror_toolbar_left: false,
            mirror_toolbar_outside: false,
            quiet_when_locked: false,
            hold_when_locked: false,
            send_to_menu: true,
            auto_update: true,
            install_updates: true,
            daily_count: true,
            update_channel: String::new(),
            battery_alerts: true,
            battery_full_threshold: default_battery_full_threshold(),
            battery_low_threshold: default_battery_low_threshold(),
            phone_sound_buffer_ms: default_sound_buffer_ms(),
            phone_sound_volume: default_phone_sound_volume(),
            ui_scale: default_ui_scale(),
            keep_screen_off: Vec::new(),
            device_nicknames: std::collections::HashMap::new(),
            pinned_apps: std::collections::HashMap::new(),
            start_with_windows: None,
            recordings_folder: None,
            recordings_format: RecordingFormat::default(),
            webcam_phone: None,
            webcam_height: 720,
            webcam_mirror: false,
            webcam_torch: false,
            webcam_camera: default_webcam_camera(),
            phone_mic_output: None,
            phone_mic_gain: crate::phone_mic::DEFAULT_GAIN,
            call_mic: None,
            timeline_retention_days: 90,
            continuity_photo_hotkey: "Ctrl+Alt+C".into(),
            continuity_scan_hotkey: "Ctrl+Alt+D".into(),
            command_palette_hotkey: "Ctrl+Alt+Space".into(),
            shelf_hotkey: "Ctrl+Alt+S".into(),
            local_api_enabled: false,
            local_api_port: default_local_api_port(),
            local_api_private: false,
            agent_access_enabled: false,
            agent_read_only: false,
            clipboard_auto_copy_received_files: true,
            open_shared_files: false,
            sync_wifi_only: false,
            sync_passwords: false,
            keep_popups_paused: false,
            popups_paused: false,
            usb_debugging: true,
            bluetooth_link: false,
            notification_history_days: 1,
            mirror_quality: String::new(),
            mirror_fps: 60,
            second_screen: SecondScreenSettings::default(),
            flow_follow_clipboard: true,
            phone_beside: String::new(),
            phone_beside_side: String::new(),
            folder_sync_rules: Vec::new(),
            nectar_island: false,
            nectar_island_calls: true,
            nectar_island_transfers: true,
            nectar_island_media: true,
            nectar_island_notifications: false,
            nectar_island_position: default_island_position(),
            nectar_island_look: default_island_look(),
            nectar_island_pc_media: false,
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
        }
    }
}

impl Settings {
    fn path(dir: &Path) -> PathBuf {
        dir.join(FILE_NAME)
    }

    pub fn sanitized(mut self) -> Self {
        if !UI_SCALES.contains(&self.ui_scale) {
            self.ui_scale = default_ui_scale();
        }
        self.webcam_camera = normalize_webcam_camera(&self.webcam_camera);
        self.walkthrough_step = self.walkthrough_step.min(6);
        self.window_screen = self.window_screen.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        self.window_width = self.window_width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH);
        self.window_height = self.window_height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT);
        self.second_screen = std::mem::take(&mut self.second_screen).sanitized();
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
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        crate::win::tray::set_one_colour(self.tray_one_colour);
        set_clipboard_auto_copy_received_files(self.clipboard_auto_copy_received_files);
        set_open_shared_files(self.open_shared_files);
        set_sync_wifi_only(self.sync_wifi_only);
        set_sync_passwords(self.sync_passwords);
        set_keep_popups_paused(self.keep_popups_paused);
        set_usb_debugging(self.usb_debugging);
        crate::win::bluetooth_link::set_enabled(self.bluetooth_link);
        crate::state::set_history_days(self.notification_history_days);
        set_mirror_quality(&self.mirror_quality);
        set_mirror_fps(self.mirror_fps);
        set_second_screen_settings(self.second_screen.clone());
        set_flow_follow_clipboard(self.flow_follow_clipboard);
        set_phone_beside(&self.phone_beside, &self.phone_beside_side);
        set_folder_sync_rules(self.folder_sync_rules.clone());
        set_obs_settings(
            if self.obs_port == 0 { crate::obs::DEFAULT_PORT } else { self.obs_port },
            self.obs_password.clone(),
        );
        set_nectar_island(self.nectar_island);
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
        set_window_geometry(
            self.window_screen.clone(),
            self.window_x,
            self.window_y,
            self.window_width,
            self.window_height,
            self.window_maximized,
        );
    }

    /// Loads the settings, falling back to defaults if the file is missing.
    /// A corrupt file is set aside (not deleted) so it can be inspected.
    pub fn load(dir: &Path) -> Settings {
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
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Settings::default(),
            Err(e) => {
                tracing::warn!(error = %e, "can't read settings; using defaults");
                return Settings::default();
            }
        };
        match serde_json::from_str::<Settings>(&text) {
            Ok(mut settings) => {
                settings.move_tray_icon_default();
                settings.sanitized()
            }
            Err(e) => {
                tracing::warn!(error = %e, "settings file is corrupt; using defaults");
                let _ = fs::rename(&path, path.with_extension("json.corrupt"));
                Settings::default()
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

    /// Saves atomically: a crash mid-write never leaves a half-written file.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        self.save_locked(dir)
    }

    /// Changes what's saved on disk, read and written under the save lock.
    pub fn update(dir: &Path, change: impl FnOnce(&mut Settings)) -> std::io::Result<()> {
        let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut settings = Settings::load(dir);
        change(&mut settings);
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
    fn pins_keep_their_order_and_unpin_cleanly() {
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
    fn every_theme_keeps_its_name() {
        for theme in [Theme::Bloom, Theme::Hive, Theme::Glass, Theme::Graphite, Theme::Fluent] {
            assert_eq!(Theme::parse(theme.name()), theme);
        }
        assert_eq!(Theme::parse("Fluent "), Theme::Fluent);
        assert_eq!(Theme::parse("blurry"), Theme::Glass);
        assert_eq!(Theme::parse("unknown"), Theme::Bloom);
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

    #[test]
    fn second_screen_defaults_and_per_device_options() {
        let mut settings = SecondScreenSettings::default();
        let defaults = settings.for_device("phone-a");
        assert_eq!(defaults.fps, 60);
        assert_eq!(defaults.quality, "balanced");
        assert_eq!(defaults.resolution, "fit");
        assert_eq!(defaults.orientation, "auto");
        assert!(defaults.touch && defaults.pen && defaults.cursor && defaults.stay_awake);
        assert!(defaults.remove_virtual_display);
        assert_eq!(defaults.scale_pct, 100);

        settings.update_device("phone-a", |options| {
            options.fps = 120;
            options.resolution = "scaled".into();
            options.scale_pct = 75;
        });
        assert_eq!(settings.for_device("phone-a").fps, 120);
        assert_eq!(settings.for_device("phone-a").scale_pct, 75);
        // Another phone keeps its own defaults.
        assert_eq!(settings.for_device("phone-b").fps, 60);
        // Unpairing forgets the phone's options.
        settings.remove_device("phone-a");
        assert_eq!(settings.for_device("phone-a"), SecondScreenDeviceSettings::default());
        // An empty key is not a device.
        settings.set_device("  ", SecondScreenDeviceSettings::default());
        assert!(settings.per_device.keys().all(|id| !id.trim().is_empty()));
    }

    #[test]
    fn second_screen_sanitizes_values_from_a_hand_edited_file() {
        let options = SecondScreenDeviceSettings {
            fps: 144,
            quality: "ultra".into(),
            resolution: "Tiny".into(),
            scale_pct: 900,
            orientation: "sideways".into(),
            ..SecondScreenDeviceSettings::default()
        }
        .sanitized();
        assert_eq!(options.fps, 60);
        assert_eq!(options.quality, "balanced");
        assert_eq!(options.resolution, "fit");
        assert_eq!(options.orientation, "auto");
        assert_eq!(options.scale_pct, SECOND_SCREEN_SCALE_MAX);

        let too_small =
            SecondScreenDeviceSettings { scale_pct: 10, ..SecondScreenDeviceSettings::default() }.sanitized();
        assert_eq!(too_small.scale_pct, SECOND_SCREEN_SCALE_MIN);
    }

    #[test]
    fn second_screen_backup_has_options_but_no_device_id() {
        let mut settings = SecondScreenSettings::default();
        settings.update_device("0123abcd", |options| {
            options.fps = 120;
            options.pen = false;
            options.resolution = "scaled".into();
            options.scale_pct = 90;
        });
        let options = settings.for_device("0123abcd");
        let json = options.to_backup_json();
        assert!(json.contains("\"format\": \"nectarlink.second-screen\""));
        assert!(json.contains("\"schema\": 1"));
        assert!(json.contains("\"fps\": 120"));
        assert!(!json.contains("0123abcd"));
        assert!(!json.contains("perDevice"));
        assert!(!json.contains("device"));

        let imported = SecondScreenDeviceSettings::from_backup_json(&json).unwrap();
        assert_eq!(imported, options.sanitized());
        assert_eq!(imported.scale_pct, 90);

        assert!(SecondScreenDeviceSettings::from_backup_json("not json").is_err());
        assert!(
            SecondScreenDeviceSettings::from_backup_json(
                r#"{"format":"nectarlink.second-screen","schema":99,"options":{}}"#
            )
            .unwrap_err()
            .contains("newer version")
        );
        assert!(
            SecondScreenDeviceSettings::from_backup_json(
                r#"{"format":"something-else","schema":1,"options":{}}"#
            )
            .is_err()
        );
        // Values are sanitized after import too.
        let imported = SecondScreenDeviceSettings::from_backup_json(
            r#"{"format":"nectarlink.second-screen","schema":1,"options":{"fps":999}}"#,
        )
        .unwrap();
        assert_eq!(imported.fps, 60);
        // A file too big to be a backup is refused before parsing.
        let huge = " ".repeat(SECOND_SCREEN_BACKUP_MAX_BYTES + 1);
        assert!(SecondScreenDeviceSettings::from_backup_json(&huge).is_err());
    }

    #[test]
    fn an_older_settings_file_still_loads() {
        let settings: Settings = serde_json::from_str(r#"{"theme":"bloom","mirrorFps":120}"#).unwrap();
        assert_eq!(settings.second_screen.schema, SECOND_SCREEN_SCHEMA);
        assert!(settings.second_screen.per_device.is_empty());
        assert_eq!(settings.mirror_fps, 120);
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
        assert!(!def.local_api_enabled);
        assert!(!def.local_api_private);
        assert_eq!(def.local_api_port, 53320);
        def.apply_runtime();
        assert!(flow_follow_clipboard());
        assert!(!nectar_island());
        assert!(!stream_pc_audio_to_phone());

        let settings = Settings {
            theme: Theme::Graphite,
            seed: "ocean".into(),
            color_mode: ColorMode::Dark,
            amoled: false,
            backdrop: false,
            comb_motion: false,
            close_to_tray: false,
            tray_one_colour: true,
            tray_icon_default_applied: true,
            auto_clipboard: false,
            clipboard_history: false,
            suggest_clipboard_actions: false,
            auto_copy_otp: true,
            mark_read_on_phone: true,
            pause_media_on_call: false,
            mute_while_watched: false,
            own_name: "Study PC".into(),
            language: "zh_CN".into(),
            media_time: "both".into(),
            sync_dnd: true,
            enter_sends: true,
            right_click_long_press: true,
            hide_mirror_toolbar: true,
            mirror_toolbar_bottom: true,
            mirror_toolbar_left: true,
            mirror_toolbar_outside: true,
            quiet_when_locked: true,
            hold_when_locked: true,
            send_to_menu: false,
            auto_update: false,
            install_updates: false,
            daily_count: false,
            update_channel: "nightly".into(),
            battery_alerts: false,
            battery_full_threshold: 80,
            battery_low_threshold: 10,
            phone_sound_buffer_ms: 200,
            phone_sound_volume: 60,
            ui_scale: 125,
            keep_screen_off: vec!["abc".to_owned()],
            device_nicknames: std::collections::HashMap::from([("abc".to_owned(), "Work phone".to_owned())]),
            pinned_apps: std::collections::HashMap::from([(
                "abc".to_owned(),
                vec!["com.example.notes".to_owned()],
            )]),
            start_with_windows: Some(true),
            recordings_folder: Some(PathBuf::from(r"C:\Recordings")),
            recordings_format: RecordingFormat::Flac,
            webcam_phone: Some("0101".repeat(16)),
            webcam_height: 2160,
            webcam_mirror: true,
            webcam_torch: true,
            webcam_camera: "front".into(),
            phone_mic_output: Some("{0.0.0.00000000}.{cable}".into()),
            phone_mic_gain: 250,
            call_mic: Some("{0.0.1.00000000}.{headset}".into()),
            timeline_retention_days: 30,
            continuity_photo_hotkey: "Ctrl+Alt+P".into(),
            continuity_scan_hotkey: "Ctrl+Alt+S".into(),
            command_palette_hotkey: "Ctrl+Shift+Space".into(),
            shelf_hotkey: "Ctrl+Alt+E".into(),
            local_api_enabled: true,
            local_api_port: 54321,
            local_api_private: true,
            agent_access_enabled: true,
            agent_read_only: true,
            clipboard_auto_copy_received_files: false,
            open_shared_files: true,
            sync_wifi_only: true,
            sync_passwords: true,
            keep_popups_paused: true,
            popups_paused: true,
            usb_debugging: false,
            bluetooth_link: true,
            notification_history_days: 7,
            mirror_quality: "sharper".into(),
            mirror_fps: 120,
            second_screen: SecondScreenSettings::default(),
            flow_follow_clipboard: false,
            phone_beside: String::new(),
            phone_beside_side: String::new(),
            folder_sync_rules: Vec::new(),
            nectar_island: true,
            nectar_island_calls: true,
            nectar_island_transfers: true,
            nectar_island_media: true,
            nectar_island_notifications: false,
            nectar_island_position: "right".into(),
            nectar_island_look: "theme".into(),
            nectar_island_pc_media: true,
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
        };
        settings.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()), settings);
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
        assert!(!s.pause_media_on_call);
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

        // 8. Empty `{}` object and unknown legacy enum values (`"theme": "sepia"`, `"accent": "ultraviolet"`)
        fs::write(dir.path().join(FILE_NAME), "{}").unwrap();
        assert_eq!(Settings::load(dir.path()), Settings::default());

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
}
