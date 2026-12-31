// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn one_write_at_a_time_per_staging_file() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.part"), dir.path().join("b.part"));
    let first = Writing::take(&a).expect("free");
    assert!(Writing::take(&a).is_none(), "a second write of the same file waits");
    assert!(Writing::take(&b).is_some(), "another file is fine");
    drop(first);
    assert!(Writing::take(&a).is_some(), "free again once the first is done");
}

#[test]
fn renames_never_replace_a_file_and_trash_keeps_both() {
    let root = tempfile::tempdir().unwrap();
    let trash = tempfile::tempdir().unwrap();
    let storage = FolderStorage::new(root.path()).with_trash_dir(trash.path());
    std::fs::write(root.path().join("a.txt"), "a").unwrap();
    std::fs::write(root.path().join("b.txt"), "b").unwrap();

    assert!(storage.rename("a.txt", "b.txt", false).is_err());
    assert_eq!(std::fs::read_to_string(root.path().join("b.txt")).unwrap(), "b");
    storage.rename("a.txt", "A.txt", false).unwrap();
    storage.rename("A.txt", "c.txt", false).unwrap();

    // Two photos of the same name trashed one after the other: both kept.
    std::fs::create_dir(root.path().join("x")).unwrap();
    std::fs::write(root.path().join("photo.jpg"), "1").unwrap();
    std::fs::write(root.path().join("x/photo.jpg"), "2").unwrap();
    storage.delete("photo.jpg", false).unwrap();
    storage.delete("x/photo.jpg", false).unwrap();
    let mut kept: Vec<String> = std::fs::read_dir(trash.path())
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    kept.sort();
    assert_eq!(kept, ["1", "2"]);
}

// A safe save (#948): the new copy is written beside the file, then
// renamed over it. Only a file replaces a file, and only when asked.
#[test]
fn a_replacing_rename_saves_over_a_file_but_never_a_folder() {
    let root = tempfile::tempdir().unwrap();
    let storage = FolderStorage::new(root.path());
    std::fs::write(root.path().join("db.kdbx"), "old").unwrap();
    std::fs::write(root.path().join("db.kdbx.tmp"), "new").unwrap();
    storage.rename("db.kdbx.tmp", "db.kdbx", true).unwrap();
    assert_eq!(std::fs::read_to_string(root.path().join("db.kdbx")).unwrap(), "new");
    assert!(!root.path().join("db.kdbx.tmp").exists());

    // Nothing at the target: a plain rename.
    storage.rename("db.kdbx", "moved.kdbx", true).unwrap();
    assert_eq!(std::fs::read_to_string(root.path().join("moved.kdbx")).unwrap(), "new");

    std::fs::create_dir(root.path().join("folder")).unwrap();
    std::fs::write(root.path().join("folder/inside.txt"), "kept").unwrap();
    assert!(storage.rename("moved.kdbx", "folder", true).is_err());
    assert_eq!(std::fs::read_to_string(root.path().join("folder/inside.txt")).unwrap(), "kept");
    std::fs::create_dir(root.path().join("other")).unwrap();
    std::fs::write(root.path().join("file.txt"), "f").unwrap();
    assert!(storage.rename("other", "file.txt", true).is_err());
    assert_eq!(std::fs::read_to_string(root.path().join("file.txt")).unwrap(), "f");
}

#[test]
fn staging_ids_are_filename_safe_and_unambiguous() {
    assert_eq!(staging_id("abcXYZ09-_"), "abcXYZ09-_");
    for id in ["upload:1", "star*?", "<|>", "a%", "a%3A", "quote\""] {
        let encoded = staging_id(id);
        assert!(
            encoded.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'%')),
            "{id} became {encoded}"
        );
    }
    assert_eq!(staging_id("upload:1"), "upload%3A1");
    assert_ne!(staging_id("a:"), staging_id("a%3A"), "escaping must not collide");
}

