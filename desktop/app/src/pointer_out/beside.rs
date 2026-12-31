// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Who is around the monitors, and the hooks: in only while one of them can
//! take the mouse.

#[cfg(windows)]
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::Duration;

use nectarlink_core::DeviceId;

use super::{
    EVENTS, Event, ON, Os,
    around::Around,
    device_is_there,
    flow::{Flow, is_pc},
    lock, queue,
};
use crate::{
    platform::pointer_hooks as hooks,
    pointer_flow::{Edges, Monitor, Place},
};

/// The devices around the monitors, and their edges.
static AROUND: Around = Around::new();
/// The hooks while they run, to stop them. Held while they start.
static HOOKS: Mutex<Option<hooks::Running>> = Mutex::new(None);

/// How long the system may take to have the monitors in place after it says
/// they changed.
const SETTLE: Duration = Duration::from_secs(1);

/// The edges that send the mouse over now.
pub(crate) fn edges() -> Arc<Edges> {
    AROUND.edges()
}

/// How far a move to (`x`, `y`) is from the nearest edge that sends the mouse
/// over. Every move of the mouse waits for this: it compares with a copy of the
/// list, and nothing is asked of the system.
pub(crate) fn from_nearest_edge(x: i32, y: i32) -> i32 {
    with_edges(|edges| edges.nearest(x, y))
}

/// Where the cursor has to be held for this move to count as a push
/// ([`Edges::held_at`]).
#[cfg(windows)]
pub(crate) fn held_at(from: (i32, i32), x: i32, y: i32) -> Option<(i32, i32)> {
    with_edges(|edges| edges.held_at(from, x, y, super::EDGE_IN_USE.load(Ordering::Acquire)))
}

/// Asks this thread's copy of the list, taken again when it's old.
fn with_edges<T>(ask: impl FnOnce(&Edges) -> T) -> T {
    thread_local! {
        static COPY: std::cell::RefCell<(u32, Arc<Edges>)> = std::cell::RefCell::default();
    }
    COPY.with_borrow_mut(|(of, copy)| {
        let now = AROUND.changes();
        if *of != now {
            (*of, *copy) = (now, edges());
        }
        ask(copy)
    })
}

/// Whether a device is around the monitors, and on (the edge-drop worker runs for it).
pub(crate) fn is_configured() -> bool {
    AROUND.places().iter().any(|place| place.on)
}

/// The devices around the monitors, connected or not.
pub fn beside() -> Vec<DeviceId> {
    AROUND.places().iter().filter(|place| place.on).map(|place| place.device).collect()
}

/// The monitors as they are now, and which the user left out.
pub fn monitors() -> Vec<Monitor> {
    let out = crate::settings::beside_left_out();
    let mut monitors = hooks::os().monitors();
    monitors.iter_mut().for_each(|monitor| monitor.left_out = out.contains(&monitor.id));
    monitors
}

/// Keeps the mouse on this PC, bringing it back first, or lets it go over again.
/// While it stays there's no edge to push against, and no hook for one.
pub(crate) fn stay_here_changed(stays: bool) {
    if stays {
        queue(Event::StayHere);
    }
    look_again();
}

/// The shortcut that takes the mouse to a device beside the PC, or back.
#[cfg(windows)]
pub fn switch() {
    if crate::settings::mouse_stays_here() {
        crate::beside_shortcuts::tell_whether_it_stays(true);
    } else if is_configured() {
        queue(Event::Switch);
    } else {
        crate::beside_shortcuts::say_beside_is_off();
    }
}

/// Locks the phone the mouse is on and brings the mouse back. False when the
/// mouse isn't on a phone.
pub fn lock_phone_there() -> bool {
    let on = *lock(&ON);
    let on_a_phone = hooks::has_the_mouse() && on.is_some_and(|device| !is_pc(device));
    if on_a_phone {
        queue(Event::LockPhone);
    }
    on_a_phone
}

