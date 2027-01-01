// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

fn x11_window_title(x11: &X11Lib, dpy: *mut libc::c_void, win: libc::c_ulong) -> Option<String> {
    unsafe {
        let net_wm_name = (x11.x_intern_atom)(dpy, c"_NET_WM_NAME".as_ptr(), 0);
        if net_wm_name != 0 {
            let mut actual_type: libc::c_ulong = 0;
            let mut actual_format: libc::c_int = 0;
            let mut nitems: libc::c_ulong = 0;
            let mut bytes_after: libc::c_ulong = 0;
            let mut prop: *mut libc::c_uchar = std::ptr::null_mut();
            let status = (x11.x_get_window_property)(
                dpy,
                win,
                net_wm_name,
                0,
                1024,
                0,
                0, // AnyPropertyType
                &mut actual_type,
                &mut actual_format,
                &mut nitems,
                &mut bytes_after,
                &mut prop,
            );
            if status == 0 && !prop.is_null() {
                let text = if actual_format == 8 && nitems > 0 {
                    let slice = std::slice::from_raw_parts(prop, nitems as usize);
                    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
                    Some(String::from_utf8_lossy(&slice[..end]).trim().to_owned())
                } else {
                    None
                };
                let _ = (x11.x_free)(prop.cast());
                if let Some(t) = text.filter(|s| !s.is_empty()) {
                    return Some(t);
                }
            }
        }

        let mut name_ptr: *mut libc::c_char = std::ptr::null_mut();
        if (x11.x_fetch_name)(dpy, win, &mut name_ptr) != 0 && !name_ptr.is_null() {
            let title = std::ffi::CStr::from_ptr(name_ptr).to_string_lossy().trim().to_owned();
            let _ = (x11.x_free)(name_ptr.cast());
            if !title.is_empty() {
                return Some(title);
            }
        }
        None
    }
}

/// The process a window says it's from (`_NET_WM_PID`).
///
/// # Safety
/// `dpy` is an open display of `x11`.
unsafe fn x11_window_pid(x11: &X11Lib, dpy: *mut libc::c_void, win: libc::c_ulong) -> Option<u32> {
    unsafe {
        let net_wm_pid = (x11.x_intern_atom)(dpy, c"_NET_WM_PID".as_ptr(), 0);
        if net_wm_pid == 0 {
            return None;
        }
        let mut actual_type: libc::c_ulong = 0;
        let mut actual_format: libc::c_int = 0;
        let mut nitems: libc::c_ulong = 0;
        let mut bytes_after: libc::c_ulong = 0;
        let mut prop: *mut libc::c_uchar = std::ptr::null_mut();
        let status = (x11.x_get_window_property)(
            dpy,
            win,
            net_wm_pid,
            0,
            1,
            0,
            0, // AnyPropertyType
            &mut actual_type,
            &mut actual_format,
            &mut nitems,
            &mut bytes_after,
            &mut prop,
        );
        if status != 0 || prop.is_null() {
            return None;
        }
        // Xlib hands out 32-bit values as longs.
        let pid = (actual_format == 32 && nitems >= 1).then(|| *(prop as *const libc::c_ulong) as u32);
        let _ = (x11.x_free)(prop.cast());
        pid
    }
}

/// The values of a window's property that holds 32-bit ones (a window, atoms), at most `most`.
///
/// # Safety
/// `dpy` is an open display of `x11`.
unsafe fn x11_values(
    x11: &X11Lib,
    dpy: *mut libc::c_void,
    win: libc::c_ulong,
    property: &std::ffi::CStr,
    most: libc::c_long,
) -> Vec<libc::c_ulong> {
    unsafe {
        let atom = (x11.x_intern_atom)(dpy, property.as_ptr(), 0);
        if atom == 0 {
            return Vec::new();
        }
        let mut actual_type: libc::c_ulong = 0;
        let mut actual_format: libc::c_int = 0;
        let mut nitems: libc::c_ulong = 0;
        let mut bytes_after: libc::c_ulong = 0;
        let mut prop: *mut libc::c_uchar = std::ptr::null_mut();
        let status = (x11.x_get_window_property)(
            dpy,
            win,
            atom,
            0,
            most,
            0,
            0, // AnyPropertyType
            &mut actual_type,
            &mut actual_format,
            &mut nitems,
            &mut bytes_after,
            &mut prop,
        );
        if status != 0 || prop.is_null() {
            return Vec::new();
        }
        // Xlib hands out 32-bit values as longs.
        let values = if actual_format == 32 && nitems > 0 {
            std::slice::from_raw_parts(prop as *const libc::c_ulong, nitems as usize).to_vec()
        } else {
            Vec::new()
        };
        let _ = (x11.x_free)(prop.cast());
        values
    }
}

