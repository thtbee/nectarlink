// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Local transport for the dedicated Linux screen-lock PAM module.

#![allow(unsafe_code)]

use std::{
    ffi::CStr,
    fs::{self, OpenOptions},
    future::Future,
    io,
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, Error, Node, linux_unlock::Refusal, unlock::FromPhoneRefusal};
use nectarlink_protocol::LinuxUnlockChallenge;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    sync::{Semaphore, mpsc},
    time::timeout,
};

const SOCKET: &str = "nectarlink-phone-unlock.sock";
const PAM_CONFIG: &str = "/etc/pam.d/nectarlink-phone-lock";
/// Where the administrator's enrollment tool keeps each account's phone.
const ENROLLMENTS: &str = "/etc/nectarlink/phone-unlock";
const MAX_REQUEST: usize = 2048;
const MAX_RESPONSE: usize = 16 * 1024;
const MAX_CLIENTS: usize = 8;
/// Far more than the taps of one lock.
const MAX_LINES: u64 = 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(2);
const IPC_VERSION: u8 = 2;
/// How long a lock screen gets to begin the attempt it was told to start.
const STARTING: Duration = Duration::from_secs(5);
/// How long `--linux-unlock-wait` waits before it looks for NectarLink again.
const LOOK_AGAIN: Duration = Duration::from_secs(2);
static AVAILABLE: AtomicBool = AtomicBool::new(false);
static RELAY: OnceLock<Arc<Relay>> = OnceLock::new();

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Sign {
        challenge: LinuxUnlockChallenge,
        /// The lock screen also waits for a phone that's asleep to be opened,
        /// for as long as its attempt lasts.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        wait_asleep: bool,
    },
    Devices {},
    Enroll {
        phone: DeviceId,
    },
    /// The screen is locked, and `phone` may start an attempt from its side. The
    /// line stays open until the screen is unlocked. Each answer is one line of
    /// JSON: `waiting`, then `start` for each tap, and `replaced` if a newer lock
    /// screen took over.
    Wait {
        phone: DeviceId,
    },
}

#[derive(Deserialize, Serialize)]
struct Message {
    version: u8,
    #[serde(flatten)]
    request: Request,
}

fn parse_request(bytes: &[u8]) -> io::Result<Request> {
    let message: Message = serde_json::from_slice(bytes)?;
    if message.version != IPC_VERSION {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "unsupported phone unlock socket version"));
    }
    Ok(message.request)
}

pub fn available() -> bool {
    AVAILABLE.load(Ordering::Acquire)
}

/// Whether a lock screen waits for the phone to start an unlock.
pub fn lock_screen_waits() -> bool {
    RELAY.get().is_some_and(|relay| relay.waits())
}

/// `phone` asks to start an unlock: tells the lock screen that waits for it to begin
/// an attempt. That attempt has its own challenge and the phone's biometric; this
/// unlocks nothing.
pub fn start_from_phone(phone: DeviceId) -> Result<(), FromPhoneRefusal> {
    if !available() {
        return Err(FromPhoneRefusal::NotReady);
    }
    RELAY.get().ok_or(FromPhoneRefusal::NotReady)?.tapped(phone, Instant::now())
}

/// A locked screen's line to this relay.
struct Line {
    id: u64,
    phone: DeviceId,
    start: mpsc::Sender<()>,
    /// When it was last told to start an attempt that didn't end yet.
    started: Option<Instant>,
}

/// What the socket's clients share.
struct Relay {
    signing: Semaphore,
    enrolling: Semaphore,
    /// The lock screen that waits for its phone. At most one: the newest.
    line: Mutex<Option<Line>>,
    /// Called when a lock screen begins to wait or stops.
    changed: fn(),
}

impl Relay {
    fn new(changed: fn()) -> Self {
        Self { signing: Semaphore::new(1), enrolling: Semaphore::new(1), line: Mutex::new(None), changed }
    }

    fn line(&self) -> std::sync::MutexGuard<'_, Option<Line>> {
        self.line.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn waits(&self) -> bool {
        self.line().is_some()
    }

