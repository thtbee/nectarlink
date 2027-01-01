// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn a_chat_note_is_changed_and_deleted_only_in_its_own_chat() {
    let store = Store::in_memory().unwrap();
    let (a, b) = (DeviceId([6; 32]), DeviceId([7; 32]));
    let entry = |kind, device, incoming| NewTimelineEntry {
        kind,
        device_id: device,
        device_name: "D".into(),
        incoming,
        timestamp: 100,
        title: String::new(),
        detail: "text".into(),
        target: String::new(),
        size_bytes: 0,
        duration_secs: 0,
        ref_id: Some("chat:x".into()),
    };
    // A link that happens to carry the same ref, and B's note under it.
    store.insert_timeline(&entry(TimelineKind::Link, a, true), 100).unwrap();
    store.insert_timeline(&entry(TimelineKind::Message, b, true), 100).unwrap();
    assert!(!store.chat_note_exists(&a, "chat:x").unwrap());
    assert!(!store.edit_chat_note(&a, "chat:x", true, "changed").unwrap(), "not A's note");
    assert!(!store.edit_chat_note(&b, "chat:x", false, "changed").unwrap(), "B wrote it, not this device");
    assert!(!store.delete_chat_note(&a, "chat:x").unwrap(), "the link stays");
    assert!(store.edit_chat_note(&b, "chat:x", true, "changed").unwrap());
    assert!(!store.edit_chat_note(&b, "chat:x", true, "changed").unwrap(), "it says that already");
    assert!(store.delete_chat_note(&b, "chat:x").unwrap());
    assert_eq!(store.query_timeline(&TimelineQuery::default(), &[]).unwrap().entries.len(), 1);
}

fn chat_history_entry(device_id: DeviceId, timestamp: i64) -> NewTimelineEntry {
    NewTimelineEntry {
        kind: TimelineKind::Message,
        device_id,
        device_name: "Phone".into(),
        incoming: true,
        timestamp,
        title: String::new(),
        detail: "A note".into(),
        target: String::new(),
        size_bytes: 0,
        duration_secs: 0,
        ref_id: Some("chat:note".into()),
    }
}

#[test]
fn clearing_the_timeline_and_its_limits_leave_chat_notes() {
    let store = Store::in_memory().unwrap();
    let phone = DeviceId([6; 32]);
    let now = 1_700_000_000i64;
    let note = store.insert_timeline(&chat_history_entry(phone, now - 40 * 86_400), now).unwrap();
    let link = |timestamp| NewTimelineEntry {
        kind: TimelineKind::Link,
        ref_id: None,
        ..chat_history_entry(phone, timestamp)
    };
    let old = store.insert_timeline(&link(now - 40 * 86_400), now).unwrap();
    let newer = store.insert_timeline(&link(now - 2), now).unwrap();
    let newest = store.insert_timeline(&link(now - 1), now).unwrap();

    // Too old for the timeline, not for the chat.
    store.set_timeline_retention(TimelineRetention { max_days: 30, max_entries: 5_000 }, now).unwrap();
    assert!(store.get_timeline(old).unwrap().is_none());
    assert!(store.get_timeline(note).unwrap().is_some());

    // The most entries it keeps counts what it may delete, so a note never takes a place.
    store.set_timeline_retention(TimelineRetention { max_days: 0, max_entries: 1 }, now).unwrap();
    assert!(store.get_timeline(newer).unwrap().is_none());
    assert!(store.get_timeline(newest).unwrap().is_some());
    assert!(store.get_timeline(note).unwrap().is_some());

    // A message that isn't a chat's note goes like the rest.
    store.set_timeline_retention(TimelineRetention { max_days: 0, max_entries: 0 }, now).unwrap();
    let loose = NewTimelineEntry { ref_id: None, ..chat_history_entry(phone, now) };
    let loose = store.insert_timeline(&loose, now).unwrap();
    assert_eq!(store.clear_timeline().unwrap(), 2);
    assert!(store.get_timeline(loose).unwrap().is_none());
    assert!(store.get_timeline(note).unwrap().is_some());

    // The chat's own limit still applies, and Clear everything takes them.
    store.set_chat_retention_days(30, now).unwrap();
    assert!(store.get_timeline(note).unwrap().is_none());
    store.set_chat_retention_days(0, now).unwrap();
    store.insert_timeline(&chat_history_entry(phone, now), now).unwrap();
    store.clear_all_history_and_cache().unwrap();
    assert_eq!(store.timeline_total_count().unwrap(), 0);
}

