// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

/// The control state of a phone that announces `caps`, as this PC works it out.
fn control_state(caps: &[&str], power: nectarlink_core::PowerLevel) -> Option<nectarlink_core::FeatureState> {
    use nectarlink_core::{
        ConnectionPath, DeviceId, DeviceKind, PowerLevel,
        features::{DeviceFacts, MatrixInputs, compute},
    };
    let phone = DeviceFacts {
        kind: DeviceKind::Phone,
        os: "android".into(),
        os_ver: "12".into(),
        caps: caps.iter().map(|c| (*c).to_owned()).collect(),
        power,
        bridge: Default::default(),
    };
    let pc = DeviceFacts {
        kind: DeviceKind::Desktop,
        os: "windows".into(),
        os_ver: "10.0.26200".into(),
        caps: ["mirror.view".to_owned()].into(),
        power: PowerLevel::NotApplicable,
        bridge: Default::default(),
    };
    let toggles = std::collections::HashMap::new();
    compute(
        DeviceId([3; 32]),
        MatrixInputs {
            local: &pc,
            peer: &phone,
            paths: &[ConnectionPath::Lan],
            toggles: &toggles,
            peer_allows: None,
        },
    )
    .state("mirroring.control")
}

#[test]
fn a_phone_that_cant_run_assist_is_view_only() {
    use super::input_blocked;
    use nectarlink_core::{INPUT_ASSIST_BLOCKED, MIRROR_CAPTURE, MIRROR_INPUT, OS_HARMONY, PowerLevel};
    // HarmonyOS 5 and later: no Notify phone, no wake touch.
    assert!(input_blocked(control_state(
        &[MIRROR_CAPTURE, OS_HARMONY, INPUT_ASSIST_BLOCKED],
        PowerLevel::Basic
    )));
    // HarmonyOS 4, and any other Android phone at Basic: asked as before.
    assert!(!input_blocked(control_state(&[MIRROR_CAPTURE, OS_HARMONY], PowerLevel::Basic)));
    assert!(!input_blocked(control_state(&[MIRROR_CAPTURE], PowerLevel::Basic)));
    // Taps that work anyway (Elevated) win.
    assert!(!input_blocked(control_state(
        &[MIRROR_CAPTURE, OS_HARMONY, INPUT_ASSIST_BLOCKED, MIRROR_INPUT],
        PowerLevel::Elevated
    )));
    // A phone app before 0.1.7 never says so, and a phone not heard from yet has no state.
    assert!(!input_blocked(None));
}

#[test]
fn a_phone_that_forgot_the_typing_hears_of_it_again() {
    use super::must_say_again;
    use nectarlink_core::{CapabilityMatrix, ConnectionPath, DeviceId, FeatureState, LinkState, NodeEvent};
    use std::sync::atomic::AtomicBool;
    let phone = DeviceId([5; 32]);
    let took = AtomicBool::new(true);
    let online = |device| NodeEvent::LinkChanged {
        device,
        link: LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 4 },
    };
    // Its app restarted and connected again, with no "offline" between.
    assert!(must_say_again(phone, &took, &online(phone), |_| true));
    // Only another path or round trip, or another phone.
    assert!(!must_say_again(phone, &took, &online(phone), |_| false));
    assert!(!must_say_again(phone, &took, &online(DeviceId([6; 32])), |_| true));
    let takes = |keys: bool| {
        let control = keys.then_some(("mirroring.control", FeatureState::Available));
        NodeEvent::Capabilities(CapabilityMatrix { device: phone, features: control.into_iter().collect() })
    };
    // Something else about it changed: it has known all along.
    assert!(!must_say_again(phone, &took, &takes(true), |_| true));
    // Restarted, it takes keys only once Assist or Elevated is back: once, then.
    assert!(!must_say_again(phone, &took, &takes(false), |_| true));
    assert!(must_say_again(phone, &took, &takes(true), |_| true));
    assert!(!must_say_again(phone, &took, &takes(true), |_| true));
}

#[test]
fn a_notification_for_an_open_app_window_opens_in_it() {
    use super::{Phase, Shown, Window, open_app_window};
    use nectarlink_core::DeviceId;
    let device = DeviceId([5; 32]);
    let chat = Window { device, session: 4 };
    let mut windows = std::collections::HashMap::from([(
        chat,
        Shown {
            phase: Phase::Asking,
            app: Some("Chat".into()),
            pkg: Some("com.example.chat".into()),
            restarting: false,
            pending_notification: None,
        },
    )]);
    let mut open = |key: &str, notification: Option<&str>| {
        open_app_window(&mut windows, &device, key, notification.map(str::to_owned))
    };
    // Another app, or another phone's: a window of its own.
    assert_eq!(open("com.example.mail", Some("m")), None);
    // From its icon: only the window it has.
    assert_eq!(open("com.example.chat", None), Some((chat, None)));
    // Still starting: kept for when it shows, the newest click winning.
    assert_eq!(open("com.example.chat", Some("a")), Some((chat, None)));
    assert_eq!(open("com.example.chat", Some("b")), Some((chat, None)));
    assert_eq!(windows[&chat].pending_notification.as_deref(), Some("b"));
    // Showing: sent at once.
    windows.get_mut(&chat).unwrap().phase = Phase::Showing;
    let mut open = |key: &str, notification: Option<&str>| {
        open_app_window(&mut windows, &device, key, notification.map(str::to_owned))
    };
    assert_eq!(open("com.example.chat", Some("c")), Some((chat, Some("c".into()))));
    // Ended: it opens again, with the notification in its start.
    windows.get_mut(&chat).unwrap().phase = Phase::Ended(None);
    assert_eq!(open_app_window(&mut windows, &device, "com.example.chat", Some("d".into())), None);
    assert_eq!(open_app_window(&mut windows, &DeviceId([6; 32]), "com.example.chat", None), None);
}

