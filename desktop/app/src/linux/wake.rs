// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Lets a thread sleep until something happens instead of looking every so
//! often (an eventfd, which `poll` can wait for beside other descriptors).

#![allow(unsafe_code)]

use std::{
    os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
    time::Duration,
};

/// Ends a sleeping thread's wait, from any other thread.
#[derive(Debug)]
pub(crate) struct Waker(OwnedFd);

impl Waker {
    pub(crate) fn new() -> std::io::Result<Self> {
        // SAFETY: eventfd returns a new descriptor, or -1.
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: `fd` is new and owned by nothing else.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    /// Wakes the thread in [`Waker::wait`], or its next wait.
    pub(crate) fn wake(&self) {
        let one = 1u64;
        // SAFETY: writes the 8 bytes an eventfd takes, from a live local.
        let _ = unsafe { libc::write(self.0.as_raw_fd(), (&raw const one).cast(), 8) };
    }

    /// Sleeps until woken, until `other` has something to read, or for `limit`
    /// (`None`: no limit). False when `other` was closed at its far end.
    pub(crate) fn wait(&self, other: Option<RawFd>, limit: Option<Duration>) -> bool {
        let poll_in = |fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        // poll skips a negative descriptor.
        let mut fds = [poll_in(self.0.as_raw_fd()), poll_in(other.unwrap_or(-1))];
        let limit = limit.map_or(-1, |l| l.as_millis().try_into().unwrap_or(libc::c_int::MAX));
        // SAFETY: `fds` is a live array of its stated length.
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, limit) };
        if fds[0].revents != 0 {
            let mut count = 0u64;
            // SAFETY: reads the 8 bytes of an eventfd into a live local; the
            // descriptor doesn't block.
            let _ = unsafe { libc::read(self.0.as_raw_fd(), (&raw mut count).cast(), 8) };
        }
        fds[1].revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_wait_ends_when_woken_when_the_other_end_speaks_or_leaves() {
        let waker = Waker::new().unwrap();
        waker.wake();
        waker.wake();
        let started = Instant::now();
        assert!(waker.wait(None, None), "woken before it slept");
        // That took both wakes: the next one sleeps its time.
        assert!(waker.wait(None, Some(Duration::from_millis(30))));
        assert!(started.elapsed() >= Duration::from_millis(30));

        let (reader, writer) = std::io::pipe().unwrap();
        std::io::Write::write_all(&mut &writer, b"x").unwrap();
        assert!(waker.wait(Some(reader.as_raw_fd()), None));
        std::io::Read::read_exact(&mut &reader, &mut [0u8]).unwrap();
        drop(writer);
        assert!(!waker.wait(Some(reader.as_raw_fd()), None));
    }
}
