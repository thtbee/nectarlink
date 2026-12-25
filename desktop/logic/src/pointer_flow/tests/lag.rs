// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
use std::time::{Duration, Instant};

use super::super::*;

#[test]
fn a_late_spell_makes_one_line_with_its_worst() {
    let mut log = LagLog::default();
    let t0 = Instant::now();
    assert_eq!(log.note(5, t0), None);
    for ms in [LATE_MS, 900, 400] {
        assert_eq!(log.note(ms, t0), None);
    }
    assert_eq!(log.note(LATE_MS - 1, t0), Some(Late { worst_ms: 900, times: 3 }));
    assert_eq!(log.note(5, t0), None);
}

#[test]
fn late_again_soon_after_waits_for_the_next_line() {
    let mut log = LagLog::default();
    let t0 = Instant::now();
    log.note(200, t0);
    assert!(log.note(5, t0).is_some());
    log.note(300, t0 + Duration::from_secs(1));
    assert_eq!(log.note(5, t0 + Duration::from_secs(2)), None);
    log.note(250, t0 + Duration::from_secs(9));
    assert_eq!(log.note(5, t0 + Duration::from_secs(10)), Some(Late { worst_ms: 300, times: 2 }));
}

#[test]
fn what_is_left_is_said_as_the_mouse_goes_back() {
    let mut log = LagLog::default();
    assert_eq!(log.finish(), None);
    log.note(700, Instant::now());
    assert_eq!(log.finish(), Some(Late { worst_ms: 700, times: 1 }));
    assert_eq!(log.finish(), None);
}
