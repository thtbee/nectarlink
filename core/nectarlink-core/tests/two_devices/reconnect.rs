// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn reconnects_after_a_restart() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let old_ports: std::collections::BTreeSet<u16> =
        phone.node.direct_addrs().await.iter().map(SocketAddr::port).collect();
    let first_session = pc.node.session_epoch(&phone_id).expect("connected through a session");
    // The phone restarts (app update, reboot...).
    phone.node.shutdown().await;
    wait_for(&mut pc, "peer offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(pc.node.session_epoch(&phone_id), None, "no session while it's offline");

    let ports = |addrs: Vec<SocketAddr>| {
        addrs.iter().map(SocketAddr::port).collect::<std::collections::BTreeSet<_>>()
    };
    // A restart is a new process: the old node and its sockets are gone.
    let TestDevice { node: old_node, dir, .. } = phone;
    drop(old_node);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    // The port is kept, unless something else took it in the meantime
    // (other tests run in parallel); then any free port is fine.
    let new_ports = ports(phone.node.direct_addrs().await);
    if new_ports != old_ports {
        let taken = old_ports.iter().any(|p| std::net::UdpSocket::bind(("127.0.0.1", *p)).is_err());
        assert!(taken, "the port is kept across restarts when it's free: {old_ports:?} -> {new_ports:?}");
    }
    assert_eq!(phone.node.device_id(), phone_id, "identity survives the restart");
    assert_eq!(phone.node.paired_devices().unwrap().len(), 1, "pairing survives the restart");

    wait_online_after_start(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;
    with_timeout("ring after reconnect", pc.node.ring(phone_id, true)).await.expect("ring works again");
    let second_session = pc.node.session_epoch(&phone_id).expect("connected again");
    assert_ne!(second_session, first_session, "a new connection is a new session");
}

/// Removed on the phone while the PC was off: the PC keeps the device, says it was removed
/// there and stops dialing, until they're paired again.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_removed_this_one_is_not_dialed_any_more() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.shutdown().await;
    wait_for(&mut phone, "PC offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    phone.node.unpair(pc_id).await.unwrap();

    let TestDevice { node: old_node, dir, .. } = pc;
    drop(old_node);
    let mut pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    wait_for(&mut pc, "removed on the phone", |e| match e {
        NodeEvent::RemovedByPeer { device, removed: true } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    let row = pc.node.paired_devices().unwrap();
    assert!(row[0].removed_by_peer && row[0].reconnect, "kept, with its settings: {row:?}");
    assert!(pc.node.peer_diagnostics(&phone_id).removed_by_peer);

    pair_qr(&mut pc, &mut phone).await;
    assert!(!pc.node.paired_devices().unwrap()[0].removed_by_peer, "paired again");
}

/// The connection is fine, but one side stopped reading its control stream (a platform
/// call that never returns): every request ran out of time and the device stayed online.
#[tokio::test(flavor = "multi_thread")]
async fn a_session_whose_messages_stopped_moving_is_replaced() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let first = pc.node.session_epoch(&phone_id).expect("connected");

    let mut hold = pc.node.hold_at("reply:ok");
    let ring = tokio::spawn({
        let node = pc.node.clone();
        async move { node.ring(phone_id, true).await }
    });
    with_timeout("an answer nobody takes", hold.reached()).await;
    let later: Vec<_> = (0..3)
        .map(|_| {
            let node = pc.node.clone();
            tokio::spawn(async move { node.diag_ask(phone_id, false, false).await })
        })
        .collect();
    for ask in later {
        assert!(ask.await.unwrap().is_err(), "nothing is read any more");
    }
    tokio::time::timeout(Duration::from_secs(40), async {
        while pc.node.session_epoch(&phone_id) == Some(first) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the stuck session is closed");
    drop(hold);
    assert!(ring.await.unwrap().is_err());
    eventually("connected again", || pc.node.session_epoch(&phone_id).is_some_and(|e| e != first)).await;
}

/// "Stop reconnecting" (GitHub #48): the device disconnects and stays
/// disconnected, though the other side keeps dialing, across a restart too,
/// until it's turned back on.
#[tokio::test(flavor = "multi_thread")]
async fn stop_reconnecting_keeps_a_device_disconnected_until_turned_back_on() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let offline = |dev: &TestDevice| {
        dev.node.paired_devices().unwrap().iter().all(|d| !matches!(d.link, LinkState::Online { .. }))
    };

    phone.node.set_reconnect(pc_id, false).unwrap();
    wait_for(&mut phone, "reconnect off", |e| match e {
        NodeEvent::ReconnectChanged { device, on: false } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    wait_for(&mut pc, "peer offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert!(!phone.node.paired_devices().unwrap()[0].reconnect);
    assert!(pc.node.paired_devices().unwrap()[0].reconnect, "only the phone stopped");
    // The phone refuses before the handshake, so the PC never shows it online
    // for a moment on each try (and nothing waiting for "online" is fooled).
    let never_online = |dev: &mut TestDevice, peer: nectarlink_core::DeviceId| {
        while let Ok(event) = dev.events.try_recv() {
            if let NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } = event {
                assert_ne!(device, peer, "{} showed the refusing device online", dev.name);
            }
        }
    };
    // The PC dials again with its backoff (1 s, then 2 s), and the first dial
    // turned away tells it why. What it saw before that is the session closing
    // and any connection already under way when the switch went off (the two
    // devices dial each other just after pairing): one the phone had greeted
    // can still reach the PC.
    eventually("the PC never heard the phone turn it away", || {
        pc.node.peer_diagnostics(&phone_id).declined_by_peer
    })
    .await;
    while pc.events.try_recv().is_ok() {}
    // The phone refuses each dial from then on.
    // A window of refused dials: no event marks each one.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(offline(&pc) && offline(&phone), "still disconnected while the PC keeps dialing");
    never_online(&mut pc, phone_id);
    // The PC reached the phone each time: its Connection Doctor learns the
    // phone turned it away, and doesn't count the dials as unreachable
    // (which it would call AP isolation, #964).
    let diag = pc.node.peer_diagnostics(&phone_id);
    assert!(diag.declined_by_peer, "the PC knows the phone has reconnecting off: {diag:?}");
    assert_eq!(diag.dial_failures, 0, "answered dials aren't unreachable ones");
    assert!(!phone.node.peer_diagnostics(&pc_id).declined_by_peer, "the phone's own switch isn't a refusal");

    // Kept across a restart.
    phone.node.shutdown().await;
    let TestDevice { node: old_node, dir, .. } = phone;
    drop(old_node);
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    assert!(!phone.node.paired_devices().unwrap()[0].reconnect, "the setting survives a restart");
    // A window of dials after the restart: no event marks a refused one.
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(offline(&pc) && offline(&phone), "still disconnected after the restart");
    never_online(&mut pc, phone_id);

    // Reconnect: it dials right away.
    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;
    assert!(phone.node.paired_devices().unwrap()[0].reconnect);
    assert!(!pc.node.peer_diagnostics(&phone_id).declined_by_peer, "cleared once they connect");
    with_timeout("ring after reconnecting", pc.node.ring(phone_id, true)).await.expect("ring works again");
}

/// How many times `dev` started ringing.
fn rings_started(dev: &TestDevice) -> usize {
    dev.platform.rings.lock().unwrap().iter().filter(|on| **on).count()
}

/// The unsent half of `Node::request`'s promise: a request whose session is
/// replaced after it picked that session but before it went out is sent
/// once, on the new session, and its answer comes back from there.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_whose_session_is_replaced_before_it_goes_out_runs_once_on_the_new_one() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let first = pc.node.session_epoch(&phone_id).expect("connected");

    let mut hold = pc.node.hold_at("request.send");
    let ring = tokio::spawn({
        let node = pc.node.clone();
        async move { node.ring(phone_id, true).await }
    });
    with_timeout("the ring to pick its session", hold.reached()).await;

    // The phone drops the session and connects again.
    phone.node.set_reconnect(pc_id, false).unwrap();
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut pc, phone_id).await;
    assert_ne!(pc.node.session_epoch(&phone_id), Some(first), "a new session");
    assert_eq!(rings_started(&phone), 0, "nothing went out on the old session");

    hold.release();
    with_timeout("the ring", ring).await.unwrap().expect("the ring went out on the new session");
    assert_eq!(rings_started(&phone), 1, "the phone rang once");
}

/// The sent half of `Node::request`'s promise: a request the peer already
/// ran, whose answer is lost with its session, fails instead of claiming
/// success, and isn't sent again on the session that comes next.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_the_peer_ran_fails_and_is_not_sent_again_when_its_answer_is_lost() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let mut hold = pc.node.hold_at("reply:ok");
    let ring = tokio::spawn({
        let node = pc.node.clone();
        async move { node.ring(phone_id, true).await }
    });
    with_timeout("the phone's answer", hold.reached()).await;
    assert_eq!(rings_started(&phone), 1, "the phone rang before it answered");

    // The session ends with the answer still on its way to the request.
    phone.node.set_reconnect(pc_id, false).unwrap();
    let result = with_timeout("the ring", ring).await.unwrap();
    assert!(matches!(result, Err(Error::Offline)), "no false success: {result:?}");
    drop(hold);
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut pc, phone_id).await;
    // A request answered on the new session: anything sent again would be ahead of it.
    with_timeout("a ring off on the new session", pc.node.ring(phone_id, false)).await.expect("answered");
    assert_eq!(rings_started(&phone), 1, "the ring wasn't sent again");
}

/// A device shutting down takes no new session. The other one dials again
/// the moment their session ends (at once when something woke it, such as a
/// sighting or a network change), and a device that let that session in
/// would show online for a moment after it went offline.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_shutting_down_takes_no_new_session() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let phone_addrs = phone.node.direct_addrs().await;

    let mut hold = phone.node.hold_at("shutdown.sessions_closed");
    let shutdown = tokio::spawn({
        let node = phone.node.clone();
        async move { node.shutdown().await }
    });
    with_timeout("the phone to close its sessions", hold.reached()).await;
    // What the phone said before: the PC dials again only after it hears the
    // session end, and not before its backoff.
    while phone.events.try_recv().is_ok() {}
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    pc.node.add_known_addrs(phone_id, &phone_addrs);
    // No event marks a refused dial. The PC dials within its 1 s backoff, or
    // at once for the wake above, so this window sees any session let in.
    // Each session a node registers says the peer's power level first; the
    // "online" after it is left out when the session already closed, and
    // the PC may find it closed before registering it at all, but the phone
    // registers every one it lets in. Ones that come and go at once can
    // overrun an event stream: a lag counts as having seen them.
    let pc_id = pc.node.device_id();
    let quiet_until = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let (seen, on) = tokio::select! {
            seen = pc.events.recv() => (seen, phone_id),
            seen = phone.events.recv() => (seen, pc_id),
            _ = tokio::time::sleep_until(quiet_until) => break,
        };
        match seen {
            Ok(
                NodeEvent::LinkChanged { device, link: LinkState::Online { .. } }
                | NodeEvent::PeerPowerChanged { device, .. },
            ) if device == on => panic!("a new session after the phone began shutting down"),
            Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                panic!("{n} events lagged: the devices kept connecting as the phone shut down")
            }
            Err(e) => panic!("event stream ended: {e}"),
            Ok(_) => {}
        }
    }

    hold.release();
    with_timeout("the phone's shutdown", shutdown).await.unwrap();
}

