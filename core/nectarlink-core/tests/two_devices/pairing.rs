// SPDX-License-Identifier: MPL-2.0

use nectarlink_protocol::{
    Envelope,
    messages::{PairAccept, PairConfirmed, PairRequest, types},
};

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn qr_pairing_connects_both_devices() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;

    assert!(!pc.node.is_pairing(), "pairing mode ends after a successful pairing");
    let pc_peers = pc.node.paired_devices().unwrap();
    assert_eq!(pc_peers.len(), 1);
    assert_eq!(pc_peers[0].id, phone.node.device_id());
    assert_eq!(pc_peers[0].info.name, "Pixel");
    assert!(matches!(pc_peers[0].link, LinkState::Online { .. }));

    let phone_peers = phone.node.paired_devices().unwrap();
    assert_eq!(phone_peers.len(), 1);
    assert_eq!(phone_peers[0].info.name, "Desktop");
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_pairing_secret_is_rejected() {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = device("Pixel", DeviceKind::Phone).await;

    let mut uri = pc.node.pairing_start_qr().await.unwrap();
    uri.secret[0] ^= 0xFF; // as if an attacker guessed or altered the code
    let result = with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await;
    assert!(matches!(result, Err(Error::Denied)), "got {result:?}");
    assert!(pc.node.paired_devices().unwrap().is_empty());
    assert!(phone.node.paired_devices().unwrap().is_empty());
    assert!(pc.node.is_pairing(), "a single wrong attempt doesn't end pairing mode");
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_requires_pairing_mode() {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = device("Pixel", DeviceKind::Phone).await;

    // A link for the right device, but the PC isn't showing a code.
    let uri = PairingUri {
        id: pc.node.device_id(),
        secret: [1; 16],
        name: "Desktop".into(),
        addrs: pc.node.direct_addrs().await,
    };
    let result = with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await;
    assert!(result.is_err(), "pairing without pairing mode must fail");
    assert!(pc.node.paired_devices().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_codes_leave_the_qr_code_usable() {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = device("Pixel", DeviceKind::Phone).await;
    let uri = pc.node.pairing_start_qr().await.unwrap();
    let mut wrong = uri.clone();
    wrong.secret[3] ^= 1;
    for _ in 0..10 {
        let result = with_timeout("join", phone.node.pairing_join(&wrong.to_uri())).await;
        assert!(matches!(result, Err(Error::Denied)), "got {result:?}");
    }
    assert!(pc.node.is_pairing());
    with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await.expect("the right code still pairs");
}

/// The way to the PC opens only after the first dial gave up (its firewall is
/// allowed, Wi-Fi wakes up): the same try still pairs, with no failure shown.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_can_be_reached_a_moment_later_still_pairs() {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let mut uri = pc.node.pairing_start_qr().await.unwrap();
    let addrs = std::mem::take(&mut uri.addrs);
    let joiner = phone.node.clone();
    let task = tokio::spawn(async move { joiner.pairing_join(&uri.to_uri()).await });
    tokio::time::sleep(Duration::from_secs(2)).await;
    phone.node.add_known_addrs(pc.node.device_id(), &addrs);
    with_timeout("join", task).await.unwrap().expect("pairing succeeds");
    let failed = wait_for(&mut phone, "the outcome", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(why)) => Some(Some(why.clone())),
        NodeEvent::Pairing(PairingEvent::Paired(_)) => Some(None),
        _ => None,
    })
    .await;
    assert_eq!(failed, None);
}

/// Cancel on the PC in the middle isn't the network's fault.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_cancels_isnt_called_unreachable() {
    let (mut pc, mut phone, _) = start_nearby_setup().await;
    let pc_id = pc.node.device_id();
    let initiator = phone.node.clone();
    let task = tokio::spawn(async move { initiator.pairing_start_nearby(pc_id).await });
    sas_code(&mut phone).await;
    sas_code(&mut pc).await;
    pc.node.pairing_cancel();
    let result = with_timeout("nearby pairing", task).await.unwrap();
    assert!(matches!(result, Err(Error::Cancelled)), "got {result:?}");
    let why = wait_for(&mut phone, "the failure", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(why)) => Some(why.clone()),
        _ => None,
    })
    .await;
    assert_eq!(why, PairingFailure::Cancelled);
}

/// Nor does a PC that turns the request down say the codes differ, and its QR code stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_ignores_the_request_cancels_it() {
    let (mut pc, mut phone, _) = start_nearby_setup().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let initiator = phone.node.clone();
    let task = tokio::spawn(async move { initiator.pairing_start_nearby(pc_id).await });
    sas_code(&mut phone).await;
    let code = sas_code(&mut pc).await;
    pc.node.pairing_ignore(&phone_id, "not this one");
    pc.node.pairing_ignore(&phone_id, &code);
    let result = with_timeout("nearby pairing", task).await.unwrap();
    assert!(matches!(result, Err(Error::Cancelled)), "got {result:?}");
    assert!(pc.node.is_pairing());
}

