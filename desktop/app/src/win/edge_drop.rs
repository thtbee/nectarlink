// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Screen-edge file drop trigger and `IDropTarget` on Windows.
//!
//! One OLE drop target follows a system drag. At the edge facing the phone
//! it accepts a share and pointer handoff. At the standalone settings edge it
//! opens the send pill, which also supports Shift-drop to open the file.
//!
//! Before that, something has to say that another app is dragging: a window
//! of the system's own takes the mouse for as long as a drag goes on
//! ([`is_drag_capture`]). Whether it's files that are dragged, only the drop
//! target learns, so the strip waits unseen until then.

#![allow(unsafe_code)]

use std::{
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
            COLORREF, DRAGDROP_E_INVALIDHWND, E_UNEXPECTED, HWND, LPARAM, LRESULT, POINT, POINTL, RECT, S_OK,
            WPARAM,
        },
        Graphics::Gdi::{
            EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
            MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
        },
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL},
            LibraryLoader::GetModuleHandleW,
            Ole::{
                CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
                OleInitialize, OleUninitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::{MK_SHIFT, MODIFIERKEYS_FLAGS},
            Threading::{GetCurrentProcessId, GetCurrentThreadId},
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetDpiForWindow,
                MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext,
            },
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT},
            Shell::{
                DragQueryFileW, HDROP, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
            },
            WindowsAndMessaging::{
                CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                EVENT_SYSTEM_CAPTURESTART, GUITHREADINFO, GW_HWNDNEXT, GWL_EXSTYLE, GWL_STYLE, GetClassNameW,
                GetCursorPos, GetDesktopWindow, GetForegroundWindow, GetGUIThreadInfo, GetMessageW,
                GetShellWindow, GetTopWindow, GetWindow, GetWindowLongW, GetWindowRect,
                GetWindowThreadProcessId, HWND_TOPMOST, InternalGetWindowText, IsIconic, IsZoomed, KillTimer,
                LWA_ALPHA, MSG, PostMessageW, PostThreadMessageW, RegisterClassExW, SW_HIDE,
                SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
                SetLayeredWindowAttributes, SetTimer, SetWindowLongW, SetWindowPos, ShowWindow,
                TranslateMessage, WINEVENT_OUTOFCONTEXT, WM_APP, WM_QUIT, WM_TIMER, WNDCLASSEXW, WS_CAPTION,
                WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
                WS_POPUP, WS_THICKFRAME,
            },
        },
    },
    core::{Ref, w},
};

use super::pointer_hooks;
use crate::{
    pointer_flow::{self, Edge},
    pointer_out,
};

const WM_APP_DRAG_STARTED: u32 = WM_APP + 1;
const WM_APP_SYNC_CAPTURE: u32 = WM_APP + 6;
const TIMER_DRAG: usize = 1;
const POLL_MS: u32 = 32;
const IDLE_ALPHA: u8 = 1;
const HOVER_ALPHA: u8 = 110;

const STRIP_WIDTH_PX: i32 = 4;
const PHONE_STRIP_DIP: i32 = 8;
/// Thinner along the top and bottom, where a maximized window takes drops of its own.
const PHONE_TOP_STRIP_DIP: i32 = 4;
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

static STOPPED: AtomicBool = AtomicBool::new(false);
static ENABLED_IN_SETTINGS: AtomicBool = AtomicBool::new(false);
static PHONE_CONNECTED: AtomicBool = AtomicBool::new(false);
static SIDE_U8: AtomicU8 = AtomicU8::new(1);

static WORKER: Mutex<Option<WorkerHandle>> = Mutex::new(None);
static TRIGGER_HWND: AtomicIsize = AtomicIsize::new(0);

// Only the standalone pill uses a drag session across the STA and Qt.
static IN_DROP_SESSION: AtomicBool = AtomicBool::new(false);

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

/// Updates the standalone settings and refreshes the shared worker gate.
pub fn configure(enabled: bool, side: &str) {
    SIDE_U8.store(Side::parse(side).as_u8(), Ordering::Relaxed);
    ENABLED_IN_SETTINGS.store(enabled, Ordering::Relaxed);
    PHONE_CONNECTED.store(has_online_phone(), Ordering::Relaxed);
    sync_running();
}

pub(crate) fn pointer_target_changed() {
    sync_running();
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
            crate::bridge::clipboard_overlays::on_edge_drop_link_changed();
        }
    }
}

/// Stops the shared worker and destroys its trigger window on app shutdown.
pub fn stop() {
    STOPPED.store(true, Ordering::Release);
    sync_running();
}

fn standalone_enabled() -> bool {
    ENABLED_IN_SETTINGS.load(Ordering::Relaxed) && PHONE_CONNECTED.load(Ordering::Relaxed)
}

