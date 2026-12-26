// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// The user turned the phones' sound off on this PC (until turned on).
static MUTED: AtomicBool = AtomicBool::new(false);

pub fn muted() -> bool {
    MUTED.load(Ordering::Relaxed)
}

pub fn set_muted(muted: bool) {
    MUTED.store(muted, Ordering::Relaxed);
    core_host::host().hub.changed(Changes::MIRROR);
    // Muted here, it plays on the phone instead (#178).
    let Some(node) = core_host::node() else { return };
    let phones: HashSet<DeviceId> = windows()
        .into_iter()
        .filter(|(window, _)| window.session == MIRROR_SCREEN)
        .map(|(window, _)| window.device)
        .collect();
    core_host::spawn(async move {
        for phone in phones {
            if let Err(e) = node.mirror_sound(phone, !muted).await {
                tracing::debug!(device = %phone.short(), error = %e, "can't move the phone's sound");
            }
        }
    });
}

/// Whether `device`'s sound is coming in.
pub fn has_sound(device: &DeviceId) -> bool {
    state(|s| s.sound.contains(device))
}

/// A phone whose sound is coming in with its screen, if any.
pub fn sound_device() -> Option<DeviceId> {
    state(|s| s.sound.iter().next().copied())
}

pub(super) fn set_sound(device: DeviceId, on: bool) {
    state(|s| if on { s.sound.insert(device) } else { s.sound.remove(&device) });
    core_host::host().hub.changed(Changes::MIRROR);
}
