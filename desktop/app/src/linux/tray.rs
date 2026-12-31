// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Linux system tray, global hotkeys, active external window tracking/focus
//! for Continuity Camera & File Shelf, and D-Bus sleep/resume + XDG Desktop
//! Portal appearance change listeners.

#![allow(unsafe_code)]

use std::{
    collections::HashMap,
    env,
    io::Result,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use crate::{
    settings::TrayClickAction,
    tray_clicks::{self, Click},
};

/// What the user or the system asked for.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    /// A click on the icon asked for this (#914). Never `None`.
    Click(TrayClickAction),
    HoverOpen,
    HoverClose,
    Wheel(i32),
    NowPlaying,
    FlyoutDismiss,
    CommandPalette,
    Shelf,
    ShelfDismiss,
    /// A shortcut for the phone beside the PC: here, only locking it.
    Beside(crate::beside_shortcuts::Action),
    /// The shortcut of the saved adb command with this number.
    AdbCommand(u64),
    TakePhoto,
    ScanDocument,
    FindPhone,
    /// Open the link on the clipboard on the phone.
    OpenLinkOnPhone,
    ToggleNotificationsPause,
    /// Clear every phone's notifications: the Notifications page asks first.
    ClearNotifications,
    ShowIsland,
    /// A phone views this PC: end it.
    StopSharing,
    Quit,
    /// The PC woke from sleep.
    Resumed,
    /// Dark mode, the accent color, the wallpaper or the animation setting
    /// changed.
    AppearanceChanged,
}

/// Tray icon rectangle, its monitor bounds, work area, and scale factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrayAnchor {
    pub anchor: (i32, i32, i32, i32),
    pub monitor: (i32, i32, i32, i32),
    pub work: (i32, i32, i32, i32),
    pub dpr: f64,
}

/// Menu texts (translated by the caller).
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

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;
pub const MOD_NOREPEAT: u32 = 0x4000;

static LAST_EXTERNAL_WINDOW: Mutex<Option<(isize, String)>> = Mutex::new(None);
/// The IDs of windows that aren't numbers (KWin's), by their handle.
static WINDOW_ID_MAP: OnceLock<Mutex<HashMap<isize, String>>> = OnceLock::new();
const MAX_WINDOW_IDS: usize = 256;
/// The keys to take a photo, scan a document, open the Command Palette and
/// the Shelf, and lock the phone, and those of saved adb commands.
type HotkeySpecs = (String, String, String, String, String, Vec<crate::adb_commands::Shortcut>);
static HOTKEY_SPECS: Mutex<HotkeySpecs> =
    Mutex::new((String::new(), String::new(), String::new(), String::new(), String::new(), Vec::new()));
static HOTKEY_GENERATION: AtomicU64 = AtomicU64::new(1);

fn window_id_map() -> &'static Mutex<HashMap<isize, String>> {
    WINDOW_ID_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn has_x11_display() -> bool {
    env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
}

fn has_wayland_display() -> bool {
    env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

fn has_desktop_session() -> bool {
    env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|v| !v.is_empty())
        || has_x11_display()
        || has_wayland_display()
}

/// Whether a window is NectarLink's own, by its process: a browser tab can be
/// called "NectarLink" too. By its title only where the desktop doesn't tell
/// the process. A window without a title counts as ours: it's nobody's target.
fn is_own_window(title: &str, pid: Option<u32>) -> bool {
    let title = title.trim();
    title.is_empty()
        || match pid {
            Some(pid) => pid == std::process::id(),
            None => title.get(..10).is_some_and(|prefix| prefix.eq_ignore_ascii_case("nectarlink")),
        }
}

