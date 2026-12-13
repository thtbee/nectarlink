// SPDX-License-Identifier: GPL-3.0-or-later
//! The pen tablet the phone's stylus draws on (`crate::pen_player`): a uinput
//! device, "NectarLink Pen", that libinput and the compositor take for a
//! display tablet, so drawing apps get its pressure, tilt, hover, side
//! buttons and eraser.
//!
//! Positions keep the pen's precision (a pixel is [`UNITS_PER_PIXEL`] axis
//! units) and nothing is smoothed: libinput doesn't smooth virtual tablets
//! either, so the strokes are the pen's own.

#![allow(unsafe_code)]

use std::{
    ffi::{c_int, c_ulong, c_void},
    io,
    sync::{Condvar, Mutex},
    time::Instant,
};

use nectarlink_core::{PenContact, PenSample, PenTool};

use super::input::{
    EV_KEY, EV_SYN, InputEvent, InputId, SYN_REPORT, UI_DEV_CREATE, UI_DEV_DESTROY, UI_DEV_SETUP,
    UI_SET_EVBIT, UI_SET_KEYBIT, UinputSetup, display_dimensions, open_uinput, uinput_writable,
};
use crate::pen_player::{Alarm, Tablet};

// ---- Linux input event codes for a pen tablet ----
const EV_ABS: u16 = 0x03;

const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_PRESSURE: u16 = 0x18;
const ABS_DISTANCE: u16 = 0x19;
const ABS_TILT_X: u16 = 0x1a;
const ABS_TILT_Y: u16 = 0x1b;

const BTN_TOOL_PEN: u16 = 0x140;
const BTN_TOOL_RUBBER: u16 = 0x141;
const BTN_TOUCH: u16 = 0x14a;
const BTN_STYLUS: u16 = 0x14b;
const BTN_STYLUS2: u16 = 0x14c;

/// The tablet lies on a screen: the pen is where it points, not a mouse.
const INPUT_PROP_DIRECT: u16 = 0x01;
const BUS_VIRTUAL: u16 = 0x06;

const UI_SET_ABSBIT: c_ulong = 0x4004_5567;
const UI_SET_PROPBIT: c_ulong = 0x4004_556e;
const UI_ABS_SETUP: c_ulong = 0x401c_5504;

const DEVICE_NAME: &[u8] = b"NectarLink Pen";

/// Axis units per pixel of the screen shown, so a position between pixels
/// stays between them.
const UNITS_PER_PIXEL: i32 = 16;
/// Axis units per millimetre, as for a screen of 96 pixels to the inch.
/// libinput only takes a tablet that has a size, and compositors (niri,
/// Mutter) keep its shape, so both axes share it.
const UNITS_PER_MM: i32 = 60;
const PRESSURE_MAX: i32 = 65_535;
/// libinput decides a pen touches from its pressure alone, once it passes 5%
/// of the axis (and lets go below 1%), whatever `BTN_TOUCH` says. The phone
/// already decided the tip is down, so the pressure of a touching pen starts
/// just above that, and the lightest touch still draws.
const TOUCHING_PRESSURE_FLOOR: i32 = PRESSURE_MAX * 6 / 100;
const TILT_UNITS_PER_DEGREE: f32 = 100.0;
const TILT_MAX: i32 = 9_000;
/// Tilt resolution in units per radian, as the kernel counts it: 100 units a
/// degree.
const TILT_UNITS_PER_RADIAN: i32 = 5_730;
const DISTANCE_MAX: i32 = 1_023;
/// The distance a hovering pen reports. libinput uses distance only for
/// mouse and lens tools, but a tablet with the axis is spared its guessing of
/// a worn nib's pressure from the first few touches.
const HOVER_DISTANCE: i32 = DISTANCE_MAX / 2;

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

// `UI_ABS_SETUP` carries the size of `struct uinput_abs_setup`.
const _: () = assert!(std::mem::size_of::<UinputAbsSetup>() == 28);

/// One evdev event: type, code and value.
type Event = (u16, u16, i32);

/// The axes' extent for a screen of a given size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Axes {
    x_max: i32,
    y_max: i32,
}

impl Axes {
    fn for_screen((width, height): (i32, i32)) -> Self {
        Self { x_max: width.max(1) * UNITS_PER_PIXEL, y_max: height.max(1) * UNITS_PER_PIXEL }
    }

