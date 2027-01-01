// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;
    use serde::{Deserialize, Serialize};

    #[test]
    fn the_phones_sound_volume_is_a_percentage() {
        assert!(MirrorVolume { level: 0 }.is_valid());
        assert!(MirrorVolume { level: 100 }.is_valid());
        assert!(!MirrorVolume { level: 101 }.is_valid());
        let env = crate::Envelope::new(types::MIRROR_VOLUME, &MirrorVolume { level: 40 }).unwrap();
        assert_eq!(env.body::<MirrorVolume>().unwrap(), MirrorVolume { level: 40 });
    }

    #[test]
    fn sound_only_is_the_phones_sound_and_nothing_else() {
        let sound = MirrorStart {
            max_size: 0,
            fps: 0,
            bitrate: 0,
            audio: true,
            session: mirror::SCREEN,
            app: None,
            stay_awake: false,
            screen_off: false,
            watch: None,
            sound_only: true,
            display: None,
            app_user: None,
            window: None,
            no_prompt: false,
            notification_key: None,
            camera: false,
            monitor: None,
            continue_open: false,
            run: None,
        };
        assert!(sound.is_valid());
        assert!(!MirrorStart { audio: false, ..sound.clone() }.is_valid(), "the sound is the point");
        assert!(!MirrorStart { session: 2, app: Some("com.example.app".into()), ..sound.clone() }.is_valid());
        assert!(!MirrorStart { app_user: Some(999), ..sound.clone() }.is_valid());
        assert!(
            !MirrorStart { notification_key: Some("0|com.example.app|1|null|1000".into()), ..sound.clone() }
                .is_valid()
        );
        assert!(!MirrorStart { watch: Some("Chrome".into()), ..sound.clone() }.is_valid());
        assert!(!MirrorStart { screen_off: true, ..sound.clone() }.is_valid(), "nothing about the screen");
        // It survives the trip, and a request without it is the screen, as before.
        let env = crate::Envelope::new(types::MIRROR_START, &sound).unwrap();
        assert!(env.body::<MirrorStart>().unwrap().sound_only);
        let screen =
            crate::Envelope::new(types::MIRROR_START, &MirrorStart { sound_only: false, ..sound }).unwrap();
        assert!(!screen.body::<MirrorStart>().unwrap().sound_only);
    }

    #[test]
    fn a_monitor_is_a_whole_screen_of_a_real_size_and_older_pcs_read_past_it() {
        // What 0.1.7 and 0.1.8 read of it.
        #[derive(Debug, PartialEq, Deserialize)]
        struct Older {
            max_size: u32,
            #[serde(default)]
            display: Option<u32>,
        }
        let monitor = MirrorMonitor { width: 3840, height: 2160 };
        let start = MirrorStart {
            max_size: 3840,
            fps: 60,
            bitrate: 20_000_000,
            audio: false,
            session: mirror::SCREEN,
            app: None,
            stay_awake: false,
            screen_off: false,
            watch: None,
            sound_only: false,
            display: Some(7),
            app_user: None,
            window: None,
            no_prompt: false,
            notification_key: None,
            camera: false,
            monitor: Some(monitor),
            continue_open: false,
            run: None,
        };
        assert!(start.is_valid());
        let env = Envelope::new(types::MIRROR_START, &start).unwrap();
        assert_eq!(env.body::<MirrorStart>().unwrap(), start);
        assert_eq!(env.body::<Older>().unwrap(), Older { max_size: 3840, display: Some(7) });
        for (width, height) in [(0, 0), (1920, 0), (319, 1080), (1920, 16_385), (u32::MAX, u32::MAX)] {
            let monitor = Some(MirrorMonitor { width, height });
            assert!(!MirrorStart { monitor, ..start.clone() }.is_valid(), "{width}x{height}");
        }
        assert!(!MirrorStart { watch: Some("Chrome".into()), ..start.clone() }.is_valid());
        assert!(!MirrorStart { camera: true, display: None, ..start.clone() }.is_valid());
        assert!(!MirrorStart { window: Some("1a2b".into()), display: None, ..start.clone() }.is_valid());
        assert!(!MirrorStart { session: 2, app: Some("com.example.app".into()), ..start.clone() }.is_valid());
        assert!(!MirrorStart { sound_only: true, audio: true, ..start }.is_valid());
    }

    #[test]
    fn no_prompt_round_trips_and_older_peers_read_it() {
        // What a 0.1.6 phone or PC reads and writes: the sound-only request
        // without `no_prompt` (#1061).
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Older {
            max_size: u32,
            fps: u32,
            bitrate: u32,
            #[serde(default)]
            audio: bool,
            #[serde(default)]
            session: u32,
            #[serde(default, skip_serializing_if = "std::ops::Not::not")]
            sound_only: bool,
        }
        let quiet = MirrorStart {
            max_size: 0,
            fps: 0,
            bitrate: 0,
            audio: true,
            session: mirror::SCREEN,
            app: None,
            stay_awake: false,
            screen_off: false,
            watch: None,
            sound_only: true,
            display: None,
            app_user: None,
            window: None,
            no_prompt: true,
            notification_key: None,
            camera: false,
            monitor: None,
            continue_open: false,
            run: None,
        };
        assert!(quiet.is_valid());
        // A newer phone reads it as sent.
        let env = crate::Envelope::new(types::MIRROR_START, &quiet).unwrap();
        let read: MirrorStart = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(read, quiet);
        // An older phone reads the same sound-only request, `no_prompt` left aside.
        let old: Older = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(old, Older { max_size: 0, fps: 0, bitrate: 0, audio: true, session: 0, sound_only: true });
        // A newer phone reads an older PC's request: it may still ask.
        let env = crate::Envelope::new(types::MIRROR_START, &old).unwrap();
        let read: MirrorStart = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert!(read.sound_only && !read.no_prompt);
        assert_eq!(read, MirrorStart { no_prompt: false, ..quiet.clone() });
        // And a request that may ask leaves it off the wire.
        let asking = MirrorStart { no_prompt: false, ..quiet };
        let env = crate::Envelope::new(types::MIRROR_START, &asking).unwrap();
        assert!(!format!("{:?}", env.body_value().unwrap()).contains("no_prompt"));
    }

    #[test]
    fn app_manage_round_trips_and_older_peers_read_it() {
        let ask = AppManage { pkg: "com.example.chat".into(), action: app_manage::CLEAR_DATA.into() };
        assert!(ask.is_valid());
        let env = Envelope::new(types::MIRROR_APP_MANAGE, &ask).unwrap();
        let back: AppManage = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, ask);

        // A newer PC's action is still a message: the phone says UNSUPPORTED.
        let newer = AppManage { pkg: "com.example.chat".into(), action: "clear_cache".into() };
        assert!(newer.is_valid());
        assert!(!app_manage::is_action(&newer.action));
        for action in app_manage::ACTIONS {
            assert!(app_manage::is_action(action), "{action}");
            assert!(AppManage { pkg: "com.example.chat".into(), action: action.into() }.is_valid());
        }
        let long_pkg = "a.b".repeat(200);
        for pkg in ["", "chat", "com..chat", "com.example.chat;reboot", "-k com.example", long_pkg.as_str()] {
            assert!(!AppManage { pkg: pkg.into(), action: app_manage::OFF.into() }.is_valid(), "{pkg}");
        }
        let long_action = "x".repeat(33);
        for action in ["", "Off", "off now", "off;reboot", long_action.as_str()] {
            assert!(
                !AppManage { pkg: "com.example.chat".into(), action: action.into() }.is_valid(),
                "{action}"
            );
        }

        // Only opening App info and stopping an app go without the phone's switch.
        assert!(!app_manage::needs_switch(app_manage::INFO));
        assert!(!app_manage::needs_switch(app_manage::FORCE_STOP));
        for action in [app_manage::CLEAR_DATA, app_manage::OFF, app_manage::ON, "clear_cache"] {
            assert!(app_manage::needs_switch(action), "{action}");
        }

        // A request without a body (a PC before 0.1.7) asks for no turned-off apps.
        assert_eq!(Envelope::empty(types::MIRROR_APPS).body::<AppsQuery>().unwrap(), AppsQuery::default());
        let with_off = Envelope::new(types::MIRROR_APPS, &AppsQuery { off: true, all: false }).unwrap();
        assert!(Envelope::from_cbor(&with_off.to_cbor()).unwrap().body::<AppsQuery>().unwrap().off);
        // ...and an empty query stays an empty map on the wire.
        let plain = Envelope::new(types::MIRROR_APPS, &AppsQuery::default()).unwrap();
        assert_eq!(plain.body_value().unwrap(), Some(ciborium::Value::Map(Vec::new())));

        // `off` travels only when set, and an older answer reads as on.
        let on = PhoneApp {
            pkg: "com.example.chat".into(),
            label: "Chat".into(),
            icon: None,
            icon_rev: None,
            user_id: None,
            profile_kind: None,
            off: false,
            system: false,
            removed: false,
            no_launcher: false,
        };
        let turned_off = PhoneApp { off: true, ..on.clone() };
        let env =
            Envelope::new(types::MIRROR_APPS, &PhoneApps { apps: vec![on.clone(), turned_off.clone()] })
                .unwrap();
        let back: PhoneApps = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.apps, vec![on.clone(), turned_off]);
        let mut bytes = Vec::new();
        ciborium::into_writer(&on, &mut bytes).unwrap();
        let fields: ciborium::Value = ciborium::from_reader(bytes.as_slice()).unwrap();
        let keys: Vec<_> = fields.as_map().unwrap().iter().filter_map(|(k, _)| k.as_text()).collect();
        for field in ["off", "system", "removed", "no_launcher"] {
            assert!(!keys.contains(&field), "{keys:?}");
        }

        // Removing and restoring (#762 phase 2) need the switch, and a phone
        // offering the full list: older phones answer them UNSUPPORTED.
        for action in app_manage::NEEDS_ALL {
            assert!(app_manage::is_action(action), "{action}");
            assert!(app_manage::needs_switch(action), "{action}");
            assert!(app_manage::needs_all(action), "{action}");
        }
        for action in [
            app_manage::INFO,
            app_manage::FORCE_STOP,
            app_manage::CLEAR_DATA,
            app_manage::OFF,
            app_manage::ON,
        ] {
            assert!(!app_manage::needs_all(action), "{action}");
        }

        // The refusals are codes a PC can tell apart, not prose.
        for code in [app_manage::SWITCH_OFF, app_manage::PROTECTED] {
            let env = Envelope::error(crate::ErrorCode::Other(code.into()), "no");
            let body: ErrorBody = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
            assert_eq!(body.code.as_str(), code);
        }
    }

    #[test]
    fn the_full_app_list_is_asked_for_and_marked_without_troubling_older_peers() {
        // Asking for every app: `all` travels only when set.
        let all = AppsQuery { all: true, ..AppsQuery::default() };
        let env = Envelope::new(types::MIRROR_APPS, &all).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<AppsQuery>().unwrap(), all);
        let off_only = Envelope::new(types::MIRROR_APPS, &AppsQuery { off: true, all: false }).unwrap();
        let ciborium::Value::Map(fields) = off_only.body_value().unwrap().unwrap() else { panic!("a map") };
        assert_eq!(fields.len(), 1, "only `off`");

        // An app of the full list, marked, reads back as itself...
        let removed = PhoneApp {
            pkg: "com.example.bloat".into(),
            label: "Bloat".into(),
            icon: None,
            icon_rev: None,
            user_id: None,
            profile_kind: None,
            off: false,
            system: true,
            removed: true,
            no_launcher: true,
        };
        let env = Envelope::new(types::MIRROR_APPS, &PhoneApps { apps: vec![removed.clone()] }).unwrap();
        let back: PhoneApps = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.apps, vec![removed.clone()]);

        // ...and a PC before it reads the same answer without the marks.
        #[derive(Deserialize)]
        struct OlderApp {
            pkg: String,
            #[allow(dead_code)]
            label: String,
            #[serde(default)]
            off: bool,
        }
        #[derive(Deserialize)]
        struct OlderApps {
            apps: Vec<OlderApp>,
        }
        let older: OlderApps = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(older.apps[0].pkg, "com.example.bloat");
        assert!(!older.apps[0].off);
    }

    #[test]
    fn opus_sound_is_its_own_format() {
        let opus = MirrorAudioConfig { codec: mirror::OPUS.into(), rate: mirror::OPUS_RATE, channels: 2 };
        assert!(opus.is_opus());
        assert_eq!(MirrorAudioConfig::from_cbor(&opus.to_cbor()).unwrap(), opus);
        // The microphone and calls check `is_valid`: they never take Opus.
        assert!(!opus.is_valid());
        assert!(MirrorAudioConfig { channels: 1, ..opus.clone() }.is_opus());
        assert!(!MirrorAudioConfig { channels: 3, ..opus.clone() }.is_opus());
        assert!(!MirrorAudioConfig { channels: 0, ..opus.clone() }.is_opus());
        // Opus plays at 48 kHz here, whatever its source rate was.
        assert!(!MirrorAudioConfig { rate: 44_100, ..opus.clone() }.is_opus());
        let pcm = MirrorAudioConfig { codec: mirror::PCM.into(), rate: 48_000, channels: 2 };
        assert!(pcm.is_valid());
        assert!(!pcm.is_opus());
    }

    #[test]
    fn mirror_config_display_is_optional_both_ways() {
        let config =
            MirrorConfig { codec: "h264".into(), width: 1920, height: 1080, session: 0, display: Some(2) };
        assert_eq!(MirrorConfig::from_cbor(&config.to_cbor()).unwrap(), config);
        // An older PC's format names no screen.
        #[derive(Serialize)]
        struct Old {
            codec: String,
            width: u32,
            height: u32,
            session: u32,
        }
        let mut old = Vec::new();
        ciborium::into_writer(&Old { codec: "h264".into(), width: 1280, height: 720, session: 0 }, &mut old)
            .unwrap();
        assert_eq!(MirrorConfig::from_cbor(&old).unwrap().display, None);
        // And leaving it out writes nothing for it, as before.
        let none = MirrorConfig { display: None, ..config };
        assert_eq!(none.to_cbor(), {
            let mut v = Vec::new();
            ciborium::into_writer(
                &Old { codec: "h264".into(), width: 1920, height: 1080, session: 0 },
                &mut v,
            )
            .unwrap();
            v
        });
    }

    #[test]
    fn mirror_stop_reason_is_optional_both_ways() {
        let stop = MirrorStop {
            session: 4,
            reason: Some("Error: Activity class does not exist.".into()),
            ..MirrorStop::default()
        };
        assert!(stop.is_valid());
        let env = crate::Envelope::new(types::MIRROR_STOP, &stop).unwrap();
        let decoded: MirrorStop = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(decoded, stop);
        // An older device reads only the session.
        let old: MirrorSession = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(old, MirrorSession { session: 4 });
        // And an older device's stop has no reason.
        let env = crate::Envelope::new(types::MIRROR_STOP, &MirrorSession { session: 2 }).unwrap();
        let decoded: MirrorStop = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(decoded, MirrorStop { session: 2, ..MirrorStop::default() });
        let long = Some("x".repeat(MirrorStop::MAX_REASON + 1));
        assert!(!MirrorStop { reason: long, ..MirrorStop::default() }.is_valid());
    }

    /// A number goes beside what was there before it, and a message without one is as it was.
    #[test]
    fn the_number_of_a_mirroring_is_optional_both_ways() {
        let stop = MirrorStop { session: 3, reason: None, run: Some(u64::MAX), shared: true };
        let env = crate::Envelope::new(types::MIRROR_STOP, &stop).unwrap();
        assert_eq!(env.body::<MirrorStop>().unwrap(), stop);
        assert_eq!(env.body::<MirrorSession>().unwrap(), MirrorSession { session: 3 });
        let plain = crate::Envelope::new(types::MIRROR_STOP, &MirrorSession { session: 3 }).unwrap();
        let unnumbered = MirrorStop { session: 3, ..MirrorStop::default() };
        assert_eq!(plain.body::<MirrorStop>().unwrap(), unnumbered);
        assert_eq!(crate::Envelope::new(types::MIRROR_STOP, &unnumbered).unwrap().to_cbor(), plain.to_cbor());

        let notice = MirrorNotice { session: 0, code: mirror::NOTICE_DECLINED.into(), run: Some(5) };
        let env = crate::Envelope::new(types::MIRROR_NOTICE, &notice).unwrap();
        assert_eq!(env.body::<MirrorNotice>().unwrap(), notice);
    }

    #[test]
    fn a_config_packet_carries_the_number_beside_any_format() {
        let video =
            MirrorConfig { codec: "h264".into(), width: 1920, height: 1080, session: 4, display: Some(2) };
        assert_eq!(MirrorRun::of(&video.to_cbor()), None);
        let numbered = MirrorRun::put(video.to_cbor(), 7);
        assert_eq!(MirrorRun::of(&numbered), Some(7));
        // Older devices read the format past it.
        assert_eq!(MirrorConfig::from_cbor(&numbered).unwrap(), video);
        // The size changed and the app sent the format again.
        assert_eq!(MirrorRun::of(&MirrorRun::put(numbered, 8)), Some(8));

        let sound = MirrorAudioConfig { codec: mirror::PCM.into(), rate: 48_000, channels: 2 };
        let numbered = MirrorRun::put(sound.to_cbor(), u64::MAX);
        assert_eq!(MirrorRun::of(&numbered), Some(u64::MAX));
        assert_eq!(MirrorAudioConfig::from_cbor(&numbered).unwrap(), sound);

        // What isn't a format stays as it is, and has no number.
        for junk in [vec![], vec![0xff; 9], vec![0x01]] {
            assert_eq!(MirrorRun::of(&junk), None);
            assert_eq!(MirrorRun::put(junk.clone(), 7), junk);
        }
    }

    #[test]
    fn mirror_notices_carry_a_short_code() {
        let notice = MirrorNotice { session: 3, code: mirror::NOTICE_INPUT_BLOCKED.into(), run: None };
        assert!(notice.is_valid());
        let env = crate::Envelope::new(types::MIRROR_NOTICE, &notice).unwrap();
        let decoded: MirrorNotice = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(decoded, notice);
        assert!(
            MirrorNotice { session: 0, code: mirror::NOTICE_SEND_NEEDS_ASSIST.into(), run: None }.is_valid()
        );
        assert!(MirrorNotice { session: 4, code: mirror::NOTICE_ENTER_BY_SEND.into(), run: None }.is_valid());
        for code in [mirror::NOTICE_ASKS_FIRST, mirror::NOTICE_CANT_ASK, mirror::NOTICE_DECLINED] {
            assert!(
                MirrorNotice { session: mirror::SCREEN, code: code.into(), run: None }.is_valid(),
                "{code}"
            );
        }
        // The PC's secure desktop (#1110) goes in the same short codes.
        for code in [
            mirror::NOTICE_PC_SECURE_SCREEN,
            mirror::NOTICE_PC_LOCKED,
            mirror::NOTICE_PC_DESKTOP_BACK,
            mirror::NOTICE_PC_IN_USE,
            mirror::NOTICE_PC_NO_MONITOR,
            mirror::NOTICE_PC_REFUSED,
            mirror::NOTICE_WEBCAM_IN_USE,
            mirror::NOTICE_MIC_IN_USE,
        ] {
            let notice = MirrorNotice { session: mirror::SCREEN, code: code.into(), run: None };
            assert!(notice.is_valid(), "{code}");
            let env = crate::Envelope::new(types::MIRROR_NOTICE, &notice).unwrap();
            let decoded: MirrorNotice = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
            assert_eq!(decoded, notice);
        }
        // The phone's screen lit again on the phone (#1424).
        for code in [mirror::NOTICE_SCREEN_LIT_HERE, mirror::NOTICE_SCREEN_LIT_ALERT] {
            let notice = MirrorNotice { session: mirror::SCREEN, code: code.into(), run: None };
            assert!(notice.is_valid(), "{code}");
            let env = crate::Envelope::new(types::MIRROR_NOTICE, &notice).unwrap();
            let decoded: MirrorNotice = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
            assert_eq!(decoded, notice);
        }
        for code in ["", "Input_Blocked", "input blocked", &"a".repeat(33), "über"] {
            assert!(!MirrorNotice { session: 0, code: code.into(), run: None }.is_valid(), "{code}");
        }
    }

    #[test]
    fn mirror_resize_dpi_is_optional_both_ways() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct OlderResize {
            session: u32,
            width: u32,
            height: u32,
            #[serde(default = "default_zoom")]
            zoom: u32,
        }
        fn default_zoom() -> u32 {
            100
        }

        let with_dpi = MirrorResize { session: 3, width: 1800, height: 1200, zoom: 100, dpi: Some(240) };
        assert!(with_dpi.is_valid());
        assert!(MirrorResize { dpi: Some(72), ..with_dpi }.is_valid());
        assert!(MirrorResize { dpi: Some(1000), ..with_dpi }.is_valid());
        assert!(!MirrorResize { dpi: Some(0), ..with_dpi }.is_valid());
        assert!(!MirrorResize { dpi: Some(71), ..with_dpi }.is_valid());
        assert!(!MirrorResize { dpi: Some(1001), ..with_dpi }.is_valid());

        // Newer phone reads dpi as sent.
        let env = Envelope::new(types::MIRROR_RESIZE, &with_dpi).unwrap();
        let decoded: MirrorResize = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(decoded, with_dpi);

        // Older phone ignores dpi and reads size and zoom as before.
        let old: OlderResize = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(old, OlderResize { session: 3, width: 1800, height: 1200, zoom: 100 });

        // Newer phone reads an older PC's resize with dpi = None.
        let old_env = Envelope::new(types::MIRROR_RESIZE, &old).unwrap();
        let from_old: MirrorResize = Envelope::from_cbor(&old_env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(from_old, MirrorResize { dpi: None, ..with_dpi });

        // Omitting dpi writes the exact same bytes as the older message.
        let without_dpi = MirrorResize { dpi: None, ..with_dpi };
        assert!(without_dpi.is_valid());
        let plain_env = Envelope::new(types::MIRROR_RESIZE, &without_dpi).unwrap();
        assert_eq!(plain_env.to_cbor(), old_env.to_cbor());
    }

    /// A PNG's signature and header, saying it is `width` by `height`.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend_from_slice(&width.to_be_bytes());
        png.extend_from_slice(&height.to_be_bytes());
        png
    }

    #[test]
    fn app_icons_round_trip() {
        let key = |user_id| AppIconKey { pkg: "com.example.chat".into(), user_id };
        let get = AppIconsGet { apps: vec![key(None), key(Some(10))] };
        assert!(get.is_valid());
        let env = Envelope::new(types::MIRROR_APP_ICONS, &get).unwrap();
        let back: AppIconsGet = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, get);
        assert!(!AppIconsGet { apps: Vec::new() }.is_valid());
        assert!(AppIconsGet { apps: vec![key(None); mirror::MAX_ICON_BATCH] }.is_valid());
        assert!(!AppIconsGet { apps: vec![key(None); mirror::MAX_ICON_BATCH + 1] }.is_valid());
        assert!(!AppIconsGet { apps: vec![key(Some(mirror::MAX_APP_USER + 1))] }.is_valid());
        assert!(!AppIconsGet { apps: vec![AppIconKey { pkg: "../chat".into(), user_id: None }] }.is_valid());

        let list = AppIconsList {
            icons: vec![
                PhoneAppIcon {
                    pkg: "com.example.chat".into(),
                    user_id: None,
                    rev: Some("0a1b2c".into()),
                    png: Some(png(96, 96)),
                },
                PhoneAppIcon { pkg: "com.example.chat".into(), user_id: Some(10), rev: None, png: None },
            ],
        };
        let env = Envelope::new(types::MIRROR_APP_ICONS_LIST, &list).unwrap();
        let back: AppIconsList = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, list);
        // The bytes stay out of logs: only how many there are.
        assert!(format!("{:?}", list.icons[0]).contains("png: Some(24)"));
        // The icon travels as bytes, not as a list of numbers.
        let ciborium::Value::Map(fields) = ciborium::Value::serialized(&list.icons[0]).unwrap() else {
            panic!("a map")
        };
        assert!(fields.iter().any(|(k, v)| k.as_text() == Some("png") && v.is_bytes()));
    }

    #[test]
    fn icon_rev_travels_only_when_set_and_older_peers_read_the_list() {
        let plain = PhoneApp {
            pkg: "com.example.chat".into(),
            label: "Chat".into(),
            icon: None,
            icon_rev: None,
            user_id: None,
            profile_kind: None,
            off: false,
            system: false,
            removed: false,
            no_launcher: false,
        };
        let marked = PhoneApp { icon_rev: Some("0a1b2c".into()), ..plain.clone() };
        let apps = PhoneApps { apps: vec![plain.clone(), marked] };
        let env = Envelope::new(types::MIRROR_APPS, &apps).unwrap();
        let back: PhoneApps = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, apps);
        let ciborium::Value::Map(fields) = ciborium::Value::serialized(&plain).unwrap() else {
            panic!("a map")
        };
        assert!(fields.iter().all(|(k, _)| k.as_text() != Some("icon_rev")));

        // A PC from before `icon_rev` reads the same answer.
        #[derive(Deserialize)]
        struct OlderApp {
            pkg: String,
        }
        #[derive(Deserialize)]
        struct OlderApps {
            apps: Vec<OlderApp>,
        }
        let older: OlderApps = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert!(older.apps.iter().all(|a| a.pkg == "com.example.chat"));
    }

    #[test]
    fn an_icon_rev_is_short_lowercase_hex() {
        let longest = "f".repeat(32);
        for rev in ["0", "0a1b2c", "deadbeef", longest.as_str()] {
            assert!(is_icon_rev(rev), "{rev}");
        }
        let too_long = "f".repeat(33);
        for rev in ["", too_long.as_str(), "DEADBEEF", "0g", "../", "a/b", "a\\b", "ab-cd", "ab ", "é"] {
            assert!(!is_icon_rev(rev), "{rev}");
        }
    }

    #[test]
    fn a_sharp_icon_is_a_small_png() {
        assert!(is_valid_hd_icon(&png(mirror::HD_ICON_PX, mirror::HD_ICON_PX)));
        assert!(is_valid_hd_icon(&png(1, 1)));
        for (width, height) in [(97, 96), (96, 97), (0, 0), (0, 96), (96, 0), (u32::MAX, u32::MAX)] {
            assert!(!is_valid_hd_icon(&png(width, height)), "{width}x{height}");
        }
        assert!(!is_valid_hd_icon(b""));
        assert!(!is_valid_hd_icon(&png(96, 96)[..20]), "cut off inside the header");
        assert!(!is_valid_hd_icon(&[0xff, 0xd8, 0xff, 0xe0]), "a JPEG");
        let mut corrupt = png(96, 96);
        corrupt[12] = b'X';
        assert!(!is_valid_hd_icon(&corrupt), "no IHDR");

        let mut padded = png(96, 96);
        padded.resize(mirror::MAX_HD_ICON_BYTES, 0);
        assert!(is_valid_hd_icon(&padded));
        padded.push(0);
        assert!(!is_valid_hd_icon(&padded));
    }

    #[test]
    fn a_full_batch_of_the_largest_icons_fits_in_a_frame() {
        // The longest package name there can be, and the largest of the rest.
        let pkg = format!("a.{}", "a".repeat(253));
        assert!(is_package_name(&pkg));
        let icon = PhoneAppIcon {
            pkg,
            user_id: Some(mirror::MAX_APP_USER),
            rev: Some("f".repeat(32)),
            png: Some(vec![0xff; mirror::MAX_HD_ICON_BYTES]),
        };
        let list = AppIconsList { icons: vec![icon; mirror::MAX_ICON_BATCH] };
        let env = Envelope::new(types::MIRROR_APP_ICONS_LIST, &list)
            .unwrap()
            .with_id(u64::MAX)
            .reply_to(Some(u64::MAX));
        let bytes = env.to_cbor();
        assert!(bytes.len() < crate::MAX_FRAME_LEN - 16 * 1024, "{}", bytes.len());
        assert!(crate::encode_frame(&bytes).is_ok());
    }
}
