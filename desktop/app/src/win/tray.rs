// SPDX-License-Identifier: GPL-3.0-or-later
//! The notification-area (tray) icon and its menu, plus the system
//! broadcasts a hidden top-level window receives: resume from sleep and
//! theme/animation setting changes.
//!
//! Everything runs on the Qt GUI thread: the hidden window is created there,
//! and Qt's event loop dispatches its messages. The one exception is the
//! low-level mouse hook for the wheel and the flyout, in `tray_hook`.

#![allow(unsafe_code)]

use std::{
    cell::{Cell, RefCell},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
            DeleteObject, GetMonitorInfoW, HBITMAP, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
            MONITORINFO, MonitorFromPoint, MonitorFromWindow,
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            RemoteDesktop::{
                NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
            },
            Threading::{
                AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            HiDpi::{GetDpiForMonitor, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetDoubleClickTime, HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_MOUSE,
                MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, MOUSEEVENTF_MOVE, MOUSEINPUT,
                RegisterHotKey, SendInput, UnregisterHotKey, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VkKeyScanW,
            },
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
                NIN_POPUPCLOSE, NIN_POPUPOPEN, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
                NOTIFYICONIDENTIFIER, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
                SHQueryUserNotificationState, Shell_NotifyIconGetRect, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, BringWindowToTop, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
                DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, EVENT_SYSTEM_FOREGROUND,
                FindWindowW, GW_HWNDNEXT, GWL_EXSTYLE, GetClassNameW, GetCursorPos, GetForegroundWindow,
                GetSystemMetrics, GetTopWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextW,
                GetWindowThreadProcessId, HICON, HMENU, HWND_TOPMOST, ICONINFO, IsIconic, IsWindow,
                IsWindowVisible, KillTimer, MF_GRAYED, MF_SEPARATOR, MF_STRING, PostMessageW,
                RegisterClassExW, RegisterWindowMessageW, SM_CXDOUBLECLK, SM_CXSMICON, SM_CYDOUBLECLK,
                SW_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageW, SetForegroundWindow,
                SetTimer, SetWindowLongW, SetWindowPos, ShowWindow, TPM_BOTTOMALIGN, TPM_RETURNCMD,
                TPM_RIGHTBUTTON, TrackPopupMenuEx, WINDOW_EX_STYLE, WINEVENT_OUTOFCONTEXT,
                WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CONTEXTMENU, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY,
                WM_LBUTTONDBLCLK, WM_MBUTTONDBLCLK, WM_MBUTTONUP, WM_MOUSEMOVE, WM_NULL, WM_POWERBROADCAST,
                WM_SETTINGCHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
            },
        },
    },
    core::{GUID, PCWSTR, PWSTR, w},
};

use super::tray_hook;
use crate::{
    settings::TrayClickAction,
    tray_clicks::{self, Click},
};

/// What the user or the system asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    /// A click on the icon asked for this (#914). Never `None` or `Menu`:
    /// the tray shows its menu itself.
    Click(TrayClickAction),
    HoverOpen,
    HoverClose,
    Wheel(i32),
    NowPlaying,
    FlyoutDismiss,
    CommandPalette,
    Shelf,
    /// A click outside the Shelf, or another window came to the front, while
    /// the Shelf was open without focus.
    ShelfDismiss,
    /// Type the newest one-time code into the field in use (its shortcut).
    TypeOtp,
    TakePhoto,
    ScanDocument,
    FindPhone,
    /// Open the link on the clipboard on the phone.
    OpenLinkOnPhone,
    ToggleNotificationsPause,
    ShowIsland,
    Quit,
    /// The PC woke from sleep.
    Resumed,
    /// Dark mode, the accent color, the wallpaper or the animation setting
    /// changed.
    AppearanceChanged,
}

/// Tray icon rectangle, its monitor bounds, work area, and scale factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrayAnchor {
    pub anchor: (i32, i32, i32, i32),
    pub monitor: (i32, i32, i32, i32),
    pub work: (i32, i32, i32, i32),
    pub dpr: f64,
}

/// Menu texts (translated by the caller).
#[derive(Debug, Clone)]
pub struct MenuLabels {
    pub open: String,
    pub now_playing: String,
    pub command_palette: String,
    pub shelf: String,
    pub take_photo: String,
    pub scan_document: String,
    pub find_phone: String,
    pub open_link: String,
    pub pause_notifications: String,
    pub resume_notifications: String,
    pub show_island: String,
    pub quit: String,
}

const CALLBACK_MESSAGE: u32 = WM_APP + 1;
const WM_UPDATE_HOTKEYS: u32 = WM_APP + 2;
const WM_UPDATE_TRAY_MODE: u32 = WM_APP + 3;
pub(super) const WM_TRAY_WHEEL: u32 = WM_APP + 4;
pub(super) const WM_FLYOUT_DISMISS: u32 = WM_APP + 5;
pub(super) const WM_SHELF_DISMISS: u32 = WM_APP + 6;
const WM_REFRESH_ICON: u32 = WM_APP + 7;
const WM_PASTE_MSG: u32 = 0x0302;
const TIMER_MOUSE_HOOK: usize = 1;
/// A click waiting to see if it's the start of a double-click.
const TIMER_CLICK: usize = 2;
/// Looks at the middle button for a middle double-click's second press (#1157).
const TIMER_MIDDLE_LOOK: usize = 3;
/// How often the middle button is looked at while a middle-click waits: the
/// shortest timer Windows runs.
const MIDDLE_LOOK_MS: u32 = 10;
const HOTKEY_PHOTO_ID: i32 = 101;
const HOTKEY_SCAN_ID: i32 = 102;
const HOTKEY_PALETTE_ID: i32 = 103;
const HOTKEY_SHELF_ID: i32 = 104;
const HOTKEY_OTP_ID: i32 = 105;
const ICON_ID: u32 = 1;
const CMD_OPEN: u32 = 1;
const CMD_FIND_PHONE: u32 = 2;
const CMD_QUIT: u32 = 3;
const CMD_OPEN_LINK: u32 = 4;
const CMD_TAKE_PHOTO: u32 = 5;
const CMD_SCAN_DOCUMENT: u32 = 6;
const CMD_COMMAND_PALETTE: u32 = 7;
const CMD_SHELF: u32 = 8;
const CMD_PAUSE_NOTIFICATIONS: u32 = 9;
const CMD_NOW_PLAYING: u32 = 10;
const CMD_SHOW_ISLAND: u32 = 11;
const PBT_APMRESUMEAUTOMATIC: usize = 0x12;
const PBT_APMPOWERSTATUSCHANGE: usize = 0x0A;
/// NIN_SELECT | NINF_KEY (shellapi.h): the icon was activated with the keyboard.
const NIN_KEYSELECT: u32 = NIN_SELECT | 0x1;
const SPI_SETCLIENTAREAANIMATION: usize = 0x1043;
const SPI_SETDESKWALLPAPER: usize = 0x014;