    /// Where `sample` puts the pen, and how it leans.
    fn place(&self, sample: &PenSample, events: &mut Vec<Event>) {
        let along = |fraction: f32, max: i32| (fraction.clamp(0.0, 1.0) * max as f32).round() as i32;
        let tilt =
            |degrees: f32| ((degrees * TILT_UNITS_PER_DEGREE).round() as i32).clamp(-TILT_MAX, TILT_MAX);
        events.extend([
            (EV_ABS, ABS_X, along(sample.x, self.x_max)),
            (EV_ABS, ABS_Y, along(sample.y, self.y_max)),
            (EV_ABS, ABS_TILT_X, tilt(sample.tilt_x)),
            (EV_ABS, ABS_TILT_Y, tilt(sample.tilt_y)),
        ]);
    }
}

fn touching_pressure(pressure: f32) -> i32 {
    let above_floor = pressure.clamp(0.0, 1.0) * (PRESSURE_MAX - TOUCHING_PRESSURE_FLOOR) as f32;
    TOUCHING_PRESSURE_FLOOR + above_floor.round() as i32
}

fn tool_code(tool: PenTool) -> u16 {
    match tool {
        PenTool::Pen => BTN_TOOL_PEN,
        PenTool::Eraser => BTN_TOOL_RUBBER,
    }
}

const BUTTON_CODES: [(u8, u16); 2] = [(PenSample::PRIMARY, BTN_STYLUS), (PenSample::SECONDARY, BTN_STYLUS2)];

/// A pen in the tablet's range, as the device last showed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Near {
    tool: PenTool,
    touching: bool,
    buttons: u8,
}

/// What the device shows of the pen, and the events that change it.
#[derive(Debug, Default)]
struct PenState {
    near: Option<Near>,
}

impl PenState {
    fn touching(&self) -> bool {
        self.near.as_ref().is_some_and(|near| near.touching)
    }

    /// Appends the events that take the device to `sample`, in frames each
    /// ending with a `SYN_REPORT`.
    fn follow(&mut self, sample: &PenSample, axes: Axes, events: &mut Vec<Event>) {
        if sample.contact == PenContact::Away {
            self.take_away(events);
            return;
        }
        if self.near.is_some_and(|near| near.tool != sample.tool) {
            self.take_away(events);
        }
        let near = match self.near {
            Some(near) => near,
            None => {
                // In range with no pressure first: libinput would take any
                // pressure the pen came in with for a worn nib's, and touch
                // only past it.
                axes.place(sample, events);
                events.extend([
                    (EV_ABS, ABS_PRESSURE, 0),
                    (EV_ABS, ABS_DISTANCE, HOVER_DISTANCE),
                    (EV_KEY, tool_code(sample.tool), 1),
                    (EV_SYN, SYN_REPORT, 0),
                ]);
                Near { tool: sample.tool, touching: false, buttons: 0 }
            }
        };
        let touching = sample.contact == PenContact::Touch;
        axes.place(sample, events);
        if touching {
            events.extend([
                (EV_ABS, ABS_PRESSURE, touching_pressure(sample.pressure)),
                (EV_ABS, ABS_DISTANCE, 0),
            ]);
        } else {
            events.extend([(EV_ABS, ABS_PRESSURE, 0), (EV_ABS, ABS_DISTANCE, HOVER_DISTANCE)]);
        }
        if touching != near.touching {
            events.push((EV_KEY, BTN_TOUCH, i32::from(touching)));
        }
        for (bit, code) in BUTTON_CODES {
            let held = sample.buttons & bit != 0;
            if held != (near.buttons & bit != 0) {
                events.push((EV_KEY, code, i32::from(held)));
            }
        }
        events.push((EV_SYN, SYN_REPORT, 0));
        self.near = Some(Near { tool: sample.tool, touching, buttons: sample.buttons });
    }

    /// Appends the events that lift the pen, let go of its buttons and take
    /// it out of range, if it's in range.
    fn take_away(&mut self, events: &mut Vec<Event>) {
        let Some(near) = self.near.take() else { return };
        if near.touching {
            events.extend([(EV_ABS, ABS_PRESSURE, 0), (EV_KEY, BTN_TOUCH, 0)]);
        }
        for (bit, code) in BUTTON_CODES {
            if near.buttons & bit != 0 {
                events.push((EV_KEY, code, 0));
            }
        }
        events.extend([(EV_KEY, tool_code(near.tool), 0), (EV_SYN, SYN_REPORT, 0)]);
    }
}

/// The uinput pen tablet, sized for one screen.
#[derive(Debug)]
struct PenDevice {
    fd: c_int,
    screen: (i32, i32),
    axes: Axes,
    frames: Vec<InputEvent>,
}

