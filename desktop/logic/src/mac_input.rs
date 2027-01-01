// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Pure logic for macOS synthetic input injection (`mac/input.rs`): virtual
//! keycodes, cross-platform modifier mapping, display clamping, held-button
//! tracking, double-click state, scroll conversion, and UTF-16 text chunking.
//!
//! Kept free of CoreGraphics FFI so every table and state machine compiles and
//! is unit-tested on Windows and Linux as well as macOS.

use std::time::{Duration, Instant};

use nectarlink_core::{KeyMod, MouseButton, SlideAction};

// ---- CoreGraphics constants (CGEventTypes.h / CGEventSource.h) ----

/// `kCGHIDEventTap`: inject events at the HID tap level (before WindowServer
/// hotkey and cursor processing).
pub const HID_EVENT_TAP: u32 = 0;

/// `kCGEventSourceStateCombinedSessionState` (for idle-time queries).
pub const EVENT_SOURCE_COMBINED_SESSION: i32 = 0;
/// `kCGEventSourceStateHIDSystemState` (for synthetic event sources).
pub const EVENT_SOURCE_HID_SYSTEM: i32 = 1;

// `CGEventType` values.
pub const EVENT_LEFT_MOUSE_DOWN: u32 = 1;
pub const EVENT_LEFT_MOUSE_UP: u32 = 2;
pub const EVENT_RIGHT_MOUSE_DOWN: u32 = 3;
pub const EVENT_RIGHT_MOUSE_UP: u32 = 4;
pub const EVENT_MOUSE_MOVED: u32 = 5;
pub const EVENT_LEFT_MOUSE_DRAGGED: u32 = 6;
pub const EVENT_RIGHT_MOUSE_DRAGGED: u32 = 7;
pub const EVENT_OTHER_MOUSE_DOWN: u32 = 25;
pub const EVENT_OTHER_MOUSE_UP: u32 = 26;
pub const EVENT_OTHER_MOUSE_DRAGGED: u32 = 27;

// `CGMouseButton` values.
pub const MOUSE_BUTTON_LEFT: u32 = 0;
pub const MOUSE_BUTTON_RIGHT: u32 = 1;
pub const MOUSE_BUTTON_CENTER: u32 = 2;

// `CGEventField` values.
/// `kCGMouseEventNumber`: which press an event belongs to.
pub const FIELD_MOUSE_EVENT_NUMBER: u32 = 0;
pub const FIELD_MOUSE_CLICK_STATE: u32 = 1;
pub const FIELD_MOUSE_DELTA_X: u32 = 4;
pub const FIELD_MOUSE_DELTA_Y: u32 = 5;
/// `kCGKeyboardEventAutorepeat`: this press is a repeat of a key that's down.
pub const FIELD_KEYBOARD_AUTOREPEAT: u32 = 8;

/// `kCGScrollEventUnitLine`: scroll deltas expressed in line units.
pub const SCROLL_UNIT_LINE: u32 = 1;
/// Lines scrolled per whole mouse-wheel notch (matches Windows' default of 3
/// lines per `WHEEL_DELTA` and stays well inside CoreGraphics' recommended
/// small-integer range).
pub const LINES_PER_NOTCH: f32 = 3.0;

// `CGEventFlags` modifier masks (`CGEventTypes.h`).
pub const FLAG_SHIFT: u64 = 1 << 17; // kCGEventFlagMaskShift
pub const FLAG_CONTROL: u64 = 1 << 18; // kCGEventFlagMaskControl
pub const FLAG_ALTERNATE: u64 = 1 << 19; // kCGEventFlagMaskAlternate (Option)
pub const FLAG_COMMAND: u64 = 1 << 20; // kCGEventFlagMaskCommand
// What macOS marks some keys with, whether or not anything is held.
pub const FLAG_NUMERIC_PAD: u64 = 1 << 21; // kCGEventFlagMaskNumericPad
pub const FLAG_FN: u64 = 1 << 23; // kCGEventFlagMaskSecondaryFn

// ---- Carbon virtual keycodes (<Carbon/HIToolbox/Events.h>) ----

pub const VK_ANSI_A: u16 = 0x00;
pub const VK_ANSI_S: u16 = 0x01;
pub const VK_ANSI_D: u16 = 0x02;
pub const VK_ANSI_F: u16 = 0x03;
pub const VK_ANSI_H: u16 = 0x04;
pub const VK_ANSI_G: u16 = 0x05;
pub const VK_ANSI_Z: u16 = 0x06;
pub const VK_ANSI_X: u16 = 0x07;
pub const VK_ANSI_C: u16 = 0x08;
pub const VK_ANSI_V: u16 = 0x09;
pub const VK_ANSI_B: u16 = 0x0B;
pub const VK_ANSI_Q: u16 = 0x0C;
pub const VK_ANSI_W: u16 = 0x0D;
pub const VK_ANSI_E: u16 = 0x0E;
pub const VK_ANSI_R: u16 = 0x0F;
pub const VK_ANSI_Y: u16 = 0x10;
pub const VK_ANSI_T: u16 = 0x11;
pub const VK_ANSI_1: u16 = 0x12;
pub const VK_ANSI_2: u16 = 0x13;
pub const VK_ANSI_3: u16 = 0x14;
pub const VK_ANSI_4: u16 = 0x15;
pub const VK_ANSI_6: u16 = 0x16;
pub const VK_ANSI_5: u16 = 0x17;
pub const VK_ANSI_9: u16 = 0x19;
pub const VK_ANSI_7: u16 = 0x1A;
pub const VK_ANSI_8: u16 = 0x1C;
pub const VK_ANSI_0: u16 = 0x1D;
pub const VK_ANSI_O: u16 = 0x1F;
pub const VK_ANSI_U: u16 = 0x20;
pub const VK_ANSI_I: u16 = 0x22;
pub const VK_ANSI_P: u16 = 0x23;
pub const VK_RETURN: u16 = 0x24;
pub const VK_ANSI_L: u16 = 0x25;
pub const VK_ANSI_J: u16 = 0x26;
pub const VK_ANSI_K: u16 = 0x28;
pub const VK_ANSI_N: u16 = 0x2D;
pub const VK_ANSI_M: u16 = 0x2E;
pub const VK_TAB: u16 = 0x30;
pub const VK_SPACE: u16 = 0x31;
/// Backspace (labeled Delete on Mac keyboards).
pub const VK_DELETE: u16 = 0x33;
pub const VK_ESCAPE: u16 = 0x35;
pub const VK_COMMAND: u16 = 0x37;
pub const VK_SHIFT: u16 = 0x38;
pub const VK_OPTION: u16 = 0x3A;
pub const VK_CONTROL: u16 = 0x3B;
pub const VK_FN: u16 = 0x3F;
pub const VK_VOLUME_UP: u16 = 0x48;
pub const VK_VOLUME_DOWN: u16 = 0x49;
pub const VK_MUTE: u16 = 0x4A;
pub const VK_F5: u16 = 0x60;
pub const VK_F6: u16 = 0x61;
pub const VK_F7: u16 = 0x62;
pub const VK_F3: u16 = 0x63;
pub const VK_F8: u16 = 0x64;
pub const VK_F9: u16 = 0x65;
pub const VK_F11: u16 = 0x67;
/// USB HID PrintScreen maps to F13 on macOS.
pub const VK_F13: u16 = 0x69;
pub const VK_F10: u16 = 0x6D;
pub const VK_F12: u16 = 0x6F;
/// USB HID Insert maps to Help on macOS.
pub const VK_HELP: u16 = 0x72;
pub const VK_HOME: u16 = 0x73;
pub const VK_PAGE_UP: u16 = 0x74;
/// Forward Delete (the PC `Del` key).
pub const VK_FORWARD_DELETE: u16 = 0x75;
pub const VK_F4: u16 = 0x76;
pub const VK_END: u16 = 0x77;
pub const VK_F2: u16 = 0x78;
pub const VK_PAGE_DOWN: u16 = 0x79;
pub const VK_F1: u16 = 0x7A;
pub const VK_LEFT_ARROW: u16 = 0x7B;
pub const VK_RIGHT_ARROW: u16 = 0x7C;
pub const VK_DOWN_ARROW: u16 = 0x7D;
pub const VK_UP_ARROW: u16 = 0x7E;

/// Maximum UTF-16 `UniChar` units per `CGEventKeyboardSetUnicodeString` call.
pub const MAX_UNICODE_UNITS: usize = 20;

/// Standard macOS double-click time window (matches `NSEvent.doubleClickInterval` default).
pub const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(500);
/// Maximum pointer movement in points between successive clicks in a multi-click sequence.
pub const DOUBLE_CLICK_MAX_DISTANCE: f64 = 5.0;
/// Gap between button-down and button-up in a synthesized `ButtonAction::Click`.
pub const CLICK_GAP: Duration = Duration::from_millis(20);
/// Window during which a follow-up click trusts our last injected move if
/// WindowServer hasn't updated `CGEventGetLocation` yet.
pub const PENDING_MOVE_WINDOW: Duration = Duration::from_millis(50);

// Held-button bitmask bits.
pub const BTN_BIT_LEFT: u8 = 1 << 0;
pub const BTN_BIT_RIGHT: u8 = 1 << 1;
pub const BTN_BIT_MIDDLE: u8 = 1 << 2;

