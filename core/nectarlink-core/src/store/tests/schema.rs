// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn upgrades_a_version_1_database() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(MIGRATIONS[0]).unwrap();
    conn.pragma_update(None, "user_version", 1).unwrap();
    conn.execute(
        "INSERT INTO peers (id, name, kind, os, os_ver, paired_at) VALUES (?1, 'Old', 'phone', 'android', '15', 5)",
        [[9u8; 32].as_slice()],
    )
    .unwrap();
    let store = Store::init(conn).unwrap();
    let peer = store.get_peer(&DeviceId([9; 32])).unwrap().unwrap();
    assert_eq!(peer.info.name, "Old");
    assert!(peer.caps.is_empty());
    assert_eq!(peer.power, PowerLevel::Basic);
}

#[test]
fn refuses_a_database_from_a_newer_version() {
    let conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "user_version", 99).unwrap();
    assert!(matches!(Store::init(conn), Err(Error::Storage(_))));
}

#[test]
fn migrates_from_every_historical_schema_version_v1_through_v6_to_v7() {
    use nectarlink_protocol::messages::{
        Notification, NotificationChatMessage, NotificationConversation, ScreenCorners, ScreenRect,
        ScreenShape,
    };

    for start_version in 1..=6usize {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        register_functions(&conn).unwrap();
        for sql in &MIGRATIONS[..start_version] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", start_version as i64).unwrap();

        let peer = DeviceId([start_version as u8; 32]);
        let paired_at = 1_700_000_000i64 + start_version as i64;
        let last_seen = paired_at + 50;
        let addrs_str = "192.168.1.10:42718";

        // Seed v1 peers row.
        conn.execute(
            "INSERT INTO peers (id, name, kind, os, os_ver, model, accent, paired_at, last_seen, last_addrs)
                 VALUES (?1, ?2, 'phone', 'android', '15', 'Pixel 9', ?3, ?4, ?5, ?6)",
            params![
                peer.as_bytes().as_slice(),
                format!("Peer-v{start_version}"),
                0xFF3B82F6u32 as i64,
                paired_at,
                last_seen,
                addrs_str,
            ],
        )
        .unwrap();

        // Seed v2 columns & peer_toggles.
        if start_version >= 2 {
            conn.execute(
                "UPDATE peers SET caps = ?2, power = 'assist' WHERE id = ?1",
                params![peer.as_bytes().as_slice(), "clipboard,files"],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO peer_toggles (peer, toggle, enabled) VALUES (?1, 'clipboard', 0)",
                params![peer.as_bytes().as_slice()],
            )
            .unwrap();
        }

        // Seed v3 wake_info column.
        if start_version >= 3 {
            let wake = PcWakeInfo {
                macs: vec!["aa:bb:cc:dd:ee:ff".into()],
                broadcasts: vec!["192.168.1.255".into()],
            };
            conn.execute(
                "UPDATE peers SET wake_info = ?2 WHERE id = ?1",
                params![peer.as_bytes().as_slice(), wake.to_storage_string()],
            )
            .unwrap();
        }

        // Seed v4 screen column.
        let expected_screen = ScreenShape {
            v: 1,
            aspect: 0.45,
            corners: Some(ScreenCorners { tl: 0.08, tr: 0.08, br: 0.08, bl: 0.08 }),
            cutouts: vec![ScreenRect { x: 0.45, y: 0.01, w: 0.1, h: 0.03 }],
            cutout_path: None,
        };
        if start_version >= 4 {
            conn.execute(
                "UPDATE peers SET screen = ?2 WHERE id = ?1",
                params![peer.as_bytes().as_slice(), serde_json::to_string(&expected_screen).unwrap()],
            )
            .unwrap();
        }

        // Seed v5 timeline and meta tables.
        if start_version >= 5 {
            conn.execute(
                "INSERT INTO timeline (kind, device_id, device_name, incoming, timestamp, title, detail, target, size_bytes, duration_secs, ref_id)
                     VALUES ('file', ?1, 'Pixel 9', 1, ?2, 'photo.jpg', 'Saved', '/tmp/photo.jpg', 4096, 0, 'xfer-1')",
                params![peer.as_bytes().as_slice(), paired_at],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO meta (key, value) VALUES ('timeline_max_days', '60'), ('timeline_max_entries', '2500')",
                [],
            )
            .unwrap();
        }

        // Run Store::init to migrate from `start_version` -> latest (v7).
        let store = Store::init(conn).unwrap();
        let final_ver: i64 =
            store.with(|c| c.pragma_query_value(None, "user_version", |r| r.get(0))).unwrap();
        assert_eq!(final_ver as usize, MIGRATIONS.len(), "migrated from v{start_version} to v7");

        // Verify v1..v4 peer record survived intact.
        let rec = store.get_peer(&peer).unwrap().expect("peer preserved across migration");
        assert_eq!(rec.info.name, format!("Peer-v{start_version}"));
        assert_eq!(rec.info.kind, DeviceKind::Phone);
        assert_eq!(rec.info.model.as_deref(), Some("Pixel 9"));
        assert_eq!(rec.info.accent, Some(0xFF3B82F6));
        assert_eq!(rec.paired_at, paired_at);
        assert_eq!(rec.last_seen, Some(last_seen));
        assert_eq!(rec.last_addrs.len(), 1);

        if start_version >= 2 {
            assert!(rec.caps.contains("clipboard"));
            assert_eq!(rec.power, PowerLevel::Assist);
            assert_eq!(store.toggles(&peer).unwrap().get("clipboard"), Some(&false));
        } else {
            assert!(rec.caps.is_empty());
            assert_eq!(rec.power, PowerLevel::Basic);
        }

        if start_version >= 3 {
            assert_eq!(rec.wake_info.as_ref().unwrap().macs, vec!["aa:bb:cc:dd:ee:ff"]);
            assert_eq!(rec.wake_info.as_ref().unwrap().broadcasts, vec!["192.168.1.255"]);
        } else {
            assert!(rec.wake_info.is_none());
        }

        if start_version >= 4 {
            assert_eq!(rec.info.screen, Some(expected_screen));
        } else {
            assert!(rec.info.screen.is_none());
        }

        if start_version >= 5 {
            assert_eq!(store.timeline_total_count().unwrap(), 1);
            assert_eq!(
                store.timeline_retention().unwrap(),
                TimelineRetention { max_days: 60, max_entries: 2500 }
            );
        } else {
            assert_eq!(store.timeline_total_count().unwrap(), 0);
        }

        // Verify v5 timeline, v6 chat, and v7 send_queue tables are writable and queryable after migration.
        store
            .insert_timeline(
                &NewTimelineEntry {
                    kind: TimelineKind::Link,
                    device_id: peer,
                    device_name: rec.info.name.clone(),
                    incoming: false,
                    timestamp: paired_at + 100,
                    title: "https://nectarlink.app".into(),
                    detail: "Sent".into(),
                    target: "https://nectarlink.app".into(),
                    size_bytes: 0,
                    duration_secs: 0,
                    ref_id: None,
                },
                paired_at + 100,
            )
            .unwrap();

        let note = Notification {
            key: "msg|1".into(),
            app: "com.google.android.apps.messaging".into(),
            app_name: "Messages".into(),
            title: Some("Sam".into()),
            text: Some("Migrated!".into()),
            sub: None,
            when: paired_at * 1000,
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
                title: "Sam".into(),
                group: false,
                avatar: None,
                messages: vec![NotificationChatMessage {
                    sender: Some("Sam".into()),
                    text: "Migrated!".into(),
                    time: paired_at * 1000,
                    self_sent: false,
                    avatar: None,
                }],
            }),
        };
        let tid = store.upsert_chat_notification(&peer, &note, None, false).unwrap().unwrap();
        assert_eq!(store.chat_messages(&peer, &tid, 10).unwrap().len(), 1);

        store
            .enqueue_send_item(
                "q-mig-1",
                &peer,
                &QueuePayload::Link { url: "https://nectarlink.dev".into(), title: None },
                None,
                paired_at * 1000,
            )
            .unwrap();
        assert_eq!(store.list_send_queue(Some(&peer)).unwrap().len(), 1);
    }
}