/// Whether the window in front on X11 is full screen, one of ours too.
pub fn front_window_is_full_screen() -> bool {
    if !has_x11_display() {
        return false;
    }
    let Some(x11) = x11_lib() else {
        return false;
    };
    // SAFETY: Xlib's functions by their signatures, on a display opened here and closed after.
    unsafe {
        let dpy = (x11.x_open_display)(std::ptr::null());
        if dpy.is_null() {
            return false;
        }
        let root = (x11.x_default_root_window)(dpy);
        let full_screen = (x11.x_intern_atom)(dpy, c"_NET_WM_STATE_FULLSCREEN".as_ptr(), 0);
        let (found, had_err) = with_x11_error_guard(x11.x_set_error_handler, x11.x_sync, dpy, || {
            let front = x11_values(x11, dpy, root, c"_NET_ACTIVE_WINDOW", 1).first().copied().unwrap_or(0);
            front != 0
                && full_screen != 0
                && x11_values(x11, dpy, front, c"_NET_WM_STATE", 32).contains(&full_screen)
        });
        let _ = (x11.x_close_display)(dpy);
        found && !had_err
    }
}

fn x11_query_active_window() -> Option<(isize, String)> {
    let x11 = x11_lib()?;
    unsafe {
        let dpy = (x11.x_open_display)(std::ptr::null());
        if dpy.is_null() {
            return None;
        }
        let root = (x11.x_default_root_window)(dpy);
        let net_active = (x11.x_intern_atom)(dpy, c"_NET_ACTIVE_WINDOW".as_ptr(), 0);
        let (res, had_err) = with_x11_error_guard(x11.x_set_error_handler, x11.x_sync, dpy, || {
            if net_active == 0 {
                return None;
            }
            let mut actual_type: libc::c_ulong = 0;
            let mut actual_format: libc::c_int = 0;
            let mut nitems: libc::c_ulong = 0;
            let mut bytes_after: libc::c_ulong = 0;
            let mut prop: *mut libc::c_uchar = std::ptr::null_mut();
            let status = (x11.x_get_window_property)(
                dpy,
                root,
                net_active,
                0,
                1,
                0,
                0, // AnyPropertyType
                &mut actual_type,
                &mut actual_format,
                &mut nitems,
                &mut bytes_after,
                &mut prop,
            );
            if status != 0 || prop.is_null() {
                return None;
            }
            let win = if actual_format == 32 && nitems >= 1 { *(prop as *const libc::c_ulong) } else { 0 };
            let _ = (x11.x_free)(prop.cast());
            if win == 0 {
                return None;
            }
            let title = x11_window_title(x11, dpy, win)?;
            Some((win, title, x11_window_pid(x11, dpy, win)))
        });
        let _ = (x11.x_close_display)(dpy);
        if had_err {
            return None;
        }
        let (win, title, pid) = res?;
        let hwnd = win as isize;
        (hwnd != 0 && !is_own_window(&title, pid)).then_some((hwnd, title))
    }
}

fn x11_is_window_alive_and_visible(hwnd: isize) -> bool {
    if !is_numeric_window_id(hwnd) {
        return false;
    }
    let Some(x11) = x11_lib() else {
        return false;
    };
    unsafe {
        let dpy = (x11.x_open_display)(std::ptr::null());
        if dpy.is_null() {
            return false;
        }
        const IS_VIEWABLE: libc::c_int = 2;
        let (viewable, had_err) = with_x11_error_guard(x11.x_set_error_handler, x11.x_sync, dpy, || {
            let mut attrs: XWindowAttributes = std::mem::zeroed();
            let status = (x11.x_get_window_attributes)(dpy, hwnd as libc::c_ulong, &mut attrs);
            status != 0 && attrs.map_state == IS_VIEWABLE
        });
        let _ = (x11.x_close_display)(dpy);
        viewable && !had_err
    }
}

