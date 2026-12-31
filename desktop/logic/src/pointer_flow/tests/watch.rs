// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

const SCREEN: Bounds = Bounds { left: -1920, top: 0, right: 2560, bottom: 1440 };

/// The left or right edge of [`SCREEN`] at 100 %.
fn at(zone: EdgeZone, dwell_ms: u32) -> FacingEdge {
    let free = (SCREEN.top, SCREEN.bottom);
    FacingEdge { screen: SCREEN, dpi: 96, here: true, free, zone, dwell_ms, at_edge: AtEdge::Nothing }
}

#[test]
fn a_push_against_the_edge_goes_over_and_a_pass_along_it_does_not() {
    let whole = EdgeZone::default();
    let mut watch = EdgeWatch::new(Side::Right);
    // Moving towards the edge isn't a push yet.
    assert!(!watch.moved(2500, 700, 1000, &at(whole, 200)));
    assert!(!watch.moved(2559, 700, 1020, &at(whole, 200)));
    assert!(!watch.moved(2559, 701, 1120, &at(whole, 200)));
    assert!(watch.moved(2559, 701, 1220, &at(whole, 200)), "three steady pushes reaching dwell delay");

    // Sliding down the edge to a corner isn't.
    let mut watch = EdgeWatch::new(Side::Right);
    let mut t = 1000;
    for y in (0..400).step_by(20) {
        assert!(!watch.moved(2559, y, t, &at(whole, 200)));
        t += 20;
    }
    // The left edge is the left of the leftmost screen.
    let mut watch = EdgeWatch::new(Side::Left);
    assert!(!watch.moved(0, 300, 1000, &at(whole, 200)), "the main screen's left edge isn't the PC's");
    assert!(!watch.moved(-1920, 300, 1050, &at(whole, 200)));
    assert!(!watch.moved(-1920, 300, 1150, &at(whole, 200)));
    assert!(watch.moved(-1920, 300, 1250, &at(whole, 200)));
}

#[test]
fn three_steady_pushes_can_overshoot_by_different_amounts() {
    let whole = EdgeZone::default();
    for (side, [a, b, c]) in [(Side::Right, [2559, 2565, 2561]), (Side::Left, [-1925, -1920, -1923])] {
        let mut watch = EdgeWatch::new(side);
        assert!(!watch.moved(a, 300, 1000, &at(whole, 200)));
        assert!(!watch.moved(b, 301, 1100, &at(whole, 200)));
        assert!(watch.moved(c, 300, 1200, &at(whole, 200)));
    }
}

#[test]
fn a_local_drag_interrupts_the_edge_push() {
    let whole = EdgeZone::default();
    let mut watch = EdgeWatch::new(Side::Right);
    assert!(!watch.moved(2559, 700, 1000, &at(whole, 200)));
    assert!(!watch.moved(2559, 700, 1100, &at(whole, 200)));
    watch.clear_push();
    assert!(!watch.moved(2559, 700, 1200, &at(whole, 200)));
    assert!(!watch.moved(2559, 700, 1300, &at(whole, 200)));
    assert!(watch.moved(2559, 700, 1400, &at(whole, 200)));
}

#[test]
fn back_from_the_phone_it_has_to_leave_the_edge_before_going_over_again() {
    let whole = EdgeZone::default();
    let mut watch = EdgeWatch::new(Side::Right);
    watch.disarm();
    for i in 0..10 {
        assert!(!watch.moved(2559, 700, 1000 + i * 50, &at(whole, 200)));
    }
    assert!(!watch.moved(2559 - REARM, 700, 2000, &at(whole, 200)), "far enough back");
    assert!(!watch.moved(2559, 700, 2100, &at(whole, 200)));
    assert!(!watch.moved(2559, 700, 2200, &at(whole, 200)));
    assert!(watch.moved(2559, 700, 2300, &at(whole, 200)));
}

