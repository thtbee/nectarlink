// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Windows' secure desktop (#1110). A User Account Control prompt, the
//! Ctrl+Alt+Del screen and the lock screen show on a desktop of their own
//! (Winlogon) that an app running as the user can neither capture nor send
//! input to. While it's up, sharing the screen holds its last picture and
//! tells the phone why, and the phone's taps and keys wait. Once the user's
//! own desktop is back, both pick up again by themselves.

#![allow(unsafe_code)]

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use windows::{
    Win32::{Foundation::E_ACCESSDENIED, Graphics::Dxgi::DXGI_ERROR_ACCESS_LOST},
    core::HRESULT,
};

/// Which desktop takes the PC's input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputDesktop {
    /// The user's own desktop, the one this app runs on.
    Default,
    /// Another desktop: Winlogon (a UAC prompt, Ctrl+Alt+Del, the lock screen)
    /// or one an app made. Nothing here can capture it or send input to it.
    Secure,
}

/// `ERROR_ACCESS_DENIED`: what opening the Winlogon desktop gives an app
/// running as the user.
const ERROR_ACCESS_DENIED: i32 = 5;

/// Whether there's a desktop that takes input at all. With another user in front, or
/// Remote Desktop disconnected, this session has none, and Windows can't open one.
#[derive(Debug)]
pub struct Openings {
    /// It could be opened once.
    worked: AtomicBool,
    /// It can't be now.
    none: AtomicBool,
}

impl Openings {
    /// Nothing opened yet.
    pub const fn new() -> Self {
        Self { worked: AtomicBool::new(false), none: AtomicBool::new(false) }
    }

    /// Notes what opening it said. On a PC where it never works that says nothing:
    /// keys can still be held there.
    fn note<T>(&self, opened: &Result<T, i32>) {
        let none = match opened {
            Ok(_) => {
                self.worked.store(true, Ordering::Relaxed);
                false
            }
            Err(ERROR_ACCESS_DENIED) => false,
            Err(_) => self.worked.load(Ordering::Relaxed),
        };
        self.none.store(none, Ordering::Relaxed);
    }

    /// Whether the last one failed though it had worked before.
    fn none(&self) -> bool {
        self.none.load(Ordering::Relaxed)
    }
}

impl Default for Openings {
    fn default() -> Self {
        Self::new()
    }
}

static OPENINGS: Openings = Openings::new();

/// Whether no desktop took input at the last [`input_desktop`]. That one answers
/// `Default` then, so that sharing the screen goes on.
pub fn no_input_desktop() -> bool {
    OPENINGS.none()
}

/// The desktop taking the PC's input now.
pub fn input_desktop() -> InputDesktop {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> isize;
        fn CloseDesktop(desktop: isize) -> i32;
        fn GetUserObjectInformationW(
            object: isize,
            index: i32,
            info: *mut std::ffi::c_void,
            length: u32,
            needed: *mut u32,
        ) -> i32;
    }
    const DESKTOP_READOBJECTS: u32 = 0x0001;
    const UOI_NAME: i32 = 2;
    // SAFETY: the handle is checked, used for one query into a buffer of the
    // size passed with it, and closed here.
    let opened = unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desktop == 0 {
            Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(0))
        } else {
            let mut name = [0u16; 64];
            let mut needed = 0u32;
            let read = GetUserObjectInformationW(
                desktop,
                UOI_NAME,
                name.as_mut_ptr().cast(),
                std::mem::size_of_val(&name) as u32,
                &mut needed,
            ) != 0;
            CloseDesktop(desktop);
            Ok(read.then(|| {
                let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
                String::from_utf16_lossy(&name[..len])
            }))
        }
    };
    OPENINGS.note(&opened);
    classify(opened)
}

