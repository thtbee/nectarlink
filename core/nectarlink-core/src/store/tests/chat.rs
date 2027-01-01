// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn chat_notifications_deduplicate_reply_and_prune() {
    use nectarlink_protocol::messages::{
        Notification, NotificationAction, NotificationChatMessage, NotificationConversation,
    };
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([7u8; 32]);
    let now_ms = 1_760_000_000_000i64;

    let conv = NotificationConversation {
        v: 1,
        id: None,
        unnamed: false,
        title: "Design Team".into(),
        group: true,
        avatar: Some(vec![0xff, 0xd8, 1]),
        messages: vec![
            NotificationChatMessage {
                sender: Some("Maya".into()),
                text: "Standup in 5?".into(),
                time: now_ms - 120_000,
                self_sent: false,
                avatar: Some(vec![0xff, 0xd8, 2]),
            },
            NotificationChatMessage {
                sender: None,
                text: "Joining now".into(),
                time: now_ms - 60_000,
                self_sent: true,
                avatar: None,
            },
        ],
    };
    let note = Notification {
        key: "wa|design".into(),
        app: "com.whatsapp".into(),
        app_name: "WhatsApp".into(),
        title: Some("Design Team".into()),
        text: Some("Joining now".into()),
        sub: None,
        when: now_ms - 60_000,
        actions: vec![NotificationAction { id: "reply".into(), title: "Reply".into(), reply: true }],
        silent: false,
        ongoing: false,
        sounded: false,
        lock_screen: Default::default(),
        icon: Some(vec![0x89, b'P', b'N', b'G']),
        image: None,
        live: None,
        conversation: Some(conv),
    };

    let tid = store.upsert_chat_notification(&peer, &note, None, false).unwrap().unwrap();
    // Repeated snapshot of the exact same notification must not duplicate messages or bump unread.
    let tid_again = store.upsert_chat_notification(&peer, &note, None, true).unwrap().unwrap();
    assert_eq!(tid, tid_again);

    let threads = store.chat_threads(&peer).unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].thread_id, tid);
    assert_eq!(threads[0].title, "Design Team");
    assert!(threads[0].is_group);
    assert_eq!(threads[0].unread, 1, "only incoming message increments unread");
    assert!(threads[0].can_reply());
    assert!(threads[0].app_icon.is_some());
    assert!(threads[0].avatar.is_some());
    let counted = store.chat_threads_without_pictures(&peer).unwrap();
    assert_eq!((&counted[0].thread_id, counted[0].unread, counted[0].active), (&tid, 1, true));
    assert!(counted[0].avatar.is_none() && counted[0].app_icon.is_none());

    let msgs = store.chat_messages(&peer, &tid, 20).unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].text, "Joining now");
    assert!(msgs[0].self_sent);
    assert_eq!(msgs[1].text, "Standup in 5?");
    assert_eq!(msgs[1].sender.as_deref(), Some("Maya"));

    // Replying appends an outgoing message and resets unread count.
    assert!(store.append_chat_reply(&peer, &tid, "See you there!", now_ms + 5_000).unwrap());
    let thread = store.chat_thread(&peer, &tid).unwrap().unwrap();
    assert_eq!(thread.unread, 0);
    assert_eq!(thread.snippet, "You: See you there!");
    let msgs = store.chat_messages(&peer, &tid, 20).unwrap();
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[0].text, "See you there!");
    assert!(msgs[0].self_sent);

    // Removing the notification clears the active reply target while keeping history.
    let cleared = store.mark_chat_notification_removed(&peer, "wa|design").unwrap();
    assert_eq!(cleared.as_deref(), Some(tid.as_str()));
    let thread = store.chat_thread(&peer, &tid).unwrap().unwrap();
    assert!(!thread.can_reply());
    assert_eq!(store.chat_messages(&peer, &tid, 20).unwrap().len(), 3);

    // One message can go on its own, and only from its own conversation.
    let msgs = store.chat_messages(&peer, &tid, 20).unwrap();
    let doomed = msgs[0].id;
    assert!(!store.delete_chat_message(&peer, "chat:other:thread", doomed).unwrap());
    assert!(store.delete_chat_message(&peer, &tid, doomed).unwrap());
    assert!(!store.delete_chat_message(&peer, &tid, doomed).unwrap());
    assert_eq!(store.chat_messages(&peer, &tid, 20).unwrap().len(), 2);

    assert!(store.delete_chat_thread(&peer, &tid).unwrap());
    assert!(store.chat_threads(&peer).unwrap().is_empty());
}

