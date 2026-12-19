// SPDX-License-Identifier: GPL-3.0-or-later
//! NectarLink for Windows.
//!
//! One process: Rust runs the core (`nectarlink-core`) and OS integration,
//! Qt Quick draws the UI. Windows are created when opened and destroyed when
//! closed; the app keeps running in the tray (docs/PLAN.md §5).

// A GUI app: no console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
#[cfg(test)]
mod app_links;
mod app_shortcuts;
mod automations;
mod badges;
mod battery;
// The Mac carries no Bluetooth link yet: only Settings' buttons use it there.
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod bluetooth_link;
mod bridge;
mod call_audio;
mod call_audio_test;
mod call_volume;
mod calls;
mod camera_window;
mod chat;
mod clipboard;
mod command_palette;
mod continuity_camera;
mod core_host;
mod crash_events;
mod deck;
mod deck_images;
mod disconnect_alerts;
mod discord_presence;
mod doctor;
mod feed;
mod folder_sync;
mod fonts;
mod gamepad;
mod hdc;
mod home_layout;
// Shared by the Windows and Linux shortcut parsers; the Mac has no global shortcuts yet.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod hotkey_keys;
mod hotspot;
mod i18n;
mod icons;
mod input_share;
mod keymap;
mod launch;
mod link_change;
mod links;
mod local_api;
mod local_contacts;
mod logging;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod mac_input;
mod magnifier;
mod mark;
mod media;
mod media_file;
mod media_interruptions;
// The media icon's logic. macOS has no media icon, but its tray clicks
// (#1100) use the click and player-app choices.
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod media_tray;
#[cfg(any(target_os = "macos", test))]
mod menu_bar_island;
mod messages;
mod messages_local;
mod mirror;
mod mirror_drag;
mod new_settings;
mod notification_store;
mod notifications;
mod obs;
mod otp;
mod palette;
mod paste;
mod pc_audio_stream;
mod pc_battery;
mod pc_mirror;
mod pc_mute;
mod pc_notifications;
mod pc_storage;
#[cfg(any(windows, target_os = "linux"))]
mod pen_player;
mod phone_files;
mod phone_install;
mod phone_mic;
mod phone_picker;
mod phone_picture;
mod phone_sound;
mod photo_backup;
mod photo_exif;
mod photos;
mod play_on_phone;
mod pointer_in;
// The arithmetic builds and is tested everywhere; only Windows takes the mouse so far.
#[cfg_attr(not(windows), allow(dead_code))]
mod pointer_flow;
#[cfg(test)]
mod qml_hints;
mod qr;
mod quit;
mod quit_watchdog;
mod recordings;
mod remote;
mod report_requests;
mod ring_sound;
mod search;
mod section_status;
mod send_to;
mod settings;
mod setup;
mod startup;
mod state;
mod storage;
mod storage_thumbs;
mod switch_worker;
mod texts_backup;
mod transfers;
// The macOS menu bar item doesn't use it (yet).
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod tray_clicks;
mod update_relay;
mod updater;
mod version;
#[cfg(any(windows, test))]
mod volume_keys;
mod web_share;
mod webcam;
mod webcam_sources;
// The platform layer: one module per OS with the same API, so the rest of
// the app names it once (`platform::shell::lock()`, ...).
#[cfg(windows)]
#[path = "win/mod.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "mac/mod.rs"]
mod platform;

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
use cxx_qt_lib::QGuiApplication;
use cxx_qt_lib::{QQmlApplicationEngine, QString, QUrl};
use nectarlink_core::{
    MediaAction, MediaError, MirrorInput, MirrorStart, Platform, PowerAction, StorageEntry, StorageError,
    StorageReadFile, StorageWriteDone,
};

use crate::{
    launch::Request,
    platform::single_instance::{self, Instance},
};

/// How many fonts `build.rs` compiles in: four text faces and the icon font.
const BUNDLED_FONTS: i32 = 5;
/// The window icon's sizes, in pixels: the same as the .exe icon's
/// (`build.rs`), so title bars and Alt+Tab get an exact size at any scale.
const APP_ICON_SIZES: [i32; 15] = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 128, 256];

/// The mark at every window icon size, as straight-alpha RGBA.
fn app_icons() -> Vec<(i32, Vec<u8>)> {
    APP_ICON_SIZES.iter().map(|&size| (size, mark::render(size as usize))).collect()
}

/// Rings the PC when a phone asks ("find my PC").
#[derive(Debug)]
struct DesktopPlatform;

impl Platform for DesktopPlatform {
    /// A phone cleared one of this PC's forwarded notifications (#705).
    fn dismiss_notification(&self, key: &str) -> Result<(), nectarlink_core::NotificationError> {
        if pc_notifications::dismiss(key) {
            Ok(())
        } else {
            Err(nectarlink_core::NotificationError::NotFound)
        }
    }

    fn diag_facts(&self) -> Option<(nectarlink_core::diag::report::DeviceFacts, Vec<(String, String)>)> {
        Some(bridge::report::own_facts())
    }
    fn start_ringing(&self) {
        platform::sound::start_ringing();
    }
    fn stop_ringing(&self) {
        platform::sound::stop_ringing();
    }
    fn set_clipboard(&self, text: &str) -> Result<(), String> {
        platform::clipboard::write(text)?;
        #[cfg(target_os = "macos")]
        mirror::note_remote_clipboard(text);
        Ok(())
    }
    fn set_clipboard_rich(&self, text: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
        platform::clipboard::write_rich(text, html, rtf)?;
        #[cfg(target_os = "macos")]
        mirror::note_remote_clipboard(text);
        Ok(())
    }
    fn set_clipboard_private(&self, text: &str) -> Result<(), String> {
        platform::clipboard::write_private(text)
    }
    fn clear_clipboard_private(&self, text: &str) {
        platform::clipboard::clear_private(text);
    }
    fn set_clipboard_image(&self, mime: &str, bytes: &[u8]) -> Result<(), String> {
        #[cfg(windows)]
        return platform::clipboard::write_received_image(mime, bytes, false);
        #[cfg(not(windows))]
        platform::clipboard::write_image(mime, bytes)
    }
    #[cfg(windows)]
    fn set_clipboard_image_no_history(&self, mime: &str, bytes: &[u8]) -> Result<(), String> {
        platform::clipboard::write_received_image(mime, bytes, true)
    }
    #[cfg(windows)]
    fn set_clipboard_no_history(
        &self,
        text: &str,
        html: Option<&str>,
        rtf: Option<&str>,
    ) -> Result<(), String> {
        platform::clipboard::write_without_history(text, html, rtf)
    }
    #[cfg(windows)]
    fn unlock_from_phone(
        &self,
        phone: nectarlink_core::DeviceId,
    ) -> Result<(), nectarlink_core::unlock::FromPhoneRefusal> {
        platform::unlock::request_from_phone(phone)
    }

    fn power(&self, action: PowerAction) -> Result<(), String> {
        links::power(action)
    }
    fn open_link(&self, _from: &nectarlink_core::DeviceId, url: &str) -> Result<(), String> {
        links::open_here(url)
    }
    fn media_command(
        &self,
        player: &str,
        action: MediaAction,
        position: Option<u64>,
    ) -> Result<(), MediaError> {
        platform::media_sessions::command(player, action, position)
    }
    #[cfg(target_os = "linux")]
    fn ordered_pc_mirror_control(&self) -> bool {
        // Screen sharing from PipeWire keeps one session open across switches.
        pc_mirror::wayland_session() || platform::gamescope::session()
    }
    fn mirror_requested(
        &self,
        peer: &nectarlink_core::DeviceId,
        options: &MirrorStart,
    ) -> Result<(), String> {
        if options.session != nectarlink_core::MIRROR_SCREEN {
            return Err("unsupported mirror session on PC".into());
        }
        pc_mirror::start(*peer, options.clone())
    }
    #[cfg(windows)]
    fn mirror_windows(&self, previews: bool) -> Vec<nectarlink_core::MirrorWindow> {
        platform::browser::shareable_windows(previews)
    }

