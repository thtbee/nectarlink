// SPDX-License-Identifier: MPL-2.0
//! What the device the mouse is on does with what comes in.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use super::{PointerAct, PointerMotion};
use crate::messages::PointerMove;

/// How often to ask [`MotionPlayer::due`] again while moves wait: as often as
/// they come from the PC.
pub const PLAY_EVERY: Duration = Duration::from_millis(4);

/// A move that took this much longer than the one before it was held up. A Mac's
/// Wi-Fi pauses for 70 to 90 ms, about twice a second (discussion #432), and
/// shorter waits hardly show.
const HELD_UP_MS: f64 = 30.0;
/// The pointer makes up for what was held up in this long, three pictures of a
/// screen, instead of jumping there.
const CATCH_UP_MS: f64 = 50.0;

/// Moves kept at most: a second of them, far more than ever waits.
const MOST_WAITING: usize = 256;
/// The farthest one step goes, in moves of [`PointerMove::MAX_COUNTS`]: past
/// any screen there is.
const MOST_MOVES: i32 = 16;

/// The way from where the pointer stood in a pause to where the mouse is by now.
#[derive(Debug, Clone, Copy)]
struct CatchUp {
    since: Instant,
    /// The last move that came in time: when, and its `ms`.
    in_time: (Instant, u32),
    /// How long the first one after it was held up, in ms.
    behind: f64,
}

impl CatchUp {
    /// Whether `motion` is done by `now`. The pointer replays the PC's time,
    /// faster than it went until it has caught up with it.
    fn reached(&self, motion: &PointerMotion, now: Instant) -> bool {
        let (at, ms) = self.in_time;
        let left = 1.0 - ms_between(self.since, now) / CATCH_UP_MS;
        left <= 0.0 || pc_ms(ms, motion.ms) <= ms_between(at, now) - self.behind * left
    }
}

fn ms_between(from: Instant, to: Instant) -> f64 {
    to.saturating_duration_since(from).as_secs_f64() * 1000.0
}

/// From one `ms` to another, across the wrap.
fn pc_ms(from: u32, to: u32) -> f64 {
    f64::from(to.wrapping_sub(from) as i32)
}

/// Turns the totals back into moves, in order. They're done as they come, but
/// for those a pause of the network held up: they go one after the other over
/// the next [`CATCH_UP_MS`], unless a click needs them done.
#[derive(Debug, Clone)]
pub struct MotionPlayer {
    visit: u32,
    /// How far the pointer has been moved.
    x: i32,
    y: i32,
    buttons: u8,
    /// The number of the last [`PointerAct`] done.
    act: u32,
    /// The number of the newest move taken.
    newest: u32,
    /// Moves to play, oldest first.
    waiting: VecDeque<PointerMotion>,
    /// Moves that came before the click they follow.
    ahead: VecDeque<PointerMotion>,
    /// When the newest move in `waiting` came, and its `ms`.
    came: Option<(Instant, u32)>,
    catch_up: Option<CatchUp>,
}

impl MotionPlayer {
    /// For the `pointer.enter` with this `motion`.
    pub fn new(visit: u32) -> Self {
        MotionPlayer {
            visit,
            x: 0,
            y: 0,
            buttons: 0,
            act: 0,
            newest: 0,
            waiting: VecDeque::new(),
            ahead: VecDeque::new(),
            came: None,
            catch_up: None,
        }
    }

    /// A move came in at `now`. [`due`](Self::due) says what to do for it.
    pub fn motion(&mut self, motion: PointerMotion, now: Instant) {
        // Late or repeated: a newer one has said more.
        if motion.visit != self.visit || motion.n <= self.newest || motion.n <= self.act {
            return;
        }
        self.newest = motion.n;
        if motion.after > self.act {
            push(&mut self.ahead, motion);
        } else {
            self.wait(motion, now);
        }
    }

    /// Nothing is in front of `motion` any more but the moves before it.
    fn wait(&mut self, motion: PointerMotion, now: Instant) {
        if let Some((at, ms)) = self.came {
            let behind = ms_between(at, now) - pc_ms(ms, motion.ms);
            if behind >= HELD_UP_MS {
                self.catch_up = Some(CatchUp { since: now, in_time: (at, ms), behind });
            }
        }
        self.came = Some((now, motion.ms));
        push(&mut self.waiting, motion);
    }

    /// A click, a turn of the wheel, or a key about to come: what to do now, in
    /// order. The moves before it all come first, at once.
    pub fn act(&mut self, act: PointerAct, now: Instant) -> Vec<PointerMove> {
        let mut out = Vec::new();
        if act.n <= self.act {
            return out;
        }
        self.play(self.waiting.len(), &mut out);
        self.go_to(act.x, act.y, &mut out);
        if act.buttons != self.buttons || act.wheel != 0 {
            self.buttons = act.buttons;
            out.push(PointerMove { dx: 0, dy: 0, buttons: act.buttons, wheel: act.wheel });
        }
        self.act = act.n;
        if let Some(catch_up) = self.catch_up.take() {
            // The ones behind it were held up as long, and are caught up with anew.
            self.came = Some(catch_up.in_time);
        }
        while let Some(motion) = self.ahead.pop_front_if(|m| m.after <= act.n) {
            self.wait(motion, now);
        }
        out
    }

    /// The moves to do `now`, in order.
    pub fn due(&mut self, now: Instant) -> Vec<PointerMove> {
        let mut out = Vec::new();
        let count = match &self.catch_up {
            Some(catch_up) => self.waiting.iter().take_while(|m| catch_up.reached(m, now)).count(),
            None => self.waiting.len(),
        };
        self.play(count, &mut out);
        if self.catch_up.is_some_and(|c| ms_between(c.since, now) >= CATCH_UP_MS) {
            self.catch_up = None;
        }
        out
    }

    /// Whether moves wait for their time: ask again in [`PLAY_EVERY`].
    pub fn waits(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Does the first `count` moves that wait. With a button held each is done,
    /// so a line drawn keeps its shape; without, only where they end counts.
    fn play(&mut self, count: usize, out: &mut Vec<PointerMove>) {
        let skip = if self.buttons == 0 { count.saturating_sub(1) } else { 0 };
        self.waiting.drain(..skip);
        for _ in skip..count {
            let Some(PointerMotion { x, y, .. }) = self.waiting.pop_front() else { return };
            self.go_to(x, y, out);
        }
    }

    fn go_to(&mut self, x: i32, y: i32, out: &mut Vec<PointerMove>) {
        let most = PointerMove::MAX_COUNTS;
        let far = |to: i32, from: i32| to.wrapping_sub(from).clamp(-most * MOST_MOVES, most * MOST_MOVES);
        let (mut dx, mut dy) = (far(x, self.x), far(y, self.y));
        (self.x, self.y) = (x, y);
        while (dx, dy) != (0, 0) {
            let (now_x, now_y) = (dx.clamp(-most, most), dy.clamp(-most, most));
            out.push(PointerMove { dx: now_x, dy: now_y, buttons: self.buttons, wheel: 0 });
            (dx, dy) = (dx - now_x, dy - now_y);
        }
    }
}

fn push(queue: &mut VecDeque<PointerMotion>, motion: PointerMotion) {
    if queue.len() >= MOST_WAITING {
        // The next one makes up for it.
        queue.pop_front();
    }
    queue.push_back(motion);
}
