// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn queueing_files_reads_paths_and_stages_open_files_in_one_go() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let on_disk = dir.path().join("report.pdf");
    std::fs::write(&on_disk, b"twelve bytes").unwrap();
    let shared_item = dir.path().join("shared");
    let mut handle = std::fs::File::options()
        .create(true)
        .truncate(true)
        .read(true)
        .write(true)
        .open(&shared_item)
        .unwrap();
    handle.write_all(b"from a content uri").unwrap();
    let stage = dir.path().join("stage");
    let files = vec![
        OutgoingFile { name: "report.pdf".into(), folder: None, source: FileSource::Path(on_disk.clone()) },
        OutgoingFile {
            name: "photo.jpg".into(),
            folder: Some("Trip".into()),
            source: FileSource::File(handle),
        },
    ];

    let (specs, entries, _) = prepare_outgoing(files, &stage, &crate::NoopPlatform, None, false).unwrap();

    assert_eq!(specs.len(), 2);
    assert_eq!((specs[0].path.as_path(), specs[0].size, specs[0].staged), (on_disk.as_path(), 12, false));
    assert!(specs[0].blake3.is_none());
    // The open file was copied (from the start, though it was written to the end) and hashed.
    assert!(specs[1].staged);
    assert!(specs[1].path.starts_with(&stage));
    assert_eq!(std::fs::read(&specs[1].path).unwrap(), b"from a content uri");
    let digest = blake3::hash(b"from a content uri").to_hex().to_string();
    assert_eq!(specs[1].blake3.as_deref(), Some(digest.as_str()));
    assert_eq!(specs[1].folder.as_deref(), Some("Trip"));
    let names: Vec<(&str, u64)> = entries.iter().map(|e| (e.name.as_str(), e.size)).collect();
    assert_eq!(names, [("report.pdf", 12), ("photo.jpg", 18)]);
}

#[test]
fn queueing_a_missing_file_fails_and_leaves_what_was_staged_for_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let shared_item = dir.path().join("shared");
    std::fs::write(&shared_item, b"x").unwrap();
    let stage = dir.path().join("stage");
    let files = vec![
        OutgoingFile {
            name: "a".into(),
            folder: None,
            source: FileSource::File(std::fs::File::open(&shared_item).unwrap()),
        },
        OutgoingFile { name: "b".into(), folder: None, source: FileSource::Path(dir.path().join("gone")) },
    ];
    let err = prepare_outgoing(files, &stage, &crate::NoopPlatform, None, false).unwrap_err();
    assert!(matches!(err, Error::Io(ref e) if e.kind() == std::io::ErrorKind::NotFound));
    assert!(stage.exists(), "the caller removes the staging folder");
}

