// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::config::NoopPlatform;
use crate::transfer::{Direction, Transfer, TransferState};
use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

async fn node(dir: &tempfile::TempDir) -> Node {
    node_with(dir, |_| {}).await
}

async fn node_with(dir: &tempfile::TempDir, change: impl FnOnce(&mut NodeConfig)) -> Node {
    let mut config = NodeConfig::new(
        dir.path().to_path_buf(),
        DeviceInfo {
            name: "Test".into(),
            kind: DeviceKind::Desktop,
            os: "windows".into(),
            os_ver: "11".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        },
        "0.0.0-test",
    );
    config.lan_discovery = false;
    config.localsend_port = 0;
    change(&mut config);
    Node::start(config, Arc::new(NoopPlatform)).await.unwrap()
}

const SENDER: DeviceId = DeviceId([7; 32]);

fn shown(id: &str, state: TransferState) -> Transfer {
    Transfer {
        id: id.into(),
        device: SENDER,
        direction: Direction::Incoming,
        names: vec!["movie.bin".into()],
        files: 1,
        total: 100,
        done: 40,
        reading: None,
        state,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    }
}

/// What a receive attempt does up to `state`: registers, shows it
/// running, then ends paused or waiting. Returns the attempt's token.
fn attempt_ended(node: &Node, id: &str, state: TransferState) -> CancellationToken {
    let shared = &node.shared;
    let cancel = CancellationToken::new();
    let _ = shared.register_transfer_control(id, SENDER, Direction::Incoming, cancel.clone());
    shared.emit(NodeEvent::Transfer(shown(id, TransferState::Running)));
    let t = shown(id, state);
    shared.emit(NodeEvent::Transfer(t.clone()));
    assert!(shared.incoming_attempt_ended(id, SENDER, &t, &cancel));
    cancel
}

fn part_dir(node: &Node, id: &str) -> std::path::PathBuf {
    let dir = node.shared.incoming_dir().join(SENDER.to_string()).join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("0.part"), b"partial").unwrap();
    dir
}

