// SPDX-License-Identifier: MPL-2.0
//! One phone's screen on another one (docs/protocol/mirror.md §10, #1775). The
//! device that looks is Tablet, the one that's shown Pixel. Where Tablet does
//! what the app never would, it plays a changed app.

use nectarlink_core::{
    INPUT_INJECT, MIRROR_CAPTURE, MIRROR_CAPTURE_PHONE, MIRROR_INPUT, MIRROR_NOTIFICATION_LINK,
    MIRROR_POINTER, MIRROR_SCREEN, MIRROR_SOUND, MIRROR_TOUCH_MULTI, MIRROR_VIEW, MIRROR_VIEW_PHONE,
    MIRROR_VIRTUAL_DISPLAY, MirrorConfig, MirrorInput, MirrorMonitor, MirrorSend, MirrorStart, MirrorStream,
    PHONE_SCREEN_TOGGLE, PacketKind, PhoneScreenAsk, PhoneScreenEnd, PhoneScreenLook, RemoteInput,
    TimelineKind, TimelineQuery, TouchAction,
};
use nectarlink_protocol::{Envelope, messages::types};
use std::sync::atomic::Ordering;

use super::*;

/// What a phone with Elevated offers, from this version on.
const NEW: &[&str] = &[
    MIRROR_CAPTURE,
    MIRROR_VIEW,
    MIRROR_CAPTURE_PHONE,
    MIRROR_VIEW_PHONE,
    MIRROR_INPUT,
    MIRROR_TOUCH_MULTI,
    MIRROR_VIRTUAL_DISPLAY,
    MIRROR_SOUND,
    MIRROR_POINTER,
    MIRROR_NOTIFICATION_LINK,
    INPUT_INJECT,
];
/// The same phone with 0.1.7: `mirror.capture` and `mirror.view` were there.
const OLD: &[&str] =
    &[MIRROR_CAPTURE, MIRROR_VIEW, MIRROR_INPUT, MIRROR_TOUCH_MULTI, MIRROR_VIRTUAL_DISPLAY, MIRROR_SOUND];

fn screen() -> MirrorStart {
    MirrorStart {
        max_size: 1920,
        fps: 60,
        bitrate: 8_000_000,
        audio: false,
        session: MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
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
    }
}

async fn two_phones_with(tablet: &[&str], pixel: &[&str]) -> (TestDevice, TestDevice) {
    let mut pixel = device_with("Pixel", DeviceKind::Phone, pixel).await;
    let mut tablet = device_with("Tablet", DeviceKind::Phone, tablet).await;
    pair_qr(&mut pixel, &mut tablet).await;
    unlock(&pixel);
    unlock(&tablet);
    (tablet, pixel)
}

async fn two_phones() -> (TestDevice, TestDevice) {
    two_phones_with(NEW, NEW).await
}

fn unlock(phone: &TestDevice) {
    phone.platform.unlocked.store(true, Ordering::SeqCst);
}

fn lock(phone: &TestDevice) {
    phone.platform.unlocked.store(false, Ordering::SeqCst);
}

async fn ask(from: &TestDevice, to: &TestDevice) -> Result<Option<PhoneScreenEnd>, Error> {
    with_timeout("asking for the screen", from.node.phone_screen_ask(to.node.device_id(), 1920)).await
}

fn asks(phone: &TestDevice) -> Vec<u64> {
    phone.platform.screen_asks.lock().unwrap().iter().map(|(_, q)| q.ask).collect()
}

/// Tablet's question is up on Pixel: its number.
async fn asked(tablet: &TestDevice, pixel: &TestDevice) -> u64 {
    assert_eq!(ask(tablet, pixel).await.unwrap(), None, "it asks its user");
    *asks(pixel).last().expect("the question is up")
}

/// Why the view ended, as Tablet's app hears it.
async fn over(tablet: &mut TestDevice) -> PhoneScreenEnd {
    wait_for(tablet, "the view is over", |e| match e {
        NodeEvent::PhoneScreenOver { why, .. } => Some(*why),
        _ => None,
    })
    .await
}

/// Pixel's own app hears it too, perhaps a moment after Tablet's.
async fn app_hears(pixel: &TestDevice, ask: u64, why: PhoneScreenEnd) {
    eventually("the capture ends", || *pixel.platform.screen_overs.lock().unwrap() == [(ask, why)]).await;
}

