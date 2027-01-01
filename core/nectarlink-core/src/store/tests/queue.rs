// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn send_queue_fifo_clipboard_replacement_capacity_ttl_recovery_and_reassign() {
    let store = Store::in_memory().unwrap();
    let peer_a = DeviceId([0x11; 32]);
    let peer_b = DeviceId([0x22; 32]);
    let peer_a_repaired = DeviceId([0x33; 32]);
    store.upsert_peer(&peer_a, &info("Pixel 9"), 100).unwrap();
    store.upsert_peer(&peer_b, &info("Galaxy Tab"), 100).unwrap();
    store.upsert_peer(&peer_a_repaired, &info("Pixel 9"), 200).unwrap();
    let now_ms = 1_760_000_000_000i64;

    // 1. Clipboard replacement moves the replaced item to the end of the queue per peer
    // (and does not touch another peer's clip).
    let c1 = store
        .enqueue_send_item(
            "clip-a1",
            &peer_a,
            &QueuePayload::Clipboard {
                text: "First clip".into(),
                html: None,
                rtf: None,
                skip_history: false,
                no_history: false,
            },
            None,
            now_ms,
        )
        .unwrap();
    assert_eq!(c1.seq, 1);

    let _cb = store
        .enqueue_send_item(
            "clip-b1",
            &peer_b,
            &QueuePayload::Clipboard {
                text: "Peer B clip".into(),
                html: None,
                rtf: None,
                skip_history: false,
                no_history: false,
            },
            None,
            now_ms + 10,
        )
        .unwrap();

    let _link_a = store
        .enqueue_send_item(
            "link-a1",
            &peer_a,
            &QueuePayload::Link { url: "https://nectarlink.dev/docs".into(), title: None },
            None,
            now_ms + 20,
        )
        .unwrap();

    let c2 = store
        .enqueue_send_item(
            "clip-a2",
            &peer_a,
            &QueuePayload::Clipboard {
                text: "Latest clip".into(),
                html: None,
                rtf: None,
                skip_history: false,
                no_history: false,
            },
            None,
            now_ms + 30,
        )
        .unwrap();
    assert_eq!(c2.seq, 4, "clipboard replacement moves item to the end of the queue");
    assert_eq!(c2.title, "Latest clip");

    // Replacing text clipboard with ClipboardImage also moves to the end for the same peer.
    let c3 = store
        .enqueue_send_item(
            "clip-a3",
            &peer_a,
            &QueuePayload::ClipboardImage {
                mime: "image/png".into(),
                width: 100,
                height: 80,
                skip_history: false,
                no_history: false,
                asked: false,
            },
            Some(&[1, 2, 3, 4]),
            now_ms + 40,
        )
        .unwrap();
    assert_eq!(c3.seq, 5);
    assert_eq!(c3.kind, QueueKind::ClipboardImage);
    assert_eq!(c3.bytes_total, 4);

    // Replacing ClipboardImage with text Clipboard clears payload_blob and bytes_total.
    let c4 = store
        .enqueue_send_item(
            "clip-a4",
            &peer_a,
            &QueuePayload::Clipboard {
                text: "Final text clip".into(),
                html: None,
                rtf: None,
                skip_history: false,
                no_history: false,
            },
            None,
            now_ms + 50,
        )
        .unwrap();
    assert_eq!(c4.seq, 6);
    assert_eq!(c4.kind, QueueKind::Clipboard);
    assert_eq!(c4.bytes_total, 0);
    let (_, _, blob_after, _) = store.get_queue_item("clip-a4").unwrap().unwrap();
    assert!(blob_after.is_none(), "replacing ClipboardImage with text Clipboard frees payload_blob");

    let list_a = store.list_send_queue(Some(&peer_a)).unwrap();
    assert_eq!(list_a.len(), 2);
    assert_eq!(list_a[0].id, "link-a1");
    assert_eq!(list_a[1].id, "clip-a4");

    let list_b = store.list_send_queue(Some(&peer_b)).unwrap();
    assert_eq!(list_b.len(), 1);
    assert_eq!(list_b[0].id, "clip-b1");
    assert_eq!(list_b[0].title, "Peer B clip");

    // 2. Startup recovery: reset_interrupted_sending resets 'sending' back to 'waiting'.
    assert!(store.mark_queue_sending("link-a1").unwrap());
    assert_eq!(store.list_send_queue(Some(&peer_a)).unwrap()[0].status, QueueStatus::Sending);
    assert_eq!(store.reset_interrupted_sending().unwrap(), 1);
    assert_eq!(store.list_send_queue(Some(&peer_a)).unwrap()[0].status, QueueStatus::Waiting);

    // 3. Per-type TTL expiry (CameraRequest = 2 min, Link/Clip = 24h, Files = 7d).
    store
        .enqueue_send_item(
            "cam-a1",
            &peer_a,
            &QueuePayload::CameraRequest { request_id: "req-1".into(), mode: CameraCaptureMode::Photo },
            None,
            now_ms,
        )
        .unwrap();
    store
        .enqueue_send_item(
            "file-a1",
            &peer_a,
            &QueuePayload::Files {
                share_on_arrival: false,
                files: vec![QueuedFileSpec {
                    path: PathBuf::from("/tmp/doc.pdf"),
                    uri: None,
                    name: "doc.pdf".into(),
                    folder: None,
                    size: 1024,
                    mtime_ms: now_ms,
                    staged: false,
                    resolved: false,
                    blake3: None,
                }],
            },
            None,
            now_ms,
        )
        .unwrap();

    // Advance 3 minutes: only CameraRequest expires.
    let expired_2m = store.expire_stale_queue_items(now_ms + 3 * 60 * 1000).unwrap();
    assert_eq!(expired_2m, 1);
    let cam_item =
        store.list_send_queue(Some(&peer_a)).unwrap().into_iter().find(|i| i.id == "cam-a1").unwrap();
    assert_eq!(cam_item.status, QueueStatus::Expired { why: NotSent::ExpiredRequest });

    // Advance 25 hours: Link and Clipboard items expire and are removed, while Files (7d) stays Waiting.
    let expired_24h = store.expire_stale_queue_items(now_ms + 25 * 3600 * 1000).unwrap();
    assert_eq!(expired_24h, 3); // clip-a4, link-a1, clip-b1
    let file_item =
        store.list_send_queue(Some(&peer_a)).unwrap().into_iter().find(|i| i.id == "file-a1").unwrap();
    assert_eq!(file_item.status, QueueStatus::Waiting);

    // Advance 8 days: Files item expires with 7-day message.
    let expired_7d = store.expire_stale_queue_items(now_ms + 8 * 86_400 * 1000).unwrap();
    assert_eq!(expired_7d, 1);
    let file_item =
        store.list_send_queue(Some(&peer_a)).unwrap().into_iter().find(|i| i.id == "file-a1").unwrap();
    assert_eq!(file_item.status, QueueStatus::Expired { why: NotSent::ExpiredWeek });

    // 4. Re-pairing peer ID reassignment moves queued items to the new peer ID:
    // the camera request and the file, as expired clips and links are gone.
    let moved = store.reassign_send_queue_peer(&peer_a, &peer_a_repaired).unwrap();
    assert_eq!(moved, 2);
    assert!(store.list_send_queue(Some(&peer_a)).unwrap().is_empty());
    assert_eq!(store.list_send_queue(Some(&peer_a_repaired)).unwrap().len(), 2);

    // Clear all finished (failed + expired) items.
    store.clear_finished_queue_items(None).unwrap();
    assert!(store.list_send_queue(None).unwrap().is_empty());

    // 5. Capacity limits: > 10 GiB of copies and > 200 active items return Error::QueueFull.
    let huge = |staged: bool| QueuePayload::Files {
        share_on_arrival: false,
        files: vec![QueuedFileSpec {
            path: PathBuf::from("/tmp/huge.bin"),
            uri: None,
            name: "huge.bin".into(),
            folder: None,
            size: MAX_QUEUE_ACTIVE_BYTES + 1,
            mtime_ms: now_ms,
            staged,
            resolved: false,
            blake3: None,
        }],
    };
    // A file sent from its own path is read from where it is: any size goes.
    let from_path = store.enqueue_send_item("huge-file", &peer_b, &huge(false), None, now_ms);
    assert!(from_path.is_ok(), "a path-referenced file over 10 GiB must queue: {from_path:?}");
    assert!(store.remove_queue_item("huge-file").unwrap().is_some());
    // A copy NectarLink would hold counts against the 10 GiB.
    let copied = store.enqueue_send_item("huge-copy", &peer_b, &huge(true), None, now_ms);
    assert!(matches!(copied, Err(Error::QueueFull(_))), "expected QueueFull for a >10 GiB copy: {copied:?}");

    for i in 0..MAX_QUEUE_ACTIVE_ITEMS {
        store
            .enqueue_send_item(
                &format!("item-{i}"),
                &peer_b,
                &QueuePayload::Link { url: format!("https://nectarlink.dev/{i}"), title: None },
                None,
                now_ms + i as i64,
            )
            .unwrap();
    }
    let over_cap = store.enqueue_send_item(
        "item-200",
        &peer_b,
        &QueuePayload::Link { url: "https://nectarlink.dev/overflow".into(), title: None },
        None,
        now_ms + 999,
    );
    assert!(matches!(over_cap, Err(Error::QueueFull(_))), "expected QueueFull at 201st item: {over_cap:?}");
}

