// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: `buf` is a live stack UTF-16 buffer.
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize]).trim().to_owned()
}

fn window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    // SAFETY: `buf` is a live stack UTF-16 buffer.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

unsafe fn inspect_external_window(hwnd: HWND, self_pid: u32) -> Option<(isize, String, bool)> {
    if hwnd.0.is_null() {
        return None;
    }
    // SAFETY: Standard Win32 queries on a candidate top-level HWND.
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == self_pid {
            return None;
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW.0) != 0 || (ex_style & WS_EX_NOACTIVATE.0) != 0 {
            return None;
        }
        let class_name = window_class_name(hwnd);
        if matches!(
            class_name.as_str(),
            "Shell_TrayWnd"
                | "NotifyIconOverflowWindow"
                | "TopLevelWindowForOverflowXamlIsland"
                | "Progman"
                | "WorkerW"
                | "MultitaskingViewFrame"
                | "Windows.UI.Core.CoreWindow"
        ) {
            return None;
        }
        let title = window_title(hwnd);
        if title.is_empty() || title == "Default IME" || title == "MSCTFIME UI" {
            return None;
        }
        let is_topmost = (ex_style & WS_EX_TOPMOST.0) != 0;
        Some((hwnd.0 as isize, title, is_topmost))
    }
}

unsafe fn find_top_external_window(self_pid: u32) -> Option<(isize, String, bool)> {
    // SAFETY: Walking top-level windows in Z-order via GetTopWindow / GetWindow.
    unsafe {
        let mut cur = GetTopWindow(None).ok()?;
        for _ in 0..256 {
            if let Some(found) = inspect_external_window(cur, self_pid) {
                return Some(found);
            }
            match GetWindow(cur, GW_HWNDNEXT) {
                Ok(next) if !next.0.is_null() => cur = next,
                _ => break,
            }
        }
        None
    }
}

/// Records the current foreground window if it belongs to an external
/// user-facing application (not NectarLink itself and not the Windows shell tray).
pub fn record_foreground_window() {
    // SAFETY: Standard Win32 queries on the foreground and Z-order HWNDs.
    unsafe {
        let self_pid = GetCurrentProcessId();
        let fg = GetForegroundWindow();
        if let Some((hwnd, title, _)) = inspect_external_window(fg, self_pid) {
            let mut guard = LAST_EXTERNAL_FOREGROUND.lock().unwrap_or_else(|e| e.into_inner());
            *guard = Some((hwnd, title));
            return;
        }
        if let Some((hwnd, title, is_topmost)) = find_top_external_window(self_pid) {
            let mut guard = LAST_EXTERNAL_FOREGROUND.lock().unwrap_or_else(|e| e.into_inner());
            let current_alive = guard.as_ref().is_some_and(|(h, _)| is_window_alive_and_visible(*h));
            if is_topmost || !current_alive {
                *guard = Some((hwnd, title));
            }
        }
    }
}

/// Captures the last active external foreground window `(hwnd, title)` at the
/// moment a Continuity Camera request begins, if that window is still alive
/// and visible right now.
pub fn snapshot_target_window() -> Option<(isize, String)> {
    record_foreground_window();
    let recorded = LAST_EXTERNAL_FOREGROUND.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let (hwnd, saved_title) = recorded;
    if !is_window_alive_and_visible(hwnd) {
        return None;
    }
    let live_title = window_title(HWND(hwnd as *mut _));
    let title = if live_title.is_empty() { saved_title } else { live_title };
    Some((hwnd, title))
}

/// Returns true if `hwnd` still refers to an existing, visible top-level window.
pub fn is_window_alive_and_visible(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let h = HWND(hwnd as *mut _);
    // SAFETY: `IsWindow` and `IsWindowVisible` safely inspect any handle value.
    unsafe { IsWindow(Some(h)).as_bool() && IsWindowVisible(h).as_bool() }
}

