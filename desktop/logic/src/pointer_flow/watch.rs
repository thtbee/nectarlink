// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// Moves pressed against the edge, in a row, before the mouse goes over: a
/// deliberate push, not a pass along the edge to a corner.
const PUSHES: u8 = 3;
/// Moves pressed against the edge for an instant crossing after a deliberate
/// fast horizontal approach into the edge (#1411).
const INSTANT_PUSHES: u8 = 2;
/// How far a move may go up or down and still count as a push.
const PUSH_DRIFT: i32 = 3;
/// How far back from the edge the mouse has to go, after coming back from the
/// phone, before a push sends it over again.
pub(super) const REARM: i32 = 24;
/// Longest gap between consecutive pushes against the edge before the streak
/// resets, so resting at the edge and nudging once doesn't falsely cross (#1411).
const MAX_PUSH_GAP_MS: u32 = 300;
/// Default edge dwell delay in ms (#1411): matches a brief deliberate push.
pub const DEFAULT_DWELL_MS: u32 = 200;
/// Maximum configurable edge dwell delay in ms (2 seconds, #1411).
pub const MAX_DWELL_MS: u32 = 2000;
/// Tiny dwell fallback (ms) when `dwell_ms == 0` ("Instant") and the pointer
/// crept slowly up to the edge rather than approaching with speed (#1411).
const INSTANT_MIN_DWELL_MS: u32 = 35;
/// Horizontal speed into the edge (px/s) that qualifies as a deliberate
/// instant approach (#1411).
const INSTANT_APPROACH_SPEED_PX_S: f32 = 400.0;
/// Maximum time (ms) between the pre-edge move and first edge contact for a
/// fast approach to count (#1411).
const INSTANT_APPROACH_WINDOW_MS: u32 = 80;

/// Watches the PC's mouse for a push against the edge facing the phone.
#[derive(Debug)]
pub struct EdgeWatch {
    side: Side,
    pushes: u8,
    last: Option<(i32, i32)>,
    last_ms: Option<u32>,
    push_started_at: Option<u32>,
    fast_approach: bool,
    armed: bool,
}

impl EdgeWatch {
    pub fn new(side: Side) -> Self {
        EdgeWatch {
            side,
            pushes: 0,
            last: None,
            last_ms: None,
            push_started_at: None,
            fast_approach: false,
            armed: true,
        }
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
        self.last_ms = None;
        self.push_started_at = None;
        self.fast_approach = false;
    }

    /// The PC's mouse moved to (`x`, `y`) at `ms` (hook clock) on `screen`
    /// within virtual desktop `bounds`. True when this move finishes a push
    /// against the configured crossing `zone` for at least `dwell_ms` (#1411, #1462).
    #[allow(clippy::too_many_arguments)]
    pub fn moved(
        &mut self,
        x: i32,
        y: i32,
        ms: u32,
        bounds: Bounds,
        screen: Bounds,
        zone: EdgeZone,
        dwell_ms: u32,
    ) -> bool {
        let from_edge = match self.side {
            Side::Left => x - bounds.left,
            Side::Right => bounds.right - 1 - x,
        };
        if !self.armed {
            if from_edge >= REARM {
                self.armed = true;
            }
            self.last = Some((x, y));
            self.last_ms = Some(ms);
            return false;
        }
        let at_edge = from_edge <= 0 && zone.contains(y, screen.top, screen.bottom);
        if !at_edge {
            self.pushes = 0;
            self.push_started_at = None;
            self.fast_approach = false;
            self.last = Some((x, y));
            self.last_ms = Some(ms);
            return false;
        }
        // A low-level hook can report a different overshoot on every push.
        let steady = self.last.zip(self.last_ms).is_some_and(|((lx, ly), lt)| {
            let was_at_edge = match self.side {
                Side::Left => lx <= bounds.left,
                Side::Right => lx >= bounds.right - 1,
            };
            was_at_edge
                && zone.contains(ly, screen.top, screen.bottom)
                && (ly - y).abs() <= PUSH_DRIFT
                && ms.wrapping_sub(lt) <= MAX_PUSH_GAP_MS
        });
        if steady {
            self.pushes = self.pushes.saturating_add(1);
            if self.push_started_at.is_none() {
                self.push_started_at = Some(ms);
            }
        } else {
            self.pushes = 1;
            self.push_started_at = Some(ms);
            self.fast_approach = self.last.zip(self.last_ms).is_some_and(|((lx, ly), lt)| {
                let was_away = match self.side {
                    Side::Left => lx > bounds.left,
                    Side::Right => lx < bounds.right - 1,
                };
                let dt = ms.wrapping_sub(lt);
                if !was_away || dt == 0 || dt > INSTANT_APPROACH_WINDOW_MS {
                    return false;
                }
                let into_edge = match self.side {
                    Side::Left => lx - x,
                    Side::Right => x - lx,
                };
                let dy = (y - ly).abs();
                if into_edge <= 0 || into_edge < dy {
                    return false;
                }
                let speed = into_edge as f32 * 1000.0 / dt as f32;
                speed >= INSTANT_APPROACH_SPEED_PX_S
            });
        }
        self.last = Some((x, y));
        self.last_ms = Some(ms);

        let elapsed = self.push_started_at.map_or(0, |t| ms.wrapping_sub(t));
        let dwell = dwell_ms.min(MAX_DWELL_MS);
        let ready = if dwell == 0 {
            (self.fast_approach && self.pushes >= INSTANT_PUSHES)
                || (self.pushes >= PUSHES && elapsed >= INSTANT_MIN_DWELL_MS)
        } else {
            self.pushes >= PUSHES && elapsed >= dwell
        };
        if ready {
            self.pushes = 0;
            self.push_started_at = None;
            self.fast_approach = false;
            return true;
        }
        false
    }
}

/// How near the edge (in pixels) a move matters to [`EdgeWatch`]: a push, and
/// the way back to where another one counts ([`REARM`]).
const NEAR: i32 = 2 * REARM;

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
    /// The moves to pass on now that `seen` happened, in order: it, when it's
    /// near the edge facing the phone (`left` to `right` are the PC's screens
    /// together) or just left it, and before it the one it came from, which
    /// says how fast it got there.
    pub fn pass(&mut self, side: Side, left: i32, right: i32, seen: Seen) -> [Option<Seen>; 2] {
        let from_edge = match side {
            Side::Left => seen.x - left,
            Side::Right => right - 1 - seen.x,
        };
        let was_near = std::mem::replace(&mut self.near, from_edge < NEAR);
        if self.near || was_near {
            [self.before.take(), Some(seen)]
        } else {
            self.before = Some(seen);
            [None, None]
        }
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
