// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn update_hints_reach_peers_now_and_on_connect() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    // Heard before the phone connects: it gets it once they're connected.
    pc.node.announce_update("stable".into(), "0.1.5".into()).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let hint = |e: &NodeEvent| match e {
        NodeEvent::UpdateHint { device, channel, version } if *device == pc_id => {
            Some((channel.clone(), version.clone()))
        }
        _ => None,
    };
    assert_eq!(wait_for(&mut phone, "stored hint", hint).await, ("stable".to_owned(), "0.1.5".to_owned()));

    // Heard while connected: sent right away. A malformed one isn't sent.
    pc.node.announce_update("beta".into(), "0.1.6".into()).await;
    pc.node.announce_update("nightly".into(), "0.1.6-nightly.3".into()).await;
    assert_eq!(
        wait_for(&mut phone, "live hint", hint).await,
        ("nightly".to_owned(), "0.1.6-nightly.3".to_owned())
    );

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Reads `dev`'s events until `peer` is online and `expected` kinds of what
/// `peer` sends on connect have arrived, failing if any arrived first.
async fn sent_on_connect_after_online(
    dev: &mut TestDevice,
    peer: nectarlink_core::DeviceId,
    expected: usize,
    sent_on_connect: impl Fn(&NodeEvent) -> Option<&'static str>,
) {
    let name = dev.name;
    let mut online = false;
    let mut seen = std::collections::BTreeSet::new();
    with_timeout("state sent on connect", async {
        while !online || seen.len() < expected {
            match dev.events.recv().await {
                Ok(NodeEvent::LinkChanged { device, link: LinkState::Online { .. } }) if device == peer => {
                    online = true;
                }
                Ok(event) => {
                    if let Some(what) = sent_on_connect(&event) {
                        assert!(online, "{name}: {what} came before the peer was online");
                        seen.insert(what);
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(e) => panic!("{name}: event stream ended: {e}"),
            }
        }
    })
    .await;
}

/// What a device sends as soon as it's connected is announced after the
/// peer is online, on both sides and on every reconnect. The side that
/// registers the session second used to handle it while still registering,
/// so an app waiting for "online" first missed it.
#[tokio::test(flavor = "multi_thread")]
async fn state_sent_on_connect_comes_after_the_peer_is_online() {
    use nectarlink_core::{PC_WAKE, PcWakeInfo, PhoneToggles, TOGGLES_READ, TOGGLES_SHOW, ringer_modes};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[PC_WAKE, TOGGLES_SHOW]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[TOGGLES_READ]).await;
    pc.node.set_wake_info(PcWakeInfo { macs: vec!["00:00:5E:00:53:01".into()], broadcasts: vec![] }).await;
    pc.node.announce_update("stable".into(), "0.1.5".into()).await;
    let toggles = PhoneToggles {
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
    };
    phone.node.toggles_changed(toggles).await.unwrap();

    let uri = pc.node.pairing_start_qr().await.unwrap();
    with_timeout("join", phone.node.pairing_join(&uri.to_uri())).await.expect("pairing succeeds");
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    for round in 0..4 {
        if round > 0 {
            phone.node.set_reconnect(pc_id, false).unwrap();
            for (dev, peer) in [(&mut phone, pc_id), (&mut pc, phone_id)] {
                wait_for(dev, "peer offline", |e| match e {
                    NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == peer => {
                        Some(())
                    }
                    _ => None,
                })
                .await;
            }
            phone.node.set_reconnect(pc_id, true).unwrap();
        }
        sent_on_connect_after_online(&mut phone, pc_id, 2, |e| match e {
            NodeEvent::WakeInfoChanged { device, .. } if *device == pc_id => Some("wake info"),
            NodeEvent::UpdateHint { device, .. } if *device == pc_id => Some("update hint"),
            _ => None,
        })
        .await;
        sent_on_connect_after_online(&mut pc, phone_id, 1, |e| match e {
            NodeEvent::PhoneToggles { device, .. } if *device == phone_id => Some("toggles"),
            _ => None,
        })
        .await;
    }
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn local_stop_clears_the_initiators_ring_state() {
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut tablet = device("Tablet", DeviceKind::Phone).await;
    pair_qr(&mut phone, &mut pc).await;
    pair_qr(&mut phone, &mut tablet).await;

    for target in [&pc, &tablet] {
        let target_id = target.node.device_id();
        phone.node.ring(target_id, true).await.unwrap();
        wait_for(&mut phone, "remote ring started", |event| match event {
            NodeEvent::RemoteRing { device, on: true } if *device == target_id => Some(()),
            _ => None,
        })
        .await;

        target.node.stop_ringing().await;
        wait_for(&mut phone, "remote ring stopped", |event| match event {
            NodeEvent::RemoteRing { device, on: false } if *device == target_id => Some(()),
            _ => None,
        })
        .await;
        assert_eq!(*target.platform.rings.lock().unwrap(), [true, false]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ring_and_battery_flow_between_devices() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    with_timeout("ring", pc.node.ring(phone_id, true)).await.expect("ring succeeds");
    with_timeout("stop ring", pc.node.ring(phone_id, false)).await.expect("stop succeeds");
    assert_eq!(*phone.platform.rings.lock().unwrap(), vec![true, false]);

    let battery = Battery {
        level: 82,
        charging: true,
        plugged: Some("usb".into()),
        full_in: Some(28),
        cell_bars: Some(4),
        cell_type: Some("5G".into()),
        wifi_bars: Some(3),
        unplug_at: None,
        plug_in_at: None,
        saver: false,
    };
    phone.node.update_battery(battery.clone()).await;
    let received = wait_for(&mut pc, "battery", |e| match e {
        NodeEvent::Battery { device, battery } if *device == phone_id => Some(battery.clone()),
        _ => None,
    })
    .await;
    assert_eq!(received, battery);

    let mut renamed = info("Pixel 9 Pro", DeviceKind::Phone);
    renamed.accent = Some(0xFF65558F);
    renamed.screen = Some(nectarlink_core::ScreenShape {
        v: 1,
        aspect: 0.45,
        corners: Some(nectarlink_core::ScreenCorners { tl: 0.088, tr: 0.088, br: 0.088, bl: 0.088 }),
        cutouts: vec![nectarlink_core::ScreenRect { x: 0.46, y: 0.018, w: 0.08, h: 0.036 }],
        cutout_path: None,
    });
    phone.node.update_device_info(renamed.clone()).await;
    let info = wait_for(&mut pc, "rename", |e| match e {
        NodeEvent::PeerInfoChanged { device, info } if *device == phone_id && info.name == "Pixel 9 Pro" => {
            Some(info.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(info, renamed);
    let stored = &pc.node.paired_devices().unwrap()[0].info;
    assert_eq!(stored.name, "Pixel 9 Pro", "rename is persisted");
    assert_eq!(stored.screen, renamed.screen, "screen geometry is persisted");
    let _ = pc_id;
}

#[tokio::test(flavor = "multi_thread")]
async fn material_you_accent_syncs_updates_live_and_persists_offline() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;

    // Set initial Material You seed on the phone before pairing.
    phone.node.update_accent(Some(0xFF8A_5100)).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let paired = pc.node.paired_devices().unwrap();
    assert_eq!(paired.len(), 1);
    assert_eq!(paired[0].info.accent, Some(0xFF8A_5100));

    // Live wallpaper change on the phone sends HelloUpdate via update_accent.
    phone.node.update_accent(Some(0xFF00_FF00)).await;
    let info1 = wait_for(&mut pc, "accent updated to green", |e| match e {
        NodeEvent::PeerInfoChanged { device, info }
            if *device == phone_id && info.accent == Some(0xFF00_FF00) =>
        {
            Some(info.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(info1.accent, Some(0xFF00_FF00));
    assert_eq!(pc.node.paired_devices().unwrap()[0].info.accent, Some(0xFF00_FF00));

    // When the phone later updates DeviceInfo with accent = None (e.g. name change),
    // the PC preserves the phone's last stored seed in SQLite and in PeerInfoChanged.
    let mut renamed = info("Pixel Pro", DeviceKind::Phone);
    renamed.accent = None;
    phone.node.update_device_info(renamed).await;
    let info2 = wait_for(&mut pc, "renamed with preserved accent", |e| match e {
        NodeEvent::PeerInfoChanged { device, info } if *device == phone_id && info.name == "Pixel Pro" => {
            Some(info.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(info2.accent, Some(0xFF00_FF00));
    assert_eq!(pc.node.paired_devices().unwrap()[0].info.accent, Some(0xFF00_FF00));
}

#[tokio::test(flavor = "multi_thread")]
async fn battery_signal_strength_and_peer_diagnostics_flow() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (_pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // 1. Signal strength fields in Battery flow intact and clamp/sanitize on the wire.
    let signal_battery = Battery {
        level: 64,
        charging: false,
        plugged: None,
        full_in: None,
        cell_bars: Some(4),
        cell_type: Some("5G".into()),
        wifi_bars: Some(3),
        unplug_at: None,
        plug_in_at: None,
        saver: false,
    };
    phone.node.update_battery(signal_battery.clone()).await;
    let received = wait_for(&mut pc, "battery with signal", |e| match e {
        NodeEvent::Battery { device, battery } if *device == phone_id => Some(battery.clone()),
        _ => None,
    })
    .await;
    assert_eq!(received, signal_battery);

    // 2. PeerDiagnostics starts empty when mDNS is disabled in test harness, and records
    //    LAN sightings and dial failures accurately.
    let initial = pc.node.peer_diagnostics(&phone_id);
    assert_eq!(initial.mdns_seen_ago_secs, None);
    assert!(initial.mdns_addrs.is_empty());
    assert_eq!(initial.dial_failures, 0);

    let lan_addr: SocketAddr = "192.168.1.55:4242".parse().unwrap();
    pc.node.record_lan_sighting(phone_id, vec![lan_addr]);
    pc.node.record_dial_failure(phone_id);
    pc.node.record_dial_failure(phone_id);

    let diag = pc.node.peer_diagnostics(&phone_id);
    assert!(diag.mdns_seen_ago_secs.is_some_and(|s| s < 5));
    assert_eq!(diag.mdns_addrs, vec![lan_addr]);
    assert_eq!(diag.dial_failures, 2);
    assert!(!diag.declined_by_peer);

    // 3. Unpairing clears LAN sighting and dial failure diagnostics for the peer.
    with_timeout("unpair", pc.node.unpair(phone_id)).await.unwrap();
    let cleared = pc.node.peer_diagnostics(&phone_id);
    assert_eq!(cleared.mdns_seen_ago_secs, None);
    assert!(cleared.mdns_addrs.is_empty());
    assert_eq!(cleared.dial_failures, 0);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn report_parts_come_at_once_and_logs_only_when_shared() {
    use nectarlink_core::PeerLog;
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // Facts, checks and the rest come straight back, with no one asked.
    let part = with_timeout("facts", pc.node.diag_ask(phone_id, false, true)).await.unwrap();
    assert_eq!(part.log, PeerLog::NotAsked);
    assert_eq!(part.part.facts.app_version, "0.1.6");
    assert_eq!(part.part.facts.hardware, ["Google Pixel 9"]);
    assert_eq!(part.part.checks, [("battery_unrestricted".to_owned(), "off".to_owned())]);
    assert!(part.part.log.is_empty());
    assert!(!phone.node.diag_log_waiting(&pc_id));

    // Asking for the log asks the phone's user; nothing comes until they answer.
    let part = with_timeout("ask for the log", pc.node.diag_ask(phone_id, true, true)).await.unwrap();
    assert_eq!(part.log, PeerLog::Asking);
    wait_for(&mut phone, "the phone is asked", |e| match e {
        NodeEvent::DiagLogAsked { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    assert!(phone.node.diag_log_waiting(&pc_id));

    // Asking again straight away doesn't ask the user a second time.
    let again = with_timeout("ask again", pc.node.diag_ask(phone_id, true, true)).await.unwrap();
    assert_eq!(again.log, PeerLog::Busy);

    // Not sharing sends no lines.
    with_timeout("decline", phone.node.diag_log_answer(pc_id, false)).await.unwrap();
    let lines = wait_for(&mut pc, "the answer", |e| match e {
        NodeEvent::DiagLog { device, nonce, lines } if *device == phone_id && *nonce == part.nonce => {
            Some(lines.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(lines, None);
    assert!(!phone.node.diag_log_waiting(&pc_id));

    // An answer with no request behind it does nothing.
    with_timeout("unasked", phone.node.diag_log_answer(pc_id, true)).await.unwrap();
}

/// Only PCs that can render a quiet ring receive it, including on connect.
#[tokio::test(flavor = "multi_thread")]
async fn a_silenced_ring_reaches_capable_pcs_and_one_that_connects_later() {
    use nectarlink_core::{CallCommand, CallState};
    let caps = [nectarlink_core::CALLS_SHOW, nectarlink_core::CALLS_SILENCED];
    let mut desk = device_with("Desktop", DeviceKind::Desktop, &caps).await;
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, &caps).await;
    let mut legacy = device_with("Older PC", DeviceKind::Desktop, &[nectarlink_core::CALLS_SHOW]).await;
    let mut phone = device_with(
        "Galaxy",
        DeviceKind::Phone,
        &[nectarlink_core::CALLS_STATE, nectarlink_core::CALLS_CONTROL],
    )
    .await;
    pair_qr(&mut desk, &mut phone).await;
    pair_qr(&mut legacy, &mut phone).await;
    let phone_id = phone.node.device_id();
    let ringing = CallState {
        id: "c1".into(),
        state: "ringing".into(),
        incoming: true,
        number: Some("+15550100".into()),
        name: None,
        photo: None,
        missed: false,
        since: None,
        controls: None,
        app: None,
        quiet: Some(false),
        silenced: false,
    };
    fn call_of(phone: nectarlink_core::DeviceId) -> impl FnMut(&NodeEvent) -> Option<CallState> {
        move |e| match e {
            NodeEvent::Call { device, call } if *device == phone => Some(call.clone()),
            _ => None,
        }
    }
    phone.node.call_changed(ringing.clone()).await.unwrap();
    assert!(!wait_for(&mut desk, "ringing", call_of(phone_id)).await.silenced);
    assert!(!wait_for(&mut legacy, "ringing", call_of(phone_id)).await.silenced);

    // The PC's Silence reaches the phone; the phone says its ringer stopped.
    with_timeout("silence", desk.node.call_command(phone_id, "c1".into(), CallCommand::Silence))
        .await
        .unwrap();
    assert_eq!(*phone.platform.calls.lock().unwrap(), [("c1".to_owned(), CallCommand::Silence)]);
    let silenced = CallState { silenced: true, ..ringing.clone() };
    phone.node.call_changed(silenced.clone()).await.unwrap();
    // (The ringing call sent as the session started may arrive in between.)
    let seen = wait_for(&mut desk, "silenced", |e| call_of(phone_id)(e).filter(|c| c.silenced)).await;
    assert_eq!(seen, silenced, "still ringing for the caller, with the ring silenced");

    // A PC that connects now hears the call silenced, and can still answer it.
    pair_qr(&mut laptop, &mut phone).await;
    let seen = wait_for(&mut laptop, "the silenced call", call_of(phone_id)).await;
    assert!(seen.silenced && seen.state == "ringing");
    with_timeout("answer", laptop.node.call_command(phone_id, "c1".into(), CallCommand::Answer))
        .await
        .unwrap();
    // Use the next ordered state as a barrier instead of waiting for a timeout.
    phone.node.call_changed(CallState { state: "active".into(), ..ringing }).await.unwrap();
    wait_for(&mut legacy, "active without another ring", |e| {
        let call = call_of(phone_id)(e)?;
        assert!(!call.silenced);
        (call.state == "active").then_some(())
    })
    .await;
}

/// Measured first, so the pace (`session/intake.rs`) has room: a phone that shows as many
/// notifications as it may, changes each twice, takes them all away and plays through a
/// list of songs, all with no pause between. In real use that's spread over minutes.
#[tokio::test(flavor = "multi_thread")]
async fn a_busy_connection_stays_far_below_the_pace() {
    /// A quarter of what a connection takes at once.
    const ROOM: u64 = 500;
    const NOTES: usize = 90;
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    grant_notification_access(&phone).await;
    let key = |n: usize| format!("n{n}");
    phone
        .node
        .notifications_reset((0..NOTES).map(|n| note(&key(n), "com.chat", "Sam", false)).collect())
        .await;
    for round in 0..2 {
        for n in 0..NOTES {
            let changed = format!("Sam {round}");
            phone.node.notification_posted(note(&key(n), "com.chat", &changed, false)).await;
        }
    }
    for song in 0..60 {
        phone.node.media_changed(vec![player("music", &format!("Song {song}"), None)]).await;
    }
    for n in 0..NOTES {
        phone.node.notification_removed(key(n)).await;
    }
    let last = key(NOTES - 1);
    wait_for(&mut pc, "the last one gone", |e| match e {
        NodeEvent::NotificationRemoved { device, key } if *device == phone_id && *key == last => Some(()),
        _ => None,
    })
    .await;
    let taken = pc.node.link_traffic(&phone_id);
    let messages: u64 =
        taken.iter().filter(|k| !matches!(k.kind.as_str(), "stream" | "datagram")).map(|k| k.received).sum();
    println!("{messages} messages: {taken:?}");
    assert!(messages > ROOM / 4, "it was busy: {messages}");
    assert!(messages < ROOM, "{messages}");
}

/// What comes faster than that waits for its turn, and all of it is answered.
#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_messages_is_slowed_down_and_none_is_lost() {
    const MESSAGES: u32 = 3500;
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    let started = std::time::Instant::now();
    let mut asked = tokio::task::JoinSet::new();
    for _ in 0..MESSAGES {
        let node = phone.node.clone();
        asked.spawn(async move {
            let unknown = nectarlink_protocol::Envelope::empty("not.a.message");
            node.request_for_test(pc_id, unknown).await
        });
    }
    while let Some(answer) = asked.join_next().await {
        let answer = answer.unwrap();
        assert!(matches!(answer, Err(Error::Unsupported)), "{answer:?}");
    }
    // 2,000 at once, then 500 a second.
    assert!(started.elapsed() >= Duration::from_millis(2500), "{:?}", started.elapsed());
}

/// A type a newer device sends is answered as unknown, whatever its name begins with and
/// whichever kinds of devices these are.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_type_from_a_newer_version_is_answered_as_unknown() {
    let mut first = device("Pixel", DeviceKind::Phone).await;
    let mut second = device("Galaxy", DeviceKind::Phone).await;
    pair_qr(&mut first, &mut second).await;
    let id = second.node.device_id();
    for t in ["sms.something_new", "mirror.something_new", "not.a.message"] {
        let env = nectarlink_protocol::Envelope::empty(t);
        let answer = with_timeout(t, first.node.request_for_test(id, env)).await;
        assert!(matches!(answer, Err(Error::Unsupported)), "{t}: {answer:?}");
    }
}
