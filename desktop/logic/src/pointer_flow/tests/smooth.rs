// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The mouse beside the PC on a Wi-Fi that pauses, before and after #432, with
//! the pauses a user measured on a MacBook Air (discussion #432): the PC's
//! [`Pace`], the totals and the device's player as they run, over a made-up
//! network. `cargo test -p nectarlink-desktop-logic smooth -- --nocapture`
//! prints the numbers.

use std::time::{Duration, Instant};

use nectarlink_core::PointerMove;
use nectarlink_protocol::pointer::{MotionPlayer, MotionSender, PLAY_EVERY, PointerMotion, STILL_AFTER};

use super::super::*;

/// When each pause ended and how long it was, in ms: the run whose pauses came
/// every 524 ms, and the one after a restart of the Mac app.
const EVERY_524_MS: [(f64, f64); 31] = [
    (236.9, 82.5),
    (761.4, 75.3),
    (1286.4, 84.4),
    (1810.0, 74.4),
    (2337.0, 83.3),
    (2859.4, 74.4),
    (3383.2, 83.5),
    (3907.8, 81.7),
    (4436.5, 84.5),
    (4956.0, 84.4),
    (5480.3, 75.4),
    (6004.4, 88.2),
    (6530.8, 75.0),
    (7052.8, 84.1),
    (7576.9, 85.4),
    (8103.3, 81.2),
    (8625.9, 86.9),
    (9152.8, 80.5),
    (9674.1, 86.0),
    (10198.6, 80.1),
    (10722.9, 87.7),
    (11247.4, 76.6),
    (11772.2, 84.8),
    (12295.6, 71.6),
    (12823.3, 87.9),
    (13345.7, 73.1),
    (13870.1, 83.2),
    (14392.5, 74.0),
    (14920.8, 84.4),
    (15441.4, 72.5),
    (15965.5, 74.6),
];
const AFTER_A_RESTART: [(f64, f64); 16] = [
    (1031.9, 93.9),
    (1115.6, 83.7),
    (1897.5, 78.5),
    (2049.3, 99.4),
    (3013.9, 74.5),
    (3165.3, 79.1),
    (4024.3, 98.4),
    (4174.1, 54.9),
    (4345.1, 57.7),
    (6053.3, 50.8),
    (7992.5, 63.0),
    (9064.9, 54.6),
    (11780.7, 120.3),
    (13726.2, 57.2),
    (15786.4, 50.6),
    (15920.9, 51.5),
];
const RUN_MS: usize = 16_000;

/// One picture of a 60 Hz screen, in ms.
const PICTURE: f64 = 1000.0 / 60.0;

/// The way of a packet: 2 to 6 ms, in order, and none during a pause. Every
/// 50th is lost with `loses`.
struct Network<'a> {
    pauses: &'a [(f64, f64)],
    loses: bool,
    sent: u32,
    last: f64,
    noise: u32,
}

impl<'a> Network<'a> {
    fn new(pauses: &'a [(f64, f64)], loses: bool) -> Self {
        Network { pauses, loses, sent: 0, last: 0.0, noise: 7 }
    }

    /// When what's sent at `at` is there, and whether its packet was lost.
    fn carry(&mut self, at: f64) -> (f64, bool) {
        self.sent += 1;
        self.noise = self.noise.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let mut there = at + 2.0 + f64::from((self.noise >> 16) & 0xFF) / 64.0;
        if let Some((end, _)) = self.pauses.iter().find(|(end, long)| (end - long..*end).contains(&there)) {
            there = *end;
        }
        self.last = there.max(self.last + 0.02);
        (self.last, self.loses && self.sent.is_multiple_of(50))
    }
}

/// Where the pointer is from when on, in ms.
type Shown = Vec<(f64, (i32, i32))>;

/// The mouse's moves, `each` ms apart: where it is after each.
fn mouse(each: usize, way: impl Fn(f64) -> (i32, i32)) -> Shown {
    (0..RUN_MS).step_by(each).map(|ms| (ms as f64, way(ms as f64))).collect()
}

