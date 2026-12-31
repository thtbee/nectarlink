// SPDX-License-Identifier: MPL-2.0

//! Files another app opened for this one, which has no way to open them again.

use super::*;

/// A file that's only reachable through the handle: its name is gone.
fn only_open(name: &str, contents: &[u8]) -> OutgoingFile {
    use std::io::Write;
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(contents).unwrap();
    OutgoingFile { name: name.into(), folder: None, source: FileSource::File(file) }
}

fn copies(sender: &TestDevice, id: &str) -> Vec<Vec<u8>> {
    std::fs::read_dir(sender.dir.path().join("queue_staging").join(id))
        .into_iter()
        .flatten()
        .map(|entry| std::fs::read(entry.unwrap().path()).unwrap())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_file_is_sent_at_once_and_copied_when_it_is_paused() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    // Nothing in the way: sent from the open file.
    let small = data(3 * 1024 * 1024, 5);
    let id = phone.node.send_files(pc_id, vec![only_open("small.bin", &small)]).await.unwrap();
    assert!(copies(&phone, &id).is_empty(), "no copy of a file that goes at once");
    let received = wait_transfer(&mut pc, &id, "received", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), small);
    wait_transfer(&mut phone, &id, "sent", saved).await;

    // Paused part way: copied, and the rest goes from the copy.
    let big = data(64 * 1024 * 1024, 6);
    let id = phone.node.send_files(pc_id, vec![only_open("big.bin", &big)]).await.unwrap();
    wait_transfer(&mut phone, &id, "running", |t| (t.state == TransferState::Running).then_some(())).await;
    phone.node.pause_transfer(&id);
    wait_transfer(&mut phone, &id, "paused", |t| (t.state == TransferState::Paused).then_some(())).await;
    eventually("the copy of a paused file", || copies(&phone, &id) == [big.clone()]).await;

    // Another one waits behind it: copied at once.
    let next = phone.node.send_files(pc_id, vec![only_open("next.bin", &small)]).await.unwrap();
    assert_eq!(copies(&phone, &next), std::slice::from_ref(&small));

    phone.node.resume_transfer(&id);
    let received = wait_transfer(&mut pc, &id, "received after the pause", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), big);
    let received = wait_transfer(&mut pc, &next, "the next one", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), small);
    wait_transfer(&mut phone, &next, "the next one sent", saved).await;
    eventually("no copies left", || copies(&phone, &id).is_empty() && copies(&phone, &next).is_empty()).await;

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_file_is_copied_when_the_connection_drops() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    let big = data(96 * 1024 * 1024, 7);
    let id = phone.node.send_files(pc_id, vec![only_open("big.bin", &big)]).await.unwrap();
    wait_transfer(&mut pc, &id, "receiving", |t| (t.done > 0).then_some(())).await;
    pc.node.shutdown().await;
    let TestDevice { node, dir, .. } = pc;
    drop(node);
    eventually("the copy of a file that has to wait", || copies(&phone, &id) == [big.clone()]).await;

    // The copy outlives the app: only it can finish the transfer now.
    phone.node.shutdown().await;
    let TestDevice { node, dir: phone_dir, .. } = phone;
    drop(node);
    let mut pc = start_in(dir, "Desktop", DeviceKind::Desktop).await;
    let phone = start_in(phone_dir, "Pixel", DeviceKind::Phone).await;
    let received = wait_transfer(&mut pc, &id, "received after both restarted", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), big);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn of_two_open_files_shared_at_once_the_one_that_waits_is_copied() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    // The first one isn't done until the PC says so. A pause would let the second one go.
    let mut hold = pc.node.hold_at("files.saved");
    // Neither is in the queue yet when the other looks whether anything is ahead of it.
    let contents = [data(64 * 1024 * 1024, 10), data(64 * 1024 * 1024, 11)];
    let (a, b) = tokio::join!(
        phone.node.send_files(pc_id, vec![only_open("a.bin", &contents[0])]),
        phone.node.send_files(pc_id, vec![only_open("b.bin", &contents[1])]),
    );
    let ids = [a.unwrap(), b.unwrap()];
    let first = phone.node.send_queue(Some(pc_id)).unwrap()[0].id.clone();
    let (first, second) = if ids[0] == first { (0, 1) } else { (1, 0) };
    with_timeout("the first one saved", hold.reached()).await;
    eventually("the copy of the one that waits", || {
        copies(&phone, &ids[second]) == std::slice::from_ref(&contents[second])
    })
    .await;

    hold.release();
    for i in [first, second] {
        // 64 MB takes a busy machine a while.
        let what = format!("{} received", ["a.bin", "b.bin"][i]);
        let received = wait_for_within(&mut pc, &what, Duration::from_secs(60), |e| match e {
            NodeEvent::Transfer(t) if t.id == ids[i] => saved(t),
            _ => None,
        })
        .await;
        assert!(std::fs::read(&received[0]).unwrap() == contents[i]);
    }

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pipe_is_copied_first() {
    use std::io::Write;
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;

    let contents = data(2 * 1024 * 1024, 8);
    let (reader, mut writer) = std::io::pipe().unwrap();
    let to_write = contents.clone();
    let writing = std::thread::spawn(move || writer.write_all(&to_write));
    let pipe = std::fs::File::from(std::os::fd::OwnedFd::from(reader));
    let id = phone
        .node
        .send_files(
            pc.node.device_id(),
            vec![OutgoingFile { name: "pipe.bin".into(), folder: None, source: FileSource::File(pipe) }],
        )
        .await
        .unwrap();
    writing.join().unwrap().unwrap();
    let received = wait_transfer(&mut pc, &id, "received", saved).await;
    assert_eq!(std::fs::read(&received[0]).unwrap(), contents);

    pc.node.shutdown().await;
    phone.node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_file_that_went_with_the_app_has_to_be_shared_again() {
    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();

    let big = data(96 * 1024 * 1024, 9);
    let id = phone.node.send_files(pc_id, vec![only_open("big.bin", &big)]).await.unwrap();
    wait_transfer(&mut pc, &id, "receiving", |t| (t.done > 0).then_some(())).await;
    // Ended in the middle, before anything had to wait.
    phone.node.shutdown().await;
    let TestDevice { node, dir, .. } = phone;
    drop(node);
    pc.node.shutdown().await;
    let _ = std::fs::remove_dir_all(dir.path().join("queue_staging"));

    // Said at the next start, also with the PC away, and again when it's tried again.
    let mut phone = start_in(dir, "Pixel", DeviceKind::Phone).await;
    phone.node.fail_lost_sends().unwrap();
    let lost = |t: &Transfer| (t.state == TransferState::Failed(TransferFailure::ShareAgain)).then_some(());
    wait_transfer(&mut phone, &id, "lost", lost).await;
    let status = |phone: &TestDevice| phone.node.send_queue(Some(pc_id)).unwrap()[0].status.clone();
    assert!(matches!(status(&phone), nectarlink_core::QueueStatus::Failed { .. }), "{:?}", status(&phone));
    assert!(phone.node.retry_queue_item(&id).unwrap());
    wait_transfer(&mut phone, &id, "still lost", lost).await;
    assert!(matches!(status(&phone), nectarlink_core::QueueStatus::Failed { .. }), "{:?}", status(&phone));

    phone.node.shutdown().await;
}
