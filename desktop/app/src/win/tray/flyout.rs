// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

fn query_icon_rect(hwnd: HWND) -> Option<RECT> {
    if !ICON_ADDED.with(Cell::get) {
        return None;
    }
    let id = NOTIFYICONIDENTIFIER {
        cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        guidItem: GUID::zeroed(),
    };
    // SAFETY: `id` is initialized for our tray icon.
    let rect = unsafe { Shell_NotifyIconGetRect(&id) }.ok()?;
    (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
}

pub(super) fn refresh_icon_rect(hwnd: HWND, fallback_pt: Option<POINT>) -> Option<RECT> {
    let rect = query_icon_rect(hwnd).or_else(|| {
        let pt = fallback_pt.or_else(|| LAST_ANCHOR_PT.with(Cell::get)).or_else(|| {
            let mut cur = POINT::default();
            // SAFETY: `cur` is a live POINT on the stack.
            unsafe { GetCursorPos(&mut cur) }.ok().map(|()| cur)
        })?;
        Some(RECT { left: pt.x - 12, top: pt.y - 12, right: pt.x + 12, bottom: pt.y + 12 })
    })?;
    ICON_RECT.with(|r| r.set(rect));
    sync_mouse_hook();
    Some(rect)
}

/// Returns the tray icon's screen rectangle, its monitor rectangle, its work
/// area, and its scale factor in physical pixels.
pub fn tray_anchor() -> Option<TrayAnchor> {
    if is_hidden() || !ICON_ADDED.with(Cell::get) {
        return None;
    }
    let raw = TRAY_HWND.load(Ordering::Acquire);
    let hwnd = HWND(raw as *mut _);
    let rect = if raw != 0 { refresh_icon_rect(hwnd, None)? } else { return None };
    anchor_for_rect(rect)
}

/// Positions the media flyout at `(phys_x, phys_y)` in physical pixels and sets
/// its tool/topmost/no-activate extended styles.
pub fn position_flyout_window(title: &str, phys_x: i32, phys_y: i32, no_activate: bool) {
    let Some(cur) = find_own_window_by_title(title) else { return };
    // SAFETY: `cur` is a live top-level window owned by this process.
    unsafe {
        let ex = GetWindowLongW(cur, GWL_EXSTYLE) as u32;
        let base = ex | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0;
        let wanted = if no_activate { base | WS_EX_NOACTIVATE.0 } else { base & !WS_EX_NOACTIVATE.0 };
        if wanted != ex {
            let _ = SetWindowLongW(cur, GWL_EXSTYLE, wanted as i32);
        }
        let _ = SetWindowPos(cur, Some(HWND_TOPMOST), phys_x, phys_y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        let mut rect = RECT::default();
        if GetWindowRect(cur, &mut rect).is_ok() {
            FLYOUT_RECT.with(|r| r.set(rect));
        }
    }
    set_flyout_watching(no_activate);
}

/// Clears `WS_EX_NOACTIVATE` on the flyout window and gives it foreground focus.
pub fn activate_flyout_window(title: &str) {
    let Some(cur) = find_own_window_by_title(title) else { return };
    // SAFETY: `cur` is a live top-level window owned by this process.
    let activated = unsafe {
        let ex = GetWindowLongW(cur, GWL_EXSTYLE) as u32;
        let wanted = (ex | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) & !WS_EX_NOACTIVATE.0;
        if wanted != ex {
            let _ = SetWindowLongW(cur, GWL_EXSTYLE, wanted as i32);
        }
        SetForegroundWindow(cur).as_bool()
    };
    set_flyout_watching(!activated);
}

/// Tells the hook thread what to watch. It hooks the mouse only while
/// something is.
pub(super) fn sync_mouse_hook() {
    let outside = WATCH_FLYOUT_OUTSIDE.with(Cell::get);
    let media_wheel = WATCH_MEDIA_WHEEL.with(Cell::get);
    tray_hook::set(tray_hook::Watch {
        wheel: WATCH_WHEEL.with(Cell::get),
        outside,
        icon: ICON_RECT.with(Cell::get),
        flyout: FLYOUT_RECT.with(Cell::get),
        // Asked only while it matters: a click on the media icon (#911)
        // plays or pauses what the flyout shows, so it leaves it open (#1067).
        media_icon: if outside || media_wheel {
            super::media_tray::icon_rect().unwrap_or(tray_hook::NO_RECT)
        } else {
            tray_hook::NO_RECT
        },
        media_wheel,
        shelf_outside: WATCH_SHELF_OUTSIDE.with(Cell::get),
        shelf: SHELF_RECT.with(Cell::get),
    });
}

/// Watches the wheel over the media tray icon (#1854), whose place is asked for
/// again each time, or stops.
pub(crate) fn watch_media_wheel(on: bool) {
    WATCH_MEDIA_WHEEL.with(|w| w.set(on));
    sync_mouse_hook();
}

pub(super) fn maybe_unhook_mouse(hwnd: HWND) {
    if !WATCH_WHEEL.with(Cell::get)
        && !WATCH_FLYOUT_OUTSIDE.with(Cell::get)
        && !WATCH_SHELF_OUTSIDE.with(Cell::get)
    {
        WHEEL_ACCUM.with(|a| a.set(0));
        if !hwnd.0.is_null() {
            // SAFETY: `hwnd` is our tray window.
            let _ = unsafe { KillTimer(Some(hwnd), TIMER_MOUSE_HOOK) };
        }
    }
    sync_mouse_hook();
}

/// Enables or disables watching for clicks outside an unactivated media flyout.
pub fn set_flyout_watching(watching: bool) {
    WATCH_FLYOUT_OUTSIDE.with(|w| w.set(watching));
    let raw = TRAY_HWND.load(Ordering::Acquire);
    let hwnd = HWND(raw as *mut _);
    if watching {
        if raw != 0 && ICON_ADDED.with(Cell::get) {
            let _ = refresh_icon_rect(hwnd, None);
        }
        sync_mouse_hook();
    } else {
        maybe_unhook_mouse(hwnd);
    }
}

/// Watches for a click outside the Shelf window titled `title`, or another
/// window coming to the front, while it's open without focus: over a
/// full-screen app it opens unfocused, and Windows can refuse it focus. Either
/// way it never hears that focus went elsewhere, so it can't close by itself.
pub fn set_shelf_watching(title: &str, watching: bool) {
    let raw = TRAY_HWND.load(Ordering::Acquire);
    let hwnd = HWND(raw as *mut _);
    let window = if watching { find_own_window_by_title(title) } else { None };
    let rect = window.and_then(|cur| {
        let mut rect = RECT::default();
        // SAFETY: `cur` is a live top-level window owned by this process.
        unsafe { GetWindowRect(cur, &mut rect) }.ok().map(|()| rect)
    });
    // Without its rectangle every click would look outside it, so it isn't
    // watched at all; it then stays open until it's closed.
    let watching = rect.is_some();
    SHELF_RECT.with(|r| r.set(rect.unwrap_or_default()));
    WATCH_SHELF_OUTSIDE.with(|w| w.set(watching));
    if watching {
        if raw != 0 && ICON_ADDED.with(Cell::get) {
            let _ = refresh_icon_rect(hwnd, None);
        }
        sync_mouse_hook();
    } else {
        maybe_unhook_mouse(hwnd);
    }
}

/// Whether a mouse button is physically down now. A press outside the Shelf
/// may be a file being dragged in from another app, so the Shelf waits for
/// the button to come up before it closes (#1324).
pub fn mouse_button_held() -> bool {
    // SAFETY: these calls just read the buttons' physical state.
    unsafe {
        [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(|key| GetAsyncKeyState(i32::from(key.0)) < 0)
    }
}

/// Enables or disables hover-to-open flyout mode (`NIN_POPUPOPEN`).
pub fn set_hover_flyout(on: bool) {
    HOVER_FLYOUT.store(on, Ordering::Release);
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: Posts a mode update to the tray window on the GUI thread.
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_UPDATE_TRAY_MODE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Enables or disables mouse wheel handling over the tray icon.
pub fn set_wheel_enabled(on: bool) {
    WHEEL_ENABLED.store(on, Ordering::Release);
    if !on {
        let raw = TRAY_HWND.load(Ordering::Acquire);
        if raw != 0 {
            // SAFETY: Posts a mode update so the GUI thread unhooks if active.
            unsafe {
                let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_UPDATE_TRAY_MODE, WPARAM(0), LPARAM(0));
            }
        }
    }
}
