// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test]
async fn a_part_writer_fills_the_buffer_it_was_handed_and_gives_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("0.part");
    let given: Vec<u8> = Vec::with_capacity(64);
    let at = given.as_ptr();
    let mut out = PartWriter::open(first.clone(), 0, None, Some(given)).await.unwrap();
    let mut piece = out.buffer(48);
    assert_eq!((piece.len(), piece.as_ptr()), (48, at), "no new buffer while the given one has room");
    piece.copy_from_slice(&[7u8; 48]);
    assert_eq!(out.write(piece).await.unwrap(), 0);
    assert_eq!(out.settle().await.unwrap(), 48);
    assert_eq!(std::fs::read(&first).unwrap(), vec![7u8; 48]);

    // Handed on to the next file's writer, and a bigger piece than it holds gets a new one.
    let back = out.spare.take().unwrap();
    assert_eq!(back.as_ptr(), at);
    let mut next = PartWriter::open(dir.path().join("1.part"), 0, None, Some(back)).await.unwrap();
    let reused = next.buffer(16);
    assert_eq!(reused.as_ptr(), at);
    assert_eq!(next.buffer(128).len(), 128);
}

#[test]
fn a_saved_file_gets_a_storable_free_name() {
    let dir = tempfile::tempdir().unwrap();
    let part = |data: &[u8]| {
        let p = dir.path().join(format!(".{}.part", new_id()));
        std::fs::write(&p, data).unwrap();
        p
    };
    let first = save_received(dir.path(), "notes.txt", &part(b"one")).unwrap();
    let second = save_received(dir.path(), "notes.txt", &part(b"two")).unwrap();
    assert_eq!(first, dir.path().join("notes.txt"));
    assert_eq!(second, dir.path().join("notes (2).txt"));
    assert_eq!(std::fs::read(&first).unwrap(), b"one", "not replaced");
    let device = save_received(dir.path(), "CON.txt", &part(b"x")).unwrap();
    assert_eq!(device, dir.path().join("_CON.txt"));
    let dots = save_received(dir.path(), "report.pdf. ", &part(b"x")).unwrap();
    assert_eq!(dots, dir.path().join("report.pdf"));
    let path = save_received(dir.path(), "../up.txt", &part(b"x")).unwrap();
    assert_eq!(path, dir.path().join("up.txt"));
    #[cfg(windows)]
    {
        let mut stream = first.into_os_string();
        stream.push(":Zone.Identifier");
        assert!(std::fs::read_to_string(stream).unwrap().contains("ZoneId=3"));
    }
}

#[cfg(windows)]
#[test]
fn received_files_are_marked_as_from_the_internet_zone() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("setup.exe");
    std::fs::write(&file, b"MZ").unwrap();
    mark_from_elsewhere(&file);
    let mut stream = file.into_os_string();
    stream.push(":Zone.Identifier");
    assert_eq!(std::fs::read_to_string(stream).unwrap(), "[ZoneTransfer]\r\nZoneId=3\r\n");
}

#[test]
fn macos_quarantine_value_matches_os_format() {
    assert_eq!(quarantine_value(0x6543_2100), "0081;65432100;NectarLink;");
    assert_eq!(quarantine_value(0), "0081;00000000;NectarLink;");
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
#[test]
fn received_files_are_marked_with_quarantine_attribute() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("app.dmg");
    std::fs::write(&file, b"test").unwrap();
    mark_from_elsewhere(&file);
    let c_path = std::ffi::CString::new(file.as_os_str().as_bytes()).unwrap();
    let mut buf = [0u8; 128];
    // SAFETY: `c_path` and attribute name are NUL-terminated and `buf` is writable.
    let n = unsafe {
        libc::getxattr(
            c_path.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            0,
            libc::XATTR_NOFOLLOW,
        )
    };
    assert!(n > 0, "expected com.apple.quarantine xattr");
    let text = std::str::from_utf8(&buf[..n as usize]).unwrap();
    assert!(text.starts_with("0081;"), "got {text:?}");
    assert!(text.ends_with(";NectarLink;"), "got {text:?}");
}

#[test]
fn free_space_is_read_for_a_real_folder() {
    let dir = tempfile::tempdir().unwrap();
    assert!(free_space(dir.path()).is_some_and(|free| free > 0));
    // A destination not made yet reads the drive it will be made on.
    assert!(free_space(&dir.path().join("not-there").join("deeper")).is_some_and(|free| free > 0));
}

#[test]
fn files_go_back_to_their_part_files_when_one_cant_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (incoming, target) = (dir.path().join("incoming"), dir.path().join("Downloads"));
    std::fs::create_dir_all(&incoming).unwrap();
    let entry = |name: &str, folder: Option<&str>| FileEntry {
        name: name.into(),
        size: 1,
        folder: folder.map(Into::into),
        blake3: None,
    };
    let entries = [entry("a.txt", None), entry("b.txt", Some("Trip")), entry("c.txt", None)];
    let parts: Vec<PathBuf> = (0..3).map(|i| incoming.join(format!("{i}.part"))).collect();
    std::fs::write(&parts[0], b"a").unwrap();
    std::fs::write(&parts[1], b"b").unwrap();
    // The third never arrived, so saving fails on it.

    assert!(save_files(&target, &entries, parts.clone()).is_err());
    assert_eq!(std::fs::read(&parts[0]).unwrap(), b"a", "back where a retry resumes");
    assert_eq!(std::fs::read(&parts[1]).unwrap(), b"b");
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0, "nothing half-delivered");

    std::fs::write(&parts[2], b"c").unwrap();
    let saved = save_files(&target, &entries, parts).unwrap();
    assert_eq!(saved, [target.join("a.txt"), target.join("Trip"), target.join("c.txt")]);
    assert_eq!(std::fs::read(target.join("Trip").join("b.txt")).unwrap(), b"b");
}

