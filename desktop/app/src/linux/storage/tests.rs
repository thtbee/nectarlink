// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn phone_failures_map_to_distinct_errnos() {
    use nectarlink_core::Error;
    assert_eq!(storage_errno(&Error::Offline), -libc::ENOTCONN);
    assert_eq!(storage_errno(&Error::Denied), -libc::EACCES);
    assert_eq!(storage_errno(&Error::NotFound), -libc::ENOENT);
    assert_eq!(storage_errno(&Error::Timeout), -libc::ETIMEDOUT);
    assert_eq!(storage_errno(&Error::Internal("x".into())), -libc::EIO);
    let io = Error::Io(std::io::Error::from_raw_os_error(libc::ENOSPC));
    assert_eq!(storage_errno(&io), -libc::ENOSPC);
}

#[test]
fn a_read_that_broke_off_is_an_error() {
    assert_eq!(all_arrived(40, 100), Err(-libc::EIO));
    assert_eq!(all_arrived(0, 1), Err(-libc::EIO));
    assert_eq!(all_arrived(100, 100), Ok(()));
    assert_eq!(all_arrived(0, 0), Ok(()));
}

#[test]
fn gtk_bookmark_formatting_upsert_and_removal_preserve_unrelated_entries() {
    let mount = Path::new("/home/alice/Nectarlink/Pixel 9 Pro");
    let line = format_gtk_bookmark_line(mount, "Pixel 9 Pro");
    assert_eq!(line, "file:///home/alice/Nectarlink/Pixel%209%20Pro Pixel 9 Pro (NectarLink)");

    let initial = "file:///home/alice/Documents Documents\nfile:///home/alice/Downloads Downloads\n";
    let with_phone = upsert_gtk_bookmarks_content(initial, mount, "Pixel 9 Pro");
    assert!(with_phone.contains("file:///home/alice/Documents Documents\n"));
    assert!(with_phone.contains("file:///home/alice/Downloads Downloads\n"));
    assert!(with_phone.contains(&line));

    // Upserting again with updated label replaces in-place without duplicating.
    let updated_phone = upsert_gtk_bookmarks_content(&with_phone, mount, "Pixel 9 Pro Renamed");
    assert_eq!(
        updated_phone
            .lines()
            .filter(|l| l.starts_with("file:///home/alice/Nectarlink/Pixel%209%20Pro"))
            .count(),
        1
    );
    assert!(updated_phone.contains("Pixel 9 Pro Renamed (NectarLink)"));

    let cleaned = remove_gtk_bookmarks_content(&updated_phone, mount);
    assert_eq!(cleaned, initial);
}

#[test]
fn xbel_bookmark_upsert_and_removal_preserve_user_places() {
    let mount = Path::new("/home/alice/Nectarlink/Pixel 9 Pro");
    let initial = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xbel>\n<xbel xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\">\n <bookmark href=\"file:///home/alice/Downloads\"><title>Downloads</title></bookmark>\n</xbel>\n";
    let with_phone = upsert_xbel_bookmarks_content(initial, mount, "Pixel 9 Pro");
    assert!(with_phone.contains("href=\"file:///home/alice/Downloads\""));
    assert!(with_phone.contains("href=\"file:///home/alice/Nectarlink/Pixel%209%20Pro\""));
    assert!(with_phone.contains("<bookmark:icon name=\"smartphone\"/>"));

    let again = upsert_xbel_bookmarks_content(&with_phone, mount, "Pixel 9 Pro");
    assert_eq!(again, with_phone);
    // With two phones, neither moves the other's to the end.
    let other = Path::new("/home/alice/Nectarlink/Galaxy");
    let both = upsert_xbel_bookmarks_content(&with_phone, other, "Galaxy");
    assert_eq!(upsert_xbel_bookmarks_content(&both, mount, "Pixel 9 Pro"), both);
    // What the user changed in Dolphin stays.
    let renamed = both.replace("Pixel 9 Pro (NectarLink)", "My phone");
    assert_eq!(upsert_xbel_bookmarks_content(&renamed, mount, "Pixel 9 Pro"), renamed);

    let cleaned = remove_xbel_bookmarks_content(&again, mount);
    assert!(cleaned.contains("href=\"file:///home/alice/Downloads\""));
    assert!(!cleaned.contains("Pixel%209%20Pro"));
}

#[test]
fn packs_fuse_dirents_with_8_byte_alignment_and_offset_slicing() {
    let entries = vec![
        (1u64, DT_DIR, ".".to_string()),
        (1u64, DT_DIR, "..".to_string()),
        (2u64, DT_DIR, "DCIM".to_string()),
        (3u64, DT_REG, "photo.jpg".to_string()),
    ];
    let all = pack_fuse_dirents(&entries, 0, 4096);
    // "." (24+1 -> 32) + ".." (24+2 -> 32) + "DCIM" (24+4 -> 32) + "photo.jpg" (24+9 -> 40) = 136 bytes.
    assert_eq!(all.len(), 136);
    assert_eq!(all.len() % 8, 0);

    // Starting from offset 2 skips "." and "..".
    let from_two = pack_fuse_dirents(&entries, 2, 4096);
    assert_eq!(from_two.len(), 72);

    // Verify FUSE ABI struct sizes match `<linux/fuse.h>`.
    assert_eq!(std::mem::size_of::<FuseInHeader>(), 40);
    assert_eq!(std::mem::size_of::<FuseOutHeader>(), 16);
    assert_eq!(std::mem::size_of::<FuseAttr>(), 88);
    assert_eq!(std::mem::size_of::<FuseEntryOut>(), 128);
    assert_eq!(std::mem::size_of::<FuseAttrOut>(), 104);
}

#[test]
fn finds_a_mount_left_by_an_earlier_run() {
    let mounts = "sysfs /sys sysfs rw 0 0\n\
                      nectarlink /home/bee/Nectarlink/Pixel\\0409 fuse.nectarlink rw,nosuid,nodev 0 0\n\
                      portal /run/user/1000/doc fuse.portal rw 0 0\n";
    assert!(is_listed_mount(mounts, Path::new("/home/bee/Nectarlink/Pixel 9")));
    assert!(!is_listed_mount(mounts, Path::new("/home/bee/Nectarlink/Galaxy")));
    assert!(!is_listed_mount(mounts, Path::new("/run/user/1000/doc")), "only NectarLink's own mounts");
}

#[test]
fn a_chosen_folder_is_used_while_it_can_be() {
    let (chosen, usual) = (PathBuf::from("/mnt/phones"), PathBuf::from("/home/bee/Nectarlink"));
    let pick = |chosen: Option<&PathBuf>, there: bool| pick_base(chosen.cloned(), usual.clone(), |_| there);
    assert_eq!(pick(None, true), (usual.clone(), false));
    assert_eq!(pick(Some(&chosen), true), (chosen.clone(), false));
    assert_eq!(pick(Some(&chosen), false), (usual.clone(), true), "its drive isn't in");

    let dir = tempfile::tempdir().unwrap();
    assert!(takes_phones(dir.path()));
    assert!(!takes_phones(&dir.path().join("missing")));
    assert!(!takes_phones(Path::new("relative")));
    let phone = dir.path().join("Pixel");
    fs::create_dir(&phone).unwrap();
    note_mounted_at(&phone);
    assert!(!takes_phones(&phone), "never inside a phone");
    assert!(in_a_phones_folder(&phone.join("DCIM")) && !in_a_phones_folder(dir.path()));
}

/// Without fuse3, or on a busy PC, the folder the user chose isn't to blame.
#[test]
fn a_chosen_folder_is_given_up_only_when_it_doesnt_take_phones() {
    let (base, other) = (Path::new("/mnt/phones"), Path::new("/mnt/others"));
    let pixel = base.join("Pixel");
    assert!(says_something(&pixel, base, true, &[other.join("Galaxy")]));
    assert!(!says_something(&pixel, base, false, &[]), "fuse3 isn't installed");
    assert!(!says_something(&pixel, base, true, &[base.join("Galaxy")]), "another phone is in there");

    let mut refusals = Refusals::default();
    refusals.add(base);
    assert!(!refusals.given_up(base), "once can be a busy PC");
    refusals.worked(other);
    refusals.add(base);
    assert!(refusals.given_up(base) && !refusals.given_up(other));
    refusals.worked(base);
    assert!(!refusals.given_up(base));
    refusals.add(base);
    refusals.add(other);
    refusals.add(base);
    assert!(!refusals.given_up(base), "not in a row");
}

/// Somebody may have a folder of their own called like the phone.
#[test]
fn a_phone_is_never_mounted_over_the_users_files() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    assert_eq!(free_place(base, "Pixel", None), Some(base.join("Pixel")));
    fs::create_dir(base.join("Pixel")).unwrap();
    assert_eq!(free_place(base, "Pixel", None), Some(base.join("Pixel")), "empty, as the app leaves it");
    fs::write(base.join("Pixel").join("backup.zip"), b"mine").unwrap();
    assert_eq!(free_place(base, "Pixel", None), Some(base.join("Pixel (2)")));
    fs::write(base.join("Pixel (2)"), b"a file").unwrap();
    assert_eq!(free_place(base, "Pixel", None), Some(base.join("Pixel (3)")));
    // Where it's mounted, the phone's own files are in it.
    let current = base.join("Pixel");
    assert_eq!(free_place(base, "Pixel", Some(&current)), Some(current));
    let renamed = base.join("Old name");
    assert_eq!(free_place(base, "Pixel", Some(&renamed)), Some(base.join("Pixel (3)")));
}

