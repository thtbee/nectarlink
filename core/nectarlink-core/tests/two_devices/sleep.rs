// SPDX-License-Identifier: MPL-2.0
//! A pretend iPhone and a PC: the app is stopped, opened again, killed, loses its
//! sockets, finds the PC at another address, and meets a PC that is too old.

use std::time::Instant;

use super::*;

/// How long a resume may take on a busy test machine. On a quiet one it's well under
/// the 1.5 s a user should wait at most.
const AWAKE_WITHIN: Duration = Duration::from_secs(4);
/// QUIC and the heartbeat need up to about 18 s to notice a device that went silent.
const SILENT_WITHIN: Duration = Duration::from_secs(40);

async fn iphone() -> TestDevice {
    start_iphone_in(tempfile::tempdir().unwrap()).await
}

async fn paired() -> (TestDevice, TestDevice, DeviceId, DeviceId) {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = iphone().await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    (pc, phone, pc_id, phone_id)
}

fn drain(dev: &mut TestDevice) -> Vec<NodeEvent> {
    let mut seen = Vec::new();
    loop {
        match dev.events.try_recv() {
            Ok(event) => seen.push(event),
            Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
            Err(_) => return seen,
        }
    }
}

/// The next thing `dev`, which has `peer` as `now` ("online" or "offline"), hears about
/// whether it's there: "asleep", "awake", "online" or "offline".
async fn next_word(dev: &mut TestDevice, peer: DeviceId, now: &str, within: Duration) -> &'static str {
    let name = dev.name;
    let next = async {
        loop {
            let word = match dev.events.recv().await {
                Ok(NodeEvent::AsleepChanged { device, asleep }) if device == peer => {
                    if asleep {
                        "asleep"
                    } else {
                        "awake"
                    }
                }
                Ok(NodeEvent::LinkChanged { device, link }) if device == peer => match link {
                    LinkState::Online { .. } => "online",
                    LinkState::Offline { .. } => "offline",
                    LinkState::Connecting => continue,
                },
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("{name}: the events ended: {e}"),
            };
            // Another round-trip time isn't news.
            if word != now {
                return word;
            }
        }
    };
    tokio::time::timeout(within, next).await.unwrap_or_else(|_| panic!("{name}: heard nothing"))
}

/// Waits until `pc` has `phone` as asleep and has said all of it.
async fn fell_asleep(pc: &mut TestDevice, phone: DeviceId) {
    eventually("asleep on the PC", || pc.node.is_asleep(&phone)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    drain(pc);
}

fn shown(dev: &TestDevice, peer: DeviceId) -> nectarlink_core::PairedDevice {
    dev.node.paired_devices().unwrap().into_iter().find(|d| d.id == peer).expect("paired")
}

/// The DNS-SD name a device announces itself under.
fn instance(id: DeviceId) -> String {
    data_encoding::BASE32_NOPAD.encode(id.as_bytes()).to_lowercase()
}

/// Opens and closes the app five times in a row. Each time the PC knows at once, says
/// "asleep" before it says "offline", and is there again at once: no cooldown and no
/// waiting for the other device.
#[tokio::test(flavor = "multi_thread")]
async fn it_sleeps_and_is_back_at_once_every_time() {
    let (mut pc, mut phone, pc_id, phone_id) = paired().await;
    assert!(shown(&pc, phone_id).sleeps && !shown(&pc, phone_id).asleep);
    for round in 1..=5 {
        drain(&mut pc);
        drain(&mut phone);
        let before = pc.node.session_epoch(&phone_id).expect("connected");
        let started = Instant::now();
        phone.node.suspend(Duration::from_secs(4)).await;
        assert!(started.elapsed() < Duration::from_secs(3), "nothing to wait for: {:?}", started.elapsed());
        assert!(phone.node.is_suspended() && phone.node.session_epoch(&pc_id).is_none());
        assert_eq!(next_word(&mut pc, phone_id, "online", WAIT).await, "asleep", "round {round}");
        assert_eq!(next_word(&mut pc, phone_id, "online", WAIT).await, "offline", "round {round}");
        assert!(pc.node.is_asleep(&phone_id) && shown(&pc, phone_id).asleep);
        let end = pc.node.last_session_end(&phone_id).expect("a session ended");
        assert_eq!(
            (end.closed_by, end.code, end.reason.as_str()),
            (nectarlink_core::ClosedBy::Peer, Some(0), "sleeping")
        );

        let opened = Instant::now();
        phone.node.resume().await;
        assert_eq!(next_word(&mut pc, phone_id, "offline", AWAKE_WITHIN).await, "awake", "round {round}");
        assert_eq!(next_word(&mut pc, phone_id, "offline", AWAKE_WITHIN).await, "online", "round {round}");
        println!("round {round}: connected {} ms after resuming", opened.elapsed().as_millis());
        assert!(!pc.node.is_asleep(&phone_id));
        assert_ne!(pc.node.session_epoch(&phone_id), Some(before), "a new session");
        wait_for(&mut phone, "the PC online", |e| match e {
            NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } if *device == pc_id => Some(()),
            _ => None,
        })
        .await;
    }
    with_timeout("ring", pc.node.ring(phone_id, true)).await.expect("the last session works");
}

