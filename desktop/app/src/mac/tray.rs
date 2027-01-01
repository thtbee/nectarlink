// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS menu bar item: a native `NSStatusItem` (`mac_status_item.mm`) with
//! the Qt `QMenu` as its menu, falling back to Qt's `QSystemTrayIcon` when it
//! can't be made. Nectar Island shows what's live on it (`menu_bar_island`).

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

use crate::bridge::native::ffi;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    LeftClick,
    MiddleClick,
    HoverOpen,
    HoverClose,
    Wheel(i32),
    NowPlaying,
    FlyoutDismiss,
    CommandPalette,
    Shelf,
    ShelfDismiss,
    TakePhoto,
    ScanDocument,
    FindPhone,
    OpenLinkOnPhone,
    ToggleNotificationsPause,
    ClearNotifications,
    ShowIsland,
    Quit,
    Resumed,
    AppearanceChanged,
    /// A left-click on the item while something is live: the Island's card
    /// opens under it, or closes.
    IslandPanel,
    /// A click outside NectarLink while the Island's card is open.
    PanelDismiss,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrayAnchor {
    pub anchor: (i32, i32, i32, i32),
    pub monitor: (i32, i32, i32, i32),
    pub work: (i32, i32, i32, i32),
    pub dpr: f64,
}

#[derive(Debug, Clone)]
pub struct MenuLabels {
    pub open: String,
    pub now_playing: String,
    pub command_palette: String,
    pub shelf: String,
    pub take_photo: String,
    pub scan_document: String,
    pub find_phone: String,
    pub open_link: String,
    pub pause_notifications: String,
    pub resume_notifications: String,
    pub clear_notifications: String,
    pub show_island: String,
    pub quit: String,
}

pub struct Tray {
    labels: MenuLabels,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    icon_file: Option<PathBuf>,
}

impl std::fmt::Debug for Tray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tray").finish_non_exhaustive()
    }
}

fn write_tray_icon_png() -> Option<PathBuf> {
    let rgba = crate::mark::render(64);
    let mut bgra = rgba;
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let bitmap = crate::platform::image::Bitmap { width: 64, height: 64, bgra };
    let png = crate::platform::image::encode_png(&bitmap).ok()?;
    let path = std::env::temp_dir().join(format!("nectarlink-tray-{}.png", std::process::id()));
    std::fs::write(&path, png).ok()?;
    Some(path)
}

/// Whether the menu bar icon is the one-color glyph, which macOS draws white
/// or black to match the menu bar, rather than the coloured tile.
static ONE_COLOUR: AtomicBool = AtomicBool::new(false);
/// Whether the menu bar icon is hidden by preference (#1514).
static HIDDEN: AtomicBool = AtomicBool::new(false);

/// Serializes unit tests that mutate the process-wide [`HIDDEN`] flag.
#[cfg(test)]
pub(crate) static HIDDEN_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The icon files in the temporary folder: the coloured tile, and the glyph.
static COLOUR_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
static GLYPH_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The glyph's size in pixels: 18 points at 2x, the height of a menu bar icon.
const GLYPH_PIXELS: usize = 36;

fn lock(file: &Mutex<Option<PathBuf>>) -> std::sync::MutexGuard<'_, Option<PathBuf>> {
    file.lock().unwrap_or_else(|e| e.into_inner())
}

/// The glyph as a black PNG: the system turns it white on a dark menu bar.
fn write_glyph_png() -> Option<PathBuf> {
    let mut bgra = crate::mark::render_glyph(GLYPH_PIXELS, [0, 0, 0]);
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let bitmap =
        crate::platform::image::Bitmap { width: GLYPH_PIXELS as u32, height: GLYPH_PIXELS as u32, bgra };
    let png = crate::platform::image::encode_png(&bitmap).ok()?;
    let path = std::env::temp_dir().join(format!("nectarlink-tray-glyph-{}.png", std::process::id()));
    std::fs::write(&path, png).ok()?;
    Some(path)
}

/// Puts the icon the setting asks for in the menu bar. Nothing happens until
/// the tray exists; [`Tray::create`] applies it again.
fn apply_icon() {
    let one_colour = ONE_COLOUR.load(Ordering::Acquire);
    let glyph = if one_colour {
        lock(&GLYPH_FILE).get_or_insert_with(|| write_glyph_png().unwrap_or_default()).clone()
    } else {
        PathBuf::new()
    };
    let (one_colour, path) = if glyph.as_os_str().is_empty() {
        (false, lock(&COLOUR_FILE).clone().unwrap_or_default())
    } else {
        (true, glyph)
    };
    ffi::linux_tray_set_one_colour(one_colour, "", &path.to_string_lossy());
}

