// SPDX-License-Identifier: GPL-3.0-or-later
//! The PC's mouse over the edge of its screen and onto a phone beside it
//! (#107): when it's pushed against the edge facing the phone, and where the
//! phone's own pointer is while the mouse moves it.
//!
//! The phone shows a pointer of its own, moved by a virtual mouse (Elevated),
//! with pointer acceleration off where Android lets it be turned off (16 and
//! later; on 15 the phone sends fewer counts as Android speeds them up, #1225),
//! so each count moves it the same distance (`PointerScreen::scale`, measured
//! by the phone). The PC follows the pointer from that and asks the
//! phone where it really is on the way towards the PC and at the edge facing
//! it, so moving it costs few round trips. Android 13 and older can't say
//! where the pointer is and speed it up as it moves faster, so there the PC
//! keeps the furthest from that edge the pointer could be (#892). This file is
//! the arithmetic; `win::pointer_hooks` takes the mouse and keyboard.

use std::collections::VecDeque;

use nectarlink_core::{PointerAt, PointerEdge, PointerMove, PointerScreen};

/// Which side of the PC the phone sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn parse(s: &str) -> Option<Side> {
        match s {
            "left" => Some(Side::Left),
            "right" => Some(Side::Right),
            _ => None,
        }
    }

    /// The phone's edge facing the PC, where the mouse comes in and goes out.
    pub fn phone_edge(self) -> PointerEdge {
        match self {
            Side::Left => PointerEdge::Right,
            Side::Right => PointerEdge::Left,
        }
    }
}

/// The PC's screens together, in pixels: `right` and `bottom` are one past
/// the last pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Moves pressed against the edge, in a row, before the mouse goes over: a
/// deliberate push, not a pass along the edge to a corner.
const PUSHES: u8 = 3;
/// How far a move may go up or down and still count as a push.
const PUSH_DRIFT: i32 = 3;
/// How far back from the edge the mouse has to go, after coming back from the
/// phone, before a push sends it over again.
const REARM: i32 = 24;

/// Watches the PC's mouse for a push against the edge facing the phone.
#[derive(Debug)]
pub struct EdgeWatch {
    side: Side,
    pushes: u8,
    last: Option<(i32, i32)>,
    armed: bool,
}

impl EdgeWatch {
    pub fn new(side: Side) -> Self {
        EdgeWatch { side, pushes: 0, last: None, armed: true }
    }

    /// The mouse came back from the phone at the edge: it has to leave the
    /// edge before it can go over again.
    pub fn disarm(&mut self) {
        self.armed = false;
        self.clear_push();
    }

    /// A drag or touch gesture interrupts a push against the edge.
    pub fn clear_push(&mut self) {
        self.pushes = 0;
        self.last = None;
    }

    /// The PC's mouse moved to (`x`, `y`). True when this move finishes a
    /// push against the edge facing the phone.
    pub fn moved(&mut self, x: i32, y: i32, bounds: Bounds) -> bool {
        let from_edge = match self.side {
            Side::Left => x - bounds.left,
            Side::Right => bounds.right - 1 - x,
        };
        if !self.armed {
            if from_edge >= REARM {
                self.armed = true;
            }
            self.last = Some((x, y));
            return false;
        }
        let at_edge = from_edge <= 0;
        // A low-level hook can report a different overshoot on every push.
        let steady = self.last.is_some_and(|(lx, ly)| {
            let was_at_edge = match self.side {
                Side::Left => lx <= bounds.left,
                Side::Right => lx >= bounds.right - 1,
            };
            was_at_edge && (ly - y).abs() <= PUSH_DRIFT
        });
        self.pushes = match (at_edge, steady) {
            (true, true) => self.pushes.saturating_add(1),
            (true, false) => 1,
            (false, _) => 0,
        };
        self.last = Some((x, y));
        if self.pushes >= PUSHES {
            self.pushes = 0;
            return true;
        }
        false
    }
}

/// `y` as a fraction of the way down from `top` to `bottom` (one past the last pixel).
pub fn fraction(y: i32, top: i32, bottom: i32) -> f32 {
    let span = (bottom - top - 1).max(1) as f32;
    ((y - top) as f32 / span).clamp(0.0, 1.0)
}

/// The pixel `fraction` of the way down from `top` to `bottom`.
pub fn at_fraction(fraction: f32, top: i32, bottom: i32) -> i32 {
    let span = (bottom - top - 1).max(0) as f32;
    top + (fraction.clamp(0.0, 1.0) * span).round() as i32
}

/// Where the PC's cursor comes back from the phone: on the edge it went over
/// at (`edge`, a point on the PC's screens), `fraction` of the way down
/// `screen`, the screen it went over from, so it's as far down that edge as
/// the phone's pointer was down its own (#1329). Without a height (the phone
/// was lost), where it went over.
pub fn return_point(edge: (i32, i32), fraction: Option<f32>, screen: Bounds) -> (i32, i32) {
    match fraction {
        Some(f) => (edge.0, at_fraction(f, screen.top, screen.bottom)),
        None => edge,
    }
}

/// Whether the window under the PC's held cursor hides it (#1329): only
/// while the mouse is on the phone and "Hide the PC pointer while it's on
/// the phone" is on.
///
/// Nothing system-wide changes for it. The cursor is hidden only while it's
/// over that window of ours, so it shows again whenever that's no longer
/// so: the mouse coming back (the cursor goes to the edge first, then the
/// window goes), the phone going away, the hook thread ending, NectarLink
/// quitting or crashing (the window goes with it), Windows dropping a
/// hook that was slow to answer (the mouse moves the cursor off the window
/// again), and the secure desktop or the lock screen, which draw their own.
pub fn hides_cursor(on_phone: bool, setting: bool) -> bool {
    on_phone && setting
}

/// How long after the mouse comes back from the phone, in ms, a move Windows
/// worked out from where the cursor was held is still caught.
pub const RETURN_GUARD_MS: u32 = 250;

/// Whether a move to `pt`, seen just after the mouse came back from the phone
/// with the cursor put at `cursor`, is one Windows worked out from where the
/// cursor was held while the mouse was over there (`park`).
///
/// Windows works out where a move takes the cursor before the low-level hook
/// sees it. A move on its way as the mouse comes back was worked out from the
/// held cursor, in the middle of the screen, and once the hook lets it through
/// it lands the cursor there, over the one put at the edge the mouse came back
/// at. Such a move ends nearer the held cursor than the one at the edge.
pub fn held_move(pt: (i32, i32), cursor: (i32, i32), park: (i32, i32)) -> bool {
    let distance = |a: (i32, i32), b: (i32, i32)| {
        let (dx, dy) = (i64::from(a.0) - i64::from(b.0), i64::from(a.1) - i64::from(b.1));
        dx * dx + dy * dy
    };
    cursor != park && distance(pt, park) < distance(pt, cursor)
}

/// The reverse of `held_move`: ignore moves still based at the edge until
/// the first one based at the parked cursor (the origin of these deltas).
pub fn queued_edge_move(edge: &mut Option<(i32, i32)>, delta: (i32, i32)) -> bool {
    if edge.is_some_and(|old| held_move(delta, (0, 0), old)) {
        return true;
    }
    *edge = None;
    false
}

