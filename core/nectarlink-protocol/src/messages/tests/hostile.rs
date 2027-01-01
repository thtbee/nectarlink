// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;

    #[test]
    fn content_bearing_bodies_hide_text_and_keys_in_debug() {
        let note = ChatMessage { id: "n1".into(), text: "meet at noon".into() };
        assert!(!format!("{note:?}").contains("noon"));
        let edit = ChatEdit { id: "n1".into(), text: "meet at one".into() };
        assert!(!format!("{edit:?}").contains("meet"));
        let key = NotifyKey { key: "0|com.example.chat|7|alice|1000".into() };
        assert!(!format!("{key:?}").contains("alice"));
        let window =
            MirrorWindow { id: "1a2b".into(), title: "Bank statement.pdf".into(), preview: vec![9; 4] };
        assert!(!format!("{window:?}").contains("Bank"));
        let meta = CameraCaptureResultMeta {
            request_id: "r1".into(),
            mode: CameraCaptureMode::Photo,
            file_name: "Passport scan.jpg".into(),
            mime: "image/jpeg".into(),
            size: 10,
            width: 1,
            height: 1,
        };
        assert!(!format!("{meta:?}").contains("Passport"));
        let start = MirrorStart {
            max_size: 0,
            fps: 0,
            bitrate: 0,
            audio: false,
            session: 2,
            app: Some("com.example.chat".into()),
            stay_awake: false,
            screen_off: false,
            watch: None,
            sound_only: false,
            display: None,
            app_user: None,
            window: None,
            no_prompt: false,
            notification_key: Some("0|com.example.chat|7|alice|1000".into()),
            camera: false,
            monitor: None,
            continue_open: false,
            run: None,
        };
        let printed = format!("{start:?}");
        assert!(!printed.contains("alice"));
        assert!(printed.contains("notification_key: true"));
        let elevated =
            ElevatedUsbStart { apk: "/x.apk".into(), token: "c0ffee".repeat(6), grants: Vec::new() };
        assert!(!format!("{elevated:?}").contains("c0ffee"));
        let key = CallAction { id: "c".into(), action: "dtmf".into(), digit: Some("7".into()) };
        assert!(!format!("{key:?}").contains('7'));
        let watch = MediaWatch {
            player: "p".into(),
            title: Some("Home video".into()),
            file: Some(WatchFile { name: "holiday.mp4".into(), size: 1, position: 0 }),
        };
        assert!(!format!("{watch:?}").contains("ideo") && !format!("{watch:?}").contains("holiday"));
        let log = DiagLog { ask: 1, declined: false, lines: vec!["what was done".into()] };
        assert!(!format!("{log:?}").contains("what was done"));
        assert!(!format!("{:?}", WakeRelay { mac: [0xAB; 6], broadcast: None }).contains("171"));
    }

    #[test]
    fn a_small_picture_that_says_it_is_huge_is_left_out() {
        let png = |side: u32| {
            let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            png.extend_from_slice(&side.to_be_bytes());
            png.extend_from_slice(&64u32.to_be_bytes());
            png
        };
        assert!(!is_oversized_picture(&png(SMALL_PICTURE_SIDE)));
        assert!(is_oversized_picture(&png(SMALL_PICTURE_SIDE + 1)));
        // In every format an app shows, not only the usual two.
        let bmp = |side: i32| {
            [&b"BM"[..], &[0; 12], &40u32.to_le_bytes(), &64i32.to_le_bytes(), &side.to_le_bytes()].concat()
        };
        assert!(!is_oversized_picture(&bmp(-(SMALL_PICTURE_SIDE as i32))));
        assert!(is_oversized_picture(&bmp(SMALL_PICTURE_SIDE as i32 + 1)));
        assert!(!is_oversized_picture(b"\x89PNG") && !is_oversized_picture(b""));
    }

    #[test]
    fn audit_73_validation_rules() {
        // A photo request with both `id` and `ids` asks for all of them, once.
        let get =
            PhotoGet { id: "a".into(), ids: vec!["b".into(), "a".into(), "c".into()], ..Default::default() };
        assert_eq!(get.requested_ids(), ["a", "b", "c"]);
        assert_eq!(PhotoGet { ids: vec!["b".into()], ..Default::default() }.requested_ids(), ["b"]);
        assert!(PhotoGet::default().requested_ids().is_empty());
        // A list longer than any PC sends is read only as far as it counts.
        let long = PhotoGet { ids: (0..260_000).map(|n| format!("{n:x}")).collect(), ..Default::default() };
        let taken = long.requested_ids();
        assert_eq!(taken.len(), photos::MAX_GET_ITEMS);
        assert_eq!(taken.last().map(String::as_str), Some("c7"));

        // Dialled numbers: pauses and waits are fine, control characters aren't.
        assert!(CallDial { number: "+1 555 0100,,23#".into(), sim: None }.is_valid());
        assert!(CallDial { number: "555;1".into(), sim: None }.is_valid());
        assert!(!CallDial { number: "555\n0100".into(), sim: None }.is_valid());

        // `plugged` keeps only the documented values.
        let battery = |plugged: &str| Battery {
            level: 50,
            charging: true,
            plugged: Some(plugged.into()),
            full_in: None,
            cell_bars: None,
            cell_type: None,
            wifi_bars: None,
            unplug_at: None,
            plug_in_at: None,
            saver: false,
        };
        assert_eq!(battery("usb").sanitized().plugged.as_deref(), Some("usb"));
        assert_eq!(battery("<b>dock</b>").sanitized().plugged, None);

        // A wake target is a unicast adapter address.
        assert!(parse_mac("aa:bb:cc:dd:ee:ff").is_some());
        assert!(parse_mac("01:00:5e:00:00:01").is_none(), "multicast");
        assert!(parse_mac("ff:ff:ff:ff:ff:ff").is_none(), "broadcast");

        // An offered file's name is a plain file name.
        let file = |name: &str| WatchFile { name: name.into(), size: 1, position: 0 };
        assert!(file("Trip: day 1.mp4").is_valid());
        assert!(!file("..").is_valid());
        assert!(!file("a\u{7}b.mp4").is_valid());
    }

    #[test]
    fn fuzz_all_message_bodies_cbor_and_json_10k() {
        fn next_u64(seed: &mut u64) -> u64 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            *seed
        }

        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut buf = Vec::with_capacity(256);
        for i in 0..10_000usize {
            let len = (next_u64(&mut seed) as usize) % 192;
            buf.clear();
            for _ in 0..len {
                buf.push((next_u64(&mut seed) & 0xFF) as u8);
            }
            // Also mix in structured CBOR map prefixes so deeper serde paths run.
            if i % 2 == 1 && !buf.is_empty() {
                buf[0] = 0xA0 | ((buf[0] & 0x0F).min(8));
            }

            if let Ok(env) = Envelope::from_cbor(&buf) {
                let _ = format!("{env:?}");
                let _ = env.body::<Hello>().map(|m| format!("{m:?}"));
                let _ = env.body::<HelloUpdate>().map(|m| format!("{m:?}"));
                let _ = env.body::<DeviceInfo>().map(|m| m.sanitized());
                let _ = env.body::<ScreenShape>().map(|m| m.sanitized());
                let _ = env.body::<Battery>().map(|m| m.sanitized());
                let _ = env.body::<Notification>().map(|m| m.sanitized());
                let _ = env.body::<NotificationLive>().map(|m| m.sanitized());
                let _ = env.body::<ClipSet>().map(|m| (m.is_valid(), format!("{m:?}")));
                let _ = env.body::<MirrorInput>().map(|m| (m.is_valid(), format!("{m:?}")));
                let _ = env.body::<TaskNotify>().map(|m| (m.is_valid(), m.sanitized()));
            }

            // Directly fuzz CBOR deserialization across message body types.
            macro_rules! try_decode {
                ($($ty:ty),+ $(,)?) => {{
                    $(
                        if let Ok(v) = ciborium::from_reader::<$ty, _>(buf.as_slice()) {
                            let _ = format!("{v:?}");
                        }
                    )+
                }};
            }

            match i % 6 {
                0 => try_decode!(Hello, HelloUpdate, DeviceInfo, ScreenShape, Ping, Battery, Ring, ErrorBody),
                1 => try_decode!(
                    StreamHeader,
                    PairRequest,
                    PairAccept,
                    PairCommit,
                    PairNonce,
                    PairReveal,
                    PairConfirmed
                ),
                2 => try_decode!(
                    Notification,
                    NotificationLive,
                    NotifySnapshot,
                    NotifyKey,
                    NotifyAction,
                    ClipSet
                ),
                3 => try_decode!(MediaPlayer, MediaState, MediaCommand, PcPower, PcWakeInfo),
                4 => try_decode!(
                    MirrorStart,
                    MirrorPower,
                    MirrorRotate,
                    MirrorSession,
                    MirrorResize,
                    PhoneApp,
                    PhoneApps,
                    AppManage,
                    AppsQuery,
                    AppIconsGet,
                    AppIconsList,
                    MirrorInput
                ),
                _ => try_decode!(
                    MirrorConfig,
                    MirrorAudioConfig,
                    WebcamStart,
                    WebcamConfig,
                    WebcamControl,
                    WebcamControls,
                    CallState,
                    CallAction,
                    CallLog,
                    CallDial,
                    CallSims,
                    SmsThreads,
                    SmsSearch,
                    SmsResults,
                    SmsMessages,
                    SmsSend,
                    ContactsListGet,
                    ContactsList,
                    PhotoNew,
                    PhotoAlbumsList,
                    PhotoListGet,
                    PhotoItems,
                    PhotoThumbsGet,
                    PhotoThumbsList,
                    PhotoGet,
                    LinkOpen,
                    TaskNotify,
                    CameraCaptureRequest,
                    CameraCaptureOk,
                    CameraCaptureCancel,
                    CameraCaptureResultMeta,
                ),
            }
        }
    }

    #[test]
    fn fuzz_screen_shape_decode_and_sanitize_10k() {
        fn next_u64(seed: &mut u64) -> u64 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            *seed
        }
        fn next_f32(seed: &mut u64) -> f32 {
            let r = next_u64(seed);
            match r % 10 {
                0 => f32::from_bits(r as u32), // includes NaN, Inf, subnormals
                1 => 0.0,
                2 => -0.0,
                3 => 1.0,
                4 => -1.0,
                5 => ((r >> 8) as f32) / ((u64::MAX >> 8) as f32), // 0.0..=1.0
                6 => (((r >> 8) as f32) / ((u64::MAX >> 8) as f32)) * 6.0 - 0.5, // -0.5..=5.5
                _ => f32::from_bits((r >> 32) as u32),
            }
        }

        let mut seed = 0xD1B5_4A32_D192_ED03u64;
        for i in 0..10_000usize {
            let v = if i % 5 == 0 { (next_u64(&mut seed) % 4) as u32 } else { screen_limits::VERSION };
            let aspect = next_f32(&mut seed);
            let corners = (next_u64(&mut seed) & 1 == 0).then(|| ScreenCorners {
                tl: next_f32(&mut seed),
                tr: next_f32(&mut seed),
                br: next_f32(&mut seed),
                bl: next_f32(&mut seed),
            });
            let cutout_count = (next_u64(&mut seed) % 8) as usize;
            let mut cutouts = Vec::with_capacity(cutout_count);
            for _ in 0..cutout_count {
                cutouts.push(ScreenRect {
                    x: next_f32(&mut seed),
                    y: next_f32(&mut seed),
                    w: next_f32(&mut seed),
                    h: next_f32(&mut seed),
                });
            }
            let cutout_path = match i % 4 {
                0 => None,
                1 => Some("M 0.45 0.01 L 0.55 0.01 Z".to_owned()),
                2 => Some(format!("M {} {} L <script>", next_f32(&mut seed), next_f32(&mut seed))),
                _ => {
                    let len = (next_u64(&mut seed) as usize) % 600;
                    let s: String = (0..len)
                        .map(|_| {
                            let b = (next_u64(&mut seed) & 0x7F) as u8;
                            b as char
                        })
                        .collect();
                    Some(s)
                }
            };

            let shape = ScreenShape { v, aspect, corners, cutouts, cutout_path };
            if let Some(clean) = shape.sanitized() {
                assert_eq!(clean.v, screen_limits::VERSION);
                assert!(clean.aspect.is_finite());
                assert!((screen_limits::MIN_ASPECT..=screen_limits::MAX_ASPECT).contains(&clean.aspect));
                if let Some(c) = clean.corners {
                    for r in [c.tl, c.tr, c.br, c.bl] {
                        assert!(r.is_finite() && (0.0..=screen_limits::MAX_CORNER_RADIUS).contains(&r));
                    }
                }
                assert!(clean.cutouts.len() <= screen_limits::MAX_CUTOUTS);
                for rect in &clean.cutouts {
                    assert!(rect.x.is_finite() && (0.0..=1.0).contains(&rect.x));
                    assert!(rect.y.is_finite() && (0.0..=1.0).contains(&rect.y));
                    assert!(rect.w.is_finite() && rect.w > 0.0 && rect.x + rect.w <= 1.0002);
                    assert!(rect.h.is_finite() && rect.h > 0.0 && rect.y + rect.h <= 1.0002);
                }
                if let Some(ref path) = clean.cutout_path {
                    assert!(!path.is_empty() && path.len() <= screen_limits::MAX_CUTOUT_PATH_BYTES);
                }
                // Idempotence and CBOR round-trip of sanitized ScreenShape.
                let again = clean.clone().sanitized().expect("sanitized shape stays valid");
                assert_eq!(clean, again);
                let mut cbor = Vec::new();
                ciborium::into_writer(&clean, &mut cbor).unwrap();
                let from_cbor: ScreenShape = ciborium::from_reader(cbor.as_slice()).unwrap();
                assert_eq!(from_cbor.sanitized().unwrap(), clean);
            }
        }
    }
}
