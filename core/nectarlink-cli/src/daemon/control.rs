// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The daemon's control channel: how `nectarlink status`, `send` and the
//! rest reach a running daemon instead of starting a second node.
//!
//! Only the daemon's own user gets in, and nothing listens on the network:
//! - Unix: a socket in `<data dir>/run/`, a folder only that user can open
//!   (0700); each caller's user is checked again when it connects.
//! - Windows: a named pipe only that user can open, local callers only,
//!   under a random name kept in `<data dir>/control.pipe` (the data folder
//!   is the user's own), so nobody else can take the name first. A caller
//!   checks the pipe's server runs as its own user (or SYSTEM) before it
//!   sends anything.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use tokio::io::{AsyncRead, AsyncWrite};

/// A connection to or from the daemon.
pub(crate) trait Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + 'static> Stream for T {}

#[cfg(unix)]
fn socket_path(data_dir: &Path) -> PathBuf {
    data_dir.join("run").join("control.sock")
}

#[cfg(windows)]
fn pipe_file(data_dir: &Path) -> PathBuf {
    data_dir.join("control.pipe")
}

/// Where the daemon takes connections. Its socket or pipe name file goes
/// when it's dropped.
#[derive(Debug)]
pub(crate) struct Listener {
    #[cfg(unix)]
    listener: tokio::net::UnixListener,
    /// The daemon's user: the socket's owner.
    #[cfg(unix)]
    uid: u32,
    #[cfg(windows)]
    name: String,
    #[cfg(windows)]
    next: tokio::net::windows::named_pipe::NamedPipeServer,
    /// Removed on drop: the socket, or the file naming the pipe.
    marker: PathBuf,
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.marker);
    }
}

#[cfg(unix)]
impl Listener {
    /// Listens in `data_dir`. Call with the daemon's lock held: anything
    /// already there is left over from one that stopped.
    pub(crate) fn bind(data_dir: &Path) -> Result<Listener> {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

        let path = socket_path(data_dir);
        let run = path.parent().context("no folder for the control socket")?;
        match std::fs::DirBuilder::new().mode(0o700).create(run) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e).with_context(|| format!("can't create {}", run.display())),
        }
        let folder =
            std::fs::symlink_metadata(run).with_context(|| format!("can't read {}", run.display()))?;
        if !folder.is_dir() {
            anyhow::bail!("{} isn't a folder", run.display());
        }
        std::fs::set_permissions(run, std::fs::Permissions::from_mode(0o700))
            .with_context(|| format!("can't make {} private", run.display()))?;
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).with_context(|| format!("can't remove the old {}", path.display())),
        }
        let listener = tokio::net::UnixListener::bind(&path)
            .with_context(|| format!("can't listen on {}", path.display()))?;
        let socket = std::fs::metadata(&path).with_context(|| format!("can't read {}", path.display()))?;
        let marker = path.clone();
        let uid = socket.uid();
        if folder.uid() != uid {
            let _ = std::fs::remove_file(&path);
            anyhow::bail!("{} belongs to another user", run.display());
        }
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        Ok(Listener { listener, uid, marker })
    }

    /// The next caller from this user (or root); anyone else is turned away.
    pub(crate) async fn accept(&mut self) -> Result<Box<dyn Stream>> {
        loop {
            let (stream, _) = self.listener.accept().await.context("control socket failed")?;
            match stream.peer_cred() {
                Ok(cred) if cred.uid() == self.uid || cred.uid() == 0 => return Ok(Box::new(stream)),
                Ok(cred) => {
                    tracing::warn!(uid = cred.uid(), "refused a control connection from another user")
                }
                Err(e) => tracing::warn!(error = %e, "can't tell who opened a control connection"),
            }
        }
    }
}

/// A connection to the daemon using `data_dir`, or `None` when none runs.
#[cfg(unix)]
pub(crate) async fn connect(data_dir: &Path) -> Option<Box<dyn Stream>> {
    let stream = tokio::net::UnixStream::connect(socket_path(data_dir)).await.ok()?;
    Some(Box::new(stream))
}