/// Adds `more` to a move waiting to go to the phone (with the same buttons
/// and no wheel), as far as one move carries: what's over is the next move,
/// so the phone's pointer goes as far as the PC counted however many moves
/// queued up while a send was slow. With no counts in `more`, it splits a
/// move that's too long by itself.
pub fn merge_move(into: &mut PointerMove, more: PointerMove) -> Option<PointerMove> {
    let most = PointerMove::MAX_COUNTS;
    let split = |a: i32, b: i32| {
        let sum = a.saturating_add(b);
        let sent = sum.clamp(-most, most);
        (sent, sum - sent)
    };
    let (dx, rest_x) = split(into.dx, more.dx);
    let (dy, rest_y) = split(into.dy, more.dy);
    into.dx = dx;
    into.dy = dy;
    (rest_x != 0 || rest_y != 0).then_some(PointerMove {
        dx: rest_x,
        dy: rest_y,
        buttons: more.buttons,
        wheel: 0,
    })
}

/// What a move of the PC's mouse does on the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// Counts to send.
    pub dx: i32,
    pub dy: i32,
    /// Time to ask the phone where its pointer really is, and come back if
    /// it's at the edge facing the PC: the mouse pushes on at that edge as
    /// the PC reckons it, or has gone a good way towards it since the phone
    /// last said (the PC's reckoning drifts from the phone's own, so a pointer
    /// already at the edge isn't left waiting for the count to get there).
    pub pushing_out: bool,
}

/// Counts towards the edge facing the PC between checks with the phone.
const CHECK_COUNTS: i32 = 40;

/// Counts towards the edge facing the PC after which a pointer the phone
/// still says is in the same place counts as stuck.
const STUCK_COUNTS: i32 = 20;

/// Android up to 14 speeds a mouse up as it moves faster, and only Android 15
/// and later even that out: below this speed (the phone's pixels a second) a
/// count moves the pointer `scale` pixels...
const ANDROID_SLOW: f32 = 500.0;
/// ...from this speed [`ANDROID_FASTEST`] times that, and in between on a
/// straight line (Android's `pointerVelocityControlParameters`: scale 1, low
/// 500, high 3000, acceleration 3).
const ANDROID_FAST: f32 = 3000.0;
const ANDROID_FASTEST: f32 = 3.0;

/// How far a count moves the phone's pointer at `speed`, in counts of `scale`.
fn android_acceleration(speed: f32) -> f32 {
    let between = ((speed - ANDROID_SLOW) / (ANDROID_FAST - ANDROID_SLOW)).clamp(0.0, 1.0);
    1.0 + between * (ANDROID_FASTEST - 1.0)
}

/// The least Android can have sped up a move the PC made at `speed`. The
/// phone measures the speed itself, as the moves reach it, and the network
/// can spread them out, so it's taken at half the PC's.
fn slowest_acceleration(speed: f32) -> f32 {
    android_acceleration(speed / 2.0)
}

/// How far back the PC's mouse speed is measured, in ms: as far back as
/// Android looks to measure its pointer's.
const SPEED_WINDOW_MS: u32 = 100;
/// Moves closer together than this, in ms, don't tell a speed.
const SPEED_MIN_SPAN_MS: u32 = 8;
/// Moves kept at most, however fast the mouse reports.
const SPEED_MOVES: usize = 128;

/// The PC's mouse speed over its last moves.
#[derive(Debug, Clone, Default)]
struct Speed {
    /// When each move came (ms, the hook's clock) and how far it went (pixels).
    moves: VecDeque<(u32, f32)>,
}

impl Speed {
    /// The mouse moved `distance` pixels at `ms`: its speed now, in pixels a
    /// second, or 0 when it can't tell yet (which counts as slow).
    fn moved(&mut self, ms: u32, distance: f32) -> f32 {
        while self.moves.front().is_some_and(|&(at, _)| ms.wrapping_sub(at) > SPEED_WINDOW_MS)
            || self.moves.len() >= SPEED_MOVES
        {
            self.moves.pop_front();
        }
        self.moves.push_back((ms, distance));
        let Some(&(first, _)) = self.moves.front() else { return 0.0 };
        let span = ms.wrapping_sub(first);
        if span < SPEED_MIN_SPAN_MS {
            return 0.0;
        }
        // The first move's distance was covered before it came.
        let travelled: f32 = self.moves.iter().skip(1).map(|&(_, d)| d).sum();
        travelled * 1000.0 / span as f32
    }
}

/// The phone's pointer, as the PC follows it.
#[derive(Debug, Clone)]
pub struct OnPhone {
    screen: PointerScreen,
    edge: PointerEdge,
    x: f32,
    y: f32,
    carry_x: f32,
    carry_y: f32,
    /// Where the phone last said its pointer was, short of the edge.
    last_report: Option<PointerAt>,
    /// Counts sent towards the edge facing the PC since the phone last said
    /// where its pointer was (never below 0).
    towards_exit: i32,
    /// The phone said it can't tell where its pointer is (Android 13 and
    /// older list no mouse position): only the count says, so it's asked
    /// only where the furthest the pointer could be ([`OnPhone::reach`]) is
    /// the edge facing the PC.
    count_only: bool,
    /// The furthest from the edge facing the PC the phone's pointer could be,
    /// in its pixels. Android up to 14 speeds the pointer up as the mouse moves
    /// faster, up to [`ANDROID_FASTEST`] times, so the count alone runs behind
    /// it: in fast and back slowly, the count reaches the edge with the pointer
    /// still far from it (#892). Away from the PC this counts each move at the
    /// fastest Android could have taken it, back towards it at the slowest.
    reach: f32,
    /// The PC's mouse speed, for how much Android sped its moves up.
    speed: Speed,
    /// The phone has said its pointer is away from the edge facing the PC
    /// since it came in there.
    left_entry: bool,
    /// An answer that it's at that edge before then was already let pass.
    stray_passed: bool,
}

/// The phone's answer to "where is your pointer?".
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Answer {
    /// It's there.
    At(PointerAt),
    /// The phone can't tell (Android 13 and older list no mouse position).
    CantSay,
    /// No answer: the phone refused, failed, or didn't answer in time.
    Failed,
}

/// What the phone's answer to "where is your pointer?" means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    /// At the edge facing the PC: the mouse comes back.
    AtExit,
    /// Somewhere else: the PC follows it from there.
    Elsewhere,
    /// Where it was last time, though the PC has moved it all the way to the
    /// edge since: the phone's pointer isn't moving (or isn't showing), so the
    /// mouse comes back rather than staying lost on the phone.
    Stuck,
    /// No answer at all: the mouse comes back rather than staying lost on a
    /// phone that may not be taking it.
    NoAnswer,
}