async fn send_picture(stream: &Arc<MirrorStream>) -> Vec<MirrorSend> {
    let config = MirrorConfig {
        codec: "h264".into(),
        width: 1080,
        height: 1920,
        session: MIRROR_SCREEN,
        display: None,
    };
    let sender = stream.clone();
    tokio::task::spawn_blocking(move || {
        vec![
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Keyframe, 100, vec![7u8; 4096]),
        ]
    })
    .await
    .unwrap()
}

/// Asked, allowed, and Pixel's picture is on Tablet.
async fn shown(tablet: &mut TestDevice, pixel: &TestDevice) -> (u64, Arc<MirrorStream>) {
    let ask = asked(tablet, pixel).await;
    assert!(pixel.node.phone_screen_answer(ask, true).await, "the yes counts");
    let stream = with_timeout("the stream opens", pixel.node.phone_screen_open(ask)).await.unwrap();
    let stream = Arc::new(stream);
    send_picture(&stream).await;
    wait_for(tablet, "the picture", |e| matches!(e, NodeEvent::Mirroring { on: true, .. }).then_some(()))
        .await;
    (ask, stream)
}

fn touch(pointer: u8) -> MirrorInput {
    MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 0.5, pointer }
}

fn key(key: &str) -> MirrorInput {
    MirrorInput::Key { key: key.into() }
}

fn raw_input(input: &MirrorInput) -> Envelope {
    nectarlink_protocol::messages::mirror_input_envelope(input, MIRROR_SCREEN).unwrap()
}

fn stop() -> Envelope {
    Envelope::new(types::MIRROR_STOP, &nectarlink_protocol::messages::MirrorStop::default()).unwrap()
}

/// Everything Tablet sent before this was looked at by Pixel.
async fn all_read(tablet: &TestDevice, pixel: &TestDevice) {
    with_timeout("a ring", tablet.node.ring(pixel.node.device_id(), false)).await.unwrap();
}

