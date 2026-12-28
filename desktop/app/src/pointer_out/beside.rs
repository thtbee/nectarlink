// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Who is beside the PC, and the hooks: in only while that device is there.

use std::path::PathBuf;
use std::sync::{Mutex, mpsc};

use nectarlink_core::DeviceId;

use super::{
    EVENTS, Event, device_is_there,
    flow::{Flow, is_pc},
    lock, queue,
};
use crate::{platform::pointer_hooks as hooks, pointer_flow::Side};

/// Which phone is beside the PC, and on which side.
static TARGET: Mutex<Option<(DeviceId, Side)>> = Mutex::new(None);
/// The hooks while they run, to stop them. Held while they start.
static HOOKS: Mutex<Option<hooks::Running>> = Mutex::new(None);

/// Whether a phone is set beside the PC (the edge-drop worker runs for it).
pub(crate) fn is_configured() -> bool {
    lock(&TARGET).is_some()
}

/// The device beside the PC, connected or not.
pub fn beside() -> Option<DeviceId> {
    lock(&TARGET).map(|(device, _)| device)
}

/// The shortcut that takes the mouse to the device beside the PC, or back.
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
    let on_a_phone = hooks::has_the_mouse() && beside().is_some_and(|device| !is_pc(device));
    if on_a_phone {
        queue(Event::LockPhone);
    }
    on_a_phone
}

/// The phone or tablet beside the PC, while files dropped at its edge can
/// go to it: it's online and the mouse is on the PC. Not a PC beside this
/// one, which has no Share sheet, and not an offline phone, whose Share
/// sheet would open whenever the queued files reached it.
pub(crate) fn phone_drop_target() -> Option<(DeviceId, Side)> {
    let target = (*lock(&TARGET))?;
    if hooks::has_the_mouse() || hooks::pc_has_the_mouse().is_some() {
        return None;
    }
    use nectarlink_core::{DeviceKind, LinkState};
    crate::core_host::try_host()?
        .hub
        .read(|s| {
            s.devices.iter().any(|d| {
                d.id == target.0
                    && matches!(d.info.kind, DeviceKind::Phone | DeviceKind::Tablet)
                    && matches!(d.link, LinkState::Online { .. })
            })
        })
        .then_some(target)
}

/// Hands files dropped at the phone's edge to the flow for `target`, which
/// sends them for the Share sheet and the mouse over at (`x`, `y`). False
/// when that phone isn't beside the PC any more.
pub(crate) fn queue_file_drop(target: (DeviceId, Side), x: i32, y: i32, paths: Vec<PathBuf>) -> bool {
    if phone_drop_target() != Some(target) {
        return false;
    }
    // Hold TARGET until the event reaches its flow. configure() changes
    // TARGET and EVENTS under the same lock, in that order.
    let current = lock(&TARGET);
    *current == Some(target)
        && !hooks::has_the_mouse()
        && lock(&EVENTS).as_ref().is_some_and(|tx| tx.send(Event::FilesDropped { x, y, paths }).is_ok())
}

/// Sets which phone sits beside the PC, and on which side, or none: starts
/// or stops watching the mouse. Setting what's already set does nothing.
pub fn configure(target: Option<(DeviceId, Side)>) {
    let mut current = lock(&TARGET);
    if *current == target {
        return;
    }
    *current = target;
    hooks::facing(target.map(|(_, side)| side));
    // The flow for the old phone or side ends, giving the mouse back.
    queue(Event::Stop);
    match target {
        None => {
            *lock(&EVENTS) = None;
            tracing::debug!("not watching the mouse for a phone");
        }
        Some((device, side)) => {
            let (tx, rx) = mpsc::channel();
            *lock(&EVENTS) = Some(tx.clone());
            std::thread::Builder::new()
                .name("pointer-flow".into())
                .spawn(move || Flow::new(device, side, hooks::os(), tx).run(rx))
                .ok();
            tracing::debug!(phone = %device.short(), ?side, "a phone is beside the PC");
        }
    }
    drop(current);
    sync_hooks();
    crate::platform::edge_drop::pointer_target_changed();
}

/// Whether the phone beside the PC is there to take the mouse.
fn phone_is_there() -> bool {
    let target = *lock(&TARGET);
    target.is_some_and(|(device, _)| device_is_there(device))
}

/// Has the hooks in while the phone beside the PC is connected, and only then:
/// every move of the mouse waits for them, in games too. Blocks a moment.
fn sync_hooks() {
    let mut running = lock(&HOOKS);
    // Asked with the lock held, so the last change always counts.
    match (phone_is_there(), *running) {
        (true, None) => {
            *running = hooks::start_hooks();
            tracing::debug!(hooks = running.is_some(), "watching the mouse for the phone beside the PC");
        }
        (false, Some(thread)) => {
            *running = None;
            hooks::stop_hooks(thread);
            tracing::debug!("not watching the mouse any more");
        }
        _ => {}
    }
}

/// Windows was locked: the mouse comes back, or what's typed first after
/// unlocking would go to the phone.
pub fn session_locked() {
    queue(Event::Locked);
}

/// Core events: the phone going away gives the mouse back and resets whether
/// it can report its pointer position.
pub fn on_event(event: &nectarlink_core::NodeEvent) {
    use nectarlink_core::{LinkState, NodeEvent};
    let (device, online) = match event {
        NodeEvent::LinkChanged { device, link } => (device, matches!(link, LinkState::Online { .. })),
        NodeEvent::DeviceRemoved(device) => (device, false),
        _ => return,
    };
    if !lock(&TARGET).is_some_and(|(d, _)| d == *device) {
        return;
    }
    if !online {
        queue(Event::Lost(None));
    }
    // Not on the thread every event waits for. It finds out itself whether
    // there's anything to do.
    nectarlink_core::threads::spawn("pointer-hooks-sync", sync_hooks);
}
