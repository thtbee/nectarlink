// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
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

use super::{appearance, parse_device};

mod admin_prompts;
mod device_maps;
mod device_switches;
mod errors;
mod guide;
mod handle;
mod jump_tasks;
mod toasts;
mod tray_events;

use device_maps::*;
pub(crate) use device_switches::set_device_switch;
pub(super) use device_switches::*;
pub(crate) use errors::*;
use guide::*;
pub(crate) use handle::*;
pub(crate) use jump_tasks::*;
pub(crate) use toasts::*;
pub(crate) use tray_events::*;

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
        /// "starting", "ready", "failed", "keyLocked", "keyring" or "keyringGone"
        /// (it waits for the keyring that has this PC's key); "stopped" when the core
        /// ran and stopped for good, and "reopening" while the app opens itself
        /// again because of that (`core_stop`).
        #[qproperty(QString, status)]
        /// What went wrong. While stopped: "resources" when Windows had none
        /// left, or "".
        #[qproperty(QString, error)]
        /// This PC's name, as phones see it.
        #[qproperty(QString, device_name)]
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
        /// Running under Hyprland, which tiles a window that no layer-shell
        /// places: the app floats and places Nectar Island itself.
        #[qproperty(bool, on_hyprland)]
        /// Running on Wayland with LayerShellQt present and
        /// `zwlr_layer_shell_v1` advertised by the compositor.
        #[qproperty(bool, layer_shell_supported)]
        /// Selected navigation page and device index, kept in Rust across tray
        /// unloads so the window can be destroyed in the background.
        #[qproperty(QString, current_page)]
        #[qproperty(i32, current_device)]
        /// The ID of the device that's shown ("" without one). `current_device`
        /// is only its row, which moves whenever the list is sorted again.
        #[qproperty(QString, selected_device_id)]
        /// Phone number to pre-fill in the Calls page dialer when opened from a
        /// clipboard context chip ("" when none).
        #[qproperty(QString, pending_dial)]
        /// The tray menu asked to clear every phone's notifications (#1885): the
        /// Notifications page asks, and takes this back.
        #[qproperty(bool, clear_notifications_asked)]
        /// "<device>|<key>" of a notification to answer (a desktop widget's Reply): the
        /// Notifications page opens its reply field, and takes this back.
        #[qproperty(QString, reply_asked)]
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
        /// Opens NectarLink again after its core stopped.
        #[qinvokable]
        fn reopen_app(self: &AppController);
        /// The main window came on screen, or was minimized or closed.
        #[qinvokable]
        fn note_main_window(self: &AppController, shown: bool);
        /// How a switch between the main window's pages goes, for the frame log
        /// (`NECTARLINK_FRAME_LOG`): "click" with the pages ("home>photos"),
        /// "build", "built", "step", "end", "settled".
        #[qinvokable]
        #[cxx_name = "markSwitch"]
        fn mark_switch(self: &AppController, phase: &QString, pages: &QString);
        /// The main window was asked for and is about to be built: the
        /// `[PERF] main_open_*` line counts from here.
        #[qinvokable]
        #[cxx_name = "noteMainAsked"]
        fn note_main_asked(self: &AppController);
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
        /// Floats, pins and places Nectar Island's window at its edge of the
        /// screen, `width` by `height` logical pixels, on Hyprland without
        /// layer-shell. `title` is the window's title, `edge` is `"top"` or
        /// `"bottom"` and `position` is `"left"`, `"center"` or `"right"`.
        /// Nothing elsewhere.
        #[qinvokable]
        fn place_island_on_hyprland(
            self: &AppController,
            title: &QString,
            width: i32,
            height: i32,
            edge: &QString,
            position: &QString,
        );
        /// Asks Hyprland to make this app's window titled `title`, now `from_width` by
        /// `from_height` pixels, `width` by `height`, which it does only while the window
        /// floats. Nothing elsewhere.
        #[qinvokable]
        fn size_on_hyprland(
            self: &AppController,
            title: &QString,
            from_width: i32,
            from_height: i32,
            width: i32,
            height: i32,
        );
        /// Asks niri whether this app's window titled `title` floats. The answer comes in
        /// `niriWindowFound`, or not at all. Nothing elsewhere.
        #[qinvokable]
        fn look_on_niri(self: &AppController, title: &QString);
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
        /// Which of the Settings page's rows `query` finds, best first, as a
        /// JSON list of their places in `rows` (JSON; settings_index).
        #[qinvokable]
        fn find_settings(self: &AppController, rows: &QString, query: &QString) -> QString;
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
        /// Whether a paired device that takes this PC's mouse is from before
        /// it did so at its bottom edge (`mirror.pointer.edges`), for a PC
        /// that has it above.
        #[qinvokable]
        #[cxx_name = "peerTooOldForTop"]
        fn peer_too_old_for_top(self: &AppController, device: &QString) -> bool;
        /// Whether macOS Accessibility permission is granted for remote mouse
        /// and keyboard injection (always true on other platforms).
        #[qinvokable]
        #[cxx_name = "accessibilityGranted"]
        fn accessibility_granted(self: &AppController) -> bool;
        /// Whether this computer's mouse can go over the edge of its screen to
        /// another device.
        #[qinvokable]
        #[cxx_name = "sendsMouse"]
        fn sends_mouse(self: &AppController) -> bool;
        /// Where this macOS has that permission: "accessibility",
        /// "device_control" (27.0) or "protection_override" (27.3). Empty elsewhere.
        #[qinvokable]
        #[cxx_name = "macInputPane"]
        fn mac_input_pane(self: &AppController) -> QString;
        /// Asks macOS for that permission and opens System Settings there
        /// (no-op on other platforms).
        #[qinvokable]
        #[cxx_name = "openAccessibilitySettings"]
        fn open_accessibility_settings(self: &AppController);
        /// Whether macOS keeps NectarLink from reading what other apps copied
        /// (always false on other platforms).
        #[qinvokable]
        #[cxx_name = "clipboardBlocked"]
        fn clipboard_blocked(self: &AppController) -> bool;
        /// Opens System Settings where that's changed (no-op on other platforms).
        #[qinvokable]
        #[cxx_name = "openClipboardSettings"]
        fn open_clipboard_settings(self: &AppController);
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
        /// Whether Windows skips NectarLink at sign-in because it was turned
        /// off in Task Manager or in Windows' Settings.
        #[qinvokable]
        #[cxx_name = "startBlocked"]
        fn start_blocked(self: &AppController) -> bool;
        /// Looks up the Wi-Fi networks this PC has saved, which can take a
        /// while; `wifiNetworksFound` answers.
        #[qinvokable]
        #[cxx_name = "findWifiNetworks"]
        fn find_wifi_networks(self: &AppController);
        /// The saved network the PC joins when this phone turns its hotspot on ("" for none).
        #[qinvokable]
        #[cxx_name = "hotspotNetwork"]
        fn hotspot_network(self: &AppController, device: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "setHotspotNetwork"]
        fn set_hotspot_network(self: &AppController, device: &QString, network: &QString);
        #[qinvokable]
        fn set_device_toggle(self: Pin<&mut AppController>, device: &QString, name: &QString, on: bool);
        /// Whether `device` is enrolled to answer Windows admin prompts for
        /// the signed-in account. Windows only.
        #[qinvokable]
        #[cxx_name = "secureDesktopEnabled"]
        fn secure_desktop_enabled(self: &AppController, device: &QString) -> bool;
        /// Whether this copy of NectarLink is outside an administrator-only
        /// folder, so phone control of admin prompts can't be turned on. Windows only.
        #[qinvokable]
        #[cxx_name = "secureDesktopNeedsProtectedFolder"]
        fn secure_desktop_needs_protected_folder(self: &AppController) -> bool;
        /// Turns phone control of admin prompts on (Windows' prompt, then the
        /// code the phone shows) or off for `device`. Emits `secureDesktopResult`.
        #[qinvokable]
        #[cxx_name = "setSecureDesktopEnabled"]
        fn set_secure_desktop_enabled(self: Pin<&mut AppController>, device: &QString, on: bool);
        /// How many phones that aren't paired any more can still answer
        /// Windows admin prompts for the signed-in account. Windows only.
        #[qinvokable]
        #[cxx_name = "secureDesktopOrphans"]
        fn secure_desktop_orphans(self: &AppController) -> i32;
        /// Removes those phones' access (one Windows prompt). Emits
        /// `secureDesktopResult` with the device "orphans".
        #[qinvokable]
        #[cxx_name = "removeSecureDesktopOrphans"]
        fn remove_secure_desktop_orphans(self: Pin<&mut AppController>);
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
        /// How a file or folder picker went (`opened`, `fallback` or `failed`),
        /// for the log and, when none opened, a toast (#1328).
        #[qinvokable]
        fn file_picker_shown(self: &AppController, what: &QString, outcome: &QString);

        /// Opens a paired phone's storage sync root in the file manager.
        #[qinvokable]
        fn open_phone_storage(self: &AppController, device: &QString);
        /// Releases idle UI caches and trims the working set when closed to tray.
        #[qinvokable]
        fn trim_working_set(self: &AppController);
        /// How long nothing in the app has moved, in ms (`QuietCollect.qml`).
        #[qinvokable]
        fn still_for_ms(self: &AppController) -> i32;
        /// Whether QML's unused memory is freed in one go, not in small steps.
        #[qinvokable]
        fn collects_at_once(self: &AppController) -> bool;

        /// Copies plain text to the clipboard and shows a confirmation toast.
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
        /// The Wi-Fi networks this PC has saved, as a JSON array of names.
        #[qsignal]
        #[cxx_name = "wifiNetworksFound"]
        fn wifi_networks_found(self: Pin<&mut AppController>, networks: QString);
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
        /// Whether the window titled `title` floats on niri, answering `lookOnNiri`.
        #[qsignal]
        fn niri_window_found(self: Pin<&mut AppController>, title: QString, floating: bool);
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
        /// Show the code that pairs another device ("Pair a new phone" in the command palette).
        #[qsignal]
        fn open_pairing_requested(self: Pin<&mut AppController>);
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
        /// Outcome of `setSecureDesktopEnabled`: `ok`, `declined`,
        /// `needs_protected_folder`, `needs_admin_account`, `code_mismatch`,
        /// `phone_unavailable`, `phone_cant`, `interrupted` or `failed`.
        #[qsignal]
        #[cxx_name = "secureDesktopResult"]
        fn secure_desktop_result(self: Pin<&mut AppController>, device: QString, result: QString);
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
    has_devices: bool,
    caps_revision: i32,
    notifications_paused: bool,
    toggles_revision: i32,
    phone_toggles_revision: i32,
    version: QString,
    on_niri: bool,
    on_hyprland: bool,
    layer_shell_supported: bool,
    current_page: QString,
    current_device: i32,
    selected_device_id: QString,
    pending_dial: QString,
    clear_notifications_asked: bool,
    reply_asked: QString,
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
    last_tray_batteries: Vec<String>,
    /// Whether the tray's menu offers to clear phone notifications.
    tray_can_clear: bool,
    tray: Option<tray::Tray>,
    /// The media tray icon (#911), while it's turned on.
    #[cfg(any(windows, target_os = "linux"))]
    media_tray: Option<platform::media_tray::MediaTray>,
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

