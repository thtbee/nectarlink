// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Focus, exposure and white balance of the phone's camera in use
//! (`docs/protocol/webcam.md` §5): what the phone says its camera can do and
//! where its controls are, and the changes this PC asks for. The camera
//! window taps to focus, and Settings has the rest.

use std::sync::Mutex;

use nectarlink_core::{DeviceId, WebcamConfig, WebcamControl, WebcamControls, WebcamPicture};
use nectarlink_protocol::messages::{WebcamExposure, WebcamFocus, WebcamPoint, WebcamWhiteBalance, webcam};
use serde_json::json;

use super::{Phase, Source, mirror, phase};
#[cfg(not(test))]
use crate::{core_host, state::Changes};

/// What the phone last said of its camera's controls, and whose.
static CONTROLS: Mutex<Option<(DeviceId, WebcamControls)>> = Mutex::new(None);

/// Where the camera is when the user hasn't moved the focus by hand.
const MIDDLE_DISTANCE: u32 = webcam::POINT_MAX / 2;

/// The focus modes Settings offers: a tap on the picture is the fourth, `point`.
const FOCUS_MODES: [&str; 3] = [webcam::FOCUS_CONTINUOUS, webcam::FOCUS_LOCKED, webcam::FOCUS_MANUAL];

/// The white balances Settings offers. A temperature (`kelvin`) has no control here.
const WHITE_BALANCES: [&str; 6] = [
    webcam::WB_AUTO,
    webcam::WB_LOCKED,
    webcam::WB_INCANDESCENT,
    webcam::WB_FLUORESCENT,
    webcam::WB_DAYLIGHT,
    webcam::WB_CLOUDY,
];

/// The frame's size and where the camera's picture sits in it, when the phone
/// fits a picture between bars (`WebcamConfig.picture`).
static PICTURE: Mutex<Option<(u32, u32, WebcamPicture)>> = Mutex::new(None);

/// A stream's format arrived: where the picture is in its frame.
pub(super) fn picture_seen(config: &WebcamConfig) {
    *PICTURE.lock().unwrap_or_else(|e| e.into_inner()) =
        config.picture.map(|picture| (config.width, config.height, picture));
}

fn lock() -> std::sync::MutexGuard<'static, Option<(DeviceId, WebcamControls)>> {
    CONTROLS.lock().unwrap_or_else(|e| e.into_inner())
}

fn changed() {
    #[cfg(not(test))]
    core_host::host().hub.changed(Changes::WEBCAM);
}

/// The phone whose camera streams to this PC now.
fn streaming_device() -> Option<DeviceId> {
    match phase() {
        Phase::Streaming { source: Source::Camera, device: Some(device), .. } => Some(device),
        _ => None,
    }
}

/// What the streaming camera says it can do, and where its controls are.
fn current() -> Option<(DeviceId, WebcamControls)> {
    let device = streaming_device()?;
    lock().clone().filter(|(from, _)| *from == device)
}

/// `device` told what its camera can do and where its controls are: when its
/// stream starts, its camera changes, its user moves a control, or after a
/// change asked for.
pub fn controls_reported(device: DeviceId, controls: WebcamControls) {
    *lock() = Some((device, controls));
    changed();
}

/// `device`'s stream is over: what its camera could do goes with it.
pub(super) fn controls_forget(device: DeviceId) {
    let mut held = lock();
    if held.as_ref().is_some_and(|(from, _)| *from == device) {
        *held = None;
        drop(held);
        changed();
    }
}

/// The controls of the streaming camera for QML, as JSON, or nothing when it
/// has none to show: `focus`, `exposure` and `whiteBalance` are each `null`
/// when the camera can't do that part.
pub fn controls_json() -> String {
    current().map(|(_, controls)| controls_to_json(&controls)).unwrap_or_default()
}

