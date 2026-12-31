// SPDX-License-Identifier: MPL-2.0

use super::*;
use iroh::address_lookup::{AddressLookup, EndpointData, EndpointInfo, Item};

/// A lookup that answers with one fixed item.
#[derive(Debug)]
struct Fixed(Item);

impl AddressLookup for Fixed {
    fn resolve(
        &self,
        _endpoint_id: iroh::EndpointId,
    ) -> Option<n0_future::boxed::BoxStream<std::result::Result<Item, iroh::address_lookup::Error>>> {
        Some(Box::pin(n0_future::stream::iter([Ok(self.0.clone())])))
    }
}

#[tokio::test]
async fn a_device_found_while_dialing_counts_as_seen_on_this_network() {
    use n0_future::StreamExt;
    let id = iroh::SecretKey::from_bytes(&[9; 32]).public();
    let addr: SocketAddr = "192.1.1.169:49806".parse().unwrap();
    let data = EndpointData::from_iter([iroh::TransportAddr::Ip(addr)]);
    let item = Item::new(EndpointInfo::from_parts(id, data), "mdns", None);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&seen);
    let lookup = SeenOnLan {
        inner: Fixed(item),
        seen: Arc::new(move |info: &EndpointInfo| {
            lock(&recorded).push((info.endpoint_id, info.ip_addrs().copied().collect::<Vec<_>>()));
        }),
        relays: Arc::new(|| false),
    };

    let found: Vec<_> = lookup.resolve(id).expect("a stream").collect().await;

    assert_eq!(found.len(), 1, "the dial still gets the address");
    assert_eq!(*lock(&seen), vec![(id, vec![addr])]);
}

/// How often a node with Connect over mobile data on or off (`away`) reaches
/// the relay that an announcement of the device it dials names.
async fn connections_to_an_announced_relay(away: bool) -> usize {
    let relay = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url: iroh::RelayUrl = format!("http://{}", relay.local_addr().unwrap()).parse().unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    let info = DeviceInfo {
        name: "Test".into(),
        kind: DeviceKind::Desktop,
        os: "windows".into(),
        os_ver: "11".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    };
    let mut config = NodeConfig::new(dir.path().to_path_buf(), info, "0.0.0-test");
    config.lan_discovery = false;
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(crate::config::NoopPlatform)).await.unwrap();
    // The switch alone: the project's own relays and lookups stay out of the test.
    node.shared.away_mode.store(away, std::sync::atomic::Ordering::Relaxed);

    let id = iroh::SecretKey::from_bytes(&[9; 32]).public();
    // Nothing answers at the address.
    let nobody = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let data = EndpointData::from_iter([
        iroh::TransportAddr::Ip(nobody.local_addr().unwrap()),
        iroh::TransportAddr::Relay(url),
    ]);
    let item = Item::new(EndpointInfo::from_parts(id, data), "mdns", None);
    node.shared.endpoint.address_lookup().unwrap().add(SeenOnLan::new(&node.shared, Fixed(item)));

    let endpoint = node.shared.endpoint.clone();
    let dial = tokio::spawn(async move { endpoint.connect(id, ALPN_SESSION).await.map(drop) });
    let mut reached = 0;
    while let Ok(Ok(_)) = tokio::time::timeout(Duration::from_secs(3), relay.accept()).await {
        reached += 1;
        if away {
            break;
        }
    }
    dial.abort();
    let seen = lock(&node.shared.lan_seen).contains_key(&crate::device_id(&id));
    assert!(seen, "the device was still found on this network");
    node.shutdown().await;
    reached
}

#[tokio::test]
async fn a_relay_named_on_the_lan_is_reached_only_with_connect_over_mobile_data_on() {
    assert_eq!(connections_to_an_announced_relay(false).await, 0, "off: no relay is contacted");
    assert!(connections_to_an_announced_relay(true).await > 0, "on: it can be used");
}