    #[cfg(windows)]
    fn mirror_displays(
        &self,
        _peer: &nectarlink_core::DeviceId,
        want_previews: bool,
    ) -> Vec<nectarlink_core::MirrorDisplay> {
        static SNAPSHOTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let capture = want_previews.then(|| SNAPSHOTS.try_lock().ok()).flatten();
        platform::browser::use_physical_pixels();
        platform::displays::list()
            .into_iter()
            .take(nectarlink_protocol::messages::mirror::MAX_DISPLAYS)
            .map(|d| nectarlink_core::MirrorDisplay {
                id: d.id(),
                width: d.width(),
                height: d.height(),
                primary: d.primary,
                preview: if capture.is_some() { pc_mirror::display_thumbnail(d) } else { Vec::new() },
            })
            .collect()
    }
    /// Only the monitors this phone's Wayland portal session was granted, and
    /// without previews: the portal offers no way to look at them first.
    #[cfg(target_os = "linux")]
    fn mirror_displays(
        &self,
        peer: &nectarlink_core::DeviceId,
        _want_previews: bool,
    ) -> Vec<nectarlink_core::MirrorDisplay> {
        pc_mirror::displays(peer)
    }
    fn mirror_stop_requested(&self, peer: &nectarlink_core::DeviceId, session: u32) {
        if session == nectarlink_core::MIRROR_SCREEN {
            pc_mirror::stop_for(peer);
        }
    }
    fn mirror_keyframe_requested(&self, peer: &nectarlink_core::DeviceId, session: u32) {
        if session == nectarlink_core::MIRROR_SCREEN {
            pc_mirror::request_keyframe(peer);
        }
    }
    fn mirror_input(&self, peer: &nectarlink_core::DeviceId, session: u32, input: MirrorInput) {
        pc_mirror::handle_input(peer, session, input);
    }
    #[cfg(any(windows, target_os = "linux"))]
    fn mirror_pen(&self, peer: &nectarlink_core::DeviceId, samples: &[nectarlink_core::PenSample]) {
        pc_mirror::handle_pen(peer, samples);
    }
    fn mirror_sink(
        &self,
        peer: &nectarlink_core::DeviceId,
        session: u32,
    ) -> Option<std::sync::Arc<dyn nectarlink_core::MirrorSink>> {
        mirror::sink(peer, session)
    }
    fn mic_sink(
        &self,
        peer: &nectarlink_core::DeviceId,
    ) -> Option<std::sync::Arc<dyn nectarlink_core::MicSink>> {
        phone_mic::sink(peer)
    }
    fn call_audio_sink(
        &self,
        peer: &nectarlink_core::DeviceId,
    ) -> Option<std::sync::Arc<dyn nectarlink_core::MicSink>> {
        call_audio::sink(peer)
    }
    fn call_audio_test_sink(
        &self,
        peer: &nectarlink_core::DeviceId,
    ) -> Option<std::sync::Arc<dyn nectarlink_core::MicSink>> {
        call_audio_test::sink(peer)
    }
    fn call_audio_stop_requested(&self, peer: &nectarlink_core::DeviceId) {
        call_audio::end(*peer);
    }
    fn call_audio_lost(&self, peer: &nectarlink_core::DeviceId) {
        call_audio::lost(*peer);
    }
    fn mirror_volume_changed(&self, peer: &nectarlink_core::DeviceId, level: u8) {
        phone_sound::volume_from_phone(*peer, level);
    }
    fn phone_sound_asked(&self, peer: &nectarlink_core::DeviceId) {
        tracing::info!(peer = %peer.short(), "the phone asked to play its sound here");
        phone_sound::set_on(*peer, true);
    }
    fn webcam_sink(
        &self,
        peer: &nectarlink_core::DeviceId,
    ) -> Option<std::sync::Arc<dyn nectarlink_core::WebcamSink>> {
        webcam::sink(peer)
    }
    fn remote_input(
        &self,
        peer: &nectarlink_core::DeviceId,
        input: nectarlink_core::RemoteInput,
    ) -> Result<(), String> {
        // The magnifier answers whether it could: the phone shows "not available" otherwise.
        if let nectarlink_core::RemoteInput::Magnify { action } = input {
            return remote::magnify(peer, action);
        }
        remote::handle_input(peer, input)
    }
    fn remote_pad(
        &self,
        peer: &nectarlink_core::DeviceId,
        pad: Option<nectarlink_core::PadState>,
        wait: bool,
    ) -> Result<(), String> {
        match pad {
            Some(pad) => gamepad::set(*peer, pad, wait),
            None => {
                gamepad::off(*peer);
                Ok(())
            }
        }
    }
    fn deck_press(&self, peer: &nectarlink_core::DeviceId, tile: &str) -> Result<(), String> {
        deck::handle_press(peer, tile)
    }
    fn set_pc_audio(
        &self,
        peer: &nectarlink_core::DeviceId,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<(), String> {
        deck::handle_set_audio(peer, volume, muted)
    }
    fn set_pc_audio_by_keys(
        &self,
        peer: &nectarlink_core::DeviceId,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<(), String> {
        deck::handle_set_audio_by_keys(peer, volume, muted)
    }
    fn set_pc_audio_output(&self, _peer: &nectarlink_core::DeviceId, id: &str) -> Result<(), String> {
        deck::handle_set_output(id)
    }
    fn set_pc_radio(
        &self,
        _peer: &nectarlink_core::DeviceId,
        wifi: Option<bool>,
        bluetooth: Option<bool>,
    ) -> Result<(), String> {
        deck::handle_set_radio(wifi, bluetooth)
    }
    // Another PC's mouse on this one (D432).
    fn pointer_enter(
        &self,
        peer: &nectarlink_core::DeviceId,
        edge: nectarlink_core::PointerEdge,
        y: f32,
    ) -> Result<nectarlink_core::PointerScreen, String> {
        pointer_in::enter(peer, edge, y)
    }
    fn pointer_move(&self, peer: &nectarlink_core::DeviceId, moved: nectarlink_core::PointerMove) {
        pointer_in::moved(peer, moved);
    }
    fn pointer_where(&self, peer: &nectarlink_core::DeviceId) -> Option<nectarlink_core::PointerAt> {
        pointer_in::at(peer)
    }
    fn pointer_leave(&self, peer: &nectarlink_core::DeviceId) {
        pointer_in::leave(peer);
    }
    fn storage_list(&self, path: &str) -> Result<Vec<StorageEntry>, StorageError> {
        pc_storage::storage_list(path)
    }
    fn storage_open_read(&self, path: &str) -> Result<StorageReadFile, StorageError> {
        pc_storage::storage_open_read(path)
    }
    fn storage_write(
        &self,
        path: &str,
        staged: &std::path::Path,
        modified: Option<i64>,
    ) -> Result<StorageWriteDone, StorageError> {
        pc_storage::storage_write(path, staged, modified)
    }
    fn storage_mkdir(&self, path: &str) -> Result<(), StorageError> {
        pc_storage::storage_mkdir(path)
    }
    fn storage_rename(&self, from: &str, to: &str, replace: bool) -> Result<(), StorageError> {
        pc_storage::storage_rename(from, to, replace)
    }
    fn storage_delete(&self, path: &str, confirmed: bool) -> Result<(), StorageError> {
        pc_storage::storage_delete(path, confirmed)
    }
}

/// Command-line options (also used by shortcuts and autostart).
#[derive(Debug, Default)]
struct Options {
    /// Where to keep data (default: %LOCALAPPDATA%\Nectarlink).
    data_dir: Option<PathBuf>,
    /// Start in the tray without opening the window (autostart).
    minimized: bool,
    /// Started by the updater's relauncher, as the new version.
    updated: bool,
    /// `--send-to <device> <files…>`: Explorer's "Send to" menu.
    send_to: Option<(String, Vec<PathBuf>)>,
    /// `--share <targets…>`: Windows Share sheet or CLI share invocation.
    share: Option<platform::share_target::SharedPayload>,
    /// `--task <action>`: Windows taskbar Jump List task.
    task: Option<String>,
    /// Windows call picker invocation: --tel <uri>.
    tel: Option<Result<String, ()>>,
    /// A text link (`sms:`, `smsto:`) clicked in another app (Linux, #1057).
    sms: Option<Result<launch::TextLink, ()>>,
    /// Ask the running app to quit (the installer, before an update).
    quit: bool,
    /// Quit the running app and undo what it set up in Windows (the
    /// uninstaller). Data is kept.
    uninstall: bool,
    /// Elevated helper: register `nectarlink_vcam.dll` in `HKLM` and exit.
    register_vcam: bool,
    /// Elevated helper: unregister `nectarlink_vcam.dll` from `HKLM` and exit.
    unregister_vcam: bool,
    /// Unlock with phone: register or remove the credential provider (elevated).
    #[cfg(windows)]
    register_unlock: bool,
    #[cfg(windows)]
    unregister_unlock: bool,
    /// Start the optional Linux phone unlock relay in a disposable test profile.
    #[cfg(target_os = "linux")]
    linux_phone_unlock: bool,
    #[cfg(target_os = "linux")]
    linux_unlock_request: Option<Result<platform::phone_unlock::Request, &'static str>>,
    /// Elevated helper (Windows): register the sparse package and exit (#84).
    register_package: bool,
    /// Out-of-process Windows 11 Widget Board COM server (`--widget-provider`).
    widget_provider: bool,
    /// The update task's job, as SYSTEM (`--update-service`, see `updater`).
    update_service: bool,
    /// The same after the administrator prompt, with no task: the channel
    /// to follow (`--update-elevated <channel>`, see `updater`).
    update_elevated: Option<String>,
    /// The installer's step (Windows, elevated): set up where each account
    /// keeps its "off" for updates that install by themselves
    /// (`--set-up-update-choices`, see `win::update_off`).
    #[cfg(windows)]
    set_up_update_choices: bool,
    /// The installer's window (`--setup --installer <setup.exe>`, see `setup`).
    setup: Option<PathBuf>,
    /// The uninstaller's window (`--remove [--installed <folder>]`).
    remove: bool,
    installed: Option<PathBuf>,
    /// `--ui-check` (needs `--data-dir`): open the main window, quit after
    /// [`UI_CHECK_SECONDS`], and fail if QML reported a warning or an error.
    /// Qt's messages go to stderr. For CI (`scripts/ui-check.ps1`).
    ui_check: bool,
    /// `--version` / `-V`: print the version and exit.
    version: bool,
}

/// How long `--ui-check` keeps the window open: long enough for the window
/// to load, be restored and settle.
const UI_CHECK_SECONDS: u64 = 8;

/// [`UI_CHECK_SECONDS`], or longer with `NECTARLINK_UI_CHECK_SECONDS` (up to
/// 10 minutes): time for a paired phone to connect and fill a page before a
/// screenshot.
fn ui_check_seconds() -> u64 {
    std::env::var("NECTARLINK_UI_CHECK_SECONDS")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map_or(UI_CHECK_SECONDS, |s| s.clamp(1, 600))
}

#[cfg(windows)]
fn explorer_paths(mut input: impl std::io::BufRead) -> std::io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let mut bytes = Vec::new();
    while input.read_until(0, &mut bytes)? != 0 {
        if bytes.pop() != Some(0) || bytes.is_empty() {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let path = PathBuf::from(std::str::from_utf8(&bytes).map_err(std::io::Error::other)?);
        if !path.is_absolute() {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        paths.push(path);
        bytes.clear();
    }
    Ok(paths)
}

fn parse_options() -> Options {
    parse_options_from(std::env::args_os().skip(1))
}

fn parse_options_from<I: IntoIterator<Item = std::ffi::OsString>>(iter: I) -> Options {
    let mut options = Options::default();
    let mut paths = Vec::new();
    let mut share_targets = Vec::new();
    let mut in_share = false;
    let mut args = iter.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            #[cfg(target_os = "linux")]
            Some("--linux-phone-unlock") => {
                in_share = false;
                options.linux_phone_unlock = true;
            }
            #[cfg(target_os = "linux")]
            Some("--linux-unlock-devices") => {
                in_share = false;
                options.linux_unlock_request = Some(Ok(platform::phone_unlock::Request::Devices {}));
            }
            #[cfg(target_os = "linux")]
            Some("--linux-unlock-enroll") => {
                in_share = false;
                let phone = args.next().and_then(|arg| arg.to_str()?.parse().ok());
                options.linux_unlock_request = Some(
                    phone
                        .map(|phone| platform::phone_unlock::Request::Enroll { phone })
                        .ok_or("usage: nectarlink-desktop --linux-unlock-enroll <device-id>"),
                );
            }
            Some("--data-dir") => {
                in_share = false;
                options.data_dir = args.next().map(PathBuf::from);
            }
            Some("--tel") => {
                let number = args.next().and_then(|uri| launch::telephone_number(uri.to_str()?));
                // The URI is terminal: never interpret pieces of it as app flags.
                let tel = number.filter(|_| args.next().is_none()).ok_or(());
                return Options { tel: Some(tel), data_dir: options.data_dir, ..Options::default() };
            }
            Some("--minimized") => {
                in_share = false;
                options.minimized = true;
            }
            Some("--quit") => {
                in_share = false;
                options.quit = true;
            }
            Some("--uninstall") => {
                in_share = false;
                options.uninstall = true;
            }
            Some("--ui-check") => {
                in_share = false;
                options.ui_check = true;
            }
            Some("--version" | "-V") => {
                in_share = false;
                options.version = true;
            }
            Some(setup::SETUP_ARG) => {
                in_share = false;
                options.setup = Some(PathBuf::new());
            }
            Some(setup::INSTALLER_ARG) => {
                in_share = false;
                options.setup = args.next().map(PathBuf::from);
            }
            Some(setup::REMOVE_ARG) => {
                in_share = false;
                options.remove = true;
            }
            Some(setup::INSTALLED_ARG) => {
                in_share = false;
                options.installed = args.next().map(PathBuf::from);
            }
            Some(updater::SERVICE_ARG) => {
                in_share = false;
                options.update_service = true;
            }
            Some(updater::ELEVATED_ARG) => {
                in_share = false;
                options.update_elevated =
                    Some(args.next().and_then(|a| a.into_string().ok()).unwrap_or_default());
            }
            #[cfg(windows)]
            Some(platform::update_off::SET_UP_ARG) => {
                in_share = false;
                options.set_up_update_choices = true;
            }
            Some(updater::UPDATED_ARG) => {
                in_share = false;
                options.updated = true;
            }
            Some(platform::vcam::REGISTER_ARG) => {
                in_share = false;
                options.register_vcam = true;
            }
            Some(platform::vcam::UNREGISTER_ARG) => {
                in_share = false;
                options.unregister_vcam = true;
            }
            #[cfg(windows)]
            Some(platform::unlock::REGISTER_ARG) => {
                in_share = false;
                options.register_unlock = true;
            }
            #[cfg(windows)]
            Some(platform::unlock::UNREGISTER_ARG) => {
                in_share = false;
                options.unregister_unlock = true;
            }
            Some("--register-package") => {
                in_share = false;
                options.register_package = true;
            }
            Some(platform::widget::ARG) => {
                in_share = false;
                options.widget_provider = true;
            }
            #[cfg(windows)]
            Some("--send-list") => {
                if let Some(device) = args.next()
                    && let Ok(list) = explorer_paths(std::io::stdin().lock())
                    && !list.is_empty()
                {
                    options.send_to = Some((device.to_string_lossy().into_owned(), Vec::new()));
                    paths = list;
                }
                break;
            }
            Some(send_to::ARG) => {
                in_share = false;
                let device = args.next().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
                options.send_to = Some((device, Vec::new()));
            }
            Some(platform::jumplist::ARG) => {
                in_share = false;
                options.task =
                    args.next().map(|a| a.to_string_lossy().into_owned()).filter(|s| !s.is_empty());
            }
            Some(platform::share_target::ARG) => {
                in_share = true;
            }
            _ if in_share && !arg.to_string_lossy().starts_with('-') => {
                share_targets.push(arg.to_string_lossy().into_owned());
            }
            // Explorer adds the chosen files after the shortcut's arguments.
            _ if !arg.to_string_lossy().starts_with('-') => paths.push(PathBuf::from(arg)),
            // Qt reads its own options; ignore everything else.
            _ => {
                in_share = false;
            }
        }
    }
    // A phone number clicked in another app opens the dialer, as `--tel` does
    // on Windows, instead of going to the phone as a link (#611).
    #[cfg(target_os = "linux")]
    if options.send_to.is_none()
        && share_targets.is_empty()
        && let [uri] = paths.as_slice()
        && let Some(uri) = uri.to_str()
        && uri.get(..4).is_some_and(|scheme| scheme.eq_ignore_ascii_case("tel:"))
    {
        let tel = launch::telephone_number(uri).ok_or(());
        return Options { tel: Some(tel), data_dir: options.data_dir, ..Options::default() };
    }
    // A text link clicked in another app starts a text in Messages (#1057),
    // instead of going to the phone as a link.
    #[cfg(target_os = "linux")]
    if options.send_to.is_none()
        && share_targets.is_empty()
        && let [uri] = paths.as_slice()
        && let Some(uri) = uri.to_str()
        && ["sms:", "smsto:"]
            .iter()
            .any(|scheme| uri.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)))
    {
        let sms = launch::text_link(uri).ok_or(());
        return Options { sms: Some(sms), data_dir: options.data_dir, ..Options::default() };
    }
    // Picture message links (mms:) from an older registration: never sent on
    // to a phone as what's copied, which a web page could pick.
    #[cfg(target_os = "linux")]
    if options.send_to.is_none()
        && share_targets.is_empty()
        && let [uri] = paths.as_slice()
        && let Some(uri) = uri.to_str()
        && ["mms:", "mmsto:"]
            .iter()
            .any(|scheme| uri.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)))
    {
        paths.clear();
    }
    if let Some((_, files)) = &mut options.send_to {
        *files = paths;
        // Sending doesn't need the window.
        options.minimized = true;
    } else if share_targets.is_empty() && !paths.is_empty() {
        // Desktop entry `Exec=nectarlink-desktop %U` passes URLs or dropped files
        // as positional arguments without `--share`.
        share_targets = paths.into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
    }
    if matches!(options.task.as_deref(), Some("send-clipboard" | "find-phone" | "take-photo")) {
        options.minimized = true;
    }
    if !share_targets.is_empty() {
        let payload = platform::share_target::parse_targets(&share_targets);
        if !payload.is_empty() {
            options.share = Some(payload);
            options.minimized = true;
        }
    }
    options
}

