// SPDX-License-Identifier: GPL-3.0-or-later
//! `AppController`: app-wide state and commands for QML (core status, this
//! PC, capabilities, the main window's page and device, the devices'
//! switches, the Command Palette and the guide's reader, which move the page)
//! plus the tray icon, quitting and the toasts. Updates, appearance,
//! diagnostics, prompts, Home's summary and discovery, and the clipboard and
//! overlay windows have their own singletons (updater.rs, appearance.rs,
//! diagnostics.rs, prompts.rs, home_discovery.rs, clipboard_overlays.rs).

use crate::i18n::tr;
use std::{
    pin::Pin,
    sync::{Mutex, OnceLock, atomic::Ordering},
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{
    QHash, QHashPair_QString_QVariant, QList, QMap, QMapPair_QString_QVariant, QString, QVariant,
};
use nectarlink_core::{DeviceId, Error, FeatureState, LinkState, PhoneToggleValue, features::Upgrade};

use super::clipboard_overlays::with_overlays;
use crate::{
    core_host,
    platform::{self, tray},
    state::{Changes, CoreStatus},
};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qmap.h");
        type QMap_QString_QVariant = cxx_qt_lib::QMap<cxx_qt_lib::QMapPair_QString_QVariant>;
        include!("cxx-qt-lib/qlist.h");
        type QList_QVariant = cxx_qt_lib::QList<cxx_qt_lib::QVariant>;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// "starting", "ready" or "failed".
        #[qproperty(QString, status)]
        #[qproperty(QString, error)]
        /// This PC's name and device ID, as phones see them.
        #[qproperty(QString, device_name)]
        #[qproperty(QString, device_id)]
        #[qproperty(bool, has_devices)]
        /// Bumped whenever any capability matrix changes, so bindings that
        /// call `featureState` re-evaluate.
        #[qproperty(i32, caps_revision)]
        /// Pop-ups for phone notifications are paused.
        #[qproperty(bool, notifications_paused)]
        /// Bumped when a device toggle is changed from this PC.
        #[qproperty(i32, toggles_revision)]
        /// Bumped whenever a phone's quick settings toggles change.
        #[qproperty(i32, phone_toggles_revision)]
        #[qproperty(QString, version)]
        /// Running under the Niri compositor, where an idle Island still takes clicks.
        #[qproperty(bool, on_niri)]
        /// Running on Wayland with wlr-layer-shell support compiled in, plugin
        /// present, and `zwlr_layer_shell_v1` advertised by the compositor.
        #[qproperty(bool, layer_shell_supported)]
        /// Selected navigation page and device index, kept in Rust across tray
        /// unloads so the window can be destroyed in the background.
        #[qproperty(QString, current_page)]
        #[qproperty(i32, current_device)]
        /// Phone number to pre-fill in the Calls page dialer when opened from a
        /// clipboard context chip ("" when none).
        #[qproperty(QString, pending_dial)]
        /// Command Palette state and latest open latency measurement.
        #[qproperty(bool, command_palette_open)]
        #[qproperty(f64, command_palette_open_ms)]
        /// In-app Features Guide reader sheet state and markdown/plain text body.
        #[qproperty(bool, guide_doc_open)]
        #[qproperty(QString, guide_doc_title)]
        #[qproperty(QString, guide_doc_body)]
        /// Control target ID highlighted by `"Show me"` in the Features guide (`""` when none).
        #[qproperty(QString, highlight_target)]
        type AppController = super::AppControllerRust;

        /// Asks to quit, as every Quit does (the keyboard, Settings, the
        /// palette, the tray, the Island, the macOS app menu): QML quits at
        /// once when nothing live would stop, or asks first (`QuitFlow.qml`).
        #[qinvokable]
        fn quit_app(self: Pin<&mut AppController>);
        /// Quits now: nothing live would stop, or the user said Quit anyway.
        #[qinvokable]
        fn quit_now(self: Pin<&mut AppController>);
        /// What quitting would stop, as a JSON array of `quit::Live`.
        #[qinvokable]
        fn live_work(self: &AppController) -> QString;
        /// Whether this desktop shows NectarLink's tray (or menu bar) icon,
        /// so a closed window can keep running there.
        #[qinvokable]
        fn has_tray(self: &AppController) -> bool;
        /// Whether NectarLink is on its way out: asked to quit, or the system
        /// is ending the session.
        #[qinvokable]
        fn is_quitting(self: &AppController) -> bool;
        /// Tells the tray whether Nectar Island is currently hidden so it can
        /// offer "Show Nectar Island".
        #[qinvokable]
        #[cxx_name = "setIslandHidden"]
        fn set_island_hidden(self: &AppController, hidden: bool);
        /// The Island's transfer close menu, at `(x, y)` in its window:
        /// `"hide"`, `"cancel"`, or `""` when dismissed.
        #[qinvokable]
        fn show_island_transfer_menu(self: &AppController, x: i32, y: i32) -> QString;

        /// The primary display's work area in physical pixels: `{x, y, width, height}`
        /// (empty when unknown). QML divides by `Screen.devicePixelRatio`.
        #[qinvokable]
        fn work_area(self: &AppController) -> QMap_QString_QVariant;
        /// Asks what's under Nectar Island's pill at `(x, y, width, height)` in
        /// physical pixels (#949). The answer comes in `islandCoverFound`, worked
        /// out off the UI thread.
        #[qinvokable]
        fn look_under_island(self: &AppController, x: i32, y: i32, width: i32, height: i32);
        /// Whether the pointer is inside `(x, y, width, height)`, in physical pixels.
        #[qinvokable]
        fn pointer_inside(self: &AppController, x: i32, y: i32, width: i32, height: i32) -> bool;
        /// Whether this system can tell what's under the Island (Windows).
        #[qinvokable]
        fn island_aware(self: &AppController) -> bool;
        /// Whether the Island's pill would show a new phone notification now,
        /// so its banner is left out (macOS: one surface per notification).
        #[qinvokable]
        fn set_island_takes_alerts(self: &AppController, on: bool);
        /// What NectarLink's menu bar item shows while something is live
        /// (Nectar Island in the macOS menu bar): `kind` is `ringing`, `call`,
        /// `transfer`, `done`, `media` or `idle`; `seconds` is a call's time,
        /// below zero while it isn't known; `tooltip` says it in words.
        /// Nothing elsewhere.
        #[qinvokable]
        fn set_menu_bar_live(
            self: &AppController,
            kind: &QString,
            caller: &QString,
            seconds: i32,
            percent: i32,
            failed: bool,
            tooltip: &QString,
        );
        /// Where a `width` x `height` Island card opens under the menu bar
        /// item, as `{x, y}` in logical pixels (an empty map when the item's
        /// place is unknown, and on other systems).
        #[qinvokable]
        fn menu_bar_panel_position(self: &AppController, width: i32, height: i32) -> QMap_QString_QVariant;
        /// Whether NectarLink's menu bar item can be seen (macOS): shown, the
        /// menu bar on screen and not behind the camera housing.
        #[qinvokable]
        fn menu_bar_item_shown(self: &AppController) -> bool;
        /// The Island's card is open under the menu bar item, or closed
        /// (macOS): the item stays highlighted, and a click outside closes it.
        #[qinvokable]
        fn set_menu_bar_panel_shown(self: &AppController, shown: bool);

        /// Reconnects to phones that aren't connected and syncs connected
        /// ones (notifications, media).
        #[qinvokable]
        fn sync_now(self: Pin<&mut AppController>);
        /// Pauses or resumes pop-ups for phone notifications.
        #[qinvokable]
        fn toggle_notifications_paused(self: Pin<&mut AppController>);
        /// Whether `device_id` can show its "When you're away" settings when
        /// asked from this PC (#862).
        #[qinvokable]
        #[cxx_name = "canAskProximityOnPhone"]
        fn can_ask_proximity_on_phone(self: &AppController, device_id: &QString) -> bool;
        /// Asks phone `device_id` to show its "When you're away" settings.
        #[qinvokable]
        #[cxx_name = "askProximityOnPhone"]
        fn ask_proximity_on_phone(self: &AppController, device_id: &QString);
        /// Shows phone `device_id`'s signal while Settings is open ("At the
        /// desk"); "" stops.
        #[qinvokable]
        #[cxx_name = "setProximityCalibrating"]
        fn set_proximity_calibrating(self: &AppController, device_id: &QString);
        #[qinvokable]
        fn unpair(self: Pin<&mut AppController>, device: &QString);

        /// Stops reconnecting to a paired phone by itself, or starts again.
        #[qinvokable]
        #[cxx_name = "setReconnect"]
        fn set_reconnect(self: Pin<&mut AppController>, device: &QString, on: bool);

        /// `{ state, limit, action, target, minutes, reason }` for a feature
        /// of a device (see docs/architecture/capabilities.md).
        #[qinvokable]
        fn feature_state(self: &AppController, device: &QString, feature: &QString) -> QMap_QString_QVariant;
        /// Whether a search box's `query` finds an entry: in its `plain` text
        /// as typed, or in its `names`, Chinese ones also by pinyin (search.rs).
        #[qinvokable]
        fn text_matches(self: &AppController, query: &QString, plain: &QString, names: &QString) -> bool;
        /// `[{ name, on }]`: what the user allows this device to do.
        #[qinvokable]
        fn device_toggles(self: &AppController, device: &QString) -> QList_QVariant;
        /// What a paired device allows this PC, for Settings › Permissions,
        /// as JSON: `{ power, permissions: [{ id, allowed }], allows: [name]
        /// or null, canAsk }` (`Node::peer_permissions`).
        #[qinvokable]
        #[cxx_name = "peerPermissions"]
        fn peer_permissions(self: &AppController, device: &QString) -> QString;
        /// Whether a paired device offers `mirror.pointer` (can take this PC's
        /// mouse across the screen edge).
        #[qinvokable]
        #[cxx_name = "peerTakesPointer"]
        fn peer_takes_pointer(self: &AppController, device: &QString) -> bool;
        /// Whether macOS Accessibility permission is granted for remote mouse
        /// and keyboard injection (always true on other platforms).
        #[qinvokable]
        #[cxx_name = "accessibilityGranted"]
        fn accessibility_granted(self: &AppController) -> bool;
        /// Prompts macOS for Accessibility trust and opens System Settings ›
        /// Privacy & Security › Accessibility (no-op on other platforms).
        #[qinvokable]
        #[cxx_name = "openAccessibilitySettings"]
        fn open_accessibility_settings(self: &AppController);
        /// Settings' section chips (#293), all at once: for each section of
        /// `rows`, JSON `{ section: [{ toggle, kinds, feature, pcFeature }] }`,
        /// "need" when a switch that's on can't work on one of `devices`
        /// (JSON `[{ id, role }]`) until it grants a permission or allows it,
        /// "limited" when one works with a limit, or "" (section_status.rs).
        #[qinvokable]
        fn section_statuses(self: &AppController, devices: &QString, rows: &QString)
        -> QMap_QString_QVariant;
        /// How many Android permissions the phones and tablets among
        /// `devices` (JSON `[{ id, role }]`) haven't allowed this PC.
        #[qinvokable]
        fn missing_permissions(self: &AppController, devices: &QString) -> i32;
        /// Asks a connected device to show where its user allows `what`
        /// (`"power"`, `"permission:<id>"` or `"allow:<toggle>"`).
        #[qinvokable]
        #[cxx_name = "askPeer"]
        fn ask_peer(self: &AppController, device: &QString, what: &QString);
        /// The Wi-Fi networks Windows has saved, as a JSON array of names.
        #[qinvokable]
        #[cxx_name = "wifiNetworks"]
        fn wifi_networks(self: &AppController) -> QString;
        /// The saved network the PC joins when this phone turns its hotspot on ("" for none).
        #[qinvokable]
        #[cxx_name = "hotspotNetwork"]
        fn hotspot_network(self: &AppController, device: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "setHotspotNetwork"]
        fn set_hotspot_network(self: &AppController, device: &QString, network: &QString);
        #[qinvokable]
        fn set_device_toggle(self: Pin<&mut AppController>, device: &QString, name: &QString, on: bool);
        /// Unlock with phone: whether the signed-in Windows user is set up to
        /// unlock this PC with `device`.
        #[qinvokable]
        #[cxx_name = "unlockSetUp"]
        fn unlock_set_up(self: &AppController, device: &QString) -> bool;
        /// Unlock with phone can't be turned on: this copy of NectarLink isn't
        /// in Program Files, the only place Windows may load its sign-in part
        /// from (#783). Windows only.
        #[qinvokable]
        #[cxx_name = "unlockNeedsProgramFiles"]
        fn unlock_needs_program_files(self: &AppController) -> bool;
        /// Why `device` can't unlock this PC, for the line Settings shows in
        /// place of the Unlock row: "" when it can, "phone" when the phone
        /// offers no key behind a strong biometric, "linux_setup" when this
        /// Linux PC's screen-lock part isn't running, or "platform" off
        /// Windows and Linux.
        #[qinvokable]
        #[cxx_name = "unlockUnavailable"]
        fn unlock_unavailable(self: &AppController, device: &QString) -> QString;
        /// Unlock with phone: sets the signed-in Windows user up with `device`,
        /// checking `password` with Windows first. Answers with `unlockResult`.
        #[qinvokable]
        #[cxx_name = "setUpUnlock"]
        fn set_up_unlock(self: Pin<&mut AppController>, device: &QString, password: &QString);
        /// Latest quick settings toggles for a phone as JSON (`""` when unknown).
        #[qinvokable]
        fn phone_toggles(self: &AppController, device: &QString) -> QString;
        /// Changes one quick settings toggle on a phone (`id`: `"dnd"`,
        /// `"ringer"`, `"flashlight"`, `"volume"`, `"brightness"`, `"wifi"`,
        /// `"bluetooth"`, `"location"`).
        #[qinvokable]
        fn set_phone_toggle(self: Pin<&mut AppController>, device: &QString, id: &QString, value: &QString);

        /// Runs the suggested action for the most recently received clipboard item.
        #[qinvokable]
        fn run_clip_suggestion(self: &AppController);
        /// Hands off a web link, video URL (with timestamp), `geo:` URI, or
        /// street address to a paired phone or PC, which opens it.
        #[qinvokable]
        #[cxx_name = "openLinkOn"]
        fn open_link_on(self: &AppController, device: &QString, text: &QString);
        /// What's on the clipboard, if it's a link or address that can be
        /// handed off (trimmed), or "" (#731).
        #[qinvokable]
        #[cxx_name = "copiedLink"]
        fn copied_link(self: &AppController) -> QString;
        /// Whether `text` is a web link, video URL, `geo:` URI, or street address that can be handed off.
        #[qinvokable]
        fn is_handoff_text(self: &AppController, text: &QString) -> bool;

        /// Opens the Command Palette; PaletteResults holds its results.
        #[qinvokable]
        fn open_command_palette(self: Pin<&mut AppController>);
        /// Closes the Command Palette.
        #[qinvokable]
        fn close_command_palette(self: Pin<&mut AppController>);
        /// Executes a Command Palette item by ID and closes the palette.
        #[qinvokable]
        fn run_command_palette(self: Pin<&mut AppController>, id: &QString);
        /// Records when the Command Palette UI finished rendering its first frame.
        #[qinvokable]
        fn note_command_palette_shown(self: Pin<&mut AppController>);
        /// How a file or folder picker went (`opened`, `fallback`, `reopened`
        /// or `failed`), for the log and, when none opened, a toast (#1328).
        #[qinvokable]
        fn file_picker_shown(self: &AppController, what: &QString, outcome: &QString);

        /// Opens a paired phone's storage sync root in File Explorer.
        #[qinvokable]
        fn open_phone_storage(self: &AppController, device: &QString);
        /// Releases idle UI caches and trims the working set when closed to tray.
        #[qinvokable]
        fn trim_working_set(self: &AppController);

        /// Copies plain text to the Windows clipboard and shows a confirmation toast.
        #[qinvokable]
        fn copy_text(self: &AppController, text: &QString);
        /// Shows or hides the Dock icon on macOS, as the main window closes to the tray or
        /// comes back; does nothing elsewhere.
        #[qinvokable]
        fn set_dock_visible(self: &AppController, visible: bool);
        /// Loads a guide topic from `docs/guide/<doc_name>.md` (or built-in guide text) into the in-app reader sheet.
        #[qinvokable]
        fn open_guide_doc(self: Pin<&mut AppController>, doc_name: &QString);
        /// Closes the in-app Features Guide reader sheet.
        #[qinvokable]
        fn close_guide_doc(self: Pin<&mut AppController>);
        /// Sets `highlight_target` so the target control pulses with an accent ring for 2 seconds.
        #[qinvokable]
        fn trigger_highlight(self: Pin<&mut AppController>, target: &QString);
        /// Clears `highlight_target`.
        #[qinvokable]
        fn clear_highlight(self: Pin<&mut AppController>);

        /// A short message for the user (e.g. a command failed).
        #[qsignal]
        fn toast(self: Pin<&mut AppController>, message: QString);
        /// How setting up unlock with phone ended: `done`, `wrong_password`,
        /// `declined`, `phone_away`, `phone_cant`, `no_biometric`, `failed`, or `registered` /
        /// `register_failed` for the administrator step.
        #[qsignal]
        #[cxx_name = "unlockResult"]
        fn unlock_result(self: Pin<&mut AppController>, device: QString, result: QString);
        /// The phone didn't take a change to one of its quick settings.
        #[qsignal]
        #[cxx_name = "phoneToggleFailed"]
        fn phone_toggle_failed(self: Pin<&mut AppController>, device: QString, id: QString);
        /// One of this PC's switches for a device didn't change; `reason`
        /// says why, for the switch to show as it goes back.
        #[qsignal]
        #[cxx_name = "deviceToggleFailed"]
        fn device_toggle_failed(
            self: Pin<&mut AppController>,
            device: QString,
            name: QString,
            reason: QString,
        );
        /// A short message with a context action chip (e.g. a received clip).
        #[qsignal]
        fn toast_with_action(self: Pin<&mut AppController>, message: QString, action_label: QString);
        /// What's under Nectar Island's pill, answering `lookUnderIsland`: 0
        /// nothing, 1 an app window, 2 a full-screen app.
        #[qsignal]
        fn island_cover_found(self: Pin<&mut AppController>, cover: i32);
        /// Show the main window (tray click, second launch).
        #[qsignal]
        fn activate_requested(self: Pin<&mut AppController>);
        /// Show the main window, or hide it when it's showing (a tray click, #914).
        #[qsignal]
        fn toggle_main_requested(self: Pin<&mut AppController>);
        /// Quit now: save the window's place and end the app.
        #[qsignal]
        fn quit_requested(self: Pin<&mut AppController>);
        /// Something asked to quit ([`ask_to_quit`]); QML asks first if
        /// something live would stop.
        #[qsignal]
        fn quit_asked(self: Pin<&mut AppController>);
        /// NectarLink's menu bar item was clicked while something is live
        /// (macOS): the Island's card opens under it, or closes.
        #[qsignal]
        fn island_panel_toggled(self: Pin<&mut AppController>);
        /// A click outside NectarLink while the Island's card is open (macOS).
        #[qsignal]
        fn island_panel_dismissed(self: Pin<&mut AppController>);
        /// Show Share by QR code (#1229).
        #[qsignal]
        fn web_share_requested(self: Pin<&mut AppController>);
        /// Open the Send files picker on the Home page.
        #[qsignal]
        fn file_picker_requested(self: Pin<&mut AppController>);
        /// Open the Handoff document picker on the Home page.
        #[qsignal]
        fn handoff_file_picker_requested(self: Pin<&mut AppController>);
        /// Start arranging the cards on Home (#476).
        #[qsignal]
        #[cxx_name = "customizeHomeRequested"]
        fn customize_home_requested(self: Pin<&mut AppController>);
        /// Tray menu asked to bring a hidden Nectar Island back.
        #[qsignal]
        #[cxx_name = "islandShowRequested"]
        fn island_show_requested(self: Pin<&mut AppController>);
    }

    impl cxx_qt::Threading for AppController {}
    impl cxx_qt::Initialize for AppController {}
}

