// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Notices when the phone's movements reach Windows and the pointer stays
//! where it is all the same (#1643), and says in the log what could hold it.
//! Windows takes such input without an error, so nothing else tells it from a
//! pointer that moves while only its picture on the phone stands still.

#![allow(unsafe_code)]

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::{CloseHandle, E_ACCESSDENIED, HWND, POINT, RECT},
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::Threading::{
        GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::WindowsAndMessaging::{
        CURSOR_SHOWING, CURSOR_SUPPRESSED, CURSORINFO, GetClassNameW, GetClipCursor, GetCursorInfo,
        GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, SM_MOUSEPRESENT,
    },
};

use super::pointer_hooks;
use crate::pointer_flow::Bounds;

/// Movements in a row that change nothing, and for how long, before it counts.
const MOVES: u32 = 30;
const FOR: Duration = Duration::from_secs(1);
/// At most one line this often.
const LOG_EVERY: Duration = Duration::from_secs(60);

/// Counts movements that changed nothing.
#[derive(Debug, Default)]
struct Watch {
    /// Where the pointer was at the last movement (`None`: Windows wouldn't say).
    at: Option<(i32, i32)>,
    /// The movements in a row since which it's there, and since when.
    unmoved: Option<(u32, Instant)>,
    logged: Option<Instant>,
}

impl Watch {
    /// The phone moves the pointer by `by`; it's at `at` now, before that, on
    /// the PC's screens `desk`. True when a line is due.
    fn moving(&mut self, at: Option<(i32, i32)>, by: (i32, i32), desk: Bounds, now: Instant) -> bool {
        let stayed = at == self.at;
        self.at = at;
        // Pushed against the end of the screen, it has nowhere to go.
        let blocked = at.is_some_and(|(x, y)| {
            (by.0 == 0 || (by.0 < 0 && x <= desk.left) || (by.0 > 0 && x >= desk.right - 1))
                && (by.1 == 0 || (by.1 < 0 && y <= desk.top) || (by.1 > 0 && y >= desk.bottom - 1))
        });
        if !stayed || blocked {
            self.unmoved = None;
            return false;
        }
        let (moves, since) = self.unmoved.map_or((1, now), |(moves, since)| (moves.saturating_add(1), since));
        self.unmoved = Some((moves, since));
        let due = moves >= MOVES
            && now.saturating_duration_since(since) >= FOR
            && self.logged.is_none_or(|at| now.saturating_duration_since(at) >= LOG_EVERY);
        if due {
            self.logged = Some(now);
        }
        due
    }
}

static WATCH: Mutex<Watch> = Mutex::new(Watch { at: None, unmoved: None, logged: None });

/// Call before each movement of `by` counts goes to Windows.
pub(super) fn moving(by: (i32, i32)) {
    let mut at = POINT::default();
    // SAFETY: writes one POINT.
    let at = unsafe { GetCursorPos(&mut at) }.ok().map(|()| (at.x, at.y));
    let due = WATCH.lock().unwrap_or_else(|e| e.into_inner()).moving(
        at,
        by,
        pointer_hooks::desktop(),
        Instant::now(),
    );
    if due {
        explain(at);
    }
}

/// Logs what could hold the pointer. No window titles or programs: only what
/// kind of window has the focus.
fn explain(at: Option<(i32, i32)>) {
    let mut cursor = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
    // SAFETY: fills the struct whose size it's given.
    let shown = match unsafe { GetCursorInfo(&mut cursor) } {
        Ok(()) if cursor.flags.0 & CURSOR_SUPPRESSED.0 != 0 => "suppressed",
        Ok(()) if cursor.flags.0 & CURSOR_SHOWING.0 != 0 => "showing",
        Ok(()) => "hidden",
        Err(_) => "unknown",
    };
    let desk = pointer_hooks::desktop();
    let mut clip = RECT::default();
    // SAFETY: writes one RECT.
    let clipped = unsafe { GetClipCursor(&mut clip) }.is_ok()
        && (clip.left > desk.left
            || clip.top > desk.top
            || clip.right < desk.right
            || clip.bottom < desk.bottom);
    // SAFETY: plain queries.
    let (front, mouse) = unsafe { (GetForegroundWindow(), GetSystemMetrics(SM_MOUSEPRESENT) != 0) };
    let front_elevated = elevated(front);
    // Text shows in the log only under the names it knows as safe (`SAFE_FIELDS`):
    // `state` is the pointer's, `kind` the front window's.
    tracing::warn!(
        known = at.is_some(),
        state = shown,
        clipped,
        kind = kind_of(front),
        front_known = front_elevated.is_some(),
        front_elevated = front_elevated == Some(true),
        elevated = super::elevated::is_elevated(),
        mouse_present = mouse,
        beside = pointer_hooks::has_the_mouse(),
        "the phone moves the pointer, but Windows leaves it where it is"
    );
}