fn controls_to_json(controls: &WebcamControls) -> String {
    // Modes this app doesn't know are left out, as the protocol says.
    let known = |modes: &[String], list: &[&str]| -> Vec<String> {
        list.iter().filter(|mode| modes.iter().any(|m| m == *mode)).map(|mode| (*mode).to_owned()).collect()
    };
    let focus = controls.focus.as_ref().map(|focus| {
        json!({
            "tap": focus.modes.iter().any(|m| m == webcam::FOCUS_POINT),
            "modes": known(&focus.modes, &FOCUS_MODES),
            "mode": controls.state.focus,
            "distance": controls.state.focus_distance.unwrap_or(MIDDLE_DISTANCE),
        })
    });
    let exposure = controls.exposure.as_ref().map(|exposure| {
        json!({
            "min": exposure.min,
            "max": exposure.max,
            "step": exposure.step,
            "value": controls.state.exposure_compensation,
            "canLock": exposure.lock,
            "locked": controls.state.exposure_locked,
        })
    });
    let white_balance = controls.white_balance.as_ref().map(|balance| {
        json!({
            "modes": known(&balance.modes, &WHITE_BALANCES),
            "mode": controls.state.white_balance,
        })
    });
    json!({ "focus": focus, "exposure": exposure, "whiteBalance": white_balance }).to_string()
}

/// Whether the camera can do everything `request` asks, as it said it could.
fn supported(request: &WebcamControl, caps: &WebcamControls) -> bool {
    let focus = request
        .focus
        .as_ref()
        .is_none_or(|focus| caps.focus.as_ref().is_some_and(|c| c.modes.contains(&focus.mode)));
    let exposure = request.exposure.as_ref().is_none_or(|exposure| {
        caps.exposure.as_ref().is_some_and(|c| {
            (exposure.compensation.is_none() || c.step > 0) && (exposure.lock != Some(true) || c.lock)
        })
    });
    let balance = request
        .white_balance
        .as_ref()
        .is_none_or(|b| caps.white_balance.as_ref().is_some_and(|c| c.modes.contains(&b.mode)));
    focus && exposure && balance
}

/// Focus and meter where the user tapped the frame. `x` and `y` are
/// fractions of the frame as it's shown, from its top left; a frame shown
/// mirrored is turned back first. Where the camera's picture sits between bars
/// (`picture`: the frame's size and the box), the point is on that picture,
/// and a tap on a bar asks for nothing. `hold` keeps the focus there.
fn focus_at_request(
    x: f64,
    y: f64,
    mirrored: bool,
    hold: bool,
    picture: Option<(u32, u32, WebcamPicture)>,
) -> Option<WebcamControl> {
    let thousandth = |fraction: f64| (fraction.clamp(0.0, 1.0) * f64::from(webcam::POINT_MAX)).round() as u32;
    let x = x.clamp(0.0, 1.0);
    let y = y.clamp(0.0, 1.0);
    let x = if mirrored { 1.0 - x } else { x };
    let (x, y) = match picture {
        Some((frame_w, frame_h, p)) if frame_w > 0 && frame_h > 0 && p.fits(frame_w, frame_h) => {
            let at_x = x * f64::from(frame_w) - f64::from(p.x);
            let at_y = y * f64::from(frame_h) - f64::from(p.y);
            if at_x < 0.0 || at_y < 0.0 || at_x > f64::from(p.width) || at_y > f64::from(p.height) {
                return None;
            }
            (at_x / f64::from(p.width), at_y / f64::from(p.height))
        }
        _ => (x, y),
    };
    Some(WebcamControl {
        focus: Some(WebcamFocus {
            mode: webcam::FOCUS_POINT.into(),
            point: Some(WebcamPoint { x: thousandth(x), y: thousandth(y) }),
            hold,
            distance: None,
        }),
        ..Default::default()
    })
}

fn focus_mode_request(mode: &str, distance: u32) -> WebcamControl {
    let manual = mode == webcam::FOCUS_MANUAL;
    WebcamControl {
        focus: Some(WebcamFocus {
            mode: mode.into(),
            point: None,
            hold: false,
            distance: manual.then_some(distance.min(webcam::POINT_MAX)),
        }),
        ..Default::default()
    }
}

fn exposure_request(compensation: Option<i32>, lock: Option<bool>) -> WebcamControl {
    WebcamControl {
        exposure: Some(WebcamExposure {
            compensation: compensation.map(|c| c.clamp(-webcam::EXPOSURE_MAX, webcam::EXPOSURE_MAX)),
            lock,
        }),
        ..Default::default()
    }
}

fn white_balance_request(mode: &str) -> WebcamControl {
    WebcamControl {
        white_balance: Some(WebcamWhiteBalance { mode: mode.into(), kelvin: None }),
        ..Default::default()
    }
}

