// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::timeline::{NOTE_WAITING, NoteState};

const PC: DeviceId = DeviceId([0x21; 32]);
const NOW: i64 = 1_700_000_000;

/// Puts a note of this device's own, `id`, in the chat with `device`, waiting to go.
fn write(store: &Store, device: DeviceId, id: &str, text: &str, at: i64) -> i64 {
    let entry = NewTimelineEntry {
        kind: TimelineKind::Message,
        device_id: device,
        device_name: "Desktop".into(),
        incoming: false,
        timestamp: at,
        title: String::new(),
        detail: text.into(),
        target: NOTE_WAITING.into(),
        size_bytes: 0,
        duration_secs: 0,
        ref_id: Some(format!("chat:{id}")),
    };
    store.insert_timeline(&entry, NOW).unwrap()
}

fn chat(store: &Store, device: DeviceId) -> Vec<(String, NoteState)> {
    let query = TimelineQuery { device: Some(device), ..TimelineQuery::default() };
    let page = store.query_timeline(&query, &[]).unwrap();
    page.entries.into_iter().rev().map(|e| (e.detail.clone(), e.note_state())).collect()
}

fn next(store: &Store) -> WaitingNote {
    store.take_waiting_note(&PC).unwrap().expect("a note waits")
}

#[test]
fn notes_go_in_the_order_they_were_written_whatever_the_clock_did() {
    let store = Store::in_memory().unwrap();
    write(&store, PC, "a", "one", NOW);
    // The clock was put back in between.
    write(&store, PC, "b", "two", NOW - 3_600);
    write(&store, DeviceId([0x22; 32]), "c", "for another", NOW);

    let first = next(&store);
    assert_eq!((first.id.as_str(), first.text.as_str(), first.tried), ("a", "one", false));
    // No answer: the same one again, and it's known to have gone out before.
    let again = next(&store);
    assert_eq!((again.id.as_str(), again.tried), ("a", true));
    assert!(store.note_arrived(&PC, &again).unwrap());
    assert_eq!(chat(&store, PC)[1], ("one".to_owned(), NoteState::Sent));

    let second = next(&store);
    assert_eq!(second.id, "b");
    assert!(store.note_arrived(&PC, &second).unwrap());
    assert_eq!(store.take_waiting_note(&PC).unwrap(), None);
}

#[test]
fn a_note_changed_on_its_way_isnt_done_until_the_new_text_arrived() {
    let store = Store::in_memory().unwrap();
    write(&store, PC, "a", "old", NOW);
    let sent = next(&store);
    assert_eq!(store.edit_own_note(&PC, "chat:a", "new").unwrap(), Some(NoteState::Waiting));
    assert!(!store.note_arrived(&PC, &sent).unwrap(), "what arrived is the old text");
    let sent = next(&store);
    assert_eq!((sent.text.as_str(), sent.tried), ("new", true));
    assert!(store.note_arrived(&PC, &sent).unwrap());
    assert_eq!(chat(&store, PC), [("new".to_owned(), NoteState::Sent)]);
    assert_eq!(store.edit_own_note(&PC, "chat:a", "newer").unwrap(), Some(NoteState::Sent));
    assert_eq!(chat(&store, PC), [("newer".to_owned(), NoteState::Sent)], "a sent one stays sent");
    assert_eq!(store.edit_own_note(&PC, "chat:nope", "x").unwrap(), None);
}

#[test]
fn a_delete_is_owed_only_for_a_note_that_may_be_there() {
    let store = Store::in_memory().unwrap();
    store.upsert_peer(&PC, &info("Desktop"), 100).unwrap();
    write(&store, PC, "a", "on its way", NOW);
    write(&store, PC, "b", "never left", NOW);
    let sent = next(&store);
    assert_eq!(store.delete_note_here(&PC, "chat:b").unwrap(), Some(NoteState::Waiting));
    assert!(store.owed_note_deletes(&PC).unwrap().is_empty(), "nobody has it");
    assert_eq!(store.delete_note_here(&PC, "chat:a").unwrap(), Some(NoteState::Waiting));
    assert_eq!(store.owed_note_deletes(&PC).unwrap(), ["a"]);
    assert!(!store.note_arrived(&PC, &sent).unwrap());
    assert_eq!(store.take_waiting_note(&PC).unwrap(), None);
    assert_eq!(store.delete_note_here(&PC, "chat:a").unwrap(), None);

    // One owed while the first was being told stays.
    let told = store.owed_note_deletes(&PC).unwrap();
    write(&store, PC, "c", "another", NOW);
    next(&store);
    store.clear_chat_notes(&PC).unwrap();
    store.note_deletes_told(&PC, &told).unwrap();
    assert_eq!(store.owed_note_deletes(&PC).unwrap(), ["c"]);

    // The same from the history's own delete, and Clear everything.
    let row = write(&store, PC, "d", "from the history", NOW);
    next(&store);
    assert!(store.delete_timeline(row).unwrap());
    write(&store, PC, "e", "everything", NOW);
    next(&store);
    write(&store, PC, "f", "never left", NOW);
    store.clear_all_history_and_cache().unwrap();
    assert_eq!(store.owed_note_deletes(&PC).unwrap(), ["c", "d", "e"]);
}