/// Closed again while it's just connecting: the PC counts that connection already, and
/// hears why it ends.
#[tokio::test(flavor = "multi_thread")]
async fn it_sleeps_while_the_pc_is_ahead_of_it() {
    let (mut pc, phone, _, phone_id) = paired().await;
    phone.node.suspend(Duration::from_secs(4)).await;
    fell_asleep(&mut pc, phone_id).await;
    let mut greeted = phone.node.hold_at("dial.greeted");
    phone.node.resume().await;
    with_timeout("the PC's answer", greeted.reached()).await;
    eventually("the PC counts it", || pc.node.session_epoch(&phone_id).is_some()).await;

    phone.node.suspend(Duration::from_secs(4)).await;
    eventually("asleep again", || pc.node.is_asleep(&phone_id)).await;
    let end = pc.node.last_session_end(&phone_id).expect("a session ended");
    assert_eq!((end.code, end.reason.as_str()), (Some(0), "sleeping"));
}

/// The PC leaves a sleeping iPhone alone: it doesn't dial it, except once when its own
/// network comes back, and the phone lets nobody in.
#[tokio::test(flavor = "multi_thread")]
async fn the_pc_does_not_dial_a_sleeping_iphone() {
    let (mut pc, phone, _, phone_id) = paired().await;
    phone.node.suspend(Duration::from_secs(4)).await;
    fell_asleep(&mut pc, phone_id).await;
    let mut dialed = pc.node.hold_at("dial.connected");
    assert!(
        tokio::time::timeout(Duration::from_secs(6), dialed.reached()).await.is_err(),
        "the PC dialed a device that's asleep"
    );
    dialed.release();

    // The PC woke up: one try, in case the app is open now.
    let mut dialed = pc.node.hold_at("dial.connected");
    pc.node.network_changed().await;
    with_timeout("one try after a change on the PC", dialed.reached()).await;
    dialed.release();
    let mut again = pc.node.hold_at("dial.connected");
    assert!(tokio::time::timeout(Duration::from_secs(6), again.reached()).await.is_err(), "and no other");
    assert!(pc.node.session_epoch(&phone_id).is_none(), "the phone took it while it was stopped");
    assert!(pc.node.is_asleep(&phone_id), "a try that isn't answered changes nothing");
}

/// What was handed over right before the app was closed still goes out.
#[tokio::test(flavor = "multi_thread")]
async fn a_small_send_finishes_before_it_sleeps() {
    let (mut pc, phone, pc_id, phone_id) = paired().await;
    let src = tempfile::tempdir().unwrap();
    let photo = data(300_000, 3);
    let id = phone.node.send_files(pc_id, vec![outgoing(src.path(), "photo.jpg", &photo)]).await.unwrap();
    phone.node.open_link(pc_id, "https://nectarlink.org".into()).await.unwrap();
    phone.node.suspend(Duration::from_secs(10)).await;

    let received = wait_transfer(&mut pc, &id, "the photo", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), photo);
    fell_asleep(&mut pc, phone_id).await;
    assert!(phone.node.send_queue(Some(pc_id)).unwrap().is_empty(), "nothing is left to send");
    let done = phone.node.latest_state().into_iter().any(
        |e| matches!(e, NodeEvent::Transfer(t) if t.id == id && matches!(t.state, TransferState::Done { .. })),
    );
    assert!(done, "the phone knows it arrived");
}

/// The system gives a few seconds and no more: what isn't done by then goes on after
/// the app is opened again.
#[tokio::test(flavor = "multi_thread")]
async fn suspending_never_takes_longer_than_it_may() {
    let (mut pc, phone, pc_id, phone_id) = paired().await;
    let src = tempfile::tempdir().unwrap();
    // The PC has the file and never says so.
    let mut hold = pc.node.hold_at("files.saved");
    let id = phone.node.send_files(pc_id, vec![outgoing(src.path(), "a.txt", b"hello")]).await.unwrap();
    with_timeout("the file is there", hold.reached()).await;

    let started = Instant::now();
    phone.node.suspend(Duration::from_millis(1500)).await;
    let took = started.elapsed();
    assert!(took >= Duration::from_millis(700), "it gave the file time: {took:?}");
    assert!(took < Duration::from_millis(2500), "and no more than it had: {took:?}");
    fell_asleep(&mut pc, phone_id).await;
    hold.release();

    phone.node.resume().await;
    eventually("the file is sent", || {
        !phone.node.send_queue(Some(pc_id)).unwrap().iter().any(|item| item.id == id)
    })
    .await;
}

