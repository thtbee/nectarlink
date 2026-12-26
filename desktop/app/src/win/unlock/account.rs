// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Who is signed in ----

/// The signed-in user's security identifier.
pub fn current_user_sid() -> Option<String> {
    let mut token = HANDLE::default();
    // SAFETY: this process's pseudo handle; the token is closed below.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.ok()?;
    let mut buf = vec![0u8; 256];
    let mut len = 0u32;
    // SAFETY: `buf` has `buf.len()` bytes.
    let ok = unsafe {
        GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), buf.len() as u32, &mut len)
    };
    // SAFETY: opened above, closed once.
    let _ = unsafe { CloseHandle(token) };
    ok.ok()?;
    // SAFETY: GetTokenInformation filled `buf` with a TOKEN_USER.
    let user = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast::<TOKEN_USER>()) };
    let mut text = PWSTR::null();
    // SAFETY: the SID points into `buf`, still alive; `text` is freed below.
    unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) }.ok()?;
    // SAFETY: a valid string from ConvertSidToStringSidW.
    let sid = unsafe { text.to_string() }.ok();
    // SAFETY: allocated by ConvertSidToStringSidW with LocalAlloc.
    unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    sid
}

pub(super) fn user_name(format: EXTENDED_NAME_FORMAT) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` and `len` describe a valid buffer.
    (unsafe { GetUserNameExW(format, Some(PWSTR(buf.as_mut_ptr())), &mut len) } != 0).then_some(())?;
    Some(String::from_utf16_lossy(&buf[..len as usize])).filter(|s| !s.is_empty())
}

/// The name the phone shows: the account's display name, or `PC\user`.
pub fn current_user_name() -> String {
    user_name(NameDisplay)
        .or_else(|| user_name(NameSamCompatible))
        .or_else(|| std::env::var("USERNAME").ok())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LogonOutcome {
    Success,
    WrongPassword,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PasswordVerdict {
    Accepted,
    Rejected,
    Unknown,
}

/// What a set of logon attempts says about a password. A Microsoft account's
/// password can be refused for a network logon yet accepted for an interactive
/// one, so one `ERROR_LOGON_FAILURE` is not enough to call it wrong.
pub(super) fn password_verdict(outcomes: &[LogonOutcome]) -> PasswordVerdict {
    let mut wrong = false;
    let mut unavailable = false;
    for outcome in outcomes {
        match outcome {
            LogonOutcome::Success => return PasswordVerdict::Accepted,
            LogonOutcome::WrongPassword => wrong = true,
            LogonOutcome::Unavailable => unavailable = true,
        }
    }
    if wrong && !unavailable { PasswordVerdict::Rejected } else { PasswordVerdict::Unknown }
}

/// Checks `password` with Windows for the signed-in user. `Ok(false)` when
/// it's wrong; `Err` when Windows couldn't say (the lock screen will).
pub fn password_ok(password: &str) -> Result<bool, String> {
    let qualified = user_name(NameSamCompatible).ok_or("can't tell who's signed in")?;
    let (domain, user) = wire::split_qualified(&qualified);
    let (domain, user) = (HSTRING::from(domain), HSTRING::from(user));
    let mut wide = Vec::with_capacity(password.len() + 1);
    wide.extend(password.encode_utf16());
    wide.push(0);
    let mut last = String::new();
    let mut outcomes = Vec::new();
    // A network check first (no session made); Microsoft accounts may only take
    // an interactive one.
    for kind in [LOGON32_LOGON_NETWORK, LOGON32_LOGON_INTERACTIVE] {
        let mut token = HANDLE::default();
        // SAFETY: NUL-terminated strings that outlive the call; the token is closed.
        let result = unsafe {
            LogonUserW(&user, &domain, PCWSTR(wide.as_ptr()), kind, LOGON32_PROVIDER_DEFAULT, &mut token)
        };
        match result {
            Ok(()) => {
                // SAFETY: a token LogonUserW returned.
                let _ = unsafe { CloseHandle(token) };
                outcomes.push(LogonOutcome::Success);
                break;
            }
            Err(e) if e.code() == ERROR_LOGON_FAILURE.to_hresult() => {
                outcomes.push(LogonOutcome::WrongPassword);
            }
            Err(e) => {
                last = e.message();
                outcomes.push(LogonOutcome::Unavailable);
            }
        }
    }
    wire::wipe_u16(&mut wide);
    match password_verdict(&outcomes) {
        PasswordVerdict::Accepted => Ok(true),
        PasswordVerdict::Rejected => Ok(false),
        PasswordVerdict::Unknown => Err(last),
    }
}