#[test]
fn edge_watch_only_crosses_inside_the_configured_zone() {
    // Left monitor is shorter than the virtual desktop (1080 vs 1440):
    // zone is measured on that monitor's own vertical bounds.
    let left_monitor = Bounds { left: -1920, top: 0, right: 0, bottom: 1080 };
    let mid50 = EdgeZone { position: ZonePosition::Middle, height_percent: 50, ..EdgeZone::default() };
    let edge = FacingEdge { screen: left_monitor, free: (0, 1080), ..at(mid50, 200) };
    let mut watch = EdgeWatch::new(Side::Left);
    // Pushes outside the middle 50% (270..810) never cross.
    for i in 0..5 {
        assert!(!watch.moved(-1920, 100, 1000 + i * 80, &edge));
    }
    for i in 0..5 {
        assert!(!watch.moved(-1920, 900, 2000 + i * 80, &edge));
    }
    // Moving from just outside the zone into it starts fresh inside the zone.
    assert!(!watch.moved(-1920, 269, 3000, &edge));
    assert!(!watch.moved(-1920, 270, 3050, &edge));
    assert!(!watch.moved(-1920, 270, 3150, &edge));
    assert!(watch.moved(-1920, 270, 3250, &edge));
}

#[test]
fn dwell_delay_waits_for_continuous_push_and_rejects_pause_then_nudge() {
    let whole = EdgeZone::default();
    let mut watch = EdgeWatch::new(Side::Right);
    // 500 ms dwell: rapid pushes before 500 ms stay on the PC.
    for step in 0..24 {
        assert!(!watch.moved(2559, 500, 1000 + step * 20, &at(whole, 500)));
    }
    // At 1500 ms (500 ms elapsed) it crosses.
    assert!(watch.moved(2559, 500, 1500, &at(whole, 500)));

    // Resting at the edge for 600 ms then nudging once resets the streak.
    let mut watch = EdgeWatch::new(Side::Right);
    assert!(!watch.moved(2559, 500, 1000, &at(whole, 500)));
    assert!(!watch.moved(2559, 500, 1020, &at(whole, 500)));
    // Long pause (> MAX_PUSH_GAP_MS): streak resets.
    assert!(!watch.moved(2559, 500, 1700, &at(whole, 500)));
    assert!(!watch.moved(2559, 500, 1800, &at(whole, 500)));
    assert!(!watch.moved(2559, 500, 2100, &at(whole, 500)));
    assert!(watch.moved(2559, 500, 2200, &at(whole, 500)));

    // 2-second maximum dwell and u32 clock wraparound.
    let mut watch = EdgeWatch::new(Side::Left);
    let start = u32::MAX - 500;
    for step in 0..19 {
        let t = start.wrapping_add(step * 100);
        assert!(!watch.moved(-1920, 500, t, &at(whole, 2000)));
    }
    assert!(watch.moved(-1920, 500, start.wrapping_add(2000), &at(whole, 2000)));
}

#[test]
fn instant_crossing_needs_deliberate_speed_or_tiny_dwell() {
    let whole = EdgeZone::default();
    // Deliberate fast horizontal approach into the edge: crosses on the 2nd edge move (~8 ms).
    let mut watch = EdgeWatch::new(Side::Right);
    assert!(!watch.moved(2500, 500, 1000, &at(whole, 0)));
    assert!(!watch.moved(2559, 500, 1016, &at(whole, 0)), "first pixel touch doesn't cross");
    assert!(watch.moved(2561, 500, 1024, &at(whole, 0)), "second push crosses right away");

    // Diagonal fling (e.g. towards a corner close button): not treated as a fast horizontal approach.
    let mut watch = EdgeWatch::new(Side::Right);
    assert!(!watch.moved(2530, 600, 1000, &at(whole, 0)));
    assert!(!watch.moved(2559, 500, 1016, &at(whole, 0)));
    assert!(!watch.moved(2559, 500, 1024, &at(whole, 0)), "too brief without horizontal approach");

    // Slow creep up to the edge: doesn't cross on 2 quick ticks, but a brief deliberate push crosses.
    let mut watch = EdgeWatch::new(Side::Right);
    assert!(!watch.moved(2555, 500, 1000, &at(whole, 0)));
    assert!(!watch.moved(2559, 500, 1050, &at(whole, 0)));
    assert!(!watch.moved(2559, 500, 1060, &at(whole, 0)));
    assert!(!watch.moved(2559, 500, 1070, &at(whole, 0)));
    assert!(
        watch.moved(2559, 500, 1085, &at(whole, 0)),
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
    let left = Side::Left;
    assert_eq!(return_point(left, (0, 360), Some(0.0), main), (0, 0));
    assert_eq!(return_point(left, (0, 360), Some(1.0), main), (0, 1079));
    assert_eq!(return_point(left, (0, 360), Some(0.5), main), (0, 540));
    // Over the right edge of the right-hand screen of two.
    let screen = Bounds { left: 1920, top: -200, right: 4480, bottom: 1240 };
    let right = Side::Right;
    assert_eq!(return_point(right, (4479, 100), Some(0.25), screen), (4479, 160));
    // Never past the screen, whatever the phone said.
    assert_eq!(return_point(right, (4479, 100), Some(1.5), screen), (4479, 1239));
    assert_eq!(return_point(right, (4479, 100), Some(-0.5), screen), (4479, -200));
    // Over the top, a quarter of the way along it.
    assert_eq!(return_point(Side::Top, (3000, -200), Some(0.25), screen), (2560, -200));
    assert_eq!(return_point(Side::Top, (3000, -200), Some(1.0), screen), (4479, -200));
    // The phone went away: where it went over.
    assert_eq!(return_point(left, (0, 360), None, main), (0, 360));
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
                if watch.moved(m.x, m.y, m.ms, &at(whole, dwell)) {
                    over.push(m.ms);
                    watch.disarm();
                }
            }
            over
        };
        let mut near = NearEdge::default();
        let passed: Vec<Seen> = moves.iter().flat_map(|m| near.pass(EDGE - m.x, *m)).flatten().collect();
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
        assert_eq!(near.pass(EDGE - x, seen), [None, None]);
    }
    // Reaching the edge brings the move it came from along, leaving it is told once.
    let at = |x: i32| Seen { x, y: 5, ms: 1, can_push: true };
    let mut pass = |x: i32| near.pass(EDGE - x, at(x));
    assert_eq!(pass(2559), [Some(Seen { x: 1999, ms: 0, ..at(0) }), Some(at(2559))]);
    assert_eq!(pass(100), [None, Some(at(100))]);
    assert_eq!(pass(99), [None, None]);
    assert_eq!(pass(2570), [Some(at(99)), Some(at(2570))], "past it");
}