fn x11_focus_window(hwnd: isize) -> bool {
    if !is_numeric_window_id(hwnd) {
        return false;
    }
    let Some(x11) = x11_lib() else {
        return false;
    };
    unsafe {
        let dpy = (x11.x_open_display)(std::ptr::null());
        if dpy.is_null() {
            return false;
        }
        let root = (x11.x_default_root_window)(dpy);
        let net_active = (x11.x_intern_atom)(dpy, c"_NET_ACTIVE_WINDOW".as_ptr(), 0);
        const IS_VIEWABLE: libc::c_int = 2;
        const CLIENT_MESSAGE: libc::c_int = 33;
        const REVERT_TO_POINTER_ROOT: libc::c_int = 1;
        const SUBSTRUCTURE_REDIRECT_MASK: libc::c_long = 1 << 20;
        const SUBSTRUCTURE_NOTIFY_MASK: libc::c_long = 1 << 19;

        let (ok, had_err) = with_x11_error_guard(x11.x_set_error_handler, x11.x_sync, dpy, || {
            let win = hwnd as libc::c_ulong;
            let mut attrs: XWindowAttributes = std::mem::zeroed();
            if (x11.x_get_window_attributes)(dpy, win, &mut attrs) == 0 || attrs.map_state != IS_VIEWABLE {
                return false;
            }
            if net_active != 0 {
                let mut ev: XEvent = std::mem::zeroed();
                ev.xclient = XClientMessageEvent {
                    event_type: CLIENT_MESSAGE,
                    serial: 0,
                    send_event: 1,
                    display: dpy,
                    window: win,
                    message_type: net_active,
                    format: 32,
                    data_l: [2, 0, 0, 0, 0],
                };
                let _ = (x11.x_send_event)(
                    dpy,
                    root,
                    0,
                    SUBSTRUCTURE_REDIRECT_MASK | SUBSTRUCTURE_NOTIFY_MASK,
                    &mut ev,
                );
            }
            let _ = (x11.x_raise_window)(dpy, win);
            let _ = (x11.x_set_input_focus)(dpy, win, REVERT_TO_POINTER_ROOT, 0);
            true
        });
        let _ = (x11.x_close_display)(dpy);
        ok && !had_err
    }
}

fn window_pid(tool: &str, raw_id: &str) -> Option<u32> {
    run_command_stdout(tool, &["getwindowpid", raw_id])?.parse().ok()
}

/// Queries the currently active external window via X11 `_NET_ACTIVE_WINDOW`
/// (in-process), `kdotool` (KDE Wayland), or `xdotool`, ignoring NectarLink's own windows.
pub fn query_active_window() -> Option<(isize, String)> {
    if has_x11_display()
        && let Some((hwnd, title)) = x11_query_active_window()
    {
        return Some((hwnd, title));
    }
    if has_wayland_display()
        && let Some(raw_id) = run_command_stdout("kdotool", &["getactivewindow"])
        && let Some(hwnd) = parse_window_handle(&raw_id)
        && let Some(title) = run_command_stdout("kdotool", &["getwindowname", &raw_id])
        && !is_own_window(&title, window_pid("kdotool", &raw_id))
    {
        return Some((hwnd, title));
    }
    if has_x11_display()
        && let Some(raw_id) = run_command_stdout("xdotool", &["getactivewindow"])
        && let Some(hwnd) = parse_window_handle(&raw_id)
        && let Some(title) = run_command_stdout("xdotool", &["getwindowname", &raw_id])
        && !is_own_window(&title, window_pid("xdotool", &raw_id))
    {
        return Some((hwnd, title));
    }
    None
}

/// Records the current foreground window if it belongs to an external
/// user-facing application (not NectarLink itself).
pub fn record_foreground_window() {
    if let Some((hwnd, title)) = query_active_window() {
        let mut guard = LAST_EXTERNAL_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some((hwnd, title));
    }
}

/// Captures the last active external foreground window `(hwnd, title)` at the
/// moment a Continuity Camera request begins. Returns `None` honestly when no
/// live external window can be inspected.
pub fn snapshot_target_window() -> Option<(isize, String)> {
    if let Some((hwnd, title)) = query_active_window() {
        let mut guard = LAST_EXTERNAL_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some((hwnd, title.clone()));
        return Some((hwnd, title));
    }
    let cached = LAST_EXTERNAL_WINDOW.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    if is_window_alive_and_visible(cached.0) { Some(cached) } else { None }
}