    fn tapped(&self, phone: DeviceId, now: Instant) -> Result<(), FromPhoneRefusal> {
        let mut line = self.line();
        let line = line.as_mut().ok_or(FromPhoneRefusal::NotLocked)?;
        if line.phone != phone {
            return Err(FromPhoneRefusal::NotEnrolled);
        }
        let starting = line.started.is_some_and(|at| now.saturating_duration_since(at) < STARTING);
        if starting || self.signing.available_permits() == 0 {
            return Err(FromPhoneRefusal::Busy);
        }
        line.start.try_send(()).map_err(|_| FromPhoneRefusal::NotReady)?;
        line.started = Some(now);
        Ok(())
    }

    /// An attempt ended: the phone may start the next one.
    fn attempt_over(&self) {
        if let Some(line) = self.line().as_mut() {
            line.started = None;
        }
    }

    /// Holds a lock screen's line until it closes it. A newer one takes its place.
    async fn hold(&self, stream: &mut UnixStream, phone: DeviceId) -> io::Result<()> {
        let (start, mut taps) = mpsc::channel(1);
        let id = rand::random();
        *self.line() = Some(Line { id, phone, start, started: None });
        let _held = Held { relay: self, id };
        (self.changed)();
        write_event(stream, "waiting").await?;
        loop {
            tokio::select! {
                biased;
                extra = stream.read_u8() => return match extra {
                    Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(()),
                    Err(e) => Err(e),
                    Ok(_) => Err(io::Error::new(io::ErrorKind::InvalidData, "expected one phone unlock request")),
                },
                tap = taps.recv() => match tap {
                    Some(()) => write_event(stream, "start").await?,
                    None => {
                        write_event(stream, "replaced").await?;
                        return stream.shutdown().await;
                    }
                },
            }
        }
    }
}

/// A line that's held. Gone with its lock screen, however that ends.
struct Held<'a> {
    relay: &'a Relay,
    id: u64,
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let mut line = self.relay.line();
        if line.as_ref().is_some_and(|line| line.id == self.id) {
            *line = None;
            drop(line);
            (self.relay.changed)();
        }
    }
}

async fn write_event(stream: &mut UnixStream, event: &str) -> io::Result<()> {
    let mut line = serde_json::to_vec(&json!({ "version": IPC_VERSION, "event": event }))?;
    line.push(b'\n');
    timeout(READ_TIMEOUT, stream.write_all(&line)).await?
}

pub fn configured() -> bool {
    fs::symlink_metadata(PAM_CONFIG)
        .is_ok_and(|meta| meta.is_file() && meta.uid() == 0 && meta.mode() & 0o022 == 0)
}

fn uid() -> u32 {
    // SAFETY: no arguments and no failure conditions.
    unsafe { libc::geteuid() }
}

fn socket_path() -> io::Result<PathBuf> {
    let directory = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR must name a private runtime directory"))?;
    let meta = fs::symlink_metadata(&directory)?;
    if !meta.is_dir() || meta.uid() != uid() || meta.mode() & 0o7777 != 0o700 || uid() == 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "invalid runtime directory"));
    }
    Ok(directory.join(SOCKET))
}

async fn read_frame(mut reader: impl AsyncRead + Unpin, limit: usize, wait: Duration) -> io::Result<Vec<u8>> {
    timeout(wait, async {
        let len = reader.read_u32().await? as usize;
        if len == 0 || len > limit {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid phone unlock frame length"));
        }
        let mut bytes = vec![0; len];
        reader.read_exact(&mut bytes).await?;
        Ok(bytes)
    })
    .await?
}

async fn write_request(stream: &mut UnixStream, request: Request) -> io::Result<()> {
    let body = serde_json::to_vec(&Message { version: IPC_VERSION, request })?;
    timeout(READ_TIMEOUT, async {
        stream.write_u32(u32::try_from(body.len()).map_err(io::Error::other)?).await?;
        stream.write_all(&body).await
    })
    .await?
}

async fn read_reply(reader: impl AsyncRead + Unpin, limit: usize, wait: Duration) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    timeout(wait, reader.take(limit as u64 + 1).read_to_end(&mut bytes)).await??;
    if bytes.is_empty() || bytes.len() > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid phone unlock frame length"));
    }
    Ok(bytes)
}