impl OnPhone {
    /// The pointer came in at `edge`, `y` (0 to 1) of the way down.
    pub fn new(screen: PointerScreen, edge: PointerEdge, y: f32) -> Self {
        let width = screen.width.max(1) as f32;
        let height = screen.height.max(1) as f32;
        let x = match edge {
            PointerEdge::Left => 0.0,
            PointerEdge::Right => width - 1.0,
        };
        OnPhone {
            screen,
            edge,
            x,
            y: y.clamp(0.0, 1.0) * (height - 1.0),
            carry_x: 0.0,
            carry_y: 0.0,
            last_report: None,
            towards_exit: 0,
            count_only: false,
            reach: 0.0,
            speed: Speed::default(),
            left_entry: false,
            stray_passed: false,
        }
    }

    /// The PC's mouse moved `dx`, `dy` of its pixels at `ms` (the hook's
    /// clock). The phone's pointer moves as many of the phone's, in counts of
    /// `scale` pixels; what doesn't make a whole count is kept for the next move.
    pub fn moved(&mut self, dx: i32, dy: i32, ms: u32) -> Step {
        let scale = self.screen.scale.max(0.05);
        let want_x = dx as f32 / scale + self.carry_x;
        let want_y = dy as f32 / scale + self.carry_y;
        let counts_x = want_x.trunc();
        let counts_y = want_y.trunc();
        self.carry_x = want_x - counts_x;
        self.carry_y = want_y - counts_y;
        let (max_x, max_y) = (self.screen.width.max(1) as f32 - 1.0, self.screen.height.max(1) as f32 - 1.0);
        self.x = (self.x + counts_x * scale).clamp(0.0, max_x);
        self.y = (self.y + counts_y * scale).clamp(0.0, max_y);
        let speed = self.speed.moved(ms, (dx as f32).hypot(dy as f32));
        let (towards, pushing, counted_at_edge) = match self.edge {
            PointerEdge::Left => (-counts_x as i32, dx < 0, self.x <= 0.0),
            PointerEdge::Right => (counts_x as i32, dx > 0, self.x >= max_x),
        };
        // The phone's pixels towards the PC as counted, without Android's speeding up.
        let along = towards as f32 * scale;
        self.reach = if along > 0.0 {
            (self.reach - along * slowest_acceleration(speed)).max(0.0)
        } else {
            (self.reach - along * ANDROID_FASTEST).min(max_x)
        };
        self.towards_exit = (self.towards_exit + towards).max(0);
        // A phone that can't say where its pointer is can't correct the count
        // on the way, so it's asked only once the pointer can't be anywhere
        // but the edge.
        let at_edge = pushing && if self.count_only { self.surely_at_exit() } else { counted_at_edge };
        let pushing_out = at_edge || (!self.count_only && towards > 0 && self.towards_exit >= CHECK_COUNTS);
        Step { dx: counts_x as i32, dy: counts_y as i32, pushing_out }
    }

    /// Whether the phone's pointer, really at `at`, is at the edge facing the PC.
    pub fn at_exit(&self, at: PointerAt) -> bool {
        let max_x = self.screen.width.max(1) as f32 - 1.0;
        match self.edge {
            PointerEdge::Left => at.x <= 1.0,
            PointerEdge::Right => at.x >= max_x - 1.0,
        }
    }

    /// What the phone's answer to "where is your pointer?" means for the mouse.
    ///
    /// A phone that can't say is asked on the way towards the PC too (every
    /// [`CHECK_COUNTS`]), long before the count reaches the edge: that answer
    /// brings the mouse back only where the pointer can't be anywhere but the
    /// edge facing the PC, however much Android sped it up, and from then on
    /// only that edge asks (#892).
    pub fn answered(&mut self, answer: Answer) -> Report {
        match answer {
            Answer::At(at) => self.reported(at),
            Answer::CantSay => {
                self.count_only = true;
                self.towards_exit = 0;
                if self.surely_at_exit() { Report::AtExit } else { Report::Elsewhere }
            }
            Answer::Failed => Report::NoAnswer,
        }
    }

    /// Whether only the PC's count says where the phone's pointer is (the
    /// phone said it can't).
    pub fn count_only(&self) -> bool {
        self.count_only
    }

    /// Whether the phone's pointer can't be anywhere but the edge facing the
    /// PC, however much Android sped it up.
    fn surely_at_exit(&self) -> bool {
        self.reach <= 0.0
    }

    /// The phone said its pointer is at `at`, asked when the PC reckoned it
    /// at the edge facing the PC. Follows it from there unless it's coming back.
    pub fn reported(&mut self, at: PointerAt) -> Report {
        let moved_towards = std::mem::take(&mut self.towards_exit);
        if self.at_exit(at) {
            self.resync(at);
            // Just in, the pointer is still at that edge, and one move Android
            // sped up can throw it back there (#1225): the first such answer
            // before it was ever away is let pass, and the next brings the
            // mouse back.
            if !self.left_entry && !self.stray_passed {
                self.stray_passed = true;
                return Report::Elsewhere;
            }
            return Report::AtExit;
        }
        self.left_entry = true;
        let same =
            self.last_report.is_some_and(|last| (last.x - at.x).abs() < 1.0 && (last.y - at.y).abs() < 1.0);
        self.last_report = Some(at);
        self.resync(at);
        if same && moved_towards >= STUCK_COUNTS { Report::Stuck } else { Report::Elsewhere }
    }

    /// Where the phone says its pointer really is (Android moved it on its
    /// own, or acceleration was on).
    pub fn resync(&mut self, at: PointerAt) {
        let (max_x, max_y) = (self.screen.width.max(1) as f32 - 1.0, self.screen.height.max(1) as f32 - 1.0);
        self.x = at.x.clamp(0.0, max_x);
        self.y = at.y.clamp(0.0, max_y);
        self.reach = match self.edge {
            PointerEdge::Left => self.x,
            PointerEdge::Right => max_x - self.x,
        };
    }

    /// How far down the phone's screen the pointer is (0 to 1), to bring the
    /// PC's mouse back at the same height.
    pub fn height_fraction(&self) -> f32 {
        let max_y = (self.screen.height.max(1) as f32 - 1.0).max(1.0);
        (self.y / max_y).clamp(0.0, 1.0)
    }
}

/// What a key pressed on the PC does while its mouse is on the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    /// One of `mirror_keys`.
    Key(&'static str),
    /// Whatever text the key types with the modifiers held (the PC's
    /// keyboard layout says what).
    Text,
    /// Ctrl+V: types what's on the PC's clipboard.
    Paste,
    /// A new line, typed as text: Shift+Enter or Ctrl+Enter with "Enter
    /// sends messages" on.
    NewLine,
    /// Ctrl+Alt+Esc: the mouse comes back to the PC, wherever it is.
    Leave,
    /// Nothing on the phone.
    Ignore,
}