#[test]
fn a_deleted_chat_message_stays_deleted_when_the_notification_repeats_it() {
    use nectarlink_protocol::messages::{Notification, NotificationChatMessage, NotificationConversation};
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([8u8; 32]);
    let now_ms = 1_760_000_000_000i64;
    let message = |sender: Option<&str>, text: &str, time: i64, self_sent: bool| NotificationChatMessage {
        sender: sender.map(str::to_owned),
        text: text.into(),
        time,
        self_sent,
        avatar: None,
    };
    let note = |messages: Vec<NotificationChatMessage>| Notification {
        key: "wa|maya".into(),
        app: "com.whatsapp".into(),
        app_name: "WhatsApp".into(),
        title: Some("Maya".into()),
        text: None,
        sub: None,
        when: messages.last().map_or(now_ms, |m| m.time),
        actions: Vec::new(),
        silent: false,
        ongoing: false,
        sounded: false,
        lock_screen: Default::default(),
        icon: None,
        image: None,
        live: None,
        conversation: Some(NotificationConversation {
            v: 1,
            id: None,
            unnamed: false,
            title: "Maya".into(),
            group: false,
            avatar: None,
            messages,
        }),
    };
    let hi = message(Some("Maya"), "Hi", now_ms, false);
    let reply = message(None, "Hello", now_ms + 1_000, true);
    let tid = store.upsert_chat_notification(&peer, &note(vec![hi.clone(), reply.clone()]), None, false);
    let tid = tid.unwrap().unwrap();
    assert!(store.mark_chat_thread_read(&peer, &tid).unwrap());

    // Delete the incoming one and the reply.
    for m in store.chat_messages(&peer, &tid, 20).unwrap() {
        assert!(store.delete_chat_message(&peer, &tid, m.id).unwrap());
    }
    assert!(store.chat_messages(&peer, &tid, 20).unwrap().is_empty());

    // The next notification repeats both (the phone stamps the reply 3 s
    // later than the PC did) and brings one new message.
    let echo = message(None, "Hello", now_ms + 4_000, true);
    let new = message(Some("Maya"), "Lunch?", now_ms + 10_000, false);
    store.upsert_chat_notification(&peer, &note(vec![hi, echo, new]), None, false).unwrap();
    let shown: Vec<String> =
        store.chat_messages(&peer, &tid, 20).unwrap().into_iter().map(|m| m.text).collect();
    assert_eq!(shown, ["Lunch?"], "only the new message shows");
    assert_eq!(store.chat_thread(&peer, &tid).unwrap().unwrap().unread, 1, "and only it is unread");
}

