// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! macOS activity detection and synthetic mouse/keyboard input via CoreGraphics
//! (`docs/protocol/mirror.md` §4.1, `docs/protocol/remote.md`).
//!
//! Pure tables and state machines live in [`crate::mac_input`] so they compile
//! and are tested on every OS. Every injecting entry point is a no-op (logged
//! once at debug) when Accessibility permission is not already granted, and
//! never triggers a system permission prompt.

use std::{
    ffi::{c_ulong, c_void},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use nectarlink_core::{ButtonAction, KeyMod, MouseButton, PowerAction, SlideAction, TouchAction};

use crate::mac_input::{
    CLICK_GAP, EVENT_LEFT_MOUSE_DOWN, EVENT_OTHER_MOUSE_DOWN, EVENT_RIGHT_MOUSE_DOWN,
    EVENT_SOURCE_COMBINED_SESSION, EVENT_SOURCE_HID_SYSTEM, FIELD_MOUSE_CLICK_STATE, FIELD_MOUSE_DELTA_X,
    FIELD_MOUSE_DELTA_Y, FIELD_MOUSE_EVENT_NUMBER, FLAG_COMMAND, HID_EVENT_TAP, InputState, KeyAction,
    KeyLayout, Rect, SCROLL_UNIT_LINE, TextSegment, VK_RETURN, active_within_ms, button_event_type,
    clamp_to_displays, display_size_points, motion_event_type, normalized_on_rect, presses_need_numbers,
    resolve_key, slide_key, split_text_chunks, tap_strokes,
};
use crate::pointer_desk::Screen;

mod held;

pub use held::*;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct CGPoint {
    pub(super) x: f64,
    pub(super) y: f64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

const _: () = {
    assert!(std::mem::size_of::<CGPoint>() == 16);
    assert!(std::mem::size_of::<CGSize>() == 16);
    assert!(std::mem::size_of::<CGRect>() == 32);
};

fn to_rect(r: CGRect) -> Rect {
    Rect { x: r.origin.x, y: r.origin.y, width: r.size.width, height: r.size.height }
}

#[allow(unsafe_code)]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    // This read-only CoreGraphics function accepts value arguments and has no
    // pointer or thread preconditions. It does not request Accessibility access.
    safe fn CGEventSourceSecondsSinceLastEventType(state_id: i32, event_type: u32) -> f64;
    // As above: a number macOS keeps, read by value.
    safe fn CGEventSourceCounterForEventType(state_id: i32, event_type: u32) -> u32;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayIsAsleep(display: u32) -> u32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGGetActiveDisplayList(max_displays: u32, active_displays: *mut u32, display_count: *mut u32) -> i32;
    fn CGEventSourceCreate(state_id: i32) -> *mut c_void;
    fn CGEventSourceSetLocalEventsSuppressionInterval(source: *const c_void, seconds: f64);
    fn CGEventCreate(source: *const c_void) -> *mut c_void;
    fn CGEventGetLocation(event: *const c_void) -> CGPoint;
    fn CGEventCreateMouseEvent(
        source: *const c_void,
        mouse_type: u32,
        mouse_cursor_position: CGPoint,
        mouse_button: u32,
    ) -> *mut c_void;
    fn CGEventCreateScrollWheelEvent2(
        source: *const c_void,
        units: u32,
        wheel_count: u32,
        wheel1: i32,
        wheel2: i32,
        wheel3: i32,
    ) -> *mut c_void;
    fn CGEventCreateKeyboardEvent(source: *const c_void, virtual_key: u16, key_down: bool) -> *mut c_void;
    fn CGEventKeyboardSetUnicodeString(
        event: *mut c_void,
        string_length: c_ulong,
        unicode_string: *const u16,
    );
    fn CGEventSetFlags(event: *mut c_void, flags: u64);
    fn CGEventGetFlags(event: *const c_void) -> u64;
    fn CGEventSetIntegerValueField(event: *mut c_void, field: u32, value: i64);
    fn CGEventPost(tap: u32, event: *mut c_void);
}

#[allow(unsafe_code)]
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    /// Read-only Accessibility trust check; never opens a permission prompt.
    fn AXIsProcessTrusted() -> u8;
}