/// A dial whose connection comes up after the other device has already
/// connected the other way sends no hello. Greeting would make a second
/// session, and the tie-break would close one of the two with whatever was
/// on its way over it. The CLI dispatch tests hit this: a long-lived PC's
/// dial, still retrying from before, landed on each new short-lived CLI run.
///
/// The dial held is the lower ID's first one, as the pair is made, and the
/// other device's dial waits until it's held: nothing from pairing is still
/// on its way when the test starts. Turning Reconnect off and on after
/// pairing to get a late dial left that to chance: a dial from pairing could
/// pass the hold before it was set and greet after Reconnect came back on, or
/// both devices' dials from pairing could leave an "offline" and "online" in
/// the events, read as the ones the test was waiting for.
#[tokio::test(flavor = "multi_thread")]
async fn a_dial_that_connects_after_the_peer_did_sends_no_hello() {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let phone = device("Pixel", DeviceKind::Phone).await;
    // The late dial comes from the lower ID: the tie-break keeps its
    // connection, so a hello from it replaces the session already there.
    let pc_is_low = pc.node.device_id() < phone.node.device_id();
    let (low_node, high_node) = if pc_is_low { (&pc.node, &phone.node) } else { (&phone.node, &pc.node) };
    let mut dial = low_node.hold_at("dial.connected");
    let mut deferred = high_node.hold_at("dial.deferred");

    // The higher ID shows the code: the device that joins stores the pair
    // last, so the late dial reaches a device that has it. Dialing first,
    // its connection could be turned away as unpaired while it waited, and
    // then couldn't make a second session whatever `Shared::dial` checks.
    let uri = high_node.pairing_start_qr().await.unwrap();
    with_timeout("join", low_node.pairing_join(&uri.to_uri())).await.expect("pairing succeeds");
    let (mut low, mut high) = if pc_is_low { (pc, phone) } else { (phone, pc) };
    let (low_id, high_id) = (low.node.device_id(), high.node.device_id());
    // The lower ID dials at once and its connection comes up; the higher one
    // is about to wait `DEFER_DIAL` before its own dial.
    with_timeout("the late dial to connect", dial.reached()).await;
    with_timeout("the other device to defer its dial", deferred.reached()).await;
    deferred.release();
    // Its dial is the only one that can greet, and gets in first.
    wait_online(&mut low, high_id).await;
    wait_online(&mut high, low_id).await;
    let epoch = low.node.session_epoch(&high_id).expect("connected");

    dial.release();
    // Nothing marks a dial dropped before its hello: a window for a second
    // session to replace the first, which takes milliseconds.
    let node = low.node.clone();
    let changed = tokio::time::timeout(
        Duration::from_secs(2),
        wait_for(&mut low, "a second session", |e| match e {
            // A session that ends as the current one says so before another
            // comes up, and one replaced doesn't: a session that ended and a
            // late dial that greeted only then aren't taken for a replacement.
            NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == high_id => {
                Some(None)
            }
            NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } if *device == high_id => {
                let now = node.session_epoch(&high_id);
                (now != Some(epoch)).then_some(now)
            }
            _ => None,
        }),
    )
    .await;
    // On a failure, both devices say how their last session ended: a session
    // closed as a duplicate points at the late dial, one QUIC timed out
    // points elsewhere.
    match changed {
        Err(_) => {}
        Ok(Some(now)) => panic!(
            "the late dial made a second session (epoch {now:?}) that replaced the first (epoch {epoch}); {}",
            session_ends(&low, &high).await
        ),
        Ok(None) => panic!("the first session (epoch {epoch}) ended; {}", session_ends(&low, &high).await),
    }
    let now = low.node.session_epoch(&high_id);
    if now != Some(epoch) {
        panic!(
            "the first session (epoch {epoch}) stays, but the session is now {now:?}; {}",
            session_ends(&low, &high).await
        );
    }
}

