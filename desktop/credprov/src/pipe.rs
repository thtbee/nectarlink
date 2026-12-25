// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The credential provider's side of the unlock pipe: ask the signed-in user's
//! NectarLink for the password, and wait at most [`wire::ANSWER_TIMEOUT_MS`]
//! so the lock screen never hangs.
//!
//! It only talks to the NectarLink installed next to this DLL (checked by the
//! pipe server's process image), run by the account signed in to this session
//! in this session (pipe names are machine-wide, so another account could
//! otherwise serve this session's pipe), and connects at identification level,
//! so whatever holds the pipe can't act as SYSTEM.

#![allow(unsafe_code)]

use std::ffi::c_void;

use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, ERROR_SEM_TIMEOUT, GENERIC_READ,
            GENERIC_WRITE, HANDLE, HLOCAL, HMODULE, LocalFree, WAIT_OBJECT_0,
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
            Pipes::{
                GetNamedPipeServerProcessId, PIPE_READMODE_MESSAGE, SetNamedPipeHandleState, WaitNamedPipeW,
            },
            Registry::{HKEY_USERS, RRF_RT_REG_SZ, RegGetValueW},
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{
                CreateEventW, GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject,
            },
        },
    },
    core::{HRESULT, HSTRING, PCWSTR, PWSTR},
};

use crate::wire::{self, Status};

/// Why asking didn't get an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskError {
    /// Nothing serves this session's unlock pipe: NectarLink isn't running in
    /// this session.
    NotRunning,
    /// NectarLink serves the pipe but stayed busy with another request.
    Busy,
    /// The pipe is there, but Windows wouldn't open it (the HRESULT says why).
    CantOpen(HRESULT),
    /// Something serves the pipe, but not this session's NectarLink.
    Untrusted(Untrusted),
    /// A check of the pipe's server couldn't be made: names the step.
    Unchecked(&'static str),
    /// It didn't answer in time.
    Timeout,
    /// The pipe broke, or the answer wasn't one.
    Broken,
}

/// For the event log: which step failed, never who is signed in.
impl std::fmt::Display for AskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AskError::NotRunning => f.write_str("no unlock pipe in this session"),
            AskError::Busy => f.write_str("the unlock pipe stayed busy"),
            AskError::CantOpen(code) => write!(f, "couldn't open the unlock pipe: {:#010x}", code.0),
            AskError::Untrusted(Untrusted::Session) => f.write_str("the pipe's server is in another session"),
            AskError::Untrusted(Untrusted::Program) => {
                f.write_str("the pipe's server isn't the NectarLink installed next to this DLL")
            }
            AskError::Untrusted(Untrusted::Account) => {
                f.write_str("the pipe's server runs as another account than the one signed in")
            }
            AskError::Unchecked(step) => write!(f, "couldn't check the pipe's server: {step}"),
            AskError::Timeout => f.write_str("no answer in time"),
            AskError::Broken => f.write_str("the pipe broke or the answer wasn't one"),
        }
    }
}

/// Which check the unlock pipe's server failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Untrusted {
    /// It runs in another Windows session.
    Session,
    /// It isn't the NectarLink installed next to this DLL (or Windows wouldn't
    /// say which program it is).
    Program,
    /// It's run by another account than the one signed in to this session, as
    /// when NectarLink was started with another account's administrator
    /// rights (or Windows wouldn't say whose it is).
    Account,
}

/// What Windows says about the unlock pipe's server: `None` where it wouldn't.
struct Server {
    session: Option<u32>,
    image: Option<String>,
    user: Option<String>,
}

/// Whether `server` is the NectarLink `expected_image` (lowercase), run by
/// `user` in `session`. Every check must pass; anything Windows wouldn't say
/// fails its check.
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

/// What a failed wait for, or open of, the unlock pipe means.
fn open_failure(code: HRESULT) -> AskError {
    if code == ERROR_FILE_NOT_FOUND.to_hresult() {
        AskError::NotRunning
    } else if code == ERROR_PIPE_BUSY.to_hresult() || code == ERROR_SEM_TIMEOUT.to_hresult() {
        AskError::Busy
    } else {
        AskError::CantOpen(code)
    }
}

