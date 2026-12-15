// SPDX-License-Identifier: GPL-3.0-or-later
//! Synthesizes mouse and keyboard input on Linux for a paired phone acting as
//! a touchpad, keyboard, or presentation remote (`docs/protocol/remote.md`),
//! as well as reverse PC mirror touch injection.
//!
//! Input backends are tried in order of lowest overhead and broadest display-server
//! support:
//! 1. In-process `/dev/uinput` virtual input device (works on both X11 and Wayland).
//!    In Gamescope's session (Steam's Game Mode) a second one, with absolute
//!    axes, also takes moves and taps to a point on the screen.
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
    ButtonAction, KeyMod, MirrorInput, MouseButton, PowerAction, SlideAction, TouchAction,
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
const BUS_VIRTUAL: u16 = 0x06;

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

struct UinputDevice {
    fd: c_int,
}

impl UinputDevice {
    fn open() -> Option<Self> {
        let fd = open_uinput()?;

        // SAFETY: `fd` is an open `/dev/uinput` descriptor; ioctl configures supported event bits.
        unsafe {
            if libc::ioctl(fd, UI_SET_EVBIT, c_int::from(EV_SYN)) < 0
                || libc::ioctl(fd, UI_SET_EVBIT, c_int::from(EV_KEY)) < 0
                || libc::ioctl(fd, UI_SET_EVBIT, c_int::from(EV_REL)) < 0
            {
                let _ = libc::close(fd);
                return None;
            }

            for rel in [REL_X, REL_Y, REL_WHEEL, REL_HWHEEL] {
                if libc::ioctl(fd, UI_SET_RELBIT, c_int::from(rel)) < 0 {
                    let _ = libc::close(fd);
                    return None;
                }
            }

            for btn in [BTN_LEFT, BTN_RIGHT, BTN_MIDDLE] {
                if libc::ioctl(fd, UI_SET_KEYBIT, c_int::from(btn)) < 0 {
                    let _ = libc::close(fd);
                    return None;
                }
            }

            for key in 1..=248 {
                let _ = libc::ioctl(fd, UI_SET_KEYBIT, key as c_int);
            }

            let mut setup = UinputSetup {
                id: InputId { bustype: BUS_USB, vendor: 0x1d6b, product: 0x0104, version: 1 },
                name: [0u8; 80],
                ff_effects_max: 0,
            };
            let dev_name = b"NectarLink Virtual Input";
            setup.name[..dev_name.len()].copy_from_slice(dev_name);

            if libc::ioctl(fd, UI_DEV_SETUP, &setup) < 0 || libc::ioctl(fd, UI_DEV_CREATE) < 0 {
                let _ = libc::close(fd);
                return None;
            }
        }

        Some(Self { fd })
    }

    fn emit(&self, type_: u16, code: u16, value: i32) -> bool {
        let ev = InputEvent { tv_sec: 0, tv_usec: 0, type_, code, value };
        let size = std::mem::size_of::<InputEvent>();
        // SAFETY: `ev` is a repr(C) `input_event` struct written atomically to `self.fd`.
        let written = unsafe { libc::write(self.fd, (&raw const ev).cast::<c_void>(), size) };
        written == size as isize
    }

    fn syn(&self) -> bool {
        self.emit(EV_SYN, SYN_REPORT, 0)
    }

    fn move_relative(&self, dx: i32, dy: i32) -> bool {
        let mut ok = true;
        if dx != 0 {
            ok &= self.emit(EV_REL, REL_X, dx);
        }
        if dy != 0 {
            ok &= self.emit(EV_REL, REL_Y, dy);
        }
        ok && self.syn()
    }

    fn button(&self, btn: u16, down: bool) -> bool {
        self.emit(EV_KEY, btn, i32::from(down)) && self.syn()
    }

    fn scroll(&self, nx: i32, ny: i32) -> bool {
        let mut ok = true;
        if ny != 0 {
            // In evdev, positive REL_WHEEL is scroll up; our `ny > 0` is scroll down.
            ok &= self.emit(EV_REL, REL_WHEEL, -ny);
        }
        if nx != 0 {
            ok &= self.emit(EV_REL, REL_HWHEEL, nx);
        }
        ok && self.syn()
    }

    fn key_combo(&self, keycode: u16, mods: &[u16]) -> bool {
        let mut ok = true;
        for &m in mods {
            ok &= self.emit(EV_KEY, m, 1);
        }
        ok &= self.emit(EV_KEY, keycode, 1);
        ok &= self.syn();
        ok &= self.emit(EV_KEY, keycode, 0);
        for &m in mods.iter().rev() {
            ok &= self.emit(EV_KEY, m, 0);
        }
        ok && self.syn()
    }
}

impl Drop for UinputDevice {
    fn drop(&mut self) {
        if self.fd >= 0 {
            // SAFETY: `self.fd` is a valid uinput descriptor owned by `self`.
            unsafe {
                let _ = libc::ioctl(self.fd, UI_DEV_DESTROY);
                let _ = libc::close(self.fd);
            }
        }
    }
}

fn with_uinput<F: FnOnce(&UinputDevice) -> bool>(f: F) -> bool {
    static UINPUT: OnceLock<Mutex<Option<UinputDevice>>> = OnceLock::new();
    let mutex = UINPUT.get_or_init(|| Mutex::new(UinputDevice::open()));
    let guard = mutex.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().is_some_and(f)
}

/// A uinput pointer that goes straight to a point on the screen, for
/// Gamescope's Game Mode: Gamescope takes input only from devices, through
/// libinput, so XTest moves just one Xwayland's pointer and there's no
/// RemoteDesktop portal. Its axes count the screen's pixels, because
/// Gamescope reads an absolute device's values as pixels and pins any
/// larger range to the corner (ValveSoftware/gamescope#2458).
struct UinputPointer {
    fd: c_int,
    screen: (i32, i32),
    /// The point it last went to.
    last: std::cell::Cell<Option<(i32, i32)>>,
}

impl UinputPointer {
    fn open(screen: (i32, i32)) -> Option<Self> {
        let pointer = Self { fd: open_uinput()?, screen, last: std::cell::Cell::new(None) };
        pointer.set_up().then_some(pointer)
    }

    fn set_up(&self) -> bool {
        let ioctl_int = |request: c_ulong, value: u16| {
            // SAFETY: `self.fd` is an open uinput descriptor; these requests take an int.
            unsafe { libc::ioctl(self.fd, request, c_int::from(value)) >= 0 }
        };
        let axis = |code: u16, pixels: i32| {
            let setup = UinputAbsSetup {
                code,
                absinfo: AbsInfo {
                    value: 0,
                    minimum: 0,
                    maximum: axis_max(pixels),
                    fuzz: 0,
                    flat: 0,
                    resolution: 0,
                },
            };
            // SAFETY: `setup` is a repr(C) `struct uinput_abs_setup` that outlives the call.
            ioctl_int(UI_SET_ABSBIT, code) && unsafe { libc::ioctl(self.fd, UI_ABS_SETUP, &setup) >= 0 }
        };
        // Mouse buttons make it a mouse with absolute axes to udev and
        // libinput (as a virtual machine's tablet is), not a touchscreen.
        let capable = [EV_SYN, EV_KEY, EV_ABS].into_iter().all(|ev| ioctl_int(UI_SET_EVBIT, ev))
            && [BTN_LEFT, BTN_RIGHT, BTN_MIDDLE].into_iter().all(|btn| ioctl_int(UI_SET_KEYBIT, btn))
            && axis(ABS_X, self.screen.0)
            && axis(ABS_Y, self.screen.1);
        if !capable {
            return false;
        }
        let mut setup = UinputSetup {
            id: InputId { bustype: BUS_VIRTUAL, vendor: 0x1d6b, product: 0x0106, version: 1 },
            name: [0u8; 80],
            ff_effects_max: 0,
        };
        let name = b"NectarLink Virtual Pointer";
        setup.name[..name.len()].copy_from_slice(name);
        // SAFETY: `setup` is a repr(C) `struct uinput_setup` that outlives the call.
        unsafe { libc::ioctl(self.fd, UI_DEV_SETUP, &setup) >= 0 && libc::ioctl(self.fd, UI_DEV_CREATE) >= 0 }
    }

    fn write(&self, events: &[(u16, u16, i32)]) -> bool {
        let frames: Vec<InputEvent> = events
            .iter()
            .map(|&(type_, code, value)| InputEvent { tv_sec: 0, tv_usec: 0, type_, code, value })
            .collect();
        let size = std::mem::size_of_val(frames.as_slice());
        // SAFETY: `frames` is a slice of repr(C) `input_event`s, `size` bytes long.
        let written = unsafe { libc::write(self.fd, frames.as_ptr().cast::<c_void>(), size) };
        written == size as isize
    }