type Handler = Box<dyn Fn(TrayEvent)>;

static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
/// The tray's window is told when the session is locked or unlocked.
static SESSION_NOTIFY_REGISTERED: AtomicBool = AtomicBool::new(false);
static HOVER_FLYOUT: AtomicBool = AtomicBool::new(false);
static WHEEL_ENABLED: AtomicBool = AtomicBool::new(false);
static LAST_EXTERNAL_FOREGROUND: Mutex<Option<(isize, String)>> = Mutex::new(None);
static HOTKEY_SPECS: Mutex<(String, String, String, String)> =
    Mutex::new((String::new(), String::new(), String::new(), String::new()));
/// The keys that type the newest one-time code; empty while that's off.
static OTP_HOTKEY: Mutex<String> = Mutex::new(String::new());

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = RefCell::new(None);
    static LABELS: RefCell<Option<MenuLabels>> = const { RefCell::new(None) };
    static CAN_FIND_PHONE: Cell<bool> = const { Cell::new(false) };
    static ISLAND_HIDDEN: Cell<bool> = const { Cell::new(false) };
    static TOOLTIP: RefCell<String> = const { RefCell::new(String::new()) };
    static ICON: Cell<HICON> = Cell::new(HICON::default());
    /// What the icon in `ICON` was drawn for, so a redraw that would draw
    /// the same pixels is skipped.
    static ICON_LOOK: Cell<Option<IconLook>> = const { Cell::new(None) };
    static FG_HOOK: Cell<HWINEVENTHOOK> = Cell::new(HWINEVENTHOOK::default());
    static WATCH_WHEEL: Cell<bool> = const { Cell::new(false) };
    static WATCH_FLYOUT_OUTSIDE: Cell<bool> = const { Cell::new(false) };
    static WATCH_SHELF_OUTSIDE: Cell<bool> = const { Cell::new(false) };
    static WHEEL_ACCUM: Cell<i32> = const { Cell::new(0) };
    static ICON_RECT: Cell<RECT> = Cell::new(RECT::default());
    static FLYOUT_RECT: Cell<RECT> = Cell::new(RECT::default());
    static SHELF_RECT: Cell<RECT> = Cell::new(RECT::default());
    static LAST_ANCHOR_PT: Cell<Option<POINT>> = const { Cell::new(None) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static CLICKS: RefCell<tray_clicks::Dispatcher> = RefCell::new(tray_clicks::Dispatcher::default());
    /// The look for a middle double-click's second press, while a middle-click waits.
    static MIDDLE_LOOK: Cell<Option<tray_clicks::SecondPress>> = const { Cell::new(None) };
}

/// Whether Windows tells the tray's window when the session is locked or
/// unlocked (the lock watch then rarely needs to look by itself).
pub fn has_session_notifications() -> bool {
    SESSION_NOTIFY_REGISTERED.load(Ordering::Acquire)
}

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