/// What Bonjour announces for an iPhone, whose app may not do it itself: its name, and
/// only while it takes a pairing. A PC announces itself.
#[tokio::test(flavor = "multi_thread")]
async fn an_iphone_is_announced_only_while_it_can_be_paired_with() {
    let mut phone = iphone().await;
    let pc = device("Desktop", DeviceKind::Desktop).await;
    pc.node.pairing_start_qr().await.unwrap();
    assert_eq!(pc.node.system_announcement(), None);
    // Looking for PCs by itself takes no pairing.
    phone.node.set_discovery_fast(true);
    assert_eq!(phone.node.system_announcement(), None);

    let told = |phone: &mut TestDevice| {
        drain(phone).iter().filter(|e| matches!(e, NodeEvent::LanAnnouncementChanged)).count()
    };
    assert_eq!(told(&mut phone), 0);
    phone.node.pairing_start_qr().await.unwrap();
    let shown = phone.node.system_announcement().expect("it takes a pairing");
    assert_eq!((shown.service.as_str(), shown.instance.len()), ("_nectarlink._udp", 52));
    assert_ne!(shown.port, 0);
    assert_eq!(shown.txt, ["user-data=iPhone"]);
    assert_eq!(told(&mut phone), 1);
    phone.node.pairing_start_qr().await.unwrap();
    assert_eq!(told(&mut phone), 0, "nothing changed");

    phone.node.suspend(Duration::from_secs(4)).await;
    assert_eq!(phone.node.system_announcement(), None, "its app is stopped");
    assert_eq!(told(&mut phone), 1);
    phone.node.resume().await;
    assert_eq!(phone.node.system_announcement().map(|a| a.instance), Some(shown.instance));
    assert_eq!(told(&mut phone), 1);

    phone.node.pairing_cancel();
    assert_eq!(phone.node.system_announcement(), None);
    assert_eq!(told(&mut phone), 1);
}