async fn next_state(events: &mut broadcast::Receiver<NodeEvent>, id: &str) -> Option<TransferState> {
    let wait = async {
        loop {
            match events.recv().await {
                Ok(NodeEvent::Transfer(t)) if t.id == id => return t.state,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("events closed"),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(2), wait).await.ok()
}

/// The transfers shown so far: everything up to a marker of the test's own,
/// so nothing has to be waited out to see that nothing came.
async fn shown_until_now(node: &Node, events: &mut broadcast::Receiver<NodeEvent>) -> Vec<String> {
    node.shared.emit(NodeEvent::Transfer(shown("marker", TransferState::Cancelled)));
    let mut seen = Vec::new();
    loop {
        match tokio::time::timeout(Duration::from_secs(5), events.recv()).await.expect("the marker comes") {
            Ok(NodeEvent::Transfer(t)) if t.id == "marker" => return seen,
            Ok(NodeEvent::Transfer(t)) => seen.push(t.id),
            Ok(_) => {}
            Err(e) => panic!("missed events: {e}"),
        }
    }
}

fn has_record(node: &Node, id: &str) -> bool {
    lock(&node.shared.transfers).contains_key(id)
}

async fn gone(path: &std::path::Path) -> bool {
    for _ in 0..100 {
        if !path.exists() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

#[tokio::test]
async fn paused_then_resumed_with_no_answer_then_cancelled_ends_the_row() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let partial = part_dir(&node, "t1");
    let cancel = attempt_ended(&node, "t1", TransferState::Paused);
    assert!(!lock(&node.shared.transfers)["t1"].running, "the attempt no longer runs");

    let mut events = node.events();
    // The sender doesn't have it any more: nothing answers the resume.
    node.resume_transfer("t1");
    assert!(has_record(&node, "t1"), "resume keeps the record until data arrives");
    assert!(lock(&node.shared.transfers)["t1"].paused_transfer.is_some());

    node.cancel_transfer("t1");
    assert_eq!(next_state(&mut events, "t1").await, Some(TransferState::Cancelled));
    assert!(!has_record(&node, "t1"));
    assert!(cancel.is_cancelled());
    assert!(gone(&partial).await, "what arrived is removed");
    node.shutdown().await;
}

#[tokio::test]
async fn incoming_staging_keeps_original_folder_across_downloads_dir_change_and_custom_target() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let first_dir = dir.path().join("drive-d");
    let second_dir = dir.path().join("drive-e");
    std::fs::create_dir_all(&first_dir).unwrap();
    std::fs::create_dir_all(&second_dir).unwrap();

    node.set_downloads_dir(first_dir.clone());
    let (save1, staging1) = node.shared.prepare_incoming_staging_async(SENDER, "offer-mid").await.unwrap();
    assert_eq!(save1, first_dir);
    assert!(staging1.on_destination);
    assert!(staging1.dir.starts_with(first_dir.join(transfer::INCOMING_STAGING_DIR)));
    std::fs::write(staging1.dir.join("0.part"), b"partial").unwrap();

    // User changes save folder mid-transfer; resuming `offer-mid` keeps `first_dir` and its `.part`.
    node.set_downloads_dir(second_dir.clone());
    let (save_resumed, staging_resumed) =
        node.shared.prepare_incoming_staging_async(SENDER, "offer-mid").await.unwrap();
    assert_eq!(save_resumed, first_dir);
    assert_eq!(staging_resumed.dir, staging1.dir);
    assert!(staging_resumed.dir.join("0.part").exists());

    // A new transfer uses the new `second_dir`.
    let (save_new, staging_new) =
        node.shared.prepare_incoming_staging_async(SENDER, "offer-new").await.unwrap();
    assert_eq!(save_new, second_dir);
    assert!(staging_new.on_destination);
    assert!(staging_new.dir.starts_with(second_dir.join(transfer::INCOMING_STAGING_DIR)));

    // Custom per-transfer target (Photos > Save to PC) stages on that target's volume.
    let custom_dir = dir.path().join("photos-custom");
    std::fs::create_dir_all(&custom_dir).unwrap();
    node.shared.set_incoming_save_to(SENDER, "offer-photo", custom_dir.clone());
    let (save_photo, staging_photo) =
        node.shared.prepare_incoming_staging_async(SENDER, "offer-photo").await.unwrap();
    assert_eq!(save_photo, custom_dir);
    assert!(staging_photo.on_destination);
    assert!(staging_photo.dir.starts_with(custom_dir.join(transfer::INCOMING_STAGING_DIR)));

    // Cancellation cleans up staging in the original folder even after `set_downloads_dir`.
    node.shared.remove_incoming_staging_for(SENDER, "offer-mid").await;
    assert!(!staging1.dir.exists());

    node.shutdown().await;
}

#[tokio::test]
async fn a_picked_folder_thats_gone_isnt_made_again() {
    let dir = tempfile::TempDir::new().unwrap();
    let (work, films, cache) =
        (dir.path().join("Work"), dir.path().join("Films"), dir.path().join("cache").join("received"));
    std::fs::create_dir(&work).unwrap();
    let node = node_with(&dir, |config| {
        config.downloads_dir = Some(work.clone());
        config.downloads_dir_picked = true;
        config.copied_on_from = Some(cache.clone());
    })
    .await;
    let save_to = async |id: &str| {
        let (save_to, staging) = node.shared.prepare_incoming_staging_async(SENDER, id).await.unwrap();
        assert!(staging.on_destination);
        save_to
    };
    assert_eq!(save_to("one").await, work);

    // The user deletes it: a new transfer and the one under way both go where the app copies from.
    std::fs::remove_dir_all(&work).unwrap();
    assert_eq!(save_to("two").await, cache);
    assert_eq!(save_to("one").await, cache);
    assert!(!work.exists());
    // There again, it's used again.
    std::fs::create_dir(&work).unwrap();
    assert_eq!(save_to("three").await, work);

    // Also one picked later, and one that isn't the current one any more.
    std::fs::create_dir(&films).unwrap();
    node.set_picked_downloads_dir(films.clone());
    std::fs::remove_dir_all(&work).unwrap();
    std::fs::remove_dir_all(&films).unwrap();
    assert_eq!(save_to("four").await, cache);
    assert_eq!(node.shared.folder_to_save_in(work.clone()), cache);
    // A file in its place isn't the folder.
    std::fs::write(&films, b"x").unwrap();
    assert_eq!(save_to("five").await, cache);
    std::fs::remove_file(&films).unwrap();

    // The app's own folder is made as ever.
    node.set_downloads_dir(films.clone());
    assert_eq!(save_to("six").await, films);
    assert!(films.is_dir() && !work.exists());
    node.shutdown().await;
}

#[tokio::test]
async fn incoming_targets_are_isolated_by_peer_and_wait_for_pending_photo_target() {
    const OTHER_PEER: DeviceId = DeviceId([0x44; 32]);

    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let dir_a = dir.path().join("peer-a");
    let dir_b = dir.path().join("peer-b");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();

    // Peer A gets a custom save folder for `shared-offer`; Peer B cannot claim it.
    node.shared.set_incoming_save_to(SENDER, "shared-offer", dir_a.clone());
    let (save_a, staging_a) =
        node.shared.prepare_incoming_staging_async(SENDER, "shared-offer").await.unwrap();
    assert_eq!(save_a, dir_a);
    std::fs::write(staging_a.dir.join("0.part"), b"peer-a-data").unwrap();

    // Peer B sending cancel or preparing the same offer ID must NOT touch Peer A's staging.
    node.shared.cancel_transfer_from_peer("shared-offer", OTHER_PEER).await;
    assert!(staging_a.dir.join("0.part").exists(), "Peer B cancel must not delete Peer A's staging");

    node.shared.set_incoming_save_to(OTHER_PEER, "shared-offer", dir_b.clone());
    let (save_b, staging_b) =
        node.shared.prepare_incoming_staging_async(OTHER_PEER, "shared-offer").await.unwrap();
    assert_eq!(save_b, dir_b);
    assert_ne!(staging_a.dir, staging_b.dir);
    assert!(staging_a.dir.join("0.part").exists());

    // An early `FILES_OFFER` arriving while `PHOTOS_GET` is in-flight waits for `set_incoming_save_to`.
    let custom_photo = dir.path().join("photo-custom");
    std::fs::create_dir_all(&custom_photo).unwrap();
    let pending_guard = node.shared.begin_pending_photo_fetch(SENDER);
    let shared_rx = node.shared.clone();
    let waiter = tokio::spawn(async move {
        shared_rx.wait_for_pending_photo_target(SENDER, "photo-race").await;
        shared_rx.prepare_incoming_staging_async(SENDER, "photo-race").await.unwrap()
    });
    tokio::time::sleep(Duration::from_millis(40)).await;
    node.shared.set_incoming_save_to(SENDER, "photo-race", custom_photo.clone());
    drop(pending_guard);

    let (resolved_save, resolved_staging) = waiter.await.unwrap();
    assert_eq!(resolved_save, custom_photo);
    assert!(resolved_staging.on_destination);
    assert!(resolved_staging.dir.starts_with(custom_photo.join(transfer::INCOMING_STAGING_DIR)));

    node.shutdown().await;
}

#[tokio::test]
async fn remembered_staging_roots_survive_unplugged_drives_and_resume_after_restart() {
    let data_dir = tempfile::TempDir::new().unwrap();
    let custom_dir = data_dir.path().join("backup-volume");
    std::fs::create_dir_all(&custom_dir).unwrap();
    let unplugged_parent = data_dir.path().join("unplugged-volume");
    let unplugged_root = unplugged_parent.join(transfer::INCOMING_STAGING_DIR);

    // First run: stage a custom-folder transfer and persist an unplugged root alongside an invalid entry.
    {
        let first = node(&data_dir).await;
        first.shared.set_incoming_save_to(SENDER, "offer-restart", custom_dir.clone());
        let (save, staging) =
            first.shared.prepare_incoming_staging_async(SENDER, "offer-restart").await.unwrap();
        assert_eq!(save, custom_dir);
        std::fs::write(staging.dir.join("0.part"), b"halfway").unwrap();
        first.shared.remember_staging_root(unplugged_root.clone());

        // Also inject a bogus non-`.nectarlink-incoming` path on disk to verify load validation.
        let roots_path = data_dir.path().join("incoming_roots.json");
        let mut raw: Vec<std::path::PathBuf> =
            serde_json::from_slice(&std::fs::read(&roots_path).unwrap()).unwrap();
        raw.push(data_dir.path().join("not-a-staging-root"));
        std::fs::write(&roots_path, serde_json::to_vec(&raw).unwrap()).unwrap();
        first.shutdown().await;
    }

    // Second run (restart): fresh in-memory maps, loaded only from `incoming_roots.json`.
    let second = node(&data_dir).await;
    // Let startup background root sweeps finish.
    tokio::time::sleep(Duration::from_millis(80)).await;
    {
        let loaded = lock(&second.shared.remembered_staging_roots);
        assert!(
            loaded.contains(&unplugged_root),
            "root on an unplugged drive must not be forgotten on startup"
        );
        assert!(
            !loaded.contains(&data_dir.path().join("not-a-staging-root")),
            "invalid non-.nectarlink-incoming path must be ignored on load"
        );
    }

    // Resuming `offer-restart` after restart finds its partial in `custom_dir` (not `downloads_dir`).
    let (resumed_save, resumed_staging) =
        second.shared.prepare_incoming_staging_async(SENDER, "offer-restart").await.unwrap();
    assert_eq!(resumed_save, custom_dir);
    assert!(resumed_staging.on_destination);
    assert_eq!(std::fs::read(resumed_staging.dir.join("0.part")).unwrap(), b"halfway");

    // Cancelling after clearing in-memory targets still finds and removes the partial via remembered roots.
    second.shared.clear_incoming_target(SENDER, "offer-restart");
    second.shared.remove_incoming_staging_for(SENDER, "offer-restart").await;
    assert!(!resumed_staging.dir.exists());

    second.shutdown().await;
}

#[tokio::test]
async fn peer_isolation_covers_incoming_turns_transfer_control_and_photo_quiet_marks() {
    const OTHER_PEER: DeviceId = DeviceId([0x55; 32]);

    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let shared = &node.shared;

    // 1. `incoming_turns` is peer-isolated: Peer B's turn does not cancel Peer A's turn.
    let turn_a = shared.incoming_turn(SENDER, "col-1").await;
    let turn_b = tokio::time::timeout(Duration::from_secs(2), shared.incoming_turn(OTHER_PEER, "col-1"))
        .await
        .expect("different peer should not block on Peer A's turn");
    assert!(!turn_a.stop.is_cancelled(), "Peer B must not cancel Peer A's incoming turn");
    drop(turn_b);
    drop(turn_a);

    // 2. `transfers` rejects a second peer reusing an active incoming offer ID.
    let cancel_a = CancellationToken::new();
    assert!(shared.try_register_incoming_transfer("col-2", SENDER, cancel_a.clone()).is_ok());
    assert!(shared.is_transfer_owned_by_other_peer("col-2", OTHER_PEER));
    assert_eq!(
        shared.try_register_incoming_transfer("col-2", OTHER_PEER, CancellationToken::new()).err(),
        Some(IncomingRegisterError::IdInUse)
    );
    shared.unregister_incoming_transfer("col-2", OTHER_PEER);
    assert!(has_record(&node, "col-2"), "Peer B must not unregister Peer A's transfer");
    shared.unregister_incoming_transfer("col-2", SENDER);
    assert!(!has_record(&node, "col-2"));

    // 3. `PHOTO_TRANSFERS` and `QUIET_TRANSFERS` are peer-isolated.
    transfer::mark_photo_transfer(shared, SENDER, "col-photo");
    assert!(!transfer::take_photo_transfer(OTHER_PEER, "col-photo"));
    assert!(transfer::take_photo_transfer(SENDER, "col-photo"));

    transfer::mark_quiet_transfer(shared, SENDER, "col-quiet");
    assert!(!transfer::take_quiet_transfer(OTHER_PEER, "col-quiet"));
    assert!(transfer::take_quiet_transfer(SENDER, "col-quiet"));

    node.shutdown().await;
}

#[tokio::test]
async fn paused_resume_accept_write_failure_preserves_control_and_cancel_cleans_up() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let partial = part_dir(&node, "t-write-fail");
    let _cancel = attempt_ended(&node, "t-write-fail", TransferState::Paused);
    assert!(!lock(&node.shared.transfers)["t-write-fail"].running);

    // 1. A failed `FILES_ACCEPT` write during resume must leave the prior
    //    `Paused` TransferControl and its `.part` file intact so resume/cancel still work.
    let res =
        transfer::accept_and_register_incoming(&node.shared, SENDER, "t-write-fail", &partial, &[7], async {
            Err::<(), ()>(())
        })
        .await;
    assert_eq!(res.err(), Some(transfer::AcceptIncomingError::WriteFailed));
    assert!(has_record(&node, "t-write-fail"), "paused control must survive failed ACCEPT write");
    assert!(!lock(&node.shared.transfers)["t-write-fail"].running);
    assert!(partial.join("0.part").exists(), "partial data must stay on disk");

    // Resume still finds the preserved Paused record instead of becoming a no-op.
    node.resume_transfer("t-write-fail");
    assert!(lock(&node.shared.transfers)["t-write-fail"].paused_transfer.is_some());

    // 2. If Cancel lands while `write_frame(ACCEPT)` is in flight and the write
    //    then fails, Cancel emits `Cancelled`, removes the staging dir, and the
    //    failing receive leaves no stuck control entry behind.
    let mut events = node.events();
    let write_started = Arc::new(tokio::sync::Notify::new());
    let release_write = Arc::new(tokio::sync::Notify::new());
    let shared_rx = node.shared.clone();
    let partial_rx = partial.clone();
    let started_tx = write_started.clone();
    let release_rx = release_write.clone();
    let accept_task = tokio::spawn(async move {
        transfer::accept_and_register_incoming(
            &shared_rx,
            SENDER,
            "t-write-fail",
            &partial_rx,
            &[7],
            async move {
                started_tx.notify_one();
                release_rx.notified().await;
                Err::<(), ()>(())
            },
        )
        .await
    });
    write_started.notified().await;

    node.cancel_transfer("t-write-fail");
    assert_eq!(next_state(&mut events, "t-write-fail").await, Some(TransferState::Cancelled));
    assert!(!has_record(&node, "t-write-fail"));
    assert!(gone(&partial).await, "cancel during ACCEPT write must delete partials");

    release_write.notify_one();
    let task_res = accept_task.await.unwrap();
    assert_eq!(task_res.err(), Some(transfer::AcceptIncomingError::WriteFailed));
    assert!(!has_record(&node, "t-write-fail"), "failed ACCEPT write must not leave a stuck row");

    node.shutdown().await;
}

#[tokio::test]
async fn localsend_sentinel_transfer_is_isolated_from_remote_peers() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let shared = &node.shared;

    // LocalSend registers transfers under the `DeviceId([0; 32])` sentinel.
    // No remote peer may hijack, end, or unregister that transfer ID.
    let ls_cancel = CancellationToken::new();
    shared.register_transfer("ls-sentinel-1", ls_cancel.clone());
    assert!(shared.is_transfer_owned_by_other_peer("ls-sentinel-1", SENDER));
    assert_eq!(
        shared.try_register_incoming_transfer("ls-sentinel-1", SENDER, CancellationToken::new()).err(),
        Some(IncomingRegisterError::IdInUse)
    );
    let t = shown("ls-sentinel-1", TransferState::Paused);
    // A remote peer's attempt ending leaves the LocalSend record alone (its
    // return value only tells that attempt whether it was cancelled).
    let _ = shared.incoming_attempt_ended("ls-sentinel-1", SENDER, &t, &CancellationToken::new());
    let _ = shared.incoming_attempt_ended("ls-sentinel-1", SENDER, &t, &ls_cancel);
    shared.unregister_incoming_transfer("ls-sentinel-1", SENDER);
    assert!(has_record(&node, "ls-sentinel-1"), "remote peer must not remove LocalSend sentinel transfer");

    shared.unregister_transfer("ls-sentinel-1");
    assert!(!has_record(&node, "ls-sentinel-1"));

    node.shutdown().await;
}

