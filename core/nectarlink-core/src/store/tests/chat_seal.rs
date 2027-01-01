// SPDX-License-Identifier: MPL-2.0

use std::time::{Duration, Instant};

use nectarlink_protocol::messages::{NotificationAction, NotificationChatMessage, NotificationConversation};

use super::*;
use crate::{DataKey, identity::KeyProtector};

const PHONE: DeviceId = DeviceId([0x51; 32]);
/// What mustn't be in the database once it's sealed.
const SECRETS: [&str; 7] =
    ["Marguerite", "marguerite", "door code", "Bartholomew", "+4915550100", "jid-tag", "FACE-PICTURE"];

/// A key of its own for a data folder, as the send queue's is.
fn key() -> Arc<dyn KeyProtector> {
    Arc::new(DataKey::for_this_run().unwrap())
}

fn seal(store: &Store, key: &Arc<dyn KeyProtector>) {
    store.seal_queue_with(key.clone()).unwrap();
    store.key_deleted_chats([7; 32]).unwrap();
}

fn sealed_store() -> Store {
    let store = Store::in_memory().unwrap();
    seal(&store, &key());
    store
}

fn message(sender: Option<&str>, text: &str, time: i64) -> NotificationChatMessage {
    NotificationChatMessage {
        sender: sender.map(str::to_owned),
        text: text.into(),
        time,
        self_sent: sender.is_none(),
        avatar: sender.map(|s| format!("FACE-PICTURE of {s}").into_bytes()),
    }
}

/// A chat's notification: `id` is the phone's own for the chat.
fn note(title: &str, id: Option<&str>, messages: Vec<NotificationChatMessage>) -> Notification {
    Notification {
        key: format!("0|com.chat|7|jid-tag {title}|10123"),
        app: "com.chat".into(),
        app_name: "Chat".into(),
        title: Some(title.into()),
        text: messages.last().map(|m| m.text.clone()),
        sub: None,
        when: messages.last().map_or(0, |m| m.time),
        actions: vec![NotificationAction { id: "reply".into(), title: "Reply".into(), reply: true }],
        silent: false,
        ongoing: false,
        sounded: false,
        lock_screen: Default::default(),
        icon: Some(vec![0x89, b'P', b'N', b'G']),
        image: None,
        live: None,
        conversation: Some(NotificationConversation {
            v: 1,
            id: id.map(str::to_owned),
            unnamed: false,
            title: title.into(),
            group: false,
            avatar: Some(format!("FACE-PICTURE of {title}").into_bytes()),
            messages,
        }),
    }
}

/// Everything the store gives about the chats, to compare two of them.
fn shown(store: &Store) -> Vec<(ChatThreadRecord, Vec<ChatMessageRecord>, Option<String>)> {
    let threads = store.chat_threads(&PHONE).unwrap();
    threads
        .into_iter()
        .map(|t| {
            let messages = store.chat_messages(&PHONE, &t.thread_id, 200).unwrap();
            assert_eq!(store.chat_thread(&PHONE, &t.thread_id).unwrap().as_ref(), Some(&t));
            let target = store.chat_reply_target(&PHONE, &t.thread_id).unwrap();
            (t, messages, target.map(|t| format!("{} {} {:?} {}", t.key, t.action, t.chat.id, t.chat.title)))
        })
        .collect()
}

