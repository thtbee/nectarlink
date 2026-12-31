// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS single instance: `flock` on `<data_dir>/instance.lock` says who runs,
//! and a Unix domain socket wakes it.

use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::fd::AsRawFd,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

#[derive(Debug)]
pub struct PrimaryInstance {
    listener: Mutex<Option<UnixListener>>,
    sock_path: PathBuf,
    /// Held for the app's life; macOS lets go of it however the app ends.
    _lock: File,
}

#[derive(Debug)]
pub enum Instance {
    Primary(PrimaryInstance),
    Secondary,
}

#[allow(unsafe_code)]
fn socket_path(data_dir: &Path) -> PathBuf {
    let direct = data_dir.join("nectarlink.sock");
    // Darwin's sun_path holds 104 bytes including the trailing NUL.
    if direct.as_os_str().as_bytes().len() < 104 {
        return direct;
    }
    // SAFETY: geteuid has no preconditions.
    let uid = unsafe { libc::geteuid() };
    let hash = blake3::hash(data_dir.as_os_str().as_bytes()).to_hex();
    let dir = Path::new("/tmp").join(format!("nectarlink-{uid}-{}", &hash[..24]));
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&dir);
    if std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir() && m.uid() == uid && m.mode() & 0o077 == 0) {
        return dir.join("nectarlink.sock");
    }
    direct
}

/// The lock file, locked, or `None` when another instance has it.
#[allow(unsafe_code)]
fn lock(data_dir: &Path) -> io::Result<Option<File>> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(data_dir.join("instance.lock"))?;
    // SAFETY: an open file descriptor that `file` owns.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(Some(file));
    }
    match io::Error::last_os_error() {
        e if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
        e => Err(e),
    }
}

pub fn acquire(data_dir: &Path) -> Result<Instance, String> {
    let _ = std::fs::create_dir_all(data_dir);
    let Some(lock) = lock(data_dir).map_err(|e| format!("can't lock instance.lock: {e}"))? else {
        return Ok(Instance::Secondary);
    };
    let sock_path = socket_path(data_dir);
    let primary = |listener, sock_path| {
        Ok(Instance::Primary(PrimaryInstance {
            listener: Mutex::new(Some(listener)),
            sock_path,
            _lock: lock,
        }))
    };

    match UnixListener::bind(&sock_path) {
        Ok(listener) => primary(listener, sock_path),
        Err(_) => {
            // A version from before the lock file may be running.
            if UnixStream::connect(&sock_path).is_ok() {
                return Ok(Instance::Secondary);
            }
            // Stale socket from previous crash or exit
            let _ = std::fs::remove_file(&sock_path);
            match UnixListener::bind(&sock_path) {
                Ok(listener) => primary(listener, sock_path),
                Err(e) => Err(format!("can't bind single-instance socket: {e}")),
            }
        }
    }
}

pub fn wake(data_dir: &Path) {
    let sock_path = socket_path(data_dir);
    if let Ok(mut stream) = UnixStream::connect(&sock_path) {
        let _ = stream.write_all(b"wake\n");
    }
}

fn received_wake(mut stream: UnixStream) -> bool {
    // acquire() connects and closes without writing, before queueing a request.
    let mut message = [0; 5];
    stream.set_read_timeout(Some(Duration::from_millis(500))).is_ok()
        && stream.read_exact(&mut message).is_ok()
        && &message == b"wake\n"
}

impl PrimaryInstance {
    pub fn watch(&'static self, on_activate: impl Fn() + Send + 'static) {
        let listener = match self.listener.lock() {
            Ok(mut guard) => guard.take(),
            Err(_) => None,
        };
        let Some(listener) = listener else {
            return;
        };

        std::thread::Builder::new()
            .name("single-instance".into())
            .spawn(move || {
                for incoming in listener.incoming() {
                    let Ok(stream) = incoming else {
                        // Out of sockets or the like: don't spin while it lasts.
                        std::thread::sleep(Duration::from_millis(100));
                        continue;
                    };
                    if received_wake(stream) {
                        on_activate();
                    }
                }
            })
            .ok();
    }
}

impl Drop for PrimaryInstance {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.sock_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_at_the_same_moment_after_a_crash_give_one_primary() {
        let dir = tempfile::tempdir().unwrap();
        // The socket a crash leaves behind: nobody listens on it.
        drop(UnixListener::bind(socket_path(dir.path())).unwrap());
        let go = std::sync::Barrier::new(4);
        let started: Vec<Instance> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        go.wait();
                        acquire(dir.path()).unwrap()
                    })
                })
                .collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        assert_eq!(started.iter().filter(|i| matches!(i, Instance::Primary(_))).count(), 1);
        drop(started);
        assert!(matches!(acquire(dir.path()), Ok(Instance::Primary(_))), "free again once it's gone");
    }

    #[test]
    fn only_the_wake_after_queueing_activates() {
        let (probe, reader) = UnixStream::pair().unwrap();
        drop(probe);
        assert!(!received_wake(reader));
        let (mut sender, reader) = UnixStream::pair().unwrap();
        sender.write_all(b"wake\n").unwrap();
        assert!(received_wake(reader));
        let (_silent, reader) = UnixStream::pair().unwrap();
        assert!(!received_wake(reader));
    }
}
