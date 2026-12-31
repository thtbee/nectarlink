// SPDX-License-Identifier: MPL-2.0
//! One PC's screen on another PC (docs/protocol/mirror.md §9).

use nectarlink_core::{
    INPUT_INJECT, MIRROR_CAPTURE, MIRROR_CAPTURE_PC, MIRROR_DISPLAYS, MIRROR_MONITOR,
    MIRROR_NOTICE_PC_CAPTURE_FAILED, MIRROR_NOTICE_PC_IN_USE, MIRROR_NOTICE_PC_REFUSED, MIRROR_SCREEN,
    MIRROR_VIEW, MirrorConfig, MirrorMonitor, MirrorMouse, MirrorSend, MirrorStart, MirrorStream,
    PC_MIRROR_TOGGLE, PC_SCREEN_TOGGLE, PacketKind, PcViewAnswer,
};

use super::*;

/// What every PC that can show its screen offers.
const PC: &[&str] = &[MIRROR_CAPTURE_PC, MIRROR_VIEW];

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

/// Laptop, which looks, and Studio, whose screen it is.
async fn two_pcs() -> (TestDevice, TestDevice) {
    let mut studio = device_with("Studio", DeviceKind::Desktop, PC).await;
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, PC).await;
    pair_qr(&mut studio, &mut laptop).await;
    (laptop, studio)
}

async fn ask(from: &TestDevice, to: &TestDevice, options: MirrorStart) -> Result<PcViewAnswer, Error> {
    with_timeout("asking for the screen", from.node.pc_view_start(to.node.device_id(), options)).await
}

/// `studio` sends its first picture, as its app does once it may.
async fn show(studio: &TestDevice, laptop: &mut TestDevice) -> Arc<MirrorStream> {
    let stream = with_timeout("mirror_open", studio.node.mirror_open(laptop.node.device_id())).await.unwrap();
    let stream = Arc::new(stream);
    let config = MirrorConfig {
        codec: "h264".into(),
        width: 1920,
        height: 1088,
        session: MIRROR_SCREEN,
        display: None,
    };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Keyframe, 100, vec![7u8; 4096]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    wait_for(laptop, "Studio's screen shows", |e| {
        matches!(e, NodeEvent::Mirroring { on: true, .. }).then_some(())
    })
    .await;
    stream
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_sees_another_pcs_screen_only_once_its_user_agrees() {
    let (mut laptop, mut studio) = two_pcs().await;
    let laptop_id = laptop.node.device_id();
    assert_eq!(
        laptop.node.capabilities(studio.node.device_id()).unwrap().state("pc.screen"),
        Some(FeatureState::Available)
    );

    // Off by default: Studio asks its user, and Laptop hears that it does.
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Asking);
    wait_for(&mut studio, "the question", |e| {
        matches!(e, NodeEvent::PcMirrorRequested { device, .. } if *device == laptop_id).then_some(())
    })
    .await;
    assert!(studio.platform.mirror_asks.lock().unwrap().is_empty(), "nothing is captured before the yes");
    assert!(matches!(studio.node.mirror_open(laptop_id).await, Err(Error::Denied)));

    // A yes for this once: the picture comes though Laptop asked a while ago.
    studio.node.set_pc_mirror_session_allowed(laptop_id, true);
    let _stream = show(&studio, &mut laptop).await;

    // Laptop closes its window: the one-time yes is over with it.
    laptop.node.mirror_stop(studio.node.device_id(), MIRROR_SCREEN).await;
    eventually("Studio stops", || studio.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0"))
        .await;
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Asking);

    // Allowed for good, it starts without a question.
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, true).unwrap();
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Starting);
    assert!(studio.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "start 1920"));

    laptop.node.shutdown().await;
    studio.node.shutdown().await;
}

/// The switch made for phones never opens the screen to a PC, nor the PC's to a phone.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_phone_was_allowed_never_counts_for_a_pc() {
    let (laptop, studio) = two_pcs().await;
    studio.node.set_device_toggle(laptop.node.device_id(), PC_MIRROR_TOGGLE, true).unwrap();
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Asking);
    assert!(studio.platform.mirror_asks.lock().unwrap().is_empty());

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_CAPTURE_PC]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    pc.node.set_device_toggle(phone.node.device_id(), PC_SCREEN_TOGGLE, true).unwrap();
    let denied = with_timeout("a phone asks", phone.node.mirror_start(pc.node.device_id(), screen())).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");
}

/// A PC from before this isn't asked at all, though it would take the message.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_pc_is_never_asked() {
    let mut old = device_with("Old", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_VIEW]).await;
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, PC).await;
    pair_qr(&mut old, &mut laptop).await;
    old.node.set_device_toggle(laptop.node.device_id(), PC_SCREEN_TOGGLE, true).unwrap();
    assert!(matches!(ask(&laptop, &old, screen()).await, Err(Error::Unsupported)));
    assert!(old.platform.mirror_asks.lock().unwrap().is_empty());
    assert!(matches!(
        laptop.node.capabilities(old.node.device_id()).unwrap().state("pc.screen"),
        Some(FeatureState::Locked { .. })
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_one_of_two_pcs_shows_its_screen_at_a_time() {
    let (mut laptop, studio) = two_pcs().await;
    let (laptop_id, studio_id) = (laptop.node.device_id(), studio.node.device_id());
    laptop.node.set_device_toggle(studio_id, PC_SCREEN_TOGGLE, true).unwrap();
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, true).unwrap();

    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Starting);
    let _stream = show(&studio, &mut laptop).await;
    assert_eq!(ask(&studio, &laptop, screen()).await.unwrap(), PcViewAnswer::ViewsThisPc);
    assert!(!laptop.platform.mirror_asks.lock().unwrap().iter().any(|a| a.starts_with("start")));

    // Laptop's own switch is about the other way: its view of Studio goes on.
    laptop.node.set_device_toggle(studio_id, PC_SCREEN_TOGGLE, false).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!studio.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0"));
    laptop.node.set_device_toggle(studio_id, PC_SCREEN_TOGGLE, true).unwrap();

    // The refused ask leaves nothing behind: Laptop's view goes on, and once
    // it's closed the other way works.
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Starting);
    laptop.node.mirror_stop(studio_id, MIRROR_SCREEN).await;
    assert_eq!(ask(&studio, &laptop, screen()).await.unwrap(), PcViewAnswer::Starting);
}

