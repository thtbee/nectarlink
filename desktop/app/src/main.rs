// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! NectarLink for Windows.
//!
//! One process: Rust runs the core (`nectarlink-core`) and OS integration,
//! Qt Quick draws the UI. Windows are created when opened and destroyed when
//! closed; the app keeps running in the tray (docs/PLAN.md §5).

// A GUI app: no console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb_commands;
mod agents;
mod app_badge;
pub(crate) use nectarlink_desktop_logic::app_icons;
#[cfg(test)]
mod app_links;
mod app_shortcuts;
mod automations;
mod badges;
mod battery;
mod beside_layout;
// Only Windows has these shortcuts, and Linux the one that locks the phone.
#[cfg_attr(not(windows), allow(dead_code))]
mod beside_shortcuts;
// The Mac carries no Bluetooth link yet: only Settings' buttons use it there.
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod bluetooth_link;
mod bootstrap;
mod bridge;
mod call_audio;
mod call_audio_test;
mod call_output;
mod call_volume;
mod calls;
#[cfg(any(windows, target_os = "linux"))]
pub(crate) use nectarlink_desktop_logic::camera_demand;
mod camera_window;
mod chat;
mod chat_paste;
mod clipboard;
mod command_palette;
mod contacts_backup;
mod continuity_camera;
mod conversation_marks;
mod core_host;
mod core_stop;
mod crash_events;
mod deck;
mod deck_images;
mod decoder_hangs;
mod desktop_apps;
#[cfg(debug_assertions)]
mod dev_qml;
mod device_gone;
mod disconnect_alerts;
mod discord_presence;
mod doctor;
mod doorbell;
mod drag_files;
mod folder_sync;
pub(crate) use nectarlink_desktop_logic::fonts;
mod gamepad;
mod graphics;
mod hdc;
mod held_down;
pub(crate) use nectarlink_desktop_logic::home_layout;
// Shared by the Windows and Linux shortcut parsers; the Mac has no global shortcuts yet.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod hotkey_keys;
mod hotspot;
mod i18n;
pub(crate) use nectarlink_desktop_logic::icons;
mod input_share;
mod iphone_bridge;
mod iphone_calls;
mod iphone_texts;
mod island_status;
mod keymap;
mod last_private;
mod launch;
pub(crate) use nectarlink_desktop_logic::link_change;
mod links;
mod local_api;
mod local_contacts;
mod lock_check;
mod logging;
#[cfg(target_os = "macos")]
pub(crate) use nectarlink_desktop_logic::mac_input;
mod magnifier;
mod mark;
mod media;
mod media_file;
mod media_interruptions;
// The media icon's logic. macOS has no media icon, but its tray clicks
// (#1100) use the click and player-app choices.
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod media_tray;
#[cfg(target_os = "macos")]
pub(crate) use nectarlink_desktop_logic::menu_bar_island;
mod messages;
pub(crate) use nectarlink_desktop_logic::motion;
mod messages_local;
mod mirror;
mod mirror_drag;
pub(crate) use nectarlink_desktop_logic::new_settings;
mod notification_store;
mod notifications;
mod obs;
mod open_steps;
mod otp;
mod own_popups;
pub(crate) use nectarlink_desktop_logic::palette;
mod paste;
mod pc_audio_stream;
mod pc_battery;
mod pc_mirror;
mod pc_mute;
mod pc_notifications;
mod pc_storage;
mod pc_viewers;
#[cfg(any(windows, target_os = "linux"))]
mod pen_player;
mod phone_files;
mod phone_install;
mod phone_mic;
mod phone_picker;
mod phone_picture;
mod phone_sound;
mod photo_backup;
pub(crate) use nectarlink_desktop_logic::photo_exif;
mod photos;
mod play_on_phone;
pub(crate) use nectarlink_desktop_logic::pointer_desk;
mod pointer_in;
#[cfg(any(windows, target_os = "macos", test))]
mod pointer_out;
/// Linux has no hooks for it yet: there the mouse is always here.
#[cfg(not(any(windows, target_os = "macos", test)))]
mod pointer_out {
    pub(crate) fn asked_back() -> bool {
        false
    }

    pub(crate) fn bring_back() {}

