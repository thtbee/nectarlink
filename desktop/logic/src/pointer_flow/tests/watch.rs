// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const SCREEN: Bounds = Bounds { left: -1920, top: 0, right: 2560, bottom: 1440 };

#[test]
fn a_push_against_the_edge_goes_over_and_a_pass_along_it_does_not() {
    let whole = EdgeZone::default();
    let mut watch = EdgeWatch::new(Side::Right);
    // Moving towards the edge isn't a push yet.
    assert!(!watch.moved(2500, 700, 1000, SCREEN, SCREEN, whole, 200));
    assert!(!watch.moved(2559, 700, 1020, SCREEN, SCREEN, whole, 200));
    assert!(!watch.moved(2559, 701, 1120, SCREEN, SCREEN, whole, 200));
    assert!(
        watch.moved(2559, 701, 1220, SCREEN, SCREEN, whole, 200),
        "three steady pushes reaching dwell delay"
    );

    // Sliding down the edge to a corner isn't.
    let mut watch = EdgeWatch::new(Side::Right);
    let mut t = 1000;
    for y in (0..400).step_by(20) {
        assert!(!watch.moved(2559, y, t, SCREEN, SCREEN, whole, 200));
        t += 20;
    }
    // The left edge is the left of the leftmost screen.
    let mut watch = EdgeWatch::new(Side::Left);
    assert!(
        !watch.moved(0, 300, 1000, SCREEN, SCREEN, whole, 200),
        "the main screen's left edge isn't the PC's"
    );
    assert!(!watch.moved(-1920, 300, 1050, SCREEN, SCREEN, whole, 200));
    assert!(!watch.moved(-1920, 300, 1150, SCREEN, SCREEN, whole, 200));
    assert!(watch.moved(-1920, 300, 1250, SCREEN, SCREEN, whole, 200));
}

#[test]
fn three_steady_pushes_can_overshoot_by_different_amounts() {
    let whole = EdgeZone::default();
    for (side, [a, b, c]) in [(Side::Right, [2559, 2565, 2561]), (Side::Left, [-1925, -1920, -1923])] {
        let mut watch = EdgeWatch::new(side);
        assert!(!watch.moved(a, 300, 1000, SCREEN, SCREEN, whole, 200));
        assert!(!watch.moved(b, 301, 1100, SCREEN, SCREEN, whole, 200));
        assert!(watch.moved(c, 300, 1200, SCREEN, SCREEN, whole, 200));
    }
}

#[test]
fn a_local_drag_interrupts_the_edge_push() {
    let whole = EdgeZone::default();
    let mut watch = EdgeWatch::new(Side::Right);
    assert!(!watch.moved(2559, 700, 1000, SCREEN, SCREEN, whole, 200));
    assert!(!watch.moved(2559, 700, 1100, SCREEN, SCREEN, whole, 200));
    watch.clear_push();
    assert!(!watch.moved(2559, 700, 1200, SCREEN, SCREEN, whole, 200));
    assert!(!watch.moved(2559, 700, 1300, SCREEN, SCREEN, whole, 200));
    assert!(watch.moved(2559, 700, 1400, SCREEN, SCREEN, whole, 200));
}

#[test]
fn back_from_the_phone_it_has_to_leave_the_edge_before_going_over_again() {
    let whole = EdgeZone::default();
    let mut watch = EdgeWatch::new(Side::Right);
    watch.disarm();
    for i in 0..10 {
        assert!(!watch.moved(2559, 700, 1000 + i * 50, SCREEN, SCREEN, whole, 200));
    }
    assert!(!watch.moved(2559 - REARM, 700, 2000, SCREEN, SCREEN, whole, 200), "far enough back");
    assert!(!watch.moved(2559, 700, 2100, SCREEN, SCREEN, whole, 200));
    assert!(!watch.moved(2559, 700, 2200, SCREEN, SCREEN, whole, 200));
    assert!(watch.moved(2559, 700, 2300, SCREEN, SCREEN, whole, 200));
}

#[test]
fn edge_watch_only_crosses_inside_the_configured_zone() {
    // Left monitor is shorter than the virtual desktop (1080 vs 1440):
    // zone is measured on that monitor's own vertical bounds.
    let left_monitor = Bounds { left: -1920, top: 0, right: 0, bottom: 1080 };
    let mid50 = EdgeZone { position: ZonePosition::Middle, height_percent: 50 };
    let mut watch = EdgeWatch::new(Side::Left);
    // Pushes outside the middle 50% (270..810) never cross.
    for i in 0..5 {
        assert!(!watch.moved(-1920, 100, 1000 + i * 80, SCREEN, left_monitor, mid50, 200));
    }
    for i in 0..5 {
        assert!(!watch.moved(-1920, 900, 2000 + i * 80, SCREEN, left_monitor, mid50, 200));
    }
    // Moving from just outside the zone into it starts fresh inside the zone.
    assert!(!watch.moved(-1920, 269, 3000, SCREEN, left_monitor, mid50, 200));
    assert!(!watch.moved(-1920, 270, 3050, SCREEN, left_monitor, mid50, 200));
    assert!(!watch.moved(-1920, 270, 3150, SCREEN, left_monitor, mid50, 200));
    assert!(watch.moved(-1920, 270, 3250, SCREEN, left_monitor, mid50, 200));
}

