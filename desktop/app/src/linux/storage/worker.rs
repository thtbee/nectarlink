// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) fn mount_worker(mounted: &Arc<MountedDevice>) {
    if mounted.stop.load(Ordering::Acquire) {
        return;
    }
    note_mounted_at(&mounted.mount_path);
    let Some(fuse_fd) = open_fuse_mount(&mounted.mount_path) else {
        tracing::warn!(
            path = %mounted.mount_path.display(),
            "FUSE mount unavailable (ensure /dev/fuse and fusermount3 are installed)"
        );
        close_mount_point(&mounted.mount_path);
        mounted.refused.store(true, Ordering::Release);
        *lock(&mounted.died_at) = Some(Instant::now());
        // Taken away on purpose meanwhile, it says nothing.
        if !mounted.stop.load(Ordering::Acquire) && note_refused(&mounted.mount_path) {
            mounted.try_now();
            sync();
        }
        return;
    };
    mounted.mounted.store(true, Ordering::Release);
    note_worked(&mounted.mount_path);

    let raw_fd = fuse_fd.as_raw_fd();
    let mount = FuseMount::new(fuse_fd, Arc::clone(&mounted.fuse_state));
    let wake_fd = mounted.wake.1.as_raw_fd();
    let mut buf = vec![0u8; MAX_FUSE_MSG_LEN];
    let hdr_size = std::mem::size_of::<FuseInHeader>();

    while !mounted.stop.load(Ordering::Acquire) {
        let mut pfd = [
            libc::pollfd { fd: raw_fd, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: wake_fd, events: libc::POLLIN, revents: 0 },
        ];
        // As long as it takes: a request, the unmount, or `stop_and_join` ends it.
        // SAFETY: `pfd` is a valid 2-element `pollfd` array.
        let prc = unsafe { libc::poll(pfd.as_mut_ptr(), 2, -1) };
        if mounted.stop.load(Ordering::Acquire) {
            break;
        }
        if prc < 0 {
            let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            if err == libc::EINTR {
                continue;
            }
            break;
        }
        if prc == 0 || (pfd[0].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0 {
            if (pfd[0].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0 {
                break;
            }
            continue;
        }
        if (pfd[0].revents & libc::POLLIN) == 0 {
            continue;
        }

        // SAFETY: `buf` is a valid mutable heap buffer and `raw_fd` is our open `/dev/fuse` descriptor.
        let n = unsafe { libc::read(raw_fd, buf.as_mut_ptr().cast(), buf.len()) };
        if n < 0 {
            let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            if err == libc::EINTR || err == libc::EAGAIN {
                continue;
            }
            // ENODEV means the filesystem was unmounted.
            break;
        }
        let n = n as usize;
        if n < hdr_size {
            continue;
        }
        let Some(hdr) = read_struct::<FuseInHeader>(&buf[..hdr_size]) else {
            continue;
        };
        let body = &buf[hdr_size..n];
        if mounted.cache_stale.swap(false, Ordering::AcqRel) {
            lock(&mounted.fuse_state).invalidate_all();
        }
        if !mount.dispatch(hdr, body) {
            break;
        }
    }

    unmount_fuse_path(&mounted.mount_path);
    close_mount_point(&mounted.mount_path);
    mount.finish();
    *lock(&mounted.died_at) = Some(Instant::now());
}
