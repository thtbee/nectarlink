// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) struct UinputDevice {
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

    pub(super) fn emit(&self, type_: u16, code: u16, value: i32) -> bool {
        let ev = InputEvent { tv_sec: 0, tv_usec: 0, type_, code, value };
        let size = std::mem::size_of::<InputEvent>();
        // SAFETY: `ev` is a repr(C) `input_event` struct written atomically to `self.fd`.
        let written = unsafe { libc::write(self.fd, (&raw const ev).cast::<c_void>(), size) };
        written == size as isize
    }

    pub(super) fn syn(&self) -> bool {
        self.emit(EV_SYN, SYN_REPORT, 0)
    }

    pub(super) fn move_relative(&self, dx: i32, dy: i32) -> bool {
        let mut ok = true;
        if dx != 0 {
            ok &= self.emit(EV_REL, REL_X, dx);
        }
        if dy != 0 {
            ok &= self.emit(EV_REL, REL_Y, dy);
        }
        ok && self.syn()
    }

    pub(super) fn button(&self, btn: u16, down: bool) -> bool {
        self.emit(EV_KEY, btn, i32::from(down)) && self.syn()
    }

    pub(super) fn scroll(&self, nx: i32, ny: i32) -> bool {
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

    /// Presses `keycode` with `mods`, except what a phone has down, which stays so.
    pub(super) fn key_combo(&self, keycode: u16, mods: &[u16]) -> bool {
        if is_held(keycode) {
            return true;
        }
        let mods: Vec<u16> = mods.iter().copied().filter(|&m| !is_held(m)).collect();
        let mut ok = true;
        for &m in &mods {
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

/// How long the desktop has to notice a new device: what it does before that
/// is lost.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(400);
/// How long a device that couldn't be made isn't tried again.
const RETRY: std::time::Duration = std::time::Duration::from_secs(10);

/// The virtual keyboard and mouse, and when it was last made or tried.
static UINPUT: Mutex<Option<(std::time::Instant, Option<UinputDevice>)>> = Mutex::new(None);

pub(super) fn with_uinput<F: FnOnce(&UinputDevice) -> bool>(f: F) -> bool {
    let mut guard = UINPUT.lock().unwrap_or_else(|e| e.into_inner());
    if guard.as_ref().is_none_or(|(at, device)| device.is_none() && at.elapsed() >= RETRY) {
        *guard = Some((std::time::Instant::now(), UinputDevice::open()));
    }
    let Some((made, Some(device))) = guard.as_ref() else { return false };
    std::thread::sleep(SETTLE.saturating_sub(made.elapsed()));
    f(device)
}

/// Makes the virtual keyboard and mouse ahead of the phone's first key.
pub fn prepare() {
    let mut guard = UINPUT.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some((std::time::Instant::now(), UinputDevice::open()));
    }
}

/// A uinput pointer that goes straight to a point on the screen, for
/// Gamescope's Game Mode: Gamescope takes input only from devices, through
/// libinput, so XTest moves just one Xwayland's pointer and there's no
/// RemoteDesktop portal. Its axes count the screen's pixels, because
/// Gamescope reads an absolute device's values as pixels and pins any
/// larger range to the corner (ValveSoftware/gamescope#2458).
pub(super) struct UinputPointer {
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

    pub(super) fn write(&self, events: &[(u16, u16, i32)]) -> bool {
        let frames: Vec<InputEvent> = events
            .iter()
            .map(|&(type_, code, value)| InputEvent { tv_sec: 0, tv_usec: 0, type_, code, value })
            .collect();
        let size = std::mem::size_of_val(frames.as_slice());
        // SAFETY: `frames` is a slice of repr(C) `input_event`s, `size` bytes long.
        let written = unsafe { libc::write(self.fd, frames.as_ptr().cast::<c_void>(), size) };
        written == size as isize
    }

    pub(super) fn move_to(&self, x: i32, y: i32) -> bool {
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
    pub(super) fn press_at(&self, x: i32, y: i32, button: u16, down: bool) -> bool {
        self.move_to(x, y) && self.write(&[(EV_KEY, button, i32::from(down)), (EV_SYN, SYN_REPORT, 0)])
    }
}

/// The last value of an axis that counts `pixels` pixels: the last pixel
/// [`normalized_to_pixels`] gives.
pub(super) fn axis_max(pixels: i32) -> i32 {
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

pub(super) static UINPUT_POINTER: Mutex<Option<UinputPointer>> = Mutex::new(None);

/// Uses the uinput pointer for a `screen` of this size, made again when the
/// screen's size changes.
pub(super) fn with_uinput_pointer(screen: (i32, i32), f: impl FnOnce(&UinputPointer) -> bool) -> bool {
    let mut pointer = UINPUT_POINTER.lock().unwrap_or_else(|e| e.into_inner());
    if pointer.as_ref().is_none_or(|p| p.screen != screen) {
        // The old device goes before the new one comes.
        *pointer = None;
        *pointer = UinputPointer::open(screen);
    }
    pointer.as_ref().is_some_and(f)
}

/// Whether this is Gamescope's own session (Steam's Game Mode), found once.
pub(super) fn gamescope_session() -> bool {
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
pub(super) enum TouchPath {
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
pub(super) fn touch_paths(gamescope: bool, wayland: bool) -> Vec<TouchPath> {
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

pub(super) fn evdev_button_code(button: MouseButton) -> u16 {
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
pub(super) fn press_mods(press: &super::keymap::KeyPress) -> Vec<u16> {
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
pub(super) fn key_code_for_sym(sym: &str) -> Option<u16> {
    let mut chars = sym.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) => {
            super::keymap::current()?.press_for(ch).filter(|p| !p.shift && !p.altgr).map(|p| p.code)
        }
        _ => evdev_key_for_sym(sym),
    }
}