/// A few days in the life of the chats, checked after each step by `after`.
fn live(store: &Store, now: i64, mut after: impl FnMut(&Store)) {
    let post =
        |n: &Notification, snapshot| store.upsert_chat_notification(&PHONE, n, None, snapshot).unwrap();
    let first = note(
        "Marguerite",
        Some("+4915550100"),
        vec![message(Some("Marguerite"), "the door code is blue", now), message(None, "thanks", now + 1_000)],
    );
    let marguerite = post(&first, false).unwrap();
    after(store);
    // The same again, as a phone sends it after reconnecting.
    assert_eq!(post(&first, true).unwrap(), marguerite);
    after(store);
    // Another chat of the same name, without an ID, elsewhere.
    let mut other =
        note("Marguerite", None, vec![message(Some("Bartholomew"), "wrong number?", now + 2_000)]);
    other.key = "0|com.chat|8|jid-tag other|10123".into();
    let second = post(&other, false).unwrap();
    assert_ne!(second, marguerite);
    after(store);
    assert!(store.append_chat_reply(&PHONE, &marguerite, "on my way", now + 3_000).unwrap());
    // Its echo, a moment later.
    assert!(store.append_chat_reply(&PHONE, &marguerite, " on my way ", now + 3_900).unwrap());
    after(store);
    assert_eq!(
        store.append_chat_reply_by_key(&PHONE, &other.key, "who's this?", now + 4_000).unwrap().as_ref(),
        Some(&second)
    );
    after(store);
    // Renamed, and with an older message kept.
    let renamed = note(
        "Marguerite B.",
        Some("+4915550100"),
        vec![message(None, "on my way", now + 3_100), message(Some("Marguerite"), "bye", now + 5_000)],
    );
    assert_eq!(post(&renamed, false).unwrap(), marguerite);
    after(store);
    let code = store
        .chat_messages(&PHONE, &marguerite, 200)
        .unwrap()
        .into_iter()
        .find(|m| m.text.contains("door code"))
        .unwrap();
    assert!(store.delete_chat_message(&PHONE, &marguerite, code.id).unwrap());
    after(store);
    // The deleted one doesn't come back with a repeat.
    post(&first, true);
    assert!(store.chat_messages(&PHONE, &marguerite, 200).unwrap().iter().all(|m| !m.text.contains("door")));
    after(store);
    assert!(store.mark_chat_thread_read(&PHONE, &marguerite).unwrap());
    after(store);
    assert_eq!(store.mark_chat_notification_removed(&PHONE, &other.key).unwrap().as_ref(), Some(&second));
    after(store);
    // The newest message, deleted: the list shows the one before.
    let newest = store.chat_messages(&PHONE, &second, 1).unwrap().remove(0);
    assert!(store.delete_chat_message(&PHONE, &second, newest.id).unwrap());
    after(store);
    let batch =
        [(renamed.clone(), None), (note("Zoe", None, vec![message(Some("Zoe"), "hi", now + 6_000)]), None)];
    store.upsert_chat_notifications_batch(&PHONE, &batch, true).unwrap();
    after(store);
    let replaced = store.mark_chat_notification_replaced(&PHONE, &renamed.key).unwrap();
    assert!(replaced.is_some());
    after(store);
}

#[test]
fn sealed_chats_behave_as_plain_ones() {
    let now = crate::now_unix() * 1000;
    let mut plain = Vec::new();
    live(&Store::in_memory().unwrap(), now, |store| plain.push(shown(store)));
    let mut sealed = Vec::new();
    let store = sealed_store();
    live(&store, now, |store| sealed.push(shown(store)));
    for (step, (plain, sealed)) in plain.iter().zip(&sealed).enumerate() {
        // Rows are numbered alike: both had the same writes. `==`, without `Debug`, which
        // hides what's said.
        assert!(plain == sealed, "step {step} differs");
    }
    assert_eq!(plain.len(), sealed.len());
    assert_eq!(store.plain_chats(), (0, 0));

    // Unpairing and clearing find them.
    let thread = store.chat_threads(&PHONE).unwrap().remove(0).thread_id;
    assert!(store.delete_chat_thread(&PHONE, &thread).unwrap());
    assert!(store.chat_thread(&PHONE, &thread).unwrap().is_none());
    assert!(store.chat_messages(&PHONE, &thread, 10).unwrap().is_empty());
    assert_eq!(store.clear_chat_threads().unwrap(), 2);
}

/// The database's files as one.
fn on_disk(dir: &Path) -> Vec<u8> {
    std::fs::read_dir(dir).unwrap().flatten().flat_map(|f| std::fs::read(f.path()).unwrap()).collect()
}

fn found_on_disk(dir: &Path) -> Vec<&'static str> {
    let files = on_disk(dir);
    SECRETS.into_iter().filter(|s| files.windows(s.len()).any(|w| w == s.as_bytes())).collect()
}

/// Chats as an earlier version kept them.
fn plain_folder(now: i64) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    live(&store, now, |_| {});
    for i in 0..20 {
        let who = format!("Marguerite {i}");
        let n = note(&who, None, vec![message(Some(&who), &format!("door code {i}"), now + 10_000 + i)]);
        store.upsert_chat_notification(&PHONE, &n, None, false).unwrap();
    }
    drop(store);
    assert!(found_on_disk(dir.path()).len() >= SECRETS.len() - 1, "plain to begin with");
    dir
}

