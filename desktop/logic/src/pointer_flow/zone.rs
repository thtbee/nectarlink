// SPDX-License-Identifier: GPL-3.0-or-later

use nectarlink_core::PointerEdge;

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

/// Which part of the screen edge sends the mouse over (#1462).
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

/// Default share of the edge height when the crossing zone isn't the whole edge.
pub const DEFAULT_ZONE_HEIGHT: u8 = 50;
pub const MIN_ZONE_HEIGHT: u8 = 15;
pub const MAX_ZONE_HEIGHT: u8 = 75;

/// The vertical crossing zone along the edge facing the device (#1462).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeZone {
    pub position: ZonePosition,
    /// Share of the screen's edge height, in percent (`15..=75`). Ignored for [`ZonePosition::Whole`].
    pub height_percent: u8,
}

impl Default for EdgeZone {
    fn default() -> Self {
        Self { position: ZonePosition::Whole, height_percent: DEFAULT_ZONE_HEIGHT }
    }
}

impl EdgeZone {
    /// The vertical range `[start, end)` in screen pixels on a monitor spanning `[top, bottom)`.
    pub fn span(self, top: i32, bottom: i32) -> (i32, i32) {
        if bottom <= top {
            return (top, bottom);
        }
        if self.position == ZonePosition::Whole {
            return (top, bottom);
        }
        let total = i64::from(bottom) - i64::from(top);
        let pct = i64::from(self.height_percent.clamp(MIN_ZONE_HEIGHT, MAX_ZONE_HEIGHT));
        let len = ((total * pct + 50) / 100).clamp(1, total) as i32;
        match self.position {
            ZonePosition::Whole => (top, bottom),
            ZonePosition::Top => (top, top + len),
            ZonePosition::Middle => {
                let start = top + (total as i32 - len) / 2;
                (start, start + len)
            }
            ZonePosition::Bottom => (bottom - len, bottom),
        }
    }

    /// Whether `y` sits inside this crossing zone on a monitor spanning `[top, bottom)`.
    /// Low-level hooks can report coordinates slightly past the screen's top or bottom;
    /// clamping keeps the top and bottom zones reachable right at the corners.
    pub fn contains(self, y: i32, top: i32, bottom: i32) -> bool {
        if bottom <= top {
            return false;
        }
        if self.position == ZonePosition::Whole {
            return true;
        }
        let clamped = y.clamp(top, bottom - 1);
        let (start, end) = self.span(top, bottom);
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