#[test]
fn prepare_outgoing_queues_uri_by_reference_and_enforces_copy_budget() {
    struct MapPlatform(std::collections::HashMap<String, PathBuf>);
    impl crate::Platform for MapPlatform {
        fn open_uri(&self, uri: &str) -> std::result::Result<std::fs::File, String> {
            let p = self.0.get(uri).ok_or_else(|| "missing".to_owned())?;
            std::fs::File::open(p).map_err(|e| e.to_string())
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("clip.mp4");
    std::fs::write(&video, b"0123456789abcdef").unwrap();
    let uri = "content://com.android.providers.media.documents/document/video%3A42".to_owned();
    let mut map = std::collections::HashMap::new();
    map.insert(uri.clone(), video.clone());
    let platform = Arc::new(MapPlatform(map));

    let stage = dir.path().join("stage");
    let files =
        vec![OutgoingFile { name: "clip.mp4".into(), folder: None, source: FileSource::Uri(uri.clone()) }];
    // Even with a 0-byte staging budget, a by-reference URI queues without copying.
    let (specs, entries, _) = prepare_outgoing(files, &stage, platform.as_ref(), Some(0), false).unwrap();
    assert_eq!(specs.len(), 1);
    assert!(!specs[0].staged);
    assert_eq!(specs[0].uri.as_deref(), Some(uri.as_str()));
    assert_eq!(specs[0].size, 16);
    assert!(!stage.exists(), "by-reference URI must not create queue_staging files");
    assert_eq!(entries[0].size, 16);

    // Integrity verification, hashing, and resumed `read_ahead` all read via `open_uri`.
    assert!(specs[0].verify_integrity_with(platform.as_ref()).is_ok());
    let hashed = hash_queued(&specs, platform.as_ref()).unwrap();
    assert_eq!(hashed[0], (16, blake3::hash(b"0123456789abcdef").to_hex().to_string()));

    let plan = vec![(ReadSource::Uri(uri.clone(), platform.clone()), 6, 10)];
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    read_ahead(plan, &tx);
    drop(tx);
    let mut resumed = Vec::new();
    while let Some(block) = rx.blocking_recv() {
        resumed.extend_from_slice(&block.unwrap());
    }
    assert_eq!(resumed, b"6789abcdef");

    // An ephemeral FileSource::File exceeding the remaining staging budget fails with QueueFull.
    let copy_src = dir.path().join("share.bin");
    std::fs::write(&copy_src, vec![9u8; 64]).unwrap();
    let copy_files = vec![OutgoingFile {
        name: "share.bin".into(),
        folder: None,
        source: FileSource::File(std::fs::File::open(&copy_src).unwrap()),
    }];
    let err = prepare_outgoing(copy_files, &stage, platform.as_ref(), Some(32), false).unwrap_err();
    match err {
        Error::QueueFull(q) => {
            assert_eq!(q.kind, crate::QueueFullKind::BytesLimit);
            assert_eq!(q.limit, crate::MAX_QUEUE_ACTIVE_BYTES);
            assert!(q.requested > 32);
        }
        other => panic!("expected QueueFull(BytesLimit), got {other:?}"),
    }
}

#[tokio::test]
async fn wait_for_network_path_waits_on_bluetooth_until_network_returns() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    let on_bt = Arc::new(AtomicBool::new(true));
    let polls = Arc::new(AtomicUsize::new(0));
    let session_cancel = CancellationToken::new();
    let shutdown = CancellationToken::new();
    let notify = tokio::sync::Notify::new();

    let on_bt_bg = on_bt.clone();
    let migrator = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(35)).await;
        on_bt_bg.store(false, Ordering::SeqCst);
    });

    let outcome = wait_for_network_path(
        || {
            polls.fetch_add(1, Ordering::SeqCst);
            Some((on_bt.load(Ordering::SeqCst), session_cancel.clone()))
        },
        BluetoothWaitConfig { poll_every: Duration::from_millis(10), expires_at_ms: 0 },
        None,
        &shutdown,
        &notify,
        None,
        || None,
    )
    .await;
    migrator.await.unwrap();
    assert_eq!(outcome, BluetoothWait::NetworkReady);
    assert!(polls.load(Ordering::SeqCst) >= 2, "must poll across Bluetooth wait until migration");
}