/// Each schema from v7 to the one before the latest, filled with rows for
/// every table it has, opens with today's code at the latest version with
/// every row still readable.
#[test]
fn migrates_from_every_schema_version_v7_onward_keeping_its_data() {
    assert!(MIGRATIONS.len() > 7, "there are versions after v7 to start from");
    for start_version in 7..MIGRATIONS.len() {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        register_functions(&conn).unwrap();
        for sql in &MIGRATIONS[..start_version] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", start_version as i64).unwrap();

        let peer = DeviceId([0x70 + start_version as u8; 32]);
        let peer_bytes = peer.as_bytes().as_slice();
        let peer_str = peer.to_string();
        let paired_at = 1_750_000_000i64 + start_version as i64;
        let last_seen = paired_at + 60;
        let now_ms = paired_at * 1000;
        let install = "0123456789abcdef0123456789abcdef";
        let screen = ScreenShape { v: 1, aspect: 0.46, corners: None, cutouts: vec![], cutout_path: None };

        // v1 to v4: the peer row with its capabilities, toggles and screen.
        conn.execute(
            "INSERT INTO peers (id, name, kind, os, os_ver, model, accent, paired_at, last_seen, last_addrs,
                                    caps, power, screen)
                 VALUES (?1, ?2, 'phone', 'android', '16', 'Pixel 9', ?3, ?4, ?5, '192.168.1.20:42718',
                         'clipboard,files,unlock', 'assist', ?6)",
            params![
                peer_bytes,
                format!("Peer-v{start_version}"),
                0xFF10B981u32 as i64,
                paired_at,
                last_seen,
                serde_json::to_string(&screen).unwrap(),
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO peer_toggles (peer, toggle, enabled) VALUES (?1, 'clipboard', 0), (?1, 'files', 1)",
            params![peer_bytes],
        )
        .unwrap();

        // v5: a timeline entry and the retention settings.
        conn.execute(
            "INSERT INTO timeline (kind, device_id, device_name, incoming, timestamp, title, detail, target,
                                       size_bytes, duration_secs, ref_id)
                 VALUES ('file', ?1, 'Pixel 9', 1, ?2, 'photo.jpg', 'Saved', '/tmp/photo.jpg', 4096, 0, 'xfer-7')",
            params![peer_bytes, paired_at],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('timeline_max_days', '45'), ('timeline_max_entries', '1200')",
            [],
        )
        .unwrap();

        // v6: a conversation with two messages.
        let thread = chat_thread_id("com.google.android.apps.messaging", "Sam");
        conn.execute(
            "INSERT INTO chat_threads (peer, thread_id, app, app_name, notification_key, reply_action_id,
                                           title, is_group, snippet, last_sender, updated_ms, unread, active)
                 VALUES (?1, ?2, 'com.google.android.apps.messaging', 'Messages', 'msg|7', 'reply', 'Sam', 0,
                         'See you', 'Sam', ?3, 2, 1)",
            params![peer_str, thread, now_ms],
        )
        .unwrap();
        for (text, at) in [("Hello", now_ms - 1000), ("See you", now_ms)] {
            conn.execute(
                "INSERT INTO chat_messages (peer, thread_id, sender, text, time_ms, self_sent)
                     VALUES (?1, ?2, 'Sam', ?3, ?4, 0)",
                params![peer_str, thread, text, at],
            )
            .unwrap();
        }

        // v7: a waiting link and a waiting file send.
        let link_json = serde_json::to_string(&QueuePayload::Link {
            url: "https://nectarlink.dev".into(),
            title: Some("NectarLink".into()),
        })
        .unwrap();
        let file = QueuedFileSpec {
            path: PathBuf::from("/tmp/report.pdf"),
            uri: None,
            name: "report.pdf".into(),
            folder: None,
            size: 4096,
            mtime_ms: now_ms - 5000,
            staged: false,
            resolved: false,
            blake3: None,
        };
        let files_json = serde_json::to_string(&QueuePayload::Files {
            files: vec![file.clone()],
            share_on_arrival: false,
        })
        .unwrap();
        for (id, seq, kind, title, json, bytes, files) in [
            ("q-link", 1, "link", "NectarLink", &link_json, 0i64, 0i64),
            ("q-files", 2, "files", "report.pdf", &files_json, 4096, 1),
        ] {
            conn.execute(
                "INSERT INTO send_queue (id, seq, peer_id, kind, status, created_at, expires_at, title, detail,
                                             payload_json, bytes_total, files_total)
                     VALUES (?1, ?2, ?3, ?4, 'waiting', ?5, ?6, ?7, '', ?8, ?9, ?10)",
                params![id, seq, peer_str, kind, now_ms, now_ms + 86_400_000, title, json, bytes, files],
            )
            .unwrap();
        }

        // v8: the install ID.
        if start_version >= 8 {
            conn.execute("UPDATE peers SET install_id = ?2 WHERE id = ?1", params![peer_bytes, install])
                .unwrap();
        }

        // v9: one Windows user enrolled to unlock with this phone.
        let unlock = UnlockEntry {
            user: "S-1-5-21-1-2-3-1001".into(),
            user_name: "Bee".into(),
            sealed: crate::unlock::Sealed { nonce: [7; ring::aead::NONCE_LEN], ciphertext: vec![1, 2, 3, 4] },
            wrapped: vec![9, 8, 7],
            enrolled_at: paired_at + 10,
        };
        if start_version >= 9 {
            conn.execute(
                "INSERT INTO unlock_vault (peer, user, user_name, nonce, sealed, wrapped, enrolled_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    peer_bytes,
                    unlock.user,
                    unlock.user_name,
                    unlock.sealed.nonce.as_slice(),
                    unlock.sealed.ciphertext,
                    unlock.wrapped,
                    unlock.enrolled_at
                ],
            )
            .unwrap();
        }

        // v10: the older message was deleted on the PC.
        if start_version >= 10 {
            conn.execute("UPDATE chat_messages SET deleted = 1 WHERE text = 'Hello'", []).unwrap();
        }

        // v11: the file send holds no copy of its own (it reads the file in place).
        if start_version >= 11 {
            conn.execute("UPDATE send_queue SET staged_bytes = 0 WHERE id = 'q-files'", []).unwrap();
        }

        // v12: forgets the phone is still owed.
        if start_version >= 12 {
            conn.execute(
                "INSERT INTO unlock_forget_pending (peer, kind, user) VALUES (?1, ?2, ?3), (?1, ?4, '')",
                params![peer_bytes, FORGET_UNLOCK, unlock.user, FORGET_LINUX],
            )
            .unwrap();
        }

        // v13: a transfer cancelled while the phone was away.
        if start_version >= 13 {
            conn.execute(
                "INSERT INTO cancelled_transfers (peer_id, transfer_id, cancelled_at, notify_peer)
                     VALUES (?1, 'xfer-cancelled', ?2, 1)",
                params![peer_str, paired_at],
            )
            .unwrap();
        }

        let store = Store::init(conn).unwrap();
        let from = format!("from v{start_version}");
        let final_ver: i64 =
            store.with(|c| c.pragma_query_value(None, "user_version", |r| r.get(0))).unwrap();
        assert_eq!(final_ver as usize, MIGRATIONS.len(), "{from}");

        // The peer, its toggles and its screen.
        let rec = store.get_peer(&peer).unwrap().expect("peer kept");
        assert_eq!(rec.info.name, format!("Peer-v{start_version}"), "{from}");
        assert_eq!(rec.info.kind, DeviceKind::Phone, "{from}");
        assert_eq!(rec.info.model.as_deref(), Some("Pixel 9"), "{from}");
        assert_eq!(rec.info.accent, Some(0xFF10B981), "{from}");
        assert_eq!(rec.info.screen, Some(screen), "{from}");
        assert_eq!(rec.paired_at, paired_at, "{from}");
        assert_eq!(rec.last_seen, Some(last_seen), "{from}");
        assert_eq!(rec.last_addrs, vec!["192.168.1.20:42718".parse::<SocketAddr>().unwrap()], "{from}");
        assert_eq!(
            rec.caps,
            ["clipboard", "files", "unlock"].into_iter().map(String::from).collect::<BTreeSet<_>>(),
            "{from}"
        );
        assert_eq!(rec.power, PowerLevel::Assist, "{from}");
        // Kept before v14, its install ID said nothing, so it isn't kept.
        let kept = (start_version >= 14).then_some(install);
        assert_eq!(rec.info.install_id.as_deref(), kept, "{from}");
        let toggles = store.toggles(&peer).unwrap();
        assert_eq!((toggles.get("clipboard"), toggles.get("files")), (Some(&false), Some(&true)), "{from}");

        // The timeline and its retention.
        assert_eq!(store.timeline_total_count().unwrap(), 1, "{from}");
        assert_eq!(
            store.timeline_retention().unwrap(),
            TimelineRetention { max_days: 45, max_entries: 1200 },
            "{from}"
        );

        // The conversation; a message deleted before the upgrade stays hidden.
        let threads = store.chat_threads(&peer).unwrap();
        assert_eq!(threads.len(), 1, "{from}");
        assert_eq!(
            (threads[0].title.as_str(), threads[0].unread, threads[0].can_reply()),
            ("Sam", 2, true),
            "{from}"
        );
        let texts: Vec<String> =
            store.chat_messages(&peer, &thread, 10).unwrap().into_iter().map(|m| m.text).collect();
        let expected: &[&str] = if start_version >= 10 { &["See you"] } else { &["See you", "Hello"] };
        assert_eq!(texts, expected, "{from}");

        // The send queue, in order, with what it counts against the cap. Before
        // v11 a waiting file send counts in full; from v11 its own figure stays.
        let queue = store.list_send_queue(Some(&peer)).unwrap();
        let summary: Vec<_> = queue
            .iter()
            .map(|q| {
                (q.id.as_str(), q.kind, q.status.clone(), q.title.as_str(), q.bytes_total, q.files.clone())
            })
            .collect();
        type QueueRow<'a> = (&'a str, QueueKind, QueueStatus, &'a str, u64, Vec<QueuedFileSpec>);
        let expected_queue: Vec<QueueRow<'_>> = vec![
            ("q-link", QueueKind::Link, QueueStatus::Waiting, "NectarLink", 0, vec![]),
            ("q-files", QueueKind::Files, QueueStatus::Waiting, "report.pdf", 4096, vec![file]),
        ];
        assert_eq!(summary, expected_queue, "{from}");
        let staged: Vec<(String, i64)> = store
            .with(|c| {
                c.prepare("SELECT id, staged_bytes FROM send_queue ORDER BY seq")?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect()
            })
            .unwrap();
        let files_staged = if start_version >= 11 { 0 } else { 4096 };
        assert_eq!(
            staged,
            vec![(String::from("q-link"), 0), (String::from("q-files"), files_staged)],
            "{from}"
        );

        // Unlock enrollments and owed forgets.
        let unlocks = store.unlock_entries(&peer).unwrap();
        if start_version >= 9 {
            assert_eq!(unlocks, vec![unlock.clone()], "{from}");
        } else {
            assert!(unlocks.is_empty(), "{from}");
        }
        let owed: Vec<_> =
            store.unlock_forget_pending(&peer).unwrap().into_iter().map(|o| (o.kind, o.user)).collect();
        if start_version >= 12 {
            assert_eq!(
                owed,
                vec![(FORGET_UNLOCK.to_owned(), Some(unlock.user.clone())), (FORGET_LINUX.to_owned(), None)],
                "{from}"
            );
        } else {
            assert!(owed.is_empty(), "{from}");
        }

        // Cancelled transfers, and the newest table takes writes.
        let cancelled = store.list_cancelled_transfers().unwrap();
        if start_version >= 13 {
            assert_eq!(cancelled, vec![(peer, "xfer-cancelled".to_owned())], "{from}");
            assert_eq!(store.pending_cancel_notifications(&peer).unwrap(), vec!["xfer-cancelled"], "{from}");
        } else {
            assert!(cancelled.is_empty(), "{from}");
        }
        store.record_cancelled_transfer(&peer, "xfer-after", paired_at + 1, false).unwrap();
        assert!(store.is_transfer_cancelled(&peer, "xfer-after").unwrap(), "{from}");
    }
}