#[test]
fn a_sighting_makes_its_addresses_this_networks() {
    let addr: SocketAddr = "192.1.1.169:49806".parse().unwrap();
    let ip = addr.ip();
    // Outside the private ranges: only an mDNS sighting makes it home.
    assert!(!crate::session::is_lan_ip(ip));
    assert!(crate::session::is_lan_peer_ip(ip, &[addr]));
}

#[tokio::test]
#[ignore = "needs the real network"]
async fn closed_mdns_resolver_does_not_swallow_passive_discovery() {
    use n0_future::StreamExt;

    let id_probe_a = iroh::SecretKey::from_bytes(&[10; 32]).public();
    let id_probe_b = iroh::SecretKey::from_bytes(&[20; 32]).public();
    let probe_svc = format!("nlprobe{}", std::process::id());
    let Ok(probe_listener) = MdnsAddressLookup::builder()
        .service_name(probe_svc.clone())
        .advertise(false)
        .discovery_cadence(Duration::from_millis(500))
        .build(id_probe_a)
    else {
        return;
    };
    let Ok(probe_announcer) = MdnsAddressLookup::builder()
        .service_name(probe_svc)
        .advertise(true)
        .discovery_cadence(Duration::from_millis(500))
        .build(id_probe_b)
    else {
        return;
    };
    let mut probe_events = probe_listener.subscribe().await;
    let probe_data =
        EndpointData::from_iter([iroh::TransportAddr::Ip("192.168.1.41:54320".parse().unwrap())]);
    probe_announcer.publish(&probe_data);
    let multicast_works = tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(event) = probe_events.next().await {
            if let DiscoveryEvent::Discovered { endpoint_info, .. } = event
                && endpoint_info.endpoint_id == id_probe_b
            {
                return true;
            }
        }
        false
    })
    .await;
    if multicast_works != Ok(true) {
        return;
    }
    drop((probe_events, probe_listener, probe_announcer));

    let id_a = iroh::SecretKey::from_bytes(&[11; 32]).public();
    let id_b = iroh::SecretKey::from_bytes(&[22; 32]).public();
    let service = format!("nltest{}", std::process::id());
    let listener = MdnsAddressLookup::builder()
        .service_name(service.clone())
        .advertise(false)
        .discovery_cadence(Duration::from_secs(30))
        .build(id_a)
        .expect("listener mdns");
    let announcer = MdnsAddressLookup::builder()
        .service_name(service)
        .advertise(true)
        .discovery_cadence(Duration::from_millis(500))
        .build(id_b)
        .expect("announcer mdns");

    let mut events = listener.subscribe().await;
    // Start an explicit resolve (as `Endpoint::connect` does during `dial`)
    // and drop its stream before any mDNS packet arrives (simulating
    // `DIAL_TIMEOUT` expiring before `lookup_duration(MDNS_SLOW)`).
    let mut resolve_stream = listener.resolve(id_b).expect("resolve stream");
    let _ = tokio::time::timeout(Duration::from_millis(50), resolve_stream.next()).await;
    drop(resolve_stream);

    let data = EndpointData::from_iter([iroh::TransportAddr::Ip("192.168.1.42:54321".parse().unwrap())]);
    announcer.publish(&data);

    let found = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(event) = events.next().await {
            if let DiscoveryEvent::Discovered { endpoint_info, .. } = event
                && endpoint_info.endpoint_id == id_b
            {
                return true;
            }
        }
        false
    })
    .await;

    assert_eq!(found, Ok(true), "dead resolve sender swallowed passive mDNS discovery");
}

#[test]
fn sessions_that_keep_ending_early_back_off_and_a_stable_one_resets() {
    // One that lasted: dial again at once.
    assert_eq!(after_session(STABLE_SESSION, Duration::from_secs(64)), None);
    assert_eq!(after_session(Duration::from_secs(3600), BACKOFF_MIN), None);

    // One that died a few minutes in, again and again: the waits grow to the cap.
    let mut backoff = BACKOFF_MIN;
    let mut waits = Vec::new();
    for _ in 0..10 {
        let (wait, next) = after_session(Duration::from_secs(150), backoff).expect("not stable");
        waits.push(wait.as_secs());
        backoff = next;
    }
    assert_eq!(waits, [1, 2, 4, 8, 16, 32, 64, 120, 120, 120]);

    // The long wait for a device that was away doesn't outlast its return.
    let away = BACKOFF_MAX * 8;
    assert_eq!(after_session(Duration::from_secs(150), away), Some((BACKOFF_MAX, BACKOFF_MAX)));

    // A very short one backs off the same way.
    assert_eq!(
        after_session(Duration::from_secs(2), BACKOFF_MIN),
        Some((BACKOFF_MIN, Duration::from_secs(2)))
    );
}