/// Asks the streaming phone for `request`, if its camera said it can: the
/// answer is where its controls are after.
fn send(request: impl FnOnce(&WebcamControls) -> Option<WebcamControl>) {
    let Some((device, caps)) = current() else { return };
    let Some(request) = request(&caps) else { return };
    if !request.is_valid() || !supported(&request, &caps) {
        return;
    }
    #[cfg(not(test))]
    {
        let Some(node) = core_host::node() else { return };
        core_host::spawn(async move {
            match node.webcam_control(device, request).await {
                Ok(controls) => controls_reported(device, controls),
                Err(error) => tracing::info!(%error, "couldn't change the phone camera's controls"),
            }
        });
    }
    #[cfg(test)]
    let _ = (device, request);
}

/// The user tapped (or, with `hold`, pressed long on) the picture at `x`, `y`.
pub fn focus_at(x: f64, y: f64, hold: bool) {
    let picture = *PICTURE.lock().unwrap_or_else(|e| e.into_inner());
    send(|_| focus_at_request(x, y, mirror(), hold, picture));
}

pub fn set_focus_mode(mode: &str) {
    send(|caps| Some(focus_mode_request(mode, caps.state.focus_distance.unwrap_or(MIDDLE_DISTANCE))));
}

pub fn set_focus_distance(distance: u32) {
    send(|_| Some(focus_mode_request(webcam::FOCUS_MANUAL, distance)));
}

pub fn set_exposure(compensation: i32) {
    send(|_| Some(exposure_request(Some(compensation), None)));
}

pub fn set_exposure_lock(on: bool) {
    send(|_| Some(exposure_request(None, Some(on))));
}

pub fn set_white_balance(mode: &str) {
    send(|_| Some(white_balance_request(mode)));
}

#[cfg(test)]
mod tests {
    use nectarlink_core::{WebcamControlState, WebcamExposureCaps, WebcamFocusCaps, WebcamWhiteBalanceCaps};

    use super::*;

    fn caps() -> WebcamControls {
        WebcamControls {
            focus: Some(WebcamFocusCaps {
                modes: vec![webcam::FOCUS_CONTINUOUS.into(), webcam::FOCUS_POINT.into(), "macro".into()],
            }),
            exposure: Some(WebcamExposureCaps { min: -200, max: 200, step: 33, lock: false }),
            white_balance: Some(WebcamWhiteBalanceCaps {
                modes: vec![webcam::WB_AUTO.into(), webcam::WB_DAYLIGHT.into(), webcam::WB_KELVIN.into()],
                kelvin: None,
            }),
            state: WebcamControlState {
                focus: webcam::FOCUS_CONTINUOUS.into(),
                focus_distance: None,
                exposure_compensation: 33,
                exposure_locked: false,
                white_balance: webcam::WB_AUTO.into(),
                kelvin: None,
            },
        }
    }

    #[test]
    fn a_tap_is_a_point_of_the_picture_in_thousandths() {
        let tap = focus_at_request(0.25, 0.6, false, false, None).unwrap();
        assert!(tap.is_valid());
        let focus = tap.focus.unwrap();
        assert_eq!(focus.mode, webcam::FOCUS_POINT);
        assert_eq!(focus.point, Some(WebcamPoint { x: 250, y: 600 }));
        assert!(!focus.hold);
        // Past the edges stays on the picture.
        let edge = focus_at_request(1.2, -0.3, false, true, None).unwrap();
        assert!(edge.is_valid());
        let focus = edge.focus.unwrap();
        assert_eq!(focus.point, Some(WebcamPoint { x: 1000, y: 0 }));
        assert!(focus.hold);
    }

    #[test]
    fn a_tap_on_a_mirrored_picture_is_turned_back() {
        let tap = focus_at_request(0.25, 0.6, true, false, None).unwrap();
        assert_eq!(tap.focus.unwrap().point, Some(WebcamPoint { x: 750, y: 600 }));
    }