#[tokio::test]
async fn prepare_incoming_staging_async_skips_unresponsive_roots_and_resumes_from_remembered_root() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let custom_dir = dir.path().join("custom-share");
    let root = custom_dir.join(transfer::INCOMING_STAGING_DIR);
    let partial_dir = root.join(SENDER.to_string()).join("offer-async-resume");
    std::fs::create_dir_all(&partial_dir).unwrap();
    std::fs::write(partial_dir.join("0.part"), b"saved").unwrap();
    node.shared.remember_staging_root(root.clone());

    // When cooled down as unresponsive, brand-new/unknown probes skip this root
    // and fall back to the default downloads folder without probing it.
    node.shared.mark_staging_root_unresponsive(root.clone());
    let (save_skipped, staging_skipped) =
        node.shared.prepare_incoming_staging_async(SENDER, "offer-async-resume").await.unwrap();
    assert_eq!(save_skipped, node.shared.downloads_dir());
    assert_ne!(staging_skipped.dir, partial_dir);

    // Once cooldown clears (and target isn't cached), async staging resumes from
    // the remembered custom root without holding `remembered_staging_roots` during I/O.
    node.shared.clear_incoming_target(SENDER, "offer-async-resume");
    node.shared.remove_incoming_staging_for(SENDER, "offer-async-resume").await;
    std::fs::create_dir_all(&partial_dir).unwrap();
    std::fs::write(partial_dir.join("0.part"), b"saved").unwrap();
    lock(&node.shared.unresponsive_staging_roots).clear();
    let (save_resumed, staging_resumed) =
        node.shared.prepare_incoming_staging_async(SENDER, "offer-async-resume").await.unwrap();
    assert_eq!(save_resumed, custom_dir);
    assert_eq!(staging_resumed.dir, partial_dir);
    assert!(staging_resumed.on_destination);

    node.shutdown().await;
}

