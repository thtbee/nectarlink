// SPDX-License-Identifier: MPL-2.0

use nectarlink_core::{CancellationToken, StorageFetchOptions, StorageFetchProgress};

use super::*;

/// A phone the PC allows browses its shared folders: the toggles named
/// `storage` (on the PC: browse that phone; on the phone: let that PC browse
/// it) don't stand in the way, whichever way they are set.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_browses_a_pcs_shared_folders() {
    use nectarlink_core::{FolderStorage, STORAGE_MOUNT, STORAGE_READ, STORAGE_WRITE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT, STORAGE_READ]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_WRITE]).await;
    let shared = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(shared.path().join("Downloads")).unwrap();
    std::fs::write(shared.path().join("Downloads/report.pdf"), b"pdf").unwrap();
    *pc.platform.storage.lock().unwrap() = Some(FolderStorage::new(shared.path()));

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    pc.node.set_device_toggle(phone_id, "pc_folders", true).unwrap();
    for (pc_toggle, phone_toggle) in [(None, None), (Some(false), Some(false)), (Some(true), Some(true))] {
        if let Some(on) = pc_toggle {
            pc.node.set_device_toggle(phone_id, "storage", on).unwrap();
        }
        if let Some(on) = phone_toggle {
            phone.node.set_device_toggle(pc_id, "storage", on).unwrap();
        }
        let root = with_timeout("list the PC", phone.node.storage_list(pc_id, "")).await.unwrap();
        assert_eq!(root.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Downloads"], "{pc_toggle:?}");
        let files =
            with_timeout("list Downloads", phone.node.storage_list(pc_id, "Downloads")).await.unwrap();
        assert_eq!(files.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["report.pdf"]);
    }

    // A PC that doesn't share its folders says no.
    *pc.platform.storage.lock().unwrap() = None;
    assert!(phone.node.storage_list(pc_id, "").await.is_err());
}

/// A file that turns out shorter than the phone said, or can't be read to its
/// end, breaks the stream off: the reader never takes the part for the file.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_that_breaks_off_isnt_taken_for_a_whole_file() {
    use nectarlink_core::{FolderStorage, STORAGE_MOUNT, STORAGE_READ};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ]).await;
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("a.bin"), vec![7u8; 40]).unwrap();
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(root.path()));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();

    phone.platform.storage_missing.store(60, std::sync::atomic::Ordering::Relaxed);
    // The reset can overtake what was sent, the answer with the length too.
    let opened = with_timeout("open", pc.node.storage_read_stream(phone_id, "a.bin", 0, None)).await;
    if let Ok((meta, mut recv)) = opened {
        assert_eq!(meta.length, 100);
        let ended = loop {
            match with_timeout("read", recv.read_chunk(64 * 1024)).await {
                Ok(Some(_)) => {}
                Ok(None) => break "as a whole file",
                Err(_) => break "broken off",
            }
        };
        assert_eq!(ended, "broken off");
    }
    assert!(pc.node.storage_read(phone_id, "a.bin", 0, None).await.is_err());

    phone.platform.storage_missing.store(0, std::sync::atomic::Ordering::Relaxed);
    let (_, bytes) = with_timeout("whole", pc.node.storage_read(phone_id, "a.bin", 0, None)).await.unwrap();
    assert_eq!(bytes.len(), 40);
}

/// The cable is pulled in the middle of a file and only mobile data is left: the rest stays on
/// the phone while "Remote PC file access" is off, and goes on when Wi-Fi is back or it's on.
#[tokio::test(flavor = "multi_thread")]
async fn the_rest_of_a_file_doesnt_go_over_mobile_data() {
    use nectarlink_core::{FolderStorage, STORAGE_MOUNT, STORAGE_READ};
    // More than the connection holds on its way.
    const SIZE: u64 = 256 << 20;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ]).await;
    let root = tempfile::tempdir().unwrap();
    std::fs::File::create(root.path().join("video.mp4")).unwrap().set_len(SIZE).unwrap();
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(root.path()));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();

    // How much of the file came, and whether that was all.
    let read_with = async |then: &dyn Fn()| {
        let opened = pc.node.storage_read_stream(phone_id, "video.mp4", 0, None).await;
        let (_, mut recv) = opened.unwrap();
        let mut got = recv.read_chunk(64 * 1024).await.unwrap().unwrap().len() as u64;
        phone.node.storage_as_if_relayed(true);
        then();
        let whole = loop {
            match recv.read_chunk(64 * 1024).await {
                Ok(Some(chunk)) => got += chunk.len() as u64,
                Ok(None) => break true,
                Err(_) => break false,
            }
        };
        phone.node.storage_as_if_relayed(false);
        (got, whole)
    };
    let limit = Duration::from_secs(90);

    let (got, whole) = tokio::time::timeout(limit, read_with(&|| ())).await.expect("it ends");
    assert!(!whole && got < SIZE, "{got} bytes came");

    let node = phone.node.clone();
    let wifi_back = move || {
        let node = node.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            node.storage_as_if_relayed(false);
        });
    };
    let came = tokio::time::timeout(limit, read_with(&wifi_back)).await.expect("it goes on");
    assert_eq!(came, (SIZE, true));

    phone.node.set_device_toggle(pc_id, "remote_files", true).unwrap();
    let came = tokio::time::timeout(limit, read_with(&|| ())).await.expect("it goes on");
    assert_eq!(came, (SIZE, true));
}

/// A whole file, or nothing at the place it was to go.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_downloads_a_pcs_file_whole() {
    use nectarlink_core::{FolderStorage, STORAGE_READ};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_READ]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let shared = tempfile::tempdir().unwrap();
    let payload = data(3 * 1024 * 1024 + 17, 5);
    std::fs::write(shared.path().join("big.bin"), &payload).unwrap();
    std::fs::write(shared.path().join("empty.txt"), b"").unwrap();
    *pc.platform.storage.lock().unwrap() = Some(FolderStorage::new(shared.path()));
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    pc.node.set_device_toggle(phone.node.device_id(), "pc_folders", true).unwrap();

    let into = tempfile::tempdir().unwrap();
    let dest = into.path().join("new folder").join("big.bin");
    with_timeout("download", phone.node.storage_download(pc_id, "big.bin", dest.clone())).await.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), payload);
    let empty = into.path().join("empty.txt");
    with_timeout("empty", phone.node.storage_download(pc_id, "empty.txt", empty.clone())).await.unwrap();
    assert_eq!(std::fs::read(&empty).unwrap(), b"");

    let missing = into.path().join("missing.bin");
    assert!(phone.node.storage_download(pc_id, "missing.bin", missing.clone()).await.is_err());
    assert!(!missing.exists());
    pc.platform.storage_missing.store(60, std::sync::atomic::Ordering::Relaxed);
    let cut = into.path().join("cut.bin");
    assert!(phone.node.storage_download(pc_id, "big.bin", cut.clone()).await.is_err());
    assert!(!cut.exists(), "no part of a file is left as the file");
    // One that's there stays as it was.
    assert!(phone.node.storage_download(pc_id, "big.bin", empty.clone()).await.is_err());
    assert_eq!(std::fs::read(&empty).unwrap(), b"");
    pc.platform.storage_missing.store(0, std::sync::atomic::Ordering::Relaxed);

    // The connection drops in the middle: it goes on, and takes the old one's place.
    std::fs::write(shared.path().join("big.bin"), data(40 * 1024 * 1024 + 17, 6)).unwrap();
    let phone_id = phone.node.device_id();
    let mut hold = phone.node.hold_at("fetch.read");
    let drops = async {
        with_timeout("some of it is here", hold.reached()).await;
        pc.node.set_reconnect(phone_id, false).unwrap();
        eventually("offline", || phone.node.session_epoch(&pc_id).is_none()).await;
        hold.release();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(std::fs::read(&dest).unwrap(), payload, "the old one is there meanwhile");
        pc.node.set_reconnect(phone_id, true).unwrap();
    };
    let (came, ()) = tokio::join!(phone.node.storage_download(pc_id, "big.bin", dest.clone()), drops);
    assert_eq!(came.unwrap().size, 40 * 1024 * 1024 + 17);
    assert!(same_files(&shared.path().join("big.bin"), &dest));
    let beside = std::fs::read_dir(dest.parent().unwrap()).unwrap().count();
    assert_eq!(beside, 1, "no part of one is left");
}