/// A display rectangle in macOS global display coordinates (points, top-left origin).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    fn is_valid(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.0
            && self.height > 0.0
    }

    fn contains(self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.x + self.width && py >= self.y && py < self.y + self.height
    }

    fn clamp_point(self, px: f64, py: f64) -> (f64, f64) {
        let max_x = self.x + (self.width - 1.0).max(0.0);
        let max_y = self.y + (self.height - 1.0).max(0.0);
        (px.clamp(self.x, max_x), py.clamp(self.y, max_y))
    }
}

/// Converts a display's bounds in points to `(width, height)`, returning `None`
/// when there is no valid display.
pub fn display_size_points(bounds: Rect) -> Option<(i32, i32)> {
    if !bounds.is_valid() || bounds.width < 1.0 || bounds.height < 1.0 {
        return None;
    }
    let w = bounds.width.round();
    let h = bounds.height.round();
    if w > f64::from(i32::MAX) || h > f64::from(i32::MAX) {
        return None;
    }
    let (w, h) = (w as i32, h as i32);
    (w > 0 && h > 0).then_some((w, h))
}

/// Maps normalized `(fx, fy)` (`0.0..=1.0`) onto `bounds` in global display points.
/// Matches `pointer_in`'s `fraction()` (`x / (width - 1)`).
pub fn normalized_on_rect(bounds: Rect, fx: f32, fy: f32) -> Option<(f64, f64)> {
    if !bounds.is_valid() || !fx.is_finite() || !fy.is_finite() {
        return None;
    }
    let span_x = (bounds.width - 1.0).max(0.0);
    let span_y = (bounds.height - 1.0).max(0.0);
    let x = bounds.x + f64::from(fx.clamp(0.0, 1.0)) * span_x;
    let y = bounds.y + f64::from(fy.clamp(0.0, 1.0)) * span_y;
    Some((x, y))
}

/// Clamps `(x, y)` to the union of `displays`. Points already inside any display
/// are returned unchanged; points outside all displays snap to the nearest
/// point inside any display so L-shaped monitor layouts don't drop the cursor
/// into dead space.
pub fn clamp_to_displays(x: f64, y: f64, displays: &[Rect]) -> (f64, f64) {
    let mut best: Option<((f64, f64), f64)> = None;
    for &rect in displays {
        if !rect.is_valid() {
            continue;
        }
        if rect.contains(x, y) {
            return (x, y);
        }
        let clamped = rect.clamp_point(x, y);
        let dx = clamped.0 - x;
        let dy = clamped.1 - y;
        let dist_sq = dx * dx + dy * dy;
        if best.is_none_or(|(_, best_d)| dist_sq < best_d) {
            best = Some((clamped, dist_sq));
        }
    }
    best.map_or((x, y), |(pt, _)| pt)
}

/// Held-button bitmask bit for `button`.
pub fn button_bit(button: MouseButton) -> u8 {
    match button {
        MouseButton::Left => BTN_BIT_LEFT,
        MouseButton::Right => BTN_BIT_RIGHT,
        MouseButton::Middle => BTN_BIT_MIDDLE,
    }
}

fn button_index(button: MouseButton) -> usize {
    match button {
        MouseButton::Left => 0,
        MouseButton::Right => 1,
        MouseButton::Middle => 2,
    }
}

/// CoreGraphics `(CGEventType, CGMouseButton)` for pressing (`down = true`) or
/// releasing `button`.
pub fn button_event_type(button: MouseButton, down: bool) -> (u32, u32) {
    match (button, down) {
        (MouseButton::Left, true) => (EVENT_LEFT_MOUSE_DOWN, MOUSE_BUTTON_LEFT),
        (MouseButton::Left, false) => (EVENT_LEFT_MOUSE_UP, MOUSE_BUTTON_LEFT),
        (MouseButton::Right, true) => (EVENT_RIGHT_MOUSE_DOWN, MOUSE_BUTTON_RIGHT),
        (MouseButton::Right, false) => (EVENT_RIGHT_MOUSE_UP, MOUSE_BUTTON_RIGHT),
        (MouseButton::Middle, true) => (EVENT_OTHER_MOUSE_DOWN, MOUSE_BUTTON_CENTER),
        (MouseButton::Middle, false) => (EVENT_OTHER_MOUSE_UP, MOUSE_BUTTON_CENTER),
    }
}

/// CoreGraphics `(CGEventType, CGMouseButton)` for cursor motion given the
/// currently held button bitmask: drag events when a button is held, otherwise
/// `kCGEventMouseMoved`.
pub fn motion_event_type(held_buttons: u8) -> (u32, u32) {
    if held_buttons & BTN_BIT_LEFT != 0 {
        (EVENT_LEFT_MOUSE_DRAGGED, MOUSE_BUTTON_LEFT)
    } else if held_buttons & BTN_BIT_RIGHT != 0 {
        (EVENT_RIGHT_MOUSE_DRAGGED, MOUSE_BUTTON_RIGHT)
    } else if held_buttons & BTN_BIT_MIDDLE != 0 {
        (EVENT_OTHER_MOUSE_DRAGGED, MOUSE_BUTTON_CENTER)
    } else {
        (EVENT_MOUSE_MOVED, MOUSE_BUTTON_LEFT)
    }
}

fn primary_held_button(held_buttons: u8) -> Option<MouseButton> {
    if held_buttons & BTN_BIT_LEFT != 0 {
        Some(MouseButton::Left)
    } else if held_buttons & BTN_BIT_RIGHT != 0 {
        Some(MouseButton::Right)
    } else if held_buttons & BTN_BIT_MIDDLE != 0 {
        Some(MouseButton::Middle)
    } else {
        None
    }
}

/// Whether macOS `version` ("27.3.1") wants each press numbered, as a real
/// mouse's are. From macOS 27, a click without a number of its own reaches the
/// page of a window behind another one, but doesn't bring that window forward
/// (discussion #432). A version that can't be read is a new one.
pub fn presses_need_numbers(version: &str) -> bool {
    version
        .split('.')
        .next()
        .and_then(|major| major.trim().parse::<u32>().ok())
        .is_none_or(|major| major >= 27)
}

/// When the last move was posted, and where the cursor was before and after it.
type PostedMove = (Instant, (f64, f64), (f64, f64));

/// Stateful pointer tracking for macOS input injection: sub-point move and
/// sub-line scroll remainders, held mouse buttons, multi-click count state, and
/// the most recent injected move for stale-location recovery.
#[derive(Debug, Default)]
pub struct InputState {
    move_rem_x: f32,
    move_rem_y: f32,
    scroll_rem_x: f32,
    scroll_rem_y: f32,
    held_buttons: u8,
    last_click_button: Option<MouseButton>,
    last_click_at: Option<Instant>,
    last_click_pos: Option<(f64, f64)>,
    click_count: i64,
    /// The highest number a press was given.
    last_press: i64,
    /// The number of each button's last press: left, right, middle.
    press_numbers: [Option<i64>; 3],
    last_move: Option<PostedMove>,
}

impl InputState {
    pub const fn new() -> Self {
        Self {
            move_rem_x: 0.0,
            move_rem_y: 0.0,
            scroll_rem_x: 0.0,
            scroll_rem_y: 0.0,
            held_buttons: 0,
            last_click_button: None,
            last_click_at: None,
            last_click_pos: None,
            click_count: 0,
            last_press: 0,
            press_numbers: [None; 3],
            last_move: None,
        }
    }

    pub fn held_buttons(&self) -> u8 {
        self.held_buttons
    }

    /// Accumulates fractional relative pointer motion into whole point deltas.
    pub fn accumulate_move(&mut self, dx: f32, dy: f32) -> (i32, i32) {
        if !dx.is_finite() || !dy.is_finite() {
            return (0, 0);
        }
        let total_x = self.move_rem_x + dx;
        let total_y = self.move_rem_y + dy;
        let ix = total_x.round() as i32;
        let iy = total_y.round() as i32;
        self.move_rem_x = total_x - (ix as f32);
        self.move_rem_y = total_y - (iy as f32);
        (ix, iy)
    }

    /// Converts protocol scroll notches (`dy > 0` down, `dx > 0` right) into
    /// CoreGraphics line-unit wheel deltas `(wheel1_vertical, wheel2_horizontal)`.
    ///
    /// CoreGraphics `CGEventCreateScrollWheelEvent2` uses positive `wheel1` for
    /// scrolling up (wheel forward, content down) and positive `wheel2` for
    /// scrolling left, so both axes are negated relative to our protocol.
    pub fn accumulate_scroll_lines(&mut self, dx: f32, dy: f32) -> (i32, i32) {
        if !dx.is_finite() || !dy.is_finite() {
            return (0, 0);
        }
        let total_v = self.scroll_rem_y - dy * LINES_PER_NOTCH;
        let total_h = self.scroll_rem_x - dx * LINES_PER_NOTCH;
        let wheel1 = total_v.round() as i32;
        let wheel2 = total_h.round() as i32;
        self.scroll_rem_y = total_v - (wheel1 as f32);
        self.scroll_rem_x = total_h - (wheel2 as f32);
        (wheel1, wheel2)
    }

    /// Records a mouse button press at `pos` and `now`, returning the
    /// `kCGMouseEventClickState` value (`1` for a single click, `2` for a
    /// double-click, `3` for a triple-click, etc.).
    pub fn mouse_down(&mut self, button: MouseButton, pos: (f64, f64), now: Instant) -> i64 {
        self.held_buttons |= button_bit(button);
        let max_dist_sq = DOUBLE_CLICK_MAX_DISTANCE * DOUBLE_CLICK_MAX_DISTANCE;
        let same_sequence = self.last_click_button == Some(button)
            && self
                .last_click_at
                .is_some_and(|at| now.saturating_duration_since(at) <= DOUBLE_CLICK_INTERVAL)
            && self.last_click_pos.is_some_and(|(lx, ly)| {
                let dx = pos.0 - lx;
                let dy = pos.1 - ly;
                dx * dx + dy * dy <= max_dist_sq
            });
        self.click_count = if same_sequence { self.click_count.saturating_add(1) } else { 1 };
        self.last_click_button = Some(button);
        self.last_click_at = Some(now);
        self.last_click_pos = Some(pos);
        self.click_count
    }

