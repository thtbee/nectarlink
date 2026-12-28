// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A game controller on the PC for each phone that opens its Gamepad (#442,
//! `docs/protocol/remote.md` §3.1). On Windows it's an Xbox 360 controller
//! through the ViGEmBus driver, when it's installed; on Linux, a `/dev/uinput`
//! device that games and Steam take for one.
//!
//! The phone sends the whole controller with every change and again every
//! 100 ms while it's open. Updates travel in datagrams that can be lost, so
//! when none comes for [`RELEASE_AFTER`] the controller lets go of everything,
//! and with none for [`UNPLUG_AFTER`] it's unplugged.

use std::{
    collections::HashMap,
    sync::{
        OnceLock,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, PadState};

/// No update for this long: everything is let go (a phone that stopped
/// sending mid-press doesn't keep a button held).
const RELEASE_AFTER: Duration = Duration::from_millis(1000);
/// No update for this long: the controller is unplugged.
const UNPLUG_AFTER: Duration = Duration::from_secs(60);
/// How often the worker looks for controllers gone quiet.
const TICK: Duration = Duration::from_millis(250);
/// How long a reliable update waits for the controller to be plugged in.
const PLUG_TIMEOUT: Duration = Duration::from_secs(5);
/// How long after a phone unplugged its controller an update in a datagram is one that was
/// still on its way, and plugs nothing in. A phone that comes back asks reliably.
const LATE_AFTER_OFF: Duration = Duration::from_millis(500);
/// One controller per phone, and never more than this (XInput has 4 slots).
const MAX_PADS: usize = 4;

enum Cmd {
    Set { peer: DeviceId, pad: PadState, reply: Option<Sender<Result<(), String>>> },
    Off { peer: DeviceId },
}

fn worker() -> &'static Sender<Cmd> {
    static TX: OnceLock<Sender<Cmd>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new().name("gamepad".into()).spawn(move || run(&rx));
        tx
    })
}

/// Whether this PC can have a controller: on Windows always (a missing
/// driver is told to the phone when it tries, so it can say what to
/// install); on Linux when this app may write to `/dev/uinput`. (A Mac
/// never offers one.)
#[cfg(any(windows, target_os = "linux"))]
pub fn is_supported() -> bool {
    backend::available()
}

/// Sets `peer`'s controller to `pad`, plugging it in first if needed. With
/// `wait`, returns once that's done: `Err` is [`nectarlink_core::PAD_DRIVER_MISSING`]
/// when the driver isn't there, or why it failed.
pub fn set(peer: DeviceId, pad: PadState, wait: bool) -> Result<(), String> {
    if !wait {
        let _ = worker().send(Cmd::Set { peer, pad, reply: None });
        return Ok(());
    }
    let (tx, rx) = mpsc::channel();
    worker()
        .send(Cmd::Set { peer, pad, reply: Some(tx) })
        .map_err(|_| "controller worker stopped".to_owned())?;
    rx.recv_timeout(PLUG_TIMEOUT).unwrap_or_else(|_| Err("the controller took too long to plug in".into()))
}

/// Unplugs `peer`'s controller.
pub fn off(peer: DeviceId) {
    let _ = worker().send(Cmd::Off { peer });
}

/// What a controller's worker needs of it, so tests can plug in one that isn't there.
trait Controller {
    fn update(&mut self, pad: &PadState) -> Result<(), String>;
}

impl Controller for backend::Pad {
    fn update(&mut self, pad: &PadState) -> Result<(), String> {
        backend::Pad::update(self, pad)
    }
}

struct Slot<D> {
    device: D,
    pad: PadState,
    seen: Instant,
    released: bool,
}

/// The controllers plugged in, one per phone.
struct Pads<D> {
    slots: HashMap<DeviceId, Slot<D>>,
    /// When a phone unplugged its controller, for [`LATE_AFTER_OFF`].
    left: HashMap<DeviceId, Instant>,
}