#[test]
fn a_phone_that_cannot_ask_for_its_screen_says_what_to_do() {
    use super::screen_problem;
    use nectarlink_core::Error;
    // What core makes of the phone's `INTERNAL: the phone couldn't ask`.
    let said = screen_problem(&Error::Protocol("INTERNAL: the phone couldn't ask".into()), "GT Pro");
    assert!(said.starts_with("GT Pro couldn't ask") && said.contains("notifications"), "{said}");
    assert!(!said.contains("INTERNAL"), "{said}");
    // Anything else has nothing to do with its notifications.
    assert!(!screen_problem(&Error::Timeout, "GT Pro").contains("notifications"));
}

#[test]
fn a_phones_end_reason_shows_as_one_plain_line() {
    use super::{END_REASON_CHARS, end_reason};
    assert_eq!(
        end_reason(
            "Starting: Intent { cmp=a/.B }
Error type 3
	Error: Activity class {a/.B} does not exist."
        ),
        "Starting: Intent { cmp=a/.B } Error type 3 Error: Activity class {a/.B} does not exist."
    );
    assert_eq!(end_reason("<b>bold</b>"), "bbold/b");
    let long = end_reason(&"é".repeat(400));
    assert_eq!(long.chars().count(), END_REASON_CHARS + 1);
    assert!(long.ends_with('…'));
}

/// Nobody answered on the phone: the app didn't fail to start, and the window
/// says what to do in this PC's language, not in the phone's.
#[test]
fn an_app_window_nobody_answered_for_says_what_to_do() {
    use super::{Window, on_event, state};
    use nectarlink_core::{DeviceId, MIRROR_NOTICE_ASKS_FIRST, NodeEvent};
    let (device, session) = (DeviceId([0xa7; 32]), 31);
    let window = Window { device, session };
    let ended = NodeEvent::MirrorEnded { device, session, reason: "Das Telefon fragt zuerst.".into() };
    let said = || state(|s| s.end_reasons.remove(&window)).unwrap();

    on_event(&NodeEvent::MirrorNotice { device, session, code: MIRROR_NOTICE_ASKS_FIRST.into() });
    on_event(&ended);
    let reason = said();
    assert!(reason.contains("Tap Allow") && !reason.contains("Telefon"), "{reason}");
    // Without the notice it's the phone's own reason.
    on_event(&ended);
    let reason = said();
    assert!(reason.contains("Telefon") && !reason.contains("Tap Allow"), "{reason}");
}

/// A phone's desktop that doesn't come up says which part didn't, in this PC's words.
#[test]
fn a_desktop_that_doesnt_come_up_says_why() {
    use super::{Phase, Shown, Window, on_event, state};
    use nectarlink_core::{DeviceId, MIRROR_DESKTOP_APP, NodeEvent};
    let (device, session) = (DeviceId([0xa8; 32]), 32);
    let window = Window { device, session };
    let shown = Shown {
        phase: Phase::Asking,
        app: Some("Desktop".into()),
        pkg: Some(MIRROR_DESKTOP_APP.into()),
        restarting: false,
        pending_notification: None,
    };
    state(|s| s.windows.insert(window, shown));
    let said = |reason: &str| {
        on_event(&NodeEvent::MirrorEnded { device, session, reason: reason.into() });
        state(|s| s.end_reasons.remove(&window)).unwrap()
    };
    // The words the phone sends (`DesktopMode.kt`).
    let codes =
        ["desktop_no_windows", "desktop_no_home", "desktop_no_display", "desktop_locked", "desktop_closed"];
    let texts: std::collections::HashSet<String> = codes.iter().map(|code| said(code)).collect();
    assert_eq!(texts.len(), codes.len(), "each its own: {texts:?}");
    assert!(texts.iter().all(|text| !text.contains("desktop_")), "{texts:?}");
    // One from a newer phone.
    assert!(said("desktop_other").contains("didn't open"));
    // One that doesn't come back after a lost connection takes its apps with it.
    let gone = |desktop| super::connection_gone(desktop, "Pixel");
    assert!(gone(true).starts_with(&gone(false)) && gone(true).ends_with(&said("desktop_closed")));
    assert!(!gone(false).contains("desktop"));
    state(|s| s.windows.remove(&window));
}

/// The phone's stop and its stream each tell of the end, and only the stop says why.
#[test]
fn a_window_that_ended_keeps_the_reason_when_its_end_is_told_again() {
    use super::{Phase, Shown, Window, state};
    use nectarlink_core::DeviceId;
    let window = Window { device: DeviceId([0xa9; 32]), session: 33 };
    assert!(!state(|s| s.ends(&window, true)), "closed here");
    let shown = |phase| Shown {
        phase,
        app: Some("Maps".into()),
        pkg: Some("maps".into()),
        restarting: false,
        pending_notification: None,
    };
    for open in [Phase::Asking, Phase::Showing] {
        state(|s| s.windows.insert(window, shown(open)));
        assert!(state(|s| s.ends(&window, true)) && state(|s| s.ends(&window, false)));
    }
    state(|s| s.windows.insert(window, shown(Phase::Ended(Some("The phone is locked.".into())))));
    assert!(!state(|s| s.ends(&window, false)));
    // The stream's end was quicker than the stop.
    state(|s| s.windows.insert(window, shown(Phase::Ended(None))));
    assert!(state(|s| s.ends(&window, true)));
    state(|s| s.windows.remove(&window));
}