/// The user's test: a circle with a radius of 120 px, once in two seconds.
fn circle(ms: f64) -> (i32, i32) {
    let turn = ms / 2000.0 * std::f64::consts::TAU;
    ((120.0 * turn.sin()).round() as i32, (120.0 * (1.0 - turn.cos())).round() as i32)
}

/// Every move on the ordered stream, done as it comes. A lost packet comes
/// again 15 ms later, and what's behind it waits.
fn before(mouse: &Shown, mut network: Network) -> Shown {
    let mut held = 0.0;
    let carry = |&(at, to): &(f64, (i32, i32))| {
        let (there, lost) = network.carry(at);
        held = f64::max(held, if lost { there + 15.0 } else { there });
        (held, to)
    };
    mouse.iter().map(carry).collect()
}

/// [`Pace`], datagrams and the player.
fn now(mouse: &Shown, mut network: Network) -> Shown {
    let start = Instant::now();
    // Whole microseconds, so a time is the same there and back.
    let at = |ms: f64| start + Duration::from_micros((ms * 1000.0).round() as u64);
    let since = |at: Instant| at.duration_since(start).as_micros() as f64 / 1000.0;
    let (mut pace, mut pc) = (Pace::default(), MotionSender::new(1));
    let mut coming: Vec<(f64, PointerMotion)> = Vec::new();
    let mut send = |pc: &mut MotionSender, ms: f64, moved: PointerMove| {
        let motion = pc.moved(moved.dx, moved.dy, ms as u32);
        let (there, lost) = network.carry(ms);
        if !lost {
            coming.push((there, motion));
        }
    };
    let mut from = (0, 0);
    let mut last = 0.0;
    for &(ms, (x, y)) in mouse {
        if let Some(due) = pace.waits_until().map(since).filter(|&due| due < ms) {
            pace.take_due(at(due)).into_iter().for_each(|m| send(&mut pc, due, m));
        }
        let moved = PointerMove { dx: x - from.0, dy: y - from.1, buttons: 0, wheel: 0 };
        from = (x, y);
        if (moved.dx, moved.dy) != (0, 0) {
            pace.push(moved, at(ms)).into_iter().for_each(|m| send(&mut pc, ms, m));
        }
        last = ms;
    }
    if let Some(due) = pace.waits_until().map(since) {
        pace.take_due(at(due)).into_iter().for_each(|m| send(&mut pc, due, m));
        last = due;
    }
    // The last one again, on the stream, which loses nothing.
    let still = last + STILL_AFTER.as_secs_f64() * 1000.0;
    if let Some(motion) = pc.make_sure(still as u32) {
        coming.push((network.carry(still).0, motion));
    }

    let mut player = MotionPlayer::new(1);
    let (mut x, mut y) = (0, 0);
    let mut shown = Shown::new();
    let mut coming = coming.into_iter().peekable();
    let mut again: Option<f64> = None;
    loop {
        let next = coming.peek().map(|&(there, _)| there);
        let ms = match (next, again) {
            (Some(next), Some(again)) => next.min(again),
            (Some(ms), None) | (None, Some(ms)) => ms,
            (None, None) => return shown,
        };
        if next == Some(ms)
            && let Some((_, motion)) = coming.next()
        {
            player.motion(motion, at(ms));
        }
        for moved in player.due(at(ms)) {
            (x, y) = (x + moved.dx, y + moved.dy);
            shown.push((ms, (x, y)));
        }
        again = player.waits().then_some(ms + PLAY_EVERY.as_secs_f64() * 1000.0);
    }
}

/// How far the pointer goes from one picture to the next, in px.
fn steps(shown: &Shown) -> Vec<f64> {
    let (mut next, mut at) = (0, (0, 0));
    let pictures = 1..(RUN_MS as f64 / PICTURE) as usize;
    pictures
        .map(|picture| {
            let from = at;
            while let Some(&(ms, to)) = shown.get(next)
                && ms <= picture as f64 * PICTURE
            {
                (next, at) = (next + 1, to);
            }
            f64::from(at.0 - from.0).hypot(f64::from(at.1 - from.1))
        })
        .collect()
}