#[test]
fn folders_whose_storable_names_collide_stay_separate() {
    let dir = tempfile::tempdir().unwrap();
    let (incoming, target) = (dir.path().join("incoming"), dir.path().join("Downloads"));
    std::fs::create_dir_all(&incoming).unwrap();
    let entry = |name: &str, folder: &str| FileEntry {
        name: name.into(),
        size: 1,
        folder: Some(folder.into()),
        blake3: None,
    };
    let entries = [
        entry("a.txt", "One<Two"),
        entry("b.txt", "One>Two"),
        entry("c.txt", "One<Two/Sub<"),
        entry("d.txt", "One<Two/Sub>"),
    ];
    let parts: Vec<PathBuf> = (0..entries.len()).map(|i| incoming.join(format!("{i}.part"))).collect();
    for (part, bytes) in parts.iter().zip([b"a", b"b", b"c", b"d"]) {
        std::fs::write(part, bytes).unwrap();
    }

    let saved = save_files(&target, &entries, parts).unwrap();
    let first = target.join("One_Two");
    let second = target.join("One_Two (2)");
    assert_eq!(saved, [first.clone(), second.clone()]);
    assert_eq!(std::fs::read(first.join("a.txt")).unwrap(), b"a");
    assert_eq!(std::fs::read(second.join("b.txt")).unwrap(), b"b");
    assert_eq!(std::fs::read(first.join("Sub_").join("c.txt")).unwrap(), b"c");
    assert_eq!(std::fs::read(first.join("Sub_ (2)").join("d.txt")).unwrap(), b"d");
}

#[test]
fn recently_written_parts_keep_an_old_offer_folder_resumable() {
    let dir = tempfile::tempdir().unwrap();
    let peer = DeviceId([7; 32]).to_string();
    let offer = dir.path().join(peer).join("offer");
    std::fs::create_dir_all(&offer).unwrap();
    let part = offer.join("0.part");
    std::fs::write(&part, b"resume me").unwrap();
    let old = std::time::SystemTime::now() - KEEP_PARTIAL - Duration::from_secs(60);
    filetime_backdate_dir(&offer, old).unwrap();

    clean_incoming(dir.path());
    assert_eq!(std::fs::read(&part).unwrap(), b"resume me", "the recent part keeps the offer");

    std::fs::File::options().write(true).open(&part).unwrap().set_modified(old).unwrap();
    clean_incoming(dir.path());
    assert!(!offer.exists(), "once the part is stale too, the offer goes");
}

#[test]
fn storage_writes_are_swept_one_part_file_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let peer = dir.path().join("storage").join("peer");
    std::fs::create_dir_all(&peer).unwrap();
    let fresh = peer.join("fresh.part");
    let stale = peer.join("stale.part");
    std::fs::write(&fresh, b"resume me").unwrap();
    std::fs::write(&stale, b"old").unwrap();
    let old = std::time::SystemTime::now() - KEEP_PARTIAL - Duration::from_secs(60);
    std::fs::File::options().write(true).open(&stale).unwrap().set_modified(old).unwrap();

    clean_incoming(dir.path());
    assert!(fresh.exists(), "a recent write stays resumable");
    assert!(!stale.exists());

    std::fs::remove_file(&fresh).unwrap();
    clean_incoming(dir.path());
    assert!(!dir.path().join("storage").exists(), "emptied folders go");

    let ls = dir.path().join("localsend");
    let ls_fresh = ls.join("lss_fresh");
    let ls_stale = ls.join("lss_stale");
    std::fs::create_dir_all(&ls_fresh).unwrap();
    std::fs::create_dir_all(&ls_stale).unwrap();
    std::fs::File::options().write(true).open(&ls_stale).ok();
    let _ = filetime_backdate_dir(&ls_stale, old);
    clean_incoming(dir.path());
    assert!(ls_fresh.exists(), "a recent LocalSend session stays intact");
    std::fs::remove_dir_all(&ls_fresh).unwrap();
    std::fs::remove_dir_all(&ls_stale).ok();
    clean_incoming(dir.path());
    assert!(!ls.exists(), "emptied localsend folder goes");
}

fn filetime_backdate_dir(path: &Path, time: std::time::SystemTime) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let f =
            std::fs::OpenOptions::new().write(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path)?;
        f.set_modified(time)
    }
    #[cfg(not(windows))]
    {
        let f = std::fs::File::open(path)?;
        f.set_modified(time)
    }
}

#[test]
fn choose_incoming_staging_prefers_destination_and_falls_back_when_unwritable() {
    let dest = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let fallback = data.path().join("incoming");

    let chosen = choose_incoming_staging(dest.path(), &fallback, "peer1", "offer1").unwrap();
    assert!(chosen.on_destination);
    assert_eq!(chosen.dir, dest.path().join(INCOMING_STAGING_DIR).join("peer1").join("offer1"));
    assert!(chosen.dir.is_dir());

    // Removing the staging folder also cleans up empty peer and `.nectarlink-incoming` parents.
    remove_incoming_staging(&chosen.dir);
    assert!(!chosen.dir.exists());
    assert!(!dest.path().join(INCOMING_STAGING_DIR).exists());

    // When the destination path cannot host a directory (blocked by a regular file),
    // staging falls back to `data_dir/incoming`.
    let blocked = dest.path().join("not-a-dir");
    std::fs::write(&blocked, b"file").unwrap();
    let fallen_back = choose_incoming_staging(&blocked, &fallback, "peer1", "offer2").unwrap();
    assert!(!fallen_back.on_destination);
    assert_eq!(fallen_back.dir, fallback.join("peer1").join("offer2"));
    assert!(fallen_back.dir.is_dir());
}

