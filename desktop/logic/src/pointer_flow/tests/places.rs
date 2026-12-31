// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use nectarlink_core::DeviceId;

use super::*;

const MAC: DeviceId = DeviceId([1; 32]);
const PHONE: DeviceId = DeviceId([2; 32]);
const LAPTOP: DeviceId = DeviceId([3; 32]);

fn monitor(id: &str, left: i32, top: i32, width: i32, height: i32) -> Monitor {
    let bounds = Bounds { left, top, right: left + width, bottom: top + height };
    Monitor {
        id: id.into(),
        name: String::new(),
        number: 0,
        bounds,
        dpi: 96,
        main: id == "2",
        left_out: false,
    }
}

/// Three as in the design: 2 is the main one, 1 to its left ends at the same
/// height, and 3 is on top of it.
fn three() -> Vec<Monitor> {
    vec![
        monitor("2", 0, 0, 2560, 1440),
        monitor("1", -1920, 360, 1920, 1080),
        monitor("3", 320, -1080, 1920, 1080),
    ]
}

fn at(device: DeviceId, monitor: Option<&str>, side: Side) -> Place {
    Place { device, side, monitor: monitor.map(Into::into), on: true }
}

/// The edges of `places`, as device, monitor and side.
fn edges(places: &[Place], monitors: &[Monitor]) -> Vec<(DeviceId, String, Side)> {
    whereabouts(places, monitors)
        .into_iter()
        .map(|(p, m, _)| (places[p].device, monitors[m].id.clone(), places[p].side))
        .collect()
}

#[test]
fn only_an_edge_with_no_monitor_against_it_is_offered() {
    let monitors = three();
    let free: Vec<(&str, Side)> =
        free_edges(&monitors).into_iter().map(|(m, side)| (monitors[m].id.as_str(), side)).collect();
    for edge in [
        ("2", Side::Right),
        ("1", Side::Left),
        ("1", Side::Top),
        ("3", Side::Left),
        ("3", Side::Right),
        ("3", Side::Top),
        ("2", Side::Bottom),
        ("1", Side::Bottom),
    ] {
        assert!(free.contains(&edge), "{edge:?}");
    }
    // 1 is against most of the left of 2, and all of its own right is against 2.
    for edge in [("2", Side::Left), ("1", Side::Right), ("2", Side::Top), ("3", Side::Bottom)] {
        assert!(!free.contains(&edge), "{edge:?}");
    }
}

#[test]
fn the_free_part_is_the_longest_one() {
    let main = Bounds { left: 0, top: 0, right: 2000, bottom: 1000 };
    let beside = |top, bottom| Bounds { left: 2000, top, right: 3000, bottom };
    let right = |others: &[Bounds]| free_part(&[&[main], others].concat(), main, Side::Right);
    assert_eq!(right(&[]), Some((0, 1000)));
    assert_eq!(right(&[beside(-500, 200)]), Some((200, 1000)));
    assert_eq!(right(&[beside(-500, 100), beside(700, 1200)]), Some((100, 700)));
    assert_eq!(right(&[beside(0, 501)]), None, "less than half");
    assert_eq!(right(&[beside(300, 700)]), None, "two short ends");
    // One further away leaves it free.
    assert_eq!(right(&[Bounds { left: 2100, top: 0, right: 3000, bottom: 1000 }]), Some((0, 1000)));
}

#[test]
fn a_place_without_a_monitor_is_at_the_outermost_ones_as_before() {
    let monitors = three();
    assert_eq!(edges(&[at(PHONE, None, Side::Left)], &monitors), [(PHONE, "1".into(), Side::Left)]);
    assert_eq!(edges(&[at(PHONE, None, Side::Right)], &monitors), [(PHONE, "2".into(), Side::Right)]);
    let down = edges(&[at(PHONE, None, Side::Bottom)], &monitors);
    assert_eq!(down, [(PHONE, "2".into(), Side::Bottom), (PHONE, "1".into(), Side::Bottom)]);
    // Each one with none above it.
    let up = edges(&[at(PHONE, None, Side::Top)], &monitors);
    assert_eq!(up, [(PHONE, "1".into(), Side::Top), (PHONE, "3".into(), Side::Top)]);
}

