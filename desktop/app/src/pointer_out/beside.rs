// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Who is around the monitors, and the hooks: in only while one of them can
//! take the mouse.

use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering},
    mpsc,
};
use std::time::Duration;

use nectarlink_core::DeviceId;

use super::{
    EVENTS, Event, ON, Os, device_is_there,
    flow::{Flow, is_pc},
    lock, queue,
};
use crate::{
    platform::pointer_hooks as hooks,
    pointer_flow::{Edge, Edges, Monitor, Place},
};

/// The devices around the monitors. Held while [`EDGES`] is worked out, so the
/// last change always counts.
static PLACES: Mutex<Vec<Place>> = Mutex::new(Vec::new());
/// The edges that send the mouse over now, worked out from them.
static EDGES: Mutex<Option<Arc<Edges>>> = Mutex::new(None);
/// Counts their changes, for the hook to know its copy is old.
static CHANGES: AtomicU32 = AtomicU32::new(0);
/// The hooks while they run, to stop them. Held while they start.
static HOOKS: Mutex<Option<hooks::Running>> = Mutex::new(None);

/// How long the system may take to have the monitors in place after it says
/// they changed.
const SETTLE: Duration = Duration::from_secs(1);

/// The edges that send the mouse over now.
fn edges() -> Arc<Edges> {
    lock(&EDGES).clone().unwrap_or_default()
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
    with_edges(|edges| edges.held_at(from, x, y))
}

/// Asks this thread's copy of the list, taken again when it's old.
fn with_edges<T>(ask: impl FnOnce(&Edges) -> T) -> T {
    thread_local! {
        static COPY: std::cell::RefCell<(u32, Arc<Edges>)> = std::cell::RefCell::default();
    }
    COPY.with_borrow_mut(|(of, copy)| {
        let now = CHANGES.load(Ordering::Acquire);
        if *of != now {
            (*of, *copy) = (now, edges());
        }
        ask(copy)
    })
}

/// Whether a device is around the monitors, and on (the edge-drop worker runs for it).
pub(crate) fn is_configured() -> bool {
    lock(&PLACES).iter().any(|place| place.on)
}

/// The devices around the monitors, connected or not.
pub fn beside() -> Vec<DeviceId> {
    lock(&PLACES).iter().filter(|place| place.on).map(|place| place.device).collect()
}

/// The monitors as they are now, and which the user left out.
pub fn monitors() -> Vec<Monitor> {
    let out = crate::settings::beside_left_out();
    let mut monitors = hooks::os().monitors();
    monitors.iter_mut().for_each(|monitor| monitor.left_out = out.contains(&monitor.id));
    monitors
}

/// The shortcut that takes the mouse to a device beside the PC, or back.
pub fn switch() {
    if is_configured() {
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
pub(crate) fn drop_edges() -> Vec<Edge> {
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
pub(crate) fn queue_file_drop(edge: Edge, x: i32, y: i32, paths: Vec<PathBuf>) -> bool {
    drop_edges().contains(&edge)
        && !hooks::has_the_mouse()
        && lock(&EVENTS).as_ref().is_some_and(|tx| tx.send(Event::FilesDropped { edge, x, y, paths }).is_ok())
}

/// Sets where the devices around the monitors are: starts or stops watching
/// the mouse. Setting what's already set does nothing.
pub fn configure(places: Vec<Place>) {
    {
        let mut current = lock(&PLACES);
        if *current == places {
            return;
        }
        *current = places;
        let on = current.iter().any(|place| place.on);
        let mut events = lock(&EVENTS);
        if on && events.is_none() {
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
        // A new flow has to hear of the edges, the same or not.
        if on {
            *lock(&EDGES) = None;
        }
        tracing::debug!(places = current.len(), on, "the devices around the monitors changed");
    }
    refresh();
    #[cfg(windows)]
    crate::platform::edge_drop::pointer_target_changed();
}

/// Works out the edges again, and has the hooks in while there are any, and
/// only then: every move of the mouse waits for them, in games too. Blocks a moment.
fn refresh() {
    let places = lock(&PLACES);
    let there = places.iter().any(|place| place.on && device_is_there(place.device));
    let now = if there { Edges::of(&places, &monitors(), device_is_there) } else { Edges::default() };
    let wanted = !now.list.is_empty();
    let news = {
        let mut edges = lock(&EDGES);
        let news = edges.as_deref() != Some(&now);
        if news {
            let now = Arc::new(now);
            *edges = Some(now.clone());
            CHANGES.fetch_add(1, Ordering::Release);
            queue(Event::Edges(now));
        }
        news
    };
    if news {
        tracing::debug!(wanted, "the edges that send the mouse over changed");
    }
    let mut running = lock(&HOOKS);
    match (wanted, *running) {
        (true, None) => {
            *running = hooks::start_hooks();
            tracing::debug!(hooks = running.is_some(), "watching the mouse for the devices beside the PC");
        }
        (false, Some(hooks)) => {
            *running = None;
            hooks::stop_hooks(hooks);
            tracing::debug!("not watching the mouse any more");
        }
        _ => {}
    }
}

/// [`refresh`], not on this thread: it may be one that others wait for.
pub(crate) fn look_again() {
    nectarlink_core::threads::spawn("pointer-hooks-sync", refresh);
}

/// The system says a monitor was plugged in, removed, moved or scaled.
pub fn screens_changed() {
    if is_configured() {
        nectarlink_core::threads::spawn("pointer-hooks-sync", || {
            refresh();
            std::thread::sleep(SETTLE);
            refresh();
        });
    }
}

/// The computer was locked: the mouse comes back, or what's typed first after
/// unlocking would go to the phone.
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
    if !lock(&PLACES).iter().any(|place| place.device == *device) {
        return;
    }
    if !online {
        queue(Event::Gone(*device));
    }
    // Not on the thread every event waits for. It finds out itself whether
    // there's anything to do.
    look_again();
}
