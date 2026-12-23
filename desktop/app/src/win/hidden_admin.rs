// SPDX-License-Identifier: GPL-3.0-or-later
//! Gives the focus back to the desktop when a program running as
//! administrator holds it without showing a window (#1643).
//!
//! With every window closed, the focus can land on such a program (a PC
//! maker's tool, say). Windows then drops what an ordinary program sends
//! with `SendInput`, without an error: the phone can't move the pointer until
//! some window is opened. Nobody works in a window that isn't there, so the
//! focus can go to the desktop. An administrator's window that does show
//! keeps it: that block is Windows protecting it.
//!
//! Windows decides whether this app may do that. It refuses `SetForegroundWindow`
//! on the desktop at first (Microsoft lists when it doesn't: the foreground lock
//! time-out ran out since the last user input, and so on), but lets a window
//! this app opens have the focus, tried on a GitHub Windows runner with the
//! time-out a PC has (`tests::on_a_runner`). So that comes first, and a try
//! that's refused is made again later. Nothing here changes that time-out,
//! asks for rights or presses keys.

#![allow(unsafe_code)]

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect},
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, EnumWindows, FindWindowW, GetCursorPos,
            GetForegroundWindow, GetShellWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
            MSG, PM_REMOVE, PeekMessageW, SW_SHOW, SetForegroundWindow, ShowWindow, WS_EX_TOOLWINDOW,
            WS_POPUP,
        },
    },
    core::{BOOL, PCWSTR, w},
};

use super::stuck_pointer::elevated;

/// How often the front window is looked at while input comes.
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// How long the same hidden window has the focus, and the pointer stays,
/// before it counts: the focus passes through such windows for a moment.
const FOR: Duration = Duration::from_secs(1);
/// Input that stopped for longer starts over.
const PAUSE: Duration = Duration::from_secs(5);
/// Three tries a minute.
const TRY_EVERY: Duration = Duration::from_secs(20);
/// At most one line about refused tries this often.
const LOG_EVERY: Duration = Duration::from_secs(60);
/// How long Windows gets to change the focus after each attempt.
const SETTLE: Duration = Duration::from_millis(300);

/// What's known of the window with the focus.
#[derive(Debug, Clone, Copy)]
struct Front {
    /// The user can see it.
    shown: bool,
    /// Its program runs as administrator (`None`: can't be told).
    elevated: Option<bool>,
    /// The user can see another window of its program.
    program_shown: bool,
}

/// Whether the focus may be taken from `front`: it blocks this app's input,
/// and the user sees nothing of its program.
fn blocks_unseen(front: Front, we_are_elevated: bool) -> bool {
    !we_are_elevated && front.elevated == Some(true) && !front.shown && !front.program_shown
}

/// Decides when to try.
#[derive(Debug)]
struct Gate {
    looked: Option<Instant>,
    /// The hidden administrator's window in front, and the pointer, at the last look.
    held: Option<(isize, Option<(i32, i32)>)>,
    since: Option<Instant>,
    tried: Option<Instant>,
}

impl Gate {
    const fn new() -> Gate {
        Gate { looked: None, held: None, since: None, tried: None }
    }

    /// Whether it's time to look at the front window.
    fn look_due(&self, now: Instant) -> bool {
        self.looked.is_none_or(|at| now.saturating_duration_since(at) >= LOOK_EVERY)
    }

    /// Input came while `blocker` had the focus (`None`: nothing hidden and
    /// elevated does) and the pointer was `at`. True when a try is due.
    fn look(&mut self, blocker: Option<isize>, at: Option<(i32, i32)>, now: Instant) -> bool {
        let paused = self.looked.is_none_or(|last| now.saturating_duration_since(last) > PAUSE);
        self.looked = Some(now);
        let held = blocker.map(|window| (window, at));
        // A pointer that moved isn't blocked, or the PC's own mouse moves it.
        if held.is_none() || held != self.held || paused {
            self.held = held;
            self.since = Some(now);
            return false;
        }
        let due = self.since.is_some_and(|since| now.saturating_duration_since(since) >= FOR)
            && self.tried.is_none_or(|last| now.saturating_duration_since(last) >= TRY_EVERY);
        if due {
            self.tried = Some(now);
        }
        due
    }
}

static GATE: Mutex<Gate> = Mutex::new(Gate::new());
/// A try is under way.
static TRYING: AtomicBool = AtomicBool::new(false);
static REFUSED_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// Call when a phone, or the PC beside this one, sends input that goes to
/// Windows with `SendInput`.
pub fn input_comes() {
    let now = Instant::now();
    let mut gate = GATE.lock().unwrap_or_else(|e| e.into_inner());
    if !gate.look_due(now) {
        return;
    }
    let mut at = POINT::default();
    // SAFETY: writes one POINT; the other is a plain query.
    let (at, front) = unsafe { (GetCursorPos(&mut at).ok().map(|()| (at.x, at.y)), GetForegroundWindow()) };
    let blocker = blocks_unseen(look_at(front), super::elevated::is_elevated()).then_some(front.0 as isize);
    let due = gate.look(blocker, at, now);
    drop(gate);
    if !due || TRYING.swap(true, Ordering::AcqRel) {
        return;
    }
    let front = front.0 as isize;
    // Off the input's thread: Windows and the shell can take a moment.
    let started = std::thread::Builder::new().name("focus-back".into()).spawn(move || {
        report(give_back(HWND(front as *mut _)));
        TRYING.store(false, Ordering::Release);
    });
    if started.is_err() {
        TRYING.store(false, Ordering::Release);
    }
}