/// Switches the menu bar icon between the one-color glyph and the colour one.
pub fn set_one_colour(on: bool) {
    ONE_COLOUR.store(on, Ordering::Release);
    if !cfg!(test) {
        apply_icon();
    }
}

/// Whether the menu bar icon is hidden by preference (#1514).
pub fn is_hidden() -> bool {
    HIDDEN.load(Ordering::Acquire)
}

/// Shows or hides the macOS menu bar icon without tearing down the Dock
/// reopen listener or menu state.
pub fn set_hidden(hidden: bool) {
    HIDDEN.store(hidden, Ordering::Release);
    if cfg!(test) {
        return;
    }
    if !hidden {
        apply_icon();
    }
    ffi::linux_tray_set_hidden(hidden);
}

fn parse_tray_action(action: &str) -> Option<TrayEvent> {
    match action {
        "OPEN" => Some(TrayEvent::Open),
        "NOW_PLAYING" => Some(TrayEvent::NowPlaying),
        "ISLAND_PANEL" => Some(TrayEvent::IslandPanel),
        "PANEL_DISMISS" => Some(TrayEvent::PanelDismiss),
        "COMMAND_PALETTE" => Some(TrayEvent::CommandPalette),
        "SHELF" => Some(TrayEvent::Shelf),
        "TAKE_PHOTO" => Some(TrayEvent::TakePhoto),
        "SCAN_DOCUMENT" => Some(TrayEvent::ScanDocument),
        "FIND_PHONE" => Some(TrayEvent::FindPhone),
        "OPEN_LINK" => Some(TrayEvent::OpenLinkOnPhone),
        "PAUSE_NOTIFICATIONS" => Some(TrayEvent::ToggleNotificationsPause),
        "CLEAR_NOTIFICATIONS" => Some(TrayEvent::ClearNotifications),
        "SHOW_ISLAND" => Some(TrayEvent::ShowIsland),
        "QUIT" => Some(TrayEvent::Quit),
        // From `mac_system.mm`.
        "APPEARANCE" => Some(TrayEvent::AppearanceChanged),
        "RESUMED" => Some(TrayEvent::Resumed),
        _ => None,
    }
}

impl Tray {
    pub fn create(
        tooltip: &str,
        labels: MenuLabels,
        handler: impl Fn(TrayEvent) + Send + 'static,
    ) -> Result<Tray, String> {
        let icon_file = write_tray_icon_png();
        *lock(&COLOUR_FILE) = icon_file.clone();
        let icon_path = icon_file.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        ffi::linux_tray_setup(
            &icon_path,
            tooltip,
            &labels.open,
            &labels.now_playing,
            &labels.command_palette,
            &labels.shelf,
            &labels.take_photo,
            &labels.scan_document,
            &labels.find_phone,
            &labels.open_link,
            &labels.pause_notifications,
            &labels.clear_notifications,
            &labels.show_island,
            &labels.quit,
            is_hidden(),
        );
        apply_icon();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("mac-tray".into())
            .spawn(move || {
                while !worker_stop.load(Ordering::Acquire) {
                    let action = ffi::linux_tray_wait_action(u32::MAX);
                    if let Some(event) = parse_tray_action(&action) {
                        handler(event);
                    }
                }
            })
            .map_err(|e| format!("failed to spawn macOS tray thread: {e}"))?;
        Ok(Tray { labels, stop, worker: Some(worker), icon_file })
    }

    pub fn set_batteries(&self, rows: &[String]) {
        ffi::linux_tray_set_batteries(rows);
    }

    pub fn set_tooltip(&self, text: &str) {
        ffi::linux_tray_set_tooltip(text);
    }

    pub fn set_notifications_paused(&self, paused: bool) {
        let label = if paused { &self.labels.resume_notifications } else { &self.labels.pause_notifications };
        ffi::linux_tray_set_pause_label(label);
    }

    pub fn set_find_phone_enabled(&self, enabled: bool) {
        ffi::linux_tray_set_find_phone_enabled(enabled);
    }

    pub fn set_can_clear_notifications(&self, can: bool) {
        ffi::linux_tray_set_can_clear(can);
    }

