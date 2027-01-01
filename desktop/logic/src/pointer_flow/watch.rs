// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::collections::VecDeque;

use super::*;

/// Moves pressed against the edge, in a row, before the mouse goes over: a
/// deliberate push, not a pass along the edge to a corner.
const PUSHES: u32 = 3;
/// Moves pressed against the edge for an instant crossing after a deliberate
/// fast approach into the edge (#1411).
const INSTANT_PUSHES: u32 = 2;
/// How far along the edge a push may be from where it started, before what
/// [`PAST_SLOPE`] and [`ALONG_PX_S`] allow on top.
const PUSH_DRIFT: i32 = 3;
/// How far along the edge a push may go for each pixel it pushes past it, in
/// percent: a hand sweeping in at an angle still pushes, one sliding along doesn't.
const PAST_SLOPE: i64 = 200;
/// How fast a push may drift along the edge (px/s), where Windows doesn't say how
/// far past the edge it went.
const ALONG_PX_S: i64 = 200;
/// How far back from the edge the mouse has to go, after coming back from the
/// phone, before a push sends it over again.
pub(super) const REARM: i32 = 24;
/// Longest gap between consecutive pushes against the edge before the streak
/// resets, so resting at the edge and nudging once doesn't falsely cross (#1411).
const MAX_PUSH_GAP_MS: u32 = 300;
/// The same with no delay set, where so few moves cross that a cursor left at
/// the edge mustn't add them up.
const INSTANT_PUSH_GAP_MS: u32 = 100;
/// Default edge dwell delay in ms (#1411): matches a brief deliberate push.
pub const DEFAULT_DWELL_MS: u32 = 200;
/// Maximum configurable edge dwell delay in ms (2 seconds, #1411).
pub const MAX_DWELL_MS: u32 = 2000;
/// Tiny dwell fallback (ms) when `dwell_ms == 0` ("Instant") and the pointer
/// crept slowly up to the edge rather than approaching with speed (#1411).
const INSTANT_MIN_DWELL_MS: u32 = 35;
/// How long a fast approach has to go on pushing for an instant crossing: a
/// mouse at 1000 Hz makes two moves in a brush of 2 ms.
const INSTANT_FAST_MS: u32 = 8;
/// How soon after it reached the edge it has to: later, it's a cursor that
/// stopped there and was nudged.
const INSTANT_FAST_LATEST_MS: u32 = 50;
/// Speed into the edge (px/s) that qualifies as a deliberate instant approach
/// (#1411).
const INSTANT_APPROACH_SPEED_PX_S: i64 = 400;
/// How far back an approach is measured, in ms (#1411). Over several moves:
/// one move of a fast mouse is a pixel or two, in no time by Windows' clock,
/// which ticks every 10 to 16 ms.
const INSTANT_APPROACH_WINDOW_MS: u32 = 80;
/// The least an approach has to cover towards the edge, in pixels.
const MIN_APPROACH: i32 = 8;
/// How far along the edge an approach may go for each pixel towards it:
/// steeper is on its way along it.
const APPROACH_SLOPE: i32 = 2;
/// Moves of the approach kept at most, however fast the mouse reports.
const APPROACH_MOVES: usize = 512;
/// How near its ends the edge is left alone, at 100 %: a maximized window's
/// X, and the corner of the taskbar. The screen holds the cursor there on two
/// sides, so reaching for them looks like a push.
const CORNER_DIP: i32 = 32;
/// The same along the top and bottom over a window that reaches it: its three
/// buttons, at either end (in Arabic they're on the left), or Start and the
/// clock on a taskbar.
const BUTTONS_DIP: i32 = 150;
/// How long the top edge is pushed at least over a window that reaches it
/// (#1450). The hand throws the mouse up to its tabs, its menu and its title
/// and lets the edge stop it, which goes on pushing for a moment.
const OVER_WINDOW_MS: u32 = 300;
/// The same where a taskbar hides there: it comes out for a push too.
const OVER_HIDDEN_BAR_MS: u32 = 700;
/// How far past the edge that push goes at least, all its moves together, at
/// 100 %: a hand resting there isn't quite still.
const OVER_PAST_DIP: i32 = 24;
/// [`PAST_SLOPE`] there: on the way to a tab, leaning on the edge, is no push.
const OVER_SLOPE: i64 = 50;
/// How far back from the edge calls off a crossing the phone hasn't answered
/// yet, at 100 %.
const LET_GO_DIP: i32 = 32;

/// What's along the top or bottom edge where the mouse is (#1450).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AtEdge {
    /// Nothing a push against it could be for.
    #[default]
    Nothing,
    /// A window that reaches it (a maximized one, the taskbar): its title, tabs,
    /// menu or buttons, or what's on the taskbar.
    Window,
    /// A taskbar that hides there.
    HiddenBar,
}

