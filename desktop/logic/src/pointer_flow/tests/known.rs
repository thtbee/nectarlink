// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use nectarlink_core::DeviceId;

use super::*;

const PHONE: DeviceId = DeviceId([1; 32]);

/// What the system calls it now, which it is if it says, and where it is.
fn seen(name: &str, id: &str, left: i32) -> (String, Monitor) {
    let bounds = Bounds { left, top: 0, right: left + 1920, bottom: 1080 };
    let (id, own) = (id.to_owned(), if id.is_empty() { "" } else { "Screen" });
    (
        name.into(),
        Monitor { id, name: own.into(), number: 1, bounds, dpi: 96, main: left == 0, left_out: false },
    )
}

/// A phone that reconnects while the PC is locked keeps its edge.
#[test]
fn a_monitor_keeps_its_id_while_windows_doesnt_say_it() {
    let mut known = KnownMonitors::new();
    let place = [Place { device: PHONE, side: Side::Right, monitor: Some("right".into()), on: true }];
    let edges = |monitors: &[Monitor]| Edges::of(&place, monitors, |_| true).list.len();

    let (said, all) = known.complete(vec![seen("D1", "main", 0), seen("D2", "right", 1920)]);
    assert!(all && edges(&said) == 1);
    let (locked, all) = known.complete(vec![seen("D1", "", 0), seen("D2", "", 1920)]);
    assert!(!all, "it only seems so: Windows has to say it again");
    assert_eq!(locked, said, "with their names and numbers");
    assert_eq!(edges(&locked), 1);

    // One that's somewhere else may be another one.
    let (moved, all) = known.complete(vec![seen("D1", "", 0), seen("D2", "", -1920)]);
    assert!(!all && moved[1].id == "D2" && edges(&moved) == 0);
    // Windows says again, by other names.
    let (said, all) = known.complete(vec![seen("D2", "main", 0), seen("D1", "right", 1920)]);
    assert!(all && edges(&said) == 1);
    let (locked, _) = known.complete(vec![seen("D2", "", 0), seen("D1", "", 1920)]);
    assert_eq!(locked, said, "and those count from now on");
}

/// NectarLink started, or the monitor was plugged in, while Windows didn't say.
#[test]
fn a_monitor_nobody_knows_is_looked_for_again() {
    let mut known = KnownMonitors::new();
    let (first, all) = known.complete(vec![seen("D1", "", 0)]);
    assert!(!all && first[0].id == "D1");
    let (said, all) = known.complete(vec![seen("D1", "main", 0)]);
    assert!(all && said[0].id == "main");
}

/// During Windows' question for permission another monitor was plugged in where
/// one had been: what the first had is looked at again, and then it's that one's no more.
#[test]
fn a_monitor_that_took_a_known_ones_place_is_found_out() {
    let mut known = KnownMonitors::new();
    known.complete(vec![seen("D1", "main", 0), seen("D2", "right", 1920)]);
    let (asking, all) = known.complete(vec![seen("D1", "", 0), seen("D2", "", 1920)]);
    assert!(asking[1].id == "right" && !all);
    let (said, all) = known.complete(vec![seen("D1", "main", 0), seen("D2", "another", 1920)]);
    assert!(said[1].id == "another" && all);
}