#[test]
fn chat_history_clear_is_local_to_one_chats_notes() {
    let store = Store::in_memory().unwrap();
    let (phone, other) = (DeviceId([6; 32]), DeviceId([7; 32]));
    let note = chat_history_entry(phone, 100);
    let incoming = store.insert_timeline(&note, 100).unwrap();
    let outgoing = store.insert_timeline(&NewTimelineEntry { incoming: false, ..note.clone() }, 100).unwrap();
    let other_note = store.insert_timeline(&chat_history_entry(other, 100), 100).unwrap();
    let file =
        store.insert_timeline(&NewTimelineEntry { kind: TimelineKind::File, ..note.clone() }, 100).unwrap();
    let other_message = store.insert_timeline(&NewTimelineEntry { ref_id: None, ..note }, 100).unwrap();

    assert!(store.has_chat_notes(&phone).unwrap());
    assert_eq!(store.clear_chat_notes(&phone).unwrap(), 2);
    assert!(!store.has_chat_notes(&phone).unwrap());
    assert_eq!(store.clear_chat_notes(&phone).unwrap(), 0);
    for id in [incoming, outgoing] {
        assert!(store.get_timeline(id).unwrap().is_none());
    }
    for id in [other_note, file, other_message] {
        assert!(store.get_timeline(id).unwrap().is_some());
    }
}

#[test]
fn chat_history_retention_keeps_the_cutoff_and_newer_notes() {
    let store = Store::in_memory().unwrap();
    let now = 10 * 86_400;
    let cutoff = now - 86_400;
    let note = chat_history_entry(DeviceId([6; 32]), cutoff - 1);
    let expired = store.insert_timeline(&note, now).unwrap();
    let boundary =
        store.insert_timeline(&NewTimelineEntry { timestamp: cutoff, ..note.clone() }, now).unwrap();
    let recent = store.insert_timeline(&chat_history_entry(DeviceId([7; 32]), now), now).unwrap();
    let file =
        store.insert_timeline(&NewTimelineEntry { kind: TimelineKind::File, ..note.clone() }, now).unwrap();
    let other_message = store
        .insert_timeline(&NewTimelineEntry { ref_id: Some("sms:note".into()), ..note.clone() }, now)
        .unwrap();

    assert_eq!(store.purge_chat_notes(now).unwrap(), 0, "off by default");
    assert_eq!(store.set_chat_retention_days(1, now).unwrap(), 1);
    assert!(store.get_timeline(expired).unwrap().is_none());
    for id in [boundary, recent, file, other_message] {
        assert!(store.get_timeline(id).unwrap().is_some());
    }
    let late = store.insert_timeline(&note, now).unwrap();
    assert!(store.get_timeline(late).unwrap().is_none(), "normal timeline writes prune old notes");
    // The boundary note is now older than a day, even without a timeline write.
    assert_eq!(store.purge_chat_notes(now + 1).unwrap(), 1);
    assert!(store.get_timeline(boundary).unwrap().is_none());
    assert_eq!(store.set_chat_retention_days(0, now + 86_401).unwrap(), 0);
    assert_eq!(store.purge_chat_notes(now + 86_401).unwrap(), 0);
    assert!(store.get_timeline(recent).unwrap().is_some());
}

