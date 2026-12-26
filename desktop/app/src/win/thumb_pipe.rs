// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! App side of the Windows File Explorer thumbnail provider (#1333):
//!
//! - writes `ThumbnailProvider = {256B36F7-F365-48E4-BF7D-070585F2E415}` under
//!   `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager\<id>`
//!   right after `StorageProviderSyncRootManager::Register` creates the subkey
//!   (Windows grants `CREATOR OWNER` full control on the subkey, so this needs
//!   no elevation);
//! - serves a per-session named pipe (`\\.\pipe\NectarLink.Thumbs.<session>`)
//!   restricted to the current Windows user and local session only, backed by
//!   a small fixed pool of overlapped workers so Explorer's parallel thumbnail
//!   threads never serialize;
//! - resolves each requested path strictly inside an active sync root, reuses
//!   `storage_thumbs` (`storage.thumb` RPC + disk LRU cache), decodes and
//!   scales the JPEG in this process via `win::image`, and sends validated
//!   32-bit BGRA pixels back to `nectarlink_thumbprov.dll`.

#![allow(unsafe_code)]

use std::{
    os::windows::fs::MetadataExt,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree,
            WAIT_EVENT, WAIT_OBJECT_0,
        },
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            GetTokenInformation, PSECURITY_DESCRIPTOR, RevertToSelf, SECURITY_ATTRIBUTES, TOKEN_QUERY,
            TOKEN_USER, TokenUser,
        },
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
        },
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientSessionId,
                ImpersonateNamedPipeClient, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
                PIPE_WAIT,
            },
            Registry::{
                HKEY, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegOpenKeyExW, RegSetValueExW,
            },
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{
                CreateEventW, GetCurrentProcessId, GetCurrentThread, INFINITE, OpenThreadToken, ResetEvent,
                SetEvent, WaitForMultipleObjects, WaitForSingleObject,
            },
        },
    },
    core::{HRESULT, HSTRING, PWSTR},
};

use crate::{
    storage,
    storage_thumbs::{self, FetchOutcome, ThumbKey},
};

/// Shared wire protocol, extension list, and registry constants.
#[path = "../../../thumbprov/src/wire.rs"]
#[allow(dead_code)]
pub(crate) mod wire;

/// Number of concurrent named-pipe worker threads (matches `MAX_IN_FLIGHT_PER_PHONE`
/// plus headroom for instant disk cache hits and multiple paired phones).
const WORKER_COUNT: usize = 8;

/// Maximum JPEG file size read from the disk thumbnail cache (protocol cap is 32 KiB).
const MAX_CACHED_JPEG_BYTES: u64 = 256 * 1024;

/// Maximum source dimension (width or height) accepted from a cached thumbnail before decoding.
const MAX_DECODE_DIM: u32 = 4096;

/// Maximum time spent writing a response back to Explorer before aborting the connection.
const WRITE_TIMEOUT_MS: u64 = 2_000;

/// Maximum time spent reading a request from Explorer before aborting the connection.
const READ_TIMEOUT_MS: u64 = 2_000;

/// Maximum time spent waiting for Explorer to close the pipe after receiving a reply.
const CLIENT_CLOSE_TIMEOUT_MS: u64 = 2_000;

/// Brief pause when the same `ConnectNamedPipe` error repeats consecutively.
const CONNECT_RETRY_SLEEP: Duration = Duration::from_millis(50);

/// Initial delay before retrying initial named-pipe creation on failure.
const PIPE_RETRY_INITIAL: Duration = Duration::from_secs(1);

/// Maximum delay between retries of initial named-pipe creation.
const PIPE_RETRY_MAX: Duration = Duration::from_secs(60);

/// Writes the `ThumbnailProvider` CLSID string under `SyncRootManager\<sync_root_id>`
/// so Explorer activates `nectarlink_thumbprov.dll` for dehydrated placeholders.
///
/// Called unelevated immediately after `StorageProviderSyncRootManager::Register`:
/// Windows' `SyncRootManager` ACL grants `CREATOR OWNER` full control on the
/// newly created subkey.
pub fn register_sync_root_thumbnail_provider(sync_root_id: &str) -> Result<(), String> {
    let subkey =
        wire::sync_root_registry_key(sync_root_id).ok_or_else(|| "invalid sync root ID".to_owned())?;
    let mut key = HKEY::default();
    // SAFETY: valid wide string and out pointer; closed below.
    let status = unsafe {
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(subkey.as_str()), None, KEY_SET_VALUE, &mut key)
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegOpenKeyExW failed: {}", status.0));
    }
    let mut wide: Vec<u16> = wire::CLSID_TEXT.encode_utf16().collect();
    wide.push(0);
    // SAFETY: `wide` outlives the call and its byte slice matches its length.
    let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
    // SAFETY: `key` is an open registry handle; name and data are valid REG_SZ buffers.
    let write_status = unsafe {
        RegSetValueExW(key, &HSTRING::from(wire::THUMBNAIL_PROVIDER_VALUE), Some(0), REG_SZ, Some(bytes))
    };
    // SAFETY: `key` was opened above and is closed once.
    let _ = unsafe { RegCloseKey(key) };
    if write_status != ERROR_SUCCESS {
        return Err(format!("RegSetValueExW failed: {}", write_status.0));
    }
    Ok(())
}