#[tokio::test]
async fn waiting_then_cancelled_here_ends_the_row() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let partial = part_dir(&node, "t2");
    let _ = attempt_ended(&node, "t2", TransferState::Waiting);
    assert!(has_record(&node, "t2"), "a waiting transfer keeps its record");

    let mut events = node.events();
    node.cancel_transfer("t2");
    assert_eq!(next_state(&mut events, "t2").await, Some(TransferState::Cancelled));
    assert!(!has_record(&node, "t2"));
    assert!(gone(&partial).await);
    node.shutdown().await;
}

#[tokio::test]
async fn waiting_then_cancelled_by_the_sender_ends_the_row() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let partial = part_dir(&node, "t3");
    let _ = attempt_ended(&node, "t3", TransferState::Waiting);

    let mut events = node.events();
    node.shared.cancel_transfer_from_peer("t3", SENDER).await;
    assert_eq!(next_state(&mut events, "t3").await, Some(TransferState::Cancelled));
    assert!(!has_record(&node, "t3"));
    assert!(!partial.exists());
    node.shutdown().await;
}

#[tokio::test]
async fn paused_then_cancelled_by_the_sender_ends_the_row() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let partial = part_dir(&node, "t4");
    let _ = attempt_ended(&node, "t4", TransferState::Paused);
    node.resume_transfer("t4");

    let mut events = node.events();
    node.shared.cancel_transfer_from_peer("t4", SENDER).await;
    assert_eq!(next_state(&mut events, "t4").await, Some(TransferState::Cancelled));
    assert!(!has_record(&node, "t4"));
    assert!(!partial.exists());
    node.shutdown().await;
}