#[test]
fn chat_history_count_is_what_the_retention_would_delete() {
    let store = Store::in_memory().unwrap();
    let now = 40 * 86_400;
    let (phone, tablet) = (DeviceId([6; 32]), DeviceId([7; 32]));
    let note = chat_history_entry(phone, now - 8 * 86_400);
    store.insert_timeline(&note, now).unwrap();
    store.insert_timeline(&chat_history_entry(tablet, now - 2 * 86_400), now).unwrap();
    store.insert_timeline(&chat_history_entry(phone, now - 86_400), now).unwrap();
    store.insert_timeline(&chat_history_entry(phone, now), now).unwrap();
    // Not notes: they stay whatever the setting, so they're never counted.
    store.insert_timeline(&NewTimelineEntry { kind: TimelineKind::File, ..note.clone() }, now).unwrap();
    store.insert_timeline(&NewTimelineEntry { ref_id: Some("sms:x".into()), ..note }, now).unwrap();

    assert_eq!(store.count_chat_notes_older_than(0, now).unwrap(), 0, "off deletes nothing");
    assert_eq!(store.count_chat_notes_older_than(30, now).unwrap(), 0);
    assert_eq!(store.count_chat_notes_older_than(7, now).unwrap(), 1);
    // Exactly a day old is kept, as the purge keeps it.
    assert_eq!(store.count_chat_notes_older_than(1, now).unwrap(), 2);
    assert_eq!(store.count_chat_notes_older_than(1, 0).unwrap(), 0, "no clock, no count");

    // The count is what the setting then deletes, in every chat.
    let counted = store.count_chat_notes_older_than(1, now).unwrap();
    assert_eq!(store.set_chat_retention_days(1, now).unwrap() as u64, counted);
    assert_eq!(store.count_chat_notes_older_than(1, now).unwrap(), 0);
    assert!(store.has_chat_notes(&phone).unwrap());
    assert!(!store.has_chat_notes(&tablet).unwrap());
}

#[test]
fn timeline_crud_filters_and_retention() {
    let store = Store::in_memory().unwrap();
    let dev_a = DeviceId([1; 32]);
    let dev_b = DeviceId([2; 32]);
    let now = 1_700_000_000i64;

    let file_id = store
        .insert_timeline(
            &NewTimelineEntry {
                kind: TimelineKind::File,
                device_id: dev_a,
                device_name: "Pixel 9".into(),
                incoming: true,
                timestamp: now - 300,
                title: "report.pdf".into(),
                detail: "1 file".into(),
                target: "/tmp/report.pdf".into(),
                size_bytes: 4096,
                duration_secs: 0,
                ref_id: Some("tx-1".into()),
            },
            now,
        )
        .unwrap();
    let _clip_id = store
        .insert_timeline(
            &NewTimelineEntry {
                kind: TimelineKind::Clip,
                device_id: dev_a,
                device_name: "Pixel 9".into(),
                incoming: false,
                timestamp: now - 200,
                title: String::new(),
                detail: "text".into(),
                target: String::new(),
                size_bytes: 0,
                duration_secs: 0,
                ref_id: Some("clip-42".into()),
            },
            now,
        )
        .unwrap();
    let session_id = store
        .insert_timeline(
            &NewTimelineEntry {
                kind: TimelineKind::Session,
                device_id: dev_b,
                device_name: "Galaxy Tab".into(),
                incoming: true,
                timestamp: now - 100,
                title: "Webcam".into(),
                detail: "1920×1080 · 30 fps".into(),
                target: String::new(),
                size_bytes: 0,
                duration_secs: 0,
                ref_id: None,
            },
            now,
        )
        .unwrap();

    // Update session duration on stream end.
    assert!(store.update_timeline_duration(session_id, 95).unwrap());
    assert_eq!(store.get_timeline(session_id).unwrap().unwrap().duration_secs, 95);

    // Upgrade transfer row to Photo when saved by the photo pipeline.
    assert!(
        store
            .update_timeline_by_ref(
                "tx-1",
                TimelineKind::Photo,
                "IMG_0001.jpg",
                "Saved photo",
                "/tmp/IMG_0001.jpg",
                8192
            )
            .unwrap()
    );
    let updated = store.get_timeline(file_id).unwrap().unwrap();
    assert_eq!(updated.kind, TimelineKind::Photo);
    assert_eq!(updated.title, "IMG_0001.jpg");
    assert_eq!(updated.size_bytes, 8192);

    // Filter by kind.
    let photos = store
        .query_timeline(
            &TimelineQuery { kind: Some(TimelineKind::Photo), limit: 10, ..Default::default() },
            &[],
        )
        .unwrap();
    assert_eq!(photos.total, 1);
    assert_eq!(photos.entries[0].title, "IMG_0001.jpg");

    // Filter by device.
    let tab = store
        .query_timeline(&TimelineQuery { device: Some(dev_b), limit: 10, ..Default::default() }, &[])
        .unwrap();
    assert_eq!(tab.total, 1);
    assert_eq!(tab.entries[0].title, "Webcam");

    // Search matching linked clip IDs (without clip text in SQLite).
    let clips = store
        .query_timeline(
            &TimelineQuery { search: Some("secret-phrase".into()), limit: 10, ..Default::default() },
            &["clip-42".to_owned()],
        )
        .unwrap();
    assert_eq!(clips.total, 1);
    assert_eq!(clips.entries[0].kind, TimelineKind::Clip);

    // Retention auto-purge by max_entries and max_days.
    store.set_timeline_retention(TimelineRetention { max_days: 1, max_entries: 2 }, now).unwrap();
    let all = store.query_timeline(&TimelineQuery { limit: 10, ..Default::default() }, &[]).unwrap();
    assert_eq!(all.total, 2);

    assert!(store.delete_timeline(session_id).unwrap());
    assert_eq!(store.clear_timeline().unwrap(), 1);
}

