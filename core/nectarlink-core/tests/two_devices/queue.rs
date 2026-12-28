// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn queue_survives_node_restart_and_delivers_on_reconnect() {
    use nectarlink_core::QueueStatus;

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &["clip.write"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let phone_dir = phone.dir;
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let src = tempfile::tempdir().unwrap();
    let file_id = pc
        .node
        .send_files(phone_id, vec![outgoing(src.path(), "persisted.txt", b"survives-node-restart")])
        .await
        .unwrap();
    pc.node.send_clipboard(phone_id, "persisted-clip".into()).await.unwrap();
    assert_eq!(pc.node.send_queue(Some(phone_id)).unwrap().len(), 2);

    let pc_dir = pc.dir;
    pc.node.shutdown().await;

    let pc = start_in(pc_dir, "Desktop", DeviceKind::Desktop).await;
    let recovered = pc.node.send_queue(Some(phone_id)).unwrap();
    assert_eq!(recovered.len(), 2);
    assert!(recovered.iter().all(|i| i.status == QueueStatus::Waiting));

    let mut phone = start_in(phone_dir, "Pixel", DeviceKind::Phone).await;
    phone
        .node
        .update_power(PowerLevel::NotApplicable, vec!["media.control".into(), "clip.write".into()])
        .await;
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    phone.node.add_known_addrs(pc.node.device_id(), &pc.node.direct_addrs().await);

    let received = wait_transfer(&mut phone, &file_id, "persisted file delivered", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), b"survives-node-restart");

    let deadline = tokio::time::Instant::now() + WAIT;
    while (phone.platform.clipboard.lock().unwrap().is_empty()
        || !pc.node.send_queue(Some(phone_id)).unwrap().is_empty())
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(*phone.platform.clipboard.lock().unwrap(), ["persisted-clip"]);
    assert!(pc.node.send_queue(None).unwrap().is_empty());

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queued_file_goes_as_it_is_now_and_a_deleted_one_fails_cleanly() {
    use nectarlink_core::QueueStatus;

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let phone_dir = phone.dir;
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let src = tempfile::tempdir().unwrap();
    let missing_path = src.path().join("missing.txt");
    let modified_path = src.path().join("modified.txt");
    let valid_path = src.path().join("valid.txt");
    std::fs::write(&missing_path, b"will-be-deleted").unwrap();
    std::fs::write(&modified_path, b"original-bytes").unwrap();
    std::fs::write(&valid_path, b"good-bytes").unwrap();

    let missing_id = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "missing.txt".into(),
                folder: None,
                source: FileSource::Path(missing_path.clone()),
            }],
        )
        .await
        .unwrap();
    let modified_id = pc
        .node
        .send_files(
            phone_id,
            vec![
                outgoing(src.path(), "beside it.txt", b"unchanged"),
                OutgoingFile {
                    name: "modified.txt".into(),
                    folder: None,
                    source: FileSource::Path(modified_path.clone()),
                },
            ],
        )
        .await
        .unwrap();
    let valid_id = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "valid.txt".into(),
                folder: None,
                source: FileSource::Path(valid_path),
            }],
        )
        .await
        .unwrap();

    // Mutate/remove the first two source files while queued.
    std::fs::remove_file(&missing_path).unwrap();
    std::fs::write(&modified_path, b"modified-after-queuing-different-length").unwrap();

    let mut phone = start_in(phone_dir, "Pixel", DeviceKind::Phone).await;
    let received = wait_transfer(&mut phone, &modified_id, "the changed file and its neighbour", saved).await;
    let texts: Vec<Vec<u8>> = received.iter().map(|path| std::fs::read(path).unwrap()).collect();
    assert_eq!(texts, [b"unchanged".to_vec(), b"modified-after-queuing-different-length".to_vec()]);
    let received =
        wait_transfer(&mut phone, &valid_id, "valid file still delivered past failed items", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), b"good-bytes");

    eventually("one item queued", || pc.node.send_queue(Some(phone_id)).unwrap().len() == 1).await;

    let queue = pc.node.send_queue(Some(phone_id)).unwrap();
    let missing_item = queue.iter().find(|i| i.id == missing_id).unwrap();
    assert!(matches!(
        &missing_item.status,
        QueueStatus::Failed { error } if error.contains("File was deleted before sending: missing.txt")
    ));

    // Clearing finished items removes the failed entry.
    assert_eq!(pc.node.clear_finished_queue_items(Some(phone_id)).unwrap(), 1);
    assert!(pc.node.send_queue(Some(phone_id)).unwrap().is_empty());

    // Also verify retry_queue_item when a toggle caused a failure while queued:
    let phone_dir2 = phone.dir;
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline 2", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let retry_id = pc
        .node
        .send_files(phone_id, vec![outgoing(src.path(), "retry.txt", b"retry-success")])
        .await
        .unwrap();
    pc.node.set_device_toggle(phone_id, "files", false).unwrap();

    let mut phone = start_in(phone_dir2, "Pixel", DeviceKind::Phone).await;
    wait_online(&mut pc, phone_id).await;

    let deadline = tokio::time::Instant::now() + WAIT;
    while !pc
        .node
        .send_queue(Some(phone_id))
        .unwrap()
        .iter()
        .any(|i| i.id == retry_id && matches!(i.status, QueueStatus::Failed { .. }))
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    pc.node.set_device_toggle(phone_id, "files", true).unwrap();
    assert!(pc.node.retry_queue_item(&retry_id).unwrap());

    let retried_paths = wait_transfer(&mut phone, &retry_id, "retried file delivered", saved).await;
    assert_eq!(std::fs::read(&retried_paths[0]).unwrap(), b"retry-success");

    eventually("the queue drained", || pc.node.send_queue(Some(phone_id)).unwrap().is_empty()).await;
    assert!(pc.node.send_queue(Some(phone_id)).unwrap().is_empty());

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn queue_cancel_waiting_and_mid_transfer_cleans_up_and_unpair_drops_queue() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let src = tempfile::tempdir().unwrap();
    let fd_src_path = src.path().join("fd_source.bin");
    std::fs::write(&fd_src_path, b"staged-descriptor-bytes").unwrap();
    let fd_handle = std::fs::File::open(&fd_src_path).unwrap();

    let staged_id = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "staged.bin".into(),
                folder: None,
                source: FileSource::File(fd_handle),
            }],
        )
        .await
        .unwrap();

    let staging_dir = pc.dir.path().join("queue_staging").join(&staged_id);
    assert!(staging_dir.exists(), "FileSource::File must be staged in queue_staging/<id>");

    assert!(pc.node.cancel_queue_item(&staged_id).unwrap());
    assert!(pc.node.send_queue(Some(phone_id)).unwrap().is_empty());
    assert!(!staging_dir.exists(), "cancelling a queued item must delete its staged files");

    // Enqueue 2 items (one staged file + one clipboard clip) and unpair: both are dropped and
    // QueueDroppedOnUnpair is emitted with dropped_count == 2.
    let fd_handle2 = std::fs::File::open(&fd_src_path).unwrap();
    let staged_id2 = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "staged2.bin".into(),
                folder: None,
                source: FileSource::File(fd_handle2),
            }],
        )
        .await
        .unwrap();
    pc.node.send_clipboard(phone_id, "dropped-on-unpair".into()).await.unwrap();
    let staging_dir2 = pc.dir.path().join("queue_staging").join(&staged_id2);
    assert!(staging_dir2.exists());
    assert_eq!(pc.node.send_queue(Some(phone_id)).unwrap().len(), 2);

    pc.node.unpair(phone_id).await.unwrap();
    let dropped_count = wait_for(&mut pc, "QueueDroppedOnUnpair event", |e| match e {
        NodeEvent::QueueDroppedOnUnpair { peer, dropped_count, .. } if *peer == phone_id => {
            Some(*dropped_count)
        }
        _ => None,
    })
    .await;
    assert_eq!(dropped_count, 2);
    assert!(pc.node.send_queue(None).unwrap().is_empty());
    assert!(!staging_dir2.exists(), "unpairing must clean up staged files for dropped queue items");

    pc.node.shutdown().await;
}