#[test]
fn folder_storage_rejects_traversal_and_symlinks_outside_root() {
    let root_dir = tempfile::tempdir().unwrap();
    let outside_dir = tempfile::tempdir().unwrap();
    std::fs::write(outside_dir.path().join("secret.txt"), b"top secret").unwrap();
    std::fs::create_dir_all(root_dir.path().join("Documents")).unwrap();
    std::fs::write(root_dir.path().join("Documents/notes.txt"), b"hello world").unwrap();

    let storage = FolderStorage::new(root_dir.path());

    // Valid operations inside root succeed.
    let root_entries = storage.list("").unwrap();
    assert_eq!(root_entries.len(), 1);
    assert_eq!(root_entries[0].name, "Documents");
    assert!(root_entries[0].is_dir);

    // Path traversal and absolute paths are rejected.
    for bad in [
        "..",
        "../secret.txt",
        "Documents/../../secret.txt",
        "/etc/passwd",
        "/data/data",
        "Documents\\notes.txt",
    ] {
        assert!(storage.list(bad).is_err(), "{bad}");
        assert!(storage.open_read(bad).is_err(), "{bad}");
        assert!(storage.mkdir(bad).is_err(), "{bad}");
        assert!(storage.delete(bad, true).is_err(), "{bad}");
    }

    // Non-media file deletion requires confirmation (`confirmed = true`);
    // media files move to trash when a trash dir is configured.
    let trash_dir = tempfile::tempdir().unwrap();
    let storage = storage.with_trash_dir(trash_dir.path());
    assert_eq!(storage.delete("Documents/notes.txt", false), Err(StorageError::Denied));
    std::fs::write(root_dir.path().join("Documents/photo.jpg"), b"jpeg").unwrap();
    storage.delete("Documents/photo.jpg", false).unwrap();
    assert!(trash_dir.path().join("photo.jpg").exists());

    // Hidden `.nectarlink-part-*` and `*.nectarlink-part` files are excluded from listings.
    std::fs::write(root_dir.path().join("Documents/.nectarlink-part-notes.txt"), b"part").unwrap();
    std::fs::write(root_dir.path().join("Documents/.notes.txt.nectarlink-part"), b"part").unwrap();
    let doc_entries = storage.list("Documents").unwrap();
    assert_eq!(doc_entries.len(), 1);
    assert_eq!(doc_entries[0].name, "notes.txt");

    // Blocked prefixes inside root are rejected before creating parent directories.
    let blocked_sub = root_dir.path().canonicalize().unwrap().join("Private");
    std::fs::create_dir_all(&blocked_sub).unwrap();
    let mut storage_with_block = FolderStorage::new(root_dir.path());
    storage_with_block.blocked_prefixes.push(blocked_sub.clone());
    assert_eq!(storage_with_block.mkdir("Private/Sub/Nested"), Err(StorageError::Denied));
    assert!(!blocked_sub.join("Sub").exists(), "must not create directories inside a blocked prefix");
}

#[test]
fn removing_a_device_cancels_its_active_storage_streams() {
    let peer = DeviceId([1; 32]);
    let other = DeviceId([2; 32]);
    let mut state = StorageState::default();
    let (first_id, first) = state.begin_active(peer, false);
    let (_, second) = state.begin_active(peer, true);
    let (_, unrelated) = state.begin_active(other, false);

    state.end_active(&peer, first_id);
    state.remove_peer(&peer);

    assert!(!first.is_cancelled(), "finished streams are not marked active");
    assert!(second.is_cancelled());
    assert!(!unrelated.is_cancelled());
}

#[test]
fn removing_remote_access_cancels_only_relay_storage_streams() {
    let peer = DeviceId([1; 32]);
    let mut state = StorageState::default();
    let (_, direct) = state.begin_active(peer, false);
    let (_, relay) = state.begin_active(peer, true);

    state.remove_remote_peer(&peer);

    assert!(!direct.is_cancelled());
    assert!(relay.is_cancelled());
}

