// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

const VDD: &str = r"\\?\DISPLAY#MTT1337#1&28a6823a&2&UID256#{e6f07b5f}";
const OTHER: &str = r"\\?\DISPLAY#MTT1337#1&28a6823a&2&UID257#{e6f07b5f}";
const LOOK: Duration = Duration::from_secs(1);

fn area(left: i32, top: i32, width: u32, height: u32) -> Area {
    Area { left, top, width, height }
}

fn setup() -> Setup {
    Setup { area: area(-1920, 0, 1920, 1080), rotation: 1, refresh: (60, 1) }
}

/// How many looks it takes until they have to go.
fn looks(extras: &mut Extras) -> Option<u64> {
    (1..1000).find(|_| extras.look(LOOK, true))
}

#[test]
fn a_monitor_goes_a_while_after_the_last_look_at_it() {
    let mut extras = Extras::new();
    assert_eq!(looks(&mut extras), None, "none that another PC ever showed");
    extras.used(VDD, None, 7);
    assert_eq!(looks(&mut extras), Some(GOES_AFTER.as_secs()));
    // Back in time, locked, or somebody else looks: it counts from then.
    extras.used(VDD, None, 7);
    assert!((1..GOES_AFTER.as_secs()).all(|_| !extras.look(LOOK, true)));
    assert!(!extras.look(LOOK, false));
    assert_eq!(looks(&mut extras), Some(GOES_AFTER.as_secs()));
    // A night of sleep is one look.
    extras.used(VDD, None, 7);
    assert!(!extras.look(Duration::from_secs(30_000), true));
    extras.goes(VDD, setup());
    assert!(!extras.any_here() && extras.here().is_empty());
    assert_eq!(looks(&mut extras), None, "it's gone");
    extras.is_back(VDD, 9);
    assert_eq!(looks(&mut extras), Some(GOES_AFTER.as_secs()));
    // The PC was locked in that very moment.
    extras.goes(VDD, setup());
    extras.stays_for_now(VDD);
    assert_eq!((extras.id_of(9), looks(&mut extras)), (7, Some(GOES_AFTER.as_secs())));
    extras.forget(VDD);
    assert_eq!(looks(&mut extras), None, "left to its user");
}

/// NectarLink was closed, or crashed, while it was away or in use.
#[test]
fn what_was_away_is_known_after_a_restart() {
    let mut extras = Extras::new();
    extras.used(VDD, Some("VDD by MTT".into()), 7);
    extras.used(OTHER, None, 8);
    extras.goes(VDD, setup());
    let mut extras = Extras::load(&serde_json::to_string(&extras).unwrap());
    let away = extras.away();
    assert_eq!((away.len(), away[0].away, away[0].name.as_deref()), (1, Some(setup()), Some("VDD by MTT")));
    assert_eq!(extras.here(), [OTHER]);
    // The other PC gets time to connect.
    assert_eq!(looks(&mut extras), Some(AFTER_A_START.as_secs()));
    extras.is_back(VDD, 3);
    assert_eq!(looks(&mut extras), Some(GOES_AFTER.as_secs()));
    for broken in ["", "{}", "[1]", r#"{"list":[{"name":"no monitor"}]}"#] {
        assert!(Extras::load(broken).is_empty(), "{broken}");
    }
}