#[allow(unsafe_code)]
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: *const c_void);
}

#[allow(unsafe_code)]
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(kind: *const c_void, level: u32, name: *const c_void, id: *mut u32)
    -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
    fn IOPMAssertionDeclareUserActivity(name: *const c_void, user_type: u32, id: *mut u32) -> i32;
}

struct EventSource(*mut c_void);

// SAFETY: Access to the underlying `CGEventSourceRef` is serialized by `EVENT_SOURCE`.
#[allow(unsafe_code)]
unsafe impl Send for EventSource {}

static EVENT_SOURCE: Mutex<Option<EventSource>> = Mutex::new(None);
static STATE: Mutex<InputState> = Mutex::new(InputState::new());
/// The Mac's keyboard layout, kept up to date by `mac_system.mm`.
static LAYOUT: Mutex<KeyLayout> = Mutex::new(KeyLayout::us());
static LOGGED_NO_ACCESSIBILITY: AtomicBool = AtomicBool::new(false);

fn layout() -> std::sync::MutexGuard<'static, KeyLayout> {
    LAYOUT.lock().unwrap_or_else(|e| e.into_inner())
}

/// What each key types now, from `nl_mac_system_watch`: at start, and each
/// time the user picks another input source.
///
/// # Safety
/// `units` points at `count` values that stay put during the call, or `count`
/// is 0.
#[allow(unsafe_code)]
pub(super) unsafe extern "C" fn layout_changed(units: *const u16, count: usize) {
    let units = if units.is_null() || count == 0 {
        &[][..]
    } else {
        // SAFETY: the caller's promise above.
        unsafe { std::slice::from_raw_parts(units, count) }
    };
    *layout() = KeyLayout::from_units(units);
}

/// Whether the main display is dark: the Mac sleeps, its lid is closed, or it woke
/// for a moment by itself (Power Nap) with nobody there.
#[allow(unsafe_code)]
pub fn display_asleep() -> bool {
    // SAFETY: both only read the display's state, from any thread.
    unsafe { CGDisplayIsAsleep(CGMainDisplayID()) != 0 }
}

/// Runs `f` with a shared `CGEventSourceRef` configured with zero local-event
/// suppression interval (or null if CoreGraphics fails to allocate one).
#[allow(unsafe_code)]
fn with_event_source<R>(f: impl FnOnce(*const c_void) -> R) -> R {
    let mut guard = EVENT_SOURCE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        // SAFETY: allocates a HID-system CGEventSource and disables the default
        // 0.25 s local-event suppression interval so back-to-back moves and
        // local hardware input aren't suppressed.
        let src = unsafe { CGEventSourceCreate(EVENT_SOURCE_HID_SYSTEM) };
        if !src.is_null() {
            // SAFETY: `src` is a live non-null CGEventSourceRef.
            unsafe { CGEventSourceSetLocalEventsSuppressionInterval(src.cast_const(), 0.0) };
            *guard = Some(EventSource(src));
        }
    }
    let ptr = guard.as_ref().map_or(std::ptr::null(), |s| s.0.cast_const());
    f(ptr)
}