/// Turned off while this PC also looks at the other one: a view that began with a yes to
/// the question ends all the same.
#[tokio::test(flavor = "multi_thread")]
async fn the_switch_ends_a_view_allowed_once_also_while_looking_back() {
    let (laptop, studio) = two_pcs().await;
    let (laptop_id, studio_id) = (laptop.node.device_id(), studio.node.device_id());
    laptop.node.set_device_toggle(studio_id, PC_SCREEN_TOGGLE, true).unwrap();
    assert_eq!(ask(&studio, &laptop, screen()).await.unwrap(), PcViewAnswer::Starting);
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, true).unwrap();
    studio.node.set_pc_mirror_session_allowed(laptop_id, true);
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, false).unwrap();
    eventually("Studio stops", || studio.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0"))
        .await;
}

/// Both click at once: whichever way the messages cross, at most one shows.
#[tokio::test(flavor = "multi_thread")]
async fn two_pcs_that_ask_at_once_never_both_show() {
    let (laptop, studio) = two_pcs().await;
    laptop.node.set_device_toggle(studio.node.device_id(), PC_SCREEN_TOGGLE, true).unwrap();
    studio.node.set_device_toggle(laptop.node.device_id(), PC_SCREEN_TOGGLE, true).unwrap();
    let (a, b) = tokio::join!(ask(&laptop, &studio, screen()), ask(&studio, &laptop, screen()));
    let started = [a.unwrap(), b.unwrap()].iter().filter(|a| **a == PcViewAnswer::Starting).count();
    assert!(started <= 1, "both show each other");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_no_reaches_the_pc_that_asked_and_frees_the_other_way() {
    let (mut laptop, studio) = two_pcs().await;
    let (laptop_id, studio_id) = (laptop.node.device_id(), studio.node.device_id());
    laptop.node.set_device_toggle(studio_id, PC_SCREEN_TOGGLE, true).unwrap();
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Asking);
    studio.node.mirror_notice(laptop_id, MIRROR_SCREEN, MIRROR_NOTICE_PC_REFUSED).await.unwrap();
    wait_for(&mut laptop, "the no", |e| {
        matches!(e, NodeEvent::MirrorNotice { code, .. } if code == MIRROR_NOTICE_PC_REFUSED).then_some(())
    })
    .await;
    assert_eq!(ask(&studio, &laptop, screen()).await.unwrap(), PcViewAnswer::Starting);
}

/// Turned off in Settings during a view: it ends at once, and one-time
/// control with it.
#[tokio::test(flavor = "multi_thread")]
async fn turning_the_switch_off_ends_the_view() {
    let (mut laptop, studio) = two_pcs().await;
    let laptop_id = laptop.node.device_id();
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, true).unwrap();
    assert!(!studio.node.control_allowed(laptop_id));
    studio.node.set_pc_control_session_allowed(laptop_id, true);
    assert!(studio.node.control_allowed(laptop_id));
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Starting);
    let _stream = show(&studio, &mut laptop).await;

    // The phones' switch says nothing about this view.
    studio.node.set_device_toggle(laptop_id, PC_MIRROR_TOGGLE, false).unwrap();
    assert!(studio.node.control_allowed(laptop_id));

    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, false).unwrap();
    wait_for(&mut laptop, "the end", |e| matches!(e, NodeEvent::Mirroring { on: false, .. }).then_some(()))
        .await;
    assert!(!studio.node.control_allowed(laptop_id));
}

/// The sound comes from a PC that shows its screen, whatever its phones may have.
#[tokio::test(flavor = "multi_thread")]
async fn the_sound_comes_with_the_screen_when_asked_for() {
    let (laptop, studio) = two_pcs().await;
    studio.node.set_device_toggle(laptop.node.device_id(), PC_SCREEN_TOGGLE, true).unwrap();
    let options = MirrorStart { audio: true, ..screen() };
    assert_eq!(ask(&laptop, &studio, options).await.unwrap(), PcViewAnswer::Starting);
    assert_eq!(*studio.platform.mirror_asks.lock().unwrap(), ["start 1920 with sound"]);
}

/// A PC whose screen can serve as a monitor hears how large this one's is; one from before
/// it (0.1.8) is asked as before, and shows its screen all the same.
#[tokio::test(flavor = "multi_thread")]
async fn the_monitors_size_goes_only_to_a_pc_that_serves_as_one() {
    let monitor = MirrorStart {
        max_size: 2560,
        monitor: Some(MirrorMonitor { width: 2560, height: 1600 }),
        ..screen()
    };
    for (offers, heard) in [
        (&[MIRROR_CAPTURE_PC, MIRROR_VIEW, MIRROR_MONITOR][..], "start 2560 as a 2560x1600 monitor"),
        (PC, "start 2560"),
    ] {
        let mut studio = device_with("Studio", DeviceKind::Desktop, offers).await;
        let mut laptop = device_with("Laptop", DeviceKind::Laptop, PC).await;
        pair_qr(&mut studio, &mut laptop).await;
        studio.node.set_device_toggle(laptop.node.device_id(), PC_SCREEN_TOGGLE, true).unwrap();
        assert_eq!(ask(&laptop, &studio, monitor.clone()).await.unwrap(), PcViewAnswer::Starting);
        assert_eq!(*studio.platform.mirror_asks.lock().unwrap(), [heard]);
        // A size no monitor has never leaves this PC.
        let odd = MirrorStart { monitor: Some(MirrorMonitor { width: 0, height: 1600 }), ..screen() };
        assert!(matches!(ask(&laptop, &studio, odd).await, Err(Error::Protocol(_))));
    }
}

