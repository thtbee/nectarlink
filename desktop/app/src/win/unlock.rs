// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Unlock this PC with the phone (docs/adr/0009-unlock-with-phone.md), the app's
//! half on Windows:
//!
//! - registers the credential provider (`nectarlink_credprov.dll`, next to the
//!   app in Program Files) when the user turns it on, with one administrator
//!   prompt, and removes it when it's off;
//! - serves the unlock pipe the provider asks on: only SYSTEM can open it, only
//!   LogonUI in this session is answered, and only while the session is locked;
//! - enrolls the signed-in Windows user with a phone, after checking the
//!   password with Windows.

#![allow(unsafe_code)]

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{
    DeviceId, Error,
    unlock::{FromPhoneRefusal, Secret},
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_LOGON_FAILURE, ERROR_OPERATION_ABORTED,
            ERROR_PATH_NOT_FOUND, ERROR_PIPE_CONNECTED, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree,
        },
        Security::{
            Authentication::Identity::{
                EXTENDED_NAME_FORMAT, GetUserNameExW, NameDisplay, NameSamCompatible,
            },
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            GetTokenInformation, IsWellKnownSid, LOGON32_LOGON_INTERACTIVE, LOGON32_LOGON_NETWORK,
            LOGON32_PROVIDER_DEFAULT, LogonUserW, PSECURITY_DESCRIPTOR, RevertToSelf, SECURITY_ATTRIBUTES,
            TOKEN_QUERY, TOKEN_USER, TokenUser, WinLocalSystemSid,
        },
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
        },
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            IO::CancelSynchronousIo,
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
                GetNamedPipeClientSessionId, ImpersonateNamedPipeClient, PIPE_READMODE_MESSAGE,
                PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
            },
            Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_CREATE_KEY_DISPOSITION,
                REG_CREATED_NEW_KEY, REG_DWORD, REG_EXPAND_SZ, REG_OPEN_CREATE_OPTIONS,
                REG_OPTION_NON_VOLATILE, REG_OPTION_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW,
                RegDeleteTreeW, RegSetValueExW,
            },
            RemoteDesktop::{
                ProcessIdToSessionId, WTS_CURRENT_SERVER_HANDLE, WTS_INFO_CLASS, WTSDomainName,
                WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSUserName,
            },
            Threading::{
                GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, OpenProcessToken, OpenThreadToken,
            },
        },
    },
    core::{HSTRING, PCWSTR, PWSTR},
};
use wire::CLSID_TEXT;

/// The unlock pipe's messages, shared with the credential provider by source.
#[path = "../../../credprov/src/wire.rs"]
#[allow(dead_code)]
mod wire;

/// The password sealed so only SYSTEM can open it, shared with the credential
/// provider by source.
#[path = "../../../credprov/src/system_seal.rs"]
mod system_seal;

/// Where registering publishes the machine key's public half, under the provider's
/// class key (so removing the provider removes it too).
const PUBLIC_KEY_VALUE: &str = "UnlockKey";
/// Application event log source for `nectarlink_credprov.dll`'s `%1` message table.
const EVENT_LOG_KEY: &str = r"SYSTEM\CurrentControlSet\Services\EventLog\Application\NectarLink Unlock";
/// `EVENTLOG_ERROR_TYPE | EVENTLOG_WARNING_TYPE | EVENTLOG_INFORMATION_TYPE`.
const EVENT_LOG_TYPES_SUPPORTED: u32 = 7;

pub const REGISTER_ARG: &str = "--register-unlock";
pub const UNREGISTER_ARG: &str = "--unregister-unlock";

mod account;
mod first_unlock;
mod machine_key;
mod pipe;
mod session;
mod setup;

pub use account::*;
use first_unlock::*;
use machine_key::*;
pub use pipe::*;
pub use session::*;
pub use setup::*;

