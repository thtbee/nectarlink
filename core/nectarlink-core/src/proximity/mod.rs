// SPDX-License-Identifier: MPL-2.0
//! Proximity awareness (#862, docs/protocol/proximity.md).
//!
//! **The phone measures, the phone enforces, the PC follows the phone's
//! word.** The threat is a person at a PC its owner walked away from. If the
//! PC judged nearness, someone standing at it could replay the phone's advert
//! or switch the limit off; with the phone as the judge, fooling it takes a
//! device next to the phone relaying the PC's beacon. So:
//!
//! - On the phone, each PC has its own settings (two limits, plus automatic
//!   clipboard sync, and how near counts), a [`Judge`] fed by the app's
//!   scanner, and the gates: notifications held for that PC while it's away
//!   ([`Session::proximity_held`]), trusted requests refused with
//!   `PHONE_AWAY`, and running mirroring, camera and microphone ended.
//! - The phone tells the PC its verdict (`proximity.state`), never readings.
//!   The PC shows it, clears pop-ups when notifications are held, and runs
//!   its "When phone moves away" and "When phone comes back" rules on
//!   confirmed changes only.
//! - The PC says whether it can broadcast its beacon (`pc.beacon_state`), and
//!   asks for a verdict when it has such rules (`proximity.watch`).
//!
//! Both limits only narrow what's allowed: nothing here grants access.

mod judge;
pub mod tuning;

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::sync::watch;

pub use judge::{Inputs, Judge, Level, Path, PcBeacon, Radio, Reason, State, Thresholds, Verdict};
pub use nectarlink_protocol::messages::ProximityGates as Gates;
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode,
    messages::{PcBeaconState, ProximityState, ProximityWatch, proximity as wire},
};
use serde::{Deserialize, Serialize};

use crate::{
    NodeEvent,
    beacon::{FRAME_LEN, UUID_LEN},
    node::Shared,
    session::Session,
};

pub use wire::{
    ASK_CAP, BEACON as BEACON_CAP, BEACON_UUID as BEACON_UUID_CAP, CAP, NOTICE_PHONE_AWAY, PHONE_AWAY,
};

/// Now, for the judge's timers: the Unix time this was first asked at, plus
/// the time since by a clock that also runs while the device sleeps and that
/// nothing sets back. A time from outside (a text's) is on the wall clock.
fn now_ms() -> u64 {
    static START: std::sync::OnceLock<(u64, u64)> = std::sync::OnceLock::new();
    let up = uptime_ms();
    let (unix, start) = *START.get_or_init(|| (wall_ms(), up));
    unix.saturating_add(up.saturating_sub(start))
}

fn wall_ms() -> u64 {
    u64::try_from(crate::now_unix_ms()).unwrap_or(0)
}

/// Milliseconds since some fixed point, time asleep included. The standard
/// library's `Instant` stops while a phone sleeps.
#[cfg(unix)]
#[allow(unsafe_code)]
pub(crate) fn uptime_ms() -> u64 {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const CLOCK: libc::clockid_t = libc::CLOCK_BOOTTIME;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const CLOCK: libc::clockid_t = libc::CLOCK_MONOTONIC;
    let mut now = std::mem::MaybeUninit::<libc::timespec>::zeroed();
    // SAFETY: `now` is a valid place for one `timespec`, which all zeroes is
    // too, so it's initialised whether or not the call fills it.
    let now = unsafe {
        libc::clock_gettime(CLOCK, now.as_mut_ptr());
        now.assume_init()
    };
    let part = |n| u64::try_from(n).unwrap_or(0);
    #[allow(clippy::useless_conversion)]
    let (secs, nanos) = (part(i64::from(now.tv_sec)), part(i64::from(now.tv_nsec)));
    secs.saturating_mul(1000).saturating_add(nanos / 1_000_000)
}

/// Windows counts sleep in `Instant` already.
#[cfg(not(unix))]
pub(crate) fn uptime_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    u64::try_from(START.get_or_init(std::time::Instant::now).elapsed().as_millis()).unwrap_or(u64::MAX)
}

mod pc;
mod phone;
mod state;
mod wire_words;

pub(crate) use pc::*;
pub(crate) use phone::*;
pub(crate) use state::*;

