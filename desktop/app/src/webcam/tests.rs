// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// The camera's height is one value for the whole app: tests that set it take turns.
static HEIGHT_IN_USE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn use_height() -> std::sync::MutexGuard<'static, ()> {
    HEIGHT_IN_USE.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn only_numbered_camera_copies_indicate_an_update() {
    assert!(previous_camera_file("nectarlink_vcam.dll.12.old"));
    assert!(!previous_camera_file("nectarlink_vcam.dll"));
    assert!(!previous_camera_file("nectarlink_vcam.dll.backup.old"));
    assert!(!previous_camera_file("other.dll.1.old"));
}

#[test]
fn a_camera_that_wasnt_removed_runs_again() {
    assert_eq!(camera_for(true, || Ok("camera")), Some("camera"));
    assert_eq!(camera_for(true, || Err::<&str, _>("no".to_owned())), None);
    assert_eq!(camera_for::<&str>(false, || unreachable!("it was removed")), None);
}

#[test]
fn hiding_one_preview_does_not_disable_another_visible_view() {
    let requests = PreviewRequests(AtomicU32::new(0));
    assert!(requests.set(HOME_PREVIEW, true));
    assert!(requests.set(SETTINGS_PREVIEW, true));
    assert!(requests.set(HOME_PREVIEW, false));
    assert!(!requests.set(SETTINGS_PREVIEW, false));
    assert!(requests.set(HOME_PREVIEW, true));
    assert!(!requests.clear_pages());
    assert!(!requests.set(SETTINGS_PREVIEW, false));
}

#[test]
fn the_camera_window_keeps_its_pictures_when_the_main_window_closes() {
    let requests = PreviewRequests(AtomicU32::new(0));
    assert!(requests.set(HOME_PREVIEW, true));
    assert!(requests.set(WINDOW_PREVIEW, true));
    assert!(requests.clear_pages());
    // Home's request went with the main window; the window's stays.
    assert!(!requests.set(WINDOW_PREVIEW, false));
    assert!(requests.set(SETTINGS_PREVIEW, true));
    assert!(requests.set(WINDOW_PREVIEW, true));
    assert!(requests.set(SETTINGS_PREVIEW, false));
    assert!(!requests.set(WINDOW_PREVIEW, false));
}

#[test]
fn maps_720_1080_and_2160_4k_dimensions() {
    assert_eq!(dimensions("720"), (1280, 720));
    assert_eq!(dimensions("1080"), (1920, 1080));
    assert_eq!(dimensions("2160"), (3840, 2160));
    assert_eq!(dimensions("4k"), (3840, 2160));
    assert_eq!(dimensions("4K"), (3840, 2160));
    assert_eq!(dimensions("unknown"), (1280, 720));
}

#[test]
fn the_resolution_comes_from_the_short_side() {
    assert_eq!(resolution_of(1280, 720), 720);
    assert_eq!(resolution_of(1920, 1080), 1080);
    assert_eq!(resolution_of(1080, 1920), 1080);
    assert_eq!(resolution_of(3840, 2160), 2160);
    assert_eq!(resolution_of(2160, 3840), 2160);
    // Encoders round to their block size.
    assert_eq!(resolution_of(1920, 1088), 1080);
}

#[test]
fn selects_and_validates_720_1080_and_2160_resolutions() {
    let _turn = use_height();
    set_resolution("720");
    assert_eq!(height(), 720);
    assert_eq!(resolution(), "720");

    set_resolution("1080");
    assert_eq!(height(), 1080);
    assert_eq!(resolution(), "1080");

    set_resolution("2160");
    assert_eq!(height(), 2160);
    assert_eq!(resolution(), "2160");

    // Invalid resolution string leaves selection unchanged.
    set_resolution("9999");
    assert_eq!(height(), 2160);
    assert_eq!(resolution(), "2160");

    set_height(720);
    assert_eq!(height(), 720);
}

