// SPDX-License-Identifier: MPL-2.0
//! What a pretend iPhone does when its doorbell rang (docs/protocol/doorbell.md): it comes
//! by for what waits, without being connected.

use iroh::endpoint::{Connection, presets};
use nectarlink_core::{
    NoteState, Visit,
    doorbell::{Wants, hello, next_counter},
};
use nectarlink_protocol::{
    ALPN_VISIT, Envelope,
    messages::{StreamHeader, types},
    read_frame, write_frame,
};

use super::{
    chat::{notes, texts, told},
    doorbell::{Bluetooth, paired, set_up, sleeps},
    *,
};

const WITHIN: Duration = Duration::from_secs(10);
const MB: usize = 1024 * 1024;

struct Rung {
    pc: TestDevice,
    phone: TestDevice,
    bluetooth: Arc<Bluetooth>,
    pc_id: DeviceId,
    phone_id: DeviceId,
    /// The doorbell's.
    key: [u8; 32],
}

/// A PC and an iPhone that's asleep and has its doorbell set up.
async fn asleep() -> Rung {
    let (pc, phone, bluetooth, pc_id, phone_id) = paired().await;
    phone.node.set_downloads_dir(phone.dir.path().join("downloads"));
    let key = set_up(&pc, &phone, &bluetooth).await;
    sleeps(&pc, &phone).await;
    Rung { pc, phone, bluetooth, pc_id, phone_id, key }
}

impl Rung {
    async fn visit(&self) -> Result<Visit, Error> {
        with_timeout("a visit", self.phone.node.visit(self.pc_id, WITHIN)).await
    }

    fn waiting(&self) -> usize {
        self.pc.node.send_queue(Some(self.phone_id)).unwrap().len()
    }

    fn links(&self) -> Vec<String> {
        self.phone.platform.links.lock().unwrap().clone()
    }

    /// The PC's notes to the iPhone, and how far each got.
    fn sent(&self) -> Vec<(String, NoteState)> {
        notes(&self.pc, self.phone_id)
    }

    /// The same with the PC's app started again: it has nothing left to prove to the iPhone,
    /// and rings only for what waits.
    async fn with_the_pc_started_again(self) -> Rung {
        let Rung { pc, phone, bluetooth, pc_id, phone_id, key } = self;
        bluetooth.reaches(false);
        pc.node.shutdown().await;
        let TestDevice { node, dir, .. } = pc;
        drop(node);
        let pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
        pc.node.set_doorbell(bluetooth.clone());
        bluetooth.reaches(true);
        Rung { pc, phone, bluetooth, pc_id, phone_id, key }
    }

    fn arrived(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.phone.dir.path().join("downloads").join(name)).ok()
    }
}

