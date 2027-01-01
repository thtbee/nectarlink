// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The PC's mouse and keyboard on a phone beside it (#107), on Windows.
//!
//! A low-level mouse hook runs on a thread of its own while a phone set beside
//! the PC is connected. Until the mouse is pushed against the edge facing the
//! phone it only looks, and passes on nothing but the moves near that edge.
//! A keyboard hook joins it while the mouse goes over: they hold the
//! cursor still (in the middle of that screen, so Windows never clips a move
//! towards the edge to nothing) and pass what the mouse and keyboard do to the
//! phone instead: moves as counts for the phone's own pointer
//! (`pointer.move`), keys as `mirror.input`. The mouse comes back when the
//! phone's pointer is pushed against its edge facing the PC, on Ctrl+Alt+Esc,
//! or as soon as the phone stops answering. `pointer_flow` has the arithmetic.
//!
//! The phone can also sit above the PC (#1450): then it's the top edge, where
//! a maximized window has its title, tabs and buttons, so a push there has to
//! go on for longer (`pointer_flow::AtEdge`).
//!
//! The user's own shortcuts (`beside_shortcuts`, #1411, #1633) also take it
//! over and back. Windows fires them while the mouse is on the PC; over there
//! it never sees the keys, so the keyboard hook finds them
//! (`pointer_flow::KeyOwners`) and tells the tray's window as Windows would.
//!
//! Another PC beside this one (D432) takes the mouse the same way
//! (`pointer_in` over there), and its keys as remote input (`remote.input`):
//! by where they are on the keyboard, so they type in that PC's keyboard
//! language (#1450), or to one that doesn't take them so (a Mac, an older
//! NectarLink), as the text they type with this PC's.
//!
//! Nobody is left without a mouse or keyboard (`tests` try each):
//!
//! - If the app crashes or is killed, Windows takes the hooks and the window that hides
//!   the cursor away with it.
//! - If the flow panics, it lets go as it ends. If it hangs, the hooks, which are on a
//!   thread of their own, let go at the next move or key ([`let_go_if_it_hangs`]).
//! - If the hooks' own thread hangs, Windows goes on without them after a moment.
//!
//! A precision touchpad's scrolling never reaches the low-level mouse hook:
//! Windows turns the two-finger gesture into scrolling for the window under
//! the cursor itself (#1329). While the mouse is on the phone, a small
//! invisible window of ours sits under the held cursor, so that scrolling
//! comes to it and goes on to the phone like a wheel's.
//!
//! That window also hides the held cursor (#1329), with "Hide the PC pointer
//! while it's on the phone" on: it answers `WM_SETCURSOR` with no cursor at
//! all. Nothing system-wide changes, so the cursor shows again as soon as it
//! isn't over that window, whatever the way back (`pointer_flow::hides_cursor`),
//! and there's nothing to put back after a crash. The mouse comes back on
//! the edge it went over, as far down as the phone's pointer was.
//!
//! The hook procedures only track buttons and queue events: Windows drops a
//! low-level hook that's slow to answer. OLE file drops use a separate STA.

#![allow(unsafe_code)]

use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU8, AtomicU32, Ordering},
    mpsc,
};
use std::time::Instant;

use windows::Win32::{
    Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromPoint},
    System::{
        LibraryLoader::GetModuleHandleW,
        SystemInformation::GetTickCount,
        Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST},
    },
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
            SetThreadDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, GetKeyState, HKL, ToUnicodeEx, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_XBUTTON1,
            VK_XBUTTON2,
        },
        Shell::{
            ABE_BOTTOM, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA, QUNS_BUSY, QUNS_PRESENTATION_MODE,
            QUNS_RUNNING_D3D_FULL_SCREEN, SHAppBarMessage, SHQueryUserNotificationState,
        },
        WindowsAndMessaging::{
            CURSOR_SHOWING, CURSORINFO, CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
            DispatchMessageW, GA_ROOT, GetAncestor, GetClassNameW, GetClipCursor, GetCursorInfo,
            GetCursorPos, GetDesktopWindow, GetMessageW, GetShellWindow, GetSystemMetrics, GetWindowRect,
            HC_ACTION, HHOOK, HWND_TOPMOST, IDC_ARROW, KBDLLHOOKSTRUCT, KillTimer, LLKHF_EXTENDED,
            LLMHF_INJECTED, LWA_ALPHA, LoadCursorW, MA_NOACTIVATE, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE,
            PeekMessageW, PostThreadMessageW, RegisterClassExW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
            SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_ASYNCWINDOWPOS, SWP_HIDEWINDOW, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetCursor, SetCursorPos,
            SetLayeredWindowAttributes, SetTimer, SetWindowPos, SetWindowsHookExW, UnhookWindowsHookEx,
            WH_KEYBOARD_LL, WH_MOUSE_LL, WINDOWPOS, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
            WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEHWHEEL, WM_MOUSEMOVE,
            WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSKEYDOWN, WM_SYSKEYUP,
            WM_TIMER, WM_WINDOWPOSCHANGED, WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSEXW, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WindowFromPoint,
        },
    },
};
use windows::core::w;

use crate::pointer_flow::{
    self, AtEdge, Bounds, Edge, KeyEvent, KeyOwners, KeyTo, Monitor, NearEdge, Seen, Shortcut, Side, Stroke,
    Typed, vk,
};
use crate::pointer_out::{Event, Os, queue};

/// The mouse is on the phone: the hooks hold the cursor and swallow input.
static ON_PHONE: AtomicBool = AtomicBool::new(false);
/// Held PC mouse buttons. A drag stays local until OLE accepts its drop.
static HELD_BUTTONS: AtomicU8 = AtomicU8::new(0);
/// Where the cursor is held while on the phone: the middle of the screen it
/// left, so Windows doesn't clip a move towards the edge to nothing.
static PARK_X: AtomicI32 = AtomicI32::new(0);
static PARK_Y: AtomicI32 = AtomicI32::new(0);
/// Where it was before.
static LEFT_X: AtomicI32 = AtomicI32::new(0);
static LEFT_Y: AtomicI32 = AtomicI32::new(0);
/// The hooks let go by themselves, and the flow hasn't heard of it yet.
static LET_GO: AtomicBool = AtomicBool::new(false);
/// How long the flow may be at one event before they do. Pasting waits for the
/// clipboard's owner, and there are slow ones.
const HANGS: std::time::Duration = std::time::Duration::from_secs(2);
/// When the mouse last came back from the phone (`GetTickCount`), while moves
/// Windows worked out from the held cursor may still reach the hook; 0 once
/// a move from where it came back went through.
static CAME_BACK_AT: AtomicU32 = AtomicU32::new(0);
/// Wheel turned on the phone but not yet a whole notch (a touchpad's small steps).
static WHEEL_REST: AtomicI32 = AtomicI32::new(0);
/// The hook thread's ID while it runs, 0 while there's none.
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
/// To the hook thread: watch the keyboard too (`wparam` 1) or not any more (0).
const WM_WATCH_KEYS: u32 = WM_APP + 1;
/// The window that catches a touchpad's scrolling under the held cursor
/// (its `HWND`), while the hook thread runs; 0 when there's none.
static CATCHER: AtomicIsize = AtomicIsize::new(0);
/// How big that window is, in physical pixels, around the held cursor.
const CATCHER_SIZE: i32 = 64;
/// The shortcuts to find while the mouse is on the phone, as the tray
/// registered them ([`set_shortcuts`]).
static SHORTCUTS: Mutex<Vec<Shortcut>> = Mutex::new(Vec::new());
/// How long the keyboard is still watched once the hooks aren't needed, for a
/// key held from over there to come up, in ms.
const LAST_KEYS_MS: u32 = 5_000;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the PC's mouse is on the phone (or PC) beside it now.
pub(crate) fn has_the_mouse() -> bool {
    ON_PHONE.load(Ordering::Acquire)
}