/// Builds the SDDL granting pipe access only to `user_sid`.
///
/// With `medium_il` set, adds a Medium Mandatory Label so a Medium-IL
/// `explorer.exe` can still connect if NectarLink was started elevated.
fn pipe_sddl(user_sid: &str, medium_il: bool) -> Option<String> {
    if !wire::sid_ok(user_sid) {
        return None;
    }
    if medium_il {
        Some(format!("D:P(A;;GA;;;{user_sid})S:(ML;;NW;;;ME)"))
    } else {
        Some(format!("D:P(A;;GA;;;{user_sid})"))
    }
}

struct OwnedHandle(HANDLE);

// SAFETY: Win32 event and pipe handles are kernel objects safe to transfer between threads.
unsafe impl Send for OwnedHandle {}
// SAFETY: A manual-reset event handle is safe to read/signal concurrently across threads.
unsafe impl Sync for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: owned kernel handle, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct ServerState {
    stop_flag: Arc<AtomicBool>,
    stop_event: Arc<OwnedHandle>,
    threads: Vec<JoinHandle<()>>,
}

static SERVER: Mutex<Option<ServerState>> = Mutex::new(None);

fn next_pipe_retry_backoff(current: Duration) -> Duration {
    current.saturating_mul(2).min(PIPE_RETRY_MAX)
}

