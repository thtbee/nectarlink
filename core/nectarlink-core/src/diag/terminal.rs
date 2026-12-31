// SPDX-License-Identifier: MPL-2.0
//! Outliving the terminal the app was started from (#1652).
//!
//! `println!` and `eprintln!` panic when their text can't be written, and
//! once the terminal is closed nothing can. Not every such line is ours: a
//! library that lists the network's interfaces prints one whenever an
//! interface goes away while it looks. So the terminal is watched, and when
//! it's gone standard output and standard error go to `/dev/null` instead.
//! Until then everything reaches whoever is reading.

/// Watches standard output and standard error for the life of the process.
/// For a process that goes on when its terminal closes: call it once, as it
/// starts. Does nothing where neither can go away (a file, `/dev/null`).
#[cfg(all(unix, not(target_os = "android")))]
pub fn outlive() {
    watch(&[libc::STDOUT_FILENO, libc::STDERR_FILENO]);
}

/// Windows has no terminal to lose: the app has none, and a console closed
/// under a program ends the program. A phone has none at all.
#[cfg(any(not(unix), target_os = "android"))]
pub fn outlive() {}

/// Keeps the process running when its terminal closes: the terminal sends everything
/// started in it a hangup (`SIGHUP`), which ends a process that does nothing about it. The
/// handler does nothing. Ignoring the signal instead would be passed on to the programs
/// this one starts, which are to end with their terminal as always.
#[cfg(all(unix, not(target_os = "android")))]
#[allow(unsafe_code)]
pub fn ignore_hangup() {
    extern "C" fn on_hangup(_: libc::c_int) {}
    // SAFETY: the struct is zeroed, then the handler (which does nothing), the flags and
    // an empty mask are set.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_hangup as extern "C" fn(libc::c_int) as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(libc::SIGHUP, &action, std::ptr::null_mut());
    }
}

/// See [`outlive`]: nothing sends a hangup here.
#[cfg(any(not(unix), target_os = "android"))]
pub fn ignore_hangup() {}

/// How often the Mac looks: its `poll` can't wait for nothing but a hangup.
#[cfg(target_vendor = "apple")]
const LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

#[cfg(all(unix, not(target_os = "android")))]
fn watch(fds: &[libc::c_int]) {
    let mut watched: Vec<libc::pollfd> = fds
        .iter()
        .filter(|&&fd| can_go_away(fd))
        .map(|&fd| libc::pollfd { fd, events: EVENTS, revents: 0 })
        .collect();
    if watched.is_empty() {
        return;
    }
    // Without the thread the app runs as it did before there was one.
    let _ = std::thread::Builder::new().name("terminal-watch".into()).spawn(move || {
        while !watched.is_empty() {
            if !wait(&mut watched) {
                return;
            }
            watched.retain(|out| out.revents & GONE == 0 || !to_dev_null(out.fd));
        }
    });
}

/// What to ask `poll` for. Linux reports a hangup unasked, so it can wait for
/// that alone; the Mac reports one only beside something asked for.
#[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
const EVENTS: libc::c_short = 0;
#[cfg(target_vendor = "apple")]
const EVENTS: libc::c_short = libc::POLLOUT;

/// The terminal was closed (`POLLHUP`), or a pipe's reader ended (`POLLERR`).
#[cfg(all(unix, not(target_os = "android")))]
const GONE: libc::c_short = libc::POLLHUP | libc::POLLERR;

/// Whether what `fd` writes to can end before this process: a terminal, a
/// pipe or a socket.
#[cfg(all(unix, not(target_os = "android")))]
#[allow(unsafe_code)]
fn can_go_away(fd: libc::c_int) -> bool {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::zeroed();
    // SAFETY: fstat fills the struct it's given, or fails and leaves zeros;
    // both calls take any number as a descriptor.
    let (mode, tty) = unsafe {
        if libc::fstat(fd, stat.as_mut_ptr()) != 0 {
            return false;
        }
        (stat.assume_init().st_mode, libc::isatty(fd) == 1)
    };
    tty || matches!(mode & libc::S_IFMT, libc::S_IFIFO | libc::S_IFSOCK)
}

