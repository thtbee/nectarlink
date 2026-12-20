// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;
    use serde::Serialize;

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