fn default_data_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Nectarlink")
}

/// Network changes come in bursts; tell the core once things settle.
fn watch_network() {
    static PENDING: AtomicBool = AtomicBool::new(false);
    platform::net::watch(|| {
        if PENDING.swap(true, Ordering::AcqRel) {
            return;
        }
        core_host::spawn(async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            PENDING.store(false, Ordering::Release);
            core_host::refresh_wake().await;
            if let Some(node) = core_host::node() {
                tracing::debug!("network changed");
                node.network_changed().await;
            }
        });
    });
}

/// Phone notifications as Windows toasts, sent by "NectarLink" with the
/// app's icon (written as a PNG, which Windows needs as a file).
fn start_toasts() {
    let icon = core_host::host().data_dir.join("cache").join("nectarlink.png");
    platform::toast::start(icon, notifications::on_toast);
}

/// Removes what the app set up in Windows: the "Send to" entries and the
/// notification sender registration.
fn uninstall() {
    tracing::info!("uninstalling");
    #[cfg(windows)]
    if let Err(e) = platform::unlock::unregister_hklm() {
        tracing::warn!(error = %e, "can't remove Phone unlock");
    }
    let _ = platform::vcam::unregister_hklm();
    remove_user_entries();
}

fn remove_user_entries() {
    if let Err(e) = send_to::remove_all() {
        tracing::warn!(error = %e, "can't remove the Send to entries");
    }
    storage::unregister_all();
    platform::toast::unregister();
    platform::jumplist::unregister();
    startup::remove();
}