fn find_own_window_by_title(title: &str) -> Option<HWND> {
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

fn query_icon_rect(hwnd: HWND) -> Option<RECT> {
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

fn refresh_icon_rect(hwnd: HWND, fallback_pt: Option<POINT>) -> Option<RECT> {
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
    let raw = TRAY_HWND.load(Ordering::Acquire);
    let hwnd = HWND(raw as *mut _);
    let rect = if raw != 0 { refresh_icon_rect(hwnd, None)? } else { return None };
    anchor_for_rect(rect)
}

/// A tray icon's anchor from its screen rectangle: the monitor it's on, that
/// monitor's work area and scale factor. Also for the media tray icon (#911).
pub(super) fn anchor_for_rect(rect: RECT) -> Option<TrayAnchor> {
    let center = POINT { x: (rect.left + rect.right) / 2, y: (rect.top + rect.bottom) / 2 };
    // SAFETY: Standard Win32 monitor and DPI queries.
    unsafe {
        let hmon = MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return None;
        }
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let dpr = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() && dpi_x > 0 {
            f64::from(dpi_x) / 96.0
        } else {
            1.0
        };
        let to_tuple = |r: RECT| (r.left, r.top, r.right - r.left, r.bottom - r.top);
        Some(TrayAnchor {
            anchor: to_tuple(rect),
            monitor: to_tuple(mi.rcMonitor),
            work: to_tuple(mi.rcWork),
            dpr,
        })
    }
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
fn sync_mouse_hook() {
    let outside = WATCH_FLYOUT_OUTSIDE.with(Cell::get);
    tray_hook::set(tray_hook::Watch {
        wheel: WATCH_WHEEL.with(Cell::get),
        outside,
        icon: ICON_RECT.with(Cell::get),
        flyout: FLYOUT_RECT.with(Cell::get),
        // Asked only while it matters: a click on the media icon (#911)
        // plays or pauses what the flyout shows, so it leaves it open (#1067).
        media_icon: if outside {
            super::media_tray::icon_rect().unwrap_or(tray_hook::NO_RECT)
        } else {
            tray_hook::NO_RECT
        },
        shelf_outside: WATCH_SHELF_OUTSIDE.with(Cell::get),
        shelf: SHELF_RECT.with(Cell::get),
    });
}

fn maybe_unhook_mouse(hwnd: HWND) {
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
        if raw != 0 {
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
        if raw != 0 {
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

/// Parses a hotkey string such as `"Ctrl+Alt+C"`, `"Ctrl+Alt+Space"`, `"Ctrl+Shift+F9"` or
/// ``"Ctrl+`"`` into `(HOT_KEY_MODIFIERS bits including MOD_NOREPEAT, virtual_key_code)`.
/// Punctuation keys come back as their US `VK_OEM_*` code ([`crate::hotkey_keys`]);
/// [`layout_vk`] finds the key on the PC's own layout when registering.
pub fn parse_hotkey(spec: &str) -> Option<(u32, u32)> {
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    let mut mods: u32 = 0;
    let mut key_vk: Option<u32> = None;
    for raw_part in trimmed.split('+') {
        let part = raw_part.trim();
        if part.is_empty() {
            return None;
        }
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL.0,
            "alt" => mods |= MOD_ALT.0,
            "shift" => mods |= MOD_SHIFT.0,
            "win" | "super" | "meta" => mods |= MOD_WIN.0,
            "space" | "spacebar" => {
                if key_vk.is_some() {
                    return None;
                }
                key_vk = Some(0x20);
            }
            _ => {
                if key_vk.is_some() {
                    return None;
                }
                let vk = if let Some(vk) = crate::hotkey_keys::vk(part) {
                    vk
                } else if part.len() == 1 {
                    let b = part.as_bytes()[0];
                    if b.is_ascii_alphabetic() {
                        u32::from(b.to_ascii_uppercase())
                    } else if b.is_ascii_digit() {
                        u32::from(b)
                    } else {
                        return None;
                    }
                } else {
                    let num_str = lower.strip_prefix('f')?;
                    let n: u32 = num_str.parse().ok()?;
                    if (1..=12).contains(&n) {
                        0x70 + (n - 1)
                    } else {
                        return None;
                    }
                };
                key_vk = Some(vk);
            }
        }
    }
    let vk = key_vk?;
    if mods == 0 {
        return None;
    }
    Some((mods | MOD_NOREPEAT.0, vk))
}

/// The key that types the same punctuation as the US key `vk` on the keyboard layout
/// in use, so ``Ctrl+` `` is the backtick key on a UK keyboard too (VK_OEM_8 there,
/// VK_OEM_3 in the US). Letters, digits and the rest stay as they are, as does a
/// punctuation key the layout has no plain key for (#1281).
fn layout_vk(vk: u32) -> u32 {
    let Some(ch) = crate::hotkey_keys::us_char(vk) else { return vk };
    // SAFETY: a plain query about the calling thread's keyboard layout; `ch` is ASCII.
    let found = unsafe { VkKeyScanW(ch as u16) };
    vk_from_scan(vk, found)
}

/// [`layout_vk`]'s choice from what `VkKeyScanW` said for the character: its key when
/// typed with no modifier, otherwise the US key.
fn vk_from_scan(us_vk: u32, found: i16) -> u32 {
    if found == -1 {
        return us_vk;
    }
    let [vk, shift_state] = (found as u16).to_le_bytes();
    if shift_state != 0 || vk == 0 {
        return us_vk;
    }
    u32::from(vk)
}

/// Updates the Continuity Camera, Command Palette, and Shelf global hotkeys (`photo_spec`, `scan_spec`, `palette_spec`, and `shelf_spec`).
pub fn update_hotkeys(photo_spec: &str, scan_spec: &str, palette_spec: &str, shelf_spec: &str) {
    {
        let mut specs = HOTKEY_SPECS.lock().unwrap_or_else(|e| e.into_inner());
        *specs = (
            photo_spec.trim().to_owned(),
            scan_spec.trim().to_owned(),
            palette_spec.trim().to_owned(),
            shelf_spec.trim().to_owned(),
        );
    }
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: Posting WM_UPDATE_HOTKEYS to the tray window wakes the tray thread to apply hotkeys.
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_UPDATE_HOTKEYS, WPARAM(0), LPARAM(0));
        }
    }
}

/// Sets the keys that type the newest one-time code (`""` turns it off).
pub fn set_type_otp_hotkey(spec: &str) {
    *OTP_HOTKEY.lock().unwrap_or_else(|e| e.into_inner()) = spec.trim().to_owned();
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: Posting WM_UPDATE_HOTKEYS to the tray window wakes the tray thread to apply hotkeys.
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_UPDATE_HOTKEYS, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe fn apply_hotkeys_on_window(hwnd: HWND) {
    let (photo_spec, scan_spec, palette_spec, shelf_spec) =
        HOTKEY_SPECS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let otp_spec = OTP_HOTKEY.lock().unwrap_or_else(|e| e.into_inner()).clone();
    // SAFETY: Unregistering and registering hotkeys on the thread that owns `hwnd`.
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_PHOTO_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_SCAN_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_PALETTE_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_SHELF_ID);
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_OTP_ID);
        if let Some((mods, vk)) = parse_hotkey(&photo_spec)
            && let Err(e) =
                RegisterHotKey(Some(hwnd), HOTKEY_PHOTO_ID, HOT_KEY_MODIFIERS(mods), layout_vk(vk))
        {
            tracing::debug!(hotkey = %photo_spec, error = %e, "could not register Take Photo hotkey");
        }
        if let Some((mods, vk)) = parse_hotkey(&scan_spec)
            && let Err(e) = RegisterHotKey(Some(hwnd), HOTKEY_SCAN_ID, HOT_KEY_MODIFIERS(mods), layout_vk(vk))
        {
            tracing::debug!(hotkey = %scan_spec, error = %e, "could not register Scan Document hotkey");
        }
        if let Some((mods, vk)) = parse_hotkey(&palette_spec)
            && let Err(e) =
                RegisterHotKey(Some(hwnd), HOTKEY_PALETTE_ID, HOT_KEY_MODIFIERS(mods), layout_vk(vk))
        {
            tracing::debug!(hotkey = %palette_spec, error = %e, "could not register Command Palette hotkey");
        }
        if let Some((mods, vk)) = parse_hotkey(&shelf_spec)
            && let Err(e) =
                RegisterHotKey(Some(hwnd), HOTKEY_SHELF_ID, HOT_KEY_MODIFIERS(mods), layout_vk(vk))
        {
            tracing::debug!(hotkey = %shelf_spec, error = %e, "could not register Shelf hotkey");
        }
        if let Some((mods, vk)) = parse_hotkey(&otp_spec)
            && let Err(e) = RegisterHotKey(Some(hwnd), HOTKEY_OTP_ID, HOT_KEY_MODIFIERS(mods), layout_vk(vk))
        {
            tracing::debug!(hotkey = %otp_spec, error = %e, "could not register the type-code hotkey");
        }
    }
}

/// The tray icon. Removed when dropped. Create and drop on the GUI thread.
#[derive(Debug)]
pub struct Tray {
    hwnd: HWND,
}

