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
//! go on for longer (`pointer_flow::AtTop`).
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

use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU8, AtomicU32, Ordering},
    mpsc,
};
use std::time::Instant;

use nectarlink_core::{DeviceId, MirrorInput, PointerEdge, PointerMove, PointerScreen};
use windows::Win32::{
    Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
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
            ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA, QUNS_BUSY, QUNS_PRESENTATION_MODE,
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

use super::edge_drop;
use crate::pointer_flow::{
    self, Accents, Answer, AtTop, Bounds, DragEvent, DragScroll, EdgeWatch, FacingEdge, Held, KeyAction,
    KeyEvent, KeyOwners, KeyTo, LagLog, Late, Lone, MacKeys, NearEdge, OnPhone, Pace, Paging, PcKey, Report,
    Seen, Shortcut, Side, Stroke, Typed, vk,
};

/// What the hooks saw, and what came back from the phone.
enum Event {
    /// The PC's mouse moved (while it's on the PC), at `ms` (hook clock).
    Moved(i32, i32, u32, bool),
    /// A mouse button went down while the mouse is on the PC.
    Pressed,
    /// A shell drop accepted at the edge that faces the phone.
    FilesDropped {
        x: i32,
        y: i32,
        paths: Vec<PathBuf>,
    },
    /// The mouse moved by this much while on the phone (the cursor stays
    /// put), at this time (ms, the hook's clock).
    Delta(i32, i32, u32),
    /// Bits: 1 left, 2 right, 4 middle.
    Button(u8, bool),
    Wheel(i8),
    /// The mouse's back button: Back on the phone.
    BackButton,
    Key {
        code: u16,
        scan: u16,
        /// Its scan code comes after an `E0`.
        extended: bool,
        down: bool,
    },
    /// The phone's answer to the handoff with this number.
    Entered(u32, Result<PointerScreen, String>),
    /// What the phone said about where its pointer is, asked during the
    /// handoff with this number.
    Where(u32, Answer),
    /// The phone stopped taking it: a send failed during the handoff with
    /// this number, or (`None`) the phone went offline.
    Lost(Option<u32>),
    /// Windows was locked.
    Locked,
    /// A shortcut was pressed over there: Win, if it's part of it, isn't on its
    /// own and doesn't open Start.
    Fired,
    /// The shortcut that takes the mouse to the phone, or back (#1411).
    Switch,
    /// The shortcut that locks the phone, while the mouse is on it (#1633).
    LockPhone,
    Stop,
}

/// The mouse is on the phone: the hooks hold the cursor and swallow input.
static ON_PHONE: AtomicBool = AtomicBool::new(false);
/// Held PC mouse buttons. A drag stays local until OLE accepts its drop.
static HELD_BUTTONS: AtomicU8 = AtomicU8::new(0);
/// Where the cursor is held while on the phone: the middle of the screen it
/// left, so Windows doesn't clip a move towards the edge to nothing.
static PARK_X: AtomicI32 = AtomicI32::new(0);
static PARK_Y: AtomicI32 = AtomicI32::new(0);
/// Where it left the PC's screen, to come back there.
static EDGE_X: AtomicI32 = AtomicI32::new(0);
static EDGE_Y: AtomicI32 = AtomicI32::new(0);
/// When the mouse last came back from the phone (`GetTickCount`), while moves
/// Windows worked out from the held cursor may still reach the hook; 0 once
/// a move from where it came back went through.
static CAME_BACK_AT: AtomicU32 = AtomicU32::new(0);
/// Wheel turned on the phone but not yet a whole notch (a touchpad's small steps).
static WHEEL_REST: AtomicI32 = AtomicI32::new(0);
static EVENTS: Mutex<Option<mpsc::Sender<Event>>> = Mutex::new(None);
/// Which phone is beside the PC, and on which side.
static TARGET: Mutex<Option<(DeviceId, Side)>> = Mutex::new(None);
/// The hook thread's ID while it runs, to stop it. Held while it starts.
static HOOKS: Mutex<Option<u32>> = Mutex::new(None);
/// The same, for what must not wait: 0 while there's none.
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
/// Which side of the PC the phone is on (for the hook): [`side_now`].
static SIDE: AtomicU8 = AtomicU8::new(0);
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

fn queue(event: Event) {
    if let Some(tx) = EVENTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = tx.send(event);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the PC's mouse is on the phone (or PC) beside it now.
pub(super) fn has_the_mouse() -> bool {
    ON_PHONE.load(Ordering::Acquire)
}

/// Whether a phone is set beside the PC (the edge-drop worker runs for it).
pub(super) fn is_configured() -> bool {
    lock(&TARGET).is_some()
}

/// The device beside the PC, connected or not.
pub fn beside() -> Option<DeviceId> {
    lock(&TARGET).map(|(device, _)| device)
}

/// The shortcuts that work while the mouse is on the phone too, where Windows
/// can't fire them. Their IDs are the tray's.
pub(super) fn set_shortcuts(shortcuts: Vec<Shortcut>) {
    *lock(&SHORTCUTS) = shortcuts;
}

/// The shortcut that takes the mouse to the device beside the PC, or back.
pub fn switch() {
    if is_configured() {
        queue(Event::Switch);
    } else {
        crate::beside_shortcuts::say_beside_is_off();
    }
}

/// Locks the phone the mouse is on and brings the mouse back. False when the
/// mouse isn't on a phone.
pub fn lock_phone_there() -> bool {
    let on_a_phone = has_the_mouse() && beside().is_some_and(|device| !is_pc(device));
    if on_a_phone {
        queue(Event::LockPhone);
    }
    on_a_phone
}

/// The phone or tablet beside the PC, while files dropped at its edge can
/// go to it: it's online and the mouse is on the PC. Not a PC beside this
/// one, which has no Share sheet, and not an offline phone, whose Share
/// sheet would open whenever the queued files reached it.
pub(super) fn phone_drop_target() -> Option<(DeviceId, Side)> {
    let target = (*lock(&TARGET))?;
    if ON_PHONE.load(Ordering::Acquire) || pc_has_the_mouse().is_some() {
        return None;
    }
    use nectarlink_core::{DeviceKind, LinkState};
    crate::core_host::try_host()?
        .hub
        .read(|s| {
            s.devices.iter().any(|d| {
                d.id == target.0
                    && matches!(d.info.kind, DeviceKind::Phone | DeviceKind::Tablet)
                    && matches!(d.link, LinkState::Online { .. })
            })
        })
        .then_some(target)
}

/// Hands files dropped at the phone's edge to the flow for `target`, which
/// sends them for the Share sheet and the mouse over at (`x`, `y`). False
/// when that phone isn't beside the PC any more.
pub(super) fn queue_file_drop(target: (DeviceId, Side), x: i32, y: i32, paths: Vec<PathBuf>) -> bool {
    if phone_drop_target() != Some(target) {
        return false;
    }
    // Hold TARGET until the event reaches its flow. configure() changes
    // TARGET and EVENTS under the same lock, in that order.
    let current = lock(&TARGET);
    *current == Some(target)
        && !ON_PHONE.load(Ordering::Acquire)
        && lock(&EVENTS).as_ref().is_some_and(|tx| tx.send(Event::FilesDropped { x, y, paths }).is_ok())
}

/// Sets which phone sits beside the PC, and on which side, or none: starts
/// or stops watching the mouse. Setting what's already set does nothing.
pub fn configure(target: Option<(DeviceId, Side)>) {
    let mut current = lock(&TARGET);
    if *current == target {
        return;
    }
    *current = target;
    let side = match target {
        Some((_, Side::Left)) => 1,
        Some((_, Side::Top)) => 2,
        Some((_, Side::Right)) | None => 0,
    };
    SIDE.store(side, Ordering::Relaxed);
    // The flow for the old phone or side ends, giving the mouse back.
    queue(Event::Stop);
    match target {
        None => {
            *lock(&EVENTS) = None;
            tracing::debug!("not watching the mouse for a phone");
        }
        Some((device, side)) => {
            let (tx, rx) = mpsc::channel();
            *lock(&EVENTS) = Some(tx.clone());
            std::thread::Builder::new()
                .name("pointer-flow".into())
                .spawn(move || Flow::new(device, side, tx).run(rx))
                .ok();
            tracing::debug!(phone = %device.short(), ?side, "a phone is beside the PC");
        }
    }
    drop(current);
    sync_hooks();
    edge_drop::pointer_target_changed();
}

/// The side [`configure`] last set.
fn side_now() -> Side {
    match SIDE.load(Ordering::Relaxed) {
        1 => Side::Left,
        2 => Side::Top,
        _ => Side::Right,
    }
}

/// Whether the phone beside the PC is there to take the mouse.
fn phone_is_there() -> bool {
    use nectarlink_core::LinkState;
    let Some((device, _)) = *lock(&TARGET) else { return false };
    crate::core_host::try_host().is_some_and(|host| {
        host.hub
            .read(|s| s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. })))
    })
}