fn look_at(hwnd: HWND) -> Front {
    if hwnd.is_invalid() || shows(hwnd) {
        return Front { shown: true, elevated: None, program_shown: false };
    }
    let elevated = elevated(hwnd);
    // Only asked when it matters: it goes through every window.
    let program_shown = elevated == Some(true) && program_shows(hwnd);
    Front { shown: false, elevated, program_shown }
}

/// Whether the user can see `hwnd`: visible, not cloaked, larger than a
/// pixel, and on a screen.
fn shows(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let mut rect = RECT::default();
    // SAFETY: plain queries on a window handle (a stale one just fails) into locals.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return false;
        }
        // Without an answer it counts as shown: it keeps the focus.
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return true;
        }
        rect.right - rect.left > 1
            && rect.bottom - rect.top > 1
            && !MonitorFromRect(&rect, MONITOR_DEFAULTTONULL).is_invalid()
    }
}

/// Every top-level window.
fn top_windows() -> Vec<HWND> {
    unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the Vec passed to EnumWindows below, alive for the call.
        let found = unsafe { &mut *(found.0 as *mut Vec<HWND>) };
        found.push(hwnd);
        BOOL(1)
    }
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes to `handles`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut handles as *mut Vec<HWND> as isize)) };
    handles
}

fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: a plain query; a stale handle leaves 0.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// Whether the user can see any window of `hwnd`'s program: some keep the
/// focus on a hidden window of theirs while another one shows.
fn program_shows(hwnd: HWND) -> bool {
    let pid = pid_of(hwnd);
    top_windows().into_iter().any(|window| pid_of(window) == pid && shows(window))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The named attempt got the focus away from it, and input gets through.
    Gave(&'static str),
    /// The focus went elsewhere by itself.
    Moved,
    /// Windows let none of them.
    Refused,
}

/// Tries to take the focus from `blocker`, one way after the other.
fn give_back(blocker: HWND) -> Outcome {
    let attempts: [(&'static str, fn()); 3] =
        [("own_window", through_own_window), ("desktop", desktop_forward), ("taskbar", taskbar_forward)];
    for (name, attempt) in attempts {
        // The user may have opened something meanwhile.
        // SAFETY: a plain query.
        if unsafe { GetForegroundWindow() } != blocker {
            return Outcome::Moved;
        }
        attempt();
        if settled(blocker) {
            return Outcome::Gave(name);
        }
    }
    Outcome::Refused
}

/// Waits up to [`SETTLE`] for the focus to be where this app's input gets
/// through: in an ordinary program's window, or in none.
fn settled(blocker: HWND) -> bool {
    let until = Instant::now() + SETTLE;
    loop {
        // SAFETY: a plain query.
        let front = unsafe { GetForegroundWindow() };
        if front != blocker && !front.is_invalid() && elevated(front) == Some(false) {
            return true;
        }
        // For a moment no window has it between any two: that counts only at the end.
        if Instant::now() >= until {
            return front.is_invalid();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn desktop_forward() {
    // SAFETY: plain calls; without a shell the handle is null, which is refused.
    let _ = unsafe { SetForegroundWindow(GetShellWindow()) };
}

fn taskbar_forward() {
    // SAFETY: a class name literal, and a handle Windows just gave.
    unsafe {
        if let Ok(taskbar) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            let _ = SetForegroundWindow(taskbar);
        }
    }
}

/// Shows a window of a pixel without a taskbar button, which gets the focus,
/// and passes it on to the desktop or closes with it.
fn through_own_window() {
    // SAFETY: a window of a system class, made, shown and destroyed on this
    // thread, which handles its messages meanwhile.
    unsafe {
        let Ok(own) = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        ) else {
            return;
        };
        let _ = ShowWindow(own, SW_SHOW);
        let _ = SetForegroundWindow(own);
        let mut message = MSG::default();
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&message);
        }
        if GetForegroundWindow() == own {
            let _ = SetForegroundWindow(GetShellWindow());
        }
        let _ = DestroyWindow(own);
    }
}

/// Text shows in the log only under the names it knows as safe (`SAFE_FIELDS`).
fn report(outcome: Outcome) {
    match outcome {
        Outcome::Gave(state) => {
            tracing::info!(state, "a hidden administrator program had the focus; gave it back");
        }
        Outcome::Moved => {}
        Outcome::Refused => {
            let now = Instant::now();
            let mut last = REFUSED_AT.lock().unwrap_or_else(|e| e.into_inner());
            if last.is_none_or(|at| now.saturating_duration_since(at) >= LOG_EVERY) {
                *last = Some(now);
                tracing::warn!(
                    "a hidden administrator program has the focus, and Windows won't let it be given back"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