#[test]
fn an_app_that_copies_files_on_needs_room_for_the_largest_twice() {
    let entry = |size| FileEntry { name: "a".into(), size, folder: None, blake3: None };
    let files = [entry(5), entry(70), entry(20)];
    assert_eq!(room_to_copy_out(&files, true), 70);
    assert_eq!(room_to_copy_out(&files, false), 0);
    assert_eq!(room_to_copy_out(&[], true), 0);
}

#[test]
fn has_space_for_incoming_checks_only_destination_volume_when_staged_there() {
    let need = 10 * 1024 * 1024 * 1024u64; // 10 GiB
    let plenty = 50 * 1024 * 1024 * 1024u64;
    let tiny = 1024 * 1024u64;

    // Staged on the destination drive (D: has 50 GiB, C: irrelevant): fits.
    assert!(has_space_for_incoming(Some(plenty), Some(tiny), true, need));
    // Destination drive lacks SPACE_MARGIN: refused.
    assert!(!has_space_for_incoming(Some(need), Some(plenty), true, need));
    assert!(has_space_for_incoming(Some(need + SPACE_MARGIN), Some(tiny), true, need));

    // Fallback staging on C: requires room on BOTH C: and D:.
    assert!(!has_space_for_incoming(Some(tiny), Some(plenty), false, need));
    assert!(!has_space_for_incoming(Some(plenty), Some(tiny), false, need));
    assert!(has_space_for_incoming(Some(plenty), Some(plenty), false, need));
    // Unknown free space never blocks.
    assert!(has_space_for_incoming(None, None, true, need));

    // `existing_ancestor` walks up from a not-yet-created subfolder so volume
    // checks query the real drive before creating anything.
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("new-sub").join("deep");
    assert_eq!(existing_ancestor(&nested), dir.path());
}

#[test]
fn resume_with_destination_staging_folder_preserves_received_lengths_and_cleans_empty_root() {
    let dest = tempfile::tempdir().unwrap();
    let fallback = tempfile::tempdir().unwrap();
    let peer = DeviceId([0x21; 32]).to_string();
    let staging = choose_incoming_staging(dest.path(), fallback.path(), &peer, "offer-resume").unwrap();
    assert!(staging.on_destination);

    // Partial 0.part (first 5 of 10 bytes) and complete 1.part with matching digest.
    std::fs::write(staging.dir.join("0.part"), b"hello").unwrap();
    let second = b"complete";
    std::fs::write(staging.dir.join("1.part"), second).unwrap();
    let files = vec![
        FileEntry {
            name: "a.bin".into(),
            size: 10,
            folder: None,
            blake3: Some(blake3::hash(b"hello12345").to_hex().to_string()),
        },
        FileEntry {
            name: "b.bin".into(),
            size: second.len() as u64,
            folder: None,
            blake3: Some(blake3::hash(second).to_hex().to_string()),
        },
    ];
    assert_eq!(received_lengths(&staging.dir, &files), vec![5, second.len() as u64]);

    // Removing the transfer cleans up `.nectarlink-incoming`, and `clean_incoming`
    // leaves recent partial files intact.
    let root = dest.path().join(INCOMING_STAGING_DIR);
    clean_incoming(&root);
    assert!(staging.dir.join("0.part").exists(), "recent partial file is kept");
    remove_incoming_staging(&staging.dir);
    assert!(!root.exists(), "empty .nectarlink-incoming root is removed");
}

