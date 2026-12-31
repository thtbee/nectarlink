// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[cfg(windows)]
#[test]
fn only_connecting_or_disconnecting_counts_as_a_link_change() {
    let phone = DeviceId([0x5a; 32]);
    assert!(online_changed(phone, true), "first time online");
    assert!(!online_changed(phone, true), "a new round-trip time isn't a change");
    assert!(online_changed(phone, false));
    assert!(!online_changed(phone, false));
    assert!(online_changed(phone, true));
}

#[cfg(windows)]
#[test]
fn clearing_a_phone_folder_keeps_files_that_never_reached_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Pixel");
    std::fs::create_dir_all(root.join("DCIM").join("empty")).unwrap();
    std::fs::write(root.join("DCIM").join("mine.txt"), b"not on the phone").unwrap();
    assert_eq!(cleanup_sync_root_dir(&root), 1);
    assert_eq!(std::fs::read(root.join("DCIM").join("mine.txt")).unwrap(), b"not on the phone");
    assert!(!root.join("DCIM").join("empty").exists(), "empty folders go");

    std::fs::remove_file(root.join("DCIM").join("mine.txt")).unwrap();
    cleanup_sync_root_dir(&root);
    assert!(!root.exists(), "nothing kept: the folder goes");
}

/// A path past 259 characters, where a plain Windows call finds nothing.
#[cfg(windows)]
#[test]
fn a_file_under_a_long_path_is_kept_too() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Pixel");
    let folder =
        (0..6).fold(root.clone(), |path, _| path.join("a folder with quite a long name in it 1234567890"));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("mine.txt");
    assert!(file.as_os_str().len() > 300);
    std::fs::write(&file, b"not on the phone").unwrap();
    assert_eq!(local_state(&file), LocalState::NeedsUpload);
    assert!(!removable(&file));
    cleanup_sync_root_dir(&root);
    assert_eq!(std::fs::read(&file).unwrap(), b"not on the phone");
    // What Windows says nothing about is never taken for the phone's.
    assert_eq!(local_state(&folder.join("missing.txt")), LocalState::Unknown);
    assert!(!removable(&folder.join("missing.txt")));
}

#[cfg(windows)]
#[test]
fn long_paths_get_the_form_windows_needs() {
    let text = |path: &str| String::from_utf16(&wide_path(Path::new(path))).unwrap();
    assert_eq!(text(r"C:\Users\a.txt"), "C:\\Users\\a.txt\0");
    let long = "x".repeat(260);
    assert_eq!(text(&format!(r"C:\Users/{long}")), format!("\\\\?\\C:\\Users\\{long}\0"));
    assert_eq!(text(&format!(r"\\pc\share\{long}")), format!("\\\\?\\UNC\\pc\\share\\{long}\0"));
    assert_eq!(text(&format!(r"\\?\C:\{long}")), format!("\\\\?\\C:\\{long}\0"), "already in it");
}

#[cfg(windows)]
#[test]
fn what_still_has_to_be_sent_is_found_again() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("Trip").join("Day 1")).unwrap();
    std::fs::write(dir.path().join("Trip").join("Day 1").join("a.jpg"), b"jpg").unwrap();
    std::fs::write(dir.path().join("notes.txt"), b"mine").unwrap();
    std::fs::write(dir.path().join("~$notes.docx"), b"lock").unwrap();
    std::fs::write(dir.path().join(".hidden"), b"hidden").unwrap();
    let mut found = unsent_items(dir.path());
    found.sort();
    // A new folder brings what's in it along.
    assert_eq!(found, ["Trip", "notes.txt"]);
}