/// The edges files can be dropped at, for the phone or tablet there: it's
/// online and the mouse is on the PC. Not a PC beside this one, which has no
/// Share sheet, and not an offline phone, whose Share sheet would open whenever
/// the queued files reached it.
#[cfg(windows)]
pub(crate) fn drop_edges() -> Vec<crate::pointer_flow::Edge> {
    if hooks::has_the_mouse() || hooks::pc_has_the_mouse().is_some() {
        return Vec::new();
    }
    let edges = edges();
    edges.list.iter().copied().filter(|edge| device_is_there(edge.device) && !is_pc(edge.device)).collect()
}

/// Hands files dropped at `edge` to the flow, which sends them for the Share
/// sheet and the mouse over at (`x`, `y`). False when that phone isn't there
/// any more.
#[cfg(windows)]
pub(crate) fn queue_file_drop(edge: crate::pointer_flow::Edge, x: i32, y: i32, paths: Vec<PathBuf>) -> bool {
    drop_edges().contains(&edge)
        && !hooks::has_the_mouse()
        && lock(&EVENTS).as_ref().is_some_and(|tx| tx.send(Event::FilesDropped { edge, x, y, paths }).is_ok())
}

/// Whether the flow behind `events` is there. After a crash it isn't, and a
/// new one has to take over.
fn is_heard(events: Option<&mpsc::Sender<Event>>) -> bool {
    events.is_some_and(|tx| tx.send(Event::StillThere).is_ok())
}

/// Sets where the devices around the monitors are: starts or stops watching
/// the mouse. Setting what's already set does nothing.
pub fn configure(places: Vec<Place>) {
    /// One after the other, so the flow and the places are of the same change.
    static SETTING: Mutex<()> = Mutex::new(());
    {
        let _one = lock(&SETTING);
        let (count, on) = (places.len(), places.iter().any(|place| place.on));
        if !AROUND.set(places) {
            return;
        }
        let mut events = lock(&EVENTS);
        if on && !is_heard(events.as_ref()) {
            let (tx, rx) = mpsc::channel();
            *events = Some(tx.clone());
            std::thread::Builder::new()
                .name("pointer-flow".into())
                .spawn(move || Flow::new(hooks::os(), tx).run(rx))
                .ok();
        } else if !on && let Some(tx) = events.take() {
            // The flow ends, giving the mouse back.
            let _ = tx.send(Event::Stop);
        }
        drop(events);
        // A new flow has to hear of the edges, the same or not.
        if on {
            AROUND.forget_edges();
        }
        tracing::debug!(places = count, on, "the devices around the monitors changed");
    }
    refresh();
    #[cfg(windows)]
    crate::platform::edge_drop::pointer_target_changed();
}

/// Works out the edges again, and has the hooks in while there are any, and
/// only then: every move of the mouse waits for them, in games too. Blocks a moment.
fn refresh() {
    AROUND.work_out(
        |places| {
            if crate::settings::mouse_stays_here() {
                return Edges::default();
            }
            // Nobody there: the system isn't asked.
            let there = places.iter().any(|place| place.on && device_is_there(place.device));
            let monitors = if there { monitors() } else { Vec::new() };
            if there && hooks::os().monitors_unknown() {
                look_until_known();
            }
            Edges::of(places, &monitors, device_is_there).with_zones(crate::settings::beside_edge_zone)
        },
        |now| {
            tracing::debug!(wanted = !now.list.is_empty(), "the edges that send the mouse over changed");
            queue(Event::Edges(now));
        },
        |wanted| {
            let mut running = lock(&HOOKS);
            if wanted && running.is_none() {
                *running = hooks::start_hooks();
                tracing::debug!(
                    hooks = running.is_some(),
                    "watching the mouse for the devices beside the PC"
                );
            } else if !wanted && let Some(hooks) = running.take() {
                hooks::stop_hooks(hooks);
                tracing::debug!("not watching the mouse any more");
            }
            #[cfg(target_os = "macos")]
            if running.is_none()
                && !crate::settings::mouse_stays_here()
                && somebody_is_there(&AROUND.places(), device_is_there)
            {
                try_again_later();
            }
        },
    );
}

