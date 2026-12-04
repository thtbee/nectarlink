// SPDX-License-Identifier: GPL-3.0-or-later
//! Screen-edge file drop trigger and `IDropTarget` on Windows.
//!
//! When enabled in Settings, a tiny invisible trigger strip at the chosen screen
//! edge stays completely click-through (`WS_EX_TRANSPARENT`) until the user
//! drags from inside a window toward that outer screen edge. Windows OLE
//! `DoDragDrop` then enters our `IDropTarget` with `CF_HDROP`, sliding out
//! `EdgeDropWindow.qml` so dropping sends the files straight to the active
//! phone (or shows a toast if no phone is online) without stealing focus.

use std::{
    cell::Cell,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU8, AtomicU32, Ordering},
    },
};

use windows::{
    Win32::{
        Foundation::{
            COLORREF, DRAGDROP_E_INVALIDHWND, HWND, LPARAM, LRESULT, POINT, POINTL, RECT, S_OK, WPARAM,
        },
        Graphics::Gdi::{
            EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
            MonitorFromPoint,
        },
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL},
            LibraryLoader::GetModuleHandleW,
            Memory::{GlobalLock, GlobalUnlock},
            Ole::{
                CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
                OleInitialize, OleUninitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::{MK_LBUTTON, MK_RBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS},
            Threading::{GetCurrentProcessId, GetCurrentThreadId},
        },
        UI::{
            HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON, VK_SHIFT},
            Shell::{
                DragQueryFileW, HDROP, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
            },
            WindowsAndMessaging::{
                CW_USEDEFAULT, CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDNEXT,
                GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetDesktopWindow, GetForegroundWindow, GetMessageW,
                GetShellWindow, GetTopWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextW,
                GetWindowThreadProcessId, HHOOK, HWND_TOPMOST, IsIconic, IsZoomed, KillTimer, LWA_ALPHA, MSG,
                MSLLHOOKSTRUCT, PostMessageW, PostThreadMessageW, RegisterClassExW, SW_HIDE,
                SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
                SetLayeredWindowAttributes, SetTimer, SetWindowLongW, SetWindowPos, SetWindowsHookExW,
                ShowWindow, UnhookWindowsHookEx, WH_MOUSE_LL, WM_APP, WM_LBUTTONDOWN, WM_LBUTTONUP,
                WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW, WS_CAPTION,
                WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
                WS_POPUP, WS_THICKFRAME,
            },
        },
    },
    core::{Ref, w},
};

const WM_APP_BTN_DOWN: u32 = WM_APP + 1;
const WM_APP_ARM: u32 = WM_APP + 2;
const WM_APP_DISARM: u32 = WM_APP + 3;
const WM_APP_SIDE_CHANGED: u32 = WM_APP + 4;
const WM_APP_MONITOR_CHANGED: u32 = WM_APP + 5;
const WM_APP_SYNC_CAPTURE: u32 = WM_APP + 6;
const TIMER_WATCHDOG: usize = 1;

const STRIP_WIDTH_PX: i32 = 4;
const SCROLLBAR_GUARD_LOGICAL: i32 = 17;
const DRAG_THRESHOLD_PX: i32 = 16;
// Logical size of EdgeDropWindow.qml, before Qt processes a monitor DPI change.
const PILL_WINDOW_W_LOGICAL: i32 = 296;
const PILL_WINDOW_H_LOGICAL: i32 = 64;
const PILL_CAPTURE_W_LOGICAL: i32 = 310;
const PILL_CAPTURE_H_LOGICAL: i32 = 76;

/// Which outer edge of the monitor hosts the file drop pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn parse(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("left") { Self::Left } else { Self::Right }
    }

    fn as_u8(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }

    fn from_u8(v: u8) -> Self {
        if v == 0 { Self::Left } else { Self::Right }
    }
}

struct WorkerHandle {
    tid: u32,
    cancelled: Arc<AtomicBool>,
}

static ENABLED_IN_SETTINGS: AtomicBool = AtomicBool::new(false);
static PHONE_CONNECTED: AtomicBool = AtomicBool::new(false);
static SIDE_U8: AtomicU8 = AtomicU8::new(1);

static WORKER: Mutex<Option<WorkerHandle>> = Mutex::new(None);
static TRIGGER_HWND: AtomicIsize = AtomicIsize::new(0);

// Hook -> worker thread shared atomics (read with relaxed ordering in hook).
static DRAG_BTN_DOWN: AtomicBool = AtomicBool::new(false);
static DOWN_X: AtomicI32 = AtomicI32::new(0);
static DOWN_Y: AtomicI32 = AtomicI32::new(0);
static STARTED_AT_EDGE: AtomicBool = AtomicBool::new(false);
static ARMED: AtomicBool = AtomicBool::new(false);
static ARM_SUPPRESSED: AtomicBool = AtomicBool::new(false);
static IN_DROP_SESSION: AtomicBool = AtomicBool::new(false);
static NO_BTN_TICKS: AtomicU8 = AtomicU8::new(0);
static OLE_HEARTBEAT: AtomicU8 = AtomicU8::new(0);
static HAS_OUTER_EDGE: AtomicBool = AtomicBool::new(false);
static EDGE_X: AtomicI32 = AtomicI32::new(0);
static EDGE_MIN_Y: AtomicI32 = AtomicI32::new(0);
static EDGE_MAX_Y: AtomicI32 = AtomicI32::new(0);
static MON_LEFT: AtomicI32 = AtomicI32::new(0);
static MON_RIGHT: AtomicI32 = AtomicI32::new(0);
static MON_TOP: AtomicI32 = AtomicI32::new(0);
static MON_BOTTOM: AtomicI32 = AtomicI32::new(0);

static ACTIVE_WORK: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);
static ACTIVE_PILL_RECT: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);
static ACTIVE_CURSOR_Y: AtomicI32 = AtomicI32::new(0);
static ACTIVE_SIDE: AtomicU8 = AtomicU8::new(1);
static ACTIVE_DPI: AtomicU32 = AtomicU32::new(96);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn current_side() -> Side {
    Side::from_u8(SIDE_U8.load(Ordering::Relaxed))
}

fn has_online_phone() -> bool {
    let Some(host) = crate::core_host::try_host() else {
        return false;
    };
    host.hub.read(|s| s.devices.iter().any(|d| matches!(d.link, nectarlink_core::LinkState::Online { .. })))
}

/// Updates settings state (`enabled`, `"left"` or `"right"`) and starts or
/// stops the background edge-drop hook accordingly.
pub fn configure(enabled: bool, side: &str) {
    let parsed_side = Side::parse(side);
    SIDE_U8.store(parsed_side.as_u8(), Ordering::Relaxed);
    ENABLED_IN_SETTINGS.store(enabled, Ordering::Relaxed);
    PHONE_CONNECTED.store(has_online_phone(), Ordering::Relaxed);
    sync_running();
    let hwnd_raw = TRIGGER_HWND.load(Ordering::Acquire);
    if hwnd_raw != 0 {
        // SAFETY: `hwnd_raw` is cleared before DestroyWindow on the worker thread.
        let _ = unsafe {
            PostMessageW(Some(HWND(hwnd_raw as *mut _)), WM_APP_SIDE_CHANGED, WPARAM(0), LPARAM(0))
        };
    }
}