#[test]
fn source_parse_and_capability_gating() {
    assert_eq!(Source::parse("camera"), Source::Camera);
    assert_eq!(Source::parse("screen"), Source::PhoneScreen);
    assert_eq!(Source::parse("phone_screen"), Source::PhoneScreen);
    let file = if cfg!(windows) { Source::VideoFile } else { Source::Camera };
    assert_eq!(Source::parse("file"), file);
    assert_eq!(Source::parse("video_file"), file);
    assert_eq!(Source::parse("pc_window"), Source::PcWindow);
    // A `pc_screen` saved by a test build loads as the camera.
    assert_eq!(Source::parse("pc_screen"), Source::Camera);
    assert_eq!(Source::parse("bogus"), Source::Camera);

    assert!(Source::Camera.uses_phone());
    assert!(Source::PhoneScreen.uses_phone());
    assert!(!Source::VideoFile.uses_phone());
    assert!(!Source::PcWindow.uses_phone());

    let none = SourceSupport::default();
    assert_eq!(Source::resolve(Source::PhoneScreen, none), Source::Camera);
    assert_eq!(Source::resolve(Source::VideoFile, none), Source::Camera);
    assert_eq!(Source::resolve(Source::PcWindow, none), Source::Camera);

    let all = SourceSupport { phone_screen: true, video_file: true, pc_window: true };
    assert_eq!(Source::resolve(Source::PhoneScreen, all), Source::PhoneScreen);
    assert_eq!(Source::resolve(Source::VideoFile, all), Source::VideoFile);
    assert_eq!(Source::resolve(Source::PcWindow, all), Source::PcWindow);
}

fn win(id: &str, title: &str) -> WindowEntry {
    WindowEntry { id: id.into(), title: title.into() }
}

#[test]
fn a_fresh_window_list_replaces_the_old_one_and_says_when_it_changed() {
    let mut s = State::default();
    // Listed before any window was open (NectarLink started at sign-in).
    assert!(!take_window_list(&mut s, Vec::new()));
    assert!(s.pc_windows.is_empty());

    // Windows opened since then show up the next time Settings looks (#1351).
    let open = vec![win("a", "Browser"), win("b", "Editor")];
    assert!(take_window_list(&mut s, open.clone()));
    assert_eq!(s.pc_windows, open);

    // The same windows again: nothing for Settings to redraw.
    assert!(!take_window_list(&mut s, open));

    // A window closed.
    assert!(take_window_list(&mut s, vec![win("b", "Editor")]));
    assert_eq!(s.pc_windows, vec![win("b", "Editor")]);
    // Nothing is chosen for the user.
    assert_eq!(s.pc_window, None);
}

#[test]
fn the_chosen_window_takes_its_new_title_and_stays_chosen_while_closed() {
    let mut s = State { pc_window: Some(("b".into(), "Editor".into())), ..State::default() };
    assert!(take_window_list(&mut s, vec![win("a", "Browser"), win("b", "Editor")]));

    // Only its title changed: the chosen one follows it.
    assert!(take_window_list(&mut s, vec![win("a", "Browser"), win("b", "notes.txt - Editor")]));
    assert_eq!(s.pc_window, Some(("b".into(), "notes.txt - Editor".into())));

    // Closed for now: it stays chosen, so Start says it's gone.
    assert!(take_window_list(&mut s, vec![win("a", "Browser")]));
    assert_eq!(s.pc_window, Some(("b".into(), "notes.txt - Editor".into())));
}