impl Tray {
    pub fn create(
        tooltip: &str,
        labels: MenuLabels,
        handler: impl Fn(TrayEvent) + 'static,
    ) -> windows::core::Result<Tray> {
        HANDLER.with(|h| *h.borrow_mut() = Some(Box::new(handler)));
        LABELS.with(|l| *l.borrow_mut() = Some(labels));
        TOOLTIP.with(|t| *t.borrow_mut() = tooltip.to_owned());
        // SAFETY: standard window class registration and creation; the
        // window procedure only touches this thread's thread-locals.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: w!("Nectarlink.TrayWindow"),
                ..Default::default()
            };
            // Registering twice (a second Tray) fails harmlessly.
            RegisterClassExW(&class);
            TASKBAR_CREATED.with(|t| t.set(RegisterWindowMessageW(w!("TaskbarCreated"))));
            // A hidden top-level window (not message-only) so it also gets
            // power and setting broadcasts.
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WINDOW_EX_STYLE(0),
                w!("Nectarlink.TrayWindow"),
                w!("Nectarlink"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            TRAY_HWND.store(hwnd.0 as isize, Ordering::Release);
            let session_ok = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_ok();
            SESSION_NOTIFY_REGISTERED.store(session_ok, Ordering::Release);
            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            FG_HOOK.with(|h| h.set(hook));
            tray_hook::start(hwnd);
            record_foreground_window();
            apply_hotkeys_on_window(hwnd);
            hwnd
        };
        ICON.with(|i| i.set(create_icon(IconLook::current()).unwrap_or_default()));
        add_icon(hwnd);
        Ok(Tray { hwnd })
    }

    pub fn set_tooltip(&self, text: &str) {
        TOOLTIP.with(|t| *t.borrow_mut() = text.to_owned());
        let mut data = icon_data(self.hwnd);
        data.uFlags = if HOVER_FLYOUT.load(Ordering::Acquire) { NIF_TIP } else { NIF_TIP | NIF_SHOWTIP };
        // SAFETY: data is fully initialized for this window's icon.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// The menu reads this when it opens.
    pub fn set_notifications_paused(&self, _paused: bool) {}

    /// Whether "Find my phone" is offered (a phone is paired).
    pub fn set_find_phone_enabled(&self, enabled: bool) {
        CAN_FIND_PHONE.with(|c| c.set(enabled));
    }

    /// Whether "Show Nectar Island" is shown in the tray menu (while the Island is hidden).
    pub fn set_island_hidden(&self, hidden: bool) {
        ISLAND_HIDDEN.with(|c| c.set(hidden));
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        TRAY_HWND.store(0, Ordering::Release);
        let had_session = SESSION_NOTIFY_REGISTERED.swap(false, Ordering::AcqRel);
        WATCH_WHEEL.with(|w| w.set(false));
        WATCH_FLYOUT_OUTSIDE.with(|w| w.set(false));
        WATCH_SHELF_OUTSIDE.with(|w| w.set(false));
        WHEEL_ACCUM.with(|a| a.set(0));
        tray_hook::stop();
        CLICKS.with(|c| *c.borrow_mut() = tray_clicks::Dispatcher::default());
        MIDDLE_LOOK.with(|l| l.set(None));
        let data = icon_data(self.hwnd);
        // SAFETY: removing our own icon, hotkeys, event hook, timer, and destroying our own window/icon.
        unsafe {
            if had_session {
                let _ = WTSUnRegisterSessionNotification(self.hwnd);
            }
            let _ = KillTimer(Some(self.hwnd), TIMER_CLICK);
            let _ = KillTimer(Some(self.hwnd), TIMER_MIDDLE_LOOK);
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_PHOTO_ID);
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_SCAN_ID);
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_PALETTE_ID);
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_SHELF_ID);
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_OTP_ID);
            let hook = FG_HOOK.with(|h| h.replace(HWINEVENTHOOK::default()));
            if !hook.is_invalid() {
                let _ = UnhookWinEvent(hook);
            }
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            let _ = DestroyWindow(self.hwnd);
            let icon = ICON.with(|i| i.replace(HICON::default()));
            if !icon.is_invalid() {
                let _ = DestroyIcon(icon);
            }
        }
        HANDLER.with(|h| *h.borrow_mut() = None);
    }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    if !HOVER_FLYOUT.load(Ordering::Acquire) {
        flags |= NIF_SHOWTIP;
    }
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        uFlags: flags,
        uCallbackMessage: CALLBACK_MESSAGE,
        hIcon: ICON.with(Cell::get),
        ..Default::default()
    };
    TOOLTIP.with(|t| {
        let wide: Vec<u16> = t.borrow().encode_utf16().take(data.szTip.len() - 1).collect();
        data.szTip[..wide.len()].copy_from_slice(&wide);
    });
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    data
}

fn add_icon(hwnd: HWND) {
    let data = icon_data(hwnd);
    // SAFETY: data is fully initialized for this window's icon.
    unsafe {
        if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
            tracing::warn!("can't add the tray icon");
            return;
        }
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
    }
}

/// Whether the tray shows the mark in one colour (#479) instead of the
/// coloured tile.
static ONE_COLOUR: AtomicBool = AtomicBool::new(false);

/// Picks the coloured or the one-colour icon, and redraws it on the tray
/// thread if the tray is up.
pub fn set_one_colour(on: bool) {
    ONE_COLOUR.store(on, Ordering::Release);
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: posting to the tray window wakes the tray thread, which owns
        // `ICON`, `ICON_LOOK` and `Shell_NotifyIconW`.
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_REFRESH_ICON, WPARAM(0), LPARAM(0));
        }
    }
}

/// Whether something is waiting on the phones: the tray icon wears a dot.
static BADGE: AtomicBool = AtomicBool::new(false);

/// Puts the unread dot on the tray icon, or takes it off, and redraws the icon
/// on the tray thread if the tray is up, along with the taskbar button's badge.
pub(super) fn set_badge(waiting: bool) {
    BADGE.store(waiting, Ordering::Release);
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: as in `set_one_colour`.
        unsafe {
            let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_REFRESH_ICON, WPARAM(0), LPARAM(0));
        }
    }
}

/// The main window, when it's up: the one the taskbar button is for.
pub(super) fn main_window() -> Option<HWND> {
    find_own_window_by_title("NectarLink")
}

/// What the tray icon looks like: its size in pixels, the ink of the
/// one-colour glyph (`None`: the coloured tile), and whether it wears the
/// unread dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IconLook {
    size: usize,
    ink: Option<[u8; 3]>,
    badge: bool,
}

impl IconLook {
    /// The look for the taskbar as it is now. A high contrast theme gets the
    /// glyph in the theme's text colour, whichever style is picked.
    fn current() -> Self {
        let ink = super::high_contrast_ink().or_else(|| ONE_COLOUR.load(Ordering::Acquire).then(taskbar_ink));
        IconLook { size: tray_icon_size(), ink, badge: BADGE.load(Ordering::Acquire) }
    }
}

/// The small icon size at the scale of the monitor the taskbar is on. The
/// notification area draws icons at that monitor's scale, which isn't the
/// system scale the app started with once the user changes it or the
/// taskbar sits on another monitor; a bitmap of the wrong size is stretched
/// and comes out soft.
fn tray_icon_size() -> usize {
    // SAFETY: these only read window and monitor state; without a taskbar
    // window the primary monitor is used, and without its DPI, 96 (100%).
    let size = unsafe {
        let taskbar = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default();
        let monitor = MonitorFromWindow(taskbar, MONITOR_DEFAULTTOPRIMARY);
        let (mut dpi_x, mut dpi_y) = (0u32, 0u32);
        let dpi = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() && dpi_x > 0
        {
            dpi_x
        } else {
            96
        };
        GetSystemMetricsForDpi(SM_CXSMICON, dpi)
    };
    size.clamp(16, 64) as usize
}

/// Redraws the icon if it would look different now: its style changed, the
/// taskbar went light or dark or into high contrast, or the scale changed.
fn refresh_icon() {
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw == 0 {
        return;
    }
    let look = IconLook::current();
    if ICON_LOOK.with(Cell::get) == Some(look) && !ICON.with(Cell::get).is_invalid() {
        return;
    }
    let hwnd = HWND(raw as *mut _);
    let old = ICON.with(|i| i.replace(create_icon(look).unwrap_or_default()));
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_ICON;
    // SAFETY: data is fully initialized for this window's icon; the old icon
    // is ours and no longer shown once the new one is in.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        if !old.is_invalid() {
            let _ = DestroyIcon(old);
        }
    }
}

