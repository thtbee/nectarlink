// SPDX-License-Identifier: MPL-2.0

use super::*;
use serde::{Deserialize, Serialize};

/// Body of `mirror.input`: the PC's mouse, keyboard, and gamepad on the mirrored
/// screen. Positions are fractions of the screen (0 at the left or top, 1
/// at the right or bottom), so they hold at any size.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum MirrorInput {
    /// A finger: down, moved, up (the phone turns these into taps, long
    /// presses and swipes). `pointer` says which finger, for several at once
    /// (#739): 0, the one there always was, unless the phone offers
    /// [`mirror::TOUCH_MULTI`]. Phones before it read every touch as finger 0.
    Touch {
        action: TouchAction,
        x: f32,
        y: f32,
        #[serde(default, skip_serializing_if = "is_first_finger")]
        pointer: u8,
    },
    /// The mouse wheel at a point, in notches (positive: down / right).
    /// `page`: it's a whole page (the PC's Page Up and Page Down, #1633), up
    /// or down by the sign of `dy`. The phone swipes a page then, which an app
    /// with pages of its own turns by one. Phones before it turn the wheel by
    /// the notches, about a page.
    Scroll {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        #[serde(default, skip_serializing_if = "is_plain_scroll")]
        page: bool,
    },
    /// A key with no text: one of [`mirror_keys`].
    Key { key: String },
    /// Typed text, into what has the focus.
    Text { text: String },
    /// Gamepad controller state (XInput-style buttons bitmask, stick axes, and triggers).
    Gamepad { buttons: u16, lx: i16, ly: i16, rx: i16, ry: i16, lt: u8, rt: u8 },
    /// The PC's mouse as a mouse, with hover and its own buttons (#1856), only
    /// to a phone that offers [`mirror::INPUT_MOUSE`]. Always the whole mouse,
    /// as in [`MirrorMouse`]: where it is, every button held (1 left, 2 right,
    /// 4 middle) and the notches the wheel turned (positive: right / down).
    /// `away`: it left the picture, so nothing is under it any more.
    Mouse {
        x: f32,
        y: f32,
        #[serde(default, skip_serializing_if = "no_buttons")]
        buttons: u8,
        #[serde(default, skip_serializing_if = "is_zero")]
        dx: f32,
        #[serde(default, skip_serializing_if = "is_zero")]
        dy: f32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        away: bool,
    },
}

fn is_first_finger(pointer: &u8) -> bool {
    *pointer == 0
}

fn is_plain_scroll(page: &bool) -> bool {
    !page
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TouchAction {
    Down,
    Move,
    Up,
}

/// Keys `mirror.input` can send.
pub mod mirror_keys {
    pub const BACK: &str = "back";
    pub const HOME: &str = "home";
    pub const RECENTS: &str = "recents";
    pub const ENTER: &str = "enter";
    pub const BACKSPACE: &str = "backspace";
    pub const DELETE: &str = "delete";
    pub const LEFT: &str = "left";
    pub const RIGHT: &str = "right";
    pub const UP: &str = "up";
    pub const DOWN: &str = "down";
    pub const TAB: &str = "tab";
    pub const NOTIFICATIONS: &str = "notifications";
    pub const KEYBOARD_ON: &str = "keyboard_on";
    pub const KEYBOARD_OFF: &str = "keyboard_off";
    /// Copy, cut and select all in the focused text field (the PC's Ctrl+C,
    /// Ctrl+X and Ctrl+A). Phones from before these drop them.
    pub const COPY: &str = "copy";
    pub const CUT: &str = "cut";
    pub const SELECT_ALL: &str = "select_all";
    /// Locks the phone. Phones from before this drop it.
    pub const LOCK: &str = "lock";
    /// Presses the focused chat box's Send (the PC's Enter, with "Enter sends
    /// messages" on). Phones from before this drop it.
    pub const SEND: &str = "send";
    pub const ALL: &[&str] = &[
        BACK,
        HOME,
        RECENTS,
        ENTER,
        BACKSPACE,
        DELETE,
        LEFT,
        RIGHT,
        UP,
        DOWN,
        TAB,
        NOTIFICATIONS,
        KEYBOARD_ON,
        KEYBOARD_OFF,
        COPY,
        CUT,
        SELECT_ALL,
        LOCK,
        SEND,
    ];
}

/// `mirror.input`: the input's fields, and the session when it isn't the
/// screen (phones that predate sessions ignore it).
pub fn mirror_input_envelope(
    input: &MirrorInput,
    session: u32,
) -> Result<crate::Envelope, crate::ProtocolError> {
    let mut env = crate::Envelope::new(types::MIRROR_INPUT, input)?;
    if session != mirror::SCREEN {
        env.push_map_entry("session", session);
    }
    Ok(env)
}

/// Never prints typed text (protocol v0 §11).
impl std::fmt::Debug for MirrorInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MirrorInput::Touch { action, pointer: 0, .. } => write!(f, "Touch({action:?})"),
            MirrorInput::Touch { action, pointer, .. } => write!(f, "Touch({action:?}, {pointer})"),
            MirrorInput::Scroll { page: true, .. } => f.write_str("Scroll(page)"),
            MirrorInput::Scroll { .. } => f.write_str("Scroll"),
            MirrorInput::Key { key } => write!(f, "Key({key})"),
            MirrorInput::Text { text } => write!(f, "Text({} bytes)", text.len()),
            MirrorInput::Gamepad { buttons, .. } => write!(f, "Gamepad({buttons:#06x})"),
            MirrorInput::Mouse { away: true, .. } => f.write_str("Mouse(away)"),
            MirrorInput::Mouse { buttons, .. } => write!(f, "Mouse({buttons:#04x})"),
        }
    }
}