#[test]
fn clean_incoming_removes_stale_web_share_part_files_and_empty_dirs() {
    let dest = tempfile::tempdir().unwrap();
    let fallback = tempfile::tempdir().unwrap();

    // Probing `incoming_staging_sub_dir` must not leave an empty `.nectarlink-incoming` behind.
    let sub = incoming_staging_sub_dir(dest.path(), fallback.path(), "web-share");
    assert_eq!(sub, dest.path().join(INCOMING_STAGING_DIR).join("web-share"));
    assert!(!dest.path().join(INCOMING_STAGING_DIR).exists());

    // Create a stale flat `.part` file inside `<dest>/.nectarlink-incoming/web-share/`.
    let (part, mut file) = create_web_share_part(&sub, "0123456789abcdef.part").unwrap();
    use std::io::Write;
    file.write_all(b"partial upload").unwrap();
    drop(file);
    let old = std::time::SystemTime::now() - KEEP_PARTIAL - Duration::from_secs(60);
    std::fs::OpenOptions::new().write(true).open(&part).unwrap().set_modified(old).unwrap();

    clean_incoming(&dest.path().join(INCOMING_STAGING_DIR));
    assert!(!part.exists(), "stale flat .part file must be deleted");
    assert!(!sub.exists(), "empty web-share dir must be removed");
    assert!(
        !dest.path().join(INCOMING_STAGING_DIR).exists(),
        "empty .nectarlink-incoming root must be removed"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn incoming_staging_and_part_writer_refuse_symlinks() {
    use std::os::unix::fs::symlink;

    let dest = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let fallback = tempfile::tempdir().unwrap();

    // Seed an "old" folder inside `outside` to prove `clean_incoming` never follows the symlink.
    let victim_dir = outside.path().join("victim");
    std::fs::create_dir_all(&victim_dir).unwrap();
    let victim_file = victim_dir.join("keep.txt");
    std::fs::write(&victim_file, b"precious").unwrap();
    let old = std::time::SystemTime::now() - KEEP_PARTIAL - Duration::from_secs(60);
    let _ = std::fs::OpenOptions::new().write(true).open(&victim_file).unwrap().set_modified(old);

    let link = dest.path().join(INCOMING_STAGING_DIR);
    symlink(outside.path(), &link).unwrap();

    // 1. `choose_incoming_staging` refuses the symlink and falls back safely.
    let chosen = choose_incoming_staging(dest.path(), fallback.path(), "peer1", "offer1").unwrap();
    assert!(!chosen.on_destination);
    assert_eq!(chosen.dir, fallback.path().join("peer1").join("offer1"));
    assert!(!outside.path().join("peer1").exists());

    // 2. `clean_incoming` aborts on the symlink and leaves `outside` untouched.
    clean_incoming(&link);
    assert!(victim_file.exists());

    // 3. `remove_incoming_staging` refuses a symlinked staging dir.
    let linked_offer = fallback.path().join("peer1").join("linked-offer");
    symlink(outside.path(), &linked_offer).unwrap();
    remove_incoming_staging(&linked_offer);
    assert!(victim_file.exists());

    // 4. `PartWriter::open` refuses a symlinked `.part` file without modifying its target.
    let part_link = chosen.dir.join("0.part");
    symlink(&victim_file, &part_link).unwrap();
    let open_err = PartWriter::open(part_link, 0, None, None).await;
    assert!(open_err.is_err(), "PartWriter::open must reject symlinked .part");
    assert_eq!(std::fs::read(&victim_file).unwrap(), b"precious");
}

#[cfg(windows)]
#[test]
fn incoming_staging_refuses_windows_ntfs_junction() {
    let dest = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let fallback = tempfile::tempdir().unwrap();

    let victim_dir = outside.path().join("victim");
    std::fs::create_dir_all(&victim_dir).unwrap();
    let victim_file = victim_dir.join("keep.txt");
    std::fs::write(&victim_file, b"precious").unwrap();

    let junction = dest.path().join(INCOMING_STAGING_DIR);
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&junction)
        .arg(outside.path())
        .status()
        .unwrap();
    assert!(status.success(), "mklink /J failed");

    let chosen = choose_incoming_staging(dest.path(), fallback.path(), "peer1", "offer1").unwrap();
    assert!(!chosen.on_destination);
    assert_eq!(chosen.dir, fallback.path().join("peer1").join("offer1"));
    assert!(!outside.path().join("peer1").exists());

    clean_incoming(&junction);
    assert!(victim_file.exists());

    remove_incoming_staging(&junction.join("peer1").join("offer1"));
    assert!(victim_file.exists());
}

#[test]
fn missing_volume_error_detected_early() {
    let missing = std::io::Error::new(std::io::ErrorKind::NotFound, "drive gone");
    assert!(is_missing_volume_error(Path::new("E:\\Downloads"), &missing));
    let denied = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "read only");
    assert!(!is_missing_volume_error(Path::new("C:\\Downloads"), &denied));

    #[cfg(windows)]
    {
        if let Some(drive) = ('D'..='Z').find(|d| !Path::new(&format!("{d}:\\")).exists()) {
            let fallback = tempfile::tempdir().unwrap();
            let missing_dest = PathBuf::from(format!("{drive}:\\NectarlinkMissing\\Downloads"));
            let err = choose_incoming_staging(&missing_dest, fallback.path(), "peer1", "offer1").unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
            assert!(!fallback.path().join("peer1").exists());
        }
    }
}

#[test]
fn windows_reparse_tag_classification_allows_cloud_files_and_rejects_redirects() {
    // Redirecting tags: symlinks, junctions/mount points, global reparse, WSL symlinks, AppExecLinks.
    assert!(is_redirecting_reparse_tag(0xA000_000C)); // IO_REPARSE_TAG_SYMLINK
    assert!(is_redirecting_reparse_tag(0xA000_0003)); // IO_REPARSE_TAG_MOUNT_POINT (NTFS junction)
    assert!(is_redirecting_reparse_tag(0xA000_0019)); // IO_REPARSE_TAG_GLOBAL_REPARSE
    assert!(is_redirecting_reparse_tag(0xA000_001D)); // IO_REPARSE_TAG_LX_SYMLINK
    assert!(is_redirecting_reparse_tag(0x8000_001B)); // IO_REPARSE_TAG_APPEXECLINK

    // Benign filter-driver tags: OneDrive / Cloud Files placeholders and NTFS dedup.
    assert!(!is_redirecting_reparse_tag(0x9000_001A)); // IO_REPARSE_TAG_CLOUD
    assert!(!is_redirecting_reparse_tag(0x9000_101A)); // IO_REPARSE_TAG_CLOUD_1
    assert!(!is_redirecting_reparse_tag(0x9000_601A)); // IO_REPARSE_TAG_CLOUD_6
    assert!(!is_redirecting_reparse_tag(0x9000_F01A)); // IO_REPARSE_TAG_CLOUD_F
    assert!(!is_redirecting_reparse_tag(0x8000_0013)); // IO_REPARSE_TAG_DEDUP
    assert!(!is_redirecting_reparse_tag(0x8000_0018)); // IO_REPARSE_TAG_WCI
    assert!(!is_redirecting_reparse_tag(0));
}

