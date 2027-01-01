// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_can_only_list_and_view_windows_from_a_pc_that_shares_its_screen() {
    use nectarlink_core::{MIRROR_CAPTURE, MIRROR_SCREEN, MIRROR_WINDOWS, MirrorStart, PC_MIRROR_TOGGLE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_WINDOWS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let phone_id = phone.node.device_id();
    let options = MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        window: Some("123:456:789".into()),
        notification_key: None,
        app_user: None,
        no_prompt: false,
        camera: false,
        monitor: None,
        continue_open: false,
        run: None,
    };

    let denied = with_timeout("list without consent", phone.node.mirror_windows(pc_id)).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");
    let denied = with_timeout("view without consent", phone.node.mirror_start(pc_id, options.clone())).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");

    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    assert_eq!(
        phone.node.capabilities(pc_id).unwrap().state("mirror.windows"),
        Some(FeatureState::Available)
    );
    let windows = with_timeout("list windows", phone.node.mirror_windows(pc_id)).await.unwrap();
    assert_eq!(windows, pc.platform.mirror_windows(true));
    with_timeout("view a window", phone.node.mirror_start(pc_id, options.clone())).await.unwrap();
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280"]);

    let mut old_pc = device_with("Laptop", DeviceKind::Desktop, &[MIRROR_CAPTURE]).await;
    pair_qr(&mut old_pc, &mut phone).await;
    let old_id = old_pc.node.device_id();
    old_pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    assert_ne!(
        phone.node.capabilities(old_id).unwrap().state("mirror.windows"),
        Some(FeatureState::Available)
    );
    assert!(with_timeout("no window support", phone.node.mirror_windows(old_id)).await.unwrap().is_empty());
    assert!(
        with_timeout("no fallback to the full screen", phone.node.mirror_start(old_id, options))
            .await
            .is_err()
    );
    assert!(old_pc.platform.mirror_asks.lock().unwrap().is_empty());
}

