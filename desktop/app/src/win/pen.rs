// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The pen the phone's stylus draws with (`crate::pen_player`): a synthetic
//! pen of Windows' own (`CreateSyntheticPointerDevice`), so apps get it
//! through Windows Ink (`WM_POINTER`) as a pen on the screen, with its
//! pressure, tilt, hover, barrel button and eraser.
//!
//! The frames follow Windows' pen states: in range before touching, down,
//! updates, and an up that keeps the pen in range when it lifts into hover
//! (so apps keep the brush outline), or an update out of range when it goes.
//! Windows has one pen button, the barrel, so either of the phone's buttons
//! presses it.

#![allow(unsafe_code)]

use std::{io, time::Instant};

use nectarlink_core::{PenContact, PenSample, PenTool};
use windows::{
    Win32::{
        Foundation::{CloseHandle, E_INVALIDARG, HANDLE, POINT, RECT},
        System::Threading::{
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateEventW, CreateWaitableTimerExW, GetCurrentThread,
            INFINITE, SetEvent, SetThreadPriority, SetWaitableTimer, THREAD_PRIORITY_HIGHEST,
            TIMER_ALL_ACCESS, WaitForMultipleObjects,
        },
        UI::{
            Controls::{
                CreateSyntheticPointerDevice, DestroySyntheticPointerDevice, HSYNTHETICPOINTERDEVICE,
                POINTER_FEEDBACK_NONE, POINTER_TYPE_INFO, POINTER_TYPE_INFO_0,
            },
            Input::Pointer::{
                InjectSyntheticPointerInput, POINTER_FLAG_DOWN, POINTER_FLAG_INCONTACT, POINTER_FLAG_INRANGE,
                POINTER_FLAG_UP, POINTER_FLAG_UPDATE, POINTER_FLAGS, POINTER_INFO, POINTER_PEN_INFO,
            },
            WindowsAndMessaging::{
                PEN_FLAG_BARREL, PEN_FLAG_ERASER, PEN_FLAG_INVERTED, PEN_FLAG_NONE, PEN_MASK_PRESSURE,
                PEN_MASK_TILT_X, PEN_MASK_TILT_Y, PT_PEN,
            },
        },
    },
    core::PCWSTR,
};

use crate::pen_player::{Alarm, Tablet};

/// Windows' pen pressure for the hardest press.
const PRESSURE_MAX: f32 = 1024.0;
/// Windows' tilt runs from -90° to 90° along each axis.
const TILT_MAX_DEGREES: f32 = 90.0;
/// Windows may cancel a pen it hasn't heard about for a while, so a pen held
/// still is shown again this often, as Sunshine does.
const REFRESH_EVERY: std::time::Duration = std::time::Duration::from_millis(50);
/// The one pen this device has.
const PEN_ID: u32 = 0;

/// One frame of the pen, as Windows takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Frame {
    flags: POINTER_FLAGS,
    /// Where the pen is, in physical pixels of the virtual desktop.
    at: (i32, i32),
    pen_flags: u32,
    /// Pressure while touching (`1..=1024`).
    pressure: Option<u32>,
    /// Tilt along x and y, in degrees.
    tilt: (i32, i32),
}