/// The shortcuts that work while the mouse is on the phone too, where Windows
/// can't fire them. Their IDs are the tray's.
pub(crate) fn set_shortcuts(shortcuts: Vec<Shortcut>) {
    *lock(&SHORTCUTS) = shortcuts;
}

/// The hook thread's ID.
pub(crate) type Running = u32;

pub(crate) fn stop_hooks(thread: Running) {
    // SAFETY: posting WM_QUIT to the hook thread's own queue ends its loop.
    let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
}

/// What the flow asks of Windows.
pub(crate) fn os() -> Windows {
    Windows
}

pub(crate) struct Windows;

impl Os for Windows {
    fn start_thread(&self) {
        // SAFETY: the flow uses screen coordinates from the low-level hooks and
        // the drop target, both in physical pixels.
        let _ = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    }

    fn now_ms(&self) -> u32 {
        // SAFETY: GetTickCount has no preconditions.
        unsafe { GetTickCount() }
    }

    fn cursor(&self) -> Option<(i32, i32)> {
        cursor()
    }

    fn monitors(&self) -> Vec<Monitor> {
        // SAFETY: this thread's own, put back after: the monitors in the hooks' pixels.
        let before = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let monitors = super::displays::monitors();
        // SAFETY: what it was.
        let _ = unsafe { SetThreadDpiAwarenessContext(before) };
        monitors
    }

    fn monitors_unknown(&self) -> bool {
        super::displays::monitors_unknown()
    }

    fn screens(&self) -> Vec<Bounds> {
        screens()
    }

    fn look_again(&self) {
        crate::pointer_out::look_again();
    }

    fn share(&self, device: nectarlink_core::DeviceId, paths: Vec<std::path::PathBuf>) {
        crate::transfers::send_share(device, paths);
    }

    fn at_the_edge(&self, edge: &Edge, x: i32) -> AtEdge {
        at_the_edge(edge.side, edge.screen, x, edge.side.line(edge.screen))
    }

    fn buttons_held(&self) -> bool {
        buttons_held()
    }

    fn has_the_mouse(&self) -> Option<&'static str> {
        pc_has_the_mouse()
    }

    fn watch_keys(&self, on: bool) {
        watch_keys(on);
    }

    fn mods(&self) -> u32 {
        mods_on_the_pc()
    }

    fn right_alt_held(&self) -> bool {
        held_on_the_pc(vk::RMENU)
    }

    fn caps_on(&self) -> bool {
        // SAFETY: GetKeyState has no preconditions.
        let state = unsafe { GetKeyState(vk::CAPITAL as i32) };
        state & 1 != 0
    }

    fn layout(&self) -> isize {
        // The flow's thread keeps the one it started with.
        super::input::foreground_layout().0 as isize
    }

    fn typed_on(&self, layout: isize, strokes: &[Stroke]) -> Typed {
        typed_on(HKL(layout as *mut _), strokes)
    }

    fn clipboard(&self) -> Option<String> {
        match super::clipboard::read_for_paste() {
            super::clipboard::Clip::Text { text, .. } => Some(text),
            _ => None,
        }
    }

    fn hold(&self, screen: Bounds) -> Option<(i32, i32)> {
        let (x, y) = ((screen.left + screen.right) / 2, (screen.top + screen.bottom) / 2);
        let (left_x, left_y) = cursor().unwrap_or((x, y));
        LEFT_X.store(left_x, Ordering::Relaxed);
        LEFT_Y.store(left_y, Ordering::Relaxed);
        PARK_X.store(x, Ordering::Relaxed);
        PARK_Y.store(y, Ordering::Relaxed);
        LET_GO.store(false, Ordering::Release);
        // SAFETY: SetCursorPos has no preconditions.
        let _ = unsafe { SetCursorPos(x, y) };
        ON_PHONE.store(true, Ordering::Release);
        // A touchpad's scrolling goes to the window under the cursor.
        catch_scroll(Some((x, y)));
        Some((x, y))
    }

    fn hold_again(&self) -> Option<(i32, i32)> {
        hold_cursor()
    }

    fn give_back(&self, (x, y): (i32, i32)) {
        // Let go of already: the user may have moved it since.
        if LET_GO.swap(false, Ordering::AcqRel) {
            return;
        }
        // The cursor goes to the edge while the hooks still swallow the
        // mouse, and only then do they let it through: a move they then
        // see either started from the edge, or was worked out from the
        // held cursor before it moved, and that one they drop rather
        // than let it land the cursor back in the middle of the screen.
        // At the edge it's off the window that hid it (#1329), so it
        // shows there, not in the middle first.
        // SAFETY: SetCursorPos has no preconditions.
        let _ = unsafe { SetCursorPos(x, y) };
        CAME_BACK_AT.store(self.now_ms().max(1), Ordering::Release);
        ON_PHONE.store(false, Ordering::Release);
        catch_scroll(None);
    }

    fn let_go(&self) -> bool {
        let held = ON_PHONE.swap(false, Ordering::AcqRel);
        if held {
            catch_scroll(None);
            watch_keys(false);
        }
        held
    }
}

/// While the mouse is on the phone, gives it and the keyboard back at once when the flow
/// hangs: whether it did. What they do would go nowhere, Ctrl+Alt+Esc included.
fn let_go_if_it_hangs() -> bool {
    if crate::pointer_out::stuck_for() <= HANGS || !ON_PHONE.swap(false, Ordering::AcqRel) {
        return false;
    }
    LET_GO.store(true, Ordering::Release);
    // SAFETY: SetCursorPos has no preconditions.
    let _ = unsafe { SetCursorPos(LEFT_X.load(Ordering::Relaxed), LEFT_Y.load(Ordering::Relaxed)) };
    catch_scroll(None);
    tracing::warn!("the PC's mouse and keyboard were let go of: the flow hangs");
    queue(Event::LetGo("the flow hangs"));
    true
}

/// Watches the keyboard too, for as long as the mouse is on the phone.
fn watch_keys(on: bool) {
    let thread = HOOK_THREAD.load(Ordering::Acquire);
    if thread != 0 {
        // SAFETY: a message for the hook thread's own loop.
        let _ = unsafe { PostThreadMessageW(thread, WM_WATCH_KEYS, WPARAM(usize::from(on)), LPARAM(0)) };
    }
}

/// Starts the hook thread; its ID once the hooks are in.
pub(crate) fn start_hooks() -> Option<u32> {
    let (ready, started) = mpsc::sync_channel(1);
    std::thread::Builder::new().name("pointer-hooks".into()).spawn(move || hook_thread(ready)).ok()?;
    started.recv_timeout(std::time::Duration::from_secs(5)).ok().flatten()
}