/// The cable was pulled and Elevated can't start without it: that's why the
/// window ended, not the app. (#1877)
#[test]
fn an_app_window_that_ended_with_elevated_says_so() {
    use super::ended_with_elevated;
    use nectarlink_core::{FeatureState, MIRROR_SCREEN};
    let gone = Some(FeatureState::Locked {
        upgrade: nectarlink_core::features::Upgrade {
            action: nectarlink_core::features::UpgradeAction::RaisePower(
                nectarlink_core::PowerLevel::Elevated,
            ),
            effort: nectarlink_core::features::Effort::Minutes(1),
        },
    });
    assert!(ended_with_elevated(3, true, gone));
    // The app was closed, or the phone is no longer known.
    assert!(!ended_with_elevated(3, true, Some(FeatureState::Available)));
    assert!(!ended_with_elevated(3, true, None));
    // It never opened, or it's the phone's screen, which goes without Elevated.
    assert!(!ended_with_elevated(3, false, gone));
    assert!(!ended_with_elevated(MIRROR_SCREEN, true, gone));
}

#[test]
fn only_controllers_count_as_gamepads() {
    use super::{BTN_GAMEPAD, has_key};
    // An Xbox controller, as a 64-bit kernel lists its keys.
    assert!(has_key("7cdb000000000000 0 0 0 0", BTN_GAMEPAD, 64));
    // The same on a 32-bit kernel.
    assert!(has_key("7cdb0000 0 0 0 0 0 0 0 0 0", BTN_GAMEPAD, 32));
    // A laptop's accelerometer has no keys at all (#332).
    assert!(!has_key("0", BTN_GAMEPAD, 64));
    assert!(!has_key("", BTN_GAMEPAD, 64));
    // A flight stick has BTN_TRIGGER and friends (0x120..), not BTN_SOUTH.
    assert!(!has_key("ffff00000000 0 0 0 0", BTN_GAMEPAD, 64));
    assert!(!has_key("not hex 0 0 0 0", BTN_GAMEPAD, 64));
}

#[test]
fn decoder_resumes_at_a_fresh_keyframe_after_a_gap() {
    let mut gate = super::DecodeGate::new();
    assert_eq!(gate.packet(0, false), (false, false));
    assert_eq!(gate.packet(1, true), (true, false));
    assert_eq!(gate.packet(2, false), (true, false));
    // Packet 3 was dropped while the queue was full. A previously
    // decoded keyframe must not make packet 4 look safe to decode.
    assert_eq!(gate.packet(4, false), (false, true));
    assert_eq!(gate.packet(5, false), (false, false));
    assert_eq!(gate.packet(6, true), (true, false));
    assert_eq!(gate.packet(7, false), (true, false));
}

#[test]
fn decoder_keeps_contiguous_packets_without_converting_every_picture() {
    let mut gate = super::DecodeGate::new();
    let fresh = std::time::Duration::ZERO;
    for (sequence, keyframe) in [(0, true), (1, false), (2, true), (3, false)] {
        assert_eq!(gate.packet(sequence, keyframe), (true, false));
        assert!(!super::should_show_frame(1, fresh));
    }
    // Once caught up, a dependent frame is still usable without a new IDR.
    assert_eq!(gate.packet(4, false), (true, false));
    assert!(super::should_show_frame(0, fresh));
    gate.reset();
    assert_eq!(gate.packet(5, false), (false, false));
    assert_eq!(gate.packet(6, true), (true, false));
}

#[test]
fn frame_presentation_skips_backlog_but_keeps_updating_under_load() {
    use std::time::Duration;
    let fresh = Duration::ZERO;
    // The queue may end with an old frame and then no more updates.
    assert!(super::should_show_frame(0, fresh));
    assert!(!super::should_show_frame(1, fresh));
    assert!(!super::should_show_frame(8, super::SHOW_AT_LEAST_EVERY - Duration::from_nanos(1)));
    assert!(super::should_show_frame(8, super::SHOW_AT_LEAST_EVERY));
}

#[test]
fn decoder_accepts_a_keyframe_at_the_gap_and_wrapping_sequences() {
    let mut gate = super::DecodeGate::new();
    assert_eq!(gate.packet(2, true), (true, false));
    assert_eq!(gate.packet(4, true), (true, true));
    assert_eq!(gate.packet(5, false), (true, false));
    gate.reset();
    assert_eq!(gate.packet(usize::MAX, true), (true, false));
    assert_eq!(gate.packet(0, false), (true, false));
}

use super::{
    App, GamepadState, LEFT_THUMB_DEADZONE, RIGHT_THUMB_DEADZONE, TRIGGER_THRESHOLD, apk_paths,
    dropped_paths, listed_apps, merge_recent_apps, normalize_gamepad_state, save_app_icons, save_apps,
    saved_apps, saved_apps_path, saved_label, sort_apps, told_apart,
};