/// The edge the mouse is watched at, as it is at the move seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FacingEdge {
    /// The screen it's on, and its DPI (96 at 100 %).
    pub screen: Bounds,
    pub dpi: u32,
    /// Whether the cursor is on that screen, or past this edge of it.
    pub here: bool,
    /// From where to where along it no other screen is against it.
    pub free: (i32, i32),
    /// The part of the edge that sends the mouse over (#1462).
    pub zone: EdgeZone,
    /// How long it's pushed first (#1411).
    pub dwell_ms: u32,
    /// For a device above or below the PC.
    pub at_edge: AtEdge,
}

/// What it takes to push against the edge.
#[derive(Debug, Clone, Copy)]
struct Effort {
    dwell_ms: u32,
    /// The longest rest between two moves.
    gap_ms: u32,
    /// How far past the edge, all moves together.
    past: i32,
    /// [`PAST_SLOPE`].
    slope: i64,
}

/// `dip` in the pixels of a screen with this DPI.
fn scaled(dip: i32, dpi: u32) -> i32 {
    let dpi = if dpi == 0 { 96 } else { dpi };
    i32::try_from(i64::from(dip) * i64::from(dpi) / 96).unwrap_or(i32::MAX)
}

/// From where to where the mouse crosses, along an edge that's `free` from
/// where to where: its zone without the screen's corners. `in_use`: over a
/// window or a taskbar at the top or bottom, whose buttons are left alone too.
pub fn crossing_part(free: (i32, i32), zone: EdgeZone, dpi: u32, in_use: bool) -> (i32, i32) {
    let (start, end) = zone.span(free.0, free.1);
    let corner = corner(end - start, dpi, in_use);
    (start.max(free.0 + corner), end.min(free.1 - corner))
}

/// How much at each end of an edge is a corner, where the mouse crosses along
/// `long` of it. Never so much of a small zone next to one that it couldn't be crossed.
fn corner(long: i32, dpi: u32, in_use: bool) -> i32 {
    if in_use { scaled(BUTTONS_DIP, dpi).min(long / 4 * 3) } else { scaled(CORNER_DIP, dpi).min(long / 4) }
}

impl FacingEdge {
    fn scaled(&self, dip: i32) -> i32 {
        scaled(dip, self.dpi)
    }

    /// How far (`x`, `y`) is from the edge on `side`: 0 on it, below 0 past it.
    fn distance(&self, side: Side, x: i32, y: i32) -> i32 {
        if self.here { side.distance(self.screen, x, y) } else { i32::MAX }
    }

    /// Whether a push against the edge on `side` could be for what's along it.
    fn in_use(&self, side: Side) -> bool {
        side.is_level() && matches!(self.at_edge, AtEdge::Window | AtEdge::HiddenBar)
    }

    /// Whether `along` is in one of the screen's corners.
    fn in_corner(&self, side: Side, along: i32) -> bool {
        let (from, to) = self.free;
        let (start, end) = self.zone.span(from, to);
        let corner = corner(end - start, self.dpi, self.in_use(side));
        along < from + corner || along >= to - corner
    }

    /// Whether the edge sends the mouse over at `along`.
    fn crosses_at(&self, side: Side, along: i32) -> bool {
        let (from, to) = self.free;
        (from..to).contains(&along) && self.zone.contains(along, from, to) && !self.in_corner(side, along)
    }

    fn effort(&self, side: Side) -> Effort {
        let dwell_ms = self.dwell_ms.min(MAX_DWELL_MS);
        if self.in_use(side) && (dwell_ms > 0 || self.at_edge == AtEdge::HiddenBar) {
            let least = if self.at_edge == AtEdge::HiddenBar { OVER_HIDDEN_BAR_MS } else { OVER_WINDOW_MS };
            return Effort {
                dwell_ms: dwell_ms.max(least),
                gap_ms: INSTANT_PUSH_GAP_MS,
                past: self.scaled(OVER_PAST_DIP),
                slope: OVER_SLOPE,
            };
        }
        let gap_ms = if dwell_ms == 0 { INSTANT_PUSH_GAP_MS } else { MAX_PUSH_GAP_MS };
        Effort { dwell_ms, gap_ms, past: 0, slope: PAST_SLOPE }
    }

    /// Whether the mouse, now at (`x`, `y`), has left the edge on `side` since
    /// it pushed there: it went back, or on into a corner. The phone takes a
    /// moment to show its pointer, and the mouse has moved on by then.
    pub fn left_by(&self, side: Side, x: i32, y: i32) -> bool {
        let cancel = self.scaled(LET_GO_DIP).min(NEAR);
        self.distance(side, x, y) >= cancel || self.in_corner(side, side.along(x, y))
    }
}