/// Whether macOS Accessibility permission is already granted (without
/// triggering an OS permission dialog).
#[allow(unsafe_code)]
pub fn accessibility_granted() -> bool {
    // SAFETY: read-only system query with no preconditions.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Adds the modifiers phones have down to the mouse event `event`: a click or a scroll
/// with Command held is one with Command. One just let go of is taken out.
///
/// # Safety
/// `event` is a live CGEventRef.
#[allow(unsafe_code)]
unsafe fn add_held_flags(event: *mut c_void) {
    // SAFETY: this function's contract.
    unsafe {
        let made = CGEventGetFlags(event.cast_const());
        let flags = flags_for_mouse(made);
        if flags != made {
            CGEventSetFlags(event, flags);
        }
    }
}

/// Checks Accessibility permission before injecting input, logging once at debug
/// when permission has not been granted.
fn can_inject() -> bool {
    if accessibility_granted() {
        LOGGED_NO_ACCESSIBILITY.store(false, Ordering::Relaxed);
        return true;
    }
    if !LOGGED_NO_ACCESSIBILITY.swap(true, Ordering::Relaxed) {
        tracing::debug!("skipping macOS input injection: Accessibility permission not granted");
    }
    false
}

#[allow(unsafe_code)]
fn main_display_bounds() -> Option<Rect> {
    // SAFETY: read-only display query with no preconditions.
    let id = unsafe { CGMainDisplayID() };
    if id == 0 {
        return None;
    }
    // SAFETY: `id` is a valid non-null CGDirectDisplayID.
    Some(to_rect(unsafe { CGDisplayBounds(id) }))
}

/// Where a display is, in points.
#[allow(unsafe_code)]
pub(super) fn display_bounds(display: u32) -> Rect {
    // SAFETY: a read-only query; one that's gone has no size.
    to_rect(unsafe { CGDisplayBounds(display) })
}

/// Where the cursor is, in points.
pub(super) fn cursor_at() -> Option<(f64, f64)> {
    current_cursor_location().map(|at| (at.x, at.y))
}

/// (`x`, `y`), or the nearest point that's on a display.
pub(super) fn on_a_display(x: f64, y: f64) -> (f64, f64) {
    clamp_to_displays(x, y, &active_display_bounds())
}

#[allow(unsafe_code)]
fn active_display_bounds() -> Vec<Rect> {
    const MAX_DISPLAYS: usize = 32;
    let mut ids = [0u32; MAX_DISPLAYS];
    let mut count: u32 = 0;
    // SAFETY: `ids` has capacity MAX_DISPLAYS and `count` is a valid out-pointer.
    let err = unsafe { CGGetActiveDisplayList(MAX_DISPLAYS as u32, ids.as_mut_ptr(), &mut count) };
    if err == 0 && count > 0 {
        let n = (count as usize).min(MAX_DISPLAYS);
        let mut rects = Vec::with_capacity(n);
        for &id in &ids[..n] {
            if id != 0 {
                // SAFETY: `id` is an active CGDirectDisplayID from CGGetActiveDisplayList.
                rects.push(to_rect(unsafe { CGDisplayBounds(id) }));
            }
        }
        if !rects.is_empty() {
            return rects;
        }
    }
    main_display_bounds().into_iter().collect()
}

#[allow(unsafe_code)]
fn current_cursor_location() -> Option<CGPoint> {
    // SAFETY: `CGEventCreate(NULL)` allocates a dummy event carrying the current
    // cursor position; we null-check before reading and release it with `CFRelease`.
    unsafe {
        let ev = CGEventCreate(std::ptr::null());
        if ev.is_null() {
            return None;
        }
        let loc = CGEventGetLocation(ev.cast_const());
        CFRelease(ev.cast_const());
        (loc.x.is_finite() && loc.y.is_finite()).then_some(loc)
    }
}

/// How many presses of a mouse button macOS has counted since it started, for
/// the number of the next one. `None` where a click needs none.
fn presses_counted() -> Option<i64> {
    static NEEDED: LazyLock<bool> = LazyLock::new(|| presses_need_numbers(&super::os_version()));
    NEEDED.then(|| {
        [EVENT_LEFT_MOUSE_DOWN, EVENT_RIGHT_MOUSE_DOWN, EVENT_OTHER_MOUSE_DOWN]
            .map(|press| i64::from(CGEventSourceCounterForEventType(EVENT_SOURCE_HID_SYSTEM, press)))
            .iter()
            .sum()
    })
}

#[allow(unsafe_code)]
fn post_mouse_event(
    event_type: u32,
    button: u32,
    point: CGPoint,
    click_state: Option<i64>,
    number: Option<i64>,
    delta: Option<(i64, i64)>,
) {
    with_event_source(|source| {
        // SAFETY: `source` is null or a valid CGEventSourceRef serialized by `EVENT_SOURCE`;
        // the created CGEventRef is null-checked and released with `CFRelease`.
        unsafe {
            let ev = CGEventCreateMouseEvent(source, event_type, point, button);
            if ev.is_null() {
                return;
            }
            if let Some(clicks) = click_state {
                CGEventSetIntegerValueField(ev, FIELD_MOUSE_CLICK_STATE, clicks);
            }
            if let Some(number) = number {
                CGEventSetIntegerValueField(ev, FIELD_MOUSE_EVENT_NUMBER, number);
            }
            if let Some((dx, dy)) = delta {
                CGEventSetIntegerValueField(ev, FIELD_MOUSE_DELTA_X, dx);
                CGEventSetIntegerValueField(ev, FIELD_MOUSE_DELTA_Y, dy);
            }
            add_held_flags(ev);
            CGEventPost(HID_EVENT_TAP, ev);
            CFRelease(ev.cast_const());
        }
    });
}

/// Presses the key and lets go of it, with the modifiers in `flags` around it.
#[allow(unsafe_code)]
fn post_key(virtual_key: u16, flags: u64) -> bool {
    // A phone has it down: it stays so.
    if is_code_held(virtual_key) {
        return true;
    }
    with_event_source(|source| {
        // Read in here, where no other event comes between.
        let held = flags_held();
        note_let_go(flags & !held);
        let mut posted = true;
        for (code, down, flags) in tap_strokes(virtual_key, flags, held) {
            // SAFETY: `source` is null or a live CGEventSourceRef; the event is null-checked
            // and released.
            unsafe {
                let event = CGEventCreateKeyboardEvent(source, code, down);
                if event.is_null() {
                    // The rest goes all the same: what's down comes up.
                    posted = false;
                    continue;
                }
                CGEventSetFlags(event, flags);
                CGEventPost(HID_EVENT_TAP, event);
                CFRelease(event.cast_const());
            }
        }
        posted
    })
}

#[allow(unsafe_code)]
fn post_unicode_chunk(units: &[u16]) {
    if units.is_empty() {
        return;
    }
    with_event_source(|source| {
        // SAFETY: `units` is a live UTF-16 slice whose length fits in `c_ulong`;
        // both keyboard events are null-checked and released with `CFRelease`.
        unsafe {
            let down = CGEventCreateKeyboardEvent(source, 0, true);
            let up = CGEventCreateKeyboardEvent(source, 0, false);
            if down.is_null() || up.is_null() {
                if !down.is_null() {
                    CFRelease(down.cast_const());
                }
                if !up.is_null() {
                    CFRelease(up.cast_const());
                }
                return;
            }
            CGEventSetFlags(down, 0);
            CGEventSetFlags(up, 0);
            CGEventKeyboardSetUnicodeString(down, units.len() as c_ulong, units.as_ptr());
            CGEventKeyboardSetUnicodeString(up, units.len() as c_ulong, units.as_ptr());
            CGEventPost(HID_EVENT_TAP, down);
            CGEventPost(HID_EVENT_TAP, up);
            CFRelease(down.cast_const());
            CFRelease(up.cast_const());
        }
    });
}

/// The displays another PC's mouse moves over (D432, #1450), the main one
/// first, in points. A point is as large to the eye on each of them.
pub fn pointer_screens() -> Vec<Screen> {
    active_display_bounds()
        .into_iter()
        .filter_map(|bounds| {
            let (width, height) = display_size_points(bounds)?;
            Some(Screen::new(bounds.x.round() as i32, bounds.y.round() as i32, width, height, 1.0))
        })
        .collect()
}

/// Where the cursor is, in the same points.
pub fn pointer_at() -> Option<(i32, i32)> {
    cursor_at().map(|(x, y)| (x.round() as i32, y.round() as i32))
}

/// Puts the cursor on the point (`x`, `y`) of the displays' shared space (D432).
pub fn put_pointer_at(x: i32, y: i32) {
    if can_inject() {
        move_to((f64::from(x), f64::from(y)));
    }
}

/// Moves the cursor there. Posts drag events while a button is held so
/// window/text dragging works in apps.
fn move_to((tx, ty): (f64, f64)) {
    let prev = current_cursor_location();
    let now = Instant::now();
    let (held, click_state, number, delta) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let delta = prev.map(|p| {
            let from = s.resolve_cursor_pos((p.x, p.y), now);
            ((tx - from.0).round() as i64, (ty - from.1).round() as i64)
        });
        if let Some(p) = prev {
            s.record_injected_move(now, (p.x, p.y), (tx, ty));
        }
        (s.held_buttons(), s.drag_click_state(), s.drag_press_number(), delta)
    };
    let (event_type, button) = motion_event_type(held);
    let clicks = (held != 0 && click_state > 0).then_some(click_state);
    post_mouse_event(event_type, button, CGPoint { x: tx, y: ty }, clicks, number, delta);
}