/// How long after the mouse made each move the pointer has made it too, in ms,
/// for a mouse that goes one to the right with every move.
fn delays(mouse: &Shown, shown: &Shown) -> Vec<f64> {
    let mut shown = shown.iter();
    let mut there = (0.0, (-1, 0));
    mouse
        .iter()
        .map(|&(made, (x, _))| {
            while there.1.0 < x {
                there = *shown.next().expect("the pointer gets all the way");
            }
            there.0 - made
        })
        .collect()
}

fn most(values: &[f64]) -> f64 {
    values.iter().copied().fold(0.0, f64::max)
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

#[test]
fn the_pointer_doesnt_jump_after_the_pauses_a_user_measured() {
    for (name, pauses) in [("every 524 ms", &EVERY_524_MS[..]), ("after a restart", &AFTER_A_RESTART[..])] {
        for each in [1, 2, 8] {
            for loses in [false, true] {
                let mouse = mouse(each, circle);
                let old = steps(&before(&mouse, Network::new(pauses, loses)));
                let shown = now(&mouse, Network::new(pauses, loses));
                let new = steps(&shown);
                let jumps = |steps: &[f64]| steps.iter().filter(|&&px| px > 20.0).count();
                println!(
                    "pauses {name}, a move every {each} ms, loses {loses}: longest step {:.1} px, now {:.1} px; \
                     steps over 20 px {}, now {}",
                    most(&old),
                    most(&new),
                    jumps(&old),
                    jumps(&new),
                );
                assert!(most(&new) < most(&old) * 0.65, "{name} {each} {loses}");
                assert!(jumps(&new) * 2 <= jumps(&old), "{name} {each} {loses}");
                assert_eq!(shown.last().unwrap().1, mouse.last().unwrap().1, "it ends where the mouse did");
            }
        }
    }
}

#[test]
fn nothing_waits_longer_than_it_did_without_pauses() {
    for each in [1, 2, 8] {
        let mouse = mouse(each, |ms| ((ms / each as f64) as i32 + 1, 0));
        let old = delays(&mouse, &before(&mouse, Network::new(&[], false)));
        let new = delays(&mouse, &now(&mouse, Network::new(&[], false)));
        println!(
            "no pauses, a move every {each} ms: {:.2} ms on average, now {:.2} ms; at most {:.2} ms, now {:.2} ms",
            mean(&old),
            mean(&new),
            most(&old),
            most(&new),
        );
        // Merging holds a move for up to 3 ms, and only a mouse that makes more than
        // 250 a second. A screen shows a picture every 17 ms, or every 4 at 240 Hz.
        let held = if each >= 4 { 0.0 } else { 4.0 - each as f64 };
        assert!(most(&new) <= most(&old) + held + 0.01, "{each}");
        assert!(mean(&new) <= mean(&old) + held / 2.0 + 0.3, "{each}");
    }
}

#[test]
fn after_a_pause_the_pointer_is_back_in_time_within_50_ms() {
    for each in [1, 2, 8] {
        let mouse = mouse(each, |ms| ((ms / each as f64) as i32 + 1, 0));
        let new = delays(&mouse, &now(&mouse, Network::new(&EVERY_524_MS, false)));
        let old = delays(&mouse, &before(&mouse, Network::new(&EVERY_524_MS, false)));
        println!(
            "pauses every 524 ms, a move every {each} ms: {:.2} ms on average, now {:.2} ms; at most {:.2} ms, now {:.2} ms",
            mean(&old),
            mean(&new),
            most(&old),
            most(&new),
        );
        for (&(made, _), &delay) in mouse.iter().zip(&new) {
            // Merged for up to 3 ms and on its way for up to 6 as the pause began.
            let held =
                EVERY_524_MS.iter().any(|&(end, long)| (end - long - 10.0..end + 50.0).contains(&made));
            assert!(held || delay <= 6.0 + 4.0, "{made}: {delay}");
        }
        assert!(most(&new) <= most(&old) + 10.0, "{} {}", most(&new), most(&old));
    }
}