fn parse_window_handle(raw: &str) -> Option<isize> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let handle = if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
        isize::from_str_radix(hex, 16).ok()?
    } else if let Ok(num) = trimmed.parse::<isize>() {
        num
    } else {
        // Only these need the text kept: a number is written out again.
        // Deterministic non-zero hash for non-numeric window identifiers (e.g. KWin UUIDs).
        let mut hash: usize = 0xcbf2_9ce4_8422_2325;
        for b in trimmed.as_bytes() {
            hash ^= usize::from(*b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        let h = (hash as isize).wrapping_abs();
        let h = if h == 0 { 1 } else { h };
        if let Ok(mut map) = window_id_map().lock() {
            // The one in use is always among the newest; the rest are long closed.
            if map.len() >= MAX_WINDOW_IDS {
                map.clear();
            }
            map.insert(h, trimmed.to_owned());
        }
        h
    };
    (handle != 0).then_some(handle)
}

fn raw_window_id(hwnd: isize) -> String {
    if let Ok(map) = window_id_map().lock()
        && let Some(raw) = map.get(&hwnd)
    {
        return raw.clone();
    }
    hwnd.to_string()
}

fn run_command_stdout(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// Returns `true` when the desktop shows tray icons: Qt sees a tray for
/// `QSystemTrayIcon`, or a StatusNotifier watcher is on the session bus (KDE
/// Plasma, GNOME with the AppIndicator extension, most other desktops).
/// Stock GNOME has neither; a notification server alone isn't a tray, and
/// there a closed window has nowhere to keep running (#814).
pub fn is_tray_available() -> bool {
    if !has_desktop_session() {
        return false;
    }
    if !cfg!(test) && crate::bridge::native::ffi::linux_tray_is_available() {
        return true;
    }
    let Ok(conn) = super::session_bus() else { return false };
    ["org.kde.StatusNotifierWatcher", "org.freedesktop.StatusNotifierWatcher"]
        .iter()
        .any(|name| super::dbus_name_has_owner(&conn, name))
}

fn is_numeric_window_id(hwnd: isize) -> bool {
    if hwnd <= 0 {
        return false;
    }
    window_id_map().lock().is_ok_and(|map| !map.contains_key(&hwnd))
}

type XErrorHandler = Option<unsafe extern "C" fn(*mut libc::c_void, *mut libc::c_void) -> libc::c_int>;

static X11_ERROR_LOCK: Mutex<()> = Mutex::new(());
static X11_HAD_ERROR: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn x11_ignore_bad_access(_dpy: *mut libc::c_void, _err: *mut libc::c_void) -> libc::c_int {
    X11_HAD_ERROR.store(true, Ordering::Release);
    0
}

#[repr(C)]
struct XWindowAttributes {
    x: libc::c_int,
    y: libc::c_int,
    width: libc::c_int,
    height: libc::c_int,
    border_width: libc::c_int,
    depth: libc::c_int,
    visual: *mut libc::c_void,
    root: libc::c_ulong,
    class: libc::c_int,
    bit_gravity: libc::c_int,
    win_gravity: libc::c_int,
    backing_store: libc::c_int,
    backing_planes: libc::c_ulong,
    backing_pixel: libc::c_ulong,
    save_under: libc::c_int,
    colormap: libc::c_ulong,
    map_installed: libc::c_int,
    map_state: libc::c_int,
    all_event_masks: libc::c_long,
    your_event_mask: libc::c_long,
    do_not_propagate_mask: libc::c_long,
    override_redirect: libc::c_int,
    screen: *mut libc::c_void,
    _pad: [u8; 64],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct XClientMessageEvent {
    event_type: libc::c_int,
    serial: libc::c_ulong,
    send_event: libc::c_int,
    display: *mut libc::c_void,
    window: libc::c_ulong,
    message_type: libc::c_ulong,
    format: libc::c_int,
    data_l: [libc::c_long; 5],
}

struct X11Lib {
    x_open_display: unsafe extern "C" fn(*const libc::c_char) -> *mut libc::c_void,
    x_close_display: unsafe extern "C" fn(*mut libc::c_void) -> libc::c_int,
    x_default_root_window: unsafe extern "C" fn(*mut libc::c_void) -> libc::c_ulong,
    x_intern_atom: unsafe extern "C" fn(*mut libc::c_void, *const libc::c_char, libc::c_int) -> libc::c_ulong,
    x_get_window_property: unsafe extern "C" fn(
        *mut libc::c_void,
        libc::c_ulong,
        libc::c_ulong,
        libc::c_long,
        libc::c_long,
        libc::c_int,
        libc::c_ulong,
        *mut libc::c_ulong,
        *mut libc::c_int,
        *mut libc::c_ulong,
        *mut libc::c_ulong,
        *mut *mut libc::c_uchar,
    ) -> libc::c_int,
    x_free: unsafe extern "C" fn(*mut libc::c_void) -> libc::c_int,
    x_fetch_name:
        unsafe extern "C" fn(*mut libc::c_void, libc::c_ulong, *mut *mut libc::c_char) -> libc::c_int,
    x_get_window_attributes:
        unsafe extern "C" fn(*mut libc::c_void, libc::c_ulong, *mut XWindowAttributes) -> libc::c_int,
    x_send_event: unsafe extern "C" fn(
        *mut libc::c_void,
        libc::c_ulong,
        libc::c_int,
        libc::c_long,
        *mut XEvent,
    ) -> libc::c_int,
    x_set_input_focus:
        unsafe extern "C" fn(*mut libc::c_void, libc::c_ulong, libc::c_int, libc::c_ulong) -> libc::c_int,
    x_raise_window: unsafe extern "C" fn(*mut libc::c_void, libc::c_ulong) -> libc::c_int,
    x_sync: unsafe extern "C" fn(*mut libc::c_void, libc::c_int) -> libc::c_int,
    x_set_error_handler: unsafe extern "C" fn(XErrorHandler) -> XErrorHandler,
}

static X11_LIB: OnceLock<Option<X11Lib>> = OnceLock::new();

unsafe fn load_x11_sym<T>(lib: *mut libc::c_void, name: &std::ffi::CStr) -> Option<T> {
    let ptr = unsafe { libc::dlsym(lib, name.as_ptr()) };
    if ptr.is_null() { None } else { Some(unsafe { std::mem::transmute_copy(&ptr) }) }
}

fn x11_lib() -> Option<&'static X11Lib> {
    X11_LIB
        .get_or_init(|| unsafe {
            let lib = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
            if lib.is_null() {
                return None;
            }
            Some(X11Lib {
                x_open_display: load_x11_sym(lib, c"XOpenDisplay")?,
                x_close_display: load_x11_sym(lib, c"XCloseDisplay")?,
                x_default_root_window: load_x11_sym(lib, c"XDefaultRootWindow")?,
                x_intern_atom: load_x11_sym(lib, c"XInternAtom")?,
                x_get_window_property: load_x11_sym(lib, c"XGetWindowProperty")?,
                x_free: load_x11_sym(lib, c"XFree")?,
                x_fetch_name: load_x11_sym(lib, c"XFetchName")?,
                x_get_window_attributes: load_x11_sym(lib, c"XGetWindowAttributes")?,
                x_send_event: load_x11_sym(lib, c"XSendEvent")?,
                x_set_input_focus: load_x11_sym(lib, c"XSetInputFocus")?,
                x_raise_window: load_x11_sym(lib, c"XRaiseWindow")?,
                x_sync: load_x11_sym(lib, c"XSync")?,
                x_set_error_handler: load_x11_sym(lib, c"XSetErrorHandler")?,
            })
        })
        .as_ref()
}

/// Temporarily installs `x11_ignore_bad_access` around an X11 operation, flushes
/// errors with `XSync`, and immediately restores the previous error handler so
/// Qt's process-wide X11 error handler is never clobbered.
unsafe fn with_x11_error_guard<R>(
    x_set_error_handler: unsafe extern "C" fn(XErrorHandler) -> XErrorHandler,
    x_sync: unsafe extern "C" fn(*mut libc::c_void, libc::c_int) -> libc::c_int,
    dpy: *mut libc::c_void,
    op: impl FnOnce() -> R,
) -> (R, bool) {
    let _guard = X11_ERROR_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    X11_HAD_ERROR.store(false, Ordering::Release);
    let prev = unsafe { x_set_error_handler(Some(x11_ignore_bad_access)) };
    let out = op();
    let _ = unsafe { x_sync(dpy, 0) };
    let _ = unsafe { x_set_error_handler(prev) };
    let had_err = X11_HAD_ERROR.load(Ordering::Acquire);
    (out, had_err)
}

mod focus;
mod hotkeys;
mod listeners;
mod portal_shortcuts;

use super::DbusNameOwner;
pub use focus::*;
pub use hotkeys::*;
pub use listeners::*;
pub use portal_shortcuts::{change_desktop_shortcuts, desktop_shortcuts_json};

#[repr(C)]
#[derive(Clone, Copy)]
struct XKeyEvent {
    event_type: libc::c_int,
    serial: libc::c_ulong,
    send_event: libc::c_int,
    display: *mut libc::c_void,
    window: libc::c_ulong,
    root: libc::c_ulong,
    subwindow: libc::c_ulong,
    time: libc::c_ulong,
    x: libc::c_int,
    y: libc::c_int,
    x_root: libc::c_int,
    y_root: libc::c_int,
    state: libc::c_uint,
    keycode: libc::c_uint,
    same_screen: libc::c_int,
}

#[repr(C)]
union XEvent {
    event_type: libc::c_int,
    xkey: XKeyEvent,
    xclient: XClientMessageEvent,
    pad: [libc::c_long; 24],
}

type TrayEventHandler = Box<dyn Fn(TrayEvent) + Send + Sync>;

struct SharedHandler {
    inner: Mutex<Option<TrayEventHandler>>,
}

impl SharedHandler {
    fn new(handler: impl Fn(TrayEvent) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { inner: Mutex::new(Some(Box::new(handler))) })
    }

    fn emit(&self, event: TrayEvent) {
        if let Ok(guard) = self.inner.lock()
            && let Some(cb) = guard.as_ref()
        {
            cb(event);
        }
    }

    fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            *guard = None;
        }
    }
}