#[test]
fn an_older_notification_doesnt_replace_the_newest_snippet() {
    use nectarlink_protocol::messages::{NotificationChatMessage, NotificationConversation};
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([8u8; 32]);
    let now_ms = crate::now_unix() * 1000;
    let chat = |text: &str, time: i64| Notification {
        key: "chat|Maya".into(),
        app: "com.whatsapp".into(),
        app_name: "WhatsApp".into(),
        title: Some("Maya".into()),
        text: Some(text.into()),
        sub: None,
        when: time,
        actions: Vec::new(),
        silent: false,
        ongoing: false,
        sounded: false,
        lock_screen: Default::default(),
        icon: None,
        image: None,
        live: None,
        conversation: Some(NotificationConversation {
            v: 1,
            id: None,
            unnamed: false,
            title: "Maya".into(),
            group: false,
            avatar: None,
            messages: vec![NotificationChatMessage {
                sender: Some("Maya".into()),
                text: text.into(),
                time,
                self_sent: false,
                avatar: None,
            }],
        }),
    };
    store.upsert_chat_notification(&peer, &chat("see you at 6", now_ms), None, false).unwrap();
    // The same chat's older notification, replayed after a reconnect.
    store.upsert_chat_notification(&peer, &chat("on my way", now_ms - 60_000), None, false).unwrap();
    let thread = store.chat_threads(&peer).unwrap().into_iter().next().unwrap();
    assert_eq!(thread.snippet, "see you at 6");
}

#[test]
fn a_chat_stamped_in_the_future_does_not_age_out_the_others() {
    use nectarlink_protocol::messages::{NotificationChatMessage, NotificationConversation};
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([7u8; 32]);
    let now_ms = crate::now_unix() * 1000;
    let chat = |title: &str, time: i64| Notification {
        key: format!("chat|{title}"),
        app: "com.whatsapp".into(),
        app_name: "WhatsApp".into(),
        title: Some(title.into()),
        text: Some("hi".into()),
        sub: None,
        when: time,
        actions: Vec::new(),
        silent: false,
        ongoing: false,
        sounded: false,
        lock_screen: Default::default(),
        icon: None,
        image: None,
        live: None,
        conversation: Some(NotificationConversation {
            v: 1,
            id: None,
            unnamed: false,
            title: title.into(),
            group: false,
            avatar: None,
            messages: vec![NotificationChatMessage {
                sender: Some(title.into()),
                text: "hi".into(),
                time,
                self_sent: false,
                avatar: None,
            }],
        }),
    };
    store.upsert_chat_notification(&peer, &chat("Maya", now_ms - 86_400_000), None, false).unwrap();
    // A phone with its clock a year ahead.
    store.upsert_chat_notification(&peer, &chat("Sam", now_ms + 365 * 86_400_000), None, false).unwrap();
    let titles: Vec<String> = store.chat_threads(&peer).unwrap().into_iter().map(|t| t.title).collect();
    assert!(titles.contains(&"Maya".to_owned()), "{titles:?}");
}

/// A message dated in the future neither keeps the chat on its old text nor on top, also one
/// an earlier version kept.
#[test]
fn a_message_dated_in_the_future_is_from_about_now() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([9u8; 32]);
    let now_ms = crate::now_unix() * 1000;
    let year = 365 * 86_400_000;
    let ahead = chat_notification("Sam", "from next year", now_ms + year);
    let tid = store.upsert_chat_notification(&peer, &ahead, None, false).unwrap().unwrap();
    // The phone shows it again: it's there already.
    store.upsert_chat_notification(&peer, &ahead, None, false).unwrap();
    assert_eq!(store.chat_messages(&peer, &tid, 20).unwrap().len(), 1);
    // As 0.1.7 kept it.
    store
        .with(|c| {
            c.execute("UPDATE chat_threads SET updated_ms = ?1", [now_ms + year])?;
            c.execute("UPDATE chat_messages SET time_ms = ?1", [now_ms + year])?;
            Ok(())
        })
        .unwrap();
    store.upsert_chat_notification(&peer, &chat_notification("Sam", "today", now_ms), None, false).unwrap();
    let thread = store.chat_thread(&peer, &tid).unwrap().unwrap();
    assert_eq!(thread.snippet, "today");
    assert!(thread.updated_ms <= now_ms + 120_000);
    let texts: Vec<String> =
        store.chat_messages(&peer, &tid, 20).unwrap().into_iter().map(|m| m.text).collect();
    assert_eq!(texts, ["today", "from next year"], "newest first");
}