/// Moves the cursor to normalized coordinates `(x, y)` (`0.0..=1.0`) on the main display.
#[allow(dead_code)]
pub fn move_absolute(x: f32, y: f32) {
    if !x.is_finite() || !y.is_finite() || !can_inject() {
        return;
    }
    if let Some(to) = main_display_bounds().and_then(|bounds| normalized_on_rect(bounds, x, y)) {
        move_to(to);
    }
}

/// Moves the cursor relatively by `(dx, dy)` points from its current position,
/// clamped to the active display union.
pub fn move_relative(dx: f32, dy: f32) {
    if !dx.is_finite() || !dy.is_finite() || !can_inject() {
        return;
    }
    let (ix, iy) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        s.accumulate_move(dx, dy)
    };
    if ix == 0 && iy == 0 {
        return;
    }
    let Some(cur) = current_cursor_location() else {
        return;
    };
    let displays = active_display_bounds();
    let now = Instant::now();
    let (held, click_state, number, target) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let from = s.resolve_cursor_pos((cur.x, cur.y), now);
        let (tx, ty) = clamp_to_displays(from.0 + f64::from(ix), from.1 + f64::from(iy), &displays);
        s.record_injected_move(now, (cur.x, cur.y), (tx, ty));
        (s.held_buttons(), s.drag_click_state(), s.drag_press_number(), CGPoint { x: tx, y: ty })
    };
    let (event_type, button) = motion_event_type(held);
    let clicks = (held != 0 && click_state > 0).then_some(click_state);
    post_mouse_event(event_type, button, target, clicks, number, Some((i64::from(ix), i64::from(iy))));
}