/// Each device needs its own switch on the PC, and the app hears once about
/// one that asked without it.
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_shows_its_folders_only_to_the_devices_switched_on() {
    use nectarlink_core::{FolderStorage, STORAGE_READ};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_READ]).await;
    let mut allowed = device("Pixel", DeviceKind::Phone).await;
    let mut other = device("Tablet", DeviceKind::Tablet).await;
    let shared = tempfile::tempdir().unwrap();
    std::fs::write(shared.path().join("report.pdf"), b"pdf").unwrap();
    *pc.platform.storage.lock().unwrap() = Some(FolderStorage::new(shared.path()));
    pair_qr(&mut pc, &mut allowed).await;
    pair_qr(&mut pc, &mut other).await;
    let (pc_id, allowed_id, other_id) =
        (pc.node.device_id(), allowed.node.device_id(), other.node.device_id());

    pc.node.set_device_toggle(allowed_id, "pc_folders", true).unwrap();
    with_timeout("list the PC", allowed.node.storage_list(pc_id, "")).await.unwrap();
    with_timeout("read a file", allowed.node.storage_read(pc_id, "report.pdf", 0, None)).await.unwrap();

    assert!(matches!(other.node.storage_list(pc_id, "").await, Err(Error::Denied)));
    assert!(matches!(other.node.storage_read(pc_id, "report.pdf", 0, None).await, Err(Error::Denied)));
    wait_for(&mut pc, "a device asked for the folders", |e| match e {
        NodeEvent::StorageRequested { device } if *device == other_id => Some(()),
        _ => None,
    })
    .await;

    // Off again: refused again.
    pc.node.set_device_toggle(allowed_id, "pc_folders", false).unwrap();
    assert!(matches!(allowed.node.storage_list(pc_id, "").await, Err(Error::Denied)));
}

/// A PC's folders can be read, never changed: also when the PC still says it
/// takes files there, as versions up to 0.1.7 do.
#[tokio::test(flavor = "multi_thread")]
async fn a_pcs_shared_folders_are_read_only() {
    use nectarlink_core::{FolderStorage, STORAGE_READ, STORAGE_WRITE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_READ, STORAGE_WRITE]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let shared = tempfile::tempdir().unwrap();
    std::fs::write(shared.path().join("report.pdf"), b"pdf").unwrap();
    *pc.platform.storage.lock().unwrap() = Some(FolderStorage::new(shared.path()));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "pc_folders", true).unwrap();

    let source = shared.path().join("report.pdf");
    let node = &phone.node;
    assert!(matches!(node.storage_write(pc_id, "new.pdf", &source).await, Err(Error::Denied)));
    assert!(matches!(node.storage_write(pc_id, "report.pdf", &source).await, Err(Error::Denied)));
    assert!(matches!(node.storage_mkdir(pc_id, "New").await, Err(Error::Denied)));
    assert!(matches!(node.storage_rename(pc_id, "report.pdf", "b.pdf", true).await, Err(Error::Denied)));
    assert!(matches!(node.storage_delete(pc_id, "report.pdf", true).await, Err(Error::Denied)));

    let left: Vec<_> = std::fs::read_dir(shared.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(left, ["report.pdf"]);
    assert_eq!(std::fs::read(&source).unwrap(), b"pdf");
    let (_, bytes) =
        with_timeout("still readable", node.storage_read(pc_id, "report.pdf", 0, None)).await.unwrap();
    assert_eq!(bytes, b"pdf");
}

/// A folder whose entries don't fit one answer comes back whole, page by
/// page (a camera folder of thousands of photos, say).
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_too_big_for_one_answer_is_listed_whole() {
    use nectarlink_core::{FolderStorage, STORAGE_MOUNT, STORAGE_READ};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT, STORAGE_READ]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ]).await;
    let shared = tempfile::tempdir().unwrap();
    let camera = shared.path().join("Camera");
    std::fs::create_dir_all(&camera).unwrap();
    // Long names, so a few thousand entries pass one frame (1 MiB).
    let count = 8_000;
    for i in 0..count {
        std::fs::write(camera.join(format!("{i:05}-{}.jpg", "x".repeat(140))), b"").unwrap();
    }
    *pc.platform.storage.lock().unwrap() = Some(FolderStorage::new(shared.path()));
    pair_qr(&mut pc, &mut phone).await;
    let pc_id = pc.node.device_id();
    pc.node.set_device_toggle(phone.node.device_id(), "pc_folders", true).unwrap();

    let listed = with_timeout("list a big folder", phone.node.storage_list(pc_id, "Camera")).await.unwrap();
    assert_eq!(listed.len(), count, "every entry, across pages");
    let reads = || pc.platform.storage_lists.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(reads(), 1, "read once for all its pages");
    let mut names: Vec<_> = listed.iter().map(|e| e.name.clone()).collect();
    names.dedup();
    assert_eq!(names.len(), count, "no entry twice");

    // Listed again, it's as it is by then.
    std::fs::write(camera.join("new.jpg"), b"").unwrap();
    let again = with_timeout("list it again", phone.node.storage_list(pc_id, "Camera")).await.unwrap();
    assert_eq!((again.len(), reads()), (count + 1, 2));
}