/// Builds an HICON from the mark rendered for `look`, and remembers the look.
fn create_icon(look: IconLook) -> windows::core::Result<HICON> {
    let size = look.size;
    let mut rgba = match look.ink {
        Some(ink) => crate::mark::render_glyph(size, ink),
        None => crate::mark::render(size),
    };
    if look.badge {
        crate::mark::draw_badge_dot(&mut rgba, size);
    }
    ICON_LOOK.with(|l| l.set(Some(look)));
    icon_from_rgba(&rgba, size)
}

/// The tray's icon size in pixels (16 to 64), at the scale of the monitor the
/// taskbar is on.
pub(super) fn small_icon_size() -> usize {
    tray_icon_size()
}

/// The ink for a one-colour tray icon: black on a light taskbar, white on a dark one.
pub(super) fn taskbar_ink() -> [u8; 3] {
    if super::taskbar_light() { [0x1c, 0x1b, 0x1f] } else { [0xff, 0xff, 0xff] }
}

/// An HICON from straight-alpha RGBA, `size`×`size`, row by row. The caller
/// destroys it.
pub(super) fn icon_from_rgba(rgba: &[u8], size: usize) -> windows::core::Result<HICON> {
    debug_assert_eq!(rgba.len(), size * size * 4);
    // SAFETY: a top-down 32-bit DIB of `size`×`size`; we write exactly
    // size*size*4 bytes into its pixel buffer, then hand both bitmaps to
    // CreateIconIndirect, which copies them, and delete ours.
    unsafe {
        let header = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let color: HBITMAP = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), size * size * 4);
        for (dst, src) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(rgba.as_chunks::<4>().0) {
            // RGBA → BGRA, straight alpha (what icons expect).
            *dst = [src[2], src[1], src[0], src[3]];
        }
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

fn emit(event: TrayEvent) {
    HANDLER.with(|h| {
        if let Some(handler) = h.borrow().as_ref() {
            handler(event);
        }
    });
}

/// The system's double-click time. Also for the media tray icon (#911).
pub(super) fn double_click_time() -> Duration {
    // SAFETY: GetDoubleClickTime has no preconditions.
    Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }).max(1))
}

/// Runs what the dispatcher decided, and arms the timer for a waiting click.
fn finish_click(hwnd: HWND, outcome: tray_clicks::Outcome) {
    // SAFETY: `hwnd` is our tray window on this thread.
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_CLICK);
        if let Some(wait) = outcome.wait {
            let ms = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX).max(1);
            let _ = SetTimer(Some(hwnd), TIMER_CLICK, ms, None);
        }
    }
    for action in outcome.run {
        run_click(hwnd, action);
    }
}

/// Feeds a click on the icon to the dispatcher.
fn on_click(hwnd: HWND, click: Click) {
    dispatch_click(hwnd, click, click.name());
}

fn dispatch_click(hwnd: HWND, click: Click, name: &'static str) {
    let actions = tray_clicks::Actions::current();
    let (outcome, middle_waits) = CLICKS.with(|c| {
        let mut clicks = c.borrow_mut();
        let outcome = clicks.click(click, actions, double_click_time(), Instant::now());
        (outcome, clicks.middle_waiting())
    });
    tray_clicks::log("main", name, &outcome);
    if click == Click::Middle && middle_waits {
        start_middle_look(hwnd, TIMER_MIDDLE_LOOK, &MIDDLE_LOOK);
    }
    finish_click(hwnd, outcome);
}

/// The icon selected with the keyboard: runs at once, never waits for a second.
fn on_key(hwnd: HWND) {
    let action = tray_clicks::Actions::current().keyboard();
    let outcome = CLICKS.with(|c| c.borrow_mut().key(action, double_click_time(), Instant::now()));
    tray_clicks::log("main", "key", &outcome);
    finish_click(hwnd, outcome);
}

/// The middle button and the pointer now, for a look for a middle
/// double-click's second press (#1157). Also for the media icon.
fn middle_mouse() -> tray_clicks::Mouse {
    // SAFETY: plain queries; `at` is a live POINT on the stack.
    unsafe {
        let state = GetAsyncKeyState(i32::from(VK_MBUTTON.0));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        tray_clicks::Mouse { down: state < 0, pressed: state & 1 != 0, at: (at.x, at.y) }
    }
}

/// The system's double-click rectangle: how far apart two presses can be
/// and still be a double-click.
fn double_click_slop() -> (i32, i32) {
    // SAFETY: GetSystemMetrics has no preconditions.
    unsafe { (GetSystemMetrics(SM_CXDOUBLECLK), GetSystemMetrics(SM_CYDOUBLECLK)) }
}

/// Where a tray window keeps its look for a middle double-click's second press.
pub(super) type MiddleLook = std::thread::LocalKey<Cell<Option<tray_clicks::SecondPress>>>;

/// Starts looking at the middle button for a middle double-click's second
/// press, which Windows 11's tray may not report (#1157), every
/// [`MIDDLE_LOOK_MS`] on `hwnd`'s timer `timer` until the middle-click
/// stops waiting. Also for the media icon.
pub(super) fn start_middle_look(hwnd: HWND, timer: usize, look: &'static MiddleLook) {
    look.with(|l| l.set(Some(tray_clicks::SecondPress::start(middle_mouse(), Instant::now()))));
    // SAFETY: `hwnd` is one of our tray windows on this thread.
    unsafe {
        let _ = SetTimer(Some(hwnd), timer, MIDDLE_LOOK_MS, None);
    }
}

/// One look at the middle button, on `timer`: true when the second press
/// came. The look ends then, when the double-click time is up, or once the
/// middle-click no longer `waiting` (the tray reported the second press
/// itself, or the click ran).
pub(super) fn middle_look_tick(hwnd: HWND, timer: usize, look: &'static MiddleLook, waiting: bool) -> bool {
    let found = if waiting {
        look.with(|l| {
            let mut second = l.get()?;
            let found = second.look(middle_mouse(), Instant::now(), double_click_time(), double_click_slop());
            l.set(Some(second));
            Some(found)
        })
    } else {
        None
    };
    if found == Some(tray_clicks::Look::Waiting) {
        return false;
    }
    look.with(|l| l.set(None));
    // SAFETY: `hwnd` is one of our tray windows on this thread.
    unsafe {
        let _ = KillTimer(Some(hwnd), timer);
    }
    found == Some(tray_clicks::Look::Pressed)
}

