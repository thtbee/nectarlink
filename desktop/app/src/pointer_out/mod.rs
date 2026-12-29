// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! This computer's mouse and keyboard on a device beside it (#107, D432).
//!
//! `flow` decides where the mouse is and what everything it does means there,
//! `send` sends it, and `beside` knows who's beside the PC and turns the hooks
//! on and off. The system's part, taking the mouse and keyboard, is
//! `platform::pointer_hooks`, which gives the flow an [`Os`]. The arithmetic is
//! `pointer_flow`.

// Built everywhere for its tests; only the systems with hooks use it.
#![cfg_attr(not(windows), allow(dead_code))]

use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};

use nectarlink_core::{DeviceId, PointerScreen};

use crate::pointer_flow::{Answer, AtEdge, Bounds, Edge, Edges, Monitor, MouseOwner, Stroke, Typed};

mod around;
#[cfg(windows)]
mod beside;
mod flow;
mod send;
#[cfg(test)]
mod tests;

#[cfg(windows)]
pub use beside::*;
#[cfg(all(test, windows))]
pub(crate) use flow::Mods;

/// What the hooks saw, and what came back from the phone.
pub(crate) enum Event {
    /// The PC's mouse moved (while it's on the PC), at `ms` (hook clock).
    Moved(i32, i32, u32, bool),
    /// A mouse button went down while the mouse is on the PC.
    Pressed,
    /// A shell drop accepted at the edge that faces the phone.
    FilesDropped {
        edge: Edge,
        x: i32,
        y: i32,
        paths: Vec<PathBuf>,
    },
    /// The mouse moved by this much while on the phone (the cursor stays
    /// put), at this time (ms, the hook's clock).
    Delta(i32, i32, u32),
    /// Bits: 1 left, 2 right, 4 middle.
    Button(u8, bool),
    Wheel(i8),
    /// The mouse's back button: Back on the phone.
    BackButton,
    Key {
        code: u16,
        scan: u16,
        /// Its scan code comes after an `E0`.
        extended: bool,
        down: bool,
    },
    /// The phone's answer to the handoff with this number.
    Entered(u32, DeviceId, Result<PointerScreen, String>),
    /// The device didn't answer in time during the handoff with this number.
    NoAnswer(u32, DeviceId),
    /// What the phone said about where its pointer is, asked during the
    /// handoff with this number.
    Where(u32, Answer),
    /// The device stopped taking it: a send failed during the handoff with
    /// this number.
    Lost(u32),
    /// This device went offline.
    Gone(DeviceId),
    /// This device is connected through the session with this number.
    Session(DeviceId, u64),
    /// The edges that send the mouse over changed: a device came, went or was
    /// moved, or a monitor was.
    Edges(Arc<Edges>),
    /// Windows was locked.
    Locked,
    /// A shortcut was pressed over there: Win, if it's part of it, isn't on its
    /// own and doesn't open Start.
    Fired,
    /// The shortcut that takes the mouse to the phone, or back (#1411).
    Switch,
    /// A phone moves or clicks this PC's mouse, or types here, while it's over there.
    Wanted,
    /// The shortcut that locks the phone, while the mouse is on it (#1633).
    LockPhone,
    /// Asks nothing: whether there's a flow to hear it.
    StillThere,
    Stop,
}

static EVENTS: Mutex<Option<mpsc::Sender<Event>>> = Mutex::new(None);
/// The device the mouse is on.
static ON: Mutex<Option<DeviceId>> = Mutex::new(None);

/// Tells the flow, if there is one.
pub(crate) fn queue(event: Event) {
    if let Some(tx) = lock(&EVENTS).as_ref() {
        let _ = tx.send(event);
    }
}

/// How long input for this PC waits for its own mouse to be back.
const BACK_WITHIN: std::time::Duration = std::time::Duration::from_millis(250);

/// Before what a phone does with this PC's mouse and keyboard. While they're on another
/// device, that takes everything the hooks see, made by NectarLink too: they come back first.
pub(crate) fn bring_back() {
    if lock(&ON).is_none() {
        return;
    }
    queue(Event::Wanted);
    let asked = std::time::Instant::now();
    while lock(&ON).is_some() && asked.elapsed() < BACK_WITHIN {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Has the hooks' events go to `to`, as a flow would, or nowhere.
#[cfg(all(test, windows))]
pub(crate) fn listen(to: Option<mpsc::Sender<Event>>) {
    *lock(&EVENTS) = to;
}

/// Whether `device` is there to take the mouse.
fn device_is_there(device: DeviceId) -> bool {
    use nectarlink_core::LinkState;
    crate::core_host::try_host().is_some_and(|host| {
        host.hub
            .read(|s| s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. })))
    })
}