impl Frame {
    fn to_pointer(self) -> POINTER_TYPE_INFO {
        let mut pen_mask = PEN_MASK_TILT_X | PEN_MASK_TILT_Y;
        if self.pressure.is_some() {
            pen_mask |= PEN_MASK_PRESSURE;
        }
        let pen = POINTER_PEN_INFO {
            pointerInfo: POINTER_INFO {
                pointerType: PT_PEN,
                pointerId: PEN_ID,
                pointerFlags: self.flags,
                ptPixelLocation: POINT { x: self.at.0, y: self.at.1 },
                ..Default::default()
            },
            penFlags: self.pen_flags,
            penMask: pen_mask,
            pressure: self.pressure.unwrap_or(0),
            rotation: 0,
            tiltX: self.tilt.0,
            tiltY: self.tilt.1,
        };
        POINTER_TYPE_INFO { r#type: PT_PEN, Anonymous: POINTER_TYPE_INFO_0 { penInfo: pen } }
    }
}

/// Where `sample` puts the pen on `screen`, in its pixels.
fn place(sample: &PenSample, screen: RECT) -> (i32, i32) {
    let along = |fraction: f32, from: i32, to: i32| {
        let last_pixel = ((to - from).max(1) - 1) as f32;
        from + (fraction.clamp(0.0, 1.0) * last_pixel).round() as i32
    };
    (along(sample.x, screen.left, screen.right), along(sample.y, screen.top, screen.bottom))
}

fn pressure(pressure: f32) -> u32 {
    // A touching pen presses a little at least: some apps draw nothing at 0.
    ((pressure.clamp(0.0, 1.0) * PRESSURE_MAX).round() as u32).max(1)
}

fn tilt(degrees: f32) -> i32 {
    degrees.clamp(-TILT_MAX_DEGREES, TILT_MAX_DEGREES).round() as i32
}

/// The eraser end is the pen inverted, and erases while it touches.
fn pen_flags(tool: PenTool, buttons: u8, touching: bool) -> u32 {
    let mut flags = PEN_FLAG_NONE;
    if buttons != 0 {
        flags |= PEN_FLAG_BARREL;
    }
    if tool == PenTool::Eraser {
        flags |= PEN_FLAG_INVERTED;
        if touching {
            flags |= PEN_FLAG_ERASER;
        }
    }
    flags
}

/// A pen in range, as last shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Near {
    tool: PenTool,
    touching: bool,
}

/// What Windows was shown of the pen, and the frames that change it.
#[derive(Debug)]
struct PenState {
    near: Option<Near>,
    /// The last frame shown.
    last: Option<Frame>,
    /// Whether a tip lifting into hover stays in range on its up frame
    /// (`POINTER_FLAG_INRANGE | POINTER_FLAG_UP`). Off once Windows refused
    /// that frame: then the up leaves range and the next hover brings it back.
    lift_in_range: bool,
}

impl Default for PenState {
    fn default() -> Self {
        Self { near: None, last: None, lift_in_range: true }
    }
}

impl PenState {
    fn touching(&self) -> bool {
        self.near.is_some_and(|near| near.touching)
    }

    fn push(&mut self, frame: Frame, frames: &mut Vec<Frame>) {
        self.last = Some(frame);
        frames.push(frame);
    }

    /// Appends the frames that take the pen to `sample`.
    fn follow(&mut self, sample: &PenSample, screen: RECT, frames: &mut Vec<Frame>) {
        if sample.contact == PenContact::Away {
            self.take_away(frames);
            return;
        }
        if self.near.is_some_and(|near| near.tool != sample.tool) {
            self.take_away(frames);
        }
        let touching = sample.contact == PenContact::Touch;
        let was_touching = self.touching();
        let hovering = Frame {
            flags: POINTER_FLAG_INRANGE | POINTER_FLAG_UPDATE,
            at: place(sample, screen),
            pen_flags: pen_flags(sample.tool, sample.buttons, false),
            pressure: None,
            tilt: (tilt(sample.tilt_x), tilt(sample.tilt_y)),
        };
        if was_touching && !touching {
            self.lift(self.lift_in_range, frames);
        }
        if self.near.is_none() && touching {
            // In range before it touches, as a pen comes down.
            self.push(hovering, frames);
        }
        let frame = if touching {
            let edge = if was_touching { POINTER_FLAG_UPDATE } else { POINTER_FLAG_DOWN };
            Frame {
                flags: POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT | edge,
                pen_flags: pen_flags(sample.tool, sample.buttons, true),
                pressure: Some(pressure(sample.pressure)),
                ..hovering
            }
        } else {
            hovering
        };
        self.push(frame, frames);
        self.near = Some(Near { tool: sample.tool, touching });
    }

