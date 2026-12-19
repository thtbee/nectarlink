// SPDX-License-Identifier: GPL-3.0-or-later
//! `AppController`: app-wide state and commands for QML (core status, this
//! PC, capabilities, ringing, appearance) plus the tray icon.

use crate::i18n::tr;
use std::{
    pin::Pin,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{
    QHash, QHashPair_QString_QVariant, QList, QMap, QMapPair_QString_QVariant, QString, QStringList, QVariant,
};
use nectarlink_core::{DeviceId, Error, FeatureState, LinkState, PhoneToggleValue, features::Upgrade};

use crate::{
    core_host,
    platform::{self, tray},
    state::{Changes, CoreStatus},
};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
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
        /// Updated since What's new was last closed: it opens by itself (#461).
        #[qproperty(bool, whats_new_pending, cxx_name = "whatsNewPending")]
        /// Bumped when a device toggle is changed from this PC.
        #[qproperty(i32, toggles_revision)]
        /// Bumped whenever a phone's quick settings toggles change.
        #[qproperty(i32, phone_toggles_revision)]
        /// Name of the device making this PC ring ("" when not ringing).
        #[qproperty(QString, ringing_from)]
        #[qproperty(QStringList, ringing_devices)]
        #[qproperty(bool, system_dark)]
        #[qproperty(bool, reduce_motion)]
        /// Battery saver is on: decorative animation rests.
        #[qproperty(bool, power_saver)]
        /// Bloom colors from the desktop wallpaper, as JSON in the shape of
        /// a tokens.json seed (`{ seed, light, dark }`); "" until known.
        #[qproperty(QString, wallpaper_colors)]
        /// Windows' accent color for the Fluent theme, `{"light": "#rrggbb", "dark": "#rrggbb"}`,
        /// or empty where there's none (other systems).
        #[qproperty(QString, system_accent)]
        /// Material You color schemes for paired phones (`[{ id, key, name, label, hasAccent, scheme }]`).
        #[qproperty(QString, phone_colors)]
        /// Whether Windows shows this app's notifications.
        #[qproperty(bool, toasts_enabled)]
        #[qproperty(QString, version)]
        /// The Connection Doctor's findings, as JSON: [{ id, outcome:
        /// "ok" | "warn" | "fail", title, detail, fix? }].
        #[qproperty(QString, doctor_checks)]
        /// Checking, or fixing.
        #[qproperty(bool, doctor_busy)]
        /// The Doctor's link test results, as JSON: [{ title, detail, ok }],
        /// one per connected device; "" before a test.
        #[qproperty(QString, link_test_results)]
        /// A link test is running.
        #[qproperty(bool, link_test_busy)]
        #[qproperty(QString, relay_probes)]
        #[qproperty(bool, relay_check_busy)]
        /// This copy updates itself (it's installed).
        #[qproperty(bool, can_update)]
        #[qproperty(bool, can_install_unattended)]
        /// What this PC's Bluetooth can do for its beacon (#862): "ready",
        /// "broadcasting", "no_adapter", "bt_off", "cant_advertise", or ""
        /// before it's known.
        #[qproperty(QString, pc_beacon)]
        /// Where the Bluetooth link stands (#313): "off", "no_adapter",
        /// "bt_off", "not_paired", "ready", "waiting", "connected", or ""
        /// before it's known.
        #[qproperty(QString, bluetooth_link_status)]
        /// A newer version that's available ("" when none).
        #[qproperty(QString, update_version)]
        /// Checking for or installing an update.
        #[qproperty(bool, update_busy)]
        /// How far the update's download is, 0 to 1 (-1: not downloading,
        /// or the size isn't known yet).
        #[qproperty(f64, update_progress)]
        /// What the update is doing, for Settings ("" when idle).
        #[qproperty(QString, update_status)]
        /// When the update feed last answered, Unix seconds (0: not yet).
        #[qproperty(f64, update_checked_at)]
        /// Device ID and name of a phone asking to control this PC for the
        /// first time while `remote_input` is off ("" when none).
        #[qproperty(QString, remote_prompt_device_id)]
        #[qproperty(QString, remote_prompt_device_name)]
        /// Device ID and name of a phone asking to view this PC's screen
        /// while `pc_mirror` is off ("" when none), plus active sharing indicator.
        #[qproperty(QString, pc_mirror_prompt_device_id)]
        #[qproperty(QString, pc_mirror_prompt_device_name)]
        /// Whether that phone asks for this PC's webcam rather than its screen.
        #[qproperty(bool, pc_mirror_prompt_camera)]
        /// Device ID and name of a phone asking to play this PC's sound on
        /// itself, not allowed here yet ("" when none).
        #[qproperty(QString, pc_audio_prompt_device_id)]
        #[qproperty(QString, pc_audio_prompt_device_name)]
        #[qproperty(bool, pc_mirror_active)]
        #[qproperty(QString, pc_mirror_device_name)]
        #[qproperty(bool, pc_mirror_camera)]
        /// Whether the presentation laser pointer overlay is showing, and its
        /// normalized position on the primary screen (`0.0..=1.0`).
        #[qproperty(bool, laser_active)]
        #[qproperty(f32, laser_x)]
        #[qproperty(f32, laser_y)]
        /// Primary physical adapter used for Wake-on-LAN ("" when none).
        #[qproperty(QString, wake_adapter)]
        /// `"enabled"`, `"disabled"`, `"unknown"`, or `"none"`.
        #[qproperty(QString, wake_state)]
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
        /// Clipboard history limits as JSON: `{ incognito, items, seconds }`
        /// (`seconds` 0 keeps clips until they're deleted); empty before the core is up.
        #[qproperty(QString, clipboard_history_policy)]
        /// Encrypted local clipboard history as JSON:
        /// `[{ id, kind, text, imageDataUrl, deviceName, incoming, timestamp, pinned }]`.
        #[qproperty(QString, clipboard_history)]
        /// Latest 4 timeline entries for the Home page card, as JSON.
        #[qproperty(QString, timeline_preview)]
        /// Bumped whenever the Home card's summary (unread messages, missed calls,
        /// latest photo) changes for the watched phone.
        #[qproperty(i32, home_summary_revision)]
        /// What the rail's badges show: texts not read here and missed calls
        /// not looked at (for the phone shown), plus active notifications across
        /// all paired phones.
        #[qproperty(i32, unread_messages_badge)]
        #[qproperty(i32, missed_calls_badge)]
        #[qproperty(i32, notifications_badge)]
        /// What's waiting on each device, texts and missed calls together:
        /// `{ "<device ID>": count }`, left out when none.
        #[qproperty(QString, device_badges)]
        /// Continuity Camera state (in-flight request and fallback paste prompt).
        #[qproperty(bool, continuity_camera_busy)]
        #[qproperty(QString, continuity_camera_status)]
        #[qproperty(bool, continuity_paste_prompt_visible)]
        #[qproperty(QString, continuity_paste_prompt_title)]
        #[qproperty(QString, continuity_paste_prompt_body)]
        /// Command Palette state and latest open latency measurement.
        #[qproperty(bool, command_palette_open)]
        #[qproperty(QString, command_palette_results)]
        #[qproperty(f64, command_palette_open_ms)]
        /// Local storage and retention counts/sizes for Settings → Data & storage, as JSON.
        #[qproperty(QString, data_retention_summary)]
        /// LocalSend LAN sharing state and discovered peers (`[{ id, alias, deviceModel, deviceType, fingerprint, ip, port, protocol }]`).
        #[qproperty(bool, localsend_enabled)]
        #[qproperty(bool, localsend_receiving)]
        #[qproperty(QString, localsend_peers_json)]
        /// Slide-out edge Shelf state and JSON items (`""` while closed so nothing runs while hidden).
        #[qproperty(bool, shelf_open)]
        #[qproperty(QString, shelf_items)]
        /// The Shelf opened over a full-screen app, so it doesn't take focus
        /// (that can minimise a game) until search or an edit needs the keyboard.
        #[qproperty(bool, shelf_no_activate, cxx_name = "shelfNoActivate")]
        /// Compact tray media flyout state.
        #[qproperty(bool, media_flyout_open, cxx_name = "mediaFlyoutOpen")]
        #[qproperty(bool, media_flyout_hover, cxx_name = "mediaFlyoutHover")]
        #[qproperty(bool, media_flyout_no_activate, cxx_name = "mediaFlyoutNoActivate")]
        #[qproperty(i32, media_flyout_revision, cxx_name = "mediaFlyoutRevision")]
        /// Screen-edge file drop pill state (created only while dragging or confirming a drop).
        #[qproperty(bool, edge_drop_open)]
        #[qproperty(bool, edge_drop_hovering)]
        #[qproperty(bool, edge_drop_sent)]
        #[qproperty(bool, edge_drop_online)]
        #[qproperty(bool, edge_drop_open_on_device)]
        #[qproperty(i32, edge_drop_file_count)]
        #[qproperty(QString, edge_drop_phone_name)]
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
        /// Opens the Now playing flyout (e.g. from the Island's context menu).
        #[qinvokable]
        #[cxx_name = "openNowPlaying"]
        fn open_now_playing(self: Pin<&mut AppController>);
        /// The Island's transfer close menu, at `(x, y)` in its window:
        /// `"hide"`, `"cancel"`, or `""` when dismissed.
        #[qinvokable]
        fn show_island_transfer_menu(self: &AppController, x: i32, y: i32) -> QString;

        /// Enables or disables LocalSend LAN discovery and file sharing.
        #[qinvokable]
        fn toggle_localsend(self: Pin<&mut AppController>, enabled: bool);
        /// Triggers an immediate LocalSend multicast/HTTP discovery announcement.
        #[qinvokable]
        fn refresh_localsend(self: Pin<&mut AppController>);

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

        /// Hides the Shelf panel and releases its cached items.
        #[qinvokable]
        fn close_shelf(self: Pin<&mut AppController>);
        /// Recomputes the Shelf items while the Shelf is open.
        #[qinvokable]
        fn refresh_shelf(self: Pin<&mut AppController>);
        /// Opens the Shelf from the hover trigger, without taking focus; does
        /// nothing over a full-screen app or game (Windows).
        #[qinvokable]
        fn open_shelf_from_edge(self: Pin<&mut AppController>);
        /// The work area of the screen the rectangle overlaps most, as JSON
        /// `[x, y, width, height]` in Qt's logical pixels (the primary screen's
        /// when it overlaps none).
        #[qinvokable]
        fn shelf_work_area(self: &AppController, x: i32, y: i32, width: i32, height: i32) -> QString;
        /// The primary screen's edge area and the pointer, as JSON
        /// `[x, y, width, height, pointerX, pointerY]`; empty off Windows and
        /// while a full-screen app or game is in front.
        #[qinvokable]
        fn shelf_edge_sample(self: &AppController) -> QString;
        /// Styles the Shelf window as an overlay: a layer-shell surface on Linux, a
        /// floating panel on macOS.
        #[qinvokable]
        fn style_shelf_window(self: &AppController);
        /// Closes the Shelf on a click outside it while it's open without focus
        /// (over a full-screen app, or Windows refused it focus). Windows only.
        #[qinvokable]
        fn set_shelf_watching_outside(self: &AppController, watching: bool);
        /// Whether a mouse button is held now, so a press outside the Shelf
        /// closes it only once it lets go away from it: it may be a file
        /// dragged in from another app (#1324). Windows only.
        #[qinvokable]
        fn shelf_pointer_held(self: &AppController) -> bool;
        /// Sends what's dropped on the Shelf to this paired device from now on,
        /// remembered on this PC (#1167).
        #[qinvokable]
        fn set_shelf_device(self: Pin<&mut AppController>, device: &QString);
        /// Closes the tray media flyout. `from_focus_loss` prevents an immediate
        /// tray click from reopening the flyout that focus loss just closed.
        #[qinvokable]
        #[cxx_name = "closeMediaFlyout"]
        fn close_media_flyout(self: Pin<&mut AppController>, from_focus_loss: bool);
        /// Where a `width` x `height` media flyout goes next to the tray icon, as
        /// `{x, y}` in logical pixels (an empty map when the tray's place is unknown).
        #[qinvokable]
        #[cxx_name = "mediaFlyoutPosition"]
        fn media_flyout_position(self: &AppController, width: i32, height: i32) -> QMap_QString_QVariant;
        /// Moves the native media flyout window next to the tray icon on the
        /// tray's monitor (Windows; elsewhere the logical position is enough).
        #[qinvokable]
        #[cxx_name = "positionMediaFlyout"]
        fn position_media_flyout(self: &AppController, width: i32, height: i32);
        /// Promotes a no-activate media flyout to focused after the user clicks it.
        #[qinvokable]
        #[cxx_name = "activateMediaFlyout"]
        fn activate_media_flyout(self: Pin<&mut AppController>);
        /// Styles and positions the floating screen-edge drop pill window without stealing focus.
        #[qinvokable]
        fn style_edge_drop_window(self: &AppController);
        /// Closes the screen-edge drop pill window once its slide-out animation completes.
        #[qinvokable]
        fn finish_edge_drop_close(self: Pin<&mut AppController>);
        /// Starts a native OS drag-out operation for a Shelf item (photo, screenshot, clip, or file).
        #[qinvokable]
        fn start_shelf_drag(
            self: &AppController,
            kind: &QString,
            id_or_path: &QString,
            text: &QString,
        ) -> bool;
        /// Sends files, images, links, or text dropped onto the Shelf to the active phone.
        #[qinvokable]
        fn drop_to_shelf(self: &AppController, device: &QString, urls: &QList_QVariant, text: &QString);
        /// Opens, reveals, saves, or copies a Shelf item.
        #[qinvokable]
        fn activate_shelf_item(self: &AppController, kind: &QString, action: &QString, id_or_path: &QString);

        /// Asks a paired device to ring (or stop).
        #[qinvokable]
        fn ring(self: Pin<&mut AppController>, device: &QString, on: bool);
        /// Stops this PC ringing.
        #[qinvokable]
        fn stop_ringing(self: Pin<&mut AppController>);
        /// Allows a paired phone to control this PC's mouse and keyboard (from
        /// the one-time prompt sheet).
        #[qinvokable]
        fn allow_remote_input(self: Pin<&mut AppController>, device: &QString);
        /// Dismisses the one-time remote input prompt without enabling the toggle.
        #[qinvokable]
        fn dismiss_remote_prompt(self: Pin<&mut AppController>);
        /// Allows a paired phone to view this PC's screen for the current session only.
        #[qinvokable]
        fn allow_pc_mirror_once(self: Pin<&mut AppController>, device: &QString);
        /// Allows a paired phone to view this PC's screen and enables `pc_mirror` for that device.
        #[qinvokable]
        fn allow_pc_mirror_device(self: Pin<&mut AppController>, device: &QString);
        /// Dismisses the reverse-mirror consent prompt without allowing screen capture.
        #[qinvokable]
        fn dismiss_pc_mirror_prompt(self: Pin<&mut AppController>);
        /// Plays this PC's sound on the phone that asked, this time.
        #[qinvokable]
        fn allow_pc_audio_once(self: Pin<&mut AppController>, device: &QString);
        /// Plays this PC's sound on the phone that asked, and lets it start that itself from now on.
        #[qinvokable]
        fn allow_pc_audio_device(self: Pin<&mut AppController>, device: &QString);
        /// Turns down a phone's ask to play this PC's sound.
        #[qinvokable]
        fn dismiss_pc_audio_prompt(self: Pin<&mut AppController>);
        /// Immediately stops sharing this PC's screen with any phone.
        #[qinvokable]
        fn stop_pc_mirror(self: Pin<&mut AppController>);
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
        /// The Bluetooth link was turned on, or "Turn on Bluetooth": turns
        /// this PC's Bluetooth on if it's off, and looks for phones now.
        #[qinvokable]
        #[cxx_name = "turnOnBluetoothLink"]
        fn turn_on_bluetooth_link(self: &AppController);
        /// "Pair over Bluetooth": opens the system's Bluetooth settings.
        #[qinvokable]
        #[cxx_name = "pairOverBluetooth"]
        fn pair_over_bluetooth(self: &AppController);
        /// Settings is back in front: the Bluetooth link looks again.
        #[qinvokable]
        #[cxx_name = "recheckBluetoothLink"]
        fn recheck_bluetooth_link(self: &AppController);
        /// Shows phone `device_id`'s signal while Settings is open ("At the
        /// desk"); "" stops.
        #[qinvokable]
        #[cxx_name = "setProximityCalibrating"]
        fn set_proximity_calibrating(self: &AppController, device_id: &QString);
        /// This build's release notes and the ones before, as JSON (#461).
        #[qinvokable]
        #[cxx_name = "whatsNew"]
        fn whats_new(self: &AppController) -> QString;
        /// What's new was closed: all of this build's notes are seen.
        #[qinvokable]
        #[cxx_name = "markWhatsNewSeen"]
        fn mark_whats_new_seen(self: Pin<&mut AppController>);
        /// Opens What's new.
        #[qinvokable]
        #[cxx_name = "openWhatsNew"]
        fn open_whats_new(self: Pin<&mut AppController>);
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

        /// Sends what's copied on this PC to a device.
        #[qinvokable]
        #[cxx_name = "sendClipboard"]
        fn send_clipboard(self: &AppController, device: &QString);
        /// Sends an item from local clipboard history to a device (or queues it when offline).
        #[qinvokable]
        fn send_clipboard_history(self: &AppController, device: &QString, id: &QString);
        /// Copies an item from local clipboard history back to the PC clipboard.
        #[qinvokable]
        fn copy_clipboard_history(self: &AppController, id: &QString) -> bool;
        /// Copies an item from local clipboard history (or uses the live clip when `id` is empty)
        /// and pastes it into the previously active external window (#1414).
        /// Returns `"pasted"`, `"copied"` (copy-only fallback), or `""` on failure.
        #[qinvokable]
        #[cxx_name = "pasteClipboardHistory"]
        fn paste_clipboard_history(self: &AppController, id: &QString) -> QString;
        /// Records the current external foreground window as the Shelf's paste target (#1414).
        #[qinvokable]
        #[cxx_name = "noteShelfTarget"]
        fn note_shelf_target(self: &AppController);
        /// Pins or unpins an item in local clipboard history.
        #[qinvokable]
        fn pin_clipboard_history(self: &AppController, id: &QString, pinned: bool);
        /// Moves a pinned clipboard item before another pin, or to the end when `before_id` is empty.
        #[qinvokable]
        fn move_pinned_clipboard_history(self: &AppController, id: &QString, before_id: &QString);
        /// Edits the text of one saved clipboard item.
        #[qinvokable]
        fn edit_clipboard_history_text(self: &AppController, id: &QString, text: &QString);
        /// Clears recent clipboard history while keeping pinned items.
        #[qinvokable]
        fn clear_clipboard_history_range(self: &AppController, minutes: i32);

        /// Saves incognito and the history limits, deleting what they leave out.
        #[qinvokable]
        fn apply_clipboard_history_policy(
            self: Pin<&mut AppController>,
            incognito: bool,
            items: i32,
            seconds: i32,
        );
        /// How many saved clips those limits would delete now (`-1` before the
        /// core is up), so Settings can ask first.
        #[qinvokable]
        fn clipboard_history_policy_removes(self: &AppController, items: i32, seconds: i32) -> i32;
        /// Deletes one item from local clipboard history.
        #[qinvokable]
        fn delete_clipboard_history(self: &AppController, id: &QString);
        /// Clears all items from local clipboard history.
        #[qinvokable]
        fn clear_clipboard_history(self: &AppController);
        /// Clears local clipboard history but keeps pinned clips (#1303).
        #[qinvokable]
        fn clear_unpinned_clipboard_history(self: &AppController);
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

        /// Starts a Continuity Camera capture (`"photo"` or `"scan"`) on the active phone.
        #[qinvokable]
        fn start_continuity_camera(self: &AppController, mode: &QString);
        /// Cancels an active Continuity Camera capture request.
        #[qinvokable]
        fn cancel_continuity_camera(self: &AppController);
        /// Pastes the captured Continuity Camera image into the current external window.
        #[qinvokable]
        fn confirm_continuity_paste(self: &AppController);
        /// Dismisses the missing-window paste confirmation prompt, keeping the image on the clipboard.
        #[qinvokable]
        fn dismiss_continuity_paste(self: &AppController);

        /// Opens the Command Palette and populates initial results from local state.
        #[qinvokable]
        fn open_command_palette(self: Pin<&mut AppController>);
        /// Closes the Command Palette.
        #[qinvokable]
        fn close_command_palette(self: Pin<&mut AppController>);
        /// Updates the Command Palette search results for `query`.
        #[qinvokable]
        fn search_command_palette(self: Pin<&mut AppController>, query: &QString);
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

        /// Re-reads whether Windows shows this app's notifications (the user
        /// may have changed it in Settings).
        #[qinvokable]
        #[cxx_name = "refreshToastsEnabled"]
        fn refresh_toasts_enabled(self: Pin<&mut AppController>);

        /// Opens the Connection Doctor and checks the connection.
        #[qinvokable]
        fn run_doctor(self: Pin<&mut AppController>);
        /// Runs one of the Doctor's fixes ("firewall", "network-settings",
        /// "reconnect"), then checks again.
        #[qinvokable]
        fn doctor_fix(self: Pin<&mut AppController>, fix: &QString);
        /// Measures the round trip and speed to each connected device (#726);
        /// the results land in `link_test_results`.
        #[qinvokable]
        fn test_connection(self: Pin<&mut AppController>);

        /// Checks for an update now and says what it found.
        #[qinvokable]
        fn check_for_updates(self: Pin<&mut AppController>);
        /// Downloads and installs the update found.
        #[qinvokable]
        fn install_update(self: Pin<&mut AppController>);

        /// The folder with the app's logs, as a file URL.
        #[qinvokable]
        fn logs_url(self: &AppController) -> QString;

        /// The end of the app's log, for the log viewer: the lines holding `filter`.
        #[qinvokable]
        #[cxx_name = "readLog"]
        fn read_log(self: &AppController, filter: &QString) -> QString;

        /// Opens a paired phone's storage sync root in File Explorer.
        #[qinvokable]
        fn open_phone_storage(self: &AppController, device: &QString);
        /// Tells the event-driven Home summary which phone the Home page is showing (`""` when hidden).
        #[qinvokable]
        fn watch_home_summary(self: &AppController, device: &QString);
        /// Counts the rail's badges for this phone ("" for none).
        #[qinvokable]
        #[cxx_name = "watchBadges"]
        fn watch_badges(self: &AppController, device: &QString);
        /// The Calls page is showing (or not).
        #[qinvokable]
        #[cxx_name = "setCallsOpen"]
        fn set_calls_open(self: &AppController, open: bool);
        /// The Notifications page is on screen (or not): what it shows is looked at (#1104).
        #[qinvokable]
        #[cxx_name = "setNotificationsOpen"]
        fn set_notifications_open(self: &AppController, open: bool);
        /// Glanceable Home summary for `device` as JSON.
        #[qinvokable]
        fn home_summary(self: &AppController, device: &QString) -> QString;
        /// Releases idle UI caches and trims the working set when closed to tray.
        #[qinvokable]
        fn trim_working_set(self: &AppController);

        /// Recomputes `data_retention_summary` from local stores and disk caches.
        #[qinvokable]
        fn refresh_data_retention(self: Pin<&mut AppController>);
        #[qinvokable]
        fn relay_snapshot(self: &AppController) -> QString;
        #[qinvokable]
        fn edit_relay(self: &AppController, url: &QString, action: &QString) -> QString;
        #[qinvokable]
        fn check_relays(self: Pin<&mut AppController>);
        #[qinvokable]
        fn network_interfaces(self: &AppController) -> QString;
        #[qinvokable]
        fn select_relay_interface(self: Pin<&mut AppController>, name: &QString) -> QString;
        /// Clears local notification history (in-memory, on-disk JSON, and cached notification images).
        #[qinvokable]
        fn clear_notification_history(self: Pin<&mut AppController>);
        /// Clears cached SMS/MMS threads, chat threads/messages, and downloaded attachment files.
        #[qinvokable]
        fn clear_message_cache(self: Pin<&mut AppController>);
        /// Clears cached photo thumbnails and viewer files on disk (without touching phone photos).
        #[qinvokable]
        fn clear_photo_thumbnails(self: Pin<&mut AppController>);
        /// Clears received file transfer history records (without deleting saved files in Downloads).
        #[qinvokable]
        fn clear_received_file_history(self: Pin<&mut AppController>);
        /// Clears all local histories and caches across all 6 categories while keeping paired devices and settings intact.
        #[qinvokable]
        fn clear_everything(self: Pin<&mut AppController>);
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
        /// A click outside the Shelf, or another window coming to the front,
        /// while it's open without focus. The Shelf decides whether to close:
        /// a press may be a file being dragged into it (#1324).
        #[qsignal]
        #[cxx_name = "shelfPressedAway"]
        fn shelf_pressed_away(self: Pin<&mut AppController>);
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
        /// Show the Connection Doctor.
        #[qsignal]
        fn doctor_requested(self: Pin<&mut AppController>);
        /// Show Share by QR code (#1229).
        #[qsignal]
        fn web_share_requested(self: Pin<&mut AppController>);
        /// Show What's new.
        #[qsignal]
        #[cxx_name = "whatsNewRequested"]
        fn whats_new_requested(self: Pin<&mut AppController>);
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
        /// Pointer left the tray icon while the flyout was opened on hover.
        #[qsignal]
        #[cxx_name = "mediaFlyoutHoverLeft"]
        fn media_flyout_hover_left(self: Pin<&mut AppController>);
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
    whats_new_pending: bool,
    toggles_revision: i32,
    phone_toggles_revision: i32,
    ringing_from: QString,
    ringing_devices: QStringList,
    system_dark: bool,
    reduce_motion: bool,
    power_saver: bool,
    wallpaper_colors: QString,
    system_accent: QString,
    phone_colors: QString,
    toasts_enabled: bool,
    version: QString,
    doctor_checks: QString,
    doctor_busy: bool,
    link_test_results: QString,
    link_test_busy: bool,
    can_update: bool,
    can_install_unattended: bool,
    update_version: QString,
    pc_beacon: QString,
    bluetooth_link_status: QString,
    update_busy: bool,
    update_progress: f64,
    update_status: QString,
    update_checked_at: f64,
    remote_prompt_device_id: QString,
    remote_prompt_device_name: QString,
    pc_mirror_prompt_device_id: QString,
    pc_mirror_prompt_device_name: QString,
    pc_mirror_prompt_camera: bool,
    pc_audio_prompt_device_id: QString,
    pc_audio_prompt_device_name: QString,
    pc_mirror_active: bool,
    pc_mirror_device_name: QString,
    pc_mirror_camera: bool,
    laser_active: bool,
    laser_x: f32,
    laser_y: f32,
    wake_adapter: QString,
    wake_state: QString,
    on_niri: bool,
    layer_shell_supported: bool,
    current_page: QString,
    current_device: i32,
    pending_dial: QString,
    clipboard_history: QString,
    clipboard_history_policy: QString,
    timeline_preview: QString,
    home_summary_revision: i32,
    unread_messages_badge: i32,
    missed_calls_badge: i32,
    notifications_badge: i32,
    device_badges: QString,
    continuity_camera_busy: bool,
    continuity_camera_status: QString,
    continuity_paste_prompt_visible: bool,
    continuity_paste_prompt_title: QString,
    continuity_paste_prompt_body: QString,
    command_palette_open: bool,
    command_palette_results: QString,
    command_palette_open_ms: f64,
    data_retention_summary: QString,
    retention_refresh: RetentionRefresh,
    relay_probes: QString,
    relay_check_busy: bool,
    relay_check_generation: u64,
    relay_check_task: Option<tokio::task::AbortHandle>,
    localsend_enabled: bool,
    localsend_receiving: bool,
    localsend_peers_json: QString,
    shelf_open: bool,
    shelf_items: QString,
    shelf_no_activate: bool,
    /// When the Shelf last closed, so the tray click that took its focus away
    /// (and closed it) doesn't open it again on the way up.
    shelf_closed_at: Option<std::time::Instant>,
    media_flyout_open: bool,
    media_flyout_hover: bool,
    media_flyout_no_activate: bool,
    media_flyout_revision: i32,
    media_flyout_closed_at: Option<std::time::Instant>,
    edge_drop_open: bool,
    edge_drop_hovering: bool,
    edge_drop_sent: bool,
    edge_drop_online: bool,
    edge_drop_open_on_device: bool,
    edge_drop_file_count: i32,
    edge_drop_phone_name: QString,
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
    /// Now playing was opened from the media tray icon, so it goes next to
    /// that icon instead of the main one.
    #[cfg(windows)]
    media_flyout_from_media_tray: bool,
}