/// Reading a folder can take longer than a request waits.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_takes_long_to_read_is_waited_for() {
    use nectarlink_core::{FolderStorage, STORAGE_MOUNT, STORAGE_READ};
    use std::sync::atomic::Ordering;

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ]).await;
    let shared = tempfile::tempdir().unwrap();
    std::fs::write(shared.path().join("a.jpg"), b"a").unwrap();
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(shared.path()));
    pair_qr(&mut pc, &mut phone).await;
    phone.node.set_device_toggle(pc.node.device_id(), "storage", true).unwrap();
    phone.platform.storage_list_ms.store(11_000, Ordering::SeqCst);

    let listed = pc.node.storage_list(phone.node.device_id(), "").await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        phone.platform.storage_lists.load(Ordering::SeqCst),
        1,
        "asking again waits for the same read"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pc_storage_changes_are_not_hidden_by_the_pc_browser_toggle() {
    use nectarlink_core::{FolderStorage, STORAGE_READ};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_READ]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let storage_root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(storage_root.path().join("Documents")).unwrap();
    *pc.platform.storage.lock().unwrap() = Some(FolderStorage::new(storage_root.path()));

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // On a PC this toggle means "browse that phone here", not "share this PC's
    // folders" (#862): it stays off while the phone browses the PC.
    assert!(pc.node.device_toggles(phone_id).unwrap().contains(&("storage", false)));
    pc.node.set_device_toggle(phone_id, "pc_folders", true).unwrap();
    with_timeout("list PC root", phone.node.storage_list(pc_id, "")).await.unwrap();
    pc.node.storage_changed("").await;

    let changed = wait_for(&mut phone, "PC storage changed on root", |e| match e {
        NodeEvent::StorageChanged { device, path } if *device == pc_id => Some(path.clone()),
        _ => None,
    })
    .await;
    assert_eq!(changed, "");
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_storage_lists_reads_ranges_writes_resumes_mutates_and_enforces_security() {
    use nectarlink_core::{FolderStorage, STORAGE_MOUNT, STORAGE_READ, STORAGE_WRITE};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_WRITE]).await;

    let storage_root = tempfile::tempdir().unwrap();
    let trash_root = tempfile::tempdir().unwrap();
    let outside_root = tempfile::tempdir().unwrap();
    std::fs::write(outside_root.path().join("outside.txt"), b"do not expose").unwrap();

    std::fs::create_dir_all(storage_root.path().join("Documents")).unwrap();
    std::fs::create_dir_all(storage_root.path().join("DCIM")).unwrap();
    std::fs::write(storage_root.path().join("Documents/readme.txt"), b"0123456789abcdef").unwrap();
    std::fs::write(storage_root.path().join("DCIM/photo.jpg"), b"fake-jpeg-bytes").unwrap();

    // Create a directory link inside storage_root pointing to outside_root to verify symlink/junction rejection.
    #[cfg(windows)]
    {
        let link = storage_root.path().join("escape_link");
        let _ = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside_root.path())
            .output();
    }
    #[cfg(unix)]
    {
        let _ = std::os::unix::fs::symlink(outside_root.path(), storage_root.path().join("escape_link"));
    }

    *phone.platform.storage.lock().unwrap() =
        Some(FolderStorage::new(storage_root.path()).with_trash_dir(trash_root.path()));

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());

    // `storage` toggle is OFF by default on the phone.
    let toggles = phone.node.device_toggles(pc_id).unwrap();
    assert!(toggles.contains(&("storage", false)));

    // Requests while `storage` is off are denied and emit `StorageRequested` once on the phone.
    assert!(matches!(pc.node.storage_list(phone_id, "").await, Err(Error::Denied)));
    wait_for(&mut phone, "storage requested prompt", |e| match e {
        NodeEvent::StorageRequested { device } if *device == pc_id => Some(()),
        _ => None,
    })
    .await;
    assert!(matches!(
        pc.node.storage_read(phone_id, "Documents/readme.txt", 0, None).await,
        Err(Error::Denied)
    ));
    assert!(matches!(pc.node.storage_mkdir(phone_id, "NewFolder").await, Err(Error::Denied)));

    // Enable `storage` on the phone for this PC.
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();
    // The PC's own is about showing the phone in File Explorer: the app does all of
    // the below with it off.
    pc.node.set_device_toggle(phone_id, "storage", false).unwrap();

    // Root listing returns DCIM and Documents (sorted), and omits `escape_link` pointing outside root.
    let root_entries = with_timeout("list root", pc.node.storage_list(phone_id, "")).await.unwrap();
    let names: Vec<&str> = root_entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["DCIM", "Documents"]);
    assert!(root_entries.iter().all(|e| e.is_dir));
    assert!(phone.node.storage_open_folders().contains(&String::new()));

    // Listing `Documents` returns `readme.txt` with its size.
    let doc_entries =
        with_timeout("list Documents", pc.node.storage_list(phone_id, "Documents")).await.unwrap();
    assert_eq!(doc_entries.len(), 1);
    assert_eq!(doc_entries[0].name, "readme.txt");
    assert_eq!(doc_entries[0].size, 16);
    assert!(!doc_entries[0].is_dir);

    // Full read and ranged read (`offset` + `length`).
    let (meta_full, bytes_full) =
        with_timeout("read full", pc.node.storage_read(phone_id, "Documents/readme.txt", 0, None))
            .await
            .unwrap();
    assert_eq!(meta_full.size, 16);
    assert_eq!(meta_full.length, 16);
    assert_eq!(bytes_full, b"0123456789abcdef");

    let (meta_range, bytes_range) =
        with_timeout("read range", pc.node.storage_read(phone_id, "Documents/readme.txt", 6, Some(5)))
            .await
            .unwrap();
    assert_eq!(meta_range.size, 16);
    assert_eq!(meta_range.length, 5);
    assert_eq!(bytes_range, b"6789a");

    let (meta_eof, bytes_eof) =
        with_timeout("read past eof", pc.node.storage_read(phone_id, "Documents/readme.txt", 100, Some(10)))
            .await
            .unwrap();
    assert_eq!(meta_eof.size, 16);
    assert_eq!(meta_eof.length, 0);
    assert!(bytes_eof.is_empty());

    // `mkdir` creates a directory and triggers `storage.changed` for watched parent `""`.
    with_timeout("mkdir Projects", pc.node.storage_mkdir(phone_id, "Projects")).await.unwrap();
    assert!(storage_root.path().join("Projects").is_dir());
    let changed_dir = wait_for(&mut pc, "storage changed on root", |e| match e {
        NodeEvent::StorageChanged { device, path } if *device == phone_id => Some(path.clone()),
        _ => None,
    })
    .await;
    assert_eq!(changed_dir, "");

    // `write` with interruption and resume using the same upload ID.
    let upload_src = tempfile::tempdir().unwrap();
    let payload = data(250 * 1024, 9);
    let local_file = upload_src.path().join("upload.bin");
    std::fs::write(&local_file, &payload).unwrap();

    // First attempt stops after 100 KiB.
    let interrupted = pc
        .node
        .storage_write_with_id(
            phone_id,
            "Documents/upload.bin",
            &local_file,
            Some("resume-upload-01".into()),
            Some(100 * 1024),
        )
        .await;
    assert!(interrupted.is_err());
    assert!(!storage_root.path().join("Documents/upload.bin").exists());

    // Wait briefly for the phone to flush the partial staging file, then resume with the same ID.
    // A real race: a second write of the same file is refused while the first
    // still holds its staging file, and nothing marks when it lets go.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let done = with_timeout(
        "resumed write",
        pc.node.storage_write_with_id(
            phone_id,
            "Documents/upload.bin",
            &local_file,
            Some("resume-upload-01".into()),
            None,
        ),
    )
    .await
    .unwrap();
    assert_eq!(done.size, payload.len() as u64);
    assert_eq!(std::fs::read(storage_root.path().join("Documents/upload.bin")).unwrap(), payload);
    // The answer carries the date the file has now, and says so.
    let kept =
        std::fs::metadata(storage_root.path().join("Documents/upload.bin")).unwrap().modified().unwrap();
    assert!(done.actual);
    assert_eq!(done.modified, kept.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);

    // If a partial upload is interrupted and the source file's content changes (same size and ID),
    // the second upload does not splice the stale prefix into the new content.
    let payload_v1 = data(200 * 1024, 11);
    let payload_v2 = data(200 * 1024, 22);
    let changed_file = upload_src.path().join("changed.bin");
    std::fs::write(&changed_file, &payload_v1).unwrap();
    let _ = pc
        .node
        .storage_write_with_id(
            phone_id,
            "Documents/changed.bin",
            &changed_file,
            Some("resume-upload-changed".into()),
            Some(80 * 1024),
        )
        .await;
    // So the rewritten file gets a later modification time than the first offer.
    tokio::time::sleep(Duration::from_millis(50)).await;
    std::fs::write(&changed_file, &payload_v2).unwrap();
    with_timeout(
        "write after content change",
        pc.node.storage_write_with_id(
            phone_id,
            "Documents/changed.bin",
            &changed_file,
            Some("resume-upload-changed".into()),
            None,
        ),
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(storage_root.path().join("Documents/changed.bin")).unwrap(), payload_v2);
    pc.node.storage_delete(phone_id, "Documents/changed.bin", true).await.unwrap();

    // `rename` moves the uploaded file into `Projects/renamed.bin`.
    with_timeout(
        "rename file",
        pc.node.storage_rename(phone_id, "Documents/upload.bin", "Projects/renamed.bin", false),
    )
    .await
    .unwrap();
    assert!(!storage_root.path().join("Documents/upload.bin").exists());
    assert_eq!(std::fs::read(storage_root.path().join("Projects/renamed.bin")).unwrap(), payload);

    // A safe save's last step (#948): renamed over the file only when asked.
    std::fs::write(storage_root.path().join("Projects/db.kdbx"), b"old").unwrap();
    std::fs::write(storage_root.path().join("Projects/db.kdbx.tmp"), b"new").unwrap();
    assert!(
        pc.node.storage_rename(phone_id, "Projects/db.kdbx.tmp", "Projects/db.kdbx", false).await.is_err()
    );
    assert_eq!(std::fs::read(storage_root.path().join("Projects/db.kdbx")).unwrap(), b"old");
    with_timeout(
        "replacing rename",
        pc.node.storage_rename(phone_id, "Projects/db.kdbx.tmp", "Projects/db.kdbx", true),
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(storage_root.path().join("Projects/db.kdbx")).unwrap(), b"new");
    assert!(!storage_root.path().join("Projects/db.kdbx.tmp").exists());

    // `delete`: media file moves to trash even with `confirmed = false`; non-media requires `confirmed = true`.
    with_timeout("trash photo", pc.node.storage_delete(phone_id, "DCIM/photo.jpg", false)).await.unwrap();
    assert!(!storage_root.path().join("DCIM/photo.jpg").exists());
    assert_eq!(std::fs::read(trash_root.path().join("photo.jpg")).unwrap(), b"fake-jpeg-bytes");

    assert!(matches!(
        pc.node.storage_delete(phone_id, "Projects/renamed.bin", false).await,
        Err(Error::Denied)
    ));
    with_timeout("confirmed delete", pc.node.storage_delete(phone_id, "Projects/renamed.bin", true))
        .await
        .unwrap();
    assert!(!storage_root.path().join("Projects/renamed.bin").exists());

    // Sent as it comes in, with no file on the PC. One that breaks off changes nothing.
    std::fs::write(storage_root.path().join("Projects/live.txt"), b"old").unwrap();
    let new_text = async || {
        let (pieces, arriving) = tokio::sync::mpsc::channel(4);
        pieces.send(b"new ".to_vec()).await.unwrap();
        pieces.send(b"text".to_vec()).await.unwrap();
        arriving
    };
    // Nor does one over a version the phone hasn't got.
    let refused = with_timeout(
        "write pieces over another version",
        pc.node.storage_write_pieces(phone_id, "Projects/live.txt", 8, Vec::new(), new_text().await),
    );
    assert!(refused.await.unwrap_err().is_another_version());
    assert_eq!(std::fs::read(storage_root.path().join("Projects/live.txt")).unwrap(), b"old");
    let (meta, _) = pc.node.storage_read(phone_id, "Projects/live.txt", 0, Some(0)).await.unwrap();
    let old = vec![nectarlink_core::StorageVersion { size: meta.size, modified: meta.modified }];
    let done = with_timeout(
        "write pieces",
        pc.node.storage_write_pieces(phone_id, "Projects/live.txt", 8, old, new_text().await),
    )
    .await
    .unwrap();
    assert_eq!(done.size, 8);
    assert_eq!(std::fs::read(storage_root.path().join("Projects/live.txt")).unwrap(), b"new text");
    let (pieces, arriving) = tokio::sync::mpsc::channel(4);
    pieces.send(b"cut".to_vec()).await.unwrap();
    drop(pieces);
    let now = vec![nectarlink_core::StorageVersion { size: done.size, modified: done.modified }];
    let cut = pc.node.storage_write_pieces(phone_id, "Projects/live.txt", 8, now, arriving).await;
    assert!(!cut.unwrap_err().is_another_version());
    assert_eq!(std::fs::read(storage_root.path().join("Projects/live.txt")).unwrap(), b"new text");

    // Only an empty folder, for a plain `rmdir`: one that got a file since stays.
    std::fs::create_dir_all(storage_root.path().join("Trips/Old")).unwrap();
    assert!(pc.node.storage_remove_empty_folder(phone_id, "Trips").await.is_err());
    assert!(storage_root.path().join("Trips/Old").is_dir());
    with_timeout("rmdir", pc.node.storage_remove_empty_folder(phone_id, "Trips/Old")).await.unwrap();
    with_timeout("rmdir", pc.node.storage_remove_empty_folder(phone_id, "Trips")).await.unwrap();
    assert!(!storage_root.path().join("Trips").exists());

    // Path traversal, absolute paths, `/data`, and symlinks/junctions outside root are refused.
    for bad in ["..", "../outside.txt", "Documents/../../outside.txt", "/etc/passwd", "/data/data"] {
        assert!(pc.node.storage_list(phone_id, bad).await.is_err(), "list {bad}");
        assert!(pc.node.storage_read(phone_id, bad, 0, None).await.is_err(), "read {bad}");
        assert!(pc.node.storage_mkdir(phone_id, bad).await.is_err(), "mkdir {bad}");
        assert!(pc.node.storage_delete(phone_id, bad, true).await.is_err(), "delete {bad}");
    }
    if storage_root.path().join("escape_link").exists() {
        assert!(matches!(
            pc.node.storage_list(phone_id, "escape_link").await,
            Err(Error::Denied | Error::NotFound)
        ));
        assert!(matches!(
            pc.node.storage_read(phone_id, "escape_link/outside.txt", 0, None).await,
            Err(Error::Denied | Error::NotFound)
        ));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_thumb_round_trips_and_gates_by_capability_and_toggle() {
    use nectarlink_core::{
        STORAGE_MAX_THUMB_BYTES, STORAGE_MOUNT, STORAGE_READ, STORAGE_THUMB, StorageError,
    };

    // 1. An older phone that offers `storage.read` without `storage.thumb` is never asked.
    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut old_phone = device_with("OldPhone", DeviceKind::Phone, &[STORAGE_READ]).await;
    pair_qr(&mut pc, &mut old_phone).await;
    let (pc_id, old_id) = (pc.node.device_id(), old_phone.node.device_id());
    old_phone.node.set_device_toggle(pc_id, "storage", true).unwrap();
    assert!(
        matches!(pc.node.storage_thumb(old_id, "DCIM/IMG_1.jpg").await, Err(Error::Unsupported)),
        "older phone without storage.thumb capability is not queried"
    );
    assert!(
        old_phone.platform.storage_thumb_calls.lock().unwrap().is_empty(),
        "no RPC should have reached the older phone"
    );

    // 2. A newer phone with `storage.read` + `storage.thumb` enforces the `storage` toggle and round-trips JPEGs.
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_THUMB]).await;
    let sample_jpeg = tiny_jpeg(b'S');
    // Small in bytes, 6000x6000 in its header.
    let huge_jpeg = vec![
        0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08, 0x17, 0x70, 0x17, 0x70, 0x01, 0x01, 0x11, 0x00, 0xff, 0xd9,
    ];
    {
        let mut thumbs = phone.platform.storage_thumbs.lock().unwrap();
        thumbs.insert("DCIM/IMG_1.jpg".into(), Ok(sample_jpeg.clone()));
        thumbs.insert("DCIM/huge.jpg".into(), Ok(huge_jpeg));
        thumbs.insert("Documents/notes.txt".into(), Err(StorageError::Unsupported));
        thumbs.insert("DCIM/too_big.jpg".into(), Ok(vec![0xAA; STORAGE_MAX_THUMB_BYTES + 1]));
    }
    pair_qr(&mut pc, &mut phone).await;
    let phone_id = phone.node.device_id();

    // `storage` toggle is OFF by default on the phone -> Denied.
    assert!(matches!(pc.node.storage_thumb(phone_id, "DCIM/IMG_1.jpg").await, Err(Error::Denied)));
    assert!(
        phone.platform.storage_thumb_calls.lock().unwrap().is_empty(),
        "platform hook is not invoked while storage toggle is off"
    );

    // Turning `storage` on allows thumbnail requests.
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();
    let got = with_timeout("storage thumb", pc.node.storage_thumb(phone_id, "DCIM/IMG_1.jpg")).await.unwrap();
    assert_eq!(got, sample_jpeg);

    // Non-media files report Unsupported; missing files report NotFound; oversized replies are rejected as NotFound.
    assert!(matches!(pc.node.storage_thumb(phone_id, "Documents/notes.txt").await, Err(Error::Unsupported)));
    assert!(matches!(pc.node.storage_thumb(phone_id, "DCIM/missing.jpg").await, Err(Error::NotFound)));
    assert!(matches!(pc.node.storage_thumb(phone_id, "DCIM/too_big.jpg").await, Err(Error::NotFound)));
    assert!(matches!(pc.node.storage_thumb(phone_id, "DCIM/huge.jpg").await, Err(Error::Protocol(_))));

    // Invalid paths fail client-side validation before hitting the wire.
    assert!(matches!(pc.node.storage_thumb(phone_id, "../escape.jpg").await, Err(Error::Protocol(_))));
    assert!(matches!(pc.node.storage_thumb(phone_id, "").await, Err(Error::Protocol(_))));

    // The PC's own `storage` toggle is about showing the phone in File Explorer:
    // the app browses with it off too.
    pc.node.set_device_toggle(phone_id, "storage", false).unwrap();
    pc.node.storage_thumb(phone_id, "DCIM/IMG_1.jpg").await.expect("still browsed in the app");
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_streams_ask_allow_once_when_proximity_is_unknown() {
    use nectarlink_core::{
        FolderStorage, ProximityRadio, ProximitySettings, STORAGE_MOUNT, STORAGE_READ, STORAGE_WRITE,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_WRITE]).await;
    let storage_root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(storage_root.path().join("Documents")).unwrap();
    std::fs::write(storage_root.path().join("Documents/readme.txt"), b"0123456789abcdef").unwrap();
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(storage_root.path()));

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();
    phone
        .node
        .set_proximity_settings(pc_id, ProximitySettings { control: true, ..Default::default() })
        .unwrap();
    phone.node.set_proximity_radio(ProximityRadio::Off);
    pc_hears_proximity(&mut pc, phone_id, "can't tell", |v| {
        v.state == nectarlink_core::ProximityState::Unknown && v.gates.control
    })
    .await;

    // Read and write streams are storage access too: while the phone can't
    // tell, the owner's "Allow once" covers them just like a folder listing.
    phone.platform.proximity_allow.store(true, std::sync::atomic::Ordering::SeqCst);
    let (_, bytes) = with_timeout(
        "read after allow once",
        pc.node.storage_read(phone_id, "Documents/readme.txt", 0, None),
    )
    .await
    .unwrap();
    assert_eq!(bytes, b"0123456789abcdef");

    let upload = storage_root.path().join("local.bin");
    std::fs::write(&upload, b"uploaded").unwrap();
    with_timeout(
        "write after allow once",
        pc.node.storage_write_with_id(
            phone_id,
            "Documents/uploaded.bin",
            &upload,
            Some("allow-once-write".into()),
            None,
        ),
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(storage_root.path().join("Documents/uploaded.bin")).unwrap(), b"uploaded");
    assert_eq!(
        phone.platform.proximity_asks.lock().unwrap().as_slice(),
        &["storage".to_owned()],
        "the first approval covers this time away"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_streams_share_one_allow_once_and_stay_quiet_after_not_now() {
    use std::sync::atomic::Ordering::SeqCst;

    use nectarlink_core::{
        FolderStorage, ProximityRadio, ProximitySettings, STORAGE_MOUNT, STORAGE_READ, STORAGE_WRITE,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_WRITE]).await;
    let storage_root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(storage_root.path().join("Documents")).unwrap();
    std::fs::write(storage_root.path().join("Documents/readme.txt"), b"0123456789abcdef").unwrap();
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(storage_root.path()));

    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();
    phone
        .node
        .set_proximity_settings(pc_id, ProximitySettings { control: true, ..Default::default() })
        .unwrap();
    phone.node.set_proximity_radio(ProximityRadio::Off);
    pc_hears_proximity(&mut pc, phone_id, "can't tell", |v| {
        v.state == nectarlink_core::ProximityState::Unknown && v.gates.control
    })
    .await;

    // Reads in a burst while the owner takes a moment to say Not now: one
    // question on the phone, and its answer settles all of them.
    phone.platform.proximity_answer_ms.store(1000, SeqCst);
    let read = || pc.node.storage_read(phone_id, "Documents/readme.txt", 0, None);
    let (first, second, third) =
        with_timeout("reads while asking", async { tokio::join!(read(), read(), read()) }).await;
    for refused in [&first, &second, &third] {
        assert!(matches!(refused, Err(Error::PhoneAway)), "{refused:?}");
    }
    assert_eq!(phone.platform.proximity_asks.lock().unwrap().as_slice(), &["storage".to_owned()]);

    // Right after Not now, the phone asks nothing: not for a read, a write
    // or a listing, even though the owner would allow it now.
    phone.platform.proximity_allow.store(true, SeqCst);
    let refused = with_timeout("read after not now", read()).await;
    assert!(matches!(refused, Err(Error::PhoneAway)), "{refused:?}");
    let upload = storage_root.path().join("local.bin");
    std::fs::write(&upload, b"uploaded").unwrap();
    let refused = with_timeout(
        "write after not now",
        pc.node.storage_write_with_id(
            phone_id,
            "Documents/uploaded.bin",
            &upload,
            Some("quiet-write".into()),
            None,
        ),
    )
    .await;
    assert!(matches!(refused, Err(Error::PhoneAway)), "{refused:?}");
    assert!(!storage_root.path().join("Documents/uploaded.bin").exists());
    let refused = with_timeout("listing after not now", pc.node.storage_list(phone_id, "Documents")).await;
    assert!(matches!(refused, Err(Error::PhoneAway)), "{refused:?}");
    assert_eq!(
        phone.platform.proximity_asks.lock().unwrap().len(),
        1,
        "no new question within the quiet time"
    );
}