/// A notification for "Sam" with these texts of theirs, each at its time.
fn sam_wrote(messages: &[(&str, i64)]) -> Notification {
    let (text, when) = *messages.last().unwrap();
    let mut n = chat_notification("Sam", text, when);
    let conv = n.conversation.as_mut().unwrap();
    let one = conv.messages[0].clone();
    conv.messages = messages
        .iter()
        .map(|(text, time)| nectarlink_protocol::messages::NotificationChatMessage {
            text: (*text).into(),
            time: *time,
            ..one.clone()
        })
        .collect();
    n
}

/// Apps start their notification afresh once a chat was read.
#[test]
fn the_same_words_written_again_are_another_message() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([12u8; 32]);
    let start = crate::now_unix() * 1000 - 7_200_000;
    let minute = 60_000;
    let post = |n: &Notification| store.upsert_chat_notification(&peer, n, None, false).unwrap().unwrap();
    let count = |tid: &str| store.chat_messages(&peer, tid, 50).unwrap().len();

    let tid = post(&sam_wrote(&[("ok", start), ("see you", start + minute)]));
    store.mark_chat_notification_removed(&peer, "chat|Sam").unwrap();
    store.mark_chat_thread_read(&peer, &tid).unwrap();
    let again = sam_wrote(&[("ok", start + 30 * minute)]);
    assert_eq!(post(&again), tid);
    assert_eq!(count(&tid), 3);
    assert_eq!(store.chat_thread(&peer, &tid).unwrap().unwrap().unread, 1);
    // That one put up again, also after a new connection, is still that one.
    post(&again);
    store.mark_chat_notification_removed(&peer, "chat|Sam").unwrap();
    store.upsert_chat_notification(&peer, &again, None, true).unwrap();
    assert_eq!(count(&tid), 3);
    // Beside a new one.
    post(&sam_wrote(&[("ok", start + 30 * minute), ("ok", start + 40 * minute)]));
    assert_eq!(count(&tid), 4);
}

#[test]
fn an_app_that_stamps_its_messages_anew_doesnt_double_them() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([13u8; 32]);
    let start = crate::now_unix() * 1000 - 7_200_000;
    let hour = 3_600_000;
    let post = |n: &Notification| store.upsert_chat_notification(&peer, n, None, false).unwrap().unwrap();
    let count = |tid: &str| store.chat_messages(&peer, tid, 50).unwrap().len();
    // One that reminds.
    let tid = post(&sam_wrote(&[("Are you there?", start)]));
    post(&sam_wrote(&[("Are you there?", start + hour)]));
    assert_eq!(count(&tid), 1);
    // One that gives all of them the time it's shown at.
    post(&sam_wrote(&[("Are you there?", start + hour), ("Hello?", start + hour + 5)]));
    assert_eq!(count(&tid), 2);
}

/// Its message was kept with this device's time. Later the phone's own is no longer ahead.
#[test]
fn a_message_from_a_clock_thats_ahead_stays_one_when_its_time_comes() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([14u8; 32]);
    let now_ms = crate::now_unix() * 1000;
    let ahead = sam_wrote(&[("ok", now_ms + 300_000)]);
    let tid = store.upsert_chat_notification(&peer, &ahead, None, false).unwrap().unwrap();
    // As if it came ten minutes ago.
    store.with(|c| c.execute("UPDATE chat_messages SET time_ms = time_ms - 600000", [])).unwrap();
    store.mark_chat_notification_removed(&peer, "chat|Sam").unwrap();
    let later = sam_wrote(&[("ok", now_ms - 300_000)]);
    store.upsert_chat_notification(&peer, &later, None, true).unwrap();
    assert_eq!(store.chat_messages(&peer, &tid, 50).unwrap().len(), 1);
}