/// The mouse reached the edge, and hasn't left it since.
#[derive(Debug, Clone, Copy)]
struct Contact {
    ms: u32,
    moves: u32,
    /// It came fast enough to mean it.
    fast: bool,
}

/// Moves pressed against the edge in a row.
#[derive(Debug, Clone, Copy)]
struct Push {
    /// Where along the edge it started.
    along: i32,
    ms: u32,
    last_ms: u32,
    moves: u32,
    /// How far past the edge they'd have gone, together.
    past: i32,
}

impl Push {
    /// Whether a move to `along` at `ms`, `past` the edge, goes on with this
    /// push, rather than along the edge or after a rest.
    fn goes_on(&self, along: i32, ms: u32, past: i32, effort: &Effort) -> bool {
        let drift = i64::from(along) - i64::from(self.along);
        let allowed = i64::from(PUSH_DRIFT)
            + effort.slope * (i64::from(self.past) + i64::from(past)) / 100
            + ALONG_PX_S * i64::from(ms.wrapping_sub(self.ms)) / 1000;
        ms.wrapping_sub(self.last_ms) <= effort.gap_ms && drift.abs() <= allowed
    }
}

/// Watches the PC's mouse for a push against the edge facing the phone.
#[derive(Debug)]
pub struct EdgeWatch {
    side: Side,
    /// The last moves on the way to the edge: how far from it, where along it, and `ms`.
    approach: VecDeque<(i32, i32, u32)>,
    contact: Option<Contact>,
    push: Option<Push>,
    pushed_ms: u32,
    armed: bool,
}

impl EdgeWatch {
    pub fn new(side: Side) -> Self {
        EdgeWatch { side, approach: VecDeque::new(), contact: None, push: None, pushed_ms: 0, armed: true }
    }

    /// The mouse came back from the phone at the edge: it has to leave the
    /// edge before it can go over again.
    pub fn disarm(&mut self) {
        self.armed = false;
        self.clear_push();
    }

    /// A mouse button went down, or is held. At the top or bottom (#1450) that's for what
    /// is there, a tab or a window's title: the mouse has to leave the edge
    /// before it can go over.
    pub fn pressed(&mut self) {
        if self.side.is_level() {
            self.disarm();
        } else {
            self.clear_push();
        }
    }

    /// A drag or touch gesture interrupts a push against the edge.
    pub fn clear_push(&mut self) {
        self.approach.clear();
        self.contact = None;
        self.push = None;
    }

    /// How long the mouse was at the edge before [`EdgeWatch::moved`] last
    /// said it goes over.
    pub fn pushed_ms(&self) -> u32 {
        self.pushed_ms
    }

    /// The PC's mouse moved to (`x`, `y`) at `ms` (hook clock). True when this
    /// move finishes a push against `edge`, for as long as it asks (#1411).
    pub fn moved(&mut self, x: i32, y: i32, ms: u32, edge: &FacingEdge) -> bool {
        let distance = edge.distance(self.side, x, y);
        let along = self.side.along(x, y);
        if !self.armed && distance >= REARM {
            self.armed = true;
        }
        if distance == i32::MAX {
            // On another screen: not on the way here.
            self.clear_push();
            return false;
        }
        if distance > 0 {
            self.contact = None;
            self.push = None;
            self.on_the_way(distance, along, ms);
            return false;
        }
        if !self.armed || !edge.crosses_at(self.side, along) {
            // Along the edge from here isn't an approach.
            self.clear_push();
            return false;
        }
        // A low-level hook sees where the move would have gone, past the
        // edge, by a different amount each time.
        let past = -distance;
        let fast = self.contact.map_or_else(|| self.came_fast(past, along, ms), |contact| contact.fast);
        let contact = self.contact.get_or_insert(Contact { ms, moves: 0, fast });
        contact.moves = contact.moves.saturating_add(1);
        let contact = *contact;

        let effort = edge.effort(self.side);
        let dwell = effort.dwell_ms;
        let push = match self.push.filter(|push| push.goes_on(along, ms, past, &effort)) {
            Some(push) => Push {
                last_ms: ms,
                moves: push.moves.saturating_add(1),
                past: push.past.saturating_add(past),
                ..push
            },
            None => Push { along, ms, last_ms: ms, moves: 1, past },
        };
        self.push = Some(push);

        let at_edge_ms = ms.wrapping_sub(contact.ms);
        let pushed = push.moves >= PUSHES
            && push.past >= effort.past
            && ms.wrapping_sub(push.ms) >= if dwell == 0 { INSTANT_MIN_DWELL_MS } else { dwell };
        // Whatever the angle: an approach along the edge isn't a fast one.
        let swept = dwell == 0
            && contact.fast
            && contact.moves >= INSTANT_PUSHES
            && (INSTANT_FAST_MS..=INSTANT_FAST_LATEST_MS).contains(&at_edge_ms);
        if !pushed && !swept {
            return false;
        }
        self.pushed_ms = at_edge_ms;
        self.clear_push();
        true
    }