/// The executable the pipe's server must be: `nectarlink-desktop.exe` in the
/// folder this DLL was loaded from.
fn expected_server() -> Option<String> {
    let mut module = HMODULE::default();
    let anchor = expected_server as *const c_void;
    // SAFETY: `anchor` is an address inside this DLL; the handle isn't kept.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(anchor.cast()),
            &mut module,
        )
        .ok()?;
    }
    let mut path = [0u16; 1024];
    // SAFETY: `path` is a valid buffer of its length.
    let len = unsafe { GetModuleFileNameW(Some(module), &mut path) } as usize;
    if len == 0 || len >= path.len() {
        return None;
    }
    let dll = std::path::PathBuf::from(String::from_utf16_lossy(&path[..len]));
    Some(dll.with_file_name("nectarlink-desktop.exe").to_string_lossy().to_lowercase())
}

fn process_image(pid: u32) -> Option<String> {
    // SAFETY: plain query access to a process; the handle is closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    // SAFETY: `path` and `len` describe a valid buffer.
    let ok = unsafe {
        QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len)
    };
    // SAFETY: `process` was opened above.
    let _ = unsafe { CloseHandle(process) };
    ok.ok()?;
    Some(String::from_utf16_lossy(&path[..len as usize]).to_lowercase())
}

/// The security identifier of the account process `pid` runs as.
fn process_user(pid: u32) -> Option<String> {
    // SAFETY: plain query access to a process; the handle is owned by `Handle`.
    let process = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let mut token = HANDLE::default();
    // SAFETY: `process` is valid; `token` is closed by `Handle`.
    unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &mut token) }.ok()?;
    let token = Handle(token);
    // TOKEN_USER plus the SID it points to; u64s keep it aligned.
    let mut buf = [0u64; 64];
    let mut len = 0u32;
    // SAFETY: `buf` is a writable buffer of the size given.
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
    // SAFETY: Windows wrote a TOKEN_USER at the start of `buf`, aligned for it.
    let user = unsafe { &*buf.as_ptr().cast::<TOKEN_USER>() };
    let mut text = PWSTR::null();
    // SAFETY: the SID points into `buf`, alive here; `text` is freed below.
    unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) }.ok()?;
    // SAFETY: a valid string from ConvertSidToStringSidW.
    let sid = unsafe { text.to_string() }.ok();
    // SAFETY: allocated by ConvertSidToStringSidW with LocalAlloc.
    unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    sid
}