#[test]
fn a_staged_copy_goes_even_when_its_queue_row_cant_be_read() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let peer = DeviceId([0x45; 32]);
    store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
    for id in ["q-unreadable", "q-unpair-unreadable"] {
        let stage_dir = dir.path().join("queue_staging").join(id);
        std::fs::create_dir_all(&stage_dir).unwrap();
        let path = stage_dir.join("0_doc.txt");
        std::fs::write(&path, b"staged-bytes").unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        let spec = QueuedFileSpec {
            path,
            uri: None,
            name: "doc.txt".into(),
            folder: None,
            size: meta.len(),
            mtime_ms: file_mtime_ms(&meta),
            staged: true,
            resolved: false,
            blake3: None,
        };
        store
            .enqueue_send_item(
                id,
                &peer,
                &QueuePayload::Files { share_on_arrival: false, files: vec![spec] },
                None,
                1_760_000_000_000,
            )
            .unwrap();
    }
    // Damaged, or sealed with a key this install no longer has.
    store.with(|c| c.execute("UPDATE send_queue SET payload_json = 'not a payload'", [])).unwrap();

    store.mark_queue_failed("q-unreadable", &NotSent::Refused).unwrap();
    assert!(store.clear_finished_queue_items(Some(&peer)).unwrap().is_empty());
    assert!(!dir.path().join("queue_staging").join("q-unreadable").exists());

    let (existed, dropped) = store.remove_peer_with_queue(&peer).unwrap();
    assert!(existed && dropped.is_empty());
    assert!(!dir.path().join("queue_staging").join("q-unpair-unreadable").exists());
}

#[test]
fn send_queue_preserved_on_clear_history_and_staged_files_deleted_on_all_terminal_paths() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let peer = DeviceId([0x44; 32]);
    store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
    let now_ms = 1_760_000_000_000i64;

    let stage_file = |id: &str, name: &str| -> QueuedFileSpec {
        let stage_dir = dir.path().join("queue_staging").join(id);
        std::fs::create_dir_all(&stage_dir).unwrap();
        let path = stage_dir.join(format!("0_{name}"));
        std::fs::write(&path, b"staged-bytes").unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        QueuedFileSpec {
            path,
            uri: None,
            name: name.into(),
            folder: None,
            size: meta.len(),
            mtime_ms: file_mtime_ms(&meta),
            staged: true,
            resolved: false,
            blake3: None,
        }
    };

    // Enqueue 5 staged items for the 5 terminal paths.
    for id in ["q-complete", "q-cancel", "q-expire", "q-fail-clear", "q-unpair"] {
        let spec = stage_file(id, "doc.txt");
        store
            .enqueue_send_item(
                id,
                &peer,
                &QueuePayload::Files { share_on_arrival: false, files: vec![spec] },
                None,
                now_ms,
            )
            .unwrap();
        assert!(dir.path().join("queue_staging").join(id).exists());
    }

    // Seed timeline and chat cache, then call clear_all_history_and_cache:
    // timeline and chat cache are cleared, while send_queue and staged files are preserved.
    store
        .insert_timeline(
            &NewTimelineEntry {
                kind: TimelineKind::Link,
                device_id: peer,
                device_name: "Pixel 9".into(),
                incoming: false,
                timestamp: 100,
                title: "Example".into(),
                detail: "https://example.com".into(),
                target: "https://example.com".into(),
                size_bytes: 0,
                duration_secs: 0,
                ref_id: None,
            },
            100,
        )
        .unwrap();
    store.clear_all_history_and_cache().unwrap();
    assert_eq!(store.timeline_total_count().unwrap(), 0);
    assert_eq!(
        store.list_send_queue(Some(&peer)).unwrap().len(),
        5,
        "clear_all_history_and_cache must preserve send_queue items"
    );
    for id in ["q-complete", "q-cancel", "q-expire", "q-fail-clear", "q-unpair"] {
        assert!(
            dir.path().join("queue_staging").join(id).exists(),
            "staged directory for {id} must still exist after clear_all_history_and_cache"
        );
    }

    // Terminal path 1: Complete
    store.complete_queue_item("q-complete").unwrap();
    assert!(!dir.path().join("queue_staging").join("q-complete").exists());

    // Terminal path 2: Cancel (remove_queue_item)
    store.remove_queue_item("q-cancel").unwrap();
    assert!(!dir.path().join("queue_staging").join("q-cancel").exists());

    // Terminal path 3: Fail followed by clear_finished_queue_items
    store.mark_queue_failed("q-fail-clear", &NotSent::Refused).unwrap();
    assert!(
        dir.path().join("queue_staging").join("q-fail-clear").exists(),
        "staged file remains while failed so user can retry before clearing"
    );
    store.clear_finished_queue_items(Some(&peer)).unwrap();
    assert!(!dir.path().join("queue_staging").join("q-fail-clear").exists());

    // Terminal path 4: Expire (isolate q-expire by setting its expires_at earlier than q-unpair)
    store
        .with(|c| c.execute("UPDATE send_queue SET expires_at = ?1 WHERE id = 'q-expire'", [now_ms + 100]))
        .unwrap();
    assert_eq!(store.expire_stale_queue_items(now_ms + 200).unwrap(), 1);
    assert!(
        dir.path().join("queue_staging").join("q-expire").exists(),
        "an expired item keeps its staged file, so Retry still works"
    );
    store.clear_finished_queue_items(Some(&peer)).unwrap();
    assert!(!dir.path().join("queue_staging").join("q-expire").exists());

    // Terminal path 5: Unpair, which removes the device and its queue together.
    let (existed, dropped) = store.remove_peer_with_queue(&peer).unwrap();
    assert!(existed);
    assert!(dropped.iter().any(|(id, _)| id == "q-unpair"));
    assert!(!dir.path().join("queue_staging").join("q-unpair").exists());
    assert!(store.list_send_queue(Some(&peer)).unwrap().is_empty());
    assert!(store.get_peer(&peer).unwrap().is_none());
}

