// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn normalizes_and_decodes_uri_paths() {
    assert_eq!(normalize_uri_path("/"), Some(String::new()));
    assert_eq!(normalize_uri_path("/DCIM/Camera/photo%201.jpg"), Some("DCIM/Camera/photo 1.jpg".into()));
    assert_eq!(
        normalize_uri_path("http://127.0.0.1:45678/Download/caf%C3%A9.txt?foo=1"),
        Some("Download/café.txt".into())
    );
    assert_eq!(normalize_uri_path("/DCIM/../secret"), None);
    assert_eq!(normalize_uri_path("/bad%ZZ"), None);
}

#[test]
fn encodes_hrefs_and_escapes_xml() {
    assert_eq!(encode_href("", true), "/");
    assert_eq!(encode_href("DCIM/My Photos", true), "/DCIM/My%20Photos/");
    assert_eq!(encode_href("DCIM/a&b.jpg", false), "/DCIM/a%26b.jpg");
    assert_eq!(xml_escape("A & B <1>"), "A &amp; B &lt;1&gt;");
}

#[test]
fn formats_http_and_iso_dates() {
    assert_eq!(format_rfc1123(0), "Thu, 01 Jan 1970 00:00:00 GMT");
    assert_eq!(format_iso8601(0), "1970-01-01T00:00:00Z");
    // 2024-03-01T12:34:56Z = 1709296496000 ms
    assert_eq!(format_rfc1123(1_709_296_496_000), "Fri, 01 Mar 2024 12:34:56 GMT");
    assert_eq!(format_iso8601(1_709_296_496_000), "2024-03-01T12:34:56Z");
}

#[test]
fn parses_byte_ranges() {
    assert_eq!(parse_range_header("bytes=0-99", 1000), Some((0, 99)));
    assert_eq!(parse_range_header("bytes=500-", 1000), Some((500, 999)));
    assert_eq!(parse_range_header("bytes=500-5000", 1000), Some((500, 999)));
    assert_eq!(parse_range_header("bytes=-100", 1000), Some((900, 999)));
    assert_eq!(parse_range_header("bytes=1000-", 1000), None);
    assert_eq!(parse_range_header("bytes=500-400", 1000), None);
    assert_eq!(parse_range_header("bytes=0-0", 0), None);
}

#[test]
fn filters_finder_metadata_files() {
    assert!(is_finder_metadata(".DS_Store"));
    assert!(is_finder_metadata("DCIM/.DS_Store"));
    assert!(is_finder_metadata("DCIM/._IMG_001.jpg"));
    assert!(is_finder_metadata(".Spotlight-V100"));
    assert!(!is_finder_metadata("DCIM/IMG_001.jpg"));
}

/// A place for a connection that logged in, as the server gives one.
fn a_place() -> Option<ConnSlot> {
    ConnSlot::try_take(&Arc::new(AtomicUsize::new(0)), 1)
}

#[test]
fn a_connection_has_to_log_in_in_time() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (stream, _) = listener.accept().unwrap();
    client.write_all(b"OPTIONS / HTTP/1.1\r\n").unwrap();
    // A byte now and then doesn't start the time over.
    let login_by = Some(Instant::now() + Duration::from_millis(300));
    let mut reader = BufReader::new(Incoming { stream, login_by });
    let slow = std::thread::spawn(move || {
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(50));
            if client.write_all(b"X").is_err() {
                break;
            }
        }
    });
    let started = Instant::now();
    assert!(read_request_head(&mut reader).is_none());
    assert!(started.elapsed() < Duration::from_millis(900), "{:?}", started.elapsed());
    drop(reader);
    slow.join().unwrap();
}

#[test]
fn a_file_is_passed_on_whole_or_not_at_all() {
    let data: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
    let mut got = Vec::new();
    assert!(feed_pieces(&mut data.as_slice(), data.len() as u64, |piece| {
        got.extend(piece);
        true
    }));
    assert_eq!(got, data);
    // Finder went away, and the phone refused.
    assert!(!feed_pieces(&mut data.as_slice(), data.len() as u64 + 1, |_| true));
    assert!(!feed_pieces(&mut data.as_slice(), data.len() as u64, |_| false));
}