/// What kind of window `hwnd` is.
pub(super) fn kind_of(hwnd: HWND) -> &'static str {
    if hwnd.is_invalid() {
        return "none";
    }
    let mut pid = 0u32;
    let mut class = [0u16; 64];
    // SAFETY: queries about a window handle, which may be stale, into buffers of ours.
    let (len, own) = unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (GetClassNameW(hwnd, &mut class), GetCurrentProcessId())
    };
    match String::from_utf16_lossy(&class[..usize::try_from(len).unwrap_or(0)]).as_str() {
        _ if pid == own => "nectarlink",
        "Progman" | "WorkerW" => "desktop",
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" => "taskbar",
        _ => "other",
    }
}

/// Whether `hwnd`'s program runs as administrator: Windows keeps input made by
/// ordinary programs from reaching such a window. `None` when it can't be told.
pub(super) fn elevated(hwnd: HWND) -> Option<bool> {
    let mut pid = 0u32;
    // SAFETY: process and token queries on handles checked and closed here.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut token = windows::Win32::Foundation::HANDLE::default();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        let _ = CloseHandle(process);
        match opened {
            Ok(()) => {}
            // Not shown to a program with fewer rights: it has more.
            Err(e) if e.code() == E_ACCESSDENIED => return Some(true),
            Err(_) => return None,
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = 0u32;
        let read = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        let _ = CloseHandle(token);
        read.ok().map(|()| elevation.TokenIsElevated != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESK: Bounds = Bounds { left: 0, top: 0, right: 1920, bottom: 1080 };

    /// Sends `moves` movements 40 ms apart from `start`; when a line was due.
    fn lines(
        watch: &mut Watch,
        start: Instant,
        moves: u32,
        by: (i32, i32),
        at: impl Fn(u32) -> Option<(i32, i32)>,
    ) -> Vec<u32> {
        (0..moves)
            .filter(|&n| watch.moving(at(n), by, DESK, start + Duration::from_millis(40 * u64::from(n))))
            .collect()
    }

    #[test]
    fn a_pointer_that_ignores_the_phone_is_told_once_a_minute() {
        let start = Instant::now();
        let mut watch = Watch::default();
        let due = lines(&mut watch, start, 2000, (5, 0), |_| Some((900, 500)));
        assert_eq!(due.len(), 2, "80 seconds: {due:?}");
        assert!(due[0] >= MOVES && due[0] < 40);
        // Windows not saying where it is counts as well.
        assert_eq!(lines(&mut Watch::default(), start, 100, (5, 0), |_| None).len(), 1);
    }

    #[test]
    fn a_pointer_that_moves_or_is_at_the_edge_is_fine() {
        let start = Instant::now();
        // It moves now and then: slow movements add up to a pixel.
        let slow = |n: u32| Some((900 + (n / 10) as i32, 500));
        assert!(lines(&mut Watch::default(), start, 500, (1, 0), slow).is_empty());
        // Pushed on against the right edge.
        assert!(lines(&mut Watch::default(), start, 500, (5, 0), |_| Some((1919, 500))).is_empty());
        // Into a corner, both ways.
        assert!(lines(&mut Watch::default(), start, 500, (-5, -3), |_| Some((0, 0))).is_empty());
        // Along the edge it could move.
        assert_eq!(lines(&mut Watch::default(), start, 100, (5, 3), |_| Some((1919, 500))).len(), 1);
    }
}