/// The mouse buttons physically down now, in `HELD_BUTTONS`' bits.
fn buttons_down() -> u8 {
    // SAFETY: these calls just read the buttons' physical state.
    unsafe {
        [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
            .into_iter()
            .enumerate()
            .fold(0, |held, (i, key)| held | (u8::from(GetAsyncKeyState(i32::from(key.0)) < 0) << i))
    }
}

/// Whether a PC mouse button is held. The hooks miss a button going up on
/// a secure desktop (UAC, Ctrl+Alt+Del); with none down any more, what they
/// hold is cleared, so a lost release can't keep the mouse on the PC.
fn buttons_held() -> bool {
    if HELD_BUTTONS.load(Ordering::Relaxed) == 0 {
        return false;
    }
    if buttons_down() == 0 {
        HELD_BUTTONS.store(0, Ordering::Relaxed);
        return false;
    }
    true
}

fn hook_thread(ready: mpsc::SyncSender<Option<u32>>) {
    HELD_BUTTONS.store(buttons_down(), Ordering::Relaxed);
    // SAFETY: the hooks compare the cursor's position with theirs, which is
    // in physical pixels.
    let _ = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    // Windows moves the pointer only once the hook has answered: ahead of
    // whatever else keeps the PC busy.
    // SAFETY: this thread's own priority.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    // SAFETY: a low-level hook with a procedure that lives for the whole
    // program; removed before the thread ends.
    let Ok(mouse) = (unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0) }) else {
        tracing::warn!("can't watch the mouse for a phone beside the PC");
        let _ = ready.send(None);
        return;
    };
    let catcher = create_catcher();
    if catcher.is_none() {
        tracing::warn!("can't catch a touchpad's scrolling for a phone beside the PC");
    }
    let mut msg = MSG::default();
    // SAFETY: create the message queue before configure() can post to it.
    let _ = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE) };
    // SAFETY: no preconditions.
    let me = unsafe { GetCurrentThreadId() };
    HOOK_THREAD.store(me, Ordering::Release);
    let started = ready.send(Some(me)).is_ok();
    let mut keyboard: Option<HHOOK> = None;
    // SAFETY: the message loop low-level hooks and the catcher need on their
    // thread; `msg` came from GetMessageW.
    unsafe {
        // With nobody waiting any more (a PC that was just waking up), nobody
        // could stop this thread either: it goes at once.
        while started && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.hwnd.is_invalid() && msg.message == WM_WATCH_KEYS {
                let on = msg.wParam.0 != 0;
                KEYS_WANTED.set(on);
                if on && keyboard.is_none() {
                    keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0)
                        .inspect_err(|e| tracing::warn!(error = %e, "can't send the PC's keys to the phone"))
                        .ok();
                } else if !on && !remote_keys_held() {
                    // With a key still down that went down over there, its
                    // release asks again (`keyboard_proc`).
                    if let Some(hook) = keyboard.take() {
                        let _ = UnhookWindowsHookEx(hook);
                    }
                }
                continue;
            }
            DispatchMessageW(&msg);
        }
    }
    let _ = HOOK_THREAD.compare_exchange(me, 0, Ordering::AcqRel, Ordering::Relaxed);
    ON_PHONE.store(false, Ordering::Release);
    // SAFETY: unhooking what this thread set.
    unsafe {
        let _ = UnhookWindowsHookEx(mouse);
    }
    if let Some(hwnd) = catcher {
        // Unless a later hook thread's window is there already.
        let _ = CATCHER.compare_exchange(hwnd.0 as isize, 0, Ordering::AcqRel, Ordering::Relaxed);
        // SAFETY: the window this thread made.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
    if let Some(hook) = keyboard {
        wait_for_keys_up();
        // SAFETY: unhooking what this thread set.
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
}

/// The phone is gone, or not beside the PC any more: keys that went down over
/// there are kept from Windows until they come up, or one still held would
/// start typing here. Not for long: a release can be missed.
fn wait_for_keys_up() {
    if !remote_keys_held() {
        return;
    }
    LAST_KEYS.set(true);
    KEYS_WANTED.set(false);
    let mut msg = MSG::default();
    // SAFETY: a timer and message loop of this thread's own, as the hook needs.
    unsafe {
        let timer = SetTimer(None, 0, LAST_KEYS_MS, None);
        while timer != 0 && remote_keys_held() && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.hwnd.is_invalid() && msg.message == WM_TIMER {
                break;
            }
            DispatchMessageW(&msg);
        }
        let _ = KillTimer(None, timer);
    }
}

/// Makes the window that catches a touchpad's scrolling, hidden, on this
/// thread, and remembers it in `CATCHER`. Topmost, never active, and all but
/// see-through (alpha 1 of 255), but not click-through: Windows sends the
/// touchpad's scrolling to the window under the cursor, and that's it. Being
/// under the cursor, it also says what the cursor looks like there: nothing,
/// while it's hidden (#1329).
fn create_catcher() -> Option<HWND> {
    let class_name = w!("NectarLinkScrollCatcher");
    // SAFETY: the running executable's own module handle.
    let hinstance = unsafe { GetModuleHandleW(None) }.ok()?;
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(catcher_proc),
        hInstance: hinstance.into(),
        // SAFETY: a system cursor; no module needed.
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        lpszClassName: class_name,
        ..Default::default()
    };
    // SAFETY: a valid class; registering it again (a later hook thread)
    // fails harmlessly and the first registration stands.
    unsafe { RegisterClassExW(&wc) };
    // SAFETY: a hidden top-level popup owned by this thread.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            class_name,
            w!("NectarLink"),
            WS_POPUP,
            0,
            0,
            CATCHER_SIZE,
            CATCHER_SIZE,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
    }
    .ok()?;
    // SAFETY: `hwnd` has WS_EX_LAYERED.
    let _ = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA) };
    CATCHER.store(hwnd.0 as isize, Ordering::Release);
    Some(hwnd)
}

/// Puts the window that catches a touchpad's scrolling around the cursor
/// held at `at`, above every other window, or (`None`) hides it. Asynchronous:
/// the hook thread moves its own window when it next pumps messages.
fn catch_scroll(at: Option<(i32, i32)>) {
    let raw = CATCHER.load(Ordering::Acquire);
    if raw == 0 {
        return;
    }
    let hwnd = HWND(raw as *mut std::ffi::c_void);
    let flags = SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    let half = CATCHER_SIZE / 2;
    // SAFETY: a window of the hook thread's; with SWP_ASYNCWINDOWPOS the
    // change is posted to that thread rather than waited for. If the window
    // went with the thread in the meantime, the call just fails.
    let _ = unsafe {
        match at {
            Some((x, y)) => SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x - half,
                y - half,
                CATCHER_SIZE,
                CATCHER_SIZE,
                flags | SWP_SHOWWINDOW,
            ),
            None => SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                flags | SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            ),
        }
    };
}

/// Whether the held cursor is hidden now (#1329).
fn hide_cursor_now() -> bool {
    pointer_flow::hides_cursor(ON_PHONE.load(Ordering::Acquire), crate::settings::hide_cursor_on_phone())
}

