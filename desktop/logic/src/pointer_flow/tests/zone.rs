// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn edge_zone_spans_and_contains_y() {
    let whole = EdgeZone::default();
    assert_eq!(whole.span(0, 1080), (0, 1080));
    assert!(whole.contains(-10, 0, 1080));
    assert!(whole.contains(1090, 0, 1080));

    let top25 = EdgeZone { position: ZonePosition::Top, height_percent: 25, ..EdgeZone::default() };
    assert_eq!(top25.span(0, 1080), (0, 270));
    assert!(top25.contains(-5, 0, 1080), "overshoot past top corner still hits top zone");
    assert!(top25.contains(0, 0, 1080));
    assert!(top25.contains(269, 0, 1080));
    assert!(!top25.contains(270, 0, 1080));
    assert!(!top25.contains(1079, 0, 1080));

    let mid50 = EdgeZone { position: ZonePosition::Middle, height_percent: 50, ..EdgeZone::default() };
    assert_eq!(mid50.span(0, 1080), (270, 810));
    assert!(!mid50.contains(269, 0, 1080));
    assert!(mid50.contains(270, 0, 1080));
    assert!(mid50.contains(809, 0, 1080));
    assert!(!mid50.contains(810, 0, 1080));
    assert!(!mid50.contains(-5, 0, 1080), "top corner stays outside middle zone");
    assert!(!mid50.contains(1085, 0, 1080), "bottom corner stays outside middle zone");

    let bot15 = EdgeZone { position: ZonePosition::Bottom, height_percent: 15, ..EdgeZone::default() };
    assert_eq!(bot15.span(100, 1100), (950, 1100));
    assert!(!bot15.contains(949, 100, 1100));
    assert!(bot15.contains(950, 100, 1100));
    assert!(bot15.contains(1110, 100, 1100), "overshoot past bottom corner still hits bottom zone");

    // Clamped height percent.
    let clamped_low = EdgeZone { position: ZonePosition::Top, height_percent: 1, ..EdgeZone::default() };
    assert_eq!(clamped_low.span(0, 1000), (0, 150));
    let clamped_high = EdgeZone { position: ZonePosition::Bottom, height_percent: 99, ..EdgeZone::default() };
    assert_eq!(clamped_high.span(0, 1000), (250, 1000));
    // Along the top, the first part is the left one.
    assert_eq!(top25.span(-1920, 0), (-1920, -1440));
    assert!(bot15.contains(-10, -1920, 0) && !bot15.contains(-1900, -1920, 0));
    // Empty bounds never match.
    assert!(!top25.contains(0, 100, 100));
}

#[test]
fn a_device_above_is_left_at_its_bottom_edge() {
    use nectarlink_core::PointerEdge;
    for (name, side, edge) in [
        ("left", Side::Left, PointerEdge::Right),
        ("right", Side::Right, PointerEdge::Left),
        ("top", Side::Top, PointerEdge::Bottom),
        ("bottom", Side::Bottom, PointerEdge::Top),
    ] {
        assert_eq!(Side::parse(name), Some(side));
        assert_eq!(side.phone_edge(), edge);
        assert_eq!(side.is_level(), edge.is_level());
    }
    assert_eq!(Side::parse(""), None);
    assert_eq!(Side::parse("under"), None);
    let screen = Bounds { left: -10, top: 20, right: 300, bottom: 400 };
    assert_eq!((Side::Top.along(7, 9), Side::Top.span(screen)), (7, (-10, 300)));
    assert_eq!((Side::Left.along(7, 9), Side::Left.span(screen)), (9, (20, 400)));
}

/// Dragged by its ends, in percent of the edge.
#[test]
fn a_part_of_the_users_own_is_where_it_was_dragged() {
    let own = |from, to| EdgeZone { position: ZonePosition::Own, own: (from, to), ..EdgeZone::default() };
    assert_eq!(own(25, 60).span(0, 2000), (500, 1200));
    assert_eq!(own(0, 100).span(-1080, 0), (-1080, 0));
    assert!(own(25, 60).contains(500, 0, 2000) && !own(25, 60).contains(1200, 0, 2000));
    // Turned round, too short, or past the end.
    assert_eq!(own_zone((60, 25)), (25, 60));
    assert_eq!(own_zone((50, 50)), (50, 55));
    assert_eq!(own_zone((99, 255)), (95, 100));
    assert_eq!(own(50, 50).span(0, 3), (1, 2), "never nothing");
    assert_eq!(ZonePosition::parse(ZonePosition::Own.as_str()), ZonePosition::Own);
}
