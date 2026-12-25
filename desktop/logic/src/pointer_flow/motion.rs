// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::collections::VecDeque;

use nectarlink_core::{PointerAt, PointerEdge, PointerMove, PointerScreen};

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
pub(super) fn android_acceleration(speed: f32) -> f32 {
    let between = ((speed - ANDROID_SLOW) / (ANDROID_FAST - ANDROID_SLOW)).clamp(0.0, 1.0);
    1.0 + between * (ANDROID_FASTEST - 1.0)
}

/// The least Android can have sped up a move the PC made at `speed`. The
/// phone measures the speed itself, as the moves reach it, and the network
/// can spread them out, so it's taken at half the PC's.
pub(super) fn slowest_acceleration(speed: f32) -> f32 {
    android_acceleration(speed / 2.0)
}

/// The most Android can have sped up a move the PC made at `speed` (0: it
/// can't tell). Moves held up on the way reach the phone bunched together,
/// which looks faster there, so it's taken at three times the PC's. Taking
/// every move for the fastest there is would have the PC's mouse push on at
/// the phone's edge for a second after a slow way in (#1411).
pub(super) fn fastest_acceleration(speed: f32) -> f32 {
    if speed > 0.0 { android_acceleration(speed * 3.0) } else { ANDROID_FASTEST }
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
pub(super) struct Speed {
    /// When each move came (ms, the hook's clock) and how far it went (pixels).
    moves: VecDeque<(u32, f32)>,
}

impl Speed {
    /// The mouse moved `distance` pixels at `ms`: its speed now, in pixels a
    /// second, or 0 when it can't tell yet (which counts as slow).
    pub(super) fn moved(&mut self, ms: u32, distance: f32) -> f32 {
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

/// The last column and row of `screen`.
fn last_pixel(screen: &PointerScreen) -> (f32, f32) {
    (screen.width.max(1) as f32 - 1.0, screen.height.max(1) as f32 - 1.0)
}

/// The phone's pointer, as the PC follows it.
#[derive(Debug, Clone)]
pub struct OnPhone {
    screen: PointerScreen,
    edge: PointerEdge,
    pub(super) x: f32,
    pub(super) y: f32,
    carry_x: f32,
    carry_y: f32,
    /// Where the phone last said its pointer was, short of the edge.
    last_report: Option<PointerAt>,
    /// Counts sent towards the edge facing the PC since the phone last said
    /// where its pointer was (never below 0).
    towards_exit: i32,
    /// The phone said it can't tell where its pointer is (Android 13 and
    /// older list no mouse position, and some Android 14 OEM builds omit it):
    /// only the count says, so the PC brings the mouse back directly once the
    /// furthest the pointer could be ([`OnPhone::reach`]) is the edge facing
    /// the PC, without asking `pointer.where` again (#892, #1455).
    count_only: bool,
    /// The furthest from the edge facing the PC the phone's pointer could be,
    /// in its pixels. Android up to 14 speeds the pointer up as the mouse moves
    /// faster, up to [`ANDROID_FASTEST`] times, so the count alone runs behind
    /// it: in fast and back slowly, the count reaches the edge with the pointer
    /// still far from it (#892). Away from the PC this counts each move at the
    /// fastest Android could have taken it at that speed, back towards it at
    /// the slowest.
    pub(super) reach: f32,
    /// The PC's mouse speed, for how much Android sped its moves up.
    speed: Speed,
    /// The phone has said its pointer is away from the edge facing the PC
    /// since it came in there.
    left_entry: bool,
    /// An answer that it's at that edge before then was already let pass.
    stray_passed: bool,
    /// Since when (the hook's clock) the mouse has been pushing on at the edge
    /// facing the PC, as counted.
    at_exit_since: Option<u32>,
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
    /// The pointer came in at `edge`, `along` (0 to 1) of the way along it.
    pub fn new(screen: PointerScreen, edge: PointerEdge, along: f32) -> Self {
        let (max_x, max_y) = last_pixel(&screen);
        let along = along.clamp(0.0, 1.0);
        let (x, y) = match edge {
            PointerEdge::Left => (0.0, along * max_y),
            PointerEdge::Right => (max_x, along * max_y),
            PointerEdge::Top => (along * max_x, 0.0),
            PointerEdge::Bottom => (along * max_x, max_y),
        };
        OnPhone {
            screen,
            edge,
            x,
            y,
            carry_x: 0.0,
            carry_y: 0.0,
            last_report: None,
            towards_exit: 0,
            count_only: false,
            reach: 0.0,
            speed: Speed::default(),
            left_entry: false,
            stray_passed: false,
            at_exit_since: None,
        }
    }

    /// Starts counting without asking the phone where its pointer is, when
    /// this phone already said it can't during the current connection (#1455).
    pub fn with_count_only(mut self) -> Self {
        self.count_only = true;
        self
    }

    /// How far (`x`, `y`) is from the edge facing the PC, in the phone's pixels.
    fn distance_to_exit(&self, x: f32, y: f32) -> f32 {
        let (max_x, max_y) = last_pixel(&self.screen);
        match self.edge {
            PointerEdge::Left => x,
            PointerEdge::Right => max_x - x,
            PointerEdge::Top => y,
            PointerEdge::Bottom => max_y - y,
        }
    }

    /// The furthest from that edge there is.
    fn furthest(&self) -> f32 {
        let (max_x, max_y) = last_pixel(&self.screen);
        if self.edge.is_level() { max_y } else { max_x }
    }

    /// How much of a move goes towards that edge.
    fn towards(&self, dx: i32, dy: i32) -> i32 {
        match self.edge {
            PointerEdge::Left => dx.saturating_neg(),
            PointerEdge::Right => dx,
            PointerEdge::Top => dy.saturating_neg(),
            PointerEdge::Bottom => dy,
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
        let (max_x, max_y) = last_pixel(&self.screen);
        self.x = (self.x + counts_x * scale).clamp(0.0, max_x);
        self.y = (self.y + counts_y * scale).clamp(0.0, max_y);
        let speed = self.speed.moved(ms, (dx as f32).hypot(dy as f32));
        let towards = self.towards(counts_x as i32, counts_y as i32);
        let pushing = self.towards(dx, dy) > 0;
        let counted_at_edge = self.distance_to_exit(self.x, self.y) <= 0.0;
        if !counted_at_edge {
            self.at_exit_since = None;
        } else if pushing {
            self.at_exit_since.get_or_insert(ms);
        }
        // The phone's pixels towards the PC as counted, without Android's speeding up.
        let along = towards as f32 * scale;
        self.reach = if along > 0.0 {
            (self.reach - along * slowest_acceleration(speed)).max(0.0)
        } else {
            (self.reach - along * fastest_acceleration(speed)).min(self.furthest())
        };
        self.towards_exit = (self.towards_exit + towards).max(0);
        // A phone that can't say where its pointer is can't correct the count
        // on the way, so `pushing_out` triggers only once the pointer can't be
        // anywhere but the edge (where the caller brings the mouse back without
        // asking again).
        let at_edge = pushing && if self.count_only { self.surely_at_exit() } else { counted_at_edge };
        let pushing_out = at_edge || (!self.count_only && towards > 0 && self.towards_exit >= CHECK_COUNTS);
        Step { dx: counts_x as i32, dy: counts_y as i32, pushing_out }
    }

    /// Whether the phone's pointer, really at `at`, is at the edge facing the PC.
    pub fn at_exit(&self, at: PointerAt) -> bool {
        self.distance_to_exit(at.x, at.y) <= 1.0
    }

    /// What the phone's answer to "where is your pointer?" means for the mouse.
    ///
    /// A phone that can't say is asked on the way towards the PC too (every
    /// [`CHECK_COUNTS`]), long before the count reaches the edge: that answer
    /// brings the mouse back only where the pointer can't be anywhere but the
    /// edge facing the PC, however much Android sped it up, and from then on
    /// [`OnPhone::count_only`] stays set so the caller comes back at that edge
    /// without asking again (#892, #1455).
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
        let (max_x, max_y) = last_pixel(&self.screen);
        self.x = at.x.clamp(0.0, max_x);
        self.y = at.y.clamp(0.0, max_y);
        self.reach = self.distance_to_exit(self.x, self.y);
    }

    /// How long, at `now` (the hook's clock), the mouse has been pushing on at
    /// the edge facing the PC, for the log: what the way back took (#1411).
    pub fn at_exit_ms(&self, now: u32) -> Option<u32> {
        self.at_exit_since.map(|since| now.wrapping_sub(since)).filter(|&ms| ms <= u32::MAX / 2)
    }

    /// How far along the edge facing the PC the pointer is (0 to 1), to bring
    /// the PC's mouse back as far along its own.
    pub fn along_fraction(&self) -> f32 {
        let (max_x, max_y) = last_pixel(&self.screen);
        let (at, max) = if self.edge.is_level() { (self.x, max_x) } else { (self.y, max_y) };
        (at / max.max(1.0)).clamp(0.0, 1.0)
    }

    /// The pointer's tracked position on the phone, in phone pixels.
    pub fn position(&self) -> (f32, f32) {
        (self.x, self.y)
    }

    /// Normalizes a phone-pixel position into `[0.0, 1.0]` for `MirrorInput::Touch`.
    pub fn normalized(&self, x: f32, y: f32) -> (f32, f32) {
        let max_x = (self.screen.width.max(1) as f32 - 1.0).max(1.0);
        let max_y = (self.screen.height.max(1) as f32 - 1.0).max(1.0);
        ((x / max_x).clamp(0.0, 1.0), (y / max_y).clamp(0.0, 1.0))
    }

    /// Page Up or Page Down (#1633): a page at the pointer. The phone swipes
    /// it with a finger (`swipe`), as an app with pages of its own (Reels,
    /// Shorts) turns one by a swipe: the wheel left it between two, where it
    /// took no more of it. Without `swipe`, for while a mouse button is held,
    /// it's the wheel: a finger would end what the mouse drags.
    ///
    /// The notches are what phones from before pages turn the wheel by: about
    /// a page, a little of the last one still showing.
    pub fn page(&self, down: bool, swipe: bool) -> nectarlink_core::MirrorInput {
        let (width, height) = (self.screen.width.max(1) as f32, self.screen.height.max(1) as f32);
        let (short, long) = (width.min(height), width.max(height));
        // The phone doesn't say its density: phones are about 400 dp across,
        // and tablets and unfolded foldables, which aren't as long, 720.
        let short_dp = if long / short < TABLET_RATIO { 720.0 } else { 400.0 };
        let page_dp = height * short_dp / short * PAGE_SHARE;
        let notches = (page_dp / NOTCH_DP).round().clamp(1.0, 20.0);
        // Off the status bar and the edges, where a scroll does nothing.
        let (x, y) = self.normalized(self.x, self.y);
        let (x, y) = (x.clamp(0.05, 0.95), y.clamp(0.15, 0.85));
        let dy = if down { notches } else { -notches };
        nectarlink_core::MirrorInput::Scroll { x, y, dx: 0.0, dy, page: swipe }
    }
}

/// How far Android scrolls for one notch of the wheel, in dp.
const NOTCH_DP: f32 = 64.0;
/// How much of the screen's height a page is: apps have bars of their own.
const PAGE_SHARE: f32 = 0.75;
/// Screens less long than this for their width are a tablet's.
const TABLET_RATIO: f32 = 1.7;

/// Phone-pixel distance the pointer must move while the left button is held
/// before drag-to-scroll starts injecting a finger swipe instead of a click (#1070).
const DRAG_SCROLL_THRESHOLD_PX: f32 = 10.0;

/// What [`DragScroll`] asks the flow to send to the phone (#1070).
#[derive(Debug, Clone, PartialEq)]
pub enum DragEvent {
    /// A touchscreen finger event (`Down`, `Move`, or `Up`) on the phone's screen.
    Touch(nectarlink_core::MirrorInput),
    /// Moves the phone's virtual mouse pointer by these counts (left button up)
    /// to keep it where the gesture ended.
    SyncMove(i32, i32),
    /// A normal left mouse click (press + release) when the button went up
    /// before moving past [`DRAG_SCROLL_THRESHOLD_PX`].
    Click,
}

#[derive(Debug, Default)]
enum DragState {
    #[default]
    Idle,
    Pending {
        start: (f32, f32),
        counts: (i32, i32),
    },
    Dragging {
        last: (f32, f32),
        counts: (i32, i32),
    },
}

/// Turns a held left-button drag on the phone's real screen into a finger
/// swipe (`MirrorInput::Touch`), while keeping taps as normal left-clicks (#1070).
#[derive(Debug, Default)]
pub struct DragScroll {
    state: DragState,
}

impl DragScroll {
    pub fn is_active(&self) -> bool {
        !matches!(self.state, DragState::Idle)
    }

    /// Left button pressed while drag-to-scroll is enabled.
    pub fn left_down(&mut self, at: (f32, f32)) {
        self.state = DragState::Pending { start: at, counts: (0, 0) };
    }

    /// The mouse moved by `(dx_counts, dy_counts)` to `at` (phone pixels).
    pub fn moved(
        &mut self,
        dx_counts: i32,
        dy_counts: i32,
        at: (f32, f32),
        track: &OnPhone,
    ) -> Vec<DragEvent> {
        use nectarlink_core::{MirrorInput, TouchAction};
        match &mut self.state {
            DragState::Idle => Vec::new(),
            DragState::Pending { start, counts } => {
                counts.0 = counts.0.saturating_add(dx_counts);
                counts.1 = counts.1.saturating_add(dy_counts);
                if (at.0 - start.0).hypot(at.1 - start.1) >= DRAG_SCROLL_THRESHOLD_PX {
                    let (sx, sy) = track.normalized(start.0, start.1);
                    let (cx, cy) = track.normalized(at.0, at.1);
                    let carried = *counts;
                    self.state = DragState::Dragging { last: at, counts: carried };
                    vec![
                        DragEvent::Touch(MirrorInput::Touch {
                            action: TouchAction::Down,
                            x: sx,
                            y: sy,
                            pointer: 0,
                        }),
                        DragEvent::Touch(MirrorInput::Touch {
                            action: TouchAction::Move,
                            x: cx,
                            y: cy,
                            pointer: 0,
                        }),
                    ]
                } else {
                    Vec::new()
                }
            }
            DragState::Dragging { last, counts } => {
                counts.0 = counts.0.saturating_add(dx_counts);
                counts.1 = counts.1.saturating_add(dy_counts);
                *last = at;
                let (cx, cy) = track.normalized(at.0, at.1);
                vec![DragEvent::Touch(MirrorInput::Touch {
                    action: TouchAction::Move,
                    x: cx,
                    y: cy,
                    pointer: 0,
                })]
            }
        }
    }

    /// Left button released: clicks if we never crossed the drag threshold, or
    /// lifts the finger and syncs the phone's cursor if we were dragging.
    pub fn left_up(&mut self, track: &OnPhone) -> Vec<DragEvent> {
        use nectarlink_core::{MirrorInput, TouchAction};
        match std::mem::take(&mut self.state) {
            DragState::Idle => Vec::new(),
            DragState::Pending { counts, .. } => {
                let mut out = Vec::with_capacity(2);
                if counts != (0, 0) {
                    out.push(DragEvent::SyncMove(counts.0, counts.1));
                }
                out.push(DragEvent::Click);
                out
            }
            DragState::Dragging { last, counts } => {
                let (lx, ly) = track.normalized(last.0, last.1);
                let mut out = vec![DragEvent::Touch(MirrorInput::Touch {
                    action: TouchAction::Up,
                    x: lx,
                    y: ly,
                    pointer: 0,
                })];
                if counts != (0, 0) {
                    out.push(DragEvent::SyncMove(counts.0, counts.1));
                }
                out
            }
        }
    }

    /// Ends any active drag (for example when leaving the phone or losing it),
    /// returning a `TouchAction::Up` if a finger was down.
    pub fn cancel(&mut self, track: &OnPhone) -> Option<nectarlink_core::MirrorInput> {
        use nectarlink_core::{MirrorInput, TouchAction};
        match std::mem::take(&mut self.state) {
            DragState::Dragging { last, .. } => {
                let (lx, ly) = track.normalized(last.0, last.1);
                Some(MirrorInput::Touch { action: TouchAction::Up, x: lx, y: ly, pointer: 0 })
            }
            DragState::Idle | DragState::Pending { .. } => None,
        }
    }
}