/// Waits up to `duration` for `stop_event` to signal, returning `true` if
/// shutdown was requested.
fn wait_stop(stop_event: HANDLE, stop_flag: &AtomicBool, duration: Duration) -> bool {
    if stop_flag.load(Ordering::SeqCst) {
        return true;
    }
    let ms = u32::try_from(duration.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: `stop_event` is a live manual-reset event handle.
    let signaled = unsafe { WaitForSingleObject(stop_event, ms) == WAIT_OBJECT_0 };
    signaled || stop_flag.load(Ordering::SeqCst)
}

fn spawn_workers(
    first: OwnedHandle,
    pipe_name: &str,
    session: u32,
    user_sid: &str,
    stop_flag: &Arc<AtomicBool>,
    stop_event: &Arc<OwnedHandle>,
) -> Vec<JoinHandle<()>> {
    let mut pipes = Vec::with_capacity(WORKER_COUNT);
    pipes.push(first);
    for _ in 1..WORKER_COUNT {
        match create_pipe_instance(pipe_name, user_sid, false) {
            Ok(h) => pipes.push(h),
            Err(code) => {
                tracing::debug!(code, "thumbnail pipe: stopped adding extra worker instances");
                break;
            }
        }
    }

    let mut workers = Vec::with_capacity(pipes.len());
    for (idx, pipe) in pipes.into_iter().enumerate() {
        let stop_flag = stop_flag.clone();
        let stop_event = stop_event.clone();
        let user_sid = user_sid.to_owned();
        let spawned = std::thread::Builder::new().name(format!("thumb-pipe-{idx}")).spawn(move || {
            worker_loop(pipe, session, &user_sid, &stop_flag, &stop_event);
        });
        if let Ok(handle) = spawned {
            workers.push(handle);
        }
    }

    tracing::info!(session, workers = workers.len(), "thumbnail pipe: serving File Explorer");
    workers
}

fn retry_pipe_creation(
    pipe_name: String,
    session: u32,
    user_sid: String,
    stop_flag: Arc<AtomicBool>,
    stop_event: Arc<OwnedHandle>,
) {
    let mut delay = PIPE_RETRY_INITIAL;
    while !stop_flag.load(Ordering::SeqCst) {
        if wait_stop(stop_event.0, &stop_flag, delay) {
            return;
        }
        match create_pipe_instance(&pipe_name, &user_sid, true) {
            Ok(first) => {
                if stop_flag.load(Ordering::SeqCst) {
                    return;
                }
                let workers = spawn_workers(first, &pipe_name, session, &user_sid, &stop_flag, &stop_event);
                for handle in workers {
                    let _ = handle.join();
                }
                return;
            }
            Err(code) => {
                let next = next_pipe_retry_backoff(delay);
                tracing::debug!(
                    session,
                    code,
                    next_retry_s = next.as_secs(),
                    "thumbnail pipe: still can't create first pipe instance"
                );
                delay = next;
            }
        }
    }
}

/// Starts the per-session thumbnail named-pipe server (idempotent).
pub fn start() {
    let mut guard = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_some() {
        return;
    }
    let Some(session) = this_session() else {
        tracing::warn!("thumbnail pipe: can't read this Windows session");
        return;
    };
    let Some(user_sid) = super::unlock::current_user_sid().filter(|s| wire::sid_ok(s)) else {
        tracing::warn!("thumbnail pipe: can't read the signed-in user SID");
        return;
    };
    // SAFETY: unnamed manual-reset event owned by `OwnedHandle`.
    let Ok(event) = (unsafe { CreateEventW(None, true, false, None) }) else {
        tracing::warn!("thumbnail pipe: can't create shutdown event");
        return;
    };
    let stop_event = Arc::new(OwnedHandle(event));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let pipe_name = wire::pipe_name(session);

    // Create instance 0 with FILE_FLAG_FIRST_PIPE_INSTANCE first so a foreign
    // process cannot pre-create the pipe name and intercept our instances.
    // If creation fails (e.g. a prior instance is still tearing down), retry
    // with backoff on a background thread that `stop()` cancels cleanly.
    let threads = match create_pipe_instance(&pipe_name, &user_sid, true) {
        Ok(first) => spawn_workers(first, &pipe_name, session, &user_sid, &stop_flag, &stop_event),
        Err(code) => {
            tracing::warn!(session, code, "thumbnail pipe: can't create first pipe instance; will retry");
            let retry_flag = stop_flag.clone();
            let retry_event = stop_event.clone();
            match std::thread::Builder::new().name("thumb-pipe-retry".into()).spawn(move || {
                retry_pipe_creation(pipe_name, session, user_sid, retry_flag, retry_event);
            }) {
                Ok(handle) => vec![handle],
                Err(_) => return,
            }
        }
    };

    *guard = Some(ServerState { stop_flag, stop_event, threads });
}

/// Stops the thumbnail named-pipe server and waits for its workers to exit.
pub fn stop() {
    let state = SERVER.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(state) = state else { return };
    state.stop_flag.store(true, Ordering::SeqCst);
    // SAFETY: `state.stop_event.0` is a live manual-reset event handle.
    let _ = unsafe { SetEvent(state.stop_event.0) };
    for handle in state.threads {
        let _ = handle.join();
    }
}

fn this_session() -> Option<u32> {
    let mut session = 0u32;
    // SAFETY: valid out pointer.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }.ok()?;
    Some(session)
}

fn create_pipe_instance(name: &str, user_sid: &str, first: bool) -> Result<OwnedHandle, i32> {
    // Prefer an explicit Medium-IL label so Medium-IL Explorer can connect even
    // if NectarLink was started elevated; fall back to the DACL-only SDDL if
    // Windows rejects the label.
    match create_pipe_with_sddl(name, user_sid, first, true) {
        Ok(h) => Ok(h),
        Err(_) => create_pipe_with_sddl(name, user_sid, first, false),
    }
}

fn create_pipe_with_sddl(
    name: &str,
    user_sid: &str,
    first: bool,
    medium_il: bool,
) -> Result<OwnedHandle, i32> {
    let sddl_text = pipe_sddl(user_sid, medium_il).ok_or(0)?;
    let sddl = HSTRING::from(sddl_text);
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `descriptor` is freed with LocalFree below.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut descriptor, None)
    }
    .map_err(|e| e.code().0)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    let mut open_mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
    if first {
        open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    let name_wide = HSTRING::from(name);
    // SAFETY: `name_wide` and `attributes` outlive the call; handle owned by `OwnedHandle`.
    let pipe = unsafe {
        CreateNamedPipeW(
            &name_wide,
            open_mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            WORKER_COUNT as u32,
            64 * 1024,
            8 * 1024,
            0,
            Some(&attributes),
        )
    };
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
    unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    if pipe.is_invalid() {
        return Err(windows::core::Error::from_thread().code().0);
    }
    Ok(OwnedHandle(pipe))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConnectStep {
    Connected,
    Pending,
    Retry(HRESULT),
}

fn classify_connect_result(res: windows::core::Result<()>) -> ConnectStep {
    match res {
        Ok(()) => ConnectStep::Connected,
        Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => ConnectStep::Connected,
        Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => ConnectStep::Pending,
        Err(e) => ConnectStep::Retry(e.code()),
    }
}

fn next_connect_retry_delay(last_code: Option<HRESULT>, code: HRESULT) -> Option<Duration> {
    (last_code == Some(code)).then_some(CONNECT_RETRY_SLEEP)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitOutcome {
    Connected,
    Stop,
    Retry(HRESULT),
}

fn worker_loop(
    pipe: OwnedHandle,
    session: u32,
    user_sid: &str,
    stop_flag: &AtomicBool,
    stop_event: &OwnedHandle,
) {
    // SAFETY: per-worker unnamed manual-reset event, closed on drop.
    let Ok(io_event) = (unsafe { CreateEventW(None, true, false, None) }) else {
        return;
    };
    let io_event = OwnedHandle(io_event);
    let mut last_retry_code: Option<HRESULT> = None;
    while !stop_flag.load(Ordering::SeqCst) {
        match wait_for_client(pipe.0, io_event.0, stop_event.0, stop_flag) {
            WaitOutcome::Stop => break,
            WaitOutcome::Retry(code) => {
                // SAFETY: reset the pipe instance before retrying `ConnectNamedPipe`.
                unsafe {
                    let _ = DisconnectNamedPipe(pipe.0);
                }
                if let Some(delay) = next_connect_retry_delay(last_retry_code, code)
                    && wait_stop(stop_event.0, stop_flag, delay)
                {
                    break;
                }
                last_retry_code = Some(code);
                continue;
            }
            WaitOutcome::Connected => {
                last_retry_code = None;
            }
        }
        if !stop_flag.load(Ordering::SeqCst) {
            let wrote_reply = serve_one(pipe.0, io_event.0, stop_event.0, stop_flag, session, user_sid);
            if wrote_reply && !stop_flag.load(Ordering::SeqCst) {
                let close_deadline = Instant::now() + Duration::from_millis(CLIENT_CLOSE_TIMEOUT_MS);
                wait_for_client_close(pipe.0, io_event.0, stop_event.0, close_deadline);
            }
        }
        // SAFETY: reset pipe instance for the next caller.
        unsafe {
            let _ = DisconnectNamedPipe(pipe.0);
        }
    }
}

/// Waits for a client to connect to `pipe`, waking immediately if `stop_event` signals.
fn wait_for_client(
    pipe: HANDLE,
    io_event: HANDLE,
    stop_event: HANDLE,
    stop_flag: &AtomicBool,
) -> WaitOutcome {
    if stop_flag.load(Ordering::SeqCst) {
        return WaitOutcome::Stop;
    }
    // SAFETY: `io_event` is a live manual-reset event handle.
    let _ = unsafe { ResetEvent(io_event) };
    let mut ov = OVERLAPPED { hEvent: io_event, ..Default::default() };
    // SAFETY: `ov` lives through completion or cancellation below.
    match classify_connect_result(unsafe { ConnectNamedPipe(pipe, Some(&mut ov)) }) {
        ConnectStep::Connected => return WaitOutcome::Connected,
        ConnectStep::Retry(code) => return WaitOutcome::Retry(code),
        ConnectStep::Pending => {}
    }
    let handles = [io_event, stop_event];
    // SAFETY: both event handles are valid for the wait.
    let waited = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
    if waited == WAIT_OBJECT_0 {
        let mut n = 0u32;
        // SAFETY: overlapped connect completed.
        match unsafe { GetOverlappedResult(pipe, &ov, &mut n, false) } {
            Ok(()) => WaitOutcome::Connected,
            Err(e) => WaitOutcome::Retry(e.code()),
        }
    } else {
        // Shutdown signaled (WAIT_OBJECT_0 + 1) or wait error: cancel pending connect.
        // SAFETY: cancel and drain before `ov` leaves the stack.
        unsafe {
            let _ = CancelIoEx(pipe, Some(&ov));
            let mut n = 0u32;
            let _ = GetOverlappedResult(pipe, &ov, &mut n, true);
        }
        if waited == WAIT_EVENT(WAIT_OBJECT_0.0 + 1) || stop_flag.load(Ordering::SeqCst) {
            WaitOutcome::Stop
        } else {
            WaitOutcome::Retry(windows::core::Error::from_thread().code())
        }
    }
}

/// Waits up to `deadline` for the client to finish reading our reply and close
/// its end of the pipe (ending the read with `ERROR_BROKEN_PIPE` / EOF), waking
/// immediately if `stop_event` signals.
fn wait_for_client_close(pipe: HANDLE, io_event: HANDLE, stop_event: HANDLE, deadline: Instant) {
    let Some(left) = remaining_ms(deadline) else { return };
    let mut buf = [0u8; 16];
    // SAFETY: `buf` outlives the overlapped call, which completes or cancels before returning.
    let _ = overlapped_io(pipe, io_event, stop_event, left, |ov| unsafe {
        ReadFile(pipe, Some(&mut buf), None, Some(ov))
    });
}

fn remaining_ms(deadline: Instant) -> Option<u32> {
    let left = deadline.checked_duration_since(Instant::now())?;
    let ms = left.as_millis();
    if ms == 0 { None } else { Some(u32::try_from(ms).unwrap_or(u32::MAX)) }
}

fn overlapped_io(
    pipe: HANDLE,
    io_event: HANDLE,
    stop_event: HANDLE,
    timeout_ms: u32,
    start: impl FnOnce(&mut OVERLAPPED) -> windows::core::Result<()>,
) -> Option<u32> {
    // SAFETY: `stop_event` is a live manual-reset event handle.
    if unsafe { WaitForSingleObject(stop_event, 0) } == WAIT_OBJECT_0 {
        return None;
    }
    // SAFETY: `io_event` is a live manual-reset event handle.
    let _ = unsafe { ResetEvent(io_event) };
    let mut ov = OVERLAPPED { hEvent: io_event, ..Default::default() };
    if let Err(e) = start(&mut ov)
        && e.code() != ERROR_IO_PENDING.to_hresult()
    {
        return None;
    }
    let handles = [io_event, stop_event];
    // SAFETY: both event handles are live for the wait.
    let waited = unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) };
    if waited == WAIT_OBJECT_0 {
        let mut n = 0u32;
        // SAFETY: I/O completed; `ov` matches the operation started above.
        unsafe { GetOverlappedResult(pipe, &ov, &mut n, false) }.ok()?;
        Some(n)
    } else {
        // SAFETY: cancel this single overlapped op and wait so caller's buffer is released.
        unsafe {
            let _ = CancelIoEx(pipe, Some(&ov));
            let mut n = 0u32;
            let _ = GetOverlappedResult(pipe, &ov, &mut n, true);
        }
        None
    }
}

