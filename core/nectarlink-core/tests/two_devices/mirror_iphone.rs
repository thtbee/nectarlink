// SPDX-License-Identifier: MPL-2.0
//! A pretend iPhone's screen on a PC (docs/protocol/mirror.md §2.1): started and stopped
//! from either side, and ended by the app being stopped.

use nectarlink_core::{MirrorConfig, MirrorSend, MirrorStart, MirrorStream, PacketKind};
use nectarlink_protocol::{Envelope, messages::types};

use super::*;

const OPTIONS: MirrorStart = MirrorStart {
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
    no_prompt: false,
    notification_key: None,
    camera: false,
    monitor: None,
    continue_open: false,
    run: None,
};

/// A PC that shows a phone's screen when asked, and an iPhone whose app can record it.
async fn paired() -> (TestDevice, TestDevice, DeviceId, DeviceId) {
    let offers = [nectarlink_core::MIRROR_VIEW, nectarlink_core::MIRROR_VIEW_ASK];
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &offers).await;
    let mut phone = start_iphone_in(tempfile::tempdir().unwrap()).await;
    let caps = vec!["media.control".to_owned(), nectarlink_core::MIRROR_CAPTURE.into()];
    phone.node.update_power(PowerLevel::NotApplicable, caps).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    (pc, phone, pc_id, phone_id)
}

fn asks(dev: &TestDevice) -> Vec<String> {
    dev.platform.mirror_asks.lock().unwrap().clone()
}

fn count(dev: &TestDevice, what: &str) -> usize {
    asks(dev).iter().filter(|a| *a == what).count()
}

/// The PC asks, the iPhone's user picks the screen, and the picture is on the PC.
async fn share(pc: &mut TestDevice, phone: &TestDevice) -> Arc<MirrorStream> {
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let before = count(phone, "start 1920");
    with_timeout("start", pc.node.mirror_start(phone_id, OPTIONS)).await.unwrap();
    assert_eq!(count(phone, "start 1920"), before + 1);
    let stream = Arc::new(with_timeout("open", phone.node.mirror_open(pc_id)).await.unwrap());
    let config = MirrorConfig { codec: "h264".into(), width: 1206, height: 2622, session: 0, display: None };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        [
            sender.send(PacketKind::Config, 0, config.to_cbor()),
            sender.send(PacketKind::Keyframe, 1, vec![0; 40_000]),
        ]
    })
    .await
    .unwrap();
    assert!(sent.iter().all(|s| *s == MirrorSend::Queued), "{sent:?}");
    wait_for(pc, "the picture", |e| matches!(e, NodeEvent::Mirroring { on: true, .. }).then_some(())).await;
    stream
}

async fn stopped(pc: &mut TestDevice) -> Vec<String> {
    let mut notices = Vec::new();
    wait_for(pc, "the end", |e| match e {
        NodeEvent::MirrorNotice { code, .. } => {
            notices.push(code.clone());
            None
        }
        NodeEvent::Mirroring { on: false, .. } => Some(()),
        _ => None,
    })
    .await;
    notices
}

/// The stream is over at the iPhone too, so its app stops recording.
async fn closed(stream: &Arc<MirrorStream>) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while !stream.is_closed() {
        assert!(tokio::time::Instant::now() < deadline, "the iPhone's stream stays open");
        let s = stream.clone();
        tokio::task::spawn_blocking(move || s.send(PacketKind::Frame, 0, vec![0])).await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_iphones_screen_starts_and_stops_from_either_side() {
    let (mut pc, phone, pc_id, phone_id) = paired().await;

    // Started on the iPhone: the PC is asked, and asks back as for any phone.
    with_timeout("ask", phone.node.ask_pc_to_show_screen(pc_id)).await.unwrap();
    eventually("the PC's app hears it", || count(&pc, "show the phone's screen") == 1).await;
    assert_eq!(count(&phone, "start 1920"), 0, "the PC's app decides, and asks with an ordinary start");
    let stream = share(&mut pc, &phone).await;
    // Stopped on the iPhone.
    stream.close();
    phone.node.mirror_end(pc_id, 0, None).await;
    assert_eq!(stopped(&mut pc).await, Vec::<String>::new(), "stopped, not lost");

    // Started and stopped on the PC.
    let stream = share(&mut pc, &phone).await;
    let stops = count(&phone, "stop 0");
    pc.node.mirror_stop(phone_id, 0).await;
    stopped(&mut pc).await;
    eventually("the iPhone hears it", || count(&phone, "stop 0") > stops).await;
    closed(&stream).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_shows_a_phones_screen_only_where_mirroring_is_on() {
    let (pc, phone, pc_id, phone_id) = paired().await;
    pc.node.set_device_toggle(phone_id, "mirroring", false).unwrap();
    assert!(matches!(phone.node.ask_pc_to_show_screen(pc_id).await, Err(Error::Denied)));
    assert_eq!(count(&pc, "show the phone's screen"), 0);
    pc.node.set_device_toggle(phone_id, "mirroring", true).unwrap();
    phone.node.ask_pc_to_show_screen(pc_id).await.unwrap();

    // A PC from before it isn't asked.
    pc.node.update_power(PowerLevel::NotApplicable, vec![nectarlink_core::MIRROR_VIEW.into()]).await;
    let offers = || phone.node.peer_offers(pc_id, nectarlink_core::MIRROR_VIEW_ASK);
    eventually("the iPhone knows", || !offers()).await;
    assert!(matches!(phone.node.ask_pc_to_show_screen(pc_id).await, Err(Error::Unsupported)));
    // One that asks all the same is turned down, and so is another PC.
    let ask = Envelope::empty(types::MIRROR_VIEW_ASK);
    assert!(matches!(phone.node.request_for_test(pc_id, ask.clone()).await, Err(Error::Denied)));
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, &[]).await;
    let mut pc = pc;
    pair_qr(&mut pc, &mut laptop).await;
    assert!(matches!(laptop.node.request_for_test(pc_id, ask).await, Err(Error::Denied)));
    assert_eq!(count(&pc, "show the phone's screen"), 1);
}

/// iOS stops the app in the middle: the PC says why, the iPhone records no more, and
/// opening the app again shares nothing by itself.
#[tokio::test(flavor = "multi_thread")]
async fn an_iphone_that_falls_asleep_ends_its_screen_for_good() {
    let (mut pc, phone, _, phone_id) = paired().await;
    let stream = share(&mut pc, &phone).await;
    let (starts, stops) = (count(&phone, "start 1920"), count(&phone, "stop 0"));
    phone.node.suspend(Duration::from_secs(4)).await;
    assert_eq!(stopped(&mut pc).await, [nectarlink_core::MIRROR_PHONE_ASLEEP]);
    eventually("the iPhone's app is told", || count(&phone, "stop 0") > stops).await;
    closed(&stream).await;
    eventually("asleep", || pc.node.is_asleep(&phone_id)).await;
    assert!(matches!(pc.node.mirror_start(phone_id, OPTIONS).await, Err(Error::Offline)));

    phone.node.resume().await;
    eventually("back", || pc.node.session_epoch(&phone_id).is_some()).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(count(&phone, "start 1920"), starts, "nobody asked for it again");
    // Asked for again, it works as before.
    share(&mut pc, &phone).await;
}