/// Marks this run as started and logs how the last one ended. A run that
/// ended badly without a crash record of its own may have crashed outside
/// Rust: its own note of that and Windows' record are looked for in the
/// background. Then this run notes such a crash too (#1099).
fn note_previous_run(diag_dir: &Path) {
    use nectarlink_core::diag::crash;
    let version = env!("CARGO_PKG_VERSION");
    use nectarlink_core::diag::health::{self, Code, Feature};
    health::init(diag_dir);
    // Before this run can write its own; it goes even after a clean run.
    let note = crash_events::take_note(diag_dir);
    crash_events::install(diag_dir);
    // The hardware video encoders the last run had in use, if it ended with one (#1282).
    #[cfg(windows)]
    let data_dir = diag_dir.parent().map(Path::to_path_buf);
    #[cfg(windows)]
    let encoders = data_dir.as_deref().map(platform::encoder_memory::take_in_use).unwrap_or_default();
    let Some(previous) = crash::begin_run(diag_dir, version) else { return };
    if previous.clean {
        return;
    }
    if let Some(record) = crash::crashed(&previous, &crash::records(diag_dir)) {
        tracing::warn!(sig = %record.sig, kind = %record.kind, version = %previous.version, "the last run crashed");
        health::count(Feature::Crash, Code::Ok);
        return;
    }
    std::thread::Builder::new()
        .name("crash-events".into())
        .spawn(move || match crash_events::native_crash_since(previous.started, &previous.version, note) {
            Some(record) => {
                tracing::warn!(sig = %record.sig, kind = %record.kind, version = %previous.version, "the last run crashed");
                // A crash in a vendor's video encoder: screen sharing steps around it from now on.
                #[cfg(windows)]
                if let Some(data_dir) = &data_dir {
                    platform::encoder_memory::blame_crash(
                        data_dir,
                        &encoders,
                        &record.location,
                        record.frames.as_deref(),
                        platform::encoder_memory::exception_code(&record.message),
                    );
                }
                crash::record(&record);
                health::count(Feature::Crash, Code::Ok);
            }
            None => {
                tracing::info!(version = %previous.version, "the last run ended without quitting");
                health::count(Feature::UncleanExit, Code::Ok);
            }
        })
        .ok();
}