#[tokio::test(start_paused = true)]
async fn a_file_on_its_way_waits_a_moment_for_a_path_it_may_take() {
    let start = tokio::time::Instant::now();
    assert!(path_again(|| true).await);
    assert_eq!(start.elapsed(), Duration::ZERO, "nothing holds up a file on Wi-Fi");

    // The cable was pulled at home: Wi-Fi takes over from the relay.
    assert!(path_again(|| start.elapsed() >= Duration::from_secs(3)).await);
    assert!(start.elapsed() < Duration::from_secs(4));

    // Away from home the relay is all there is.
    let start = tokio::time::Instant::now();
    assert!(!path_again(|| false).await);
    assert!(start.elapsed() >= OFF_RELAY_WITHIN && start.elapsed() < STREAM_TIMEOUT);
}

#[cfg(unix)]
#[test]
fn delete_and_rename_operate_on_symlinks_not_their_targets() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    let trash = tempfile::tempdir().unwrap();
    let storage = FolderStorage::new(root.path()).with_trash_dir(trash.path());

    std::fs::write(root.path().join("real.jpg"), "photo").unwrap();
    std::fs::create_dir(root.path().join("real_dir")).unwrap();
    std::fs::write(root.path().join("real_dir/keep.txt"), "safe").unwrap();

    symlink(root.path().join("real.jpg"), root.path().join("link.jpg")).unwrap();
    symlink(root.path().join("real_dir"), root.path().join("link_dir")).unwrap();
    symlink(".", root.path().join("link_root")).unwrap();

    // Media-named symlink must require confirmation and never trash its target.
    assert_eq!(storage.delete("link.jpg", false), Err(StorageError::Denied));
    storage.delete("link.jpg", true).unwrap();
    assert!(std::fs::symlink_metadata(root.path().join("link.jpg")).is_err());
    assert_eq!(std::fs::read_to_string(root.path().join("real.jpg")).unwrap(), "photo");
    assert!(std::fs::read_dir(trash.path()).unwrap().next().is_none());

    // Renaming a symlink moves the link, leaving the target untouched.
    storage.rename("link_dir", "moved_link", false).unwrap();
    assert!(std::fs::symlink_metadata(root.path().join("link_dir")).is_err());
    assert!(std::fs::symlink_metadata(root.path().join("moved_link")).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(root.path().join("real_dir/keep.txt")).unwrap(), "safe");

    // Deleting a directory symlink removes only the link, never the target directory.
    storage.delete("moved_link", true).unwrap();
    assert!(std::fs::symlink_metadata(root.path().join("moved_link")).is_err());
    assert_eq!(std::fs::read_to_string(root.path().join("real_dir/keep.txt")).unwrap(), "safe");

    // Deleting a symlink to `.` removes only the link, never the storage root.
    storage.delete("link_root", true).unwrap();
    assert!(std::fs::symlink_metadata(root.path().join("link_root")).is_err());
    assert!(root.path().exists());
    assert_eq!(std::fs::read_to_string(root.path().join("real.jpg")).unwrap(), "photo");
    assert_eq!(std::fs::read_to_string(root.path().join("real_dir/keep.txt")).unwrap(), "safe");
}

#[test]
fn storage_list_reply_sorts_dirs_first_case_insensitively_with_tiebreak() {
    let entry = |name: &str, is_dir: bool| StorageEntry {
        name: name.into(),
        size: if is_dir { 42 } else { 10 },
        modified: 1_700_000_000_000,
        is_dir,
    };
    let raw = vec![
        entry("zeta.txt", false),
        entry("beta.txt", false),
        entry("Beta.txt", false),
        entry("alpha.txt", false),
        entry("photos", true),
        entry("Docs", true),
        entry("docs", true),
        entry("../bad", false),
    ];
    let (env, more) =
        build_storage_list_reply(&in_order(raw), (None, None), 0, Some(7), MAX_FRAME_LEN).unwrap();
    assert!(!more);
    assert_eq!(env.re, Some(7));
    let body: StorageEntries = env.expect_body(types::STORAGE_ENTRIES).unwrap();
    assert!(!body.more);
    let names: Vec<(&str, bool)> = body.entries.iter().map(|e| (e.name.as_str(), e.is_dir)).collect();
    assert_eq!(
        names,
        vec![
            ("Docs", true),
            ("docs", true),
            ("photos", true),
            ("alpha.txt", false),
            ("Beta.txt", false),
            ("beta.txt", false),
            ("zeta.txt", false),
        ]
    );
    assert_eq!(body.entries[0].size, 0, "sanitized directories report zero size");
}