    /// Ends the contact where it was, staying in range when the pen hovers
    /// on (`in_range`), else leaving it with the up.
    fn lift(&mut self, in_range: bool, frames: &mut Vec<Frame>) {
        let Some(last) = self.last else { return };
        let pen_flags = last.pen_flags & !PEN_FLAG_ERASER;
        let flags = if in_range { POINTER_FLAG_INRANGE | POINTER_FLAG_UP } else { POINTER_FLAG_UP };
        self.push(Frame { flags, pen_flags, pressure: None, ..last }, frames);
    }

    /// Appends the frames that lift the pen and take it out of range, if it's
    /// in range.
    fn take_away(&mut self, frames: &mut Vec<Frame>) {
        let Some(near) = self.near.take() else { return };
        if near.touching {
            self.lift(false, frames);
        } else if let Some(last) = self.last {
            frames.push(Frame {
                flags: POINTER_FLAG_UPDATE,
                pen_flags: PEN_FLAG_NONE,
                pressure: None,
                ..last
            });
        }
        self.last = None;
    }

    /// The pen as it is, to show again: in range and touching as it was, with
    /// none of the flags a frame says once.
    fn again(&self) -> Option<Frame> {
        self.near?;
        let last = self.last?;
        let held = last.flags & (POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT);
        Some(Frame { flags: held | POINTER_FLAG_UPDATE, ..last })
    }
}

/// Windows' synthetic pen ([`Tablet`]).
#[derive(Debug)]
pub(crate) struct PlatformTablet {
    device: HSYNTHETICPOINTERDEVICE,
    screen: RECT,
    state: PenState,
    /// Frames waiting for [`Tablet::flush`].
    frames: Vec<Frame>,
    shown_at: Instant,
    /// Whether showing a frame failed already (said once in the log).
    failed: bool,
}

// SAFETY: the tablet moves into the pen's lock, but it's only made, used
// and destroyed on the one playing thread (`Tablet::BOUND_TO_THREAD`).
unsafe impl Send for PlatformTablet {}

impl PlatformTablet {
    fn inject(&self, frame: Frame) -> windows::core::Result<()> {
        let pointer = [frame.to_pointer()];
        // SAFETY: `self.device` is a live synthetic pointer device and
        // `pointer` one pen frame for it.
        unsafe { InjectSyntheticPointerInput(self.device, &pointer) }
    }

    fn show(&mut self, frame: Frame) {
        let mut shown = self.inject(frame);
        if let Err(error) = &shown
            && error.code() == E_INVALIDARG
            && let Some(out_of_range) = lifted_out_of_range(frame)
        {
            // This Windows won't keep a lifting pen in range: lift it out of
            // range from now on, and the hover frame after brings it back.
            tracing::info!("Windows takes a pen's lift only out of range");
            self.state.lift_in_range = false;
            shown = self.inject(out_of_range);
        }
        match shown {
            Ok(()) => self.failed = false,
            Err(error) => {
                if !self.failed {
                    tracing::warn!(%error, "Windows didn't take the pen");
                }
                self.failed = true;
            }
        }
        self.shown_at = Instant::now();
    }
}

/// `frame` as an up that leaves range, if it's an up that stays in range.
fn lifted_out_of_range(frame: Frame) -> Option<Frame> {
    let in_range_up = POINTER_FLAG_INRANGE | POINTER_FLAG_UP;
    (frame.flags == in_range_up).then_some(Frame { flags: POINTER_FLAG_UP, ..frame })
}

impl Tablet for PlatformTablet {
    // Made when the pen comes near: a synthetic pen is ready at once.
    const OPENS_AHEAD: bool = false;
    // Windows doesn't say whether a synthetic pen belongs to the thread that
    // made it, so it never leaves that thread.
    const BOUND_TO_THREAD: bool = true;

    fn open() -> io::Result<Self> {
        // No feedback of Windows' own (tap ripples): drawing apps show their
        // own brush outline. SAFETY: makes a pen device for this process;
        // dropped below.
        let device = unsafe { CreateSyntheticPointerDevice(PT_PEN, 1, POINTER_FEEDBACK_NONE) }?;
        Ok(Self {
            device,
            screen: super::input::shown_screen(),
            state: PenState::default(),
            frames: Vec::new(),
            shown_at: Instant::now(),
            failed: false,
        })
    }