/// What a PC with a monitor offers.
const MONITOR: &[&str] = &[MIRROR_CAPTURE_PC, MIRROR_VIEW, MIRROR_MONITOR];

fn monitor_again() -> MirrorStart {
    let monitor = Some(MirrorMonitor { width: 1920, height: 1080 });
    MirrorStart { monitor, no_prompt: true, ..screen() }
}

/// Laptop goes without stopping anything, as when its lid is closed.
async fn leaves(laptop: TestDevice, studio: &mut TestDevice) -> TempDir {
    let laptop_id = laptop.node.device_id();
    laptop.node.shutdown().await;
    wait_for(studio, "Laptop is gone", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == laptop_id => {
            Some(())
        }
        _ => None,
    })
    .await;
    let TestDevice { node, dir, .. } = laptop;
    drop(node);
    dir
}

async fn comes_back(dir: TempDir, studio: &mut TestDevice) -> TestDevice {
    let mut laptop = start_in(dir, "Laptop", DeviceKind::Laptop).await;
    let caps = MONITOR.iter().map(|c| (*c).to_owned()).collect();
    laptop.node.update_power(PowerLevel::NotApplicable, caps).await;
    wait_online_after_start(&mut laptop, studio.node.device_id()).await;
    wait_online(studio, laptop.node.device_id()).await;
    laptop
}

fn nobody_was_asked(studio: &mut TestDevice) {
    while let Ok(event) = studio.events.try_recv() {
        assert!(!matches!(event, NodeEvent::PcMirrorRequested { .. }), "nobody is asked");
    }
}

/// Studio and Laptop, whose monitor is one of Studio's screens. Studio's user said "Allow once".
async fn a_monitor_allowed_once() -> (TestDevice, TestDevice) {
    let mut studio = device_with("Studio", DeviceKind::Desktop, MONITOR).await;
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, MONITOR).await;
    pair_qr(&mut studio, &mut laptop).await;
    allow_monitor_once(&studio, &mut laptop).await;
    (studio, laptop)
}

async fn allow_monitor_once(studio: &TestDevice, laptop: &mut TestDevice) {
    let first = MirrorStart { no_prompt: false, ..monitor_again() };
    assert_eq!(ask(laptop, studio, first).await.unwrap(), PcViewAnswer::Asking);
    studio.node.set_pc_mirror_session_allowed(laptop.node.device_id(), true);
    show(studio, laptop).await;
}

/// Asks as a monitor does by itself: it's turned down, and nobody is asked.
async fn has_to_ask(laptop: &TestDevice, studio: &mut TestDevice) {
    while studio.events.try_recv().is_ok() {}
    assert!(matches!(ask(laptop, studio, monitor_again()).await, Err(Error::Denied)));
    nobody_was_asked(studio);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_allowed_once_comes_back_after_a_lost_connection() {
    let (mut studio, laptop) = a_monitor_allowed_once().await;
    let laptop_id = laptop.node.device_id();
    studio.node.set_pc_control_session_allowed(laptop_id, true);
    let away = leaves(laptop, &mut studio).await;
    assert!(studio.node.monitor_is_lost(laptop_id));
    let laptop = comes_back(away, &mut studio).await;
    // What the app does a while after a view ends without a stop.
    studio.node.pc_view_over(laptop_id);
    while studio.events.try_recv().is_ok() {}
    assert_eq!(ask(&laptop, &studio, monitor_again()).await.unwrap(), PcViewAnswer::Starting);
    nobody_was_asked(&mut studio);
    assert!(!studio.node.control_allowed(laptop_id), "for seeing only");
    assert!(!studio.node.monitor_is_lost(laptop_id));
}

/// It lost a monitor: that doesn't show it the screen in a window, which is another question.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_monitor_comes_back_not_a_window() {
    let (mut studio, laptop) = a_monitor_allowed_once().await;
    let laptop = comes_back(leaves(laptop, &mut studio).await, &mut studio).await;
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Asking);
    has_to_ask(&laptop, &mut studio).await;
}

/// One allowed as a window has no monitor to come back to.
#[tokio::test(flavor = "multi_thread")]
async fn a_window_allowed_once_does_not_come_back_as_a_monitor() {
    let mut studio = device_with("Studio", DeviceKind::Desktop, MONITOR).await;
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, MONITOR).await;
    pair_qr(&mut studio, &mut laptop).await;
    has_to_ask(&laptop, &mut studio).await;
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Asking);
    studio.node.set_pc_mirror_session_allowed(laptop.node.device_id(), true);
    show(&studio, &mut laptop).await;
    let laptop = comes_back(leaves(laptop, &mut studio).await, &mut studio).await;
    has_to_ask(&laptop, &mut studio).await;
}

/// The yes was about Studio's screen. Laptop never said one.
#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_does_not_come_back_the_other_way_round() {
    let (mut studio, laptop) = a_monitor_allowed_once().await;
    let mut laptop = comes_back(leaves(laptop, &mut studio).await, &mut studio).await;
    has_to_ask(&studio, &mut laptop).await;
}

/// Another paired PC that shows up in those two minutes gets nothing of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_comes_back_to_its_own_pc_only() {
    let (mut studio, laptop) = a_monitor_allowed_once().await;
    let mut other = device_with("Other", DeviceKind::Laptop, MONITOR).await;
    pair_qr(&mut studio, &mut other).await;
    let _away = leaves(laptop, &mut studio).await;
    has_to_ask(&other, &mut studio).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_stopped_on_either_side_does_not_come_back() {
    let (mut studio, laptop) = a_monitor_allowed_once().await;
    let (laptop_id, studio_id) = (laptop.node.device_id(), studio.node.device_id());
    laptop.node.mirror_stop(studio_id, MIRROR_SCREEN).await;
    has_to_ask(&laptop, &mut studio).await;
    let mut laptop = comes_back(leaves(laptop, &mut studio).await, &mut studio).await;
    has_to_ask(&laptop, &mut studio).await;

    // Stop on Studio, as its app does it, also when Laptop is gone before it hears of it.
    allow_monitor_once(&studio, &mut laptop).await;
    studio.node.set_pc_mirror_session_allowed(laptop_id, false);
    let laptop = comes_back(leaves(laptop, &mut studio).await, &mut studio).await;
    has_to_ask(&laptop, &mut studio).await;
}

