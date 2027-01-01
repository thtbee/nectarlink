// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::identity::{LateKeyProtector, PlainKeyProtector};

#[tokio::test]
async fn self_signed_cert_completes_tls_handshake_and_matches_fingerprint() {
    let id = generate_self_signed_identity().unwrap();
    assert_eq!(id.fingerprint.len(), 64);

    let server_cfg = Arc::new(build_server_tls_config(&id).unwrap());
    let client_cfg = Arc::new(build_client_tls_config().unwrap());

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();

    let acceptor = TlsAcceptor::from(server_cfg);
    let server_task = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut tls = acceptor.accept(tcp).await.unwrap();
        let mut buf = [0u8; 4];
        tls.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"ping");
        tls.write_all(b"pong").await.unwrap();
        tls.flush().await.unwrap();
    });

    let tcp = TcpStream::connect(addr).await.unwrap();
    let connector = TlsConnector::from(client_cfg);
    let domain = ServerName::try_from("localsend.org").unwrap();
    let client_tls = connector.connect(domain, tcp).await.unwrap();
    let mut client_tls = ClientStream::Tls(Box::new(client_tls));
    assert_eq!(client_tls.peer_fingerprint().as_deref(), Some(id.fingerprint.as_str()));
    assert!(client_tls.has_fingerprint(&id.fingerprint.to_ascii_uppercase()));
    // Another device's fingerprint, announced from this address, doesn't match.
    assert!(!client_tls.has_fingerprint(&"ab".repeat(32)));
    assert!(!client_tls.has_fingerprint(""));

    client_tls.write_all(b"ping").await.unwrap();
    let mut reply = [0u8; 4];
    client_tls.read_exact(&mut reply).await.unwrap();
    assert_eq!(&reply, b"pong");
    server_task.await.unwrap();
}

/// The key exchange a client with `client` gets from our server.
async fn negotiated_group(client: ClientConfig) -> rustls::NamedGroup {
    let id = generate_self_signed_identity().unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(build_server_tls_config(&id).unwrap()));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut tls = acceptor.accept(tcp).await.unwrap();
        tls.write_all(b"k").await.unwrap();
        tls.flush().await.unwrap();
    });
    let tcp = TcpStream::connect(addr).await.unwrap();
    let mut tls = TlsConnector::from(Arc::new(client))
        .connect(ServerName::try_from("localsend.org").unwrap(), tcp)
        .await
        .unwrap();
    let mut byte = [0u8; 1];
    tls.read_exact(&mut byte).await.unwrap();
    server.await.unwrap();
    tls.get_ref().1.negotiated_key_exchange_group().unwrap().name()
}

// Two NectarLinks agree on the hybrid post-quantum key exchange; another
// LocalSend app without it still connects with a classical one.
#[tokio::test]
async fn localsend_prefers_the_hybrid_key_exchange_and_falls_back() {
    assert_eq!(
        negotiated_group(build_client_tls_config().unwrap()).await,
        rustls::NamedGroup::X25519MLKEM768
    );

    let mut classical = rustls::crypto::aws_lc_rs::default_provider();
    classical.kx_groups = vec![rustls::crypto::aws_lc_rs::kx_group::X25519];
    let classical = Arc::new(classical);
    let client = ClientConfig::builder_with_provider(classical.clone())
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(LocalSendCertVerifier(classical)))
        .with_no_client_auth();
    assert_eq!(negotiated_group(client).await, rustls::NamedGroup::X25519);
}

#[test]
fn persists_identity_and_enabled_flag_encrypted_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let state1 =
        LocalSendState::open(dir.path(), Arc::new(PlainKeyProtector), LOCALSEND_DEFAULT_PORT).unwrap();
    assert!(!state1.enabled());
    let fp1 = state1.identity.fingerprint.clone();

    let state2 =
        LocalSendState::open(dir.path(), Arc::new(PlainKeyProtector), LOCALSEND_DEFAULT_PORT).unwrap();
    assert_eq!(state2.identity.fingerprint, fp1);

    // A key store came later (a keyring on Linux): the same identity, sealed now.
    let state3 =
        LocalSendState::open(dir.path(), Arc::new(LateKeyProtector), LOCALSEND_DEFAULT_PORT).unwrap();
    assert_eq!(state3.identity.fingerprint, fp1);
    assert!(LateKeyProtector.is_sealed(&fs::read(dir.path().join(STATE_FILE)).unwrap()));
    let state4 =
        LocalSendState::open(dir.path(), Arc::new(LateKeyProtector), LOCALSEND_DEFAULT_PORT).unwrap();
    assert_eq!(state4.identity.fingerprint, fp1);
}

