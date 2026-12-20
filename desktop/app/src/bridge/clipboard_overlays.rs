// SPDX-License-Identifier: GPL-3.0-or-later
//! `ClipboardOverlays`: the clipboard and the small windows over other apps:
//! clipboard history's limits and calls, the Home timeline preview, the
//! slide-out Shelf, the Now playing flyout beside the tray icon, the
//! screen-edge drop pill and the presentation laser pointer.
//!
//! App.qml reads it at startup to make and remove those windows, so QML has it
//! before the tray, the edge drop hook or the laser need it.

use std::{
    pin::Pin,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QVariant};
use nectarlink_core::{DeviceId, Error, LinkState};

use super::app::{describe, show_message, show_offline_queued_toast};
use crate::{
    core_host,
    i18n::tr,
    platform::{self, tray},
    state::Changes,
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
        /// Clipboard history limits as JSON: `{ incognito, items, seconds }`
        /// (`seconds` 0 keeps clips until they're deleted); empty before the core is up.
        #[qproperty(QString, clipboard_history_policy)]
        /// Latest 4 timeline entries for the Home page card, as JSON.
        #[qproperty(QString, timeline_preview)]
        /// Whether the presentation laser pointer overlay is showing, and its
        /// normalized position on the primary screen (`0.0..=1.0`).
        #[qproperty(bool, laser_active)]
        #[qproperty(f32, laser_x)]
        #[qproperty(f32, laser_y)]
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
        type ClipboardOverlays = super::ClipboardOverlaysRust;

        /// Sends what's copied on this PC to a device.
        #[qinvokable]
        #[cxx_name = "sendClipboard"]
        fn send_clipboard(self: &ClipboardOverlays, device: &QString);
        /// Sends an item from local clipboard history to a device (or queues it when offline).
        #[qinvokable]
        fn send_clipboard_history(self: &ClipboardOverlays, device: &QString, id: &QString);
        /// Copies an item from local clipboard history back to the PC clipboard.
        #[qinvokable]
        fn copy_clipboard_history(self: &ClipboardOverlays, id: &QString) -> bool;
        /// Copies an item from local clipboard history (or uses the live clip when `id` is empty)
        /// and pastes it into the previously active external window (#1414).
        /// Returns `"pasted"`, `"copied"` (copy-only fallback), or `""` on failure.
        #[qinvokable]
        #[cxx_name = "pasteClipboardHistory"]
        fn paste_clipboard_history(self: &ClipboardOverlays, id: &QString) -> QString;
        /// Records the current external foreground window as the Shelf's paste target (#1414).
        #[qinvokable]
        #[cxx_name = "noteShelfTarget"]
        fn note_shelf_target(self: &ClipboardOverlays);
        /// Pins or unpins an item in local clipboard history.
        #[qinvokable]
        fn pin_clipboard_history(self: &ClipboardOverlays, id: &QString, pinned: bool);
        /// Moves a pinned clipboard item before another pin, or to the end when `before_id` is empty.
        #[qinvokable]
        fn move_pinned_clipboard_history(self: &ClipboardOverlays, id: &QString, before_id: &QString);
        /// Edits the text of one saved clipboard item.
        #[qinvokable]
        fn edit_clipboard_history_text(self: &ClipboardOverlays, id: &QString, text: &QString);
        /// Clears recent clipboard history while keeping pinned items.
        #[qinvokable]
        fn clear_clipboard_history_range(self: &ClipboardOverlays, minutes: i32);
        /// Saves incognito and the history limits, deleting what they leave out.
        #[qinvokable]
        fn apply_clipboard_history_policy(
            self: Pin<&mut ClipboardOverlays>,
            incognito: bool,
            items: i32,
            seconds: i32,
        );
        /// How many saved clips those limits would delete now (`-1` before the
        /// core is up), so Settings can ask first.
        #[qinvokable]
        fn clipboard_history_policy_removes(self: &ClipboardOverlays, items: i32, seconds: i32) -> i32;
        /// Deletes one item from local clipboard history.
        #[qinvokable]
        fn delete_clipboard_history(self: &ClipboardOverlays, id: &QString);
        /// Clears all items from local clipboard history.
        #[qinvokable]
        fn clear_clipboard_history(self: &ClipboardOverlays);
        /// Clears local clipboard history but keeps pinned clips (#1303).
        #[qinvokable]
        fn clear_unpinned_clipboard_history(self: &ClipboardOverlays);
        /// Opens the Now playing flyout (e.g. from the Island's context menu).
        #[qinvokable]
        #[cxx_name = "openNowPlaying"]
        fn open_now_playing(self: Pin<&mut ClipboardOverlays>);
        /// Hides the Shelf panel and releases its cached items.
        #[qinvokable]
        fn close_shelf(self: Pin<&mut ClipboardOverlays>);
        /// Recomputes the Shelf items while the Shelf is open.
        #[qinvokable]
        fn refresh_shelf(self: Pin<&mut ClipboardOverlays>);
        /// Opens the Shelf from the hover trigger, without taking focus; does
        /// nothing over a full-screen app or game (Windows).
        #[qinvokable]
        fn open_shelf_from_edge(self: Pin<&mut ClipboardOverlays>);
        /// The work area of the screen the rectangle overlaps most, as JSON
        /// `[x, y, width, height]` in Qt's logical pixels (the primary screen's
        /// when it overlaps none).
        #[qinvokable]
        fn shelf_work_area(self: &ClipboardOverlays, x: i32, y: i32, width: i32, height: i32) -> QString;
        /// The primary screen's edge area and the pointer, as JSON
        /// `[x, y, width, height, pointerX, pointerY]`; empty off Windows and
        /// while a full-screen app or game is in front.
        #[qinvokable]
        fn shelf_edge_sample(self: &ClipboardOverlays) -> QString;
        /// Styles the Shelf window as an overlay: a layer-shell surface on Linux, a
        /// floating panel on macOS.
        #[qinvokable]
        fn style_shelf_window(self: &ClipboardOverlays);
        /// Closes the Shelf on a click outside it while it's open without focus
        /// (over a full-screen app, or Windows refused it focus). Windows only.
        #[qinvokable]
        fn set_shelf_watching_outside(self: &ClipboardOverlays, watching: bool);
        /// Whether a mouse button is held now, so a press outside the Shelf
        /// closes it only once it lets go away from it: it may be a file
        /// dragged in from another app (#1324). Windows only.
        #[qinvokable]
        fn shelf_pointer_held(self: &ClipboardOverlays) -> bool;
        /// Sends what's dropped on the Shelf to this paired device from now on,
        /// remembered on this PC (#1167).
        #[qinvokable]
        fn set_shelf_device(self: Pin<&mut ClipboardOverlays>, device: &QString);
        /// Closes the tray media flyout. `from_focus_loss` prevents an immediate
        /// tray click from reopening the flyout that focus loss just closed.
        #[qinvokable]
        #[cxx_name = "closeMediaFlyout"]
        fn close_media_flyout(self: Pin<&mut ClipboardOverlays>, from_focus_loss: bool);
        /// Where a `width` x `height` media flyout goes next to the tray icon, as
        /// `{x, y}` in logical pixels (an empty map when the tray's place is unknown).
        #[qinvokable]
        #[cxx_name = "mediaFlyoutPosition"]
        fn media_flyout_position(self: &ClipboardOverlays, width: i32, height: i32) -> QMap_QString_QVariant;
        /// Moves the native media flyout window next to the tray icon on the
        /// tray's monitor (Windows; elsewhere the logical position is enough).
        #[qinvokable]
        #[cxx_name = "positionMediaFlyout"]
        fn position_media_flyout(self: &ClipboardOverlays, width: i32, height: i32);
        /// Promotes a no-activate media flyout to focused after the user clicks it.
        #[qinvokable]
        #[cxx_name = "activateMediaFlyout"]
        fn activate_media_flyout(self: Pin<&mut ClipboardOverlays>);
        /// Styles and positions the floating screen-edge drop pill window without stealing focus.
        #[qinvokable]
        fn style_edge_drop_window(self: &ClipboardOverlays);
        /// Closes the screen-edge drop pill window once its slide-out animation completes.
        #[qinvokable]
        fn finish_edge_drop_close(self: Pin<&mut ClipboardOverlays>);
        /// Starts a native OS drag-out operation for a Shelf item (photo, screenshot, clip, or file).
        #[qinvokable]
        fn start_shelf_drag(
            self: &ClipboardOverlays,
            kind: &QString,
            id_or_path: &QString,
            text: &QString,
        ) -> bool;
        /// Sends files, images, links, or text dropped onto the Shelf to the active phone.
        #[qinvokable]
        fn drop_to_shelf(self: &ClipboardOverlays, device: &QString, urls: &QList_QVariant, text: &QString);
        /// Opens, reveals, saves, or copies a Shelf item.
        #[qinvokable]
        fn activate_shelf_item(
            self: &ClipboardOverlays,
            kind: &QString,
            action: &QString,
            id_or_path: &QString,
        );

        /// A click outside the Shelf, or another window coming to the front,
        /// while it's open without focus. The Shelf decides whether to close:
        /// a press may be a file being dragged into it (#1324).
        #[qsignal]
        #[cxx_name = "shelfPressedAway"]
        fn shelf_pressed_away(self: Pin<&mut ClipboardOverlays>);
        /// Pointer left the tray icon while the flyout was opened on hover.
        #[qsignal]
        #[cxx_name = "mediaFlyoutHoverLeft"]
        fn media_flyout_hover_left(self: Pin<&mut ClipboardOverlays>);
    }

    impl cxx_qt::Threading for ClipboardOverlays {}
    impl cxx_qt::Initialize for ClipboardOverlays {}
}

