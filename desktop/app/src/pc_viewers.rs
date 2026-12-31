// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Another PC that asks to see this PC's screen, or sees it
//! (docs/protocol/mirror.md §9): what differs from a phone. A question it gave
//! up on goes away here. Like a phone, it waits for the answer to its question, so
//! a no reaches it. The capture itself is `pc_mirror`, for both.

use cxx_qt_lib::QString;
use nectarlink_core::{DeviceId, MIRROR_NOTICE_PC_REFUSED, MIRROR_SCREEN, NodeEvent, PC_SCREEN_TOGGLE};

use crate::{
    core_host,
    state::{AskKind, Changes},
};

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

/// Tells `device` that this PC's user didn't let it see the screen or the webcam: what
/// waits for it there says so. A phone from before 0.1.9 doesn't know this and drops it.
pub fn refused(device: DeviceId) {
    let Some(node) = core_host::node() else { return };
    let run = node.mirror_given(device, MIRROR_SCREEN);
    core_host::spawn(async move {
        if let Err(e) = node.mirror_notice_run(device, MIRROR_SCREEN, MIRROR_NOTICE_PC_REFUSED, run).await {
            tracing::debug!(peer = %device.short(), error = %e, "couldn't tell the other device the answer");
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

/// A phone stopped what it asked for with number `run`, and before that: nobody waits for an answer
/// to it any more, and the question goes. A newer one stays. One that only turned comes back
/// without a stop. A PC's goes in [`on_event`].
pub fn took_back(device: DeviceId, run: u64) {
    if !is_pc(&device) {
        take_away(device, run);
    }
}

fn take_away(device: DeviceId, run: u64) {
    core_host::host().hub.update(|s| {
        let gone = s.asks.withdraw_up_to(device, run, std::time::Instant::now());
        if gone { Changes::REMOTE } else { Changes::NONE }
    });
}

/// Whether this PC is unlocked with its own user in front, for certain: a yes given
/// for once is only worth something while the one who gave it can still be the one here.
pub fn someone_is_here() -> bool {
    #[cfg(target_os = "linux")]
    if !crate::platform::tells_its_lock() || crate::platform::session_in_front() != Some(true) {
        return false;
    }
    crate::platform::session_lock_state() == Some(false) && !crate::platform::session_locked()
}

/// Follows what other devices ask. After `pc_mirror`, which puts the question up.
pub fn on_event(event: &NodeEvent) {
    match event {
        // Not put up: it was turned down a moment ago, or too much waits.
        NodeEvent::PcMirrorRequested { device, options } => {
            // Its stop comes another way and may have been quicker than the question.
            let over = |run| {
                core_host::node().is_some_and(|node| node.mirror_run_is_over(*device, MIRROR_SCREEN, run))
            };
            if let Some(run) = options.run.filter(|run| over(*run)) {
                return take_away(*device, run);
            }
            let kind = if options.camera { AskKind::Webcam } else { AskKind::Screen };
            if !core_host::host().hub.read(|s| s.asks.waits(*device, kind)) {
                refused(*device);
            }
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

    #[test]
    fn the_question_mentions_control_only_where_there_is_some() {
        assert_eq!(in_question(false, false), "");
        assert_eq!(in_question(false, true), "", "allowed over the edge, but this window can't");
        assert_eq!(in_question(true, false), "ask");
        assert_eq!(in_question(true, true), "on");
    }
}
