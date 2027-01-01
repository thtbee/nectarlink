// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use nectarlink_core::{PointerAt, PointerEdge, PointerMove, PointerScreen};

use super::*;

#[test]
fn drag_scroll_keeps_short_clicks_as_mouse_clicks() {
    let mut on = OnPhone::new(phone(), PointerEdge::Left, 0.5);
    on.resync(PointerAt { x: 540.0, y: 1200.0 });
    let mut drag = DragScroll::default();
    assert!(!drag.is_active());
    drag.left_down(on.position());
    assert!(drag.is_active());
    // Small jitter below threshold stays pending.
    let step = on.moved(2, -2, 100);
    assert!(drag.moved(step.dx, step.dy, on.position(), &on).is_empty());
    // Releasing emits the tiny move plus a normal left-click.
    let up = drag.left_up(&on);
    assert_eq!(up, vec![DragEvent::SyncMove(1, -1), DragEvent::Click]);
    assert!(!drag.is_active());
}

#[test]
fn drag_scroll_injects_finger_swipe_past_threshold_and_lifts_on_release_or_cancel() {
    use nectarlink_core::{MirrorInput, TouchAction};
    let mut on = OnPhone::new(phone(), PointerEdge::Left, 0.5);
    on.resync(PointerAt { x: 540.0, y: 1200.0 });
    let mut drag = DragScroll::default();
    drag.left_down(on.position());

    // Move up 40 px (20 counts at scale 2.0): crosses threshold and starts swipe.
    let step1 = on.moved(0, -40, 100);
    let ev1 = drag.moved(step1.dx, step1.dy, on.position(), &on);
    assert_eq!(ev1.len(), 2);
    assert!(matches!(
        ev1[0],
        DragEvent::Touch(MirrorInput::Touch { action: TouchAction::Down, pointer: 0, .. })
    ));
    assert!(matches!(
        ev1[1],
        DragEvent::Touch(MirrorInput::Touch { action: TouchAction::Move, pointer: 0, .. })
    ));
    for e in &ev1 {
        if let DragEvent::Touch(t) = e {
            assert!(t.is_valid());
        }
    }

    // Continue dragging up another 100 px.
    let step2 = on.moved(0, -100, 116);
    let ev2 = drag.moved(step2.dx, step2.dy, on.position(), &on);
    assert_eq!(ev2.len(), 1);
    assert!(matches!(
        ev2[0],
        DragEvent::Touch(MirrorInput::Touch { action: TouchAction::Move, pointer: 0, .. })
    ));

    // Release lifts the finger and syncs the cursor by the total counts dragged.
    let up = drag.left_up(&on);
    assert_eq!(up.len(), 2);
    assert!(matches!(
        up[0],
        DragEvent::Touch(MirrorInput::Touch { action: TouchAction::Up, pointer: 0, .. })
    ));
    assert_eq!(up[1], DragEvent::SyncMove(0, -70));
    assert!(!drag.is_active());

    // Leaving mid-drag cancels cleanly with TouchAction::Up so no finger stays stuck.
    drag.left_down(on.position());
    let step3 = on.moved(0, 60, 200);
    let _ = drag.moved(step3.dx, step3.dy, on.position(), &on);
    let cancel = drag.cancel(&on);
    assert!(matches!(cancel, Some(MirrorInput::Touch { action: TouchAction::Up, pointer: 0, .. })));
    assert!(!drag.is_active());
}

#[test]
fn the_mouse_comes_back_at_the_height_it_left_the_phone_at() {
    // A 1080x2400 phone beside a 1920x1080 screen: 10% down the phone's
    // edge is 10% down the screen's, not the middle of the screen.
    let mut on = OnPhone::new(phone(), PointerEdge::Right, 0.5);
    on.resync(PointerAt { x: 1079.0, y: 239.9 });
    assert_eq!(at_fraction(on.along_fraction(), 0, 1080), 108);
    on.resync(PointerAt { x: 1079.0, y: 2399.0 });
    assert_eq!(at_fraction(on.along_fraction(), 0, 1080), 1079);
    // On a second screen below the first.
    on.resync(PointerAt { x: 1079.0, y: 1199.5 });
    assert_eq!(at_fraction(on.along_fraction(), 1080, 2520), 1800);
    // And in, at the height it left the PC.
    let on = OnPhone::new(phone(), PointerEdge::Right, fraction(108, 0, 1080));
    assert!((on.along_fraction() - 0.1).abs() < 0.001);
}