#[test]
fn the_timeline_keeps_5000_entries_and_pages_through_them() {
    let store = Store::in_memory().unwrap();
    let dev = DeviceId([5; 32]);
    let base = 1_700_000_000i64;
    for i in 0..5_050i64 {
        store
            .insert_timeline(
                &NewTimelineEntry {
                    kind: if i % 2 == 0 { TimelineKind::File } else { TimelineKind::Link },
                    device_id: dev,
                    device_name: "Pixel 9".into(),
                    incoming: i % 3 == 0,
                    timestamp: base + i,
                    title: format!("item-{i}.txt"),
                    detail: "1 file".into(),
                    target: format!("/tmp/item-{i}.txt"),
                    size_bytes: 128,
                    duration_secs: 0,
                    ref_id: None,
                },
                base + i,
            )
            .unwrap();
    }
    let page0 =
        store.query_timeline(&TimelineQuery { offset: 0, limit: 100, ..Default::default() }, &[]).unwrap();
    let page25 =
        store.query_timeline(&TimelineQuery { offset: 2500, limit: 100, ..Default::default() }, &[]).unwrap();
    // Default cap is 5,000 entries, so oldest 50 were auto-purged.
    assert_eq!(page0.total, 5_000);
    assert_eq!(page0.entries.len(), 100);
    assert!(page0.has_more);
    assert_eq!(page0.entries[0].title, "item-5049.txt");
    assert_eq!(page25.entries.len(), 100);
    assert_eq!(page25.entries[0].title, "item-2549.txt");
}

#[test]
fn data_retention_counts_and_clear_all_preserves_peers_and_meta() {
    use nectarlink_protocol::messages::{Notification, NotificationChatMessage, NotificationConversation};
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([8; 32]);
    let now = 1_700_000_000i64;

    // Seed peer, toggle, and meta.
    store.upsert_peer(&peer, &info("Pixel 9"), now).unwrap();
    store.set_toggle(&peer, "clipboard", false).unwrap();
    store.set_timeline_retention(TimelineRetention { max_days: 30, max_entries: 5000 }, now).unwrap();

    // Seed timeline entries (2 File + 1 Link).
    for (i, kind) in [TimelineKind::File, TimelineKind::File, TimelineKind::Link].into_iter().enumerate() {
        store
            .insert_timeline(
                &NewTimelineEntry {
                    kind,
                    device_id: peer,
                    device_name: "Pixel 9".into(),
                    incoming: true,
                    timestamp: now + i as i64,
                    title: format!("entry-{i}"),
                    detail: "detail".into(),
                    target: String::new(),
                    size_bytes: 1024,
                    duration_secs: 0,
                    ref_id: None,
                },
                now + i as i64,
            )
            .unwrap();
    }

    // Seed chat conversation cache.
    let note = Notification {
        key: "wa|alex".into(),
        app: "com.whatsapp".into(),
        app_name: "WhatsApp".into(),
        title: Some("Alex".into()),
        text: Some("Hey there".into()),
        sub: None,
        when: now * 1000,
        actions: vec![],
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
            title: "Alex".into(),
            group: false,
            avatar: None,
            messages: vec![
                NotificationChatMessage {
                    sender: Some("Alex".into()),
                    text: "Hello!".into(),
                    time: now * 1000 - 1000,
                    self_sent: false,
                    avatar: None,
                },
                NotificationChatMessage {
                    sender: None,
                    text: "Hi Alex".into(),
                    time: now * 1000,
                    self_sent: true,
                    avatar: None,
                },
            ],
        }),
    };
    store.upsert_chat_notification(&peer, &note, None, false).unwrap();

    assert_eq!(store.timeline_total_count().unwrap(), 3);
    assert_eq!(store.timeline_count_by_kind(TimelineKind::File).unwrap(), 2);
    assert_eq!(store.timeline_count_by_kind(TimelineKind::Link).unwrap(), 1);
    assert_eq!(store.chat_cache_counts().unwrap(), (1, 2));

    // Deleting only File timeline entries leaves Link entries intact.
    assert_eq!(store.delete_timeline_kind(TimelineKind::File).unwrap(), 2);
    assert_eq!(store.timeline_count_by_kind(TimelineKind::File).unwrap(), 0);
    assert_eq!(store.timeline_total_count().unwrap(), 1);

    // Clear all history and cache wipes timeline + chat tables while preserving peers, toggles, and meta.
    store.clear_all_history_and_cache().unwrap();
    assert_eq!(store.timeline_total_count().unwrap(), 0);
    assert_eq!(store.chat_cache_counts().unwrap(), (0, 0));
    assert_eq!(store.list_peers().unwrap().len(), 1);
    assert_eq!(store.toggles(&peer).unwrap().get("clipboard"), Some(&false));
    assert_eq!(store.timeline_retention().unwrap().max_days, 30);
}

