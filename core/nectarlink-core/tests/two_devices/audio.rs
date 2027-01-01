// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn voice_recordings_arrive_with_markers_and_respect_capability_and_toggle() {
    use nectarlink_core::{RECORDER, RecordingMarker, TransferFailure};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();
    let audio = data(64 * 1024 + 31, 42);
    let markers = vec![
        RecordingMarker { at_ms: 1_250, label: Some("Intro".into()) },
        RecordingMarker { at_ms: 4_800, label: None },
    ];

    // Without the `recorder` capability on the PC, a recording transfer is refused as unsupported.
    let tid = phone
        .node
        .send_recording(pc_id, outgoing(src.path(), "rec1.m4a", &audio), markers.clone())
        .await
        .unwrap();
    let failure = wait_transfer(&mut phone, &tid, "refused without capability", |t| match &t.state {
        TransferState::Failed(f) => Some(f.clone()),
        _ => None,
    })
    .await;
    assert!(
        matches!(failure, TransferFailure::Other(ref s) if s.to_ascii_lowercase().contains("unsupported")),
        "{failure:?}"
    );

    // The PC announces `recorder`.
    pc.node.update_power(PowerLevel::NotApplicable, vec![RECORDER.into()]).await;
    wait_for(&mut phone, "files.recordings available", |e| match e {
        NodeEvent::Capabilities(m)
            if m.device == pc_id && m.state("files.recordings") == Some(FeatureState::Available) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    // The recording arrives on the PC and is reported with `recording == true` and its markers.
    let tid = phone
        .node
        .send_recording(pc_id, outgoing(src.path(), "Recording.m4a", &audio), markers.clone())
        .await
        .unwrap();
    let (received_paths, got_recording, got_markers) =
        wait_transfer(&mut pc, &tid, "recording received", |t| {
            saved(t).map(|paths| (paths, t.recording, t.markers.clone()))
        })
        .await;
    assert!(got_recording);
    assert_eq!(got_markers, markers);
    assert_eq!(received_paths.len(), 1);
    assert_eq!(std::fs::read(&received_paths[0]).unwrap(), audio);
    wait_transfer(&mut phone, &tid, "recording sent", saved).await;

    // Turning off the `recordings` toggle on the PC denies incoming recordings while regular files still work.
    pc.node.set_device_toggle(phone_id, "recordings", false).unwrap();
    let tid =
        phone.node.send_recording(pc_id, outgoing(src.path(), "rec2.m4a", &audio), Vec::new()).await.unwrap();
    let denied = wait_transfer(&mut phone, &tid, "denied by toggle", |t| match &t.state {
        TransferState::Failed(f) => Some(f.clone()),
        _ => None,
    })
    .await;
    assert_eq!(denied, TransferFailure::Denied);
}

#[tokio::test(flavor = "multi_thread")]
async fn pc_audio_stops_when_media_is_turned_off() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let pcm = vec![0u8; 960];

    pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, pcm.clone()).await.unwrap();
    pc.node.set_device_toggle(phone_id, "media", false).unwrap();
    assert!(matches!(pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, pcm).await, Err(Error::Denied)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_calls_sound_moves_to_the_pc_and_back() {
    use nectarlink_core::{CallState, MirrorAudioConfig, MirrorSend, PacketKind};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[
            nectarlink_core::CALLS_STATE,
            nectarlink_core::CALLS_CONTROL,
            nectarlink_core::CALLS_AUDIO,
            nectarlink_core::CALLS_AUDIO_APP,
        ],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let call = CallState {
        id: "c1".into(),
        state: "ringing".into(),
        incoming: true,
        number: None,
        name: None,
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: None,
        quiet: None,
        silenced: false,
    };

    // A PC that didn't ask for a call's sound can't send its own.
    let unasked = with_timeout("uplink unasked", pc.node.call_audio_open(phone_id, true)).await.unwrap();
    let deadline = std::time::Instant::now() + WAIT;
    while !unasked.is_closed() {
        assert!(std::time::Instant::now() < deadline, "the phone took it");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // Only a call in progress: not a ringing one, not another.
    phone.node.call_changed(call.clone()).await.unwrap();
    let ringing = pc.node.call_audio_start(phone_id, "c1".into()).await;
    assert!(matches!(ringing, Err(Error::NotFound)), "{ringing:?}");
    phone.node.call_changed(CallState { state: "active".into(), ..call.clone() }).await.unwrap();
    let other = pc.node.call_audio_start(phone_id, "c0".into()).await;
    assert!(matches!(other, Err(Error::NotFound)), "{other:?}");
    with_timeout("call_audio_start", pc.node.call_audio_start(phone_id, "c1".into())).await.unwrap();
    assert_eq!(*phone.platform.call_audio_asks.lock().unwrap(), ["start c1"]);

    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate: 16_000, channels: 1 };
    async fn send(
        stream: nectarlink_core::MirrorStream,
        config: &MirrorAudioConfig,
    ) -> Arc<nectarlink_core::MirrorStream> {
        let stream = Arc::new(stream);
        let (sender, config) = (stream.clone(), config.to_cbor());
        let sent = tokio::task::spawn_blocking(move || {
            [
                sender.send(PacketKind::Config, 0, config),
                sender.send(PacketKind::Frame, 20_000, vec![7u8; 640]),
            ]
        })
        .await
        .unwrap();
        assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
        stream
    }

    // The other party, phone to PC.
    let down = with_timeout("downlink", phone.node.call_audio_open(pc_id, false)).await.unwrap();
    let _down = send(down, &config).await;
    let deadline = std::time::Instant::now() + WAIT;
    while pc.platform.call_audio.got.lock().unwrap().len() < 2 {
        assert!(std::time::Instant::now() < deadline, "{:?}", pc.platform.call_audio.got.lock().unwrap());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(pc.platform.call_audio.got.lock().unwrap()[..2], ["config 16000 Hz x1", "audio 640"]);

    // The PC's microphone, PC to phone.
    let up = with_timeout("uplink", pc.node.call_audio_open(phone_id, true)).await.unwrap();
    let _up = send(up, &config).await;
    let pcm = wait_for(&mut phone, "uplink", |e| match e {
        NodeEvent::CallAudioUplink { device, pcm } if *device == pc_id => Some(pcm.clone()),
        _ => None,
    })
    .await;
    assert_eq!(pcm, vec![7u8; 640]);

    // The PC stops: the phone is told.
    pc.node.call_audio_stop(phone_id).await;
    let deadline = std::time::Instant::now() + WAIT;
    while !phone.platform.call_audio_asks.lock().unwrap().contains(&"stop".to_owned()) {
        assert!(std::time::Instant::now() < deadline, "the phone wasn't told to stop");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // The phone loses the call's sound while the call goes on (#1183): the PC is told
    // why, not just that it stopped.
    phone
        .node
        .call_audio_lost(pc_id, Some("nothing left to hear the call with: REDIRECTED: read error -6".into()))
        .await;
    let deadline = std::time::Instant::now() + WAIT;
    while !pc.platform.call_audio_asks.lock().unwrap().contains(&"lost".to_owned()) {
        assert!(std::time::Instant::now() < deadline, "the PC wasn't told the phone lost the sound");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!pc.platform.call_audio_asks.lock().unwrap().contains(&"stop".to_owned()));

    // That call stays on the phone (#1343): asking again would flip back a moment later, so
    // the phone says no without trying, and the PC tells its user the phone doesn't allow it.
    let again = pc.node.call_audio_start(phone_id, "c1".into()).await;
    assert!(matches!(again, Err(Error::Unsupported)), "{again:?}");
    let starts = |p: &Mutex<Vec<String>>| {
        p.lock().unwrap().iter().filter(|a| a.starts_with("start")).cloned().collect::<Vec<_>>()
    };
    assert_eq!(starts(&phone.platform.call_audio_asks), ["start c1"]);
    // The next call tries afresh.
    phone
        .node
        .call_changed(CallState { id: "c2".into(), state: "active".into(), ..call.clone() })
        .await
        .unwrap();
    with_timeout("call_audio_start c2", pc.node.call_audio_start(phone_id, "c2".into())).await.unwrap();
    assert_eq!(starts(&phone.platform.call_audio_asks), ["start c1", "start c2"]);

    // Losing an app's voice chat meanwhile says nothing about the phone call.
    with_timeout(
        "call_audio_app_start",
        pc.node.call_audio_app_start(phone_id, Some("com.example.party".into()), None),
    )
    .await
    .unwrap();
    phone.node.call_audio_lost(pc_id, None).await;
    with_timeout("call_audio_start after a chat", pc.node.call_audio_start(phone_id, "c2".into()))
        .await
        .unwrap();

    // With the call's sound (or calls) off for the PC on the phone, the PC's ask is refused.
    phone.node.set_device_toggle(pc_id, "call_audio", false).unwrap();
    let off = pc.node.call_audio_start(phone_id, "c1".into()).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");
    phone.node.set_device_toggle(pc_id, "call_audio", true).unwrap();
    phone.node.set_device_toggle(pc_id, "calls", false).unwrap();
    let off = pc.node.call_audio_start(phone_id, "c1".into()).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A sound test ends with its connection, also one that was only agreed on: over the next
/// connection nobody asked for one.
#[tokio::test(flavor = "multi_thread")]
async fn a_test_sound_isnt_carried_over_to_the_next_connection() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::CALLS_AUDIO_TEST]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    with_timeout("test start", pc.node.call_audio_test_start(phone_id)).await.unwrap();

    let before = pc.node.session_epoch(&phone_id).expect("connected");
    phone.node.set_reconnect(pc_id, false).unwrap();
    eventually("the connection is over", || pc.node.session_epoch(&phone_id).is_none()).await;
    phone.node.set_reconnect(pc_id, true).unwrap();
    eventually("the next connection", || pc.node.session_epoch(&phone_id).is_some_and(|now| now != before))
        .await;
    assert!(matches!(pc.node.call_audio_test_open(phone_id).await, Err(Error::NotFound)));

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_test_sound_goes_to_the_phone_and_comes_back_with_no_call() {
    use nectarlink_core::{MirrorAudioConfig, MirrorSend, PacketKind};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::CALLS_AUDIO_TEST]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Streams nobody asked for are refused: the stream opens, but nothing arrives.
    assert!(matches!(pc.node.call_audio_test_open(phone_id).await, Err(Error::NotFound)));

    // No call needed.
    with_timeout("test start", pc.node.call_audio_test_start(phone_id)).await.unwrap();
    let up = Arc::new(with_timeout("test uplink", pc.node.call_audio_test_open(phone_id)).await.unwrap());
    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate: 16_000, channels: 1 };
    let sender = up.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Frame, 20_000, vec![3u8; 640]),
            sender.send(PacketKind::Frame, 40_000, vec![4u8; 640]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");

    // The phone's speaker gets each packet...
    let first = wait_for(&mut phone, "test sound", |e| match e {
        NodeEvent::CallAudioTestUplink { device, pcm } if *device == pc_id => Some(pcm.clone()),
        _ => None,
    })
    .await;
    assert_eq!(first, vec![3u8; 640]);
    // ...and the PC gets them back, as they were sent, with their times.
    let deadline = std::time::Instant::now() + WAIT;
    while pc.platform.call_audio_test.got.lock().unwrap().len() < 2 {
        assert!(
            std::time::Instant::now() < deadline,
            "{:?}",
            pc.platform.call_audio_test.got.lock().unwrap()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(*pc.platform.call_audio_test.got.lock().unwrap(), [(20_000, 640), (40_000, 640)]);
    assert_eq!(*pc.platform.call_audio_test.configs.lock().unwrap(), 1);
    // A call's own sound never saw any of it.
    assert!(pc.platform.call_audio.got.lock().unwrap().is_empty());
    assert!(phone.platform.call_audio_asks.lock().unwrap().is_empty());

    // The PC stops: the phone's speaker is told, and the PC's sink ends.
    pc.node.call_audio_test_stop(phone_id).await;
    wait_for(&mut phone, "test ended", |e| {
        matches!(e, NodeEvent::CallAudioTestEnded { device } if *device == pc_id).then_some(())
    })
    .await;
    let deadline = std::time::Instant::now() + WAIT;
    while !pc.platform.call_audio_test.ended.load(std::sync::atomic::Ordering::Acquire) {
        assert!(std::time::Instant::now() < deadline, "the PC's sink wasn't ended");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // With the call's sound off for the PC on the phone, the test is refused too.
    phone.node.set_device_toggle(pc_id, "call_audio", false).unwrap();
    let off = pc.node.call_audio_test_start(phone_id).await;
    assert!(matches!(off, Err(Error::Denied)), "{off:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_ringing_on_the_phone_ends_a_sound_test() {
    use nectarlink_core::{CallState, MirrorAudioConfig, MirrorSend, PacketKind};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[nectarlink_core::CALLS_STATE, nectarlink_core::CALLS_AUDIO_TEST],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    with_timeout("test start", pc.node.call_audio_test_start(phone_id)).await.unwrap();
    let up = Arc::new(with_timeout("test uplink", pc.node.call_audio_test_open(phone_id)).await.unwrap());
    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate: 16_000, channels: 1 };
    let sender = up.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Frame, 20_000, vec![3u8; 640]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    wait_for(&mut phone, "test sound", |e| {
        matches!(e, NodeEvent::CallAudioTestUplink { device, .. } if *device == pc_id).then_some(())
    })
    .await;

    // A call rings: the phone's speaker stops playing the PC's microphone.
    let ringing = CallState {
        id: "c1".into(),
        state: "ringing".into(),
        incoming: true,
        number: None,
        name: None,
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: None,
        quiet: None,
        silenced: false,
    };
    phone.node.call_changed(ringing).await.unwrap();
    wait_for(&mut phone, "test ended", |e| {
        matches!(e, NodeEvent::CallAudioTestEnded { device } if *device == pc_id).then_some(())
    })
    .await;
    // The PC's side ends with it, and the test is over for the PC too.
    let deadline = std::time::Instant::now() + WAIT;
    while !pc.platform.call_audio_test.ended.load(std::sync::atomic::Ordering::Acquire) {
        assert!(std::time::Instant::now() < deadline, "the PC's sink wasn't ended");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(matches!(pc.node.call_audio_test_open(phone_id).await, Err(Error::NotFound)));

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_phone_has_no_test_and_a_test_gives_way_to_a_calls_sound() {
    use nectarlink_core::CallState;

    // A phone without `call.audio.test`: the PC doesn't even ask.
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut old = device_with("Old", DeviceKind::Phone, &[nectarlink_core::CALLS_STATE]).await;
    pair_qr(&mut pc, &mut old).await;
    let unsupported = pc.node.call_audio_test_start(old.node.device_id()).await;
    assert!(matches!(unsupported, Err(Error::Unsupported)), "{unsupported:?}");
    pc.node.shutdown().await;
    old.node.shutdown().await;

    // A phone that offers both: a call's sound starting ends the test, and a call's
    // sound under way keeps the test out.
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with(
        "Pixel",
        DeviceKind::Phone,
        &[
            nectarlink_core::CALLS_STATE,
            nectarlink_core::CALLS_CONTROL,
            nectarlink_core::CALLS_AUDIO,
            nectarlink_core::CALLS_AUDIO_TEST,
        ],
    )
    .await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    with_timeout("test start", pc.node.call_audio_test_start(phone_id)).await.unwrap();
    let call = CallState {
        id: "c1".into(),
        state: "active".into(),
        incoming: true,
        number: None,
        name: None,
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: None,
        quiet: None,
        silenced: false,
    };
    phone.node.call_changed(call).await.unwrap();
    // Any call on the phone keeps a new test out, even with its sound on the phone.
    let busy = pc.node.call_audio_test_start(phone_id).await;
    assert!(matches!(busy, Err(Error::Denied)), "{busy:?}");
    with_timeout("call audio", pc.node.call_audio_start(phone_id, "c1".into())).await.unwrap();
    // The test ended; its stream is refused now.
    assert!(matches!(pc.node.call_audio_test_open(phone_id).await, Err(Error::NotFound)));
    let _ = pc_id;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_streams_its_microphone_when_its_user_agrees() {
    use nectarlink_core::{MIC_LISTEN, MIC_STREAM, MirrorAudioConfig, MirrorSend, PacketKind};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIC_LISTEN]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIC_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // The PC asks; the phone asks its user (the platform), nothing streams yet.
    with_timeout("mic_start", pc.node.mic_start(phone_id)).await.unwrap();
    assert_eq!(*phone.platform.mic_asks.lock().unwrap(), ["start"]);

    // The user agreed: the phone streams 48 kHz mono.
    let stream = Arc::new(with_timeout("mic_open", phone.node.mic_open(pc_id)).await.unwrap());
    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate: 48_000, channels: 1 };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Frame, 10_000, vec![0u8; 960]),
            sender.send(PacketKind::Frame, 20_000, vec![1u8; 960]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    wait_for(&mut pc, "mic on", |e| matches!(e, NodeEvent::Mic { on: true, .. }).then_some(())).await;
    let deadline = std::time::Instant::now() + WAIT;
    while pc.platform.mic.got.lock().unwrap().len() < 3 {
        assert!(std::time::Instant::now() < deadline, "{:?}", pc.platform.mic.got.lock().unwrap());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(pc.platform.mic.got.lock().unwrap()[..3], ["config 48000 Hz x1", "audio 960", "audio 960"]);

    // The PC stops listening: the phone is told to stop recording.
    pc.node.mic_stop(phone_id).await;
    wait_for(&mut pc, "mic off", |e| matches!(e, NodeEvent::Mic { on: false, .. }).then_some(())).await;
    let deadline = std::time::Instant::now() + WAIT;
    while !phone.platform.mic_asks.lock().unwrap().contains(&"stop".to_owned()) {
        assert!(std::time::Instant::now() < deadline, "the phone wasn't told to stop");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // With the microphone off for the PC on the phone, the PC's ask is refused.
    phone.node.set_device_toggle(pc_id, "mic", false).unwrap();
    let denied = pc.node.mic_start(phone_id).await;
    assert!(matches!(denied, Err(Error::Denied)), "{denied:?}");
    assert_eq!(phone.platform.mic_asks.lock().unwrap().iter().filter(|a| *a == "start").count(), 1);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_can_start_its_microphone_for_a_pc_itself() {
    use nectarlink_core::{MIC_LISTEN, MIC_STREAM, MirrorAudioConfig, MirrorSend, PacketKind};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIC_LISTEN]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIC_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Started on the phone, as the webcam can be: the PC never asked.
    let stream = Arc::new(with_timeout("mic_open", phone.node.mic_open(pc_id)).await.unwrap());
    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate: 48_000, channels: 1 };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || sender.send(PacketKind::Config, 0, config.to_cbor()))
        .await
        .unwrap();
    assert_eq!(sent, MirrorSend::Queued);
    let device = wait_for(&mut pc, "mic on", |e| match e {
        NodeEvent::Mic { device, on: true, .. } => Some(*device),
        _ => None,
    })
    .await;
    assert_eq!(device, phone_id);
    assert!(phone.platform.mic_asks.lock().unwrap().is_empty(), "nobody was asked");

    // The phone is gone in the middle of it: the PC hears that nobody stopped it.
    phone.node.shutdown().await;
    wait_for(&mut pc, "the microphone lost", |e| {
        matches!(
            e,
            NodeEvent::Mic { on: false, lost: true, .. }
                | NodeEvent::LinkChanged { link: LinkState::Offline { .. }, .. }
        )
        .then_some(())
    })
    .await;
    pc.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_hears_when_the_phone_declines_its_microphone_request() {
    use nectarlink_core::{MIC_LISTEN, MIC_STREAM};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIC_LISTEN]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIC_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    with_timeout("mic_start", pc.node.mic_start(phone_id)).await.unwrap();
    // The user taps Not now: no sound ever came, and the PC stops waiting.
    phone.node.mic_stop(pc_id).await;
    let device = wait_for(&mut pc, "mic off", |e| match e {
        // A no, not a connection that went.
        NodeEvent::Mic { device, on: false, lost: false } => Some(*device),
        _ => None,
    })
    .await;
    assert_eq!(device, phone_id);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_without_mic_listen_refuses_a_phones_microphone() {
    use nectarlink_core::{MIC_STREAM, MirrorAudioConfig, PacketKind};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[MIC_STREAM]).await;
    pair_qr(&mut pc, &mut phone).await;
    let stream = Arc::new(with_timeout("mic_open", phone.node.mic_open(pc.node.device_id())).await.unwrap());
    let config = MirrorAudioConfig { codec: nectarlink_core::MIRROR_PCM.into(), rate: 48_000, channels: 1 };
    let sender = stream.clone();
    tokio::task::spawn_blocking(move || sender.send(PacketKind::Config, 0, config.to_cbor())).await.unwrap();
    // Nothing to wait on for sound that must not play: give it time to.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(pc.platform.mic.got.lock().unwrap().is_empty());
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// PC sound goes to the phone as PCM over the session, unchanged: the rate,
/// the channels and every byte (moved from scale_tests.rs, #1053). Small
/// frames go as datagrams, larger ones as messages, and both have to arrive.
#[tokio::test(flavor = "multi_thread")]
async fn pc_audio_pcm_arrives_intact() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    for (len, seed) in [(480, 1), (4000, 2)] {
        let pcm = data(len, seed);
        let deadline = tokio::time::Instant::now() + WAIT;
        let (from, rate, channels, got) = 'heard: loop {
            assert!(tokio::time::Instant::now() < deadline, "no frame of {len} bytes arrived");
            // Again now and then: a datagram may get lost.
            pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, pcm.clone()).await.expect("send PCM");
            while let Ok(event) = tokio::time::timeout(Duration::from_millis(500), phone.events.recv()).await
            {
                // A repeat of the frame before may still come: that isn't this one.
                if let Ok(NodeEvent::PcAudioFrame { device, sample_rate, channels, pcm: got }) = event
                    && got.len() == len
                {
                    break 'heard (device, sample_rate, channels, got);
                }
            }
        };
        assert_eq!((from, rate, channels), (pc_id, 48_000, 2));
        assert_eq!(got, pcm, "{len} bytes");
    }
}

/// The connection stands still while the sound goes on (#1803): what waited too long is left
/// out, and the newest arrives. One thread, and no await that gives it up, so nothing is sent
/// before all of it is queued.
#[tokio::test]
async fn pc_audio_that_waited_too_long_is_not_sent() {
    // Three seconds of sound, 5 ms each, numbered.
    const FRAMES: u32 = 600;
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    for n in 0..FRAMES {
        let mut pcm = vec![0u8; 960];
        pcm[..4].copy_from_slice(&n.to_le_bytes());
        pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, pcm).await.expect("send PCM");
    }

    let mut got = Vec::new();
    while let Ok(event) = tokio::time::timeout(Duration::from_secs(2), phone.events.recv()).await {
        if let Ok(NodeEvent::PcAudioFrame { pcm, .. }) = event {
            got.push(u32::from_le_bytes(pcm[..4].try_into().unwrap()));
        }
    }
    let oldest = got.iter().min().copied().expect("some sound arrives");
    assert!(oldest >= FRAMES - 80, "sound from {} ms before the end was sent", (FRAMES - oldest) * 5);
    assert!(got.iter().any(|n| *n >= FRAMES - 20), "the newest sound arrives: {got:?}");
}

/// The phone's Elevated helper may take its time to let a call's sound go: everything else goes
/// on meanwhile, and a stop that comes then still runs after the start.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_start_of_a_calls_sound_holds_nothing_up_and_is_stopped_after_it() {
    use nectarlink_core::CallState;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::CALLS_AUDIO]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (node, phone_id) = (pc.node.clone(), phone.node.device_id());
    let call = CallState {
        id: "c1".into(),
        state: "active".into(),
        incoming: true,
        number: None,
        name: None,
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: None,
        quiet: None,
        silenced: false,
    };
    phone.node.call_changed(call.clone()).await.unwrap();

    let held = |phone: &TestDevice| {
        let barrier = Arc::new(std::sync::Barrier::new(2));
        *phone.platform.held.lock().unwrap() = Some(("call_audio_requested", barrier.clone()));
        barrier
    };
    let wait = |barrier: &Arc<std::sync::Barrier>| {
        let barrier = barrier.clone();
        async move { tokio::task::spawn_blocking(move || barrier.wait()).await.map(drop).unwrap() }
    };
    let barrier = held(&phone);
    let asked = node.clone();
    let start = tokio::spawn(async move { asked.call_audio_start(phone_id, "c1".into()).await });
    with_timeout("the start under way", wait(&barrier)).await;
    node.call_audio_stop(phone_id).await;
    // Behind the stop on the control stream, so the phone has that too once it's answered.
    let other = nectarlink_protocol::Envelope::empty("not.a.message");
    let answer = node.request_for_test(phone_id, other).await;
    let early = phone.platform.call_audio_asks.lock().unwrap().clone();
    // Let go before anything is asserted, so its thread never hangs.
    *phone.platform.held.lock().unwrap() = None;
    wait(&barrier).await;
    assert!(matches!(answer, Err(Error::Unsupported)), "nothing was answered meanwhile: {answer:?}");
    assert!(early.is_empty(), "the stop waits for the start: {early:?}");
    with_timeout("the start", start).await.unwrap().unwrap();
    let asks = || phone.platform.call_audio_asks.lock().unwrap().clone();
    eventually("the start, then the stop", || asks() == ["start c1", "stop"]).await;

    // Hung up while the phone gets ready: the sound doesn't stay on the PC.
    let barrier = held(&phone);
    let start = tokio::spawn(async move { node.call_audio_start(phone_id, "c1".into()).await });
    with_timeout("the start under way", wait(&barrier)).await;
    phone.node.call_changed(CallState { state: "ended".into(), ..call }).await.unwrap();
    *phone.platform.held.lock().unwrap() = None;
    wait(&barrier).await;
    let over = with_timeout("the start", start).await.unwrap();
    assert!(matches!(over, Err(Error::NotFound)), "{over:?}");
    assert_eq!(asks(), ["start c1", "stop", "start c1", "stop"]);
}

/// The phone's Elevated helper may take its time to say which apps are in a voice chat:
/// everything else goes on meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_list_of_voice_chats_holds_nothing_up() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::CALLS_AUDIO_APP]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (node, phone_id) = (pc.node.clone(), phone.node.device_id());
    let ask = async move { node.call_audio_apps(phone_id).await };
    let (answers, chats) =
        with_timeout("the voice chats", answers_during(&pc, &phone, "call_audio_apps", ask)).await;
    assert!(answers, "the phone answered nothing while it looked for voice chats");
    assert_eq!(chats.unwrap().apps[0].package, "com.example.party");
}
