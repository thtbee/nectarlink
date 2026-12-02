// SPDX-License-Identifier: GPL-3.0-or-later
//! A temporary OLE drop target at the screen edge that faces the phone.
//! Its STA pumps OLE messages separately from the low-level mouse hooks.

use std::{cell::Cell, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, rc::Rc, sync::mpsc};

use nectarlink_core::DeviceId;
use windows::{
    Win32::{
        Foundation::{
            COLORREF, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT,
            POINTL, WPARAM,
        },
        Graphics::Gdi::{
            COLOR_HIGHLIGHT, GetMonitorInfoW, GetSysColorBrush, MONITOR_DEFAULTTONULL, MONITORINFO,
            MonitorFromPoint,
        },
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL},
            LibraryLoader::GetModuleHandleW,
            Ole::{
                CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
                OleInitialize, OleUninitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
            Threading::GetCurrentThreadId,
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
            Shell::{DragQueryFileW, GetScaleFactorForMonitor, HDROP},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EVENT_SYSTEM_CAPTURESTART,
                GUITHREADINFO, GetClassNameW, GetGUIThreadInfo, GetMessageW, HWND_TOPMOST, KillTimer,
                LWA_ALPHA, MSG, PostThreadMessageW, RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
                SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, TranslateMessage,
                WINEVENT_OUTOFCONTEXT, WM_APP, WM_QUIT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
    core::{Error, Ref, Result, implement, w},
};

use super::{Bounds, Event, ON_PHONE, Side, cursor, desktop, pc_has_the_mouse, phone_target, queue_drop};
use std::sync::atomic::Ordering;

const STRIP_DIP: i32 = 8;
const POLL_MS: u32 = 32;
const DRAG_STARTED: u32 = WM_APP;
const IDLE_ALPHA: u8 = 1;
const HOVER_ALPHA: u8 = 110;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Active {
    target: (DeviceId, Side),
    rect: Bounds,
}

pub(super) struct EdgeDropThread(u32);

impl EdgeDropThread {
    pub(super) fn start() -> Option<Self> {
        let (ready, started) = mpsc::sync_channel(1);
        std::thread::Builder::new().name("pointer-edge-drop".into()).spawn(move || run(ready)).ok()?;
        started.recv_timeout(std::time::Duration::from_secs(2)).ok().map(Self)
    }
}

impl Drop for EdgeDropThread {
    fn drop(&mut self) {
        // SAFETY: the STA created its message queue before publishing its ID.
        let _ = unsafe { PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

fn run(ready: mpsc::SyncSender<u32>) {
    // SAFETY: this dedicated thread owns the window and stays in this STA.
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if OleInitialize(None).is_err() {
            return;
        }
        run_window(ready);
        OleUninitialize();
    }
}

fn create_strip() -> Result<HWND> {
    // SAFETY: the window procedure and class name live for the process. The
    // system owns the class brush. This popup starts hidden and never activates.
    unsafe {
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("NectarLinkPointerEdgeDrop");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(strip_proc),
            hInstance: instance,
            hbrBackground: GetSysColorBrush(COLOR_HIGHLIGHT),
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(Error::from_thread());
        }
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }
}

unsafe extern "system" fn strip_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: these are the unmodified arguments supplied by the window manager.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn run_window(ready: mpsc::SyncSender<u32>) {
    let Ok(hwnd) = create_strip() else {
        return;
    };
    let active = Rc::new(Cell::new(None));
    let target: IDropTarget =
        FileDropTarget { hwnd, active: active.clone(), entered: Cell::new(None) }.into();
    // SAFETY: the drop target and window both belong to this STA. The window
    // stays alive and processes messages until its registration is revoked.
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), IDLE_ALPHA, LWA_ALPHA);
        if RegisterDragDrop(hwnd, &target).is_ok() {
            if ready.send(GetCurrentThreadId()).is_ok() {
                pump_window(hwnd, &active);
            }
            active.set(None);
            let _ = RevokeDragDrop(hwnd);
        }
        let _ = DestroyWindow(hwnd);
    }
}