#[test]
fn the_timeline_limits_are_read_once_and_follow_changes() {
    let store = Store::in_memory().unwrap();
    let device = DeviceId([0x12; 32]);
    assert_eq!(store.timeline_retention().unwrap(), TimelineRetention::default());
    let tight = TimelineRetention { max_days: 0, max_entries: 2 };
    store.set_timeline_retention(tight, 1_000).unwrap();
    assert_eq!(store.timeline_retention().unwrap(), tight);
    assert_eq!(*store.retention_cache(), Some(tight));
    let entry = |at: i64| NewTimelineEntry {
        kind: TimelineKind::Link,
        device_id: device,
        device_name: "D".into(),
        incoming: true,
        timestamp: at,
        title: String::new(),
        detail: String::new(),
        target: String::new(),
        size_bytes: 0,
        duration_secs: 0,
        ref_id: None,
    };
    // New entries keep to the limits just set.
    for at in 1..=3 {
        store.insert_timeline(&entry(at), 1_000).unwrap();
    }
    assert_eq!(store.query_timeline(&TimelineQuery::default(), &[]).unwrap().total, 2);
}

#[test]
fn a_search_finds_words_whatever_their_capitals_in_any_alphabet() {
    let store = Store::in_memory().unwrap();
    let device = DeviceId([0x31; 32]);
    let words = ["Привет", "Über", "ÉTÉ", "Σήμερα", "Hello"];
    for word in words {
        let entry = NewTimelineEntry {
            kind: TimelineKind::Link,
            device_id: device,
            device_name: "Pixel".into(),
            incoming: true,
            timestamp: 1_750_000_000,
            title: format!("{word}, 2026"),
            detail: String::new(),
            target: String::new(),
            size_bytes: 0,
            duration_secs: 0,
            ref_id: None,
        };
        store.insert_timeline(&entry, 1_750_000_000).unwrap();
    }
    for word in words {
        for typed in [word.to_owned(), word.to_lowercase(), word.to_uppercase()] {
            let query = TimelineQuery { search: Some(typed.clone()), ..Default::default() };
            let found = store.query_timeline(&query, &[]).unwrap().entries;
            assert_eq!(found.len(), 1, "{typed}");
            assert!(found[0].title.starts_with(word), "{typed}");
        }
    }
}

#[test]
fn a_transfers_entry_is_changed_only_by_its_own_device() {
    let store = Store::in_memory().unwrap();
    let (phone, other) = (DeviceId([0x32; 32]), DeviceId([0x33; 32]));
    let entry = NewTimelineEntry {
        kind: TimelineKind::File,
        device_id: phone,
        device_name: "Pixel".into(),
        incoming: true,
        timestamp: 1_750_000_000,
        title: "a.jpg".into(),
        detail: String::new(),
        target: String::new(),
        size_bytes: 0,
        duration_secs: 0,
        ref_id: Some("transfer-0123456789".into()),
    };
    store.insert_timeline(&entry, 1_750_000_000).unwrap();
    let id = "transfer-0123456789";
    assert!(!store.update_transfer_kind(&other, id, TimelineKind::Photo).unwrap());
    assert!(!store.delete_transfer_entry(&other, id).unwrap());
    assert!(store.update_transfer_kind(&phone, id, TimelineKind::Photo).unwrap());
    assert!(store.delete_transfer_entry(&phone, id).unwrap());
}