#[test]
fn search_tools_are_kept_only_from_a_folder_with_nothing_but_phones() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("phones");
    let phone = base.join("Pixel");
    fs::create_dir_all(&phone).unwrap();
    fs::write(base.join("notes.txt"), b"mine").unwrap();
    keep_from_search(&base, std::slice::from_ref(&phone));
    assert!(!base.join(".trackerignore").exists(), "the user's files stay in their search");
    leave_base(&base);
    assert!(base.join("notes.txt").exists() && phone.exists());

    fs::remove_file(base.join("notes.txt")).unwrap();
    keep_from_search(&base, std::slice::from_ref(&phone));
    assert!(base.join(".trackerignore").exists());
    leave_base(&base);
    assert!(phone.exists(), "a phone's folder is still in it");
    leave_place(&phone);
    assert!(!phone.exists() && !base.join(".trackerignore").exists());
    assert!(base.exists(), "the folder is the user's");
}

fn test_spool_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nl-spool-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn a_spool_reads_back_writes_and_resizes_without_holding_the_file_in_memory() {
    let dir = test_spool_dir("rw");
    let mut spool = Spool::create(&dir).unwrap();
    spool.write_at(0, b"hello").unwrap();
    spool.write_at(10, b"world").unwrap();
    assert_eq!(spool.len, 15);
    assert_eq!(spool.read_at(3, 4).unwrap(), b"lo\0\0");
    assert_eq!(spool.read_at(13, 100).unwrap(), b"ld", "stops at the end");
    assert!(spool.read_at(99, 10).unwrap().is_empty(), "past the end");
    spool.set_len(2).unwrap();
    assert_eq!(spool.read_at(0, 100).unwrap(), b"he");
    // Far past any PC's memory, and it costs nothing until written.
    spool.set_len(1 << 40).unwrap();
    assert_eq!(spool.read_at((1 << 40) - 1, 8).unwrap(), [0]);
    let path = spool.path.clone();
    assert!(path.exists());
    drop(spool);
    assert!(!path.exists(), "dropped with its handle");
    let _ = fs::remove_dir_all(&dir);
}

/// Opening a file to edit it: its spool holds all of the phone's file, and changes go over it.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_file_comes_into_a_spool_whole() {
    let two = crate::folder_sync::tests::Two::start().await;
    let data: Vec<u8> = (0..900_000u32).map(|n| n as u8).collect();
    fs::write(two.phone_root.path().join("notes.txt"), &data).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut spool = Spool::create(dir.path()).unwrap();
    let version = fetch_into(&two.pc, two.phone_id, "notes.txt", &mut spool).await.unwrap();
    assert_eq!((version.size, spool.len), (900_000, 900_000));
    assert_eq!(spool.read_at(0, 1_000_000).unwrap(), data);
    spool.write_at(4, b"edit").unwrap();
    spool.write_at(900_000, b"end").unwrap();
    assert_eq!(spool.read_at(2, 7).unwrap(), [2, 3, b'e', b'd', b'i', b't', 8]);
    assert_eq!(fs::metadata(&spool.path).unwrap().len(), 900_003);

    let mut empty = Spool::create(dir.path()).unwrap();
    let gone = fetch_into(&two.pc, two.phone_id, "gone.txt", &mut empty).await;
    assert_eq!(gone.unwrap_err(), -libc::ENOENT);
    assert_eq!(empty.len, 0);
    two.stop().await;
}

fn handle(nodeid: u64, rel_path: &str) -> OpenFileHandle {
    OpenFileHandle {
        nodeid,
        rel_path: rel_path.to_owned(),
        who: None,
        reads: true,
        appends: false,
        wrote: false,
        flushed: false,
        read_cache_offset: 0,
        read_cache_data: Vec::new(),
    }
}

fn file_meta() -> InodeMeta {
    InodeMeta { is_dir: false, size: 1, modified_ms: 0 }
}

fn test_state() -> FuseState {
    state_with_spools_in(&std::env::temp_dir().join("nl-no-spools"))
}

fn state_with_spools_in(dir: &Path) -> FuseState {
    FuseState::new(Link::new(DeviceId([1; 32]), "Pixel".into(), dir.to_owned()))
}

/// The names of what's in a folder, sorted.
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// A spool as a crash leaves it: nothing cleans up after it.
fn left_spool(dir: &Path, contents: &[u8], mark: impl FnOnce(&mut Spool)) -> PathBuf {
    let mut spool = Spool::create(dir).unwrap();
    spool.write_at(0, contents).unwrap();
    mark(&mut spool);
    let path = spool.path.clone();
    std::mem::forget(spool);
    path
}

#[test]
fn a_spool_with_something_the_phone_lacks_outlives_its_program() {
    let dir = tempfile::tempdir().unwrap();
    let mut spool = Spool::create(dir.path()).unwrap();
    let path = spool.path.clone();
    spool.mark_unsaved("Pixel\n9", "Docs/a.txt").unwrap();
    spool.write_at(0, b"new").unwrap();
    spool.mark_unsaved("Pixel\n9", "Docs/b.txt").unwrap();
    drop(spool);
    assert_eq!(fs::read(&path).unwrap(), b"new");
    let noted = Noted::read(&path).unwrap();
    assert_eq!((noted.phone.as_str(), noted.rel_path.as_str()), ("Pixel 9", "Docs/b.txt"), "its last name");
    assert_eq!(noted.name(), "b.txt");
    assert_eq!(names_in(dir.path()).len(), 2, "itself and its mark");

    let mut spool = Spool::create(dir.path()).unwrap();
    spool.mark_unsaved("Pixel", "c.txt").unwrap();
    spool.mark_saved();
    drop(spool);
    assert_eq!(names_in(dir.path()).len(), 2, "nothing stays of one the phone has");
}

#[test]
fn what_a_crash_left_is_put_away_under_its_own_name() {
    let dir = tempfile::tempdir().unwrap();
    let stage = dir.path().join("fuse-stage");
    left_spool(&stage, b"written", |s| s.mark_unsaved("Pixel", "Docs/report.odt").unwrap());
    left_spool(&stage, b"on the phone", |s| {
        s.mark_unsaved("Pixel", "Docs/saved.odt").unwrap();
        s.mark_saved();
    });
    left_spool(&stage, b"only read", |_| {});
    left_spool(&stage, b"", |s| s.mark_unsaved("Pixel", "empty.txt").unwrap());
    // From a version that made no marks.
    fs::write(stage.join("upload-1-1.tmp"), b"nobody knows").unwrap();

    let left = set_aside(dir.path());
    assert_eq!(left.len(), 1);
    assert!(!stage.exists(), "this run's files don't mix with them");
    assert_eq!(set_aside(dir.path()), left, "found again by a start after one that was cut short");

    let received = dir.path().join("received");
    fs::create_dir(&received).unwrap();
    fs::write(received.join("report.odt"), b"another").unwrap();
    let mut kept = bring_back_from(&left[0], std::slice::from_ref(&received));
    kept.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert_eq!((kept[0].name.as_str(), kept[0].phone.as_str()), ("Unsaved file", ""));
    assert_eq!(fs::read(&kept[0].at).unwrap(), b"nobody knows");
    assert_eq!((kept[1].name.as_str(), kept[1].phone.as_str()), ("report.odt", "Pixel"));
    assert_eq!(fs::read(&kept[1].at).unwrap(), b"written");
    assert_eq!(fs::read(received.join("report.odt")).unwrap(), b"another", "what was there stays");
    assert!(!left[0].exists());
}

#[test]
fn a_file_no_folder_takes_waits_for_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    // A file is no folder, like one on a disk that's gone.
    let bad = dir.path().join("bad");
    fs::write(&bad, b"").unwrap();
    let spare = dir.path().join("spare");
    let stage = dir.path().join("stage");
    let unsaved = || {
        let mut spool = Spool::create(&stage).unwrap();
        spool.mark_unsaved("Pixel", "a.txt").unwrap();
        spool.write_at(0, b"new").unwrap();
        spool
    };
    let kept = put_away(unsaved(), &[bad.clone(), spare.clone()]).unwrap();
    assert_eq!(kept.at, spare.join("a.txt"));
    assert_eq!(fs::read(&kept.at).unwrap(), b"new");
    assert!(names_in(&stage).is_empty());

    assert_eq!(put_away(unsaved(), std::slice::from_ref(&bad)), None);
    assert!(bring_back_from(&stage, &[bad]).is_empty());
    assert_eq!(names_in(&stage).len(), 2, "still there");
    assert_eq!(bring_back_from(&stage, std::slice::from_ref(&spare))[0].at, spare.join("a (2).txt"));
}