/// Opened again while the app still waits for something to go out: that ends at once
/// and the session is kept.
#[tokio::test(flavor = "multi_thread")]
async fn coming_back_while_it_suspends_keeps_the_session() {
    let (mut pc, phone, pc_id, phone_id) = paired().await;
    let src = tempfile::tempdir().unwrap();
    let mut hold = pc.node.hold_at("files.saved");
    phone.node.send_files(pc_id, vec![outgoing(src.path(), "a.txt", b"hello")]).await.unwrap();
    with_timeout("the file is there", hold.reached()).await;
    let session = phone.node.session_epoch(&pc_id).expect("connected");
    drain(&mut pc);

    let node = phone.node.clone();
    let suspending = tokio::spawn(async move { node.suspend(Duration::from_secs(15)).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let back = Instant::now();
    phone.node.resume().await;
    with_timeout("the suspend ends", suspending).await.unwrap();
    assert!(back.elapsed() < Duration::from_secs(3), "at once: {:?}", back.elapsed());
    hold.release();
    assert!(!phone.node.is_suspended());
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(phone.node.session_epoch(&pc_id), Some(session), "the same session");
    assert!(!drain(&mut pc).iter().any(|e| matches!(e, NodeEvent::AsleepChanged { .. })));
    with_timeout("ring", pc.node.ring(phone_id, true)).await.expect("it works on the new socket");
}

/// Twice in a row and out of order, as an app that comes and goes calls them.
#[tokio::test(flavor = "multi_thread")]
async fn suspend_and_resume_are_harmless_twice() {
    let (_pc, mut phone, pc_id, _) = paired().await;
    phone.node.resume().await;
    phone.node.resume().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(phone.node.session_epoch(&pc_id).is_some(), "still connected");
    phone.node.suspend(Duration::from_secs(3)).await;
    phone.node.suspend(Duration::from_secs(3)).await;
    assert!(phone.node.is_suspended());
    drain(&mut phone);
    phone.node.resume().await;
    wait_online(&mut phone, pc_id).await;
    phone.node.shutdown().await;
    phone.node.resume().await;
    phone.node.suspend(Duration::from_secs(1)).await;
}

/// iOS killed the app without a word. The PC hears nothing, then takes it for asleep and
/// not for a cut connection, and the app started again is there at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_killed_iphone_is_asleep_too() {
    let (mut pc, phone, pc_id, phone_id) = paired().await;
    drain(&mut pc);
    phone.node.lose_sockets(true);
    assert_eq!(next_word(&mut pc, phone_id, "online", SILENT_WITHIN).await, "asleep");
    assert_eq!(next_word(&mut pc, phone_id, "online", WAIT).await, "offline");
    let end = pc.node.last_session_end(&phone_id).unwrap();
    assert_ne!(end.reason, "sleeping", "it never said so");
    phone.node.shutdown().await;
    let TestDevice { node, dir, .. } = phone;
    drop(node);
    let mut phone = start_iphone_in(dir).await;
    wait_online_after_start(&mut phone, pc_id).await;
    assert_eq!(next_word(&mut pc, phone_id, "offline", WAIT).await, "awake");
}

/// iOS took the sockets while the app was frozen, and there was no time to suspend: the
/// PC still shows the old session. A new socket is made and a new session replaces it.
#[tokio::test(flavor = "multi_thread")]
async fn a_dead_socket_is_replaced() {
    let (mut pc, mut phone, pc_id, phone_id) = paired().await;
    let before = pc.node.session_epoch(&phone_id).expect("connected");
    // Longer than two greetings can cross in.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    phone.node.lose_sockets(false);
    let ring = tokio::time::timeout(Duration::from_secs(2), phone.node.ring(pc_id, true)).await;
    assert!(!matches!(ring, Ok(Ok(()))), "nothing goes out any more");
    drain(&mut phone);
    phone.node.resume().await;
    // On the old session if QUIC still has it, or on a new one.
    eventually("connected again", || {
        phone.node.session_epoch(&pc_id).is_some() && pc.node.session_epoch(&phone_id).is_some()
    })
    .await;
    with_timeout("the PC reaches it", async {
        while pc.node.ring(phone_id, true).await.is_err() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
    // And after a real pause, on new sockets too.
    phone.node.suspend(Duration::from_secs(2)).await;
    phone.node.lose_sockets(false);
    fell_asleep(&mut pc, phone_id).await;
    phone.node.resume().await;
    assert_eq!(next_word(&mut pc, phone_id, "offline", AWAKE_WITHIN).await, "awake");
    assert_eq!(next_word(&mut pc, phone_id, "offline", AWAKE_WITHIN).await, "online");
    assert_ne!(pc.node.session_epoch(&phone_id), Some(before));
}

/// A link that rests (#1729) carries nothing for almost a minute. An iPhone on it still falls
/// asleep and comes back at once, also after its sockets went without a word.
#[tokio::test(flavor = "multi_thread")]
async fn a_resting_link_sleeps_and_wakes_as_fast() {
    let (mut pc, phone, pc_id, phone_id) = paired().await;
    phone.node.set_screen_interactive(false);
    let rests = || pc.node.link_rests(&phone_id) && phone.node.link_rests(&pc_id);
    eventually("both ends rest", rests).await;
    drain(&mut pc);
    phone.node.suspend(Duration::from_secs(4)).await;
    assert_eq!(next_word(&mut pc, phone_id, "online", Duration::from_secs(2)).await, "asleep");
    assert_eq!(next_word(&mut pc, phone_id, "online", WAIT).await, "offline");
    phone.node.resume().await;
    assert_eq!(next_word(&mut pc, phone_id, "offline", AWAKE_WITHIN).await, "awake");
    assert_eq!(next_word(&mut pc, phone_id, "offline", AWAKE_WITHIN).await, "online");

    let rests = || pc.node.link_rests(&phone_id) && phone.node.link_rests(&pc_id);
    eventually("both ends rest again", rests).await;
    phone.node.lose_sockets(false);
    phone.node.resume().await;
    let opened = Instant::now();
    with_timeout("the PC reaches it", async {
        while pc.node.ring(phone_id, true).await.is_err() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
    assert!(opened.elapsed() < Duration::from_secs(12), "{:?}", opened.elapsed());
}

/// New sockets that take nothing are told to the app. A PC that is simply off isn't that.
#[tokio::test(flavor = "multi_thread")]
async fn a_network_that_is_stuck_is_told_and_a_pc_that_is_off_is_not() {
    let (pc, mut phone, _, _) = paired().await;
    pc.node.shutdown().await;
    drop(pc);
    phone.node.suspend(Duration::from_secs(2)).await;
    drain(&mut phone);
    phone.node.resume().await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!drain(&mut phone).iter().any(|e| matches!(e, NodeEvent::NetworkStuck)), "only the PC is off");

    phone.node.suspend(Duration::from_secs(2)).await;
    phone.node.lose_sockets(true);
    // Not on any network: starting again wouldn't help.
    phone.node.set_local_network(false);
    phone.node.resume().await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!drain(&mut phone).iter().any(|e| matches!(e, NodeEvent::NetworkStuck)), "no network");
    phone.node.set_local_network(true);
    phone.node.resume().await;
    wait_for(&mut phone, "the stuck network", |e| matches!(e, NodeEvent::NetworkStuck).then_some(())).await;
}

/// The PC has another address by the time the app is opened: the old one leads nowhere,
/// and the system's search says where it is now.
#[tokio::test(flavor = "multi_thread")]
async fn it_finds_the_pc_at_another_address() {
    let (pc, mut phone, pc_id, _) = paired().await;
    phone.node.suspend(Duration::from_secs(2)).await;
    // As on a real one. The PC's one try as it starts gets no answer then, which would
    // give its new address away.
    phone.node.lose_sockets(false);
    let old: Vec<SocketAddr> = pc.node.direct_addrs().await;
    pc.node.shutdown().await;
    let TestDevice { node, dir, .. } = pc;
    drop(node);
    // Someone else has its port, so it starts on another one.
    let mut taken = Vec::new();
    for port in &old {
        // The old node may still be letting go of it.
        eventually("the PC's old port is free", || match std::net::UdpSocket::bind(port) {
            Ok(socket) => {
                taken.push(socket);
                true
            }
            Err(_) => false,
        })
        .await;
    }
    let pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    let new = pc.node.direct_addrs().await;
    assert_ne!(old, new);
    // Until that try is over (15 s).
    tokio::time::sleep(Duration::from_secs(17)).await;
    drain(&mut phone);
    phone.node.resume().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(phone.node.session_epoch(&pc_id).is_none(), "it can't know the new address");

    let found = Instant::now();
    let addresses = ["fe80::1%en0".to_owned(), new[0].ip().to_string()];
    phone.node.lan_peer_seen(&instance(pc_id), &addresses, new[0].port(), None);
    wait_online(&mut phone, pc_id).await;
    println!("connected {} ms after the search found it", found.elapsed().as_millis());
    // The dial to the old address was given up for it.
    assert!(found.elapsed() < AWAKE_WITHIN, "{:?}", found.elapsed());
    drop(taken);
}

/// The system's search fills the nearby list, and pairing from it works, with this
/// node's own search off.
#[tokio::test(flavor = "multi_thread")]
async fn it_pairs_with_a_pc_the_systems_search_found() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = iphone().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.pairing_start_qr().await.unwrap();
    let at = pc.node.direct_addrs().await[0];
    let addresses = [at.ip().to_string()];
    // Without a name it can't be paired with, and isn't listed.
    phone.node.lan_peer_seen(&instance(pc_id), &addresses, at.port(), None);
    phone.node.lan_peer_seen(&instance(phone_id), &addresses, at.port(), Some("itself"));
    phone.node.lan_peer_seen("Studio printer", &addresses, at.port(), Some("printer"));
    assert!(phone.node.discovered_devices().is_empty());
    phone.node.lan_peer_seen(&instance(pc_id), &addresses, at.port(), Some("Studio PC"));
    wait_for(&mut phone, "the PC in the list", |e| match e {
        NodeEvent::Discovered(d) if d.id == pc_id && d.name.as_deref() == Some("Studio PC") => Some(()),
        _ => None,
    })
    .await;

    let node = phone.node.clone();
    let pairing = tokio::spawn(async move { node.pairing_start_nearby(pc_id).await });
    let code = |e: &NodeEvent| match e {
        NodeEvent::Pairing(PairingEvent::SasCode { code, .. }) => Some(code.clone()),
        _ => None,
    };
    assert_eq!(wait_for(&mut phone, "a code", code).await, wait_for(&mut pc, "a code", code).await);
    phone.node.pairing_confirm(true).unwrap();
    pc.node.pairing_confirm(true).unwrap();
    with_timeout("pairing", pairing).await.unwrap().expect("paired");
    wait_online(&mut phone, pc_id).await;
    assert!(phone.node.discovered_devices().is_empty(), "paired, it leaves the list");

    // One that's gone leaves the list too.
    let other = device("Laptop", DeviceKind::Laptop).await;
    let other_id = other.node.device_id();
    phone.node.lan_peer_seen(&instance(other_id), &addresses, 4000, Some("Laptop"));
    assert_eq!(phone.node.discovered_devices().len(), 1);
    phone.node.lan_peer_lost(&instance(other_id));
    assert!(phone.node.discovered_devices().is_empty());
}

/// The other way round: a PC lists an iPhone from what it has Bonjour announce, and
/// starts pairing with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_pairs_with_an_iphone_it_found_by_its_announcement() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = iphone().await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.pairing_start_qr().await.unwrap();
    let said = phone.node.system_announcement().expect("it takes a pairing");
    assert_eq!(said.instance, instance(phone_id));
    let name = said.txt.iter().find_map(|t| t.strip_prefix("user-data="));
    pc.node.lan_peer_seen(&said.instance, &["127.0.0.1".into()], said.port, name);
    wait_for(&mut pc, "the iPhone in the list", |e| match e {
        NodeEvent::Discovered(d) if d.id == phone_id && d.name.as_deref() == Some("iPhone") => Some(()),
        _ => None,
    })
    .await;

    let node = pc.node.clone();
    let pairing = tokio::spawn(async move { node.pairing_start_nearby(phone_id).await });
    let code = |e: &NodeEvent| match e {
        NodeEvent::Pairing(PairingEvent::SasCode { code, .. }) => Some(code.clone()),
        _ => None,
    };
    assert_eq!(wait_for(&mut pc, "a code", code).await, wait_for(&mut phone, "a code", code).await);
    pc.node.pairing_confirm(true).unwrap();
    phone.node.pairing_confirm(true).unwrap();
    with_timeout("pairing", pairing).await.unwrap().expect("paired");
    wait_online(&mut pc, phone_id).await;
    wait_online(&mut phone, pc_id).await;
    assert_eq!(phone.node.system_announcement(), None, "paired, it takes no other");
}

/// Quitting the app isn't told apart from closing it, and never as "shutdown". Turning
/// the PC off on the phone is a reason of its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_is_sleep_and_staying_away_on_purpose_is_not() {
    let (mut pc, phone, pc_id, phone_id) = paired().await;
    drain(&mut pc);
    phone.node.shutdown().await;
    assert_eq!(next_word(&mut pc, phone_id, "online", WAIT).await, "asleep");
    assert_eq!(pc.node.last_session_end(&phone_id).unwrap().reason, "sleeping");
    let TestDevice { node, dir, .. } = phone;
    drop(node);
    let mut phone = start_iphone_in(dir).await;
    wait_online_after_start(&mut phone, pc_id).await;
    eventually("online on the PC", || pc.node.session_epoch(&phone_id).is_some()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    drain(&mut pc);
    phone.node.set_reconnect(pc_id, false).unwrap();
    let word = next_word(&mut pc, phone_id, "online", WAIT).await;
    assert_eq!(word, "offline", "not asleep: it won't come back by itself");
    assert!(!pc.node.is_asleep(&phone_id));
    phone.node.set_reconnect(pc_id, true).unwrap();
    assert_eq!(next_word(&mut pc, phone_id, "offline", WAIT).await, "online");
    phone.node.suspend(Duration::from_secs(2)).await;
    assert_eq!(next_word(&mut pc, phone_id, "online", WAIT).await, "asleep");

    // The PC's app is started again meanwhile.
    pc.node.shutdown().await;
    let TestDevice { node, dir, .. } = pc;
    drop(node);
    let mut pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    assert!(pc.node.is_asleep(&phone_id) && shown(&pc, phone_id).asleep);
    tokio::time::sleep(Duration::from_secs(1)).await;
    phone.node.resume().await;
    wait_online_after_start(&mut pc, phone_id).await;
    assert!(!shown(&pc, phone_id).asleep);
}

/// Nothing of this is for an Android phone: it's offline and never asleep.
#[tokio::test(flavor = "multi_thread")]
async fn an_android_phone_goes_offline_as_before() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    drain(&mut pc);
    phone.node.shutdown().await;
    assert_eq!(next_word(&mut pc, phone_id, "online", WAIT).await, "offline");
    assert_ne!(pc.node.last_session_end(&phone_id).unwrap().reason, "sleeping");
    let row = shown(&pc, phone_id);
    assert!(!row.sleeps && !row.asleep && !row.too_old);
}