/// A clicked notification's chat is the one it's from, whatever others are called.
#[test]
fn a_notifications_chat_is_found_by_more_than_its_name() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([10u8; 32]);
    let now_ms = crate::now_unix() * 1000;
    let note = |key: &str, title: &str, group: bool, unnamed: bool, id: Option<&str>| {
        let mut n = chat_notification(title, "hi", now_ms);
        n.key = key.into();
        let conv = n.conversation.as_mut().unwrap();
        (conv.group, conv.unnamed, conv.id) = (group, unnamed, id.map(Into::into));
        n
    };
    let keep = |n: &Notification| store.upsert_chat_notification(&peer, n, None, false).unwrap().unwrap();
    let find = |n: &Notification| {
        store.chat_thread_of(&peer, &n.app, &n.key, n.conversation.as_ref().unwrap()).unwrap()
    };
    // Ann, and a group without a name that she just wrote in.
    let ann = note("1", "Ann", false, false, None);
    let group = note("2", "Ann", true, true, None);
    let (ann_thread, group_thread) = (keep(&ann), keep(&group));
    assert_ne!(ann_thread, group_thread);
    assert_eq!((find(&ann), find(&group)), (Some(ann_thread.clone()), Some(group_thread)));
    // Renamed on the phone: by the phone's own ID.
    let bob = keep(&note("3", "+1555", false, false, Some("b")));
    assert_eq!(find(&note("9", "Bob", false, false, Some("b"))), Some(bob));
    // Her notification is gone: one chat has the name.
    assert_eq!(find(&note("7", "Ann", false, false, None)), Some(ann_thread));
    // Two do: none, rather than the wrong one.
    keep(&note("4", "Sam", false, false, Some("s1")));
    keep(&note("5", "Sam", false, false, Some("s2")));
    assert_eq!(find(&note("7", "Sam", false, false, None)), None);
    assert_eq!(find(&note("7", "Nobody", false, false, None)), None);
}

fn chat_notification(title: &str, text: &str, when: i64) -> Notification {
    use nectarlink_protocol::messages::{NotificationChatMessage, NotificationConversation};
    Notification {
        key: format!("chat|{title}"),
        app: "com.chat".into(),
        app_name: "Chat".into(),
        title: Some(title.into()),
        text: Some(text.into()),
        sub: None,
        when,
        actions: Vec::new(),
        silent: false,
        ongoing: false,
        sounded: false,
        lock_screen: Default::default(),
        icon: None,
        image: None,
        live: None,
        conversation: Some(NotificationConversation {
            v: 1,
            id: None,
            unnamed: false,
            title: title.into(),
            group: false,
            avatar: None,
            messages: vec![NotificationChatMessage {
                sender: Some(title.into()),
                text: text.into(),
                time: when,
                self_sent: false,
                avatar: None,
            }],
        }),
    }
}

#[test]
fn a_snapshot_of_conversations_is_written_in_one_go_like_one_at_a_time() {
    let now_ms = crate::now_unix() * 1000;
    let (peer, other) = (DeviceId([0x55; 32]), DeviceId([0x56; 32]));
    let plain = Notification { conversation: None, ..chat_notification("Ads", "50% off", now_ms) };
    let items = vec![
        (chat_notification("Alice", "hello", now_ms - 2_000), None),
        (plain.clone(), None),
        (chat_notification("Bob", "world", now_ms - 1_000), Some(vec![1u8, 2, 3])),
        (chat_notification("Alice", "hello again", now_ms), None),
    ];
    let batched = Store::in_memory().unwrap();
    let last = batched.upsert_chat_notifications_batch(&peer, &items, true).unwrap();
    assert_eq!(last.as_deref(), Some(chat_thread_id("com.chat", "Alice").as_str()));

    let one_by_one = Store::in_memory().unwrap();
    for (n, icon) in &items {
        one_by_one.upsert_chat_notification(&other, n, icon.as_deref(), true).unwrap();
    }
    let summary = |store: &Store, peer: &DeviceId| -> Vec<(String, String, u32, bool)> {
        store
            .chat_threads(peer)
            .unwrap()
            .into_iter()
            .map(|t| (t.title, t.snippet, t.unread, t.app_icon.is_some()))
            .collect()
    };
    assert_eq!(summary(&batched, &peer), summary(&one_by_one, &other));
    assert_eq!(summary(&batched, &peer).len(), 2, "the plain notification has no thread");

    // A snapshot without conversations: the ones that showed can't be replied to any
    // more, which is a change once.
    let none = [(plain, None)];
    let gone = batched.upsert_chat_notifications_batch(&peer, &none, true).unwrap();
    assert!(gone.is_some());
    assert!(batched.chat_threads(&peer).unwrap().iter().all(|t| !t.active));
    assert_eq!(batched.upsert_chat_notifications_batch(&peer, &none, true).unwrap(), None);
}