#[test]
fn renaming_a_folder_moves_what_is_inside_it() {
    let mut state = test_state();
    let folder = state.intern_path("DCIM", file_meta());
    let inside = state.intern_path("DCIM/Camera/a.jpg", file_meta());
    let lookalike = state.intern_path("DCIM2/b.jpg", file_meta());
    state.handles.insert(1, handle(inside, "DCIM/Camera/a.jpg"));

    state.rename_path("DCIM", "Pictures");

    assert_eq!(state.ino_to_path[&folder], "Pictures");
    assert_eq!(state.ino_to_path[&inside], "Pictures/Camera/a.jpg");
    assert_eq!(state.path_to_ino["Pictures/Camera/a.jpg"], inside);
    assert_eq!(state.handles[&1].rel_path, "Pictures/Camera/a.jpg");
    assert_eq!(state.ino_to_path[&lookalike], "DCIM2/b.jpg", "only that folder");
    assert!(!state.path_to_ino.contains_key("DCIM"));
}

#[test]
fn renaming_over_a_file_forgets_the_old_file() {
    let mut state = test_state();
    let moved = state.intern_path("new.tmp", file_meta());
    let replaced = state.intern_path("note.txt", file_meta());

    state.rename_path("new.tmp", "note.txt");

    assert_eq!(state.path_to_ino["note.txt"], moved);
    assert!(!state.ino_to_path.contains_key(&replaced));
}

#[test]
fn an_inode_goes_once_the_kernel_has_forgotten_it() {
    let mut state = test_state();
    let ino = state.intern_path("DCIM/a.jpg", file_meta());
    state.looked_up(ino);
    state.looked_up(ino);
    state.forget(ino, 1);
    assert_eq!(state.ino_to_path[&ino], "DCIM/a.jpg", "still known once");
    state.forget(ino, 1);
    assert!(!state.ino_to_path.contains_key(&ino));
    assert!(!state.path_to_ino.contains_key("DCIM/a.jpg"));
    assert_eq!((state.ino_to_path.len(), state.path_to_ino.len()), (1, 1), "back to the root");
    state.forget(FUSE_ROOT_ID, 5);
    assert_eq!(state.ino_to_path[&FUSE_ROOT_ID], "", "the root stays");
    // Replaced by a rename: forgetting the old one leaves the new one be.
    let moved = state.intern_path("new.tmp", file_meta());
    let replaced = state.intern_path("note.txt", file_meta());
    state.looked_up(moved);
    state.looked_up(replaced);
    state.rename_path("new.tmp", "note.txt");
    state.forget(replaced, 1);
    assert_eq!(state.path_to_ino["note.txt"], moved);
}

#[test]
fn an_unreadable_bookmarks_file_is_left_as_it_is() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bookmarks");
    let mount = Path::new("/home/alice/Nectarlink/Pixel");
    let add = |existing: &str| upsert_gtk_bookmarks_content(existing, mount, "Pixel");
    let bad = b"file:///home/alice/Caf\xe9 Caf\xe9\n";
    fs::write(&file, bad).unwrap();
    assert!(change_bookmarks(&file, true, add).is_err());
    assert_eq!(fs::read(&file).unwrap(), bad);

    fs::write(&file, "file:///home/alice/Music Music\n").unwrap();
    change_bookmarks(&file, true, add).unwrap();
    let written = fs::read_to_string(&file).unwrap();
    assert!(written.contains("Music") && written.contains("Pixel (NectarLink)"));
    let before = fs::metadata(&file).unwrap().ino();
    change_bookmarks(&file, true, add).unwrap();
    assert_eq!(fs::metadata(&file).unwrap().ino(), before, "nothing changed, nothing written");

    let missing = dir.path().join("none").join("bookmarks");
    change_bookmarks(&missing, false, add).unwrap();
    assert!(!missing.exists());
    change_bookmarks(&missing, true, add).unwrap();
    assert!(missing.exists());
}

#[test]
fn unsaved_writes_decide_the_reported_size() {
    let dir = test_spool_dir("len");
    let mut state = test_state();
    let ino = state.intern_path("a.bin", file_meta());
    assert_eq!(state.unsaved_len(ino), None);
    let mut spool = Spool::create(&dir).unwrap();
    spool.write_at(0, &[0; 9]).unwrap();
    spool.mark_unsaved("Pixel", "a.bin").unwrap();
    state.start_edit(ino, spool, false, None, None);
    assert_eq!(state.unsaved_len(ino), Some(9));
    state.edits.get_mut(&ino).unwrap().spool.mark_saved();
    assert_eq!(state.unsaved_len(ino), None, "saved: the phone knows");
    state.edits.clear();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sanitizes_device_folder_names() {
    assert_eq!(sanitize_folder_name("Pixel 9 Pro"), "Pixel 9 Pro");
    assert!(!sanitize_folder_name("../bad/name").contains('/'));
}

#[test]
fn parse_cstr_rejects_dot_names_and_paths() {
    assert_eq!(parse_cstr(b"..\0"), None);
    assert_eq!(parse_cstr(b".\0"), None);
    assert_eq!(parse_cstr(b"sub/dir\0"), None);
    assert_eq!(parse_cstr(b"photo.jpg\0"), Some("photo.jpg"));
}

#[test]
fn scm_rights_sets_cloexec_and_rejects_truncated_control_messages() {
    let mut sv = [0i32; 2];
    // SAFETY: creating a connected Unix stream socket pair for the test.
    assert_eq!(
        unsafe {
            libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0, sv.as_mut_ptr())
        },
        0
    );
    // SAFETY: both socket fds were just created by `socketpair`.
    let recv_sock = unsafe { OwnedFd::from_raw_fd(sv[0]) };
    let send_sock = unsafe { OwnedFd::from_raw_fd(sv[1]) };

    let send_fds = |fds: &[i32]| {
        let mut byte = *b"x";
        let mut iov = libc::iovec { iov_base: byte.as_mut_ptr().cast(), iov_len: byte.len() };
        let mut cmsg_storage = CmsgAligned { buf: [0u8; 64] };
        let payload_len = std::mem::size_of_val(fds) as u32;
        // SAFETY: `CMSG_SPACE` is a pure size calculation macro.
        let cmsg_space = unsafe { libc::CMSG_SPACE(payload_len) as usize };
        assert!(cmsg_space <= 64);

        // SAFETY: zero-initializing `msghdr` and populating pointers to live stack buffers.
        let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
        msg.msg_iov = &raw mut iov;
        msg.msg_iovlen = 1;
        // SAFETY: accessing the aligned byte buffer for `msg_control`.
        msg.msg_control = unsafe { cmsg_storage.buf.as_mut_ptr().cast() };
        msg.msg_controllen = cmsg_space as _;

        // SAFETY: writing a single `SCM_RIGHTS` control message within `cmsg_storage`.
        unsafe {
            let cmsg = libc::CMSG_FIRSTHDR(&msg);
            assert!(!cmsg.is_null());
            (*cmsg).cmsg_level = libc::SOL_SOCKET;
            (*cmsg).cmsg_type = libc::SCM_RIGHTS;
            (*cmsg).cmsg_len = libc::CMSG_LEN(payload_len) as _;
            std::ptr::copy_nonoverlapping(
                fds.as_ptr().cast::<u8>(),
                libc::CMSG_DATA(cmsg),
                payload_len as usize,
            );
            assert!(libc::sendmsg(send_sock.as_raw_fd(), &msg, 0) >= 0);
        }
    };

    // Single fd is received with FD_CLOEXEC set.
    send_fds(&[send_sock.as_raw_fd()]);
    let got = recv_fd_via_scm_rights(recv_sock.as_raw_fd()).expect("single fd");
    // SAFETY: querying flags on a valid owned file descriptor.
    let fd_flags = unsafe { libc::fcntl(got.as_raw_fd(), libc::F_GETFD) };
    assert!(fd_flags >= 0);
    assert_ne!(fd_flags & libc::FD_CLOEXEC, 0);

    // Sending more fds than fit in a 1-fd control buffer sets MSG_CTRUNC and is rejected.
    let raw = send_sock.as_raw_fd();
    send_fds(&[raw, raw, raw]);
    assert!(recv_fd_via_scm_rights(recv_sock.as_raw_fd()).is_none());
}

/// `handle_fuse_request` as the kernel drives it, one request at a time, with
/// each reply read back from the other end of a socket pair. No phone is
/// connected (there is no core in a unit test), so a request that has to ask
/// the phone gets ENOTCONN; everything before that is answered here.
mod fuse_requests {
    use super::*;
    use std::os::unix::net::UnixDatagram;

    /// A reply: its error (0 or a negative errno) and its payload.
    #[derive(Debug, PartialEq)]
    struct Reply {
        error: i32,
        payload: Vec<u8>,
    }

    impl Reply {
        fn ok(payload: &[u8]) -> Self {
            Self { error: 0, payload: payload.to_vec() }
        }

        fn err(errno: i32) -> Self {
            Self { error: -errno, payload: Vec::new() }
        }

        fn read<T: Copy>(&self) -> T {
            assert_eq!(self.error, 0, "{self:?}");
            assert_eq!(self.payload.len(), std::mem::size_of::<T>(), "{self:?}");
            read_struct(&self.payload).unwrap()
        }
    }