/// The system doesn't say which monitor is which while it asks for permission
/// (UAC), which it does for two minutes at most: one could be another by then.
/// After the lock screen [`screens_changed`] looks again.
fn look_until_known() {
    static LOOKING: AtomicBool = AtomicBool::new(false);
    if LOOKING.swap(true, Ordering::AcqRel) {
        return;
    }
    nectarlink_core::threads::spawn("pointer-hooks-later", || {
        for wait in [1, 2, 4, 8, 16, 32, 64] {
            std::thread::sleep(Duration::from_secs(wait));
            refresh();
            show_monitors();
            if !hooks::os().monitors_unknown() {
                break;
            }
        }
        LOOKING.store(false, Ordering::Release);
    });
}

/// Whether one of the devices around the monitors could take the mouse.
#[cfg(any(target_os = "macos", test))]
fn somebody_is_there(places: &[Place], is_there: impl Fn(DeviceId) -> bool) -> bool {
    places.iter().any(|place| place.on && is_there(place.device))
}

/// Looks again until the hooks run, for as long as a device is there. macOS may not allow them
/// yet, with the user on the way to System Settings. Or there was no edge: its displays were
/// asleep as the device connected, or the one it sits at wasn't plugged in. While the hooks don't
/// run nobody here hears that the displays changed.
#[cfg(target_os = "macos")]
fn try_again_later() {
    static WAITING: AtomicBool = AtomicBool::new(false);
    if WAITING.swap(true, Ordering::AcqRel) {
        return;
    }
    nectarlink_core::threads::spawn("pointer-hooks-later", || {
        std::thread::sleep(Duration::from_secs(5));
        WAITING.store(false, Ordering::Release);
        refresh();
    });
}

/// [`refresh`], not on this thread: it may be one that others wait for.
pub(crate) fn look_again() {
    nectarlink_core::threads::spawn("pointer-hooks-sync", refresh);
}

/// The system says a monitor was plugged in, removed, moved or scaled, or the
/// computer was unlocked: only then does Windows say again which is which.
pub fn screens_changed() {
    let on = is_configured();
    nectarlink_core::threads::spawn("pointer-hooks-sync", move || {
        #[cfg(windows)]
        crate::platform::displays::remember_labels();
        // Some monitors take a few seconds to be in place, without another word.
        for wait in [Duration::ZERO, SETTLE, SETTLE * 3] {
            std::thread::sleep(wait);
            if on {
                refresh();
            }
            show_monitors();
        }
    });
}

/// The page that shows the monitors has them as they are now, if it's open.
fn show_monitors() {
    crate::bridge::prefs::read_beside_layout();
}

/// Windows was locked: the mouse comes back, or what's typed first after
/// unlocking would go to the phone.
#[cfg(windows)]
pub fn session_locked() {
    queue(Event::Locked);
}

/// Core events: a device going away gives the mouse back and resets whether
/// it can report its pointer position.
pub fn on_event(event: &nectarlink_core::NodeEvent) {
    use nectarlink_core::{LinkState, NodeEvent};
    let (device, online) = match event {
        NodeEvent::LinkChanged { device, link } => (device, matches!(link, LinkState::Online { .. })),
        NodeEvent::DeviceRemoved(device) => (device, false),
        _ => return,
    };
    if !AROUND.places().iter().any(|place| place.device == *device) {
        return;
    }
    if !online {
        queue(Event::Gone(*device));
    } else if let Some((now, carried)) =
        crate::core_host::node().and_then(|node| node.session_carried_on(device))
    {
        // Said for a new round trip too: the flow tells whether it's another session.
        queue(Event::Session(*device, now, carried));
    }
    // Not on the thread every event waits for. It finds out itself whether
    // there's anything to do.
    look_again();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pointer_flow::Side;

    #[test]
    fn the_mac_goes_on_looking_only_for_a_device_that_is_there() {
        let (here, away) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let place = |device, on| Place { device, side: Side::Left, monitor: None, on };
        let is_there = |device: DeviceId| device == here;
        assert!(somebody_is_there(&[place(away, true), place(here, true)], is_there));
        assert!(!somebody_is_there(&[place(away, true), place(here, false)], is_there));
        assert!(!somebody_is_there(&[], is_there));
    }

    #[test]
    fn a_flow_that_crashed_isnt_heard_any_more() {
        assert!(!is_heard(None));
        let (tx, rx) = mpsc::channel();
        assert!(is_heard(Some(&tx)));
        drop(rx);
        assert!(!is_heard(Some(&tx)));
    }
}