#[test]
fn recent_apps_combines_saved_and_notification_packages_without_duplicates() {
    let saved = vec!["com.android.settings".to_owned(), "org.telegram.messenger".to_owned()];
    let active = vec![
        "org.telegram.messenger".to_owned(),
        "com.google.android.apps.messaging".to_owned(),
        String::new(),
    ];
    let history = vec!["com.google.android.apps.messaging".to_owned(), "com.spotify.music".to_owned()];
    assert_eq!(
        merge_recent_apps(&saved, active, history),
        vec![
            "com.android.settings".to_owned(),
            "org.telegram.messenger".to_owned(),
            "com.google.android.apps.messaging".to_owned(),
            "com.spotify.music".to_owned(),
        ]
    );
}

#[test]
fn gamepad_deadzone_filters_idle_noise_and_converts_to_mirror_input() {
    let idle = normalize_gamepad_state(GamepadState {
        buttons: 0,
        lx: LEFT_THUMB_DEADZONE - 10,
        ly: -LEFT_THUMB_DEADZONE,
        rx: RIGHT_THUMB_DEADZONE,
        ry: -(RIGHT_THUMB_DEADZONE - 1),
        lt: TRIGGER_THRESHOLD,
        rt: 5,
    });
    assert_eq!(idle, GamepadState::default());

    let active = normalize_gamepad_state(GamepadState {
        buttons: 0x1001, // A + DPadUp
        lx: 16_000,
        ly: -24_000,
        rx: -12_000,
        ry: 30_000,
        lt: 128,
        rt: 255,
    });
    assert_eq!(
        active.to_mirror_input(),
        nectarlink_core::MirrorInput::Gamepad {
            buttons: 0x1001,
            lx: 16_000,
            ly: -24_000,
            rx: -12_000,
            ry: 30_000,
            lt: 128,
            rt: 255,
        }
    );
}

#[test]
fn mirror_drop_accepts_multiple_existing_file_urls() {
    use cxx_qt_lib::{QList, QString, QStringList, QUrl};

    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("a file #1.txt");
    let second = dir.path().join("second.txt");
    std::fs::write(&first, b"hello").unwrap();
    std::fs::write(&second, b"world").unwrap();
    let file_url =
        |path: &std::path::Path| QUrl::from_local_file(&QString::from(path.to_str().unwrap())).to_qstring();
    let mut urls = QList::<QString>::default();
    urls.append(file_url(&first));
    urls.append(QString::from("https://example.com/photo.jpg"));
    urls.append(QString::from(first.to_str().unwrap()));
    urls.append(file_url(&dir.path().join("missing.txt")));
    urls.append(file_url(&second));

    let urls = QStringList::from(&urls);
    assert_eq!(dropped_paths(&urls), [first, second]);
}

#[test]
fn only_apps_go_to_the_phones_installer() {
    use cxx_qt_lib::{QList, QString, QStringList, QUrl};

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("Some App 2.1.apk");
    let shouty = dir.path().join("OTHER.APK");
    let photo = dir.path().join("photo.jpg");
    let folder = dir.path().join("folder.apk");
    std::fs::write(&app, b"PK").unwrap();
    std::fs::write(&shouty, b"PK").unwrap();
    std::fs::write(&photo, b"jpg").unwrap();
    std::fs::create_dir(&folder).unwrap();
    let file_url =
        |path: &std::path::Path| QUrl::from_local_file(&QString::from(path.to_str().unwrap())).to_qstring();
    let mut urls = QList::<QString>::default();
    for path in [&photo, &app, &folder, &shouty] {
        urls.append(file_url(path));
    }
    urls.append(file_url(&dir.path().join("missing.apk")));
    assert_eq!(apk_paths(&QStringList::from(&urls)), [app, shouty]);

    let mut only_photo = QList::<QString>::default();
    only_photo.append(file_url(&photo));
    assert!(apk_paths(&QStringList::from(&only_photo)).is_empty());
}

/// A clone the phone named or numbered isn't called "(Clone)" on top (#1513).
#[test]
fn a_clone_with_a_name_of_its_own_is_told_apart() {
    let app = |pkg: &str, label: &str, user_id: Option<u32>| App {
        pkg: pkg.into(),
        label: label.into(),
        icon: None,
        icon_rev: None,
        user_id,
        profile_kind: user_id.map(|_| "clone".into()),
        off: false,
    };
    let apps = [
        app("com.chat", "Chat", None),
        app("com.chat", "Chat", Some(10)),
        app("com.chat", "Chat (Clone 3)", Some(11)),
        app("com.only", "Only", Some(10)),
    ];
    let apart: Vec<bool> = apps.iter().map(|a| told_apart(a, &apps)).collect();
    assert_eq!(apart, [false, false, true, false]);
}

#[test]
fn a_phones_apps_sort_by_name_with_chinese_names_by_pinyin() {
    let app = |label: &str, user_id: Option<u32>| App {
        pkg: format!("org.example.{}", label.len()),
        label: label.into(),
        icon: None,
        icon_rev: None,
        user_id,
        profile_kind: None,
        off: false,
    };
    // In the phone's code point order.
    let mut apps = vec![
        app("2048", None),
        app("Alipay", None),
        app("Chrome", None),
        app("微信", Some(999)),
        app("微信", None),
        app("抖音", None),
        app("支付宝", None),
        app("百度", None),
    ];
    sort_apps(&mut apps);
    let order: Vec<(&str, Option<u32>)> = apps.iter().map(|a| (a.label.as_str(), a.user_id)).collect();
    assert_eq!(
        order,
        [
            ("2048", None),
            ("Alipay", None),
            ("百度", None),
            ("Chrome", None),
            ("抖音", None),
            ("微信", None),
            ("微信", Some(999)),
            ("支付宝", None),
        ]
    );
}