#[test]
fn open_safe_part_file_enforces_create_new_and_rejects_symlinks() {
    let dest = tempfile::tempdir().unwrap();
    let fallback = tempfile::tempdir().unwrap();
    let staging = choose_incoming_staging(dest.path(), fallback.path(), "localsend", "sess1").unwrap();
    let part = staging.dir.join("0.part");

    let f = open_safe_part_file(&part, true).unwrap();
    drop(f);
    assert_eq!(open_safe_part_file(&part, true).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
    // Resumable mode (`create_new = false`) succeeds on the existing regular file.
    assert!(open_safe_part_file(&part, false).is_ok());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("victim.txt");
        std::fs::write(&victim, b"untouched").unwrap();
        let link_part = staging.dir.join("1.part");
        symlink(&victim, &link_part).unwrap();
        assert!(open_safe_part_file(&link_part, true).is_err());
        assert!(open_safe_part_file(&link_part, false).is_err());
        assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
    }
}

// Unix paths only: on Windows `Path::join` writes `\`, so the fake mount table never matches.
#[cfg(unix)]
#[test]
fn linux_missing_mount_detection_covers_udisks2_two_level_and_single_level_mounts() {
    // udisks2 two-level `/run/media/$USER/<label>` and `/media/$USER/<label>`:
    // parent `/run/media/$USER` and `/media/$USER` exist on `/` (same st_dev as prefix).
    let exists_unplugged = |p: &Path| {
        matches!(p.to_str(), Some("/run/media" | "/run/media/alice" | "/media" | "/media/alice" | "/mnt"))
    };
    let dev_same_root = |_: &Path| Some(100u64);

    assert!(is_missing_linux_mount_with(
        Path::new("/run/media/alice/MyUSB/Nectarlink"),
        exists_unplugged,
        dev_same_root,
    ));
    assert!(is_missing_linux_mount_with(
        Path::new("/media/alice/MyUSB/Nectarlink"),
        exists_unplugged,
        dev_same_root,
    ));
    assert!(is_missing_linux_mount_with(Path::new("/mnt/nas/Nectarlink"), exists_unplugged, dev_same_root,));
    assert!(!is_missing_linux_mount_with(
        Path::new("/home/alice/Downloads"),
        exists_unplugged,
        dev_same_root,
    ));

    // When `/media/alice/MyUSB` is mounted, even a not-yet-created subfolder inside it is valid.
    let exists_mounted = |p: &Path| {
        matches!(
            p.to_str(),
            Some(
                "/media"
                    | "/media/alice"
                    | "/media/alice/MyUSB"
                    | "/run/media"
                    | "/run/media/alice"
                    | "/run/media/alice/MyUSB"
            )
        )
    };
    assert!(!is_missing_linux_mount_with(
        Path::new("/media/alice/MyUSB/NewFolder"),
        exists_mounted,
        dev_same_root,
    ));
    assert!(!is_missing_linux_mount_with(
        Path::new("/run/media/alice/MyUSB/NewFolder"),
        exists_mounted,
        dev_same_root,
    ));

    // Single-level `/media/usb/NewFolder`: `/media/usb` has a different st_dev from `/media`.
    let exists_single = |p: &Path| matches!(p.to_str(), Some("/media" | "/media/usb"));
    let dev_single = |p: &Path| match p.to_str() {
        Some("/media") => Some(100u64),
        Some("/media/usb") => Some(200u64),
        _ => None,
    };
    assert!(!is_missing_linux_mount_with(Path::new("/media/usb/NewFolder"), exists_single, dev_single,));
}

#[test]
fn incoming_staging_sub_dir_creates_missing_save_to_and_create_web_share_part_is_atomic() {
    let base = tempfile::tempdir().unwrap();
    let fallback = tempfile::tempdir().unwrap();
    let not_created_yet = base.path().join("fresh-receive-dir");
    assert!(!not_created_yet.exists());

    let sub = incoming_staging_sub_dir(&not_created_yet, fallback.path(), "web-share");
    assert!(not_created_yet.is_dir(), "save_to should be created if missing");
    assert_eq!(sub, not_created_yet.join(INCOMING_STAGING_DIR).join("web-share"));
    assert!(!not_created_yet.join(INCOMING_STAGING_DIR).exists());

    // Atomic create-dir + create-part keeps `.nectarlink-incoming/web-share` alive while a part exists.
    let (part_path, file) = create_web_share_part(&sub, "aabbccdd11223344.part").unwrap();
    drop(file);
    assert!(part_path.is_file());
    remove_empty_staging_sub_dir(&sub);
    assert!(part_path.is_file(), "non-empty staging dir must stay while a part file exists");
    std::fs::remove_file(&part_path).unwrap();
    remove_empty_staging_sub_dir(&sub);
    assert!(!not_created_yet.join(INCOMING_STAGING_DIR).exists());
}

#[tokio::test]
async fn part_writer_open_truncates_and_resumes_existing_part_file() {
    let dest = tempfile::tempdir().unwrap();
    let fallback = tempfile::tempdir().unwrap();
    let staging = choose_incoming_staging(dest.path(), fallback.path(), "peer1", "offer1").unwrap();
    let part = staging.dir.join("0.part");
    std::fs::write(&part, b"0123456789abcdef").unwrap();

    // Resetting to 0 truncates the corrupt part file (including on Windows where append-only fails set_len).
    let mut writer = PartWriter::open(part.clone(), 0, None, None).await.unwrap();
    writer.write(b"fresh".to_vec()).await.unwrap();
    writer.settle().await.unwrap();
    drop(writer);
    assert_eq!(std::fs::read(&part).unwrap(), b"fresh");

    // Truncating to a shorter prefix and resuming writes at the new end.
    let mut writer = PartWriter::open(part.clone(), 3, None, None).await.unwrap();
    writer.write(b"XY".to_vec()).await.unwrap();
    writer.settle().await.unwrap();
    drop(writer);
    assert_eq!(std::fs::read(&part).unwrap(), b"freXY");

    // Resuming at the exact current length appends cleanly without overwriting earlier bytes.
    let mut writer = PartWriter::open(part.clone(), 5, None, None).await.unwrap();
    writer.write(b"!".to_vec()).await.unwrap();
    writer.settle().await.unwrap();
    drop(writer);
    assert_eq!(std::fs::read(&part).unwrap(), b"freXY!");
}

