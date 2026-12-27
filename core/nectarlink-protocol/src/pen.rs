// SPDX-License-Identifier: MPL-2.0
//! A phone's or tablet's stylus on a PC's screen it views, used as that PC's
//! pen tablet (`docs/protocol/mirror.md` §4.2).
//!
//! Pen reports travel in QUIC datagrams after the one-byte [`DATAGRAM_TAG`],
//! so a lost packet never holds up the ones behind it. Each report repeats
//! the samples sent just before it ([`REPEATED_SAMPLES`]), so one lost report
//! costs nothing, and numbers them, so one arriving late is dropped
//! ([`PenSequence`]). Every sample is the whole pen, never a change, and
//! carries when the phone measured it, so the PC can play a stroke back at
//! the pace it was drawn ([`PenPlayout`]) rather than the network's.

pub mod playout;

pub use playout::PenPlayout;

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::ProtocolError;

/// One-byte QUIC datagram channel tag (`remote.*` input is `0x01`).
pub const DATAGRAM_TAG: u8 = 0x02;
/// Largest datagram body accepted after [`DATAGRAM_TAG`].
pub const MAX_DATAGRAM_BYTES: usize = 1024;
/// Most samples in one report.
pub const MAX_SAMPLES: usize = 8;
/// How many samples sent before ride along with each new one.
pub const REPEATED_SAMPLES: usize = 3;
/// The farthest a pen tilts from upright, in degrees.
pub const MAX_TILT_DEGREES: f32 = 90.0;
/// While the pen is near the screen, the sender repeats its newest report
/// this often when it has nothing new, so the PC knows the pen is still there.
pub const REPEAT_EVERY: Duration = Duration::from_millis(50);
/// After the pen goes away, the sender repeats that report this many times
/// more, for a PC that missed it.
pub const AWAY_REPEATS: u8 = 2;
/// A PC that hears nothing from a pen near its screen for this long lifts it
/// and takes it away, so a lost connection never leaves it pressed.
pub const LOST_AFTER: Duration = Duration::from_millis(300);
/// How far behind the newest report one may be numbered and still count as
/// late; anything further back means the sender started counting again.
const LATE_WINDOW: u32 = 1024;

/// Where the pen is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PenContact {
    /// Out of the screen's range. `x` and `y` are where it was last.
    Away,
    /// Over the screen, not touching it.
    Hover,
    /// The tip is on the screen.
    Touch,
}

/// Which end of the pen, or which tool, is at the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PenTool {
    #[default]
    Pen,
    Eraser,
}

impl PenTool {
    fn is_pen(&self) -> bool {
        *self == PenTool::Pen
    }
}

/// The pen at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PenSample {
    /// Where the tip is, as fractions of the screen shown (0 at the left or
    /// top, 1 at the right or bottom).
    pub x: f32,
    pub y: f32,
    pub contact: PenContact,
    #[serde(default, skip_serializing_if = "PenTool::is_pen")]
    pub tool: PenTool,
    /// How hard the tip presses, 0 to 1; 0 unless it touches.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pressure: f32,
    /// How far the pen leans, in degrees from upright (-90 to 90), as a W3C
    /// `PointerEvent`'s `tiltX` and `tiltY`: positive when its top leans to
    /// the right, and towards the user. Both 0 when the pen can't tell.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tilt_x: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tilt_y: f32,
    /// The side buttons held: [`PenSample::PRIMARY`], [`PenSample::SECONDARY`].
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub buttons: u8,
    /// When the phone measured the sample, in microseconds of its own steady
    /// clock: any starting point, only the differences count.
    pub time_us: u64,
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

fn is_zero_u8(value: &u8) -> bool {
    *value == 0
}

impl PenSample {
    /// The button nearest the tip (Android's `BUTTON_STYLUS_PRIMARY`).
    pub const PRIMARY: u8 = 0x01;
    /// The second button (Android's `BUTTON_STYLUS_SECONDARY`).
    pub const SECONDARY: u8 = 0x02;
    const BUTTONS: u8 = Self::PRIMARY | Self::SECONDARY;