#[test]
fn a_phones_full_list_keeps_its_marks_and_borrows_the_usual_icons() {
    let dir = tempfile::tempdir().unwrap();
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x08\0\0\0\x08icon";
    let icon = crate::icons::save(dir.path(), "org.example.maps", png).unwrap();
    let app = |pkg: &str, label: &str| nectarlink_core::PhoneApp {
        pkg: pkg.into(),
        label: label.into(),
        icon: None,
        icon_rev: None,
        user_id: None,
        profile_kind: None,
        off: false,
        system: false,
        removed: false,
        no_launcher: false,
    };
    let listed = listed_apps(
        dir.path(),
        vec![
            app("org.example.maps", "Maps"),
            nectarlink_core::PhoneApp {
                system: true,
                removed: true,
                off: true,
                ..app("org.example.bloat", "Bloat")
            },
            nectarlink_core::PhoneApp { system: true, no_launcher: true, ..app("org.example.carrier", " ") },
            // Another profile's, or not a package: not on this list.
            nectarlink_core::PhoneApp { user_id: Some(10), ..app("org.example.mail", "Mail") },
            app("not a package", "Odd"),
        ],
    );
    let seen: Vec<_> = listed
        .iter()
        .map(|a| (a.app.label.as_str(), a.app.off, a.system, a.removed, a.no_launcher))
        .collect();
    assert_eq!(
        seen,
        [
            ("Bloat", false, true, true, false),
            ("Maps", false, false, false, false),
            // No name: its package says which it is.
            ("org.example.carrier", false, true, false, true),
        ]
    );
    assert_eq!(listed[1].app.icon, Some(icon));
    assert!(listed[0].app.icon.is_none());
}

#[test]
fn a_phones_apps_are_kept_for_the_next_run_with_their_icons() {
    let dir = tempfile::tempdir().unwrap();
    let phone = nectarlink_core::DeviceId([0x22; 32]);
    assert!(saved_apps(dir.path(), &phone).is_none(), "nothing saved yet");

    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x08\0\0\0\x08icon";
    let icon = crate::icons::save(dir.path(), "org.example.maps", png).unwrap();
    let clone_png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x08\0\0\0\x08twin";
    let clone_icon = crate::icons::save(dir.path(), "org.example.maps.999", clone_png).unwrap();
    let apps = vec![
        App {
            pkg: "org.example.maps".into(),
            label: "Maps".into(),
            icon: Some(icon.clone()),
            icon_rev: Some("0a1b2c3d4e5f6789".into()),
            user_id: None,
            profile_kind: None,
            off: false,
        },
        App {
            pkg: "org.example.maps".into(),
            label: "Maps".into(),
            icon: Some(clone_icon.clone()),
            icon_rev: Some("ff".into()),
            user_id: Some(999),
            profile_kind: Some("clone".into()),
            off: false,
        },
        App {
            pkg: "org.example.notes".into(),
            label: "Notes".into(),
            icon: None,
            icon_rev: None,
            user_id: None,
            profile_kind: None,
            off: false,
        },
    ];
    // A turned-off app shows while the list is on screen, and is never saved (#762).
    let radio = App {
        pkg: "org.example.radio".into(),
        label: "Radio".into(),
        icon: None,
        icon_rev: None,
        user_id: None,
        profile_kind: None,
        off: true,
    };
    save_apps(dir.path(), &phone, &[apps.clone(), vec![radio]].concat());
    assert_eq!(saved_apps(dir.path(), &phone), Some(apps));
    assert_eq!(saved_label(dir.path(), &phone, "org.example.maps.999").as_deref(), Some("Maps"));

    // Another phone has its own list; a damaged file is no list.
    assert!(saved_apps(dir.path(), &nectarlink_core::DeviceId([0x33; 32])).is_none());
    std::fs::write(saved_apps_path(dir.path(), &phone), b"{not json").unwrap();
    assert!(saved_apps(dir.path(), &phone).is_none());
}

#[test]
fn a_saved_apps_icon_revision_is_read_back_only_if_it_is_one() {
    let dir = tempfile::tempdir().unwrap();
    let phone = nectarlink_core::DeviceId([0x44; 32]);
    let path = saved_apps_path(dir.path(), &phone);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    // A list saved before revisions, one with a good one, and damaged ones.
    let saved = serde_json::json!([
        { "pkg": "org.example.old", "label": "Old" },
        { "pkg": "org.example.good", "label": "Good", "icon_rev": "00ff" },
        { "pkg": "org.example.path", "label": "Path", "icon_rev": "../00" },
        { "pkg": "org.example.upper", "label": "Upper", "icon_rev": "00FF" },
        { "pkg": "org.example.empty", "label": "Empty", "icon_rev": "" },
    ]);
    std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let apps = saved_apps(dir.path(), &phone).unwrap();
    let revs: Vec<Option<&str>> = apps.iter().map(|a| a.icon_rev.as_deref()).collect();
    assert_eq!(revs, [None, Some("00ff"), None, None, None]);

    save_apps(dir.path(), &phone, &apps);
    assert_eq!(saved_apps(dir.path(), &phone), Some(apps));
    let written = std::fs::read_to_string(&path).unwrap();
    assert_eq!(written.matches("icon_rev").count(), 1, "left out where there is none");
}