/// Whether the overlays can be layer-shell surfaces (Wayland), worked out once
/// (any thread).
pub(crate) fn layer_shell_supported() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(layer_shell_available)
}

/// `NECTARLINK_DISABLE_LAYER_SHELL=1` leaves the overlays regular windows, for
/// a desktop set up with window rules for them. The compositor is asked before
/// LayerShellQt is loaded, so GNOME and X11 never load it.
fn layer_shell_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("NECTARLINK_DISABLE_LAYER_SHELL").is_none_or(|v| v.is_empty() || v == "0")
            && crate::platform::compositor_supports_layer_shell()
            && super::native::ffi::linux_layer_shell_ready()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

impl cxx_qt::Initialize for qobject::AppController {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("AppController");
        self.as_mut().set_version(QString::from(env!("CARGO_PKG_VERSION")));
        self.as_mut().set_on_niri(cfg!(target_os = "linux") && std::env::var_os("NIRI_SOCKET").is_some());
        #[cfg(target_os = "linux")]
        self.as_mut().set_on_hyprland(platform::hyprland::session());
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
                |c| {
                    CURRENT_DEVICE.store(c.current_device, Ordering::Relaxed);
                    // refresh notes the device itself once it has moved the row.
                    if !MOVING_SELECTION.load(Ordering::Relaxed) {
                        DEVICE_PICKED.store(true, Ordering::Relaxed);
                        let id = selected_device(c.current_device).filter(|_| c.current_device >= 0);
                        c.remember_selected(id);
                    }
                },
                cxx_qt::ConnectionType::DirectConnection,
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
        // Metrics change often. Update just the tray tooltip and battery rows.
        super::subscribe(qt.clone(), Changes::DEVICE_METRICS, Self::refresh_tray_tooltip);
        super::subscribe(qt.clone(), Changes::PALETTE, Self::refresh_palette);
        // The hub's copy of LocalSend names LocalSend devices, with or without
        // the main window (HomeDiscovery shows it).
        super::subscribe(qt.clone(), Changes::LOCALSEND | Changes::STATUS, |_| {
            super::home_discovery::sync_localsend();
        });