#[derive(Default)]
pub struct AppControllerRust {
    status: QString,
    error: QString,
    device_name: QString,
    device_id: QString,
    has_devices: bool,
    caps_revision: i32,
    notifications_paused: bool,
    toggles_revision: i32,
    phone_toggles_revision: i32,
    version: QString,
    on_niri: bool,
    layer_shell_supported: bool,
    current_page: QString,
    current_device: i32,
    pending_dial: QString,
    command_palette_open: bool,
    command_palette_open_ms: f64,
    guide_doc_open: bool,
    guide_doc_title: QString,
    guide_doc_body: QString,
    highlight_target: QString,
    last_online_count: usize,
    /// The selected phone and the row it had when last seen there.
    selected: Option<(DeviceId, i32)>,
    last_tray_tooltip: String,
    tray: Option<tray::Tray>,
    /// The media tray icon (#911), while it's turned on.
    #[cfg(any(windows, target_os = "linux"))]
    media_tray: Option<platform::media_tray::MediaTray>,
}

/// The controller's thread handle, so other threads (second launch) can
/// reach it.
static CONTROLLER: OnceLock<Mutex<Option<CxxQtThread<qobject::AppController>>>> = OnceLock::new();
static QUIT_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The main window's device (`current_device`), for the other singletons.
static CURRENT_DEVICE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
/// The main window shows Settings (`current_page`), for what only runs then.
static SETTINGS_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Debug, Clone)]
enum ToastAction {
    ClipSuggestion,
    UndoQueuedSend { device: DeviceId, item_id: Option<String> },
}

static LAST_TOAST_ACTION: OnceLock<Mutex<Option<ToastAction>>> = OnceLock::new();

/// Why `peer` can't unlock this PC (#36), or `None` when it can: the phone
/// keeps no key behind a strong biometric ("phone"), this Linux PC's
/// screen-lock part isn't running ("linux_setup"), or this isn't Windows or
/// Linux ("platform").
#[cfg(windows)]
fn why_no_unlock(node: &nectarlink_core::Node, peer: DeviceId) -> Option<&'static str> {
    (!node.peer_offers(peer, nectarlink_core::unlock::KEY)).then_some("phone")
}

#[cfg(target_os = "linux")]
fn why_no_unlock(node: &nectarlink_core::Node, peer: DeviceId) -> Option<&'static str> {
    if !node.peer_offers(peer, nectarlink_core::linux_unlock::KEY) {
        Some("phone")
    } else if !crate::platform::phone_unlock::available() {
        Some("linux_setup")
    } else {
        None
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn why_no_unlock(_node: &nectarlink_core::Node, _peer: DeviceId) -> Option<&'static str> {
    Some("platform")
}

fn set_last_toast_action(action: Option<ToastAction>) {
    *LAST_TOAST_ACTION.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()) = action;
}

/// The row of the device the main window shows (any thread).
pub(crate) fn current_device() -> i32 {
    CURRENT_DEVICE.load(Ordering::Relaxed)
}

/// Whether the main window shows Settings now (any thread).
pub(crate) fn settings_page_shown() -> bool {
    SETTINGS_SHOWN.load(Ordering::Relaxed)
}

fn controller() -> Option<CxxQtThread<qobject::AppController>> {
    CONTROLLER.get()?.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Quits the app (from any thread) without asking: for `--quit`, signals,
/// the updater and the quit sheet's own Quit.
pub fn request_quit() {
    QUIT_REQUESTED.store(true, Ordering::Release);
    if let Some(qt) = controller() {
        let _ = qt.queue(|object| object.quit_requested());
    }
}

/// A native menu at `(x, y)` in the window whose object name is `owner` (at
/// the pointer on Windows), on the GUI thread: the index of the item picked,
/// if any. `None` is a separator. A native menu isn't clipped by a small
/// window the way a QML one is.
fn popup_menu_at(owner: &str, x: i32, y: i32, items: &[Option<String>]) -> Option<usize> {
    #[cfg(windows)]
    {
        let _ = (owner, x, y);
        crate::platform::tray::popup_menu_at_cursor(items)
    }
    #[cfg(not(windows))]
    {
        let items: Vec<String> = items.iter().map(|i| i.clone().unwrap_or_default()).collect();
        usize::try_from(super::native::ffi::popup_menu_at(owner, x, y, &items)).ok()
    }
}

/// Asks to quit (from any thread), as the user's Quit does everywhere: it
/// quits at once unless something live would stop, then the main window
/// asks first. Before the controller is up there's nothing to ask about.
pub fn ask_to_quit() {
    match controller() {
        Some(qt) => {
            if qt.queue(|object| object.quit_asked()).is_err() {
                request_quit();
            }
        }
        None => request_quit(),
    }
}

/// Whether [`request_quit`] has already been called (for example by a signal
/// arriving while the QML engine is still loading).
pub fn is_quit_requested() -> bool {
    QUIT_REQUESTED.load(Ordering::Acquire)
}

/// Asks the UI to show the main window (from any thread).
pub fn request_activation() {
    if let Some(qt) = controller() {
        let _ = qt.queue(|object| object.activate_requested());
    }
}

/// Opens a page of the main window (from any thread), as the rail would.
/// False while the main window isn't up yet.
pub(crate) fn show_page(page: &str) -> bool {
    let Some(qt) = controller() else { return false };
    let page = QString::from(page);
    qt.queue(move |mut object| object.as_mut().set_current_page(page)).is_ok()
}

/// Brings up the Messages page for `device` (from any thread). The
/// conversation is opened by the caller.
pub(crate) fn show_messages(device: DeviceId) {
    if let Some(qt) = controller() {
        let _ = qt.queue(move |mut object| {
            if let Some(idx) = core_host::host().hub.read(|s| s.devices.iter().position(|d| d.id == device)) {
                object.as_mut().set_current_device(idx as i32);
            }
            object.as_mut().set_current_page(QString::from("messages"));
            object.activate_requested();
        });
    }
}

/// Brings up the chat with `device` (from any thread).
pub(crate) fn show_chat(device: DeviceId) {
    if let Some(qt) = controller() {
        let _ = qt.queue(move |mut object| {
            if let Some(idx) = core_host::host().hub.read(|s| s.devices.iter().position(|d| d.id == device)) {
                object.as_mut().set_current_device(idx as i32);
            }
            object.as_mut().set_current_page(QString::from("chat"));
            object.activate_requested();
        });
    }
}

/// Pauses or resumes pop-ups for phone notifications (from any thread).
pub(crate) fn toggle_notifications_pause() {
    if let Some(qt) = controller() {
        let _ = qt.queue(|object| object.toggle_notifications_paused());
    }
}

/// Shows a short message in the app (from any thread).
pub(crate) fn show_message(message: impl Into<String>) {
    let message = message.into();
    set_last_toast_action(None);
    if let Some(qt) = controller() {
        let _ = qt.queue(move |object| object.toast(QString::from(&message)));
    }
}

/// Shows a short message in the app (from any thread) for a toast of
/// another singleton, leaving the last toast's action chip as it is.
pub(crate) fn emit_toast(message: impl Into<String>) {
    let message = message.into();
    if let Some(qt) = controller() {
        let _ = qt.queue(move |object| object.toast(QString::from(&message)));
    }
}

/// Shows a short message with a context action chip in the app (from any thread).
pub(crate) fn show_message_with_action(message: impl Into<String>, action_label: impl Into<String>) {
    let message = message.into();
    let action_label = action_label.into();
    set_last_toast_action(Some(ToastAction::ClipSuggestion));
    if let Some(qt) = controller() {
        let _ = qt.queue(move |object| {
            object.toast_with_action(QString::from(&message), QString::from(&action_label));
        });
    }
}

/// When `device` is currently offline, shows `"{device_name} is offline. Will send when it's back."`
/// with an `"Undo"` button that cancels the queued item, and returns `true`.
/// Returns `false` if `device` is currently online.
pub(crate) fn show_offline_queued_toast(device: DeviceId, item_id: Option<String>) -> bool {
    let (online, device_name) = core_host::host().hub.read(|s| {
        let online = s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. }));
        let name = s.name_of(&device).unwrap_or_else(|| tr!("App", "Your phone"));
        (online, name)
    });
    // A LocalSend device isn't a paired one, so it's never in the list as
    // online, but a send to it goes out at once rather than waiting.
    let localsend = || core_host::node().is_some_and(|n| n.localsend_peers().iter().any(|p| p.id == device));
    if online || localsend() {
        return false;
    }
    let resolved_item_id = item_id.or_else(|| {
        core_host::node().and_then(|n| n.latest_queued_id_for_peer(device)).or_else(|| {
            core_host::host().hub.read(|s| {
                s.send_queue
                    .iter()
                    .rev()
                    .find(|i| {
                        i.peer == device
                            && matches!(
                                i.status,
                                nectarlink_core::QueueStatus::Waiting | nectarlink_core::QueueStatus::Sending
                            )
                    })
                    .map(|i| i.id.clone())
            })
        })
    });
    set_last_toast_action(Some(ToastAction::UndoQueuedSend { device, item_id: resolved_item_id }));
    let message = tr!("SendTo", "%1 is offline. Will send when it's back.", device_name);
    let undo = tr!("App", "Undo");
    if let Some(qt) = controller() {
        let _ = qt.queue(move |object| {
            object.toast_with_action(QString::from(&message), QString::from(&undo));
        });
    }
    true
}