/// Nothing of Pixel's screen got through, and nothing was tapped there.
fn nothing_happened(tablet: &TestDevice, pixel: &TestDevice) {
    assert!(pixel.platform.screen_inputs.lock().unwrap().is_empty());
    assert!(pixel.platform.mirror_asks.lock().unwrap().is_empty(), "the PC's way stays closed");
    assert!(tablet.platform.screen.got.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tablet_sees_and_uses_a_phone_once_its_user_allows_it() {
    let (mut tablet, pixel) = two_phones().await;
    let pixel_id = pixel.node.device_id();
    assert_eq!(
        tablet.node.capabilities(pixel_id).unwrap().state("pair.screen"),
        Some(FeatureState::Available)
    );

    let ask = asked(&tablet, &pixel).await;
    let (from, question) = pixel.platform.screen_asks.lock().unwrap()[0];
    assert_eq!((from, question.max_size), (tablet.node.device_id(), 1920));
    // Nothing before the yes, however Pixel's own app tries.
    assert!(pixel.node.phone_screen_open(ask).await.is_err());
    assert!(pixel.node.mirror_open(tablet.node.device_id()).await.is_err());
    assert!(!pixel.node.phone_screen_answer(ask + 1000, true).await, "a yes to something else");

    assert!(pixel.node.phone_screen_answer(ask, true).await);
    let stream = Arc::new(pixel.node.phone_screen_open(ask).await.unwrap());
    let sent = send_picture(&stream).await;
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    let picture = tablet.platform.screen.clone();
    eventually("the picture", || picture.got.lock().unwrap().len() >= 2).await;

    for input in [touch(0), touch(1), key("back"), MirrorInput::Text { text: "hi".into() }] {
        tablet.node.phone_screen_input(pixel_id, input).await.unwrap();
    }
    eventually("the input", || pixel.platform.screen_inputs.lock().unwrap().len() == 4).await;
    assert_eq!(pixel.platform.screen_inputs.lock().unwrap()[1], touch(1), "in order, every finger");

    with_timeout("leaving", tablet.node.phone_screen_leave(pixel_id)).await;
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Left);
    eventually("the capture ends", || {
        *pixel.platform.screen_overs.lock().unwrap() == [(ask, PhoneScreenEnd::Left)]
    })
    .await;
    eventually("the stream ends", || stream.is_closed()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_yes_is_for_this_one_time() {
    let (mut tablet, pixel) = two_phones().await;
    let (ask, stream) = shown(&mut tablet, &pixel).await;
    pixel.node.phone_screen_end(Some(ask), PhoneScreenEnd::Failed);
    assert!(stream.is_closed(), "at once, not once the app gets to it");
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Failed);

    assert!(!pixel.node.phone_screen_answer(ask, true).await, "the old yes again");
    assert!(pixel.node.phone_screen_open(ask).await.is_err());
    let again = asked(&tablet, &pixel).await;
    assert_ne!(again, ask, "asked anew");
    assert!(pixel.node.phone_screen_open(again).await.is_err(), "nobody said yes to this one");
}

#[tokio::test(flavor = "multi_thread")]
async fn no_other_switch_counts_as_a_yes() {
    let (tablet, pixel) = two_phones().await;
    let tablet_id = tablet.node.device_id();
    for toggle in ["mirroring", "remote_input", "pc_mirror", "pc_screen"] {
        pixel.node.set_device_toggle(tablet_id, toggle, true).unwrap();
    }
    pixel.node.set_pc_mirror_session_allowed(tablet_id, true);
    // The way a PC asks isn't there, from the app's side or a changed one's.
    let refused = tablet.node.mirror_start(pixel.node.device_id(), screen()).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    let ask = asked(&tablet, &pixel).await;
    assert!(pixel.node.phone_screen_open(ask).await.is_err());
    nothing_happened(&tablet, &pixel);
    // Nor does turning mirroring off end or change anything between two phones.
    pixel.node.set_device_toggle(tablet_id, "mirroring", false).unwrap();
    assert!(pixel.node.phone_screen_answer(ask, true).await, "it's still open");
}

/// A changed app that skips the question: everything `mirror.*` and `pointer.*`
/// but the question itself is turned away, and a stream nobody asked for too.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_else_of_mirroring_comes_through_between_two_phones() {
    let (tablet, pixel) = two_phones().await;
    let (tablet_id, pixel_id) = (tablet.node.device_id(), pixel.node.device_id());
    pixel.node.set_device_toggle(tablet_id, "mirroring", true).unwrap();
    let closed = [
        types::MIRROR_APPS,
        types::MIRROR_WINDOWS,
        types::MIRROR_DISPLAYS,
        types::MIRROR_APP_MANAGE,
        types::MIRROR_APP_UNINSTALL,
        types::MIRROR_OPEN_NOTIFICATION,
        types::MIRROR_RESIZE,
        types::MIRROR_SOUND,
        types::MIRROR_VOLUME,
        types::MIRROR_ROTATE,
        types::MIRROR_POWER,
        types::MIRROR_MOUSE,
        types::MIRROR_LISTEN_ASK,
        types::POINTER_ENTER,
        types::POINTER_MOVE,
        types::POINTER_WHERE,
        types::POINTER_MOTION,
        types::POINTER_ACT,
    ];
    let before = [types::MIRROR_STOP, types::MIRROR_NOTICE, types::MIRROR_KEYFRAME, types::MIRROR_INPUT];
    for t in closed.into_iter().chain(before) {
        let refused = tablet.node.request_for_test(pixel_id, Envelope::empty(t)).await;
        assert!(matches!(refused, Err(Error::Denied)), "{t} before anything: {refused:?}");
    }
    // The question asks for the screen alone: no sound, no app, no dark panel.
    for other in [
        MirrorStart { audio: true, ..screen() },
        MirrorStart { audio: true, sound_only: true, ..screen() },
        MirrorStart { monitor: Some(MirrorMonitor { width: 1920, height: 1080 }), ..screen() },
        MirrorStart { screen_off: true, ..screen() },
        MirrorStart { stay_awake: true, ..screen() },
        MirrorStart { session: 3, app: Some("com.example.notes".into()), ..screen() },
    ] {
        let env = Envelope::new(types::MIRROR_START, &other).unwrap();
        assert!(tablet.node.request_for_test(pixel_id, env).await.is_err());
    }
    assert!(asks(&pixel).is_empty(), "nobody was asked");
    nothing_happened(&tablet, &pixel);

    // With a view on, those stay closed.
    let mut tablet = tablet;
    let _view = shown(&mut tablet, &pixel).await;
    for t in closed {
        let refused = tablet.node.request_for_test(pixel_id, Envelope::empty(t)).await;
        assert!(matches!(refused, Err(Error::Denied)), "{t} during a view: {refused:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn input_counts_only_while_the_picture_is_there() {
    let (mut tablet, pixel) = two_phones().await;
    let pixel_id = pixel.node.device_id();
    let tap = || raw_input(&touch(0));
    tablet.node.send_raw(&pixel_id, tap()).await.unwrap();
    let ask = asked(&tablet, &pixel).await;
    tablet.node.send_raw(&pixel_id, tap()).await.unwrap();
    all_read(&tablet, &pixel).await;
    assert!(pixel.node.phone_screen_answer(ask, true).await);
    // Android's own question is up now: it could tap that one.
    tablet.node.send_raw(&pixel_id, tap()).await.unwrap();
    all_read(&tablet, &pixel).await;
    nothing_happened(&tablet, &pixel);
    assert!(tablet.node.phone_screen_input(pixel_id, touch(0)).await.is_err(), "nor does its app send it");

    let stream = Arc::new(pixel.node.phone_screen_open(ask).await.unwrap());
    send_picture(&stream).await;
    // What a viewer never may, among what it may.
    for input in [key("lock"), key("notifications"), key("keyboard_on"), touch(0)] {
        tablet.node.send_raw(&pixel_id, raw_input(&input)).await.unwrap();
    }
    eventually("the finger", || !pixel.platform.screen_inputs.lock().unwrap().is_empty()).await;
    assert_eq!(*pixel.platform.screen_inputs.lock().unwrap(), [touch(0)]);

    // It goes on after Stop.
    pixel.node.phone_screen_end(None, PhoneScreenEnd::Stopped);
    tablet.node.send_raw(&pixel_id, tap()).await.unwrap();
    tablet.node.send_raw(&pixel_id, Envelope::empty(types::MIRROR_KEYFRAME)).await.unwrap();
    all_read(&tablet, &pixel).await;
    assert_eq!(pixel.platform.screen_inputs.lock().unwrap().len(), 1);
    assert!(pixel.platform.mirror_asks.lock().unwrap().is_empty());
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Stopped);
}

/// With its touchpad allowed on Pixel, Tablet could tap Allow itself.
#[tokio::test(flavor = "multi_thread")]
async fn the_touchpad_of_who_asks_does_nothing_until_its_answered() {
    let (tablet, pixel) = two_phones().await;
    let (tablet_id, pixel_id) = (tablet.node.device_id(), pixel.node.device_id());
    pixel.node.set_device_toggle(tablet_id, "remote_input", true).unwrap();
    let text = |t: &str| RemoteInput::Text { text: t.into() };
    let sent = || pixel.platform.remote_inputs.lock().unwrap().len();
    tablet.node.remote_input(pixel_id, text("before")).await.unwrap();
    assert_eq!(sent(), 1, "the touchpad works");

    let ask = asked(&tablet, &pixel).await;
    tablet.node.remote_input(pixel_id, text("asked")).await.unwrap();
    tablet.node.remote_move(pixel_id, 3.0, 3.0).await.unwrap();
    assert!(pixel.node.phone_screen_answer(ask, true).await);
    tablet.node.remote_input(pixel_id, text("Android asks")).await.unwrap();
    assert_eq!(sent(), 1);

    pixel.node.phone_screen_end(Some(ask), PhoneScreenEnd::Refused);
    tablet.node.remote_input(pixel_id, text("after")).await.unwrap();
    assert_eq!(sent(), 2, "and works again");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_phone_is_never_shown_and_never_asks() {
    let (mut tablet, pixel) = two_phones().await;
    lock(&pixel);
    assert_eq!(ask(&tablet, &pixel).await.unwrap(), Some(PhoneScreenEnd::Locked));
    assert!(asks(&pixel).is_empty());

    // Locked with the question up: it goes away, and a yes after that is none.
    unlock(&pixel);
    let ask = asked(&tablet, &pixel).await;
    lock(&pixel);
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Locked);
    app_hears(&pixel, ask, PhoneScreenEnd::Locked).await;
    assert!(!pixel.node.phone_screen_answer(ask, true).await);

    // A yes on a locked phone doesn't count even before anything noticed.
    unlock(&pixel);
    let ask = asked(&tablet, &pixel).await;
    lock(&pixel);
    assert!(!pixel.node.phone_screen_answer(ask, true).await);
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Locked);

    // Locked between the yes and the picture.
    unlock(&pixel);
    let mut tablet_two = tablet;
    // Two questions were taken back by the lock; a yes in between starts the count over.
    let (_, stream) = shown(&mut tablet_two, &pixel).await;
    pixel.node.phone_screen_end(None, PhoneScreenEnd::Failed);
    assert_eq!(over(&mut tablet_two).await, PhoneScreenEnd::Failed);
    drop(stream);
    let ask = asked(&tablet_two, &pixel).await;
    assert!(pixel.node.phone_screen_answer(ask, true).await);
    lock(&pixel);
    assert!(pixel.node.phone_screen_open(ask).await.is_err());
    assert_eq!(over(&mut tablet_two).await, PhoneScreenEnd::Locked);
}

/// The core looks by itself: here the app says nothing about the lock.
#[tokio::test(flavor = "multi_thread")]
async fn locking_the_phone_ends_the_view() {
    let (mut tablet, pixel) = two_phones().await;
    let (ask, stream) = shown(&mut tablet, &pixel).await;
    lock(&pixel);
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Locked);
    assert!(stream.is_closed());
    app_hears(&pixel, ask, PhoneScreenEnd::Locked).await;
    assert_eq!(ask_again(&tablet, &pixel).await, Some(PhoneScreenEnd::Locked));
}