/// Why the mouse stays, for the user to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stays {
    /// The device a shortcut asked for isn't connected, or its edge isn't there.
    NotThere,
    /// Another computer's mouse is on this one.
    Guest,
    /// It shows this PC's screen.
    ShowsThisPc,
}

/// What only the system can tell or do. Everything is in the pixels its hooks
/// see, and the clock is theirs.
pub(crate) trait Os {
    /// Called once on the flow's own thread, before anything else.
    fn start_thread(&self) {}
    fn now_ms(&self) -> u32;
    fn cursor(&self) -> Option<(i32, i32)>;
    /// The monitors, the main one first. Not at every move: it can take a moment.
    fn monitors(&self) -> Vec<Monitor>;
    /// Whether the system didn't say which one is which the last time.
    fn monitors_unknown(&self) -> bool {
        false
    }
    /// Where they are, quicker, in the same order.
    fn screens(&self) -> Vec<Bounds>;
    /// What's at `edge`, a top or bottom one, at the column `x`, that a push
    /// against it could be for (#1450).
    fn at_the_edge(&self, edge: &Edge, x: i32) -> AtEdge;
    /// Whether a mouse button is held.
    fn buttons_held(&self) -> bool;
    /// Why the mouse should stay here though it's pushed against the edge, or
    /// `None` when it may go.
    fn has_the_mouse(&self) -> Option<&'static str>;

    /// Has the keyboard watched too, or not any more.
    fn watch_keys(&self, on: bool);
    /// The modifiers down, as `MOD_*` bits.
    fn mods(&self) -> u32;
    fn right_alt_held(&self) -> bool;
    fn caps_on(&self) -> bool;
    /// The keyboard layout of the window being typed into, as the system numbers it.
    fn layout(&self) -> isize;
    /// What the last of `strokes` types on `layout`, pressed after the others.
    fn typed_on(&self, layout: isize, strokes: &[Stroke]) -> Typed;
    /// The text on the clipboard, if that's what's there.
    fn clipboard(&self) -> Option<String>;

    /// Works out the edges again: the monitors aren't where they were.
    fn look_again(&self);
    /// Sends files dropped at an edge, for the Share sheet there.
    fn share(&self, _device: DeviceId, _paths: Vec<PathBuf>) {}
    /// Whose mouse is where.
    fn owner(&self) -> &MouseOwner {
        &crate::pointer_in::OWNER
    }

    /// Why `device` doesn't take the mouse while it shows this PC's screen, or `None`.
    fn looks_at_this_pc(&self, device: DeviceId) -> Option<&'static str> {
        flow::looks_at_this_pc(device)
    }

    /// Tells the user that the mouse can't go over to `device`.
    fn say_it_stays(&self, device: DeviceId, why: Stays) {
        match why {
            Stays::NotThere => crate::beside_shortcuts::say_not_there(device_is_there(device)),
            Stays::Guest => crate::beside_shortcuts::tell_another_mouse_is_here(device),
            Stays::ShowsThisPc => crate::beside_shortcuts::say_it_shows_this_pc(device),
        }
    }

    /// The number of the session `device` is connected through.
    fn session(&self, device: DeviceId) -> Option<u64> {
        crate::core_host::node().and_then(|node| node.session_epoch(&device))
    }
    /// Asks a device to show its pointer: [`Event::Entered`] has the answer.
    fn ask(&self, ask: send::Enter, events: mpsc::Sender<Event>) {
        send::enter(ask, events);
    }
    /// What goes to `device` during this handoff.
    fn way_to(&self, device: DeviceId, handoff: u32) -> tokio::sync::mpsc::UnboundedSender<send::Out> {
        send::sender(device, handoff)
    }

    /// Takes the mouse and keyboard: nothing here sees them until
    /// [`Os::give_back`]. Where on `screen` the cursor is held: moves are
    /// measured from there.
    fn hold(&self, screen: Bounds) -> (i32, i32);
    /// Puts the cursor back where it's held, if it isn't there: how far off it was.
    fn hold_again(&self) -> Option<(i32, i32)>;
    /// Gives them back, with the cursor at `at`.
    fn give_back(&self, at: (i32, i32));
    /// Gives them back as they are, if they're held: whether they were.
    fn let_go(&self) -> bool;
}