fn run(rx: &Receiver<Cmd>) {
    let mut pads = Pads { slots: HashMap::new(), left: HashMap::new() };
    loop {
        // Nothing to look after while there's no controller.
        let next = if pads.slots.is_empty() {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(TICK)
        };
        match next {
            Ok(Cmd::Set { peer, pad, reply }) => {
                let result = pads.set(peer, pad, reply.is_some(), backend::Pad::plug_in, Instant::now);
                if let Err(e) = &result {
                    tracing::debug!(peer = %peer.short(), error = %e, "controller not set");
                }
                if let Some(reply) = reply {
                    let _ = reply.send(result);
                }
            }
            Ok(Cmd::Off { peer }) => pads.off(peer, Instant::now()),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        pads.let_go_of_quiet(Instant::now());
    }
}

impl<D: Controller> Pads<D> {
    /// Sets `peer`'s controller to `pad`, with `plug_in` for a new one. `reliable` when the
    /// phone waits for the answer, rather than a datagram.
    fn set(
        &mut self,
        peer: DeviceId,
        pad: PadState,
        reliable: bool,
        plug_in: impl FnOnce() -> Result<D, String>,
        clock: impl Fn() -> Instant,
    ) -> Result<(), String> {
        if !pad.is_valid() {
            return Err("invalid controller state".into());
        }
        let now = clock();
        if let Some(slot) = self.slots.get_mut(&peer) {
            slot.seen = now;
            slot.released = false;
            if slot.pad != pad {
                if let Err(e) = slot.device.update(&pad) {
                    // The driver may have restarted, and this controller with it:
                    // the phone's next update plugs in a new one.
                    self.slots.remove(&peer);
                    return Err(e);
                }
                slot.pad = pad;
            }
            return Ok(());
        }
        self.left.retain(|_, at| now.saturating_duration_since(*at) < LATE_AFTER_OFF);
        if !reliable && self.left.contains_key(&peer) {
            return Ok(());
        }
        if self.slots.len() >= MAX_PADS {
            return Err("already as many controllers as the PC takes".into());
        }
        let device = plug_in();
        // That can take over a second. The other phones' updates wait in the queue
        // meanwhile, so it doesn't count as their silence.
        let took = clock().saturating_duration_since(now);
        for slot in self.slots.values_mut() {
            slot.seen += took;
        }
        let mut device = device?;
        device.update(&pad)?;
        self.left.remove(&peer);
        self.slots.insert(peer, Slot { device, pad, seen: now, released: false });
        Ok(())
    }

    /// Unplugs `peer`'s controller.
    fn off(&mut self, peer: DeviceId, now: Instant) {
        if self.slots.remove(&peer).is_some() {
            self.left.insert(peer, now);
        }
    }

    /// Lets go of everything on a controller whose phone went quiet, and in the end unplugs it.
    fn let_go_of_quiet(&mut self, now: Instant) {
        self.slots.retain(|_, slot| now.saturating_duration_since(slot.seen) < UNPLUG_AFTER);
        for slot in self.slots.values_mut() {
            if !slot.released && now.saturating_duration_since(slot.seen) >= RELEASE_AFTER {
                slot.released = true;
                if slot.pad != PadState::default() && slot.device.update(&PadState::default()).is_ok() {
                    slot.pad = PadState::default();
                }
            }
        }
    }
}

#[cfg(windows)]
mod backend {
    //! Xbox 360 controller through ViGEmBus (BSD-3-Clause driver, signed by
    //! Microsoft; its 1.22 release is the last and has no updater).
    use nectarlink_core::{PAD_DRIVER_MISSING, PadState};
    use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};

    pub struct Pad(Xbox360Wired<Client>);

    pub fn available() -> bool {
        true
    }

    impl Pad {
        pub fn plug_in() -> Result<Self, String> {
            let client = Client::connect().map_err(|e| match e {
                vigem_client::Error::BusNotFound => PAD_DRIVER_MISSING.to_owned(),
                other => format!("couldn't reach the controller driver: {other}"),
            })?;
            let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
            target.plugin().map_err(|e| format!("couldn't plug in a controller: {e}"))?;
            target.wait_ready().map_err(|e| format!("the controller didn't get ready: {e}"))?;
            Ok(Self(target))
        }

        pub fn update(&mut self, pad: &PadState) -> Result<(), String> {
            let report = XGamepad {
                buttons: XButtons(pad.buttons),
                left_trigger: pad.lt,
                right_trigger: pad.rt,
                thumb_lx: pad.lx,
                thumb_ly: pad.ly,
                thumb_rx: pad.rx,
                thumb_ry: pad.ry,
            };
            self.0.update(&report).map_err(|e| format!("controller update failed: {e}"))
        }
    }

    #[cfg(test)]
    mod tests {
        /// On a PC without ViGEmBus, plugging in says the driver is missing,
        /// which the phone turns into "install ViGEmBus". Run by hand where
        /// the driver isn't installed:
        /// `cargo test -p nectarlink-desktop without_vigembus -- --ignored`.
        #[test]
        #[ignore = "depends on whether this PC has ViGEmBus"]
        fn without_vigembus_the_driver_is_missing() {
            assert_eq!(super::Pad::plug_in().err().as_deref(), Some(nectarlink_core::PAD_DRIVER_MISSING));
        }
    }
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)] // The uinput ioctls, as in `linux::input`.
mod backend {
    //! A `/dev/uinput` controller that says it's an Xbox 360 one, so SDL,
    //! Steam and games map its buttons without asking.
    use std::ffi::{c_int, c_ulong, c_void};