#[cfg(windows)]
impl Listener {
    /// Only the pipe's owner (the user running the daemon, or the
    /// Administrators group when it runs elevated) and SYSTEM.
    const SDDL: &'static str = "D:P(A;;GA;;;OW)(A;;GA;;;SY)";

    /// Listens under a new random name, written to `<data_dir>/control.pipe`.
    pub(crate) fn bind(data_dir: &Path) -> Result<Listener> {
        let name = format!(r"\\.\pipe\nectarlink-node-{}", random_hex());
        let next = Self::create(&name, true).context("can't open the control pipe")?;
        let marker = pipe_file(data_dir);
        std::fs::write(&marker, &name).with_context(|| format!("can't write {}", marker.display()))?;
        Ok(Listener { name, next, marker })
    }

    #[allow(unsafe_code)]
    fn create(name: &str, first: bool) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
        use windows::{
            Win32::{
                Foundation::{HLOCAL, LocalFree},
                Security::{
                    Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
                    PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
                },
            },
            core::HSTRING,
        };

        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `descriptor` is freed with LocalFree below.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(Self::SDDL),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(|e| std::io::Error::other(e.message()))?;
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let mut options = tokio::net::windows::named_pipe::ServerOptions::new();
        options.first_pipe_instance(first).reject_remote_clients(true);
        // SAFETY: `attributes` is a valid SECURITY_ATTRIBUTES whose descriptor
        // stays alive until LocalFree, after the pipe is made.
        let created = unsafe {
            options
                .create_with_security_attributes_raw(name, (&raw mut attributes).cast::<std::ffi::c_void>())
        };
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
        created
    }

    /// The next caller. The pipe lets in only this user, so there's nothing
    /// more to check.
    pub(crate) async fn accept(&mut self) -> Result<Box<dyn Stream>> {
        self.next.connect().await.context("control pipe failed")?;
        let next = Self::create(&self.name, false).context("can't open the control pipe")?;
        let connected = std::mem::replace(&mut self.next, next);
        Ok(Box::new(connected))
    }
}

/// A connection to the daemon using `data_dir`, or `None` when none runs.
#[cfg(windows)]
pub(crate) async fn connect(data_dir: &Path) -> Option<Box<dyn Stream>> {
    const ERROR_PIPE_BUSY: i32 = 231;
    let name = std::fs::read_to_string(pipe_file(data_dir)).ok()?;
    let name = name.trim();
    if !name.starts_with(r"\\.\pipe\nectarlink-node-") {
        return None;
    }
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match tokio::net::windows::named_pipe::ClientOptions::new().open(name) {
            Ok(client) => {
                if !win::server_is_trusted(&client) {
                    tracing::warn!("the control pipe isn't served by this user's daemon; not using it");
                    return None;
                }
                return Some(Box::new(client));
            }
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            Err(_) => return None,
        }
    }
}

/// Who serves a control pipe a caller opened.
#[cfg(windows)]
#[allow(unsafe_code)]
mod win {
    use std::os::windows::io::AsRawHandle;

