// SPDX-License-Identifier: MPL-2.0
//! A pretend iPhone's share sheet sends with a key of its own (docs/protocol/send-helper.md):
//! what it may do, what it may not, and how the key goes.

use std::net::SocketAddr;

use nectarlink_core::send_helper::{CAP, HelperKey, ShareSender, SharedFile};
use nectarlink_protocol::{
    ALPN_PAIR, ALPN_SEND, ALPN_SESSION, Envelope,
    messages::{LinkOpen, SendHelperSet, SendNote, StreamHeader, types},
    read_frame, write_frame,
};

use super::*;

const WITHIN: Duration = Duration::from_secs(10);

struct Pair {
    pc: TestDevice,
    phone: TestDevice,
    pc_id: DeviceId,
    phone_id: DeviceId,
    key: HelperKey,
}

/// A PC that takes such keys and an iPhone whose share sheet has one.
async fn paired() -> Pair {
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[CAP]).await;
    let mut phone = start_iphone_in(tempfile::tempdir().unwrap()).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let key = HelperKey::generate();
    eventually("the PC offers it", || phone.node.takes_share_key(pc_id)).await;
    phone.node.set_share_key(pc_id, Some(key.public())).await.unwrap();
    Pair { pc, phone, pc_id, phone_id, key }
}

impl Pair {
    /// What the app writes down for its share sheet.
    async fn addrs(&self) -> Vec<SocketAddr> {
        self.phone.node.share_addrs(self.pc_id)
    }

    async fn sheet(&self) -> ShareSender {
        ShareSender::connect(&self.key, self.pc_id, &self.addrs().await, WITHIN).await.expect("connects")
    }
}

/// Whether the PC doesn't know the key (any more). Nothing else counts as that: a connection
/// that fails for another reason fails the test.
async fn turned_away(key: &HelperKey, pc: DeviceId, addrs: &[SocketAddr]) -> bool {
    let sheet = ShareSender::connect(key, pc, addrs, WITHIN).await.expect("a connection");
    let answer = sheet.send_text(&note(), "hello").await;
    sheet.close().await;
    match answer {
        Ok(()) => false,
        Err(Error::NotPaired) => true,
        Err(other) => panic!("neither taken nor turned away: {other:?}"),
    }
}

fn file(dir: &std::path::Path, name: &str, bytes: &[u8]) -> SharedFile {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    SharedFile { path, name: name.into(), folder: None }
}

/// A new ID for a text or a link, as the app's outbox makes them.
fn note() -> String {
    format!("{:032x}/0", rand::random::<u128>())
}

fn received(pc: &TestDevice) -> std::path::PathBuf {
    pc.dir.path().join("downloads")
}

/// A bare connection with `key`, to say things the share sheet's sender never would.
async fn bare(
    key: &HelperKey,
    pc: DeviceId,
    addrs: &[SocketAddr],
    alpn: &[u8],
) -> Option<iroh::endpoint::Connection> {
    bare_with(key, pc, addrs, alpn, iroh::endpoint::QuicTransportConfig::builder().build()).await
}