#[derive(Default)]
pub struct ClipboardOverlaysRust {
    clipboard_history_policy: QString,
    timeline_preview: QString,
    laser_active: bool,
    laser_x: f32,
    laser_y: f32,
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
    /// Now playing was opened from the media tray icon, so it goes next to
    /// that icon instead of the main one.
    #[cfg(windows)]
    pub(super) media_flyout_from_media_tray: bool,
    edge_drop_open: bool,
    edge_drop_hovering: bool,
    edge_drop_sent: bool,
    edge_drop_online: bool,
    edge_drop_open_on_device: bool,
    edge_drop_file_count: i32,
    edge_drop_phone_name: QString,
}

/// The ClipboardOverlays' thread handle while QML has it.
static OVERLAYS: OnceLock<Mutex<Option<CxxQtThread<qobject::ClipboardOverlays>>>> = OnceLock::new();
static SHELF_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn overlays() -> Option<CxxQtThread<qobject::ClipboardOverlays>> {
    OVERLAYS.get()?.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Runs `f` on the ClipboardOverlays, on the Qt thread, if QML has it (any
/// thread): the tray's clicks on the Shelf and Now playing.
pub(super) fn with_overlays(f: impl FnOnce(Pin<&mut qobject::ClipboardOverlays>) + Send + 'static) {
    if let Some(qt) = overlays() {
        let _ = qt.queue(f);
    }
}

/// Whether the slide-out Shelf panel is currently open.
pub fn is_shelf_open() -> bool {
    SHELF_OPEN.load(Ordering::Relaxed)
}

/// Toggles the slide-out Shelf panel from any thread (Command Palette, tray, or hotkey).
pub fn toggle_shelf_from_anywhere() {
    with_overlays(|object| object.toggle_shelf());
}

/// Rebuilds the Shelf's items while it's open (any thread), for a change it
/// shows that it doesn't listen for itself (a phone's latest photo).
pub(super) fn refresh_shelf_items() {
    with_overlays(|object| {
        if object.shelf_open {
            let shelf = compute_shelf_items_json(super::app::current_device());
            object.set_shelf_items(QString::from(&shelf));
        }
    });
}

impl cxx_qt::Initialize for qobject::ClipboardOverlays {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().refresh_clipboard_history_policy();
        self.as_mut().set_timeline_preview(QString::from(&super::timeline::preview_json()));
        self.as_mut().set_shelf_items(QString::default());
        let qt = self.qt_thread();
        *OVERLAYS.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()) = Some(qt.clone());
        // The laser as AppController's refresh set it, on the changes it
        // listened to.
        super::subscribe(
            qt.clone(),
            Changes::STATUS
                | Changes::DEVICES
                | Changes::CAPABILITIES
                | Changes::RINGING
                | Changes::REMOTE
                | Changes::TOGGLES
                | Changes::QUEUE,
            Self::refresh_laser,
        );
        // Laser pointer moves arrive at display refresh rate and only drive the
        // laser overlay, so they don't fan out into the full controller refresh.
        super::subscribe(qt.clone(), Changes::LASER, Self::refresh_laser);
        super::subscribe(qt.clone(), Changes::CLIPBOARD, |mut object| {
            // The history itself is the ClipboardHistory model's.
            object.as_mut().refresh_clipboard_history_policy();
            let preview_q = QString::from(&super::timeline::preview_json());
            if *object.timeline_preview() != preview_q {
                object.as_mut().set_timeline_preview(preview_q);
            }
            if object.shelf_open {
                let shelf = compute_shelf_items_json(super::app::current_device());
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
                    let shelf = compute_shelf_items_json(super::app::current_device());
                    object.set_shelf_items(QString::from(&shelf));
                }
            },
        );
        super::subscribe(qt.clone(), Changes::PHOTOS, |object| {
            if object.shelf_open {
                let shelf = compute_shelf_items_json(super::app::current_device());
                object.set_shelf_items(QString::from(&shelf));
            }
        });
        // Progress comes about five times a second per transfer, and each rebuild
        // lists the Downloads folder, so only a change the Shelf shows rebuilds it.
        super::subscribe(qt, Changes::TRANSFERS, |object| {
            if object.shelf_open && shelf_transfers_changed() {
                let shelf = compute_shelf_items_json(super::app::current_device());
                object.set_shelf_items(QString::from(&shelf));
            }
        });
    }
}

