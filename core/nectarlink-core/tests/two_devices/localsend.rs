// SPDX-License-Identifier: MPL-2.0

use super::*;

async fn start_localsend_in(
    dir: TempDir,
    name: &'static str,
    kind: DeviceKind,
    port: Option<u16>,
) -> TestDevice {
    init_logging();
    let mut config = NodeConfig::new(dir.path(), info(name, kind), "0.0.1-test");
    config.lan_discovery = false;
    config.away_mode = false;
    match port {
        Some(port) => config.localsend_port = port,
        None => {
            config.localsend_port = 0;
            config.localsend_ephemeral_port = true;
        }
    }
    // Each test probes the peers it means to list. Over multicast it would
    // also list the nodes of every LocalSend test running beside it, all from
    // this computer's one LAN address: past eight there, the ones heard from
    // least recently are dropped, a test's own peer among them.
    config.localsend_multicast = false;
    config.key_protector = Some(Arc::new(PlainKeyProtector));
    config.capabilities = vec!["media.control".into()];
    let platform = Arc::new(RecordingPlatform::default());
    let node = Node::start(config, platform.clone()).await.expect("node starts");
    let events = node.events();
    TestDevice { node, events, platform, dir, name }
}

async fn wait_localsend_receiving(dev: &TestDevice) -> u16 {
    eventually("LocalSend receiving", || dev.node.localsend_receiving()).await;
    assert!(dev.node.localsend_receiving(), "{}: LocalSend server did not start receiving", dev.name);
    let port = dev.node.localsend_bound_port();
    assert_ne!(port, 0, "{}: LocalSend bound port must be non-zero", dev.name);
    port
}

#[tokio::test]
async fn localsend_is_off_by_default_and_persists_setting() {
    let dir = tempfile::tempdir().unwrap();
    let mut dev = start_localsend_in(dir, "PC", DeviceKind::Desktop, None).await;

    assert!(!dev.node.localsend_enabled());
    assert!(!dev.node.localsend_receiving());
    assert!(dev.node.localsend_peers().is_empty());

    dev.node.set_localsend_enabled(true).unwrap();
    wait_for(&mut dev, "localsend enabled event", |e| match e {
        NodeEvent::LocalSendChanged => Some(()),
        _ => None,
    })
    .await;
    assert!(dev.node.localsend_enabled());
    let _ = wait_localsend_receiving(&dev).await;

    let dir = dev.dir;
    dev.node.shutdown().await;

    let dev2 = start_localsend_in(dir, "PC", DeviceKind::Desktop, None).await;
    assert!(dev2.node.localsend_enabled(), "enabled state must persist across restarts");
    let _ = wait_localsend_receiving(&dev2).await;
    dev2.node.shutdown().await;
}

/// A command line that sends to one address needs LocalSend only while it runs.
#[tokio::test]
async fn localsend_used_for_now_is_off_at_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let dev = start_localsend_in(dir, "PC", DeviceKind::Desktop, None).await;
    dev.node.use_localsend_for_now();
    assert!(dev.node.localsend_enabled());
    let _ = wait_localsend_receiving(&dev).await;
    let dir = dev.dir;
    dev.node.shutdown().await;

    let again = start_localsend_in(dir, "PC", DeviceKind::Desktop, None).await;
    assert!(!again.node.localsend_enabled());
    again.node.shutdown().await;
}

/// Apps turn LocalSend on from their UI thread, outside the node's runtime.
#[tokio::test(flavor = "multi_thread")]
async fn localsend_turns_on_from_a_thread_outside_the_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let mut dev = start_localsend_in(dir, "PC", DeviceKind::Desktop, None).await;
    let node = dev.node.clone();
    std::thread::spawn(move || {
        node.set_localsend_enabled(true).unwrap();
        node.refresh_localsend();
    })
    .join()
    .expect("turning LocalSend on outside the runtime doesn't panic");
    let _ = wait_localsend_receiving(&dev).await;
    dev.node.set_localsend_enabled(false).unwrap();
    wait_for(&mut dev, "localsend changed event", |e| match e {
        NodeEvent::LocalSendChanged => Some(()),
        _ => None,
    })
    .await;
    dev.node.shutdown().await;
}

