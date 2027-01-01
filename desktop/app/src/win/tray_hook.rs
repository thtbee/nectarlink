// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The tray icon's low-level mouse hook, on a thread of its own.
//!
//! Windows doesn't send wheel events to tray icons, and a flyout or Shelf
//! that isn't focused doesn't hear clicks outside it. A low-level mouse hook sees both.
//! Every mouse event on the system waits for such a hook, so it can't run on
//! the UI thread: a long layout there would lag the whole mouse, and Windows
//! drops a hook that's slow to answer. Here it runs on a thread that only
//! pumps messages, and it's in only while the tray watches something.
//!
//! The hook procedure only reads this thread's copy of what to watch and
//! posts what it saw to the tray window. It never waits on the UI thread.

#![allow(unsafe_code)]

use std::{
    cell::Cell,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicIsize, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::Duration,
};

use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, HC_ACTION, HHOOK, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW,
        PostMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_APP,
        WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN,
    },
};

use super::tray::{WM_FLYOUT_DISMISS, WM_MEDIA_WHEEL, WM_SHELF_DISMISS, WM_TRAY_WHEEL};

/// What the tray watches the mouse for, in physical screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Watch {
    /// The wheel over the icon.
    pub wheel: bool,
    /// A click outside the flyout and the icons.
    pub outside: bool,
    pub icon: RECT,
    pub flyout: RECT,
    /// The media tray icon (#911), if it's showing: a click there plays or
    /// pauses, and leaves the flyout open (#1067).
    pub media_icon: RECT,
    /// The wheel over the media tray icon (#1854).
    pub media_wheel: bool,
    /// A click outside the Shelf and the main icon, while the Shelf is open
    /// without focus (over a full-screen app, or Windows refused it focus).
    pub shelf_outside: bool,
    pub shelf: RECT,
}

pub const NO_RECT: RECT = RECT { left: 0, top: 0, right: 0, bottom: 0 };

impl Watch {
    pub const NONE: Watch = Watch {
        wheel: false,
        outside: false,
        icon: NO_RECT,
        flyout: NO_RECT,
        media_icon: NO_RECT,
        media_wheel: false,
        shelf_outside: false,
        shelf: NO_RECT,
    };

    fn any(&self) -> bool {
        self.wheel || self.media_wheel || self.outside || self.shelf_outside
    }
}

/// What a mouse event means for the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// The wheel turned over the icon, by this delta (120 a notch).
    Wheel(i32),
    /// The same over the media tray icon.
    MediaWheel(i32),
    /// A button went down outside the flyout and the icon.
    Outside,
}

/// Tells the hook thread to read `WANTED` again.
const WM_SYNC: u32 = WM_APP + 1;

/// What the UI thread wants watched. The hook thread copies it on `WM_SYNC`.
static WANTED: Mutex<Watch> = Mutex::new(Watch::NONE);
/// The hook thread's ID and handle while it runs.
static THREAD: Mutex<Option<(u32, JoinHandle<()>)>> = Mutex::new(None);
/// The tray window the hook posts to.
static TRAY: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    // Only the hook thread uses these.
    static HOOK: Cell<HHOOK> = Cell::new(HHOOK::default());
    static WATCH: Cell<Watch> = const { Cell::new(Watch::NONE) };
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn point_in_rect(pt: POINT, r: RECT) -> bool {
    r.right > r.left
        && r.bottom > r.top
        && pt.x >= r.left
        && pt.x < r.right
        && pt.y >= r.top
        && pt.y < r.bottom
}