#[tokio::test]
async fn fuzz_localsend_http_parser_and_dtos_10k() {
    let mut seed = 0x7F4A_7C15_9E37_79B9u64;
    let mut next_u64 = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };

    let mut buf = Vec::with_capacity(512);
    for i in 0..10_000usize {
        let len = (next_u64() as usize) % 256;
        buf.clear();
        for _ in 0..len {
            buf.push((next_u64() & 0xFF) as u8);
        }

        // Mix structured HTTP headers, chunked bodies, and JSON payloads with random bytes.
        match i % 6 {
            0 => {
                let cl = next_u64() % 64;
                let mut req = format!(
                    "POST /api/localsend/v2/prepare-upload?sessionId=abc&fileId=1 HTTP/1.1\r\nContent-Length: {cl}\r\n\r\n"
                )
                .into_bytes();
                req.extend_from_slice(&buf);
                buf = req;
            }
            1 => {
                let chunk_len = buf.len().min(32);
                let mut req = format!(
                    "POST /api/localsend/v2/upload HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{chunk_len:x};ext=1\r\n"
                )
                .into_bytes();
                req.extend_from_slice(&buf[..chunk_len]);
                req.extend_from_slice(b"\r\n0\r\n\r\n");
                buf = req;
            }
            2 => {
                // Ensure header terminator exists so read_http_head reaches header line parsing.
                buf.extend_from_slice(b"\r\n\r\n");
            }
            _ => {}
        }

        let mut reader = buf.as_slice();
        if let Ok(head) = read_http_head(&mut reader).await {
            // Only read body if content_length is small or chunked, to keep 10k iterations fast.
            if head.chunked || head.content_length.unwrap_or(0) <= 4096 {
                let _ = read_http_body(&mut reader, &head).await;
            }
        }

        let mut empty_stream: &[u8] = &[];
        let _ = read_chunked_vec(&mut empty_stream, &buf, 1024).await;

        // Fuzz DTO deserialization and path/query helpers.
        let _ = serde_json::from_slice::<MulticastDto>(&buf);
        let _ = serde_json::from_slice::<InfoDto>(&buf);
        let _ = serde_json::from_slice::<FileDto>(&buf);
        let _ = serde_json::from_slice::<PrepareUploadRequestDto>(&buf);
        let _ = serde_json::from_slice::<PrepareUploadResponseDto>(&buf);
        let _ = serde_json::from_slice::<StoredLocalSendState>(&buf);

        let s = String::from_utf8_lossy(&buf);
        let _ = parse_query(&s);
        let (folder, file_name) = split_localsend_file_name(&s);
        assert!(!file_name.is_empty());
        assert_ne!(file_name, ".");
        assert_ne!(file_name, "..");
        assert!(!file_name.contains('/') && !file_name.contains('\\'));
        if let Some(ref f) = folder {
            assert!(!f.split('/').any(|seg| seg.is_empty() || seg == "." || seg == ".."));
        }
        let _ = guess_mime(&file_name);
        let _ = peer_device_id(&s, "192.168.1.42", 53317);
    }
}

fn upload_head(content_length: Option<u64>, chunked: bool) -> HttpHead {
    HttpHead {
        method: "POST".into(),
        target: "/api/localsend/v2/upload".into(),
        content_length,
        chunked,
        prefetched_body: Vec::new(),
        from_browser: false,
    }
}

/// Streams `body` for an offer of `offered` bytes; returns the result and what was saved.
async fn stream_upload(head: HttpHead, body: &[u8], offered: u64) -> (Result<(), TransferState>, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("0.part");
    let mut out = tokio::fs::File::create(&path).await.unwrap();
    let mut stream = body;
    let res =
        stream_body_to_file(&mut stream, &head, &mut out, offered, &CancellationToken::new(), |_| {}).await;
    out.flush().await.unwrap();
    drop(out);
    (res, std::fs::read(&path).unwrap())
}