impl PenDevice {
    fn create(screen: (i32, i32)) -> io::Result<Self> {
        let fd = open_uinput().ok_or_else(|| io::Error::other("/dev/uinput isn't writable"))?;
        let device = Self { fd, screen, axes: Axes::for_screen(screen), frames: Vec::new() };
        if device.set_up() {
            Ok(device)
        } else {
            // Taken before dropping `device` closes `fd`, which could change it.
            Err(io::Error::last_os_error())
        }
    }

    fn set_up(&self) -> bool {
        let ioctl_int = |request: c_ulong, value: u16| {
            // SAFETY: `self.fd` is an open uinput descriptor; these requests take an int.
            unsafe { libc::ioctl(self.fd, request, c_int::from(value)) >= 0 }
        };
        let axes = [
            (ABS_X, 0, self.axes.x_max, UNITS_PER_MM),
            (ABS_Y, 0, self.axes.y_max, UNITS_PER_MM),
            (ABS_PRESSURE, 0, PRESSURE_MAX, 0),
            (ABS_DISTANCE, 0, DISTANCE_MAX, 0),
            (ABS_TILT_X, -TILT_MAX, TILT_MAX, TILT_UNITS_PER_RADIAN),
            (ABS_TILT_Y, -TILT_MAX, TILT_MAX, TILT_UNITS_PER_RADIAN),
        ];
        let set_up_axis = |&(code, minimum, maximum, resolution): &(u16, i32, i32, i32)| {
            // No fuzz: the kernel would hold back small moves, and the pen's
            // precision is what a tablet is for.
            let setup = UinputAbsSetup {
                code,
                absinfo: AbsInfo { value: 0, minimum, maximum, fuzz: 0, flat: 0, resolution },
            };
            // SAFETY: `setup` is a repr(C) `struct uinput_abs_setup` that outlives the call.
            ioctl_int(UI_SET_ABSBIT, code) && unsafe { libc::ioctl(self.fd, UI_ABS_SETUP, &setup) >= 0 }
        };
        let keys = [BTN_TOOL_PEN, BTN_TOOL_RUBBER, BTN_TOUCH, BTN_STYLUS, BTN_STYLUS2];
        let capable = [EV_SYN, EV_KEY, EV_ABS].into_iter().all(|ev| ioctl_int(UI_SET_EVBIT, ev))
            && keys.into_iter().all(|key| ioctl_int(UI_SET_KEYBIT, key))
            && ioctl_int(UI_SET_PROPBIT, INPUT_PROP_DIRECT)
            && axes.iter().all(set_up_axis);
        if !capable {
            return false;
        }
        let mut setup = UinputSetup {
            id: InputId { bustype: BUS_VIRTUAL, vendor: 0x1d6b, product: 0x0105, version: 1 },
            name: [0u8; 80],
            ff_effects_max: 0,
        };
        setup.name[..DEVICE_NAME.len()].copy_from_slice(DEVICE_NAME);
        // SAFETY: `setup` is a repr(C) `struct uinput_setup` that outlives the call.
        unsafe { libc::ioctl(self.fd, UI_DEV_SETUP, &setup) >= 0 && libc::ioctl(self.fd, UI_DEV_CREATE) >= 0 }
    }

    fn write(&mut self, events: &[Event]) -> bool {
        let frames = &mut self.frames;
        frames.clear();
        frames.extend(events.iter().map(|&(type_, code, value)| InputEvent {
            tv_sec: 0,
            tv_usec: 0,
            type_,
            code,
            value,
        }));
        let size = std::mem::size_of_val(frames.as_slice());
        // SAFETY: `frames` is a slice of repr(C) `input_event`s, `size` bytes long.
        let written = unsafe { libc::write(self.fd, frames.as_ptr().cast::<c_void>(), size) };
        written == size as isize
    }
}

impl Drop for PenDevice {
    fn drop(&mut self) {
        // SAFETY: `self.fd` is a uinput descriptor owned by `self`.
        unsafe {
            let _ = libc::ioctl(self.fd, UI_DEV_DESTROY);
            let _ = libc::close(self.fd);
        }
    }
}

/// The uinput pen tablet ([`Tablet`]): the device, and what it shows of the pen.
#[derive(Debug)]
pub(crate) struct PlatformTablet {
    device: PenDevice,
    state: PenState,
    /// Events waiting for [`Tablet::flush`].
    events: Vec<Event>,
}

/// The screen's size in pixels, as [`note_screen`] last found it: finding it
/// waits on the UI thread, too long to hold the pen's lock for.
static SCREEN: Mutex<Option<(i32, i32)>> = Mutex::new(None);

/// Finds the screen's size for the tablets made from now on.
pub(crate) fn note_screen() {
    let screen = display_dimensions();
    *SCREEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(screen);
}