/// The power goes after each step of sealing what's there: nothing is lost or shown
/// twice meanwhile, the next start goes on, and nothing plain is left in the end.
#[test]
fn chats_from_before_are_sealed_and_can_stop_anywhere() {
    let now = crate::now_unix() * 1000;
    let dir = plain_folder(now);
    let before = shown(&Store::open(dir.path()).unwrap());
    let key = key();
    let mut starts = 0;
    loop {
        // A start that gets one step further than the last.
        let store = Store::open(dir.path()).unwrap();
        seal(&store, &key);
        assert!(shown(&store) == before, "start {starts}");
        let more = store.seal_chats_step().unwrap();
        assert!(shown(&store) == before, "start {starts}, sealed");
        starts += 1;
        if !more {
            assert_eq!(store.plain_chats(), (0, 0));
            break;
        }
        assert!(starts < 200, "it never ends");
    }
    assert!(starts > 20, "in small steps: {starts}");
    assert_eq!(found_on_disk(dir.path()), [""; 0]);
    // Nothing more to do.
    let store = Store::open(dir.path()).unwrap();
    seal(&store, &key);
    assert!(!store.seal_chats_step().unwrap());
    assert!(shown(&store) == before);
}

/// A chat sealed only because something new came in for it is cleaned up after too.
#[test]
fn a_chat_sealed_on_its_way_leaves_nothing_plain_either() {
    let now = crate::now_unix() * 1000;
    let dir = tempfile::tempdir().unwrap();
    let post = |store: &Store, text: &str, at: i64| {
        let mut n = note("Marguerite", None, vec![message(Some("Marguerite"), text, at)]);
        n.conversation.as_mut().unwrap().messages[0].avatar = None;
        store.upsert_chat_notification(&PHONE, &n, None, false).unwrap();
    };
    post(&Store::open(dir.path()).unwrap(), "the door code is blue", now);
    let store = Store::open(dir.path()).unwrap();
    seal(&store, &key());
    post(&store, "got it?", now + 1_000);
    assert_eq!(store.plain_chats(), (0, 0));
    assert!(!store.seal_chats_step().unwrap(), "only the clean-up was left");
    drop(store);
    assert_eq!(found_on_disk(dir.path()), [""; 0]);
}

/// Cut off inside a step: the transaction is gone with it.
#[test]
fn half_a_step_is_no_step() {
    let now = crate::now_unix() * 1000;
    let store = Store::in_memory().unwrap();
    live(&store, now, |_| {});
    let before = shown(&store);
    seal(&store, &key());
    let chats = store.plain_chats();
    store
        .with(|c| {
            let tx = c.unchecked_transaction()?;
            let (peer, id): (String, String) =
                tx.query_row("SELECT peer, thread_id FROM chat_threads LIMIT 1", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
            store.chat_seal().find_to_write(&tx, &peer, &id)?;
            // Dropped without a commit.
            Ok(())
        })
        .unwrap();
    assert_eq!(store.plain_chats(), chats);
    assert!(shown(&store) == before);
}

#[test]
fn a_chat_from_before_is_sealed_when_something_new_comes() {
    let now = crate::now_unix() * 1000;
    let plain = Store::in_memory().unwrap();
    let store = Store::in_memory().unwrap();
    for store in [&plain, &store] {
        live(store, now, |_| {});
    }
    seal(&store, &key());
    let (chats, _) = store.plain_chats();
    for store in [&plain, &store] {
        let n = note(
            "Marguerite B.",
            Some("+4915550100"),
            vec![message(Some("Marguerite"), "still there?", now + 9_000)],
        );
        store.upsert_chat_notification(&PHONE, &n, None, false).unwrap();
    }
    assert_eq!(store.plain_chats().0, chats - 1, "that one, with all it had");
    assert!(shown(&store) == shown(&plain));
    while store.seal_chats_step().unwrap() {}
    assert!(shown(&store) == shown(&plain));
}

#[test]
fn chats_another_key_sealed_are_left_out_and_new_ones_kept() {
    let now = crate::now_unix() * 1000;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    seal(&store, &key());
    live(&store, now, |_| {});
    drop(store);
    // The key was lost.
    let store = Store::open(dir.path()).unwrap();
    seal(&store, &key());
    assert!(store.chat_threads(&PHONE).unwrap().is_empty());
    let n = note("Marguerite", None, vec![message(Some("Marguerite"), "again", now + 9_000)]);
    let id = store.upsert_chat_notification(&PHONE, &n, None, false).unwrap().unwrap();
    assert_eq!(store.chat_threads(&PHONE).unwrap().len(), 1);
    // Her picture is the one the lost key sealed: it's kept anew, and hides nothing.
    let messages = store.chat_messages(&PHONE, &id, 10).unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].text, "again");
    assert_eq!(messages[0].avatar.as_deref(), Some(&b"FACE-PICTURE of Marguerite"[..]));
    // Starting over with a new device key lets go of them all.
    store.forget_device_key().unwrap();
    assert!(store.chat_threads(&PHONE).unwrap().is_empty());
    assert_eq!(store.chat_cache_counts().unwrap(), (0, 0));
}