#[test]
fn moves_queued_while_a_send_was_slow_all_reach_the_phone() {
    let most = PointerMove::MAX_COUNTS;
    let mv = |dx: i32, dy: i32| PointerMove { dx, dy, buttons: 1, wheel: 0 };
    let mut into = mv(10, -4);
    assert_eq!(merge_move(&mut into, mv(5, 6)), None);
    assert_eq!(into, mv(15, 2));
    // Past what one move carries: the rest goes next, none dropped.
    let mut into = mv(most - 100, 0);
    let rest = merge_move(&mut into, mv(300, -20)).unwrap();
    assert_eq!(into, mv(most, -20));
    assert_eq!(rest, mv(200, 0));
    let mut into = mv(-most, -most);
    let rest = merge_move(&mut into, mv(-1, -2)).unwrap();
    assert_eq!((into.dx, into.dy, rest.dx, rest.dy), (-most, -most, -1, -2));
    // One move too long by itself is split too.
    let mut into = mv(most + 37, 0);
    let rest = merge_move(&mut into, mv(0, 0)).unwrap();
    assert_eq!((into.dx, rest.dx), (most, 37));
    assert!(into.is_valid() && rest.is_valid());
}

fn phone() -> PointerScreen {
    PointerScreen { width: 1080, height: 2400, scale: 2.0 }
}

#[test]
fn a_phone_pointer_that_doesnt_move_lets_the_mouse_come_back() {
    let mut on = OnPhone::new(phone(), PointerEdge::Left, 0.5);
    let at = |x: f32, y: f32| PointerAt { x, y };
    // Android moved it on its own: followed from there.
    assert_eq!(on.reported(at(300.0, 900.0)), Report::Elsewhere);
    // Barely moved towards the PC since: the same place is no surprise.
    on.moved(-10, 0, 0);
    assert_eq!(on.reported(at(300.0, 900.0)), Report::Elsewhere);
    // Moved well towards the PC since, yet the phone says the same place.
    on.moved(-100, 0, 0);
    assert_eq!(on.reported(at(300.0, 900.0)), Report::Stuck);
    // Somewhere new is followed again, and the edge brings it back.
    assert_eq!(on.reported(at(500.0, 100.0)), Report::Elsewhere);
    assert_eq!(on.reported(at(0.0, 100.0)), Report::AtExit);
}

#[test]
fn one_stray_answer_at_the_edge_just_after_coming_in_keeps_the_mouse() {
    let at = |x: f32, y: f32| PointerAt { x, y };
    // Just in at the left edge, one move thrown back to it (#1225): it stays.
    let mut on = OnPhone::new(phone(), PointerEdge::Left, 0.5);
    on.moved(-4, 0, 0);
    assert_eq!(on.reported(at(0.0, 1200.0)), Report::Elsewhere);
    // Pushed on against the edge, the next answer brings it back.
    on.moved(-4, 0, 0);
    assert_eq!(on.reported(at(0.0, 1200.0)), Report::AtExit);

    // Once the pointer has been away from the edge, the first answer counts.
    let mut on = OnPhone::new(phone(), PointerEdge::Right, 0.5);
    assert_eq!(on.reported(at(500.0, 1200.0)), Report::Elsewhere);
    assert_eq!(on.reported(at(1079.0, 1200.0)), Report::AtExit);
}

#[test]
fn going_towards_the_pc_it_checks_with_the_phone_before_its_count_reaches_the_edge() {
    // The PC reckons the pointer far from the edge, as after drift.
    let mut on = OnPhone::new(phone(), PointerEdge::Left, 0.5);
    on.resync(PointerAt { x: 900.0, y: 1200.0 });
    // 2 pixels a count: 38 counts towards the PC, no check yet.
    assert!(!on.moved(-76, 0, 0).pushing_out);
    // Past 40: asks, though the count says it's nowhere near the edge.
    assert!(on.moved(-6, 0, 0).pushing_out);
    // Away from the PC never asks.
    let mut away = OnPhone::new(phone(), PointerEdge::Left, 0.5);
    assert!(!away.moved(400, 0, 0).pushing_out);
}

