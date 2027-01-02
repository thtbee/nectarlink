// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;
    use serde::Serialize;

    fn focus(mode: &str) -> WebcamFocus {
        WebcamFocus { mode: mode.into(), point: None, hold: false, distance: None }
    }

    #[test]
    fn webcam_control_validates_each_part() {
        let tap = WebcamFocus { point: Some(WebcamPoint { x: 250, y: 600 }), ..focus(webcam::FOCUS_POINT) };
        let control = WebcamControl {
            focus: Some(tap.clone()),
            exposure: Some(WebcamExposure { compensation: Some(-100), lock: Some(false) }),
            white_balance: Some(WebcamWhiteBalance { mode: webcam::WB_KELVIN.into(), kelvin: Some(5200) }),
        };
        assert!(control.is_valid());
        let env = Envelope::new(types::WEBCAM_CONTROL, &control).unwrap();
        let back: WebcamControl = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, control);

        // A request with nothing in it asks for nothing.
        assert!(!WebcamControl::default().is_valid());
        // Parts left out aren't on the wire.
        let only = WebcamControl { focus: Some(focus(webcam::FOCUS_LOCKED)), ..Default::default() };
        assert!(only.is_valid());
        let bytes = Envelope::new(types::WEBCAM_CONTROL, &only).unwrap().to_cbor();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("exposure") && !text.contains("white_balance") && !text.contains("hold"));

        // Focus: the fields go with their mode, and a point stays on the picture.
        assert!(focus(webcam::FOCUS_CONTINUOUS).is_valid());
        assert!(WebcamFocus { hold: true, ..tap.clone() }.is_valid());
        assert!(!WebcamFocus { point: None, ..tap.clone() }.is_valid());
        assert!(!WebcamFocus { point: Some(WebcamPoint { x: 1001, y: 0 }), ..tap.clone() }.is_valid());
        assert!(!WebcamFocus { distance: Some(10), ..tap }.is_valid());
        assert!(!WebcamFocus { hold: true, ..focus(webcam::FOCUS_LOCKED) }.is_valid());
        assert!(
            !WebcamFocus { point: Some(WebcamPoint { x: 1, y: 1 }), ..focus(webcam::FOCUS_LOCKED) }
                .is_valid()
        );
        assert!(WebcamFocus { distance: Some(1000), ..focus(webcam::FOCUS_MANUAL) }.is_valid());
        assert!(!WebcamFocus { distance: Some(1001), ..focus(webcam::FOCUS_MANUAL) }.is_valid());
        assert!(!focus(webcam::FOCUS_MANUAL).is_valid());
        assert!(!focus("macro").is_valid());

        // Exposure: something to change, in range.
        assert!(WebcamExposure { compensation: Some(600), lock: None }.is_valid());
        assert!(WebcamExposure { compensation: None, lock: Some(true) }.is_valid());
        assert!(!WebcamExposure::default().is_valid());
        assert!(!WebcamExposure { compensation: Some(601), lock: None }.is_valid());
        assert!(!WebcamExposure { compensation: Some(-601), lock: Some(true) }.is_valid());

        // White balance: a temperature only with "kelvin", and within what it may ask.
        let wb = |mode: &str, kelvin| WebcamWhiteBalance { mode: mode.into(), kelvin };
        assert!(wb(webcam::WB_AUTO, None).is_valid());
        assert!(wb(webcam::WB_DAYLIGHT, None).is_valid());
        assert!(wb(webcam::WB_KELVIN, Some(webcam::KELVIN_MIN)).is_valid());
        assert!(wb(webcam::WB_KELVIN, Some(webcam::KELVIN_MAX)).is_valid());
        assert!(!wb(webcam::WB_KELVIN, Some(webcam::KELVIN_MAX + 1)).is_valid());
        assert!(!wb(webcam::WB_KELVIN, None).is_valid());
        assert!(!wb(webcam::WB_AUTO, Some(5000)).is_valid());
        assert!(!wb("tungsten", None).is_valid());

        // One bad part makes the whole request bad.
        let bad = WebcamControl { exposure: Some(WebcamExposure::default()), ..control };
        assert!(!bad.is_valid());
    }

    #[test]
    fn webcam_controls_round_trip_and_tolerate_newer_phones() {
        let controls = WebcamControls {
            focus: Some(WebcamFocusCaps {
                modes: vec![webcam::FOCUS_CONTINUOUS.into(), webcam::FOCUS_POINT.into(), "macro".into()],
            }),
            exposure: Some(WebcamExposureCaps { min: -300, max: 300, step: 33, lock: true }),
            white_balance: Some(WebcamWhiteBalanceCaps {
                modes: vec![webcam::WB_AUTO.into(), webcam::WB_KELVIN.into()],
                kelvin: Some((2500, 8000)),
            }),
            state: WebcamControlState {
                focus: webcam::FOCUS_CONTINUOUS.into(),
                focus_distance: None,
                exposure_compensation: 0,
                exposure_locked: false,
                white_balance: webcam::WB_AUTO.into(),
                kelvin: None,
            },
        };
        // A mode it doesn't know is no reason to refuse the rest.
        assert!(controls.is_valid());
        let env = Envelope::new(types::WEBCAM_CONTROLS, &controls).unwrap().reply_to(Some(7));
        let back: WebcamControls = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, controls);

        // A camera with fixed focus and nothing else says so by leaving the parts out.
        let fixed = WebcamControls { focus: None, exposure: None, white_balance: None, ..controls.clone() };
        assert!(fixed.is_valid());

        let upside_down = WebcamExposureCaps { min: 300, max: -300, step: 33, lock: true };
        assert!(!WebcamControls { exposure: Some(upside_down), ..controls.clone() }.is_valid());
        let no_step = WebcamExposureCaps { min: -300, max: 300, step: 0, lock: false };
        assert!(!WebcamControls { exposure: Some(no_step), ..controls.clone() }.is_valid());
        let backwards = WebcamWhiteBalanceCaps { modes: vec![], kelvin: Some((8000, 2500)) };
        assert!(!WebcamControls { white_balance: Some(backwards), ..controls.clone() }.is_valid());
        let far = WebcamControlState { focus_distance: Some(1001), ..controls.state.clone() };
        assert!(!WebcamControls { state: far, ..controls }.is_valid());
    }

    #[test]
    fn webcam_messages_validate_and_round_trip() {
        let start = WebcamStart::default();
        assert!(start.is_valid());
        let env = Envelope::new(types::WEBCAM_START, &start).unwrap();
        let back: WebcamStart = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, start);

        let front_1080 = WebcamStart {
            camera: webcam::CAMERA_FRONT.into(),
            width: 1920,
            height: 1080,
            fps: 30,
            bitrate: 8_000_000,
        };
        assert!(front_1080.is_valid());
        assert!(!WebcamStart { camera: "telephoto".into(), ..start.clone() }.is_valid());
        assert!(!WebcamStart { width: 100, ..start.clone() }.is_valid());
        assert!(!WebcamStart { fps: 0, ..start }.is_valid());

        let cfg = WebcamConfig {
            codec: webcam::H264.into(),
            width: 1280,
            height: 720,
            camera: webcam::CAMERA_BACK.into(),
            fps: 30,
            max_height: 1080,
            picture: None,
        };
        assert!(cfg.is_valid());
        assert_eq!(WebcamConfig::from_cbor(&cfg.to_cbor()).unwrap(), cfg);
        let hevc = WebcamConfig { codec: webcam::H265.into(), ..cfg.clone() };
        assert!(hevc.is_valid());
        assert_eq!(WebcamConfig::from_cbor(&hevc.to_cbor()).unwrap(), hevc);
        assert!(!WebcamConfig { codec: "vp8".into(), ..cfg.clone() }.is_valid());
        assert!(!WebcamConfig { width: 0, ..cfg.clone() }.is_valid());

        // The picture inside a letterboxed frame: a 9:16 picture in 1920x1080.
        let boxed = WebcamConfig {
            width: 1920,
            height: 1080,
            picture: Some(WebcamPicture { x: 656, y: 0, width: 608, height: 1080 }),
            ..cfg.clone()
        };
        assert!(boxed.is_valid());
        assert_eq!(WebcamConfig::from_cbor(&boxed.to_cbor()).unwrap(), boxed);
        // A picture that is empty or reaches outside the frame is refused.
        for (x, y, width, height) in [(0, 0, 0, 10), (0, 0, 10, 0), (1900, 0, 100, 1080), (0, 1, 1920, 1080)]
        {
            let bad = WebcamConfig { picture: Some(WebcamPicture { x, y, width, height }), ..boxed.clone() };
            assert!(!bad.is_valid(), "{x},{y} {width}x{height}");
        }
        // Without it, nothing is on the wire for a phone before the field existed to read.
        assert!(!String::from_utf8_lossy(&cfg.to_cbor()).contains("picture"));

        // A phone before 0.1.5 doesn't say what its camera can do: 4K stays offered.
        #[derive(Serialize)]
        struct Before {
            codec: &'static str,
            width: u32,
            height: u32,
            camera: &'static str,
            fps: u32,
        }
        let mut old = Vec::new();
        let before =
            Before { codec: webcam::H264, width: 1920, height: 1080, camera: webcam::CAMERA_FRONT, fps: 30 };
        ciborium::into_writer(&before, &mut old).unwrap();
        assert_eq!(WebcamConfig::from_cbor(&old).unwrap().max_height, 2160);
    }

    #[test]
    fn continuity_camera_messages_round_trip() {
        let req = CameraCaptureRequest { request_id: "req-1".into(), mode: CameraCaptureMode::Scan };
        let env = Envelope::new(types::CAMERA_CAPTURE_REQUEST, &req).unwrap();
        let back: CameraCaptureRequest = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, req);

        let ok = CameraCaptureOk { request_id: "req-1".into() };
        let env_ok = Envelope::new(types::CAMERA_CAPTURE_OK, &ok).unwrap();
        let back_ok: CameraCaptureOk = Envelope::from_cbor(&env_ok.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_ok, ok);

        let cancel =
            CameraCaptureCancel { request_id: "req-1".into(), reason: Some("user dismissed".into()) };
        let env_cancel = Envelope::new(types::CAMERA_CAPTURE_CANCEL, &cancel).unwrap();
        let back_cancel: CameraCaptureCancel =
            Envelope::from_cbor(&env_cancel.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_cancel, cancel);

        let meta = CameraCaptureResultMeta {
            request_id: "req-1".into(),
            mode: CameraCaptureMode::Photo,
            file_name: "IMG_20260409.jpg".into(),
            mime: "image/jpeg".into(),
            size: 12345,
            width: 1920,
            height: 1080,
        };
        let env_meta = Envelope::new(continuity_camera::RESULT_META, &meta).unwrap();
        let back_meta: CameraCaptureResultMeta =
            Envelope::from_cbor(&env_meta.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_meta, meta);
    }
}