/// Whether the database files hold `needle`, as someone reading the disk would see them.
fn database_contains(dir: &std::path::Path, needle: &[u8]) -> bool {
    ["nectarlink.db", "nectarlink.db-wal"].iter().any(|name| {
        std::fs::read(dir.join(name)).is_ok_and(|bytes| bytes.windows(needle.len()).any(|w| w == needle))
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn clearing_removes_queued_clips_and_links_but_not_files() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &["clip.write", "link.open"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    let src = tempfile::tempdir().unwrap();
    let path = src.path().join("keep.txt");
    std::fs::write(&path, b"keep").unwrap();
    pc.node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "keep.txt".into(),
                folder: None,
                source: FileSource::File(std::fs::File::open(&path).unwrap()),
            }],
        )
        .await
        .unwrap();
    pc.node.send_clipboard(phone_id, "a-copied-secret".into()).await.unwrap();
    pc.node.open_link(phone_id, "https://example.com/a-link".into()).await.unwrap();
    assert_eq!(pc.node.send_queue(Some(phone_id)).unwrap().len(), 3);

    // Clearing the clipboard history takes the clip, not the link or the file.
    pc.node.clear_clipboard_history().unwrap();
    let kinds: Vec<_> = pc.node.send_queue(Some(phone_id)).unwrap().iter().map(|i| i.title.clone()).collect();
    assert_eq!(kinds.len(), 2, "{kinds:?}");
    assert!(!kinds.iter().any(|t| t.contains("a-copied-secret")));

    // Clearing everything takes the link too; the file the user chose to send stays.
    pc.node.clear_all_local_data().unwrap();
    let left = pc.node.send_queue(Some(phone_id)).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].title, "keep.txt");
    pc.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn queue_offline_no_busy_loop_timeline_only_on_delivery_and_clear_history_preserves_queue() {
    use nectarlink_core::{QueueKind, QueueStatus, TimelineKind, TimelineQuery};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &["clip.write", "link.open"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    let phone_dir = phone.dir;
    phone.node.shutdown().await;
    wait_for(&mut pc, "phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    // A clip kept out of history on both devices doesn't wait in the queue either.
    assert!(
        pc.node
            .send_clipboard_rich_with_options(phone_id, "live".into(), None, None, false, true)
            .await
            .is_err()
    );
    assert!(
        pc.node
            .send_clipboard_image_with_options(phone_id, "image/png".into(), vec![1], false, true)
            .await
            .is_err()
    );
    assert!(pc.node.send_queue(Some(phone_id)).unwrap().is_empty());

    // Enqueue a staged file, a clipboard item, and a link while phone is offline.
    let src = tempfile::tempdir().unwrap();
    let fd_src_path = src.path().join("staged_deliver.txt");
    std::fs::write(&fd_src_path, b"staged-for-delivery").unwrap();
    let fd_handle = std::fs::File::open(&fd_src_path).unwrap();
    let file_id = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "staged_deliver.txt".into(),
                folder: None,
                source: FileSource::File(fd_handle),
            }],
        )
        .await
        .unwrap();
    let staging_dir = pc.dir.path().join("queue_staging").join(&file_id);
    assert!(staging_dir.exists());

    // Clearing local history and caches leaves a file waiting to send, and its staged copy.
    pc.node.clear_all_local_data().unwrap();
    assert_eq!(pc.node.send_queue(Some(phone_id)).unwrap().len(), 1);
    assert!(staging_dir.exists(), "clear_all_local_data must not delete queue_staging");

    pc.node.send_clipboard(phone_id, "replaced-clip-text".into()).await.unwrap();
    pc.node.open_link(phone_id, "https://example.com/offline-link".into()).await.unwrap();
    pc.node.send_clipboard(phone_id, "offline-clip-text".into()).await.unwrap();

    // In the order they were sent, and a newer clip takes the place of one still waiting.
    let queued = pc.node.send_queue(Some(phone_id)).unwrap();
    assert_eq!(
        queued.iter().map(|i| i.kind).collect::<Vec<_>>(),
        [QueueKind::Files, QueueKind::Link, QueueKind::Clipboard]
    );
    assert!(queued.iter().all(|i| i.status == QueueStatus::Waiting));
    assert_eq!((queued[0].id.as_str(), queued[2].title.as_str()), (file_id.as_str(), "offline-clip-text"));
    assert!(queued.is_sorted_by_key(|i| i.seq));

    // 1. Timeline must NOT record any Sent/Opened entries while items are still waiting in the queue.
    let tl_before = pc
        .node
        .timeline_page(&TimelineQuery { device: Some(phone_id), limit: 50, ..Default::default() })
        .unwrap();
    assert_eq!(
        tl_before.total, 0,
        "timeline must not record queued items before they are actually delivered"
    );

    // 2. Setting a past next_retry_ms on a waiting item for an offline peer must NOT cause a 50ms busy loop.
    assert!(pc.node.debug_set_queue_retry_ms(&file_id, 1, 1_000).unwrap());
    // A measuring window: how often the coordinator wakes while the peer is away.
    tokio::time::sleep(Duration::from_millis(60)).await;
    let ticks_start = pc.node.queue_coordinator_ticks();
    tokio::time::sleep(Duration::from_millis(450)).await;
    let ticks_elapsed = pc.node.queue_coordinator_ticks().saturating_sub(ticks_start);
    assert!(
        ticks_elapsed <= 1,
        "queue coordinator must stay idle while peer is offline, got {ticks_elapsed} ticks in 450ms"
    );

    // 3. What's waiting to send isn't readable in the database, though the queue shows it.
    let queue = pc.node.send_queue(Some(phone_id)).unwrap();
    assert!(queue.iter().any(|i| i.title == "offline-clip-text"));
    assert!(!database_contains(pc.dir.path(), b"offline-clip-text"), "a queued clip is sealed on disk");
    assert!(
        !database_contains(pc.dir.path(), b"example.com/offline-link"),
        "a queued link is sealed on disk"
    );

    // 4. Bring phone online: all 3 items are delivered, staged files are deleted, and timeline records all 3.
    let mut phone = start_in(phone_dir, "Pixel", DeviceKind::Phone).await;
    phone
        .node
        .update_power(
            PowerLevel::NotApplicable,
            vec!["media.control".into(), "clip.write".into(), "link.open".into()],
        )
        .await;

    let received = wait_transfer(&mut phone, &file_id, "staged file delivered", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), b"staged-for-delivery");

    let deadline = tokio::time::Instant::now() + WAIT;
    while (phone.platform.clipboard.lock().unwrap().is_empty()
        || phone.platform.links.lock().unwrap().is_empty()
        || !pc.node.send_queue(Some(phone_id)).unwrap().is_empty())
        && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    assert_eq!(*phone.platform.clipboard.lock().unwrap(), ["offline-clip-text"]);
    assert_eq!(*phone.platform.links.lock().unwrap(), ["https://example.com/offline-link"]);

    // Removed once delivered; on Windows that can take a moment after the send lets go of it.
    eventually("the staged directory removed", || !staging_dir.exists()).await;
    assert!(!staging_dir.exists(), "staged directory must be deleted once file delivery completes");
    let tl_after = pc
        .node
        .timeline_page(&TimelineQuery { device: Some(phone_id), limit: 50, ..Default::default() })
        .unwrap();
    assert_eq!(tl_after.total, 3, "timeline must record File, Clip, and Link once delivered");
    assert!(tl_after.entries.iter().any(|e| e.kind == TimelineKind::File && !e.incoming));
    assert!(tl_after.entries.iter().any(|e| e.kind == TimelineKind::Clip && !e.incoming));
    assert!(tl_after.entries.iter().any(|e| e.kind == TimelineKind::Link && !e.incoming));

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A link that picked a live session whose connection ends before the request
/// is written certainly never went out, so it still waits in the send queue
/// and opens once when the peer comes back.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_whose_session_ends_before_it_goes_out_queues_and_opens_once() {
    use nectarlink_core::{QueueKind, QueueStatus};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let url = "https://example.com/unsent".to_owned();

    let mut hold = pc.node.hold_at("open_link.send");
    let open = tokio::spawn({
        let (node, url) = (pc.node.clone(), url.clone());
        async move { node.open_link(phone_id, url).await }
    });
    with_timeout("open_link to pick its session", hold.reached()).await;

    // The session ends before `open_link` writes the request.
    phone.node.set_reconnect(pc_id, false).unwrap();
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    assert!(phone.platform.links.lock().unwrap().is_empty(), "nothing went out on the old session");

    hold.release();
    with_timeout("open_link queued", open).await.unwrap().expect("an unsent link is queued");
    let queued = pc.node.send_queue(Some(phone_id)).unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].kind, QueueKind::Link);
    assert_eq!(queued[0].status, QueueStatus::Waiting);

    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut pc, phone_id).await;
    eventually("the queued link drained", || pc.node.send_queue(Some(phone_id)).unwrap().is_empty()).await;
    assert_eq!(*phone.platform.links.lock().unwrap(), [url]);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A link the phone opened, whose answer is lost with its session, fails with