/// While Laptop is away, or by the time it's back.
#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_does_not_come_back_to_a_locked_pc() {
    let (mut studio, laptop) = a_monitor_allowed_once().await;
    let laptop_id = laptop.node.device_id();
    let mut laptop = comes_back(leaves(laptop, &mut studio).await, &mut studio).await;
    studio.platform.locked.store(true, std::sync::atomic::Ordering::SeqCst);
    has_to_ask(&laptop, &mut studio).await;
    // Unlocked again: that yes is gone all the same.
    studio.platform.locked.store(false, std::sync::atomic::Ordering::SeqCst);
    has_to_ask(&laptop, &mut studio).await;

    // Locked and unlocked while it was away: the app says so (`pc_viewers`).
    allow_monitor_once(&studio, &mut laptop).await;
    let away = leaves(laptop, &mut studio).await;
    assert!(studio.node.monitor_is_lost(laptop_id));
    locked_for_a_moment(&studio, laptop_id).await;
    let laptop = comes_back(away, &mut studio).await;
    has_to_ask(&laptop, &mut studio).await;
}

/// Locked until the lost monitor's yes is gone, and unlocked again.
async fn locked_for_a_moment(studio: &TestDevice, laptop: nectarlink_core::DeviceId) {
    studio.platform.locked.store(true, std::sync::atomic::Ordering::SeqCst);
    eventually("the lock ends what was allowed once", || !studio.node.monitor_is_lost(laptop)).await;
    studio.platform.locked.store(false, std::sync::atomic::Ordering::SeqCst);
}

/// On Wayland the system's dialog would open, and nobody asked for it. With nothing
/// on show there's no Stop either: the yes that came back must not stay behind.
#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_that_comes_back_to_nothing_leaves_no_yes_behind() {
    let (mut studio, laptop) = a_monitor_allowed_once().await;
    let laptop = comes_back(leaves(laptop, &mut studio).await, &mut studio).await;
    studio.platform.mirror_reject.store(true, std::sync::atomic::Ordering::SeqCst);
    has_to_ask(&laptop, &mut studio).await;
    studio.platform.mirror_reject.store(false, std::sync::atomic::Ordering::SeqCst);
    has_to_ask(&laptop, &mut studio).await;
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Asking, "nor for a window");
}

/// Laptop's app starts again and dials before Studio noticed that the old one is gone:
/// the new connection takes the old one's place, and nobody hears of a loss (#1613).
/// The yes has its 2 minutes and the look at the lock all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_whose_connection_was_replaced_has_lost_it_too() {
    // Only a dial from the lower ID surely takes the place of a session that's still up.
    let (mut studio, mut laptop) = loop {
        let studio = device_with("Studio", DeviceKind::Desktop, MONITOR).await;
        let laptop = device_with("Laptop", DeviceKind::Laptop, MONITOR).await;
        if laptop.node.device_id() < studio.node.device_id() {
            break (studio, laptop);
        }
        studio.node.shutdown().await;
        laptop.node.shutdown().await;
    };
    pair_qr(&mut studio, &mut laptop).await;
    allow_monitor_once(&studio, &mut laptop).await;
    let laptop_id = laptop.node.device_id();
    let first = studio.node.session_epoch(&laptop_id).expect("connected");
    let old_gone = laptop.node.hold_at("supervisor.session_ended");
    let TestDevice { node: old, dir, .. } = laptop;
    let laptop = start_in(dir, "Laptop", DeviceKind::Laptop).await;
    let caps = MONITOR.iter().map(|c| (*c).to_owned()).collect();
    laptop.node.update_power(PowerLevel::NotApplicable, caps).await;
    eventually("the new connection took the old one's place", || {
        studio.node.session_epoch(&laptop_id).is_some_and(|now| now != first)
    })
    .await;
    eventually("Studio's monitor counts as lost", || studio.node.monitor_is_lost(laptop_id)).await;
    locked_for_a_moment(&studio, laptop_id).await;
    eventually("Laptop knows what Studio offers", || {
        laptop.node.peer_offers(studio.node.device_id(), MIRROR_MONITOR)
    })
    .await;
    has_to_ask(&laptop, &mut studio).await;
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Asking);
    old.shutdown().await;
    old_gone.release();
}

/// A phone opens Studio's screen while Laptop uses it as a monitor. Laptop never takes it
/// back by itself, and has it again after, also with "Allow once".
#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_waits_while_another_device_sees_the_screen() {
    use std::sync::atomic::Ordering::SeqCst;
    let (mut studio, mut laptop) = a_monitor_allowed_once().await;
    let laptop_id = laptop.node.device_id();
    studio.platform.screen_in_use.store(true, SeqCst);
    studio.node.pc_view_taken(laptop_id);
    studio.node.mirror_notice(laptop_id, MIRROR_SCREEN, MIRROR_NOTICE_PC_IN_USE).await.unwrap();
    studio.node.mirror_stop(laptop_id, MIRROR_SCREEN).await;
    wait_for(&mut laptop, "why it went", |e| match e {
        NodeEvent::MirrorNotice { code, .. } if code == MIRROR_NOTICE_PC_IN_USE => Some(()),
        _ => None,
    })
    .await;
    wait_for(&mut laptop, "its end", |e| matches!(e, NodeEvent::Mirroring { on: false, .. }).then_some(()))
        .await;
    while studio.events.try_recv().is_ok() {}
    for _ in 0..3 {
        assert_eq!(ask(&laptop, &studio, monitor_again()).await.unwrap(), PcViewAnswer::InUse);
    }
    nobody_was_asked(&mut studio);
    assert!(studio.node.monitor_is_lost(laptop_id));
    studio.platform.screen_in_use.store(false, SeqCst);
    assert_eq!(ask(&laptop, &studio, monitor_again()).await.unwrap(), PcViewAnswer::Starting);
    nobody_was_asked(&mut studio);

    // Someone at Laptop may take it, as at any other device.
    studio.platform.screen_in_use.store(true, SeqCst);
    let by_hand = MirrorStart { no_prompt: false, ..monitor_again() };
    assert_eq!(ask(&laptop, &studio, by_hand).await.unwrap(), PcViewAnswer::Starting);
    // Stopped here meanwhile, it doesn't wait for nothing.
    studio.node.pc_view_stopped(laptop_id);
    assert_eq!(ask(&laptop, &studio, monitor_again()).await.unwrap(), PcViewAnswer::Stopped);
}