/// Opens the Calls page dialer with `number` filled in (without placing the call).
pub(crate) fn open_dialer(device: Option<DeviceId>, number: &str) {
    let number = number.trim().to_owned();
    if number.is_empty() {
        return;
    }
    let idx = device.and_then(|device| {
        core_host::host().hub.read(|s| {
            s.devices
                .iter()
                .position(|d| d.id == device && matches!(d.link, LinkState::Online { .. }))
                .or_else(|| s.devices.iter().position(|d| matches!(d.link, LinkState::Online { .. })))
                .or_else(|| s.devices.iter().position(|d| d.id == device))
        })
    });
    if let Some(qt) = controller() {
        let _ = qt.queue(move |mut object| {
            // No device given (a telephone link): the selected one, unless
            // it's offline and another isn't.
            let idx = idx.or_else(|| online_instead_of(*object.current_device()));
            if let Some(idx) = idx {
                object.as_mut().set_current_device(idx as i32);
            }
            object.as_mut().set_pending_dial(QString::from(&number));
            object.as_mut().set_current_page(QString::from("calls"));
            object.activate_requested();
        });
    }
}

/// Starts a text from a clicked `sms:` link (#1057) in Messages, on the phone
/// [`crate::messages::link_phone`] picks. With none that can text from here,
/// the window comes up and says so.
pub(crate) fn open_text_link(to: Vec<String>, body: Option<String>) {
    let Some(qt) = controller() else { return };
    let _ = qt.queue(move |mut object| match crate::messages::link_phone(*object.current_device()) {
        Some((idx, device)) => {
            object.as_mut().set_current_device(idx as i32);
            crate::messages::start_from_link(device, to, body);
            object.as_mut().set_current_page(QString::from("messages"));
            object.activate_requested();
        }
        None => {
            object.as_mut().activate_requested();
            set_last_toast_action(None);
            object.toast(QString::from(&tr!("Messages", "No phone can send texts from this PC right now.")));
        }
    });
}

/// The first online device, when the one at `current` isn't online.
fn online_instead_of(current: i32) -> Option<usize> {
    core_host::host().hub.read(|s| {
        let selected = s.devices.get(current.max(0) as usize);
        if selected.is_some_and(|d| matches!(d.link, LinkState::Online { .. })) {
            return None;
        }
        s.devices.iter().position(|d| matches!(d.link, LinkState::Online { .. }))
    })
}

/// Explains a failed command in a sentence the user understands.
pub(crate) fn describe(error: &Error) -> String {
    match error {
        Error::Offline => tr!("Errors", "The device isn't connected right now."),
        Error::NotPaired => tr!("Errors", "That device isn't paired anymore."),
        Error::Timeout => tr!("Errors", "The device didn't answer in time."),
        Error::Denied | Error::Declined => tr!("Errors", "The device declined."),
        Error::PhoneAway => tr!("Errors", "The phone is away from this PC. Bring it closer and try again."),
        Error::Unsupported => tr!("Errors", "The device's app doesn't support that yet."),
        Error::QueueFull(q) => describe_queue_full(q),
        other => tr!("Errors", "Something went wrong: %1", other),
    }
}

fn describe_queue_full(q: &nectarlink_core::QueueFullError) -> String {
    use nectarlink_core::QueueFullKind;
    let size = crate::phone_files::size_text;
    match q.kind {
        QueueFullKind::BytesLimit if q.used > 0 => tr!(
            "Errors",
            "Selected %1, but only %2 of copied files can wait in the send queue (%3 already waiting). Wait for queued items to finish or clear them, then try again.",
            size(q.requested),
            size(q.limit),
            size(q.used)
        ),
        QueueFullKind::BytesLimit => tr!(
            "Errors",
            "Selected %1, which exceeds the %2 limit for copied files in the send queue. Send them in smaller groups.",
            size(q.requested),
            size(q.limit)
        ),
        QueueFullKind::TooManyItems => tr!(
            "Errors",
            "The send queue already has %1 items waiting (limit %2). Wait for them to finish or clear them before sending more.",
            q.used,
            q.limit
        ),
        QueueFullKind::ClipboardImageTooLarge => tr!(
            "Errors",
            "This clipboard image is %1, which exceeds the %2 offline queue limit.",
            size(q.requested),
            size(q.limit)
        ),
    }
}

/// Whether `device` is connected over Bluetooth only, which carries light
/// messages and refuses the rest (#1220).
pub(crate) fn on_bluetooth(device: DeviceId) -> bool {
    core_host::host().hub.read(|s| {
        s.devices.iter().any(|d| {
            d.id == device
                && matches!(
                    d.link,
                    LinkState::Online { path: nectarlink_core::ConnectionPath::Bluetooth, .. }
                )
        })
    })
}

/// Why a device on Bluetooth refused something.
pub(crate) fn needs_network() -> String {
    tr!(
        "Errors",
        "That needs Wi-Fi or a cable. Bluetooth carries notifications, texts, calls, clipboard text and quick settings."
    )
}

/// [`describe`] for a command to `device`: one it refused over Bluetooth says
/// so, rather than that its app is too old.
pub(crate) fn describe_for(device: DeviceId, error: &Error) -> String {
    if matches!(error, Error::Unsupported) && on_bluetooth(device) {
        needs_network()
    } else {
        describe(error)
    }
}

/// Whether the overlays can be layer-shell surfaces (Wayland), worked out once
/// (any thread).
pub(crate) fn layer_shell_supported() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(layer_shell_available)
}

fn layer_shell_available() -> bool {
    #[cfg(all(target_os = "linux", linux_layer_shell))]
    {
        super::native::ffi::linux_layer_shell_ready() && crate::platform::compositor_supports_layer_shell()
    }
    #[cfg(not(all(target_os = "linux", linux_layer_shell)))]
    {
        false
    }
}

impl cxx_qt::Initialize for qobject::AppController {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().set_version(QString::from(env!("CARGO_PKG_VERSION")));
        self.as_mut().set_on_niri(cfg!(target_os = "linux") && std::env::var_os("NIRI_SOCKET").is_some());
        self.as_mut().set_layer_shell_supported(layer_shell_supported());
        self.as_mut().set_notifications_paused(crate::notifications::paused());
        self.as_mut().set_current_page(QString::from("home"));
        // Diagnostics refreshes Storage and privacy only while Settings shows.
        self.as_mut()
            .connect_current_page_changed(
                |c| SETTINGS_SHOWN.store(String::from(&c.current_page) == "settings", Ordering::Relaxed),
                cxx_qt::ConnectionType::DirectConnection,
            )
            .release();
        // Other singletons read the device through current_device().
        self.as_mut()
            .connect_current_device_changed(
                |c| CURRENT_DEVICE.store(c.current_device, Ordering::Relaxed),
                cxx_qt::ConnectionType::DirectConnection,
            )
            .release();
        // Queued: Rust also changes the selection, from inside refresh.
        self.as_mut()
            .connect_current_device_changed(
                |c| c.remember_selected(),
                cxx_qt::ConnectionType::QueuedConnection,
            )
            .release();
        super::home_discovery::sync_localsend();
        let qt = self.qt_thread();
        *CONTROLLER.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()) = Some(qt.clone());
        if QUIT_REQUESTED.load(Ordering::Acquire) {
            let _ = qt.queue(|object| object.quit_requested());
        }
        for task in std::mem::take(&mut *PENDING_JUMP_TASKS.lock().unwrap_or_else(|e| e.into_inner())) {
            dispatch_jump_task(&qt, task);
        }
        super::subscribe(
            qt.clone(),
            Changes::STATUS
                | Changes::DEVICES
                | Changes::CAPABILITIES
                | Changes::RINGING
                | Changes::REMOTE
                | Changes::TOGGLES
                | Changes::QUEUE,
            Self::refresh,
        );
        // Round trips, battery and proximity change often and only show in the
        // tray's tooltip here, so they don't run the whole refresh.
        super::subscribe(qt.clone(), Changes::DEVICE_METRICS, Self::refresh_tray_tooltip);
        super::subscribe(qt.clone(), Changes::PALETTE, Self::refresh_palette);
        // The hub's copy of LocalSend names LocalSend devices, with or without
        // the main window (HomeDiscovery shows it).
        super::subscribe(qt.clone(), Changes::LOCALSEND | Changes::STATUS, |_| {
            super::home_discovery::sync_localsend();
        });

        let labels = tray::MenuLabels {
            open: tr!("App", "Open NectarLink"),
            now_playing: tr!("App", "Now playing"),
            command_palette: tr!("App", "Command palette"),
            shelf: tr!("App", "Toggle Shelf"),
            take_photo: tr!("App", "Take photo with phone"),
            scan_document: tr!("App", "Scan document with phone"),
            find_phone: tr!("App", "Find my phone"),
            open_link: tr!("App", "Open copied link on phone"),
            pause_notifications: tr!("App", "Pause phone notifications"),
            resume_notifications: tr!("App", "Resume phone notifications"),
            show_island: tr!("App", "Show Nectar Island"),
            quit: tr!("App", "Quit NectarLink"),
        };
        #[cfg(any(windows, target_os = "linux"))]
        super::subscribe(qt.clone(), Changes::MEDIA | Changes::DEVICES, Self::refresh_media_tray);
        match tray::Tray::create("NectarLink", labels, move |event| on_tray_event(&qt, event)) {
            Ok(tray) => {
                tray.set_notifications_paused(crate::notifications::paused());
                self.as_mut().rust_mut().tray = Some(tray);
                crate::note_tray_ready();
            }
            Err(e) => tracing::warn!(error = %e, "no tray icon"),
        }
        #[cfg(any(windows, target_os = "linux"))]
        self.refresh_media_tray();
    }
}

/// The media tray icon was turned on or off, set to stay when nothing plays
/// (#911), or its hover setting changed (#1241). Any thread.
pub fn media_tray_settings_changed() {
    #[cfg(any(windows, target_os = "linux"))]
    {
        if let Some(qt) = controller() {
            let _ = qt.queue(|object| object.refresh_media_tray());
        }
    }
}

/// A click, menu pick or hover on the media tray icon (#911). Clicks and
/// menu picks act on the player the tray acts on now, which the icon shows;
/// resting the pointer on it opens Now playing beside it (#1067) while its
/// hover setting is on (#1241). A click set to something else (#1100) does
/// what it does on the main icon, or opens the player's app.
#[cfg(any(windows, target_os = "linux"))]
fn on_media_tray_event(qt: &CxxQtThread<qobject::AppController>, event: crate::media_tray::Event) {
    use crate::{
        media_tray::{Event, NowPlaying, click_action, menu_action},
        settings::TrayClickAction,
    };
    let item = match event {
        Event::OpenNowPlaying => {
            with_overlays(|mut object| {
                #[cfg(windows)]
                {
                    object.as_mut().rust_mut().media_flyout_from_media_tray = true;
                }
                object.as_mut().open_media_flyout(false);
            });
            return;
        }
        Event::HoverOpen => {
            with_overlays(|mut object| {
                // Beside the media icon, unless it's already open by the
                // main one: it stays where it is rather than jump.
                #[cfg(windows)]
                {
                    if !*object.media_flyout_open() {
                        object.as_mut().rust_mut().media_flyout_from_media_tray = true;
                    }
                }
                object.as_mut().open_media_flyout(true);
            });
            return;
        }
        Event::HoverClose => {
            with_overlays(|object| {
                if *object.media_flyout_open() && *object.media_flyout_hover() {
                    object.media_flyout_hover_left();
                }
            });
            return;
        }
        Event::Click(action) => {
            // Playing or pausing from the icon while Now playing is open on
            // hover keeps it open to show the change: leaving the icon no
            // longer closes it, a click elsewhere does.
            with_overlays(|mut object| {
                if *object.media_flyout_open() && *object.media_flyout_hover() {
                    object.as_mut().set_media_flyout_hover(false);
                }
            });
            match action {
                TrayClickAction::PlayPause | TrayClickAction::Previous | TrayClickAction::Next => {
                    Event::Click(action)
                }
                TrayClickAction::PlayerApp => {
                    open_player_app(true);
                    return;
                }
                // Now playing opens beside this icon.
                TrayClickAction::Flyout => {
                    with_overlays(|mut object| {
                        #[cfg(windows)]
                        {
                            if !*object.media_flyout_open() {
                                object.as_mut().rust_mut().media_flyout_from_media_tray = true;
                            }
                        }
                        object.as_mut().toggle_media_flyout();
                    });
                    return;
                }
                other => {
                    run_tray_click(qt, other);
                    return;
                }
            }
        }
        other => other,
    };
    let Some(player) = crate::media::current_player() else { return };
    // This PC's player plays or pauses by what its session says now, not
    // what it last said (#1157).
    let play_pause = matches!(
        item,
        Event::Click(TrayClickAction::PlayPause) | Event::Menu(crate::media_tray::MenuCommand::PlayPause)
    );
    if play_pause && player.device == crate::media::LOCAL_DEVICE {
        crate::media::toggle_play_pause(player);
        return;
    }
    let now = NowPlaying::from_view(&player, None);
    let action = match item {
        Event::Click(click) => click_action(Some(&now), click),
        Event::Menu(command) => menu_action(Some(&now), command),
        Event::OpenNowPlaying | Event::HoverOpen | Event::HoverClose => None,
    };
    if let Some(action) = action {
        crate::media::command(now.device, now.player_id, action, None);
    }
}

/// Taskbar tasks that came before the window was up, in order.
static PENDING_JUMP_TASKS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Executes one of the 5 Windows Taskbar Jump List tasks (`--task <action>`).
pub fn handle_jump_task(action: &str) {
    let action = action.trim().to_owned();
    if action.is_empty() {
        return;
    }
    let Some(qt) = controller() else {
        PENDING_JUMP_TASKS.lock().unwrap_or_else(|e| e.into_inner()).push(action);
        return;
    };
    dispatch_jump_task(&qt, action);
}

