// SPDX-License-Identifier: MPL-2.0

use std::sync::atomic::AtomicUsize;

use super::*;

const TOKEN: &str = "00112233445566778899aabbccddeeff";

#[test]
fn only_the_token_opens_the_link() {
    assert_eq!(route(TOKEN, "GET", &format!("/{TOKEN}/")), Route::Page);
    assert_eq!(route(TOKEN, "GET", &format!("/{TOKEN}")), Route::AddSlash);
    assert_eq!(route(TOKEN, "GET", &format!("/{TOKEN}/list")), Route::List);
    assert_eq!(route(TOKEN, "HEAD", &format!("/{TOKEN}/f/3")), Route::File(3));
    assert_eq!(route(TOKEN, "GET", "/"), Route::NotFound);
    assert_eq!(route(TOKEN, "GET", "/favicon.ico"), Route::NotFound);
    assert_eq!(route(TOKEN, "GET", "/00112233445566778899aabbccddeefe/"), Route::NotFound);
    assert_eq!(route(TOKEN, "GET", &format!("/{TOKEN}x/")), Route::NotFound);
    assert_eq!(route(TOKEN, "GET", &format!("/{TOKEN}/f/x")), Route::NotFound);
    assert_eq!(route(TOKEN, "GET", &format!("/{TOKEN}/../list")), Route::NotFound);
}

#[test]
fn uploads_take_a_put_with_the_name_in_the_query() {
    assert_eq!(
        route(TOKEN, "PUT", &format!("/{TOKEN}/upload?name=caf%C3%A9%20menu.pdf")),
        Route::Upload("café menu.pdf".into())
    );
    assert_eq!(route(TOKEN, "POST", &format!("/{TOKEN}/upload?name=a")), Route::BadMethod);
    assert_eq!(route(TOKEN, "PUT", &format!("/{TOKEN}/list")), Route::BadMethod);
    assert_eq!(route("other", "PUT", &format!("/{TOKEN}/upload?name=a")), Route::NotFound);
}

#[test]
fn other_sites_cant_send_files() {
    let headers = |pairs: &[(&str, &str)]| -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    };
    assert!(same_origin(&headers(&[("host", "192.168.1.5:5000")])));
    assert!(same_origin(&headers(&[("host", "192.168.1.5:5000"), ("origin", "http://192.168.1.5:5000")])));
    assert!(!same_origin(&headers(&[("host", "192.168.1.5:5000"), ("origin", "https://evil.example")])));
    assert!(!same_origin(&headers(&[("origin", "http://192.168.1.5:5000")])));
}

#[test]
fn download_names_survive_every_browser() {
    assert_eq!(
        content_disposition("Résumé \"final\".pdf"),
        "attachment; filename=\"R_sum_ _final_.pdf\"; filename*=UTF-8''R%C3%A9sum%C3%A9%20%22final%22.pdf"
    );
    assert_eq!(content_disposition("a.txt"), "attachment; filename=\"a.txt\"; filename*=UTF-8''a.txt");
}

// IFF_UP is a u32 on Windows and a C int elsewhere.
#[allow(clippy::unnecessary_cast)]
fn nic(addrs: &[(&str, u8)]) -> netdev::Interface {
    let mut nic = netdev::Interface::dummy();
    nic.flags = netdev::interface::flags::IFF_UP as u32;
    nic.ipv4 =
        addrs.iter().map(|(a, p)| netdev::ipnet::Ipv4Net::new(a.parse().unwrap(), *p).unwrap()).collect();
    nic
}