#[test]
fn staging_cleanup_never_deletes_outside_empty_dirs_through_link() {
    fn link_dir(target: &Path, link: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .status()
                .unwrap();
            assert!(status.success(), "mklink /J failed");
        }
    }

    let dest = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let fallback = tempfile::tempdir().unwrap();

    let outside_offer = outside.path().join("peer1").join("offer1");
    let outside_web = outside.path().join("web-share");
    std::fs::create_dir_all(&outside_offer).unwrap();
    std::fs::create_dir_all(&outside_web).unwrap();

    let link = dest.path().join(INCOMING_STAGING_DIR);
    link_dir(outside.path(), &link);

    let chosen = choose_incoming_staging(dest.path(), fallback.path(), "peer1", "offer1").unwrap();
    assert!(!chosen.on_destination);
    assert!(outside_offer.is_dir(), "must not delete empty offer dir through linked staging root");
    assert!(outside.path().join("peer1").is_dir(), "must not delete empty bucket dir through link");

    let sub = incoming_staging_sub_dir(dest.path(), fallback.path(), "web-share");
    assert_eq!(sub, fallback.path().join("web-share"));
    assert!(outside_web.is_dir(), "must not delete empty sub-dir through linked staging root");

    remove_empty_staging_sub_dir(&link.join("web-share"));
    assert!(outside_web.is_dir(), "remove_empty_staging_sub_dir must not follow linked staging root");

    // Also test a real `.nectarlink-incoming` containing a symlinked/junctioned `<bucket>`.
    let dest2 = tempfile::tempdir().unwrap();
    let outside2 = tempfile::tempdir().unwrap();
    let outside2_offer = outside2.path().join("offer2");
    std::fs::create_dir_all(&outside2_offer).unwrap();
    let real_root = dest2.path().join(INCOMING_STAGING_DIR);
    std::fs::create_dir_all(&real_root).unwrap();
    link_dir(outside2.path(), &real_root.join("peer2"));

    let chosen2 = choose_incoming_staging(dest2.path(), fallback.path(), "peer2", "offer2").unwrap();
    assert!(!chosen2.on_destination);
    assert!(outside2_offer.is_dir(), "must not delete empty offer dir through linked bucket dir");
}

#[test]
fn a_complete_part_is_read_only_until_its_digest_was_checked() {
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("0.part");
    let content = vec![7u8; 2 * 1024 * 1024];
    let digest = blake3::hash(&content).to_hex().to_string();
    let size = content.len() as u64;
    let offered =
        |digest: &str| [FileEntry { name: "a".into(), size, folder: None, blake3: Some(digest.into()) }];
    std::fs::write(&part, &content).unwrap();
    assert_eq!(received_lengths(dir.path(), &offered(&digest)), [size]);

    // Other bytes with the same size and time: only reading them would tell.
    let time = std::fs::metadata(&part).unwrap().modified().unwrap();
    let change = |time| {
        std::fs::write(&part, vec![8u8; content.len()]).unwrap();
        std::fs::File::options().write(true).open(&part).unwrap().set_modified(time).unwrap();
    };
    change(time);
    assert_eq!(received_lengths(dir.path(), &offered(&digest)), [size], "not read a second time");
    // Written to since, or offered as something else: read again.
    change(time + Duration::from_secs(5));
    assert_eq!(received_lengths(dir.path(), &offered(&digest)), [0]);
    let other = blake3::hash(b"other").to_hex().to_string();
    assert_eq!(received_lengths(dir.path(), &offered(&other)), [0]);
}

#[test]
fn a_part_longer_than_the_offered_file_starts_over() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("0.part"), b"too much").unwrap();
    let file = |blake3| [FileEntry { name: "a".into(), size: 3, folder: None, blake3 }];
    assert_eq!(received_lengths(dir.path(), &file(None)), [0]);
    assert_eq!(received_lengths(dir.path(), &file(Some(blake3::hash(b"too").to_hex().to_string()))), [0]);
}

#[test]
fn a_transfer_stopped_yesterday_can_go_on_and_other_leftovers_go() {
    let dir = tempfile::tempdir().unwrap();
    let offer = dir.path().join(DeviceId([7; 32]).to_string()).join("offer");
    let session = dir.path().join("localsend").join("session");
    let yesterday = std::time::SystemTime::now() - Duration::from_secs(24 * 60 * 60);
    for folder in [&offer, &session] {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("0.part"), b"half").unwrap();
        std::fs::File::options()
            .write(true)
            .open(folder.join("0.part"))
            .unwrap()
            .set_modified(yesterday)
            .unwrap();
        filetime_backdate_dir(folder, yesterday).unwrap();
    }
    clean_incoming(dir.path());
    assert!(offer.join("0.part").exists(), "its sender still has it queued");
    assert!(!session.exists(), "nobody goes on with this one");
}

