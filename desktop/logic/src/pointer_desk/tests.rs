// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use crate::pointer_flow::{OnPhone, Report};

fn desk(screens: &[(i32, i32, i32, i32, f32)]) -> Desk {
    Desk::new(screens.iter().map(|&(x, y, w, h, scale)| Screen::new(x, y, w, h, scale)).collect()).unwrap()
}

fn at(x: f64, y: f64) -> Point {
    Point { x, y }
}

#[test]
fn one_screen_is_as_it_always_was() {
    let desk = desk(&[(0, 0, 1920, 1080, 1.5)]);
    assert_eq!(desk.told(), PointerScreen { width: 1920, height: 1080, scale: 1.0 });
    assert_eq!(desk.entry(PointerEdge::Left, 0.5), at(0.0, 539.5));
    assert_eq!(desk.entry(PointerEdge::Right, 1.0), at(1919.0, 1079.0));
    // A count is a pixel, whatever the main screen's scaling.
    assert_eq!(desk.moved(at(100.0, 100.0), 40, -30), at(140.0, 70.0));
    assert_eq!(desk.moved(at(100.0, 100.0), 4000, -4000), at(1919.0, 0.0));
    let told = desk.told();
    assert_eq!(desk.report(at(140.0, 70.0), PointerEdge::Left, told, None), PointerAt { x: 140.0, y: 70.0 });
    assert_eq!(desk.report(at(0.0, 70.0), PointerEdge::Left, told, None).x, 0.0);
    assert_eq!(desk.report(at(1919.0, 70.0), PointerEdge::Right, told, None).x, 1919.0);
}

#[test]
fn there_is_no_desk_without_a_screen() {
    assert_eq!(Desk::new(Vec::new()), None);
    assert_eq!(Desk::new(vec![Screen::new(0, 0, 0, 1080, 1.0)]), None);
    assert_eq!(Desk::new(vec![Screen::new(0, 0, 1920, 1080, f32::NAN)]), None);
}

#[test]
fn two_side_by_side_are_one_desk() {
    // The second one is on the left, at negative coordinates.
    let desk = desk(&[(0, 0, 1920, 1080, 1.0), (-1920, 0, 1920, 1080, 1.0)]);
    assert_eq!(desk.told(), PointerScreen { width: 3840, height: 1080, scale: 1.0 });
    let mut p = desk.entry(PointerEdge::Left, 0.0);
    assert_eq!(p, at(-1920.0, 0.0));
    assert!(desk.at_exit(p, PointerEdge::Left));
    p = desk.moved(p, 2000, 10);
    assert_eq!(desk.pixel(p), (80, 10));
    // Back over the edge between them, which isn't the way back to the other PC.
    p = desk.moved(p, -81, 0);
    assert_eq!(desk.pixel(p), (-1, 10));
    for x in [-1.0, 0.0, 1.0] {
        assert!(!desk.at_exit(at(x, 10.0), PointerEdge::Left), "{x}");
        assert!(!desk.at_exit(at(x, 10.0), PointerEdge::Right), "{x}");
    }
    assert_eq!(desk.pixel(desk.moved(p, -4000, 0)), (-1920, 10));
    // From the other side it comes in on the main screen.
    assert_eq!(desk.entry(PointerEdge::Right, 0.0), at(1919.0, 0.0));
    assert!(desk.at_exit(at(1919.0, 0.0), PointerEdge::Right));
}

#[test]
fn one_above_the_other() {
    // The one above is wider, and stands out on both sides.
    let desk = desk(&[(0, 0, 1920, 1080, 1.0), (-320, -1440, 2560, 1440, 1.0)]);
    assert_eq!(desk.told(), PointerScreen { width: 2560, height: 2520, scale: 1.0 });
    // It comes in on whichever is there at that height.
    assert_eq!(desk.entry(PointerEdge::Left, 0.0), at(-320.0, -1440.0));
    assert_eq!(desk.entry(PointerEdge::Left, 1.0), at(0.0, 1079.0));
    assert_eq!(desk.entry(PointerEdge::Right, 1.0), at(1919.0, 1079.0));
    // And goes back from there.
    assert!(desk.at_exit(at(0.0, 1000.0), PointerEdge::Left));
    assert!(desk.at_exit(at(-320.0, -5.0), PointerEdge::Left));
    assert!(!desk.at_exit(at(0.0, -5.0), PointerEdge::Left), "the middle of the one above");
    // Up from the main screen, and down again where the main screen is.
    assert_eq!(desk.pixel(desk.moved(at(500.0, 100.0), 0, -200)), (500, -100));
    assert_eq!(desk.pixel(desk.moved(at(500.0, -100.0), 0, 200)), (500, 100));
    // Left of the main screen there's nothing below: along the edge instead.
    assert_eq!(desk.pixel(desk.moved(at(-300.0, -100.0), 50, 200)), (-250, -1));
}