#[test]
fn a_wake_cuts_a_wait_short_once_per_cooldown() {
    let t0 = std::time::Instant::now();
    let mut last_wake_reset = None;
    assert!(wake_resets(t0, &mut last_wake_reset));
    assert!(!wake_resets(t0 + Duration::from_secs(30), &mut last_wake_reset));
    assert!(!wake_resets(t0 + Duration::from_secs(119), &mut last_wake_reset));
    assert_eq!(last_wake_reset, Some(t0));
    assert!(wake_resets(t0 + WAKE_BACKOFF_RESET_COOLDOWN, &mut last_wake_reset));
}

#[test]
fn next_dial_backoff_resets_at_most_once_per_cooldown_and_doubles_otherwise() {
    let t0 = std::time::Instant::now();
    let mut last_wake_reset = None;

    // Timeouts double up to BACKOFF_MAX without consuming the wake-reset window.
    assert_eq!(next_dial_backoff(BACKOFF_MIN, false, t0, &mut last_wake_reset), Duration::from_secs(2));
    assert_eq!(next_dial_backoff(Duration::from_secs(64), false, t0, &mut last_wake_reset), BACKOFF_MAX);
    assert_eq!(next_dial_backoff(BACKOFF_MAX, false, t0, &mut last_wake_reset), BACKOFF_MAX);
    assert!(last_wake_reset.is_none());

    // First wake resets backoff to BACKOFF_MIN and arms the 2-minute cooldown.
    assert_eq!(next_dial_backoff(BACKOFF_MAX, true, t0, &mut last_wake_reset), BACKOFF_MIN);
    assert_eq!(last_wake_reset, Some(t0));

    // Repeated wakes within the cooldown must not keep resetting backoff.
    let t1 = t0 + Duration::from_secs(1);
    assert_eq!(next_dial_backoff(BACKOFF_MIN, true, t1, &mut last_wake_reset), Duration::from_secs(2));
    let t2 = t0 + Duration::from_secs(119);
    assert_eq!(next_dial_backoff(Duration::from_secs(64), true, t2, &mut last_wake_reset), BACKOFF_MAX);
    assert_eq!(next_dial_backoff(BACKOFF_MAX, true, t2, &mut last_wake_reset), BACKOFF_MAX);
    assert_eq!(last_wake_reset, Some(t0));

    // Once the 2-minute cooldown elapses, the next wake may reset again.
    let t3 = t0 + WAKE_BACKOFF_RESET_COOLDOWN;
    assert_eq!(next_dial_backoff(BACKOFF_MAX, true, t3, &mut last_wake_reset), BACKOFF_MIN);
    assert_eq!(last_wake_reset, Some(t3));
}

#[test]
fn reconnect_turned_on_starts_a_failed_dials_backoff_over_inside_the_cooldown() {
    let t0 = std::time::Instant::now();
    let mut last_wake_reset = Some(t0);
    // Reconnect: back to the minimum, and the cooldown left as it was.
    let after = backoff_after_failed_dial(BACKOFF_MAX, true, true, t0, &mut last_wake_reset);
    assert_eq!(after, BACKOFF_MIN);
    assert_eq!(last_wake_reset, Some(t0), "Reconnect doesn't use up the cooldown");
    // Any other wake inside the cooldown doubles it, as before.
    let t1 = t0 + Duration::from_secs(1);
    let after = backoff_after_failed_dial(Duration::from_secs(4), true, false, t1, &mut last_wake_reset);
    assert_eq!(after, Duration::from_secs(8));
    // No wake, no reset.
    let after = backoff_after_failed_dial(Duration::from_secs(4), false, false, t1, &mut last_wake_reset);
    assert_eq!(after, Duration::from_secs(8));
}

