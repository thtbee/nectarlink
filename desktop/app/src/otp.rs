// SPDX-License-Identifier: GPL-3.0-or-later
//! One-time codes from the phone, on this PC (Discussion #744): a code copied
//! automatically comes off the clipboard again once it has had its use, and a
//! shortcut types the newest one into the field in use, without the clipboard.
//!
//! Codes are secrets: nothing here logs one.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// How long after it arrived the shortcut still types a code.
pub const TYPE_WITHIN: Duration = Duration::from_secs(120);
/// How long a code copied automatically stays on the clipboard.
pub const CLEAR_AFTER: Duration = Duration::from_secs(45);

/// The newest code from the phone, and when it arrived.
static LATEST: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// Take an automatically copied code off the clipboard again (the setting).
static CLEAR_COPIED: AtomicBool = AtomicBool::new(true);
/// The shortcut that types the newest code is on (the setting).
static TYPE_SHORTCUT: AtomicBool = AtomicBool::new(false);
/// Counts the codes this PC put on the clipboard: a clear waits for its own
/// copy only, never for one that came after it.
static COPIES: AtomicU64 = AtomicU64::new(0);

pub fn set_clear_copied(on: bool) {
    CLEAR_COPIED.store(on, Ordering::Relaxed);
}

/// Turns the shortcut that types the newest code on or off, with its keys
/// (`"Ctrl+Alt+O"`). Only Windows registers it for now: elsewhere the
/// shortcut's keys are still down when typing starts, and nothing tells when
/// they're let go.
pub fn set_type_shortcut(on: bool, keys: &str) {
    let on = on && supported() && !keys.trim().is_empty();
    TYPE_SHORTCUT.store(on, Ordering::Relaxed);
    if !on {
        *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    #[cfg(windows)]
    crate::platform::tray::set_type_otp_hotkey(if on { keys } else { "" });
    #[cfg(not(windows))]
    let _ = keys;
}

/// Whether this PC can type a code with a shortcut.
pub const fn supported() -> bool {
    cfg!(windows)
}

/// Whether codes from texts are wanted even with automatic copying off.
pub fn shortcut_on() -> bool {
    TYPE_SHORTCUT.load(Ordering::Relaxed)
}

/// A one-time code arrived from the phone: kept for the shortcut, while it's on.
pub fn received(code: &str) {
    let code = code.trim();
    if code.is_empty() || !shortcut_on() {
        return;
    }
    *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = Some((code.to_owned(), Instant::now()));
}

/// The newest code, if it arrived within [`TYPE_WITHIN`] of `now`.
#[cfg_attr(not(windows), allow(dead_code))]
fn fresh(latest: Option<&(String, Instant)>, now: Instant) -> Option<String> {
    latest
        .filter(|(_, at)| now.checked_duration_since(*at).is_some_and(|age| age <= TYPE_WITHIN))
        .map(|(code, _)| code.clone())
}

/// This PC put `code` on the clipboard; `automatically` when no one asked.
/// `mark` stands for this copy (`clipboard::write_secret`), where the
/// clipboard can tell it from a later one.
/// A code copied automatically comes off again after [`CLEAR_AFTER`], if the
/// setting is on and nothing was copied since, not even the same code again.
/// Without a mark it stays: text alone can't tell our copy from the user's.
pub fn copied(code: &str, automatically: bool, mark: Option<u64>) {
    let copy = COPIES.fetch_add(1, Ordering::AcqRel) + 1;
    let Some(mark) = mark.filter(|_| automatically && CLEAR_COPIED.load(Ordering::Relaxed)) else {
        return;
    };
    let code = code.to_owned();
    *WAITING.lock().unwrap_or_else(|e| e.into_inner()) = Some((code.clone(), mark));
    crate::core_host::spawn(async move {
        tokio::time::sleep(CLEAR_AFTER).await;
        if !still_ours(copy, COPIES.load(Ordering::Acquire), CLEAR_COPIED.load(Ordering::Relaxed)) {
            return;
        }
        let _ =
            tokio::task::spawn_blocking(move || crate::platform::clipboard::clear_secret(&code, mark)).await;
    });
}

/// The last code copied automatically, until it's cleared or replaced.
static WAITING: Mutex<Option<(String, u64)>> = Mutex::new(None);

/// NectarLink is quitting: a code still waiting to come off the clipboard goes
/// now, unless something else was copied since.
pub fn clear_waiting() {
    let waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((code, mark)) = waiting.filter(|_| CLEAR_COPIED.load(Ordering::Relaxed)) {
        crate::platform::clipboard::clear_secret(&code, mark);
    }
}

/// Whether a clear waiting for copy number `copy` may go ahead: no code was
/// copied after it, and the setting is still on.
fn still_ours(copy: u64, latest_copy: u64, clear_on: bool) -> bool {
    clear_on && copy == latest_copy
}

/// The shortcut: types the newest code from the last two minutes into the
/// field in use, once the shortcut's own keys are let go. The clipboard
/// isn't touched.
#[cfg(windows)]
pub fn type_latest() {
    use crate::i18n::tr;
    /// How long the shortcut's keys may stay down before typing gives up.
    const LET_GO_WITHIN: Duration = Duration::from_secs(3);

    let latest = fresh(LATEST.lock().unwrap_or_else(|e| e.into_inner()).as_ref(), Instant::now());
    let Some(code) = latest else {
        return crate::bridge::app::show_message(tr!("Notifications", "No code from the last 2 minutes."));
    };
    let spawned = std::thread::Builder::new().name("type-otp".into()).spawn(move || {
        // Typed while Ctrl or Alt is still down, digits would be shortcuts of their own.
        if crate::platform::input::wait_for_modifiers_released(LET_GO_WITHIN) {
            crate::platform::input::type_text(&code);
        } else {
            crate::bridge::app::show_message(tr!(
                "Notifications",
                "Let go of the shortcut's keys to type the code."
            ));
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "can't type the code");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_typed_for_two_minutes_after_it_arrived() {
        let at = Instant::now();
        let latest = ("482913".to_owned(), at);
        assert_eq!(fresh(Some(&latest), at).as_deref(), Some("482913"));
        assert_eq!(fresh(Some(&latest), at + TYPE_WITHIN).as_deref(), Some("482913"));
        assert_eq!(fresh(Some(&latest), at + TYPE_WITHIN + Duration::from_millis(1)), None);
        assert_eq!(fresh(None, at), None);
    }

    #[test]
    fn a_clear_waits_only_for_its_own_copy() {
        assert!(still_ours(3, 3, true));
        assert!(!still_ours(3, 4, true), "a newer code was copied since");
        assert!(!still_ours(3, 3, false), "the setting went off meanwhile");
    }

    #[test]
    fn codes_are_cleared_after_45_seconds_and_typed_within_2_minutes() {
        assert_eq!(CLEAR_AFTER, Duration::from_secs(45));
        assert_eq!(TYPE_WITHIN, Duration::from_secs(120));
    }
}