/// The tray icon is one color, which panels that recolor icons (KDE Plasma's)
/// match to their own (#555). Settings › General › Tray icon.
static ONE_COLOUR: AtomicBool = AtomicBool::new(false);
/// Whether the main tray icon is hidden by preference (#1514).
static HIDDEN: AtomicBool = AtomicBool::new(false);

/// Serializes unit tests that mutate the process-wide [`HIDDEN`] flag.
#[cfg(test)]
pub(crate) static HIDDEN_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// Its name in the icon theme, as the panel looks it up.
const ONE_COLOUR_ICON: &str = "nectarlink-symbolic";
const ONE_COLOUR_SVG: &str = include_str!("../../../packaging/linux/nectarlink-symbolic.svg");

/// Whether the main tray icon is hidden by preference (#1514).
pub fn is_hidden() -> bool {
    HIDDEN.load(Ordering::Acquire)
}

/// Shows or hides the tray icon (including unregistering its StatusNotifierItem)
/// without stopping sleep, appearance, or global shortcut listeners.
pub fn set_hidden(hidden: bool) {
    HIDDEN.store(hidden, Ordering::Release);
    if cfg!(test) {
        return;
    }
    if !hidden
        && ONE_COLOUR.load(Ordering::Acquire)
        && let Err(e) = install_one_colour_icon()
    {
        tracing::debug!(error = %e, "couldn't add the one-color tray icon to the icon theme");
    }
    crate::bridge::native::ffi::linux_tray_set_hidden(hidden);
}