    fn move_to(&self, x: i32, y: i32) -> bool {
        // The kernel drops a value an axis already has, but another device
        // may have moved the pointer since: step off the point and back.
        if self.last.get() == Some((x, y)) {
            let off = if x > 0 { x - 1 } else { x + 1 };
            if !self.write(&[(EV_ABS, ABS_X, off), (EV_SYN, SYN_REPORT, 0)]) {
                return false;
            }
        }
        let moved = self.write(&[(EV_ABS, ABS_X, x), (EV_ABS, ABS_Y, y), (EV_SYN, SYN_REPORT, 0)]);
        self.last.set(moved.then_some((x, y)));
        moved
    }

    /// Moves to `(x, y)`, then presses or lets go of `button` there: two
    /// reports from one device, so the press can't land before the move.
    fn press_at(&self, x: i32, y: i32, button: u16, down: bool) -> bool {
        self.move_to(x, y) && self.write(&[(EV_KEY, button, i32::from(down)), (EV_SYN, SYN_REPORT, 0)])
    }
}

/// The last value of an axis that counts `pixels` pixels: the last pixel
/// [`normalized_to_pixels`] gives.
fn axis_max(pixels: i32) -> i32 {
    (pixels - 1).max(1)
}

impl Drop for UinputPointer {
    fn drop(&mut self) {
        // SAFETY: `self.fd` is a uinput descriptor owned by `self`.
        unsafe {
            let _ = libc::ioctl(self.fd, UI_DEV_DESTROY);
            let _ = libc::close(self.fd);
        }
    }
}

static UINPUT_POINTER: Mutex<Option<UinputPointer>> = Mutex::new(None);

/// Uses the uinput pointer for a `screen` of this size, made again when the
/// screen's size changes.
fn with_uinput_pointer(screen: (i32, i32), f: impl FnOnce(&UinputPointer) -> bool) -> bool {
    let mut pointer = UINPUT_POINTER.lock().unwrap_or_else(|e| e.into_inner());
    if pointer.as_ref().is_none_or(|p| p.screen != screen) {
        // The old device goes before the new one comes.
        *pointer = None;
        *pointer = UinputPointer::open(screen);
    }
    pointer.as_ref().is_some_and(f)
}

/// Whether this is Gamescope's own session (Steam's Game Mode), found once.
fn gamescope_session() -> bool {
    static SESSION: OnceLock<bool> = OnceLock::new();
    *SESSION.get_or_init(super::gamescope::session)
}

/// Makes Gamescope's uinput pointer ahead of the first tap, as sharing its
/// screen starts: libinput only reads a new device once udev has announced
/// it, and the events before that are lost.
pub(crate) fn prepare_gamescope_pointer() {
    if gamescope_session() {
        let _ = with_uinput_pointer(display_dimensions(), |_| true);
    }
}

/// One way a tap from the phone's view of the screen reaches this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TouchPath {
    /// The uinput pointer moves there and presses (Gamescope's Game Mode).
    UinputPointer,
    /// XTest moves there and presses (X11).
    XTest,
    /// xdotool moves there and presses (X11).
    Xdotool,
    /// A move, then a press, each by the first backend that takes it.
    MoveThenPress,
}

/// The ways a tap is tried, in order. Gamescope reads only input devices, so
/// its session tries the uinput pointer first; the rest is as on any desktop.
fn touch_paths(gamescope: bool, wayland: bool) -> Vec<TouchPath> {
    let mut paths = Vec::with_capacity(4);
    if gamescope {
        paths.push(TouchPath::UinputPointer);
    }
    if !wayland {
        paths.extend([TouchPath::XTest, TouchPath::Xdotool]);
    }
    paths.push(TouchPath::MoveThenPress);
    paths
}

fn evdev_button_code(button: MouseButton) -> u16 {
    match button {
        MouseButton::Left => BTN_LEFT,
        MouseButton::Right => BTN_RIGHT,
        MouseButton::Middle => BTN_MIDDLE,
    }
}

pub(crate) fn evdev_key_for_mod(m: KeyMod) -> u16 {
    match m {
        KeyMod::Ctrl => 29,  // KEY_LEFTCTRL
        KeyMod::Shift => 42, // KEY_LEFTSHIFT
        KeyMod::Alt => 56,   // KEY_LEFTALT
        KeyMod::Win => 125,  // KEY_LEFTMETA
    }
}

/// Maps a named X11 keysym (as returned by [`resolve_key`]) to a Linux evdev `KEY_*` code.
/// Letters and digits aren't here: where they are depends on the layout ([`key_code_for_sym`]).
pub(crate) fn evdev_key_for_sym(sym: &str) -> Option<u16> {
    let code = match sym {
        "Escape" => 1,
        "Super_L" => 125,
        "BackSpace" => 14,
        "Tab" => 15,
        "Return" => 28,
        "space" => 57,
        "F1" => 59,
        "F2" => 60,
        "F3" => 61,
        "F4" => 62,
        "F5" => 63,
        "F6" => 64,
        "F7" => 65,
        "F8" => 66,
        "F9" => 67,
        "F10" => 68,
        "F11" => 87,
        "F12" => 88,
        "Print" => 99,
        "Home" => 102,
        "Up" => 103,
        "Prior" => 104,
        "Left" => 105,
        "Right" => 106,
        "End" => 107,
        "Down" => 108,
        "Next" => 109,
        "Insert" => 110,
        "Delete" => 111,
        "XF86AudioMute" => 113,
        "XF86AudioLowerVolume" => 114,
        "XF86AudioRaiseVolume" => 115,
        "XF86AudioNext" => 163,
        "XF86AudioPlay" => 164,
        "XF86AudioPrev" => 165,
        _ => return None,
    };
    Some(code)
}

/// The modifier keys a [`KeyPress`](super::keymap::KeyPress) needs held.
fn press_mods(press: &super::keymap::KeyPress) -> Vec<u16> {
    let mut mods = Vec::with_capacity(2);
    if press.shift {
        mods.push(evdev_key_for_mod(KeyMod::Shift));
    }
    if press.altgr {
        mods.push(super::keymap::KEY_RIGHTALT);
    }
    mods
}

/// The evdev key for a shortcut's key name. Named keys (arrows, F-keys,
/// Enter) are in the same place on every layout; a letter isn't (Z is
/// where Y is on a German keyboard), so letters go through the user's
/// layout, and without a known layout there is no key code to send.
fn key_code_for_sym(sym: &str) -> Option<u16> {
    let mut chars = sym.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) => {
            super::keymap::current()?.press_for(ch).filter(|p| !p.shift && !p.altgr).map(|p| p.code)
        }
        _ => evdev_key_for_sym(sym),
    }
}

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

// ---- Wayland `org.freedesktop.portal.RemoteDesktop` backend ----
pub(crate) struct RemoteDesktopPortal {
    conn: zbus::blocking::Connection,
    session_path: zbus::zvariant::OwnedObjectPath,
    stream: Option<(u32, i32, i32)>,
    // Independent of the standalone pointer; None also prevents late input after a switch.
    screencast_pointer: Mutex<Option<InputState>>,
}

impl RemoteDesktopPortal {
    pub(crate) fn for_screencast(
        conn: zbus::blocking::Connection,
        session_path: zbus::zvariant::OwnedObjectPath,
        stream: Option<(u32, (u32, u32))>,
    ) -> Self {
        // ScreenCast dimensions come from positive i32 values.
        let stream = stream.map(|(node_id, (width, height))| (node_id, width as i32, height as i32));
        Self {
            conn,
            session_path,
            stream,
            screencast_pointer: Mutex::new(stream.map(|_| InputState::default())),
        }
    }

    fn connect(declined: &mut bool) -> Option<Self> {
        let conn = zbus::blocking::connection::Builder::session()
            .ok()?
            .method_timeout(std::time::Duration::from_secs(5))
            .build()
            .ok()?;
        if !super::dbus_name_has_owner(&conn, "org.freedesktop.portal.Desktop") {
            return None;
        }
        let mut iter = super::portal_responses(&conn)?;

        let pid = std::process::id();
        let session_token = format!("nectarlink_rd_sess_{pid}");
        let create_token = format!("nectarlink_rd_create_{pid}");

        let mut create_opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        create_opts.insert("handle_token", zbus::zvariant::Value::from(create_token));
        create_opts.insert("session_handle_token", zbus::zvariant::Value::from(session_token));

        let create_reply = conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "CreateSession",
                &(&create_opts,),
            )
            .ok()?;
        let mut response = |reply: &zbus::Message| {
            let (code, results) = super::portal_response(&conn, &mut iter, reply)?;
            *declined = code == 1;
            (code == 0).then_some(results)
        };
        let create_results = response(&create_reply)?;
        let session_str =
            create_results.get("session_handle").and_then(|v| <&str>::try_from(v).ok())?.to_owned();
        let session_path = zbus::zvariant::OwnedObjectPath::try_from(session_str).ok()?;