    struct Kernel {
        state: Arc<Mutex<FuseState>>,
        ours: UnixDatagram,
        theirs: UnixDatagram,
        unique: u64,
        /// The thread that asks.
        pid: u32,
        spools: PathBuf,
    }

    impl Kernel {
        /// A mount with the folder `DCIM` (inode 2) holding `DCIM/a.jpg`
        /// (inode 3, 5 bytes, modified at 1.5 s).
        fn new(name: &str) -> Self {
            let spools = test_spool_dir(&format!("fuse-{name}"));
            let mut state = state_with_spools_in(&spools);
            assert_eq!(state.intern_path("DCIM", InodeMeta { is_dir: true, size: 4096, modified_ms: 0 }), 2);
            assert_eq!(
                state.intern_path("DCIM/a.jpg", InodeMeta { is_dir: false, size: 5, modified_ms: 1500 }),
                3
            );
            let (ours, theirs) = UnixDatagram::pair().unwrap();
            theirs.set_nonblocking(true).unwrap();
            Self { state: Arc::new(Mutex::new(state)), ours, theirs, unique: 0, pid: 0, spools }
        }

        /// Sends one request: whether the loop goes on, and the reply if one came.
        fn send(&mut self, opcode: u32, nodeid: u64, body: &[u8]) -> (bool, Option<Reply>) {
            self.unique += 1;
            let hdr = FuseInHeader {
                len: (std::mem::size_of::<FuseInHeader>() + body.len()) as u32,
                opcode,
                unique: self.unique,
                nodeid,
                uid: 0,
                gid: 0,
                pid: self.pid,
                padding: 0,
            };
            let go_on = handle_fuse_request(self.ours.as_raw_fd(), &self.state, hdr, body);
            let mut buf = vec![0; MAX_FUSE_MSG_LEN];
            let reply = match self.theirs.recv(&mut buf) {
                Ok(n) => {
                    let out: FuseOutHeader = read_struct(&buf[..n]).unwrap();
                    assert_eq!(out.len as usize, n);
                    assert_eq!(out.unique, self.unique);
                    Some(Reply {
                        error: out.error,
                        payload: buf[std::mem::size_of::<FuseOutHeader>()..n].to_vec(),
                    })
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => None,
                Err(e) => panic!("{e}"),
            };
            if let Ok(n) = self.theirs.recv(&mut buf) {
                panic!("a second reply to one request: {n} bytes");
            }
            (go_on, reply)
        }

        /// Sends one request that must be answered, and the loop go on.
        fn call(&mut self, opcode: u32, nodeid: u64, body: &[u8]) -> Reply {
            let (go_on, reply) = self.send(opcode, nodeid, body);
            assert!(go_on);
            reply.expect("a reply")
        }

        /// Opens `nodeid` as handle `fh`, which wrote `contents`.
        fn open_with_spool(&mut self, fh: u64, nodeid: u64, rel_path: &str, contents: &[u8], unsaved: bool) {
            let mut spool = Spool::create(&self.spools).unwrap();
            spool.write_at(0, contents).unwrap();
            if unsaved {
                spool.mark_unsaved("Pixel", rel_path).unwrap();
            }
            let mut h = handle(nodeid, rel_path);
            h.wrote = true;
            let mut state = lock(&self.state);
            state.start_edit(nodeid, spool, false, None, None);
            state.handles.insert(fh, h);
        }

        fn open(&mut self, nodeid: u64, flags: i32) -> u64 {
            let open = FuseOpenIn { flags: flags as u32, unused: 0 };
            self.call(FUSE_OPEN, nodeid, as_bytes(&open)).read::<FuseOpenOut>().fh
        }

        fn is_unsaved(&self, nodeid: u64) -> Option<bool> {
            lock(&self.state).edits.get(&nodeid).map(|edit| edit.spool.unsaved())
        }

        fn spool_len(&self, nodeid: u64) -> Option<u64> {
            lock(&self.state).edits.get(&nodeid).map(|edit| edit.spool.len)
        }
    }

    impl Drop for Kernel {
        fn drop(&mut self) {
            lock(&self.state).edits.clear();
            let _ = fs::remove_dir_all(&self.spools);
        }
    }

    fn write_in(fh: u64, offset: u64, size: u32) -> FuseWriteIn {
        FuseWriteIn { fh, offset, size, write_flags: 0, lock_owner: 0, flags: 0, padding: 0 }
    }

    fn flush_in(fh: u64) -> FuseFlushIn {
        FuseFlushIn { fh, unused: 0, padding: 0, lock_owner: 0 }
    }

    fn release_in(fh: u64) -> FuseReleaseIn {
        FuseReleaseIn { fh, flags: 0, release_flags: 0, lock_owner: 0 }
    }

    /// With a copy each, the last to close would save over the other's changes.
    #[test]
    fn two_programs_write_to_one_file_together() {
        let mut k = Kernel::new("two");
        let (a, b) = (k.open(3, libc::O_WRONLY | libc::O_TRUNC), k.open(3, libc::O_WRONLY));
        let reader = k.open(3, libc::O_RDONLY);
        for (fh, offset, text) in [(a, 0, b"from a, "), (b, 8, b"from b, "), (a, 16, b"a again.")] {
            let out: FuseWriteOut = k.call(FUSE_WRITE, 3, &with_name(&write_in(fh, offset, 8), text)).read();
            assert_eq!(out.size, 8);
        }
        let all = Reply::ok(b"from a, from b, a again.");
        assert_eq!(k.call(FUSE_READ, 3, as_bytes(&read_in(reader, 0, 100))), all);

        // Closing what only read it saves nothing.
        assert_eq!(k.call(FUSE_FLUSH, 3, as_bytes(&flush_in(reader))), Reply::ok(&[]));
        // The phone is away. While one that wrote is left, it's not over.
        assert_eq!(k.call(FUSE_FLUSH, 3, as_bytes(&flush_in(a))), Reply::err(libc::ENOTCONN));
        assert_eq!(k.call(FUSE_RELEASE, 3, as_bytes(&release_in(a))), Reply::ok(&[]));
        assert_eq!(k.is_unsaved(3), Some(true));
        assert_eq!(k.call(FUSE_READ, 3, as_bytes(&read_in(b, 0, 100))), all);
        assert_eq!(k.call(FUSE_RELEASE, 3, as_bytes(&release_in(b))), Reply::ok(&[]));
        assert_eq!(k.is_unsaved(3), None, "the reader gets the phone's file again");

        // No folder to keep it in (there's no app in a unit test): it waits.
        let left = names_in(&k.spools);
        let spool = k.spools.join(left.iter().find(|name| name.ends_with(".tmp")).unwrap());
        assert_eq!(fs::read(&spool).unwrap(), b"from a, from b, a again.");
        assert_eq!(Noted::read(&spool).unwrap().rel_path, "DCIM/a.jpg");
    }

    /// A script's output goes to the phone once every few seconds, not once for
    /// each command in it.
    #[test]
    fn closing_a_file_again_right_away_saves_it_later() {
        let mut k = Kernel::new("again");
        k.open_with_spool(5, 3, "DCIM/a.jpg", b"hello", true);
        let saved_now = |k: &Kernel| {
            lock(&k.state).edits.get_mut(&3).unwrap().saved_at = Some(Instant::now());
        };
        saved_now(&k);
        // The first close tells the program how it went.
        assert_eq!(k.call(FUSE_FLUSH, 3, as_bytes(&flush_in(5))), Reply::err(libc::ENOTCONN));
        saved_now(&k);
        assert_eq!(k.call(FUSE_FLUSH, 3, as_bytes(&flush_in(5))), Reply::ok(&[]));
        assert_eq!(k.is_unsaved(3), Some(true), "still to be saved");
        let fsync = FuseFsyncIn { fh: 5, fsync_flags: 0, padding: 0 };
        assert_eq!(k.call(FUSE_FSYNC, 3, as_bytes(&fsync)), Reply::err(libc::ENOTCONN), "asked for now");
        // One that failed is tried again.
        assert_eq!(k.call(FUSE_FLUSH, 3, as_bytes(&flush_in(5))), Reply::err(libc::ENOTCONN));
    }

    /// `cp -r` to a full phone: the program was told, and has its own files. One that
    /// writes its output there may have it nowhere else.
    #[test]
    fn a_full_phone_keeps_some_of_what_it_refused_on_this_pc() {
        let (now, gb) = (Instant::now(), 1u64 << 30);
        let (first, keeps) = keep_more(None, gb / 2, now);
        assert!(keeps);
        let (next, keeps) = keep_more(Some(first), gb, now);
        assert!(!keeps, "too much of one copy");
        let (next, keeps) = keep_more(Some(next), gb / 2, now + Duration::from_secs(59));
        assert!(keeps, "a smaller one still fits");
        assert!(!keep_more(Some(next), 1, now + Duration::from_secs(100)).1);
        assert!(keep_more(Some(next), gb, now + Duration::from_secs(120)).1, "another copy, later");
    }