fn dispatch_jump_task(qt: &CxxQtThread<qobject::AppController>, action: String) {
    // A phone app's shortcut (#370): it opens in an app window, nothing else shows.
    if let Some((device, pkg)) = crate::app_shortcuts::parse_task(&action) {
        let data_dir = &core_host::host().data_dir;
        let fallback = nectarlink_core::parse_app_key(&pkg)
            .map_or_else(|| pkg.clone(), |(raw_pkg, _)| raw_pkg.to_owned());
        let label = crate::mirror::saved_label(data_dir, &device, &pkg).unwrap_or(fallback);
        crate::mirror::start_app(device, pkg, label);
        return;
    }
    let _ = qt.queue(move |mut object| match action.as_str() {
        "send-files" => {
            object.as_mut().set_current_page(QString::from("home"));
            object.as_mut().activate_requested();
            object.file_picker_requested();
        }
        "send-clipboard" => {
            if let Some(device) = selected_device(object.current_device) {
                crate::clipboard::send_now(device);
            } else {
                object.toast(QString::from(&tr!("App", "No paired phone is connected.")));
            }
        }
        "find-phone" => {
            if let Some(device) = selected_device(object.current_device) {
                ring_device(device, true);
            } else {
                object.toast(QString::from(&tr!("App", "No paired phone is connected.")));
            }
        }
        "take-photo" => {
            crate::continuity_camera::start("photo");
        }
        "open-timeline" => {
            object.as_mut().set_current_page(QString::from("timeline"));
            object.activate_requested();
        }
        "open-guide" => {
            object.as_mut().set_current_page(QString::from("guide"));
            object.activate_requested();
        }
        "open-settings" => {
            object.as_mut().set_current_page(QString::from("settings"));
            object.activate_requested();
        }
        // Test hooks for screenshot automation; debug builds only.
        "open-home" if cfg!(debug_assertions) => {
            let _ = crate::settings::Settings::update(&core_host::host().data_dir, |st| {
                st.walkthrough_completed = true;
            });
            core_host::host().hub.changed(Changes::PREFS);
            object.as_mut().set_current_page(QString::from("home"));
            object.activate_requested();
        }
        s if cfg!(debug_assertions) && s.starts_with("page:") => {
            object.as_mut().set_current_page(QString::from(&s["page:".len()..]));
            object.activate_requested();
        }
        s if cfg!(debug_assertions) && s.starts_with("device:") => {
            let name = &s["device:".len()..];
            let row = core_host::host().hub.read(|st| st.devices.iter().position(|d| d.info.name == name));
            if let Some(row) = row {
                object.as_mut().set_current_device(row as i32);
            }
        }
        // Opens a paired phone's screen in its window, by the phone's name; debug builds only.
        s if cfg!(debug_assertions) && s.starts_with("mirror:") => {
            let name = &s["mirror:".len()..];
            let id = core_host::host()
                .hub
                .read(|st| st.devices.iter().find(|d| d.info.name == name).map(|d| d.id));
            if let Some(id) = id {
                crate::mirror::start(id);
            }
        }
        s if cfg!(debug_assertions) && s.starts_with("walkthrough-step:") => {
            if let Ok(step) = s["walkthrough-step:".len()..].parse::<u8>() {
                let _ = crate::settings::Settings::update(&core_host::host().data_dir, |st| {
                    st.walkthrough_completed = false;
                    st.walkthrough_step = step.min(6);
                });
                core_host::host().hub.changed(Changes::PREFS);
                object.activate_requested();
            }
        }
        s if s.starts_with("learn-more:") => {
            let key = &s["learn-more:".len()..];
            object.as_mut().set_current_page(QString::from("guide"));
            object.as_mut().open_guide_doc(&QString::from(key));
            object.activate_requested();
        }
        s if s.starts_with("show-me:") => {
            let target = &s["show-me:".len()..];
            object.as_mut().set_guide_doc_open(false);
            object.as_mut().trigger_highlight(&QString::from(target));
            object.activate_requested();
        }
        // Test hook for screenshots and theme checks; debug builds only.
        s if cfg!(debug_assertions) && s.starts_with("theme:") => {
            let mode = &s["theme:".len()..];
            // `<theme>` or `<theme>-dark` / `<theme>-light`; plain "graphite" is dark.
            use crate::settings::{ColorMode, Theme};
            let (name, color) = match mode.rsplit_once('-') {
                Some((name, "dark")) => (name, Some(ColorMode::Dark)),
                Some((name, "light")) => (name, Some(ColorMode::Light)),
                _ => (mode, None),
            };
            let _ = crate::settings::Settings::update(&core_host::host().data_dir, |st| {
                st.theme = Theme::parse(name);
                st.color_mode =
                    color.unwrap_or(if name == "graphite" { ColorMode::Dark } else { ColorMode::Light });
            });
            core_host::host().hub.changed(Changes::PREFS);
            object.activate_requested();
        }
        // Test hook for screenshots and theme checks; debug builds only.
        s if cfg!(debug_assertions) && s.starts_with("size:") => {
            let dims = &s["size:".len()..];
            object.as_mut().trigger_highlight(&QString::from(&format!("__size__:{dims}")));
        }
        // Test hook for screenshots and theme checks; debug builds only.
        s if cfg!(debug_assertions) && s.starts_with("grab:") => {
            let path = &s["grab:".len()..];
            object.as_mut().trigger_highlight(&QString::from(&format!("__grab__:{path}")));
        }
        other => {
            tracing::debug!(task = other, "unknown jump list task");
        }
    });
}

/// Formats the tray tooltip summary for a single connected phone: battery level,
/// charging status, and optional Wi-Fi / cellular signal bars.
pub(crate) fn format_tray_device_summary(name: &str, b: &nectarlink_core::Battery) -> String {
    let charging = if b.charging { ", charging" } else { "" };
    let mut parts = vec![format!("{name} · {}%{charging}", b.level)];
    if let Some(w) = b.wifi_bars {
        parts.push(tr!("App", "Wi-Fi %1/4", w));
    }
    if let Some(c) = b.cell_bars {
        let label = b.cell_type.as_deref().filter(|s| !s.is_empty()).unwrap_or("Cell");
        parts.push(format!("{label} {c}/4"));
    }
    parts.join(" · ")
}

fn on_tray_event(qt: &CxxQtThread<qobject::AppController>, event: tray::TrayEvent) {
    match event {
        tray::TrayEvent::Open => {
            let _ = qt.queue(|object| object.activate_requested());
        }
        #[cfg(not(target_os = "macos"))]
        tray::TrayEvent::Click(action) => run_tray_click(qt, action),
        #[cfg(target_os = "macos")]
        tray::TrayEvent::LeftClick => run_tray_click(qt, crate::settings::tray_left_click()),
        #[cfg(target_os = "macos")]
        tray::TrayEvent::MiddleClick => run_tray_click(qt, crate::settings::tray_middle_click()),
        tray::TrayEvent::HoverOpen => {
            if crate::settings::tray_hover() == crate::settings::TrayHoverAction::Flyout {
                with_overlays(|object| object.open_media_flyout(true));
            }
        }
        tray::TrayEvent::HoverClose => {
            with_overlays(|object| {
                if *object.media_flyout_open() && *object.media_flyout_hover() {
                    object.media_flyout_hover_left();
                }
            });
        }
        tray::TrayEvent::Wheel(steps) => {
            if crate::settings::tray_wheel() == crate::settings::TrayWheelAction::Volume {
                crate::media::adjust_volume_current(steps);
            }
        }
        tray::TrayEvent::NowPlaying => with_overlays(|object| object.open_media_flyout(false)),
        tray::TrayEvent::FlyoutDismiss => {
            with_overlays(|object| {
                if *object.media_flyout_open() {
                    object.close_media_flyout(true);
                }
            });
        }
        tray::TrayEvent::CommandPalette => open_command_palette(qt),
        tray::TrayEvent::Shelf => with_overlays(|object| object.toggle_shelf()),
        tray::TrayEvent::ShelfDismiss => {
            with_overlays(|object| {
                if *object.shelf_open() {
                    object.shelf_pressed_away();
                }
            });
        }
        #[cfg(windows)]
        tray::TrayEvent::TypeOtp => crate::otp::type_latest(),
        tray::TrayEvent::TakePhoto => crate::continuity_camera::start("photo"),
        tray::TrayEvent::ScanDocument => crate::continuity_camera::start("scan"),
        tray::TrayEvent::OpenLinkOnPhone => crate::links::open_copied_link_on_phone(),
        tray::TrayEvent::ToggleNotificationsPause => toggle_notifications_pause(),
        tray::TrayEvent::ShowIsland => {
            let _ = qt.queue(|object| object.island_show_requested());
        }
        tray::TrayEvent::Quit => {
            let _ = qt.queue(|object| object.quit_asked());
        }
        tray::TrayEvent::FindPhone => {
            let phone = core_host::host().hub.read(|s| {
                s.devices
                    .iter()
                    .find(|d| matches!(d.link, LinkState::Online { .. }))
                    .or(s.devices.first())
                    .map(|d| d.id)
            });
            if let Some(phone) = phone {
                ring_device(phone, true);
            }
        }
        tray::TrayEvent::Resumed => {
            tracing::info!("resumed from sleep; reconnecting");
            crate::pc_battery::wake();
            crate::platform::ble_beacon::wake();
            if let Some(node) = core_host::node() {
                core_host::spawn(async move { node.network_changed().await });
            }
        }
        tray::TrayEvent::AppearanceChanged => super::appearance::appearance_changed(),
        #[cfg(target_os = "macos")]
        tray::TrayEvent::IslandPanel => {
            let _ = qt.queue(|object| object.island_panel_toggled());
        }
        #[cfg(target_os = "macos")]
        tray::TrayEvent::PanelDismiss => {
            let _ = qt.queue(|object| object.island_panel_dismissed());
        }
    }
}

/// Does what a click on the tray icon is set to do (#914). The menu is the
/// tray's own to show, so it never gets here from Windows; elsewhere it does
/// nothing.
fn run_tray_click(qt: &CxxQtThread<qobject::AppController>, action: crate::settings::TrayClickAction) {
    use crate::settings::TrayClickAction;
    match action {
        TrayClickAction::Open => {
            let _ = qt.queue(|object| object.activate_requested());
        }
        TrayClickAction::ToggleWindow => {
            let _ = qt.queue(|object| object.toggle_main_requested());
        }
        TrayClickAction::CommandPalette => open_command_palette(qt),
        TrayClickAction::PageMessages
        | TrayClickAction::PageCalls
        | TrayClickAction::PageNotifications
        | TrayClickAction::PagePhotos
        | TrayClickAction::PageApps
        | TrayClickAction::PageDeck => {
            let page = action.page().unwrap_or("home");
            let _ = qt.queue(move |mut object| {
                object.as_mut().set_current_page(QString::from(page));
                object.activate_requested();
            });
        }
        TrayClickAction::Flyout => with_overlays(|object| object.toggle_media_flyout()),
        TrayClickAction::Shelf => with_overlays(|object| object.toggle_shelf()),
        TrayClickAction::SendFiles => dispatch_jump_task(qt, "send-files".to_owned()),
        TrayClickAction::Mirror => {
            let _ = qt.queue(|mut object| match screen_phone(object.current_device) {
                Some(device) => crate::mirror::start(device),
                // Home says why: no phone connected, or what its screen needs.
                None => {
                    let online = core_host::host()
                        .hub
                        .read(|s| s.devices.iter().any(|d| matches!(d.link, LinkState::Online { .. })));
                    object.as_mut().set_current_page(QString::from("home"));
                    object.as_mut().activate_requested();
                    if !online {
                        object.toast(QString::from(&tr!("App", "No paired phone is connected.")));
                    }
                }
            });
        }
        TrayClickAction::PlayPause => crate::media::toggle_play_pause_current(),
        TrayClickAction::Previous | TrayClickAction::Next => {
            let Some(player) = crate::media::current_player() else { return };
            let now = crate::media_tray::NowPlaying::from_view(&player, None);
            if let Some(media) = crate::media_tray::click_action(Some(&now), action) {
                crate::media::command(now.device, now.player_id, media, None);
            }
        }
        TrayClickAction::PlayerApp => open_player_app(false),
        TrayClickAction::Menu | TrayClickAction::None => {}
    }
}

/// Open the player's app, from a tray icon (#1100): a player on this PC
/// opens or comes to the front; a phone's, or one this PC can't open, shows
/// Now playing, beside the media icon when the click came from there.
fn open_player_app(from_media_tray: bool) {
    use crate::media_tray::{NowPlaying, PlayerApp, player_app};
    let now = crate::media::current_player().map(|player| NowPlaying::from_view(&player, None));
    match player_app(now.as_ref(), crate::media::can_open_app()) {
        PlayerApp::Pc { player_id, title } => {
            let _ = std::thread::Builder::new().name("open-player-app".into()).spawn(move || {
                if !crate::platform::media_sessions::open_app(&player_id, &title) {
                    show_now_playing(from_media_tray);
                }
            });
        }
        PlayerApp::NowPlaying => show_now_playing(from_media_tray),
    }
}

/// Opens Now playing, beside the media icon when `from_media_tray` (Windows).
fn show_now_playing(from_media_tray: bool) {
    with_overlays(move |mut object| {
        #[cfg(windows)]
        {
            if from_media_tray && !*object.media_flyout_open() {
                object.as_mut().rust_mut().media_flyout_from_media_tray = true;
            }
        }
        #[cfg(not(windows))]
        let _ = from_media_tray;
        object.as_mut().open_media_flyout(false);
    });
}

/// Opens the main window with the Command palette, from the tray's menu or a click on it.
fn open_command_palette(qt: &CxxQtThread<qobject::AppController>) {
    crate::command_palette::open();
    let _ = qt.queue(move |mut object| {
        object.as_mut().set_command_palette_open(true);
        object.activate_requested();
    });
}

/// The phone whose screen a tray click shows: the one picked on Home if it's
/// connected and can show it, else the first connected one that can.
fn screen_phone(current_device_idx: i32) -> Option<DeviceId> {
    core_host::host().hub.read(|s| {
        let can_show = |d: &&crate::state::DeviceView| {
            matches!(d.link, LinkState::Online { .. })
                && !matches!(
                    s.matrices.get(&d.id).and_then(|m| m.state("mirroring.view")),
                    Some(FeatureState::Locked { .. } | FeatureState::Unsupported { .. })
                )
        };
        let idx = current_device_idx.max(0) as usize;
        s.devices.get(idx).filter(&can_show).or_else(|| s.devices.iter().find(&can_show)).map(|d| d.id)
    })
}

/// With one phone connected, the tray shows its battery and signal strength.
fn tray_battery(connected: &[&crate::state::DeviceView]) -> Option<String> {
    match connected {
        [one] => one.battery.as_ref().map(|b| format_tray_device_summary(&one.info.name, b)),
        _ => None,
    }
}

/// Queued items still to go (waiting or being sent).
fn waiting_in_queue(s: &crate::state::AppState) -> usize {
    s.send_queue
        .iter()
        .filter(|i| {
            matches!(i.status, nectarlink_core::QueueStatus::Waiting | nectarlink_core::QueueStatus::Sending)
        })
        .count()
}

/// Sets one of this PC's switches for a device, as `setDeviceToggle` does,
/// for another singleton (a prompt's Allow): AppController answers with
/// `deviceToggleFailed` or the next `togglesRevision`.
pub(super) fn set_device_switch(device: &QString, name: &QString, on: bool) {
    if let Some(qt) = controller() {
        write_device_toggle(qt, device, name, on);
    }
}