impl MirrorInput {
    pub fn is_valid(&self) -> bool {
        let on_screen = |v: f32| v.is_finite() && (0.0..=1.0).contains(&v);
        match self {
            MirrorInput::Touch { x, y, pointer, .. } => {
                on_screen(*x) && on_screen(*y) && *pointer <= mirror::MAX_POINTER
            }
            MirrorInput::Scroll { x, y, dx, dy, page: _ } => {
                on_screen(*x)
                    && on_screen(*y)
                    && dx.is_finite()
                    && dy.is_finite()
                    && dx.abs() <= 100.0
                    && dy.abs() <= 100.0
            }
            MirrorInput::Key { key } => mirror_keys::ALL.contains(&key.as_str()),
            MirrorInput::Text { text } => !text.is_empty() && text.len() <= mirror::MAX_TEXT_BYTES,
            MirrorInput::Gamepad { .. } => true,
            MirrorInput::Mouse { x, y, buttons, dx, dy, away } => {
                let mouse = MirrorMouse { x: *x, y: *y, buttons: *buttons, dx: *dx, dy: *dy };
                // Gone from the picture, it holds nothing and turns nothing.
                mouse.is_valid()
                    && *buttons <= MirrorMouse::LEFT | MirrorMouse::RIGHT | MirrorMouse::MIDDLE
                    && (!*away || (*buttons == 0 && *dx == 0.0 && *dy == 0.0))
            }
        }
    }
}

// ---- The PC's mouse on the phone (`pointer.*`) ----

/// Which edge of the phone's screen the PC's mouse comes in at, or goes out
/// of: the one facing the PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PointerEdge {
    Left,
    Right,
    /// Only to a device that offers [`mirror::POINTER_EDGES`], like `Bottom`:
    /// one from before them can't read the message.
    Top,
    Bottom,
}

impl PointerEdge {
    /// Whether it runs from left to right: the top or the bottom one.
    pub fn is_level(self) -> bool {
        matches!(self, PointerEdge::Top | PointerEdge::Bottom)
    }
}

/// Body of `pointer.enter` (PC → phone, a request): the PC's mouse went over
/// the edge of its screen towards the phone, `y` of the way along it (0 to 1):
/// down a left or right edge, to the right on a top or bottom one.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PointerEnter {
    pub edge: PointerEdge,
    pub y: f32,
    /// Only to a device that offers [`mirror::POINTER_MOTION`]: the moves come
    /// as totals, mostly in datagrams, with this number as their `visit`
    /// ([`crate::pointer`]). `None`: as `pointer.move`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<u32>,
}

impl PointerEnter {
    pub fn is_valid(&self) -> bool {
        self.y.is_finite() && (0.0..=1.0).contains(&self.y)
    }
}