#[test]
fn storage_list_reply_pages_within_frame_limit_and_matches_wire_format() {
    let raw: Vec<StorageEntry> = (0..25)
        .map(|i| StorageEntry {
            name: format!("file-{i:02}.txt"),
            size: i as u64 * 100,
            modified: 1_700_000_000_000 + i as i64,
            is_dir: false,
        })
        .collect();

    // Borrowed serialization matches owned `StorageEntries` byte for byte.
    let some = Some(StorageSpace { free: 7, total: 9 });
    for (more, storage, space) in
        [(false, None, None), (true, None, None), (false, Some("1A2B-3C4D"), None), (true, Some("id"), some)]
    {
        let owned = StorageEntries {
            entries: raw[..3].to_vec(),
            more,
            storage: storage.map(str::to_owned),
            space,
            ..Default::default()
        };
        let owned = Envelope::new(types::STORAGE_ENTRIES, &owned).unwrap().reply_to(Some(9));
        let borrowed = StorageEntriesRef { entries: &raw[..3], more, storage, space };
        let borrowed = Envelope::new(types::STORAGE_ENTRIES, &borrowed).unwrap().reply_to(Some(9));
        assert_eq!(borrowed.to_cbor(), owned.to_cbor());
    }

    // Numbers that can't be are none.
    for (free, total, wanted) in [(7, 9, some), (9, 7, None), (0, 0, None)] {
        let entries = StorageEntries { space: Some(StorageSpace { free, total }), ..Default::default() };
        assert_eq!(entries.storage_space(), wanted);
    }

    // Paginating under a tight frame budget preserves offset, more, and order.
    let limit = 256;
    let mut collected = Vec::new();
    let mut pages = 0usize;
    loop {
        let (env, more) =
            build_storage_list_reply(&raw, (Some("id"), None), collected.len() as u64, Some(1), limit)
                .unwrap();
        assert!(env.to_cbor().len() <= limit);
        let body: StorageEntries = env.expect_body(types::STORAGE_ENTRIES).unwrap();
        assert!(!body.entries.is_empty());
        assert_eq!(body.storage_id(), Some("id"), "each page says which storage it's from");
        assert_eq!(body.more, more);
        pages += 1;
        collected.extend(body.entries);
        if !body.more {
            break;
        }
    }
    assert!(pages > 1, "must split across multiple pages under a tight limit");
    assert_eq!(collected, raw);

    // Offset past the end returns an empty page with `more = false`.
    let (tail, _) = build_storage_list_reply(&raw, (None, None), 100, Some(2), limit).unwrap();
    let tail_body: StorageEntries = tail.expect_body(types::STORAGE_ENTRIES).unwrap();
    assert!(tail_body.entries.is_empty());
    assert!(!tail_body.more);
}

/// Lists wait for their next page, not for ever, and a folder that's still being read is
/// never made room for.
#[tokio::test(start_paused = true)]
async fn lists_are_kept_for_their_next_page() {
    let read = || {
        let folder = ReadFolder { entries: Vec::new(), storage: None, space: None };
        tokio::sync::watch::channel(Some(Ok(Arc::new(folder)))).1
    };
    let peer = DeviceId([1; 32]);
    let mut state = StorageState::default();
    let first = state.keep_list(peer, "DCIM", read()).unwrap();
    let newer = state.keep_list(peer, "DCIM", read()).unwrap();
    assert_eq!(state.kept_list(&peer, "DCIM").map(|(id, _)| id), Some(newer), "read anew since");
    assert!(state.list_kept_until(&peer, first).is_none());
    assert!(state.kept_list(&peer, "Music").is_none());
    assert!(state.kept_list(&DeviceId([2; 32]), "DCIM").is_none(), "another device's");

    tokio::time::advance(LIST_KEPT_FOR / 2).await;
    state.kept_list(&peer, "DCIM").unwrap();
    let until = state.list_kept_until(&peer, newer).unwrap();
    assert_eq!(until, tokio::time::Instant::now() + LIST_KEPT_FOR, "each page asked for gives it longer");

    let mut under_way = Vec::new();
    for n in 0..MOST_LISTS {
        let (done, reading) = tokio::sync::watch::channel(None);
        under_way.push(done);
        assert!(state.keep_list(peer, &format!("folder {n}"), reading).is_some(), "{n}");
    }
    assert!(state.kept_list(&peer, "DCIM").is_none(), "the one that's read made room");
    assert!(state.keep_list(peer, "one more", read()).is_none(), "nothing else can");
    state.remove_peer(&peer);
    assert!(state.kept_list(&peer, "folder 0").is_none());
}

