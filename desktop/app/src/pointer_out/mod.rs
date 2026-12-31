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
#![cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]

use std::path::PathBuf;
use std::sync::{
    Arc, LazyLock, Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

use nectarlink_core::{DeviceId, PointerScreen};

use crate::pointer_flow::{Answer, AtEdge, Bounds, Edge, Edges, Monitor, MouseOwner, Stroke, Typed};

mod around;
#[cfg(any(windows, target_os = "macos"))]
mod beside;
mod flow;
mod send;
#[cfg(test)]
mod tests;

#[cfg(any(windows, target_os = "macos"))]
pub use beside::*;
#[cfg(all(test, windows))]
pub(crate) use flow::Mods;

/// What the hooks saw, and what came back from the phone.
// A Mac has no shortcuts of ours, nor file drops at the edge.
#[cfg_attr(target_os = "macos", allow(dead_code))]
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
    /// What the next [`Event::Key`] types, where the system says so with the key (a Mac).
    #[cfg_attr(windows, allow(dead_code))]
    Typed(String),
    /// The hooks let go of the mouse and keyboard by themselves, for this reason.
    LetGo(&'static str),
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
    /// This device is connected through the session with this number. `true`: it took over
    /// from one that still worked, by the cable, so what was on the device is there still.
    Session(DeviceId, u64, bool),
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
    /// The mouse stays on this PC from now on ([`crate::settings::mouse_stays_here`]).
    StayHere,
    /// The shortcut that locks the phone, while the mouse is on it (#1633).
    LockPhone,
    /// Asks nothing: whether there's a flow to hear it.
    StillThere,
    Stop,
}

static EVENTS: Mutex<Option<mpsc::Sender<Event>>> = Mutex::new(None);
/// The device the mouse is on.
static ON: Mutex<Option<DeviceId>> = Mutex::new(None);
/// Whether a window or a taskbar is at the edge where the mouse is, as the flow saw it at
/// the last move there. The hook asks for it and can't look itself: Explorer has to
/// answer, and every move of the mouse waits for the hook.
static EDGE_IN_USE: AtomicBool = AtomicBool::new(false);

/// Since when the flow is at the same event ([`clock`]), 0 while it waits for one.
static AT_IT_SINCE: AtomicU32 = AtomicU32::new(0);

/// Milliseconds of a steady clock, never 0.
fn clock() -> u32 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    (START.elapsed().as_millis() as u32).max(1)
}

/// How long the flow has been at the same event: it hangs when that's long.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub(crate) fn stuck_for() -> Duration {
    match AT_IT_SINCE.load(Ordering::Acquire) {
        0 => Duration::ZERO,
        since => Duration::from_millis(clock().wrapping_sub(since).into()),
    }
}

/// As if the flow had been at the same event for `ago`, or were waiting for one.
#[cfg(all(test, windows))]
pub(crate) fn stuck_since(ago: Option<Duration>) {
    let since = ago.map_or(0, |ago| clock().wrapping_sub(ago.as_millis() as u32).max(1));
    AT_IT_SINCE.store(since, Ordering::Release);
}

/// Tells the flow, if there is one.
pub(crate) fn queue(event: Event) {
    if let Some(tx) = lock(&EVENTS).as_ref() {
        let _ = tx.send(event);
    }
}

/// How long input for this PC waits for its own mouse to be back.
const BACK_WITHIN: std::time::Duration = std::time::Duration::from_millis(250);

/// The mouse was asked back from where it is now.
static ASKED_BACK: AtomicBool = AtomicBool::new(false);
/// That took too long once: nothing else waits for it.
static GAVE_UP: AtomicBool = AtomicBool::new(false);

/// The mouse is on `device` now.
fn gone_to(device: DeviceId) {
    ASKED_BACK.store(false, Ordering::Release);
    GAVE_UP.store(false, Ordering::Release);
    *lock(&ON) = Some(device);
}

/// Whether the mouse is on `device` now.
pub(crate) fn is_on(device: DeviceId) -> bool {
    *lock(&ON) == Some(device)
}

/// Before a phone uses this PC's mouse: asks it back when it's on another device, once a
/// visit. Whether it's still there. Doesn't wait.
pub(crate) fn asked_back() -> bool {
    if lock(&ON).is_none() {
        return false;
    }
    if !ASKED_BACK.swap(true, Ordering::AcqRel) {
        queue(Event::Wanted);
    }
    true
}

/// The same, and waits for it, for what has to land where the phone means it. Not on a
/// thread a connection runs on.
pub(crate) fn bring_back() {
    if !asked_back() {
        return;
    }
    let from = std::time::Instant::now();
    while lock(&ON).is_some() && !GAVE_UP.load(Ordering::Acquire) {
        if from.elapsed() >= BACK_WITHIN {
            GAVE_UP.store(true, Ordering::Release);
        }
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
    /// The system keeps the keyboard for a password field.
    KeysKept,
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

    /// Whether that's because the system keeps the keyboard for a password field.
    fn keeps_the_keys(&self) -> bool {
        false
    }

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
            Stays::KeysKept => crate::beside_shortcuts::tell_keys_are_kept(device),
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
    /// Pre-warms an idle link when the cursor approaches an edge facing `device`.
    fn warm_link(&self, device: DeviceId) {
        send::warm(device);
    }
    /// What goes to `device` during this handoff.
    fn way_to(&self, device: DeviceId, handoff: u32) -> tokio::sync::mpsc::UnboundedSender<send::Out> {
        send::sender(device, handoff)
    }

    /// Whether the user keeps the mouse on this PC for now.
    fn stays_here(&self) -> bool {
        crate::settings::mouse_stays_here()
    }
    /// The mouse of `device` isn't on this PC any more: this one's is on `device` now.
    fn guest_leaves(&self, device: DeviceId) {
        crate::pointer_in::leave(&device);
    }

    /// Whether this is a Mac's keyboard: Command comes as Ctrl, so Ctrl+Tab switches
    /// windows, and Alt alone, which is Option, types characters too.
    fn has_mac_keys(&self) -> bool {
        false
    }
    /// Whether the Windows key is Home on a phone.
    fn win_is_home(&self) -> bool {
        true
    }

    /// Takes the mouse and keyboard: nothing here sees them until
    /// [`Os::give_back`]. Where the cursor is held, on `screen` where the system
    /// measures moves from there. `None` when the system doesn't allow it.
    fn hold(&self, screen: Bounds) -> Option<(i32, i32)>;
    /// Puts the cursor back where it's held, if it isn't there: how far off it was.
    fn hold_again(&self) -> Option<(i32, i32)>;
    /// Gives them back, with the cursor at `at`.
    fn give_back(&self, at: (i32, i32));
    /// Gives them back as they are, if they're held: whether they were.
    fn let_go(&self) -> bool;
}