/// A link from outside the app pairs by comparing codes, although it has the secret.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_from_outside_the_app_compares_codes() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let link = pc.node.pairing_start_qr().await.unwrap().to_uri();
    phone.node.add_known_addrs(pc_id, &pc.node.direct_addrs().await);
    let joiner = phone.node.clone();
    let task = tokio::spawn(async move { joiner.pairing_join_compared(&link).await });

    let code = |dev: &NodeEvent| match dev {
        NodeEvent::Pairing(PairingEvent::SasCode { peer, code, device, asked }) => {
            Some((*peer, code.clone(), device.kind, asked.to_owned()))
        }
        _ => None,
    };
    let at_phone = wait_for(&mut phone, "the phone's code", code).await;
    let at_pc = wait_for(&mut pc, "the PC's code", code).await;
    assert_eq!(at_phone.1, at_pc.1, "both show the same code");
    assert_eq!((at_phone.0, at_phone.2, at_phone.3), (pc_id, DeviceKind::Desktop, false));
    assert_eq!((at_pc.0, at_pc.2, at_pc.3), (phone_id, DeviceKind::Phone, true), "the PC was asked");

    assert!(
        matches!(pc.node.pairing_answer(&pc_id, &at_pc.1, true), Err(Error::NotPairing)),
        "an answer about another device changes nothing"
    );
    phone.node.pairing_answer(&pc_id, &at_phone.1, true).unwrap();
    pc.node.pairing_answer(&phone_id, &at_pc.1, true).unwrap();
    with_timeout("pairing", task).await.unwrap().expect("pairing succeeds");
    wait_online(&mut phone, pc_id).await;
}

/// A phone pairs only with another device: one reached at its own address is another app there.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_doesnt_pair_with_an_app_on_itself() {
    init_logging();
    let other = device("Desktop", DeviceKind::Desktop).await;
    let dir = tempfile::tempdir().unwrap();
    let mut config = NodeConfig::new(dir.path(), info("Pixel", DeviceKind::Phone), "0.0.1-test");
    config.lan_discovery = false;
    config.key_protector = Some(Arc::new(PlainKeyProtector));
    config.pair_other_devices_only = true;
    let phone = Node::start(config, Arc::new(RecordingPlatform::default())).await.expect("node starts");
    let uri = other.node.pairing_start_qr().await.unwrap();
    let result = with_timeout("join", phone.pairing_join(&uri.to_uri())).await;
    assert!(matches!(result, Err(Error::Denied)), "got {result:?}");
    assert!(phone.paired_devices().unwrap().is_empty());
    assert!(other.node.paired_devices().unwrap().is_empty());
    phone.shutdown().await;
}

async fn sas_code(dev: &mut TestDevice) -> String {
    wait_for(dev, "6-digit code", |e| match e {
        NodeEvent::Pairing(PairingEvent::SasCode { code, .. }) => Some(code.clone()),
        _ => None,
    })
    .await
}

async fn start_nearby_setup() -> (TestDevice, TestDevice, Vec<SocketAddr>) {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = device("Pixel", DeviceKind::Phone).await;
    // The PC shows its pairing screen; the phone picks it from the nearby list.
    pc.node.pairing_start_qr().await.unwrap();
    let addrs = pc.node.direct_addrs().await;
    phone.node.add_known_addrs(pc.node.device_id(), &addrs);
    (pc, phone, addrs)
}

#[tokio::test(flavor = "multi_thread")]
async fn nearby_pairing_with_matching_codes() {
    let (mut pc, mut phone, _) = start_nearby_setup().await;
    let pc_id = pc.node.device_id();
    let initiator = phone.node.clone();
    let task = tokio::spawn(async move { initiator.pairing_start_nearby(pc_id).await });

    let (phone_code, pc_code) = (sas_code(&mut phone).await, sas_code(&mut pc).await);
    assert_eq!(phone_code, pc_code, "both screens show the same code");
    assert_eq!(phone_code.len(), 6);

    phone.node.pairing_confirm(true).unwrap();
    pc.node.pairing_confirm(true).unwrap();
    with_timeout("nearby pairing", task).await.unwrap().expect("pairing succeeds");

    wait_online(&mut phone, pc_id).await;
    assert_eq!(pc.node.paired_devices().unwrap().len(), 1);
    assert_eq!(phone.node.paired_devices().unwrap().len(), 1);
}

/// The PC's pairing screen lists the phone too, and its Pair button starts
/// the pairing from the PC's side. The phone takes it while its own pairing
/// screen is open (the app makes it accept pairing then, as a PC does).
#[tokio::test(flavor = "multi_thread")]
async fn nearby_pairing_started_from_the_pc() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    // Both pairing screens are open: each device accepts pairing.
    pc.node.pairing_start_qr().await.unwrap();
    phone.node.pairing_start_qr().await.unwrap();
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);

    let initiator = pc.node.clone();
    let task = tokio::spawn(async move { initiator.pairing_start_nearby(phone_id).await });
    let (pc_code, phone_code) = (sas_code(&mut pc).await, sas_code(&mut phone).await);
    assert_eq!(pc_code, phone_code, "both screens show the same code");
    pc.node.pairing_confirm(true).unwrap();
    phone.node.pairing_confirm(true).unwrap();
    with_timeout("nearby pairing from the PC", task).await.unwrap().expect("pairing succeeds");

    wait_online(&mut pc, phone_id).await;
    assert_eq!(phone.node.paired_devices().unwrap().len(), 1);
    assert_eq!(phone.node.paired_devices().unwrap()[0].id, pc_id);
}