/// What opening the input desktop said: its name (`None` when it couldn't
/// be read), or the Windows error. Only a clear answer counts as the secure
/// desktop; anything unclear keeps sharing as it always has.
fn classify(opened: Result<Option<String>, i32>) -> InputDesktop {
    match opened {
        Ok(Some(name)) if !name.eq_ignore_ascii_case("Default") => InputDesktop::Secure,
        Ok(_) => InputDesktop::Default,
        Err(ERROR_ACCESS_DENIED) => InputDesktop::Secure,
        Err(_) => InputDesktop::Default,
    }
}

/// Whether a desktop duplication error can come from a switch of desktop,
/// so the input desktop is worth a look before falling back to another way
/// of capturing: a switch loses the duplication (`DXGI_ERROR_ACCESS_LOST`),
/// and a new one can't start on the secure desktop (`E_ACCESSDENIED`).
pub fn may_be_desktop_switch(code: HRESULT) -> bool {
    code == DXGI_ERROR_ACCESS_LOST || code == E_ACCESSDENIED
}

/// How long a look at the input desktop answers for remote input, which asks
/// before every event (moves come 60 to 120 times a second) while a look is
/// two Windows calls.
pub const LOOK_FRESH_FOR: Duration = Duration::from_millis(100);

/// The last look at the input desktop, read without a lock.
#[derive(Debug)]
pub struct LastLook {
    /// When it was, on [`LastLook::now`]'s clock; 0 before the first look.
    at: AtomicU64,
    /// Whether the secure desktop was up.
    shown: AtomicBool,
}

impl LastLook {
    /// No look yet.
    pub const fn new() -> Self {
        Self { at: AtomicU64::new(0), shown: AtomicBool::new(false) }
    }

    /// Whether the secure desktop was up at a look less than `fresh_for`
    /// before `now`, or `None` when it's time to look again.
    pub fn fresh(&self, now: u64, fresh_for: Duration) -> Option<bool> {
        let at = self.at.load(Ordering::Acquire);
        let max_age = u64::try_from(fresh_for.as_millis()).unwrap_or(u64::MAX);
        if at == 0 || now.saturating_sub(at) >= max_age {
            return None;
        }
        Some(self.shown.load(Ordering::Relaxed))
    }

    /// Notes a look made at `now`. Whoever records holds the lock that keeps
    /// looks one at a time; readers see `shown` from the look they see the
    /// time of, or a newer one.
    pub fn record(&self, now: u64, shown: bool) {
        self.shown.store(shown, Ordering::Relaxed);
        self.at.store(now.max(1), Ordering::Release);
    }

    /// Milliseconds on a monotonic clock, never 0.
    pub fn now() -> u64 {
        static START: OnceLock<Instant> = OnceLock::new();
        let elapsed = START.get_or_init(Instant::now).elapsed().as_millis();
        u64::try_from(elapsed).unwrap_or(u64::MAX - 1) + 1
    }
}

impl Default for LastLook {
    fn default() -> Self {
        Self::new()
    }
}

/// Follows whether the secure desktop is up, and says when that changes.
#[derive(Debug, Default)]
pub struct Watch {
    shown: bool,
}

/// What changed since the last look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The secure desktop came up.
    Shown,
    /// The user's own desktop is back.
    Gone,
}

impl Watch {
    /// A watch that hasn't seen the secure desktop.
    pub const fn new() -> Self {
        Self { shown: false }
    }

    /// Notes what a look found: `shown` when the secure desktop is up.
    pub fn observe(&mut self, shown: bool) -> Option<Change> {
        if shown == self.shown {
            return None;
        }
        self.shown = shown;
        Some(if shown { Change::Shown } else { Change::Gone })
    }

    /// Whether the secure desktop was up at the last look.
    pub fn shown(&self) -> bool {
        self.shown
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_WAIT_TIMEOUT};

    use super::*;