fn run_click(hwnd: HWND, action: TrayClickAction) {
    match action {
        TrayClickAction::None => {}
        TrayClickAction::Menu => {
            let at = LAST_ANCHOR_PT.with(Cell::get).or_else(|| {
                let mut cur = POINT::default();
                // SAFETY: `cur` is a live POINT on the stack.
                unsafe { GetCursorPos(&mut cur) }.ok().map(|()| cur)
            });
            if let Some(at) = at {
                open_menu(hwnd, at);
            }
        }
        TrayClickAction::CommandPalette => {
            // As from the menu or the shortcut: the palette acts on the window that was in front.
            record_foreground_window();
            emit(TrayEvent::Click(TrayClickAction::CommandPalette));
        }
        action => emit(TrayEvent::Click(action)),
    }
}

/// Closes the media flyout if it's open without focus (opened on hover or
/// over a full-screen app), as a tray menu opens in its place. Also for the
/// media icon's menu (#1067).
pub(super) fn dismiss_unfocused_flyout() {
    if WATCH_FLYOUT_OUTSIDE.with(Cell::get) {
        WATCH_FLYOUT_OUTSIDE.with(|w| w.set(false));
        maybe_unhook_mouse(HWND(TRAY_HWND.load(Ordering::Acquire) as *mut _));
        emit(TrayEvent::FlyoutDismiss);
    }
}

/// The icon's menu at `at`, closing an unactivated flyout first.
fn open_menu(hwnd: HWND, at: POINT) {
    dismiss_unfocused_flyout();
    let _ = refresh_icon_rect(hwnd, Some(at));
    show_menu(hwnd, at.x, at.y);
}