    pub fn is_valid(&self) -> bool {
        let fraction = |v: f32| v.is_finite() && (0.0..=1.0).contains(&v);
        let tilt = |v: f32| v.is_finite() && v.abs() <= MAX_TILT_DEGREES;
        fraction(self.x)
            && fraction(self.y)
            && fraction(self.pressure)
            && tilt(self.tilt_x)
            && tilt(self.tilt_y)
            && self.buttons & !Self::BUTTONS == 0
    }

    pub fn is_near(&self) -> bool {
        self.contact != PenContact::Away
    }
}

/// One pen datagram: the newest samples, oldest first. The last is number
/// `seq`, the one before it `seq - 1`, and so on (wrapping).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PenReport {
    pub seq: u32,
    pub samples: Vec<PenSample>,
}

impl PenReport {
    pub fn is_valid(&self) -> bool {
        (1..=MAX_SAMPLES).contains(&self.samples.len()) && self.samples.iter().all(PenSample::is_valid)
    }

    /// Encodes a datagram prefixed with [`DATAGRAM_TAG`].
    pub fn to_datagram(&self) -> Vec<u8> {
        // Room for the largest one up front: no regrowing at up to 240 a second.
        let mut out = Vec::with_capacity(1 + MAX_DATAGRAM_BYTES);
        out.push(DATAGRAM_TAG);
        let _ = ciborium::into_writer(self, &mut out);
        out
    }

    /// Decodes and checks a datagram prefixed with [`DATAGRAM_TAG`].
    pub fn from_datagram(bytes: &[u8]) -> Result<Self, ProtocolError> {
        let Some((&DATAGRAM_TAG, body)) = bytes.split_first() else {
            return Err(ProtocolError::BadMessage("not a pen datagram".into()));
        };
        if body.is_empty() {
            return Err(ProtocolError::BadMessage("empty pen datagram".into()));
        }
        if body.len() > MAX_DATAGRAM_BYTES {
            return Err(ProtocolError::FrameTooLarge(body.len()));
        }
        let report: Self = ciborium::from_reader(body)
            .map_err(|e| ProtocolError::BadMessage(crate::error::decoding_error(&e)))?;
        if !report.is_valid() {
            return Err(ProtocolError::BadMessage("invalid pen report".into()));
        }
        Ok(report)
    }
}

/// A receiver's place in one sender's reports: which samples are new.
#[derive(Debug, Clone, Default)]
pub struct PenSequence {
    newest: Option<u32>,
}