#[test]
fn the_default_route_comes_first_and_link_local_only_alone() {
    let nics = [
        nic(&[("169.254.3.4", 16)]),
        nic(&[("100.101.102.103", 32)]),
        nic(&[("10.0.0.7", 24)]),
        nic(&[("192.168.1.20", 24)]),
    ];
    let got = share_addresses(&nics, Some("192.168.1.20".parse().unwrap()));
    let want: Vec<Ipv4Addr> =
        ["192.168.1.20", "10.0.0.7", "100.101.102.103"].iter().map(|a| a.parse().unwrap()).collect();
    assert_eq!(got, want);

    let alone = share_addresses(&[nic(&[("169.254.3.4", 16)])], None);
    assert_eq!(alone, vec!["169.254.3.4".parse::<Ipv4Addr>().unwrap()]);
    assert!(share_addresses(&[], None).is_empty());
}

#[tokio::test]
async fn a_request_head_and_the_body_after_it() {
    let raw = b"PUT /t/upload?name=a HTTP/1.1\r\nHost: x:1\r\nContent-Length: 5\r\n\r\nhel";
    let head = read_head(&mut &raw[..]).await.unwrap().unwrap();
    assert_eq!(head.method, "PUT");
    assert_eq!(head.target, "/t/upload?name=a");
    assert_eq!(head.headers.get("content-length").map(String::as_str), Some("5"));
    assert_eq!(head.rest, b"hel");

    let huge = vec![b'a'; MAX_HEAD_BYTES * 2];
    assert!(read_head(&mut &huge[..]).await.unwrap().is_none());
}

#[tokio::test]
async fn copying_stops_at_the_length_and_counts() {
    let data = vec![7u8; CHUNK + 10];
    let mut out = Vec::new();
    let mut seen = Vec::new();
    copy_counted(&mut &data[..], &mut out, CHUNK as u64 + 5, |n| seen.push(n)).await.unwrap();
    assert_eq!(out.len(), CHUNK + 5);
    assert_eq!(seen, vec![CHUNK as u64, CHUNK as u64 + 5]);

    let short = [1u8; 3];
    let mut sink = Vec::new();
    let err = copy_counted(&mut &short[..], &mut sink, 10, |_| {}).await.unwrap_err();
    assert_eq!(err.kind(), ErrorKind::UnexpectedEof);
}

fn test_inner(
    receive_dir: Option<PathBuf>,
    staging_dir: PathBuf,
    own_nets: Vec<netdev::ipnet::IpNet>,
    notify: Notify,
) -> Inner {
    Inner {
        token: TOKEN.into(),
        text: PageText::default(),
        receive_dir,
        staging_dir,
        own_nets,
        sources: Arc::default(),
        state: Mutex::new(State::new(
            vec![format!("http://192.168.1.2:1/{TOKEN}/")],
            Instant::now() + LIFETIME,
        )),
        notify,
        last_notify: Mutex::new(Instant::now()),
        stop: CancellationToken::new(),
        closed: CancellationToken::new(),
        next_activity: AtomicU64::new(1),
        zip_cache: Mutex::new(None),
    }
}

/// Where a test share saves files sent to it.
fn received_dir(dir: &Path) -> PathBuf {
    dir.join("received")
}

/// Where a test share writes files while they arrive.
fn staging_dir(dir: &Path) -> PathBuf {
    dir.join("staging")
}

/// The names in `dir` (none when it doesn't exist).
fn names_in(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
        })
        .unwrap_or_default()
}

/// A share on loopback can't be reached from loopback (it's for other
/// devices), so these tests drive [`serve`] over a socket pair.
fn share(dir: &Path, files: Vec<PathBuf>) -> (WebShare, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let notify: Notify = Arc::new(move || {
        counter.fetch_add(1, Ordering::Relaxed);
    });
    let inner = Arc::new(test_inner(Some(received_dir(dir)), staging_dir(dir), Vec::new(), notify));
    let (scanned, rejected) = scan(&files);
    offer(&mut inner.lock(), scanned, rejected);
    (WebShare { inner }, calls)
}

