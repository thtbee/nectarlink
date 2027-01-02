// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Synthesizes mouse and keyboard input on Windows (`SendInput`) for a paired
//! phone acting as a touchpad, keyboard or presentation remote
//! (`docs/protocol/remote.md`).

#![allow(unsafe_code)]

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use nectarlink_core::{
    ButtonAction, KeyMod, MouseButton, PowerAction, SlideAction, TouchAction, key_positions,
};
use windows::Win32::{
    Foundation::{GetLastError, LPARAM, RECT, WPARAM},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Input::{
            Ime::ImmGetDefaultIMEWnd,
            KeyboardAndMouse::{
                GetAsyncKeyState, GetKeyState, GetKeyboardLayout, HKL, INPUT, INPUT_0, INPUT_KEYBOARD,
                INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
                KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MAPVK_VSC_TO_VK_EX,
                MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
                MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
                MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
                MOUSEINPUT, MapVirtualKeyExW, SendInput, ToUnicodeEx, VIRTUAL_KEY, VK_A, VK_B, VK_BACK, VK_C,
                VK_CAPITAL, VK_CONTROL, VK_DECIMAL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F5,
                VK_HANGUL, VK_HANJA, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN, VK_MEDIA_NEXT_TRACK,
                VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MENU, VK_NEXT, VK_NUMPAD0, VK_PRIOR, VK_RETURN,
                VK_RIGHT, VK_RWIN, VK_SHIFT, VK_SNAPSHOT, VK_SPACE, VK_TAB, VK_UP, VK_V, VK_VOLUME_DOWN,
                VK_VOLUME_MUTE, VK_VOLUME_UP, VK_X, VK_Y, VK_Z, VkKeyScanExW,
            },
        },
        WindowsAndMessaging::{
            GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, SM_CXSCREEN, SM_CXVIRTUALSCREEN,
            SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
            SMTO_ABORTIFHUNG, SendMessageTimeoutW, WHEEL_DELTA, WM_IME_CONTROL,
        },
    },
};

use crate::pointer_desk::Screen;

mod held;

pub use held::*;

/// Fractional remainders for sub-pixel pointer motion and sub-notch scrolling,
/// plus which mouse buttons are currently held down by remote input.
#[derive(Default)]
struct InputState {
    move_rem_x: f32,
    move_rem_y: f32,
    scroll_rem_x: f32,
    scroll_rem_y: f32,
    held_left: bool,
    held_right: bool,
    held_middle: bool,
}

static STATE: Mutex<InputState> = Mutex::new(InputState {
    move_rem_x: 0.0,
    move_rem_y: 0.0,
    scroll_rem_x: 0.0,
    scroll_rem_y: 0.0,
    held_left: false,
    held_right: false,
    held_middle: false,
});

/// The screen a phone viewing this PC shows (#442), when it isn't the main
/// one: its taps land there.
static AREA: Mutex<Option<RECT>> = Mutex::new(None);

/// Where absolute positions (`0.0..=1.0`) land: on the screen at `area`, or
/// on the main screen with `None`.
pub fn set_absolute_area(area: Option<RECT>) {
    *AREA.lock().unwrap_or_else(|e| e.into_inner()) = area;
}

/// The screen a phone viewing this PC shows, in pixels of the virtual
/// desktop: the one [`set_absolute_area`] set, or the main one. Physical
/// pixels, as screen captures have them, on a thread that sees them
/// (`browser::use_physical_pixels`).
pub fn shown_screen() -> RECT {
    if let Some(area) = *AREA.lock().unwrap_or_else(|e| e.into_inner()) {
        return area;
    }
    // SAFETY: plain system metrics.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    RECT { left: 0, top: 0, right: width, bottom: height }
}

/// `(x, y)` (`0.0..=1.0` of the shown screen) as `SendInput` absolute
/// coordinates, and the flag that goes with them.
fn absolute(x: f32, y: f32) -> (i32, i32, MOUSE_EVENT_FLAGS) {
    let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
    let area = *AREA.lock().unwrap_or_else(|e| e.into_inner());
    let Some(area) = area else {
        return ((x * 65535.0).round() as i32, (y * 65535.0).round() as i32, MOUSE_EVENT_FLAGS(0));
    };
    // SAFETY: plain system metrics.
    let desktop = unsafe {
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        RECT {
            left,
            top,
            right: left + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: top + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    };
    let (ax, ay) = on_desktop(area, desktop, x, y);
    (ax, ay, MOUSEEVENTF_VIRTUALDESK)
}

/// A point `(x, y)` of the screen at `area` in the virtual desktop's
/// absolute coordinates (0 to 65535 across all screens).
fn on_desktop(area: RECT, desktop: RECT, x: f32, y: f32) -> (i32, i32) {
    let span = |from: i32, to: i32| ((to - from).max(2) - 1) as f32;
    let px = area.left as f32 + x * span(area.left, area.right);
    let py = area.top as f32 + y * span(area.top, area.bottom);
    let ax = (px - desktop.left as f32) * 65535.0 / span(desktop.left, desktop.right);
    let ay = (py - desktop.top as f32) * 65535.0 / span(desktop.top, desktop.bottom);
    (ax.round().clamp(0.0, 65535.0) as i32, ay.round().clamp(0.0, 65535.0) as i32)
}

static LAST_SEND_WARN: Mutex<Option<Instant>> = Mutex::new(None);
const SEND_WARN_INTERVAL: Duration = Duration::from_secs(60);

fn warn_send_input_failed(count: usize, sent: u32) {
    // SAFETY: plain thread-local error query right after SendInput failed.
    let err = unsafe { GetLastError() };
    let now = Instant::now();
    let should_log = {
        let mut last = LAST_SEND_WARN.lock().unwrap_or_else(|e| e.into_inner());
        let due = last.is_none_or(|at| now.saturating_duration_since(at) >= SEND_WARN_INTERVAL);
        if due {
            *last = Some(now);
        }
        due
    };
    if should_log {
        tracing::warn!(count, sent, err = err.0, "Windows didn't take the phone's input");
    }
}

/// Sends `inputs`, except what would press or let go of a key a phone has down.
fn send_inputs(inputs: &[INPUT]) {
    send_raw(&without_held(inputs));
}

/// On every event made here, for this app's own hooks: remote desktops and mouse software
/// make some too, and those are the user's.
pub(crate) const OWN_INPUT: usize = 0x4E4C_494E;

/// `inputs` with [`OWN_INPUT`] on each.
fn marked(inputs: &[INPUT]) -> Vec<INPUT> {
    let mut inputs = inputs.to_vec();
    for input in &mut inputs {
        if input.r#type == INPUT_MOUSE {
            input.Anonymous.mi.dwExtraInfo = OWN_INPUT;
        } else {
            input.Anonymous.ki.dwExtraInfo = OWN_INPUT;
        }
    }
    inputs
}

/// False when Windows didn't take all of them.
fn send_raw(inputs: &[INPUT]) -> bool {
    if inputs.is_empty() {
        return true;
    }
    let inputs = marked(inputs);
    // SAFETY: `inputs` is a valid slice of `INPUT` structs.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if (sent as usize) < inputs.len() {
        warn_send_input_failed(inputs.len(), sent);
        return false;
    }
    true
}

