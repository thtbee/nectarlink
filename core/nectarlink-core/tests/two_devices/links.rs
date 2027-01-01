// SPDX-License-Identifier: MPL-2.0

use super::*;

/// After a network change, a peer whose answer is stuck behind what it sends isn't
/// gone while its packets arrive: the PC closed a phone's session in the middle of
/// mirroring at every change (#1615).
#[tokio::test(flavor = "multi_thread")]
async fn a_network_change_keeps_a_session_whose_packets_still_arrive() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let session = pc.node.session_epoch(&phone_id).expect("connected");

    // The phone's control stream stands still at a request of its own, so the
    // answer to the PC's ping waits behind it.
    let mut hold = phone.node.hold_at("write:device.ring");
    let ring = tokio::spawn({
        let node = phone.node.clone();
        async move { node.ring(pc_id, true).await }
    });
    with_timeout("the phone's writer to stop", hold.reached()).await;

    pc.node.network_changed().await;
    // Its connection still acknowledges what the PC sends, past the check's 2 s.
    for level in 10..40 {
        let battery = Battery {
            level,
            charging: false,
            plugged: None,
            full_in: None,
            cell_bars: None,
            cell_type: None,
            wifi_bars: None,
            unplug_at: None,
            plug_in_at: None,
            saver: false,
        };
        pc.node.update_battery(battery).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(pc.node.session_epoch(&phone_id), Some(session), "the session was kept");

    hold.release();
    let rang = with_timeout("the ring", ring).await.unwrap();
    assert!(
        !matches!(rang, Err(Error::Offline | Error::Timeout)),
        "the phone's request went out on it: {rang:?}"
    );
    with_timeout("ring the phone", pc.node.ring(phone_id, true)).await.expect("still connected");
}