/// Switches the tray between the color icon and the one-color one.
pub fn set_one_colour(on: bool) {
    ONE_COLOUR.store(on, Ordering::Release);
    if cfg!(test) {
        return;
    }
    if on && let Err(e) = install_one_colour_icon() {
        tracing::debug!(error = %e, "couldn't add the one-color tray icon to the icon theme");
    }
    let icon_path = tray_icon_cache_path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    crate::bridge::native::ffi::linux_tray_set_one_colour(on, ONE_COLOUR_ICON, &icon_path);
}

/// Marks the tray icon and offers `stop` in its menu while a phone views this
/// PC; `None` when none does.
pub(crate) fn set_sharing(stop: Option<String>) {
    if !cfg!(test) {
        crate::bridge::native::ffi::linux_tray_set_sharing(&menu_text(&stop.unwrap_or_default(), sni_tray()));
    }
}

/// Whether the desktop draws the menu itself, from what Qt sends it over D-Bus. Qt decides
/// it the same way, once.
fn sni_tray() -> bool {
    static SNI: OnceLock<bool> = OnceLock::new();
    *SNI.get_or_init(|| {
        super::session_bus()
            .is_ok_and(|conn| super::dbus_name_has_owner(&conn, "org.kde.StatusNotifierWatcher"))
    })
}

