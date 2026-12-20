// SPDX-License-Identifier: GPL-3.0-or-later
//! macOS single-instance lock and IPC using Unix domain sockets.

use std::{
    io::{Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt},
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

pub fn acquire(data_dir: &Path) -> Result<Instance, String> {
    let _ = std::fs::create_dir_all(data_dir);
    let sock_path = socket_path(data_dir);

    match UnixListener::bind(&sock_path) {
        Ok(listener) => {
            Ok(Instance::Primary(PrimaryInstance { listener: Mutex::new(Some(listener)), sock_path }))
        }
        Err(_) => {
            // Check if another instance is actively responding
            if UnixStream::connect(&sock_path).is_ok() {
                return Ok(Instance::Secondary);
            }
            // Stale socket from previous crash or exit
            let _ = std::fs::remove_file(&sock_path);
            match UnixListener::bind(&sock_path) {
                Ok(listener) => {
                    Ok(Instance::Primary(PrimaryInstance { listener: Mutex::new(Some(listener)), sock_path }))
                }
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
                for s in listener.incoming().flatten() {
                    if received_wake(s) {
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