fn dial_signals() -> DialSignals {
    DialSignals {
        wake: Default::default(),
        own_change: Default::default(),
        reconnect_on: Default::default(),
        give_up_dial: Default::default(),
        by_pairing: Default::default(),
    }
}

#[tokio::test]
async fn reconnect_turned_on_ends_the_wait_before_a_redial_inside_the_cooldown() {
    use std::sync::atomic::Ordering::Relaxed;
    let cancel = CancellationToken::new();
    let far = tokio::time::Instant::now() + Duration::from_secs(60);
    let now = std::time::Instant::now();

    // Inside the cooldown, a plain wake (a network change, a sighting)
    // doesn't end the wait.
    let signals = dial_signals();
    let mut last_wake_reset = Some(now);
    signals.wake.notify_one();
    let waited = tokio::time::timeout(
        Duration::from_millis(200),
        wait_before_redial(far, &signals, &mut last_wake_reset, &cancel),
    )
    .await;
    assert!(waited.is_err(), "a plain wake inside the cooldown ended the wait: {waited:?}");
    assert_eq!(last_wake_reset, Some(now));

    // Reconnect turned on does, and starts the backoff over: once.
    signals.reconnect_on.store(true, Relaxed);
    signals.wake.notify_one();
    let waited = tokio::time::timeout(
        Duration::from_secs(5),
        wait_before_redial(far, &signals, &mut last_wake_reset, &cancel),
    )
    .await;
    assert_eq!(waited, Ok(RedialWait::ReconnectOn));
    assert!(!signals.reconnect_on.load(Relaxed), "the Reconnect is spent");
    assert!(signals.own_change.load(Relaxed), "and marks a change on this device");
    assert_eq!(last_wake_reset, Some(now), "Reconnect doesn't use up the cooldown");

    // The flag alone, without its wake, ends nothing: only a wake is acted on.
    signals.reconnect_on.store(true, Relaxed);
    let soon = tokio::time::Instant::now() + Duration::from_millis(50);
    assert_eq!(wait_before_redial(soon, &signals, &mut last_wake_reset, &cancel).await, RedialWait::Over);
    signals.reconnect_on.store(false, Relaxed);

    // Outside the cooldown a plain wake ends it and starts the cooldown.
    let mut last_wake_reset = None;
    signals.wake.notify_one();
    let waited = tokio::time::timeout(
        Duration::from_secs(5),
        wait_before_redial(far, &signals, &mut last_wake_reset, &cancel),
    )
    .await;
    assert_eq!(waited, Ok(RedialWait::Over));
    assert!(last_wake_reset.is_some());

    cancel.cancel();
    assert_eq!(wait_before_redial(far, &signals, &mut last_wake_reset, &cancel).await, RedialWait::Cancelled);
}

/// A Reconnect the loop only sees at the top of a pass (it landed during
/// the USB grace, which ignores what woke it) starts the backoff over, as it
/// does everywhere else. It used to be taken there and dropped, so the dial
/// after the grace failed onto the old, doubled backoff.
#[test]
fn reconnect_turned_on_before_a_pass_starts_its_backoff_over() {
    use std::sync::atomic::Ordering::Relaxed;
    let signals = dial_signals();
    let doubled = Duration::from_secs(64);

    // Nothing pending: the backoff carries on.
    assert_eq!(backoff_at_pass_start(&signals, doubled), doubled);
    assert!(!signals.own_change.load(Relaxed));

    signals.reconnect_on.store(true, Relaxed);
    assert_eq!(backoff_at_pass_start(&signals, doubled), BACKOFF_MIN);
    assert!(!signals.reconnect_on.load(Relaxed), "the Reconnect is spent");
    assert!(signals.own_change.load(Relaxed), "and marks a change on this device");

    // Spent: the next pass keeps whatever backoff it has.
    assert_eq!(backoff_at_pass_start(&signals, doubled), doubled);
}