fn sync_running() {
    let mut guard = lock(&WORKER);
    let want = !STOPPED.load(Ordering::Acquire) && (standalone_enabled() || pointer_out::is_configured());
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
    // SAFETY: this dedicated STA owns the strip and uses physical screen coordinates.
    let _ = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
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

    let strip = Arc::new(Mutex::new(None));
    let refused = Arc::new(AtomicBool::new(false));
    let target: IDropTarget = EdgeDropTarget {
        hwnd: hwnd.0 as isize,
        strip: Arc::clone(&strip),
        refused: Arc::clone(&refused),
        entered: Mutex::new(None),
        cancelled: Arc::clone(&cancelled),
    }
    .into();
    // SAFETY: `hwnd` is a live window owned by this STA thread and `target` implements `IDropTarget`.
    if unsafe { RegisterDragDrop(hwnd, &target) }.is_err() {
        // SAFETY: `hwnd` is valid and owned by this thread.
        let _ = unsafe { DestroyWindow(hwnd) };
        // SAFETY: matches successful `OleInitialize` above.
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
        cleanup_worker(hwnd);
        let _ = ready.send(None);
        return;
    }

    // SAFETY: no preconditions.
    let tid = unsafe { GetCurrentThreadId() };
    let published = ready.send(Some(tid)).is_ok();
    if published {
        pump_drag_messages(hwnd, &strip, &refused, &cancelled);
    }

    TRIGGER_HWND.store(0, Ordering::Release);
    leave_pill();
    cleanup_worker(hwnd);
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

fn cleanup_worker(hwnd: HWND) {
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
        let _ = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), IDLE_ALPHA, LWA_ALPHA) };
    }
    hwnd
}

unsafe extern "system" fn trigger_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: forwards the unmodified message to the window manager.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn pump_drag_messages(
    hwnd: HWND,
    strip: &Mutex<Option<Strip>>,
    refused: &AtomicBool,
    cancelled: &AtomicBool,
) {
    // SAFETY: the out-of-context callback runs on this STA's message pump.
    let hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_CAPTURESTART,
            EVENT_SYSTEM_CAPTURESTART,
            None,
            Some(capture_started),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    let mut source_thread = 0;
    let mut polling = false;
    // The foreground app may already be dragging when the worker starts.
    let mut msg = MSG { message: WM_APP_DRAG_STARTED, ..Default::default() };
    while !cancelled.load(Ordering::Acquire) {
        match msg.message {
            WM_APP_DRAG_STARTED | WM_TIMER
                if msg.message == WM_APP_DRAG_STARTED || (msg.hwnd == hwnd && msg.wParam.0 == TIMER_DRAG) =>
            {
                if msg.message == WM_APP_DRAG_STARTED {
                    source_thread = msg.wParam.0 as u32;
                }
                let dragging = drag_in_progress(source_thread);
                if !dragging {
                    leave_pill();
                    update_strip(hwnd, strip, strip_wanted(false, refused, strip_for_drag));
                } else {
                    if IN_DROP_SESSION.load(Ordering::Acquire)
                        && (!ENABLED_IN_SETTINGS.load(Ordering::Relaxed)
                            || !lock(strip).is_some_and(|s| s.mode == Mode::Standalone(current_side())))
                    {
                        leave_pill();
                        // The HWND still covers the pill. Reset even if we pick the same rect.
                        update_strip(hwnd, strip, None);
                    }
                    if !IN_DROP_SESSION.load(Ordering::Acquire) {
                        update_strip(hwnd, strip, strip_wanted(true, refused, strip_for_drag));
                    }
                }
                // Poll only during a drag, or as a fallback if the hook failed.
                let want_poll = dragging || hook.is_invalid();
                if want_poll && !polling {
                    // SAFETY: hwnd belongs to this thread.
                    polling = unsafe { SetTimer(Some(hwnd), TIMER_DRAG, POLL_MS, None) } != 0;
                } else if !want_poll && polling {
                    // SAFETY: hwnd belongs to this thread.
                    let _ = unsafe { KillTimer(Some(hwnd), TIMER_DRAG) };
                    polling = false;
                }
            }
            WM_APP_SYNC_CAPTURE if IN_DROP_SESSION.load(Ordering::Acquire) => {
                sync_capture_to_pill_rect(hwnd);
            }
            _ => {
                // SAFETY: msg was returned by GetMessageW.
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        // SAFETY: this STA pumps the window and receives the WinEvent callbacks.
        if unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 <= 0 {
            break;
        }
    }
    if !hook.is_invalid() {
        // SAFETY: this thread installed the hook.
        let _ = unsafe { UnhookWinEvent(hook) };
    }
}

unsafe extern "system" fn capture_started(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    _: i32,
    _: i32,
    source_thread: u32,
    _: u32,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if captured_by_drag(hwnd) {
            // SAFETY: the out-of-context callback runs on the worker's message queue.
            let _ = unsafe {
                PostThreadMessageW(
                    GetCurrentThreadId(),
                    WM_APP_DRAG_STARTED,
                    WPARAM(source_thread as usize),
                    LPARAM(0),
                )
            };
        }
    }));
}