#[tokio::test]
async fn part_writer_removes_open_file_on_drop_and_keeps_when_disarmed() {
    let dir = tempfile::tempdir().unwrap();
    let cancelled = dir.path().join(".0011223344556677.nectarlink-part");
    {
        let file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(&cancelled).await.unwrap();
        let mut writer = PartWriter::new(file, PartFile::new(cancelled.clone()));
        writer.write_all(b"half a file").await.unwrap();
        assert!(cancelled.exists());
        // Dropped while the file handle is still open (Windows requires handle drop before unlink).
    }
    assert!(!cancelled.exists(), "part file is removed on cancel/failure even while open");

    let finished = dir.path().join(".8899aabbccddeeff.nectarlink-part");
    {
        let file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(&finished).await.unwrap();
        let mut writer = PartWriter::new(file, PartFile::new(finished.clone()));
        writer.write_all(b"complete").await.unwrap();
        writer.flush_and_close().await.unwrap();
        writer.part.disarm();
    }
    assert!(finished.exists(), "disarmed part file is left alone");
    assert_eq!(std::fs::read(&finished).unwrap(), b"complete");

    // More than one piece, a packet at a time.
    let big = dir.path().join(".1122334455667788.nectarlink-part");
    let packet = [7u8; 1400];
    let packets = WRITE_PIECE / packet.len() + 10;
    {
        let file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(&big).await.unwrap();
        let mut writer = PartWriter::new(file, PartFile::new(big.clone()));
        for _ in 0..packets {
            writer.write_all(&packet).await.unwrap();
        }
        writer.flush_and_close().await.unwrap();
        writer.part.disarm();
    }
    assert_eq!(std::fs::read(&big).unwrap(), vec![7u8; packets * packet.len()]);
}

#[test]
fn a_big_upload_gets_longer_to_be_put_in_place() {
    assert_eq!(answer_wait(0), Duration::from_secs(60));
    // Syncing, checking and copying 8 GB to an SD card takes many minutes.
    assert!(answer_wait(8 << 30) >= Duration::from_secs(30 * 60));
}

#[test]
fn a_staging_folder_goes_with_the_last_file_in_it() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("staging").join("peer");
    let first = Writing::take(&folder.join("a.part")).unwrap();
    let second = Writing::take(&folder.join("b.part")).unwrap();
    assert!(Writing::take(&folder.join("a.part")).is_none(), "one write of a file at a time");
    std::fs::create_dir_all(&folder).unwrap();
    drop(first);
    assert!(folder.exists(), "still in use");
    drop(second);
    assert!(!root.path().join("staging").exists());
    assert!(root.path().exists(), "and nothing above it");

    // What a cut-off write left behind keeps them.
    let third = Writing::take(&folder.join("c.part")).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("c.part"), b"half").unwrap();
    drop(third);
    assert!(folder.join("c.part").exists());
}