/// A menu entry with a name in it. Sent over D-Bus, `_` marks the next letter as the one to
/// press, where Qt has `&`, and Qt doesn't tell them apart: "Pixel_9" would lose its `_`.
fn menu_text(text: &str, sni: bool) -> String {
    if sni { text.replace('_', "__") } else { text.to_owned() }
}

/// Puts the icon in the user's hicolor theme, where the panel finds it by
/// name, whatever way NectarLink was installed.
fn install_one_colour_icon() -> Result<()> {
    let Some(data) = dirs::data_dir().filter(|p| p.is_absolute()) else {
        return Err(std::io::Error::other("no data folder"));
    };
    // Earlier versions put it with the full-colour icons; one copy is enough.
    let _ = std::fs::remove_file(old_one_colour_icon_path(&data));
    let path = one_colour_icon_path(&data);
    if std::fs::read_to_string(&path).is_ok_and(|now| now == ONE_COLOUR_SVG) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, ONE_COLOUR_SVG)
}

/// Symbolic icons have their own folder in the hicolor theme, where panels
/// and the GNOME and KDE icon loaders look for `-symbolic` names.
fn one_colour_icon_path(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("icons/hicolor/symbolic/apps").join(format!("{ONE_COLOUR_ICON}.svg"))
}

/// Where versions up to 0.1.6 put it.
fn old_one_colour_icon_path(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("icons/hicolor/scalable/apps").join(format!("{ONE_COLOUR_ICON}.svg"))
}

fn verified_tmp_cache_dir(base: &std::path::Path, euid: u32) -> Option<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};

    let dir = base.join(format!("nectarlink-{euid}"));
    let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir);
    let meta = std::fs::symlink_metadata(&dir).ok()?;
    if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != euid || (meta.mode() & 0o077) != 0 {
        return None;
    }
    Some(dir)
}

fn tray_icon_cache_path() -> Option<PathBuf> {
    if let Some(dir) = dirs::runtime_dir().or_else(dirs::cache_dir).filter(|p| p.is_absolute()) {
        Some(dir.join("nectarlink").join("tray-icon.png"))
    } else {
        // SAFETY: `geteuid` takes no arguments and cannot fail.
        let euid = unsafe { libc::geteuid() };
        verified_tmp_cache_dir(&env::temp_dir(), euid).map(|dir| dir.join("tray-icon.png"))
    }
}

/// A click on the icon, as Qt reported it. Qt has no middle double-click: the
/// dispatcher takes two quick middle-clicks as one.
pub(crate) fn parse_tray_click(line: &str) -> Option<Click> {
    match line.trim() {
        "LEFT_CLICK" => Some(Click::Left),
        "DOUBLE_CLICK" => Some(Click::Double),
        "MIDDLE_CLICK" => Some(Click::Middle),
        _ => None,
    }
}

/// The desktop's double-click time, as Qt has it. Also for the media tray
/// icon (#911).
pub(super) fn double_click_time() -> Duration {
    Duration::from_millis(u64::from(crate::bridge::native::ffi::linux_tray_double_click_ms()).max(1))
}

pub(crate) fn parse_tray_helper_action(line: &str) -> Option<TrayEvent> {
    match line.trim() {
        "OPEN" => Some(TrayEvent::Open),
        "NOW_PLAYING" => Some(TrayEvent::NowPlaying),
        "COMMAND_PALETTE" => Some(TrayEvent::CommandPalette),
        "SHELF" => Some(TrayEvent::Shelf),
        "TAKE_PHOTO" => Some(TrayEvent::TakePhoto),
        "SCAN_DOCUMENT" => Some(TrayEvent::ScanDocument),
        "FIND_PHONE" => Some(TrayEvent::FindPhone),
        "OPEN_LINK" => Some(TrayEvent::OpenLinkOnPhone),
        "PAUSE_NOTIFICATIONS" => Some(TrayEvent::ToggleNotificationsPause),
        "CLEAR_NOTIFICATIONS" => Some(TrayEvent::ClearNotifications),
        "SHOW_ISLAND" => Some(TrayEvent::ShowIsland),
        "STOP_SHARING" => Some(TrayEvent::StopSharing),
        "QUIT" => Some(TrayEvent::Quit),
        _ => None,
    }
}

