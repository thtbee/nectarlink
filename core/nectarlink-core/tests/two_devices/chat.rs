// SPDX-License-Identifier: MPL-2.0
//! Notes written while the two devices are apart (#698): each arrives once, in the order
//! it was written, whatever happens on the way.

use nectarlink_core::{NoteState, QueueStatus, TimelineKind, TimelineQuery};

use super::*;

/// The notes in `dev`'s chat with `peer`, oldest first: the text and how far it got.
pub(super) fn notes(dev: &TestDevice, peer: DeviceId) -> Vec<(String, NoteState)> {
    let query =
        TimelineQuery { kind: Some(TimelineKind::Message), device: Some(peer), ..TimelineQuery::default() };
    let page = dev.node.timeline_page(&query).unwrap();
    page.entries.into_iter().rev().map(|e| (e.detail.clone(), e.note_state())).collect()
}

pub(super) fn texts(dev: &TestDevice, peer: DeviceId) -> Vec<String> {
    notes(dev, peer).into_iter().map(|(text, _)| text).collect()
}

fn all(notes: &[(String, NoteState)], state: NoteState) -> bool {
    notes.iter().all(|(_, s)| *s == state)
}

/// How many notes `dev` was told came in, of the events so far.
pub(super) fn told(dev: &mut TestDevice) -> usize {
    use tokio::sync::broadcast::error::TryRecvError;
    let mut count = 0;
    loop {
        match dev.events.try_recv() {
            Ok(event) => count += usize::from(matches!(event, NodeEvent::ChatReceived { .. })),
            Err(TryRecvError::Lagged(_)) => {}
            Err(_) => return count,
        }
    }
}

async fn wait_offline(dev: &mut TestDevice, peer: DeviceId) {
    wait_for(dev, "peer offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == peer => Some(()),
        _ => None,
    })
    .await;
}

