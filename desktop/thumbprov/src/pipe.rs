// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Client side of the per-session thumbnail pipe (`\\.\pipe\NectarLink.Thumbs.<session>`).
//!
//! Runs inside `explorer.exe` (or a shell host), so every call is bounded by a
//! short deadline, refuses any pipe server that isn't the installed
//! `nectarlink-desktop.exe` next to this DLL running as the current user in the
//! current session, and refuses any path outside this user's registered
//! NectarLink sync roots.

#![allow(unsafe_code)]

use std::{
    ffi::c_void,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_NO_MORE_ITEMS, ERROR_PIPE_BUSY,
            ERROR_SEM_TIMEOUT, ERROR_SUCCESS, GENERIC_READ, GENERIC_WRITE, HANDLE, HLOCAL, HMODULE,
            LocalFree, WAIT_OBJECT_0,
        },
        Security::{
            Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser,
        },
        Storage::FileSystem::{
            CreateFileW, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE, OPEN_EXISTING,
            ReadFile, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
        },
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            LibraryLoader::{
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                GetModuleFileNameW, GetModuleHandleExW,
            },
            Pipes::{GetNamedPipeServerProcessId, WaitNamedPipeW},
            Registry::{
                HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW,
                RegOpenKeyExW,
            },
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{
                CreateEventW, GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
                PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
                WaitForSingleObject,
            },
        },
    },
    core::{HRESULT, HSTRING, PCWSTR, PWSTR},
};

use crate::wire::{self, ThumbResponse};

/// Why a thumbnail request over the pipe didn't produce a bitmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchError {
    /// NectarLink isn't running in this session.
    NotRunning,
    /// Pipe stayed busy past the connect deadline.
    Busy,
    /// Windows refused to open the pipe.
    CantOpen(HRESULT),
    /// The pipe server failed one of the trust checks.
    Untrusted(Untrusted),
    /// Couldn't inspect this process or the pipe server.
    Unchecked,
    /// Exceeded the connect or read deadline.
    Timeout,
    /// Broken pipe or malformed frame.
    Broken,
}

/// Which trust check the pipe server failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Untrusted {
    /// Server runs in another Windows session.
    Session,
    /// Server is not the `nectarlink-desktop.exe` next to this DLL.
    Program,
    /// Server runs under a different account than this process.
    Account,
}

/// Facts Windows reports about the pipe server process (`None` where unreadable).
#[derive(Debug)]
struct Server {
    session: Option<u32>,
    image: Option<String>,
    user: Option<String>,
}

/// Verifies `server` is `expected_image` (lowercased), running as `user` in
/// `session`. Fails closed on any missing fact.
fn judge(server: &Server, session: u32, expected_image: Option<&str>, user: &str) -> Result<(), Untrusted> {
    if server.session != Some(session) {
        return Err(Untrusted::Session);
    }
    if !matches!((server.image.as_deref(), expected_image), (Some(actual), Some(expected)) if actual == expected)
    {
        return Err(Untrusted::Program);
    }
    if !server.user.as_deref().is_some_and(|sid| sid.eq_ignore_ascii_case(user)) {
        return Err(Untrusted::Account);
    }
    Ok(())
}

fn open_failure(code: HRESULT) -> FetchError {
    if code == ERROR_FILE_NOT_FOUND.to_hresult() {
        FetchError::NotRunning
    } else if code == ERROR_PIPE_BUSY.to_hresult() || code == ERROR_SEM_TIMEOUT.to_hresult() {
        FetchError::Busy
    } else {
        FetchError::CantOpen(code)
    }
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: owned handle, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        // SAFETY: owned registry handle, closed once.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

/// `nectarlink-desktop.exe` in the exact directory this DLL was loaded from.
fn expected_server() -> Option<String> {
    let mut module = HMODULE::default();
    let anchor = expected_server as *const c_void;
    // SAFETY: `anchor` is an address inside this DLL; refcount unchanged.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(anchor.cast()),
            &mut module,
        )
        .ok()?;
    }
    let mut path = [0u16; 1024];
    // SAFETY: `path` is a writable buffer of its length.
    let len = unsafe { GetModuleFileNameW(Some(module), &mut path) } as usize;
    if len == 0 || len >= path.len() {
        return None;
    }
    let dll = std::path::PathBuf::from(String::from_utf16_lossy(&path[..len]));
    Some(dll.with_file_name("nectarlink-desktop.exe").to_string_lossy().to_lowercase())
}

