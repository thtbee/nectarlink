// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::time::{Duration, Instant};

/// From one page to the next: the phone's swipe, and an app's own page
/// settling after it. A swipe that came sooner would catch that page on its
/// way and could leave it where it was.
pub const PAGE_EVERY: Duration = Duration::from_millis(600);

/// A held key that last repeated longer ago than this was let go, though
/// nothing said so. The slowest Windows repeats is about twice a second.
const STILL_HELD: Duration = Duration::from_millis(700);

/// Presses that wait at most.
const MOST_WAITING: i32 = 20;

/// Page Up and Page Down while the mouse is on the phone (#1633): when each
/// page goes. Every press is a page, in turn, one up taking back one down that
/// still waits; a held key goes on page after page, and stops as it's let go.
///
/// Nothing here waits for the phone, so nothing that goes wrong with a page
/// can keep the next press from going.
#[derive(Debug, Clone, Default)]
pub struct Paging {
    /// When the page on its way is done, and the next may go.
    next_at: Option<Instant>,
    /// Presses that wait: down above 0, up below.
    waiting: i32,
    held: Option<HeldPage>,
}

/// The page key that's down.
#[derive(Debug, Clone, Copy)]
struct HeldPage {
    down: bool,
    /// When it last repeated; `None` while it's just a press.
    repeated: Option<Instant>,
}

impl Paging {
    /// Page Down (`down`) or Page Up went down at `now`, or repeats. Whether
    /// its page goes now; else it goes when it's due ([`Paging::due`]).
    pub fn pressed(&mut self, down: bool, now: Instant) -> bool {
        let repeats = match &mut self.held {
            Some(held) if held.down == down => {
                held.repeated = Some(now);
                true
            }
            held => {
                *held = Some(HeldPage { down, repeated: None });
                false
            }
        };
        if self.waiting == 0 && self.next_at.is_none_or(|at| now >= at) {
            self.next_at = Some(now + PAGE_EVERY);
            return true;
        }
        if !repeats {
            self.waiting = (self.waiting + if down { 1 } else { -1 }).clamp(-MOST_WAITING, MOST_WAITING);
        }
        false
    }

    /// The key was let go: it goes on no longer, and presses that wait still go.
    pub fn released(&mut self, down: bool) {
        self.held = self.held.filter(|held| held.down != down);
    }

    /// Something else was done on the phone: nothing that waits goes any more.
    pub fn stop(&mut self) {
        self.waiting = 0;
        self.held = None;
    }

    /// When to call [`Paging::go_on`], or `None` with no page on its way.
    pub fn due(&self) -> Option<Instant> {
        self.next_at
    }

    /// The page that goes at `now`, if one is due: down (`true`) or up.
    pub fn go_on(&mut self, now: Instant) -> Option<bool> {
        if self.next_at.is_none_or(|at| now < at) {
            return None;
        }
        let next = if self.waiting != 0 {
            let down = self.waiting > 0;
            self.waiting -= self.waiting.signum();
            Some(down)
        } else {
            let still = |at: Instant| now.saturating_duration_since(at) < STILL_HELD;
            self.held.filter(|held| held.repeated.is_some_and(still)).map(|held| held.down)
        };
        self.next_at = next.map(|_| now + PAGE_EVERY);
        next
    }
}