#[test]
fn install_ids_from_before_0_1_7_go_and_later_ones_stay() {
    let conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    // v13 was the last before they went.
    for sql in &MIGRATIONS[..13] {
        conn.execute_batch(sql).unwrap();
    }
    conn.pragma_update(None, "user_version", 13).unwrap();
    let (before, after) = (DeviceId([0x61; 32]), DeviceId([0x62; 32]));
    for (id, install, paired_at) in [
        (before, "0123456789abcdef0123456789abcdef", 1_797_206_399i64),
        (after, "fedcba9876543210fedcba9876543210", 1_797_206_400i64),
    ] {
        conn.execute(
            "INSERT INTO peers (id, name, kind, os, os_ver, paired_at, install_id)
                 VALUES (?1, 'Phone', 'phone', 'android', '16', ?2, ?3)",
            params![id.as_bytes().as_slice(), paired_at, install],
        )
        .unwrap();
    }
    let store = Store::init(conn).unwrap();
    let kept = |id: &DeviceId| store.get_peer(id).unwrap().expect("still paired").info.install_id;
    assert_eq!(kept(&before), None);
    assert_eq!(kept(&after).as_deref(), Some("fedcba9876543210fedcba9876543210"));
}

#[test]
fn cleanup_peers_merges_only_the_same_install_id() {
    let dir = tempfile::tempdir().unwrap();
    let pixel = DeviceId([0xD0; 32]);
    let old_phone = DeviceId([0xA1; 32]);
    let new_phone = DeviceId([0xA2; 32]);
    let sibling_a = DeviceId([0xB1; 32]);
    let sibling_b = DeviceId([0xB2; 32]);
    let legacy_a = DeviceId([0xC1; 32]);
    let legacy_b = DeviceId([0xC2; 32]);
    let reinstalled = "0123456789abcdef0123456789abcdef";
    let now = 1_760_000_000i64;

    {
        let conn = Connection::open(dir.path().join(FILE_NAME)).unwrap();
        register_functions(&conn).unwrap();
        migrate(&conn).unwrap();
        let insert = |id: DeviceId, name: &str, model: Option<&str>, install: Option<&str>, paired: i64| {
            conn.execute(
                "INSERT INTO peers (id, name, kind, os, os_ver, model, accent, paired_at, last_seen, install_id)
                     VALUES (?1, ?2, 'phone', 'android', '16', ?3, NULL, ?4, ?4, ?5)",
                params![id.as_bytes().as_slice(), name, model, paired, install],
            )
            .unwrap();
        };
        // A phone whose model isn't known yet is never removed.
        insert(pixel, "Pixel 9", None, None, now - 500);
        // The same phone paired again after a reinstall: same install ID, new identity.
        insert(old_phone, "Test Phone", Some("Example X1"), Some(reinstalled), now - 300);
        insert(new_phone, "Test Phone", Some("Example X1"), Some(reinstalled), now - 100);
        // Two family phones with the same model and default name: different devices.
        insert(
            sibling_a,
            "Family Phone",
            Some("Example X1"),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            now - 90,
        );
        insert(
            sibling_b,
            "Family Phone",
            Some("Example X1"),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
            now - 80,
        );
        // Entries from app versions without install IDs are never merged on name alone.
        insert(legacy_a, "Old Phone", Some("Example X1"), None, now - 70);
        insert(legacy_b, "Old Phone", Some("Example X1"), None, now - 60);

        conn.execute(
            "INSERT INTO timeline (kind, device_id, device_name, incoming, timestamp, title, detail, target, size_bytes, duration_secs)
                 VALUES ('file', ?1, 'Test Phone', 1, ?2, 'notes.pdf', '1 file', '/tmp/notes.pdf', 1024, 0)",
            params![old_phone.as_bytes().as_slice(), now - 250],
        )
        .unwrap();
        // Settings kept for the old entry go with it, as when unpairing.
        for key in [
            notify_hidden_key(&old_phone),
            beacon_key_key(&old_phone),
            crate::proximity::settings_key(&old_phone),
            send_helper_key(&old_phone),
            own_send_helper_key(&old_phone),
            adb_reached_key(&old_phone),
            format!("doorbell:{old_phone}"),
            format!("doorbell_heard:{old_phone}"),
            notify_hidden_key(&new_phone),
        ] {
            conn.execute("INSERT INTO meta (key, value) VALUES (?1, 'x')", [key]).unwrap();
        }
    }

    let store = Store::open(dir.path()).unwrap();
    let meta_keys: Vec<String> = store
        .with(|c| {
            let mut stmt = c.prepare("SELECT key FROM meta ORDER BY key")?;
            let mapped = stmt.query_map([], |r| r.get(0))?;
            mapped.collect()
        })
        .unwrap();
    // Only which entry took its place is still known.
    assert!(
        !meta_keys.iter().any(|k| k.ends_with(&old_phone.to_string()) && !k.starts_with("replaced_by:")),
        "{meta_keys:?}"
    );
    assert!(meta_keys.contains(&notify_hidden_key(&new_phone)), "the current entry's stay");
    assert!(
        meta_keys.contains(&crate::proximity::settings_key(&new_phone)),
        "a limit it doesn't have yet comes along"
    );
    let mut ids: Vec<DeviceId> = store.list_peers().unwrap().into_iter().map(|p| p.id).collect();
    ids.sort_by_key(|id| id.0);
    assert_eq!(
        ids,
        vec![new_phone, sibling_a, sibling_b, legacy_a, legacy_b, pixel],
        "only the reinstalled phone's old entry is merged away"
    );

    let page = store.query_timeline(&TimelineQuery { limit: 10, ..Default::default() }, &[]).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.entries[0].device_id, new_phone, "history moves to the current entry");
}