fn process_image(pid: u32) -> Option<String> {
    // SAFETY: query-only process open, closed by `Handle`.
    let process = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    // SAFETY: `path` and `len` describe a valid writable buffer.
    unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len) }
        .ok()?;
    Some(String::from_utf16_lossy(&path[..len as usize]).to_lowercase())
}

fn token_user_sid(token: HANDLE) -> Option<String> {
    let mut buf = [0u64; 64];
    let mut len = 0u32;
    // SAFETY: `buf` is aligned and writable for `TOKEN_USER` + SID.
    unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            std::mem::size_of_val(&buf) as u32,
            &mut len,
        )
    }
    .ok()?;
    // SAFETY: Windows wrote `TOKEN_USER` at the start of `buf`.
    let user = unsafe { &*buf.as_ptr().cast::<TOKEN_USER>() };
    let mut text = PWSTR::null();
    // SAFETY: SID lives inside `buf`; `text` is freed below.
    unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) }.ok()?;
    // SAFETY: valid null-terminated UTF-16 string from Windows.
    let sid = unsafe { text.to_string() }.ok();
    // SAFETY: allocated with `LocalAlloc` by `ConvertSidToStringSidW`.
    unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    sid
}

fn process_user(pid: u32) -> Option<String> {
    // SAFETY: query-only open, closed by `Handle`.
    let process = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let mut token = HANDLE::default();
    // If NectarLink is running elevated (high IL), medium-IL `explorer.exe` is
    // refused `OpenProcessToken(TOKEN_QUERY)` with `ERROR_ACCESS_DENIED`. We
    // log nothing in Explorer and return `None` so `judge` fails closed rather
    // than weakening the account check.
    // SAFETY: `process.0` is valid; `token` closed by `Handle`.
    unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &mut token) }.ok()?;
    let token = Handle(token);
    token_user_sid(token.0)
}

/// Security identifier of the account running this process (Explorer).
pub fn current_user_sid() -> Option<String> {
    let mut token = HANDLE::default();
    // SAFETY: pseudo-handle for current process; `token` closed by `Handle`.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.ok()?;
    let token = Handle(token);
    token_user_sid(token.0)
}

/// Returns the local sync root directories currently registered under
/// `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager\Nectarlink!*`
/// for the current Windows user.
pub fn registered_sync_roots() -> Vec<String> {
    let Some(sid) = current_user_sid().filter(|s| wire::sid_ok(s)) else {
        return Vec::new();
    };
    let mut manager_key = HKEY::default();
    // SAFETY: read-only open of SyncRootManager; closed by `RegKey`.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(wire::SYNC_ROOT_MANAGER_KEY),
            None,
            KEY_READ,
            &mut manager_key,
        )
    };
    if status != ERROR_SUCCESS {
        return Vec::new();
    }
    let manager_key = RegKey(manager_key);
    let sid_wide = HSTRING::from(&sid);
    let mut roots = Vec::new();
    let mut index = 0u32;
    // Cap enumeration to keep Explorer responsive even on a crowded registry.
    const MAX_ENUM: u32 = 256;
    while index < MAX_ENUM {
        let mut name_buf = [0u16; 256];
        let mut name_len = name_buf.len() as u32;
        // SAFETY: `name_buf` and `name_len` describe a valid writable buffer.
        let err = unsafe {
            RegEnumKeyExW(
                manager_key.0,
                index,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        };
        if err == ERROR_NO_MORE_ITEMS {
            break;
        }
        index += 1;
        if err != ERROR_SUCCESS {
            continue;
        }
        let subkey_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        if !subkey_name.starts_with(wire::PROVIDER_PREFIX) {
            continue;
        }
        let sub = HSTRING::from(format!(r"{subkey_name}\{}", wire::USER_SYNC_ROOTS_SUBKEY));
        let mut path_buf = [0u16; 2048];
        let mut path_bytes = std::mem::size_of_val(&path_buf) as u32;
        // SAFETY: `path_buf` and `path_bytes` describe a valid writable buffer.
        let got = unsafe {
            RegGetValueW(
                manager_key.0,
                &sub,
                &sid_wide,
                RRF_RT_REG_SZ,
                None,
                Some(path_buf.as_mut_ptr().cast()),
                Some(&mut path_bytes),
            )
        };
        if got == ERROR_SUCCESS {
            let len = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
            let root = String::from_utf16_lossy(&path_buf[..len]);
            if !root.is_empty() {
                roots.push(root);
            }
        }
    }
    roots
}