        // SelectDevices: types = 3 (1 = KEYBOARD | 2 = POINTER).
        let select_token = format!("nectarlink_rd_select_{pid}");
        let mut select_opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        select_opts.insert("handle_token", zbus::zvariant::Value::from(select_token));
        select_opts.insert("types", zbus::zvariant::Value::U32(3));

        let select_reply = conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "SelectDevices",
                &(&session_path, &select_opts),
            )
            .ok()?;
        response(&select_reply)?;

        // Start session.
        let start_token = format!("nectarlink_rd_start_{pid}");
        let mut start_opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        start_opts.insert("handle_token", zbus::zvariant::Value::from(start_token));

        let start_reply = conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "Start",
                &(&session_path, "", &start_opts),
            )
            .ok()?;
        response(&start_reply)?;

        Some(Self { conn, session_path, stream: None, screencast_pointer: Mutex::new(None) })
    }

    fn move_relative(&self, dx: f64, dy: f64) -> bool {
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        self.conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "NotifyPointerMotion",
                &(&self.session_path, &opts, dx, dy),
            )
            .is_ok()
    }

    fn move_absolute(&self, x: f32, y: f32, width: i32, height: i32) -> bool {
        let (stream, width, height) = self.stream.unwrap_or((0, width, height));
        let (x, y) = normalized_to_pixels(x, y, width, height);
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        self.conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "NotifyPointerMotionAbsolute",
                &(&self.session_path, &opts, stream, f64::from(x), f64::from(y)),
            )
            .is_ok()
    }

    /// Keeps motion and the following action on the same portal, without global fallbacks.
    pub(crate) fn screencast_pointer(&self, input: MirrorInput, allowed: impl FnOnce() -> bool + Send) {
        super::non_tokio(|| {
            let mut pointer = self.screencast_pointer.lock().unwrap_or_else(|e| e.into_inner());
            let (Some(state), Some((_, width, height))) = (pointer.as_mut(), self.stream) else { return };
            if !allowed() {
                return;
            }
            let left = i32::from(BTN_LEFT);
            match input {
                // One pointer, as everywhere on this PC (`mirror.touch.multi` isn't offered).
                MirrorInput::Touch { action, x, y, pointer: 0 } => match action {
                    TouchAction::Down if !state.held_left && self.move_absolute(x, y, width, height) => {
                        // A failed reply can still mean the down event was sent.
                        state.held_left = true;
                        self.button(left, true);
                    }
                    TouchAction::Move if state.held_left => {
                        self.move_absolute(x, y, width, height);
                    }
                    TouchAction::Up if state.held_left => {
                        self.move_absolute(x, y, width, height);
                        state.held_left = !self.button(left, false);
                    }
                    _ => {}
                },
                MirrorInput::Scroll { x, y, dx, dy } => {
                    let (nx, ny) = state.accumulate_scroll(dx, dy);
                    if (nx != 0 || ny != 0) && self.move_absolute(x, y, width, height) {
                        self.scroll(nx, ny);
                    }
                }
                _ => {}
            }
        });
    }

    /// Releases an in-progress touch. Retiring a capture also disables its pointer binding.
    pub(crate) fn reset_screencast_pointer(&self, retire: bool) -> bool {
        super::non_tokio(|| {
            let mut pointer = self.screencast_pointer.lock().unwrap_or_else(|e| e.into_inner());
            let Some(state) = pointer.as_mut() else { return true };
            let released = !state.held_left || self.button(i32::from(BTN_LEFT), false);
            if retire {
                *pointer = None;
            } else if released {
                *state = InputState::default();
            }
            released
        })
    }

    fn button(&self, evdev_btn: i32, down: bool) -> bool {
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        let state: u32 = u32::from(down);
        self.conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "NotifyPointerButton",
                &(&self.session_path, &opts, evdev_btn, state),
            )
            .is_ok()
    }

    fn scroll(&self, nx: i32, ny: i32) -> bool {
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        let mut ok = true;
        if ny != 0 {
            ok &= self
                .conn
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.RemoteDesktop"),
                    "NotifyPointerAxisDiscrete",
                    &(&self.session_path, &opts, 0u32, ny),
                )
                .is_ok();
        }
        if nx != 0 {
            ok &= self
                .conn
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.RemoteDesktop"),
                    "NotifyPointerAxisDiscrete",
                    &(&self.session_path, &opts, 1u32, nx),
                )
                .is_ok();
        }
        ok
    }

    fn keycode(&self, evdev_key: i32, down: bool) -> bool {
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        let state: u32 = u32::from(down);
        self.conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "NotifyKeyboardKeycode",
                &(&self.session_path, &opts, evdev_key, state),
            )
            .is_ok()
    }

    fn keysym(&self, keysym: i32, down: bool) -> bool {
        let opts: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        let state: u32 = u32::from(down);
        self.conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.RemoteDesktop"),
                "NotifyKeyboardKeysym",
                &(&self.session_path, &opts, keysym, state),
            )
            .is_ok()
    }
}

#[derive(Clone)]
enum InputPortal {
    Standalone,
    Screencast(Option<Arc<RemoteDesktopPortal>>),
}

thread_local! {
    static INPUT_PORTAL: RefCell<InputPortal> = const { RefCell::new(InputPortal::Standalone) };
}

/// Uses the screen sharing grant for this event without opening a second
/// portal dialog or moving the standalone remote's pointer to another screen.
pub(crate) fn with_screencast_input(portal: Option<Arc<RemoteDesktopPortal>>, f: impl FnOnce()) {
    struct Restore(InputPortal);

    impl Drop for Restore {
        fn drop(&mut self) {
            INPUT_PORTAL.replace(std::mem::replace(&mut self.0, InputPortal::Standalone));
        }
    }

    let _restore = Restore(INPUT_PORTAL.replace(InputPortal::Screencast(portal)));
    f();
}

fn with_wayland_portal<F: FnOnce(&RemoteDesktopPortal) -> bool + Send>(f: F) -> bool {
    if !has_wayland_display() {
        return false;
    }
    match INPUT_PORTAL.with(|portal| portal.borrow().clone()) {
        InputPortal::Screencast(portal) => portal.as_deref().is_some_and(|p| super::non_tokio(|| f(p))),
        InputPortal::Standalone => super::non_tokio(|| standalone_portal().is_some_and(f)),
    }
}

static PORTAL: OnceLock<RemoteDesktopPortal> = OnceLock::new();

fn standalone_portal() -> Option<&'static RemoteDesktopPortal> {
    use std::time::{Duration, Instant};
    static RETRY: Mutex<Option<Instant>> = Mutex::new(None);
    if let Some(portal) = PORTAL.get() {
        return Some(portal);
    }
    // Don't queue gestures behind a consent prompt or prompt again on every move.
    let mut retry = RETRY.try_lock().ok()?;
    if retry.is_some_and(|at| at > Instant::now()) {
        return None;
    }
    if PORTAL.get().is_none() {
        let mut declined = false;
        if let Some(portal) = RemoteDesktopPortal::connect(&mut declined) {
            let _ = PORTAL.set(portal);
        } else {
            let delay = if declined { 30 * 60 } else { 60 };
            *retry = Some(Instant::now() + Duration::from_secs(delay));
        }
    }
    PORTAL.get()
}