/// Qt's `QSystemTrayIcon` does not report hover or wheel events on Linux.
pub fn set_hover_flyout(_on: bool) {}

/// Qt's `QSystemTrayIcon` does not report mouse wheel events on Linux.
pub fn set_wheel_enabled(_on: bool) {}

pub fn is_fullscreen_app_active() -> bool {
    false
}

pub fn tray_anchor() -> Option<TrayAnchor> {
    if cfg!(test) {
        return None;
    }
    let vals = crate::bridge::native::ffi::linux_tray_anchor();
    if vals.len() != 12 {
        return None;
    }
    Some(TrayAnchor {
        anchor: (vals[0], vals[1], vals[2], vals[3]),
        monitor: (vals[4], vals[5], vals[6], vals[7]),
        work: (vals[8], vals[9], vals[10], vals[11]),
        dpr: 1.0,
    })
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

pub struct Tray {
    tooltip: Mutex<String>,
    #[allow(dead_code)]
    labels: Mutex<MenuLabels>,
    find_phone_enabled: Mutex<bool>,
    icon_path: Option<PathBuf>,
    stop: Arc<AtomicBool>,
    handler: Arc<SharedHandler>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl std::fmt::Debug for Tray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tray")
            .field("tooltip", &self.tooltip)
            .field("find_phone_enabled", &self.find_phone_enabled)
            .field("icon_path", &self.icon_path)
            .finish()
    }
}