fn bind_private(path: &Path) -> io::Result<std::os::unix::net::UnixListener> {
    let directory = path.parent().ok_or_else(|| io::Error::other("phone unlock socket needs a parent"))?;
    // The caller has verified the runtime directory is private. Publish only after chmod.
    let staged_socket = directory.join(format!(".nl-{:016x}", rand::random::<u64>()));
    let listener = std::os::unix::net::UnixListener::bind(&staged_socket)?;
    let publish = (|| {
        fs::set_permissions(&staged_socket, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        fs::rename(&staged_socket, path)
    })();
    if publish.is_err() {
        let _ = fs::remove_file(staged_socket);
    }
    publish?;
    Ok(listener)
}

pub fn start() -> io::Result<()> {
    let path = socket_path()?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path.with_extension("lock"))?;
    let lock_meta = lock.metadata()?;
    if !lock_meta.is_file() || lock_meta.uid() != uid() || lock_meta.mode() & 0o7777 != 0o600 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "invalid phone unlock socket lock"));
    }
    // SAFETY: the fd stays open until the listener task exits.
    if unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&lock), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::last_os_error());
    }
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_socket() && meta.uid() == uid() => (),
        Ok(_) => return Err(io::Error::new(io::ErrorKind::PermissionDenied, "invalid phone unlock socket")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let listener = bind_private(&path)?;
    let listener = {
        let _enter = crate::core_host::host().runtime.enter();
        UnixListener::from_std(listener)?
    };
    let relay = RELAY.get_or_init(|| Arc::new(Relay::new(crate::core_host::refresh_capabilities))).clone();
    AVAILABLE.store(true, Ordering::Release);
    crate::core_host::spawn(async move {
        let _lock = lock;
        let clients = Arc::new(Semaphore::new(MAX_CLIENTS));
        loop {
            let (stream, _) = match listener.accept().await {
                Ok(accepted) => accepted,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted
                    ) =>
                {
                    continue;
                }
                Err(error)
                    if matches!(
                        error.raw_os_error(),
                        Some(libc::EMFILE | libc::ENFILE | libc::ENOMEM | libc::ENOBUFS)
                    ) =>
                {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    continue;
                }
                Err(error) => {
                    tracing::warn!(%error, "phone unlock listener stopped");
                    break;
                }
            };
            if !stream.peer_cred().is_ok_and(|cred| cred.uid() == uid()) {
                continue;
            }
            let Ok(client) = clients.clone().try_acquire_owned() else { continue };
            let relay = relay.clone();
            tokio::spawn(async move {
                let _client = client;
                let _ = serve(stream, &relay, |request| async move {
                    let node = crate::core_host::node().ok_or("NectarLink is still starting")?;
                    process(&node, request).await
                })
                .await;
            });
        }
        AVAILABLE.store(false, Ordering::Release);
    });
    Ok(())
}

async fn serve<F: Future<Output = Result<Value, String>>>(
    mut stream: UnixStream,
    relay: &Relay,
    run: impl FnOnce(Request) -> F,
) -> io::Result<()> {
    let bytes = read_frame(&mut stream, MAX_REQUEST, READ_TIMEOUT).await?;
    let request = parse_request(&bytes)?;
    let (permit, signs) = match &request {
        Request::Wait { phone } => return relay.hold(&mut stream, *phone).await,
        Request::Devices {} => (None, false),
        Request::Sign { .. } => (Some(relay.signing.try_acquire()), true),
        Request::Enroll { .. } => (Some(relay.enrolling.try_acquire()), false),
    };
    // Also when the lock screen gives up in the middle.
    let _over = (signs && matches!(permit, Some(Ok(_)))).then(|| AttemptOver(relay));
    let mut reply = if matches!(permit, Some(Err(_))) {
        json!({ "error": "Another phone unlock request of this type is in progress" })
    } else {
        // A version 2 client keeps its write side open until it receives the reply.
        tokio::select! {
            biased;
            extra = stream.read_u8() => {
                extra?;
                return Err(io::Error::new(io::ErrorKind::InvalidData, "expected one phone unlock request"));
            }
            reply = run(request) => reply.unwrap_or_else(|error| json!({ "error": error })),
        }
    };
    drop(permit);
    reply["version"] = json!(IPC_VERSION);
    let response = serde_json::to_vec(&reply)?;
    timeout(READ_TIMEOUT, stream.write_all(&response)).await??;
    stream.shutdown().await
}