#[tokio::test]
async fn unpairing_ends_the_rows_of_what_was_waiting() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let partial = part_dir(&node, "t9");
    let _ = attempt_ended(&node, "t9", TransferState::Waiting);

    let mut events = node.events();
    node.shared.forget_peer(&SENDER).await.unwrap();
    assert_eq!(next_state(&mut events, "t9").await, Some(TransferState::Cancelled));
    assert!(!has_record(&node, "t9"));
    assert!(!partial.exists());
    node.shutdown().await;
}

#[tokio::test]
async fn a_cancel_for_a_transfer_with_no_record_ends_a_row_still_shown() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    node.shared.emit(NodeEvent::Transfer(shown("t5", TransferState::Waiting)));
    node.shared.emit(NodeEvent::Transfer(shown("t6", TransferState::Waiting)));
    let partial = part_dir(&node, "t5");

    let mut events = node.events();
    node.shared.cancel_transfer_from_peer("t5", SENDER).await;
    assert_eq!(next_state(&mut events, "t5").await, Some(TransferState::Cancelled));
    assert!(!partial.exists());

    node.cancel_transfer("t6");
    assert_eq!(next_state(&mut events, "t6").await, Some(TransferState::Cancelled));
    node.shutdown().await;
}

#[tokio::test]
async fn unpairing_stops_the_usb_helper_started_for_that_phone() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let other = DeviceId([9; 32]);
    let helper = tokio::spawn(std::future::pending::<()>());
    let kept = tokio::spawn(std::future::pending::<()>());
    node.shared.usb_helpers.lock().unwrap().insert(SENDER, ("serial-a".into(), helper));
    node.shared.usb_helpers.lock().unwrap().insert(other, ("serial-b".into(), kept));
    let _ = node.shared.forget_peer(&SENDER).await;
    let (gone, kept) = {
        let helpers = node.shared.usb_helpers.lock().unwrap();
        (!helpers.contains_key(&SENDER), helpers.contains_key(&other))
    };
    assert!(gone, "the unpaired phone's helper is stopped");
    assert!(kept, "another phone's helper keeps running");
    node.shutdown().await;
}