#[test]
fn staging_cleanup_never_deletes_outside_the_items_staging_folder() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("precious.txt");
    std::fs::write(&outside, b"keep").unwrap();
    let staged = dir.path().join("queue_staging").join("q1").join("a.txt");
    std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
    std::fs::write(&staged, b"x").unwrap();
    let spec = |path: PathBuf| QueuedFileSpec {
        path,
        uri: None,
        name: "a.txt".into(),
        folder: None,
        size: 1,
        mtime_ms: 0,
        staged: true,
        resolved: false,
        blake3: None,
    };
    // A damaged row: a staged file outside staging, and a path escaping it.
    let payload = QueuePayload::Files {
        share_on_arrival: false,
        files: vec![
            spec(outside.clone()),
            spec(dir.path().join("queue_staging").join("q1").join("..").join("..").join("precious.txt")),
        ],
    };
    cleanup_staged_payload(Some(dir.path()), "q1", Some(&payload));
    assert!(outside.exists());
    assert!(!staged.exists(), "the item's own staging folder goes");
    cleanup_staged_payload(Some(dir.path()), "..", None);
    assert!(dir.path().join("queue_staging").exists(), "an id can't point at the parent");
}

#[test]
fn a_finished_queue_item_isnt_moved_back_to_sending_or_waiting() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x56; 32]);
    store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
    let id = "q-guard";
    let link = QueuePayload::Link { url: "https://example.com".into(), title: None };
    store.enqueue_send_item(id, &peer, &link, None, 1_000).unwrap();
    store.mark_queue_failed(id, &NotSent::Refused).unwrap();
    assert!(!store.mark_queue_sending(id).unwrap(), "a failed item stays failed");
    assert!(!store.mark_queue_retry_or_wait(id, 1, 0, None).unwrap());
    assert!(store.retry_queue_item(id, 2_000).unwrap(), "Retry is the way back");
    assert!(store.mark_queue_sending(id).unwrap());
    assert!(store.mark_queue_retry_or_wait(id, 1, 0, None).unwrap());
}

#[test]
fn a_send_whose_files_changed_goes_on_as_they_are_now() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x57; 32]);
    store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
    let path = dir.path().join("report.docx");
    std::fs::write(&path, b"first").unwrap();
    let queued = QueuedFileSpec {
        path: path.clone(),
        uri: None,
        name: "report.docx".into(),
        folder: None,
        size: 5,
        mtime_ms: file_mtime_ms(&std::fs::metadata(&path).unwrap()),
        staged: false,
        resolved: false,
        blake3: Some("0".repeat(64)),
    };
    let platform = crate::NoopPlatform;
    assert_eq!(queued.if_changed(&platform), Ok(None));
    std::fs::write(&path, b"saved once more").unwrap();
    let now = queued.if_changed(&platform).unwrap().unwrap();
    assert_eq!((now.size, &now.blake3), (15, &None));
    assert!(QueuedFileSpec { staged: true, ..queued.clone() }.if_changed(&platform).is_err());
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(queued.if_changed(&platform), Err(NotSent::FileGone { .. })));

    let payload =
        |file: &QueuedFileSpec| QueuePayload::Files { files: vec![file.clone()], share_on_arrival: false };
    store.enqueue_send_item("q", &peer, &payload(&queued), None, 1_000).unwrap();
    assert!(store.note_changed_files("q", &payload(&now), false).unwrap());
    let (item, noted, _, _) = store.get_queue_item("q").unwrap().unwrap();
    assert_eq!((item.bytes_total, item.started, noted), (15, false, payload(&now)));

    // Begun already: it begins once more, and nothing of it is over there.
    assert!(store.mark_files_sending("q", 1).unwrap());
    store.update_queue_progress("q", 7, 0).unwrap();
    assert_eq!(store.begun_anew("q").unwrap(), 0);
    for times in [1, 2] {
        assert!(store.note_changed_files("q", &payload(&now), true).unwrap());
        assert!(store.mark_files_sending("q", 1).unwrap());
        assert_eq!(store.begun_anew("q").unwrap(), times);
    }
    let (item, ..) = store.get_queue_item("q").unwrap().unwrap();
    assert_eq!((item.bytes_done, item.started), (0, true));
    assert_eq!(store.begun_anew("none").unwrap(), 0);
    let two = QueuePayload::Files { files: vec![now.clone(), now], share_on_arrival: false };
    assert!(!store.note_changed_files("q", &two, false).unwrap(), "one was taken out since");
}

#[test]
fn files_and_messages_wait_in_lanes_of_their_own() {
    for kind in [
        QueueKind::Files,
        QueueKind::Folder,
        QueueKind::Clipboard,
        QueueKind::ClipboardImage,
        QueueKind::Link,
        QueueKind::HandoffDocument,
        QueueKind::Recording,
        QueueKind::TaskNotify,
        QueueKind::CameraRequest,
    ] {
        let quoted = format!("'{}'", kind.as_str());
        assert_eq!(QueueLane::Files.kind_sql().contains(&quoted), kind.is_file_based(), "{kind:?}");
        assert_eq!(kind.lane() == QueueLane::Files, kind.is_file_based(), "{kind:?}");
    }

    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x57; 32]);
    store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
    let file = QueuedFileSpec {
        path: PathBuf::from("big.mkv"),
        uri: None,
        name: "big.mkv".into(),
        folder: None,
        size: 1 << 30,
        mtime_ms: 1,
        staged: false,
        resolved: false,
        blake3: None,
    };
    store
        .enqueue_send_item(
            "q-file",
            &peer,
            &QueuePayload::Files { share_on_arrival: false, files: vec![file] },
            None,
            1_000,
        )
        .unwrap();
    assert!(!store.has_active_messages_for_peer(&peer).unwrap(), "a file holds up no clip");
    let clip = QueuePayload::Clipboard {
        text: "copied".into(),
        html: None,
        rtf: None,
        skip_history: false,
        no_history: false,
    };
    store.enqueue_send_item("q-clip", &peer, &clip, None, 1_001).unwrap();
    let link = QueuePayload::Link { url: "https://example.com".into(), title: None };
    store.enqueue_send_item("q-link", &peer, &link, None, 1_002).unwrap();
    assert!(store.has_active_messages_for_peer(&peer).unwrap());

    let mut lanes = store.lanes_with_waiting_items(0, &std::collections::HashSet::new()).unwrap();
    lanes.sort_by_key(|(_, lane)| *lane == QueueLane::Messages);
    assert_eq!(lanes, [(peer, QueueLane::Files), (peer, QueueLane::Messages)]);
    let head = |lane| match store
        .head_waiting_item_for_peer(&peer, lane, 0, &std::collections::HashSet::new())
        .unwrap()?
    {
        QueueHead::Item(row) => Some(row.0.id),
        QueueHead::Unreadable { id, .. } => panic!("{id} can't be read"),
    };
    assert_eq!(head(QueueLane::Files).as_deref(), Some("q-file"));
    assert_eq!(head(QueueLane::Messages).as_deref(), Some("q-clip"), "oldest first within a lane");

    // One that's paused is passed over, by itself and as the lane's only one.
    let paused = std::collections::HashSet::from(["q-file".to_owned()]);
    let file = store.head_waiting_item_for_peer(&peer, QueueLane::Files, 0, &paused).unwrap();
    assert!(file.is_none());
    assert_eq!(store.lanes_with_waiting_items(0, &paused).unwrap(), [(peer, QueueLane::Messages)]);
    assert!(store.mark_queue_retry_or_wait("q-file", 1, 500, None).unwrap());
    let none = std::collections::HashSet::new();
    let wakes =
        |aside: &std::collections::HashSet<String>| store.next_queue_wake_ms(&[peer], &none, aside).unwrap();
    assert_eq!(wakes(&std::collections::HashSet::new()), Some(500));
    assert_ne!(wakes(&paused), Some(500), "or it would be looked for all the time");
    assert!(store.mark_queue_retry_or_wait("q-file", 0, 0, None).unwrap());

    // The file on its way doesn't stop the next message.
    assert!(store.mark_queue_sending("q-file").unwrap());
    assert_eq!(head(QueueLane::Files), None);
    assert_eq!(head(QueueLane::Messages).as_deref(), Some("q-clip"));
}