#[test]
fn dwell_delay_waits_for_continuous_push_and_rejects_pause_then_nudge() {
    let whole = EdgeZone::default();
    let mut watch = EdgeWatch::new(Side::Right);
    // 500 ms dwell: rapid pushes before 500 ms stay on the PC.
    for step in 0..24 {
        assert!(!watch.moved(2559, 500, 1000 + step * 20, SCREEN, SCREEN, whole, 500));
    }
    // At 1500 ms (500 ms elapsed) it crosses.
    assert!(watch.moved(2559, 500, 1500, SCREEN, SCREEN, whole, 500));

    // Resting at the edge for 600 ms then nudging once resets the streak.
    let mut watch = EdgeWatch::new(Side::Right);
    assert!(!watch.moved(2559, 500, 1000, SCREEN, SCREEN, whole, 500));
    assert!(!watch.moved(2559, 500, 1020, SCREEN, SCREEN, whole, 500));
    // Long pause (> MAX_PUSH_GAP_MS): streak resets.
    assert!(!watch.moved(2559, 500, 1700, SCREEN, SCREEN, whole, 500));
    assert!(!watch.moved(2559, 500, 1800, SCREEN, SCREEN, whole, 500));
    assert!(!watch.moved(2559, 500, 2100, SCREEN, SCREEN, whole, 500));
    assert!(watch.moved(2559, 500, 2200, SCREEN, SCREEN, whole, 500));

    // 2-second maximum dwell and u32 clock wraparound.
    let mut watch = EdgeWatch::new(Side::Left);
    let start = u32::MAX - 500;
    for step in 0..19 {
        let t = start.wrapping_add(step * 100);
        assert!(!watch.moved(-1920, 500, t, SCREEN, SCREEN, whole, 2000));
    }
    assert!(watch.moved(-1920, 500, start.wrapping_add(2000), SCREEN, SCREEN, whole, 2000));
}

#[test]
fn instant_crossing_needs_deliberate_speed_or_tiny_dwell() {
    let whole = EdgeZone::default();
    // Deliberate fast horizontal approach into the edge: crosses on the 2nd edge move (~8 ms).
    let mut watch = EdgeWatch::new(Side::Right);
    assert!(!watch.moved(2500, 500, 1000, SCREEN, SCREEN, whole, 0));
    assert!(!watch.moved(2559, 500, 1016, SCREEN, SCREEN, whole, 0), "first pixel touch doesn't cross");
    assert!(watch.moved(2561, 500, 1024, SCREEN, SCREEN, whole, 0), "second push crosses right away");

    // Diagonal fling (e.g. towards a corner close button): not treated as a fast horizontal approach.
    let mut watch = EdgeWatch::new(Side::Right);
    assert!(!watch.moved(2530, 600, 1000, SCREEN, SCREEN, whole, 0));
    assert!(!watch.moved(2559, 500, 1016, SCREEN, SCREEN, whole, 0));
    assert!(!watch.moved(2559, 500, 1024, SCREEN, SCREEN, whole, 0), "too brief without horizontal approach");

    // Slow creep up to the edge: doesn't cross on 2 quick ticks, but a brief deliberate push crosses.
    let mut watch = EdgeWatch::new(Side::Right);
    assert!(!watch.moved(2555, 500, 1000, SCREEN, SCREEN, whole, 0));
    assert!(!watch.moved(2559, 500, 1050, SCREEN, SCREEN, whole, 0));
    assert!(!watch.moved(2559, 500, 1060, SCREEN, SCREEN, whole, 0));
    assert!(!watch.moved(2559, 500, 1070, SCREEN, SCREEN, whole, 0));
    assert!(
        watch.moved(2559, 500, 1085, SCREEN, SCREEN, whole, 0),
        "tiny dwell fallback lets slow deliberate push cross"
    );
}

#[test]
fn heights_map_between_screens() {
    assert_eq!(fraction(0, 0, 1440), 0.0);
    assert_eq!(fraction(1439, 0, 1440), 1.0);
    assert_eq!(at_fraction(0.5, 0, 1001), 500);
    assert_eq!(at_fraction(fraction(720, 0, 1441), 0, 1441), 720);
    assert_eq!(at_fraction(2.0, 100, 200), 199, "never past the screen");
}

#[test]
fn the_cursor_comes_back_on_the_edge_it_left_at_the_height_it_left_the_phone_at() {
    let main = Bounds { left: 0, top: 0, right: 1920, bottom: 1080 };
    // Over the left edge, a third of the way down; back at the top of
    // the phone's edge, and at the bottom.
    assert_eq!(return_point((0, 360), Some(0.0), main), (0, 0));
    assert_eq!(return_point((0, 360), Some(1.0), main), (0, 1079));
    assert_eq!(return_point((0, 360), Some(0.5), main), (0, 540));
    // Over the right edge of the right-hand screen of two.
    let right = Bounds { left: 1920, top: -200, right: 4480, bottom: 1240 };
    assert_eq!(return_point((4479, 100), Some(0.25), right), (4479, 160));
    // Never past the screen, whatever the phone said.
    assert_eq!(return_point((4479, 100), Some(1.5), right), (4479, 1239));
    assert_eq!(return_point((4479, 100), Some(-0.5), right), (4479, -200));
    // The phone went away: where it went over.
    assert_eq!(return_point((0, 360), None, main), (0, 360));
}