/// Refreshes the edge-drop worker gate and pill online state when devices connect or disconnect.
pub fn on_event(event: &nectarlink_core::NodeEvent) {
    use nectarlink_core::NodeEvent;
    if matches!(
        event,
        NodeEvent::LinkChanged { .. } | NodeEvent::DeviceRemoved(_) | NodeEvent::DeviceAdded(_)
    ) {
        PHONE_CONNECTED.store(has_online_phone(), Ordering::Relaxed);
        sync_running();
        if IN_DROP_SESSION.load(Ordering::Acquire) {
            crate::bridge::app::on_edge_drop_link_changed();
        }
    }
}

/// Stops the edge-drop hook and destroys its trigger window on app shutdown.
pub fn stop() {
    ENABLED_IN_SETTINGS.store(false, Ordering::Relaxed);
    sync_running();
}

fn should_run_worker(enabled_in_settings: bool, phone_connected: bool) -> bool {
    enabled_in_settings && phone_connected
}

fn should_accept_drag_enter(enabled_in_settings: bool, phone_connected: bool, has_files: bool) -> bool {
    enabled_in_settings && phone_connected && has_files
}

fn sync_running() {
    let mut guard = lock(&WORKER);
    let want = should_run_worker(
        ENABLED_IN_SETTINGS.load(Ordering::Relaxed),
        PHONE_CONNECTED.load(Ordering::Relaxed),
    );
    match (want, guard.as_ref()) {
        (true, None) => {
            *guard = start_worker();
        }
        (false, Some(worker)) => stop_worker(worker),
        _ => {}
    }
}

fn stop_worker(worker: &WorkerHandle) {
    if !worker.cancelled.swap(true, Ordering::AcqRel) {
        // OLE can still be dispatching drag callbacks on this STA. Leave the
        // worker slot occupied until cleanup finishes and let the caller return.
        // SAFETY: this is the message queue of our worker thread.
        let _ = unsafe { PostThreadMessageW(worker.tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

fn reset_hook_atomics() {
    DRAG_BTN_DOWN.store(false, Ordering::Relaxed);
    STARTED_AT_EDGE.store(false, Ordering::Relaxed);
    ARMED.store(false, Ordering::Relaxed);
    ARM_SUPPRESSED.store(false, Ordering::Relaxed);
    IN_DROP_SESSION.store(false, Ordering::Relaxed);
    NO_BTN_TICKS.store(0, Ordering::Relaxed);
    OLE_HEARTBEAT.store(0, Ordering::Relaxed);
}

fn start_worker() -> Option<WorkerHandle> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let cancelled = Arc::new(AtomicBool::new(false));
    let worker_cancelled = Arc::clone(&cancelled);
    std::thread::Builder::new()
        .name("edge-drop".into())
        .spawn(move || worker_main(tx, worker_cancelled))
        .ok()?;
    match rx.recv_timeout(std::time::Duration::from_secs(5)) {
        Ok(Some(tid)) => Some(WorkerHandle { tid, cancelled }),
        Ok(None) => None,
        Err(_) => {
            tracing::warn!(
                "screen-edge drop took over 5 s to start; it stays off until it's turned on again or a phone reconnects"
            );
            cancelled.store(true, Ordering::Release);
            if let Ok(Some(tid)) = rx.try_recv() {
                // SAFETY: `tid` is our worker thread that just became ready before seeing `cancelled`.
                let _ = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
            }
            None
        }
    }
}

fn worker_main(ready: std::sync::mpsc::SyncSender<Option<u32>>, cancelled: Arc<AtomicBool>) {
    // SAFETY: STA COM initialization required for `RegisterDragDrop` on this thread.
    let ole_ok = unsafe { OleInitialize(None) }.is_ok();
    if !ole_ok {
        let _ = ready.send(None);
        return;
    }

    let hwnd = create_trigger_window();
    if hwnd.0.is_null() {
        // SAFETY: matches successful `OleInitialize` above.
        unsafe { OleUninitialize() };
        let _ = ready.send(None);
        return;
    }

    let target: IDropTarget =
        EdgeDropTarget { hwnd, has_files: Cell::new(false), cancelled: Arc::clone(&cancelled) }.into();
    // SAFETY: `hwnd` is a live window owned by this STA thread and `target` implements `IDropTarget`.
    if unsafe { RegisterDragDrop(hwnd, &target) }.is_err() {
        // SAFETY: `hwnd` is valid and owned by this thread.
        let _ = unsafe { DestroyWindow(hwnd) };
        // SAFETY: matches successful `OleInitialize` above.
        unsafe { OleUninitialize() };
        let _ = ready.send(None);
        return;
    }

    // SAFETY: `mouse_hook` is a valid low-level hook proc for this thread's message loop.
    let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0) }.ok();
    if hook.is_none() {
        let _ = unsafe { RevokeDragDrop(hwnd) };
        let _ = unsafe { DestroyWindow(hwnd) };
        unsafe { OleUninitialize() };
        let _ = ready.send(None);
        return;
    }

    if cancelled.load(Ordering::Acquire)
        || TRIGGER_HWND.compare_exchange(0, hwnd.0 as isize, Ordering::AcqRel, Ordering::Acquire).is_err()
    {
        if !cancelled.load(Ordering::Acquire) {
            tracing::warn!("screen-edge drop didn't start: an earlier start is still shutting down");
        }
        cleanup_worker(hwnd, hook);
        let _ = ready.send(None);
        return;
    }

    // SAFETY: no preconditions.
    let tid = unsafe { GetCurrentThreadId() };
    let published = ready.send(Some(tid)).is_ok();
    if published {
        let mut msg = MSG::default();
        // SAFETY: standard Win32 message loop for this thread's window and hook.
        while !cancelled.load(Ordering::Acquire) && unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
            match msg.message {
                WM_APP_BTN_DOWN => {
                    let pt = POINT { x: msg.wParam.0 as i32, y: msg.lParam.0 as i32 };
                    update_monitor_for_point(hwnd, pt, true);
                }
                WM_APP_MONITOR_CHANGED => {
                    let pt = POINT { x: msg.wParam.0 as i32, y: msg.lParam.0 as i32 };
                    update_monitor_for_point(hwnd, pt, false);
                }
                WM_APP_ARM => {
                    let y = msg.lParam.0 as i32;
                    arm_trigger(hwnd, y);
                }
                WM_APP_DISARM if !IN_DROP_SESSION.load(Ordering::Acquire) => {
                    disarm_trigger(hwnd);
                }
                WM_APP_SIDE_CHANGED if !IN_DROP_SESSION.load(Ordering::Acquire) => {
                    disarm_trigger(hwnd);
                }
                WM_APP_SYNC_CAPTURE if IN_DROP_SESSION.load(Ordering::Acquire) => {
                    sync_capture_to_pill_rect(hwnd);
                }
                _ => {}
            }
            // SAFETY: `msg` came from `GetMessageW`.
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::TranslateMessage(&msg);
                windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
            }
        }
    }

    TRIGGER_HWND.store(0, Ordering::Release);
    if IN_DROP_SESSION.swap(false, Ordering::AcqRel) {
        crate::bridge::app::on_edge_drop_leave();
    }
    reset_hook_atomics();
    cleanup_worker(hwnd, hook);
    if published {
        let mut guard = lock(&WORKER);
        if guard.as_ref().is_some_and(|worker| worker.tid == tid) {
            *guard = None;
            drop(guard);
            if cancelled.load(Ordering::Acquire) {
                sync_running();
            }
        }
    }
}