/// The installer's or uninstaller's window: no core, no data folder, no log
/// file (removal deletes that folder).
fn run_setup_window(mode: setup::Mode) -> ExitCode {
    if let setup::Mode::Remove { installed } = &mode {
        match setup::hand_over_removal(installed) {
            Ok(true) => return ExitCode::SUCCESS,
            Ok(false) => {}
            Err(e) => {
                eprintln!("nectarlink: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    bridge::setup::set_mode(mode);
    bridge::native::ffi::prepare_qt_without_log();
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let mut app = bridge::native::ffi::create_qt_app();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let mut app = QGuiApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut().set_application_name(&QString::from("NectarLink Setup"));
        app.as_mut().set_application_version(&QString::from(env!("CARGO_PKG_VERSION")));
    }
    // Before any QML loads, so every string is right on the first pass.
    let language = i18n::install("");
    i18n::apply_text_rendering("auto", &language, "");
    bridge::native::ffi::load_bundled_fonts();
    for (size, rgba) in app_icons() {
        bridge::native::ffi::add_app_icon_image(size, &rgba);
    }
    bridge::native::ffi::apply_app_icon();
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from("qrc:/qt/qml/app/nectarlink/qml/setup/SetupWindow.qml"));
    }
    let code = app.as_mut().map_or(1, |app| app.exec());
    drop(engine);
    drop(app);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// When `main` started: the `[PERF]` cold-start line counts from here.
static MAIN_STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// Called once a run, from `NativeWindow` (`cpp/native_window.cpp`), when the
/// app's first window (the main window, or setup on a first run) presents its
/// first frame. Logged at info in debug and release builds.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nectarlink_note_first_frame() {
    if let Some(started) = MAIN_STARTED.get() {
        // Printed as `[PERF] cold_start_first_frame_ms=<ms>`.
        tracing::info!(cold_start_first_frame_ms = started.elapsed().as_millis(), "[PERF]");
    }
}

fn main() -> ExitCode {
    MAIN_STARTED.get_or_init(std::time::Instant::now);
    #[cfg(windows)]
    if std::env::args_os().skip(1).eq([std::ffi::OsString::from(platform::doctor::FIX_FIREWALL)]) {
        return if platform::doctor::allow_this_copy() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    // Before any thread uses WinRT, so a cached factory never outlives its
    // apartment (#1099).
    #[cfg(windows)]
    platform::keep_mta();
    #[cfg(linux_gst_nvenc)]
    if let Some(code) = platform::gst_nvenc::worker_main() {
        return code;
    }
    // The GPU is opened in a short-lived process of its own (#1179).
    #[cfg(target_os = "linux")]
    if let Some(code) = platform::video_probe::worker_main() {
        return code;
    }
    let options = parse_options();
    if matches!(options.tel, Some(Err(()))) || matches!(options.sms, Some(Err(()))) {
        return ExitCode::FAILURE;
    }
    if options.version {
        println!("nectarlink-desktop {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    #[cfg(target_os = "linux")]
    if let Some(request) = options.linux_unlock_request {
        let request = match request {
            Ok(request) => request,
            Err(error) => {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
        };
        return match platform::phone_unlock::run_cli(request) {
            Ok(reply) => {
                println!("{reply}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("nectarlink: phone unlock: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if let Some(installer) = options.setup.clone().filter(|p| !p.as_os_str().is_empty()) {
        return run_setup_window(setup::Mode::Install { installer });
    }
    if options.remove {
        let installed = options
            .installed
            .clone()
            .or_else(|| std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)));
        let Some(installed) = installed else { return ExitCode::FAILURE };
        return run_setup_window(setup::Mode::Remove { installed });
    }
    if options.update_service {
        return updater::run_service();
    }
    if let Some(channel) = &options.update_elevated {
        return updater::run_elevated(Some(channel.as_str()));
    }
    #[cfg(windows)]
    if options.set_up_update_choices {
        return match platform::update_off::set_up() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("nectarlink: update choices: {e}");
                ExitCode::FAILURE
            }
        };
    }
    if options.register_vcam {
        return match platform::vcam::register_hklm() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("nectarlink: register-vcam failed: {e}");
                ExitCode::FAILURE
            }
        };
    }
    #[cfg(windows)]
    if options.register_package {
        return platform::share_target::register_elevated();
    }
    #[cfg(windows)]
    if options.register_unlock || options.unregister_unlock {
        let done = if options.register_unlock {
            platform::unlock::register_hklm()
        } else {
            platform::unlock::unregister_hklm()
        };
        return match done {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("nectarlink: unlock with phone: {e}");
                ExitCode::from(e.failure.exit_code())
            }
        };
    }
    if options.unregister_vcam {
        return match platform::vcam::unregister_hklm() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("nectarlink: unregister-vcam failed: {e}");
                ExitCode::FAILURE
            }
        };
    }
    // The check starts the whole app, so never on the user's own data.
    if options.ui_check && options.data_dir.is_none() {
        eprintln!("nectarlink: --ui-check needs --data-dir");
        return ExitCode::FAILURE;
    }
    let data_dir = options.data_dir.clone().unwrap_or_else(default_data_dir);
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        eprintln!("nectarlink: can't create {}: {e}", data_dir.display());
        return ExitCode::FAILURE;
    }
    logging::init(&data_dir);
    nectarlink_core::diag::crash::install_panic_hook();
    // A thread Windows refused notes what the app held then (#1222).
    #[cfg(windows)]
    nectarlink_core::diag::crash::set_resource_probe(platform::resources::describe);
    // Home and the other phone pages only load with a paired phone, and a
    // page that fails to load must fail the check.
    if options.ui_check
        && let Err(e) = nectarlink_core::add_ui_check_phone(&data_dir)
    {
        eprintln!("nectarlink: --ui-check: can't add the pretend phone: {e}");
        return ExitCode::FAILURE;
    }
    if options.widget_provider {
        return platform::widget::run_provider(&data_dir);
    }
    tracing::info!(version = env!("CARGO_PKG_VERSION"), minimized = options.minimized, "starting");

    if options.uninstall {
        uninstall();
    }
    let share_payload =
        options.share.clone().or_else(|| platform::share_target::take_activated_share(&data_dir));
    let request = if options.quit || options.uninstall {
        Request::Quit
    } else if let Some((device, paths)) = options.send_to.clone() {
        Request::Send { device, paths }
    } else if let Some(Ok(number)) = options.tel {
        Request::OpenDialer { number }
    } else if let Some(Ok(launch::TextLink { to, body })) = options.sms {
        Request::OpenMessages { to, body }
    } else if let Some(shared) = share_payload {
        Request::Share { files: shared.files, url: shared.url, text: shared.text }
    } else if let Some(action) = options.task.clone() {
        Request::Task { action }
    } else {
        Request::Show
    };
    let instance = match single_instance::acquire(&data_dir) {
        // Nothing running to quit.
        Ok(Instance::Primary(_)) if request == Request::Quit => return ExitCode::SUCCESS,
        Ok(Instance::Primary(primary)) => Some(&*Box::leak(Box::new(primary))),
        Ok(Instance::Secondary) => {
            // Without the request, the running instance still shows itself.
            if let Err(e) = launch::queue(&data_dir, &request) {
                tracing::warn!(error = %e, "can't pass the request on");
            }
            single_instance::wake(&data_dir);
            tracing::info!("already running; passed the request on");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            tracing::warn!(error = %e, "single-instance check failed; continuing");
            None
        }
    };

    // Only the copy that runs marks the run: a second one would overwrite it.
    note_previous_run(&data_dir.join("diag"));
    // Before any window: toasts and the taskbar both go by this ID.
    platform::toast::set_process_id();

    // Qt adopts the first thread that touches QThread as its main thread.
    // Register this one before the Linux background services can call Qt.
    #[cfg(target_os = "linux")]
    bridge::native::ffi::register_qt_main_thread();

    // Logging out or shutting down sends SIGTERM: quit as Quit does, so
    // phone storage is unmounted instead of left behind.
    #[cfg(target_os = "linux")]
    platform::quit_on_signals(bridge::app::request_quit);
    // Takes a moment and nothing waits for it: the window icon is only
    // needed once Qt is up.
    let icons = std::thread::spawn(app_icons);
    // Before the core looks for adb: one downloaded for phones on a cable is used too.
    phone_install::init(&data_dir);
    // Before the core starts: USB debugging is read once, and any leftover
    // photo thumbnails from the last run go while Clear on disconnect is on (#802).
    let startup_settings = settings::Settings::load(&data_dir);
    settings::set_usb_debugging(startup_settings.usb_debugging);
    settings::set_clear_photo_thumbnails_on_disconnect(startup_settings.clear_photo_thumbnails_on_disconnect);
    if startup_settings.clear_photo_thumbnails_on_disconnect {
        photos::clear_cache_at(&data_dir);
        storage_thumbs::clear_cache_at(&data_dir);
    }
    // Files staged to drag out of a mirror window last time (D845).
    mirror_drag::clean_up_at(&data_dir);
    if let Err(e) = core_host::start(data_dir.clone(), Arc::new(DesktopPlatform)) {
        tracing::error!(error = %e, "can't start the core runtime");
        return ExitCode::FAILURE;
    }
    #[cfg(target_os = "linux")]
    if options.linux_phone_unlock || platform::phone_unlock::configured() {
        match platform::phone_unlock::start() {
            Ok(()) => core_host::spawn(async {
                if core_host::wait_for_node().await.is_some() {
                    core_host::refresh_capabilities();
                }
            }),
            Err(error) => tracing::warn!(%error, "couldn't start phone unlock socket"),
        }
    }
    // The node starts in the background, so wait for it: it says whether a
    // paired phone needs the beacon, and what it carries.
    core_host::spawn(async {
        if let Some(node) = core_host::wait_for_node().await {
            platform::ble_beacon::start(node.clone());
            platform::bluetooth_link::start(node);
        }
    });
    core_host::host().hub.update(|s| {
        notification_store::load(&data_dir, s);
        state::Changes::APPS | state::Changes::HISTORY
    });
    // Once the rules are loaded: the apps hidden here stay on the phones (#701).
    // Until then the core sends phones nothing, so they keep what they were told last.
    core_host::spawn(async {
        if core_host::wait_for_node().await.is_some() {
            notifications::send_hidden_apps();
        }
    });
    notification_store::start(data_dir.clone());
    std::thread::spawn(notifications::prune_images);
    watch_network();
    start_toasts();
    // The Share sheet and notification buttons, after an update (#84).
    #[cfg(windows)]
    platform::share_target::ensure_sparse_package(data_dir.clone());
    clipboard::start();
    platform::smtc::start(media::on_flyout);
    platform::media_sessions::start(media::local_changed);
    deck::init(&data_dir);
    let settings = settings::Settings::load(&data_dir);
    // Speakers muted for a phone when NectarLink last stopped come back (#1082).
    pc_mute::recover();
    pc_mute::set_wanted(settings.mute_while_watched);
    // And a volume lowered for a call goes back to where it was (#1090).
    call_volume::recover();
    settings.apply_runtime();
    clipboard::set_auto_send(settings.auto_clipboard);
    clipboard::set_history_enabled(settings.clipboard_history);
    clipboard::set_move_to_top(settings.clipboard_move_to_top);
    clipboard::set_suggest_actions(settings.suggest_clipboard_actions);
    notifications::set_auto_copy_otp(settings.auto_copy_otp);
    otp::set_clear_copied(settings.clear_copied_otp);
    messages::set_mark_read_on_phone(settings.mark_read_on_phone);
    messages::set_show_chat_apps(settings.show_chat_apps_in_messages);
    // Paused pop-ups stay paused after a restart, if the user chose that (#442).
    notifications::set_paused(settings.keep_popups_paused && settings.popups_paused);
    notifications::set_sync_dnd(settings.sync_dnd);
    media_interruptions::set_notification_media(&settings.notification_media);
    notifications::set_hold_when_locked(settings.hold_when_locked);
    notifications::start_lock_watch();
    calls::set_call_media(&settings.call_media, settings.call_media_skip_quiet);
    media::set_exclusive_playback(settings.exclusive_playback);
    discord_presence::set_enabled(settings.discord_presence);
    recordings::init(&settings);
    send_to::set_enabled(settings.send_to_menu);
    battery::set_enabled(settings.battery_alerts);
    disconnect_alerts::set_enabled(settings.disconnect_alerts);
    storage::start();
    folder_sync::start_poller();
    photo_backup::start();
    texts_backup::start();
    webcam::init(&settings);
    camera_window::init();
    phone_mic::init(&settings);
    call_audio::init(&settings);
    local_api::init(&settings);
    agents::init(&settings);
    platform::widget::write_state_snapshot(&data_dir);
    platform::tray::update_hotkeys(
        &settings.continuity_photo_hotkey,
        &settings.continuity_scan_hotkey,
        &settings.command_palette_hotkey,
        &settings.shelf_hotkey,
    );
    otp::set_type_shortcut(settings.type_otp_hotkey_on, &settings.type_otp_hotkey);
    let updated_from = updater::note_running_version(&data_dir);
    nectarlink_core::whats_new::note_start(&data_dir, updated_from.is_some());
    // A new install has seen every new setting; an update shows them (#656).
    let _ = settings::Settings::update(&data_dir, |saved| {
        if let Some(seen) = new_settings::first_start(&saved.seen_new_settings, updated_from.is_some()) {
            saved.seen_new_settings = seen;
            // A new install starts with today's Settings: nothing to offer (#813).
            if updated_from.is_none() {
                saved.settings_layout_offer_done = true;
            }
        }
    });
    if updated_from.is_some() {
        let now =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let saved = settings::Settings::update(&data_dir, |saved| {
            saved.ask_for_star_after_update();
            saved.ask_to_join_after_update(now);
            saved.offer_settings_layout_after_update();
        });
        if let Err(e) = saved {
            tracing::warn!(error = %e, "can't save settings");
        }
    }
    bridge::report::set_daily_count(settings.daily_count);
    // A test instance (own data folder) leaves the user's menu and sign-in
    // alone.
    if options.data_dir.is_none() {
        send_to::start();
        startup::start(settings.start_with_windows);
        updater::set_auto(settings.auto_update);
        updater::set_auto_install(settings.install_updates);
        updater::set_machine_auto(settings.auto_update && settings.install_updates, false);
        // Kept from the first run: going by the version alone, a nightly install
        // would leave Nightly as soon as it took a release. Where the update
        // task installs for everyone on this PC, it follows one channel, the
        // last one anyone picked: that's the one this account shows and
        // follows too, rather than set it back to its own at every start.
        // (The task is only asked about when the two differ.)
        let mine = version::Channel::parse(&settings.update_channel);
        let pc = updater::machine_channel().filter(|pc| mine != Some(*pc) && updater::task_installs());
        let channel = match (pc, mine) {
            (None, Some(mine)) => mine,
            (pc, _) => {
                let channel = pc.unwrap_or_else(updater::channel);
                let saved = settings::Settings::update(&data_dir, |saved| {
                    saved.update_channel = channel.as_str().into()
                });
                if let Err(e) = saved {
                    tracing::warn!(error = %e, "can't save settings");
                }
                channel
            }
        };
        updater::set_channel(channel);
        updater::start();
        match (updated_from, options.updated) {
            (Some(previous), _) => {
                // A new release line (0.1 to 0.2) invites to try Hive again,
                // once; every nightly and patch would ask every few days.
                if updater::new_release_line(&previous, env!("CARGO_PKG_VERSION")) {
                    let saved =
                        settings::Settings::update(&data_dir, |saved| saved.hive_invite_dismissed = false);
                    if let Err(e) = saved {
                        tracing::warn!(error = %e, "can't save settings");
                    }
                }
                updater::announce_update(previous, !options.minimized);
            }
            // Reopened by the relauncher, still on this version.
            (None, true) => updater::announce_update_failed(!options.minimized),
            (None, false) => {}
        }
    }
    if options.ui_check {
        bridge::native::ffi::prepare_qt_for_ui_check();
    } else {
        bridge::native::ffi::prepare_qt(&logging::logs_dir(&data_dir).to_string_lossy());
    }
    bridge::native::ffi::set_ui_scale(i32::from(settings.ui_scale));
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let mut app = bridge::native::ffi::create_qt_app();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let mut app = QGuiApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut().set_application_name(&QString::from("Nectarlink"));
        app.as_mut().set_application_version(&QString::from(env!("CARGO_PKG_VERSION")));
    }
    // Before any QML loads, so every string is right on the first pass.
    let language = i18n::install(&settings.language);
    // Before any window, so what doesn't follow the setting live still matches it.
    i18n::apply_text_rendering(&settings.text_rendering, &language, settings.theme.name());
    // In the app's language, so after it's installed. It takes a moment and
    // nothing waits for it: the Jump List is the shell's.
    let jump_list_data_dir = options.data_dir.clone();
    std::thread::spawn(move || platform::jumplist::register(jump_list_data_dir.as_deref()));
    bridge::native::ffi::keep_running_without_windows();
    bridge::native::ffi::watch_app_quit();
    // In the app's language: Quit in the macOS app menu asks like every Quit.
    bridge::native::ffi::mac_install_app_menu(&i18n::tr!("App", "Quit NectarLink"));
    // Text falls back to system fonts if these are missing, so it's not fatal.
    let fonts = bridge::native::ffi::load_bundled_fonts();
    if fonts < BUNDLED_FONTS {
        tracing::warn!(loaded = fonts, expected = BUNDLED_FONTS, "some bundled fonts didn't load");
    }
    for (size, rgba) in icons.join().unwrap_or_else(|_| app_icons()) {
        bridge::native::ffi::add_app_icon_image(size, &rgba);
    }
    bridge::native::ffi::apply_app_icon();
    bridge::native::ffi::stay_out_of_session_restore();

    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        bridge::native::ffi::register_qml_app_engine(engine.as_mut());
        engine.load(&QUrl::from("qrc:/qt/qml/app/nectarlink/qml/App.qml"));
    }
    // Requests left while no instance was running, then this launch's own.
    for waiting in launch::drain(&data_dir) {
        if matches!(
            waiting,
            Request::Send { .. }
                | Request::Share { .. }
                | Request::TaskNotify { .. }
                | Request::Task { .. }
                | Request::OpenDialer { .. }
                | Request::OpenMessages { .. }
        ) {
            send_to::handle(waiting);
        }
    }
    if matches!(
        request,
        Request::Send { .. }
            | Request::Share { .. }
            | Request::Task { .. }
            | Request::OpenDialer { .. }
            | Request::OpenMessages { .. }
    ) {
        send_to::handle(request);
    }

    if let Some(instance) = instance {
        let data_dir = data_dir.clone();
        instance.watch(move || {
            let requests = launch::drain(&data_dir);
            if requests.is_empty() {
                bridge::app::request_activation();
            }
            requests.into_iter().for_each(send_to::handle);
        });
    }

    if options.ui_check {
        // A page to load besides Home, so its QML is checked too (Settings
        // only loads when opened).
        if let Some(page) = std::env::var("NECTARLINK_UI_CHECK_PAGE").ok().filter(|p| !p.is_empty()) {
            // Once the window is up, which a slow machine can take a while for.
            std::thread::spawn(move || {
                for _ in 0..ui_check_seconds() * 5 {
                    std::thread::sleep(Duration::from_millis(200));
                    if bridge::app::show_page(&page) {
                        return;
                    }
                }
                eprintln!("nectarlink: --ui-check: the window never came up to open {page}");
            });
        }
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(ui_check_seconds()));
            bridge::app::request_quit();
        });
    }
    let code = if bridge::app::is_quit_requested() { 0 } else { app.as_mut().map_or(1, |app| app.exec()) };

    tracing::info!(code, "shutting down");
    disconnect_alerts::shutdown();
    let quit = quit_watchdog::Watchdog::start(quit_watchdog::DEADLINE, move |step| {
        tracing::error!(step = step.name(), "shutdown stuck, ending the process");
        nectarlink_core::diag::crash::end_run();
        std::process::exit(code);
    });
    use quit_watchdog::Step;
    // QML first (it holds references into Qt), then the core.
    quit.at(Step::Ui);
    drop(engine);
    quit.at(Step::Decoders);
    mirror::stop_decoders();
    quit.at(Step::PcSound);
    pc_audio_stream::set_enabled(false);
    pc_mute::close();
    media_interruptions::close();
    call_volume::close();
    quit.at(Step::PcMirror);
    pc_mirror::stop_all();
    quit.at(Step::Photos);
    #[cfg(windows)]
    platform::clipboard::clear_photo_copy();
    photos::clear_shared_files();
    phone_picker::clean_up();
    phone_files::clean_up();
    mirror_drag::clean_up();
    quit.at(Step::LocalApi);
    local_api::stop();
    quit.at(Step::Agents);
    agents::stop();
    quit.at(Step::Beacon);
    #[cfg(windows)]
    platform::edge_drop::stop();
    platform::ble_beacon::stop();
    // A screen zoomed from the phone goes back to its normal size.
    magnifier::reset();
    quit.at(Step::Webcam);
    webcam::shutdown();
    quit.at(Step::Storage);
    storage::shutdown();
    quit.at(Step::Network);
    platform::net::stop();
    quit.at(Step::Core);
    core_host::shutdown();
    quit.at(Step::Qt);
    drop(app);
    quit.at(Step::Diagnostics);
    nectarlink_core::diag::health::flush();
    nectarlink_core::diag::crash::end_run();
    quit.done();
    if options.ui_check {
        let problems = bridge::native::ffi::qml_problem_count();
        if problems > 0 {
            eprintln!("nectarlink: --ui-check: {problems} QML warning(s) or error(s), see above");
            return ExitCode::FAILURE;
        }
        eprintln!("nectarlink: --ui-check: no QML warnings");
    }
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