#[test]
fn different_heights_and_scaling() {
    // A laptop at 200% and a 100% monitor beside it, lower at the top.
    let desk = desk(&[(0, 0, 2880, 1800, 2.0), (2880, 400, 1920, 1080, 1.0)]);
    // A count is a pixel of the main screen, and half of one on the other: as far to the eye.
    assert_eq!(desk.moved(at(1000.0, 1000.0), 100, 0), at(1100.0, 1000.0));
    assert_eq!(desk.moved(at(3000.0, 1000.0), 100, 40), at(3050.0, 1020.0));
    // One move over both: 80 counts to the edge, and the other 100 count half.
    let p = desk.moved(at(2800.0, 1000.0), 180, 0);
    assert!((p.x - 2930.0).abs() < 0.01 && p.y == 1000.0, "{p:?}");
    let back = desk.moved(p, -180, 0);
    assert!((back.x - 2800.0).abs() < 0.01, "{back:?}");
    // Above the monitor the laptop's edge is a wall, and it slides along it...
    let p = desk.moved(at(2800.0, 100.0), 200, 50);
    assert_eq!(desk.pixel(p), (2879, 150));
    // ...until the monitor is there.
    let p = desk.moved(p, 0, 400);
    assert_eq!(desk.pixel(desk.moved(p, 200, 0)), (2980, 550));
    // From the right it comes in on the monitor, or on the laptop above it.
    assert_eq!(desk.entry(PointerEdge::Right, 0.5).x, 4799.0);
    assert_eq!(desk.entry(PointerEdge::Right, 0.0), at(2879.0, 0.0));
    assert!(desk.at_exit(at(2879.0, 100.0), PointerEdge::Right));
    assert!(!desk.at_exit(at(2879.0, 1000.0), PointerEdge::Right));
}

#[test]
fn a_gap_is_never_entered() {
    // Two above a wide one, with a gap between them.
    let desk = desk(&[(0, 0, 3840, 1080, 1.0), (0, -1080, 1500, 1080, 1.0), (2340, -1080, 1500, 1080, 1.0)]);
    let mut p = at(2400.0, -500.0);
    p = desk.moved(p, -4000, 0);
    assert_eq!(desk.pixel(p), (2340, -500), "it stops at the gap, however fast");
    assert!(!desk.at_exit(p, PointerEdge::Left), "there's a screen past the gap");
    // Down and left it goes along the edge and on below.
    p = desk.moved(p, -600, 700);
    assert_eq!(desk.pixel(p), (2340, 200));
    assert!(desk.screen_at(p).is_some());
    // Coming in where no screen is that far out still lands on one.
    for down in 0..=100 {
        for edge in [PointerEdge::Left, PointerEdge::Right] {
            let p = desk.entry(edge, down as f32 / 100.0);
            assert!(desk.screen_at(p).is_some() && desk.at_exit(p, edge), "{edge:?} {down}: {p:?}");
        }
    }
}

#[test]
fn a_gap_across_the_whole_desk_comes_in_on_the_nearest_screen() {
    // X11 lets screens stand apart.
    let desk = desk(&[(0, 0, 1000, 1000, 1.0), (0, 1500, 1000, 1000, 1.0)]);
    assert_eq!(desk.entry(PointerEdge::Left, 0.42).y, 999.0);
    assert_eq!(desk.entry(PointerEdge::Left, 0.58).y, 1500.0);
}

#[test]
fn three_in_an_l() {
    // The main one, one to its right, and one above the main one.
    let desk = desk(&[(0, 0, 1920, 1080, 1.0), (1920, 0, 1920, 1080, 1.0), (0, -1080, 1920, 1080, 1.0)]);
    assert_eq!(desk.told(), PointerScreen { width: 3840, height: 2160, scale: 1.0 });
    // From the right, it's the one above at the top and the right one below.
    assert_eq!(desk.entry(PointerEdge::Right, 0.1).x, 1919.0);
    assert_eq!(desk.entry(PointerEdge::Right, 0.9).x, 3839.0);
    // The inner corner: neither through it, nor stuck in it.
    let p = desk.moved(at(1900.0, -20.0), 100, 0);
    assert_eq!(desk.pixel(p), (1919, -20));
    let p = desk.moved(p, 100, 100);
    assert!(desk.screen_at(p).is_some());
    let p = desk.moved(p, 100, 0);
    assert!(p.x > 1920.0 && p.y > 0.0, "{p:?}");
    // The right one's top edge is a wall.
    assert_eq!(desk.pixel(desk.moved(at(2500.0, 50.0), 0, -200)), (2500, 0));
}