async fn ask_again(tablet: &TestDevice, pixel: &TestDevice) -> Option<PhoneScreenEnd> {
    ask(tablet, pixel).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn only_on_the_same_network() {
    let (mut tablet, pixel) = two_phones().await;
    // Tablet knows it by itself; a changed one hears it from Pixel.
    tablet.node.phone_screen_goes_far(true);
    assert_eq!(ask(&tablet, &pixel).await.unwrap(), Some(PhoneScreenEnd::NotLocal));
    tablet.node.phone_screen_goes_far(false);
    pixel.node.phone_screen_goes_far(true);
    assert_eq!(ask(&tablet, &pixel).await.unwrap(), Some(PhoneScreenEnd::NotLocal));
    assert!(asks(&pixel).is_empty());

    pixel.node.phone_screen_goes_far(false);
    let (_, stream) = shown(&mut tablet, &pixel).await;
    pixel.node.phone_screen_goes_far(true);
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::NotLocal);
    assert!(stream.is_closed());
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_no_the_next_question_waits() {
    let (mut tablet, pixel) = two_phones().await;
    let first = asked(&tablet, &pixel).await;
    assert!(!pixel.node.phone_screen_answer(first, false).await);
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Refused);
    for _ in 0..5 {
        assert_eq!(ask(&tablet, &pixel).await.unwrap(), Some(PhoneScreenEnd::Paused));
    }
    let env = Envelope::new(types::MIRROR_START, &screen()).unwrap();
    assert!(tablet.node.request_for_test(pixel.node.device_id(), env).await.is_err());
    assert_eq!(asks(&pixel), [first], "nobody was asked again");
}