    #[test]
    fn a_full_phone_doesnt_fill_this_pc() {
        let mut k = Kernel::new("full");
        let fh = k.open(3, libc::O_WRONLY | libc::O_TRUNC);
        let write = with_name(&write_in(fh, 0, 5), b"hello");
        assert_eq!(k.call(FUSE_WRITE, 3, &write).error, 0);
        let refused = |k: &Kernel| lock(&k.state).edits[&3].refused;
        lock(&k.state).save_refused(3, -libc::ENOTCONN);
        assert!(!refused(&k), "a phone that's away isn't full");
        lock(&k.state).save_refused(3, -libc::ENOSPC);
        assert!(refused(&k));
        assert_eq!(k.call(FUSE_WRITE, 3, &write).error, 0);
        assert!(!refused(&k), "nobody was told about what came after");
        lock(&k.state).save_refused(3, -libc::ENOSPC);
        assert_eq!(k.call(FUSE_RELEASE, 3, as_bytes(&release_in(fh))), Reply::ok(&[]));
        assert!(!names_in(&k.spools).is_empty(), "a small one is kept");

        // The phone's own file with a change in it: that's nowhere else.
        let mut spool = Spool::create(&k.spools).unwrap();
        spool.write_at(0, b"the phone's").unwrap();
        lock(&k.state).start_edit(3, spool, true, None, None);
        lock(&k.state).save_refused(3, -libc::ENOSPC);
        assert!(!refused(&k));
    }

    #[test]
    fn a_first_write_starts_from_the_phones_copy_unless_changes_wait_here() {
        let mut k = Kernel::new("first");
        k.open_with_spool(5, 3, "DCIM/a.jpg", b"hello", true);
        let other = k.open(3, libc::O_WRONLY);
        let needs = |k: &Kernel, fh| lock(&k.state).needs_loading(fh);
        assert!(!needs(&k, other), "unsaved changes are the newest there is");
        lock(&k.state).edits.get_mut(&3).unwrap().spool.mark_saved();
        assert!(needs(&k, other), "saved: the phone may have changed it since");
        assert!(!needs(&k, 5));
        // The phone can't be asked: nothing is written.
        let write = with_name(&write_in(other, 0, 1), b"x");
        assert_eq!(k.call(FUSE_WRITE, 3, &write), Reply::err(libc::ENOTCONN));
        assert_eq!((k.spool_len(3), k.is_unsaved(3)), (Some(5), Some(false)));
    }

    #[test]
    fn a_renamed_file_is_noted_under_its_new_name_and_a_deleted_one_not_at_all() {
        let mut k = Kernel::new("noted");
        k.open_with_spool(5, 3, "DCIM/a.jpg", b"hello", true);
        let spool = lock(&k.state).edits[&3].spool.path.clone();
        lock(&k.state).rename_path("DCIM", "Pictures");
        assert_eq!(Noted::read(&spool).unwrap().rel_path, "Pictures/a.jpg");
        let new = lock(&k.state).intern_path("Pictures/new.jpg", file_meta());
        lock(&k.state).rename_path("Pictures/new.jpg", "Pictures/a.jpg");
        assert_ne!(new, 3);
        assert_eq!(k.is_unsaved(3), Some(false), "replaced: nobody wants it");
        assert!(Noted::read(&spool).is_none());
    }

    /// Each way a program gets at a file, and the phone's version its save may replace.
    #[test]
    fn a_change_is_made_from_the_version_its_program_saw() {
        let mut k = Kernel::new("base");
        let base = |k: &Kernel| lock(&k.state).edits[&3].base;
        let (listed, read) =
            (PhoneVersion { size: 5, modified: 1500 }, PhoneVersion { size: 9, modified: 900 });
        // Emptied without anyone reading it: what the folder showed.
        let fh = k.open(3, libc::O_WRONLY | libc::O_TRUNC);
        assert_eq!(base(&k), Some(listed));
        // Saved: the next save replaces that one, also from another program.
        let own = PhoneVersion { size: 4, modified: 2000 };
        lock(&k.state).saved(3, "DCIM/a.jpg", &Saved::There { version: own, over: Some(listed) });
        assert_eq!(base(&k), Some(own));
        assert_eq!(k.call(FUSE_RELEASE, 3, as_bytes(&release_in(fh))), Reply::ok(&[]));
        k.open(3, libc::O_WRONLY | libc::O_TRUNC);
        assert_eq!(base(&k), Some(own));
        lock(&k.state).edits.clear();

        // Read by an editor, then changed on the phone, which the folder shows by now.
        let link = Arc::clone(&lock(&k.state).link);
        *lock(&link.versions) = Versions::default();
        lock(&link.versions).seen(None, "DCIM/a.jpg", read);
        k.open(3, libc::O_WRONLY | libc::O_TRUNC);
        assert_eq!(base(&k), Some(read));
        assert_eq!(lock(&k.state).unsaved(3).unwrap().base, Some(read));
    }

    /// A viewer that shows what the phone changed doesn't have the editor save over it.
    #[test]
    fn a_change_is_made_from_what_that_very_program_read() {
        let mut k = Kernel::new("programs");
        let mut other = Command::new("sleep").arg("60").spawn().unwrap();
        let (editor, viewer) = (std::process::id(), other.id());
        let (old, new) = (PhoneVersion { size: 5, modified: 900 }, PhoneVersion { size: 5, modified: 1500 });
        let link = Arc::clone(&lock(&k.state).link);
        // Every thread is its program.
        // SAFETY: always safe.
        let thread = unsafe { libc::syscall(libc::SYS_gettid) } as u32;
        assert_eq!(Program::of(thread), Program::of(editor));
        assert!(Program::of(editor).is_some() && Program::of(editor) != Program::of(viewer));
        lock(&link.versions).seen(Program::of(editor), "DCIM/a.jpg", old);
        lock(&link.versions).seen(Program::of(viewer), "DCIM/a.jpg", new);

        let mut made_from = |pid: u32| {
            k.pid = pid;
            k.open(3, libc::O_WRONLY | libc::O_TRUNC);
            lock(&k.state).edits[&3].base
        };
        assert_eq!(made_from(viewer), Some(new));
        // The same file, still open there: now it's what the editor has.
        assert_eq!(made_from(editor), Some(old));
        // Another one, which wasn't seen reading it, may have either.
        assert_eq!(made_from(0), None);
        // Reading what that one is writing tells nothing of what it's from.
        assert_eq!(lock(&link.versions).base(Program::of(viewer), "DCIM/a.jpg", None), Some(new));
        k.pid = viewer;
        let reader = k.open(3, libc::O_RDONLY);
        assert_eq!(k.call(FUSE_READ, 3, as_bytes(&read_in(reader, 0, 10))), Reply::ok(b""));
        assert_eq!(lock(&link.versions).base(Program::of(viewer), "DCIM/a.jpg", None), None);
        other.kill().unwrap();
        other.wait().unwrap();
    }

    /// The kernel reads nothing of an empty file, so opening it has to count.
    #[test]
    fn an_empty_file_that_was_opened_counts_as_read() {
        let mut k = Kernel::new("empty");
        let link = Arc::clone(&lock(&k.state).link);
        let since = PhoneVersion { size: 9, modified: 2000 };
        let base = |rel: &str| lock(&link.versions).base(None, rel, Some(since));
        let list = |k: &Kernel, a, b| {
            let entry =
                |name: &str, size| StorageEntry { name: name.into(), size, modified: 1500, is_dir: false };
            lock(&k.state).cache_dir("DCIM", Arc::new(vec![entry("a.jpg", a), entry("b.jpg", b)]));
        };
        list(&k, 0, 5);
        lock(&k.state).intern_path("DCIM/a.jpg", InodeMeta { is_dir: false, size: 0, modified_ms: 0 });
        let b = lock(&k.state).intern_path("DCIM/b.jpg", file_meta());
        // Only to write tells nothing of what's in there.
        k.open(3, libc::O_WRONLY);
        assert_eq!(base("DCIM/a.jpg"), Some(since));
        k.open(3, libc::O_RDONLY);
        let empty = PhoneVersion { size: 0, modified: 1500 };
        assert_eq!(base("DCIM/a.jpg"), Some(empty));

        // Emptied on the phone after it was opened, and before it's read.
        k.open(b, libc::O_RDWR);
        assert_eq!(base("DCIM/b.jpg"), Some(since), "not empty: a read tells");
        list(&k, 0, 0);
        assert_eq!(k.call(FUSE_GETATTR, b, &[]).error, 0);
        assert_eq!(base("DCIM/b.jpg"), Some(empty));
    }

    #[test]
    fn only_opening_with_truncate_empties_a_file() {
        let truncate = FuseOpenIn { flags: (libc::O_WRONLY | libc::O_TRUNC) as u32, unused: 0 };
        assert!(empties(&truncate));
        assert!(!empties(&FuseOpenIn { flags: libc::O_WRONLY as u32, unused: 0 }));
    }

    fn with_name<T: Copy>(head: &T, name: &[u8]) -> Vec<u8> {
        [as_bytes(head), name].concat()
    }

    fn read_in(fh: u64, offset: u64, size: u32) -> FuseReadIn {
        FuseReadIn { fh, offset, size, read_flags: 0, lock_owner: 0, flags: 0, padding: 0 }
    }