#[tokio::test]
async fn set_reconnect_marks_a_reconnect_for_the_supervisor_and_forgets_it_when_turned_off() {
    use std::sync::atomic::Ordering::Relaxed;
    let dir = tempfile::TempDir::new().unwrap();
    let info = DeviceInfo {
        name: "Test".into(),
        kind: DeviceKind::Desktop,
        os: "windows".into(),
        os_ver: "11".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    };
    let mut config = NodeConfig::new(dir.path().to_path_buf(), info.clone(), "0.0.0-test");
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(crate::config::NoopPlatform)).await.unwrap();
    let peer = DeviceId([9; 32]);
    node.shared.store.upsert_peer(&peer, &DeviceInfo { name: "Phone".into(), ..info }, 1).unwrap();
    // A supervisor of the test's own, which nothing runs.
    let signals = dial_signals();
    lock(&node.shared.supervisors).insert(
        peer,
        Supervisor {
            wake: signals.wake.clone(),
            own_change: signals.own_change.clone(),
            reconnect_on: signals.reconnect_on.clone(),
            give_up_dial: Default::default(),
            by_pairing: signals.by_pairing.clone(),
            cancel: node.shared.cancel.child_token(),
        },
    );

    node.set_reconnect(peer, false).unwrap();
    assert!(!signals.reconnect_on.load(Relaxed));
    node.set_reconnect(peer, true).unwrap();
    assert!(signals.reconnect_on.load(Relaxed), "Reconnect is marked");
    assert!(signals.own_change.load(Relaxed), "and is a change on this device");
    assert!(
        tokio::time::timeout(Duration::from_secs(1), signals.wake.notified()).await.is_ok(),
        "with a wake"
    );
    // Off again before the supervisor got to it: nothing left to skip a backoff with.
    node.set_reconnect(peer, false).unwrap();
    assert!(!signals.reconnect_on.load(Relaxed), "turning it off forgets it");
    // On while already on changes nothing.
    node.set_reconnect(peer, true).unwrap();
    signals.reconnect_on.store(false, Relaxed);
    node.set_reconnect(peer, true).unwrap();
    assert!(!signals.reconnect_on.load(Relaxed), "on while on marks nothing");
    node.shutdown().await;
}

#[tokio::test]
async fn await_dial_with_wake_preserves_non_usb_wake_on_error_and_interrupts_on_usb() {
    use std::sync::atomic::{AtomicBool, Ordering};

    // 1. Non-USB wake during a pending dial that fails must re-arm `wake`.
    let wake = Arc::new(Notify::new());
    let (tx, rx) = tokio::sync::oneshot::channel::<std::result::Result<(), ()>>();
    let wake_clone = wake.clone();
    let dial_task = tokio::spawn(async move {
        await_dial_with_wake(async move { rx.await.unwrap() }, &wake_clone, || false).await
    });
    tokio::task::yield_now().await;
    wake.notify_one();
    tokio::task::yield_now().await;
    tx.send(Err(())).unwrap();
    assert_eq!(dial_task.await.unwrap(), Some(Err(())));
    assert!(
        tokio::time::timeout(Duration::from_millis(50), wake.notified()).await.is_ok(),
        "wake arriving during a failed dial must not be lost"
    );

    // 2. Non-USB wake during a dial that succeeds must not leave a stale permit.
    let wake = Arc::new(Notify::new());
    let (tx, rx) = tokio::sync::oneshot::channel::<std::result::Result<(), ()>>();
    let wake_clone = wake.clone();
    let dial_task = tokio::spawn(async move {
        await_dial_with_wake(async move { rx.await.unwrap() }, &wake_clone, || false).await
    });
    tokio::task::yield_now().await;
    wake.notify_one();
    tokio::task::yield_now().await;
    tx.send(Ok(())).unwrap();
    assert_eq!(dial_task.await.unwrap(), Some(Ok(())));
    assert!(
        tokio::time::timeout(Duration::from_millis(30), wake.notified()).await.is_err(),
        "successful dial must not re-arm wake"
    );

    // 3. USB becoming ready interrupts the pending non-USB dial immediately.
    let wake = Arc::new(Notify::new());
    let usb = Arc::new(AtomicBool::new(false));
    let wake_clone = wake.clone();
    let usb_clone = usb.clone();
    let dial_task = tokio::spawn(async move {
        await_dial_with_wake(std::future::pending::<std::result::Result<(), ()>>(), &wake_clone, move || {
            usb_clone.load(Ordering::SeqCst)
        })
        .await
    });
    tokio::task::yield_now().await;
    usb.store(true, Ordering::SeqCst);
    wake.notify_one();
    assert_eq!(tokio::time::timeout(Duration::from_secs(1), dial_task).await.unwrap().unwrap(), None);
}