/// A save during the upload: the file isn't taken for what was sent.
#[cfg(windows)]
#[test]
fn a_file_saved_while_it_was_sent_isnt_marked_as_the_phones() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, b"first").unwrap();
    let before = file_stamp(&path).unwrap();
    assert_eq!(file_stamp(&path), Some(before), "reading it changes nothing");
    std::fs::write(&path, b"second, longer").unwrap();
    assert_eq!(mark_sent(&path, before, None), Marked::ChangedSince);
    assert_eq!(local_state(&path), LocalState::NeedsUpload);
    assert_eq!(std::fs::read(&path).unwrap(), b"second, longer");
    assert_eq!(file_stamp(&dir.path().join("missing")), None);
}

/// Files that aren't the phone's copies are never replaced by its version,
/// and neither is one another program has open.
#[cfg(windows)]
#[test]
fn only_a_copy_of_the_phones_file_is_replaced_by_its_new_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, b"mine").unwrap();
    let version = PhoneVersion { size: 9, modified: 1_700_000_000_000 };
    assert_eq!(placeholder_version(&path), None);
    assert_eq!(show_version(&path, version, None), Err(NotShown::Kept));
    let open = std::fs::File::open(&path).unwrap();
    assert_eq!(show_version(&path, version, None), Err(NotShown::InUse));
    drop(open);
    assert_eq!(std::fs::read(&path).unwrap(), b"mine");
}

/// A plain file whose copy is on the phone makes way for the phone's own, but
/// never with a save in it that isn't.
#[cfg(windows)]
#[test]
fn a_file_sent_beside_the_phones_goes_only_as_it_was_sent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invoice.pdf");
    std::fs::write(&path, b"mine").unwrap();
    // It isn't made from anything the phone has.
    let here = version_here(&std::fs::metadata(&path).unwrap());
    assert_eq!(here.size, 4);
    assert_eq!(shown_version(&path, here), None);

    let before = file_stamp(&path).unwrap();
    std::fs::write(&path, b"mine, saved again").unwrap();
    assert!(!remove_sent(&path, before));
    assert_eq!(std::fs::read(&path).unwrap(), b"mine, saved again");

    let before = file_stamp(&path).unwrap();
    let open = std::fs::File::open(&path).unwrap();
    assert!(!remove_sent(&path, before), "a program has it open");
    drop(open);
    assert!(remove_sent(&path, before));
    assert!(!path.exists());
    assert!(!remove_sent(&path, before));
}

#[cfg(windows)]
#[test]
fn a_taken_name_gets_a_number_before_its_extension() {
    assert_eq!(numbered("Docs/a (conflict).txt", 2), "Docs/a (conflict) 2.txt");
    assert_eq!(numbered("Docs.old/README", 3), "Docs.old/README 3");
    assert_eq!(numbered(".profile", 2), ".profile 2");
}

#[cfg(windows)]
#[test]
fn files_the_phone_never_had_are_never_removed_as_gone() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("Mine").join("deeper")).unwrap();
    std::fs::write(dir.path().join("Mine").join("deeper").join("notes.txt"), b"mine").unwrap();
    std::fs::write(dir.path().join("dropped.txt"), b"mine too").unwrap();
    // Plain files and folders aren't placeholders: they're waiting to go to the phone.
    assert!(!removable(&dir.path().join("dropped.txt")));
    assert!(!removable(&dir.path().join("Mine")));
}

#[cfg(windows)]
#[test]
fn builds_placeholder_metadata_for_files_and_folders() {
    let file_entry =
        StorageEntry { name: "photo.jpg".into(), size: 42_000, modified: 1_700_000_000_000, is_dir: false };
    let wide_file = to_wide_null(&file_entry.name);
    let id_file = b"DCIM/photo.jpg";
    let info_file = build_placeholder_create_info(&file_entry, &wide_file, id_file);
    assert_eq!(info_file.FsMetadata.FileSize, 42_000);
    assert_eq!(info_file.FsMetadata.BasicInfo.FileAttributes, FILE_ATTRIBUTE_NORMAL.0);
    assert_eq!(info_file.FsMetadata.BasicInfo.LastWriteTime, unix_ms_to_filetime_ticks(1_700_000_000_000));
    assert_eq!(info_file.FileIdentityLength, id_file.len() as u32);

    let dir_entry =
        StorageEntry { name: "Camera".into(), size: 999, modified: 1_700_000_000_000, is_dir: true };
    let wide_dir = to_wide_null(&dir_entry.name);
    let id_dir = b"DCIM/Camera";
    let info_dir = build_placeholder_create_info(&dir_entry, &wide_dir, id_dir);
    assert_eq!(info_dir.FsMetadata.FileSize, 0);
    assert_eq!(info_dir.FsMetadata.BasicInfo.FileAttributes, FILE_ATTRIBUTE_DIRECTORY.0);
}