#[test]
fn the_cursor_hides_only_while_the_mouse_is_on_the_phone_and_the_setting_is_on() {
    // The mouse goes over: hidden, unless the setting is off.
    assert!(hides_cursor(true, true));
    assert!(!hides_cursor(true, false));
    // Every way back to the PC (at the edge, Ctrl+Alt+Esc, the phone
    // lost, stopped) clears "on the phone": shown again, whatever the setting.
    assert!(!hides_cursor(false, true));
    assert!(!hides_cursor(false, false));
}

#[test]
fn queued_edge_moves_stop_at_the_first_parked_move() {
    for dx in [-1280, 1279] {
        let mut edge = Some((dx, -100));
        assert!(queued_edge_move(&mut edge, (dx + 5, -98)));
        assert!(queued_edge_move(&mut edge, (dx, -100)));
        assert!(!queued_edge_move(&mut edge, (3, -1)));
        assert!(!queued_edge_move(&mut edge, (dx, -100)));
    }
}

#[test]
fn a_move_worked_out_from_the_held_cursor_is_caught_after_coming_back() {
    let park = (960, 540);
    let edge = (0, 108);
    // Windows had worked it out from the middle of the screen, where the
    // cursor was held: it would put the cursor back there.
    assert!(held_move((967, 541), edge, park));
    assert!(held_move((955, 530), edge, park));
    // Worked out from the edge, where the cursor is now: it goes.
    assert!(!held_move((7, 109), edge, park));
    assert!(!held_move((0, 100), edge, park));
    // A fast flick from the edge, most of the way to the middle, still goes.
    assert!(!held_move((300, 200), edge, park));
    // The cursor couldn't be put at the edge: nothing to tell apart.
    assert!(!held_move((967, 541), park, park));
}

/// Every move, or only those `NearEdge` passes on: the mouse goes over at the
/// same move either way.
#[test]
fn moves_away_from_the_edge_can_be_left_out() {
    let whole = EdgeZone::default();
    // Fast straight into the edge, coming back, away, slowly along and in again.
    let mut moves = Vec::new();
    let mut ms = 1000;
    let mut go = |x: i32, y: i32, dt: u32| {
        ms += dt;
        moves.push(Seen { x, y, ms, can_push: true });
    };
    for x in (0..2500).step_by(100) {
        go(x, 700, 8);
    }
    for _ in 0..4 {
        go(2559, 700, 8);
    }
    for x in [2550, 2530, 2400, 1500, 300] {
        go(x, 690, 8);
    }
    // One jump from far away.
    for _ in 0..3 {
        go(2570, 691, 10);
    }
    for x in [2000, 2558] {
        go(x, 500, 200);
    }
    for _ in 0..40 {
        go(2559, 500, 8);
    }
    for dwell in [0, 200] {
        let crossings = |moves: &[Seen]| -> Vec<u32> {
            let mut watch = EdgeWatch::new(Side::Right);
            let mut over = Vec::new();
            for m in moves {
                if watch.moved(m.x, m.y, m.ms, SCREEN, SCREEN, whole, dwell) {
                    over.push(m.ms);
                    watch.disarm();
                }
            }
            over
        };
        let mut near = NearEdge::default();
        let passed: Vec<Seen> = moves
            .iter()
            .flat_map(|m| near.pass(Side::Right, SCREEN.left, SCREEN.right, *m))
            .flatten()
            .collect();
        assert!(passed.len() < moves.len());
        let all = crossings(&moves);
        assert!(!all.is_empty(), "dwell {dwell}");
        assert_eq!(crossings(&passed), all, "dwell {dwell}");
    }
}

#[test]
fn nothing_is_passed_on_far_from_the_edge() {
    let mut near = NearEdge::default();
    for x in -1000..2000 {
        let seen = Seen { x, y: 5, ms: 0, can_push: true };
        assert_eq!(near.pass(Side::Right, SCREEN.left, SCREEN.right, seen), [None, None]);
    }
    // Reaching the edge brings the move it came from along, leaving it is told once.
    let at = |x: i32| Seen { x, y: 5, ms: 1, can_push: true };
    assert_eq!(
        near.pass(Side::Right, SCREEN.left, SCREEN.right, at(2559)),
        [Some(Seen { x: 1999, ms: 0, ..at(0) }), Some(at(2559))]
    );
    assert_eq!(near.pass(Side::Right, SCREEN.left, SCREEN.right, at(100)), [None, Some(at(100))]);
    assert_eq!(near.pass(Side::Right, SCREEN.left, SCREEN.right, at(99)), [None, None]);
    // The other side of the PC.
    assert_eq!(near.pass(Side::Left, SCREEN.left, SCREEN.right, at(-1920)), [Some(at(99)), Some(at(-1920))]);
}