/// Laptop's lid was closed when a phone opened Studio's screen, and Studio's user stopped
/// sharing. Studio never saw Laptop wait, and Laptop knows of nothing.
#[tokio::test(flavor = "multi_thread")]
async fn stop_sharing_holds_for_a_monitor_that_wasnt_even_there() {
    let (mut studio, laptop) = a_monitor_allowed_once().await;
    let laptop_id = laptop.node.device_id();
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, true).unwrap();
    let away = leaves(laptop, &mut studio).await;
    studio.node.pc_views_stopped();
    assert!(studio.node.pc_view_is_stopped(laptop_id));
    let laptop = comes_back(away, &mut studio).await;
    for _ in 0..2 {
        assert_eq!(ask(&laptop, &studio, monitor_again()).await.unwrap(), PcViewAnswer::Stopped);
    }
    nobody_was_asked(&mut studio);
    let by_hand = MirrorStart { no_prompt: false, ..monitor_again() };
    assert_eq!(ask(&laptop, &studio, by_hand).await.unwrap(), PcViewAnswer::Starting);
    assert!(!studio.node.pc_view_is_stopped(laptop_id));
}

/// "It comes back by itself" is only said to one that can.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_has_to_ask_isnt_told_that_another_device_looks() {
    let (studio, laptop) = a_monitor_allowed_once().await;
    let laptop_id = laptop.node.device_id();
    studio.platform.screen_in_use.store(true, std::sync::atomic::Ordering::SeqCst);
    studio.node.pc_view_taken(laptop_id);
    assert_eq!(ask(&laptop, &studio, monitor_again()).await.unwrap(), PcViewAnswer::InUse);
    // The time that "Allow once" has is over, or the switch was turned off.
    studio.node.set_pc_mirror_session_allowed(laptop_id, false);
    assert!(matches!(ask(&laptop, &studio, monitor_again()).await, Err(Error::Denied)));
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, true).unwrap();
    assert_eq!(ask(&laptop, &studio, monitor_again()).await.unwrap(), PcViewAnswer::InUse);
}

/// A locked PC says yes and sends nothing yet. What ends that ask is known here all the same,
/// though no stream ends with it.
#[tokio::test(flavor = "multi_thread")]
async fn an_ask_without_a_picture_yet_ends_with_a_stop_or_its_connection() {
    // As above: Studio's new dial has to take the old one's place.
    let (mut studio, mut laptop) = loop {
        let studio = device_with("Studio", DeviceKind::Desktop, MONITOR).await;
        let laptop = device_with("Laptop", DeviceKind::Laptop, MONITOR).await;
        if studio.node.device_id() < laptop.node.device_id() {
            break (studio, laptop);
        }
        studio.node.shutdown().await;
        laptop.node.shutdown().await;
    };
    pair_qr(&mut studio, &mut laptop).await;
    let (laptop_id, studio_id) = (laptop.node.device_id(), studio.node.device_id());
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, true).unwrap();
    assert!(!laptop.node.views_pc(&studio_id));
    assert_eq!(ask(&laptop, &studio, monitor_again()).await.unwrap(), PcViewAnswer::Starting);
    assert!(laptop.node.views_pc(&studio_id));

    // Something else is to see Studio's screen.
    studio.node.mirror_stop(laptop_id, MIRROR_SCREEN).await;
    eventually("Laptop hears that it's over", || !laptop.node.views_pc(&studio_id)).await;

    // Studio sleeps, and dials again before Laptop noticed.
    assert_eq!(ask(&laptop, &studio, monitor_again()).await.unwrap(), PcViewAnswer::Starting);
    let first = laptop.node.session_epoch(&studio_id).expect("connected");
    let old_gone = studio.node.hold_at("supervisor.session_ended");
    let TestDevice { node: old, dir, .. } = studio;
    let studio = start_in(dir, "Studio", DeviceKind::Desktop).await;
    eventually("the new connection took the old one's place", || {
        laptop.node.session_epoch(&studio_id).is_some_and(|now| now != first)
    })
    .await;
    assert!(!laptop.node.views_pc(&studio_id));
    old.shutdown().await;
    old_gone.release();
    studio.node.shutdown().await;
}

/// What Windows offers beside that while it shares its screen, or with a screen switch
/// on for any device. `MONITOR` is all of it otherwise.
const MONITOR_AND_LIST: &[&str] = &[MIRROR_CAPTURE_PC, MIRROR_VIEW, MIRROR_MONITOR, MIRROR_DISPLAYS];

async fn offer(studio: &TestDevice, laptop: &TestDevice, offers: &[&str]) {
    let caps = offers.iter().map(|c| (*c).to_owned()).collect();
    studio.node.update_power(PowerLevel::NotApplicable, caps).await;
    let (studio_id, lists) = (studio.node.device_id(), offers.contains(&MIRROR_DISPLAYS));
    eventually("Laptop hears what Studio offers", || {
        laptop.node.peer_offers(studio_id, MIRROR_DISPLAYS) == lists
    })
    .await;
}