/// The answer to `pointer.enter` (and to `pointer.where`'s size): the screen
/// as the phone's pointer sees it, in pixels, and how far one count of
/// `pointer.move` moves it. The PC follows the pointer from these and asks
/// `pointer.where` only near the edge it leaves by.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PointerScreen {
    pub width: u32,
    pub height: u32,
    /// Pixels per count.
    pub scale: f32,
}

impl PointerScreen {
    pub fn is_valid(&self) -> bool {
        (1..=16_384).contains(&self.width)
            && (1..=16_384).contains(&self.height)
            && self.scale.is_finite()
            && (0.05..=64.0).contains(&self.scale)
    }
}

/// Body of `mirror.mouse` (PC → PC): the mouse of a PC on the screen of another
/// PC it sees (docs/protocol/mirror.md §9). Always the whole mouse, never a
/// change: where it is, as fractions of the screen shown, and every button
/// held, so a press is over with the next message even if its own end is lost.
/// `dx`, `dy`: the wheel turned by this many notches (positive: right / down).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MirrorMouse {
    pub x: f32,
    pub y: f32,
    #[serde(default, skip_serializing_if = "no_buttons")]
    pub buttons: u8,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub dx: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub dy: f32,
}

fn no_buttons(buttons: &u8) -> bool {
    *buttons == 0
}

fn is_zero(notches: &f32) -> bool {
    *notches == 0.0
}

impl MirrorMouse {
    pub const LEFT: u8 = 1;
    pub const RIGHT: u8 = 2;
    pub const MIDDLE: u8 = 4;
    pub const BACK: u8 = 8;
    pub const FORWARD: u8 = 16;
    /// Notches in one message, at most, each way.
    pub const MAX_NOTCHES: f32 = 100.0;

    pub fn is_valid(&self) -> bool {
        let on_screen = |v: f32| v.is_finite() && (0.0..=1.0).contains(&v);
        let notches = |v: f32| v.is_finite() && v.abs() <= Self::MAX_NOTCHES;
        on_screen(self.x)
            && on_screen(self.y)
            && self.buttons <= Self::LEFT | Self::RIGHT | Self::MIDDLE | Self::BACK | Self::FORWARD
            && notches(self.dx)
            && notches(self.dy)
    }
}

/// Body of `pointer.move` (PC → phone): the mouse moved by `dx`, `dy` counts,
/// with `buttons` held (bits: 1 left, 2 right, 4 middle), and the wheel turned
/// `wheel` notches (positive: up, as a mouse reports it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerMove {
    pub dx: i32,
    pub dy: i32,
    #[serde(default)]
    pub buttons: u8,
    #[serde(default)]
    pub wheel: i8,
}

impl PointerMove {
    /// Counts in one move, at most (a fast flick between two sends).
    pub const MAX_COUNTS: i32 = 4096;

    pub fn is_valid(&self) -> bool {
        // `unsigned_abs`: `i32::MIN.abs()` overflows (and wraps to itself in release).
        self.dx.unsigned_abs() <= Self::MAX_COUNTS.unsigned_abs()
            && self.dy.unsigned_abs() <= Self::MAX_COUNTS.unsigned_abs()
            && self.buttons <= 7
    }
}

/// The answer to `pointer.where` (PC → phone, a request): where the phone's
/// pointer is, in pixels of [`PointerScreen`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PointerAt {
    pub x: f32,
    pub y: f32,
}

impl PointerAt {
    pub fn is_valid(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.x >= 0.0 && self.y >= 0.0
    }
}

/// Limits and wire constants for `remote.*` (`docs/protocol/remote.md`).
pub mod remote {
    /// One-byte QUIC datagram channel tag (`docs/protocol/v0.md` §4).
    pub const DATAGRAM_TAG: u8 = 0x01;
    /// Largest datagram body accepted after [`DATAGRAM_TAG`].
    pub const MAX_DATAGRAM_BYTES: usize = 256;
    /// Largest relative pointer step (`dx` or `dy`), in logical pixels.
    pub const MAX_MOVE_DELTA: f32 = 4000.0;
    /// Largest scroll step (`dx` or `dy`), in wheel notches.
    pub const MAX_SCROLL_DELTA: f32 = 200.0;
    /// Most UTF-8 bytes in one `Text` event.
    pub const MAX_TEXT_BYTES: usize = 256;
    /// Most modifiers on a key press.
    pub const MAX_MODS: usize = 4;
    /// Most keys down at once in a `Hold`.
    pub const MAX_HELD_KEYS: usize = 8;
    /// Most mouse buttons down at once in a `Hold`.
    pub const MAX_HELD_BUTTONS: usize = 3;
    /// Stream service and operation when falling back from datagrams.
    pub const SERVICE: &str = "remote";
    pub const OP_MOTION: &str = "motion";
    pub const VERSION: u32 = 1;
    /// The buttons a [`super::PadState`] may hold: the Xbox layout's, so
    /// `0x0800` (unused there) is never set.
    pub const PAD_BUTTONS: u16 = 0xF7FF;
}