    use nectarlink_core::PadState;

    const EV_SYN: u16 = 0x00;
    const EV_KEY: u16 = 0x01;
    const EV_ABS: u16 = 0x03;
    const SYN_REPORT: u16 = 0x00;

    const BTN_SOUTH: u16 = 0x130; // A
    const BTN_EAST: u16 = 0x131; // B
    // By letter, as the kernel's Xbox driver (xpad) sends them and SDL reads them. The
    // kernel's other names for these two, NORTH and WEST, are the wrong way round for it.
    const BTN_X: u16 = 0x133;
    const BTN_Y: u16 = 0x134;
    const BTN_TL: u16 = 0x136;
    const BTN_TR: u16 = 0x137;
    const BTN_SELECT: u16 = 0x13a;
    const BTN_START: u16 = 0x13b;
    const BTN_MODE: u16 = 0x13c;
    const BTN_THUMBL: u16 = 0x13d;
    const BTN_THUMBR: u16 = 0x13e;

    const ABS_X: u16 = 0x00;
    const ABS_Y: u16 = 0x01;
    const ABS_Z: u16 = 0x02;
    const ABS_RX: u16 = 0x03;
    const ABS_RY: u16 = 0x04;
    const ABS_RZ: u16 = 0x05;
    const ABS_HAT0X: u16 = 0x10;
    const ABS_HAT0Y: u16 = 0x11;

    const BUS_USB: u16 = 0x03;
    const UI_DEV_CREATE: c_ulong = 0x5501;
    const UI_DEV_DESTROY: c_ulong = 0x5502;
    const UI_DEV_SETUP: c_ulong = 0x405c_5503;
    const UI_ABS_SETUP: c_ulong = 0x401c_5504;
    const UI_SET_EVBIT: c_ulong = 0x4004_5564;
    const UI_SET_KEYBIT: c_ulong = 0x4004_5565;
    const UI_SET_ABSBIT: c_ulong = 0x4004_5567;

    /// Which XInput bit is which evdev button.
    const BUTTONS: [(u16, u16); 11] = [
        (PadState::A, BTN_SOUTH),
        (PadState::B, BTN_EAST),
        (PadState::X, BTN_X),
        (PadState::Y, BTN_Y),
        (PadState::LB, BTN_TL),
        (PadState::RB, BTN_TR),
        (PadState::BACK, BTN_SELECT),
        (PadState::START, BTN_START),
        (PadState::GUIDE, BTN_MODE),
        (PadState::LTHUMB, BTN_THUMBL),
        (PadState::RTHUMB, BTN_THUMBR),
    ];

    #[repr(C)]
    struct InputId {
        bustype: u16,
        vendor: u16,
        product: u16,
        version: u16,
    }

    #[repr(C)]
    struct UinputSetup {
        id: InputId,
        name: [u8; 80],
        ff_effects_max: u32,
    }

    #[repr(C)]
    struct AbsInfo {
        value: i32,
        minimum: i32,
        maximum: i32,
        fuzz: i32,
        flat: i32,
        resolution: i32,
    }