/// Windows virtual-key codes this needs (as numbers, so this file builds and
/// tests everywhere).
pub mod vk {
    pub const BACK: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const RETURN: u16 = 0x0D;
    pub const SHIFT: u16 = 0x10;
    pub const CONTROL: u16 = 0x11;
    pub const MENU: u16 = 0x12;
    pub const CAPITAL: u16 = 0x14;
    pub const ESCAPE: u16 = 0x1B;
    pub const SPACE: u16 = 0x20;
    pub const PRIOR: u16 = 0x21;
    pub const NEXT: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
    pub const DELETE: u16 = 0x2E;
    pub const A: u16 = 0x41;
    pub const C: u16 = 0x43;
    pub const V: u16 = 0x56;
    pub const X: u16 = 0x58;
    pub const LWIN: u16 = 0x5B;
    pub const RWIN: u16 = 0x5C;
    pub const LSHIFT: u16 = 0xA0;
    pub const RSHIFT: u16 = 0xA1;
    pub const LCONTROL: u16 = 0xA2;
    pub const RCONTROL: u16 = 0xA3;
    pub const LMENU: u16 = 0xA4;
    pub const RMENU: u16 = 0xA5;

    pub fn is_modifier(code: u16) -> bool {
        matches!(
            code,
            SHIFT | CONTROL | MENU | LSHIFT | RSHIFT | LCONTROL | RCONTROL | LMENU | RMENU | CAPITAL
        )
    }
}

/// What the key `code`, pressed with Ctrl and/or Alt held, does on the phone.
/// Ctrl and Alt together are AltGr on many layouts, so they still type.
pub fn key_action(code: u16, ctrl: bool, alt: bool) -> KeyAction {
    use nectarlink_core::mirror_keys as keys;
    if vk::is_modifier(code) {
        return KeyAction::Ignore;
    }
    if code == vk::ESCAPE && ctrl && alt {
        return KeyAction::Leave;
    }
    let plain = match code {
        vk::ESCAPE => Some(keys::BACK),
        vk::RETURN => Some(keys::ENTER),
        vk::BACK => Some(keys::BACKSPACE),
        vk::DELETE => Some(keys::DELETE),
        vk::LEFT => Some(keys::LEFT),
        vk::RIGHT => Some(keys::RIGHT),
        vk::UP => Some(keys::UP),
        vk::DOWN => Some(keys::DOWN),
        vk::TAB => Some(keys::TAB),
        vk::LWIN | vk::RWIN => Some(keys::HOME),
        _ => None,
    };
    if let Some(key) = plain {
        return if alt && !ctrl { KeyAction::Ignore } else { KeyAction::Key(key) };
    }
    match (ctrl, alt) {
        (true, false) => match code {
            vk::C => KeyAction::Key(keys::COPY),
            vk::X => KeyAction::Key(keys::CUT),
            vk::A => KeyAction::Key(keys::SELECT_ALL),
            vk::V => KeyAction::Paste,
            _ => KeyAction::Ignore,
        },
        // Alt shortcuts are the PC's, not text.
        (false, true) => KeyAction::Ignore,
        _ => KeyAction::Text,
    }
}

/// [`key_action`], with "Enter sends messages" (`enter_sends`) as in a
/// mirroring window (#1191): Enter presses the app's Send, and Shift+Enter or
/// Ctrl+Enter makes a new line. Alt+Enter stays the PC's.
pub fn phone_key_action(code: u16, ctrl: bool, alt: bool, shift: bool, enter_sends: bool) -> KeyAction {
    if enter_sends && code == vk::RETURN && !alt {
        return if ctrl || shift {
            KeyAction::NewLine
        } else {
            KeyAction::Key(nectarlink_core::mirror_keys::SEND)
        };
    }
    key_action(code, ctrl, alt)
}

/// Modifiers held on this PC, for another PC's keys (D432).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

impl Held {
    /// As `remote.input` names them.
    pub fn mods(self) -> Vec<nectarlink_core::KeyMod> {
        use nectarlink_core::KeyMod;
        [
            (self.ctrl, KeyMod::Ctrl),
            (self.alt, KeyMod::Alt),
            (self.shift, KeyMod::Shift),
            (self.win, KeyMod::Win),
        ]
        .into_iter()
        .filter_map(|(on, m)| on.then_some(m))
        .collect()
    }
}

/// What a key pressed on this PC does while its mouse is on another PC (D432).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PcKey {
    /// A named key (`remote_keys::NAMED`) or a letter or digit, with the
    /// modifiers held.
    Key(&'static str),
    /// Whatever text it types with the modifiers held (this PC's keyboard
    /// layout says what): letters, symbols, AltGr's characters.
    Text,
    /// Ctrl+Alt+Esc: the mouse comes back, wherever it is.
    Leave,
    /// Nothing over there: a modifier on its own.
    Ignore,
}

/// What `code` does on another PC with `held` down.
pub fn pc_key(code: u16, held: Held) -> PcKey {
    use nectarlink_core::remote_keys as keys;
    if vk::is_modifier(code) || code == vk::LWIN || code == vk::RWIN {
        return PcKey::Ignore;
    }
    if code == vk::ESCAPE && held.ctrl && held.alt {
        return PcKey::Leave;
    }
    let named = match code {
        vk::RETURN => Some(keys::ENTER),
        vk::BACK => Some(keys::BACKSPACE),
        vk::TAB => Some(keys::TAB),
        vk::ESCAPE => Some(keys::ESCAPE),
        vk::LEFT => Some(keys::LEFT),
        vk::RIGHT => Some(keys::RIGHT),
        vk::UP => Some(keys::UP),
        vk::DOWN => Some(keys::DOWN),
        vk::HOME => Some(keys::HOME),
        vk::END => Some(keys::END),
        vk::PRIOR => Some(keys::PAGE_UP),
        vk::NEXT => Some(keys::PAGE_DOWN),
        vk::DELETE => Some(keys::DELETE),
        0x70..=0x7B => Some(
            [
                keys::F1,
                keys::F2,
                keys::F3,
                keys::F4,
                keys::F5,
                keys::F6,
                keys::F7,
                keys::F8,
                keys::F9,
                keys::F10,
                keys::F11,
                keys::F12,
            ][(code - 0x70) as usize],
        ),
        vk::SPACE if held.ctrl || held.alt || held.win => Some(keys::SPACE),
        _ => None,
    };
    if let Some(key) = named {
        return PcKey::Key(key);
    }
    // Ctrl, Alt or Win with a letter or digit is a shortcut; Ctrl and Alt
    // together are AltGr on many layouts, which types.
    let shortcut = (held.ctrl || held.alt || held.win) && !(held.ctrl && held.alt && !held.win);
    if shortcut {
        const LETTERS: &str = "abcdefghijklmnopqrstuvwxyz";
        const DIGITS: &str = "0123456789";
        return match code {
            0x41..=0x5A => PcKey::Key(&LETTERS[(code - 0x41) as usize..=(code - 0x41) as usize]),
            0x30..=0x39 => PcKey::Key(&DIGITS[(code - 0x30) as usize..=(code - 0x30) as usize]),
            _ => PcKey::Ignore,
        };
    }
    PcKey::Text
}

/// One wheel event of `delta` (120 a notch) added to what's left over from
/// the last ones: the whole notches to scroll now. A touchpad sends small
/// steps that only make a notch together; turning the other way drops the
/// rest, so it answers at once.
pub fn wheel_notches(rest: &mut i32, delta: i32) -> i32 {
    if delta.signum() != 0 && rest.signum() == -delta.signum() {
        *rest = 0;
    }
    *rest += delta;
    let notches = *rest / 120;
    *rest -= notches * 120;
    notches
}