#[test]
fn only_an_icon_that_says_its_revision_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let phone = nectarlink_core::DeviceId([0x55; 32]);
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x60\0\0\0\x60".to_vec();
    let icon = |pkg: &str, user_id, rev: Option<&str>, png: Option<&Vec<u8>>| nectarlink_core::PhoneAppIcon {
        pkg: pkg.into(),
        user_id,
        rev: rev.map(str::to_owned),
        png: png.cloned(),
    };
    let saved = save_app_icons(
        dir.path(),
        &phone,
        vec![
            icon("org.example.maps", Some(999), Some("0a"), Some(&png)),
            icon("org.example.norev", None, None, Some(&png)),
            icon("org.example.blank", None, None, None),
            icon("org.example.nopng", None, Some("0a"), None),
        ],
    );
    let path = crate::app_icons::file_path(dir.path(), &phone.to_string(), "org.example.maps.999", "0a");
    assert_eq!(saved, [("org.example.maps.999".to_owned(), "0a".to_owned(), path.clone().unwrap())]);
    assert_eq!(std::fs::read(path.unwrap()).unwrap(), png);
}

#[cfg(target_os = "linux")]
#[test]
fn linux_js_event_updates_buttons_and_axes() {
    use super::{JsEvent, apply_js_event};

    let mut state = GamepadState::default();
    // Press A (0 = 0x1000) and RB (5 = 0x0200), plus init flag (0x80) on Menu (7 = 0x0010).
    apply_js_event(&mut state, JsEvent { time: 1, value: 1, type_: 0x01, number: 0 });
    apply_js_event(&mut state, JsEvent { time: 2, value: 1, type_: 0x01, number: 5 });
    apply_js_event(&mut state, JsEvent { time: 3, value: 1, type_: 0x81, number: 7 });
    assert_eq!(state.buttons, 0x1000 | 0x0200 | 0x0010);

    // Release RB.
    apply_js_event(&mut state, JsEvent { time: 4, value: 0, type_: 0x01, number: 5 });
    assert_eq!(state.buttons, 0x1000 | 0x0010);

    // Move LX (0), LY inverted (1), LT (2), RX (3), RY inverted (4), RT (5), DPad X/Y (6/7).
    apply_js_event(&mut state, JsEvent { time: 5, value: 20_000, type_: 0x02, number: 0 });
    apply_js_event(&mut state, JsEvent { time: 6, value: -18_000, type_: 0x02, number: 1 });
    apply_js_event(&mut state, JsEvent { time: 7, value: 32_767, type_: 0x02, number: 2 });
    apply_js_event(&mut state, JsEvent { time: 8, value: -15_000, type_: 0x02, number: 3 });
    apply_js_event(&mut state, JsEvent { time: 9, value: 22_000, type_: 0x02, number: 4 });
    apply_js_event(&mut state, JsEvent { time: 10, value: 0, type_: 0x02, number: 5 });
    apply_js_event(&mut state, JsEvent { time: 11, value: -32_767, type_: 0x02, number: 6 }); // DPad Left
    apply_js_event(&mut state, JsEvent { time: 12, value: -32_767, type_: 0x02, number: 7 }); // DPad Up

    let normalized = normalize_gamepad_state(state);
    assert_eq!(normalized.buttons, 0x1000 | 0x0010 | 0x0004 | 0x0001);
    assert_eq!(normalized.lx, 20_000);
    assert_eq!(normalized.ly, 18_000);
    assert_eq!(normalized.rx, -15_000);
    assert_eq!(normalized.ry, -22_000);
    assert_eq!(normalized.lt, 255);
    assert_eq!(normalized.rt, 127);
}

#[test]
fn an_idle_decoder_ends_when_the_app_quits() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::sync_channel,
    };
    use std::time::{Duration, Instant};
    let (queue, items) = sync_channel::<super::Item>(4);
    let stopping = Arc::new(AtomicBool::new(false));
    let flag = stopping.clone();
    // Waits for packets that never come, as a phone with a still screen sends none.
    let thread = std::thread::spawn(move || {
        let mut seen = 0;
        while super::next_item(&items, &flag).is_some() {
            seen += 1;
        }
        seen
    });
    queue.send(super::Item::Ended).unwrap();
    std::thread::sleep(Duration::from_millis(250));
    assert!(!thread.is_finished(), "it ended before the app quit");
    stopping.store(true, Ordering::Release);
    let started = Instant::now();
    // It checks every STOP_CHECK (100 ms). The limit is generous so a busy CI
    // runner can't fail it; a decoder that ignores the flag would hang past it.
    while !thread.is_finished() && started.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let took = started.elapsed();
    assert!(thread.is_finished(), "it kept waiting after the app quit");
    assert_eq!(thread.join().unwrap(), 1);
    assert!(took < Duration::from_secs(5), "it took {took:?} to notice the app quit");
    drop(queue);
}

#[test]
fn a_closed_stream_ends_the_decoder_without_quitting() {
    let (queue, items) = std::sync::mpsc::sync_channel::<super::Item>(1);
    drop(queue);
    assert!(super::next_item(&items, &std::sync::atomic::AtomicBool::new(false)).is_none());
}