    #[repr(C)]
    struct UinputAbsSetup {
        code: u16,
        absinfo: AbsInfo,
    }

    #[repr(C)]
    struct InputEvent {
        tv_sec: libc::time_t,
        tv_usec: libc::suseconds_t,
        type_: u16,
        code: u16,
        value: i32,
    }

    pub struct Pad {
        fd: c_int,
        last: Option<PadState>,
    }

    /// Whether this app may write to `/dev/uinput` (the user is in the
    /// group that owns it, or a udev rule lets them).
    pub fn available() -> bool {
        [c"/dev/uinput", c"/dev/input/uinput"]
            .iter()
            // SAFETY: each path is a valid null-terminated C string.
            .any(|path| unsafe { libc::access(path.as_ptr(), libc::W_OK) } == 0)
    }

    impl Pad {
        pub fn plug_in() -> Result<Self, String> {
            let mut fd = -1;
            for path in [c"/dev/uinput", c"/dev/input/uinput"] {
                // SAFETY: `path` is a valid null-terminated C string.
                fd =
                    unsafe { libc::open(path.as_ptr(), libc::O_WRONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) };
                if fd >= 0 {
                    break;
                }
            }
            if fd < 0 {
                return Err("can't open /dev/uinput".into());
            }
            let pad = Self { fd, last: None };
            // SAFETY: `fd` is an open `/dev/uinput` descriptor owned by `pad`
            // (closed by its Drop on any early return); each ioctl gets the
            // argument type the kernel expects for it.
            unsafe {
                let ok = libc::ioctl(fd, UI_SET_EVBIT, c_int::from(EV_SYN)) >= 0
                    && libc::ioctl(fd, UI_SET_EVBIT, c_int::from(EV_KEY)) >= 0
                    && libc::ioctl(fd, UI_SET_EVBIT, c_int::from(EV_ABS)) >= 0
                    && BUTTONS.iter().all(|(_, b)| libc::ioctl(fd, UI_SET_KEYBIT, c_int::from(*b)) >= 0);
                if !ok {
                    return Err("couldn't set up the controller's buttons".into());
                }
                let axes = [
                    (ABS_X, -32768, 32767, 16, 128),
                    (ABS_Y, -32768, 32767, 16, 128),
                    (ABS_RX, -32768, 32767, 16, 128),
                    (ABS_RY, -32768, 32767, 16, 128),
                    (ABS_Z, 0, 255, 0, 0),
                    (ABS_RZ, 0, 255, 0, 0),
                    (ABS_HAT0X, -1, 1, 0, 0),
                    (ABS_HAT0Y, -1, 1, 0, 0),
                ];
                for (code, minimum, maximum, fuzz, flat) in axes {
                    let setup = UinputAbsSetup {
                        code,
                        absinfo: AbsInfo { value: 0, minimum, maximum, fuzz, flat, resolution: 0 },
                    };
                    if libc::ioctl(fd, UI_SET_ABSBIT, c_int::from(code)) < 0
                        || libc::ioctl(fd, UI_ABS_SETUP, &setup) < 0
                    {
                        return Err("couldn't set up the controller's sticks".into());
                    }
                }
                // An Xbox 360 controller's IDs: the mapping everyone knows.
                let mut setup = UinputSetup {
                    id: InputId { bustype: BUS_USB, vendor: 0x045e, product: 0x028e, version: 0x0110 },
                    name: [0u8; 80],
                    ff_effects_max: 0,
                };
                let name = b"NectarLink Controller";
                setup.name[..name.len()].copy_from_slice(name);
                if libc::ioctl(fd, UI_DEV_SETUP, &setup) < 0 || libc::ioctl(fd, UI_DEV_CREATE) < 0 {
                    return Err("couldn't create the controller".into());
                }
            }
            Ok(pad)
        }

        fn emit(&self, type_: u16, code: u16, value: i32) -> bool {
            let ev = InputEvent { tv_sec: 0, tv_usec: 0, type_, code, value };
            let size = std::mem::size_of::<InputEvent>();
            // SAFETY: `ev` is a repr(C) `input_event` written whole to `self.fd`.
            let written = unsafe { libc::write(self.fd, (&raw const ev).cast::<c_void>(), size) };
            written == size as isize
        }