/// A private chat with its notification's key as Android makes it.
fn chat_at(title: &str, key: &str, text: &str, when: i64) -> Notification {
    let mut n = chat_notification(title, text, when);
    n.key = key.into();
    n.actions = vec![nectarlink_protocol::messages::NotificationAction {
        id: "0:reply".into(),
        title: "Reply".into(),
        reply: true,
    }];
    n
}

#[test]
fn two_chats_of_one_name_stay_two_and_each_replies_to_its_own_notification() {
    let now_ms = crate::now_unix() * 1000;
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x61; 32]);
    let post = |n: &Notification| store.upsert_chat_notification(&peer, n, None, false).unwrap().unwrap();
    let (first_key, second_key) = ("0|com.chat|1|a@x|10001", "0|com.chat|1|b@x|10001");
    let first = post(&chat_at("Alex", first_key, "lunch?", now_ms));
    let second = post(&chat_at("Alex", second_key, "rent is due", now_ms + 1_000));
    assert_ne!(first, second);
    assert_eq!(post(&chat_at("Alex", first_key, "1 pm", now_ms + 2_000)), first);
    assert_eq!(store.chat_messages(&peer, &first, 10).unwrap().len(), 2);
    assert_eq!(store.chat_messages(&peer, &second, 10).unwrap().len(), 1);
    let key = |thread: &str| store.chat_reply_target(&peer, thread).unwrap().unwrap().key;
    assert_eq!(key(&first), first_key);
    assert_eq!(key(&second), second_key);
    let title = |thread: &str| store.chat_thread(&peer, thread).unwrap().unwrap().title;
    assert_eq!((title(&first), title(&second)), ("Alex".to_owned(), "Alex (2)".to_owned()));
    // Dismissed, then a new message: still its own thread.
    store.mark_chat_notification_removed(&peer, second_key).unwrap();
    assert_eq!(post(&chat_at("Alex", second_key, "paid?", now_ms + 3_000)), second);
    assert_eq!(key(&first), first_key);
}

#[test]
fn the_same_app_under_another_android_user_has_chats_of_its_own() {
    let now_ms = crate::now_unix() * 1000;
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x62; 32]);
    let post = |n: &Notification| store.upsert_chat_notification(&peer, n, None, false).unwrap().unwrap();
    let own = post(&chat_at("Alex", "0|com.chat|1|a|10001", "hi", now_ms));
    store.mark_chat_notification_removed(&peer, "0|com.chat|1|a|10001").unwrap();
    assert_ne!(post(&chat_at("Alex", "10|com.chat|1|a|1010001", "hi", now_ms + 1_000)), own);
}