    fn setattr_in(valid: u32, size: u64) -> FuseSetAttrIn {
        FuseSetAttrIn {
            valid,
            padding: 0,
            fh: 0,
            size,
            lock_owner: 0,
            atime: 0,
            mtime: 0,
            ctime: 0,
            atimensec: 0,
            mtimensec: 0,
            ctimensec: 0,
            mode: 0,
            unused4: 0,
            uid: 0,
            gid: 0,
            unused5: 0,
        }
    }

    #[test]
    fn free_space_is_that_of_the_storage_asked_about() {
        let mut k = Kernel::new("space");
        let space = |free: u64, total: u64| Some(StorageSpace { free: free << 30, total: total << 30 });
        {
            let mut state = lock(&k.state);
            state.note_space("", space(200, 256));
            state.note_space("DCIM/Camera", space(200, 256));
            state.note_space("SD card/Films", space(2, 64));
            let folder = || InodeMeta { is_dir: true, size: 4096, modified_ms: 0 };
            assert_eq!(state.intern_path("SD card", folder()), 4);
            assert_eq!(state.intern_path("Music", folder()), 5);
        }
        let mut gigabytes = |ino: u64| {
            let statfs: FuseKStatfs = k.call(FUSE_STATFS, ino, &[]).read();
            assert_eq!(statfs.bfree, statfs.bavail);
            let bytes = |blocks: u64| (blocks * u64::from(statfs.bsize)) >> 30;
            (bytes(statfs.bfree), bytes(statfs.blocks))
        };
        assert_eq!(gigabytes(FUSE_ROOT_ID), (200, 256));
        assert_eq!(gigabytes(3), (200, 256), "a file in a folder that was listed");
        assert_eq!(gigabytes(4), (2, 64), "the card");
        assert_eq!(gigabytes(5), (1 << 20, 1 << 20), "one nobody opened yet");
        // The phone can't say any more.
        lock(&k.state).note_space("DCIM", None);
        let statfs: FuseKStatfs = k.call(FUSE_STATFS, 2, &[]).read();
        assert_eq!(statfs.bfree, 1 << 38);
    }

    #[test]
    fn init_statfs_and_the_requests_answered_at_once() {
        let mut k = Kernel::new("session");
        let init = FuseInitIn { major: 7, minor: 31, max_readahead: 4096, flags: 0xffff_ffff };
        let out: FuseInitOut = k.call(FUSE_INIT, 0, as_bytes(&init)).read();
        assert_eq!((out.major, out.minor), (FUSE_KERNEL_VERSION, FUSE_KERNEL_MINOR_VERSION));
        assert_eq!(out.max_readahead, 128 * 1024);
        assert_eq!(out.flags, FUSE_ASYNC_READ | FUSE_BIG_WRITES | FUSE_ATOMIC_O_TRUNC);
        assert_eq!((out.max_background, out.congestion_threshold), (16, 12));
        assert_eq!((out.max_write, out.time_gran), (128 * 1024, 1_000_000_000));
        // An older kernel keeps its own minor version and a larger readahead.
        let init = FuseInitIn { major: 7, minor: 19, max_readahead: 1 << 20, flags: FUSE_ASYNC_READ };
        let out: FuseInitOut = k.call(FUSE_INIT, 0, as_bytes(&init)).read();
        assert_eq!((out.minor, out.max_readahead, out.flags), (19, 1 << 20, FUSE_ASYNC_READ));
        assert_eq!(k.call(FUSE_INIT, 0, &[0; 4]), Reply::err(libc::EINVAL));

        let statfs: FuseKStatfs = k.call(FUSE_STATFS, FUSE_ROOT_ID, &[]).read();
        // Nothing known yet: nothing is refused that would fit.
        assert_eq!((statfs.blocks, statfs.bfree, statfs.bavail), (1 << 38, 1 << 38, 1 << 38));
        assert_eq!((statfs.files, statfs.ffree), (1_000_000, 900_000));
        assert_eq!((statfs.bsize, statfs.namelen, statfs.frsize), (4096, 255, 4096));

        for opcode in [FUSE_ACCESS, FUSE_FSYNCDIR, FUSE_RELEASEDIR] {
            assert_eq!(k.call(opcode, 2, &[]), Reply::ok(&[]), "{opcode}");
        }
        // FORGET gets no reply; an unknown request gets ENOSYS.
        assert_eq!(k.send(FUSE_FORGET, 3, &[0; 8]), (true, None));
        assert_eq!(k.send(FUSE_BATCH_FORGET, 0, &[0; 8]), (true, None));
        assert_eq!(k.call(9_999, 0, &[]), Reply::err(libc::ENOSYS));
        // DESTROY is answered, and ends the loop.
        assert_eq!(k.send(FUSE_DESTROY, 0, &[]), (false, Some(Reply::ok(&[]))));
    }

    #[test]
    fn lookup_getattr_and_setattr() {
        let mut k = Kernel::new("attrs");
        assert_eq!(k.call(FUSE_LOOKUP, FUSE_ROOT_ID, b"..\0"), Reply::err(libc::ENOENT));
        assert_eq!(k.call(FUSE_LOOKUP, 77, b"a.jpg\0"), Reply::err(libc::ENOENT));
        // Looking in a known folder asks the phone.
        assert_eq!(k.call(FUSE_LOOKUP, 2, b"a.jpg\0"), Reply::err(libc::ENOTCONN));

        let root: FuseAttrOut = k.call(FUSE_GETATTR, FUSE_ROOT_ID, &[]).read();
        assert_eq!((root.attr_valid, root.attr.ino, root.attr.size), (2, FUSE_ROOT_ID, 4096));
        assert_eq!((root.attr.mode, root.attr.nlink), (libc::S_IFDIR | 0o755, 2));
        // SAFETY: always safe.
        let (uid, gid) = unsafe { (libc::geteuid(), libc::getegid()) };
        assert_eq!((root.attr.uid, root.attr.gid, root.attr.blksize), (uid, gid, 4096));
        assert_eq!(k.call(FUSE_GETATTR, 77, &[]), Reply::err(libc::ENOENT));
        // The phone can't be asked: what was last known.
        let file: FuseAttrOut = k.call(FUSE_GETATTR, 3, &[]).read();
        assert_eq!((file.attr.ino, file.attr.size, file.attr.blocks), (3, 5, 1));
        assert_eq!((file.attr.mode, file.attr.nlink), (libc::S_IFREG | 0o644, 1));
        assert_eq!((file.attr.mtime, file.attr.mtimensec, file.attr.ctime), (1, 500_000_000, 1));

        assert_eq!(k.call(FUSE_SETATTR, 3, &[0; 8]), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_SETATTR, 77, as_bytes(&setattr_in(0, 0))), Reply::err(libc::ENOENT));
        let same: FuseAttrOut = k.call(FUSE_SETATTR, 3, as_bytes(&setattr_in(0, 0))).read();
        assert_eq!(same.attr.size, 5);
        // A size change on an open file resizes its spool and marks it unsaved.
        k.open_with_spool(9, 3, "DCIM/a.jpg", b"hello", false);
        let cut: FuseAttrOut = k.call(FUSE_SETATTR, 3, as_bytes(&setattr_in(FATTR_SIZE, 3))).read();
        assert_eq!(cut.attr.size, 3);
        assert_eq!((k.spool_len(3), k.is_unsaved(3)), (Some(3), Some(true)));
        let after: FuseAttrOut = k.call(FUSE_GETATTR, 3, &[]).read();
        assert_eq!(after.attr.size, 3);
    }

    #[test]
    fn opendir_readdir_open_and_their_handles() {
        let mut k = Kernel::new("open");
        assert_eq!(k.call(FUSE_OPENDIR, 77, &[]), Reply::err(libc::ENOENT));
        let dir: FuseOpenOut = k.call(FUSE_OPENDIR, 2, &[]).read();
        assert_eq!((dir.fh, dir.open_flags), (1, 0));
        let dir: FuseOpenOut = k.call(FUSE_OPENDIR, FUSE_ROOT_ID, &[]).read();
        assert_eq!(dir.fh, 2);
        // A folder handle is a number only: nothing is kept for it.
        assert!(lock(&k.state).handles.is_empty());

        assert_eq!(k.call(FUSE_READDIR, 2, &[0; 8]), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_READDIR, 77, as_bytes(&read_in(1, 0, 4096))), Reply::err(libc::ENOENT));
        assert_eq!(k.call(FUSE_READDIR, 2, as_bytes(&read_in(1, 0, 4096))), Reply::err(libc::ENOTCONN));