/// [`qobject::AppController::set_device_toggle`], answering on `qt`.
fn write_device_toggle(qt: CxxQtThread<qobject::AppController>, device: &QString, name: &QString, on: bool) {
    let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) else { return };
    let name_str = String::from(name);
    // Turned off, control and screen sharing stop now, not after the write.
    if name_str == "remote_input" && !on {
        #[cfg(target_os = "linux")]
        crate::pc_mirror::release_screencast_pointer(&id);
        crate::remote::stop_all(id);
    }
    if name_str == "pc_mirror" && !on {
        crate::pc_mirror::stop_screen_for(&id);
    }
    if name_str == nectarlink_core::PC_CAMERA_TOGGLE && !on {
        crate::pc_mirror::stop_camera_for(&id);
    }
    crate::switch_worker::run(move || {
        if let Err(e) = node.set_device_toggle(id, &name_str, on) {
            let reason = describe(&e);
            let _ = qt.queue(move |mut object| {
                object.as_mut().device_toggle_failed(
                    QString::from(&id.to_string()),
                    QString::from(&name_str),
                    QString::from(&reason),
                );
                let revision = object.toggles_revision.wrapping_add(1);
                object.as_mut().set_toggles_revision(revision);
            });
            return;
        }
        #[cfg(windows)]
        if name_str == "remote_input" && !on {
            // Cover steps accepted between the switch moving and the write.
            crate::platform::magnifier::reset_for(id);
        }
        #[cfg(windows)]
        if name_str == nectarlink_core::unlock::TOGGLE {
            qobject::AppController::unlock_toggled(qt.clone(), id, on);
        }
        if name_str == "storage" {
            crate::storage::sync();
        }
        let _ = qt.queue(move |mut object| {
            object.as_mut().device_toggle_written(id, &name_str, on);
        });
    });
}

/// Asks a paired device to ring (or stop), as Find my phone does.
pub(super) fn ring_device(device: DeviceId, on: bool) {
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.ring(device, on).await {
            show_message(describe(&e));
        }
    });
}

impl qobject::AppController {
    pub fn quit_app(self: Pin<&mut Self>) {
        self.quit_asked();
    }

    pub fn quit_now(self: Pin<&mut Self>) {
        request_quit();
    }

    pub fn live_work(&self) -> QString {
        QString::from(&crate::quit::gather_json(super::updater::busy()))
    }

    pub fn has_tray(&self) -> bool {
        crate::quit::has_tray()
    }

    pub fn is_quitting(&self) -> bool {
        is_quit_requested() || super::native::ffi::app_quit_in_progress()
    }

    pub fn set_island_hidden(&self, hidden: bool) {
        if let Some(tray) = self.rust().tray.as_ref() {
            tray.set_island_hidden(hidden);
        }
    }

    pub fn show_island_transfer_menu(&self, x: i32, y: i32) -> QString {
        let items = [Some(tr!("App", "Hide from Island")), Some(tr!("App", "Cancel transfer"))];
        let action = match popup_menu_at("nectarIsland", x, y, &items) {
            Some(0) => "hide",
            Some(1) => "cancel",
            _ => "",
        };
        QString::from(action)
    }

    /// The tray's tooltip alone, for changes to round trips, battery and
    /// proximity that nothing else here shows.
    fn refresh_tray_tooltip(self: Pin<&mut Self>) {
        let (devices, online, battery, waiting_count) = core_host::host().hub.read(|s| {
            let connected: Vec<_> =
                s.devices.iter().filter(|d| matches!(d.link, LinkState::Online { .. })).collect();
            (s.devices.len(), connected.len(), tray_battery(&connected), waiting_in_queue(s))
        });
        self.apply_tray_tooltip(devices, online, battery, waiting_count);
    }

    fn apply_tray_tooltip(
        mut self: Pin<&mut Self>,
        devices: usize,
        online: usize,
        battery: Option<String>,
        waiting_count: usize,
    ) {
        let mut tooltip = match (devices, online) {
            (0, _) => tr!("App", "NectarLink · no devices paired"),
            (_, 0) => tr!("App", "NectarLink · not connected"),
            (_, 1) => battery.map_or_else(
                || tr!("App", "NectarLink · 1 device connected"),
                |b| tr!("App", "NectarLink · %1", b),
            ),
            (_, n) => tr!("App", "NectarLink · %1 devices connected", n),
        };
        if waiting_count > 0 {
            tooltip.push_str(&format!(" · {waiting_count} waiting"));
        }
        let tooltip_changed = self.rust().last_tray_tooltip != tooltip;
        if let Some(tray) = self.rust().tray.as_ref() {
            tray.set_find_phone_enabled(devices > 0);
            if tooltip_changed {
                tray.set_tooltip(&tooltip);
            }
        }
        if tooltip_changed {
            self.as_mut().rust_mut().last_tray_tooltip = tooltip;
        }
    }

    fn refresh(mut self: Pin<&mut Self>) {
        let hub = &core_host::host().hub;
        let current_idx = *self.current_device();
        let (
            status,
            devices,
            online,
            current_is_online,
            caps_version,
            toggles_version,
            battery,
            waiting_count,
        ) = hub.read(|s| {
            let connected: Vec<_> =
                s.devices.iter().filter(|d| matches!(d.link, LinkState::Online { .. })).collect();
            let current_is_online = usize::try_from(current_idx)
                .ok()
                .and_then(|i| s.devices.get(i))
                .is_some_and(|d| matches!(d.link, LinkState::Online { .. }));
            let battery = tray_battery(&connected);
            let waiting_count = waiting_in_queue(s);
            (
                s.core_status(),
                s.devices.len(),
                connected.len(),
                current_is_online,
                s.matrices_version,
                s.toggles_version,
                battery,
                waiting_count,
            )
        });
        let prev_online = self.rust().last_online_count;
        self.as_mut().rust_mut().last_online_count = online;
        let should_reset_current = (online > prev_online
            && (!current_is_online || current_idx < 0 || (current_idx as usize) >= devices))
            || (devices > 0 && (current_idx < 0 || (current_idx as usize) >= devices));
        if should_reset_current {
            self.as_mut().set_current_device(0);
        } else if let Some((id, at)) = self.rust().selected
            && at == current_idx
            && let Some(now) = hub.read(|s| s.devices.iter().position(|d| d.id == id))
            && now as i32 != current_idx
        {
            // The list reordered (a phone paired earlier came back and sorts
            // first): the selection follows its phone, not its row.
            self.as_mut().set_current_device(now as i32);
        }
        self.as_mut().remember_selected();
        // The Shelf sends to the main window's device. It rebuilds on these
        // changes too, maybe before this refresh moved the selection: a moved
        // selection rebuilds it again.
        if *self.current_device() != current_idx {
            super::clipboard_overlays::refresh_shelf_items();
        }
        let (status_text, error) = match &status {
            CoreStatus::Starting => ("starting", String::new()),
            CoreStatus::Ready { device_id, name } => {
                self.as_mut().set_device_name(QString::from(name));
                self.as_mut().set_device_id(QString::from(&device_id.to_string()));
                ("ready", String::new())
            }
            CoreStatus::Failed(message) => ("failed", message.clone()),
        };
        self.as_mut().set_status(QString::from(status_text));
        self.as_mut().set_error(QString::from(&error));
        self.as_mut().set_has_devices(devices > 0);
        // Truncation is fine: QML only compares revisions for equality.
        self.as_mut().set_caps_revision(caps_version as i32);
        self.as_mut().set_phone_toggles_revision(toggles_version as i32);

        self.apply_tray_tooltip(devices, online, battery, waiting_count);
    }

    /// Adds, updates or removes the media tray icon (#911) from what's
    /// playing and its settings.
    #[cfg(any(windows, target_os = "linux"))]
    fn refresh_media_tray(mut self: Pin<&mut Self>) {
        if !crate::settings::media_tray() {
            // Dropping it removes the icon.
            if self.rust().media_tray.is_some() {
                self.as_mut().rust_mut().media_tray = None;
            }
            return;
        }
        let now = crate::media::current_player().map(|player| {
            let phone = if player.device == crate::media::LOCAL_DEVICE {
                None
            } else {
                core_host::host().hub.read(|s| s.name_of(&player.device))
            };
            crate::media_tray::NowPlaying::from_view(&player, phone)
        });
        let view = crate::media_tray::view(
            now.as_ref(),
            crate::settings::media_tray_keep(),
            crate::settings::media_tray_hover() == crate::settings::TrayHoverAction::Flyout,
        );
        if self.rust().media_tray.is_none() {
            let qt = self.qt_thread();
            match platform::media_tray::MediaTray::create(move |event| on_media_tray_event(&qt, event)) {
                Ok(icon) => self.as_mut().rust_mut().media_tray = Some(icon),
                Err(e) => {
                    tracing::debug!(error = %e, "no media tray icon");
                    return;
                }
            }
        }
        if let Some(icon) = self.rust().media_tray.as_ref() {
            icon.show(&view);
        }
    }

    fn refresh_palette(mut self: Pin<&mut Self>) {
        let is_open = crate::command_palette::is_open();
        self.as_mut().set_command_palette_open(is_open);
        self.as_mut().set_command_palette_open_ms(crate::command_palette::last_open_ms());
    }