#[tokio::test]
async fn upload_must_match_the_offered_size() {
    let (res, saved) = stream_upload(upload_head(Some(5), false), b"hello", 5).await;
    assert!(res.is_ok());
    assert_eq!(saved, b"hello");

    // A Content-Length above (or below) what the user accepted is refused before anything is written.
    let (res, saved) = stream_upload(upload_head(Some(1 << 30), false), b"hello", 5).await;
    assert!(res.is_err());
    assert!(saved.is_empty());
    let (res, _) = stream_upload(upload_head(Some(3), false), b"hel", 5).await;
    assert!(res.is_err());

    // A body that ends early fails.
    let (res, _) = stream_upload(upload_head(None, false), b"hel", 5).await;
    assert!(res.is_err());
}

#[tokio::test]
async fn chunked_upload_stops_each_read_at_the_current_chunk() {
    let mut body = Vec::new();
    let mut expected = Vec::new();
    for (len, byte) in [(UPLOAD_CHUNK * 2 + 1, b'a'), (9500, b'b'), (UPLOAD_CHUNK + 13, b'c')] {
        body.extend_from_slice(format!("{len:x}\r\n").as_bytes());
        body.resize(body.len() + len, byte);
        body.extend_from_slice(b"\r\n");
        expected.resize(expected.len() + len, byte);
    }
    body.extend_from_slice(b"0\r\n\r\n");
    let (result, saved) = stream_upload(upload_head(None, true), &body, expected.len() as u64).await;
    assert!(result.is_ok());
    assert_eq!(saved, expected);
}

#[tokio::test]
async fn chunked_upload_must_match_the_offered_size() {
    let (res, saved) = stream_upload(upload_head(None, true), b"3\r\nhel\r\n2\r\nlo\r\n0\r\n\r\n", 5).await;
    assert!(res.is_ok());
    assert_eq!(saved, b"hello");

    // More than offered: refused at the chunk that goes over, before writing it.
    let (res, saved) =
        stream_upload(upload_head(None, true), b"5\r\nhello\r\n4\r\nmore\r\n0\r\n\r\n", 5).await;
    assert!(res.is_err());
    assert_eq!(saved, b"hello");

    // Less than offered, or no final chunk: a broken file, not a finished one.
    let (res, _) = stream_upload(upload_head(None, true), b"3\r\nhel\r\n0\r\n\r\n", 5).await;
    assert!(res.is_err());
    let (res, _) = stream_upload(upload_head(None, true), b"3\r\nhel\r\n", 5).await;
    assert!(res.is_err());

    // Corrupted chunk trailer (not \r\n) is rejected.
    let (res, _) = stream_upload(upload_head(None, true), b"3\r\nhelXX2\r\nlo\r\n0\r\n\r\n", 5).await;
    assert!(res.is_err());
    let mut empty: &[u8] = &[];
    assert!(read_chunked_vec(&mut empty, b"3\r\nhelXX0\r\n\r\n", 64).await.is_err());
    assert!(read_chunked_vec(&mut empty, b"5\r\nhel", 64).await.is_err());
    // The empty line that ends the body is read with it, however it arrives.
    for (here, later) in
        [("2\r\nhi\r\n0\r\n\r\n", ""), ("2\r\nhi\r\n0\r\n\r", "\n"), ("2\r\nhi\r\n0\r\n", "\r\n")]
    {
        let mut stream = later.as_bytes();
        assert_eq!(read_chunked_vec(&mut stream, here.as_bytes(), 64).await.unwrap(), b"hi");
        assert!(stream.is_empty(), "{later:?} left over");
    }
    // A size line that never ends is refused once it's too long, not buffered on.
    let mut endless: &[u8] = &[b'a'; 64 * 1024];
    let err = read_chunked_vec(&mut endless, b"", 1 << 20).await.unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert!(read_http_body(&mut empty, &upload_head(Some(5), false)).await.is_err());
}