#[test]
fn a_phone_that_cant_say_keeps_the_mouse_until_the_count_reaches_the_edge() {
    // Phone on the PC's right: the mouse goes back out at its left edge.
    let mut on = OnPhone::new(phone(), Side::Right.phone_edge(), 0.5);
    // Well into the phone, then 40 counts back towards the PC: it asks.
    on.moved(1000, 0, 0);
    let step = on.moved(-80, 0, 0);
    assert!(step.pushing_out);
    // The phone can't say (Android 13): the count is far from the edge,
    // so the mouse stays on the phone (#892).
    assert_eq!(on.answered(Answer::CantSay), Report::Elsewhere);
    assert!(on.count_only());
    // From now on it isn't asked on the way, however far it goes.
    for _ in 0..9 {
        assert!(!on.moved(-80, 0, 0).pushing_out, "asked again on the way");
    }
    assert!(!on.moved(80, 0, 0).pushing_out);
    // At the edge, pushing on, it asks, and the count brings it back.
    on.moved(-10_000, 0, 0);
    assert!(on.moved(-4, 0, 0).pushing_out, "at the edge it still signals exit");
    assert_eq!(on.answered(Answer::CantSay), Report::AtExit);

    // The next time over it starts out not asking.
    let mut on = OnPhone::new(phone(), Side::Right.phone_edge(), 0.5).with_count_only();
    on.moved(1000, 0, 0);
    assert!(!on.moved(-80, 0, 0).pushing_out, "asked on the way");
    on.moved(-10_000, 0, 0);
    assert!(on.moved(-4, 0, 0).pushing_out && on.count_only());
}

#[test]
fn a_phone_that_doesnt_answer_gives_the_mouse_back() {
    let mut on = OnPhone::new(phone(), PointerEdge::Left, 0.5);
    on.moved(400, 0, 0);
    assert_eq!(on.answered(Answer::Failed), Report::NoAnswer);
    assert!(!on.count_only(), "no answer isn't the phone saying it can't tell");
    // A phone that answers is followed as before.
    let at = PointerAt { x: 300.0, y: 900.0 };
    assert_eq!(on.answered(Answer::At(at)), Report::Elsewhere);
    assert_eq!(on.answered(Answer::At(PointerAt { x: 0.0, y: 900.0 })), Report::AtExit);
}

#[test]
fn the_phones_pointer_moves_the_pcs_pixels_in_whole_counts() {
    let mut on = OnPhone::new(phone(), PointerEdge::Left, 0.5);
    assert_eq!(on.along_fraction(), 0.5);
    // 3 pixels at 2 a count: 1 count now, the half kept.
    assert_eq!(on.moved(3, 0, 0), Step { dx: 1, dy: 0, pushing_out: false });
    assert_eq!(on.moved(1, 0, 0), Step { dx: 1, dy: 0, pushing_out: false });
    assert_eq!(on.moved(0, -5, 0), Step { dx: 0, dy: -2, pushing_out: false });
    // Far down stays on the screen.
    on.moved(0, 100_000, 0);
    assert_eq!(on.along_fraction(), 1.0);
}

#[test]
fn it_comes_back_only_from_the_edge_facing_the_pc() {
    // Phone on the PC's right: the mouse comes in, and goes back out, at its left edge.
    let mut on = OnPhone::new(phone(), Side::Right.phone_edge(), 0.2);
    assert!(!on.moved(40, 0, 0).pushing_out, "into the phone");
    assert!(!on.moved(-20, 0, 0).pushing_out, "not at the edge yet");
    assert!(on.moved(-40, 0, 0).pushing_out, "at the edge, pushing towards the PC");
    assert!(!on.moved(0, 10, 0).pushing_out, "only while it pushes");
    // The far edge is just an edge.
    on.moved(10_000, 0, 0);
    assert!(!on.moved(10, 0, 0).pushing_out);

    // Android says the pointer is elsewhere: believe it.
    assert!(!on.at_exit(PointerAt { x: 300.0, y: 10.0 }));
    on.resync(PointerAt { x: 300.0, y: 1200.0 });
    assert!(!on.moved(-2, 0, 0).pushing_out);
    assert!(on.at_exit(PointerAt { x: 0.0, y: 1200.0 }));

    let mut left = OnPhone::new(phone(), Side::Left.phone_edge(), 0.0);
    assert!(left.moved(10, 0, 0).pushing_out, "comes in at the right edge, which faces the PC");
    assert!(left.at_exit(PointerAt { x: 1079.0, y: 0.0 }));
}