/// Not offered on macOS.
#[allow(dead_code)]
pub fn mirror_touch(_action: TouchAction, _x: f32, _y: f32) {}

/// Presses, releases, or clicks a mouse button at the current cursor location,
/// setting `kCGMouseEventClickState` so double- and triple-clicks work in apps.
pub fn mouse_button(button: MouseButton, action: ButtonAction) {
    if !can_inject() {
        return;
    }
    let Some(os_pos) = current_cursor_location() else {
        return;
    };
    let now = Instant::now();
    match action {
        ButtonAction::Down => {
            let counted = presses_counted();
            let (pos, clicks, number) = {
                let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
                let (x, y) = s.resolve_cursor_pos((os_pos.x, os_pos.y), now);
                let clicks = s.mouse_down(button, (x, y), now);
                (CGPoint { x, y }, clicks, s.number_press(button, counted))
            };
            let (event_type, cg_btn) = button_event_type(button, true);
            post_mouse_event(event_type, cg_btn, pos, Some(clicks), number, None);
        }
        ButtonAction::Up => {
            let (pos, clicks, number) = {
                let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
                let (x, y) = s.resolve_cursor_pos((os_pos.x, os_pos.y), now);
                let clicks = s.mouse_up(button);
                (CGPoint { x, y }, clicks, s.press_number(button))
            };
            let (event_type, cg_btn) = button_event_type(button, false);
            post_mouse_event(event_type, cg_btn, pos, Some(clicks), number, None);
        }
        ButtonAction::Click => {
            let counted = presses_counted();
            let (pos, clicks, number) = {
                let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
                let (x, y) = s.resolve_cursor_pos((os_pos.x, os_pos.y), now);
                let clicks = s.mouse_down(button, (x, y), now);
                (CGPoint { x, y }, clicks, s.number_press(button, counted))
            };
            let (down_type, cg_btn) = button_event_type(button, true);
            post_mouse_event(down_type, cg_btn, pos, Some(clicks), number, None);
            std::thread::sleep(CLICK_GAP);
            let up_now = Instant::now();
            let up_os = current_cursor_location().unwrap_or(pos);
            let (up_pos, up_clicks, number) = {
                let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
                let (x, y) = s.resolve_cursor_pos((up_os.x, up_os.y), up_now);
                let clicks = s.mouse_up(button);
                (CGPoint { x, y }, clicks, s.press_number(button))
            };
            let (up_type, cg_btn) = button_event_type(button, false);
            post_mouse_event(up_type, cg_btn, up_pos, Some(up_clicks), number, None);
        }
    }
}