    #[test]
    fn only_the_users_own_desktop_counts_as_its_own() {
        assert_eq!(classify(Ok(Some("Default".into()))), InputDesktop::Default);
        assert_eq!(classify(Ok(Some("default".into()))), InputDesktop::Default);
        assert_eq!(classify(Ok(Some("Winlogon".into()))), InputDesktop::Secure);
        assert_eq!(classify(Ok(Some("Screen-saver".into()))), InputDesktop::Secure);
    }

    #[test]
    fn a_desktop_this_app_may_not_open_is_the_secure_one() {
        assert_eq!(classify(Err(ERROR_ACCESS_DENIED)), InputDesktop::Secure);
    }

    #[test]
    fn an_unclear_answer_keeps_sharing() {
        // A name that couldn't be read, or another failure (no input desktop
        // in a disconnected session): as before, never held for nothing.
        assert_eq!(classify(Ok(None)), InputDesktop::Default);
        assert_eq!(classify(Err(6)), InputDesktop::Default);
        assert_eq!(classify(Err(0)), InputDesktop::Default);
    }

    #[test]
    fn a_session_without_an_input_desktop_is_told_from_a_pc_that_never_opens_one() {
        let openings = Openings::new();
        openings.note::<()>(&Err(6));
        assert!(!openings.none(), "it never worked here: keys can still be held");
        openings.note(&Ok(()));
        assert!(!openings.none());
        openings.note::<()>(&Err(ERROR_ACCESS_DENIED));
        assert!(!openings.none(), "the lock screen, which has its own answer");
        openings.note::<()>(&Err(6));
        assert!(openings.none(), "another user is in front");
        openings.note(&Ok(()));
        assert!(!openings.none(), "back again");
    }

    #[test]
    fn losing_the_duplication_or_access_to_it_can_mean_a_switch() {
        assert!(may_be_desktop_switch(DXGI_ERROR_ACCESS_LOST));
        assert!(may_be_desktop_switch(E_ACCESSDENIED));
        assert!(!may_be_desktop_switch(DXGI_ERROR_WAIT_TIMEOUT));
        assert!(!may_be_desktop_switch(DXGI_ERROR_DEVICE_REMOVED));
    }

    #[test]
    fn a_look_answers_for_a_moment_then_asks_again() {
        let fresh_for = Duration::from_millis(100);
        let look = LastLook::new();
        assert_eq!(look.fresh(5_000, fresh_for), None, "nothing to answer before the first look");
        look.record(5_000, false);
        assert_eq!(look.fresh(5_000, fresh_for), Some(false));
        assert_eq!(look.fresh(5_099, fresh_for), Some(false), "a move 99 ms later reuses it");
        assert_eq!(look.fresh(5_100, fresh_for), None, "100 ms on, Windows is asked again");
        look.record(5_100, true);
        assert_eq!(look.fresh(5_150, fresh_for), Some(true), "the secure desktop is remembered too");
        assert_eq!(look.fresh(9_000, fresh_for), None);
    }

    #[test]
    fn a_look_at_the_clocks_start_still_counts() {
        let look = LastLook::new();
        // 0 means "never looked": a look at 0 is kept as 1.
        look.record(0, true);
        assert_eq!(look.fresh(0, LOOK_FRESH_FOR), Some(true));
        assert_eq!(look.fresh(50, LOOK_FRESH_FOR), Some(true));
    }

    #[test]
    fn the_look_clock_moves_forward_from_1() {
        let first = LastLook::now();
        assert!(first >= 1);
        assert!(LastLook::now() >= first);
    }

    #[test]
    fn the_watch_says_each_change_once() {
        let mut watch = Watch::default();
        assert!(!watch.shown());
        assert_eq!(watch.observe(false), None);
        assert_eq!(watch.observe(true), Some(Change::Shown));
        assert!(watch.shown());
        assert_eq!(watch.observe(true), None);
        assert_eq!(watch.observe(false), Some(Change::Gone));
        assert!(!watch.shown());
        assert_eq!(watch.observe(false), None);
        // A prompt again later is a new change.
        assert_eq!(watch.observe(true), Some(Change::Shown));
    }
}