/// The connection goes with "Allow once?" open on the phone: what the PC asks once it's back
/// waits for that answer, and Not now keeps the phone quiet.
#[tokio::test(flavor = "multi_thread")]
async fn a_reconnect_brings_no_second_allow_once() {
    use std::sync::atomic::Ordering::SeqCst;

    use nectarlink_core::{
        FolderStorage, ProximityRadio, ProximitySettings, STORAGE_MOUNT, STORAGE_READ, STORAGE_WRITE,
    };

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_WRITE]).await;
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("readme.txt"), b"0123456789abcdef").unwrap();
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(root.path()));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();
    let settings = ProximitySettings { control: true, ..Default::default() };
    phone.node.set_proximity_settings(pc_id, settings).unwrap();
    phone.node.set_proximity_radio(ProximityRadio::Off);
    let unsure = |v: &nectarlink_core::ProximityView| {
        v.state == nectarlink_core::ProximityState::Unknown && v.gates.control
    };
    pc_hears_proximity(&mut pc, phone_id, "can't tell", unsure).await;

    phone.platform.proximity_answer_ms.store(8000, SeqCst);
    let asks = || phone.platform.proximity_asks.lock().unwrap().len();
    let first = tokio::spawn({
        let node = pc.node.clone();
        async move { node.storage_read(phone_id, "readme.txt", 0, None).await }
    });
    until("the question", || asks() == 1).await;
    phone.node.set_reconnect(pc_id, false).unwrap();
    assert!(with_timeout("the first read", first).await.unwrap().is_err());
    wait_for(&mut pc, "the phone offline", |e| match e {
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } if *device == phone_id => Some(()),
        _ => None,
    })
    .await;
    phone.node.set_reconnect(pc_id, true).unwrap();
    wait_online(&mut pc, phone_id).await;
    pc_hears_proximity(&mut pc, phone_id, "still can't tell", unsure).await;

    // Joined to the open question, and refused with it; then it's quiet.
    for _ in 0..2 {
        let read = pc.node.storage_read(phone_id, "readme.txt", 0, None);
        let refused = with_timeout("read after the reconnect", read).await;
        assert!(matches!(refused, Err(Error::PhoneAway)), "{refused:?}");
    }
    assert_eq!(asks(), 1, "one question");
}