#[test]
fn quitting_waits_for_finished_decoders_but_not_forever() {
    use std::time::{Duration, Instant};
    let quick = std::thread::spawn(|| std::thread::sleep(Duration::from_millis(50)));
    let (release, stuck_rx) = std::sync::mpsc::channel::<()>();
    let stuck = std::thread::spawn(move || {
        let _ = stuck_rx.recv();
    });
    let started = Instant::now();
    assert_eq!(super::join_by(vec![quick, stuck], Instant::now() + Duration::from_millis(300)), 1);
    assert!(started.elapsed() < Duration::from_secs(2));
    release.send(()).unwrap();
}

#[test]
fn only_the_last_queued_picture_waits_for_the_window() {
    assert_eq!(super::publish_wait_ms(0), 8);
    assert_eq!(super::publish_wait_ms(1), 0);
    assert_eq!(super::publish_wait_ms(5), 0);
}

#[test]
fn a_phone_paired_again_keeps_what_was_chosen_for_its_windows() {
    use super::state::SavedWindows;
    let [old, new, other] = [1, 2, 3].map(|n| nectarlink_core::DeviceId([n; 32]));
    let place = |x| super::WindowGeometry { x, y: 0, width: 400, height: 800 };
    let monitor = super::SavedMonitor { screen: "Dell".into(), width: 1920, height: 1080, theirs: None };
    let app = |device| format!("{device}/com.example.maps");
    // Every field, with nothing from a default: a new one has to be filled here.
    let mut saved = SavedWindows {
        geometry: [(app(old), place(10)), (app(other), place(30))].into(),
        recent: [(old.to_string(), vec!["com.example.maps".into()])].into(),
        fixed: [app(old)].into(),
        zoom: [(app(old), 120)].into(),
        fixed_zoom: [(app(old), 90)].into(),
        dark: [format!("{old}/{}", super::SCREEN_GEOMETRY)].into(),
        continues: [app(old)].into(),
        monitors: [(old.to_string(), monitor)].into(),
        copy_hints: [old.to_string()].into(),
        last_screen: Some(old.to_string()),
    };
    assert!(saved.move_device(&old, &new));
    let json = serde_json::to_string(&saved).unwrap();
    assert!(!json.contains(&old.to_string()), "nothing is left under the old one: {json}");
    assert!(saved.continues.contains(&app(new)) && saved.fixed.contains(&app(new)));
    assert_eq!((saved.zoom[&app(new)], saved.fixed_zoom[&app(new)]), (120, 90));
    assert_eq!((saved.geometry[&app(new)].x, saved.geometry[&app(other)].x), (10, 30));
    assert_eq!(saved.last_screen, Some(new.to_string()));
    assert!(!saved.move_device(&old, &new), "once");

    // Moved in the meantime: that stays.
    saved.geometry.insert(app(old), place(50));
    assert!(saved.move_device(&old, &new));
    assert_eq!(saved.geometry[&app(new)].x, 10);
}

#[test]
fn an_unpaired_phones_windows_are_forgotten() {
    use super::state::SavedWindows;
    let [gone, kept] = [1, 2].map(|n| nectarlink_core::DeviceId([n; 32]));
    let geometry = super::WindowGeometry { x: 0, y: 0, width: 400, height: 800 };
    let mut saved = SavedWindows::default();
    for device in [gone, kept] {
        let app = format!("{device}/com.example.bank");
        saved.recent.insert(device.to_string(), vec!["com.example.bank".into()]);
        saved.geometry.insert(app.clone(), geometry);
        saved.zoom.insert(app.clone(), 120);
        saved.fixed_zoom.insert(app.clone(), 90);
        saved.fixed.insert(app.clone());
        saved.dark.insert(app.clone());
        saved.continues.insert(app);
        let monitor = super::SavedMonitor { screen: "Dell".into(), width: 1920, height: 1080, theirs: None };
        saved.monitors.insert(device.to_string(), monitor);
        saved.copy_hints.insert(device.to_string());
    }
    saved.last_screen = Some(gone.to_string());
    assert!(saved.forget(&gone));
    let json = serde_json::to_string(&saved).unwrap();
    assert!(!json.contains(&gone.to_string()), "{json}");
    assert!(json.contains(&kept.to_string()));
    assert_eq!((saved.recent.len(), saved.geometry.len(), saved.zoom.len()), (1, 1, 1));
    assert!(!saved.forget(&gone), "nothing left of it");
}

