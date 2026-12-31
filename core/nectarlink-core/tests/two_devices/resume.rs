// SPDX-License-Identifier: MPL-2.0

use super::*;

fn incoming_part_dir(data_dir: &std::path::Path, peer: DeviceId, offer_id: &str) -> std::path::PathBuf {
    let [preferred, fallback] = incoming_staging_roots(data_dir);
    let peer_str = peer.to_string();
    let cand = preferred.join(&peer_str).join(offer_id);
    if cand.exists() {
        cand
    } else {
        let fb = fallback.join(&peer_str).join(offer_id);
        if fb.exists() { fb } else { cand }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn transfers_resume_after_the_receiver_restarts() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();
    let big = data(96 * 1024 * 1024, 3);
    let id = pc.node.send_files(phone_id, vec![outgoing(src.path(), "big.bin", &big)]).await.unwrap();

    // The phone goes away part way through.
    let before = wait_transfer(&mut phone, &id, "receiving", |t| (t.done > 0).then_some(t.done)).await;
    phone.node.shutdown().await;
    let TestDevice { node, dir, .. } = phone;
    drop(node);
    let part_path = incoming_part_dir(dir.path(), pc_id, &id).join("0.part");
    let interrupted = std::fs::metadata(&part_path).unwrap().len();
    assert!(interrupted >= before && interrupted < big.len() as u64, "{interrupted} of {}", big.len());
    wait_transfer(&mut pc, &id, "waiting for the phone", |t| {
        (t.state == TransferState::Waiting).then_some(())
    })
    .await;

    // Back again: the transfer continues where it stopped.
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    let resumed_at =
        wait_transfer(&mut phone, &id, "resumed", |t| (t.state == TransferState::Running).then_some(t.done))
            .await;
    assert!(resumed_at >= interrupted, "resumed at {resumed_at}, had {interrupted}");
    let received = wait_transfer(&mut phone, &id, "received", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), big);
    wait_transfer(&mut pc, &id, "sent", saved).await;
    let _ = pc_id;
}

