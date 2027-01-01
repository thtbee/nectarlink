// SPDX-License-Identifier: MPL-2.0
//! A PC's mouse on the device beside it, as running totals
//! (`docs/protocol/mirror.md` §4.1.1).
//!
//! Moves travel in QUIC datagrams after the one-byte [`DATAGRAM_TAG`], so a
//! lost packet holds up nothing behind it. Each says how far the mouse has
//! gone since it came in, not since the last one, so the next makes up for a
//! lost one. Clicks and the wheel stay on the control stream ([`PointerAct`])
//! and carry the same totals: the pointer is where it was on the PC before a
//! button goes down, whatever came of the moves. The moves after a click name
//! it (`after`) and wait for it, so nothing overtakes anything.
//!
//! [`MotionSender`] counts on the PC, [`MotionPlayer`] plays on the device.

mod player;

pub use player::{MotionPlayer, PLAY_EVERY};

use serde::{Deserialize, Serialize};

use crate::ProtocolError;

/// One-byte QUIC datagram channel tag (`remote.*` input is `0x01`, the pen `0x02`).
pub const DATAGRAM_TAG: u8 = 0x03;
/// Largest datagram body accepted after [`DATAGRAM_TAG`].
pub const MAX_DATAGRAM_BYTES: usize = 128;
/// The sender's mouse stood still this long: it sends where that was once
/// more, on the control stream, in case the last datagram was lost.
pub const STILL_AFTER: std::time::Duration = std::time::Duration::from_millis(30);

/// Body of a datagram, and of `pointer.motion` (PC → phone or PC) where a
/// datagram won't do: how far the mouse has gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerMotion {
    /// The `motion` of the `pointer.enter` it belongs to: one still on its way
    /// from an earlier visit says nothing about this one.
    pub visit: u32,
    /// Counts what the PC sends of the mouse, clicks included, from 1.
    pub n: u32,
    /// The `n` of the last [`PointerAct`] before it (0: none).
    pub after: u32,
    /// Counts since the mouse came in, wrapping around.
    pub x: i32,
    pub y: i32,
    /// When it was sent, in milliseconds of the PC's own steady clock, wrapping
    /// around: any starting point, only the differences count.
    pub ms: u32,
}

impl PointerMotion {
    /// Encodes a datagram prefixed with [`DATAGRAM_TAG`].
    pub fn to_datagram(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + MAX_DATAGRAM_BYTES);
        out.push(DATAGRAM_TAG);
        let _ = ciborium::into_writer(self, &mut out);
        out
    }

    /// Decodes a datagram prefixed with [`DATAGRAM_TAG`].
    pub fn from_datagram(bytes: &[u8]) -> Result<Self, ProtocolError> {
        let Some((&DATAGRAM_TAG, body)) = bytes.split_first() else {
            return Err(ProtocolError::BadMessage("not a pointer datagram".into()));
        };
        if body.len() > MAX_DATAGRAM_BYTES {
            return Err(ProtocolError::FrameTooLarge(body.len()));
        }
        ciborium::from_reader(body).map_err(|e| ProtocolError::BadMessage(crate::error::decoding_error(&e)))
    }
}

/// Body of `pointer.act` (PC → phone or PC): what must come in order. The
/// mouse is at `x`, `y` (as [`PointerMotion`] counts), with `buttons` held and
/// the wheel turned by `wheel` notches, as in `pointer.move`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerAct {
    pub n: u32,
    pub x: i32,
    pub y: i32,
    #[serde(default)]
    pub buttons: u8,
    #[serde(default)]
    pub wheel: i8,
}

impl PointerAct {
    pub fn is_valid(&self) -> bool {
        self.buttons <= 7
    }
}

/// The mouse as the PC counts it, from `pointer.enter` to `pointer.leave`.
#[derive(Debug, Clone)]
pub struct MotionSender {
    visit: u32,
    n: u32,
    /// The last [`PointerAct`]'s number.
    act: u32,
    x: i32,
    y: i32,
    buttons: u8,
    /// Whether the newest move went only as a datagram, which can be lost.
    unsure: bool,
}

impl MotionSender {
    /// The mouse came in, with `motion: visit` in its `pointer.enter`.
    pub fn new(visit: u32) -> Self {
        MotionSender { visit, n: 0, act: 0, x: 0, y: 0, buttons: 0, unsure: false }
    }

    /// The buttons held.
    pub fn buttons(&self) -> u8 {
        self.buttons
    }

    /// It moved by `dx`, `dy` at `ms`, and nothing else: a datagram.
    pub fn moved(&mut self, dx: i32, dy: i32, ms: u32) -> PointerMotion {
        self.go(dx, dy);
        self.unsure = true;
        self.motion(ms)
    }

    /// It moved, and a button or the wheel did too: for the stream.
    pub fn act(&mut self, dx: i32, dy: i32, buttons: u8, wheel: i8) -> PointerAct {
        self.go(dx, dy);
        self.act = self.n;
        self.buttons = buttons;
        self.unsure = false;
        PointerAct { n: self.n, x: self.x, y: self.y, buttons, wheel }
    }

    /// Something else is about to go on the stream (a key): what makes sure the
    /// moves before it are done first. `None` when they surely are.
    pub fn before_other_input(&mut self) -> Option<PointerAct> {
        self.unsure.then(|| self.act(0, 0, self.buttons, 0))
    }

    /// Where the mouse is, once more and on the stream, so it surely gets
    /// there. `None` when it surely did.
    pub fn make_sure(&mut self, ms: u32) -> Option<PointerMotion> {
        std::mem::take(&mut self.unsure).then(|| self.motion(ms))
    }

    fn go(&mut self, dx: i32, dy: i32) {
        self.n = self.n.wrapping_add(1);
        self.x = self.x.wrapping_add(dx);
        self.y = self.y.wrapping_add(dy);
    }

    fn motion(&self, ms: u32) -> PointerMotion {
        PointerMotion { visit: self.visit, n: self.n, after: self.act, x: self.x, y: self.y, ms }
    }
}

#[cfg(test)]
mod tests;