/// The mouse's hand on the PC, its phone on the right: where the hook sees each
/// move go, past the edge too, from where the last one left the cursor.
struct Path {
    moves: Vec<(i32, i32, u32)>,
    x: i32,
    y: i32,
    ms: u32,
}

const EDGE: i32 = SCREEN.right - 1;

impl Path {
    fn from(x: i32, y: i32) -> Self {
        Path { moves: Vec::new(), x, y, ms: 1000 }
    }

    /// `times` moves of (`dx`, `dy`), one every `every` ms.
    fn go(mut self, dx: i32, dy: i32, every: u32, times: usize) -> Self {
        for _ in 0..times {
            self.ms += every;
            let (x, y) = (self.x + dx, self.y + dy);
            self.moves.push((x, y, self.ms));
            self.x = x.min(EDGE);
            self.y = y.clamp(SCREEN.top, SCREEN.bottom - 1);
        }
        self
    }

    fn rest(mut self, ms: u32) -> Self {
        self.ms += ms;
        self
    }

    /// Where Windows says where the cursor ends up instead, at the edge itself.
    fn clamped(mut self) -> Self {
        for (x, ..) in &mut self.moves {
            *x = (*x).min(EDGE);
        }
        self
    }

    /// Timed by a clock that ticks every 16 ms, as Windows' may.
    fn coarse_clock(mut self) -> Self {
        for (.., ms) in &mut self.moves {
            *ms -= *ms % 16;
        }
        self
    }

    /// How long after it reached the edge the mouse goes over, if it does.
    fn crosses(&self, watch: &mut EdgeWatch, edge: &FacingEdge) -> Option<u32> {
        let reached = self.moves.iter().find(|&&(x, ..)| x >= EDGE).map(|&(.., ms)| ms)?;
        let &(.., over) = self.moves.iter().find(|&&(x, y, ms)| watch.moved(x, y, ms, edge))?;
        Some(over - reached)
    }

    fn crosses_at_once(&self) -> Option<u32> {
        self.crosses(&mut EdgeWatch::new(Side::Right), &at(EdgeZone::default(), 0))
    }
}

