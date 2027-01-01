// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
                GetSystemMetrics, GetTopWindow, GetWindow, GetWindowLongW, GetWindowRect,
                GetWindowThreadProcessId, HICON, HMENU, HWND_TOPMOST, ICONINFO, InternalGetWindowText,
                IsIconic, IsWindow, IsWindowVisible, KillTimer, MF_GRAYED, MF_SEPARATOR, MF_STRING,
                PostMessageW, RegisterClassExW, RegisterWindowMessageW, SM_CXDOUBLECLK, SM_CXSMICON,
                SM_CYDOUBLECLK, SW_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow,
                SetMenuDefaultItem, SetTimer, SetWindowLongW, SetWindowPos, ShowWindow, TPM_BOTTOMALIGN,
                TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WINDOW_EX_STYLE, WINEVENT_OUTOFCONTEXT,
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
    beside_shortcuts::Action,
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
    /// A shortcut for the phone beside the PC.
    Beside(Action),
    /// The shortcut of the saved adb command with this number.
    AdbCommand(u64),
    TakePhoto,
    ScanDocument,
    FindPhone,
    /// Open the link on the clipboard on the phone.
    OpenLinkOnPhone,
    ToggleNotificationsPause,
    /// Clear every phone's notifications: the Notifications page asks first.
    ClearNotifications,
    ShowIsland,
    /// A phone views this PC: end it.
    StopSharing,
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
    pub clear_notifications: String,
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
const WM_SYNC_TRAY_VISIBILITY: u32 = WM_APP + 8;
/// The wheel over the media tray icon, seen by the mouse hook (#1854).
pub(super) const WM_MEDIA_WHEEL: u32 = WM_APP + 9;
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
const HOTKEY_SWITCH_ID: i32 = 106;
const HOTKEY_LOCK_PHONE_ID: i32 = 107;
const HOTKEY_BESIDE_LEFT_ID: i32 = 108;
const HOTKEY_BESIDE_RIGHT_ID: i32 = 109;
const HOTKEY_BESIDE_TOP_ID: i32 = 110;
const HOTKEY_STAY_ID: i32 = 111;
/// The saved adb commands' shortcuts, from here on.
const HOTKEY_ADB_ID: i32 = 200;
const HOTKEY_IDS: [i32; 11] = [
    HOTKEY_PHOTO_ID,
    HOTKEY_SCAN_ID,
    HOTKEY_PALETTE_ID,
    HOTKEY_SHELF_ID,
    HOTKEY_OTP_ID,
    HOTKEY_SWITCH_ID,
    HOTKEY_LOCK_PHONE_ID,
    HOTKEY_BESIDE_LEFT_ID,
    HOTKEY_BESIDE_RIGHT_ID,
    HOTKEY_BESIDE_TOP_ID,
    HOTKEY_STAY_ID,
];

/// Every ID a shortcut can have.
fn hotkey_ids() -> impl Iterator<Item = i32> {
    HOTKEY_IDS.into_iter().chain((HOTKEY_ADB_ID..).take(crate::adb_commands::MAX_SAVED))
}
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
const CMD_STOP_SHARING: u32 = 12;
const CMD_CLEAR_NOTIFICATIONS: u32 = 13;
const PBT_APMRESUMEAUTOMATIC: usize = 0x12;
const PBT_APMPOWERSTATUSCHANGE: usize = 0x0A;
/// NIN_SELECT | NINF_KEY (shellapi.h): the icon was activated with the keyboard.
const NIN_KEYSELECT: u32 = NIN_SELECT | 0x1;
const SPI_SETCLIENTAREAANIMATION: usize = 0x1043;
const SPI_SETHIGHCONTRAST: usize = 0x0043;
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
/// The keys of the shortcuts for the phone beside the PC.
static BESIDE_HOTKEYS: Mutex<Option<crate::beside_shortcuts::Keys>> = Mutex::new(None);
/// The shortcuts of saved adb commands, the first with [`HOTKEY_ADB_ID`].
static ADB_HOTKEYS: Mutex<Vec<crate::adb_commands::Shortcut>> = Mutex::new(Vec::new());
/// The numbers of the commands they were registered for, in the same order.
static ADB_REGISTERED: Mutex<Vec<u64>> = Mutex::new(Vec::new());

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = RefCell::new(None);
    static LABELS: RefCell<Option<MenuLabels>> = const { RefCell::new(None) };
    static CAN_FIND_PHONE: Cell<bool> = const { Cell::new(false) };
    static CAN_CLEAR: Cell<bool> = const { Cell::new(false) };
    static ISLAND_HIDDEN: Cell<bool> = const { Cell::new(false) };
    static BATTERY_ROWS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static TOOLTIP: RefCell<String> = const { RefCell::new(String::new()) };
    static ICON: Cell<HICON> = Cell::new(HICON::default());
    /// Whether the icon is currently registered in the notification area.
    static ICON_ADDED: Cell<bool> = const { Cell::new(false) };
    /// What the icon in `ICON` was drawn for, so a redraw that would draw
    /// the same pixels is skipped.
    static ICON_LOOK: Cell<Option<IconLook>> = const { Cell::new(None) };
    static FG_HOOK: Cell<HWINEVENTHOOK> = Cell::new(HWINEVENTHOOK::default());
    static WATCH_WHEEL: Cell<bool> = const { Cell::new(false) };
    /// The pointer is on the media tray icon and its wheel does something.
    static WATCH_MEDIA_WHEEL: Cell<bool> = const { Cell::new(false) };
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