#[test]
fn an_unplugged_monitors_device_waits_and_comes_back() {
    let places = [at(MAC, Some("3"), Side::Left), at(PHONE, Some("2"), Side::Right)];
    let all = three();
    assert_eq!(edges(&places, &all).len(), 2);
    let without: Vec<Monitor> = all.iter().filter(|m| m.id != "3").cloned().collect();
    assert_eq!(
        edges(&places, &without),
        [(PHONE, "2".into(), Side::Right)],
        "it never jumps to another edge"
    );
    assert_eq!(edges(&places, &all).len(), 2);
    // Arranged anew, another one is against that edge now.
    let moved = vec![monitor("2", 0, 0, 2560, 1440), monitor("3", 2560, 0, 1920, 1440)];
    assert_eq!(edges(&places, &moved), []);
}

#[test]
fn one_device_an_edge_and_one_edge_a_device() {
    let monitors = three();
    let mut places = Vec::new();
    put(&mut places, &monitors, MAC, 1, Side::Left);
    put(&mut places, &monitors, PHONE, 0, Side::Right);
    assert_eq!(places, [at(MAC, Some("1"), Side::Left), at(PHONE, Some("2"), Side::Right)]);
    // Onto the other's edge: they swap.
    put(&mut places, &monitors, MAC, 0, Side::Right);
    assert_eq!(places, [at(MAC, Some("2"), Side::Right), at(PHONE, Some("1"), Side::Left)]);
    // One that had no place takes it.
    put(&mut places, &monitors, LAPTOP, 0, Side::Right);
    assert_eq!(places, [at(PHONE, Some("1"), Side::Left), at(LAPTOP, Some("2"), Side::Right)]);
    // To the same edge again: nothing changes.
    let before = places.clone();
    put(&mut places, &monitors, PHONE, 1, Side::Left);
    assert_eq!(places, before);
}

#[test]
fn a_place_from_before_gives_way_like_any_other() {
    let monitors = three();
    let mut places = vec![at(PHONE, None, Side::Left)];
    put(&mut places, &monitors, MAC, 1, Side::Left);
    assert_eq!(places, [at(MAC, Some("1"), Side::Left)]);
    // At the top it's on both free ones, and keeps the other.
    let mut places = vec![at(PHONE, None, Side::Top)];
    put(&mut places, &monitors, MAC, 1, Side::Top);
    assert_eq!(edges(&places, &monitors), [(MAC, "1".into(), Side::Top), (PHONE, "3".into(), Side::Top)]);
}

#[test]
fn the_hook_hears_only_of_edges_that_send_the_mouse_over() {
    let monitors = three();
    let mut places = vec![at(MAC, Some("1"), Side::Left), at(PHONE, Some("3"), Side::Right)];
    let there = Edges::of(&places, &monitors, |_| true);
    assert_eq!(there.nearest(-1920, 700), 0);
    assert_eq!(there.nearest(-1930, 700), -10, "past it");
    assert_eq!(there.nearest(2239, -500), 0);
    assert_eq!(there.nearest(2250, -500), -11);
    // Below monitor 3, on monitor 2, that column is nobody's edge.
    assert!(there.nearest(2239, 500) > 1000);
    assert!(there.nearest(2559, 500) > 1000, "no device there");
    assert!(there.nearest(1000, 700) > 1000);
    // Not connected, or turned off.
    let gone = Edges::of(&places, &monitors, |device| device != MAC);
    assert!(gone.nearest(-1920, 700) > 1000);
    places[0].on = false;
    assert!(Edges::of(&places, &monitors, |_| true).nearest(-1920, 700) > 1000);
    assert_eq!(Edges::default().nearest(0, 0), i32::MAX);
}

#[test]
fn a_shortcut_goes_to_the_nearest_of_a_devices_edges() {
    let monitors = three();
    let up = Edges::of(&[at(PHONE, None, Side::Top)], &monitors, |_| true);
    let edge = up.way_to(PHONE, -500, 800).unwrap();
    assert_eq!((edge.screen, edge.nearest(-500, 800)), (monitors[1].bounds, (-500, 360)));
    let edge = up.way_to(PHONE, 2500, 700).unwrap();
    assert_eq!(edge.nearest(2500, 700), (2239, -1080));
    assert!(up.way_to(MAC, 0, 0).is_none());
}