#[test]
fn an_instant_sweep_goes_over_at_any_natural_angle() {
    let sweeps = [
        ("straight", Path::from(2300, 500).go(12, 0, 8, 40)),
        ("down at 37 degrees", Path::from(2300, 500).go(12, 9, 8, 40)),
        ("up at 60 degrees", Path::from(2400, 900).go(8, -14, 8, 40)),
        (
            "an arc",
            Path::from(2480, 500)
                .go(16, 0, 8, 1)
                .go(16, 2, 8, 1)
                .go(14, 4, 8, 1)
                .go(12, 6, 8, 1)
                .go(10, 8, 8, 1)
                .go(8, 10, 8, 1)
                .go(6, 10, 8, 20),
        ),
        ("1000 Hz", Path::from(2400, 500).go(1, 0, 1, 300)),
        ("1000 Hz, slanted", Path::from(2400, 500).go(2, 1, 1, 300)),
    ];
    for (name, path) in sweeps {
        assert_eq!(path.crosses_at_once(), Some(8), "{name}");
        assert_eq!(path.clamped().crosses_at_once(), Some(8), "{name}, clamped to the screen");
    }
    // With many moves at the same time, by the clock.
    let coarse = Path::from(2400, 500).go(1, 0, 1, 300).coarse_clock();
    assert_eq!(coarse.crosses_at_once(), Some(16));
    // Slowly, a moment's push.
    let slow = Path::from(2520, 500).go(1, 0, 8, 80);
    assert_eq!(slow.crosses_at_once(), Some(40));
    let slow_and_slanted = Path::from(2520, 500).go(1, 1, 8, 80);
    assert_eq!(slow_and_slanted.clamped().crosses_at_once(), Some(40));
}

#[test]
fn a_brush_against_the_edge_stays_on_the_pc() {
    let brushes = [
        ("1000 Hz, 5 ms", Path::from(2400, 500).go(2, 0, 1, 84).go(-3, 0, 1, 40)),
        ("125 Hz, one move", Path::from(2400, 500).go(16, 3, 8, 10).go(-10, 2, 8, 20)),
        ("stopped there, nudged later", {
            let there = Path::from(2400, 500).go(16, 0, 8, 10);
            there.rest(62).go(0, 1, 8, 1).rest(350).go(0, 1, 8, 1).rest(350).go(1, 0, 8, 1)
        }),
        ("along it at 1000 Hz", Path::from(EDGE, 100).go(0, 1, 1, 900)),
        ("along it, leaning on it", {
            (0..90).fold(Path::from(EDGE, 100), |path, _| path.go(0, 1, 1, 9).go(1, 1, 1, 1))
        }),
        ("along it at 125 Hz", Path::from(EDGE, 100).go(0, 8, 8, 100)),
    ];
    for (name, path) in brushes {
        for dwell in [0, 200] {
            let over = path.crosses(&mut EdgeWatch::new(Side::Right), &at(EdgeZone::default(), dwell));
            assert_eq!(over, None, "{name}, {dwell} ms");
        }
    }
}

#[test]
fn a_slanted_push_counts_towards_a_delay_too() {
    let sweep = Path::from(2300, 300).go(12, 9, 8, 80);
    let over = |dwell| sweep.crosses(&mut EdgeWatch::new(Side::Right), &at(EdgeZone::default(), dwell));
    assert_eq!(over(200), Some(200));
    assert_eq!(over(400), Some(400), "never sooner than the delay");
}

#[test]
fn the_corners_stay_on_the_pc() {
    // Hard against the edge at `y`, for a second.
    let push = |y| Path::from(2400, y).go(12, 0, 8, 140);
    let over = |y, edge: FacingEdge| push(y).crosses(&mut EdgeWatch::new(Side::Right), &edge).is_some();
    let whole = EdgeZone::default();
    for dwell in [0, 200] {
        let edge = at(whole, dwell);
        // The X of a maximized window, and the end of the taskbar.
        for y in [0, 15, 31, 1408, 1425, 1439] {
            assert!(!over(y, edge), "{y}, {dwell} ms");
        }
        for y in [32, 60, 700, 1407] {
            assert!(over(y, edge), "{y}, {dwell} ms");
        }
        // As big to the eye at 200 %.
        assert!(!over(63, FacingEdge { dpi: 192, ..edge }));
        assert!(over(64, FacingEdge { dpi: 192, ..edge }));
    }
    // Up and to the right, into the corner, and on along the top.
    assert_eq!(Path::from(2400, 150).go(8, -7, 8, 100).crosses_at_once(), None);
    // The smallest zone on a small screen still crosses below its corner.
    let small = Bounds { bottom: 300, ..SCREEN };
    let top =
        EdgeZone { position: ZonePosition::Top, height_percent: MIN_ZONE_HEIGHT, ..EdgeZone::default() };
    let edge = FacingEdge { screen: small, free: (0, 300), ..at(top, 0) };
    assert!(!over(5, edge));
    assert!(over(20, edge));
    assert!(!over(60, edge), "below the zone");
}