/// Has the hooks in while the phone beside the PC is connected, and only then:
/// every move of the mouse waits for them, in games too. Blocks a moment.
fn sync_hooks() {
    let mut hooks = lock(&HOOKS);
    // Asked with the lock held, so the last change always counts.
    match (phone_is_there(), *hooks) {
        (true, None) => {
            *hooks = start_hooks();
            tracing::debug!(hooks = hooks.is_some(), "watching the mouse for the phone beside the PC");
        }
        (false, Some(thread)) => {
            *hooks = None;
            // SAFETY: posting WM_QUIT to the hook thread's own queue ends its loop.
            let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
            tracing::debug!("not watching the mouse any more");
        }
        _ => {}
    }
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
fn start_hooks() -> Option<u32> {
    let (ready, started) = mpsc::sync_channel(1);
    std::thread::Builder::new().name("pointer-hooks".into()).spawn(move || hook_thread(ready)).ok()?;
    started.recv_timeout(std::time::Duration::from_secs(5)).ok().flatten()
}

/// Windows was locked: the mouse comes back, or what's typed first after
/// unlocking would go to the phone.
pub fn session_locked() {
    queue(Event::Locked);
}

/// Core events: the phone going away gives the mouse back and resets whether
/// it can report its pointer position.
pub fn on_event(event: &nectarlink_core::NodeEvent) {
    use nectarlink_core::{LinkState, NodeEvent};
    let (device, online) = match event {
        NodeEvent::LinkChanged { device, link } => (device, matches!(link, LinkState::Online { .. })),
        NodeEvent::DeviceRemoved(device) => (device, false),
        _ => return,
    };
    if !lock(&TARGET).is_some_and(|(d, _)| d == *device) {
        return;
    }
    if !online {
        queue(Event::Lost(None));
    }
    // Not on the thread every event waits for. It finds out itself whether
    // there's anything to do.
    nectarlink_core::threads::spawn("pointer-hooks-sync", sync_hooks);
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
            if ON_PHONE.load(Ordering::Acquire) {
                match msg {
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
            if msg == WM_MOUSEMOVE && from_held_cursor(info.pt.x, info.pt.y) {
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
                for near in near_the_edge(seen).into_iter().flatten() {
                    queue(Event::Moved(near.x, near.y, near.ms, near.can_push));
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

/// The moves the flow has to hear of now that the mouse moved: hardly ever any.
fn near_the_edge(seen: Seen) -> [Option<Seen>; 2] {
    thread_local! {
        static NEAR: std::cell::RefCell<NearEdge> = std::cell::RefCell::default();
    }
    let from_edge = match side_now() {
        // SAFETY: GetSystemMetrics has no preconditions.
        Side::Left => seen.x - unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) },
        Side::Right => {
            // SAFETY: as above.
            let (left, width) =
                unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN)) };
            left + width - 1 - seen.x
        }
        Side::Top => from_top(seen),
    };
    NEAR.with_borrow_mut(|near| near.pass(from_edge, seen))
}

/// How far a move is from the top edge facing the phone, in the hook. Each
/// screen has its own, so they're looked up now and then, not at every move.
fn from_top(seen: Seen) -> i32 {
    /// How long the screens are taken to stay as they are, in ms.
    const FRESH_MS: u32 = 1_000;
    thread_local! {
        /// When they were looked up (the hook's clock), and what they were.
        static SCREENS: std::cell::RefCell<Option<(u32, Vec<Bounds>)>> = const { std::cell::RefCell::new(None) };
    }
    SCREENS.with_borrow_mut(|known| {
        if known.as_ref().is_none_or(|(at, _)| seen.ms.wrapping_sub(*at) > FRESH_MS) {
            *known = Some((seen.ms, screens()));
        }
        let screens = known.as_ref().map_or(&[][..], |(_, screens)| screens);
        match pointer_flow::screen_of(screens, seen.x, seen.y) {
            Some(screen) if pointer_flow::faces_up(screens, screen) => seen.y - screen.top,
            _ => i32::MAX,
        }
    })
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
            if (down || up) && !key_for_the_pc(info, down) {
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

/// The screen at (`x`, `y`).
pub(super) fn screen_at(x: i32, y: i32) -> Bounds {
    // SAFETY: MonitorFromPoint always returns a monitor with this flag;
    // GetMonitorInfoW fills a struct sized for it.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info =
            MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let r = info.rcMonitor;
            Bounds { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
        } else {
            desktop()
        }
    }
}

/// The DPI of the screen at (`x`, `y`), 96 at 100 %.
fn dpi_at(x: i32, y: i32) -> u32 {
    let (mut dpi_x, mut dpi_y) = (0, 0);
    // SAFETY: MonitorFromPoint always returns a monitor with this flag;
    // GetDpiForMonitor writes the two numbers.
    let read = unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)
    };
    if read.is_ok() && dpi_x > 0 { dpi_x } else { 96 }
}

/// The PC's screens, each on its own.
pub(super) fn screens() -> Vec<Bounds> {
    super::displays::list()
        .into_iter()
        .map(|d| Bounds { left: d.rect.left, top: d.rect.top, right: d.rect.right, bottom: d.rect.bottom })
        .collect()
}

/// Where a move to (`x`, `y`), which may be past an edge, leaves the cursor,
/// and the screen it's on then.
fn on_screen(side: Side, screens: &[Bounds], x: i32, y: i32) -> ((i32, i32), Bounds) {
    let within = |b: Bounds| (x.clamp(b.left, b.right - 1), y.clamp(b.top, b.bottom - 1));
    match pointer_flow::screen_of(screens, x, y).filter(|_| side.is_level()) {
        Some(screen) => (within(screen), screen),
        None => {
            let at = within(desktop());
            (at, screen_at(at.0, at.1))
        }
    }
}

/// The edge facing `device` on `side`, for the mouse at (`x`, `y`), which may
/// be past it.
fn facing_edge(device: &DeviceId, side: Side, x: i32, y: i32) -> FacingEdge {
    let screens = if side.is_level() { screens() } else { Vec::new() };
    let ((cx, cy), screen) = on_screen(side, &screens, x, y);
    let at_top = match side {
        Side::Left | Side::Right => AtTop::Nothing,
        Side::Top if !pointer_flow::faces_up(&screens, screen) => AtTop::Screen,
        // Only asked at the edge itself.
        Side::Top if y > screen.top => AtTop::Nothing,
        Side::Top => at_the_top(screen, cx, screen.top),
    };
    FacingEdge {
        desk: desktop(),
        screen,
        dpi: dpi_at(cx, cy),
        zone: crate::settings::beside_edge_zone(device),
        dwell_ms: crate::settings::beside_dwell_ms(device),
        at_top,
    }
}

/// What's at the top of `screen`, at the column `x`, that a push against that
/// edge could be for (#1450). `row` is where it's looked for: the first one, or
/// the first under something of ours that covers the edge.
pub(super) fn at_the_top(screen: Bounds, x: i32, row: i32) -> AtTop {
    if bar_hides_at_the_top(screen) {
        return AtTop::HiddenBar;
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
            return AtTop::Nothing;
        }
        (window, rect)
    };
    // The desktop's own, with its icons, where the wallpaper has a window over it.
    if matches!(window_class(window).as_str(), "Progman" | "WorkerW") {
        return AtTop::Nothing;
    }
    // A thin strip that catches drops or shows an edge isn't something to click.
    const LEAST_DIP: i64 = 12;
    let shown = i64::from(rect.bottom - rect.top.max(screen.top));
    if shown * 96 >= LEAST_DIP * i64::from(dpi_at(x, screen.top)) { AtTop::Window } else { AtTop::Nothing }
}

/// Whether a taskbar hides at the top of `screen`. Explorer is asked, so not
/// at every move against the edge.
fn bar_hides_at_the_top(screen: Bounds) -> bool {
    const FRESH: std::time::Duration = std::time::Duration::from_secs(1);
    thread_local! {
        static ANSWER: std::cell::Cell<Option<(Instant, Bounds, bool)>> = const { std::cell::Cell::new(None) };
    }
    if let Some((at, of, hides)) = ANSWER.get()
        && of == screen
        && at.elapsed() < FRESH
    {
        return hides;
    }
    let mut bar = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        uEdge: ABE_TOP,
        rc: RECT { left: screen.left, top: screen.top, right: screen.right, bottom: screen.bottom },
        ..Default::default()
    };
    // SAFETY: a sized APPBARDATA; the answer is the window of a bar that hides
    // at that edge of that screen, or none.
    let hides = unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) } != 0;
    ANSWER.set(Some((Instant::now(), screen, hides)));
    hides
}

/// The class of `window`; empty when it can't be read.
fn window_class(window: HWND) -> String {
    let mut class = [0; 32];
    // SAFETY: the buffer is writable.
    let read = unsafe { GetClassNameW(window, &mut class) }.max(0) as usize;
    String::from_utf16_lossy(&class[..read.min(class.len())])
}

/// What goes to the phone (or the other PC), in order.
enum Out {
    Move(PointerMove),
    Input(MirrorInput),
    /// A key or text for another PC (D432).
    Remote(nectarlink_core::RemoteInput),
    /// Asks where the pointer is now: [`Event::Where`] has the answer.
    Where,
    Leave,
}

/// Moves of the mouse got here late: Windows, or this app, was held up.
fn moves_waited(late: Late) {
    tracing::info!(worst_ms = late.worst_ms, times = late.times, "the PC's mouse moves waited on this PC");
}

/// Times the way to the other PC and back while the mouse moves there
/// (#1450): the question goes behind the moves and is answered in turn, so it
/// waits for whatever holds them up, on the network or over there.
#[derive(Default)]
struct WayThere {
    asked: Option<Instant>,
    waiting: Arc<AtomicBool>,
    log: Arc<Mutex<LagLog>>,
}

impl WayThere {
    /// How often it asks, while the mouse moves.
    const EVERY: std::time::Duration = std::time::Duration::from_millis(500);

    /// A move went out to `device`.
    fn moved(&mut self, node: &nectarlink_core::Node, device: DeviceId) {
        let now = Instant::now();
        if self.asked.is_some_and(|at| now.saturating_duration_since(at) < Self::EVERY)
            || self.waiting.swap(true, Ordering::AcqRel)
        {
            return;
        }
        self.asked = Some(now);
        let (node, waiting, log) = (node.clone(), self.waiting.clone(), self.log.clone());
        crate::core_host::spawn(async move {
            let answer = node.remote_check(device).await;
            waiting.store(false, Ordering::Release);
            // A connection that's gone has a line of its own.
            if matches!(answer, Ok(()) | Err(nectarlink_core::Error::Timeout)) {
                let late = lock(&log).note(pointer_flow::ms_since(now), Instant::now());
                if let Some(late) = late {
                    Self::say(late);
                }
            }
        });
    }

    fn finish(&self) {
        let late = lock(&self.log).finish();
        if let Some(late) = late {
            Self::say(late);
        }
    }

    fn say(late: Late) {
        tracing::info!(
            worst_ms = late.worst_ms,
            times = late.times,
            "the PC with the mouse on it answered late"
        );
    }
}