#[test]
fn making_room_removes_the_oldest_unused_transfer_first_and_only_as_needed() {
    let root = tempfile::tempdir().unwrap();
    let peer = DeviceId([8; 32]).to_string();
    let part = |id: &str, hours: u64| {
        let dir = root.path().join(&peer).join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("0.part");
        std::fs::write(&part, b"half").unwrap();
        let time = std::time::SystemTime::now() - Duration::from_secs(hours * 3600);
        std::fs::File::options().write(true).open(&part).unwrap().set_modified(time).unwrap();
        part
    };
    let (receiving, oldest, older, newest) =
        (part("receiving", 90), part("oldest", 80), part("older", 40), part("newest", 2));
    let in_use = |of: &str, id: &str| of == peer && id == "receiving";
    let sender = DeviceId([8; 32]);
    // Room comes with the second one gone.
    make_room(root.path(), &sender, in_use, |more| more > 0 || !older.exists());
    assert!(!oldest.exists() && !older.exists());
    assert!(newest.exists() && receiving.exists());
    // All of them have to go: the one being received stays all the same.
    make_room(root.path(), &sender, in_use, |more| more > 0);
    assert!(!newest.exists() && receiving.exists());
}

#[test]
fn making_room_starts_with_the_senders_own_and_removes_none_for_what_cant_fit() {
    let root = tempfile::tempdir().unwrap();
    let (sender, other) = (DeviceId([8; 32]), DeviceId([9; 32]));
    let part = |of: &DeviceId, id: &str, hours: u64| {
        let dir = root.path().join(of.to_string()).join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("0.part");
        std::fs::write(&part, b"half").unwrap();
        let time = std::time::SystemTime::now() - Duration::from_secs(hours * 3600);
        std::fs::File::options().write(true).open(&part).unwrap().set_modified(time).unwrap();
        part
    };
    let (theirs, own, own_new) = (part(&other, "a", 90), part(&sender, "b", 40), part(&sender, "c", 2));
    let in_use = |_: &str, _: &str| false;

    // 13 bytes are needed, and all three are 12.
    make_room(root.path(), &sender, in_use, |more| more >= 13);
    assert!(theirs.exists() && own.exists() && own_new.exists());

    // Room for one is enough, then for two, then for all.
    make_room(root.path(), &sender, in_use, |more| more > 0 || !own.exists());
    assert!(theirs.exists() && !own.exists() && own_new.exists(), "the sender's oldest, not the oldest");
    make_room(root.path(), &sender, in_use, |more| more > 0 || !own_new.exists());
    assert!(theirs.exists() && !own_new.exists());
    make_room(root.path(), &sender, in_use, |more| more > 0);
    assert!(!theirs.exists(), "another device's only when that's what it takes");
}

#[test]
fn freed_space_counts_where_transfers_are_staged() {
    let mib = 1024 * 1024;
    let need = 10 * mib + SPACE_MARGIN;
    let fits = |staging, dest, on_dest, more| has_space_once_freed(staging, dest, on_dest, 10 * mib, more);
    assert!(!fits(Some(need - mib), Some(need - mib), true, 0));
    assert!(fits(Some(need - mib), Some(need - mib), true, mib));
    assert!(!fits(Some(need - mib), Some(need - mib), true, mib - 1));
    // Staged on another drive than the one files are saved on: that one gains nothing.
    assert!(!fits(Some(need), Some(need - mib), false, mib));
    assert!(fits(Some(need - mib), Some(need), false, mib));
    // Both on one drive.
    assert!(fits(Some(need - mib), Some(need - mib), false, mib));
    assert!(fits(None, None, false, 0), "unknown never blocks");
}

#[test]
fn a_saved_file_gets_a_free_name_and_leaves_nothing_where_it_was() {
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(to.path().join("a.txt"), b"there").unwrap();
    let part = from.path().join("0.part");
    std::fs::write(&part, b"new").unwrap();
    let saved = put_under_free_name(to.path(), "a.txt", &part).unwrap();
    assert_eq!(saved, to.path().join("a (2).txt"));
    assert_eq!(std::fs::read(&saved).unwrap(), b"new");
    assert!(!part.exists());
    // One that can't be moved leaves no empty file with its name.
    assert!(put_under_free_name(to.path(), "b.txt", &from.path().join("gone")).is_err());
    assert!(!to.path().join("b.txt").exists());
}

#[test]
fn a_name_that_looks_free_but_isnt_gives_way_to_the_next_number() {
    use std::io::ErrorKind;
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(to.path().join("a (2).txt"), b"there").unwrap();
    let part = from.path().join("0.part");
    std::fs::write(&part, b"new").unwrap();
    // Android's list of files has these as another app's: nothing shows until one is made.
    let hidden = [("a.txt", ErrorKind::AlreadyExists), ("a (3).txt", ErrorKind::PermissionDenied)];
    let mut tried = Vec::new();
    let (saved, moved) = at_free_name(to.path(), "a.txt", |path| {
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        tried.push(name.clone());
        match hidden.iter().find(|(hidden, _)| *hidden == name) {
            Some((_, refusal)) => Err((*refusal).into()),
            None => move_or_hold(&part, path),
        }
    })
    .unwrap();
    assert_eq!(tried, ["a.txt", "a (3).txt", "a (4).txt"]);
    assert_eq!(saved, to.path().join("a (4).txt"));
    assert!(moved);
    assert_eq!(std::fs::read(&saved).unwrap(), b"new");
    assert_eq!(std::fs::read(to.path().join("a (2).txt")).unwrap(), b"there");
    assert_eq!(std::fs::read_dir(to.path()).unwrap().count(), 2, "nothing left of a check");
}

