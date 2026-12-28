// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The page that shows the devices around the monitors (#1807), and what's
//! done there: [`json`] is what it draws, [`put`] a device dropped at an edge
//! and [`toggle`] the shortcuts that turn a side on and off.

use serde::Serialize;

use crate::{
    pointer_flow::{self, Monitor, Place, Side},
    settings::BesidePlace,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Layout<'a> {
    monitors: Vec<Shown<'a>>,
    /// Where a device can be put.
    edges: Vec<At<'a>>,
    places: Vec<Placed<'a>>,
}

/// A monitor, in the pixels the system arranges them by.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Shown<'a> {
    id: &'a str,
    name: &'a str,
    number: u32,
    main: bool,
    left_out: bool,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[derive(Serialize)]
struct At<'a> {
    monitor: &'a str,
    side: &'static str,
}

#[derive(Serialize)]
struct Placed<'a> {
    device: String,
    side: &'static str,
    off: bool,
    /// Where it is now; none while its monitor is away or left out.
    at: Vec<Crossing<'a>>,
}

/// The part of a monitor's edge with no other one against it, from 0 to 1.
#[derive(Serialize)]
struct Crossing<'a> {
    monitor: &'a str,
    from: f64,
    to: f64,
}

/// The monitors as they are now; none where this computer's mouse can't go to another device.
fn monitors() -> Vec<Monitor> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        crate::pointer_out::monitors()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Vec::new()
    }
}

/// What the page shows of `places`.
pub fn json(places: &[BesidePlace]) -> String {
    let places: Vec<Place> = places.iter().filter_map(BesidePlace::place).collect();
    layout(&places, &monitors())
}

fn layout(places: &[Place], monitors: &[Monitor]) -> String {
    let mut placed: Vec<Placed> = places
        .iter()
        .map(|p| Placed { device: p.device.to_string(), side: p.side.as_str(), off: !p.on, at: Vec::new() })
        .collect();
    for (place, at, free) in pointer_flow::whereabouts(places, monitors) {
        let (from, to) = places[place].side.span(monitors[at].bounds);
        let part = |along: i32| f64::from(along - from) / f64::from((to - from).max(1));
        placed[place].at.push(Crossing { monitor: &monitors[at].id, from: part(free.0), to: part(free.1) });
    }
    let shown = monitors.iter().map(|m| Shown {
        id: &m.id,
        name: &m.name,
        number: m.number,
        main: m.main,
        left_out: m.left_out,
        x: m.bounds.left,
        y: m.bounds.top,
        width: m.bounds.right - m.bounds.left,
        height: m.bounds.bottom - m.bounds.top,
    });
    let edges = pointer_flow::free_edges(monitors);
    let edges = edges.iter().map(|&(at, side)| At { monitor: &monitors[at].id, side: side.as_str() });
    let layout = Layout { monitors: shown.collect(), edges: edges.collect(), places: placed };
    serde_json::to_string(&layout).unwrap_or_default()
}

/// Puts `device` at the `side` of the monitor with this ID. False when there's
/// no such device, monitor or side.
pub fn put(places: &mut Vec<BesidePlace>, device: &str, monitor: &str, side: &str) -> bool {
    put_on(places, &monitors(), device, monitor, side)
}

fn put_on(
    places: &mut Vec<BesidePlace>,
    monitors: &[Monitor],
    device: &str,
    monitor: &str,
    side: &str,
) -> bool {
    let (Ok(device), Some(side)) = (device.parse(), Side::parse(side)) else { return false };
    let Some(at) = monitors.iter().position(|m| m.id == monitor) else { return false };
    let mut now: Vec<Place> = places.iter().filter_map(BesidePlace::place).collect();
    pointer_flow::put(&mut now, monitors, device, at, side);
    *places = now.iter().map(BesidePlace::from).collect();
    true
}

/// The shortcut for `side`: every device there off, or on again when they all
/// are off. With none there, the only one there is moves over, or `last` comes
/// back. False when there's none to put there.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn toggle(places: &mut Vec<BesidePlace>, side: &str, last: Option<String>) -> bool {
    if places.iter().any(|p| p.side == side) {
        let off = places.iter().any(|p| p.side == side && !p.off);
        places.iter_mut().filter(|p| p.side == side).for_each(|p| p.off = off);
        return true;
    }
    let device = match (&places[..], last) {
        ([only], _) => only.device.clone(),
        ([], Some(last)) => last,
        _ => return false,
    };
    *places = vec![BesidePlace { device, side: side.to_owned(), ..Default::default() }];
    true
}

