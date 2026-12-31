// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What's around Nectar Island, so it can keep out of the way (#949): whether
//! an app window sits under it, whether a full-screen app is in front, and
//! where the pointer is. The Island asks a few times a second while it shows.
//! The window walk asks other processes (DWM) about their windows, so it runs
//! on a worker thread ([`cover_in_background`]), never on the UI thread.

#![allow(unsafe_code)]

use std::sync::{Condvar, Mutex, OnceLock};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{
                GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
                MonitorFromPoint, MonitorFromWindow,
            },
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetCursorPos, GetForegroundWindow,
            GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible, WS_CAPTION, WS_EX_APPWINDOW,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
        },
    },
    core::BOOL,
};

/// Nothing but the desktop is under the Island.
pub const CLEAR: i32 = 0;
/// An app window is under it.
pub const WINDOW: i32 = 1;
/// A full-screen app (a game, a video, a presentation) is in front.
pub const FULLSCREEN: i32 = 2;

/// What's under `area` (`x, y, width, height` in physical pixels): [`CLEAR`],
/// [`WINDOW`] or [`FULLSCREEN`].
pub fn cover(area: (i32, i32, i32, i32)) -> i32 {
    if super::tray::is_fullscreen_app_active() || foreground_is_full_screen() {
        return FULLSCREEN;
    }
    let mut search = Search { area: rect_of(area), found: false };
    // SAFETY: the callback only touches `search`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize)) };
    if search.found { WINDOW } else { CLEAR }
}

/// A question for the worker: the area and who gets the answer.
type Ask = ((i32, i32, i32, i32), Box<dyn FnOnce(i32) + Send>);

/// The one question waiting for the worker. A newer one replaces it: the
/// Island only cares about what's under it now.
static WAITING: Latest<Ask> = Latest::new();
/// Whether the worker thread started.
static WORKER: OnceLock<bool> = OnceLock::new();

/// Works out [`cover`] for `area` on a worker thread and hands the result to
/// `answer` there. If the worker is still busy with an earlier question, only
/// the newest one waiting is answered.
pub fn cover_in_background(area: (i32, i32, i32, i32), answer: impl FnOnce(i32) + Send + 'static) {
    let started = *WORKER.get_or_init(|| {
        let spawned = std::thread::Builder::new().name("island-cover".into()).spawn(answer_questions).is_ok();
        if !spawned {
            tracing::warn!("couldn't start the Island's cover thread; asking on the UI thread");
        }
        spawned
    });
    if started {
        WAITING.put((area, Box::new(answer)));
    } else {
        answer(cover(area));
    }
}

/// The worker: answers each question as it comes, for as long as the app runs.
fn answer_questions() {
    loop {
        let (area, answer) = WAITING.take();
        answer(cover(area));
    }
}

/// A single slot holding the newest value put in it, which one thread waits
/// to take.
struct Latest<T> {
    slot: Mutex<Option<T>>,
    filled: Condvar,
}

impl<T> Latest<T> {
    const fn new() -> Self {
        Self { slot: Mutex::new(None), filled: Condvar::new() }
    }

    /// Puts `value` in the slot, dropping any value still waiting there.
    fn put(&self, value: T) {
        let dropped = self.slot.lock().unwrap_or_else(|e| e.into_inner()).replace(value);
        self.filled.notify_one();
        drop(dropped);
    }