#[cfg(windows)]
#[test]
fn interns_callback_context_per_device_id() {
    let (a, b) = (DeviceId([7; 32]), DeviceId([8; 32]));
    let ptr_a1 = intern_device_id(a);
    let ptr_a2 = intern_device_id(a);
    let ptr_b = intern_device_id(b);
    assert_eq!(ptr_a1, ptr_a2);
    assert_ne!(ptr_a1, ptr_b);
    unsafe {
        assert_eq!(*(ptr_a1 as *const DeviceId), a);
        assert_eq!(*(ptr_b as *const DeviceId), b);
    }
}

#[cfg(windows)]
#[test]
fn tells_the_recycle_bin_from_other_places() {
    let sid = r"S-1-5-21-2865464217-720333437-3579293112-1001";
    assert!(in_recycle_bin(&PathBuf::from(format!(r"C:\$Recycle.Bin\{sid}\$RLCDX5R"))));
    assert!(in_recycle_bin(&PathBuf::from(format!(r"D:\$RECYCLE.BIN\{sid}\$R9SKX8B.txt"))));
    assert!(in_recycle_bin(&PathBuf::from(format!(r"\\?\C:\$Recycle.Bin\{sid}\$R1"))));
    assert!(in_recycle_bin(&PathBuf::from(format!(
        r"\\?\Volume{{5b1a3a40-8c2f-4c3e-9e7e-2f0a6b4d9c11}}\$Recycle.Bin\{sid}\$R2"
    ))));
    assert!(!in_recycle_bin(Path::new(r"C:\$Recycle.Bin")));
    assert!(!in_recycle_bin(Path::new(r"C:\Users\alice\$Recycle.Bin\x")));
    assert!(!in_recycle_bin(Path::new(r"C:\Users\alice\Desktop\Camera")));
    assert!(!in_recycle_bin(Path::new(r"C:\$Recycle.Binder\x")));
}

#[cfg(windows)]
#[test]
fn only_what_is_here_leaves_unless_a_folder_goes_to_the_recycle_bin() {
    // A folder going to the Recycle Bin leaves without a look inside:
    // what's only on the phone is dropped from it first.
    assert!(may_leave(true, true, || panic!("not needed")));
    assert!(may_leave(true, false, || true));
    assert!(!may_leave(true, false, || false));
    // A file needs its data here, wherever it goes.
    assert!(may_leave(false, true, || true));
    assert!(!may_leave(false, true, || false));
    assert!(!may_leave(false, false, || false));
}

#[cfg(windows)]
#[test]
fn a_renamed_file_is_remembered_by_its_new_place() {
    let content = |id| Content { id, size: 3, written: 5, changed: 0 };
    let mut renamed = HashMap::new();
    note_renamed(&mut renamed, "Docs/a.txt", "Docs/B.txt", Some(content(1)));
    assert_eq!(renamed.get("docs/b.txt"), Some(&content(1)));
    // Its folder is renamed before anybody looked at it.
    note_renamed(&mut renamed, "Docs", "Old/Docs", None);
    assert_eq!(renamed.get("old/docs/b.txt"), Some(&content(1)));
    assert_eq!(renamed.len(), 1);
    // One that was changed takes its name: nothing speaks for that one.
    note_renamed(&mut renamed, "Old/Docs/changed.txt", "Old/Docs/b.txt", None);
    assert!(renamed.is_empty());
    // Another letter case is the same place.
    note_renamed(&mut renamed, "a.txt", "A.txt", Some(content(2)));
    note_renamed(&mut renamed, "A.txt", "a.TXT", Some(content(2)));
    assert_eq!(renamed.get("a.txt"), Some(&content(2)));
}