#[test]
fn moving_finders_files_never_claims_a_save_that_didnt_happen() {
    assert_eq!(finder_move(false, false, true), FinderMove::Real);
    assert_eq!(finder_move(true, true, false), FinderMove::Nothing);
    // `._draft` was dropped when it was written, so `draft.txt` would be missing.
    assert_eq!(finder_move(true, false, false), FinderMove::Refuse);
    assert_eq!(finder_move(false, true, true), FinderMove::Refuse);
    // Left on the phone's card by another Mac: a file like any other.
    assert_eq!(finder_move(true, false, true), FinderMove::Real);
}

#[test]
fn an_ejected_folder_comes_back_when_the_phone_connects_or_its_opened() {
    assert!(!mounts_again(true, false, false), "not at once: the user ejected it");
    assert!(mounts_again(true, true, false));
    assert!(mounts_again(true, false, true));
    assert!(!mounts_again(false, true, true), "it's there");
    assert!(!is_webdav_mount(&std::env::temp_dir()));
    assert!(!is_webdav_mount(Path::new("/no/such/folder")));
}

#[test]
fn only_so_many_listings_are_kept() {
    let mut cache = DirCache::default();
    for i in 0..MAX_CACHED_DIRS + 10 {
        cache.insert_dir(format!("dir{i}"), Arc::new(Vec::new()));
    }
    assert_eq!(cache.dirs.len(), MAX_CACHED_DIRS);
    assert!(cache.get_dir("dir0").is_none(), "the oldest goes first");
    assert!(cache.get_dir(&format!("dir{}", MAX_CACHED_DIRS + 9)).is_some());
}

#[test]
fn rejects_missing_or_wrong_credentials_with_401() {
    let expected = format_basic_auth("user123", "secret456");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let cache = Mutex::new(DirCache::default());
    let stop = AtomicBool::new(false);

    let srv = std::thread::spawn(move || {
        for _ in 0..2 {
            let (sock, _) = listener.accept().unwrap();
            handle_connection(sock, DeviceId([1; 32]), &cache, &stop, port, &expected, a_place);
        }
    });

    for auth_header in ["", "Authorization: Basic dXNlcjp3cm9uZw==\r\n"] {
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let req = format!("OPTIONS / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth_header}\r\n");
        client.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        let _ = client.read_to_string(&mut resp);
        assert!(resp.starts_with("HTTP/1.1 401 Unauthorized\r\n"), "got: {resp}");
        assert!(resp.contains("WWW-Authenticate: Basic "), "got: {resp}");
    }
    srv.join().unwrap();
}

#[test]
fn rejects_wrong_host_with_403() {
    let expected = format_basic_auth("user123", "secret456");
    let srv_expected = expected.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let cache = Mutex::new(DirCache::default());
    let stop = AtomicBool::new(false);

    let srv = std::thread::spawn(move || {
        let (sock, _) = listener.accept().unwrap();
        handle_connection(sock, DeviceId([1; 32]), &cache, &stop, port, &srv_expected, a_place);
    });

    let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let req = format!("OPTIONS / HTTP/1.1\r\nHost: evil.example:{port}\r\nAuthorization: {expected}\r\n\r\n");
    client.write_all(req.as_bytes()).unwrap();
    let mut resp = String::new();
    let _ = client.read_to_string(&mut resp);
    assert!(resp.starts_with("HTTP/1.1 403 Forbidden\r\n"), "got: {resp}");
    srv.join().unwrap();
}

#[test]
fn accepts_valid_host_and_basic_auth() {
    let expected = format_basic_auth("user123", "secret456");
    let srv_expected = expected.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let cache = Mutex::new(DirCache::default());
    let stop = AtomicBool::new(false);

    let srv = std::thread::spawn(move || {
        let (sock, _) = listener.accept().unwrap();
        handle_connection(sock, DeviceId([1; 32]), &cache, &stop, port, &srv_expected, a_place);
    });

    let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let req = format!(
        "OPTIONS / HTTP/1.1\r\nHost: localhost:{port}\r\nAuthorization: {expected}\r\nConnection: close\r\n\r\n"
    );
    client.write_all(req.as_bytes()).unwrap();
    let mut resp = String::new();
    let _ = client.read_to_string(&mut resp);
    assert!(resp.starts_with("HTTP/1.1 200 OK\r\n"), "got: {resp}");
    srv.join().unwrap();
}