const CLASSES: &str = r"SOFTWARE\Classes\CLSID";
const PROVIDERS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Authentication\Credential Providers";
/// `WTS_SESSIONSTATE_LOCK` in `WTSINFOEX_LEVEL1_W::SessionFlags`.
const SESSION_LOCKED: i32 = 0;
/// `WTS_SESSIONSTATE_UNLOCK` in `WTSINFOEX_LEVEL1_W::SessionFlags`.
const SESSION_UNLOCKED: i32 = 1;

/// A local, paired phone requested a fresh biometric prompt. No credential is held here.
static PHONE_REQUEST: Mutex<Option<(DeviceId, Instant)>> = Mutex::new(None);

/// Each start brings the lock screen's tiles up anew, and with them an empty
/// password field: this many unlocks phones may start within [`STARTS_WITHIN`]
/// without one that works.
const MAX_STARTS: usize = 3;
const STARTS_WITHIN: Duration = Duration::from_secs(5 * 60);
/// When phones started an unlock, since one last worked.
static PHONE_STARTS: Mutex<Vec<Instant>> = Mutex::new(Vec::new());

/// Notes a start `now`, or says that there were too many.
fn may_start(starts: &mut Vec<Instant>, now: Instant) -> bool {
    starts.retain(|at| now.saturating_duration_since(*at) < STARTS_WITHIN);
    if starts.len() >= MAX_STARTS {
        return false;
    }
    starts.push(now);
    true
}

/// A phone unlocked this PC: its next starts count from none.
fn forget_starts() {
    PHONE_STARTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn phone_request_ready(session: u32) -> bool {
    UNLOCKED_SINCE_START.load(Ordering::SeqCst) && session_locked(session)
}

/// A local, paired phone asks to unlock: notes the request for the lock
/// screen, or says which check failed. The checks are those of
/// [`phone_request_ready`] and [`requested_phone`], plus this phone being
/// enrolled, no other request waiting, and not too many of them.
pub(crate) fn request_from_phone(phone: DeviceId) -> Result<(), FromPhoneRefusal> {
    let state = this_session().map(|session| session_info(session).0);
    from_phone_check(
        state,
        enrolled_with(phone),
        SERVING.load(Ordering::SeqCst),
        UNLOCKED_SINCE_START.load(Ordering::SeqCst),
    )?;
    let Ok(mut request) = PHONE_REQUEST.lock() else { return Err(FromPhoneRefusal::NotReady) };
    let now = Instant::now();
    if request.is_some_and(|(_, expires)| now < expires) {
        return Err(FromPhoneRefusal::Busy);
    }
    let locked_out = crate::core_host::node().is_some_and(|node| node.unlock_locked_out());
    let mut starts = PHONE_STARTS.lock().unwrap_or_else(|e| e.into_inner());
    if locked_out || !may_start(&mut starts, now) {
        tracing::info!(locked_out, "unlock: a phone asks too often");
        return Err(FromPhoneRefusal::NotReady);
    }
    *request = Some((phone, now + Duration::from_secs(10)));
    Ok(())
}

/// Which check a phone's request fails, in the order that tells the user the
/// most: no point typing the password on a PC that isn't locked, or one that
/// isn't set up for this phone. Every check must pass for `Ok`; a session
/// Windows says nothing about is never taken as locked.
fn from_phone_check(
    state: Option<SessionState>,
    enrolled: bool,
    serving: bool,
    unlocked_since_start: bool,
) -> Result<(), FromPhoneRefusal> {
    match state {
        None | Some(SessionState::Unknown) => Err(FromPhoneRefusal::NotReady),
        Some(SessionState::Unlocked) => Err(FromPhoneRefusal::NotLocked),
        Some(SessionState::Locked) if !enrolled => Err(FromPhoneRefusal::NotEnrolled),
        Some(SessionState::Locked) if !serving => Err(FromPhoneRefusal::NotReady),
        Some(SessionState::Locked) if !unlocked_since_start => Err(FromPhoneRefusal::PasswordFirst),
        Some(SessionState::Locked) => Ok(()),
    }
}

fn requested_phone(session: u32, take: bool) -> Option<DeviceId> {
    let mut request = PHONE_REQUEST.lock().ok()?;
    if !phone_request_ready(session) || request.is_some_and(|(_, expires)| Instant::now() >= expires) {
        *request = None;
    }
    let (phone, _) = (*request)?;
    if take {
        *request = None;
    }
    Some(phone)
}

static SERVING: AtomicBool = AtomicBool::new(false);

// ---- Enrolling ----

/// How setting up with a phone ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enrolled {
    Done,
    WrongPassword,
    Declined,
    PhoneAway,
    /// The phone has it off for this PC.
    PhoneCant,
    /// The phone can't keep keys behind a strong biometric (Android 11+ and a
    /// Class 3 fingerprint or face), so it doesn't offer it (#578).
    NoBiometric,
    /// The sign-in part and its key are gone from Windows, as after another account turned
    /// its unlock off: turning the switch off and on puts them back.
    NotRegistered,
    Failed,
}