#[tokio::test]
async fn wait_for_network_path_exits_on_cancel_disconnect_pause_expiry_and_shutdown() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let shutdown = CancellationToken::new();
    let notify = Arc::new(tokio::sync::Notify::new());
    let slow = BluetoothWaitConfig { poll_every: Duration::from_secs(60), expires_at_ms: 0 };

    // Immediate ready when already off Bluetooth without invoking stop_early
    // (preserves normal Wi-Fi cancel-cleanup path).
    let ready = wait_for_network_path(
        || Some((false, CancellationToken::new())),
        slow,
        None,
        &shutdown,
        &notify,
        None,
        || Some(BluetoothWait::Cancelled),
    )
    .await;
    assert_eq!(ready, BluetoothWait::NetworkReady);

    // Wakes immediately on session disconnect.
    let connected = Arc::new(AtomicBool::new(true));
    let session_cancel = CancellationToken::new();
    let connected_bg = connected.clone();
    let sc_bg = session_cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(10)).await;
        connected_bg.store(false, Ordering::SeqCst);
        sc_bg.cancel();
    });
    let disconnected = wait_for_network_path(
        || connected.load(Ordering::SeqCst).then(|| (true, session_cancel.clone())),
        slow,
        None,
        &shutdown,
        &notify,
        None,
        || None,
    )
    .await;
    assert_eq!(disconnected, BluetoothWait::Disconnected);

    // Wakes immediately on cancel token while waiting on Bluetooth.
    let cancel_mid = CancellationToken::new();
    let cancel_bg = cancel_mid.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(10)).await;
        cancel_bg.cancel();
    });
    let token_cancelled_res = wait_for_network_path(
        || Some((true, CancellationToken::new())),
        slow,
        Some(&cancel_mid),
        &shutdown,
        &notify,
        None,
        || None,
    )
    .await;
    assert_eq!(token_cancelled_res, BluetoothWait::Cancelled);

    // Wakes immediately on queue notification when item is cancelled externally.
    let cancelled_flag = Arc::new(AtomicBool::new(false));
    let flag_bg = cancelled_flag.clone();
    let notify_bg = notify.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(10)).await;
        flag_bg.store(true, Ordering::SeqCst);
        notify_bg.notify_waiters();
    });
    let cancelled = wait_for_network_path(
        || Some((true, CancellationToken::new())),
        slow,
        None,
        &shutdown,
        &notify,
        None,
        || cancelled_flag.load(Ordering::SeqCst).then_some(BluetoothWait::Cancelled),
    )
    .await;
    assert_eq!(cancelled, BluetoothWait::Cancelled);

    // Wakes immediately with `Changed` when one file of a waiting multi-file
    // send is cancelled and `queue_notify` fires.
    let changed_flag = Arc::new(AtomicBool::new(false));
    let changed_bg = changed_flag.clone();
    let notify_bg = notify.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(10)).await;
        changed_bg.store(true, Ordering::SeqCst);
        notify_bg.notify_waiters();
    });
    let changed = wait_for_network_path(
        || Some((true, CancellationToken::new())),
        slow,
        None,
        &shutdown,
        &notify,
        None,
        || changed_flag.load(Ordering::SeqCst).then_some(BluetoothWait::Changed),
    )
    .await;
    assert_eq!(changed, BluetoothWait::Changed);

    // Wakes immediately on pause watch change. A dropped pause sender is not a
    // cancel: the wait stops watching it and keeps going without spinning.
    let (pause_tx, mut pause_rx) = tokio::sync::watch::channel(false);
    let cancel = CancellationToken::new();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(10)).await;
        let _ = pause_tx.send(true);
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(pause_tx);
    });
    let paused = wait_for_network_path(
        || Some((true, CancellationToken::new())),
        slow,
        Some(&cancel),
        &shutdown,
        &notify,
        Some(&mut pause_rx),
        || None,
    )
    .await;
    assert_eq!(paused, BluetoothWait::Paused);
    let polls = std::sync::atomic::AtomicUsize::new(0);
    let after_drop =
        BluetoothWaitConfig { poll_every: Duration::from_secs(60), expires_at_ms: crate::now_unix_ms() + 80 };
    let dropped_pause = wait_for_network_path(
        || {
            polls.fetch_add(1, Ordering::SeqCst);
            Some((true, CancellationToken::new()))
        },
        after_drop,
        Some(&cancel),
        &shutdown,
        &notify,
        Some(&mut pause_rx),
        || None,
    )
    .await;
    assert_eq!(dropped_pause, BluetoothWait::Expired);
    assert!(!cancel.is_cancelled());
    assert!(polls.load(Ordering::SeqCst) < 10, "a closed pause channel must not wake the wait over and over");

    // Expires promptly at `expires_at_ms` even when `poll_every` is much longer.
    let soon_expiry =
        BluetoothWaitConfig { poll_every: Duration::from_secs(60), expires_at_ms: crate::now_unix_ms() + 25 };
    let expired = wait_for_network_path(
        || Some((true, CancellationToken::new())),
        soon_expiry,
        None,
        &shutdown,
        &notify,
        None,
        || None,
    )
    .await;
    assert_eq!(expired, BluetoothWait::Expired);

    // Shutdown wins over a pending pause change.
    let (prio_tx, mut prio_rx) = tokio::sync::watch::channel(false);
    let _ = prio_tx.send(true);
    shutdown.cancel();
    let stopped = wait_for_network_path(
        || Some((true, CancellationToken::new())),
        slow,
        None,
        &shutdown,
        &notify,
        Some(&mut prio_rx),
        || None,
    )
    .await;
    assert_eq!(stopped, BluetoothWait::Shutdown);
}