/// Stop is a no to going on: the same pause, and nobody is asked during it.
#[tokio::test(flavor = "multi_thread")]
async fn after_stop_the_next_question_waits_too() {
    let (mut tablet, pixel) = two_phones().await;
    let (ask, _stream) = shown(&mut tablet, &pixel).await;
    pixel.node.phone_screen_end(Some(ask), PhoneScreenEnd::Stopped);
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Stopped);
    assert_eq!(ask_again(&tablet, &pixel).await, Some(PhoneScreenEnd::Paused));
    assert_eq!(asks(&pixel), [ask]);
}

/// With the sign turned off or silent, by the viewer perhaps, the view ends,
/// and nobody is asked without it.
#[tokio::test(flavor = "multi_thread")]
async fn without_its_sign_the_phone_isnt_shown() {
    let (mut tablet, pixel) = two_phones().await;
    let look = |look| *pixel.platform.screen_look.lock().unwrap() = look;
    look(Some(PhoneScreenLook::NoSign));
    assert_eq!(ask_again(&tablet, &pixel).await, Some(PhoneScreenEnd::CantAsk));
    assert!(asks(&pixel).is_empty());

    look(None);
    let (_, stream) = shown(&mut tablet, &pixel).await;
    look(Some(PhoneScreenLook::NoSign));
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Stopped);
    assert!(stream.is_closed());
}

