// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! This PC's switches for a device, set for QML and the other singletons,
//! and ringing a phone.

use super::*;

/// Sets one of this PC's switches for a device, as `setDeviceToggle` does,
/// for another singleton (a prompt's Allow): AppController answers with
/// `deviceToggleFailed` or the next `togglesRevision`.
pub(crate) fn set_device_switch(device: &QString, name: &QString, on: bool) {
    if let Some(qt) = controller() {
        write_device_toggle(qt, device, name, on);
    }
}

/// [`qobject::AppController::set_device_toggle`], answering on `qt`.
pub(super) fn write_device_toggle(
    qt: CxxQtThread<qobject::AppController>,
    device: &QString,
    name: &QString,
    on: bool,
) {
    let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) else { return };
    let name_str = String::from(name);
    // Turned off, control and screen sharing stop now, not after the write.
    if name_str == "remote_input" && !on {
        #[cfg(target_os = "linux")]
        crate::pc_mirror::release_screencast_pointer(&id);
        crate::remote::stop_all(id);
    }
    if name_str == node.screen_toggle(id) && !on {
        crate::pc_mirror::stop_screen_for(&id);
    }
    if name_str == nectarlink_core::PC_CAMERA_TOGGLE && !on {
        crate::pc_mirror::stop_camera_for(&id);
    }
    crate::switch_worker::run(move || {
        if let Err(e) = node.set_device_toggle(id, &name_str, on) {
            let reason = describe(&e);
            let _ = qt.queue(move |mut object| {
                object.as_mut().device_toggle_failed(
                    QString::from(&id.to_string()),
                    QString::from(&name_str),
                    QString::from(&reason),
                );
                let revision = object.toggles_revision.wrapping_add(1);
                object.as_mut().set_toggles_revision(revision);
            });
            return;
        }
        if name_str == "remote_input" && !on {
            // What it said between the switch moving and the write counted still.
            crate::held_down::not_allowed(id);
        }
        #[cfg(windows)]
        if name_str == "remote_input" && !on {
            // Cover steps accepted between the switch moving and the write.
            crate::platform::magnifier::reset_for(id);
        }
        #[cfg(windows)]
        if name_str == nectarlink_core::unlock::TOGGLE {
            qobject::AppController::unlock_toggled(qt.clone(), id, on);
        }
        if name_str == "storage" {
            crate::storage::sync();
        }
        let _ = qt.queue(move |mut object| {
            object.as_mut().device_toggle_written(id, &name_str, on);
        });
    });
}

/// Asks a paired device to ring (or stop), as Find phone does.
pub(in crate::bridge) fn ring_device(device: DeviceId, on: bool) {
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        // An iPhone whose app is closed is woken for it.
        let asleep = node.session_epoch(&device).is_none() && node.doorbell_is_set(&device);
        let rang = if on && asleep {
            crate::doorbell::wake(&node, device, true).await
        } else {
            node.ring(device, on).await
        };
        if let Err(e) = rang {
            show_message(if asleep {
                crate::doorbell::describe(device, &e)
            } else {
                describe_for(device, &e)
            });
        }
    });
}