    pub(crate) fn is_on(_: nectarlink_core::DeviceId) -> bool {
        false
    }
}
// The arithmetic builds and is tested everywhere; Linux has no hooks for it yet.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) use nectarlink_desktop_logic::pointer_flow;
#[cfg(test)]
mod qml_hints;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod qt_image;
pub(crate) use nectarlink_desktop_logic::qr;
mod quit;
pub(crate) use nectarlink_desktop_logic::quit_watchdog;
mod recordings;
mod remote;
mod replaced;
mod report_requests;
mod ring_sound;
mod same_copy;
pub(crate) use nectarlink_desktop_logic::search;
pub(crate) use nectarlink_desktop_logic::section_status;
mod screen_icon;
mod screen_on;
mod second_phone;
mod send_to;
mod session_end;
mod settings;
mod settings_index;
mod setup;
mod sharing_sign;
mod sleepers;
mod speakers;
mod startup;
mod state;
mod storage;
mod storage_thumbs;
mod stored_data;
pub(crate) use nectarlink_desktop_logic::switch_worker;
mod texts_backup;
mod transfers;
mod trial;
// The macOS menu bar item doesn't use it (yet).
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod tray_clicks;
mod unsent_replies;
mod update_relay;
mod updater;
mod video_player;
pub(crate) use nectarlink_update::version;
#[cfg(any(windows, test))]
mod volume_keys;
mod web_share;
mod webcam;
mod webcam_sources;
mod wifi_share;
mod worker;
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
    StorageReadFile,
};

use crate::bootstrap::*;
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

/// The installer's or uninstaller's window: no core, no data folder, no log
/// file (removal deletes that folder).
fn run_setup_window(mode: setup::Mode) -> ExitCode {
    if let setup::Mode::Remove { installed } = &mode {
        match setup::hand_over_removal(installed) {
            Ok(true) => return ExitCode::SUCCESS,
            Ok(false) => {}
            // The window says so, and can try again.
            Err(e) => bridge::setup::not_handed_over(e),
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
    let (chosen, direction) = setup::chosen_language();
    let language = i18n::install(&chosen, &direction);
    i18n::apply_text_rendering("auto", &language, "");
    bridge::native::ffi::load_bundled_fonts();
    for (size, rgba) in app_icons() {
        bridge::native::ffi::add_app_icon_image(size, &rgba);
    }
    bridge::native::ffi::apply_app_icon();
    let mut engine = QQmlApplicationEngine::new();
    #[cfg(debug_assertions)]
    if let Some(engine) = engine.as_mut() {
        dev_qml::install(engine, &std::env::temp_dir().join("nectarlink-devqml-setup"));
    }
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
    // Started without its window, the app draws its first frame whenever it's
    // opened, which says nothing about the start (`note_tray_ready`).
    if !STARTED_MINIMIZED.load(Ordering::Relaxed)
        && let Some(started) = MAIN_STARTED.get()
    {
        // Printed as `[PERF] cold_start_first_frame_ms=<ms>`.
        tracing::info!(cold_start_first_frame_ms = started.elapsed().as_millis(), "[PERF]");
    }
    updater::is_on_screen();
}

/// When the main window was last asked for, and whether that was the start
/// itself.
static MAIN_ASKED: std::sync::Mutex<Option<(std::time::Instant, bool)>> = std::sync::Mutex::new(None);

/// The main window was asked for and is about to be built (App.qml).
pub(crate) fn note_main_asked() {
    static OPENED: AtomicBool = AtomicBool::new(false);
    let first = !OPENED.swap(true, Ordering::Relaxed) && !STARTED_MINIMIZED.load(Ordering::Relaxed);
    let asked = MAIN_STARTED.get().filter(|_| first).copied().unwrap_or_else(std::time::Instant::now);
    *MAIN_ASKED.lock().unwrap_or_else(|e| e.into_inner()) = Some((asked, first));
    open_steps::main_window_asked(first);
}

/// How long ago the main window was asked for, in ms (`cpp/native_window.cpp`).
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nectarlink_main_open_ms() -> i64 {
    let asked = *MAIN_ASKED.lock().unwrap_or_else(|e| e.into_inner());
    asked.map_or(0, |(asked, _)| i64::try_from(asked.elapsed().as_millis()).unwrap_or(i64::MAX))
}

/// How opening the main window went (`cpp/native_window.cpp`), each in ms since
/// it was asked for: built, shown to Windows, its first frame out, on screen,
/// and still, which is left out when it never was. `main_open_bare_ms` is how
/// long it was on screen with nothing in it. `forced`: something other than its
/// first frame put it on screen. Once an opening, in debug and release builds.
/// A cold one counts from the start of the app. One that took long says in
/// `parts` which steps took it, in ms, and how many fonts are installed.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nectarlink_note_main_open(
    built_ms: i64,
    shown_ms: i64,
    frame_ms: i64,
    visible_ms: i64,
    still_ms: i64,
    forced: bool,
) {
    let cold = MAIN_ASKED.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|(_, cold)| cold);
    let parts = open_steps::of_long_opening(built_ms.max(shown_ms).max(frame_ms).max(visible_ms));
    tracing::info!(
        main_open_built_ms = built_ms,
        main_open_shown_ms = shown_ms,
        main_open_frame_ms = frame_ms,
        main_open_visible_ms = visible_ms,
        main_open_bare_ms = bare_ms(frame_ms, visible_ms),
        main_open_still_ms = (still_ms >= 0).then_some(still_ms),
        cold,
        forced,
        parts = parts.as_deref(),
        fonts = parts.as_ref().map(|_| open_steps::fonts()),
        "[PERF]"
    );
}