/// What the hook does at every move, with a device at every free edge of three monitors.
#[test]
fn a_place_at_every_edge_costs_the_hook_next_to_nothing() {
    let monitors = three();
    let places: Vec<Place> = free_edges(&monitors)
        .into_iter()
        .zip(1..)
        .map(|((m, side), n)| at(DeviceId([n; 32]), Some(&monitors[m].id), side))
        .collect();
    assert_eq!(places.len(), 8);
    let edges = Edges::of(&places, &monitors, |_| true);
    const MOVES: i32 = 1_000_000;
    let start = std::time::Instant::now();
    let mut near = 0;
    for i in 0..MOVES {
        let (x, y) = (i % 4480 - 1920, i / 7 % 2520 - 1080);
        near += i32::from(std::hint::black_box(&edges).nearest(x, y) < 48);
    }
    let each = start.elapsed().as_nanos() / MOVES as u128;
    println!("{each} ns a move, {near} near an edge");
    // A move has 125 000 ns at 8000 Hz. Far more than it takes, so a busy machine passes too.
    assert!(each < 10_000, "{each} ns");
}

#[test]
fn the_bottom_edge_is_the_top_one_turned_over() {
    let monitors = three();
    let edges = Edges::of(&[at(PHONE, Some("2"), Side::Bottom)], &monitors, |_| true);
    let edge = edges.list[0];
    assert_eq!((edge.free, edge.nearest(700, 2000)), ((0, 2560), (700, 1439)));
    assert_eq!((edges.nearest(700, 1439), edges.nearest(700, 1450)), (0, -11));
    assert_eq!(edges.nearest(-100, 1439), i32::MAX, "monitor 1 ends there too, and has nobody below");
    assert_eq!(Side::Bottom.phone_edge(), nectarlink_core::PointerEdge::Top);
    assert_eq!(return_point(Side::Bottom, (700, 1439), Some(1.0), edge.screen), (2559, 1439));

    // Over the taskbar: non-zero dwell still takes at least 300 ms, while
    // explicit Instant (0 ms) is respected.
    let facing = |at_edge, dwell_ms| FacingEdge {
        screen: edge.screen,
        dpi: 96,
        here: true,
        free: edge.free,
        zone: EdgeZone::default(),
        dwell_ms,
        at_edge,
    };
    let took = |at_edge, dwell_ms| {
        let mut watch = EdgeWatch::new(Side::Bottom);
        (0..200).find(|i| watch.moved(1200, 1400 + i * 12, 1000 + *i as u32 * 8, &facing(at_edge, dwell_ms)))
    };
    let (free, taskbar_instant, taskbar_delayed) = (
        took(AtEdge::Nothing, 0).unwrap(),
        took(AtEdge::Window, 0).unwrap(),
        took(AtEdge::Window, 200).unwrap(),
    );
    assert!(
        free * 8 < 100 && taskbar_instant * 8 < 100 && (300..400).contains(&(taskbar_delayed * 8)),
        "{free}, {taskbar_instant}, {taskbar_delayed}"
    );
}

/// The desk of the one who asked for this (#1807): an ultrawide left of a big
/// one, and a narrow screen in the PC's case, below and to the right so that
/// the mouse never strays onto it.
fn with_one_in_the_case(narrow_left: i32, narrow_top: i32) -> Vec<Monitor> {
    vec![
        monitor("2", 0, 0, 3840, 2160),
        monitor("3", -3440, 400, 3440, 1440),
        monitor("1", narrow_left, narrow_top, 480, 1920),
    ]
}

#[test]
fn monitors_that_touch_at_a_corner_leave_each_others_edges_free() {
    // At the corner, a little under it, a little past it, and a gap apart.
    for (left, top) in [(3840, 2160), (3840, 2150), (3830, 2160), (3900, 2300)] {
        let monitors = with_one_in_the_case(left, top);
        let places = [at(MAC, Some("3"), Side::Left), at(PHONE, Some("2"), Side::Right)];
        assert_eq!(
            edges(&places, &monitors),
            [(MAC, "3".into(), Side::Left), (PHONE, "2".into(), Side::Right)],
            "{left}, {top}"
        );
        let edges = Edges::of(&places, &monitors, |_| true);
        // The phone's edge down to its end, however near the narrow one is.
        for y in [10, 1000, 2140] {
            assert_eq!(edges.nearest(3839, y), 0);
            assert_eq!(edges.nearest(3851, y), -12, "past it at {y}");
        }
        assert_eq!(edges.nearest(-3440, 1000), 0);
        // On the narrow one there's nothing to push against.
        assert!(edges.nearest(left + 300, top + 500) > 100);
        assert!(edges.nearest(left + 5, top + 500) > 100, "nor beside the corner");
    }
}