/// A whole game controller at one moment, in the Xbox layout
/// (`docs/protocol/remote.md` §3.1). Each update carries everything, so one
/// lost on the way is made up for by the next.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadState {
    /// Pressed buttons, XInput bits: `0x0001` up, `0x0002` down, `0x0004`
    /// left, `0x0008` right, `0x0010` start, `0x0020` back, `0x0040` left
    /// stick, `0x0080` right stick, `0x0100` LB, `0x0200` RB, `0x0400`
    /// guide, `0x1000` A, `0x2000` B, `0x4000` X, `0x8000` Y.
    #[serde(default)]
    pub buttons: u16,
    /// Left and right triggers, 0 (released) to 255 (all the way).
    #[serde(default)]
    pub lt: u8,
    #[serde(default)]
    pub rt: u8,
    /// Sticks, -32768 to 32767; `y` positive is up, as in XInput.
    #[serde(default)]
    pub lx: i16,
    #[serde(default)]
    pub ly: i16,
    #[serde(default)]
    pub rx: i16,
    #[serde(default)]
    pub ry: i16,
}

impl PadState {
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;
    pub const UP: u16 = 0x0001;
    pub const DOWN: u16 = 0x0002;
    pub const LEFT: u16 = 0x0004;
    pub const RIGHT: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const BACK: u16 = 0x0020;
    pub const LTHUMB: u16 = 0x0040;
    pub const RTHUMB: u16 = 0x0080;
    pub const LB: u16 = 0x0100;
    pub const RB: u16 = 0x0200;
    pub const GUIDE: u16 = 0x0400;

    pub fn is_valid(&self) -> bool {
        self.buttons & !remote::PAD_BUTTONS == 0
    }
}

/// Body of `remote.rumble`: how the phone's controller vibrates now, as a game on
/// the PC asked (`docs/protocol/remote.md` §3.1). Only to a phone that offers
/// `input.rumble`. Each has both motors, so the next one replaces it; both at 0 is still.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadRumble {
    /// The heavy, slow motor, 0 to 255.
    #[serde(default)]
    pub strong: u8,
    /// The light, quick one.
    #[serde(default)]
    pub weak: u8,
}

/// A mouse button on the PC (`docs/protocol/remote.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// What to do with a [`MouseButton`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ButtonAction {
    Down,
    Up,
    Click,
}

/// A modifier held during a [`RemoteInput::Key`] press.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyMod {
    Ctrl,
    Alt,
    Shift,
    Win,
}

/// A presentation remote action (`docs/protocol/remote.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlideAction {
    Next,
    Previous,
    Start,
    Stop,
    Black,
}

/// Keys and shortcuts accepted by [`RemoteInput::Key`].
pub mod remote_keys {
    use super::KeyMod;

    pub const ENTER: &str = "enter";
    pub const BACKSPACE: &str = "backspace";
    pub const TAB: &str = "tab";
    pub const ESCAPE: &str = "escape";
    pub const SPACE: &str = "space";
    pub const LEFT: &str = "left";
    pub const RIGHT: &str = "right";
    pub const UP: &str = "up";
    pub const DOWN: &str = "down";
    pub const HOME: &str = "home";
    pub const END: &str = "end";
    pub const PAGE_UP: &str = "page_up";
    pub const PAGE_DOWN: &str = "page_down";
    pub const DELETE: &str = "delete";
    pub const F1: &str = "f1";
    pub const F2: &str = "f2";
    pub const F3: &str = "f3";
    pub const F4: &str = "f4";
    pub const F5: &str = "f5";
    pub const F6: &str = "f6";
    pub const F7: &str = "f7";
    pub const F8: &str = "f8";
    pub const F9: &str = "f9";
    pub const F10: &str = "f10";
    pub const F11: &str = "f11";
    pub const F12: &str = "f12";
    pub const WIN: &str = "win";