/// Releases a single mouse button and clears its tracked held flag.
pub fn release_button(button: MouseButton) {
    let number = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let _ = s.take_held_button(button);
        s.press_number(button)
    };
    if !can_inject() {
        return;
    }
    let Some(pos) = current_cursor_location() else {
        return;
    };
    let (event_type, cg_btn) = button_event_type(button, false);
    post_mouse_event(event_type, cg_btn, pos, Some(1), number, None);
}

/// Forgets the click count, last click and sub-pixel move and scroll of the
/// device that drove the pointer last, when another device takes over or it
/// leaves, so its click never pairs with the next device's into a double-click.
pub fn reset_pointer_state() {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).reset_transient();
}

/// Scrolls the mouse wheel in line units (`dy > 0` scrolls down, `dx > 0` scrolls right).
#[allow(unsafe_code)]
pub fn scroll(dx: f32, dy: f32) {
    if !dx.is_finite() || !dy.is_finite() || !can_inject() {
        return;
    }
    let (wheel1, wheel2) = {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        s.accumulate_scroll_lines(dx, dy)
    };
    if wheel1 == 0 && wheel2 == 0 {
        return;
    }
    with_event_source(|source| {
        // SAFETY: `source` is null or a live CGEventSourceRef; `CGEventCreateScrollWheelEvent2`
        // is non-variadic and returns a +1 CGEventRef we null-check and release.
        unsafe {
            let ev = CGEventCreateScrollWheelEvent2(source, SCROLL_UNIT_LINE, 2, wheel1, wheel2, 0);
            if ev.is_null() {
                return;
            }
            add_held_flags(ev);
            CGEventPost(HID_EVENT_TAP, ev);
            CFRelease(ev.cast_const());
        }
    });
}

/// Types arbitrary Unicode text via `CGEventKeyboardSetUnicodeString` in chunks
/// of at most 20 UTF-16 code units, independent of keyboard layout.
pub fn type_text(text: &str) {
    if !can_inject() {
        return;
    }
    let held = flags_held();
    if held != 0 {
        // With Command or Shift held on a phone, a letter is that key with it.
        let pressed: Option<Vec<_>> = text.chars().map(|ch| layout().typed_with(ch, held)).collect();
        if let Some(pressed) = pressed {
            for (code, flags) in pressed {
                let _ = post_key(code, flags);
            }
            return;
        }
    }
    for segment in split_text_chunks(text) {
        match segment {
            TextSegment::Newline => {
                let _ = post_key(VK_RETURN, 0);
            }
            TextSegment::Unicode(units) => post_unicode_chunk(&units),
        }
    }
}

/// Presses a named key or shortcut with optional modifiers.
pub fn press_key(key: &str, mods: &[KeyMod]) {
    if !can_inject() {
        return;
    }
    if tap_media_key(key) {
        return;
    }
    let action = resolve_key(key, mods, &layout());
    let Some(action) = action else {
        return;
    };
    match action {
        KeyAction::Lock => {
            let _ = crate::links::power(PowerAction::Lock);
        }
        KeyAction::Key { code, flags } => {
            let _ = post_key(code, flags);
        }
    }
}