/// How each device's last session with the other ended, for a failure
/// message. Waits a moment first: the other side may learn of an end later.
async fn session_ends(low: &TestDevice, high: &TestDevice) -> String {
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (low_id, high_id) = (low.node.device_id(), high.node.device_id());
    let say = |end: Option<nectarlink_core::SessionEnd>| {
        end.map_or_else(|| "none yet".to_owned(), |e| e.to_string())
    };
    format!(
        "lower ID's last session end: {}; higher ID's: {}",
        say(low.node.last_session_end(&high_id)),
        say(high.node.last_session_end(&low_id))
    )
}

/// A cable dial from the lower ID still replaces a session the phone opened
/// another way, when the cable comes up while that session runs: the session
/// then reads as on the cable (its peer has a tunnel), but the dial goes on
/// to the same rule `register_session` applies, where the cable from the
/// lower ID wins. Dropped before its hello instead, the pair stayed on the
/// other way.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_cable_dial_from_the_lower_id_replaces_a_session_from_before_the_cable() {
    use nectarlink_core::ConnectionPath;
    // The PC opens the tunnel, and its dial wins the tie-break only as the lower ID.
    let (mut pc, mut phone) = loop {
        let phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &[]).await;
        let pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;
        if pc.node.device_id() < phone.node.device_id() {
            break (pc, phone);
        }
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    };
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // The PC's dial as the pair is made connects and waits before its hello.
    // The phone's waits at `dial.deferred` until then, and is the only one
    // that can greet: it gets in first, over the direct path. Turning
    // Reconnect off and on after pairing to get a late dial left that to
    // chance, as in `a_dial_that_connects_after_the_peer_did_sends_no_hello`.
    // The phone shows the code: the device that joins stores the pair last,
    // so the PC dials a phone that has it. Dialing first, its connection
    // could be turned away as unpaired while it waited.
    let mut hold = pc.node.hold_at("dial.connected");
    let mut deferred = phone.node.hold_at("dial.deferred");
    let uri = phone.node.pairing_start_qr().await.unwrap();
    with_timeout("join", pc.node.pairing_join(&uri.to_uri())).await.expect("pairing succeeds");
    with_timeout("the PC's dial to connect", hold.reached()).await;
    with_timeout("the phone to defer its dial", deferred.reached()).await;
    deferred.release();
    wait_online(&mut pc, phone_id).await;
    wait_online(&mut phone, pc_id).await;
    let pc_epoch = pc.node.session_epoch(&phone_id).expect("connected");
    let phone_epoch = phone.node.session_epoch(&pc_id).expect("connected");

    // The cable comes up under that session.
    usb_tunnel_from_adb(&pc, &phone).await;
    wait_for(&mut pc, "the session reads as on the cable", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == phone_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    assert_eq!(pc.node.session_epoch(&phone_id), Some(pc_epoch), "still the phone's session");

    // The PC's dial, now a cable dial, goes on.
    hold.release();
    eventually("the PC's dial replaced the phone's session on both sides", || {
        let (a, b) = (pc.node.session_epoch(&phone_id), phone.node.session_epoch(&pc_id));
        a.is_some() && b.is_some() && a != Some(pc_epoch) && b != Some(phone_epoch)
    })
    .await;
    let replaced = (pc.node.session_epoch(&phone_id), phone.node.session_epoch(&pc_id));
    // And it stays: nothing settles the pair back onto the other one.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!((pc.node.session_epoch(&phone_id), phone.node.session_epoch(&pc_id)), replaced);
    let link = pc.node.paired_devices().unwrap().into_iter().find(|d| d.id == phone_id).unwrap().link;
    assert!(matches!(link, LinkState::Online { path: ConnectionPath::Usb, .. }), "{link:?}");
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// The phone finds out that the cable is up just as the PC's late cable dial
/// registers there: the dial was read as not over the cable, and the session
/// it is to replace then reads as on it. The phone kept that session whatever
/// the IDs, and turned the dial away as a duplicate, while the PC, which knew
/// of the cable, had greeted to replace it.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_cable_dial_replaces_the_session_as_the_phone_learns_of_the_cable() {
    use nectarlink_core::ConnectionPath;
    // As in the test above: the PC has the lower ID, and its dial waits before
    // its hello while the phone's gets in.
    let (mut pc, mut phone) = loop {
        let phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &[]).await;
        let pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;
        if pc.node.device_id() < phone.node.device_id() {
            break (pc, phone);
        }
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    };
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let mut dial = pc.node.hold_at("dial.connected");
    let mut deferred = phone.node.hold_at("dial.deferred");
    let uri = phone.node.pairing_start_qr().await.unwrap();
    with_timeout("join", pc.node.pairing_join(&uri.to_uri())).await.expect("pairing succeeds");
    with_timeout("the PC's dial to connect", dial.reached()).await;
    with_timeout("the phone to defer its dial", deferred.reached()).await;
    deferred.release();
    wait_online(&mut pc, phone_id).await;
    wait_online(&mut phone, pc_id).await;
    let pc_epoch = pc.node.session_epoch(&phone_id).expect("connected");
    let phone_epoch = phone.node.session_epoch(&pc_id).expect("connected");
    let reads_usb = |dev: &TestDevice, peer: nectarlink_core::DeviceId| {
        let device = dev.node.paired_devices().unwrap().into_iter().find(|d| d.id == peer).unwrap();
        matches!(device.link, LinkState::Online { path: ConnectionPath::Usb, .. })
    };

    // The cable comes up: the PC knows, the phone is still checking it.
    let mut verified = phone.node.hold_at("usb.verified");
    let mut registering = phone.node.hold_at("register.usb_read");
    usb_tunnel_from_adb(&pc, &phone).await;
    with_timeout("the phone to check the tunnel", verified.reached()).await;
    eventually("the cable on the PC", || reads_usb(&pc, phone_id)).await;
    assert_eq!(pc.node.session_epoch(&phone_id), Some(pc_epoch), "still the phone's session");

    // The PC's dial greets, and the phone reads it as not over the cable. The
    // PC waits with the phone's answer: registering now, it would close the
    // phone's session itself.
    let mut greeted = pc.node.hold_at("dial.greeted");
    dial.release();
    with_timeout("the phone to register the PC's dial", registering.reached()).await;
    with_timeout("the PC to have the phone's answer", greeted.reached()).await;
    // Then the phone's check is done.
    verified.release();
    eventually("the cable on the phone", || reads_usb(&phone, pc_id)).await;
    assert_eq!(phone.node.session_epoch(&pc_id), Some(phone_epoch), "still the phone's session");
    registering.release();
    eventually("the phone took the PC's dial", || {
        phone.node.session_epoch(&pc_id).is_some_and(|now| now != phone_epoch)
    })
    .await;
    greeted.release();

    eventually("the PC's dial replaced the phone's session on both sides", || {
        let (a, b) = (pc.node.session_epoch(&phone_id), phone.node.session_epoch(&pc_id));
        a.is_some() && b.is_some() && a != Some(pc_epoch) && b != Some(phone_epoch)
    })
    .await;
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// The phone as the PC shows it.
fn shown(pc: &TestDevice, phone: nectarlink_core::DeviceId) -> Option<nectarlink_core::PairedDevice> {
    pc.node.paired_devices().unwrap().into_iter().find(|d| d.id == phone)
}

