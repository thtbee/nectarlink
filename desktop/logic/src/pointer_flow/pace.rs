// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! How often the moves of the PC's mouse go to the device beside it. A gaming
//! mouse reports 1000 times a second, and a screen shows 60 to 240 of them:
//! the rest only filled the network, and came out in one burst after each
//! pause of a Mac's Wi-Fi (discussion #432).

use std::time::{Duration, Instant};

use nectarlink_core::PointerMove;

use super::merge_move;

/// The least time between two moves: at most 250 a second.
pub const MOVE_EVERY: Duration = Duration::from_millis(4);

/// Merges moves that come faster than [`MOVE_EVERY`]. The first after a rest
/// goes at once, and so does whatever waits when a button or the wheel comes.
#[derive(Debug, Default)]
pub struct Pace {
    waiting: Option<PointerMove>,
    /// The buttons held as of the last move taken.
    buttons: u8,
    sent: Option<Instant>,
}

impl Pace {
    /// Takes the next move: what goes out now, in order.
    pub fn push(&mut self, moved: PointerMove, now: Instant) -> Vec<PointerMove> {
        let at_once = moved.wheel != 0 || moved.buttons != self.buttons;
        self.buttons = moved.buttons;
        let mut out = Vec::new();
        let (mut last, mut rest) = match self.waiting.take() {
            Some(mut waiting) if !at_once => {
                let rest = merge_move(&mut waiting, moved);
                (waiting, rest)
            }
            waiting => {
                out.extend(waiting);
                split(moved)
            }
        };
        // What one move can't carry goes next, ahead of anything else: the PC
        // already counted it, so dropping it would leave the pointer short of
        // where the PC has it.
        while let Some(over) = rest {
            out.push(last);
            (last, rest) = split(over);
        }
        if at_once || !out.is_empty() || self.due().is_none_or(|due| due <= now) {
            out.push(last);
            self.sent = Some(now);
        } else {
            self.waiting = Some(last);
        }
        out
    }

    /// When the move that waits goes out, if nothing sends it before.
    pub fn waits_until(&self) -> Option<Instant> {
        self.waiting.and(self.due())
    }

    /// The move that waits, once it's time.
    pub fn take_due(&mut self, now: Instant) -> Option<PointerMove> {
        if self.waits_until()? > now { None } else { self.flush(now) }
    }

    /// The move that waits, now: something else is about to go.
    pub fn flush(&mut self, now: Instant) -> Option<PointerMove> {
        let waiting = self.waiting.take()?;
        self.sent = Some(now);
        Some(waiting)
    }

    fn due(&self) -> Option<Instant> {
        self.sent.map(|sent| sent + MOVE_EVERY)
    }
}

/// A move as far as one carries, and what's over.
fn split(mut moved: PointerMove) -> (PointerMove, Option<PointerMove>) {
    let nothing = PointerMove { dx: 0, dy: 0, ..moved };
    let rest = merge_move(&mut moved, nothing);
    (moved, rest)
}