    /// Records a mouse button release and returns the matching
    /// `kCGMouseEventClickState` value for the up event.
    pub fn mouse_up(&mut self, button: MouseButton) -> i64 {
        self.held_buttons &= !button_bit(button);
        if self.last_click_button == Some(button) { self.click_count.max(1) } else { 1 }
    }

    /// Numbers a press of `button`, higher than any before it: than ours, and
    /// than the `counted` ones macOS knows of, the Mac's own mouse's among
    /// them. Without `counted` it gets none.
    pub fn number_press(&mut self, button: MouseButton, counted: Option<i64>) -> Option<i64> {
        let number = counted.map(|counted| self.last_press.max(counted) + 1);
        self.last_press = number.unwrap_or(self.last_press);
        self.press_numbers[button_index(button)] = number;
        number
    }

    /// The number of the last press of `button`, for its release.
    pub fn press_number(&self, button: MouseButton) -> Option<i64> {
        self.press_numbers[button_index(button)]
    }

    /// The number of the press a drag event belongs to.
    pub fn drag_press_number(&self) -> Option<i64> {
        self.press_number(primary_held_button(self.held_buttons)?)
    }

    /// Click state to attach to a drag event while a button is held (supports
    /// double-click-and-drag word selection in macOS text views).
    pub fn drag_click_state(&self) -> i64 {
        match primary_held_button(self.held_buttons) {
            Some(btn) if self.last_click_button == Some(btn) => self.click_count.max(1),
            Some(_) => 1,
            None => 0,
        }
    }

    /// Remembers a posted cursor move from `before` to `after` at `now`.
    pub fn record_injected_move(&mut self, now: Instant, before: (f64, f64), after: (f64, f64)) {
        self.last_move = Some((now, before, after));
    }

    /// Returns `after` if `os_pos` still matches `before` right after an
    /// injected move (before WindowServer has processed the posted event),
    /// otherwise trusts `os_pos`.
    pub fn resolve_cursor_pos(&self, os_pos: (f64, f64), now: Instant) -> (f64, f64) {
        if let Some((at, before, after)) = self.last_move
            && now.saturating_duration_since(at) <= PENDING_MOVE_WINDOW
            && (os_pos.0 - before.0).abs() <= 0.5
            && (os_pos.1 - before.1).abs() <= 0.5
        {
            return after;
        }
        os_pos
    }

    /// Clears a single held button bit, returning `true` if that button was held.
    pub fn take_held_button(&mut self, button: MouseButton) -> bool {
        let bit = button_bit(button);
        let was_held = self.held_buttons & bit != 0;
        self.held_buttons &= !bit;
        was_held
    }

    /// Clears the click count, the last click, the pending move and the
    /// sub-pixel remainders: what one device leaves behind that the next
    /// device's input must not build on. Held buttons stay, since another
    /// device may still hold one.
    pub fn reset_transient(&mut self) {
        self.move_rem_x = 0.0;
        self.move_rem_y = 0.0;
        self.scroll_rem_x = 0.0;
        self.scroll_rem_y = 0.0;
        self.last_click_button = None;
        self.last_click_at = None;
        self.last_click_pos = None;
        self.click_count = 0;
        self.last_move = None;
    }
}

/// Maps a protocol [`KeyMod`] to its macOS `CGEventFlags` mask.
///
/// Cross-platform modifier mapping for a Windows/Linux PC or phone driving a Mac:
/// - `KeyMod::Ctrl` -> **Command (`Cmd`)**: senders emit `Ctrl` for standard
///   shortcuts (`Ctrl+C/V/X/Z/A/S/W/T/...`), which are `Cmd` shortcuts on macOS.
/// - `KeyMod::Win` -> **Control (`Ctrl`)**: forms a clean 1-to-1 bijection with
///   the swap above so macOS Control combos (terminal `Ctrl+C`/`Ctrl+D`, Mission
///   Control `Ctrl+Up`, etc.) stay reachable via the sender's `Win`/`Super` key.
/// - `KeyMod::Alt` -> **Option (`Alt`)**.
/// - `KeyMod::Shift` -> **Shift**.
pub fn mod_flag(m: KeyMod) -> u64 {
    match m {
        KeyMod::Ctrl => FLAG_COMMAND,
        KeyMod::Alt => FLAG_ALTERNATE,
        KeyMod::Shift => FLAG_SHIFT,
        KeyMod::Win => FLAG_CONTROL,
    }
}

/// Combines protocol modifiers into a macOS `CGEventFlags` bitmask.
pub fn mods_to_flags(mods: &[KeyMod]) -> u64 {
    mods.iter().fold(0u64, |acc, &m| acc | mod_flag(m))
}

/// Action resolved for a `press_key(key, mods)` call on macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    /// Lock the Mac screen, which the app does with `links::power(PowerAction::Lock)`.
    Lock,
    /// Post a key-down and key-up event with `(virtual_key, cg_event_flags)`.
    Key { code: u16, flags: u64 },
}

/// The media and volume keys (`NX_KEYTYPE_*`, `<IOKit/hidsystem/ev_keymap.h>`),
/// which aren't key codes: macOS takes them as system events.
pub fn media_key(name: &str) -> Option<i32> {
    Some(match name {
        "volume_up" => 0,
        "volume_down" => 1,
        "volume_mute" => 7,
        "media_play_pause" | "play_pause" => 16,
        "media_next" | "next_track" => 17,
        "media_previous" | "prev_track" => 18,
        _ => return None,
    })
}

/// A key that stays down for a phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacKey {
    /// A key code, and the flags it's pressed with (Shift of a French digit).
    Key { code: u16, flags: u64 },
    /// Command, Shift, Option or Control, and its flag.
    Modifier { code: u16, flag: u64 },
    /// One of [`media_key`].
    Media(i32),
}

impl MacKey {
    const MODIFIER: u32 = 1 << 16;
    const MEDIA: u32 = 1 << 17;

    /// Which key it is, in one number, to let go of it. Its flags aren't in there.
    pub fn code(self) -> u32 {
        match self {
            Self::Key { code, .. } => u32::from(code),
            Self::Modifier { code, .. } => u32::from(code) | Self::MODIFIER,
            Self::Media(key) => key.unsigned_abs() | Self::MEDIA,
        }
    }

    pub fn of_code(code: u32) -> Option<Self> {
        let low = (code & 0xFFFF) as u16;
        match code & !0xFFFF {
            0 => Some(Self::Key { code: low, flags: 0 }),
            Self::MODIFIER => Some(Self::Modifier { code: low, flag: flag_of(low)? }),
            Self::MEDIA => Some(Self::Media(i32::from(low))),
            _ => None,
        }
    }
}

/// The flag of the modifier with this key code.
fn flag_of(code: u16) -> Option<u64> {
    Some(match code {
        VK_COMMAND => FLAG_COMMAND,
        VK_SHIFT => FLAG_SHIFT,
        VK_OPTION => FLAG_ALTERNATE,
        VK_CONTROL => FLAG_CONTROL,
        _ => return None,
    })
}

/// `flags` for the key `code`, with those a keyboard's own event for it always has. Without
/// them macOS takes Control with an arrow for no shortcut of its own (Mission Control, the
/// next space). A key without a modifier does without: macOS would keep them for every click
/// after it, and letting go of the modifier is what ends them. Only F11 has them alone too:
/// macOS shows the desktop for it, and [`lets_go_of_fn`] ends them.
pub fn with_own_flags(code: u16, flags: u64) -> u64 {
    if flags == 0 && code != VK_F11 { 0 } else { flags | own_flags(code) }
}

/// What follows the release of the key `code` that was pressed with `flags`, when no
/// modifier's release ends the flags it had: that of Fn.
pub fn lets_go_of_fn(code: u16, flags: u64) -> Option<Stroke> {
    (code == VK_F11 && flags == 0).then_some((VK_FN, false, 0))
}

fn own_flags(code: u16) -> u64 {
    match code {
        VK_LEFT_ARROW | VK_RIGHT_ARROW | VK_DOWN_ARROW | VK_UP_ARROW => FLAG_FN | FLAG_NUMERIC_PAD,
        VK_HOME | VK_END | VK_PAGE_UP | VK_PAGE_DOWN | VK_FORWARD_DELETE => FLAG_FN,
        VK_F1 | VK_F2 | VK_F3 | VK_F4 | VK_F5 | VK_F6 | VK_F7 | VK_F8 | VK_F9 | VK_F10 | VK_F11 | VK_F12
        | VK_F13 => FLAG_FN,
        _ => 0,
    }
}

/// One event of a keyboard: a key code, whether it goes down, and the flags it has.
pub type Stroke = (u16, bool, u64);