fn read_exact(pipe: HANDLE, io_event: HANDLE, stop_event: HANDLE, buf: &mut [u8], deadline: Instant) -> bool {
    let mut offset = 0usize;
    while offset < buf.len() {
        let Some(left) = remaining_ms(deadline) else { return false };
        let slice = &mut buf[offset..];
        // SAFETY: `slice` outlives the overlapped call, which completes or cancels before returning.
        let Some(n) = overlapped_io(pipe, io_event, stop_event, left, |ov| unsafe {
            ReadFile(pipe, Some(slice), None, Some(ov))
        })
        .map(|n| n as usize) else {
            return false;
        };
        if n == 0 || n > buf.len() - offset {
            return false;
        }
        offset += n;
    }
    true
}

fn write_all(pipe: HANDLE, io_event: HANDLE, stop_event: HANDLE, data: &[u8], deadline: Instant) -> bool {
    let mut offset = 0usize;
    while offset < data.len() {
        let Some(left) = remaining_ms(deadline) else { return false };
        let slice = &data[offset..];
        // SAFETY: `slice` outlives the overlapped call, which completes or cancels before returning.
        let Some(n) = overlapped_io(pipe, io_event, stop_event, left, |ov| unsafe {
            WriteFile(pipe, Some(slice), None, Some(ov))
        })
        .map(|n| n as usize) else {
            return false;
        };
        if n == 0 || n > data.len() - offset {
            return false;
        }
        offset += n;
    }
    true
}