async fn too_old(phone: &mut TestDevice) {
    wait_for(phone, "the PC is too old", |e| match e {
        NodeEvent::Pairing(PairingEvent::Failed(PairingFailure::TooOld)) => Some(()),
        NodeEvent::Pairing(PairingEvent::Failed(other)) => panic!("failed as {other:?}"),
        NodeEvent::Pairing(PairingEvent::SasCode { .. }) => panic!("showed a code"),
        _ => None,
    })
    .await;
}

/// The iPhone scans the code of a PC that doesn't know devices that sleep: neither side
/// keeps anything, and once the PC is updated the same code works.
#[tokio::test(flavor = "multi_thread")]
async fn it_does_not_pair_by_code_with_a_pc_that_is_too_old() {
    let pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = iphone().await;
    pc.node.say_as_0_1_7(true);
    let uri = pc.node.pairing_start_qr().await.unwrap().to_uri();
    let result = with_timeout("join", phone.node.pairing_join(&uri)).await;
    assert!(
        matches!(result, Err(Error::VersionTooOld { side: nectarlink_core::Side::Remote })),
        "{result:?}"
    );
    too_old(&mut phone).await;
    assert!(phone.node.paired_devices().unwrap().is_empty());
    // It waits for the phone's last word, which never comes.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(pc.node.paired_devices().unwrap().is_empty() && pc.node.is_pairing(), "the code stays valid");

    // An Android phone pairs with it as ever.
    let android = device("Pixel", DeviceKind::Phone).await;
    with_timeout("join", android.node.pairing_join(&uri)).await.expect("an Android phone doesn't mind");

    pc.node.say_as_0_1_7(false);
    let uri = pc.node.pairing_start_qr().await.unwrap().to_uri();
    with_timeout("join", phone.node.pairing_join(&uri)).await.expect("updated, it works");
    assert_eq!(pc.node.paired_devices().unwrap().len(), 2);
}

