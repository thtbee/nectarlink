// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Synthesizes mouse and keyboard input on Linux for a paired phone acting as
//! a touchpad, keyboard, or presentation remote (`docs/protocol/remote.md`),
//! as well as reverse PC mirror touch injection.
//!
//! Input backends are tried in order of lowest overhead and broadest display-server
//! support:
//! 1. In-process `/dev/uinput` virtual input device (works on both X11 and Wayland).
//!    In Gamescope's session (Steam's Game Mode) it also takes moves and taps to
//!    a point on the screen.
//! 2. On Wayland: in-process `org.freedesktop.portal.RemoteDesktop` D-Bus session.
//! 3. On X11 / XWayland: in-process `libX11.so.6` + `libXtst.so.6` (`XTest`).
//! 4. Subprocess fallbacks (`ydotool`, `wtype`, `xdotool`), piping text via stdin
//!    so typed strings never appear in `/proc/<pid>/cmdline`.

#![allow(unsafe_code)]

use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_uint, c_ulong, c_void},
    io::Write,
    process::{Command, Stdio},
    sync::{Arc, Mutex, OnceLock},
};

use nectarlink_core::{
    ButtonAction, KeyMod, MirrorInput, MouseButton, PowerAction, SlideAction, TouchAction, key_positions,
};

// ---- Linux `/dev/uinput` kernel ABI constants ----
pub(super) const EV_SYN: u16 = 0x00;
pub(super) const EV_KEY: u16 = 0x01;
const EV_REL: u16 = 0x02;

pub(super) const SYN_REPORT: u16 = 0x00;

const REL_X: u16 = 0x00;
const REL_Y: u16 = 0x01;
const REL_HWHEEL: u16 = 0x06;
const REL_WHEEL: u16 = 0x08;

const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;

const BUS_USB: u16 = 0x03;

pub(super) const UI_DEV_CREATE: c_ulong = 0x5501;
pub(super) const UI_DEV_DESTROY: c_ulong = 0x5502;
pub(super) const UI_DEV_SETUP: c_ulong = 0x405c_5503;
pub(super) const UI_SET_EVBIT: c_ulong = 0x4004_5564;
pub(super) const UI_SET_KEYBIT: c_ulong = 0x4004_5565;
const UI_SET_RELBIT: c_ulong = 0x4004_5566;
pub(super) const UI_SET_ABSBIT: c_ulong = 0x4004_5567;
pub(super) const UI_ABS_SETUP: c_ulong = 0x401c_5504;

pub(super) const EV_ABS: u16 = 0x03;
pub(super) const ABS_X: u16 = 0x00;
pub(super) const ABS_Y: u16 = 0x01;

#[repr(C)]
pub(super) struct AbsInfo {
    pub(super) value: i32,
    pub(super) minimum: i32,
    pub(super) maximum: i32,
    pub(super) fuzz: i32,
    pub(super) flat: i32,
    pub(super) resolution: i32,
}

#[repr(C)]
pub(super) struct UinputAbsSetup {
    pub(super) code: u16,
    pub(super) absinfo: AbsInfo,
}

// `UI_ABS_SETUP` carries the size of `struct uinput_abs_setup`.
const _: () = assert!(std::mem::size_of::<UinputAbsSetup>() == 28);

#[repr(C)]
pub(super) struct InputId {
    pub(super) bustype: u16,
    pub(super) vendor: u16,
    pub(super) product: u16,
    pub(super) version: u16,
}

#[repr(C)]
pub(super) struct UinputSetup {
    pub(super) id: InputId,
    pub(super) name: [u8; 80],
    pub(super) ff_effects_max: u32,
}

#[repr(C)]
#[derive(Debug)]
pub(super) struct InputEvent {
    pub(super) tv_sec: libc::time_t,
    pub(super) tv_usec: libc::suseconds_t,
    pub(super) type_: u16,
    pub(super) code: u16,
    pub(super) value: i32,
}

/// Opens `/dev/uinput` (or its older path) to make a virtual input device.
pub(super) fn open_uinput() -> Option<c_int> {
    for path in [c"/dev/uinput", c"/dev/input/uinput"] {
        // SAFETY: `path` is a valid null-terminated C string.
        let fd = unsafe { libc::open(path.as_ptr(), libc::O_WRONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) };
        if fd >= 0 {
            return Some(fd);
        }
    }
    None
}