/// The controller's thread handle, so other threads (second launch) can
/// reach it.
static CONTROLLER: OnceLock<Mutex<Option<CxxQtThread<qobject::AppController>>>> = OnceLock::new();
static SHELF_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static QUIT_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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

/// Whether the slide-out Shelf panel is currently open.
pub fn is_shelf_open() -> bool {
    SHELF_OPEN.load(Ordering::Relaxed)
}

/// Toggles the slide-out Shelf panel from any thread (Command Palette, tray, or hotkey).
pub fn toggle_shelf_from_anywhere() {
    if let Some(qt) = controller() {
        let _ = qt.queue(|object| object.toggle_shelf());
    }
}

/// Downloads and starts the update (from the app or its notification),
/// showing how far the download is. The app quits for the installer only
/// once the download is checked; until then it keeps working.
pub fn install_update_in_background() {
    let Some(qt) = controller() else { return };
    let started = qt.queue(|mut object| {
        if object.update_busy {
            return;
        }
        object.as_mut().set_update_busy(true);
        object.as_mut().set_update_progress(-1.0);
        object.as_mut().set_update_status(QString::from(&tr!("App", "Downloading the update…")));
        let qt = object.qt_thread();
        let spawned = nectarlink_core::threads::spawn("update-install", move || {
            let progress_qt = qt.clone();
            // A panic would leave the update busy until a restart: it's a failure.
            let result = std::panic::catch_unwind(move || {
                crate::updater::install(move |done, total| {
                    let fraction =
                        if total > 0 { (done as f64 / total as f64).clamp(0.0, 1.0) } else { -1.0 };
                    let text = if total > 0 {
                        tr!("App", "Downloading the update · %1 of %2", megabytes(done), megabytes(total))
                    } else {
                        tr!("App", "Downloading the update…")
                    };
                    let _ = progress_qt.queue(move |mut object| {
                        object.as_mut().set_update_progress(fraction);
                        object.as_mut().set_update_status(QString::from(&text));
                    });
                })
            })
            .unwrap_or_else(|_| Err(tr!("App", "The update couldn't be installed. Try again.")));
            let _ = qt.queue(move |mut object| match result {
                Ok(()) => {
                    object.as_mut().set_update_progress(-1.0);
                    object.as_mut().set_update_status(QString::from(&tr!(
                        "App",
                        "Installing. NectarLink reopens by itself."
                    )));
                }
                Err(message) => {
                    object.as_mut().set_update_busy(false);
                    object.as_mut().set_update_progress(-1.0);
                    object.as_mut().set_update_status(QString::default());
                    object.toast(QString::from(&message));
                }
            });
        });
        if spawned.is_none() {
            object.as_mut().set_update_busy(false);
            object.as_mut().set_update_progress(-1.0);
            object.as_mut().set_update_status(QString::default());
            object.toast(QString::from(&tr!("App", "The update couldn't be installed. Try again.")));
        }
    });
    if started.is_err() {
        tracing::warn!("can't start the update");
    }
}

/// `12.3 MB`, for download progress.
fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