fn drag_in_progress(source_thread: u32) -> bool {
    let mut gui = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    // SAFETY: Win32 fills the sized record for the thread the drag runs on (or the foreground thread when
    // zero). The system's drag host attaches its input to the app that drags, so either one tells.
    unsafe { GetGUIThreadInfo(source_thread, &mut gui) }.is_ok() && captured_by_drag(gui.hwndCapture)
}

fn captured_by_drag(hwnd: HWND) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    let mut class = [0; 32];
    // SAFETY: the buffer is writable.
    let n = unsafe { GetClassNameW(hwnd, &mut class) }.max(0) as usize;
    is_drag_capture(&String::from_utf16_lossy(&class[..n]), || super::clipboard::window_process_path(hwnd))
}

/// Whether the window that took the mouse, of this `class` and `program`,
/// belongs to a drag and drop. Moving a window, a slider or a selection takes
/// the mouse for a window of the app's own instead.
///
/// `DoDragDrop` takes it for OLE's own window, in the app that drags. WinUI
/// and other WinRT apps (the Files app, #1703) start theirs with
/// `CoreDragOperation`, which has the system's drag host take it. That
/// window's class could be any app's, so its program counts too.
fn is_drag_capture(class: &str, program: impl FnOnce() -> Option<String>) -> bool {
    match class {
        "CLIPBRDWNDCLASS" => true,
        "DragWindow" => program().is_some_and(|path| {
            path.rsplit('\\').next().is_some_and(|name| name.eq_ignore_ascii_case("DataExchangeHost.exe"))
        }),
        _ => false,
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
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // SAFETY: EnumDisplayMonitors supplies the rectangle, and data
            // points to the vector borrowed for the duration of that call.
            unsafe { (*(data.0 as *mut Vec<RECT>)).push(*rect) };
            true
        }))
        .unwrap_or(false)
        .into()
    }
    let mut monitors = Vec::new();
    // SAFETY: enumeration is synchronous and monitors lives through the callbacks.
    unsafe { EnumDisplayMonitors(None, None, Some(collect), LPARAM((&raw mut monitors) as isize)) }
        .as_bool()
        .then_some(monitors)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Standalone(Side),
    Phone(Edge),
}

#[derive(Clone, Copy, PartialEq)]
struct Strip {
    mode: Mode,
    rect: RECT,
    work: RECT,
    dpi: u32,
}

/// The strip to show now, from `strip`: none once this drag was `refused`, as
/// the strip would keep it from the window below, and none without a drag,
/// which is when the next one gets its own chance.
fn strip_wanted(
    dragging: bool,
    refused: &AtomicBool,
    strip: impl FnOnce() -> Option<Strip>,
) -> Option<Strip> {
    if !dragging {
        refused.store(false, Ordering::Relaxed);
        return None;
    }
    if refused.load(Ordering::Relaxed) { None } else { strip() }
}

/// Whether the top or bottom edge, which `strip` is along, is a window's at the
/// column `x`: its tabs or title take the drop there, not the phone.
fn is_a_windows(strip: &Strip, x: i32) -> bool {
    let Mode::Phone(edge) = strip.mode else { return false };
    if !edge.side.is_level() {
        return false;
    }
    let x = x.clamp(strip.rect.left, (strip.rect.right - 1).max(strip.rect.left));
    // Beside the strip, which covers the edge itself.
    let row = if edge.side == pointer_flow::Side::Bottom { strip.rect.top - 1 } else { strip.rect.bottom };
    pointer_hooks::at_the_edge(edge.side, edge.screen, x, row) != pointer_flow::AtEdge::Nothing
}

fn strip_for_drag() -> Option<Strip> {
    let (x, y) = pointer_hooks::cursor()?;
    let pt = POINT { x, y };
    // SAFETY: queries the monitor with a plain screen point.
    let monitor = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: the monitor is live and the sized info is writable.
    if monitor.is_invalid() || !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return None;
    }
    let mon = info.rcMonitor;
    let work = info.rcWork;
    let dpi = monitor_dpi(monitor);
    // Only one window: at the edge nearest to the cursor.
    let phone = pointer_out::drop_edges()
        .into_iter()
        .filter_map(|edge| {
            let rect = phone_strip(&edge, mon, work, dpi)?;
            Some(Strip { mode: Mode::Phone(edge), rect, work, dpi })
        })
        .filter(|strip| !is_a_windows(strip, x))
        .min_by_key(|strip| from_strip(strip, pt));
    let standalone = if standalone_enabled() { standalone_strip(mon, work, pt.y, dpi) } else { None };
    // Both modes can be available on opposite sides. Keep one window on the
    // nearer edge, with the phone taking precedence when they share an edge.
    match (phone, standalone) {
        (Some(phone), Some(standalone)) => {
            let nearer = from_strip(&phone, pt) <= from_strip(&standalone, pt);
            Some(if nearer { phone } else { standalone })
        }
        _ => phone.or(standalone),
    }
}

