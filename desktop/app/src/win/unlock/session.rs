// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub(super) fn this_session() -> Option<u32> {
    let mut session = 0;
    // SAFETY: valid out pointer.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }.ok()?;
    Some(session)
}

/// What Windows says about a session's lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SessionState {
    Locked,
    Unlocked,
    /// Windows didn't say (the call failed, or `WTS_SESSIONSTATE_UNKNOWN`).
    Unknown,
}

/// A session's lock state and logon time (a FILETIME, 0 when Windows has none).
pub(super) fn session_info(session: u32) -> (SessionState, i64) {
    let mut info = PWSTR::null();
    let mut len = 0u32;
    // SAFETY: Windows allocates `info`, freed with WTSFreeMemory below.
    if unsafe {
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            session,
            WTSSessionInfoEx,
            &mut info,
            &mut len,
        )
    }
    .is_err()
    {
        return (SessionState::Unknown, 0);
    }
    let level1 = if (len as usize) >= std::mem::size_of::<WTSINFOEXW>() {
        // SAFETY: Windows filled `info` with a WTSINFOEXW of at least that size.
        let ex = unsafe { std::ptr::read_unaligned(info.0.cast::<WTSINFOEXW>()) };
        // SAFETY: level 1 is the only level Windows returns; its fields are plain
        // integers, valid for any bytes, and kept only when the level says 1.
        (ex.Level == 1).then_some(unsafe { ex.Data.WTSInfoExLevel1 })
    } else {
        None
    };
    // SAFETY: allocated by WTSQuerySessionInformationW.
    unsafe { WTSFreeMemory(info.0.cast()) };
    let Some(level1) = level1 else {
        return (SessionState::Unknown, 0);
    };
    let state = match level1.SessionFlags {
        SESSION_LOCKED => SessionState::Locked,
        SESSION_UNLOCKED => SessionState::Unlocked,
        _ => SessionState::Unknown,
    };
    (state, level1.LogonTime)
}

/// One of a session's strings, such as its user's name.
fn session_string(session: u32, class: WTS_INFO_CLASS) -> Option<String> {
    let mut buf = PWSTR::null();
    let mut len = 0u32;
    // SAFETY: Windows allocates `buf`, freed with WTSFreeMemory below.
    unsafe {
        WTSQuerySessionInformationW(Some(WTS_CURRENT_SERVER_HANDLE), session, class, &mut buf, &mut len)
    }
    .ok()?;
    // SAFETY: a NUL-terminated string Windows returned.
    let s = unsafe { buf.to_string() }.ok();
    // SAFETY: allocated by WTSQuerySessionInformationW.
    unsafe { WTSFreeMemory(buf.0.cast()) };
    s.filter(|s| !s.is_empty())
}

/// `DOMAIN\user` of the account signed in to `session`, the account the lock
/// screen's tile is for.
pub(super) fn session_account(session: u32) -> Option<String> {
    let user = session_string(session, WTSUserName)?;
    Some(match session_string(session, WTSDomainName) {
        Some(domain) => format!(r"{domain}\{user}"),
        None => user,
    })
}