/// Runs a Doctor fix (if any), then the checks, off the UI thread; the
/// findings land in `doctor_checks`.
fn diagnose_in_background(mut object: Pin<&mut qobject::AppController>, fix: Option<String>) {
    if object.doctor_busy {
        return;
    }
    object.as_mut().set_doctor_busy(true);
    let qt = object.qt_thread();
    let spawned = std::thread::Builder::new().name("doctor".into()).spawn(move || {
        if let Some(fix) = fix {
            crate::doctor::fix(&fix);
            // A reconnect needs a moment to show.
            if fix == "reconnect" {
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let checks = std::panic::catch_unwind(|| crate::doctor::diagnose(&crate::doctor::gather(), now))
            .unwrap_or_default();
        let json = serde_json::to_string(&checks).unwrap_or_else(|_| "[]".into());
        let _ = qt.queue(move |mut object| {
            object.as_mut().set_doctor_checks(QString::from(&json));
            object.set_doctor_busy(false);
        });
    });
    if spawned.is_err() {
        object.set_doctor_busy(false);
    }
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

/// Sets the rail's badges (from any thread).
pub(crate) fn show_badges(texts: u32, missed: u32, notifications: u32, devices: &str) {
    let devices = devices.to_owned();
    if let Some(qt) = controller() {
        let _ = qt.queue(move |mut object| {
            object.as_mut().set_device_badges(QString::from(&devices));
            object.as_mut().set_unread_messages_badge(texts as i32);
            object.as_mut().set_missed_calls_badge(missed as i32);
            object.as_mut().set_notifications_badge(notifications as i32);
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

/// Finds out whether this copy updates itself (on Linux, by asking the package
/// managers), away from the GUI thread, and tells Settings.
fn spawn_update_support_refresh(qt: CxxQtThread<qobject::AppController>) {
    core_host::host().runtime.spawn_blocking(move || {
        let can_update = crate::updater::can_update();
        let note = crate::updater::external_update_note();
        let _ = qt.queue(move |mut object| {
            if *object.can_update() != can_update {
                object.as_mut().set_can_update(can_update);
            }
            if let Some(note) = note {
                object.as_mut().set_update_status(QString::from(&note));
            }
        });
    });
}

#[derive(Default)]
struct RetentionRefresh {
    scheduled: bool,
    running: bool,
    pending: bool,
}

impl RetentionRefresh {
    fn schedule(&mut self) -> bool {
        !std::mem::replace(&mut self.scheduled, true)
    }

    fn start(&mut self) -> bool {
        self.pending = self.running;
        self.running = true;
        !self.pending
    }

    fn finish(&mut self) -> bool {
        self.running = false;
        std::mem::take(&mut self.pending)
    }
}

fn spawn_data_retention_refresh(qt: CxxQtThread<qobject::AppController>) {
    core_host::spawn(async move {
        let summary = tokio::task::spawn_blocking(compute_data_retention_json).await;
        let _ = qt.queue(move |mut object| {
            if let Ok(summary) = summary {
                let q = QString::from(&summary);
                if *object.data_retention_summary() != q {
                    object.as_mut().set_data_retention_summary(q);
                }
            }
            if object.as_mut().rust_mut().retention_refresh.finish() {
                object.refresh_data_retention();
            }
        });
    });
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
        self.as_mut().set_layer_shell_supported(layer_shell_available());
        self.as_mut().set_notifications_paused(crate::notifications::paused());
        self.as_mut()
            .set_whats_new_pending(nectarlink_core::whats_new::pending(&crate::core_host::host().data_dir));
        self.as_mut().set_current_page(QString::from("home"));
        // Queued: Rust also changes the selection, from inside refresh.
        self.as_mut()
            .connect_current_device_changed(
                |c| c.remember_selected(),
                cxx_qt::ConnectionType::QueuedConnection,
            )
            .release();
        // On Linux, whether this copy updates itself takes a package manager
        // query: until it's answered, off this thread, it's taken to update.
        let can_update = crate::updater::can_update_known();
        self.as_mut().set_can_update(can_update.unwrap_or(true));
        self.as_mut().set_can_install_unattended(crate::updater::can_install_unattended());
        if can_update.is_some() {
            if let Some(note) = crate::updater::external_update_note() {
                self.as_mut().set_update_status(QString::from(&note));
            }
        } else {
            spawn_update_support_refresh(self.qt_thread());
        }
        self.as_mut().set_update_checked_at(crate::updater::last_checked() as f64);
        // Nothing downloading yet (0 would show an empty bar).
        self.as_mut().set_update_progress(-1.0);
        self.as_mut().refresh_clipboard_history_policy();
        self.as_mut().set_clipboard_history(QString::from(&crate::clipboard::history_json()));
        self.as_mut().set_timeline_preview(QString::from(&super::timeline::preview_json()));
        self.as_mut().set_command_palette_results(QString::from("[]"));
        self.as_mut().set_data_retention_summary(QString::default());
        self.as_mut().set_localsend_peers_json(QString::from("[]"));
        self.as_mut().set_shelf_items(QString::default());
        let initial_phone_colors = core_host::host().hub.read(|s| phone_colors_json(&s.devices));
        self.as_mut().set_phone_colors(QString::from(&initial_phone_colors));
        // On Linux, whether notifications show is asked off this thread:
        // until it's answered, they're taken to, so no warning flashes up.
        self.as_mut().set_toasts_enabled(true);
        self.as_mut().refresh_appearance();
        self.as_mut().refresh_localsend_state();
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
        // Laser pointer moves arrive at display refresh rate and only drive the
        // laser overlay, so they don't fan out into the full controller refresh.
        super::subscribe(qt.clone(), Changes::LASER, Self::refresh_laser);
        super::subscribe(qt.clone(), Changes::UPDATE, |mut object| {
            // Its name for people: "0.1.5", or "Nightly 7 (Amber Clover)".
            let version = crate::updater::available().map(|u| u.title()).unwrap_or_default();
            object.as_mut().set_update_version(QString::from(&version));
            object.as_mut().set_update_checked_at(crate::updater::last_checked() as f64);
        });
        super::subscribe(qt.clone(), Changes::CLIPBOARD, |mut object| {
            object.as_mut().refresh_clipboard_history_policy();
            let json = crate::clipboard::history_json();
            object.as_mut().set_clipboard_history(QString::from(&json));
            let preview_q = QString::from(&super::timeline::preview_json());
            if *object.timeline_preview() != preview_q {
                object.as_mut().set_timeline_preview(preview_q);
            }
            if object.shelf_open {
                let shelf = compute_shelf_items_json(object.current_device);
                object.set_shelf_items(QString::from(&shelf));
            }
        });
        super::subscribe(
            qt.clone(),
            Changes::TIMELINE | Changes::DEVICES | Changes::STATUS | Changes::CAPABILITIES,
            |mut object| {
                let preview_q = QString::from(&super::timeline::preview_json());
                if *object.timeline_preview() != preview_q {
                    object.as_mut().set_timeline_preview(preview_q);
                }
                if object.shelf_open {
                    let shelf = compute_shelf_items_json(object.current_device);
                    object.set_shelf_items(QString::from(&shelf));
                }
            },
        );
        super::subscribe(qt.clone(), Changes::PHOTOS, |object| {
            if object.shelf_open {
                let shelf = compute_shelf_items_json(object.current_device);
                object.set_shelf_items(QString::from(&shelf));
            }
        });
        // Progress comes about five times a second per transfer, and each rebuild
        // lists the Downloads folder, so only a change the Shelf shows rebuilds it.
        super::subscribe(qt.clone(), Changes::TRANSFERS, |object| {
            if object.shelf_open && shelf_transfers_changed() {
                let shelf = compute_shelf_items_json(object.current_device);
                object.set_shelf_items(QString::from(&shelf));
            }
        });
        super::subscribe(qt.clone(), Changes::CONTINUITY, Self::refresh_continuity);
        super::subscribe(qt.clone(), Changes::PALETTE, Self::refresh_palette);
        super::subscribe(qt.clone(), Changes::LOCALSEND | Changes::STATUS, Self::refresh_localsend_state);
        // Listen to retention-affecting changes, but only refresh while Settings is
        // open (SettingsPage refreshes on demand when opened).
        super::subscribe(
            qt.clone(),
            Changes::DATA_RETENTION
                | Changes::CLIPBOARD
                | Changes::TIMELINE
                | Changes::HISTORY
                | Changes::MESSAGES
                | Changes::PHOTOS,
            |mut object| {
                if String::from(&object.current_page) == "settings"
                    && object.as_mut().rust_mut().retention_refresh.schedule()
                {
                    let qt = object.qt_thread();
                    core_host::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                        let _ = qt.queue(|mut object| {
                            object.as_mut().rust_mut().retention_refresh.scheduled = false;
                            if String::from(&object.current_page) == "settings" {
                                object.refresh_data_retention();
                            }
                        });
                    });
                }
            },
        );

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
            let _ = qt.queue(|mut object| {
                #[cfg(windows)]
                {
                    object.as_mut().rust_mut().media_flyout_from_media_tray = true;
                }
                object.as_mut().open_media_flyout(false);
            });
            return;
        }
        Event::HoverOpen => {
            let _ = qt.queue(|mut object| {
                // Beside the media icon, unless it's already open by the
                // main one: it stays where it is rather than jump.
                #[cfg(windows)]
                {
                    if !object.media_flyout_open {
                        object.as_mut().rust_mut().media_flyout_from_media_tray = true;
                    }
                }
                object.as_mut().open_media_flyout(true);
            });
            return;
        }
        Event::HoverClose => {
            let _ = qt.queue(|object| {
                if object.media_flyout_open && object.media_flyout_hover {
                    object.media_flyout_hover_left();
                }
            });
            return;
        }
        Event::Click(action) => {
            // Playing or pausing from the icon while Now playing is open on
            // hover keeps it open to show the change: leaving the icon no
            // longer closes it, a click elsewhere does.
            let _ = qt.queue(|mut object| {
                if object.media_flyout_open && object.media_flyout_hover {
                    object.as_mut().set_media_flyout_hover(false);
                }
            });
            match action {
                TrayClickAction::PlayPause | TrayClickAction::Previous | TrayClickAction::Next => {
                    Event::Click(action)
                }
                TrayClickAction::PlayerApp => {
                    open_player_app(qt, true);
                    return;
                }
                // Now playing opens beside this icon.
                TrayClickAction::Flyout => {
                    let _ = qt.queue(|mut object| {
                        #[cfg(windows)]
                        {
                            if !object.media_flyout_open {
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
                let _ = qt.queue(|object| object.open_media_flyout(true));
            }
        }
        tray::TrayEvent::HoverClose => {
            let _ = qt.queue(|object| {
                if object.media_flyout_open && object.media_flyout_hover {
                    object.media_flyout_hover_left();
                }
            });
        }
        tray::TrayEvent::Wheel(steps) => {
            if crate::settings::tray_wheel() == crate::settings::TrayWheelAction::Volume {
                crate::media::adjust_volume_current(steps);
            }
        }
        tray::TrayEvent::NowPlaying => {
            let _ = qt.queue(|object| object.open_media_flyout(false));
        }
        tray::TrayEvent::FlyoutDismiss => {
            let _ = qt.queue(|object| {
                if object.media_flyout_open {
                    object.close_media_flyout(true);
                }
            });
        }
        tray::TrayEvent::CommandPalette => open_command_palette(qt),
        tray::TrayEvent::Shelf => {
            let _ = qt.queue(|object| object.toggle_shelf());
        }
        tray::TrayEvent::ShelfDismiss => {
            let _ = qt.queue(|object| {
                if object.shelf_open {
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
        tray::TrayEvent::AppearanceChanged => {
            let _ = qt.queue(|object| object.refresh_appearance());
        }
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
        TrayClickAction::Flyout => {
            let _ = qt.queue(|object| object.toggle_media_flyout());
        }
        TrayClickAction::Shelf => {
            let _ = qt.queue(|object| object.toggle_shelf());
        }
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
        TrayClickAction::PlayerApp => open_player_app(qt, false),
        TrayClickAction::Menu | TrayClickAction::None => {}
    }
}

/// Open the player's app, from a tray icon (#1100): a player on this PC
/// opens or comes to the front; a phone's, or one this PC can't open, shows
/// Now playing, beside the media icon when the click came from there.
fn open_player_app(qt: &CxxQtThread<qobject::AppController>, from_media_tray: bool) {
    use crate::media_tray::{NowPlaying, PlayerApp, player_app};
    let now = crate::media::current_player().map(|player| NowPlaying::from_view(&player, None));
    match player_app(now.as_ref(), crate::media::can_open_app()) {
        PlayerApp::Pc { player_id, title } => {
            let qt = qt.clone();
            let _ = std::thread::Builder::new().name("open-player-app".into()).spawn(move || {
                if !crate::platform::media_sessions::open_app(&player_id, &title) {
                    show_now_playing(&qt, from_media_tray);
                }
            });
        }
        PlayerApp::NowPlaying => show_now_playing(qt, from_media_tray),
    }
}

/// Opens Now playing, beside the media icon when `from_media_tray` (Windows).
fn show_now_playing(qt: &CxxQtThread<qobject::AppController>, from_media_tray: bool) {
    let _ = qt.queue(move |mut object| {
        #[cfg(windows)]
        {
            if from_media_tray && !object.media_flyout_open {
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
    let results = crate::command_palette::open();
    let _ = qt.queue(move |mut object| {
        object.as_mut().set_command_palette_results(QString::from(&results));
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

/// Bumped per wallpaper refresh, so a slow, older one can't overwrite a
/// newer result.
static WALLPAPER_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Works out the wallpaper's colors on a worker thread (decoding a photo
/// takes a moment) and hands them to QML.
/// The accent pair QML reads (`AppController.systemAccent`).
fn accent_json(light: [u8; 3], dark: [u8; 3]) -> String {
    let hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
    serde_json::json!({ "light": hex(light), "dark": hex(dark) }).to_string()
}

fn refresh_wallpaper_colors(qt: CxxQtThread<qobject::AppController>) {
    let generation = WALLPAPER_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let spawned = std::thread::Builder::new().name("wallpaper-colors".into()).spawn(move || {
        let seed = platform::wallpaper::seed();
        tracing::debug!(seed = ?seed.map(|s| format!("#{:06X}", s.as_u32())), "wallpaper colors");
        let json = seed.map(|seed| crate::palette::scheme_json(seed).to_string());
        if WALLPAPER_GENERATION.load(Ordering::SeqCst) != generation {
            return;
        }
        let _ = qt.queue(move |object| {
            // Checked again here: a newer one may have finished in between.
            if WALLPAPER_GENERATION.load(Ordering::SeqCst) == generation {
                object.set_wallpaper_colors(QString::from(json.as_deref().unwrap_or_default()));
            }
        });
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't start reading the wallpaper's colors");
    }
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

fn phone_colors_json(devices: &[crate::state::DeviceView]) -> String {
    // One entry per name. When a phone was paired again (reinstalled, reset), an
    // old entry can share its name: the connected, most recently paired one
    // speaks for it, so its live colors (wallpaper, or the artwork playing) win.
    let mut ordered: Vec<&crate::state::DeviceView> = devices.iter().collect();
    ordered.sort_by_key(|d| (!matches!(d.link, LinkState::Online { .. }), std::cmp::Reverse(d.paired_at)));
    let mut seen_names = std::collections::HashSet::new();
    let deduped: Vec<&crate::state::DeviceView> = ordered
        .into_iter()
        .filter(|d| {
            let key = d.info.name.trim().to_lowercase();
            key.is_empty() || seen_names.insert(key)
        })
        .collect();
    if deduped.is_empty() {
        return serde_json::json!([{
            "id": "",
            "key": "phone",
            "name": "",
            "label": tr!("App", "My phone's colors"),
            "hasAccent": false,
            "scheme": serde_json::Value::Null,
        }])
        .to_string();
    }
    let multiple = deduped.len() > 1;
    let entries: Vec<serde_json::Value> = deduped
        .into_iter()
        .map(|d| {
            let effective_accent = d.info.accent.or_else(|| {
                devices
                    .iter()
                    .filter(|o| matches!(o.link, LinkState::Online { .. }))
                    .find(|o| {
                        o.info.name.trim().eq_ignore_ascii_case(d.info.name.trim()) && o.info.accent.is_some()
                    })
                    .or_else(|| {
                        devices.iter().find(|o| {
                            o.info.name.trim().eq_ignore_ascii_case(d.info.name.trim())
                                && o.info.accent.is_some()
                        })
                    })
                    .and_then(|o| o.info.accent)
            });
            let scheme = effective_accent.map(|argb| {
                let r = ((argb >> 16) & 0xFF) as u8;
                let g = ((argb >> 8) & 0xFF) as u8;
                let b = (argb & 0xFF) as u8;
                crate::palette::scheme_json(material_colors::color::Rgb::new(r, g, b))
            });
            let id_str = d.id.to_string();
            let key = if multiple { format!("phone:{id_str}") } else { "phone".to_owned() };
            let label = if multiple {
                tr!("App", "My phone's colors (%1)", d.info.name)
            } else {
                tr!("App", "My phone's colors")
            };
            serde_json::json!({
                "id": id_str,
                "key": key,
                "name": d.info.name,
                "label": label,
                "hasAccent": scheme.is_some(),
                "scheme": scheme,
            })
        })
        .collect();
    serde_json::Value::Array(entries).to_string()
}

fn ring_device(device: DeviceId, on: bool) {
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
        QString::from(&crate::quit::gather_json(self.update_busy))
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

    pub fn open_now_playing(self: Pin<&mut Self>) {
        self.open_media_flyout(false);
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

    /// The laser pointer overlay alone, for high-rate pointer moves, hides and
    /// disconnects without running the full controller refresh.
    fn refresh_laser(self: Pin<&mut Self>) {
        let laser = core_host::host().hub.read(|s| s.laser);
        self.apply_laser(laser);
    }

    fn apply_laser(mut self: Pin<&mut Self>, laser: Option<(DeviceId, f32, f32)>) {
        match laser {
            Some((_, x, y)) => {
                if self.laser_x.to_bits() != x.to_bits() {
                    self.as_mut().set_laser_x(x);
                }
                if self.laser_y.to_bits() != y.to_bits() {
                    self.as_mut().set_laser_y(y);
                }
                if !self.laser_active {
                    self.as_mut().set_laser_active(true);
                }
            }
            None => {
                if self.laser_active {
                    self.as_mut().set_laser_active(false);
                }
            }
        }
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
        let pc_beacon = hub.read(|s| s.own_beacon.map_or("", |b| b.as_str()));
        self.as_mut().set_pc_beacon(QString::from(pc_beacon));
        let bluetooth_link = hub.read(|s| s.bluetooth_link.map_or("", |b| b.as_str()));
        self.as_mut().set_bluetooth_link_status(QString::from(bluetooth_link));
        let current_idx = *self.current_device();
        let (
            status,
            devices,
            phone_colors,
            ringing,
            ringing_devices,
            online,
            current_is_online,
            caps_version,
            toggles_version,
            battery,
            remote_prompt,
            pc_mirror_prompt,
            pc_audio_prompt,
            pc_mirror_peer_name,
            laser,
            wake_adapter,
            wake_state,
            waiting_count,
        ) = hub.read(|s| {
            let ringing =
                s.ringing_from.map(|id| s.name_of(&id).unwrap_or_else(|| id.short())).unwrap_or_default();
            let ringing_devices = s.ringing_devices.iter().map(|id| QString::from(&id.to_string())).collect();
            let remote_prompt = s.remote_prompt.map(|id| {
                let name = s.name_of(&id).unwrap_or_else(|| id.short());
                (id.to_string(), name)
            });
            let pc_mirror_prompt = s.pc_mirror_prompt.as_ref().map(|(id, options)| {
                let name = s.name_of(id).unwrap_or_else(|| id.short());
                (id.to_string(), name, options.camera)
            });
            let pc_audio_prompt = s.pc_audio_prompt.map(|id| {
                let name = s.name_of(&id).unwrap_or_else(|| id.short());
                (id.to_string(), name)
            });
            let pc_mirror_peer_name =
                crate::pc_mirror::active_peer().map(|id| s.name_of(&id).unwrap_or_else(|| id.short()));
            let connected: Vec<_> =
                s.devices.iter().filter(|d| matches!(d.link, LinkState::Online { .. })).collect();
            let current_is_online = usize::try_from(current_idx)
                .ok()
                .and_then(|i| s.devices.get(i))
                .is_some_and(|d| matches!(d.link, LinkState::Online { .. }));
            let battery = tray_battery(&connected);
            let wake_adapter = s.wake.primary().map(|a| a.label.clone()).unwrap_or_default();
            let wake_state = s.wake.state_str();
            let phone_colors = phone_colors_json(&s.devices);
            let waiting_count = waiting_in_queue(s);
            (
                s.core_status(),
                s.devices.len(),
                phone_colors,
                ringing,
                ringing_devices,
                connected.len(),
                current_is_online,
                s.matrices_version,
                s.toggles_version,
                battery,
                remote_prompt,
                pc_mirror_prompt,
                pc_audio_prompt,
                pc_mirror_peer_name,
                s.laser,
                wake_adapter,
                wake_state,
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
        let phone_colors_q = QString::from(&phone_colors);
        if *self.phone_colors() != phone_colors_q {
            self.as_mut().set_phone_colors(phone_colors_q);
        }
        self.as_mut().set_ringing_from(QString::from(&ringing));
        self.as_mut().set_ringing_devices(ringing_devices);
        let (prompt_id, prompt_name) = remote_prompt.unwrap_or_default();
        self.as_mut().set_remote_prompt_device_id(QString::from(&prompt_id));
        self.as_mut().set_remote_prompt_device_name(QString::from(&prompt_name));
        let (mirror_prompt_id, mirror_prompt_name, mirror_prompt_camera) =
            pc_mirror_prompt.unwrap_or_default();
        self.as_mut().set_pc_mirror_prompt_device_id(QString::from(&mirror_prompt_id));
        self.as_mut().set_pc_mirror_prompt_device_name(QString::from(&mirror_prompt_name));
        self.as_mut().set_pc_mirror_prompt_camera(mirror_prompt_camera);
        let (audio_prompt_id, audio_prompt_name) = pc_audio_prompt.unwrap_or_default();
        self.as_mut().set_pc_audio_prompt_device_id(QString::from(&audio_prompt_id));
        self.as_mut().set_pc_audio_prompt_device_name(QString::from(&audio_prompt_name));
        self.as_mut().set_pc_mirror_active(pc_mirror_peer_name.is_some());
        self.as_mut().set_pc_mirror_device_name(QString::from(&pc_mirror_peer_name.unwrap_or_default()));
        self.as_mut().set_pc_mirror_camera(crate::pc_mirror::is_camera_active());
        self.as_mut().apply_laser(laser);
        self.as_mut().set_wake_adapter(QString::from(&wake_adapter));
        self.as_mut().set_wake_state(QString::from(wake_state));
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

    fn refresh_continuity(mut self: Pin<&mut Self>) {
        let view = crate::continuity_camera::view();
        self.as_mut().set_continuity_camera_busy(view.busy);
        self.as_mut().set_continuity_camera_status(QString::from(&view.status));
        self.as_mut().set_continuity_paste_prompt_visible(view.paste_prompt_visible);
        self.as_mut().set_continuity_paste_prompt_title(QString::from(&view.paste_prompt_title));
        self.as_mut().set_continuity_paste_prompt_body(QString::from(&view.paste_prompt_body));
    }

    fn refresh_palette(mut self: Pin<&mut Self>) {
        let was_open = self.command_palette_open;
        let is_open = crate::command_palette::is_open();
        self.as_mut().set_command_palette_open(is_open);
        self.as_mut().set_command_palette_open_ms(crate::command_palette::last_open_ms());
        if is_open && !was_open {
            let results = crate::command_palette::search("");
            self.as_mut().set_command_palette_results(QString::from(&results));
        }
    }

    fn refresh_localsend_state(mut self: Pin<&mut Self>) {
        let (enabled, receiving, peers) = match core_host::node() {
            Some(node) => (node.localsend_enabled(), node.localsend_receiving(), node.localsend_peers()),
            None => (false, false, Vec::new()),
        };
        core_host::host().hub.update(|s| {
            s.localsend_enabled = enabled;
            s.localsend_receiving = receiving;
            s.localsend_peers = peers.clone();
            Changes::NONE
        });
        let json = localsend_peers_json(peers);
        self.as_mut().set_localsend_enabled(enabled);
        self.as_mut().set_localsend_receiving(receiving);
        self.as_mut().set_localsend_peers_json(QString::from(&json));
    }

    pub fn toggle_localsend(mut self: Pin<&mut Self>, enabled: bool) {
        if let Some(node) = core_host::node()
            && let Err(e) = node.set_localsend_enabled(enabled)
        {
            show_message(describe(&e));
        }
        self.as_mut().refresh_localsend_state();
        core_host::host().hub.changed(Changes::LOCALSEND);
    }

    pub fn refresh_localsend(mut self: Pin<&mut Self>) {
        if let Some(node) = core_host::node() {
            node.refresh_localsend();
        }
        self.as_mut().refresh_localsend_state();
    }

    fn refresh_appearance(mut self: Pin<&mut Self>) {
        self.as_mut().set_system_dark(platform::system_dark());
        self.as_mut().set_system_accent(QString::from(
            platform::accent_colors().map(|(light, dark)| accent_json(light, dark)).unwrap_or_default(),
        ));
        self.as_mut().set_reduce_motion(platform::reduce_motion());
        self.as_mut().set_power_saver(platform::power_saver());
        refresh_wallpaper_colors(self.qt_thread());
        self.refresh_toasts_enabled();
    }

    pub fn send_clipboard(&self, device: &QString) {
        if let Some(id) = super::parse_device(device) {
            crate::clipboard::send_now(id);
        }
    }

    pub fn send_clipboard_history(&self, device: &QString, id: &QString) {
        if let Some(dev) = super::parse_device(device) {
            crate::clipboard::send_history_item(dev, &String::from(id));
        }
    }

    pub fn copy_clipboard_history(&self, id: &QString) -> bool {
        crate::clipboard::copy_history_item(&String::from(id))
    }

    pub fn paste_clipboard_history(&self, id: &QString) -> QString {
        QString::from(crate::clipboard::paste_history_item(&String::from(id)))
    }

    pub fn note_shelf_target(&self) {
        crate::paste::capture_shelf_target();
    }

    pub fn pin_clipboard_history(&self, id: &QString, pinned: bool) {
        crate::clipboard::pin_history_item(&String::from(id), pinned);
    }

    pub fn move_pinned_clipboard_history(&self, id: &QString, before_id: &QString) {
        let before_id = String::from(before_id);
        crate::clipboard::move_pinned_history_item(
            &String::from(id),
            (!before_id.is_empty()).then_some(before_id.as_str()),
        );
    }

    pub fn edit_clipboard_history_text(&self, id: &QString, text: &QString) {
        crate::clipboard::edit_history_text(&String::from(id), &String::from(text));
    }

    pub fn clear_clipboard_history_range(&self, minutes: i32) {
        crate::clipboard::clear_history_range(minutes);
    }

    pub fn apply_clipboard_history_policy(
        mut self: Pin<&mut Self>,
        incognito: bool,
        items: i32,
        seconds: i32,
    ) {
        let Some(node) = core_host::node() else { return };
        if let Err(error) =
            node.set_clipboard_history_policy(incognito, items.max(1) as usize, i64::from(seconds.max(0)))
        {
            show_message(describe(&error));
        }
        self.as_mut().refresh_clipboard_history_policy();
    }

    pub fn clipboard_history_policy_removes(&self, items: i32, seconds: i32) -> i32 {
        let Some(node) = core_host::node() else { return -1 };
        let removed =
            node.clipboard_history_removed_by_policy(items.max(1) as usize, i64::from(seconds.max(0)));
        i32::try_from(removed).unwrap_or(i32::MAX)
    }

    fn refresh_clipboard_history_policy(self: Pin<&mut Self>) {
        let policy = core_host::node()
            .map(|node| {
                let (incognito, items, seconds) = node.clipboard_history_policy();
                serde_json::json!({ "incognito": incognito, "items": items, "seconds": seconds }).to_string()
            })
            .unwrap_or_default();
        self.set_clipboard_history_policy(QString::from(&policy));
    }

    pub fn delete_clipboard_history(&self, id: &QString) {
        crate::clipboard::delete_history_item(&String::from(id));
    }

    pub fn clear_clipboard_history(&self) {
        crate::clipboard::clear_history();
    }

    pub fn clear_unpinned_clipboard_history(&self) {
        crate::clipboard::clear_unpinned_history();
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

    pub fn start_continuity_camera(&self, mode: &QString) {
        let idx = self.current_device.max(0) as usize;
        crate::continuity_camera::start_for_index(idx, &String::from(mode));
    }

    pub fn cancel_continuity_camera(&self) {
        crate::continuity_camera::cancel();
    }

    pub fn confirm_continuity_paste(&self) {
        crate::continuity_camera::confirm_paste();
    }

    pub fn dismiss_continuity_paste(&self) {
        crate::continuity_camera::dismiss_paste();
    }

    pub fn open_command_palette(mut self: Pin<&mut Self>) {
        let results = crate::command_palette::open();
        self.as_mut().set_command_palette_results(QString::from(&results));
        self.as_mut().set_command_palette_open(true);
        self.activate_requested();
    }

    pub fn close_command_palette(self: Pin<&mut Self>) {
        crate::command_palette::close();
        self.set_command_palette_open(false);
    }

    pub fn search_command_palette(self: Pin<&mut Self>, query: &QString) {
        let results = crate::command_palette::search(&String::from(query));
        self.set_command_palette_results(QString::from(&results));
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
            PaletteUiAction::OpenDoctor => {
                self.run_doctor();
            }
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

    pub fn refresh_toasts_enabled(mut self: Pin<&mut Self>) {
        // Also when the window comes back to the front: battery saver may
        // have changed meanwhile.
        self.as_mut().set_power_saver(platform::power_saver());
        #[cfg(target_os = "linux")]
        {
            let qt = self.qt_thread();
            platform::toast::refresh_enabled(move |enabled| {
                let _ = qt.queue(move |object| object.set_toasts_enabled(enabled));
            });
        }
        #[cfg(not(target_os = "linux"))]
        self.set_toasts_enabled(platform::toast::enabled());
        core_host::spawn(core_host::refresh_wake());
    }

    pub fn ring(self: Pin<&mut Self>, device: &QString, on: bool) {
        if let Some(id) = super::parse_device(device) {
            ring_device(id, on);
        }
    }

    pub fn whats_new(&self) -> QString {
        QString::from(&nectarlink_core::whats_new::json(&crate::core_host::host().data_dir))
    }

    pub fn open_whats_new(self: Pin<&mut Self>) {
        self.whats_new_requested();
    }

    pub fn mark_whats_new_seen(mut self: Pin<&mut Self>) {
        nectarlink_core::whats_new::mark_seen(&crate::core_host::host().data_dir);
        self.as_mut().set_whats_new_pending(false);
    }

    pub fn can_ask_proximity_on_phone(&self, device_id: &QString) -> bool {
        let Ok(device) = String::from(device_id).parse::<DeviceId>() else { return false };
        core_host::node().is_some_and(|node| node.can_ask_proximity_on_phone(device))
    }

    pub fn turn_on_bluetooth_link(&self) {
        crate::bluetooth_link::turn_on();
    }

    pub fn pair_over_bluetooth(&self) {
        crate::bluetooth_link::pair();
    }

    pub fn recheck_bluetooth_link(&self) {
        crate::bluetooth_link::poke();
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

    pub fn stop_ringing(self: Pin<&mut Self>) {
        if let Some(node) = core_host::node() {
            core_host::spawn(async move { node.stop_ringing().await });
        }
    }

    pub fn allow_remote_input(mut self: Pin<&mut Self>, device: &QString) {
        self.as_mut().set_device_toggle(device, &QString::from("remote_input"), true);
        core_host::host()
            .hub
            .update(|s| if s.remote_prompt.take().is_some() { Changes::REMOTE } else { Changes::NONE });
    }

    pub fn dismiss_remote_prompt(self: Pin<&mut Self>) {
        core_host::host()
            .hub
            .update(|s| if s.remote_prompt.take().is_some() { Changes::REMOTE } else { Changes::NONE });
    }

    pub fn allow_pc_mirror_once(self: Pin<&mut Self>, device: &QString) {
        let Some(id) = super::parse_device(device) else { return };
        let options = take_pc_mirror_prompt(id);
        // The webcam and the screen are allowed apart.
        let camera = options.as_ref().is_some_and(|o| o.camera);
        if let Some(node) = core_host::node() {
            if camera {
                node.set_pc_camera_session_allowed(id, true);
            } else {
                node.set_pc_mirror_session_allowed(id, true);
            }
        }
        if let Some(opts) = options {
            if let Err(reason) = crate::pc_mirror::start(id, opts) {
                tracing::warn!(%reason, "can't share this PC's screen");
            }
        } else {
            core_host::refresh_capabilities();
        }
    }

    pub fn allow_pc_mirror_device(mut self: Pin<&mut Self>, device: &QString) {
        let Some(id) = super::parse_device(device) else { return };
        let options = take_pc_mirror_prompt(id);
        let camera = options.as_ref().is_some_and(|o| o.camera);
        let toggle =
            if camera { nectarlink_core::PC_CAMERA_TOGGLE } else { nectarlink_core::PC_MIRROR_TOGGLE };
        self.as_mut().set_device_toggle(device, &QString::from(toggle), true);
        if let Some(node) = core_host::node() {
            if camera {
                node.set_pc_camera_session_allowed(id, true);
            } else {
                node.set_pc_mirror_session_allowed(id, true);
            }
        }
        if let Some(opts) = options
            && let Err(reason) = crate::pc_mirror::start(id, opts)
        {
            tracing::warn!(%reason, "can't share this PC's screen");
        }
    }

    pub fn dismiss_pc_mirror_prompt(self: Pin<&mut Self>) {
        core_host::host()
            .hub
            .update(|s| if s.pc_mirror_prompt.take().is_some() { Changes::REMOTE } else { Changes::NONE });
    }

    pub fn allow_pc_audio_once(self: Pin<&mut Self>, device: &QString) {
        let Some(id) = super::parse_device(device) else { return };
        if take_pc_audio_prompt(id) {
            crate::deck::play_on_phone(Some(id));
        }
    }

    pub fn allow_pc_audio_device(self: Pin<&mut Self>, device: &QString) {
        let Some(id) = super::parse_device(device) else { return };
        crate::deck::allow_pc_audio_phone(id);
        if take_pc_audio_prompt(id) {
            crate::deck::play_on_phone(Some(id));
        }
    }

    pub fn dismiss_pc_audio_prompt(self: Pin<&mut Self>) {
        core_host::host()
            .hub
            .update(|s| if s.pc_audio_prompt.take().is_some() { Changes::REMOTE } else { Changes::NONE });
    }

    pub fn stop_pc_mirror(self: Pin<&mut Self>) {
        crate::pc_mirror::stop_all();
    }

    pub fn unpair(self: Pin<&mut Self>, device: &QString) {
        let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) else { return };
        core_host::spawn(async move {
            match node.unpair(id).await {
                Ok(()) => {
                    forget_home_layout(&id.to_string());
                    forget_shelf_device(&id.to_string());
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
        let qt = self.qt_thread();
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
                Self::unlock_toggled(qt.clone(), id, on);
            }
            if name_str == "storage" {
                crate::storage::sync();
            }
            let _ = qt.queue(move |mut object| {
                object.as_mut().device_toggle_written(id, &name_str, on);
            });
        });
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

    pub fn check_for_updates(mut self: Pin<&mut Self>) {
        if self.update_busy {
            return;
        }
        self.as_mut().set_update_busy(true);
        let qt = self.qt_thread();
        let spawned = nectarlink_core::threads::spawn("update-check", move || {
            let message = std::panic::catch_unwind(|| crate::updater::check_now(true))
                .unwrap_or_else(|_| Some(tr!("App", "Couldn't check for updates. Try again.")));
            let _ = qt.queue(move |mut object| {
                object.as_mut().set_update_busy(false);
                if let Some(message) = message {
                    object.toast(QString::from(&message));
                }
            });
        });
        if spawned.is_none() {
            self.as_mut().set_update_busy(false);
            self.toast(QString::from(&tr!("App", "Couldn't check for updates. Try again.")));
        }
    }

    pub fn install_update(self: Pin<&mut Self>) {
        install_update_in_background();
    }

    pub fn run_doctor(mut self: Pin<&mut Self>) {
        self.as_mut().doctor_requested();
        // A test from an earlier visit says nothing about now.
        if !*self.link_test_busy() {
            self.as_mut().set_link_test_results(QString::default());
        }
        diagnose_in_background(self, None);
    }

    pub fn doctor_fix(self: Pin<&mut Self>, fix: &QString) {
        diagnose_in_background(self, Some(String::from(fix)));
    }

    pub fn test_connection(mut self: Pin<&mut Self>) {
        if *self.link_test_busy() {
            return;
        }
        let Some(node) = core_host::node() else { return };
        let devices: Vec<(DeviceId, String)> = core_host::host().hub.read(|s| {
            s.devices
                .iter()
                .filter(|d| matches!(d.link, LinkState::Online { .. }))
                .map(|d| (d.id, d.info.name.clone()))
                .collect()
        });
        self.as_mut().set_link_test_busy(true);
        let qt = self.qt_thread();
        core_host::spawn(async move {
            let mut rows = Vec::with_capacity(devices.len().max(1));
            // One device at a time: each test fills the link for a moment.
            for (id, name) in &devices {
                rows.push(crate::doctor::link_test_row(name, &node.link_test(*id, false).await));
            }
            if rows.is_empty() {
                rows.push(crate::doctor::no_device_to_test());
            }
            let json = serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into());
            let _ = qt.queue(move |mut object| {
                object.as_mut().set_link_test_results(QString::from(&json));
                object.set_link_test_busy(false);
            });
        });
    }

    pub fn read_log(&self, filter: &QString) -> QString {
        QString::from(&crate::logging::tail(&String::from(filter)))
    }

    pub fn logs_url(&self) -> QString {
        let dir = crate::logging::logs_dir(&core_host::host().data_dir);
        QString::from(&crate::icons::file_url(&dir))
    }

    pub fn open_phone_storage(&self, device: &QString) {
        let Some(id) = super::parse_device(device) else { return };
        if let Err(e) = crate::storage::open_in_explorer(id) {
            show_message(e);
        }
    }

    pub fn watch_badges(&self, device: &QString) {
        crate::badges::watch(super::parse_device(device));
    }

    pub fn set_calls_open(&self, open: bool) {
        crate::badges::set_calls_open(open);
    }

    pub fn set_notifications_open(&self, open: bool) {
        crate::badges::set_notifications_open(open);
    }

    pub fn watch_home_summary(&self, device: &QString) {
        watch_home(super::parse_device(device));
    }

    pub fn home_summary(&self, device: &QString) -> QString {
        let Some(id) = super::parse_device(device) else { return QString::default() };
        QString::from(&home_summary_json(id))
    }

    pub fn trim_working_set(&self) {
        release_home_summary();
        crate::webcam::release_idle_resources();
        crate::photos::release_idle_resources();
        crate::messages::release_idle_resources();
        crate::calls::release_idle_resources();
        super::native::ffi::trim_memory_caches();
    }

    pub fn refresh_data_retention(mut self: Pin<&mut Self>) {
        if self.as_mut().rust_mut().retention_refresh.start() {
            spawn_data_retention_refresh(self.qt_thread());
        }
    }

    pub fn relay_snapshot(&self) -> QString {
        let json = core_host::node().and_then(|node| serde_json::to_string(&node.relay_snapshot()).ok());
        QString::from(json.as_deref().unwrap_or("null"))
    }

    pub fn edit_relay(&self, url: &QString, action: &QString) -> QString {
        use nectarlink_core::relays::{RelayEdit, RelayEditError};
        let Some(node) = core_host::node() else {
            return QString::from("unavailable");
        };
        let action = match action.to_string().as_str() {
            "add" => RelayEdit::Add,
            "enable" => RelayEdit::Enable,
            "disable" => RelayEdit::Disable,
            "remove" => RelayEdit::Remove,
            _ => return QString::from("failed"),
        };
        match node.edit_relay(&url.to_string(), action) {
            Ok(()) => QString::default(),
            Err(RelayEditError::InvalidAddress) => QString::from("invalid"),
            Err(RelayEditError::Duplicate) => QString::from("duplicate"),
            Err(RelayEditError::Limit) => QString::from("limit"),
            Err(err) => {
                tracing::warn!(%err, "can't save relay settings");
                QString::from("failed")
            }
        }
    }

    pub fn network_interfaces(&self) -> QString {
        #[cfg(target_os = "linux")]
        {
            let interfaces = nectarlink_core::direct_network::network_interfaces();
            let json = serde_json::to_string(&interfaces).ok();
            QString::from(json.as_deref().unwrap_or("[]"))
        }
        #[cfg(not(target_os = "linux"))]
        QString::from("[]")
    }

    pub fn select_relay_interface(self: Pin<&mut Self>, name: &QString) -> QString {
        #[cfg(target_os = "linux")]
        {
            let Some(node) = core_host::node() else { return QString::from("failed") };
            match node.set_relay_interface(&name.to_string()) {
                Ok(true) => {
                    self.start_relay_check(node);
                    QString::from("applied")
                }
                Ok(false) => QString::from("restart"),
                Err(error) => {
                    tracing::warn!(%error, "could not select relay network interface");
                    QString::from("failed")
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (self, name);
            QString::from("failed")
        }
    }

    pub fn check_relays(self: Pin<&mut Self>) {
        if *self.relay_check_busy() {
            return;
        }
        let Some(node) = core_host::node() else { return };
        self.start_relay_check(node);
    }

    fn start_relay_check(mut self: Pin<&mut Self>, node: nectarlink_core::Node) {
        if let Some(task) = self.as_mut().rust_mut().relay_check_task.take() {
            task.abort();
        }
        let generation = self.rust().relay_check_generation.wrapping_add(1);
        self.as_mut().rust_mut().relay_check_generation = generation;
        self.as_mut().set_relay_probes(QString::default());
        self.as_mut().set_relay_check_busy(true);
        let qt = self.qt_thread();
        let task = core_host::host().runtime.spawn(async move {
            let results = serde_json::to_string(&node.check_relays().await).unwrap_or_default();
            let _ = qt.queue(move |mut object| {
                if object.rust().relay_check_generation != generation {
                    return;
                }
                object.as_mut().set_relay_probes(QString::from(&results));
                object.as_mut().set_relay_check_busy(false);
            });
        });
        self.as_mut().rust_mut().relay_check_task = Some(task.abort_handle());
    }

    pub fn clear_notification_history(self: Pin<&mut Self>) {
        core_host::host().hub.update(|s| s.clear_notification_history() | Changes::DATA_RETENTION);
        crate::notification_store::clear_disk();
        self.refresh_data_retention();
    }

    pub fn clear_message_cache(self: Pin<&mut Self>) {
        if let Some(Err(e)) = core_host::node().map(|node| node.clear_message_cache()) {
            tracing::warn!(error = %e, "can't clear the message cache");
            show_message(tr!("App", "Some messages couldn't be cleared. Try again."));
        }
        crate::messages::clear_cache();
        core_host::host().hub.changed(Changes::DATA_RETENTION);
        self.refresh_data_retention();
    }

    pub fn clear_photo_thumbnails(self: Pin<&mut Self>) {
        crate::photos::clear_cache();
        core_host::host().hub.changed(Changes::DATA_RETENTION);
        self.refresh_data_retention();
    }

    pub fn clear_received_file_history(self: Pin<&mut Self>) {
        if let Some(Err(e)) = core_host::node().map(|node| node.clear_received_file_history()) {
            tracing::warn!(error = %e, "can't clear the received file history");
            show_message(tr!("App", "The received file history couldn't be cleared. Try again."));
        }
        core_host::host()
            .hub
            .update(|s| s.clear_transfer_history() | Changes::TIMELINE | Changes::DATA_RETENTION);
        self.refresh_data_retention();
    }

    pub fn clear_everything(mut self: Pin<&mut Self>) {
        let failed = match core_host::node().map(|node| node.clear_all_local_data()) {
            Some(Err(e)) => {
                tracing::warn!(error = %e, "can't clear local data");
                true
            }
            _ => false,
        };
        crate::clipboard::clear_history();
        core_host::host().hub.update(|s| {
            s.clear_notification_history()
                | s.clear_transfer_history()
                | Changes::CLIPBOARD
                | Changes::TIMELINE
                | Changes::DATA_RETENTION
        });
        crate::notification_store::clear_disk();
        crate::messages::clear_cache();
        crate::photos::clear_cache();
        self.as_mut().refresh_data_retention();
        if failed {
            show_message(tr!("App", "Some history couldn't be cleared. Try again."));
        } else {
            self.toast(QString::from(&tr!("App", "Cleared all local history and caches")));
        }
    }

    /// Toggles the slide-out Shelf panel at the screen edge.
    pub fn toggle_shelf(self: Pin<&mut Self>) {
        if self.shelf_open {
            self.close_shelf();
        } else {
            self.open_shelf(platform::tray::is_fullscreen_app_active());
        }
    }

    pub fn open_shelf_from_edge(self: Pin<&mut Self>) {
        #[cfg(windows)]
        if !self.shelf_open && !platform::edge_drop::shelf_edge_guarded() {
            self.open_shelf(true);
        }
    }

    fn open_shelf(mut self: Pin<&mut Self>, no_activate: bool) {
        if self.rust().shelf_closed_at.is_some_and(|at| at.elapsed() < SHELF_REOPEN_GUARD) {
            return;
        }
        crate::paste::capture_shelf_target();
        SHELF_OPEN.store(true, Ordering::Relaxed);
        let json = compute_shelf_items_json(self.current_device);
        self.as_mut().set_shelf_items(QString::from(&json));
        self.as_mut().set_shelf_no_activate(no_activate);
        self.as_mut().set_shelf_open(true);
    }

    pub fn shelf_work_area(&self, x: i32, y: i32, width: i32, height: i32) -> QString {
        let area = super::native::ffi::shelf_work_area(x, y, width, height);
        QString::from(&serde_json::to_string(&area).unwrap_or_default())
    }

    pub fn shelf_edge_sample(&self) -> QString {
        #[cfg(windows)]
        if !platform::edge_drop::shelf_edge_guarded() {
            let sample =
                platform::edge_drop::shelf_edge_pointer_on_screen(super::native::ffi::shelf_edge_sample());
            return QString::from(&serde_json::to_string(&sample).unwrap_or_default());
        }
        QString::default()
    }

    pub fn close_shelf(mut self: Pin<&mut Self>) {
        if self.shelf_open {
            self.as_mut().rust_mut().shelf_closed_at = Some(std::time::Instant::now());
        }
        SHELF_OPEN.store(false, Ordering::Relaxed);
        crate::paste::clear_shelf_target();
        platform::tray::set_shelf_watching(&shelf_title(), false);
        self.as_mut().set_shelf_open(false);
        self.as_mut().set_shelf_no_activate(false);
        self.as_mut().set_shelf_items(QString::default());
    }

    pub fn refresh_shelf(mut self: Pin<&mut Self>) {
        if !self.shelf_open {
            return;
        }
        if let (Some(dev), _, true) = resolve_shelf_device(self.current_device) {
            refresh_shelf_photo_if_needed(dev, true);
        }
        let json = compute_shelf_items_json(self.current_device);
        self.as_mut().set_shelf_items(QString::from(&json));
    }

    pub fn set_shelf_device(mut self: Pin<&mut Self>, device: &QString) {
        let Some(id) = super::parse_device(device) else { return };
        if !core_host::host().hub.read(|s| s.device(&id).is_some()) {
            return;
        }
        let picked = Some(id.to_string());
        if crate::settings::shelf_device() != picked {
            crate::settings::set_shelf_device(picked.clone());
            let saved =
                crate::settings::Settings::update(&core_host::host().data_dir, |s| s.shelf_device = picked);
            if let Err(e) = saved {
                tracing::warn!(error = %e, "can't save the Shelf's device");
            }
        }
        if self.shelf_open {
            let json = compute_shelf_items_json(self.current_device);
            self.as_mut().set_shelf_items(QString::from(&json));
        }
    }

    pub fn style_shelf_window(&self) {
        #[cfg(target_os = "linux")]
        if *self.layer_shell_supported() {
            super::native::ffi::linux_attach_layer_shell_overlays();
        }
        // The Shelf stays an activating panel on macOS: there's no full-screen
        // check there, and click-away needs it to take focus.
        #[cfg(target_os = "macos")]
        platform::tray::apply_activating_overlay_style_by_title(&shelf_title());
        platform::tray::apply_no_activate_style_by_title(&crate::i18n::translate(
            "IslandWindow",
            "Nectar Island",
        ));
    }

    pub fn set_shelf_watching_outside(&self, watching: bool) {
        platform::tray::set_shelf_watching(&shelf_title(), watching && self.shelf_open);
    }

    pub fn shelf_pointer_held(&self) -> bool {
        platform::tray::mouse_button_held()
    }

    fn toggle_media_flyout(self: Pin<&mut Self>) {
        if self.media_flyout_open {
            self.close_media_flyout(false);
            return;
        }
        // Clicking the tray icon while the flyout is open drops focus on mouse-down,
        // closing the flyout right before click-up arrives. Avoid immediately reopening.
        if self
            .rust()
            .media_flyout_closed_at
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(260))
        {
            return;
        }
        self.open_media_flyout(false);
    }

    fn open_media_flyout(mut self: Pin<&mut Self>, from_hover: bool) {
        let no_activate = from_hover || platform::tray::is_fullscreen_app_active();
        if self.media_flyout_open {
            if !from_hover && self.media_flyout_hover {
                self.as_mut().set_media_flyout_hover(false);
                if !no_activate && self.media_flyout_no_activate {
                    self.as_mut().set_media_flyout_no_activate(false);
                    platform::tray::activate_flyout_window(&media_flyout_title());
                }
            }
            let rev = self.media_flyout_revision.wrapping_add(1);
            self.as_mut().set_media_flyout_revision(rev);
            return;
        }
        self.as_mut().rust_mut().media_flyout_closed_at = None;
        self.as_mut().set_media_flyout_hover(from_hover);
        self.as_mut().set_media_flyout_no_activate(no_activate);
        let rev = self.media_flyout_revision.wrapping_add(1);
        self.as_mut().set_media_flyout_revision(rev);
        self.as_mut().set_media_flyout_open(true);
    }

    pub fn close_media_flyout(mut self: Pin<&mut Self>, from_focus_loss: bool) {
        platform::tray::set_flyout_watching(false);
        #[cfg(windows)]
        {
            self.as_mut().rust_mut().media_flyout_from_media_tray = false;
        }
        if from_focus_loss {
            self.as_mut().rust_mut().media_flyout_closed_at = Some(std::time::Instant::now());
        } else {
            self.as_mut().rust_mut().media_flyout_closed_at = None;
        }
        // Closed first: the window activates itself when no-activate turns off
        // while it's open, which must not happen on the way out.
        self.as_mut().set_media_flyout_open(false);
        self.as_mut().set_media_flyout_hover(false);
        self.as_mut().set_media_flyout_no_activate(false);
    }

    /// The tray icon Now playing goes next to: the media icon when it was
    /// opened from there (#911, Windows), else the main one.
    fn flyout_anchor(&self) -> Option<tray::TrayAnchor> {
        #[cfg(windows)]
        {
            if self.rust().media_flyout_from_media_tray
                && let Some(anchor) = platform::media_tray::anchor()
            {
                return Some(anchor);
            }
        }
        platform::tray::tray_anchor()
    }

    pub fn media_flyout_position(&self, width: i32, height: i32) -> QMap<QMapPair_QString_QVariant> {
        let mut map = QMap::<QMapPair_QString_QVariant>::default();
        if width <= 0 || height <= 0 {
            return map;
        }
        if let Some(info) = self.flyout_anchor() {
            let ratio = flyout_pixel_ratio(info.dpr, qt_scale_factor());
            let scale = |v: i32| (f64::from(v) / ratio).round() as i32;
            let logical = |(x, y, w, h): (i32, i32, i32, i32)| (scale(x), scale(y), scale(w), scale(h));
            let (x, y) = compute_flyout_position(
                logical(info.anchor),
                logical(info.monitor),
                logical(info.work),
                (width, height),
                FLYOUT_GAP,
            );
            map.insert(QString::from("x"), QVariant::from(&x));
            map.insert(QString::from("y"), QVariant::from(&y));
        }
        map
    }

    pub fn position_media_flyout(&self, width: i32, height: i32) {
        if width <= 0 || height <= 0 {
            return;
        }
        if let Some(info) = self.flyout_anchor() {
            let ratio = flyout_pixel_ratio(info.dpr, qt_scale_factor());
            let (px, py) =
                native_flyout_position(info.anchor, info.monitor, info.work, (width, height), ratio);
            platform::tray::position_flyout_window(
                &media_flyout_title(),
                px,
                py,
                self.media_flyout_no_activate,
            );
        }
    }

    pub fn activate_media_flyout(mut self: Pin<&mut Self>) {
        self.as_mut().set_media_flyout_hover(false);
        self.as_mut().set_media_flyout_no_activate(false);
        platform::tray::activate_flyout_window(&media_flyout_title());
    }

    pub fn style_edge_drop_window(&self) {
        #[cfg(windows)]
        platform::edge_drop::position_pill_window(&edge_drop_title());
        #[cfg(not(windows))]
        platform::tray::apply_no_activate_style_by_title(&edge_drop_title());
    }

    pub fn finish_edge_drop_close(mut self: Pin<&mut Self>) {
        if self.edge_drop_hovering {
            return;
        }
        self.as_mut().set_edge_drop_sent(false);
        self.as_mut().set_edge_drop_file_count(0);
        self.as_mut().set_edge_drop_open_on_device(false);
        self.as_mut().set_edge_drop_open(false);
    }

    pub fn start_shelf_drag(&self, kind: &QString, id_or_path: &QString, text: &QString) -> bool {
        let kind_str = String::from(kind);
        let s = String::from(id_or_path).trim().to_owned();
        let t = String::from(text);

        if kind_str != "clip" && !s.is_empty() && std::path::Path::new(&s).exists() {
            return super::native::ffi::start_external_drag(&s, &t);
        }
        if (kind_str == "photo" || kind_str == "screenshot")
            && !s.is_empty()
            && let (Some(dev), _, _) = resolve_shelf_device(self.current_device)
        {
            let thumb = crate::photos::thumb_path(dev, &s);
            if let Some(dir) = thumb.parent() {
                let prefix = format!("full-{:016x}.", crate::photos::fingerprint(&s));
                if let Ok(entries) = std::fs::read_dir(dir) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&prefix))
                            && p.exists()
                        {
                            return super::native::ffi::start_external_drag(&p.to_string_lossy(), &t);
                        }
                    }
                }
            }
            if thumb.exists() {
                return super::native::ffi::start_external_drag(&thumb.to_string_lossy(), &t);
            }
        }
        if kind_str == "clip"
            && !s.is_empty()
            && t.is_empty()
            && let Some(node) = core_host::node()
            && let Some((mime, bytes)) = node.clipboard_history_image(&s)
        {
            // A file per drag: the app it's dropped on may read it later, after
            // another drag. Ones from more than an hour ago go.
            let cache = core_host::host().data_dir.join("cache");
            let _ = std::fs::create_dir_all(&cache);
            for old in std::fs::read_dir(&cache).into_iter().flatten().flatten() {
                let stale = old
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().unwrap_or_default() > std::time::Duration::from_secs(3600));
                if stale && old.file_name().to_string_lossy().starts_with("shelf-clip") {
                    let _ = std::fs::remove_file(old.path());
                }
            }
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let ext = shelf_clip_image_extension(&mime);
            let tmp = cache.join(format!("shelf-clip-{nanos}.{ext}"));
            if std::fs::write(&tmp, &bytes).is_ok() {
                return super::native::ffi::start_external_drag(&tmp.to_string_lossy(), "");
            }
        }
        super::native::ffi::start_external_drag("", &t)
    }

    pub fn drop_to_shelf(&self, device: &QString, urls: &QList<QVariant>, text: &QString) {
        let Some(device) = super::parse_device(device) else {
            show_message(tr!("App", "No phone is paired yet."));
            return;
        };
        let target = core_host::host().hub.read(|s| {
            s.device(&device).map(|d| {
                (
                    s.name_of(&device).unwrap_or_else(|| d.info.name.clone()),
                    matches!(d.link, LinkState::Online { .. }),
                )
            })
        });
        let Some((device_name, online)) = target else {
            show_message(describe(&Error::NotPaired));
            return;
        };

        let mut paths: Vec<std::path::PathBuf> = Vec::new();
        let mut url_text_fallback = String::new();
        for v in urls.iter() {
            let raw = v
                .value::<QString>()
                .map(|qs| String::from(&qs))
                .or_else(|| v.value::<cxx_qt_lib::QUrl>().map(|qu| String::from(&qu.to_qstring())))
                .unwrap_or_default();
            let raw = raw.trim();
            if raw.is_empty() {
                continue;
            }
            let local = cxx_qt_lib::QUrl::from(&QString::from(raw))
                .to_local_file()
                .map(|p| String::from(&p))
                .filter(|p| !p.is_empty())
                .or_else(|| {
                    #[cfg(windows)]
                    {
                        raw.strip_prefix("file:///")
                            .or_else(|| raw.strip_prefix("file://"))
                            .map(|s| s.replace('/', "\\"))
                    }
                    #[cfg(not(windows))]
                    {
                        raw.strip_prefix("file://").map(str::to_owned)
                    }
                });
            if let Some(local_str) = local {
                let pb = std::path::PathBuf::from(&local_str);
                if pb.exists() {
                    paths.push(pb);
                    continue;
                }
            }
            let pb = std::path::PathBuf::from(raw);
            if pb.exists() {
                paths.push(pb);
            } else if url_text_fallback.is_empty() {
                url_text_fallback = raw.to_owned();
            }
        }

        if !paths.is_empty() {
            crate::transfers::send(device, paths);
            if online {
                show_message(tr!("App", "Sending to %1…", device_name));
            }
            return;
        }

        let dropped_text = {
            let t = String::from(text).trim().to_owned();
            if t.is_empty() { url_text_fallback } else { t }
        };
        if !dropped_text.is_empty() {
            if crate::links::is_handoff_text(&dropped_text) {
                crate::links::send_to(device, dropped_text);
            } else if let Some(node) = core_host::node() {
                let name = device_name.clone();
                core_host::spawn(async move {
                    match node.send_clipboard(device, dropped_text).await {
                        Ok(()) => {
                            if !show_offline_queued_toast(device, None) {
                                show_message(tr!("App", "Sent text to %1.", name));
                            }
                        }
                        Err(e) => show_message(describe(&e)),
                    }
                });
            }
        }
    }

    pub fn activate_shelf_item(&self, kind: &QString, action: &QString, id_or_path: &QString) {
        let kind_str = String::from(kind);
        let action_str = String::from(action);
        let s = String::from(id_or_path).trim().to_owned();

        match kind_str.as_str() {
            "photo" | "screenshot" => {
                let p = std::path::Path::new(&s);
                if !s.is_empty() && p.exists() {
                    match action_str.as_str() {
                        "folder" | "reveal" | "save" => crate::transfers::show_in_folder(p),
                        "copy" => {
                            let mime = match p
                                .extension()
                                .and_then(|e| e.to_str())
                                .map(str::to_ascii_lowercase)
                                .as_deref()
                            {
                                Some("png") => "image/png",
                                _ => "image/jpeg",
                            };
                            match std::fs::read(p)
                                .map_err(|e| e.to_string())
                                .and_then(|b| crate::platform::clipboard::write_image(mime, &b))
                            {
                                Ok(()) => show_message(tr!("App", "Copied to clipboard.")),
                                Err(_) => {
                                    show_message(tr!("App", "The photo couldn't be copied to the clipboard."))
                                }
                            }
                        }
                        _ => crate::transfers::open(p),
                    }
                } else if !s.is_empty()
                    && let (Some(dev), _, _) = resolve_shelf_device(self.current_device)
                {
                    let toast_action = match action_str.as_str() {
                        "save" => Some(crate::photos::ACTION_SAVE),
                        "copy" => Some(crate::photos::ACTION_COPY),
                        _ => None,
                    };
                    crate::photos::on_toast(&format!("{dev} {s}"), toast_action);
                }
            }
            "clip" => {
                if !s.is_empty() {
                    crate::clipboard::copy_history_item(&s);
                } else {
                    show_message(tr!("App", "Already on clipboard."));
                }
            }
            "file" => {
                let p = std::path::Path::new(&s);
                if !s.is_empty() && p.exists() {
                    if action_str == "folder" || action_str == "reveal" {
                        crate::transfers::show_in_folder(p);
                    } else {
                        crate::transfers::open(p);
                    }
                } else {
                    show_message(tr!("App", "That file is no longer in its saved location."));
                }
            }
            _ => {}
        }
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
            let scale = qt_scale_factor();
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

/// The device the Shelf sends to: the one picked in the Shelf while it's
/// paired (#1167), even offline, when what's dropped waits for it; else the
/// device the window shows if it's online, else an online one.
fn resolve_shelf_device(current_device_idx: i32) -> (Option<DeviceId>, String, bool) {
    let picked = crate::settings::shelf_device().and_then(|id| id.parse::<DeviceId>().ok());
    core_host::host().hub.read(|s| {
        let idx = current_device_idx.max(0) as usize;
        let chosen = picked
            .and_then(|id| s.device(&id))
            .or_else(|| s.devices.get(idx).filter(|d| matches!(d.link, LinkState::Online { .. })))
            .or_else(|| s.devices.iter().find(|d| matches!(d.link, LinkState::Online { .. })))
            .or_else(|| s.devices.get(idx))
            .or_else(|| s.devices.first());
        match chosen {
            Some(d) => (
                Some(d.id),
                s.name_of(&d.id).unwrap_or_else(|| d.info.name.clone()),
                matches!(d.link, LinkState::Online { .. }),
            ),
            None => (None, String::new(), false),
        }
    })
}

/// Whether a paired device can take clipboard clips in the Shelf's Send menu
/// and drop zones (#1297). Uses the live capability matrix when available;
/// while offline (before a matrix is computed), follows the local `clipboard`
/// toggle (defaulting to enabled).
fn device_can_take_clips(
    matrix_state: Option<nectarlink_core::FeatureState>,
    clipboard_toggle: Option<bool>,
) -> bool {
    match matrix_state {
        Some(nectarlink_core::FeatureState::Available | nectarlink_core::FeatureState::Partial { .. }) => {
            true
        }
        Some(
            nectarlink_core::FeatureState::Locked { .. } | nectarlink_core::FeatureState::Unsupported { .. },
        ) => false,
        None => clipboard_toggle.unwrap_or(true),
    }
}

/// The paired devices the Shelf can send to, for its device picker (#1167) and
/// clip Send menu / drop zones (#1297). Online devices come first.
fn shelf_devices_json() -> Vec<serde_json::Value> {
    let node = core_host::node();
    let mut entries: Vec<(bool, serde_json::Value)> = core_host::host().hub.read(|s| {
        s.devices
            .iter()
            .map(|d| {
                let online = matches!(d.link, LinkState::Online { .. });
                let feature_id = if d.is_pc() { "pc.clipboard" } else { "clipboard.pc_to_phone" };
                let matrix_state = s.matrices.get(&d.id).and_then(|m| m.state(feature_id));
                let toggle = if matrix_state.is_none() {
                    node.as_ref().and_then(|n| {
                        n.device_toggles(d.id).ok().and_then(|list| {
                            list.into_iter().find(|(k, _)| *k == "clipboard").map(|(_, v)| v)
                        })
                    })
                } else {
                    None
                };
                let can_clip = device_can_take_clips(matrix_state, toggle);
                (
                    online,
                    serde_json::json!({
                        "id": d.id.to_string(),
                        "name": s.name_of(&d.id).unwrap_or_else(|| d.info.name.clone()),
                        "isPc": d.is_pc(),
                        "online": online,
                        "canClip": can_clip,
                    }),
                )
            })
            .collect()
    });
    entries.sort_by_key(|(online, _)| !*online);
    entries.into_iter().map(|(_, v)| v).collect()
}

/// A Unix time in milliseconds: the timeline keeps seconds, the phone's
/// photos and files' modified times milliseconds.
fn unix_ms(ts: i64) -> i64 {
    // Seconds stay below this until the year 2286.
    if ts < 10_000_000_000 { ts.saturating_mul(1000) } else { ts }
}

/// Whether the transfers the Shelf lists, the files incoming ones saved, are
/// not the ones seen last time: progress and outgoing transfers don't change them.
fn shelf_transfers_changed() -> bool {
    use nectarlink_core::{Direction, TransferState};
    use std::hash::{Hash, Hasher};
    static SEEN: AtomicU64 = AtomicU64::new(0);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    core_host::host().hub.read(|s| {
        for tv in &s.transfers {
            if tv.transfer.direction == Direction::Incoming
                && let TransferState::Done { ref saved } = tv.transfer.state
            {
                tv.transfer.device.hash(&mut hasher);
                saved.hash(&mut hasher);
            }
        }
    });
    let now = hasher.finish();
    SEEN.swap(now, Ordering::Relaxed) != now
}

/// File extension for a temporary clipboard image dragged out of the Shelf (#1295).
fn shelf_clip_image_extension(mime: &str) -> &'static str {
    let base = mime.split(';').next().unwrap_or(mime).trim();
    if base.eq_ignore_ascii_case("image/jpeg") || base.eq_ignore_ascii_case("image/jpg") {
        "jpg"
    } else {
        "png"
    }
}

fn compute_shelf_items_json(current_device_idx: i32) -> String {
    use nectarlink_core::{ClipboardItemKind, Direction, TimelineKind, TimelineQuery, TransferState};

    let (device_opt, device_name, online) = resolve_shelf_device(current_device_idx);
    // Another PC takes what's dropped as well (#731); the Shelf names it then.
    let device_is_pc =
        device_opt.is_some_and(|d| core_host::host().hub.read(|s| s.device(&d).is_some_and(|v| v.is_pc())));
    let node = core_host::node();

    let mut latest_photo: Option<serde_json::Value> = None;
    let mut latest_photo_ts: i64 = -1;
    let mut latest_screenshot: Option<serde_json::Value> = None;
    let mut latest_screenshot_ts: i64 = -1;

    // 1. Check HOME_SUMMARY for the active phone (and trigger a one-shot fetch if needed while Shelf is open).
    if let Some(dev) = device_opt {
        let summary = home_store(|s| s.devices.get(&dev).cloned());
        match summary {
            Some(d) if d.photo_loaded => {
                if !d.photo_id.is_empty() {
                    let thumb_p = crate::photos::thumb_path(dev, &d.photo_id);
                    let thumb_url = if !d.photo_thumb.is_empty() {
                        d.photo_thumb.clone()
                    } else if thumb_p.exists() {
                        crate::icons::file_url(&thumb_p)
                    } else {
                        String::new()
                    };
                    let obj = serde_json::json!({
                        "id": d.photo_id,
                        "name": d.photo_name,
                        "date": d.photo_date,
                        "thumbUrl": thumb_url,
                        "localPath": "",
                    });
                    if d.photo_is_screenshot {
                        latest_screenshot = Some(obj);
                        latest_screenshot_ts = unix_ms(d.photo_date);
                    } else {
                        latest_photo = Some(obj);
                        latest_photo_ts = unix_ms(d.photo_date);
                    }
                }
            }
            _ if online => {
                refresh_shelf_photo_if_needed(dev, false);
            }
            _ => {}
        }
    }

    // 2. Check Timeline photo entries (saved photos / screenshots on disk).
    if let Some(ref n) = node
        && let Ok(page) = n.timeline_page(&TimelineQuery {
            kind: Some(TimelineKind::Photo),
            device: device_opt,
            limit: 25,
            ..Default::default()
        })
    {
        for entry in page.entries {
            let first_target = entry.target.lines().next().unwrap_or("").trim();
            if first_target.is_empty() {
                continue;
            }
            let path = std::path::PathBuf::from(first_target);
            if !path.exists() {
                continue;
            }
            let name = path.file_name().and_then(|f| f.to_str()).unwrap_or(&entry.title).to_owned();
            let lower_title = entry.title.to_ascii_lowercase();
            let lower_name = name.to_ascii_lowercase();
            let is_shot = lower_title.contains("screenshot")
                || lower_name.contains("screenshot")
                || entry.detail.to_ascii_lowercase().contains("screenshot");
            let obj = serde_json::json!({
                "id": path.to_string_lossy(),
                "name": name,
                "date": entry.timestamp,
                "thumbUrl": crate::icons::file_url(&path),
                "localPath": path.to_string_lossy(),
            });
            let ts = unix_ms(entry.timestamp);
            if is_shot {
                if ts >= latest_screenshot_ts {
                    latest_screenshot_ts = ts;
                    latest_screenshot = Some(obj);
                }
            } else if ts >= latest_photo_ts {
                latest_photo_ts = ts;
                latest_photo = Some(obj);
            }
        }
    }

    // 3. Scan Downloads\Nectarlink for mirror screenshots ("Screenshot ...")
    // and saved photos, and the folder chosen for received files.
    let mut dl_dirs = vec![core_host::default_downloads_dir()];
    let received = core_host::downloads_dir();
    if !dl_dirs.contains(&received) {
        dl_dirs.push(received);
    }
    let mut dl_files: Vec<(i64, u64, std::path::PathBuf, String)> = Vec::new();
    for entries in dl_dirs.iter().filter_map(|dir| std::fs::read_dir(dir).ok()) {
        for e in entries.flatten() {
            let p = e.path();
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
                continue;
            };
            let ts = meta
                .modified()
                .ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64);
            dl_files.push((ts, meta.len(), p, name));
        }
    }
    dl_files.sort_by_key(|f| std::cmp::Reverse(f.0));

    for (ts, _, p, name) in &dl_files {
        let ext = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            continue;
        }
        let is_shot = name.to_ascii_lowercase().contains("screenshot");
        if is_shot && *ts > latest_screenshot_ts {
            latest_screenshot_ts = *ts;
            latest_screenshot = Some(serde_json::json!({
                "id": p.to_string_lossy(),
                "name": name,
                "date": *ts,
                "thumbUrl": crate::icons::file_url(p),
                "localPath": p.to_string_lossy(),
            }));
        } else if !is_shot && *ts > latest_photo_ts {
            latest_photo_ts = *ts;
            latest_photo = Some(serde_json::json!({
                "id": p.to_string_lossy(),
                "name": name,
                "date": *ts,
                "thumbUrl": crate::icons::file_url(p),
                "localPath": p.to_string_lossy(),
            }));
        }
    }

    // 4. Current clip (from encrypted local clipboard history, or live Windows clipboard fallback).
    let current_clip =
        if let Some(entry) = node.as_ref().and_then(|n| n.clipboard_history(None).into_iter().next()) {
            let (kind, image_data_url) = match entry.kind {
                ClipboardItemKind::Text => ("text", String::new()),
                ClipboardItemKind::Image => {
                    ("image", crate::clipboard::thumb_for_clip(&entry.id).unwrap_or_default())
                }
            };
            serde_json::json!({
                "id": entry.id,
                "kind": kind,
                "text": entry.text,
                "imageDataUrl": image_data_url,
                "deviceName": entry.device_name,
                "localPath": "",
            })
        } else {
            // Text only, read again only once something new is copied (#688).
            match crate::platform::clipboard::peek_text() {
                Some(t) => serde_json::json!({
                    "id": "",
                    "kind": "text",
                    "text": t,
                    "imageDataUrl": "",
                    "deviceName": tr!("App", "This PC"),
                    "localPath": "",
                }),
                _ => serde_json::Value::Null,
            }
        };

    // 5. Recent received files (up to 5 existing files on disk).
    let mut recent_files: Vec<serde_json::Value> = Vec::new();
    let mut seen_paths: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut add_file =
        |recent_files: &mut Vec<serde_json::Value>, path: &std::path::Path, dev_label: &str| {
            if recent_files.len() >= 5 || !path.exists() || !path.is_file() {
                return;
            }
            let path_str = path.to_string_lossy().into_owned();
            let key = path_str.to_ascii_lowercase();
            if !seen_paths.insert(key) {
                return;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("File").to_owned();
            let size = std::fs::metadata(path).map_or(0, |m| m.len());
            recent_files.push(serde_json::json!({
                "name": name,
                "path": path_str,
                "size": size,
                "deviceName": dev_label,
            }));
        };

    let transfer_files: Vec<(std::path::PathBuf, String)> = core_host::host().hub.read(|s| {
        let mut out = Vec::new();
        for tv in &s.transfers {
            if tv.transfer.direction == Direction::Incoming
                && let TransferState::Done { ref saved } = tv.transfer.state
            {
                let dname = s.name_of(&tv.transfer.device).unwrap_or_else(|| "Phone".into());
                for p in saved {
                    out.push((p.clone(), dname.clone()));
                }
            }
        }
        out
    });
    for (p, dname) in &transfer_files {
        add_file(&mut recent_files, p, dname);
    }

    if recent_files.len() < 5
        && let Some(ref n) = node
        && let Ok(page) = n.timeline_page(&TimelineQuery {
            kind: Some(TimelineKind::File),
            limit: 20,
            ..Default::default()
        })
    {
        for entry in page.entries {
            for line in entry.target.lines() {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    add_file(&mut recent_files, std::path::Path::new(trimmed), &entry.device_name);
                }
            }
        }
    }

    for (_, _, p, _) in &dl_files {
        if recent_files.len() >= 5 {
            break;
        }
        add_file(&mut recent_files, p, if device_name.is_empty() { "Phone" } else { &device_name });
    }

    serde_json::json!({
        "hasDevice": device_opt.is_some(),
        "deviceId": device_opt.map(|d| d.to_string()).unwrap_or_default(),
        "deviceName": device_name,
        "deviceIsPc": device_is_pc,
        "online": online,
        "devices": shelf_devices_json(),
        "latestPhoto": latest_photo.unwrap_or(serde_json::Value::Null),
        "latestScreenshot": latest_screenshot.unwrap_or(serde_json::Value::Null),
        "currentClip": current_clip,
        "recentFiles": recent_files,
    })
    .to_string()
}

/// The LocalSend devices nearby, as Home's LocalSend card reads them.
fn localsend_peers_json(peers: Vec<nectarlink_core::LocalSendPeer>) -> String {
    let entries: Vec<serde_json::Value> = peers
        .into_iter()
        .map(|p| {
            serde_json::json!({
                "id": p.id.to_string(),
                "alias": p.alias,
                "deviceModel": p.device_model.unwrap_or_default(),
                "deviceType": p.device_type,
                "fingerprint": p.fingerprint,
                "ip": p.ip,
                "port": p.port,
                "protocol": p.protocol,
            })
        })
        .collect();
    serde_json::Value::Array(entries).to_string()
}

fn compute_data_retention_json() -> String {
    let counts = core_host::node().map(|n| n.data_retention_counts()).unwrap_or_default();
    let (notification_history, notification_history_enabled, transfer_records) =
        core_host::host().hub.read(|s| {
            let finished = s.transfers.iter().filter(|t| t.transfer.state.is_finished()).count();
            (s.history.len(), s.history_enabled, finished)
        });
    let notification_image_bytes = crate::notifications::cached_image_bytes();
    data_retention_json(
        &counts,
        (notification_history, notification_history_enabled, notification_image_bytes),
        transfer_records,
        crate::messages::cache_stats(),
        crate::photos::cache_stats(),
    )
}

/// What Storage and privacy lists, as QML reads it: the core's counts, then
/// notification history (count, on, image bytes), finished transfers, cached
/// texts (threads, messages, attachment bytes) and photo thumbnails (files, bytes).
fn data_retention_json(
    counts: &nectarlink_core::DataRetentionCounts,
    (notification_history, notification_history_enabled, notification_image_bytes): (usize, bool, u64),
    transfer_records: usize,
    (cached_sms_threads, cached_sms_messages, message_attachment_bytes): (usize, usize, u64),
    (photo_thumb_files, photo_thumb_bytes): (usize, u64),
) -> String {
    serde_json::json!({
        "clipboardItems": counts.clipboard_items,
        "clipboardBytes": counts.clipboard_bytes,
        "timelineItems": counts.timeline_items,
        "timelineRetentionDays": counts.timeline_retention_days,
        "notificationHistory": notification_history,
        "notificationHistoryEnabled": notification_history_enabled,
        "notificationImageBytes": notification_image_bytes,
        "chatThreads": counts.chat_threads,
        "chatMessages": counts.chat_messages,
        "cachedSmsThreads": cached_sms_threads,
        "cachedSmsMessages": cached_sms_messages,
        "messageAttachmentBytes": message_attachment_bytes,
        "photoThumbFiles": photo_thumb_files,
        "photoThumbBytes": photo_thumb_bytes,
        "receivedFileRecords": counts.received_file_records as usize + transfer_records,
    })
    .to_string()
}

impl Drop for AppControllerRust {
    fn drop(&mut self) {
        if let Some(cell) = CONTROLLER.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
}

// ---- Event-driven Home card summary (never polled) ----

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct HomeDeviceSummary {
    sms_loaded: bool,
    sms_busy: bool,
    unread_messages: u32,
    unread_sender: String,
    calls_loaded: bool,
    calls_busy: bool,
    missed_calls: u32,
    missed_caller: String,
    photo_loaded: bool,
    photo_busy: bool,
    photo_id: String,
    photo_name: String,
    photo_date: i64,
    photo_thumb: String,
    photo_is_video: bool,
    photo_is_screenshot: bool,
}

#[derive(Debug, Default)]
struct HomeSummaryStore {
    watched: Option<DeviceId>,
    devices: std::collections::HashMap<DeviceId, HomeDeviceSummary>,
}

static HOME_SUMMARY: Mutex<Option<HomeSummaryStore>> = Mutex::new(None);

fn home_store<T>(f: impl FnOnce(&mut HomeSummaryStore) -> T) -> T {
    f(HOME_SUMMARY.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

fn bump_home_summary() {
    if let Some(qt) = controller() {
        let _ = qt.queue(|mut object| {
            let rev = object.home_summary_revision.wrapping_add(1);
            object.as_mut().set_home_summary_revision(rev);
            if object.shelf_open {
                let shelf = compute_shelf_items_json(object.current_device);
                object.set_shelf_items(QString::from(&shelf));
            }
        });
    }
}

fn release_home_summary() {
    home_store(|s| {
        s.watched = None;
        s.devices.clear();
    });
}

/// An unpaired phone's Home layout (#476) goes with it, here and on disk.
fn forget_home_layout(device: &str) {
    if crate::settings::with_home_layouts(|all| all.forget(device)) {
        let forgotten = crate::settings::Settings::update(&core_host::host().data_dir, |s| {
            s.home_layouts.forget(device);
        });
        if let Err(e) = forgotten {
            tracing::warn!(error = %e, "can't forget an unpaired phone's Home layout");
        }
    }
}

/// An unpaired device stops being the one the Shelf sends to (#1167).
fn forget_shelf_device(device: &str) {
    if crate::settings::shelf_device().as_deref() != Some(device) {
        return;
    }
    crate::settings::set_shelf_device(None);
    let forgotten = crate::settings::Settings::update(&core_host::host().data_dir, |s| s.shelf_device = None);
    if let Err(e) = forgotten {
        tracing::warn!(error = %e, "can't forget an unpaired device as the Shelf's");
    }
}

fn home_summary_json(device: DeviceId) -> String {
    home_store(|s| {
        let Some(d) = s.devices.get(&device) else { return String::new() };
        serde_json::json!({
            "smsReady": d.sms_loaded,
            "unreadMessages": d.unread_messages,
            "unreadSender": d.unread_sender,
            "callsReady": d.calls_loaded,
            "missedCalls": d.missed_calls,
            "missedCaller": d.missed_caller,
            "photoReady": d.photo_loaded,
            "photoId": d.photo_id,
            "photoName": d.photo_name,
            "photoDate": d.photo_date,
            "photoThumb": d.photo_thumb,
            "photoIsVideo": d.photo_is_video,
            "photoIsScreenshot": d.photo_is_screenshot,
        })
        .to_string()
    })
}

fn watch_home(device: Option<DeviceId>) {
    crate::command_palette::set_preferred_device(device);
    home_store(|s| s.watched = device);
    if let Some(id) = device {
        refresh_home_if_needed(id, false, false, false);
    }
}

pub(crate) fn update_home_sms(device: DeviceId, threads: &[nectarlink_core::SmsThread]) {
    // What was deleted on this PC doesn't count, nor does what is only unread (bold in the list):
    // the new texts, which the phone has a notification for, do.
    let local = crate::messages_local::read(device);
    let unread_of = |t: &nectarlink_core::SmsThread| {
        local.counted_of(&t.id, t.date, t.fresh.map_or(t.unread, |f| f.min(t.unread)))
    };
    let changed = home_store(|s| {
        let entry = s.devices.entry(device).or_default();
        let unread_messages: u32 = threads.iter().map(unread_of).sum();
        let unread_sender =
            threads.iter().find(|t| unread_of(t) > 0).map(crate::messages::title_of).unwrap_or_default();
        let prev = (entry.sms_loaded, entry.unread_messages, entry.unread_sender.clone());
        entry.sms_loaded = true;
        entry.sms_busy = false;
        entry.unread_messages = unread_messages;
        entry.unread_sender = unread_sender;
        prev != (entry.sms_loaded, entry.unread_messages, entry.unread_sender.clone())
    });
    if changed {
        bump_home_summary();
    }
}

pub(crate) fn update_home_calls(device: DeviceId, entries: &[nectarlink_core::CallLogEntry]) {
    let changed = home_store(|s| {
        let entry = s.devices.entry(device).or_default();
        let missed_calls = entries.iter().filter(|e| e.direction == "missed").count() as u32;
        let missed_caller = entries
            .iter()
            .find(|e| e.direction == "missed")
            .map(|e| {
                e.name
                    .clone()
                    .filter(|n| !n.trim().is_empty())
                    .or_else(|| Some(e.number.clone()).filter(|n| !n.is_empty()))
                    // A withheld number comes with no number at all.
                    .unwrap_or_else(|| tr!("Calls", "Unknown caller"))
            })
            .unwrap_or_default();
        let prev = (entry.calls_loaded, entry.missed_calls, entry.missed_caller.clone());
        entry.calls_loaded = true;
        entry.calls_busy = false;
        entry.missed_calls = missed_calls;
        entry.missed_caller = missed_caller;
        prev != (entry.calls_loaded, entry.missed_calls, entry.missed_caller.clone())
    });
    if changed {
        bump_home_summary();
    }
}

pub(crate) fn on_home_event(event: &nectarlink_core::NodeEvent) {
    use nectarlink_core::NodeEvent;
    let watched = home_store(|s| s.watched);
    let shelf_active = is_shelf_open();
    match event {
        NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } if watched == Some(*device) => {
            // A new connection reads it all again; another path on the same
            // one only fills in what hasn't loaded yet.
            let news = core_host::link_is_news(device);
            refresh_home_if_needed(*device, news, news, news);
        }
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } => {
            home_store(|s| {
                if let Some(d) = s.devices.get_mut(device) {
                    d.sms_busy = false;
                    d.calls_busy = false;
                    d.photo_busy = false;
                }
            });
        }
        NodeEvent::Capabilities(matrix) if watched == Some(matrix.device) => {
            refresh_home_if_needed(matrix.device, false, false, false);
        }
        NodeEvent::SmsChanged { device, .. } if watched == Some(*device) => {
            refresh_home_if_needed(*device, true, false, false);
        }
        NodeEvent::CallLogChanged { device } if watched == Some(*device) => {
            refresh_home_if_needed(*device, false, true, false);
        }
        NodeEvent::Call { device, call } if watched == Some(*device) && call.state == "ended" => {
            let dev = *device;
            core_host::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(650)).await;
                refresh_home_if_needed(dev, false, true, false);
            });
        }
        NodeEvent::PhotoAdded { device, photo } if watched == Some(*device) || shelf_active => {
            let thumb_url = crate::photos::write_thumb(*device, &photo.id, &photo.thumb)
                .or_else(|| {
                    let p = crate::photos::thumb_path(*device, &photo.id);
                    p.exists().then_some(p)
                })
                .map(|p| crate::icons::file_url(&p))
                .unwrap_or_default();
            home_store(|s| {
                let entry = s.devices.entry(*device).or_default();
                entry.photo_loaded = true;
                entry.photo_busy = false;
                entry.photo_id.clone_from(&photo.id);
                entry.photo_name.clone_from(&photo.name);
                entry.photo_date = photo.taken;
                entry.photo_thumb = thumb_url;
                entry.photo_is_video = photo.id.starts_with("video:");
                entry.photo_is_screenshot = photo.screenshot;
            });
            bump_home_summary();
        }
        NodeEvent::PhotosChanged { device } if watched == Some(*device) || shelf_active => {
            if watched == Some(*device) {
                refresh_home_if_needed(*device, false, false, true);
            } else {
                refresh_shelf_photo_if_needed(*device, true);
            }
        }
        NodeEvent::DeviceRemoved(device) => {
            home_store(|s| {
                s.devices.remove(device);
                if s.watched == Some(*device) {
                    s.watched = None;
                }
            });
        }
        _ => {}
    }
}

fn refresh_shelf_photo_if_needed(device: DeviceId, force_photo: bool) {
    let (online, photos_avail) = core_host::host().hub.read(|s| {
        let online = s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. }));
        let avail = s.matrices.get(&device).and_then(|m| m.state("files.recent_photos"))
            == Some(FeatureState::Available);
        (online, avail)
    });
    if !online || !photos_avail {
        return;
    }
    let do_photo = home_store(|s| {
        let d = s.devices.entry(device).or_default();
        let should = !d.photo_busy && (force_photo || !d.photo_loaded);
        if should {
            d.photo_busy = true;
        }
        should
    });
    if do_photo {
        spawn_home_photo_fetch(device);
    }
}

fn spawn_home_photo_fetch(device: DeviceId) {
    let Some(node) = core_host::node() else {
        home_store(|s| {
            if let Some(d) = s.devices.get_mut(&device) {
                d.photo_busy = false;
            }
        });
        return;
    };
    core_host::spawn(async move {
        let Ok(items) = node.photo_list(device, None, None, 1).await else {
            home_store(|s| {
                if let Some(d) = s.devices.get_mut(&device) {
                    d.photo_busy = false;
                }
            });
            return;
        };
        let Some(item) = items.into_iter().next() else {
            home_store(|s| {
                let d = s.devices.entry(device).or_default();
                d.photo_loaded = true;
                d.photo_busy = false;
                d.photo_id.clear();
                d.photo_name.clear();
                d.photo_date = 0;
                d.photo_thumb.clear();
            });
            bump_home_summary();
            return;
        };
        let mut disk_path = crate::photos::thumb_path(device, &item.id);
        if !disk_path.exists()
            && let Ok(thumbs) = node.photo_thumbs(device, vec![item.id.clone()]).await
            && let Some(first) = thumbs.into_iter().next()
            && let Some(saved) = crate::photos::write_thumb(device, &first.id, &first.data)
        {
            disk_path = saved;
        }
        let thumb_url = if disk_path.exists() { crate::icons::file_url(&disk_path) } else { String::new() };
        let lower_name = item.name.to_ascii_lowercase();
        let is_screenshot = lower_name.contains("screenshot")
            || item.album.as_deref().is_some_and(|a| a.to_ascii_lowercase().contains("screenshot"));
        let is_video = item.duration.is_some() || item.id.starts_with("video:");
        home_store(|s| {
            let d = s.devices.entry(device).or_default();
            d.photo_loaded = true;
            d.photo_busy = false;
            d.photo_id = item.id;
            d.photo_name = item.name;
            d.photo_date = item.date;
            d.photo_thumb = thumb_url;
            d.photo_is_video = is_video;
            d.photo_is_screenshot = is_screenshot;
        });
        bump_home_summary();
    });
}

fn refresh_home_if_needed(device: DeviceId, force_sms: bool, force_calls: bool, force_photo: bool) {
    let (online, sms_avail, calls_avail, photos_avail) = core_host::host().hub.read(|s| {
        let online = s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. }));
        let m = s.matrices.get(&device);
        let avail = |f: &str| m.and_then(|m| m.state(f)) == Some(FeatureState::Available);
        (online, avail("messages.sms"), avail("calls.log"), avail("files.recent_photos"))
    });
    let Some(node) = core_host::node().filter(|_| online) else { return };
    let (do_sms, do_calls, do_photo) = home_store(|s| {
        if s.watched != Some(device) {
            return (false, false, false);
        }
        let d = s.devices.entry(device).or_default();
        let do_sms = sms_avail && !d.sms_busy && (force_sms || !d.sms_loaded);
        let do_calls = calls_avail && !d.calls_busy && (force_calls || !d.calls_loaded);
        let do_photo = photos_avail && !d.photo_busy && (force_photo || !d.photo_loaded);
        if do_sms {
            d.sms_busy = true;
        }
        if do_calls {
            d.calls_busy = true;
        }
        if do_photo {
            d.photo_busy = true;
        }
        (do_sms, do_calls, do_photo)
    });
    if do_sms {
        let node = node.clone();
        core_host::spawn(async move {
            match node.sms_threads(device, 40).await {
                Ok(mut threads) => {
                    crate::messages::drop_cleared_unread(&node, device, &mut threads).await;
                    update_home_sms(device, &threads);
                }
                Err(_) => home_store(|s| {
                    if let Some(d) = s.devices.get_mut(&device) {
                        d.sms_busy = false;
                    }
                }),
            }
        });
    }
    if do_calls {
        let node = node.clone();
        core_host::spawn(async move {
            match node.call_log(device, None, 25).await {
                Ok(entries) => update_home_calls(device, &entries),
                Err(_) => home_store(|s| {
                    if let Some(d) = s.devices.get_mut(&device) {
                        d.calls_busy = false;
                    }
                }),
            }
        });
    }
    if do_photo {
        spawn_home_photo_fetch(device);
    }
}

/// The Shelf window's title as its QML shows it: windows are found by title,
/// so in another language the English one isn't there.
fn shelf_title() -> String {
    crate::i18n::translate("ShelfWindow", "NectarLink Shelf")
}

/// Space between the tray media flyout and the taskbar, in logical pixels.
const FLYOUT_GAP: i32 = 10;

/// How long after the Shelf closes a toggle can't open it again. Clicking the
/// tray icon while the Shelf is open takes its focus on mouse-down, which closes
/// it, just before the click arrives and would open it again.
const SHELF_REOPEN_GUARD: std::time::Duration = std::time::Duration::from_millis(260);

/// The scale Qt adds on top of the monitor's: the app's UI size (set as
/// `QT_SCALE_FACTOR` by `set_ui_scale` in app_helpers.cpp before Qt starts),
/// or a `QT_SCALE_FACTOR` set by hand.
fn qt_scale_factor() -> f64 {
    parse_scale_factor(std::env::var("QT_SCALE_FACTOR").ok().as_deref())
}

/// `QT_SCALE_FACTOR` as a number, 1 when it's unset or not a positive number.
fn parse_scale_factor(value: Option<&str>) -> f64 {
    value.and_then(|v| v.trim().parse::<f64>().ok()).filter(|f| f.is_finite() && *f > 0.0).unwrap_or(1.0)
}

/// Native pixels per QML pixel on the tray's monitor: its DPI scale times Qt's own.
fn flyout_pixel_ratio(monitor_dpr: f64, qt_scale: f64) -> f64 {
    let dpr = if monitor_dpr.is_finite() && monitor_dpr > 0.0 { monitor_dpr } else { 1.0 };
    dpr * qt_scale
}

/// The flyout's native top-left for a window of `size` QML pixels, given the
/// tray's native rectangles and the native pixels per QML pixel.
fn native_flyout_position(
    anchor: (i32, i32, i32, i32),
    monitor: (i32, i32, i32, i32),
    work: (i32, i32, i32, i32),
    size: (i32, i32),
    ratio: f64,
) -> (i32, i32) {
    let native = |v: i32| (f64::from(v) * ratio).round() as i32;
    compute_flyout_position(anchor, monitor, work, (native(size.0), native(size.1)), native(FLYOUT_GAP))
}

fn media_flyout_title() -> String {
    crate::i18n::translate("MediaFlyoutWindow", "NectarLink Now playing")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaskbarEdge {
    Bottom,
    Top,
    Left,
    Right,
}

fn detect_taskbar_edge(
    anchor: (i32, i32, i32, i32),
    monitor: (i32, i32, i32, i32),
    work: (i32, i32, i32, i32),
) -> TaskbarEdge {
    let (mx, my, mw, mh) = monitor;
    let (wx, wy, ww, wh) = work;
    let bottom = (my + mh) - (wy + wh);
    let top = wy - my;
    let left = wx - mx;
    let right = (mx + mw) - (wx + ww);
    let max_bar = bottom.max(top).max(left).max(right);
    if max_bar > 0 {
        if bottom == max_bar {
            return TaskbarEdge::Bottom;
        }
        if top == max_bar {
            return TaskbarEdge::Top;
        }
        if left == max_bar {
            return TaskbarEdge::Left;
        }
        return TaskbarEdge::Right;
    }
    let (ax, ay, aw, ah) = anchor;
    let cx = ax + aw / 2;
    let cy = ay + ah / 2;
    let d_bottom = (my + mh - cy).abs();
    let d_top = (cy - my).abs();
    let d_left = (cx - mx).abs();
    let d_right = (mx + mw - cx).abs();
    let min_d = d_bottom.min(d_top).min(d_left).min(d_right);
    if d_bottom == min_d {
        TaskbarEdge::Bottom
    } else if d_top == min_d {
        TaskbarEdge::Top
    } else if d_right == min_d {
        TaskbarEdge::Right
    } else {
        TaskbarEdge::Left
    }
}

/// Computes the top-left `(x, y)` of a flyout of size `(fw, fh)` next to `anchor`
/// within `work` on `monitor`, with `gap` pixels of margin.
fn compute_flyout_position(
    anchor: (i32, i32, i32, i32),
    monitor: (i32, i32, i32, i32),
    work: (i32, i32, i32, i32),
    flyout: (i32, i32),
    gap: i32,
) -> (i32, i32) {
    let (ax, ay, aw, ah) = anchor;
    let (mx, my, mw, mh) = monitor;
    let (wx, wy, ww, wh) = work;
    let (fw, fh) = flyout;
    let acx = ax + aw / 2;
    let acy = ay + ah / 2;
    let clamp_range = |v: i32, lo: i32, hi: i32| if lo <= hi { v.clamp(lo, hi) } else { lo };
    let min_x = wx + gap;
    let max_x = wx + ww - fw - gap;
    let min_y = wy + gap;
    let max_y = wy + wh - fh - gap;

    match detect_taskbar_edge(anchor, monitor, work) {
        TaskbarEdge::Bottom => {
            let has_bar = (my + mh) > (wy + wh);
            let bottom_edge = if has_bar { wy + wh } else { ay };
            let x = clamp_range(acx - fw / 2, min_x, max_x);
            let y = clamp_range(bottom_edge - fh - gap, min_y, max_y);
            (x, y)
        }
        TaskbarEdge::Top => {
            let has_bar = wy > my;
            let top_edge = if has_bar { wy } else { ay + ah };
            let x = clamp_range(acx - fw / 2, min_x, max_x);
            let y = clamp_range(top_edge + gap, min_y, max_y);
            (x, y)
        }
        TaskbarEdge::Left => {
            let has_bar = wx > mx;
            let left_edge = if has_bar { wx } else { ax + aw };
            let x = clamp_range(left_edge + gap, min_x, max_x);
            let y = clamp_range(acy - fh / 2, min_y, max_y);
            (x, y)
        }
        TaskbarEdge::Right => {
            let has_bar = (mx + mw) > (wx + ww);
            let right_edge = if has_bar { wx + ww } else { ax };
            let x = clamp_range(right_edge - fw - gap, min_x, max_x);
            let y = clamp_range(acy - fh / 2, min_y, max_y);
            (x, y)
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

fn edge_drop_title() -> String {
    crate::i18n::translate("EdgeDropWindow", "NectarLink Drop")
}

#[cfg(windows)]
fn resolve_online_drop_device(current_device_idx: i32) -> Option<(DeviceId, String)> {
    core_host::host().hub.read(|s| {
        let idx = current_device_idx.max(0) as usize;
        let chosen = s
            .devices
            .get(idx)
            .filter(|d| matches!(d.link, LinkState::Online { .. }))
            .or_else(|| s.devices.iter().find(|d| matches!(d.link, LinkState::Online { .. })));
        chosen.map(|d| (d.id, d.info.name.clone()))
    })
}

#[cfg(windows)]
pub(crate) fn on_edge_drop_enter(open_on_device: bool) {
    let Some(qt) = controller() else { return };
    let _ = qt.queue(move |mut object| {
        let online_device = resolve_online_drop_device(object.current_device);
        let online = online_device.is_some();
        let name = online_device.map_or_else(|| tr!("App", "your phone"), |(_, n)| n);
        object.as_mut().set_edge_drop_phone_name(QString::from(&name));
        object.as_mut().set_edge_drop_sent(false);
        object.as_mut().set_edge_drop_online(online);
        object.as_mut().set_edge_drop_file_count(0);
        object.as_mut().set_edge_drop_open_on_device(open_on_device);
        object.as_mut().set_edge_drop_hovering(true);
        object.as_mut().set_edge_drop_open(true);
        platform::edge_drop::position_pill_window(&edge_drop_title());
    });
}

#[cfg(windows)]
pub(crate) fn on_edge_drop_link_changed() {
    let Some(qt) = controller() else { return };
    let _ = qt.queue(|mut object| {
        if !object.edge_drop_hovering {
            return;
        }
        let online_device = resolve_online_drop_device(object.current_device);
        let online = online_device.is_some();
        let name = online_device.map_or_else(|| tr!("App", "your phone"), |(_, n)| n);
        object.as_mut().set_edge_drop_phone_name(QString::from(&name));
        object.as_mut().set_edge_drop_online(online);
    });
}

#[cfg(windows)]
pub(crate) fn on_edge_drop_shift(open_on_device: bool) {
    let Some(qt) = controller() else { return };
    let _ = qt.queue(move |mut object| {
        if object.edge_drop_hovering && object.edge_drop_open_on_device != open_on_device {
            object.as_mut().set_edge_drop_open_on_device(open_on_device);
        }
    });
}

#[cfg(windows)]
pub(crate) fn on_edge_drop_leave() {
    let Some(qt) = controller() else { return };
    let _ = qt.queue(|mut object| {
        object.as_mut().set_edge_drop_hovering(false);
    });
}

#[cfg(windows)]
pub(crate) fn on_edge_drop_files(paths: Vec<std::path::PathBuf>, open_on_device: bool) {
    let Some(qt) = controller() else { return };
    let _ = qt.queue(move |mut object| {
        let count = i32::try_from(paths.len()).unwrap_or(i32::MAX);
        let Some((device, device_name)) = resolve_online_drop_device(object.current_device) else {
            object.as_mut().set_edge_drop_hovering(false);
            show_message(tr!("App", "No paired phone is connected."));
            return;
        };
        if open_on_device {
            crate::transfers::send_handoff(device, paths);
        } else {
            crate::transfers::send(device, paths);
        }
        object.as_mut().set_edge_drop_phone_name(QString::from(&device_name));
        object.as_mut().set_edge_drop_file_count(count);
        object.as_mut().set_edge_drop_online(true);
        object.as_mut().set_edge_drop_open_on_device(open_on_device);
        object.as_mut().set_edge_drop_hovering(false);
        object.as_mut().set_edge_drop_sent(true);
        object.as_mut().set_edge_drop_open(true);
    });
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

/// Clears the ask to play this PC's sound on `device`; whether it was that phone's.
fn take_pc_audio_prompt(device: DeviceId) -> bool {
    let mut was = false;
    core_host::host().hub.update(|s| {
        if s.pc_audio_prompt == Some(device) {
            s.pc_audio_prompt = None;
            was = true;
            Changes::REMOTE
        } else {
            Changes::NONE
        }
    });
    was
}

/// Takes the open "view this PC" prompt if it's `id`'s, with what it asked for.
fn take_pc_mirror_prompt(id: DeviceId) -> Option<nectarlink_core::MirrorStart> {
    let mut options = None;
    core_host::host().hub.update(|s| {
        if let Some((prompt_id, opts)) = s.pc_mirror_prompt.take() {
            if prompt_id == id {
                options = Some(opts);
            } else {
                s.pc_mirror_prompt = Some((prompt_id, opts));
            }
        }
        Changes::REMOTE
    });
    options
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn shelf_times_compare_in_milliseconds() {
        assert_eq!(unix_ms(1_761_800_000), 1_761_800_000_000, "the timeline's seconds");
        assert_eq!(unix_ms(1_761_800_000_123), 1_761_800_000_123, "already milliseconds");
    }

    #[test]
    fn phone_colors_come_from_the_connected_phone_when_an_old_pairing_shares_its_name() {
        let phone = |n: u8, accent: u32, online: bool| crate::state::DeviceView {
            id: DeviceId([n; 32]),
            info: nectarlink_core::DeviceInfo {
                name: "Galaxy".into(),
                kind: nectarlink_core::DeviceKind::Phone,
                os: "android".into(),
                os_ver: "16".into(),
                model: None,
                accent: Some(accent),
                screen: None,
                install_id: None,
            },
            paired_at: i64::from(n),
            link: if online {
                LinkState::Online { path: nectarlink_core::ConnectionPath::Lan, rtt_ms: 4 }
            } else {
                LinkState::Offline { last_seen: None }
            },
            battery: None,
            power: nectarlink_core::PowerLevel::Basic,
            reconnect: true,
            proximity: None,
        };
        // The stale pairing is listed first and has its own (old) color.
        let devices = [phone(1, 0xFF00_00FF, false), phone(2, 0xFFFF_8800, true)];
        let entries: serde_json::Value = serde_json::from_str(&phone_colors_json(&devices)).unwrap();
        let entries = entries.as_array().unwrap();
        assert_eq!(entries.len(), 1, "one entry per name");
        assert_eq!(entries[0]["id"], DeviceId([2; 32]).to_string(), "the connected phone");
        let expected = crate::palette::scheme_json(material_colors::color::Rgb::new(0xFF, 0x88, 0x00));
        assert_eq!(entries[0]["scheme"], serde_json::json!(expected));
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

    #[test]
    fn flyout_placement_handles_all_taskbar_edges_and_secondary_monitors() {
        let mon = (0, 0, 1920, 1080);
        let flyout = (364, 260);
        let gap = 10;

        // Bottom taskbar: icon near right edge clamps inside right margin, above taskbar.
        let pos = compute_flyout_position((1780, 1044, 24, 24), mon, (0, 0, 1920, 1032), flyout, gap);
        assert_eq!(pos, (1920 - 364 - 10, 1032 - 260 - 10));

        // Bottom taskbar: icon in the middle centers above it.
        let pos = compute_flyout_position((1000, 1044, 24, 24), mon, (0, 0, 1920, 1032), flyout, gap);
        assert_eq!(pos, (1012 - 182, 1032 - 260 - 10));

        // Top taskbar: sits below the top taskbar.
        let pos = compute_flyout_position((1780, 12, 24, 24), mon, (0, 48, 1920, 1032), flyout, gap);
        assert_eq!(pos, (1920 - 364 - 10, 48 + 10));

        // Left taskbar: sits to the right of the left taskbar, aligned with icon vertically.
        let pos = compute_flyout_position((20, 500, 24, 24), mon, (64, 0, 1856, 1080), flyout, gap);
        assert_eq!(pos, (64 + 10, 512 - 130));

        // Right taskbar: sits to the left of the right taskbar.
        let pos = compute_flyout_position((1876, 500, 24, 24), mon, (0, 0, 1856, 1080), flyout, gap);
        assert_eq!(pos, (1856 - 364 - 10, 512 - 130));

        // Secondary monitor to the left (negative X coordinates).
        let left_mon = (-1920, 0, 1920, 1080);
        let left_work = (-1920, 0, 1920, 1032);
        let pos = compute_flyout_position((-140, 1044, 24, 24), left_mon, left_work, flyout, gap);
        assert_eq!(pos, (-364 - 10, 1032 - 260 - 10));

        // Auto-hidden bottom taskbar (work == monitor): sits above the icon itself.
        let pos = compute_flyout_position((1780, 1044, 24, 24), mon, mon, flyout, gap);
        assert_eq!(pos, (1920 - 364 - 10, 1044 - 260 - 10));
    }

    #[test]
    fn native_flyout_placement_includes_the_ui_size() {
        let mon = (0, 0, 1920, 1080);
        let work = (0, 0, 1920, 1032);
        let icon = (1780, 1044, 24, 24);

        // UI size 150% on a 100% monitor: the 364 x 260 flyout is 546 x 390 native
        // pixels, and it still ends inside the work area, clear of the taskbar.
        let ratio = flyout_pixel_ratio(1.0, parse_scale_factor(Some("1.5")));
        assert_eq!(ratio, 1.5);
        let (x, y) = native_flyout_position(icon, mon, work, (364, 260), ratio);
        assert_eq!((x, y), (1920 - 546 - 15, 1032 - 390 - 15));
        assert!(x >= 0 && x + 546 <= 1920 && y >= 0 && y + 390 <= 1032);

        // Both scales together: 125% UI on a 150% monitor.
        let ratio = flyout_pixel_ratio(1.5, 1.25);
        let (x, y) = native_flyout_position(
            (2780, 1566, 36, 36),
            (0, 0, 2880, 1620),
            (0, 0, 2880, 1548),
            (364, 260),
            ratio,
        );
        assert_eq!((x, y), (2880 - 683 - 19, 1548 - 488 - 19));

        // At 100% everywhere it matches the plain placement.
        let ratio = flyout_pixel_ratio(1.0, parse_scale_factor(None));
        assert_eq!(
            native_flyout_position(icon, mon, work, (364, 260), ratio),
            (1920 - 364 - 10, 1032 - 260 - 10)
        );
    }

    #[test]
    fn scale_factor_parsing_falls_back_to_one() {
        assert_eq!(parse_scale_factor(None), 1.0);
        assert_eq!(parse_scale_factor(Some(" 2 ")), 2.0);
        assert_eq!(parse_scale_factor(Some("1.75")), 1.75);
        for bad in ["", "abc", "0", "-1.5", "NaN", "inf"] {
            assert_eq!(parse_scale_factor(Some(bad)), 1.0, "{bad}");
        }
        assert_eq!(flyout_pixel_ratio(0.0, 1.5), 1.5);
        assert_eq!(flyout_pixel_ratio(f64::NAN, 1.0), 1.0);
    }

    // ---- The JSON QML reads (refactor characterisation): field names and types stay put ----

    fn parse(json: &str) -> serde_json::Value {
        serde_json::from_str(json).expect("valid JSON")
    }

    // Home's cards read AppController.homeSummary(device).
    #[test]
    fn home_summary_keeps_the_shape_qml_reads() {
        let device = DeviceId([0xA7; 32]);
        home_store(|s| {
            s.devices.insert(
                device,
                HomeDeviceSummary {
                    sms_loaded: true,
                    sms_busy: false,
                    unread_messages: 3,
                    unread_sender: "Sam".into(),
                    calls_loaded: true,
                    calls_busy: false,
                    missed_calls: 1,
                    missed_caller: "Alex".into(),
                    photo_loaded: true,
                    photo_busy: false,
                    photo_id: "p1".into(),
                    photo_name: "IMG_1.jpg".into(),
                    photo_date: 1_700_000_000,
                    photo_thumb: "data:image/jpeg;base64,AAAA".into(),
                    photo_is_video: false,
                    photo_is_screenshot: true,
                },
            )
        });
        let summary = home_summary_json(device);
        home_store(|s| s.devices.remove(&device));
        assert_eq!(
            parse(&summary),
            serde_json::json!({
                "smsReady": true,
                "unreadMessages": 3,
                "unreadSender": "Sam",
                "callsReady": true,
                "missedCalls": 1,
                "missedCaller": "Alex",
                "photoReady": true,
                "photoId": "p1",
                "photoName": "IMG_1.jpg",
                "photoDate": 1_700_000_000,
                "photoThumb": "data:image/jpeg;base64,AAAA",
                "photoIsVideo": false,
                "photoIsScreenshot": true,
            })
        );
        assert_eq!(home_summary_json(DeviceId([0xA8; 32])), "", "a phone Home hasn't read yet");
    }

    // Home's LocalSend card reads AppController.localsendPeersJson.
    #[test]
    fn localsend_peers_keep_the_shape_qml_reads() {
        let id = DeviceId([0x5C; 32]);
        let peer = |device_model: Option<&str>| nectarlink_core::LocalSendPeer {
            id,
            alias: "Nice Mango".into(),
            device_model: device_model.map(Into::into),
            device_type: "mobile".into(),
            fingerprint: "ab12".into(),
            ip: "192.168.1.20".into(),
            port: 53317,
            protocol: "https".into(),
        };
        assert_eq!(
            parse(&localsend_peers_json(vec![peer(Some("Pixel 9")), peer(None)])),
            serde_json::json!([
                {
                    "id": id.to_string(),
                    "alias": "Nice Mango",
                    "deviceModel": "Pixel 9",
                    "deviceType": "mobile",
                    "fingerprint": "ab12",
                    "ip": "192.168.1.20",
                    "port": 53317,
                    "protocol": "https",
                },
                {
                    "id": id.to_string(),
                    "alias": "Nice Mango",
                    "deviceModel": "",
                    "deviceType": "mobile",
                    "fingerprint": "ab12",
                    "ip": "192.168.1.20",
                    "port": 53317,
                    "protocol": "https",
                },
            ])
        );
        assert_eq!(localsend_peers_json(Vec::new()), "[]");
    }

    #[test]
    fn retention_bursts_schedule_one_walk_and_one_catch_up() {
        let mut refresh = RetentionRefresh::default();
        assert!(refresh.schedule());
        assert!(refresh.start());
        for _ in 0..100 {
            assert!(!refresh.schedule());
            assert!(!refresh.start());
        }
        assert!(refresh.finish());
        assert!(refresh.start());
        assert!(!refresh.finish());
    }

    // Settings' Storage and privacy reads AppController.dataRetentionSummary.
    #[test]
    fn data_retention_keeps_the_shape_qml_reads() {
        let counts = nectarlink_core::DataRetentionCounts {
            clipboard_items: 4,
            clipboard_bytes: 2048,
            timeline_items: 12,
            timeline_retention_days: 30,
            chat_threads: 2,
            chat_messages: 9,
            received_file_records: 5,
        };
        assert_eq!(
            parse(&data_retention_json(&counts, (7, true, 4096), 3, (6, 120, 8192), (10, 65536))),
            serde_json::json!({
                "clipboardItems": 4,
                "clipboardBytes": 2048,
                "timelineItems": 12,
                "timelineRetentionDays": 30,
                "notificationHistory": 7,
                "notificationHistoryEnabled": true,
                "notificationImageBytes": 4096,
                "chatThreads": 2,
                "chatMessages": 9,
                "cachedSmsThreads": 6,
                "cachedSmsMessages": 120,
                "messageAttachmentBytes": 8192,
                "photoThumbFiles": 10,
                "photoThumbBytes": 65536,
                // The core's received files and the finished transfers here.
                "receivedFileRecords": 8,
            })
        );
    }

    // The relay sheet reads AppController.relaySnapshot() and relayProbes,
    // which are the core's types as serde writes them.
    #[test]
    fn relay_snapshot_and_probes_keep_the_shape_qml_reads() {
        use nectarlink_core::relays::{
            HomeRelay, RelayProbe, RelayRegion, RelayRoute, RelayServer, RelaySnapshot,
        };
        let url = "https://relay.example.net/";
        let snapshot = RelaySnapshot {
            servers: vec![RelayServer {
                url: url.into(),
                provider: "number 0".into(),
                region: RelayRegion::Europe,
                enabled: true,
            }],
            home: vec![HomeRelay { url: url.into(), connected: true, failed: false }],
            routes: vec![RelayRoute { device: "Pixel 9".into(), url: url.into() }],
        };
        assert_eq!(
            serde_json::to_value(&snapshot).unwrap(),
            serde_json::json!({
                "servers": [{ "url": url, "provider": "number 0", "region": "europe", "enabled": true }],
                "home": [{ "url": url, "connected": true, "failed": false }],
                "routes": [{ "device": "Pixel 9", "url": url }],
            })
        );
        let regions = [
            RelayRegion::NorthAmericaEast,
            RelayRegion::NorthAmericaWest,
            RelayRegion::Europe,
            RelayRegion::AsiaPacific,
            RelayRegion::Custom,
        ]
        .map(|r| serde_json::to_value(r).unwrap());
        assert_eq!(
            regions,
            ["north_america_east", "north_america_west", "europe", "asia_pacific", "custom"]
                .map(serde_json::Value::from)
        );
        let probes = vec![
            RelayProbe { url: url.into(), rtt_ms: Some(42), timed_out: false },
            RelayProbe { url: url.into(), rtt_ms: None, timed_out: true },
        ];
        assert_eq!(
            serde_json::to_value(&probes).unwrap(),
            serde_json::json!([
                { "url": url, "rtt_ms": 42, "timed_out": false },
                { "url": url, "rtt_ms": null, "timed_out": true },
            ])
        );
    }

    #[test]
    fn shelf_clip_image_extension_picks_jpg_for_jpeg_and_png_otherwise() {
        assert_eq!(shelf_clip_image_extension("image/jpeg"), "jpg");
        assert_eq!(shelf_clip_image_extension("IMAGE/JPEG; charset=binary"), "jpg");
        assert_eq!(shelf_clip_image_extension("image/png"), "png");
        assert_eq!(shelf_clip_image_extension(""), "png");
    }

    #[test]
    fn device_can_take_clips_checks_matrix_and_offline_toggle() {
        use nectarlink_core::features::{
            Effort, FeatureState, Role, UnsupportedReason, Upgrade, UpgradeAction,
        };
        assert!(device_can_take_clips(Some(FeatureState::Available), Some(false)));
        assert!(device_can_take_clips(
            Some(FeatureState::Partial { limit: "manual", upgrade: None }),
            Some(false)
        ));
        assert!(!device_can_take_clips(
            Some(FeatureState::Locked {
                upgrade: Upgrade {
                    action: UpgradeAction::UpdateApp(Role::Desktop),
                    effort: Effort::Minutes(1),
                },
            }),
            Some(true)
        ));
        assert!(!device_can_take_clips(
            Some(FeatureState::Unsupported { reason: UnsupportedReason::DeviceKinds }),
            Some(true)
        ));
        assert!(device_can_take_clips(None, None));
        assert!(device_can_take_clips(None, Some(true)));
        assert!(!device_can_take_clips(None, Some(false)));
    }

    // ---- What AppController shows QML (refactor characterisation) ----
    //
    // Splitting AppController and moving its lists to list models must keep
    // every property, invokable and signal QML reads, with its type, start
    // value and JSON shape, and every role of the list models. When members
    // move to other files, add those files to the scans: the lists stay.

    /// Where AppController is declared and implemented.
    const APP_CONTROLLER_SOURCES: &[&str] = &["src/bridge/app.rs", "src/bridge/app"];

    /// The Rust files at `paths` (a file, or every `.rs` file under a
    /// folder), relative to the crate, joined. Paths that don't exist are
    /// left out.
    fn sources(paths: &[&str]) -> String {
        fn read(path: &std::path::Path, out: &mut String) {
            if path.is_dir() {
                let mut entries: Vec<_> =
                    std::fs::read_dir(path).unwrap().flatten().map(|e| e.path()).collect();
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
    fn camel(snake: &str) -> String {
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

    fn cxx_name(attributes: &[&str]) -> Option<String> {
        let attribute = attributes.iter().find(|a| a.contains("cxx_name"))?;
        Some(attribute.split('"').nth(1)?.to_owned())
    }

    /// `text` split at the commas outside brackets.
    fn split_top_level(text: &str) -> Vec<String> {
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
    fn qml_signature(declaration: &str, attributes: &[&str], auto: bool) -> String {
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
    struct Members {
        /// `name: Type`, plus any flag other than `cxx_name` in brackets.
        properties: Vec<String>,
        invokables: Vec<String>,
        signals: Vec<String>,
    }

    fn bridge_members(source: &str) -> Members {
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
                    if invokable {
                        members.invokables.push(signature)
                    } else {
                        members.signals.push(signature)
                    }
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
                let name = cxx_name(&[line])
                    .unwrap_or_else(|| if auto { camel(parts[1]) } else { parts[1].to_owned() });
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

    fn sorted(mut items: Vec<String>) -> Vec<String> {
        items.sort();
        items
    }

    fn owned(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    /// Every property QML reads on AppController, with its type.
    const APP_CONTROLLER_PROPERTIES: &[&str] = &[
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
        "layerShellSupported: bool",
        "currentPage: QString",
        "currentDevice: i32",
        "pendingDial: QString",
        "clipboardHistoryPolicy: QString",
        "clipboardHistory: QString",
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
        "commandPaletteResults: QString",
        "commandPaletteOpenMs: f64",
        "dataRetentionSummary: QString",
        "localsendEnabled: bool",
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

    #[test]
    fn app_controller_keeps_every_property_qml_reads() {
        let members = bridge_members(&sources(APP_CONTROLLER_SOURCES));
        assert_eq!(APP_CONTROLLER_PROPERTIES.len(), 93);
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
            "openNowPlaying()",
            "showIslandTransferMenu(i32, i32) -> QString",
            "toggleLocalsend(bool)",
            "refreshLocalsend()",
            "workArea() -> QMap_QString_QVariant",
            "lookUnderIsland(i32, i32, i32, i32)",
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
            "searchCommandPalette(&QString)",
            "runCommandPalette(&QString)",
            "noteCommandPaletteShown()",
            "filePickerShown(&QString, &QString)",
            "refreshToastsEnabled()",
            "runDoctor()",
            "doctorFix(&QString)",
            "testConnection()",
            "checkForUpdates()",
            "installUpdate()",
            "logsUrl() -> QString",
            "readLog(&QString) -> QString",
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
        let signals = [
            "toast(QString)",
            "shelfPressedAway()",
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
            "doctorRequested()",
            "webShareRequested()",
            "whatsNewRequested()",
            "filePickerRequested()",
            "handoffFilePickerRequested()",
            "customizeHomeRequested()",
            "mediaFlyoutHoverLeft()",
            "islandShowRequested()",
        ];
        assert_eq!((invokables.len(), signals.len()), (141, 21));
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
            ("ringing_from", &c.ringing_from),
            ("wallpaper_colors", &c.wallpaper_colors),
            ("system_accent", &c.system_accent),
            ("phone_colors", &c.phone_colors),
            ("version", &c.version),
            ("doctor_checks", &c.doctor_checks),
            ("link_test_results", &c.link_test_results),
            ("relay_probes", &c.relay_probes),
            ("pc_beacon", &c.pc_beacon),
            ("bluetooth_link_status", &c.bluetooth_link_status),
            ("update_version", &c.update_version),
            ("update_status", &c.update_status),
            ("remote_prompt_device_id", &c.remote_prompt_device_id),
            ("remote_prompt_device_name", &c.remote_prompt_device_name),
            ("pc_mirror_prompt_device_id", &c.pc_mirror_prompt_device_id),
            ("pc_mirror_prompt_device_name", &c.pc_mirror_prompt_device_name),
            ("pc_audio_prompt_device_id", &c.pc_audio_prompt_device_id),
            ("pc_audio_prompt_device_name", &c.pc_audio_prompt_device_name),
            ("pc_mirror_device_name", &c.pc_mirror_device_name),
            ("wake_adapter", &c.wake_adapter),
            ("wake_state", &c.wake_state),
            ("current_page", &c.current_page),
            ("pending_dial", &c.pending_dial),
            ("clipboard_history_policy", &c.clipboard_history_policy),
            ("clipboard_history", &c.clipboard_history),
            ("timeline_preview", &c.timeline_preview),
            ("device_badges", &c.device_badges),
            ("continuity_camera_status", &c.continuity_camera_status),
            ("continuity_paste_prompt_title", &c.continuity_paste_prompt_title),
            ("continuity_paste_prompt_body", &c.continuity_paste_prompt_body),
            ("command_palette_results", &c.command_palette_results),
            ("data_retention_summary", &c.data_retention_summary),
            ("localsend_peers_json", &c.localsend_peers_json),
            ("shelf_items", &c.shelf_items),
            ("edge_drop_phone_name", &c.edge_drop_phone_name),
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
            ("whats_new_pending", c.whats_new_pending),
            ("system_dark", c.system_dark),
            ("reduce_motion", c.reduce_motion),
            ("power_saver", c.power_saver),
            ("toasts_enabled", c.toasts_enabled),
            ("doctor_busy", c.doctor_busy),
            ("link_test_busy", c.link_test_busy),
            ("relay_check_busy", c.relay_check_busy),
            ("can_update", c.can_update),
            ("can_install_unattended", c.can_install_unattended),
            ("update_busy", c.update_busy),
            ("pc_mirror_prompt_camera", c.pc_mirror_prompt_camera),
            ("pc_mirror_active", c.pc_mirror_active),
            ("pc_mirror_camera", c.pc_mirror_camera),
            ("laser_active", c.laser_active),
            ("on_niri", c.on_niri),
            ("layer_shell_supported", c.layer_shell_supported),
            ("continuity_camera_busy", c.continuity_camera_busy),
            ("continuity_paste_prompt_visible", c.continuity_paste_prompt_visible),
            ("command_palette_open", c.command_palette_open),
            ("localsend_enabled", c.localsend_enabled),
            ("localsend_receiving", c.localsend_receiving),
            ("shelf_open", c.shelf_open),
            ("shelf_no_activate", c.shelf_no_activate),
            ("media_flyout_open", c.media_flyout_open),
            ("media_flyout_hover", c.media_flyout_hover),
            ("media_flyout_no_activate", c.media_flyout_no_activate),
            ("edge_drop_open", c.edge_drop_open),
            ("edge_drop_hovering", c.edge_drop_hovering),
            ("edge_drop_sent", c.edge_drop_sent),
            ("edge_drop_online", c.edge_drop_online),
            ("edge_drop_open_on_device", c.edge_drop_open_on_device),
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
            ("home_summary_revision", c.home_summary_revision),
            ("unread_messages_badge", c.unread_messages_badge),
            ("missed_calls_badge", c.missed_calls_badge),
            ("notifications_badge", c.notifications_badge),
            ("media_flyout_revision", c.media_flyout_revision),
            ("edge_drop_file_count", c.edge_drop_file_count),
        ] {
            assert_eq!(value, 0, "{name}");
            declared.push(format!("{}: i32", camel(name)));
        }
        for (name, value) in [
            ("update_progress", c.update_progress),
            ("update_checked_at", c.update_checked_at),
            ("command_palette_open_ms", c.command_palette_open_ms),
        ] {
            assert_eq!(value, 0.0, "{name}");
            declared.push(format!("{}: f64", camel(name)));
        }
        for (name, value) in [("laser_x", c.laser_x), ("laser_y", c.laser_y)] {
            assert_eq!(value, 0.0, "{name}");
            declared.push(format!("{}: f32", camel(name)));
        }
        assert_eq!(c.ringing_devices, QStringList::default());
        declared.push("ringingDevices: QStringList".to_owned());
        // These are all of them.
        assert_eq!(sorted(declared), sorted(owned(APP_CONTROLLER_PROPERTIES)));
    }

    /// The body of the first `fn name(` after `anchor`, up to its closing
    /// brace (found by rustfmt's indentation).
    fn fn_body(source: &str, anchor: &str, name: &str) -> String {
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

    // What QML sees once `initialize` has run, before any refresh: the
    // properties it sets, and the fixed values among them.
    #[test]
    fn app_controller_initialize_sets_the_start_values_qml_reads() {
        let source = sources(APP_CONTROLLER_SOURCES);
        let body = fn_body(&source, "impl cxx_qt::Initialize for qobject::AppController", "initialize");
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
        let names: Vec<String> = set.iter().map(|(name, _)| name.clone()).collect();
        assert_eq!(
            sorted(names),
            sorted(owned(&[
                "version",
                "on_niri",
                "layer_shell_supported",
                "notifications_paused",
                "whats_new_pending",
                "current_page",
                "can_update",
                "can_install_unattended",
                "update_status",
                "update_checked_at",
                "update_progress",
                "clipboard_history",
                "timeline_preview",
                "command_palette_results",
                "data_retention_summary",
                "localsend_peers_json",
                "shelf_items",
                "phone_colors",
                "toasts_enabled",
            ]))
        );
        for (name, value) in [
            ("version", r#"QString::from(env!("CARGO_PKG_VERSION"))"#),
            ("current_page", r#"QString::from("home")"#),
            // Nothing downloading: no empty bar.
            ("update_progress", "-1.0"),
            ("command_palette_results", r#"QString::from("[]")"#),
            ("data_retention_summary", "QString::default()"),
            ("localsend_peers_json", r#"QString::from("[]")"#),
            ("shelf_items", "QString::default()"),
            ("toasts_enabled", "true"),
        ] {
            assert!(set.iter().any(|(n, v)| n == name && v == value), "{name} starts at {value}: {set:?}");
        }
    }

    /// The JSON value's shape: each string, number, bool and null by its kind,
    /// objects and arrays kept as they are.
    fn shape(value: &serde_json::Value) -> serde_json::Value {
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
    fn json_object_keys(body: &str) -> std::collections::BTreeSet<Vec<String>> {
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

    fn key_sets(objects: &[&[&str]]) -> std::collections::BTreeSet<Vec<String>> {
        objects.iter().map(|keys| sorted(owned(keys))).collect()
    }

    // Settings reads AppController.systemAccent.
    #[test]
    fn system_accent_keeps_the_shape_qml_reads() {
        assert_eq!(
            parse(&accent_json([0x12, 0x34, 0xAB], [0xCD, 0xEF, 0x01])),
            serde_json::json!({ "light": "#1234AB", "dark": "#CDEF01" })
        );
    }

    // The theme reads AppController.wallpaperColors: a tokens.json seed.
    #[test]
    fn wallpaper_colors_keep_the_shape_qml_reads() {
        let scheme = crate::palette::scheme_json(material_colors::color::Rgb::new(0x33, 0x66, 0x99));
        let roles = [
            "primary",
            "onPrimary",
            "primaryContainer",
            "onPrimaryContainer",
            "secondaryContainer",
            "onSecondaryContainer",
            "surface",
            "surfaceContainerLow",
            "surfaceContainer",
            "surfaceContainerHigh",
            "surfaceContainerHighest",
            "onSurface",
            "onSurfaceVariant",
            "outline",
            "outlineVariant",
        ];
        let palette: serde_json::Map<String, serde_json::Value> =
            roles.iter().map(|r| ((*r).to_owned(), "string".into())).collect();
        assert_eq!(
            shape(&scheme),
            serde_json::json!({ "seed": "string", "achromatic": "bool", "light": palette, "dark": palette })
        );
        assert_eq!(scheme["seed"], "#336699");
        let hex = |v: &serde_json::Value| {
            let s = v.as_str().unwrap();
            s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
        };
        for side in ["light", "dark"] {
            for role in roles {
                assert!(hex(&scheme[side][role]), "{side}.{role}: {}", scheme[side][role]);
            }
        }
    }

    fn phone_view(n: u8, name: &str, accent: Option<u32>, online: bool) -> crate::state::DeviceView {
        crate::state::DeviceView {
            id: DeviceId([n; 32]),
            info: nectarlink_core::DeviceInfo {
                name: name.into(),
                kind: nectarlink_core::DeviceKind::Phone,
                os: "android".into(),
                os_ver: "16".into(),
                model: None,
                accent,
                screen: None,
                install_id: None,
            },
            paired_at: i64::from(n),
            link: if online {
                LinkState::Online { path: nectarlink_core::ConnectionPath::Lan, rtt_ms: 4 }
            } else {
                LinkState::Offline { last_seen: None }
            },
            battery: None,
            power: nectarlink_core::PowerLevel::Basic,
            reconnect: true,
            proximity: None,
        }
    }

    // Settings' color picker reads AppController.phoneColors.
    #[test]
    fn phone_colors_keep_the_shape_qml_reads() {
        assert_eq!(
            parse(&phone_colors_json(&[])),
            serde_json::json!([{
                "id": "",
                "key": "phone",
                "name": "",
                "label": "My phone's colors",
                "hasAccent": false,
                "scheme": null,
            }])
        );
        let scheme = crate::palette::scheme_json(material_colors::color::Rgb::new(0xFF, 0x88, 0x00));
        let one = phone_view(0x31, "Galaxy", Some(0xFFFF_8800), true);
        assert_eq!(
            parse(&phone_colors_json(&[one])),
            serde_json::json!([{
                "id": DeviceId([0x31; 32]).to_string(),
                "key": "phone",
                "name": "Galaxy",
                "label": "My phone's colors",
                "hasAccent": true,
                "scheme": scheme,
            }])
        );
        let (a, b) = (DeviceId([0x32; 32]), DeviceId([0x33; 32]));
        let two = [phone_view(0x32, "Pixel", Some(0xFFFF_8800), true), phone_view(0x33, "Tab", None, false)];
        assert_eq!(
            parse(&phone_colors_json(&two)),
            serde_json::json!([
                {
                    "id": a.to_string(),
                    "key": format!("phone:{a}"),
                    "name": "Pixel",
                    "label": "My phone's colors (Pixel)",
                    "hasAccent": true,
                    "scheme": scheme,
                },
                {
                    "id": b.to_string(),
                    "key": format!("phone:{b}"),
                    "name": "Tab",
                    "label": "My phone's colors (Tab)",
                    "hasAccent": false,
                    "scheme": null,
                },
            ])
        );
    }

    // The Connection Doctor reads AppController.doctorChecks, which
    // diagnose_in_background writes as serde writes the doctor's checks.
    #[test]
    fn doctor_checks_keep_the_shape_qml_reads() {
        use crate::doctor::{Check, Outcome};
        let _: fn(&crate::doctor::Facts, i64) -> Vec<Check> = crate::doctor::diagnose;
        let check = |id: &str, outcome: Outcome, fix: Option<&'static str>| Check {
            id: id.into(),
            outcome,
            title: "Title".into(),
            detail: "Detail".into(),
            fix,
        };
        let checks = [
            check("a", Outcome::Fail, Some("firewall")),
            check("b", Outcome::Warn, None),
            check("c", Outcome::Ok, None),
        ];
        assert_eq!(
            parse(&serde_json::to_string(&checks).unwrap()),
            serde_json::json!([
                { "id": "a", "outcome": "fail", "title": "Title", "detail": "Detail", "fix": "firewall" },
                { "id": "b", "outcome": "warn", "title": "Title", "detail": "Detail" },
                { "id": "c", "outcome": "ok", "title": "Title", "detail": "Detail" },
            ])
        );
    }

    // The Doctor's link test reads AppController.linkTestResults, which
    // test_connection writes as serde writes the doctor's rows.
    #[test]
    fn link_test_results_keep_the_shape_qml_reads() {
        use crate::doctor::LinkTestRow;
        let _: fn(&str, &nectarlink_core::Result<nectarlink_core::LinkTest>) -> LinkTestRow =
            crate::doctor::link_test_row;
        let rows = [
            LinkTestRow { title: "Pixel 9".into(), detail: "On this network".into(), ok: true },
            crate::doctor::no_device_to_test(),
        ];
        assert_eq!(
            parse(&serde_json::to_string(&rows).unwrap()),
            serde_json::json!([
                { "title": "Pixel 9", "detail": "On this network", "ok": true },
                { "title": "No phone is connected", "detail": "Connect your phone, then test again.", "ok": false },
            ])
        );
    }

    // Settings and the Shelf read AppController.clipboardHistoryPolicy. It's
    // made from the running node, so its keys are read from the code and its
    // values' types from the node's.
    #[test]
    fn clipboard_history_policy_keeps_the_shape_qml_reads() {
        let _: fn(&nectarlink_core::Node) -> (bool, usize, i64) =
            nectarlink_core::Node::clipboard_history_policy;
        let source = sources(APP_CONTROLLER_SOURCES);
        assert_eq!(
            json_object_keys(&fn_body(&source, "", "refresh_clipboard_history_policy")),
            key_sets(&[&["incognito", "items", "seconds"]])
        );
    }

    // The Command Palette reads AppController.commandPaletteResults: a list of
    // its candidates. Searching needs the running host, so the keys are read
    // from the code and the values' types from the candidate's fields.
    #[test]
    fn command_palette_results_keep_the_shape_qml_reads() {
        fn text<T: Into<serde_json::Value>>(_: &T) {}
        let _ = |c: &crate::command_palette::PaletteCandidate| {
            for field in [&c.id, &c.title, &c.subtitle, &c.category, &c.icon, &c.badge, &c.shortcut] {
                text::<String>(field);
            }
        };
        let _: fn(&str) -> String = crate::command_palette::search;
        let source = sources(&["src/command_palette.rs", "src/command_palette"]);
        assert_eq!(
            json_object_keys(&fn_body(&source, "impl PaletteCandidate {", "to_json")),
            key_sets(&[&["id", "title", "subtitle", "category", "icon", "badge", "shortcut"]])
        );
    }

    // The Shelf reads AppController.shelfItems. It's made from the running
    // host, so the keys of each object are read from the code.
    #[test]
    fn shelf_items_keep_the_shape_qml_reads() {
        let source = sources(APP_CONTROLLER_SOURCES);
        assert_eq!(
            json_object_keys(&fn_body(&source, "", "compute_shelf_items_json")),
            key_sets(&[
                &[
                    "hasDevice",
                    "deviceId",
                    "deviceName",
                    "deviceIsPc",
                    "online",
                    "devices",
                    "latestPhoto",
                    "latestScreenshot",
                    "currentClip",
                    "recentFiles",
                ],
                // latestPhoto and latestScreenshot
                &["id", "name", "date", "thumbUrl", "localPath"],
                // currentClip
                &["id", "kind", "text", "imageDataUrl", "deviceName", "localPath"],
                // recentFiles
                &["name", "path", "size", "deviceName"],
            ])
        );
        // devices
        assert_eq!(
            json_object_keys(&fn_body(&source, "", "shelf_devices_json")),
            key_sets(&[&["id", "name", "isPc", "online", "canClip"]])
        );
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
        let models: [(&str, &[&str]); 8] = [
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
