// SPDX-License-Identifier: MPL-2.0

use std::time::{Duration, Instant};

use super::*;
use crate::messages::PointerMove;

fn step(dx: i32, dy: i32, buttons: u8, wheel: i8) -> PointerMove {
    PointerMove { dx, dy, buttons, wheel }
}

#[test]
fn a_datagram_round_trips_and_is_small() {
    let widest = PointerMotion {
        visit: u32::MAX,
        n: u32::MAX,
        after: u32::MAX,
        x: i32::MIN,
        y: i32::MIN,
        ms: u32::MAX,
    };
    let bytes = widest.to_datagram();
    assert_eq!(bytes[0], DATAGRAM_TAG);
    assert!(bytes.len() - 1 <= MAX_DATAGRAM_BYTES, "{} bytes", bytes.len());
    assert_eq!(PointerMotion::from_datagram(&bytes).unwrap(), widest);

    let mut other = bytes.clone();
    other[0] = crate::pen::DATAGRAM_TAG;
    assert!(PointerMotion::from_datagram(&other).is_err());
    assert!(PointerMotion::from_datagram(&[]).is_err());
    assert!(PointerMotion::from_datagram(&[DATAGRAM_TAG]).is_err());
    assert!(PointerMotion::from_datagram(&[DATAGRAM_TAG; 500]).is_err());
}

#[test]
fn a_lost_move_is_made_up_for_and_a_late_one_does_nothing() {
    let now = Instant::now();
    let (mut pc, mut device) = (MotionSender::new(1), MotionPlayer::new(1));
    device.motion(pc.moved(5, 0, 0), now);
    assert_eq!(device.due(now), [step(5, 0, 0, 0)]);
    let late = pc.moved(3, 1, 4);
    let next = pc.moved(2, 1, 8);
    device.motion(next, now);
    assert_eq!(device.due(now), [step(5, 2, 0, 0)], "both, at once");
    device.motion(late, now);
    device.motion(next, now);
    assert_eq!(device.due(now), []);
    // One from an earlier visit says nothing.
    device.motion(PointerMotion { visit: 9, n: 99, ..next }, now);
    assert_eq!(device.due(now), []);
}

#[test]
fn the_last_move_is_sent_once_more_when_the_mouse_stands_still() {
    let now = Instant::now();
    let (mut pc, mut device) = (MotionSender::new(1), MotionPlayer::new(1));
    let _lost = pc.moved(7, 7, 0);
    device.motion(pc.make_sure(30).unwrap(), now);
    assert_eq!(device.due(now), [step(7, 7, 0, 0)]);
    assert_eq!(pc.make_sure(60), None, "once is enough on the stream");
    // It says nothing new to a device that has it.
    device.motion(pc.moved(1, 0, 100), now);
    assert_eq!(device.due(now), [step(1, 0, 0, 0)]);
    device.motion(pc.make_sure(130).unwrap(), now);
    assert_eq!(device.due(now), []);
}

#[test]
fn a_click_comes_after_the_moves_before_it_and_before_the_ones_after() {
    let now = Instant::now();
    let (mut pc, mut device) = (MotionSender::new(1), MotionPlayer::new(1));
    let _lost = pc.moved(10, 0, 0);
    let press = pc.act(0, 0, 1, 0);
    let drag = [pc.moved(1, 0, 4), pc.moved(1, 1, 8)];
    // The datagrams came first: they wait for the press.
    for motion in drag {
        device.motion(motion, now);
        assert_eq!(device.due(now), []);
    }
    assert_eq!(device.act(press, now), [step(10, 0, 0, 0), step(0, 0, 1, 0)], "moved there, then pressed");
    // With the button held each move is made, so a line drawn keeps its shape.
    assert_eq!(device.due(now), [step(1, 0, 1, 0), step(1, 1, 1, 0)]);
    let release = pc.act(0, 0, 0, 0);
    assert_eq!(device.act(release, now), [step(0, 0, 0, 0)]);
    assert_eq!(device.act(press, now), [], "an old one does nothing");
    // The wheel turns where the mouse is.
    let _lost = pc.moved(4, 0, 12);
    assert_eq!(device.act(pc.act(0, 0, 0, -1), now), [step(4, 0, 0, 0), step(0, 0, 0, -1)]);
}

#[test]
fn a_key_comes_after_the_moves_before_it() {
    let now = Instant::now();
    let (mut pc, mut device) = (MotionSender::new(1), MotionPlayer::new(1));
    assert_eq!(pc.before_other_input(), None, "nothing to wait for");
    pc.act(0, 0, 1, 0);
    assert_eq!(pc.before_other_input(), None);
    let mut pc = MotionSender::new(1);
    let _lost = pc.moved(6, 0, 0);
    assert_eq!(device.act(pc.before_other_input().unwrap(), now), [step(6, 0, 0, 0)], "no click with it");
    assert_eq!(pc.before_other_input(), None);
}