/// An upload that names what it may replace never takes the place of another
/// version, also not of one that came while it was sent.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_replaces_only_the_version_it_names() {
    use nectarlink_core::{FolderStorage, STORAGE_MOUNT, STORAGE_READ, STORAGE_WRITE, StorageVersion};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_MOUNT]).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_WRITE]).await;
    let root = tempfile::tempdir().unwrap();
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(root.path()));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();

    let here = tempfile::tempdir().unwrap();
    let mine = here.path().join("notes.txt");
    std::fs::write(&mine, b"the PC's notes").unwrap();
    let there = root.path().join("notes.txt");
    let write = async |replaces: Vec<StorageVersion>| {
        with_timeout("write", pc.node.storage_write_over(phone_id, "notes.txt", &mine, replaces)).await
    };

    // Nothing there: also fine where a version was expected.
    let old = StorageVersion { size: 3, modified: 1_700_000_000_000 };
    let done = write(vec![old]).await.unwrap();
    std::fs::remove_file(&there).unwrap();
    write(vec![]).await.unwrap();
    assert_eq!(std::fs::read(&there).unwrap(), b"the PC's notes");

    // The phone's own: refused, whatever was expected, and still whole.
    std::fs::write(&there, b"written on the phone").unwrap();
    for replaces in [vec![], vec![old], vec![StorageVersion { size: done.size, modified: done.modified }]] {
        assert!(write(replaces).await.is_err());
        assert_eq!(std::fs::read(&there).unwrap(), b"written on the phone");
    }
    // The version asked for a moment ago is replaced.
    let (meta, _) = pc.node.storage_read(phone_id, "notes.txt", 0, Some(0)).await.unwrap();
    write(vec![old, StorageVersion { size: meta.size, modified: meta.modified }]).await.unwrap();
    assert_eq!(std::fs::read(&there).unwrap(), b"the PC's notes");

    // What it holds is compared, not its date.
    let same = async || {
        with_timeout("compare", pc.node.storage_same_content(phone_id, "notes.txt", &mine)).await.unwrap()
    };
    let (meta, _) = pc.node.storage_read(phone_id, "notes.txt", 0, Some(0)).await.unwrap();
    assert_eq!(same().await, Some(StorageVersion { size: meta.size, modified: meta.modified }));
    std::fs::write(&there, b"the PC's NOTES").unwrap();
    assert_eq!(same().await, None, "as long, but not the same");
    std::fs::write(&there, b"longer than the PC's notes").unwrap();
    assert_eq!(same().await, None);
}