/// What a keyboard sends for the key `code` pressed with `flags` while phones have the
/// modifiers `held` down: each modifier goes down before it and up after it. macOS keeps
/// the flags of the last key as those that are down, so a key that only carries Command
/// leaves it down for every click after it (discussion #432).
pub fn tap_strokes(code: u16, flags: u64, held: u64) -> Vec<Stroke> {
    let pressed: Vec<(u16, u64)> = [VK_CONTROL, VK_OPTION, VK_SHIFT, VK_COMMAND]
        .into_iter()
        .filter_map(|modifier| Some((modifier, flag_of(modifier)?)))
        .filter(|(_, flag)| flags & !held & flag != 0)
        .collect();
    let mut strokes = Vec::with_capacity(2 * pressed.len() + 2);
    let mut now = held;
    for &(modifier, flag) in &pressed {
        now |= flag;
        strokes.push((modifier, true, now));
    }
    let with_key = with_own_flags(code, flags | held);
    strokes.extend([(code, true, with_key), (code, false, with_key)]);
    strokes.extend(lets_go_of_fn(code, flags | held));
    for &(modifier, flag) in pressed.iter().rev() {
        now &= !flag;
        strokes.push((modifier, false, now));
    }
    strokes
}

/// How long macOS may still count a modifier as down after its release was posted.
pub const LET_GO_SHOWS_AFTER: Duration = Duration::from_millis(200);

/// The flags for a mouse event that macOS made with `made`: with the modifiers phones
/// have `held`, and without one whose release is on its way (`let_go`, and how long
/// ago). macOS reads the modifiers off every event, so that one would be down again.
pub fn mouse_flags(made: u64, held: u64, let_go: Option<(u64, Duration)>) -> u64 {
    let gone = let_go.filter(|(_, ago)| *ago < LET_GO_SHOWS_AFTER).map_or(0, |(flags, _)| flags);
    // Those of a key such as an arrow ([`with_own_flags`]) are never a click's.
    (made & !gone & !(FLAG_FN | FLAG_NUMERIC_PAD)) | held
}

/// The flags of the modifiers among `keys`.
pub fn held_flags(keys: &[MacKey]) -> u64 {
    keys.iter().fold(0, |all, key| if let MacKey::Modifier { flag, .. } = key { all | flag } else { all })
}

/// The key a phone holds down as `name` (`held_keys`), with the modifiers as
/// [`mod_flag`] has them. `None` for a sign this keyboard has only with Option.
pub fn resolve_held(name: &str, layout: &KeyLayout) -> Option<MacKey> {
    let modifier = |code, m| Some(MacKey::Modifier { code, flag: mod_flag(m) });
    match name {
        "ctrl" => return modifier(VK_COMMAND, KeyMod::Ctrl),
        "alt" => return modifier(VK_OPTION, KeyMod::Alt),
        "shift" => return modifier(VK_SHIFT, KeyMod::Shift),
        "win" => return modifier(VK_CONTROL, KeyMod::Win),
        _ => {}
    }
    if let Some(key) = media_key(name) {
        return Some(MacKey::Media(key));
    }
    match resolve_key(name, &[], layout)? {
        // The key a digit is printed on, whatever that types alone.
        KeyAction::Key { code, .. } if name.as_bytes()[0].is_ascii_digit() => {
            Some(MacKey::Key { code, flags: 0 })
        }
        KeyAction::Key { code, flags } => Some(MacKey::Key { code, flags }),
        KeyAction::Lock => None,
    }
}

/// The keys of the main block, `0x00..=0x32`: every key that types a letter or
/// a digit on any layout.
pub const LAYOUT_KEYS: usize = 0x33;
/// What [`KeyLayout::from_units`] takes for one keyboard layout: each key alone,
/// with Shift, and with Command.
pub const LAYOUT_STATES: usize = 3;

/// The letters, digits and signs a [`KeyLayout`] knows the keys of.
const TYPED: usize = 47;

/// Which key types which letter on this Mac's keyboard layout. A virtual
/// keycode names a place on the keyboard, and macOS reads it through the
/// current layout, so `VK_ANSI_A` is Q on a French Mac.
///
/// Keys the layout doesn't tell (or before it's known) are the US ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyLayout {
    /// The keycode that types `a..=z`, `0..=9`, then the signs, one table per state.
    codes: [[Option<u16>; TYPED]; LAYOUT_STATES],
}

const STATE_ALONE: usize = 0;
const STATE_SHIFT: usize = 1;
const STATE_COMMAND: usize = 2;

impl Default for KeyLayout {
    fn default() -> Self {
        Self::us()
    }
}

impl KeyLayout {
    /// Nothing known about the layout: every key is where a US keyboard has it.
    pub const fn us() -> Self {
        Self { codes: [[None; TYPED]; LAYOUT_STATES] }
    }

    /// The layout from what each key types, one UTF-16 unit per key (0 for
    /// nothing): [`LAYOUT_STATES`] runs of [`LAYOUT_KEYS`] per keyboard layout.
    /// The current layout comes first; the next ones only fill in what it
    /// can't type, such as Latin letters on a Russian or Greek keyboard.
    pub fn from_units(units: &[u16]) -> Self {
        let mut layout = Self::us();
        for source in units.as_chunks::<{ LAYOUT_STATES * LAYOUT_KEYS }>().0 {
            for (codes, keys) in layout.codes.iter_mut().zip(source.as_chunks::<LAYOUT_KEYS>().0) {
                let mut found = [None; TYPED];
                for (code, &unit) in keys.iter().enumerate() {
                    if let Some(slot) = u8::try_from(unit).ok().and_then(letter_index) {
                        // The first key wins when two type the same.
                        found[slot] = found[slot].or(Some(code as u16));
                    }
                }
                for (known, new) in codes.iter_mut().zip(found) {
                    *known = known.or(new);
                }
            }
        }
        layout
    }

    /// The keycode and flags for `ch` while the modifiers `held` are down.
    pub fn typed_with(&self, ch: char, held: u64) -> Option<(u16, u64)> {
        let lower = ch.to_ascii_lowercase();
        let shift = if ch.is_ascii_uppercase() { FLAG_SHIFT } else { 0 };
        if ch == ' ' {
            return Some((VK_SPACE, held));
        }
        self.key(u8::try_from(lower).ok()?, held | shift)
    }

    /// The keycode and flags that press `c` (`a..=z`, `0..=9`, a sign) with `flags`.
    pub fn key(&self, c: u8, flags: u64) -> Option<(u16, u64)> {
        let slot = letter_index(c)?;
        // Some layouts have other letters while Command is held (Dvorak with
        // QWERTY shortcuts), and menus go by those.
        let command = if flags & FLAG_COMMAND != 0 { self.codes[STATE_COMMAND][slot] } else { None };
        if let Some(code) = command.or(self.codes[STATE_ALONE][slot]) {
            return Some((code, flags));
        }
        // French digits need Shift. A shortcut goes without it: Cmd+Shift+3
        // takes a screenshot, and menus know the digit by its key.
        if let Some(code) = self.codes[STATE_SHIFT][slot] {
            let shortcut = flags & (FLAG_COMMAND | FLAG_CONTROL) != 0;
            return Some((code, if shortcut { flags } else { flags | FLAG_SHIFT }));
        }
        // A sign that's nowhere on a layout that is known needs Option there.
        if slot >= SIGNS_FROM && *self != Self::us() {
            return None;
        }
        Some((ansi_keycode(c)?, flags))
    }
}

/// Where the signs start in a table of [`KeyLayout`].
const SIGNS_FROM: usize = 36;
const SIGNS: &[u8; TYPED - SIGNS_FROM] = b"-=[];',./\\`";

fn letter_index(c: u8) -> Option<usize> {
    match c {
        b'a'..=b'z' => Some(usize::from(c - b'a')),
        b'0'..=b'9' => Some(26 + usize::from(c - b'0')),
        _ => SIGNS.iter().position(|&sign| sign == c).map(|at| SIGNS_FROM + at),
    }
}

/// Resolves a protocol key or shortcut name and modifier list into a macOS
/// [`KeyAction`], with letters and digits where `layout` has them. Accepts every key name supported by Windows and Linux
/// (`remote_keys::NAMED`, `remote_keys::SHORTCUTS`, single ASCII lowercase
/// letters/digits, and aliases).
///
/// Note: media transport keys (`play_pause`, `next_track`, `prev_track`) have no
/// `kVK_*` virtual keycode on macOS (they require `NX_KEYTYPE_*` system-defined
/// events) and are not accepted on the wire by `remote_keys::is_valid`, so they
/// return `None`.
pub fn resolve_key(key: &str, mods: &[KeyMod], layout: &KeyLayout) -> Option<KeyAction> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "lock" {
        return Some(KeyAction::Lock);
    }
    let extra = mods_to_flags(mods);
    let letter =
        |c: u8, flags: u64| layout.key(c, flags | extra).map(|(code, flags)| KeyAction::Key { code, flags });
    let (code, preset_flags) = match lower.as_str() {
        // Common shortcuts: map directly to native macOS shortcuts.
        "copy" => return letter(b'c', FLAG_COMMAND),
        "paste" => return letter(b'v', FLAG_COMMAND),
        "cut" => return letter(b'x', FLAG_COMMAND),
        "undo" => return letter(b'z', FLAG_COMMAND),
        "redo" => return letter(b'z', FLAG_COMMAND | FLAG_SHIFT),
        "select_all" => return letter(b'a', FLAG_COMMAND),
        // Mission Control is macOS's counterpart to Windows Task View.
        "task_view" => (VK_UP_ARROW, FLAG_CONTROL),
        // Tapping Win/Meta alone opens Spotlight (Cmd+Space), matching Start /
        // Overview on Windows and Linux; ignore if combined with modifiers.
        "win" | "meta" => {
            if mods.is_empty() {
                return Some(KeyAction::Key { code: VK_SPACE, flags: FLAG_COMMAND });
            }
            return None;
        }
        // Named editing / navigation keys.
        "enter" | "return" => (VK_RETURN, 0),
        "backspace" => (VK_DELETE, 0),
        "tab" => (VK_TAB, 0),
        "escape" | "esc" => (VK_ESCAPE, 0),
        "space" => (VK_SPACE, 0),
        "delete" | "del" => (VK_FORWARD_DELETE, 0),
        "insert" | "ins" => (VK_HELP, 0),
        "left" => (VK_LEFT_ARROW, 0),
        "right" => (VK_RIGHT_ARROW, 0),
        "down" => (VK_DOWN_ARROW, 0),
        "up" => (VK_UP_ARROW, 0),
        "home" => (VK_HOME, 0),
        "end" => (VK_END, 0),
        "page_up" | "pageup" | "pgup" | "prior" => (VK_PAGE_UP, 0),
        "page_down" | "pagedown" | "pgdn" | "next" => (VK_PAGE_DOWN, 0),
        "print" | "print_screen" | "printscreen" | "sysrq" => (VK_F13, 0),
        // Function keys.
        "f1" => (VK_F1, 0),
        "f2" => (VK_F2, 0),
        "f3" => (VK_F3, 0),
        "f4" => (VK_F4, 0),
        "f5" => (VK_F5, 0),
        "f6" => (VK_F6, 0),
        "f7" => (VK_F7, 0),
        "f8" => (VK_F8, 0),
        "f9" => (VK_F9, 0),
        "f10" => (VK_F10, 0),
        "f11" => (VK_F11, 0),
        "f12" => (VK_F12, 0),
        // Volume keys.
        "volume_up" | "xf86audioraisevolume" => (VK_VOLUME_UP, 0),
        "volume_down" | "xf86audiolowervolume" => (VK_VOLUME_DOWN, 0),
        "volume_mute" | "xf86audiomute" => (VK_MUTE, 0),
        // Single ASCII letters and digits.
        s if s.len() == 1 => return letter(s.as_bytes()[0], 0),
        _ => return None,
    };
    Some(KeyAction::Key { code, flags: preset_flags | extra })
}