#[tokio::test(start_paused = true)]
async fn wait_without_copy_copies_again_only_when_the_link_drops_and_gives_up_offline() {
    use std::sync::atomic::{AtomicBool, Ordering};

    async fn settle() {
        for _ in 0..4 {
            tokio::task::yield_now().await;
        }
    }

    let connected = Arc::new(AtomicBool::new(true));
    let open = Arc::new(AtomicBool::new(true));
    let cancel = CancellationToken::new();
    let shutdown = CancellationToken::new();
    let notify = Arc::new(tokio::sync::Notify::new());
    let (send_tx, mut send_rx) = tokio::sync::watch::channel(false);

    let wait_for = Duration::from_secs(60);
    let poll_every = Duration::from_secs(15);

    let connected_task = connected.clone();
    let open_task = open.clone();
    let cancel_task = cancel.clone();
    let shutdown_task = shutdown.clone();
    let notify_task = notify.clone();
    let mut handle = tokio::spawn(async move {
        wait_without_copy_with(
            || connected_task.load(Ordering::SeqCst),
            || open_task.load(Ordering::SeqCst),
            &cancel_task,
            &shutdown_task,
            &notify_task,
            &mut send_rx,
            poll_every,
            wait_for,
        )
        .await
    });
    settle().await;

    // While connected, staying queued well past `wait_for` must NOT return to
    // re-attempt the failed copy.
    tokio::time::advance(Duration::from_secs(180)).await;
    settle().await;
    assert!(!handle.is_finished(), "must stay parked while connected instead of looping every 60s");

    // Once the link drops, it's worth one more copy: space may be free by now.
    connected.store(false, Ordering::SeqCst);
    notify.notify_waiters();
    settle().await;
    let outcome = tokio::time::timeout(Duration::from_secs(1), &mut handle).await.unwrap().unwrap();
    assert_eq!(outcome, WaitWithoutCopy::LinkDropped);
    drop(send_tx);

    // That failed too. Offline from the start now, other changes in the queue don't put off
    // the end of the wait.
    let (send_tx, mut send_rx) = tokio::sync::watch::channel(false);
    let connected_task = connected.clone();
    let open_task = open.clone();
    let cancel_task = cancel.clone();
    let shutdown_task = shutdown.clone();
    let notify_task = notify.clone();
    let mut handle = tokio::spawn(async move {
        wait_without_copy_with(
            || connected_task.load(Ordering::SeqCst),
            || open_task.load(Ordering::SeqCst),
            &cancel_task,
            &shutdown_task,
            &notify_task,
            &mut send_rx,
            poll_every,
            wait_for,
        )
        .await
    });
    settle().await;
    tokio::time::advance(Duration::from_secs(30)).await;
    notify.notify_waiters();
    settle().await;
    assert!(!handle.is_finished(), "must still give the link a full wait_for to return");

    tokio::time::advance(Duration::from_secs(31)).await;
    let outcome = tokio::time::timeout(Duration::from_secs(1), &mut handle)
        .await
        .expect("must fail promptly once offline for wait_for")
        .unwrap();
    assert_eq!(outcome, WaitWithoutCopy::Fail);
    drop(send_tx);

    // Reconnecting during the offline window cancels the failure timer, and
    // starting to send wakes immediately with `Sent`.
    connected.store(false, Ordering::SeqCst);
    let (send_tx, mut send_rx) = tokio::sync::watch::channel(false);
    let connected_task = connected.clone();
    let open_task = open.clone();
    let cancel_task = cancel.clone();
    let shutdown_task = shutdown.clone();
    let notify_task = notify.clone();
    let mut handle = tokio::spawn(async move {
        wait_without_copy_with(
            || connected_task.load(Ordering::SeqCst),
            || open_task.load(Ordering::SeqCst),
            &cancel_task,
            &shutdown_task,
            &notify_task,
            &mut send_rx,
            poll_every,
            wait_for,
        )
        .await
    });
    settle().await;
    tokio::time::advance(Duration::from_secs(30)).await;
    settle().await;
    assert!(!handle.is_finished(), "must wait wait_for while offline");
    connected.store(true, Ordering::SeqCst);
    notify.notify_waiters();
    settle().await;
    tokio::time::advance(Duration::from_secs(90)).await;
    settle().await;
    assert!(!handle.is_finished(), "reconnecting must disarm the offline timeout");
    let _ = send_tx.send(true);
    let outcome = tokio::time::timeout(Duration::from_secs(1), &mut handle).await.unwrap().unwrap();
    assert_eq!(outcome, WaitWithoutCopy::Sent);

    // Cancelling during the offline wait exits immediately with `Stop`.
    connected.store(false, Ordering::SeqCst);
    let (_send_tx, mut send_rx) = tokio::sync::watch::channel(false);
    let cancel_now = CancellationToken::new();
    let cancel_bg = cancel_now.clone();
    let outcome = {
        let fut = wait_without_copy_with(
            || false,
            || true,
            &cancel_now,
            &shutdown,
            &notify,
            &mut send_rx,
            poll_every,
            wait_for,
        );
        cancel_bg.cancel();
        fut.await
    };
    assert_eq!(outcome, WaitWithoutCopy::Stop);
}