#[cfg(test)]
mod tests {
    /// Qt gives its windows the icon of this exact name, or else a generic one.
    #[cfg(windows)]
    #[allow(unsafe_code)]
    #[test]
    fn the_exe_has_the_icon_qt_looks_for() {
        use windows::{
            Win32::{
                System::LibraryLoader::GetModuleHandleW,
                UI::WindowsAndMessaging::{IMAGE_ICON, LR_DEFAULTSIZE, LoadImageW},
            },
            core::w,
        };
        // SAFETY: the name is a valid wide string, and this only reads our own resources.
        let icon = unsafe {
            let module = GetModuleHandleW(None).unwrap();
            LoadImageW(Some(module.into()), w!("IDI_ICON1"), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE)
        };
        assert!(icon.is_ok_and(|icon| !icon.is_invalid()));
    }

    use std::ffi::OsString;

    use super::*;

    #[test]
    fn parse_options_keeps_tel_activation_separate_from_other_commands() {
        let parse = |args: &[&str]| parse_options_from(args.iter().copied().map(OsString::from));
        let opts = parse(&["--data-dir", "preview", "--tel", "tel:%2B1-202-555-0100"]);
        assert_eq!(opts.data_dir, Some(PathBuf::from("preview")));
        assert_eq!(opts.tel, Some(Ok("+12025550100".into())));
        assert!(!opts.minimized);
        let malformed = parse(&["--tel", "tel:2025550100", "--quit"]);
        assert_eq!(malformed.tel, Some(Err(())));
        assert!(!malformed.quit);
        assert_eq!(parse(&["--tel"]).tel, Some(Err(())));
    }