    fn fits_screen(&self) -> bool {
        self.screen == super::input::shown_screen()
    }

    fn follow(&mut self, sample: &PenSample) {
        self.state.follow(sample, self.screen, &mut self.frames);
    }

    fn take_away(&mut self) {
        self.state.take_away(&mut self.frames);
    }

    fn is_near(&self) -> bool {
        self.state.near.is_some()
    }

    fn is_touching(&self) -> bool {
        self.state.touching()
    }

    fn flush(&mut self) {
        let mut frames = std::mem::take(&mut self.frames);
        for frame in frames.drain(..) {
            self.show(frame);
        }
        self.frames = frames;
    }

    fn refresh_at(&self) -> Option<Instant> {
        self.state.near.map(|_| self.shown_at + REFRESH_EVERY)
    }

    fn refresh(&mut self) {
        if let Some(frame) = self.state.again() {
            self.show(frame);
        }
    }
}

impl Drop for PlatformTablet {
    fn drop(&mut self) {
        // SAFETY: `self.device` is this tablet's own device.
        unsafe { DestroySyntheticPointerDevice(self.device) };
    }
}

/// Wakes the pen's thread ([`Alarm`]): an event for a ring, and a
/// high-resolution timer for the deadline, as Windows' other waits end only
/// on its 1 to 15.6 ms timer tick, and the pen's samples come every 2 ms.
#[derive(Debug)]
pub(crate) struct PlatformAlarm {
    /// An auto-reset event and a high-resolution timer, or `None` if Windows
    /// wouldn't make them.
    handles: Option<(HANDLE, HANDLE)>,
}

// SAFETY: event and timer handles may be waited on and set from any thread.
unsafe impl Send for PlatformAlarm {}
// SAFETY: as above; Windows synchronises the objects themselves.
unsafe impl Sync for PlatformAlarm {}

impl PlatformAlarm {
    pub(crate) fn new() -> Self {
        // SAFETY: an unnamed auto-reset event, not set.
        let rung = unsafe { CreateEventW(None, false, false, PCWSTR::null()) };
        // SAFETY: an unnamed high-resolution timer (Windows 10 1803 and newer).
        let timer = unsafe {
            CreateWaitableTimerExW(
                None,
                PCWSTR::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
        };
        let handles = match (rung, timer) {
            (Ok(rung), Ok(timer)) => Some((rung, timer)),
            (rung, timer) => {
                for handle in [rung.ok(), timer.ok()].into_iter().flatten() {
                    // SAFETY: a handle made above and used nowhere else.
                    let _ = unsafe { CloseHandle(handle) };
                }
                tracing::warn!("couldn't make the pen's timer: its strokes go out less evenly");
                None
            }
        };
        Self { handles }
    }
}

impl Alarm for PlatformAlarm {
    fn ring(&self) {
        if let Some((rung, _)) = self.handles {
            // SAFETY: `rung` is this alarm's event.
            let _ = unsafe { SetEvent(rung) };
        }
    }

    fn sleep_until(&self, deadline: Instant) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        let Some((rung, timer)) = self.handles else {
            std::thread::sleep(left);
            return;
        };
        // Relative due times are negative, in 100 ns units.
        let hundreds_of_ns = i64::try_from(left.as_nanos().div_ceil(100)).unwrap_or(i64::MAX);
        let due = -hundreds_of_ns;
        // SAFETY: `timer` is this alarm's timer; `due` outlives the call.
        if unsafe { SetWaitableTimer(timer, &due, 0, None, None, false) }.is_err() {
            std::thread::sleep(left);
            return;
        }
        // SAFETY: both handles are this alarm's own, open for its lifetime.
        let _ = unsafe { WaitForMultipleObjects(&[rung, timer], false, INFINITE) };
    }
}

/// Whether this PC can show the phone's pen (`mirror.pen`). Every Windows
/// NectarLink runs on (10 version 2004 and newer) makes synthetic pens
/// (1809 and newer), so none is made here just to ask: a pen Windows won't
/// make when it's wanted is tried again a while later (`pen_player`).
pub fn is_available() -> bool {
    true
}