    pub const NAMED: &[&str] = &[
        ENTER, BACKSPACE, TAB, ESCAPE, SPACE, LEFT, RIGHT, UP, DOWN, HOME, END, PAGE_UP, PAGE_DOWN, DELETE,
        F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, WIN,
    ];

    /// Common shortcut aliases (`mods` must be empty when using an alias).
    pub const COPY: &str = "copy";
    pub const PASTE: &str = "paste";
    pub const CUT: &str = "cut";
    pub const UNDO: &str = "undo";
    pub const SELECT_ALL: &str = "select_all";
    pub const TASK_VIEW: &str = "task_view";
    pub const LOCK: &str = "lock";

    pub const INSERT: &str = "insert";
    pub const PRINT_SCREEN: &str = "print_screen";
    pub const VOLUME_UP: &str = "volume_up";
    pub const VOLUME_DOWN: &str = "volume_down";
    pub const VOLUME_MUTE: &str = "volume_mute";
    pub const MEDIA_PLAY_PAUSE: &str = "media_play_pause";
    pub const MEDIA_NEXT: &str = "media_next";
    pub const MEDIA_PREVIOUS: &str = "media_previous";

    /// Keys that came with `input.hold`: a PC that doesn't offer it refuses them.
    pub const NAMED_WITH_HOLD: &[&str] = &[
        INSERT,
        PRINT_SCREEN,
        VOLUME_UP,
        VOLUME_DOWN,
        VOLUME_MUTE,
        MEDIA_PLAY_PAUSE,
        MEDIA_NEXT,
        MEDIA_PREVIOUS,
    ];
    /// Signs, by what they type. They came with `input.hold` too.
    pub const SIGNS: &[&str] = &["-", "=", "[", "]", ";", "'", ",", ".", "/", "\\", "`"];

    /// Whether only a PC that offers `input.hold` takes `key` with `mods`: the keys
    /// that came with it, and a letter or digit on its own.
    pub fn needs_hold(key: &str, mods: &[KeyMod]) -> bool {
        NAMED_WITH_HOLD.contains(&key) || SIGNS.contains(&key) || (mods.is_empty() && is_letter_or_digit(key))
    }

    fn is_letter_or_digit(key: &str) -> bool {
        matches!(key.as_bytes(), [b] if b.is_ascii_lowercase() || b.is_ascii_digit())
    }

    pub const SHORTCUTS: &[&str] = &[COPY, PASTE, CUT, UNDO, SELECT_ALL, TASK_VIEW, LOCK];

    /// Whether `mods` are few enough, and each there once.
    pub(super) fn are_valid_mods(mods: &[KeyMod]) -> bool {
        mods.len() <= super::remote::MAX_MODS
            && mods.iter().enumerate().all(|(i, m)| !mods[i + 1..].contains(m))
    }

    /// Whether `key` and `mods` form a valid [`super::RemoteInput::Key`].
    pub fn is_valid(key: &str, mods: &[KeyMod]) -> bool {
        if !are_valid_mods(mods) {
            return false;
        }
        if NAMED.contains(&key) || needs_hold(key, mods) {
            return true;
        }
        if SHORTCUTS.contains(&key) {
            return mods.is_empty();
        }
        is_letter_or_digit(key)
    }
}

/// The keys a [`RemoteInput::Hold`] can have down.
pub mod held_keys {
    use super::remote_keys;

    pub const CTRL: &str = "ctrl";
    pub const ALT: &str = "alt";
    pub const SHIFT: &str = "shift";

    const LETTERS_AND_DIGITS: &[&str] = &[
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t",
        "u", "v", "w", "x", "y", "z", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    ];
    const MODIFIERS: &[&str] = &[CTRL, ALT, SHIFT];

    /// `name` as this version knows it, or `None` for a key it doesn't know.
    pub fn known(name: &str) -> Option<&'static str> {
        [remote_keys::NAMED, LETTERS_AND_DIGITS, MODIFIERS, remote_keys::NAMED_WITH_HOLD, remote_keys::SIGNS]
            .into_iter()
            .flatten()
            .find(|known| **known == name)
            .copied()
    }

    /// Whether `key` changes what other keys do.
    pub fn is_modifier(key: &str) -> bool {
        MODIFIERS.contains(&key) || key == remote_keys::WIN
    }
}