/// A file much larger than what a connection carries ahead, with something of its own in each MiB.
fn write_big(path: &std::path::Path, mark: u8) -> u64 {
    use std::io::{Seek, SeekFrom, Write};
    const MIB: u64 = 1024 * 1024;
    let mut file = std::fs::File::create(path).unwrap();
    for at in 0..96u64 {
        file.seek(SeekFrom::Start(at * MIB)).unwrap();
        file.write_all(&[mark, at as u8, 1, 2, 3]).unwrap();
    }
    file.set_len(96 * MIB + 7).unwrap();
    96 * MIB + 7
}

fn same_files(a: &std::path::Path, b: &std::path::Path) -> bool {
    let hash = |path: &std::path::Path| {
        let mut hasher = blake3::Hasher::new();
        std::io::copy(&mut std::fs::File::open(path).unwrap(), &mut hasher).unwrap();
        hasher.finalize()
    };
    hash(a) == hash(b)
}

/// The connection drops in the middle of a large file: the copy waits, and goes on from there.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_goes_on_after_the_connection_dropped() {
    use nectarlink_core::{FolderStorage, STORAGE_READ};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ]).await;
    let (root, into) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let film = root.path().join("film.mp4");
    let size = write_big(&film, 1);
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(root.path()));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();

    let mut hold = pc.node.hold_at("fetch.read");
    let started = pc.node.storage_save(phone_id, "film.mp4", into.path().to_path_buf(), u64::MAX);
    let id = with_timeout("start", started).await.unwrap().transfer_id;
    let now = || pc.node.storage_save_transfer(&id).expect("still listed");
    with_timeout("some of it is here", hold.reached()).await;
    phone.node.set_reconnect(pc_id, false).unwrap();
    eventually("offline", || pc.node.session_epoch(&phone_id).is_none()).await;
    hold.release();
    eventually("it waits", || now().state == TransferState::Waiting).await;
    let had = now().done;
    assert!(had > 0 && had < size, "cut off in the middle: {had} of {size}");
    tokio::time::sleep(Duration::from_secs(1)).await;

    // Never back to the start.
    let mut events = pc.node.events();
    phone.node.set_reconnect(pc_id, true).unwrap();
    eventually("all of it is here", || now().state.is_finished()).await;
    let TransferState::Done { saved } = now().state else { panic!("{:?}", now().state) };
    while let Ok(event) = events.try_recv() {
        if let NodeEvent::Transfer(t) = event {
            assert!(t.id != id || t.done >= had, "{} after {had}", t.done);
        }
    }
    assert!(same_files(&film, &saved[0]));
    assert_eq!(std::fs::read_dir(into.path()).unwrap().count(), 1, "no part of it is left");
}