/// How long a window that could be seen from `visible_ms` on had nothing in it.
fn bare_ms(frame_ms: i64, visible_ms: i64) -> i64 {
    (frame_ms - visible_ms).max(0)
}

/// Whether a second copy should just exit: one started minimized with
/// nothing to pass on (the start at login), while a copy already runs.
fn quiet_second_start(minimized: bool, request: &Request) -> bool {
    minimized && *request == Request::Show
}

/// The app's event loop has ended: nothing here can act on a request any more.
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);

/// Whether this run started without the main window (`--minimized`, or a
/// start that only sends, shares or runs a task), so the tray icon is the
/// first thing it shows.
static STARTED_MINIMIZED: AtomicBool = AtomicBool::new(false);

/// Called when the tray icon is up (`bridge/app.rs`). On a start without the
/// main window no first frame is drawn, so this is its cold start; noted once
/// a run, and only on such a start. Logged at info in debug and release
/// builds, with nothing but the number.
pub(crate) fn note_tray_ready() {
    updater::is_on_screen();
    static NOTED: AtomicBool = AtomicBool::new(false);
    if STARTED_MINIMIZED.load(Ordering::Relaxed)
        && !NOTED.swap(true, Ordering::Relaxed)
        && let Some(started) = MAIN_STARTED.get()
    {
        // Printed as `[PERF] cold_start_tray_ms=<ms>`.
        tracing::info!(cold_start_tray_ms = started.elapsed().as_millis(), "[PERF]");
    }
}

/// Everything the app adds to its environment, before it starts a thread: one
/// that reads the environment while a variable is added can crash on Linux.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn set_environment_early(data_dir: &Path) {
    debug_assert_eq!(
        std::fs::read_dir("/proc/self/task").map_or(1, Iterator::count),
        1,
        "a thread runs already: start it after the environment is set"
    );
    bridge::native::ffi::set_qt_environment();
    bridge::native::ffi::set_ui_scale(i32::from(settings::peek_ui_scale(data_dir)));
    // A click on a notification sets this one later (Wayland). Its place is made now, so the
    // list of variables doesn't have to move then.
    const TOKEN: &str = "XDG_ACTIVATION_TOKEN";
    if std::env::var_os(TOKEN).is_none() {
        // SAFETY: no other thread runs yet, see above.
        unsafe {
            std::env::set_var(TOKEN, "none");
            std::env::remove_var(TOKEN);
        }
    }
}