fn show_menu(hwnd: HWND, x: i32, y: i32) {
    let Some(labels) = LABELS.with(|l| l.borrow().clone()) else { return };
    record_foreground_window();
    let to_wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (open, find, quit) = (to_wide(&labels.open), to_wide(&labels.find_phone), to_wide(&labels.quit));
    let now_playing = to_wide(&labels.now_playing);
    let palette = to_wide(&labels.command_palette);
    let shelf = to_wide(&labels.shelf);
    let show_island = to_wide(&labels.show_island);
    let take_photo = to_wide(&labels.take_photo);
    let scan_doc = to_wide(&labels.scan_document);
    let link = to_wide(&labels.open_link);
    let pause = to_wide(if crate::notifications::paused() {
        &labels.resume_notifications
    } else {
        &labels.pause_notifications
    });
    menus_follow_dark_mode();
    // SAFETY: the menu and strings outlive TrackPopupMenuEx; the menu is
    // destroyed afterwards. SetForegroundWindow/WM_NULL are the documented
    // way to make the menu close when clicking elsewhere.
    let command = unsafe {
        let Ok(menu): windows::core::Result<HMENU> = CreatePopupMenu() else { return };
        let find_flags = if CAN_FIND_PHONE.with(Cell::get) { MF_STRING } else { MF_STRING | MF_GRAYED };
        let _ = AppendMenuW(menu, find_flags, CMD_TAKE_PHOTO as usize, PCWSTR(take_photo.as_ptr()));
        let _ = AppendMenuW(menu, find_flags, CMD_SCAN_DOCUMENT as usize, PCWSTR(scan_doc.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN as usize, PCWSTR(open.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, CMD_NOW_PLAYING as usize, PCWSTR(now_playing.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, CMD_COMMAND_PALETTE as usize, PCWSTR(palette.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, CMD_SHELF as usize, PCWSTR(shelf.as_ptr()));
        if ISLAND_HIDDEN.with(Cell::get) {
            let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW_ISLAND as usize, PCWSTR(show_island.as_ptr()));
        }
        let _ = AppendMenuW(menu, find_flags, CMD_FIND_PHONE as usize, PCWSTR(find.as_ptr()));
        let _ = AppendMenuW(menu, find_flags, CMD_OPEN_LINK as usize, PCWSTR(link.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, CMD_PAUSE_NOTIFICATIONS as usize, PCWSTR(pause.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT as usize, PCWSTR(quit.as_ptr()));
        let _ = SetForegroundWindow(hwnd);
        let command =
            TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN).0, x, y, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        command.0 as u32
    };
    match command {
        CMD_TAKE_PHOTO => emit(TrayEvent::TakePhoto),
        CMD_SCAN_DOCUMENT => emit(TrayEvent::ScanDocument),
        CMD_OPEN => emit(TrayEvent::Open),
        CMD_NOW_PLAYING => emit(TrayEvent::NowPlaying),
        CMD_COMMAND_PALETTE => emit(TrayEvent::CommandPalette),
        CMD_SHELF => emit(TrayEvent::Shelf),
        CMD_SHOW_ISLAND => emit(TrayEvent::ShowIsland),
        CMD_FIND_PHONE => emit(TrayEvent::FindPhone),
        CMD_OPEN_LINK => emit(TrayEvent::OpenLinkOnPhone),
        CMD_PAUSE_NOTIFICATIONS => emit(TrayEvent::ToggleNotificationsPause),
        CMD_QUIT => emit(TrayEvent::Quit),
        _ => {}
    }
}

/// A menu at the pointer, owned by the tray's hidden window (the Nectar
/// Island's right-click menu): the index of the item picked, if any. `None`
/// items are separators. On the GUI thread, which owns that window. The app
/// that was in front gets the focus back afterwards: the Island never takes it.
pub fn popup_menu_at_cursor(items: &[Option<String>]) -> Option<usize> {
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw == 0 {
        return None;
    }
    let hwnd = HWND(raw as *mut _);
    let to_wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let labels: Vec<Option<Vec<u16>>> = items.iter().map(|i| i.as_deref().map(to_wide)).collect();
    menus_follow_dark_mode();
    // SAFETY: the menu and strings outlive TrackPopupMenuEx; the menu is
    // destroyed afterwards. The app just took the user's click, so it may
    // bring its window to the front, which is what makes the menu close when
    // clicking elsewhere (as in `show_menu`).
    let command = unsafe {
        let mut at = POINT::default();
        if GetCursorPos(&mut at).is_err() {
            return None;
        }
        let Ok(menu): windows::core::Result<HMENU> = CreatePopupMenu() else { return None };
        for (i, label) in labels.iter().enumerate() {
            let _ = match label {
                Some(text) => AppendMenuW(menu, MF_STRING, i + 1, PCWSTR(text.as_ptr())),
                None => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()),
            };
        }
        let before = GetForegroundWindow();
        let _ = SetForegroundWindow(hwnd);
        let command = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        if !before.0.is_null() && before != hwnd && GetForegroundWindow() == hwnd {
            let _ = SetForegroundWindow(before);
        }
        command.0
    };
    usize::try_from(command).ok().and_then(|c| c.checked_sub(1))
}

unsafe extern "system" fn foreground_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    record_foreground_window();
    let raw = TRAY_HWND.load(Ordering::Acquire);
    if raw == 0 {
        return;
    }
    for (watching, msg) in
        [(&WATCH_FLYOUT_OUTSIDE, WM_FLYOUT_DISMISS), (&WATCH_SHELF_OUTSIDE, WM_SHELF_DISMISS)]
    {
        if watching.with(Cell::get) {
            // SAFETY: Posts a dismiss notice to our tray window on the GUI thread.
            unsafe {
                let _ = PostMessageW(Some(HWND(raw as *mut _)), msg, WPARAM(0), LPARAM(0));
            }
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        CALLBACK_MESSAGE => {
            // NOTIFYICON_VERSION_4: the event is in LOWORD(lParam) and the
            // anchor point in wParam.
            let event = (lparam.0 & 0xFFFF) as u32;
            let x = i32::from((wparam.0 & 0xFFFF) as i16);
            let y = i32::from(((wparam.0 >> 16) & 0xFFFF) as i16);
            let pt = POINT { x, y };
            if x != 0 || y != 0 {
                LAST_ANCHOR_PT.with(|p| p.set(Some(pt)));
            }
            match event {
                NIN_SELECT => {
                    let _ = refresh_icon_rect(hwnd, Some(pt));
                    on_click(hwnd, Click::Left);
                }
                NIN_KEYSELECT => {
                    let _ = refresh_icon_rect(hwnd, Some(pt));
                    on_key(hwnd);
                }
                WM_LBUTTONDBLCLK => {
                    let _ = refresh_icon_rect(hwnd, Some(pt));
                    on_click(hwnd, Click::Double);
                }
                WM_MBUTTONUP => {
                    let _ = refresh_icon_rect(hwnd, Some(pt));
                    on_click(hwnd, Click::Middle);
                }
                WM_MBUTTONDBLCLK => {
                    let _ = refresh_icon_rect(hwnd, Some(pt));
                    on_click(hwnd, Click::MiddleDouble);
                }
                NIN_POPUPOPEN => {
                    if HOVER_FLYOUT.load(Ordering::Acquire) {
                        let _ = refresh_icon_rect(hwnd, Some(pt));
                        emit(TrayEvent::HoverOpen);
                    }
                }
                NIN_POPUPCLOSE => {
                    if HOVER_FLYOUT.load(Ordering::Acquire) {
                        emit(TrayEvent::HoverClose);
                    }
                }
                WM_MOUSEMOVE => {
                    // Windows doesn't send wheel events to tray icons, so while the pointer
                    // is on ours a low-level mouse hook picks them up. The timer removes the
                    // hook once the pointer leaves.
                    if WHEEL_ENABLED.load(Ordering::Acquire) {
                        if !WATCH_WHEEL.with(Cell::get) {
                            let _ = refresh_icon_rect(hwnd, Some(pt));
                            WATCH_WHEEL.with(|w| w.set(true));
                            sync_mouse_hook();
                        }
                        // SAFETY: `hwnd` is our tray window on this thread.
                        unsafe {
                            let _ = SetTimer(Some(hwnd), TIMER_MOUSE_HOOK, 200, None);
                        }
                    }
                }
                WM_CONTEXTMENU => open_menu(hwnd, pt),
                _ => {}
            }
            LRESULT(0)
        }
        WM_UPDATE_TRAY_MODE => {
            let mut data = icon_data(hwnd);
            data.uFlags = if HOVER_FLYOUT.load(Ordering::Acquire) { NIF_TIP } else { NIF_TIP | NIF_SHOWTIP };
            // SAFETY: `data` is initialized for our tray icon.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
            }
            if !WHEEL_ENABLED.load(Ordering::Acquire) {
                WATCH_WHEEL.with(|w| w.set(false));
                WHEEL_ACCUM.with(|a| a.set(0));
                // SAFETY: `hwnd` is our tray window.
                let _ = unsafe { KillTimer(Some(hwnd), TIMER_MOUSE_HOOK) };
                maybe_unhook_mouse(hwnd);
            }
            LRESULT(0)
        }
        WM_TRAY_WHEEL => {
            if WHEEL_ENABLED.load(Ordering::Acquire) {
                let delta = wparam.0 as isize as i32;
                let steps = WHEEL_ACCUM.with(|slot| {
                    let mut accum = slot.get();
                    if (accum > 0 && delta < 0) || (accum < 0 && delta > 0) {
                        accum = 0;
                    }
                    accum = accum.saturating_add(delta);
                    let steps = accum / 120;
                    slot.set(accum - steps * 120);
                    steps
                });
                if steps != 0 {
                    emit(TrayEvent::Wheel(steps));
                }
            }
            LRESULT(0)
        }
        WM_FLYOUT_DISMISS => {
            if WATCH_FLYOUT_OUTSIDE.with(Cell::get) {
                WATCH_FLYOUT_OUTSIDE.with(|w| w.set(false));
                maybe_unhook_mouse(hwnd);
                emit(TrayEvent::FlyoutDismiss);
            }
            LRESULT(0)
        }
        WM_SHELF_DISMISS => {
            if WATCH_SHELF_OUTSIDE.with(Cell::get) {
                WATCH_SHELF_OUTSIDE.with(|w| w.set(false));
                maybe_unhook_mouse(hwnd);
                emit(TrayEvent::ShelfDismiss);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_CLICK {
                let actions = tray_clicks::Actions::current();
                let outcome =
                    CLICKS.with(|c| c.borrow_mut().timer(actions, double_click_time(), Instant::now()));
                if !outcome.run.is_empty() {
                    tray_clicks::log("main", "timer", &outcome);
                }
                finish_click(hwnd, outcome);
            }
            if wparam.0 == TIMER_MIDDLE_LOOK {
                let waiting = CLICKS.with(|c| c.borrow().middle_waiting());
                if middle_look_tick(hwnd, TIMER_MIDDLE_LOOK, &MIDDLE_LOOK, waiting) {
                    dispatch_click(hwnd, Click::MiddleDouble, "second_press");
                }
            }
            if wparam.0 == TIMER_MOUSE_HOOK {
                let mut cur = POINT::default();
                // SAFETY: `cur` is a live stack POINT.
                let inside = unsafe { GetCursorPos(&mut cur) }.is_ok()
                    && tray_hook::point_in_rect(cur, ICON_RECT.with(Cell::get));
                if !inside || !WHEEL_ENABLED.load(Ordering::Acquire) {
                    WATCH_WHEEL.with(|w| w.set(false));
                    WHEEL_ACCUM.with(|a| a.set(0));
                    // SAFETY: `hwnd` is our tray window.
                    let _ = unsafe { KillTimer(Some(hwnd), TIMER_MOUSE_HOOK) };
                    maybe_unhook_mouse(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_UPDATE_HOTKEYS => {
            // SAFETY: `hwnd` is owned by this thread.
            unsafe { apply_hotkeys_on_window(hwnd) };
            LRESULT(0)
        }
        WM_REFRESH_ICON => {
            refresh_icon();
            super::badge::apply_overlay();
            LRESULT(0)
        }
        WM_HOTKEY => {
            record_foreground_window();
            match wparam.0 as i32 {
                HOTKEY_PHOTO_ID => emit(TrayEvent::TakePhoto),
                HOTKEY_SCAN_ID => emit(TrayEvent::ScanDocument),
                HOTKEY_PALETTE_ID => emit(TrayEvent::CommandPalette),
                HOTKEY_SHELF_ID => emit(TrayEvent::Shelf),
                HOTKEY_OTP_ID => emit(TrayEvent::TypeOtp),
                _ => {}
            }
            LRESULT(0)
        }
        WM_WTSSESSION_CHANGE => {
            if matches!(wparam.0 as u32, WTS_SESSION_LOCK | WTS_SESSION_UNLOCK) {
                crate::notifications::session_lock_changed();
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            if wparam.0 == PBT_APMRESUMEAUTOMATIC {
                emit(TrayEvent::Resumed);
            }
            // Plugged in or out, or battery saver turned on or off.
            if wparam.0 == PBT_APMPOWERSTATUSCHANGE {
                emit(TrayEvent::AppearanceChanged);
                crate::pc_battery::wake();
            }
            LRESULT(1)
        }
        WM_SETTINGCHANGE => {
            // SAFETY: for WM_SETTINGCHANGE, lParam is null or a valid
            // null-terminated string for the duration of the message.
            let area =
                if lparam.0 == 0 { None } else { unsafe { PCWSTR(lparam.0 as *const u16).to_string().ok() } };
            if area.as_deref() == Some("ImmersiveColorSet")
                || wparam.0 == SPI_SETCLIENTAREAANIMATION
                || wparam.0 == SPI_SETDESKWALLPAPER
            {
                emit(TrayEvent::AppearanceChanged);
            }
            // The taskbar may have gone light or dark, high contrast on or
            // off, or the scale may have changed; nothing is redrawn if the
            // icon would look the same.
            refresh_icon();
            LRESULT(0)
        }
        // A scale or display change: the taskbar may want another size. This
        // window is never shown, so it takes no suggested size.
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            refresh_icon();
            LRESULT(0)
        }
        // Explorer restarted: the tray is new and our icon must be re-added,
        // at the size the new taskbar asks for.
        m if m != 0 && m == TASKBAR_CREATED.with(Cell::get) => {
            refresh_icon();
            add_icon(hwnd);
            LRESULT(0)
        }
        // SAFETY: default handling for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Lets this app's Win32 menus (the tray's) follow Windows' dark mode (#740).
/// Windows only draws them dark for an app that asks, through uxtheme's
/// unnamed `SetPreferredAppMode` (ordinal 135 since Windows 10 1903, which
/// File Explorer and Notepad use too); `FlushMenuThemes` (136) applies it.
pub(super) fn menus_follow_dark_mode() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // Ordinal 135 meant something else before build 18362.
        let build = super::os_version().rsplit('.').next().and_then(|b| b.parse::<u32>().ok()).unwrap_or(0);
        if build < 18362 {
            return;
        }
        // SAFETY: uxtheme stays loaded for the process; the two entry points
        // have these signatures on every build since 18362.
        unsafe {
            use windows::{
                Win32::System::LibraryLoader::{
                    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
                },
                core::{PCSTR, w},
            };
            const ALLOW_DARK: i32 = 1;
            let Ok(uxtheme) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else {
                return;
            };
            if let Some(set_mode) = GetProcAddress(uxtheme, PCSTR(std::ptr::without_provenance(135))) {
                let set_mode = std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    unsafe extern "system" fn(i32) -> i32,
                >(set_mode);
                set_mode(ALLOW_DARK);
            }
            if let Some(flush) = GetProcAddress(uxtheme, PCSTR(std::ptr::without_provenance(136))) {
                let flush = std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    unsafe extern "system" fn(),
                >(flush);
                flush();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_and_invalid_hotkey_specs() {
        let (mods, vk) = parse_hotkey("Ctrl+Alt+C").expect("Ctrl+Alt+C");
        assert_eq!(mods, MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0);
        assert_eq!(vk, u32::from(b'C'));

        let (mods, vk) = parse_hotkey("Ctrl+Alt+Space").expect("Ctrl+Alt+Space");
        assert_eq!(mods, MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0);
        assert_eq!(vk, 0x20);

        let (mods, vk) = parse_hotkey(" ctrl + shift + f10 ").expect("ctrl+shift+f10");
        assert_eq!(mods, MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0);
        assert_eq!(vk, 0x79);

        assert!(parse_hotkey("").is_none());
        assert!(parse_hotkey("none").is_none());
        assert!(parse_hotkey("C").is_none());
        assert!(parse_hotkey("Ctrl+Alt").is_none());
        assert!(parse_hotkey("Ctrl+Alt+C+D").is_none());
    }

    #[test]
    fn punctuation_keys_can_be_shortcuts() {
        // Left Ctrl+` for the Shelf (#1281), and the other punctuation keys.
        assert_eq!(parse_hotkey("Ctrl+`"), Some((MOD_CONTROL.0 | MOD_NOREPEAT.0, 0xC0)));
        assert_eq!(parse_hotkey("Ctrl+Shift+`"), Some((MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0, 0xC0)));
        assert_eq!(parse_hotkey("Ctrl+Alt+/"), Some((MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0, 0xBF)));
        assert_eq!(parse_hotkey("Win+;"), Some((MOD_WIN.0 | MOD_NOREPEAT.0, 0xBA)));
        assert_eq!(parse_hotkey("Ctrl+["), Some((MOD_CONTROL.0 | MOD_NOREPEAT.0, 0xDB)));
        assert_eq!(parse_hotkey("Ctrl+\\"), Some((MOD_CONTROL.0 | MOD_NOREPEAT.0, 0xDC)));
        assert_eq!(parse_hotkey("Ctrl+grave"), Some((MOD_CONTROL.0 | MOD_NOREPEAT.0, 0xC0)));
        assert!(parse_hotkey("`").is_none(), "still needs a modifier");
        assert!(parse_hotkey("Ctrl+`+C").is_none(), "one key only");
        assert!(parse_hotkey("Ctrl++").is_none(), "+ splits the keys");
        assert!(parse_hotkey("Ctrl+@").is_none());
    }

    #[test]
    fn a_punctuation_key_follows_the_keyboard_layout_when_it_can() {
        // The UK layout types ` with VK_OEM_8 and no modifier.
        assert_eq!(vk_from_scan(0xC0, 0x00DF), 0xDF);
        // The US layout: the same key.
        assert_eq!(vk_from_scan(0xC0, 0x00C0), 0xC0);
        // Not on this layout, or only with Shift or AltGr: the US key.
        assert_eq!(vk_from_scan(0xC0, -1), 0xC0);
        assert_eq!(vk_from_scan(0xBF, 0x0137), 0xBF, "Shift+7 types / on a German keyboard");
        assert_eq!(vk_from_scan(0xDB, 0x0638), 0xDB, "AltGr+8");
    }
}