/// Verifies the connected client is in `session` and runs as `user_sid`.
/// Must be called after reading at least one byte from `pipe`.
fn client_is_same_user_and_session(pipe: HANDLE, session: u32, user_sid: &str) -> bool {
    let mut their_session = u32::MAX;
    // SAFETY: connected server pipe handle and valid out pointer.
    if unsafe { GetNamedPipeClientSessionId(pipe, &mut their_session) }.is_err() || their_session != session {
        return false;
    }
    // SAFETY: client has written; reverted unconditionally below.
    if unsafe { ImpersonateNamedPipeClient(pipe) }.is_err() {
        return false;
    }
    let mut token = HANDLE::default();
    // SAFETY: reads this thread's impersonation token as self.
    let opened = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut token) };
    // SAFETY: always end impersonation; abort if RevertToSelf ever fails.
    if unsafe { RevertToSelf() }.is_err() {
        std::process::abort();
    }
    if opened.is_err() {
        return false;
    }
    let token = OwnedHandle(token);
    let mut buf = [0u64; 64];
    let mut len = 0u32;
    // SAFETY: `buf` is aligned and large enough for `TOKEN_USER` + SID.
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            std::mem::size_of_val(&buf) as u32,
            &mut len,
        )
    }
    .is_err()
    {
        return false;
    }
    // SAFETY: Windows wrote `TOKEN_USER` at the start of `buf`.
    let user = unsafe { &*buf.as_ptr().cast::<TOKEN_USER>() };
    let mut text = PWSTR::null();
    // SAFETY: SID lives inside `buf`; freed below.
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) }.is_err() {
        return false;
    }
    // SAFETY: valid UTF-16 string from Windows.
    let client_sid = unsafe { text.to_string() }.ok();
    // SAFETY: allocated by ConvertSidToStringSidW.
    unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    client_sid.as_deref().is_some_and(|sid| sid.eq_ignore_ascii_case(user_sid))
}