/// Restores (if minimized) and brings `hwnd` to the foreground so a paste
/// shortcut can be synthesized into it. Returns false if the window is gone.
pub fn focus_window(hwnd: isize) -> bool {
    if !is_window_alive_and_visible(hwnd) {
        return false;
    }
    let h = HWND(hwnd as *mut _);
    // SAFETY: `h` was just verified to be a live visible window.
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        if fg == h {
            return true;
        }
        // Synthesize a zero-delta mouse input so Windows unlocks SetForegroundWindow
        // for this thread, and attach thread input to the current foreground thread.
        let noop = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_MOVE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let _ = SendInput(&[noop], std::mem::size_of::<INPUT>() as i32);

        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg.0.is_null() { GetWindowThreadProcessId(fg, None) } else { 0 };
        let attached = if fg_tid != 0 && fg_tid != cur_tid {
            AttachThreadInput(cur_tid, fg_tid, true).as_bool()
        } else {
            false
        };
        let _ = BringWindowToTop(h);
        let _ = SetForegroundWindow(h);
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
        is_window_alive_and_visible(hwnd)
    }
}

/// Returns `(window_class, process_exe_path)` for `hwnd` so the paste helper
/// can choose `Shift+Insert` for terminal windows instead of `Ctrl+V` (#1414).
pub fn target_window_identity(hwnd: isize) -> (Option<String>, Option<String>) {
    if !is_window_alive_and_visible(hwnd) {
        return (None, None);
    }
    let h = HWND(hwnd as *mut _);
    let class = {
        let name = window_class_name(h);
        (!name.is_empty()).then_some(name)
    };
    // SAFETY: Standard Win32 PID and process-path queries on a verified HWND.
    let exe = unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 {
            None
        } else {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok().and_then(|proc| {
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                let ok =
                    QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
                        .is_ok();
                let _ = CloseHandle(proc);
                (ok && len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
            })
        }
    };
    (class, exe)
}

/// If the OS foreground lock prevented `SetForegroundWindow` from making `hwnd`
/// the foreground window, sends `WM_PASTE` directly to `hwnd` so it still receives
/// the paste action.
pub fn send_paste_fallback_if_not_foreground(hwnd: isize) {
    if !is_window_alive_and_visible(hwnd) {
        return;
    }
    let h = HWND(hwnd as *mut _);
    // SAFETY: `h` is a valid live window handle.
    unsafe {
        if GetForegroundWindow() != h {
            let _ = SendMessageW(h, WM_PASTE_MSG, Some(WPARAM(0)), Some(LPARAM(0)));
        }
    }
}

pub(super) fn find_own_window_by_title(title: &str) -> Option<HWND> {
    // SAFETY: Walks top-level windows in Z-order and inspects titles for this process.
    unsafe {
        let self_pid = GetCurrentProcessId();
        let mut cur = GetTopWindow(None).ok()?;
        for _ in 0..256 {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(cur, Some(&mut pid));
            if pid == self_pid && window_title(cur) == title {
                return Some(cur);
            }
            match GetWindow(cur, GW_HWNDNEXT) {
                Ok(next) if !next.0.is_null() => cur = next,
                _ => break,
            }
        }
        None
    }
}

/// Applies `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST` to a top-level
/// window owned by this process matching `title`, so clicking or dragging inside
/// the Shelf never steals keyboard focus from the user's active window.
pub fn apply_no_activate_style_by_title(title: &str) {
    let Some(cur) = find_own_window_by_title(title) else { return };
    // SAFETY: Updates GWL_EXSTYLE and Z-order on a window owned by this process.
    unsafe {
        let ex = GetWindowLongW(cur, GWL_EXSTYLE) as u32;
        let wanted = ex | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0;
        if wanted != ex {
            let _ = SetWindowLongW(cur, GWL_EXSTYLE, wanted as i32);
        }
        let _ = SetWindowPos(cur, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Returns true when Windows reports a full-screen app, game, or presentation.
pub fn is_fullscreen_app_active() -> bool {
    // SAFETY: Standard Win32 shell notification state query.
    unsafe {
        matches!(
            SHQueryUserNotificationState(),
            Ok(QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
        )
    }
}
