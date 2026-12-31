// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;

    #[test]
    fn play_on_phone_messages_validate() {
        let offer = MediaWatch { player: "Chrome".into(), title: Some("A video".into()), file: None };
        assert!(offer.is_valid());
        assert!(!MediaWatch { player: String::new(), title: None, file: None }.is_valid());
        assert!(!MediaWatch { player: "p".repeat(257), title: None, file: None }.is_valid());
        assert!(!MediaWatch { player: "Chrome".into(), title: Some("t".repeat(257)), file: None }.is_valid());

        // A file offer: a plain name and a size; it goes over the wire as is.
        let file = WatchFile { name: "Holiday.mp4".into(), size: 1_000, position: 61_500 };
        let with_file = MediaWatch { player: "vlc.exe".into(), title: None, file: Some(file.clone()) };
        assert!(with_file.is_valid());
        let env = Envelope::new(types::MEDIA_WATCH, &with_file).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<MediaWatch>().unwrap(), with_file);
        for bad in [
            WatchFile { name: String::new(), ..file.clone() },
            WatchFile { name: "a/b.mp4".into(), ..file.clone() },
            WatchFile { name: "a\\b.mp4".into(), ..file.clone() },
            WatchFile { size: 0, ..file.clone() },
        ] {
            assert!(!MediaWatch { file: Some(bad.clone()), ..with_file.clone() }.is_valid(), "{bad:?}");
        }

        let screen = MirrorStart {
            max_size: 1280,
            fps: 30,
            bitrate: 4_000_000,
            audio: true,
            session: mirror::SCREEN,
            app: None,
            stay_awake: false,
            screen_off: false,
            watch: Some("Chrome".into()),
            sound_only: false,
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
        assert!(screen.is_valid());
        // The PC's webcam: its screen session, view only, nothing else asked.
        let camera = MirrorStart { audio: false, watch: None, camera: true, ..screen.clone() };
        assert!(camera.is_valid());
        let env = Envelope::new(types::MIRROR_START, &camera).unwrap();
        assert!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<MirrorStart>().unwrap().camera);
        let plain =
            Envelope::new(types::MIRROR_START, &MirrorStart { camera: false, ..camera.clone() }).unwrap();
        assert!(!plain.to_cbor().windows(6).any(|w| w == b"camera"), "left out unless asked");
        assert!(!MirrorStart { audio: true, ..camera.clone() }.is_valid(), "no sound with it");
        assert!(!MirrorStart { watch: Some("Chrome".into()), ..camera.clone() }.is_valid());
        assert!(!MirrorStart { window: Some("1".into()), ..camera.clone() }.is_valid());
        assert!(!MirrorStart { display: Some(1), ..camera.clone() }.is_valid());
        assert!(!MirrorStart { session: 3, ..camera.clone() }.is_valid());
        assert!(!MirrorStart { session: 3, app: Some("com.example.app".into()), ..camera }.is_valid());
        // Watching is of the PC's screen session only, never with an app.
        assert!(!MirrorStart { session: 3, ..screen.clone() }.is_valid());
        assert!(
            !MirrorStart { session: 3, app: Some("com.example.app".into()), ..screen.clone() }.is_valid()
        );
        assert!(!MirrorStart { app_user: Some(10), ..screen.clone() }.is_valid());
        assert!(
            !MirrorStart { notification_key: Some("0|com.example.app|1|null|1000".into()), ..screen.clone() }
                .is_valid()
        );
        assert!(!MirrorStart { watch: Some(String::new()), ..screen.clone() }.is_valid());
        // Older PCs and phones leave it out.
        let plain = MirrorStart { watch: None, ..screen };
        // A screen of the PC to view travels as `display`; older PCs ignore it.
        let on_second = MirrorStart { display: Some(1), ..plain.clone() };
        assert!(on_second.is_valid());
        let env = crate::Envelope::new(types::MIRROR_START, &on_second).unwrap();
        assert_eq!(env.body::<MirrorStart>().unwrap().display, Some(1));
        // Secondary/cloned Android user profiles require a valid app and non-zero user id.
        let cloned_app = MirrorStart {
            session: 2,
            app: Some("com.example.chat".into()),
            app_user: Some(999),
            ..plain.clone()
        };
        assert!(cloned_app.is_valid());
        assert!(
            !MirrorStart { app_user: Some(0), ..cloned_app.clone() }.is_valid(),
            "main user 0 travels as None"
        );
        assert!(
            !MirrorStart { app_user: Some(mirror::MAX_APP_USER + 1), ..cloned_app.clone() }.is_valid(),
            "user id out of range"
        );
        let env = crate::Envelope::new(types::MIRROR_START, &cloned_app).unwrap();
        assert_eq!(env.body::<MirrorStart>().unwrap().app_user, Some(999));

        // Notification deep-link key requires an app session and respects KEY_BYTES.
        let from_notif = MirrorStart {
            session: 2,
            app: Some("com.example.chat".into()),
            notification_key: Some("0|com.example.chat|42|null|1000".into()),
            ..plain.clone()
        };
        assert!(from_notif.is_valid());
        assert!(!MirrorStart { notification_key: Some(String::new()), ..from_notif.clone() }.is_valid());
        assert!(
            !MirrorStart {
                notification_key: Some("k".repeat(notify_limits::KEY_BYTES + 1)),
                ..from_notif.clone()
            }
            .is_valid()
        );
        let env = crate::Envelope::new(types::MIRROR_START, &from_notif).unwrap();
        assert_eq!(
            env.body::<MirrorStart>().unwrap().notification_key.as_deref(),
            Some("0|com.example.chat|42|null|1000")
        );
        // Older peers omitting notification_key deserialize cleanly to None.
        let legacy_cbor = ciborium::Value::Map(vec![
            (ciborium::Value::Text("max_size".into()), ciborium::Value::Integer(1280.into())),
            (ciborium::Value::Text("fps".into()), ciborium::Value::Integer(30.into())),
            (ciborium::Value::Text("bitrate".into()), ciborium::Value::Integer(4_000_000.into())),
            (ciborium::Value::Text("session".into()), ciborium::Value::Integer(2.into())),
            (ciborium::Value::Text("app".into()), ciborium::Value::Text("com.example.chat".into())),
        ]);
        let mut legacy_bytes = Vec::new();
        ciborium::into_writer(&legacy_cbor, &mut legacy_bytes).unwrap();
        let decoded: MirrorStart = ciborium::from_reader(legacy_bytes.as_slice()).unwrap();
        assert_eq!(decoded.notification_key, None);
        // Nor does one say to go on with what's open: the app starts anew.
        assert!(!decoded.continue_open);

        // Going on with what an app has open needs that app, and an older phone never sees it.
        let goes_on = MirrorStart { continue_open: true, ..cloned_app.clone() };
        assert!(goes_on.is_valid());
        assert!(!MirrorStart { continue_open: true, ..plain.clone() }.is_valid(), "only an app");

        // The phone's desktop: a window like an app's, of nobody's profile and with nothing to go on with.
        let desktop =
            MirrorStart { app: Some(mirror::DESKTOP_APP.into()), app_user: None, ..cloned_app.clone() };
        assert!(desktop.is_valid() && desktop.shows_desktop());
        assert!(!cloned_app.shows_desktop());
        assert!(!MirrorStart { app_user: Some(10), ..desktop.clone() }.is_valid());
        assert!(!MirrorStart { continue_open: true, ..desktop.clone() }.is_valid());
        assert!(!MirrorStart { notification_key: Some("k".into()), ..desktop.clone() }.is_valid());
        assert!(!MirrorStart { session: mirror::SCREEN, ..desktop }.is_valid());
        let env = crate::Envelope::new(types::MIRROR_START, &goes_on).unwrap();
        assert_eq!(env.body::<MirrorStart>().unwrap(), goes_on);
        assert!(decoded.is_valid());

        // The same for a window that's already open, which only an app window has.
        let open = MirrorOpenNotification { session: 2, key: "0|com.example.chat|42|null|1000".into() };
        assert!(open.is_valid());
        assert!(!MirrorOpenNotification { session: mirror::SCREEN, ..open.clone() }.is_valid());
        assert!(!MirrorOpenNotification { key: String::new(), ..open.clone() }.is_valid());
        assert!(
            !MirrorOpenNotification { key: "k".repeat(notify_limits::KEY_BYTES + 1), ..open.clone() }
                .is_valid()
        );
        let env = crate::Envelope::new(types::MIRROR_OPEN_NOTIFICATION, &open).unwrap();
        assert_eq!(env.body::<MirrorOpenNotification>().unwrap(), open);
        assert!(!format!("{open:?}").contains("example"), "the key stays out of logs");

        assert_eq!(app_key("com.example.chat", None), "com.example.chat");
        assert_eq!(app_key("com.example.chat", Some(0)), "com.example.chat");
        assert_eq!(app_key("com.example.chat", Some(999)), "com.example.chat.999");
        assert_eq!(parse_app_key("com.example.chat"), Some(("com.example.chat", None)));
        assert_eq!(parse_app_key("com.example.chat.999"), Some(("com.example.chat", Some(999))));
        assert_eq!(parse_app_key("com.example.chat.0"), None);
        assert_eq!(parse_app_key("com.example.chat.09"), None);
        assert_eq!(parse_app_key("not a package.999"), None);
        assert_eq!(parse_app_key("com.example.chat.100001"), None);

        let apps = PhoneApps {
            apps: vec![
                PhoneApp {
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
                },
                PhoneApp {
                    pkg: "com.example.chat".into(),
                    label: "Chat".into(),
                    icon: None,
                    icon_rev: None,
                    user_id: Some(10),
                    profile_kind: Some("work".into()),
                    off: false,
                    system: false,
                    removed: false,
                    no_launcher: false,
                },
                PhoneApp {
                    pkg: "com.example.chat".into(),
                    label: "Chat".into(),
                    icon: None,
                    icon_rev: None,
                    user_id: Some(999),
                    profile_kind: Some("clone".into()),
                    off: false,
                    system: false,
                    removed: false,
                    no_launcher: false,
                },
            ],
        };
        let env = crate::Envelope::new(types::MIRROR_APPS, &apps).unwrap();
        assert_eq!(env.body::<PhoneApps>().unwrap(), apps);

        let window = MirrorStart { window: Some("123:456:789".into()), audio: false, ..plain.clone() };
        assert!(window.is_valid());
        let env = Envelope::new(types::MIRROR_START, &window).unwrap();
        assert_eq!(env.body::<MirrorStart>().unwrap(), window);
        assert!(!MirrorStart { display: Some(1), ..window.clone() }.is_valid());
        assert!(!MirrorStart { audio: true, ..window.clone() }.is_valid());
        assert!(!MirrorStart { window: Some(String::new()), ..window }.is_valid());
        let many = MirrorDisplays {
            displays: (0..=mirror::MAX_DISPLAYS as u32)
                .map(|id| MirrorDisplay {
                    id,
                    width: 1920,
                    height: 1080,
                    primary: id == 0,
                    preview: Vec::new(),
                    number: None,
                    name: None,
                    is_virtual: None,
                })
                .collect(),
            ..Default::default()
        };
        assert!(!many.is_valid(), "at most MAX_DISPLAYS");
        let mut two = MirrorDisplays { displays: many.displays[..2].to_vec(), ..Default::default() };
        assert!(two.is_valid());
        two.displays[0].preview.resize(mirror::MAX_PREVIEW_BYTES + 1, 0);
        assert!(!two.is_valid(), "preview must fit the byte limit");
        two.displays[0].preview.clear();
        assert_eq!((two.displays[0].shown_number(0), two.displays[1].shown_number(1)), (1, 2));
        for (number, name, fits) in [
            (Some(4), Some("VDD by MTT".to_owned()), true),
            (Some(0), None, false),
            (Some(100), None, false),
            (None, Some(String::new()), false),
            (None, Some("two\nlines".to_owned()), false),
            (None, Some("x".repeat(MirrorDisplay::MAX_NAME + 1)), false),
        ] {
            let shown = MirrorDisplay { number, name, ..two.displays[1].clone() };
            assert!(!format!("{shown:?}").contains("VDD"), "a monitor's name stays out of the log");
            assert_eq!(shown.shown_number(1), number.unwrap_or(2));
            let list = MirrorDisplays { displays: vec![shown], ..Default::default() };
            assert_eq!(list.is_valid(), fits, "{number:?}");
        }
        // Lists between this version and the ones before, which know none of the three.
        #[derive(serde::Serialize, serde::Deserialize)]
        struct OlderList {
            displays: Vec<OlderDisplay>,
        }
        #[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
        struct OlderDisplay {
            id: u32,
            width: u32,
            height: u32,
            #[serde(default)]
            primary: bool,
        }
        let told = MirrorDisplay {
            number: Some(4),
            name: Some("VDD by MTT".into()),
            is_virtual: Some(true),
            ..two.displays[1].clone()
        };
        let list = MirrorDisplays { displays: vec![told], ..Default::default() };
        let env = crate::Envelope::new(types::MIRROR_DISPLAYS, &list).unwrap();
        assert_eq!(env.body::<MirrorDisplays>().unwrap(), list);
        let older = env.body::<OlderList>().unwrap();
        assert_eq!(older.displays, [OlderDisplay { id: 1, width: 1920, height: 1080, primary: false }]);
        let env = crate::Envelope::new(types::MIRROR_DISPLAYS, &older).unwrap();
        let from_older = env.body::<MirrorDisplays>().unwrap();
        assert!(from_older.is_valid());
        assert_eq!(
            from_older.displays,
            [two.displays[1].clone()],
            "it says neither number, name nor virtual"
        );
        // What it doesn't know isn't sent at all: the bytes are those of before.
        let plain_list = MirrorDisplays { displays: vec![two.displays[1].clone()], ..Default::default() };
        let mut bytes = Vec::new();
        ciborium::into_writer(&plain_list, &mut bytes).unwrap();
        for key in ["number", "name", "virtual"] {
            assert!(!bytes.windows(key.len()).any(|w| w == key.as_bytes()), "{key}");
        }
        let mut windows = MirrorWindows {
            windows: vec![MirrorWindow {
                id: "123:456:789".into(),
                title: "Test window".into(),
                preview: vec![0; mirror::MAX_PREVIEW_BYTES],
            }],
            ..Default::default()
        };
        assert!(windows.is_valid(), "window previews may reach the shared limit");
        windows.windows[0].preview.push(0);
        assert!(!windows.is_valid(), "window previews share the display limit");
        let mut bytes = Vec::new();
        ciborium::into_writer(&plain, &mut bytes).unwrap();
        let back: MirrorStart = ciborium::from_reader(bytes.as_slice()).unwrap();
        assert_eq!(back, plain);
    }
}