#[tokio::test]
async fn a_cancel_for_an_unknown_transfer_shows_nothing_new() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let partial = part_dir(&node, "t7");
    // Shown as finished already, and from another device.
    node.shared.emit(NodeEvent::Transfer(shown("t8", TransferState::Cancelled)));

    let mut events = node.events();
    node.shared.cancel_transfer_from_peer("t7", SENDER).await;
    assert!(!partial.exists(), "the sender's cancel still removes what arrived");
    node.shared.cancel_transfer_from_peer("t8", SENDER).await;
    node.cancel_transfer("t8");
    node.cancel_transfer("t9");
    assert_eq!(shown_until_now(&node, &mut events).await, Vec::<String>::new());
    node.shutdown().await;
}

/// The phone answers that photos are coming, finds that they're gone, and cancels. The
/// cancel can be handled before whoever asked has noted the transfer's ID: a photo
/// backup then waited for a photo that never came.
#[tokio::test]
async fn a_cancel_of_photos_asked_for_is_told_once_whichever_comes_first() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let mut events = node.events();
    let folder = || Some(dir.path().join("Backup"));
    let mut expected = Vec::new();
    for (n, (quiet, save_to)) in
        [(true, folder()), (true, None), (false, folder()), (false, None)].into_iter().enumerate()
    {
        let (early, late) = (format!("early-{n}"), format!("late-{n}"));
        node.shared.cancel_transfer_from_peer(&early, SENDER).await;
        crate::photos::expect_transfer(&node.shared, SENDER, &early, quiet, save_to.clone());
        crate::photos::expect_transfer(&node.shared, SENDER, &late, quiet, save_to.clone());
        node.shared.cancel_transfer_from_peer(&late, SENDER).await;
        // Said again, it's no news.
        node.shared.cancel_transfer_from_peer(&early, SENDER).await;
        node.shared.cancel_transfer_from_peer(&late, SENDER).await;
        expected.extend([early, late]);
    }
    // Not cancelled, and one whose receive reported its own end already.
    crate::photos::expect_transfer(&node.shared, SENDER, "coming", true, folder());
    node.shared.emit(NodeEvent::Transfer(shown("ended", TransferState::Cancelled)));
    node.shared.record_transfer_cancelled(SENDER, "ended", false);
    crate::photos::expect_transfer(&node.shared, SENDER, "ended", true, folder());
    expected.push("ended".into());
    assert_eq!(shown_until_now(&node, &mut events).await, expected);
    node.shutdown().await;
}