        let open = FuseOpenIn { flags: libc::O_RDONLY as u32, unused: 0 };
        assert_eq!(k.call(FUSE_OPEN, 3, &[0; 4]), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_OPEN, 77, as_bytes(&open)), Reply::err(libc::ENOENT));
        let file: FuseOpenOut = k.call(FUSE_OPEN, 3, as_bytes(&open)).read();
        assert_eq!((file.fh, file.open_flags), (3, 0));
        let state = lock(&k.state);
        let h = &state.handles[&3];
        assert_eq!((h.nodeid, h.rel_path.as_str(), h.wrote), (3, "DCIM/a.jpg", false));
        assert!(!state.edits.contains_key(&3) && h.read_cache_data.is_empty());
    }

    #[test]
    fn read_from_a_spool_the_cache_or_the_phone() {
        let mut k = Kernel::new("read");
        assert_eq!(k.call(FUSE_READ, 3, &[0; 8]), Reply::err(libc::EINVAL));
        k.open_with_spool(5, 3, "DCIM/a.jpg", b"hello world", true);
        assert_eq!(k.call(FUSE_READ, 3, as_bytes(&read_in(5, 6, 100))), Reply::ok(b"world"));
        // Read before, with nothing written: kept from the last read.
        lock(&k.state).edits.clear();
        let mut cached = handle(3, "DCIM/a.jpg");
        cached.read_cache_offset = 10;
        cached.read_cache_data = b"0123456789".to_vec();
        lock(&k.state).handles.insert(6, cached);
        assert_eq!(k.call(FUSE_READ, 3, as_bytes(&read_in(6, 12, 4))), Reply::ok(b"2345"));
        // Not all of it cached: the phone is asked.
        assert_eq!(k.call(FUSE_READ, 3, as_bytes(&read_in(6, 18, 4))), Reply::err(libc::ENOTCONN));
        assert_eq!(k.call(FUSE_READ, 3, as_bytes(&read_in(6, 4, 4))), Reply::err(libc::ENOTCONN));
        // No such handle: the inode's path, else nothing.
        assert_eq!(k.call(FUSE_READ, 3, as_bytes(&read_in(40, 0, 4))), Reply::err(libc::ENOTCONN));
        assert_eq!(k.call(FUSE_READ, 77, as_bytes(&read_in(40, 0, 4))), Reply::err(libc::ENOENT));
    }

    #[test]
    fn write_flush_and_release() {
        let mut k = Kernel::new("write");
        assert_eq!(k.call(FUSE_WRITE, 3, &[0; 8]), Reply::err(libc::EINVAL));
        // Fewer bytes than it says.
        assert_eq!(k.call(FUSE_WRITE, 3, &with_name(&write_in(5, 0, 4), b"abc")), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_WRITE, 3, &with_name(&write_in(40, 0, 3), b"abc")), Reply::err(libc::EBADF));

        k.open_with_spool(5, 3, "DCIM/a.jpg", b"hello", false);
        let out: FuseWriteOut = k.call(FUSE_WRITE, 3, &with_name(&write_in(5, 4, 3), b"abc")).read();
        assert_eq!(out.size, 3);
        assert_eq!((k.spool_len(3), k.is_unsaved(3)), (Some(7), Some(true)));
        let attr: FuseAttrOut = k.call(FUSE_GETATTR, 3, &[]).read();
        assert_eq!(attr.attr.size, 7);

        let flush = flush_in;
        let fsync = |fh| FuseFsyncIn { fh, fsync_flags: 0, padding: 0 };
        assert_eq!(k.call(FUSE_FLUSH, 3, &[0; 4]), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_FSYNC, 3, &[0; 4]), Reply::err(libc::EINVAL));
        // Unsaved: the upload fails, and the writes stay unsaved.
        assert_eq!(k.call(FUSE_FLUSH, 3, as_bytes(&flush(5))), Reply::err(libc::ENOTCONN));
        assert_eq!(k.is_unsaved(3), Some(true));
        assert_eq!(k.call(FUSE_FSYNC, 3, as_bytes(&fsync(5))), Reply::err(libc::ENOTCONN));
        assert_eq!(k.is_unsaved(3), Some(true));
        // Nothing unsaved, or no such handle: nothing to do.
        lock(&k.state).handles.insert(6, handle(3, "DCIM/a.jpg"));
        assert_eq!(k.call(FUSE_FLUSH, 3, as_bytes(&flush(6))), Reply::ok(&[]));
        assert_eq!(k.call(FUSE_FLUSH, 3, as_bytes(&flush(40))), Reply::ok(&[]));
        // A file deleted while open: its writes are dropped, not uploaded.
        k.open_with_spool(7, 88, "DCIM/gone.jpg", b"x", true);
        assert_eq!(k.call(FUSE_FLUSH, 88, as_bytes(&flush(7))), Reply::ok(&[]));
        assert_eq!(k.is_unsaved(88), Some(false));

        let release = release_in;
        assert_eq!(k.call(FUSE_RELEASE, 3, &[0; 8]), Reply::err(libc::EINVAL));
        // Closed: it is answered even when its last upload fails, and forgotten.
        assert_eq!(k.call(FUSE_RELEASE, 3, as_bytes(&release(5))), Reply::ok(&[]));
        assert_eq!(k.call(FUSE_RELEASE, 3, as_bytes(&release(6))), Reply::ok(&[]));
        assert_eq!(k.call(FUSE_RELEASE, 3, as_bytes(&release(40))), Reply::ok(&[]));
        let state = lock(&k.state);
        assert_eq!(state.handles.keys().copied().collect::<Vec<_>>(), [7]);
    }

    #[test]
    fn create_mknod_mkdir_unlink_rmdir_and_rename_up_to_the_phone() {
        let mut k = Kernel::new("names");
        let create = FuseCreateIn { flags: 0, mode: 0o644, umask: 0, padding: 0 };
        let mknod = FuseMknodIn { mode: 0o644, rdev: 0, umask: 0, padding: 0 };
        assert_eq!(k.call(FUSE_CREATE, 2, as_bytes(&create)), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_CREATE, 2, &with_name(&create, b"..\0")), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_CREATE, 77, &with_name(&create, b"b.txt\0")), Reply::err(libc::ENOENT));
        assert_eq!(k.call(FUSE_MKNOD, 2, as_bytes(&mknod)), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_MKNOD, 77, &with_name(&mknod, b"b.txt\0")), Reply::err(libc::ENOENT));

        let mkdir = FuseMkdirIn { mode: 0o755, umask: 0 };
        assert_eq!(k.call(FUSE_MKDIR, 2, as_bytes(&mkdir)), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_MKDIR, 2, &with_name(&mkdir, b"a/b\0")), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_MKDIR, 77, &with_name(&mkdir, b"New\0")), Reply::err(libc::ENOENT));
        assert_eq!(k.call(FUSE_MKDIR, 2, &with_name(&mkdir, b"New\0")), Reply::err(libc::ENOTCONN));

        for opcode in [FUSE_UNLINK, FUSE_RMDIR] {
            assert_eq!(k.call(opcode, 2, b"\0"), Reply::err(libc::EINVAL), "{opcode}");
            assert_eq!(k.call(opcode, 77, b"a.jpg\0"), Reply::err(libc::ENOENT), "{opcode}");
            assert_eq!(k.call(opcode, 2, b"a.jpg\0"), Reply::err(libc::ENOTCONN), "{opcode}");
        }
        // Nothing was forgotten without the phone saying so.
        assert_eq!(lock(&k.state).path_to_ino.get("DCIM/a.jpg"), Some(&3));

        let rename = FuseRenameIn { newdir: FUSE_ROOT_ID };
        let rename2 = |flags| FuseRename2In { newdir: FUSE_ROOT_ID, flags, padding: 0 };
        assert_eq!(k.call(FUSE_RENAME, 2, &[0; 4]), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_RENAME2, 2, as_bytes(&rename)), Reply::err(libc::EINVAL));
        // RENAME_EXCHANGE and RENAME_WHITEOUT: not something the phone can do.
        assert_eq!(
            k.call(FUSE_RENAME2, 2, &with_name(&rename2(2), b"a.jpg\0b.jpg\0")),
            Reply::err(libc::EINVAL)
        );
        assert_eq!(
            k.call(FUSE_RENAME2, 2, &with_name(&rename2(4), b"a.jpg\0b.jpg\0")),
            Reply::err(libc::EINVAL)
        );
        assert_eq!(k.call(FUSE_RENAME, 2, as_bytes(&rename)), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_RENAME, 2, &with_name(&rename, b"a.jpg\0")), Reply::err(libc::EINVAL));
        assert_eq!(k.call(FUSE_RENAME, 77, &with_name(&rename, b"a.jpg\0b.jpg\0")), Reply::err(libc::ENOENT));
        let to_nowhere = FuseRenameIn { newdir: 77 };
        assert_eq!(
            k.call(FUSE_RENAME, 2, &with_name(&to_nowhere, b"a.jpg\0b.jpg\0")),
            Reply::err(libc::ENOENT)
        );
        // NOREPLACE looks for the new name first; a plain rename goes to the phone.
        let noreplace = with_name(&rename2(RENAME_NOREPLACE), b"a.jpg\0b.jpg\0");
        assert_eq!(k.call(FUSE_RENAME2, 2, &noreplace), Reply::err(libc::ENOTCONN));
        assert_eq!(
            k.call(FUSE_RENAME, 2, &with_name(&rename, b"a.jpg\0b.jpg\0")),
            Reply::err(libc::ENOTCONN)
        );
        assert_eq!(lock(&k.state).ino_to_path.get(&3).map(String::as_str), Some("DCIM/a.jpg"));
    }

    #[test]
    fn listed_names_get_inodes_only_when_looked_up() {
        let mut k = Kernel::new("listing");
        let entry =
            |name: &str, size| StorageEntry { name: name.into(), size, modified: 1500, is_dir: false };
        lock(&k.state).cache_dir("DCIM", Arc::new(vec![entry("a.jpg", 5), entry("readme.txt", 7)]));
        let listed = k.call(FUSE_READDIR, 2, as_bytes(&read_in(1, 0, 4096)));
        assert_eq!(listed.error, 0);
        assert!(!lock(&k.state).path_to_ino.contains_key("DCIM/readme.txt"));

        // The phone takes README.txt for readme.txt.
        let found: FuseEntryOut = k.call(FUSE_LOOKUP, 2, b"README.txt\0").read();
        assert_eq!(found.attr.size, 7);
        assert_eq!(lock(&k.state).ino_to_path[&found.nodeid], "DCIM/README.txt");
        assert_eq!(k.send(FUSE_FORGET, found.nodeid, &1u64.to_ne_bytes()), (true, None));
        assert!(!lock(&k.state).ino_to_path.contains_key(&found.nodeid));

        let again: FuseEntryOut = k.call(FUSE_LOOKUP, 2, b"readme.txt\0").read();
        let one = FuseForgetOne { nodeid: again.nodeid, nlookup: 1 };
        let batch = [as_bytes(&FuseBatchForgetIn { count: 1, dummy: 0 }), as_bytes(&one)].concat();
        assert_eq!(k.send(FUSE_BATCH_FORGET, 0, &batch), (true, None));
        assert!(!lock(&k.state).ino_to_path.contains_key(&again.nodeid));

        // Taken under another case, unless it's the file itself changing case.
        let rename2 = FuseRename2In { newdir: 2, flags: RENAME_NOREPLACE, padding: 0 };
        let changed = |names: &[u8]| {
            let hdr = FuseInHeader {
                len: 0,
                opcode: FUSE_RENAME2,
                unique: 1,
                nodeid: 2,
                uid: 0,
                gid: 0,
                pid: 0,
                padding: 0,
            };
            (hdr, with_name(&rename2, names))
        };
        let (hdr, body) = changed(b"a.jpg\0b.jpg\0");
        assert_eq!(paths_changed(&lock(&k.state), &hdr, &body), ["DCIM/a.jpg", "DCIM/b.jpg"]);
    }

    #[test]
    fn only_what_copies_a_whole_file_leaves_the_loop() {
        let mut k = Kernel::new("copies");
        k.open_with_spool(5, 3, "DCIM/a.jpg", b"hello", true);
        let other = lock(&k.state).intern_path("DCIM/b.jpg", file_meta());
        lock(&k.state).handles.insert(7, handle(other, "DCIM/b.jpg"));
        let header = |opcode, nodeid| FuseInHeader {
            len: 0,
            opcode,
            unique: 1,
            nodeid,
            uid: 0,
            gid: 0,
            pid: 0,
            padding: 0,
        };
        let copies = |opcode, ino, body: &[u8]| copies_a_file(&lock(&k.state), &header(opcode, ino), body);
        assert!(copies(FUSE_FLUSH, 3, as_bytes(&flush_in(5))), "unsaved writes go to the phone");
        assert!(!copies(FUSE_FLUSH, other, as_bytes(&flush_in(7))));
        assert!(!copies(FUSE_WRITE, 3, as_bytes(&write_in(5, 0, 1))));
        assert!(
            copies(FUSE_WRITE, other, as_bytes(&write_in(7, 0, 1))),
            "the first write brings the file over"
        );
        assert!(!copies(FUSE_SETATTR, other, as_bytes(&setattr_in(0, 0))));
        // By its name, the phone's file itself changes; what's being written here doesn't go there yet.
        assert!(copies(FUSE_SETATTR, other, as_bytes(&setattr_in(FATTR_SIZE, 3))));
        assert!(!copies(FUSE_SETATTR, 3, as_bytes(&setattr_in(FATTR_SIZE, 3))));
        let open = |size| FuseSetAttrIn { fh: 7, ..setattr_in(FATTR_SIZE | FATTR_FH, size) };
        assert!(copies(FUSE_SETATTR, other, as_bytes(&open(3))));
        assert!(!copies(FUSE_SETATTR, other, as_bytes(&open(0))), "nothing of it stays");
        assert!(!copies(FUSE_READ, other, as_bytes(&read_in(7, 0, 10))));

        // Reading a part has its own threads, unless it's here already.
        let reads = |ino, fh| {
            reads_from_phone(&lock(&k.state), &header(FUSE_READ, ino), as_bytes(&read_in(fh, 2, 4)))
        };
        assert!(!reads(3, 5), "what's written here is read here");
        assert!(reads(other, 7));
        lock(&k.state).handles.get_mut(&7).unwrap().read_cache_data = b"01234567".to_vec();
        assert!(!reads(other, 7));
        lock(&k.state).forget_read(other);
        assert!(reads(other, 7));
    }

    /// A phone that stops halfway through a file: the next bytes never come.
    #[test]
    fn a_read_that_gets_nothing_ends() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        runtime.block_on(async {
            let limit = Duration::from_millis(10);
            let nothing = std::future::pending::<Result<(), ()>>();
            assert_eq!(in_time(limit, nothing).await, Err(-libc::ETIMEDOUT));
            assert_eq!(in_time(limit, async { Ok::<_, ()>(5) }).await, Ok(5));
            assert_eq!(in_time(limit, async { Err::<(), _>("reset") }).await, Err(-libc::EIO));
        });
    }

    /// Everything about one file is answered in order, on whichever thread.
    /// `rm -r` on a folder of thousands of photos: the other folders answer meanwhile.
    #[test]
    fn removing_a_folder_leaves_the_loop() {
        let k = Kernel::new("rmdir");
        let folder = InodeMeta { is_dir: true, size: 4096, modified_ms: 0 };
        let trip = lock(&k.state).intern_path("DCIM/Trip", folder);
        let header = |opcode, unique, nodeid| FuseInHeader {
            len: 0,
            opcode,
            unique,
            nodeid,
            uid: 0,
            gid: 0,
            pid: 0,
            padding: 0,
        };
        let removed = |opcode, name: &[u8]| removes_a_folder(&lock(&k.state), &header(opcode, 1, 2), name);
        assert_eq!(removed(FUSE_RMDIR, b"Trip\0"), Some(trip));
        assert_eq!(removed(FUSE_RMDIR, b"Unknown\0"), None);
        assert_eq!(removed(FUSE_UNLINK, b"Trip\0"), None, "a file goes at once");
    }

    /// A phone from before 0.1.8 deletes the folder with what was saved in it just before.
    #[test]
    fn a_save_waits_until_the_folder_its_in_is_removed() {
        let k = Kernel::new("rmdir-save");
        let folder = InodeMeta { is_dir: true, size: 4096, modified_ms: 0 };
        let (trip, inside, beside) = {
            let mut state = lock(&k.state);
            (
                state.intern_path("DCIM/Trip", folder),
                state.intern_path("DCIM/Trip/new.txt", file_meta()),
                state.intern_path("DCIM/Trip 2.txt", file_meta()),
            )
        };
        let mount = FuseMount::new(OwnedFd::from(k.ours.try_clone().unwrap()), k.state.clone());
        mount.pretend_busy(trip);
        let waits = |opcode, nodeid| {
            let hdr = FuseInHeader { len: 0, opcode, unique: 1, nodeid, uid: 0, gid: 0, pid: 0, padding: 0 };
            mount.waits_for(&hdr, as_bytes(&flush_in(5)), None)
        };
        for opcode in [FUSE_FLUSH, FUSE_FSYNC, FUSE_RELEASE] {
            assert_eq!(waits(opcode, inside), Some(trip), "{opcode}");
            assert_eq!(waits(opcode, beside), None, "{opcode}");
        }
    }

    #[test]
    fn a_files_requests_keep_their_order() {
        let mut k = Kernel::new("order");
        k.open_with_spool(5, 3, "DCIM/a.jpg", b"hello", true);
        let ours = OwnedFd::from(k.ours.try_clone().unwrap());
        let mount = FuseMount::new(ours, k.state.clone());
        k.theirs.set_nonblocking(false).unwrap();
        k.theirs.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let header = |opcode, unique| FuseInHeader {
            len: 0,
            opcode,
            unique,
            nodeid: 3,
            uid: 0,
            gid: 0,
            pid: 0,
            padding: 0,
        };
        let (flush, release) = (flush_in(5), release_in(5));
        assert!(mount.dispatch(header(FUSE_FLUSH, 1), as_bytes(&flush)));
        assert!(mount.dispatch(header(FUSE_FSYNC, 2), as_bytes(&flush)));
        assert!(mount.dispatch(header(FUSE_RELEASE, 3), as_bytes(&release)));
        let mut answered = Vec::new();
        let mut buf = vec![0; 1024];
        for _ in 0..3 {
            let n = k.theirs.recv(&mut buf).unwrap();
            let out: FuseOutHeader = read_struct(&buf[..n]).unwrap();
            answered.push((out.unique, out.error));
        }
        // No phone: the saves fail, and closing is answered all the same.
        assert_eq!(answered, [(1, -libc::ENOTCONN), (2, -libc::ENOTCONN), (3, 0)]);
        mount.finish();
        assert!(lock(&k.state).handles.is_empty());
    }
}