#[test]
fn a_monitor_left_out_has_no_edges_and_doesnt_count_as_the_outermost() {
    let mut monitors = with_one_in_the_case(3840, 2160);
    let old = [at(PHONE, None, Side::Right)];
    assert_eq!(edges(&old, &monitors), [(PHONE, "1".into(), Side::Right)]);
    let mine = [at(PHONE, Some("1"), Side::Left)];
    assert_eq!(edges(&mine, &monitors).len(), 1);
    monitors[2].left_out = true;
    assert!(free_edges(&monitors).iter().all(|&(m, _)| m != 2));
    assert_eq!(edges(&old, &monitors), [(PHONE, "2".into(), Side::Right)]);
    assert_eq!(edges(&mine, &monitors), [], "it waits until the monitor is back in");
    // It's still a monitor: where it's against another one, the mouse goes across.
    let mut beside = vec![monitor("a", 0, 0, 1000, 1000), monitor("b", 1000, 0, 1000, 1000)];
    beside[1].left_out = true;
    assert!(!free_edges(&beside).contains(&(0, Side::Right)));
}

/// Windows 11 eases a stuck cursor over to a monitor further out: at an edge
/// with a device it stays, everywhere else it's Windows' to decide.
#[test]
fn the_cursor_is_held_only_where_a_device_is_and_windows_could_ease_it_away() {
    // Another one covers the right half of 2's top edge.
    let monitors = [monitor("2", 0, 0, 3440, 1440), monitor("3", 1720, -1080, 1920, 1080)];
    let held = |places: &[Place], monitors: &[Monitor], from, x, y| {
        Edges::of(places, monitors, |_| true).held_at(from, x, y, false)
    };
    let top = [at(PHONE, Some("2"), Side::Top)];
    assert_eq!(held(&top, &monitors, (800, 4), 803, -9), Some((803, 0)), "along with the mouse");
    assert_eq!(held(&top, &monitors, (803, 0), 803, -40), Some((803, 0)));
    assert_eq!(held(&top, &monitors, (803, 0), 803, 0), None, "on the edge, not past it");
    assert_eq!(held(&top, &monitors, (1715, 0), 1730, -9), None, "over to the other monitor");
    assert_eq!(held(&top, &monitors, (2000, 5), 2000, -9), None);
    assert_eq!(held(&top, &monitors, (1800, -5), 1710, -9), None, "from the other monitor");
    assert_eq!(held(&top, &monitors, (3435, 700), 3450, 700), None, "no device at that edge");
    assert_eq!(held(&[at(PHONE, Some("2"), Side::Right)], &monitors, (800, 4), 800, -9), None);
    // Nothing further out: the edge holds it by itself.
    let bottom = [at(PHONE, Some("2"), Side::Bottom)];
    assert_eq!(held(&bottom, &monitors, (800, 1439), 800, 1450), None);
    // One that only touches the corner is further out too.
    let corner = [monitor("2", 0, 0, 3840, 2160), monitor("1", 3840, 2160, 800, 600)];
    assert_eq!(held(&bottom, &corner, (3000, 2159), 3000, 2170), Some((3000, 2159)));
}

/// Only where the mouse crosses: in the corners, and where the user left the
/// edge to the PC, Windows eases the cursor over as before.
#[test]
fn the_cursor_is_held_only_where_the_mouse_crosses() {
    let monitors = [monitor("2", 0, 0, 3440, 1440), monitor("3", 1720, -1080, 1920, 1080)];
    let top = [at(PHONE, Some("2"), Side::Top)];
    let held_over = |in_use, zone: EdgeZone, x| {
        let edges = Edges::of(&top, &monitors, |_| true).with_zones(|_| zone);
        edges.held_at((x, 0), x, -9, in_use).is_some()
    };
    let held = |zone, x| held_over(false, zone, x);
    let whole = EdgeZone::default();
    assert!(held(whole, 860) && held(whole, 40) && held(whole, 1680));
    assert!(!held(whole, 10) && !held(whole, 1710), "a corner never crosses");
    let left = EdgeZone { position: ZonePosition::Top, height_percent: 25, ..whole };
    assert!(held(left, 200) && !held(left, 440) && !held(left, 860));
    let own = EdgeZone { position: ZonePosition::Own, own: (40, 60), ..whole };
    assert!(held(own, 860) && !held(own, 600) && !held(own, 1100));
    // A window that reaches the edge has its buttons there: no crossing, no holding.
    let over_a_window = |zone, x| held_over(true, zone, x);
    assert!(over_a_window(whole, 160) && over_a_window(whole, 1560));
    assert!(!over_a_window(whole, 140) && !over_a_window(whole, 1580));
    assert!(over_a_window(own, 860) && !over_a_window(own, 600));
}