fn upload_request(name: &str, body: &[u8]) -> Vec<u8> {
    let mut request = format!(
        "PUT /{TOKEN}/upload?name={name} HTTP/1.1\r\nHost: 192.168.1.2:1\r\nOrigin: http://192.168.1.2:1\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    request.extend_from_slice(body);
    request
}

async fn exchange(share: &WebShare, request: Vec<u8>) -> String {
    String::from_utf8_lossy(&exchange_bytes(share, request).await).into_owned()
}

async fn exchange_bytes(share: &WebShare, request: Vec<u8>) -> Vec<u8> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let client = tokio::spawn(async move {
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(&request).await.unwrap();
        let mut answer = Vec::new();
        s.read_to_end(&mut answer).await.unwrap();
        answer
    });
    let (stream, _) = listener.accept().await.unwrap();
    serve(&share.inner, stream, "192.168.1.9".parse().unwrap()).await;
    client.await.unwrap()
}

#[tokio::test]
async fn a_browser_downloads_an_offered_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, b"hello there").unwrap();
    let (share, _) = share(dir.path(), vec![path.clone(), dir.path().join("missing.txt")]);
    assert_eq!(share.status().files.len(), 1, "what can't be read isn't offered");
    assert_eq!(
        share.status().rejected,
        [Rejected { path: dir.path().join("missing.txt"), why: NotOffered::Unreadable }],
        "and it's said"
    );

    let list = exchange(&share, format!("GET /{TOKEN}/list HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()).await;
    assert!(list.starts_with("HTTP/1.1 200"));
    assert!(list.contains("\"name\":\"notes.txt\"") && list.contains("\"size\":11"));

    let got = exchange(&share, format!("GET /{TOKEN}/f/1 HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()).await;
    assert!(got.starts_with("HTTP/1.1 200"));
    assert!(got.contains("Content-Length: 11\r\n"));
    assert!(got.ends_with("\r\n\r\nhello there"));
    let activity = &share.status().activity[0];
    assert_eq!((activity.way, activity.state, activity.done), (Way::ToBrowser, ActivityState::Done, 11));

    share.remove_file(1);
    let gone = exchange(&share, format!("GET /{TOKEN}/f/1 HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()).await;
    assert!(gone.starts_with("HTTP/1.1 404"));
}

fn get(path: &str) -> Vec<u8> {
    format!("GET /{TOKEN}/{path} HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()
}

#[tokio::test]
async fn a_folder_downloads_as_one_zip() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Holiday photos");
    std::fs::create_dir_all(folder.join("day 2")).unwrap();
    std::fs::write(folder.join("a.jpg"), b"first").unwrap();
    std::fs::write(folder.join("day 2/b.jpg"), b"second!").unwrap();
    let (share, _) = share(dir.path(), vec![folder.clone()]);
    let offered = share.status().files;
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].name, "Holiday photos.zip");
    assert_eq!((offered[0].size, offered[0].kind.clone()), (12, OfferedKind::Folder { files: 2 }));

    let list = exchange(&share, get("list")).await;
    assert!(list.contains("\"name\":\"Holiday photos.zip\"") && list.contains("\"folder\":true"), "{list}");

    let raw = exchange_bytes(&share, get("f/1")).await;
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert!(head.contains("Content-Type: application/zip\r\n"));
    assert!(head.contains("filename*=UTF-8''Holiday%20photos.zip"));
    let length: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "))
        .and_then(|n| n.trim().parse().ok())
        .unwrap();
    let body = &raw[split + 4..];
    assert_eq!(body.len(), length, "the length told is the length sent");
    assert_eq!(&body[..4], b"PK\x03\x04");
    let text = String::from_utf8_lossy(body);
    assert!(text.contains("Holiday photos/day 2/b.jpg") && text.contains("second!"));
    let activity = &share.status().activity[0];
    let length = length as u64;
    assert_eq!((activity.state, activity.done, activity.total), (ActivityState::Done, length, length));

    let head = exchange(&share, format!("HEAD /{TOKEN}/f/1 HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()).await;
    assert!(head.contains(&format!("Content-Length: {length}\r\n")), "HEAD tells the same length: {head}");
    std::fs::remove_dir_all(&folder).unwrap();
    let gone = exchange(&share, get("f/1")).await;
    assert!(gone.starts_with("HTTP/1.1 410"), "{gone}");
}

#[tokio::test]
async fn text_shows_on_the_page_and_isnt_a_download() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    share.add_text("  \n ");
    assert!(share.status().files.is_empty(), "blank text isn't offered");
    share.add_text("Wi-Fi: \"Home\"\r\npassword <b>hunter2</b>");
    share.add_text("Wi-Fi: \"Home\"\npassword <b>hunter2</b>");
    let offered = share.status().files;
    assert_eq!(offered.len(), 1, "the same text once");
    assert_eq!(offered[0].name, "Wi-Fi: \"Home\"");
    assert_eq!(offered[0].kind, OfferedKind::Text("Wi-Fi: \"Home\"\npassword <b>hunter2</b>".into()));

    let list = exchange(&share, get("list")).await;
    let body: serde_json::Value = serde_json::from_str(&list[list.find("\r\n\r\n").unwrap() + 4..]).unwrap();
    assert_eq!(body["texts"][0]["text"], "Wi-Fi: \"Home\"\npassword <b>hunter2</b>");
    assert_eq!(body["files"].as_array().unwrap().len(), 0);
    assert_eq!(body["text"]["copy"], "Copy");

    let id = offered[0].id;
    let file = exchange(&share, get(&format!("f/{id}"))).await;
    assert!(file.starts_with("HTTP/1.1 404"));
    share.remove_file(id);
    assert!(share.status().files.is_empty());
}

#[test]
fn long_text_is_cut_between_characters_and_named_by_its_first_line() {
    let long = "é".repeat(MAX_TEXT_BYTES);
    let cut = cut_text(&long);
    assert!(cut.len() <= MAX_TEXT_BYTES && cut.len() > MAX_TEXT_BYTES - 2);
    assert!(cut.chars().all(|c| c == 'é'));
    assert_eq!(text_name("\n\n  first line \nsecond"), "first line");
    let name = text_name(&"a".repeat(100));
    assert_eq!(name.chars().count(), TEXT_NAME_CHARS + 1);
    assert!(name.ends_with('…'));
}

#[tokio::test]
async fn a_get_after_a_head_reuses_the_zip_while_nothing_changed() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Trip");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a.jpg"), b"first").unwrap();
    let (share, _) = share(dir.path(), vec![folder.clone()]);
    let first = share.inner.zip_plan(&folder, "Trip").await.unwrap();
    let again = share.inner.zip_plan(&folder, "Trip").await.unwrap();
    assert!(Arc::ptr_eq(&first, &again), "laid out once");
    std::fs::write(folder.join("a.jpg"), b"first, then more").unwrap();
    let changed = share.inner.zip_plan(&folder, "Trip").await.unwrap();
    assert!(!Arc::ptr_eq(&first, &changed), "a file changed: laid out again");
    assert_ne!(first.len, changed.len);
}

#[test]
fn folders_too_big_to_walk_are_said_so() {
    let dir = tempfile::tempdir().unwrap();
    let (big, fits) = (dir.path().join("big"), dir.path().join("fits"));
    for (folder, files) in [(&big, MAX_FOLDER_ENTRIES + 1), (&fits, MAX_FOLDER_ENTRIES / 2)] {
        std::fs::create_dir(folder).unwrap();
        for i in 0..files {
            std::fs::write(folder.join(i.to_string()), b"").unwrap();
        }
    }
    let (scanned, rejected) = scan(&[big, dir.path().join("nowhere"), fits]);
    assert_eq!(scanned.len(), 1, "a smaller folder is offered");
    assert_eq!(
        rejected.iter().map(|r| r.why).collect::<Vec<_>>(),
        [NotOffered::TooMany, NotOffered::Unreadable]
    );
}

#[test]
fn folders_download_under_their_own_name() {
    assert_eq!(zip_name("Trip"), "Trip.zip");
    assert_eq!(zip_name(""), "folder.zip");
    assert_eq!(zip_top("Trip.zip"), "Trip");
}

#[tokio::test]
async fn a_browser_sends_a_file_here() {
    let dir = tempfile::tempdir().unwrap();
    let received = received_dir(dir.path());
    std::fs::create_dir_all(&received).unwrap();
    std::fs::write(received.join("photo.jpg"), b"older").unwrap();
    let (share, calls) = share(dir.path(), Vec::new());
    let body = b"0123456789";
    let answer = exchange(&share, upload_request("..%2Fphoto.jpg", body)).await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");

    let activity = share.status().activity[0].clone();
    assert_eq!((activity.way, activity.state), (Way::FromBrowser, ActivityState::Done));
    let saved = activity.saved.unwrap();
    assert_eq!(saved, received.join("photo (2).jpg"), "kept inside the folder, under a free name");
    assert_eq!(std::fs::read(&saved).unwrap(), body);
    assert!(calls.load(Ordering::Relaxed) >= 2);
    assert!(names_in(&staging_dir(dir.path())).is_empty(), "nothing left in the staging folder");
    let state = share.inner.lock();
    assert_eq!((state.received, state.in_flight), (body.len() as u64, 0));
}

#[tokio::test]
async fn names_windows_cant_store_are_saved_under_ones_it_can() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    for (sent, stored) in [
        ("a%3Ab.txt", "a_b.txt"),
        ("CON.txt", "_CON.txt"),
        ("aux", "_aux"),
        ("notes.txt...", "notes.txt"),
        ("report.%20.%20.", "report"),
    ] {
        let answer = exchange(&share, upload_request(sent, b"x")).await;
        assert!(answer.starts_with("HTTP/1.1 200"), "{sent}: {answer}");
        let activity = share.status().activity[0].clone();
        assert_eq!(activity.name, stored, "{sent}");
        assert_eq!(activity.saved, Some(received_dir(dir.path()).join(stored)), "{sent}");
    }
}