#[test]
fn incoming_folders_are_capped_in_depth_and_name_length() {
    let deep = (0..50).map(|i| format!("d{i}")).collect::<Vec<_>>().join("/") + "/f.txt";
    let (folder, name) = split_localsend_file_name(&deep);
    assert_eq!(folder.unwrap().split('/').count(), files::MAX_FOLDER_DEPTH);
    assert_eq!(name, "f.txt");

    let long = format!("{}/f.txt", "x".repeat(400));
    let (folder, _) = split_localsend_file_name(&long);
    assert_eq!(folder.unwrap().len(), files::MAX_NAME_BYTES);
}

#[test]
fn a_known_https_peer_isnt_moved_to_http() {
    let peer = |protocol: &str| LocalSendPeer {
        id: DeviceId([7; 32]),
        alias: "Laptop".into(),
        device_model: None,
        device_type: "desktop".into(),
        fingerprint: "fp".into(),
        ip: "192.168.1.5".into(),
        port: 53317,
        protocol: protocol.into(),
    };
    assert!(downgrades(Some(&peer("https")), &peer("http")));
    assert!(!downgrades(Some(&peer("http")), &peer("https")));
    assert!(!downgrades(Some(&peer("https")), &peer("https")));
    assert!(!downgrades(None, &peer("http")), "a new HTTP-only peer is fine");
}

fn listed_peer(n: u8, ip: &str, seen: Instant) -> (DeviceId, KnownPeer) {
    let id = DeviceId([n; 32]);
    let peer = LocalSendPeer {
        id,
        alias: format!("Peer {n}"),
        device_model: None,
        device_type: "desktop".into(),
        fingerprint: format!("fp{n}"),
        ip: ip.into(),
        port: 53317,
        protocol: "https".into(),
    };
    (id, KnownPeer { peer, seen, proven: false })
}

#[test]
fn one_address_cant_list_more_than_its_share_of_peers() {
    let start = Instant::now();
    let mut map = HashMap::new();
    let (id, known) = listed_peer(200, "192.168.1.9", start);
    map.insert(id, known);
    for n in 0..50u8 {
        make_room_for_peer(&mut map, "192.168.1.66");
        let (id, known) = listed_peer(n, "192.168.1.66", start + Duration::from_millis(n.into()));
        map.insert(id, known);
    }
    let flooding = map.values().filter(|k| k.peer.ip == "192.168.1.66").count();
    assert_eq!(flooding, MAX_PEERS_PER_SOURCE);
    assert!(map.contains_key(&DeviceId([200; 32])), "another host's peer stays");
    assert!(map.contains_key(&DeviceId([49; 32])), "the newest stays");
    assert!(!map.contains_key(&DeviceId([0; 32])), "the oldest made room");
}

#[test]
fn the_peer_list_has_a_ceiling() {
    let start = Instant::now();
    let mut map = HashMap::new();
    for n in 0..=255u8 {
        for m in 0..2u8 {
            let ip = format!("10.0.{m}.{n}");
            make_room_for_peer(&mut map, &ip);
            let mut id = [n; 32];
            id[0] = m;
            let (_, known) =
                listed_peer(n, &ip, start + Duration::from_millis(u64::from(n) * 2 + u64::from(m)));
            map.insert(DeviceId(id), known);
        }
    }
    assert_eq!(map.len(), MAX_PEERS);
}

#[test]
fn only_peers_quiet_for_a_while_are_checked() {
    let start = Instant::now();
    let now = start + PEER_STALE;
    let mut map = HashMap::new();
    for (n, seen) in [(1, start), (2, now - Duration::from_secs(10)), (3, now)] {
        let (id, known) = listed_peer(n, "192.168.1.5", seen);
        map.insert(id, known);
    }
    let stale: Vec<DeviceId> = stale_peers(&map, now, PEER_STALE).into_iter().map(|(id, _)| id).collect();
    assert_eq!(stale, vec![DeviceId([1; 32])], "only the one quiet for a minute is asked");
}