mod held;
mod idle;
mod keys;
pub(crate) mod output_pointer;
mod pointer;
mod portal;
mod positions;
mod randr;
mod screen_pointer;
mod uinput;
mod xwayland;

use super::{
    dbus_name_has_owner, gamescope, gamescope_pointer, keymap, non_tokio, portal_response, portal_responses,
    screen_portal,
};
pub use held::*;
pub use idle::*;
pub use keys::*;
pub(crate) use output_pointer::OutputPointer;
pub use pointer::*;
pub(crate) use portal::*;
pub use positions::*;
use randr::x11_screens;
pub use uinput::prepare;
pub(crate) use uinput::*;
pub use xwayland::{pointer_refused, with_its_buttons};

/// Converts a Unicode character to its X11 keysym (`XK_*` or `0x0100_0000 | codepoint`).
pub(crate) fn char_to_x11_keysym(ch: char) -> u32 {
    match ch {
        '\n' => 0xff0d,     // XK_Return
        '\t' => 0xff09,     // XK_Tab
        '\u{08}' => 0xff08, // XK_BackSpace
        '\u{1b}' => 0xff1b, // XK_Escape
        ' '..='~' | '\u{a0}'..='\u{ff}' => ch as u32,
        c => 0x0100_0000 | (c as u32),
    }
}

// ---- X11 `libX11.so.6` + `libXtst.so.6` (`XTest`) backend ----
struct X11TestApi {
    _x11_lib: *mut c_void,
    _xtst_lib: *mut c_void,
    open_display: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    close_display: unsafe extern "C" fn(*mut c_void) -> c_int,
    flush: unsafe extern "C" fn(*mut c_void) -> c_int,
    string_to_keysym: unsafe extern "C" fn(*const c_char) -> c_ulong,
    keysym_to_keycode: unsafe extern "C" fn(*mut c_void, c_ulong) -> u8,
    keycode_to_keysym: Option<unsafe extern "C" fn(*mut c_void, u8, c_int) -> c_ulong>,
    query_extension:
        unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int, *mut c_int, *mut c_int) -> c_int,
    fake_motion: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_ulong) -> c_int,
    fake_relative_motion: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_ulong) -> c_int,
    fake_button: unsafe extern "C" fn(*mut c_void, c_uint, c_int, c_ulong) -> c_int,
    fake_key: unsafe extern "C" fn(*mut c_void, c_uint, c_int, c_ulong) -> c_int,
}

// SAFETY: Function pointers loaded from libX11.so.6 and libXtst.so.6 are process-wide.
unsafe impl Send for X11TestApi {}
unsafe impl Sync for X11TestApi {}

struct X11Display(*mut c_void);

// SAFETY: Access to the Display pointer is serialized through a Mutex.
unsafe impl Send for X11Display {}

unsafe fn load_sym<T>(handle: *mut c_void, name: &CStr) -> Option<T> {
    let raw = unsafe { libc::dlsym(handle, name.as_ptr()) };
    if raw.is_null() {
        return None;
    }
    Some(unsafe { std::mem::transmute_copy(&raw) })
}

fn x11_test_api() -> Option<&'static X11TestApi> {
    static API: OnceLock<Option<X11TestApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let x11_lib = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if x11_lib.is_null() {
            return None;
        }
        let xtst_lib = libc::dlopen(c"libXtst.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if xtst_lib.is_null() {
            let _ = libc::dlclose(x11_lib);
            return None;
        }
        let api = X11TestApi {
            _x11_lib: x11_lib,
            _xtst_lib: xtst_lib,
            open_display: load_sym(x11_lib, c"XOpenDisplay")?,
            close_display: load_sym(x11_lib, c"XCloseDisplay")?,
            flush: load_sym(x11_lib, c"XFlush")?,
            string_to_keysym: load_sym(x11_lib, c"XStringToKeysym")?,
            keysym_to_keycode: load_sym(x11_lib, c"XKeysymToKeycode")?,
            keycode_to_keysym: load_sym(x11_lib, c"XKeycodeToKeysym"),
            query_extension: load_sym(xtst_lib, c"XTestQueryExtension")?,
            fake_motion: load_sym(xtst_lib, c"XTestFakeMotionEvent")?,
            fake_relative_motion: load_sym(xtst_lib, c"XTestFakeRelativeMotionEvent")?,
            fake_button: load_sym(xtst_lib, c"XTestFakeButtonEvent")?,
            fake_key: load_sym(xtst_lib, c"XTestFakeKeyEvent")?,
        };
        Some(api)
    })
    .as_ref()
}