#[tokio::test(flavor = "multi_thread")]
async fn transfer_blake3_integrity_verified_and_mismatch_keeps_partial() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();

    // 1. A transfer whose bytes are altered on the sender after the offer hash is computed
    //    must fail with TransferFailure::Integrity on both sides and keep the .part file.
    let payload = data(48 * 1024 * 1024, 42);
    let src_path = src.path().join("corrupt_me.bin");
    std::fs::write(&src_path, &payload).unwrap();

    let id = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "corrupt_me.bin".into(),
                folder: None,
                source: FileSource::Path(src_path.clone()),
            }],
        )
        .await
        .unwrap();

    // Paused as soon as it runs: the offer and its hash are sent by then, and
    // waiting for the first progress report lets an optimized build finish
    // all 48 MB before it comes.
    wait_transfer(&mut pc, &id, "sending before pause", |t| {
        (t.state == TransferState::Running).then_some(())
    })
    .await;
    pc.node.pause_transfer(&id);
    wait_transfer(&mut pc, &id, "sender paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    wait_transfer(&mut phone, &id, "receiver paused", |t| (t.state == TransferState::Paused).then_some(()))
        .await;

    // Flip the last byte of the source file while paused so the remaining stream bytes
    // no longer match the BLAKE3 digest in the offer.
    let mut corrupted = payload.clone();
    let last = corrupted.len() - 1;
    corrupted[last] ^= 0xFF;
    std::fs::write(&src_path, &corrupted).unwrap();

    pc.node.resume_transfer(&id);

    let phone_state = wait_transfer(&mut phone, &id, "receiver integrity failure", |t| {
        t.state.is_finished().then(|| t.state.clone())
    })
    .await;
    let pc_state = wait_transfer(&mut pc, &id, "sender integrity failure", |t| {
        t.state.is_finished().then(|| t.state.clone())
    })
    .await;
    assert_eq!(phone_state, TransferState::Failed(TransferFailure::Integrity));
    assert_eq!(pc_state, TransferState::Failed(TransferFailure::Integrity));

    // The partial file is kept in staging (<save_to>/.nectarlink-incoming or fallback) and NOT moved to received/.
    let part_path = incoming_part_dir(phone.dir.path(), pc_id, &id).join("0.part");
    assert!(part_path.exists(), "partial .part file must be kept on integrity failure");
    assert!(!phone.dir.path().join("received").join("corrupt_me.bin").exists());

    // 2. Restore the valid bytes and send again: normal BLAKE3 verification succeeds.
    std::fs::write(&src_path, &payload).unwrap();
    let id2 = pc
        .node
        .send_files(
            phone_id,
            vec![OutgoingFile {
                name: "corrupt_me.bin".into(),
                folder: None,
                source: FileSource::Path(src_path),
            }],
        )
        .await
        .unwrap();
    let received = wait_transfer(&mut phone, &id2, "valid transfer received", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), payload);
    wait_transfer(&mut pc, &id2, "valid transfer sent", saved).await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn transfer_manual_pause_and_resume_both_sides() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();

    let big = data(64 * 1024 * 1024, 77);
    let id = pc.node.send_files(phone_id, vec![outgoing(src.path(), "movie.bin", &big)]).await.unwrap();

    // 1. Pause from the sender (PC) as soon as it runs: an optimized build can
    //    send all 64 MB before the first progress report.
    wait_transfer(&mut phone, &id, "receiving initial", |t| {
        (t.state == TransferState::Running).then_some(())
    })
    .await;
    pc.node.pause_transfer(&id);

    wait_transfer(&mut pc, &id, "pc paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    wait_transfer(&mut phone, &id, "phone paused", |t| (t.state == TransferState::Paused).then_some(()))
        .await;

    let part_path = incoming_part_dir(phone.dir.path(), pc_id, &id).join("0.part");
    assert!(part_path.exists(), "partial file kept while paused");

    // 2. Resume from the sender (PC), then pause from the receiver (phone), then resume from the receiver.
    pc.node.resume_transfer(&id);
    wait_transfer(&mut phone, &id, "phone running after sender resume", |t| {
        (t.state == TransferState::Running).then_some(())
    })
    .await;

    phone.node.pause_transfer(&id);
    let has = wait_transfer(&mut phone, &id, "phone paused by receiver", |t| {
        (t.state == TransferState::Paused).then_some(t.done)
    })
    .await;
    wait_transfer(&mut pc, &id, "the pc shows what the phone has", |t| {
        (t.state == TransferState::Paused && t.done == has).then_some(())
    })
    .await;

    phone.node.resume_transfer(&id);
    let received = wait_transfer(&mut phone, &id, "received after receiver resume", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), big);
    wait_transfer(&mut pc, &id, "sent after receiver resume", saved).await;

    // 3. Pause a transfer and cancel it while paused from the receiver: partial files are cleaned up
    //    and both sides transition to Cancelled.
    let id2 =
        pc.node.send_files(phone_id, vec![outgoing(src.path(), "cancel_paused.bin", &big)]).await.unwrap();
    wait_transfer(&mut phone, &id2, "receiving second", |t| {
        (t.state == TransferState::Running).then_some(())
    })
    .await;
    phone.node.pause_transfer(&id2);
    wait_transfer(&mut phone, &id2, "phone paused second", |t| {
        (t.state == TransferState::Paused).then_some(())
    })
    .await;
    wait_transfer(&mut pc, &id2, "pc paused second", |t| (t.state == TransferState::Paused).then_some(()))
        .await;

    phone.node.cancel_transfer(&id2);
    let phone_end = wait_transfer(&mut phone, &id2, "phone cancelled from pause", |t| {
        t.state.is_finished().then(|| t.state.clone())
    })
    .await;
    let pc_end = wait_transfer(&mut pc, &id2, "pc cancelled from pause", |t| {
        t.state.is_finished().then(|| t.state.clone())
    })
    .await;
    assert_eq!((phone_end, pc_end), (TransferState::Cancelled, TransferState::Cancelled));
    for root in incoming_staging_roots(phone.dir.path()) {
        let part_dir2 = root.join(pc_id.to_string()).join(&id2);
        assert!(!part_dir2.exists(), "cancelled paused transfer removes incoming directory");
    }

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// The receiver's resume travels on the control stream and its pause as the
/// transfer stream's reset, so the resume can reach the sender first. The
/// sender then mustn't stay paused once the reset comes in.
#[tokio::test(flavor = "multi_thread")]
async fn a_resume_that_overtakes_its_pause_still_resumes() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let src = tempfile::tempdir().unwrap();

    let big = data(64 * 1024 * 1024, 91);
    let id = pc.node.send_files(phone_id, vec![outgoing(src.path(), "overtaken.bin", &big)]).await.unwrap();
    wait_transfer(&mut phone, &id, "receiving", |t| (t.state == TransferState::Running).then_some(())).await;

    // In arrival order at the PC: the resume, then the pause.
    phone.node.resume_transfer(&id);
    // Apart, so the two reach the PC in that order.
    tokio::time::sleep(Duration::from_millis(50)).await;
    phone.node.pause_transfer(&id);

    let received = wait_transfer(&mut phone, &id, "received despite the late pause", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), big);
    wait_transfer(&mut pc, &id, "sent despite the late pause", saved).await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A sender that's gone (#1055): the receiver's row still ends on Cancel,
