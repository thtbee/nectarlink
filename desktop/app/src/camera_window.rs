// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The phone's camera in a window of its own (Discussion 941): a window you
//! can move, resize and keep on top, showing the stream the virtual webcam
//! already gets.
//!
//! The window never asks the phone for a stream of its own. Opening it starts
//! the webcam's stream only when none runs, and closing it stops the stream
//! only if the window started it and that same stream still runs, so a video
//! call using the webcam keeps its picture. The window's place, size, turn
//! and keep-on-top choice are kept in `camera-window.json`.

use std::{path::PathBuf, sync::Mutex};

use nectarlink_core::DeviceId;
use serde::{Deserialize, Serialize};

use crate::{
    core_host,
    state::Changes,
    webcam::{self, Phase},
};

/// What the window asks of the webcam's stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action<D> {
    Nothing,
    Start(D),
    Stop,
}

/// Whether the window is open, and the stream it started while that stream
/// runs. Generic over the device ID so the rules are tested without a phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ownership<D> {
    open: bool,
    started: Option<D>,
}

impl<D> Default for Ownership<D> {
    fn default() -> Self {
        Self { open: false, started: None }
    }
}

impl<D: Copy + PartialEq> Ownership<D> {
    pub const fn new() -> Self {
        Self { open: false, started: None }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether closing the window now would stop the stream.
    pub fn owns_stream(&self) -> bool {
        self.open && self.started.is_some()
    }

    /// The window opens for `device` (or is asked again to show the camera)
    /// while `running` streams. A running stream is shown as it is, never
    /// restarted or taken over; with none, the window starts one.
    pub fn open(&mut self, device: Option<D>, running: Option<D>) -> Action<D> {
        self.open = true;
        match (running, device) {
            (None, Some(device)) => Action::Start(device),
            _ => Action::Nothing,
        }
    }

    /// The start the window asked for has been sent, and `running` streams
    /// now. It's the window's stream only if it's that phone's: a start that
    /// already failed leaves nothing to own.
    pub fn start_sent(&mut self, device: D, running: Option<D>) {
        if self.open && running == Some(device) {
            self.started = Some(device);
        }
    }

    /// The webcam's stream changed. Once the window's own stream stops, or
    /// another phone's takes its place, whatever streams next was started by
    /// something else and outlives the window.
    pub fn stream_changed(&mut self, running: Option<D>) {
        if self.started.is_some() && self.started != running {
            self.started = None;
        }
    }

    /// The window closes while `running` streams: the stream stops if the
    /// window started it.
    pub fn close(&mut self, running: Option<D>) -> Action<D> {
        let was_open = std::mem::replace(&mut self.open, false);
        match self.started.take() {
            Some(device) if was_open && running == Some(device) => Action::Stop,
            _ => Action::Nothing,
        }
    }
}

/// Smallest side a saved window may have; smaller is treated as unsaved.
const MIN_SIDE: u32 = 120;

/// Where the window was, how big, which way the picture was turned, and
/// whether it stayed on top. A `width` of 0 means it has no saved place yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub on_top: bool,
    /// Clockwise, in degrees: 0, 90, 180 or 270.
    pub turn: u16,
}

impl Default for Place {
    fn default() -> Self {
        Self { x: 0, y: 0, width: 0, height: 0, on_top: true, turn: 0 }
    }
}

impl Place {
    /// The place from what the window reports: a turn rounded to the
    /// nearest quarter, and a size too small to be real dropped.
    pub fn new(x: i32, y: i32, width: i32, height: i32, on_top: bool, turn: i32) -> Self {
        let quarter = (turn.rem_euclid(360) + 45) / 90 % 4;
        let side = |v: i32| u32::try_from(v).ok().filter(|&v| v >= MIN_SIDE);
        let (x, y, width, height) = match (side(width), side(height)) {
            (Some(w), Some(h)) => (x, y, w, h),
            _ => (0, 0, 0, 0),
        };
        Self { x, y, width, height, on_top, turn: u16::try_from(quarter * 90).unwrap_or(0) }
    }

    /// The same checks for a place read from disk, which may have been edited.
    fn checked(self) -> Self {
        Self::new(
            self.x,
            self.y,
            i32::try_from(self.width).unwrap_or(0),
            i32::try_from(self.height).unwrap_or(0),
            self.on_top,
            i32::from(self.turn),
        )
    }
}

struct Window {
    ownership: Ownership<DeviceId>,
    /// The phone the window was last opened for.
    device: Option<DeviceId>,
    /// Loaded on first use.
    place: Option<Place>,
}

static WINDOW: Mutex<Window> = Mutex::new(Window { ownership: Ownership::new(), device: None, place: None });