#[cfg(test)]
mod tests {

    #[test]
    fn keys_for_another_pc() {
        use nectarlink_core::{KeyMod, remote_keys};
        let none = Held::default();
        let ctrl = Held { ctrl: true, ..none };
        let shift = Held { shift: true, ..none };
        assert_eq!(pc_key(vk::RETURN, none), PcKey::Key("enter"));
        assert_eq!(pc_key(vk::LEFT, shift), PcKey::Key("left"));
        assert_eq!(pc_key(0x73, Held { alt: true, ..none }), PcKey::Key("f4"));
        assert_eq!(pc_key(0x43, ctrl), PcKey::Key("c"));
        assert_eq!(pc_key(0x35, Held { win: true, ..none }), PcKey::Key("5"));
        // Plain letters and AltGr type.
        assert_eq!(pc_key(0x43, none), PcKey::Text);
        assert_eq!(pc_key(0x45, Held { ctrl: true, alt: true, ..none }), PcKey::Text);
        assert_eq!(pc_key(vk::SPACE, none), PcKey::Text);
        assert_eq!(pc_key(vk::SPACE, ctrl), PcKey::Key("space"));
        assert_eq!(pc_key(vk::ESCAPE, Held { ctrl: true, alt: true, ..none }), PcKey::Leave);
        assert_eq!(pc_key(vk::LSHIFT, shift), PcKey::Ignore);
        assert_eq!(pc_key(vk::LWIN, none), PcKey::Ignore);
        // Every key it sends is one remote.input takes, with the modifiers held.
        for code in 0x08..=0x7Bu16 {
            for held in [none, ctrl, shift, Held { alt: true, win: true, ..none }] {
                if let PcKey::Key(key) = pc_key(code, held) {
                    assert!(remote_keys::is_valid(key, &held.mods()), "{key} {:?}", held.mods());
                }
            }
        }
        assert_eq!(Held { ctrl: true, shift: true, ..none }.mods(), vec![KeyMod::Ctrl, KeyMod::Shift]);
    }

    use super::*;

    #[test]
    fn small_wheel_steps_add_up_to_notches() {
        let mut rest = 0;
        assert_eq!(wheel_notches(&mut rest, 40), 0);
        assert_eq!(wheel_notches(&mut rest, 40), 0);
        assert_eq!(wheel_notches(&mut rest, 40), 1, "three touchpad steps make a notch");
        assert_eq!(rest, 0);
        assert_eq!(wheel_notches(&mut rest, 360), 3, "a mouse's notches go through as they are");
        assert_eq!(wheel_notches(&mut rest, -240), -2);
        assert_eq!(wheel_notches(&mut rest, 100), 0);
        assert_eq!(wheel_notches(&mut rest, -100), 0, "turning back drops what was left");
        assert_eq!(rest, -100);
        assert_eq!(wheel_notches(&mut rest, -20), -1);
    }

    #[test]
    fn keys_do_on_the_phone_what_they_do_in_a_mirror_window() {
        use nectarlink_core::mirror_keys as keys;
        assert_eq!(key_action(vk::RETURN, false, false), KeyAction::Key(keys::ENTER));
        assert_eq!(key_action(vk::ESCAPE, false, false), KeyAction::Key(keys::BACK));
        assert_eq!(key_action(vk::LWIN, false, false), KeyAction::Key(keys::HOME));
        assert_eq!(key_action(vk::C, true, false), KeyAction::Key(keys::COPY));
        assert_eq!(key_action(vk::V, true, false), KeyAction::Paste);
        assert_eq!(key_action(0x51, true, false), KeyAction::Ignore, "Ctrl+Q isn't text");
        assert_eq!(key_action(0x51, false, false), KeyAction::Text);
        assert_eq!(key_action(0x51, true, true), KeyAction::Text, "AltGr types");
        assert_eq!(key_action(0x51, false, true), KeyAction::Ignore, "Alt+Q is a shortcut");
        assert_eq!(key_action(vk::LSHIFT, false, false), KeyAction::Ignore);
        assert_eq!(key_action(vk::ESCAPE, true, true), KeyAction::Leave, "the way back, always");
    }

    #[test]
    fn enter_sends_presses_send_and_a_modifier_makes_a_new_line() {
        use nectarlink_core::mirror_keys as keys;
        let on = |code, ctrl, alt, shift| phone_key_action(code, ctrl, alt, shift, true);
        assert_eq!(on(vk::RETURN, false, false, false), KeyAction::Key(keys::SEND));
        assert_eq!(on(vk::RETURN, false, false, true), KeyAction::NewLine, "Shift+Enter");
        assert_eq!(on(vk::RETURN, true, false, false), KeyAction::NewLine, "Ctrl+Enter");
        assert_eq!(on(vk::RETURN, false, true, false), KeyAction::Ignore, "Alt+Enter is the PC's");
        assert_eq!(on(0x51, false, false, false), KeyAction::Text, "other keys as before");
        assert_eq!(on(vk::ESCAPE, true, true, false), KeyAction::Leave);
        let off = |code, ctrl, alt, shift| phone_key_action(code, ctrl, alt, shift, false);
        assert_eq!(off(vk::RETURN, false, false, false), KeyAction::Key(keys::ENTER));
        assert_eq!(off(vk::RETURN, false, false, true), KeyAction::Key(keys::ENTER), "off, Enter is Enter");
        assert_eq!(off(vk::RETURN, true, false, false), KeyAction::Key(keys::ENTER));
    }

    const SCREEN: Bounds = Bounds { left: -1920, top: 0, right: 2560, bottom: 1440 };

    #[test]
    fn a_push_against_the_edge_goes_over_and_a_pass_along_it_does_not() {
        let mut watch = EdgeWatch::new(Side::Right);
        // Moving towards the edge isn't a push yet.
        assert!(!watch.moved(2500, 700, SCREEN));
        assert!(!watch.moved(2559, 700, SCREEN));
        assert!(!watch.moved(2559, 701, SCREEN));
        assert!(watch.moved(2559, 701, SCREEN), "three moves pressed against it");

        // Sliding down the edge to a corner isn't.
        let mut watch = EdgeWatch::new(Side::Right);
        for y in (0..400).step_by(20) {
            assert!(!watch.moved(2559, y, SCREEN));
        }
        // The left edge is the left of the leftmost screen.
        let mut watch = EdgeWatch::new(Side::Left);
        assert!(!watch.moved(0, 300, SCREEN), "the main screen's left edge isn't the PC's");
        assert!(!watch.moved(-1920, 300, SCREEN));
        assert!(!watch.moved(-1920, 300, SCREEN));
        assert!(watch.moved(-1920, 300, SCREEN));
    }

    #[test]
    fn three_steady_pushes_can_overshoot_by_different_amounts() {
        for (side, [a, b, c]) in [(Side::Right, [2559, 2565, 2561]), (Side::Left, [-1925, -1920, -1923])] {
            let mut watch = EdgeWatch::new(side);
            assert!(!watch.moved(a, 300, SCREEN));
            assert!(!watch.moved(b, 301, SCREEN));
            assert!(watch.moved(c, 300, SCREEN));
        }
    }

