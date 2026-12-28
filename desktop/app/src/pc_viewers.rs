// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Another PC that asks to see this PC's screen, or sees it
//! (docs/protocol/mirror.md §9): what differs from a phone. It waits for the
//! answer to its question, so a no reaches it, and a question it gave up on
//! goes away here. The capture itself is `pc_mirror`, for both.

use std::time::Duration;

use cxx_qt_lib::QString;
use nectarlink_core::{
    DeviceId, LinkState, MIRROR_NOTICE_PC_REFUSED, MIRROR_SCREEN, NodeEvent, PC_SCREEN_TOGGLE,
};

use crate::{core_host, state::AskKind};

/// Whether a PC that sees this one's screen can use its mouse and keyboard
/// from that window yet. Until then the question and the sign say nothing
/// about it, whatever `remote_input` allows it over the screen's edge.
pub const CONTROL: bool = false;

/// Whether `device` is a PC, not a phone or tablet.
pub fn is_pc(device: &DeviceId) -> bool {
    core_host::host().hub.read(|s| s.device(device).is_some_and(|d| d.is_pc()))
}

/// What the question says about the mouse and keyboard: nothing (""), a
/// switch for them ("ask"), or that `device` may use them already ("on").
pub fn control_in_question(device: &DeviceId) -> &'static str {
    in_question(CONTROL, core_host::node().is_some_and(|node| node.control_allowed(*device)))
}

fn in_question(offered: bool, allowed: bool) -> &'static str {
    match (offered, allowed) {
        (false, _) => "",
        (true, false) => "ask",
        (true, true) => "on",
    }
}

/// Tells `device`, if it's a PC, that this PC's user didn't let it see the
/// screen: its window stops waiting. A phone keeps asking by itself.
pub fn refused(device: DeviceId) {
    if !is_pc(&device) {
        return;
    }
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.mirror_notice(device, MIRROR_SCREEN, MIRROR_NOTICE_PC_REFUSED).await {
            tracing::debug!(peer = %device.short(), error = %e, "couldn't tell the other PC the answer");
        }
    });
}

/// Lets the PC that asked see this one's screen, for this view or from now
/// on (`always`), and use its mouse and keyboard as long (`control`). The
/// one-time yes counts at once, before a switch is written.
pub fn allow(device: DeviceId, always: bool, control: bool) {
    let Some(node) = core_host::node() else { return };
    node.set_pc_mirror_session_allowed(device, true);
    let mut switches = Vec::new();
    if always {
        switches.push(PC_SCREEN_TOGGLE);
    }
    if control && CONTROL {
        node.set_pc_control_session_allowed(device, true);
        if always {
            switches.push("remote_input");
        }
    }
    for name in switches {
        let id = QString::from(&device.to_string());
        crate::bridge::app::set_device_switch(&id, &QString::from(name), true);
    }
}

/// Whether this PC is unlocked, for certain: a yes given for once is only worth
/// something while the one who gave it can still be the one here.
pub fn someone_is_here() -> bool {
    crate::platform::session_lock_state() == Some(false) && !crate::platform::session_locked()
}

/// How often [`forget_once_away`] looks.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// While a monitor's connection is lost (`waits`), forgets its one-time yes as
/// soon as nobody is `here`: locked, or with another user signed in, it doesn't
/// come back by itself, also not once the PC is unlocked again.
async fn forget_once_away(
    every: Duration,
    waits: impl Fn() -> bool,
    here: impl Fn() -> bool,
    forget: impl FnOnce(),
) {
    while waits() {
        if !here() {
            return forget();
        }
        tokio::time::sleep(every).await;
    }
}

/// Follows what other PCs ask. After `pc_mirror`, which puts the question up.
pub fn on_event(event: &NodeEvent) {
    match event {
        // Not put up: it was turned down a moment ago, or too much waits.
        NodeEvent::PcMirrorRequested { device, options } if !options.camera => {
            if is_pc(device) && !core_host::host().hub.read(|s| s.asks.waits(*device, AskKind::Screen)) {
                refused(*device);
            }
        }
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } => {
            let device = *device;
            let Some(node) = core_host::node().filter(|node| node.monitor_is_lost(device)) else { return };
            core_host::spawn(async move {
                let waits = || node.monitor_is_lost(device);
                let forget = || {
                    tracing::info!(peer = %device.short(), "nobody is here: a lost monitor has to ask again");
                    node.forget_lost_monitor(device);
                };
                forget_once_away(LOOK_EVERY, waits, someone_is_here, forget).await;
            });
        }
        // It closed its window before anyone answered.
        NodeEvent::Mirroring { device, session: MIRROR_SCREEN, on: false } if is_pc(device) => {
            core_host::host().hub.update(|s| s.ask_given_up(*device, AskKind::Screen));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Locked and unlocked again while the monitor is away: that yes is gone.
    #[test]
    fn a_lost_monitor_is_forgotten_once_the_pc_is_locked() {
        use std::cell::Cell;
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let every = Duration::from_millis(1);
        let (looks, forgotten) = (Cell::new(0), Cell::new(false));
        let here = || {
            looks.set(looks.get() + 1);
            looks.get() != 3
        };
        runtime.block_on(forget_once_away(every, || !forgotten.get(), here, || forgotten.set(true)));
        assert!(forgotten.get());
        assert_eq!(looks.get(), 3, "at the look that found it locked");
        // Back in time, or its time is over: nothing is taken from it.
        let (left, forgotten) = (Cell::new(3), Cell::new(false));
        let waits = || {
            left.set(left.get() - 1);
            left.get() > 0
        };
        runtime.block_on(forget_once_away(every, waits, || true, || forgotten.set(true)));
        assert!(!forgotten.get());
    }

    #[test]
    fn the_question_mentions_control_only_where_there_is_some() {
        assert_eq!(in_question(false, false), "");
        assert_eq!(in_question(false, true), "", "allowed over the edge, but this window can't");
        assert_eq!(in_question(true, false), "ask");
        assert_eq!(in_question(true, true), "on");
    }
}