/// `Offline` instead of entering the send queue, so it never opens a second
/// time on the session that comes next (the same at-most-once rule
/// `Node::request` keeps, see
/// `a_request_the_peer_ran_fails_and_is_not_sent_again_when_its_answer_is_lost`).
#[tokio::test(flavor = "multi_thread")]
async fn a_link_whose_answer_is_lost_opens_once() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let url = "https://example.com/once".to_owned();

    let mut hold = pc.node.hold_at("reply:ok");
    let open = tokio::spawn({
        let (node, url) = (pc.node.clone(), url.clone());
        async move { node.open_link(phone_id, url).await }
    });
    with_timeout("the phone's answer", hold.reached()).await;
    assert_eq!(
        *phone.platform.links.lock().unwrap(),
        std::slice::from_ref(&url),
        "the phone opened it before it answered"
    );

    // The session ends with the answer still on its way.
    phone.node.set_reconnect(pc_id, false).unwrap();
    let result = with_timeout("the link", open).await.unwrap();
    assert!(matches!(result, Err(Error::Offline)), "no false success: {result:?}");
    let queue = pc.node.send_queue(Some(phone_id)).unwrap();
    assert!(queue.is_empty(), "a link that already went out is not queued: {queue:?}");
    drop(hold);
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut pc, phone_id).await;
    // Whatever the queue holds goes out once the session is up.
    eventually("the send queue drained", || pc.node.send_queue(Some(phone_id)).unwrap().is_empty()).await;
    with_timeout("a link on the new session", pc.node.open_link(phone_id, "https://example.com/next".into()))
        .await
        .expect("opened");
    let opened = phone.platform.links.lock().unwrap().clone();
    assert_eq!(
        opened.iter().filter(|u| **u == url).count(),
        1,
        "the link opened again on the new session; opened: {opened:?}"
    );
}