#[test]
fn android_speeds_a_mouse_up_with_how_fast_it_moves() {
    assert_eq!(android_acceleration(0.0), 1.0);
    assert_eq!(android_acceleration(500.0), 1.0);
    assert_eq!(android_acceleration(1750.0), 2.0);
    assert_eq!(android_acceleration(3000.0), 3.0);
    assert_eq!(android_acceleration(20_000.0), 3.0);
    // The phone may see the PC's moves spread out: at half their speed.
    assert_eq!(slowest_acceleration(1000.0), 1.0);
    assert_eq!(slowest_acceleration(6000.0), 3.0);
    // Or bunched together: at three times it.
    assert_eq!(fastest_acceleration(100.0), 1.0);
    assert_eq!(fastest_acceleration(1000.0), 3.0);
    assert_eq!(fastest_acceleration(0.0), 3.0, "it can't tell yet");
}

#[test]
fn the_mouse_speed_is_measured_over_its_last_moves() {
    let mut speed = Speed::default();
    assert_eq!(speed.moved(1000, 8.0), 0.0, "one move tells no speed");
    assert_eq!(speed.moved(1008, 8.0), 1000.0);
    for at in (1016..=1072).step_by(8) {
        speed.moved(at, 8.0);
    }
    assert_eq!(speed.moved(1080, 8.0), 1000.0);
    // After a pause the moves before it don't count.
    assert_eq!(speed.moved(1500, 8.0), 0.0);
    // The hook's clock wraps.
    let mut speed = Speed::default();
    speed.moved(u32::MAX - 3, 4.0);
    assert_eq!(speed.moved(4, 16.0), 2000.0);
}

/// A tablet or phone on Android 13 for the tests: it can't say where its
/// pointer is, and Android speeds the pointer up with how fast the moves
/// reach it.
struct Android13 {
    /// Where it is across the edge facing the PC, and how far that goes.
    x: f32,
    width: f32,
    scale: f32,
    /// Its own measure of how fast the moves come.
    speed: Speed,
    /// The speed the phone sees, as a share of the PC's: the network may
    /// spread the moves out (down to half) or bunch them up.
    seen: f32,
}

impl Android13 {
    fn new(screen: PointerScreen, side: Side, seen: f32) -> Self {
        let width = if side.is_level() { screen.height } else { screen.width } as f32;
        let x = match side.phone_edge() {
            PointerEdge::Left | PointerEdge::Top => 0.0,
            PointerEdge::Right | PointerEdge::Bottom => width - 1.0,
        };
        Android13 { x, width, scale: screen.scale, speed: Speed::default(), seen }
    }

    /// `counts` came for a move the PC's mouse made, `pc_pixels` long at `ms`.
    fn counts(&mut self, counts: i32, pc_pixels: f32, ms: u32) {
        let speed = self.speed.moved(ms, pc_pixels) * self.seen;
        let moved = counts as f32 * self.scale * android_acceleration(speed);
        self.x = (self.x + moved).clamp(0.0, self.width - 1.0);
    }

    /// How far the pointer is from the edge facing the PC.
    fn distance_to_exit(&self, side: Side) -> f32 {
        match side.phone_edge() {
            PointerEdge::Left | PointerEdge::Top => self.x,
            PointerEdge::Right | PointerEdge::Bottom => self.width - 1.0 - self.x,
        }
    }
}

/// The PC's mouse on an [`Android13`], handled as the flow handles it.
struct Hand {
    on: OnPhone,
    phone: Android13,
    side: Side,
    ms: u32,
}

impl Hand {
    fn new(screen: PointerScreen, side: Side, seen: f32) -> Self {
        Hand {
            on: OnPhone::new(screen, side.phone_edge(), 0.5),
            phone: Android13::new(screen, side, seen),
            side,
            ms: 1000,
        }
    }

    /// `steps` moves of `px` of the PC's pixels towards the PC (below 0:
    /// away from it), one every 8 ms. Every check finds the phone can't
    /// say. After how many moves the mouse came back, if it did, which
    /// it may only with the phone's pointer at the edge facing the PC.
    fn towards_pc(&mut self, px: i32, steps: usize) -> Option<usize> {
        let (dx, dy) = match self.side {
            Side::Right => (-px, 0),
            Side::Left => (px, 0),
            Side::Top => (0, px),
            Side::Bottom => (0, -px),
        };
        for i in 1..=steps {
            self.ms = self.ms.wrapping_add(8);
            let step = self.on.moved(dx, dy, self.ms);
            self.phone.counts(step.dx + step.dy, px.unsigned_abs() as f32, self.ms);
            let off = self.phone.distance_to_exit(self.side);
            assert!(self.on.reach + 0.5 >= off, "the pointer is {off} px out, past {}", self.on.reach);
            if step.pushing_out && self.on.answered(Answer::CantSay) == Report::AtExit {
                assert!(off < 1.0, "came back with the pointer {off} px from the edge");
                return Some(i);
            }
        }
        None
    }
}