#[tokio::test]
async fn old_partials_are_swept_before_the_node_can_receive() {
    // The sweep removes a peer's folder it finds empty. Still running after start, it
    // took one a test had just made, between that and the transfer's own folder.
    let dir = tempfile::TempDir::new().unwrap();
    let left = dir.path().join("incoming").join(SENDER.to_string());
    std::fs::create_dir_all(&left).unwrap();
    let node = node(&dir).await;
    assert!(!left.exists(), "the sweep is done when the node starts");
    node.shutdown().await;
}

#[tokio::test]
async fn a_cancel_while_the_attempt_stops_is_left_to_the_attempt() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let shared = &node.shared;
    let cancel = CancellationToken::new();
    let _ = shared.register_transfer_control("t10", SENDER, Direction::Incoming, cancel.clone());
    shared.emit(NodeEvent::Transfer(shown("t10", TransferState::Running)));

    let mut events = node.events();
    // Still running: the attempt reports it.
    node.cancel_transfer("t10");
    assert_eq!(shown_until_now(&node, &mut events).await, Vec::<String>::new());
    assert!(has_record(&node, "t10"));
    // It was already stopping as paused: told to report the cancel instead.
    assert!(!shared.incoming_attempt_ended("t10", SENDER, &shown("t10", TransferState::Paused), &cancel));
    assert!(!has_record(&node, "t10"));
    node.shutdown().await;
}