    pub fn set_island_hidden(&self, hidden: bool) {
        ffi::linux_tray_set_island_hidden(hidden);
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        ffi::linux_tray_teardown();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if let Some(path) = self.icon_file.take() {
            let _ = std::fs::remove_file(path);
        }
        *lock(&COLOUR_FILE) = None;
        if let Some(path) = lock(&GLYPH_FILE).take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub fn update_hotkeys(_photo_spec: &str, _scan_spec: &str, _palette_spec: &str, _shelf_spec: &str) {}

pub fn set_beside_hotkeys(_keys: crate::beside_shortcuts::Keys) {}

pub fn set_adb_hotkeys(_shortcuts: Vec<crate::adb_commands::Shortcut>) {}

/// Makes the window titled `title` an overlay: above other windows, on every
/// Space, and still shown when NectarLink isn't the active app. Runs on the
/// Qt thread, once the window is up.
pub fn apply_no_activate_style_by_title(title: &str) {
    apply_overlay_style_by_title(title, true);
}

pub fn apply_activating_overlay_style_by_title(title: &str) {
    apply_overlay_style_by_title(title, false);
}

#[allow(unsafe_code)]
fn apply_overlay_style_by_title(title: &str, non_activating: bool) {
    let Ok(title) = std::ffi::CString::new(title) else { return };
    // SAFETY: a NUL-terminated string that outlives the call.
    unsafe { super::nl_mac_style_overlay_window(title.as_ptr(), non_activating) };
}

#[allow(unsafe_code)]
pub fn focus_window(hwnd: isize) -> bool {
    let Ok(pid) = i32::try_from(hwnd) else { return false };
    if pid <= 0 {
        return false;
    }
    // SAFETY: plain AppKit query on the given process ID.
    unsafe { super::nl_mac_activate_pid(pid) }
}

#[allow(unsafe_code)]
pub fn is_window_alive_and_visible(hwnd: isize) -> bool {
    let Ok(pid) = i32::try_from(hwnd) else { return false };
    if pid <= 0 {
        return false;
    }
    // SAFETY: plain AppKit query on the given process ID.
    unsafe { super::nl_mac_pid_alive(pid) }
}

pub fn target_window_identity(_hwnd: isize) -> (Option<String>, Option<String>) {
    (None, None)
}

pub fn send_paste_fallback_if_not_foreground(_hwnd: isize) {}

#[allow(unsafe_code)]
pub fn snapshot_target_window() -> Option<(isize, String)> {
    // SAFETY: plain AppKit query returning frontmost external app's PID.
    let pid = unsafe { super::nl_mac_frontmost_external_pid() };
    (pid > 0).then(|| (pid as isize, String::new()))
}

pub fn set_hover_flyout(_on: bool) {}

pub fn set_wheel_enabled(_on: bool) {}

pub fn is_fullscreen_app_active() -> bool {
    false
}

/// Where the menu bar item is, its screen, and that screen below the menu
/// bar, in points from the top left of the main screen (what Qt places
/// windows by, so `dpr` is 1).
#[allow(unsafe_code)]
pub fn tray_anchor() -> Option<TrayAnchor> {
    let mut v = [0f64; 12];
    // SAFETY: room for the 12 values the call writes.
    if !unsafe { super::nl_mac_status_item_anchor(v.as_mut_ptr()) } {
        return None;
    }
    Some(anchor_from(&v))
}

fn anchor_from(v: &[f64; 12]) -> TrayAnchor {
    let rect = |i: usize| {
        (v[i].round() as i32, v[i + 1].round() as i32, v[i + 2].round() as i32, v[i + 3].round() as i32)
    };
    TrayAnchor { anchor: rect(0), monitor: rect(4), work: rect(8), dpr: 1.0 }
}

/// Shows what's live on the menu bar item, or its own icon again for
/// [`Glyph::App`](crate::menu_bar_island::Glyph::App).
#[allow(unsafe_code)]
pub fn show_live(look: &crate::menu_bar_island::Look, tooltip: &str) {
    let c = |s: &str| std::ffi::CString::new(s.replace('\0', "")).unwrap_or_default();
    let (full, short, tip) = (c(&look.full), c(&look.short), c(tooltip));
    // SAFETY: NUL-terminated strings that outlive the call, which copies them.
    unsafe {
        super::nl_mac_status_item_set_live(
            look.glyph as i32,
            full.as_ptr(),
            short.as_ptr(),
            tip.as_ptr(),
            crate::menu_bar_island::LIVE_WIDTH_CAP,
        );
    }
}

/// Whether the menu bar item can be seen: shown, the menu bar on screen (not
/// behind a full-screen app, nor set to hide), and not behind the camera
/// housing. False without the native item.
#[allow(unsafe_code)]
pub fn item_in_sight() -> bool {
    // SAFETY: reads a flag; no arguments.
    unsafe { super::nl_mac_status_item_in_sight() }
}

/// The Island's card is open under the item, or closed: the item stays
/// highlighted while it's open, and a click outside NectarLink closes it.
#[allow(unsafe_code)]
pub fn set_panel_shown(shown: bool) {
    // SAFETY: a plain value; the call hops to the main thread.
    unsafe { super::nl_mac_status_item_set_panel_open(shown) }
}

pub fn position_flyout_window(_title: &str, _phys_x: i32, _phys_y: i32, _no_activate: bool) {}

pub fn activate_flyout_window(_title: &str) {}

pub fn set_flyout_watching(_watching: bool) {}

/// Windows only: the Shelf takes focus here, and closes when it loses it.
pub fn set_shelf_watching(_title: &str, _watching: bool) {}

/// Windows only: elsewhere a press outside the Shelf closes it straight away.
pub fn mouse_button_held() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_actions_map_to_events() {
        assert_eq!(parse_tray_action("OPEN"), Some(TrayEvent::Open));
        assert_eq!(parse_tray_action("NOW_PLAYING"), Some(TrayEvent::NowPlaying));
        assert_eq!(parse_tray_action("ISLAND_PANEL"), Some(TrayEvent::IslandPanel));
        assert_eq!(parse_tray_action("PANEL_DISMISS"), Some(TrayEvent::PanelDismiss));
        assert_eq!(parse_tray_action("COMMAND_PALETTE"), Some(TrayEvent::CommandPalette));
        assert_eq!(parse_tray_action("SHELF"), Some(TrayEvent::Shelf));
        assert_eq!(parse_tray_action("TAKE_PHOTO"), Some(TrayEvent::TakePhoto));
        assert_eq!(parse_tray_action("SCAN_DOCUMENT"), Some(TrayEvent::ScanDocument));
        assert_eq!(parse_tray_action("FIND_PHONE"), Some(TrayEvent::FindPhone));
        assert_eq!(parse_tray_action("OPEN_LINK"), Some(TrayEvent::OpenLinkOnPhone));
        assert_eq!(parse_tray_action("PAUSE_NOTIFICATIONS"), Some(TrayEvent::ToggleNotificationsPause));
        assert_eq!(parse_tray_action("CLEAR_NOTIFICATIONS"), Some(TrayEvent::ClearNotifications));
        assert_eq!(parse_tray_action("SHOW_ISLAND"), Some(TrayEvent::ShowIsland));
        assert_eq!(parse_tray_action("QUIT"), Some(TrayEvent::Quit));
        assert_eq!(parse_tray_action("APPEARANCE"), Some(TrayEvent::AppearanceChanged));
        assert_eq!(parse_tray_action("RESUMED"), Some(TrayEvent::Resumed));
        assert_eq!(parse_tray_action(""), None);
        assert_eq!(parse_tray_action("unknown"), None);
    }

    #[test]
    fn without_the_menu_bar_item_its_place_is_unknown_and_out_of_sight() {
        // No item in the tests: nothing made one.
        assert_eq!(tray_anchor(), None);
        assert!(!item_in_sight());
        set_panel_shown(false);
    }

    #[test]
    fn the_anchor_is_in_whole_points() {
        let v = [1200.4, 0.0, 61.6, 37.0, 0.0, 0.0, 1512.0, 982.0, 0.0, 37.0, 1512.0, 945.0];
        let anchor = anchor_from(&v);
        assert_eq!(anchor.anchor, (1200, 0, 62, 37));
        assert_eq!(anchor.monitor, (0, 0, 1512, 982));
        assert_eq!(anchor.work, (0, 37, 1512, 945));
        assert_eq!(anchor.dpr, 1.0);
    }

    #[test]
    fn hide_menu_bar_icon_toggles_hidden_state() {
        let _guard = HIDDEN_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_hidden(true);
        assert!(is_hidden());
        assert!(!item_in_sight());
        assert_eq!(tray_anchor(), None);
        set_hidden(false);
        assert!(!is_hidden());
    }
}