fn serve_one(
    pipe: HANDLE,
    io_event: HANDLE,
    stop_event: HANDLE,
    stop_flag: &AtomicBool,
    session: u32,
    user_sid: &str,
) -> bool {
    let read_deadline = Instant::now() + Duration::from_millis(READ_TIMEOUT_MS);
    let mut head = [0u8; wire::REQ_HEADER_LEN];
    if !read_exact(pipe, io_event, stop_event, &mut head, read_deadline) {
        return false;
    }
    if !client_is_same_user_and_session(pipe, session, user_sid) {
        tracing::warn!("thumbnail pipe: refused caller outside this user session");
        return false;
    }
    let Some(header) = wire::parse_request_header(&head) else {
        return send_status(pipe, io_event, stop_event, wire::Status::Failed);
    };
    let mut body = vec![0u8; header.path_len];
    if !read_exact(pipe, io_event, stop_event, &mut body, read_deadline) {
        return false;
    }
    let Some(req) = wire::parse_request_body(header, &body) else {
        return send_status(pipe, io_event, stop_event, wire::Status::NotFound);
    };

    let reply = handle_request(&req.path, req.cx, stop_flag);
    if stop_flag.load(Ordering::SeqCst) {
        return false;
    }
    let write_deadline = Instant::now() + Duration::from_millis(WRITE_TIMEOUT_MS);
    write_all(pipe, io_event, stop_event, &reply, write_deadline)
}

fn send_status(pipe: HANDLE, io_event: HANDLE, stop_event: HANDLE, status: wire::Status) -> bool {
    let Some(reply) = wire::encode_response(status, 0, 0, &[]) else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_millis(WRITE_TIMEOUT_MS);
    write_all(pipe, io_event, stop_event, &reply, deadline)
}