/// A link queued while offline is delivered on reconnect at most once: if its
/// request went out and the phone opened it before the session dropped, the
/// send queue doesn't send it again on the next session. It shows as failed,
/// since it may not have opened, so the user can send it again.
#[tokio::test(flavor = "multi_thread")]
async fn a_queued_link_whose_answer_is_lost_opens_once() {
    use nectarlink_core::QueueStatus;

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let url = "https://example.com/queued-once".to_owned();

    phone.node.set_reconnect(pc_id, false).unwrap();
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;

    pc.node.open_link(phone_id, url.clone()).await.expect("queued while offline");
    assert_eq!(pc.node.send_queue(Some(phone_id)).unwrap().len(), 1);

    let mut hold = pc.node.hold_at("reply:ok");
    phone.node.set_reconnect(pc_id, true).unwrap();
    with_timeout("the phone's answer to the queued link", hold.reached()).await;
    assert_eq!(
        *phone.platform.links.lock().unwrap(),
        std::slice::from_ref(&url),
        "the phone opened the queued link before it answered"
    );

    // Drop the session while the answer is held so the reply is lost.
    phone.node.set_reconnect(pc_id, false).unwrap();
    wait_for(&mut pc, "the phone offline after queued send", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    drop(hold);

    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut pc, phone_id).await;
    let failed = |pc: &TestDevice| {
        pc.node.send_queue(Some(phone_id)).unwrap().iter().any(|item| {
            matches!(&item.status, QueueStatus::Failed { error } if error == "Sent, but the device didn't answer")
        })
    };
    eventually("the queued link failed as unanswered", || failed(&pc)).await;
    with_timeout(
        "a link on the new session",
        pc.node.open_link(phone_id, "https://example.com/after".into()),
    )
    .await
    .expect("opened");
    let opened = phone.platform.links.lock().unwrap().clone();
    assert_eq!(
        opened.iter().filter(|u| **u == url).count(),
        1,
        "the queued link opened again on the new session; opened: {opened:?}"
    );
    let queue = pc.node.send_queue(Some(phone_id)).unwrap();
    assert_eq!(queue.len(), 1, "only the unanswered link stays, as failed: {queue:?}");
    assert!(failed(&pc), "it stays failed and isn't retried on its own: {queue:?}");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A queued link whose session ends while its request is still in the
/// session's outbox, before the writer takes it, never left this device: it
/// goes back to waiting and opens once when the peer is back.
#[tokio::test(flavor = "multi_thread")]
async fn a_queued_link_not_yet_written_when_the_session_ends_waits_and_opens_once() {
    use nectarlink_core::QueueStatus;

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let url = "https://example.com/never-written".to_owned();

    phone.node.set_reconnect(pc_id, false).unwrap();
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    pc.node.open_link(phone_id, url.clone()).await.expect("queued while offline");

    let mut hold = pc.node.hold_at("write:link.open");
    phone.node.set_reconnect(pc_id, true).unwrap();
    with_timeout("the writer about to take the queued link", hold.reached()).await;

    // The session ends with the request still in its outbox.
    phone.node.set_reconnect(pc_id, false).unwrap();
    wait_for(&mut pc, "the phone offline with the link unwritten", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    drop(hold);
    eventually("the link back to waiting", || {
        let queue = pc.node.send_queue(Some(phone_id)).unwrap();
        queue.len() == 1 && queue[0].status == QueueStatus::Waiting
    })
    .await;
    assert!(phone.platform.links.lock().unwrap().is_empty(), "nothing went out on the old session");

    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut pc, phone_id).await;
    eventually("the queued link drained", || pc.node.send_queue(Some(phone_id)).unwrap().is_empty()).await;
    assert_eq!(*phone.platform.links.lock().unwrap(), [url]);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A device opens 30 links from another at once, then one a second. A longer queue waits
/// for that instead of losing links: each opens once, in order, and what was queued behind
/// them follows.
#[tokio::test(flavor = "multi_thread")]
async fn links_past_the_limit_wait_their_turn_and_each_opens_once() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &["clip.write", "link.open"]).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    phone.node.set_reconnect(pc_id, false).unwrap();
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    let urls: Vec<String> = (0..34).map(|i| format!("https://example.com/many/{i}")).collect();
    for url in &urls {
        pc.node.open_link(phone_id, url.clone()).await.expect("queued while offline");
    }
    pc.node.send_clipboard(phone_id, "behind the links".into()).await.expect("queued while offline");

    let started = tokio::time::Instant::now();
    phone.node.set_reconnect(pc_id, true).unwrap();
    eventually("the queue empty", || pc.node.send_queue(Some(phone_id)).unwrap().is_empty()).await;
    assert!(started.elapsed() >= Duration::from_secs(3), "the last ones waited: {:?}", started.elapsed());
    assert_eq!(*phone.platform.links.lock().unwrap(), urls);
    assert_eq!(*phone.platform.clipboard.lock().unwrap(), ["behind the links"]);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}