async fn bare_with(
    key: &HelperKey,
    pc: DeviceId,
    addrs: &[SocketAddr],
    alpn: &[u8],
    transport: iroh::endpoint::QuicTransportConfig,
) -> Option<iroh::endpoint::Connection> {
    use iroh::endpoint::presets;
    let endpoint = iroh::Endpoint::builder(presets::Minimal)
        .secret_key(iroh::SecretKey::from_bytes(key.secret()))
        .relay_mode(iroh::RelayMode::Disabled)
        .transport_config(transport)
        .bind()
        .await
        .unwrap();
    let id = iroh::PublicKey::from_bytes(&pc.0).unwrap();
    let addr = addrs.iter().fold(iroh::EndpointAddr::new(id), |to, a| to.with_ip_addr(*a));
    let conn = tokio::time::timeout(WITHIN, endpoint.connect(addr, alpn)).await.ok()?.ok()?;
    // Kept as long as the test: dropping it would end the connection.
    std::mem::forget(endpoint);
    Some(conn)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_share_sheet_hands_things_over_as_its_iphone() {
    let mut p = paired().await;
    p.pc.node.set_downloads_dir(received(&p.pc));
    let phone = p.phone_id;
    // The app sleeps meanwhile, and the PC goes on showing it so.
    p.phone.node.suspend(Duration::from_secs(4)).await;
    eventually("asleep", || p.pc.node.is_asleep(&phone)).await;

    let sheet = p.sheet().await;
    let src = tempfile::tempdir().unwrap();
    let big: Vec<u8> = (0..3_000_000u32).map(|i| i as u8).collect();
    let files = [file(src.path(), "a photo.jpg", &big), file(src.path(), "empty.txt", b"")];
    let seen = std::sync::Mutex::new(Vec::new());
    let id = "share-0123456789abcdef";
    with_timeout("files", sheet.send_files(id, &files, |done, all| seen.lock().unwrap().push((done, all))))
        .await
        .unwrap();
    let seen = seen.into_inner().unwrap();
    assert!(seen.is_sorted() && seen.last() == Some(&(3_000_000, 3_000_000)), "{:?}", seen.last());
    let arrived = wait_for(&mut p.pc, "the files", |e| match e {
        NodeEvent::Transfer(t) if t.device == phone && matches!(t.state, TransferState::Done { .. }) => {
            Some(t.clone())
        }
        _ => None,
    })
    .await;
    assert_eq!((arrived.id.as_str(), arrived.files), (id, 2));
    assert_eq!(std::fs::read(received(&p.pc).join("a photo.jpg")).unwrap(), big);
    // The same again, as an app does that never heard it was done: nothing is saved twice.
    with_timeout("again", sheet.send_files(id, &files, |_, _| {})).await.unwrap();
    assert_eq!(std::fs::read_dir(received(&p.pc)).unwrap().count(), 2);

    with_timeout("a text", sheet.send_text(&note(), "from the share sheet")).await.unwrap();
    assert_eq!(
        p.pc.platform.clipboard.lock().unwrap().last().map(String::as_str),
        Some("from the share sheet")
    );
    with_timeout("a link", sheet.send_link(&note(), "https://example.org/", None)).await.unwrap();
    assert_eq!(*p.pc.platform.links.lock().unwrap(), ["https://example.org/"]);
    assert!(sheet.send_link(&note(), "file:///etc/passwd", None).await.is_err(), "only web links");
    sheet.close().await;

    assert!(p.pc.node.is_asleep(&phone), "a share sheet isn't its app");
    assert!(p.pc.node.session_epoch(&phone).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_iphones_switches_count_for_its_share_sheet() {
    let p = paired().await;
    let sheet = p.sheet().await;
    let src = tempfile::tempdir().unwrap();
    let files = [file(src.path(), "a.txt", b"hello")];
    for toggle in ["files", "clipboard_receive", "links"] {
        p.pc.node.set_device_toggle(p.phone_id, toggle, false).unwrap();
    }
    assert!(matches!(
        sheet.send_files("share-0123456789abcde1", &files, |_, _| {}).await,
        Err(Error::Denied)
    ));
    assert!(matches!(sheet.send_text(&note(), "no").await, Err(Error::Denied)));
    assert!(matches!(sheet.send_link(&note(), "https://example.org/", None).await, Err(Error::Denied)));
    assert!(
        p.pc.platform.clipboard.lock().unwrap().is_empty() && p.pc.platform.links.lock().unwrap().is_empty()
    );
    for toggle in ["files", "clipboard_receive", "links"] {
        p.pc.node.set_device_toggle(p.phone_id, toggle, true).unwrap();
    }
    sheet.send_files("share-0123456789abcde2", &files, |_, _| {}).await.unwrap();
    // Ten texts and links a minute.
    let mut sent = 0;
    while sheet.send_text(&note(), "again").await.is_ok() {
        sent += 1;
        assert!(sent < 20, "no limit");
    }
    assert!(sent <= 10);
    sheet.close().await;

    // "USB only" keeps a share sheet out as it does the app, also one that's connected.
    let addrs = p.addrs().await;
    let sheet = p.sheet().await;
    p.pc.node.set_usb_only(true);
    assert!(matches!(sheet.send_link(&note(), "https://example.org/", None).await, Err(Error::Offline)));
    sheet.close().await;
    if let Ok(sheet) = ShareSender::connect(&p.key, p.pc_id, &addrs, WITHIN).await {
        assert!(matches!(sheet.send_text(&note(), "no").await, Err(Error::Offline)));
    }
}

/// A lost iPhone or a deleted app: the key ends by itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_runs_out_without_its_app() {
    let p = paired().await;
    p.phone.node.shutdown().await;
    let TestDevice { node, mut dir, .. } = p.pc;
    node.shutdown().await;
    drop(node);
    let day = 24 * 60 * 60;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    for (days, holds) in [(29, true), (31, false)] {
        let db = rusqlite::Connection::open(dir.path().join("nectarlink.db")).unwrap();
        let aged = format!("{} {}", hex(&p.key.public()), now - days * day);
        let changed =
            db.execute("UPDATE meta SET value = ?1 WHERE key LIKE 'send_helper:%'", [aged]).unwrap();
        assert_eq!(changed, 1);
        drop(db);
        let pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
        pc.node.update_power(PowerLevel::NotApplicable, vec![CAP.into()]).await;
        let addrs = pc.node.direct_addrs().await;
        assert_eq!(!turned_away(&p.key, p.pc_id, &addrs).await, holds, "after {days} days");
        pc.node.shutdown().await;
        dir = pc.dir;
    }
}

fn hex(id: &DeviceId) -> String {
    id.0.iter().map(|b| format!("{b:02x}")).collect()
}

/// The key opens its own door and no other, and nobody else's key opens that one.
#[tokio::test(flavor = "multi_thread")]
async fn the_key_opens_nothing_else() {
    let p = paired().await;
    let addrs = p.addrs().await;
    // No session, and no pairing, also while the PC takes one.
    p.pc.node.pairing_start_qr().await.unwrap();
    let paired_before = p.pc.node.paired_devices().unwrap().len();
    for alpn in [ALPN_SESSION, ALPN_PAIR] {
        let Some(conn) = bare(&p.key, p.pc_id, &addrs, alpn).await else { continue };
        if alpn == ALPN_SESSION {
            with_timeout("the PC ends it", conn.closed()).await;
        } else {
            conn.close(0u32.into(), b"");
        }
    }
    assert_eq!(p.pc.node.paired_devices().unwrap().len(), paired_before);

    // On its own door: a stranger's key, and streams that aren't for it.
    assert!(turned_away(&HelperKey::generate(), p.pc_id, &addrs).await);
    let conn = bare(&p.key, p.pc_id, &addrs, ALPN_SEND).await.expect("a known key");
    for (svc, op, v) in
        [("mirror", "video", 1), ("storage", "read", 1), ("clip", "image", 1), ("send", "other", 1)]
    {
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        let header = StreamHeader { svc: svc.into(), op: op.into(), v };
        write_frame(&mut send, &Envelope::new(types::STREAM, &header).unwrap().to_cbor()).await.unwrap();
        let reply = with_timeout("an answer", read_frame(&mut recv)).await.unwrap().unwrap();
        let reply = Envelope::from_cbor(&reply).unwrap();
        assert!(reply.expect(types::OK).is_err(), "{svc}.{op}");
    }
    // A message that isn't a text or a link, and IDs nobody makes.
    let link = Envelope::new(types::LINK_OPEN, &LinkOpen { url: "https://example.org/".into(), title: None });
    let link = link.unwrap();
    let long = "x".repeat(101);
    for (id, message) in [
        ("a/0", Envelope::empty(types::PC_POWER)),
        ("a/0", Envelope::empty(types::UNLOCK_FROM_PHONE)),
        ("a/0", Envelope::empty(types::SEND_HELPER_SET)),
        ("", link.clone()),
        ("a b", link.clone()),
        (&long, link),
    ] {
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        let header = StreamHeader { svc: "send".into(), op: "note".into(), v: 0 };
        let by = SendNote { id: id.into() };
        for env in [
            Envelope::new(types::STREAM, &header).unwrap(),
            Envelope::new(types::SEND_NOTE, &by).unwrap(),
            message.clone(),
        ] {
            write_frame(&mut send, &env.to_cbor()).await.unwrap();
        }
        let reply = with_timeout("an answer", read_frame(&mut recv)).await.unwrap().unwrap();
        assert!(Envelope::from_cbor(&reply).unwrap().expect(types::OK).is_err(), "{}", message.t);
    }
    assert!(p.pc.platform.links.lock().unwrap().is_empty() && p.pc.platform.power.lock().unwrap().is_empty());
}

/// Nobody gives a key that's someone else's, and each device has one at most.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_belongs_to_one_iphone() {
    let mut p = paired().await;
    let mut other = start_iphone_in(tempfile::tempdir().unwrap()).await;
    pair_qr(&mut p.pc, &mut other).await;
    let other_id = other.node.device_id();
    let set = |key: DeviceId| Envelope::new(types::SEND_HELPER_SET, &SendHelperSet { key: key.0 }).unwrap();
    for taken in [p.key.public(), p.pc_id, p.phone_id, other_id] {
        let answer = other.node.request_for_test(p.pc_id, set(taken)).await;
        assert!(matches!(answer, Err(Error::Denied)), "{answer:?}");
    }
    // The first iPhone's still works, until it has another.
    let addrs = p.addrs().await;
    assert!(!turned_away(&p.key, p.pc_id, &addrs).await);
    let newer = HelperKey::generate();
    p.phone.node.set_share_key(p.pc_id, Some(newer.public())).await.unwrap();
    assert!(turned_away(&p.key, p.pc_id, &addrs).await);
    assert!(!turned_away(&newer, p.pc_id, &addrs).await);

    // Another PC can't give one at all.
    let mut laptop = device_with("Laptop", DeviceKind::Laptop, &[]).await;
    pair_qr(&mut p.pc, &mut laptop).await;
    let answer = laptop.node.request_for_test(p.pc_id, set(HelperKey::generate().public())).await;
    assert!(matches!(answer, Err(Error::Denied)), "{answer:?}");
}

/// A file that's on its way when the key goes doesn't arrive.
async fn ends_a_transfer(take_away: impl AsyncFnOnce(&Pair)) {
    let p = paired().await;
    p.pc.node.set_downloads_dir(received(&p.pc));
    let addrs = p.addrs().await;
    let sheet = Arc::new(p.sheet().await);
    let src = tempfile::tempdir().unwrap();
    let big = file(src.path(), "film.mp4", &vec![7; 64 * 1024 * 1024]);
    let (tell, mut started) = tokio::sync::mpsc::unbounded_channel();
    let sending = tokio::spawn({
        let sheet = sheet.clone();
        async move {
            let progress = |done, _| {
                if done > 1_000_000 {
                    let _ = tell.send(());
                    // Slow enough to be cut off in the middle.
                    std::thread::sleep(Duration::from_millis(20));
                }
            };
            sheet.send_files("share-0123456789abcde3", &[big], progress).await
        }
    });
    with_timeout("it's under way", started.recv()).await.unwrap();
    take_away(&p).await;
    let ended = with_timeout("it ends", sending).await.unwrap();
    assert!(matches!(ended, Err(Error::NotPaired | Error::Offline)), "{ended:?}");
    assert!(!received(&p.pc).join("film.mp4").exists());
    assert!(turned_away(&p.key, p.pc_id, &addrs).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn unpairing_on_the_pc_ends_what_the_share_sheet_sends() {
    ends_a_transfer(async |p| p.pc.node.unpair(p.phone_id).await.unwrap()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unpairing_on_the_iphone_ends_what_its_share_sheet_sends() {
    ends_a_transfer(async |p| p.phone.node.unpair(p.pc_id).await.unwrap()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_it_off_in_the_app_ends_what_the_share_sheet_sends() {
    ends_a_transfer(async |p| p.phone.node.set_share_key(p.pc_id, None).await.unwrap()).await;
}

/// iOS ends the share sheet halfway: its app finishes the same transfer.
#[tokio::test(flavor = "multi_thread")]
async fn the_app_finishes_what_its_share_sheet_began() {
    let mut p = paired().await;
    p.pc.node.set_downloads_dir(received(&p.pc));
    let sheet = Arc::new(p.sheet().await);
    let src = tempfile::tempdir().unwrap();
    let bytes: Vec<u8> = (0..24 * 1024 * 1024u32).map(|i| (i / 7) as u8).collect();
    let film = SharedFile { folder: Some("Trip/Day 1".into()), ..file(src.path(), "film.mp4", &bytes) };
    let id = "share-0123456789abcde4";
    let stop = sheet.clone();
    let cut = sheet
        .send_files(id, std::slice::from_ref(&film), move |done, _| {
            if done > 12 * 1024 * 1024 {
                stop.stop();
            }
            std::thread::sleep(Duration::from_millis(1));
        })
        .await;
    assert!(matches!(cut, Err(Error::Cancelled)), "{cut:?}");
    sheet.close().await;

    let phone = p.phone_id;
    // The PC notes that it goes on later; what it says from then on is of the app's part.
    wait_for(&mut p.pc, "the share sheet gone", |e| match e {
        NodeEvent::Transfer(t) if t.id == id => (t.state == TransferState::Waiting).then_some(()),
        _ => None,
    })
    .await;
    let again = || {
        let file = OutgoingFile {
            name: "film.mp4".into(),
            folder: Some("Trip/Day 1".into()),
            source: FileSource::Path(src.path().join("film.mp4")),
        };
        p.phone.node.finish_shared_files(p.pc_id, id.into(), vec![file])
    };
    assert_eq!(again().await.unwrap(), id);
    assert_eq!(again().await.unwrap(), id, "it's on its way already");
    let mut first = None;
    let done = wait_for(&mut p.pc, "the film", |e| match e {
        NodeEvent::Transfer(t) if t.device == phone && t.id == id => {
            if t.state == TransferState::Running {
                first.get_or_insert(t.done);
            }
            matches!(t.state, TransferState::Done { .. }).then_some(t.total)
        }
        _ => None,
    })
    .await;
    assert_eq!(done, bytes.len() as u64);
    assert!(first.is_some_and(|done| done > 0), "it went on where the share sheet stopped: {first:?}");
    let arrived = received(&p.pc).join("Trip").join("Day 1").join("film.mp4");
    assert_eq!(std::fs::read(arrived).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(received(&p.pc)).unwrap().count(), 1, "one folder, once");
}

/// iOS ends the share sheet after the PC took something and before the sheet heard so: the
/// app sends it again, and the PC takes it once.
#[tokio::test(flavor = "multi_thread")]
async fn a_text_and_a_link_are_taken_once() {
    let p = paired().await;
    let sheet = p.sheet().await;
    let (text, link) = (note(), note());
    for _ in 0..2 {
        sheet.send_text(&text, "copied").await.unwrap();
        sheet.send_link(&link, "https://example.org/", None).await.unwrap();
    }
    sheet.close().await;
    let app = &p.phone.node;
    app.finish_shared_text(p.pc_id, &text, "copied").await.unwrap();
    app.finish_shared_link(p.pc_id, &link, "https://example.org/", None).await.unwrap();
    assert_eq!(*p.pc.platform.clipboard.lock().unwrap(), ["copied"]);
    assert_eq!(*p.pc.platform.links.lock().unwrap(), ["https://example.org/"]);

    // What never got there comes from the app, once however often it tries.
    let (text, link) = (note(), note());
    let both = tokio::join!(
        app.finish_shared_text(p.pc_id, &text, "later"),
        app.finish_shared_text(p.pc_id, &text, "later"),
        app.finish_shared_link(p.pc_id, &link, "https://example.org/b", Some("B")),
        app.finish_shared_link(p.pc_id, &link, "https://example.org/b", Some("B")),
    );
    assert!(both.0.is_ok() && both.1.is_ok() && both.2.is_ok() && both.3.is_ok());
    assert_eq!(*p.pc.platform.clipboard.lock().unwrap(), ["copied", "later"]);
    assert_eq!(p.pc.platform.links.lock().unwrap().len(), 2);

    // What was refused counts as not taken.
    let refused = note();
    p.pc.node.set_device_toggle(p.phone_id, "links", false).unwrap();
    let ask = || app.finish_shared_link(p.pc_id, &refused, "https://example.org/c", None);
    assert!(matches!(ask().await, Err(Error::Denied)));
    p.pc.node.set_device_toggle(p.phone_id, "links", true).unwrap();
    ask().await.unwrap();
    assert_eq!(p.pc.platform.links.lock().unwrap().len(), 3);

    // Another iPhone's ID is another one.
    let mut pc = p.pc;
    let mut other = start_iphone_in(tempfile::tempdir().unwrap()).await;
    pair_qr(&mut pc, &mut other).await;
    eventually("the PC offers it", || other.node.takes_share_key(p.pc_id)).await;
    other.node.finish_shared_text(p.pc_id, &text, "theirs").await.unwrap();
    assert_eq!(pc.platform.clipboard.lock().unwrap().last().map(String::as_str), Some("theirs"));

    pc.node.shutdown().await;
    eventually("the PC is gone", || p.phone.node.session_epoch(&p.pc_id).is_none()).await;
    let gone = p.phone.node.finish_shared_text(p.pc_id, &note(), "x").await;
    assert!(matches!(gone, Err(Error::Offline)), "{gone:?}");
}

/// The PC is told of a key it wasn't there for, and that it's gone, and keeps it over a
/// restart. One that doesn't take keys never hears of any.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_reaches_the_pc_at_the_next_connection() {
    let mut p = paired().await;
    let newer = HelperKey::generate();
    p.phone.node.set_reconnect(p.pc_id, false).unwrap();
    eventually("apart", || p.pc.node.session_epoch(&p.phone_id).is_none()).await;
    p.phone.node.set_share_key(p.pc_id, Some(newer.public())).await.unwrap();
    p.phone.node.set_reconnect(p.pc_id, true).unwrap();
    wait_online(&mut p.pc, p.phone_id).await;
    let addrs = p.addrs().await;
    let deadline = tokio::time::Instant::now() + WAIT;
    while turned_away(&newer, p.pc_id, &addrs).await {
        assert!(tokio::time::Instant::now() < deadline, "the PC never heard of the new key");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    p.pc.node.shutdown().await;
    let TestDevice { node, dir, .. } = p.pc;
    drop(node);
    let pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    let addrs = pc.node.direct_addrs().await;
    assert!(turned_away(&newer, p.pc_id, &addrs).await, "it doesn't offer it now");
    pc.node.update_power(PowerLevel::NotApplicable, vec![CAP.into()]).await;
    assert!(!turned_away(&newer, p.pc_id, &addrs).await, "it kept the key");
}

/// Strangers are turned away before anything is done for them, however many there are, and
/// the iPhone's own share sheet gets through between them.
#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_strangers_changes_nothing() {
    let p = paired().await;
    let addrs = p.addrs().await;
    let mut strangers = tokio::task::JoinSet::new();
    for _ in 0..60 {
        let (addrs, pc) = (addrs.clone(), p.pc_id);
        // That many at once may also run out of time.
        strangers.spawn(async move {
            match ShareSender::connect(&HelperKey::generate(), pc, &addrs, WITHIN).await {
                Ok(sheet) => sheet.send_text(&note(), "hello").await.is_err(),
                Err(_) => true,
            }
        });
    }
    let sheet = p.sheet().await;
    with_timeout("a text between them", sheet.send_text(&note(), "still here")).await.unwrap();
    while let Some(away) = strangers.join_next().await {
        assert!(away.unwrap());
    }
    assert_eq!(p.pc.platform.clipboard.lock().unwrap().len(), 1);
    assert!(p.pc.node.session_epoch(&p.phone_id).is_some(), "the app's own session is unharmed");
    assert_eq!(warnings_about_strangers(), Vec::<String>::new(), "nor do they fill the log");
}

/// Whoever takes no answers can't stop the PC from looking whether it still may send.
#[tokio::test(flavor = "multi_thread")]
async fn a_sender_that_takes_no_answers_holds_nothing_up() {
    let p = paired().await;
    let addrs = p.addrs().await;
    // It lets the PC write nothing at all on the streams it opens.
    let deaf = iroh::endpoint::QuicTransportConfig::builder().stream_receive_window(0u32.into()).build();
    let conn = bare_with(&p.key, p.pc_id, &addrs, ALPN_SEND, deaf).await.expect("a known key");
    let mut open = Vec::new();
    // Four that say nothing yet, and one too many, which is turned away.
    for _ in 0..5 {
        let (mut send, recv) = conn.open_bi().await.unwrap();
        // The PC hears of a stream with its first bytes: the start of a frame's length.
        send.write_all(&[0x80]).await.unwrap();
        open.push((send, recv));
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    // Only looking the key up again tells: nothing closes the connection by itself.
    p.pc.node.update_power(PowerLevel::NotApplicable, Vec::new()).await;
    let (mut send, _recv) = conn.open_bi().await.unwrap();
    send.write_all(&[0x80]).await.unwrap();
    tokio::time::timeout(Duration::from_secs(6), conn.closed()).await.expect("the PC looked again");
}

/// What waits its turn when the key or the pairing goes isn't done any more.
#[tokio::test(flavor = "multi_thread")]
async fn what_waits_its_turn_ends_with_the_key_and_the_pairing() {
    use std::sync::atomic::Ordering;
    for unpairs in [false, true] {
        let p = paired().await;
        let sheet = Arc::new(p.sheet().await);
        p.pc.platform.link_opens_ms.store(1500, Ordering::SeqCst);
        // The link is being opened, so the text waits.
        let send = |text: bool| {
            let sheet = sheet.clone();
            tokio::spawn(async move {
                if text {
                    sheet.send_text(&note(), "too late").await
                } else {
                    sheet.send_link(&note(), "https://example.org/", None).await
                }
            })
        };
        let link = send(false);
        tokio::time::sleep(Duration::from_millis(300)).await;
        let text = send(true);
        tokio::time::sleep(Duration::from_millis(300)).await;
        if unpairs {
            p.pc.node.unpair(p.phone_id).await.unwrap();
        } else {
            p.phone.node.set_share_key(p.pc_id, None).await.unwrap();
        }
        assert!(link.await.unwrap().is_err() && text.await.unwrap().is_err());
        eventually("the link was open already", || p.pc.platform.links.lock().unwrap().len() == 1).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(p.pc.platform.clipboard.lock().unwrap().is_empty(), "unpaired: {unpairs}");
    }
}

/// The same for links past the pace at which one device may open them, from its app.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_that_waits_for_its_pace_ends_with_the_pairing() {
    let p = paired().await;
    let (app, pc_id) = (p.phone.node.clone(), p.pc_id);
    let mut links = tokio::task::JoinSet::new();
    for n in 0..40 {
        let app = app.clone();
        let url = format!("https://example.org/{n}");
        links.spawn(async move { app.finish_shared_link(pc_id, &note(), &url, None).await });
    }
    let opened = || p.pc.platform.links.lock().unwrap().len();
    eventually("as many as go at once", || opened() >= 30).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    p.pc.node.unpair(p.phone_id).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let before = opened();
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(opened(), before, "none opened once it was unpaired");
}

/// One device's slow links hold up nobody else's texts.
#[tokio::test(flavor = "multi_thread")]
async fn devices_dont_wait_for_each_other() {
    let mut p = paired().await;
    let mut other = start_iphone_in(tempfile::tempdir().unwrap()).await;
    pair_qr(&mut p.pc, &mut other).await;
    eventually("the PC offers it", || other.node.takes_share_key(p.pc_id)).await;
    p.pc.platform.link_opens_ms.store(4000, std::sync::atomic::Ordering::SeqCst);
    let (app, pc_id) = (p.phone.node.clone(), p.pc_id);
    let slow =
        tokio::spawn(
            async move { app.finish_shared_link(pc_id, &note(), "https://example.org/", None).await },
        );
    tokio::time::sleep(Duration::from_millis(500)).await;
    let id = note();
    let text = other.node.finish_shared_text(p.pc_id, &id, "theirs");
    tokio::time::timeout(Duration::from_secs(2), text).await.expect("at once").unwrap();
    assert!(!slow.is_finished());
    slow.await.unwrap().unwrap();
}

/// The app's switch goes off, or on again, just as the PC hears of the key: what counts is
/// what the user did last.
#[tokio::test(flavor = "multi_thread")]
async fn the_last_word_about_a_key_counts() {
    let p = paired().await;
    let addrs = p.addrs().await;
    let app = |key: Option<DeviceId>| {
        let (node, pc) = (p.phone.node.clone(), p.pc_id);
        tokio::spawn(async move { node.set_share_key(pc, key).await })
    };
    // The PC is about to hear of the key when it's taken away.
    let mut hold = p.phone.node.hold_at("share_key.read");
    let set = app(Some(p.key.public()));
    with_timeout("it's about to be said", hold.reached()).await;
    let clear = app(None);
    tokio::time::sleep(Duration::from_millis(500)).await;
    drop(hold);
    set.await.unwrap().unwrap();
    clear.await.unwrap().unwrap();
    assert!(turned_away(&p.key, p.pc_id, &addrs).await, "taken away");

    // The PC just dropped the old one when there's a new one.
    app(Some(p.key.public())).await.unwrap().unwrap();
    let mut hold = p.phone.node.hold_at("share_key.cleared");
    let clear = app(None);
    with_timeout("the PC dropped it", hold.reached()).await;
    let newer = HelperKey::generate();
    let set = app(Some(newer.public()));
    tokio::time::sleep(Duration::from_millis(500)).await;
    drop(hold);
    clear.await.unwrap().unwrap();
    set.await.unwrap().unwrap();
    assert!(!turned_away(&newer, p.pc_id, &addrs).await, "the new one counts");
    assert!(turned_away(&p.key, p.pc_id, &addrs).await);
}

/// A device that's paired later isn't let in as another one that had claimed its key.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_claimed_before_its_device_was_paired_opens_nothing() {
    let mut p = paired().await;
    let mut later = device("Later", DeviceKind::Phone).await;
    p.phone.node.set_share_key(p.pc_id, Some(later.node.device_id())).await.unwrap();
    // Tests keep it unsealed: five bytes, then the key.
    let kept = std::fs::read(later.dir.path().join("identity.key")).unwrap();
    let own = HelperKey::from_secret(kept[kept.len() - 32..].try_into().unwrap());
    assert_eq!(own.public(), later.node.device_id());
    let addrs = p.addrs().await;
    assert!(!turned_away(&own, p.pc_id, &addrs).await, "nobody's so far, so it's the iPhone's");
    pair_qr(&mut p.pc, &mut later).await;
    let later_id = later.node.device_id();
    // Not two with one ID at a time: the PC would answer the other one.
    later.node.shutdown().await;
    eventually("it's gone", || p.pc.node.session_epoch(&later_id).is_none()).await;
    let sheet = ShareSender::connect(&own, p.pc_id, &addrs, WITHIN).await.expect("a connection");
    let answer = sheet.send_text(&note(), "as somebody else").await;
    assert!(matches!(answer, Err(Error::NotPaired)), "{answer:?}");
    assert_eq!(p.pc.platform.clipboard.lock().unwrap().len(), 1, "only the one from before");
}

/// "USB only" and "Stop reconnecting" on the PC end what a share sheet has open, at once.
#[tokio::test(flavor = "multi_thread")]
async fn the_pcs_switches_end_a_share_sheets_connection() {
    for usb_only in [true, false] {
        let p = paired().await;
        let conn = bare(&p.key, p.pc_id, &p.addrs().await, ALPN_SEND).await.expect("a known key");
        // Once a stream was answered, the PC knows the connection.
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        let header = StreamHeader { svc: "send".into(), op: "other".into(), v: 1 };
        write_frame(&mut send, &Envelope::new(types::STREAM, &header).unwrap().to_cbor()).await.unwrap();
        with_timeout("an answer", read_frame(&mut recv)).await.unwrap().unwrap();
        if usb_only {
            p.pc.node.set_usb_only(true);
        } else {
            p.pc.node.set_reconnect(p.phone_id, false).unwrap();
        }
        let closed = tokio::time::timeout(Duration::from_secs(3), conn.closed()).await;
        closed.unwrap_or_else(|_| panic!("still open, usb only: {usb_only}"));
    }
}