/// A session that replaced another can read the same as it. The apps ask the phone again for
/// what they show on this event alone.
#[tokio::test]
async fn a_new_session_is_said_even_when_its_link_reads_the_same() {
    let dir = tempfile::TempDir::new().unwrap();
    let info = DeviceInfo {
        name: "Test".into(),
        kind: DeviceKind::Desktop,
        os: "windows".into(),
        os_ver: "11".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    };
    let mut config = NodeConfig::new(dir.path().to_path_buf(), info, "0.0.0-test");
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(crate::config::NoopPlatform)).await.unwrap();
    let peer = DeviceId([9; 32]);
    let mut events = node.events();
    let mut said = || {
        let mut said = 0;
        while let Ok(event) = events.try_recv() {
            said += usize::from(matches!(event, NodeEvent::LinkChanged { device, .. } if device == peer));
        }
        said
    };
    let online = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 3 };

    node.shared.say_link(peer, online.clone(), true);
    assert_eq!(said(), 1);
    node.shared.set_link(peer, online.clone());
    assert_eq!(said(), 0, "the same session has nothing new to say");
    node.shared.say_link(peer, online, true);
    assert_eq!(said(), 1, "another session has");
}

/// A phone whose connections keep ending soon is dialed every two minutes, and a network
/// change ends that wait only once in as long. A person who presses Refresh isn't told to wait.
#[tokio::test]
async fn refresh_dials_devices_that_are_away_now_unless_their_reconnect_is_off() {
    use std::sync::atomic::Ordering::Relaxed;
    let dir = tempfile::TempDir::new().unwrap();
    let info = DeviceInfo {
        name: "Test".into(),
        kind: DeviceKind::Desktop,
        os: "windows".into(),
        os_ver: "11".into(),
        model: None,
        accent: None,
        screen: None,
        install_id: None,
        app: None,
    };
    let mut config = NodeConfig::new(dir.path().to_path_buf(), info.clone(), "0.0.0-test");
    config.lan_discovery = false;
    config.localsend_port = 0;
    let node = Node::start(config, Arc::new(crate::config::NoopPlatform)).await.unwrap();
    // Supervisors without their loops: only what wakes those.
    let supervise = |peer: DeviceId| {
        node.shared.store.upsert_peer(&peer, &info, 1).unwrap();
        let reconnect_on = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let supervisor = Supervisor {
            wake: Default::default(),
            own_change: Default::default(),
            reconnect_on: reconnect_on.clone(),
            give_up_dial: Default::default(),
            by_pairing: Default::default(),
            cancel: node.shared.cancel.child_token(),
        };
        lock(&node.shared.supervisors).insert(peer, supervisor);
        reconnect_on
    };
    let away = supervise(DeviceId([9; 32]));
    let stopped = supervise(DeviceId([8; 32]));
    node.shared.store.set_toggle(&DeviceId([8; 32]), RECONNECT_TOGGLE, false).unwrap();

    node.network_changed().await;
    assert!(!away.load(Relaxed), "a network change waits its turn");

    node.dial_now().await;
    assert!(away.swap(false, Relaxed), "opening the app dials it whatever the wait");
    node.refresh().await;
    assert!(away.load(Relaxed), "and so does Refresh");
    assert!(!stopped.load(Relaxed), "Reconnect is off: it stays away");
    node.shutdown().await;
}