fn link(n: usize) -> String {
    format!("https://nectarlink.org/{n}")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rung_iphone_takes_whats_small_and_stays_asleep() {
    let mut r = asleep().await;
    let nothing = r.visit().await.unwrap();
    assert_eq!(nothing, Visit::default());
    wait_for(&mut r.pc, "word of the visit", |e| matches!(e, NodeEvent::Visited { .. }).then_some(())).await;

    let src = tempfile::tempdir().unwrap();
    let (film, note) = (vec![7; 3 * MB], b"a small note".to_vec());
    let files = |name: &str, bytes: &[u8]| vec![outgoing(src.path(), name, bytes)];
    r.pc.node.send_files(r.phone_id, files("film.mp4", &film)).await.unwrap();
    r.pc.node.send_files(r.phone_id, files("note.txt", &note)).await.unwrap();
    r.pc.node.open_link(r.phone_id, link(1)).await.unwrap();
    r.pc.node.send_clipboard(r.phone_id, "copied".into()).await.unwrap();
    eventually("all of it waits", || r.waiting() == 4).await;

    let visit = r.visit().await.unwrap();
    let left = (visit.files, visit.bytes, visit.names.as_slice());
    assert_eq!((visit.received, left), (3, (1, 3 * MB as u64, &["film.mp4".to_owned()][..])));
    assert_eq!(r.links(), [link(1)]);
    assert_eq!(*r.phone.platform.clipboard.lock().unwrap(), ["copied"]);
    assert_eq!(r.arrived("note.txt").as_deref(), Some(&note[..]));
    assert!(r.arrived("film.mp4").is_none());
    eventually("only the film waits", || r.waiting() == 1).await;

    // It was never there, for either of them.
    assert!(r.phone.node.is_suspended());
    assert!(r.pc.node.is_asleep(&r.phone_id));
    assert!(r.pc.node.session_epoch(&r.phone_id).is_none());
    assert!(r.phone.node.session_epoch(&r.pc_id).is_none());

    // The rest comes once the app is opened, and nothing comes twice.
    r.phone.node.resume().await;
    eventually("the film", || r.arrived("film.mp4").is_some_and(|b| b == film)).await;
    eventually("nothing waits", || r.waiting() == 0).await;
    assert_eq!(r.links(), [link(1)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_visit_brings_the_chats_notes() {
    let mut r = asleep().await;
    let mut ids = Vec::new();
    for text in ["one", "two", "three"] {
        ids.push(r.pc.node.send_chat(r.phone_id, text.into()).await.expect("it waits"));
    }
    r.pc.node.edit_chat(r.phone_id, ids[1].clone(), "two, changed".into()).await.unwrap();
    r.pc.node.delete_chat(r.phone_id, ids[2].clone()).await.unwrap();
    r.pc.node.open_link(r.phone_id, link(1)).await.unwrap();
    told(&mut r.phone);

    assert_eq!(r.visit().await.unwrap().received, 3);
    // The visit ended only once each had its answer, so this is so now, and not in a while.
    let arrived = ["one", "two, changed"];
    assert_eq!(r.sent(), arrived.map(|text| (text.to_owned(), NoteState::Sent)));
    assert_eq!(texts(&r.phone, r.pc_id), arrived);
    assert_eq!(told(&mut r.phone), 2, "the app was told of each");
    assert_eq!(r.links(), [link(1)]);
    assert!(r.phone.node.is_suspended() && r.pc.node.is_asleep(&r.phone_id));

    // Nothing is left for the next one, and nothing comes twice once the app is open.
    assert_eq!(r.visit().await.unwrap(), Visit::default());
    r.phone.node.resume().await;
    eventually("connected", || r.pc.node.session_epoch(&r.phone_id).is_some()).await;
    r.pc.node.send_chat(r.phone_id, "awake".into()).await.unwrap();
    eventually("the next note", || texts(&r.phone, r.pc_id).len() == 3).await;
    assert_eq!(texts(&r.phone, r.pc_id), ["one", "two, changed", "awake"]);
}

/// iOS ends it while the PC hasn't heard that the note arrived: it goes again, and shows once.
#[tokio::test(flavor = "multi_thread")]
async fn a_note_whose_visit_was_cut_off_comes_once() {
    let mut r = asleep().await;
    r.pc.node.send_chat(r.phone_id, "on my way".into()).await.unwrap();
    let mut hold = r.pc.node.hold_at("reply:ok");
    let short = with_timeout("a visit", r.phone.node.visit(r.pc_id, Duration::from_secs(2)));
    let (visit, ()) = tokio::join!(short, hold.reached());
    assert_eq!(visit.expect("what the PC said").received, 0, "it wasn't finished");
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(hold);
    assert_eq!(texts(&r.phone, r.pc_id), ["on my way"], "it's there");
    assert_eq!(r.sent(), [("on my way".to_owned(), NoteState::Waiting)], "and the PC can't know");

    // Changed meanwhile, the iPhone gets the new text and still has one note.
    let id = {
        let query = nectarlink_core::TimelineQuery { device: Some(r.phone_id), ..Default::default() };
        let entry = r.pc.node.timeline_page(&query).unwrap().entries.remove(0);
        entry.ref_id.unwrap().trim_start_matches("chat:").to_owned()
    };
    r.pc.node.edit_chat(r.phone_id, id, "on my way home".into()).await.unwrap();
    assert_eq!(r.visit().await.unwrap().received, 1);
    assert_eq!(r.sent(), [("on my way home".to_owned(), NoteState::Sent)]);
    assert_eq!(texts(&r.phone, r.pc_id), ["on my way home"]);
    assert_eq!(told(&mut r.phone), 1);
}

/// An app from before asks without a word of notes. They wait for it to be opened, as they
/// always did, and aren't taken for refused.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_iphone_gets_no_notes_in_a_visit() {
    let r = asleep().await;
    r.pc.node.send_chat(r.phone_id, "for later".into()).await.unwrap();
    let (_endpoint, conn, _send) = asked(&r).await;
    with_timeout("the visit ends", conn.closed()).await;
    assert_eq!(r.sent(), [("for later".to_owned(), NoteState::Waiting)]);
    assert!(texts(&r.phone, r.pc_id).is_empty());
    r.phone.node.resume().await;
    eventually("the note", || texts(&r.phone, r.pc_id) == ["for later"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_ring_a_sleeping_iphone_once() {
    let r = asleep().await.with_the_pc_started_again().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = r.bluetooth.rings().len();
    let mut ids = Vec::new();
    ids.push(r.pc.node.send_chat(r.phone_id, "one".into()).await.unwrap());
    eventually("a ring for the note", || r.bluetooth.rings().len() > before).await;
    for text in ["two", "three"] {
        ids.push(r.pc.node.send_chat(r.phone_id, text.into()).await.unwrap());
    }
    r.pc.node.edit_chat(r.phone_id, ids[0].clone(), "one, changed".into()).await.unwrap();
    r.pc.node.delete_chat(r.phone_id, ids[1].clone()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(r.bluetooth.rings().len(), before + 1, "once for all of them");
}

/// Without a doorbell nothing rings, and a note waits until the app is opened.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_doorbell_a_note_waits_as_before() {
    let (pc, phone, bluetooth, pc_id, phone_id) = paired().await;
    bluetooth.reaches(true);
    sleeps(&pc, &phone).await;
    pc.node.send_chat(phone_id, "for later".into()).await.expect("it waits");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(bluetooth.rings().is_empty());
    assert!(phone.node.visit(pc_id, WITHIN).await.is_err());
    assert_eq!(notes(&pc, phone_id), [("for later".to_owned(), NoteState::Waiting)]);
    phone.node.resume().await;
    eventually("the note", || texts(&phone, pc_id) == ["for later"]).await;
    eventually("it's sent", || notes(&pc, phone_id)[0].1 == NoteState::Sent).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn it_hears_what_the_pcs_user_wants() {
    let r = asleep().await;
    r.bluetooth.reaches(true);
    let wants = Wants { ring: true, unlock: false };
    let (woken, visit) = tokio::join!(r.pc.node.ring_doorbell(r.phone_id, wants, WAIT), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        r.visit().await
    });
    woken.expect("it came");
    let visit = visit.unwrap();
    assert!(visit.ring && !visit.unlock);
}

/// Opened in the middle of it, the app connects as always, and everything comes once,
/// whenever that is.
/// Something slow is on its way when time is up. That the PC's user looks for the iPhone, and
/// what's too big for a visit, is known all the same.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_pc_said_counts_when_time_is_up() {
    let r = asleep().await;
    let src = tempfile::tempdir().unwrap();
    let film = outgoing(src.path(), "film.mp4", &vec![7; 3 * MB]);
    r.pc.node.send_files(r.phone_id, vec![film]).await.unwrap();
    r.pc.node.open_link(r.phone_id, link(1)).await.unwrap();
    r.phone.platform.link_opens_ms.store(6000, std::sync::atomic::Ordering::SeqCst);
    let wants = Wants { ring: true, unlock: false };
    let (woken, visit) = tokio::join!(r.pc.node.ring_doorbell(r.phone_id, wants, WAIT), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        with_timeout("a visit", r.phone.node.visit(r.pc_id, Duration::from_secs(3))).await
    });
    woken.expect("it came");
    let visit = visit.expect("what the PC said");
    assert_eq!((visit.ring, visit.files, visit.received), (true, 1, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_the_app_ends_a_visit() {
    let r = asleep().await;
    let src = tempfile::tempdir().unwrap();
    let (mut names, mut links, mut written) = (Vec::new(), Vec::new(), Vec::new());
    // Right away, while it connects, and while things come.
    for (round, after) in [0, 5, 20, 45, 90].into_iter().enumerate() {
        if round > 0 {
            sleeps(&r.pc, &r.phone).await;
        }
        for n in 0..3 {
            links.push(link(round * 10 + n));
            r.pc.node.open_link(r.phone_id, links.last().unwrap().clone()).await.unwrap();
            written.push(format!("{round}-{n}"));
            r.pc.node.send_chat(r.phone_id, written.last().unwrap().clone()).await.unwrap();
            let name = format!("{round}-{n}.bin");
            let file = outgoing(src.path(), &name, &vec![n as u8; 200 * 1024]);
            r.pc.node.send_files(r.phone_id, vec![file]).await.unwrap();
            names.push(name);
        }
        let (visit, ()) = tokio::join!(r.visit(), async {
            tokio::time::sleep(Duration::from_millis(after)).await;
            r.phone.node.resume().await;
        });
        let ended = matches!(visit, Ok(_) | Err(Error::Cancelled | Error::Offline | Error::Declined));
        assert!(ended, "{visit:?}");
        eventually("connected", || r.pc.node.session_epoch(&r.phone_id).is_some()).await;
        let deadline = tokio::time::Instant::now() + WAIT;
        while r.waiting() > 0 {
            let left = r.pc.node.send_queue(Some(r.phone_id)).unwrap();
            let left: Vec<_> = left.iter().map(|item| (item.kind, item.status.clone())).collect();
            assert!(tokio::time::Instant::now() < deadline, "after {after} ms: {left:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        eventually("the notes are sent", || r.sent().iter().all(|(_, state)| *state == NoteState::Sent))
            .await;
        for name in &names {
            eventually(name, || r.arrived(name).is_some_and(|b| b.len() == 200 * 1024)).await;
        }
    }
    let arrived = std::fs::read_dir(r.phone.dir.path().join("downloads")).unwrap().count();
    assert_eq!(arrived, names.len(), "each file once");
    let mut opened = r.links();
    opened.sort();
    links.sort();
    assert_eq!(opened, links, "each link once");
    assert_eq!(texts(&r.phone, r.pc_id), written, "each note once, in order");
    // With the app open there's nothing to visit for.
    assert!(matches!(r.visit().await, Err(Error::Declined)));
}

#[tokio::test(flavor = "multi_thread")]
async fn who_has_no_doorbell_doesnt_visit() {
    let (pc, phone, bluetooth, pc_id, phone_id) = paired().await;
    sleeps(&pc, &phone).await;
    pc.node.open_link(phone_id, link(1)).await.unwrap();
    let visit = || with_timeout("an answer", phone.node.visit(pc_id, WITHIN));
    assert!(visit().await.is_err(), "not set up");
    phone.node.resume().await;
    eventually("the link", || phone.platform.links.lock().unwrap().len() == 1).await;
    set_up(&pc, &phone, &bluetooth).await;
    sleeps(&pc, &phone).await;
    pc.node.open_link(phone_id, link(2)).await.unwrap();
    pc.node.end_doorbell(phone_id).await.unwrap();
    assert!(visit().await.is_err(), "ended on the PC");
    pc.node.unpair(phone_id).await.unwrap();
    assert!(visit().await.is_err(), "unpaired");
    assert_eq!(phone.platform.links.lock().unwrap().len(), 1);
    assert!(matches!(phone.node.visit(DeviceId([9; 32]), WITHIN).await, Err(Error::NotPaired)));
}

#[tokio::test(flavor = "multi_thread")]
async fn it_visits_only_so_often() {
    let r = asleep().await;
    for n in 0..6 {
        assert!(r.visit().await.is_ok(), "visit {n}");
    }
    r.pc.node.open_link(r.phone_id, link(1)).await.unwrap();
    assert!(r.visit().await.is_err(), "too many in a minute");
    assert!(r.links().is_empty());
    // That holds up nothing once the app is open.
    r.phone.node.resume().await;
    eventually("the link", || r.links().len() == 1).await;
}

/// A bare connection to the PC's door for visits, as `secret`.
async fn at_the_door(r: &Rung, secret: iroh::SecretKey) -> Option<(iroh::Endpoint, Connection)> {
    let endpoint = iroh::Endpoint::builder(presets::Minimal)
        .secret_key(secret)
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let id = iroh::PublicKey::from_bytes(&r.pc_id.0).unwrap();
    let addrs = r.pc.node.direct_addrs().await;
    let addr = addrs.iter().fold(iroh::EndpointAddr::new(id), |to, a| to.with_ip_addr(*a));
    let conn = tokio::time::timeout(WITHIN, endpoint.connect(addr, ALPN_VISIT)).await.ok()?.ok()?;
    Some((endpoint, conn))
}

/// With the iPhone's own key, but asking for what a visit isn't for.
#[tokio::test(flavor = "multi_thread")]
async fn a_visit_is_good_for_nothing_else() {
    let r = asleep().await;
    // Tests keep it unsealed: five bytes, then the key.
    let kept = std::fs::read(r.phone.dir.path().join("identity.key")).unwrap();
    let secret: [u8; 32] = kept[kept.len() - 32..].try_into().unwrap();
    let (_endpoint, conn) = at_the_door(&r, iroh::SecretKey::from_bytes(&secret)).await.expect("its own key");
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    for (id, t) in
        [types::PC_POWER, types::CLIP_SET, types::LINK_OPEN, types::DOORBELL_SETUP, types::DECK_PRESS]
            .into_iter()
            .enumerate()
    {
        let mut ask = Envelope::empty(t);
        ask.id = Some(id as u64 + 1);
        write_frame(&mut send, &ask.to_cbor()).await.unwrap();
        let answer = loop {
            let frame = with_timeout("an answer", read_frame(&mut recv)).await.unwrap().unwrap();
            let answer = Envelope::from_cbor(&frame).unwrap();
            // The PC looks now and then whether anyone is there.
            if answer.t != types::PING {
                break answer;
            }
        };
        assert_eq!(answer.re, Some(id as u64 + 1), "{t}");
        assert!(matches!(answer.expect(types::OK).map_err(Error::from), Err(Error::Unsupported)), "{t}");
    }
    // One question a visit.
    for (id, answered) in [(20, true), (21, false)] {
        let mut ask = Envelope::empty(types::DOORBELL_VISIT);
        ask.id = Some(id);
        write_frame(&mut send, &ask.to_cbor()).await.unwrap();
        let answer = loop {
            let frame = with_timeout("an answer", read_frame(&mut recv)).await.unwrap().unwrap();
            let answer = Envelope::from_cbor(&frame).unwrap();
            if answer.re == Some(id) {
                break answer;
            }
        };
        assert_eq!(answer.expect(types::DOORBELL_WAITING).is_ok(), answered, "{answer:?}");
    }
    for svc in ["files", "clip", "storage", "mirror"] {
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        let header = StreamHeader { svc: svc.into(), op: "send".into(), v: 1 };
        write_frame(&mut send, &Envelope::new(types::STREAM, &header).unwrap().to_cbor()).await.unwrap();
        let answer = with_timeout("an answer", read_frame(&mut recv)).await.unwrap().unwrap();
        assert!(Envelope::from_cbor(&answer).unwrap().expect(types::OK).is_err(), "{svc}");
    }
    assert!(r.pc.platform.power.lock().unwrap().is_empty());
    assert!(r.pc.node.is_asleep(&r.phone_id));
}

/// Strangers are closed at once, however many, and the iPhone gets through between them.
#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_strangers_holds_up_no_visit() {
    let r = asleep().await;
    r.pc.node.open_link(r.phone_id, link(1)).await.unwrap();
    let stranger = || async {
        let secret = iroh::SecretKey::from_bytes(&rand::random());
        let Some((_endpoint, conn)) = at_the_door(&r, secret).await else { return };
        with_timeout("turned away", conn.closed()).await;
    };
    let strangers = async {
        // As many at a time as a machine opens without trouble.
        for _ in 0..8 {
            tokio::join!(stranger(), stranger(), stranger(), stranger(), stranger(), stranger());
        }
    };
    let (visit, ()) = tokio::join!(r.visit(), strangers);
    assert_eq!(visit.unwrap().received, 1);
    assert_eq!(r.links(), [link(1)]);
    assert_eq!(warnings_about_strangers(), Vec::<String>::new(), "nor do they fill the log");
}

/// iOS starts the app in the background: the node starts asleep, visits, and wakes when
/// the app is opened.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_started_by_the_doorbell_visits_too() {
    let r = asleep().await;
    r.pc.node.open_link(r.phone_id, link(1)).await.unwrap();
    let TestDevice { node, dir, .. } = r.phone;
    node.shutdown().await;
    drop(node);
    let phone = start_iphone_asleep_in(dir).await;
    assert!(phone.node.is_suspended());
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(r.pc.node.session_epoch(&r.phone_id).is_none(), "it dials nobody by itself");
    let visit = with_timeout("a visit", phone.node.visit(r.pc_id, WITHIN)).await.unwrap();
    assert_eq!(visit.received, 1);
    phone.node.resume().await;
    eventually("connected", || r.pc.node.session_epoch(&r.phone_id).is_some()).await;
    assert_eq!(*phone.platform.links.lock().unwrap(), [link(1)]);
}

/// What's turned off on the PC while an iPhone visits ends what it still gets.
#[tokio::test(flavor = "multi_thread")]
async fn a_visit_ends_with_what_allows_it() {
    for what in ["usb only", "stop reconnecting", "no doorbell", "unpaired"] {
        let r = asleep().await;
        for n in 0..3 {
            r.pc.node.open_link(r.phone_id, link(n)).await.unwrap();
        }
        r.phone.platform.link_opens_ms.store(800, std::sync::atomic::Ordering::SeqCst);
        let ((), _) = tokio::join!(
            async {
                tokio::time::sleep(Duration::from_millis(500)).await;
                match what {
                    "usb only" => r.pc.node.set_usb_only(true),
                    "stop reconnecting" => r.pc.node.set_reconnect(r.phone_id, false).unwrap(),
                    "no doorbell" => r.pc.node.end_doorbell(r.phone_id).await.unwrap(),
                    _ => r.pc.node.unpair(r.phone_id).await.unwrap(),
                }
            },
            r.visit()
        );
        tokio::time::sleep(Duration::from_millis(1000)).await;
        assert!(r.links().len() <= 1, "{what}: {:?}", r.links());
    }
}

/// "USB only" and "Stop reconnecting" on the PC close a visit's connection at once, also
/// while nothing is handed over.
#[tokio::test(flavor = "multi_thread")]
async fn the_pcs_switches_close_a_visit_at_once() {
    for usb_only in [true, false] {
        let r = asleep().await;
        let kept = std::fs::read(r.phone.dir.path().join("identity.key")).unwrap();
        let secret: [u8; 32] = kept[kept.len() - 32..].try_into().unwrap();
        let (_endpoint, conn) =
            at_the_door(&r, iroh::SecretKey::from_bytes(&secret)).await.expect("its own key");
        // Once it answered something, the PC knows the visit.
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        let mut ask = Envelope::empty(types::PC_POWER);
        ask.id = Some(1);
        write_frame(&mut send, &ask.to_cbor()).await.unwrap();
        with_timeout("an answer", read_frame(&mut recv)).await.unwrap().unwrap();
        if usb_only {
            r.pc.node.set_usb_only(true);
        } else {
            r.pc.node.set_reconnect(r.phone_id, false).unwrap();
        }
        let closed = tokio::time::timeout(Duration::from_secs(1), conn.closed()).await;
        closed.unwrap_or_else(|_| panic!("still open, usb only: {usb_only}"));
    }
}

/// A connection of the iPhone's own key that asked what waits, and the answer.
async fn asked(r: &Rung) -> (iroh::Endpoint, Connection, iroh::endpoint::SendStream) {
    let kept = std::fs::read(r.phone.dir.path().join("identity.key")).unwrap();
    let secret: [u8; 32] = kept[kept.len() - 32..].try_into().unwrap();
    let (endpoint, conn) = at_the_door(r, iroh::SecretKey::from_bytes(&secret)).await.expect("its own key");
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    let mut ask = Envelope::empty(types::DOORBELL_VISIT);
    ask.id = Some(1);
    write_frame(&mut send, &ask.to_cbor()).await.unwrap();
    // A PC that takes a moment asks first whether this one is still there.
    let answer = loop {
        let came = with_timeout("an answer", read_frame(&mut recv)).await.unwrap().unwrap();
        let came = Envelope::from_cbor(&came).unwrap();
        if came.t != types::PING {
            break came;
        }
    };
    answer.expect(types::DOORBELL_WAITING).unwrap();
    // What comes on it from here on isn't read.
    tokio::spawn(async move { while let Ok(Some(_)) = read_frame(&mut recv).await {} });
    (endpoint, conn, send)
}

/// What the iPhone finds too big for a visit after all goes on waiting: it's no failure.
#[tokio::test(flavor = "multi_thread")]
async fn too_much_for_a_visit_waits_for_the_app() {
    let r = asleep().await;
    let src = tempfile::tempdir().unwrap();
    let file = outgoing(src.path(), "grew.txt", b"small when it was queued");
    r.pc.node.send_files(r.phone_id, vec![file]).await.unwrap();
    let (_endpoint, conn, _send) = asked(&r).await;
    let (mut reply, mut offer) = with_timeout("the file", conn.accept_bi()).await.unwrap();
    for _ in 0..2 {
        with_timeout("its offer", read_frame(&mut offer)).await.unwrap().unwrap();
    }
    let later = nectarlink_protocol::ErrorCode::Other("DOORBELL_LATER".into());
    write_frame(&mut reply, &Envelope::error(later, "too much for a visit").to_cbor()).await.unwrap();
    with_timeout("the visit ends", conn.closed()).await;
    let left = r.pc.node.send_queue(Some(r.phone_id)).unwrap();
    assert!(matches!(left[0].status, nectarlink_core::QueueStatus::Waiting), "{:?}", left[0].status);
    r.phone.node.resume().await;
    eventually("it came", || r.arrived("grew.txt").is_some()).await;
}

/// Cut off in the middle, a visit is as good as none: the iPhone is rung as soon as
/// Bluetooth has it back, and not in an hour as for what's too big for one.
#[tokio::test(flavor = "multi_thread")]
async fn a_visit_that_was_cut_off_is_rung_for_again() {
    let r = asleep().await.with_the_pc_started_again().await;
    // Nobody hears it for now.
    r.bluetooth.reaches(false);
    r.pc.node.send_clipboard(r.phone_id, "copied".into()).await.unwrap();

    let (_endpoint, conn, _send) = asked(&r).await;
    conn.close(0u32.into(), b"out of reach");
    let waits = || {
        let queue = r.pc.node.send_queue(Some(r.phone_id)).unwrap();
        matches!(queue[0].status, nectarlink_core::QueueStatus::Waiting)
    };
    eventually("the text waits again", waits).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = r.bluetooth.rings().len();
    r.bluetooth.reaches(true);
    let again = hello(&r.key, next_counter(0) + 1);
    assert_eq!(r.pc.node.doorbell_hello(&again), Some(r.phone_id));
    r.pc.node.doorbell_ready(&r.phone_id);
    eventually("a ring for the text", || r.bluetooth.rings().len() > before).await;
}
