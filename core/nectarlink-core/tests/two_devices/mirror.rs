// SPDX-License-Identifier: MPL-2.0

use super::*;

/// The phone's sound as Opus (#1043): a PC that offers mirror.audio.opus
/// decodes it, and its app gets PCM as before.
#[tokio::test(flavor = "multi_thread")]
async fn the_phone_sound_sent_as_opus_plays_as_pcm() {
    use nectarlink_core::{MirrorSend, PacketKind};
    let sound_only = nectarlink_core::MirrorStart {
        max_size: 0,
        fps: 0,
        bitrate: 0,
        audio: true,
        session: 0,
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
    let mut pc = device_with(
        "Desktop",
        DeviceKind::Desktop,
        &[nectarlink_core::MIRROR_LISTEN, nectarlink_core::MIRROR_AUDIO_OPUS],
    )
    .await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[
            nectarlink_core::MIRROR_CAPTURE,
            nectarlink_core::MIRROR_AUDIO_PLAYBACK,
            nectarlink_core::MIRROR_SOUND,
        ],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    assert!(
        phone.node.peer_offers(pc_id, nectarlink_core::MIRROR_AUDIO_OPUS),
        "the phone sees the PC can take Opus"
    );
    with_timeout("start", pc.node.mirror_start(phone_id, sound_only)).await.unwrap();

    let sound = Arc::new(with_timeout("open sound", phone.node.mirror_open_audio(pc_id)).await.unwrap());
    let format = nectarlink_core::MirrorAudioConfig {
        codec: nectarlink_core::MIRROR_OPUS.into(),
        rate: 48_000,
        channels: 2,
    };
    let sender = sound.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, format.to_cbor()),
            // 20 ms of stereo silence in Opus (CELT, fullband): 3 bytes.
            sender.send(PacketKind::Frame, 20_000, vec![0xFC, 0xFF, 0xFE]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    let screen = pc.platform.screen.clone();
    eventually("the packets on screen", || screen.got.lock().unwrap().len() >= 2).await;
    // The app gets 48 kHz stereo PCM: 960 sample frames, 3,840 bytes.
    assert_eq!(*screen.got.lock().unwrap(), ["sound 48000 Hz x2", "sound 20000 3840"]);
    pc.node.mirror_stop(phone_id, 0).await;
}

/// A PC that doesn't offer mirror.audio.opus (an older app, or a build
/// without the decoder) and gets an Opus config anyway ends the sound as a
/// format it can't play: its app hears the sound ended, and gets no format.
#[tokio::test(flavor = "multi_thread")]
async fn opus_sound_to_a_pc_that_doesnt_offer_it_ends_as_bad_format() {
    use nectarlink_core::PacketKind;
    let sound_only = nectarlink_core::MirrorStart {
        max_size: 0,
        fps: 0,
        bitrate: 0,
        audio: true,
        session: 0,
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
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_LISTEN]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[
            nectarlink_core::MIRROR_CAPTURE,
            nectarlink_core::MIRROR_AUDIO_PLAYBACK,
            nectarlink_core::MIRROR_SOUND,
        ],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    assert!(!phone.node.peer_offers(pc_id, nectarlink_core::MIRROR_AUDIO_OPUS), "this PC doesn't take Opus");
    with_timeout("start", pc.node.mirror_start(phone_id, sound_only)).await.unwrap();

    let sound = Arc::new(with_timeout("open sound", phone.node.mirror_open_audio(pc_id)).await.unwrap());
    let format = nectarlink_core::MirrorAudioConfig {
        codec: nectarlink_core::MIRROR_OPUS.into(),
        rate: 48_000,
        channels: 2,
    };
    let sender = sound.clone();
    tokio::task::spawn_blocking(move || {
        let _ = sender.send(PacketKind::Config, 0, format.to_cbor());
        // Whether this one is still queued depends on how soon the PC ends it.
        let _ = sender.send(PacketKind::Frame, 20_000, vec![0xFC, 0xFF, 0xFE]);
    })
    .await
    .unwrap();
    let screen = pc.platform.screen.clone();
    eventually("the first packet on screen", || !screen.got.lock().unwrap().is_empty()).await;
    // Give a wrongly played packet time to show up, then check none did.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let got = screen.got.lock().unwrap().clone();
    assert_eq!(got.first().map(String::as_str), Some("sound ended"), "{got:?}");
    assert!(got.iter().all(|g| !g.starts_with("sound ") || g == "sound ended"), "{got:?}");
}

/// Input and capture failures reach the viewer with their session and code.
#[tokio::test(flavor = "multi_thread")]
async fn mirror_notices_reach_the_viewer_on_both_platforms() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[nectarlink_core::MIRROR_CAPTURE, nectarlink_core::MIRROR_VIEW],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    with_timeout("notice", phone.node.mirror_notice(pc_id, 2, nectarlink_core::MIRROR_NOTICE_INPUT_BLOCKED))
        .await
        .unwrap();
    let (device, session, code) = wait_for(&mut pc, "the notice", |e| match e {
        NodeEvent::MirrorNotice { device, session, code } => Some((*device, *session, code.clone())),
        _ => None,
    })
    .await;
    assert_eq!((device, session, code.as_str()), (phone_id, 2, nectarlink_core::MIRROR_NOTICE_INPUT_BLOCKED));

    with_timeout(
        "PC capture failure",
        pc.node.mirror_notice(
            phone_id,
            nectarlink_core::MIRROR_SCREEN,
            nectarlink_core::MIRROR_NOTICE_PC_CAPTURE_FAILED,
        ),
    )
    .await
    .unwrap();
    let (device, session, code) = wait_for(&mut phone, "the notice", |e| match e {
        NodeEvent::MirrorNotice { device, session, code } => Some((*device, *session, code.clone())),
        _ => None,
    })
    .await;
    assert_eq!(
        (device, session, code.as_str()),
        (pc_id, nectarlink_core::MIRROR_SCREEN, nectarlink_core::MIRROR_NOTICE_PC_CAPTURE_FAILED)
    );
}