    /// Remembers a move that isn't at the edge yet.
    fn on_the_way(&mut self, distance: i32, along: i32, ms: u32) {
        while self.approach.len() >= APPROACH_MOVES
            || self
                .approach
                .front()
                .is_some_and(|&(_, _, at)| ms.wrapping_sub(at) > INSTANT_APPROACH_WINDOW_MS)
        {
            self.approach.pop_front();
        }
        self.approach.push_back((distance, along, ms));
    }

    /// Whether the mouse, now at the edge (`past` it) at `to`, came there fast
    /// and more towards it than along it. Measured from any of its last moves,
    /// so neither a curve nor a slow start hides a quick sweep.
    fn came_fast(&self, past: i32, to: i32, ms: u32) -> bool {
        for &(distance, from, at) in self.approach.iter().rev() {
            let took = ms.wrapping_sub(at);
            if took > INSTANT_APPROACH_WINDOW_MS {
                return false;
            }
            let into = i64::from(distance) + i64::from(past);
            let along = (i64::from(to) - i64::from(from)).abs();
            if into >= i64::from(MIN_APPROACH)
                && along <= i64::from(APPROACH_SLOPE) * into
                && into * 1000 >= INSTANT_APPROACH_SPEED_PX_S * i64::from(took.max(1))
            {
                return true;
            }
            // Moves further out aren't all passed on ([`NearEdge`]).
            if distance >= NEAR {
                return false;
            }
        }
        false
    }
}

/// How near the edge (in pixels) a move matters to [`EdgeWatch`]: a push,
/// the way back to where another one counts ([`REARM`]), and retreating past
/// [`LET_GO_DIP`] at high DPI (up to 400 %) to cancel an in-flight handoff.
pub(super) const NEAR: i32 = 128;

/// A move of the PC's mouse as the hook sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    pub x: i32,
    pub y: i32,
    /// The hook's clock.
    pub ms: u32,
    /// Whether it may be part of a push (no button held, for one).
    pub can_push: bool,
}

/// Picks the few moves [`EdgeWatch`] has to hear of. The hook sees every move
/// of the PC's mouse, thousands a second with some, and nearly all of them are
/// nowhere near the edge.
#[derive(Debug, Default)]
pub struct NearEdge {
    /// The last move that wasn't passed on.
    before: Option<Seen>,
    near: bool,
}

impl NearEdge {
    /// The moves to pass on now that `seen` happened, `from_edge` pixels from
    /// the nearest edge facing a device, in order: it, when it's near that edge or
    /// just left it, and before it the one it came from, which says how fast
    /// it got there.
    pub fn pass(&mut self, from_edge: i32, seen: Seen) -> [Option<Seen>; 2] {
        let was_near = std::mem::replace(&mut self.near, from_edge < NEAR);
        if self.near || was_near {
            [self.before.take(), Some(seen)]
        } else {
            self.before = Some(seen);
            [None, None]
        }
    }
}

/// `at` as a fraction of the way from `from` to `to` (one past the last pixel).
pub fn fraction(at: i32, from: i32, to: i32) -> f32 {
    let span = (to - from - 1).max(1) as f32;
    ((at - from) as f32 / span).clamp(0.0, 1.0)
}

/// The pixel `fraction` of the way from `from` to `to`.
pub fn at_fraction(fraction: f32, from: i32, to: i32) -> i32 {
    let span = (to - from - 1).max(0) as f32;
    from + (fraction.clamp(0.0, 1.0) * span).round() as i32
}

/// Where the PC's cursor comes back from the phone: on the edge it went over
/// at (`edge`, a point on the PC's screens), `fraction` of the way along it on
/// `screen`, the screen it went over from, so it's as far along that edge as
/// the phone's pointer was along its own (#1329). Without a fraction (the phone
/// was lost), where it went over.
pub fn return_point(side: Side, edge: (i32, i32), fraction: Option<f32>, screen: Bounds) -> (i32, i32) {
    let Some(fraction) = fraction else { return edge };
    let (from, to) = side.span(screen);
    let along = at_fraction(fraction, from, to);
    if side.is_level() { (along, edge.1) } else { (edge.0, along) }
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