/// Only the viewer touched the phone for as long as its screen stays on.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_nobody_touches_is_shown_no_longer() {
    let (mut tablet, pixel) = two_phones().await;
    let (ask, stream) = shown(&mut tablet, &pixel).await;
    *pixel.platform.screen_look.lock().unwrap() = Some(PhoneScreenLook::Untouched);
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::TimeUp);
    assert!(stream.is_closed());
    app_hears(&pixel, ask, PhoneScreenEnd::TimeUp).await;
    // That wasn't a no: it may be asked again at once.
    assert_ne!(asked(&tablet, &pixel).await, ask);
}

#[tokio::test(flavor = "multi_thread")]
async fn both_timelines_say_whose_screen_it_was() {
    let (mut tablet, pixel) = two_phones().await;
    let _view = shown(&mut tablet, &pixel).await;
    for (phone, incoming, title) in
        [(&pixel, false, "Your screen on another device"), (&tablet, true, "Another device's screen")]
    {
        let query = TimelineQuery { kind: Some(TimelineKind::Session), limit: 20, ..Default::default() };
        let entries = phone.node.timeline_page(&query).unwrap().entries;
        let entry = entries.iter().find(|e| e.target == "phone_screen").expect("it's there");
        assert_eq!((entry.incoming, entry.title.as_str()), (incoming, title));
    }
}

/// Asking twice at once is one question, and a device can't make more of
/// them by taking each one back.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_cant_keep_asking() {
    let (tablet, pixel) = two_phones().await;
    let pixel_id = pixel.node.device_id();
    for _ in 0..20 {
        let env = Envelope::new(types::MIRROR_START, &screen()).unwrap();
        let _ = tablet.node.request_for_test(pixel_id, env).await;
        let _ = tablet.node.request_for_test(pixel_id, stop()).await;
    }
    assert_eq!(asks(&pixel).len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_can_stop_a_device_from_asking() {
    let (mut tablet, pixel) = two_phones().await;
    let tablet_id = tablet.node.device_id();
    // Turned off while it asks, the question goes away with it.
    asked(&tablet, &pixel).await;
    pixel.node.set_device_toggle(tablet_id, PHONE_SCREEN_TOGGLE, false).unwrap();
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Stopped);
    assert_eq!(ask(&tablet, &pixel).await.unwrap(), Some(PhoneScreenEnd::Off));
    assert_eq!(asks(&pixel).len(), 1);

    pixel.node.set_device_toggle(tablet_id, PHONE_SCREEN_TOGGLE, true).unwrap();
    let (_, stream) = shown(&mut tablet, &pixel).await;
    pixel.node.set_device_toggle(tablet_id, PHONE_SCREEN_TOGGLE, false).unwrap();
    assert!(stream.is_closed());
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Stopped);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_at_a_time_and_never_both_ways() {
    let (mut tablet, mut pixel) = two_phones().await;
    let mut other = device_with("Other", DeviceKind::Phone, NEW).await;
    unlock(&other);
    pair_qr(&mut pixel, &mut other).await;

    let (_, stream) = shown(&mut tablet, &pixel).await;
    assert_eq!(ask(&other, &pixel).await.unwrap(), Some(PhoneScreenEnd::Busy), "one viewer");
    assert_eq!(ask(&pixel, &tablet).await.unwrap(), Some(PhoneScreenEnd::SeesYours), "its own app knows");
    let env = Envelope::new(types::MIRROR_START, &screen()).unwrap();
    let refused = pixel.node.request_for_test(tablet.node.device_id(), env).await;
    assert!(matches!(&refused, Err(e) if e.to_string().contains("VIEWS_YOU")), "{refused:?}");
    assert!(asks(&tablet).is_empty());
    // Pixel shows Tablet its screen; it can't see Other's meanwhile, which Tablet would see too.
    assert_eq!(ask(&pixel, &other).await.unwrap(), Some(PhoneScreenEnd::SeesYours));
    assert!(!stream.is_closed(), "none of it touched the view");
}

/// Pixel is a changed app that sends its screen, a second one, or sound to
/// somebody who didn't ask.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_nobody_asked_for_isnt_taken() {
    let (mut tablet, pixel) = two_phones().await;
    let tablet_id = tablet.node.device_id();
    let unasked = async |audio| {
        let stream = Arc::new(pixel.node.unasked_mirror_stream(tablet_id, audio).await.unwrap());
        send_picture(&stream).await;
        eventually("it's refused", || stream.is_closed()).await;
    };
    unasked(false).await;
    unasked(true).await;
    nothing_happened(&tablet, &pixel);

    let (_, stream) = shown(&mut tablet, &pixel).await;
    let picture = tablet.platform.screen.clone();
    eventually("the whole picture", || picture.got.lock().unwrap().len() == 2).await;
    let shows = 2;
    unasked(false).await;
    unasked(true).await;
    assert_eq!(tablet.platform.screen.got.lock().unwrap().len(), shows, "one picture for one question");
    assert!(!stream.is_closed());

    tablet.node.phone_screen_leave(pixel.node.device_id()).await;
    unasked(false).await;
}