struct AttemptOver<'a>(&'a Relay);

impl Drop for AttemptOver<'_> {
    fn drop(&mut self) {
        self.0.attempt_over();
    }
}

async fn process(node: &Node, request: Request) -> Result<Value, String> {
    match request {
        Request::Sign { challenge, wait_asleep } => {
            if challenge.uid != uid() || challenge.pc != node.device_id() {
                return Err("The request belongs to a different Linux account or PC".into());
            }
            let signing = async {
                if wait_asleep {
                    node.linux_unlock_sign_when_awake(challenge).await
                } else {
                    node.linux_unlock_sign(challenge).await
                }
            };
            let signature = timeout(Duration::from_secs(30), signing)
                .await
                .map_err(|_| "The unlock request expired".to_owned())?
                .map_err(|e| e.to_string())?;
            Ok(json!({ "signature": signature }))
        }
        Request::Devices {} => {
            let phones: Vec<_> = node
                .paired_devices()
                .map_err(|e| e.to_string())?
                .into_iter()
                .filter(|device| {
                    use nectarlink_core::DeviceKind::{Phone, Tablet};
                    matches!(device.info.kind, Phone | Tablet)
                })
                .map(|device| json!({ "id": device.id.to_string(), "name": device.info.name }))
                .collect();
            Ok(json!({ "devices": phones }))
        }
        Request::Enroll { phone } => {
            let uid = uid();
            let name = account_name(uid).map_err(|e| e.to_string())?;
            let public_key = timeout(Duration::from_secs(120), node.linux_unlock_enroll(phone, uid, &name))
                .await
                .map_err(|_| "The enrollment request expired".to_owned())?
                .map_err(|e| match e {
                    Error::Denied => enroll_denied(node.linux_unlock_refusal(phone)),
                    e => e.to_string(),
                })?;
            Ok(json!({ "pc": node.device_id(), "phone": phone, "uid": uid, "public_key": public_key }))
        }
        Request::Wait { .. } => Err("A lock screen's line was handled before".into()),
    }
}

/// What `--linux-unlock-enroll` prints when the enrollment was refused: which
/// check refused and how to fix it (#808). `refusal` is this PC's view right
/// after: `Ok(None)` means its own checks pass, so the phone refused.
fn enroll_denied(refusal: nectarlink_core::Result<Option<Refusal>>) -> String {
    match refusal {
        Ok(Some(Refusal::Off)) => "refused by this PC: Unlock this PC with the phone is off for this phone.\n\
             In NectarLink on this PC, open the phone's card under Settings and turn it on, then run this again."
            .into(),
        Ok(Some(Refusal::NotDirect)) => "refused by this PC: the phone isn't on a direct connection with it.\n\
             Unlock only works over the same Wi-Fi or a USB cable, not over mobile data or through a VPN. \
             Put both on the same network, then run this again."
            .into(),
        Ok(None) => "refused by the phone.\n\
             On the phone, turn on Unlock this PC with your fingerprint for this PC. If it's on already, the phone \
             doesn't see a direct connection: it needs the same Wi-Fi as this PC or a USB cable, not mobile data \
             or a VPN. Then run this again."
            .into(),
        Err(_) => "refused on the phone or this PC.\n\
             Check that Unlock this PC with the phone is on in NectarLink on this PC (the phone's card under \
             Settings), that Unlock this PC with your fingerprint is on for this PC on the phone, and that both \
             are on the same Wi-Fi or a USB cable. Then run this again."
            .into(),
    }
}

/// The name of the account this runs as.
pub(super) fn own_account_name() -> io::Result<String> {
    account_name(uid())
}