/// Windows start apps anew unless that was chosen, and a file from before it still loads.
#[test]
fn going_on_with_whats_open_is_off_until_chosen() {
    use super::state::SavedWindows;
    let mut saved: SavedWindows = serde_json::from_str(r#"{"dark": ["phone/com.example.chat"]}"#).unwrap();
    assert!(saved.continues.is_empty());
    assert!(!serde_json::to_string(&saved).unwrap().contains("continues"));
    saved.continues.insert("phone/com.example.chat".into());
    let again: SavedWindows = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
    assert!(again.continues.contains("phone/com.example.chat"));
}

/// Turning Flex mode off is what makes taps land right in a game that goes by the
/// phone's own density: a zoom from before moved them again (#1535).
#[test]
fn a_zoom_chosen_in_flex_mode_stays_there() {
    use super::state::SavedWindows;
    let game = "phone/com.example.game";
    // As saved by a version with one zoom for both.
    let mut saved: SavedWindows =
        serde_json::from_str(r#"{"zoom": {"phone/com.example.game": 130}}"#).unwrap();
    assert_eq!(saved.zoom_of(game), 130);
    saved.fixed.insert(game.into());
    assert_eq!(saved.zoom_of(game), 100, "the phone's own density");

    saved.set_zoom(game.into(), 90);
    assert_eq!(saved.zoom_of(game), 90, "one chosen here is kept");
    saved.fixed.remove(game);
    assert_eq!(saved.zoom_of(game), 130, "and Flex mode still has its own");
    saved.set_zoom(game.into(), 100);
    assert!(saved.zoom.is_empty() && saved.fixed_zoom.len() == 1);
}

#[test]
fn a_gpu_that_failed_once_is_tried_again() {
    use super::GpuOff;
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let mut off = GpuOff::Until(now + Duration::from_secs(10));
    assert!(!off.again(now));
    assert!(off.is_off());
    assert!(off.again(now + Duration::from_secs(10)), "from scratch, once");
    assert!(!off.is_off());
    assert!(!off.again(now + Duration::from_secs(11)));
    let mut never = GpuOff::ForGood;
    assert!(!never.again(now + Duration::from_secs(3600)));
    assert!(never.is_off());
}

#[test]
fn a_controller_lets_go_in_the_window_it_leaves() {
    use super::{GamepadState, PadLine, Window};
    let device = nectarlink_core::DeviceId([9; 32]);
    let [a, b] = [0, 3].map(|session| Window { device, session });
    let (free, held) = (GamepadState::default(), GamepadState { lx: 20_000, ..GamepadState::default() });
    let mut line = PadLine::default();
    assert!(line.step(Some(a), free).is_empty());
    assert_eq!(line.step(Some(a), held), [(a, held)]);
    assert!(line.step(Some(a), held).is_empty(), "told once");
    // Another mirror window comes to the front with the stick still held.
    assert_eq!(line.step(Some(b), held), [(a, free), (b, held)]);
    // A game comes to the front: nothing for the phone any more.
    assert_eq!(line.step(None, held), [(b, free)]);
    assert!(line.step(None, held).is_empty());
}

#[test]
fn packets_the_decoder_refuses_are_counted_until_the_next_log() {
    // A picture frozen on undecodable packets logged nothing before (#1113).
    let window = super::Window { device: nectarlink_core::DeviceId([4; 32]), session: 3 };
    let mut stats = super::Stats::new();
    stats.failed(window);
    stats.failed(window);
    assert_eq!((stats.failed, stats.shown, stats.skipped), (2, 0, 0));
    // A stretch later, the next one is logged and the count starts over.
    stats.since = std::time::Instant::now().checked_sub(super::STATS_EVERY).expect("ten seconds of uptime");
    stats.failed(window);
    assert_eq!(stats.failed, 0);
}

#[test]
fn the_phone_is_asked_at_most_every_30_seconds() {
    use std::time::{Duration, Instant};
    let device = super::DeviceId([7; 32]);
    let other = super::DeviceId([8; 32]);
    let t0 = Instant::now();
    assert!(super::control_ask_due(device, t0));
    assert!(!super::control_ask_due(device, t0 + Duration::from_secs(1)), "a second click asks nothing");
    assert!(super::control_ask_due(other, t0 + Duration::from_secs(1)), "each phone has its own wait");
    assert!(super::control_ask_due(device, t0 + super::CONTROL_ASK_EVERY));
}

#[test]
fn notify_phone_ask_target_is_a_valid_perm_ask() {
    let ask = nectarlink_protocol::messages::PermAsk { what: super::CONTROL_ASK_WHAT.into() };
    assert!(ask.is_valid());
    assert_eq!(super::CONTROL_ASK_WHAT, "power");
}

#[test]
fn app_cache_bumps_version_on_every_state_icon_profile_error_and_remove_transition() {
    let phone = super::DeviceId([9; 32]);
    let other = super::DeviceId([8; 32]);
    let mut cache = super::AppCache::<super::Apps>::default();
    assert_eq!(cache.version(), 0);

    // Loading transition bumps version.
    cache.insert(phone, super::Apps::Loading);
    assert_eq!(cache.version(), 1);

    // Ready list with app bumps version.
    let mut app = super::App {
        pkg: "com.chat".into(),
        label: "Chat".into(),
        icon: None,
        icon_rev: None,
        user_id: None,
        profile_kind: None,
        off: false,
    };
    cache.insert(phone, super::Apps::Ready(vec![app.clone()]));
    assert_eq!(cache.version(), 2);

    // Icon or profile transition bumps version.
    app.icon = Some(std::path::PathBuf::from("chat.png"));
    app.user_id = Some(10);
    app.profile_kind = Some("work".into());
    cache.insert(phone, super::Apps::Ready(vec![app]));
    assert_eq!(cache.version(), 3);

    // Error transition bumps version.
    cache.insert(phone, super::Apps::Failed("offline".into()));
    assert_eq!(cache.version(), 4);

    // Removing an absent device leaves version unchanged; removing a present one bumps it.
    cache.remove(&other);
    assert_eq!(cache.version(), 4);
    cache.remove(&phone);
    assert_eq!(cache.version(), 5);
}