/// Waits until something may have gone. False when `poll` can't be used.
#[cfg(all(unix, not(target_os = "android")))]
#[allow(unsafe_code)]
fn wait(watched: &mut [libc::pollfd]) -> bool {
    #[cfg(target_vendor = "apple")]
    let timeout = {
        std::thread::sleep(LOOK_EVERY);
        0
    };
    #[cfg(not(target_vendor = "apple"))]
    let timeout = -1;
    loop {
        // SAFETY: the slice is valid for its own length throughout the call.
        let ready = unsafe { libc::poll(watched.as_mut_ptr(), watched.len() as libc::nfds_t, timeout) };
        if ready >= 0 {
            return true;
        }
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return false;
        }
    }
}

/// Points `fd` at `/dev/null`, in one step for the threads writing to it.
#[cfg(all(unix, not(target_os = "android")))]
#[allow(unsafe_code)]
fn to_dev_null(fd: libc::c_int) -> bool {
    use std::os::fd::AsRawFd;
    let null = std::fs::OpenOptions::new().write(true).open("/dev/null");
    // SAFETY: dup2 closes and replaces `fd`, one of the process's standard
    // descriptors, which nothing owns; `null` is open.
    let done = null.is_ok_and(|null| unsafe { libc::dup2(null.as_raw_fd(), fd) >= 0 });
    if !done {
        // Out of descriptors, say. Tried again in a moment, not at once.
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    done
}

#[cfg(all(test, unix, not(target_os = "android")))]
#[allow(unsafe_code)]
mod tests {
    use std::{
        fs::File,
        io::{Read, Write},
        os::fd::{AsRawFd, FromRawFd},
        time::{Duration, Instant},
    };

    use super::*;

    /// A terminal: what its window reads from, and what a program writes to.
    fn terminal() -> (File, File) {
        let (mut window, mut program) = (-1, -1);
        // SAFETY: openpty fills two descriptors on success, owned by the files made here.
        unsafe {
            let made = libc::openpty(
                &mut window,
                &mut program,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            assert_eq!(made, 0, "openpty: {}", std::io::Error::last_os_error());
            // A program another test starts meanwhile must not keep the window open.
            libc::fcntl(window, libc::F_SETFD, libc::FD_CLOEXEC);
            (File::from_raw_fd(window), File::from_raw_fd(program))
        }
    }

    fn writes_again(mut out: &File) -> bool {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if out.write_all(b"after\n").is_ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn a_closed_terminal_no_longer_fails_a_write() {
        let (mut window, program) = terminal();
        watch(&[program.as_raw_fd()]);
        (&program).write_all(b"hello").unwrap();
        let mut read = [0; 5];
        window.read_exact(&mut read).unwrap();
        assert_eq!(&read, b"hello", "an open terminal still gets everything");

        drop(window);
        assert!(writes_again(&program), "still failing after the terminal closed");
        for _ in 0..50 {
            (&program).write_all(b"more\n").unwrap();
        }
    }

    #[test]
    fn a_pipe_nobody_reads_no_longer_fails_a_write() {
        let (reader, writer) = std::io::pipe().unwrap();
        let writer = File::from(std::os::fd::OwnedFd::from(writer));
        watch(&[writer.as_raw_fd()]);
        drop(reader);
        assert!(writes_again(&writer), "still failing after the reader ended");
    }

    #[test]
    fn a_hangup_doesnt_end_the_process_or_reach_what_it_starts() {
        ignore_hangup();
        // SAFETY: sends this process a signal whose handler was just set.
        assert_eq!(unsafe { libc::raise(libc::SIGHUP) }, 0);
        let ended = std::process::Command::new("sh").args(["-c", "kill -HUP $$; exit 0"]).status().unwrap();
        assert_eq!(std::os::unix::process::ExitStatusExt::signal(&ended), Some(libc::SIGHUP));
    }

    #[test]
    fn a_file_is_left_alone() {
        let file = tempfile::tempfile().unwrap();
        assert!(!can_go_away(file.as_raw_fd()));
        let null = std::fs::OpenOptions::new().write(true).open("/dev/null").unwrap();
        assert!(!can_go_away(null.as_raw_fd()));
        let (_window, program) = terminal();
        assert!(can_go_away(program.as_raw_fd()));
    }
}