fn mouse_input(dx: i32, dy: i32, mouse_data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: mouse_data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn vk_input(vk: VIRTUAL_KEY, extended: bool, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

/// A key of the keyboard layout, with its scan code, as a real key press sends it.
fn layout_key_input(vk: VIRTUAL_KEY, scan: u16, up: bool) -> INPUT {
    let flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn unicode_input(unit: u16, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

/// Moves the mouse cursor relatively by `(dx, dy)` pixels, keeping fractions
/// for the next move. Windows applies the user's pointer speed (and "enhance
/// pointer precision") to relative motion itself.
pub fn move_relative(dx: f32, dy: f32) {
    if !dx.is_finite() || !dy.is_finite() {
        return;
    }
    let (ix, iy) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let total_x = s.move_rem_x + dx;
        let total_y = s.move_rem_y + dy;
        let ix = total_x.round() as i32;
        let iy = total_y.round() as i32;
        s.move_rem_x = total_x - (ix as f32);
        s.move_rem_y = total_y - (iy as f32);
        (ix, iy)
    };
    if ix != 0 || iy != 0 {
        super::stuck_pointer::moving((ix, iy));
        send_inputs(&[mouse_input(ix, iy, 0, MOUSEEVENTF_MOVE)]);
    }
}

/// Moves the mouse cursor to normalized coordinates `(x, y)` on the shown
/// screen (`0.0..=1.0`): the main one unless [`set_absolute_area`] says.
/// False for a point that is none.
pub fn move_absolute(x: f32, y: f32) -> bool {
    if !x.is_finite() || !y.is_finite() {
        return false;
    }
    let (ax, ay, desk) = absolute(x, y);
    send_inputs(&[mouse_input(ax, ay, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | desk)]);
    true
}

/// The screens another PC's mouse moves over (D432, #1450), the main one
/// first, in physical pixels of the virtual desktop.
pub fn pointer_screens() -> Vec<Screen> {
    super::browser::use_physical_pixels();
    super::displays::list()
        .into_iter()
        .map(|display| {
            let r = display.rect;
            let (mut dpi_x, mut dpi_y) = (0u32, 0u32);
            // SAFETY: Windows validates the monitor and writes the two values.
            let read =
                unsafe { GetDpiForMonitor(display.monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
            let scale = if read.is_ok() && dpi_x > 0 { dpi_x as f32 / 96.0 } else { 1.0 };
            Screen::new(r.left, r.top, r.right - r.left, r.bottom - r.top, scale)
        })
        .collect()
}

/// Where the cursor is, in the same pixels.
pub fn pointer_at() -> Option<(i32, i32)> {
    super::browser::use_physical_pixels();
    super::pointer_hooks::cursor()
}

/// Puts the cursor on the pixel (`x`, `y`) of the virtual desktop, whatever
/// screen a phone is viewing (D432).
pub fn put_pointer_at(x: i32, y: i32) {
    super::browser::use_physical_pixels();
    // SAFETY: plain system metrics.
    let (left, top, width, height) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    let (ax, ay) = (on_axis(x, left, width), on_axis(y, top, height));
    let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    send_inputs(&[mouse_input(ax, ay, 0, flags)]);
}

/// The middle of pixel `at` along a desktop `size` pixels long from `from`,
/// in `SendInput`'s 0 to 65535: its edge could round to the pixel before,
/// which may be on another screen.
fn on_axis(at: i32, from: i32, size: i32) -> i32 {
    let size = i64::from(size.max(1));
    let pixel = (i64::from(at) - i64::from(from)).clamp(0, size - 1);
    (((pixel * 2 + 1) * 65536) / (size * 2)).min(65535) as i32
}

/// Gap between button-down and button-up in a synthesized click, so shells
/// like Windows 11's XAML taskbar see the press before the release (#1487).
const CLICK_GAP: Duration = Duration::from_millis(20);

/// When the mirror's left button last went down, to hold a tap's press for [`CLICK_GAP`].
static LEFT_DOWN_AT: Mutex<Option<Instant>> = Mutex::new(None);

fn lock_down_at() -> std::sync::MutexGuard<'static, Option<Instant>> {
    LEFT_DOWN_AT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether each button went down swapped, so it comes up the same way even if
/// the setting changed meanwhile.
static PRESSED_SWAPPED: Mutex<(bool, bool)> = Mutex::new((false, false));

/// The flags that press and let go of `button`. Windows takes the physical
/// button: with "Switch primary and secondary buttons" on (`swapped`), a click
/// is the right one.
fn button_flags(button: MouseButton, swapped: bool) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
    match (button, swapped) {
        (MouseButton::Left, false) | (MouseButton::Right, true) => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        (MouseButton::Right, false) | (MouseButton::Left, true) => {
            (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
        }
        (MouseButton::Middle, _) => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    }
}

/// What presses `button` now.
fn press_flag(button: MouseButton) -> MOUSE_EVENT_FLAGS {
    // SAFETY: a plain system metric.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let mut pressed = PRESSED_SWAPPED.lock().unwrap_or_else(|e| e.into_inner());
    match button {
        MouseButton::Left => pressed.0 = swapped,
        MouseButton::Right => pressed.1 = swapped,
        MouseButton::Middle => {}
    }
    button_flags(button, swapped).0
}

/// What lets go of `button`, as it was pressed.
fn release_flag(button: MouseButton) -> MOUSE_EVENT_FLAGS {
    let pressed = *PRESSED_SWAPPED.lock().unwrap_or_else(|e| e.into_inner());
    button_flags(button, if button == MouseButton::Right { pressed.1 } else { pressed.0 }).1
}

/// Builds the `INPUT` sequence for a normalized mirror touch event, whose
/// press or release is `button`.
///
/// Sending absolute `MOVE` as its own `INPUT` ahead of `LEFTDOWN`/`LEFTUP`
/// lets XAML taskbar buttons update hover/hit-test state before the press (#1487).
fn mirror_touch_inputs(
    action: TouchAction,
    ax: i32,
    ay: i32,
    desk: MOUSE_EVENT_FLAGS,
    button: MOUSE_EVENT_FLAGS,
) -> Vec<INPUT> {
    let move_input = mouse_input(ax, ay, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | desk);
    match action {
        TouchAction::Move => vec![move_input],
        TouchAction::Down | TouchAction::Up => vec![move_input, mouse_input(0, 0, 0, button)],
    }
}

/// Injects a normalized touch event (`0.0..=1.0`) from reverse PC mirroring as
/// absolute mouse movement + left button press/release. False for a point that
/// is none.
pub fn mirror_touch(action: TouchAction, x: f32, y: f32) -> bool {
    if !x.is_finite() || !y.is_finite() {
        return false;
    }
    let (ax, ay, desk) = absolute(x, y);
    match action {
        TouchAction::Down => {
            if let Ok(mut s) = STATE.lock() {
                s.held_left = true;
            }
            *lock_down_at() = Some(Instant::now());
        }
        TouchAction::Move => {}
        TouchAction::Up => {
            if let Ok(mut s) = STATE.lock() {
                s.held_left = false;
            }
            // A tap's down and up arrive together; taskbars with shell mods
            // (ExplorerPatcher, Windhawk) ignore a press released at once (#1487).
            // Mirror input runs on a blocking thread, one event at a time.
            let down_at = lock_down_at().take();
            if let Some(wait) = down_at.and_then(|at| CLICK_GAP.checked_sub(at.elapsed())) {
                std::thread::sleep(wait);
            }
        }
    }
    let button = match action {
        TouchAction::Down => press_flag(MouseButton::Left),
        TouchAction::Move | TouchAction::Up => release_flag(MouseButton::Left),
    };
    let inputs = mirror_touch_inputs(action, ax, ay, desk, button);
    send_inputs(&inputs);
    true
}

/// Presses, releases or clicks a mouse button.
pub fn mouse_button(button: MouseButton, action: ButtonAction) {
    {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let slot = match button {
            MouseButton::Left => &mut s.held_left,
            MouseButton::Right => &mut s.held_right,
            MouseButton::Middle => &mut s.held_middle,
        };
        *slot = matches!(action, ButtonAction::Down);
    }
    match action {
        ButtonAction::Down => send_inputs(&[mouse_input(0, 0, 0, press_flag(button))]),
        ButtonAction::Up => send_inputs(&[mouse_input(0, 0, 0, release_flag(button))]),
        ButtonAction::Click => {
            // `RemoteInput::Button` runs on `tokio::task::spawn_blocking`
            // (core/remote.rs), so sleeping here never stalls an async worker.
            send_inputs(&[mouse_input(0, 0, 0, press_flag(button))]);
            std::thread::sleep(CLICK_GAP);
            send_inputs(&[mouse_input(0, 0, 0, release_flag(button))]);
        }
    }
}

/// Whether the secure desktop was up at the last look from [`desktop_ready`].
static DESKTOP: Mutex<crate::platform::secure_desktop::Watch> =
    Mutex::new(crate::platform::secure_desktop::Watch::new());

/// That look, reused for [`crate::win::secure_desktop::LOOK_FRESH_FOR`].
static LAST_LOOK: crate::platform::secure_desktop::LastLook =
    crate::platform::secure_desktop::LastLook::new();

/// Whether the phone's input can reach the PC now: not while Windows shows
/// its secure desktop (a UAC prompt, Ctrl+Alt+Del, the lock screen, #1110),
/// which takes no input from this app. A button press or the app switcher's
/// Alt sent before it came up never got its release there, so on the way
/// back to the user's own desktop they're let go first, and the next tap
/// lands as a tap. Asked before every remote input event, so a look stays
/// good for a moment ([`LOOK_FRESH_FOR`](crate::win::secure_desktop::LOOK_FRESH_FOR)).
pub fn desktop_ready() -> bool {
    use crate::platform::secure_desktop::{LOOK_FRESH_FOR, LastLook};
    if let Some(shown) = LAST_LOOK.fresh(LastLook::now(), LOOK_FRESH_FOR) {
        return !shown;
    }
    // Held while looking and letting go, so a press that comes in right then
    // waits and isn't let go too, and callers waiting on it share one look.
    let desktop = DESKTOP.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(shown) = LAST_LOOK.fresh(LastLook::now(), LOOK_FRESH_FOR) {
        return !shown;
    }
    look(desktop)
}

/// [`desktop_ready`] as it is right now, not as it was a moment ago.
fn look_at_desktop() -> bool {
    look(DESKTOP.lock().unwrap_or_else(|e| e.into_inner()))
}

fn look(mut desktop: std::sync::MutexGuard<'_, crate::platform::secure_desktop::Watch>) -> bool {
    use crate::platform::secure_desktop::{Change, InputDesktop, LastLook, input_desktop, no_input_desktop};
    let shown = input_desktop() == InputDesktop::Secure;
    // Another user in front isn't the way back: a release now would be lost.
    if !no_input_desktop() && desktop.observe(shown) == Some(Change::Gone) {
        release_held_buttons();
        close_switcher();
        crate::remote::clear_held_ownership();
    }
    LAST_LOOK.record(LastLook::now(), shown);
    !shown
}

/// Releases a single mouse button and clears its tracked held flag.
pub fn release_button(button: MouseButton) {
    {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        match button {
            MouseButton::Left => s.held_left = false,
            MouseButton::Right => s.held_right = false,
            MouseButton::Middle => s.held_middle = false,
        }
    }
    send_inputs(&[mouse_input(0, 0, 0, release_flag(button))]);
}

/// Forgets the sub-pixel move and scroll of the device that drove the
/// pointer last, when another device takes over or it leaves.
pub fn reset_pointer_state() {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    s.move_rem_x = 0.0;
    s.move_rem_y = 0.0;
    s.scroll_rem_x = 0.0;
    s.scroll_rem_y = 0.0;
}

/// Releases any mouse buttons still held down by remote input.
pub fn release_held_buttons() {
    let (left, right, middle) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let held = (s.held_left, s.held_right, s.held_middle);
        s.held_left = false;
        s.held_right = false;
        s.held_middle = false;
        s.move_rem_x = 0.0;
        s.move_rem_y = 0.0;
        s.scroll_rem_x = 0.0;
        s.scroll_rem_y = 0.0;
        held
    };
    let mut inputs = Vec::new();
    for (held, button) in
        [(left, MouseButton::Left), (right, MouseButton::Right), (middle, MouseButton::Middle)]
    {
        if held {
            inputs.push(mouse_input(0, 0, 0, release_flag(button)));
        }
    }
    send_inputs(&inputs);
}

/// Scrolls the mouse wheel smoothly (`dy` > 0 scrolls down, `dx` > 0 scrolls right,
/// in wheel notches of `WHEEL_DELTA = 120`).
pub fn scroll(dx: f32, dy: f32) {
    if !dx.is_finite() || !dy.is_finite() {
        return;
    }
    let delta = WHEEL_DELTA as f32;
    let (wx, wy) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        // Protocol: positive dy = scroll down = negative Win32 wheel delta.
        // Protocol: positive dx = scroll right = positive Win32 horizontal wheel delta.
        let total_x = s.scroll_rem_x + dx * delta;
        let total_y = s.scroll_rem_y - dy * delta;
        let wx = total_x.round() as i32;
        let wy = total_y.round() as i32;
        s.scroll_rem_x = total_x - (wx as f32);
        s.scroll_rem_y = total_y - (wy as f32);
        (wx, wy)
    };
    let mut inputs = Vec::with_capacity(2);
    if wy != 0 {
        inputs.push(mouse_input(0, 0, wy, MOUSEEVENTF_WHEEL));
    }
    if wx != 0 {
        inputs.push(mouse_input(0, 0, wx, MOUSEEVENTF_HWHEEL));
    }
    send_inputs(&inputs);
}

/// Types arbitrary Unicode text via `KEYEVENTF_UNICODE` (including surrogate
/// pairs for non-BMP characters like emoji).
pub fn type_text(text: &str) {
    let layout = typing_layout();
    // One character at a time: an app that reads a packet key late (Notepad on
    // Windows 11) can turn a batch into its last letter ("great" as "ttttt").
    for keystroke in keystrokes(text, layout) {
        wait_for_last_keystroke(BETWEEN_CHARACTERS);
        send_inputs(&keystroke);
    }
}

/// Waits, at most `limit`, until no Ctrl, Alt, Shift or Windows key is held
/// down: the keys of a shortcut that typing follows. Typed while Ctrl or Alt
/// is still down, characters would be shortcuts of their own. False if they
/// are still down at the end.
pub fn wait_for_modifiers_released(limit: Duration) -> bool {
    let held = || {
        [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].iter().any(|key| {
            // SAFETY: a plain query of the keyboard's state; the high bit is "down now".
            let state = unsafe { GetAsyncKeyState(i32::from(key.0)) };
            state < 0
        })
    };
    let until = Instant::now() + limit;
    while held() {
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// The keyboard layout in use: the one of the window being typed into.
/// Windows keeps one for each thread.
pub(super) fn foreground_layout() -> HKL {
    // SAFETY: plain Win32 queries; a missing window gives thread 0, which means this one.
    unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None)) }
}

/// The keyboard layout of the window being typed into, and whether Caps Lock is on;
/// `None` when an input method there is on (it would turn keys into its own text).
fn typing_layout() -> Option<(HKL, bool)> {
    // SAFETY: plain Win32 queries; a missing window gives a null handle, which they accept.
    unsafe {
        let window = GetForegroundWindow();
        let layout = foreground_layout();
        let ime = ImmGetDefaultIMEWnd(window);
        if !ime.is_invalid() {
            // IMC_GETOPENSTATUS. No answer counts as on: the old way is always safe.
            let mut open = 0usize;
            let answered = SendMessageTimeoutW(
                ime,
                WM_IME_CONTROL,
                WPARAM(5),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                50,
                Some(&mut open),
            );
            if answered.0 == 0 || open != 0 {
                return None;
            }
        }
        let caps = GetKeyState(i32::from(VK_CAPITAL.0)) & 1 != 0;
        Some((layout, caps))
    }
}

/// The key and Shift that type `ch` on `layout`, checked by asking the layout what
/// that press gives: only plain and Shift presses, never a dead key or AltGr.
fn layout_key(ch: char, layout: HKL, caps: bool) -> Option<(VIRTUAL_KEY, u16, bool)> {
    if ch.is_control() {
        return None;
    }
    let mut buf = [0u16; 2];
    let [unit] = ch.encode_utf16(&mut buf) else { return None };
    let unit = *unit;
    // SAFETY: plain Win32 queries about a keyboard layout.
    unsafe {
        let found = VkKeyScanExW(unit, layout);
        if found == -1 {
            return None;
        }
        let [vk, mods] = (found as u16).to_le_bytes();
        if mods & !1 != 0 {
            return None;
        }
        let scan = MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, Some(layout)) as u16;
        let gives = |shift: bool| {
            let mut state = [0u8; 256];
            if shift {
                state[usize::from(VK_SHIFT.0)] = 0x80;
            }
            if caps {
                state[usize::from(VK_CAPITAL.0)] = 0x01;
            }
            let mut out = [0u16; 4];
            // 4: leave the layout's dead-key state alone.
            ToUnicodeEx(u32::from(vk), u32::from(scan), &state, &mut out, 4, Some(layout)) == 1
                && out[0] == unit
        };
        // Caps Lock turns Shift around for letters, so try the other one too.
        let shift = mods & 1 != 0;
        if gives(shift) {
            Some((VIRTUAL_KEY(u16::from(vk)), scan, shift))
        } else if gives(!shift) {
            Some((VIRTUAL_KEY(u16::from(vk)), scan, !shift))
        } else {
            None
        }
    }
}

static NEXT_KEYSTROKE: Mutex<Option<Instant>> = Mutex::new(None);

/// Waits until the app has had its time since the last character or key press,
/// and books `gap` for this one. Voice typing rewrites a phrase with Backspaces
/// and then the new text, and a letter sent right after a Backspace could get
/// lost ("working" as "rking").
fn wait_for_last_keystroke(gap: Duration) {
    let mut next = NEXT_KEYSTROKE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(left) = next.and_then(|at| at.checked_duration_since(Instant::now())) {
        std::thread::sleep(left);
    }
    *next = Some(Instant::now() + gap);
}

/// How long the app gets to read one typed character before the next. In
/// Notepad on Windows 11, up to 6 ms still garbled words and 12 ms dropped a
/// letter; 16 ms was clean. It can't grow much: see the test below.
const BETWEEN_CHARACTERS: Duration = Duration::from_millis(16);
/// A key press takes the app longer than a character: Notepad on Windows 11 still
/// lost a letter now and then after 16 ms, here after Backspace or Enter.
const AFTER_KEY: Duration = Duration::from_millis(32);

/// The input events of each character in `text`, press and release together.
/// What the layout has a key for is typed with that key: Notepad on Windows 11
/// could still turn fast dictation into the wrong letters ("or not" as "tttttt")
/// when every letter came as a Unicode packet. The rest still comes as one.
fn keystrokes(text: &str, layout: Option<(HKL, bool)>) -> Vec<Vec<INPUT>> {
    let mut keystrokes = Vec::with_capacity(text.len());
    for ch in text.chars() {
        if ch == '\r' {
            continue;
        }
        if ch == '\n' {
            keystrokes.push(vec![vk_input(VK_RETURN, false, false), vk_input(VK_RETURN, false, true)]);
            continue;
        }
        if let Some((vk, scan, shift)) = layout.and_then(|(layout, caps)| layout_key(ch, layout, caps)) {
            let mut keystroke = Vec::with_capacity(4);
            if shift {
                keystroke.push(vk_input(VK_SHIFT, false, false));
            }
            keystroke.push(layout_key_input(vk, scan, false));
            keystroke.push(layout_key_input(vk, scan, true));
            if shift {
                keystroke.push(vk_input(VK_SHIFT, false, true));
            }
            keystrokes.push(keystroke);
            continue;
        }
        let mut buf = [0u16; 2];
        let units = ch.encode_utf16(&mut buf);
        let mut keystroke = Vec::with_capacity(units.len() * 2);
        for &unit in units.iter() {
            keystroke.push(unicode_input(unit, false));
        }
        for &unit in units.iter().rev() {
            keystroke.push(unicode_input(unit, true));
        }
        keystrokes.push(keystroke);
    }
    keystrokes
}

/// Resolves a protocol key or shortcut name into `(VIRTUAL_KEY, is_extended, extra_mods)`.
fn resolve_key(key: &str) -> Option<(VIRTUAL_KEY, bool, &'static [KeyMod])> {
    const CTRL: &[KeyMod] = &[KeyMod::Ctrl];
    const WIN: &[KeyMod] = &[KeyMod::Win];
    const NONE: &[KeyMod] = &[];

    Some(match key {
        "copy" => (VK_C, false, CTRL),
        "paste" => (VK_V, false, CTRL),
        "cut" => (VK_X, false, CTRL),
        "undo" => (VK_Z, false, CTRL),
        "redo" => (VK_Y, false, CTRL),
        "select_all" => (VK_A, false, CTRL),
        "task_view" => (VK_TAB, false, WIN),
        "win" | "meta" => (VK_LWIN, true, NONE),
        "enter" => (VK_RETURN, false, NONE),
        "backspace" => (VK_BACK, false, NONE),
        "tab" => (VK_TAB, false, NONE),
        "escape" => (VK_ESCAPE, false, NONE),
        "space" => (VK_SPACE, false, NONE),
        "delete" => (VK_DELETE, true, NONE),
        "insert" => (VK_INSERT, true, NONE),
        "up" => (VK_UP, true, NONE),
        "down" => (VK_DOWN, true, NONE),
        "left" => (VK_LEFT, true, NONE),
        "right" => (VK_RIGHT, true, NONE),
        "home" => (VK_HOME, true, NONE),
        "end" => (VK_END, true, NONE),
        "page_up" => (VK_PRIOR, true, NONE),
        "page_down" => (VK_NEXT, true, NONE),
        "f1" => (VK_F1, false, NONE),
        "f2" => (VIRTUAL_KEY(VK_F1.0 + 1), false, NONE),
        "f3" => (VIRTUAL_KEY(VK_F1.0 + 2), false, NONE),
        "f4" => (VIRTUAL_KEY(VK_F1.0 + 3), false, NONE),
        "f5" => (VK_F5, false, NONE),
        "f6" => (VIRTUAL_KEY(VK_F1.0 + 5), false, NONE),
        "f7" => (VIRTUAL_KEY(VK_F1.0 + 6), false, NONE),
        "f8" => (VIRTUAL_KEY(VK_F1.0 + 7), false, NONE),
        "f9" => (VIRTUAL_KEY(VK_F1.0 + 8), false, NONE),
        "f10" => (VIRTUAL_KEY(VK_F1.0 + 9), false, NONE),
        "f11" => (VIRTUAL_KEY(VK_F1.0 + 10), false, NONE),
        "f12" => (VIRTUAL_KEY(VK_F1.0 + 11), false, NONE),
        "volume_up" => (VK_VOLUME_UP, true, NONE),
        "volume_down" => (VK_VOLUME_DOWN, true, NONE),
        "volume_mute" => (VK_VOLUME_MUTE, true, NONE),
        "print_screen" => (VK_SNAPSHOT, true, NONE),
        "play_pause" | "media_play_pause" => (VK_MEDIA_PLAY_PAUSE, true, NONE),
        "next_track" | "media_next" => (VK_MEDIA_NEXT_TRACK, true, NONE),
        "prev_track" | "media_previous" => (VK_MEDIA_PREV_TRACK, true, NONE),
        s if s.len() == 1 => {
            let b = s.as_bytes()[0];
            if b.is_ascii_lowercase() {
                (VIRTUAL_KEY(u16::from(b - b'a' + b'A')), false, NONE)
            } else if b.is_ascii_digit() {
                (VIRTUAL_KEY(u16::from(b)), false, NONE)
            } else {
                return None;
            }
        }
        _ => return None,
    })
}

fn mod_vk(m: KeyMod) -> (VIRTUAL_KEY, bool) {
    match m {
        KeyMod::Ctrl => (VK_CONTROL, false),
        KeyMod::Alt => (VK_MENU, false),
        KeyMod::Shift => (VK_SHIFT, false),
        KeyMod::Win => (VK_LWIN, true),
    }
}

/// How long the Windows key stays down when it's pressed on its own: about as
/// long as a quick tap by hand.
const WIN_TAP: Duration = Duration::from_millis(50);

/// The Windows key going down and up, as a keyboard sends it: with its scan code.
fn win_tap() -> [INPUT; 2] {
    [false, true].map(|up| {
        let mut input = layout_key_input(VK_LWIN, 0x5B, up);
        // SAFETY: `layout_key_input` makes a keyboard event.
        unsafe { input.Anonymous.ki.dwFlags |= KEYEVENTF_EXTENDEDKEY };
        input
    })
}

/// Presses the Windows key on its own, which opens Start: down, a moment, and up,
/// since a press that's let go in the same instant may not open it (#1807). Nothing
/// is typed here meanwhile: with another key in between it's a shortcut to Windows.
fn tap_win() {
    let [down, up] = win_tap();
    wait_for_last_keystroke(WIN_TAP + AFTER_KEY);
    send_inputs(&[down]);
    std::thread::sleep(WIN_TAP);
    send_inputs(&[up]);
}

/// Presses a named key or shortcut with optional modifiers.
pub fn press_key(key: &str, mods: &[KeyMod]) {
    if key == "lock" {
        let _ = crate::links::power(PowerAction::Lock);
        return;
    }
    if matches!(key, "win" | "meta") && mods.is_empty() {
        return tap_win();
    }
    // A sign is where this keyboard has it, with the Shift or AltGr it takes.
    let sign = nectarlink_core::remote_keys::SIGNS.contains(&key).then(|| held_key(key)).flatten();
    let (presses, preset_mods) = if let Some(sign) = sign {
        let mut presses = sign.press();
        presses.push(sign.release());
        (presses, &[][..])
    } else if let Some((vk, extended, preset_mods)) = resolve_key(key) {
        (vec![vk_input(vk, extended, false), vk_input(vk, extended, true)], preset_mods)
    } else {
        return;
    };
    let mut all_mods: Vec<KeyMod> = Vec::with_capacity(4);
    for &m in preset_mods.iter().chain(mods.iter()) {
        if !all_mods.contains(&m) {
            all_mods.push(m);
        }
    }
    let mut inputs = Vec::with_capacity(all_mods.len() * 2 + presses.len());
    for &m in &all_mods {
        let (mvk, mext) = mod_vk(m);
        inputs.push(vk_input(mvk, mext, false));
    }
    inputs.extend(presses);
    for &m in all_mods.iter().rev() {
        let (mvk, mext) = mod_vk(m);
        inputs.push(vk_input(mvk, mext, true));
    }
    wait_for_last_keystroke(AFTER_KEY);
    send_inputs(&inputs);
}

/// Presses the key at `at` (`key_positions`) with `mods` held, and the right
/// Alt too with `altgr`: as if it were pressed on this PC's own keyboard, so
/// the window typed into makes of it what its language and input method do
/// (#1450). All of it is let go again at once.
pub fn press_position(at: u16, mods: &[KeyMod], altgr: bool) {
    let inputs = position_inputs(at, mods, altgr, speaks(foreground_layout(), KOREAN));
    wait_for_last_keystroke(BETWEEN_CHARACTERS);
    let was_on = caps_lock_on();
    send_inputs(&inputs);
    if at == key_positions::CAPS_LOCK {
        let _ = caps_lock_after(was_on);
    }
}

/// Presses a modifier with nothing else, or with one other (`mods`), which
/// switches the language. One on its own only where this PC's language does
/// something with it: elsewhere it might open a menu.
pub fn press_alone(at: u16, mods: &[KeyMod]) {
    if !mods.is_empty() || means_something_alone(at, foreground_layout()) {
        press_position(at, mods, false);
    }
}

/// Whether Caps Lock is on; `None` when it can't be known.
pub fn caps_lock_on() -> Option<bool> {
    // SAFETY: a plain query of the keyboard's state; the low bit is "on".
    Some(unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) } & 1 != 0)
}