#[test]
fn the_cursor_is_put_on_the_screen_the_pointer_is_on() {
    let desk = desk(&[(0, 0, 1920, 1080, 1.0), (1920, 0, 1920, 1080, 1.0)]);
    // Not rounded over to the next screen, or off the last one.
    assert_eq!(desk.pixel(at(1919.8, 1079.9)), (1919, 1079));
    assert_eq!(desk.pixel(at(3839.9, 0.2)), (3839, 0));
    assert_eq!(desk.pixel(at(1920.0, 5.5)), (1920, 6));
}

#[test]
fn it_never_leaves_the_screens() {
    let desk = desk(&[
        (0, 0, 2560, 1600, 1.75),
        (-1080, -400, 1080, 1920, 1.0),
        (2560, 300, 3840, 2160, 2.25),
        (300, -1080, 1920, 1080, 1.0),
    ]);
    let mut p = desk.entry(PointerEdge::Left, 0.3);
    let mut seed = 7u32;
    for _ in 0..20_000 {
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as i32 % 801 - 400
        };
        let (dx, dy) = (next(), next());
        p = desk.moved(p, dx, dy);
        assert!(desk.screen_at(p).is_some(), "{p:?} after {dx} {dy}");
    }
}

#[test]
fn a_screen_that_went_away_leaves_the_mouse_on_the_nearest() {
    let before = desk(&[(0, 0, 1920, 1080, 1.0), (1920, 0, 1920, 1080, 1.0)]);
    let told = before.told();
    let after = desk(&[(0, 0, 1920, 1080, 1.0)]);
    let p = after.nearest(at(3000.0, 500.0));
    assert_eq!(p, at(1919.0, 500.0));
    // The other PC still goes by the desk it was told of.
    assert_eq!(after.report(p, PointerEdge::Right, told, None).x, 3839.0);
    assert_eq!(after.report(at(0.0, 0.0), PointerEdge::Left, told, None).x, 0.0);
    let half = after.report(at(959.5, 539.5), PointerEdge::Left, told, None);
    assert!((half.x - 1919.5).abs() < 0.01 && (half.y - 539.5).abs() < 0.01, "{half:?}");
}

#[test]
fn a_desk_too_large_for_the_protocol_still_works() {
    let desk = desk(&[(0, 0, 7680, 4320, 1.0), (7680, 0, 7680, 4320, 1.0), (15_360, 0, 7680, 4320, 1.0)]);
    let told = desk.told();
    assert!(told.is_valid());
    assert_eq!(told.width, 16_384);
    for edge in [PointerEdge::Left, PointerEdge::Right] {
        let p = desk.entry(edge, 0.5);
        assert!(desk.report(p, edge, told, None).is_valid());
        assert!(OnPhone::new(told, edge, 0.5).at_exit(desk.report(p, edge, told, None)));
        assert!(!OnPhone::new(told, edge, 0.5).at_exit(desk.report(at(7680.0, 9.0), edge, told, None)));
    }
}

/// A PC on any version so far, with its mouse on this desk.
struct OtherPc<'a> {
    desk: &'a Desk,
    edge: PointerEdge,
    told: PointerScreen,
    track: OnPhone,
    at: Point,
    last: Option<PointerAt>,
    ms: u32,
}

impl<'a> OtherPc<'a> {
    fn new(desk: &'a Desk, edge: PointerEdge, down: f32) -> Self {
        let told = desk.told();
        let track = OnPhone::new(told, edge, down);
        OtherPc { desk, edge, told, track, at: desk.entry(edge, down), last: None, ms: 0 }
    }

    /// Moves in steps; whether the mouse went back, and why.
    fn moved(&mut self, dx: i32, dy: i32, steps: u32) -> Option<Report> {
        for _ in 0..steps {
            self.ms += 8;
            let step = self.track.moved(dx, dy, self.ms);
            self.at = self.desk.moved(self.at, step.dx, step.dy);
            if step.pushing_out {
                let at = self.desk.report(self.at, self.edge, self.told, self.last);
                assert!(at.is_valid());
                self.last = Some(at);
                let report = self.track.reported(at);
                if report != Report::Elsewhere {
                    return Some(report);
                }
            }
        }
        None
    }
}

#[test]
fn an_older_pc_reaches_every_screen_and_comes_back_only_at_the_outer_edge() {
    let desk = desk(&[(0, 0, 1920, 1080, 1.0), (1920, 0, 2560, 1440, 1.0)]);
    let mut pc = OtherPc::new(&desk, PointerEdge::Left, 0.2);
    assert_eq!(pc.moved(25, 0, 100), None);
    assert_eq!(desk.pixel(pc.at), (2500, 288));
    assert_eq!(pc.moved(-10, 0, 100), None, "over the edge between the screens");
    assert_eq!(desk.pixel(pc.at), (1500, 288));
    assert_eq!(pc.moved(-10, 0, 200), Some(Report::AtExit));
    assert!(pc.at.x <= 1.0);
}