/// A phone just woken can take a few seconds to answer. When the PC is told to look but its
/// network is the same as before, it waits as long as it always does, and keeps the session.
#[tokio::test(flavor = "multi_thread")]
async fn a_look_with_the_network_unchanged_keeps_a_phone_that_wakes_slowly() {
    // One thread for all of the phone: while that sleeps, nothing of it answers, not even
    // its connection.
    let phone_runtime =
        tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = phone_runtime.handle().spawn(device("Pixel", DeviceKind::Phone)).await.unwrap();
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let link = pc.node.pairing_start_qr().await.unwrap().to_uri();
    let node = phone.node.clone();
    let joined = phone_runtime.handle().spawn(async move { node.pairing_join(&link).await.map(|_| ()) });
    with_timeout("join", joined).await.unwrap().expect("pairing succeeds");
    wait_online(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;
    let session = pc.node.session_epoch(&phone_id).expect("connected");

    phone_runtime.handle().spawn(async { std::thread::sleep(Duration::from_millis(2700)) });
    tokio::time::sleep(Duration::from_millis(100)).await;
    pc.node.network_changed().await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(pc.node.session_epoch(&phone_id), Some(session), "the session was kept");
    with_timeout("ring the phone", pc.node.ring(phone_id, true)).await.expect("still connected");

    // Gone for good, it's still noticed.
    phone_runtime.shutdown_background();
    let gone = tokio::time::Instant::now();
    pc.node.network_changed().await;
    while pc.node.session_epoch(&phone_id).is_some() {
        assert!(gone.elapsed() < Duration::from_secs(6), "the PC still shows it online");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    pc.node.shutdown().await;
}

/// A PC whose app hangs keeps its connection alive, but reads no messages any more. The phone
/// closes that session after a while, and what it has for its other PC still arrives.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_stops_reading_doesnt_hold_up_the_others() {
    let mut stuck = pc_with_small_window("Stuck", 64 * 1024).await;
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    grant_notification_access(&phone).await;
    pair_qr(&mut stuck, &mut phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (stuck_id, phone_id) = (stuck.node.device_id(), phone.node.device_id());
    let epoch = phone.node.session_epoch(&stuck_id).expect("connected");

    // Its reader stops at the phone's answer.
    let mut hold = stuck.node.hold_at("reply:ok");
    let ring = tokio::spawn({
        let node = stuck.node.clone();
        async move { node.ring(phone_id, true).await }
    });
    with_timeout("the PC to stop reading", hold.reached()).await;

    // More than its window and the phone's outbox take together.
    let node = phone.node.clone();
    let posting = tokio::spawn(async move {
        for i in 0..500 {
            let mut n = note(&format!("0|com.chat|{i}|null|1"), "com.chat", &format!("Message {i}"), false);
            n.text = Some(format!("{i} ").repeat(200));
            node.notification_posted(n).await;
        }
    });
    wait_for_within(&mut pc, "the last notification", Duration::from_secs(60), |e| match e {
        NodeEvent::NotificationPosted { notification, .. }
            if notification.title.as_deref() == Some("Message 499") =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    with_timeout("every notification to be handed over", posting).await.unwrap();
    assert_ne!(phone.node.session_epoch(&stuck_id), Some(epoch), "the session that stood still is over");

    // It reads again, and is back by itself.
    hold.release();
    let _ = with_timeout("the ring", ring).await;
    with_timeout("the stuck PC to be back", async {
        while stuck.node.ring(phone_id, false).await.is_err() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await;
}

/// A quiet healthy link pings once, to check the new session end to end,
/// and then lives on QUIC's own keepalives: no ping of its own every 15 s.
/// It stays online, and its round-trip time is known.
#[tokio::test(flavor = "multi_thread")]
async fn a_quiet_session_sends_no_pings_after_the_first() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // A real quiet window, past two of the looks for a sign of life every 7 s:
    // one that pinged each time would be at three by now.
    tokio::time::sleep(Duration::from_millis(15_500)).await;

    // Still the same live session (a count needs one), with at most one
    // more ping: a window can look empty when a keepalive arrives just
    // after the look (about RTT / 5 s of them).
    for (who, pings) in
        [("PC", pc.node.heartbeat_pings(&phone_id)), ("phone", phone.node.heartbeat_pings(&pc_id))]
    {
        assert!((1..=2).contains(&pings), "{who} sent {pings} pings in 15 s");
    }
    // And neither side saw the other go offline meanwhile.
    for (dev, peer) in [(&mut pc, phone_id), (&mut phone, pc_id)] {
        while let Ok(event) = dev.events.try_recv() {
            let went = matches!(event, NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if device == peer);
            assert!(!went, "{} saw its peer go offline", dev.name);
        }
    }
}

/// The link test (#726) measures the round trip and both directions on the
/// path in use, moves no more than its cap, and either side can run it again
/// once the first is done; an unpaired or offline device can't be tested.
#[tokio::test(flavor = "multi_thread")]
async fn link_test_measures_round_trip_and_both_directions() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    assert_eq!(pc.node.is_near(&phone_id), Some(true));
    assert_eq!(phone.node.is_near(&pc_id), Some(true));
    let test = tokio::time::timeout(Duration::from_secs(30), pc.node.link_test(phone_id, false))
        .await
        .expect("a link test takes seconds")
        .expect("link test runs");
    assert_eq!(test.path, nectarlink_core::ConnectionPath::Lan);
    assert!(test.samples > 0 && test.samples + test.lost <= 50, "{test:?}");
    assert!(test.rtt_p50_ms > 0.0 && test.rtt_p50_ms <= test.rtt_p95_ms, "{test:?}");
    assert_eq!(test.skipped, None, "{test:?}");
    assert!(test.up_mbps.is_some_and(|m| m > 0.0), "{test:?}");
    assert!(test.down_mbps.is_some_and(|m| m > 0.0), "{test:?}");

    // The answering side is free again: the phone tests the PC too.
    let back = tokio::time::timeout(Duration::from_secs(30), phone.node.link_test(pc_id, false))
        .await
        .expect("a link test takes seconds")
        .expect("link test runs the other way");
    assert_eq!(back.skipped, None, "{back:?}");

    // Still connected afterwards: the test filled the link for a moment, nothing more.
    with_timeout("ring", pc.node.ring(phone_id, true)).await.expect("ring after the test");

    let stranger = nectarlink_core::DeviceId([7; 32]);
    assert!(matches!(pc.node.link_test(stranger, false).await, Err(Error::Offline)));
    assert_eq!(pc.node.is_near(&stranger), None);
}

/// USB only is a switch on the phone: its open LAN session closes, the PC's
/// dials are refused and never show it online, and turning it off lets the
/// PC reconnect.
#[tokio::test(flavor = "multi_thread")]
async fn usb_only_closes_a_lan_session_refuses_new_ones_and_lets_the_pc_back_when_turned_off() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let offline = |dev: &TestDevice| {
        dev.node.paired_devices().unwrap().iter().all(|d| !matches!(d.link, LinkState::Online { .. }))
    };
    let never_online = |dev: &mut TestDevice, peer: nectarlink_core::DeviceId| {
        while let Ok(event) = dev.events.try_recv() {
            if let NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } = event {
                assert_ne!(device, peer, "{} showed the USB only phone online over the LAN", dev.name);
            }
        }
    };

    // The open session closes.
    phone.node.set_usb_only(true);
    assert!(phone.node.usb_only());
    for (dev, peer) in [(&mut phone, pc_id), (&mut pc, phone_id)] {
        wait_for(dev, "the LAN session closing", |e| match e {
            NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == peer => Some(()),
            _ => None,
        })
        .await;
    }

    // The PC dials again with its backoff (1 s, then 2 s); the phone refuses.
    // A window of refused dials: no event marks each one.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(offline(&pc) && offline(&phone), "still disconnected while USB only is on");
    never_online(&mut pc, phone_id);
    never_online(&mut phone, pc_id);

    // Off again: the PC gets back in.
    phone.node.set_usb_only(false);
    assert!(!phone.node.usb_only());
    wait_online(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;
    // Both sides dial once USB only is off, so the first session can be the
    // duplicate that closes right after it comes up. The one that stays takes
    // over without the link going offline, so no new "online" comes: try the
    // ring again for a moment instead of waiting for one.
    with_timeout("ring after USB only is off", async {
        loop {
            match pc.node.ring(phone_id, true).await {
                Err(Error::Offline) => tokio::time::sleep(Duration::from_millis(200)).await,
                result => break result,
            }
        }
    })
    .await
    .expect("ring works again");
}

/// [`start_usb_device_in`], with each connection kept on the path it opened on
/// (the `test-support` hook): a test of the USB or Bluetooth link stays on it,
/// not on the direct path two nodes on one machine also have.
async fn start_pinned_usb_device_in(
    dir: TempDir,
    name: &'static str,
    kind: DeviceKind,
    offers: &[&str],
) -> TestDevice {
    start_usb_node(dir, name, kind, None, offers, true).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bluetooth_link_carries_light_messages_only() {
    use nectarlink_core::ConnectionPath;
    // The phone and PC are paired, then both come back on new ports with no
    // network discovery, so neither reaches the other any more. A Bluetooth
    // link, which each platform pipes into the core on loopback, carries the
    // session: a ring goes through, a phone storage listing doesn't.
    let mut pc = device("Desktop BT", DeviceKind::Desktop).await;
    let mut phone = start_usb_device("Pixel BT", DeviceKind::Phone, None, &["storage.read"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let (TestDevice { node: pc_node, dir: pc_dir, .. }, TestDevice { node: phone_node, dir: phone_dir, .. }) =
        (pc, phone);
    pc_node.shutdown().await;
    phone_node.shutdown().await;
    // Each kept the other's addresses from the first session: forget them, so the
    // link is the only way the PC knows to reach the phone.
    drop((pc_node, phone_node));
    for dir in [&pc_dir, &phone_dir] {
        let db = rusqlite::Connection::open(dir.path().join("nectarlink.db")).unwrap();
        db.execute("UPDATE peers SET last_addrs = ''", []).unwrap();
    }
    // Kept on the link: two nodes on one machine also reach each other
    // directly, and QUIC would otherwise move the session there before the
    // checks below run.
    let mut pc = start_pinned_usb_device_in(pc_dir, "Desktop BT", DeviceKind::Desktop, &[]).await;
    let phone = start_pinned_usb_device_in(phone_dir, "Pixel BT", DeviceKind::Phone, &["storage.read"]).await;
    assert!(
        pc.node.bluetooth_wanted().iter().any(|(id, name)| *id == phone_id && name == "Pixel BT"),
        "an offline paired phone is one Bluetooth would help"
    );

    // The app opens it from its own thread, outside the node's runtime (#654).
    let (first, again) = std::thread::scope(|s| {
        s.spawn(|| (phone.node.start_bluetooth_listener(), phone.node.start_bluetooth_listener()))
            .join()
            .expect("opening the listener off the runtime doesn't panic")
    });
    let port = first.expect("the Bluetooth listener is up");
    assert_eq!(again, Some(port), "it's opened once");
    let link: SocketAddr = ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into();
    let connected = with_timeout("connect over Bluetooth", pc.node.connect_bluetooth(link)).await;
    assert_eq!(connected.unwrap(), phone_id);
    let path = wait_for(&mut pc, "the phone online", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } } if *device == phone_id => {
            Some(*path)
        }
        _ => None,
    })
    .await;
    assert_eq!(path, ConnectionPath::Bluetooth, "the session runs over the Bluetooth link");
    assert!(pc.node.bluetooth_wanted().is_empty(), "an online phone doesn't need a link");
    assert!(
        matches!(pc.node.connect_bluetooth(link).await, Err(Error::Denied)),
        "a second link to a connected phone is refused"
    );

    with_timeout("ring over Bluetooth", pc.node.ring(phone_id, true)).await.expect("a ring is light");
    let listed = with_timeout("list storage", pc.node.storage_list(phone_id, "")).await;
    assert!(
        matches!(listed, Err(Error::Unsupported)),
        "listing storage isn't sent over Bluetooth: {listed:?}"
    );
    // The PC's sound neither as a datagram nor queued on the control stream.
    pc.node.set_device_toggle(phone_id, "media", true).unwrap();
    let sound = pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, vec![0; 480]).await;
    assert!(matches!(sound, Err(Error::Unsupported)), "the PC's sound isn't sent over Bluetooth: {sound:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A direct path takes over from Bluetooth although it isn't faster: Bluetooth carries only
/// light messages, and a Wi-Fi that was asleep answers slowly at first. A path that isn't
/// taken is closed, and the next one is tried a minute later.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_leaves_bluetooth_for_a_direct_path_that_is_no_faster() {
    use nectarlink_core::ConnectionPath;
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = start_usb_device("Pixel", DeviceKind::Phone, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let (TestDevice { node: pc_node, dir: pc_dir, .. }, TestDevice { node: phone_node, dir: phone_dir, .. }) =
        (pc, phone);
    pc_node.shutdown().await;
    phone_node.shutdown().await;
    drop((pc_node, phone_node));
    for dir in [&pc_dir, &phone_dir] {
        let db = rusqlite::Connection::open(dir.path().join("nectarlink.db")).unwrap();
        db.execute("UPDATE peers SET last_addrs = ''", []).unwrap();
    }

    // Both know no address, so only the Bluetooth link brings them together. On one
    // computer it's as fast as the direct path.
    let pc = start_usb_device_in(pc_dir, "Desktop", DeviceKind::Desktop, None, &[]).await;
    let phone = start_usb_device_in(phone_dir, "Pixel", DeviceKind::Phone, None, &[]).await;
    let port = phone.node.start_bluetooth_listener().expect("the Bluetooth listener is up");
    let link = SocketAddr::from(([127, 0, 0, 1], port));
    with_timeout("connect over Bluetooth", pc.node.connect_bluetooth(link)).await.expect("connected");
    for dev in [&pc, &phone] {
        until("the session on the direct path", || {
            let devices = dev.node.paired_devices().unwrap();
            matches!(devices[0].link, LinkState::Online { path: ConnectionPath::Lan, .. })
        })
        .await;
    }
    with_timeout("ring", pc.node.ring(phone_id, true)).await.expect("ring works");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn link_state_follows_path_migration_without_waiting_for_heartbeat() {
    use nectarlink_core::ConnectionPath;
    // Start pinned on a Bluetooth link, then unpin so QUIC moves the live
    // session onto the direct path between the two nodes. The cached link
    // state and LinkChanged event must follow right away instead of waiting
    // for the 7 s heartbeat.
    let mut pc = device("Desktop Migrate", DeviceKind::Desktop).await;
    let mut phone = start_usb_device("Pixel Migrate", DeviceKind::Phone, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;

    let (TestDevice { node: pc_node, dir: pc_dir, .. }, TestDevice { node: phone_node, dir: phone_dir, .. }) =
        (pc, phone);
    pc_node.shutdown().await;
    phone_node.shutdown().await;
    drop((pc_node, phone_node));
    for dir in [&pc_dir, &phone_dir] {
        let db = rusqlite::Connection::open(dir.path().join("nectarlink.db")).unwrap();
        db.execute("UPDATE peers SET last_addrs = ''", []).unwrap();
    }

    let mut pc = start_pinned_usb_device_in(pc_dir, "Desktop Migrate", DeviceKind::Desktop, &[]).await;
    let phone = start_pinned_usb_device_in(phone_dir, "Pixel Migrate", DeviceKind::Phone, &[]).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let (pc_addrs, phone_addrs) = tokio::join!(pc.node.direct_addrs(), phone.node.direct_addrs());

    let port = phone.node.start_bluetooth_listener().expect("the Bluetooth listener is up");
    let link = SlowLink::to(("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into()).await;
    let connected = with_timeout("connect over Bluetooth", pc.node.connect_bluetooth(link.addr)).await;
    assert_eq!(connected.unwrap(), phone_id);
    let path = wait_for(&mut pc, "the phone online over Bluetooth", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } } if *device == phone_id => {
            Some(*path)
        }
        _ => None,
    })
    .await;
    assert_eq!(path, ConnectionPath::Bluetooth, "starts pinned on Bluetooth");
    let epoch = pc.node.session_epoch(&phone_id).expect("session epoch");
    assert!(
        pc.node.paired_devices().unwrap().into_iter().any(|d| {
            d.id == phone_id && matches!(d.link, LinkState::Online { path: ConnectionPath::Bluetooth, .. })
        }),
        "paired_devices() starts on Bluetooth"
    );
    pc.node.set_device_toggle(phone_id, "media", true).unwrap();
    let blocked = pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, vec![0; 480]).await;
    assert!(matches!(blocked, Err(Error::Unsupported)), "heavy traffic gated on Bluetooth: {blocked:?}");

    // Make the direct LAN addresses known, add latency to the Bluetooth pipe so
    // QUIC sees a clear RTT difference, and unpin both sides concurrently.
    pc.node.add_known_addrs(phone_id, &phone_addrs);
    phone.node.add_known_addrs(pc_id, &pc_addrs);
    link.set_delay(Duration::from_millis(80));
    tokio::join!(pc.node.unpin_first_path(), phone.node.unpin_first_path());
    with_timeout("nudge traffic after unpin", pc.node.ring(phone_id, true)).await.unwrap();

    // How long QUIC takes to move is the machine's business. What's checked is
    // that the link state follows the move: heavy traffic goes by the live
    // path, so the first sound let through marks when it moved.
    const FOLLOWS: Duration = Duration::from_secs(3);
    let deadline = tokio::time::Instant::now() + WAIT;
    let mut moved_at = None;
    let mut nudged_at = tokio::time::Instant::now();
    loop {
        match tokio::time::timeout(Duration::from_millis(20), pc.events.recv()).await {
            Ok(Ok(NodeEvent::LinkChanged { device, link })) if device == phone_id => match link {
                LinkState::Online { path: ConnectionPath::Lan, .. } => break,
                // An initial heartbeat RTT update before migration completes is fine.
                LinkState::Online { path: ConnectionPath::Bluetooth, .. } => {}
                other => panic!("unexpected link state during path migration: {other:?}"),
            },
            Ok(Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(e)) => panic!("event stream ended: {e}"),
            Err(_) => {}
        }
        let now = tokio::time::Instant::now();
        assert!(
            now < deadline,
            "timed out waiting for LinkChanged to Lan; the live path moved: {}",
            moved_at.is_some()
        );
        match moved_at {
            Some(at) => assert!(
                now - at < FOLLOWS,
                "no LinkChanged {:?} after the live path moved, expected well under the 7 s heartbeat",
                now - at
            ),
            None => {
                if pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, vec![0; 480]).await.is_ok() {
                    moved_at = Some(tokio::time::Instant::now());
                }
            }
        }
        // Keep light traffic flowing so iroh updates path RTTs and
        // re-evaluates path selection once the direct path is open.
        if nudged_at.elapsed() >= Duration::from_millis(500) {
            let _ = tokio::time::timeout(Duration::from_millis(500), pc.node.ring(phone_id, true)).await;
            nudged_at = tokio::time::Instant::now();
        }
    }

    assert_eq!(
        pc.node.session_epoch(&phone_id),
        Some(epoch),
        "migrated in place on the same session without reconnecting"
    );
    assert!(
        pc.node.paired_devices().unwrap().into_iter().any(|d| {
            d.id == phone_id && matches!(d.link, LinkState::Online { path: ConnectionPath::Lan, .. })
        }),
        "paired_devices() updated to Lan"
    );
    let allowed = pc.node.send_pc_audio_pcm(&phone_id, 48_000, 2, vec![0; 480]).await;
    assert!(allowed.is_ok(), "heavy traffic allowed after moving to Lan: {allowed:?}");

    // Ending the session must not emit a trailing Online LinkChanged after Offline.
    link.set_delay(Duration::ZERO);
    phone.node.shutdown().await;
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    let quiet_until = tokio::time::Instant::now() + Duration::from_millis(300);
    loop {
        let remaining = quiet_until.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(remaining, pc.events.recv()).await {
            Ok(Ok(NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } }))
                if device == phone_id =>
            {
                panic!("received LinkChanged Online ({path:?}) after the session ended")
            }
            Ok(Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(_)) | Err(_) => break,
        }
    }

    pc.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bluetooth_link_isnt_wanted_while_only_the_cable_is() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    phone.node.shutdown().await;
    eventually("the offline phone is one Bluetooth would help", || {
        pc.node.bluetooth_wanted().iter().any(|(id, _)| *id == phone_id)
    })
    .await;
    pc.node.set_usb_only(true);
    assert!(pc.node.bluetooth_wanted().is_empty(), "only the cable is allowed");
    pc.node.shutdown().await;
}

/// A loopback relay standing in for the platform's Bluetooth pipe, which can
/// hold what it passes on for a while, as a slow link does (an idle one wakes
/// slowly, and an answer waits behind what's already on its way).
struct SlowLink {
    addr: SocketAddr,
    delay_ms: Arc<std::sync::atomic::AtomicU64>,
    /// Drops both sockets when it's cancelled: the cable is pulled.
    pulled: tokio_util::sync::CancellationToken,
}

impl SlowLink {
    async fn to(target: SocketAddr) -> SlowLink {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let delay_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let delay = delay_ms.clone();
        let pulled = tokio_util::sync::CancellationToken::new();
        let pull = pulled.clone();
        tokio::spawn(pull.run_until_cancelled_owned(async move {
            let Ok((inbound, _)) = listener.accept().await else { return };
            let Ok(outbound) = tokio::net::TcpStream::connect(target).await else { return };
            let _ = (inbound.set_nodelay(true), outbound.set_nodelay(true));
            let (in_read, in_write) = inbound.into_split();
            let (out_read, out_write) = outbound.into_split();
            tokio::join!(
                Self::carry(in_read, out_write, delay.clone()),
                Self::carry(out_read, in_write, delay)
            );
        }));
        SlowLink { addr, delay_ms, pulled }
    }

    fn set_delay(&self, delay: Duration) {
        self.delay_ms.store(delay.as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
    }

    /// Passes bytes on in order, each batch held for the delay set when it came.
    async fn carry(
        mut from: tokio::net::tcp::OwnedReadHalf,
        mut to: tokio::net::tcp::OwnedWriteHalf,
        delay_ms: Arc<std::sync::atomic::AtomicU64>,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(tokio::time::Instant, Vec<u8>)>();
        let writer = async move {
            while let Some((due, bytes)) = rx.recv().await {
                tokio::time::sleep_until(due).await;
                if to.write_all(&bytes).await.is_err() {
                    return;
                }
            }
        };
        let reader = async move {
            let mut buf = vec![0u8; 64 * 1024];
            while let Ok(n) = from.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let held = Duration::from_millis(delay_ms.load(std::sync::atomic::Ordering::Relaxed));
                if tx.send((tokio::time::Instant::now() + held, buf[..n].to_vec())).is_err() {
                    break;
                }
            }
            drop(tx);
        };
        tokio::join!(writer, reader);
    }
}

/// A loopback relay standing in for the platform's Bluetooth pipe that can be
/// cut, as when the phone walks out of Bluetooth range.
struct CutLink {
    addr: SocketAddr,
    cut: Arc<tokio::sync::Notify>,
}

impl CutLink {
    async fn to(target: SocketAddr) -> CutLink {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let cut = Arc::new(tokio::sync::Notify::new());
        let cut_rx = cut.clone();
        tokio::spawn(async move {
            let Ok((mut inbound, _)) = listener.accept().await else { return };
            let Ok(mut outbound) = tokio::net::TcpStream::connect(target).await else { return };
            let _ = (inbound.set_nodelay(true), outbound.set_nodelay(true));
            tokio::select! {
                _ = cut_rx.notified() => {}
                _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound) => {}
            }
        });
        CutLink { addr, cut }
    }

    /// Drops both sockets: each side's tunnel ends.
    fn cut(&self) {
        self.cut.notify_one();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dropped_bluetooth_link_ends_the_session_instead_of_calling_it_the_lan() {
    use nectarlink_core::ConnectionPath;
    // The session runs only over a Bluetooth link. When the link goes, the
    // session on it is closed at once; it used to be reported online over the
    // LAN on the dead tunnel until the heartbeat gave up.
    let mut pc = start_usb_device("Desktop BT", DeviceKind::Desktop, None, &[]).await;
    let mut phone = start_usb_device("Pixel BT", DeviceKind::Phone, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let (TestDevice { node: pc_node, dir: pc_dir, .. }, TestDevice { node: phone_node, dir: phone_dir, .. }) =
        (pc, phone);
    pc_node.shutdown().await;
    phone_node.shutdown().await;
    drop((pc_node, phone_node));
    for dir in [&pc_dir, &phone_dir] {
        let db = rusqlite::Connection::open(dir.path().join("nectarlink.db")).unwrap();
        db.execute("UPDATE peers SET last_addrs = ''", []).unwrap();
    }
    let mut pc = start_pinned_usb_device_in(pc_dir, "Desktop BT", DeviceKind::Desktop, &[]).await;
    let phone = start_pinned_usb_device_in(phone_dir, "Pixel BT", DeviceKind::Phone, &[]).await;

    let port = phone.node.start_bluetooth_listener().expect("the Bluetooth listener is up");
    let link = CutLink::to(("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into()).await;
    let connected = with_timeout("connect over Bluetooth", pc.node.connect_bluetooth(link.addr)).await;
    assert_eq!(connected.unwrap(), phone_id);
    let path = wait_for(&mut pc, "the phone online", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } } if *device == phone_id => {
            Some(*path)
        }
        _ => None,
    })
    .await;
    assert_eq!(path, ConnectionPath::Bluetooth, "the session runs over the Bluetooth link");

    link.cut();
    // Well under the heartbeat's timeout, so only closing the session gets here.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(remaining, pc.events.recv()).await {
            Err(_) => panic!("the session on the dropped link stayed up"),
            Ok(Ok(NodeEvent::LinkChanged { device, link })) if device == phone_id => match link {
                LinkState::Offline { .. } | LinkState::Connecting => break,
                // A round trip measured just before the cut.
                LinkState::Online { path: ConnectionPath::Bluetooth, .. } => {}
                LinkState::Online { path, .. } => {
                    panic!("the phone was reported online over {path:?} on a dropped link")
                }
            },
            Ok(Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(e)) => panic!("event stream ended: {e}"),
        }
    }

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cable_plugged_in_under_a_bluetooth_link_moves_the_session_onto_it() {
    use nectarlink_core::ConnectionPath;
    // The session runs only over a Bluetooth link, then a USB tunnel opens.
    // The Bluetooth link closes for the cable, so the session goes on over the
    // cable at once; it used to stay on the dead link, reported online over USB,
    // until the heartbeat gave up. How it gets there isn't asked: closed and
    // dialed again, replaced by a new one without a word of being offline, or
    // moved as it is.
    let mut pc = start_usb_device("Desktop BT USB", DeviceKind::Desktop, None, &[]).await;
    let mut phone = start_usb_device("Pixel BT USB", DeviceKind::Phone, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let (TestDevice { node: pc_node, dir: pc_dir, .. }, TestDevice { node: phone_node, dir: phone_dir, .. }) =
        (pc, phone);
    pc_node.shutdown().await;
    phone_node.shutdown().await;
    drop((pc_node, phone_node));
    for dir in [&pc_dir, &phone_dir] {
        let db = rusqlite::Connection::open(dir.path().join("nectarlink.db")).unwrap();
        db.execute("UPDATE peers SET last_addrs = ''", []).unwrap();
    }
    let mut pc = start_pinned_usb_device_in(pc_dir, "Desktop BT USB", DeviceKind::Desktop, &[]).await;
    let phone = start_usb_node(phone_dir, "Pixel BT USB", DeviceKind::Phone, Some(0), &[], true).await;

    let port = phone.node.start_bluetooth_listener().expect("the Bluetooth listener is up");
    let link = CutLink::to(("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into()).await;
    let connected = with_timeout("connect over Bluetooth", pc.node.connect_bluetooth(link.addr)).await;
    assert_eq!(connected.unwrap(), phone_id);
    let path = wait_for(&mut pc, "the phone online", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } } if *device == phone_id => {
            Some(*path)
        }
        _ => None,
    })
    .await;
    assert_eq!(path, ConnectionPath::Bluetooth, "the session runs over the Bluetooth link");

    assert_eq!(usb_tunnel_from_adb(&pc, &phone).await, phone_id);
    // The tunnel is checked first, which can take a busy machine a while. The Bluetooth link
    // still carries the session then, and closes only once this is said.
    wait_for(&mut pc, "the phone online over USB", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == phone_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    // Under the heartbeat's timeout. Over the dead link there'd be no answer until then.
    let answered = async {
        while pc.node.ring(phone_id, false).await.is_err() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let answered = tokio::time::timeout(Duration::from_secs(10), answered).await;
    assert!(answered.is_ok(), "the session on the replaced Bluetooth link stayed up");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unplugging_usb_while_on_lan_keeps_the_session_and_returns_to_lan() {
    use nectarlink_core::ConnectionPath;
    // A session already running over the LAN gets a USB tunnel plugged in and
    // then unplugged: on_usb_tunnel_disconnected must keep the live session
    // across network_change() and refresh the published path back to Lan.
    let mut pc = start_usb_device("Desktop USB LAN", DeviceKind::Desktop, None, &[]).await;
    let mut phone = start_usb_device("Pixel USB LAN", DeviceKind::Phone, Some(0), &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let pc_epoch = pc.node.session_epoch(&phone_id).expect("pc session");
    let phone_epoch = phone.node.session_epoch(&pc_id).expect("phone session");

    let nonce = usb_nonce();
    assert_eq!(
        phone.node.allow_usb_pairing(&pc_id.to_string(), &nonce),
        Some(phone_id.to_string()),
        "the probe names the phone"
    );
    let usb_port = phone.node.usb_port().expect("phone bound its USB listener");
    let cable = CutLink::to(("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), usb_port).into()).await;
    let connected =
        with_timeout("connect USB tunnel", pc.node.connect_usb_tunnel(cable.addr, Some(&nonce))).await;
    assert_eq!(connected.unwrap(), phone_id);

    wait_for(&mut pc, "pc online over usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == phone_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    wait_for(&mut phone, "phone online over usb", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path: ConnectionPath::Usb, .. } }
            if *device == pc_id =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    assert_eq!(pc.node.session_epoch(&phone_id), Some(pc_epoch));
    assert_eq!(phone.node.session_epoch(&pc_id), Some(phone_epoch));

    cable.cut();
    for (dev, peer, side) in [(&mut pc, phone_id, "pc"), (&mut phone, pc_id, "phone")] {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(remaining, dev.events.recv()).await {
                Ok(Ok(NodeEvent::LinkChanged { device, link })) if device == peer => match link {
                    LinkState::Online { path: ConnectionPath::Lan, .. } => break,
                    LinkState::Online { path: ConnectionPath::Usb, .. } => {}
                    other => panic!("{side} dropped or hit unexpected link state on USB unplug: {other:?}"),
                },
                Ok(Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
                Ok(Err(e)) => panic!("{side}: event stream ended: {e}"),
                Err(_) => panic!("{side}: timed out waiting for LinkChanged back to Lan after USB unplug"),
            }
        }
    }

    assert_eq!(pc.node.session_epoch(&phone_id), Some(pc_epoch), "pc session survived USB unplug");
    assert_eq!(phone.node.session_epoch(&pc_id), Some(phone_epoch), "phone session survived USB unplug");
    assert!(
        pc.node.paired_devices().unwrap().into_iter().any(|d| {
            d.id == phone_id && matches!(d.link, LinkState::Online { path: ConnectionPath::Lan, .. })
        }),
        "pc paired_devices() returned to Lan"
    );
    with_timeout("ring after USB unplug", pc.node.ring(phone_id, true)).await.expect("session still works");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quick_settings_work_over_bluetooth_and_a_network_change_keeps_the_link() {
    use nectarlink_core::{
        ConnectionPath, PhoneToggleValue, PhoneToggles, TOGGLES_FLASHLIGHT, TOGGLES_READ, TOGGLES_SHOW,
        ringer_modes, toggle_ids,
    };
    // The phone reaches the PC only over Bluetooth (#1220): the flashlight
    // goes on from the PC, and the link stays up through a network change on
    // either side while its round trip is longer than a quick ping waits.
    let toggles = PhoneToggles {
        dnd: false,
        ringer: ringer_modes::RING.into(),
        flashlight: Some(false),
        volume: 50,
        brightness: 50,
        wifi: false,
        bluetooth: true,
        location: None,
        ring_volume: None,
        notification_volume: None,
        alarm_volume: None,
        auto_brightness: None,
    };
    let phone_offers = [TOGGLES_READ, TOGGLES_FLASHLIGHT];
    let mut pc = start_usb_device("Desktop BT", DeviceKind::Desktop, None, &[TOGGLES_SHOW]).await;
    let mut phone = start_usb_device("Pixel BT", DeviceKind::Phone, None, &phone_offers).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let (TestDevice { node: pc_node, dir: pc_dir, .. }, TestDevice { node: phone_node, dir: phone_dir, .. }) =
        (pc, phone);
    pc_node.shutdown().await;
    phone_node.shutdown().await;
    drop((pc_node, phone_node));
    for dir in [&pc_dir, &phone_dir] {
        let db = rusqlite::Connection::open(dir.path().join("nectarlink.db")).unwrap();
        db.execute("UPDATE peers SET last_addrs = ''", []).unwrap();
    }
    // Kept on the link: two nodes on one machine also reach each other
    // directly, and QUIC would move the session there within seconds.
    let mut pc = start_pinned_usb_device_in(pc_dir, "Desktop BT", DeviceKind::Desktop, &[TOGGLES_SHOW]).await;
    let phone = start_pinned_usb_device_in(phone_dir, "Pixel BT", DeviceKind::Phone, &phone_offers).await;
    phone.node.toggles_changed(toggles).await.unwrap();

    let port = phone.node.start_bluetooth_listener().expect("the Bluetooth listener is up");
    let link = SlowLink::to(("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into()).await;
    let connected = with_timeout("connect over Bluetooth", pc.node.connect_bluetooth(link.addr)).await;
    assert_eq!(connected.unwrap(), phone_id);
    let path = wait_for(&mut pc, "the phone online", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Online { path, .. } } if *device == phone_id => {
            Some(*path)
        }
        _ => None,
    })
    .await;
    assert_eq!(path, ConnectionPath::Bluetooth, "the session runs over the Bluetooth link");

    with_timeout(
        "flashlight on over Bluetooth",
        pc.node.set_phone_toggle(phone_id, toggle_ids::FLASHLIGHT.into(), PhoneToggleValue::Bool(true)),
    )
    .await
    .expect("quick settings go over Bluetooth");
    assert!(
        phone
            .platform
            .phone_toggles
            .lock()
            .unwrap()
            .contains(&(toggle_ids::FLASHLIGHT.to_owned(), PhoneToggleValue::Bool(true))),
        "the phone switched its flashlight on"
    );

    // Still on the link, so the network change below meets a Bluetooth session
    // (#1220's case). The link state is refreshed only with the round trip, so
    // ask the session.
    let before = with_timeout("the path in use", pc.node.link_test(phone_id, false)).await.map(|t| t.path);
    assert!(
        matches!(before, Ok(ConnectionPath::Bluetooth)),
        "still on the link before the network change: {before:?}"
    );

    // Each way takes longer now than the 2 s ping after a network change waited.
    link.set_delay(Duration::from_millis(1200));
    // One side at a time, the phone first, as a phone with no network runs the
    // check by itself (#1220): two probes at once would each hear the other's
    // ping in time and keep the link up even without the exemption.
    for (side, node) in [("phone", &phone.node), ("PC", &pc.node)] {
        node.network_changed().await;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(remaining, pc.events.recv()).await {
                Err(_) => break,
                Ok(Ok(NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } }))
                    if device == phone_id =>
                {
                    panic!("a network change on the {side} closed the Bluetooth link")
                }
                Ok(Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
                Ok(Err(e)) => panic!("event stream ended: {e}"),
            }
        }
    }
    with_timeout(
        "flashlight off over a slow link",
        pc.node.set_phone_toggle(phone_id, toggle_ids::FLASHLIGHT.into(), PhoneToggleValue::Bool(false)),
    )
    .await
    .expect("an action waits for a slow link");
    assert!(
        matches!(
            with_timeout("list storage", phone.node.storage_list(pc.node.device_id(), "")).await,
            Err(Error::Unsupported)
        ),
        "what needs a stream is refused, and the link stays"
    );
    link.set_delay(Duration::ZERO);
    with_timeout("ring over Bluetooth", pc.node.ring(phone_id, true)).await.expect("still connected");
    let after = with_timeout("the path in use", pc.node.link_test(phone_id, false)).await.map(|t| t.path);
    assert!(
        matches!(after, Ok(ConnectionPath::Bluetooth)),
        "on the link through the network change: {after:?}"
    );

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bluetooth_link_from_an_unpaired_pc_goes_nowhere() {
    let pc = start_usb_device("Desktop BT", DeviceKind::Desktop, None, &[]).await;
    let phone = start_usb_device("Pixel BT", DeviceKind::Phone, None, &[]).await;
    let port = phone.node.start_bluetooth_listener().expect("the Bluetooth listener is up");
    let link: SocketAddr = ("127.0.0.1".parse::<std::net::IpAddr>().unwrap(), port).into();
    assert!(matches!(pc.node.connect_bluetooth(link).await, Err(Error::NotPaired | Error::Network(_))));
    assert!(pc.node.paired_devices().unwrap().is_empty());
    assert!(phone.node.paired_devices().unwrap().is_empty());
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Bytes on the control stream between `a` and `peer` so far, both ways.
fn link_bytes(a: &TestDevice, peer: nectarlink_core::DeviceId) -> u64 {
    a.node.link_traffic(&peer).iter().map(|k| k.sent_bytes + k.received_bytes).sum()
}

/// With a phone and two PCs all connected and everything shared (notifications
/// with pictures, players with artwork both ways, quick settings, the
/// wallpaper), nothing streams once they've caught up: a reported steady
/// ~600 kbps at idle stopped the moment one of three devices disconnected.
#[tokio::test(flavor = "multi_thread")]
async fn three_devices_at_rest_send_next_to_nothing() {
    use nectarlink_core::{PhoneToggles, Wallpaper, ringer_modes, wallpaper};
    fn jpeg(fill: u8) -> Vec<u8> {
        let mut bytes =
            vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x03, 0x0C, 0x01, 0x68, 1, 1, 0x11, 0, 0xFF, 0xD9];
        bytes.resize(60_000, fill);
        bytes
    }
    let pc_caps = ["media.remote", nectarlink_core::TOGGLES_SHOW, "pc.links"];
    let mut desktop = device_with("Desktop", DeviceKind::Desktop, &pc_caps).await;
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, &pc_caps).await;
    let mut phone = device_with(
        "Galaxy",
        DeviceKind::Phone,
        &[
            wallpaper::SEND,
            "notify.mirror",
            "notify.reply",
            nectarlink_core::TOGGLES_READ,
            nectarlink_core::TOGGLES_PC_ACTIVE_OPT_IN,
            "media.remote",
        ],
    )
    .await;
    *phone.platform.wallpaper.lock().unwrap() = Some(Wallpaper::picture(jpeg(1)));
    pair_qr(&mut desktop, &mut phone).await;
    pair_qr(&mut laptop, &mut phone).await;
    pair_qr(&mut desktop, &mut laptop).await;
    let (desktop_id, laptop_id, phone_id) =
        (desktop.node.device_id(), laptop.node.device_id(), phone.node.device_id());

    // Everything a phone and two PCs share at once.
    let mut with_picture = note("k1", "com.chat", "Ana", true);
    with_picture.image = Some(jpeg(3));
    phone.node.notifications_reset(vec![with_picture, note("k2", "com.mail", "Bo", true)]).await;
    phone.node.media_changed(vec![player("com.music", "Song", Some(("a1", jpeg(4))))]).await;
    desktop.node.media_changed(vec![player("spotify", "Track", Some(("d1", jpeg(5))))]).await;
    laptop.node.media_changed(vec![player("vlc", "Film", Some(("l1", jpeg(6))))]).await;
    phone
        .node
        .toggles_changed(PhoneToggles {
            dnd: false,
            ringer: ringer_modes::RING.into(),
            flashlight: None,
            volume: 50,
            brightness: 50,
            wifi: true,
            bluetooth: true,
            location: None,
            ring_volume: None,
            notification_volume: None,
            alarm_volume: None,
            auto_brightness: None,
        })
        .await
        .unwrap();
    for pc in [&desktop, &laptop] {
        with_timeout("watch the wallpaper", pc.node.watch_wallpaper(phone_id, true)).await.unwrap();
        pc.node.refresh().await;
    }
    phone.node.refresh().await;
    phone.node.wallpaper_changed().await;

    // Settled, then a few quiet seconds.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let links = [(&phone, desktop_id), (&phone, laptop_id), (&desktop, laptop_id)];
    let before: Vec<u64> = links.iter().map(|(a, peer)| link_bytes(a, *peer)).collect();
    tokio::time::sleep(Duration::from_secs(6)).await;
    for ((a, peer), before) in links.iter().zip(before) {
        let moved = link_bytes(a, *peer) - before;
        assert!(
            moved < 4 * 1024,
            "{} sent and got {moved} bytes in 6 quiet seconds with {peer:?}: {:?}",
            a.name,
            a.node.link_traffic(peer)
        );
    }
}

/// Two devices that kept answering each other with the same state would run
/// at the speed of the link: past a few unchanged copies in a short while, a
/// full-state message is left out, and a real change still goes at once.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_state_sent_over_and_over_is_held_to_a_few_copies() {
    use nectarlink_core::{PhoneToggles, TOGGLES_READ, TOGGLES_SHOW, ringer_modes};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[TOGGLES_SHOW]).await;
    let mut phone = device_with("Galaxy", DeviceKind::Phone, &[TOGGLES_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let state = |volume| PhoneToggles {
        dnd: false,
        ringer: ringer_modes::RING.into(),
        flashlight: None,
        volume,
        brightness: 50,
        wifi: true,
        bluetooth: true,
        location: None,
        ring_volume: None,
        notification_volume: None,
        alarm_volume: None,
        auto_brightness: None,
    };
    for _ in 0..40 {
        phone.node.toggles_changed(state(50)).await.unwrap();
    }
    phone.node.toggles_changed(state(70)).await.unwrap();
    wait_for(&mut pc, "the changed state", |e| match e {
        NodeEvent::PhoneToggles { device, toggles } if *device == phone_id && toggles.volume == 70 => {
            Some(())
        }
        _ => None,
    })
    .await;
    let toggles_sent = |dev: &TestDevice, peer| {
        dev.node
            .link_traffic(&peer)
            .iter()
            .find(|k| k.kind == "phone.toggles")
            .map_or(0, |k| k.sent + k.received)
    };
    // Up to four copies of the unchanged state, the change, and possibly the
    // phone's send of its current state as the new session starts, which can
    // land after the change on a slow runner (and still be in transit when
    // `wait_for` returns on the changed state).
    until("every phone.toggles sent reached the PC", || {
        toggles_sent(&pc, phone_id) == toggles_sent(&phone, pc_id)
    })
    .await;
    let sent = toggles_sent(&phone, pc_id);
    assert!(sent <= 6, "40 unchanged copies and one change went as {sent} messages");
    assert_eq!(toggles_sent(&pc, phone_id), sent, "what went out is what came in");
}

/// A paired phone and PC, connected over "Wi-Fi", where the PC most likely dialed (the lower
/// ID's dial is the one that stays) or the phone did.
async fn wifi_pair(pc_dials: bool) -> (TestDevice, TestDevice) {
    let (mut pc, mut phone) = loop {
        let phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &[]).await;
        let pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;
        if (pc.node.device_id() < phone.node.device_id()) == pc_dials {
            break (pc, phone);
        }
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    };
    pair_qr(&mut pc, &mut phone).await;
    // Two dials that crossed settle on one session.
    tokio::time::sleep(Duration::from_secs(1)).await;
    (pc, phone)
}

/// The number of the session on each side.
fn sessions(pc: &TestDevice, phone: &TestDevice) -> (Option<u64>, Option<u64>) {
    (pc.node.session_epoch(&phone.node.device_id()), phone.node.session_epoch(&pc.node.device_id()))
}

/// The path `dev` shows for its one paired device, `None` while it's offline.
fn shown_path(dev: &TestDevice) -> Option<nectarlink_core::ConnectionPath> {
    match dev.node.paired_devices().unwrap()[0].link {
        LinkState::Online { path, .. } => Some(path),
        _ => None,
    }
}

/// Plugs a cable in that's far slower than the "Wi-Fi".
async fn plug_in(pc: &TestDevice, phone: &TestDevice) -> SlowLink {
    let port = phone.node.usb_port().expect("phone bound its USB listener");
    let cable = SlowLink::to(SocketAddr::from(([127, 0, 0, 1], port))).await;
    with_timeout("connect USB tunnel", pc.node.connect_usb_tunnel(cable.addr, None)).await.unwrap();
    cable.set_delay(Duration::from_millis(30));
    cable
}

fn both_on_cable(pc: &TestDevice, phone: &TestDevice) -> bool {
    pc.node.link_on_cable(&phone.node.device_id()) == Some(true)
        && phone.node.link_on_cable(&pc.node.device_id()) == Some(true)
}

/// Waits until the session really runs over the cable on both sides, and has carried something.
async fn runs_over_the_cable(pc: &TestDevice, phone: &TestDevice) {
    let phone_id = phone.node.device_id();
    until("the session on the cable", || both_on_cable(pc, phone)).await;
    with_timeout("a ring over the cable", pc.node.ring(phone_id, true)).await.expect("ring works");
}

/// A cable plugged in under a session over Wi-Fi: its data moves onto the cable, on the same
/// session, whichever device dialed it. It said USB, and files went on over Wi-Fi until
/// somebody disconnected and connected again (#1868). Pulled again, it goes back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cable_plugged_in_and_pulled_moves_a_wifi_session_there_and_back() {
    use nectarlink_core::ConnectionPath;
    for pc_dials in [true, false] {
        let (pc, phone) = wifi_pair(pc_dials).await;
        let before = sessions(&pc, &phone);
        let cable = plug_in(&pc, &phone).await;
        runs_over_the_cable(&pc, &phone).await;
        assert_eq!(sessions(&pc, &phone), before, "onto the cable (the PC dials: {pc_dials})");

        cable.pulled.cancel();
        until("both on the network", || {
            shown_path(&pc) == Some(ConnectionPath::Lan) && shown_path(&phone) == Some(ConnectionPath::Lan)
        })
        .await;
        with_timeout("a ring over Wi-Fi", pc.node.ring(phone.node.device_id(), true))
            .await
            .expect("ring works");
        assert_eq!(sessions(&pc, &phone), before, "back to Wi-Fi (the PC dials: {pc_dials})");
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// A cable goes in, but the session stays on Wi-Fi, as with an older app on the other side: it
/// says USB only for the moment the cable has to take over, which the phone starts Elevated by,
/// and then Wi-Fi. It said USB for as long as the cable was in (#1876).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_that_stays_on_wifi_beside_a_cable_says_so() {
    use nectarlink_core::ConnectionPath;
    // Pinned: each keeps the session on the path it began on.
    let start =
        |name, kind, usb_port| start_usb_node(tempfile::tempdir().unwrap(), name, kind, usb_port, &[], true);
    let mut phone = start("Pixel", DeviceKind::Phone, Some(0)).await;
    let mut pc = start("Desktop", DeviceKind::Desktop, None).await;
    pair_qr(&mut pc, &mut phone).await;
    // Two dials that crossed settle on one session.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let before = sessions(&pc, &phone);
    let shows = |path: ConnectionPath| shown_path(&pc) == Some(path) && shown_path(&phone) == Some(path);
    assert!(shows(ConnectionPath::Lan));

    let cable = plug_in(&pc, &phone).await;
    until("the cable to be noticed", || shows(ConnectionPath::Usb)).await;
    until("what carries it", || shows(ConnectionPath::Lan)).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    assert_eq!(pc.node.link_on_cable(&phone_id), Some(false));
    assert_eq!(phone.node.link_on_cable(&pc_id), Some(false));
    // Past the next heartbeat.
    for _ in 0..160 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(shows(ConnectionPath::Lan), "and it stays with that");
    }
    let test = tokio::time::timeout(Duration::from_secs(30), pc.node.link_test(phone_id, false))
        .await
        .expect("a link test takes seconds")
        .expect("it runs");
    assert_eq!(test.path, ConnectionPath::Lan, "what it measured");

    cable.pulled.cancel();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(shows(ConnectionPath::Lan));
    assert_eq!(sessions(&pc, &phone), before);
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A session that began on the cable goes on over the network too once the cable is pulled.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_that_began_on_the_cable_goes_on_without_it() {
    use nectarlink_core::ConnectionPath;
    let (pc, phone) = wifi_pair(true).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let first = sessions(&pc, &phone);
    let cable = plug_in(&pc, &phone).await;
    pc.node.set_reconnect(phone_id, false).unwrap();
    until("disconnected", || sessions(&pc, &phone) == (None, None)).await;
    pc.node.set_reconnect(phone_id, true).unwrap();
    until("connected again", || {
        let now = sessions(&pc, &phone);
        now.0.is_some() && now.1.is_some()
    })
    .await;
    runs_over_the_cable(&pc, &phone).await;
    let before = sessions(&pc, &phone);
    assert_ne!(before, first);
    cable.pulled.cancel();
    until("both on the network", || {
        shown_path(&pc) == Some(ConnectionPath::Lan) && shown_path(&phone) == Some(ConnectionPath::Lan)
    })
    .await;
    with_timeout("a ring over Wi-Fi", phone.node.ring(pc_id, true)).await.expect("ring works");
    assert_eq!(sessions(&pc, &phone), before);
}

/// The cable is pulled while a file goes over it: the file arrives whole, on the same session.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_arrives_whole_when_the_cable_is_pulled_under_it() {
    for pc_dials in [true, false] {
        let (mut pc, phone) = wifi_pair(pc_dials).await;
        let before = sessions(&pc, &phone);
        let cable = plug_in(&pc, &phone).await;
        runs_over_the_cable(&pc, &phone).await;

        let contents = data(64 * 1024 * 1024, 7);
        let file = outgoing(phone.dir.path(), "video.mp4", &contents);
        let id = phone.node.send_files(pc.node.device_id(), vec![file]).await.unwrap();
        wait_transfer(&mut pc, &id, "a part of the file", |t| {
            assert!(!matches!(t.state, TransferState::Done { .. }), "too fast to pull the cable under it");
            (t.done > 1024 * 1024).then_some(())
        })
        .await;
        cable.pulled.cancel();
        let saved = wait_transfer(&mut pc, &id, "the whole file", saved).await;
        assert!(std::fs::read(&saved[0]).unwrap() == contents, "every byte of it");
        assert_eq!(sessions(&pc, &phone), before, "on the same session (the PC dials: {pc_dials})");
        phone.node.shutdown().await;
        pc.node.shutdown().await;
    }
}

/// The cable is pulled and put back at once, or a new one takes its place while the old one
/// is still up: the session stays the same, and is on the cable in the end.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cable_put_back_at_once_keeps_the_session() {
    for (pc_dials, gone_for) in [(true, Some(700)), (false, Some(700)), (true, None), (false, None)] {
        let (pc, phone) = wifi_pair(pc_dials).await;
        let before = sessions(&pc, &phone);
        let old = plug_in(&pc, &phone).await;
        runs_over_the_cable(&pc, &phone).await;
        if let Some(gone_for) = gone_for {
            old.pulled.cancel();
            tokio::time::sleep(Duration::from_millis(gone_for)).await;
        }
        let _new = plug_in(&pc, &phone).await;
        // Past the first move onto it.
        tokio::time::sleep(Duration::from_secs(1)).await;
        runs_over_the_cable(&pc, &phone).await;
        assert_eq!(sessions(&pc, &phone), before, "(the PC dials: {pc_dials}, gone for {gone_for:?} ms)");
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// A cable that answers too slowly for the first tries is used once it's quick enough, and not
/// only after it was pulled and put back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cable_that_is_slow_at_first_is_used_later() {
    let (pc, phone) = wifi_pair(true).await;
    let before = sessions(&pc, &phone);
    let cable = plug_in(&pc, &phone).await;
    // Once its check is through, there and back takes longer than any of the quick tries, for
    // longer than a path that was begun meanwhile is waited for.
    tokio::time::sleep(Duration::from_millis(150)).await;
    cable.set_delay(Duration::from_secs(8));
    tokio::time::sleep(Duration::from_secs(45)).await;
    assert!(!both_on_cable(&pc, &phone), "too slow for it");
    cable.set_delay(Duration::from_millis(30));
    let until = tokio::time::Instant::now() + Duration::from_secs(40);
    while !both_on_cable(&pc, &phone) {
        assert!(tokio::time::Instant::now() < until, "still not on the cable");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(sessions(&pc, &phone), before, "on the same session");
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// In and out again and again, faster than an address that doesn't answer is given up: the
/// session stays the same, and answers in the end. A second apart: what a new path needs is
/// handed out ahead of time, and must not always be on the cable that's just being pulled.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn many_replugs_keep_the_session() {
    use nectarlink_core::ConnectionPath;
    for pc_dials in [true, false] {
        let (pc, phone) = wifi_pair(pc_dials).await;
        let before = sessions(&pc, &phone);
        for round in 0..8 {
            let cable = plug_in(&pc, &phone).await;
            until("on the cable", || both_on_cable(&pc, &phone)).await;
            tokio::time::sleep(Duration::from_secs(1)).await;
            cable.pulled.cancel();
            until("both on the network", || {
                shown_path(&pc) == Some(ConnectionPath::Lan)
                    && shown_path(&phone) == Some(ConnectionPath::Lan)
            })
            .await;
            assert_eq!(sessions(&pc, &phone), before, "round {round} (the PC dials: {pc_dials})");
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        with_timeout("a ring", pc.node.ring(phone.node.device_id(), true)).await.expect("it answers");
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// The session was trying another address, where nobody is, as its cable was pulled, three
/// times. That's no path it could go on over, and the pulled one must not be given up for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_address_nobody_answers_at_does_not_hold_a_session_up() {
    use nectarlink_core::ConnectionPath;
    for pc_dials in [true, false] {
        let (pc, phone) = wifi_pair(pc_dials).await;
        let before = sessions(&pc, &phone);
        let mut nobody = Vec::new();
        for round in 0..3 {
            let cable = plug_in(&pc, &phone).await;
            until("on the cable", || both_on_cable(&pc, &phone)).await;
            nobody.push(std::net::UdpSocket::bind("127.0.0.1:0").unwrap());
            let there = nobody[round].local_addr().unwrap();
            pc.node.link_tries(&phone.node.device_id(), there).await;
            phone.node.link_tries(&pc.node.device_id(), there).await;
            let pulled = std::time::Instant::now();
            cable.pulled.cancel();
            until("both on the network", || {
                shown_path(&pc) == Some(ConnectionPath::Lan)
                    && shown_path(&phone) == Some(ConnectionPath::Lan)
            })
            .await;
            assert!(pulled.elapsed() < Duration::from_secs(1), "round {round} took {:?}", pulled.elapsed());
            assert_eq!(sessions(&pc, &phone), before, "round {round} (the PC dials: {pc_dials})");
        }
        with_timeout("a ring", pc.node.ring(phone.node.device_id(), true)).await.expect("it answers");
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// A session that ends and comes back while the cable has long been in goes onto it again,
/// at once and for good, wherever its first answer came from.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_that_comes_back_long_after_plugging_in_goes_onto_the_cable() {
    for pc_dials in [true, false] {
        let (pc, phone) = wifi_pair(pc_dials).await;
        let _cable = plug_in(&pc, &phone).await;
        runs_over_the_cable(&pc, &phone).await;
        // Past the tries that come with plugging it in.
        tokio::time::sleep(Duration::from_secs(8)).await;
        let phone_id = phone.node.device_id();
        pc.node.set_reconnect(phone_id, false).unwrap();
        until("disconnected", || sessions(&pc, &phone) == (None, None)).await;
        pc.node.set_reconnect(phone_id, true).unwrap();
        until("connected again", || {
            let now = sessions(&pc, &phone);
            now.0.is_some() && now.1.is_some()
        })
        .await;
        runs_over_the_cable(&pc, &phone).await;
        let settled = sessions(&pc, &phone);
        for _ in 0..200 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            assert_eq!(pc.node.link_on_cable(&phone_id), Some(true), "it stays there");
        }
        assert_eq!(sessions(&pc, &phone), settled);
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// A cable whose two ends don't notice at once that it's gone: nothing gets through any more,
/// and each end closes when told.
struct HalfCable {
    addr: SocketAddr,
    dead: Arc<std::sync::atomic::AtomicBool>,
    pc_end: tokio_util::sync::CancellationToken,
    phone_end: tokio_util::sync::CancellationToken,
}

impl HalfCable {
    async fn to(target: SocketAddr) -> HalfCable {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cable = HalfCable {
            addr: listener.local_addr().unwrap(),
            dead: Arc::default(),
            pc_end: Default::default(),
            phone_end: Default::default(),
        };
        let (dead, pc_end, phone_end) = (cable.dead.clone(), cable.pc_end.clone(), cable.phone_end.clone());
        tokio::spawn(async move {
            let (pc, _) = listener.accept().await.unwrap();
            let phone = tokio::net::TcpStream::connect(target).await.unwrap();
            let (pc, phone) = (Arc::new(pc), Arc::new(phone));
            for (from, to, end) in [(pc.clone(), phone.clone(), pc_end), (phone, pc, phone_end)] {
                let dead = dead.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 64 * 1024];
                    loop {
                        tokio::select! {
                            () = end.cancelled() => {
                                let _ = socket2::SockRef::from(&*from).shutdown(std::net::Shutdown::Both);
                                return;
                            }
                            ready = from.readable() => if ready.is_err() { return },
                        }
                        let Ok(n) = from.try_read(&mut buf) else { continue };
                        if n == 0 {
                            return;
                        }
                        if dead.load(std::sync::atomic::Ordering::Relaxed) {
                            continue;
                        }
                        let mut rest = &buf[..n];
                        while !rest.is_empty() && to.writable().await.is_ok() {
                            if let Ok(n) = to.try_write(rest) {
                                rest = &rest[n..];
                            }
                        }
                    }
                });
            }
        });
        cable
    }
}

/// USB only is turned on as the cable goes, so the other device hears of it only once it took
/// the session to the network: it ends there at once. It used to go on, and a whole file went.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_only_said_too_late_still_ends_the_session() {
    for pc_dials in [true, false] {
        let (pc, phone) = wifi_pair(pc_dials).await;
        let port = phone.node.usb_port().expect("phone bound its USB listener");
        let cable = HalfCable::to(SocketAddr::from(([127, 0, 0, 1], port))).await;
        with_timeout("connect USB tunnel", pc.node.connect_usb_tunnel(cable.addr, None)).await.unwrap();
        runs_over_the_cable(&pc, &phone).await;
        // The dialing side takes the session away, so it's the other that says it.
        let (only, other, end) =
            if pc_dials { (&phone, &pc, &cable.pc_end) } else { (&pc, &phone, &cable.phone_end) };
        cable.dead.store(true, std::sync::atomic::Ordering::Relaxed);
        only.node.set_usb_only(true);
        tokio::time::sleep(Duration::from_millis(50)).await;
        end.cancel();
        let file = outgoing(other.dir.path(), "video.mp4", &data(32 * 1024 * 1024, 3));
        other.node.send_files(only.node.device_id(), vec![file]).await.unwrap();
        let from = std::time::Instant::now();
        while sessions(&pc, &phone) != (None, None) {
            assert!(from.elapsed() < Duration::from_secs(3), "it goes on (the PC dials: {pc_dials})");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        for _ in 0..40 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(sessions(&pc, &phone), (None, None), "no session off the cable");
        }
        let got = only.node.latest_state().iter().fold(0, |most, e| match e {
            NodeEvent::Transfer(t) => most.max(t.done),
            _ => most,
        });
        println!("{got} bytes went in between (the PC dials: {pc_dials})");
        assert!(got < 32 * 1024 * 1024, "the whole file went");
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// Each time a cable goes in, the phone learns that its tunnel is good. The PC used to hang up
/// on its check as soon as it was up, often before the last of the greeting was out, and a
/// session the phone had dialed then stayed on Wi-Fi. One thread, as on a busy computer, where
/// that went wrong most.
#[tokio::test]
async fn the_phone_learns_each_time_that_its_cable_is_good() {
    use nectarlink_core::ConnectionPath;
    let (pc, phone) = wifi_pair(false).await;
    for _ in 0..12 {
        let cable = plug_in(&pc, &phone).await;
        until("the phone to know its cable", || shown_path(&phone) == Some(ConnectionPath::Usb)).await;
        cable.pulled.cancel();
        until("the phone without it", || shown_path(&phone) == Some(ConnectionPath::Lan)).await;
    }
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// USB only on the phone, connected by USB tethering, which the PC takes for another network
/// (a Mac can't tell): the session stays, as only the phone knows that this is a cable.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_only_over_tethering_stays_though_only_the_phone_can_tell() {
    for pc_dials in [true, false] {
        let (pc, phone) = wifi_pair(pc_dials).await;
        let before = sessions(&pc, &phone);
        phone.node.take_for_usb_network(pc.node.direct_addrs().await[0].port());
        phone.node.set_usb_only(true);
        // Past the next look at the path (every 7 s).
        for _ in 0..900 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            assert_eq!(sessions(&pc, &phone), before, "(the PC dials: {pc_dials})");
        }
        with_timeout("a ring", pc.node.ring(phone.node.device_id(), true)).await.expect("ring works");
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// USB only is turned on by the device that dialed, just as the cable goes, and only the other
/// one notices that: nothing comes over the network. The one that dialed used to open the way
/// there itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_only_opens_no_way_over_the_network_as_the_cable_goes() {
    for on_phone in [true, false] {
        let (pc, phone) = wifi_pair(!on_phone).await;
        let port = phone.node.usb_port().expect("phone bound its USB listener");
        let cable = HalfCable::to(SocketAddr::from(([127, 0, 0, 1], port))).await;
        with_timeout("connect USB tunnel", pc.node.connect_usb_tunnel(cable.addr, None)).await.unwrap();
        runs_over_the_cable(&pc, &phone).await;
        // The one that dialed looks for other ways again 5 s after it did.
        tokio::time::sleep(Duration::from_secs(2)).await;
        let (only, other, end) =
            if on_phone { (&phone, &pc, &cable.pc_end) } else { (&pc, &phone, &cable.phone_end) };
        let got = || only.node.link_packets(&other.node.device_id()).map(|(_, got)| got);
        cable.dead.store(true, std::sync::atomic::Ordering::Relaxed);
        only.node.set_usb_only(true);
        tokio::time::sleep(Duration::from_millis(50)).await;
        let before = got().expect("connected");
        end.cancel();
        let from = std::time::Instant::now();
        while from.elapsed() < Duration::from_secs(4) {
            // `None` once it noticed as well.
            assert!(
                got().is_none_or(|now| now == before),
                "the network carried something (on the phone: {on_phone})"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// USB only on, and a new tunnel takes the old one's place: the session goes over to it on
/// both sides, though one of them has only just begun to check it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_only_goes_from_one_cable_to_the_next() {
    for (pc_dials, on_phone) in [(true, true), (false, true), (true, false), (false, false)] {
        let (pc, phone) = wifi_pair(pc_dials).await;
        let _old = plug_in(&pc, &phone).await;
        runs_over_the_cable(&pc, &phone).await;
        (if on_phone { &phone } else { &pc }).node.set_usb_only(true);
        tokio::time::sleep(Duration::from_millis(500)).await;
        let before = sessions(&pc, &phone);
        let _new = plug_in(&pc, &phone).await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        let case = format!("(the PC dials: {pc_dials}, on the phone: {on_phone})");
        assert_eq!(sessions(&pc, &phone), before, "{case}");
        assert!(both_on_cable(&pc, &phone), "{case}");
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// How long until `dev` shows its device offline, watching that it never shows the network.
async fn goes_offline(dev: &TestDevice) -> Duration {
    let from = std::time::Instant::now();
    while let Some(path) = shown_path(dev) {
        assert_ne!(path, nectarlink_core::ConnectionPath::Lan, "{} went to the network", dev.name);
        assert!(from.elapsed() < Duration::from_secs(5), "{} still shows it connected", dev.name);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    from.elapsed()
}

/// With USB only on, on either side, a pulled cable ends the session at once, and it's never
/// taken to the network, nor is there a new one there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_only_ends_the_session_when_the_cable_is_pulled() {
    for (pc_dials, on_phone) in [(true, true), (false, true), (true, false), (false, false)] {
        let (pc, phone) = wifi_pair(pc_dials).await;
        let cable = plug_in(&pc, &phone).await;
        runs_over_the_cable(&pc, &phone).await;
        let only = if on_phone { &phone } else { &pc };
        only.node.set_usb_only(true);
        tokio::time::sleep(Duration::from_millis(300)).await;
        cable.pulled.cancel();
        let (here, there) = if on_phone { (&phone, &pc) } else { (&pc, &phone) };
        let (here_in, there_in) = tokio::join!(goes_offline(here), goes_offline(there));
        assert!(here_in < Duration::from_secs(1), "the side with the switch took {here_in:?}");
        assert!(there_in < Duration::from_secs(3), "the other took {there_in:?}");
        for _ in 0..60 {
            assert_eq!((shown_path(&pc), shown_path(&phone)), (None, None), "no session off the cable");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// Without a network a pulled cable ends the session at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_network_a_pulled_cable_ends_the_session_at_once() {
    for pc_dials in [true, false] {
        let (pc, phone) = wifi_pair(pc_dials).await;
        let cable = plug_in(&pc, &phone).await;
        runs_over_the_cable(&pc, &phone).await;
        phone.node.set_local_network(false);
        pc.node.set_local_network(false);
        cable.pulled.cancel();
        let (pc_in, phone_in) = tokio::join!(goes_offline(&pc), goes_offline(&phone));
        assert!(phone_in < Duration::from_secs(1), "the phone took {phone_in:?}");
        assert!(pc_in < Duration::from_secs(1), "the PC took {pc_in:?}");
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}

/// The phone is gone from the network too when its cable is pulled, which the PC can't know:
/// it tries for two seconds, never shows the network meanwhile, and gives up.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_thats_gone_with_its_cable_goes_offline_within_two_seconds() {
    // A runtime of its own, which takes its sockets along without a word.
    let elsewhere =
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let mut phone =
        elsewhere.spawn(start_usb_device("Pixel", DeviceKind::Phone, Some(0), &[])).await.unwrap();
    let mut pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let _cable = plug_in(&pc, &phone).await;
    runs_over_the_cable(&pc, &phone).await;
    elsewhere.shutdown_background();
    let took = goes_offline(&pc).await;
    assert!(took < Duration::from_millis(2500), "it took {took:?}");
    pc.node.shutdown().await;
}

/// A cable in, but the session goes over Wi-Fi: turning USB only on moves it to the
/// cable, and it stays there although the two could reach each other faster directly.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_only_moves_a_wifi_session_to_the_cable_and_keeps_it_there() {
    wifi_session_moves_to_the_cable(true).await;
}

/// The same on a busy phone: the greeting's copy through the cable is there before the one
/// over Wi-Fi is ignored, each time. It used to be ignored with it, and the PC sent the
/// next one after a second, then two, four and eight.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_only_on_a_busy_phone_does_not_lose_the_greeting_through_the_cable() {
    let mut phone = start_busy_usb_phone(Duration::from_millis(40)).await;
    let mut pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    usb_tunnel_from_adb(&pc, &phone).await;
    phone.node.set_usb_only(true);
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    // The phone dials too, after 6 s: the PC's first dial has to do.
    tokio::time::timeout(Duration::from_secs(5), async {
        while phone.node.session_epoch(&pc_id).is_none() || pc.node.session_epoch(&phone_id).is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("a session through the cable");
}

/// The PC has no word of the phone's switch but the reason its session closed with. Wi-Fi
/// is much faster than this cable: moving there, as it used to, got the session closed at
/// the phone's next look at the path, and again after each reconnect.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_only_on_the_phone_alone_keeps_the_pc_on_a_cable_slower_than_wifi() {
    let mut phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &[]).await;
    let mut pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let port = phone.node.usb_port().expect("phone bound its USB listener");
    let cable = SlowLink::to(SocketAddr::from(([127, 0, 0, 1], port))).await;
    let nonce = usb_nonce();
    phone.node.allow_usb_pairing(&pc_id.to_string(), &nonce);
    with_timeout("connect USB tunnel", pc.node.connect_usb_tunnel(cable.addr, Some(&nonce))).await.unwrap();
    cable.set_delay(Duration::from_millis(30));

    phone.node.set_usb_only(true);
    // The one there is, moved onto the cable by then, or a new one.
    until("a session", || {
        pc.node.session_epoch(&phone_id).is_some() && phone.node.session_epoch(&pc_id).is_some()
    })
    .await;
    // Both may have dialled: where the two cross, one side's session is replaced just after.
    let both = || (pc.node.session_epoch(&phone_id), phone.node.session_epoch(&pc_id));
    let mut now = both();
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let before = std::mem::replace(&mut now, both());
        if before == now {
            break;
        }
    }
    let settled = now.0;
    // Past the phone's next look at the path (every 7 s).
    tokio::time::sleep(Duration::from_secs(9)).await;
    assert_eq!(pc.node.session_epoch(&phone_id), settled, "still the same session");
}

/// The same with the switch on the phone only, as it usually is.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn usb_only_on_the_phone_alone_moves_a_wifi_session_to_the_cable() {
    wifi_session_moves_to_the_cable(false).await;
}

async fn wifi_session_moves_to_the_cable(on_both: bool) {
    let mut phone = start_usb_device("Pixel", DeviceKind::Phone, Some(0), &[]).await;
    let mut pc = start_usb_device("Desktop", DeviceKind::Desktop, None, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    usb_tunnel_from_adb(&pc, &phone).await;

    phone.node.set_usb_only(true);
    if on_both {
        pc.node.set_usb_only(true);
    }
    // The session moves over as it is, or a new one takes its place.
    let on_cable = |dev: &TestDevice| {
        let devices = dev.node.paired_devices().unwrap();
        matches!(devices[0].link, LinkState::Online { path: nectarlink_core::ConnectionPath::Usb, .. })
    };
    until("a session through the cable", || on_cable(&pc) && on_cable(&phone)).await;
    // Past the next look at the path (every 7 s), which would close one off the cable.
    let phone_id = phone.node.device_id();
    let settled = pc.node.session_epoch(&phone_id);
    tokio::time::sleep(Duration::from_secs(9)).await;
    assert!(on_cable(&pc) && on_cable(&phone));
    assert_eq!(pc.node.session_epoch(&phone_id), settled, "still the same session");
    with_timeout("a ring over the cable", pc.node.ring(phone_id, true)).await.expect("ring works");
}

/// How long the tests below watch a link: a link that doesn't rest carries a keep-alive and
/// its answer about four times in it.
const QUIET_FOR: Duration = Duration::from_secs(20);

/// The packets `node` sent and got meanwhile.
async fn packets_in(node: &Node, peer: &DeviceId, time: Duration) -> u64 {
    let count = || node.link_packets(peer).map(|(sent, received)| sent + received).expect("connected");
    let before = count();
    tokio::time::sleep(time).await;
    count() - before
}

/// With the phone's screen off, a link nothing runs over goes quiet on both ends, and stays
/// the same connection (#1729). A message still arrives at once, and the screen coming on
/// ends it.
#[tokio::test(flavor = "multi_thread")]
async fn an_idle_link_rests_while_the_phones_screen_is_off() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let session = pc.node.session_epoch(&phone_id).expect("connected");

    phone.node.set_screen_interactive(false);
    eventually("both ends rest", || pc.node.link_rests(&phone_id) && phone.node.link_rests(&pc_id)).await;
    // The keep-alives already due when it began to rest.
    tokio::time::sleep(Duration::from_secs(6)).await;
    let packets = packets_in(&phone.node, &pc_id, QUIET_FOR).await;
    assert!(packets <= 3, "{packets} packets in {QUIET_FOR:?} of rest");

    let asked = std::time::Instant::now();
    with_timeout("ring", pc.node.ring(phone_id, true)).await.expect("a resting link carries messages");
    assert!(asked.elapsed() < Duration::from_secs(2), "it took {:?}", asked.elapsed());
    assert_eq!(pc.node.session_epoch(&phone_id), Some(session), "on the same connection");

    phone.node.set_screen_interactive(true);
    let on = std::time::Instant::now();
    eventually("both ends are lively again", || {
        !pc.node.link_rests(&phone_id) && !phone.node.link_rests(&pc_id)
    })
    .await;
    assert!(on.elapsed() < Duration::from_secs(2), "it took {:?}", on.elapsed());
    // Keep-alives go every 5 s again.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let packets = packets_in(&phone.node, &pc_id, QUIET_FOR).await;
    assert!(packets >= 6, "only {packets} packets in {QUIET_FOR:?} with the screen on");
    assert_eq!(pc.node.session_epoch(&phone_id), Some(session), "still the same connection");
}

/// Sends the format of a mirrored screen and nothing after it: a picture that stands still.
async fn show_still_screen(stream: &Arc<nectarlink_core::MirrorStream>) {
    let config = nectarlink_core::MirrorConfig {
        codec: "h264".into(),
        width: 1080,
        height: 2400,
        session: nectarlink_core::MIRROR_SCREEN,
        display: None,
    };
    let sender = stream.clone();
    let sent = tokio::task::spawn_blocking(move || {
        sender.send(nectarlink_core::PacketKind::Config, 0, config.to_cbor())
    });
    assert_eq!(sent.await.unwrap(), nectarlink_core::MirrorSend::Queued);
}

/// A screen being shown keeps the phone's end lively, also while its picture stands still.
/// One that was only asked for doesn't: its stream may never open.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_doesnt_rest_while_the_phones_screen_is_shown() {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[nectarlink_core::MIRROR_VIEW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_CAPTURE]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let screen = nectarlink_core::MirrorStart {
        max_size: 1280,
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
    with_timeout("start", pc.node.mirror_start(phone_id, screen)).await.unwrap();
    phone.node.set_screen_interactive(false);
    eventually("the phone's end rests while no stream is open", || phone.node.link_rests(&pc_id)).await;

    let stream = Arc::new(with_timeout("open", phone.node.mirror_open(pc_id)).await.unwrap());
    show_still_screen(&stream).await;
    eventually("the phone's end is lively", || !phone.node.link_rests(&pc_id)).await;
    // Past two looks, 7 s apart.
    tokio::time::sleep(Duration::from_secs(16)).await;
    assert!(!phone.node.link_rests(&pc_id), "the phone's screen is still shown");

    // Its user ends it there, as from the notification.
    stream.close();
    phone.node.mirror_stop(pc_id, nectarlink_core::MIRROR_SCREEN).await;
    eventually("the phone's end rests", || phone.node.link_rests(&pc_id)).await;
}

/// The PC's end rests again once the stream of its webcam ends, also when screen sharing was
/// turned off for the phone while it ran and the phone never said it stopped.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_rests_after_a_webcam_view_that_outlived_screen_sharing() {
    use nectarlink_core::{MIRROR_CAMERA, MIRROR_CAPTURE, PC_CAMERA_TOGGLE, PC_MIRROR_TOGGLE};
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[MIRROR_CAPTURE, MIRROR_CAMERA]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::MIRROR_VIEW]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, true).unwrap();
    pc.node.set_device_toggle(phone_id, PC_CAMERA_TOGGLE, true).unwrap();
    let webcam = nectarlink_core::MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: nectarlink_core::MIRROR_SCREEN,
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
        camera: true,
        monitor: None,
        continue_open: false,
        run: None,
    };
    with_timeout("view the webcam", phone.node.mirror_start(pc_id, webcam)).await.unwrap();
    let stream = Arc::new(with_timeout("open", pc.node.mirror_open(phone_id)).await.unwrap());
    show_still_screen(&stream).await;
    pc.node.set_device_toggle(phone_id, PC_MIRROR_TOGGLE, false).unwrap();
    phone.node.set_screen_interactive(false);
    // Past two looks, 7 s apart.
    tokio::time::sleep(Duration::from_secs(16)).await;
    assert!(!pc.node.link_rests(&phone_id), "the webcam is still shown");

    stream.close();
    eventually("the PC's end rests", || pc.node.link_rests(&phone_id)).await;
}

/// A PC where something waits for the phone to disconnect keeps its own side lively, whatever
/// the phone does, and misses a phone that's gone as soon as ever. It counts at once, and
/// only for the phones it's about.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_waits_for_the_phone_to_disconnect_keeps_its_side_lively() {
    // The phone runs on a runtime of its own: shutting that down stops all of it at once,
    // with nothing sent.
    let phone_runtime =
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = phone_runtime.handle().spawn(device("Pixel", DeviceKind::Phone)).await.unwrap();
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let link = pc.node.pairing_start_qr().await.unwrap().to_uri();
    let node = phone.node.clone();
    let joined = phone_runtime.handle().spawn(async move { node.pairing_join(&link).await.map(|_| ()) });
    with_timeout("join", joined).await.unwrap().expect("pairing succeeds");
    wait_online(&mut phone, pc_id).await;
    wait_online(&mut pc, phone_id).await;
    let session = pc.node.session_epoch(&phone_id).expect("connected");

    let node = phone.node.clone();
    phone_runtime.handle().spawn(async move { node.set_screen_interactive(false) }).await.unwrap();
    // It waits for another phone: this one's link rests.
    pc.node.set_waits_for_disconnect(false, [DeviceId([7; 32])]);
    eventually("both ends rest", || pc.node.link_rests(&phone_id) && phone.node.link_rests(&pc_id)).await;

    // Now for this one too, while its link rests.
    pc.node.set_waits_for_disconnect(false, [DeviceId([7; 32]), phone_id]);
    until("the PC's side is lively", || !pc.node.link_rests(&phone_id)).await;
    let packets = packets_in(&pc.node, &phone_id, QUIET_FOR).await;
    assert!(packets >= 6, "only {packets} packets in {QUIET_FOR:?}");
    assert!(!pc.node.link_rests(&phone_id), "and stays so");
    assert!(phone.node.link_rests(&pc_id), "the phone's side rests all the same");
    assert_eq!(pc.node.session_epoch(&phone_id), Some(session), "on the same connection");

    // The phone is gone without a word: found by one silent look and an unanswered ping.
    let gone = tokio::time::Instant::now();
    phone_runtime.shutdown_background();
    while pc.node.session_epoch(&phone_id).is_some() {
        assert!(gone.elapsed() < Duration::from_secs(20), "the PC still shows it online");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    pc.node.shutdown().await;
}

/// While the PC shows a phone's notifications for it ("Quiet while you use the PC"), they
/// make no sound on the phone, so the phone's side stays lively to notice if the PC is gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_the_pc_keeps_quiet_doesnt_rest_its_side() {
    use nectarlink_core::{PhoneToggleValue, toggle_ids};
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[nectarlink_core::TOGGLES_READ]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_screen_interactive(false);
    eventually("the phone's end rests", || phone.node.link_rests(&pc_id)).await;

    let set = async |on| {
        let set =
            pc.node.set_phone_toggle(phone_id, toggle_ids::PC_ACTIVE.into(), PhoneToggleValue::Bool(on));
        with_timeout("pc_active", set).await.expect("the phone takes it");
    };
    set(true).await;
    until("the phone's end is lively", || !phone.node.link_rests(&pc_id)).await;
    set(false).await;
    eventually("the phone's end rests again", || phone.node.link_rests(&pc_id)).await;
}

/// Another address of the device at `target`, 40 ms slower there and back than its own, and the
/// one that device sees instead of the other's.
async fn slower_address(target: SocketAddr) -> (SocketAddr, SocketAddr) {
    use tokio::net::UdpSocket;
    let front = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let back = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let addrs = (front.local_addr().unwrap(), back.local_addr().unwrap());
    let asker: Arc<Mutex<Option<SocketAddr>>> = Arc::default();
    for inwards in [true, false] {
        let (from, to) = if inwards { (front.clone(), back.clone()) } else { (back.clone(), front.clone()) };
        let asker = asker.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                // Windows reports here that an earlier packet wasn't taken.
                let Ok((n, sender)) = from.recv_from(&mut buf).await else { continue };
                if inwards {
                    *asker.lock().unwrap() = Some(sender);
                }
                let there = if inwards { Some(target) } else { *asker.lock().unwrap() };
                let Some(there) = there else { continue };
                let (to, packet) = (to.clone(), buf[..n].to_vec());
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    let _ = to.send_to(&packet, there).await;
                });
            }
        });
    }
    addrs
}