#[cfg(windows)]
#[test]
fn a_removed_folder_covers_what_is_inside_it() {
    assert!(is_within("DCIM", "DCIM"));
    assert!(is_within("DCIM/Camera/a.jpg", "DCIM"));
    assert!(!is_within("DCIM2/a.jpg", "DCIM"));
    assert!(!is_within("DC", "DCIM"));
}

#[cfg(windows)]
#[test]
fn maps_the_phone_s_answer_to_a_delete() {
    use nectarlink_core::Error;
    assert_eq!(delete_status(Ok(())), STATUS_SUCCESS);
    assert_eq!(delete_status(Err(Error::NotFound)), STATUS_SUCCESS);
    assert_eq!(delete_status(Err(Error::Offline)), STATUS_CLOUD_NETWORK_UNAVAILABLE);
    assert_eq!(delete_status(Err(Error::Denied)), STATUS_ACCESS_DENIED);
    assert_eq!(delete_status(Err(Error::Unsupported)), STATUS_ACCESS_DENIED);
    assert_eq!(delete_status(Err(Error::TooLarge)), STATUS_CLOUD_UNSUCCESSFUL);
}

#[cfg(windows)]
#[test]
fn only_hidden_files_the_phone_had_go_back_to_it() {
    let shown = Some(PhoneVersion { size: 1, modified: 1 });
    let file = |rel: &str, shown| Item { rel: rel.into(), kind: Kind::File(shown) };
    let folder = |rel: &str| Item { rel: rel.into(), kind: Kind::Folder { listed: true } };
    let items = [
        folder("Notes"),
        file("Notes/a.md", shown),
        file("Notes/.nomedia", shown),
        file("Notes/.made-here", None),
        file("Notes/.trashed-1700000000-old.jpg", shown),
        folder("Notes/.vault"),
        folder("Notes/.vault/plugins"),
        file("Notes/.vault/plugins/x.json", shown),
        file("Notes/.vault/made-here.json", None),
        folder("Notes/.git"),
        file("Notes/.git/HEAD", None),
    ];
    let mut found: Vec<String> = hidden_from_phone(&items).into_iter().collect();
    found.sort();
    assert_eq!(
        found,
        ["Notes/.nomedia", "Notes/.vault", "Notes/.vault/plugins", "Notes/.vault/plugins/x.json"]
    );
}

/// "Always keep" is only undone by a delete that's certain.
#[cfg(windows)]
#[test]
fn a_kept_file_goes_only_when_it_was_surely_deleted_on_the_phone() {
    let listed = |same, nothing, several| Listed { same, internal: true, nothing, several };
    let (same, other, unknown) = (Some(true), Some(false), None);
    assert!(goes(true, false, listed(same, false, false)));
    for doubt in [
        listed(other, false, false),
        listed(unknown, false, false),
        listed(same, true, false),
        listed(same, true, true),
    ] {
        assert!(!goes(true, false, doubt), "{doubt:?}");
    }
    // A card that's failing can list a part of its files.
    let card = Listed { internal: false, ..listed(same, false, false) };
    assert!(!goes(true, false, card) && goes(false, false, card));
    // Any other download, as before 0.1.9, but for another card and an emptied folder.
    assert!(
        goes(false, false, listed(same, false, false)) && goes(false, false, listed(unknown, false, false))
    );
    assert!(goes(false, false, listed(same, true, false)), "the last one in its folder");
    assert!(
        !goes(false, false, listed(other, false, false)) && !goes(false, false, listed(same, true, true))
    );
    // What stayed once stays, however the folder looks later.
    assert!(!goes(true, true, listed(same, false, false)) && !goes(false, true, listed(same, false, false)));
}