/// How Caps Lock is after a press of it, which can take a moment to show here.
/// It blocks for that moment, so it's for the thread that types.
fn caps_lock_after(was_on: Option<bool>) -> Option<bool> {
    const LONGEST: Duration = Duration::from_millis(40);
    const EVERY: Duration = Duration::from_millis(4);
    let pressed = Instant::now();
    crate::pointer_flow::settled(was_on, caps_lock_on, || {
        let more = pressed.elapsed() < LONGEST;
        if more {
            std::thread::sleep(EVERY);
        }
        more
    })
}

/// Turns Caps Lock over, whatever the language makes of its key.
pub fn press_caps_lock() {
    wait_for_last_keystroke(BETWEEN_CHARACTERS);
    let was_on = caps_lock_on();
    let tap = |vk: VIRTUAL_KEY, scan: u16| {
        send_inputs(&[layout_key_input(vk, scan, false), layout_key_input(vk, scan, true)]);
    };
    tap(VK_CAPITAL, key_positions::CAPS_LOCK);
    // "Press the Shift key" is what turns it off, for who chose that.
    if caps_lock_after(was_on) == Some(true) && was_on == Some(true) {
        tap(VK_SHIFT, key_positions::LEFT_SHIFT);
        let _ = caps_lock_after(was_on);
    }
}

