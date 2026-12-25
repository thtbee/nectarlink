// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::time::{Duration, Instant};

use super::*;

const TICK: Duration = Duration::from_millis(10);

/// Presses and lets go of the keys at `keys` (ms, down page, pressed), over
/// `ms`, as the flow does: each page that goes, and when.
fn pages(paging: &mut Paging, start: Instant, ms: u64, keys: &[(u64, bool, bool)]) -> Vec<(u64, bool)> {
    let mut went = Vec::new();
    let mut at = Duration::ZERO;
    while at < Duration::from_millis(ms) {
        let (now, at_ms) = (start + at, at.as_millis() as u64);
        if paging.due().is_some_and(|due| now >= due)
            && let Some(down) = paging.go_on(now)
        {
            went.push((at_ms, down));
        }
        for &(_, down, pressed) in keys.iter().filter(|key| key.0 == at_ms) {
            if !pressed {
                paging.released(down);
            } else if paging.pressed(down, now) {
                went.push((at_ms, down));
            }
        }
        at += TICK;
    }
    went
}

fn tap(at: u64, down: bool) -> [(u64, bool, bool); 2] {
    [(at, down, true), (at + 50, down, false)]
}

#[test]
fn a_press_is_one_page_at_once() {
    let mut paging = Paging::default();
    let start = Instant::now();
    assert_eq!(pages(&mut paging, start, 3000, &tap(0, true)), [(0, true)]);
    assert_eq!(paging.due(), None, "nothing is left to wait for");
    // Held a moment too long, before it repeats: still one.
    let long = [(0, false, true), (400, false, false)];
    assert_eq!(pages(&mut paging, start + Duration::from_secs(3), 3000, &long), [(0, false)]);
}

#[test]
fn presses_in_a_row_each_count() {
    let keys = [tap(0, true), tap(100, true), tap(200, true), tap(2500, true)].concat();
    let went = pages(&mut Paging::default(), Instant::now(), 5000, &keys);
    assert_eq!(went, [(0, true), (600, true), (1200, true), (2500, true)]);
    // One the other way takes back one that hasn't gone.
    let keys = [tap(0, true), tap(100, true), tap(200, true), tap(300, false)].concat();
    let went = pages(&mut Paging::default(), Instant::now(), 5000, &keys);
    assert_eq!(went, [(0, true), (600, true)]);
    let keys = [tap(0, true), tap(100, false)].concat();
    let went = pages(&mut Paging::default(), Instant::now(), 5000, &keys);
    assert_eq!(went, [(0, true), (600, false)]);
}

#[test]
fn a_held_key_goes_on_evenly_until_its_let_go() {
    // Windows' own pace: half a second, then about 30 a second.
    let mut keys = vec![(0, true, true)];
    keys.extend((500..2000).step_by(30).map(|at| (at, true, true)));
    keys.push((2000, true, false));
    let went = pages(&mut Paging::default(), Instant::now(), 5000, &keys);
    assert_eq!(went, [(0, true), (600, true), (1200, true), (1800, true)]);
}

#[test]
fn a_release_nobody_saw_doesnt_go_on_forever_or_keep_the_next_press() {
    let mut paging = Paging::default();
    let start = Instant::now();
    let keys: Vec<_> = (0..1500).step_by(30).map(|at| (at, true, true)).collect();
    let went = pages(&mut paging, start, 10_000, &keys);
    assert_eq!(went.last(), Some(&(1800, true)), "{went:?}");
    let later = start + Duration::from_secs(10);
    assert_eq!(pages(&mut paging, later, 1000, &tap(0, true)), [(0, true)]);
}

#[test]
fn something_else_on_the_phone_ends_the_pages_and_the_next_press_goes() {
    let mut paging = Paging::default();
    let start = Instant::now();
    assert!(paging.pressed(true, start));
    for _ in 0..5 {
        paging.released(true);
        assert!(!paging.pressed(true, start));
    }
    paging.stop();
    assert_eq!(paging.go_on(start + PAGE_EVERY), None);
    assert!(paging.pressed(false, start + PAGE_EVERY));
}

#[test]
fn a_flood_of_presses_ends() {
    let mut paging = Paging::default();
    let start = Instant::now();
    for _ in 0..1000 {
        paging.pressed(false, start);
        paging.released(false);
    }
    let went = (1..1000).filter_map(|n| paging.go_on(start + PAGE_EVERY * n)).count();
    assert_eq!(went, 20);
}