    #[test]
    fn a_tap_is_on_the_cameras_picture_not_on_the_bars_around_it() {
        // A 9:16 picture between bars in a 1920x1080 frame.
        let frame = Some((1920, 1080, WebcamPicture { x: 656, y: 0, width: 608, height: 1080 }));
        let middle = focus_at_request(0.5, 0.5, false, false, frame).unwrap();
        assert_eq!(middle.focus.unwrap().point, Some(WebcamPoint { x: 500, y: 500 }));
        // A quarter of the way across the picture: (656 + 152) / 1920 of the frame.
        let quarter = focus_at_request(808.0 / 1920.0, 0.25, false, false, frame).unwrap();
        assert_eq!(quarter.focus.unwrap().point, Some(WebcamPoint { x: 250, y: 250 }));
        // On a bar: nothing.
        assert!(focus_at_request(0.1, 0.5, false, false, frame).is_none());
        assert!(focus_at_request(0.9, 0.5, false, false, frame).is_none());
        // The frame was mirrored whole, so the box is where it was, turned back.
        let mirrored = focus_at_request(1.0 - 808.0 / 1920.0, 0.25, true, false, frame).unwrap();
        assert_eq!(mirrored.focus.unwrap().point, Some(WebcamPoint { x: 250, y: 250 }));
        // A box that doesn't fit its frame is left out of it.
        let bad = Some((1920, 1080, WebcamPicture { x: 1900, y: 0, width: 100, height: 1080 }));
        let whole = focus_at_request(0.5, 0.5, false, false, bad).unwrap();
        assert_eq!(whole.focus.unwrap().point, Some(WebcamPoint { x: 500, y: 500 }));
    }

    #[test]
    fn only_manual_focus_has_a_distance() {
        assert_eq!(focus_mode_request(webcam::FOCUS_LOCKED, 300).focus.unwrap().distance, None);
        assert_eq!(focus_mode_request(webcam::FOCUS_CONTINUOUS, 300).focus.unwrap().distance, None);
        let manual = focus_mode_request(webcam::FOCUS_MANUAL, 5000);
        assert!(manual.is_valid());
        assert_eq!(manual.focus.unwrap().distance, Some(webcam::POINT_MAX));
    }

    #[test]
    fn exposure_stays_within_what_the_protocol_allows() {
        let high = exposure_request(Some(9999), None);
        assert!(high.is_valid());
        assert_eq!(high.exposure.unwrap().compensation, Some(webcam::EXPOSURE_MAX));
        assert!(exposure_request(None, Some(true)).is_valid());
    }

    #[test]
    fn a_request_is_only_sent_for_what_the_camera_said_it_can_do() {
        let caps = caps();
        assert!(supported(&focus_at_request(0.5, 0.5, false, false, None).unwrap(), &caps));
        assert!(supported(&focus_mode_request(webcam::FOCUS_CONTINUOUS, 0), &caps));
        assert!(!supported(&focus_mode_request(webcam::FOCUS_MANUAL, 100), &caps));
        assert!(supported(&exposure_request(Some(66), None), &caps));
        assert!(supported(&exposure_request(None, Some(false)), &caps));
        assert!(!supported(&exposure_request(None, Some(true)), &caps), "it has no lock");
        assert!(supported(&white_balance_request(webcam::WB_DAYLIGHT), &caps));
        assert!(!supported(&white_balance_request(webcam::WB_CLOUDY), &caps));
        let fixed = WebcamControls { focus: None, exposure: None, white_balance: None, ..caps };
        assert!(!supported(&focus_at_request(0.5, 0.5, false, false, None).unwrap(), &fixed));
        assert!(!supported(&exposure_request(Some(0), None), &fixed));
        assert!(!supported(&white_balance_request(webcam::WB_AUTO), &fixed));
    }

    #[test]
    fn qml_gets_what_the_camera_can_do_and_leaves_out_what_it_cant() {
        let value: serde_json::Value = serde_json::from_str(&controls_to_json(&caps())).unwrap();
        assert_eq!(value["focus"]["tap"], true);
        // "macro" isn't a mode this app knows; "point" is the tap, not a mode to choose.
        assert_eq!(value["focus"]["modes"], json!(["continuous"]));
        assert_eq!(value["focus"]["mode"], "continuous");
        assert_eq!(value["focus"]["distance"], MIDDLE_DISTANCE);
        assert_eq!(value["exposure"]["min"], -200);
        assert_eq!(value["exposure"]["value"], 33);
        assert_eq!(value["exposure"]["canLock"], false);
        // "kelvin" has no control here.
        assert_eq!(value["whiteBalance"]["modes"], json!(["auto", "daylight"]));

        let fixed = WebcamControls { focus: None, exposure: None, white_balance: None, ..caps() };
        let value: serde_json::Value = serde_json::from_str(&controls_to_json(&fixed)).unwrap();
        assert!(value["focus"].is_null() && value["exposure"].is_null() && value["whiteBalance"].is_null());
    }
}