#[cfg(test)]
mod tests {
    use nectarlink_core::DeviceId;

    use super::*;
    use crate::pointer_flow::Bounds;

    fn monitors() -> Vec<Monitor> {
        let monitor = |id: &str, number, left, top, right, bottom| Monitor {
            id: id.into(),
            name: "Screen".into(),
            number,
            bounds: Bounds { left, top, right, bottom },
            dpi: 96,
            main: number == 1,
            left_out: false,
        };
        vec![monitor("a", 1, 0, 0, 1000, 1000), monitor("b", 2, 1000, 0, 2000, 400)]
    }

    fn at(device: u8, monitor: &str, side: &str) -> BesidePlace {
        let device = DeviceId([device; 32]).to_string();
        BesidePlace { device, side: side.into(), monitor: monitor.into(), off: false }
    }

    #[test]
    fn the_page_gets_the_monitors_the_free_edges_and_who_is_where() {
        let places: Vec<Place> = [at(1, "", "left"), at(2, "a", "right"), at(3, "gone", "top")]
            .iter()
            .filter_map(BesidePlace::place)
            .collect();
        let shown: serde_json::Value = serde_json::from_str(&layout(&places, &monitors())).unwrap();
        assert_eq!(shown["monitors"][1]["x"], 1000);
        assert_eq!(shown["monitors"][1]["height"], 400);
        let edges = shown["edges"].as_array().unwrap();
        assert!(
            edges.contains(&serde_json::json!({ "monitor": "a", "side": "right" })),
            "its lower part is free"
        );
        assert!(!edges.contains(&serde_json::json!({ "monitor": "b", "side": "left" })));
        assert_eq!(
            shown["places"][0]["at"][0],
            serde_json::json!({ "monitor": "a", "from": 0.0, "to": 1.0 })
        );
        assert_eq!(
            shown["places"][1]["at"][0],
            serde_json::json!({ "monitor": "a", "from": 0.4, "to": 1.0 })
        );
        assert_eq!(shown["places"][2]["at"], serde_json::json!([]), "it waits for its monitor");
    }

    #[test]
    fn a_device_is_put_at_a_monitor_that_is_there() {
        let mut places = vec![at(1, "", "left")];
        let two = at(2, "", "").device;
        assert!(!put_on(&mut places, &monitors(), &two, "gone", "left"));
        assert!(!put_on(&mut places, &monitors(), &two, "a", "beneath"));
        assert!(!put_on(&mut places, &monitors(), "nobody", "a", "left"));
        assert_eq!(places, [at(1, "", "left")]);
        assert!(put_on(&mut places, &monitors(), &two, "b", "right"));
        assert_eq!(places, [at(1, "", "left"), at(2, "b", "right")]);
    }

    #[test]
    fn a_sides_shortcut_switches_every_device_there() {
        let off = |p: BesidePlace| BesidePlace { off: true, ..p };
        let mut places = vec![at(1, "a", "left"), at(2, "b", "left"), at(3, "b", "right")];
        assert!(toggle(&mut places, "left", None));
        assert_eq!(places, [off(at(1, "a", "left")), off(at(2, "b", "left")), at(3, "b", "right")]);
        assert!(toggle(&mut places, "left", None));
        assert_eq!(places, [at(1, "a", "left"), at(2, "b", "left"), at(3, "b", "right")]);
        assert!(!toggle(&mut places, "top", None), "which of them it would be nobody knows");

        // One device: as before there could be more.
        let mut places = vec![at(1, "a", "left")];
        assert!(toggle(&mut places, "right", None));
        assert_eq!(places, [at(1, "", "right")]);
        let mut places = Vec::new();
        assert!(!toggle(&mut places, "right", None));
        assert!(toggle(&mut places, "right", Some(at(4, "", "").device)));
        assert_eq!(places, [at(4, "", "right")]);
    }
}