/// Stops the phone's next session on the PC right before what the phone said is stored.
async fn held_as_it_stores(pc: &TestDevice, phone: &TestDevice) -> nectarlink_core::Hold {
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_reconnect(pc_id, false).unwrap();
    eventually("the phone is gone", || {
        shown(pc, phone_id).is_some_and(|d| matches!(d.link, LinkState::Offline { .. }))
    })
    .await;
    let mut storing = pc.node.hold_at("register.store");
    phone.node.update_device_info(info("Pixel, renamed", DeviceKind::Phone)).await;
    phone.node.set_reconnect(pc_id, true).unwrap();
    with_timeout("the PC to store what the phone said", storing.reached()).await;
    storing
}

/// While the PC's disk is slow to take what one device said as it connected, the others go on.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_disk_as_one_device_connects_doesnt_hold_up_the_others() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let mut other = device("Galaxy", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    pair_qr(&mut pc, &mut other).await;
    let (phone_id, other_id) = (phone.node.device_id(), other.node.device_id());
    let storing = held_as_it_stores(&pc, &phone).await;

    let (heard, hears) = std::sync::mpsc::channel();
    let node = pc.node.clone();
    std::thread::spawn(move || heard.send((node.session_epoch(&other_id), node.session_epoch(&phone_id))));
    let seen = tokio::task::spawn_blocking(move || hears.recv_timeout(WAIT)).await.unwrap();
    let (other_session, phone_session) = seen.expect("whoever looks for a session waits for the disk");
    assert!(other_session.is_some(), "the other phone is still connected");
    assert!(phone_session.is_none(), "the phone isn't connected before it's stored");
    with_timeout("a ring to the other phone", pc.node.ring(other_id, true)).await.unwrap();

    // What it said is there before it's shown online.
    storing.release();
    let named = wait_for(&mut pc, "the phone online again", {
        let mut named = None;
        move |e: &NodeEvent| match e {
            NodeEvent::PeerInfoChanged { device, info } if *device == phone_id => {
                named = Some(info.name.clone());
                None
            }
            NodeEvent::LinkChanged { device, link: LinkState::Online { .. } }
                if *device == phone_id && named.as_deref() == Some("Pixel, renamed") =>
            {
                named.take()
            }
            _ => None,
        }
    })
    .await;
    assert_eq!(named, "Pixel, renamed");
    assert_eq!(shown(&pc, phone_id).unwrap().info.name, "Pixel, renamed");
    for dev in [pc, phone, other] {
        dev.node.shutdown().await;
    }
}

