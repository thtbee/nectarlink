// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Another PC's mouse over all of this PC's screens (#1450): where it comes
//! in, how it moves from one screen to the next, and what the other PC is told.
//!
//! The other PC only knows one screen: it sends counts, asks where the pointer
//! is, and takes its mouse back once the answer is at the edge facing it. So
//! everything is worked out here, and any version of NectarLink over there
//! reaches every screen: it's given a screen as big as all of them together,
//! and an answer at its edge only when nothing is further out there.

use nectarlink_core::{PointerAt, PointerEdge, PointerScreen};

/// One of this PC's screens, in the pixels its cursor is placed by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    /// How large it shows things (1.5 at 150%): the mouse goes that much
    /// further on it, so it's as fast to the eye everywhere.
    pub scale: f32,
}

impl Screen {
    pub fn new(left: i32, top: i32, width: i32, height: i32, scale: f32) -> Self {
        Screen { left, top, width, height, scale }
    }

    fn is_valid(&self) -> bool {
        self.width > 0 && self.height > 0 && self.scale.is_finite() && self.scale > 0.0
    }

    /// Its edges: the first two are on it, the last two just past it.
    fn edges(&self) -> (f64, f64, f64, f64) {
        let (left, top) = (f64::from(self.left), f64::from(self.top));
        (left, top, left + f64::from(self.width), top + f64::from(self.height))
    }

    /// Its edges as `edge` has them: from where to where it goes across that
    /// edge, and along it.
    fn facing(&self, edge: PointerEdge) -> ((f64, f64), (f64, f64)) {
        let (left, top, right, bottom) = self.edges();
        if edge.is_level() { ((top, bottom), (left, right)) } else { ((left, right), (top, bottom)) }
    }

    fn contains(&self, at: Point) -> bool {
        let (left, top, right, bottom) = self.edges();
        (left..right).contains(&at.x) && (top..bottom).contains(&at.y)
    }

    /// The nearest place on it.
    fn nearest(&self, at: Point) -> Point {
        let (left, top, right, bottom) = self.edges();
        if self.contains(at) {
            return at;
        }
        Point { x: at.x.clamp(left, right - 1.0), y: at.y.clamp(top, bottom - 1.0) }
    }
}

/// A place on the desk.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    /// The place `across` and `along` an edge like `edge`.
    fn by(edge: PointerEdge, across: f64, along: f64) -> Self {
        if edge.is_level() { Point { x: along, y: across } } else { Point { x: across, y: along } }
    }

    /// Where it is across `edge`, and along it.
    fn facing(self, edge: PointerEdge) -> (f64, f64) {
        if edge.is_level() { (self.y, self.x) } else { (self.x, self.y) }
    }
}

/// Whether `edge` is the one the pixels are counted from: the left or the top one.
fn is_first(edge: PointerEdge) -> bool {
    matches!(edge, PointerEdge::Left | PointerEdge::Top)
}

/// The largest screen `pointer.enter` can answer with.
const LARGEST: i32 = 16_384;
/// Just past a screen's left or top edge.
const JUST_PAST: f64 = 0.001;
/// How far from its screen's edge the other PC is told the pointer is, at
/// least, while it isn't at the way back: it takes one pixel for the edge.
const NOT_THE_EDGE: f32 = 3.0;
/// How much an answer that would be the same again moves away from that edge.
const NUDGE: f32 = 2.0;
/// More screens and walls than one move ever meets.
const MOST_TURNS: usize = 32;

/// This PC's screens together. Never empty; the main one is first.
#[derive(Debug, Clone, PartialEq)]
pub struct Desk {
    screens: Vec<Screen>,
}

impl Desk {
    /// `None` without a screen to put the cursor on.
    pub fn new(screens: Vec<Screen>) -> Option<Self> {
        let screens: Vec<Screen> = screens.into_iter().filter(Screen::is_valid).collect();
        (!screens.is_empty()).then_some(Desk { screens })
    }

