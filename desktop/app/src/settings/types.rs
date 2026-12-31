// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use crate::pointer_flow::{MacKey, MacKeys, PcKeys, Place, Side};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Bloom,
    /// Honey on charcoal or wax, with the living comb.
    Hive,
    Glass,
    Graphite,
    /// Windows 11's own look (WinUI 3), with the system accent color.
    Fluent,
}

impl Theme {
    /// The name QML and the settings file use.
    pub fn name(self) -> &'static str {
        match self {
            Theme::Bloom => "bloom",
            Theme::Hive => "hive",
            Theme::Glass => "glass",
            Theme::Graphite => "graphite",
            Theme::Fluent => "fluent",
        }
    }

    /// A theme by name; anything unknown is Bloom, the default.
    pub fn parse(name: &str) -> Theme {
        match name.trim().to_ascii_lowercase().as_str() {
            "hive" => Theme::Hive,
            "graphite" => Theme::Graphite,
            "glass" | "blurry" => Theme::Glass,
            "fluent" => Theme::Fluent,
            _ => Theme::Bloom,
        }
    }
}

impl<'de> Deserialize<'de> for Theme {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Theme::parse(&String::deserialize(deserializer).unwrap_or_default()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    #[default]
    System,
    Light,
    Dark,
}

impl<'de> Deserialize<'de> for ColorMode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer).unwrap_or_default();
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "light" => ColorMode::Light,
            "dark" => ColorMode::Dark,
            _ => ColorMode::System,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RecordingFormat {
    #[default]
    M4a,
    Mp3,
    Wav,
    Flac,
}

impl<'de> Deserialize<'de> for RecordingFormat {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer).unwrap_or_default();
        Ok(RecordingFormat::from_str_lossy(&s))
    }
}

impl RecordingFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            RecordingFormat::M4a => "m4a",
            RecordingFormat::Mp3 => "mp3",
            RecordingFormat::Wav => "wav",
            RecordingFormat::Flac => "flac",
        }
    }

    pub fn from_str_lossy(s: &str) -> RecordingFormat {
        match s.trim().to_ascii_lowercase().as_str() {
            "mp3" => RecordingFormat::Mp3,
            "wav" => RecordingFormat::Wav,
            "flac" => RecordingFormat::Flac,
            _ => RecordingFormat::M4a,
        }
    }
}

/// How the toolbar of mirroring and app windows lays out its buttons (#729).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MirrorToolbarLayout {
    /// Every button in a row along the top or bottom.
    #[default]
    Top,
    /// The buttons down the window's left or right edge.
    Side,
    /// The most used buttons, and the rest behind More.
    Compact,
}

impl MirrorToolbarLayout {
    /// The name QML and the settings file use.
    pub fn name(self) -> &'static str {
        match self {
            MirrorToolbarLayout::Top => "top",
            MirrorToolbarLayout::Side => "side",
            MirrorToolbarLayout::Compact => "compact",
        }
    }

    /// A layout by name; anything unknown is the top bar, as before there was a choice.
    pub fn parse(name: &str) -> MirrorToolbarLayout {
        match name.trim().to_ascii_lowercase().as_str() {
            "side" => MirrorToolbarLayout::Side,
            "compact" => MirrorToolbarLayout::Compact,
            _ => MirrorToolbarLayout::Top,
        }
    }
}

impl<'de> Deserialize<'de> for MirrorToolbarLayout {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(MirrorToolbarLayout::parse(&String::deserialize(deserializer).unwrap_or_default()))
    }
}

/// What media playing on this PC does while a phone call rings or goes on
/// (#1090), as saved in settings.json.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CallMedia {
    /// Paused, and played again when the call ends.
    Pause,
    /// This PC's volume goes down, and back to where it was when the call ends.
    Lower,
    /// Left alone.
    Nothing,
}

impl CallMedia {
    pub const ALL: &[Self] = &[Self::Pause, Self::Lower, Self::Nothing];

    pub fn key(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Lower => "lower",
            Self::Nothing => "nothing",
        }
    }

    /// The saved value, or Pause (what calls did before #1090) for anything else.
    pub fn parse(value: &str) -> Self {
        Self::parse_or(value, Self::Pause)
    }

    pub fn parse_or(value: &str, fallback: Self) -> Self {
        Self::ALL.iter().copied().find(|m| m.key().eq_ignore_ascii_case(value.trim())).unwrap_or(fallback)
    }
}

/// Where a device around this PC's monitors is (#1807).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BesidePlace {
    /// Its device ID.
    pub device: String,
    /// The edge: "left", "right", "top" or "bottom".
    pub side: String,
    /// The monitor, by an ID that stays when it's unplugged. Empty for the
    /// outermost one on that side.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub monitor: String,
    /// Turned off with a shortcut.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

impl BesidePlace {
    /// `None` for one this version can't read.
    pub fn place(&self) -> Option<Place> {
        Some(Place {
            device: self.device.trim().parse().ok()?,
            side: Side::parse(&self.side)?,
            monitor: Some(self.monitor.clone()).filter(|id| !id.is_empty()),
            on: !self.off,
        })
    }
}

impl From<&Place> for BesidePlace {
    fn from(place: &Place) -> Self {
        BesidePlace {
            device: place.device.to_string(),
            side: place.side.as_str().into(),
            monitor: place.monitor.clone().unwrap_or_default(),
            off: !place.on,
        }
    }
}