/// Finder asks for an empty file too. What's saved there later was made from that one, and
/// not from what the phone wrote into it since.
#[test]
fn an_empty_file_that_was_opened_counts_as_read() {
    let device = DeviceId([1; 32]);
    let expected = format_basic_auth("user123", "secret456");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let cache = Mutex::new(DirCache::default());
    let entry = StorageEntry { name: "notes.txt".into(), size: 0, modified: 1500, is_dir: false };
    lock(&cache).insert_dir(String::new(), Arc::new(vec![entry]));
    let versions = Arc::clone(&lock(&cache).versions);
    let stop = AtomicBool::new(false);
    let since = PhoneVersion { size: 9, modified: 2000 };
    for (method, base) in [("HEAD", since), ("GET", PhoneVersion { size: 0, modified: 1500 })] {
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let (sock, _) = listener.accept().unwrap();
                handle_connection(sock, device, &cache, &stop, port, &expected, a_place);
            });
            let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let req = format!(
                "{method} /notes.txt HTTP/1.1\r\nHost: localhost:{port}\r\nAuthorization: {expected}\r\n\
                 Connection: close\r\n\r\n"
            );
            client.write_all(req.as_bytes()).unwrap();
            let mut resp = String::new();
            let _ = client.read_to_string(&mut resp);
            assert!(resp.starts_with("HTTP/1.1 200 OK\r\n"), "got: {resp}");
        });
        assert_eq!(lock(&versions).base(None, "notes.txt", Some(since)), Some(base), "{method}");
    }
}

#[test]
fn decodes_chunked_transfer_encoding() {
    let raw = b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let writer = std::thread::spawn(move || {
        let mut s = TcpStream::connect(addr).unwrap();
        s.write_all(raw).unwrap();
    });
    let (sock, _) = listener.accept().unwrap();
    let mut reader = BufReader::new(sock);
    let decoded = read_chunked_bytes(&mut reader, 1024).unwrap();
    writer.join().unwrap();
    assert_eq!(decoded, b"hello world");
}

#[test]
fn rejects_unauthenticated_put_before_reading_body() {
    let expected = format_basic_auth("user123", "secret456");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let cache = Mutex::new(DirCache::default());
    let stop = AtomicBool::new(false);

    let srv = std::thread::spawn(move || {
        for _ in 0..2 {
            let (sock, _) = listener.accept().unwrap();
            handle_connection(sock, DeviceId([1; 32]), &cache, &stop, port, &expected, a_place);
        }
    });

    // Send only headers declaring a 1 GiB PUT body (no body bytes follow):
    // the server must answer 401 right away without sending 100 Continue or
    // waiting on body bytes.
    for auth_header in ["", "Authorization: Basic dXNlcjp3cm9uZw==\r\n"] {
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let req = format!(
            "PUT /large.bin HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth_header}\
                 Expect: 100-continue\r\nContent-Length: 1073741824\r\n\r\n"
        );
        client.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        let _ = client.read_to_string(&mut resp);
        assert!(resp.starts_with("HTTP/1.1 401 Unauthorized\r\n"), "got: {resp}");
        assert!(resp.contains("WWW-Authenticate: Basic "), "got: {resp}");
        assert!(!resp.contains("100 Continue"), "must not send 100 Continue before login: {resp}");
    }
    srv.join().unwrap();
}

#[test]
fn rejects_wrong_host_put_before_reading_body() {
    let expected = format_basic_auth("user123", "secret456");
    let srv_expected = expected.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let cache = Mutex::new(DirCache::default());
    let stop = AtomicBool::new(false);

    let srv = std::thread::spawn(move || {
        let (sock, _) = listener.accept().unwrap();
        handle_connection(sock, DeviceId([1; 32]), &cache, &stop, port, &srv_expected, a_place);
    });

    let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let req = format!(
        "PUT /large.bin HTTP/1.1\r\nHost: other.example:{port}\r\nAuthorization: {expected}\r\n\
             Expect: 100-continue\r\nContent-Length: 1073741824\r\n\r\n"
    );
    client.write_all(req.as_bytes()).unwrap();
    let mut resp = String::new();
    let _ = client.read_to_string(&mut resp);
    assert!(resp.starts_with("HTTP/1.1 403 Forbidden\r\n"), "got: {resp}");
    assert!(!resp.contains("100 Continue"), "must not send 100 Continue for wrong host: {resp}");
    srv.join().unwrap();
}