/// Sets up the signed-in Windows user to unlock with `phone`: checks the
/// password with Windows, then the phone's owner agrees on the phone.
pub async fn enroll(phone: DeviceId, password: String) -> Enrolled {
    let mut bytes = password.into_bytes();
    let copy = bytes.clone();
    let checked = tokio::task::spawn_blocking(move || {
        let mut copy = copy;
        let result = std::str::from_utf8(&copy).map_err(|e| e.to_string()).and_then(password_ok);
        wire::wipe(&mut copy);
        result
    })
    .await;
    if matches!(checked, Ok(Ok(false))) {
        wire::wipe(&mut bytes);
        return Enrolled::WrongPassword;
    }
    if let Ok(Err(e)) = checked {
        tracing::warn!(error = %e, "couldn't check the Windows password here");
    }
    let (Some(node), Some(sid)) = (crate::core_host::node(), current_user_sid()) else {
        wire::wipe(&mut bytes);
        return Enrolled::Failed;
    };
    // Sealed so only SYSTEM (the credential provider) can open it: from here on
    // this app only ever holds that, never the password.
    let Some(public) = machine_public_key() else {
        wire::wipe(&mut bytes);
        tracing::warn!("no unlock key; turn it on again");
        return Enrolled::NotRegistered;
    };
    let sealed = system_seal::seal(&public, &sid, &bytes);
    wire::wipe(&mut bytes);
    let secret = match sealed {
        Ok(sealed) => Secret::new(sealed),
        Err(e) => {
            tracing::warn!(error = %e, "couldn't seal the unlock password");
            return Enrolled::Failed;
        }
    };
    let name: String = current_user_name().chars().filter(|c| !c.is_control()).take(60).collect();
    match node.unlock_enroll(phone, &sid, if name.is_empty() { "Windows" } else { &name }, secret).await {
        Ok(()) => {
            // The lock screen offers the tile from now on.
            serve();
            Enrolled::Done
        }
        Err(Error::Denied) => Enrolled::Declined,
        Err(Error::Offline | Error::Timeout) => Enrolled::PhoneAway,
        // Off on the phone, or the phone doesn't offer it at all.
        Err(Error::Unsupported) if !node.peer_offers(phone, nectarlink_core::unlock::KEY) => {
            Enrolled::NoBiometric
        }
        Err(Error::Unsupported) => Enrolled::PhoneCant,
        Err(_) => Enrolled::Failed,
    }
}

/// Whether the signed-in user is set up to unlock with any phone.
fn enrolled_with_any() -> bool {
    let Some(node) = crate::core_host::node() else { return false };
    node.paired_devices().unwrap_or_default().iter().any(|d| enrolled_with(d.id))
}

/// Whether the signed-in user is set up to unlock with `phone`.
pub fn enrolled_with(phone: DeviceId) -> bool {
    let (Some(node), Some(sid)) = (crate::core_host::node(), current_user_sid()) else { return false };
    node.unlock_users(phone).is_ok_and(|users| users.iter().any(|(s, _)| *s == sid))
}

#[cfg(test)]
mod tests;