#[test]
fn uploads_fit_the_share_and_the_drive() {
    let gib = 1024 * 1024 * 1024;
    assert_eq!(room_for(0, 0, 10, &[Some(10 * gib), None]), Ok(()));
    assert_eq!(room_for(0, 0, 10, &[None, None]), Ok(()), "unknown free space doesn't refuse");
    assert_eq!(room_for(MAX_RECEIVED - 5, 0, 10, &[None]), Err(Refused::TooBig));
    assert_eq!(room_for(0, MAX_RECEIVED - 5, 10, &[None]), Err(Refused::TooBig), "uploads under way count");
    assert_eq!(
        room_for(0, 0, gib, &[Some(10 * gib), Some(gib)]),
        Err(Refused::NoRoom),
        "the margin stays free"
    );
    assert_eq!(room_for(0, 5 * gib, 5 * gib, &[Some(10 * gib)]), Err(Refused::NoRoom), "nor set-aside bytes");
}

#[tokio::test]
async fn a_share_takes_no_more_than_its_cap() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    share.inner.lock().received = MAX_RECEIVED - 5;
    let answer = exchange(&share, upload_request("big.bin", b"0123456789")).await;
    assert!(answer.starts_with("HTTP/1.1 413"), "{answer}");
    assert!(share.status().activity.is_empty());
    assert!(names_in(&staging_dir(dir.path())).is_empty());
    assert_eq!(share.inner.lock().in_flight, 0);
}