fn has_remote_desktop_portal() -> bool {
    super::non_tokio(|| {
        let Ok(conn) = zbus::blocking::Connection::session() else {
            return false;
        };
        if !super::dbus_name_has_owner(&conn, "org.freedesktop.portal.Desktop") {
            return false;
        }
        let Ok(msg) = conn.call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.freedesktop.portal.RemoteDesktop", "AvailableDeviceTypes"),
        ) else {
            return false;
        };
        if let Ok(val) = msg.body().deserialize::<zbus::zvariant::OwnedValue>()
            && let Ok(types) = u32::try_from(val)
        {
            return types != 0;
        }
        true
    })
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
        *guard = Some(display);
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
        && (has_executable_in_path("ydotool")
            || has_executable_in_path("wtype")
            || has_remote_desktop_portal())
    {
        return true;
    }
    false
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

    fn take_held_and_reset(&mut self) -> (bool, bool, bool) {
        let held = (self.held_left, self.held_right, self.held_middle);
        self.held_left = false;
        self.held_right = false;
        self.held_middle = false;
        self.move_rem_x = 0.0;
        self.move_rem_y = 0.0;
        self.scroll_rem_x = 0.0;
        self.scroll_rem_y = 0.0;
        held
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

/// Moves the mouse cursor relatively by `(dx, dy)` pixels, keeping sub-pixel
/// fractions for the next move.
pub fn move_relative(dx: f32, dy: f32) {
    if !dx.is_finite() || !dy.is_finite() {
        return;
    }
    let (ix, iy) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        s.accumulate_move(dx, dy)
    };
    if ix == 0 && iy == 0 {
        return;
    }
    if with_uinput(|u| u.move_relative(ix, iy)) {
        return;
    }
    if with_wayland_portal(|p| p.move_relative(f64::from(ix), f64::from(iy))) {
        return;
    }
    let sx = ix.to_string();
    let sy = iy.to_string();
    if has_wayland_display() && run_quiet("ydotool", &["mousemove", "-x", &sx, "-y", &sy]) {
        return;
    }
    if with_xtest(|api, dpy| unsafe {
        let _ = (api.fake_relative_motion)(dpy, ix, iy, 0);
    }) {
        return;
    }
    if !run_quiet("xdotool", &["mousemove_relative", "--", &sx, &sy]) {
        let _ = run_quiet("ydotool", &["mousemove", "-x", &sx, "-y", &sy]);
    }
}

/// The main screen's size in pixels, where another PC's mouse moves (D432).
pub fn main_screen_size() -> Option<(i32, i32)> {
    let (w, h) = display_dimensions();
    (w > 0 && h > 0).then_some((w, h))
}

/// Moves the cursor to `(x, y)` (`0.0..=1.0`) of the main screen (D432).
pub fn move_to_main(x: f32, y: f32) {
    move_absolute(x, y);
}

/// Moves the mouse cursor to normalized coordinates `(x, y)` on the primary
/// display (`0.0..=1.0`).
pub fn move_absolute(x: f32, y: f32) {
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    let (w, h) = display_dimensions();
    let (px, py) = normalized_to_pixels(x, y, w, h);
    if gamescope_session() && with_uinput_pointer((w, h), |p| p.move_to(px, py)) {
        return;
    }
    if with_wayland_portal(|p| p.move_absolute(x, y, w, h)) {
        return;
    }
    let sx = px.to_string();
    let sy = py.to_string();
    if has_wayland_display() && run_quiet("ydotool", &["mousemove", "--absolute", "-x", &sx, "-y", &sy]) {
        return;
    }
    if with_xtest(|api, dpy| unsafe {
        let _ = (api.fake_motion)(dpy, -1, px, py, 0);
    }) {
        return;
    }
    if !run_quiet("xdotool", &["mousemove", "--", &sx, &sy]) {
        let _ = run_quiet("ydotool", &["mousemove", "--absolute", "-x", &sx, "-y", &sy]);
    }
}

/// Injects a normalized touch event (`0.0..=1.0`) from reverse PC mirroring as
/// absolute mouse movement + left button press/release.
pub fn mirror_touch(action: TouchAction, x: f32, y: f32) {
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    let down = match action {
        TouchAction::Move => {
            move_absolute(x, y);
            return;
        }
        TouchAction::Down => true,
        TouchAction::Up => false,
    };
    if let Ok(mut s) = STATE.lock() {
        s.held_left = down;
    }
    let (w, h) = display_dimensions();
    let (px, py) = normalized_to_pixels(x, y, w, h);
    let sx = px.to_string();
    let sy = py.to_string();
    for path in touch_paths(gamescope_session(), has_wayland_display()) {
        let done = match path {
            TouchPath::UinputPointer => with_uinput_pointer((w, h), |p| p.press_at(px, py, BTN_LEFT, down)),
            TouchPath::XTest => with_xtest(|api, dpy| unsafe {
                let _ = (api.fake_motion)(dpy, -1, px, py, 0);
                let _ = (api.fake_button)(dpy, 1, c_int::from(down), 0);
            }),
            TouchPath::Xdotool => {
                let button = if down { "mousedown" } else { "mouseup" };
                run_quiet("xdotool", &["mousemove", "--", &sx, &sy, button, "1"])
            }
            TouchPath::MoveThenPress => {
                move_absolute(x, y);
                mouse_button(MouseButton::Left, if down { ButtonAction::Down } else { ButtonAction::Up });
                true
            }
        };
        if done {
            return;
        }
    }
}

fn x11_button_num(button: MouseButton) -> c_uint {
    match button {
        MouseButton::Left => 1,
        MouseButton::Middle => 2,
        MouseButton::Right => 3,
    }
}

fn xdotool_button_id(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Left => "1",
        MouseButton::Middle => "2",
        MouseButton::Right => "3",
    }
}

/// Presses, releases or clicks a mouse button.
pub fn mouse_button(button: MouseButton, action: ButtonAction) {
    {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        s.record_button(button, action);
    }
    let evdev_btn = evdev_button_code(button);
    if with_uinput(|u| match action {
        ButtonAction::Click => u.button(evdev_btn, true) && u.button(evdev_btn, false),
        ButtonAction::Down => u.button(evdev_btn, true),
        ButtonAction::Up => u.button(evdev_btn, false),
    }) {
        return;
    }
    if with_wayland_portal(|p| match action {
        ButtonAction::Click => p.button(i32::from(evdev_btn), true) && p.button(i32::from(evdev_btn), false),
        ButtonAction::Down => p.button(i32::from(evdev_btn), true),
        ButtonAction::Up => p.button(i32::from(evdev_btn), false),
    }) {
        return;
    }
    let ydo_code = match (button, action) {
        (MouseButton::Left, ButtonAction::Click) => "0xC0",
        (MouseButton::Left, ButtonAction::Down) => "0x40",
        (MouseButton::Left, ButtonAction::Up) => "0x80",
        (MouseButton::Right, ButtonAction::Click) => "0xC1",
        (MouseButton::Right, ButtonAction::Down) => "0x41",
        (MouseButton::Right, ButtonAction::Up) => "0x81",
        (MouseButton::Middle, ButtonAction::Click) => "0xC2",
        (MouseButton::Middle, ButtonAction::Down) => "0x42",
        (MouseButton::Middle, ButtonAction::Up) => "0x82",
    };
    if has_wayland_display() && run_quiet("ydotool", &["click", ydo_code]) {
        return;
    }
    let btn_num = x11_button_num(button);
    if with_xtest(|api, dpy| unsafe {
        match action {
            ButtonAction::Click => {
                let _ = (api.fake_button)(dpy, btn_num, 1, 0);
                let _ = (api.fake_button)(dpy, btn_num, 0, 0);
            }
            ButtonAction::Down => {
                let _ = (api.fake_button)(dpy, btn_num, 1, 0);
            }
            ButtonAction::Up => {
                let _ = (api.fake_button)(dpy, btn_num, 0, 0);
            }
        }
    }) {
        return;
    }
    let btn = xdotool_button_id(button);
    let subcmd = match action {
        ButtonAction::Click => "click",
        ButtonAction::Down => "mousedown",
        ButtonAction::Up => "mouseup",
    };
    if !run_quiet("xdotool", &[subcmd, btn]) {
        let _ = run_quiet("ydotool", &["click", ydo_code]);
    }
}

/// Releases any mouse buttons still held down by remote input.
pub fn release_held_buttons() {
    let (left, right, middle) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        s.take_held_and_reset()
    };
    if !left && !right && !middle {
        return;
    }
    // A tap in Gamescope's session presses the uinput pointer's button. The
    // kernel drops a release for a button that isn't down, so this is safe
    // whichever device pressed it, and the other backends still run.
    if let Some(pointer) = UINPUT_POINTER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let held = [(left, BTN_LEFT), (middle, BTN_MIDDLE), (right, BTN_RIGHT)];
        let mut events: Vec<_> =
            held.into_iter().filter(|&(down, _)| down).map(|(_, btn)| (EV_KEY, btn, 0)).collect();
        events.push((EV_SYN, SYN_REPORT, 0));
        let _ = pointer.write(&events);
    }
    if with_uinput(|u| {
        let mut ok = true;
        if left {
            ok &= u.button(BTN_LEFT, false);
        }
        if middle {
            ok &= u.button(BTN_MIDDLE, false);
        }
        if right {
            ok &= u.button(BTN_RIGHT, false);
        }
        ok
    }) {
        return;
    }
    if PORTAL.get().is_some_and(|p| {
        super::non_tokio(|| {
            let mut ok = true;
            if left {
                ok &= p.button(i32::from(BTN_LEFT), false);
            }
            if middle {
                ok &= p.button(i32::from(BTN_MIDDLE), false);
            }
            if right {
                ok &= p.button(i32::from(BTN_RIGHT), false);
            }
            ok
        })
    }) {
        return;
    }
    if has_wayland_display() {
        let mut handled = true;
        if left {
            handled &= run_quiet("ydotool", &["click", "0x80"]);
        }
        if middle {
            handled &= run_quiet("ydotool", &["click", "0x82"]);
        }
        if right {
            handled &= run_quiet("ydotool", &["click", "0x81"]);
        }
        if handled {
            return;
        }
    }
    if !has_wayland_display()
        && with_xtest(|api, dpy| unsafe {
            if left {
                let _ = (api.fake_button)(dpy, 1, 0, 0);
            }
            if middle {
                let _ = (api.fake_button)(dpy, 2, 0, 0);
            }
            if right {
                let _ = (api.fake_button)(dpy, 3, 0, 0);
            }
        })
    {
        return;
    }
    if left && !run_quiet("xdotool", &["mouseup", "1"]) {
        let _ = run_quiet("ydotool", &["click", "0x80"]);
    }
    if middle && !run_quiet("xdotool", &["mouseup", "2"]) {
        let _ = run_quiet("ydotool", &["click", "0x82"]);
    }
    if right && !run_quiet("xdotool", &["mouseup", "3"]) {
        let _ = run_quiet("ydotool", &["click", "0x81"]);
    }
}