/// A phone views a PC's webcam instead of its screen: only from a PC that
/// offers `mirror.camera` and shares its screen with that phone.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_views_the_pcs_webcam_only_from_a_pc_that_offers_it() {
    use nectarlink_core::{
        MIRROR_CAMERA, MIRROR_CAPTURE, MIRROR_SCREEN, MirrorStart, PC_CAMERA_TOGGLE, PC_MIRROR_TOGGLE,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_CAMERA]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let phone_id = phone.node.device_id();
    let options = MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        window: None,
        notification_key: None,
        app_user: None,
        no_prompt: false,
        camera: true,
        monitor: None,
        continue_open: false,
        run: None,
    };

    let denied =
        with_timeout("camera without consent", phone.node.mirror_start(pc_id, options.clone())).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");

    // Sharing the screen doesn't share the webcam: it has its own permission.
    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    let denied =
        with_timeout("camera with the screen allowed", phone.node.mirror_start(pc_id, options.clone())).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");

    pc.node.set_device_toggle(phone_id, PC_CAMERA_TOGGLE, true).unwrap();
    assert!(phone.node.peer_offers(pc_id, MIRROR_CAMERA));
    // The phone's app shows the webcam card from the capability matrix.
    assert_eq!(phone.node.capabilities(pc_id).unwrap().state("mirror.camera"), Some(FeatureState::Available));
    with_timeout("view the webcam", phone.node.mirror_start(pc_id, options.clone())).await.unwrap();
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280"]);

    // The screen's permission turned off leaves the webcam view running.
    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, false).unwrap();
    // Nothing to wait on for a stop that must not come: give it time to.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280"]);

    // Each one-time allow ends with its own view: stopping the webcam keeps the screen's.
    pc.node.set_device_toggle(phone_id, PC_CAMERA_TOGGLE, false).unwrap();
    pc.node.set_pc_mirror_session_allowed(phone_id, true);
    pc.node.set_pc_camera_session_allowed(phone_id, true);
    with_timeout("view the webcam once", phone.node.mirror_start(pc_id, options.clone())).await.unwrap();
    with_timeout("stop the webcam", phone.node.mirror_stop(pc_id, MIRROR_SCREEN)).await;
    eventually("the PC stops", || pc.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0"))
        .await;
    let again = with_timeout("the webcam again", phone.node.mirror_start(pc_id, options.clone())).await;
    assert!(matches!(again, Err(Error::Denied)), "{again:?}");
    let screen = MirrorStart { camera: false, ..options.clone() };
    with_timeout("the screen, still allowed once", phone.node.mirror_start(pc_id, screen.clone()))
        .await
        .unwrap();

    // The PC's Allow starts the webcam itself (the phone doesn't ask again):
    // the phone's stop still ends the webcam's one-time allow, not the screen's.
    pc.node.set_pc_camera_session_allowed(phone_id, true);
    pc.node.set_pc_camera_view(phone_id, true);
    with_timeout("stop the webcam the PC allowed", phone.node.mirror_stop(pc_id, MIRROR_SCREEN)).await;
    eventually("the PC stops again", || {
        pc.platform.mirror_asks.lock().unwrap().iter().filter(|a| *a == "stop 0").count() >= 2
    })
    .await;
    let again = with_timeout("the webcam once more", phone.node.mirror_start(pc_id, options.clone())).await;
    assert!(matches!(again, Err(Error::Denied)), "{again:?}");
    with_timeout("the screen, allowed once still", phone.node.mirror_start(pc_id, screen)).await.unwrap();

    // Switching from the screen to the webcam ends the screen's one-time allow.
    pc.node.set_pc_camera_session_allowed(phone_id, true);
    with_timeout("the webcam after the screen", phone.node.mirror_start(pc_id, options.clone()))
        .await
        .unwrap();
    with_timeout("stop the webcam", phone.node.mirror_stop(pc_id, MIRROR_SCREEN)).await;
    eventually("the PC stops a third time", || {
        pc.platform.mirror_asks.lock().unwrap().iter().filter(|a| *a == "stop 0").count() >= 3
    })
    .await;
    let screen = MirrorStart { camera: false, ..options.clone() };
    let again = with_timeout("the screen again", phone.node.mirror_start(pc_id, screen)).await;
    assert!(matches!(again, Err(Error::Denied)), "{again:?}");

    // A PC without a webcam to share says so before asking: no prompt, no screen instead.
    let mut old_pc = device_with("Laptop", DeviceKind::Desktop, &[MIRROR_CAPTURE]).await;
    pair_qr(&mut old_pc, &mut phone).await;
    assert_ne!(
        phone.node.capabilities(old_pc.node.device_id()).unwrap().state("mirror.camera"),
        Some(FeatureState::Available)
    );
    let refused = with_timeout("no camera", phone.node.mirror_start(old_pc.node.device_id(), options)).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    assert!(old_pc.platform.mirror_asks.lock().unwrap().is_empty());
}

/// A phone viewing a PC lists its screens and picks one (#442): only from a
/// PC that offers `mirror.displays` and shares its screen with that phone.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_picks_which_of_the_pcs_screens_it_views() {
    use nectarlink_core::{MIRROR_CAPTURE, MIRROR_DISPLAYS, MIRROR_SCREEN, MirrorStart, PC_MIRROR_TOGGLE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_DISPLAYS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let phone_id = phone.node.device_id();

    // Not while the PC doesn't share its screen with this phone.
    let refused =
        with_timeout("displays before sharing", phone.node.mirror_displays_with_previews(pc_id, true)).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");
    assert!(pc.platform.display_asks.lock().unwrap().is_empty());

    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    let displays = with_timeout("displays", phone.node.mirror_displays(pc_id)).await.unwrap();
    assert_eq!(*pc.platform.display_asks.lock().unwrap(), [phone_id]);
    assert_eq!(
        displays.iter().map(|d| (d.id, d.width, d.primary)).collect::<Vec<_>>(),
        [(0, 1920, true), (1, 2560, false)]
    );
    assert!(displays.iter().all(|display| display.preview.is_empty()));
    let previews = with_timeout("display previews", phone.node.mirror_displays_with_previews(pc_id, true))
        .await
        .unwrap();
    assert!(previews.iter().all(|display| display.preview == [17]));

    let second = MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: MIRROR_SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: Some(1),
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
        monitor: None,
        continue_open: false,
        run: None,
    };
    with_timeout("view the second screen", phone.node.mirror_start(pc_id, second)).await.unwrap();
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280 on screen 1"]);

    // A PC that doesn't list its screens: none, and nothing asked.
    let mut other = device_with("Laptop", DeviceKind::Desktop, &[MIRROR_CAPTURE]).await;
    pair_qr(&mut other, &mut phone).await;
    let none = with_timeout("no displays", phone.node.mirror_displays(other.node.device_id())).await.unwrap();
    assert!(none.is_empty());
}