#[tokio::test]
async fn localsend_coexists_when_port_is_already_bound() {
    let occupied = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind occupied port");
    let port = occupied.local_addr().unwrap().port();

    let dir = tempfile::tempdir().unwrap();
    let dev = start_localsend_in(dir, "PC", DeviceKind::Desktop, Some(port)).await;
    dev.node.set_localsend_enabled(true).unwrap();
    // Nothing marks a server that stayed off: give the start time to (wrongly) bind.
    tokio::time::sleep(Duration::from_millis(150)).await;

    assert!(dev.node.localsend_enabled());
    assert!(
        !dev.node.localsend_receiving(),
        "when port is occupied by standalone LocalSend, NectarLink must leave receiving to it without failing"
    );

    dev.node.shutdown().await;
    drop(occupied);
}

/// A paired phone also answers LocalSend (NectarLink does). It isn't listed
/// as a LocalSend device nearby too, until it's unpaired.
#[tokio::test(flavor = "multi_thread")]
async fn a_paired_device_is_left_out_of_localsend_nearby() {
    let mut pc = start_localsend_in(tempfile::tempdir().unwrap(), "PC", DeviceKind::Desktop, None).await;
    let mut phone = start_localsend_in(tempfile::tempdir().unwrap(), "Pixel", DeviceKind::Phone, None).await;
    pc.node.set_localsend_enabled(true).unwrap();
    phone.node.set_localsend_enabled(true).unwrap();
    let phone_port = wait_localsend_receiving(&phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let found = pc.node.probe_localsend_peer("127.0.0.1", phone_port).await.expect("probe the phone");
    assert_eq!(found.alias, "Pixel");
    assert!(
        !pc.node.localsend_peers().iter().any(|p| p.id == found.id),
        "the paired phone is reached as itself, not listed again as LocalSend"
    );
    assert_eq!(pc.node.localsend_paired_hidden(), 1, "the apps can say why the phone isn't listed");

    pc.node.unpair(phone_id).await.unwrap();
    wait_for(&mut pc, "device removed", |e| matches!(e, NodeEvent::DeviceRemoved(_)).then_some(())).await;
    assert!(
        pc.node.localsend_peers().iter().any(|p| p.id == found.id),
        "once unpaired, it's a LocalSend device like any other"
    );
    assert_eq!(pc.node.localsend_paired_hidden(), 0);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Waits until `id` is off `dev`'s LocalSend list, asking the listed peers
/// whether they still answer each time round.
async fn wait_localsend_peer_gone(dev: &TestDevice, id: DeviceId) {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        dev.node.check_localsend_peers().await;
        if !dev.node.localsend_peers().iter().any(|p| p.id == id) {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{}: a peer that stopped answering stays listed",
            dev.name
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// A LocalSend peer that is quiet but still answers stays listed. Once it
/// stops answering (its LocalSend app closed), it drops off the list.
#[tokio::test(flavor = "multi_thread")]
async fn a_localsend_peer_stays_while_it_answers_and_drops_off_when_it_stops() {
    let pc = start_localsend_in(tempfile::tempdir().unwrap(), "PC", DeviceKind::Desktop, None).await;
    let phone = start_localsend_in(tempfile::tempdir().unwrap(), "Pixel", DeviceKind::Phone, None).await;
    pc.node.set_localsend_enabled(true).unwrap();
    phone.node.set_localsend_enabled(true).unwrap();
    let phone_port = wait_localsend_receiving(&phone).await;
    let found = pc.node.probe_localsend_peer("127.0.0.1", phone_port).await.expect("probe the phone");

    pc.node.check_localsend_peers().await;
    assert!(
        pc.node.localsend_peers().iter().any(|p| p.id == found.id),
        "a peer that answers when asked stays listed"
    );

    phone.node.shutdown().await;
    wait_localsend_peer_gone(&pc, found.id).await;
    pc.node.shutdown().await;
}

/// A listed peer that showed its certificate keeps its address and name when a
/// request only says it has others. When it really moves, it's found there.
#[tokio::test(flavor = "multi_thread")]
async fn a_proven_localsend_peer_moves_only_once_it_answers_at_the_new_address() {
    let (pc, pc_port) = start_receiving_localsend().await;
    let phone = start_localsend_in(tempfile::tempdir().unwrap(), "Pixel", DeviceKind::Phone, None).await;
    phone.node.set_localsend_enabled(true).unwrap();
    let phone_port = wait_localsend_receiving(&phone).await;
    let found = pc.node.probe_localsend_peer("127.0.0.1", phone_port).await.expect("probe the phone");
    let listed = || pc.node.localsend_peers().into_iter().find(|p| p.id == found.id).expect("still listed");

    // Something else on another port says it's the phone. It's asked, and can't show the
    // phone's certificate.
    let other = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let says = serde_json::json!({
        "alias": "Another name", "version": "2.1", "deviceType": "mobile", "fingerprint": found.fingerprint,
        "port": other.local_addr().unwrap().port(), "protocol": "https", "download": false,
    });
    let body = serde_json::to_vec(&says).unwrap();
    let (status, _) = localsend_request(pc_port, "POST", "/api/localsend/v2/register", &body).await;
    assert_eq!(status, 200);
    let (asked, _) = tokio::time::timeout(WAIT, other.accept()).await.expect("asked there").unwrap();
    drop(asked);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!((listed().alias.as_str(), listed().port), ("Pixel", phone_port));

    // The phone itself comes back elsewhere, with a new name, and says so.
    let dir = phone.dir;
    phone.node.shutdown().await;
    let phone = start_localsend_in(dir, "Pixel 9", DeviceKind::Phone, None).await;
    let new_port = wait_localsend_receiving(&phone).await;
    assert_ne!(new_port, phone_port);
    phone.node.probe_localsend_peer("127.0.0.1", pc_port).await.expect("the phone finds the PC");
    eventually("the phone is listed where it is now", || {
        (listed().alias.as_str(), listed().port) == ("Pixel 9", new_port)
    })
    .await;
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A LocalSend server over plain HTTP that answers while `answering` is set.
/// After that it takes each connection and never says a word, as a port left
/// open by an app that is gone does.
async fn start_silent_localsend(answering: Arc<std::sync::atomic::AtomicBool>) -> u16 {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut held = Vec::new();
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            if answering.load(std::sync::atomic::Ordering::SeqCst) {
                tokio::spawn(answer_localsend_info(tcp, port));
            } else {
                held.push(tcp);
            }
        }
    });
    port
}

/// Reads one HTTP request and answers with this server's LocalSend info.
/// A TLS hello is dropped at once, so the client goes on to plain HTTP.
async fn answer_localsend_info(mut tcp: tokio::net::TcpStream, port: u16) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let Ok(n) = tcp.read(&mut chunk).await else { return };
        if n == 0 || (buf.is_empty() && chunk[0] == 0x16) {
            return;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_ascii_lowercase();
    let length: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    while buf.len() < head_end + length {
        let Ok(n) = tcp.read(&mut chunk).await else { return };
        if n == 0 {
            return;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = serde_json::json!({
        "alias": "Silent", "version": "2.1", "deviceType": "desktop",
        "fingerprint": "silent-fp", "port": port, "protocol": "http", "download": false,
    })
    .to_string();
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = tcp.write_all(response.as_bytes()).await;
    let _ = tcp.shutdown().await;
}

/// A listed peer whose port still takes connections but never answers (the
/// app behind it is gone) drops off when checked, within the check's own
/// time limit rather than after every read timeout runs out.
#[tokio::test(flavor = "multi_thread")]
async fn a_localsend_peer_that_takes_connections_but_never_answers_drops_off() {
    let pc = start_localsend_in(tempfile::tempdir().unwrap(), "PC", DeviceKind::Desktop, None).await;
    pc.node.set_localsend_enabled(true).unwrap();
    let _ = wait_localsend_receiving(&pc).await;
    let answering = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let port = start_silent_localsend(answering.clone()).await;
    let found = pc.node.probe_localsend_peer("127.0.0.1", port).await.expect("probe the server");
    assert_eq!(found.protocol, "http");
    assert!(pc.node.localsend_peers().iter().any(|p| p.id == found.id));

    answering.store(false, std::sync::atomic::Ordering::SeqCst);
    tokio::time::timeout(WAIT, pc.node.check_localsend_peers())
        .await
        .expect("a check of a silent peer ends within its time limit");
    assert!(
        !pc.node.localsend_peers().iter().any(|p| p.id == found.id),
        "a peer that never answers drops off the list"
    );
    pc.node.shutdown().await;
}

/// A probe that gets its answer after LocalSend was turned off doesn't bring
/// the peer back to the list that turning it off cleared.
#[tokio::test(flavor = "multi_thread")]
async fn a_probe_answered_after_localsend_is_off_lists_nothing() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let pc = start_localsend_in(tempfile::tempdir().unwrap(), "PC", DeviceKind::Desktop, None).await;
    pc.node.set_localsend_enabled(true).unwrap();
    let _ = wait_localsend_receiving(&pc).await;

    // Plain HTTP only. It reads the request, says so, and answers once let go.
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (asked_tx, asked) = tokio::sync::oneshot::channel::<()>();
    let (answer, answer_rx) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        let (mut asked_tx, mut answer_rx) = (Some(asked_tx), Some(answer_rx));
        loop {
            let Ok((mut tcp, _)) = listener.accept().await else { return };
            // The whole request, so closing doesn't reset the connection
            // under the answer.
            let (mut buf, mut chunk) = (Vec::new(), [0u8; 4096]);
            let mut whole = None;
            while whole.is_none_or(|len| buf.len() < len) {
                let Ok(n) = tcp.read(&mut chunk).await else { break };
                if n == 0 || (buf.is_empty() && chunk[0] == 0x16) {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if whole.is_none()
                    && let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                    let length: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0);
                    whole = Some(end + 4 + length);
                }
            }
            if whole.is_none_or(|len| buf.len() < len) {
                continue;
            }
            let (Some(asked_tx), Some(answer_rx)) = (asked_tx.take(), answer_rx.take()) else { return };
            let _ = asked_tx.send(());
            let _ = answer_rx.await;
            let body = serde_json::json!({
                "alias": "Late", "version": "2.1", "deviceType": "desktop",
                "fingerprint": "late-fp", "port": port, "protocol": "http", "download": false,
            })
            .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = tcp.write_all(response.as_bytes()).await;
            let _ = tcp.shutdown().await;
        }
    });

    let probe = tokio::spawn({
        let node = pc.node.clone();
        async move { node.probe_localsend_peer("127.0.0.1", port).await }
    });
    with_timeout("the probe's request", asked).await.unwrap();
    pc.node.set_localsend_enabled(false).unwrap();
    assert!(pc.node.localsend_peers().is_empty());

    answer.send(()).unwrap();
    let late = with_timeout("the late answer", probe).await.unwrap().expect("the peer answered");
    assert!(
        !pc.node.localsend_peers().iter().any(|p| p.id == late.id),
        "a peer that answered after LocalSend was turned off is listed: {:?}",
        pc.node.localsend_peers()
    );
    pc.node.shutdown().await;
}