#[test]
fn a_checked_peer_stays_if_it_was_heard_from_meanwhile() {
    let start = Instant::now();
    let mut map = HashMap::new();
    let (quiet, known) = listed_peer(1, "192.168.1.5", start);
    map.insert(quiet, known);
    let (answered, known) = listed_peer(2, "192.168.1.6", start);
    map.insert(answered, known);
    // Its answer (or an announce) while it was being checked marks it heard from.
    map.get_mut(&answered).unwrap().seen = start + Duration::from_secs(1);

    assert!(drop_if_unheard(&mut map, &quiet, start), "no answer: it drops off");
    assert!(!drop_if_unheard(&mut map, &answered, start), "it answered: it stays");
    assert!(map.contains_key(&answered));
    assert!(!map.contains_key(&quiet));
    assert!(!drop_if_unheard(&mut map, &quiet, start), "already gone");
}

#[test]
fn peer_text_is_cut_on_a_character_boundary() {
    let long = "é".repeat(MAX_PEER_TEXT + 10);
    let cut = bounded_text(long);
    assert_eq!(cut.chars().count(), MAX_PEER_TEXT);
    assert_eq!(bounded_text("Laptop".into()), "Laptop");
}

#[test]
fn source_limit_counts_per_address_and_in_all() {
    let limit = Arc::new(SourceLimit::default());
    let a: IpAddr = Ipv4Addr::new(192, 168, 1, 2).into();
    let b: IpAddr = Ipv4Addr::new(192, 168, 1, 3).into();
    let first = limit.try_take(a, 2, 3).unwrap();
    let _second = limit.try_take(a, 2, 3).unwrap();
    assert!(limit.try_take(a, 2, 3).is_none(), "a has its two");
    let _third = limit.try_take(b, 2, 3).unwrap();
    assert!(limit.try_take(b, 2, 3).is_none(), "three in all");
    drop(first);
    assert!(limit.try_take(a, 2, 3).is_some(), "a slot given back can be taken again");
}

#[test]
fn an_address_turned_down_again_and_again_has_to_wait() {
    let turned_down = TurnedDown::default();
    let a: IpAddr = Ipv4Addr::new(192, 168, 1, 2).into();
    let b: IpAddr = Ipv4Addr::new(192, 168, 1, 3).into();
    let start = Instant::now();
    let after = |secs| start + Duration::from_secs(secs);
    for _ in 0..3 {
        assert!(turned_down.may_ask(a, start), "a slip or two costs nothing");
        turned_down.note(a, start);
    }
    assert!(turned_down.may_ask(a, start));
    turned_down.note(a, start);
    assert!(!turned_down.may_ask(a, after(29)) && turned_down.may_ask(a, after(30)));
    assert!(turned_down.may_ask(b, start), "nobody else waits");
    turned_down.note(a, after(30));
    assert!(!turned_down.may_ask(a, after(89)), "longer each time");
    for _ in 0..40 {
        turned_down.note(a, after(90));
    }
    assert!(turned_down.may_ask(a, after(90 + 600)), "ten minutes at most");
    turned_down.forget(a);
    assert!(turned_down.may_ask(a, after(90)), "the user said yes");
}

