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
}

impl Side {
    pub fn parse(s: &str) -> Option<Side> {
        match s {
            "left" => Some(Side::Left),
            "right" => Some(Side::Right),
            "top" => Some(Side::Top),
            _ => None,
        }
    }

    /// The phone's edge facing the PC, where the mouse comes in and goes out.
    pub fn phone_edge(self) -> PointerEdge {
        match self {
            Side::Left => PointerEdge::Right,
            Side::Right => PointerEdge::Left,
            Side::Top => PointerEdge::Bottom,
        }
    }

    /// Whether the PC's edge there runs from left to right.
    pub fn is_level(self) -> bool {
        self == Side::Top
    }

    /// How far along that edge (`x`, `y`) is: its row, or its column at the top.
    pub fn along(self, x: i32, y: i32) -> i32 {
        if self.is_level() { x } else { y }
    }

    /// From where to where that edge runs on `screen`.
    pub fn span(self, screen: Bounds) -> (i32, i32) {
        if self.is_level() { (screen.left, screen.right) } else { (screen.top, screen.bottom) }
    }
}

/// Which part of the screen edge sends the mouse over (#1462). Along the top
/// edge (#1450) `Top` is its left part and `Bottom` its right one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZonePosition {
    #[default]
    Whole,
    Top,
    Middle,
    Bottom,
}

impl ZonePosition {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "top" => Self::Top,
            "middle" | "center" => Self::Middle,
            "bottom" => Self::Bottom,
            _ => Self::Whole,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Whole => "whole",
            Self::Top => "top",
            Self::Middle => "middle",
            Self::Bottom => "bottom",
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
    /// Share of the edge's length, in percent (`15..=75`). Ignored for [`ZonePosition::Whole`].
    pub height_percent: u8,
}

impl Default for EdgeZone {
    fn default() -> Self {
        Self { position: ZonePosition::Whole, height_percent: DEFAULT_ZONE_HEIGHT }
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
        let pct = i64::from(self.height_percent.clamp(MIN_ZONE_HEIGHT, MAX_ZONE_HEIGHT));
        let len = ((total * pct + 50) / 100).clamp(1, total) as i32;
        match self.position {
            ZonePosition::Whole => (from, to),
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

/// The PC's screens together, in pixels: `right` and `bottom` are one past
/// the last pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// The one of `screens` a move to (`x`, `y`) stays on. A low-level hook sees
/// where it would have gone, past an edge that holds the cursor, so another
/// screen may be nearer than the one below it.
pub fn screen_of(screens: &[Bounds], x: i32, y: i32) -> Option<Bounds> {
    let off = |at: i32, from: i32, to: i32| i64::from(at.clamp(from, (to - 1).max(from)).abs_diff(at));
    screens.iter().copied().min_by_key(|s| (off(x, s.left, s.right), off(y, s.top, s.bottom)))
}

/// Whether `screen`'s top edge faces a device above the PC: no other one of
/// `screens` is over any part of it. Next to one that is, the mouse is on its
/// way there, not past it.
pub fn faces_up(screens: &[Bounds], screen: Bounds) -> bool {
    !screens.iter().any(|s| s.bottom <= screen.top && s.left < screen.right && screen.left < s.right)
}

/// The one of `screens` whose top edge faces a device above the PC, nearest to
/// the column `x`.
pub fn top_screen(screens: &[Bounds], x: i32) -> Option<Bounds> {
    let up = screens.iter().copied().filter(|&s| faces_up(screens, s));
    up.min_by_key(|s| (x.clamp(s.left, (s.right - 1).max(s.left)).abs_diff(x), s.top))
}