    /// Waits for a value and takes it out of the slot.
    fn take(&self) -> T {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(value) = slot.take() {
                return value;
            }
            slot = self.filled.wait(slot).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// Where the pointer is, in physical pixels.
pub fn cursor() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: GetCursorPos writes the given POINT.
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}

struct Search {
    area: RECT,
    found: bool,
}

unsafe extern "system" fn visit(hwnd: HWND, search: LPARAM) -> BOOL {
    // SAFETY: `search` is the Search passed to EnumWindows in `cover`, alive for the call.
    let search = unsafe { &mut *(search.0 as *mut Search) };
    if app_window_rect(hwnd, Some(&search.area)).is_some_and(|rect| overlaps(&rect, &search.area)) {
        search.found = true;
        return BOOL(0);
    }
    BOOL(1)
}

/// Where an app window is, for one someone works in: shown, not minimized,
/// not hidden by the shell (cloaked), and not a tool window, an overlay that
/// lets clicks through, or the desktop and taskbar themselves. The Island and
/// NectarLink's other small windows are tool windows, so they don't count.
///
/// When `near_area` is given, rejects windows whose outer `GetWindowRect`
/// doesn't come near it before issuing cross-process DWM queries.
fn app_window_rect(hwnd: HWND, near_area: Option<&RECT>) -> Option<RECT> {
    // SAFETY: plain queries on a window handle; a stale one just fails.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let tool = ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0;
        if tool || ex & (WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) != 0 {
            return None;
        }
        let mut rough = RECT::default();
        if let Some(area) = near_area
            && GetWindowRect(hwnd, &mut rough).is_ok()
        {
            // Extended frame bounds are inset inside GetWindowRect, so if the
            // padded outer rect misses `area`, the drawn frame cannot overlap.
            let padded = RECT {
                left: rough.left.saturating_sub(16),
                top: rough.top.saturating_sub(16),
                right: rough.right.saturating_add(16),
                bottom: rough.bottom.saturating_add(16),
            };
            if !overlaps(&padded, area) {
                return None;
            }
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        if is_shell_class_utf16(&class[..len]) {
            return None;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return None;
        }
        let mut rect = RECT::default();
        // The frame as drawn, without the invisible resize borders.
        let framed = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut rect as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        );
        if framed.is_err() {
            GetWindowRect(hwnd, &mut rect).ok()?;
        }
        (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
    }
}

fn eq_ascii_utf16(wide: &[u16], ascii: &str) -> bool {
    wide.len() == ascii.len() && wide.iter().zip(ascii.bytes()).all(|(&w, b)| w == u16::from(b))
}

/// The desktop, its wallpaper layer and the taskbars (zero-allocation UTF-16 check).
fn is_shell_class_utf16(class: &[u16]) -> bool {
    eq_ascii_utf16(class, "Progman")
        || eq_ascii_utf16(class, "WorkerW")
        || eq_ascii_utf16(class, "Shell_TrayWnd")
        || eq_ascii_utf16(class, "Shell_SecondaryTrayWnd")
}

/// The desktop, its wallpaper layer and the taskbars.
#[cfg(test)]
fn is_shell_class(class: &str) -> bool {
    let wide: Vec<u16> = class.encode_utf16().collect();
    is_shell_class_utf16(&wide)
}

/// A borderless window over its whole monitor in front: a game or a video
/// that Windows doesn't report as full screen.
fn foreground_is_full_screen() -> bool {
    // SAFETY: plain queries on the foreground window and its monitor.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return false;
        }
        // Check WS_CAPTION first: normal titled windows can't be borderless
        // full-screen, avoiding cross-process DWM queries on every poll.
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if style & WS_CAPTION.0 == WS_CAPTION.0 {
            return false;
        }
        let Some(rect) = app_window_rect(hwnd, None) else { return false };
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return false;
        }
        fills_without_frame(&rect, &info.rcMonitor, false)
    }
}

/// Whether a full-screen window is what's to be seen on the main monitor, also
/// while another one is worked in (a film there, a document beside it).
pub fn main_monitor_is_covered() -> bool {
    // SAFETY: plain queries; the callback only touches `look`, which outlives the call.
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return false;
        }
        let mut look = Look { monitor: info.rcMonitor, work: info.rcWork, covered: false };
        let _ = EnumWindows(Some(look_at), LPARAM(&mut look as *mut Look as isize));
        look.covered
    }
}

struct Look {
    monitor: RECT,
    work: RECT,
    covered: bool,
}

/// What one window says about the monitor, for those from the top down.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    /// It's full screen, and to be seen.
    FullScreen,
    /// It hides what's under it.
    Hides,
    /// What's under it shows beside it.
    Beside,
}

fn seen(window: &RECT, has_caption: bool, look: &Look) -> Seen {
    if fills_without_frame(window, &look.monitor, has_caption) {
        Seen::FullScreen
    } else if fills_without_frame(window, &look.work, false) {
        Seen::Hides
    } else {
        Seen::Beside
    }
}

unsafe extern "system" fn look_at(hwnd: HWND, look: LPARAM) -> BOOL {
    // SAFETY: `look` is the Look passed to EnumWindows, alive for the call; the
    // rest are plain queries on a window handle.
    unsafe {
        let look = &mut *(look.0 as *mut Look);
        // Overlays that lie clear over the whole screen are layered; a game or a player isn't.
        if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 != 0 {
            return BOOL(1);
        }
        let Some(rect) = app_window_rect(hwnd, Some(&look.monitor)) else { return BOOL(1) };
        let has_caption = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        match seen(&rect, has_caption, look) {
            Seen::FullScreen => {
                look.covered = true;
                BOOL(0)
            }
            Seen::Hides => BOOL(0),
            Seen::Beside => BOOL(1),
        }
    }
}