/// A phone and a PC that were paired, and are apart now.
async fn apart() -> (TestDevice, TestDevice, DeviceId, DeviceId) {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_reconnect(phone_id, false).unwrap();
    wait_offline(&mut phone, pc_id).await;
    (pc, phone, pc_id, phone_id)
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_written_apart_arrive_once_and_in_order() {
    let (mut pc, phone, pc_id, phone_id) = apart().await;

    let mut ids = Vec::new();
    for text in ["one", "two", "three", "four"] {
        ids.push(phone.node.send_chat(pc_id, text.into()).await.expect("it waits"));
    }
    pc.node.send_chat(phone_id, "from the PC".into()).await.expect("it waits");
    let waiting = notes(&phone, pc_id);
    assert_eq!(texts(&phone, pc_id), ["one", "two", "three", "four"], "it shows at once");
    assert!(all(&waiting, NoteState::Waiting), "{waiting:?}");
    assert!(phone.node.send_queue(None).unwrap().is_empty(), "a note is no transfer");
    assert!(texts(&pc, phone_id).iter().all(|t| t == "from the PC"), "nothing left the phone");

    // Changed and deleted while they wait: only what's left goes out, as it is now.
    phone.node.edit_chat(pc_id, ids[1].clone(), "two, changed".into()).await.unwrap();
    phone.node.delete_chat(pc_id, ids[2].clone()).await.unwrap();

    told(&mut pc);
    pc.node.set_reconnect(phone_id, true).unwrap();
    eventually("the notes went out", || {
        all(&notes(&phone, pc_id), NoteState::Sent) && all(&notes(&pc, phone_id), NoteState::Sent)
    })
    .await;
    eventually("the PC's note arrived", || texts(&phone, pc_id).len() == 4).await;
    let from_phone: Vec<_> = texts(&pc, phone_id).into_iter().filter(|t| t != "from the PC").collect();
    assert_eq!(from_phone, ["one", "two, changed", "four"]);
    assert_eq!(told(&mut pc), 3, "told of each once, and never of the deleted one");

    // Connected, one goes out at once.
    phone.node.send_chat(pc_id, "five".into()).await.unwrap();
    eventually("it arrived", || texts(&pc, phone_id).last().is_some_and(|t| t == "five")).await;
    eventually("and is sent", || all(&notes(&phone, pc_id), NoteState::Sent)).await;

    // Changed and deleted afterwards: the PC is told which one, for its notification.
    phone.node.edit_chat(pc_id, ids[0].clone(), "one, changed".into()).await.unwrap();
    phone.node.delete_chat(pc_id, ids[3].clone()).await.unwrap();
    for (note, now) in [(&ids[0], Some("one, changed")), (&ids[3], None)] {
        wait_for(&mut pc, "a note changed", |e| {
            matches!(e, NodeEvent::ChatChanged { device, id, text }
                if *device == phone_id && id == note && text.as_deref() == now)
            .then_some(())
        })
        .await;
    }

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_wait_through_a_restart_of_both_apps() {
    let (pc, phone, pc_id, phone_id) = apart().await;
    phone.node.send_chat(pc_id, "before the restart".into()).await.unwrap();

    let (pc_dir, phone_dir) = (pc.dir, phone.dir);
    pc.node.shutdown().await;
    phone.node.shutdown().await;
    let mut phone = start_in(phone_dir, "Pixel", DeviceKind::Phone).await;
    assert_eq!(notes(&phone, pc_id), [("before the restart".to_owned(), NoteState::Waiting)]);
    phone.node.send_chat(pc_id, "and after it".into()).await.unwrap();

    let pc = start_in(pc_dir, "Desktop", DeviceKind::Desktop).await;
    pc.node.set_reconnect(phone_id, true).unwrap();
    phone.node.add_known_addrs(pc_id, &pc.node.direct_addrs().await);
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    wait_online_after_start(&mut phone, pc_id).await;
    eventually("both arrived", || texts(&pc, phone_id) == ["before the restart", "and after it"]).await;
    eventually("both are sent", || all(&notes(&phone, pc_id), NoteState::Sent)).await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A note the PC has, whose answer never reached the phone.
async fn unanswered() -> (TestDevice, TestDevice, DeviceId, DeviceId, String) {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    let mut hold = phone.node.hold_at("reply:ok");
    let id = phone.node.send_chat(pc_id, "on my way".into()).await.unwrap();
    with_timeout("the PC's answer", hold.reached()).await;
    eventually("the PC has it", || texts(&pc, phone_id) == ["on my way"]).await;
    // The connection ends with the answer still on its way.
    pc.node.set_reconnect(phone_id, false).unwrap();
    wait_offline(&mut phone, pc_id).await;
    drop(hold);
    assert_eq!(notes(&phone, pc_id), [("on my way".to_owned(), NoteState::Waiting)]);
    (pc, phone, pc_id, phone_id, id)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_whose_answer_is_lost_arrives_once() {
    let (mut pc, phone, pc_id, phone_id, _) = unanswered().await;
    pc.node.set_reconnect(phone_id, true).unwrap();
    eventually("it's sent", || all(&notes(&phone, pc_id), NoteState::Sent)).await;
    assert_eq!(texts(&pc, phone_id), ["on my way"]);
    assert_eq!(told(&mut pc), 1);
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_changed_after_its_answer_was_lost_has_the_new_text() {
    let (mut pc, phone, pc_id, phone_id, id) = unanswered().await;
    phone.node.edit_chat(pc_id, id, "on my way, 5 min".into()).await.unwrap();
    pc.node.set_reconnect(phone_id, true).unwrap();
    eventually("it's sent", || all(&notes(&phone, pc_id), NoteState::Sent)).await;
    assert_eq!(texts(&pc, phone_id), ["on my way, 5 min"]);
    assert_eq!(told(&mut pc), 1, "it's the same note");
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_deleted_after_its_answer_was_lost_goes_from_the_other_device() {
    let (pc, phone, pc_id, phone_id, id) = unanswered().await;
    phone.node.delete_chat(pc_id, id).await.unwrap();
    // It's still owed after a restart of the app.
    let phone_dir = phone.dir;
    phone.node.shutdown().await;
    let phone = start_in(phone_dir, "Pixel", DeviceKind::Phone).await;
    assert!(notes(&phone, pc_id).is_empty());

    pc.node.set_reconnect(phone_id, true).unwrap();
    phone.node.add_known_addrs(pc_id, &pc.node.direct_addrs().await);
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    eventually("the PC's copy went", || texts(&pc, phone_id).is_empty()).await;
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_the_reader_deleted_doesnt_come_back() {
    let (mut pc, phone, pc_id, phone_id, id) = unanswered().await;
    pc.node.delete_chat(phone_id, id).await.unwrap();
    pc.node.set_reconnect(phone_id, true).unwrap();
    eventually("it's sent", || all(&notes(&phone, pc_id), NoteState::Sent)).await;
    assert!(texts(&pc, phone_id).is_empty());
    assert_eq!(told(&mut pc), 1);
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn clearing_the_chat_drops_what_waits() {
    let (pc, phone, pc_id, phone_id) = apart().await;
    phone.node.send_chat(pc_id, "never mind".into()).await.unwrap();
    phone.node.clear_chat_notes(pc_id).unwrap();
    phone.node.send_chat(pc_id, "this one".into()).await.unwrap();
    pc.node.set_reconnect(phone_id, true).unwrap();
    eventually("the later one arrived", || !texts(&pc, phone_id).is_empty()).await;
    assert_eq!(texts(&pc, phone_id), ["this one"]);
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Written while the device was away, for an app that took notes when it was last here
/// and comes back as one that doesn't.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_turns_out_not_to_take_notes_leaves_them_unsent() {
    let (pc, phone, pc_id, phone_id) = apart().await;
    phone.node.send_chat(pc_id, "hello?".into()).await.unwrap();
    let pc_dir = pc.dir;
    pc.node.shutdown().await;
    // A server offers no chat.
    let pc = start_in(pc_dir, "Desktop", DeviceKind::Server).await;
    pc.node.set_reconnect(phone_id, true).unwrap();
    phone.node.add_known_addrs(pc_id, &pc.node.direct_addrs().await);
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    eventually("it says so", || all(&notes(&phone, pc_id), NoteState::Failed)).await;
    // Known from now on, so nothing is kept that can't go.
    let refused = phone.node.send_chat(pc_id, "hello again".into()).await;
    assert!(matches!(refused, Err(Error::Unsupported)), "{refused:?}");
    assert_eq!(texts(&phone, pc_id), ["hello?"]);
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_the_device_keeps_the_note_and_never_sends_it_by_itself() {
    let (mut pc, mut phone, pc_id, phone_id) = apart().await;
    let id = phone.node.send_chat(pc_id, "for later".into()).await.unwrap();
    phone.node.unpair(pc_id).await.unwrap();
    assert_eq!(notes(&phone, pc_id), [("for later".to_owned(), NoteState::Failed)]);
    let unpaired = phone.node.send_chat(pc_id, "anyone?".into()).await;
    assert!(matches!(unpaired, Err(Error::NotPaired)), "{unpaired:?}");

    pc.node.set_reconnect(phone_id, true).unwrap();
    pair_qr(&mut pc, &mut phone).await;
    phone.node.send_chat(pc_id, "hi".into()).await.unwrap();
    eventually("the new one arrived", || !texts(&pc, phone_id).is_empty()).await;
    assert_eq!(texts(&pc, phone_id), ["hi"], "the old one waits for a word from its writer");
    phone.node.retry_chat(pc_id, &id).unwrap();
    eventually("then it goes", || texts(&pc, phone_id).contains(&"for later".to_owned())).await;
    eventually("and is sent", || all(&notes(&phone, pc_id), NoteState::Sent)).await;
    assert!(matches!(phone.node.retry_chat(pc_id, &id), Err(Error::NotFound)), "it went");
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn notes_for_a_phone_go_to_it_once_its_paired_again_after_a_reinstall() {
    const INSTALL: &str = "00112233445566778899aabbccddeeff";
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut old = pairing::phone_with_install_id("phone", INSTALL).await;
    pair_qr(&mut pc, &mut old).await;
    let old_id = old.node.device_id();
    old.node.shutdown().await;
    wait_offline(&mut pc, old_id).await;
    pc.node.send_chat(old_id, "one".into()).await.unwrap();
    pc.node.send_chat(old_id, "two".into()).await.unwrap();

    let mut new = pairing::phone_with_install_id("phone", INSTALL).await;
    pair_qr(&mut pc, &mut new).await;
    let (pc_id, new_id) = (pc.node.device_id(), new.node.device_id());
    eventually("they came along", || texts(&new, pc_id) == ["one", "two"]).await;
    eventually("and are sent", || all(&notes(&pc, new_id), NoteState::Sent)).await;
    assert!(notes(&pc, old_id).is_empty());
    pc.node.shutdown().await;
    new.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_of_several_waiting_files_can_be_cancelled_and_the_others_go() {
    let (pc, mut phone, pc_id, phone_id) = apart().await;
    let src = tempfile::tempdir().unwrap();
    let files = ["a.txt", "b.txt", "c.txt"].map(|name| outgoing(src.path(), name, name.as_bytes()));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    let written = i64::try_from(now.as_secs()).unwrap();
    let id = pc.node.send_files(phone_id, files.into()).await.unwrap();

    assert!(!pc.node.cancel_queued_file(&id, 1, "c.txt").unwrap(), "another file is there");
    assert!(pc.node.cancel_queued_file(&id, 1, "b.txt").unwrap());
    let queue = pc.node.send_queue(Some(phone_id)).unwrap();
    let names: Vec<_> = queue[0].files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!((names, queue[0].files_total, queue[0].started), (vec!["a.txt", "c.txt"], 2, false));

    pc.node.set_reconnect(phone_id, true).unwrap();
    let received = wait_transfer(&mut phone, &id, "the other two", saved).await;
    let mut names: Vec<_> =
        received.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["a.txt", "c.txt"]);

    // Its entry takes the place it had while it waited.
    let query = TimelineQuery { kind: Some(TimelineKind::File), ..TimelineQuery::default() };
    eventually("it's in the history", || pc.node.timeline_page(&query).unwrap().entries.len() == 1).await;
    let entry = pc.node.timeline_page(&query).unwrap().entries.remove(0);
    assert_eq!(entry.ref_id.as_deref(), Some(id.as_str()));
    assert!((written..=written + 5).contains(&entry.timestamp), "{} from {written}", entry.timestamp);

    // The only one left takes the send with it.
    pc.node.set_reconnect(phone_id, false).unwrap();
    wait_offline(&mut phone, pc_id).await;
    let id = pc.node.send_files(phone_id, vec![outgoing(src.path(), "d.txt", b"d")]).await.unwrap();
    assert_eq!(pc.node.send_queue(None).unwrap()[0].status, QueueStatus::Waiting);
    assert!(pc.node.cancel_queued_file(&id, 0, "d.txt").unwrap());
    assert!(pc.node.send_queue(None).unwrap().is_empty());
    pc.node.shutdown().await;
    phone.node.shutdown().await;
}