#[test]
fn an_age_limit_leaves_notes_that_never_went_out() {
    let store = Store::in_memory().unwrap();
    let old = NOW - 40 * 86_400;
    write(&store, PC, "a", "waits", old);
    write(&store, PC, "b", "sent", old);
    write(&store, PC, "c", "can't go", old);
    let first = next(&store);
    assert!(store.note_turned_down(&PC, &first).unwrap());
    let second = next(&store);
    assert!(store.note_arrived(&PC, &second).unwrap());

    assert_eq!(store.count_chat_notes_older_than(30, NOW).unwrap(), 1);
    assert_eq!(store.set_chat_retention_days(30, NOW).unwrap(), 1);
    assert_eq!(
        chat(&store, PC),
        [("waits".to_owned(), NoteState::Failed), ("can't go".to_owned(), NoteState::Waiting)]
    );
    // Once it went out it's as old as it is.
    let last = next(&store);
    assert!(store.note_arrived(&PC, &last).unwrap());
    assert_eq!(store.purge_chat_notes(NOW).unwrap(), 1);
}

#[test]
fn a_note_that_cant_go_waits_again_when_asked_or_changed() {
    let store = Store::in_memory().unwrap();
    write(&store, PC, "a", "one", NOW);
    write(&store, PC, "b", "two", NOW);
    assert_eq!(store.waiting_notes_cant_go(&PC).unwrap(), 2);
    assert_eq!(store.take_waiting_note(&PC).unwrap(), None);
    assert!(store.retry_note(&PC, "chat:b").unwrap());
    assert!(!store.retry_note(&PC, "chat:b").unwrap(), "it waits already");
    assert_eq!(next(&store).id, "b");
    assert_eq!(store.edit_own_note(&PC, "chat:a", "one, changed").unwrap(), Some(NoteState::Failed));
    assert_eq!(next(&store).text, "one, changed");
}

#[test]
fn unpairing_leaves_notes_unsent_and_a_reinstall_takes_them_along() {
    let store = Store::in_memory().unwrap();
    let install =
        || DeviceInfo { install_id: Some("00112233445566778899aabbccddeeff".into()), ..info("Pixel") };
    let (old, new) = (DeviceId([0x31; 32]), DeviceId([0x32; 32]));
    store.upsert_peer(&old, &install(), 100).unwrap();
    write(&store, old, "a", "on its way", NOW);
    write(&store, old, "b", "waits", NOW);
    write(&store, old, "gone", "deleted", NOW);
    store.take_waiting_note(&old).unwrap();
    store.waiting_notes_cant_go(&old).unwrap();
    store.delete_note_here(&old, "chat:gone").unwrap();
    store.retry_note(&old, "chat:a").unwrap();
    store.remember_note(&old, "theirs").unwrap();

    let replaced = store.upsert_peer_skipping(&new, &install(), &Place::default(), 200, &[]).unwrap();
    assert_eq!(replaced, [old]);
    assert_eq!(
        chat(&store, new),
        [("on its way".to_owned(), NoteState::Waiting), ("waits".to_owned(), NoteState::Failed)]
    );
    assert!(store.note_seen(&new, "theirs").unwrap() && !store.note_seen(&old, "theirs").unwrap());
    assert_eq!(store.owed_note_deletes(&new).unwrap(), ["gone"]);

    store.remove_peer_with_queue(&new).unwrap();
    assert!(chat(&store, new).iter().all(|(_, state)| *state == NoteState::Failed));
    assert!(!store.note_seen(&new, "theirs").unwrap());
    assert!(store.owed_note_deletes(&new).unwrap().is_empty());
}