#[test]
fn send_queue_clipboard_image_size_cap_and_active_bytes_accounting() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x55; 32]);
    store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
    let now_ms = 1_760_000_000_000i64;

    // 1. ClipboardImage > MAX_QUEUE_CLIPBOARD_IMAGE_BYTES (50 MiB) is rejected with QueueFull.
    let oversized = vec![0u8; MAX_QUEUE_CLIPBOARD_IMAGE_BYTES + 1];
    let res = store.enqueue_send_item(
        "img-too-big",
        &peer,
        &QueuePayload::ClipboardImage {
            mime: "image/png".into(),
            width: 100,
            height: 100,
            skip_history: false,
            no_history: false,
            asked: false,
        },
        Some(&oversized),
        now_ms,
    );
    assert!(matches!(res, Err(Error::QueueFull(_))), "expected QueueFull for >50 MiB image: {res:?}");

    // 2. ClipboardImage bytes count toward MAX_QUEUE_ACTIVE_BYTES (10 GiB).
    store
        .enqueue_send_item(
            "almost-full-file",
            &peer,
            &QueuePayload::Files {
                share_on_arrival: false,
                files: vec![QueuedFileSpec {
                    path: PathBuf::from("/tmp/big.bin"),
                    uri: None,
                    name: "big.bin".into(),
                    folder: None,
                    size: MAX_QUEUE_ACTIVE_BYTES - 10,
                    mtime_ms: now_ms,
                    // A copy NectarLink holds: only copies count toward the cap.
                    staged: true,
                    resolved: false,
                    blake3: None,
                }],
            },
            None,
            now_ms,
        )
        .unwrap();
    let img_exceeding_total = store.enqueue_send_item(
        "img-overflow-total",
        &peer,
        &QueuePayload::ClipboardImage {
            mime: "image/png".into(),
            width: 10,
            height: 10,
            skip_history: false,
            no_history: false,
            asked: false,
        },
        Some(&[0u8; 20]),
        now_ms + 1,
    );
    assert!(
        matches!(img_exceeding_total, Err(Error::QueueFull(_))),
        "expected QueueFull when ClipboardImage pushes active bytes over 10 GiB: {img_exceeding_total:?}"
    );
}

#[test]
fn send_queue_wake_ms_ignores_offline_peer_retries_and_clears_retry_delays() {
    let store = Store::in_memory().unwrap();
    let offline_peer = DeviceId([0x66; 32]);
    let online_peer = DeviceId([0x77; 32]);
    store.upsert_peer(&offline_peer, &info("Offline Phone"), 100).unwrap();
    store.upsert_peer(&online_peer, &info("Online Phone"), 100).unwrap();
    let now_ms = 1_760_000_000_000i64;

    let item_off = store
        .enqueue_send_item(
            "off-1",
            &offline_peer,
            &QueuePayload::Link { url: "https://nectarlink.dev/off".into(), title: None },
            None,
            now_ms,
        )
        .unwrap();
    store.mark_queue_retry_or_wait("off-1", 1, now_ms + 1_000, Some("disconnected")).unwrap();

    // When offline_peer is not in online_peers, next_queue_wake_ms ignores its next_retry_ms
    // and returns only min(expires_at).
    let wake_no_online = store
        .next_queue_wake_ms(&[], &std::collections::HashSet::new(), &std::collections::HashSet::new())
        .unwrap();
    assert_eq!(wake_no_online, Some(item_off.expires_at));

    // When offline_peer IS in online_peers, its next_retry_ms is returned.
    let wake_with_online = store
        .next_queue_wake_ms(
            &[offline_peer],
            &std::collections::HashSet::new(),
            &std::collections::HashSet::new(),
        )
        .unwrap();
    assert_eq!(wake_with_online, Some(now_ms + 1_000));

    // clear_send_queue_retry_delays resets next_retry_ms to 0 for the disconnected peer.
    assert_eq!(store.clear_send_queue_retry_delays(&offline_peer).unwrap(), 1);
    assert_eq!(
        store
            .next_queue_wake_ms(
                &[offline_peer, online_peer],
                &std::collections::HashSet::new(),
                &std::collections::HashSet::new()
            )
            .unwrap(),
        Some(item_off.expires_at)
    );
}

/// A protector that visibly changes the bytes, so a test can tell sealed from plain.
struct Flip;
impl crate::identity::KeyProtector for Flip {
    fn id(&self) -> u8 {
        9
    }
    fn protect(&self, plain: &[u8]) -> std::io::Result<Vec<u8>> {
        Ok(plain.iter().map(|b| b ^ 0x5a).collect())
    }
    fn unprotect(&self, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
        self.protect(sealed)
    }
}

fn raw_queue_columns(store: &Store) -> Vec<(String, String, String, Option<Vec<u8>>)> {
    store
        .with(|c| {
            let mut stmt = c.prepare("SELECT title, detail, payload_json, payload_blob FROM send_queue")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            rows.collect()
        })
        .unwrap()
}

#[test]
fn queued_clips_are_sealed_on_disk_and_read_back_whole() {
    let store = Store::in_memory().unwrap();
    store.seal_queue_with(Arc::new(Flip)).unwrap();
    let peer = DeviceId([7; 32]);
    store.upsert_peer(&peer, &info("Phone"), 1).unwrap();
    let secret = "hunter2-the-password";
    let payload = QueuePayload::Clipboard {
        text: secret.into(),
        html: None,
        rtf: None,
        skip_history: false,
        no_history: false,
    };
    let item = store.enqueue_send_item("c1", &peer, &payload, None, 1000).unwrap();
    assert_eq!(item.title, secret, "the caller still sees what it queued");

    let (title, detail, json, _) = raw_queue_columns(&store).remove(0);
    assert!(json.starts_with(SEALED_PREFIX));
    for column in [&title, &detail, &json] {
        assert!(!column.contains(secret), "the clip leaked into {column}");
    }

    let listed = store.list_send_queue(None).unwrap();
    assert_eq!(listed[0].title, secret, "the queue shows it after opening it");
    let (_, back, _, _) = store.get_queue_item("c1").unwrap().unwrap();
    assert_eq!(back, payload);
}

#[test]
fn queued_images_are_sealed_and_files_are_left_alone() {
    let store = Store::in_memory().unwrap();
    store.seal_queue_with(Arc::new(Flip)).unwrap();
    let peer = DeviceId([7; 32]);
    store.upsert_peer(&peer, &info("Phone"), 1).unwrap();
    let bytes = b"not really a png".to_vec();
    let image = QueuePayload::ClipboardImage {
        mime: "image/png".into(),
        width: 1,
        height: 1,
        skip_history: false,
        no_history: false,
        asked: false,
    };
    store.enqueue_send_item("i1", &peer, &image, Some(&bytes), 1000).unwrap();
    assert_ne!(raw_queue_columns(&store)[0].3.as_deref(), Some(bytes.as_slice()));
    let (_, _, blob, _) = store.get_queue_item("i1").unwrap().unwrap();
    assert_eq!(blob.as_deref(), Some(bytes.as_slice()));
}