/// Whether the pipe's server, process `pid`, is the NectarLink next to this DLL,
/// run by `user` in `session`; if not, which check it failed.
fn trusted_server(pid: u32, session: u32, user: &str) -> Result<(), Untrusted> {
    let mut their_session = u32::MAX;
    // SAFETY: valid out pointer.
    let their_session =
        unsafe { ProcessIdToSessionId(pid, &mut their_session) }.is_ok().then_some(their_session);
    let server = Server { session: their_session, image: process_image(pid), user: process_user(pid) };
    judge(&server, session, expected_server().as_deref(), user)
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is owned here and closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Runs one overlapped read or write on `pipe`, waiting at most `timeout_ms`.
fn overlapped(
    pipe: HANDLE,
    timeout_ms: u32,
    start: impl FnOnce(&mut OVERLAPPED) -> windows::core::Result<()>,
) -> Result<u32, AskError> {
    // SAFETY: an unnamed manual-reset event, closed by `Handle`.
    let event = Handle(unsafe { CreateEventW(None, true, false, None) }.map_err(|_| AskError::Broken)?);
    let mut ov = OVERLAPPED { hEvent: event.0, ..Default::default() };
    if let Err(e) = start(&mut ov) {
        // ERROR_IO_PENDING is the normal "started" answer.
        if e.code() != windows::Win32::Foundation::ERROR_IO_PENDING.to_hresult() {
            return Err(AskError::Broken);
        }
    }
    // SAFETY: `event` is valid for the wait.
    if unsafe { WaitForSingleObject(event.0, timeout_ms) } != WAIT_OBJECT_0 {
        // SAFETY: cancel this one operation, then wait for it to really stop
        // before `ov` and its buffer go away.
        unsafe {
            let _ = CancelIoEx(pipe, Some(&ov));
            let mut n = 0;
            let _ = GetOverlappedResult(pipe, &ov, &mut n, true);
        }
        return Err(AskError::Timeout);
    }
    let mut n = 0;
    // SAFETY: the operation finished; `ov` is the one it used.
    unsafe { GetOverlappedResult(pipe, &ov, &mut n, false) }.map_err(|_| AskError::Broken)?;
    Ok(n)
}

/// Check visibility without taking the only pipe instance from a request.
pub fn server_present() -> bool {
    let Ok(name) = account().and_then(|account| session_pipe(&account)) else { return false };
    // SAFETY: `name` outlives the call.
    unsafe { WaitNamedPipeW(&name, 1) }.as_bool()
        || open_failure(windows::core::Error::from_thread().code()) == AskError::Busy
}

fn instance(user: &str, session: u32) -> Option<u128> {
    if !wire::user_ok(user) {
        return None;
    }
    let path = format!(r"{user}\{}\{}", wire::PIPE_PARENT, wire::pipe_key(session));
    let mut buf = [0u16; 33];
    let mut size = std::mem::size_of_val(&buf) as u32;
    // SAFETY: the buffer holds 32 hex digits and a terminator, size is in bytes.
    unsafe {
        RegGetValueW(
            HKEY_USERS,
            &HSTRING::from(path),
            &HSTRING::from(wire::PIPE_VALUE),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let value = String::from_utf16(&buf[..32]).ok()?;
    u128::from_str_radix(&value, 16).ok()
}

/// Asks this session's NectarLink to unlock `user` (a security identifier). The
/// returned password is UTF-8: wipe it after use.
pub fn ask(user: &str, from_phone: bool) -> Result<(Status, Vec<u8>), AskError> {
    let request = if from_phone { wire::phone_request(user) } else { wire::request(user) };
    exchange(&account()?, &request.ok_or(AskError::Broken)?, wire::ANSWER_TIMEOUT_MS, 2_000)
}

/// Whether a phone asks to unlock. Asked about three times a second, so the
/// caller looks up the `account` once: on a work PC away from its domain that
/// can be slow.
pub fn phone_request_waiting(account: &Account) -> Result<bool, AskError> {
    exchange(account, wire::PEEK_PHONE_REQUEST, 500, 20).map(|(status, mut body)| {
        wire::wipe(&mut body);
        status == Status::Ready
    })
}

fn exchange(
    account: &Account,
    request: &[u8],
    timeout: u32,
    connect_timeout: u32,
) -> Result<(Status, Vec<u8>), AskError> {
    let pipe = connect(account, connect_timeout)?;
    // SAFETY (both closures): `request` and `answer` outlive the operations,
    // which `overlapped` waits for (or cancels and waits for) before returning.
    overlapped(pipe.0, timeout.min(5_000), |ov| unsafe { WriteFile(pipe.0, Some(request), None, Some(ov)) })?;
    let mut answer = vec![0u8; 1 + 4 + wire::MAX_PASSWORD];
    let read =
        overlapped(pipe.0, timeout, |ov| unsafe { ReadFile(pipe.0, Some(&mut answer), None, Some(ov)) });
    let result = match read {
        Ok(n) => wire::parse_answer(&answer[..n as usize]).ok_or(AskError::Broken),
        Err(e) => Err(e),
    };
    wire::wipe(&mut answer);
    result
}

/// Tells this session's NectarLink that Windows refused `user`'s password from
/// the phone, so it stops offering one that no longer works.
pub fn tell_rejected(user: &str) -> Result<(), AskError> {
    let notice = wire::rejected(user).ok_or(AskError::Broken)?;
    let pipe = connect(&account()?, 2_000)?;
    // SAFETY: `notice` outlives the operation, which `overlapped` waits for.
    overlapped(pipe.0, 5_000, |ov| unsafe { WriteFile(pipe.0, Some(&notice), None, Some(ov)) })?;
    Ok(())
}

/// This session, and the account signed in to it.
#[derive(Clone)]
pub struct Account {
    session: u32,
    user: String,
}

/// Never prints whose account it is.
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Account")
    }
}

pub fn account() -> Result<Account, AskError> {
    let mut session = 0u32;
    // SAFETY: valid out pointer.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }
        .map_err(|_| AskError::Unchecked("this session"))?;
    let user = crate::session::signed_in_sid().ok_or(AskError::Unchecked("who is signed in"))?;
    Ok(Account { session, user })
}

/// The pipe `account`'s NectarLink serves now: another one after it restarts.
fn session_pipe(account: &Account) -> Result<HSTRING, AskError> {
    let instance = instance(&account.user, account.session).ok_or(AskError::NotRunning)?;
    Ok(HSTRING::from(wire::pipe_name(account.session, instance)))
}

/// Opens this session's unlock pipe, served by the NectarLink installed next to
/// this DLL and nothing else. Waits at most about `wait` ms for it to be free.
fn connect(account: &Account, wait: u32) -> Result<Handle, AskError> {
    let name = session_pipe(account)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(u64::from(wait));
    // The pipe has one instance, which the lock screen's own check for a request
    // from the phone also uses: another client can take it between the wait
    // and the open, so a busy pipe is waited for again until `deadline`.
    let pipe = loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now()).as_millis();
        // At least 1 ms: 0 would mean the server's default wait.
        let left = u32::try_from(left).unwrap_or(u32::MAX).max(1);
        // SAFETY: `name` outlives the call.
        if !unsafe { WaitNamedPipeW(&name, left) }.as_bool() {
            return Err(open_failure(windows::core::Error::from_thread().code()));
        }
        // SAFETY: opening a pipe by name; the handle is closed by `Handle`.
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
            Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() && std::time::Instant::now() < deadline => {}
            Err(e) => return Err(open_failure(e.code())),
        }
    };
    // Only NectarLink, installed next to this DLL and run by this session's
    // account in this session, gets asked.
    let mut server = 0u32;
    // SAFETY: `pipe` is a connected pipe client handle.
    unsafe { GetNamedPipeServerProcessId(pipe.0, &mut server) }
        .map_err(|_| AskError::Unchecked("the pipe's server"))?;
    trusted_server(server, account.session, &account.user).map_err(AskError::Untrusted)?;
    let mode = PIPE_READMODE_MESSAGE;
    // SAFETY: `pipe` is valid; `mode` outlives the call.
    unsafe { SetNamedPipeHandleState(pipe.0, Some(&mode), None, None) }.map_err(|_| AskError::Broken)?;
    Ok(pipe)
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
    fn only_this_sessions_installed_nectarlink_run_by_the_signed_in_user_is_trusted() {
        assert_eq!(judge(&ours(), 1, Some(IMAGE), USER), Ok(()));
        // SIDs are compared without case, as Windows does.
        assert_eq!(judge(&ours(), 1, Some(IMAGE), &USER.to_lowercase()), Ok(()));
        assert_eq!(judge(&ours(), 2, Some(IMAGE), USER), Err(Untrusted::Session));
        let elsewhere = Server { image: Some(r"c:\users\me\nectarlink-desktop.exe".into()), ..ours() };
        assert_eq!(judge(&elsewhere, 1, Some(IMAGE), USER), Err(Untrusted::Program));
        assert_eq!(judge(&ours(), 1, Some(IMAGE), "S-1-5-21-1-2-3-1002"), Err(Untrusted::Account));
    }

    #[test]
    fn whatever_windows_wont_say_fails_its_check() {
        assert_eq!(judge(&Server { session: None, ..ours() }, 1, Some(IMAGE), USER), Err(Untrusted::Session));
        assert_eq!(judge(&Server { image: None, ..ours() }, 1, Some(IMAGE), USER), Err(Untrusted::Program));
        assert_eq!(judge(&ours(), 1, None, USER), Err(Untrusted::Program));
        assert_eq!(judge(&Server { user: None, ..ours() }, 1, Some(IMAGE), USER), Err(Untrusted::Account));
        // The first failing check is the one named.
        let nothing = Server { session: Some(1), image: None, user: None };
        assert_eq!(judge(&nothing, 1, Some(IMAGE), USER), Err(Untrusted::Program));
    }

    #[test]
    fn a_missing_pipe_is_not_running_and_a_busy_one_is_busy() {
        assert_eq!(open_failure(ERROR_FILE_NOT_FOUND.to_hresult()), AskError::NotRunning);
        assert_eq!(open_failure(ERROR_PIPE_BUSY.to_hresult()), AskError::Busy);
        assert_eq!(open_failure(ERROR_SEM_TIMEOUT.to_hresult()), AskError::Busy);
        let denied = windows::Win32::Foundation::ERROR_ACCESS_DENIED.to_hresult();
        assert_eq!(open_failure(denied), AskError::CantOpen(denied));
    }

    #[test]
    fn the_event_log_line_names_the_step_and_no_account() {
        let line = AskError::Untrusted(Untrusted::Account).to_string();
        assert!(line.contains("another account") && !line.contains("S-1-"), "{line}");
        let denied = windows::Win32::Foundation::ERROR_ACCESS_DENIED.to_hresult();
        assert_eq!(AskError::CantOpen(denied).to_string(), "couldn't open the unlock pipe: 0x80070005");
    }
}