/// A phone put on the right of a laptop is there with and without the dock.
#[test]
fn a_device_put_at_the_only_monitor_stays_on_that_side() {
    let laptop = monitor("2", 0, 0, 1920, 1200);
    let external = monitor("ext", 1920, 0, 2560, 1440);
    let docked = [laptop.clone(), external.clone()];
    let mut places = Vec::new();
    put(&mut places, std::slice::from_ref(&laptop), PHONE, 0, Side::Right);
    assert_eq!(places, [at(PHONE, None, Side::Right)]);
    assert_eq!(edges(&places, std::slice::from_ref(&laptop)), [(PHONE, "2".into(), Side::Right)]);
    assert_eq!(edges(&places, &docked), [(PHONE, "ext".into(), Side::Right)]);
    // The lid closed: the other one is the only one, wherever Windows puts it.
    let lid_closed = [monitor("ext", 0, 0, 2560, 1440)];
    assert_eq!(edges(&places, &lid_closed), [(PHONE, "ext".into(), Side::Right)]);

    // Moved in the dock, it's with that monitor, and waits for it on the road.
    put(&mut places, &docked, PHONE, 1, Side::Top);
    assert_eq!(places, [at(PHONE, Some("ext"), Side::Top)]);
    assert_eq!(edges(&places, std::slice::from_ref(&laptop)), []);
    // Put at the laptop alone again, it's on that side everywhere again.
    put(&mut places, std::slice::from_ref(&laptop), PHONE, 0, Side::Right);
    assert_eq!(places, [at(PHONE, None, Side::Right)]);
    assert_eq!(edges(&places, &docked), [(PHONE, "ext".into(), Side::Right)]);
    // Two at the laptop alone swap as ever.
    put(&mut places, std::slice::from_ref(&laptop), MAC, 0, Side::Left);
    put(&mut places, std::slice::from_ref(&laptop), MAC, 0, Side::Right);
    assert_eq!(places, [at(PHONE, None, Side::Left), at(MAC, None, Side::Right)]);
}

/// One picked for the monitor has the edge, and one for "the outermost" waits behind it.
#[test]
fn where_two_places_meet_the_one_that_has_the_edge_gives_way() {
    let laptop = monitor("a", 0, 0, 1920, 1200);
    let alone = std::slice::from_ref(&laptop);
    let right = Side::Right;
    // Put there in the dock, and the phone with only the other monitor on.
    let mut places = vec![at(MAC, Some("a"), right), at(PHONE, None, right)];
    assert_eq!(edges(&places, alone), [(MAC, "a".into(), right)]);
    put(&mut places, alone, PHONE, 0, right);
    assert_eq!(places, [at(MAC, None, right), at(PHONE, Some("a"), right)], "they swap");
    assert_eq!(edges(&places, alone), [(PHONE, "a".into(), right)]);
    // Dropped where it is already, it stays, and so does the one that waits.
    let before = places.clone();
    put(&mut places, alone, PHONE, 0, right);
    assert_eq!(places, before);

    // A third one takes the edge, not the place of the one that waits.
    let docked = [laptop.clone(), monitor("b", 1920, 0, 2560, 1440)];
    let mut places = vec![at(PHONE, None, right), at(MAC, Some("b"), right)];
    put(&mut places, &docked, LAPTOP, 1, right);
    assert_eq!(places, [at(PHONE, None, right), at(LAPTOP, Some("b"), right)]);
    // From another side, with one waiting.
    let mut places = vec![at(PHONE, None, right), at(MAC, Some("a"), right), at(LAPTOP, None, Side::Left)];
    put(&mut places, alone, LAPTOP, 0, right);
    let swapped = [at(PHONE, None, right), at(MAC, None, Side::Left), at(LAPTOP, Some("a"), right)];
    assert_eq!(places, swapped);

    // No edge there any more: another monitor is against it now.
    put(&mut places, &docked, PHONE, 0, right);
    assert_eq!(places, swapped);
}

#[test]
fn the_devices_that_cant_take_the_mouse_now_are_known() {
    let mut places = vec![at(MAC, Some("1"), Side::Left), at(PHONE, Some("gone"), Side::Top)];
    let away = |places: &[Place], there: bool| Edges::of(places, &three(), |_| there).away;
    assert_eq!(away(&places, true), [PHONE], "its monitor is away");
    assert_eq!(away(&places, false), [MAC, PHONE], "nobody is connected");
    places[1].on = false;
    assert_eq!(away(&places, true), [], "turned off it has no say");
}