#[test]
fn failed_peer_cleanup_rolls_back_without_deleting_stale_peer() {
    let store = Store::in_memory().unwrap();
    let (old, new) = (DeviceId([0x91; 32]), DeviceId([0x92; 32]));
    let mut phone = info("Test Phone");
    phone.install_id = Some("fedcba9876543210fedcba9876543210".into());
    store.upsert_peer(&old, &phone, 100).unwrap();
    store.set_toggle(&old, "clipboard", false).unwrap();
    store
        .with(|c| {
            c.execute(
                "INSERT INTO timeline (kind, device_id, device_name, incoming, timestamp, title)
                     VALUES ('file', ?1, 'Test Phone', 1, 150, 'report.pdf')",
                params![old.as_bytes().as_slice()],
            )?;
            c.execute_batch(
                "CREATE TRIGGER fail_timeline_move BEFORE UPDATE ON timeline
                     BEGIN SELECT RAISE(ABORT, 'timeline locked'); END;",
            )
        })
        .unwrap();

    assert!(
        store.upsert_peer(&new, &phone, 200).is_err(),
        "failed timeline migration must propagate instead of deleting the stale peer"
    );
    assert_eq!(store.list_peers().unwrap().into_iter().map(|p| p.id).collect::<Vec<_>>(), vec![old]);
    assert_cache_matches(&store, &[old, new]);
    assert_eq!(store.toggle(&old, "clipboard").unwrap(), Some(false));
    let page = store.query_timeline(&TimelineQuery { limit: 10, ..Default::default() }, &[]).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.entries[0].device_id, old);

    // Standalone cleanup_peers (used on startup after migrations) also rolls back completely.
    store.upsert_peer_skipping(&new, &phone, &Place::default(), 200, &[old]).unwrap();
    store
        .with(|c| {
            assert!(cleanup_peers(c, None, &[]).is_err());
            let peers_count: i64 = c.query_row("SELECT COUNT(*) FROM peers", [], |r| r.get(0))?;
            assert_eq!(peers_count, 2, "stale peer must survive a failed merge");
            let new_toggles: i64 = c.query_row(
                "SELECT COUNT(*) FROM peer_toggles WHERE peer = ?1",
                [new.as_bytes().as_slice()],
                |r| r.get(0),
            )?;
            assert_eq!(new_toggles, 0, "copied toggles must roll back with the failed merge");
            let old_toggles: i64 = c.query_row(
                "SELECT COUNT(*) FROM peer_toggles WHERE peer = ?1",
                [old.as_bytes().as_slice()],
                |r| r.get(0),
            )?;
            assert_eq!(old_toggles, 1, "stale peer toggles must remain intact");
            Ok(())
        })
        .unwrap();
}

#[test]
fn the_database_gets_smaller_once_most_of_it_is_unused() {
    let dir = tempfile::tempdir().unwrap();
    let size = || std::fs::metadata(dir.path().join(FILE_NAME)).unwrap().len();
    {
        let store = Store::open(dir.path()).unwrap();
        store.with(|c| c.execute("INSERT INTO meta VALUES ('big', hex(zeroblob(12000000)))", [])).unwrap();
        store.with(|c| c.execute("DELETE FROM meta WHERE key = 'big'", [])).unwrap();
        store.with(|c| c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")).unwrap();
    }
    assert!(size() > 20_000_000);
    drop(Store::open(dir.path()).unwrap());
    assert!(size() < 2_000_000);
}