#[test]
fn a_group_never_joins_a_private_chat_of_the_same_name() {
    let now_ms = crate::now_unix() * 1000;
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x63; 32]);
    let post = |n: &Notification| store.upsert_chat_notification(&peer, n, None, false).unwrap().unwrap();
    let private = post(&chat_at("Anna", "0|com.chat|1|anna|10001", "hi", now_ms));
    store.mark_chat_notification_removed(&peer, "0|com.chat|1|anna|10001").unwrap();
    let mut group = chat_at("Anna", "0|com.chat|1|group|10001", "who's in?", now_ms + 1_000);
    group.conversation.as_mut().unwrap().group = true;
    let thread = post(&group);
    assert_ne!(thread, private);

    // One that says it has no name keeps its thread, whoever writes next.
    let mut next = chat_at("Ben", "0|com.chat|1|group|10001", "me", now_ms + 2_000);
    let conversation = next.conversation.as_mut().unwrap();
    (conversation.group, conversation.unnamed) = (true, true);
    assert_eq!(post(&next), thread);
}

#[test]
fn a_chat_whose_notification_shows_another_one_takes_no_reply() {
    let now_ms = crate::now_unix() * 1000;
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x64; 32]);
    let key = "0|com.chat|7|null|10001";
    let post = |n: &Notification| store.upsert_chat_notification(&peer, n, None, false).unwrap().unwrap();
    let anna = post(&chat_at("Anna", key, "hi", now_ms));
    let ben = post(&chat_at("Ben", key, "hello", now_ms + 1_000));
    assert!(store.chat_reply_target(&peer, &anna).unwrap().is_none());
    assert!(!store.chat_thread(&peer, &anna).unwrap().unwrap().can_reply());
    assert_eq!(store.chat_reply_target(&peer, &ben).unwrap().unwrap().chat.title, "Ben");

    // Something that is no chat at all takes the key over.
    assert_eq!(store.mark_chat_notification_replaced(&peer, key).unwrap(), Some(ben.clone()));
    assert!(store.chat_reply_target(&peer, &ben).unwrap().is_none());
    assert_eq!(store.mark_chat_notification_replaced(&peer, key).unwrap(), None);
}

#[test]
fn the_phones_own_id_decides_which_chat_it_is() {
    let now_ms = crate::now_unix() * 1000;
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x65; 32]);
    let key = "0|com.chat|7|null|10001";
    let post = |title: &str, id: &str, at: i64| {
        let mut n = chat_at(title, key, &format!("at {at}"), now_ms + at);
        n.conversation.as_mut().unwrap().id = Some(id.into());
        store.upsert_chat_notification(&peer, &n, None, false).unwrap().unwrap()
    };
    // From before the phone sent IDs: its chat goes on under the ID it gets now.
    let old = store
        .upsert_chat_notification(&peer, &chat_at("Alex", key, "old", now_ms), None, false)
        .unwrap()
        .unwrap();
    assert_eq!(post("Alex", "0|a", 1_000), old);
    // One notification for both: the name and the key are the same, the chat isn't.
    let other = post("Alex", "0|b", 2_000);
    assert_ne!(other, old);
    assert_eq!(post("Alex", "0|a", 3_000), old);
    // Renamed on the phone: the same chat, with the first number its new name leaves free.
    assert_eq!(post("Alexandra", "0|b", 4_000), other);
    assert_eq!(store.chat_thread(&peer, &other).unwrap().unwrap().title, "Alexandra");
}

#[test]
fn a_snapshot_without_a_chat_ends_replies_to_it() {
    let now_ms = crate::now_unix() * 1000;
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x66; 32]);
    let anna = chat_at("Anna", "0|com.chat|1|a|10001", "hi", now_ms);
    let ben = chat_at("Ben", "0|com.chat|1|b|10001", "hi", now_ms);
    store.upsert_chat_notifications_batch(&peer, &[(anna.clone(), None), (ben, None)], true).unwrap();
    // One that may be cut short says nothing of Ben.
    store.upsert_chat_notifications_batch(&peer, &[(anna.clone(), None)], false).unwrap();
    assert!(store.chat_threads(&peer).unwrap().iter().all(|t| t.can_reply()));
    store.upsert_chat_notifications_batch(&peer, &[(anna, None)], true).unwrap();
    let can_reply: Vec<(String, bool)> =
        store.chat_threads(&peer).unwrap().into_iter().map(|t| (t.title.clone(), t.can_reply())).collect();
    assert!(can_reply.contains(&("Anna".into(), true)), "{can_reply:?}");
    assert!(can_reply.contains(&("Ben".into(), false)), "{can_reply:?}");
    assert!(store.upsert_chat_notifications_batch(&peer, &[], true).unwrap().is_some());
    assert!(store.chat_threads(&peer).unwrap().iter().all(|t| !t.can_reply()));
}