fn cleanup_worker(hwnd: HWND, hook: Option<HHOOK>) {
    if let Some(h) = hook {
        // SAFETY: `h` was returned by `SetWindowsHookExW`.
        let _ = unsafe { UnhookWindowsHookEx(h) };
    }
    // SAFETY: balances `RegisterDragDrop` on the same thread/window.
    let _ = unsafe { RevokeDragDrop(hwnd) };
    // SAFETY: `hwnd` is owned by this thread.
    let _ = unsafe { DestroyWindow(hwnd) };
    // SAFETY: balances `OleInitialize` above.
    unsafe { OleUninitialize() };
}

fn create_trigger_window() -> HWND {
    // SAFETY: `GetModuleHandleW(None)` returns the current executable's HINSTANCE.
    let hinstance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let class_name = w!("NectarLinkEdgeDropTrigger");
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(trigger_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: class_name,
        ..Default::default()
    };
    // SAFETY: valid WNDCLASSEXW; repeated registrations safely fail/return existing atom.
    unsafe { RegisterClassExW(&wc) };

    let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
    // SAFETY: creates a top-level tool window owned by this thread.
    let hwnd = unsafe {
        CreateWindowExW(
            ex,
            class_name,
            w!("NectarLinkEdgeDropTrigger"),
            WS_POPUP,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            STRIP_WIDTH_PX,
            100,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
    }
    .unwrap_or_default();

    if !hwnd.0.is_null() {
        // SAFETY: `hwnd` has `WS_EX_LAYERED`; alpha 1/255 keeps it invisible while hit-testable when armed.
        let _ = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA) };
    }
    hwnd
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WatchdogAction {
    None,
    DisarmOnly,
    AbortDropSession,
}

fn watchdog_step(
    btn_down: bool,
    in_drop_session: bool,
    ole_heartbeat: &mut u8,
    no_btn_ticks: &mut u8,
) -> WatchdogAction {
    let recent_ole_activity = in_drop_session && *ole_heartbeat > 0;
    *ole_heartbeat = ole_heartbeat.saturating_sub(1);
    if btn_down || recent_ole_activity {
        *no_btn_ticks = 0;
        return WatchdogAction::None;
    }
    if !in_drop_session {
        *no_btn_ticks = 0;
        return WatchdogAction::DisarmOnly;
    }
    *no_btn_ticks = no_btn_ticks.saturating_add(1);
    if *no_btn_ticks >= 2 {
        *no_btn_ticks = 0;
        WatchdogAction::AbortDropSession
    } else {
        WatchdogAction::None
    }
}

fn note_ole_activity(keys: MODIFIERKEYS_FLAGS) {
    // Pen and touch may have neither async mouse state nor an OLE button
    // flag. Any callback is a heartbeat. A button flag grants one extra tick,
    // but stale flags cannot keep an abandoned drag alive indefinitely.
    let ticks = if keys.0 & (MK_LBUTTON.0 | MK_RBUTTON.0) != 0 { 2 } else { 1 };
    OLE_HEARTBEAT.store(ticks, Ordering::Relaxed);
}

unsafe extern "system" fn trigger_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_TIMER && wparam.0 == TIMER_WATCHDOG {
        // SAFETY: `GetAsyncKeyState` has no preconditions.
        let ldown = (unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) }) < 0;
        // SAFETY: `GetAsyncKeyState` has no preconditions.
        let rdown = (unsafe { GetAsyncKeyState(i32::from(VK_RBUTTON.0)) }) < 0;
        let mut ticks = NO_BTN_TICKS.load(Ordering::Relaxed);
        let mut heartbeat = OLE_HEARTBEAT.load(Ordering::Relaxed);
        let action = watchdog_step(
            ldown || rdown,
            IN_DROP_SESSION.load(Ordering::Acquire),
            &mut heartbeat,
            &mut ticks,
        );
        OLE_HEARTBEAT.store(heartbeat, Ordering::Relaxed);
        NO_BTN_TICKS.store(ticks, Ordering::Relaxed);
        match action {
            WatchdogAction::None => {}
            WatchdogAction::DisarmOnly => {
                DRAG_BTN_DOWN.store(false, Ordering::Relaxed);
                ARMED.store(false, Ordering::Relaxed);
                STARTED_AT_EDGE.store(false, Ordering::Relaxed);
                disarm_trigger(hwnd);
            }
            WatchdogAction::AbortDropSession => {
                IN_DROP_SESSION.store(false, Ordering::Release);
                DRAG_BTN_DOWN.store(false, Ordering::Relaxed);
                ARMED.store(false, Ordering::Release);
                STARTED_AT_EDGE.store(false, Ordering::Relaxed);
                disarm_trigger(hwnd);
                crate::bridge::app::on_edge_drop_leave();
            }
        }
        return LRESULT(0);
    }
    // SAFETY: forwards unhandled messages to `DefWindowProcW`.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        // SAFETY: `lparam` points to an `MSLLHOOKSTRUCT` when `code == HC_ACTION` (>= 0).
        let ms = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let pt = ms.pt;
        match msg {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                ARM_SUPPRESSED.store(false, Ordering::Relaxed);
                DOWN_X.store(pt.x, Ordering::Relaxed);
                DOWN_Y.store(pt.y, Ordering::Relaxed);
                STARTED_AT_EDGE.store(false, Ordering::Relaxed);
                DRAG_BTN_DOWN.store(true, Ordering::Relaxed);
                let hwnd_raw = TRIGGER_HWND.load(Ordering::Acquire);
                if hwnd_raw != 0 {
                    // SAFETY: `hwnd_raw` is valid while worker runs.
                    let _ = unsafe {
                        PostMessageW(
                            Some(HWND(hwnd_raw as *mut _)),
                            WM_APP_BTN_DOWN,
                            WPARAM(pt.x as usize),
                            LPARAM(pt.y as isize),
                        )
                    };
                }
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                DRAG_BTN_DOWN.store(false, Ordering::Relaxed);
                STARTED_AT_EDGE.store(false, Ordering::Relaxed);
                if ARMED.swap(false, Ordering::AcqRel) && !IN_DROP_SESSION.load(Ordering::Acquire) {
                    let hwnd_raw = TRIGGER_HWND.load(Ordering::Acquire);
                    if hwnd_raw != 0 {
                        // SAFETY: `hwnd_raw` is valid while worker runs.
                        let _ = unsafe {
                            PostMessageW(Some(HWND(hwnd_raw as *mut _)), WM_APP_DISARM, WPARAM(0), LPARAM(0))
                        };
                    }
                }
            }
            WM_MOUSEMOVE
                if DRAG_BTN_DOWN.load(Ordering::Relaxed) && !STARTED_AT_EDGE.load(Ordering::Relaxed) =>
            {
                let down_x = DOWN_X.load(Ordering::Relaxed);
                let down_y = DOWN_Y.load(Ordering::Relaxed);
                if is_drag_past_threshold(down_x, down_y, pt.x, pt.y) {
                    let left = MON_LEFT.load(Ordering::Relaxed);
                    let right = MON_RIGHT.load(Ordering::Relaxed);
                    let top = MON_TOP.load(Ordering::Relaxed);
                    let bottom = MON_BOTTOM.load(Ordering::Relaxed);
                    let hwnd_raw = TRIGGER_HWND.load(Ordering::Acquire);
                    if pt.x < left || pt.x >= right || pt.y < top || pt.y >= bottom {
                        if hwnd_raw != 0 {
                            // Crossed onto another monitor mid-drag; refresh cached monitor bounds.
                            // SAFETY: `hwnd_raw` is valid while worker runs.
                            let _ = unsafe {
                                PostMessageW(
                                    Some(HWND(hwnd_raw as *mut _)),
                                    WM_APP_MONITOR_CHANGED,
                                    WPARAM(pt.x as usize),
                                    LPARAM(pt.y as isize),
                                )
                            };
                        }
                    } else if should_arm_on_drag_move(
                        down_x,
                        down_y,
                        pt.x,
                        pt.y,
                        HAS_OUTER_EDGE.load(Ordering::Relaxed),
                        false,
                    ) && !ARMED.swap(true, Ordering::AcqRel)
                        && hwnd_raw != 0
                    {
                        // Arm the strip as soon as the drag starts anywhere on the monitor so it is
                        // already non-transparent before a fast drag hits the outer screen edge.
                        // SAFETY: `hwnd_raw` is valid while worker runs.
                        let _ = unsafe {
                            PostMessageW(
                                Some(HWND(hwnd_raw as *mut _)),
                                WM_APP_ARM,
                                WPARAM(pt.x as usize),
                                LPARAM(pt.y as isize),
                            )
                        };
                    }
                }
            }
            _ => {}
        }
    }
    // SAFETY: always pass mouse events to the next hook in the chain.
    unsafe { CallNextHookEx(None::<HHOOK>, code, wparam, lparam) }
}