/// A second connection of the same device comes in while the first is still being stored: what
/// the newer one said stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn of_two_connections_that_cross_the_newer_ones_word_is_kept() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let storing = held_as_it_stores(&pc, &phone).await;

    // The phone gives that one up and connects anew.
    eventually("the phone's side is up", || phone.node.session_epoch(&pc_id).is_some()).await;
    let first = phone.node.session_epoch(&pc_id);
    phone.node.set_reconnect(pc_id, false).unwrap();
    phone.node.update_device_info(info("Pixel, renamed again", DeviceKind::Phone)).await;
    phone.node.set_reconnect(pc_id, true).unwrap();
    eventually("the phone's next connection", || {
        phone.node.session_epoch(&pc_id).is_some_and(|now| Some(now) != first)
    })
    .await;
    storing.release();

    eventually("the newer connection", || {
        shown(&pc, phone_id).is_some_and(|d| {
            matches!(d.link, LinkState::Online { .. }) && d.info.name == "Pixel, renamed again"
        })
    })
    .await;
    // Nothing older comes after it.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(shown(&pc, phone_id).unwrap().info.name, "Pixel, renamed again");
    with_timeout("a ring over it", pc.node.ring(phone_id, true)).await.unwrap();
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Unpaired while what the phone said as it connected is being stored: it doesn't get in.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_unpaired_while_it_connects_stays_out() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let storing = held_as_it_stores(&pc, &phone).await;
    with_timeout("unpair", pc.node.unpair(phone_id)).await.unwrap();
    storing.release();

    eventually("the phone is turned away", || phone.node.session_epoch(&pc_id).is_none()).await;
    assert_eq!(pc.node.session_epoch(&phone_id), None);
    assert!(shown(&pc, phone_id).is_none(), "nothing brought it back");
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Reconnect turned off and back on while the reconnect loop is just seeing
/// the session end still dials without `DEFER_DIAL`: it is a change on this
/// device whenever it lands. The loop forgets changes made while connected
/// once the session has ended, and forgot this one with them, so the higher
/// ID waited 750 ms first.
#[tokio::test(flavor = "multi_thread")]
async fn reconnect_turned_on_as_the_session_ends_dials_without_waiting() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    // Only the higher ID defers its dial.
    let (high, low) = if pc.node.device_id() > phone.node.device_id() { (pc, phone) } else { (phone, pc) };
    let (high_id, low_id) = (high.node.device_id(), low.node.device_id());
    // The higher ID's loop, started by the pairing, may still be waiting out
    // its first `DEFER_DIAL` (750 ms): it then finds the session and waits on it.
    tokio::time::sleep(Duration::from_secs(2)).await;

    let mut ended = high.node.hold_at("supervisor.session_ended");
    let mut deferred = high.node.hold_at("dial.deferred");
    let mut dialed = high.node.hold_at("dial.connected");
    high.node.set_reconnect(low_id, false).unwrap();
    with_timeout("the reconnect loop to see the session end", ended.reached()).await;
    high.node.set_reconnect(low_id, true).unwrap();
    ended.release();
    let first = with_timeout("the next dial", async {
        tokio::select! {
            _ = deferred.reached() => "deferred",
            _ = dialed.reached() => "dialed",
        }
    })
    .await;
    assert_eq!(first, "dialed", "Reconnect turned on as the session ended waited DEFER_DIAL to dial");
    // Dropped, the holds let go.
    drop((deferred, dialed));
    eventually("connected again", || {
        high.node.session_epoch(&low_id).is_some() && low.node.session_epoch(&high_id).is_some()
    })
    .await;
}

