// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn edge_zone_spans_and_contains_y() {
    let whole = EdgeZone::default();
    assert_eq!(whole.span(0, 1080), (0, 1080));
    assert!(whole.contains(-10, 0, 1080));
    assert!(whole.contains(1090, 0, 1080));

    let top25 = EdgeZone { position: ZonePosition::Top, height_percent: 25 };
    assert_eq!(top25.span(0, 1080), (0, 270));
    assert!(top25.contains(-5, 0, 1080), "overshoot past top corner still hits top zone");
    assert!(top25.contains(0, 0, 1080));
    assert!(top25.contains(269, 0, 1080));
    assert!(!top25.contains(270, 0, 1080));
    assert!(!top25.contains(1079, 0, 1080));

    let mid50 = EdgeZone { position: ZonePosition::Middle, height_percent: 50 };
    assert_eq!(mid50.span(0, 1080), (270, 810));
    assert!(!mid50.contains(269, 0, 1080));
    assert!(mid50.contains(270, 0, 1080));
    assert!(mid50.contains(809, 0, 1080));
    assert!(!mid50.contains(810, 0, 1080));
    assert!(!mid50.contains(-5, 0, 1080), "top corner stays outside middle zone");
    assert!(!mid50.contains(1085, 0, 1080), "bottom corner stays outside middle zone");

    let bot15 = EdgeZone { position: ZonePosition::Bottom, height_percent: 15 };
    assert_eq!(bot15.span(100, 1100), (950, 1100));
    assert!(!bot15.contains(949, 100, 1100));
    assert!(bot15.contains(950, 100, 1100));
    assert!(bot15.contains(1110, 100, 1100), "overshoot past bottom corner still hits bottom zone");

    // Clamped height percent.
    let clamped_low = EdgeZone { position: ZonePosition::Top, height_percent: 1 };
    assert_eq!(clamped_low.span(0, 1000), (0, 150));
    let clamped_high = EdgeZone { position: ZonePosition::Bottom, height_percent: 99 };
    assert_eq!(clamped_high.span(0, 1000), (250, 1000));
    // Empty bounds never match.
    assert!(!top25.contains(0, 100, 100));
}