/// Only mobile data is left in the middle of a file that may not go there: the copy waits for Wi-Fi
/// as for a device that's away, and goes on from there.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_waits_while_only_mobile_data_is_left() {
    use nectarlink_core::{FolderStorage, STORAGE_READ};

    let mut pc = device_with("Desktop", DeviceKind::Desktop, &[STORAGE_READ]).await;
    let mut phone = device("Pixel", DeviceKind::Phone).await;
    let (shared, into) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let film = shared.path().join("film.mp4");
    let size = write_big(&film, 2);
    *pc.platform.storage.lock().unwrap() = Some(FolderStorage::new(shared.path()));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    pc.node.set_device_toggle(phone_id, "pc_folders", true).unwrap();
    let relayed = |on| {
        pc.node.storage_as_if_relayed(on);
        phone.node.storage_as_if_relayed(on);
    };

    let mut hold = phone.node.hold_at("fetch.read");
    let started = phone.node.storage_save(pc_id, "film.mp4", into.path().to_path_buf(), u64::MAX);
    let id = with_timeout("start", started).await.unwrap().transfer_id;
    let now = || phone.node.storage_save_transfer(&id).expect("still listed");
    with_timeout("some of it is here", hold.reached()).await;
    relayed(true);
    hold.release();
    // The PC holds the rest for 15 seconds first.
    tokio::time::timeout(Duration::from_secs(60), async {
        while now().state == TransferState::Running {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the PC stops sending");
    assert_eq!(now().state, TransferState::Waiting);
    let had = now().done;
    assert!(had > 0 && had < size, "cut off in the middle: {had} of {size}");

    relayed(false);
    eventually("all of it is here", || now().state.is_finished()).await;
    let TransferState::Done { saved } = now().state else { panic!("{:?}", now().state) };
    assert!(same_files(&film, &saved[0]));

    // Asked for over mobile data, it's refused right away.
    relayed(true);
    let again = phone.node.storage_save(pc_id, "film.mp4", into.path().to_path_buf(), u64::MAX);
    assert!(matches!(with_timeout("asked", again).await, Err(nectarlink_core::Error::Denied)));
}

/// An update of the PC app waits while files go across, and not for one that hangs.
#[tokio::test(flavor = "multi_thread")]
async fn it_shows_when_part_of_a_file_last_went_across() {
    use nectarlink_core::{FolderStorage, STORAGE_READ, STORAGE_WRITE};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ, STORAGE_WRITE]).await;
    let (root, here) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // Several pieces of it.
    std::fs::write(root.path().join("film.mp4"), vec![1; 512 * 1024]).unwrap();
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(root.path()));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();

    with_timeout("list", pc.node.storage_list(phone_id, "")).await.unwrap();
    assert_eq!(pc.node.storage_moved_at(), None, "looking into a folder is no copy");

    let part = here.path().join("film");
    let file = tokio::fs::File::create(&part).await.unwrap();
    let mut hold = pc.node.hold_at("fetch.read");
    let looks = async {
        with_timeout("some of it is here", hold.reached()).await;
        let moved = pc.node.storage_moved_at();
        assert!(moved.is_some());
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(pc.node.storage_moved_at(), moved, "nothing comes while it hangs");
        hold.release();
        moved
    };
    let options = StorageFetchOptions::new(WAIT);
    let fetch = pc.node.storage_fetch(phone_id, "film.mp4", file, part.clone(), options);
    let (fetched, first) = with_timeout("fetch", async { tokio::join!(fetch, looks) }).await;
    assert_eq!(fetched.unwrap().version.size, 512 * 1024);
    let fetched_at = pc.node.storage_moved_at();
    assert!(fetched_at > first);

    let sent = pc.node.storage_write_over(phone_id, "back.mp4", &part, vec![]);
    with_timeout("send", sent).await.unwrap();
    let sent_at = pc.node.storage_moved_at();
    assert!(sent_at > fetched_at);
    let same = with_timeout("compare", pc.node.storage_same_content(phone_id, "back.mp4", &part)).await;
    assert!(same.unwrap().is_some());
    assert!(pc.node.storage_moved_at() > sent_at);
}

/// What's here of a file that changed meanwhile doesn't go with what's there now, and a
/// device that may not be used, or doesn't come back, ends the wait.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_ends_when_the_file_changed_or_nobody_comes_back() {
    use nectarlink_core::{FolderStorage, STORAGE_READ};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ]).await;
    let (root, into) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let film = root.path().join("film.mp4");
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(root.path()));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();

    let fetch = async |name: &str, wait_for: Duration, may: bool| {
        let part = into.path().join(name);
        let file = tokio::fs::File::create(&part).await.unwrap();
        let options = StorageFetchOptions::new(wait_for).may_go_on(|| may);
        pc.node.storage_fetch(phone_id, "film.mp4", file, part, options).await
    };
    // Whole, with its version and what it holds.
    let size = write_big(&film, 1);
    let whole = with_timeout("whole", fetch("whole", WAIT, true)).await.unwrap();
    assert_eq!(whole.version.size, size);
    assert!(same_files(&film, &into.path().join("whole")));
    assert_eq!(whole.hash, blake3::hash(&std::fs::read(&film).unwrap()));

    // Written over in place, as long as before, with the connection up all along.
    let mut hold = pc.node.hold_at("fetch.read");
    let written = async {
        use std::io::{Seek, SeekFrom, Write};
        with_timeout("some of it is here", hold.reached()).await;
        let mut there = std::fs::OpenOptions::new().write(true).open(&film).unwrap();
        there.seek(SeekFrom::Start(95 * 1024 * 1024)).unwrap();
        there.write_all(&[9; 5]).unwrap();
        there.set_modified(std::time::SystemTime::now() + Duration::from_secs(10)).unwrap();
        hold.release();
    };
    let (ended, ()) = tokio::join!(fetch("written", WAIT, true), written);
    assert!(matches!(ended, Err(Error::Protocol(_))), "{ended:?}");

    // One that only got longer meanwhile, as a log does, arrives as it was. With something
    // else in it as well, it's a mix.
    let was = std::fs::read(&film).unwrap();
    for (name, writes_over) in [("log", false), ("both", true)] {
        let mut hold = pc.node.hold_at("fetch.read");
        let grows = async {
            use std::io::{Seek, SeekFrom, Write};
            with_timeout("some of it is here", hold.reached()).await;
            let mut there = std::fs::OpenOptions::new().write(true).open(&film).unwrap();
            there.seek(SeekFrom::End(0)).unwrap();
            there.write_all(b"one more line").unwrap();
            if writes_over {
                there.rewind().unwrap();
                there.write_all(&[7; 5]).unwrap();
            }
            hold.release();
        };
        let (ended, ()) = tokio::join!(fetch(name, WAIT, true), grows);
        if writes_over {
            assert!(matches!(ended, Err(Error::Protocol(_))), "{ended:?}");
        } else {
            assert_eq!(ended.unwrap().version.size, size);
            assert!(std::fs::read(into.path().join(name)).unwrap() == was);
        }
    }
    // It got longer, and is gone before what came can be compared: it may be a mix.
    let mut hold = pc.node.hold_at("fetch.read");
    let mut longer = pc.node.hold_at("fetch.longer");
    let goes = async {
        use std::io::Write;
        with_timeout("some of it is here", hold.reached()).await;
        let mut there = std::fs::OpenOptions::new().append(true).open(&film).unwrap();
        there.write_all(b"and one more").unwrap();
        drop(there);
        hold.release();
        with_timeout("all of it is here", longer.reached()).await;
        std::fs::remove_file(&film).unwrap();
        longer.release();
    };
    let (ended, ()) = tokio::join!(fetch("gone", WAIT, true), goes);
    assert!(matches!(ended, Err(Error::Protocol(_))), "{ended:?}");
    write_big(&film, 1);

    let mut hold = pc.node.hold_at("fetch.read");
    let changed = async {
        with_timeout("some of it is here", hold.reached()).await;
        phone.node.set_reconnect(pc_id, false).unwrap();
        eventually("offline", || pc.node.session_epoch(&phone_id).is_none()).await;
        write_big(&film, 2);
        phone.node.set_reconnect(pc_id, true).unwrap();
        hold.release();
    };
    let (ended, ()) = tokio::join!(fetch("changed", WAIT, true), changed);
    assert!(matches!(ended, Err(Error::Protocol(_))), "{ended:?}");
    eventually("back", || pc.node.session_epoch(&phone_id).is_some()).await;

    let mut hold = pc.node.hold_at("fetch.read");
    let refused = async {
        with_timeout("some of it is here", hold.reached()).await;
        phone.node.set_reconnect(pc_id, false).unwrap();
        eventually("offline", || pc.node.session_epoch(&phone_id).is_none()).await;
        phone.node.set_reconnect(pc_id, true).unwrap();
        hold.release();
    };
    let (ended, ()) = tokio::join!(fetch("refused", Duration::from_secs(3), false), refused);
    assert!(matches!(ended, Err(Error::Offline)), "{ended:?}");
}