fn account_name(uid: u32) -> io::Result<String> {
    let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut name = std::ptr::null_mut();
    let mut buffer = [0u8; 16384];
    // SAFETY: both output pointers and the buffer remain valid for this call.
    let result = unsafe {
        libc::getpwuid_r(uid, entry.as_mut_ptr(), buffer.as_mut_ptr().cast(), buffer.len(), &mut name)
    };
    if result != 0 {
        return Err(io::Error::from_raw_os_error(result));
    }
    if name.is_null() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "Linux account not found"));
    }
    // SAFETY: the non-null result points to the passwd record returned by getpwuid_r.
    let name = unsafe { (*name).pw_name };
    if name.is_null() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Linux account name missing"));
    }
    // SAFETY: getpwuid_r returned a non-null, NUL-terminated name in the live buffer.
    Ok(unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned())
}

pub fn run_cli(request: Request) -> io::Result<Value> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async {
        let mut stream = UnixStream::connect(socket_path()?).await?;
        if stream.peer_cred()?.uid() != uid() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "unexpected socket owner"));
        }
        write_request(&mut stream, request).await?;
        let bytes = read_reply(stream, MAX_RESPONSE, Duration::from_secs(125)).await?;
        let mut value: Value = serde_json::from_slice(&bytes)?;
        if value.as_object_mut().and_then(|object| object.remove("version")).and_then(|v| v.as_u64())
            != Some(IPC_VERSION.into())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported phone unlock socket version",
            ));
        }
        if let Some(error) = value.get("error").and_then(Value::as_str) {
            return Err(io::Error::other(error.to_owned()));
        }
        Ok(value)
    })
}

/// The phone the administrator enrolled for this account.
fn enrolled_phone(directory: &Path, uid: u32) -> io::Result<DeviceId> {
    #[derive(Deserialize)]
    struct Enrollment {
        phone: DeviceId,
    }
    let bytes = fs::read(directory.join(format!("{uid}.json")))
        .map_err(|e| io::Error::new(e.kind(), format!("no phone is enrolled for this account: {e}")))?;
    Ok(serde_json::from_slice::<Enrollment>(&bytes)?.phone)
}

/// How a held line ended.
#[derive(Debug, PartialEq, Eq)]
enum Ended {
    /// A newer lock screen has it.
    Replaced,
    /// NectarLink quit, or doesn't know this request.
    Lost,
}

/// Holds one line and writes `start` to `out` each time the phone asks.
async fn hold_line(mut stream: UnixStream, phone: DeviceId, out: &mut impl io::Write) -> io::Result<Ended> {
    if write_request(&mut stream, Request::Wait { phone }).await.is_err() {
        return Ok(Ended::Lost);
    }
    // The write half stays open: closing it would end the line.
    let (read, _write) = stream.split();
    let mut lines = tokio::io::BufReader::new(read.take(MAX_LINES)).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let event = serde_json::from_str::<Value>(&line).unwrap_or_default();
        if event["version"].as_u64() != Some(IPC_VERSION.into()) {
            break;
        }
        match event["event"].as_str() {
            Some("start") => {
                writeln!(out, "start")?;
                out.flush()?;
            }
            Some("replaced") => return Ok(Ended::Replaced),
            _ => {}
        }
    }
    Ok(Ended::Lost)
}

