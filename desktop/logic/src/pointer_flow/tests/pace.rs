// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::time::{Duration, Instant};

use nectarlink_core::PointerMove;

use super::super::*;

fn go(dx: i32, buttons: u8, wheel: i8) -> PointerMove {
    PointerMove { dx, dy: 0, buttons, wheel }
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[test]
fn a_mouse_that_reports_every_8_ms_never_waits() {
    let (mut pace, start) = (Pace::default(), Instant::now());
    for i in 0..100 {
        assert_eq!(pace.push(go(1, 0, 0), start + ms(8 * i)), [go(1, 0, 0)]);
        assert_eq!(pace.waits_until(), None);
    }
}

#[test]
fn a_thousand_moves_a_second_go_out_as_250() {
    let (mut pace, start) = (Pace::default(), Instant::now());
    let sent: Vec<_> = (0..1000).flat_map(|i| pace.push(go(3, 0, 0), start + ms(i))).collect();
    assert_eq!(sent.len(), 250);
    // The mouse stopped: the last ones go by themselves, 4 ms after the others.
    assert_eq!(pace.waits_until(), Some(start + ms(1000)));
    assert_eq!(pace.take_due(start + ms(999)), None);
    let last = pace.take_due(start + ms(1000)).unwrap();
    assert_eq!(sent.iter().map(|m| m.dx).sum::<i32>() + last.dx, 3000, "none is lost");
    assert_eq!(pace.waits_until(), None);
}

#[test]
fn a_click_or_the_wheel_goes_at_once_behind_the_moves_before_it() {
    let (mut pace, start) = (Pace::default(), Instant::now());
    pace.push(go(1, 0, 0), start);
    assert!(pace.push(go(5, 0, 0), start + ms(1)).is_empty());
    assert_eq!(pace.push(go(0, 1, 0), start + ms(2)), [go(5, 0, 0), go(0, 1, 0)]);
    // A drag, with the button held, is paced as any move.
    assert!(pace.push(go(2, 1, 0), start + ms(3)).is_empty());
    assert_eq!(pace.push(go(0, 1, -1), start + ms(3)), [go(2, 1, 0), go(0, 1, -1)]);
    assert!(pace.push(go(2, 1, 0), start + ms(4)).is_empty());
    assert_eq!(pace.push(go(0, 0, 0), start + ms(4)), [go(2, 1, 0), go(0, 0, 0)]);
    // A key goes behind them too.
    assert!(pace.push(go(4, 0, 0), start + ms(5)).is_empty());
    assert_eq!(pace.flush(start + ms(5)), Some(go(4, 0, 0)));
}

#[test]
fn a_move_too_long_for_one_goes_as_several() {
    let most = PointerMove::MAX_COUNTS;
    let (mut pace, start) = (Pace::default(), Instant::now());
    assert_eq!(pace.push(go(most * 2 + 7, 0, 0), start), [go(most, 0, 0), go(most, 0, 0), go(7, 0, 0)]);
    assert!(pace.push(go(most, 0, 0), start + ms(1)).is_empty());
    assert_eq!(pace.push(go(9, 0, 0), start + ms(2)), [go(most, 0, 0), go(9, 0, 0)]);
}
