// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) struct UinputDevice {
    fd: c_int,
}

impl UinputDevice {
    fn make() -> Option<Self> {
        let device = Self::open();
        if device.is_some() {
            tracing::info!("made the virtual keyboard and mouse");
        } else {
            let made = std::io::Error::last_os_error();
            // The older path was tried last, and its error would hide a refusal here.
            let opened = std::fs::OpenOptions::new().write(true).open("/dev/uinput").err();
            tracing::warn!(error = %opened.unwrap_or(made), "can't make the virtual keyboard and mouse");
        }
        device
    }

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
        let took = written == size as isize;
        if !took {
            let error = std::io::Error::last_os_error();
            tracing::warn!(%error, "the virtual keyboard and mouse didn't take an event");
        }
        took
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
        *guard = Some((std::time::Instant::now(), UinputDevice::make()));
    }
    let Some((made, Some(device))) = guard.as_ref() else { return false };
    std::thread::sleep(SETTLE.saturating_sub(made.elapsed()));
    f(device)
}

/// Makes the virtual keyboard and mouse ahead of the phone's first key.
pub fn prepare() {
    let mut guard = UINPUT.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some((std::time::Instant::now(), UinputDevice::make()));
    }
}

/// Where the virtual mouse last put Gamescope's pointer, and when.
static AIMED: Mutex<Option<(std::time::Instant, (i32, i32))>> = Mutex::new(None);
/// How long the pointer counts as still where it was put: X hears of a move a
/// moment after it's sent.
const JUST_NOW: std::time::Duration = std::time::Duration::from_millis(250);
/// Further than any screen is wide: Gamescope stops the pointer at the edge.
const PAST_THE_EDGE: i32 = -32_000;

/// Notes in the log which way taps reach Gamescope, when that changes.
pub(super) fn note_tap_path(path: TouchPath) {
    static NOTED: Mutex<Option<TouchPath>> = Mutex::new(None);
    let mut noted = NOTED.lock().unwrap_or_else(|e| e.into_inner());
    if noted.replace(path) != Some(path) {
        tracing::info!(virtual_mouse = path == TouchPath::UinputMouse, "a tap went to Gamescope");
    }
}

/// Forgets where the pointer was put: something else moves it.
pub(super) fn forget_aim() {
    *AIMED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The moves that bring the pointer to `to`, from `known`, or by way of the
/// top left corner when it could be anywhere.
pub(super) fn moves_to(to: (i32, i32), known: Option<(i32, i32)>) -> Vec<(i32, i32)> {
    match known {
        Some(at) if at == to => Vec::new(),
        Some(at) => vec![(to.0 - at.0, to.1 - at.1)],
        None => vec![(PAST_THE_EDGE, PAST_THE_EDGE), to],
    }
}

/// Moves Gamescope's pointer to a point (`0.0..=1.0`), with the virtual mouse.
///
/// Gamescope's Game Mode doesn't listen for a device that says where the
/// pointer is (its `wlserver_new_input` takes a pointer's relative motion
/// only), so this counts from where the mouse last put it. That holds while
/// `held`, a button is down, and as long as X still has the pointer there.
pub(super) fn mouse_to(x: f32, y: f32, held: bool) -> bool {
    let now = super::gamescope_pointer::pointer();
    let (w, h) = gamescope_size(now);
    let to = normalized_to_pixels(x, y, w, h);
    let mut aimed = AIMED.lock().unwrap_or_else(|e| e.into_inner());
    let known = aimed
        .filter(|&(when, at)| held || when.elapsed() < JUST_NOW || now.is_some_and(|(here, _)| here == at))
        .map(|(_, at)| at)
        // Never by the corner with a button down: that would drag there.
        .or_else(|| now.filter(|_| held).map(|(here, _)| here));
    let moved =
        with_uinput(|mouse| moves_to(to, known).into_iter().all(|(dx, dy)| mouse.move_relative(dx, dy)));
    *aimed = moved.then(|| (std::time::Instant::now(), to));
    moved
}

/// The size of the screen Gamescope's pointer moves on.
fn gamescope_size(now: Option<super::gamescope_pointer::PointerAt>) -> (i32, i32) {
    now.and_then(|(_, (w, h))| Some((i32::try_from(w).ok()?, i32::try_from(h).ok()?)))
        .unwrap_or_else(display_dimensions)
}

/// The size of the screen a point from the phone is on.
pub(super) fn pointer_screen() -> (i32, i32) {
    if gamescope_session() {
        gamescope_size(super::gamescope_pointer::pointer())
    } else {
        display_dimensions()
    }
}

/// Whether this is Gamescope's own session (Steam's Game Mode), found once.
pub(super) fn gamescope_session() -> bool {
    static SESSION: OnceLock<bool> = OnceLock::new();
    *SESSION.get_or_init(super::gamescope::session)
}

/// Makes the virtual mouse ahead of the first tap, as sharing Gamescope's
/// screen starts, and notes in the log how input gets there.
pub(crate) fn prepare_gamescope_input() {
    prepare();
    let pointer = super::gamescope_pointer::pointer();
    let (width, height) = pointer.map_or((0, 0), |(_, size)| size);
    tracing::info!(
        uinput = uinput_writable(),
        pointer = pointer.is_some(),
        width,
        height,
        "input for Gamescope's screen"
    );
}

/// One way a tap from the phone's view of the screen reaches this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TouchPath {
    /// The virtual mouse moves there and presses (Gamescope's Game Mode).
    UinputMouse,
    /// XTest moves there and presses (X11).
    XTest,
    /// xdotool moves there and presses (X11).
    Xdotool,
    /// A move, then a press, each by the first backend that takes it.
    MoveThenPress,
}

/// The ways a tap is tried, in order. Gamescope reads input devices, so its
/// session tries the virtual mouse first. XTest comes next, whatever else is
/// there: its Xwayland hands that on to Gamescope, for either server's windows.
pub(super) fn touch_paths(gamescope: bool, wayland: bool) -> Vec<TouchPath> {
    let mut paths = Vec::with_capacity(4);
    if gamescope {
        paths.push(TouchPath::UinputMouse);
    }
    if gamescope || !wayland {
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