/// 90 days of busy chats: as many as are kept for a phone, each full.
fn busy(store: &Store, now: i64) {
    let words = "Are we still on for tonight, or should we move it to Thursday? I can bring the thing. ";
    let face: Vec<u8> = (0..8_192u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8 | 1).collect();
    for chat in 0..MAX_CHAT_THREADS_PER_PEER {
        let who = format!("Friend number {chat}");
        let messages: Vec<_> = (0..MAX_CHAT_MESSAGES_PER_THREAD as i64)
            .map(|i| NotificationChatMessage {
                sender: (i % 3 != 0).then(|| who.clone()),
                text: format!("{words}{chat}/{i}"),
                time: now - (MAX_CHAT_MESSAGES_PER_THREAD as i64 - i) * 60_000 - chat as i64,
                self_sent: i % 3 == 0,
                avatar: (i % 3 != 0).then(|| [&[chat as u8 | 1][..], &face[..]].concat()),
            })
            .collect();
        let mut n = note(&who, None, messages);
        n.conversation.as_mut().unwrap().avatar = Some(face.clone());
        store.upsert_chat_notification(&PHONE, &n, None, false).unwrap();
    }
}

fn median(times: usize, mut job: impl FnMut()) -> Duration {
    let mut took: Vec<Duration> = (0..times)
        .map(|_| {
            let start = Instant::now();
            job();
            start.elapsed()
        })
        .collect();
    took.sort();
    took[times / 2]
}

/// What sealing costs with full chats, beside the same without it. The list is what
/// Messages searches through, in memory; the search itself never asks the database.
#[test]
#[ignore = "benchmark with timing limits; run with --ignored, in release"]
fn bench_sealed_chats() {
    let now = crate::now_unix() * 1000;
    let last = std::cell::Cell::new(now);
    let measure = |store: &Store| {
        let thread = store.chat_threads(&PHONE).unwrap().remove(0);
        let list = median(21, || {
            assert_eq!(store.chat_threads(&PHONE).unwrap().len(), MAX_CHAT_THREADS_PER_PEER);
        });
        let open = median(21, || {
            assert_eq!(store.chat_messages(&PHONE, &thread.thread_id, 50).unwrap().len(), 50);
        });
        let post = median(21, || {
            last.set(last.get() + 1_000);
            let n = note(&thread.title, None, vec![message(Some(&thread.title), "one more", last.get())]);
            store.upsert_chat_notification(&PHONE, &n, None, false).unwrap();
        });
        let removed = median(21, || {
            store.mark_chat_notification_removed(&PHONE, "0|com.other|1|none|1").unwrap();
        });
        (list, open, post, removed)
    };

    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    busy(&store, now);
    let size = |dir: &Path| {
        store.with(|c| c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")).unwrap();
        std::fs::metadata(dir.join(FILE_NAME)).unwrap().len() / 1024
    };
    let plain_size = size(dir.path());
    let plain = measure(&store);

    seal(&store, &key());
    let start = Instant::now();
    let (mut steps, mut longest) = (0, Duration::ZERO);
    let last_step = loop {
        let step = Instant::now();
        if !store.seal_chats_step().unwrap() {
            break step.elapsed();
        }
        longest = longest.max(step.elapsed());
        steps += 1;
    };
    let sealing = start.elapsed();
    let sealed = measure(&store);
    let sealed_size = size(dir.path());

    println!("bench=sealed_chats chats=200 messages=40000");
    println!(
        "  plain:  list={:?} open={:?} post={:?} removed={:?} size={plain_size}KiB",
        plain.0, plain.1, plain.2, plain.3
    );
    println!(
        "  sealed: list={:?} open={:?} post={:?} removed={:?} size={sealed_size}KiB",
        sealed.0, sealed.1, sealed.2, sealed.3
    );
    println!(
        "  sealing what's there: {sealing:?} in {steps} steps, the longest {longest:?}, and {last_step:?} at the end"
    );
    // Generous for a shared runner, and still below what anyone would notice.
    assert!(sealed.0 < Duration::from_millis(50), "the list took {:?}", sealed.0);
    assert!(sealed.1 < Duration::from_millis(20), "opening a chat took {:?}", sealed.1);
    assert!(sealed.2 < Duration::from_millis(30), "a new message took {:?}", sealed.2);
    assert!(sealed.3 < Duration::from_millis(10), "a removed notification took {:?}", sealed.3);
    assert!(longest < Duration::from_millis(250), "one step held the database for {longest:?}");
    assert!(last_step < Duration::from_secs(5), "the last step held the database for {last_step:?}");
}