/// Per-device options for Beside this PC (#1462, #1411, #1070).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BesideDeviceOptions {
    /// Which part of the screen edge sends the mouse over: "whole", "top", "middle", "bottom"
    /// or "own".     /// Along the top edge, "top" is its left part and "bottom" its right one.
    pub zone_position: String,
    /// Length of the crossing zone as a percentage of the screen edge (`15..=75`).
    pub zone_height: u8,
    /// With "own", where the crossing zone starts and ends, in percent of the edge.
    pub zone_from: u8,
    pub zone_to: u8,
    /// How long to push against the edge before crossing, in milliseconds (`0..=2000`).
    pub dwell_ms: u32,
    /// While the mouse is on the phone's real screen, holding left button and dragging
    /// scrolls like a finger swipe instead of mouse dragging (#1070).
    pub drag_to_scroll: bool,
    /// Which key is which on a Mac (Discussion #432): "windows", "mac" or "own".
    pub mac_keys: String,
    /// With "own", what Ctrl, Win and Alt are there: "command", "control" or "option".
    pub mac_ctrl: String,
    pub mac_win: String,
    pub mac_alt: String,
    /// Which key a Mac's Command, Control and Option are on a PC (#1807): "mac" or "pc".
    pub pc_keys: String,
}

impl Default for BesideDeviceOptions {
    fn default() -> Self {
        Self {
            zone_position: crate::pointer_flow::ZonePosition::Whole.as_str().into(),
            zone_height: crate::pointer_flow::DEFAULT_ZONE_HEIGHT,
            zone_from: 0,
            zone_to: 100,
            dwell_ms: crate::pointer_flow::DEFAULT_DWELL_MS,
            drag_to_scroll: false,
            mac_keys: "windows".into(),
            mac_ctrl: MacKeys::AS_ON_WINDOWS.ctrl.as_str().into(),
            mac_win: MacKeys::AS_ON_WINDOWS.win.as_str().into(),
            mac_alt: MacKeys::AS_ON_WINDOWS.alt.as_str().into(),
            pc_keys: PcKeys::default().as_str().into(),
        }
    }
}

impl BesideDeviceOptions {
    pub fn normalize(&mut self) {
        self.zone_position = crate::pointer_flow::ZonePosition::parse(&self.zone_position).as_str().into();
        self.zone_height = self
            .zone_height
            .clamp(crate::pointer_flow::MIN_ZONE_HEIGHT, crate::pointer_flow::MAX_ZONE_HEIGHT);
        (self.zone_from, self.zone_to) = crate::pointer_flow::own_zone((self.zone_from, self.zone_to));
        self.dwell_ms = self.dwell_ms.min(crate::pointer_flow::MAX_DWELL_MS);
        if !matches!(self.mac_keys.as_str(), "mac" | "own") {
            self.mac_keys = "windows".into();
        }
        let own = self.own_mac_keys();
        self.mac_ctrl = own.ctrl.as_str().into();
        self.mac_win = own.win.as_str().into();
        self.mac_alt = own.alt.as_str().into();
        self.pc_keys = self.pc_keys().as_str().into();
    }

    /// What a Mac's modifiers are on this device, if it's a PC.
    pub fn pc_keys(&self) -> PcKeys {
        PcKeys::parse(&self.pc_keys)
    }

    /// What Ctrl, Win and Alt are on this device, if it's a Mac.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn mac_keys(&self) -> MacKeys {
        match self.mac_keys.as_str() {
            "mac" => MacKeys::AS_ON_A_MAC,
            "own" => self.own_mac_keys(),
            _ => MacKeys::AS_ON_WINDOWS,
        }
    }

    fn own_mac_keys(&self) -> MacKeys {
        let usual = MacKeys::AS_ON_WINDOWS;
        MacKeys {
            ctrl: MacKey::parse(&self.mac_ctrl).unwrap_or(usual.ctrl),
            win: MacKey::parse(&self.mac_win).unwrap_or(usual.win),
            alt: MacKey::parse(&self.mac_alt).unwrap_or(usual.alt),
        }
    }

    pub fn edge_zone(&self) -> crate::pointer_flow::EdgeZone {
        crate::pointer_flow::EdgeZone {
            position: crate::pointer_flow::ZonePosition::parse(&self.zone_position),
            height_percent: self
                .zone_height
                .clamp(crate::pointer_flow::MIN_ZONE_HEIGHT, crate::pointer_flow::MAX_ZONE_HEIGHT),
            own: (self.zone_from, self.zone_to),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ShelfControls {
    pub close_on_copy: bool,
    pub paste_on_double_click: bool,
    pub auto_close_seconds: u32,
    pub show_clip_device: bool,
    pub pinned_collapsed: bool,
    pub edge_enabled: bool,
    pub edge_left: bool,
    pub edge_offset: u8,
    pub edge_height: u8,
    pub edge_thickness: u8,
    pub edge_indicator: String,
}

impl Default for ShelfControls {
    fn default() -> Self {
        Self {
            close_on_copy: false,
            paste_on_double_click: true,
            auto_close_seconds: 0,
            show_clip_device: true,
            pinned_collapsed: false,
            edge_enabled: false,
            edge_left: false,
            edge_offset: 50,
            edge_height: 25,
            edge_thickness: 4,
            edge_indicator: "off".into(),
        }
    }
}

impl ShelfControls {
    pub fn normalize(&mut self) {
        if !matches!(self.auto_close_seconds, 0 | 5 | 15 | 30 | 60 | 300 | 900) {
            self.auto_close_seconds = 0;
        }
        self.edge_offset = self.edge_offset.min(100);
        self.edge_height = self.edge_height.clamp(10, 75);
        self.edge_thickness = self.edge_thickness.clamp(2, 12);
        if !matches!(self.edge_indicator.as_str(), "accent" | "neutral") {
            self.edge_indicator = "off".into();
        }
    }
}
