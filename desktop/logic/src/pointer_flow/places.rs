// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Devices around the monitors (#1807): each sits at one edge of one monitor.
//! Only an edge with no other monitor against it can have one: where two
//! touch, the cursor goes across and there's nothing to push against.
//!
//! [`Edges`] is worked out when a place, a monitor or a connection changes, so
//! the hook only compares each move with a ready list.

use nectarlink_core::DeviceId;

use super::{Bounds, EdgeZone, Side, crossing_part, faces_down, faces_up, watch::NEAR};

/// One monitor, as the system arranges it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    /// Stays the same when it's unplugged and comes back, or others do.
    pub id: String,
    /// Its own name, if it says one.
    pub name: String,
    /// What the system calls it, to tell it from the others.
    pub number: u32,
    pub bounds: Bounds,
    /// 96 at 100 %.
    pub dpi: u32,
    pub main: bool,
    /// The user keeps it out of this: its edges don't have devices. The mouse
    /// still goes on it as ever.
    pub left_out: bool,
}

/// Where a device is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub device: DeviceId,
    pub side: Side,
    /// The monitor's `id`. `None` for the outermost ones on that side,
    /// whichever they are: what there was before a monitor could be picked.
    pub monitor: Option<String>,
    /// Turned off with a shortcut it keeps its place.
    pub on: bool,
}

/// An edge that sends the mouse over to `device`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub device: DeviceId,
    pub side: Side,
    pub screen: Bounds,
    /// From where to where along it no other monitor is against it.
    pub free: (i32, i32),
    /// The part of that where the mouse crosses ([`Edges::with_zones`]).
    pub crosses: (i32, i32),
    /// ... and the part of it over a window or a taskbar.
    pub crosses_in_use: (i32, i32),
    pub dpi: u32,
}

impl Edge {
    /// The point on it nearest to (`x`, `y`).
    pub fn nearest(&self, x: i32, y: i32) -> (i32, i32) {
        let along = self.side.along(x, y).clamp(self.free.0, (self.free.1 - 1).max(self.free.0));
        let line = self.side.line(self.screen);
        if self.side.is_level() { (along, line) } else { (line, along) }
    }
}

/// Every edge that sends the mouse over now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edges {
    pub list: Vec<Edge>,
    pub screens: Vec<Bounds>,
    /// The devices with a place that can't take the mouse now: they aren't
    /// connected, or their edge isn't there.
    pub away: Vec<DeviceId>,
}

/// The longest part of `screen`'s edge on `side` with none of `screens` against
/// it. `None` when that's less than half of it: too little to aim for, and
/// Windows 11 helps the cursor across to a monitor right next to it.
pub fn free_part(screens: &[Bounds], screen: Bounds, side: Side) -> Option<(i32, i32)> {
    let (from, to) = side.span(screen);
    let mut taken: Vec<(i32, i32)> = screens
        .iter()
        .filter(|other| {
            let (near, far) = side.across(**other);
            let past = side.past(screen);
            near <= past && past < far
        })
        .map(|other| side.span(*other))
        .map(|(start, end)| (start.max(from), end.min(to)))
        .filter(|(start, end)| start < end)
        .collect();
    taken.sort_unstable();
    let mut best = (from, from);
    let mut at = from;
    for (start, end) in taken.into_iter().chain([(to, to)]) {
        if start - at > best.1 - best.0 {
            best = (at, start);
        }
        at = at.max(end);
    }
    let long = |(start, end): (i32, i32)| i64::from(end) - i64::from(start);
    (long(best) > 0 && long(best) * 2 >= long((from, to))).then_some(best)
}

/// The edges a device can be put at: the monitor's place in `monitors`, and the side.
pub fn free_edges(monitors: &[Monitor]) -> Vec<(usize, Side)> {
    let screens: Vec<Bounds> = monitors.iter().map(|m| m.bounds).collect();
    (0..monitors.len())
        .flat_map(|at| Side::ALL.map(|side| (at, side)))
        .filter(|&(at, side)| !monitors[at].left_out && free_part(&screens, screens[at], side).is_some())
        .collect()
}