#[test]
fn a_long_way_goes_in_moves_a_device_takes_and_never_on_and_on() {
    let now = Instant::now();
    let most = PointerMove::MAX_COUNTS;
    let mut device = MotionPlayer::new(1);
    let mut pc = MotionSender::new(1);
    let _lost = [pc.moved(most, 0, 0), pc.moved(most, 0, 4)];
    device.motion(pc.moved(5, -3, 8), now);
    assert_eq!(device.due(now), [step(most, -3, 0, 0), step(most, 0, 0, 0), step(5, 0, 0, 0)]);
    let far = PointerMotion { visit: 1, n: 10, after: 0, x: i32::MAX, y: i32::MIN, ms: 12 };
    device.motion(far, now);
    let moves = device.due(now);
    assert!(moves.len() <= 16 && moves.iter().all(PointerMove::is_valid), "{}", moves.len());
    device.motion(PointerMotion { n: 11, x: far.x.wrapping_add(1), ..far }, now);
    assert_eq!(device.due(now), [step(1, 0, 0, 0)], "across the wrap");
}

#[test]
fn moves_that_wait_for_a_click_that_never_comes_dont_pile_up() {
    let now = Instant::now();
    let mut device = MotionPlayer::new(1);
    for n in 2..4000 {
        device.motion(PointerMotion { visit: 1, n, after: 1, x: n as i32, y: 0, ms: n }, now);
    }
    assert_eq!(device.due(now), []);
    assert_eq!(device.act(PointerAct { n: 1, x: 1, y: 0, buttons: 0, wheel: 0 }, now), [step(1, 0, 0, 0)]);
    assert_eq!(device.due(now), [step(3998, 0, 0, 0)]);
}

/// A PC sends a move of 1 every 4 ms from 0 on; the network holds up what's sent
/// after `from` until `until`.
fn held_up(device: &mut MotionPlayer, pc: &mut MotionSender, start: Instant, from: u32, until: u32) {
    for ms in (0..=until).step_by(4) {
        let at = if ms <= from { ms } else { until };
        device.motion(pc.moved(1, 0, ms), start + Duration::from_millis(at.into()));
        if ms <= from {
            assert_eq!(device.due(start + Duration::from_millis(at.into())), [step(1, 0, 0, 0)]);
        }
    }
}

fn gone(moves: &[PointerMove]) -> i32 {
    moves.iter().map(|m| m.dx).sum()
}

#[test]
fn what_a_pause_held_up_is_spread_over_three_pictures() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let (mut pc, mut device) = (MotionSender::new(1), MotionPlayer::new(1));
    held_up(&mut device, &mut pc, start, 100, 180);
    // 20 moves came at once. Over the next 50 ms, 12 more come in time.
    let mut steps = vec![gone(&device.due(at(180)))];
    for ms in (184..=232).step_by(4) {
        device.motion(pc.moved(1, 0, ms), at(ms.into()));
        steps.push(gone(&device.due(at(ms.into()))));
    }
    assert!(steps.iter().all(|&s| (0..=4).contains(&s)), "no jump: {steps:?}");
    assert_eq!(steps.iter().sum::<i32>(), 20 + 13, "and all of it is done: {steps:?}");
    assert!(!device.waits());
    // From then on they're done as they come.
    device.motion(pc.moved(1, 0, 236), at(236));
    assert_eq!(device.due(at(236)), [step(1, 0, 0, 0)]);
}

#[test]
fn a_click_doesnt_wait_for_what_a_pause_held_up() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let (mut pc, mut device) = (MotionSender::new(1), MotionPlayer::new(1));
    held_up(&mut device, &mut pc, start, 100, 180);
    let before = gone(&device.due(at(181)));
    assert!(before < 20 && device.waits());
    let press = device.act(pc.act(0, 0, 1, 0), at(182));
    assert_eq!(press, [step(20 - before, 0, 0, 0), step(0, 0, 1, 0)]);
    assert!(!device.waits());
    device.motion(pc.moved(1, 0, 184), at(184));
    assert_eq!(device.due(at(184)), [step(1, 0, 1, 0)], "the drag isn't held up");
}

#[test]
fn a_drag_keeps_its_shape_through_a_pause() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let (mut pc, mut device) = (MotionSender::new(1), MotionPlayer::new(1));
    device.act(pc.act(0, 0, 1, 0), start);
    device.motion(pc.moved(1, 0, 0), start);
    device.due(start);
    for ms in (4..=80).step_by(4) {
        device.motion(pc.moved(1, (ms / 4) as i32 % 2, ms), at(80));
    }
    let mut done = Vec::new();
    for ms in (80..=132).step_by(4) {
        done.extend(device.due(at(ms)));
    }
    let drawn: Vec<_> = (1..=20).map(|i| step(1, i % 2, 1, 0)).collect();
    assert_eq!(done, drawn, "every point of the line, in order");
}

#[test]
fn a_rest_a_slow_mouse_and_a_little_jitter_hold_nothing_back() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let (mut pc, mut device) = (MotionSender::new(1), MotionPlayer::new(1));
    // Sent, and on its way for so long: up to 29 ms more than the one before.
    for (sent, way) in [(0, 2), (8, 2), (16, 31), (60, 2), (3000, 3), (3100, 20), (3200, 2), (3204, 30)] {
        device.motion(pc.moved(1, 0, sent), at(u64::from(sent) + way));
        assert_eq!(device.due(at(u64::from(sent) + way)), [step(1, 0, 0, 0)], "sent at {sent}");
    }
    // The way is longer from now on: that's one catch-up, not a delay for good.
    let mut waited = 0;
    for sent in (3208..4000).step_by(8) {
        device.motion(pc.moved(1, 0, sent), at(u64::from(sent) + 90));
        waited += u32::from(gone(&device.due(at(u64::from(sent) + 90))) == 0);
    }
    assert!(waited < 7 && !device.waits(), "{waited}");
}
