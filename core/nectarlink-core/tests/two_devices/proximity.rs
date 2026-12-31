// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- Proximity awareness (#862) ----

/// The PC's Bluetooth beacon: only while a paired phone asks for it, in a form
/// only paired phones recognise, and with a new secret once a phone is removed.
#[tokio::test(flavor = "multi_thread")]
async fn the_beacon_is_for_paired_phones_that_ask_for_it() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut quiet = device_with("Quiet", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut quiet).await;
    let pc_id = pc.node.device_id();
    let quiet_id = quiet.node.device_id();

    // This phone takes the secret but doesn't ask for the beacon: none.
    until("the quiet phone's secret", || !quiet.node.peer_beacon_frames(pc_id).is_empty()).await;
    assert_eq!(pc.node.beacon_frame(), None);

    let mut waker = device_with("Waker", DeviceKind::Phone, &[nectarlink_core::beacon::WAKE]).await;
    pair_qr(&mut pc, &mut waker).await;
    let waker_id = waker.node.device_id();
    until("the PC knows the phone wants it", || pc.node.peer_offers(waker_id, nectarlink_core::beacon::WAKE))
        .await;
    let frame = pc.node.beacon_frame().expect("a phone asks for it");
    assert_eq!(&frame[..5], nectarlink_core::beacon::MAGIC);
    // Nothing of the PC's device ID is in it.
    assert!(!frame.windows(4).any(|w| pc_id.as_bytes().windows(4).any(|id| id == w)));
    // Both phones recognise it.
    until("the waker's secret", || waker.node.peer_beacon_frames(pc_id).contains(&frame)).await;
    assert!(quiet.node.peer_beacon_frames(pc_id).contains(&frame));

    // The quiet phone is removed: a new secret, which only the waker gets.
    with_timeout("unpair", pc.node.unpair(quiet_id)).await.unwrap();
    let renewed = pc.node.beacon_frame().expect("the waker still asks for it");
    assert_ne!(renewed, frame);
    until("the waker's new secret", || waker.node.peer_beacon_frames(pc_id).contains(&renewed)).await;
    until("the removed phone forgets", || quiet.node.peer_beacon_frames(pc_id).is_empty()).await;

    // With the last phone that asked removed, it stops.
    with_timeout("unpair", pc.node.unpair(waker_id)).await.unwrap();
    assert_eq!(pc.node.beacon_frame(), None);
}