/// Returns true if `hwnd` still refers to an existing, visible top-level window.
pub fn is_window_alive_and_visible(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    if has_x11_display() && x11_is_window_alive_and_visible(hwnd) {
        return true;
    }
    let raw_id = raw_window_id(hwnd);
    if has_wayland_display()
        && let Some(title) = run_command_stdout("kdotool", &["getwindowname", &raw_id])
        && !title.is_empty()
    {
        return true;
    }
    if has_x11_display()
        && let Some(title) = run_command_stdout("xdotool", &["getwindowname", &raw_id])
        && !title.is_empty()
    {
        return true;
    }
    false
}

/// Restores and brings `hwnd` to the foreground so a paste shortcut can be
/// synthesized into it. Returns false if the window is gone or cannot be focused.
pub fn focus_window(hwnd: isize) -> bool {
    if !is_window_alive_and_visible(hwnd) {
        return false;
    }
    if has_x11_display() && x11_focus_window(hwnd) {
        return true;
    }
    let raw_id = raw_window_id(hwnd);
    if has_wayland_display()
        && Command::new("kdotool")
            .args(["windowactivate", &raw_id])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    {
        return true;
    }
    if has_x11_display() {
        if Command::new("xdotool")
            .args(["windowactivate", &raw_id])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
        {
            return true;
        }
        if Command::new("wmctrl")
            .args(["-i", "-a", &raw_id])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
        {
            return true;
        }
    }
    false
}

/// Whether this desktop session runs on Wayland (used to decide Shelf paste
/// support, #1414).
pub fn is_wayland_session() -> bool {
    has_wayland_display()
}

/// Returns `(window_class, process_exe)` for an X11 window so the paste helper
/// can choose `Shift+Insert` for terminal emulators (#1414).
pub fn target_window_identity(hwnd: isize) -> (Option<String>, Option<String>) {
    if hwnd == 0 || !has_x11_display() || has_wayland_display() {
        return (None, None);
    }
    let raw_id = raw_window_id(hwnd);
    let Some(out) = run_command_stdout("xprop", &["-id", &raw_id, "WM_CLASS"]) else {
        return (None, None);
    };
    // `WM_CLASS(STRING) = "instance", "Class"`
    let quoted: Vec<&str> = out.split('"').skip(1).step_by(2).collect();
    let instance = quoted.first().map(|s| (*s).to_owned()).filter(|s| !s.is_empty());
    let class = quoted.get(1).map(|s| (*s).to_owned()).filter(|s| !s.is_empty());
    (class.or_else(|| instance.clone()), instance)
}

/// If the window manager prevented `focus_window` from making `hwnd` the
/// active window on X11, sends `Ctrl+V` directly to `hwnd`.
pub fn send_paste_fallback_if_not_foreground(hwnd: isize) {
    if hwnd == 0 || !has_x11_display() {
        return;
    }
    if query_active_window().is_some_and(|(active, _)| active == hwnd) {
        return;
    }
    let raw_id = raw_window_id(hwnd);
    let _ = Command::new("xdotool")
        .args(["key", "--window", &raw_id, "--clearmodifiers", "ctrl+v"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Applies `_NET_WM_STATE_ABOVE` and `_NET_WM_STATE_SKIP_TASKBAR` to a
/// window of ours matching `title` on X11, so the island and the edge stay
/// above normal windows and off the taskbar. In the background: this runs a
/// few programs.
pub fn apply_no_activate_style_by_title(title: &str) {
    let trimmed = title.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || !has_x11_display() {
        return;
    }
    let title = trimmed.to_owned();
    let _ = std::thread::Builder::new().name("window-style".into()).spawn(move || style_own_windows(&title));
}

fn style_own_windows(title: &str) {
    // Both have to fit: another program's window can have the title too.
    let pid = std::process::id().to_string();
    let Some(ids) = run_command_stdout("xdotool", &["search", "--all", "--pid", &pid, "--name", title])
    else {
        return;
    };
    for id in ids.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let _ = Command::new("xprop")
            .args([
                "-id",
                id,
                "-f",
                "_NET_WM_STATE",
                "32a",
                "-set",
                "_NET_WM_STATE",
                "_NET_WM_STATE_ABOVE,_NET_WM_STATE_SKIP_TASKBAR",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}