/// Picked from the nearby list it stops before either side shows a code. After three
/// such tries the PC takes only its code, until it shows a new one.
#[tokio::test(flavor = "multi_thread")]
async fn it_does_not_pair_nearby_with_a_pc_that_is_too_old() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = iphone().await;
    let pc_id = pc.node.device_id();
    pc.node.say_as_0_1_7(true);
    pc.node.pairing_start_qr().await.unwrap();
    phone.node.add_known_addrs(pc_id, &pc.node.direct_addrs().await);
    for _ in 0..3 {
        let result = with_timeout("nearby", phone.node.pairing_start_nearby(pc_id)).await;
        assert!(matches!(result, Err(Error::VersionTooOld { .. })), "{result:?}");
        too_old(&mut phone).await;
        // Until the PC is done with this one.
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(
        !drain(&mut pc).iter().any(|e| matches!(e, NodeEvent::Pairing(_))),
        "nobody at the PC saw anything"
    );
    assert!(pc.node.paired_devices().unwrap().is_empty() && phone.node.paired_devices().unwrap().is_empty());

    pc.node.say_as_0_1_7(false);
    let refused = with_timeout("nearby", phone.node.pairing_start_nearby(pc_id)).await;
    assert!(refused.is_err(), "only by code now");
    drain(&mut phone);
    pc.node.pairing_start_qr().await.unwrap();
    let node = phone.node.clone();
    let pairing = tokio::spawn(async move { node.pairing_start_nearby(pc_id).await });
    for dev in [&mut phone, &mut pc] {
        wait_for(dev, "a code", |e| match e {
            NodeEvent::Pairing(PairingEvent::SasCode { .. }) => Some(()),
            _ => None,
        })
        .await;
    }
    phone.node.pairing_confirm(true).unwrap();
    pc.node.pairing_confirm(true).unwrap();
    with_timeout("pairing", pairing).await.unwrap().expect("a new code, and it works");
}