    pub fn run_clip_suggestion(&self) {
        let action =
            LAST_TOAST_ACTION.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()).take();
        match action {
            Some(ToastAction::UndoQueuedSend { device, item_id }) => {
                if crate::continuity_camera::view().busy {
                    crate::continuity_camera::cancel();
                }
                if let Some(id) = item_id {
                    crate::transfers::cancel_queue_item(&id);
                } else {
                    crate::transfers::cancel_all_queued(Some(device));
                }
                show_message(tr!("App", "Send cancelled"));
            }
            _ => crate::clipboard::run_last_suggestion(),
        }
    }

    pub fn open_link_on(&self, device: &QString, text: &QString) {
        if let Some(id) = super::parse_device(device) {
            crate::links::send_to(id, String::from(text));
        }
    }

    pub fn copied_link(&self) -> QString {
        QString::from(&crate::links::copied_handoff_text().unwrap_or_default())
    }

    pub fn is_handoff_text(&self, text: &QString) -> bool {
        crate::links::is_handoff_text(&String::from(text))
    }

    pub fn open_command_palette(mut self: Pin<&mut Self>) {
        crate::command_palette::open();
        self.as_mut().set_command_palette_open(true);
        self.activate_requested();
    }

    pub fn close_command_palette(self: Pin<&mut Self>) {
        crate::command_palette::close();
        self.set_command_palette_open(false);
    }

    pub fn file_picker_shown(&self, what: &QString, outcome: &QString) {
        crate::transfers::picker_shown(&String::from(what), &String::from(outcome));
    }

    pub fn note_command_palette_shown(self: Pin<&mut Self>) {
        let ms = crate::command_palette::mark_shown();
        self.set_command_palette_open_ms(ms);
    }

    pub fn run_command_palette(mut self: Pin<&mut Self>, id: &QString) {
        let action = crate::command_palette::execute(&String::from(id));
        self.as_mut().set_command_palette_open(false);
        let Some(action) = action else { return };
        use crate::command_palette::PaletteUiAction;
        match action {
            PaletteUiAction::NavigatePage { page, device_index } => {
                if let Some(idx) = device_index {
                    self.as_mut().set_current_device(idx as i32);
                }
                self.as_mut().set_current_page(QString::from(&page));
                self.activate_requested();
            }
            PaletteUiAction::StartChat { device_id, number, name } => {
                if let Ok(dev) = device_id.parse::<DeviceId>() {
                    if let Some(idx) =
                        core_host::host().hub.read(|s| s.devices.iter().position(|d| d.id == dev))
                    {
                        self.as_mut().set_current_device(idx as i32);
                    }
                    crate::messages::open_device(dev);
                    crate::messages::start_chat(dev, number, name);
                }
                self.as_mut().set_current_page(QString::from("messages"));
                self.activate_requested();
            }
            PaletteUiAction::OpenDialer { device_id, number } => {
                if let Ok(dev) = device_id.parse::<DeviceId>() {
                    open_dialer(Some(dev), &number);
                }
            }
            PaletteUiAction::OpenHandoffFilePicker { device_index } => {
                if let Some(idx) = device_index {
                    self.as_mut().set_current_device(idx as i32);
                }
                self.as_mut().set_current_page(QString::from("home"));
                self.as_mut().activate_requested();
                self.handoff_file_picker_requested();
            }
            PaletteUiAction::OpenDoctor => super::diagnostics::run_doctor(),
            PaletteUiAction::OpenWebShare => {
                self.as_mut().activate_requested();
                self.web_share_requested();
            }
            PaletteUiAction::CustomizeHome => {
                self.as_mut().set_current_page(QString::from("home"));
                self.as_mut().activate_requested();
                self.customize_home_requested();
            }
            PaletteUiAction::OpenPairing | PaletteUiAction::OpenWalkthrough => {
                self.as_mut().set_current_page(QString::from("home"));
                self.activate_requested();
            }
        }
    }

    pub fn can_ask_proximity_on_phone(&self, device_id: &QString) -> bool {
        let Ok(device) = String::from(device_id).parse::<DeviceId>() else { return false };
        core_host::node().is_some_and(|node| node.can_ask_proximity_on_phone(device))
    }

    pub fn ask_proximity_on_phone(&self, device_id: &QString) {
        let (Ok(device), Some(node)) = (String::from(device_id).parse::<DeviceId>(), core_host::node())
        else {
            return;
        };
        core_host::spawn(async move {
            if !node.ask_proximity_on_phone(device).await {
                tracing::debug!("couldn't ask the phone to show its proximity settings");
            }
        });
    }

    pub fn set_proximity_calibrating(&self, device_id: &QString) {
        crate::automations::set_calibrating(String::from(device_id).parse::<DeviceId>().ok());
    }

    pub fn toggle_notifications_paused(mut self: Pin<&mut Self>) {
        let paused = !crate::notifications::paused();
        crate::notifications::set_paused(paused);
        crate::settings::remember_popups_paused(paused);
        self.as_mut().set_notifications_paused(paused);
        if let Some(tray) = self.rust().tray.as_ref() {
            tray.set_notifications_paused(paused);
        }
    }

    pub fn sync_now(self: Pin<&mut Self>) {
        if let Some(node) = core_host::node() {
            core_host::spawn(async move { node.refresh().await });
        }
    }

    pub fn unpair(self: Pin<&mut Self>, device: &QString) {
        let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) else { return };
        core_host::spawn(async move {
            match node.unpair(id).await {
                Ok(()) => {
                    super::home_discovery::forget_home_layout(&id.to_string());
                    super::clipboard_overlays::forget_shelf_device(&id.to_string());
                }
                Err(e) => show_message(describe(&e)),
            }
        });
    }

    pub fn set_reconnect(self: Pin<&mut Self>, device: &QString, on: bool) {
        let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) else { return };
        if let Err(e) = node.set_reconnect(id, on) {
            show_message(describe(&e));
        }
    }

    pub fn text_matches(&self, query: &QString, plain: &QString, names: &QString) -> bool {
        crate::search::matches(&String::from(query), &String::from(plain), &String::from(names))
    }

    pub fn feature_state(&self, device: &QString, feature: &QString) -> QMap<QMapPair_QString_QVariant> {
        let feature = String::from(feature);
        let state = super::parse_device(device).and_then(|id| {
            core_host::host().hub.read(|s| s.matrices.get(&id).and_then(|m| m.state(&feature)))
        });
        feature_state_map(state)
    }

    pub fn wifi_networks(&self) -> QString {
        QString::from(
            &serde_json::to_string(&crate::platform::wifi::saved_networks()).unwrap_or_else(|_| "[]".into()),
        )
    }

    pub fn hotspot_network(&self, device: &QString) -> QString {
        let network = super::parse_device(device).and_then(crate::hotspot::network_for);
        QString::from(network.as_deref().unwrap_or(""))
    }

    pub fn set_hotspot_network(&self, device: &QString, network: &QString) {
        if let Some(id) = super::parse_device(device) {
            // Trimmed: it's matched against the networks Windows sees.
            let name = String::from(network).trim().to_owned();
            crate::hotspot::set_network(id, (!name.is_empty()).then_some(name));
        }
    }

    pub fn unlock_set_up(&self, device: &QString) -> bool {
        #[cfg(windows)]
        if let Some(id) = super::parse_device(device) {
            return crate::platform::unlock::is_registered() && crate::platform::unlock::enrolled_with(id);
        }
        let _ = device;
        false
    }

    pub fn unlock_needs_program_files(&self) -> bool {
        #[cfg(windows)]
        let needs = !crate::platform::unlock::installed_in_program_files();
        #[cfg(not(windows))]
        let needs = false;
        needs
    }

    pub fn unlock_unavailable(&self, device: &QString) -> QString {
        let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) else {
            return QString::default();
        };
        QString::from(why_no_unlock(&node, id).unwrap_or_default())
    }

    pub fn set_up_unlock(self: Pin<&mut Self>, device: &QString, password: &QString) {
        #[cfg(windows)]
        if let Some(id) = super::parse_device(device) {
            let password = String::from(password);
            let qt = self.qt_thread();
            let device = device.clone();
            core_host::spawn(async move {
                let result = match crate::platform::unlock::enroll(id, password).await {
                    crate::platform::unlock::Enrolled::Done => "done",
                    crate::platform::unlock::Enrolled::WrongPassword => "wrong_password",
                    crate::platform::unlock::Enrolled::Declined => "declined",
                    crate::platform::unlock::Enrolled::PhoneAway => "phone_away",
                    crate::platform::unlock::Enrolled::PhoneCant => "phone_cant",
                    crate::platform::unlock::Enrolled::NoBiometric => "no_biometric",
                    crate::platform::unlock::Enrolled::Failed => "failed",
                };
                let _ = qt.queue(move |object| object.unlock_result(device, QString::from(result)));
            });
            return;
        }
        // Not on this system (the switch never shows here).
        let _ = password;
        self.unlock_result(device.clone(), QString::from("failed"));
    }

    /// Unlock with phone turned on or off for `id`: the credential provider is
    /// registered with the first phone (one administrator prompt) and removed
    /// with the last. Reads the database: runs on the switches' thread.
    #[cfg(windows)]
    fn unlock_toggled(qt: CxxQtThread<qobject::AppController>, id: DeviceId, on: bool) {
        use crate::platform::unlock;
        let Some(node) = core_host::node() else { return };
        let others_on = node.paired_devices().unwrap_or_default().iter().any(|d| {
            d.id != id
                && node
                    .device_toggles(d.id)
                    .is_ok_and(|t| t.iter().any(|(n, v)| *n == nectarlink_core::unlock::TOGGLE && *v))
        });
        let device = QString::from(&id.to_string());
        let arg = match (on, unlock::is_registered()) {
            (true, false) => unlock::REGISTER_ARG,
            (false, true) if !others_on => unlock::UNREGISTER_ARG,
            _ => return,
        };
        if arg == unlock::REGISTER_ARG && !unlock::installed_in_program_files() {
            // An administrator couldn't help: Windows loads the sign-in part
            // only from Program Files (#783).
            tracing::warn!("unlock with phone: NectarLink isn't installed in Program Files; not asking");
            let _ =
                qt.queue(move |object| object.unlock_result(device, QString::from("needs_program_files")));
            return;
        }
        crate::platform::vcam::run_elevated_for_code(arg, move |code| {
            core_host::refresh_capabilities();
            let ok = code == Some(0);
            if !ok {
                let reason = match code {
                    None => "declined, or still running after a minute",
                    Some(code) => {
                        unlock::SetupFailure::from_exit_code(code).map_or("no reason given", |f| f.reason())
                    }
                };
                tracing::warn!(arg, ?code, reason, "unlock with phone: the administrator step failed");
            }
            if on {
                let result = if ok { "registered" } else { "register_failed" };
                let _ = qt.queue(move |object| object.unlock_result(device, QString::from(result)));
            }
        });
    }

    pub fn device_toggles(&self, device: &QString) -> QList<QVariant> {
        let mut list = QList::default();
        let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) else { return list };
        let unlock_supported = why_no_unlock(&node, id).is_none();
        for (name, on) in node.device_toggles(id).unwrap_or_default() {
            // Clipboard receive is controlled from the phone (#453).
            if name == "clipboard_receive" || (name == nectarlink_core::unlock::TOGGLE && !unlock_supported) {
                continue;
            }
            let mut item = QHash::<QHashPair_QString_QVariant>::default();
            item.insert(QString::from("name"), QVariant::from(&QString::from(name)));
            item.insert(QString::from("on"), QVariant::from(&on));
            list.append(QVariant::from(&item));
        }
        list
    }

    pub fn peer_permissions(&self, device: &QString) -> QString {
        let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) else {
            return QString::from("{}");
        };
        let Ok(p) = node.peer_permissions(id) else { return QString::from("{}") };
        QString::from(&peer_permissions_json(&p).to_string())
    }

    pub fn peer_takes_pointer(&self, device: &QString) -> bool {
        let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) else {
            return false;
        };
        node.peer_offers(id, nectarlink_core::MIRROR_POINTER)
    }

    pub fn accessibility_granted(&self) -> bool {
        crate::remote::input_permission_ready()
    }

    pub fn open_accessibility_settings(&self) {
        #[cfg(target_os = "macos")]
        crate::platform::open_accessibility_settings();
    }

    pub fn section_statuses(&self, devices: &QString, rows: &QString) -> QMap<QMapPair_QString_QVariant> {
        use crate::section_status;
        use std::collections::HashMap;
        let devices = section_status::parse_devices(&String::from(devices));
        let rows = section_status::parse_rows(&String::from(rows));
        let ids: HashMap<String, DeviceId> =
            devices.iter().filter_map(|d| Some((d.id.clone(), d.id.parse::<DeviceId>().ok()?))).collect();
        // The matrices copied out once, so the switches are read without the hub held.
        let matrices: HashMap<DeviceId, _> = core_host::host()
            .hub
            .read(|s| ids.values().filter_map(|id| Some((*id, s.matrices.get(id)?.clone()))).collect());
        let node = core_host::node();
        let mut switches: HashMap<DeviceId, Vec<(&'static str, bool)>> = HashMap::new();
        let mut map = QMap::<QMapPair_QString_QVariant>::default();
        for (section, rows) in &rows {
            let status = section_status::section_status(
                rows,
                &devices,
                |device, feature| matrices.get(ids.get(device)?)?.state(feature),
                |device, toggle| {
                    let (Some(id), Some(node)) = (ids.get(device), node.as_ref()) else { return false };
                    // As device_toggles lists them: unlock only where it can work.
                    if toggle == nectarlink_core::unlock::TOGGLE && why_no_unlock(node, *id).is_some() {
                        return false;
                    }
                    let list =
                        switches.entry(*id).or_insert_with(|| node.device_toggles(*id).unwrap_or_default());
                    list.iter().any(|(name, on)| *name == toggle && *on)
                },
            );
            map.insert(QString::from(section.as_str()), QVariant::from(&QString::from(status.as_str())));
        }
        map
    }

    pub fn missing_permissions(&self, devices: &QString) -> i32 {
        let Some(node) = core_host::node() else { return 0 };
        let devices = crate::section_status::parse_devices(&String::from(devices));
        let missing = crate::section_status::missing_permissions(&devices, |device| {
            device
                .parse::<DeviceId>()
                .ok()
                .and_then(|id| node.peer_permissions(id).ok())
                .map(|p| p.permissions.iter().map(|(_, allowed)| *allowed).collect())
                .unwrap_or_default()
        });
        i32::try_from(missing).unwrap_or(i32::MAX)
    }

    pub fn ask_peer(&self, device: &QString, what: &QString) {
        let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) else { return };
        let what = String::from(what);
        core_host::spawn(async move {
            if let Err(e) = node.ask_peer(id, &what).await {
                show_message(describe(&e));
            }
        });
    }

    /// Returns at once: the switch has already moved. The database write and
    /// what follows it run on the switches' thread, in order; the revision
    /// moves when it's written, or `deviceToggleFailed` says why it wasn't.
    pub fn set_device_toggle(self: Pin<&mut Self>, device: &QString, name: &QString, on: bool) {
        write_device_toggle(self.qt_thread(), device, name, on);
    }

    /// The rest of a device's switch once it's written, on the GUI thread.
    fn device_toggle_written(mut self: Pin<&mut Self>, id: DeviceId, name: &str, on: bool) {
        if name == "remote_input" {
            core_host::host().hub.update(|s| {
                if s.remote_prompt == Some(id) {
                    s.remote_prompt = None;
                    Changes::REMOTE
                } else {
                    Changes::NONE
                }
            });
            core_host::refresh_capabilities();
        }
        if name == "pc_mirror" || name == nectarlink_core::PC_CAMERA_TOGGLE {
            let camera = name == nectarlink_core::PC_CAMERA_TOGGLE;
            core_host::host().hub.update(|s| {
                if s.pc_mirror_prompt.as_ref().is_some_and(|(d, o)| *d == id && o.camera == camera) {
                    s.pc_mirror_prompt = None;
                    Changes::REMOTE
                } else {
                    Changes::NONE
                }
            });
            core_host::refresh_capabilities();
        }
        if name == "media" && !on && crate::pc_audio_stream::is_enabled() {
            let streaming_to = crate::pc_audio_stream::target();
            if streaming_to.is_none_or(|phone| phone == id) {
                crate::deck::play_on_phone(None);
            }
        }
        let revision = self.toggles_revision.wrapping_add(1);
        self.as_mut().set_toggles_revision(revision);
    }

    pub fn phone_toggles(&self, device: &QString) -> QString {
        let Some(id) = super::parse_device(device) else { return QString::default() };
        let json = core_host::host()
            .hub
            .read(|s| s.toggles.get(&id).and_then(|t| serde_json::to_string(t).ok()))
            .unwrap_or_default();
        QString::from(&json)
    }

    pub fn set_phone_toggle(self: Pin<&mut Self>, device: &QString, id: &QString, value: &QString) {
        let (Some(device), Some(node)) = (super::parse_device(device), core_host::node()) else { return };
        let id = String::from(id);
        let raw = String::from(value);
        let parsed = match id.as_str() {
            "dnd" | "flashlight" | "wifi" | "bluetooth" | "location" | "hotspot" | "pc_active" => {
                Some(PhoneToggleValue::Bool(raw == "true"))
            }
            "volume" | "brightness" => raw.parse::<u8>().ok().map(|v| PhoneToggleValue::Level(v.min(100))),
            "ringer" => Some(PhoneToggleValue::Mode(raw)),
            _ => None,
        };
        let Some(val) = parsed else { return };
        // Optimistically update local state so buttons and sliders don't snap back while the RPC runs.
        core_host::host().hub.update(|s| {
            let Some(t) = s.toggles.get(&device).cloned() else { return Changes::NONE };
            let mut next = t;
            match (id.as_str(), &val) {
                ("dnd", PhoneToggleValue::Bool(on)) => next.dnd = *on,
                ("flashlight", PhoneToggleValue::Bool(on)) => next.flashlight = Some(*on),
                ("wifi", PhoneToggleValue::Bool(on)) => next.wifi = *on,
                ("bluetooth", PhoneToggleValue::Bool(on)) => next.bluetooth = *on,
                ("location", PhoneToggleValue::Bool(on)) => next.location = Some(*on),
                ("volume", PhoneToggleValue::Level(v)) => next.volume = *v,
                ("brightness", PhoneToggleValue::Level(v)) => next.brightness = *v,
                ("ringer", PhoneToggleValue::Mode(m)) => next.ringer.clone_from(m),
                _ => {}
            }
            s.set_toggles(device, Some(next))
        });
        let hotspot_on = id == "hotspot" && val == PhoneToggleValue::Bool(true);
        let qt = self.qt_thread();
        let failed_id = id.clone();
        core_host::spawn(async move {
            match node.set_phone_toggle(device, id, val).await {
                // The phone's hotspot is on: join it, when a network is set for it.
                Ok(()) if hotspot_on => crate::hotspot::hotspot_turned_on(device),
                Ok(()) => {}
                Err(e) => {
                    let latest = node.phone_toggles(device);
                    core_host::host().hub.update(|s| s.set_toggles(device, latest));
                    show_message(describe(&e));
                    let _ = qt.queue(move |mut object| {
                        object.as_mut().phone_toggle_failed(
                            QString::from(&device.to_string()),
                            QString::from(&failed_id),
                        );
                    });
                }
            }
        });
    }

    pub fn open_phone_storage(&self, device: &QString) {
        let Some(id) = super::parse_device(device) else { return };
        if let Err(e) = crate::storage::open_in_explorer(id) {
            show_message(e);
        }
    }

    pub fn trim_working_set(&self) {
        super::home_discovery::release_home_summary();
        crate::webcam::release_idle_resources();
        crate::photos::release_idle_resources();
        crate::messages::release_idle_resources();
        crate::calls::release_idle_resources();
        super::native::ffi::trim_memory_caches();
    }

    pub fn copy_text(&self, text: &QString) {
        let s = String::from(text);
        if s.is_empty() {
            return;
        }
        match crate::platform::clipboard::write(&s) {
            Ok(()) => show_message(tr!("App", "Copied to clipboard.")),
            Err(_) => show_message(tr!("App", "Could not copy to the clipboard.")),
        }
    }

    pub fn set_dock_visible(&self, visible: bool) {
        #[cfg(target_os = "macos")]
        crate::bridge::native::ffi::mac_set_dock_visible(visible);
        #[cfg(not(target_os = "macos"))]
        let _ = visible;
    }

    pub fn open_guide_doc(mut self: Pin<&mut Self>, doc_name: &QString) {
        let key = String::from(doc_name);
        let (title, body) = load_guide_doc_content(&key);
        self.as_mut().set_guide_doc_title(QString::from(&title));
        self.as_mut().set_guide_doc_body(QString::from(&body));
        self.as_mut().set_guide_doc_open(true);
    }

    pub fn close_guide_doc(mut self: Pin<&mut Self>) {
        self.as_mut().set_guide_doc_open(false);
    }

    pub fn look_under_island(&self, x: i32, y: i32, width: i32, height: i32) {
        let qt = self.qt_thread();
        crate::platform::island_aware::cover_in_background((x, y, width, height), move |cover| {
            let _ = qt.queue(move |object| object.island_cover_found(cover));
        });
    }

    pub fn pointer_inside(&self, x: i32, y: i32, width: i32, height: i32) -> bool {
        crate::platform::island_aware::cursor().is_some_and(|(px, py)| {
            px >= x && py >= y && px < x.saturating_add(width) && py < y.saturating_add(height)
        })
    }

    pub fn island_aware(&self) -> bool {
        cfg!(windows)
    }

    pub fn set_island_takes_alerts(&self, on: bool) {
        crate::notifications::set_island_takes_alerts(on);
    }

    pub fn set_menu_bar_live(
        &self,
        kind: &QString,
        caller: &QString,
        seconds: i32,
        percent: i32,
        failed: bool,
        tooltip: &QString,
    ) {
        #[cfg(target_os = "macos")]
        {
            use crate::menu_bar_island::{Live, look};
            let live = Live::from_parts(&String::from(kind), &String::from(caller), seconds, percent, failed);
            platform::tray::show_live(&look(&live), &String::from(tooltip));
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (kind, caller, seconds, percent, failed, tooltip);
    }

    pub fn menu_bar_panel_position(&self, width: i32, height: i32) -> QMap<QMapPair_QString_QVariant> {
        // Only filled in on a Mac.
        #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
        let mut map = QMap::<QMapPair_QString_QVariant>::default();
        #[cfg(target_os = "macos")]
        if width > 0
            && height > 0
            && let Some(info) = platform::tray::tray_anchor()
        {
            // The item's place is in points; QML's pixels are points over Qt's own scale.
            let scale = super::clipboard_overlays::qt_scale_factor();
            let points = (f64::from(width) * scale).round() as i32;
            let (x, y) = crate::menu_bar_island::panel_position(
                info.anchor,
                info.monitor,
                info.work,
                points,
                crate::menu_bar_island::PANEL_GAP,
            );
            let logical = |v: i32| (f64::from(v) / scale).round() as i32;
            map.insert(QString::from("x"), QVariant::from(&logical(x)));
            map.insert(QString::from("y"), QVariant::from(&logical(y)));
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (width, height);
        map
    }

    pub fn menu_bar_item_shown(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            platform::tray::item_in_sight()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    pub fn set_menu_bar_panel_shown(&self, shown: bool) {
        #[cfg(target_os = "macos")]
        platform::tray::set_panel_shown(shown);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = shown;
            // Only the Mac's menu bar item sends these; QML listens for them
            // everywhere, so they stay declared on other systems too.
            let _ = (Self::island_panel_toggled, Self::island_panel_dismissed);
        }
    }

    pub fn work_area(&self) -> cxx_qt_lib::QMap<cxx_qt_lib::QMapPair_QString_QVariant> {
        let mut map = cxx_qt_lib::QMap::<cxx_qt_lib::QMapPair_QString_QVariant>::default();
        if let Some((x, y, w, h)) = crate::platform::work_area() {
            for (key, value) in [("x", x), ("y", y), ("width", w), ("height", h)] {
                map.insert(QString::from(key), cxx_qt_lib::QVariant::from(&value));
            }
        }
        map
    }

    pub fn trigger_highlight(mut self: Pin<&mut Self>, target: &QString) {
        // "__"-prefixed targets are internal test commands (window size, screenshots). In a
        // release build nothing may reach them, e.g. through `--task show-me:__grab__:...`.
        if !cfg!(debug_assertions) && String::from(target).starts_with("__") {
            return;
        }
        self.as_mut().set_highlight_target(target.clone());
    }

    pub fn clear_highlight(mut self: Pin<&mut Self>) {
        self.as_mut().set_highlight_target(QString::default());
    }
}

/// The guide's Markdown from the repository, in debug builds only, so a
/// change shows without a rebuild. Releases don't ship these files: any
/// found beside the app or in the folder it started from could be anyone's,
/// so they use the built-in text.
fn find_guide_file_on_disk(file_stem: &str) -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let safe: String = file_stem
        .trim()
        .trim_end_matches(".md")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if safe.is_empty() {
        return None;
    }
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent()?.parent()?;
    let text =
        std::fs::read_to_string(repo_root.join("docs").join("guide").join(format!("{safe}.md"))).ok()?;
    (!text.trim().is_empty()).then_some(text)
}