#[test]
fn a_quick_way_onto_the_tablet_and_a_slow_way_back_keeps_the_mouse_there() {
    // #892: a Galaxy Tab S9 Ultra on Android 13, in landscape, on the PC's right.
    let screen = PointerScreen { width: 2960, height: 1848, scale: 1.0 };
    let mut hand = Hand::new(screen, Side::Right, 1.0);
    // A quick sweep 800 pixels in: Android takes the pointer near 3 times as far.
    assert_eq!(hand.towards_pc(-40, 20), None);
    assert!(hand.phone.distance_to_exit(Side::Right) > 2000.0);
    // Slowly back the 800 pixels: the count is at the edge, the pointer far from it.
    assert_eq!(hand.towards_pc(2, 400), None);
    assert_eq!(hand.on.x, 0.0, "the count says the edge");
    let off = hand.phone.distance_to_exit(Side::Right);
    assert!(off > 1000.0, "the pointer is {off} px from it");
    // On towards the PC, the mouse stays until the pointer is at the edge,
    // and comes back soon after.
    let moves = hand.towards_pc(2, 2000).expect("comes back at the edge");
    assert!(moves as f32 * 2.0 < off + 300.0, "{moves} moves of 2 px for {off} px");
}

#[test]
fn after_a_slow_way_in_the_mouse_comes_back_soon_after_the_edge() {
    // #1411: a Galaxy A03. 300 pixels in at 375 a second, and back.
    let screen = PointerScreen { width: 720, height: 1600, scale: 1.0 };
    let mut hand = Hand::new(screen, Side::Right, 1.0);
    assert_eq!(hand.towards_pc(-3, 100), None);
    assert_eq!(hand.on.at_exit_ms(hand.ms), None);
    let moves = hand.towards_pc(3, 400).expect("comes back at the edge");
    // The pointer is there after 100. Counted as fast as Android goes, it took 240.
    assert!((100..=160).contains(&moves), "{moves} moves");
    let pushed_on = hand.on.at_exit_ms(hand.ms).expect("it pushed on at the edge");
    assert!(pushed_on < 500, "{pushed_on} ms");
}