#[test]
fn refused_names_end_in_a_random_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut tried = Vec::new();
    let refused = at_free_name(dir.path(), "a.txt", |path| -> std::io::Result<()> {
        tried.push(path.file_name().unwrap().to_str().unwrap().to_owned());
        Err(std::io::ErrorKind::PermissionDenied.into())
    });
    assert_eq!(refused.unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
    assert_eq!(tried.len(), MAX_REFUSED as usize + 1);
    assert_eq!(tried[MAX_REFUSED as usize - 1], format!("a ({MAX_REFUSED}).txt"));
    let random = tried.last().unwrap();
    assert!(random.len() > "a (10000).txt".len() && random.ends_with(").txt"), "{random}");
}

#[test]
fn a_folder_that_takes_nothing_says_so_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("gone");
    for (kind, folder) in [
        // No file can be made there.
        (std::io::ErrorKind::PermissionDenied, gone.as_path()),
        // Another name wouldn't help.
        (std::io::ErrorKind::StorageFull, dir.path()),
    ] {
        let mut tries = 0;
        let refused = at_free_name(folder, "a.txt", |_| -> std::io::Result<()> {
            tries += 1;
            Err(kind.into())
        });
        assert_eq!((refused.unwrap_err().kind(), tries), (kind, 1));
    }
}

#[test]
fn half_received_files_stay_out_of_galleries_and_nothing_is_left_of_that() {
    let dir = tempfile::tempdir().unwrap();
    let (save_to, fallback) = (dir.path().join("Download"), dir.path().join("incoming"));
    let root = save_to.join(INCOMING_STAGING_DIR);
    let first = choose_incoming_staging(&save_to, &fallback, "peer", "one").unwrap();
    let second = choose_incoming_staging(&save_to, &fallback, "peer", "two").unwrap();
    assert!(first.on_destination && root.join(NO_MEDIA).is_file());

    remove_incoming_staging(&first.dir);
    clean_incoming(&root);
    assert!(root.join(NO_MEDIA).is_file(), "another transfer is still there");
    remove_incoming_staging(&second.dir);
    assert!(!root.exists());
}

#[test]
fn a_full_drive_is_told_from_other_failures_to_save() {
    for kind in [std::io::ErrorKind::StorageFull, std::io::ErrorKind::QuotaExceeded] {
        let (code, _, failure) = save_failure(&kind.into());
        assert_eq!((code, failure), (ErrorCode::Busy, TransferFailure::NoSpace), "{kind:?}");
    }
    let (code, _, failure) = save_failure(&std::io::ErrorKind::PermissionDenied.into());
    assert_eq!(code, ErrorCode::Internal);
    assert!(matches!(failure, TransferFailure::Other(_)), "{failure:?}");
}

/// 5,000 files of one name may come in one offer: each goes on where the last one stopped.
#[test]
fn many_files_of_one_name_dont_look_through_every_number() {
    let dir = tempfile::tempdir().unwrap();
    let mut next = 1;
    let take = |next: &mut u32| {
        at_free_name_from(dir.path(), "a.txt", next, |path| std::fs::write(path, b"x")).unwrap().0
    };
    assert_eq!(take(&mut next), dir.path().join("a.txt"));
    std::fs::write(dir.path().join("a (3).txt"), b"there").unwrap();
    assert_eq!(take(&mut next), dir.path().join("a (2).txt"));
    assert_eq!(take(&mut next), dir.path().join("a (4).txt"), "never over one that's there");
    // Past the last number a name is random, and stays so.
    next = LAST_NUMBER + 1;
    let random = take(&mut next);
    assert!(random.exists() && next == LAST_NUMBER + 1, "{random:?}");
    assert_ne!(take(&mut next), random);
}

#[test]
fn a_second_transfer_counts_what_the_first_still_brings() {
    let root = tempfile::tempdir().unwrap();
    let staging = |name: &str| {
        let dir = root.path().join(name);
        std::fs::create_dir(&dir).unwrap();
        IncomingStaging { dir, on_destination: true }
    };
    let (first, second) = (staging("first"), staging("second"));
    let file = |size| FileEntry { name: "a.mp4".into(), size, blake3: None, folder: None };
    let coming = |staging: &IncomingStaging| Coming::new(staging, root.path(), &[file(60), file(40)], 5);

    // Other tests may be receiving at the same time: only what this adds counts.
    let first_room = set_room_aside(coming(&first), |_| true).unwrap();
    assert_eq!(first_room.0.still_needs(&second.dir), 105);
    std::fs::write(first.dir.join("0.part"), [0u8; 50]).unwrap();
    assert_eq!(first_room.0.still_needs(&second.dir), 55, "what's written is off the drive's free space");
    assert!(needed_by_others(&second.dir) >= 55);
    assert!(set_room_aside(coming(&second), |others| others(&second.dir) < 55).is_err());
    // Another begins while this one looks: it looks again, with that one counted. And room can be
    // given back meanwhile.
    let (looks, third) = (std::cell::Cell::new(0), std::cell::RefCell::new(None));
    let second_room = set_room_aside(coming(&second), |others| {
        looks.set(looks.get() + 1);
        if looks.get() == 1 {
            *third.borrow_mut() = Some(set_room_aside(coming(&second), |_| true).unwrap());
            return true;
        }
        assert!(others(&second.dir) >= 55 + 105);
        true
    });
    assert!(looks.get() >= 2 && second_room.is_ok());
    drop((second_room, third));
    let first_coming = first_room.0.clone();
    drop(first_room);
    let there = arriving_now().iter().any(|c| std::sync::Arc::ptr_eq(c, &first_coming));
    assert!(!there, "given back");
}