fn noted_screen() -> (i32, i32) {
    let noted = *SCREEN.lock().unwrap_or_else(|e| e.into_inner());
    noted.unwrap_or_else(display_dimensions)
}

impl Tablet for PlatformTablet {
    const OPENS_AHEAD: bool = true;

    fn open() -> io::Result<Self> {
        let device = PenDevice::create(noted_screen())?;
        Ok(Self { device, state: PenState::default(), events: Vec::new() })
    }

    fn fits_screen(&self) -> bool {
        self.device.screen == noted_screen()
    }

    fn follow(&mut self, sample: &PenSample) {
        self.state.follow(sample, self.device.axes, &mut self.events);
    }

    fn take_away(&mut self) {
        self.state.take_away(&mut self.events);
    }

    fn is_near(&self) -> bool {
        self.state.near.is_some()
    }

    fn is_touching(&self) -> bool {
        self.state.touching()
    }

    fn flush(&mut self) {
        if self.events.is_empty() {
            return;
        }
        if !self.device.write(&self.events) {
            tracing::debug!("the pen tablet took fewer events than were written");
        }
        self.events.clear();
    }
}

/// Wakes the pen's thread ([`Alarm`]): a futex sleep, precise once the thread
/// has no timer slack ([`prime_thread`]).
#[derive(Debug, Default)]
pub(crate) struct PlatformAlarm {
    rung: Mutex<bool>,
    ringing: Condvar,
}

impl PlatformAlarm {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}

impl Alarm for PlatformAlarm {
    fn ring(&self) {
        *self.rung.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.ringing.notify_one();
    }