    #[test]
    #[cfg(windows)]
    fn explorer_list_keeps_long_selections_and_rejects_partial_lists() {
        let list = "C:/My files/photo.jpg\0".repeat(3000);
        assert_eq!(super::explorer_paths(list.as_bytes()).unwrap().len(), 3000);
        assert!(super::explorer_paths(&list.as_bytes()[..list.len() - 1]).is_err());
    }

    #[test]
    fn parse_options_recognizes_share_flag() {
        let opts = parse_options_from(
            ["--data-dir", r"C:\Temp\nectarlink-test", "--share", r"C:\photo.jpg", "https://example.com"]
                .into_iter()
                .map(OsString::from),
        );
        assert_eq!(opts.data_dir, Some(PathBuf::from(r"C:\Temp\nectarlink-test")));
        assert!(opts.minimized);
        assert_eq!(
            opts.share,
            Some(platform::share_target::SharedPayload {
                files: vec![PathBuf::from(r"C:\photo.jpg")],
                url: Some("https://example.com".into()),
                text: None,
            })
        );
    }

    #[test]
    fn parse_options_recognizes_ui_check_flag() {
        let opts = parse_options_from(
            ["--ui-check", "--data-dir", r"C:\Temp\nectarlink-test"].into_iter().map(OsString::from),
        );
        assert!(opts.ui_check);
        assert!(!opts.minimized);
        assert_eq!(opts.data_dir, Some(PathBuf::from(r"C:\Temp\nectarlink-test")));
        assert!(!parse_options_from(["--minimized"].into_iter().map(OsString::from)).ui_check);
    }