fn pump_window(hwnd: HWND, active: &Cell<Option<Active>>) {
    // SAFETY: this STA owns the window and is the only thread that receives
    // the out-of-context callback. All window messages stay on this thread.
    unsafe {
        let capture = SetWinEventHook(
            EVENT_SYSTEM_CAPTURESTART,
            EVENT_SYSTEM_CAPTURESTART,
            None,
            Some(capture_started),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        // A timer tracks changes in monitor and ends when OLE drops capture.
        // The WinEvent lets the thread sleep while the mouse is idle.
        let mut polling = false;
        let mut drag_thread = 0;
        let mut msg = MSG { message: DRAG_STARTED, ..Default::default() };
        loop {
            let drag_started = msg.message == DRAG_STARTED;
            if drag_started {
                drag_thread = msg.wParam.0 as u32;
            }
            if drag_started || (msg.hwnd == hwnd && msg.message == WM_TIMER) {
                let dragging = ole_drag_in_progress(drag_thread);
                let next = if dragging { strip_for_drag() } else { None };
                update_strip(hwnd, active, next);
                if dragging || capture.is_invalid() {
                    if !polling {
                        polling = SetTimer(Some(hwnd), 1, POLL_MS, None) != 0;
                    }
                } else if polling {
                    let _ = KillTimer(Some(hwnd), 1);
                    polling = false;
                }
            } else {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                break;
            }
        }
        if !capture.is_invalid() {
            let _ = UnhookWinEvent(capture);
        }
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
    if is_ole_capture(hwnd) {
        // SAFETY: this callback is on the thread with the message queue.
        let _ = unsafe {
            PostThreadMessageW(GetCurrentThreadId(), DRAG_STARTED, WPARAM(source_thread as usize), LPARAM(0))
        };
    }
}

fn update_strip(hwnd: HWND, active: &Cell<Option<Active>>, next: Option<Active>) {
    if next == active.get() {
        return;
    }
    active.set(None);
    if let Some(next) = next {
        let r = next.rect;
        // SAFETY: repositioning this STA's window in physical screen pixels.
        if unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
        .is_ok()
        {
            active.set(Some(next));
            return;
        }
    }
    // SAFETY: a hidden window is skipped by Windows hit testing.
    let _ = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), IDLE_ALPHA, LWA_ALPHA) };
    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
}

fn strip_for_drag() -> Option<Active> {
    if ON_PHONE.load(Ordering::Acquire) {
        return None;
    }
    let target = phone_target()?;
    let (x, y) = cursor()?;
    let point = POINT { x, y };
    // SAFETY: Win32 fills the sized monitor info for the monitor under the
    // pointer. The monitor coordinates and hook coordinates use physical pixels.
    let (monitor, info) = unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONULL);
        let mut info =
            MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if monitor.is_invalid() || !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        (monitor, info)
    };
    let to_bounds = |r: windows::Win32::Foundation::RECT| Bounds {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    };
    // SAFETY: the monitor was just found above. The scale is a percentage.
    let scale = unsafe { GetScaleFactorForMonitor(monitor) }
        .map_or(100, |scale| if scale.0 > 0 { scale.0 } else { 100 });
    let rect = edge_strip(desktop(), to_bounds(info.rcMonitor), to_bounds(info.rcWork), target.1, scale)?;
    pc_has_the_mouse().is_none().then_some(Active { target, rect })
}

fn ole_drag_in_progress(source_thread: u32) -> bool {
    let mut gui = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    // SAFETY: Win32 fills the sized info for the source's GUI thread (or the
    // foreground thread if the OLE drag was in progress when we started).
    unsafe { GetGUIThreadInfo(source_thread, &mut gui) }.is_ok() && is_ole_capture(gui.hwndCapture)
}

fn is_ole_capture(hwnd: HWND) -> bool {
    if hwnd.is_invalid() {
        return false;
    }
    let mut class = [0; 32];
    // SAFETY: Win32 writes into caller-owned buffers. Windows' OLE drag
    // loop takes capture on its own CLIPBRDWNDCLASS window. A held mouse
    // button alone also matches scrollbars, selections and pen/touch gestures.
    let n = unsafe { GetClassNameW(hwnd, &mut class) };
    n > 0 && "CLIPBRDWNDCLASS".encode_utf16().eq(class[..n as usize].iter().copied())
}

