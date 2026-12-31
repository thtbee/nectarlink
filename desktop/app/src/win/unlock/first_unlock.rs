// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use nectarlink_desktop_logic::first_unlock::{LOOK_EVERY, SteadyUnlock};

use super::*;

/// Whether this session has been unlocked, or was unlocked, since NectarLink started.
/// Windows can sign in by itself after an update and lock the session ("use my
/// sign-in info to finish setting up"); then nobody has typed the password since
/// the restart, and the phone mustn't stand in for it (ADR 0009: a restart always
/// asks for the real password).
pub(super) static UNLOCKED_SINCE_START: AtomicBool = AtomicBool::new(false);

/// Watches the session until it has stayed unlocked for 30 seconds in a row
/// ([`SteadyUnlock`]), then notes it. Right after Windows signed in by itself it
/// says "unlocked" for a moment before it locks, so one look doesn't count. Only
/// Windows saying "unlocked" does: a session whose state can't be read is
/// treated as locked.
///
/// A NectarLink restart inside the same Windows logon (an update installed
/// while the PC was locked, a crash) isn't a Windows restart, so a logon that
/// was already unlocked is noted in [`LOGON_MARKER`] and taken as unlocked again.
pub(super) fn watch_first_unlock(session: u32, user: &str) {
    if UNLOCKED_SINCE_START.load(Ordering::SeqCst) {
        return;
    }
    // One watcher is enough: the pipe starting over while the session stays
    // locked mustn't add another each time (#1222).
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    struct Watching;
    impl Drop for Watching {
        fn drop(&mut self) {
            WATCHING.store(false, Ordering::SeqCst);
        }
    }
    let watching = Watching;
    let (state, logon) = session_info(session);
    tracing::info!(?state, signed_in_seconds = seconds_since(logon), "unlock: the session at first");
    if state != SessionState::Unknown && same_logon_as_before(session, logon, user) {
        return;
    }
    let user = user.to_owned();
    let mut looked = state != SessionState::Unknown;
    let mut steady = SteadyUnlock::default();
    steady.look(unlocked_logon(state, logon));
    let _ = std::thread::Builder::new().name("unlock-first".into()).spawn(move || {
        // Ends the watch however the thread ends, or with the closure if it never starts.
        let _watching = watching;
        loop {
            std::thread::sleep(LOOK_EVERY);
            let (state, logon) = session_info(session);
            // Windows couldn't say at first: look for the note once it can.
            if state != SessionState::Unknown && !looked {
                looked = true;
                if same_logon_as_before(session, logon, &user) {
                    return;
                }
            }
            if steady.look(unlocked_logon(state, logon)) {
                return unlocked(session, logon, &user);
            }
        }
    });
}

/// The logon time of a session Windows positively says is unlocked.
pub(super) fn unlocked_logon(state: SessionState, logon: i64) -> Option<i64> {
    (state == SessionState::Unlocked).then_some(logon)
}

/// Seconds since `logon`, a FILETIME; `None` without one, or for one ahead of the clock.
fn seconds_since(logon: i64) -> Option<u64> {
    /// 1601-01-01 to 1970-01-01.
    const UNIX_EPOCH_SECONDS: u64 = 11_644_473_600;
    let signed_in = u64::try_from(logon).ok().filter(|t| *t > 0)? / 10_000_000;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    (now + UNIX_EPOCH_SECONDS).checked_sub(signed_in)
}

/// Whether this session was unlocked earlier in the same logon, before
/// NectarLink restarted; if so, it counts as unlocked now.
fn same_logon_as_before(session: u32, logon: i64, user: &str) -> bool {
    if !read_marker().is_some_and(|marker| marker_accepted(&marker, session, logon, user)) {
        return false;
    }
    tracing::info!("unlock: same logon as before the restart");
    UNLOCKED_SINCE_START.store(true, Ordering::SeqCst);
    true
}

/// The session stayed unlocked: noted for this app and for this logon.
pub(super) fn unlocked(session: u32, logon: i64, user: &str) {
    UNLOCKED_SINCE_START.store(true, Ordering::SeqCst);
    if !should_record(SessionState::Unlocked, logon) {
        return;
    }
    let (parent, child, value) = LOGON_MARKER;
    if let Err(error) =
        write_volatile(HKEY_CURRENT_USER, parent, child, value, &marker_text(session, logon, user))
    {
        tracing::warn!(%error, "unlock: couldn't note this logon as unlocked");
    }
}