#[test]
fn nothing_is_owed_to_a_device_that_isnt_paired_any_more() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let paired = DeviceId([0x22; 32]);
    store.upsert_peer(&PC, &info("Desktop"), 100).unwrap();
    store.upsert_peer(&paired, &info("Laptop"), 100).unwrap();
    let row = write(&store, PC, "a", "from the history", NOW);
    write(&store, PC, "b", "in the chat", NOW);
    write(&store, PC, "c", "everything", NOW);
    write(&store, paired, "d", "on its way", NOW);
    store.take_waiting_note(&paired).unwrap();
    // Never sent, so they stay in the chat as failed.
    store.remove_peer_with_queue(&PC).unwrap();

    assert!(store.delete_timeline(row).unwrap());
    assert_eq!(store.delete_note_here(&PC, "chat:b").unwrap(), Some(NoteState::Failed));
    store.clear_all_history_and_cache().unwrap();
    assert!(store.owed_note_deletes(&PC).unwrap().is_empty());
    assert_eq!(store.owed_note_deletes(&paired).unwrap(), ["d"]);

    // What a version before this one noted all the same goes at the next start.
    let key = chat_deletes_key(&PC);
    store.with(|c| c.execute("INSERT INTO meta (key, value) VALUES (?1, 'a b')", [&key])).unwrap();
    assert_eq!(store.owed_note_deletes(&PC).unwrap(), ["a", "b"]);
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    assert!(store.owed_note_deletes(&PC).unwrap().is_empty());
    assert_eq!(store.owed_note_deletes(&paired).unwrap(), ["d"]);
}

#[test]
fn only_the_last_notes_of_a_device_are_remembered() {
    let store = Store::in_memory().unwrap();
    for n in 0..200 {
        store.remember_note(&PC, &format!("n{n}")).unwrap();
    }
    assert!(store.note_seen(&PC, "n199").unwrap());
    assert!(store.note_seen(&PC, "n150").unwrap());
    assert!(!store.note_seen(&PC, "n1").unwrap(), "whole IDs, and not those of long ago");
    assert!(!store.note_seen(&DeviceId([9; 32]), "n199").unwrap());
}

/// What an iPhone is rung for: the newest note that waits, by when it was written.
#[test]
fn a_note_that_waits_is_rung_for_like_a_link() {
    let store = Store::in_memory().unwrap();
    let ms = |at: i64| at * 1000 + 999;
    let newest = |now: i64| store.newest_waiting(&PC, true, now * 1000).unwrap();
    assert_eq!(newest(NOW), None);
    write(&store, PC, "a", "one", NOW);
    write(&store, PC, "b", "two", NOW + 60);
    write(&store, DeviceId([0x22; 32]), "c", "for another", NOW + 90);
    assert_eq!(newest(NOW + 90), Some(ms(NOW + 60)));
    assert_eq!(store.newest_waiting(&PC, false, NOW * 1000).unwrap(), None, "it takes no notes");
    assert_eq!(store.waiting_note_sizes(&PC).unwrap(), [3, 3]);

    // Changing one is nothing new, and neither is deleting one.
    store.edit_own_note(&PC, "chat:a", "one, chängéd").unwrap().unwrap();
    assert_eq!(newest(NOW + 90), Some(ms(NOW + 60)));
    assert_eq!(store.waiting_note_sizes(&PC).unwrap(), [14, 3], "in bytes");
    store.delete_note_here(&PC, "chat:b").unwrap().unwrap();
    assert_eq!(newest(NOW + 90), Some(ms(NOW)));

    // On its way without an answer it still waits. Two weeks on it isn't rung for any more,
    // and still goes when the iPhone comes.
    let on_its_way = next(&store);
    assert_eq!(newest(NOW + 90), Some(ms(NOW)));
    let two_weeks = 14 * 24 * 60 * 60;
    assert_eq!(newest(NOW + two_weeks), Some(ms(NOW)));
    assert_eq!(newest(NOW + two_weeks + 1), None);
    assert_eq!(next(&store).id, on_its_way.id);
    assert!(store.note_arrived(&PC, &on_its_way).unwrap());
    assert_eq!(newest(NOW + 90), None);
    assert!(store.waiting_note_sizes(&PC).unwrap().is_empty());
}