fn open_xtest_display(
    open: impl FnOnce() -> *mut c_void,
    query: impl FnOnce(*mut c_void) -> c_int,
    close: impl FnOnce(*mut c_void),
) -> Option<X11Display> {
    let dpy = open();
    if dpy.is_null() {
        return None;
    }
    if query(dpy) == 0 {
        close(dpy);
        return None;
    }
    Some(X11Display(dpy))
}

fn with_xtest<F: FnOnce(&X11TestApi, *mut c_void)>(f: F) -> bool {
    if std::env::var_os("DISPLAY").is_none() {
        return false;
    }
    let Some(api) = x11_test_api() else {
        return false;
    };
    static DISPLAY_CONN: OnceLock<Mutex<Option<X11Display>>> = OnceLock::new();
    let mutex = DISPLAY_CONN.get_or_init(|| Mutex::new(None));
    let mut guard = mutex.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let Some(display) = open_xtest_display(
            // SAFETY: XOpenDisplay(NULL) connects to $DISPLAY.
            || unsafe { (api.open_display)(std::ptr::null()) },
            |dpy| {
                let mut ev = 0;
                let mut err = 0;
                let mut maj = 0;
                let mut min = 0;
                // SAFETY: `dpy` is a non-null Display pointer opened above.
                unsafe { (api.query_extension)(dpy, &mut ev, &mut err, &mut maj, &mut min) }
            },
            |dpy| {
                // SAFETY: `dpy` was opened above and is not stored when XTEST is absent.
                unsafe {
                    let _ = (api.close_display)(dpy);
                }
            },
        ) else {
            return false;
        };
        super::survive_x11_loss(display.0);
        *guard = Some(display);
    }
    if super::x11_lost() {
        return false;
    }
    if let Some(X11Display(dpy)) = *guard {
        f(api, dpy);
        // SAFETY: dpy is a valid open X11 Display pointer protected by DISPLAY_CONN mutex.
        unsafe {
            let _ = (api.flush)(dpy);
        }
        true
    } else {
        false
    }
}

pub(super) fn uinput_writable() -> bool {
    std::fs::OpenOptions::new().write(true).open("/dev/uinput").is_ok()
        || std::fs::OpenOptions::new().write(true).open("/dev/input/uinput").is_ok()
}

/// Returns `true` when input synthesis is supported in the current desktop session.
pub fn is_available() -> bool {
    if uinput_writable() {
        return true;
    }
    if has_x11_display() && (x11_test_api().is_some() || has_executable_in_path("xdotool")) {
        return true;
    }
    if has_wayland_display()
        && (output_pointer::here()
            || has_executable_in_path("ydotool")
            || has_executable_in_path("wtype")
            || has_remote_desktop_portal())
    {
        return true;
    }
    false
}

/// Whether the phone moves the pointer in every window here. [`is_available`]
/// also counts what reaches a part of a Wayland session: X11 input stays in the
/// windows of X11 programs, and `wtype` only types.
pub(crate) fn controls_everything() -> bool {
    if uinput_writable() {
        return true;
    }
    if has_wayland_display() {
        return has_remote_desktop_portal() || ydotool_runs();
    }
    has_x11_display() && (x11_test_api().is_some() || has_executable_in_path("xdotool"))
}

/// Whether `ydotool` is there with its daemon, without which it does nothing.
fn ydotool_runs() -> bool {
    let socket = std::env::var_os("YDOTOOL_SOCKET").map(std::path::PathBuf::from).or_else(|| {
        let own = std::path::PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(".ydotool_socket");
        own.exists().then_some(own)
    });
    has_executable_in_path("ydotool") && socket.unwrap_or_else(|| "/tmp/.ydotool_socket".into()).exists()
}