/// A send that can't reach a listed LocalSend peer checks it, and a peer
/// that doesn't answer drops off the list instead of failing again.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_that_cant_reach_a_localsend_peer_drops_it_off_the_list() {
    let mut pc = start_localsend_in(tempfile::tempdir().unwrap(), "PC", DeviceKind::Desktop, None).await;
    let phone = start_localsend_in(tempfile::tempdir().unwrap(), "Pixel", DeviceKind::Phone, None).await;
    pc.node.set_localsend_enabled(true).unwrap();
    phone.node.set_localsend_enabled(true).unwrap();
    let phone_port = wait_localsend_receiving(&phone).await;
    let found = pc.node.probe_localsend_peer("127.0.0.1", phone_port).await.expect("probe the phone");
    phone.node.shutdown().await;

    let file = pc.dir.path().join("note.txt");
    std::fs::write(&file, b"hello").unwrap();
    let id = pc
        .node
        .send_files(
            found.id,
            vec![OutgoingFile { name: "note.txt".into(), folder: None, source: FileSource::Path(file) }],
        )
        .await
        .expect("start the send");
    wait_for(&mut pc, "the send fails", |e| match e {
        NodeEvent::Transfer(t) if t.id == id => {
            (t.state == TransferState::Failed(TransferFailure::Unreachable)).then_some(())
        }
        _ => None,
    })
    .await;
    // No periodic check here: the failed send is what drops it.
    eventually("the unreachable peer drops off", || {
        !pc.node.localsend_peers().iter().any(|p| p.id == found.id)
    })
    .await;
    pc.node.shutdown().await;
}