/// Where an unlocked logon is noted, under `HKEY_CURRENT_USER`: a key, a
/// volatile key under it (gone at sign-out and at a restart, with nothing to
/// clean up) and the value. The app runs as a plain Win32 app even with its
/// package identity, so this is the user's real registry.
const LOGON_MARKER: (&str, &str, &str) = (r"Software\Nectarlink", "Volatile", "UnlockedLogon");

/// Only a positive "unlocked" with a real logon time is noted: an error or an
/// unknown state must not turn the password-first rule off for a whole logon.
pub(super) fn should_record(state: SessionState, logon: i64) -> bool {
    state == SessionState::Unlocked && logon > 0
}

/// The note for an unlocked logon: the session, its logon time and the user's
/// SID. No secret: no password, key or token.
pub(super) fn marker_text(session: u32, logon: i64, user: &str) -> String {
    format!("v1;{session};{logon};{user}")
}

/// Whether `marker` says this exact logon (session, logon time and user) was
/// unlocked. Anything else, another format included, doesn't count.
pub(super) fn marker_accepted(marker: &str, session: u32, logon: i64, user: &str) -> bool {
    logon > 0 && !user.is_empty() && marker == marker_text(session, logon, user)
}

fn read_marker() -> Option<String> {
    let (parent, child, value) = LOGON_MARKER;
    crate::platform::reg_string(HKEY_CURRENT_USER, &format!(r"{parent}\{child}"), value)
}

/// Sets `value` to `data` in `root\parent\child`, where `child` is a volatile
/// key. `REG_OPTION_VOLATILE` is ignored for a key that already exists, which
/// may not be volatile, so an existing one is deleted and made again.
pub(super) fn write_volatile(
    root: HKEY,
    parent: &str,
    child: &str,
    value: &str,
    data: &str,
) -> Result<(), String> {
    // The parent is a normal key: a volatile one can't hold normal keys.
    let (parent_key, _) = create_key(root, parent, REG_OPTION_NON_VOLATILE)?;
    let result = (|| {
        let (mut key, disposition) = create_key(parent_key, child, REG_OPTION_VOLATILE)?;
        if disposition != REG_CREATED_NEW_KEY {
            close_key(key);
            // SAFETY: a live key handle and a valid wide string.
            let status = unsafe { RegDeleteTreeW(parent_key, &HSTRING::from(child)) };
            if status != ERROR_SUCCESS {
                return Err(format!("RegDeleteTreeW({child}) failed: {}", status.0));
            }
            let (again, disposition) = create_key(parent_key, child, REG_OPTION_VOLATILE)?;
            if disposition != REG_CREATED_NEW_KEY {
                close_key(again);
                return Err(format!("{child} came back before it could be made volatile"));
            }
            key = again;
        }
        let mut wide: Vec<u16> = data.encode_utf16().collect();
        wide.push(0);
        // SAFETY: `wide` outlives the call; the byte view covers exactly it.
        let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
        // SAFETY: a live key handle, a valid name and a REG_SZ buffer.
        let status = unsafe { RegSetValueExW(key, &HSTRING::from(value), Some(0), REG_SZ, Some(bytes)) };
        close_key(key);
        if status != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW({value}) failed: {}", status.0));
        }
        Ok(())
    })();
    close_key(parent_key);
    result
}

pub(super) fn create_key(
    root: HKEY,
    subkey: &str,
    options: REG_OPEN_CREATE_OPTIONS,
) -> Result<(HKEY, REG_CREATE_KEY_DISPOSITION), String> {
    let mut key = HKEY::default();
    let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
    // SAFETY: valid out pointers; the caller closes the key.
    let status = unsafe {
        RegCreateKeyExW(
            root,
            &HSTRING::from(subkey),
            Some(0),
            PCWSTR::null(),
            options,
            KEY_WRITE,
            None,
            &mut key,
            Some(&mut disposition),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegCreateKeyExW({subkey}) failed: {}", status.0));
    }
    Ok((key, disposition))
}

pub(super) fn close_key(key: HKEY) {
    // SAFETY: a key from create_key, closed once.
    let _ = unsafe { RegCloseKey(key) };
}