#[tokio::test]
async fn a_cut_off_upload_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    let request = format!(
        "PUT /{TOKEN}/upload?name=big.bin HTTP/1.1\r\nHost: h\r\nContent-Length: 100\r\n\r\nonly-this"
    )
    .into_bytes();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let client = tokio::spawn(async move {
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(&request).await.unwrap();
        // Hangs up before the rest of the body.
    });
    let (stream, _) = listener.accept().await.unwrap();
    client.await.unwrap();
    serve(&share.inner, stream, "192.168.1.9".parse().unwrap()).await;
    assert_eq!(share.status().activity[0].state, ActivityState::Failed);
    assert!(names_in(&staging_dir(dir.path())).is_empty());
    assert!(names_in(&received_dir(dir.path())).is_empty());
    let state = share.inner.lock();
    assert_eq!((state.received, state.in_flight), (0, 0), "a failed upload gives its room back");
}

#[tokio::test]
async fn stopping_mid_upload_removes_the_partial_file() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    let request = format!(
        "PUT /{TOKEN}/upload?name=big.bin HTTP/1.1\r\nHost: h\r\nContent-Length: 100000\r\n\r\nfirst-part"
    )
    .into_bytes();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let client = tokio::spawn(async move {
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(&request).await.unwrap();
        // Stays connected without sending the rest, until the share cuts it off.
        let mut answer = Vec::new();
        let _ = s.read_to_end(&mut answer).await;
    });
    let (stream, _) = listener.accept().await.unwrap();
    let server =
        tokio::spawn(serve_until_stopped(share.inner.clone(), stream, "192.168.1.9".parse().unwrap()));
    let staging = staging_dir(dir.path());
    let started = Instant::now();
    while !share.status().activity.first().is_some_and(|a| a.done > 0) {
        assert!(started.elapsed() < Duration::from_secs(5), "the upload never started");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(names_in(&staging).iter().any(|n| n.ends_with(".part")), "it's written to the staging folder");

    share.stop();
    tokio::time::timeout(Duration::from_secs(5), server).await.expect("a stop ends the upload").unwrap();
    tokio::time::timeout(Duration::from_secs(5), client).await.expect("the browser is cut off").unwrap();
    assert!(names_in(&staging).is_empty(), "the partial file is gone");
    assert!(names_in(&received_dir(dir.path())).is_empty());
    assert_eq!(share.status().activity[0].state, ActivityState::Failed);
    assert_eq!(share.inner.lock().in_flight, 0);
}