    fn sleep_until(&self, deadline: Instant) {
        let mut rung = self.rung.lock().unwrap_or_else(|e| e.into_inner());
        while !*rung {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            rung = self.ringing.wait_timeout(rung, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        *rung = false;
    }
}

/// Whether this PC can make a pen tablet (`mirror.pen`).
pub fn is_available() -> bool {
    uinput_writable()
}

/// Lets the pen's thread's sleeps end when asked, not up to 50 µs later as
/// Linux lets them by default, so each sample goes out on time.
pub(crate) fn prime_thread() {
    const TIMER_SLACK_NS: libc::c_ulong = 1;
    // SAFETY: PR_SET_TIMERSLACK only changes this thread's timer slack.
    let set = unsafe { libc::prctl(libc::PR_SET_TIMERSLACK, TIMER_SLACK_NS, 0, 0, 0) };
    if set != 0 {
        tracing::debug!("couldn't tighten the pen thread's timer slack");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Axes = Axes { x_max: 1920 * UNITS_PER_PIXEL, y_max: 1200 * UNITS_PER_PIXEL };

    fn sample(contact: PenContact) -> PenSample {
        PenSample {
            x: 0.5,
            y: 0.25,
            contact,
            tool: PenTool::Pen,
            pressure: if contact == PenContact::Touch { 0.5 } else { 0.0 },
            tilt_x: 12.5,
            tilt_y: -30.0,
            buttons: 0,
            time_us: 0,
        }
    }

    fn follow(state: &mut PenState, sample: PenSample) -> Vec<Event> {
        let mut events = Vec::new();
        state.follow(&sample, SCREEN, &mut events);
        events
    }

    fn value(events: &[Event], type_: u16, code: u16) -> Option<i32> {
        events.iter().rev().find(|e| e.0 == type_ && e.1 == code).map(|e| e.2)
    }

    fn frames(events: &[Event]) -> Vec<&[Event]> {
        events.split_inclusive(|e| *e == (EV_SYN, SYN_REPORT, 0)).collect()
    }

    #[test]
    fn a_pen_comes_into_range_before_it_touches() {
        let mut state = PenState::default();
        let events = follow(&mut state, sample(PenContact::Touch));
        let frames = frames(&events);
        assert_eq!(frames.len(), 2, "{events:?}");
        assert_eq!(value(frames[0], EV_KEY, BTN_TOOL_PEN), Some(1));
        assert_eq!(value(frames[0], EV_ABS, ABS_PRESSURE), Some(0));
        assert_eq!(value(frames[1], EV_KEY, BTN_TOUCH), Some(1));
        assert_eq!(value(frames[1], EV_ABS, ABS_X), Some(960 * UNITS_PER_PIXEL));
        assert_eq!(value(frames[1], EV_ABS, ABS_Y), Some(300 * UNITS_PER_PIXEL));
        assert_eq!(value(frames[1], EV_ABS, ABS_TILT_X), Some(1_250));
        assert_eq!(value(frames[1], EV_ABS, ABS_TILT_Y), Some(-3_000));
        assert_eq!(value(frames[1], EV_ABS, ABS_DISTANCE), Some(0));
    }

    #[test]
    fn any_touch_presses_past_libinputs_threshold() {
        let libinput_touch_threshold = PRESSURE_MAX * 5 / 100;
        assert!(touching_pressure(0.0) > libinput_touch_threshold);
        assert_eq!(touching_pressure(1.0), PRESSURE_MAX);
        assert!(touching_pressure(0.5) < touching_pressure(0.51), "pressure keeps its steps");
    }

    #[test]
    fn hover_touch_hover_away() {
        let mut state = PenState::default();
        follow(&mut state, sample(PenContact::Hover));
        let touch = follow(&mut state, sample(PenContact::Touch));
        assert_eq!(value(&touch, EV_KEY, BTN_TOUCH), Some(1));
        assert_eq!(value(&touch, EV_KEY, BTN_TOOL_PEN), None, "already in range");

        let mut pressed = sample(PenContact::Touch);
        pressed.x = 0.5 + 1.0 / (1920.0 * 4.0);
        let moved = follow(&mut state, pressed);
        assert_eq!(
            value(&moved, EV_ABS, ABS_X),
            Some(960 * UNITS_PER_PIXEL + UNITS_PER_PIXEL / 4),
            "sub-pixel"
        );
        assert_eq!(value(&moved, EV_KEY, BTN_TOUCH), None);

        let lifted = follow(&mut state, sample(PenContact::Hover));
        assert_eq!(value(&lifted, EV_KEY, BTN_TOUCH), Some(0));
        assert_eq!(value(&lifted, EV_ABS, ABS_PRESSURE), Some(0));

        let away = follow(&mut state, sample(PenContact::Away));
        assert_eq!(away, [(EV_KEY, BTN_TOOL_PEN, 0), (EV_SYN, SYN_REPORT, 0)]);
        assert!(follow(&mut state, sample(PenContact::Away)).is_empty());
    }

    #[test]
    fn buttons_and_the_eraser() {
        let mut state = PenState::default();
        let mut held = sample(PenContact::Hover);
        held.buttons = PenSample::PRIMARY;
        let events = follow(&mut state, held);
        assert_eq!(value(&events, EV_KEY, BTN_STYLUS), Some(1));
        assert_eq!(value(&events, EV_KEY, BTN_STYLUS2), None);

        let mut erasing = sample(PenContact::Touch);
        erasing.tool = PenTool::Eraser;
        let events = follow(&mut state, erasing);
        let frames = frames(&events);
        assert_eq!(frames.len(), 3, "out as a pen, in and down as an eraser: {events:?}");
        assert_eq!(value(frames[0], EV_KEY, BTN_STYLUS), Some(0));
        assert_eq!(value(frames[0], EV_KEY, BTN_TOOL_PEN), Some(0));
        assert_eq!(value(frames[1], EV_KEY, BTN_TOOL_RUBBER), Some(1));
        assert_eq!(value(frames[2], EV_KEY, BTN_TOUCH), Some(1));

        let mut away = Vec::new();
        state.take_away(&mut away);
        assert_eq!(
            away,
            [
                (EV_ABS, ABS_PRESSURE, 0),
                (EV_KEY, BTN_TOUCH, 0),
                (EV_KEY, BTN_TOOL_RUBBER, 0),
                (EV_SYN, SYN_REPORT, 0)
            ]
        );
    }

    #[test]
    fn positions_and_tilt_stay_on_their_axes() {
        let mut state = PenState::default();
        let mut corner = sample(PenContact::Hover);
        corner.x = 1.0;
        corner.y = 1.0;
        corner.tilt_x = -90.0;
        corner.tilt_y = 90.0;
        let events = follow(&mut state, corner);
        assert_eq!(value(&events, EV_ABS, ABS_X), Some(SCREEN.x_max));
        assert_eq!(value(&events, EV_ABS, ABS_Y), Some(SCREEN.y_max));
        assert_eq!(value(&events, EV_ABS, ABS_TILT_X), Some(-TILT_MAX));
        assert_eq!(value(&events, EV_ABS, ABS_TILT_Y), Some(TILT_MAX));
    }

    #[test]
    fn tilt_resolution_is_units_per_radian() {
        let per_radian = TILT_UNITS_PER_DEGREE * 180.0 / std::f32::consts::PI;
        assert!((per_radian - TILT_UNITS_PER_RADIAN as f32).abs() < 0.5);
    }
}