/// Scrolls the mouse wheel smoothly (`dy > 0` scrolls down, `dx > 0` scrolls right).
pub fn scroll(dx: f32, dy: f32) {
    if !dx.is_finite() || !dy.is_finite() {
        return;
    }
    let (nx, ny) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        s.accumulate_scroll(dx, dy)
    };
    if nx == 0 && ny == 0 {
        return;
    }
    if with_uinput(|u| u.scroll(nx, ny)) {
        return;
    }
    if with_wayland_portal(|p| p.scroll(nx, ny)) {
        return;
    }
    if has_wayland_display() {
        let mut ydo_ok = true;
        if ny != 0 {
            let wheel_y = (-ny).to_string();
            ydo_ok &= run_quiet("ydotool", &["mousemove", "--wheel", "-x", "0", "-y", &wheel_y]);
        }
        if nx != 0 {
            let wheel_x = nx.to_string();
            ydo_ok &= run_quiet("ydotool", &["mousemove", "--wheel", "-x", &wheel_x, "-y", "0"]);
        }
        if ydo_ok {
            return;
        }
    }
    if with_xtest(|api, dpy| unsafe {
        if ny != 0 {
            let btn: c_uint = if ny > 0 { 5 } else { 4 };
            for _ in 0..ny.unsigned_abs() {
                let _ = (api.fake_button)(dpy, btn, 1, 0);
                let _ = (api.fake_button)(dpy, btn, 0, 0);
            }
        }
        if nx != 0 {
            let btn: c_uint = if nx > 0 { 7 } else { 6 };
            for _ in 0..nx.unsigned_abs() {
                let _ = (api.fake_button)(dpy, btn, 1, 0);
                let _ = (api.fake_button)(dpy, btn, 0, 0);
            }
        }
    }) {
        return;
    }
    if ny != 0 {
        // X11 button 4 = wheel up, button 5 = wheel down.
        let btn = if ny > 0 { "5" } else { "4" };
        let count = ny.unsigned_abs().to_string();
        if !run_quiet("xdotool", &["click", "--repeat", &count, "--delay", "1", btn]) {
            let wheel_y = (-ny).to_string();
            let _ = run_quiet("ydotool", &["mousemove", "--wheel", "-x", "0", "-y", &wheel_y]);
        }
    }
    if nx != 0 {
        // X11 button 6 = wheel left, button 7 = wheel right.
        let btn = if nx > 0 { "7" } else { "6" };
        let count = nx.unsigned_abs().to_string();
        if !run_quiet("xdotool", &["click", "--repeat", &count, "--delay", "1", btn]) {
            let wheel_x = nx.to_string();
            let _ = run_quiet("ydotool", &["mousemove", "--wheel", "-x", &wheel_x, "-y", "0"]);
        }
    }
}

/// Types arbitrary Unicode text (filtering carriage returns `\r`) without
/// exposing the text on any subprocess command line (`ps` / `/proc/<pid>/cmdline`).
pub fn type_text(text: &str) {
    let cleaned: String = text.chars().filter(|&c| c != '\r').collect();
    if cleaned.is_empty() {
        return;
    }

    // 1. `/dev/uinput`, pressing the keys that type each character on the
    //    user's layout. Without a known layout, skip it: a guessed layout
    //    types the wrong characters.
    let presses: Option<Vec<super::keymap::KeyPress>> =
        super::keymap::current().and_then(|km| cleaned.chars().map(|ch| km.press_for(ch)).collect());
    if let Some(ref presses) = presses
        && with_uinput(|u| presses.iter().all(|p| u.key_combo(p.code, &press_mods(p))))
    {
        return;
    }

    // 2. On Wayland, try `org.freedesktop.portal.RemoteDesktop.NotifyKeyboardKeysym`.
    if with_wayland_portal(|p| {
        cleaned.chars().all(|ch| {
            let ks = char_to_x11_keysym(ch) as i32;
            p.keysym(ks, true) && p.keysym(ks, false)
        })
    }) {
        return;
    }

    // 3. On X11, try in-process XTest key injection when all characters map to keycodes.
    let mut xtest_typed = false;
    let _ = with_xtest(|api, dpy| unsafe {
        let shift_ks = (api.string_to_keysym)(c"Shift_L".as_ptr());
        let shift_kc = c_uint::from((api.keysym_to_keycode)(dpy, shift_ks));
        let mut steps: Vec<(c_uint, bool)> = Vec::with_capacity(cleaned.len());
        for ch in cleaned.chars() {
            let ks = c_ulong::from(char_to_x11_keysym(ch));
            let kc = (api.keysym_to_keycode)(dpy, ks);
            if kc == 0 {
                return;
            }
            let needs_shift = if let Some(kc_to_ks) = api.keycode_to_keysym {
                let unshifted = kc_to_ks(dpy, kc, 0);
                let shifted = kc_to_ks(dpy, kc, 1);
                unshifted != ks && shifted == ks
            } else {
                ch.is_ascii_uppercase()
                    || matches!(
                        ch,
                        '!' | '@'
                            | '#'
                            | '$'
                            | '%'
                            | '^'
                            | '&'
                            | '*'
                            | '('
                            | ')'
                            | '_'
                            | '+'
                            | '{'
                            | '}'
                            | '|'
                            | ':'
                            | '"'
                            | '<'
                            | '>'
                            | '?'
                            | '~'
                    )
            };
            steps.push((c_uint::from(kc), needs_shift));
        }
        for (kc, shift) in steps {
            if shift && shift_kc != 0 {
                let _ = (api.fake_key)(dpy, shift_kc, 1, 0);
            }
            let _ = (api.fake_key)(dpy, kc, 1, 0);
            let _ = (api.fake_key)(dpy, kc, 0, 0);
            if shift && shift_kc != 0 {
                let _ = (api.fake_key)(dpy, shift_kc, 0, 0);
            }
        }
        xtest_typed = true;
    });
    if xtest_typed {
        return;
    }

    // 4. Pipe text over stdin (`wtype -` or `xdotool type --file -`) so it is never on argv.
    if has_wayland_display() && run_with_stdin("wtype", &["-"], cleaned.as_bytes()) {
        return;
    }
    if !run_with_stdin(
        "xdotool",
        &["type", "--clearmodifiers", "--delay", "0", "--file", "-"],
        cleaned.as_bytes(),
    ) {
        let _ = run_with_stdin("wtype", &["-"], cleaned.as_bytes());
    }
}