        pub fn update(&mut self, pad: &PadState) -> Result<(), String> {
            let last = self.last;
            let changed = |f: fn(&PadState) -> i32| last.is_none_or(|l| f(&l) != f(pad));
            let mut ok = true;
            for (bit, code) in BUTTONS {
                if last.is_none_or(|l| (l.buttons & bit) != (pad.buttons & bit)) {
                    ok &= self.emit(EV_KEY, code, i32::from(pad.buttons & bit != 0));
                }
            }
            let hat_x = |p: &PadState| hat(p.buttons, PadState::LEFT, PadState::RIGHT);
            // XInput's up is evdev's -1.
            let hat_y = |p: &PadState| hat(p.buttons, PadState::UP, PadState::DOWN);
            let axes: [Axis; 8] = [
                (ABS_X, |p| i32::from(p.lx)),
                // evdev's y grows downwards; XInput's grows up.
                (ABS_Y, |p| flip(p.ly)),
                (ABS_RX, |p| i32::from(p.rx)),
                (ABS_RY, |p| flip(p.ry)),
                (ABS_Z, |p| i32::from(p.lt)),
                (ABS_RZ, |p| i32::from(p.rt)),
                (ABS_HAT0X, hat_x),
                (ABS_HAT0Y, hat_y),
            ];
            for (code, value) in axes {
                if changed(value) {
                    ok &= self.emit(EV_ABS, code, value(pad));
                }
            }
            ok &= self.emit(EV_SYN, SYN_REPORT, 0);
            self.last = Some(*pad);
            if ok { Ok(()) } else { Err("controller update failed".into()) }
        }
    }

    /// An evdev axis and how to read it from a [`PadState`].
    type Axis = (u16, fn(&PadState) -> i32);

    fn hat(buttons: u16, minus: u16, plus: u16) -> i32 {
        i32::from(buttons & plus != 0) - i32::from(buttons & minus != 0)
    }

    fn flip(y: i16) -> i32 {
        (-i32::from(y)).min(32767)
    }