/// Each packet is reported back to the sender, and well past what a device
/// from before reports reads (64 bytes): the stream carries on.
#[tokio::test(flavor = "multi_thread")]
async fn a_video_stream_outlasts_its_reports() {
    use nectarlink_core::{MirrorSend, PacketKind};

    let pc_offers = [nectarlink_core::MIRROR_VIEW];
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &pc_offers).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let options = nectarlink_core::MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: 0,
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
    with_timeout("start", pc.node.mirror_start(phone_id, options)).await.unwrap();
    let stream = Arc::new(with_timeout("open", phone.node.mirror_open(pc_id)).await.unwrap());
    let config = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 1280,
        height: 720,
        session: 0,
        display: None,
    };
    let sender = stream.clone();
    tokio::task::spawn_blocking(move || {
        assert_eq!(sender.send(PacketKind::Config, 0, config.to_cbor()), MirrorSend::Queued);
        assert_eq!(sender.send(PacketKind::Keyframe, 0, vec![0; 2_000]), MirrorSend::Queued);
    })
    .await
    .unwrap();
    wait_for(&mut pc, "showing", |e| matches!(e, NodeEvent::Mirroring { on: true, .. }).then_some(())).await;

    let screen = pc.platform.screen.clone();
    let packets = 300u64;
    let sender = stream.clone();
    tokio::task::spawn_blocking(move || {
        for time in 1..=packets {
            while sender.send(PacketKind::Frame, time, vec![0; 500]) != MirrorSend::Queued {
                assert!(!sender.is_closed(), "the stream ended at {time}");
                sender.send(PacketKind::Keyframe, time, vec![0; 500]);
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    })
    .await
    .unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    let last = format!("frame {packets} 500");
    while !screen.got.lock().unwrap().contains(&last) && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(screen.got.lock().unwrap().contains(&last), "the last frame arrives");
    // How fast the link is isn't checked: on a machine that stalls, the video rightly waits.
    assert!(!stream.is_closed());
}

#[tokio::test(flavor = "multi_thread")]
async fn mirror_open_waits_for_a_connection_that_is_coming_back() {
    let pc_offers = [nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_LISTEN];
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &pc_offers).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    // The PC drops off right after asking for the screen.
    pc.node.shutdown().await;
    wait_for(&mut phone, "pc offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;

    // If it stays away, opening gives up after a while instead of hanging.
    let started = std::time::Instant::now();
    let gone = with_timeout("open while away", phone.node.mirror_open(pc_id)).await;
    assert!(matches!(gone, Err(Error::Offline)), "{:?}", gone.err());
    assert!(started.elapsed() >= Duration::from_secs(5), "waits for the PC first");

    // If it comes back meanwhile, the stream opens on the new connection.
    let TestDevice { node: old_pc, dir, .. } = pc;
    drop(old_pc);
    let (opened, _pc) =
        tokio::join!(with_timeout("open while reconnecting", phone.node.mirror_open(pc_id)), async {
            // The PC comes back while the phone is already waiting for it.
            tokio::time::sleep(Duration::from_millis(500)).await;
            let pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
            let mut caps = vec!["media.control".to_owned()];
            caps.extend(pc_offers.iter().map(|c| (*c).to_owned()));
            pc.node.update_power(PowerLevel::NotApplicable, caps).await;
            pc
        });
    assert!(opened.is_ok(), "opens once the PC is back: {:?}", opened.err());
}

/// The phone's sound volume on the PC (#577) goes both ways: the PC's slider
/// to the phone, the phone's volume keys to the PC. Only between devices that
/// both offer it.
#[tokio::test(flavor = "multi_thread")]
async fn the_phone_sound_volume_is_shared_both_ways() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VOLUME]).await;
    let mut old_phone = device_with("Old phone", DeviceKind::Phone, &[nectarlink_core::MIRROR_SOUND]).await;
    pair_qr(&mut pc, &mut old_phone).await;
    let old_id = old_phone.node.device_id();
    let refused = pc.node.mirror_volume(old_id, 50).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");

    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[nectarlink_core::MIRROR_SOUND, nectarlink_core::MIRROR_VOLUME],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    // Until each side has the other's capabilities.
    let deadline = tokio::time::Instant::now() + WAIT;
    while pc.node.mirror_volume(phone_id, 70).await.is_err()
        || phone.node.mirror_volume(pc_id, 40).await.is_err()
    {
        assert!(tokio::time::Instant::now() < deadline, "capabilities never arrived");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(phone.node.mirror_volume(pc_id, 101).await.is_err(), "over 100 is never sent");
    let deadline = tokio::time::Instant::now() + WAIT;
    while !(pc.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "volume 40")
        && phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "volume 70"))
    {
        assert!(tokio::time::Instant::now() < deadline, "the volume never arrived");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!pc.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "volume 101"));

    // Mirroring off for the PC: the phone keeps its keys to itself.
    phone.node.set_device_toggle(pc_id, "mirroring", false).unwrap();
    assert!(matches!(phone.node.mirror_volume(pc_id, 30).await, Err(Error::Denied)));
}

/// The phone's sound on its own (#94): the PC asks for the sound alone, the
/// phone gets that request, and its sound stream plays without any video. A
/// phone that doesn't offer it is never asked to share its screen instead.
#[tokio::test(flavor = "multi_thread")]
async fn the_phone_sound_plays_on_the_pc_without_its_screen() {
    use nectarlink_core::{MirrorSend, PacketKind};
    let sound_only = nectarlink_core::MirrorStart {
        max_size: 0,
        fps: 0,
        bitrate: 0,
        audio: true,
        session: 0,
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

    // An older phone: no mirror.sound, so the request is refused, not
    // turned into screen sharing.
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_LISTEN]).await;
    let mut old_phone = device_with(
        "Old phone",
        DeviceKind::Phone,
        &[nectarlink_core::MIRROR_CAPTURE, nectarlink_core::MIRROR_AUDIO_PLAYBACK],
    )
    .await;
    pair_qr(&mut pc, &mut old_phone).await;
    let refused = with_timeout(
        "start on an old phone",
        pc.node.mirror_start(old_phone.node.device_id(), sound_only.clone()),
    )
    .await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    assert!(old_phone.platform.mirror_asks.lock().unwrap().is_empty(), "the old phone was never asked");

    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[
            nectarlink_core::MIRROR_CAPTURE,
            nectarlink_core::MIRROR_AUDIO_PLAYBACK,
            nectarlink_core::MIRROR_SOUND,
        ],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    with_timeout("start", pc.node.mirror_start(phone_id, sound_only)).await.unwrap();
    assert_eq!(*phone.platform.mirror_asks.lock().unwrap(), ["start 0 with sound, sound only"]);

    // The phone sends only its sound.
    let sound = Arc::new(with_timeout("open sound", phone.node.mirror_open_audio(pc_id)).await.unwrap());
    let format = nectarlink_core::MirrorAudioConfig {
        codec: nectarlink_core::MIRROR_PCM.into(),
        rate: 48_000,
        channels: 2,
    };
    let sender = sound.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, format.to_cbor()),
            sender.send(PacketKind::Frame, 10_000, vec![0; 1_920]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    let screen = pc.platform.screen.clone();
    eventually("the packets on screen", || screen.got.lock().unwrap().len() >= 2).await;
    assert_eq!(
        *screen.got.lock().unwrap(),
        ["sound 48000 Hz x2", "sound 10000 1920"],
        "sound, and no picture"
    );

    // Turning it off: the phone hears it, and the sound stream ends.
    pc.node.mirror_stop(phone_id, 0).await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while !phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0")
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0"));
    let deadline = tokio::time::Instant::now() + WAIT;
    while !screen.got.lock().unwrap().iter().any(|g| g == "sound ended")
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(screen.got.lock().unwrap().iter().any(|g| g == "sound ended"));
}

/// The phone's sound goes to a PC once: a second stream ends the first. And
/// turning mirroring off for the PC ends the stream in the core itself,
/// whatever the phone's app does with it.
#[tokio::test(flavor = "multi_thread")]
async fn the_phone_sends_its_sound_once_and_not_after_it_was_turned_off() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_LISTEN]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[
            nectarlink_core::MIRROR_CAPTURE,
            nectarlink_core::MIRROR_AUDIO_PLAYBACK,
            nectarlink_core::MIRROR_SOUND,
        ],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    let first = with_timeout("open sound", phone.node.mirror_open_audio(pc_id)).await.unwrap();
    let second = with_timeout("open sound again", phone.node.mirror_open_audio(pc_id)).await.unwrap();
    assert!(first.is_closed(), "the older one ends");
    assert!(!second.is_closed());

    phone.node.set_device_toggle(pc_id, "mirroring", false).unwrap();
    assert!(second.is_closed());
    assert!(matches!(phone.node.mirror_open_audio(pc_id).await, Err(Error::Denied)));
}

