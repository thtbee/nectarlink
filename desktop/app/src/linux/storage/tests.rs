// SPDX-License-Identifier: GPL-3.0-or-later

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

    // Upsert is idempotent.
    let again = upsert_xbel_bookmarks_content(&with_phone, mount, "Pixel 9 Pro");
    assert_eq!(again.matches("href=\"file:///home/alice/Nectarlink/Pixel%209%20Pro\"").count(), 1);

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

fn handle(nodeid: u64, rel_path: &str) -> OpenFileHandle {
    OpenFileHandle {
        nodeid,
        rel_path: rel_path.to_owned(),
        dirty: false,
        spool: None,
        read_cache_offset: 0,
        read_cache_data: Vec::new(),
    }
}

fn file_meta() -> InodeMeta {
    InodeMeta { is_dir: false, size: 1, modified_ms: 0 }
}

fn test_state() -> FuseState {
    FuseState::new(DeviceId([1; 32]))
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
fn unsaved_writes_decide_the_reported_size() {
    let dir = test_spool_dir("len");
    let mut state = test_state();
    let ino = state.intern_path("a.bin", file_meta());
    assert_eq!(state.unsaved_len(ino), None);
    let mut spool = Spool::create(&dir).unwrap();
    spool.write_at(0, &[0; 9]).unwrap();
    let mut open = handle(ino, "a.bin");
    open.spool = Some(spool);
    open.dirty = true;
    state.handles.insert(1, open);
    assert_eq!(state.unsaved_len(ino), Some(9));
    state.handles.get_mut(&1).unwrap().dirty = false;
    assert_eq!(state.unsaved_len(ino), None, "saved: the phone knows");
    state.handles.clear();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sanitizes_device_folder_names() {
    assert_eq!(sanitize_folder_name("Pixel 9 Pro"), "Pixel 9 Pro");
    assert!(!sanitize_folder_name("../bad/name").contains('/'));
}

#[test]
fn maintains_gtk_bookmarks_idempotently_and_preserves_user_entries() {
    let mount = Path::new("/home/alice/Nectarlink/Galaxy S24");
    let existing = "file:///home/alice/Music Music\n";
    let once = upsert_gtk_bookmarks_content(existing, mount, "Galaxy S24");
    let twice = upsert_gtk_bookmarks_content(&once, mount, "Galaxy S24");
    assert_eq!(once, twice);
    assert_eq!(remove_gtk_bookmarks_content(&twice, mount), existing);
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