fn has_executable_in_path(binary: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(binary).is_file()))
}

/// Fractional remainders for sub-pixel pointer motion and sub-notch scrolling,
/// plus which mouse buttons are currently held down by remote input.
#[derive(Default, Debug, Clone, PartialEq)]
struct InputState {
    move_rem_x: f32,
    move_rem_y: f32,
    scroll_rem_x: f32,
    scroll_rem_y: f32,
    held_left: bool,
    held_right: bool,
    held_middle: bool,
}

impl InputState {
    fn accumulate_move(&mut self, dx: f32, dy: f32) -> (i32, i32) {
        let total_x = self.move_rem_x + dx;
        let total_y = self.move_rem_y + dy;
        let ix = total_x.round() as i32;
        let iy = total_y.round() as i32;
        self.move_rem_x = total_x - (ix as f32);
        self.move_rem_y = total_y - (iy as f32);
        (ix, iy)
    }

    fn accumulate_scroll(&mut self, dx: f32, dy: f32) -> (i32, i32) {
        let total_x = self.scroll_rem_x + dx;
        let total_y = self.scroll_rem_y + dy;
        let nx = total_x.round() as i32;
        let ny = total_y.round() as i32;
        self.scroll_rem_x = total_x - (nx as f32);
        self.scroll_rem_y = total_y - (ny as f32);
        (nx, ny)
    }

    fn record_button(&mut self, button: MouseButton, action: ButtonAction) {
        let slot = match button {
            MouseButton::Left => &mut self.held_left,
            MouseButton::Right => &mut self.held_right,
            MouseButton::Middle => &mut self.held_middle,
        };
        *slot = matches!(action, ButtonAction::Down);
    }

    /// Drops the sub-pixel move and scroll left over from the device that
    /// drove the pointer last. Held buttons stay: another device may hold one.
    fn reset_remainders(&mut self) {
        self.move_rem_x = 0.0;
        self.move_rem_y = 0.0;
        self.scroll_rem_x = 0.0;
        self.scroll_rem_y = 0.0;
    }
}

static STATE: Mutex<InputState> = Mutex::new(InputState {
    move_rem_x: 0.0,
    move_rem_y: 0.0,
    scroll_rem_x: 0.0,
    scroll_rem_y: 0.0,
    held_left: false,
    held_right: false,
    held_middle: false,
});

fn has_display_env() -> bool {
    std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

fn has_wayland_display() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

fn has_x11_display() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
}

fn run_quiet(program: &str, args: &[&str]) -> bool {
    if !has_display_env() {
        return false;
    }
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn run_with_stdin(program: &str, args: &[&str], input: &[u8]) -> bool {
    if !has_display_env() {
        return false;
    }
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take()
        && stdin.write_all(input).is_err()
    {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    }
    child.wait().is_ok_and(|s| s.success())
}

pub(super) fn display_dimensions() -> (i32, i32) {
    let mut sx = 0;
    let mut sy = 0;
    let mut sw = 0;
    let mut sh = 0;
    if crate::bridge::native::ffi::linux_screen_geometry(&mut sx, &mut sy, &mut sw, &mut sh)
        && sw > 0
        && sh > 0
    {
        return (sw, sh);
    }
    if let Some((x, y, w, h)) = super::work_area() {
        let total_w = (x.max(0) + w).max(1);
        let total_h = (y.max(0) + h).max(1);
        if total_w > 0 && total_h > 0 {
            return (total_w, total_h);
        }
    }
    if has_display_env()
        && let Ok(out) = Command::new("xdotool")
            .arg("getdisplaygeometry")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        let mut parts = text.split_whitespace().filter_map(|s| s.parse::<i32>().ok());
        if let (Some(w), Some(h)) = (parts.next(), parts.next())
            && w > 0
            && h > 0
        {
            return (w, h);
        }
    }
    (1920, 1080)
}

fn normalized_to_pixels(x: f32, y: f32, width: i32, height: i32) -> (i32, i32) {
    let max_x = (width - 1).max(1) as f32;
    let max_y = (height - 1).max(1) as f32;
    let px = (x.clamp(0.0, 1.0) * max_x).round() as i32;
    let py = (y.clamp(0.0, 1.0) * max_y).round() as i32;
    (px, py)
}