fn raw_rows(store: &Store, sql: &str) -> Vec<String> {
    store.with(|c| c.prepare(sql)?.query_map([], |r| r.get(0))?.collect()).unwrap()
}

#[test]
fn a_deleted_message_leaves_no_text_and_the_list_shows_the_one_before() {
    let now_ms = crate::now_unix() * 1000;
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x67; 32]);
    let post = |text: &str, at: i64| {
        store.upsert_chat_notification(&peer, &chat_notification("Alice", text, now_ms + at), None, false)
    };
    let thread = post("see you", 0).unwrap().unwrap();
    post("the door code is blue", 1_000).unwrap();
    // One an earlier version deleted, with its text still there.
    store.with(|c| c.execute("UPDATE chat_messages SET deleted = 1 WHERE text = 'see you'", [])).unwrap();
    post("bye", 2_000).unwrap();
    store.key_deleted_chats([7; 32]).unwrap();

    let secret = store.chat_messages(&peer, &thread, 10).unwrap().remove(0);
    assert_eq!(secret.text, "bye");
    let secret = store.chat_messages(&peer, &thread, 10).unwrap().remove(1);
    assert!(store.delete_chat_message(&peer, &thread, secret.id).unwrap());
    let texts = raw_rows(&store, "SELECT text FROM chat_messages ORDER BY time_ms");
    assert!(texts[0].starts_with("deleted:") && texts[1].starts_with("deleted:"), "{texts:?}");
    assert_eq!(texts[2], "bye");
    assert_ne!(texts[1], deleted_text(&[0; 32], "the door code is blue"), "not without the key");

    // The newest one goes too: nothing of it stays in the list either.
    let newest = store.chat_messages(&peer, &thread, 10).unwrap().remove(0);
    assert!(store.delete_chat_message(&peer, &thread, newest.id).unwrap());
    assert_eq!(raw_rows(&store, "SELECT snippet FROM chat_threads"), [""]);
    // A repeated notification doesn't bring it back, nor its text to the list.
    post("bye", 2_000).unwrap();
    assert!(store.chat_messages(&peer, &thread, 10).unwrap().is_empty());
    assert_eq!(raw_rows(&store, "SELECT snippet FROM chat_threads"), [""]);
    post("hello again", 3_000).unwrap();
    assert_eq!(raw_rows(&store, "SELECT snippet FROM chat_threads"), ["hello again"]);
}

#[test]
fn a_senders_picture_is_kept_once() {
    let now_ms = crate::now_unix() * 1000;
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x68; 32]);
    let post = |text: &str, face: u8, at: i64| {
        let mut n = chat_notification("Alice", text, now_ms + at);
        n.conversation.as_mut().unwrap().messages[0].avatar = Some(vec![face; 2_000]);
        store.upsert_chat_notification(&peer, &n, None, false).unwrap().unwrap()
    };
    let thread = post("one", 1, 0);
    post("two", 1, 1_000);
    post("three", 2, 2_000);
    let count = || raw_rows(&store, "SELECT CAST(COUNT(*) AS TEXT) FROM chat_pictures");
    assert_eq!(count(), ["2"]);
    let faces: Vec<_> =
        store.chat_messages(&peer, &thread, 10).unwrap().into_iter().map(|m| m.avatar.unwrap()[0]).collect();
    assert_eq!(faces, [2, 1, 1]);
    store.delete_chat_thread(&peer, &thread).unwrap();
    assert_eq!(count(), ["0"]);
}