/// True when `window` covers all of `monitor` and has no title bar. A
/// maximized window has one, and stops at the taskbar anyway.
fn fills_without_frame(window: &RECT, monitor: &RECT, has_caption: bool) -> bool {
    !has_caption
        && window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

fn rect_of((x, y, w, h): (i32, i32, i32, i32)) -> RECT {
    RECT { left: x, top: y, right: x.saturating_add(w.max(0)), bottom: y.saturating_add(h.max(0)) }
}

/// Whether two rects share any area; an empty one shares none.
fn overlaps(a: &RECT, b: &RECT) -> bool {
    let empty = |r: &RECT| r.right <= r.left || r.bottom <= r.top;
    !empty(a) && !empty(b) && a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn windows_touching_the_edge_dont_count_as_under() {
        let island = rect_of((790, 10, 340, 40));
        assert!(overlaps(&r(700, 0, 1300, 900), &island), "a window across the top");
        assert!(overlaps(&r(1100, 45, 1500, 600), &island), "a window reaching up into it");
        assert!(!overlaps(&r(0, 50, 1920, 1040), &island), "a window starting just below");
        assert!(!overlaps(&r(1130, 0, 1920, 600), &island), "a window just to the right");
        assert!(!overlaps(&r(0, 0, 790, 600), &island), "a window just to the left");
    }

    #[test]
    fn only_a_frameless_window_over_the_whole_monitor_is_full_screen() {
        let monitor = r(0, 0, 1920, 1080);
        assert!(fills_without_frame(&r(0, 0, 1920, 1080), &monitor, false));
        assert!(fills_without_frame(&r(-8, -8, 1928, 1088), &monitor, false), "past the edges");
        assert!(!fills_without_frame(&r(0, 0, 1920, 1080), &monitor, true), "with a title bar");
        assert!(!fills_without_frame(&r(0, 0, 1920, 1040), &monitor, false), "stops at the taskbar");
        let second = r(1920, 0, 4480, 1440);
        assert!(fills_without_frame(&r(1920, 0, 4480, 1440), &second, false), "on another monitor");
        assert!(!fills_without_frame(&r(0, 0, 1920, 1080), &second, false));
    }

    #[test]
    fn a_film_counts_unless_a_maximized_window_hides_it() {
        let look = Look { monitor: r(0, 0, 1920, 1080), work: r(0, 0, 1920, 1040), covered: false };
        assert_eq!(seen(&r(0, 0, 1920, 1080), false, &look), Seen::FullScreen);
        assert_eq!(seen(&r(0, 0, 1920, 1040), true, &look), Seen::Hides, "maximized");
        assert_eq!(seen(&r(0, 0, 1920, 1080), true, &look), Seen::Hides, "maximized, the taskbar hides");
        assert_eq!(seen(&r(300, 200, 1200, 900), true, &look), Seen::Beside);
        assert_eq!(seen(&r(1920, 0, 3840, 1080), false, &look), Seen::Beside, "on the other monitor");
    }

    #[test]
    fn the_desktop_and_taskbars_are_not_app_windows() {
        for class in ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
            assert!(is_shell_class(class), "{class}");
        }
        for class in ["Chrome_WidgetWin_1", "Qt6110QWindowIcon", "CabinetWClass"] {
            assert!(!is_shell_class(class), "{class}");
        }
    }

    #[test]
    fn only_the_newest_question_waits() {
        let latest = Latest::new();
        latest.put(1);
        latest.put(2);
        assert_eq!(latest.take(), 2, "the older question was dropped");
        latest.put(3);
        assert_eq!(latest.take(), 3);
    }

    #[test]
    fn the_worker_waits_for_a_question() {
        static LATEST: Latest<i32> = Latest::new();
        let worker = std::thread::spawn(|| LATEST.take());
        std::thread::sleep(std::time::Duration::from_millis(20));
        LATEST.put(7);
        assert_eq!(worker.join().unwrap(), 7);
    }

    #[test]
    fn an_answer_comes_back_from_the_worker_thread() {
        let (tx, rx) = std::sync::mpsc::channel();
        cover_in_background((0, 0, 0, 0), move |cover| {
            let _ = tx.send((cover, std::thread::current().name().map(str::to_owned)));
        });
        let (cover, thread) = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert!([CLEAR, WINDOW, FULLSCREEN].contains(&cover));
        assert_eq!(thread.as_deref(), Some("island-cover"));
    }

    #[test]
    fn an_empty_area_has_no_size() {
        let empty = rect_of((10, 10, -5, 0));
        assert_eq!((empty.right, empty.bottom), (10, 10));
        assert!(!overlaps(&r(0, 0, 100, 100), &empty));
    }
}