#[test]
fn leftover_partial_files_are_swept() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("0011223344556677.part");
    std::fs::write(&old, b"half").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    let fresh = dir.path().join("8899aabbccddeeff.part");
    std::fs::write(&fresh, b"being written").unwrap();
    let other = dir.path().join("keep.txt");
    std::fs::write(&other, b"not ours").unwrap();
    sweep_staging(dir.path());
    assert!(!old.exists(), "a leftover goes");
    assert!(fresh.exists(), "one still being written stays");
    assert!(other.exists(), "only partial files are touched");
    sweep_staging(&dir.path().join("missing"));
}

#[tokio::test]
async fn expiry_closes_the_listener() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    share.inner.lock().expires_at = Instant::now() + Duration::from_millis(100);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let accepting = tokio::spawn(accept_loop(share.inner.clone(), listener, slots));
    tokio::spawn(expire_when_due(share.inner.clone()));
    tokio::time::timeout(Duration::from_secs(5), accepting)
        .await
        .expect("the listener closes when the link expires")
        .unwrap();
    assert_eq!(share.status().ended, Some(Ended::Expired));
    assert!(TcpStream::connect(addr).await.is_err(), "nothing listens on the port any more");
}

/// 200 photos go one after another: the link doesn't end between two of them, but it does
/// within the hour.
#[tokio::test]
async fn the_link_stays_while_files_keep_coming() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    let left = || share.inner.lock().expires_at.saturating_duration_since(Instant::now());
    share.inner.lock().expires_at = Instant::now() + Duration::from_secs(5);
    assert!(exchange(&share, upload_request("a.txt", b"hi")).await.starts_with("HTTP/1.1 200"));
    assert!(left() > SENDING_GRACE - Duration::from_secs(10), "room for the next one: {:?}", left());

    // A download doesn't hold it open.
    share.inner.lock().expires_at = Instant::now() + Duration::from_secs(5);
    let id = share.inner.begin(Way::ToBrowser, "b.txt", "192.168.1.9".parse().unwrap(), 5);
    share.inner.finish(id, true, None);
    assert!(left() <= Duration::from_secs(5));

    // The hour is up.
    share.inner.lock().ends_by = Instant::now() + Duration::from_secs(8);
    assert!(exchange(&share, upload_request("c.txt", b"hi")).await.starts_with("HTTP/1.1 200"));
    assert!(left() <= Duration::from_secs(8));
    share.extend();
    assert!(left() > SENDING_GRACE, "More time starts it over");
}