/// Whether two `DOMAIN\user` names are the same account, as Windows compares
/// them (without case).
pub(super) fn same_account(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

pub(super) fn session_locked(session: u32) -> bool {
    session_info(session).0 == SessionState::Locked
}

/// This app's own session: `Some(true)` locked, `Some(false)` unlocked,
/// `None` when Windows doesn't say (#1160).
pub fn this_session_lock_state() -> Option<bool> {
    match session_info(this_session()?).0 {
        SessionState::Locked => Some(true),
        SessionState::Unlocked => Some(false),
        SessionState::Unknown => None,
    }
}

/// Whether Windows says this app's own session is locked: the lock screen,
/// rather than a UAC prompt, holds the secure desktop.
pub fn this_session_locked() -> bool {
    this_session().is_some_and(session_locked)
}

/// Whether the pipe's client is LogonUI in `session`: running as SYSTEM (as
/// the pipe's ACL already demands), in this session, from `logonui.exe`. This
/// app runs as the user, so it can't open LogonUI's process to read its path;
/// it reads the client's token while impersonating it at identification level
/// (all the credential provider allows) instead. Call after reading from the
/// pipe: Windows impersonates a client only once it has written.
///
/// The lock screen asks three times a second whether a phone wants to unlock.
/// For that (`only_looks`), a process that was LogonUI seconds ago still is:
/// finding its name takes a list of every process on the PC.
pub(super) fn is_logonui(pipe: HANDLE, pid: u32, session: u32, only_looks: bool) -> bool {
    // From the pipe, not the process: asking for a SYSTEM process's session
    // needs a handle to it, which this app can't have.
    let mut their_session = u32::MAX;
    // SAFETY: a connected server handle and a valid out pointer.
    if unsafe { GetNamedPipeClientSessionId(pipe, &mut their_session) }.is_err() || their_session != session {
        tracing::warn!("unlock pipe: the caller is in another session");
        return false;
    }
    if !client_is_system(pipe) {
        tracing::warn!("unlock pipe: the caller isn't SYSTEM");
        return false;
    }
    let mut known = KNOWN_LOGONUI.lock().unwrap_or_else(|e| e.into_inner());
    if only_looks && known.is_some_and(|(id, at)| id == pid && at.elapsed() < KNOWN_FOR) {
        return true;
    }
    *known = None;
    if !process_name(pid).is_some_and(|name| name.eq_ignore_ascii_case("logonui.exe")) {
        tracing::warn!("unlock pipe: the caller isn't LogonUI");
        return false;
    }
    *known = Some((pid, Instant::now()));
    true
}

/// The process last found to be LogonUI, and when.
static KNOWN_LOGONUI: Mutex<Option<(u32, Instant)>> = Mutex::new(None);
const KNOWN_FOR: Duration = Duration::from_secs(10);

/// Whether the pipe's client runs as SYSTEM.
fn client_is_system(pipe: HANDLE) -> bool {
    // SAFETY: a connected pipe the client has written to; reverted below.
    if unsafe { ImpersonateNamedPipeClient(pipe) }.is_err() {
        return false;
    }
    let mut token = HANDLE::default();
    // SAFETY: this thread's impersonation token, read as the app itself.
    let opened = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut token) };
    // SAFETY: ends the impersonation started above, whatever happened.
    let reverted = unsafe { RevertToSelf() };
    if reverted.is_err() {
        // Never carry on as someone else.
        std::process::abort();
    }
    if opened.is_err() {
        return false;
    }
    let mut buf = [0u8; 256];
    let mut len = 0u32;
    // SAFETY: `buf` is large enough for a TOKEN_USER and its SID.
    let read = unsafe {
        GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), buf.len() as u32, &mut len)
    };
    // SAFETY: opened above.
    let _ = unsafe { CloseHandle(token) };
    if read.is_err() {
        return false;
    }
    // SAFETY: Windows filled `buf` with a TOKEN_USER.
    let user = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast::<TOKEN_USER>()) };
    // SAFETY: the SID points into `buf`, still alive.
    unsafe { IsWellKnownSid(user.User.Sid, WinLocalSystemSid) }.as_bool()
}

/// The file name of process `pid`'s program, without opening the process.
fn process_name(pid: u32) -> Option<String> {
    // SAFETY: a snapshot handle, closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let mut entry =
        PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut name = None;
    // SAFETY: `entry` is a valid, sized PROCESSENTRY32W.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    while more {
        if entry.th32ProcessID == pid {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            name = Some(String::from_utf16_lossy(&entry.szExeFile[..len]));
            break;
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    // SAFETY: opened above.
    let _ = unsafe { CloseHandle(snapshot) };
    name
}