#[test]
fn an_older_pc_doesnt_take_a_wall_between_screens_for_a_stuck_pointer() {
    let desk = desk(&[(0, 0, 3840, 1080, 1.0), (0, -1080, 1500, 1080, 1.0), (2340, -1080, 1500, 1080, 1.0)]);
    for (edge, out, wall) in [(PointerEdge::Left, -12, 2340), (PointerEdge::Right, 12, 1499)] {
        let mut pc = OtherPc::new(&desk, edge, 0.9);
        pc.at = at(if out < 0 { 3000.0 } else { 800.0 }, -500.0);
        assert_eq!(pc.moved(out, 0, 400), None, "{edge:?}: pushed on at the gap");
        assert_eq!(desk.pixel(pc.at), (wall, -500));
        // Down onto the wide one, and out.
        assert_eq!(pc.moved(0, 20, 50), None);
        assert_eq!(pc.moved(out, 0, 400), Some(Report::AtExit));
    }
}

#[test]
fn an_older_pc_comes_back_as_far_down_as_the_pointer() {
    let desk = desk(&[(0, 0, 1920, 1080, 1.0), (0, 1080, 1920, 1080, 1.0)]);
    let mut pc = OtherPc::new(&desk, PointerEdge::Left, 0.1);
    assert_eq!(pc.moved(5, 0, 20), None);
    assert_eq!(pc.moved(0, 20, 70), None);
    assert!(pc.at.y > 1080.0, "on the lower screen");
    assert_eq!(pc.moved(-10, 0, 40), Some(Report::AtExit));
    let down = (pc.at.y / 2159.0) as f32;
    assert!((pc.track.along_fraction() - down).abs() < 0.001);
}

/// The same screens, turned: rows for columns.
fn turned(screens: &[(i32, i32, i32, i32, f32)]) -> Desk {
    desk(&screens.iter().map(|&(x, y, w, h, scale)| (y, x, h, w, scale)).collect::<Vec<_>>())
}

/// This PC is above or below the other one (#1450): all as beside it, turned.
#[test]
fn from_above_or_below_it_is_the_same_turned() {
    let screens = [(0, 0, 1920, 1080, 1.0), (1920, 0, 2560, 1440, 1.0), (-320, -1440, 2560, 1440, 1.0)];
    let (upright, level) = (desk(&screens), turned(&screens));
    let told = (upright.told(), level.told());
    assert_eq!((told.0.width, told.0.height), (told.1.height, told.1.width));
    for (beside, above) in [(PointerEdge::Left, PointerEdge::Top), (PointerEdge::Right, PointerEdge::Bottom)]
    {
        for part in 0..=20 {
            let part = part as f32 / 20.0;
            let (p, q) = (upright.entry(beside, part), level.entry(above, part));
            assert_eq!((p.x, p.y), (q.y, q.x), "{above:?} {part}");
            assert!(level.at_exit(q, above));
        }
        for (x, y) in [(-319.0, -20.0), (0.0, 500.0), (900.0, 900.0), (2239.0, -700.0), (4479.0, 1000.0)] {
            let (p, q) = (at(x, y), at(y, x));
            assert_eq!(upright.at_exit(p, beside), level.at_exit(q, above), "{above:?} {q:?}");
            let last = Some(upright.report(p, beside, told.0, None));
            let last_level = Some(level.report(q, above, told.1, None));
            for (last, last_level) in [(None, None), (last, last_level)] {
                let a = upright.report(p, beside, told.0, last);
                let b = level.report(q, above, told.1, last_level);
                assert_eq!((a.x, a.y), (b.y, b.x), "{above:?} {q:?}");
            }
        }
    }
}

#[test]
fn a_mouse_from_below_reaches_every_screen_and_goes_back_at_the_bottom() {
    let desk = desk(&[(0, 0, 1920, 1080, 1.0), (0, -1080, 1920, 1080, 1.0)]);
    let mut pc = OtherPc::new(&desk, PointerEdge::Bottom, 0.5);
    assert_eq!(desk.pixel(pc.at), (960, 1079));
    assert_eq!(pc.moved(0, -20, 80), None);
    assert_eq!(desk.pixel(pc.at), (960, -521), "on the upper screen");
    assert_eq!(pc.moved(0, 10, 60), None, "over the edge between them");
    assert_eq!(pc.moved(0, 10, 200), Some(Report::AtExit));
    assert!(pc.at.y >= 1078.0);
    assert!((pc.track.along_fraction() - 0.5).abs() < 0.001);
}