impl PenSequence {
    /// The samples of `report` not seen before, oldest first: none for a
    /// repeat or a report that came late, all of them when the sender
    /// started counting again (its app restarted).
    pub fn fresh<'a>(&mut self, report: &'a PenReport) -> &'a [PenSample] {
        let Some(newest) = self.newest else {
            self.newest = Some(report.seq);
            return &report.samples;
        };
        let ahead = report.seq.wrapping_sub(newest);
        if ahead == 0 {
            return &[];
        }
        let behind = newest.wrapping_sub(report.seq);
        if behind <= LATE_WINDOW {
            return &[];
        }
        self.newest = Some(report.seq);
        let restarted = ahead > LATE_WINDOW;
        let unseen = if restarted { report.samples.len() } else { report.samples.len().min(ahead as usize) };
        &report.samples[report.samples.len() - unseen..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(x: f32) -> PenSample {
        PenSample {
            x,
            y: 0.5,
            contact: PenContact::Touch,
            tool: PenTool::Pen,
            pressure: 0.25,
            tilt_x: 30.0,
            tilt_y: -12.5,
            buttons: PenSample::PRIMARY,
            time_us: 1_000_000 + (x * 1000.0) as u64,
        }
    }

    fn report(seq: u32, xs: &[f32]) -> PenReport {
        PenReport { seq, samples: xs.iter().map(|&x| sample(x)).collect() }
    }

    fn xs(samples: &[PenSample]) -> Vec<f32> {
        samples.iter().map(|s| s.x).collect()
    }

    #[test]
    fn datagram_round_trips_and_fits() {
        let full = report(7, &[0.1; MAX_SAMPLES]);
        let bytes = full.to_datagram();
        assert_eq!(bytes[0], DATAGRAM_TAG);
        assert!(bytes.len() - 1 <= MAX_DATAGRAM_BYTES, "{} bytes", bytes.len());
        assert_eq!(PenReport::from_datagram(&bytes).unwrap(), full);

        let hover = PenSample {
            x: 1.0,
            y: 0.0,
            contact: PenContact::Hover,
            tool: PenTool::Eraser,
            pressure: 0.0,
            tilt_x: 0.0,
            tilt_y: 0.0,
            buttons: 0,
            time_us: u64::MAX,
        };
        let hover = PenReport { seq: u32::MAX, samples: vec![hover] };
        assert_eq!(PenReport::from_datagram(&hover.to_datagram()).unwrap(), hover);
    }

    #[test]
    fn rejects_other_channels_and_bad_values() {
        let mut bytes = report(1, &[0.5]).to_datagram();
        bytes[0] = 0x01;
        assert!(PenReport::from_datagram(&bytes).is_err());
        assert!(matches!(PenReport::from_datagram(&[DATAGRAM_TAG]), Err(ProtocolError::BadMessage(_))));

        assert!(!report(1, &[]).is_valid());
        assert!(!report(1, &[0.5; MAX_SAMPLES + 1]).is_valid());
        assert!(!report(1, &[1.5]).is_valid());
        assert!(!report(1, &[f32::NAN]).is_valid());
        let mut leaning = report(1, &[0.5]);
        leaning.samples[0].tilt_x = 91.0;
        assert!(!leaning.is_valid());
        let mut pressed = report(1, &[0.5]);
        pressed.samples[0].pressure = 1.01;
        assert!(!pressed.is_valid());
        let mut buttons = report(1, &[0.5]);
        buttons.samples[0].buttons = 0x04;
        assert!(!buttons.is_valid());
        assert!(PenReport::from_datagram(&buttons.to_datagram()).is_err());
    }

    #[test]
    fn sequence_passes_only_unseen_samples() {
        let mut seq = PenSequence::default();
        assert_eq!(xs(seq.fresh(&report(10, &[0.1, 0.2]))), [0.1, 0.2]);
        // The next report repeats 0.2 and adds 0.3.
        assert_eq!(xs(seq.fresh(&report(11, &[0.1, 0.2, 0.3]))), [0.3]);
        // A repeat while nothing moved: nothing new, but it's no error.
        assert!(seq.fresh(&report(11, &[0.2, 0.3])).is_empty());
        // Report 12 was lost; 13 still carries its sample.
        assert_eq!(xs(seq.fresh(&report(13, &[0.3, 0.4, 0.5]))), [0.4, 0.5]);
        // Report 12 turns up late.
        assert!(seq.fresh(&report(12, &[0.3, 0.4])).is_empty());
        // More were lost than a report repeats: what it has is all there is.
        assert_eq!(xs(seq.fresh(&report(20, &[0.7, 0.8]))), [0.7, 0.8]);
    }

    #[test]
    fn sequence_wraps_and_follows_a_restarted_sender() {
        let mut seq = PenSequence::default();
        seq.fresh(&report(u32::MAX, &[0.1]));
        assert_eq!(xs(seq.fresh(&report(0, &[0.1, 0.2]))), [0.2]);
        assert!(seq.fresh(&report(u32::MAX, &[0.1])).is_empty(), "late across the wrap");

        seq.fresh(&report(50_000, &[0.3]));
        // The phone's app started again and counts from 0.
        assert_eq!(xs(seq.fresh(&report(1, &[0.4, 0.5]))), [0.4, 0.5]);
        assert_eq!(xs(seq.fresh(&report(2, &[0.5, 0.6]))), [0.6]);
    }
}
