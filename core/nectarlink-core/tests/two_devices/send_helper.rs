// SPDX-License-Identifier: MPL-2.0
//! A pretend iPhone's share sheet sends with a key of its own (docs/protocol/send-helper.md):
//! what it may do, what it may not, and how the key goes.

use std::net::SocketAddr;

use nectarlink_core::send_helper::{CAP, HelperKey, ShareSender, SharedFile};
use nectarlink_protocol::{
    ALPN_PAIR, ALPN_SEND, ALPN_SESSION, Envelope,
    messages::{SendHelperSet, StreamHeader, types},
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
    async fn addrs(&self) -> Vec<SocketAddr> {
        self.pc.node.direct_addrs().await
    }

    async fn sheet(&self) -> ShareSender {
        ShareSender::connect(&self.key, self.pc_id, &self.addrs().await, WITHIN).await.expect("connects")
    }
}

/// Something the key may not do any more, or never could: the PC ends the connection.
async fn turned_away(key: &HelperKey, pc: DeviceId, addrs: &[SocketAddr]) -> bool {
    let Ok(sheet) = ShareSender::connect(key, pc, addrs, WITHIN).await else { return true };
    let refused = matches!(sheet.send_text("hello").await, Err(Error::NotPaired | Error::Offline));
    sheet.close().await;
    refused
}

fn file(dir: &std::path::Path, name: &str, bytes: &[u8]) -> SharedFile {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    SharedFile { path, name: name.into() }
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
    use iroh::endpoint::presets;
    let endpoint = iroh::Endpoint::builder(presets::Minimal)
        .secret_key(iroh::SecretKey::from_bytes(key.secret()))
        .relay_mode(iroh::RelayMode::Disabled)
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

    with_timeout("a text", sheet.send_text("from the share sheet")).await.unwrap();
    assert_eq!(
        p.pc.platform.clipboard.lock().unwrap().last().map(String::as_str),
        Some("from the share sheet")
    );
    with_timeout("a link", sheet.send_link("https://example.org/", None)).await.unwrap();
    assert_eq!(*p.pc.platform.links.lock().unwrap(), ["https://example.org/"]);
    assert!(sheet.send_link("file:///etc/passwd", None).await.is_err(), "only web links");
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
    assert!(matches!(sheet.send_text("no").await, Err(Error::Denied)));
    assert!(matches!(sheet.send_link("https://example.org/", None).await, Err(Error::Denied)));
    assert!(
        p.pc.platform.clipboard.lock().unwrap().is_empty() && p.pc.platform.links.lock().unwrap().is_empty()
    );
    for toggle in ["files", "clipboard_receive", "links"] {
        p.pc.node.set_device_toggle(p.phone_id, toggle, true).unwrap();
    }
    sheet.send_files("share-0123456789abcde2", &files, |_, _| {}).await.unwrap();
    // Ten texts and links a minute.
    let mut sent = 0;
    while sheet.send_text("again").await.is_ok() {
        sent += 1;
        assert!(sent < 20, "no limit");
    }
    assert!(sent <= 10);
    sheet.close().await;

    // "USB only" keeps a share sheet out as it does the app.
    let addrs = p.addrs().await;
    p.pc.node.set_usb_only(true);
    assert!(turned_away(&p.key, p.pc_id, &addrs).await);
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
    // A message that isn't a text or a link.
    for t in [types::PC_POWER, types::UNLOCK_FROM_PHONE, types::SEND_HELPER_SET] {
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        let header = StreamHeader { svc: "send".into(), op: "note".into(), v: 0 };
        write_frame(&mut send, &Envelope::new(types::STREAM, &header).unwrap().to_cbor()).await.unwrap();
        write_frame(&mut send, &Envelope::empty(t).to_cbor()).await.unwrap();
        let reply = with_timeout("an answer", read_frame(&mut recv)).await.unwrap().unwrap();
        assert!(Envelope::from_cbor(&reply).unwrap().expect(types::OK).is_err(), "{t}");
    }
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
    let film = file(src.path(), "film.mp4", &bytes);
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

    // A second share sheet stands in for the app here: what counts is the ID, and that the
    // PC keeps it for the iPhone and not for the key.
    let phone = p.phone_id;
    let first = std::sync::Mutex::new(None);
    let again = p.sheet().await;
    with_timeout(
        "the rest",
        again.send_files(id, &[film], |done, _| {
            first.lock().unwrap().get_or_insert(done);
        }),
    )
    .await
    .unwrap();
    assert!(first.into_inner().unwrap().is_some_and(|done| done > 0), "it went on where it stopped");
    wait_for(&mut p.pc, "the film", |e| match e {
        NodeEvent::Transfer(t) if t.device == phone && matches!(t.state, TransferState::Done { .. }) => {
            Some(())
        }
        _ => None,
    })
    .await;
    assert_eq!(std::fs::read(received(&p.pc).join("film.mp4")).unwrap(), bytes);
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
        strangers.spawn(async move { turned_away(&HelperKey::generate(), pc, &addrs).await });
    }
    let sheet = p.sheet().await;
    with_timeout("a text between them", sheet.send_text("still here")).await.unwrap();
    while let Some(away) = strangers.join_next().await {
        assert!(away.unwrap());
    }
    assert_eq!(p.pc.platform.clipboard.lock().unwrap().len(), 1);
    assert!(p.pc.node.session_epoch(&p.phone_id).is_some(), "the app's own session is unharmed");
}