#[tokio::test]
async fn a_refused_upload_hears_why_even_while_it_sends() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    share.inner.lock().received = MAX_RECEIVED;
    let answer = exchange(&share, upload_request("big.bin", &vec![7; 4_000_000])).await;
    assert!(answer.starts_with("HTTP/1.1 413"), "{answer}");
}

#[tokio::test]
async fn a_download_goes_on_where_it_was_cut_off() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, b"hello there").unwrap();
    let (share, _) = share(dir.path(), vec![path.clone()]);
    let ask = |extra: &str| format!("GET /{TOKEN}/f/1 HTTP/1.1\r\nHost: h\r\n{extra}\r\n").into_bytes();
    let whole = exchange(&share, ask("")).await;
    let etag = whole.lines().find_map(|l| l.strip_prefix("ETag: ")).unwrap().to_owned();
    let rest = exchange(&share, ask(&format!("Range: bytes=6-\r\nIf-Range: {etag}\r\n"))).await;
    assert!(rest.starts_with("HTTP/1.1 206"), "{rest}");
    assert!(rest.contains("Content-Range: bytes 6-10/11\r\n") && rest.ends_with("\r\n\r\nthere"));
    // Another version of the file, or a range that isn't its end: all of it.
    for extra in ["Range: bytes=6-\r\nIf-Range: \"old\"\r\n", "Range: bytes=2-4\r\n", "Range: bytes=11-\r\n"]
    {
        let answer = exchange(&share, ask(extra)).await;
        assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with("hello there"), "{extra}: {answer}");
    }
}

#[tokio::test]
async fn the_accept_path_turns_away_browsers_it_doesnt_admit() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    tokio::spawn(accept_loop(share.inner.clone(), listener, slots));
    let mut s = TcpStream::connect(addr).await.unwrap();
    let _ = s.write_all(format!("GET /{TOKEN}/list HTTP/1.1\r\nHost: h\r\n\r\n").as_bytes()).await;
    let mut answer = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), s.read_to_end(&mut answer)).await;
    assert!(read.is_ok(), "the connection is closed at once");
    assert!(answer.is_empty(), "loopback isn't a nearby device, so it gets no answer");
}

#[tokio::test]
async fn it_listens_only_on_the_addresses_it_can() {
    let unreachable: Ipv4Addr = "192.0.2.1".parse().unwrap();
    let (listeners, port) = bind_each(&[Ipv4Addr::LOCALHOST, unreachable], 0).await.unwrap();
    assert_ne!(port, 0);
    assert_eq!(listeners.len(), 1, "an address this device doesn't have is left out");
    assert_eq!(listeners[0].1.local_addr().unwrap(), SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
    assert!(matches!(bind_each(&[unreachable], 0).await, Err(StartError::Io(_))));
}

#[tokio::test]
async fn uploads_need_a_length_and_another_site_cant_send() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    let chunked = format!(
        "PUT /{TOKEN}/upload?name=a HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
    );
    assert!(exchange(&share, chunked.into_bytes()).await.starts_with("HTTP/1.1 411"));
    let foreign = format!(
        "PUT /{TOKEN}/upload?name=a HTTP/1.1\r\nHost: h\r\nOrigin: https://evil.example\r\nContent-Length: 1\r\n\r\nx"
    );
    assert!(exchange(&share, foreign.into_bytes()).await.starts_with("HTTP/1.1 403"));
    assert!(share.status().activity.is_empty());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn the_page_is_locked_down() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    let page = exchange(&share, format!("GET /{TOKEN}/ HTTP/1.1\r\nHost: h\r\n\r\n").into_bytes()).await;
    assert!(page.starts_with("HTTP/1.1 200"));
    assert!(page.contains("Content-Security-Policy: default-src 'none'"));
    let csp = page.lines().find(|l| l.starts_with("Content-Security-Policy:")).unwrap();
    assert!(csp.contains(&format!("script-src 'sha256-{}';", script_hash(PAGE))), "{csp}");
    assert!(!csp.contains("script-src 'unsafe-inline'"), "{csp}");
    assert!(page.contains("Referrer-Policy: no-referrer"));
    let wrong = exchange(&share, b"GET /nope/ HTTP/1.1\r\nHost: h\r\n\r\n".to_vec()).await;
    assert!(wrong.starts_with("HTTP/1.1 404"));
}