/// The screen is read as each tablet is made: Windows tells at once.
pub(crate) fn note_screen() {}

/// Has the pen's thread see the screen in physical pixels, as the shown
/// screen's rectangle has them, and run ahead of the app's other work.
pub(crate) fn prime_thread() {
    super::browser::use_physical_pixels();
    // SAFETY: raises this thread's own priority; it sleeps between samples.
    if unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) }.is_err() {
        tracing::debug!("couldn't raise the pen thread's priority");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: RECT = RECT { left: 1920, top: 0, right: 1920 + 2560, bottom: 1440 };

    fn sample(contact: PenContact) -> PenSample {
        PenSample {
            x: 0.5,
            y: 0.25,
            contact,
            tool: PenTool::Pen,
            pressure: if contact == PenContact::Touch { 0.5 } else { 0.0 },
            tilt_x: 12.4,
            tilt_y: -30.0,
            buttons: 0,
            time_us: 0,
        }
    }

    fn follow(state: &mut PenState, sample: PenSample) -> Vec<Frame> {
        let mut frames = Vec::new();
        state.follow(&sample, SCREEN, &mut frames);
        frames
    }

    fn flags(frames: &[Frame]) -> Vec<POINTER_FLAGS> {
        frames.iter().map(|frame| frame.flags).collect()
    }

    const HOVER: POINTER_FLAGS = POINTER_FLAGS(POINTER_FLAG_INRANGE.0 | POINTER_FLAG_UPDATE.0);
    const DOWN: POINTER_FLAGS =
        POINTER_FLAGS(POINTER_FLAG_INRANGE.0 | POINTER_FLAG_INCONTACT.0 | POINTER_FLAG_DOWN.0);
    const DRAG: POINTER_FLAGS =
        POINTER_FLAGS(POINTER_FLAG_INRANGE.0 | POINTER_FLAG_INCONTACT.0 | POINTER_FLAG_UPDATE.0);
    const LIFT_TO_HOVER: POINTER_FLAGS = POINTER_FLAGS(POINTER_FLAG_INRANGE.0 | POINTER_FLAG_UP.0);

    #[test]
    fn a_pen_comes_into_range_before_it_touches() {
        let mut state = PenState::default();
        let frames = follow(&mut state, sample(PenContact::Touch));
        assert_eq!(flags(&frames), [HOVER, DOWN]);
        assert_eq!(frames[0].pressure, None);
        let down = frames[1];
        assert_eq!(down.at, (1920 + 1280, 360), "on the shown screen, not the main one");
        assert_eq!(down.pressure, Some(512));
        assert_eq!(down.tilt, (12, -30));
    }

    #[test]
    fn hover_touch_drag_lift_away() {
        let mut state = PenState::default();
        assert_eq!(flags(&follow(&mut state, sample(PenContact::Hover))), [HOVER]);
        assert_eq!(flags(&follow(&mut state, sample(PenContact::Touch))), [DOWN]);
        let mut moved = sample(PenContact::Touch);
        moved.x = 0.75;
        let drag = follow(&mut state, moved);
        assert_eq!(flags(&drag), [DRAG]);

        let lifted = follow(&mut state, sample(PenContact::Hover));
        assert_eq!(flags(&lifted), [LIFT_TO_HOVER, HOVER], "it stays in range as it lifts");
        assert_eq!(lifted[0].at, drag[0].at, "the contact ends where it was");
        assert_eq!(lifted[0].pressure, None);

        let away = follow(&mut state, sample(PenContact::Away));
        assert_eq!(flags(&away), [POINTER_FLAG_UPDATE], "out of range");
        assert!(follow(&mut state, sample(PenContact::Away)).is_empty());
        assert_eq!(state.again(), None, "nothing to show again");
    }

    #[test]
    fn a_pen_held_still_after_lifting_into_hover_is_shown_hovering() {
        let mut state = PenState::default();
        follow(&mut state, sample(PenContact::Touch));
        let lifted = follow(&mut state, sample(PenContact::Hover));
        assert_eq!(flags(&lifted), [LIFT_TO_HOVER, HOVER]);
        assert_eq!(state.again().expect("in range").flags, HOVER, "no second up");
    }

    #[test]
    fn a_touching_pen_going_straight_away_leaves_range_with_its_up() {
        let mut state = PenState::default();
        follow(&mut state, sample(PenContact::Touch));
        let away = follow(&mut state, sample(PenContact::Away));
        assert_eq!(flags(&away), [POINTER_FLAG_UP]);
        assert_eq!(state.again(), None);
    }

    #[test]
    fn a_windows_that_refuses_an_up_in_range_gets_one_out_of_range() {
        let mut state = PenState::default();
        follow(&mut state, sample(PenContact::Touch));
        let lifted = follow(&mut state, sample(PenContact::Hover));
        let fallback = lifted_out_of_range(lifted[0]).expect("an up in range");
        assert_eq!(fallback.flags, POINTER_FLAG_UP);
        assert_eq!(fallback.at, lifted[0].at);
        assert_eq!(lifted_out_of_range(lifted[1]), None, "only the up changes");

        // Once refused, lifts leave range and the hover frame brings the pen back.
        state.lift_in_range = false;
        follow(&mut state, sample(PenContact::Touch));
        assert_eq!(flags(&follow(&mut state, sample(PenContact::Hover))), [POINTER_FLAG_UP, HOVER]);
    }

    #[test]
    fn every_supported_windows_takes_the_pen_without_making_one_to_ask() {
        assert!(is_available());
    }

    #[test]
    fn a_touching_pen_taken_away_is_lifted() {
        let mut state = PenState::default();
        follow(&mut state, sample(PenContact::Touch));
        let mut frames = Vec::new();
        state.take_away(&mut frames);
        assert_eq!(flags(&frames), [POINTER_FLAG_UP]);
        assert!(!state.touching());
    }

    #[test]
    fn the_eraser_is_the_pen_inverted_and_erases_while_touching() {
        let mut state = PenState::default();
        let mut erasing = sample(PenContact::Hover);
        erasing.tool = PenTool::Eraser;
        let hovering = follow(&mut state, erasing);
        assert_eq!(hovering[0].pen_flags, PEN_FLAG_INVERTED);

        erasing.contact = PenContact::Touch;
        let touching = follow(&mut state, erasing);
        assert_eq!(touching[0].pen_flags, PEN_FLAG_INVERTED | PEN_FLAG_ERASER);

        let mut pen = sample(PenContact::Hover);
        pen.buttons = PenSample::SECONDARY;
        let switched = follow(&mut state, pen);
        assert_eq!(flags(&switched), [POINTER_FLAG_UP, HOVER], "the eraser goes before the pen comes");
        assert_eq!(switched[0].pen_flags, PEN_FLAG_INVERTED, "it stops erasing as it lifts");
        assert_eq!(switched[1].pen_flags, PEN_FLAG_BARREL, "either button is the barrel");
    }

    #[test]
    fn a_pen_held_still_is_shown_again_as_it_is() {
        let mut state = PenState::default();
        follow(&mut state, sample(PenContact::Touch));
        let again = state.again().expect("in range");
        assert_eq!(again.flags, DRAG, "touching still, with no second DOWN");
        assert_eq!(again.pressure, Some(512));
    }

    #[test]
    fn pressure_and_tilt_stay_in_windows_ranges() {
        assert_eq!(pressure(0.0), 1, "a touching pen presses");
        assert_eq!(pressure(1.0), 1024);
        assert_eq!(pressure(2.0), 1024);
        assert_eq!(tilt(-120.0), -90);
        assert_eq!(tilt(89.6), 90);
    }

    #[test]
    fn the_far_corner_is_the_last_pixel() {
        let mut corner = sample(PenContact::Hover);
        corner.x = 1.0;
        corner.y = 1.0;
        assert_eq!(place(&corner, SCREEN), (SCREEN.right - 1, SCREEN.bottom - 1));
        corner.x = -0.5;
        corner.y = 0.0;
        assert_eq!(place(&corner, SCREEN), (SCREEN.left, SCREEN.top));
    }
}