/// Whether `monitors[at]` is one of the outermost on `side`, of those not left out.
fn is_outermost(monitors: &[Monitor], at: usize, side: Side) -> bool {
    let screens: Vec<Bounds> = monitors.iter().filter(|m| !m.left_out).map(|m| m.bounds).collect();
    let (screens, screen) = (&screens[..], monitors[at].bounds);
    match side {
        Side::Left => screens.iter().all(|s| s.left >= screen.left),
        Side::Right => screens.iter().all(|s| s.right <= screen.right),
        Side::Top => faces_up(screens, screen),
        Side::Bottom => faces_down(screens, screen),
    }
}

impl Place {
    /// Whether it's at that edge of `monitors[at]`.
    fn is_at(&self, monitors: &[Monitor], at: usize, side: Side) -> bool {
        self.side == side
            && !monitors[at].left_out
            && match &self.monitor {
                Some(id) => *id == monitors[at].id,
                None => is_outermost(monitors, at, side),
            }
    }
}

/// Where each of `places` is on `monitors` now: its place in `places`, the
/// monitor's in `monitors`, and the free part of the edge. One whose monitor is
/// away, or has another one against that edge now, is nowhere and waits.
pub fn whereabouts(places: &[Place], monitors: &[Monitor]) -> Vec<(usize, usize, (i32, i32))> {
    let screens: Vec<Bounds> = monitors.iter().map(|m| m.bounds).collect();
    let mut found: Vec<(usize, usize, (i32, i32))> = Vec::new();
    // Where a monitor was picked it counts before "the outermost".
    for picked in [true, false] {
        for (place_at, place) in places.iter().enumerate().filter(|(_, p)| p.monitor.is_some() == picked) {
            for at in 0..monitors.len() {
                let taken = |&(p, m, _): &(usize, usize, _)| {
                    m == at && places[p].side == place.side || picked && p == place_at
                };
                if place.is_at(monitors, at, place.side)
                    && !found.iter().any(taken)
                    && let Some(free) = free_part(&screens, screens[at], place.side)
                {
                    found.push((place_at, at, free));
                }
            }
        }
    }
    found
}

/// Puts `device` at that edge of `monitors[at]`, if it's free for one. The device
/// that has it takes the place this one had, or none: one device an edge, one edge
/// a device. One that only waits there keeps its place.
///
/// With only one monitor there nobody picked one: the device is at the outermost
/// then, whichever it is, so a laptop's stays on its side in the dock and with the
/// lid closed.
pub fn put(places: &mut Vec<Place>, monitors: &[Monitor], device: DeviceId, at: usize, side: Side) {
    if !free_edges(monitors).contains(&(at, side)) {
        return;
    }
    let has_it = whereabouts(places, monitors)
        .into_iter()
        .find(|&(p, m, _)| m == at && places[p].side == side)
        .map(|(p, ..)| places[p].device);
    let before = places.iter().position(|p| p.device == device);
    let old = before.map(|p| places.remove(p));
    if let Some(other) = places.iter().position(|p| Some(p.device) == has_it) {
        // One at every outermost monitor may still have another of them.
        let elsewhere = places[other].monitor.is_none()
            && (0..monitors.len()).any(|m| m != at && places[other].is_at(monitors, m, side));
        match &old {
            _ if elsewhere => {}
            Some(old) => {
                places[other].side = old.side;
                places[other].monitor = old.monitor.clone();
            }
            None => {
                places.remove(other);
            }
        }
    }
    let mut monitor = (monitors.len() > 1).then(|| monitors[at].id.clone());
    // One that waits for that side of the outermost has this place already: the
    // monitor itself comes before it.
    if places.iter().any(|p| p.side == side && p.monitor == monitor) {
        monitor = Some(monitors[at].id.clone());
    }
    let to = before.unwrap_or(places.len()).min(places.len());
    places.insert(to, Place { device, side, monitor, on: true });
}