/// Started from the other side, by a PC or an Android phone that is too old: refused in
/// the same way, both by code and nearby.
#[tokio::test(flavor = "multi_thread")]
async fn it_does_not_pair_with_an_old_device_that_asks() {
    let mut phone = iphone().await;
    let phone_id = phone.node.device_id();
    for (name, kind) in [("Desktop", DeviceKind::Desktop), ("Pixel", DeviceKind::Phone)] {
        let old = device(name, kind).await;
        old.node.say_as_0_1_7(true);
        let uri = phone.node.pairing_start_qr().await.unwrap().to_uri();
        assert!(with_timeout("by code", old.node.pairing_join(&uri)).await.is_err());
        too_old(&mut phone).await;
        old.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
        assert!(with_timeout("nearby", old.node.pairing_start_nearby(phone_id)).await.is_err());
        too_old(&mut phone).await;
        assert!(old.node.paired_devices().unwrap().is_empty());
    }
    assert!(phone.node.paired_devices().unwrap().is_empty());
}

/// A paired PC goes back to an old version: the iPhone stops reconnecting to it and says
/// so, a try finds it still old, and after its update it works again.
#[tokio::test(flavor = "multi_thread")]
async fn a_paired_pc_that_went_back_to_an_old_version_is_left_alone() {
    let (pc, mut phone, pc_id, phone_id) = paired().await;
    phone.node.suspend(Duration::from_secs(2)).await;
    pc.node.say_as_0_1_7(true);
    drain(&mut phone);
    phone.node.resume().await;
    let word = |e: &NodeEvent| match e {
        NodeEvent::TooOldChanged { device, too_old } if *device == pc_id => Some(*too_old),
        _ => None,
    };
    assert!(wait_for(&mut phone, "too old", word).await);
    let row = shown(&phone, pc_id);
    assert!(row.too_old && !row.reconnect, "{row:?}");
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(phone.node.session_epoch(&pc_id).is_none() && pc.node.session_epoch(&phone_id).is_none());

    // Try again, with nothing changed on the PC.
    phone.node.set_reconnect(pc_id, true).unwrap();
    assert!(wait_for(&mut phone, "still too old", word).await);
    assert!(!shown(&phone, pc_id).reconnect);

    // The app is started again: it still knows, and leaves the PC alone.
    phone.node.shutdown().await;
    let TestDevice { node, dir, .. } = phone;
    drop(node);
    let mut phone = start_iphone_in(dir).await;
    assert!(shown(&phone, pc_id).too_old && !shown(&phone, pc_id).reconnect);

    pc.node.say_as_0_1_7(false);
    phone.node.set_reconnect(pc_id, true).unwrap();
    assert!(!wait_for(&mut phone, "updated", word).await);
    eventually("connected", || phone.node.session_epoch(&pc_id).is_some()).await;
    let row = shown(&phone, pc_id);
    assert!(!row.too_old && row.reconnect, "{row:?}");
}