fn edge_strip(desk: Bounds, monitor: Bounds, work: Bounds, side: Side, scale: i32) -> Option<Bounds> {
    if monitor.left >= monitor.right || work.top >= work.bottom {
        return None;
    }
    let width = (STRIP_DIP * scale / 100).clamp(1, monitor.right - monitor.left);
    let (left, right) = match side {
        Side::Left if monitor.left == desk.left && work.left == monitor.left => {
            (monitor.left, monitor.left + width)
        }
        Side::Right if monitor.right == desk.right && work.right == monitor.right => {
            (monitor.right - width, monitor.right)
        }
        _ => return None,
    };
    Some(Bounds { left, right, top: work.top, bottom: work.bottom })
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

#[implement(IDropTarget)]
struct FileDropTarget {
    hwnd: HWND,
    active: Rc<Cell<Option<Active>>>,
    entered: Cell<Option<Active>>,
}

impl FileDropTarget {
    fn at(&self, point: &POINTL) -> Option<Active> {
        let active = self.active.get()?;
        let r = active.rect;
        (point.x >= r.left && point.x < r.right && point.y >= r.top && point.y < r.bottom).then_some(active)
    }

    fn set_alpha(&self, alpha: u8) {
        // SAFETY: `self.hwnd` is owned by this STA and has `WS_EX_LAYERED`.
        let _ = unsafe { SetLayeredWindowAttributes(self.hwnd, COLORREF(0), alpha, LWA_ALPHA) };
    }
}

/// Reads the source's allowed effects and defaults to rejecting the drop.
fn offer_copy(effect: &mut DROPEFFECT) -> bool {
    let can_copy = effect.0 & DROPEFFECT_COPY.0 != 0;
    *effect = DROPEFFECT_NONE;
    can_copy
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for FileDropTarget_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.entered.set(None);
        // SAFETY: OLE supplies the writable output pointer for this call.
        let Some(effect) = (unsafe { effect.as_mut() }) else { return Ok(()) };
        let active = self.at(point);
        if offer_copy(effect)
            && active.is_some()
            // SAFETY: OLE borrows the data object for the callback. The format lives through the call.
            && data.as_ref().is_some_and(|data| unsafe { data.QueryGetData(&hdrop_format()) }.is_ok())
        {
            self.entered.set(active);
            self.set_alpha(HOVER_ALPHA);
            *effect = DROPEFFECT_COPY;
        }
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, point: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        // SAFETY: OLE supplies the writable output pointer for this call.
        let Some(effect) = (unsafe { effect.as_mut() }) else { return Ok(()) };
        if offer_copy(effect) && self.entered.get().is_some_and(|entered| self.at(point) == Some(entered)) {
            *effect = DROPEFFECT_COPY;
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.entered.set(None);
        self.set_alpha(IDLE_ALPHA);
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: OLE supplies the writable output pointer for this call.
        let Some(effect) = (unsafe { effect.as_mut() }) else { return Ok(()) };
        let entered = self.entered.take();
        self.set_alpha(IDLE_ALPHA);
        if offer_copy(effect)
            && let Some(active) = self.at(point).filter(|active| Some(*active) == entered)
            && pc_has_the_mouse().is_none()
            && let Some(paths) = data.as_ref().and_then(drop_paths)
        {
            let x = match active.target.1 {
                Side::Left => active.rect.left,
                Side::Right => active.rect.right - 1,
            };
            if queue_drop(active.target, Event::FilesDropped { x, y: point.y, paths }) {
                *effect = DROPEFFECT_COPY;
            }
        }
        Ok(())
    }
}

fn drop_paths(data: &IDataObject) -> Option<Vec<PathBuf>> {
    // SAFETY: requesting a CF_HDROP global memory handle we own until
    // ReleaseStgMedium. Only DragQueryFileW reads it while it's live.
    unsafe {
        let mut medium = data.GetData(&hdrop_format()).ok()?;
        let paths = if medium.tymed == TYMED_HGLOBAL.0 as u32 && !medium.u.hGlobal.is_invalid() {
            read_paths(HDROP(medium.u.hGlobal.0))
        } else {
            None
        };
        ReleaseStgMedium(&mut medium);
        paths
    }
}

/// The caller owns a live CF_HDROP handle. No filesystem access here.
unsafe fn read_paths(drop: HDROP) -> Option<Vec<PathBuf>> {
    // SAFETY: the source returned a live HDROP. The query with no buffer
    // reports a count or path length. The second call copies to our buffer.
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None);
        if count == 0 || count as usize > nectarlink_protocol::messages::files::MAX_FILES {
            return None;
        }
        (0..count)
            .map(|i| {
                let len = DragQueryFileW(drop, i, None) as usize;
                if !(1..=32_767).contains(&len) {
                    return None;
                }
                let mut buf = vec![0; len + 1];
                if DragQueryFileW(drop, i, Some(&mut buf)) as usize != len {
                    return None;
                }
                let path = PathBuf::from(OsString::from_wide(&buf[..len]));
                path.is_absolute().then_some(path)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_stays_on_the_outer_work_area_at_each_monitors_scale() {
        let desk = Bounds { left: -1280, top: -300, right: 1920, bottom: 1080 };
        let left = Bounds { left: -1280, top: -300, right: 0, bottom: 724 };
        let right = Bounds { left: 0, top: 0, right: 1920, bottom: 1080 };
        let left_work = Bounds { bottom: 684, ..left };
        assert_eq!(
            edge_strip(desk, left, left_work, Side::Left, 150),
            Some(Bounds { right: -1268, ..left_work }),
        );
        assert_eq!(edge_strip(desk, right, right, Side::Right, 100), Some(Bounds { left: 1912, ..right }),);
        assert_eq!(edge_strip(desk, left, left_work, Side::Right, 150), None);
        assert_eq!(edge_strip(desk, right, right, Side::Left, 100), None);
        let taskbar_on_right = Bounds { right: 1880, ..right };
        assert_eq!(edge_strip(desk, right, taskbar_on_right, Side::Right, 100), None);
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