/// Sorts a low-level mouse event. `mouse_data` is `MSLLHOOKSTRUCT::mouseData`.
pub fn classify(watch: &Watch, msg: u32, pt: POINT, mouse_data: u32) -> Option<Hit> {
    match msg {
        WM_MOUSEWHEEL if watch.wheel && point_in_rect(pt, watch.icon) => {
            Some(Hit::Wheel(i32::from((mouse_data >> 16) as i16)))
        }
        WM_MOUSEWHEEL if watch.media_wheel && point_in_rect(pt, watch.media_icon) => {
            Some(Hit::MediaWheel(i32::from((mouse_data >> 16) as i16)))
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
            if watch.outside
                && !point_in_rect(pt, watch.flyout)
                && !point_in_rect(pt, watch.icon)
                && !point_in_rect(pt, watch.media_icon) =>
        {
            Some(Hit::Outside)
        }
        _ => None,
    }
}

/// Whether a low-level mouse event is a button going down outside the Shelf.
/// The main icon is left out: a click there toggles the Shelf by itself.
pub fn outside_shelf(watch: &Watch, msg: u32, pt: POINT) -> bool {
    matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN)
        && watch.shelf_outside
        && !point_in_rect(pt, watch.shelf)
        && !point_in_rect(pt, watch.icon)
}

/// Starts the hook thread for `tray`. It hooks the mouse only once `set`
/// asks for something.
pub fn start(tray: HWND) {
    TRAY.store(tray.0 as isize, Ordering::Release);
    let mut thread = lock(&THREAD);
    if thread.is_some() {
        return;
    }
    let (ready, started) = mpsc::sync_channel(1);
    let spawned = std::thread::Builder::new().name("tray-mouse-hook".into()).spawn(move || run(ready));
    let Ok(handle) = spawned else {
        tracing::warn!("can't start the tray's mouse hook thread");
        return;
    };
    match started.recv_timeout(Duration::from_secs(5)) {
        Ok(id) => *thread = Some((id, handle)),
        Err(_) => tracing::warn!("the tray's mouse hook thread didn't start"),
    }
}

/// Sets what to watch. The hook thread hooks the mouse while anything is
/// watched and unhooks it when nothing is.
pub fn set(watch: Watch) {
    {
        let mut wanted = lock(&WANTED);
        if *wanted == watch {
            return;
        }
        *wanted = watch;
    }
    if let Some((id, _)) = lock(&THREAD).as_ref() {
        // SAFETY: posting to the hook thread's own queue, which it made before reporting its ID.
        let _ = unsafe { PostThreadMessageW(*id, WM_SYNC, WPARAM(0), LPARAM(0)) };
    }
}

/// Unhooks the mouse and ends the hook thread.
pub fn stop() {
    TRAY.store(0, Ordering::Release);
    *lock(&WANTED) = Watch::NONE;
    let Some((id, handle)) = lock(&THREAD).take() else { return };
    // SAFETY: WM_QUIT on the hook thread's own queue ends its loop.
    if unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_ok() {
        let _ = handle.join();
    }
}

fn run(ready: mpsc::SyncSender<u32>) {
    let mut msg = MSG::default();
    // SAFETY: peeking makes this thread's message queue, so posts from now on land.
    unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let _ = ready.send(GetCurrentThreadId());
    }
    // Whatever was asked before the queue existed.
    sync();
    // SAFETY: the message loop a low-level hook needs on its thread. Only
    // thread messages arrive here, so nothing needs dispatching.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_SYNC {
                sync();
            }
        }
    }
    WATCH.with(|w| w.set(Watch::NONE));
    unhook();
}

/// Copies what the UI thread wants and hooks or unhooks to match.
fn sync() {
    let watch = *lock(&WANTED);
    WATCH.with(|w| w.set(watch));
    if !watch.any() {
        unhook();
        return;
    }
    if HOOK.with(Cell::get).is_invalid() {
        // SAFETY: a thread-wide low-level hook whose procedure lives for the
        // whole program; this thread removes it before it ends.
        match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(hook_proc), None, 0) } {
            Ok(hook) => HOOK.with(|h| h.set(hook)),
            Err(e) => tracing::warn!(error = %e, "can't hook the mouse for the tray icon"),
        }
    }
}