/// An app from before this, as 0.1.7, on either side: nothing is sent, and the viewer knows why.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_app_on_either_side_hears_nothing_of_it() {
    let (tablet, pixel) = two_phones_with(NEW, OLD).await;
    assert_eq!(ask(&tablet, &pixel).await.unwrap(), Some(PhoneScreenEnd::TooOld));
    // Known here, before anything else is looked at: Pixel isn't sent a thing.
    tablet.node.phone_screen_goes_far(true);
    assert_eq!(ask(&tablet, &pixel).await.unwrap(), Some(PhoneScreenEnd::TooOld));
    assert!(matches!(
        tablet.node.capabilities(pixel.node.device_id()).unwrap().state("pair.screen"),
        Some(FeatureState::Locked { upgrade: Upgrade { action: UpgradeAction::UpdateApp(_), .. } })
    ));
    assert!(asks(&pixel).is_empty());
    nothing_happened(&tablet, &pixel);

    // An older viewer that asks as it would a PC: refused, nobody is asked.
    let (old, pixel) = two_phones_with(OLD, NEW).await;
    let env = Envelope::new(types::MIRROR_START, &screen()).unwrap();
    assert!(old.node.request_for_test(pixel.node.device_id(), env).await.is_err());
    assert!(asks(&pixel).is_empty());
    nothing_happened(&old, &pixel);
}

/// What a device is was settled when the two paired: saying it's a PC later,
/// where a PC's `mirroring` switch would do, changes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_that_says_its_a_pc_is_still_a_phone() {
    let (tablet, pixel) = two_phones().await;
    let (tablet_id, pixel_id) = (tablet.node.device_id(), pixel.node.device_id());
    pixel.node.set_device_toggle(tablet_id, "mirroring", true).unwrap();
    tablet.node.update_device_info(info("Tablet PC", DeviceKind::Desktop)).await;
    eventually("Pixel hears its new name", || {
        pixel.node.paired_devices().unwrap().iter().any(|d| d.info.name == "Tablet PC")
    })
    .await;
    let env = |options: &MirrorStart| Envelope::new(types::MIRROR_START, options).unwrap();
    let app = MirrorStart { session: 1, app: Some("com.example.notes".into()), ..screen() };
    assert!(tablet.node.request_for_test(pixel_id, env(&app)).await.is_err());
    let asking = tablet.node.request_for_test(pixel_id, env(&screen())).await;
    assert!(matches!(&asking, Err(e) if e.to_string().contains("ASKING")), "{asking:?}");
    assert_eq!(asks(&pixel).len(), 1, "it has to ask like any phone");
    nothing_happened(&tablet, &pixel);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_connection_ends_it_and_coming_back_asks_again() {
    let (mut tablet, pixel) = two_phones().await;
    let pixel_id = pixel.node.device_id();
    let (ask, stream) = shown(&mut tablet, &pixel).await;
    pixel.node.set_reconnect(tablet.node.device_id(), false).unwrap();
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Lost);
    eventually("the capture ends", || {
        *pixel.platform.screen_overs.lock().unwrap() == [(ask, PhoneScreenEnd::Lost)]
    })
    .await;
    eventually("the stream ends", || stream.is_closed()).await;

    pixel.node.set_reconnect(tablet.node.device_id(), true).unwrap();
    wait_online(&mut tablet, pixel_id).await;
    assert!(pixel.node.phone_screen_open(ask).await.is_err(), "the old yes went with the connection");
    assert_ne!(asked(&tablet, &pixel).await, ask);
}