/// Where a US keyboard has a letter, a digit or a sign.
fn ansi_keycode(b: u8) -> Option<u16> {
    Some(match b {
        b'a' => VK_ANSI_A,
        b'b' => VK_ANSI_B,
        b'c' => VK_ANSI_C,
        b'd' => VK_ANSI_D,
        b'e' => VK_ANSI_E,
        b'f' => VK_ANSI_F,
        b'g' => VK_ANSI_G,
        b'h' => VK_ANSI_H,
        b'i' => VK_ANSI_I,
        b'j' => VK_ANSI_J,
        b'k' => VK_ANSI_K,
        b'l' => VK_ANSI_L,
        b'm' => VK_ANSI_M,
        b'n' => VK_ANSI_N,
        b'o' => VK_ANSI_O,
        b'p' => VK_ANSI_P,
        b'q' => VK_ANSI_Q,
        b'r' => VK_ANSI_R,
        b's' => VK_ANSI_S,
        b't' => VK_ANSI_T,
        b'u' => VK_ANSI_U,
        b'v' => VK_ANSI_V,
        b'w' => VK_ANSI_W,
        b'x' => VK_ANSI_X,
        b'y' => VK_ANSI_Y,
        b'z' => VK_ANSI_Z,
        b'0' => VK_ANSI_0,
        b'1' => VK_ANSI_1,
        b'2' => VK_ANSI_2,
        b'3' => VK_ANSI_3,
        b'4' => VK_ANSI_4,
        b'5' => VK_ANSI_5,
        b'6' => VK_ANSI_6,
        b'7' => VK_ANSI_7,
        b'8' => VK_ANSI_8,
        b'9' => VK_ANSI_9,
        b'-' => 0x1B,
        b'=' => 0x18,
        b'[' => 0x21,
        b']' => 0x1E,
        b';' => 0x29,
        b'\'' => 0x27,
        b',' => 0x2B,
        b'.' => 0x2F,
        b'/' => 0x2C,
        b'\\' => 0x2A,
        b'`' => 0x32,
        _ => return None,
    })
}

/// Key name for a presentation slide action, matching Windows and Linux.
pub fn slide_key(action: SlideAction) -> &'static str {
    match action {
        SlideAction::Next => "page_down",
        SlideAction::Previous => "page_up",
        SlideAction::Start => "f5",
        SlideAction::Stop => "escape",
        SlideAction::Black => "b",
    }
}

/// One segment produced by [`split_text_chunks`] for `type_text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextSegment {
    /// A Return key press (`'\n'`).
    Newline,
    /// Between 1 and [`MAX_UNICODE_UNITS`] UTF-16 code units, never splitting a
    /// surrogate pair.
    Unicode(Vec<u16>),
}

/// Splits `text` into segments suitable for `CGEventKeyboardSetUnicodeString`:
/// skips `'\r'`, turns `'\n'` into [`TextSegment::Newline`], and packs the
/// remaining characters into UTF-16 chunks of at most [`MAX_UNICODE_UNITS`]
/// code units without ever splitting a surrogate pair.
pub fn split_text_chunks(text: &str) -> Vec<TextSegment> {
    let mut out = Vec::new();
    let mut buf: Vec<u16> = Vec::new();
    for ch in text.chars() {
        if ch == '\r' {
            continue;
        }
        if ch == '\n' {
            if !buf.is_empty() {
                out.push(TextSegment::Unicode(std::mem::take(&mut buf)));
            }
            out.push(TextSegment::Newline);
            continue;
        }
        let mut encoded = [0u16; 2];
        let units = ch.encode_utf16(&mut encoded);
        if buf.len() + units.len() > MAX_UNICODE_UNITS {
            out.push(TextSegment::Unicode(std::mem::take(&mut buf)));
        }
        buf.extend_from_slice(units);
    }
    if !buf.is_empty() {
        out.push(TextSegment::Unicode(buf));
    }
    out
}