/// Resolves a protocol key or shortcut name into `(keysym, extra_mods)`.
pub(crate) fn resolve_key(key: &str) -> Option<(String, &'static [KeyMod])> {
    const CTRL: &[KeyMod] = &[KeyMod::Ctrl];
    const WIN: &[KeyMod] = &[KeyMod::Win];
    const NONE: &[KeyMod] = &[];

    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (sym, mods): (&str, &'static [KeyMod]) = match lower.as_str() {
        "win" | "meta" => ("Super_L", NONE),
        "copy" => ("c", CTRL),
        "paste" => ("v", CTRL),
        "cut" => ("x", CTRL),
        "undo" => ("z", CTRL),
        "redo" => ("y", CTRL),
        "select_all" => ("a", CTRL),
        "task_view" => ("Tab", WIN),
        "enter" | "return" => ("Return", NONE),
        "backspace" => ("BackSpace", NONE),
        "tab" => ("Tab", NONE),
        "escape" | "esc" => ("Escape", NONE),
        "space" => ("space", NONE),
        "delete" | "del" => ("Delete", NONE),
        "insert" | "ins" => ("Insert", NONE),
        "up" => ("Up", NONE),
        "down" => ("Down", NONE),
        "left" => ("Left", NONE),
        "right" => ("Right", NONE),
        "home" => ("Home", NONE),
        "end" => ("End", NONE),
        "page_up" | "pageup" | "pgup" | "prior" => ("Prior", NONE),
        "page_down" | "pagedown" | "pgdn" | "next" => ("Next", NONE),
        "print" | "printscreen" | "sysrq" => ("Print", NONE),
        "f1" => ("F1", NONE),
        "f2" => ("F2", NONE),
        "f3" => ("F3", NONE),
        "f4" => ("F4", NONE),
        "f5" => ("F5", NONE),
        "f6" => ("F6", NONE),
        "f7" => ("F7", NONE),
        "f8" => ("F8", NONE),
        "f9" => ("F9", NONE),
        "f10" => ("F10", NONE),
        "f11" => ("F11", NONE),
        "f12" => ("F12", NONE),
        "volume_up" | "xf86audioraisevolume" => ("XF86AudioRaiseVolume", NONE),
        "volume_down" | "xf86audiolowervolume" => ("XF86AudioLowerVolume", NONE),
        "volume_mute" | "xf86audiomute" => ("XF86AudioMute", NONE),
        "play_pause" | "xf86audioplay" => ("XF86AudioPlay", NONE),
        "next_track" | "xf86audionext" => ("XF86AudioNext", NONE),
        "prev_track" | "xf86audioprev" => ("XF86AudioPrev", NONE),
        s if s.len() == 1 => {
            let b = s.as_bytes()[0];
            if b.is_ascii_lowercase() || b.is_ascii_digit() {
                return Some((s.to_owned(), NONE));
            }
            return None;
        }
        _ => return None,
    };
    Some((sym.to_owned(), mods))
}

fn mod_name(m: KeyMod) -> &'static str {
    match m {
        KeyMod::Ctrl => "ctrl",
        KeyMod::Alt => "alt",
        KeyMod::Shift => "shift",
        KeyMod::Win => "super",
    }
}

/// Formats an `xdotool key` combo string (e.g. `"ctrl+shift+k"` or `"super+Tab"`)
/// for a protocol key and modifier list.
pub(crate) fn format_xdotool_combo(key: &str, mods: &[KeyMod]) -> Option<String> {
    let (sym, preset_mods) = resolve_key(key)?;
    let mut all_mods: Vec<KeyMod> = Vec::with_capacity(4);
    for &m in preset_mods.iter().chain(mods.iter()) {
        if !all_mods.contains(&m) {
            all_mods.push(m);
        }
    }
    if all_mods.is_empty() {
        return Some(sym);
    }
    let mut parts: Vec<&str> = all_mods.iter().map(|&m| mod_name(m)).collect();
    parts.push(&sym);
    Some(parts.join("+"))
}

fn mod_x11_keysym_name(m: KeyMod) -> &'static CStr {
    match m {
        KeyMod::Ctrl => c"Control_L",
        KeyMod::Alt => c"Alt_L",
        KeyMod::Shift => c"Shift_L",
        KeyMod::Win => c"Super_L",
    }
}

/// Presses a named key or shortcut with optional modifiers.
pub fn press_key(key: &str, mods: &[KeyMod]) {
    if key.eq_ignore_ascii_case("lock") {
        let _ = crate::links::power(PowerAction::Lock);
        return;
    }
    let Some((sym, preset_mods)) = resolve_key(key) else {
        return;
    };
    let mut all_mods: Vec<KeyMod> = Vec::with_capacity(4);
    for &m in preset_mods.iter().chain(mods.iter()) {
        if !all_mods.contains(&m) {
            all_mods.push(m);
        }
    }

    if let Some(evdev_code) = key_code_for_sym(&sym) {
        let mod_codes: Vec<u16> = all_mods.iter().map(|&m| evdev_key_for_mod(m)).collect();
        if with_uinput(|u| u.key_combo(evdev_code, &mod_codes)) {
            return;
        }
        if with_wayland_portal(|p| {
            let mut ok = true;
            for &mc in &mod_codes {
                ok &= p.keycode(i32::from(mc), true);
            }
            ok &= p.keycode(i32::from(evdev_code), true);
            ok &= p.keycode(i32::from(evdev_code), false);
            for &mc in mod_codes.iter().rev() {
                ok &= p.keycode(i32::from(mc), false);
            }
            ok
        }) {
            return;
        }
    }

    if has_wayland_display() {
        let mut wtype_args: Vec<String> = Vec::new();
        for &m in &all_mods {
            let wm = match m {
                KeyMod::Ctrl => "ctrl",
                KeyMod::Alt => "alt",
                KeyMod::Shift => "shift",
                KeyMod::Win => "logo",
            };
            wtype_args.push("-M".into());
            wtype_args.push(wm.into());
        }
        wtype_args.push("-k".into());
        wtype_args.push(sym.clone());
        let refs: Vec<&str> = wtype_args.iter().map(String::as_str).collect();
        if run_quiet("wtype", &refs) {
            return;
        }
    }
    if let Ok(c_sym) = CString::new(sym.as_str()) {
        let mut injected = false;
        let _ = with_xtest(|api, dpy| unsafe {
            let ks = (api.string_to_keysym)(c_sym.as_ptr());
            if ks == 0 {
                return;
            }
            let kc = (api.keysym_to_keycode)(dpy, ks);
            if kc == 0 {
                return;
            }
            let mut mod_kcs: Vec<c_uint> = Vec::with_capacity(all_mods.len());
            for &m in &all_mods {
                let mks = (api.string_to_keysym)(mod_x11_keysym_name(m).as_ptr());
                let mkc = (api.keysym_to_keycode)(dpy, mks);
                if mkc != 0 {
                    mod_kcs.push(c_uint::from(mkc));
                }
            }
            for &mkc in &mod_kcs {
                let _ = (api.fake_key)(dpy, mkc, 1, 0);
            }
            let _ = (api.fake_key)(dpy, c_uint::from(kc), 1, 0);
            let _ = (api.fake_key)(dpy, c_uint::from(kc), 0, 0);
            for &mkc in mod_kcs.iter().rev() {
                let _ = (api.fake_key)(dpy, mkc, 0, 0);
            }
            injected = true;
        });
        if injected {
            return;
        }
    }
    if let Some(combo) = format_xdotool_combo(key, mods) {
        let _ = run_quiet("xdotool", &["key", "--clearmodifiers", &combo]);
    }
}

/// Executes a presentation slide action.
pub fn slide(action: SlideAction) {
    let key = match action {
        SlideAction::Next => "page_down",
        SlideAction::Previous => "page_up",
        SlideAction::Start => "f5",
        SlideAction::Stop => "escape",
        SlideAction::Black => "b",
    };
    press_key(key, &[]);
}

/// Parses idle milliseconds from `xprintidle` output (`"8801\n"`) or D-Bus
/// `GetIdletime` / `GetSessionIdleTime` output (`"(uint64 8801,)"` or `"(uint32 8,)"`).
pub(crate) fn parse_idle_output_ms(raw: &str, is_seconds: bool) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(val) = trimmed.parse::<u64>() {
        return Some(if is_seconds { val.saturating_mul(1000) } else { val });
    }
    for token in trimmed.split(|c: char| !c.is_ascii_digit()) {
        if !token.is_empty()
            && token != "64"
            && token != "32"
            && let Ok(val) = token.parse::<u64>()
        {
            return Some(if is_seconds { val.saturating_mul(1000) } else { val });
        }
    }
    None
}