unsafe extern "system" fn catcher_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        match msg {
            // The cursor over this window: none at all while the mouse is on the
            // phone. Anywhere else, or once it's back, the window under it sets
            // it again as usual.
            WM_SETCURSOR if hide_cursor_now() => {
                // SAFETY: no cursor is a valid cursor; it only applies while the
                // cursor is over this thread's window.
                let _ = unsafe { SetCursor(None) };
                LRESULT(1)
            }
            // Shown under the cursor that's held still: Windows asks it about
            // the cursor on the next move it works out, and this hides it now.
            WM_WINDOWPOSCHANGED => {
                // SAFETY: for WM_WINDOWPOSCHANGED, lparam points at a WINDOWPOS.
                let pos = unsafe { &*(lparam.0 as *const WINDOWPOS) };
                if pos.flags.0 & SWP_SHOWWINDOW.0 != 0 && hide_cursor_now() {
                    // SAFETY: as above.
                    let _ = unsafe { SetCursor(None) };
                }
                // SAFETY: the rest as any window would.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
            WM_MOUSEWHEEL => {
                if ON_PHONE.load(Ordering::Acquire) {
                    wheel(i32::from((wparam.0 >> 16) as u16 as i16));
                }
                LRESULT(0)
            }
            // The phone takes no sideways scrolling; it doesn't reach the PC either.
            WM_MOUSEHWHEEL => LRESULT(0),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // SAFETY: everything else as any window would.
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }))
    .unwrap_or_else(|_| {
        // SAFETY: as any window would if the handling above panicked.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    })
}

/// The wheel turned by `delta` (120 a notch) while the mouse is on the phone:
/// whole notches go to the phone, a touchpad's small steps add up to them.
fn wheel(delta: i32) {
    let mut rest = WHEEL_REST.load(Ordering::Relaxed);
    let notches = pointer_flow::wheel_notches(&mut rest, delta);
    WHEEL_REST.store(rest, Ordering::Relaxed);
    if notches != 0 {
        queue(Event::Wheel(notches.clamp(-127, 127) as i8));
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if code == HC_ACTION as i32 {
            // SAFETY: for HC_ACTION, lparam points at an MSLLHOOKSTRUCT.
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            let msg = wparam.0 as u32;
            track_buttons(msg, info.mouseData);
            let own = is_own(info.dwExtraInfo);
            if ON_PHONE.load(Ordering::Acquire) {
                if let_go_if_it_hangs() {
                    // This one was still worked out from where the cursor was held.
                    return LRESULT(1);
                }
                match msg {
                    // Made here for this PC, with its mouse still over there: never the phone's.
                    // A button that comes up still does so on the PC.
                    WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP if own => {
                        // SAFETY: passing the event on.
                        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
                    }
                    _ if own => {}
                    WM_MOUSEMOVE => {
                        let (px, py) = (PARK_X.load(Ordering::Relaxed), PARK_Y.load(Ordering::Relaxed));
                        queue(Event::Delta(info.pt.x - px, info.pt.y - py, info.time));
                    }
                    WM_LBUTTONDOWN => queue(Event::Button(1, true)),
                    WM_LBUTTONUP => queue(Event::Button(1, false)),
                    WM_RBUTTONDOWN => queue(Event::Button(2, true)),
                    WM_RBUTTONUP => queue(Event::Button(2, false)),
                    WM_MBUTTONDOWN => queue(Event::Button(4, true)),
                    WM_MBUTTONUP => queue(Event::Button(4, false)),
                    WM_MOUSEWHEEL => wheel(i32::from((info.mouseData >> 16) as i16)),
                    WM_XBUTTONDOWN if (info.mouseData >> 16) & 1 != 0 => queue(Event::BackButton),
                    WM_XBUTTONUP | WM_XBUTTONDOWN => {}
                    _ => {}
                }
                // Swallowed: the cursor stays put and nothing on the PC sees it.
                return LRESULT(1);
            }
            if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
                queue(Event::Pressed);
            }
            // Not one made here: a tap on the PC's picture goes where it says, and its click
            // would land at the edge the mouse came back at.
            if msg == WM_MOUSEMOVE && !own && from_held_cursor(info.pt.x, info.pt.y) {
                // It would put the cursor back in the middle of the screen,
                // over where the mouse just came back.
                return LRESULT(1);
            }
            if msg == WM_MOUSEMOVE {
                // Leave gestures promoted from pen or touch on the PC.
                let from_pen_or_touch = info.dwExtraInfo & 0xffff_ff00 == 0xff51_5700;
                // Nor is a move another program makes (the phone's own
                // touchpad included) the user reaching for the phone.
                let made_up = info.flags & LLMHF_INJECTED != 0;
                let can_push = HELD_BUTTONS.load(Ordering::Relaxed) == 0 && !from_pen_or_touch && !made_up;
                let seen = Seen { x: info.pt.x, y: info.pt.y, ms: info.time, can_push };
                // First: the flow may take the cursor elsewhere for this move.
                let held = can_push && hold_at_the_edge(info.pt.x, info.pt.y);
                for near in near_the_edge(seen).into_iter().flatten() {
                    queue(Event::Moved(near.x, near.y, near.ms, near.can_push));
                }
                if held {
                    return LRESULT(1);
                }
            }
        }
        // SAFETY: passing the event on, as every hook must.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }))
    .unwrap_or_else(|_| {
        // SAFETY: passing the event on if the hook body panicked.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    })
}

/// Whether NectarLink made an event with this extra word, for a phone or another PC.
fn is_own(extra: usize) -> bool {
    extra == super::input::OWN_INPUT
}

/// The moves the flow has to hear of now that the mouse moved: hardly ever any.
fn near_the_edge(seen: Seen) -> [Option<Seen>; 2] {
    thread_local! {
        static NEAR: std::cell::RefCell<NearEdge> = std::cell::RefCell::default();
    }
    let from_edge = crate::pointer_out::from_nearest_edge(seen.x, seen.y);
    NEAR.with_borrow_mut(|near| near.pass(from_edge, seen))
}

/// Holds the cursor at an edge with a device where Windows 11 would ease it
/// over to another monitor ("Ease cursor movement between displays") before a
/// push has lasted long enough. The setting itself is the user's. True when
/// this move has to be swallowed: Windows moves the cursor only after the hook.
fn hold_at_the_edge(x: i32, y: i32) -> bool {
    if crate::pointer_out::from_nearest_edge(x, y) >= 0 {
        return false;
    }
    // A game that hid the cursor gets every move.
    let Some(from) = cursor().filter(|_| !cursor_is_hidden()) else { return false };
    let Some((x, y)) = crate::pointer_out::held_at(from, x, y) else { return false };
    // SAFETY: SetCursorPos has no preconditions.
    from == (x, y) || unsafe { SetCursorPos(x, y) }.is_ok()
}

/// Whether a move to (`x`, `y`), just after the mouse came back from the
/// phone, was worked out from where the cursor was held over there
/// (`pointer_flow::held_move`). The first move that wasn't ends the watch.
fn from_held_cursor(x: i32, y: i32) -> bool {
    let came_back = CAME_BACK_AT.load(Ordering::Acquire);
    if came_back == 0 {
        return false;
    }
    // SAFETY: GetTickCount has no preconditions.
    if unsafe { GetTickCount() }.wrapping_sub(came_back) > pointer_flow::RETURN_GUARD_MS {
        CAME_BACK_AT.store(0, Ordering::Release);
        return false;
    }
    let park = (PARK_X.load(Ordering::Relaxed), PARK_Y.load(Ordering::Relaxed));
    // In a low-level hook, the cursor is still where it was before this move.
    let Some(now) = cursor() else { return false };
    if pointer_flow::held_move((x, y), now, park) {
        return true;
    }
    CAME_BACK_AT.store(0, Ordering::Release);
    false
}

fn track_buttons(msg: u32, data: u32) {
    let (bit, down) = match msg {
        WM_LBUTTONDOWN => (1, true),
        WM_LBUTTONUP => (1, false),
        WM_RBUTTONDOWN => (2, true),
        WM_RBUTTONUP => (2, false),
        WM_MBUTTONDOWN => (4, true),
        WM_MBUTTONUP => (4, false),
        WM_XBUTTONDOWN | WM_XBUTTONUP => (if data >> 16 == 1 { 8 } else { 16 }, msg == WM_XBUTTONDOWN),
        _ => return,
    };
    if down {
        HELD_BUTTONS.fetch_or(bit, Ordering::Relaxed);
    } else {
        HELD_BUTTONS.fetch_and(!bit, Ordering::Relaxed);
    }
}

thread_local! {
    // A hook runs on its installing thread. Keep ownership across a return
    // to the PC until the matching release, but not across hook lifetimes.
    static REMOTE_KEYS: std::cell::RefCell<KeyOwners> = std::cell::RefCell::default();
    /// Whether the keyboard hook is still needed ([`watch_keys`]).
    static KEYS_WANTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// This thread's hook only waits for keys to come up ([`wait_for_keys_up`]):
    /// a newer one has the mouse and keyboard, if any.
    static LAST_KEYS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether a key that went down on the phone hasn't come up yet.
fn remote_keys_held() -> bool {
    REMOTE_KEYS.with_borrow(KeyOwners::any_held)
}

/// Whether Windows has the key `code` down. Never one that went down while
/// the mouse was on the phone.
fn held_on_the_pc(code: u16) -> bool {
    // SAFETY: querying a virtual key has no preconditions.
    unsafe { GetAsyncKeyState(i32::from(code)) < 0 }
}

/// The modifiers Windows has down, as `MOD_*` bits.
fn mods_on_the_pc() -> u32 {
    [vk::SHIFT, vk::CONTROL, vk::MENU, vk::LWIN, vk::RWIN]
        .into_iter()
        .filter(|&code| held_on_the_pc(code))
        .fold(0, |mods, code| mods | pointer_flow::modifier_bit(code))
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if code == HC_ACTION as i32 {
            // SAFETY: for HC_ACTION, lparam points at a KBDLLHOOKSTRUCT.
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let up = matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP);
            // What's typed here for this PC goes to it, wherever its mouse is.
            if (down || up) && !is_own(info.dwExtraInfo) && !key_for_the_pc(info, down) {
                if up && !KEYS_WANTED.get() && !remote_keys_held() {
                    // The last key let go after the mouse came back: this hook
                    // can go now, though not from inside itself.
                    // SAFETY: a message for this thread's own loop.
                    let _ = unsafe {
                        PostThreadMessageW(GetCurrentThreadId(), WM_WATCH_KEYS, WPARAM(0), LPARAM(0))
                    };
                }
                return LRESULT(1);
            }
        }
        // SAFETY: passing the event on.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }))
    .unwrap_or_else(|_| {
        // SAFETY: passing the event on if the hook body panicked.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    })
}

/// Sends a key where it belongs; whether Windows gets it.
fn key_for_the_pc(info: &KBDLLHOOKSTRUCT, down: bool) -> bool {
    let code = info.vkCode as u16;
    let_go_if_it_hangs();
    let on_phone = ON_PHONE.load(Ordering::Acquire) && !LAST_KEYS.get();
    let event = KeyEvent {
        code,
        down,
        ms: info.time,
        on_phone,
        // The low-level hook runs before Windows updates async key state.
        held_here: down && on_phone && held_on_the_pc(code),
        pc_mods: if down { mods_on_the_pc() } else { 0 },
    };
    let to = REMOTE_KEYS.with_borrow_mut(|keys| keys.key(event, &lock(&SHORTCUTS)));
    match to {
        KeyTo::Phone | KeyTo::Both => {
            let extended = info.flags.contains(LLKHF_EXTENDED);
            queue(Event::Key { code, scan: info.scanCode as u16, extended, down });
        }
        KeyTo::Shortcut(id) => {
            queue(Event::Fired);
            super::tray::shortcut_pressed(id);
        }
        KeyTo::Pc | KeyTo::Nobody => {}
    }
    matches!(to, KeyTo::Pc | KeyTo::Both)
}

/// The PC's screens together.
pub(super) fn desktop() -> Bounds {
    // SAFETY: GetSystemMetrics has no preconditions.
    let (x, y, w, h) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    Bounds { left: x, top: y, right: x + w, bottom: y + h }
}

/// The DPI of the screen at (`x`, `y`), 96 at 100 %.
fn dpi_at(x: i32, y: i32) -> u32 {
    // SAFETY: MonitorFromPoint always returns a monitor with this flag.
    dpi_of(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
}

/// The DPI of `monitor`, 96 at 100 %.
pub(super) fn dpi_of(monitor: HMONITOR) -> u32 {
    let (mut dpi_x, mut dpi_y) = (0, 0);
    // SAFETY: GetDpiForMonitor writes the two numbers, and refuses a monitor that's gone.
    let read = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    if read.is_ok() && dpi_x > 0 { dpi_x } else { 96 }
}

/// The PC's screens, each on its own.
pub(super) fn screens() -> Vec<Bounds> {
    super::displays::list()
        .into_iter()
        .map(|d| Bounds { left: d.rect.left, top: d.rect.top, right: d.rect.right, bottom: d.rect.bottom })
        .collect()
}

/// What's at the top or bottom (`side`) of `screen`, at the column `x`, that a
/// push against that edge could be for (#1450). `row` is where it's looked for:
/// the edge's own, or the first beside something of ours that covers it.
pub(super) fn at_the_edge(side: Side, screen: Bounds, x: i32, row: i32) -> AtEdge {
    if bar_hides_at(side, screen) {
        return AtEdge::HiddenBar;
    }
    // SAFETY: plain window queries, which take a window that went away
    // meanwhile; GetWindowRect writes the rectangle.
    let (window, rect) = unsafe {
        let window = GetAncestor(WindowFromPoint(POINT { x, y: row }), GA_ROOT);
        let mut rect = RECT::default();
        if window.is_invalid()
            || window == GetDesktopWindow()
            || window == GetShellWindow()
            || GetWindowRect(window, &mut rect).is_err()
        {
            return AtEdge::Nothing;
        }
        (window, rect)
    };
    // The desktop's own, with its icons, where the wallpaper has a window over it.
    if matches!(window_class(window).as_str(), "Progman" | "WorkerW") {
        return AtEdge::Nothing;
    }
    // A thin strip that catches drops or shows an edge isn't something to click.
    const LEAST_DIP: i64 = 12;
    let shown = i64::from(rect.bottom.min(screen.bottom) - rect.top.max(screen.top));
    if shown * 96 >= LEAST_DIP * i64::from(dpi_at(x, row)) { AtEdge::Window } else { AtEdge::Nothing }
}

/// Whether a taskbar hides at the top or bottom (`side`) of `screen`. Explorer
/// is asked, so not at every move against the edge.
fn bar_hides_at(side: Side, screen: Bounds) -> bool {
    const FRESH: std::time::Duration = std::time::Duration::from_secs(1);
    type Answer = (Instant, (Side, Bounds), bool);
    thread_local! {
        static ANSWER: std::cell::Cell<Option<Answer>> = const { std::cell::Cell::new(None) };
    }
    if let Some((at, of, hides)) = ANSWER.get()
        && of == (side, screen)
        && at.elapsed() < FRESH
    {
        return hides;
    }
    let mut bar = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        uEdge: if side == Side::Bottom { ABE_BOTTOM } else { ABE_TOP },
        rc: RECT { left: screen.left, top: screen.top, right: screen.right, bottom: screen.bottom },
        ..Default::default()
    };
    // SAFETY: a sized APPBARDATA; the answer is the window of a bar that hides
    // at that edge of that screen, or none.
    let hides = unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) } != 0;
    ANSWER.set(Some((Instant::now(), (side, screen), hides)));
    hides
}

/// The class of `window`; empty when it can't be read.
fn window_class(window: HWND) -> String {
    let mut class = [0; 32];
    // SAFETY: the buffer is writable.
    let read = unsafe { GetClassNameW(window, &mut class) }.max(0) as usize;
    String::from_utf16_lossy(&class[..read.min(class.len())])
}

/// The key state `ToUnicodeEx` reads, with what was held at `stroke`.
fn key_state(stroke: &Stroke) -> [u8; 256] {
    let mut state = [0u8; 256];
    let held = [(vk::SHIFT, stroke.shift), (vk::CONTROL, stroke.ctrl), (vk::MENU, stroke.alt)];
    for (key, _) in held.into_iter().filter(|&(_, on)| on) {
        state[usize::from(key)] = 0x80;
    }
    if stroke.caps {
        state[usize::from(vk::CAPITAL)] = 0x01;
    }
    state
}

/// What the last of `strokes` types on `layout`, pressed after the others.
///
/// Windows keeps the accent of a dead key with the layout, so they're all
/// replayed at once and nothing is left there, neither before (an accent typed
/// here just before the mouse went over) nor after: the next key typed on
/// this PC would get it.
fn typed_on(layout: HKL, strokes: &[Stroke]) -> Typed {
    drop_waiting_accent(layout);
    let mut typed = Typed::Nothing;
    for stroke in strokes {
        let mut buf = [0u16; 8];
        // SAFETY: a key state of 256 bytes and a buffer for the result.
        let n = unsafe {
            let state = key_state(stroke);
            ToUnicodeEx(u32::from(stroke.code), u32::from(stroke.scan), &state, &mut buf, 0, Some(layout))
        };
        typed = match usize::try_from(n) {
            Err(_) => Typed::Waits,
            Ok(0) => Typed::Nothing,
            Ok(n) => Typed::Text(String::from_utf16_lossy(&buf[..n.min(buf.len())])),
        };
    }
    if !matches!(typed, Typed::Text(_)) {
        drop_waiting_accent(layout);
    }
    typed
}

/// Takes an accent that waits off `layout`: Space after it types it, and with
/// none there Space changes nothing.
fn drop_waiting_accent(layout: HKL) {
    // Space's scan code, the same on every keyboard.
    const SPACE_SCAN: u32 = 0x39;
    for _ in 0..4 {
        let mut buf = [0u16; 8];
        // SAFETY: a key state of 256 bytes and a buffer for the result.
        let n =
            unsafe { ToUnicodeEx(u32::from(vk::SPACE), SPACE_SCAN, &[0u8; 256], &mut buf, 0, Some(layout)) };
        // Negative: the layout made another accent of the two.
        if n >= 0 {
            return;
        }
    }
}

/// Puts the cursor back where it's held while the mouse is on the phone, if
/// it isn't there: how far off it was, or `None` when it was in place.
///
/// The hook measures each move from that point. A move already on its way
/// as the cursor was first held there can still land it at the edge, and
/// another app can move it; every move after would then carry that distance
/// as well, sending the phone's pointer off to one side whichever way the
/// mouse moved. Where it can't go back (an app holds it elsewhere), moves
/// are measured from where it is.
fn hold_cursor() -> Option<(i32, i32)> {
    let park = (PARK_X.load(Ordering::Relaxed), PARK_Y.load(Ordering::Relaxed));
    let now = cursor()?;
    if now == park {
        return None;
    }
    // SAFETY: SetCursorPos has no preconditions.
    let _ = unsafe { SetCursorPos(park.0, park.1) };
    if let Some(after) = cursor()
        && after != park
    {
        PARK_X.store(after.0, Ordering::Relaxed);
        PARK_Y.store(after.1, Ordering::Relaxed);
        catch_scroll(Some(after));
    }
    Some((now.0 - park.0, now.1 - park.1))
}

/// Why the mouse should stay on this PC though it's pushed against the edge,
/// or `None` when it may go: a game or other app in full screen, or one that
/// has hidden the cursor or held it inside its window. A game pushing the
/// cursor against the edge isn't the user reaching for the phone, and once
/// over, the mouse and keyboard would have left the game.
pub(crate) fn pc_has_the_mouse() -> Option<&'static str> {
    if cursor_is_hidden() {
        return Some("the cursor is hidden");
    }
    let mut clip = RECT::default();
    // SAFETY: GetClipCursor writes the rectangle.
    if unsafe { GetClipCursor(&mut clip) }.is_ok() {
        let desk = desktop();
        if clip.left > desk.left
            || clip.top > desk.top
            || clip.right < desk.right
            || clip.bottom < desk.bottom
        {
            return Some("an app holds the cursor in its window");
        }
    }
    // SAFETY: no preconditions; it only reports.
    match unsafe { SHQueryUserNotificationState() } {
        Ok(QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE) => {
            Some("an app is in full screen")
        }
        _ => None,
    }
}

fn cursor_is_hidden() -> bool {
    let mut info = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
    // SAFETY: GetCursorInfo fills the struct whose size it's given.
    unsafe { GetCursorInfo(&mut info) }.is_ok() && info.flags.0 & CURSOR_SHOWING.0 == 0
}

/// The cursor's current position, in the calling thread's screen coordinates.
pub(super) fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    // SAFETY: GetCursorPos writes the point.
    unsafe { GetCursorPos(&mut p) }.ok().map(|_| (p.x, p.y))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use windows::Win32::{
        System::Threading::GetCurrentProcessId,
        UI::{
            Input::KeyboardAndMouse::{
                GetKeyboardLayoutList, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS,
                KEYBDINPUT, KEYEVENTF_KEYUP, KLF_NOTELLSHELL, LoadKeyboardLayoutW, MOUSEEVENTF_MOVE,
                MOUSEINPUT, SendInput, UnloadKeyboardLayout, VIRTUAL_KEY,
            },
            WindowsAndMessaging::{
                GetWindowRect, GetWindowThreadProcessId, HTCLIENT, IsWindowVisible, SendMessageW,
                WindowFromPoint,
            },
        },
    };

    use super::*;

    /// An event of the mouse as Windows hands it to the hook: whether it's kept from the PC.
    fn hooked(msg: u32, at: (i32, i32), extra: usize) -> bool {
        let info = MSLLHOOKSTRUCT {
            pt: POINT { x: at.0, y: at.1 },
            mouseData: 0,
            flags: LLMHF_INJECTED,
            time: 0,
            dwExtraInfo: extra,
        };
        // SAFETY: what Windows calls it with.
        let answer = unsafe {
            mouse_proc(HC_ACTION as i32, WPARAM(msg as usize), LPARAM(std::ptr::from_ref(&info) as isize))
        };
        answer == LRESULT(1)
    }

    /// A remote desktop's mouse is the user's; what this app does for a phone isn't.
    #[test]
    fn only_input_made_here_is_told_from_the_users() {
        const OWN: usize = crate::platform::input::OWN_INPUT;
        let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
        let (tx, rx) = mpsc::channel();
        crate::pointer_out::listen(Some(tx));
        let Some((x, y)) = cursor() else { return };
        // Just back from the phone, whose cursor was held here.
        let park = (x + 400, y + 300);
        PARK_X.store(park.0, Ordering::Relaxed);
        PARK_Y.store(park.1, Ordering::Relaxed);
        // SAFETY: no preconditions.
        CAME_BACK_AT.store(unsafe { GetTickCount() }.max(1), Ordering::Release);
        assert!(hooked(WM_MOUSEMOVE, park, 0), "worked out from the held cursor");
        assert!(!hooked(WM_MOUSEMOVE, park, OWN), "a tap on the PC's picture");
        CAME_BACK_AT.store(0, Ordering::Release);
        while rx.try_recv().is_ok() {}

        ON_PHONE.store(true, Ordering::Release);
        assert!(crate::updater::in_use(|| false), "an update waits while the mouse is over there");
        assert!(hooked(WM_LBUTTONDOWN, park, OWN) && !hooked(WM_LBUTTONUP, park, OWN));
        assert!(hooked(WM_MOUSEMOVE, (x, y), OWN));
        assert!(rx.try_recv().is_err(), "none of it goes to the phone");
        assert!(hooked(WM_LBUTTONDOWN, park, 0) && hooked(WM_LBUTTONUP, park, 0));
        assert!(matches!(rx.try_recv(), Ok(Event::Button(1, true))));
        ON_PHONE.store(false, Ordering::Release);
        assert!(!crate::updater::in_use(|| false) && crate::updater::in_use(|| true));
        crate::pointer_out::listen(None);
    }
    use crate::pointer_out::Mods;

    /// The flow waits for something that never comes: the next move gives the mouse and
    /// keyboard back, and the flow hears of it once it goes on.
    #[test]
    fn a_flow_that_hangs_leaves_nobody_without_a_mouse() {
        let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
        let (tx, rx) = mpsc::channel();
        crate::pointer_out::listen(Some(tx));
        let Some((x, y)) = cursor() else { return };
        // Put back where it is: this may be somebody's PC.
        LEFT_X.store(x, Ordering::Relaxed);
        LEFT_Y.store(y, Ordering::Relaxed);
        LET_GO.store(false, Ordering::Release);
        CAME_BACK_AT.store(0, Ordering::Release);
        ON_PHONE.store(true, Ordering::Release);
        crate::pointer_out::stuck_since(Some(HANGS / 2));
        assert!(hooked(WM_LBUTTONDOWN, (x, y), 0) && hooked(WM_LBUTTONUP, (x, y), 0));
        assert_eq!(rx.try_iter().count(), 2, "only busy: it's still over there");

        crate::pointer_out::stuck_since(Some(HANGS + Duration::from_millis(100)));
        assert!(hooked(WM_MOUSEMOVE, (x + 300, y), 0), "worked out from the held cursor");
        assert!(!has_the_mouse());
        assert!(!hooked(WM_LBUTTONDOWN, (x, y), 0) && !hooked(WM_LBUTTONUP, (x, y), 0), "the PC's again");
        assert!(rx.try_iter().any(|event| matches!(event, Event::LetGo(_))));
        // Once the flow comes round: the cursor stays where the user has it by then.
        crate::pointer_out::stuck_since(None);
        os().give_back((x + 300, y));
        assert_eq!(CAME_BACK_AT.load(Ordering::Acquire), 0);
        assert!(!LET_GO.load(Ordering::Acquire), "for this time only");
        crate::pointer_out::listen(None);
    }

    /// Moves the mouse, or presses a key no program uses (F24), as from the hand.
    fn by_hand(input: INPUT) {
        // SAFETY: one event of the size given.
        unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
        std::thread::sleep(Duration::from_millis(100));
    }

    const F24: u16 = 0x87;

    fn moved(dx: i32) -> INPUT {
        let mi = MOUSEINPUT { dx, dwFlags: MOUSEEVENTF_MOVE, ..Default::default() };
        INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
    }

    fn pressed(down: bool) -> INPUT {
        let flags = if down { KEYBD_EVENT_FLAGS::default() } else { KEYEVENTF_KEYUP };
        let ki = KEYBDINPUT { wVk: VIRTUAL_KEY(F24), dwFlags: flags, ..Default::default() };
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
    }

    /// The app is killed with the mouse on another device: this test's own program, started
    /// again, takes the mouse and keyboard as the app does, and is killed. On CI only: it's
    /// the mouse and keyboard of whoever runs it.
    #[test]
    fn a_crash_leaves_nobody_without_a_mouse_or_keyboard() {
        use std::io::{BufRead, BufReader};
        const HOLDS: &str = "NECTARLINK_TEST_HOLDS_THE_MOUSE";
        const READY: &str = "NL-HELD";
        os().start_thread();
        if std::env::var_os(HOLDS).is_some() {
            start_hooks().expect("the hooks are in");
            os().watch_keys(true);
            os().hold(screens()[0]).expect("it's held");
            std::thread::sleep(Duration::from_millis(500));
            println!("{READY}");
            // Killed long before.
            std::thread::sleep(Duration::from_secs(30));
            return;
        }
        if std::env::var_os("CI").is_none() {
            println!("not on CI: not checked");
            return;
        }
        let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
        let shown_before = !cursor_is_hidden();
        let (_, module) = module_path!().split_once("::").expect("the crate's name first");
        let mut app = std::process::Command::new(std::env::current_exe().unwrap())
            .arg(format!("{module}::a_crash_leaves_nobody_without_a_mouse_or_keyboard"))
            .args(["--exact", "--nocapture"])
            .env(HOLDS, "1")
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let said = BufReader::new(app.stdout.take().unwrap());
        let held = said.lines().map_while(Result::ok).any(|line| line.contains(READY));
        let there = cursor();
        by_hand(moved(40));
        by_hand(moved(-10));
        let stayed = cursor() == there;
        by_hand(pressed(true));
        let key_kept = !held_on_the_pc(F24);
        by_hand(pressed(false));
        app.kill().unwrap();
        app.wait().unwrap();
        assert!(held && stayed && key_kept, "it had them: {held} {stayed} {key_kept}");

        let until = Instant::now() + Duration::from_secs(3);
        while cursor() == there {
            assert!(Instant::now() < until, "the mouse is the PC's again");
            by_hand(moved(7));
        }
        by_hand(pressed(true));
        let types = held_on_the_pc(F24);
        by_hand(pressed(false));
        assert!(types, "and so is the keyboard");
        assert!(!shown_before || !cursor_is_hidden(), "and the cursor shows");
    }

    /// A layout with the Greek tone, and whether to unload it: one this PC has
    /// already, or, on CI only, a loaded one. A user's list stays as it is.
    fn greek_layout() -> Option<(HKL, bool)> {
        const GREEK: usize = 0x0408;
        let mut layouts = [HKL::default(); 64];
        // SAFETY: Windows writes at most as many handles as the slice holds.
        let count = unsafe { GetKeyboardLayoutList(Some(&mut layouts)) };
        let count = usize::try_from(count).unwrap_or(0).min(layouts.len());
        // The low word is the language, the high one the plain layout of it.
        let plain = (GREEK << 16) | GREEK;
        if let Some(&layout) = layouts[..count].iter().find(|l| l.0 as usize & 0xFFFF_FFFF == plain) {
            return Some((layout, false));
        }
        std::env::var_os("CI")?;
        // SAFETY: a valid layout name; unloaded again by the test.
        let layout =
            unsafe { LoadKeyboardLayoutW(w!("00000408"), KLF_NOTELLSHELL) }.expect("CI has the Greek layout");
        // Another one would have been put in its place.
        assert_eq!(layout.0 as usize & 0xFFFF, GREEK, "CI loads the Greek layout");
        Some((layout, true))
    }

    /// The layout composes, as for a keyboard plugged in, and keeps nothing
    /// for the next key typed on this PC (#1450).
    #[test]
    fn windows_puts_the_greek_tone_on_the_letter() {
        const TONE: (u16, u16) = (0xBA, 0x27);
        const IOTA: (u16, u16) = (0x49, 0x17);
        const SPACE: (u16, u16) = (vk::SPACE, 0x39);
        let Some((layout, unload)) = greek_layout() else {
            println!("no Greek layout here: not checked");
            return;
        };
        let mut mods = Mods::default();
        let press = |mods: &mut Mods, key: (u16, u16)| {
            mods.text(layout.0 as isize, key.0, key.1, |strokes| typed_on(layout, strokes))
        };
        let plain = [TONE, IOTA, IOTA, TONE].map(|key| press(&mut mods, key));
        mods.shift = true;
        let capital = press(&mut mods, IOTA);
        // An accent that waits goes with the modifiers, and isn't left with the layout.
        mods = Mods::default();
        let dropped = press(&mut mods, TONE);
        mods = Mods::default();
        let after = press(&mut mods, IOTA);
        let alone = [TONE, SPACE].map(|key| press(&mut mods, key));
        if unload {
            // SAFETY: the layout this test loaded.
            let _ = unsafe { UnloadKeyboardLayout(layout) };
        }
        assert_eq!(plain.each_ref().map(Option::as_deref), [None, Some("\u{3af}"), Some("\u{3b9}"), None]);
        assert_eq!(capital.as_deref(), Some("\u{38a}"));
        assert_eq!((dropped, after.as_deref()), (None, Some("\u{3b9}")));
        assert_eq!(alone[0], None);
        assert!(alone[1].as_deref().is_some_and(|accent| accent.chars().count() == 1 && accent != " "));
    }

    /// The window under (`x`, `y`) and the process it belongs to.
    fn window_at(x: i32, y: i32) -> (isize, u32) {
        // SAFETY: plain queries.
        unsafe {
            let hwnd = WindowFromPoint(POINT { x, y });
            let mut process = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut process));
            (hwnd.0 as isize, process)
        }
    }

    /// Waits up to two seconds for the window under `at` to be ours or not.
    fn wait_for_ours(at: (i32, i32), ours: bool) -> (isize, u32) {
        // SAFETY: no preconditions.
        let me = unsafe { GetCurrentProcessId() };
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            let found = window_at(at.0, at.1);
            if (found.1 == me) == ours || Instant::now() > until {
                return found;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Waits up to two seconds for `hwnd` to be hidden, also under another window.
    fn eventually_hidden(hwnd: HWND) {
        let until = Instant::now() + Duration::from_secs(2);
        // SAFETY: a plain query.
        while unsafe { IsWindowVisible(hwnd) }.as_bool() {
            assert!(Instant::now() < until, "the window goes when the mouse comes back");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Windows hands a precision touchpad's two-finger scroll to the window
    /// under the cursor rather than to the low-level hook (#1329). While the
    /// mouse is on the phone, NectarLink's window has to be around the held
    /// cursor, and what it's given has to reach the phone.
    ///
    /// Another program's window above every other one (a Windows Security
    /// prompt) can cover it, which says nothing about NectarLink: then only
    /// the window itself is checked, except on CI, where nothing should.
    #[test]
    fn touchpad_scrolling_over_the_held_cursor_goes_to_the_phone() {
        let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
        // SAFETY: this thread compares screen positions with the hook
        // thread's, which are in physical pixels.
        let _ = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let (tx, rx) = mpsc::channel();
        crate::pointer_out::listen(Some(tx));
        // The hook thread's window and message loop, without the hooks.
        let (made, ready) = mpsc::sync_channel(1);
        let pump = std::thread::spawn(move || {
            // SAFETY: as in hook_thread.
            let _ = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            let mut msg = MSG::default();
            // SAFETY: makes this thread's message queue before it's posted to.
            let _ = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE) };
            let catcher = create_catcher();
            // SAFETY: no preconditions.
            let _ = made.send((catcher.is_some(), unsafe { GetCurrentThreadId() }));
            // SAFETY: as in hook_thread.
            unsafe {
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    DispatchMessageW(&msg);
                }
            }
            if let Some(hwnd) = catcher {
                CATCHER.store(0, Ordering::Release);
                // SAFETY: the window this thread made.
                let _ = unsafe { DestroyWindow(hwnd) };
            }
        });
        let (made, thread) = ready.recv().expect("the window thread starts");
        assert!(made, "the window that catches scrolling is made");

        // The mouse goes over and the cursor is held in the middle of the
        // main screen, as `Flow` does it.
        let screen = screens()[0];
        let at = ((screen.left + screen.right) / 2, (screen.top + screen.bottom) / 2);
        WHEEL_REST.store(0, Ordering::Relaxed);
        ON_PHONE.store(true, Ordering::Release);
        catch_scroll(Some(at));
        let (under, process) = wait_for_ours(at, true);
        let catcher = CATCHER.load(Ordering::Acquire);
        let target = HWND(catcher as *mut std::ffi::c_void);
        let mut rect = RECT::default();
        // SAFETY: plain queries about a window of this process's.
        let shown = unsafe { GetWindowRect(target, &mut rect).is_ok() && IsWindowVisible(target).as_bool() };
        assert!(
            shown && (rect.left..rect.right).contains(&at.0) && (rect.top..rect.bottom).contains(&at.1),
            "NectarLink's window is around the held cursor: shown {shown}, {rect:?}, cursor {at:?}"
        );
        // SAFETY: no preconditions.
        if process == unsafe { GetCurrentProcessId() } {
            assert_eq!(under, catcher);
        } else {
            assert!(
                std::env::var_os("CI").is_none(),
                "the window under the held cursor is NectarLink's, not process {process}'s"
            );
            println!(
                "a window of process {process} covers the middle of the screen: not checked what's on top"
            );
        }

        // A touchpad's small steps, sent where Windows sends them.
        for _ in 0..3 {
            // SAFETY: a window of this process's, on a thread that pumps messages.
            unsafe { SendMessageW(target, WM_MOUSEWHEEL, Some(WPARAM(40 << 16)), Some(LPARAM(0))) };
        }
        let got = rx.recv_timeout(Duration::from_secs(2));
        assert!(matches!(got, Ok(Event::Wheel(1))), "three touchpad steps scroll the phone a notch");
        let down = (-120i16 as u16 as usize) << 16;
        // SAFETY: as above.
        unsafe { SendMessageW(target, WM_MOUSEWHEEL, Some(WPARAM(down)), Some(LPARAM(0))) };
        assert!(matches!(rx.recv_timeout(Duration::from_secs(2)), Ok(Event::Wheel(-1))));

        // The held cursor is hidden: asked about the cursor over it, the
        // window sets none and says it has (#1329).
        assert!(crate::settings::hide_cursor_on_phone(), "on by default");
        let set_cursor = ((WM_MOUSEMOVE as usize) << 16) | HTCLIENT as usize;
        // SAFETY: as above.
        let answer = unsafe {
            SendMessageW(
                target,
                WM_SETCURSOR,
                Some(WPARAM(catcher as usize)),
                Some(LPARAM(set_cursor as isize)),
            )
        };
        assert_eq!(answer, LRESULT(1), "no cursor over the window while the mouse is on the phone");

        // Back on the PC, the PC's own windows are under the cursor again.
        ON_PHONE.store(false, Ordering::Release);
        catch_scroll(None);
        let (under, _) = wait_for_ours(at, false);
        assert_ne!(under, catcher, "the window goes when the mouse comes back");
        eventually_hidden(target);

        // SAFETY: ends the window thread's loop.
        let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        pump.join().expect("the window thread ends");
        crate::pointer_out::listen(None);
    }
}
