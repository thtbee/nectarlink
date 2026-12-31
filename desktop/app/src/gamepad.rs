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
//!
//! The other way, what a game asks of the controller's motors goes to its phone
//! (`remote.rumble`, #741): on every change, and again every [`RUMBLE_AGAIN`]
//! while one runs, since the phone stops by itself without news.

use std::{
    collections::HashMap,
    sync::{
        Mutex, OnceLock,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, PadRumble, PadState};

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
/// How often a phone hears again that its controller vibrates. It stops after a second without.
const RUMBLE_AGAIN: Duration = Duration::from_millis(250);
/// The least time between two of a phone's rumbles: some games set the motors with every frame.
const RUMBLE_GAP: Duration = Duration::from_millis(16);
/// A rumble that stands unchanged this long ends until the game sets another: one that crashed in
/// the middle of it never says stop.
const RUMBLE_AT_MOST: Duration = Duration::from_secs(10);
/// One controller per phone, and never more than this (XInput has 4 slots).
const MAX_PADS: usize = 4;

enum Cmd {
    Set {
        peer: DeviceId,
        pad: PadState,
        reply: Option<Sender<Result<(), String>>>,
    },
    Off {
        peer: DeviceId,
    },
    /// A game set the motors of the controller with this number.
    Rumble {
        peer: DeviceId,
        plug: u64,
        rumble: PadRumble,
    },
}

/// Told by a controller what a game asks of its motors, from a thread of its own.
type Feel = Box<dyn Fn(PadRumble) + Send>;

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

/// The phones whose controller is plugged in, for what would cut a game off.
static PLUGGED_IN: Mutex<Vec<DeviceId>> = Mutex::new(Vec::new());

pub fn plugged_in() -> Vec<DeviceId> {
    PLUGGED_IN.lock().unwrap_or_else(|e| e.into_inner()).clone()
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
    /// Which of the controllers plugged in this is: an older one's rumble isn't its.
    plug: u64,
    rumble: PadRumble,
    /// Since when the game has had it at that.
    rumble_since: Instant,
    /// The rumble the phone heard last, and when.
    said: Option<(PadRumble, Instant)>,
}

impl<D> Slot<D> {
    /// How the phone is to vibrate now: as the game set it, but not on and on ([`RUMBLE_AT_MOST`]).
    fn felt(&self, now: Instant) -> PadRumble {
        let stands = now.saturating_duration_since(self.rumble_since);
        if stands < RUMBLE_AT_MOST { self.rumble } else { PadRumble::default() }
    }

    /// The phone hasn't heard of the rumble as it is now.
    fn has_news(&self, now: Instant) -> bool {
        self.felt(now) != self.said.map_or(PadRumble::default(), |(rumble, _)| rumble)
    }
}

/// The controllers plugged in, one per phone.
struct Pads<D> {
    slots: HashMap<DeviceId, Slot<D>>,
    /// When a phone unplugged its controller, for [`LATE_AFTER_OFF`].
    left: HashMap<DeviceId, Instant>,
    /// How many were ever plugged in, which numbers them.
    plugs: u64,
}

impl<D> Default for Pads<D> {
    fn default() -> Self {
        Self { slots: HashMap::new(), left: HashMap::new(), plugs: 0 }
    }
}

/// Plugs in `peer`'s controller, the one with the number `plug`.
fn plug_in(peer: DeviceId, plug: u64) -> Result<backend::Pad, String> {
    let tell = worker().clone();
    backend::Pad::plug_in(Box::new(move |rumble| {
        let _ = tell.send(Cmd::Rumble { peer, plug, rumble });
    }))
}

fn run(rx: &Receiver<Cmd>) {
    let mut pads = Pads::default();
    loop {
        // Nothing to look after while there's no controller.
        let next = if pads.slots.is_empty() {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(if pads.has_news(Instant::now()) { RUMBLE_GAP } else { TICK })
        };
        match next {
            Ok(Cmd::Set { peer, pad, reply }) => {
                let result = pads.set(peer, pad, reply.is_some(), |plug| plug_in(peer, plug), Instant::now);
                if let Err(e) = &result {
                    tracing::debug!(peer = %peer.short(), error = %e, "controller not set");
                }
                if let Some(reply) = reply {
                    let _ = reply.send(result);
                }
            }
            Ok(Cmd::Off { peer }) => pads.off(peer, Instant::now()),
            Ok(Cmd::Rumble { peer, plug, rumble }) => {
                pads.rumble(peer, plug, rumble, Instant::now());
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        pads.let_go_of_quiet(Instant::now());
        *PLUGGED_IN.lock().unwrap_or_else(|e| e.into_inner()) = pads.phones();
        for (peer, rumble) in pads.rumbles(Instant::now()) {
            if let Some(node) = crate::core_host::node() {
                // A phone from before rumble isn't told, and one that's gone has stopped.
                let _ = node.remote_rumble(peer, rumble);
            }
        }
    }
}

impl<D: Controller> Pads<D> {
    /// Sets `peer`'s controller to `pad`, with `plug_in` for a new one, which gets its number. `reliable` when the
    /// phone waits for the answer, rather than a datagram.
    fn set(
        &mut self,
        peer: DeviceId,
        pad: PadState,
        reliable: bool,
        plug_in: impl FnOnce(u64) -> Result<D, String>,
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
        self.plugs += 1;
        let plug = self.plugs;
        let device = plug_in(plug);
        // That can take over a second. The other phones' updates wait in the queue
        // meanwhile, so it doesn't count as their silence.
        let took = clock().saturating_duration_since(now);
        for slot in self.slots.values_mut() {
            slot.seen += took;
        }
        let mut device = device?;
        device.update(&pad)?;
        self.left.remove(&peer);
        let slot = Slot {
            device,
            pad,
            seen: now,
            released: false,
            plug,
            rumble: PadRumble::default(),
            rumble_since: now,
            said: None,
        };
        self.slots.insert(peer, slot);
        Ok(())
    }

    /// Whose controllers are plugged in, always in the same order.
    fn phones(&self) -> Vec<DeviceId> {
        let mut phones: Vec<DeviceId> = self.slots.keys().copied().collect();
        phones.sort_unstable();
        phones
    }

    /// Unplugs `peer`'s controller.
    fn off(&mut self, peer: DeviceId, now: Instant) {
        if self.slots.remove(&peer).is_some() {
            self.left.insert(peer, now);
        }
    }

    /// A game set the motors of `peer`'s controller with the number `plug`.
    fn rumble(&mut self, peer: DeviceId, plug: u64, rumble: PadRumble, now: Instant) {
        let slot = self.slots.get_mut(&peer).filter(|slot| slot.plug == plug && slot.rumble != rumble);
        if let Some(slot) = slot {
            slot.rumble = rumble;
            slot.rumble_since = now;
        }
    }

    /// Whether a phone is still to hear of a change.
    fn has_news(&self, now: Instant) -> bool {
        self.slots.values().any(|slot| slot.has_news(now))
    }

    /// The phones to tell now how their controllers vibrate.
    fn rumbles(&mut self, now: Instant) -> Vec<(DeviceId, PadRumble)> {
        let mut tell = Vec::new();
        for (peer, slot) in &mut self.slots {
            let felt = slot.felt(now);
            let every = if slot.has_news(now) {
                RUMBLE_GAP
            } else if felt != PadRumble::default() {
                RUMBLE_AGAIN
            } else {
                continue;
            };
            if slot.said.is_none_or(|(_, at)| now.saturating_duration_since(at) >= every) {
                slot.said = Some((felt, now));
                tell.push((*peer, felt));
            }
        }
        tell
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
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    use nectarlink_core::{PAD_DRIVER_MISSING, PadRumble, PadState};
    use vigem_client::{Client, TargetId, XButtons, XGamepad, XRequestNotification, Xbox360Wired};

    use super::Feel;

    pub struct Pad {
        target: Xbox360Wired<Client>,
        /// Tells the thread that listens for rumble that the controller goes.
        over: Arc<AtomicBool>,
    }

    pub fn available() -> bool {
        true
    }

    impl Pad {
        pub fn plug_in(feel: Feel) -> Result<Self, String> {
            let client = Client::connect().map_err(|e| match e {
                vigem_client::Error::BusNotFound => PAD_DRIVER_MISSING.to_owned(),
                other => format!("couldn't reach the controller driver: {other}"),
            })?;
            let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
            target.plugin().map_err(|e| format!("couldn't plug in a controller: {e}"))?;
            target.wait_ready().map_err(|e| format!("the controller didn't get ready: {e}"))?;
            let over = Arc::new(AtomicBool::new(false));
            // Without it the controller plays all the same.
            match target.request_notification() {
                Ok(motors) => listen(motors, over.clone(), feel),
                Err(e) => tracing::debug!(error = %e, "no rumble from the controller driver"),
            }
            Ok(Self { target, over })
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
            self.target.update(&report).map_err(|e| format!("controller update failed: {e}"))
        }
    }

    impl Drop for Pad {
        fn drop(&mut self) {
            // Before the controller goes: the driver then ends the wait of `listen`.
            self.over.store(true, Ordering::Release);
        }
    }

    /// Hands what games ask of the motors to `feel`, until the controller is unplugged.
    fn listen(motors: XRequestNotification, over: Arc<AtomicBool>, feel: Feel) {
        let listening = std::thread::Builder::new().name("gamepad-rumble".into()).spawn(move || {
            // The driver writes into it while it waits, so it stays in one place.
            let mut motors = Box::pin(motors);
            while !over.load(Ordering::Acquire) {
                motors.as_mut().request();
                match motors.as_mut().poll(true) {
                    Ok(Some(now)) => feel(PadRumble { strong: now.large_motor, weak: now.small_motor }),
                    Ok(None) => {}
                    Err(_) => return,
                }
            }
        });
        if let Err(e) = listening {
            tracing::debug!(error = %e, "can't listen for the controller's rumble");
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
            assert_eq!(
                super::Pad::plug_in(Box::new(|_| {})).err().as_deref(),
                Some(nectarlink_core::PAD_DRIVER_MISSING)
            );
        }
    }
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)] // The uinput ioctls, as in `linux::input`.
mod backend {
    //! A `/dev/uinput` controller that says it's an Xbox 360 one, so SDL,
    //! Steam and games map its buttons without asking. Its rumble is a uinput
    //! device's force feedback: this app keeps the effects games load and says
    //! when they play, as the kernel's own drivers do with a real controller.
    use std::{
        ffi::{c_int, c_ulong, c_void},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread::JoinHandle,
        time::{Duration, Instant},
    };

    use nectarlink_core::{PadRumble, PadState};

    use super::Feel;
    use crate::platform::wake::Waker;

    const EV_SYN: u16 = 0x00;
    const EV_KEY: u16 = 0x01;
    const EV_ABS: u16 = 0x03;
    const EV_FF: u16 = 0x15;
    /// What the kernel asks of this app: to take an effect a game loaded, or drop one.
    const EV_UINPUT: u16 = 0x0101;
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

    const FF_RUMBLE: u16 = 0x50;
    const FF_GAIN: u16 = 0x60;
    const UI_FF_UPLOAD: u16 = 1;
    const UI_FF_ERASE: u16 = 2;
    /// As many effects at once as the kernel's own drivers for controllers take.
    const EFFECTS: usize = 16;

    const BUS_USB: u16 = 0x03;
    const UI_DEV_CREATE: c_ulong = 0x5501;
    const UI_DEV_DESTROY: c_ulong = 0x5502;
    const UI_DEV_SETUP: c_ulong = 0x405c_5503;
    const UI_ABS_SETUP: c_ulong = 0x401c_5504;
    const UI_SET_EVBIT: c_ulong = 0x4004_5564;
    const UI_SET_KEYBIT: c_ulong = 0x4004_5565;
    const UI_SET_ABSBIT: c_ulong = 0x4004_5567;
    const UI_SET_FFBIT: c_ulong = 0x4004_556b;
    const UI_BEGIN_FF_UPLOAD: c_ulong = uinput_request(3, 200, size_of::<libc::uinput_ff_upload>());
    const UI_END_FF_UPLOAD: c_ulong = uinput_request(1, 201, size_of::<libc::uinput_ff_upload>());
    const UI_BEGIN_FF_ERASE: c_ulong = uinput_request(3, 202, size_of::<libc::uinput_ff_erase>());
    const UI_END_FF_ERASE: c_ulong = uinput_request(1, 203, size_of::<libc::uinput_ff_erase>());

    /// The number of a uinput ioctl. `way` is 1 for one that takes its argument, 3 for one
    /// that fills it in too.
    const fn uinput_request(way: c_ulong, number: c_ulong, size: usize) -> c_ulong {
        (way << 30) | ((size as c_ulong) << 16) | (0x55 << 8) | number
    }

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
        motors: Option<Motors>,
    }

    /// The thread that answers the kernel about effects and plays them.
    struct Motors {
        over: Arc<AtomicBool>,
        waker: Arc<Waker>,
        thread: JoinHandle<()>,
    }

    /// Whether this app may write to `/dev/uinput` (the user is in the
    /// group that owns it, or a udev rule lets them).
    pub fn available() -> bool {
        [c"/dev/uinput", c"/dev/input/uinput"]
            .iter()
            // SAFETY: each path is a valid null-terminated C string.
            .any(|path| unsafe { libc::access(path.as_ptr(), libc::W_OK) } == 0)
    }

    /// Opens uinput, and says whether it can be read too, which rumble needs. A rule of the
    /// user's own may allow writing only.
    fn open_uinput() -> Option<(c_int, bool)> {
        for (way, reads) in [(libc::O_RDWR, true), (libc::O_WRONLY, false)] {
            for path in [c"/dev/uinput", c"/dev/input/uinput"] {
                // SAFETY: `path` is a valid null-terminated C string.
                let fd = unsafe { libc::open(path.as_ptr(), way | libc::O_NONBLOCK | libc::O_CLOEXEC) };
                if fd >= 0 {
                    return Some((fd, reads));
                }
            }
        }
        None
    }

    impl Pad {
        pub fn plug_in(feel: Feel) -> Result<Self, String> {
            let (fd, reads) = open_uinput().ok_or("can't open /dev/uinput")?;
            let mut pad = Self { fd, last: None, motors: None };
            // A game that loads an effect waits for this app's answer, so it's offered only
            // where the answer will come.
            let waker = if reads { Waker::new().ok() } else { None };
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
                let rumbles = waker.is_some()
                    && libc::ioctl(fd, UI_SET_EVBIT, c_int::from(EV_FF)) >= 0
                    && [FF_RUMBLE, FF_GAIN]
                        .iter()
                        .all(|bit| libc::ioctl(fd, UI_SET_FFBIT, c_int::from(*bit)) >= 0);
                // An Xbox 360 controller's IDs: the mapping everyone knows.
                let mut setup = UinputSetup {
                    id: InputId { bustype: BUS_USB, vendor: 0x045e, product: 0x028e, version: 0x0110 },
                    name: [0u8; 80],
                    ff_effects_max: if rumbles { EFFECTS as u32 } else { 0 },
                };
                let name = b"NectarLink Controller";
                setup.name[..name.len()].copy_from_slice(name);
                if libc::ioctl(fd, UI_DEV_SETUP, &setup) < 0 || libc::ioctl(fd, UI_DEV_CREATE) < 0 {
                    return Err("couldn't create the controller".into());
                }
            }
            if let Some(waker) = waker {
                let (over, waker) = (Arc::new(AtomicBool::new(false)), Arc::new(waker));
                let (ends, wakes) = (over.clone(), waker.clone());
                let thread = std::thread::Builder::new()
                    .name("gamepad-rumble".into())
                    .spawn(move || run_motors(fd, &wakes, &ends, &feel))
                    .map_err(|e| format!("couldn't start the controller's rumble: {e}"))?;
                pad.motors = Some(Motors { over, waker, thread });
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

    /// Reads one `input_event`, when there is one.
    fn read_event(fd: c_int) -> Option<(u16, u16, i32)> {
        let mut ev = InputEvent { tv_sec: 0, tv_usec: 0, type_: 0, code: 0, value: 0 };
        let size = std::mem::size_of::<InputEvent>();
        // SAFETY: `ev` is a repr(C) `input_event` the kernel fills whole.
        let n = unsafe { libc::read(fd, (&raw mut ev).cast::<c_void>(), size) };
        (n == size as isize).then_some((ev.type_, ev.code, ev.value))
    }

    /// Answers the kernel about the effects of the uinput device `fd` and tells `feel` how the
    /// motors run, each time that changes. Until `over` is set and `waker` woken; `fd` stays
    /// open that long.
    fn run_motors(fd: c_int, waker: &Waker, over: &AtomicBool, feel: &Feel) {
        let mut effects = Effects::default();
        let mut felt = PadRumble::default();
        loop {
            if !waker.wait(Some(fd), effects.next_change(Instant::now())) || over.load(Ordering::Acquire) {
                return;
            }
            while let Some((type_, code, value)) = read_event(fd) {
                match (type_, code) {
                    (EV_UINPUT, UI_FF_UPLOAD) => take_effect(fd, value, &mut effects),
                    (EV_UINPUT, UI_FF_ERASE) => drop_effect(fd, value, &mut effects),
                    (EV_FF, FF_GAIN) => effects.gain = value.clamp(0, 0xffff) as u32,
                    (EV_FF, id) => effects.play(id, value, Instant::now()),
                    _ => {}
                }
            }
            let now = effects.rumble(Instant::now());
            if now != felt {
                felt = now;
                feel(now);
            }
        }
    }

    /// Takes the effect of the kernel's request number `request`.
    fn take_effect(fd: c_int, request: i32, effects: &mut Effects) {
        // SAFETY: plain numbers, for which all zeroes is a value.
        let mut upload: libc::uinput_ff_upload = unsafe { std::mem::zeroed() };
        upload.request_id = request as u32;
        // SAFETY: `fd` is an open uinput descriptor and `upload` the struct both ioctls take.
        unsafe {
            if libc::ioctl(fd, UI_BEGIN_FF_UPLOAD, &raw mut upload) >= 0 {
                effects.put(&upload.effect, Instant::now());
                upload.retval = 0;
                let _ = libc::ioctl(fd, UI_END_FF_UPLOAD, &raw const upload);
            }
        }
    }

    /// Drops the effect of the kernel's request number `request`.
    fn drop_effect(fd: c_int, request: i32, effects: &mut Effects) {
        let mut erase = libc::uinput_ff_erase { request_id: request as u32, retval: 0, effect_id: 0 };
        // SAFETY: `fd` is an open uinput descriptor and `erase` the struct both ioctls take.
        unsafe {
            if libc::ioctl(fd, UI_BEGIN_FF_ERASE, &raw mut erase) >= 0 {
                if let Some(slot) = effects.loaded.get_mut(erase.effect_id as usize) {
                    *slot = None;
                }
                erase.retval = 0;
                let _ = libc::ioctl(fd, UI_END_FF_ERASE, &raw const erase);
            }
        }
    }

    /// One rumble a game loaded.
    #[derive(Clone, Copy)]
    struct Effect {
        strong: u16,
        weak: u16,
        /// How long it waits before each time it runs, and runs; without a length it goes on.
        delay: Duration,
        length: Duration,
        /// Since when it plays, and how many times over.
        playing: Option<(Instant, u32)>,
    }

    impl Effect {
        /// Whether it runs at `now`, and how long until that changes (`None`: not by itself).
        fn at(&self, now: Instant) -> (bool, Option<Duration>) {
            let Some((since, times)) = self.playing else { return (false, None) };
            let passed = now.saturating_duration_since(since);
            if self.length.is_zero() {
                return (passed >= self.delay, self.delay.checked_sub(passed).filter(|left| !left.is_zero()));
            }
            let round = self.delay + self.length;
            if passed >= round * times {
                return (false, None);
            }
            let within = Duration::from_nanos((passed.as_nanos() % round.as_nanos()) as u64);
            if within < self.delay {
                (false, Some(self.delay - within))
            } else {
                (true, Some(round - within))
            }
        }
    }

    /// The effects games loaded into one controller.
    struct Effects {
        loaded: [Option<Effect>; EFFECTS],
        /// How strong all of it is, up to 0xffff.
        gain: u32,
    }

    impl Default for Effects {
        fn default() -> Self {
            Self { loaded: [None; EFFECTS], gain: 0xffff }
        }
    }

    impl Effects {
        /// Takes `effect`, in place of the one with its number. One that plays goes on as the
        /// new one, from its start.
        fn put(&mut self, effect: &libc::ff_effect, now: Instant) {
            let Some(slot) = usize::try_from(effect.id).ok().and_then(|id| self.loaded.get_mut(id)) else {
                return;
            };
            // `ff_rumble_effect`, at the start of the union.
            let motors = effect.u[0].to_ne_bytes();
            *slot = (effect.type_ == FF_RUMBLE).then(|| Effect {
                strong: u16::from_ne_bytes([motors[0], motors[1]]),
                weak: u16::from_ne_bytes([motors[2], motors[3]]),
                delay: Duration::from_millis(effect.replay.delay.into()),
                length: Duration::from_millis(effect.replay.length.into()),
                playing: slot.and_then(|old| old.playing).map(|(_, times)| (now, times)),
            });
        }

        /// Plays the effect `id` that many `times`, or stops it at 0.
        fn play(&mut self, id: u16, times: i32, now: Instant) {
            if let Some(Some(effect)) = self.loaded.get_mut(usize::from(id)) {
                effect.playing =
                    u32::try_from(times).ok().filter(|times| *times > 0).map(|times| (now, times));
            }
        }

        /// How the motors run at `now`: everything that plays, together.
        fn rumble(&self, now: Instant) -> PadRumble {
            let running = self.loaded.iter().flatten().filter(|effect| effect.at(now).0);
            let (strong, weak) =
                running.fold((0u32, 0u32), |(s, w), e| (s + u32::from(e.strong), w + u32::from(e.weak)));
            let motor = |sum: u32| {
                let level = u64::from(sum.min(0xffff)) * u64::from(self.gain) / 0xffff;
                // 0xffff is 255, and the faintest is still something.
                u8::try_from(level.div_ceil(257)).unwrap_or(u8::MAX)
            };
            PadRumble { strong: motor(strong), weak: motor(weak) }
        }

        /// How long until one starts or ends by itself.
        fn next_change(&self, now: Instant) -> Option<Duration> {
            let next = self.loaded.iter().flatten().filter_map(|effect| effect.at(now).1).min();
            // `poll` counts whole milliseconds: a little late rather than again and again.
            next.map(|left| left + Duration::from_millis(1))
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
            // Its thread uses the descriptor, so that ends first.
            if let Some(motors) = self.motors.take() {
                motors.over.store(true, Ordering::Release);
                motors.waker.wake();
                let _ = motors.thread.join();
            }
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

        /// The numbers in the kernel's `uinput.h` for a 64-bit PC.
        #[test]
        #[cfg(target_pointer_width = "64")]
        fn the_rumble_requests_have_the_kernels_numbers() {
            assert_eq!(UI_BEGIN_FF_UPLOAD, 0xc068_55c8);
            assert_eq!(UI_END_FF_UPLOAD, 0x4068_55c9);
            assert_eq!(UI_BEGIN_FF_ERASE, 0xc00c_55ca);
            assert_eq!(UI_END_FF_ERASE, 0x400c_55cb);
        }

        /// A rumble as a game loads it.
        fn effect(id: i16, strong: u16, weak: u16, delay: u16, length: u16) -> libc::ff_effect {
            // SAFETY: plain numbers, for which all zeroes is a value.
            let mut effect: libc::ff_effect = unsafe { std::mem::zeroed() };
            effect.type_ = FF_RUMBLE;
            effect.id = id;
            effect.replay.delay = delay;
            effect.replay.length = length;
            // SAFETY: the union starts with `ff_rumble_effect`, two u16.
            unsafe { (&raw mut effect.u).cast::<[u16; 2]>().write([strong, weak]) };
            effect
        }

        #[test]
        fn an_effect_runs_for_its_length_as_often_as_asked() {
            let start = Instant::now();
            let at = |ms| start + Duration::from_millis(ms);
            let mut effects = Effects::default();
            effects.put(&effect(3, 0xffff, 0x0101, 0, 100), start);
            assert_eq!(effects.rumble(start), PadRumble::default(), "loaded isn't played");
            assert_eq!(effects.next_change(start), None);
            effects.play(3, 2, start);
            assert_eq!(effects.rumble(at(0)), PadRumble { strong: 255, weak: 1 });
            assert_eq!(effects.next_change(at(40)), Some(Duration::from_millis(61)));
            assert_eq!(effects.rumble(at(150)).strong, 255, "the second time");
            assert_eq!(effects.rumble(at(200)), PadRumble::default());
            assert_eq!(effects.next_change(at(200)), None);
            // Stopped before its end.
            effects.play(3, 1, at(300));
            effects.play(3, 0, at(310));
            assert_eq!(effects.rumble(at(310)), PadRumble::default());
        }

        #[test]
        fn a_delay_waits_and_no_length_goes_on() {
            let start = Instant::now();
            let at = |ms| start + Duration::from_millis(ms);
            let mut effects = Effects::default();
            effects.put(&effect(0, 0x8000, 0, 50, 0), start);
            effects.play(0, 1, start);
            assert_eq!(effects.rumble(at(49)), PadRumble::default());
            assert_eq!(effects.next_change(at(10)), Some(Duration::from_millis(41)));
            assert_eq!(effects.rumble(at(50)).strong, 128);
            assert_eq!(effects.rumble(at(60_000)).strong, 128);
            assert_eq!(effects.next_change(at(60_000)), None);
        }

        #[test]
        fn effects_add_up_and_a_new_strength_goes_on_at_once() {
            let start = Instant::now();
            let mut effects = Effects::default();
            effects.put(&effect(0, 0xc000, 0, 0, 0), start);
            effects.put(&effect(1, 0xc000, 0x4000, 0, 0), start);
            effects.play(0, 1, start);
            effects.play(1, 1, start);
            assert_eq!(effects.rumble(start), PadRumble { strong: 255, weak: 64 });
            // Games change a running one by loading it again, without playing it again.
            effects.put(&effect(1, 0, 0, 0, 0), start);
            assert_eq!(effects.rumble(start), PadRumble { strong: 192, weak: 0 });
            effects.gain = 0x8000;
            assert_eq!(effects.rumble(start).strong, 96);
            // Numbers no game was given do nothing.
            effects.put(&effect(-1, 0xffff, 0xffff, 0, 0), start);
            effects.put(&effect(16, 0xffff, 0xffff, 0, 0), start);
            effects.play(40, 1, start);
            assert_eq!(effects.rumble(start).strong, 96);
        }

        /// Opens the controller's node among the input devices, as a game does.
        fn open_node(way: c_int) -> (std::path::PathBuf, c_int) {
            let node = std::fs::read_dir("/sys/class/input")
                .unwrap()
                .filter_map(Result::ok)
                .filter(|e| e.file_name().to_string_lossy().starts_with("event"))
                .find(|e| {
                    std::fs::read_to_string(e.path().join("device/name"))
                        .is_ok_and(|n| n.trim() == "NectarLink Controller")
                })
                .expect("the controller is listed in /sys/class/input");
            let dev =
                std::ffi::CString::new(format!("/dev/input/{}", node.file_name().to_string_lossy())).unwrap();
            // SAFETY: `dev` is a valid C string; the caller closes the descriptor.
            let fd = unsafe { libc::open(dev.as_ptr(), way | libc::O_NONBLOCK | libc::O_CLOEXEC) };
            assert!(fd >= 0, "open {dev:?}");
            (node.path(), fd)
        }

        /// Loads and plays a rumble the way a game does and waits for it here. By hand, like
        /// the test below: `cargo test -p nectarlink-desktop uinput_ -- --ignored --test-threads 1`.
        #[test]
        #[ignore = "needs /dev/uinput and /dev/input access"]
        fn uinput_rumble_is_felt() {
            const EVIOCSFF: c_ulong = (1 << 30) | ((size_of::<libc::ff_effect>() as c_ulong) << 16) | 0x4580;
            let (tell, felt) = std::sync::mpsc::channel();
            let pad = Pad::plug_in(Box::new(move |rumble| tell.send(rumble).unwrap())).expect("plug in");
            std::thread::sleep(Duration::from_millis(300));
            let (_, fd) = open_node(libc::O_RDWR);
            let mut rumble = effect(-1, 0xffff, 0x8000, 0, 200);
            // SAFETY: `fd` is an open evdev node and `rumble` the struct this ioctl takes.
            assert!(unsafe { libc::ioctl(fd, EVIOCSFF, &raw mut rumble) } >= 0, "load the effect");
            let play = InputEvent { tv_sec: 0, tv_usec: 0, type_: EV_FF, code: rumble.id as u16, value: 1 };
            let size = size_of::<InputEvent>();
            // SAFETY: `play` is a repr(C) `input_event` written whole to `fd`.
            let written = unsafe { libc::write(fd, (&raw const play).cast::<c_void>(), size) };
            assert_eq!(written, size as isize);
            let wait = Duration::from_secs(2);
            assert_eq!(felt.recv_timeout(wait), Ok(PadRumble { strong: 255, weak: 128 }));
            assert_eq!(felt.recv_timeout(wait), Ok(PadRumble::default()), "after its 200 ms");

            // A program that goes in the middle of an endless one: the kernel stops and drops
            // what it loaded.
            let mut endless = effect(-1, 0xffff, 0, 0, 0);
            // SAFETY: as above.
            assert!(unsafe { libc::ioctl(fd, EVIOCSFF, &raw mut endless) } >= 0, "load the endless effect");
            let play = InputEvent { code: endless.id as u16, ..play };
            // SAFETY: as above.
            let written = unsafe { libc::write(fd, (&raw const play).cast::<c_void>(), size) };
            assert_eq!(written, size as isize);
            assert_eq!(felt.recv_timeout(wait), Ok(PadRumble { strong: 255, weak: 0 }));
            // SAFETY: `fd` was opened above and isn't used after this.
            unsafe { libc::close(fd) };
            assert_eq!(felt.recv_timeout(wait), Ok(PadRumble::default()), "its file closed");
            let unplugging = Instant::now();
            drop(pad);
            assert!(unplugging.elapsed() < wait, "its thread ends with it");
        }

        /// Plugs in a real uinput controller and reads it back the way a game
        /// would. Needs write access to `/dev/uinput` and read access to
        /// `/dev/input`, so it's run by hand (as root in WSL):
        /// `cargo test -p nectarlink-desktop uinput_controller -- --ignored`.
        #[test]
        #[ignore = "needs /dev/uinput and /dev/input access"]
        fn uinput_controller_reports_what_it_was_given() {
            let mut pad = Pad::plug_in(Box::new(|_| {})).expect("plug in");
            std::thread::sleep(std::time::Duration::from_millis(300));
            let (node, fd) = open_node(libc::O_RDONLY);
            let ids = node.join("device/id");
            assert_eq!(std::fs::read_to_string(ids.join("vendor")).unwrap().trim(), "045e");
            assert_eq!(std::fs::read_to_string(ids.join("product")).unwrap().trim(), "028e");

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
        pub fn plug_in(_feel: super::Feel) -> Result<Self, String> {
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
            Self { pads: Pads::default(), now: Cell::new(Instant::now()), shown: HashMap::new() }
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
            let plug_in = |_| {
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
    fn a_rumble_is_told_at_once_again_while_it_lasts_and_when_it_ends() {
        let mut pc = Pc::new();
        pc.set(ONE, PadState::default(), 0);
        let plug = pc.pads.slots[&ONE].plug;
        assert!(pc.pads.rumbles(pc.now.get()).is_empty(), "still, as every controller starts");
        let hit = PadRumble { strong: 200, weak: 0 };
        pc.pads.rumble(ONE, plug, hit, pc.now.get());
        assert_eq!(pc.pads.rumbles(pc.now.get()), [(ONE, hit)]);
        pc.wait(249);
        assert!(pc.pads.rumbles(pc.now.get()).is_empty());
        pc.wait(1);
        assert_eq!(pc.pads.rumbles(pc.now.get()), [(ONE, hit)]);

        // Changes that come faster than the phone needs them: the newest one goes.
        pc.pads.rumble(ONE, plug, PadRumble { strong: 90, weak: 0 }, pc.now.get());
        assert!(pc.pads.rumbles(pc.now.get()).is_empty() && pc.pads.has_news(pc.now.get()));
        pc.pads.rumble(ONE, plug, PadRumble::default(), pc.now.get());
        pc.wait(16);
        assert_eq!(pc.pads.rumbles(pc.now.get()), [(ONE, PadRumble::default())]);
        assert!(!pc.pads.has_news(pc.now.get()));
        pc.wait(5_000);
        assert!(pc.pads.rumbles(pc.now.get()).is_empty(), "its end is told once");
    }

    #[test]
    fn a_rumble_nobody_changes_ends_until_the_next_one() {
        let mut pc = Pc::new();
        pc.set(ONE, PadState::default(), 0);
        let plug = pc.pads.slots[&ONE].plug;
        let hit = PadRumble { strong: 200, weak: 0 };
        pc.pads.rumble(ONE, plug, hit, pc.now.get());
        for _ in 0..40 {
            assert_eq!(pc.pads.rumbles(pc.now.get()), [(ONE, hit)]);
            pc.wait(250);
            // The game saying the same again is no change.
            pc.pads.rumble(ONE, plug, hit, pc.now.get());
        }
        assert_eq!(pc.pads.rumbles(pc.now.get()), [(ONE, PadRumble::default())], "10 seconds");
        pc.wait(60_000);
        pc.pads.rumble(ONE, plug, hit, pc.now.get());
        assert!(pc.pads.rumbles(pc.now.get()).is_empty(), "quiet from then on");

        // Another strength starts it again, and so does the same one after a stop.
        let light = PadRumble { strong: 0, weak: 80 };
        pc.pads.rumble(ONE, plug, light, pc.now.get());
        assert_eq!(pc.pads.rumbles(pc.now.get()), [(ONE, light)]);
        pc.wait(10_000);
        assert_eq!(pc.pads.rumbles(pc.now.get()), [(ONE, PadRumble::default())]);
        pc.pads.rumble(ONE, plug, PadRumble::default(), pc.now.get());
        pc.pads.rumble(ONE, plug, light, pc.now.get());
        pc.wait(16);
        assert_eq!(pc.pads.rumbles(pc.now.get()), [(ONE, light)]);
    }

    #[test]
    fn a_rumble_that_keeps_changing_never_ends() {
        let mut pc = Pc::new();
        pc.set(ONE, PadState::default(), 0);
        let plug = pc.pads.slots[&ONE].plug;
        for second in 0..60 {
            let engine = PadRumble { strong: 100 + second % 2, weak: 0 };
            pc.pads.rumble(ONE, plug, engine, pc.now.get());
            assert_eq!(pc.pads.rumbles(pc.now.get()), [(ONE, engine)], "second {second}");
            pc.wait(1_000);
        }
    }

    #[test]
    fn a_controller_that_went_vibrates_no_more() {
        let mut pc = Pc::new();
        pc.update(ONE, PadState::default(), true, 0);
        let old = pc.pads.slots[&ONE].plug;
        pc.pads.off(ONE, pc.now.get());
        pc.pads.rumble(ONE, old, PadRumble { strong: 1, weak: 1 }, pc.now.get());
        pc.update(ONE, PadState::default(), true, 0);
        pc.pads.rumble(ONE, old, PadRumble { strong: 9, weak: 9 }, pc.now.get());
        assert!(!pc.pads.has_news(pc.now.get()), "that was the one before");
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
    fn a_controller_counts_as_plugged_in_until_its_phone_leaves_or_falls_silent() {
        let mut pc = Pc::new();
        assert!(pc.pads.phones().is_empty());
        pc.set(TWO, PadState::default(), 0);
        pc.set(ONE, holding_a(), 0);
        assert_eq!(pc.pads.phones(), [ONE, TWO]);
        pc.pads.off(ONE, pc.now.get());
        assert_eq!(pc.pads.phones(), [TWO]);
        pc.wait(60_000);
        pc.quiet();
        assert!(pc.pads.phones().is_empty());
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