/// Where a key is on the keyboard, for [`RemoteInput::Press`]: its scan code
/// (set 1, what a PC's keyboard has sent since the AT), with [`EXTENDED`] for
/// one that comes after an `E0`. Only the keys whose meaning is the keyboard
/// language's, Caps Lock, and the modifiers; the others go by name
/// ([`remote_keys`]).
pub mod key_positions {
    pub const EXTENDED: u16 = 0xE000;
    pub const CAPS_LOCK: u16 = 0x3A;
    pub const LEFT_CTRL: u16 = 0x1D;
    pub const RIGHT_CTRL: u16 = EXTENDED | 0x1D;
    pub const LEFT_SHIFT: u16 = 0x2A;
    pub const RIGHT_SHIFT: u16 = 0x36;
    pub const LEFT_ALT: u16 = 0x38;
    /// AltGr on many keyboards, and the Hangul key on Korean ones.
    pub const RIGHT_ALT: u16 = EXTENDED | 0x38;

    /// Whether it's Ctrl, Shift or Alt.
    pub fn is_modifier(at: u16) -> bool {
        matches!(at, LEFT_CTRL | RIGHT_CTRL | LEFT_SHIFT | RIGHT_SHIFT | LEFT_ALT | RIGHT_ALT)
    }

    /// The digit of a number pad key, or `None` for any other key.
    pub fn pad_digit(at: u16) -> Option<u8> {
        Some(match at {
            0x47..=0x49 => (at - 0x47) as u8 + 7,
            0x4B..=0x4D => (at - 0x4B) as u8 + 4,
            0x4F..=0x51 => (at - 0x4F) as u8 + 1,
            0x52 => 0,
            _ => return None,
        })
    }

    /// The number pad's point or comma, whichever the language has there.
    pub const PAD_POINT: u16 = 0x53;

    /// Whether [`super::RemoteInput::Press`] takes it.
    pub fn is_valid(at: u16) -> bool {
        is_modifier(at)
            || matches!(
                at,
                // The digits' row, and the three rows of letters.
                0x02..=0x0D | 0x10..=0x1B | 0x1E..=0x29 | 0x2B..=0x35
                    // The number pad, its digits with Num Lock on.
                    | 0x37 | 0x47..=0x53 | 0x59 | 0x7E | 0xE035
                    | 0x39 // Space
                    | CAPS_LOCK
                    | 0x56 // Between the left Shift and Z in Europe
                    // Japanese: Katakana/Hiragana, Ro, Henkan, Muhenkan, Yen.
                    | 0x70 | 0x73 | 0x79 | 0x7B | 0x7D
                    // Korean: Hanja and Hangul, which keyboards send either way.
                    | 0x71 | 0x72 | 0xF1 | 0xF2
            )
    }
}

/// A touchpad gesture with more than two fingers, or a pinch, done the way
/// the PC's own touchpad would (`input.gestures`, `docs/protocol/remote.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TouchGesture {
    /// Three-finger tap.
    Search,
    /// Four-finger tap.
    Notifications,
    /// Three or four fingers up.
    TaskView,
    /// Three or four fingers down.
    ShowDesktop,
    /// Three fingers sideways: the app switcher opens and stays open until
    /// [`TouchGesture::SwitcherDone`], moving one app each time.
    SwitcherNext,
    SwitcherPrevious,
    /// The fingers lifted: the app picked in the switcher comes up.
    SwitcherDone,
    /// Four fingers sideways.
    DesktopNext,
    DesktopPrevious,
    /// Two fingers spreading or closing, one step each.
    ZoomIn,
    ZoomOut,
}

/// A step for the PC's screen magnifier (`input.magnifier`,
/// `docs/protocol/remote.md` §3.3): the whole screen zoomed around the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MagnifyAction {
    /// Zoom in one step, turning the magnifier on if it's off.
    In,
    /// Zoom out one step; the last step turns it off.
    Out,
    /// Back to the normal size at once.
    Off,
}