/// Windows' numbers for the languages whose input methods take modifiers
/// pressed on their own.
const CHINESE: usize = 0x04;
const JAPANESE: usize = 0x11;
const KOREAN: usize = 0x12;

/// Whether `layout` is one of `language`, wherever it's spoken.
fn speaks(layout: HKL, language: usize) -> bool {
    // The low word is the language's ID, its low ten bits without the country.
    layout.0 as usize & 0x3FF == language
}

/// Whether the modifier at `at` does something on its own with `layout`: Shift
/// and Ctrl for an input method, and the right ones where they're the Hangul
/// and Hanja keys.
fn means_something_alone(at: u16, layout: HKL) -> bool {
    let has_input_method = [CHINESE, JAPANESE, KOREAN].iter().any(|&l| speaks(layout, l));
    match at {
        key_positions::LEFT_SHIFT | key_positions::RIGHT_SHIFT | key_positions::LEFT_CTRL => has_input_method,
        key_positions::RIGHT_ALT | key_positions::RIGHT_CTRL => {
            // SAFETY: a plain query about a keyboard layout.
            let vk = unsafe { MapVirtualKeyExW(u32::from(at), MAPVK_VSC_TO_VK_EX, Some(layout)) };
            [VK_HANGUL, VK_HANJA].iter().any(|key| u32::from(key.0) == vk)
        }
        _ => false,
    }
}