/// Turning Reconnect back on dials at once, every time: `Node::set_reconnect`
/// promises "On: it dials the device right away". Only the first time in two
/// minutes does it. Turning it off ends the session, and `maintain` counts
/// that as a session that dropped too soon: it waits out the backoff and
/// doubles it (1, 2, 4, 8 s...). The wake Reconnect sends may cut that wait
/// short only once per `WAKE_BACKOFF_RESET_COOLDOWN` (120 s), a limit meant
/// for network and LAN wakes. So each Reconnect after the first waits for a
/// backoff to run out, on this device or the other one, whose backoff grows
/// the same way.
#[tokio::test(flavor = "multi_thread")]
async fn reconnect_turned_back_on_dials_at_once_every_time() {
    const ROUNDS: u32 = 8;
    // A dial and handshake between two in-process devices take tens of ms,
    // and a change on this device skips `DEFER_DIAL`. Today the eight rounds
    // take tens of seconds.
    const AT_ONCE: Duration = Duration::from_secs(1);
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let sessions = |pc: &TestDevice, phone: &TestDevice| {
        (pc.node.session_epoch(&phone_id), phone.node.session_epoch(&pc_id))
    };

    let mut took = Vec::new();
    for round in 1..=ROUNDS {
        let before = sessions(&pc, &phone);
        assert!(before.0.is_some() && before.1.is_some(), "round {round}: connected to start with");
        pc.node.set_reconnect(phone_id, false).unwrap();
        eventually("the session ended on both", || sessions(&pc, &phone) == (None, None)).await;
        pc.node.set_reconnect(phone_id, true).unwrap();
        let started = tokio::time::Instant::now();
        // Longer than `WAIT`: a wait for the 120 s backoff fails below, not here.
        loop {
            let (a, b) = sessions(&pc, &phone);
            if a.is_some() && b.is_some() && a != before.0 && b != before.1 {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(60), "round {round}: no new session in 60 s");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        took.push(started.elapsed());
    }
    println!("Reconnect to a new session, by round: {took:?}");
    let total: Duration = took.iter().sum();
    assert!(
        total < AT_ONCE * ROUNDS,
        "{ROUNDS} Reconnects took {total:?} in all, not at once each: {took:?}"
    );
}

/// Asks `to` to stop ringing until it answers: the first request that gets
/// through. Returns how long that took.
async fn first_answer(from: &TestDevice, to: nectarlink_core::DeviceId) -> Duration {
    let started = tokio::time::Instant::now();
    loop {
        if from.node.ring(to, false).await.is_ok() {
            return started.elapsed();
        }
        assert!(started.elapsed() < Duration::from_secs(60), "{} never reached the other device", from.name);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Median, lowest and highest, in milliseconds.
fn spread(times: &[Duration]) -> String {
    let mut ms: Vec<u128> = times.iter().map(Duration::as_millis).collect();
    ms.sort_unstable();
    let median =
        if ms.len() % 2 == 1 { ms[ms.len() / 2] } else { (ms[ms.len() / 2 - 1] + ms[ms.len() / 2]) / 2 };
    format!("median {median} ms, range {}..{} ms, runs {ms:?}", ms[0], ms[ms.len() - 1])
}

/// H13 (P-RECON): how long after an event the first request gets through,
/// over loopback. Not a check: run it by name with `--ignored --nocapture`
/// and read what it prints. `NECTARLINK_RECONNECT_CYCLES` sets the cycles
/// per case (5 by default).
///
/// One device stays up and asks; the other has the event:
/// - path change: the network changed under a live session
///   ([`Node::network_changed`]);
/// - drop and return: the session goes, the device is unreachable for 2 s,
///   then wakes its reconnect loop (as a network coming back does, here
///   through "Reconnect" after "Stop reconnecting");
/// - restart: the app stops, stays down 2 s, and starts again.
///
/// Each case runs with the device that has the event holding the higher ID
/// and then the lower, as the reconnect loop treats the two differently.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "measurement: prints reconnect times"]
async fn reconnect_times() {
    const DOWN: Duration = Duration::from_secs(2);
    let cycles: usize =
        std::env::var("NECTARLINK_RECONNECT_CYCLES").ok().and_then(|n| n.parse().ok()).unwrap_or(5);
    for back_higher in [true, false] {
        let mut pc = device("Desktop", DeviceKind::Desktop).await;
        let mut phone = device("Pixel", DeviceKind::Phone).await;
        pair_qr(&mut pc, &mut phone).await;
        let (mut stay, (mut back, back_kind)) =
            if (phone.node.device_id() > pc.node.device_id()) == back_higher {
                (pc, (phone, DeviceKind::Phone))
            } else {
                (phone, (pc, DeviceKind::Desktop))
            };
        let (stay_id, back_id) = (stay.node.device_id(), back.node.device_id());
        let (mut path, mut dropped, mut restart) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..cycles {
            back.node.network_changed().await;
            path.push(first_answer(&stay, back_id).await);

            back.node.set_reconnect(stay_id, false).unwrap();
            wait_for(&mut stay, "the other device offline", |e| match e {
                NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == back_id => {
                    Some(())
                }
                _ => None,
            })
            .await;
            tokio::time::sleep(DOWN).await;
            back.node.set_reconnect(stay_id, true).unwrap();
            dropped.push(first_answer(&stay, back_id).await);

            back.node.shutdown().await;
            let TestDevice { node, dir, name, .. } = back;
            drop(node);
            tokio::time::sleep(DOWN).await;
            let started = tokio::time::Instant::now();
            back = start_in(dir, name, back_kind).await;
            first_answer(&stay, back_id).await;
            // From the start of the app, which includes opening its node.
            restart.push(started.elapsed());
        }
        let who = if back_higher { "higher" } else { "lower" };
        println!("[H13] event on the {who} ID, path change: {}", spread(&path));
        println!("[H13] event on the {who} ID, drop and return: {}", spread(&dropped));
        println!("[H13] event on the {who} ID, restart: {}", spread(&restart));
    }
}

/// #1613: how long a PC whose app died without a word (the process gone,
/// nothing sent) takes to be connected again once it starts, over loopback.
/// Not a check: run it by name with `--ignored --nocapture` and read what it
/// prints. `NECTARLINK_DEATH_RUNS` sets the runs per case (3 by default).
/// Each run lets the session live a different while first, so the app dies
/// at a different point of the phone's 7 s heartbeat window. Times are from
/// the app's death; it starts again half a second later.
///
/// The phone still has the dead app's session until QUIC gives up on it. The
/// restarted PC's dial replaces that session when the duplicate tie-break
/// lets it (`keeps_existing_session`): always from the lower ID, and from
/// the higher only when the old session was its own dial. Pairing leaves the
/// phone's dial, so with the higher ID a session this young makes the PC wait for
/// the phone's idle timeout, then for its own backoff
/// ([`a_pc_whose_app_died_connects_again_at_once`] has the usual, older one).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "measurement: prints how long a PC takes to connect after its app died and restarted"]
async fn a_pc_back_after_its_app_died_without_a_word() {
    let runs: usize = std::env::var("NECTARLINK_DEATH_RUNS").ok().and_then(|n| n.parse().ok()).unwrap_or(3);
    for pc_higher in [true, false] {
        let mut times = Vec::new();
        for run in 0..runs {
            // 8 s, 10.5 s, 13 s, ... after connecting.
            let lived = Duration::from_millis(8_000 + 2_500 * (run as u64 % 3));
            times.push(back_after_dying(pc_higher, lived, false).await);
        }
        println!(
            "[#1613] the PC with the {} ID, connected again after its app died: {}",
            if pc_higher { "higher" } else { "lower" },
            spread(&times)
        );
    }
}

/// Once a session is older than any dial, a greeting from its own device replaces it,
/// whichever of the two has the higher ID: the PC doesn't wait for the phone to notice
/// that the old one is dead.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_whose_app_died_connects_again_at_once() {
    let back = back_after_dying(true, Duration::from_secs(21), false).await;
    assert!(back < Duration::from_secs(8), "back after {back:?}");
}

/// The same while the phone sleeps and its side of the link rests (#1729): it may not notice
/// for over a minute that the PC went, but the PC's own dial replaces the dead session at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_whose_app_died_connects_again_at_once_to_a_phone_at_rest() {
    let back = back_after_dying(true, Duration::from_secs(24), true).await;
    assert!(back < Duration::from_secs(8), "back after {back:?}");
}

/// One run of [`a_pc_back_after_its_app_died_without_a_word`]: from the
/// app's death, `lived` after it connected, until the phone has its new
/// session with the restarted app. `asleep`: the phone's screen is off meanwhile.
async fn back_after_dying(pc_higher: bool, lived: Duration, asleep: bool) -> Duration {
    // The PC runs on a runtime of its own, as in a process of its own:
    // shutting that down stops all of it at once, with nothing sent.
    let pc_runtime =
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let on_pc = pc_runtime.handle().clone();
    let (mut pc, mut phone) = loop {
        let pc = on_pc.spawn(device("Desktop", DeviceKind::Desktop)).await.unwrap();
        let phone = device("Pixel", DeviceKind::Phone).await;
        if (pc.node.device_id() > phone.node.device_id()) == pc_higher {
            break (pc, phone);
        }
        let node = pc.node.clone();
        on_pc.spawn(async move { node.shutdown().await }).await.unwrap();
        phone.node.shutdown().await;
    };
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let node = pc.node.clone();
    let uri = on_pc.spawn(async move { node.pairing_start_qr().await }).await.unwrap().unwrap();
    with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await.expect("pairing succeeds");
    wait_online(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;
    let first = phone.node.session_epoch(&pc_id).expect("connected");
    phone.node.set_screen_interactive(!asleep);
    tokio::time::sleep(lived).await;
    assert_eq!(phone.node.link_rests(&pc_id), asleep, "the phone's side rests");

    // The app dies.
    let died = tokio::time::Instant::now();
    pc_runtime.shutdown_background();
    let TestDevice { node, dir, .. } = pc;
    drop(node);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(phone.node.session_epoch(&pc_id), Some(first), "the phone heard nothing of it");

    // And starts again.
    let pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    let deadline = died + Duration::from_secs(90);
    while phone.node.session_epoch(&pc_id).is_none_or(|now| now == first) {
        assert!(tokio::time::Instant::now() < deadline, "the PC never connected again");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let back = died.elapsed();
    // The old session writes down how it ended on its own time, after the new one is there.
    eventually("the old session's end", || phone.node.last_session_end(&pc_id).is_some()).await;
    let ended = phone.node.last_session_end(&pc_id).expect("the old session ended");
    println!(
        "[#1613] PC with the {} ID, died {} ms after connecting: back {} ms after; the old session: {ended}",
        if pc_higher { "higher" } else { "lower" },
        lived.as_millis(),
        back.as_millis()
    );
    pc.node.shutdown().await;
    phone.node.shutdown().await;
    back
}

/// With its background connection off, the phone app stops the node when it
/// goes to the background and starts a new one when it's opened, in the same
/// process, while the old handle may still be around. Stopping has to let go
/// of everything a new node binds.
///
/// Only the phone's dials greet: the PC holds each of its own before the
/// hello, and lets it go once the two are connected, when it sends none. Left
/// to chance, the started phone's dial (after `DEFER_DIAL` when it has the
/// higher ID) and the PC's next one after its backoff could connect at once
/// and both greet. The PC showed the phone online on the phone's session, the
/// ring went out on it, and the tie-break replaced it with the PC's own a
/// moment later. The ring failed with `Offline`: it had gone out, and the
/// phone may have run it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_stopped_and_started_again_in_the_same_process_reconnects() {
    // From below the ephemeral ranges, as the USB unit tests do. Other
    // sockets, this process's or another's, take ports from those, and one
    // could take the phone's port before it starts or while it's stopped: it
    // then listens on the next one.
    let usb_base = {
        let step = nectarlink_core::USB_PORT_COUNT + 1;
        let bases: Vec<u16> = (20_000u16..32_000).step_by(usize::from(step)).collect();
        // Runs of this test in other processes at once start their search elsewhere.
        let first = usize::try_from(std::process::id()).unwrap_or(0) % bases.len();
        bases
            .iter()
            .cycle()
            .skip(first)
            .take(bases.len())
            .copied()
            .find(|&base| (base..base + step).all(|p| std::net::TcpListener::bind(("127.0.0.1", p)).is_ok()))
            .expect("a free port range")
    };
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = start_usb_device("Pixel", DeviceKind::Phone, Some(usb_base), &[]).await;
    let pc_dial = pc.node.hold_at("dial.connected");
    pair_qr(&mut pc, &mut phone).await;
    pc_dial.release();
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let usb_port = phone.node.usb_port().expect("the USB listener is up");

    for round in 0..3 {
        // The PC dials again once the session ends.
        let pc_dial = pc.node.hold_at("dial.connected");
        phone.node.shutdown().await;
        wait_for(&mut pc, "the phone goes offline", |e| match e {
            NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => {
                Some(())
            }
            _ => None,
        })
        .await;
        assert!(phone.node.paired_devices().is_ok(), "a stopped node still answers what it stores");
        assert!(matches!(phone.node.ring(pc_id, true).await, Err(Error::Offline)), "and has no connections");

        let TestDevice { node: stopped, dir, .. } = phone;
        phone = start_usb_device_in(dir, "Pixel", DeviceKind::Phone, Some(usb_base), &[]).await;
        drop(stopped);
        assert_eq!(phone.node.device_id(), phone_id, "round {round}: same identity");
        assert_eq!(phone.node.usb_port(), Some(usb_port), "round {round}: the USB port was let go");

        wait_online_after_start(&mut phone, pc_id).await;
        wait_online(&mut pc, phone_id).await;
        pc_dial.release();
        with_timeout("ring after starting again", pc.node.ring(phone_id, round % 2 == 0))
            .await
            .expect("connected again");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_rpc_does_not_block_control_stream() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::PHOTOS_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::PHOTOS_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let file = phone.dir.path().join("IMG_1.jpg");
    let pixels = b"jpeg-bytes";
    std::fs::write(&file, pixels).unwrap();
    phone.platform.photos.lock().unwrap().insert("media:1".into(), file);
    let photo = nectarlink_core::Photo {
        id: "media:1".into(),
        name: "IMG_1.jpg".into(),
        size: pixels.len() as u64,
        taken: 1_790_000_000,
        screenshot: true,
        thumb: tiny_jpeg(b'1'),
    };
    phone.node.photo_taken(photo).await.unwrap();
    wait_for(&mut pc, "the photo", |e| match e {
        NodeEvent::PhotoAdded { device, .. } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let barrier = Arc::new(std::sync::Barrier::new(2));
    *phone.platform.photo_barrier.lock().unwrap() = Some(barrier.clone());

    let pc_node = pc.node.clone();
    let get_task = tokio::spawn(async move { pc_node.fetch_photo(phone_id, "media:1".into()).await });

    // Wait until the phone's `open_photo` is blocked inside `photos.get`.
    tokio::task::spawn_blocking({
        let barrier = barrier.clone();
        move || barrier.wait()
    })
    .await
    .unwrap();

    // While `photos.get` is stuck, another control-stream RPC still completes.
    with_timeout("ring while photos.get is blocked", pc.node.ring(phone_id, true))
        .await
        .expect("ring succeeds without waiting for photos.get");

    // Release `open_photo` so `photos.get` finishes cleanly.
    tokio::task::spawn_blocking(move || barrier.wait()).await.unwrap();
    let transfer_id = with_timeout("photos.get finishes", get_task).await.unwrap().expect("photo sent");
    wait_transfer(&mut pc, &transfer_id, "photo received", saved).await;
}