/// How far `at` is from `strip`.
fn from_strip(strip: &Strip, at: POINT) -> u32 {
    let r = strip.rect;
    let across = at.x.abs_diff(at.x.clamp(r.left, r.right - 1));
    let down = at.y.abs_diff(at.y.clamp(r.top, r.bottom - 1));
    across.max(down)
}

/// The strip along `edge`, where the monitor `mon` with the work area `work` is
/// the one it's on, as far as no other monitor is against it. Not with a
/// taskbar there.
fn phone_strip(edge: &Edge, mon: RECT, work: RECT, dpi: u32) -> Option<RECT> {
    use pointer_flow::Side;
    let screen = edge.screen;
    if (mon.left, mon.top, mon.right, mon.bottom) != (screen.left, screen.top, screen.right, screen.bottom) {
        return None;
    }
    let free = edge.free;
    let mut strip = if edge.side.is_level() {
        RECT { left: work.left.max(free.0), right: work.right.min(free.1), ..work }
    } else {
        RECT { top: work.top.max(free.0), bottom: work.bottom.min(free.1), ..work }
    };
    if strip.left >= strip.right || strip.top >= strip.bottom {
        return None;
    }
    let width = scale_for_dpi(PHONE_STRIP_DIP, dpi).clamp(1, mon.right - mon.left);
    match edge.side {
        Side::Left if work.left == mon.left => strip.right = mon.left + width,
        Side::Right if work.right == mon.right => strip.left = mon.right - width,
        Side::Top if work.top == mon.top => {
            let height = scale_for_dpi(PHONE_TOP_STRIP_DIP, dpi).clamp(1, work.bottom - work.top);
            strip.bottom = work.top + height;
        }
        Side::Bottom if work.bottom == mon.bottom => {
            let height = scale_for_dpi(PHONE_TOP_STRIP_DIP, dpi).clamp(1, work.bottom - work.top);
            strip.top = work.bottom - height;
        }
        _ => return None,
    }
    Some(strip)
}

fn standalone_strip(mon: RECT, work: RECT, y: i32, dpi: u32) -> Option<Strip> {
    let side = current_side();
    let (top, bottom) = exposed_edge_span(side, mon, work, y, &monitor_rects()?)?;
    // SAFETY: SHQueryUserNotificationState has no preconditions.
    if matches!(unsafe { SHQueryUserNotificationState() }, Ok(QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_BUSY))
        || foreground_is_fullscreen(mon)
    {
        return None;
    }
    let (left, right) = match side {
        Side::Left => (work.left, work.left + STRIP_WIDTH_PX),
        Side::Right => (work.right - STRIP_WIDTH_PX, work.right),
    };
    Some(Strip { mode: Mode::Standalone(side), rect: RECT { left, right, top, bottom }, work, dpi })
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

/// The Shelf's hover trigger must stay out of games and fullscreen apps,
/// including borderless fullscreen on a monitor other than the trigger.
pub(crate) fn shelf_edge_guarded() -> bool {
    if super::tray::is_fullscreen_app_active() {
        return true;
    }
    // SAFETY: these window-manager queries accept the current foreground handle.
    let monitor = unsafe { MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: the info buffer is writable and sized for GetMonitorInfoW.
    !monitor.is_invalid()
        && unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool()
        && foreground_is_fullscreen(info.rcMonitor)
}

/// The Shelf trigger's sample (`[x, y, width, height, pointer x, pointer y]`
/// in Qt's logical pixels) with the pointer moved onto the screen's own
/// columns. Qt rounds the cursor and the screen's width from physical pixels
/// separately, so at 200% the outermost column, 1919 of 1920, came back as
/// 960 on a screen 960 wide: one past the trigger, right where a flung
/// pointer stops (#1346).
pub(crate) fn shelf_edge_pointer_on_screen(mut sample: Vec<i32>) -> Vec<i32> {
    if sample.len() != 6 {
        return sample;
    }
    let mut cursor = POINT::default();
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: GetCursorPos writes the given POINT; MonitorFromPoint takes the
    // point by value; the info buffer is writable and sized for GetMonitorInfoW.
    let found = unsafe {
        GetCursorPos(&mut cursor).is_ok() && {
            // Qt's primary screen is the one Windows puts at the origin.
            let primary = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            !primary.is_invalid() && GetMonitorInfoW(primary, &mut info).as_bool()
        }
    };
    let monitor = info.rcMonitor;
    if found
        && (monitor.top..monitor.bottom).contains(&cursor.y)
        && let Some(x) = logical_column(cursor.x, monitor.left, monitor.right, sample[0], sample[2])
    {
        sample[4] = x;
    }
    sample
}

/// The logical column of physical column `x` on a monitor spanning
/// `left..right`, whose logical columns are `logical_x..logical_x + logical_width`;
/// None when `x` is off that monitor. It rounds down, so every physical column
/// lands on one of the screen's own logical columns, the last one included.
fn logical_column(x: i32, left: i32, right: i32, logical_x: i32, logical_width: i32) -> Option<i32> {
    let physical = i64::from(right) - i64::from(left);
    if physical <= 0 || logical_width <= 0 || !(left..right).contains(&x) {
        return None;
    }
    let offset = (i64::from(x) - i64::from(left)) * i64::from(logical_width) / physical;
    i32::try_from(i64::from(logical_x) + offset).ok()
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

fn update_strip(hwnd: HWND, strip: &Mutex<Option<Strip>>, next: Option<Strip>) {
    if *lock(strip) == next {
        return;
    }
    *lock(strip) = None;
    set_strip_alpha(hwnd, IDLE_ALPHA);
    if let Some(next) = next {
        let r = next.rect;
        // SAFETY: this STA owns the window and positions it in physical pixels.
        if unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
        }
        .is_ok()
        {
            *lock(strip) = Some(next);
            set_transparent(hwnd, false);
            // SAFETY: hwnd is the strip window on this thread.
            let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
            return;
        }
    }
    set_transparent(hwnd, true);
    // SAFETY: hwnd is the strip window on this thread.
    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
}

fn set_strip_alpha(hwnd: HWND, alpha: u8) {
    // SAFETY: hwnd belongs to this STA and has WS_EX_LAYERED.
    let _ = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA) };
}