#[tokio::test]
async fn localsend_discovers_peer_requires_accept_and_transfers_files_over_https() {
    let mut sender =
        start_localsend_in(tempfile::tempdir().unwrap(), "Phone Sender", DeviceKind::Phone, None).await;
    let mut receiver =
        start_localsend_in(tempfile::tempdir().unwrap(), "PC Receiver", DeviceKind::Desktop, None).await;

    sender.node.set_localsend_enabled(true).unwrap();
    receiver.node.set_localsend_enabled(true).unwrap();
    let receiver_port = wait_localsend_receiving(&receiver).await;

    let peer = sender
        .node
        .probe_localsend_peer("127.0.0.1", receiver_port)
        .await
        .expect("probe receiver over HTTPS");
    assert_eq!(peer.alias, "PC Receiver");
    assert_eq!(peer.port, receiver_port);
    assert_eq!(peer.protocol, "https");
    assert_eq!(peer.device_type, "desktop");
    assert!(sender.node.localsend_peers().iter().any(|p| p.id == peer.id));

    let src_dir = sender.dir.path().join("src_files");
    std::fs::create_dir_all(src_dir.join("sub")).unwrap();
    let file_a = src_dir.join("notes.txt");
    let file_b = src_dir.join("sub").join("hello.txt");
    std::fs::write(&file_a, b"LocalSend interop over HTTPS!").unwrap();
    std::fs::write(&file_b, b"Nested folder payload").unwrap();

    let out_id = sender
        .node
        .send_files(
            peer.id,
            vec![
                OutgoingFile { name: "notes.txt".into(), folder: None, source: FileSource::Path(file_a) },
                OutgoingFile {
                    name: "hello.txt".into(),
                    folder: Some("sub".into()),
                    source: FileSource::Path(file_b),
                },
            ],
        )
        .await
        .expect("start LocalSend upload");

    let req: Transfer = wait_for(&mut receiver, "incoming LocalSend transfer request", |e| match e {
        NodeEvent::Transfer(t)
            if t.direction == Direction::Incoming && t.state == TransferState::Requested =>
        {
            Some(t.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!(req.files, 2);
    assert!(
        !receiver.dir.path().join("received").join("notes.txt").exists(),
        "unpaired LocalSend transfer must wait for user acceptance before writing files"
    );

    receiver.node.accept_transfer(&req.id);

    wait_for(&mut sender, "sender LocalSend transfer done", |e| match e {
        NodeEvent::Transfer(t) if t.id == out_id && matches!(t.state, TransferState::Done { .. }) => Some(()),
        _ => None,
    })
    .await;
    wait_for(&mut receiver, "receiver LocalSend transfer done", |e| match e {
        NodeEvent::Transfer(t) if t.id == req.id && matches!(t.state, TransferState::Done { .. }) => Some(()),
        _ => None,
    })
    .await;

    let dl_a = receiver.dir.path().join("received").join("notes.txt");
    let dl_b = receiver.dir.path().join("received").join("sub").join("hello.txt");
    assert_eq!(std::fs::read(&dl_a).unwrap(), b"LocalSend interop over HTTPS!");
    assert_eq!(std::fs::read(&dl_b).unwrap(), b"Nested folder payload");

    assert!(
        !sender
            .node
            .timeline_page(&nectarlink_core::timeline::TimelineQuery::default())
            .unwrap()
            .entries
            .is_empty()
    );
    assert!(
        !receiver
            .node
            .timeline_page(&nectarlink_core::timeline::TimelineQuery::default())
            .unwrap()
            .entries
            .is_empty()
    );

    sender.node.shutdown().await;
    receiver.node.shutdown().await;
}

/// One HTTP/1.1 request over plain TCP to a LocalSend server, as a LocalSend
/// sender would send it; returns the status and the body.
async fn localsend_request(port: u16, method: &str, target: &str, body: &[u8]) -> (u16, Vec<u8>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "{method} {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    tcp.write_all(head.as_bytes()).await.unwrap();
    tcp.write_all(body).await.unwrap();
    let mut out = Vec::new();
    let _ = tcp.read_to_end(&mut out).await;
    let text = String::from_utf8_lossy(&out);
    let status = text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").map_or(out.len(), |i| i + 4);
    (status, out[split..].to_vec())
}

fn localsend_offer(files: &[(&str, &str, &str, u64)]) -> Vec<u8> {
    let files: serde_json::Map<String, serde_json::Value> = files
        .iter()
        .map(|(key, id, name, size)| {
            (
                (*key).to_owned(),
                serde_json::json!({ "id": id, "fileName": name, "size": size, "fileType": "text/plain" }),
            )
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "info": { "alias": "Raw sender", "version": "2.1", "deviceType": "mobile", "fingerprint": "raw-sender-fp", "port": 1, "protocol": "http" },
        "files": files,
    }))
    .unwrap()
}

fn part_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(part_files(&path));
        } else if path.extension().is_some_and(|e| e == "part") {
            found.push(path);
        }
    }
    found
}