/// The input events of [`press_position`], for a `korean` window or another.
fn position_inputs(at: u16, mods: &[KeyMod], altgr: bool, korean: bool) -> Vec<INPUT> {
    let held: Vec<u16> = mods
        .iter()
        .map(|&m| match m {
            KeyMod::Ctrl => key_positions::LEFT_CTRL,
            KeyMod::Alt => key_positions::LEFT_ALT,
            KeyMod::Shift => key_positions::LEFT_SHIFT,
            KeyMod::Win => key_positions::EXTENDED | 0x5B,
        })
        // Windows holds Ctrl with it by itself where it's AltGr.
        .chain(altgr.then_some(key_positions::RIGHT_ALT))
        .collect();
    let mut inputs = Vec::with_capacity(held.len() * 2 + 2);
    inputs.extend(held.iter().map(|&at| position_input(at, false, korean)));
    inputs.push(position_input(at, false, korean));
    inputs.push(position_input(at, true, korean));
    inputs.extend(held.iter().rev().map(|&at| position_input(at, true, korean)));
    inputs
}

/// The key at `at` going down or up. Windows finds out which key that is for
/// the window typed into; not so on the number pad, which would go by this
/// PC's Num Lock, and for the keys only Korean keyboards have.
fn position_input(at: u16, up: bool, korean: bool) -> INPUT {
    let key = match at {
        key_positions::PAD_POINT => Some(VK_DECIMAL),
        0x71 | 0xF1 if korean => Some(VK_HANJA),
        0x72 | 0xF2 if korean => Some(VK_HANGUL),
        _ => key_positions::pad_digit(at).map(|digit| VIRTUAL_KEY(VK_NUMPAD0.0 + u16::from(digit))),
    };
    if let Some(vk) = key {
        return layout_key_input(vk, at, up);
    }
    let mut flags = KEYEVENTF_SCANCODE;
    if at & 0xFF00 == key_positions::EXTENDED {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: at & 0xFF, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

/// Presses the PC's volume keys, as its own keyboard would, so Windows
/// changes the volume and shows its pop-up (#643). False when Windows took
/// none of them.
pub fn press_volume_keys(keys: &[crate::volume_keys::VolumeKey]) -> bool {
    use crate::volume_keys::VolumeKey;
    let inputs: Vec<INPUT> = keys
        .iter()
        .flat_map(|key| {
            let vk = match key {
                VolumeKey::Up => VK_VOLUME_UP,
                VolumeKey::Down => VK_VOLUME_DOWN,
                VolumeKey::Mute => VK_VOLUME_MUTE,
            };
            [vk_input(vk, true, false), vk_input(vk, true, true)]
        })
        .collect();
    if inputs.is_empty() {
        return false;
    }
    let inputs = marked(&inputs);
    // SAFETY: `inputs` is a valid slice of `INPUT` structs.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

/// Executes a presentation slide action.
pub fn slide(action: SlideAction) {
    let (vk, extended) = match action {
        SlideAction::Next => (VK_NEXT, true),
        SlideAction::Previous => (VK_PRIOR, true),
        SlideAction::Start => (VK_F5, false),
        SlideAction::Stop => (VK_ESCAPE, false),
        SlideAction::Black => (VK_B, false),
    };
    send_inputs(&[vk_input(vk, extended, false), vk_input(vk, extended, true)]);
}

#[repr(C)]
struct LastInputInfo {
    cb_size: u32,
    dw_time: u32,
}

unsafe extern "system" {
    fn GetLastInputInfo(plii: *mut LastInputInfo) -> i32;
    fn GetTickCount() -> u32;
}

/// Whether the user has moved the mouse or pressed a key on this PC within the
/// last `max_idle_ms` milliseconds; `None` when Windows doesn't say.
pub fn user_active_within_ms(max_idle_ms: u32) -> Option<bool> {
    let mut info = LastInputInfo { cb_size: std::mem::size_of::<LastInputInfo>() as u32, dw_time: 0 };
    let ok = unsafe { GetLastInputInfo(&mut info) };
    if ok == 0 {
        return None;
    }
    let now = unsafe { GetTickCount() };
    Some(now.wrapping_sub(info.dw_time) <= max_idle_ms)
}

/// Whether the app switcher is open (Alt held) from a three-finger swipe, and
/// when the phone last moved it.
static SWITCHER: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// How long Alt stays held without word from the phone, in case it left mid-swipe.
const SWITCHER_IDLE: Duration = Duration::from_secs(8);

/// A touchpad gesture from the phone, done as Windows' own touchpad does it.
pub fn gesture(gesture: nectarlink_core::TouchGesture) {
    use nectarlink_core::TouchGesture as G;
    let key = |c: u8| VIRTUAL_KEY(u16::from(c));
    match gesture {
        G::Search => combo(&[VK_LWIN], key(b'S')),
        G::TaskView => combo(&[VK_LWIN], VK_TAB),
        G::ShowDesktop => combo(&[VK_LWIN], key(b'D')),
        // Windows 11 opens notifications with Win+N; 10's Action Center is Win+A.
        G::Notifications => combo(&[VK_LWIN], key(if windows_11() { b'N' } else { b'A' })),
        G::DesktopNext => combo(&[VK_CONTROL, VK_LWIN], VK_RIGHT),
        G::DesktopPrevious => combo(&[VK_CONTROL, VK_LWIN], VK_LEFT),
        G::ZoomIn | G::ZoomOut => {
            let notch = if gesture == G::ZoomIn { WHEEL_DELTA as i32 } else { -(WHEEL_DELTA as i32) };
            send_inputs(&[
                vk_input(VK_CONTROL, false, false),
                mouse_input(0, 0, notch, MOUSEEVENTF_WHEEL),
                vk_input(VK_CONTROL, false, true),
            ]);
        }
        G::SwitcherNext | G::SwitcherPrevious => {
            let opening = {
                let mut open = SWITCHER.lock().unwrap_or_else(|e| e.into_inner());
                let opening = open.is_none();
                *open = Some(std::time::Instant::now());
                opening
            };
            let mut inputs = Vec::with_capacity(5);
            if opening {
                inputs.push(vk_input(VK_MENU, false, false));
            }
            let back = gesture == G::SwitcherPrevious;
            if back {
                inputs.push(vk_input(VK_SHIFT, false, false));
            }
            inputs.push(vk_input(VK_TAB, false, false));
            inputs.push(vk_input(VK_TAB, false, true));
            if back {
                inputs.push(vk_input(VK_SHIFT, false, true));
            }
            send_inputs(&inputs);
            if opening {
                let watching = nectarlink_core::threads::spawn("switcher-idle", || {
                    loop {
                        std::thread::sleep(Duration::from_millis(500));
                        let idle = SWITCHER
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .is_some_and(|at| at.elapsed() >= SWITCHER_IDLE);
                        let open = SWITCHER.lock().unwrap_or_else(|e| e.into_inner()).is_some();
                        if !open {
                            return;
                        }
                        if idle {
                            close_switcher();
                            return;
                        }
                    }
                });
                if watching.is_none() {
                    // Nothing would let go of Alt once the swipe goes quiet.
                    close_switcher();
                }
            }
        }
        G::SwitcherDone => close_switcher(),
    }
}

/// Lets go of Alt if a three-finger swipe holds it: the app picked comes up.
pub fn close_switcher() {
    if SWITCHER.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() {
        send_inputs(&[vk_input(VK_MENU, false, true)]);
    }
}

/// Steps Windows' own Magnifier with its keys: Win+Plus starts it or zooms
/// in, Win+Minus zooms out, Win+Esc closes it (`crate::magnifier`'s fallback).
pub fn magnifier_keys(action: nectarlink_core::MagnifyAction) {
    use nectarlink_core::MagnifyAction;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_OEM_MINUS, VK_OEM_PLUS};
    let key = match action {
        MagnifyAction::In => VK_OEM_PLUS,
        MagnifyAction::Out => VK_OEM_MINUS,
        MagnifyAction::Off => VK_ESCAPE,
    };
    combo(&[VK_LWIN], key);
}

/// Presses `key` with `mods` held, then lets go of all in reverse.
fn combo(mods: &[VIRTUAL_KEY], key: VIRTUAL_KEY) {
    let extended = |vk: VIRTUAL_KEY| vk == VK_LWIN || vk == VK_LEFT || vk == VK_RIGHT;
    let mut inputs = Vec::with_capacity(mods.len() * 2 + 2);
    for &m in mods {
        inputs.push(vk_input(m, extended(m), false));
    }
    inputs.push(vk_input(key, extended(key), false));
    inputs.push(vk_input(key, extended(key), true));
    for &m in mods.iter().rev() {
        inputs.push(vk_input(m, extended(m), true));
    }
    wait_for_last_keystroke(AFTER_KEY);
    send_inputs(&inputs);
}

/// Windows 11 (build 22000) or later.
fn windows_11() -> bool {
    use windows::{
        Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        core::w,
    };
    static IS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IS.get_or_init(|| {
        let mut buf = [0u16; 32];
        let mut len = std::mem::size_of_val(&buf) as u32;
        // SAFETY: the buffer and its size in bytes are passed together.
        let read = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
                w!("CurrentBuildNumber"),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut len),
            )
        };
        read.is_ok()
            && String::from_utf16_lossy(&buf)
                .trim_end_matches('\0')
                .trim()
                .parse::<u32>()
                .is_ok_and(|b| b >= 22000)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_lands_on_the_screen_shown() {
        // Two 1920x1080 screens side by side, the second one shown.
        let desktop = RECT { left: 0, top: 0, right: 3840, bottom: 1080 };
        let second = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        assert_eq!(on_desktop(second, desktop, 0.0, 0.0), (32776, 0));
        assert_eq!(on_desktop(second, desktop, 1.0, 1.0), (65535, 65535));
        // A screen to the left of the main one starts below zero.
        let desktop = RECT { left: -1280, top: 0, right: 1920, bottom: 1080 };
        let left = RECT { left: -1280, top: 0, right: 0, bottom: 1024 };
        assert_eq!(on_desktop(left, desktop, 0.0, 0.0), (0, 0));
        let (x, _) = on_desktop(left, desktop, 1.0, 0.5);
        assert!(x < 65535 * 1280 / 3200 + 1, "still on the left screen: {x}");
    }

    #[test]
    fn each_pixel_of_the_desktop_is_the_one_the_cursor_lands_on() {
        for size in [1, 1080, 1920, 4480, 7680, 16_384] {
            for pixel in 0..size {
                let sent = on_axis(pixel - 1280, -1280, size);
                // Windows takes the pixel this falls on, of 65536 or 65535.
                for whole in [65_536.0, 65_535.0] {
                    let landed = (f64::from(sent) * f64::from(size) / whole).floor() as i32;
                    assert_eq!(landed.min(size - 1), pixel, "of {size}");
                }
            }
        }
        assert_eq!(on_axis(9000, 0, 1920), on_axis(1919, 0, 1920), "never off the desktop");
    }

    #[test]
    fn each_keystroke_waits_out_the_last_ones_gap() {
        wait_for_last_keystroke(Duration::from_millis(40));
        let start = Instant::now();
        wait_for_last_keystroke(Duration::ZERO);
        assert!(start.elapsed() >= Duration::from_millis(30), "{:?}", start.elapsed());
    }

    #[test]
    fn the_longest_text_is_typed_before_the_phone_gives_up() {
        // The phone sends at most 256 bytes at a time and waits 5 s for the answer.
        assert!(BETWEEN_CHARACTERS * 256 < Duration::from_millis(4_500));
    }

    #[test]
    fn text_is_typed_one_character_at_a_time() {
        let sizes = |text: &str| keystrokes(text, None).iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(sizes("great"), [2, 2, 2, 2, 2]);
        // An emoji is two UTF-16 units, kept together; a line break is Enter.
        assert_eq!(sizes("a\u{1F600}"), [2, 4]);
        assert_eq!(sizes("a\r\nb"), [2, 2, 2]);
        assert!(keystrokes("", None).is_empty());
    }

    /// This thread's keyboard layout: US English on CI, any Latin layout on a PC.
    fn latin_layout() -> HKL {
        // SAFETY: a plain Win32 query.
        let layout = unsafe { GetKeyboardLayout(0) };
        assert!(layout_key('a', layout, false).is_some(), "these tests need a Latin keyboard layout");
        layout
    }

    fn key_of(input: &INPUT) -> (u16, bool, bool) {
        // SAFETY: every keystroke built here is a keyboard input.
        let ki = unsafe { input.Anonymous.ki };
        (ki.wVk.0, ki.dwFlags.contains(KEYEVENTF_UNICODE), ki.dwFlags.contains(KEYEVENTF_KEYUP))
    }

    #[test]
    fn what_the_layout_has_a_key_for_is_typed_with_that_key() {
        let latin = latin_layout();
        let key = |ch, caps| layout_key(ch, latin, caps).map(|(vk, _, shift)| (vk, shift));
        assert_eq!(key('a', false), Some((VK_A, false)));
        assert_eq!(key('A', false), Some((VK_A, true)));
        assert_eq!(key(' ', false), Some((VK_SPACE, false)));
        // Caps Lock on: a capital without Shift, a small letter with it.
        assert_eq!(key('A', true), Some((VK_A, false)));
        assert_eq!(key('a', true), Some((VK_A, true)));
        assert!(layout_key('a', latin, false).is_some_and(|(_, scan, _)| scan == 0x1E));
        // Not on the layout, or not a key at all: the Unicode way.
        for ch in ['я', 'म', '\u{1F600}', '\t'] {
            assert_eq!(layout_key(ch, latin, false), None, "{ch:?}");
        }
    }

    #[test]
    fn a_mixed_sentence_uses_keys_where_it_can() {
        let strokes = keystrokes("Hi я", Some((latin_layout(), false)));
        let keys: Vec<Vec<(u16, bool, bool)>> =
            strokes.iter().map(|k| k.iter().map(key_of).collect()).collect();
        let shift = VK_SHIFT.0;
        let (h, i, space) = (u16::from(b'H'), u16::from(b'I'), VK_SPACE.0);
        assert_eq!(
            keys[0],
            [(shift, false, false), (h, false, false), (h, false, true), (shift, false, true)]
        );
        assert_eq!(keys[1], [(i, false, false), (i, false, true)]);
        assert_eq!(keys[2], [(space, false, false), (space, false, true)]);
        assert_eq!(keys[3], [(0, true, false), (0, true, true)]);
        // No layout (an input method is on): every letter the Unicode way, as before.
        assert!(keystrokes("Hi", None).iter().flatten().all(|input| key_of(input).1));
    }

    /// Voice typing's pattern in Notepad, as fast as the phone sends it: words, then
    /// Backspaces and the rewritten phrase. Needs a desktop, so not on CI; run with
    /// `--ignored` while Notepad has focus on an empty file, and compare the lines.
    ///
    /// `NL_UNPACED=old` or `=new` sends every letter and Backspace at once with no
    /// gaps, the old Unicode way or with the layout's keys, to compare the two.
    #[test]
    #[ignore = "types into the focused window"]
    fn rewrite_in_notepad() {
        // `old` or `new`, optionally with a gap in milliseconds: `new:4`.
        let unpaced = std::env::var("NL_UNPACED").ok();
        let gap = unpaced
            .as_deref()
            .and_then(|mode| mode.split_once(':'))
            .and_then(|(_, ms)| ms.parse().ok())
            .map_or(Duration::ZERO, Duration::from_millis);
        let typing = |text: &str| match unpaced.as_deref() {
            Some(mode) => {
                let layout = if mode.starts_with("new") { typing_layout() } else { None };
                for keystroke in keystrokes(text, layout) {
                    send_inputs(&keystroke);
                    std::thread::sleep(gap);
                }
            }
            None => type_text(text),
        };
        let backspaces = |count: usize| {
            for _ in 0..count {
                match unpaced {
                    Some(_) => {
                        send_inputs(&[vk_input(VK_BACK, false, false), vk_input(VK_BACK, false, true)]);
                        std::thread::sleep(gap);
                    }
                    None => press_key("backspace", &[]),
                }
            }
        };
        for _ in 0..40 {
            assert!(focused_title().contains("nl-type-test"), "focus moved: {}", focused_title());
            typing("trying to check whether it");
            backspaces(2);
            typing("that's w");
            backspaces(1);
            typing("working or");
            backspaces(3);
            typing(" or not Great");
            backspaces(5);
            typing("great but again\n");
            std::thread::sleep(Duration::from_millis(150));
        }
        std::thread::sleep(Duration::from_millis(500));
        assert!(focused_title().contains("nl-type-test"), "focus moved: {}", focused_title());
        press_key("s", &[KeyMod::Ctrl]);
    }

    fn focused_title() -> String {
        use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;
        let mut title = [0u16; 256];
        // SAFETY: a plain Win32 query into a local buffer.
        let len = unsafe { GetWindowTextW(GetForegroundWindow(), &mut title) };
        String::from_utf16_lossy(&title[..len.max(0) as usize])
    }

    #[test]
    fn resolves_named_keys_and_shortcuts() {
        for key in ["win", "meta"] {
            assert_eq!(resolve_key(key), Some((VK_LWIN, true, &[][..])));
        }
        assert_eq!(resolve_key("enter"), Some((VK_RETURN, false, &[][..])));
        assert_eq!(resolve_key("up"), Some((VK_UP, true, &[][..])));
        assert_eq!(resolve_key("copy"), Some((VK_C, false, &[KeyMod::Ctrl][..])));
        assert_eq!(resolve_key("paste"), Some((VK_V, false, &[KeyMod::Ctrl][..])));
        assert_eq!(resolve_key("task_view"), Some((VK_TAB, false, &[KeyMod::Win][..])));
        assert_eq!(resolve_key("a"), Some((VK_A, false, &[][..])));
        assert_eq!(resolve_key("f5"), Some((VK_F5, false, &[][..])));
        assert!(resolve_key("unknown_key").is_none());
    }

    /// A key event as sent: virtual key, scan code, extended, up.
    fn event(input: &INPUT) -> (u16, u16, bool, bool) {
        // SAFETY: a keyboard input, as every one made here.
        let ki = unsafe { input.Anonymous.ki };
        assert_ne!(ki.dwFlags.contains(KEYEVENTF_SCANCODE), ki.wVk.0 != 0, "by one or the other");
        let is = |flag| ki.dwFlags.contains(flag);
        (ki.wVk.0, ki.wScan, is(KEYEVENTF_EXTENDEDKEY), is(KEYEVENTF_KEYUP))
    }

    #[test]
    fn the_windows_key_alone_goes_as_a_keyboard_sends_it() {
        assert_eq!(
            win_tap().each_ref().map(event),
            [(VK_LWIN.0, 0x5B, true, false), (VK_LWIN.0, 0x5B, true, true)]
        );
    }

    /// Whether Start opens for the Windows key as it was sent before #1807 (no scan code, down
    /// and up at once), for each of the two differences alone, and as it's sent now. Needs a
    /// desktop with a taskbar that nobody uses meanwhile. Run it alone, with `--ignored --nocapture`.
    #[test]
    #[ignore = "opens the Start menu"]
    fn the_windows_key_alone_opens_start() {
        use windows::Win32::{
            System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            UI::Shell::{AppVisibility, IAppVisibility},
        };
        // SAFETY: COM for this test's own thread, which ends with it.
        let shell: IAppVisibility = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&AppVisibility, None, CLSCTX_ALL).expect("the shell says what's shown")
        };
        // SAFETY: a plain query.
        let is_open = || unsafe { shell.IsLauncherVisible() }.is_ok_and(|open| open.as_bool());
        let becomes = |open: bool| {
            let until = Instant::now() + Duration::from_secs(5);
            while is_open() != open && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50));
            }
            is_open() == open
        };
        let opens = |name: &str, tap: &dyn Fn()| {
            assert!(becomes(false), "Start is open already");
            tap();
            let opened = becomes(true);
            println!("{name}: {}", if opened { "opens Start" } else { "nothing" });
            if opened {
                press_key("escape", &[]);
                assert!(becomes(false), "Escape closes it");
            }
            std::thread::sleep(Duration::from_secs(1));
            opened
        };
        let bare = || [vk_input(VK_LWIN, true, false), vk_input(VK_LWIN, true, true)];
        for _ in 0..3 {
            opens("no scan code, at once (before)", &|| send_inputs(&bare()));
            opens("scan code, at once", &|| send_inputs(&win_tap()));
            opens("no scan code, held for a moment", &|| {
                let [down, up] = bare();
                send_inputs(&[down]);
                std::thread::sleep(WIN_TAP);
                send_inputs(&[up]);
            });
            assert!(opens("as it's sent now", &|| press_key("win", &[])));
        }
    }

    #[test]
    fn a_key_is_pressed_by_its_place_and_let_go_at_once() {
        let events = |at, mods: &[KeyMod], altgr, korean| -> Vec<_> {
            position_inputs(at, mods, altgr, korean).iter().map(event).collect()
        };
        // Q, whatever is on it here.
        assert_eq!(events(0x10, &[], false, false), [(0, 0x10, false, false), (0, 0x10, false, true)]);
        // Shift and AltGr around it, in and out in turn.
        assert_eq!(
            events(0x10, &[KeyMod::Shift], true, false),
            [
                (0, 0x2A, false, false),
                (0, 0x38, true, false),
                (0, 0x10, false, false),
                (0, 0x10, false, true),
                (0, 0x38, true, true),
                (0, 0x2A, false, true),
            ]
        );
        // The number pad types digits, however Num Lock is here; its slash is extended.
        assert_eq!(events(0x47, &[], false, false)[0], (VK_NUMPAD0.0 + 7, 0x47, false, false));
        assert_eq!(events(0x52, &[], false, false)[1], (VK_NUMPAD0.0, 0x52, false, true));
        assert_eq!(events(key_positions::PAD_POINT, &[], false, false)[0].0, VK_DECIMAL.0);
        assert_eq!(events(0xE035, &[], false, false)[0], (0, 0x35, true, false));
        assert_eq!(events(0xF2, &[], false, true)[0].0, VK_HANGUL.0);
        assert_eq!(events(0x72, &[], false, false)[0], (0, 0x72, false, false), "Kana on a Japanese one");
        // Alt+Shift, the language switch.
        assert_eq!(
            events(key_positions::LEFT_SHIFT, &[KeyMod::Alt], false, false),
            [
                (0, 0x38, false, false),
                (0, 0x2A, false, false),
                (0, 0x2A, false, true),
                (0, 0x38, false, true)
            ]
        );
    }

    #[test]
    fn a_modifier_alone_is_pressed_only_where_the_language_uses_it() {
        let layout = |id: usize| HKL(id as *mut core::ffi::c_void);
        let (english, chinese, taiwan) = (layout(0x0409_0409), layout(0x0804_0804), layout(0x0404_0404));
        for at in [key_positions::LEFT_SHIFT, key_positions::RIGHT_SHIFT, key_positions::LEFT_CTRL] {
            assert!(!means_something_alone(at, english), "{at:#x}");
            assert!(means_something_alone(at, chinese) && means_something_alone(at, taiwan), "{at:#x}");
        }
        assert!(!means_something_alone(key_positions::LEFT_ALT, chinese));
        // The right Alt is an Alt here, and would open a menu.
        assert!(!means_something_alone(key_positions::RIGHT_ALT, latin_layout()));
    }

    #[test]
    fn a_click_is_the_primary_button_whichever_that_is() {
        assert_eq!(button_flags(MouseButton::Left, false), (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP));
        assert_eq!(button_flags(MouseButton::Left, true), (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP));
        assert_eq!(button_flags(MouseButton::Right, true), (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP));
        assert_eq!(button_flags(MouseButton::Middle, true), button_flags(MouseButton::Middle, false));
    }

    #[test]
    fn mirror_touch_splits_move_from_button_events() {
        let mouse_of = |input: &INPUT| {
            // SAFETY: every input built by `mirror_touch_inputs` is a mouse input.
            let mi = unsafe { input.Anonymous.mi };
            (mi.dx, mi.dy, mi.dwFlags)
        };
        let desk = MOUSEEVENTF_VIRTUALDESK;
        let move_flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | desk;

        let down = mirror_touch_inputs(TouchAction::Down, 1234, 5678, desk, MOUSEEVENTF_LEFTDOWN);
        assert_eq!(down.len(), 2);
        assert_eq!(mouse_of(&down[0]), (1234, 5678, move_flags));
        assert_eq!(mouse_of(&down[1]), (0, 0, MOUSEEVENTF_LEFTDOWN));

        let mv = mirror_touch_inputs(TouchAction::Move, 1234, 5678, desk, MOUSEEVENTF_LEFTUP);
        assert_eq!(mv.len(), 1);
        assert_eq!(mouse_of(&mv[0]), (1234, 5678, move_flags));

        let up = mirror_touch_inputs(TouchAction::Up, 1234, 5678, desk, MOUSEEVENTF_LEFTUP);
        assert_eq!(up.len(), 2);
        assert_eq!(mouse_of(&up[0]), (1234, 5678, move_flags));
        assert_eq!(mouse_of(&up[1]), (0, 0, MOUSEEVENTF_LEFTUP));
    }
}