#[test]
fn rejects_oversized_requests_before_reading_body() {
    let expected = format_basic_auth("user123", "secret456");
    let srv_expected = expected.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let cache = Mutex::new(DirCache::default());
    let stop = AtomicBool::new(false);

    let srv = std::thread::spawn(move || {
        for _ in 0..2 {
            let (sock, _) = listener.accept().unwrap();
            handle_connection(sock, DeviceId([1; 32]), &cache, &stop, port, &srv_expected, a_place);
        }
    });

    let cases =
        [("PUT", "/huge.bin", MAX_PUT_BODY_BYTES + 1), ("PROPFIND", "/", MAX_CONTROL_BODY_BYTES as u64 + 1)];
    for (method, path, len) in cases {
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: {expected}\r\n\
                 Expect: 100-continue\r\nContent-Length: {len}\r\n\r\n"
        );
        client.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        let _ = client.read_to_string(&mut resp);
        assert!(resp.starts_with("HTTP/1.1 413 Payload Too Large\r\n"), "got: {resp}");
        assert!(!resp.contains("100 Continue"), "must not send 100 Continue past size limit: {resp}");
    }
    srv.join().unwrap();
}

#[test]
fn chunked_put_enforces_size_limit() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let writer = std::thread::spawn(move || {
        let mut s = TcpStream::connect(addr).unwrap();
        let _ = s.write_all(b"a\r\n0123456789\r\n0\r\n\r\n");
    });
    let (sock, _) = listener.accept().unwrap();
    let mut reader = BufReader::new(sock);
    let res = read_chunked_to_tempfile(&mut reader, 8);
    assert!(matches!(res, Err(BodyReadError::TooLarge)));
    writer.join().unwrap();

    let writer = std::thread::spawn(move || {
        let mut s = TcpStream::connect(addr).unwrap();
        s.write_all(b"5\r\nhello\r\n0\r\n\r\n").unwrap();
    });
    let (sock, _) = listener.accept().unwrap();
    let mut reader = BufReader::new(sock);
    let body = read_chunked_to_tempfile(&mut reader, 8).unwrap();
    writer.join().unwrap();
    match body {
        RequestBody::File(stage) => assert_eq!(fs::read(stage.path()).unwrap(), b"hello"),
        _ => panic!("expected staged file"),
    }
}

#[test]
fn connection_slots_enforce_limit_and_release_on_drop() {
    let active = Arc::new(AtomicUsize::new(0));
    let first = ConnSlot::try_take(&active, 2).unwrap();
    let second = ConnSlot::try_take(&active, 2).unwrap();
    assert!(ConnSlot::try_take(&active, 2).is_none());
    drop(first);
    let third = ConnSlot::try_take(&active, 2).unwrap();
    assert!(ConnSlot::try_take(&active, 2).is_none());
    drop(second);
    drop(third);
    assert_eq!(active.load(Ordering::Acquire), 0);
}

#[test]
fn oversized_request_and_chunk_lines_are_rejected() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let writer = std::thread::spawn(move || {
        let mut s = TcpStream::connect(addr).unwrap();
        let oversized = vec![b'A'; MAX_HEADER_BYTES + 128];
        let _ = s.write_all(&oversized);
    });
    let (sock, _) = listener.accept().unwrap();
    let mut reader = BufReader::new(sock);
    assert!(read_request_head(&mut reader).is_none());
    writer.join().unwrap();

    let writer = std::thread::spawn(move || {
        let mut s = TcpStream::connect(addr).unwrap();
        let oversized = vec![b'0'; MAX_HEADER_BYTES + 128];
        let _ = s.write_all(&oversized);
    });
    let (sock, _) = listener.accept().unwrap();
    let mut reader = BufReader::new(sock);
    assert!(matches!(read_chunked_bytes(&mut reader, 1024), Err(BodyReadError::TooLarge)));
    writer.join().unwrap();
}

/// Finder deletes what a folder shows first. Its own files aren't shown and go with the
/// folder; anything else that's still there came since, and stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_goes_only_once_nothing_else_is_in_it() {
    let two = crate::folder_sync::tests::Two::start().await;
    let trip = two.phone_root.path().join("Trip");
    fs::create_dir(&trip).unwrap();
    fs::write(trip.join(".DS_Store"), b"finder").unwrap();
    fs::write(trip.join("new.txt"), b"came since").unwrap();
    assert!(!remove_folder(&two.pc, two.phone_id, "Trip").await.unwrap());
    assert!(trip.join("new.txt").exists() && trip.join(".DS_Store").exists());
    fs::remove_file(trip.join("new.txt")).unwrap();
    assert!(remove_folder(&two.pc, two.phone_id, "Trip").await.unwrap());
    assert!(!trip.exists());
    two.stop().await;
}