    #[test]
    fn a_local_drag_interrupts_the_edge_push() {
        let mut watch = EdgeWatch::new(Side::Right);
        assert!(!watch.moved(2559, 700, SCREEN));
        assert!(!watch.moved(2559, 700, SCREEN));
        watch.clear_push();
        assert!(!watch.moved(2559, 700, SCREEN));
        assert!(!watch.moved(2559, 700, SCREEN));
        assert!(watch.moved(2559, 700, SCREEN));
    }

    #[test]
    fn back_from_the_phone_it_has_to_leave_the_edge_before_going_over_again() {
        let mut watch = EdgeWatch::new(Side::Right);
        watch.disarm();
        for _ in 0..10 {
            assert!(!watch.moved(2559, 700, SCREEN));
        }
        assert!(!watch.moved(2559 - REARM, 700, SCREEN), "far enough back");
        assert!(!watch.moved(2559, 700, SCREEN));
        assert!(!watch.moved(2559, 700, SCREEN));
        assert!(watch.moved(2559, 700, SCREEN));
    }

    #[test]
    fn heights_map_between_screens() {
        assert_eq!(fraction(0, 0, 1440), 0.0);
        assert_eq!(fraction(1439, 0, 1440), 1.0);
        assert_eq!(at_fraction(0.5, 0, 1001), 500);
        assert_eq!(at_fraction(fraction(720, 0, 1441), 0, 1441), 720);
        assert_eq!(at_fraction(2.0, 100, 200), 199, "never past the screen");
    }

    #[test]
    fn the_cursor_comes_back_on_the_edge_it_left_at_the_height_it_left_the_phone_at() {
        let main = Bounds { left: 0, top: 0, right: 1920, bottom: 1080 };
        // Over the left edge, a third of the way down; back at the top of
        // the phone's edge, and at the bottom.
        assert_eq!(return_point((0, 360), Some(0.0), main), (0, 0));
        assert_eq!(return_point((0, 360), Some(1.0), main), (0, 1079));
        assert_eq!(return_point((0, 360), Some(0.5), main), (0, 540));
        // Over the right edge of the right-hand screen of two.
        let right = Bounds { left: 1920, top: -200, right: 4480, bottom: 1240 };
        assert_eq!(return_point((4479, 100), Some(0.25), right), (4479, 160));
        // Never past the screen, whatever the phone said.
        assert_eq!(return_point((4479, 100), Some(1.5), right), (4479, 1239));
        assert_eq!(return_point((4479, 100), Some(-0.5), right), (4479, -200));
        // The phone went away: where it went over.
        assert_eq!(return_point((0, 360), None, main), (0, 360));
    }

    #[test]
    fn the_cursor_hides_only_while_the_mouse_is_on_the_phone_and_the_setting_is_on() {
        // The mouse goes over: hidden, unless the setting is off.
        assert!(hides_cursor(true, true));
        assert!(!hides_cursor(true, false));
        // Every way back to the PC (at the edge, Ctrl+Alt+Esc, the phone
        // lost, stopped) clears "on the phone": shown again, whatever the setting.
        assert!(!hides_cursor(false, true));
        assert!(!hides_cursor(false, false));
    }

    #[test]
    fn the_mouse_comes_back_at_the_height_it_left_the_phone_at() {
        // A 1080x2400 phone beside a 1920x1080 screen: 10% down the phone's
        // edge is 10% down the screen's, not the middle of the screen.
        let mut on = OnPhone::new(phone(), PointerEdge::Right, 0.5);
        on.resync(PointerAt { x: 1079.0, y: 239.9 });
        assert_eq!(at_fraction(on.height_fraction(), 0, 1080), 108);
        on.resync(PointerAt { x: 1079.0, y: 2399.0 });
        assert_eq!(at_fraction(on.height_fraction(), 0, 1080), 1079);
        // On a second screen below the first.
        on.resync(PointerAt { x: 1079.0, y: 1199.5 });
        assert_eq!(at_fraction(on.height_fraction(), 1080, 2520), 1800);
        // And in, at the height it left the PC.
        let on = OnPhone::new(phone(), PointerEdge::Right, fraction(108, 0, 1080));
        assert!((on.height_fraction() - 0.1).abs() < 0.001);
    }

    #[test]
    fn queued_edge_moves_stop_at_the_first_parked_move() {
        for dx in [-1280, 1279] {
            let mut edge = Some((dx, -100));
            assert!(queued_edge_move(&mut edge, (dx + 5, -98)));
            assert!(queued_edge_move(&mut edge, (dx, -100)));
            assert!(!queued_edge_move(&mut edge, (3, -1)));
            assert!(!queued_edge_move(&mut edge, (dx, -100)));
        }
    }

    #[test]
    fn a_move_worked_out_from_the_held_cursor_is_caught_after_coming_back() {
        let park = (960, 540);
        let edge = (0, 108);
        // Windows had worked it out from the middle of the screen, where the
        // cursor was held: it would put the cursor back there.
        assert!(held_move((967, 541), edge, park));
        assert!(held_move((955, 530), edge, park));
        // Worked out from the edge, where the cursor is now: it goes.
        assert!(!held_move((7, 109), edge, park));
        assert!(!held_move((0, 100), edge, park));
        // A fast flick from the edge, most of the way to the middle, still goes.
        assert!(!held_move((300, 200), edge, park));
        // The cursor couldn't be put at the edge: nothing to tell apart.
        assert!(!held_move((967, 541), park, park));
    }

    #[test]
    fn moves_queued_while_a_send_was_slow_all_reach_the_phone() {
        let most = PointerMove::MAX_COUNTS;
        let mv = |dx: i32, dy: i32| PointerMove { dx, dy, buttons: 1, wheel: 0 };
        let mut into = mv(10, -4);
        assert_eq!(merge_move(&mut into, mv(5, 6)), None);
        assert_eq!(into, mv(15, 2));
        // Past what one move carries: the rest goes next, none dropped.
        let mut into = mv(most - 100, 0);
        let rest = merge_move(&mut into, mv(300, -20)).unwrap();
        assert_eq!(into, mv(most, -20));
        assert_eq!(rest, mv(200, 0));
        let mut into = mv(-most, -most);
        let rest = merge_move(&mut into, mv(-1, -2)).unwrap();
        assert_eq!((into.dx, into.dy, rest.dx, rest.dy), (-most, -most, -1, -2));
        // One move too long by itself is split too.
        let mut into = mv(most + 37, 0);
        let rest = merge_move(&mut into, mv(0, 0)).unwrap();
        assert_eq!((into.dx, rest.dx), (most, 37));
        assert!(into.is_valid() && rest.is_valid());
    }

    fn phone() -> PointerScreen {
        PointerScreen { width: 1080, height: 2400, scale: 2.0 }
    }