#[tokio::test]
async fn peer_cancel_removes_queued_outgoing_item_and_sticks_across_restart() {
    let dir = tempfile::TempDir::new().unwrap();
    {
        let node = node(&dir).await;
        let payload = crate::QueuePayload::Files {
            share_on_arrival: false,
            files: vec![crate::QueuedFileSpec {
                path: dir.path().join("movie.mkv"),
                uri: None,
                name: "movie.mkv".into(),
                folder: None,
                size: 4096,
                mtime_ms: 1,
                staged: false,
                resolved: false,
                blake3: None,
            }],
        };
        node.shared
            .store
            .enqueue_send_item("q-cancelled-by-peer", &SENDER, &payload, None, crate::now_unix_ms())
            .unwrap();

        let mut events = node.events();
        node.shared.cancel_transfer_from_peer("q-cancelled-by-peer", SENDER).await;
        assert_eq!(
            next_state(&mut events, "q-cancelled-by-peer").await,
            Some(TransferState::Cancelled),
            "peer cancel on queued outgoing item must report Cancelled"
        );
        assert!(
            node.send_queue(Some(SENDER)).unwrap().is_empty(),
            "peer cancel must delete the queued outgoing item from send_queue"
        );
        assert!(node.shared.is_transfer_cancelled(SENDER, "q-cancelled-by-peer"));
        node.shutdown().await;
    }

    // After restarting the node, the cancel still sticks for both outgoing and incoming.
    let restarted = node(&dir).await;
    assert!(restarted.shared.is_transfer_cancelled(SENDER, "q-cancelled-by-peer"));
    let (cancel, _) =
        restarted.shared.ensure_transfer_control("q-cancelled-by-peer", SENDER, Direction::Outgoing);
    assert!(cancel.is_cancelled(), "ensure_transfer_control must not revive a cancelled transfer");
    let partial = part_dir(&restarted, "q-cancelled-by-peer");
    let res = transfer::accept_and_register_incoming(
        &restarted.shared,
        SENDER,
        "q-cancelled-by-peer",
        &partial,
        &[0],
        async { Ok::<(), ()>(()) },
    )
    .await;
    assert_eq!(res.err(), Some(transfer::AcceptIncomingError::Cancelled));
    restarted.shutdown().await;
}

#[tokio::test]
async fn unseen_peer_cancel_and_offline_local_cancel_block_future_offers_and_queue_notification() {
    const OTHER_PEER: DeviceId = DeviceId([0x66; 32]);

    let dir = tempfile::TempDir::new().unwrap();
    {
        let node = node(&dir).await;

        // 1. A cancel arriving before any offer for that ID still sticks.
        node.shared.cancel_transfer_from_peer("early-cancel", SENDER).await;
        let early_dir = part_dir(&node, "early-cancel");
        let res = transfer::accept_and_register_incoming(
            &node.shared,
            SENDER,
            "early-cancel",
            &early_dir,
            &[0],
            async { Ok::<(), ()>(()) },
        )
        .await;
        assert_eq!(res.err(), Some(transfer::AcceptIncomingError::Cancelled));
        // Peer-isolated: another peer using the same ID is unaffected.
        assert!(
            node.shared
                .try_register_incoming_transfer("early-cancel", OTHER_PEER, CancellationToken::new())
                .is_ok()
        );

        // 2. Cancelling an incoming transfer locally while the sender is offline persists
        //    the cancel and queues a pending `files.cancel` notification for reconnect.
        let _ = attempt_ended(&node, "offline-cancel", TransferState::Waiting);
        node.cancel_transfer("offline-cancel");
        assert_eq!(
            node.shared.store.pending_cancel_notifications(&SENDER).unwrap(),
            vec!["offline-cancel".to_owned()]
        );
        node.shutdown().await;
    }

    // After restart, the offline cancel still rejects a resumed offer and still owes `files.cancel`.
    let restarted = node(&dir).await;
    assert_eq!(
        restarted.shared.store.pending_cancel_notifications(&SENDER).unwrap(),
        vec!["offline-cancel".to_owned()]
    );
    let offline_dir = part_dir(&restarted, "offline-cancel");
    let res = transfer::accept_and_register_incoming(
        &restarted.shared,
        SENDER,
        "offline-cancel",
        &offline_dir,
        &[10],
        async { Ok::<(), ()>(()) },
    )
    .await;
    assert_eq!(res.err(), Some(transfer::AcceptIncomingError::Cancelled));
    assert!(gone(&offline_dir).await, "rejecting a cancelled offer removes leftover partials");
    restarted.shutdown().await;
}

#[tokio::test]
async fn only_so_many_cancelled_transfers_of_one_device_are_remembered() {
    let dir = tempfile::TempDir::new().unwrap();
    let node = node(&dir).await;
    let most = crate::store::MAX_CANCELLED_PER_PEER;
    for n in 0..most + 600 {
        node.shared.record_transfer_cancelled(SENDER, &format!("transfer-{n}"), false);
    }
    assert_eq!(node.shared.store.list_cancelled_transfers().unwrap().len(), most);
    assert!(lock(&node.shared.cancelled_transfers).len() <= most + 256);
    assert!(
        node.shared.is_transfer_cancelled(SENDER, &format!("transfer-{}", most + 599)),
        "the newest stay"
    );
    node.shutdown().await;
}