/// `nectarlink` 0.1.7 as it was released, stopped when this goes.
struct Released(std::process::Child);

impl Drop for Released {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn released(dir: &TempDir) -> std::process::Command {
    let program = std::env::var_os("NECTARLINK_0_1_7").expect("NECTARLINK_0_1_7 names the 0.1.7 program");
    let mut command = std::process::Command::new(program);
    command.arg("--data-dir").arg(dir.path()).args(["--name", "Old PC", "--no-lan"]);
    if let Ok(log) = std::env::var("NECTARLINK_0_1_7_LOG") {
        command.args(["--log", &log]);
    }
    command.stdin(std::process::Stdio::null());
    command
}

/// The real 0.1.7, not this build pretending to be: an iPhone doesn't pair with it and it
/// keeps nothing, its code stays valid, and an Android phone of this version pairs and
/// connects with that code. 0.1.7 has never heard of any of this.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the 0.1.7 program in NECTARLINK_0_1_7, and NECTARLINK_LOOPBACK_ONLY=0 as it isn't on loopback"]
async fn the_released_0_1_7_is_too_old_for_an_iphone_and_not_for_an_android_phone() {
    use std::io::BufRead;

    let dir = tempfile::tempdir().unwrap();
    let mut old = Released(released(&dir).arg("pair").stdout(std::process::Stdio::piped()).spawn().unwrap());
    let mut lines = std::io::BufReader::new(old.0.stdout.take().unwrap()).lines();
    let link = with_timeout(
        "0.1.7 shows a link",
        tokio::task::spawn_blocking(move || {
            let link = lines.by_ref().map_while(Result::ok).find_map(|line| {
                let at = line.find("nectarlink://pair")?;
                Some(line[at..].trim_end_matches('"').to_owned())
            });
            // Whatever it says later has to go somewhere.
            std::thread::spawn(move || lines.for_each(drop));
            link.expect("a pairing link")
        }),
    )
    .await
    .unwrap();

    let mut phone = iphone().await;
    let result = with_timeout("join", phone.node.pairing_join(&link)).await;
    assert!(
        matches!(result, Err(Error::VersionTooOld { side: nectarlink_core::Side::Remote })),
        "{result:?}"
    );
    too_old(&mut phone).await;
    assert!(phone.node.paired_devices().unwrap().is_empty());
    assert!(old.0.try_wait().unwrap().is_none(), "0.1.7 still waits with the same code");

    let mut android = device("Pixel", DeviceKind::Phone).await;
    with_timeout("join", android.node.pairing_join(&link)).await.expect("0.1.7 pairs with an Android phone");
    let pc = android.node.paired_devices().unwrap().pop().expect("paired").id;
    // `pair` is done with the first connection, however short; `run` stays.
    eventually("0.1.7 is done pairing", || old.0.try_wait().unwrap().is_some()).await;
    assert!(old.0.wait().unwrap().success());
    drain(&mut android);
    let running = Released(released(&dir).arg("run").stdout(std::process::Stdio::null()).spawn().unwrap());
    wait_online(&mut android, pc).await;
    with_timeout("ring", android.node.ring(pc, true)).await.expect("0.1.7 answers");
    drop(running);

    let listed = released(&dir).args(["devices", "--wait", "0"]).output().unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    assert!(listed.contains("Pixel") && !listed.contains("iPhone"), "what 0.1.7 kept: {listed}");
}