async fn list(laptop: &TestDevice, studio: &TestDevice) -> Result<usize, Error> {
    let list = laptop.node.mirror_displays(studio.node.device_id());
    with_timeout("the list of screens", list).await.map(|l| l.len())
}

/// A window here asks for the list before it asks for a screen it was before. After
/// "Allow once" there's none on offer, and that has to read as "ask its user first": it
/// was an empty list, on which the window waited for good.
#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_allowed_once_opens_and_comes_back_though_no_list_is_on_offer() {
    let (mut studio, mut laptop) = a_monitor_allowed_once().await;
    let laptop_id = laptop.node.device_id();
    let by_id = |no_prompt| MirrorStart { display: Some(1), no_prompt, ..monitor_again() };
    // It shares now. The offer comes a moment later than the picture.
    offer(&studio, &laptop, MONITOR_AND_LIST).await;
    assert_eq!(list(&laptop, &studio).await.unwrap(), 2);

    // The Wi-Fi drops: the sharing ends, and with it the offer.
    let away = leaves(laptop, &mut studio).await;
    let caps = MONITOR.iter().map(|c| (*c).to_owned()).collect();
    studio.node.update_power(PowerLevel::NotApplicable, caps).await;
    laptop = comes_back(away, &mut studio).await;
    assert!(!laptop.node.peer_offers(studio.node.device_id(), MIRROR_DISPLAYS));
    assert!(matches!(list(&laptop, &studio).await, Err(Error::Denied)));
    while studio.events.try_recv().is_ok() {}
    assert_eq!(ask(&laptop, &studio, by_id(true)).await.unwrap(), PcViewAnswer::Starting);
    nobody_was_asked(&mut studio);
    let asked = studio.platform.mirror_asks.lock().unwrap().last().cloned().unwrap();
    assert!(asked.contains("on screen 1"), "{asked}");

    // Closed, and opened again: its user is asked, and lists its screens after a yes.
    laptop.node.mirror_stop(studio.node.device_id(), MIRROR_SCREEN).await;
    assert!(matches!(list(&laptop, &studio).await, Err(Error::Denied)));
    let by_hand = MirrorStart { no_prompt: false, ..monitor_again() };
    assert_eq!(ask(&laptop, &studio, by_hand).await.unwrap(), PcViewAnswer::Asking);
    studio.node.set_pc_mirror_session_allowed(laptop_id, true);
    offer(&studio, &laptop, MONITOR_AND_LIST).await;
    assert_eq!(list(&laptop, &studio).await.unwrap(), 2);

    // On offer because of another device's switch: the same no.
    studio.node.set_pc_mirror_session_allowed(laptop_id, false);
    assert!(matches!(list(&laptop, &studio).await, Err(Error::Denied)));
}

/// Stop, with the connection gone but nobody aware of it yet: Laptop takes it for a
/// lost connection, and the switch would let it in.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_holds_though_the_switch_is_on_and_the_other_pc_never_heard_of_it() {
    let (mut studio, mut laptop) = a_monitor_allowed_once().await;
    let laptop_id = laptop.node.device_id();
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, true).unwrap();
    studio.node.pc_view_stopped(laptop_id);
    for _ in 0..2 {
        laptop = comes_back(leaves(laptop, &mut studio).await, &mut studio).await;
        assert_eq!(ask(&laptop, &studio, monitor_again()).await.unwrap(), PcViewAnswer::Stopped);
    }
    nobody_was_asked(&mut studio);
    // Someone at Laptop opens it.
    let by_hand = MirrorStart { no_prompt: false, ..monitor_again() };
    assert_eq!(ask(&laptop, &studio, by_hand).await.unwrap(), PcViewAnswer::Starting);
    let laptop = comes_back(leaves(laptop, &mut studio).await, &mut studio).await;
    assert_eq!(ask(&laptop, &studio, monitor_again()).await.unwrap(), PcViewAnswer::Starting);
}

/// A sleeping PC notices no loss: its 2 minutes would only begin when it wakes.
#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_does_not_come_back_after_a_sleep() {
    let (mut studio, laptop) = a_monitor_allowed_once().await;
    studio.node.slept();
    let mut laptop = comes_back(leaves(laptop, &mut studio).await, &mut studio).await;
    has_to_ask(&laptop, &mut studio).await;

    allow_monitor_once(&studio, &mut laptop).await;
    let away = leaves(laptop, &mut studio).await;
    studio.node.slept();
    let laptop = comes_back(away, &mut studio).await;
    has_to_ask(&laptop, &mut studio).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_does_not_come_back_once_its_switch_or_its_connection_was_turned_off() {
    let (mut studio, laptop) = a_monitor_allowed_once().await;
    let laptop_id = laptop.node.device_id();
    let away = leaves(laptop, &mut studio).await;
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, false).unwrap();
    assert!(!studio.node.monitor_is_lost(laptop_id));
    let mut laptop = comes_back(away, &mut studio).await;
    has_to_ask(&laptop, &mut studio).await;

    // "Stop reconnecting" on Studio.
    allow_monitor_once(&studio, &mut laptop).await;
    let _away = leaves(laptop, &mut studio).await;
    assert!(studio.node.monitor_is_lost(laptop_id));
    studio.node.set_reconnect(laptop_id, false).unwrap();
    assert!(!studio.node.monitor_is_lost(laptop_id));
}

/// Unpaired and paired again, with the same key: a new start.
#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_does_not_come_back_over_a_new_pairing() {
    let (mut studio, laptop) = a_monitor_allowed_once().await;
    let laptop_id = laptop.node.device_id();
    let _away = leaves(laptop, &mut studio).await;
    assert!(studio.node.monitor_is_lost(laptop_id));
    studio.node.unpair(laptop_id).await.unwrap();
    assert!(!studio.node.monitor_is_lost(laptop_id));
}