fn query_idle_ms() -> Option<u64> {
    if !has_display_env() {
        return None;
    }

    // 1. On X11, prefer `xprintidle` first (always returns milliseconds). Under
    // Wayland it would ask XWayland, which sees no input from native windows.
    if has_x11_display()
        && !has_wayland_display()
        && let Ok(out) = Command::new("xprintidle").stdin(Stdio::null()).stderr(Stdio::null()).output()
        && out.status.success()
        && let Some(ms) = parse_idle_output_ms(&String::from_utf8_lossy(&out.stdout), false)
    {
        return Some(ms);
    }

    // 2. Query D-Bus idle monitors in-process via `zbus::blocking::Connection::session()`.
    if let Some(ms) = super::non_tokio(|| {
        let conn = zbus::blocking::Connection::session().ok()?;
        // GNOME Mutter IdleMonitor returns u64 milliseconds.
        if super::dbus_name_has_owner(&conn, "org.gnome.Mutter.IdleMonitor")
            && let Ok(reply) = conn.call_method(
                Some("org.gnome.Mutter.IdleMonitor"),
                "/org/gnome/Mutter/IdleMonitor/Core",
                Some("org.gnome.Mutter.IdleMonitor"),
                "GetIdletime",
                &(),
            )
        {
            let body = reply.body();
            if let Ok(ms) = body.deserialize::<u64>().or_else(|_| body.deserialize::<(u64,)>().map(|(v,)| v))
            {
                return Some(ms);
            }
        }

        // Freedesktop ScreenSaver (`GetSessionIdleTime` returns u32).
        if super::dbus_name_has_owner(&conn, "org.freedesktop.ScreenSaver") {
            for path in ["/org/freedesktop/ScreenSaver", "/ScreenSaver"] {
                if let Ok(reply) = conn.call_method(
                    Some("org.freedesktop.ScreenSaver"),
                    path,
                    Some("org.freedesktop.ScreenSaver"),
                    "GetSessionIdleTime",
                    &(),
                ) {
                    let body = reply.body();
                    if let Ok(val) =
                        body.deserialize::<u32>().or_else(|_| body.deserialize::<(u32,)>().map(|(v,)| v))
                    {
                        return Some(u64::from(val));
                    }
                }
            }
        }
        None
    }) {
        return Some(ms);
    }

    // 3. Fallback to `xprintidle` on Wayland with XWayland if D-Bus idle monitors were unavailable.
    if !has_x11_display()
        && let Ok(out) = Command::new("xprintidle").stdin(Stdio::null()).stderr(Stdio::null()).output()
        && out.status.success()
        && let Some(ms) = parse_idle_output_ms(&String::from_utf8_lossy(&out.stdout), false)
    {
        return Some(ms);
    }

    None
}