/// A sender that offers duplicate file ids is refused; one that sends one of
/// two files and cancels leaves that file, a timeline entry saying it only
/// partly arrived, no staged parts, and no session (#72 audit).
#[tokio::test]
async fn localsend_refuses_duplicate_ids_and_records_a_cancelled_partial_delivery() {
    let mut receiver =
        start_localsend_in(tempfile::tempdir().unwrap(), "PC Receiver", DeviceKind::Desktop, None).await;
    receiver.node.set_localsend_enabled(true).unwrap();
    let port = wait_localsend_receiving(&receiver).await;

    let (status, _) = localsend_request(
        port,
        "POST",
        "/api/localsend/v2/prepare-upload",
        &localsend_offer(&[("a", "same", "a.txt", 5), ("b", "same", "b.txt", 5)]),
    )
    .await;
    assert_eq!(status, 400, "two files with one id could never both arrive");

    let offer = localsend_offer(&[("f1", "f1", "first.txt", 5), ("f2", "f2", "second.txt", 6)]);
    let prepare = tokio::spawn(async move {
        localsend_request(port, "POST", "/api/localsend/v2/prepare-upload", &offer).await
    });
    let req: Transfer = wait_for(&mut receiver, "offer", |e| match e {
        NodeEvent::Transfer(t) if t.state == TransferState::Requested => Some(t.clone()),
        _ => None,
    })
    .await;
    receiver.node.accept_transfer(&req.id);
    let (status, body) = with_timeout("prepare-upload", prepare).await.unwrap();
    assert_eq!(status, 200);
    let answer: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let session = answer["sessionId"].as_str().unwrap().to_owned();
    let token = answer["files"]["f1"].as_str().unwrap().to_owned();

    let (status, _) = localsend_request(
        port,
        "POST",
        &format!("/api/localsend/v2/upload?sessionId={session}&fileId=f1&token={token}"),
        b"hello",
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = localsend_request(
        port,
        "POST",
        &format!("/api/localsend/v2/upload?sessionId={session}&fileId=f1&token={token}"),
        b"again",
    )
    .await;
    assert_eq!(status, 403, "a file that arrived isn't uploaded twice");

    let (status, _) =
        localsend_request(port, "POST", &format!("/api/localsend/v2/cancel?sessionId={session}"), b"").await;
    assert_eq!(status, 200);
    wait_for(&mut receiver, "cancelled", |e| match e {
        NodeEvent::Transfer(t) if t.id == req.id && t.state == TransferState::Cancelled => Some(()),
        _ => None,
    })
    .await;

    let saved = receiver.dir.path().join("received").join("first.txt");
    assert_eq!(std::fs::read(&saved).unwrap(), b"hello", "what arrived is kept");
    let entries =
        receiver.node.timeline_page(&nectarlink_core::timeline::TimelineQuery::default()).unwrap().entries;
    assert!(
        entries.iter().any(|e| e.detail.contains("1 of 2 files") && e.target.contains("first.txt")),
        "{:?}",
        entries.iter().map(|e| &e.detail).collect::<Vec<_>>()
    );
    assert!(part_files(receiver.dir.path()).is_empty(), "no staged parts are left");
    let (status, _) = localsend_request(
        port,
        "POST",
        &format!("/api/localsend/v2/upload?sessionId={session}&fileId=f2&token=x"),
        b"second",
    )
    .await;
    assert_eq!(status, 404, "the session is gone");

    receiver.node.shutdown().await;
}

async fn start_receiving_localsend() -> (TestDevice, u16) {
    let receiver =
        start_localsend_in(tempfile::tempdir().unwrap(), "PC Receiver", DeviceKind::Desktop, None).await;
    receiver.node.set_localsend_enabled(true).unwrap();
    let port = wait_localsend_receiving(&receiver).await;
    (receiver, port)
}

/// Cancelling a receive that was accepted but hasn't started uploading ends
/// it at once: no upload runs to notice the cancel (SEC-09).
#[tokio::test]
async fn localsend_cancelling_an_accepted_idle_receive_ends_it() {
    let (mut receiver, port) = start_receiving_localsend().await;
    let offer = localsend_offer(&[("f1", "f1", "first.txt", 5)]);
    let prepare = tokio::spawn(async move {
        localsend_request(port, "POST", "/api/localsend/v2/prepare-upload", &offer).await
    });
    let req: Transfer = wait_for(&mut receiver, "offer", |e| match e {
        NodeEvent::Transfer(t) if t.state == TransferState::Requested => Some(t.clone()),
        _ => None,
    })
    .await;
    receiver.node.accept_transfer(&req.id);
    let (status, body) = with_timeout("prepare-upload", prepare).await.unwrap();
    assert_eq!(status, 200);
    let answer: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let session = answer["sessionId"].as_str().unwrap().to_owned();
    let token = answer["files"]["f1"].as_str().unwrap().to_owned();
    wait_for(&mut receiver, "running", |e| match e {
        NodeEvent::Transfer(t) if t.id == req.id && t.state == TransferState::Running => Some(()),
        _ => None,
    })
    .await;

    receiver.node.cancel_transfer(&req.id);
    wait_for(&mut receiver, "cancelled", |e| match e {
        NodeEvent::Transfer(t) if t.id == req.id && t.state == TransferState::Cancelled => Some(()),
        _ => None,
    })
    .await;
    let (status, _) = localsend_request(
        port,
        "POST",
        &format!("/api/localsend/v2/upload?sessionId={session}&fileId=f1&token={token}"),
        b"hello",
    )
    .await;
    assert_eq!(status, 404, "the session is gone");
    assert!(!receiver.dir.path().join("received").join("first.txt").exists());
    receiver.node.shutdown().await;
}

/// A sender that gives up while the question is on screen just closes the connection.
#[tokio::test]
async fn an_offer_goes_away_when_its_sender_does() {
    let (mut receiver, port) = start_receiving_localsend().await;
    let offer = localsend_offer(&[("f1", "f1", "first.txt", 5)]);
    let sender = tokio::spawn(async move {
        localsend_request(port, "POST", "/api/localsend/v2/prepare-upload", &offer).await
    });
    let req: Transfer = wait_for(&mut receiver, "offer", |e| match e {
        NodeEvent::Transfer(t) if t.state == TransferState::Requested => Some(t.clone()),
        _ => None,
    })
    .await;
    sender.abort();
    wait_for(&mut receiver, "the offer is gone", |e| match e {
        NodeEvent::Transfer(t) if t.id == req.id && t.state == TransferState::Cancelled => Some(()),
        _ => None,
    })
    .await;
    receiver.node.shutdown().await;
}

/// One of the files breaks off: the rest still arrive, and it says what came.
#[tokio::test]
async fn a_broken_file_does_not_end_the_others() {
    use tokio::io::AsyncWriteExt;
    let (mut receiver, port) = start_receiving_localsend().await;
    let offer = localsend_offer(&[("f1", "f1", "first.txt", 5), ("f2", "f2", "second.txt", 6)]);
    let prepare = tokio::spawn(async move {
        localsend_request(port, "POST", "/api/localsend/v2/prepare-upload", &offer).await
    });
    let req: Transfer = wait_for(&mut receiver, "offer", |e| match e {
        NodeEvent::Transfer(t) if t.state == TransferState::Requested => Some(t.clone()),
        _ => None,
    })
    .await;
    receiver.node.accept_transfer(&req.id);
    let (_, body) = with_timeout("prepare-upload", prepare).await.unwrap();
    let answer: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let session = answer["sessionId"].as_str().unwrap().to_owned();
    let target = |file: &str| {
        let token = answer["files"][file].as_str().unwrap();
        format!("/api/localsend/v2/upload?sessionId={session}&fileId={file}&token={token}")
    };

    let mut cut = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head =
        format!("POST {} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 5\r\n\r\nhe", target("f1"));
    cut.write_all(head.as_bytes()).await.unwrap();
    cut.shutdown().await.unwrap();
    let mut answered = Vec::new();
    let _ = tokio::io::AsyncReadExt::read_to_end(&mut cut, &mut answered).await;
    assert!(answered.starts_with(b"HTTP/1.1 500"));

    let (status, _) = localsend_request(port, "POST", &target("f2"), b"second").await;
    assert_eq!(status, 200, "the other one is still welcome");
    wait_for(&mut receiver, "ended, with one missing", |e| match e {
        NodeEvent::Transfer(t) if t.id == req.id && matches!(t.state, TransferState::Failed(_)) => Some(()),
        _ => None,
    })
    .await;
    let received = receiver.dir.path().join("received");
    assert_eq!(std::fs::read(received.join("second.txt")).unwrap(), b"second");
    assert!(!received.join("first.txt").exists());
    assert!(part_files(receiver.dir.path()).is_empty());
    receiver.node.shutdown().await;
}

/// Its LocalSend has encryption turned off: nothing goes there before the user agreed,
/// and what they agreed to is one send.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_does_not_encrypt_is_asked_about_each_time() {
    let pc = start_localsend_in(tempfile::tempdir().unwrap(), "PC", DeviceKind::Desktop, None).await;
    pc.node.set_localsend_enabled(true).unwrap();
    let port = start_silent_localsend(Arc::new(std::sync::atomic::AtomicBool::new(true))).await;
    let peer = pc.node.probe_localsend_peer("127.0.0.1", port).await.expect("found");
    assert_eq!(peer.protocol, "http");
    let file = pc.dir.path().join("note.txt");
    std::fs::write(&file, b"hello").unwrap();
    let send = || {
        let source = FileSource::Path(file.clone());
        pc.node.send_files(peer.id, vec![OutgoingFile { name: "note.txt".into(), folder: None, source }])
    };
    assert!(matches!(send().await, Err(Error::Unencrypted)));
    pc.node.localsend_allow_unencrypted(peer.id);
    assert!(send().await.is_ok());
    assert!(matches!(send().await, Err(Error::Unencrypted)), "asked again for the next one");
    pc.node.shutdown().await;
}