/// It's kept in memory only.
#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_does_not_come_back_once_the_app_that_said_yes_restarted() {
    let (mut studio, laptop) = a_monitor_allowed_once().await;
    let laptop_id = laptop.node.device_id();
    let _away = leaves(laptop, &mut studio).await;
    studio.node.shutdown().await;
    let TestDevice { node, dir, .. } = studio;
    drop(node);
    let studio = start_in(dir, "Studio", DeviceKind::Desktop).await;
    assert!(!studio.node.monitor_is_lost(laptop_id));
}

/// 0.1.8 would ask its user whatever it's told, so it isn't even sent.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_pc_is_not_asked_by_a_monitor_that_comes_back() {
    let (laptop, mut studio) = two_pcs().await;
    assert!(matches!(ask(&laptop, &studio, monitor_again()).await, Err(Error::Denied)));
    nobody_was_asked(&mut studio);
}

/// The mouse goes through only to a PC that shows its screen to this one and
/// lets it control it, always or this once, and in order.
#[tokio::test(flavor = "multi_thread")]
async fn the_mouse_needs_both_the_screen_and_control() {
    let studio_offers = &[MIRROR_CAPTURE_PC, MIRROR_VIEW, MIRROR_DISPLAYS, INPUT_INJECT];
    let mut studio = device_with("Studio", DeviceKind::Desktop, studio_offers).await;
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, PC).await;
    pair_qr(&mut studio, &mut laptop).await;
    let (laptop_id, studio_id) = (laptop.node.device_id(), studio.node.device_id());
    let mouse = MirrorMouse { x: 0.5, y: 0.25, buttons: 0, dx: 0.0, dy: 0.0 };
    let mice = |dev: &TestDevice| -> Vec<String> {
        dev.platform.mirror_asks.lock().unwrap().iter().filter(|a| a.starts_with("mouse")).cloned().collect()
    };

    // Allowed to control, but not to see: nothing, and no question either.
    studio.node.set_device_toggle(laptop_id, "remote_input", true).unwrap();
    laptop.node.mirror_mouse(studio_id, mouse).await.unwrap();
    // The mouse isn't answered, but what's asked after it is, in order: Studio
    // has had it before the switches change.
    assert!(laptop.node.mirror_displays(studio_id).await.is_err(), "it may not see the screens either");
    studio.node.set_device_toggle(laptop_id, "remote_input", false).unwrap();

    // Allowed to see only: dropped, and Studio's user is asked once.
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, true).unwrap();
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Starting);
    laptop.node.mirror_mouse(studio_id, mouse).await.unwrap();
    wait_for(&mut studio, "asked for control", |e| {
        matches!(e, NodeEvent::RemoteInputRequested { device } if *device == laptop_id).then_some(())
    })
    .await;
    assert!(mice(&studio).is_empty());

    // Both, this once.
    studio.node.set_pc_control_session_allowed(laptop_id, true);
    for (buttons, dy) in [(0, 0.0), (MirrorMouse::RIGHT, 0.0), (0, 0.0), (0, 2.0)] {
        laptop.node.mirror_mouse(studio_id, MirrorMouse { buttons, dy, ..mouse }).await.unwrap();
    }
    eventually("the mouse", || mice(&studio).len() == 4).await;
    assert_eq!(
        mice(&studio),
        [
            "mouse 0.5 0.25 held 0 wheel 0 0",
            "mouse 0.5 0.25 held 2 wheel 0 0",
            "mouse 0.5 0.25 held 0 wheel 0 0",
            "mouse 0.5 0.25 held 0 wheel 0 2",
        ]
    );
    assert!(laptop.node.mirror_mouse(studio_id, MirrorMouse { x: 2.0, ..mouse }).await.is_err());

    // Over with the view.
    laptop.node.mirror_stop(studio_id, MIRROR_SCREEN).await;
    assert!(!studio.node.control_allowed(laptop_id));
}

/// An app that doesn't take it yet drops it, whatever the switches say, and asks nobody.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_takes_no_mouse_drops_it_without_a_question() {
    let studio_offers = &[MIRROR_CAPTURE_PC, MIRROR_VIEW, MIRROR_DISPLAYS, INPUT_INJECT];
    let mut studio = device_with("Studio", DeviceKind::Desktop, studio_offers).await;
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, PC).await;
    pair_qr(&mut studio, &mut laptop).await;
    let (laptop_id, studio_id) = (laptop.node.device_id(), studio.node.device_id());
    studio.platform.refuses_pc_mouse.store(true, std::sync::atomic::Ordering::SeqCst);
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, true).unwrap();
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Starting);
    let mouse = MirrorMouse { x: 0.5, y: 0.25, buttons: 1, dx: 0.0, dy: 0.0 };
    for control in [false, true] {
        studio.node.set_device_toggle(laptop_id, "remote_input", control).unwrap();
        laptop.node.mirror_mouse(studio_id, mouse).await.unwrap();
        // Asked after the mouse, so Studio has had that by the time it answers.
        laptop.node.mirror_displays(studio_id).await.unwrap();
    }
    assert!(!studio.platform.mirror_asks.lock().unwrap().iter().any(|a| a.starts_with("mouse")));
    while let Ok(event) = studio.events.try_recv() {
        assert!(!matches!(event, NodeEvent::RemoteInputRequested { .. }), "nobody is asked");
    }
}

/// A phone's app has no use for it, and a PC doesn't take it from one.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_cannot_send_a_pcs_mouse() {
    let mut pc =
        device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_CAPTURE_PC, INPUT_INJECT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let mouse = MirrorMouse { x: 0.5, y: 0.5, buttons: 1, dx: 0.0, dy: 0.0 };
    // A PC never sends it to a phone either.
    assert!(matches!(pc.node.mirror_mouse(phone.node.device_id(), mouse).await, Err(Error::Unsupported)));
    pc.node.set_device_toggle(phone.node.device_id(), PC_MIRROR_TOGGLE, true).unwrap();
    pc.node.set_device_toggle(phone.node.device_id(), "remote_input", true).unwrap();
    phone.node.mirror_mouse(pc.node.device_id(), mouse).await.unwrap();
    // Nothing to wait on for a move that must not come: give it time to.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(pc.platform.mirror_asks.lock().unwrap().iter().all(|a| !a.starts_with("mouse")));
}