        if crate::trial::running() {
            return;
        }
        let labels = tray::MenuLabels {
            open: tr!("App", "Open NectarLink"),
            now_playing: tr!("App", "Now playing"),
            command_palette: tr!("App", "Command palette"),
            shelf: tr!("App", "Toggle Shelf"),
            take_photo: tr!("App", "Take photo with phone"),
            scan_document: tr!("App", "Scan document with phone"),
            find_phone: tr!("App", "Find phone"),
            open_link: tr!("App", "Open copied link on phone"),
            pause_notifications: tr!("App", "Pause phone notifications"),
            resume_notifications: tr!("App", "Resume phone notifications"),
            clear_notifications: tr!("App", "Clear phone notifications…"),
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
                super::subscribe(
                    self.qt_thread(),
                    Changes::NOTIFICATIONS | Changes::APPS,
                    Self::refresh_tray_notifications,
                );
                self.as_mut().refresh_tray_notifications();
            }
            Err(e) => tracing::warn!(error = %e, "no tray icon"),
        }
        crate::sharing_sign::start();
        #[cfg(windows)]
        nectarlink_core::threads::spawn("screen-labels", crate::platform::displays::remember_labels);
        #[cfg(any(windows, target_os = "linux"))]
        self.refresh_media_tray();
    }
}