/// A device that isn't accepting pairing refuses one started from the other
/// side: what the phone did before its pairing screen accepted pairing.
#[tokio::test(flavor = "multi_thread")]
async fn nearby_pairing_is_refused_by_a_device_not_accepting_it() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = device("Pixel", DeviceKind::Phone).await;
    let phone_id = phone.node.device_id();
    pc.node.pairing_start_qr().await.unwrap();
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    let result = with_timeout("refused pairing", pc.node.pairing_start_nearby(phone_id)).await;
    assert!(result.is_err(), "the phone isn't accepting pairing");
    assert!(phone.node.paired_devices().unwrap().is_empty());
    // Said as "open its pairing screen", not as a network problem (#514).
    wait_for(&mut pc, "not pairing", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::NotPairing)) => Some(()),
        NodeEvent::Pairing(PairingEvent::Failed(other)) => panic!("failed as {other:?}"),
        _ => None,
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nearby_pairing_fails_if_either_user_declines() {
    let (mut pc, mut phone, _) = start_nearby_setup().await;
    let pc_id = pc.node.device_id();
    let initiator = phone.node.clone();
    let task = tokio::spawn(async move { initiator.pairing_start_nearby(pc_id).await });

    sas_code(&mut phone).await;
    sas_code(&mut pc).await;
    phone.node.pairing_confirm(true).unwrap();
    pc.node.pairing_confirm(false).unwrap(); // codes didn't match on the PC

    let result = with_timeout("nearby pairing", task).await.unwrap();
    assert!(matches!(result, Err(Error::Denied)), "the phone learns the PC rejected: {result:?}");
    wait_for(&mut pc, "declined", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::Declined)) => Some(()),
        _ => None,
    })
    .await;
    assert!(pc.node.paired_devices().unwrap().is_empty());
    assert!(phone.node.paired_devices().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn second_nearby_pairing_is_refused_while_one_awaits_confirmation() {
    let (mut pc, mut phone_a, addrs) = start_nearby_setup().await;
    let pc_id = pc.node.device_id();
    let phone_b = device("Other", DeviceKind::Phone).await;
    phone_b.node.add_known_addrs(pc_id, &addrs);

    let initiator_a = phone_a.node.clone();
    let task_a = tokio::spawn(async move { initiator_a.pairing_start_nearby(pc_id).await });
    let (code_a, code_pc) = (sas_code(&mut phone_a).await, sas_code(&mut pc).await);
    assert_eq!(code_a, code_pc);

    // A second phone tries to pair while the PC is waiting for the user to
    // confirm the first phone's 6-digit code.
    let second = with_timeout("second nearby", phone_b.node.pairing_start_nearby(pc_id)).await;
    assert!(matches!(second, Err(Error::Denied)), "second ceremony is refused: {second:?}");

    // The first ceremony's decision channel is untouched and still completes.
    phone_a.node.pairing_confirm(true).unwrap();
    pc.node.pairing_confirm(true).unwrap();
    with_timeout("first nearby", task_a).await.unwrap().expect("first pairing succeeds");
    assert_eq!(pc.node.paired_devices().unwrap().len(), 1);
    assert_eq!(pc.node.paired_devices().unwrap()[0].id, phone_a.node.device_id());
    assert!(phone_b.node.paired_devices().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn after_too_many_failed_nearby_attempts_only_the_qr_code_pairs() {
    let (mut pc, mut phone, _) = start_nearby_setup().await;
    let pc_id = pc.node.device_id();
    let code = pc.node.pairing_start_qr().await.unwrap().to_uri();
    for _ in 0..5 {
        let initiator = phone.node.clone();
        let task = tokio::spawn(async move { initiator.pairing_start_nearby(pc_id).await });
        sas_code(&mut phone).await;
        sas_code(&mut pc).await;
        phone.node.pairing_confirm(false).unwrap();
        let _ = with_timeout("nearby attempt", task).await.unwrap();
        let why = wait_for(&mut pc, "attempt failed", |e| match e {
            NodeEvent::Pairing(PairingEvent::Failed(why)) => Some(why.clone()),
            _ => None,
        })
        .await;
        // The phone's "no" gets here before its connection closes.
        assert_eq!(why, PairingFailure::Rejected);
    }
    let refused = with_timeout("a sixth", phone.node.pairing_start_nearby(pc_id)).await;
    assert!(refused.is_err(), "5 failed nearby attempts end nearby pairing");
    wait_for(&mut phone, "that it isn't ready to pair", |e| {
        matches!(e, NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::NotPairing))).then_some(())
    })
    .await;
    assert!(pc.node.is_pairing(), "the QR code is still up");
    with_timeout("by QR code", phone.node.pairing_join(&code)).await.expect("it still works");
}

#[tokio::test(flavor = "multi_thread")]
async fn unpairing_is_mirrored_on_the_other_device() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    with_timeout("ring before unpair", phone.node.ring(pc_id, true)).await.unwrap();
    with_timeout("unpair", phone.node.unpair(pc_id)).await.unwrap();
    let phone_id = phone.node.device_id();
    wait_for(&mut pc, "device removed", |e| match e {
        NodeEvent::DeviceRemoved(id) if *id == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(*pc.platform.rings.lock().unwrap(), [true, false]);
    assert!(pc.node.paired_devices().unwrap().is_empty());
    assert!(phone.node.paired_devices().unwrap().is_empty());
    assert!(matches!(pc.node.ring(phone_id, true).await, Err(Error::NotPaired)));
}

#[tokio::test(flavor = "multi_thread")]
async fn qr_pairing_recovers_after_an_offline_unpair() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // The phone is offline when the PC forgets it, so it cannot receive pair.revoke.
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    with_timeout("offline unpair", pc.node.unpair(phone_id)).await.unwrap();
    assert!(pc.node.paired_devices().unwrap().is_empty());

    let TestDevice { node: old_node, dir, .. } = phone;
    drop(old_node);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    assert_eq!(phone.node.device_id(), phone_id);
    let stale = phone.node.paired_devices().unwrap();
    assert_eq!(stale.len(), 1);
    assert_eq!(stale[0].id, pc_id);

    // Explicit pairing must work even with a stale pairing on the joining device.
    pair_qr(&mut pc, &mut phone).await;
    let pc_peers = pc.node.paired_devices().unwrap();
    let phone_peers = phone.node.paired_devices().unwrap();
    assert_eq!(pc_peers.len(), 1);
    assert_eq!(pc_peers[0].id, phone_id);
    assert_eq!(phone_peers.len(), 1);
    assert_eq!(phone_peers[0].id, pc_id);
    // The phone was dialing its old pairing meanwhile: that connection can take the place of
    // this one while the ring is on its way, and it isn't sent twice by itself.
    with_timeout("ring after pairing again", async {
        while let Err(e) = pc.node.ring(phone_id, true).await {
            assert!(matches!(e, Error::Offline), "{e}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Paired again while connected: the connection stays, so nothing says "online"
/// afterwards, and the device has to come with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_paired_again_while_connected_stays_online() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let uri = pc.node.pairing_start_qr().await.unwrap();
    with_timeout("join again", phone.node.pairing_join(&uri.to_uri())).await.expect("pairing succeeds");
    for (dev, peer) in [(&mut phone, pc_id), (&mut pc, phone_id)] {
        let added = wait_for(dev, "device added again", |e| match e {
            NodeEvent::DeviceAdded(d) if d.id == peer => Some(d.clone()),
            _ => None,
        })
        .await;
        assert!(matches!(added.link, LinkState::Online { .. }), "{}: {:?}", dev.name, added.link);
    }

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Paired again after "Stop reconnecting" on both (#1730, #1750): pairing turns
/// reconnecting back on, so neither turns the other away.
#[tokio::test(flavor = "multi_thread")]
async fn pairing_again_turns_reconnecting_back_on() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    phone.node.set_reconnect(pc_id, false).unwrap();
    pc.node.set_reconnect(phone_id, false).unwrap();
    wait_offline(&mut pc, phone_id).await;
    wait_offline(&mut phone, pc_id).await;

    pair_qr(&mut pc, &mut phone).await;
    for dev in [&pc, &phone] {
        assert!(dev.node.paired_devices().unwrap()[0].reconnect, "{} reconnects again", dev.name);
    }
    with_timeout("ring after pairing again", pc.node.ring(phone_id, true)).await.expect("the ring arrives");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Pairing again turns reconnecting back on at both ends at once, so the higher ID gives the
/// lower one a moment, as after any pairing. Both used to dial at once: of the two
/// connections one was dropped, with the ring that had just gone out over it.
#[tokio::test(flavor = "multi_thread")]
async fn pairing_again_after_stop_reconnecting_dials_from_one_side_first() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let (low, high) = if pc_id < phone_id { (&pc.node, &phone.node) } else { (&phone.node, &pc.node) };
    let (low, high) = (low.clone(), high.clone());
    // The first connection is the higher ID's, so its wait before that dial is over.
    let low_dial = low.hold_at("dial.start");
    pair_qr(&mut pc, &mut phone).await;
    low_dial.release();
    stop_reconnecting(&mut pc, &mut phone).await;

    // So that the higher ID has no connection when it comes to its own dial.
    let low_dial = low.hold_at("dial.start");
    let mut deferred = high.hold_at("dial.deferred");
    let uri = pc.node.pairing_start_qr().await.unwrap();
    with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await.expect("pairing succeeds");
    with_timeout("the higher ID to defer its dial", deferred.reached()).await;
    low_dial.release();
    deferred.release();
    wait_online(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// The same when the higher ID still waits to dial after the first pairing: that wait can end
/// at any moment now, so it waits anew.
#[tokio::test(flavor = "multi_thread")]
async fn pairing_again_starts_the_wait_before_a_dial_over() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let (low, high) = if pc_id < phone_id { (&pc.node, &phone.node) } else { (&phone.node, &pc.node) };
    let (low, high) = (low.clone(), high.clone());
    let mut first = high.hold_at("dial.deferred");
    pair_qr(&mut pc, &mut phone).await;
    with_timeout("the higher ID to defer its first dial", first.reached()).await;
    stop_reconnecting(&mut pc, &mut phone).await;

    let low_dial = low.hold_at("dial.start");
    let uri = pc.node.pairing_start_qr().await.unwrap();
    with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await.expect("pairing succeeds");
    let mut again = high.hold_at("dial.deferred");
    first.release();
    with_timeout("the higher ID to defer its dial again", again.reached()).await;
    low_dial.release();
    again.release();
    wait_online(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// "Stop reconnecting" on both, and both offline.
async fn stop_reconnecting(pc: &mut TestDevice, phone: &mut TestDevice) {
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_reconnect(pc_id, false).unwrap();
    pc.node.set_reconnect(phone_id, false).unwrap();
    wait_offline(pc, phone_id).await;
    wait_offline(phone, pc_id).await;
}

/// Nearby pairing between two devices that were paired before (#404): once
/// after a normal unpair, and once after an unpair the PC never heard about,
/// so the PC still has the phone.
#[tokio::test(flavor = "multi_thread")]
async fn nearby_pairing_works_again_after_unpairing() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Unpaired from the phone while both are online: both forget.
    with_timeout("unpair", phone.node.unpair(pc_id)).await.unwrap();
    wait_for(&mut pc, "device removed", |e| match e {
        NodeEvent::DeviceRemoved(id) if *id == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert!(pc.node.paired_devices().unwrap().is_empty());

    nearby_pair(&mut pc, &mut phone).await;
    with_timeout("ring after pairing again", pc.node.ring(phone_id, true)).await.unwrap();

    // Unpaired on the phone while the PC is away: the PC keeps a stale pairing.
    pc.node.shutdown().await;
    let TestDevice { node: old_pc, dir, .. } = pc;
    drop(old_pc);
    with_timeout("offline unpair", phone.node.unpair(pc_id)).await.unwrap();
    let mut pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    assert_eq!(pc.node.paired_devices().unwrap().len(), 1, "the PC still has the phone");

    nearby_pair(&mut pc, &mut phone).await;
    assert_eq!(pc.node.paired_devices().unwrap().len(), 1);
    assert_eq!(phone.node.paired_devices().unwrap().len(), 1);
    with_timeout("ring after the stale pairing", pc.node.ring(phone_id, true)).await.unwrap();

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// The PC shows its pairing screen, the phone picks it, both confirm.
async fn nearby_pair(pc: &mut TestDevice, phone: &mut TestDevice) {
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.pairing_start_qr().await.unwrap();
    phone.node.add_known_addrs(pc_id, &pc.node.direct_addrs().await);
    let initiator = phone.node.clone();
    let task = tokio::spawn(async move { initiator.pairing_start_nearby(pc_id).await });
    let (phone_code, pc_code) = (sas_code(phone).await, sas_code(pc).await);
    assert_eq!(phone_code, pc_code);
    phone.node.pairing_confirm(true).unwrap();
    pc.node.pairing_confirm(true).unwrap();
    with_timeout("nearby pairing", task).await.unwrap().expect("pairing succeeds");
    wait_online(phone, pc_id).await;
    wait_online(pc, phone_id).await;
}

/// A phone whose app reports `install_id` (the same on this phone after a reinstall).
pub(super) async fn phone_with_install_id(name: &'static str, install_id: &str) -> TestDevice {
    init_logging();
    let dir = tempfile::tempdir().unwrap();
    let mut phone_info = info(name, DeviceKind::Phone);
    phone_info.install_id = Some(install_id.into());
    let mut config = NodeConfig::new(dir.path(), phone_info, "0.0.1-test");
    config.lan_discovery = false;
    config.away_mode = false;
    config.key_protector = Some(Arc::new(PlainKeyProtector));
    config.capabilities = vec!["media.control".into()];
    let platform = Arc::new(RecordingPlatform::default());
    let node = Node::start(config, platform.clone()).await.expect("node starts");
    let events = node.events();
    TestDevice { node, events, platform, dir, name }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reinstalled_phone_replaces_its_old_pairing() {
    const INSTALL: &str = "0123456789abcdef0123456789abcdef";
    let mut pc = device("pc", DeviceKind::Desktop).await;
    let mut old = phone_with_install_id("phone", INSTALL).await;
    pair_qr(&mut pc, &mut old).await;
    let old_id = old.node.device_id();
    old.node.shutdown().await;
    wait_for(&mut pc, "old phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == old_id => Some(()),
        _ => None,
    })
    .await;

    // Reinstalled: a new identity, the same install ID. Pairing it replaces the old entry.
    let mut new = phone_with_install_id("phone", INSTALL).await;
    let mut pc_events = pc.node.events();
    pair_qr(&mut pc, &mut new).await;
    let new_id = new.node.device_id();
    let mut removed = false;
    while let Ok(event) = pc_events.try_recv() {
        removed |= matches!(event, NodeEvent::DeviceRemoved(device) if device == old_id);
    }
    assert!(removed, "the old entry is announced as removed");
    assert_eq!(pc.node.replaced_devices().unwrap(), [(old_id, new_id)], "and who it is now");
    let ids: Vec<nectarlink_core::DeviceId> =
        pc.node.paired_devices().unwrap().into_iter().map(|d| d.id).collect();
    assert_eq!(ids, vec![new_id]);

    pc.node.shutdown().await;
    new.node.shutdown().await;
}

/// A send that's paused goes along to the phone's new pairing, as those that wait do.
#[tokio::test(flavor = "multi_thread")]
async fn a_paused_send_goes_along_to_a_reinstalled_phone() {
    const INSTALL: &str = "0123456789abcdef0123456789abcdef";
    let mut pc = device("pc", DeviceKind::Desktop).await;
    let mut old = phone_with_install_id("phone", INSTALL).await;
    pair_qr(&mut pc, &mut old).await;
    let old_id = old.node.device_id();
    let src = tempfile::tempdir().unwrap();
    let big = data(64 * 1024 * 1024, 29);
    let id = pc.node.send_files(old_id, vec![outgoing(src.path(), "big.bin", &big)]).await.unwrap();
    wait_transfer(&mut old, &id, "receiving", |t| (t.state == TransferState::Running).then_some(())).await;
    pc.node.pause_transfer(&id);
    wait_transfer(&mut pc, &id, "paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    old.node.shutdown().await;
    wait_offline(&mut pc, old_id).await;

    let mut new = phone_with_install_id("phone", INSTALL).await;
    pair_qr(&mut pc, &mut new).await;
    let new_id = new.node.device_id();
    let queue = pc.node.send_queue(Some(new_id)).unwrap();
    assert_eq!(queue.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), [id.as_str()]);
    pc.node.resume_transfer(&id);
    let received = wait_transfer(&mut new, &id, "received by the new one", saved).await;
    assert!(std::fs::read(&received[0]).unwrap() == big, "whole");

    pc.node.shutdown().await;
    new.node.shutdown().await;
}

/// A PC's app in the account `account` (`None`: a version that doesn't say), with its
/// data in `dir`. Every account has the PC's one install ID.
async fn pc_account(dir: tempfile::TempDir, account: Option<&str>) -> TestDevice {
    pc_at(dir, account, None).await
}

/// [`pc_account`] on the PC whose hardware says it's `computer`.
async fn pc_at(dir: tempfile::TempDir, account: Option<&str>, computer: Option<&str>) -> TestDevice {
    init_logging();
    let mut pc_info = info("pc", DeviceKind::Desktop);
    pc_info.install_id = Some("0123456789abcdef0123456789abcdef".into());
    let mut config = NodeConfig::new(dir.path(), pc_info, "0.0.1-test");
    config.account = account.map(str::to_owned);
    config.computer = computer.map(str::to_owned);
    config.lan_discovery = false;
    config.away_mode = false;
    config.key_protector = Some(Arc::new(PlainKeyProtector));
    let platform = Arc::new(RecordingPlatform::default());
    let node = Node::start(config, platform.clone()).await.expect("node starts");
    let events = node.events();
    TestDevice { node, events, platform, dir, name: "pc" }
}

async fn wait_offline(dev: &mut TestDevice, peer: nectarlink_core::DeviceId) {
    wait_for(dev, "the peer offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == peer => Some(()),
        _ => None,
    })
    .await;
}

fn paired_with(dev: &TestDevice) -> Vec<nectarlink_core::DeviceId> {
    dev.node.paired_devices().unwrap().into_iter().map(|d| d.id).collect()
}

/// Two Windows accounts on one PC, both paired with the phone. The first was paired by a
/// version that didn't say which account it is, and says so once it's updated.
#[tokio::test(flavor = "multi_thread")]
async fn two_accounts_on_one_pc_stay_paired_and_a_reinstalled_one_is_replaced() {
    let mut phone = device("phone", DeviceKind::Phone).await;
    let mut first = pc_account(tempfile::tempdir().unwrap(), None).await;
    let first_id = first.node.device_id();
    pair_qr(&mut first, &mut phone).await;
    first.node.shutdown().await;
    wait_offline(&mut phone, first_id).await;

    // Updated: it connects, and the phone learns its account.
    let mut first = pc_account(first.dir, Some("S-1-5-21-1-1001")).await;
    let phone_id = phone.node.device_id();
    first.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    wait_online(&mut first, phone_id).await;
    wait_online(&mut phone, first_id).await;
    first.node.shutdown().await;
    wait_offline(&mut phone, first_id).await;

    // The other account, paired from the phone's nearby list.
    let mut second = pc_account(tempfile::tempdir().unwrap(), Some("S-1-5-21-1-1002")).await;
    let second_id = second.node.device_id();
    pair_nearby_from(&mut phone, &mut second).await;
    let mut both = paired_with(&phone);
    both.sort_by_key(|id| id.0);
    let mut expected = vec![first_id, second_id];
    expected.sort_by_key(|id| id.0);
    assert_eq!(both, expected, "both accounts stay paired");
    second.node.shutdown().await;
    wait_offline(&mut phone, second_id).await;

    // The first account's app reinstalled: a new identity, in the same account.
    let mut again = pc_account(tempfile::tempdir().unwrap(), Some("S-1-5-21-1-1001")).await;
    pair_qr(&mut again, &mut phone).await;
    let mut left = paired_with(&phone);
    left.sort_by_key(|id| id.0);
    let mut expected = vec![again.node.device_id(), second_id];
    expected.sort_by_key(|id| id.0);
    assert_eq!(left, expected, "only its own old entry is replaced");

    again.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Two PCs with a copy of one Windows: the same install ID and the same account. The first
/// was paired by a version that didn't say which PC it is, and says so once it's updated.
#[tokio::test(flavor = "multi_thread")]
async fn two_pcs_with_a_copy_of_one_windows_stay_paired_and_a_reinstalled_one_is_replaced() {
    const ACCOUNT: Option<&str> = Some("S-1-5-21-1-1001");
    let new_dir = || tempfile::tempdir().unwrap();
    let mut phone = device("phone", DeviceKind::Phone).await;
    let phone_id = phone.node.device_id();
    let mut first = pc_at(new_dir(), ACCOUNT, None).await;
    let first_id = first.node.device_id();
    pair_qr(&mut first, &mut phone).await;
    first.node.shutdown().await;
    wait_offline(&mut phone, first_id).await;

    let mut first = pc_at(first.dir, ACCOUNT, Some("one")).await;
    first.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    wait_online(&mut first, phone_id).await;
    wait_online(&mut phone, first_id).await;
    first.node.shutdown().await;
    wait_offline(&mut phone, first_id).await;

    // The other PC shows the code: it says which it is in `pair.accept`.
    let mut second = pc_at(new_dir(), ACCOUNT, Some("two")).await;
    let second_id = second.node.device_id();
    pair_qr(&mut second, &mut phone).await;
    let sorted = |mut ids: Vec<nectarlink_core::DeviceId>| {
        ids.sort_by_key(|id| id.0);
        ids
    };
    assert_eq!(sorted(paired_with(&phone)), sorted(vec![first_id, second_id]), "both PCs stay paired");
    second.node.shutdown().await;
    wait_offline(&mut phone, second_id).await;

    // The first PC's app reinstalled, and paired from there: it says so in `pair.done`.
    let mut again = pc_at(new_dir(), ACCOUNT, Some("one")).await;
    let again_id = again.node.device_id();
    pair_nearby_from(&mut again, &mut phone).await;
    assert_eq!(sorted(paired_with(&phone)), sorted(vec![again_id, second_id]), "only its own old entry goes");

    again.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A device's end of the pairing connection without an app behind it, to say what an app
/// wouldn't, or what an older one does.
async fn bare_end() -> iroh::Endpoint {
    iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .crypto_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .relay_mode(iroh::RelayMode::Disabled)
        .alpns(vec![nectarlink_protocol::ALPN_PAIR.to_vec()])
        .clear_ip_transports()
        .bind_addr(SocketAddr::from(([127, 0, 0, 1], 0)))
        .unwrap()
        .bind()
        .await
        .unwrap()
}

fn bare_id(end: &iroh::Endpoint) -> DeviceId {
    DeviceId(*end.id().as_bytes())
}

async fn say(send: &mut iroh::endpoint::SendStream, env: Envelope) {
    nectarlink_protocol::write_frame(send, &env.to_cbor()).await.unwrap();
}

/// The next message, or `None` when the stream or the connection ended.
async fn hear(recv: &mut iroh::endpoint::RecvStream) -> Option<Envelope> {
    let frame = nectarlink_protocol::read_frame(recv).await.ok()??;
    Some(Envelope::from_cbor(&frame).unwrap())
}

/// The code a connection was closed with by the other end.
async fn closed_with(conn: &iroh::endpoint::Connection) -> Option<u64> {
    match conn.closed().await {
        iroh::endpoint::ConnectionError::ApplicationClosed(close) => Some(close.error_code.into_inner()),
        _ => None,
    }
}

/// How a host's last word goes out in [`join_bare_host`].
#[derive(Debug, Clone, Copy, PartialEq)]
enum LastWord {
    /// `pair.stored`, and no close: as when that gets lost.
    Message,
    /// Only the close, as before 0.1.9.
    Close(u32),
}

/// Pairs a phone by QR code with a host that ends with `last`. What the phone says of it,
/// whether it has the host, and what it closed with, if it did.
async fn join_bare_host(last: LastWord) -> (nectarlink_core::Result<()>, bool, Option<u64>) {
    let host = bare_end().await;
    let host_id = bare_id(&host);
    let uri =
        PairingUri { id: host_id, secret: [7; 16], name: "Desktop".into(), addrs: host.bound_sockets() };
    let hosting = tokio::spawn(async move {
        let conn = host.accept().await.unwrap().await.unwrap();
        let (mut send, mut recv) = conn.accept_bi().await.unwrap();
        hear(&mut recv).await.unwrap().expect(types::PAIR_REQUEST).unwrap();
        let accept =
            PairAccept { device: info("Desktop", DeviceKind::Desktop), account: None, computer: None };
        say(&mut send, Envelope::new(types::PAIR_ACCEPT, &accept).unwrap()).await;
        let done = hear(&mut recv).await.unwrap();
        done.expect(types::PAIR_DONE).unwrap();
        assert!(PairConfirmed::from_envelope(&done).reads_stored);
        match last {
            LastWord::Message => {
                say(&mut send, Envelope::empty(types::PAIR_STORED)).await;
                closed_with(&conn).await
            }
            LastWord::Close(code) => {
                conn.close(code.into(), b"");
                // Lets the close go out before the endpoint goes.
                host.close().await;
                None
            }
        }
    });
    let phone = device("Pixel", DeviceKind::Phone).await;
    let joined = with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await;
    let has_it = paired_with(&phone).contains(&host_id);
    let closed = with_timeout("the host's end", hosting).await.unwrap();
    phone.node.shutdown().await;
    (joined, has_it, closed)
}

/// The host stored the pairing, and its closing of the connection never arrives. The phone
/// used to say the pairing failed, while the PC had it.
#[tokio::test(flavor = "multi_thread")]
async fn a_pairing_the_host_stored_counts_without_its_close() {
    let (joined, has_it, closed) = join_bare_host(LastWord::Message).await;
    joined.expect("the host said it stored the pairing");
    assert!(has_it);
    assert_eq!(closed, Some(0), "the phone closes, so the host knows it heard");
}

/// A host before 0.1.9 only closes the connection, and its code says how it went.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_hosts_close_ends_the_pairing() {
    let (joined, has_it, _) = join_bare_host(LastWord::Close(0)).await;
    joined.expect("stored there");
    assert!(has_it);
    let (joined, has_it, _) = join_bare_host(LastWord::Close(1)).await;
    assert!(joined.is_err(), "not stored there");
    assert!(!has_it);
}

/// Pairs a phone without an app with `pc`, by QR code, up to its `pair.done`.
async fn join_bare_phone(
    pc: &TestDevice,
    phone: &iroh::Endpoint,
    reads_stored: bool,
) -> (iroh::endpoint::Connection, iroh::endpoint::RecvStream) {
    let uri = pc.node.pairing_start_qr().await.unwrap();
    let mut addr = iroh::EndpointAddr::new(iroh::PublicKey::from_bytes(uri.id.as_bytes()).unwrap());
    for at in &uri.addrs {
        addr = addr.with_ip_addr(*at);
    }
    let conn = with_timeout("connect", phone.connect(addr, nectarlink_protocol::ALPN_PAIR)).await.unwrap();
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    let request = PairRequest {
        device: info("Pixel", DeviceKind::Phone),
        proof: nectarlink_protocol::pairing::pair_proof(&uri.secret, &bare_id(phone), &uri.id).to_vec(),
    };
    say(&mut send, Envelope::new(types::PAIR_REQUEST, &request).unwrap()).await;
    with_timeout("the PC's answer", hear(&mut recv)).await.unwrap().expect(types::PAIR_ACCEPT).unwrap();
    let done = PairConfirmed { reads_stored, ..Default::default() };
    say(&mut send, Envelope::new(types::PAIR_DONE, &done).unwrap()).await;
    send.finish().unwrap();
    (conn, recv)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_says_it_stored_the_pairing_and_waits_for_the_phone_to_close() {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = bare_end().await;
    let (conn, mut recv) = join_bare_phone(&pc, &phone, true).await;
    let last = with_timeout("the PC's last word", hear(&mut recv)).await.expect("a message");
    last.expect(types::PAIR_STORED).unwrap();
    assert!(paired_with(&pc).contains(&bare_id(&phone)), "it's stored by then");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(conn.close_reason().is_none(), "the phone closes");
    conn.close(0u32.into(), b"paired");
    pc.node.shutdown().await;
}

/// A phone before 0.1.9 knows only the close, which it gets at once and with nothing before it.
#[tokio::test(flavor = "multi_thread")]
async fn a_host_closes_at_once_for_an_older_phone() {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = bare_end().await;
    let (conn, mut recv) = join_bare_phone(&pc, &phone, false).await;
    let closed = tokio::time::timeout(Duration::from_secs(5), closed_with(&conn)).await;
    assert_eq!(closed.expect("without waiting for the phone"), Some(0));
    assert_eq!(hear(&mut recv).await.map(|env| env.t), None);
    assert!(paired_with(&pc).contains(&bare_id(&phone)));
    pc.node.shutdown().await;
}

/// The install ID a PC keeps for a phone.
fn install_id_of(dev: &TestDevice, peer: nectarlink_core::DeviceId) -> Option<String> {
    dev.node.paired_devices().unwrap().into_iter().find(|d| d.id == peer).and_then(|d| d.info.install_id)
}

/// The phone picks the PC from its nearby list and both confirm the code.
async fn pair_nearby_from(initiator: &mut TestDevice, host: &mut TestDevice) {
    host.node.pairing_start_qr().await.unwrap();
    initiator.node.add_known_addrs(host.node.device_id(), &host.node.direct_addrs().await);
    let (node, host_id) = (initiator.node.clone(), host.node.device_id());
    let task = tokio::spawn(async move { node.pairing_start_nearby(host_id).await });
    let (a, b) = (sas_code(initiator).await, sas_code(host).await);
    assert_eq!(a, b, "both screens show the same code");
    initiator.node.pairing_confirm(true).unwrap();
    host.node.pairing_confirm(true).unwrap();
    with_timeout("nearby pairing", task).await.unwrap().expect("pairing succeeds");
    wait_online(initiator, host_id).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_pcs_see_different_install_ids_for_one_phone_and_never_its_secret() {
    const INSTALL: &str = "0123456789abcdef0123456789abcdef";
    let mut desk = device("desk", DeviceKind::Desktop).await;
    let mut laptop = device("laptop", DeviceKind::Laptop).await;
    let mut phone = phone_with_install_id("phone", INSTALL).await;
    pair_qr(&mut desk, &mut phone).await;
    pair_qr(&mut laptop, &mut phone).await;
    let phone_id = phone.node.device_id();
    let at_desk = install_id_of(&desk, phone_id).expect("the desk knows the phone's install ID");
    let at_laptop = install_id_of(&laptop, phone_id).expect("the laptop knows the phone's install ID");
    assert_ne!(at_desk, at_laptop, "each PC sees its own");
    assert_ne!(at_desk, INSTALL, "the secret itself never goes");
    assert_ne!(at_laptop, INSTALL, "the secret itself never goes");
    // The PCs gave none (their apps have no secret here), and the phone shows none.
    assert_eq!(install_id_of(&phone, desk.node.device_id()), None);

    desk.node.shutdown().await;
    laptop.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Nearby pairing gives the install ID only once both confirmed: the phone's
/// in `pair.done`, a host phone's in its last `pair.confirm`. Either way a PC
/// sees the same value as with a QR code, so a reinstalled phone replaces
/// its old entry.
#[tokio::test(flavor = "multi_thread")]
async fn a_reinstalled_phone_replaces_its_old_pairing_after_nearby_pairing() {
    const INSTALL: &str = "0123456789abcdef0123456789abcdef";
    let mut pc = device("pc", DeviceKind::Desktop).await;
    let pc_id = pc.node.device_id();
    let mut old = phone_with_install_id("phone", INSTALL).await;
    let old_id = old.node.device_id();
    pair_qr(&mut pc, &mut old).await;
    let by_qr = install_id_of(&pc, old_id).expect("a QR pairing gives it");

    // Paired again from the PC's side: the phone hosts, so its ID comes with
    // its last confirmation.
    with_timeout("unpair", pc.node.unpair(old_id)).await.unwrap();
    wait_for(&mut old, "phone forgets the PC", |e| match e {
        NodeEvent::DeviceRemoved(device) if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    pair_nearby_from(&mut pc, &mut old).await;
    assert_eq!(install_id_of(&pc, old_id).as_deref(), Some(by_qr.as_str()), "the same in either flow");

    old.node.shutdown().await;
    wait_for(&mut pc, "old phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == old_id => Some(()),
        _ => None,
    })
    .await;

    // Reinstalled, and paired from the phone's nearby list: its ID comes with `pair.done`.
    let mut new = phone_with_install_id("phone", INSTALL).await;
    pair_nearby_from(&mut new, &mut pc).await;
    let new_id = new.node.device_id();
    assert_eq!(install_id_of(&pc, new_id).as_deref(), Some(by_qr.as_str()));
    let ids: Vec<nectarlink_core::DeviceId> =
        pc.node.paired_devices().unwrap().into_iter().map(|d| d.id).collect();
    assert_eq!(ids, vec![new_id], "the old entry is replaced");

    pc.node.shutdown().await;
    new.node.shutdown().await;
}

/// Turning strangers away leaves nothing in the activity log, however many there are: it
/// keeps only so much, and what matters would be pushed out.
#[tokio::test(flavor = "multi_thread")]
async fn a_stranger_leaves_no_line_in_the_log() {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    knock(&pc.node, nectarlink_protocol::ALPN_SESSION).await;
    knock(&pc.node, nectarlink_protocol::ALPN_PAIR).await;
    assert_eq!(warnings_about_strangers(), Vec::<String>::new());
}