/// The other PC asks for it by the ID it had, whatever Windows calls it since.
#[test]
fn a_monitor_keeps_its_id_and_shares_it_with_no_other() {
    let mut extras = Extras::new();
    extras.used(VDD, None, 7);
    extras.goes(VDD, setup());
    extras.sort_out_ids(&[1, 2]);
    assert_eq!(extras.with_id(7).unwrap().monitor, VDD);
    extras.is_back(VDD, 9);
    extras.sort_out_ids(&[1, 2, 9]);
    assert_eq!((extras.id_of(9), extras.id_of(1)), (7, 1));
    assert_eq!(extras.with_id(7).unwrap().now, 9);
    extras.used(VDD, None, 9);
    assert_eq!(extras.id_of(9), 7, "shown again under the same ID");
    // Windows gave 7 to a real monitor: that one has it.
    extras.sort_out_ids(&[1, 7, 9]);
    assert!(extras.with_id(7).is_none());
    assert!(![1, 7, 9].contains(&extras.id_of(9)));

    // None of before a restart counts.
    extras.used(OTHER, None, 10);
    extras.goes(VDD, setup());
    extras.goes(OTHER, setup());
    let mut extras = Extras::load(&serde_json::to_string(&extras).unwrap());
    extras.sort_out_ids(&[1, u32::MAX]);
    let ids: Vec<u32> = extras.away().iter().map(|extra| extra.id).collect();
    assert!(ids[0] != ids[1] && ids.iter().all(|id| ![0, 1, u32::MAX].contains(id)), "{ids:?}");
}

/// The desk of #1808: three real ones and the virtual one on the left.
#[test]
fn nothing_goes_that_the_others_need_to_stay_where_they_are() {
    let real = [area(0, 0, 3840, 2160), area(3840, 0, 3840, 2160), area(7680, 400, 1080, 1920)];
    assert!(hold_together(&real));
    assert!(!hold_together(&[real[0], real[2]]), "the one between them can't go");
    assert!(hold_together(&[area(0, 0, 1920, 1080), area(1920, 1080, 800, 600)]), "corner to corner");
    assert!(!hold_together(&[area(0, 0, 1920, 1080), area(1921, 0, 800, 600)]));
    assert!(hold_together(&real[..1]) && hold_together(&[]));
    assert!(real[0].is_main() && !real[1].is_main());
}

#[test]
fn a_monitor_is_back_in_its_place_unless_another_one_took_it() {
    let was = area(-1920, 0, 1920, 1080);
    let main = area(0, 0, 3840, 2160);
    assert_eq!(place_among(was, &[main, area(3840, 0, 1920, 1080)]), was);
    // Another one on the left now, or that side is empty: beside all of them, over none.
    let left = area(-2560, 100, 2560, 1440);
    assert_eq!(place_among(was, &[main, left]), area(3840, 0, 1920, 1080));
    let far = area(-4000, 0, 1920, 1080);
    let right = area(3840, -200, 1080, 1920);
    let now = place_among(far, &[main, right]);
    assert_eq!(now, area(4920, -200, 1920, 1080));
    assert!(hold_together(&[main, right, now]));
    assert_eq!(place_among(was, &[]), was);
}

#[test]
fn a_phone_gets_the_resolution_nearest_to_its_own() {
    // What Virtual Display Driver comes with.
    let driver = [(800, 600), (1366, 768), (1920, 1080), (2560, 1440), (3840, 2160)];
    assert_eq!(best_size(&driver, (1560, 720)), Some(((1366, 768), false)), "sideways");
    assert_eq!(best_size(&driver, (720, 1560)), Some(((1366, 768), true)), "upright it's turned");
    assert_eq!(best_size(&driver, (1920, 1080)), Some(((1920, 1080), false)));
    assert_eq!(best_size(&driver, (1024, 768)), Some(((800, 600), false)), "a tablet's shape");
    // Its own size, once it's in the driver's list, either way round.
    let own = [(1920, 1080), (1560, 720)];
    assert_eq!(best_size(&own, (1560, 720)), Some(((1560, 720), false)));
    assert_eq!(best_size(&own, (720, 1560)), Some(((1560, 720), true)));
    let upright = [(1920, 1080), (720, 1560)];
    assert_eq!(best_size(&upright, (720, 1560)), Some(((720, 1560), false)), "nothing to turn");
    assert_eq!(best_size(&[], (720, 1560)), None);
    assert_eq!(best_size(&[(0, 0)], (720, 1560)), None);
}