impl Drop for ClipboardOverlaysRust {
    fn drop(&mut self) {
        if let Some(cell) = OVERLAYS.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
}

impl qobject::ClipboardOverlays {
    pub fn open_now_playing(self: Pin<&mut Self>) {
        self.open_media_flyout(false);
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
        let json = compute_shelf_items_json(super::app::current_device());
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
        if let (Some(dev), _, true) = resolve_shelf_device(super::app::current_device()) {
            super::home_discovery::refresh_shelf_photo_if_needed(dev, true);
        }
        let json = compute_shelf_items_json(super::app::current_device());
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
            let json = compute_shelf_items_json(super::app::current_device());
            self.as_mut().set_shelf_items(QString::from(&json));
        }
    }

    pub fn style_shelf_window(&self) {
        #[cfg(target_os = "linux")]
        if super::app::layer_shell_supported() {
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

    pub(super) fn toggle_media_flyout(self: Pin<&mut Self>) {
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

    pub(super) fn open_media_flyout(mut self: Pin<&mut Self>, from_hover: bool) {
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
            && let (Some(dev), _, _) = resolve_shelf_device(super::app::current_device())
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
                    && let (Some(dev), _, _) = resolve_shelf_device(super::app::current_device())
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
        let summary = super::home_discovery::device_summary(&dev);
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
                super::home_discovery::refresh_shelf_photo_if_needed(dev, false);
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

/// An unpaired device stops being the one the Shelf sends to (#1167).
pub(super) fn forget_shelf_device(device: &str) {
    if crate::settings::shelf_device().as_deref() != Some(device) {
        return;
    }
    crate::settings::set_shelf_device(None);
    let forgotten = crate::settings::Settings::update(&core_host::host().data_dir, |s| s.shelf_device = None);
    if let Err(e) = forgotten {
        tracing::warn!(error = %e, "can't forget an unpaired device as the Shelf's");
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
pub(super) fn qt_scale_factor() -> f64 {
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
    let Some(qt) = overlays() else { return };
    let _ = qt.queue(move |mut object| {
        let online_device = resolve_online_drop_device(super::app::current_device());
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
    let Some(qt) = overlays() else { return };
    let _ = qt.queue(|mut object| {
        if !object.edge_drop_hovering {
            return;
        }
        let online_device = resolve_online_drop_device(super::app::current_device());
        let online = online_device.is_some();
        let name = online_device.map_or_else(|| tr!("App", "your phone"), |(_, n)| n);
        object.as_mut().set_edge_drop_phone_name(QString::from(&name));
        object.as_mut().set_edge_drop_online(online);
    });
}

#[cfg(windows)]
pub(crate) fn on_edge_drop_shift(open_on_device: bool) {
    let Some(qt) = overlays() else { return };
    let _ = qt.queue(move |mut object| {
        if object.edge_drop_hovering && object.edge_drop_open_on_device != open_on_device {
            object.as_mut().set_edge_drop_open_on_device(open_on_device);
        }
    });
}

#[cfg(windows)]
pub(crate) fn on_edge_drop_leave() {
    let Some(qt) = overlays() else { return };
    let _ = qt.queue(|mut object| {
        object.as_mut().set_edge_drop_hovering(false);
    });
}

#[cfg(windows)]
pub(crate) fn on_edge_drop_files(paths: Vec<std::path::PathBuf>, open_on_device: bool) {
    let Some(qt) = overlays() else { return };
    let _ = qt.queue(move |mut object| {
        let count = i32::try_from(paths.len()).unwrap_or(i32::MAX);
        let Some((device, device_name)) = resolve_online_drop_device(super::app::current_device()) else {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::pins::{
        bridge_members, camel, fn_body, initialize_sets, json_object_keys, key_sets, owned, sorted, sources,
    };

    const SOURCES: &[&str] = &["src/bridge/clipboard_overlays.rs"];

    /// Every property QML reads on ClipboardOverlays, with its type.
    const PROPERTIES: &[&str] = &[
        "clipboardHistoryPolicy: QString",
        "timelinePreview: QString",
        "laserActive: bool",
        "laserX: f32",
        "laserY: f32",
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
    ];

    #[test]
    fn clipboard_overlays_keeps_every_property_qml_reads() {
        let members = bridge_members(&sources(SOURCES));
        assert_eq!(sorted(members.properties), sorted(owned(PROPERTIES)));
    }

    #[test]
    fn clipboard_overlays_keeps_every_invokable_and_signal_qml_calls() {
        let members = bridge_members(&sources(SOURCES));
        let invokables = [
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
            "openNowPlaying()",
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
        ];
        let signals = ["shelfPressedAway()", "mediaFlyoutHoverLeft()"];
        assert_eq!(sorted(members.invokables), sorted(owned(&invokables)));
        assert_eq!(sorted(members.signals), sorted(owned(&signals)));
    }

    // Before `initialize` runs, every property holds its type's default.
    #[test]
    fn clipboard_overlays_properties_start_empty() {
        let c = ClipboardOverlaysRust::default();
        let mut declared = Vec::new();
        for (name, value) in [
            ("clipboard_history_policy", &c.clipboard_history_policy),
            ("timeline_preview", &c.timeline_preview),
            ("shelf_items", &c.shelf_items),
            ("edge_drop_phone_name", &c.edge_drop_phone_name),
        ] {
            assert_eq!(*value, QString::default(), "{name}");
            declared.push(format!("{}: QString", camel(name)));
        }
        for (name, value) in [
            ("laser_active", c.laser_active),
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
        ] {
            assert!(!value, "{name}");
            declared.push(format!("{}: bool", camel(name)));
        }
        for (name, value) in [
            ("media_flyout_revision", c.media_flyout_revision),
            ("edge_drop_file_count", c.edge_drop_file_count),
        ] {
            assert_eq!(value, 0, "{name}");
            declared.push(format!("{}: i32", camel(name)));
        }
        for (name, value) in [("laser_x", c.laser_x), ("laser_y", c.laser_y)] {
            assert_eq!(value, 0.0, "{name}");
            declared.push(format!("{}: f32", camel(name)));
        }
        assert_eq!(sorted(declared), sorted(owned(PROPERTIES)));
    }

    // What QML sees once `initialize` has run, before any refresh: the
    // timeline preview, and no Shelf items while it's closed.
    // refresh_clipboard_history_policy, which it calls, reads the node.
    #[test]
    fn clipboard_overlays_initialize_sets_the_start_values_qml_reads() {
        let set = initialize_sets(&sources(SOURCES), "ClipboardOverlays");
        assert_eq!(
            set,
            vec![
                ("timeline_preview".to_owned(), "QString::from(&super::timeline::preview_json())".to_owned()),
                ("shelf_items".to_owned(), "QString::default()".to_owned()),
            ]
        );
    }

    #[test]
    fn shelf_times_compare_in_milliseconds() {
        assert_eq!(unix_ms(1_761_800_000), 1_761_800_000_000, "the timeline's seconds");
        assert_eq!(unix_ms(1_761_800_000_123), 1_761_800_000_123, "already milliseconds");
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

    // Settings and the Shelf read ClipboardOverlays.clipboardHistoryPolicy. It's
    // made from the running node, so its keys are read from the code and its
    // values' types from the node's.
    #[test]
    fn clipboard_history_policy_keeps_the_shape_qml_reads() {
        let _: fn(&nectarlink_core::Node) -> (bool, usize, i64) =
            nectarlink_core::Node::clipboard_history_policy;
        let source = sources(SOURCES);
        assert_eq!(
            json_object_keys(&fn_body(&source, "", "refresh_clipboard_history_policy")),
            key_sets(&[&["incognito", "items", "seconds"]])
        );
    }

    // The Shelf reads ClipboardOverlays.shelfItems. It's made from the running
    // host, so the keys of each object are read from the code.
    #[test]
    fn shelf_items_keep_the_shape_qml_reads() {
        let source = sources(SOURCES);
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

    // ---- H5 measurement (S-MODELS-HOT): what one Shelf change costs ----

    /// What the Shelf shows, as compute_shelf_items_json gathers it.
    #[derive(Clone)]
    struct ShelfDevice {
        id: String,
        name: String,
        is_pc: bool,
        online: bool,
        can_clip: bool,
    }

    #[derive(Clone)]
    struct ShelfMedia {
        id: String,
        name: String,
        date: i64,
        thumb_url: String,
        local_path: String,
    }

    #[derive(Clone)]
    struct ShelfClip {
        id: String,
        kind: &'static str,
        text: String,
        image_data_url: String,
        device_name: String,
    }

    #[derive(Clone)]
    struct ShelfFile {
        name: String,
        path: String,
        size: u64,
        device_name: String,
    }

    #[derive(Clone)]
    struct Shelf {
        has_device: bool,
        device_id: String,
        device_name: String,
        device_is_pc: bool,
        online: bool,
        devices: Vec<ShelfDevice>,
        latest_photo: Option<ShelfMedia>,
        latest_screenshot: Option<ShelfMedia>,
        current_clip: Option<ShelfClip>,
        recent_files: Vec<ShelfFile>,
    }

    /// The shelfItems JSON QML parsed: compute_shelf_items_json's object,
    /// key for key, from what it gathered.
    fn old_shelf_json(s: &Shelf) -> String {
        let media = |m: &Option<ShelfMedia>| match m {
            Some(m) => serde_json::json!({
                "id": m.id,
                "name": m.name,
                "date": m.date,
                "thumbUrl": m.thumb_url,
                "localPath": m.local_path,
            }),
            None => serde_json::Value::Null,
        };
        let devices: Vec<serde_json::Value> = s
            .devices
            .iter()
            .map(|d| {
                serde_json::json!({
                    "id": d.id,
                    "name": d.name,
                    "isPc": d.is_pc,
                    "online": d.online,
                    "canClip": d.can_clip,
                })
            })
            .collect();
        let clip = match &s.current_clip {
            Some(c) => serde_json::json!({
                "id": c.id,
                "kind": c.kind,
                "text": c.text,
                "imageDataUrl": c.image_data_url,
                "deviceName": c.device_name,
                "localPath": "",
            }),
            None => serde_json::Value::Null,
        };
        let files: Vec<serde_json::Value> = s
            .recent_files
            .iter()
            .map(|f| {
                serde_json::json!({
                    "name": f.name,
                    "path": f.path,
                    "size": f.size,
                    "deviceName": f.device_name,
                })
            })
            .collect();
        serde_json::json!({
            "hasDevice": s.has_device,
            "deviceId": s.device_id,
            "deviceName": s.device_name,
            "deviceIsPc": s.device_is_pc,
            "online": s.online,
            "devices": devices,
            "latestPhoto": media(&s.latest_photo),
            "latestScreenshot": media(&s.latest_screenshot),
            "currentClip": clip,
            "recentFiles": files,
        })
        .to_string()
    }

    /// Steps 3 and 5 of compute_shelf_items_json against `dirs`, as it runs
    /// them on every refresh: list the folders, take each file's metadata,
    /// sort newest first, find the latest photo and screenshot, then fill the
    /// recent files from them (here nothing came from transfers or the
    /// timeline, so all 5 do). Returns how many files it saw.
    fn old_downloads_scan(dirs: &[std::path::PathBuf]) -> usize {
        let mut dl_files: Vec<(i64, u64, std::path::PathBuf, String)> = Vec::new();
        for entries in dirs.iter().filter_map(|dir| std::fs::read_dir(dir).ok()) {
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
        let (mut photo_ts, mut shot_ts) = (-1i64, -1i64);
        let mut latest = Vec::new();
        for (ts, _, p, name) in &dl_files {
            let ext = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
            if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
                continue;
            }
            let is_shot = name.to_ascii_lowercase().contains("screenshot");
            if (is_shot && *ts > shot_ts) || (!is_shot && *ts > photo_ts) {
                if is_shot {
                    shot_ts = *ts;
                } else {
                    photo_ts = *ts;
                }
                latest.push(crate::icons::file_url(p));
            }
        }
        let mut recent = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (_, _, p, _) in &dl_files {
            if recent.len() >= 5 {
                break;
            }
            if !p.exists() || !p.is_file() {
                continue;
            }
            let path_str = p.to_string_lossy().into_owned();
            if !seen.insert(path_str.to_ascii_lowercase()) {
                continue;
            }
            let size = std::fs::metadata(p).map_or(0, |m| m.len());
            recent.push((path_str, size));
        }
        assert!(!latest.is_empty() && recent.len() == 5usize.min(dl_files.len()));
        dl_files.len()
    }

    /// H5 measurement for S-MODELS-HOT `shelfItems`: what one change costs
    /// the UI thread while the Shelf is open. Every clipboard, timeline,
    /// device, status, capability and photo change (and each transfer that
    /// saves a file) runs compute_shelf_items_json again: it lists the
    /// Downloads folder, builds the whole object (with the current clip's
    /// preview as a data URL), and the setter converts it to a QString and
    /// compares it; QML then parses it all again. The tape cycles a new
    /// clip (every NECTARLINK_BENCH_IMAGE_EVERY-th an image), a received
    /// file, a device going on or offline, a new latest photo, and a
    /// change the Shelf doesn't show. QML's half is in
    /// tests/qml/bench/bench_shelf_items.qml.
    ///
    /// cargo test -p nectarlink-desktop --release shelf_items_update_cost -- --ignored --nocapture
    ///
    /// NECTARLINK_BENCH_UPDATES (default 200), NECTARLINK_BENCH_DEVICES (3),
    /// NECTARLINK_BENCH_PREVIEW_KB (32), NECTARLINK_BENCH_IMAGE_EVERY (2) and
    /// NECTARLINK_BENCH_DOWNLOADS (400 files in the scanned folder).
    #[test]
    #[ignore = "a measurement: run it with --ignored --nocapture"]
    fn shelf_items_update_cost() {
        use crate::bridge::bench::{Lcg, env_or, spread, timed};

        let updates = env_or("NECTARLINK_BENCH_UPDATES", 200).max(5);
        let device_count = env_or("NECTARLINK_BENCH_DEVICES", 3).max(1);
        let preview =
            format!("data:image/png;base64,{}", "A".repeat(env_or("NECTARLINK_BENCH_PREVIEW_KB", 32) << 10));
        let image_every = env_or("NECTARLINK_BENCH_IMAGE_EVERY", 2).max(1);
        let downloads = env_or("NECTARLINK_BENCH_DOWNLOADS", 400).max(1);

        // A Downloads folder: photos, screenshots and other files.
        let dir = tempfile::tempdir().unwrap();
        for i in 0..downloads {
            let name = match i % 4 {
                0 => format!("Screenshot_2026{i:05}.png"),
                1 => format!("IMG_2026{i:05}.jpg"),
                2 => format!("report {i}.pdf"),
                _ => format!("archive {i}.zip"),
            };
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let dirs = vec![dir.path().to_path_buf()];

        let file = |n: usize| ShelfFile {
            name: format!("received {n}.jpg"),
            path: format!("C:\\Users\\someone\\Downloads\\NectarLink\\received {n}.jpg"),
            size: 1_234_567 + n as u64,
            device_name: "Pixel 9".into(),
        };
        let media = |n: usize, shot: bool| ShelfMedia {
            id: (1000 + n).to_string(),
            name: if shot { format!("Screenshot_{n}.png") } else { format!("PXL_{n}.jpg") },
            date: 1_765_000_000_000 + n as i64,
            thumb_url: format!("file:///C:/Users/someone/AppData/Local/NectarLink/thumbs/{n}.jpg"),
            local_path: String::new(),
        };
        let mut shelf = Shelf {
            has_device: true,
            device_id: "a".repeat(64),
            device_name: "Pixel 9".into(),
            device_is_pc: false,
            online: true,
            devices: (0..device_count)
                .map(|i| ShelfDevice {
                    id: format!("{i:064}"),
                    name: format!("Device {i}"),
                    is_pc: i % 2 == 1,
                    online: true,
                    can_clip: true,
                })
                .collect(),
            latest_photo: Some(media(0, false)),
            latest_screenshot: Some(media(0, true)),
            current_clip: None,
            recent_files: (0..5).map(file).collect(),
        };

        let mut rng = Lcg(11);
        let (mut scan_ns, mut json_ns) = (Vec::with_capacity(updates), Vec::with_capacity(updates));
        let (mut bytes, mut sent, mut clips, mut files_seen) = (0usize, 0usize, 0usize, 0usize);
        let mut last = QString::from(&old_shelf_json(&shelf));
        for update in 0..updates {
            match update % 5 {
                0 => {
                    clips += 1;
                    let image = clips.is_multiple_of(image_every);
                    shelf.current_clip = Some(ShelfClip {
                        id: format!("clip-{clips}"),
                        kind: if image { "image" } else { "text" },
                        text: if image {
                            String::new()
                        } else {
                            format!("copied text {clips}, a link or a note")
                        },
                        image_data_url: if image { preview.clone() } else { String::new() },
                        device_name: "Pixel 9".into(),
                    });
                }
                1 => {
                    shelf.recent_files.insert(0, file(100 + update));
                    shelf.recent_files.truncate(5);
                }
                2 => {
                    let at = rng.below(shelf.devices.len());
                    shelf.devices[at].online = !shelf.devices[at].online;
                }
                3 => shelf.latest_photo = Some(media(update, false)),
                _ => {}
            }

            // Old: compute_shelf_items_json's folder scan...
            let (seen, ns) = timed(|| old_downloads_scan(&dirs));
            files_seen = seen;
            scan_ns.push(ns);
            // ...then the object, its QString, and the setter's compare.
            let ((json, changed), ns) = timed(|| {
                let json = old_shelf_json(&shelf);
                let q = QString::from(&json);
                let changed = q != last;
                last = q;
                (json, changed)
            });
            json_ns.push(ns);
            if changed {
                sent += 1;
                bytes += json.len();
            }
        }
        println!(
            "[PERF] shelf items: {updates} updates, {device_count} devices, {}-byte image previews every \
             {image_every} clips, {files_seen} files in Downloads",
            preview.len()
        );
        println!("[PERF] old  Downloads scan: {}", spread(&mut scan_ns));
        println!(
            "[PERF] old  JSON property: {}; {sent} of {updates} updates sent, {} bytes per sent update",
            spread(&mut json_ns),
            bytes / sent.max(1)
        );
    }
}