/// Returns `true` when the user has moved the mouse or pressed a key on this PC
/// within the last `max_idle_ms` milliseconds.
pub fn is_user_active_within_ms(max_idle_ms: u32) -> bool {
    match query_idle_ms() {
        Some(idle_ms) => idle_ms <= u64::from(max_idle_ms),
        None => true,
    }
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
const KEY_LEFTALT: u16 = 56;
const KEY_LEFT: u16 = 105;
const KEY_RIGHT: u16 = 106;
const KEY_LEFTMETA: u16 = 125;

/// Presses and releases keys in order (`true` down), through uinput or the
/// Remote Desktop portal.
fn keys(events: &[(u16, bool)]) -> bool {
    if with_uinput(|u| {
        let mut ok = true;
        for &(code, down) in events {
            ok &= u.emit(EV_KEY, code, i32::from(down)) && u.syn();
        }
        ok
    }) {
        return true;
    }
    with_wayland_portal(|p| events.iter().all(|&(code, down)| p.keycode(i32::from(code), down)))
}

/// `key` with `mods` held.
fn chord(mods: &[u16], key: u16) {
    let mut events: Vec<(u16, bool)> = mods.iter().map(|&m| (m, true)).collect();
    events.push((key, true));
    events.push((key, false));
    events.extend(mods.iter().rev().map(|&m| (m, false)));
    if !keys(&events) {
        tracing::debug!("couldn't press a gesture's keys");
    }
}

/// A touchpad gesture from the phone, with the keys the desktop's own
/// touchpad gestures use (GNOME, KDE, and Super-based defaults elsewhere).
pub fn gesture(gesture: nectarlink_core::TouchGesture) {
    use nectarlink_core::TouchGesture as G;
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_lowercase();
    let kde = desktop.contains("kde");
    match gesture {
        // GNOME's overview searches as you type; KDE's Meta opens its launcher.
        G::Search => chord(&[], KEY_LEFTMETA),
        G::TaskView if kde => chord(&[KEY_LEFTMETA], KEY_W),
        G::TaskView => chord(&[], KEY_LEFTMETA),
        G::ShowDesktop => chord(&[KEY_LEFTMETA], KEY_D),
        // GNOME's notification list; KDE has no default key for it.
        G::Notifications if !kde => chord(&[KEY_LEFTMETA], KEY_V),
        G::Notifications => {}
        G::DesktopNext if kde => chord(&[KEY_LEFTMETA, KEY_LEFTCTRL], KEY_RIGHT),
        G::DesktopPrevious if kde => chord(&[KEY_LEFTMETA, KEY_LEFTCTRL], KEY_LEFT),
        G::DesktopNext => chord(&[KEY_LEFTCTRL, KEY_LEFTALT], KEY_RIGHT),
        G::DesktopPrevious => chord(&[KEY_LEFTCTRL, KEY_LEFTALT], KEY_LEFT),
        G::ZoomIn | G::ZoomOut => {
            keys(&[(KEY_LEFTCTRL, true)]);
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
    }
}

/// Lets go of Alt if a three-finger swipe holds it: the app picked comes up.
pub fn close_switcher() {
    if SWITCHER.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() {
        keys(&[(KEY_LEFTALT, false)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    enum PortalCall {
        Key(&'static str, i32, u32),
        Motion(u32, f64, f64),
        Button(i32, u32),
        Scroll(u32, i32),
    }

    #[derive(Clone)]
    struct MockRemoteDesktop(Arc<Mutex<Vec<PortalCall>>>);

    #[zbus::interface(name = "org.freedesktop.portal.RemoteDesktop")]
    impl MockRemoteDesktop {
        fn notify_keyboard_keycode(
            &self,
            _session_handle: zbus::zvariant::OwnedObjectPath,
            _options: HashMap<String, zbus::zvariant::OwnedValue>,
            keycode: i32,
            state: u32,
        ) {
            self.0.lock().unwrap().push(PortalCall::Key("keycode", keycode, state));
        }

        fn notify_keyboard_keysym(
            &self,
            _session_handle: zbus::zvariant::OwnedObjectPath,
            _options: HashMap<String, zbus::zvariant::OwnedValue>,
            keysym: i32,
            state: u32,
        ) {
            self.0.lock().unwrap().push(PortalCall::Key("keysym", keysym, state));
        }

        fn notify_pointer_motion_absolute(
            &self,
            _session_handle: zbus::zvariant::OwnedObjectPath,
            _options: HashMap<String, zbus::zvariant::OwnedValue>,
            stream: u32,
            x: f64,
            y: f64,
        ) -> zbus::fdo::Result<()> {
            self.0.lock().unwrap().push(PortalCall::Motion(stream, x, y));
            if x == 0.0 {
                return Err(zbus::fdo::Error::Failed("test motion failure".into()));
            }
            Ok(())
        }

        fn notify_pointer_button(
            &self,
            _session_handle: zbus::zvariant::OwnedObjectPath,
            _options: HashMap<String, zbus::zvariant::OwnedValue>,
            button: i32,
            state: u32,
        ) {
            self.0.lock().unwrap().push(PortalCall::Button(button, state));
        }

        fn notify_pointer_axis_discrete(
            &self,
            _session_handle: zbus::zvariant::OwnedObjectPath,
            _options: HashMap<String, zbus::zvariant::OwnedValue>,
            axis: u32,
            steps: i32,
        ) {
            self.0.lock().unwrap().push(PortalCall::Scroll(axis, steps));
        }
    }

    #[tokio::test]
    async fn screencast_portal_scopes_pointer_but_not_keyboard_to_a_stream() {
        use std::io::BufRead;

        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut daemon = match Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(daemon) => daemon,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("skipped: dbus-daemon isn't installed");
                return;
            }
            Err(error) => panic!("can't start dbus-daemon: {error}"),
        };
        let mut address = String::new();
        std::io::BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut address).unwrap();
        let address = address.trim().to_owned();
        struct PrivateBus(std::process::Child);
        impl Drop for PrivateBus {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let _private_bus = PrivateBus(daemon);

        let _server = zbus::connection::Builder::address(address.as_str())
            .unwrap()
            .name("org.freedesktop.portal.Desktop")
            .unwrap()
            .serve_at("/org/freedesktop/portal/desktop", MockRemoteDesktop(calls.clone()))
            .unwrap()
            .build()
            .await
            .unwrap();

        let calls_from_client = calls.clone();
        let client_address = address;
        tokio::task::spawn_blocking(move || {
            let conn = zbus::blocking::connection::Builder::address(client_address.as_str())
                .unwrap()
                .build()
                .unwrap();
            let session_path =
                zbus::zvariant::OwnedObjectPath::try_from("/org/freedesktop/portal/session/test").unwrap();
            let portal =
                |stream| RemoteDesktopPortal::for_screencast(conn.clone(), session_path.clone(), stream);

            let keyboard = portal(None);
            assert!(keyboard.keycode(28, true));
            assert!(keyboard.keysym(0xff0d, true));
            let touch = |action, x| MirrorInput::Touch { action, x, y: 0.5, pointer: 0 };
            keyboard.screencast_pointer(touch(TouchAction::Down, 0.5), || true);

            let first = portal(Some((41, (101, 201))));
            first.screencast_pointer(touch(TouchAction::Down, 0.5), || false);
            first.screencast_pointer(touch(TouchAction::Down, 0.5), || true);
            assert!(first.reset_screencast_pointer(false)); // Turning off remote input releases the press.
            first.screencast_pointer(touch(TouchAction::Up, 0.5), || true);
            first.screencast_pointer(touch(TouchAction::Down, 0.5), || true);
            assert!(first.reset_screencast_pointer(true));
            first.screencast_pointer(touch(TouchAction::Down, 0.5), || true);

            let second = portal(Some((42, (201, 401))));
            second.screencast_pointer(touch(TouchAction::Up, 0.5), || true);
            second.screencast_pointer(touch(TouchAction::Down, 0.0), || true);
            second.screencast_pointer(touch(TouchAction::Down, 0.5), || true);
            second.screencast_pointer(touch(TouchAction::Up, 0.0), || true);
            let scroll = |x| MirrorInput::Scroll { x, y: 0.5, dx: 0.0, dy: 1.0 };
            second.screencast_pointer(scroll(0.0), || true);
            second.screencast_pointer(scroll(0.5), || true);

            use PortalCall::*;
            let left = i32::from(BTN_LEFT);
            assert_eq!(
                *calls_from_client.lock().unwrap(),
                [
                    Key("keycode", 28, 1),
                    Key("keysym", 0xff0d, 1),
                    Motion(41, 50.0, 100.0),
                    Button(left, 1),
                    Button(left, 0),
                    Motion(41, 50.0, 100.0),
                    Button(left, 1),
                    Button(left, 0),
                    Motion(42, 0.0, 200.0),
                    Motion(42, 100.0, 200.0),
                    Button(left, 1),
                    Motion(42, 0.0, 200.0),
                    Button(left, 0),
                    Motion(42, 0.0, 200.0),
                    Motion(42, 100.0, 200.0),
                    Scroll(0, 1),
                ]
            );
        })
        .await
        .unwrap();
    }

    #[test]
    fn resolves_named_keys_and_shortcuts() {
        for key in ["win", "meta"] {
            let (sym, mods) = resolve_key(key).unwrap();
            assert_eq!(sym, "Super_L");
            assert!(mods.is_empty());
            assert_eq!(evdev_key_for_sym(&sym), Some(125));
        }
        assert_eq!(resolve_key("enter"), Some(("Return".to_owned(), &[][..])));
        assert_eq!(resolve_key("up"), Some(("Up".to_owned(), &[][..])));
        assert_eq!(resolve_key("copy"), Some(("c".to_owned(), &[KeyMod::Ctrl][..])));
        assert_eq!(resolve_key("paste"), Some(("v".to_owned(), &[KeyMod::Ctrl][..])));
        assert_eq!(resolve_key("task_view"), Some(("Tab".to_owned(), &[KeyMod::Win][..])));
        assert_eq!(resolve_key("a"), Some(("a".to_owned(), &[][..])));
        assert_eq!(resolve_key("A"), Some(("a".to_owned(), &[][..])));
        assert_eq!(resolve_key("5"), Some(("5".to_owned(), &[][..])));
        assert_eq!(resolve_key("f5"), Some(("F5".to_owned(), &[][..])));
        assert_eq!(resolve_key("play_pause"), Some(("XF86AudioPlay".to_owned(), &[][..])));
        assert_eq!(resolve_key("volume_up"), Some(("XF86AudioRaiseVolume".to_owned(), &[][..])));
        assert_eq!(resolve_key("print"), Some(("Print".to_owned(), &[][..])));
        assert!(resolve_key("unknown_key").is_none());
    }

    #[test]
    fn maps_evdev_keys_and_unicode_keysyms() {
        assert_eq!(evdev_key_for_sym("Return"), Some(28));
        assert_eq!(evdev_key_for_sym("Escape"), Some(1));
        assert_eq!(evdev_key_for_sym("F5"), Some(63));
        assert_eq!(evdev_key_for_sym("XF86AudioPlay"), Some(164));
        assert_eq!(evdev_key_for_mod(KeyMod::Win), 125);

        assert_eq!(char_to_x11_keysym('a'), 0x61);
        assert_eq!(char_to_x11_keysym('\n'), 0xff0d);
        assert_eq!(char_to_x11_keysym('é'), 0x00e9);
        assert_eq!(char_to_x11_keysym('€'), 0x0100_20ac);
    }

    #[test]
    fn formats_xdotool_combos_with_preset_and_explicit_modifiers() {
        assert_eq!(format_xdotool_combo("copy", &[]), Some("ctrl+c".to_owned()));
        assert_eq!(
            format_xdotool_combo("k", &[KeyMod::Ctrl, KeyMod::Shift]),
            Some("ctrl+shift+k".to_owned())
        );
        assert_eq!(format_xdotool_combo("tab", &[KeyMod::Alt]), Some("alt+Tab".to_owned()));
        assert_eq!(format_xdotool_combo("d", &[KeyMod::Win]), Some("super+d".to_owned()));
        assert_eq!(format_xdotool_combo("f5", &[]), Some("F5".to_owned()));
    }

    #[test]
    fn accumulates_subpixel_move_and_scroll_remainders() {
        let mut s = InputState::default();
        assert_eq!(s.accumulate_move(0.4, -0.4), (0, 0));
        assert_eq!(s.accumulate_move(0.4, -0.4), (1, -1));
        assert_eq!(s.accumulate_move(0.4, -0.4), (0, 0));

        assert_eq!(s.accumulate_scroll(0.3, 0.3), (0, 0));
        assert_eq!(s.accumulate_scroll(0.3, 0.3), (1, 1));
    }

    #[test]
    fn tracks_held_mouse_buttons_and_resets_on_release() {
        let mut s = InputState::default();
        s.record_button(MouseButton::Left, ButtonAction::Down);
        s.record_button(MouseButton::Right, ButtonAction::Click);
        assert!(s.held_left);
        assert!(!s.held_right);

        let held = s.take_held_and_reset();
        assert_eq!(held, (true, false, false));
        assert!(!s.held_left);
    }

    #[test]
    fn maps_normalized_coordinates_and_parses_idle_output() {
        assert_eq!(normalized_to_pixels(0.0, 0.0, 1920, 1080), (0, 0));
        assert_eq!(normalized_to_pixels(1.0, 1.0, 1920, 1080), (1919, 1079));
        assert_eq!(normalized_to_pixels(0.5, 0.5, 1921, 1081), (960, 540));

        assert_eq!(parse_idle_output_ms("8801\n", false), Some(8801));
        assert_eq!(parse_idle_output_ms("(uint64 4250,)", false), Some(4250));
        assert_eq!(parse_idle_output_ms("(uint32 19,)", true), Some(19_000));
        assert_eq!(parse_idle_output_ms("12", true), Some(12_000));
    }

    #[test]
    fn taps_in_gamescope_go_to_the_uinput_pointer_first() {
        use TouchPath::*;
        // Other desktops keep their order.
        assert_eq!(touch_paths(false, false), [XTest, Xdotool, MoveThenPress]);
        assert_eq!(touch_paths(false, true), [MoveThenPress]);
        // Gamescope tries its pointer first, then whatever the desktop would.
        assert_eq!(touch_paths(true, false), [UinputPointer, XTest, Xdotool, MoveThenPress]);
        assert_eq!(touch_paths(true, true), [UinputPointer, MoveThenPress]);
    }

    #[test]
    fn the_uinput_pointer_counts_the_screens_pixels() {
        assert_eq!(normalized_to_pixels(1.0, 1.0, 1280, 800), (axis_max(1280), axis_max(800)));
        assert_eq!(normalized_to_pixels(0.5, 0.5, 1920, 1080), (960, 540));
        assert_eq!(axis_max(1), 1);
    }

    #[test]
    fn open_xtest_display_closes_connection_when_extension_query_fails() {
        let mut dummy = 0u8;
        let fake_dpy = (&raw mut dummy).cast::<c_void>();
        let mut closed: Vec<*mut c_void> = Vec::new();

        assert!(open_xtest_display(std::ptr::null_mut, |_| 1, |d| closed.push(d)).is_none());
        assert!(closed.is_empty());

        assert!(open_xtest_display(|| fake_dpy, |_| 0, |d| closed.push(d)).is_none());
        assert_eq!(closed, vec![fake_dpy]);

        let opened = open_xtest_display(|| fake_dpy, |_| 1, |d| closed.push(d));
        assert!(opened.is_some());
        assert_eq!(closed.len(), 1);
    }
}