/// What a fetch says while it's cut off, and that it can be stopped at any point.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_says_how_far_it_is_and_stops_when_told() {
    use nectarlink_core::{FolderStorage, STORAGE_READ};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ]).await;
    let (root, into) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let film = root.path().join("film.mp4");
    let size = write_big(&film, 1);
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(root.path()));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();

    let heard = Mutex::new(Vec::<StorageFetchProgress>::new());
    let fetch = async |name: &str, cancel: &CancellationToken| {
        heard.lock().unwrap().clear();
        let part = into.path().join(name);
        let file = tokio::fs::File::create(&part).await.unwrap();
        let options = StorageFetchOptions::new(Duration::from_secs(600))
            .wait_at_start()
            .cancel(cancel.clone())
            .progress(|at| heard.lock().unwrap().push(at));
        let fetch = pc.node.storage_fetch(phone_id, "film.mp4", file, part, options);
        tokio::time::timeout(3 * WAIT, fetch).await.expect("it ends")
    };
    let waits = || heard.lock().unwrap().last().is_some_and(|at| at.waiting);

    // Cut off halfway, it says that it waits, and never goes back.
    let cancel = CancellationToken::new();
    let mut hold = pc.node.hold_at("fetch.read");
    let cut = async {
        with_timeout("some of it is here", hold.reached()).await;
        phone.node.set_reconnect(pc_id, false).unwrap();
        eventually("offline", || pc.node.session_epoch(&phone_id).is_none()).await;
        hold.release();
        eventually("it waits", waits).await;
        phone.node.set_reconnect(pc_id, true).unwrap();
    };
    let (whole, ()) = tokio::join!(fetch("whole", &cancel), cut);
    assert_eq!(whole.unwrap().version.size, size);
    assert!(same_files(&film, &into.path().join("whole")));
    let told = std::mem::take(&mut *heard.lock().unwrap());
    assert_eq!(told.first(), Some(&StorageFetchProgress { done: 0, size, waiting: false }));
    assert_eq!(told.last(), Some(&StorageFetchProgress { done: size, size, waiting: false }));
    assert!(told.is_sorted_by_key(|at| at.done), "{told:?}");
    assert!(told.iter().all(|at| at.size == size), "{told:?}");

    // Stopped while the phone hasn't answered yet.
    eventually("back", || pc.node.session_epoch(&phone_id).is_some()).await;
    let (let_go, hang) = std::sync::mpsc::channel::<()>();
    let (hangs, is_hanging) = tokio::sync::oneshot::channel();
    let platform = phone.platform.clone();
    let hanging = std::thread::spawn(move || {
        let _storage = platform.storage.lock().unwrap();
        hangs.send(()).unwrap();
        let _ = hang.recv();
    });
    is_hanging.await.unwrap();
    let stop = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        cancel.cancel();
    };
    let (ended, ()) = tokio::join!(fetch("opening", &cancel), stop);
    assert!(matches!(ended, Err(Error::Cancelled)), "{ended:?}");
    assert!(heard.lock().unwrap().is_empty(), "it hadn't begun");
    drop(let_go);
    hanging.join().unwrap();

    // Not there when it starts: it waits, comes whole once the phone is back, and can be
    // stopped meanwhile.
    for stopped in [true, false] {
        phone.node.set_reconnect(pc_id, false).unwrap();
        eventually("offline", || pc.node.session_epoch(&phone_id).is_none()).await;
        let cancel = CancellationToken::new();
        let then = async {
            eventually("it waits", waits).await;
            if stopped {
                cancel.cancel();
            } else {
                phone.node.set_reconnect(pc_id, true).unwrap();
            }
        };
        let (ended, ()) = tokio::join!(fetch("later", &cancel), then);
        match ended {
            Err(Error::Cancelled) => assert!(stopped),
            ended => {
                assert!(!stopped);
                assert_eq!(ended.unwrap().version.size, size);
            }
        }
        phone.node.set_reconnect(pc_id, true).unwrap();
        eventually("back", || pc.node.session_epoch(&phone_id).is_some()).await;
    }
}

/// One that doesn't fit, or is larger than wanted, says so before any of it comes.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_that_cant_end_well_doesnt_begin() {
    use nectarlink_core::{FolderStorage, STORAGE_READ};

    let mut pc = device("Desktop", DeviceKind::Desktop).await;
    let mut phone = device_with("Pixel", DeviceKind::Phone, &[STORAGE_READ]).await;
    let (root, into) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(root.path().join("note.txt"), b"hello").unwrap();
    *phone.platform.storage.lock().unwrap() = Some(FolderStorage::new(root.path()));
    pair_qr(&mut pc, &mut phone).await;
    let (pc_id, phone_id) = (pc.node.device_id(), phone.node.device_id());
    phone.node.set_device_toggle(pc_id, "storage", true).unwrap();

    let part = into.path().join("part");
    let fetch = async |name: &str, options: StorageFetchOptions| {
        let file = tokio::fs::File::create(&part).await.unwrap();
        with_timeout("fetch", pc.node.storage_fetch(phone_id, name, file, part.clone(), options)).await
    };
    let options = || StorageFetchOptions::new(WAIT).wait_at_start();

    let missing = fetch("missing.txt", options()).await;
    assert!(matches!(missing, Err(Error::NotFound)), "{missing:?}");
    let larger = fetch("note.txt", options().max_size(4)).await;
    assert!(matches!(larger, Err(Error::TooLarge)), "{larger:?}");
    assert_eq!(fetch("note.txt", options().max_size(5)).await.unwrap().version.size, 5);

    // More than any drive has. Enough of it is there that the phone is still sending when its size is
    // looked at: where a file ends early it breaks the read off, which can overtake its answer.
    std::fs::File::create(root.path().join("huge.bin")).unwrap().set_len(64 << 20).unwrap();
    phone.platform.storage_missing.store(1 << 60, std::sync::atomic::Ordering::Relaxed);
    let huge = fetch("huge.bin", options()).await;
    assert!(matches!(huge, Err(Error::NoSpace)), "{huge:?}");
    assert_eq!(std::fs::metadata(&part).unwrap().len(), 0);
}