/// A session that runs over the other device's public address goes to the hotspot's own,
/// whichever of the two dialed it, and stays there though the other is faster (#1919). One over
/// a network the two share stays where it is: it was left for USB tethering, whose cable can be
/// pulled. It's the same session all along.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn on_a_hotspot_only_a_session_over_a_public_address_moves() {
    for pc_dials in [true, false] {
        let case = format!("(the PC dials: {pc_dials})");
        let (pc, phone) = wifi_pair(pc_dials).await;
        let before = sessions(&pc, &phone);
        let (dialer, other) = if pc_dials { (&pc, &phone) } else { (&phone, &pc) };
        let (dialer_id, other_id) = (dialer.node.device_id(), other.node.device_id());
        let at = || dialer.node.link_addr(&other_id);
        let own = other.node.direct_addrs().await[0];
        let (hotspot, seen_from) = slower_address(own).await;
        other.node.name_addr(hotspot).await;
        // Time for iroh to try it.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(at().map(|a| a.port()), Some(own.port()), "{case}");

        // Over a hotspot as well as over the network they share.
        dialer.node.take_for_hotspot(hotspot.port());
        dialer.node.network_changed().await;
        for _ in 0..80 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(at().map(|a| a.port()), Some(own.port()), "it stays {case}");
        }

        // The address in use is a public one. The device that didn't dial waits before an
        // unlock, but only once it has reason to take the other for one on a hotspot.
        let waits = async || {
            let from = std::time::Instant::now();
            other.node.wait_for_hotspot(&dialer_id).await;
            from.elapsed()
        };
        let dialer_port = other.node.link_addr(&dialer_id).expect("connected").port();
        other.node.take_for_public(dialer_port);
        let waited = waits().await;
        assert!(waited < Duration::from_secs(1), "{waited:?} for nothing {case}");
        other.node.take_for_hotspot(seen_from.port());
        other.node.record_lan_sighting(dialer_id, vec![seen_from]);
        let waited = waits().await;
        assert!(waited > Duration::from_millis(1900), "only {waited:?} {case}");

        dialer.node.take_for_public(own.port());
        dialer.node.network_changed().await;
        until("the hotspot's own address", || at() == Some(hotspot)).await;
        until("the same on the other device", || other.node.link_addr(&dialer_id) == Some(seen_from)).await;
        let waited = waits().await;
        assert!(waited < Duration::from_secs(1), "{waited:?} though it's there {case}");
        for _ in 0..60 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(at(), Some(hotspot), "it stays {case}");
        }
        assert_eq!(sessions(&pc, &phone), before, "{case}");
        with_timeout("a ring", pc.node.ring(phone.node.device_id(), true)).await.expect("it answers");
        pc.node.shutdown().await;
        phone.node.shutdown().await;
    }
}