fn leave_pill() {
    if IN_DROP_SESSION.swap(false, Ordering::AcqRel) {
        crate::bridge::clipboard_overlays::on_edge_drop_leave();
    }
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

fn enter_pill(hwnd: HWND, strip: Strip, side: Side, y: i32, keys: MODIFIERKEYS_FLAGS) {
    let r = strip.work;
    let work = (r.left, r.top, r.right, r.bottom);
    let (x, top, w, h) = pill_capture_rect(side, work, y, strip.dpi);
    // SAFETY: hwnd is the strip window on this thread.
    let _ =
        unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), x, top, w, h, SWP_NOACTIVATE | SWP_FRAMECHANGED) };
    *lock(&ACTIVE_PILL_RECT) = None;
    ACTIVE_CURSOR_Y.store(y, Ordering::Relaxed);
    ACTIVE_SIDE.store(side.as_u8(), Ordering::Relaxed);
    ACTIVE_DPI.store(strip.dpi, Ordering::Relaxed);
    *lock(&ACTIVE_WORK) = Some(work);
    IN_DROP_SESSION.store(true, Ordering::Release);
    crate::bridge::clipboard_overlays::on_edge_drop_enter(shift_held(keys));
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

/// The longest path Windows has, in UTF-16 code units.
const MAX_PATH_LEN: u32 = 32_768;

/// How many of a drop's `count` entries to read: none when there are more
/// than one send can take, so a huge drop isn't read on every hover.
fn readable_count(count: u32) -> u32 {
    if count as usize > nectarlink_protocol::messages::files::MAX_FILES { 0 } else { count }
}

/// Whether an entry `len` UTF-16 code units long can be a path.
fn readable_len(len: u32) -> bool {
    (1..=MAX_PATH_LEN).contains(&len)
}