/// An input event sent from a phone to a PC (`docs/protocol/remote.md`).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum RemoteInput {
    /// Relative pointer motion in logical pixels (`dx` right, `dy` down).
    /// Travels in QUIC datagrams (or the `remote/motion` stream), never on the
    /// control stream.
    Move { dx: f32, dy: f32 },
    /// Mouse button press, release or click.
    Button { button: MouseButton, action: ButtonAction },
    /// Smooth or stepped scroll in wheel notches (`dx` right, `dy` vertical).
    Scroll { dx: f32, dy: f32 },
    /// Typed Unicode text.
    Text { text: String },
    /// A named key, modified key, or shortcut.
    Key {
        key: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        mods: Vec<KeyMod>,
    },
    /// A key pressed and let go, by where it is on the keyboard: what it does
    /// is the receiving PC's keyboard language's to say, dead keys and input
    /// methods included. Only to PCs that offer `input.positions`; to others,
    /// what it types here goes as [`RemoteInput::Text`].
    ///
    /// A modifier (one of [`key_positions`]) with nothing else pressed is one
    /// on its own, as `at`, or two together: Alt+Shift switches the language.
    Press {
        /// One of [`key_positions`].
        at: u16,
        /// Held meanwhile. `Alt` is the left one.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        mods: Vec<KeyMod>,
        /// The right Alt is held, which many languages type with.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        altgr: bool,
        /// Caps Lock is on, on the keyboard this comes from. For Caps Lock
        /// itself: is on after this press.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        caps: bool,
    },
    /// A presentation remote action.
    Slide { action: SlideAction },
    /// Laser pointer position on the PC's primary screen (`0.0..=1.0`).
    Laser {
        on: bool,
        #[serde(default)]
        x: f32,
        #[serde(default)]
        y: f32,
    },
    /// The phone's game controller as it is now. Only to PCs that offer
    /// `input.gamepad`; repeated while the controller is open, so the PC lets
    /// go of everything when updates stop.
    Pad { pad: PadState },
    /// The phone closed its game controller: the PC unplugs it.
    #[serde(rename = "pad_off")]
    PadOff,
    /// A touchpad gesture. Only to PCs that offer `input.gestures`.
    Gesture { gesture: TouchGesture },
    /// The PC's screen magnifier. Only to PCs that offer `input.magnifier`.
    Magnify { action: MagnifyAction },
    /// Every key and mouse button that is down now. Only to PCs that offer
    /// `input.hold`; repeated while anything is down, so the PC lets go of
    /// everything when it stops.
    Hold {
        /// Counts up with each one of a session: an older one changes nothing.
        n: u32,
        /// Names of [`held_keys`]. One the PC doesn't know is left out there.
        #[serde(default)]
        keys: Vec<String>,
        #[serde(default, deserialize_with = "known_buttons")]
        buttons: Vec<MouseButton>,
    },
}

/// The buttons this version knows: a newer one must not cost the rest.
fn known_buttons<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<MouseButton>, D::Error> {
    let names = Vec::<String>::deserialize(from)?;
    Ok(names
        .iter()
        .filter_map(|name| match name.as_str() {
            "left" => Some(MouseButton::Left),
            "right" => Some(MouseButton::Right),
            "middle" => Some(MouseButton::Middle),
            _ => None,
        })
        .collect())
}

/// Never prints typed text (protocol v0 §11).
impl std::fmt::Debug for RemoteInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RemoteInput::Move { dx, dy } => write!(f, "Move({dx}, {dy})"),
            RemoteInput::Button { button, action } => write!(f, "Button({button:?}, {action:?})"),
            RemoteInput::Scroll { dx, dy } => write!(f, "Scroll({dx}, {dy})"),
            RemoteInput::Text { text } => write!(f, "Text({} bytes)", text.len()),
            RemoteInput::Key { key, mods } if mods.is_empty() => write!(f, "Key({key})"),
            RemoteInput::Key { key, mods } => write!(f, "Key({mods:?}+{key})"),
            // Which key it was is what was typed.
            RemoteInput::Press { .. } => f.write_str("Press"),
            RemoteInput::Slide { action } => write!(f, "Slide({action:?})"),
            RemoteInput::Laser { on: false, .. } => f.write_str("Laser(off)"),
            RemoteInput::Laser { on: true, x, y } => write!(f, "Laser({x}, {y})"),
            RemoteInput::Pad { pad } => write!(f, "Pad({pad:?})"),
            RemoteInput::PadOff => f.write_str("PadOff"),
            RemoteInput::Gesture { gesture } => write!(f, "Gesture({gesture:?})"),
            RemoteInput::Magnify { action } => write!(f, "Magnify({action:?})"),
            // Which keys they are is what was typed.
            RemoteInput::Hold { keys, buttons, .. } => {
                write!(f, "Hold({} keys, {} buttons)", keys.len(), buttons.len())
            }
        }
    }
}