#[test]
fn a_new_device_key_drops_what_the_old_one_sealed_and_keeps_the_rest() {
    let store = Store::in_memory().unwrap();
    store.seal_queue_with(Arc::new(Flip)).unwrap();
    let peer = DeviceId([7; 32]);
    store.upsert_peer(&peer, &info("Phone"), 1).unwrap();
    let link = QueuePayload::Link { url: "https://nectarlink.org".into(), title: None };
    store.enqueue_send_item("l1", &peer, &link, None, 1000).unwrap();
    store
        .save_unlock(
            &peer,
            &UnlockEntry {
                user: "S-1-5-21-1-2-3-1001".into(),
                user_name: "Bee".into(),
                sealed: crate::unlock::Sealed { nonce: [7; ring::aead::NONCE_LEN], ciphertext: vec![1] },
                wrapped: vec![9],
                enrolled_at: 1,
            },
        )
        .unwrap();
    store.add_unlock_forget_pending(&peer, FORGET_UNLOCK, None).unwrap();
    store.forget_device_key().unwrap();
    assert!(raw_queue_columns(&store).is_empty());
    assert!(store.unlock_entries(&peer).unwrap().is_empty());
    assert!(store.unlock_forget_pending(&peer).unwrap().is_empty());
    assert_eq!(store.list_peers().unwrap().len(), 1, "the phone and its settings stay");
}

#[test]
fn clips_queued_before_sealing_are_sealed_at_startup() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([7; 32]);
    store.upsert_peer(&peer, &info("Phone"), 1).unwrap();
    let secret = "from-an-older-version";
    let payload = QueuePayload::Clipboard {
        text: secret.into(),
        html: None,
        rtf: None,
        skip_history: false,
        no_history: false,
    };
    // No protector yet, and written the way an older version did.
    store.enqueue_send_item("old", &peer, &payload, None, 1000).unwrap();
    store
        .with(|c| {
            let json = serde_json::to_string(&payload).unwrap();
            c.execute(
                "UPDATE send_queue SET title = ?1, payload_json = ?2 WHERE id = 'old'",
                params![secret, json],
            )
        })
        .unwrap();
    assert_eq!(store.seal_queue_with(Arc::new(Flip)).unwrap(), 1);
    let (title, _, json, _) = raw_queue_columns(&store).remove(0);
    assert!(!title.contains(secret) && !json.contains(secret));
    assert_eq!(store.list_send_queue(None).unwrap()[0].title, secret);
}

#[test]
fn clearing_kinds_leaves_other_kinds() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([7; 32]);
    store.upsert_peer(&peer, &info("Phone"), 1).unwrap();
    let clip = QueuePayload::Clipboard {
        text: "x".into(),
        html: None,
        rtf: None,
        skip_history: false,
        no_history: false,
    };
    let link = QueuePayload::Link { url: "https://example.com".into(), title: None };
    store.enqueue_send_item("c", &peer, &clip, None, 1000).unwrap();
    store.enqueue_send_item("l", &peer, &link, None, 1000).unwrap();
    assert_eq!(store.remove_queue_items_of_kinds(&[QueueKind::Clipboard]).unwrap(), 1);
    assert!(!store.has_queue_item("c") && store.has_queue_item("l"));
}

#[test]
fn retry_queue_item_enforces_limits_and_deduplicates_clipboard() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x88; 32]);
    store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
    let now_ms = 1_760_000_000_000i64;

    store
        .enqueue_send_item(
            "clip-failed",
            &peer,
            &QueuePayload::Clipboard {
                text: "old".into(),
                html: None,
                rtf: None,
                skip_history: false,
                no_history: false,
            },
            None,
            now_ms,
        )
        .unwrap();
    store.mark_queue_failed("clip-failed", &NotSent::Unreachable).unwrap();

    store
        .enqueue_send_item(
            "clip-waiting",
            &peer,
            &QueuePayload::Clipboard {
                text: "new".into(),
                html: None,
                rtf: None,
                skip_history: false,
                no_history: false,
            },
            None,
            now_ms + 1,
        )
        .unwrap();

    assert!(store.retry_queue_item("clip-failed", now_ms + 2).unwrap());
    let waiting: Vec<_> = store
        .list_send_queue(Some(&peer))
        .unwrap()
        .into_iter()
        .filter(|i| i.status == QueueStatus::Waiting)
        .collect();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].id, "clip-failed");
}

#[test]
fn a_busy_lanes_retries_dont_wake_the_queue_coordinator() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x44; 32]);
    store.upsert_peer(&peer, &info("Pixel"), 100).unwrap();
    let now_ms = 1_760_000_000_000i64;
    let link = QueuePayload::Link { url: "https://nectarlink.dev/a".into(), title: None };
    let item = store.enqueue_send_item("l1", &peer, &link, None, now_ms).unwrap();
    store.mark_queue_retry_or_wait("l1", 1, now_ms + 500, Some("retry")).unwrap();
    let none = std::collections::HashSet::new();
    assert_eq!(
        store.next_queue_wake_ms(&[peer], &none, &std::collections::HashSet::new()).unwrap(),
        Some(now_ms + 500)
    );

    // The messages lane has a worker: its retry is the worker's, only the expiry is left.
    let messages_busy: std::collections::HashSet<_> = [(peer, QueueLane::Messages)].into();
    assert_eq!(
        store.next_queue_wake_ms(&[peer], &messages_busy, &std::collections::HashSet::new()).unwrap(),
        Some(item.expires_at)
    );
    // A worker in the other lane changes nothing.
    let files_busy: std::collections::HashSet<_> = [(peer, QueueLane::Files)].into();
    assert_eq!(
        store.next_queue_wake_ms(&[peer], &files_busy, &std::collections::HashSet::new()).unwrap(),
        Some(now_ms + 500)
    );
    // Another device's busy lane neither.
    let other_busy: std::collections::HashSet<_> = [(DeviceId([0x45; 32]), QueueLane::Messages)].into();
    assert_eq!(
        store.next_queue_wake_ms(&[peer], &other_busy, &std::collections::HashSet::new()).unwrap(),
        Some(now_ms + 500)
    );
}