fn is_drag_past_threshold(down_x: i32, down_y: i32, cur_x: i32, cur_y: i32) -> bool {
    let dx = (cur_x - down_x).abs();
    let dy = (cur_y - down_y).abs();
    dx >= DRAG_THRESHOLD_PX || dy >= DRAG_THRESHOLD_PX
}

fn should_arm_on_drag_move(
    down_x: i32,
    down_y: i32,
    cur_x: i32,
    cur_y: i32,
    has_outer_edge: bool,
    started_at_edge: bool,
) -> bool {
    has_outer_edge && !started_at_edge && is_drag_past_threshold(down_x, down_y, cur_x, cur_y)
}

fn is_near_edge_for_scrollbar(side: Side, x: i32, edge_x: i32, dpi: u32) -> bool {
    let guard = scale_for_dpi(SCROLLBAR_GUARD_LOGICAL, dpi);
    match side {
        Side::Right => x >= edge_x - guard,
        Side::Left => x <= edge_x + guard,
    }
}

fn exposed_edge_span(side: Side, mon: RECT, work: RECT, y: i32, monitors: &[RECT]) -> Option<(i32, i32)> {
    let probe_x = match side {
        Side::Right => mon.right,
        Side::Left => mon.left - 1,
    };
    let mut covered: Vec<_> = monitors
        .iter()
        .filter(|rect| rect.left <= probe_x && probe_x < rect.right)
        .map(|rect| (rect.top.max(work.top), rect.bottom.min(work.bottom)))
        .filter(|(top, bottom)| top < bottom)
        .collect();
    covered.sort_unstable();

    let mut top = work.top;
    let mut best = None;
    let mut distance = u32::MAX;
    for (start, end) in covered.into_iter().chain(std::iter::once((work.bottom, work.bottom))) {
        if top < start {
            let candidate_distance = y.abs_diff(y.clamp(top, start - 1));
            if candidate_distance < distance {
                best = Some((top, start));
                distance = candidate_distance;
            }
        }
        top = top.max(end);
    }
    best
}

fn monitor_rects() -> Option<Vec<RECT>> {
    unsafe extern "system" fn collect(
        _monitor: HMONITOR,
        _dc: HDC,
        rect: *mut RECT,
        data: LPARAM,
    ) -> windows::core::BOOL {
        // SAFETY: EnumDisplayMonitors supplies the rectangle, and data
        // points to the vector borrowed for the duration of that call.
        unsafe { (*(data.0 as *mut Vec<RECT>)).push(*rect) };
        true.into()
    }
    let mut monitors = Vec::new();
    // SAFETY: enumeration is synchronous and monitors lives through the callbacks.
    unsafe { EnumDisplayMonitors(None, None, Some(collect), LPARAM((&raw mut monitors) as isize)) }
        .as_bool()
        .then_some(monitors)
}