impl Edges {
    /// Those of `places` that are on, for the devices `is_there` says can take the mouse.
    pub fn of(places: &[Place], monitors: &[Monitor], is_there: impl Fn(DeviceId) -> bool) -> Self {
        let list: Vec<Edge> = whereabouts(places, monitors)
            .into_iter()
            .filter(|&(p, ..)| places[p].on && is_there(places[p].device))
            .map(|(p, m, free)| Edge {
                device: places[p].device,
                side: places[p].side,
                screen: monitors[m].bounds,
                free,
                crosses: free,
                crosses_in_use: free,
                dpi: monitors[m].dpi,
            })
            .collect();
        let has_edge = |place: &&Place| list.iter().any(|edge| edge.device == place.device);
        let away = places.iter().filter(|p| p.on && !has_edge(p)).map(|p| p.device).collect();
        Edges { list, screens: monitors.iter().map(|m| m.bounds).collect(), away }
    }

    /// With the part of each edge that crosses as `zone` has it for the device there.
    pub fn with_zones(mut self, zone: impl Fn(&DeviceId) -> EdgeZone) -> Self {
        for edge in &mut self.list {
            let zone = zone(&edge.device);
            let part = |in_use| crossing_part(edge.free, zone, edge.dpi, in_use);
            (edge.crosses, edge.crosses_in_use) = (part(false), part(edge.side.is_level()));
        }
        self
    }

    /// Whether a move to (`x`, `y`) stays on `edge`'s monitor. The hook sees
    /// where it would have gone, past an edge that holds the cursor.
    pub fn is_on(&self, edge: &Edge, x: i32, y: i32) -> bool {
        let off = |at: i32, from: i32, to: i32| i64::from(at.clamp(from, (to - 1).max(from)).abs_diff(at));
        let key = |s: &Bounds| {
            let (across, down) = (off(x, s.left, s.right), off(y, s.top, s.bottom));
            // Along the edge first: past it, another monitor may be nearer.
            if edge.side.is_level() { (across, down) } else { (down, across) }
        };
        self.screens.iter().min_by_key(|s| key(s)) == Some(&edge.screen)
    }

    /// How far (`x`, `y`) is from `edge`: 0 on it, below 0 past it, and
    /// `i32::MAX` next to or past it on another monitor.
    pub fn distance(&self, edge: &Edge, x: i32, y: i32) -> i32 {
        let distance = edge.side.distance(edge.screen, x, y);
        if distance >= NEAR || self.is_on(edge, x, y) { distance } else { i32::MAX }
    }

    /// How far a move to (`x`, `y`) is from the nearest edge that sends the
    /// mouse over. For the hook, at every move.
    pub fn nearest(&self, x: i32, y: i32) -> i32 {
        self.list.iter().map(|edge| self.distance(edge, x, y)).min().unwrap_or(i32::MAX)
    }

    /// Where the cursor, now at `from`, has to be held for a move to (`x`, `y`)
    /// to count as a push against an edge with a device. Windows 11 eases a
    /// cursor that can't go on over to another monitor past that edge
    /// ("Ease cursor movement between displays"), and no push would last. With
    /// no monitor further out the edge holds it by itself, and where the mouse
    /// doesn't cross it's Windows' to decide: this is `None`. `in_use`: the
    /// mouse is over a window or a taskbar there.
    pub fn held_at(&self, from: (i32, i32), x: i32, y: i32, in_use: bool) -> Option<(i32, i32)> {
        let part = |edge: &Edge| if in_use { edge.crosses_in_use } else { edge.crosses };
        let edge = self.list.iter().find(|edge| {
            let (side, screen) = (edge.side, edge.screen);
            (screen.left..screen.right).contains(&from.0)
                && (screen.top..screen.bottom).contains(&from.1)
                && (part(edge).0..part(edge).1).contains(&side.along(x, y))
                && self.distance(edge, x, y) < 0
                && self.screens.iter().any(|&other| side.reaches_past(screen, other))
        })?;
        Some(edge.nearest(x, y))
    }

    /// The edge to `device` nearest to (`x`, `y`).
    pub fn way_to(&self, device: DeviceId, x: i32, y: i32) -> Option<&Edge> {
        self.list.iter().filter(|edge| edge.device == device).min_by_key(|edge| {
            let (ex, ey) = edge.nearest(x, y);
            let (dx, dy) = (ex.abs_diff(x), ey.abs_diff(y));
            if edge.side.is_level() { (dx, dy) } else { (dy, dx) }
        })
    }
}