/// Runs an `IDropTarget` method, answering `E_UNEXPECTED` if it panics
/// rather than unwinding into OLE.
fn guarded(f: impl FnOnce() -> windows::core::Result<()>) -> windows::core::Result<()> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(E_UNEXPECTED.into()))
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
        if !hglobal.0.is_null() {
            // `CF_HDROP` stores the `HDROP` handle itself in `hGlobal`;
            // `DragQueryFileW` locks and unlocks it internally.
            let hdrop = HDROP(hglobal.0);
            // SAFETY: `hdrop` is the live `CF_HDROP` handle in `medium`.
            let count = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) };
            for i in 0..readable_count(count) {
                // SAFETY: queries buffer length in UTF-16 code units.
                let len = unsafe { DragQueryFileW(hdrop, i, None) };
                if !readable_len(len) {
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

fn accepts_paths(mode: Mode, paths: &[PathBuf]) -> bool {
    !paths.is_empty()
        && (matches!(mode, Mode::Standalone(_))
            || (paths.len() <= nectarlink_protocol::messages::files::MAX_FILES
                && paths.iter().all(|path| path.is_absolute())))
}

fn shift_held(grfkeystate: MODIFIERKEYS_FLAGS) -> bool {
    if (grfkeystate.0 & MK_SHIFT.0) != 0 {
        return true;
    }
    // SAFETY: no preconditions.
    (unsafe { GetAsyncKeyState(i32::from(VK_SHIFT.0)) }) < 0
}

/// OLE calls this only on the worker's STA thread, but windows 0.100+ requires
/// every COM implementation to be `Send + Sync`, so the strip state sits behind
/// uncontended `Mutex`es and the window is kept as its raw handle value.
#[windows::core::implement(IDropTarget)]
struct EdgeDropTarget {
    hwnd: isize,
    strip: Arc<Mutex<Option<Strip>>>,
    /// The drag going on has nothing for a phone: the strip stays away until it ends.
    refused: Arc<AtomicBool>,
    entered: Mutex<Option<Strip>>,
    cancelled: Arc<AtomicBool>,
}

impl EdgeDropTarget {
    fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }

    fn entered_at(&self, point: &POINTL) -> Option<Strip> {
        let strip = (*lock(&self.entered))?;
        if self.cancelled.load(Ordering::Acquire) || *lock(&self.strip) != Some(strip) {
            return None;
        }
        let active = match strip.mode {
            Mode::Standalone(side) => {
                IN_DROP_SESSION.load(Ordering::Acquire)
                    && ENABLED_IN_SETTINGS.load(Ordering::Relaxed)
                    && side == current_side()
            }
            Mode::Phone(..) => strip_contains(strip, point) && !is_a_windows(&strip, point.x),
        };
        active.then_some(strip)
    }
}

fn strip_contains(strip: Strip, pt: &POINTL) -> bool {
    let r = strip.rect;
    pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

/// Reads the source's allowed effects and defaults to rejecting the drop.
fn offer_copy(effect: &mut DROPEFFECT) -> bool {
    let can_copy = effect.0 & DROPEFFECT_COPY.0 != 0;
    *effect = DROPEFFECT_NONE;
    can_copy
}

impl IDropTarget_Impl for EdgeDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<'_, IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        guarded(|| {
            *lock(&self.entered) = None;
            // SAFETY: OLE supplies a writable output pointer.
            let Some(effect) = (unsafe { pdweffect.as_mut() }) else {
                return Err(DRAGDROP_E_INVALIDHWND.into());
            };
            let can_copy = offer_copy(effect);
            if self.cancelled.load(Ordering::Acquire) {
                return Ok(());
            }
            let Some(strip) = (*lock(&self.strip)).filter(|strip| strip_contains(*strip, pt)) else {
                return Ok(());
            };
            let enabled = match strip.mode {
                Mode::Standalone(side) => {
                    side == current_side() && standalone_enabled() && has_online_phone()
                }
                Mode::Phone(edge) => pointer_out::drop_edges().contains(&edge),
            };
            if !enabled {
                return Ok(());
            }
            // Text, a link, a tab: the window below gets it, for the rest of this drag.
            let for_a_phone = can_copy
                && has_cf_hdrop(&pdataobj)
                && accepts_paths(strip.mode, &sendable(extract_dropped_paths(&pdataobj)));
            if !for_a_phone {
                self.refused.store(true, Ordering::Relaxed);
            }
            // The mouse can be over a window since the strip was put up; it's looked
            // at again in a moment.
            if !for_a_phone || is_a_windows(&strip, pt.x) {
                update_strip(self.hwnd(), &self.strip, None);
                return Ok(());
            }
            if *lock(&self.strip) != Some(strip) || self.cancelled.load(Ordering::Acquire) {
                return Ok(());
            }
            *lock(&self.entered) = Some(strip);
            *effect = DROPEFFECT_COPY;
            match strip.mode {
                Mode::Standalone(side) => enter_pill(self.hwnd(), strip, side, pt.y, keys),
                Mode::Phone(..) => set_strip_alpha(self.hwnd(), HOVER_ALPHA),
            }
            Ok(())
        })
    }

    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        guarded(|| {
            // SAFETY: OLE supplies a writable output pointer.
            let Some(effect) = (unsafe { pdweffect.as_mut() }) else { return Ok(()) };
            if offer_copy(effect)
                && let Some(strip) = self.entered_at(pt)
            {
                *effect = DROPEFFECT_COPY;
                if matches!(strip.mode, Mode::Standalone(_)) {
                    crate::bridge::clipboard_overlays::on_edge_drop_shift(shift_held(keys));
                }
            }
            Ok(())
        })
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        guarded(|| {
            // Taken on its own line: a guard in the `if let` would stay locked
            // through the window calls below.
            let entered = lock(&self.entered).take();
            if let Some(strip) = entered {
                match strip.mode {
                    Mode::Standalone(_) if *lock(&self.strip) == Some(strip) => {
                        leave_pill();
                        update_strip(self.hwnd(), &self.strip, None);
                    }
                    Mode::Phone(..) => set_strip_alpha(self.hwnd(), IDLE_ALPHA),
                    _ => {}
                }
            }
            Ok(())
        })
    }

    fn Drop(
        &self,
        pdataobj: Ref<'_, IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        guarded(|| {
            let strip = self.entered_at(pt);
            *lock(&self.entered) = None;
            let had_pill = IN_DROP_SESSION.swap(false, Ordering::AcqRel);
            update_strip(self.hwnd(), &self.strip, None);
            // SAFETY: OLE supplies a writable output pointer.
            let accepted = if let Some(effect) = unsafe { pdweffect.as_mut() }
                && offer_copy(effect)
                && let Some(strip) = strip
            {
                let paths = sendable(extract_dropped_paths(&pdataobj));
                let accepted = if self.cancelled.load(Ordering::Acquire) || !accepts_paths(strip.mode, &paths)
                {
                    false
                } else {
                    match strip.mode {
                        Mode::Standalone(_) => {
                            crate::bridge::clipboard_overlays::on_edge_drop_files(paths, shift_held(keys));
                            true
                        }
                        Mode::Phone(edge) => {
                            let (x, y) = edge.nearest(pt.x, pt.y);
                            pointer_out::queue_file_drop(edge, x, y, paths)
                        }
                    }
                };
                if accepted {
                    *effect = DROPEFFECT_COPY;
                }
                accepted
            } else {
                false
            };
            if had_pill && !accepted {
                crate::bridge::clipboard_overlays::on_edge_drop_leave();
            }
            Ok(())
        })
    }
}