#[cfg(windows)]
#[test]
fn a_folder_thats_gone_isnt_taken_for_the_same_when_its_back() {
    let on = |folder: &str, id: &str| (folder.to_owned(), id.to_owned());
    let mut storages = HashMap::from([
        on("", "internal"),
        on("DCIM", "internal"),
        on("DCIM/Trip", "internal"),
        on("SD card", "1A2B-3C4D"),
        on("SD card/DCIM", "1A2B-3C4D"),
        on("SD cards", "internal"),
    ]);
    folder_gone(&mut storages, "SD card");
    folder_gone(&mut storages, "DCIM");
    let mut left: Vec<&str> = storages.keys().map(String::as_str).collect();
    left.sort_unstable();
    // The phone's own at the top is still known not to be a card.
    assert_eq!(left, ["", "DCIM", "SD cards"]);
}

/// Plain files and folders (no placeholders) are all here: a folder
/// made on the PC that hasn't reached the phone yet can leave.
#[cfg(windows)]
#[test]
fn plain_files_and_folders_are_all_here() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Trip");
    std::fs::create_dir_all(folder.join("Day 1")).unwrap();
    std::fs::write(folder.join("Day 1").join("a.jpg"), b"jpg").unwrap();
    assert!(all_here(&folder, true));
    assert!(!never_opened(&folder) && !never_opened(&folder.join("missing")));
    assert!(all_here(&folder.join("Day 1").join("a.jpg"), false));
    assert!(!all_here(&folder.join("missing.jpg"), false));
    // Nothing to drop, and turning plain files "back" leaves them be.
    assert!(make_files_plain(&folder, true, false).unwrap().is_empty());
    assert!(drop_cloud_only(&folder).unwrap());
    revert_tree(&folder, true).unwrap();
    assert_eq!(std::fs::read(folder.join("Day 1").join("a.jpg")).unwrap(), b"jpg");
}

#[cfg(windows)]
#[test]
fn only_a_placeholder_can_have_its_data_on_the_phone() {
    const SPARSE: u32 = 0x0000_0200;
    const OFFLINE: u32 = 0x0000_1000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    const NORMAL: u32 = 0x0000_0080;
    let state = |flags: &[CF_PLACEHOLDER_STATE]| CF_PLACEHOLDER_STATE(flags.iter().map(|f| f.0).sum());
    let plain = state(&[]);
    // A plain file is here whatever its attributes: sparse, just
    // added, or marked by other software.
    assert_eq!(file_data(plain, NORMAL), FileData::Here);
    assert_eq!(file_data(plain, SPARSE), FileData::Here);
    assert_eq!(file_data(plain, OFFLINE | RECALL_ON_DATA_ACCESS), FileData::Here);
    // A downloaded placeholder is here, in sync or changed here.
    let downloaded = state(&[CF_PLACEHOLDER_STATE_PLACEHOLDER, CF_PLACEHOLDER_STATE_IN_SYNC]);
    assert_eq!(file_data(downloaded, NORMAL), FileData::Here);
    assert_eq!(file_data(downloaded, SPARSE), FileData::Here);
    assert_eq!(file_data(state(&[CF_PLACEHOLDER_STATE_PLACEHOLDER]), NORMAL), FileData::Here);
    // One not downloaded, or only partly, is on the phone.
    let cloud = state(&[
        CF_PLACEHOLDER_STATE_PLACEHOLDER,
        CF_PLACEHOLDER_STATE_IN_SYNC,
        CF_PLACEHOLDER_STATE_PARTIAL,
    ]);
    assert_eq!(file_data(cloud, NORMAL), FileData::OnPhone);
    let started = state(&[
        CF_PLACEHOLDER_STATE_PLACEHOLDER,
        CF_PLACEHOLDER_STATE_PARTIAL,
        CF_PLACEHOLDER_STATE_PARTIALLY_ON_DISK,
    ]);
    assert_eq!(file_data(started, NORMAL), FileData::OnPhone);
    assert_eq!(file_data(downloaded, RECALL_ON_DATA_ACCESS), FileData::OnPhone);
    assert_eq!(file_data(downloaded, OFFLINE), FileData::OnPhone);
    // Unreadable: neither here nor dropped.
    assert_eq!(file_data(CF_PLACEHOLDER_STATE_INVALID, NORMAL), FileData::Unknown);
    assert!(!is_placeholder(CF_PLACEHOLDER_STATE_INVALID));
    assert!(!is_placeholder(plain));
    assert!(is_placeholder(cloud));
}