impl RemoteInput {
    pub fn is_valid(&self) -> bool {
        match self {
            RemoteInput::Move { dx, dy } => {
                dx.is_finite()
                    && dy.is_finite()
                    && dx.abs() <= remote::MAX_MOVE_DELTA
                    && dy.abs() <= remote::MAX_MOVE_DELTA
            }
            RemoteInput::Button { .. } => true,
            RemoteInput::Scroll { dx, dy } => {
                dx.is_finite()
                    && dy.is_finite()
                    && dx.abs() <= remote::MAX_SCROLL_DELTA
                    && dy.abs() <= remote::MAX_SCROLL_DELTA
            }
            RemoteInput::Text { text } => {
                !text.is_empty()
                    && text.len() <= remote::MAX_TEXT_BYTES
                    && !text.chars().any(char::is_control)
            }
            RemoteInput::Key { key, mods } => remote_keys::is_valid(key, mods),
            RemoteInput::Press { at, mods, .. } => {
                key_positions::is_valid(*at) && remote_keys::are_valid_mods(mods)
            }
            RemoteInput::Slide { .. } => true,
            RemoteInput::Laser { on, x, y } => {
                x.is_finite()
                    && y.is_finite()
                    && (!*on || ((0.0..=1.0).contains(x) && (0.0..=1.0).contains(y)))
            }
            RemoteInput::Pad { pad } => pad.is_valid(),
            RemoteInput::PadOff => true,
            RemoteInput::Gesture { .. } | RemoteInput::Magnify { .. } => true,
            RemoteInput::Hold { keys, buttons, .. } => {
                keys.len() <= remote::MAX_HELD_KEYS && buttons.len() <= remote::MAX_HELD_BUTTONS
            }
        }
    }

    /// Whether this event may travel in a lossy QUIC datagram.
    pub fn is_datagram_allowed(&self) -> bool {
        matches!(
            self,
            RemoteInput::Move { .. }
                | RemoteInput::Scroll { .. }
                | RemoteInput::Laser { .. }
                | RemoteInput::Pad { .. }
        )
    }

    /// Whether this event may travel in a `remote.input` control request.
    /// Pointer motion (`Move`) never uses the control stream.
    pub fn is_control_allowed(&self) -> bool {
        !matches!(self, RemoteInput::Move { .. })
    }

    /// Encodes a datagram prefixed with [`remote::DATAGRAM_TAG`].
    pub fn to_datagram(&self) -> Vec<u8> {
        // Room for the largest one up front: no regrowing for each move.
        let mut out = Vec::with_capacity(1 + remote::MAX_DATAGRAM_BYTES);
        out.push(remote::DATAGRAM_TAG);
        let _ = ciborium::into_writer(self, &mut out);
        out
    }

    /// Decodes and validates a datagram prefixed with [`remote::DATAGRAM_TAG`].
    pub fn from_datagram(bytes: &[u8]) -> Result<Self, crate::ProtocolError> {
        if bytes.first().copied() != Some(remote::DATAGRAM_TAG) {
            return Err(crate::ProtocolError::BadMessage("unknown datagram channel tag".into()));
        }
        let body = &bytes[1..];
        if body.is_empty() {
            return Err(crate::ProtocolError::BadMessage("empty remote input datagram".into()));
        }
        if body.len() > remote::MAX_DATAGRAM_BYTES {
            return Err(crate::ProtocolError::FrameTooLarge(body.len()));
        }
        let input: Self = ciborium::from_reader(body)
            .map_err(|e| crate::ProtocolError::BadMessage(crate::error::decoding_error(&e)))?;
        if !input.is_valid() || !input.is_datagram_allowed() {
            return Err(crate::ProtocolError::BadMessage("invalid remote input datagram".into()));
        }
        Ok(input)
    }
}