/// Waits until the phone has `pc`'s beacon secret, and gives the frame the
/// PC broadcasts now.
async fn beacon_frame_heard(phone: &TestDevice, pc: &TestDevice) -> Vec<u8> {
    let pc_id = pc.node.device_id();
    for _ in 0..200 {
        let frames = phone.node.peer_beacon_frames(pc_id);
        if frames.len() == 3 {
            return frames[1].to_vec();
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the phone never got the PC's beacon secret");
}

fn notify_while_near() -> nectarlink_core::ProximitySettings {
    nectarlink_core::ProximitySettings { notify: true, ..Default::default() }
}

#[tokio::test(flavor = "multi_thread")]
async fn notifications_are_held_while_the_phone_is_away_and_the_holds_compose() {
    use nectarlink_core::{ProximityReason, ProximityState};
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    grant_notification_access(&phone).await;
    phone.node.notifications_reset(vec![note("a", "com.chat", "Sam", false)]).await;
    wait_for(&mut pc, "first snapshot", |e| match e {
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 1 => {
            Some(())
        }
        _ => None,
    })
    .await;
    let frame = beacon_frame_heard(&phone, &pc).await;

    // On, in the same room, and nothing heard yet: away, held.
    phone.node.set_proximity_settings(pc_id, notify_while_near()).unwrap();
    let view = pc_hears_proximity(&mut pc, phone_id, "held", |v| v.notifications_held()).await;
    assert_eq!((view.state, view.reason), (ProximityState::Away, Some(ProximityReason::NotHeard)));
    assert!(view.gates.notify && !view.gates.control);

    phone.node.notification_posted(note("b", "com.chat", "Alex", false)).await;
    // The PC's own hold, on and off: its catch-up asks the phone, which is
    // still holding for being away, so nothing comes.
    pc.node.hold_notifications(true).await;
    pc.node.hold_notifications(false).await;
    let quiet = tokio::time::timeout(Duration::from_millis(1500), async {
        loop {
            match pc.events.recv().await {
                Ok(
                    NodeEvent::NotificationPosted { device, .. }
                    | NodeEvent::NotificationsReset { device, .. },
                ) if device == phone_id => {
                    return;
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(e) => panic!("events ended: {e}"),
            }
        }
    })
    .await;
    assert!(quiet.is_err(), "notifications reached the PC while the phone was away");

    // The beacon heard strongly: near, released, one snapshot with both.
    assert_eq!(phone.node.proximity_heard(&frame, -60), Some(pc_id));
    assert_eq!(phone.node.proximity_heard(b"NCTR\x02somebody", -40), None, "another PC's beacon");
    wait_for(&mut pc, "catch-up", |e| match e {
        NodeEvent::NotificationPosted { device, .. } if *device == phone_id => {
            panic!("a notification came through as a pop-up rather than the catch-up")
        }
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 2 => {
            Some(())
        }
        _ => None,
    })
    .await;
    let view = pc_hears_proximity(&mut pc, phone_id, "near", |v| v.state == ProximityState::Near).await;
    assert_eq!(view.reason, Some(ProximityReason::Ble));
    assert!(!view.notifications_held());

    // Near, but the PC holds (locked): still nothing, until it lets go.
    pc.node.hold_notifications(true).await;
    with_timeout("ping", pc.node.run_notification_action(phone_id, "a".into(), "1".into(), None)).await.ok();
    phone.node.notification_posted(note("c", "com.chat", "Kim", false)).await;
    pc.node.hold_notifications(false).await;
    wait_for(&mut pc, "catch-up after the PC's hold", |e| match e {
        NodeEvent::NotificationPosted { device, .. } if *device == phone_id => panic!("posted while held"),
        NodeEvent::NotificationsReset { device, items } if *device == phone_id && items.len() == 3 => {
            Some(())
        }
        _ => None,
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phone_says_why_it_cant_tell_and_the_pc_says_its_beacon_state() {
    use nectarlink_core::{PcBeacon, ProximityLevel, ProximityReason, ProximityState};
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    pc.node.set_beacon_state(PcBeacon::CantAdvertise).await;
    phone.node.set_proximity_settings(pc_id, notify_while_near()).unwrap();
    // The PC's word can reach the phone before the limit is on, and the phone
    // then reports "can't tell" once without listening; wait for the view
    // judged with the limit on, which listens.
    let view = wait_for(&mut phone, "can't tell", |e| match e {
        NodeEvent::Proximity { device, view: Some(v) }
            if *device == pc_id && v.state == ProximityState::Unknown && v.gates.notify =>
        {
            Some(v.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(view.reason, Some(ProximityReason::PcNoBeacon));
    assert_eq!(view.pc_beacon, Some(PcBeacon::CantAdvertise));
    assert!(view.scanning, "it still listens, in case the PC's word is out of date");
    // The first "can't tell" can predate the limit being switched on. Listen
    // for the one that carries it, the way the phone's own view above does.
    let seen = pc_hears_proximity(&mut pc, phone_id, "unknown", |v| {
        v.state == ProximityState::Unknown && v.gates.notify
    })
    .await;
    assert_eq!(seen.reason, Some(ProximityReason::PcNoBeacon));
    assert!(seen.notifications_held(), "can't tell counts as away");

    // Bluetooth off on the phone.
    pc.node.set_beacon_state(PcBeacon::Broadcasting).await;
    phone.node.set_proximity_radio(nectarlink_core::ProximityRadio::Off);
    pc_hears_proximity(&mut pc, phone_id, "bt off", |v| v.reason == Some(ProximityReason::BtOff)).await;

    // "I'm at <PC>".
    phone.node.set_proximity_override(pc_id, true);
    let seen = pc_hears_proximity(&mut pc, phone_id, "override", |v| v.state == ProximityState::Near).await;
    assert_eq!(seen.reason, Some(ProximityReason::Override));
    let own = phone.node.proximity(pc_id).unwrap();
    assert!(own.override_until_ms.is_some());
    phone.node.set_proximity_override(pc_id, false);
    pc_hears_proximity(&mut pc, phone_id, "override ended", |v| v.state != ProximityState::Near).await;

    // On the same network: no Bluetooth needed, so nothing to listen for.
    let network =
        nectarlink_core::ProximitySettings { level: ProximityLevel::Network, ..notify_while_near() };
    phone.node.set_proximity_settings(pc_id, network).unwrap();
    let seen = pc_hears_proximity(&mut pc, phone_id, "network", |v| v.state == ProximityState::Near).await;
    assert_eq!((seen.level, seen.reason), (ProximityLevel::Network, Some(ProximityReason::Network)));
    assert!(phone.node.proximity_scan_targets().is_empty());

    // "Ask on phone" from the PC's read-only row.
    assert!(pc.node.can_ask_proximity_on_phone(phone_id));
    assert!(pc.node.ask_proximity_on_phone(phone_id).await);
    wait_for(&mut phone, "asked on the phone", |e| match e {
        NodeEvent::ProximityAsked { pc } if *pc == pc_id => Some(()),
        _ => None,
    })
    .await;
    // Only a PC asks.
    assert!(!phone.node.ask_proximity_on_phone(pc_id).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pc_broadcasts_for_a_local_phone_judging_by_its_beacon_only() {
    use nectarlink_core::ProximityLevel;
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    assert_eq!(pc.node.beacon_frame(), None, "a new phone that doesn't ask to wake by it");

    phone.node.set_proximity_settings(pc_id, notify_while_near()).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "a limit on", |v| v.gates.notify).await;
    assert!(pc.node.beacon_frame().is_some(), "the phone listens for it");
    // The PC's beacon secret reaches the phone in a message of its own.
    until("the phone has the PC's beacon secret", || !phone.node.proximity_scan_targets().is_empty()).await;
    let targets = phone.node.proximity_scan_targets();
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].pc, pc_id);
    assert_eq!(targets[0].frames.len(), 3);
    assert!(targets[0].uuids.is_empty(), "this PC broadcasts manufacturer data");
    assert!(pc.node.beacon_uuid().is_some(), "the phone recognises the UUID form a Mac would send too");

    let network =
        nectarlink_core::ProximitySettings { level: ProximityLevel::Network, ..notify_while_near() };
    phone.node.set_proximity_settings(pc_id, network).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "network", |v| v.level == ProximityLevel::Network).await;
    assert_eq!(pc.node.beacon_frame(), None, "the network level needs no beacon");

    phone.node.set_proximity_settings(pc_id, nectarlink_core::ProximitySettings::default()).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "all off", |v| !v.gates.notify).await;
    assert_eq!(pc.node.beacon_frame(), None, "no limit on");

    // A PC with a "moves away" rule asks the phone to judge anyway.
    pc.node.set_proximity_watch(true, None).await;
    for _ in 0..200 {
        if pc.node.beacon_frame().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(pc.node.beacon_frame().is_some());
    for _ in 0..200 {
        if !phone.node.proximity_scan_targets().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(phone.node.proximity_scan_targets().len(), 1, "the phone listens for the PC that asked");

    phone.node.shutdown().await;
    wait_for(&mut pc, "the phone gone", |e| match e {
        NodeEvent::Proximity { device, view: None } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(pc.node.beacon_frame(), None, "not for a phone that's gone");
}

fn screen_options() -> nectarlink_core::MirrorStart {
    nectarlink_core::MirrorStart {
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
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn mirroring_needs_the_phone_near_and_stops_when_it_moves_away() {
    use nectarlink_core::{ProximityLevel, ProximitySettings};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let options = screen_options();

    let control_room = ProximitySettings { control: true, ..Default::default() };
    phone.node.set_proximity_settings(pc_id, control_room).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "control limit", |v| v.gates.control).await;
    let refused = with_timeout("refused", pc.node.mirror_start(phone_id, options.clone())).await;
    assert!(matches!(refused, Err(Error::PhoneAway)), "{refused:?}");
    // Find my phone always works.
    with_timeout("ring", pc.node.ring(phone_id, true)).await.expect("ring while away");
    with_timeout("ring off", pc.node.ring(phone_id, false)).await.expect("ring off");
    assert_eq!(*phone.platform.rings.lock().unwrap(), vec![true, false]);

    // Near (same network): it starts.
    let control_network = ProximitySettings { level: ProximityLevel::Network, ..control_room };
    phone.node.set_proximity_settings(pc_id, control_network).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "near", |v| v.state == nectarlink_core::ProximityState::Near).await;
    with_timeout("start", pc.node.mirror_start(phone_id, options)).await.expect("starts while near");

    let forbidden =
        || phone.platform.mirror_asks.lock().unwrap().iter().filter(|ask| *ask == "forbidden").count();
    let while_near = forbidden();

    // Away again: the phone says why by code, then stops with no reason
    // text, and the PC's "moves away" rules run for a confirmed move.
    phone.node.set_proximity_settings(pc_id, control_room).unwrap();
    let (mut notice, mut stopped, mut walked) = (None, false, None);
    wait_for(&mut pc, "notice, stop and move", |e| {
        match e {
            NodeEvent::MirrorEnded { .. } => panic!("a stop reason was sent"),
            NodeEvent::MirrorNotice { device, session: 0, code } if *device == phone_id => {
                notice = Some(code.clone());
            }
            NodeEvent::Mirroring { device, session: 0, on: false } if *device == phone_id => stopped = true,
            NodeEvent::PhoneWalked { device, away } if *device == phone_id => walked = Some(*away),
            _ => {}
        }
        (notice.is_some() && stopped && walked.is_some()).then_some(())
    })
    .await;
    assert_eq!(notice.as_deref(), Some(nectarlink_core::proximity::NOTICE_PHONE_AWAY));
    assert_eq!(walked, Some(true), "moved away");
    until("the phone's app keeps nothing for it", || forbidden() > while_near).await;
    // Its switch says the same, also with the PC gone.
    pc.node.shutdown().await;
    let while_away = forbidden();
    phone.node.set_device_toggle(pc_id, "mirroring", false).unwrap();
    until("nor with its switch off", || forbidden() > while_away).await;
}

/// New texts, calls and photos stay on the phone while it's away, older ones
/// can still be read, and the PC is caught up when it's back.
#[tokio::test(flavor = "multi_thread")]
async fn what_comes_in_while_the_phone_is_away_stays_on_it_until_its_back() {
    let caps = [
        nectarlink_core::SMS_READ,
        nectarlink_core::SMS_SEND,
        nectarlink_core::SMS_HISTORY,
        nectarlink_core::CALLS_LOG,
    ];
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::SMS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &caps).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let frame = beacon_frame_heard(&phone, &pc).await;
    phone.node.set_proximity_settings(pc_id, notify_while_near()).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "held", |v| v.notifications_held()).await;

    // A text from after it went away (odd dates came in, even ones were sent).
    let later = 4_000_000_000_001;
    phone.platform.newest_text.store(later, std::sync::atomic::Ordering::SeqCst);
    phone.node.sms_changed(Some("1".into())).await;
    let messages =
        with_timeout("older texts", pc.node.sms_messages(phone_id, "1".into(), None, 5)).await.unwrap();
    assert!(messages.iter().all(|m| m.date != later), "the new text stayed on the phone");
    assert!(!messages.is_empty(), "older ones can be read");
    // Nor does a search show it, neither as found nor as the conversation's latest text.
    let found = with_timeout("search", pc.node.sms_search(phone_id, "at ".into(), None, 5)).await.unwrap();
    assert_eq!(found.found.iter().map(|f| f.date).collect::<Vec<_>>(), [99, 98, 97, 96, 95]);
    assert!(found.threads.iter().all(|t| t.date == 99 && t.snippet == "at 99" && t.unread == 0));
    let new = with_timeout("its words", pc.node.sms_search(phone_id, format!("at {later}"), None, 5)).await;
    assert_eq!(new.unwrap(), Default::default(), "looking for its words says nothing either");
    // Sending is the other limit's, which is off.
    with_timeout("send", pc.node.sms_send(phone_id, vec!["+15550100".into()], "hi".into())).await.unwrap();

    // Back: told that texts changed, and only now.
    assert_eq!(phone.node.proximity_heard(&frame, -60), Some(pc_id));
    wait_for(&mut pc, "texts changed", |e| match e {
        NodeEvent::SmsChanged { device, thread } if *device == phone_id => {
            assert_eq!(*thread, None, "the one from while it was away was held");
            Some(())
        }
        _ => None,
    })
    .await;
    let messages = with_timeout("texts", pc.node.sms_messages(phone_id, "1".into(), None, 5)).await.unwrap();
    assert_eq!(messages[0].date, later);
    let found = with_timeout("found", pc.node.sms_search(phone_id, "at ".into(), None, 1)).await.unwrap();
    assert_eq!((found.found[0].date, found.threads[0].date), (later, later));
}

/// With mirroring and control only while near: no texts sent, no calls placed
/// and no photos read for a PC the phone is away from.
#[tokio::test(flavor = "multi_thread")]
async fn sending_calling_and_photos_need_the_phone_near() {
    use nectarlink_core::{ProximityLevel, ProximitySettings, ProximityState};
    let caps = [
        nectarlink_core::SMS_SEND,
        nectarlink_core::CALLS_DIAL,
        nectarlink_core::PHOTOS_READ,
        nectarlink_core::PHOTOS_STREAM,
    ];
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &caps).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let room = ProximitySettings { control: true, ..Default::default() };
    phone.node.set_proximity_settings(pc_id, room).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "control limit", |v| v.gates.control).await;

    let to = vec!["+15550100".to_owned()];
    let sent = with_timeout("send", pc.node.sms_send(phone_id, to.clone(), "hi".into())).await;
    assert!(matches!(sent, Err(Error::PhoneAway)), "{sent:?}");
    let dialed = with_timeout("dial", pc.node.call_dial(phone_id, "+15550100".into(), None)).await;
    assert!(matches!(dialed, Err(Error::PhoneAway)), "{dialed:?}");
    let listed = with_timeout("photos", pc.node.photo_list(phone_id, None, None, 5)).await;
    assert!(matches!(listed, Err(Error::PhoneAway)), "{listed:?}");
    let video = phone.dir.path().join("VID_1.mp4");
    std::fs::write(&video, [7u8; 100]).unwrap();
    phone.platform.photos.lock().unwrap().insert("video:1".into(), video);
    let part = with_timeout("a part", pc.node.photo_read(phone_id, "video:1", 0, 10)).await;
    assert!(matches!(part, Err(Error::PhoneAway)), "{part:?}");
    assert!(phone.platform.texts.lock().unwrap().is_empty());

    let network = ProximitySettings { level: ProximityLevel::Network, ..room };
    phone.node.set_proximity_settings(pc_id, network).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "near", |v| v.state == ProximityState::Near).await;
    with_timeout("send", pc.node.sms_send(phone_id, to, "hi".into())).await.unwrap();
    with_timeout("photos", pc.node.photo_list(phone_id, None, None, 5)).await.unwrap();
    let part = with_timeout("a part", pc.node.photo_read(phone_id, "video:1", 0, 10)).await.unwrap();
    assert_eq!(part.data.len(), 10);

    // Away again: the next read is refused, not only the first.
    phone.node.set_proximity_settings(pc_id, room).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "away", |v| v.state == ProximityState::Away).await;
    let part = with_timeout("a part", pc.node.photo_read(phone_id, "video:1", 10, 10)).await;
    assert!(matches!(part, Err(Error::PhoneAway)), "{part:?}");
}

/// Unpairing ends a mirroring as a lost connection does, and the limits set
/// for the PC go with it at once, not at the next start.
#[tokio::test(flavor = "multi_thread")]
async fn unpairing_stops_the_mirroring_and_forgets_the_limits() {
    use nectarlink_core::{ProximityLevel, ProximitySettings, ProximityState};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let limits = ProximitySettings { control: true, level: ProximityLevel::Network, ..Default::default() };
    phone.node.set_proximity_settings(pc_id, limits).unwrap();
    pc_hears_proximity(&mut pc, phone_id, "near", |v| v.gates.control && v.state == ProximityState::Near)
        .await;
    with_timeout("start", pc.node.mirror_start(phone_id, screen_options())).await.expect("starts");

    with_timeout("unpair", phone.node.unpair(pc_id)).await.unwrap();
    until("the phone stops capturing", || {
        phone.platform.mirror_asks.lock().unwrap().contains(&"stop 0".to_owned())
    })
    .await;
    assert_eq!(phone.node.proximity_settings(pc_id), ProximitySettings::default());
}