fn with<T>(f: impl FnOnce(&mut Window) -> T) -> T {
    f(&mut WINDOW.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The phone whose camera streams now (or is being asked to).
fn running_device() -> Option<DeviceId> {
    match webcam::phase() {
        Phase::Asking { device, .. } | Phase::Streaming { device, .. } => device,
        Phase::Idle | Phase::Ended { .. } => None,
    }
}

/// Follows the webcam's stream, whoever stops or starts it. The hub calls
/// this on every webcam change, so a stop followed at once by a new start
/// can't slip by. It must not tell the hub anything itself.
pub fn init() {
    core_host::host().hub.subscribe(Changes::WEBCAM, || {
        let running = running_device();
        with(|w| w.ownership.stream_changed(running));
        true
    });
}

/// Opens the window for `device` (or the webcam's phone), starting the
/// phone's camera if nothing streams yet. Also what the window's own Start
/// button does once the camera has stopped.
pub fn open(device: Option<DeviceId>) {
    let device = device.or_else(webcam::selected_phone);
    let running = running_device();
    let action = with(|w| {
        if device.is_some() {
            w.device = device;
        }
        w.ownership.open(device, running)
    });
    if let Action::Start(device) = action {
        webcam::start(Some(device));
        let running = running_device();
        with(|w| w.ownership.start_sent(device, running));
    }
    core_host::host().hub.changed(Changes::WEBCAM);
}

/// Closes the window, stopping the camera only if the window started it.
pub fn close() {
    let running = running_device();
    let action = with(|w| w.ownership.close(running));
    if action == Action::Stop {
        webcam::stop();
    }
    core_host::host().hub.changed(Changes::WEBCAM);
}

pub fn is_open() -> bool {
    with(|w| w.ownership.is_open())
}

/// Whether closing the window would stop the camera (the window started it).
pub fn owns_stream() -> bool {
    with(|w| w.ownership.owns_stream())
}

/// The phone the window shows: the one streaming, else the one it was
/// opened for.
pub fn shown_device() -> Option<DeviceId> {
    running_device().or_else(|| with(|w| w.device))
}

fn place_path() -> PathBuf {
    core_host::host().data_dir.join("camera-window.json")
}

fn load_place() -> Place {
    std::fs::read_to_string(place_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Place>(&s).ok())
        .map(Place::checked)
        .unwrap_or_default()
}

/// The saved place, as JSON for the window (`x`, `y`, `width`, `height`,
/// `onTop`, `turn`).
pub fn place_json() -> String {
    let place = with(|w| *w.place.get_or_insert_with(load_place));
    serde_json::to_string(&place).unwrap_or_default()
}

/// Keeps the window's place for the next time it opens, here and on disk.
pub fn save_place(place: Place) {
    let changed = with(|w| {
        let changed = w.place != Some(place);
        w.place = Some(place);
        changed
    });
    if !changed {
        return;
    }
    let path = place_path();
    let Ok(json) = serde_json::to_string_pretty(&place) else { return };
    let tmp = path.with_extension("json.tmp");
    if let Err(error) = std::fs::write(&tmp, json).and_then(|()| std::fs::rename(&tmp, &path)) {
        tracing::warn!(%error, "can't save the camera window's place");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u8 = 1;
    const B: u8 = 2;

    /// Opens the window the way `open` does: the start goes out, and the
    /// phone's camera is then being asked for.
    fn open_and_start(o: &mut Ownership<u8>, device: u8, running: Option<u8>) -> Action<u8> {
        let action = o.open(Some(device), running);
        if let Action::Start(d) = action {
            o.start_sent(d, Some(d));
        }
        action
    }

    #[test]
    fn opening_with_no_stream_starts_one_and_closing_stops_it() {
        let mut o = Ownership::new();
        assert_eq!(open_and_start(&mut o, A, None), Action::Start(A));
        assert!(o.is_open());
        assert!(o.owns_stream());
        o.stream_changed(Some(A));
        assert_eq!(o.close(Some(A)), Action::Stop);
        assert!(!o.is_open());
        assert!(!o.owns_stream());
    }

    #[test]
    fn a_stream_already_running_is_shown_and_left_running() {
        let mut o = Ownership::new();
        assert_eq!(open_and_start(&mut o, A, Some(A)), Action::Nothing);
        assert!(!o.owns_stream());
        assert_eq!(o.close(Some(A)), Action::Nothing);
    }

    #[test]
    fn another_phones_stream_is_shown_not_replaced() {
        let mut o = Ownership::new();
        assert_eq!(open_and_start(&mut o, B, Some(A)), Action::Nothing);
        assert_eq!(o.close(Some(A)), Action::Nothing);
    }

    #[test]
    fn a_stream_restarted_elsewhere_outlives_the_window() {
        let mut o = Ownership::new();
        open_and_start(&mut o, A, None);
        // Stopped from Home, then started again from the webcam tile.
        o.stream_changed(None);
        o.stream_changed(Some(A));
        assert!(!o.owns_stream());
        assert_eq!(o.close(Some(A)), Action::Nothing);
    }

    #[test]
    fn another_phone_taking_over_outlives_the_window() {
        let mut o = Ownership::new();
        open_and_start(&mut o, A, None);
        o.stream_changed(Some(B));
        assert_eq!(o.close(Some(B)), Action::Nothing);
    }

    #[test]
    fn a_start_that_already_failed_is_not_owned() {
        let mut o = Ownership::new();
        assert_eq!(o.open(Some(A), None), Action::Start(A));
        // The phone refused before the start returned: nothing streams.
        o.start_sent(A, None);
        assert!(!o.owns_stream());
        // Started later from the tile, it isn't the window's to stop.
        o.stream_changed(Some(A));
        assert_eq!(o.close(Some(A)), Action::Nothing);
    }

    #[test]
    fn the_window_starts_the_camera_again_after_it_stopped() {
        let mut o = Ownership::new();
        assert_eq!(open_and_start(&mut o, A, Some(A)), Action::Nothing);
        // Stopped from Home while the window stays open; its Start button.
        o.stream_changed(None);
        assert_eq!(open_and_start(&mut o, A, None), Action::Start(A));
        assert!(o.owns_stream());
        assert_eq!(o.close(Some(A)), Action::Stop);
    }

    #[test]
    fn opening_again_keeps_the_stream_the_window_started() {
        let mut o = Ownership::new();
        open_and_start(&mut o, A, None);
        // Opened again (brought to the front) while its stream runs.
        assert_eq!(o.open(Some(A), Some(A)), Action::Nothing);
        assert!(o.owns_stream());
        assert_eq!(o.close(Some(A)), Action::Stop);
    }

    #[test]
    fn a_stream_that_ended_on_its_own_is_not_stopped_again() {
        let mut o = Ownership::new();
        open_and_start(&mut o, A, None);
        o.stream_changed(None);
        assert_eq!(o.close(None), Action::Nothing);
    }

    #[test]
    fn closing_twice_or_unopened_does_nothing() {
        let mut o = Ownership::<u8>::new();
        assert_eq!(o.close(Some(A)), Action::Nothing);
        open_and_start(&mut o, A, None);
        assert_eq!(o.close(Some(A)), Action::Stop);
        assert_eq!(o.close(Some(A)), Action::Nothing);
    }

    #[test]
    fn no_phone_to_start_opens_the_window_only() {
        let mut o = Ownership::<u8>::new();
        assert_eq!(o.open(None, None), Action::Nothing);
        assert!(o.is_open());
        assert_eq!(o.close(None), Action::Nothing);
    }

    #[test]
    fn a_start_sent_after_closing_is_not_owned() {
        let mut o = Ownership::new();
        assert_eq!(o.open(Some(A), None), Action::Start(A));
        assert_eq!(o.close(None), Action::Nothing);
        o.start_sent(A, Some(A));
        assert!(!o.owns_stream());
    }

    #[test]
    fn turns_round_to_quarters_and_tiny_sizes_are_dropped() {
        assert_eq!(Place::new(10, 20, 640, 360, true, 0).turn, 0);
        assert_eq!(Place::new(0, 0, 640, 360, true, 90).turn, 90);
        assert_eq!(Place::new(0, 0, 640, 360, true, 450).turn, 90);
        assert_eq!(Place::new(0, 0, 640, 360, true, -90).turn, 270);
        assert_eq!(Place::new(0, 0, 640, 360, true, 100).turn, 90);
        assert_eq!(Place::new(0, 0, 640, 360, true, 359).turn, 0);
        let tiny = Place::new(5, 5, 40, 360, false, 180);
        assert_eq!((tiny.x, tiny.y, tiny.width, tiny.height), (0, 0, 0, 0));
        assert!(!tiny.on_top);
        assert_eq!(tiny.turn, 180);
        let negative = Place::new(-1920, -40, -5, 300, true, 0);
        assert_eq!(negative.width, 0);
        // Windows left of or above the main screen keep their place.
        let left = Place::new(-1600, -200, 480, 270, true, 0);
        assert_eq!((left.x, left.y, left.width, left.height), (-1600, -200, 480, 270));
    }

    #[test]
    fn the_place_reads_back_and_fills_gaps_with_defaults() {
        let place = Place::new(-300, 40, 480, 852, false, 270);
        let json = serde_json::to_string(&place).unwrap();
        assert!(json.contains("\"onTop\":false"));
        assert_eq!(serde_json::from_str::<Place>(&json).unwrap(), place);

        let partial: Place = serde_json::from_str(r#"{"x": 12, "width": 500}"#).unwrap();
        assert!(partial.on_top);
        assert_eq!(partial.turn, 0);
        // A hand-edited file goes through the same checks.
        let edited: Place = serde_json::from_str(r#"{"width": 10, "height": 900, "turn": 75}"#).unwrap();
        let edited = edited.checked();
        assert_eq!((edited.width, edited.height, edited.turn), (0, 0, 90));
    }
}