fn trusted_server(pid: u32, session: u32, user: &str) -> Result<(), Untrusted> {
    let mut their_session = u32::MAX;
    // SAFETY: valid out pointer.
    let their_session =
        unsafe { ProcessIdToSessionId(pid, &mut their_session) }.is_ok().then_some(their_session);
    let server = Server { session: their_session, image: process_image(pid), user: process_user(pid) };
    judge(&server, session, expected_server().as_deref(), user)
}

fn remaining_ms(deadline: Instant) -> Option<u32> {
    let left = deadline.checked_duration_since(Instant::now())?;
    let ms = left.as_millis();
    if ms == 0 { None } else { Some(u32::try_from(ms).unwrap_or(u32::MAX)) }
}

fn overlapped(
    pipe: HANDLE,
    timeout_ms: u32,
    start: impl FnOnce(&mut OVERLAPPED) -> windows::core::Result<()>,
) -> Result<u32, FetchError> {
    // SAFETY: unnamed manual-reset event closed by `Handle`.
    let event = Handle(unsafe { CreateEventW(None, true, false, None) }.map_err(|_| FetchError::Broken)?);
    let mut ov = OVERLAPPED { hEvent: event.0, ..Default::default() };
    if let Err(e) = start(&mut ov)
        && e.code() != ERROR_IO_PENDING.to_hresult()
    {
        return Err(FetchError::Broken);
    }
    // SAFETY: `event.0` is live for the wait.
    if unsafe { WaitForSingleObject(event.0, timeout_ms) } != WAIT_OBJECT_0 {
        // SAFETY: cancel this single overlapped op and wait for completion so
        // `ov` and caller's slice are no longer referenced by the kernel.
        unsafe {
            let _ = CancelIoEx(pipe, Some(&ov));
            let mut n = 0u32;
            let _ = GetOverlappedResult(pipe, &ov, &mut n, true);
        }
        return Err(FetchError::Timeout);
    }
    let mut n = 0u32;
    // SAFETY: operation already completed; `ov` is the one passed to `start`.
    unsafe { GetOverlappedResult(pipe, &ov, &mut n, false) }.map_err(|_| FetchError::Broken)?;
    Ok(n)
}

fn write_all(pipe: HANDLE, data: &[u8], deadline: Instant) -> Result<(), FetchError> {
    let mut offset = 0usize;
    while offset < data.len() {
        let left = remaining_ms(deadline).ok_or(FetchError::Timeout)?;
        let slice = &data[offset..];
        // SAFETY: `slice` outlives the overlapped call, which waits or cancels before returning.
        let n =
            overlapped(pipe, left, |ov| unsafe { WriteFile(pipe, Some(slice), None, Some(ov)) })? as usize;
        if n == 0 || n > data.len() - offset {
            return Err(FetchError::Broken);
        }
        offset += n;
    }
    Ok(())
}

fn read_exact(pipe: HANDLE, buf: &mut [u8], deadline: Instant) -> Result<(), FetchError> {
    let mut offset = 0usize;
    while offset < buf.len() {
        let left = remaining_ms(deadline).ok_or(FetchError::Timeout)?;
        let slice = &mut buf[offset..];
        // SAFETY: `slice` outlives the overlapped call, which waits or cancels before returning.
        let n = overlapped(pipe, left, |ov| unsafe { ReadFile(pipe, Some(slice), None, Some(ov)) })? as usize;
        if n == 0 || n > buf.len() - offset {
            return Err(FetchError::Broken);
        }
        offset += n;
    }
    Ok(())
}