fn main() -> ExitCode {
    MAIN_STARTED.get_or_init(std::time::Instant::now);
    let mut at = open_steps::InTurn::begin("starting");
    // First of all, before any other thread: a stack overflow on a thread
    // without thread-local storage must not crash inside std (#1614).
    #[cfg(windows)]
    platform::stack_overflow::install();
    #[cfg(windows)]
    if let Some(code) = platform::mic_setup::handle_setup() {
        // Its codes don't fit an `ExitCode`.
        std::process::exit(code.cast_signed());
    }
    #[cfg(windows)]
    if std::env::args_os().skip(1).eq([std::ffi::OsString::from(platform::doctor::FIX_FIREWALL)]) {
        return if platform::doctor::allow_this_copy() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    #[cfg(windows)]
    if std::env::args_os().skip(1).eq([std::ffi::OsString::from(nectarlink_update::older::APP_ARG)]) {
        return if setup::ask_older_for_setup() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    #[cfg(windows)]
    if let [arg, network] = std::env::args_os().skip(1).collect::<Vec<_>>().as_slice()
        && arg == platform::doctor::SET_PRIVATE
    {
        let set = network.to_str().is_some_and(platform::doctor::set_network_private);
        return if set { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    #[cfg(windows)]
    if let [arg, instance] = std::env::args_os().skip(1).collect::<Vec<_>>().as_slice()
        && arg == platform::wifi_share::READ_ARG
    {
        let answered = instance.to_str().is_some_and(platform::wifi_share::answer_one);
        return if answered { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    // Before any thread uses WinRT, so a cached factory never outlives its
    // apartment (#1099).
    #[cfg(windows)]
    platform::keep_mta();
    #[cfg(windows)]
    platform::http::name_as(env!("CARGO_PKG_VERSION"));
    nectarlink_update::feed::keep_seq_in(|| core_host::try_data_dir().map(Path::to_path_buf));
    // Before any thread: programs started from here mustn't get this app's Qt.
    #[cfg(target_os = "linux")]
    // SAFETY: nothing above starts a thread on Linux.
    #[allow(unsafe_code)]
    unsafe {
        platform::launch_env::take();
    }
    #[cfg(linux_gst_nvenc)]
    if let Some(code) = platform::gst_nvenc::worker_main() {
        return code;
    }
    // The copy that lets go of held keys when the app dies.
    if let Some(code) = held_down::second_copy_main() {
        return code;
    }
    // The GPU is opened in a short-lived process of its own (#1179).
    #[cfg(target_os = "linux")]
    if let Some(code) = platform::video_probe::worker_main() {
        return code;
    }
    let options = parse_options();
    STARTED_MINIMIZED.store(options.minimized, Ordering::Relaxed);
    #[cfg(debug_assertions)]
    if let Err(e) = dev_qml::init(options.qml_from.as_deref()) {
        eprintln!("nectarlink: {e}");
        return ExitCode::FAILURE;
    }
    if matches!(options.tel, Some(Err(()))) || matches!(options.sms, Some(Err(()))) {
        return ExitCode::FAILURE;
    }
    if options.version {
        println!("nectarlink-desktop {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    #[cfg(target_os = "linux")]
    if options.linux_unlock_wait {
        return match platform::phone_unlock::run_wait() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("nectarlink: phone unlock: {error}");
                ExitCode::FAILURE
            }
        };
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
    // Only Windows' installer opens these windows. Removing files here would go
    // behind the package manager's back.
    #[cfg(target_os = "linux")]
    if options.setup.is_some() || options.remove {
        eprintln!(
            "nectarlink: use your package manager to install or remove NectarLink, or install.sh (--uninstall) if you installed it from the archive"
        );
        return ExitCode::FAILURE;
    }
    if let Some(installer) = options.setup.clone().filter(|p| !p.as_os_str().is_empty()) {
        return run_setup_window(setup::Mode::Install { installer, everyone: options.setup_everyone });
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
    #[cfg(windows)]
    if options.secure_desktop_broker {
        return ExitCode::from(platform::secure_desktop_service::run_broker() as u8);
    }
    #[cfg(windows)]
    if options.secure_desktop_helper {
        return ExitCode::from(platform::secure_desktop_service::run_helper() as u8);
    }
    #[cfg(windows)]
    if let Some((dev, pipe)) = &options.secure_desktop_enroll {
        return ExitCode::from(platform::secure_desktop_service::run_enroll(dev, pipe) as u8);
    }
    #[cfg(windows)]
    if let Some(dev) = &options.secure_desktop_disable {
        return ExitCode::from(platform::secure_desktop_service::run_disable(dev) as u8);
    }
    #[cfg(windows)]
    if options.secure_desktop_repair_task {
        return ExitCode::from(platform::secure_desktop_service::run_repair_task() as u8);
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
    // The check starts the whole app, so never on the user's own data. Nor the trial, which upgrades it.
    if (options.ui_check || options.trial) && options.data_dir.is_none() {
        eprintln!("nectarlink: --ui-check and --trial need --data-dir");
        return ExitCode::FAILURE;
    }
    let data_dir = options.data_dir.clone().unwrap_or_else(default_data_dir);
    // Neither needs the data folder.
    #[cfg(windows)]
    {
        if options.remove_user_entries {
            remove_user_entries();
            return ExitCode::SUCCESS;
        }
        if options.uninstall {
            uninstall();
        }
        if (options.quit || options.uninstall)
            && (single_instance::ask_to_quit(&data_dir) || platform::elevated::is_elevated())
        {
            return ExitCode::SUCCESS;
        }
    }
    if options.can_use_data {
        return can_use(&data_dir);
    }
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        eprintln!("nectarlink: can't create {}: {e}", data_dir.display());
        return ExitCode::FAILURE;
    }
    #[cfg(target_os = "linux")]
    set_environment_early(&data_dir);
    // It runs on after the terminal it was started from closes.
    nectarlink_core::diag::terminal::outlive();
    nectarlink_core::diag::terminal::ignore_hangup();
    logging::init(&data_dir);
    nectarlink_core::diag::crash::install_panic_hook();
    // A thread Windows refused notes what the app held then (#1222).
    #[cfg(windows)]
    nectarlink_core::diag::crash::set_resource_probe(platform::resources::describe);
    if options.trial {
        return trial::run(&data_dir);
    }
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

    #[cfg(not(windows))]
    if options.uninstall {
        uninstall();
    }
    at.next("another copy");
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
        Request::Share { files: shared.files, url: shared.url, text: shared.text, ask: options.ask_share }
    } else if let Some(action) = options.task.clone() {
        Request::Task { action }
    } else {
        Request::Show
    };
    let instance = if let Some(why) = options.reopened {
        // Opened by a copy whose core stopped. That one ends once this one says it
        // can run here, and otherwise stays open to say what happened.
        let ready = || core_stop::say_ready(&data_dir);
        let runtime = || why.before_ready(core_host::check_runtime);
        match replace(&data_dir, runtime, ready, core_stop::OLD_COPY_TAKES) {
            Place::Ours(primary) => Some(&*Box::leak(Box::new(primary))),
            Place::Unlocked => None,
            Place::Taken => {
                tracing::warn!("the copy that opened this one still runs; leaving it to that");
                return ExitCode::SUCCESS;
            }
            Place::Unable(error) => {
                tracing::error!(error, "can't run here now; leaving it to the copy that opened this one");
                return ExitCode::FAILURE;
            }
        }
    } else {
        match single_instance::acquire(&data_dir) {
            // Nothing running to quit.
            Ok(Instance::Primary(_)) if request == Request::Quit => return ExitCode::SUCCESS,
            Ok(Instance::Primary(primary)) => Some(&*Box::leak(Box::new(primary))),
            // A second start at login (two of the ways to start then, such as
            // the autostart entry and a compositor's config, in one session):
            // nothing to ask of the copy already running, and waking it would
            // show its window.
            Ok(Instance::Secondary) if quiet_second_start(options.minimized, &request) => {
                // Opened again after an update, the old copy may still be quitting.
                let place = options.updated.then(|| take_over(&data_dir, QUITTING_TAKES, || false)).flatten();
                let Some(primary) = place else {
                    tracing::info!("already running; started at login again, nothing to do");
                    return ExitCode::SUCCESS;
                };
                Some(&*Box::leak(Box::new(primary)))
            }
            Ok(Instance::Secondary) => {
                let Some(primary) = pass_on(&data_dir, &request, QUITTING_TAKES) else {
                    tracing::info!("already running; passed the request on");
                    return ExitCode::SUCCESS;
                };
                tracing::info!("the copy that was running quit; carrying on in its place");
                Some(&*Box::leak(Box::new(primary)))
            }
            Err(e) => {
                tracing::warn!(error = %e, "single-instance check failed; continuing");
                None
            }
        }
    };

    if options.data_dir.is_none() {
        updater::starting(&data_dir);
    }
    at.next("the last run");
    // Only the copy that runs marks the run: a second one would overwrite it.
    note_previous_run(&data_dir.join("diag"));
    // Notes where the start is stuck, and the window after it, should one be.
    #[cfg(windows)]
    platform::window_stuck::start();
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
    // Windows asks for nothing: it says so, and ends the app soon after.
    #[cfg(windows)]
    platform::session_end::watch();
    at.next("settings and clean-up");
    // Takes a moment and nothing waits for it: the window icon is only
    // needed once Qt is up.
    let icons = nectarlink_core::threads::spawn("app-icons", app_icons);
    // Before the core looks for adb: one downloaded for phones on a cable is used too.
    phone_install::init(&data_dir);
    // Before the core starts: USB debugging is read once, and any leftover
    // photo thumbnails from the last run go while Clear on disconnect is on (#802).
    let startup_settings = settings::saved(&data_dir);
    settings::set_usb_debugging(startup_settings.usb_debugging);
    // The core drops clips that waited longer than this as it starts, before
    // Settings are there to say so.
    clipboard::set_offline_retry(&startup_settings.offline_clipboard_retry);
    // Before the history is read, which drops what's older than that.
    state::set_history_days(startup_settings.notification_history_days);
    settings::set_clear_photo_thumbnails_on_disconnect(startup_settings.clear_photo_thumbnails_on_disconnect);
    settings::set_iphone_photos_as_jpeg(startup_settings.iphone_photos_as_jpeg);
    if startup_settings.clear_photo_thumbnails_on_disconnect {
        photos::clear_cache_at(&data_dir);
        storage_thumbs::clear_cache_at(&data_dir);
    }
    // The pictures of the chats that go as the core starts (#1810).
    if settings::starts_without(&startup_settings.start_empty, "chats") {
        messages::clear_files_at(&data_dir);
    }
    messages::clear_chat_pictures_at(&data_dir);
    // Before the core opens what's kept about notifications.
    if settings::starts_without(&startup_settings.start_empty, "notifications") {
        notification_store::start_empty_at(&data_dir);
    }
    // Files staged to drag out of a mirror window last time (D845).
    mirror_drag::clean_up_at(&data_dir);
    phone_files::clean_up_at(&data_dir);
    drag_files::clean_up_at(&data_dir);
    // Notification pictures from last time: the key they were sealed with is gone.
    notifications::clear_cached_images_at(&data_dir);
    // The check ends by itself, and mustn't open another copy.
    if !options.ui_check {
        core_stop::watch(
            data_dir.clone(),
            core_stop::Started {
                data_dir: options.data_dir.clone(),
                minimized: options.minimized,
                #[cfg(debug_assertions)]
                qml_from: options.qml_from.clone(),
            },
            options.reopened,
        );
    }
    at.next("core");
    let started = core_stop::start_core(options.reopened.is_some(), options.minimized, || {
        core_host::start(data_dir.clone(), Arc::new(DesktopPlatform))
    });
    #[cfg(target_os = "linux")]
    let has_core = started.is_ok();
    // What a copy that wasn't opened by the one before says once it's open.
    let mut not_started = None;
    if let Err(e) = started {
        tracing::error!(error = %e, "can't start the core runtime");
        // Nobody reads what the check would show.
        if options.ui_check {
            return ExitCode::FAILURE;
        }
        if options.reopened.is_none() {
            not_started = Some(e.to_string());
        }
        // It opens all the same, to say so, and its updater goes on.
        if let Err(e) = core_host::start_without_core(data_dir.clone(), e.to_string()) {
            tracing::error!(error = %e, "can't open without the core either");
            return ExitCode::FAILURE;
        }
        updater::core_cant_start();
    }
    #[cfg(debug_assertions)]
    if let Some(seconds) = options.stop_core_after {
        core_stop::stop_core_after(Duration::from_secs(seconds));
    }
    #[cfg(target_os = "linux")]
    if has_core && (options.linux_phone_unlock || platform::phone_unlock::configured()) {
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
            updater::core_is_up();
            platform::ble_beacon::start(node.clone());
            platform::bluetooth_link::start(node.clone());
            iphone_bridge::start(&node, &core_host::host().data_dir);
            iphone_texts::start(&node, &core_host::host().data_dir);
            iphone_calls::start(&core_host::host().data_dir);
            doorbell::start(&node);
        }
    });
    at.next("notifications and services");
    notification_store::load(&data_dir);
    // Once the rules are loaded: the apps hidden here stay on the phones (#701).
    // Until then the core sends phones nothing, so they keep what they were told last.
    core_host::spawn(async {
        if core_host::wait_for_node().await.is_some() {
            notifications::send_hidden_apps();
        }
    });
    notification_store::start(data_dir.clone());
    watch_network();
    start_toasts();
    // The Share sheet and notification buttons, after an update (#84).
    #[cfg(windows)]
    platform::share_target::ensure_sparse_package(data_dir.clone());
    clipboard::start();
    platform::smtc::start(media::on_flyout);
    platform::media_sessions::start(media::local_changed);
    deck::init(&data_dir);
    let settings = settings::saved(&data_dir);
    at.next("sound");
    // Speakers muted for a phone (#1082) or lowered for a call (#1090) when
    // NectarLink last stopped go back as they were.
    speakers::recover();
    pc_mute::set_wanted(settings.mute_while_watched);
    pc_audio_stream::set_boost(settings.boost_phone_speaker);
    at.next("features");
    settings.apply_runtime();
    clipboard::set_auto_send(settings.auto_clipboard);
    clipboard::set_history_enabled(settings.clipboard_history);
    clipboard::set_move_to_top(settings.clipboard_move_to_top);
    clipboard::set_suggest_actions(settings.suggest_clipboard_actions);
    notifications::set_auto_copy_otp(settings.auto_copy_otp);
    notifications::set_open_in_app(settings.open_notifications_in_app);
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
    discord_presence::set_covers_enabled(settings.discord_cover);
    discord_presence::set_enabled(settings.discord_presence);
    recordings::init(&settings);
    send_to::set_enabled(settings.send_to_menu);
    battery::set_enabled(settings.battery_alerts);
    disconnect_alerts::set_enabled(settings.disconnect_alerts);
    at.next("phone folders");
    storage::start();
    folder_sync::start_poller();
    photo_backup::start();
    texts_backup::start();
    contacts_backup::start();
    at.next("webcam");
    webcam::init(&settings);
    at.next("more features");
    camera_window::init();
    phone_mic::init(&settings);
    call_audio::init(&settings);
    call_output::init(&settings);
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
    platform::tray::set_beside_hotkeys(beside_shortcuts::Keys::of(&settings));
    adb_commands::register_shortcuts();
    at.next("updates");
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
    stored_data::tell_about_settings(settings::take_trouble());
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
    at.next("Qt");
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
    // Before any window: Qt settles how it draws with the first one.
    graphics::choose_drawing(options.reopened == Some(core_stop::Why::CantDraw));
    at.next("language");
    // Before any QML loads, so every string is right on the first pass.
    let language = i18n::install(&settings.language, &settings.layout_direction);
    // Before any window, so what doesn't follow the setting live still matches it.
    i18n::apply_text_rendering(&settings.text_rendering, &language, settings.theme.name());
    // Before the QML engine, so its first animation is already on it.
    bridge::native::ffi::pace_animations(settings.smooth_motion);
    // In the app's language, so after it's installed.
    app_shortcuts::keep_menu(options.data_dir.is_some());
    bridge::native::ffi::keep_running_without_windows();
    bridge::native::ffi::watch_app_quit();
    bridge::native::ffi::guard_closing_clicks();
    // In the app's language: Quit in the macOS app menu asks like every Quit.
    bridge::native::ffi::mac_install_app_menu(&i18n::tr!("App", "Quit NectarLink"));
    #[cfg(target_os = "macos")]
    platform::watch_system();
    at.next("fonts");
    // Text falls back to system fonts if these are missing, so it's not fatal.
    let fonts = bridge::native::ffi::load_bundled_fonts();
    if fonts < BUNDLED_FONTS {
        tracing::warn!(loaded = fonts, expected = BUNDLED_FONTS, "some bundled fonts didn't load");
    }
    // QML asks for the list of fonts first thing. Made here, its time has a name:
    // it takes long with many fonts, or with Windows' font cache gone.
    open_steps::set_fonts(bridge::native::ffi::installed_font_count());
    at.next("icons");
    for (size, rgba) in icons.and_then(|icons| icons.join().ok()).unwrap_or_else(app_icons) {
        bridge::native::ffi::add_app_icon_image(size, &rgba);
    }
    bridge::native::ffi::apply_app_icon();
    bridge::native::ffi::stay_out_of_session_restore();

    at.next("QML");
    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        bridge::native::ffi::register_qml_app_engine(engine.as_mut());
        #[cfg(debug_assertions)]
        dev_qml::install(engine.as_mut(), &data_dir.join("devqml"));
        engine.load(&QUrl::from("qrc:/qt/qml/app/nectarlink/qml/App.qml"));
    }
    at.next("after the window");
    if options.reopened.is_some() {
        core_stop::interface_up();
    }
    if let Some(error) = not_started {
        core_stop::not_started(error);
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
        #[cfg(windows)]
        instance.watch_quit(bridge::app::request_quit);
        let data_dir = data_dir.clone();
        instance.watch(move || {
            // Left for the start that takes this copy's place.
            if SHUTTING_DOWN.load(Ordering::Acquire) || bridge::app::is_quit_requested() {
                return;
            }
            let requests = launch::drain(&data_dir);
            if requests.is_empty() {
                bridge::app::request_activation();
            }
            requests.into_iter().for_each(send_to::handle);
        });
    }

    // A test copy (own data folder) isn't opened again.
    #[cfg(windows)]
    platform::setup_asks::watch({
        let reopen = options.data_dir.is_none();
        move |asked| match asked {
            platform::setup_asks::Asked::Update => updater::make_way(reopen),
            platform::setup_asks::Asked::Quit => bridge::app::request_quit(),
        }
    });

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
        if let Some(pages) = std::env::var("NECTARLINK_UI_CHECK_SWITCHES").ok().filter(|p| !p.is_empty()) {
            std::thread::spawn(move || switch_pages(&pages));
        }
        if std::env::var_os("NECTARLINK_UI_CHECK_REOPEN").is_some() {
            std::thread::spawn(reopen_main_window);
        }
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(ui_check_seconds()));
            bridge::app::request_quit();
        });
    }
    drop(at);
    #[cfg(windows)]
    platform::window_stuck::window_takes_over();
    let code = if bridge::app::is_quit_requested() { 0 } else { app.as_mut().map_or(1, |app| app.exec()) };

    SHUTTING_DOWN.store(true, Ordering::Release);
    core_stop::quitting();
    #[cfg(windows)]
    updater::quitting();
    tracing::info!(code, "shutting down");
    // First: the rest takes seconds, and a phone may have a key down.
    held_down::end();
    disconnect_alerts::shutdown();
    // What the user runs through adb ends with the app.
    adb_commands::shutdown();
    wifi_share::shutdown();
    // Before the deadline below: a recording that isn't finished doesn't play.
    let saving = if core_stop::stopped() { core_stop::RECORDINGS_WITHIN } else { mirror::SAVE_WAIT };
    mirror::finish_recordings(saving);
    let quit = quit_watchdog::Watchdog::start(quit_watchdog::DEADLINE, move |step| {
        tracing::error!(step = step.name(), "shutdown stuck, ending the process");
        nectarlink_core::diag::crash::end_run();
        std::process::exit(code);
    });
    use quit_watchdog::Step;
    // QML first (it holds references into Qt), then the core.
    quit.at(Step::Ui);
    drop(engine);
    // The Settings page's last changes are on disk before what follows them stops.
    if !settings::flush(Duration::from_secs(2)) {
        tracing::warn!("settings changes weren't all saved before quitting");
    }
    if !photo_backup::flush(Duration::from_secs(2)) {
        tracing::warn!("photo backup's settings weren't all saved before quitting");
    }
    if !badges::flush(Duration::from_secs(2)) {
        tracing::warn!("what was looked at wasn't saved before quitting");
    }
    if let Some(host) = core_host::try_host() {
        notification_store::flush(&host.data_dir);
        messages::clear_chat_pictures_at(&host.data_dir);
    }
    quit.at(Step::Decoders);
    video_player::shut_down();
    mirror::stop_decoders();
    quit.at(Step::PcSound);
    pc_audio_stream::stop();
    media_interruptions::close();
    speakers::close();
    quit.at(Step::PcMirror);
    // A PC that restarts hasn't stopped sharing: another one's monitor waits for it.
    // Its stream ends with the connection, or with this process.
    if !session_end::is_ending() {
        pc_mirror::stop_all();
    }
    quit.at(Step::Photos);
    #[cfg(windows)]
    platform::clipboard::clear_photo_copy();
    otp::clear_waiting();
    photos::clear_shared_files();
    phone_picker::clean_up();
    phone_files::clean_up();
    mirror_drag::clean_up();
    drag_files::clean_up();
    notifications::clear_cached_images();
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
    phone_mic::shutdown();
    iphone_calls::shutdown();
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
    fn a_second_start_at_login_exits_without_waking_the_first() {
        assert!(quiet_second_start(true, &Request::Show));
        // Started by hand, or minimized with something to pass on: the running copy gets it.
        assert!(!quiet_second_start(false, &Request::Show));
        assert!(!quiet_second_start(true, &Request::Task { action: "find-phone".into() }));
    }

    #[test]
    fn a_window_is_bare_only_while_its_seen_without_a_frame() {
        assert_eq!(bare_ms(120, 80), 40);
        assert_eq!(bare_ms(120, 127), 0, "held until its frame was out");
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
    fn parse_options_recognizes_the_question_about_the_data() {
        assert!(parse_options_from([CAN_USE_DATA_ARG].into_iter().map(OsString::from)).can_use_data);
        assert!(!parse_options_from(["--trial"].into_iter().map(OsString::from)).can_use_data);
    }

    #[test]
    fn parse_options_recognizes_a_trial() {
        let opts = parse_options_from(["--trial", "--data-dir", "t"].into_iter().map(OsString::from));
        assert!(opts.trial && opts.share.is_none());
        assert_eq!(opts.data_dir, Some(PathBuf::from("t")));
        assert!(!parse_options_from(["--updated"].into_iter().map(OsString::from)).trial);
    }

    #[test]
    fn parse_options_says_why_it_was_opened_again() {
        let parse = |args: &[&str]| parse_options_from(args.iter().map(OsString::from));
        let opts = parse(&["--reopened", "resources", "--minimized"]);
        assert_eq!(opts.reopened, Some(core_stop::Why::Resources));
        assert!(opts.minimized && opts.share.is_none(), "the reason isn't something to share");
        assert_eq!(parse(&["--reopened"]).reopened, Some(core_stop::Why::Asked));
        assert_eq!(parse(&["--minimized"]).reopened, None);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn parse_options_takes_when_to_stop_the_core() {
        let parse = |args: &[&str]| parse_options_from(args.iter().map(OsString::from));
        let opts = parse(&["--stop-core-after", "20", "--data-dir", "t"]);
        assert_eq!(opts.stop_core_after, Some(20));
        assert_eq!(opts.data_dir, Some(PathBuf::from("t")));
        assert_eq!(parse(&["--stop-core-after", "soon"]).stop_core_after, None);
        assert_eq!(parse(&[]).stop_core_after, None);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn parse_options_takes_the_qml_folder_without_sharing_it() {
        let cases: [&[&str]; 2] = [
            &["--qml-from", r"C:\src\qml", "--data-dir", "t"],
            &[r"--qml-from=C:\src\qml", "--data-dir", "t"],
        ];
        for args in cases {
            let opts = parse_options_from(args.iter().map(OsString::from));
            assert_eq!(opts.qml_from, Some(PathBuf::from(r"C:\src\qml")), "{args:?}");
            assert_eq!(opts.data_dir, Some(PathBuf::from("t")));
            assert!(opts.share.is_none() && !opts.minimized, "{args:?}");
        }
        assert_eq!(parse_options_from(["--minimized"].into_iter().map(OsString::from)).qml_from, None);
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

        // A pin opens its own window, not the main one.
        let phone = nectarlink_core::DeviceId([7; 32]);
        for (task, only_its_own) in [
            (format!("open-screen:{phone}"), true),
            (format!("open-app:{phone}:com.example.app"), true),
            ("open-screen:nobody".to_owned(), false),
        ] {
            let opts = parse_options_from(["--task".to_owned(), task].into_iter().map(OsString::from));
            assert_eq!(opts.minimized, only_its_own);
        }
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
            // Other links go to the phone the user picks.
            let geo = parse_options_from(["geo:1,2"].into_iter().map(OsString::from));
            assert_eq!(geo.tel, None);
            assert_eq!(geo.sms, None);
            assert!(geo.share.is_some());
            assert!(geo.ask_share);
            // What's shared on purpose isn't asked about.
            for args in [&["--share", "geo:1,2"][..], &["/tmp/map.pdf"]] {
                let shared = parse_options_from(args.iter().map(OsString::from));
                assert!(shared.share.is_some() && !shared.ask_share, "{args:?}");
            }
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