#[test]
fn a_crossing_is_called_off_once_the_mouse_leaves_the_edge() {
    let edge = at(EdgeZone::default(), 0);
    assert!(!edge.left_by(Side::Right, EDGE + 9, 700), "still pushing");
    assert!(!edge.left_by(Side::Right, EDGE - 20, 700), "a hand isn't that steady");
    assert!(edge.left_by(Side::Right, EDGE - 32, 700));
    assert!(!FacingEdge { dpi: 192, ..edge }.left_by(Side::Right, EDGE - 32, 700));
    assert!(FacingEdge { dpi: 192, ..edge }.left_by(Side::Right, EDGE - 64, 700));
    assert!(edge.left_by(Side::Left, SCREEN.left + 32, 700));
    assert!(!edge.left_by(Side::Left, SCREEN.left - 2, 700));

    // Retreating through NearEdge's filter still cancels at high DPI (150 %, 200 %, 500 %).
    for dpi in [144, 192, 480] {
        let scaled_edge = FacingEdge { dpi, ..edge };
        let mut near = NearEdge::default();
        let mut cancelled = false;
        for dist in (0..=200).step_by(8) {
            let move_seen = Seen { x: EDGE - dist, y: 700, ms: dist as u32, can_push: true };
            for seen in near.pass(dist, move_seen).into_iter().flatten() {
                if scaled_edge.left_by(Side::Right, seen.x, seen.y) {
                    cancelled = true;
                }
            }
        }
        assert!(cancelled, "high-DPI retreat was suppressed by NearEdge at dpi={dpi}");
    }

    // For the X, but the edge came first: it slides up into the corner long
    // before a phone shows its pointer.
    let to_the_x = Path::from(2400, 300).go(10, -8, 8, 60);
    let mut watch = EdgeWatch::new(Side::Right);
    let mut moves = to_the_x.moves.iter();
    let &(.., asked) = moves.find(|&&(x, y, ms)| watch.moved(x, y, ms, &edge)).expect("a sweep");
    let &(.., left) = moves.find(|&&(x, y, _)| edge.left_by(Side::Right, x, y)).expect("in the corner");
    assert!(left - asked < 200, "{} ms", left - asked);
}

#[test]
fn back_from_the_phone_a_sweep_goes_over_again_at_once() {
    let mut watch = EdgeWatch::new(Side::Right);
    watch.disarm();
    let edge = at(EdgeZone::default(), 0);
    // Still pushing as it comes back, then a little into the PC's screen.
    let back = Path::from(EDGE, 700).go(3, 0, 8, 30).go(-2, 0, 8, 10);
    assert_eq!(back.crosses(&mut watch, &edge), None);
    let wobble = Path { moves: Vec::new(), ..back }.go(8, 0, 8, 10);
    assert_eq!(wobble.crosses(&mut watch, &edge), None, "not far enough back");
    let away = Path { moves: Vec::new(), ..wobble }.go(-10, 0, 8, 20).go(12, 2, 8, 30);
    assert_eq!(away.crosses(&mut watch, &edge), Some(8));
    assert_eq!(watch.pushed_ms(), 8);
}

/// [`SCREEN`] turned, so that its right edge is the top one.
const TURNED: Bounds = Bounds { left: SCREEN.top, top: 0, right: SCREEN.bottom, bottom: 4480 };

/// The top edge of [`TURNED`] at 100 %.
fn over(at_edge: AtEdge, dwell_ms: u32) -> FacingEdge {
    FacingEdge {
        screen: TURNED,
        free: (TURNED.left, TURNED.right),
        at_edge,
        ..at(EdgeZone::default(), dwell_ms)
    }
}

impl Path {
    /// The same hand going up instead of to the right.
    fn turned(&self) -> Path {
        let moves = self.moves.iter().map(|&(x, y, ms)| (y, EDGE - x, ms)).collect();
        Path { moves, ..*self }
    }

    /// As [`Path::crosses`], at the top.
    fn crosses_up(&self, watch: &mut EdgeWatch, edge: &FacingEdge) -> Option<u32> {
        let up = self.turned();
        let reached = up.moves.iter().find(|&&(_, y, _)| y <= 0).map(|&(.., ms)| ms)?;
        let &(.., over) = up.moves.iter().find(|&&(x, y, ms)| watch.moved(x, y, ms, edge))?;
        Some(over - reached)
    }