/// A sparse file made on the PC is all here: it can leave, and nothing
/// drops it or tries to turn it into a plain file.
#[cfg(windows)]
#[test]
fn a_sparse_file_made_here_is_kept() {
    use std::os::windows::{fs::MetadataExt, io::AsRawHandle};
    use windows::Win32::System::IO::DeviceIoControl;
    const FSCTL_SET_SPARSE: u32 = 0x0009_00c4;
    const SPARSE: u32 = 0x0000_0200;
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Trip");
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("disk.img");
    let file = std::fs::OpenOptions::new().create_new(true).write(true).open(&path).unwrap();
    let mut returned = 0u32;
    // SAFETY: the handle is open for writing; FSCTL_SET_SPARSE takes no buffers.
    unsafe {
        DeviceIoControl(
            HANDLE(file.as_raw_handle()),
            FSCTL_SET_SPARSE,
            None,
            0,
            None,
            0,
            Some(&mut returned),
            None,
        )
    }
    .unwrap();
    file.set_len(1 << 20).unwrap();
    drop(file);
    assert_ne!(std::fs::metadata(&path).unwrap().file_attributes() & SPARSE, 0);
    assert_eq!(file_data_at(&path), FileData::Here);
    assert!(all_here(&path, false));
    assert!(all_here(&folder, true));
    assert!(make_files_plain(&folder, true, false).unwrap().is_empty());
    assert!(drop_cloud_only(&folder).unwrap());
    revert_tree(&folder, true).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 1 << 20);
    assert_eq!(file_data_at(&folder.join("missing")), FileData::Unknown);
}

#[cfg(windows)]
#[test]
fn what_is_being_removed_covers_what_is_inside_it() {
    let removing = HashMap::from([("DCIM/Trip".to_owned(), false), ("Music".to_owned(), true)]);
    // Leaving, still on the phone: covered, but not yet gone.
    assert!(covered(&removing, "DCIM/Trip", false));
    assert!(covered(&removing, "DCIM/Trip/Day 1/a.jpg", false));
    assert!(!covered(&removing, "DCIM/Trip", true));
    // Gone from the phone.
    assert!(covered(&removing, "Music/a.mp3", true));
    // Neighbours, and the folders around it, aren't covered.
    assert!(!covered(&removing, "DCIM", false));
    assert!(!covered(&removing, "DCIM/Trip2", false));
    assert!(!covered(&removing, "", false));
    assert!(!covered(&HashMap::new(), "DCIM", false));
}

#[cfg(windows)]
#[test]
fn removing_never_overlaps_what_is_already_being_removed() {
    let removing = HashMap::from([("DCIM/Trip".to_owned(), false)]);
    // The same item, something in it, or a folder around it waits:
    // a refresh of DCIM can't wipe Trip while it's leaving.
    assert!(!may_start_removing(&removing, "DCIM/Trip"));
    assert!(!may_start_removing(&removing, "DCIM/Trip/Day 1"));
    assert!(!may_start_removing(&removing, "DCIM"));
    assert!(may_start_removing(&removing, "DCIM/Trip2"));
    assert!(may_start_removing(&removing, "Music"));
    assert!(may_start_removing(&HashMap::new(), "DCIM"));
}