fn unhook() {
    let hook = HOOK.with(|h| h.replace(HHOOK::default()));
    if !hook.is_invalid() {
        // SAFETY: `hook` was set on this thread by `SetWindowsHookExW`.
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let (hit, shelf) = if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points at an MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let msg = wparam.0 as u32;
        WATCH.with(|w| {
            let watch = w.get();
            (classify(&watch, msg, info.pt, info.mouseData), outside_shelf(&watch, msg, info.pt))
        })
    } else {
        (None, false)
    };
    let tray = TRAY.load(Ordering::Acquire);
    if let Some(hit) = hit
        && tray != 0
    {
        let (msg, arg) = match hit {
            Hit::Wheel(delta) => (WM_TRAY_WHEEL, delta as isize as usize),
            Hit::MediaWheel(delta) => (WM_MEDIA_WHEEL, delta as isize as usize),
            Hit::Outside => (WM_FLYOUT_DISMISS, 0),
        };
        // SAFETY: posting never waits on the UI thread.
        let _ = unsafe { PostMessageW(Some(HWND(tray as *mut _)), msg, WPARAM(arg), LPARAM(0)) };
    }
    if shelf && tray != 0 {
        // SAFETY: posting never waits on the UI thread.
        let _ = unsafe { PostMessageW(Some(HWND(tray as *mut _)), WM_SHELF_DISMISS, WPARAM(0), LPARAM(0)) };
    }
    // SAFETY: passes every event on along the hook chain.
    let next = unsafe { CallNextHookEx(None, code, wparam, lparam) };
    // The wheel over our icons is ours: the taskbar under them doesn't get it too.
    if matches!(hit, Some(Hit::Wheel(_) | Hit::MediaWheel(_))) { LRESULT(1) } else { next }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICON: RECT = RECT { left: 100, top: 100, right: 124, bottom: 124 };
    const FLYOUT: RECT = RECT { left: 0, top: 0, right: 80, bottom: 60 };

    fn wheel_data(delta: i16) -> u32 {
        u32::from(delta as u16) << 16
    }

    #[test]
    fn wheel_counts_only_over_the_icon_while_watched() {
        let watch = Watch { wheel: true, icon: ICON, ..Watch::NONE };
        let on_icon = POINT { x: 110, y: 110 };
        assert_eq!(classify(&watch, WM_MOUSEWHEEL, on_icon, wheel_data(120)), Some(Hit::Wheel(120)));
        assert_eq!(classify(&watch, WM_MOUSEWHEEL, on_icon, wheel_data(-240)), Some(Hit::Wheel(-240)));
        assert_eq!(classify(&watch, WM_MOUSEWHEEL, POINT { x: 124, y: 110 }, wheel_data(120)), None);
        let off = Watch { wheel: false, ..watch };
        assert_eq!(classify(&off, WM_MOUSEWHEEL, on_icon, wheel_data(120)), None);
        // An empty icon rectangle never matches.
        let empty = Watch { icon: NO_RECT, ..watch };
        assert_eq!(classify(&empty, WM_MOUSEWHEEL, POINT { x: 0, y: 0 }, wheel_data(120)), None);
    }

    #[test]
    fn clicks_outside_the_flyout_and_icon_dismiss_it() {
        let watch = Watch { outside: true, icon: ICON, flyout: FLYOUT, ..Watch::NONE };
        let away = POINT { x: 500, y: 500 };
        for msg in [WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN] {
            assert_eq!(classify(&watch, msg, away, 0), Some(Hit::Outside));
        }
        assert_eq!(classify(&watch, WM_LBUTTONDOWN, POINT { x: 10, y: 10 }, 0), None);
        assert_eq!(classify(&watch, WM_LBUTTONDOWN, POINT { x: 110, y: 110 }, 0), None);
        // Wheel and other events never dismiss, and nothing does unless watched.
        assert_eq!(classify(&watch, WM_MOUSEWHEEL, away, wheel_data(120)), None);
        let off = Watch { outside: false, ..watch };
        assert_eq!(classify(&off, WM_LBUTTONDOWN, away, 0), None);
    }

    #[test]
    fn clicks_on_the_media_icon_leave_the_flyout_open() {
        let media = RECT { left: 130, top: 100, right: 154, bottom: 124 };
        let on_media = POINT { x: 140, y: 110 };
        // Not showing (or not asked): a click there is outside like any other.
        let without = Watch { outside: true, icon: ICON, flyout: FLYOUT, ..Watch::NONE };
        assert_eq!(classify(&without, WM_LBUTTONDOWN, on_media, 0), Some(Hit::Outside));
        let with = Watch { media_icon: media, ..without };
        for msg in [WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN] {
            assert_eq!(classify(&with, msg, on_media, 0), None);
        }
        assert_eq!(classify(&with, WM_LBUTTONDOWN, POINT { x: 154, y: 110 }, 0), Some(Hit::Outside));
        // The wheel there isn't the main icon's.
        let wheel = Watch { wheel: true, ..with };
        assert_eq!(classify(&wheel, WM_MOUSEWHEEL, on_media, wheel_data(120)), None);
    }

    #[test]
    fn the_wheel_over_the_media_icon_is_its_own() {
        let media = RECT { left: 130, top: 100, right: 154, bottom: 124 };
        let (on_media, on_icon) = (POINT { x: 140, y: 110 }, POINT { x: 110, y: 110 });
        let watch = Watch { media_wheel: true, media_icon: media, icon: ICON, ..Watch::NONE };
        assert!(watch.any(), "the mouse is hooked for it alone");
        assert_eq!(classify(&watch, WM_MOUSEWHEEL, on_media, wheel_data(-120)), Some(Hit::MediaWheel(-120)));
        assert_eq!(classify(&watch, WM_MOUSEWHEEL, on_icon, wheel_data(120)), None);
        let both = Watch { wheel: true, ..watch };
        assert_eq!(classify(&both, WM_MOUSEWHEEL, on_icon, wheel_data(120)), Some(Hit::Wheel(120)));
        assert_eq!(classify(&both, WM_MOUSEWHEEL, on_media, wheel_data(120)), Some(Hit::MediaWheel(120)));
        // A click there is still no wheel, and the icon may be gone.
        assert_eq!(classify(&watch, WM_LBUTTONDOWN, on_media, 0), None);
        let gone = Watch { media_icon: NO_RECT, ..watch };
        assert_eq!(classify(&gone, WM_MOUSEWHEEL, on_media, wheel_data(120)), None);
    }

    #[test]
    fn clicks_outside_an_unfocused_shelf_close_it() {
        let shelf = RECT { left: 1400, top: 200, right: 1840, bottom: 820 };
        let watch = Watch { shelf_outside: true, shelf, icon: ICON, ..Watch::NONE };
        let away = POINT { x: 500, y: 500 };
        for msg in [WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN] {
            assert!(outside_shelf(&watch, msg, away));
        }
        // Inside the Shelf, and on the icon (which toggles it), it stays.
        assert!(!outside_shelf(&watch, WM_LBUTTONDOWN, POINT { x: 1500, y: 400 }));
        assert!(!outside_shelf(&watch, WM_LBUTTONDOWN, POINT { x: 110, y: 110 }));
        // The wheel never closes it, and nothing does unless watched.
        assert!(!outside_shelf(&watch, WM_MOUSEWHEEL, away));
        let off = Watch { shelf_outside: false, ..watch };
        assert!(!outside_shelf(&off, WM_LBUTTONDOWN, away));
        // The flyout's watch and the Shelf's are separate.
        assert_eq!(classify(&watch, WM_LBUTTONDOWN, away, 0), None);
        let flyout_only = Watch { outside: true, flyout: FLYOUT, icon: ICON, ..Watch::NONE };
        assert!(!outside_shelf(&flyout_only, WM_LBUTTONDOWN, away));
        assert!(watch.any() && flyout_only.any() && !Watch::NONE.any());
    }

    #[test]
    fn the_hook_thread_starts_and_stops() {
        start(HWND::default());
        assert!(lock(&THREAD).is_some());
        stop();
        assert!(lock(&THREAD).is_none());
        // Stopping twice is harmless.
        stop();
    }
}