    impl Drop for Pad {
        fn drop(&mut self) {
            // SAFETY: `self.fd` is a uinput descriptor owned by `self`.
            unsafe {
                let _ = libc::ioctl(self.fd, UI_DEV_DESTROY);
                let _ = libc::close(self.fd);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn dpad_and_sticks_point_the_evdev_way() {
            assert_eq!(hat(PadState::UP, PadState::UP, PadState::DOWN), -1);
            assert_eq!(hat(PadState::DOWN, PadState::UP, PadState::DOWN), 1);
            assert_eq!(hat(PadState::UP | PadState::DOWN, PadState::UP, PadState::DOWN), 0);
            assert_eq!(hat(PadState::RIGHT, PadState::LEFT, PadState::RIGHT), 1);
            assert_eq!(flip(32767), -32767);
            assert_eq!(flip(-32768), 32767);
            assert_eq!(flip(0), 0);
        }

        /// The codes xpad sends for an Xbox 360 controller, which SDL's mapping for
        /// 045e:028e counts on: with X and Y swapped, a game does Y when X is pressed.
        #[test]
        fn face_buttons_have_the_codes_of_a_real_xbox_controller() {
            let code = |bit| BUTTONS.iter().find(|(b, _)| *b == bit).map(|(_, code)| *code);
            assert_eq!(code(PadState::A), Some(0x130));
            assert_eq!(code(PadState::B), Some(0x131));
            assert_eq!(code(PadState::X), Some(0x133));
            assert_eq!(code(PadState::Y), Some(0x134));
        }

        /// Reads one `input_event` from an evdev node.
        fn read_event(fd: c_int) -> Option<(u16, u16, i32)> {
            let mut ev = InputEvent { tv_sec: 0, tv_usec: 0, type_: 0, code: 0, value: 0 };
            let size = std::mem::size_of::<InputEvent>();
            // SAFETY: `ev` is a repr(C) `input_event` the kernel fills whole.
            let n = unsafe { libc::read(fd, (&raw mut ev).cast::<c_void>(), size) };
            (n == size as isize).then_some((ev.type_, ev.code, ev.value))
        }

        /// Plugs in a real uinput controller and reads it back the way a game
        /// would. Needs write access to `/dev/uinput` and read access to
        /// `/dev/input`, so it's run by hand (as root in WSL):
        /// `cargo test -p nectarlink-desktop uinput_controller -- --ignored`.
        #[test]
        #[ignore = "needs /dev/uinput and /dev/input access"]
        fn uinput_controller_reports_what_it_was_given() {
            let mut pad = Pad::plug_in().expect("plug in");
            std::thread::sleep(std::time::Duration::from_millis(300));
            // Find it among the input devices by name.
            let node = std::fs::read_dir("/sys/class/input")
                .unwrap()
                .filter_map(Result::ok)
                .filter(|e| e.file_name().to_string_lossy().starts_with("event"))
                .find(|e| {
                    std::fs::read_to_string(e.path().join("device/name"))
                        .is_ok_and(|n| n.trim() == "NectarLink Controller")
                })
                .expect("the controller is listed in /sys/class/input");
            let ids = node.path().join("device/id");
            assert_eq!(std::fs::read_to_string(ids.join("vendor")).unwrap().trim(), "045e");
            assert_eq!(std::fs::read_to_string(ids.join("product")).unwrap().trim(), "028e");

            let dev =
                std::ffi::CString::new(format!("/dev/input/{}", node.file_name().to_string_lossy())).unwrap();
            // SAFETY: `dev` is a valid C string; the fd is closed below.
            let fd = unsafe { libc::open(dev.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) };
            assert!(fd >= 0, "open {dev:?}");

            pad.update(&PadState {
                buttons: PadState::A | PadState::X | PadState::UP | PadState::RIGHT | PadState::START,
                lt: 255,
                lx: -32768,
                ly: 32767,
                ..PadState::default()
            })
            .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(100));
            let mut seen = Vec::new();
            while let Some(ev) = read_event(fd) {
                seen.push(ev);
            }
            // SAFETY: `fd` was opened above and isn't used after this.
            unsafe { libc::close(fd) };

            for expected in [
                (EV_KEY, BTN_SOUTH, 1),
                (EV_KEY, 0x133, 1),
                (EV_KEY, BTN_START, 1),
                (EV_ABS, ABS_Z, 255),
                (EV_ABS, ABS_X, -32768),
                // Up on the stick is up to a game: evdev's -y.
                (EV_ABS, ABS_Y, -32767),
                (EV_ABS, ABS_HAT0X, 1),
                (EV_ABS, ABS_HAT0Y, -1),
                (EV_SYN, SYN_REPORT, 0),
            ] {
                assert!(seen.contains(&expected), "missing {expected:?} in {seen:?}");
            }
            assert!(!seen.iter().any(|&(t, c, _)| t == EV_KEY && c == BTN_EAST), "B was never pressed");
            assert!(
                !seen.iter().any(|&(t, c, v)| t == EV_KEY && c == 0x134 && v == 1),
                "Y was never pressed"
            );
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod backend {
    //! macOS: a virtual controller needs a system extension Apple has to
    //! allow first, so there's none yet.
    use nectarlink_core::PadState;

    pub struct Pad;

    impl Pad {
        pub fn plug_in() -> Result<Self, String> {
            Err("no game controller on this system yet".into())
        }

        pub fn update(&mut self, _pad: &PadState) -> Result<(), String> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use super::*;

    /// A controller that keeps what it was last told.
    struct Fake(Rc<Cell<PadState>>);

    impl Controller for Fake {
        fn update(&mut self, pad: &PadState) -> Result<(), String> {
            self.0.set(*pad);
            Ok(())
        }
    }

    /// A PC's controllers with a clock that only moves when told.
    struct Pc {
        pads: Pads<Fake>,
        now: Cell<Instant>,
        shown: HashMap<DeviceId, Rc<Cell<PadState>>>,
    }

    impl Pc {
        fn new() -> Self {
            Self {
                pads: Pads { slots: HashMap::new(), left: HashMap::new() },
                now: Cell::new(Instant::now()),
                shown: HashMap::new(),
            }
        }

        fn wait(&self, ms: u64) {
            self.now.set(self.now.get() + Duration::from_millis(ms));
        }

        /// A datagram from `peer`, where plugging a new controller in takes `plug_ms`.
        fn set(&mut self, peer: DeviceId, pad: PadState, plug_ms: u64) {
            self.update(peer, pad, false, plug_ms);
        }

        fn update(&mut self, peer: DeviceId, pad: PadState, reliable: bool, plug_ms: u64) {
            let shown = Rc::new(Cell::new(PadState::default()));
            let now = &self.now;
            let mut plugged = false;
            let plug_in = || {
                plugged = true;
                now.set(now.get() + Duration::from_millis(plug_ms));
                Ok(Fake(shown.clone()))
            };
            self.pads.set(peer, pad, reliable, plug_in, || now.get()).unwrap();
            if plugged {
                self.shown.insert(peer, shown);
            }
            self.pads.let_go_of_quiet(self.now.get());
        }

        fn quiet(&mut self) {
            self.pads.let_go_of_quiet(self.now.get());
        }

        fn shows(&self, peer: DeviceId) -> PadState {
            self.shown[&peer].get()
        }

        fn has(&self, peer: DeviceId) -> bool {
            self.pads.slots.contains_key(&peer)
        }
    }

    const ONE: DeviceId = DeviceId([1; 32]);
    const TWO: DeviceId = DeviceId([2; 32]);

    fn holding_a() -> PadState {
        PadState { buttons: PadState::A, ..PadState::default() }
    }

    #[test]
    fn another_phone_joining_slowly_keeps_what_the_first_one_holds() {
        let mut pc = Pc::new();
        pc.set(ONE, holding_a(), 0);
        pc.wait(100);
        pc.set(TWO, PadState::default(), 1_500);
        assert_eq!(pc.shows(ONE), holding_a());
        // The first phone really went quiet: it's still let go, a second after its last update.
        pc.wait(899);
        pc.quiet();
        assert_eq!(pc.shows(ONE), holding_a());
        pc.wait(1);
        pc.quiet();
        assert_eq!(pc.shows(ONE), PadState::default());
    }

    #[test]
    fn a_phone_on_its_own_is_let_go_after_a_second_and_unplugged_after_a_minute() {
        let mut pc = Pc::new();
        pc.set(ONE, holding_a(), 300);
        // Counted from before it was plugged in.
        pc.wait(699);
        pc.quiet();
        assert_eq!(pc.shows(ONE), holding_a());
        pc.wait(1);
        pc.quiet();
        assert_eq!(pc.shows(ONE), PadState::default());
        pc.wait(100);
        pc.set(ONE, holding_a(), 0);
        assert_eq!(pc.shows(ONE), holding_a(), "back, on the same controller");
        pc.wait(59_999);
        pc.quiet();
        assert!(pc.has(ONE));
        pc.wait(1);
        pc.quiet();
        assert!(!pc.has(ONE));
    }
    #[test]
    fn an_update_still_on_its_way_plugs_nothing_back_in() {
        let mut pc = Pc::new();
        pc.update(ONE, PadState::default(), true, 0);
        pc.pads.off(ONE, pc.now.get());
        pc.wait(499);
        pc.set(ONE, holding_a(), 0);
        assert!(!pc.has(ONE), "a datagram from before it left");
        // Another phone isn't held up by it.
        pc.set(TWO, holding_a(), 0);
        assert!(pc.has(TWO));
        pc.wait(1);
        pc.set(ONE, holding_a(), 0);
        assert!(pc.has(ONE), "half a second later it's one of a phone that plays");
    }

    #[test]
    fn a_phone_that_comes_straight_back_plays_at_once() {
        let mut pc = Pc::new();
        pc.update(ONE, PadState::default(), true, 0);
        pc.pads.off(ONE, pc.now.get());
        pc.wait(10);
        pc.update(ONE, PadState::default(), true, 0);
        assert!(pc.has(ONE));
        pc.wait(10);
        pc.set(ONE, holding_a(), 0);
        assert_eq!(pc.shows(ONE), holding_a());
    }
}