#[test]
fn save_resume_rejects_modified_same_size_file() {
    let same = StorageReadMeta { size: 4096, modified: 1_700_000_000_000, length: 2048 };
    assert!(save_resume_matches(&same, 4096, 1_700_000_000_000, 10_000));

    // Same size but newer mtime (in-place overwrite) must fail instead of stitching bytes.
    let edited_same_size = StorageReadMeta { size: 4096, modified: 1_700_000_005_000, length: 2048 };
    assert!(!save_resume_matches(&edited_same_size, 4096, 1_700_000_000_000, 10_000));

    // Size mismatch or exceeding max_size must fail.
    let grown = StorageReadMeta { size: 4097, modified: 1_700_000_000_000, length: 2049 };
    assert!(!save_resume_matches(&grown, 4096, 1_700_000_000_000, 10_000));
    assert!(!save_resume_matches(&same, 4096, 1_700_000_000_000, 2048));

    // Platforms reporting 0 for modified still resume when unchanged.
    let zero_mtime = StorageReadMeta { size: 512, modified: 0, length: 256 };
    assert!(save_resume_matches(&zero_mtime, 512, 0, 1024));
}

#[test]
fn forgotten_save_is_not_resurrected_by_late_updates() {
    let peer_a = DeviceId([1; 32]);
    let peer_b = DeviceId([2; 32]);
    let make = |id: &str, device: DeviceId, state: TransferState| Transfer {
        id: id.into(),
        device,
        direction: Direction::Incoming,
        names: vec!["report.pdf".into()],
        files: 1,
        total: 1024,
        done: 0,
        reading: None,
        state,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    };

    let mut state = StorageState::default();
    state.begin_save(make("save-a", peer_a, TransferState::Running));
    state.begin_save(make("save-b", peer_b, TransferState::Running));

    let mut progress_a = make("save-a", peer_a, TransferState::Running);
    progress_a.done = 512;
    assert!(state.update_save(progress_a));
    assert_eq!(state.save("save-a").unwrap().done, 512);

    // Unpairing peer A removes its save; late Cancelled/Done updates from the
    // unwinding run_save task must not resurrect it or emit further events.
    state.forget_saves(&peer_a);
    assert!(state.save("save-a").is_none());
    assert!(!update_save_if_paired(&mut state, make("save-a", peer_a, TransferState::Cancelled), true));
    assert!(!update_save_if_paired(
        &mut state,
        make("save-a", peer_a, TransferState::Done { saved: vec![] }),
        false,
    ));
    assert!(state.save("save-a").is_none());
    assert_eq!(state.saves().len(), 1);
    assert_eq!(state.saves()[0].id, "save-b");

    // Even before forget_saves runs, an update for a peer already removed from
    // the store clears its saves and suppresses further transfer events.
    let peer_c = DeviceId([3; 32]);
    state.begin_save(make("save-c", peer_c, TransferState::Running));
    assert!(!update_save_if_paired(&mut state, make("save-c", peer_c, TransferState::Cancelled), false));
    assert!(state.save("save-c").is_none());

    // Discarding an aborted start_save removes only that transfer.
    state.begin_save(make("save-b-aborted", peer_b, TransferState::Running));
    state.discard_save("save-b-aborted");
    assert!(state.save("save-b-aborted").is_none());

    // Peer B's active save continues updating normally.
    assert!(update_save_if_paired(
        &mut state,
        make("save-b", peer_b, TransferState::Done { saved: vec![] }),
        true,
    ));
    assert!(matches!(state.save("save-b").unwrap().state, TransferState::Done { .. }));
}

#[test]
fn a_late_unpaired_update_drops_only_its_own_save() {
    // The peer was unpaired, paired again, and started a new save. A late
    // update from the old save must not take the new one with it.
    let peer = DeviceId([4; 32]);
    let make = |id: &str, state: TransferState| Transfer {
        id: id.into(),
        device: peer,
        direction: Direction::Incoming,
        names: vec!["photo.jpg".into()],
        files: 1,
        total: 2048,
        done: 0,
        reading: None,
        state,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    };
    let mut state = StorageState::default();
    state.begin_save(make("save-old", TransferState::Running));
    state.begin_save(make("save-new", TransferState::Running));
    assert!(!update_save_if_paired(&mut state, make("save-old", TransferState::Cancelled), false));
    assert!(state.save("save-old").is_none());
    assert!(state.save("save-new").is_some());
    assert!(update_save_if_paired(&mut state, make("save-new", TransferState::Running), true));
}