fn load_guide_doc_content(raw_key: &str) -> (String, String) {
    let key = raw_key.trim().trim_end_matches(".md").to_ascii_lowercase();
    let top_level_title = match key.as_str() {
        "overview" => Some(tr!("Guide", "NectarLink overview")),
        "setup" => Some(tr!("Guide", "Install and first-time setup")),
        "features" => Some(tr!("Guide", "Features reference")),
        "permissions" => Some(tr!("Guide", "Android permissions and why each is optional")),
        "elevated" => Some(tr!("Guide", "Elevated and Assist modes")),
        "troubleshooting" => Some(tr!("Guide", "Troubleshooting and Connection Doctor")),
        "privacy" => Some(tr!("Guide", "Privacy and security")),
        _ => None,
    };
    if let Some(title) = top_level_title
        && let Some(disk_md) = find_guide_file_on_disk(&key)
    {
        return (title, disk_md);
    }

    let (title, body) = match key.as_str() {
        "overview" => (
            tr!("Guide", "NectarLink overview"),
            tr!(
                "Guide",
                "NectarLink links your Android phone and your PC directly on your local network or over a USB cable.\n\n\
             How it works\n\
             - Devices discover each other over local Wi-Fi (mDNS) or USB (ADB reverse tunnel) and connect over QUIC (TLS 1.3).\n\
             - Every connection is mutually authenticated using Ed25519 device keys generated on each device.\n\
             - There is no user account, no cloud database, and no telemetry.\n\n\
             Capability tiers on Android\n\
             - Standard mode: Works right after installation with standard Android permissions.\n\
             - Elevated mode (optional): Uses Wireless debugging (set up once in the phone app) or root for phone apps in their own windows, mirroring without the screen capture prompt, and more phone controls.\n\
             - Assist mode (optional): Uses the Android Accessibility service only when you enable Remote input so your PC mouse and keyboard can control the phone."
            ),
        ),
        "setup" => (
            tr!("Guide", "Install and first-time setup"),
            tr!(
                "Guide",
                "1. Install NectarLink on your PC (Windows, Mac or Linux) and your Android phone (Android 8.0 or newer).\n\
             2. Connect both devices to the same Wi-Fi network, or plug your phone into your PC with a USB cable.\n\
             3. Open the Pair step in the setup walkthrough, or click + (Pair a new device) at the bottom of the left rail.\n\
             4. Scan the QR code from the NectarLink Android app, or select your phone from the nearby devices list and confirm that the 6-digit code matches on both screens.\n\
             5. Choose which features to share for that phone and grant only the Android permissions you want to use."
            ),
        ),
        "permissions" => (
            tr!("Guide", "Android permissions and why each is optional"),
            tr!(
                "Guide",
                "NectarLink never asks for every permission up front. Each feature works independently:\n\n\
             - Notification Access: Required only if you want phone notifications, inline replies, and notification-backed chat threads on your PC.\n\
             - SMS and Contacts: Required only if you want to read and send SMS/MMS messages or look up contact names on your PC.\n\
             - Phone and Call Log: Required only if you want incoming call alerts, call history, or dialing from your PC.\n\
             - Media and Photos: Required only if you want the Photos gallery, Shelf latest photo, or folder sync.\n\
             - Camera and Microphone: Required only while streaming your phone as a webcam, taking a Continuity Camera shot, or recording a voice note."
            ),
        ),
        "elevated" => (
            tr!("Guide", "Elevated and Assist modes"),
            tr!(
                "Guide",
                "Most NectarLink features work in Standard mode with regular Android permissions. Two optional modes unlock deeper system integration:\n\n\
             Elevated mode (Wireless debugging or root)\n\
             - Captures the phone screen without showing the Android cast confirmation prompt every time.\n\
             - Streams individual phone apps in separate desktop windows (virtual displays).\n\
             - Controls additional system quick toggles.\n\n\
             Assist mode (Android Accessibility Service)\n\
             - Injects mouse clicks, scrolling, and touch gestures when you control your phone from your PC.\n\
             - NectarLink never reads screen text or logs keystrokes through the Accessibility service."
            ),
        ),
        "troubleshooting" => (
            tr!("Guide", "Troubleshooting and Connection Doctor"),
            tr!(
                "Guide",
                "If your phone and PC do not see each other:\n\n\
             1. Open Connection Doctor from Settings › Connection or the Command Palette.\n\
             2. Check that your Wi-Fi network profile in Windows is set to Private rather than Public, or click Fix in Connection Doctor to allow NectarLink through Windows Firewall.\n\
             3. Verify that both devices are on the same subnet and that guest Wi-Fi client isolation is turned off on your router.\n\
             4. You can also connect over a USB cable with USB debugging enabled; NectarLink automatically sets up a local tunnel."
            ),
        ),
        "privacy" => (
            tr!("Guide", "Privacy and security"),
            tr!(
                "Guide",
                "Local by default\n\
             Your phone and PC talk directly over your local network or USB cable. When Connect over mobile data is on, encrypted traffic can use a relay when away from home. Automatic update checks contact GitHub Releases and can be turned off in Settings › Updates › Check for updates.\n\n\
             End-to-end encrypted\n\
             Every connection uses QUIC with TLS 1.3 and Ed25519 device certificates verified during pairing. Device keys are protected by Windows DPAPI and the Android Keystore.\n\n\
             Per-device sharing controls\n\
             Sensitive capabilities such as Share PC folders, Remote input, and Reverse PC screen mirroring are turned off by default for each paired device until you turn them on."
            ),
        ),
        "notifications" => (
            tr!("Guide", "Notifications"),
            tr!(
                "Guide",
                "What it does\n\
             Mirrors your phone notifications to the Home feed and Windows notification pop-ups. You can reply inline to messages, click action buttons, dismiss individual notifications or groups, and undo a recent dismissal.\n\n\
             Where to find it\n\
             - Home › Notifications.\n\
             - Settings › Notifications for per-app rules (Show, No pop-ups, or Hide) and Do Not Disturb sync.\n\
             - Settings › Clipboard › Copy one-time codes.\n\n\
             What it needs\n\
             - Notification Access permission enabled for NectarLink on your Android phone.\n\
             - The per-device Notifications toggle enabled on your PC."
            ),
        ),
        "messages" => (
            tr!("Guide", "Messages"),
            tr!(
                "Guide",
                "What it does\n\
             Lets you read and send SMS and MMS conversations, plus reply to notification-backed chat threads from messaging apps such as WhatsApp, Signal, and Telegram.\n\n\
             Where to find it\n\
             - Left navigation rail › Messages.\n\
             - Command Palette (Ctrl+K) › type Text followed by a contact name.\n\n\
             What it needs\n\
             - SMS and Contacts permissions on your phone for SMS/MMS threads.\n\
             - Notification Access on your phone for messaging app conversations."
            ),
        ),
        "calls" => (
            tr!("Guide", "Calls"),
            tr!(
                "Guide",
                "What it does\n\
             Shows incoming and active phone calls on your PC with Answer, Decline, and Reject with SMS actions, plus browsable call history, contacts, and a dialpad.\n\n\
             Where to find it\n\
             - Left navigation rail › Calls.\n\
             - Incoming call banner on Home and Nectar Island.\n\n\
             What it needs\n\
             - Phone, Call Log, and Contacts permissions on your Android phone.\n\
             - Call audio stays on your phone (or a headset paired to your phone); Elevated mode on Android 12+ unlocks mute, speakerphone, hold, and keypad controls."
            ),
        ),
        "clipboard" => (
            tr!("Guide", "Clipboard"),
            tr!(
                "Guide",
                "What it does\n\
             Shares copied text, rich HTML/RTF text, images, and small copied file sets between your PC and phone. Keeps an encrypted local history of up to 50 items with pinning and smart context chips for links, phone numbers, addresses, and tracking codes.\n\n\
             Where to find it\n\
             - Home › Send clipboard.\n\
             - Settings › Clipboard › Sync clipboard.\n\n\
             What it needs\n\
             - Automatic PC-to-phone clipboard send works whenever your phone is connected.\n\
             - Background phone-to-PC clipboard sync on Android 10+ uses notifications, the NectarLink quick tile, or Elevated mode."
            ),
        ),
        "transfers" => (
            tr!("Guide", "Send files"),
            tr!(
                "Guide",
                "What it does\n\
             Sends files, folders, links, and text between your phone and PC at local network speed. If your phone is offline when you send, NectarLink places the item in the Waiting to send queue and delivers it automatically as soon as your phone reconnects.\n\n\
             Where to find it\n\
             - Home › Send files button, drag-and-drop anywhere on the window, Waiting to send card, and Transfers list.\n\
             - Windows File Explorer › right-click › Send to.\n\n\
             What it needs\n\
             - Paired phone and the per-device Files toggle enabled."
            ),
        ),
        "photos" => (
            tr!("Guide", "Photos"),
            tr!(
                "Guide",
                "What it does\n\
             Browses recent photos, camera shots, and screenshots on your phone without copying your entire library first. You can view full-resolution images, copy them to the clipboard, save them to disk, or drag them directly into other Windows apps.\n\n\
             Where to find it\n\
             - Left navigation rail › Photos.\n\
             - Shelf › Latest photo and screenshot.\n\n\
             What it needs\n\
             - Photos and Media permission granted on your Android phone."
            ),
        ),
        "mirroring" => (
            tr!("Guide", "Screen mirroring"),
            tr!(
                "Guide",
                "What it does\n\
             Streams your phone screen into a low-latency desktop window with hardware-accelerated decoding, or opens individual Android apps in their own windows on your PC.\n\n\
             Where to find it\n\
             - Left navigation rail › Apps.\n\
             - Home › Mirror screen quick action.\n\n\
             What it needs\n\
             - Standard mode mirrors the full phone screen after you tap Start now on Android's screen capture prompt.\n\
             - Elevated mode (Wireless debugging or root) skips the prompt and unlocks individual app windows.\n\
             - Assist mode or Elevated mode lets you click, scroll, and type inside the mirrored window."
            ),
        ),
        "pc-mirror" => (
            tr!("Guide", "Share PC screen"),
            tr!(
                "Guide",
                "What it does\n\
             Streams your PC's screen to your phone so you can view your desktop from across the room and use your phone as a trackpad or laser pointer.\n\n\
             Where to find it\n\
             - Started from the NectarLink app on your phone.\n\
             - Settings › Screen › Share PC screen to phone.\n\n\
             What it needs\n\
             - The per-device Share PC screen to phone switch on your PC, or one-time approval when your phone requests to view your screen."
            ),
        ),
        "webcam" => (
            tr!("Guide", "Phone as webcam"),
            tr!(
                "Guide",
                "What it does\n\
             Streams your phone camera into the NectarLink Virtual Camera on Windows so Zoom, Teams, Meet, Discord, and OBS can use your phone's rear or front camera at up to 4K.\n\n\
             Where to find it\n\
             - Home › Phone as webcam.\n\
             - Settings › Camera › Start webcam.\n\n\
             What it needs\n\
             - Camera permission on your phone.\n\
             - For other apps to see it: Virtual camera add-on in Settings › Camera."
            ),
        ),
        "continuity-camera" => (
            tr!("Guide", "Continuity camera"),
            tr!(
                "Guide",
                "What it does\n\
             Triggers your phone camera from any Windows app to snap a photo or scan a document, then copies the result to the Windows clipboard and pastes it into the active window.\n\n\
             Where to find it\n\
             - Home › Continuity Camera.\n\n\
             What it needs\n\
             - Camera permission on your phone."
            ),
        ),
        "speaker" => (
            tr!("Guide", "Phone as speaker"),
            tr!(
                "Guide",
                "What it does\n\
             Streams your PC system audio to your connected phone in real time over the encrypted connection so you can listen through your phone speakers or headphones.\n\n\
             Where to find it\n\
             - Home › Phone as speaker.\n\
             - Settings › Sound and media › Stream PC audio to phone.\n\n\
             What it needs\n\
             - Paired phone connected over local Wi-Fi or USB."
            ),
        ),
        "recordings" => (
            tr!("Guide", "Voice recorder"),
            tr!(
                "Guide",
                "What it does\n\
             Receives voice notes recorded on your phone and saves them to your PC in your chosen audio format (M4A, MP3, WAV, or FLAC).\n\n\
             Where to find it\n\
             - On your phone: Home › Record.\n\
             - Settings › Files › Voice recordings.\n\n\
             What it needs\n\
             - Microphone permission on your phone when recording a voice note."
            ),
        ),
        "deck" => (
            tr!("Guide", "Deck"),
            tr!(
                "Guide",
                "What it does\n\
             Syncs media playback between your phone and PC, switches Windows audio output and microphone devices, and turns your phone into a customizable grid of shortcut tiles, macros, and volume sliders.\n\n\
             Where to find it\n\
             - Left navigation rail › Deck.\n\n\
             What it needs\n\
             - Paired phone over any active connection."
            ),
        ),
        "remote-input" => (
            tr!("Guide", "Remote input"),
            tr!(
                "Guide",
                "What it does\n\
             Lets your phone act as a wireless trackpad, keyboard, presentation clicker, and on-screen laser pointer for your PC.\n\n\
             Where to find it\n\
             - On your phone: Home › Control PC.\n\
             - Settings › Control › Remote mouse, keyboard & Deck.\n\n\
             What it needs\n\
             - The per-device Remote mouse, keyboard & Deck switch on your PC (or approved from the one-time prompt when your phone requests control)."
            ),
        ),
        "type-on-phone" => (
            tr!("Guide", "Type on phone"),
            tr!(
                "Guide",
                "What it does\n\
             Forwards keystrokes and pasted text from your PC keyboard directly to your phone without needing to mirror the phone screen.\n\n\
             Where to find it\n\
             - Home › Type on phone.\n\
             - Command Palette › Type on phone with PC keyboard.\n\n\
             What it needs\n\
             - Assist mode (Accessibility service) or Elevated mode on your phone."
            ),
        ),
        "phone-controls" => (
            tr!("Guide", "Phone controls"),
            tr!(
                "Guide",
                "What it does\n\
             Controls your phone's Do Not Disturb mode, ringer mode (Sound, Vibrate, Silent), flashlight, media volume, screen brightness, Wi-Fi, Bluetooth, and Find My Phone ring from your PC.\n\n\
             Where to find it\n\
             - Home › Phone controls and Find phone.\n\
             - Command Palette.\n\n\
             What it needs\n\
             - Volume, flashlight, and Find My Phone work in Standard mode; Do Not Disturb requires Notification Policy access; Wi-Fi and Bluetooth toggles use Elevated mode on newer Android versions."
            ),
        ),
        "shelf" => (
            tr!("Guide", "Shelf"),
            tr!(
                "Guide",
                "What it does\n\
             Clipboard history, photos and files. On Windows, you can open the Shelf from the left or right screen edge.\n\n\
             Where to find it\n\
             - Command Palette › Open Shelf.\n\
             - Settings › Clipboard › Shelf.\n\n\
             What it needs\n\
             - Paired phone; Photos permission on your phone for the latest photo and screenshot tiles."
            ),
        ),
        "nectar-island" => (
            tr!("Guide", "Nectar Island"),
            tr!(
                "Guide",
                "What it does\n\
             Displays a compact pill at the top center of your primary monitor for incoming calls, live file transfer progress, media playback, and optional notification previews.\n\n\
             Where to find it\n\
             - Settings › General › Nectar Island.\n\n\
             What it needs\n\
             - Turn on Nectar Island in Settings › General and pick which events should appear."
            ),
        ),
        "timeline" => (
            tr!("Guide", "Timeline"),
            tr!(
                "Guide",
                "What it does\n\
             Provides a unified, searchable chronological feed of files, photos, clipboard items, calls, messages, and voice recordings shared between your phone and PC.\n\n\
             Where to find it\n\
             - Top bar › Timeline.\n\
             - Home › Timeline.\n\n\
             What it needs\n\
             - Works automatically for all paired devices; retention period can be adjusted in Settings › Storage and privacy."
            ),
        ),
        "command-palette" => (
            tr!("Guide", "Command palette"),
            tr!(
                "Guide",
                "What it does\n\
             Opens a keyboard-first search bar over actions, contacts, message threads, mirrorable apps, phone quick toggles, clipboard history, and navigation pages.\n\n\
             Where to find it\n\
             - Ctrl+K.\n\
             - Commands in the top bar.\n\n\
             What it needs\n\
             - Works at any time with zero background memory cost when closed."
            ),
        ),
        "handoff" => (
            tr!("Guide", "Handoff"),
            tr!(
                "Guide",
                "What it does\n\
             Sends web links, video links with their current playback timestamp, map coordinates or street addresses, and documents to your phone so they open immediately in the right app.\n\n\
             Where to find it\n\
             - Command Palette › Open copied link on phone and Hand off document to phone.\n\n\
             What it needs\n\
             - Paired phone; works online or queues automatically when your phone is offline."
            ),
        ),
        "wol" => (
            tr!("Guide", "Wake PC"),
            tr!(
                "Guide",
                "What it does\n\
             Lets your paired phone wake this PC from sleep or soft power-off over your local network using a Wake-on-LAN packet.\n\n\
             Where to find it\n\
             - Settings › Lock, unlock and wake › Wake from your phone.\n\
             - On your phone: Home › Wake, shown while the PC is offline.\n\n\
             What it needs\n\
             - A network adapter with Wake-on-LAN enabled in Windows Device Manager and BIOS/UEFI (wired Ethernet is most reliable)."
            ),
        ),
        "folder-sync" => (
            tr!("Guide", "Share PC folders"),
            tr!(
                "Guide",
                "What it does\n\
             Keeps selected folders on your phone (such as DCIM/Camera or Download) and folders on your PC in sync in one-way or two-way mode, and lets your phone browse shared PC folders.\n\n\
             Where to find it\n\
             - Settings › Files › Synced folders.\n\
             - Settings › Files › Your PC in your pocket.\n\n\
             What it needs\n\
             - Files and media access on your phone and at least one folder sync rule configured in Settings."
            ),
        ),
        "automations" => (
            tr!("Guide", "Automations"),
            tr!(
                "Guide",
                "What it does\n\
             Runs automatic trigger-action rules such as locking your PC when your phone disconnects, pausing media when a call arrives, or running a command when your phone connects.\n\n\
             Where to find it\n\
             - Settings › Shortcuts and rules › Trigger-action rules.\n\n\
             What it needs\n\
             - Add and turn on one or more rules there."
            ),
        ),
        "localsend" => (
            tr!("Guide", "LocalSend"),
            tr!(
                "Guide",
                "What it does\n\
             Discovers and exchanges files with nearby devices running LocalSend v2 on your local network without requiring pairing.\n\n\
             Where to find it\n\
             - Home › LocalSend nearby, while LocalSend is on.\n\
             - Settings › Files › LocalSend on local network.\n\n\
             What it needs\n\
             - LocalSend on local network turned on in Settings › Files, and both devices on the same local network."
            ),
        ),
        "local-api" => (
            tr!("Guide", "Local HTTP API"),
            tr!(
                "Guide",
                "What it does\n\
             Exposes an opt-in localhost HTTP/JSON and Server-Sent Events API on 127.0.0.1 (default port 53320) protected by a bearer token so scripts, CLI tools, and Stream Deck plugins can trigger NectarLink actions.\n\n\
             Where to find it\n\
             - Settings › Connection › Local automation API.\n\n\
             What it needs\n\
             - Turn on Local automation API in Settings › Connection and read the bearer token from api-token.json."
            ),
        ),
        "doctor" => (
            tr!("Guide", "Connection Doctor"),
            tr!(
                "Guide",
                "What it does\n\
             Inspects Windows Firewall rules, network profile type (Private vs Public), UDP discovery sockets, and paired phone reachability, and offers one-click fixes.\n\n\
             Where to find it\n\
             - Settings › Connection › Connection Doctor.\n\
             - Command Palette › Connection Doctor.\n\n\
             What it needs\n\
             - Always available on your PC."
            ),
        ),
        _ => (
            tr!("Guide", "Features guide"),
            tr!(
                "Guide",
                "Select any feature card in the Features guide to inspect its live status, jump directly to its control with Show me, or read how it works and what permissions it uses."
            ),
        ),
    };
    (title, body)
}