    fn goes_up(&self, at_edge: AtEdge, dwell_ms: u32) -> Option<u32> {
        self.crosses_up(&mut EdgeWatch::new(Side::Top), &over(at_edge, dwell_ms))
    }
}

#[test]
fn over_nothing_the_top_edge_is_like_the_others() {
    let hands = [
        Path::from(2300, 500).go(12, 0, 8, 40),
        Path::from(2300, 500).go(12, 9, 8, 40),
        Path::from(2400, 900).go(8, -14, 8, 40),
        Path::from(2400, 500).go(1, 0, 1, 300),
        Path::from(2520, 500).go(1, 1, 8, 80),
        Path::from(2400, 500).go(2, 0, 1, 84).go(-3, 0, 1, 40),
        Path::from(EDGE, 100).go(0, 1, 1, 900),
        Path::from(2400, 10).go(12, 0, 8, 140),
        Path::from(2400, 1420).go(12, 0, 8, 140),
        Path::from(2300, 300).go(12, 9, 8, 80),
    ];
    for (i, hand) in hands.iter().enumerate() {
        for dwell in [0, 200, 400] {
            let aside = hand.crosses(&mut EdgeWatch::new(Side::Right), &at(EdgeZone::default(), dwell));
            assert_eq!(hand.goes_up(AtEdge::Nothing, dwell), aside, "{i}, {dwell} ms");
        }
    }
}

#[test]
fn reaching_for_a_tab_or_a_title_stays_on_the_pc() {
    let throws = [
        ("thrown up at a tab", Path::from(1800, 700).go(40, 3, 8, 19).go(20, 1, 8, 8).go(4, 0, 8, 8)),
        ("thrown harder", Path::from(1000, 700).go(90, 5, 8, 18).go(60, 3, 8, 10).go(15, 0, 8, 12)),
        ("slanted, on along the tabs", Path::from(2000, 300).go(20, 14, 8, 28).go(9, 9, 8, 60)),
        ("along the tabs, leaning on them", Path::from(EDGE, 300).go(1, 4, 8, 200)),
        (
            "resting there, small nudges",
            (0..12).fold(Path::from(2000, 700).go(40, 0, 8, 15), |hand, _| hand.rest(150).go(3, 1, 8, 4)),
        ),
    ];
    for (name, hand) in throws {
        assert_eq!(hand.goes_up(AtEdge::Window, 200), None, "{name}, Window, 200 ms");
        for dwell in [0, 200] {
            assert_eq!(hand.goes_up(AtEdge::HiddenBar, dwell), None, "{name}, HiddenBar, {dwell} ms");
        }
    }
}

#[test]
fn a_push_that_goes_on_leaves_a_maximized_window() {
    let push = Path::from(2000, 700).go(12, 0, 8, 400);
    let slanted = Path::from(2000, 500).go(12, 3, 8, 400);
    let fast_mouse = Path::from(2300, 700).go(2, 0, 1, 2000);
    for hand in [&push, &slanted, &fast_mouse] {
        let took = hand.goes_up(AtEdge::Window, 200).expect("it goes over");
        assert!((300..=310).contains(&took), "{took} ms");
        // Explicit "Instant" (0 ms) is respected over a window.
        let instant = hand.goes_up(AtEdge::Window, 0).expect("instant goes over");
        assert!(instant < 100, "instant took {instant} ms");
        // A taskbar that hides there keeps its time to come out, even with Instant.
        for dwell in [0, 200] {
            let took = hand.goes_up(AtEdge::HiddenBar, dwell).expect("it goes over");
            assert!((700..=710).contains(&took), "HiddenBar dwell={dwell}: {took} ms");
        }
    }
    // The user's own delay, when it's longer.
    assert_eq!(push.goes_up(AtEdge::Window, 1000), Some(1000));
    // Where Windows only says where the cursor ends up (remote desktop, virtual
    // machines), a push looks like a hand resting on a tab: it stays, however long.
    let clamped = push.clamped();
    assert_eq!(clamped.goes_up(AtEdge::Window, 200), None);
    assert_eq!(clamped.goes_up(AtEdge::HiddenBar, 0), None);
    assert_eq!(Path::from(2000, 700).go(12, 0, 8, 2000).clamped().goes_up(AtEdge::Window, 200), None);
    assert!(Path::from(2000, 700).go(12, 0, 8, 400).clamped().goes_up(AtEdge::Nothing, 0).is_some());
}