/// A phone uses a PC's new screen as a monitor (#1908): with the same yes as viewing it, and only
/// from a PC that offers one. Any other is never asked, so its own screen isn't shown instead.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_is_a_monitor_only_for_a_pc_that_offers_it() {
    use nectarlink_core::{
        MIRROR_CAPTURE, MIRROR_MONITOR, MIRROR_MONITOR_PHONE, MIRROR_NOTICE_PC_NO_MONITOR, MIRROR_SCREEN,
        MIRROR_VIEW, MirrorMonitor, MirrorStart, PC_MIRROR_TOGGLE,
    };

    let upright = MirrorStart {
        max_size: 1560,
        fps: 30,
        bitrate: 4_000_000,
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
        monitor: Some(MirrorMonitor { width: 720, height: 1560 }),
        continue_open: false,
        run: None,
    };
    let offers = &[MIRROR_CAPTURE, MIRROR_MONITOR, MIRROR_MONITOR_PHONE];
    let mut pc = device_with("Desktop", DeviceKind::Desktop, offers).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // The PC's user says yes first, as for its screen.
    let refused = with_timeout("before a yes", phone.node.mirror_start(pc_id, upright.clone())).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");
    assert!(pc.platform.mirror_asks.lock().unwrap().is_empty());
    let asked = wait_for(&mut pc, "the question", |e| match e {
        NodeEvent::PcMirrorRequested { options, .. } => Some(options.monitor),
        _ => None,
    })
    .await;
    assert_eq!(asked, upright.monitor, "a yes starts the monitor, not the PC's own screen");

    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    with_timeout("upright", phone.node.mirror_start(pc_id, upright.clone())).await.unwrap();
    // Turned while it's in use.
    let sideways =
        MirrorStart { monitor: Some(MirrorMonitor { width: 1560, height: 720 }), ..upright.clone() };
    with_timeout("sideways", phone.node.mirror_start(pc_id, sideways)).await.unwrap();
    assert_eq!(
        *pc.platform.mirror_asks.lock().unwrap(),
        ["start 1560 as a 720x1560 monitor", "start 1560 as a 1560x720 monitor"]
    );
    pc.node.mirror_notice(phone_id, MIRROR_SCREEN, MIRROR_NOTICE_PC_NO_MONITOR).await.unwrap();
    wait_for(&mut phone, "no monitor", |e| {
        matches!(e, NodeEvent::MirrorNotice { code, .. } if code == MIRROR_NOTICE_PC_NO_MONITOR).then_some(())
    })
    .await;

    // 0.1.9 serves another PC only.
    let mut older = device_with("Laptop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_MONITOR]).await;
    pair_qr(&mut older, &mut phone).await;
    older.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    let refused = with_timeout("an older PC", phone.node.mirror_start(older.node.device_id(), upright)).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    assert!(older.platform.mirror_asks.lock().unwrap().is_empty());
}