fn update_monitor_for_point(hwnd: HWND, pt: POINT, check_edge_start: bool) {
    // SAFETY: `MonitorFromPoint` returns a valid HMONITOR or null.
    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    if hmon.0.is_null() {
        HAS_OUTER_EDGE.store(false, Ordering::Relaxed);
        if !check_edge_start
            && !IN_DROP_SESSION.load(Ordering::Acquire)
            && ARMED.swap(false, Ordering::AcqRel)
        {
            disarm_trigger(hwnd);
        }
        return;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info.cbSize` is initialized.
    if !unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool() {
        HAS_OUTER_EDGE.store(false, Ordering::Relaxed);
        if !check_edge_start
            && !IN_DROP_SESSION.load(Ordering::Acquire)
            && ARMED.swap(false, Ordering::AcqRel)
        {
            disarm_trigger(hwnd);
        }
        return;
    }
    let mon = info.rcMonitor;
    let work = info.rcWork;
    let side = current_side();
    let edge_x = match side {
        Side::Right => work.right,
        Side::Left => work.left,
    };
    let span = monitor_rects().and_then(|monitors| exposed_edge_span(side, mon, work, pt.y, &monitors));
    let (top, bottom) = span.unwrap_or((work.top, work.top));

    MON_LEFT.store(mon.left, Ordering::Relaxed);
    MON_RIGHT.store(mon.right, Ordering::Relaxed);
    MON_TOP.store(mon.top, Ordering::Relaxed);
    MON_BOTTOM.store(mon.bottom, Ordering::Relaxed);
    EDGE_X.store(edge_x, Ordering::Relaxed);
    EDGE_MIN_Y.store(top, Ordering::Relaxed);
    EDGE_MAX_Y.store(bottom, Ordering::Relaxed);
    HAS_OUTER_EDGE.store(span.is_some(), Ordering::Relaxed);

    if check_edge_start {
        let started_near = is_near_edge_for_scrollbar(side, pt.x, edge_x, monitor_dpi(hmon));
        STARTED_AT_EDGE.store(started_near, Ordering::Relaxed);
        if started_near && !IN_DROP_SESSION.load(Ordering::Acquire) && ARMED.swap(false, Ordering::AcqRel) {
            disarm_trigger(hwnd);
        }
    } else if !IN_DROP_SESSION.load(Ordering::Acquire) && ARMED.load(Ordering::Acquire) {
        if span.is_some() {
            arm_trigger(hwnd, pt.y);
        } else {
            ARMED.store(false, Ordering::Release);
            disarm_trigger(hwnd);
        }
    }
}

fn set_transparent(hwnd: HWND, transparent: bool) {
    // SAFETY: `hwnd` is owned by this thread.
    let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    let wanted = if transparent { ex | WS_EX_TRANSPARENT.0 } else { ex & !WS_EX_TRANSPARENT.0 };
    if wanted != ex {
        // SAFETY: `hwnd` is owned by this thread.
        unsafe { SetWindowLongW(hwnd, GWL_EXSTYLE, wanted as i32) };
    }
}

fn covers_monitor(window: RECT, monitor: RECT) -> bool {
    window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

/// Whether the foreground window, with this rect, maximized state and style, is
/// fullscreen on `monitor`. A maximized window with a frame isn't: its rect
/// reaches past every edge by the invisible resize borders, so on a monitor whose
/// work area is the whole screen (no taskbar there, or an auto-hiding one) it
/// covers the monitor too. A maximized window without a frame (a borderless game,
/// a browser in fullscreen) still counts.
fn counts_as_fullscreen(window: RECT, monitor: RECT, maximized: bool, style: u32) -> bool {
    let framed = (style & WS_CAPTION.0) == WS_CAPTION.0 || (style & WS_THICKFRAME.0) != 0;
    covers_monitor(window, monitor) && !(maximized && framed)
}

fn foreground_is_fullscreen(monitor: RECT) -> bool {
    // SAFETY: these functions query window-manager state and write to local buffers.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null()
            || hwnd == GetDesktopWindow()
            || hwnd == GetShellWindow()
            || IsIconic(hwnd).as_bool()
        {
            return false;
        }
        let mut class = [0; 32];
        let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        if matches!(String::from_utf16_lossy(&class[..len]).as_str(), "Progman" | "WorkerW") {
            return false;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return false;
        }
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        counts_as_fullscreen(rect, monitor, IsZoomed(hwnd).as_bool(), style)
    }
}

fn arm_trigger(hwnd: HWND, _cursor_y: i32) {
    if IN_DROP_SESSION.load(Ordering::Acquire) || ARM_SUPPRESSED.load(Ordering::Acquire) {
        return;
    }
    let top = EDGE_MIN_Y.load(Ordering::Relaxed);
    let bottom = EDGE_MAX_Y.load(Ordering::Relaxed);
    if top >= bottom {
        return;
    }
    NO_BTN_TICKS.store(0, Ordering::Relaxed);
    // SAFETY: `hwnd` is owned by this thread; watchdog prevents stuck state and clears `ARMED` if button-up is missed.
    let _ = unsafe { SetTimer(Some(hwnd), TIMER_WATCHDOG, 250, None) };
    // SAFETY: `SHQueryUserNotificationState` has no preconditions.
    let notification_state = unsafe { SHQueryUserNotificationState() };
    let monitor = RECT {
        left: MON_LEFT.load(Ordering::Relaxed),
        top: MON_TOP.load(Ordering::Relaxed),
        right: MON_RIGHT.load(Ordering::Relaxed),
        bottom: MON_BOTTOM.load(Ordering::Relaxed),
    };
    if matches!(notification_state, Ok(QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_BUSY))
        || foreground_is_fullscreen(monitor)
    {
        // Leave `ARMED` true until button-up or watchdog so holding a button in a fullscreen
        // app does not re-check `SHQueryUserNotificationState` on every mouse move or monitor change.
        ARM_SUPPRESSED.store(true, Ordering::Release);
        hide_trigger(hwnd);
        return;
    }
    let edge_x = EDGE_X.load(Ordering::Relaxed);
    let h = bottom - top;
    let x = match current_side() {
        Side::Right => edge_x - STRIP_WIDTH_PX,
        Side::Left => edge_x,
    };
    set_transparent(hwnd, false);
    // SAFETY: `hwnd` is owned by this thread.
    let _ = unsafe {
        SetWindowPos(hwnd, Some(HWND_TOPMOST), x, top, STRIP_WIDTH_PX, h, SWP_NOACTIVATE | SWP_FRAMECHANGED)
    };
    // SAFETY: `hwnd` is owned by this thread; only visible while armed during a drag.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
}

fn disarm_trigger(hwnd: HWND) {
    // SAFETY: `hwnd` is owned by this thread.
    let _ = unsafe { KillTimer(Some(hwnd), TIMER_WATCHDOG) };
    NO_BTN_TICKS.store(0, Ordering::Relaxed);
    OLE_HEARTBEAT.store(0, Ordering::Relaxed);
    hide_trigger(hwnd);
}

fn hide_trigger(hwnd: HWND) {
    set_transparent(hwnd, true);
    // SAFETY: `hwnd` is owned by this thread; keep completely hidden from fullscreen apps when disarmed.
    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
}

fn monitor_dpi(hmon: HMONITOR) -> u32 {
    if hmon.0.is_null() {
        return 96;
    }
    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    // SAFETY: `hmon` is non-null and `dpi_x`/`dpi_y` are writable stack locals.
    if unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_ok() && dpi_x > 0 {
        dpi_x
    } else {
        96
    }
}

fn scale_for_dpi(logical: i32, dpi: u32) -> i32 {
    let dpi = if dpi == 0 { 96 } else { dpi };
    let scaled = u64::try_from(logical.max(0)).unwrap_or(0) * u64::from(dpi);
    i32::try_from(scaled.div_ceil(96)).unwrap_or(i32::MAX)
}

fn expand_trigger_for_pill(hwnd: HWND, cursor_y: i32) -> ((i32, i32, i32, i32), Side, u32) {
    let pt = POINT {
        x: EDGE_X.load(Ordering::Relaxed) + if current_side() == Side::Right { -1 } else { 1 },
        y: cursor_y,
    };
    // SAFETY: `MonitorFromPoint` returns a valid HMONITOR or null.
    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (work_left, work_top, work_right, work_bottom) =
        if !hmon.0.is_null() && unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool() {
            (info.rcWork.left, info.rcWork.top, info.rcWork.right, info.rcWork.bottom)
        } else {
            (
                MON_LEFT.load(Ordering::Relaxed),
                MON_TOP.load(Ordering::Relaxed),
                MON_RIGHT.load(Ordering::Relaxed),
                MON_BOTTOM.load(Ordering::Relaxed),
            )
        };

    let side = current_side();
    let dpi = monitor_dpi(hmon);
    let (x, y, w, h) = pill_capture_rect(side, (work_left, work_top, work_right, work_bottom), cursor_y, dpi);
    // SAFETY: `hwnd` is owned by this thread.
    let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_FRAMECHANGED) };
    // SAFETY: `hwnd` is owned by this thread.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    ((work_left, work_top, work_right, work_bottom), side, dpi)
}

fn sync_capture_to_pill_rect(hwnd: HWND) {
    let Some(work) = *lock(&ACTIVE_WORK) else { return };
    let Some(pill) = *lock(&ACTIVE_PILL_RECT) else { return };
    let mut cur = RECT::default();
    // SAFETY: `hwnd` is owned by this thread.
    if unsafe { GetWindowRect(hwnd, &mut cur) }.is_err() {
        return;
    }
    let side = Side::from_u8(ACTIVE_SIDE.load(Ordering::Relaxed));
    let (x, y, w, h) = union_capture_rect(side, work, (cur.left, cur.top, cur.right, cur.bottom), pill);
    if x != cur.left || y != cur.top || w != (cur.right - cur.left) || h != (cur.bottom - cur.top) {
        // SAFETY: `hwnd` is owned by this thread.
        let _ =
            unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_FRAMECHANGED) };
    }
}

fn union_capture_rect(
    side: Side,
    work: (i32, i32, i32, i32),
    cur: (i32, i32, i32, i32),
    pill: (i32, i32, i32, i32),
) -> (i32, i32, i32, i32) {
    let (wl, wt, wr, wb) = work;
    let (cl, ct, cr, cb) = cur;
    let (pl, pt, pr, pb) = pill;
    let left = match side {
        Side::Right => cl.min(pl).clamp(wl, wr),
        Side::Left => wl,
    };
    let right = match side {
        Side::Right => wr,
        Side::Left => cr.max(pr).clamp(wl, wr),
    };
    let top = ct.min(pt).clamp(wt, wb);
    let bottom = cb.max(pb).clamp(top, wb);
    (left, top, (right - left).max(1), (bottom - top).max(1))
}

fn pill_capture_rect(
    side: Side,
    work: (i32, i32, i32, i32),
    cursor_y: i32,
    dpi: u32,
) -> (i32, i32, i32, i32) {
    let (wl, wt, wr, wb) = work;
    let min_w = scale_for_dpi(64, dpi).min((wr - wl).max(1));
    let min_h = scale_for_dpi(48, dpi).min((wb - wt).max(1));
    let w = scale_for_dpi(PILL_CAPTURE_W_LOGICAL, dpi).clamp(min_w, (wr - wl).max(min_w));
    let h = scale_for_dpi(PILL_CAPTURE_H_LOGICAL, dpi).clamp(min_h, (wb - wt).max(min_h));
    let x = match side {
        Side::Right => wr - w,
        Side::Left => wl,
    };
    let y = (cursor_y - h / 2).clamp(wt, (wb - h).max(wt));
    (x, y, w, h)
}

fn has_cf_hdrop(pdataobj: &Ref<'_, IDataObject>) -> bool {
    let Some(obj) = pdataobj.as_ref() else {
        return false;
    };
    let fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: `fmt` is a valid stack `FORMATETC` for `CF_HDROP`.
    unsafe { obj.QueryGetData(&fmt) == S_OK }
}

fn extract_dropped_paths(pdataobj: &Ref<'_, IDataObject>) -> Vec<PathBuf> {
    let Some(obj) = pdataobj.as_ref() else {
        return Vec::new();
    };
    let fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: `GetData` fills `medium` which we release via `ReleaseStgMedium` below.
    let Ok(mut medium): windows::core::Result<STGMEDIUM> = (unsafe { obj.GetData(&fmt) }) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    if medium.tymed == TYMED_HGLOBAL.0 as u32 {
        // SAFETY: `medium.u.hGlobal` is valid while `medium.tymed == TYMED_HGLOBAL`.
        let hglobal = unsafe { medium.u.hGlobal };
        // SAFETY: `GlobalLock` locks the HGLOBAL for reading `DROPFILES`.
        let ptr = unsafe { GlobalLock(hglobal) };
        if !ptr.is_null() {
            let hdrop = HDROP(ptr);
            // SAFETY: `hdrop` points to locked `DROPFILES` memory.
            let count = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) };
            for i in 0..count {
                // SAFETY: queries buffer length in UTF-16 code units.
                let len = unsafe { DragQueryFileW(hdrop, i, None) };
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; (len as usize) + 1];
                // SAFETY: `buf` has space for `len + 1` UTF-16 code units including NUL.
                let copied = unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) };
                if copied > 0 {
                    let pb = PathBuf::from(OsString::from_wide(&buf[..copied as usize]));
                    if !pb.as_os_str().is_empty() {
                        paths.push(pb);
                    }
                }
            }
            // SAFETY: pairs with `GlobalLock` above.
            let _ = unsafe { GlobalUnlock(hglobal) };
        }
    }
    // SAFETY: releases the `STGMEDIUM` returned by `IDataObject::GetData`.
    unsafe { ReleaseStgMedium(&mut medium) };
    paths
}

/// The dropped files the pill sends: not the ones a mirror window offers to
/// drag out (D845), staged for the drag or just shared by the phone, which
/// would only go back to the phone they came from.
fn sendable(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    keep_sendable(paths, crate::mirror_drag::is_offered)
}

fn keep_sendable(paths: Vec<PathBuf>, staged: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    paths.into_iter().filter(|p| !staged(p)).collect()
}

/// Whether the drag carries files the pill would send.
fn has_sendable_files(pdataobj: &Ref<'_, IDataObject>) -> bool {
    has_cf_hdrop(pdataobj) && !sendable(extract_dropped_paths(pdataobj)).is_empty()
}

fn shift_held(grfkeystate: MODIFIERKEYS_FLAGS) -> bool {
    if (grfkeystate.0 & MK_SHIFT.0) != 0 {
        return true;
    }
    // SAFETY: no preconditions.
    (unsafe { GetAsyncKeyState(i32::from(VK_SHIFT.0)) }) < 0
}

#[windows::core::implement(IDropTarget)]
struct EdgeDropTarget {
    hwnd: HWND,
    has_files: Cell<bool>,
    cancelled: Arc<AtomicBool>,
}

impl IDropTarget_Impl for EdgeDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<'_, IDataObject>,
        grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        if pdweffect.is_null() {
            return Err(DRAGDROP_E_INVALIDHWND.into());
        }
        NO_BTN_TICKS.store(0, Ordering::Relaxed);
        let ok = !self.cancelled.load(Ordering::Acquire)
            && should_accept_drag_enter(
                ENABLED_IN_SETTINGS.load(Ordering::Relaxed),
                has_online_phone(),
                has_sendable_files(&pdataobj),
            );
        self.has_files.set(ok);
        if ok {
            note_ole_activity(grfkeystate);
            IN_DROP_SESSION.store(true, Ordering::Release);
            // SAFETY: caller (`ole32!DoDragDrop`) passes a valid writable `pdweffect`.
            unsafe { *pdweffect = DROPEFFECT_COPY };
            let (work, side, dpi) = expand_trigger_for_pill(self.hwnd, pt.y);
            *lock(&ACTIVE_PILL_RECT) = None;
            ACTIVE_CURSOR_Y.store(pt.y, Ordering::Relaxed);
            ACTIVE_SIDE.store(side.as_u8(), Ordering::Relaxed);
            ACTIVE_DPI.store(dpi, Ordering::Relaxed);
            *lock(&ACTIVE_WORK) = Some(work);
            crate::bridge::app::on_edge_drop_enter(shift_held(grfkeystate));
        } else {
            // SAFETY: caller passes a valid writable `pdweffect`.
            unsafe { *pdweffect = DROPEFFECT_NONE };
        }
        Ok(())
    }

    fn DragOver(
        &self,
        grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let active = self.has_files.get()
            && IN_DROP_SESSION.load(Ordering::Acquire)
            && !self.cancelled.load(Ordering::Acquire);
        if !pdweffect.is_null() {
            let eff = if active { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            // SAFETY: caller passes a valid writable `pdweffect`.
            unsafe { *pdweffect = eff };
        }
        if active {
            note_ole_activity(grfkeystate);
            crate::bridge::app::on_edge_drop_shift(shift_held(grfkeystate));
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        if self.has_files.replace(false) && IN_DROP_SESSION.swap(false, Ordering::AcqRel) {
            ARMED.store(false, Ordering::Release);
            disarm_trigger(self.hwnd);
            crate::bridge::app::on_edge_drop_leave();
        }
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Ref<'_, IDataObject>,
        grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let had_session = IN_DROP_SESSION.swap(false, Ordering::AcqRel);
        ARMED.store(false, Ordering::Release);
        DRAG_BTN_DOWN.store(false, Ordering::Release);
        STARTED_AT_EDGE.store(false, Ordering::Release);
        disarm_trigger(self.hwnd);

        let had_files = self.has_files.replace(false);
        if !had_files || !had_session || self.cancelled.load(Ordering::Acquire) {
            if !pdweffect.is_null() {
                // SAFETY: caller passes a valid writable `pdweffect`.
                unsafe { *pdweffect = DROPEFFECT_NONE };
            }
            if had_session {
                crate::bridge::app::on_edge_drop_leave();
            }
            return Ok(());
        }

        let paths = sendable(extract_dropped_paths(&pdataobj));
        if !pdweffect.is_null() {
            let eff = if paths.is_empty() { DROPEFFECT_NONE } else { DROPEFFECT_COPY };
            // SAFETY: caller passes a valid writable `pdweffect`.
            unsafe { *pdweffect = eff };
        }
        if paths.is_empty() {
            crate::bridge::app::on_edge_drop_leave();
        } else {
            crate::bridge::app::on_edge_drop_files(paths, shift_held(grfkeystate));
        }
        Ok(())
    }
}

/// Applies non-activating topmost tool-window styles to the QML pill window
/// (`title`) and aligns it flush against the active monitor work area at the
/// drag Y position.
pub fn position_pill_window(title: &str) {
    let Some(work) = *lock(&ACTIVE_WORK) else {
        crate::win::tray::apply_no_activate_style_by_title(title);
        return;
    };
    let cursor_y = ACTIVE_CURSOR_Y.load(Ordering::Relaxed);
    let side = Side::from_u8(ACTIVE_SIDE.load(Ordering::Relaxed));
    let dpi = ACTIVE_DPI.load(Ordering::Relaxed);

    // SAFETY: enumerates top-level windows belonging to this process to position the pill window.
    unsafe {
        let self_pid = GetCurrentProcessId();
        let mut cur = match GetTopWindow(None) {
            Ok(h) => h,
            Err(_) => return,
        };
        for _ in 0..256 {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(cur, Some(&mut pid));
            if pid == self_pid && window_title(cur) == title {
                let ex = GetWindowLongW(cur, GWL_EXSTYLE) as u32;
                let wanted =
                    ex | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0 | WS_EX_TRANSPARENT.0;
                let _ = SetWindowLongW(cur, GWL_EXSTYLE, wanted as i32);

                let mut rect = RECT::default();
                let _ = GetWindowRect(cur, &mut rect);
                let (width, height) = pill_window_size(rect, GetDpiForWindow(cur), dpi);
                let (x, y) = pill_window_origin(side, work, width, height, cursor_y);
                let _ = SetWindowPos(
                    cur,
                    Some(HWND_TOPMOST),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                // Qt can resize later, so keep the destination-DPI estimate
                // unless the new rectangle already reflects the size change.
                let mut rect2 = RECT::default();
                if GetWindowRect(cur, &mut rect2).is_ok()
                    && ((rect2.right - rect2.left) != (rect.right - rect.left)
                        || (rect2.bottom - rect2.top) != (rect.bottom - rect.top))
                {
                    let (width, height) = pill_window_size(rect2, GetDpiForWindow(cur), dpi);
                    let (x2, y2) = pill_window_origin(side, work, width, height, cursor_y);
                    let _ = SetWindowPos(cur, Some(HWND_TOPMOST), x2, y2, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                }
                // Keep the invisible IDropTarget trigger window above the visual pill so
                // DoDragDrop never sees the pill window and fires a spurious DragLeave,
                // and ensure the capture area covers the pill's real GetWindowRect.
                let mut final_rect = RECT::default();
                let trigger_raw = TRIGGER_HWND.load(Ordering::Acquire);
                if trigger_raw != 0 {
                    if GetWindowRect(cur, &mut final_rect).is_ok() {
                        let (width, height) = pill_window_size(final_rect, GetDpiForWindow(cur), dpi);
                        *lock(&ACTIVE_PILL_RECT) = Some((
                            final_rect.left,
                            final_rect.top,
                            final_rect.right.max(final_rect.left + width),
                            final_rect.bottom.max(final_rect.top + height),
                        ));
                        let _ = PostMessageW(
                            Some(HWND(trigger_raw as *mut _)),
                            WM_APP_SYNC_CAPTURE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                    let _ = SetWindowPos(
                        cur,
                        Some(HWND(trigger_raw as *mut _)),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                break;
            }
            match GetWindow(cur, GW_HWNDNEXT) {
                Ok(next) if !next.0.is_null() => cur = next,
                _ => break,
            }
        }
    }
}

fn pill_window_size(rect: RECT, window_dpi: u32, destination_dpi: u32) -> (i32, i32) {
    let width = scale_for_dpi(PILL_WINDOW_W_LOGICAL, destination_dpi);
    let height = scale_for_dpi(PILL_WINDOW_H_LOGICAL, destination_dpi);
    if window_dpi == destination_dpi {
        (width.max(rect.right - rect.left), height.max(rect.bottom - rect.top))
    } else {
        (width, height)
    }
}

fn pill_window_origin(
    side: Side,
    work: (i32, i32, i32, i32),
    win_w: i32,
    win_h: i32,
    cursor_y: i32,
) -> (i32, i32) {
    let (wl, wt, wr, wb) = work;
    let margin = 4;
    let x = match side {
        Side::Right => (wr - win_w - margin).max(wl),
        Side::Left => wl + margin,
    };
    let y = (cursor_y - win_h / 2).clamp(wt + margin, (wb - win_h - margin).max(wt + margin));
    (x, y)
}

fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: `buf` is a live mutable UTF-16 buffer.
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_parse_defaults_to_right() {
        assert_eq!(Side::parse("left"), Side::Left);
        assert_eq!(Side::parse(" LEFT "), Side::Left);
        assert_eq!(Side::parse("right"), Side::Right);
        assert_eq!(Side::parse(""), Side::Right);
        assert_eq!(Side::parse("top"), Side::Right);
    }

    #[test]
    fn arm_on_drag_start_triggers_anywhere_on_monitor_after_threshold() {
        assert_eq!(STRIP_WIDTH_PX, 4);
        assert!(!should_arm_on_drag_move(500, 500, 515, 515, true, false));
        assert!(should_arm_on_drag_move(500, 500, 516, 500, true, false));
        assert!(should_arm_on_drag_move(500, 500, 500, 484, true, false));
        assert!(should_arm_on_drag_move(100, 900, 84, 900, true, false));
        assert!(!should_arm_on_drag_move(500, 500, 600, 500, false, false));
        assert!(!should_arm_on_drag_move(1910, 500, 1800, 500, true, true));
    }

    #[test]
    fn scrollbar_guard_checks_initial_press_margin() {
        for (dpi, guard) in [(96, 17), (144, 26), (192, 34)] {
            assert!(is_near_edge_for_scrollbar(Side::Right, 1920 - guard, 1920, dpi));
            assert!(!is_near_edge_for_scrollbar(Side::Right, 1919 - guard, 1920, dpi));
            assert!(is_near_edge_for_scrollbar(Side::Left, guard, 0, dpi));
            assert!(!is_near_edge_for_scrollbar(Side::Left, guard + 1, 0, dpi));
        }
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn exposed_strip_avoids_mixed_resolution_seams() {
        let tall = rect(0, 0, 2560, 1440);
        let work = rect(0, 0, 2560, 1400);
        let right = rect(2560, 0, 4480, 1080);
        let left = rect(-1920, 0, 0, 1080);
        let middle = rect(2560, 200, 4480, 1360);
        assert_eq!(exposed_edge_span(Side::Right, tall, work, 1200, &[tall, right]), Some((1080, 1400)));
        assert_eq!(exposed_edge_span(Side::Right, tall, work, 500, &[tall, right]), Some((1080, 1400)));
        assert_eq!(exposed_edge_span(Side::Left, tall, work, 1200, &[tall, left]), Some((1080, 1400)));
        assert_eq!(exposed_edge_span(Side::Right, tall, work, 100, &[tall, middle]), Some((0, 200)));
        assert_eq!(exposed_edge_span(Side::Right, tall, work, 1390, &[tall, middle]), Some((1360, 1400)));
        assert_eq!(
            exposed_edge_span(Side::Right, tall, work, 1390, &[tall, middle, rect(2560, 0, 4480, 1440)]),
            None
        );
    }

    #[test]
    fn fullscreen_requires_covering_the_monitor_including_the_taskbar() {
        let monitor = rect(-2560, -120, 0, 1320);
        assert!(covers_monitor(monitor, monitor));
        assert!(covers_monitor(rect(-2568, -128, 8, 1328), monitor));
        assert!(!covers_monitor(rect(-2560, -120, 0, 1280), monitor));
        assert!(!covers_monitor(rect(0, 0, 1920, 1080), monitor));
    }

    #[test]
    fn a_maximized_window_is_not_fullscreen_on_a_monitor_without_a_taskbar() {
        // A second monitor with no taskbar: the work area is the whole screen, and a
        // maximized window's rect runs 8 px past every edge.
        let monitor = rect(1920, 0, 4480, 1440);
        let maximized = rect(1912, -8, 4488, 1448);
        let normal_window = (WS_CAPTION | WS_THICKFRAME).0;
        assert!(!counts_as_fullscreen(maximized, monitor, true, normal_window));
        assert!(!counts_as_fullscreen(maximized, monitor, true, WS_THICKFRAME.0));
        assert!(!counts_as_fullscreen(maximized, monitor, true, WS_CAPTION.0));
        // Borderless fullscreen: a popup sized to the monitor, maximized or not.
        assert!(counts_as_fullscreen(monitor, monitor, false, WS_POPUP.0));
        assert!(counts_as_fullscreen(monitor, monitor, true, WS_POPUP.0));
        // A framed window the user stretched over the whole monitor still covers it.
        assert!(counts_as_fullscreen(maximized, monitor, false, normal_window));
        // A smaller window never counts.
        assert!(!counts_as_fullscreen(rect(1920, 0, 3200, 1440), monitor, false, WS_POPUP.0));
    }

    #[test]
    fn pill_origin_clamps_inside_work_area() {
        let work = (0, 0, 1920, 1032);
        assert_eq!(pill_window_origin(Side::Right, work, 296, 64, 500), (1620, 468));
        assert_eq!(pill_window_origin(Side::Left, work, 296, 64, 10), (4, 4));
        assert_eq!(pill_window_origin(Side::Right, work, 296, 64, 1030), (1620, 964));
    }

    #[test]
    fn pill_fits_before_qt_applies_destination_dpi() {
        let stale_rect = rect(0, 0, 296, 64);
        let work = (1920, 0, 4480, 1400);
        for reported_dpi in [96, 192] {
            let (w, h) = pill_window_size(stale_rect, reported_dpi, 192);
            assert_eq!((w, h), (592, 128));
            let (x, y) = pill_window_origin(Side::Right, work, w, h, 1390);
            assert_eq!(x + w, 4476);
            assert_eq!(y + h, 1396);
        }
    }

    #[test]
    fn worker_and_drag_enter_require_setting_online_phone_and_files() {
        assert!(!should_run_worker(false, false));
        assert!(!should_run_worker(true, false));
        assert!(!should_run_worker(false, true));
        assert!(should_run_worker(true, true));
        assert!(!should_accept_drag_enter(false, true, true));
        assert!(!should_accept_drag_enter(true, false, true));
        assert!(!should_accept_drag_enter(true, true, false));
        assert!(should_accept_drag_enter(true, true, true));
    }

    #[test]
    fn files_dragged_out_of_a_mirror_window_are_not_sent_back() {
        let staged = |p: &Path| p.starts_with(r"C:\data\cache\mirror-drag");
        let mixed = vec![
            PathBuf::from(r"C:\data\cache\mirror-drag\1\2\IMG_1.jpg"),
            PathBuf::from(r"C:\Users\Me\Desktop\notes.txt"),
        ];
        assert_eq!(keep_sendable(mixed, staged), vec![PathBuf::from(r"C:\Users\Me\Desktop\notes.txt")]);
        let only_staged = vec![PathBuf::from(r"C:\data\cache\mirror-drag\1\2\IMG_1.jpg")];
        assert!(keep_sendable(only_staged, staged).is_empty());
    }

    #[test]
    fn capture_rect_scales_for_100_150_200_dpi() {
        let work = (0, 0, 3840, 2100);
        // 100% (96 DPI): 310x76
        assert_eq!(pill_capture_rect(Side::Right, work, 500, 96), (3840 - 310, 500 - 38, 310, 76));
        // 150% (144 DPI): ceil(310 * 1.5) = 465 (> 444), ceil(76 * 1.5) = 114 (> 96)
        assert_eq!(pill_capture_rect(Side::Right, work, 500, 144), (3840 - 465, 500 - 57, 465, 114));
        // 200% (192 DPI): ceil(310 * 2.0) = 620 (> 592), ceil(76 * 2.0) = 152 (> 128)
        assert_eq!(pill_capture_rect(Side::Left, work, 500, 192), (0, 500 - 76, 620, 152));
        // Fallback 0 -> 96 DPI
        assert_eq!(pill_capture_rect(Side::Right, work, 500, 0), (3840 - 310, 500 - 38, 310, 76));
    }

    #[test]
    fn union_capture_rect_covers_pill_while_staying_flush_to_edge() {
        let work = (0, 0, 1920, 1032);
        assert_eq!(
            union_capture_rect(Side::Right, work, (1610, 462, 1920, 538), (1600, 450, 1916, 540)),
            (1600, 450, 320, 90)
        );
        assert_eq!(
            union_capture_rect(Side::Left, work, (0, 462, 310, 538), (4, 468, 330, 542)),
            (0, 462, 330, 80)
        );
    }

    #[test]
    fn watchdog_aborts_stuck_drop_session_after_two_unpressed_ticks() {
        let mut ticks = 0u8;
        let mut heartbeat = 0;
        assert_eq!(watchdog_step(true, true, &mut heartbeat, &mut ticks), WatchdogAction::None);
        assert_eq!(ticks, 0);

        // First tick with no button down increments counter without aborting yet.
        assert_eq!(watchdog_step(false, true, &mut heartbeat, &mut ticks), WatchdogAction::None);
        assert_eq!(ticks, 1);

        // If a button is pressed again, counter resets.
        assert_eq!(watchdog_step(true, true, &mut heartbeat, &mut ticks), WatchdogAction::None);
        assert_eq!(ticks, 0);

        // Two consecutive ticks with no button down (>= 500ms) force-abort the stuck session.
        assert_eq!(watchdog_step(false, true, &mut heartbeat, &mut ticks), WatchdogAction::None);
        assert_eq!(ticks, 1);
        assert_eq!(watchdog_step(false, true, &mut heartbeat, &mut ticks), WatchdogAction::AbortDropSession);
        assert_eq!(ticks, 0);

        // Outside a drop session, releasing disarms immediately.
        assert_eq!(watchdog_step(false, false, &mut heartbeat, &mut ticks), WatchdogAction::DisarmOnly);
        assert_eq!(ticks, 0);
    }

    #[test]
    fn watchdog_keeps_pen_drags_alive_and_expires_stale_ole_buttons() {
        let mut ticks = 1;
        for _ in 0..4 {
            let mut heartbeat = 1;
            assert_eq!(watchdog_step(false, true, &mut heartbeat, &mut ticks), WatchdogAction::None);
            assert_eq!(ticks, 0);
        }
        let mut heartbeat = 2;
        for _ in 0..3 {
            assert_eq!(watchdog_step(false, true, &mut heartbeat, &mut ticks), WatchdogAction::None);
        }
        assert_eq!(watchdog_step(false, true, &mut heartbeat, &mut ticks), WatchdogAction::AbortDropSession);
    }
}