fn connect(wait_ms: u32) -> Result<Handle, FetchError> {
    let mut session = 0u32;
    // SAFETY: valid out pointer.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }
        .map_err(|_| FetchError::Unchecked)?;
    let user = current_user_sid().ok_or(FetchError::Unchecked)?;
    let name = HSTRING::from(wire::pipe_name(session));
    let deadline = Instant::now() + Duration::from_millis(u64::from(wait_ms));
    let pipe = loop {
        let left = deadline.saturating_duration_since(Instant::now()).as_millis();
        let left = u32::try_from(left).unwrap_or(u32::MAX).max(1);
        // SAFETY: `name` outlives the call.
        if !unsafe { WaitNamedPipeW(&name, left) }.as_bool() {
            return Err(open_failure(windows::core::Error::from_thread().code()));
        }
        // SAFETY: opening a named pipe by path; closed by `Handle`.
        let opened = unsafe {
            CreateFileW(
                &name,
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(
                    FILE_FLAG_OVERLAPPED.0 | SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0,
                ),
                None,
            )
        };
        match opened {
            Ok(handle) => break Handle(handle),
            Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() && Instant::now() < deadline => {}
            Err(e) => return Err(open_failure(e.code())),
        }
    };
    let mut server_pid = 0u32;
    // SAFETY: `pipe.0` is a connected client handle.
    unsafe { GetNamedPipeServerProcessId(pipe.0, &mut server_pid) }.map_err(|_| FetchError::Unchecked)?;
    trusted_server(server_pid, session, &user).map_err(FetchError::Untrusted)?;
    Ok(pipe)
}

/// Requests a thumbnail for `path` (at most `cx` px) from this session's
/// verified NectarLink desktop process.
pub fn fetch_thumbnail(path: &str, cx: u32) -> Result<ThumbResponse, FetchError> {
    let request = wire::encode_request(path, cx).ok_or(FetchError::Broken)?;
    let pipe = connect(wire::CONNECT_TIMEOUT_MS)?;
    let deadline = Instant::now() + Duration::from_millis(u64::from(wire::READ_TIMEOUT_MS));
    write_all(pipe.0, &request, deadline)?;
    let mut head = [0u8; wire::RESP_HEADER_LEN];
    read_exact(pipe.0, &mut head, deadline)?;
    let header = wire::parse_response_header(&head).ok_or(FetchError::Broken)?;
    let mut bgra = vec![0u8; header.data_len];
    if !bgra.is_empty() {
        read_exact(pipe.0, &mut bgra, deadline)?;
    }
    Ok(ThumbResponse { status: header.status, width: header.width, height: header.height, bgra })
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: &str = r"c:\program files\nectarlink\nectarlink-desktop.exe";
    const USER: &str = "S-1-5-21-1-2-3-1001";

    fn ours() -> Server {
        Server { session: Some(1), image: Some(IMAGE.into()), user: Some(USER.into()) }
    }

    #[test]
    fn only_this_sessions_installed_nectarlink_run_by_this_user_is_trusted() {
        assert_eq!(judge(&ours(), 1, Some(IMAGE), USER), Ok(()));
        assert_eq!(judge(&ours(), 1, Some(IMAGE), &USER.to_lowercase()), Ok(()));
        assert_eq!(judge(&ours(), 2, Some(IMAGE), USER), Err(Untrusted::Session));
        let elsewhere = Server { image: Some(r"c:\users\me\nectarlink-desktop.exe".into()), ..ours() };
        assert_eq!(judge(&elsewhere, 1, Some(IMAGE), USER), Err(Untrusted::Program));
        assert_eq!(judge(&ours(), 1, Some(IMAGE), "S-1-5-21-1-2-3-1002"), Err(Untrusted::Account));
    }

    #[test]
    fn missing_server_facts_fail_closed() {
        assert_eq!(judge(&Server { session: None, ..ours() }, 1, Some(IMAGE), USER), Err(Untrusted::Session));
        assert_eq!(judge(&Server { image: None, ..ours() }, 1, Some(IMAGE), USER), Err(Untrusted::Program));
        assert_eq!(judge(&ours(), 1, None, USER), Err(Untrusted::Program));
        assert_eq!(judge(&Server { user: None, ..ours() }, 1, Some(IMAGE), USER), Err(Untrusted::Account));
    }

    #[test]
    fn maps_pipe_open_failures() {
        assert_eq!(open_failure(ERROR_FILE_NOT_FOUND.to_hresult()), FetchError::NotRunning);
        assert_eq!(open_failure(ERROR_PIPE_BUSY.to_hresult()), FetchError::Busy);
        assert_eq!(open_failure(ERROR_SEM_TIMEOUT.to_hresult()), FetchError::Busy);
        let denied = windows::Win32::Foundation::ERROR_ACCESS_DENIED.to_hresult();
        assert_eq!(open_failure(denied), FetchError::CantOpen(denied));
    }
}