    #[test]
    fn parse_options_recognizes_the_elevated_update_flag() {
        let opts = parse_options_from([updater::ELEVATED_ARG, "nightly"].into_iter().map(OsString::from));
        assert_eq!(opts.update_elevated.as_deref(), Some("nightly"));
        assert!(!opts.update_service);
        assert!(
            parse_options_from(["--minimized"].into_iter().map(OsString::from)).update_elevated.is_none()
        );
    }

    #[cfg(windows)]
    #[test]
    fn parse_options_recognizes_the_update_choices_step() {
        let opts = parse_options_from([platform::update_off::SET_UP_ARG].into_iter().map(OsString::from));
        assert!(opts.set_up_update_choices);
        assert!(!opts.update_service);
        assert!(!parse_options_from(["--minimized"].into_iter().map(OsString::from)).set_up_update_choices);
    }

    #[test]
    fn parse_options_recognizes_task_flag() {
        let find_opts = parse_options_from(
            ["--data-dir", r"C:\Temp\nectarlink-test", "--task", "find-phone"]
                .into_iter()
                .map(OsString::from),
        );
        assert_eq!(find_opts.data_dir, Some(PathBuf::from(r"C:\Temp\nectarlink-test")));
        assert_eq!(find_opts.task.as_deref(), Some("find-phone"));
        assert!(find_opts.minimized);

        let timeline_opts = parse_options_from(
            ["--data-dir", r"C:\Temp\nectarlink-test", "--task", "open-timeline"]
                .into_iter()
                .map(OsString::from),
        );
        assert_eq!(timeline_opts.task.as_deref(), Some("open-timeline"));
        assert!(!timeline_opts.minimized);
    }

    #[test]
    fn parse_options_recognizes_widget_provider_flag() {
        let opts = parse_options_from(
            ["--data-dir", r"C:\Temp\nectarlink-test", "--widget-provider"].into_iter().map(OsString::from),
        );
        assert_eq!(opts.data_dir, Some(PathBuf::from(r"C:\Temp\nectarlink-test")));
        assert!(opts.widget_provider);
    }

    #[test]
    fn parse_options_recognizes_version_and_positional_desktop_uris() {
        let ver = parse_options_from(["--version"].into_iter().map(OsString::from));
        assert!(ver.version);

        let web_opts = parse_options_from(["https://example.com"].into_iter().map(OsString::from));
        assert!(web_opts.minimized);
        assert_eq!(
            web_opts.share,
            Some(platform::share_target::SharedPayload {
                files: Vec::new(),
                url: Some("https://example.com".into()),
                text: None,
            })
        );

        #[cfg(target_os = "linux")]
        {
            // A clicked phone number opens the dialer (#611).
            let uri_opts = parse_options_from(["tel:+1-555-123-4567"].into_iter().map(OsString::from));
            assert_eq!(uri_opts.tel, Some(Ok("+15551234567".into())));
            assert_eq!(uri_opts.share, None);
            let bad = parse_options_from(["TEL:555%ZZ"].into_iter().map(OsString::from));
            assert_eq!(bad.tel, Some(Err(())));
            // Other links still go to the phone.
            let geo = parse_options_from(["geo:1,2"].into_iter().map(OsString::from));
            assert_eq!(geo.tel, None);
            assert_eq!(geo.sms, None);
            assert!(geo.share.is_some());
            // A clicked text link starts a text in Messages (#1057).
            let sms = parse_options_from(
                ["--data-dir", "preview", "sms:+15105550101?body=hi"].into_iter().map(OsString::from),
            );
            assert_eq!(
                sms.sms,
                Some(Ok(launch::TextLink { to: vec!["+15105550101".into()], body: Some("hi".into()) }))
            );
            assert_eq!(sms.data_dir, Some(PathBuf::from("preview")));
            assert_eq!(sms.share, None);
            let smsto = parse_options_from(["SMSTO:5550100:hi"].into_iter().map(OsString::from));
            assert_eq!(
                smsto.sms,
                Some(Ok(launch::TextLink { to: vec!["5550100".into()], body: Some("hi".into()) }))
            );
            let bad = parse_options_from(["sms:5550100;x=1"].into_iter().map(OsString::from));
            assert_eq!(bad.sms, Some(Err(())));
            assert_eq!(bad.share, None);
            // Picture message links go nowhere.
            let mms = parse_options_from(["mms:5550100?body=hi"].into_iter().map(OsString::from));
            assert_eq!(mms.sms, None);
            assert_eq!(mms.share, None);
        }
    }
}