/// Sends to the phone in the order things happened, the moves merged to at most
/// 250 a second ([`Pace`]). A failed send gives the mouse back, if it's still
/// the `handoff` this sender is for.
fn sender(device: DeviceId, handoff: u32) -> tokio::sync::mpsc::UnboundedSender<Out> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Out>();
    crate::core_host::spawn(async move {
        let Some(node) = crate::core_host::node() else { return queue(Event::Lost(Some(handoff))) };
        let mut held: Option<Out> = None;
        let mut pace = Pace::default();
        let mut wait: Option<tokio::task::JoinHandle<()>> = None;
        let mut way_there = is_pc(device).then(WayThere::default);
        loop {
            if wait.is_none()
                && let Some(until) = pace.waits_until()
            {
                // Tokio's timers end up to 16 ms late on Windows, a thread's sleep doesn't.
                wait = Some(tokio::task::spawn_blocking(move || {
                    std::thread::sleep(until.saturating_duration_since(Instant::now()));
                }));
            }
            let next = if let Some(out) = held.take() {
                Some(out)
            } else {
                let waited = async {
                    match wait.as_mut() {
                        Some(wait) => drop(wait.await),
                        None => std::future::pending().await,
                    }
                };
                tokio::select! {
                    biased;
                    out = rx.recv() => match out {
                        Some(out) => Some(out),
                        None => return,
                    },
                    () = waited => {
                        wait = None;
                        None
                    }
                }
            };
            let now = Instant::now();
            let (moves, then) = match next {
                Some(Out::Move(moved)) => (pace.push(moved, now), None),
                Some(other) => (Vec::from_iter(pace.flush(now)), Some(other)),
                None => (Vec::from_iter(pace.take_due(now)), None),
            };
            let mut result = Ok(());
            for moved in moves {
                result = node.pointer_move(device, moved).await;
                if result.is_err() {
                    break;
                }
                if let Some(way_there) = way_there.as_mut() {
                    way_there.moved(&node, device);
                }
            }
            if result.is_ok()
                && let Some(then) = then
            {
                result = match then {
                    // Taken by the pace above.
                    Out::Move(_) => Ok(()),
                    Out::Input(mut input) => {
                        if matches!(
                            input,
                            MirrorInput::Touch { action: nectarlink_core::TouchAction::Move, pointer: 0, .. }
                        ) {
                            loop {
                                match rx.try_recv() {
                                    Ok(Out::Input(
                                        next_touch @ MirrorInput::Touch {
                                            action: nectarlink_core::TouchAction::Move,
                                            pointer: 0,
                                            ..
                                        },
                                    )) => {
                                        input = next_touch;
                                    }
                                    Ok(other) => {
                                        held = Some(other);
                                        break;
                                    }
                                    Err(_) => break,
                                }
                            }
                        }
                        node.mirror_input(device, nectarlink_core::MIRROR_SCREEN, input).await
                    }
                    Out::Remote(input) => node.remote_input(device, input).await,
                    Out::Where => {
                        // Asked here, behind the moves it's about, and awaited
                        // elsewhere: the moves go on meanwhile.
                        let node = node.clone();
                        crate::core_host::spawn(async move {
                            let answer = match node.pointer_where(device).await {
                                Ok(at) => Answer::At(at),
                                // "The phone's pointer isn't showing": Android
                                // 13 and older can't say where it is.
                                Err(nectarlink_core::Error::NotFound) => Answer::CantSay,
                                Err(e) => {
                                    tracing::info!(error = %e, "the phone didn't say where its pointer is");
                                    Answer::Failed
                                }
                            };
                            queue(Event::Where(handoff, answer));
                        });
                        Ok(())
                    }
                    Out::Leave => {
                        let _ = node.pointer_leave(device).await;
                        if let Some(way_there) = &way_there {
                            way_there.finish();
                        }
                        return;
                    }
                };
            }
            if let Err(e) = result {
                tracing::info!(error = %e, "the phone stopped taking the PC's mouse");
                return queue(Event::Lost(Some(handoff)));
            }
        }
    });
    tx
}

fn send_drag_events(out: &tokio::sync::mpsc::UnboundedSender<Out>, buttons: u8, events: Vec<DragEvent>) {
    for ev in events {
        match ev {
            DragEvent::Touch(input) => {
                let _ = out.send(Out::Input(input));
            }
            DragEvent::SyncMove(dx, dy) => {
                let _ = out.send(Out::Move(PointerMove { dx, dy, buttons, wheel: 0 }));
            }
            DragEvent::Click => {
                let _ = out.send(Out::Move(PointerMove { dx: 0, dy: 0, buttons: buttons | 1, wheel: 0 }));
                let _ = out.send(Out::Move(PointerMove { dx: 0, dy: 0, buttons, wheel: 0 }));
            }
        }
    }
}

/// Modifier keys held, as the hooks saw them (they're swallowed, so Windows'
/// own key state doesn't change while the mouse is on the phone).
#[derive(Default)]
struct Mods {
    shift: bool,
    ctrl: bool,
    alt: bool,
    caps: bool,
    win: bool,
    /// Win went down and nothing else since: on its own, it opens Start.
    win_alone: bool,
    /// The right Alt, AltGr where the language here has one. `alt` is set too,
    /// and there `ctrl`, which Windows then makes up.
    altgr: bool,
    /// Ctrl is down on the keyboard, and the one Windows makes up for AltGr is.
    own_ctrl: bool,
    altgr_ctrl: bool,
    /// Caps Lock is down: it repeats, and turns over only once.
    caps_down: bool,
    /// Accents that wait for their letter. Dropped with these as the mouse goes over anew.
    accents: Accents,
}

impl Mods {
    fn key(&mut self, code: u16, down: bool) {
        match code {
            vk::SHIFT | vk::LSHIFT | vk::RSHIFT => self.shift = down,
            vk::CONTROL | vk::LCONTROL | vk::RCONTROL => self.ctrl = down,
            vk::MENU | vk::LMENU | vk::RMENU => {
                self.alt = down;
                if code == vk::RMENU {
                    self.altgr = down;
                    self.altgr_ctrl &= down;
                }
            }
            vk::CAPITAL => {
                if down && !self.caps_down {
                    self.caps = !self.caps;
                }
                self.caps_down = down;
            }
            vk::LWIN | vk::RWIN => {
                self.win = down;
                if down {
                    self.win_alone = true;
                }
            }
            _ if down => self.win_alone = false,
            _ => {}
        }
    }

    /// Which Ctrl it was, by its scan code.
    fn which_ctrl(&mut self, code: u16, scan: u16, down: bool) {
        if pointer_flow::is_altgr_ctrl(code, scan) {
            self.altgr_ctrl = down;
        } else if matches!(code, vk::CONTROL | vk::LCONTROL | vk::RCONTROL) {
            self.own_ctrl = down;
        }
    }

    /// With the modifiers `mods` (`MOD_*` bits) held since before the mouse
    /// went over. Their releases come too (`KeyTo::Both`).
    fn already_held(mods: u32, caps: bool) -> Self {
        let ctrl = mods & pointer_flow::MOD_CONTROL != 0;
        let altgr = mods & pointer_flow::MOD_ALT != 0 && held_on_the_pc(vk::RMENU);
        Mods {
            shift: mods & pointer_flow::MOD_SHIFT != 0,
            ctrl,
            alt: mods & pointer_flow::MOD_ALT != 0,
            win: mods & pointer_flow::MOD_WIN != 0,
            caps,
            win_alone: false,
            altgr,
            own_ctrl: ctrl && !altgr,
            altgr_ctrl: ctrl && altgr,
            caps_down: false,
            accents: Accents::default(),
        }
    }

    fn held(&self) -> Held {
        Held { ctrl: self.ctrl, alt: self.alt, shift: self.shift, win: self.win }
    }

    /// What's held on the keyboard itself, without the Ctrl that Windows makes
    /// up for AltGr.
    fn held_by_hand(&self) -> Held {
        Held { ctrl: self.own_ctrl, ..self.held() }
    }

    /// What's held besides the right Alt, for a key that goes by its position:
    /// with that one held, Ctrl and Alt come from it.
    fn held_with_altgr(&self) -> Held {
        let own = !self.altgr;
        Held { ctrl: self.ctrl && own, alt: self.alt && own, shift: self.shift, win: self.win }
    }

    /// What the key types on the PC's keyboard layout, with these held: with
    /// the accent typed before it, or nothing yet when it's one (#1450).
    fn text(&mut self, code: u16, scan: u16) -> Option<String> {
        // The window being typed into has it: this thread keeps the one it started with.
        self.text_on(super::input::foreground_layout(), code, scan)
    }

    fn text_on(&mut self, layout: HKL, code: u16, scan: u16) -> Option<String> {
        let stroke =
            Stroke { code, scan, shift: self.shift, ctrl: self.ctrl, alt: self.alt, caps: self.caps };
        self.accents.key(layout.0 as isize, stroke, |strokes| typed_on(layout, strokes))
    }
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

enum State {
    Watching(EdgeWatch),
    /// Asked the phone to show its pointer; the reply's on its way.
    Entering {
        /// Where it left the PC: on the edge, on `screen`, `along` (0 to 1) of
        /// the way along that.
        at: (i32, i32),
        screen: Bounds,
        along: f32,
        /// When it was asked.
        since: Instant,
        /// How long the mouse had pushed against the edge, when that's what
        /// asked: leaving the edge calls it off. `None` for a shortcut or a
        /// file dropped there.
        pushed_ms: Option<u32>,
    },
    OnPhone {
        track: OnPhone,
        out: tokio::sync::mpsc::UnboundedSender<Out>,
        buttons: u8,
        drag: DragScroll,
        asked_where: bool,
        /// How often the held cursor was found moved during this handoff: each
        /// time a move is lost (logged the first time, and as the mouse goes back).
        held_again: u32,
        entry_edge: Option<(i32, i32)>,
        /// When each page of Page Up and Page Down goes.
        paging: Paging,
    },
}

struct Flow {
    device: DeviceId,
    side: Side,
    state: State,
    mods: Mods,
    events: mpsc::Sender<Event>,
    /// Another PC, not a phone (D432). Asked each time the mouse goes over:
    /// at startup the paired devices aren't loaded yet (#1450).
    to_pc: bool,
    /// That PC is a Mac, whose keys are the user's choice (Discussion #432).
    to_mac: bool,
    /// That PC takes keys by where they are on the keyboard (#1450). Asked
    /// each time too: it may have been updated.
    by_position: bool,
    /// Modifiers pressed on their own there.
    lone: Lone,
    /// Counts the times the mouse went over, so an answer or a failed send
    /// from an earlier time doesn't act on this one.
    handoff: u32,
    /// The phone said it can't report where its pointer is during this
    /// connection: skip `pointer.where` on later handoffs until the phone
    /// disconnects (or the configured target changes) (#1455).
    cant_say_where: bool,
    /// Where the cursor was when the shortcut took the mouse over (#1411):
    /// the shortcuts bring it back there. `None` when it went over the edge.
    came_from: Option<(i32, i32)>,
    /// How long the mouse's moves wait here before they go on (#1450).
    waited: LagLog,
}

/// Gives the PC its mouse and keyboard back if the flow's thread panics:
/// with `ON_PHONE` left set, the hooks would swallow them until NectarLink quit.
struct GiveBackOnPanic;

impl Drop for GiveBackOnPanic {
    fn drop(&mut self) {
        if std::thread::panicking() && ON_PHONE.swap(false, Ordering::AcqRel) {
            catch_scroll(None);
            watch_keys(false);
            crate::input_share::leave_remote();
        }
    }
}

/// Whether `device` types a key by where it is on the keyboard.
fn takes_positions(device: DeviceId) -> bool {
    crate::core_host::node().is_some_and(|node| node.peer_offers(device, nectarlink_core::INPUT_POSITIONS))
}

/// Whether `device` is a PC (a desktop or laptop) rather than a phone.
fn is_pc(device: DeviceId) -> bool {
    use nectarlink_core::DeviceKind;
    crate::core_host::host().hub.read(|s| {
        s.devices
            .iter()
            .find(|d| d.id == device)
            .is_some_and(|d| matches!(d.info.kind, DeviceKind::Desktop | DeviceKind::Laptop))
    })
}

/// Whether `device` is a Mac.
fn is_mac(device: DeviceId) -> bool {
    crate::core_host::host()
        .hub
        .read(|s| s.devices.iter().find(|d| d.id == device).is_some_and(|d| d.info.os == "macos"))
}

impl Flow {
    fn new(device: DeviceId, side: Side, events: mpsc::Sender<Event>) -> Self {
        Flow {
            device,
            side,
            state: State::Watching(EdgeWatch::new(side)),
            mods: Mods::default(),
            events,
            to_pc: false,
            to_mac: false,
            by_position: false,
            lone: Lone::default(),
            handoff: 0,
            cant_say_where: false,
            came_from: None,
            waited: LagLog::default(),
        }
    }