/// One address can't stack up prompts: past two waiting for an answer, it's
/// told to try later (SEC-06).
#[tokio::test]
async fn localsend_limits_waiting_prompts_per_sender() {
    let (mut receiver, port) = start_receiving_localsend().await;
    let mut waiting = Vec::new();
    for n in 0..2 {
        let offer = localsend_offer(&[("f", "f", &format!("{n}.txt"), 5)]);
        waiting.push(tokio::spawn(async move {
            localsend_request(port, "POST", "/api/localsend/v2/prepare-upload", &offer).await
        }));
        wait_for(&mut receiver, "offer", |e| match e {
            NodeEvent::Transfer(t) if t.state == TransferState::Requested => Some(()),
            _ => None,
        })
        .await;
    }
    let offer = localsend_offer(&[("f", "f", "third.txt", 5)]);
    let (status, _) = localsend_request(port, "POST", "/api/localsend/v2/prepare-upload", &offer).await;
    assert_eq!(status, 429);
    receiver.node.shutdown().await;
    for prompt in waiting {
        prompt.abort();
    }
}

#[tokio::test]
async fn localsend_declining_transfer_returns_denied_to_sender() {
    let mut sender =
        start_localsend_in(tempfile::tempdir().unwrap(), "Phone Sender", DeviceKind::Phone, None).await;
    let mut receiver =
        start_localsend_in(tempfile::tempdir().unwrap(), "PC Receiver", DeviceKind::Desktop, None).await;

    sender.node.set_localsend_enabled(true).unwrap();
    receiver.node.set_localsend_enabled(true).unwrap();
    let receiver_port = wait_localsend_receiving(&receiver).await;

    let peer = sender.node.probe_localsend_peer("127.0.0.1", receiver_port).await.unwrap();

    let file_a = sender.dir.path().join("reject_me.txt");
    std::fs::write(&file_a, b"do not accept").unwrap();

    let out_id = sender
        .node
        .send_files(
            peer.id,
            vec![OutgoingFile {
                name: "reject_me.txt".into(),
                folder: None,
                source: FileSource::Path(file_a),
            }],
        )
        .await
        .unwrap();

    let req: Transfer = wait_for(&mut receiver, "incoming LocalSend transfer request", |e| match e {
        NodeEvent::Transfer(t)
            if t.direction == Direction::Incoming && t.state == TransferState::Requested =>
        {
            Some(t.clone())
        }
        _ => None,
    })
    .await;

    receiver.node.cancel_transfer(&req.id);

    wait_for(&mut sender, "sender sees Denied failure", |e| match e {
        NodeEvent::Transfer(t)
            if t.id == out_id && t.state == TransferState::Failed(TransferFailure::Denied) =>
        {
            Some(())
        }
        _ => None,
    })
    .await;

    assert!(!receiver.dir.path().join("received").join("reject_me.txt").exists());

    sender.node.shutdown().await;
    receiver.node.shutdown().await;
}