impl qobject::AppController {
    pub fn quit_app(self: Pin<&mut Self>) {
        self.quit_asked();
    }

    pub fn quit_now(self: Pin<&mut Self>) {
        request_quit();
    }

    pub fn reopen_app(&self) {
        crate::core_stop::reopen();
    }

    pub fn note_main_window(&self, shown: bool) {
        crate::core_stop::note_window(shown);
        if shown {
            crate::updater::window_opened();
        }
    }

    pub fn mark_switch(&self, phase: &QString, pages: &QString) {
        super::native::ffi::mark_page_switch(&String::from(phase), &String::from(pages));
    }

    pub fn note_main_asked(&self) {
        crate::note_main_asked();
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
        ISLAND_HIDDEN.store(hidden, Ordering::Release);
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

    /// Refresh the tray without rebuilding device rows in the main window.
    fn refresh_tray_tooltip(self: Pin<&mut Self>) {
        let (devices, online, battery, waiting_count) = core_host::host().hub.read(|s| {
            let connected: Vec<_> =
                s.devices.iter().filter(|d| matches!(d.link, LinkState::Online { .. })).collect();
            (s.devices.len(), connected.len(), tray_battery(s, &connected), waiting_in_queue(s))
        });
        self.apply_tray_tooltip(devices, online, battery, waiting_count);
    }

    /// Whether the tray's menu can clear phone notifications now.
    fn refresh_tray_notifications(mut self: Pin<&mut Self>) {
        let can = core_host::host().hub.read(|s| s.dismissible(None).next().is_some());
        if self.rust().tray_can_clear == can {
            return;
        }
        if let Some(tray) = self.rust().tray.as_ref() {
            tray.set_can_clear_notifications(can);
        }
        self.as_mut().rust_mut().tray_can_clear = can;
    }

    fn apply_tray_tooltip(
        mut self: Pin<&mut Self>,
        devices: usize,
        online: usize,
        battery: Option<TrayBatteries>,
        waiting_count: usize,
    ) {
        let rows = tray_battery_rows(battery.as_ref());
        if rows != self.rust().last_tray_batteries
            && let Some(tray) = self.rust().tray.as_ref()
        {
            tray.set_batteries(&rows);
            self.as_mut().rust_mut().last_tray_batteries = rows;
        }
        let tooltip = tray_tooltip(
            devices,
            online,
            battery,
            crate::sharing_sign::tooltip(),
            waiting_count,
            TOOLTIP_ROOM,
        );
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
        let (status, devices, online, rows, caps_version, toggles_version, battery, waiting_count) = hub
            .read(|s| {
                let connected: Vec<_> =
                    s.devices.iter().filter(|d| matches!(d.link, LinkState::Online { .. })).collect();
                let rows: Vec<_> =
                    s.devices.iter().map(|d| (d.id, matches!(d.link, LinkState::Online { .. }))).collect();
                let battery = tray_battery(s, &connected);
                let waiting_count = waiting_in_queue(s);
                (
                    s.core_status(),
                    s.devices.len(),
                    connected.len(),
                    rows,
                    s.matrices_version,
                    s.toggles_version,
                    battery,
                    waiting_count,
                )
            });
        let prev_online = self.rust().last_online_count;
        self.as_mut().rust_mut().last_online_count = online;
        let selected = self.rust().selected;
        let picked = DEVICE_PICKED.load(Ordering::Relaxed);
        let next = next_selection(&rows, current_idx, selected, picked, online > prev_online);
        if next != current_idx {
            MOVING_SELECTION.store(true, Ordering::Relaxed);
            self.as_mut().set_current_device(next);
            MOVING_SELECTION.store(false, Ordering::Relaxed);
        }
        // The one the user picked was unpaired: none is picked any more.
        if picked
            && selected.is_some_and(|(id, at)| at == current_idx && !rows.iter().any(|(row, _)| *row == id))
        {
            DEVICE_PICKED.store(false, Ordering::Relaxed);
        }
        // From the rows the selection was worked out from: the hub may have
        // sorted them again since.
        let shown = usize::try_from(*self.current_device()).ok().and_then(|row| rows.get(row));
        self.as_mut().remember_selected(shown.map(|(id, _)| *id));
        // The Shelf sends to the main window's device. It rebuilds on these
        // changes too, maybe before this refresh moved the selection: a moved
        // selection rebuilds it again.
        if *self.current_device() != current_idx {
            super::clipboard_overlays::refresh_shelf_items();
        }
        let (status_text, error) = match &status {
            CoreStatus::Starting => ("starting", String::new()),
            CoreStatus::Ready { name, .. } => {
                self.as_mut().set_device_name(QString::from(name));
                ("ready", String::new())
            }
            CoreStatus::Failed(message) => ("failed", message.clone()),
            CoreStatus::KeyLocked(message) => ("keyLocked", message.clone()),
            CoreStatus::WaitingForKeyring { message, may_start_over } => {
                (if *may_start_over { "keyringGone" } else { "keyring" }, message.clone())
            }
            CoreStatus::Stopped { resources, reopening } => (
                if *reopening { "reopening" } else { "stopped" },
                if *resources { "resources".to_owned() } else { String::new() },
            ),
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
            #[cfg(windows)]
            Some(ToastAction::Open(address)) => {
                if let Err(e) = crate::platform::shell::open_url(address) {
                    tracing::warn!(error = %e, address, "can't open the page");
                }
            }
            #[cfg(not(target_os = "linux"))]
            Some(ToastAction::Copy(text)) => crate::unsent_replies::copy(&text),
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
            PaletteUiAction::OpenPairing => {
                self.as_mut().activate_requested();
                self.open_pairing_requested();
            }
            PaletteUiAction::OpenSetting { link } => {
                self.as_mut().trigger_highlight(&QString::from(&link));
                self.activate_requested();
            }
            PaletteUiAction::OpenWalkthrough => {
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
            // What's kept about it goes when the core says it's gone (`device_gone`).
            if let Err(e) = node.unpair(id).await {
                show_message(describe(&e));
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

    pub fn find_settings(&self, rows: &QString, query: &QString) -> QString {
        let found = crate::settings_index::find(&String::from(rows), &String::from(query));
        QString::from(&serde_json::to_string(&found).unwrap_or_else(|_| "[]".into()))
    }

    pub fn feature_state(&self, device: &QString, feature: &QString) -> QMap<QMapPair_QString_QVariant> {
        let feature = String::from(feature);
        let state = super::parse_device(device).and_then(|id| {
            core_host::host().hub.read(|s| s.matrices.get(&id).and_then(|m| m.state(&feature)))
        });
        let mut map = feature_state_map(state);
        // For words that depend on what the feature is.
        map.insert(QString::from("feature"), QVariant::from(&QString::from(&feature)));
        map
    }

    pub fn start_blocked(&self) -> bool {
        crate::startup::blocked()
    }

    pub fn find_wifi_networks(&self) {
        // Not on the GUI thread: on Linux it waits for a program to answer.
        let qt = self.qt_thread();
        nectarlink_core::threads::spawn("wifi-networks", move || {
            let found = serde_json::to_string(&crate::platform::wifi::saved_networks())
                .unwrap_or_else(|_| "[]".into());
            let _ = qt.queue(move |object| object.wifi_networks_found(QString::from(&found)));
        });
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
        let needs = !crate::platform::unlock::installed_in_safe_folder();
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
                    crate::platform::unlock::Enrolled::NotRegistered => "register_failed",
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
    /// with the last, on the whole PC: other accounts may use it too. Reads the database: runs on the switches' thread.
    #[cfg(windows)]
    fn unlock_toggled(qt: CxxQtThread<qobject::AppController>, id: DeviceId, on: bool) {
        use crate::platform::unlock;
        let Some(node) = core_host::node() else { return };
        if !on {
            // The lock screen's tile goes with the last phone set up.
            unlock::serve();
        }
        let others_on = node.paired_devices().unwrap_or_default().iter().any(|d| {
            d.id != id
                && node
                    .device_toggles(d.id)
                    .is_ok_and(|t| t.iter().any(|(n, v)| *n == nectarlink_core::unlock::TOGGLE && *v))
        });
        if !on
            && !others_on
            && let Err(e) = crate::platform::unlock_users::set_mine(false)
        {
            tracing::info!(error = %e, "couldn't note that this account doesn't unlock with a phone");
        }
        let device = QString::from(&id.to_string());
        let arg = match (on, unlock::is_registered()) {
            (true, false) => unlock::REGISTER_ARG,
            (false, true) if !others_on && !crate::platform::unlock_users::another_account() => {
                unlock::UNREGISTER_ARG
            }
            _ => return,
        };
        if arg == unlock::REGISTER_ARG && !unlock::installed_in_safe_folder() {
            // An administrator couldn't help: Windows loads the sign-in part
            // only from a folder nobody else can change (#783).
            tracing::warn!("unlock with phone: others can change the folder NectarLink is in; not asking");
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

    pub fn peer_too_old_for_top(&self, device: &QString) -> bool {
        let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) else {
            return false;
        };
        node.peer_offers(id, nectarlink_core::MIRROR_POINTER)
            && !node.peer_offers(id, nectarlink_core::MIRROR_POINTER_EDGES)
    }

    pub fn accessibility_granted(&self) -> bool {
        crate::remote::input_permission_ready()
    }

    pub fn sends_mouse(&self) -> bool {
        cfg!(any(windows, target_os = "macos"))
    }

    pub fn mac_input_pane(&self) -> QString {
        #[cfg(target_os = "macos")]
        let pane = crate::platform::input_pane().key();
        #[cfg(not(target_os = "macos"))]
        let pane = "";
        QString::from(pane)
    }

    pub fn open_accessibility_settings(&self) {
        #[cfg(target_os = "macos")]
        crate::platform::open_accessibility_settings();
    }

    pub fn clipboard_blocked(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            crate::platform::clipboard::blocked()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    pub fn open_clipboard_settings(&self) {
        #[cfg(target_os = "macos")]
        crate::platform::open_clipboard_settings();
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
            core_host::host().hub.update(|s| s.withdraw_ask(id, crate::state::AskKind::Control));
            core_host::refresh_capabilities();
        }
        if ["pc_mirror", nectarlink_core::PC_SCREEN_TOGGLE, nectarlink_core::PC_CAMERA_TOGGLE].contains(&name)
        {
            let camera = name == nectarlink_core::PC_CAMERA_TOGGLE;
            let kind = if camera { crate::state::AskKind::Webcam } else { crate::state::AskKind::Screen };
            core_host::host().hub.update(|s| s.withdraw_ask(id, kind));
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
            "dnd" | "flashlight" | "wifi" | "bluetooth" | "location" | "auto_brightness" | "hotspot"
            | "pc_active" => Some(PhoneToggleValue::Bool(raw == "true")),
            "volume" | "ring_volume" | "notification_volume" | "alarm_volume" | "brightness" => {
                raw.parse::<u8>().ok().map(|v| PhoneToggleValue::Level(v.min(100)))
            }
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
                ("auto_brightness", PhoneToggleValue::Bool(on)) => next.auto_brightness = Some(*on),
                ("volume", PhoneToggleValue::Level(v)) => next.volume = *v,
                ("ring_volume", PhoneToggleValue::Level(v)) => next.ring_volume = Some(*v),
                ("notification_volume", PhoneToggleValue::Level(v)) => next.notification_volume = Some(*v),
                ("alarm_volume", PhoneToggleValue::Level(v)) => next.alarm_volume = Some(*v),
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
        crate::transfers::while_opening_on_linux(move || {
            if let Err(e) = crate::storage::open_in_explorer(id) {
                show_message(e);
            }
        });
    }

    pub fn trim_working_set(&self) {
        super::home_discovery::release_home_summary();
        crate::webcam::release_idle_resources();
        crate::photos::release_idle_resources();
        crate::messages::release_idle_resources();
        crate::calls::release_idle_resources();
        crate::messages::prune_files();
        super::native::ffi::trim_memory_caches();
    }

    pub fn still_for_ms(&self) -> i32 {
        super::native::ffi::still_for_ms()
    }

    pub fn collects_at_once(&self) -> bool {
        super::native::ffi::qml_collects_at_once()
    }

    pub fn copy_text(&self, text: &QString) {
        let s = String::from(text);
        if s.is_empty() {
            return;
        }
        match crate::platform::clipboard::write(&s) {
            Ok(()) => show_message(tr!("App", "Copied to clipboard.")),
            Err(_) => show_message(tr!("App", "Couldn't copy to the clipboard.")),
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

    pub fn size_on_hyprland(
        &self,
        title: &QString,
        from_width: i32,
        from_height: i32,
        width: i32,
        height: i32,
    ) {
        #[cfg(target_os = "linux")]
        if *self.on_hyprland() {
            platform::hyprland::size_window(title.to_string(), (from_width, from_height), (width, height));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (title, from_width, from_height, width, height);
    }

    pub fn look_on_niri(&self, title: &QString) {
        #[cfg(target_os = "linux")]
        if *self.on_niri() {
            let qt = self.qt_thread();
            platform::niri::look(title.to_string(), move |title, floating| {
                let _ = qt.queue(move |object| object.niri_window_found(QString::from(&title), floating));
            });
        }
        // The signal is there everywhere: the QML that listens is the same.
        #[cfg(not(target_os = "linux"))]
        let _ = (title, qobject::AppController::niri_window_found);
    }

    pub fn place_island_on_hyprland(
        &self,
        title: &QString,
        width: i32,
        height: i32,
        edge: &QString,
        position: &QString,
    ) {
        #[cfg(target_os = "linux")]
        if *self.on_hyprland() && !*self.layer_shell_supported() {
            platform::hyprland::place_island(
                title.to_string(),
                width,
                height,
                edge.to_string(),
                position.to_string(),
            );
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (title, width, height, edge, position);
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

/// Whether the user picked the selected device since the app started, rather
/// than [`next_selection`].
static DEVICE_PICKED: AtomicBool = AtomicBool::new(false);
/// The app itself moves the selection right now.
static MOVING_SELECTION: AtomicBool = AtomicBool::new(false);

/// The row to select after the devices (each with whether it's online) or
/// their order changed. `selected` is the device that was at `current` when
/// last looked. One the user `picked` stays, online or not; else a device
/// that `came_online` takes over from one that's offline.
fn next_selection(
    rows: &[(DeviceId, bool)],
    current: i32,
    selected: Option<(DeviceId, i32)>,
    picked: bool,
    came_online: bool,
) -> i32 {
    let known = selected.filter(|(_, at)| *at == current).map(|(id, _)| id);
    // The selection follows its device, not its row.
    let row = match known {
        Some(id) => rows.iter().position(|(row, _)| *row == id),
        None => None,
    };
    let gone = known.is_some() && row.is_none();
    let Some(row) = row.or_else(|| usize::try_from(current).ok().filter(|row| *row < rows.len())) else {
        return if rows.is_empty() { current } else { 0 };
    };
    if rows[row].1 || !came_online || (picked && !gone) { row as i32 } else { 0 }
}

impl qobject::AppController {
    /// Notes which device the selected row is, so a reorder can't swap it for
    /// another, and tells the pages.
    fn remember_selected(mut self: Pin<&mut Self>, id: Option<DeviceId>) {
        let idx = *self.current_device();
        self.as_mut().rust_mut().selected = id.map(|id| (id, idx));
        let id = id.map(|id| QString::from(&id.to_string())).unwrap_or_default();
        self.set_selected_device_id(id);
    }
}

impl Drop for AppControllerRust {
    fn drop(&mut self) {
        if let Some(cell) = CONTROLLER.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
}

#[cfg(test)]
mod tests;