/// A new file raises two changes a few milliseconds apart, and only after the second is
/// there anything in it.
#[test]
fn a_change_right_after_another_is_told_at_the_end_of_the_window() {
    let (pc, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
    let mut st = StorageState::default();
    st.record_open_folder(pc, "DCIM");
    st.record_open_folder(other, "Music");
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    assert_eq!(st.peers_watching("DCIM", at(0)), (vec![pc], None));
    assert_eq!(st.peers_watching("DCIM", at(50)), (vec![], Some(Duration::from_millis(200))));
    assert_eq!(st.peers_watching("DCIM", at(60)), (vec![], None), "one more message covers both");
    assert_eq!(st.changed_meanwhile("DCIM", at(250)), vec![pc]);
    assert!(st.changed_meanwhile("DCIM", at(251)).is_empty());
    // That one starts a window of its own.
    assert_eq!(st.peers_watching("DCIM", at(300)), (vec![], Some(Duration::from_millis(200))));
    assert_eq!(st.changed_meanwhile("DCIM", at(500)), vec![pc]);
    // Quiet folders are forgotten.
    assert_eq!(st.peers_watching("Music", at(5_000)), (vec![other], None));
    assert_eq!(st.last_changed.len(), 1);
}

#[test]
fn only_the_part_files_of_saves_are_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join(save_part_name());
    std::fs::write(&part, b"half a file").unwrap();
    let kept = [
        "photo.jpg",
        ".notes.nectarlink-part",
        ".0011223344556677.nectarlink-part.txt",
        "0011223344556677.nectarlink-part",
        ".00112233445566zz.nectarlink-part",
    ];
    for name in kept {
        std::fs::write(dir.path().join(name), b"the user's").unwrap();
    }
    let folder = dir.path().join(".8899aabbccddeeff.nectarlink-part");
    std::fs::create_dir(&folder).unwrap();

    clear_save_parts(dir.path());
    assert!(!part.exists());
    assert!(kept.iter().all(|name| dir.path().join(name).exists()));
    assert!(folder.is_dir());
    clear_save_parts(&dir.path().join("missing"));
}

#[test]
fn a_full_phone_is_asked_once() {
    let refusal = |code, msg: &str| nectarlink_protocol::ProtocolError::Remote { code, msg: msg.into() };
    assert!(client::clears_soon(&refusal(ErrorCode::Busy, "this file is already being written")));
    assert!(!client::clears_soon(&refusal(ErrorCode::Busy, crate::error::NO_SPACE)));
    assert!(!client::clears_soon(&refusal(ErrorCode::Denied, "access denied")));
}

#[test]
fn resumed_read_rejects_length_past_remaining_bytes() {
    let file = StorageVersion { size: 1000, modified: 1_700_000_000_000 };
    let exact = StorageReadMeta { size: 1000, modified: file.modified, length: 400 };
    assert!(check_read_meta(&exact, Some(file), 600, 10_000).is_ok());

    // Ignoring the resume offset (returning length == size or length == remaining + 1) must fail.
    let one_over = StorageReadMeta { size: 1000, modified: file.modified, length: 401 };
    assert!(check_read_meta(&one_over, Some(file), 600, 10_000).is_err());
    let full_again = StorageReadMeta { size: 1000, modified: file.modified, length: 1000 };
    assert!(check_read_meta(&full_again, Some(file), 600, 10_000).is_err());
    let past_end = StorageReadMeta { size: 1000, modified: file.modified, length: 0 };
    assert!(check_read_meta(&past_end, Some(file), 1001, 10_000).is_err());

    // Must not overflow when max_size == u64::MAX (as in fetch_to) and done > 0.
    let huge_file = StorageVersion { size: u64::MAX, modified: 0 };
    let huge_meta = StorageReadMeta { size: u64::MAX, modified: 0, length: u64::MAX };
    assert!(check_read_meta(&huge_meta, Some(huge_file), 1, u64::MAX).is_err());
    let exact_huge = StorageReadMeta { size: u64::MAX, modified: 0, length: u64::MAX - 1 };
    assert!(check_read_meta(&exact_huge, Some(huge_file), 1, u64::MAX).is_ok());
}