fn handle_request(local_path: &str, target_cx: u32, stop_flag: &AtomicBool) -> Vec<u8> {
    let fail = |status: wire::Status| wire::encode_response(status, 0, 0, &[]).unwrap_or_default();

    let Some((device, rel_path)) = storage::resolve_sync_root_file(Path::new(local_path)) else {
        return fail(wire::Status::NotFound);
    };
    if !wire::is_thumbnailable_path(&rel_path) {
        return fail(wire::Status::NotFound);
    }
    // `symlink_metadata` reads placeholder size and mtime without hydrating the
    // cloud file, and refuses directories or symlinks planted in the folder.
    let Ok(meta) = std::fs::symlink_metadata(local_path) else {
        return fail(wire::Status::NotFound);
    };
    if meta.is_dir() || meta.file_type().is_symlink() {
        return fail(wire::Status::NotFound);
    }
    let key = ThumbKey::new(
        device,
        rel_path,
        meta.file_size(),
        storage::filetime_ticks_to_unix_ms(meta.last_write_time() as i64),
    );
    let jpg_path = match storage_thumbs::fetch_blocking_stoppable(
        key,
        Duration::from_millis(wire::SERVER_FETCH_TIMEOUT_MS),
        stop_flag,
    ) {
        FetchOutcome::Hit(path) => path,
        FetchOutcome::Unavailable => return fail(wire::Status::Unavailable),
        FetchOutcome::NotFound => return fail(wire::Status::NotFound),
        FetchOutcome::Timeout => return fail(wire::Status::Timeout),
    };
    let Ok(jpg_meta) = std::fs::metadata(&jpg_path) else {
        return fail(wire::Status::Failed);
    };
    if !jpg_meta.is_file() || jpg_meta.len() == 0 || jpg_meta.len() > MAX_CACHED_JPEG_BYTES {
        return fail(wire::Status::Failed);
    }
    let Ok(bytes) = std::fs::read(&jpg_path) else {
        return fail(wire::Status::Failed);
    };
    let Ok(scaled) = super::image::decode_scaled(&bytes, target_cx, MAX_DECODE_DIM) else {
        return fail(wire::Status::Failed);
    };
    wire::encode_response(wire::Status::Ok, scaled.width, scaled.height, &scaled.bgra)
        .unwrap_or_else(|| fail(wire::Status::Failed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_sddl_restricts_to_single_validated_sid() {
        let sid = "S-1-5-21-1004336348-1177238915-682003330-1001";
        assert_eq!(
            pipe_sddl(sid, true).as_deref(),
            Some("D:P(A;;GA;;;S-1-5-21-1004336348-1177238915-682003330-1001)S:(ML;;NW;;;ME)")
        );
        assert_eq!(
            pipe_sddl(sid, false).as_deref(),
            Some("D:P(A;;GA;;;S-1-5-21-1004336348-1177238915-682003330-1001)")
        );
        assert_eq!(pipe_sddl("not-a-sid", true), None);
        assert_eq!(pipe_sddl("S-1-5)(A;;GA;;;WD", true), None);
    }

    #[test]
    fn rejects_invalid_sync_root_ids_for_registration() {
        assert!(register_sync_root_thumbnail_provider("Other!abc").is_err());
        assert!(register_sync_root_thumbnail_provider("Nectarlink!").is_err());
        assert!(register_sync_root_thumbnail_provider(r"Nectarlink!a\b").is_err());
    }

    #[test]
    fn handle_request_refuses_path_outside_active_sync_roots() {
        let stop = AtomicBool::new(false);
        let reply = handle_request(r"C:\Windows\System32\photo.jpg", 128, &stop);
        let parsed = wire::parse_response(&reply).unwrap();
        assert_eq!(parsed.status, wire::Status::NotFound);
        assert!(parsed.bgra.is_empty());
    }

    #[test]
    fn connect_error_classification_and_retry_throttle() {
        use windows::Win32::Foundation::{ERROR_BROKEN_PIPE, ERROR_NO_DATA};

        assert_eq!(classify_connect_result(Ok(())), ConnectStep::Connected);
        assert_eq!(
            classify_connect_result(Err(windows::core::Error::from(ERROR_PIPE_CONNECTED.to_hresult()))),
            ConnectStep::Connected
        );
        assert_eq!(
            classify_connect_result(Err(windows::core::Error::from(ERROR_IO_PENDING.to_hresult()))),
            ConnectStep::Pending
        );
        assert_eq!(
            classify_connect_result(Err(windows::core::Error::from(ERROR_NO_DATA.to_hresult()))),
            ConnectStep::Retry(ERROR_NO_DATA.to_hresult())
        );
        assert_eq!(
            classify_connect_result(Err(windows::core::Error::from(ERROR_BROKEN_PIPE.to_hresult()))),
            ConnectStep::Retry(ERROR_BROKEN_PIPE.to_hresult())
        );

        let no_data = ERROR_NO_DATA.to_hresult();
        let broken = ERROR_BROKEN_PIPE.to_hresult();
        assert_eq!(next_connect_retry_delay(None, no_data), None);
        assert_eq!(next_connect_retry_delay(Some(no_data), no_data), Some(CONNECT_RETRY_SLEEP));
        assert_eq!(next_connect_retry_delay(Some(no_data), broken), None);
    }

    #[test]
    fn pipe_creation_backoff_doubles_and_caps_at_60_seconds() {
        let mut delay = PIPE_RETRY_INITIAL;
        let expected = [2, 4, 8, 16, 32, 60, 60];
        for secs in expected {
            delay = next_pipe_retry_backoff(delay);
            assert_eq!(delay, Duration::from_secs(secs));
        }
    }

    #[test]
    fn worker_survives_early_disconnect_and_stops_promptly_with_stalled_client() {
        use windows::Win32::{
            Foundation::{ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE},
            Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE, OPEN_EXISTING},
            System::Pipes::WaitNamedPipeW,
        };

        let Some(session) = this_session() else { return };
        let Some(user_sid) = super::super::unlock::current_user_sid().filter(|s| wire::sid_ok(s)) else {
            return;
        };
        let pipe_name =
            format!(r"\\.\pipe\NectarLink.Thumbs.Test.{}.{:016x}", std::process::id(), rand::random::<u64>());
        let server_pipe = create_pipe_instance(&pipe_name, &user_sid, true).unwrap();
        // SAFETY: unnamed manual-reset event owned by `OwnedHandle`.
        let stop_event = Arc::new(OwnedHandle(unsafe { CreateEventW(None, true, false, None) }.unwrap()));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let open_client = |name: &str| -> OwnedHandle {
            let wide = HSTRING::from(name);
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                // SAFETY: `wide` outlives the call.
                let _ = unsafe { WaitNamedPipeW(&wide, 500) };
                // SAFETY: opening test pipe by path; closed by `OwnedHandle`.
                match unsafe {
                    CreateFileW(
                        &wide,
                        (GENERIC_READ | GENERIC_WRITE).0,
                        FILE_SHARE_NONE,
                        None,
                        OPEN_EXISTING,
                        FILE_FLAGS_AND_ATTRIBUTES(0),
                        None,
                    )
                } {
                    Ok(h) => return OwnedHandle(h),
                    Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() && Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => panic!("CreateFileW on test pipe failed: {e:?}"),
                }
            }
        };

        // Connect and disconnect immediately before the worker even enters
        // `ConnectNamedPipe` (triggers `ERROR_NO_DATA` on the first accept).
        drop(open_client(&pipe_name));

        let worker_flag = stop_flag.clone();
        let worker_event = stop_event.clone();
        let worker = std::thread::spawn(move || {
            worker_loop(server_pipe, session, &user_sid, &worker_flag, &worker_event);
        });

        // Second client connects after the `ERROR_NO_DATA` recovery, sends a
        // request so the worker replies, and intentionally never reads or closes.
        let stalled_client = open_client(&pipe_name);
        let req = wire::encode_request(r"C:\Windows\System32\photo.jpg", 64).unwrap();
        let mut written = 0u32;
        // SAFETY: `stalled_client.0` is an open pipe handle and `req` is a valid slice.
        unsafe { WriteFile(stalled_client.0, Some(&req), Some(&mut written), None) }.unwrap();
        assert_eq!(written as usize, req.len());

        // Give the worker time to write the reply and enter `wait_for_client_close`.
        std::thread::sleep(Duration::from_millis(50));

        // Stopping must wake the worker promptly even while the client holds the pipe open.
        let stop_started = Instant::now();
        stop_flag.store(true, Ordering::SeqCst);
        // SAFETY: `stop_event.0` is a live manual-reset event handle.
        let _ = unsafe { SetEvent(stop_event.0) };
        worker.join().unwrap();
        assert!(stop_started.elapsed() < Duration::from_secs(2));
        drop(stalled_client);
    }

    #[test]
    fn installer_registers_and_cleans_up_matching_clsid() {
        let nsi = include_str!("../../../installer/nectarlink.nsi");
        assert!(nsi.contains(&format!(r#"!define THUMBPROV_CLSID "{}""#, wire::CLSID_TEXT)));
        assert!(nsi.contains(r#"!insertmacro MoveAsideInUse "nectarlink_thumbprov.dll""#));
        assert!(nsi.contains(
            r#"WriteRegDWORD HKLM "SOFTWARE\Classes\CLSID\${THUMBPROV_CLSID}" "DisableProcessIsolation" 1"#
        ));
        assert!(nsi.contains(r#"WriteRegStr HKLM "SOFTWARE\Classes\CLSID\${THUMBPROV_CLSID}\InprocServer32" "" "$INSTDIR\nectarlink_thumbprov.dll""#));
        assert!(nsi.contains(r#"WriteRegStr HKLM "SOFTWARE\Classes\CLSID\${THUMBPROV_CLSID}\InprocServer32" "ThreadingModel" "Both""#));
        assert!(nsi.contains(r#"DeleteRegKey HKLM "SOFTWARE\Classes\CLSID\${THUMBPROV_CLSID}""#));
        assert!(nsi.contains(r#"DeleteRegValue HKLM "${SYNC_ROOT_MANAGER_KEY}\$1" "ThumbnailProvider""#));
    }
}