mod clicks;
mod flyout;
mod focus;
mod hotkeys;
mod icon;

use super::{high_contrast_ink, media_tray, taskbar_light};
pub use clicks::*;
pub use flyout::*;
pub use focus::*;
pub use hotkeys::*;
pub use icon::*;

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
        if !is_hidden() {
            ensure_current_icon();
            add_icon(hwnd);
        }
        Ok(Tray { hwnd })
    }

    pub fn set_batteries(&self, rows: &[String]) {
        BATTERY_ROWS.with(|r| rows.clone_into(&mut r.borrow_mut()));
    }

    pub fn set_tooltip(&self, text: &str) {
        TOOLTIP.with(|t| *t.borrow_mut() = text.to_owned());
        if !ICON_ADDED.with(Cell::get) {
            return;
        }
        let mut data = icon_data(self.hwnd);
        data.uFlags = if HOVER_FLYOUT.load(Ordering::Acquire) { NIF_TIP } else { NIF_TIP | NIF_SHOWTIP };
        // SAFETY: data is fully initialized for this window's icon.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// The menu reads this when it opens.
    pub fn set_notifications_paused(&self, _paused: bool) {}

    /// Whether "Find phone" is offered (a phone is paired).
    pub fn set_find_phone_enabled(&self, enabled: bool) {
        CAN_FIND_PHONE.with(|c| c.set(enabled));
    }

    /// Whether "Clear phone notifications" is offered (there are some).
    pub fn set_can_clear_notifications(&self, can: bool) {
        CAN_CLEAR.with(|c| c.set(can));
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
        WATCH_MEDIA_WHEEL.with(|w| w.set(false));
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
            for id in hotkey_ids() {
                let _ = UnregisterHotKey(Some(self.hwnd), id);
            }
            let hook = FG_HOOK.with(|h| h.replace(HWINEVENTHOOK::default()));
            if !hook.is_invalid() {
                let _ = UnhookWinEvent(hook);
            }
            if ICON_ADDED.with(|a| a.replace(false)) {
                let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            }
            let _ = DestroyWindow(self.hwnd);
            let icon = ICON.with(|i| i.replace(HICON::default()));
            if !icon.is_invalid() {
                let _ = DestroyIcon(icon);
            }
        }
        HANDLER.with(|h| *h.borrow_mut() = None);
    }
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
            if ICON_ADDED.with(Cell::get) {
                let mut data = icon_data(hwnd);
                data.uFlags =
                    if HOVER_FLYOUT.load(Ordering::Acquire) { NIF_TIP } else { NIF_TIP | NIF_SHOWTIP };
                // SAFETY: `data` is initialized for our tray icon.
                unsafe {
                    let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
                }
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
                    let mut left = slot.get();
                    let steps = crate::media_tray::wheel_notches(&mut left, delta);
                    slot.set(left);
                    steps
                });
                if steps != 0 {
                    emit(TrayEvent::Wheel(steps));
                }
            }
            LRESULT(0)
        }
        WM_MEDIA_WHEEL => {
            media_tray::on_wheel(wparam.0 as isize as i32);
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
        WM_SYNC_TRAY_VISIBILITY => {
            sync_visibility(hwnd);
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
                HOTKEY_SWITCH_ID => emit(TrayEvent::Beside(Action::Switch)),
                HOTKEY_LOCK_PHONE_ID => emit(TrayEvent::Beside(Action::Lock)),
                HOTKEY_BESIDE_LEFT_ID => emit(TrayEvent::Beside(Action::Left)),
                HOTKEY_BESIDE_RIGHT_ID => emit(TrayEvent::Beside(Action::Right)),
                HOTKEY_BESIDE_TOP_ID => emit(TrayEvent::Beside(Action::Top)),
                HOTKEY_STAY_ID => emit(TrayEvent::Beside(Action::Stay)),
                id => {
                    if let Some(number) = hotkeys::adb_command_of(id) {
                        emit(TrayEvent::AdbCommand(number));
                    }
                }
            }
            LRESULT(0)
        }
        WM_WTSSESSION_CHANGE => {
            if wparam.0 as u32 == WTS_SESSION_LOCK {
                crate::pointer_out::session_locked();
            }
            if wparam.0 as u32 == WTS_SESSION_UNLOCK {
                crate::pointer_out::screens_changed();
            }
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
                || wparam.0 == SPI_SETHIGHCONTRAST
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
            crate::pointer_out::screens_changed();
            super::extra_monitor::screens_changed();
            LRESULT(0)
        }
        // Explorer restarted: the tray is new and our icon must be re-added,
        // at the size the new taskbar asks for, unless hidden by preference.
        m if m != 0 && m == TASKBAR_CREATED.with(Cell::get) => {
            ICON_ADDED.with(|a| a.set(false));
            if !is_hidden() {
                ensure_current_icon();
                add_icon(hwnd);
            }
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
mod tests;