/// A PC whose app restarts dials again before the phone sees its old
/// session go (#1613): the new session replaces the old one, with no offline
/// between. What the phone was sending the old app ends then, as it would
/// have had the PC gone offline first. Left running, each restart left
/// another app window's display, encoder and wake lock on the phone.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_restarts_and_dials_again_ends_what_the_phone_sent_its_old_app() {
    let sound_only = nectarlink_core::MirrorStart {
        max_size: 0,
        fps: 0,
        bitrate: 0,
        audio: true,
        session: 0,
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
    let pc_offers = [nectarlink_core::MIRROR_LISTEN];
    let phone_offers = [
        nectarlink_core::MIRROR_CAPTURE,
        nectarlink_core::MIRROR_AUDIO_PLAYBACK,
        nectarlink_core::MIRROR_SOUND,
    ];
    // The restarted PC's dial replaces the old session only when the
    // duplicate tie-break lets it: from the lower ID, it does whichever
    // device dialed the old one. From the higher, a session the phone
    // dialed is kept until it times out.
    let (mut pc, mut phone) = loop {
        let pc = device_with("Desktop", DeviceKind::Desktop, &pc_offers).await;
        let phone = device_with("Pixel", DeviceKind::Phone, &phone_offers).await;
        if pc.node.device_id() < phone.node.device_id() {
            break (pc, phone);
        }
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    };
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    with_timeout("start", pc.node.mirror_start(phone_id, sound_only)).await.unwrap();
    assert_eq!(*phone.platform.mirror_asks.lock().unwrap(), ["start 0 with sound, sound only"]);
    let first = phone.node.session_epoch(&pc_id).expect("connected");
    while phone.events.try_recv().is_ok() {}

    // The old app is gone without a word: its session is still up on the
    // phone, and it never dials again.
    let old_gone = pc.node.hold_at("supervisor.session_ended");
    let TestDevice { node: old_pc, dir, .. } = pc;
    // The app starts again and dials.
    let pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    let mut caps = vec!["media.control".to_owned()];
    caps.extend(pc_offers.iter().map(|c| (*c).to_owned()));
    pc.node.update_power(PowerLevel::NotApplicable, caps).await;
    eventually("the new session replaced the old one", || {
        phone.node.session_epoch(&pc_id).is_some_and(|now| now != first)
    })
    .await;

    eventually("the phone stopped sending to the old app", || {
        phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a == "stop 0")
    })
    .await;
    while let Ok(event) = phone.events.try_recv() {
        assert!(
            !matches!(event, NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if device == pc_id),
            "a replacement, not an offline and a new session"
        );
    }

    old_pc.shutdown().await;
    old_gone.release();
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phone_screen_streams_to_the_pc() {
    use nectarlink_core::{MirrorSend, PacketKind};
    let mut pc = device_with(
        "Desktop",
        DeviceKind::Desktop,
        &[nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_LISTEN],
    )
    .await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[
            nectarlink_core::MIRROR_CAPTURE,
            nectarlink_core::MIRROR_INPUT,
            nectarlink_core::MIRROR_AUDIO_PLAYBACK,
        ],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let options = nectarlink_core::MirrorStart {
        max_size: 1920,
        fps: 60,
        bitrate: 8_000_000,
        audio: true,
        session: 0,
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
    with_timeout("start", pc.node.mirror_start(phone_id, options)).await.unwrap();
    assert_eq!(*phone.platform.mirror_asks.lock().unwrap(), ["start 1920 with sound"]);

    // The user agreed: the phone streams.
    let stream = Arc::new(with_timeout("open", phone.node.mirror_open(pc_id)).await.unwrap());
    let config = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 1080,
        height: 2400,
        session: 0,
        display: None,
    };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Keyframe, 1, vec![0; 90_000]),
            sender.send(PacketKind::Frame, 16_667, vec![0; 4_000]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    wait_for(&mut pc, "showing", |e| matches!(e, NodeEvent::Mirroring { on: true, .. }).then_some(())).await;
    let screen = pc.platform.screen.clone();
    eventually("the packets on screen", || screen.got.lock().unwrap().len() >= 3).await;
    assert_eq!(*screen.got.lock().unwrap(), ["config 1080x2400", "key 1 90000", "frame 16667 4000"]);

    // And its sound, on a stream of its own.
    let sound = Arc::new(with_timeout("open sound", phone.node.mirror_open_audio(pc_id)).await.unwrap());
    let format = nectarlink_core::MirrorAudioConfig {
        codec: nectarlink_core::MIRROR_PCM.into(),
        rate: 48_000,
        channels: 2,
    };
    let sender = sound.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, format.to_cbor()),
            sender.send(PacketKind::Frame, 10_000, vec![0; 1_920]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    eventually("the packets on screen", || screen.got.lock().unwrap().len() >= 5).await;
    assert_eq!(screen.got.lock().unwrap()[3..], ["sound 48000 Hz x2", "sound 10000 1920"]);

    pc.node.mirror_keyframe(phone_id, 0).await;
    pc.node.mirror_power(phone_id, true, true).await.unwrap();
    // Muted on the PC, the sound goes back to the phone.
    pc.node.mirror_sound(phone_id, false).await.unwrap();
    // The PC's mouse on the phone's screen; nonsense never leaves the PC.
    use nectarlink_core::{MirrorInput, TouchAction};
    pc.node
        .mirror_input(
            phone_id,
            0,
            MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 0.25, pointer: 0 },
        )
        .await
        .unwrap();
    pc.node.mirror_input(phone_id, 0, MirrorInput::Key { key: "back".into() }).await.unwrap();
    pc.node.mirror_input(phone_id, 0, MirrorInput::Key { key: "lock".into() }).await.unwrap();
    assert!(pc.node.mirror_input(phone_id, 0, MirrorInput::Key { key: "power".into() }).await.is_err());
    // A second finger goes only to a phone that holds several at once (#739);
    // this one doesn't say it does, so it never hears of one.
    let second = MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 0.5, pointer: 1 };
    assert!(matches!(
        pc.node.mirror_input(phone_id, 0, second).await,
        Err(nectarlink_core::Error::Unsupported)
    ));
    // Nor of a mouse, which it couldn't read (#1856).
    let mouse = MirrorInput::Mouse { x: 0.5, y: 0.5, buttons: 0, dx: 0.0, dy: 0.0, away: false };
    assert!(matches!(
        pc.node.mirror_input(phone_id, 0, mouse).await,
        Err(nectarlink_core::Error::Unsupported)
    ));
    // The PC stops watching: the phone hears it, and its stream closes.
    pc.node.mirror_stop(phone_id, 0).await;
    wait_for(&mut pc, "stopped", |e| matches!(e, NodeEvent::Mirroring { on: false, .. }).then_some(())).await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while !screen.got.lock().unwrap().iter().any(|g| g == "sound ended")
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let got = screen.got.lock().unwrap().clone();
    assert!(got.iter().any(|g| g == "ended") && got.iter().any(|g| g == "sound ended"), "{got:?}");
    let deadline = tokio::time::Instant::now() + WAIT;
    while !stream.is_closed() && tokio::time::Instant::now() < deadline {
        let s = stream.clone();
        tokio::task::spawn_blocking(move || s.send(PacketKind::Frame, 0, vec![0])).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(stream.is_closed(), "the phone's stream closes");
    let deadline = tokio::time::Instant::now() + WAIT;
    while !sound.is_closed() && tokio::time::Instant::now() < deadline {
        let s = sound.clone();
        tokio::task::spawn_blocking(move || s.send(PacketKind::Frame, 0, vec![0])).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(sound.is_closed(), "and its sound stream");
    // The phone records the stop after the streams close; under load that can lag a little.
    let wanted = [
        "keyframe 0",
        "power awake=true off=true",
        "sound on=false",
        "Touch(Down) on 0",
        "Key(back) on 0",
        "Key(lock) on 0",
        "stop 0",
    ];
    let deadline = tokio::time::Instant::now() + WAIT;
    let asks = loop {
        let asks = phone.platform.mirror_asks.lock().unwrap().clone();
        let complete = wanted.iter().all(|w| asks.iter().any(|a| a == w));
        if complete || tokio::time::Instant::now() >= deadline {
            break asks;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    for wanted in wanted {
        assert!(asks.iter().any(|a| a == wanted), "{wanted}: {asks:?}");
    }
    let shown = pc.platform.mirror_asks.lock().unwrap().clone();
    assert_eq!(shown, ["sink 0", "sink 0"], "the screen and its sound");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_looks_after_the_phones_apps() {
    use nectarlink_core::{AppManageError, app_manage};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let manage =
        |pkg: &'static str, action: &'static str| pc.node.manage_phone_app(phone_id, pkg.into(), action);

    // A phone that doesn't offer it (before 0.1.7): nothing reaches it.
    assert!(matches!(
        manage("com.example.chat", app_manage::FORCE_STOP).await,
        Err(AppManageError::Other(Error::Unsupported))
    ));

    // Elevated, without app windows (an Android Go phone): its apps still list.
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![nectarlink_core::MIRROR_CAPTURE.into(), nectarlink_core::MIRROR_APP_MANAGE.into()],
        )
        .await;
    eventually("phone never offered mirror.apps.manage", || {
        pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_APP_MANAGE)
    })
    .await;

    // Turned-off apps only for a PC that asks for them.
    let apps = with_timeout("apps", pc.node.mirror_apps(phone_id)).await.unwrap();
    assert!(apps.iter().all(|a| !a.off), "{apps:?}");
    assert!(!apps.iter().any(|a| a.pkg == "com.example.radio"));
    let apps = with_timeout("apps with off", pc.node.mirror_apps_with_off(phone_id)).await.unwrap();
    let off: Vec<_> = apps.iter().filter(|a| a.off).map(|a| (a.pkg.as_str(), a.user_id)).collect();
    assert_eq!(off, [("com.example.radio", None)], "main user only");

    // Each action reaches the phone and comes back done; removing and
    // restoring wait for a phone that lists all its apps.
    let first_part: Vec<_> = app_manage::ACTIONS.into_iter().filter(|a| !app_manage::needs_all(a)).collect();
    for &action in &first_part {
        with_timeout(action, manage("com.example.chat", action)).await.unwrap();
    }
    let asks = phone.platform.mirror_asks.lock().unwrap().clone();
    for action in &first_part {
        let wanted = format!("manage {action} com.example.chat");
        assert!(asks.contains(&wanted), "{wanted}: {asks:?}");
    }
    for action in app_manage::NEEDS_ALL {
        assert!(matches!(
            manage("com.example.chat", action).await,
            Err(AppManageError::Other(Error::Unsupported))
        ));
    }
    assert!(matches!(pc.node.mirror_all_apps(phone_id).await, Err(Error::Unsupported)));

    // The phone's own refusals reach the PC as themselves.
    assert!(matches!(manage("com.example.locked", app_manage::OFF).await, Err(AppManageError::SwitchOff)));
    with_timeout("stop without the switch", manage("com.example.locked", app_manage::FORCE_STOP))
        .await
        .unwrap();
    assert!(matches!(
        manage("com.android.systemui", app_manage::FORCE_STOP).await,
        Err(AppManageError::Protected)
    ));
    assert!(matches!(
        manage("com.example.broken", app_manage::CLEAR_DATA).await,
        Err(AppManageError::Other(Error::Protocol(_)))
    ));

    // Bad packages and unknown actions never leave the PC.
    assert!(matches!(
        manage("not a package", app_manage::OFF).await,
        Err(AppManageError::Other(Error::Protocol(_)))
    ));
    assert!(matches!(
        manage("com.example.chat", "clear_cache").await,
        Err(AppManageError::Other(Error::Protocol(_)))
    ));
    assert!(!phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a.contains("not a package")
        || a.contains("clear_cache")
        || a.contains("remove")
        || a.contains("restore")));

    // A phone that lists every app (#762's second part): all of them,
    // marked, the main user's only, without icons...
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                nectarlink_core::MIRROR_CAPTURE.into(),
                nectarlink_core::MIRROR_APP_MANAGE.into(),
                nectarlink_core::MIRROR_APP_LIST_ALL.into(),
                "mirror.apps.uninstall".into(),
            ],
        )
        .await;
    eventually("phone never offered mirror.apps.all", || {
        pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_APP_LIST_ALL)
    })
    .await;
    let all = with_timeout("all apps", pc.node.mirror_all_apps(phone_id)).await.unwrap();
    let listed: Vec<_> =
        all.iter().map(|a| (a.label.as_str(), a.off, a.system, a.removed, a.no_launcher)).collect();
    assert_eq!(
        listed,
        [
            ("Bloat", false, true, true, false),
            ("Carrier", false, true, false, true),
            ("Chat", false, false, false, false),
            ("Radio", true, false, false, false),
        ]
    );
    assert!(all.iter().all(|a| a.icon.is_none() && a.user_id.is_none()));
    // ...while the usual list still holds only apps that open.
    let apps = with_timeout("apps again", pc.node.mirror_apps_with_off(phone_id)).await.unwrap();
    assert!(apps.iter().all(|a| !a.removed && !a.no_launcher && !a.system), "{apps:?}");
    // Removing and restoring reach it now, behind the same switch.
    for action in app_manage::NEEDS_ALL {
        with_timeout(action, manage("com.example.bloat", action)).await.unwrap();
        assert!(matches!(manage("com.example.locked", action).await, Err(AppManageError::SwitchOff)));
    }
    let asks = phone.platform.mirror_asks.lock().unwrap().clone();
    for action in app_manage::NEEDS_ALL {
        let wanted = format!("manage {action} com.example.bloat");
        assert!(asks.contains(&wanted), "{wanted}: {asks:?}");
    }

    // Mirroring off for that PC on the phone: refused before the phone's platform hears of it.
    // Turning mirroring off also stops any mirror session, so count only app requests.
    let manage_asks =
        || phone.platform.mirror_asks.lock().unwrap().iter().filter(|a| a.starts_with("manage ")).count();
    let before = manage_asks();
    phone.node.set_proximity_radio(nectarlink_core::ProximityRadio::Off);
    phone
        .node
        .set_proximity_settings(
            pc_id,
            nectarlink_core::ProximitySettings { control: true, ..Default::default() },
        )
        .unwrap();
    assert!(matches!(
        manage("com.example.chat", app_manage::CLEAR_DATA).await,
        Err(AppManageError::Other(Error::PhoneAway))
    ));
    assert!(matches!(
        pc.node.uninstall_phone_app(phone_id, "com.example.chat".into()).await,
        Err(Error::PhoneAway)
    ));
    assert_eq!(manage_asks(), before);
    phone.node.set_proximity_settings(pc_id, Default::default()).unwrap();
    phone.node.set_device_toggle(pc_id, "mirroring", false).unwrap();
    assert!(matches!(
        manage("com.example.chat", app_manage::INFO).await,
        Err(AppManageError::Other(Error::Denied))
    ));
    assert!(matches!(pc.node.mirror_apps_with_off(phone_id).await, Err(Error::Denied)));
    assert!(matches!(pc.node.mirror_all_apps(phone_id).await, Err(Error::Denied)));
    assert_eq!(manage_asks(), before);
}