    #[test]
    fn a_phone_pointer_that_doesnt_move_lets_the_mouse_come_back() {
        let mut on = OnPhone::new(phone(), PointerEdge::Left, 0.5);
        let at = |x: f32, y: f32| PointerAt { x, y };
        // Android moved it on its own: followed from there.
        assert_eq!(on.reported(at(300.0, 900.0)), Report::Elsewhere);
        // Barely moved towards the PC since: the same place is no surprise.
        on.moved(-10, 0, 0);
        assert_eq!(on.reported(at(300.0, 900.0)), Report::Elsewhere);
        // Moved well towards the PC since, yet the phone says the same place.
        on.moved(-100, 0, 0);
        assert_eq!(on.reported(at(300.0, 900.0)), Report::Stuck);
        // Somewhere new is followed again, and the edge brings it back.
        assert_eq!(on.reported(at(500.0, 100.0)), Report::Elsewhere);
        assert_eq!(on.reported(at(0.0, 100.0)), Report::AtExit);
    }

    #[test]
    fn one_stray_answer_at_the_edge_just_after_coming_in_keeps_the_mouse() {
        let at = |x: f32, y: f32| PointerAt { x, y };
        // Just in at the left edge, one move thrown back to it (#1225): it stays.
        let mut on = OnPhone::new(phone(), PointerEdge::Left, 0.5);
        on.moved(-4, 0, 0);
        assert_eq!(on.reported(at(0.0, 1200.0)), Report::Elsewhere);
        // Pushed on against the edge, the next answer brings it back.
        on.moved(-4, 0, 0);
        assert_eq!(on.reported(at(0.0, 1200.0)), Report::AtExit);

        // Once the pointer has been away from the edge, the first answer counts.
        let mut on = OnPhone::new(phone(), PointerEdge::Right, 0.5);
        assert_eq!(on.reported(at(500.0, 1200.0)), Report::Elsewhere);
        assert_eq!(on.reported(at(1079.0, 1200.0)), Report::AtExit);
    }

    #[test]
    fn going_towards_the_pc_it_checks_with_the_phone_before_its_count_reaches_the_edge() {
        // The PC reckons the pointer far from the edge, as after drift.
        let mut on = OnPhone::new(phone(), PointerEdge::Left, 0.5);
        on.resync(PointerAt { x: 900.0, y: 1200.0 });
        // 2 pixels a count: 38 counts towards the PC, no check yet.
        assert!(!on.moved(-76, 0, 0).pushing_out);
        // Past 40: asks, though the count says it's nowhere near the edge.
        assert!(on.moved(-6, 0, 0).pushing_out);
        // Away from the PC never asks.
        let mut away = OnPhone::new(phone(), PointerEdge::Left, 0.5);
        assert!(!away.moved(400, 0, 0).pushing_out);
    }

    #[test]
    fn a_phone_that_cant_say_keeps_the_mouse_until_the_count_reaches_the_edge() {
        // Phone on the PC's right: the mouse goes back out at its left edge.
        let mut on = OnPhone::new(phone(), Side::Right.phone_edge(), 0.5);
        // Well into the phone, then 40 counts back towards the PC: it asks.
        on.moved(1000, 0, 0);
        let step = on.moved(-80, 0, 0);
        assert!(step.pushing_out);
        // The phone can't say (Android 13): the count is far from the edge,
        // so the mouse stays on the phone (#892).
        assert_eq!(on.answered(Answer::CantSay), Report::Elsewhere);
        assert!(on.count_only());
        // From now on it isn't asked on the way, however far it goes.
        for _ in 0..9 {
            assert!(!on.moved(-80, 0, 0).pushing_out, "asked again on the way");
        }
        assert!(!on.moved(80, 0, 0).pushing_out);
        // At the edge, pushing on, it asks, and the count brings it back.
        on.moved(-10_000, 0, 0);
        assert!(on.moved(-4, 0, 0).pushing_out, "at the edge it still asks");
        assert_eq!(on.answered(Answer::CantSay), Report::AtExit);
    }

    #[test]
    fn a_phone_that_doesnt_answer_gives_the_mouse_back() {
        let mut on = OnPhone::new(phone(), PointerEdge::Left, 0.5);
        on.moved(400, 0, 0);
        assert_eq!(on.answered(Answer::Failed), Report::NoAnswer);
        assert!(!on.count_only(), "no answer isn't the phone saying it can't tell");
        // A phone that answers is followed as before.
        let at = PointerAt { x: 300.0, y: 900.0 };
        assert_eq!(on.answered(Answer::At(at)), Report::Elsewhere);
        assert_eq!(on.answered(Answer::At(PointerAt { x: 0.0, y: 900.0 })), Report::AtExit);
    }

    #[test]
    fn the_phones_pointer_moves_the_pcs_pixels_in_whole_counts() {
        let mut on = OnPhone::new(phone(), PointerEdge::Left, 0.5);
        assert_eq!(on.height_fraction(), 0.5);
        // 3 pixels at 2 a count: 1 count now, the half kept.
        assert_eq!(on.moved(3, 0, 0), Step { dx: 1, dy: 0, pushing_out: false });
        assert_eq!(on.moved(1, 0, 0), Step { dx: 1, dy: 0, pushing_out: false });
        assert_eq!(on.moved(0, -5, 0), Step { dx: 0, dy: -2, pushing_out: false });
        // Far down stays on the screen.
        on.moved(0, 100_000, 0);
        assert_eq!(on.height_fraction(), 1.0);
    }

    #[test]
    fn it_comes_back_only_from_the_edge_facing_the_pc() {
        // Phone on the PC's right: the mouse comes in, and goes back out, at its left edge.
        let mut on = OnPhone::new(phone(), Side::Right.phone_edge(), 0.2);
        assert!(!on.moved(40, 0, 0).pushing_out, "into the phone");
        assert!(!on.moved(-20, 0, 0).pushing_out, "not at the edge yet");
        assert!(on.moved(-40, 0, 0).pushing_out, "at the edge, pushing towards the PC");
        assert!(!on.moved(0, 10, 0).pushing_out, "only while it pushes");
        // The far edge is just an edge.
        on.moved(10_000, 0, 0);
        assert!(!on.moved(10, 0, 0).pushing_out);

        // Android says the pointer is elsewhere: believe it.
        assert!(!on.at_exit(PointerAt { x: 300.0, y: 10.0 }));
        on.resync(PointerAt { x: 300.0, y: 1200.0 });
        assert!(!on.moved(-2, 0, 0).pushing_out);
        assert!(on.at_exit(PointerAt { x: 0.0, y: 1200.0 }));

        let mut left = OnPhone::new(phone(), Side::Left.phone_edge(), 0.0);
        assert!(left.moved(10, 0, 0).pushing_out, "comes in at the right edge, which faces the PC");
        assert!(left.at_exit(PointerAt { x: 1079.0, y: 0.0 }));
    }

    #[test]
    fn android_speeds_a_mouse_up_with_how_fast_it_moves() {
        assert_eq!(android_acceleration(0.0), 1.0);
        assert_eq!(android_acceleration(500.0), 1.0);
        assert_eq!(android_acceleration(1750.0), 2.0);
        assert_eq!(android_acceleration(3000.0), 3.0);
        assert_eq!(android_acceleration(20_000.0), 3.0);
        // The phone may see the PC's moves spread out: at half their speed.
        assert_eq!(slowest_acceleration(1000.0), 1.0);
        assert_eq!(slowest_acceleration(6000.0), 3.0);
    }