/// Sound on phone: a phone viewing a PC's screen asks for its sound too, and
/// gets it from a PC that sends it (`mirror.capture.sound`). An older PC is
/// asked for the screen alone, as before.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_viewing_a_pc_asks_for_its_sound_only_where_it_is_sent() {
    use nectarlink_core::{
        MIRROR_CAPTURE, MIRROR_CAPTURE_SOUND, MIRROR_SCREEN, MirrorStart, PC_MIRROR_TOGGLE,
    };

    let view = |audio: bool| MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio,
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
    };

    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_CAPTURE_SOUND]).await;
    pair_qr(&mut pc, &mut phone).await;
    pc.node.set_device_toggle(phone.node.device_id(), PC_MIRROR_TOGGLE, true).unwrap();
    let pc_id = pc.node.device_id();

    with_timeout("view with sound", phone.node.mirror_start(pc_id, view(true))).await.unwrap();
    with_timeout("view without", phone.node.mirror_start(pc_id, view(false))).await.unwrap();
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280 with sound", "start 1280"]);

    // A PC from before Sound on phone: the screen alone, never refused for it.
    let mut older = device_with("Laptop", DeviceKind::Desktop, &[MIRROR_CAPTURE]).await;
    pair_qr(&mut older, &mut phone).await;
    older.node.set_device_toggle(phone.node.device_id(), PC_MIRROR_TOGGLE, true).unwrap();
    with_timeout("older PC", phone.node.mirror_start(older.node.device_id(), view(true))).await.unwrap();
    assert_eq!(*older.platform.mirror_asks.lock().unwrap(), ["start 1280"]);

    pc.node.shutdown().await;
    older.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ordered_pc_mirror_control_waits_for_stop_before_restarting() {
    pc_mirror_stop_with_concurrent_requests(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn default_pc_mirror_control_still_acknowledges_a_stop_without_waiting() {
    pc_mirror_stop_with_concurrent_requests(false).await;
}

async fn pc_mirror_stop_with_concurrent_requests(ordered: bool) {
    use nectarlink_core::{
        MIRROR_CAPTURE, MIRROR_DISPLAYS, MIRROR_SCREEN, MIRROR_VIEW, MirrorStart, PC_MIRROR_TOGGLE,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_DISPLAYS]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIRROR_VIEW]).await;
    pc.platform.ordered_pc_mirror_control.store(ordered, std::sync::atomic::Ordering::Relaxed);
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();

    let options = MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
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
    };
    with_timeout("first screen start", phone.node.mirror_start(pc_id, options.clone())).await.unwrap();
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, resume) = std::sync::mpsc::channel();
    *pc.platform.mirror_stop_pause.lock().unwrap() = Some((entered, resume));
    let stop = tokio::spawn({
        let node = phone.node.clone();
        async move { node.mirror_stop(pc_id, MIRROR_SCREEN).await }
    });
    with_timeout("stop enters the platform callback", waiting).await.unwrap();

    let mut restart = std::pin::pin!(phone.node.mirror_start(pc_id, options));
    if ordered {
        assert!(
            tokio::time::timeout(Duration::from_millis(100), &mut restart).await.is_err(),
            "restart must not overtake stop"
        );
        assert!(!stop.is_finished(), "OK must wait for the platform to stop");
        assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280"]);
        release.send(()).unwrap();
        with_timeout("restart after stop", &mut restart).await.unwrap();
        with_timeout("stop reply", stop).await.unwrap();
        assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280", "stop 0", "start 1280"]);
    } else {
        // The old path answers while the callback is still waiting. Offering
        // mirror.displays (as Windows does) must not select the new path.
        tokio::time::timeout(Duration::from_secs(5), stop)
            .await
            .expect("the default path answers before the stop callback finishes")
            .unwrap();
        with_timeout("background restart", &mut restart).await.unwrap();
        assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280", "start 1280"]);
        release.send(()).unwrap();
    }

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reverse_mirror_requires_pc_consent_and_remote_input_toggle() {
    use nectarlink_core::{
        MIRROR_CAPTURE, MIRROR_INPUT, MIRROR_SCREEN, MirrorConfig, MirrorInput, MirrorSend, MirrorStart,
        PC_MIRROR_TOGGLE, PacketKind, TouchAction,
    };
    use std::sync::atomic::Ordering;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_INPUT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let options = MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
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
    };

    // (a) A paired phone calling `mirror_start` against a PC is denied by default
    // (`pc_mirror` is false by default), and emits `NodeEvent::PcMirrorRequested` on the PC.
    let denied_default = phone.node.mirror_start(pc_id, options.clone()).await;
    assert!(
        matches!(denied_default, Err(Error::Denied)),
        "expected Denied by default, got {denied_default:?}"
    );
    let prompt_opts = wait_for(&mut pc, "pc mirror consent prompt event", |e| match e {
        NodeEvent::PcMirrorRequested { device, options } if *device == phone_id => Some(options.clone()),
        _ => None,
    })
    .await;
    assert_eq!(prompt_opts.max_size, 1280);
    assert!(pc.platform.mirror_asks.lock().unwrap().is_empty());

    // Opening a PC mirror stream from the PC while `pc_mirror` is off is also denied.
    assert!(matches!(pc.node.mirror_open(phone_id).await, Err(Error::Denied)));

    // (b) Even after enabling `pc_mirror` on the PC, if the platform consent hook
    // (`Platform::mirror_requested`) rejects, `mirror_start` is denied.
    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    pc.platform.mirror_reject.store(true, Ordering::SeqCst);
    let declined = phone.node.mirror_start(pc_id, options.clone()).await;
    assert!(
        matches!(declined, Err(Error::Denied)),
        "expected Denied when consent hook rejects, got {declined:?}"
    );
    // That's no question the PC's user could still answer, and the phone hears so.
    wait_for(&mut phone, "the PC can't show it", |e| {
        matches!(e, NodeEvent::MirrorNotice { device, session: MIRROR_SCREEN, code }
            if *device == pc_id && code == nectarlink_core::MIRROR_NOTICE_PC_CAPTURE_FAILED)
        .then_some(())
    })
    .await;
    assert!(pc.platform.mirror_asks.lock().unwrap().is_empty());

    // Once both `pc_mirror` is enabled on the PC AND the platform consent hook approves,
    // `mirror_start` succeeds and the PC streams frames to the phone.
    pc.platform.mirror_reject.store(false, Ordering::SeqCst);
    with_timeout("mirror_start after toggle + consent", phone.node.mirror_start(pc_id, options.clone()))
        .await
        .unwrap();
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["start 1280"]);

    let stream = Arc::new(with_timeout("pc mirror_open", pc.node.mirror_open(phone_id)).await.unwrap());
    let cfg = MirrorConfig {
        codec: "h264".into(),
        width: 1280,
        height: 720,
        session: MIRROR_SCREEN,
        display: None,
    };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, cfg.to_cbor()),
            sender.send(PacketKind::Keyframe, 100, vec![9u8; 4096]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    wait_for(&mut phone, "phone mirroring on", |e| {
        matches!(e, NodeEvent::Mirroring { on: true, .. }).then_some(())
    })
    .await;

    // (c) `remote_input` is the PC's to decide: the phone has no such switch of its
    // own, so with it off on the PC the input is refused there and the PC asks.
    let touch = MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 0.5, pointer: 0 };
    phone.node.mirror_input(pc_id, MIRROR_SCREEN, touch.clone()).await.unwrap();
    wait_for(&mut pc, "pc remote input prompt event", |e| match e {
        NodeEvent::RemoteInputRequested { device } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(
        *pc.platform.mirror_asks.lock().unwrap(),
        ["start 1280"],
        "PC must refuse to inject mirror_input while remote_input is off on PC"
    );

    // Once the PC also enables `remote_input`, `mirror_input` succeeds.
    pc.node.set_device_toggle(phone_id, "remote_input", true).unwrap();
    with_timeout("mirror_input with remote_input on", phone.node.mirror_input(pc_id, MIRROR_SCREEN, touch))
        .await
        .unwrap();
    eventually("both mirror asks", || pc.platform.mirror_asks.lock().unwrap().len() >= 2).await;
    assert_eq!(pc.platform.mirror_asks.lock().unwrap().len(), 2);

    phone.node.mirror_stop(pc_id, MIRROR_SCREEN).await;
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}