    /// All the screens together: left, top, width and height.
    fn bounds(&self) -> (f64, f64, f64, f64) {
        let edges = self.screens.iter().map(Screen::edges);
        let (left, top, right, bottom) =
            edges.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))).unwrap_or_default();
        (left, top, right - left, bottom - top)
    }

    /// The one screen the other PC is told of. A desk too large for the
    /// protocol is told smaller: only how far across it the pointer is counts.
    pub fn told(&self) -> PointerScreen {
        let (_, _, width, height) = self.bounds();
        let side = |n: f64| n.clamp(1.0, f64::from(LARGEST)) as u32;
        PointerScreen { width: side(width), height: side(height), scale: 1.0 }
    }

    /// Where the mouse comes in at `edge`, `part` (0 to 1) of the way along
    /// that edge of the desk: on the outermost screen there, or the nearest one.
    pub fn entry(&self, edge: PointerEdge, part: f32) -> Point {
        let (left, top, width, height) = self.bounds();
        let (from, length) = if edge.is_level() { (left, width) } else { (top, height) };
        let along = from + f64::from(part.clamp(0.0, 1.0)) * (length - 1.0);
        let off = |s: &Screen| {
            let (_, (from, to)) = s.facing(edge);
            if (from..to).contains(&along) { 0.0 } else { (along.clamp(from, to - 1.0) - along).abs() }
        };
        let out = |s: &Screen| {
            let ((first, last), _) = s.facing(edge);
            if is_first(edge) { first } else { -last }
        };
        let screen = self
            .screens
            .iter()
            .min_by(|&a, &b| off(a).total_cmp(&off(b)).then(out(a).total_cmp(&out(b))))
            .unwrap_or(&self.screens[0]);
        let ((first, last), _) = screen.facing(edge);
        screen.nearest(Point::by(edge, if is_first(edge) { first } else { last - 1.0 }, along))
    }

    fn screen_at(&self, at: Point) -> Option<&Screen> {
        self.screens.iter().find(|s| s.contains(at))
    }

    /// The nearest place on a screen: where the cursor goes when the one it
    /// was on is gone.
    pub fn nearest(&self, at: Point) -> Point {
        let far = |p: Point| (p.x - at.x).hypot(p.y - at.y);
        self.screens.iter().map(|s| s.nearest(at)).min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap_or(at)
    }

    /// The pixel to put the cursor on for `at`, always on the same screen.
    pub fn pixel(&self, at: Point) -> (i32, i32) {
        let at = self.nearest(at);
        let (x, y) = (at.x.round() as i32, at.y.round() as i32);
        match self.screen_at(at) {
            Some(s) => (x.clamp(s.left, s.left + s.width - 1), y.clamp(s.top, s.top + s.height - 1)),
            None => (x, y),
        }
    }

    /// Where `at` is after the mouse moved `dx`, `dy` counts. It goes on to
    /// another screen where the two touch, and along the edge where there's
    /// nothing past it. A count is a pixel of the main screen.
    pub fn moved(&self, at: Point, dx: i32, dy: i32) -> Point {
        let main = f64::from(self.screens[0].scale);
        let mut at = self.nearest(at);
        let (mut dx, mut dy) = (f64::from(dx), f64::from(dy));
        for _ in 0..MOST_TURNS {
            let Some(screen) = self.screen_at(at) else { break };
            let speed = f64::from(screen.scale) / main;
            let to = Point { x: at.x + dx * speed, y: at.y + dy * speed };
            if screen.contains(to) {
                return to;
            }
            let (left, top, right, bottom) = screen.edges();
            // How much of the move it takes to leave the screen, each way.
            let part = |from: f64, to: f64, low: f64, high: f64| {
                if to >= high {
                    (high - from) / (to - from)
                } else if to < low {
                    (low - from) / (to - from)
                } else {
                    f64::INFINITY
                }
            };
            let (part_x, part_y) = (part(at.x, to.x, left, right), part(at.y, to.y, top, bottom));
            let sideways = part_x <= part_y;
            let part = part_x.min(part_y).clamp(0.0, 1.0);
            let mut past = Point { x: at.x + (to.x - at.x) * part, y: at.y + (to.y - at.y) * part };
            if sideways {
                past.x = if dx > 0.0 { right } else { left - JUST_PAST };
                past.y = past.y.clamp(top, (bottom - JUST_PAST).max(top));
            } else {
                past.y = if dy > 0.0 { bottom } else { top - JUST_PAST };
                past.x = past.x.clamp(left, (right - JUST_PAST).max(left));
            }
            dx *= 1.0 - part;
            dy *= 1.0 - part;
            if self.screen_at(past).is_some() {
                at = past;
            } else if sideways {
                at = Point { x: past.x.clamp(left, right - 1.0), y: past.y };
                dx = 0.0;
            } else {
                at = Point { x: past.x, y: past.y.clamp(top, bottom - 1.0) };
                dy = 0.0;
            }
        }
        at
    }

    /// Whether `at` is at the outer edge facing the other PC: on a screen's
    /// `edge`, with no screen further out there.
    pub fn at_exit(&self, at: Point, edge: PointerEdge) -> bool {
        let Some(screen) = self.screen_at(at) else { return false };
        let ((first, last), _) = screen.facing(edge);
        let (across, along) = at.facing(edge);
        let mut there = self
            .screens
            .iter()
            .map(|s| s.facing(edge))
            .filter(|&(_, (from, to))| (from..to).contains(&along))
            .map(|(across, _)| across);
        if is_first(edge) {
            across <= first + 1.0 && !there.any(|s| s.0 < first)
        } else {
            across >= last - 2.0 && !there.any(|s| s.1 > last)
        }
    }

    /// What the other PC is told about `at`, on the screen it was `told` of
    /// when the mouse came in (the screens can have changed since). `last` is
    /// what it was told before: twice the same while its mouse moves on would
    /// be a pointer that's stuck, and it would take the mouse back from an
    /// edge between two screens.
    pub fn report(
        &self,
        at: Point,
        edge: PointerEdge,
        told: PointerScreen,
        last: Option<PointerAt>,
    ) -> PointerAt {
        let (left, top, width, height) = self.bounds();
        let along = |n: f64, from: f64, span: f64, told: u32| {
            let last = f64::from(told.max(1)) - 1.0;
            ((n - from) / (span - 1.0).max(1.0) * last).clamp(0.0, last) as f32
        };
        let (x, y) = (along(at.x, left, width, told.width), along(at.y, top, height, told.height));
        let (across, beside, size) = if edge.is_level() { (y, x, told.height) } else { (x, y, told.width) };
        let far = size.max(1) as f32 - 1.0;
        // From the edge facing the other PC.
        let mut out = if is_first(edge) { across } else { far - across };
        if self.at_exit(at, edge) {
            out = 0.0;
        } else {
            out = out.max(NOT_THE_EDGE);
        }
        let place = |out: f32| {
            let across = if is_first(edge) { out.min(far) } else { (far - out).max(0.0) };
            if edge.is_level() {
                PointerAt { x: beside, y: across }
            } else {
                PointerAt { x: across, y: beside }
            }
        };
        let same = |p: PointerAt| last.is_some_and(|l| (l.x - p.x).abs() < 1.0 && (l.y - p.y).abs() < 1.0);
        let told = place(out);
        if out > 0.0 && same(told) { place(out + NUDGE) } else { told }
    }
}

#[cfg(test)]
mod tests;