#[test]
fn structured_queue_full_errors_report_kind_and_numbers_and_uri_items_bypass_copy_cap() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x88; 32]);
    store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
    let now_ms = 1_760_000_000_000i64;

    // 1. A >10 GiB by-reference content:// URI item (`staged: false`) queues without hitting the copy cap.
    let uri_payload = QueuePayload::Files {
        share_on_arrival: false,
        files: vec![QueuedFileSpec {
            path: PathBuf::new(),
            uri: Some("content://com.android.providers.media.documents/document/video%3A1".into()),
            name: "big-video.mp4".into(),
            folder: None,
            size: 32 * 1024 * 1024 * 1024,
            mtime_ms: now_ms,
            staged: false,
            resolved: false,
            blake3: None,
        }],
    };
    assert_eq!(uri_payload.staged_bytes(None), 0);
    let item = store.enqueue_send_item("uri-32gb", &peer, &uri_payload, None, now_ms).unwrap();
    assert_eq!(item.bytes_total, 32 * 1024 * 1024 * 1024);
    assert_eq!(
        item.files[0].uri.as_deref(),
        Some("content://com.android.providers.media.documents/document/video%3A1")
    );
    assert!(store.remove_queue_item("uri-32gb").unwrap().is_some());

    // 2. Staged bytes exceeding 10 GiB return structured BytesLimit with requested, used, and limit.
    let four_gb = 4 * 1024 * 1024 * 1024u64;
    let seven_gb = 7 * 1024 * 1024 * 1024u64;
    store
        .enqueue_send_item(
            "staged-4gb",
            &peer,
            &QueuePayload::Files {
                share_on_arrival: false,
                files: vec![QueuedFileSpec {
                    path: PathBuf::from("/tmp/4gb.bin"),
                    uri: None,
                    name: "4gb.bin".into(),
                    folder: None,
                    size: four_gb,
                    mtime_ms: now_ms,
                    staged: true,
                    resolved: false,
                    blake3: None,
                }],
            },
            None,
            now_ms,
        )
        .unwrap();

    let precheck = store.check_queue_capacity(QueueKind::Files, seven_gb);
    assert!(
        matches!(
            precheck,
            Err(Error::QueueFull(QueueFullError {
                kind: QueueFullKind::BytesLimit,
                requested,
                used,
                limit,
            })) if requested == seven_gb && used == four_gb && limit == MAX_QUEUE_ACTIVE_BYTES
        ),
        "expected structured BytesLimit from check_queue_capacity, got {precheck:?}"
    );

    let diag_dir = tempfile::tempdir().unwrap();
    let days = crate::diag::health::days(diag_dir.path());
    let queue_full_count: u32 =
        days.iter().filter_map(|d| d.counts.get("files").and_then(|c| c.get("queue_full"))).copied().sum();
    assert!(queue_full_count >= 1, "queue_full refusal must be counted in health diagnostics");

    // 3. Oversized clipboard image returns structured ClipboardImageTooLarge.
    let oversized = vec![0u8; MAX_QUEUE_CLIPBOARD_IMAGE_BYTES + 1];
    let clip_err = store.enqueue_send_item(
        "clip-big",
        &peer,
        &QueuePayload::ClipboardImage {
            mime: "image/png".into(),
            width: 10,
            height: 10,
            skip_history: false,
            no_history: false,
            asked: false,
        },
        Some(&oversized),
        now_ms + 1,
    );
    assert!(
        matches!(
            clip_err,
            Err(Error::QueueFull(QueueFullError {
                kind: QueueFullKind::ClipboardImageTooLarge,
                requested,
                used: 0,
                limit,
            })) if requested == (MAX_QUEUE_CLIPBOARD_IMAGE_BYTES + 1) as u64
                && limit == MAX_QUEUE_CLIPBOARD_IMAGE_BYTES as u64
        ),
        "expected ClipboardImageTooLarge, got {clip_err:?}"
    );
}

#[test]
fn offline_clipboard_expiry_reapplies_and_drops_expired_items() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x77; 32]);
    let payload = QueuePayload::Clipboard {
        text: "hello offline".into(),
        html: None,
        rtf: None,
        skip_history: false,
        no_history: false,
    };
    let t0 = 1_700_000_000_000i64;
    let hour = 3_600_000i64;

    // UntilSent (expires_at = 0) never expires and never wakes the expiry timer.
    store
        .enqueue_send_item_with_expiry(
            "clip-forever",
            &peer,
            &payload,
            None,
            t0,
            OfflineClipboardExpiry::UntilSent.expires_at(t0),
        )
        .unwrap();
    assert_eq!(
        store
            .next_queue_wake_ms(&[], &std::collections::HashSet::new(), &std::collections::HashSet::new())
            .unwrap(),
        None
    );
    assert_eq!(store.expire_stale_queue_items(t0 + 365 * 24 * hour).unwrap(), 0);
    assert_eq!(store.list_send_queue(Some(&peer)).unwrap().len(), 1);

    // Tightening to 1 hour when 2 hours have passed drops it immediately.
    let changed = store
        .apply_clipboard_queue_expiry(OfflineClipboardExpiry::ExpireAfterMs(hour), t0 + 2 * hour)
        .unwrap();
    assert_eq!(changed, 1);
    assert!(store.list_send_queue(Some(&peer)).unwrap().is_empty());

    // Enqueueing with 1 hour TTL keeps it before the deadline and drops it at/after.
    store
        .enqueue_send_item_with_expiry(
            "clip-1h",
            &peer,
            &payload,
            None,
            t0,
            OfflineClipboardExpiry::ExpireAfterMs(hour).expires_at(t0),
        )
        .unwrap();
    assert_eq!(store.expire_stale_queue_items(t0 + hour - 1).unwrap(), 0);
    assert_eq!(store.list_send_queue(Some(&peer)).unwrap().len(), 1);
    assert_eq!(store.expire_stale_queue_items(t0 + hour).unwrap(), 1);
    assert!(store.list_send_queue(Some(&peer)).unwrap().is_empty());

    // Never removes any waiting clipboard items immediately.
    store.enqueue_send_item("clip-never", &peer, &payload, None, t0).unwrap();
    assert_eq!(store.apply_clipboard_queue_expiry(OfflineClipboardExpiry::Never, t0).unwrap(), 1);
    assert!(store.list_send_queue(Some(&peer)).unwrap().is_empty());
}

#[test]
fn cancelled_transfers_persist_across_migration_prune_reassign_and_peer_removal() {
    // Migrate from v12 (just before `cancelled_transfers`) to current schema.
    let conn = Connection::open_in_memory().unwrap();
    conn.pragma_update(None, "foreign_keys", "ON").unwrap();
    for sql in &MIGRATIONS[..12] {
        conn.execute_batch(sql).unwrap();
    }
    conn.pragma_update(None, "user_version", 12).unwrap();
    let store = Store::init(conn).unwrap();

    let peer_a = DeviceId([0x81; 32]);
    let peer_b = DeviceId([0x82; 32]);
    let peer_a_new = DeviceId([0x83; 32]);
    store.upsert_peer(&peer_a, &info("Vivo T3"), 100).unwrap();
    store.upsert_peer(&peer_b, &info("Other Phone"), 100).unwrap();
    store.upsert_peer(&peer_a_new, &info("Vivo T3 Re-paired"), 200).unwrap();

    // Local cancel records notify_peer = true; peer cancel records notify_peer = false.
    store.record_cancelled_transfer(&peer_a, "tx-local", 1_000, true).unwrap();
    store.record_cancelled_transfer(&peer_a, "tx-peer", 1_001, false).unwrap();
    store.record_cancelled_transfer(&peer_b, "tx-peer", 1_002, true).unwrap();

    assert!(store.is_transfer_cancelled(&peer_a, "tx-local").unwrap());
    assert!(store.is_transfer_cancelled(&peer_a, "tx-peer").unwrap());
    assert!(!store.is_transfer_cancelled(&peer_b, "tx-local").unwrap(), "peer-isolated");
    assert_eq!(store.pending_cancel_notifications(&peer_a).unwrap(), vec!["tx-local".to_owned()]);
    assert_eq!(store.pending_cancel_notifications(&peer_b).unwrap(), vec!["tx-peer".to_owned()]);

    // Clearing pending notification keeps the transfer cancelled.
    assert!(store.clear_cancel_notification(&peer_a, "tx-local").unwrap());
    assert!(!store.clear_cancel_notification(&peer_a, "tx-local").unwrap());
    assert!(store.pending_cancel_notifications(&peer_a).unwrap().is_empty());
    assert!(store.is_transfer_cancelled(&peer_a, "tx-local").unwrap());

    // Reassigning a re-paired device moves its cancelled transfer records.
    store.record_cancelled_transfer(&peer_a, "tx-move", 2_000, true).unwrap();
    store.reassign_cancelled_transfers_peer(&peer_a, &peer_a_new).unwrap();
    assert!(!store.is_transfer_cancelled(&peer_a, "tx-move").unwrap());
    assert!(store.is_transfer_cancelled(&peer_a_new, "tx-move").unwrap());
    assert_eq!(store.pending_cancel_notifications(&peer_a_new).unwrap(), vec!["tx-move".to_owned()]);

    // Pruning drops only records strictly older than the cutoff.
    assert_eq!(store.prune_cancelled_transfers(1_500).unwrap(), 3);
    assert!(!store.is_transfer_cancelled(&peer_a_new, "tx-local").unwrap());
    assert!(store.is_transfer_cancelled(&peer_a_new, "tx-move").unwrap());

    // Unpairing clears that peer's cancelled transfer records.
    store.remove_peer_with_queue(&peer_a_new).unwrap();
    assert!(!store.is_transfer_cancelled(&peer_a_new, "tx-move").unwrap());
}