/// The phone's app starts again with the question up: the tablet isn't left waiting for an
/// answer that no longer comes.
#[tokio::test(flavor = "multi_thread")]
async fn a_question_goes_with_the_connection_it_was_asked_on() {
    // Its dial takes the old connection's place only from the lower ID.
    let (mut tablet, pixel) = loop {
        let (tablet, pixel) = two_phones().await;
        if pixel.node.device_id() < tablet.node.device_id() {
            break (tablet, pixel);
        }
        tablet.node.shutdown().await;
        pixel.node.shutdown().await;
    };
    let pixel_id = pixel.node.device_id();
    asked(&tablet, &pixel).await;
    let first = tablet.node.session_epoch(&pixel_id).expect("connected");

    let old_gone = pixel.node.hold_at("supervisor.session_ended");
    let TestDevice { node: old_pixel, dir, .. } = pixel;
    let pixel = start_in(dir, "Pixel", DeviceKind::Phone).await;
    eventually("the new session replaced the old one", || {
        tablet.node.session_epoch(&pixel_id).is_some_and(|now| now != first)
    })
    .await;
    assert_eq!(over(&mut tablet).await, PhoneScreenEnd::Lost);

    old_pixel.shutdown().await;
    old_gone.release();
    pixel.node.shutdown().await;
    tablet.node.shutdown().await;
}

/// A new connection that takes the old one's place wasn't said yes to.
#[tokio::test(flavor = "multi_thread")]
async fn a_yes_is_for_the_connection_it_was_given_on() {
    let (mut tablet, pixel) = two_phones().await;
    let (_, stream) = shown(&mut tablet, &pixel).await;
    pixel.node.phone_screen_on_another_connection();
    eventually("the view ends", || stream.is_closed()).await;
    over(&mut tablet).await;

    let ask = asked(&tablet, &pixel).await;
    assert!(pixel.node.phone_screen_answer(ask, true).await);
    pixel.node.phone_screen_on_another_connection();
    assert!(pixel.node.phone_screen_open(ask).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn unpairing_ends_it() {
    let (mut tablet, pixel) = two_phones().await;
    let (_, stream) = shown(&mut tablet, &pixel).await;
    pixel.node.unpair(tablet.node.device_id()).await.unwrap();
    eventually("the stream ends", || stream.is_closed()).await;
    eventually("the capture ends", || pixel.platform.screen_overs.lock().unwrap().len() == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_that_cant_ask_says_so_and_isnt_left_waiting() {
    let (tablet, pixel) = two_phones().await;
    for (fails, why) in
        [(PhoneScreenAsk::CantAsk, PhoneScreenEnd::CantAsk), (PhoneScreenAsk::Busy, PhoneScreenEnd::Busy)]
    {
        *pixel.platform.screen_ask_fails.lock().unwrap() = Some(fails);
        for _ in 0..4 {
            assert_eq!(ask(&tablet, &pixel).await.unwrap(), Some(why), "no pause for a question nobody saw");
        }
    }
    *pixel.platform.screen_ask_fails.lock().unwrap() = None;
    asked(&tablet, &pixel).await;
}

/// A PC may see the phone's screen by its `mirroring` switch, but not beside
/// another phone.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_isnt_let_in_beside_a_viewer() {
    let (mut tablet, mut pixel) = two_phones().await;
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut pixel).await;
    let (_, stream) = shown(&mut tablet, &pixel).await;
    assert!(pc.node.mirror_start(pixel.node.device_id(), screen()).await.is_err());
    assert!(pixel.platform.mirror_asks.lock().unwrap().is_empty());
    pixel.node.phone_screen_end(None, PhoneScreenEnd::Stopped);
    drop(stream);
    pc.node.mirror_start(pixel.node.device_id(), screen()).await.unwrap();
    assert_eq!(*pixel.platform.mirror_asks.lock().unwrap(), ["start 1920"]);
}

/// A question that waits for its answer keeps no PC from the screen, a yes to it does.
#[tokio::test(flavor = "multi_thread")]
async fn an_open_question_doesnt_keep_a_pc_out() {
    let (tablet, mut pixel) = two_phones().await;
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut pixel).await;
    let pixel_id = pixel.node.device_id();
    let ask = asked(&tablet, &pixel).await;
    pc.node.mirror_start(pixel_id, screen()).await.unwrap();
    assert_eq!(*pixel.platform.mirror_asks.lock().unwrap(), ["start 1920"]);
    assert!(pixel.node.phone_screen_answer(ask, true).await, "the question is still there");
    assert!(pc.node.mirror_start(pixel_id, screen()).await.is_err());
    assert_eq!(pixel.platform.mirror_asks.lock().unwrap().len(), 1);
}