#[test]
fn on_android_13_the_mouse_comes_back_only_once_the_pointer_is_at_the_edge() {
    // Tablets and phones in landscape and portrait, the #892 tablet first.
    let screens = [(2960, 1848), (1848, 2960), (2560, 1600), (1600, 2560), (1080, 2400), (2400, 1080)];
    // Android's pointer speed -4, 0, 3 and 7: 2^(speed / 4) pixels a count.
    let scales = [0.5, 1.0, 2f32.powf(0.75), 2f32.powf(1.75)];
    // Windows at 100, 150 and 200 %: the same hand moves more of the PC's pixels.
    let pc_scales = [1.0f32, 1.5, 2.0];
    for (width, height) in screens {
        for scale in scales {
            for pc in pc_scales {
                for side in [Side::Left, Side::Right, Side::Top] {
                    for seen in [0.5, 1.0, 3.0] {
                        let screen = PointerScreen { width, height, scale };
                        let mut hand = Hand::new(screen, side, seen);
                        let px = |hand_px: f32| (hand_px * pc).round() as i32;
                        let push = px(40.0);
                        let push_moves = (width as f32 / (push as f32 - 4.0)).ceil() as usize + 3;
                        // In quickly, about slowly, back slowly, then a quick
                        // push against the edge facing the PC.
                        let back = hand.towards_pc(-px(40.0), 25).is_some()
                            || hand.towards_pc(px(2.0), 300).is_some()
                            || hand.towards_pc(-px(3.0), 40).is_some()
                            || hand.towards_pc(px(1.0), 200).is_some()
                            || hand.towards_pc(-px(20.0), 10).is_some()
                            || hand.towards_pc(push, push_moves).is_some();
                        assert!(
                            back,
                            "never came back: {width}x{height} at {scale}, PC {pc}, {side:?}, seen {seen}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_page_is_most_of_the_screen_at_the_pointer() {
    use nectarlink_core::MirrorInput;
    let page = |width, height, down| {
        let screen = PointerScreen { width, height, scale: 1.0 };
        OnPhone::new(screen, PointerEdge::Left, 0.5).page(down, true)
    };
    let notches = |width, height, down| match page(width, height, down) {
        MirrorInput::Scroll { dy, .. } => dy,
        other => panic!("not a scroll: {other:?}"),
    };
    let MirrorInput::Scroll { x, y, dx, dy, page: true } = page(1080, 2400, true) else { panic!("a page") };
    assert_eq!((dx, dy), (0.0, 10.0), "down is positive");
    assert!((0.05..=0.95).contains(&x) && (y - 0.5).abs() < 0.01, "{x} {y}");
    assert_eq!(notches(1080, 2400, false), -10.0);
    // While a button is held it's the wheel, on every phone.
    let screen = PointerScreen { width: 1080, height: 2400, scale: 1.0 };
    let held = OnPhone::new(screen, PointerEdge::Left, 0.5).page(true, false);
    assert!(matches!(held, MirrorInput::Scroll { dy: 10.0, page: false, .. }));
    // The same phone at another resolution or turned, a tablet, and nonsense.
    assert_eq!(notches(720, 1600, true), 10.0);
    assert_eq!(notches(2400, 1080, true), 5.0);
    assert_eq!(notches(2560, 1600, true), 8.0);
    for (width, height) in [(0, 0), (1, 100_000), (100_000, 1)] {
        assert!((1.0..=20.0).contains(&notches(width, height, true)), "{width}x{height}");
        assert!(page(width, height, true).is_valid(), "{width}x{height}");
    }
}

/// A phone above the PC (#1450): in at its bottom edge, and back over it.
#[test]
fn a_phone_above_the_pc_is_left_at_its_bottom_edge() {
    let mut on = OnPhone::new(phone(), PointerEdge::Bottom, 0.25);
    let (x, y) = on.position();
    assert!((x - 269.75).abs() < 0.01 && y == 2399.0, "{x} {y}");
    assert!((on.along_fraction() - 0.25).abs() < 0.001);
    // Up and across, neither of which is the way back.
    assert!(!on.moved(0, -400, 10).pushing_out);
    assert!(!on.moved(200, 0, 100).pushing_out);
    assert_eq!(on.reported(PointerAt { x: 470.0, y: 1999.0 }), Report::Elsewhere);
    assert!(!on.at_exit(PointerAt { x: 0.0, y: 1200.0 }), "its left edge");
    assert!(!on.at_exit(PointerAt { x: 540.0, y: 0.0 }), "its top edge");
    // Down again: asked on the way, and back at the edge.
    let mut step = on.moved(0, 0, 200);
    for i in 0..60 {
        step = on.moved(0, 10, 200 + i * 8);
    }
    assert!(step.pushing_out);
    assert_eq!(on.reported(PointerAt { x: 540.0, y: 2399.0 }), Report::AtExit);
    assert_eq!(at_fraction(on.along_fraction(), 0, 1920), 960, "as far along the PC's edge");
    // A device below the PC, for whoever has its mouse there.
    let on = OnPhone::new(phone(), PointerEdge::Top, 1.0);
    assert_eq!(on.position(), (1079.0, 0.0));
    assert!(on.at_exit(PointerAt { x: 3.0, y: 1.0 }));
}

/// Android 13 and older can't say where the pointer is: the count brings it
/// back from the bottom edge too, and not before (#892).
#[test]
fn a_phone_above_that_cant_say_is_left_by_the_count() {
    let mut on = OnPhone::new(phone(), PointerEdge::Bottom, 0.5).with_count_only();
    let mut ms = 0;
    let mut go = |on: &mut OnPhone, dy: i32, times: usize| {
        (0..times)
            .filter(|_| {
                ms += 8;
                on.moved(0, dy, ms).pushing_out
            })
            .count()
    };
    assert_eq!(go(&mut on, -2, 100), 0);
    assert_eq!(go(&mut on, 2, 50), 0, "halfway back");
    assert!(on.reach > 0.0);
    assert!(go(&mut on, 2, 2000) > 0);
}