/// Whether the app switcher is open (Alt held) from a three-finger swipe, and
/// when the phone last moved it.
static SWITCHER: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// How long Alt stays held without word from the phone, in case it left mid-swipe.
const SWITCHER_IDLE: std::time::Duration = std::time::Duration::from_secs(8);

const KEY_TAB: u16 = 15;
const KEY_W: u16 = 17;
const KEY_LEFTCTRL: u16 = 29;
const KEY_D: u16 = 32;
const KEY_LEFTSHIFT: u16 = 42;
const KEY_V: u16 = 47;
const KEY_N: u16 = 49;
const KEY_LEFTALT: u16 = 56;
const KEY_LEFT: u16 = 105;
const KEY_RIGHT: u16 = 106;
const KEY_LEFTMETA: u16 = 125;

/// Presses and releases keys in order (`true` down), through uinput, the
/// Remote Desktop portal or, on X11, XTest.
///
/// Not those a phone has down: they stay as they are.
fn keys(events: &[(u16, bool)]) -> bool {
    let events = &without_held(events)[..];
    if keys_everywhere(events) {
        return true;
    }
    let mut sent = false;
    with_xtest(|api, dpy| {
        sent = events.iter().all(|&(code, down)| {
            // X's key codes are the kernel's plus 8.
            // SAFETY: `dpy` is the open display `with_xtest` holds.
            unsafe { (api.fake_key)(dpy, c_uint::from(code) + 8, c_int::from(down), 0) != 0 }
        });
    });
    sent
}

/// Through uinput or the portal, which reach every window.
fn keys_everywhere(events: &[(u16, bool)]) -> bool {
    with_uinput(|u| {
        let mut ok = true;
        for &(code, down) in events {
            ok &= u.emit(EV_KEY, code, i32::from(down)) && u.syn();
        }
        ok
    }) || with_wayland_portal(|p| events.iter().all(|&(code, down)| p.keycode(i32::from(code), down)))
}

/// The desktop's own keys for something: `name` as [`press_key`] knows it, with `mods` held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Chord {
    mods: &'static [KeyMod],
    code: u16,
    name: &'static str,
}

/// Presses `chord`. On Wayland without uinput and the portal, `wtype` does it: XTest
/// would reach only the windows of X11 programs.
fn chord(chord: Chord) {
    let mods: Vec<u16> = chord.mods.iter().map(|&m| evdev_key_for_mod(m)).collect();
    let mut events: Vec<(u16, bool)> = mods.iter().map(|&m| (m, true)).collect();
    events.push((chord.code, true));
    events.push((chord.code, false));
    events.extend(mods.iter().rev().map(|&m| (m, false)));
    let done = if has_wayland_display() { keys_everywhere(&without_held(&events)) } else { keys(&events) };
    if !done {
        press_key(chord.name, chord.mods);
    }
}

/// The desktops whose keys are known here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeysOf {
    Gnome,
    Kde,
    Other,
}

impl KeysOf {
    /// From `XDG_CURRENT_DESKTOP`. Budgie names GNOME too and has its own.
    fn of(desktop: &str) -> Self {
        let desktop = desktop.to_ascii_lowercase();
        let named = |name: &str| desktop.split(':').any(|part| part.trim() == name);
        if desktop.contains("kde") {
            KeysOf::Kde
        } else if (named("gnome") || named("gnome-classic")) && !named("budgie") {
            KeysOf::Gnome
        } else {
            KeysOf::Other
        }
    }