/// Whether `idle_secs` falls within `max_idle_ms` (invalid readings count as active).
pub fn active_within_ms(idle_secs: f64, max_idle_ms: u32) -> bool {
    !idle_secs.is_finite() || idle_secs < 0.0 || idle_secs * 1000.0 <= f64::from(max_idle_ms)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use nectarlink_core::remote_keys;

    use super::*;

    /// On a US keyboard, as most tests here want it.
    fn resolve_key(key: &str, mods: &[KeyMod]) -> Option<KeyAction> {
        super::resolve_key(key, mods, &KeyLayout::us())
    }

    /// A keyboard's units as macOS gives them: US, with `changes` typed by
    /// some keys alone and with Command, and `shifted` with Shift.
    fn keyboard(changes: &[(u16, char)], shifted: &[(u16, char)]) -> Vec<u16> {
        let mut alone = vec![0u16; LAYOUT_KEYS];
        for c in (b'a'..=b'z').chain(b'0'..=b'9') {
            alone[usize::from(ansi_keycode(c).unwrap())] = u16::from(c);
        }
        for &(code, c) in changes {
            alone[usize::from(code)] = c as u16;
        }
        let mut shift = vec![0u16; LAYOUT_KEYS];
        for &(code, c) in shifted {
            shift[usize::from(code)] = c as u16;
        }
        [alone.clone(), shift, alone].concat()
    }

    const AZERTY: &[(u16, char)] = &[
        (VK_ANSI_A, 'q'),
        (VK_ANSI_Q, 'a'),
        (VK_ANSI_Z, 'w'),
        (VK_ANSI_W, 'z'),
        (VK_ANSI_M, ','),
        (0x29, 'm'),
        (VK_ANSI_1, '&'),
        (VK_ANSI_3, '"'),
    ];

    #[test]
    fn shortcuts_press_the_letter_the_layout_types() {
        let press = |layout: &KeyLayout, key: &str, mods: &[KeyMod]| super::resolve_key(key, mods, layout);
        let cmd = |code| Some(KeyAction::Key { code, flags: FLAG_COMMAND });

        let french = KeyLayout::from_units(&keyboard(AZERTY, &[(VK_ANSI_1, '1'), (VK_ANSI_3, '3')]));
        assert_eq!(press(&french, "a", &[KeyMod::Ctrl]), cmd(VK_ANSI_Q), "not Cmd+Q");
        assert_eq!(press(&french, "select_all", &[]), cmd(VK_ANSI_Q));
        assert_eq!(press(&french, "undo", &[]), cmd(VK_ANSI_W));
        assert_eq!(press(&french, "m", &[KeyMod::Ctrl]), cmd(0x29));
        assert_eq!(press(&french, "copy", &[]), cmd(VK_ANSI_C));
        // A digit needs Shift when typed, and goes by its key in a shortcut.
        assert_eq!(press(&french, "1", &[]), Some(KeyAction::Key { code: VK_ANSI_1, flags: FLAG_SHIFT }));
        assert_eq!(press(&french, "3", &[KeyMod::Ctrl]), cmd(VK_ANSI_3));

        let german = KeyLayout::from_units(&keyboard(&[(VK_ANSI_Y, 'z'), (VK_ANSI_Z, 'y')], &[]));
        assert_eq!(press(&german, "undo", &[]), cmd(VK_ANSI_Y));
        assert_eq!(
            press(&german, "redo", &[]),
            Some(KeyAction::Key { code: VK_ANSI_Y, flags: FLAG_COMMAND | FLAG_SHIFT })
        );
    }

    #[test]
    fn a_layout_without_latin_letters_takes_them_from_the_next() {
        let russian = vec![u16::from(b' '); LAYOUT_STATES * LAYOUT_KEYS];
        let both = [russian.clone(), keyboard(AZERTY, &[])].concat();
        assert_eq!(KeyLayout::from_units(&both).key(b'a', FLAG_COMMAND), Some((VK_ANSI_Q, FLAG_COMMAND)));
        // Nothing to go by: a US keyboard.
        for units in [&russian[..], &[], &[0; 7]] {
            assert_eq!(KeyLayout::from_units(units), KeyLayout::us());
        }
        assert_eq!(KeyLayout::us().key(b'a', 0), Some((VK_ANSI_A, 0)));
        assert_eq!(KeyLayout::us().key(b'!', 0), None);
    }

    #[test]
    fn letters_that_move_while_command_is_held_are_found_there() {
        // Dvorak with QWERTY shortcuts: the key right of Z types Q alone.
        let mut units = keyboard(&[(VK_ANSI_X, 'q'), (VK_ANSI_Q, '\''), (VK_ANSI_B, 'x')], &[]);
        units.truncate(2 * LAYOUT_KEYS);
        units.extend_from_slice(&keyboard(&[], &[])[..LAYOUT_KEYS]);
        let dvorak = KeyLayout::from_units(&units);
        assert_eq!(dvorak.key(b'x', FLAG_COMMAND), Some((VK_ANSI_X, FLAG_COMMAND)));
        assert_eq!(dvorak.key(b'x', FLAG_CONTROL), Some((VK_ANSI_B, FLAG_CONTROL)));
    }

    #[test]
    fn display_size_points_handles_valid_and_missing_displays() {
        assert_eq!(
            display_size_points(Rect { x: 0.0, y: 0.0, width: 1512.0, height: 982.0 }),
            Some((1512, 982))
        );
        assert_eq!(display_size_points(Rect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 }), None);
        assert_eq!(display_size_points(Rect { x: 0.0, y: 0.0, width: -10.0, height: 800.0 }), None);
        assert_eq!(display_size_points(Rect { x: 0.0, y: 0.0, width: f64::NAN, height: 800.0 }), None);
        assert_eq!(display_size_points(Rect { x: 0.0, y: 0.0, width: f64::INFINITY, height: 800.0 }), None);
    }

    #[test]
    fn normalized_coordinates_land_on_display_edges() {
        let main = Rect { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0 };
        assert_eq!(normalized_on_rect(main, 0.0, 0.0), Some((0.0, 0.0)));
        assert_eq!(normalized_on_rect(main, 1.0, 1.0), Some((1919.0, 1079.0)));
        assert_eq!(normalized_on_rect(main, -0.5, 2.0), Some((0.0, 1079.0)));
        assert_eq!(normalized_on_rect(main, f32::NAN, 0.5), None);
        let offset = Rect { x: -1440.0, y: 100.0, width: 1440.0, height: 900.0 };
        assert_eq!(normalized_on_rect(offset, 0.0, 1.0), Some((-1440.0, 999.0)));
        assert_eq!(normalized_on_rect(offset, 1.0, 0.0), Some((-1.0, 100.0)));
    }

    #[test]
    fn relative_moves_clamp_to_display_union() {
        let primary = Rect { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0 };
        // Single display.
        assert_eq!(clamp_to_displays(500.0, 400.0, &[primary]), (500.0, 400.0));
        assert_eq!(clamp_to_displays(-20.0, 2000.0, &[primary]), (0.0, 1079.0));
        assert_eq!(clamp_to_displays(1920.0, 500.0, &[primary]), (1919.0, 500.0));

        // L-shaped dual monitors: primary 1920x1080 + shorter monitor 1440x900 on the right.
        let right = Rect { x: 1920.0, y: 0.0, width: 1440.0, height: 900.0 };
        let both = [primary, right];
        // Crossing onto the second display stays exact.
        assert_eq!(clamp_to_displays(1920.0, 450.0, &both), (1920.0, 450.0));
        // Point in the dead corner below the right display snaps to the nearest live edge.
        assert_eq!(clamp_to_displays(2500.0, 950.0, &both), (2500.0, 899.0));
        assert_eq!(clamp_to_displays(1925.0, 1050.0, &both), (1919.0, 1050.0));
    }

    #[test]
    fn accumulates_subpixel_moves_and_scroll_lines_with_mac_signs() {
        let mut s = InputState::new();
        assert_eq!(s.accumulate_move(0.4, -0.4), (0, 0));
        assert_eq!(s.accumulate_move(0.4, -0.4), (1, -1));
        assert_eq!(s.accumulate_move(0.4, -0.4), (0, 0));
        assert_eq!(s.accumulate_move(f32::NAN, 1.0), (0, 0));

        // Protocol: dy < 0 is wheel forward (scroll up) -> positive CoreGraphics wheel1.
        assert_eq!(s.accumulate_scroll_lines(0.0, -1.0), (3, 0));
        // Protocol: dy > 0 is scroll down -> negative CoreGraphics wheel1.
        assert_eq!(s.accumulate_scroll_lines(0.0, 1.0), (-3, 0));
        // Protocol: dx > 0 is scroll right -> negative CoreGraphics wheel2.
        assert_eq!(s.accumulate_scroll_lines(1.0, 0.0), (0, -3));
        // Protocol: dx < 0 is scroll left -> positive CoreGraphics wheel2.
        assert_eq!(s.accumulate_scroll_lines(-1.0, 0.0), (0, 3));

        // Fractional smooth scroll sums to the exact notch count without drift.
        let mut total_v = 0;
        for _ in 0..5 {
            let (v, h) = s.accumulate_scroll_lines(0.0, 0.2);
            total_v += v;
            assert_eq!(h, 0);
        }
        assert_eq!(total_v, -3);
    }

    #[test]
    fn tracks_held_buttons_drag_events_and_release() {
        let mut s = InputState::new();
        let t0 = Instant::now();
        assert_eq!(motion_event_type(s.held_buttons()), (EVENT_MOUSE_MOVED, MOUSE_BUTTON_LEFT));

        assert_eq!(s.mouse_down(MouseButton::Left, (10.0, 20.0), t0), 1);
        assert_eq!(motion_event_type(s.held_buttons()), (EVENT_LEFT_MOUSE_DRAGGED, MOUSE_BUTTON_LEFT));
        assert_eq!(s.drag_click_state(), 1);

        assert_eq!(s.mouse_down(MouseButton::Right, (10.0, 20.0), t0), 1);
        assert_eq!(s.mouse_up(MouseButton::Left), 1);
        assert_eq!(motion_event_type(s.held_buttons()), (EVENT_RIGHT_MOUSE_DRAGGED, MOUSE_BUTTON_RIGHT));

        assert_eq!(s.mouse_down(MouseButton::Middle, (10.0, 20.0), t0), 1);
        assert!(s.take_held_button(MouseButton::Right));
        assert!(!s.take_held_button(MouseButton::Right));
        assert_eq!(motion_event_type(s.held_buttons()), (EVENT_OTHER_MOUSE_DRAGGED, MOUSE_BUTTON_CENTER));
        assert!(s.take_held_button(MouseButton::Middle));
        assert_eq!(s.held_buttons(), 0);
        assert_eq!(motion_event_type(s.held_buttons()), (EVENT_MOUSE_MOVED, MOUSE_BUTTON_LEFT));

        assert_eq!(button_event_type(MouseButton::Left, true), (EVENT_LEFT_MOUSE_DOWN, MOUSE_BUTTON_LEFT));
        assert_eq!(button_event_type(MouseButton::Right, false), (EVENT_RIGHT_MOUSE_UP, MOUSE_BUTTON_RIGHT));
        assert_eq!(
            button_event_type(MouseButton::Middle, true),
            (EVENT_OTHER_MOUSE_DOWN, MOUSE_BUTTON_CENTER)
        );
    }

    #[test]
    fn reset_keeps_another_devices_click_from_becoming_a_double_click() {
        let mut s = InputState::new();
        let t0 = Instant::now();
        let soon = t0 + Duration::from_millis(100);

        // Without a reset, a second click at the same spot is a double-click.
        assert_eq!(s.mouse_down(MouseButton::Left, (50.0, 50.0), t0), 1);
        assert_eq!(s.mouse_up(MouseButton::Left), 1);
        assert_eq!(s.mouse_down(MouseButton::Left, (50.0, 50.0), soon), 2);
        assert_eq!(s.mouse_up(MouseButton::Left), 2);

        // Device A clicks and leaves; device B clicks the same spot right after.
        let mut s = InputState::new();
        assert_eq!(s.mouse_down(MouseButton::Left, (50.0, 50.0), t0), 1);
        assert_eq!(s.mouse_up(MouseButton::Left), 1);
        s.record_injected_move(t0, (0.0, 0.0), (50.0, 50.0));
        assert_eq!(s.accumulate_move(0.4, 0.0), (0, 0));
        s.reset_transient();
        assert_eq!(s.mouse_down(MouseButton::Left, (50.0, 50.0), soon), 1);
        assert_eq!(s.drag_click_state(), 1);
        // The pending move and sub-pixel remainder went with device A.
        assert_eq!(s.resolve_cursor_pos((0.0, 0.0), soon), (0.0, 0.0));
        assert_eq!(s.accumulate_move(0.4, 0.0), (0, 0));

        // A button held when the reset comes stays held.
        s.reset_transient();
        assert_eq!(motion_event_type(s.held_buttons()), (EVENT_LEFT_MOUSE_DRAGGED, MOUSE_BUTTON_LEFT));
        assert_eq!(s.drag_click_state(), 1);
    }

    #[test]
    fn computes_click_state_for_double_and_triple_clicks() {
        let mut s = InputState::new();
        let t0 = Instant::now();

        // Single, double, triple click within timing and distance limits.
        assert_eq!(s.mouse_down(MouseButton::Left, (100.0, 200.0), t0), 1);
        assert_eq!(s.mouse_up(MouseButton::Left), 1);
        assert_eq!(s.mouse_down(MouseButton::Left, (102.0, 201.0), t0 + Duration::from_millis(200)), 2);
        assert_eq!(s.mouse_up(MouseButton::Left), 2);
        assert_eq!(s.mouse_down(MouseButton::Left, (103.0, 201.0), t0 + Duration::from_millis(450)), 3);
        assert_eq!(s.mouse_up(MouseButton::Left), 3);

        // Moving too far resets back to 1.
        assert_eq!(s.mouse_down(MouseButton::Left, (120.0, 201.0), t0 + Duration::from_millis(550)), 1);
        assert_eq!(s.mouse_up(MouseButton::Left), 1);

        // Waiting past DOUBLE_CLICK_INTERVAL resets back to 1.
        assert_eq!(s.mouse_down(MouseButton::Left, (120.0, 201.0), t0 + Duration::from_millis(1200)), 1);
        assert_eq!(s.mouse_up(MouseButton::Left), 1);

        // Switching buttons resets back to 1.
        assert_eq!(s.mouse_down(MouseButton::Right, (120.0, 201.0), t0 + Duration::from_millis(1300)), 1);
        assert_eq!(s.mouse_up(MouseButton::Right), 1);
    }

    #[test]
    fn resolves_pending_injected_move_before_windowserver_flushes() {
        let mut s = InputState::new();
        let t0 = Instant::now();
        s.record_injected_move(t0, (10.0, 20.0), (500.0, 300.0));

        // Immediately after posting: OS still reports old position -> use target.
        assert_eq!(s.resolve_cursor_pos((10.0, 20.0), t0 + Duration::from_millis(1)), (500.0, 300.0));
        // Once OS reports the new position (or a real mouse move), trust OS.
        assert_eq!(s.resolve_cursor_pos((500.0, 300.0), t0 + Duration::from_millis(2)), (500.0, 300.0));
        assert_eq!(s.resolve_cursor_pos((800.0, 400.0), t0 + Duration::from_millis(2)), (800.0, 400.0));
        // After the pending window expires, trust OS even if back at old coords.
        assert_eq!(s.resolve_cursor_pos((10.0, 20.0), t0 + Duration::from_millis(80)), (10.0, 20.0));
    }

    #[test]
    fn resolves_every_protocol_key_shortcut_and_modifier() {
        // Every protocol-valid named key and shortcut resolves cleanly.
        for &key in remote_keys::NAMED {
            assert!(resolve_key(key, &[]).is_some(), "missing named key {key:?}");
        }
        for &shortcut in remote_keys::SHORTCUTS {
            assert!(resolve_key(shortcut, &[]).is_some(), "missing shortcut {shortcut:?}");
        }

        // All 26 letters and 10 digits resolve to 36 distinct virtual keycodes.
        let mut codes = HashSet::new();
        for ch in ('a'..='z').chain('0'..='9') {
            let s = ch.to_string();
            let Some(KeyAction::Key { code, flags }) = resolve_key(&s, &[]) else {
                panic!("missing key {ch:?}");
            };
            assert_eq!(flags, 0);
            assert!(codes.insert(code), "duplicate keycode {code:#x} for {ch:?}");
        }
        assert_eq!(codes.len(), 36);

        // Cross-platform modifier mapping: Ctrl -> Cmd, Win -> Control, Alt -> Option, Shift -> Shift.
        assert_eq!(
            resolve_key("c", &[KeyMod::Ctrl]),
            Some(KeyAction::Key { code: VK_ANSI_C, flags: FLAG_COMMAND })
        );
        assert_eq!(
            resolve_key("c", &[KeyMod::Win]),
            Some(KeyAction::Key { code: VK_ANSI_C, flags: FLAG_CONTROL })
        );
        assert_eq!(
            resolve_key("left", &[KeyMod::Alt, KeyMod::Shift]),
            Some(KeyAction::Key { code: VK_LEFT_ARROW, flags: FLAG_ALTERNATE | FLAG_SHIFT })
        );

        // Named shortcuts and aliases.
        assert_eq!(resolve_key("copy", &[]), Some(KeyAction::Key { code: VK_ANSI_C, flags: FLAG_COMMAND }));
        assert_eq!(resolve_key("paste", &[]), Some(KeyAction::Key { code: VK_ANSI_V, flags: FLAG_COMMAND }));
        assert_eq!(resolve_key("cut", &[]), Some(KeyAction::Key { code: VK_ANSI_X, flags: FLAG_COMMAND }));
        assert_eq!(resolve_key("undo", &[]), Some(KeyAction::Key { code: VK_ANSI_Z, flags: FLAG_COMMAND }));
        assert_eq!(
            resolve_key("redo", &[]),
            Some(KeyAction::Key { code: VK_ANSI_Z, flags: FLAG_COMMAND | FLAG_SHIFT })
        );
        assert_eq!(
            resolve_key("select_all", &[]),
            Some(KeyAction::Key { code: VK_ANSI_A, flags: FLAG_COMMAND })
        );
        assert_eq!(
            resolve_key("task_view", &[]),
            Some(KeyAction::Key { code: VK_UP_ARROW, flags: FLAG_CONTROL })
        );
        assert_eq!(resolve_key("lock", &[]), Some(KeyAction::Lock));
        assert_eq!(resolve_key("win", &[]), Some(KeyAction::Key { code: VK_SPACE, flags: FLAG_COMMAND }));
        assert_eq!(resolve_key("meta", &[]), Some(KeyAction::Key { code: VK_SPACE, flags: FLAG_COMMAND }));
        assert_eq!(resolve_key("win", &[KeyMod::Shift]), None);

        // Backspace vs Forward Delete.
        assert_eq!(resolve_key("backspace", &[]), Some(KeyAction::Key { code: VK_DELETE, flags: 0 }));
        assert_eq!(resolve_key("delete", &[]), Some(KeyAction::Key { code: VK_FORWARD_DELETE, flags: 0 }));
        assert_eq!(resolve_key("  ESC ", &[]), Some(KeyAction::Key { code: VK_ESCAPE, flags: 0 }));
        assert_eq!(resolve_key("unknown_key", &[]), None);
        assert_eq!(resolve_key("", &[]), None);
    }

    #[test]
    fn every_key_that_can_be_held_is_one_on_a_mac() {
        let us = KeyLayout::us();
        for name in remote_keys::NAMED.iter().chain(remote_keys::NAMED_WITH_HOLD).chain(remote_keys::SIGNS) {
            let key = resolve_held(name, &us).unwrap_or_else(|| panic!("{name}"));
            // The second copy lets go of the same one.
            let again = MacKey::of_code(key.code()).unwrap();
            assert_eq!(again.code(), key.code(), "{name}");
            assert_eq!(std::mem::discriminant(&again), std::mem::discriminant(&key), "{name}");
        }
        assert_eq!(resolve_held("lock", &us), None);
        assert_eq!(MacKey::of_code(u32::MAX), None);
    }

    #[test]
    fn held_modifiers_are_the_ones_shortcuts_use() {
        let us = KeyLayout::us();
        let ctrl = resolve_held("ctrl", &us).unwrap();
        assert_eq!(ctrl, MacKey::Modifier { code: VK_COMMAND, flag: FLAG_COMMAND });
        let shift = resolve_held("shift", &us).unwrap();
        let w = resolve_held("w", &us).unwrap();
        assert_eq!(held_flags(&[ctrl, w, shift]), FLAG_COMMAND | FLAG_SHIFT);
        // Held Win is Control: Spotlight is what a tap of it opens.
        assert_eq!(resolve_held("win", &us), Some(MacKey::Modifier { code: VK_CONTROL, flag: FLAG_CONTROL }));
    }

    #[test]
    fn held_letters_digits_and_signs_are_where_the_layout_has_them() {
        let french = KeyLayout::from_units(&keyboard(AZERTY, &[(VK_ANSI_1, '1'), (0x2B, '.')]));
        let key = |code, flags| Some(MacKey::Key { code, flags });
        assert_eq!(resolve_held("a", &french), key(VK_ANSI_Q, 0));
        assert_eq!(resolve_held("1", &french), key(VK_ANSI_1, 0), "the key it's printed on");
        assert_eq!(resolve_held(".", &french), key(0x2B, FLAG_SHIFT));
        // With Option there, which another sign's key would type instead.
        assert_eq!(resolve_held("[", &french), None);
        assert_eq!(resolve_held("[", &KeyLayout::us()), key(0x21, 0));
    }

    #[test]
    fn a_mouse_event_never_brings_back_a_modifier_that_was_just_let_go() {
        let soon = Some((FLAG_COMMAND, Duration::from_millis(1)));
        assert_eq!(mouse_flags(FLAG_COMMAND, 0, soon), 0);
        assert_eq!(
            mouse_flags(FLAG_COMMAND | FLAG_SHIFT, 0, soon),
            FLAG_SHIFT,
            "Shift of the Mac's keyboard"
        );
        assert_eq!(mouse_flags(0, FLAG_COMMAND, soon), FLAG_COMMAND, "held again since");
        // Later macOS knows, and one that's down is the Mac's own.
        assert_eq!(mouse_flags(FLAG_COMMAND, 0, Some((FLAG_COMMAND, LET_GO_SHOWS_AFTER))), FLAG_COMMAND);
        assert_eq!(mouse_flags(FLAG_COMMAND, 0, None), FLAG_COMMAND);
        // The second copy knows which flag it lets go of.
        for name in ["ctrl", "alt", "shift", "win"] {
            let key = resolve_held(name, &KeyLayout::us()).unwrap();
            assert_eq!(MacKey::of_code(key.code()), Some(key), "{name}");
        }
    }

    #[test]
    fn an_arrow_has_the_flags_of_a_keyboards() {
        let arrow = FLAG_FN | FLAG_NUMERIC_PAD;
        assert_eq!(
            tap_strokes(VK_UP_ARROW, FLAG_CONTROL, 0),
            [
                (VK_CONTROL, true, FLAG_CONTROL),
                (VK_UP_ARROW, true, FLAG_CONTROL | arrow),
                (VK_UP_ARROW, false, FLAG_CONTROL | arrow),
                (VK_CONTROL, false, 0),
            ]
        );
        assert_eq!(with_own_flags(VK_HOME, FLAG_SHIFT), FLAG_SHIFT | FLAG_FN);
        assert_eq!(with_own_flags(VK_F3, FLAG_CONTROL), FLAG_CONTROL | FLAG_FN);
        assert_eq!(with_own_flags(VK_ANSI_A, FLAG_CONTROL), FLAG_CONTROL);
        // Nothing would end them after a key on its own, and no click has them.
        assert_eq!(tap_strokes(VK_UP_ARROW, 0, 0), [(VK_UP_ARROW, true, 0), (VK_UP_ARROW, false, 0)]);
        assert_eq!(mouse_flags(arrow | FLAG_CONTROL, FLAG_CONTROL, None), FLAG_CONTROL);
    }

    #[test]
    fn f11_alone_is_a_keyboards_and_shows_the_desktop() {
        assert_eq!(
            tap_strokes(VK_F11, 0, 0),
            [(VK_F11, true, FLAG_FN), (VK_F11, false, FLAG_FN), (VK_FN, false, 0)],
            "Fn is let go of, so no key after it has it"
        );
        // With a modifier, its release does that.
        let with = FLAG_COMMAND | FLAG_FN;
        assert_eq!(
            tap_strokes(VK_F11, FLAG_COMMAND, 0),
            [
                (VK_COMMAND, true, FLAG_COMMAND),
                (VK_F11, true, with),
                (VK_F11, false, with),
                (VK_COMMAND, false, 0),
            ]
        );
        // The other keys of that row stay as they were.
        assert_eq!(tap_strokes(VK_F12, 0, 0), [(VK_F12, true, 0), (VK_F12, false, 0)]);
        assert_eq!(lets_go_of_fn(VK_F12, 0), None);
    }

    #[test]
    fn a_shortcut_lets_go_of_its_modifiers() {
        let both = FLAG_SHIFT | FLAG_COMMAND;
        assert_eq!(
            tap_strokes(VK_ANSI_4, both, 0),
            [
                (VK_SHIFT, true, FLAG_SHIFT),
                (VK_COMMAND, true, both),
                (VK_ANSI_4, true, both),
                (VK_ANSI_4, false, both),
                (VK_COMMAND, false, FLAG_SHIFT),
                (VK_SHIFT, false, 0),
            ]
        );
        assert_eq!(tap_strokes(VK_RETURN, 0, 0), [(VK_RETURN, true, 0), (VK_RETURN, false, 0)]);
        // What a phone has down is neither pressed again nor let go of.
        assert_eq!(
            tap_strokes(VK_ANSI_C, both, FLAG_COMMAND),
            [
                (VK_SHIFT, true, both),
                (VK_ANSI_C, true, both),
                (VK_ANSI_C, false, both),
                (VK_SHIFT, false, FLAG_COMMAND),
            ]
        );
        for m in [KeyMod::Ctrl, KeyMod::Alt, KeyMod::Shift, KeyMod::Win] {
            let strokes = tap_strokes(VK_ANSI_1, mod_flag(m), 0);
            assert_eq!(strokes.len(), 4, "{m:?}");
            assert_eq!(strokes.last().map(|&(_, down, flags)| (down, flags)), Some((false, 0)), "{m:?}");
        }
    }

    #[test]
    fn typing_with_a_modifier_held_presses_keys() {
        let us = KeyLayout::us();
        assert_eq!(us.typed_with('c', FLAG_COMMAND), Some((VK_ANSI_C, FLAG_COMMAND)));
        assert_eq!(us.typed_with('C', FLAG_COMMAND), Some((VK_ANSI_C, FLAG_COMMAND | FLAG_SHIFT)));
        assert_eq!(us.typed_with(' ', FLAG_SHIFT), Some((VK_SPACE, FLAG_SHIFT)));
        assert_eq!(us.typed_with('é', FLAG_COMMAND), None, "goes as text");
    }

    #[test]
    fn slide_actions_match_windows_and_resolve() {
        let expected = [
            (SlideAction::Next, "page_down", VK_PAGE_DOWN),
            (SlideAction::Previous, "page_up", VK_PAGE_UP),
            (SlideAction::Start, "f5", VK_F5),
            (SlideAction::Stop, "escape", VK_ESCAPE),
            (SlideAction::Black, "b", VK_ANSI_B),
        ];
        for (action, key_name, vk) in expected {
            assert_eq!(slide_key(action), key_name);
            assert_eq!(resolve_key(key_name, &[]), Some(KeyAction::Key { code: vk, flags: 0 }));
        }
    }

    #[test]
    fn splits_unicode_text_into_bounded_utf16_chunks_without_splitting_surrogates() {
        assert!(split_text_chunks("").is_empty());
        assert!(split_text_chunks("\r\r").is_empty());

        // Newlines split into Return events; carriage returns are dropped.
        assert_eq!(
            split_text_chunks("hi\r\nПривет"),
            vec![
                TextSegment::Unicode("hi".encode_utf16().collect()),
                TextSegment::Newline,
                TextSegment::Unicode("Привет".encode_utf16().collect()),
            ]
        );

        // 19 BMP chars + 1 emoji (2 UTF-16 units) must not split the surrogate pair.
        let s = format!("{}😀x", "a".repeat(19));
        let chunks = split_text_chunks(&s);
        assert_eq!(chunks.len(), 2);
        match (&chunks[0], &chunks[1]) {
            (TextSegment::Unicode(first), TextSegment::Unicode(second)) => {
                assert_eq!(first.len(), 19);
                assert_eq!(second.len(), 3);
                assert_eq!(String::from_utf16(first).unwrap(), "a".repeat(19));
                assert_eq!(String::from_utf16(second).unwrap(), "😀x");
            }
            _ => panic!("expected two unicode chunks: {chunks:?}"),
        }

        // Long string: every chunk is at most MAX_UNICODE_UNITS and reassembles identically.
        let long = "こんにちは世界😀🎉".repeat(6);
        let chunks = split_text_chunks(&long);
        let mut rebuilt = String::new();
        for seg in chunks {
            let TextSegment::Unicode(units) = seg else { panic!("unexpected newline") };
            assert!(!units.is_empty() && units.len() <= MAX_UNICODE_UNITS);
            rebuilt.push_str(&String::from_utf16(&units).expect("valid UTF-16 chunk"));
        }
        assert_eq!(rebuilt, long);
    }

    #[test]
    fn each_press_has_a_number_of_its_own_and_keeps_it_until_its_release() {
        let now = Instant::now();
        let mut s = InputState::new();
        let press = |s: &mut InputState, button, counted| {
            s.mouse_down(button, (0.0, 0.0), now);
            s.number_press(button, counted)
        };
        // The first one too comes after every press macOS has counted.
        assert_eq!(press(&mut s, MouseButton::Left, Some(40)), Some(41));
        assert_eq!(s.drag_press_number(), Some(41));
        // Another button meanwhile is another press.
        assert_eq!(press(&mut s, MouseButton::Right, Some(40)), Some(42));
        assert_eq!(s.drag_press_number(), Some(41), "the drag is the left button's");
        s.mouse_up(MouseButton::Left);
        assert_eq!(s.press_number(MouseButton::Left), Some(41));
        assert_eq!(s.drag_press_number(), Some(42));
        s.mouse_up(MouseButton::Right);
        assert_eq!(s.drag_press_number(), None, "nothing is dragged");
        // The Mac's own trackpad was clicked in between.
        assert_eq!(press(&mut s, MouseButton::Left, Some(50)), Some(51));
        s.mouse_up(MouseButton::Left);
        // Another device takes over: no number comes twice.
        s.reset_transient();
        assert_eq!(press(&mut s, MouseButton::Left, Some(50)), Some(52));
        // Up to macOS 26 there are none.
        assert_eq!(press(&mut s, MouseButton::Left, None), None);
        assert_eq!(s.press_number(MouseButton::Left), None);
    }

    #[test]
    fn presses_are_numbered_from_macos_27() {
        for (version, numbered) in
            [("14.4.1", false), ("26.6", false), ("27.0", true), ("27.3.1", true), ("28.0", true), ("", true)]
        {
            assert_eq!(presses_need_numbers(version), numbered, "{version}");
        }
    }

    #[test]
    fn activity_window_includes_its_boundary() {
        assert!(active_within_ms(0.0, 0));
        assert!(active_within_ms(29.999, 30_000));
        assert!(active_within_ms(30.0, 30_000));
        assert!(!active_within_ms(30.001, 30_000));
    }

    #[test]
    fn invalid_idle_readings_count_as_activity() {
        for idle in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(active_within_ms(idle, 0));
        }
    }
}