/// The phone selected in the app. A taskbar task shows no name, so it acts
/// on this one and never on another that happens to be online.
impl qobject::AppController {
    /// Notes which phone the selected row is, so a reorder can't swap it for another.
    fn remember_selected(mut self: Pin<&mut Self>) {
        let idx = *self.current_device();
        let id = selected_device(idx).filter(|_| idx >= 0);
        self.as_mut().rust_mut().selected = id.map(|id| (id, idx));
    }
}

fn selected_device(current_device_idx: i32) -> Option<DeviceId> {
    let idx = current_device_idx.max(0) as usize;
    core_host::host().hub.read(|s| s.devices.get(idx).map(|d| d.id))
}

impl Drop for AppControllerRust {
    fn drop(&mut self) {
        if let Some(cell) = CONTROLLER.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
}

/// [`AppController::peer_permissions`]'s JSON.
fn peer_permissions_json(p: &nectarlink_core::PeerPermissions) -> serde_json::Value {
    use nectarlink_core::PowerLevel;
    let power = match p.power {
        PowerLevel::Basic => "basic",
        PowerLevel::Assist => "assist",
        PowerLevel::Elevated => "elevated",
        _ => "",
    };
    serde_json::json!({
        "power": power,
        "permissions": p.permissions.iter()
            .map(|(perm, allowed)| serde_json::json!({ "id": perm.as_str(), "allowed": allowed }))
            .collect::<Vec<_>>(),
        "allows": p.allows.as_ref().map(|a| a.iter().collect::<Vec<_>>()),
        "canAsk": p.can_ask,
    })
}

fn feature_state_map(state: Option<FeatureState>) -> QMap<QMapPair_QString_QVariant> {
    let mut map = QMap::<QMapPair_QString_QVariant>::default();
    let mut put = |key: &str, value: QVariant| map.insert(QString::from(key), value);
    let text = |s: &str| QVariant::from(&QString::from(s));
    let upgrade_fields = |put: &mut dyn FnMut(&str, QVariant), upgrade: &Upgrade| {
        let (action, target) = upgrade.action.describe();
        put("action", text(action));
        put("target", text(&target));
        put("minutes", QVariant::from(&i32::from(upgrade.effort.minutes())));
    };
    match state {
        None => put("state", text("unknown")),
        Some(FeatureState::Available) => put("state", text("available")),
        Some(FeatureState::Partial { limit, upgrade }) => {
            put("state", text("partial"));
            put("limit", text(limit));
            if let Some(upgrade) = upgrade {
                upgrade_fields(&mut put, &upgrade);
            }
        }
        Some(FeatureState::Locked { upgrade }) => {
            put("state", text("locked"));
            upgrade_fields(&mut put, &upgrade);
        }
        Some(FeatureState::Unsupported { reason }) => {
            put("state", text("unsupported"));
            put("reason", text(&reason.describe()));
        }
    }
    map
}

#[cfg(test)]
mod tests {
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
        let old =
            PeerPermissions { power: PowerLevel::Basic, permissions: vec![], allows: None, can_ask: false };
        assert_eq!(peer_permissions_json(&old)["allows"], serde_json::Value::Null);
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
        // model).
        assert_eq!(APP_CONTROLLER_PROPERTIES.len(), 21);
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
        // ClipboardOverlays' 33 and 2.
        assert_eq!((invokables.len(), signals.len()), (60, 17));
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
        let user =
            source.find("const USER_ROLE: i32 = ").expect("USER_ROLE") + "const USER_ROLE: i32 = ".len();
        let first = source[user..].split(';').next().unwrap_or_default().to_owned();
        (roles, first)
    }

    // The list models' delegates read these roles by name.
    #[test]
    fn list_models_keep_every_role_qml_reads() {
        let models: [(&str, &[&str]); 13] = [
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
                "message_items",
                &[
                    "messageId",
                    "body",
                    "date",
                    "outgoing",
                    "status",
                    "images",
                    "audios",
                    "attachments",
                    "sender",
                    "code",
                    "hasPrev",
                    "prevDate",
                    "prevSender",
                ],
            ),
            (
                "message_threads",
                &[
                    "threadId",
                    "title",
                    "addresses",
                    "snippet",
                    "date",
                    "unread",
                    "fresh",
                    "group",
                    "photo",
                    "isChat",
                    "app",
                    "appName",
                    "appIcon",
                    "canReply",
                    "lastSender",
                    "active",
                    "markedUnread",
                    "archived",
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
}