#[test]
fn the_script_is_named_by_its_hash() {
    // SHA-256 of "abc", base64.
    assert_eq!(script_hash("<p><script>abc</script></p>"), "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=");
    assert_eq!(PAGE.matches("<script>").count(), 1, "the CSP names one inline script");
}

#[test]
fn debug_output_leaves_out_the_link() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    let shown = format!("{share:?} {:?}", share.status());
    assert!(!shown.contains(TOKEN) && !shown.contains("http://"), "{shown}");
}

#[tokio::test]
async fn stopping_ends_the_link_and_marks_running_transfers() {
    let dir = tempfile::tempdir().unwrap();
    let (share, _) = share(dir.path(), Vec::new());
    let id = share.inner.begin(Way::ToBrowser, "a", "192.168.1.9".parse().unwrap(), 10);
    share.stop();
    let status = share.status();
    assert_eq!(status.ended, Some(Ended::Stopped));
    assert_eq!(status.activity[0].state, ActivityState::Failed);
    assert!(share.inner.closed.is_cancelled() && share.inner.stop.is_cancelled());
    share.inner.finish(id, true, None);
    assert_eq!(share.status().activity[0].state, ActivityState::Failed, "a stop isn't undone");
    share.extend();
    assert!(share.status().expires_at <= SystemTime::now() + LIFETIME);
}

#[test]
fn finished_activity_makes_room_but_running_stays() {
    let inner = test_inner(None, PathBuf::new(), Vec::new(), Arc::new(|| {}));
    let peer: IpAddr = "10.0.0.2".parse().unwrap();
    let running = inner.begin(Way::FromBrowser, "keep", peer, 1);
    for _ in 0..MAX_ACTIVITY + 5 {
        let id = inner.begin(Way::ToBrowser, "x", peer, 1);
        inner.finish(id, true, None);
    }
    let state = inner.lock();
    assert_eq!(state.activity.len(), MAX_ACTIVITY);
    assert!(state.activity.iter().any(|a| a.id == running));
}

#[test]
fn only_nearby_browsers_are_admitted() {
    let own = vec!["203.0.113.10/24".parse().unwrap()];
    let inner = test_inner(None, PathBuf::new(), own, Arc::new(|| {}));
    assert!(inner.admits("192.168.1.9".parse().unwrap()));
    assert!(inner.admits("203.0.113.77".parse().unwrap()), "an office numbered from a public range");
    assert!(!inner.admits("8.8.8.8".parse().unwrap()));
    assert!(!inner.admits("127.0.0.1".parse().unwrap()));
    assert!(!inner.admits("100.101.102.103".parse().unwrap()), "a carrier's shared range isn't nearby");

    let tailnet = vec!["192.168.1.20/24".parse().unwrap(), "100.64.1.2/32".parse().unwrap()];
    let on_tailnet = test_inner(None, PathBuf::new(), tailnet, Arc::new(|| {}));
    assert!(on_tailnet.admits("100.101.102.103".parse().unwrap()), "another device on this tailnet");
}