    fn track_for_handoff(&self, screen: PointerScreen, edge: PointerEdge, fraction: f32) -> OnPhone {
        let track = OnPhone::new(screen, edge, fraction);
        if self.cant_say_where { track.with_count_only() } else { track }
    }

    fn run(mut self, rx: mpsc::Receiver<Event>) {
        let _give_back = GiveBackOnPanic;
        // SAFETY: this thread uses screen coordinates from the low-level
        // hooks and the drop target, both in physical pixels.
        let _ = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        while let Some(event) = self.next_event(&rx) {
            if matches!(event, Event::Stop) {
                break;
            }
            self.handle(event);
        }
        self.come_back(None, "stopped");
        // An answer that's in already; one that comes later finds nobody
        // listening, and `go_over` takes care of it.
        for event in rx.try_iter() {
            if matches!(event, Event::Entered(..)) {
                self.handle(event);
            }
        }
    }

    /// The next event; `None` when nobody can send one any more. Pages that
    /// wait go to the phone in the meantime.
    fn next_event(&mut self, rx: &mpsc::Receiver<Event>) -> Option<Event> {
        loop {
            let due = match &self.state {
                State::OnPhone { paging, .. } => paging.due(),
                _ => None,
            };
            let Some(due) = due else { return rx.recv().ok() };
            // Before the events: a mouse that moves on and on doesn't hold a page up.
            let wait = due.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                self.next_page(Instant::now());
                continue;
            }
            match rx.recv_timeout(wait) {
                Ok(event) => return Some(event),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    fn handle(&mut self, event: Event) {
        match (&mut self.state, event) {
            (State::Watching(watch), Event::Moved(x, y, ms, can_push)) => {
                if !can_push {
                    watch.clear_push();
                    // Clears a release the hooks missed, for the next move.
                    if buttons_held() {
                        watch.pressed();
                    }
                    return;
                }
                if watch.moved(x, y, ms, &facing_edge(&self.device, self.side, x, y)) {
                    if let Some(why) = pc_has_the_mouse().or_else(|| looks_at_this_pc(self.device)) {
                        tracing::debug!(why, "the mouse stays: an app here has it");
                        watch.disarm();
                        return;
                    }
                    tracing::debug!(x, y, "the mouse pushed against the edge facing the phone");
                    let pushed_ms = watch.pushed_ms();
                    if !buttons_held() {
                        self.go_over(x, y, None, Some(pushed_ms));
                    }
                }
            }
            (State::Watching(watch), Event::Pressed) => watch.pressed(),
            // The phone takes a moment to show its pointer. The mouse that has
            // moved on by then stays here (#1411), whoever moved it.
            (State::Entering { pushed_ms: Some(_), .. }, Event::Moved(x, y, ..)) => {
                if facing_edge(&self.device, self.side, x, y).left_by(self.side, x, y) {
                    self.call_off("it left the edge");
                }
            }
            (State::Entering { pushed_ms: Some(_), .. }, Event::Pressed) => {
                self.call_off("a button went down")
            }
            (state, Event::FilesDropped { x, y, paths }) => {
                let watching = matches!(state, State::Watching(_));
                if watching {
                    self.go_over(x, y, None, None);
                }
                crate::transfers::send_share(self.device, paths);
            }
            (
                State::Entering { at, screen: monitor, along, since, pushed_ms },
                Event::Entered(handoff, Ok(screen)),
            ) if handoff == self.handoff => {
                // A new local gesture can begin while the phone answers.
                // An app here keeps the mouse from the edge, not from the shortcut.
                if buttons_held() || (self.came_from.is_none() && pc_has_the_mouse().is_some()) {
                    let _ = sender(self.device, self.handoff).send(Out::Leave);
                    self.come_back(None, "a local drag began");
                    return;
                }
                let ((x, py), fraction, monitor) = (*at, *along, *monitor);
                let (pushed_ms, answered_ms) = (*pushed_ms, pointer_flow::ms_since(*since));
                EDGE_X.store(x, Ordering::Relaxed);
                EDGE_Y.store(py, Ordering::Relaxed);
                let (cx, cy) = ((monitor.left + monitor.right) / 2, (monitor.top + monitor.bottom) / 2);
                PARK_X.store(cx, Ordering::Relaxed);
                PARK_Y.store(cy, Ordering::Relaxed);
                // SAFETY: SetCursorPos has no preconditions.
                let _ = unsafe { SetCursorPos(cx, cy) };
                // SAFETY: GetKeyState has no preconditions.
                let caps = unsafe { GetKeyState(vk::CAPITAL as i32) } & 1 != 0;
                let edge: PointerEdge = self.side.phone_edge();
                let out = sender(self.device, self.handoff);
                let track = self.track_for_handoff(screen, edge, fraction);
                self.state = State::OnPhone {
                    track,
                    out,
                    buttons: 0,
                    drag: DragScroll::default(),
                    asked_where: false,
                    held_again: 0,
                    // Moves on their way were measured from where the cursor was.
                    entry_edge: Some(self.came_from.map_or((x - cx, py - cy), |(x, y)| (x - cx, y - cy))),
                    paging: Paging::default(),
                };
                ON_PHONE.store(true, Ordering::Release);
                // Asked once the hook sends releases here too, so none is missed.
                self.mods = Mods::already_held(mods_on_the_pc(), caps);
                self.lone = Lone::default();
                self.by_position = self.to_pc && takes_positions(self.device);
                // A touchpad's scrolling goes to the window under the cursor.
                catch_scroll(Some((cx, cy)));
                crate::input_share::enter_remote(self.device);
                tracing::info!(
                    handoff = self.handoff,
                    width = screen.width,
                    height = screen.height,
                    scale = screen.scale,
                    pushed_ms,
                    answered_ms,
                    "the PC's mouse is on the phone"
                );
            }
            (State::Entering { .. }, Event::Entered(handoff, Err(reason))) if handoff == self.handoff => {
                tracing::info!(reason, "the phone can't take the PC's mouse");
                watch_keys(false);
                let mut watch = EdgeWatch::new(self.side);
                // Not again on every push: once back from the edge.
                watch.disarm();
                self.state = State::Watching(watch);
            }
            (
                State::OnPhone { track, out, buttons, drag, asked_where, held_again, entry_edge, .. },
                Event::Delta(dx, dy, ms),
            ) => {
                // SAFETY: GetTickCount has no preconditions.
                let waited = unsafe { GetTickCount() }.wrapping_sub(ms);
                // A time ahead of now (another program's own) wraps around.
                let waited = if waited > u32::MAX / 2 { 0 } else { waited };
                if let Some(late) = self.waited.note(waited, Instant::now()) {
                    moves_waited(late);
                }
                // Moves are measured from where the cursor is held: one that
                // isn't there any more would add its distance to every move.
                if let Some((off_x, off_y)) = hold_cursor() {
                    *held_again = held_again.saturating_add(1);
                    if *held_again == 1 {
                        tracing::info!(off_x, off_y, "the held cursor had moved; held again");
                    }
                    return;
                }
                if pointer_flow::queued_edge_move(entry_edge, (dx, dy)) || (dx == 0 && dy == 0) {
                    return;
                }
                let step = track.moved(dx, dy, ms);
                if drag.is_active() {
                    if step.dx != 0 || step.dy != 0 {
                        let events = drag.moved(step.dx, step.dy, track.position(), track);
                        send_drag_events(out, *buttons, events);
                    }
                } else if step.dx != 0 || step.dy != 0 {
                    let _ = out.send(Out::Move(PointerMove {
                        dx: step.dx,
                        dy: step.dy,
                        buttons: *buttons,
                        wheel: 0,
                    }));
                }
                // At the edge facing the PC and pushing on: if the phone
                // already said it can't report its pointer position, come back
                // straight away; otherwise ask once at a time (#1455).
                if step.pushing_out && *buttons == 0 && !drag.is_active() {
                    if track.count_only() {
                        let fraction = track.along_fraction();
                        self.come_back(Some(fraction), "at the edge");
                    } else if !*asked_where {
                        *asked_where = true;
                        let _ = out.send(Out::Where);
                    }
                }
            }
            (State::OnPhone { track, asked_where, .. }, Event::Where(handoff, answer))
                if handoff == self.handoff =>
            {
                *asked_where = false;
                if answer == Answer::CantSay {
                    self.cant_say_where = true;
                    if !track.count_only() {
                        tracing::info!(
                            "the phone can't say where its pointer is; the PC follows its own count, allowing for Android speeding it up"
                        );
                    }
                }
                match track.answered(answer) {
                    Report::AtExit => {
                        let fraction = track.along_fraction();
                        self.come_back(Some(fraction), "at the edge");
                    }
                    Report::Stuck => {
                        tracing::info!("the phone's pointer isn't moving; the mouse comes back");
                        let fraction = track.along_fraction();
                        self.come_back(Some(fraction), "pointer stuck");
                    }
                    Report::NoAnswer => {
                        let fraction = track.along_fraction();
                        self.come_back(Some(fraction), "no answer");
                    }
                    Report::Elsewhere => {}
                }
            }
            (State::OnPhone { track, out, buttons, drag, paging, .. }, Event::Button(bit, down)) => {
                if down {
                    paging.stop();
                    self.lone.spoil();
                }
                if bit == 1 && !self.to_pc {
                    if down && *buttons == 0 && crate::settings::beside_drag_to_scroll(&self.device) {
                        drag.left_down(track.position());
                        return;
                    }
                    if !down && drag.is_active() {
                        let events = drag.left_up(track);
                        send_drag_events(out, *buttons, events);
                        return;
                    }
                }
                *buttons = if down { *buttons | bit } else { *buttons & !bit };
                let _ = out.send(Out::Move(PointerMove { dx: 0, dy: 0, buttons: *buttons, wheel: 0 }));
            }
            (State::OnPhone { out, buttons, paging, .. }, Event::Wheel(notches)) => {
                paging.stop();
                self.lone.spoil();
                let _ = out.send(Out::Move(PointerMove { dx: 0, dy: 0, buttons: *buttons, wheel: notches }));
            }
            (State::OnPhone { out, .. }, Event::BackButton) => {
                let back = if self.to_pc {
                    // Back in a browser or Explorer.
                    Out::Remote(nectarlink_core::RemoteInput::Key {
                        key: nectarlink_core::remote_keys::LEFT.into(),
                        mods: vec![nectarlink_core::KeyMod::Alt],
                    })
                } else {
                    Out::Input(MirrorInput::Key { key: nectarlink_core::mirror_keys::BACK.into() })
                };
                let _ = out.send(back);
            }
            (State::OnPhone { .. }, Event::Key { code, scan, extended, down }) => {
                self.key(code, scan, extended, down)
            }
            (_, Event::Fired) => {
                self.mods.win_alone = false;
                self.lone.spoil();
                self.mods.accents.forget();
            }
            (State::Watching(_), Event::Switch) => self.go_over_from_here(),
            (State::OnPhone { .. }, Event::Switch) => self.come_back_from_shortcut("shortcut"),
            // Pressed again before the phone answered: it stays.
            (State::Entering { .. }, Event::Switch) => self.come_back(None, "shortcut"),
            (State::OnPhone { out, .. }, Event::LockPhone) if !self.to_pc => {
                let key = nectarlink_core::mirror_keys::LOCK.into();
                let _ = out.send(Out::Input(MirrorInput::Key { key }));
                self.come_back_from_shortcut("the phone was locked");
            }
            // The mouse came back in the meantime.
            (_, Event::LockPhone) => crate::beside_shortcuts::lock(self.device),
            // Nobody waits for this one any more: the phone's pointer goes away again.
            (State::Watching(_), Event::Entered(_, Ok(_))) => {
                let _ = sender(self.device, self.handoff).send(Out::Leave);
            }
            (State::OnPhone { .. } | State::Entering { .. }, Event::Locked) => {
                self.come_back(None, "locked");
            }
            (_, Event::Lost(None)) => {
                self.cant_say_where = false;
                if matches!(self.state, State::OnPhone { .. }) {
                    self.come_back(None, "phone lost");
                }
            }
            (State::OnPhone { .. }, Event::Lost(Some(handoff))) if handoff == self.handoff => {
                self.come_back(None, "phone lost")
            }
            _ => {}
        }
    }

    fn key(&mut self, code: u16, scan: u16, extended: bool, down: bool) {
        let win_alone = self.mods.win_alone;
        let caps_repeats = code == vk::CAPITAL && down && self.mods.caps_down;
        self.mods.key(code, down);
        self.mods.which_ctrl(code, scan, down);
        if self.to_pc {
            if let Some(keys) = self.mac_keys() {
                return self.mac_key(code, scan, down, win_alone, keys);
            }
            // News of it can come after the mouse: only then was this PC allowed there.
            self.by_position |= down && takes_positions(self.device);
            if self.by_position && !caps_repeats && self.press(code, scan, extended, down) {
                return;
            }
            return self.pc_key(code, scan, down, win_alone);
        }
        let State::OnPhone { out, paging, .. } = &mut self.state else { return };
        if !down {
            if matches!(code, vk::PRIOR | vk::NEXT) {
                paging.released(code == vk::NEXT);
            }
            return;
        }
        let (ctrl, alt, shift) = (self.mods.ctrl, self.mods.alt, self.mods.shift);
        let action = pointer_flow::phone_key_action(code, ctrl, alt, shift, crate::settings::enter_sends());
        if action != KeyAction::Text && !vk::is_modifier(code) {
            self.mods.accents.forget();
        }
        // Back, Home or typing: pages that still wait were for what showed before.
        if !matches!(action, KeyAction::Page { .. } | KeyAction::Ignore) {
            paging.stop();
        }
        let input = match action {
            KeyAction::Key(key) => Some(MirrorInput::Key { key: key.into() }),
            KeyAction::Text => self.mods.text(code, scan).map(|text| MirrorInput::Text { text }),
            KeyAction::NewLine => Some(MirrorInput::Text { text: "\n".into() }),
            KeyAction::Paste => match super::clipboard::read_for_paste() {
                super::clipboard::Clip::Text { text, .. }
                    if !text.is_empty() && text.len() <= nectarlink_core::MIRROR_MAX_TEXT_BYTES =>
                {
                    Some(MirrorInput::Text { text })
                }
                _ => None,
            },
            KeyAction::Page { down } => return self.page(down),
            KeyAction::Leave => {
                let fraction = match &self.state {
                    State::OnPhone { track, .. } => track.along_fraction(),
                    _ => 0.5,
                };
                return self.come_back(Some(fraction), "ctrl+alt+esc");
            }
            KeyAction::Ignore => None,
        };
        if let Some(input) = input {
            let _ = out.send(Out::Input(input));
        }
    }

    /// A key for a PC that takes them by where they are on the keyboard
    /// (#1450): whether it went there so. Those without a language (Enter, the
    /// arrows, a shortcut's letter) go by name instead, as ever.
    fn press(&mut self, code: u16, scan: u16, extended: bool, down: bool) -> bool {
        use nectarlink_core::key_positions;
        let position = pointer_flow::key_position(code, scan, extended);
        let modifier = position.filter(|&at| key_positions::is_modifier(at));
        if modifier.is_none() && !pointer_flow::is_altgr_ctrl(code, scan) && down {
            self.lone.spoil();
        }
        // The Hangul key is where the right Alt is, and types as any other.
        if let Some(at) = modifier.filter(|_| vk::is_modifier(code)) {
            let Some((at, mods)) = self.lone.key(at, down, self.mods.held()) else { return true };
            return self.send_press(at, mods, false);
        }
        let Some(at) = position.filter(|_| down) else { return false };
        let held = self.mods.held_with_altgr();
        let by_name = match pointer_flow::pc_key(code, self.mods.held()) {
            PcKey::Text => false,
            // Caps Lock, the one modifier here that isn't held.
            PcKey::Ignore if at == key_positions::CAPS_LOCK => false,
            PcKey::Key(_) | PcKey::Ignore => !self.mods.altgr || held.win,
            PcKey::Leave => true,
        };
        if by_name {
            return false;
        }
        self.mods.accents.forget();
        self.send_press(at, held.mods(), self.mods.altgr)
    }

    /// Sends a press; whether there's a PC to send it to.
    fn send_press(&self, at: u16, mods: Vec<nectarlink_core::KeyMod>, altgr: bool) -> bool {
        let State::OnPhone { out, .. } = &self.state else { return false };
        let press = nectarlink_core::RemoteInput::Press { at, mods, altgr, caps: self.mods.caps };
        if press.is_valid() {
            let _ = out.send(Out::Remote(press));
        }
        true
    }

    /// Which key is which on the Mac the mouse is on, unless they're as on
    /// Windows. Read at each key, and each goes there whole, down and up: a
    /// new choice counts from the next one and leaves none held.
    fn mac_keys(&self) -> Option<MacKeys> {
        self.to_mac
            .then(|| crate::settings::beside_mac_keys(&self.device))
            .filter(|&keys| keys != MacKeys::AS_ON_WINDOWS)
    }

    /// A key while the mouse is on a Mac whose keys are `keys`.
    fn mac_key(&mut self, code: u16, scan: u16, down: bool, win_alone: bool, keys: MacKeys) {
        use nectarlink_core::RemoteInput;
        let usual = pointer_flow::pc_key(code, self.mods.held());
        // As ever: the way back, and letting go. Win on its own opens Spotlight only while it's the key it always was.
        if usual == PcKey::Leave || !down {
            return self.pc_key(code, scan, down, win_alone && keys.win == MacKeys::AS_ON_WINDOWS.win);
        }
        // What AltGr types here it types there; with any other key the right
        // Alt is the same as the left one.
        if usual == PcKey::Text && self.mods.altgr_ctrl {
            let text = self.mods.text(code, scan);
            if text.is_some() || self.mods.accents.any_waiting() {
                if let Some(text) = text {
                    self.send_remote(RemoteInput::Text { text });
                }
                return;
            }
        }
        let held = self.mods.held_by_hand();
        match pointer_flow::mac_key(code, held) {
            PcKey::Key(key) => {
                self.mods.accents.forget();
                self.send_remote(RemoteInput::Key { key: key.into(), mods: keys.there(held).mods() });
            }
            PcKey::Text => {
                if let Some(text) = self.mods.text(code, scan) {
                    self.send_remote(RemoteInput::Text { text });
                }
            }
            PcKey::Ignore | PcKey::Leave => {
                if !vk::is_modifier(code) {
                    self.mods.accents.forget();
                }
            }
        }
    }

    fn send_remote(&self, input: nectarlink_core::RemoteInput) {
        let State::OnPhone { out, .. } = &self.state else { return };
        if input.is_valid() {
            let _ = out.send(Out::Remote(input));
        }
    }

    /// A key while the mouse is on another PC (D432).
    fn pc_key(&mut self, code: u16, scan: u16, down: bool, win_alone: bool) {
        use nectarlink_core::RemoteInput;
        let State::OnPhone { out, .. } = &self.state else { return };
        if !down {
            // Win pressed and let go on its own: Start over there.
            if (code == vk::LWIN || code == vk::RWIN) && win_alone {
                let _ = out.send(Out::Remote(RemoteInput::Key {
                    key: nectarlink_core::remote_keys::WIN.into(),
                    mods: Vec::new(),
                }));
            }
            return;
        }
        let held = self.mods.held();
        let key = pointer_flow::pc_key(code, held);
        if key != PcKey::Text && !vk::is_modifier(code) {
            self.mods.accents.forget();
        }
        let input = match key {
            PcKey::Key(key) => Some(RemoteInput::Key { key: key.into(), mods: held.mods() }),
            PcKey::Text => self.mods.text(code, scan).map(|text| RemoteInput::Text { text }),
            PcKey::Leave => {
                let fraction = match &self.state {
                    State::OnPhone { track, .. } => track.along_fraction(),
                    _ => 0.5,
                };
                return self.come_back(Some(fraction), "ctrl+alt+esc");
            }
            PcKey::Ignore => None,
        };
        if let Some(input) = input.filter(RemoteInput::is_valid) {
            let _ = out.send(Out::Remote(input));
        }
    }

    /// Page Up or Page Down was pressed, or repeats. Not while the left button
    /// scrolls: that finger is down already.
    fn page(&mut self, down: bool) {
        let State::OnPhone { drag, paging, .. } = &mut self.state else { return };
        if !drag.is_active() && paging.pressed(down, Instant::now()) {
            self.send_page(down);
        }
    }

    /// The page that waited, or the held key's next, if it's due at `now`.
    fn next_page(&mut self, now: Instant) {
        let State::OnPhone { paging, .. } = &mut self.state else { return };
        if let Some(down) = paging.go_on(now) {
            self.send_page(down);
        }
    }

    /// One message a page: the phone does the rest, so nothing that happens
    /// here or on the way leaves it half done.
    fn send_page(&self, down: bool) {
        let State::OnPhone { track, out, buttons, .. } = &self.state else { return };
        let _ = out.send(Out::Input(track.page(down, *buttons == 0)));
    }

    /// The shortcut takes the mouse over, wherever the cursor is: at the edge
    /// facing the phone, as far along it as the cursor.
    fn go_over_from_here(&mut self) {
        if !phone_is_there() {
            let offline = crate::bridge::app::describe(&nectarlink_core::Error::Offline);
            return crate::bridge::app::show_message(offline);
        }
        if let Some(why) = looks_at_this_pc(self.device) {
            tracing::debug!(why, "the mouse stays");
            return;
        }
        let Some((x, y)) = cursor().filter(|_| !buttons_held()) else { return };
        let desk = desktop();
        // The screens needn't all be as tall, or start at the same height.
        let beside = |edge: i32| {
            let screen = screen_at(edge, y);
            (edge, y.clamp(screen.top, screen.bottom - 1))
        };
        let edge = match self.side {
            Side::Left => beside(desk.left),
            Side::Right => beside(desk.right - 1),
            Side::Top => match pointer_flow::top_screen(&screens(), x) {
                Some(screen) => (x.clamp(screen.left, screen.right - 1), screen.top),
                None => (x, desk.top),
            },
        };
        self.go_over(edge.0, edge.1, Some((x, y)), None);
    }

    /// Back where the shortcut took the mouse from, or else at the edge it
    /// went over, as far along it as the phone's pointer.
    fn come_back_from_shortcut(&mut self, why: &'static str) {
        let fraction = match (self.came_from, &self.state) {
            (Some((x, y)), _) => {
                EDGE_X.store(x, Ordering::Relaxed);
                EDGE_Y.store(y, Ordering::Relaxed);
                None
            }
            (None, State::OnPhone { track, .. }) => Some(track.along_fraction()),
            (None, _) => None,
        };
        self.come_back(fraction, why);
    }

    /// Asks the phone to show its pointer, from the PC's mouse at (`x`, `y`).
    /// `came_from`: where the cursor was, when a shortcut asked. Then why it
    /// couldn't is said too. `pushed_ms`: how long it pushed against the edge,
    /// when that's what asked.
    fn go_over(&mut self, x: i32, y: i32, came_from: Option<(i32, i32)>, pushed_ms: Option<u32>) {
        self.came_from = came_from;
        self.to_pc = is_pc(self.device);
        self.to_mac = self.to_pc && is_mac(self.device);
        // The hook sees where a push would have gone, past the edge.
        let (at, screen) = on_screen(self.side, &screens(), x, y);
        let (from, to) = self.side.span(screen);
        let fraction = pointer_flow::fraction(self.side.along(at.0, at.1), from, to);
        self.handoff = self.handoff.wrapping_add(1);
        self.state = State::Entering { at, screen, along: fraction, since: Instant::now(), pushed_ms };
        // In before the first key goes over.
        watch_keys(true);
        let (device, edge) = (self.device, self.side.phone_edge());
        let (events, handoff) = (self.events.clone(), self.handoff);
        crate::core_host::spawn(async move {
            let Some(node) = crate::core_host::node() else {
                let _ = events.send(Event::Entered(handoff, Err("not started".into())));
                return;
            };
            let result = node.pointer_enter(device, edge, fraction).await;
            match (&result, came_from) {
                // At the edge too: the user's own setting keeps the mouse here, so say which.
                // Once a visit: after a refusal the mouse has to leave the edge to try again.
                (Err(nectarlink_core::Error::AsksFirst), _) => {
                    crate::beside_shortcuts::tell_asks_first(device)
                }
                (Err(e), Some(_)) => {
                    let too_old = edge.is_level()
                        && node.peer_offers(device, nectarlink_core::MIRROR_POINTER)
                        && !node.peer_offers(device, nectarlink_core::MIRROR_POINTER_EDGES);
                    crate::beside_shortcuts::say_cant_go_over(e, too_old)
                }
                _ => {}
            }
            let result = result.map_err(|e| e.to_string());
            let entered = result.is_ok();
            if events.send(Event::Entered(handoff, result)).is_err() && entered {
                // Turned off meanwhile: the phone would keep its pointer up.
                let _ = node.pointer_leave(device).await;
            }
        });
    }

    /// The mouse moved on before the phone answered its push: it stays here,
    /// and can push again. The phone puts its pointer away once it has answered
    /// (`Event::Entered` with nobody waiting).
    fn call_off(&mut self, why: &'static str) {
        if let State::Entering { since, .. } = &self.state {
            let after_ms = pointer_flow::ms_since(*since);
            tracing::info!(why, handoff = self.handoff, after_ms, "the PC's mouse stays: called off");
        }
        self.come_back(None, why);
        self.state = State::Watching(EdgeWatch::new(self.side));
    }

    /// The mouse comes back to the PC, at the edge facing the phone,
    /// `fraction` of the way along it (or where it was held), for the reason `why`
    /// (logged).
    fn come_back(&mut self, fraction: Option<f32>, why: &'static str) {
        // By this flow's own word: the hook thread clears `ON_PHONE` too when it ends.
        let was_on_phone = matches!(self.state, State::OnPhone { .. });
        let mut held_again = 0;
        let mut at_exit_ms = None;
        if let State::OnPhone { track, out, buttons, drag, held_again: times, .. } = &mut self.state {
            held_again = *times;
            // SAFETY: GetTickCount has no preconditions.
            at_exit_ms = track.at_exit_ms(unsafe { GetTickCount() });
            if let Some(up) = drag.cancel(track) {
                let _ = out.send(Out::Input(up));
            }
            // Nothing stays held on the phone.
            if *buttons != 0 {
                let _ = out.send(Out::Move(PointerMove { dx: 0, dy: 0, buttons: 0, wheel: 0 }));
            }
            let _ = out.send(Out::Leave);
        }
        if was_on_phone {
            let edge = (EDGE_X.load(Ordering::Relaxed), EDGE_Y.load(Ordering::Relaxed));
            let screen = screen_at(edge.0, edge.1);
            let (x, y) = pointer_flow::return_point(self.side, edge, fraction, screen);
            // The cursor goes to the edge while the hooks still swallow the
            // mouse, and only then do they let it through: a move they then
            // see either started from the edge, or was worked out from the
            // held cursor before it moved, and that one they drop rather
            // than let it land the cursor back in the middle of the screen.
            // At the edge it's off the window that hid it (#1329), so it
            // shows there, not in the middle first.
            // SAFETY: SetCursorPos has no preconditions.
            let _ = unsafe { SetCursorPos(x, y) };
            // SAFETY: GetTickCount has no preconditions.
            let now = unsafe { GetTickCount() };
            CAME_BACK_AT.store(now.max(1), Ordering::Release);
        }
        if was_on_phone {
            ON_PHONE.store(false, Ordering::Release);
            catch_scroll(None);
            crate::input_share::leave_remote();
            if let Some(late) = self.waited.finish() {
                moves_waited(late);
            }
            tracing::info!(why, handoff = self.handoff, held_again, at_exit_ms, "the PC's mouse is back");
        }
        if !matches!(self.state, State::Watching(_)) {
            watch_keys(false);
        }
        let mut watch = EdgeWatch::new(self.side);
        watch.disarm();
        self.state = State::Watching(watch);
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
fn pc_has_the_mouse() -> Option<&'static str> {
    let mut info = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
    // SAFETY: GetCursorInfo fills the struct whose size it's given.
    if unsafe { GetCursorInfo(&mut info) }.is_ok() && info.flags.0 & CURSOR_SHOWING.0 == 0 {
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

/// A PC that sees this one's screen in a window doesn't take its mouse over
/// the edge meanwhile: the two would steer each other in a circle.
fn looks_at_this_pc(device: DeviceId) -> Option<&'static str> {
    (crate::pc_mirror::active_peer() == Some(device) && is_pc(device)).then_some("that PC sees this screen")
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
                GetKeyboardLayoutList, KLF_NOTELLSHELL, LoadKeyboardLayoutW, UnloadKeyboardLayout,
            },
            WindowsAndMessaging::{
                GetWindowRect, GetWindowThreadProcessId, HTCLIENT, IsWindowVisible, SendMessageW,
                WindowFromPoint,
            },
        },
    };

    use super::*;

    #[test]
    fn cant_say_where_persists_for_handoffs_and_clears_on_disconnect() {
        let (events, _rx) = mpsc::channel();
        let (out, _out_rx) = tokio::sync::mpsc::unbounded_channel();
        let screen = PointerScreen { width: 1080, height: 2400, scale: 2.0 };
        let mut track = OnPhone::new(screen, PointerEdge::Left, 0.5);
        // Well away from the exit edge so Answer::CantSay yields Elsewhere (no come_back).
        track.moved(1000, 0, 0);
        let mut flow = Flow {
            device: DeviceId([1; 32]),
            side: Side::Right,
            state: State::OnPhone {
                track,
                out,
                buttons: 0,
                drag: DragScroll::default(),
                asked_where: true,
                held_again: 0,
                entry_edge: None,
                paging: Paging::default(),
            },
            mods: Mods::default(),
            events,
            to_pc: false,
            to_mac: false,
            by_position: false,
            lone: Lone::default(),
            handoff: 1,
            cant_say_where: false,
            came_from: None,
            waited: LagLog::default(),
        };

        // Stale answer from an earlier handoff is ignored.
        flow.handle(Event::Where(0, Answer::CantSay));
        assert!(!flow.cant_say_where);

        // Current handoff latches count_only and remembers it for future handoffs.
        flow.handle(Event::Where(1, Answer::CantSay));
        assert!(flow.cant_say_where);
        assert!(flow.track_for_handoff(screen, PointerEdge::Left, 0.5).count_only());

        // A single-handoff loss keeps the flag; a disconnect clears it.
        flow.state = State::Watching(EdgeWatch::new(Side::Right));
        flow.handle(Event::Lost(Some(1)));
        assert!(flow.cant_say_where);
        flow.handle(Event::Lost(None));
        assert!(!flow.cant_say_where);
        assert!(!flow.track_for_handoff(screen, PointerEdge::Left, 0.5).count_only());
    }

    /// A flow whose mouse is on the phone, and what goes to the phone.
    fn on_phone() -> (Flow, tokio::sync::mpsc::UnboundedReceiver<Out>) {
        let (events, _) = mpsc::channel();
        let (out, sent) = tokio::sync::mpsc::unbounded_channel();
        let screen = PointerScreen { width: 1080, height: 2400, scale: 2.0 };
        let flow = Flow {
            device: DeviceId([1; 32]),
            side: Side::Right,
            state: State::OnPhone {
                track: OnPhone::new(screen, PointerEdge::Left, 0.5),
                out,
                buttons: 0,
                drag: DragScroll::default(),
                asked_where: false,
                held_again: 0,
                entry_edge: None,
                paging: Paging::default(),
            },
            mods: Mods::default(),
            events,
            to_pc: false,
            to_mac: false,
            by_position: false,
            lone: Lone::default(),
            handoff: 1,
            cant_say_where: false,
            came_from: None,
            waited: LagLog::default(),
        };
        (flow, sent)
    }

    /// The hook thread clears `ON_PHONE` when it ends, before or after the
    /// flow hears about it: the app must not go on believing the phone has control.
    #[test]
    fn the_mouse_comes_back_whoever_ends_first() {
        let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
        let (mut flow, mut sent) = on_phone();
        ON_PHONE.store(false, Ordering::Release);
        // Back where the cursor is: the test doesn't move this PC's mouse.
        let (x, y) = cursor().unwrap_or_default();
        EDGE_X.store(x, Ordering::Relaxed);
        EDGE_Y.store(y, Ordering::Relaxed);
        crate::input_share::enter_remote_with_setting(flow.device, false);
        flow.handle(Event::Locked);
        assert!(matches!(flow.state, State::Watching(_)));
        assert!(matches!(sent.try_recv(), Ok(Out::Leave)), "the phone hides its pointer");
        assert!(!crate::input_share::leave_remote_for(flow.device), "let go already");
    }

    /// The pages sent to the phone: down or up, and whether as a swipe.
    fn pages(sent: &mut tokio::sync::mpsc::UnboundedReceiver<Out>) -> Vec<(bool, bool)> {
        std::iter::from_fn(|| sent.try_recv().ok())
            .filter_map(|out| match out {
                Out::Input(MirrorInput::Scroll { dy, page, .. }) => Some((dy > 0.0, page)),
                _ => None,
            })
            .collect()
    }

    /// Reels stopped between two and the keys then did nothing (#1633).
    #[test]
    fn page_keys_send_a_page_each_whatever_comes_between() {
        let key = |code, down| Event::Key { code, scan: 0, extended: false, down };
        let (mut flow, mut sent) = on_phone();
        let mut now = Instant::now();
        flow.handle(key(vk::NEXT, true));
        flow.handle(key(vk::NEXT, false));
        assert_eq!(pages(&mut sent), [(true, true)], "at once");
        flow.handle(key(vk::NEXT, true));
        flow.handle(key(vk::NEXT, false));
        assert!(pages(&mut sent).is_empty(), "in turn");
        now += pointer_flow::PAGE_EVERY * 2;
        flow.next_page(now);
        assert_eq!(pages(&mut sent), [(true, true)]);

        // A click, the wheel and Back each end what waits, and the next press goes.
        for between in [Event::Button(2, true), Event::Wheel(1), key(vk::ESCAPE, true)] {
            flow.handle(key(vk::PRIOR, true));
            flow.handle(key(vk::PRIOR, false));
            flow.handle(between);
            flow.handle(Event::Button(2, false));
            now += pointer_flow::PAGE_EVERY * 2;
            flow.next_page(now);
            assert!(pages(&mut sent).is_empty());
            let State::OnPhone { paging, .. } = &flow.state else { panic!("still on the phone") };
            assert_eq!(paging.due(), None);
            flow.handle(key(vk::PRIOR, true));
            flow.handle(key(vk::PRIOR, false));
            assert_eq!(pages(&mut sent), [(false, true)]);
        }

        // With a button held the wheel turns: a finger would end the drag.
        let (mut flow, mut sent) = on_phone();
        flow.handle(Event::Button(2, true));
        flow.handle(key(vk::NEXT, true));
        assert_eq!(pages(&mut sent), [(true, false)]);
    }

    /// A page that waits goes when it's due, with no other event to wake the flow.
    #[test]
    fn a_page_that_waits_goes_by_itself() {
        let (mut flow, mut sent) = on_phone();
        let (events, rx) = mpsc::channel();
        for down in [true, false, true, false] {
            flow.handle(Event::Key { code: vk::NEXT, scan: 0, extended: false, down });
        }
        assert_eq!(pages(&mut sent), [(true, true)]);
        let ends = std::thread::spawn(move || {
            std::thread::sleep(pointer_flow::PAGE_EVERY * 3);
            let _ = events.send(Event::Stop);
        });
        assert!(matches!(flow.next_event(&rx), Some(Event::Stop)));
        assert_eq!(pages(&mut sent), [(true, true)]);
        ends.join().unwrap();
        assert!(flow.next_event(&rx).is_none(), "nobody sends any more");
    }

    /// The device beside the PC is set before the core has loaded who's
    /// paired, as here, where there's no core to ask (#1450).
    #[test]
    fn a_flow_starts_before_the_paired_devices_are_known() {
        let (events, _) = mpsc::channel();
        let flow = Flow::new(DeviceId([1; 32]), Side::Right, events);
        assert!(matches!(flow.state, State::Watching(_)));
    }

    #[test]
    fn an_answer_to_an_earlier_push_is_not_this_ones() {
        let (mut flow, _sent) = on_phone();
        flow.handoff = 2;
        flow.state = entering(None);
        flow.handle(Event::Entered(1, Err("no".into())));
        assert!(matches!(flow.state, State::Entering { .. }));
        flow.handle(Event::Entered(2, Err("no".into())));
        assert!(matches!(flow.state, State::Watching(_)));
    }

    /// Waiting for the phone, after a push of `pushed_ms` or a shortcut.
    fn entering(pushed_ms: Option<u32>) -> State {
        State::Entering { at: (0, 0), screen: screen_at(0, 0), along: 0.5, since: Instant::now(), pushed_ms }
    }

    /// The phone shows its pointer a while after it's asked: a mouse that has
    /// moved on, or clicked, isn't taken there later (#1411).
    #[test]
    fn a_push_is_called_off_when_the_mouse_moves_on_before_the_phone_answers() {
        let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
        let desk = desktop();
        let (edge, y) = (desk.right - 1, (desk.top + desk.bottom) / 2);
        let after = |pushed_ms, event| {
            let (mut flow, _sent) = on_phone();
            flow.state = entering(pushed_ms);
            flow.handle(event);
            matches!(flow.state, State::Entering { .. })
        };
        assert!(after(Some(10), Event::Moved(edge + 5, y, 0, true)), "still pushing");
        assert!(!after(Some(10), Event::Moved(edge - 200, y, 0, true)), "went back");
        assert!(!after(Some(10), Event::Moved(edge - 200, y, 0, false)), "whoever moved it");
        assert!(!after(Some(10), Event::Pressed), "clicked here");
        // A shortcut or a dropped file doesn't need the mouse at the edge.
        assert!(after(None, Event::Moved(edge - 200, y, 0, true)));
        assert!(after(None, Event::Pressed));
    }

    /// Everything queued for the phone.
    fn sent_to(phone: &mut tokio::sync::mpsc::UnboundedReceiver<Out>) -> Vec<Out> {
        std::iter::from_fn(|| phone.try_recv().ok()).collect()
    }

    /// The cursor stays where it is: the test doesn't move this PC's mouse.
    fn keep_the_cursor(flow: &mut Flow) {
        let at = cursor().unwrap_or_default();
        flow.came_from = Some(at);
        EDGE_X.store(at.0, Ordering::Relaxed);
        EDGE_Y.store(at.1, Ordering::Relaxed);
    }

    #[test]
    fn no_way_back_leaves_a_button_held_on_the_phone() {
        let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
        for back in [Event::Switch, Event::LockPhone, Event::Locked, Event::Lost(None), Event::Lost(Some(1))]
        {
            let (mut flow, mut sent) = on_phone();
            keep_the_cursor(&mut flow);
            flow.handle(Event::Button(2, true));
            flow.handle(back);
            assert!(matches!(flow.state, State::Watching(_)));
            let sent = sent_to(&mut sent);
            let [.., last_move, Out::Leave] = &sent[..] else { panic!("the phone's pointer goes last") };
            assert!(matches!(last_move, Out::Move(PointerMove { buttons: 0, .. })), "let go before that");
        }
    }

    #[test]
    fn locking_the_phone_comes_before_leaving_it() {
        let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
        let (mut flow, mut sent) = on_phone();
        keep_the_cursor(&mut flow);
        flow.handle(Event::LockPhone);
        // A phone from before `mirror.lock` takes it only while the pointer is there.
        let sent = sent_to(&mut sent);
        let [Out::Input(MirrorInput::Key { key }), Out::Leave] = &sent[..] else {
            panic!("lock, then leave")
        };
        assert_eq!(key, nectarlink_core::mirror_keys::LOCK);
    }

    #[test]
    fn the_shortcut_again_before_the_phone_answers_keeps_the_mouse_here() {
        let _guard = lock(&crate::input_share::ONE_AT_A_TIME);
        let (mut flow, _sent) = on_phone();
        flow.state = entering(None);
        flow.handle(Event::Switch);
        assert!(matches!(flow.state, State::Watching(_)));
    }

    #[test]
    fn a_modifier_held_as_the_mouse_went_over_counts_until_it_comes_up() {
        let mut mods = Mods::already_held(pointer_flow::MOD_CONTROL | pointer_flow::MOD_WIN, true);
        assert_eq!(mods.held(), Held { ctrl: true, win: true, ..Held::default() });
        assert!(mods.caps && !mods.win_alone, "letting Win go doesn't open Start");
        mods.key(vk::LCONTROL, false);
        mods.key(vk::LWIN, false);
        assert_eq!(mods.held(), Held::default());
    }

    #[test]
    fn win_let_go_after_a_shortcut_opens_nothing_on_the_other_pc() {
        let (mut flow, mut sent) = on_phone();
        flow.to_pc = true;
        let win = |down| Event::Key { code: vk::LWIN, scan: 0, extended: false, down };
        flow.handle(win(true));
        flow.handle(Event::Fired);
        flow.handle(win(false));
        assert!(sent_to(&mut sent).is_empty());
        flow.handle(win(true));
        flow.handle(win(false));
        assert!(matches!(&sent_to(&mut sent)[..], [Out::Remote(_)]), "on its own it opens Start there");
    }

    /// What reached a PC that takes keys by their position, or doesn't, of
    /// `keys`: code, scan code, extended, down.
    fn typed_there(by_position: bool, keys: &[(u16, u16, bool, bool)]) -> Vec<nectarlink_core::RemoteInput> {
        let (mut flow, mut sent) = on_phone();
        (flow.to_pc, flow.by_position) = (true, by_position);
        for &(code, scan, extended, down) in keys {
            flow.handle(Event::Key { code, scan, extended, down });
        }
        let sent = sent_to(&mut sent).into_iter().filter_map(|out| match out {
            Out::Remote(input) => Some(input),
            _ => None,
        });
        sent.collect()
    }

    /// Which key is which on a Mac beside this PC (Discussion #432).
    #[test]
    fn a_macs_keys_are_as_picked_from_the_next_press_on() {
        use nectarlink_core::{KeyMod, RemoteInput};
        let (mut flow, mut sent) = on_phone();
        // A device of its own: the settings are the test process's.
        flow.device = DeviceId([43; 32]);
        (flow.to_pc, flow.to_mac) = (true, true);
        let id = flow.device.to_string();
        let pick = |mac_keys: &str| {
            crate::settings::set_beside_options_for(
                &id,
                crate::settings::BesideDeviceOptions {
                    mac_keys: mac_keys.into(),
                    mac_alt: "control".into(),
                    ..Default::default()
                },
            );
        };
        let mut press = |flow: &mut Flow, keys: &[(u16, u16, bool)]| {
            for &(code, scan, down) in keys {
                flow.handle(Event::Key { code, scan, extended: false, down });
            }
            let sent = sent_to(&mut sent).into_iter().filter_map(|out| match out {
                Out::Remote(input) => Some(input),
                _ => None,
            });
            sent.collect::<Vec<_>>()
        };
        let c = |mods: &[KeyMod]| vec![RemoteInput::Key { key: "c".into(), mods: mods.to_vec() }];
        const C: [(u16, u16, bool); 2] = [(0x43, 0x2E, true), (0x43, 0x2E, false)];
        let with = |code, scan| [&[(code, scan, true)][..], &C, &[(code, scan, false)]].concat();

        // To the Mac, `Ctrl` is Command, `Win` Control and `Alt` Option.
        for (choice, ctrl, win, alt) in [
            ("windows", KeyMod::Ctrl, KeyMod::Win, KeyMod::Alt),
            ("mac", KeyMod::Win, KeyMod::Alt, KeyMod::Ctrl),
            ("own", KeyMod::Ctrl, KeyMod::Win, KeyMod::Win),
        ] {
            pick(choice);
            for (code, scan, there) in [
                (vk::LCONTROL, 0x1D, ctrl),
                (vk::RCONTROL, 0x1D, ctrl),
                (vk::LWIN, 0x5B, win),
                (vk::RWIN, 0x5C, win),
                (vk::LMENU, 0x38, alt),
                (vk::RMENU, 0x38, alt),
            ] {
                assert_eq!(press(&mut flow, &with(code, scan)), c(&[there]), "{choice}: {code:#x}");
            }
        }

        // Control+Command, and AltGr where it types nothing: only the Alt counts.
        pick("mac");
        let both =
            [&[(vk::LCONTROL, 0x1D, true)][..], &with(vk::LMENU, 0x38), &[(vk::LCONTROL, 0x1D, false)]]
                .concat();
        assert_eq!(press(&mut flow, &both), c(&[KeyMod::Ctrl, KeyMod::Win]));
        let altgr =
            [&[(vk::LCONTROL, 0x21D, true)][..], &with(vk::RMENU, 0x38), &[(vk::LCONTROL, 0x21D, false)]]
                .concat();
        assert_eq!(press(&mut flow, &altgr), c(&[KeyMod::Ctrl]));

        // Win on its own opens Spotlight while it's Control, and nothing as Option.
        let win = [(vk::LWIN, 0x5B, true), (vk::LWIN, 0x5B, false)];
        assert!(press(&mut flow, &win).is_empty());
        pick("windows");
        assert_eq!(press(&mut flow, &win).len(), 1);

        // Picked with Ctrl held: the next key has the new one, and letting go sends nothing.
        assert_eq!(press(&mut flow, &[&[(vk::LCONTROL, 0x1D, true)][..], &C].concat()), c(&[KeyMod::Ctrl]));
        pick("mac");
        assert_eq!(press(&mut flow, &C), c(&[KeyMod::Win]));
        assert!(press(&mut flow, &[(vk::LCONTROL, 0x1D, false)]).is_empty());

        // The mouse's back button is a shortcut of ours: it never changes.
        flow.handle(Event::BackButton);
        assert_eq!(press(&mut flow, &[]), [RemoteInput::Key { key: "left".into(), mods: vec![KeyMod::Alt] }]);
        // Another PC's keys never do either.
        flow.to_mac = false;
        assert_eq!(press(&mut flow, &with(vk::LCONTROL, 0x1D)), c(&[KeyMod::Ctrl]));
        crate::settings::set_beside_options_for(&id, Default::default());
    }

    /// The keys a language gives their meaning go by where they are, and the
    /// rest by name, as to any PC (#1450).
    #[test]
    fn typing_on_another_pc_goes_by_the_keys_place() {
        use nectarlink_core::{KeyMod, RemoteInput};
        let press =
            |at, mods: &[KeyMod], altgr, caps| RemoteInput::Press { at, mods: mods.to_vec(), altgr, caps };
        let key = |key: &str, mods: &[KeyMod]| RemoteInput::Key { key: key.into(), mods: mods.to_vec() };
        const Q: (u16, u16) = (0x51, 0x10);
        let tap = |(code, scan): (u16, u16)| [(code, scan, false, true), (code, scan, false, false)];
        let within = |(code, scan, extended): (u16, u16, bool), inner: &[(u16, u16, bool, bool)]| {
            [&[(code, scan, extended, true)][..], inner, &[(code, scan, extended, false)]].concat()
        };
        const SHIFT: (u16, u16, bool) = (vk::LSHIFT, 0x2A, false);
        const CTRL: (u16, u16, bool) = (vk::LCONTROL, 0x1D, false);
        const ALTGR: (u16, u16, bool) = (vk::RMENU, 0x38, true);

        assert_eq!(typed_there(true, &tap(Q)), [press(0x10, &[], false, false)]);
        assert_eq!(typed_there(true, &within(SHIFT, &tap(Q))), [press(0x10, &[KeyMod::Shift], false, false)]);
        // Held, it's pressed again each time it repeats.
        let held = [(0x51, 0x10, false, true); 3];
        assert_eq!(typed_there(true, &held), vec![press(0x10, &[], false, false); 3]);
        // A dead key is that PC's to compose.
        assert_eq!(
            typed_there(true, &[tap((0xBA, 0x27)), tap((0x49, 0x17))].concat()),
            [press(0x27, &[], false, false), press(0x17, &[], false, false)]
        );
        // AltGr with the Ctrl Windows makes up, and the right Alt without.
        let made_up = [(vk::LCONTROL, 0x21D, false, true)];
        let altgr_q = [&made_up[..], &within(ALTGR, &tap(Q))].concat();
        assert_eq!(typed_there(true, &altgr_q), [press(0x10, &[], true, false)]);
        assert_eq!(typed_there(true, &within(ALTGR, &tap(Q))), [press(0x10, &[], true, false)]);
        // Shortcuts by their letter, and what has no language by name.
        assert_eq!(typed_there(true, &within(CTRL, &tap((0x43, 0x2E)))), [key("c", &[KeyMod::Ctrl])]);
        assert_eq!(
            typed_there(true, &[tap((vk::RETURN, 0x1C)), tap((vk::BACK, 0x0E))].concat()),
            [key("enter", &[]), key("backspace", &[])]
        );
        // The number pad with Num Lock on here, and off.
        assert_eq!(typed_there(true, &tap((0x67, 0x47))), [press(0x47, &[], false, false)]);
        assert_eq!(typed_there(true, &tap((vk::HOME, 0x47))), [key("home", &[])]);
        // Win on its own still opens Start there.
        assert_eq!(typed_there(true, &within((vk::LWIN, 0x5B, true), &[])), [key("win", &[])]);
        // To a PC from before this, never.
        let old = typed_there(false, &[tap(Q), tap((vk::RETURN, 0x1C))].concat());
        assert!(!old.iter().any(|input| matches!(input, RemoteInput::Press { .. })), "{old:?}");
        assert_eq!(old.last(), Some(&key("enter", &[])));
    }

    #[test]
    fn the_language_and_caps_lock_switch_there() {
        use nectarlink_core::{KeyMod, RemoteInput, key_positions};
        let alt_shift = [
            (vk::LMENU, 0x38, false, true),
            (vk::LSHIFT, 0x2A, false, true),
            (vk::LSHIFT, 0x2A, false, false),
            (vk::LMENU, 0x38, false, false),
        ];
        let switch = RemoteInput::Press {
            at: key_positions::LEFT_SHIFT,
            mods: vec![KeyMod::Alt],
            altgr: false,
            caps: false,
        };
        assert_eq!(typed_there(true, &alt_shift), [switch]);
        assert!(typed_there(false, &alt_shift).is_empty(), "as before");

        // Held down it repeats, and turns over once.
        let caps = [
            (vk::CAPITAL, 0x3A, false, true),
            (vk::CAPITAL, 0x3A, false, true),
            (vk::CAPITAL, 0x3A, false, false),
            (0x51, 0x10, false, true),
        ];
        let press = |at| RemoteInput::Press { at, mods: vec![], altgr: false, caps: true };
        assert_eq!(typed_there(true, &caps), [press(key_positions::CAPS_LOCK), press(0x10)]);

        // Shift for a click isn't one on its own.
        let (mut flow, mut sent) = on_phone();
        (flow.to_pc, flow.by_position) = (true, true);
        let shift = |down| Event::Key { code: vk::LSHIFT, scan: 0x2A, extended: false, down };
        flow.handle(shift(true));
        flow.handle(Event::Button(1, true));
        flow.handle(Event::Button(1, false));
        flow.handle(shift(false));
        assert!(!sent_to(&mut sent).iter().any(|out| matches!(out, Out::Remote(_))));
        flow.handle(shift(true));
        flow.handle(shift(false));
        assert!(matches!(&sent_to(&mut sent)[..], [Out::Remote(RemoteInput::Press { .. })]));
    }

    /// The top edge is each screen's own, and says what's there (#1450).
    #[test]
    fn a_move_past_the_top_stays_on_its_screen() {
        // SAFETY: positions as the flow has them, in physical pixels.
        let _ = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let screens = screens();
        assert!(!screens.is_empty());
        let up = pointer_flow::top_screen(&screens, 0).expect("one has none above it");
        let x = (up.left + up.right) / 2;
        let (at, screen) = on_screen(Side::Top, &screens, x, up.top - 25);
        assert_eq!((at, screen), ((x, up.top), up));
        let edge = facing_edge(&DeviceId([1; 32]), Side::Top, x, up.top - 25);
        assert_eq!(edge.screen, up);
        assert_ne!(edge.at_top, AtTop::Screen);
        assert!(!edge.left_by(Side::Top, x, up.top));
        assert!(edge.left_by(Side::Top, x, up.top + 200));
        // Away from the edge nothing is looked up.
        let below = facing_edge(&DeviceId([1; 32]), Side::Top, x, up.top + 200);
        assert_eq!(below.at_top, AtTop::Nothing);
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
        let press = |mods: &mut Mods, key: (u16, u16)| mods.text_on(layout, key.0, key.1);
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

    #[test]
    fn an_arrow_or_a_shortcut_drops_the_accent() {
        for to_pc in [false, true] {
            for between in [vk::LEFT, vk::BACK, vk::ESCAPE] {
                let (mut flow, _sent) = on_phone();
                flow.to_pc = to_pc;
                flow.mods.accents.key(1, Stroke::default(), |_| Typed::Waits);
                // Shift on its own is for the next letter.
                flow.handle(Event::Key { code: vk::LSHIFT, scan: 0x2A, extended: false, down: true });
                assert!(flow.mods.accents.any_waiting());
                flow.handle(Event::Key { code: between, scan: 0, extended: false, down: true });
                assert!(!flow.mods.accents.any_waiting());
            }
            let (mut flow, _sent) = on_phone();
            flow.to_pc = to_pc;
            flow.mods.accents.key(1, Stroke::default(), |_| Typed::Waits);
            flow.handle(Event::Fired);
            assert!(!flow.mods.accents.any_waiting());
        }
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
        *lock(&EVENTS) = Some(tx);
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
        let screen = screen_at(0, 0);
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
        *lock(&EVENTS) = None;
    }
}