#[test]
fn a_windows_buttons_are_a_corner_at_the_top() {
    let up_at = |x, edge: FacingEdge| {
        Path::from(2000, x).go(12, 0, 8, 400).crosses_up(&mut EdgeWatch::new(Side::Top), &edge).is_some()
    };
    let window = over(AtEdge::Window, 0);
    for x in [0, 100, 149, 1290, 1300, 1439] {
        assert!(!up_at(x, window), "{x}");
    }
    for x in [150, 700, 1289] {
        assert!(up_at(x, window), "{x}");
    }
    assert!(up_at(100, over(AtEdge::Nothing, 0)), "no buttons there");
    assert!(!up_at(20, over(AtEdge::Nothing, 0)), "still a corner");
    assert!(!up_at(290, FacingEdge { dpi: 192, ..window }), "as big to the eye at 200 %");
    // The smallest zone, at the right end, still has a way over.
    let end =
        EdgeZone { position: ZonePosition::Bottom, height_percent: MIN_ZONE_HEIGHT, ..EdgeZone::default() };
    assert_eq!(end.span(0, 1440), (1224, 1440));
    let small = FacingEdge { zone: end, ..window };
    assert!(!up_at(1200, small) && !up_at(1300, small));
    assert!(up_at(1250, small));
}

#[test]
fn a_click_at_the_top_is_for_what_is_there() {
    let push = Path::from(EDGE - 2, 700).go(4, 0, 8, 200);
    let edge = over(AtEdge::Nothing, 200);
    // Pressed, or let go after a drag, a title bar's or a file's.
    let mut watch = EdgeWatch::new(Side::Top);
    watch.pressed();
    assert_eq!(push.crosses_up(&mut watch, &edge), None);
    // Away from the edge and back it's a new push.
    let again = Path::from(EDGE - REARM, 700).go(0, 1, 8, 1).go(4, 0, 8, 200);
    assert!(again.crosses_up(&mut watch, &edge).is_some());
    // At the sides a click only ends the push, as before.
    let mut watch = EdgeWatch::new(Side::Right);
    watch.pressed();
    assert!(push.crosses(&mut watch, &at(EdgeZone::default(), 200)).is_some());
}

#[test]
fn a_crossing_at_the_top_is_called_off_like_any_other() {
    let edge = over(AtEdge::Nothing, 0);
    assert!(!edge.left_by(Side::Top, 700, -9));
    assert!(!edge.left_by(Side::Top, 700, 20));
    assert!(edge.left_by(Side::Top, 700, 32));
    assert!(edge.left_by(Side::Top, 5, 0), "into the corner");
    assert!(over(AtEdge::Window, 0).left_by(Side::Top, 1400, 0), "on to the X");
    assert!(FacingEdge { here: false, ..edge }.left_by(Side::Top, 700, 0), "on another screen");
}

#[test]
fn another_screen_is_not_on_the_way_to_the_edge() {
    let elsewhere = FacingEdge { here: false, ..over(AtEdge::Nothing, 0) };
    let push = Path::from(2300, 100).go(12, 0, 8, 100);
    assert_eq!(push.crosses_up(&mut EdgeWatch::new(Side::Top), &elsewhere), None);
    // From there straight to the edge isn't a sweep from far away.
    let mut watch = EdgeWatch::new(Side::Right);
    let edge = at(EdgeZone::default(), 0);
    assert!(!watch.moved(-3000, 700, 1000, &FacingEdge { here: false, ..edge }));
    assert!(!watch.moved(EDGE, 700, 1008, &edge));
    assert!(!watch.moved(EDGE + 2, 700, 1016, &edge));
}

#[test]
fn only_the_free_part_of_an_edge_crosses() {
    // Another screen is against the top 400 px of it.
    let edge = FacingEdge { free: (400, 1440), ..at(EdgeZone::default(), 200) };
    let over = |y| Path::from(2400, y).go(12, 0, 8, 140).crosses(&mut EdgeWatch::new(Side::Right), &edge);
    assert!(over(300).is_none() && over(410).is_none(), "and its corner");
    assert!(over(440).is_some() && over(1400).is_some());
}