#[test]
fn remove_queue_item_for_peer_enforces_peer_isolation() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let peer_a = DeviceId([0x91; 32]);
    let peer_b = DeviceId([0x92; 32]);
    store.upsert_peer(&peer_a, &info("Phone A"), 100).unwrap();
    store.upsert_peer(&peer_b, &info("Phone B"), 100).unwrap();

    let stage_dir = dir.path().join("queue_staging").join("q-iso");
    std::fs::create_dir_all(&stage_dir).unwrap();
    let staged_file = stage_dir.join("0_movie.mkv");
    std::fs::write(&staged_file, b"video").unwrap();
    let payload = QueuePayload::Files {
        share_on_arrival: false,
        files: vec![QueuedFileSpec {
            path: staged_file.clone(),
            uri: None,
            name: "movie.mkv".into(),
            folder: None,
            size: 5,
            mtime_ms: 0,
            staged: true,
            resolved: false,
            blake3: Some("11".repeat(32)),
        }],
    };
    store.enqueue_send_item("q-iso", &peer_a, &payload, None, 1_760_000_000_000).unwrap();

    // A different peer cannot remove peer_a's queue item or staged copy.
    assert!(store.remove_queue_item_for_peer("q-iso", &peer_b).unwrap().is_none());
    assert!(store.has_queue_item("q-iso"));
    assert!(staged_file.exists());

    // The owning peer removes both the row and its staged copy.
    assert!(store.remove_queue_item_for_peer("q-iso", &peer_a).unwrap().is_some());
    assert!(!store.has_queue_item("q-iso"));
    assert!(!stage_dir.exists());
}

#[test]
fn enqueue_send_item_or_existing_deduplicates_active_file_sends_only() {
    let store = Store::in_memory().unwrap();
    let peer_a = DeviceId([0xA1; 32]);
    let peer_b = DeviceId([0xA2; 32]);
    store.upsert_peer(&peer_a, &info("PC A"), 100).unwrap();
    store.upsert_peer(&peer_b, &info("PC B"), 100).unwrap();
    let now_ms = 1_760_000_000_000i64;

    let uri_payload = |uri: &str, size: u64| QueuePayload::Files {
        share_on_arrival: false,
        files: vec![QueuedFileSpec {
            path: PathBuf::new(),
            uri: Some(uri.into()),
            name: "movie.mkv".into(),
            folder: None,
            size,
            mtime_ms: 10,
            staged: false,
            resolved: false,
            blake3: None,
        }],
    };
    let uri = "content://com.android.externalstorage.documents/document/primary%3AMovies%2Fmovie.mkv";

    let (first, inserted) = store
        .enqueue_send_item_or_existing("tx-1", &peer_a, &uri_payload(uri, 30_000), None, now_ms)
        .unwrap();
    assert!(inserted);
    assert_eq!(first.id, "tx-1");

    // Repeating the identical send while Waiting returns the existing transfer.
    let (dup_waiting, inserted) = store
        .enqueue_send_item_or_existing("tx-2", &peer_a, &uri_payload(uri, 30_000), None, now_ms + 1)
        .unwrap();
    assert!(!inserted);
    assert_eq!(dup_waiting.id, "tx-1");
    assert_eq!(store.list_send_queue(Some(&peer_a)).unwrap().len(), 1);

    // Repeating while Sending also returns the existing transfer.
    assert!(store.mark_queue_sending("tx-1").unwrap());
    let (dup_sending, inserted) = store
        .enqueue_send_item_or_existing("tx-3", &peer_a, &uri_payload(uri, 30_000), None, now_ms + 2)
        .unwrap();
    assert!(!inserted);
    assert_eq!(dup_sending.id, "tx-1");

    // Different peer or different size is NOT a duplicate.
    let (other_peer, inserted) = store
        .enqueue_send_item_or_existing("tx-4", &peer_b, &uri_payload(uri, 30_000), None, now_ms + 3)
        .unwrap();
    assert!(inserted);
    assert_eq!(other_peer.id, "tx-4");

    let (diff_size, inserted) = store
        .enqueue_send_item_or_existing("tx-5", &peer_a, &uri_payload(uri, 30_001), None, now_ms + 4)
        .unwrap();
    assert!(inserted);
    assert_eq!(diff_size.id, "tx-5");

    // The same file edited in place (same size, new mtime) is a new send.
    let mut edited = uri_payload(uri, 30_000);
    if let QueuePayload::Files { files, .. } = &mut edited {
        files[0].mtime_ms = 11;
    }
    let (edited_item, inserted) =
        store.enqueue_send_item_or_existing("tx-5b", &peer_a, &edited, None, now_ms + 4).unwrap();
    assert!(inserted);
    assert_eq!(edited_item.id, "tx-5b");

    // Once failed (or completed/cancelled), sending the same file starts a fresh transfer.
    assert!(store.mark_queue_failed("tx-1", &NotSent::Interrupted).unwrap());
    let (after_fail, inserted) = store
        .enqueue_send_item_or_existing("tx-6", &peer_a, &uri_payload(uri, 30_000), None, now_ms + 5)
        .unwrap();
    assert!(inserted);
    assert_eq!(after_fail.id, "tx-6");

    // Path-referenced desktop sends and hashed staged copies also deduplicate.
    let path_payload = QueuePayload::Files {
        share_on_arrival: false,
        files: vec![QueuedFileSpec {
            path: PathBuf::from("/tmp/big.mkv"),
            uri: None,
            name: "big.mkv".into(),
            folder: None,
            size: 1234,
            mtime_ms: 20,
            staged: false,
            resolved: false,
            blake3: None,
        }],
    };
    let (p1, ins1) =
        store.enqueue_send_item_or_existing("tx-p1", &peer_a, &path_payload, None, now_ms + 6).unwrap();
    let (p2, ins2) =
        store.enqueue_send_item_or_existing("tx-p2", &peer_a, &path_payload, None, now_ms + 7).unwrap();
    assert!(ins1 && !ins2 && p1.id == "tx-p1" && p2.id == "tx-p1");

    let staged_payload = |stage_id: &str| QueuePayload::Files {
        share_on_arrival: false,
        files: vec![QueuedFileSpec {
            path: PathBuf::from(format!("/tmp/stage/{stage_id}/0_clip.mkv")),
            uri: None,
            name: "clip.mkv".into(),
            folder: None,
            size: 999,
            mtime_ms: 30,
            staged: true,
            resolved: false,
            blake3: Some("ab".repeat(32)),
        }],
    };
    let (s1, ins_s1) = store
        .enqueue_send_item_or_existing("tx-s1", &peer_a, &staged_payload("tx-s1"), None, now_ms + 8)
        .unwrap();
    let (s2, ins_s2) = store
        .enqueue_send_item_or_existing("tx-s2", &peer_a, &staged_payload("tx-s2"), None, now_ms + 9)
        .unwrap();
    assert!(ins_s1 && !ins_s2 && s1.id == "tx-s1" && s2.id == "tx-s1");
}