    fn here() -> Self {
        Self::of(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
    }

    /// What `gesture` presses, for one that's a single chord.
    fn gesture(self, gesture: nectarlink_core::TouchGesture) -> Option<Chord> {
        use nectarlink_core::TouchGesture as G;
        const META: &[KeyMod] = &[KeyMod::Win];
        const CTRL_META: &[KeyMod] = &[KeyMod::Win, KeyMod::Ctrl];
        const CTRL_ALT: &[KeyMod] = &[KeyMod::Ctrl, KeyMod::Alt];
        let kde = self == KeysOf::Kde;
        let (mods, code, name): (&'static [KeyMod], u16, &'static str) = match gesture {
            // GNOME's overview searches as you type; KDE's Meta opens its launcher.
            G::Search => (&[], KEY_LEFTMETA, "win"),
            G::TaskView if kde => (META, KEY_W, "w"),
            G::TaskView => (&[], KEY_LEFTMETA, "win"),
            G::ShowDesktop => (META, KEY_D, "d"),
            // KDE has no key for its notifications: the one Windows has, for who set it.
            G::Notifications if kde => (META, KEY_N, "n"),
            // GNOME's notification list.
            G::Notifications => (META, KEY_V, "v"),
            G::DesktopNext if kde => (CTRL_META, KEY_RIGHT, "right"),
            G::DesktopPrevious if kde => (CTRL_META, KEY_LEFT, "left"),
            G::DesktopNext => (CTRL_ALT, KEY_RIGHT, "right"),
            G::DesktopPrevious => (CTRL_ALT, KEY_LEFT, "left"),
            _ => return None,
        };
        Some(Chord { mods, code, name })
    }

    /// What Task View presses from a button. Where neither is known it's Super+Tab, as
    /// before: a tiling desktop has nothing on Super alone, and the user may have this.
    fn task_view(self) -> Option<Chord> {
        (self != KeysOf::Other).then(|| self.gesture(nectarlink_core::TouchGesture::TaskView)).flatten()
    }
}

/// Task View on a desktop that has its own keys for it.
fn own_task_view() -> bool {
    let Some(keys) = KeysOf::here().task_view() else { return false };
    chord(keys);
    true
}

/// A touchpad gesture from the phone, with the keys the desktop's own
/// touchpad gestures use (GNOME, KDE, and Super-based defaults elsewhere).
pub fn gesture(gesture: nectarlink_core::TouchGesture) {
    use nectarlink_core::TouchGesture as G;
    if let Some(keys) = KeysOf::here().gesture(gesture) {
        return chord(keys);
    }
    match gesture {
        G::ZoomIn | G::ZoomOut => {
            // Without Ctrl it would only scroll.
            if !keys(&[(KEY_LEFTCTRL, true)]) {
                return;
            }
            scroll(0.0, if gesture == G::ZoomIn { -1.0 } else { 1.0 });
            keys(&[(KEY_LEFTCTRL, false)]);
        }
        G::SwitcherNext | G::SwitcherPrevious => {
            let opening = {
                let mut open = SWITCHER.lock().unwrap_or_else(|e| e.into_inner());
                let opening = open.is_none();
                *open = Some(std::time::Instant::now());
                opening
            };
            let mut events = Vec::with_capacity(5);
            if opening {
                events.push((KEY_LEFTALT, true));
            }
            let back = gesture == G::SwitcherPrevious;
            if back {
                events.push((KEY_LEFTSHIFT, true));
            }
            events.push((KEY_TAB, true));
            events.push((KEY_TAB, false));
            if back {
                events.push((KEY_LEFTSHIFT, false));
            }
            let sent = keys(&events);
            // The prompt may have outlasted the gesture. Don't leave Alt held.
            if !sent || SWITCHER.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
                if !sent {
                    close_switcher();
                } else {
                    keys(&[(KEY_LEFTALT, false)]);
                }
                return;
            }
            if opening {
                std::thread::spawn(|| {
                    loop {
                        std::thread::sleep(std::time::Duration::from_millis(500));
                        let state = *SWITCHER.lock().unwrap_or_else(|e| e.into_inner());
                        match state {
                            None => return,
                            Some(at) if at.elapsed() >= SWITCHER_IDLE => {
                                close_switcher();
                                return;
                            }
                            Some(_) => {}
                        }
                    }
                });
            }
        }
        G::SwitcherDone => close_switcher(),
        // One chord, above.
        _ => {}
    }
}

/// Lets go of Alt if a three-finger swipe holds it: the app picked comes up.
pub fn close_switcher() {
    if SWITCHER.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() {
        keys(&[(KEY_LEFTALT, false)]);
    }
}

#[cfg(test)]
mod tests;