/// Applies non-activating topmost tool-window styles to the QML pill window
/// (`title`) and aligns it flush against the active monitor work area at the
/// drag Y position.
pub fn position_pill_window(title: &str) {
    let Some(work) = *lock(&ACTIVE_WORK) else {
        crate::platform::tray::apply_no_activate_style_by_title(title);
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
    // Not `GetWindowTextW`: for a window of this app on another thread, that waits
    // until the thread answers, however long it's busy (#1923).
    // SAFETY: `buf` is a live mutable UTF-16 buffer.
    let len = unsafe { InternalGetWindowText(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_reads_no_more_than_one_send_takes() {
        let max = nectarlink_protocol::messages::files::MAX_FILES as u32;
        assert_eq!(readable_count(0), 0);
        assert_eq!(readable_count(3), 3);
        assert_eq!(readable_count(max), max);
        assert_eq!(readable_count(max + 1), 0);
        assert_eq!(readable_count(u32::MAX), 0);
        assert!(!readable_len(0));
        assert!(readable_len(1));
        assert!(readable_len(MAX_PATH_LEN));
        assert!(!readable_len(MAX_PATH_LEN + 1));
        assert!(!readable_len(u32::MAX));
    }

    #[test]
    fn a_drag_is_told_by_the_systems_window_that_takes_the_mouse() {
        let never = || -> Option<String> { panic!("only the drag host's class needs its program") };
        let host = || Some(r"C:\Windows\System32\DataExchangeHost.exe".to_owned());
        // Explorer, Firefox: OLE's own window, in the app that drags.
        assert!(is_drag_capture("CLIPBRDWNDCLASS", never));
        // WinUI and other WinRT apps, the Files app among them (#1703).
        assert!(is_drag_capture("DragWindow", host));
        assert!(is_drag_capture("DragWindow", || Some(r"c:\windows\system32\dataexchangehost.EXE".into())));
        // An app's own window with that name, or one that can't be asked.
        assert!(!is_drag_capture("DragWindow", || Some(r"C:\Apps\Dock\dock.exe".into())));
        assert!(!is_drag_capture("DragWindow", || Some(r"C:\Apps\NotDataExchangeHost.exe".into())));
        assert!(!is_drag_capture("DragWindow", || None));
        // The picture that follows the pointer, a moved window, a slider, selected text.
        for class in ["DragVisualWindow", "CabinetWClass", "msctls_trackbar32", "Edit", ""] {
            assert!(!is_drag_capture(class, never), "{class}");
        }
    }

    #[test]
    fn side_parse_defaults_to_right() {
        assert_eq!(Side::parse("left"), Side::Left);
        assert_eq!(Side::parse(" LEFT "), Side::Left);
        assert_eq!(Side::parse("right"), Side::Right);
        assert_eq!(Side::parse(""), Side::Right);
        assert_eq!(Side::parse("top"), Side::Right);
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    /// Qt's own physical to logical step: divide, then round to nearest.
    fn qt_logical(physical: i32, scale: f64) -> i32 {
        (f64::from(physical) / scale).round() as i32
    }

    #[test]
    fn shelf_edge_outermost_column_is_in_the_trigger() {
        // Qt put 200%'s outermost column, 1919, one past a 960 wide screen.
        assert_eq!(qt_logical(1919, 2.0), 960);
        assert_eq!(qt_logical(1920, 2.0), 960);
        for (left, width, scale) in [
            (0, 1920, 1.0),
            (0, 1920, 1.5),
            (0, 2560, 1.5),
            (0, 1920, 1.75),
            (0, 3840, 2.0),
            (0, 3840, 2.5),
            (-2560, 2560, 1.25),
        ] {
            let logical_x = qt_logical(left, scale);
            let logical_width = qt_logical(width, scale);
            let right = left + width;
            let last = logical_column(right - 1, left, right, logical_x, logical_width).unwrap();
            let first = logical_column(left, left, right, logical_x, logical_width).unwrap();
            for thickness in [2, 4, 8] {
                let right_zone = logical_x + logical_width - thickness..logical_x + logical_width;
                assert!(right_zone.contains(&last), "{width}px at {scale}: {last} not in {right_zone:?}");
                let left_zone = logical_x..logical_x + thickness;
                assert!(left_zone.contains(&first), "{width}px at {scale}: {first} not in {left_zone:?}");
            }
        }
    }

    #[test]
    fn shelf_edge_pointer_off_the_monitor_keeps_qts_value() {
        assert_eq!(logical_column(1920, 0, 1920, 0, 960), None);
        assert_eq!(logical_column(-1, 0, 1920, 0, 960), None);
        assert_eq!(logical_column(5, 0, 0, 0, 960), None);
        assert_eq!(logical_column(5, 0, 1920, 0, 0), None);
        assert_eq!(logical_column(960, 0, 1920, 0, 1280), Some(640));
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
    fn phone_strip_stays_on_the_work_area_of_its_monitor_at_its_scale() {
        use pointer_flow::Side;
        let left = rect(-1280, -300, 0, 724);
        let left_work = rect(-1280, -300, 0, 684);
        let right = rect(0, 0, 1920, 1080);
        let strip = |mon, side, work, dpi| phone_strip(&edge(mon, side), mon, work, dpi);
        assert_eq!(strip(left, Side::Left, left_work, 144), Some(rect(-1280, -300, -1268, 684)));
        assert_eq!(strip(right, Side::Right, right, 96), Some(rect(1912, 0, 1920, 1080)));
        assert_eq!(phone_strip(&edge(left, Side::Left), right, right, 96), None, "another monitor's");
        assert_eq!(strip(right, Side::Right, rect(0, 0, 1880, 1080), 96), None, "a taskbar there");
        // Along the top of whichever screen it is, unless a taskbar is there.
        assert_eq!(strip(left, Side::Top, left_work, 144), Some(rect(-1280, -300, 0, -294)));
        assert_eq!(strip(right, Side::Top, right, 96), Some(rect(0, 0, 1920, 4)));
        assert_eq!(strip(right, Side::Top, rect(0, 48, 1920, 1080), 96), None);
        // Along the bottom only on a screen without a taskbar.
        assert_eq!(strip(right, Side::Bottom, right, 96), Some(rect(0, 1076, 1920, 1080)));
        assert_eq!(strip(left, Side::Bottom, left_work, 144), None);
        // Only where no other monitor is against it.
        let partly = Edge { free: (400, 1080), ..edge(right, Side::Right) };
        assert_eq!(
            phone_strip(&partly, right, rect(0, 0, 1920, 1040), 96),
            Some(rect(1912, 400, 1920, 1040))
        );
    }

    fn edge(mon: RECT, side: pointer_flow::Side) -> Edge {
        let screen =
            pointer_flow::Bounds { left: mon.left, top: mon.top, right: mon.right, bottom: mon.bottom };
        let device = nectarlink_core::DeviceId([1; 32]);
        let free = side.span(screen);
        Edge { device, side, screen, free, crosses: free, crosses_in_use: free, dpi: 96 }
    }

    #[test]
    fn a_refused_drag_has_the_edge_to_itself_until_it_ends() {
        let strip = || {
            let rect = RECT { left: 0, top: 0, right: 4, bottom: 1040 };
            Some(Strip { mode: Mode::Standalone(Side::Left), rect, work: rect, dpi: 96 })
        };
        let refused = AtomicBool::new(false);
        assert!(strip_wanted(true, &refused, strip).is_some());
        refused.store(true, Ordering::Relaxed);
        for _ in 0..3 {
            assert!(strip_wanted(true, &refused, || panic!("not looked for either")).is_none());
        }
        assert!(strip_wanted(false, &refused, strip).is_none());
        assert!(strip_wanted(true, &refused, strip).is_some(), "the next drag");
    }

    #[test]
    fn only_the_top_edge_can_be_a_windows() {
        let rect = RECT { left: 0, top: 0, right: 8, bottom: 1040 };
        for mode in [
            Mode::Standalone(Side::Left),
            Mode::Phone(edge(rect, pointer_flow::Side::Left)),
            Mode::Phone(edge(rect, pointer_flow::Side::Right)),
        ] {
            assert!(!is_a_windows(&Strip { mode, rect, work: rect, dpi: 96 }, 4));
        }
    }

    #[test]
    fn file_drop_never_reports_a_move() {
        use windows::Win32::System::Ole::DROPEFFECT_MOVE;
        let mut move_only = DROPEFFECT_MOVE;
        assert!(!offer_copy(&mut move_only));
        assert_eq!(move_only, DROPEFFECT_NONE);

        let mut both = DROPEFFECT_MOVE | DROPEFFECT_COPY;
        assert!(offer_copy(&mut both));
        assert_eq!(both, DROPEFFECT_NONE);
    }
}
