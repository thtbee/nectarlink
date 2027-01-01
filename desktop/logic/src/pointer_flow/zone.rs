// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use nectarlink_core::PointerEdge;

/// Which side of the PC the phone sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    /// Above it (#1450).
    Top,
    /// Below it.
    Bottom,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

    pub fn as_str(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Top => "top",
            Side::Bottom => "bottom",
        }
    }

    pub fn parse(s: &str) -> Option<Side> {
        match s {
            "left" => Some(Side::Left),
            "right" => Some(Side::Right),
            "top" => Some(Side::Top),
            "bottom" => Some(Side::Bottom),
            _ => None,
        }
    }

    /// The phone's edge facing the PC, where the mouse comes in and goes out.
    pub fn phone_edge(self) -> PointerEdge {
        match self {
            Side::Left => PointerEdge::Right,
            Side::Right => PointerEdge::Left,
            Side::Top => PointerEdge::Bottom,
            Side::Bottom => PointerEdge::Top,
        }
    }

    /// Whether the PC's edge there runs from left to right.
    pub fn is_level(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }

    /// How far along that edge (`x`, `y`) is: its row, or its column at the top and bottom.
    pub fn along(self, x: i32, y: i32) -> i32 {
        if self.is_level() { x } else { y }
    }

    /// The last column or row of `screen` before that edge.
    pub fn line(self, screen: Bounds) -> i32 {
        match self {
            Side::Left => screen.left,
            Side::Right => screen.right - 1,
            Side::Top => screen.top,
            Side::Bottom => screen.bottom - 1,
        }
    }

    /// The first column or row past it.
    pub(super) fn past(self, screen: Bounds) -> i32 {
        match self {
            Side::Left => screen.left - 1,
            Side::Right => screen.right,
            Side::Top => screen.top - 1,
            Side::Bottom => screen.bottom,
        }
    }

    /// Whether any of `other` is further out than that edge, against it or not.
    pub(super) fn reaches_past(self, screen: Bounds, other: Bounds) -> bool {
        match self {
            Side::Left => other.left < screen.left,
            Side::Right => other.right > screen.right,
            Side::Top => other.top < screen.top,
            Side::Bottom => other.bottom > screen.bottom,
        }
    }

    /// How far (`x`, `y`) is from it: 0 on it, below 0 past it.
    pub(super) fn distance(self, screen: Bounds, x: i32, y: i32) -> i32 {
        match self {
            Side::Left => x - screen.left,
            Side::Right => screen.right - 1 - x,
            Side::Top => y - screen.top,
            Side::Bottom => screen.bottom - 1 - y,
        }
    }

    /// From where to where `screen` is the way the mouse crosses.
    pub(super) fn across(self, screen: Bounds) -> (i32, i32) {
        if self.is_level() { (screen.top, screen.bottom) } else { (screen.left, screen.right) }
    }

    /// From where to where that edge runs on `screen`.
    pub fn span(self, screen: Bounds) -> (i32, i32) {
        if self.is_level() { (screen.left, screen.right) } else { (screen.top, screen.bottom) }
    }
}

/// Which part of the screen edge sends the mouse over (#1462). Along the top
/// and bottom edges (#1450) `Top` is its left part and `Bottom` its right one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZonePosition {
    #[default]
    Whole,
    Top,
    Middle,
    Bottom,
    /// From and to where the user dragged it: [`EdgeZone::own`].
    Own,
}

impl ZonePosition {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "top" => Self::Top,
            "middle" | "center" => Self::Middle,
            "bottom" => Self::Bottom,
            "own" => Self::Own,
            _ => Self::Whole,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Whole => "whole",
            Self::Top => "top",
            Self::Middle => "middle",
            Self::Bottom => "bottom",
            Self::Own => "own",
        }
    }
}

/// Default share of the edge's length when the crossing zone isn't the whole edge.
pub const DEFAULT_ZONE_HEIGHT: u8 = 50;
pub const MIN_ZONE_HEIGHT: u8 = 15;
pub const MAX_ZONE_HEIGHT: u8 = 75;

/// The crossing zone along the edge facing the device (#1462).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeZone {
    pub position: ZonePosition,
    /// Share of the edge's length, in percent (`15..=75`), for the top, middle and bottom.
    pub height_percent: u8,
    /// Where [`ZonePosition::Own`] starts and ends, in percent of the edge.
    pub own: (u8, u8),
}

/// The least of an edge the user's own part covers, in percent.
pub const MIN_OWN_ZONE: u8 = 5;

/// `own` as it can be used: in order, on the edge and not too short to hit.
pub fn own_zone((from, to): (u8, u8)) -> (u8, u8) {
    let (from, to) = (from.min(to).min(100 - MIN_OWN_ZONE), to.max(from).min(100));
    (from, to.max(from + MIN_OWN_ZONE))
}

impl Default for EdgeZone {
    fn default() -> Self {
        Self { position: ZonePosition::Whole, height_percent: DEFAULT_ZONE_HEIGHT, own: (0, 100) }
    }
}

impl EdgeZone {
    /// The range `[start, end)` in pixels, along an edge that runs over `[from, to)`.
    pub fn span(self, from: i32, to: i32) -> (i32, i32) {
        if to <= from {
            return (from, to);
        }
        if self.position == ZonePosition::Whole {
            return (from, to);
        }
        let total = i64::from(to) - i64::from(from);
        if self.position == ZonePosition::Own {
            let (start, end) = own_zone(self.own);
            let at = |percent: u8| from + (total * i64::from(percent) / 100) as i32;
            return (at(start), at(end).max(at(start) + 1));
        }
        let pct = i64::from(self.height_percent.clamp(MIN_ZONE_HEIGHT, MAX_ZONE_HEIGHT));
        let len = ((total * pct + 50) / 100).clamp(1, total) as i32;
        match self.position {
            // Both answered above.
            ZonePosition::Whole | ZonePosition::Own => (from, to),
            ZonePosition::Top => (from, from + len),
            ZonePosition::Middle => {
                let start = from + (total as i32 - len) / 2;
                (start, start + len)
            }
            ZonePosition::Bottom => (to - len, to),
        }
    }

    /// Whether `at` sits inside this crossing zone, along an edge that runs over `[from, to)`.
    /// Low-level hooks can report coordinates slightly past the screen's corners;
    /// clamping keeps the first and last zones reachable right at them.
    pub fn contains(self, at: i32, from: i32, to: i32) -> bool {
        if to <= from {
            return false;
        }
        if self.position == ZonePosition::Whole {
            return true;
        }
        let clamped = at.clamp(from, to - 1);
        let (start, end) = self.span(from, to);
        clamped >= start && clamped < end
    }
}

/// A screen, or the PC's screens together, in pixels: `right` and `bottom` are one past
/// the last pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Whether `screen`'s top edge faces a device above the PC: no other one of
/// `screens` is over any part of it. Next to one that is, the mouse is on its
/// way there, not past it.
pub fn faces_up(screens: &[Bounds], screen: Bounds) -> bool {
    !screens.iter().any(|s| s.bottom <= screen.top && s.left < screen.right && screen.left < s.right)
}

/// The same for `screen`'s bottom edge and a device below the PC.
pub fn faces_down(screens: &[Bounds], screen: Bounds) -> bool {
    !screens.iter().any(|s| s.top >= screen.bottom && s.left < screen.right && screen.left < s.right)
}