/// What's left of [`Store::start_empty`]'s kinds: files, the rest of the Timeline, notes
/// between devices and chats from apps.
fn left(store: &Store) -> (u32, u32, u32, u32) {
    let count = |kind| store.timeline_count_by_kind(kind).unwrap();
    let rest = [TimelineKind::Clip, TimelineKind::Link, TimelineKind::Photo, TimelineKind::Recording];
    let rest = rest.into_iter().chain([TimelineKind::Session]).map(count).sum();
    (count(TimelineKind::File), rest, count(TimelineKind::Message), store.chat_cache_counts().unwrap().0)
}

#[test]
fn starting_empty_takes_each_kind_by_itself() {
    use nectarlink_protocol::messages::{Notification, NotificationChatMessage, NotificationConversation};
    let peer = DeviceId([9; 32]);
    let now = 1_700_000_000i64;
    let filled = || {
        let store = Store::in_memory().unwrap();
        store.upsert_peer(&peer, &info("Pixel 9"), now).unwrap();
        let add = |kind, ref_id: &str, target: &str| {
            let entry = NewTimelineEntry {
                kind,
                device_id: peer,
                device_name: "Pixel 9".into(),
                incoming: false,
                timestamp: now,
                title: "title".into(),
                detail: "detail".into(),
                target: target.into(),
                size_bytes: 0,
                duration_secs: 0,
                ref_id: Some(ref_id.into()),
            };
            store.insert_timeline(&entry, now).unwrap();
        };
        add(TimelineKind::File, "f", "/tmp/report.pdf");
        add(TimelineKind::Clip, "clip_00000001", "");
        add(TimelineKind::Link, "l", "https://example.com");
        add(TimelineKind::Photo, "p", "/tmp/photo.jpg");
        add(TimelineKind::Recording, "r", "/tmp/voice.m4a");
        add(TimelineKind::Session, "s", "");
        add(TimelineKind::Message, "chat:sent", "");
        for state in ["waiting", "sending", "failed"] {
            add(TimelineKind::Message, &format!("chat:{state}"), state);
        }
        let note = Notification {
            key: "wa|alex".into(),
            app: "com.whatsapp".into(),
            app_name: "WhatsApp".into(),
            title: Some("Alex".into()),
            text: Some("Hello!".into()),
            sub: None,
            when: now * 1000,
            actions: vec![],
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
                title: "Alex".into(),
                group: false,
                avatar: None,
                messages: vec![NotificationChatMessage {
                    sender: Some("Alex".into()),
                    text: "Hello!".into(),
                    time: now * 1000,
                    self_sent: false,
                    avatar: None,
                }],
            }),
        };
        store.upsert_chat_notification(&peer, &note, None, false).unwrap();
        assert_eq!(left(&store), (1, 5, 4, 1));
        store
    };
    let none = StartEmpty::default();
    for (what, expected) in [
        (none, (1, 5, 4, 1)),
        // The clips themselves aren't in the database.
        (StartEmpty { clipboard: true, ..none }, (1, 5, 4, 1)),
        (StartEmpty { transfers: true, ..none }, (0, 5, 4, 1)),
        (StartEmpty { timeline: true, ..none }, (1, 0, 4, 1)),
        // The three notes that never went out stay.
        (StartEmpty { chats: true, ..none }, (1, 5, 3, 0)),
        (StartEmpty { clipboard: true, transfers: true, chats: true, timeline: true }, (0, 0, 3, 0)),
    ] {
        let store = filled();
        store.start_empty(what).unwrap();
        assert_eq!(left(&store), expected, "{what:?}");
        assert_eq!(store.list_peers().unwrap().len(), 1);
        // The device isn't told to delete anything: its copies are its own.
        assert!(store.owed_note_deletes(&peer).unwrap().is_empty());
        store.start_empty(what).unwrap();
        assert_eq!(left(&store), expected, "again, as after a crash: {what:?}");
    }
}