#[test]
fn the_window_list_reaches_settings_as_id_and_title() {
    // SettingsPage reads `pcWindows` as JSON and shows `title`, picking by `id`.
    let json = serde_json::to_string(&[win("1a2b:3c:4d", "Browser \"tab\"")]).unwrap();
    assert_eq!(json, r#"[{"id":"1a2b:3c:4d","title":"Browser \"tab\""}]"#);
}

#[test]
fn phone_screen_start_caps_max_size_at_vcam_height_and_disables_audio() {
    let _turn = use_height();
    set_height(720);
    let s720 = current_phone_screen_start();
    assert_eq!(s720.max_size, 1280);
    assert!(!s720.audio);
    assert_eq!(s720.session, MIRROR_SCREEN);

    set_height(2160);
    let s4k = current_phone_screen_start();
    assert_eq!(s4k.max_size, MAX_HEIGHT);

    set_height(720);
}

fn streaming(source: Source, device: Option<DeviceId>) -> Phase {
    Phase::Streaming { source, device, width: 1280, height: 720, fps: 30 }
}

#[test]
fn stopping_tells_the_phone_only_about_what_the_webcam_asked_for() {
    let phone = DeviceId([3; 32]);

    // Its own share of the phone's screen: the phone stops sharing.
    let mut s =
        State { phase: streaming(Source::PhoneScreen, Some(phone)), owns_mirror: true, ..State::default() };
    assert_eq!(take_active(&mut s).0, Some(RemoteStop::Screen(phone)));
    assert_eq!(s.phase, Phase::Idle);
    assert!(!s.owns_mirror);

    // Pictures taken from an open mirror window: the window goes on.
    let mut s = State {
        phase: Phase::Asking { source: Source::PhoneScreen, device: Some(phone) },
        owns_mirror: false,
        ..State::default()
    };
    assert_eq!(take_active(&mut s).0, None);
    assert_eq!(s.phase, Phase::Idle);

    let mut s = State { phase: streaming(Source::Camera, Some(phone)), ..State::default() };
    assert_eq!(take_active(&mut s).0, Some(RemoteStop::Camera(phone)));

    // A local source: its worker stops, the phone hears nothing.
    let worker = StopSignal::new();
    let mut s = State {
        phase: streaming(Source::VideoFile, None),
        local_stop: Some(worker.clone()),
        ..State::default()
    };
    let (remote, local) = take_active(&mut s);
    assert_eq!(remote, None);
    assert!(local.is_some_and(|l| Arc::ptr_eq(&l, &worker)));
    assert!(s.local_stop.is_none());
}

/// What was clicked away while the last source was still ending isn't asked for any more.
#[test]
fn a_webcam_that_was_stopped_doesnt_ask_for_the_phones_screen() {
    let (phone, other) = (DeviceId([3; 32]), DeviceId([4; 32]));
    let asking = Phase::Asking { source: Source::PhoneScreen, device: Some(phone) };
    let mut s = State { phase: asking, owns_mirror: true, ..State::default() };
    assert!(asks_for(&s, Source::PhoneScreen, phone));
    assert!(!asks_for(&s, Source::PhoneScreen, other) && !asks_for(&s, Source::Camera, phone));
    take_active(&mut s);
    assert!(!asks_for(&s, Source::PhoneScreen, phone));

    // It looks before it asks, and has its number before anything waits: that's what a stop names.
    let source = include_str!("stream.rs");
    let body = &source[source.find("fn start_phone_screen(").expect("the start")..];
    let body = &body[..body.find("\n}\n").expect("its end")];
    let at = |what: &str| body.find(what).unwrap_or_else(|| panic!("no {what}"));
    assert!(at("mirror_new_run(") < at(".await"));
    assert!(at("stop.await") < at("asks_for(s, ") && at("asks_for(s, ") < at("mirror_start("));
}

#[test]
fn the_phone_camera_ends_the_webcams_own_screen_share_and_local_workers() {
    let phone = DeviceId([4; 32]);
    let mut s =
        State { phase: streaming(Source::PhoneScreen, Some(phone)), owns_mirror: true, ..State::default() };
    let (screen, local) = yield_to_camera(&mut s, phone);
    assert_eq!(screen, Some(RemoteStop::Screen(phone)));
    assert!(local.is_none());
    assert!(!s.owns_mirror);

    // A mirror window's share isn't the webcam's to stop.
    let mut s =
        State { phase: streaming(Source::PhoneScreen, Some(phone)), owns_mirror: false, ..State::default() };
    assert_eq!(yield_to_camera(&mut s, phone).0, None);

    let worker = StopSignal::new();
    let mut s =
        State { phase: streaming(Source::PcWindow, None), local_stop: Some(worker), ..State::default() };
    let (screen, local) = yield_to_camera(&mut s, phone);
    assert_eq!(screen, None);
    assert!(local.is_some());
}

#[test]
fn a_local_worker_that_was_stopped_leaves_what_came_after_it_alone() {
    let phone = DeviceId([11; 32]);
    let on = |source| State {
        phase: streaming(source, None),
        local_stop: Some(StopSignal::new()),
        local_gen: 5,
        ..State::default()
    };
    // The phone's camera takes over, started on the phone.
    let mut s = on(Source::PcWindow);
    assert!(yield_to_camera(&mut s, phone).1.is_some());
    s.phase = streaming(Source::Camera, Some(phone));
    assert!(!local_over(&mut s, 5, true, Ok(())));
    assert_eq!(s.phase, streaming(Source::Camera, Some(phone)));
    // The phone's screen was picked here, and is asked for.
    let mut s = on(Source::VideoFile);
    assert!(take_active(&mut s).1.is_some());
    let asking = Phase::Asking { source: Source::PhoneScreen, device: Some(phone) };
    (s.phase, s.owns_mirror) = (asking.clone(), true);
    assert!(!local_over(&mut s, 5, true, Err("late".into())));
    assert_eq!((s.phase, s.owns_mirror), (asking, true));
    // One that ends by itself says why.
    let mut s = on(Source::PcWindow);
    assert!(local_over(&mut s, 5, false, Err("closed".into())));
    assert_eq!(s.phase, Phase::Ended { reason: "closed".into() });
    assert!(s.local_stop.is_none());
}

#[test]
fn a_webcam_from_a_mirror_window_waits_with_it_for_the_phone() {
    let (phone, other) = (DeviceId([6; 32]), DeviceId([7; 32]));
    let from = |source, owns_mirror| State {
        phase: streaming(source, Some(phone)),
        owns_mirror,
        ..State::default()
    };
    let window = from(Source::PhoneScreen, false);
    assert!(!ends_with_link(&window, phone, true));
    assert!(ends_with_link(&window, phone, false), "nothing will bring the picture back");
    // Its own share and the camera go with the connection, whatever window is open.
    assert!(ends_with_link(&from(Source::PhoneScreen, true), phone, true));
    assert!(ends_with_link(&from(Source::Camera, false), phone, true));
    assert!(!ends_with_link(&from(Source::Camera, false), other, false));
    assert!(!ends_with_link(&State::default(), phone, false));
}

#[test]
fn the_mirror_tap_runs_only_while_the_webcam_takes_a_windows_pictures() {
    let phone = DeviceId([5; 32]);
    let mut s = State {
        phase: Phase::Asking { source: Source::PhoneScreen, device: Some(phone) },
        owns_mirror: false,
        ..State::default()
    };
    assert!(taps_mirror(&s));
    s.owns_mirror = true;
    assert!(!taps_mirror(&s));
    s.owns_mirror = false;
    s.phase = streaming(Source::Camera, Some(phone));
    assert!(!taps_mirror(&s));
    s.phase = Phase::Idle;
    assert!(!taps_mirror(&s));
}

#[test]
fn a_pc_that_falls_behind_asks_for_a_keyframe_twice_a_second_at_most() {
    let asks = super::decode::KeyframeAsks::default();
    let start = std::time::Instant::now();
    let asked = (0..60u64).filter(|n| asks.take(start + std::time::Duration::from_millis(n * 33))).count();
    // Two seconds at 30 packets a second.
    assert_eq!(asked, 4);
}

#[test]
fn a_second_phone_doesnt_take_over_from_the_first() {
    let (first, second) = (DeviceId([6; 32]), DeviceId([7; 32]));
    let on = |phase| another_phone_is_on(&State { phase, ..State::default() }, second);
    assert!(on(streaming(Source::Camera, Some(first))));
    assert!(on(streaming(Source::PhoneScreen, Some(first))));
    assert!(on(Phase::Asking { source: Source::Camera, device: Some(first) }), "asked from this PC");
    // Its own stream at another size, one the user picked here, and nothing on.
    assert!(!on(streaming(Source::Camera, Some(second))));
    assert!(!on(Phase::Asking { source: Source::Camera, device: Some(second) }));
    assert!(!on(Phase::Idle));
    assert!(!on(Phase::Ended { reason: "no".into() }));
    // A window or a file of this PC gives way, as before.
    assert!(!on(streaming(Source::PcWindow, None)));
}

#[test]
fn a_phone_nobody_picked_gives_way_to_one_started_by_hand() {
    let (asked, started) = (DeviceId([9; 32]), DeviceId([10; 32]));
    let mut s = State {
        phase: Phase::Asking { source: Source::Camera, device: Some(asked) },
        asked_by_itself: true,
        ..State::default()
    };
    assert!(!another_phone_is_on(&s, started));
    // The request on the other phone goes with it.
    assert_eq!(yield_to_camera(&mut s, started).0, Some(RemoteStop::Camera(asked)));
    // Not once its user said yes: then it's in use, perhaps in a meeting.
    s.phase = streaming(Source::Camera, Some(asked));
    assert!(another_phone_is_on(&s, started));
    // Its own stream is what was asked for.
    s.phase = Phase::Asking { source: Source::Camera, device: Some(asked) };
    assert_eq!(yield_to_camera(&mut s, asked).0, None);
}

#[test]
fn video_this_pc_cant_decode_stops_the_phone_once() {
    let phone = DeviceId([8; 32]);
    let mut s = State { phase: streaming(Source::Camera, Some(phone)), ..State::default() };
    let stop = end_undecodable(&mut s, phone, Source::Camera, "no decoder".into());
    assert_eq!(stop, Some(RemoteStop::Camera(phone)));
    assert_eq!(s.phase, Phase::Ended { reason: "no decoder".into() });

    let mut s =
        State { phase: streaming(Source::PhoneScreen, Some(phone)), owns_mirror: true, ..State::default() };
    let stop = end_undecodable(&mut s, phone, Source::PhoneScreen, "no decoder".into());
    assert_eq!(stop, Some(RemoteStop::Screen(phone)));
    // A mirror window has the share now: that one goes on.
    let mut s =
        State { phase: streaming(Source::PhoneScreen, Some(phone)), owns_mirror: false, ..State::default() };
    assert_eq!(end_undecodable(&mut s, phone, Source::PhoneScreen, "no decoder".into()), None);
    assert_eq!(s.phase, streaming(Source::PhoneScreen, Some(phone)));
}

#[test]
fn only_a_lost_connection_lets_the_camera_start_again_by_itself() {
    use nectarlink_core::{LinkState, NodeEvent};

    use super::stream::goes_with_the_connection;
    let (phone, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
    let off = |lost| NodeEvent::Webcam { device: phone, on: false, lost };
    let offline = |device| NodeEvent::LinkChanged { device, link: LinkState::Offline { last_seen: None } };
    let asking = |source| Phase::Asking { source, device: Some(phone) };
    assert!(goes_with_the_connection(&asking(Source::Camera), &offline(phone)));
    assert!(goes_with_the_connection(&asking(Source::Camera), &off(true)));
    assert!(!goes_with_the_connection(&asking(Source::Camera), &off(false)), "stopped on the phone");
    assert!(!goes_with_the_connection(&asking(Source::Camera), &offline(other)));
    assert!(!goes_with_the_connection(&asking(Source::PhoneScreen), &offline(phone)));
    assert!(!goes_with_the_connection(&Phase::Idle, &offline(phone)), "the second of the two that say it");
}

/// It starts beside the app's own start (#1923), so the add-on may be gone by then, or
/// have got another camera.
#[test]
fn a_camera_started_with_the_app_is_kept_only_while_it_is_wanted() {
    let mut s = State { addon_registered: true, ..State::default() };
    assert!(takes_started_camera(&s));
    s.addon_busy = true;
    assert!(!takes_started_camera(&s), "the add-on is being removed");
    s.addon_busy = false;
    s.addon_registered = false;
    assert!(!takes_started_camera(&s), "it was removed");
}

/// Windows' camera service can take long to start.
#[test]
fn the_start_of_the_app_doesnt_wait_for_the_camera() {
    let source = include_str!("state.rs").replace("\r\n", "\n");
    let init = source.split("\npub fn init(").nth(1).unwrap().split("\n}\n").next().unwrap();
    let on_windows = init.split("#[cfg(not(windows))]").next().unwrap();
    assert!(!on_windows.contains("VirtualCameraHandle::start()"), "{on_windows}");
    assert!(init.contains("spawn(\"webcam-start\", start_camera)"), "{init}");
}