// ---- The phone's settings for one PC ----

/// What the phone limits while it's away from one PC, and how near counts.
/// All off by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Settings {
    /// "Hide notifications while I'm away".
    pub notify: bool,
    /// "Mirroring and control only while I'm near".
    pub control: bool,
    /// "Clipboard sync only while I'm near".
    pub clipboard: bool,
    pub level: Level,
    /// "At the desk": the enter level "Measure where I sit" set.
    pub desk_enter: Option<i16>,
}

impl Settings {
    #[must_use]
    pub fn gates(&self) -> Gates {
        Gates { notify: self.notify, control: self.control, clipboard: self.clipboard }
    }

    fn any_gate(&self) -> bool {
        self.notify || self.control || self.clipboard
    }

    /// "At the desk" needs a measurement; without one it's the room's level.
    fn effective_level(&self) -> Level {
        if self.level == Level::Desk && self.desk_enter.is_none() { Level::Room } else { self.level }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct StoredSettings {
    #[serde(default)]
    notify: bool,
    #[serde(default)]
    control: bool,
    #[serde(default)]
    clipboard: bool,
    #[serde(default)]
    level: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    desk_enter: Option<i16>,
}

impl Settings {
    pub(crate) fn to_json(self) -> String {
        serde_json::to_string(&StoredSettings {
            notify: self.notify,
            control: self.control,
            clipboard: self.clipboard,
            level: self.level.as_str().to_owned(),
            desk_enter: self.desk_enter,
        })
        .unwrap_or_default()
    }

    pub(crate) fn from_json(json: &str) -> Self {
        let stored: StoredSettings = serde_json::from_str(json).unwrap_or_default();
        Settings {
            notify: stored.notify,
            control: stored.control,
            clipboard: stored.clipboard,
            level: Level::parse(&stored.level).unwrap_or_default(),
            desk_enter: stored.desk_enter.map(|e| e.clamp(tuning::DESK_MIN_DBM, tuning::DESK_MAX_DBM)),
        }
    }
}

// ---- What the apps see ----

/// The proximity of one phone and PC, as either app shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub state: State,
    pub reason: Option<Reason>,
    pub level: Level,
    /// The phone's limits for this PC.
    pub gates: Gates,
    /// Phone side: unix milliseconds "I'm at <PC>" lasts until.
    pub override_until_ms: Option<u64>,
    /// The phone's smoothed reading: on the phone while it listens, on the
    /// PC only while it calibrates.
    pub rssi_dbm: Option<i16>,
    /// Phone side: what the PC said about its beacon.
    pub pc_beacon: Option<PcBeacon>,
    /// Phone side: whether the phone is listening for this PC's beacon now.
    pub scanning: bool,
}

impl View {
    /// Whether this PC's notifications are held for this phone being away.
    #[must_use]
    pub fn notifications_held(&self) -> bool {
        self.gates.notify && self.state != State::Near
    }
}

/// A PC whose beacon the phone should listen for now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanTarget {
    pub pc: DeviceId,
    /// The manufacturer-data frames (company `0xFFFF`) around now.
    pub frames: Vec<[u8; FRAME_LEN]>,
    /// The service UUIDs around now, for a PC that broadcasts that form (macOS).
    pub uuids: Vec<[u8; UUID_LEN]>,
}

/// What a trusted request from a PC is, for "Allow once?" on the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trusted {
    Mirror,
    AppWindow,
    Sound,
    Camera,
    Microphone,
    Storage,
    Photos,
    PhotoDelete,
    PhoneToggle,
    /// Sending a text through the phone, or deleting its texts.
    Texts,
    Dial,
}

impl Trusted {
    /// The word the phone app gets, to choose its prompt.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Trusted::Mirror => "mirror",
            Trusted::AppWindow => "app_window",
            Trusted::Sound => "sound",
            Trusted::Camera => "camera",
            Trusted::Microphone => "microphone",
            Trusted::Storage => "storage",
            Trusted::Photos => "photos",
            Trusted::PhotoDelete => "photo_delete",
            Trusted::PhoneToggle => "phone_toggle",
            Trusted::Texts => "texts",
            Trusted::Dial => "dial",
        }
    }
}

#[cfg(test)]
mod tests;