/// A placeholder Windows calls corrupt (#1598) is made again only when nothing
/// of it is on this PC alone.
#[cfg(windows)]
#[test]
fn only_a_corrupt_copy_with_nothing_of_its_own_is_made_again() {
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND};
    assert!(may_make_again(LocalState::Mirror, FileData::OnPhone));
    for (state, data) in [
        (LocalState::NeedsUpload, FileData::OnPhone),
        (LocalState::NeedsUpload, FileData::Here),
        (LocalState::Unknown, FileData::OnPhone),
        (LocalState::Mirror, FileData::Here),
        (LocalState::Mirror, FileData::Unknown),
    ] {
        assert!(!may_make_again(state, data), "{state:?} {data:?}");
    }

    assert!(says_corrupt(windows::core::HRESULT(0x8007_016B_u32 as i32)));
    assert!(!says_corrupt(ERROR_ACCESS_DENIED.to_hresult()));
    assert!(!says_corrupt(ERROR_FILE_NOT_FOUND.to_hresult()));
    // An ordinary file isn't corrupt, and neither is one that's gone.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, b"mine").unwrap();
    assert!(!is_corrupt(&path));
    assert!(!is_corrupt(&dir.path().join("missing")));
}

/// What leaves is compared with the phone by the versions that were shown here.
#[cfg(windows)]
#[test]
fn what_leaves_is_noted_with_the_versions_shown_here() {
    let dir = tempfile::tempdir().unwrap();
    let trip = dir.path().join("Trip");
    std::fs::create_dir_all(trip.join("Day 1")).unwrap();
    std::fs::write(trip.join("Day 1").join("a.jpg"), b"jpg").unwrap();
    std::fs::write(trip.join("mine.txt"), b"never sent").unwrap();
    let version = PhoneVersion { size: 3, modified: 1_700_000_000_000 };
    let known = Mutex::new(KnownHere::default());
    lock(&known).note("Trip/Day 1/a.jpg", version);

    let items = items_at(&known, &trip, "Trip", true).unwrap();
    let at = |rel: &str| items.iter().position(|item| item.rel == rel).unwrap();
    assert_eq!(items.len(), 4);
    assert_eq!(items[0], Item { rel: "Trip".into(), kind: Kind::Folder { listed: true } });
    assert!(at("Trip/Day 1") < at("Trip/Day 1/a.jpg"), "a folder comes before what it holds");
    assert_eq!(items[at("Trip/Day 1/a.jpg")].kind, Kind::File(Some(version)));
    assert_eq!(items[at("Trip/mine.txt")].kind, Kind::File(None), "it's of no version the phone has");
    assert!(items_at(&known, &dir.path().join("gone.txt"), "gone.txt", false).is_err());
}

/// A program that replaces a file moves the old one away and puts a new one there at once.
#[cfg(windows)]
#[test]
fn a_file_put_in_the_place_of_one_that_left_isnt_taken_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.txt");
    std::fs::write(&path, b"old").unwrap();
    let was = MadePlain { path: path.clone(), id: file_id(&path), stamp: file_stamp(&path) };
    assert!(was.id.is_some() && file_id(dir.path()).is_some(), "files and folders have one");
    std::fs::rename(&path, dir.path().join("b.txt")).unwrap();
    assert_eq!(file_id(&dir.path().join("b.txt")), was.id, "it stays the same one");
    std::fs::write(&path, b"new").unwrap();
    assert_ne!(file_id(&path), was.id);
    restore_placeholders(&[was]);
    assert_eq!(local_state(&path), LocalState::NeedsUpload);
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
}

#[cfg(windows)]
#[test]
fn tells_file_explorer_from_other_programs() {
    assert!(is_explorer(r"\Device\HarddiskVolume3\Windows\explorer.exe"));
    assert!(is_explorer(r"C:\WINDOWS\Explorer.EXE"));
    assert!(!is_explorer(r"C:\Program Files\explorer.exe\cleaner.exe"));
    assert!(!is_explorer(r"C:\Tools\myexplorer.exe") && !is_explorer(""));
}