/// whether it stopped paused (and a resume went unanswered) or waiting.
#[tokio::test(flavor = "multi_thread")]
async fn an_incoming_row_ends_on_cancel_once_the_sender_is_gone() {
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let src = tempfile::tempdir().unwrap();
    let big = data(64 * 1024 * 1024, 93);

    // Paused by the sender, which then goes away.
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let paused = pc.node.send_files(phone_id, vec![outgoing(src.path(), "paused.bin", &big)]).await.unwrap();
    wait_transfer(&mut phone, &paused, "receiving", |t| (t.state == TransferState::Running).then_some(()))
        .await;
    pc.node.pause_transfer(&paused);
    wait_transfer(&mut phone, &paused, "paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    pc.node.shutdown().await;
    drop(pc);
    phone.node.resume_transfer(&paused);
    // The resume goes out to a sender that is gone and gets no answer.
    tokio::time::sleep(Duration::from_millis(300)).await;
    phone.node.cancel_transfer(&paused);
    wait_transfer(&mut phone, &paused, "cancelled from pause", |t| {
        (t.state == TransferState::Cancelled).then_some(())
    })
    .await;
    let part_dirs: Vec<_> = incoming_staging_roots(phone.dir.path())
        .into_iter()
        .map(|root| root.join(pc_id.to_string()).join(&paused))
        .collect();
    for _ in 0..100 {
        if part_dirs.iter().all(|d| !d.exists()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(part_dirs.iter().all(|d| !d.exists()), "what arrived is removed");

    // The sender goes away mid-transfer: the receiver waits for it.
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    pair_qr(&mut pc, &mut phone).await;
    let waiting =
        pc.node.send_files(phone_id, vec![outgoing(src.path(), "waiting.bin", &big)]).await.unwrap();
    wait_transfer(&mut phone, &waiting, "receiving", |t| (t.state == TransferState::Running).then_some(()))
        .await;
    pc.node.shutdown().await;
    drop(pc);
    let stopped = wait_transfer(&mut phone, &waiting, "stopped", |t| {
        (t.state != TransferState::Running).then(|| t.state.clone())
    })
    .await;
    assert_eq!(stopped, TransferState::Waiting);
    phone.node.cancel_transfer(&waiting);
    wait_transfer(&mut phone, &waiting, "cancelled while waiting", |t| {
        (t.state == TransferState::Cancelled).then_some(())
    })
    .await;

    phone.node.shutdown().await;
}

/// A pause that lands after the receiver saved everything, but before its sender
/// heard so: resuming only confirms it, and nothing is sent or saved again.
#[tokio::test(flavor = "multi_thread")]
async fn a_pause_just_as_a_transfer_ends_does_not_send_it_twice() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let src = tempfile::tempdir().unwrap();
    let files = vec![
        outgoing(src.path(), "one.bin", &data(3 * 1024 * 1024, 5)),
        outgoing(src.path(), "two.bin", &data(4096, 6)),
    ];

    let mut hold = phone.node.hold_at("files.saved");
    let id = pc.node.send_files(phone_id, files).await.unwrap();
    with_timeout("saved", hold.reached()).await;
    pc.node.pause_transfer(&id);
    wait_transfer(&mut pc, &id, "paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    hold.release();
    let received = wait_transfer(&mut phone, &id, "received", saved).await;
    assert_eq!(received.len(), 2);

    pc.node.resume_transfer(&id);
    wait_transfer(&mut pc, &id, "sent", saved).await;
    let mut names: Vec<String> = std::fs::read_dir(received[0].parent().unwrap())
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".bin"))
        .collect();
    names.sort();
    assert_eq!(names, ["one.bin", "two.bin"], "nothing was saved a second time");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// The connection drops just as a sender asks whether the other device has all of a send already,
/// as when two connections cross after a restart: it asks again on the next one, and sends nothing
/// anew without an answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_that_cant_find_out_whether_its_there_asks_again() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();
    let files = vec![
        outgoing(src.path(), "one.bin", &data(3 * 1024 * 1024, 5)),
        outgoing(src.path(), "two.bin", &data(4096, 6)),
    ];

    // Saved over there, and the answer is lost.
    let mut hold = phone.node.hold_at("files.saved");
    let id = pc.node.send_files(phone_id, files).await.unwrap();
    with_timeout("saved", hold.reached()).await;
    pc.node.pause_transfer(&id);
    wait_transfer(&mut pc, &id, "paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    hold.release();
    let received = wait_transfer(&mut phone, &id, "received", saved).await;
    let pc_dir = pc.dir;
    pc.node.shutdown().await;
    std::fs::write(src.path().join("two.bin"), b"edited since").unwrap();

    let mut asked = phone.node.hold_at("files.saved_before");
    let mut pc = start_in(pc_dir, "Desktop", DeviceKind::Desktop).await;
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    phone.node.add_known_addrs(pc_id, &pc.node.direct_addrs().await);
    pc.node.resume_transfer(&id);
    with_timeout("the question", asked.reached()).await;
    phone.node.set_reconnect(pc_id, false).unwrap();
    eventually("the connection over", || pc.node.session_epoch(&phone_id).is_none()).await;
    asked.release();
    phone.node.set_reconnect(pc_id, true).unwrap();

    wait_transfer(&mut pc, &id, "known to be there", saved).await;
    eventually("nothing left to send", || pc.node.send_queue(None).unwrap().is_empty()).await;
    let mut names: Vec<String> = std::fs::read_dir(received[0].parent().unwrap())
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".bin"))
        .collect();
    names.sort();
    assert_eq!(names, ["one.bin", "two.bin"], "each is there once");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// A paused send stays paused when the app starts again, and shows it before the other device is
/// there. It holds up no other, and goes on where it was once either device resumes it.
#[tokio::test(flavor = "multi_thread")]
async fn a_paused_send_stays_paused_after_a_restart() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();
    let big = data(64 * 1024 * 1024, 23);
    let paused = pc.node.send_files(phone_id, vec![outgoing(src.path(), "big.bin", &big)]).await.unwrap();
    wait_transfer(&mut phone, &paused, "receiving", |t| (t.state == TransferState::Running).then_some(()))
        .await;
    pc.node.pause_transfer(&paused);
    wait_transfer(&mut phone, &paused, "paused", |t| (t.state == TransferState::Paused).then_some(())).await;

    let pc_dir = pc.dir;
    pc.node.shutdown().await;
    let mut pc = start_in(pc_dir, "Desktop", DeviceKind::Desktop).await;
    wait_transfer(&mut pc, &paused, "shown as paused", |t| (t.state == TransferState::Paused).then_some(()))
        .await;
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    phone.node.add_known_addrs(pc_id, &pc.node.direct_addrs().await);
    // The one after it goes, so the queue came past the paused one.
    let next = pc.node.send_files(phone_id, vec![outgoing(src.path(), "small.txt", b"now")]).await.unwrap();
    wait_transfer(&mut phone, &next, "the next one", saved).await;
    let left: Vec<String> = pc.node.send_queue(None).unwrap().into_iter().map(|item| item.id).collect();
    assert!(left.contains(&paused), "it goes only when it's resumed");

    phone.node.resume_transfer(&paused);
    let received = wait_transfer(&mut phone, &paused, "resumed over there", saved).await;
    assert!(std::fs::read(&received[0]).unwrap() == big, "whole");
    eventually("nothing left", || pc.node.send_queue(None).unwrap().is_empty()).await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// Pause and resume show at once for a send whose device is away, and hold once it's back.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_that_waits_for_its_device_can_be_paused() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    let src = tempfile::tempdir().unwrap();
    let phone_dir = phone.dir;
    phone.node.shutdown().await;
    eventually("the phone away", || pc.node.session_epoch(&phone_id).is_none()).await;

    let paused = pc.node.send_files(phone_id, vec![outgoing(src.path(), "one.txt", b"1")]).await.unwrap();
    pc.node.pause_transfer(&paused);
    wait_transfer(&mut pc, &paused, "paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    pc.node.resume_transfer(&paused);
    wait_transfer(&mut pc, &paused, "waiting", |t| (t.state == TransferState::Waiting).then_some(())).await;
    pc.node.pause_transfer(&paused);
    let next = pc.node.send_files(phone_id, vec![outgoing(src.path(), "two.txt", b"2")]).await.unwrap();

    let mut phone = start_in(phone_dir, "Pixel", DeviceKind::Phone).await;
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    phone.node.add_known_addrs(pc_id, &pc.node.direct_addrs().await);
    wait_transfer(&mut phone, &next, "the next one", saved).await;
    let left: Vec<String> = pc.node.send_queue(None).unwrap().into_iter().map(|item| item.id).collect();
    assert!(left.contains(&paused), "still paused");
    pc.node.resume_transfer(&paused);
    wait_transfer(&mut phone, &paused, "resumed", saved).await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// The files of a send are saved over there, the answer is lost, and one of them is edited: they
/// aren't sent a second time. One that only went in part goes once, as it is by then, and nobody is
/// told that it was cancelled.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_whose_files_changed_after_it_began_arrives_once() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let src = tempfile::tempdir().unwrap();

    let files = vec![
        outgoing(src.path(), "one.bin", &data(3 * 1024 * 1024, 5)),
        outgoing(src.path(), "two.bin", &data(4096, 6)),
    ];
    let mut hold = phone.node.hold_at("files.saved");
    let whole = pc.node.send_files(phone_id, files).await.unwrap();
    with_timeout("saved", hold.reached()).await;
    pc.node.pause_transfer(&whole);
    wait_transfer(&mut pc, &whole, "paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    hold.release();
    let received = wait_transfer(&mut phone, &whole, "received", saved).await;

    // Part of this one is over there. The paused one before it doesn't hold it up.
    let part = pc
        .node
        .send_files(phone_id, vec![outgoing(src.path(), "part.bin", &data(96 * 1024 * 1024, 3))])
        .await
        .unwrap();
    wait_transfer(&mut pc, &part, "sending", |t| (t.state == TransferState::Running).then_some(())).await;
    pc.node.pause_transfer(&part);
    wait_transfer(&mut pc, &part, "paused", |t| (t.state == TransferState::Paused).then_some(())).await;

    let pc_dir = pc.dir;
    pc.node.shutdown().await;
    std::fs::write(src.path().join("two.bin"), b"edited since").unwrap();
    let now = data(1024 * 1024 + 9, 11);
    std::fs::write(src.path().join("part.bin"), &now).unwrap();

    let mut pc = start_in(pc_dir, "Desktop", DeviceKind::Desktop).await;
    pc.node.add_known_addrs(phone_id, &phone.node.direct_addrs().await);
    phone.node.add_known_addrs(pc.node.device_id(), &pc.node.direct_addrs().await);
    pc.node.resume_transfer(&whole);
    pc.node.resume_transfer(&part);
    // Not by their events: one can be over there before this listens.
    eventually("both over there", || pc.node.send_queue(None).unwrap().is_empty()).await;
    loop {
        match pc.events.try_recv() {
            Ok(NodeEvent::Transfer(t)) if t.direction == Direction::Outgoing => {
                assert!(t.id == whole || t.id == part, "the sends keep their IDs");
                let ended_badly = matches!(t.state, TransferState::Failed(_) | TransferState::Cancelled);
                assert!(!ended_badly, "{:?}: {:?}", t.names, t.state);
            }
            Ok(_) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
            Err(_) => break,
        }
    }
    // The sender takes it out of its queue once the other one said it has it all saved.
    let inbox = received[0].parent().unwrap();
    let mut names: Vec<String> = std::fs::read_dir(inbox)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".bin"))
        .collect();
    names.sort();
    assert_eq!(names, ["one.bin", "part.bin", "two.bin"], "each is there once");
    assert!(std::fs::read(inbox.join("part.bin")).unwrap() == now, "as it is now");
    assert_eq!(std::fs::metadata(inbox.join("two.bin")).unwrap().len(), 4096, "as it was sent");

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

/// While a send is paused, by either side, the ones after it go. Resumed, it goes on where it was,
/// and one resumed while another is on its way waits for that.
#[tokio::test(flavor = "multi_thread")]
async fn a_paused_send_lets_the_next_ones_go() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();
    let src = tempfile::tempdir().unwrap();

    let big = data(64 * 1024 * 1024, 21);
    let first = pc.node.send_files(phone_id, vec![outgoing(src.path(), "big.bin", &big)]).await.unwrap();
    wait_transfer(&mut phone, &first, "receiving", |t| (t.state == TransferState::Running).then_some(()))
        .await;
    pc.node.pause_transfer(&first);
    wait_transfer(&mut pc, &first, "paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    let second = pc.node.send_files(phone_id, vec![outgoing(src.path(), "small.txt", b"now")]).await.unwrap();
    let received = wait_transfer(&mut phone, &second, "the next one", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), b"now");
    let left: Vec<String> = pc.node.send_queue(None).unwrap().into_iter().map(|item| item.id).collect();
    assert!(left.contains(&first), "still paused");

    // The third is on its way until the phone's answer is let go.
    let mut hold = phone.node.hold_at("files.saved");
    let third = pc.node.send_files(phone_id, vec![outgoing(src.path(), "third.txt", b"3")]).await.unwrap();
    with_timeout("the third one saved", hold.reached()).await;
    pc.node.resume_transfer(&first);
    let state = wait_transfer(&mut pc, &first, "resumed", |t| {
        (t.state != TransferState::Paused).then(|| t.state.clone())
    })
    .await;
    assert_eq!(state, TransferState::Waiting, "one after another");
    hold.release();
    wait_transfer(&mut pc, &third, "the third one sent", saved).await;
    let received = wait_transfer(&mut phone, &first, "the first one", saved).await;
    assert!(std::fs::read(&received[0]).unwrap() == big, "whole");
    eventually("nothing left", || pc.node.send_queue(None).unwrap().is_empty()).await;

    // Cancelled while it's paused, it's gone, and the lane goes on.
    let gone = pc.node.send_files(phone_id, vec![outgoing(src.path(), "gone.bin", &big)]).await.unwrap();
    wait_transfer(&mut pc, &gone, "sending", |t| (t.state == TransferState::Running).then_some(())).await;
    pc.node.pause_transfer(&gone);
    wait_transfer(&mut pc, &gone, "paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    pc.node.cancel_transfer(&gone);
    let last = pc.node.send_files(phone_id, vec![outgoing(src.path(), "last.txt", b"last")]).await.unwrap();
    wait_transfer(&mut phone, &last, "the last one", saved).await;
    eventually("nothing left", || pc.node.send_queue(None).unwrap().is_empty()).await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}