#[test]
fn sha256_file_hex_matches_a_known_digest() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f");
    std::fs::write(&path, b"abc").unwrap();
    assert_eq!(
        sha256_file_hex(&path).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn announce_interval_slows_while_screen_is_off() {
    assert_eq!(announce_interval(true), ANNOUNCE_INTERVAL);
    assert_eq!(announce_interval(false), ANNOUNCE_SCREEN_OFF);
    assert!(ANNOUNCE_SCREEN_OFF > ANNOUNCE_INTERVAL);
}

#[test]
fn upload_tokens_match_only_when_equal() {
    assert!(tokens_match("abc123", "abc123"));
    assert!(!tokens_match("abc123", "abc124"));
    assert!(!tokens_match("abc123", "abc12"));
    assert!(!tokens_match("abc123", ""));
    assert!(tokens_match("", ""));
}

#[test]
fn upload_must_come_from_the_session_sender() {
    let sender_v4 = Ipv4Addr::new(192, 168, 1, 20);
    let sender_ip: IpAddr = sender_v4.into();
    let other_ip: IpAddr = Ipv4Addr::new(192, 168, 1, 99).into();
    let mapped_sender_ip: IpAddr = IpAddr::V6(sender_v4.to_ipv6_mapped());
    let initial_activity = Instant::now().checked_sub(Duration::from_secs(30)).unwrap_or_else(Instant::now);

    let mut session = UploadSession {
        transfer: Transfer {
            id: "ls_test".into(),
            device: DeviceId([1; 32]),
            direction: Direction::Incoming,
            names: vec!["photo.jpg".into()],
            files: 1,
            total: 12,
            done: 0,
            reading: None,
            state: TransferState::Running,
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        },
        peer_name: "Phone".into(),
        staging_dir: PathBuf::from("staging"),
        downloads_dir: PathBuf::from("downloads"),
        files: vec![IncomingFileSpec {
            file_id: "f1".into(),
            token: "tok_expected123456".into(),
            safe_name: "photo.jpg".into(),
            folder: None,
            size: 12,
            sha256: None,
            part_path: PathBuf::from("staging/0.part"),
            uploaded: false,
            uploading: false,
            failed: false,
        }],
        folder_roots: HashMap::new(),
        saved_items: Vec::new(),
        cancel: CancellationToken::new(),
        last_progress: initial_activity,
        last_activity: initial_activity,
        failure: None,
        peer_ip: sender_ip,
    };

    assert!(session.is_from_sender(sender_ip));
    assert!(session.is_from_sender(mapped_sender_ip));
    assert!(!session.is_from_sender(other_ip));

    // Another address is rejected even with the right file id and token,
    // without marking the file busy or extending the idle timer.
    assert!(matches!(session.claim_upload(other_ip, "f1", "tok_expected123456"), UploadLookup::Forbidden));
    assert!(matches!(
        session.claim_upload(other_ip, "missing", "tok_expected123456"),
        UploadLookup::Forbidden
    ));
    assert!(!session.files[0].uploading);
    assert_eq!(session.last_activity, initial_activity);

    // The session's sender still needs a matching file id and token.
    assert!(matches!(session.claim_upload(sender_ip, "f1", "tok_wrong000000000"), UploadLookup::Forbidden));
    assert!(matches!(session.claim_upload(sender_ip, "f1", "short"), UploadLookup::Forbidden));
    assert!(matches!(
        session.claim_upload(sender_ip, "missing", "tok_expected123456"),
        UploadLookup::NotFound
    ));
    assert!(!session.files[0].uploading);

    // The session's sender (including the IPv4-mapped IPv6 form) claims the slot once.
    assert!(matches!(
        session.claim_upload(mapped_sender_ip, "f1", "tok_expected123456"),
        UploadLookup::Found(0, _, 12, None, _, _)
    ));
    assert!(session.files[0].uploading);
    assert!(matches!(session.claim_upload(sender_ip, "f1", "tok_expected123456"), UploadLookup::Forbidden));

    session.files[0].uploading = false;
    session.files[0].uploaded = true;
    assert!(matches!(session.claim_upload(sender_ip, "f1", "tok_expected123456"), UploadLookup::Forbidden));
}

#[test]
fn register_callback_only_targets_local_unprivileged_peers() {
    let ip = |s: &str| -> IpAddr { s.parse().unwrap() };
    let net = |s: &str| -> netdev::ipnet::IpNet { s.parse().unwrap() };
    let own = vec![
        net("192.168.1.10/24"),
        net("10.0.0.5/8"),
        net("134.136.22.5/22"),
        net("2401:4900:1c3a:7d10::1/64"),
    ];

    assert!(is_allowed_callback_target(ip("192.168.1.42"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(is_allowed_callback_target(ip("10.5.6.7"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(is_allowed_callback_target(ip("::ffff:192.168.1.42"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(is_allowed_callback_target(ip("134.136.22.88"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(is_allowed_callback_target(ip("2401:4900:1c3a:7d10::2"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(is_allowed_callback_target(ip("192.168.1.42"), MIN_CALLBACK_PORT, &own));

    // Privileged ports are refused.
    assert!(!is_allowed_callback_target(ip("192.168.1.42"), 0, &own));
    assert!(!is_allowed_callback_target(ip("192.168.1.42"), 80, &own));
    assert!(!is_allowed_callback_target(ip("192.168.1.42"), 443, &own));
    assert!(!is_allowed_callback_target(ip("192.168.1.42"), MIN_CALLBACK_PORT - 1, &own));

    // Loopback, unspecified, multicast, broadcast, network, metadata, and off-subnet hosts are refused.
    assert!(!is_allowed_callback_target(ip("127.0.0.1"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(ip("::1"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(ip("0.0.0.0"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(ip("::"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(ip("224.0.0.167"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(ip("ff02::1"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(ip("255.255.255.255"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(ip("192.168.1.255"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(ip("192.168.1.0"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(
        ip("169.254.169.254"),
        LOCALSEND_DEFAULT_PORT,
        &[net("169.254.0.1/16")]
    ));
    assert!(!is_allowed_callback_target(ip("8.8.8.8"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(ip("192.168.2.42"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(ip("134.136.24.88"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(ip("2401:4900:1c3a:7d11::2"), LOCALSEND_DEFAULT_PORT, &own));
    assert!(!is_allowed_callback_target(ip("8.8.8.8"), LOCALSEND_DEFAULT_PORT, &[net("8.0.0.1/8")]));

    // When interface enumeration is empty, private IPv4 and local IPv6 remain allowed.
    assert!(is_allowed_callback_target(ip("192.168.1.42"), LOCALSEND_DEFAULT_PORT, &[]));
    assert!(is_allowed_callback_target(ip("10.1.2.3"), LOCALSEND_DEFAULT_PORT, &[]));
    assert!(is_allowed_callback_target(ip("fe80::1"), LOCALSEND_DEFAULT_PORT, &[]));
    assert!(is_allowed_callback_target(ip("fd00::1"), LOCALSEND_DEFAULT_PORT, &[]));
    assert!(!is_allowed_callback_target(ip("8.8.8.8"), LOCALSEND_DEFAULT_PORT, &[]));
    assert!(!is_allowed_callback_target(ip("127.0.0.1"), LOCALSEND_DEFAULT_PORT, &[]));
    assert!(!is_allowed_callback_target(ip("169.254.169.254"), LOCALSEND_DEFAULT_PORT, &[]));
    assert!(!is_allowed_callback_target(ip("169.254.1.2"), LOCALSEND_DEFAULT_PORT, &[]));
    assert!(!is_allowed_callback_target(ip("2001:4860:4860::8888"), LOCALSEND_DEFAULT_PORT, &[]));
}

#[test]
fn register_callback_limiter_enforces_cooldown_and_window() {
    let start = Instant::now();
    let mut limiter = RegisterCallbackLimiter::default();
    let peer_v4 = Ipv4Addr::new(192, 168, 1, 2);
    let peer_ip: IpAddr = peer_v4.into();
    let mapped_ip: IpAddr = IpAddr::V6(peer_v4.to_ipv6_mapped());

    // Per-destination cooldown blocks rapid repeats (including IPv4-mapped form).
    assert!(limiter.try_allow(peer_ip, LOCALSEND_DEFAULT_PORT, start));
    assert!(!limiter.try_allow(peer_ip, LOCALSEND_DEFAULT_PORT, start + Duration::from_secs(1)));
    assert!(!limiter.try_allow(mapped_ip, LOCALSEND_DEFAULT_PORT, start + Duration::from_secs(2)));
    assert!(limiter.try_allow(peer_ip, LOCALSEND_DEFAULT_PORT, start + REGISTER_CALLBACK_COOLDOWN));

    // Sliding window caps total callbacks across distinct destinations.
    limiter.clear();
    for i in 0..MAX_REGISTER_CALLBACKS_PER_WINDOW {
        let ip: IpAddr = Ipv4Addr::new(192, 168, 1, (10 + i) as u8).into();
        assert!(limiter.try_allow(ip, LOCALSEND_DEFAULT_PORT, start + Duration::from_millis(i as u64)));
    }
    assert!(!limiter.try_allow(
        Ipv4Addr::new(192, 168, 1, 200).into(),
        LOCALSEND_DEFAULT_PORT,
        start + Duration::from_secs(1)
    ));
    assert!(limiter.try_allow(
        Ipv4Addr::new(192, 168, 1, 200).into(),
        LOCALSEND_DEFAULT_PORT,
        start + REGISTER_CALLBACK_WINDOW
    ));

    // Tracked targets stay bounded even across many distinct destinations.
    limiter.clear();
    for i in 0..MAX_CALLBACK_TRACKED {
        let ip: IpAddr = Ipv4Addr::new(10, 0, (i / 256) as u8, (i % 256) as u8).into();
        limiter.recent_targets.insert((ip, LOCALSEND_DEFAULT_PORT), start);
    }
    assert!(limiter.try_allow(Ipv4Addr::new(10, 1, 0, 1).into(), LOCALSEND_DEFAULT_PORT, start));
    assert!(limiter.recent_targets.len() <= MAX_CALLBACK_TRACKED);
}

#[tokio::test]
async fn read_http_body_rejects_oversized_content_length() {
    for oversized in [MAX_JSON_BODY_BYTES as u64 + 1, u32::MAX as u64 + 2, u64::MAX] {
        let head = HttpHead {
            method: "POST".into(),
            target: "/api/localsend/v2/prepare-upload".into(),
            content_length: Some(oversized),
            chunked: false,
            prefetched_body: b"{}".to_vec(),
            from_browser: false,
        };
        let mut stream = tokio::io::empty();
        let err = read_http_body(&mut stream, &head).await.unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidData, "content_length={oversized}");
    }

    let head = HttpHead {
        method: "POST".into(),
        target: "/api/localsend/v2/register".into(),
        content_length: Some(2),
        chunked: false,
        prefetched_body: b"{}".to_vec(),
        from_browser: false,
    };
    let mut stream = tokio::io::empty();
    assert_eq!(read_http_body(&mut stream, &head).await.unwrap(), b"{}");
}

#[test]
fn a_peer_that_proved_itself_outlasts_ones_that_only_claim() {
    let start = Instant::now();
    let mut map = HashMap::new();
    let (id, mut known) = listed_peer(200, "192.168.1.9", start);
    known.proven = true;
    map.insert(id, known);
    for n in 0..MAX_PEERS + 20 {
        let ip = format!("10.1.{}.{}", n / 250, n % 250);
        make_room_for_peer(&mut map, &ip);
        let mut id = [7; 32];
        id[..8].copy_from_slice(&(n as u64).to_le_bytes());
        let (_, known) = listed_peer(1, &ip, start + Duration::from_millis(n as u64 + 1));
        map.insert(DeviceId(id), known);
    }
    assert!(map.contains_key(&DeviceId([200; 32])), "the one heard from longest ago, but proven");
}

#[test]
fn a_known_peer_says_otherwise_with_another_address_or_name() {
    let (_, known) = listed_peer(1, "192.168.1.9", Instant::now());
    let said = |change: fn(&mut LocalSendPeer)| {
        let mut peer = known.peer.clone();
        change(&mut peer);
        known.says_otherwise(&peer)
    };
    assert!(!said(|_| {}));
    assert!(!said(|p| p.device_model = Some("Pixel".into())), "still the same device at the same place");
    assert!(said(|p| p.ip = "192.168.1.10".into()));
    assert!(said(|p| p.port = 53318));
    assert!(said(|p| p.alias = "Another".into()));
}

#[tokio::test]
async fn only_requests_to_an_address_count() {
    for (headers, from_browser) in [
        ("Host: 192.168.1.4:53317", false),
        ("Host: 192.168.1.4", false),
        ("Host: localhost:53317", false),
        ("Host: [fe80::1]:53317", false),
        ("Content-Type: application/json", false),
        ("Host: rebound.example:53317", true),
        ("Host: 127.0.0.1:53317\r\nOrigin: https://site.example", true),
        ("Host: 127.0.0.1:53317\r\nOrigin: null", true),
    ] {
        let request = format!("GET /api/localsend/v2/info HTTP/1.1\r\n{headers}\r\n\r\n");
        let head = read_http_head(&mut request.as_bytes()).await.unwrap();
        assert_eq!(head.from_browser, from_browser, "{headers}");
    }
}