    #[test]
    fn the_mouse_speed_is_measured_over_its_last_moves() {
        let mut speed = Speed::default();
        assert_eq!(speed.moved(1000, 8.0), 0.0, "one move tells no speed");
        assert_eq!(speed.moved(1008, 8.0), 1000.0);
        for at in (1016..=1072).step_by(8) {
            speed.moved(at, 8.0);
        }
        assert_eq!(speed.moved(1080, 8.0), 1000.0);
        // After a pause the moves before it don't count.
        assert_eq!(speed.moved(1500, 8.0), 0.0);
        // The hook's clock wraps.
        let mut speed = Speed::default();
        speed.moved(u32::MAX - 3, 4.0);
        assert_eq!(speed.moved(4, 16.0), 2000.0);
    }

    /// A tablet or phone on Android 13 for the tests: it can't say where its
    /// pointer is, and Android speeds the pointer up with how fast the moves
    /// reach it.
    struct Android13 {
        x: f32,
        width: f32,
        scale: f32,
        /// Its own measure of how fast the moves come.
        speed: Speed,
        /// The speed the phone sees, as a share of the PC's: the network may
        /// spread the moves out (down to half) or bunch them up.
        seen: f32,
    }

    impl Android13 {
        fn new(screen: PointerScreen, side: Side, seen: f32) -> Self {
            let width = screen.width as f32;
            let x = match side.phone_edge() {
                PointerEdge::Left => 0.0,
                PointerEdge::Right => width - 1.0,
            };
            Android13 { x, width, scale: screen.scale, speed: Speed::default(), seen }
        }

        /// `counts` came for a move the PC's mouse made, `pc_pixels` long at `ms`.
        fn counts(&mut self, counts: i32, pc_pixels: f32, ms: u32) {
            let speed = self.speed.moved(ms, pc_pixels) * self.seen;
            let moved = counts as f32 * self.scale * android_acceleration(speed);
            self.x = (self.x + moved).clamp(0.0, self.width - 1.0);
        }

        /// How far the pointer is from the edge facing the PC.
        fn distance_to_exit(&self, side: Side) -> f32 {
            match side.phone_edge() {
                PointerEdge::Left => self.x,
                PointerEdge::Right => self.width - 1.0 - self.x,
            }
        }
    }

    /// The PC's mouse on an [`Android13`], handled as the flow handles it.
    struct Hand {
        on: OnPhone,
        phone: Android13,
        side: Side,
        ms: u32,
    }

    impl Hand {
        fn new(screen: PointerScreen, side: Side, seen: f32) -> Self {
            Hand {
                on: OnPhone::new(screen, side.phone_edge(), 0.5),
                phone: Android13::new(screen, side, seen),
                side,
                ms: 1000,
            }
        }

        /// `steps` moves of `px` of the PC's pixels towards the PC (below 0:
        /// away from it), one every 8 ms. Every check finds the phone can't
        /// say. After how many moves the mouse came back, if it did, which
        /// it may only with the phone's pointer at the edge facing the PC.
        fn towards_pc(&mut self, px: i32, steps: usize) -> Option<usize> {
            let dx = match self.side {
                Side::Right => -px,
                Side::Left => px,
            };
            for i in 1..=steps {
                self.ms = self.ms.wrapping_add(8);
                let step = self.on.moved(dx, 0, self.ms);
                self.phone.counts(step.dx, dx.unsigned_abs() as f32, self.ms);
                let off = self.phone.distance_to_exit(self.side);
                assert!(self.on.reach + 0.5 >= off, "the pointer is {off} px out, past {}", self.on.reach);
                if step.pushing_out && self.on.answered(Answer::CantSay) == Report::AtExit {
                    assert!(off < 1.0, "came back with the pointer {off} px from the edge");
                    return Some(i);
                }
            }
            None
        }
    }

    #[test]
    fn a_quick_way_onto_the_tablet_and_a_slow_way_back_keeps_the_mouse_there() {
        // #892: a Galaxy Tab S9 Ultra on Android 13, in landscape, on the PC's right.
        let screen = PointerScreen { width: 2960, height: 1848, scale: 1.0 };
        let mut hand = Hand::new(screen, Side::Right, 1.0);
        // A quick sweep 800 pixels in: Android takes the pointer near 3 times as far.
        assert_eq!(hand.towards_pc(-40, 20), None);
        assert!(hand.phone.distance_to_exit(Side::Right) > 2000.0);
        // Slowly back the 800 pixels: the count is at the edge, the pointer far from it.
        assert_eq!(hand.towards_pc(2, 400), None);
        assert_eq!(hand.on.x, 0.0, "the count says the edge");
        let off = hand.phone.distance_to_exit(Side::Right);
        assert!(off > 1000.0, "the pointer is {off} px from it");
        // On towards the PC, the mouse stays until the pointer is at the edge,
        // and comes back soon after.
        let moves = hand.towards_pc(2, 2000).expect("comes back at the edge");
        assert!(moves as f32 * 2.0 < off + 300.0, "{moves} moves of 2 px for {off} px");
    }

    #[test]
    fn on_android_13_the_mouse_comes_back_only_once_the_pointer_is_at_the_edge() {
        // Tablets and phones in landscape and portrait, the #892 tablet first.
        let screens = [(2960, 1848), (1848, 2960), (2560, 1600), (1600, 2560), (1080, 2400), (2400, 1080)];
        // Android's pointer speed -4, 0, 3 and 7: 2^(speed / 4) pixels a count.
        let scales = [0.5, 1.0, 2f32.powf(0.75), 2f32.powf(1.75)];
        // Windows at 100, 150 and 200 %: the same hand moves more of the PC's pixels.
        let pc_scales = [1.0f32, 1.5, 2.0];
        for (width, height) in screens {
            for scale in scales {
                for pc in pc_scales {
                    for side in [Side::Left, Side::Right] {
                        for seen in [0.5, 1.0, 3.0] {
                            let screen = PointerScreen { width, height, scale };
                            let mut hand = Hand::new(screen, side, seen);
                            let px = |hand_px: f32| (hand_px * pc).round() as i32;
                            let push = px(40.0);
                            let push_moves = (width as f32 / (push as f32 - 4.0)).ceil() as usize + 3;
                            // In quickly, about slowly, back slowly, then a quick
                            // push against the edge facing the PC.
                            let back = hand.towards_pc(-px(40.0), 25).is_some()
                                || hand.towards_pc(px(2.0), 300).is_some()
                                || hand.towards_pc(-px(3.0), 40).is_some()
                                || hand.towards_pc(px(1.0), 200).is_some()
                                || hand.towards_pc(-px(20.0), 10).is_some()
                                || hand.towards_pc(push, push_moves).is_some();
                            assert!(
                                back,
                                "never came back: {width}x{height} at {scale}, PC {pc}, {side:?}, seen {seen}"
                            );
                        }
                    }
                }
            }
        }
    }
}