/// Stopping a PC's own share clears its outgoing mirror entry so a later
/// reverse-direction view is not torn down when this PC turns its own share
/// switch off (and so the link is not prevented from resting).
#[tokio::test(flavor = "multi_thread")]
async fn stopping_a_pcs_own_share_clears_outgoing_mirror_state() {
    let (mut laptop, mut studio) = two_pcs().await;
    let (laptop_id, studio_id) = (laptop.node.device_id(), studio.node.device_id());
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, true).unwrap();
    laptop.node.set_device_toggle(studio_id, PC_SCREEN_TOGGLE, true).unwrap();

    // Studio shares its screen with Laptop, then Studio ends the share itself.
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Starting);
    let stream = show(&studio, &mut laptop).await;
    studio.node.mirror_stop(laptop_id, MIRROR_SCREEN).await;
    drop(stream);
    wait_for(&mut laptop, "Laptop sees Studio's share end", |e| {
        matches!(e, NodeEvent::Mirroring { on: false, .. }).then_some(())
    })
    .await;
    // Wait for Laptop's deferred platform stop callback from Studio's stop before
    // clearing `mirror_asks`, so it cannot arrive after the clear under load.
    eventually("Laptop processed Studio's stop", || {
        laptop.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0")
    })
    .await;

    // Later, Studio views Laptop's screen and turns its own PC_SCREEN_TOGGLE off.
    // Studio is only looking now, so Laptop must not receive a stop.
    assert_eq!(ask(&studio, &laptop, screen()).await.unwrap(), PcViewAnswer::Starting);
    let _reverse_stream = show(&laptop, &mut studio).await;
    laptop.platform.mirror_asks.lock().unwrap().clear();
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, false).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !laptop.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0"),
        "stale outgoing mirror entry on Studio must not stop its own view of Laptop"
    );

    laptop.node.shutdown().await;
    studio.node.shutdown().await;
}

/// A prompt-approved PC share that ends through capture failure (closing the
/// stream and sending `pc_capture_failed`, without `MIRROR_STOP` from the
/// viewer) clears its outgoing mirror entry so a later reverse-direction view
/// is not torn down when this PC turns its own share switch off.
#[tokio::test(flavor = "multi_thread")]
async fn prompt_approved_pc_share_capture_failure_clears_outgoing_mirror_state() {
    let (mut laptop, mut studio) = two_pcs().await;
    let (laptop_id, studio_id) = (laptop.node.device_id(), studio.node.device_id());
    laptop.node.set_device_toggle(studio_id, PC_SCREEN_TOGGLE, true).unwrap();

    // Prompt-approved share opens, then fails capture without MIRROR_STOP.
    assert_eq!(ask(&laptop, &studio, screen()).await.unwrap(), PcViewAnswer::Asking);
    studio.node.set_pc_mirror_session_allowed(laptop_id, true);
    let failed_stream = show(&studio, &mut laptop).await;
    failed_stream.close();
    drop(failed_stream);
    studio.node.mirror_notice(laptop_id, MIRROR_SCREEN, MIRROR_NOTICE_PC_CAPTURE_FAILED).await.unwrap();
    wait_for(&mut laptop, "Laptop hears capture failed", |e| {
        matches!(
            e,
            NodeEvent::MirrorNotice { code, .. } if code == MIRROR_NOTICE_PC_CAPTURE_FAILED
        )
        .then_some(())
    })
    .await;
    // One-time permission expires after capture ends.
    studio.node.set_pc_mirror_session_allowed(laptop_id, false);

    // Studio now views Laptop and turns its own PC_SCREEN_TOGGLE off; Studio
    // is only looking, so Laptop must not receive a stop.
    assert_eq!(ask(&studio, &laptop, screen()).await.unwrap(), PcViewAnswer::Starting);
    let _reverse_stream = show(&laptop, &mut studio).await;
    laptop.platform.mirror_asks.lock().unwrap().clear();
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, false).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !laptop.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0"),
        "prompt-approved share ended by capture failure must not leave stale outgoing mirror state"
    );

    laptop.node.shutdown().await;
    studio.node.shutdown().await;
}

/// Closing an older PC share stream after a replacement stream has opened must
/// not clear the replacement share's outgoing mirror entry.
#[tokio::test(flavor = "multi_thread")]
async fn replacing_pc_share_stream_preserves_outgoing_mirror_state() {
    let (mut laptop, mut studio) = two_pcs().await;
    let (laptop_id, studio_id) = (laptop.node.device_id(), studio.node.device_id());
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, true).unwrap();
    laptop.node.set_device_toggle(studio_id, PC_SCREEN_TOGGLE, true).unwrap();

    // Studio views Laptop so `only_looks` would trigger if Studio's outgoing
    // mirror entry were mistakenly cleared.
    assert_eq!(ask(&studio, &laptop, screen()).await.unwrap(), PcViewAnswer::Starting);
    let reverse_stream = show(&laptop, &mut studio).await;

    // Studio opens a stream to Laptop and replaces it before closing the first.
    let first_stream = show(&studio, &mut laptop).await;
    let replacement_stream = show(&studio, &mut laptop).await;
    first_stream.close();
    drop(first_stream);
    tokio::time::sleep(Duration::from_millis(100)).await;

    // Turning PC_SCREEN_TOGGLE off must still stop Studio's active outgoing share.
    studio.platform.mirror_asks.lock().unwrap().clear();
    studio.node.set_device_toggle(laptop_id, PC_SCREEN_TOGGLE, false).unwrap();
    eventually("Studio stops active replacement share", || {
        studio.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0")
    })
    .await;
    drop(replacement_stream);
    drop(reverse_stream);

    laptop.node.shutdown().await;
    studio.node.shutdown().await;
}