/// Executes a presentation slide action, matching Windows and Linux keys.
pub fn slide(action: SlideAction) {
    press_key(slide_key(action), &[]);
}

/// Not offered on macOS (`input.gestures`), so never called.
pub fn gesture(_gesture: nectarlink_core::TouchGesture) {}

pub fn close_switcher() {}

/// Synthesizes `Cmd+V` into the frontmost macOS app when Accessibility
/// permission is already granted (#1414).
pub fn send_cmd_v() -> bool {
    if !can_inject() {
        return false;
    }
    let Some((code, flags)) = layout().key(b'v', FLAG_COMMAND) else {
        return false;
    };
    post_key(code, flags)
}

/// Tells macOS someone is using this Mac, as `caffeinate -u` does: a display
/// that sleeps lights up, on the lock screen if it's locked, and sleeps again
/// after its usual time. Asks another process, so never on the way of a move.
#[allow(unsafe_code)]
pub fn user_is_here() {
    /// `kCFStringEncodingUTF8`.
    const UTF8: u32 = 0x0800_0100;
    /// `kIOPMUserActiveLocal`.
    const LOCAL: u32 = 0;
    /// What macOS called it last time, 0 at first: it wants that back.
    static ASSERTION: Mutex<u32> = Mutex::new(0);
    // One that's still being told is enough.
    let Ok(mut id) = ASSERTION.try_lock() else { return };
    // SAFETY: a NUL-terminated literal, which the call copies.
    let name = unsafe {
        super::CFStringCreateWithCString(std::ptr::null(), c"Another PC's mouse is here".as_ptr(), UTF8)
    };
    if name.is_null() {
        return;
    }
    // SAFETY: a live CFString, released after the call, and an id to read and write.
    let result = unsafe {
        let result = IOPMAssertionDeclareUserActivity(name, LOCAL, &mut *id);
        CFRelease(name);
        result
    };
    if result != 0 {
        tracing::debug!(result, "macOS didn't take that someone is here");
    }
}

/// What keeps the Mac's display on, as `caffeinate -d` does; `why` shows in
/// `pmset -g assertions`. macOS lets go of it when the app ends.
#[allow(unsafe_code)]
pub fn screen_keeper(why: &'static str) -> impl FnMut(bool) {
    /// `kCFStringEncodingUTF8` and `kIOPMAssertionLevelOn`.
    const UTF8: u32 = 0x0800_0100;
    const ON: u32 = 255;
    let mut held: Option<u32> = None;
    move |on| {
        if on == held.is_some() {
            return;
        }
        if let Some(id) = held.take() {
            // SAFETY: an assertion made below, released once.
            unsafe { IOPMAssertionRelease(id) };
            return;
        }
        let Ok(why) = std::ffi::CString::new(why) else { return };
        // SAFETY: NUL-terminated text that the calls copy; both strings are released
        // after the call, and the id is written before it's read.
        unsafe {
            let kind = super::CFStringCreateWithCString(
                std::ptr::null(),
                c"PreventUserIdleDisplaySleep".as_ptr(),
                UTF8,
            );
            let name = super::CFStringCreateWithCString(std::ptr::null(), why.as_ptr(), UTF8);
            if !kind.is_null() && !name.is_null() {
                let mut id = 0;
                let result = IOPMAssertionCreateWithName(kind, ON, name, &mut id);
                if result == 0 {
                    held = Some(id);
                } else {
                    tracing::debug!(result, "macOS doesn't keep the display on");
                }
            }
            for string in [kind, name] {
                if !string.is_null() {
                    CFRelease(string);
                }
            }
        }
    }
}

/// Whether the session received keyboard, mouse or trackpad input recently.
pub fn user_active_within_ms(max_idle_ms: u32) -> Option<bool> {
    // kCGEventSourceStateCombinedSessionState and kCGAnyInputEventType.
    let idle_secs = CGEventSourceSecondsSinceLastEventType(EVENT_SOURCE_COMBINED_SESSION, u32::MAX);
    Some(active_within_ms(idle_secs, max_idle_ms))
}