impl Tray {
    pub fn create(
        tooltip: &str,
        labels: MenuLabels,
        handler: impl Fn(TrayEvent) + Send + Sync + 'static,
    ) -> Result<Tray> {
        let icon_path = tray_icon_cache_path();
        if let Some(ref path) = icon_path
            && let Err(e) = super::icon::write_png(path, 32)
        {
            tracing::debug!(error = %e, path = %path.display(), "could not write tray icon PNG");
        }

        let stop = Arc::new(AtomicBool::new(false));
        let shared_handler = SharedHandler::new(handler);
        let mut threads = Vec::new();

        if !cfg!(test) && has_desktop_session() {
            record_foreground_window();

            // 0. Qt QSystemTrayIcon + QMenu on the main GUI thread.
            let icon_path_str =
                icon_path.as_deref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            crate::bridge::native::ffi::linux_tray_setup(
                &icon_path_str,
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
            if ONE_COLOUR.load(Ordering::Acquire) {
                set_one_colour(true);
            }
            if super::badge::waiting() {
                crate::bridge::native::ffi::linux_tray_set_badge(true);
            }
            let stop_clone = Arc::clone(&stop);
            let handler_clone = Arc::clone(&shared_handler);
            if let Ok(handle) = std::thread::Builder::new().name("tray-qt-actions".into()).spawn(move || {
                let mut clicks = tray_clicks::Dispatcher::default();
                while !stop_clone.load(Ordering::Acquire) {
                    // Wake for a click waiting to see if a second one follows.
                    let timeout = clicks.wait(double_click_time(), Instant::now()).map_or(u32::MAX, |wait| {
                        u32::try_from(wait.as_millis()).unwrap_or(200).clamp(1, 200)
                    });
                    let action = crate::bridge::native::ffi::linux_tray_wait_action(timeout);
                    if stop_clone.load(Ordering::Acquire) {
                        break;
                    }
                    let (actions, interval, now) =
                        (tray_clicks::Actions::current(), double_click_time(), Instant::now());
                    let outcome = match parse_tray_click(&action) {
                        Some(click) => clicks.click(click, actions, interval, now),
                        None => {
                            if !action.is_empty()
                                && let Some(ev) = parse_tray_helper_action(&action)
                            {
                                if matches!(
                                    ev,
                                    TrayEvent::CommandPalette
                                        | TrayEvent::TakePhoto
                                        | TrayEvent::ScanDocument
                                ) {
                                    record_foreground_window();
                                }
                                handler_clone.emit(ev);
                            }
                            clicks.timer(actions, interval, now)
                        }
                    };
                    for action in outcome.run {
                        // As from the menu: the palette acts on the window that was in front.
                        if action == TrayClickAction::CommandPalette {
                            record_foreground_window();
                        }
                        handler_clone.emit(TrayEvent::Click(action));
                    }
                }
            }) {
                threads.push(handle);
            }

            // 1. System bus org.freedesktop.login1.Manager PrepareForSleep and PrepareForShutdown listener via zbus.
            spawn_login1_sleep_listener(Arc::clone(&stop), Arc::clone(&shared_handler));

            // 2. Session bus org.freedesktop.portal.Settings SettingChanged listener via zbus.
            spawn_portal_appearance_listener(Arc::clone(&stop), Arc::clone(&shared_handler));
        }

        if !cfg!(test) && has_wayland_display() {
            spawn_wayland_global_shortcuts_listener(Arc::clone(&stop), Arc::clone(&shared_handler));
        } else if let Some(handle) = spawn_x11_hotkey_thread(Arc::clone(&stop), Arc::clone(&shared_handler)) {
            threads.push(handle);
        }

        Ok(Tray {
            tooltip: Mutex::new(tooltip.to_string()),
            labels: Mutex::new(labels),
            find_phone_enabled: Mutex::new(false),
            icon_path,
            stop,
            handler: shared_handler,
            threads: Mutex::new(threads),
        })
    }

    pub fn set_batteries(&self, rows: &[String]) {
        if !cfg!(test) {
            let sni = sni_tray();
            let rows: Vec<String> = rows.iter().map(|row| menu_text(row, sni)).collect();
            crate::bridge::native::ffi::linux_tray_set_batteries(&rows);
        }
    }

    pub fn set_tooltip(&self, text: &str) {
        if let Ok(mut guard) = self.tooltip.lock() {
            *guard = text.to_string();
        }
        if !cfg!(test) {
            crate::bridge::native::ffi::linux_tray_set_tooltip(text);
        }
    }

    /// Says Pause or Resume in the menu, whichever comes next.
    pub fn set_notifications_paused(&self, paused: bool) {
        let labels = self.labels.lock().unwrap_or_else(|e| e.into_inner());
        let label = if paused { &labels.resume_notifications } else { &labels.pause_notifications };
        crate::bridge::native::ffi::linux_tray_set_pause_label(label);
    }

    /// Whether "Find phone" is offered (a phone is paired).
    pub fn set_find_phone_enabled(&self, enabled: bool) {
        if let Ok(mut guard) = self.find_phone_enabled.lock() {
            *guard = enabled;
        }
        if !cfg!(test) {
            crate::bridge::native::ffi::linux_tray_set_find_phone_enabled(enabled);
        }
    }

    /// Whether "Clear phone notifications" is offered (there are some).
    pub fn set_can_clear_notifications(&self, can: bool) {
        if !cfg!(test) {
            crate::bridge::native::ffi::linux_tray_set_can_clear(can);
        }
    }

    /// Whether "Show Nectar Island" is shown in the tray menu (while the Island is hidden).
    pub fn set_island_hidden(&self, hidden: bool) {
        if !cfg!(test) {
            crate::bridge::native::ffi::linux_tray_set_island_hidden(hidden);
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.handler.clear();
        hotkeys::wake_listeners();
        if !cfg!(test) {
            crate::bridge::native::ffi::linux_tray_teardown();
        }
        if let Ok(mut threads) = self.threads.lock() {
            for handle in threads.drain(..) {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(test)]
mod one_colour_tests {
    use super::*;

    #[test]
    fn the_one_colour_icon_follows_the_panel_colour() {
        // Plasma recolors what uses its color scheme's text color.
        assert!(ONE_COLOUR_SVG.contains("ColorScheme-Text"));
        assert!(ONE_COLOUR_SVG.contains("currentColor"));
        assert!(!ONE_COLOUR_SVG.contains("#FFFFFF"));
        assert_eq!(
            one_colour_icon_path(std::path::Path::new("/home/a/.local/share")),
            PathBuf::from("/home/a/.local/share/icons/hicolor/symbolic/apps/nectarlink-symbolic.svg")
        );
        assert_eq!(
            old_one_colour_icon_path(std::path::Path::new("/home/a/.local/share")),
            PathBuf::from("/home/a/.local/share/icons/hicolor/scalable/apps/nectarlink-symbolic.svg")
        );
    }
}

#[cfg(test)]
mod tests;