#[test]
fn a_finished_transfer_is_remembered_for_its_own_sender_and_not_forever() {
    let store = Store::in_memory().unwrap();
    let (peer, other) = (DeviceId([0x91; 32]), DeviceId([0x92; 32]));
    let now = 1_750_000_000i64;
    store.record_finished_transfer(&peer, "tx", now).unwrap();
    assert!(store.is_transfer_finished(&peer, "tx").unwrap());
    assert!(!store.is_transfer_finished(&other, "tx").unwrap());
    // Still there when the sender's queue gives up on it, a week later.
    let week = 7 * 24 * 60 * 60;
    store.record_finished_transfer(&other, "later", now + week).unwrap();
    assert!(store.is_transfer_finished(&peer, "tx").unwrap());
    store.record_finished_transfer(&other, "much later", now + 2 * week).unwrap();
    assert!(!store.is_transfer_finished(&peer, "tx").unwrap());
}

#[test]
fn a_queued_item_that_cant_be_read_holds_up_nothing_and_can_be_removed() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x95; 32]);
    let link = |url: &str| QueuePayload::Link { url: url.into(), title: None };
    let mut now = 1_750_000_000_000i64;
    store.enqueue_send_item("newer", &peer, &link("https://a.example"), None, now).unwrap();
    store.enqueue_send_item("fine", &peer, &link("https://b.example"), None, now).unwrap();
    let stored = |id: &str| -> String {
        store
            .with(|c| c.query_row("SELECT payload_json FROM send_queue WHERE id = ?1", [id], |r| r.get(0)))
            .unwrap()
    };
    let write = |json: &str| {
        store
            .with(|c| c.execute("UPDATE send_queue SET payload_json = ?1 WHERE id = 'newer'", [json]))
            .unwrap()
    };
    let readable = stored("newer");
    write(r#"{"type":"from_a_newer_version"}"#);

    let lane = QueueLane::Messages;
    let head =
        |now| store.head_waiting_item_for_peer(&peer, lane, now, &std::collections::HashSet::new()).unwrap();
    let Some(QueueHead::Unreadable { id, attempts: 0 }) = head(now) else { panic!("it's first") };
    assert_eq!(id, "newer");
    store.put_off_unreadable(&id, 0, now).unwrap();
    // The one behind it goes on, and with that gone the lane rests until it's due.
    assert!(matches!(head(now), Some(QueueHead::Item(row)) if row.0.id == "fine"));
    store.complete_queue_item("fine").unwrap();
    assert!(head(now).is_none());
    assert!(store.lanes_with_waiting_items(now, &std::collections::HashSet::new()).unwrap().is_empty());
    assert_eq!(
        store
            .next_queue_wake_ms(&[peer], &std::collections::HashSet::new(), &std::collections::HashSet::new())
            .unwrap(),
        Some(now + 60_000)
    );
    // A connection that comes and goes doesn't use up its tries.
    store.clear_send_queue_retry_delays(&peer).unwrap();
    assert!(head(now).is_none());

    // The key store was only locked: it's sent, with all its tries left.
    now += 60_000;
    write(&readable);
    assert!(matches!(head(now), Some(QueueHead::Item(row)) if row.0.id == "newer" && row.0.attempts == 0));

    // Never again: it fails in the end, listed so it can be removed.
    write("not json");
    let mut tries = 0;
    while let Some(QueueHead::Unreadable { id, attempts }) = head(now) {
        store.put_off_unreadable(&id, attempts, now).unwrap();
        now += 60 * 60_000;
        tries += 1;
        assert!(tries < 20, "it's given up at some point");
    }
    let listed = store.list_send_queue(Some(&peer)).unwrap();
    assert_eq!(listed.len(), 1);
    assert!(matches!(listed[0].status, QueueStatus::Failed { .. }));
    store.remove_queue_item("newer").unwrap();
    assert!(store.list_send_queue(Some(&peer)).unwrap().is_empty());
}

#[test]
fn a_file_is_taken_out_of_a_send_only_before_it_begins() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let peer = DeviceId([0x58; 32]);
    store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
    let stage = dir.path().join("queue_staging").join("q");
    std::fs::create_dir_all(&stage).unwrap();
    let staged = |name: &str| {
        let path = stage.join(name);
        std::fs::write(&path, name).unwrap();
        QueuedFileSpec {
            path,
            uri: None,
            name: name.into(),
            folder: None,
            size: name.len() as u64,
            mtime_ms: 1,
            staged: true,
            resolved: false,
            blake3: None,
        }
    };
    let payload = QueuePayload::Files {
        share_on_arrival: false,
        files: vec![staged("a.txt"), staged("bb.txt"), staged("ccc.txt")],
    };
    let queued = store.enqueue_send_item("q", &peer, &payload, None, 1_000).unwrap();
    assert!(!queued.started);

    assert_eq!(store.drop_queued_file("q", 0, "bb.txt").unwrap(), DroppedFile::TooLate, "not there");
    assert_eq!(store.drop_queued_file("q", 9, "a.txt").unwrap(), DroppedFile::TooLate);
    assert_eq!(store.drop_queued_file("nope", 0, "a.txt").unwrap(), DroppedFile::TooLate);
    assert_eq!(store.drop_queued_file("q", 0, "a.txt").unwrap(), DroppedFile::Dropped);
    assert!(!stage.join("a.txt").exists() && stage.join("bb.txt").exists());
    let (item, payload, ..) = store.get_queue_item("q").unwrap().unwrap();
    assert_eq!((item.files_total, item.bytes_total, item.title.as_str()), (2, 13, "bb.txt (+1 more)"));
    assert_eq!(payload.files_vec().len(), 2);

    // A worker that read it before doesn't send what it had then.
    assert!(!store.mark_files_sending("q", 3).unwrap());
    assert_eq!(store.get_queue_item("q").unwrap().unwrap().0.status, QueueStatus::Waiting);
    assert!(store.mark_files_sending("q", 2).unwrap());
    // The connection went: it waits again, but the other device knows the files by now.
    store.mark_queue_retry_or_wait("q", 0, 0, None).unwrap();
    let (item, ..) = store.get_queue_item("q").unwrap().unwrap();
    assert_eq!((item.status, item.started), (QueueStatus::Waiting, true));
    assert!(store.list_send_queue(None).unwrap()[0].started);
    assert_eq!(store.drop_queued_file("q", 0, "bb.txt").unwrap(), DroppedFile::TooLate);
}

#[test]
fn the_last_file_left_is_the_send_itself() {
    let store = Store::in_memory().unwrap();
    let peer = DeviceId([0x59; 32]);
    store.upsert_peer(&peer, &info("Pixel 9"), 100).unwrap();
    let file = QueuedFileSpec {
        path: PathBuf::from("a.txt"),
        uri: None,
        name: "a.txt".into(),
        folder: None,
        size: 1,
        mtime_ms: 1,
        staged: false,
        resolved: false,
        blake3: None,
    };
    let payload = QueuePayload::Files { share_on_arrival: false, files: vec![file] };
    store.enqueue_send_item("q", &peer, &payload, None, 1_000).unwrap();
    assert_eq!(store.drop_queued_file("q", 0, "a.txt").unwrap(), DroppedFile::Last);
    assert!(store.has_queue_item("q"), "cancelling it is the caller's");
    let clip = QueuePayload::CameraRequest { request_id: "r".into(), mode: CameraCaptureMode::Photo };
    store.enqueue_send_item("c", &peer, &clip, None, 1_000).unwrap();
    assert_eq!(store.drop_queued_file("c", 0, "a.txt").unwrap(), DroppedFile::TooLate);
}