/// `--linux-unlock-wait`: what a lock screen runs while it's locked. It prints
/// `start` whenever the phone asks to unlock, finds NectarLink again if it restarts,
/// and ends with the lock screen that started it.
pub fn run_wait() -> io::Result<()> {
    // SAFETY: getppid has no arguments and no failure conditions; the signal is one
    // this process leaves at its default, which ends it.
    let parent = unsafe { libc::getppid() };
    let tied = unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM as libc::c_ulong) } == 0;
    // SAFETY: as above.
    if !tied || unsafe { libc::getppid() } != parent {
        return Err(io::Error::other("the lock screen that started this is gone"));
    }
    let path = socket_path()?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async {
        loop {
            // Read again each time: the phone may have been replaced.
            let phone = enrolled_phone(Path::new(ENROLLMENTS), uid())?;
            if let Ok(stream) = UnixStream::connect(&path).await
                && stream.peer_cred().is_ok_and(|cred| cred.uid() == uid())
                && hold_line(stream, phone, &mut io::stdout()).await? == Ended::Replaced
            {
                return Ok(());
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relay() -> Relay {
        Relay::new(|| {})
    }

    #[test]
    fn a_refused_enrollment_says_which_check_and_how_to_fix_it() {
        let pc_off = enroll_denied(Ok(Some(Refusal::Off)));
        assert!(pc_off.starts_with("refused by this PC:"), "{pc_off}");
        assert!(pc_off.contains("Unlock this PC with the phone"));
        let not_direct = enroll_denied(Ok(Some(Refusal::NotDirect)));
        assert!(not_direct.starts_with("refused by this PC:"), "{not_direct}");
        assert!(not_direct.contains("same Wi-Fi or a USB cable"));
        let phone = enroll_denied(Ok(None));
        assert!(phone.starts_with("refused by the phone."), "{phone}");
        assert!(phone.contains("Unlock this PC with your fingerprint"));
        let unknown = enroll_denied(Err(Error::Offline));
        assert!(unknown.starts_with("refused on the phone or this PC."), "{unknown}");
        for text in [pc_off, not_direct, phone, unknown] {
            assert!(text.ends_with("run this again."), "{text}");
            assert!(!text.contains("  ") && !text.contains('\u{2014}'), "{text}");
            assert_eq!(text.lines().count(), 2, "{text}");
        }
    }

    #[tokio::test]
    async fn reads_one_request_while_client_remains_open() {
        let (mut client, mut relay) = UnixStream::pair().unwrap();
        let body = br#"{"version":2,"operation":"devices"}"#;
        client.write_u32(u32::try_from(body.len()).unwrap()).await.unwrap();
        client.write_all(body).await.unwrap();
        assert_eq!(read_frame(&mut relay, MAX_REQUEST, Duration::from_millis(100)).await.unwrap(), body);
    }

    #[tokio::test]
    async fn truncated_and_oversized_frames_fail_closed() {
        assert!(read_frame(&b""[..], 1, READ_TIMEOUT).await.is_err());
        assert!(read_frame(&b"\0\0\0\0"[..], 2, READ_TIMEOUT).await.is_err());
        assert!(read_frame(&b"\0\0\0\x02a"[..], 2, READ_TIMEOUT).await.is_err());
        assert!(read_frame(&b"\0\0\0\x02ab"[..], 1, READ_TIMEOUT).await.is_err());
        assert_eq!(read_frame(&b"\0\0\0\x02ab"[..], 2, READ_TIMEOUT).await.unwrap(), b"ab");
        assert!(serde_json::from_slice::<Request>(b"{\"operation\":\"sign\",\"approved\":true}").is_err());
    }

    #[test]
    fn requires_supported_message_version() {
        assert!(parse_request(br#"{"version":2,"operation":"devices"}"#).is_ok());
        assert!(parse_request(br#"{"version":1,"operation":"devices"}"#).is_err());
        assert!(parse_request(br#"{"operation":"devices"}"#).is_err());
        assert!(parse_request(br#"{"version":2,"operation":"devices","approved":true}"#).is_err());
    }

    #[tokio::test]
    async fn disconnect_releases_signing_permit_and_enrollment_has_its_own() {
        let relay_state = relay();
        let signing = &relay_state.signing;
        let challenge = LinuxUnlockChallenge {
            pc: DeviceId([1; 32]),
            phone: DeviceId([2; 32]),
            uid: 1000,
            nonce: [3; 32],
        };
        let (mut first, relay) = UnixStream::pair().unwrap();
        write_request(&mut first, Request::Sign { challenge, wait_asleep: false }).await.unwrap();
        let (started, waiting) = tokio::sync::oneshot::channel();
        let request = serve(relay, &relay_state, |request| async move {
            assert!(matches!(request, Request::Sign { .. }));
            started.send(()).unwrap();
            std::future::pending().await
        });
        let peer = async {
            waiting.await.unwrap();
            assert_eq!(signing.available_permits(), 0);
            let (mut second, relay) = UnixStream::pair().unwrap();
            write_request(&mut second, Request::Enroll { phone: challenge.phone }).await.unwrap();
            let enrollment = serve(relay, &relay_state, |request| async move {
                assert!(matches!(request, Request::Enroll { .. }));
                Ok(json!({ "enrolled": true }))
            });
            let (result, reply) = tokio::join!(enrollment, read_reply(second, MAX_RESPONSE, READ_TIMEOUT));
            result.unwrap();
            assert_eq!(serde_json::from_slice::<Value>(&reply.unwrap()).unwrap()["enrolled"], true);
            drop(first);
        };
        let (result, ()) = timeout(READ_TIMEOUT, async { tokio::join!(request, peer) }).await.unwrap();
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(signing.available_permits(), 1);

        let (mut retry, relay) = UnixStream::pair().unwrap();
        write_request(&mut retry, Request::Sign { challenge, wait_asleep: false }).await.unwrap();
        let request = serve(relay, &relay_state, |_| async { Ok(json!({ "signature": [1] })) });
        let (result, reply) = tokio::join!(request, read_reply(retry, MAX_RESPONSE, READ_TIMEOUT));
        result.unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&reply.unwrap()).unwrap()["signature"], json!([1]));
    }

    #[test]
    fn waiting_for_a_sleeping_phone_is_asked_for_by_name() {
        let challenge = LinuxUnlockChallenge {
            pc: DeviceId([1; 32]),
            phone: DeviceId([2; 32]),
            uid: 1000,
            nonce: [3; 32],
        };
        let bytes = |wait_asleep| {
            let request = Request::Sign { challenge, wait_asleep };
            serde_json::to_vec(&Message { version: IPC_VERSION, request }).unwrap()
        };
        // A module that doesn't ask sends what it always did.
        assert!(!String::from_utf8(bytes(false)).unwrap().contains("wait_asleep"));
        assert!(matches!(parse_request(&bytes(false)), Ok(Request::Sign { wait_asleep: false, .. })));
        assert!(matches!(parse_request(&bytes(true)), Ok(Request::Sign { wait_asleep: true, .. })));
    }

    /// Serves a lock screen's line for `phone` and waits until it's held.
    async fn waiting(
        state: &Arc<Relay>,
        phone: DeviceId,
    ) -> (tokio::io::BufReader<UnixStream>, tokio::task::JoinHandle<io::Result<()>>) {
        let (mut client, relay) = UnixStream::pair().unwrap();
        write_request(&mut client, Request::Wait { phone }).await.unwrap();
        let state = state.clone();
        let served = tokio::spawn(async move {
            serve(relay, &state, |_| async { Err("a line isn't one request".into()) }).await
        });
        let mut client = tokio::io::BufReader::new(client);
        assert_eq!(next_event(&mut client).await, "waiting");
        (client, served)
    }

    async fn next_event(client: &mut tokio::io::BufReader<UnixStream>) -> String {
        let mut line = String::new();
        timeout(READ_TIMEOUT, client.read_line(&mut line)).await.unwrap().unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["version"], IPC_VERSION);
        value["event"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn a_locked_screen_is_told_to_start_when_its_phone_asks() {
        static CHANGES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let state = Arc::new(Relay::new(|| {
            CHANGES.fetch_add(1, Ordering::SeqCst);
        }));
        let (phone, other) = (DeviceId([2; 32]), DeviceId([3; 32]));
        let now = Instant::now();
        assert_eq!(state.tapped(phone, now), Err(FromPhoneRefusal::NotLocked));

        let (mut screen, served) = waiting(&state, phone).await;
        assert!(state.waits());
        assert_eq!(CHANGES.load(Ordering::SeqCst), 1);
        assert_eq!(state.tapped(other, now), Err(FromPhoneRefusal::NotEnrolled));
        assert_eq!(state.tapped(phone, now), Ok(()));
        assert_eq!(next_event(&mut screen).await, "start");
        // Told once: a second tap doesn't start a second attempt.
        assert_eq!(state.tapped(phone, now), Err(FromPhoneRefusal::Busy));
        // A lock screen that never began one doesn't hold it up for long.
        assert_eq!(state.tapped(phone, now + STARTING), Ok(()));
        assert_eq!(next_event(&mut screen).await, "start");

        // While the attempt runs it's busy, and free again once it's over.
        let challenge = LinuxUnlockChallenge { pc: other, phone, uid: 1000, nonce: [3; 32] };
        let (mut pam, relay) = UnixStream::pair().unwrap();
        write_request(&mut pam, Request::Sign { challenge, wait_asleep: true }).await.unwrap();
        let later = now + STARTING * 3;
        let attempt = serve(relay, &state, |request| {
            assert!(matches!(request, Request::Sign { wait_asleep: true, .. }));
            assert_eq!(state.tapped(phone, later), Err(FromPhoneRefusal::Busy));
            async { Err("declined".into()) }
        });
        let (result, reply) = tokio::join!(attempt, read_reply(pam, MAX_RESPONSE, READ_TIMEOUT));
        result.unwrap();
        assert!(String::from_utf8(reply.unwrap()).unwrap().contains("declined"));
        assert_eq!(state.tapped(phone, now), Ok(()));
        assert_eq!(next_event(&mut screen).await, "start");

        // Unlocked: the line closes and there's nothing to start.
        drop(screen);
        timeout(READ_TIMEOUT, served).await.unwrap().unwrap().unwrap();
        assert!(!state.waits());
        assert_eq!(CHANGES.load(Ordering::SeqCst), 2);
        assert_eq!(state.tapped(phone, now), Err(FromPhoneRefusal::NotLocked));
    }

    #[tokio::test]
    async fn a_newer_lock_screen_takes_the_line_over() {
        let state = Arc::new(relay());
        let phone = DeviceId([2; 32]);
        let (mut first, first_served) = waiting(&state, phone).await;
        let (mut second, _second_served) = waiting(&state, phone).await;
        assert_eq!(next_event(&mut first).await, "replaced");
        timeout(READ_TIMEOUT, first_served).await.unwrap().unwrap().unwrap();
        assert!(state.waits(), "the first one's end isn't the second one's");
        assert_eq!(state.tapped(phone, Instant::now()), Ok(()));
        assert_eq!(next_event(&mut second).await, "start");
        // Anything more on the line ends it.
        second.write_all(b"x").await.unwrap();
        timeout(READ_TIMEOUT, async {
            while state.waits() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn the_lock_screens_helper_says_start_and_knows_when_to_stop() {
        let state = Arc::new(relay());
        let phone = DeviceId([2; 32]);
        let (client, relay) = UnixStream::pair().unwrap();
        let served = {
            let state = state.clone();
            tokio::spawn(async move { serve(relay, &state, |_| async { Err(String::new()) }).await })
        };
        let helper = tokio::spawn(async move {
            let mut out = Vec::new();
            let ended = hold_line(client, phone, &mut out).await.unwrap();
            (ended, String::from_utf8(out).unwrap())
        });
        while !state.waits() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        state.tapped(phone, Instant::now()).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        let _newer = waiting(&state, phone).await;
        let (ended, said) = timeout(READ_TIMEOUT, helper).await.unwrap().unwrap();
        assert_eq!((ended, said.as_str()), (Ended::Replaced, "start\n"));
        served.await.unwrap().unwrap();

        // NectarLink quit: the helper looks for it again.
        let (client, relay) = UnixStream::pair().unwrap();
        drop(relay);
        assert_eq!(hold_line(client, phone, &mut Vec::new()).await.unwrap(), Ended::Lost);
    }

    #[test]
    fn the_enrolled_phone_is_read_from_the_administrators_record() {
        let directory = tempfile::tempdir().unwrap();
        let phone = DeviceId([2; 32]);
        let record = json!({ "pc": DeviceId([1; 32]), "phone": phone, "uid": 1000, "public_key": [4, 5] });
        fs::write(directory.path().join("1000.json"), record.to_string()).unwrap();
        assert_eq!(enrolled_phone(directory.path(), 1000).unwrap(), phone);
        assert_eq!(enrolled_phone(directory.path(), 1001).unwrap_err().kind(), io::ErrorKind::NotFound);
        fs::write(directory.path().join("1002.json"), "{}").unwrap();
        assert!(enrolled_phone(directory.path(), 1002).is_err());
    }

    #[test]
    fn publishes_a_private_socket() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(SOCKET);
        let _listener = bind_private(&path).unwrap();
        assert_eq!(fs::symlink_metadata(&path).unwrap().mode() & 0o7777, 0o600);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        assert!(std::os::unix::net::UnixStream::connect(path).is_ok());
    }
}