/// What a PC saw until the connection was lost comes back without a question
/// (#1877), and only a phone that knows what that means is asked for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_comes_back_by_itself_asks_only_a_phone_that_asks_nobody() {
    use nectarlink_core::{MIRROR_CAPTURE, MIRROR_RESUME, MIRROR_VIRTUAL_DISPLAY, MirrorStart};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIRROR_CAPTURE, MIRROR_VIRTUAL_DISPLAY]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let screen = MirrorStart {
        max_size: 1920,
        fps: 60,
        bitrate: 8_000_000,
        audio: false,
        session: 0,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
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
    let app = MirrorStart { session: 4, app: Some("com.example.chat".into()), ..screen.clone() };

    // A phone from before it would ask its user: it never hears of it.
    for options in [&screen, &app] {
        let answer = pc.node.mirror_start(phone_id, options.clone()).await;
        assert!(matches!(answer, Err(Error::Unsupported)), "{answer:?}");
    }
    assert!(phone.platform.mirror_asks.lock().unwrap().is_empty());

    let caps = [MIRROR_CAPTURE, MIRROR_VIRTUAL_DISPLAY, MIRROR_RESUME].map(String::from).to_vec();
    phone.node.update_power(PowerLevel::Elevated, caps).await;
    eventually("phone never offered to resume", || pc.node.peer_offers(phone_id, MIRROR_RESUME)).await;
    for options in [&screen, &app] {
        with_timeout("start", pc.node.mirror_start(phone_id, options.clone())).await.unwrap();
    }
    assert_eq!(
        *phone.platform.mirror_asks.lock().unwrap(),
        ["start 1920 by itself", "start 1920 com.example.chat as 4 by itself"]
    );

    // The phone's no is one, with nothing shown to its user.
    phone.platform.mirror_reject.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(with_timeout("refused", pc.node.mirror_start(phone_id, screen)).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_apps_open_in_windows_of_their_own() {
    use nectarlink_core::{MirrorInput, MirrorSend, PacketKind};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let app = |session: u32, app_user: Option<u32>| nectarlink_core::MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session,
        app: Some("com.example.chat".into()),
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
        monitor: None,
        continue_open: false,
        run: None,
    };

    // Not Elevated yet: no apps, no app windows.
    assert!(pc.node.mirror_apps(phone_id).await.is_err());
    assert!(pc.node.mirror_start(phone_id, app(7, None)).await.is_err());

    // Bilateral capability gate (`mirror.app_profiles`):
    // 1. Old PC (no `mirror.app_profiles`) talking to new phone -> phone strips secondary profiles.
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                nectarlink_core::MIRROR_CAPTURE.into(),
                nectarlink_core::MIRROR_VIRTUAL_DISPLAY.into(),
                nectarlink_core::MIRROR_APP_PROFILES.into(),
            ],
        )
        .await;
    eventually("phone never advertised app_profiles", || {
        pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_APP_PROFILES)
    })
    .await;
    let old_pc_apps =
        with_timeout("apps without pc profile cap", pc.node.mirror_apps(phone_id)).await.unwrap();
    assert!(
        old_pc_apps.iter().all(|a| a.user_id.is_none()),
        "older PC must not receive secondary-profile duplicates: {old_pc_apps:?}"
    );

    // 2. New PC (`mirror.app_profiles`) talking to old phone (only `mirror.virtual_display`)
    // -> PC refuses `app_user` launch and filters secondary apps.
    pc.node
        .update_power(
            PowerLevel::NotApplicable,
            vec![nectarlink_core::MIRROR_VIEW.into(), nectarlink_core::MIRROR_APP_PROFILES.into()],
        )
        .await;
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![nectarlink_core::MIRROR_CAPTURE.into(), nectarlink_core::MIRROR_VIRTUAL_DISPLAY.into()],
        )
        .await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while !phone.node.peer_offers(pc_id, nectarlink_core::MIRROR_APP_PROFILES)
        || pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_APP_PROFILES)
    {
        assert!(tokio::time::Instant::now() < deadline, "caps did not settle");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let old_phone_apps =
        with_timeout("apps without phone profile cap", pc.node.mirror_apps(phone_id)).await.unwrap();
    assert!(old_phone_apps.iter().all(|a| a.user_id.is_none()));
    assert!(matches!(pc.node.mirror_start(phone_id, app(9, Some(999))).await, Err(Error::Unsupported)));
    // Nor does it open a notification's screen (`mirror.notification_link`, #879): a window
    // opened from one opens the app as from its icon, and an open one isn't sent any.
    let from_notification = nectarlink_core::MirrorStart {
        notification_key: Some("0|com.example.chat|4|null|10123".into()),
        ..app(5, None)
    };
    with_timeout("start from a notification", pc.node.mirror_start(phone_id, from_notification))
        .await
        .unwrap();
    assert!(matches!(
        pc.node.mirror_open_notification(phone_id, 5, "0|com.example.chat|4|null|10123".into()).await,
        Err(Error::Unsupported)
    ));

    // 3. Both offer `mirror.app_profiles`: main, work, and clone profiles appear cleanly.
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                nectarlink_core::MIRROR_CAPTURE.into(),
                nectarlink_core::MIRROR_VIRTUAL_DISPLAY.into(),
                nectarlink_core::MIRROR_APP_PROFILES.into(),
                nectarlink_core::MIRROR_NOTIFICATION_LINK.into(),
            ],
        )
        .await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while !pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_APP_PROFILES)
        || !pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_NOTIFICATION_LINK)
    {
        assert!(tokio::time::Instant::now() < deadline, "phone app_profiles missing");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let apps = with_timeout("apps with both profile caps", pc.node.mirror_apps(phone_id)).await.unwrap();
    let listed: Vec<_> = apps
        .iter()
        .map(|a| (a.label.as_str(), a.user_id, a.profile_kind.as_deref(), a.icon.is_some()))
        .collect();
    assert_eq!(
        listed,
        [
            ("Chat", None, None, true),
            ("Chat", Some(10), Some("work"), true),
            ("Chat", Some(999), Some("clone"), true),
            ("Maps", None, None, false),
            ("notes", None, None, true),
        ],
        "by name and profile; duplicates, out-of-range users, and big icons handled"
    );

    // An app window is a session of its own; the screen's (0) can't have an app.
    assert!(pc.node.mirror_start(phone_id, app(0, None)).await.is_err());
    // This phone doesn't say it gives back what was open (`mirror.app_continue`): it isn't told to go on.
    let cloned = nectarlink_core::MirrorStart { continue_open: true, ..app(9, Some(999)) };
    with_timeout("start cloned", pc.node.mirror_start(phone_id, cloned)).await.unwrap();
    let from_notification = nectarlink_core::MirrorStart {
        notification_key: Some("0|com.example.chat|4|null|10123".into()),
        ..app(7, None)
    };
    with_timeout("start", pc.node.mirror_start(phone_id, from_notification)).await.unwrap();
    let stream = Arc::new(with_timeout("open", phone.node.mirror_open(pc_id)).await.unwrap());
    let config = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 720,
        height: 1280,
        session: 7,
        display: None,
    };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Keyframe, 1, vec![0; 10]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    let session = wait_for(&mut pc, "showing", |e| match e {
        NodeEvent::Mirroring { session, on: true, .. } => Some(*session),
        _ => None,
    })
    .await;
    assert_eq!(session, 7);
    assert!(matches!(pc.node.mirror_resize(phone_id, 0, 800, 600, 100, None).await, Err(Error::Protocol(_))));
    assert!(matches!(pc.node.mirror_resize(phone_id, 7, 10, 600, 100, None).await, Err(Error::Protocol(_))));
    assert!(matches!(
        pc.node.mirror_resize(phone_id, 7, 1024, 768, 400, None).await,
        Err(Error::Protocol(_))
    ));
    assert!(matches!(
        pc.node.mirror_resize(phone_id, 7, 1024, 768, 100, Some(40)).await,
        Err(Error::Protocol(_))
    ));
    assert!(matches!(
        pc.node.mirror_resize(phone_id, 7, 1024, 768, 100, Some(1200)).await,
        Err(Error::Protocol(_))
    ));
    pc.node.mirror_resize(phone_id, 7, 1024, 768, 100, None).await.unwrap();
    // A phone that doesn't read `dpi` would keep its own density for pixels
    // sized by it, so it's never sent one (#1590).
    assert!(!pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_RESIZE_DPI));
    assert!(matches!(
        pc.node.mirror_resize(phone_id, 7, 1800, 1200, 100, Some(240)).await,
        Err(Error::Unsupported)
    ));
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                nectarlink_core::MIRROR_CAPTURE.into(),
                nectarlink_core::MIRROR_VIRTUAL_DISPLAY.into(),
                nectarlink_core::MIRROR_RESIZE_DPI.into(),
                nectarlink_core::MIRROR_INPUT_MOUSE.into(),
                nectarlink_core::MIRROR_APP_PROFILES.into(),
                nectarlink_core::MIRROR_APP_CONTINUE.into(),
                nectarlink_core::MIRROR_NOTIFICATION_LINK.into(),
            ],
        )
        .await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while !pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_RESIZE_DPI) {
        assert!(tokio::time::Instant::now() < deadline, "phone resize.dpi missing");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    pc.node.mirror_resize(phone_id, 7, 1800, 1200, 100, Some(240)).await.unwrap();
    // Its desktop only where the phone offers one: any other would look for an app of that name.
    let desktop = nectarlink_core::MirrorStart {
        app: Some(nectarlink_core::MIRROR_DESKTOP_APP.into()),
        ..app(6, None)
    };
    assert!(matches!(pc.node.mirror_start(phone_id, desktop.clone()).await, Err(Error::Unsupported)));
    phone
        .node
        .update_power(
            PowerLevel::Elevated,
            vec![
                nectarlink_core::MIRROR_CAPTURE.into(),
                nectarlink_core::MIRROR_VIRTUAL_DISPLAY.into(),
                nectarlink_core::MIRROR_RESIZE_DPI.into(),
                nectarlink_core::MIRROR_INPUT_MOUSE.into(),
                nectarlink_core::MIRROR_APP_PROFILES.into(),
                nectarlink_core::MIRROR_APP_CONTINUE.into(),
                nectarlink_core::MIRROR_DESKTOP.into(),
                nectarlink_core::MIRROR_NOTIFICATION_LINK.into(),
            ],
        )
        .await;
    eventually("the phone never offered its desktop", || {
        pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_DESKTOP)
    })
    .await;
    with_timeout("start the desktop", pc.node.mirror_start(phone_id, desktop)).await.unwrap();
    assert!(matches!(
        pc.node.mirror_open_notification(phone_id, 0, "synthetic-key".into()).await,
        Err(Error::Protocol(_))
    ));
    pc.node.mirror_open_notification(phone_id, 7, "synthetic-key".into()).await.unwrap();
    pc.node.mirror_input(phone_id, 7, MirrorInput::Key { key: "back".into() }).await.unwrap();
    let right_click = MirrorInput::Mouse { x: 0.5, y: 0.5, buttons: 2, dx: 0.0, dy: 0.0, away: false };
    pc.node.mirror_input(phone_id, 7, right_click).await.unwrap();
    pc.node.mirror_keyframe(phone_id, 7).await;
    pc.node.mirror_stop(phone_id, 7).await;
    let ended = wait_for(&mut pc, "stopped", |e| match e {
        NodeEvent::Mirroring { session, on: false, .. } => Some(*session),
        _ => None,
    })
    .await;
    assert_eq!(ended, 7);
    // The phone handles some of these off the control stream, so give it a
    // moment to get to all of them.
    for wanted in [
        "start 1280 com.example.chat as 5",
        "start 1280 com.example.chat@999 as 9",
        "start 1280 com.example.chat as 7 from 0|com.example.chat|4|null|10123",
        "start 1280 app.nectarlink.desktop as 6",
        "resize 7 1024x768",
        "resize 7 1800x1200@240",
        "open notification 7 synthetic-key",
        "Key(back) on 7",
        "Mouse(0x02) on 7",
        "keyframe 7",
        "stop 7",
    ] {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !phone.platform.mirror_asks.lock().unwrap().iter().any(|a| a == wanted) {
            let asks = phone.platform.mirror_asks.lock().unwrap().clone();
            assert!(std::time::Instant::now() < deadline, "{wanted}: {asks:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    assert_eq!(*pc.platform.mirror_asks.lock().unwrap(), ["sink 7"]);

    // The app closes on the phone: its window's stream ends at once, even
    // with no more pictures to send.
    let goes_on = nectarlink_core::MirrorStart { continue_open: true, ..app(8, None) };
    with_timeout("start again", pc.node.mirror_start(phone_id, goes_on)).await.unwrap();
    assert!(
        phone
            .platform
            .mirror_asks
            .lock()
            .unwrap()
            .contains(&"start 1280 com.example.chat as 8 going on".to_owned())
    );
    let stream = Arc::new(with_timeout("open again", phone.node.mirror_open(pc_id)).await.unwrap());
    let config = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 720,
        height: 1280,
        session: 8,
        display: None,
    };
    let sender = stream.clone();
    tokio::task::spawn_blocking(move || sender.send(PacketKind::Config, 0, config.to_cbor())).await.unwrap();
    wait_for(&mut pc, "showing 8", |e| {
        matches!(e, NodeEvent::Mirroring { session: 8, on: true, .. }).then_some(())
    })
    .await;
    stream.close();
    wait_for(&mut pc, "ended 8", |e| {
        matches!(e, NodeEvent::Mirroring { session: 8, on: false, .. }).then_some(())
    })
    .await;

    // The app couldn't start: the phone says why, and the PC hears it before
    // the window ends (#760).
    with_timeout("start a third", pc.node.mirror_start(phone_id, app(9, None))).await.unwrap();
    let stream = Arc::new(with_timeout("open a third", phone.node.mirror_open(pc_id)).await.unwrap());
    let config = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 720,
        height: 1280,
        session: 9,
        display: None,
    };
    let sender = stream.clone();
    tokio::task::spawn_blocking(move || sender.send(PacketKind::Config, 0, config.to_cbor())).await.unwrap();
    wait_for(&mut pc, "showing 9", |e| {
        matches!(e, NodeEvent::Mirroring { session: 9, on: true, .. }).then_some(())
    })
    .await;
    let why = format!("  Error: Activity class does not exist. {}", "x".repeat(400));
    with_timeout("end with a reason", phone.node.mirror_end(pc_id, 9, Some(why))).await;
    stream.close();
    let mut reason = None;
    wait_for(&mut pc, "ended 9", |e| match e {
        NodeEvent::MirrorEnded { session: 9, reason: r, .. } => {
            reason = Some(r.clone());
            None
        }
        NodeEvent::Mirroring { session: 9, on: false, .. } => Some(()),
        _ => None,
    })
    .await;
    let reason = reason.expect("the reason comes first");
    assert!(reason.starts_with("Error: Activity class does not exist."), "{reason}");
    assert_eq!(reason.len(), 300, "cut to what mirror.stop carries");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phone_camera_streams_to_the_pc_as_a_webcam() {
    webcam_round_trip(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phone_negotiates_hevc_only_with_an_advertising_receiver() {
    webcam_round_trip(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn screen_mirroring_prefers_hevc_only_when_the_receiver_advertises_it() {
    for (offers, codecs) in
        [(&[nectarlink_core::MIRROR_HEVC][..], &["h265", "h264"][..]), (&[][..], &["h264"][..])]
    {
        let mut pc = device_with("Desktop", DeviceKind::Desktop, offers).await;
        let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
        pair_qr(&mut pc, &mut phone).await;
        assert_eq!(phone.node.mirror_codecs(pc.node.device_id()).unwrap(), codecs, "{offers:?}");
    }
}

async fn webcam_round_trip(hevc: bool) {
    use nectarlink_core::{MirrorSend, PacketKind};
    let mut caps = vec![nectarlink_core::WEBCAM_VIRTUAL];
    if hevc {
        caps.push(nectarlink_core::WEBCAM_HEVC);
    }
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &caps).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::WEBCAM_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let codecs = phone.node.webcam_codecs(pc_id).unwrap();
    assert_eq!(codecs, if hevc { vec!["h265", "h264"] } else { vec!["h264"] });

    let options = nectarlink_core::WebcamStart {
        camera: nectarlink_core::WEBCAM_CAMERA_BACK.into(),
        width: 1920,
        height: 1080,
        fps: 30,
        bitrate: 6_000_000,
    };
    with_timeout("webcam_start", pc.node.webcam_start(phone_id, options.clone())).await.unwrap();
    assert_eq!(*phone.platform.webcam_asks.lock().unwrap(), ["start back 1920x1080 @ 30"]);
    // Its user says no: the PC stops waiting. Asked again, it starts.
    phone.node.webcam_stop(pc_id).await;
    wait_for(&mut pc, "the phone's no", |e| matches!(e, NodeEvent::Webcam { on: false, .. }).then_some(()))
        .await;
    with_timeout("webcam_start", pc.node.webcam_start(phone_id, options.clone())).await.unwrap();

    let stream = Arc::new(with_timeout("webcam_open", phone.node.webcam_open(pc_id)).await.unwrap());
    let config = nectarlink_core::WebcamConfig {
        codec: codecs[0].clone(),
        width: 1920,
        height: 1080,
        camera: nectarlink_core::WEBCAM_CAMERA_BACK.into(),
        fps: 30,
        max_height: 2160,
        picture: None,
    };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Keyframe, 1, vec![0; 48_000]),
            sender.send(PacketKind::Frame, 33_333, vec![0; 3_200]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    wait_for(&mut pc, "webcam on", |e| matches!(e, NodeEvent::Webcam { on: true, .. }).then_some(())).await;

    let sink = pc.platform.webcam.clone();
    eventually("the packets in the sink", || sink.got.lock().unwrap().len() >= 3).await;
    assert_eq!(*sink.got.lock().unwrap(), ["config back 1920x1080 @ 30", "key 1 48000", "frame 33333 3200"]);

    pc.node.webcam_keyframe(phone_id).await;
    pc.node.webcam_stop(phone_id).await;
    wait_for(&mut pc, "webcam off", |e| matches!(e, NodeEvent::Webcam { on: false, .. }).then_some(())).await;

    let deadline = tokio::time::Instant::now() + WAIT;
    while !stream.is_closed() && tokio::time::Instant::now() < deadline {
        let s = stream.clone();
        tokio::task::spawn_blocking(move || s.send(PacketKind::Frame, 0, vec![0])).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(stream.is_closed(), "the phone's webcam stream closes");

    for wanted in ["keyframe", "stop"] {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !phone.platform.webcam_asks.lock().unwrap().iter().any(|a| a == wanted) {
            let asks = phone.platform.webcam_asks.lock().unwrap().clone();
            assert!(std::time::Instant::now() < deadline, "{wanted}: {asks:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    // Turning off the webcam device toggle refuses new requests.
    phone.node.set_device_toggle(pc_id, "webcam", false).unwrap();
    let refused = pc.node.webcam_start(phone_id, options).await;
    assert!(matches!(refused, Err(Error::Denied)), "{refused:?}");
}

fn webcam_controls_for_test() -> nectarlink_core::WebcamControls {
    use nectarlink_protocol::messages::{
        WebcamControlState, WebcamExposureCaps, WebcamFocusCaps, WebcamWhiteBalanceCaps, webcam,
    };
    nectarlink_core::WebcamControls {
        focus: Some(WebcamFocusCaps {
            modes: vec![webcam::FOCUS_CONTINUOUS.into(), webcam::FOCUS_POINT.into()],
        }),
        exposure: Some(WebcamExposureCaps { min: -200, max: 200, step: 50, lock: true }),
        white_balance: Some(WebcamWhiteBalanceCaps { modes: vec![webcam::WB_AUTO.into()], kelvin: None }),
        state: WebcamControlState {
            focus: webcam::FOCUS_LOCKED.into(),
            focus_distance: None,
            exposure_compensation: 100,
            exposure_locked: false,
            white_balance: webcam::WB_AUTO.into(),
            kelvin: None,
        },
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_changes_the_phones_camera_controls_and_hears_of_its_own_changes() {
    use nectarlink_protocol::messages::{WebcamFocus, WebcamPoint, webcam};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::WEBCAM_VIRTUAL]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[nectarlink_core::WEBCAM_STREAM, nectarlink_core::WEBCAM_CONTROLS],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let tap = nectarlink_core::WebcamControl {
        focus: Some(WebcamFocus {
            mode: webcam::FOCUS_POINT.into(),
            point: Some(WebcamPoint { x: 300, y: 700 }),
            hold: true,
            distance: None,
        }),
        ..Default::default()
    };
    // Not streaming: the phone's camera says so, and the PC hears it as busy.
    let busy = with_timeout("webcam_control", pc.node.webcam_control(phone_id, tap.clone())).await;
    assert!(matches!(&busy, Err(Error::Busy)), "{busy:?}");

    // Streaming: the answer is what the camera says of its controls after.
    *phone.platform.webcam_control_answer.lock().unwrap() = Some(webcam_controls_for_test());
    let got = with_timeout("webcam_control", pc.node.webcam_control(phone_id, tap.clone())).await.unwrap();
    assert_eq!(got, webcam_controls_for_test());
    assert_eq!(*phone.platform.webcam_control_asks.lock().unwrap(), [tap.clone(), tap.clone()]);

    // A request with nothing in it never leaves the PC.
    let empty = pc.node.webcam_control(phone_id, nectarlink_core::WebcamControl::default()).await;
    assert!(matches!(empty, Err(Error::Protocol(_))), "{empty:?}");

    // The phone tells the PC by itself when the camera changes.
    let told = webcam_controls_for_test();
    with_timeout("webcam_controls_changed", phone.node.webcam_controls_changed(pc_id, told.clone()))
        .await
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while pc.platform.webcam_controls_told.lock().unwrap().is_empty() {
        assert!(std::time::Instant::now() < deadline, "the PC wasn't told");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(*pc.platform.webcam_controls_told.lock().unwrap(), [told]);

    // The webcam switch for the PC, on the phone, shuts it out of the camera's controls.
    phone.node.set_device_toggle(pc_id, "webcam", false).unwrap();
    let denied = pc.node.webcam_control(phone_id, tap).await;
    assert!(matches!(&denied, Err(Error::Denied)), "{denied:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_without_camera_controls_refuses_them() {
    use nectarlink_protocol::messages::{WebcamFocus, webcam};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::WEBCAM_VIRTUAL]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::WEBCAM_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let lock = nectarlink_core::WebcamControl {
        focus: Some(WebcamFocus {
            mode: webcam::FOCUS_LOCKED.into(),
            point: None,
            hold: false,
            distance: None,
        }),
        ..Default::default()
    };
    let refused = with_timeout("webcam_control", pc.node.webcam_control(phone_id, lock)).await;
    assert!(matches!(&refused, Err(Error::Unsupported)), "{refused:?}");
    assert!(phone.platform.webcam_control_asks.lock().unwrap().is_empty());
    // Without the capability it can't tell the PC of its controls either.
    let told = phone.node.webcam_controls_changed(pc.node.device_id(), webcam_controls_for_test()).await;
    assert!(matches!(told, Err(Error::Unsupported)), "{told:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_time_screen_consent_ends_with_the_pairing() {
    use nectarlink_core::{MIRROR_CAPTURE, MIRROR_INPUT, MIRROR_SCREEN, MirrorStart};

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

    // "Allow once" lets the phone view the PC's screen during this connection
    // (granted here before the phone starts, so nothing else clears it).
    pc.node.set_pc_mirror_session_allowed(phone_id, true);

    // After unpairing and pairing again, the phone has to be allowed again.
    with_timeout("unpair", pc.node.unpair(phone_id)).await.unwrap();
    wait_for(&mut phone, "phone forgets the PC", |e| match e {
        NodeEvent::DeviceRemoved(device) if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let again = phone.node.mirror_start(pc_id, options).await;
    assert!(matches!(again, Err(Error::Denied)), "expected Denied after re-pairing, got {again:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_gets_sharper_app_icons_a_batch_at_a_time() {
    use nectarlink_core::{AppIconKey, PhoneAppIcon};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let key = |pkg: &str, user_id: Option<u32>| AppIconKey { pkg: pkg.into(), user_id };
    let chat = |user_id: Option<u32>| PhoneAppIcon {
        pkg: "com.example.chat".into(),
        user_id,
        rev: Some("0a1b".into()),
        png: Some(png_header(96)),
    };
    let blank =
        |pkg: &str, user_id: Option<u32>| PhoneAppIcon { pkg: pkg.into(), user_id, rev: None, png: None };
    let asks = || phone.platform.icon_asks.lock().unwrap().clone();

    // A phone without `mirror.apps.icons` is never asked.
    assert!(matches!(
        pc.node.mirror_app_icons(phone_id, vec![key("com.example.chat", None)]).await,
        Err(Error::Unsupported)
    ));
    assert!(asks().is_empty());

    let offers = vec![
        nectarlink_core::MIRROR_CAPTURE.into(),
        nectarlink_core::MIRROR_VIRTUAL_DISPLAY.into(),
        nectarlink_core::MIRROR_APP_ICONS.into(),
        nectarlink_core::MIRROR_APP_PROFILES.into(),
    ];
    phone.node.update_power(PowerLevel::Elevated, offers).await;
    eventually("phone never offered app icons", || {
        pc.node.peer_offers(phone_id, nectarlink_core::MIRROR_APP_ICONS)
    })
    .await;

    // One entry each, in the order asked; a PC without profiles gets no profile's.
    let asked = vec![
        key("com.example.chat", None),
        key("com.example.huge", None),
        key("com.example.maps", None),
        key("com.example.chat", Some(10)),
        key("com.example.gone", None),
        key("com.example.chat", Some(0)),
    ];
    let icons = with_timeout("icons", pc.node.mirror_app_icons(phone_id, asked)).await.unwrap();
    let maps = PhoneAppIcon { pkg: "com.example.maps".into(), rev: None, ..chat(None) };
    assert_eq!(
        icons,
        [
            chat(None),
            blank("com.example.huge", None),
            maps,
            blank("com.example.chat", Some(10)),
            blank("com.example.gone", None),
        ]
    );
    let expected = ["com.example.chat", "com.example.huge", "com.example.maps", "com.example.gone"]
        .map(|pkg| key(pkg, None));
    assert_eq!(asks(), [expected.to_vec()], "the profile's app never reaches the phone's platform");

    // With profiles on both sides, the profile's too.
    pc.node
        .update_power(
            PowerLevel::NotApplicable,
            vec![nectarlink_core::MIRROR_VIEW.into(), nectarlink_core::MIRROR_APP_PROFILES.into()],
        )
        .await;
    eventually("pc never offered app profiles", || {
        phone.node.peer_offers(pc_id, nectarlink_core::MIRROR_APP_PROFILES)
    })
    .await;
    let icons = with_timeout(
        "a profile's icon",
        pc.node.mirror_app_icons(phone_id, vec![key("com.example.chat", Some(10))]),
    )
    .await
    .unwrap();
    assert_eq!(icons, [chat(Some(10))]);

    // Nothing, or more than a batch, or not a package: not sent.
    let too_many = vec![key("com.example.chat", None); nectarlink_core::MIRROR_MAX_ICON_BATCH + 1];
    for bad in [Vec::new(), too_many, vec![key("../chat", None)]] {
        assert!(matches!(pc.node.mirror_app_icons(phone_id, bad).await, Err(Error::Protocol(_))));
    }
    assert_eq!(asks().len(), 2);

    // The phone's trouble is an error, not a list of blanks.
    assert!(pc.node.mirror_app_icons(phone_id, vec![key("com.example.broken", None)]).await.is_err());

    // Off on the phone, then off on the PC.
    let one = || vec![key("com.example.chat", None)];
    phone.node.set_device_toggle(pc_id, "mirroring", false).unwrap();
    assert!(matches!(pc.node.mirror_app_icons(phone_id, one()).await, Err(Error::Denied)));
    phone.node.set_device_toggle(pc_id, "mirroring", true).unwrap();
    pc.node.set_device_toggle(phone_id, "mirroring", false).unwrap();
    assert!(matches!(pc.node.mirror_app_icons(phone_id, one()).await, Err(Error::Denied)));
    assert_eq!(asks().len(), 3, "a refused request never reaches the platform");
}