    use windows::{
        Win32::{
            Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree},
            Security::{
                Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER,
                TokenUser,
            },
            System::{
                Pipes::GetNamedPipeServerProcessId,
                Threading::{
                    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
                },
            },
        },
        core::PWSTR,
    };

    /// The SYSTEM account, which a daemon run as a service uses.
    const SYSTEM: &str = "S-1-5-18";

    /// Closes the handle when dropped.
    struct Owned(HANDLE);

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: a handle this module opened and nothing else closes.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// Whether the process serving `pipe` runs as this caller's user or as
    /// SYSTEM. Anything that can't be checked counts as not.
    pub(super) fn server_is_trusted(pipe: &tokio::net::windows::named_pipe::NamedPipeClient) -> bool {
        let handle = HANDLE(pipe.as_raw_handle());
        let mut pid = 0u32;
        // SAFETY: `handle` is the connected client end of the pipe, alive while `pipe` is.
        if unsafe { GetNamedPipeServerProcessId(handle, &mut pid) }.is_err() {
            return false;
        }
        let (Some(server), Some(me)) = (process_user(pid), current_user()) else {
            return false;
        };
        server == me || server == SYSTEM
    }

    /// The account a process runs as, as a SID string.
    fn process_user(pid: u32) -> Option<String> {
        // SAFETY: a query-only open, closed by `Owned`.
        let process = Owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
        let mut token = HANDLE::default();
        // SAFETY: `process.0` is valid; `token` is closed by `Owned`.
        unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &mut token) }.ok()?;
        token_user(&Owned(token))
    }

    /// The account this process runs as, as a SID string.
    fn current_user() -> Option<String> {
        let mut token = HANDLE::default();
        // SAFETY: the current process's pseudo-handle; `token` is closed by `Owned`.
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.ok()?;
        token_user(&Owned(token))
    }

    fn token_user(token: &Owned) -> Option<String> {
        let mut buf = [0u64; 64];
        let mut len = 0u32;
        // SAFETY: `buf` is aligned and large enough for a TOKEN_USER and its SID.
        unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                Some(buf.as_mut_ptr().cast()),
                std::mem::size_of_val(&buf) as u32,
                &mut len,
            )
        }
        .ok()?;
        // SAFETY: Windows wrote a TOKEN_USER at the start of `buf`.
        let user = unsafe { &*buf.as_ptr().cast::<TOKEN_USER>() };
        let mut text = PWSTR::null();
        // SAFETY: the SID lives inside `buf`; `text` is freed below.
        unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) }.ok()?;
        // SAFETY: a NUL-terminated UTF-16 string from Windows.
        let sid = unsafe { text.to_string() }.ok();
        // SAFETY: allocated with LocalAlloc by ConvertSidToStringSidW.
        unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
        sid
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn this_process_has_a_user() {
            let me = super::current_user().expect("a user");
            assert!(me.starts_with("S-1-"), "{me}");
        }
    }
}

/// 128 random bits as hex, for the pipe's name. The standard library seeds
/// its hash keys from the system's random source.
#[cfg(windows)]
fn random_hex() -> String {
    use std::hash::{BuildHasher, Hasher};
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    (0..2u8)
        .map(|i| {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u8(i);
            hasher.write_u128(nanos);
            hasher.write_u32(std::process::id());
            format!("{:016x}", hasher.finish())
        })
        .collect()
}

#[cfg(not(any(unix, windows)))]
impl Listener {
    pub(crate) fn bind(_data_dir: &Path) -> Result<Listener> {
        anyhow::bail!("the daemon runs on Linux, macOS and Windows")
    }

    pub(crate) async fn accept(&mut self) -> Result<Box<dyn Stream>> {
        anyhow::bail!("the daemon runs on Linux, macOS and Windows")
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) async fn connect(_data_dir: &Path) -> Option<Box<dyn Stream>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn the_daemons_user_gets_through_and_the_channel_goes_with_it() {
        let dir = tempfile::tempdir().unwrap();
        assert!(connect(dir.path()).await.is_none(), "nothing listens yet");

        let mut listener = Listener::bind(dir.path()).unwrap();
        let server = tokio::spawn(async move {
            let mut stream = listener.accept().await.unwrap();
            let mut buf = [0u8; 4];
            stream.read_exact(&mut buf).await.unwrap();
            stream.write_all(b"pong").await.unwrap();
            stream.flush().await.unwrap();
            listener
        });
        let mut client = connect(dir.path()).await.expect("the daemon answers");
        client.write_all(b"ping").await.unwrap();
        let mut buf = [0u8; 4];
        client.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"pong");
        drop(client);

        let listener = server.await.unwrap();
        drop(listener);
        assert!(connect(dir.path()).await.is_none(), "gone with the daemon");
    }

    #[cfg(unix)]
    #[test]
    fn the_socket_folder_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let run = dir.path().join("run");
        std::fs::create_dir(&run).unwrap();
        std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let listener = runtime.block_on(async { Listener::bind(dir.path()) }).unwrap();
        assert_eq!(std::fs::metadata(&run).unwrap().permissions().mode() & 0o777, 0o700);
        drop(listener);
        assert!(!socket_path(dir.path()).exists());
    }
}
