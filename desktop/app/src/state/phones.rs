// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which phone something goes to that nobody named one for.

use super::*;

impl DeviceView {
    pub fn is_online(&self) -> bool {
        matches!(self.link, LinkState::Online { .. })
    }
}

/// The phone or tablet to use: `preferred` while it's connected, else the first
/// connected one, else `preferred`, else the first one paired. Another PC is
/// never it: a PC has no camera to lend and nowhere to play this one's sound.
pub fn phone_to_use(devices: &[DeviceView], preferred: Option<DeviceId>) -> Option<&DeviceView> {
    phone_to_use_for(devices, preferred, |_| true)
}

/// [`phone_to_use`] among the phones that `can` do what it's for.
pub fn phone_to_use_for(
    devices: &[DeviceView],
    preferred: Option<DeviceId>,
    can: impl Fn(&DeviceView) -> bool,
) -> Option<&DeviceView> {
    let phones = || devices.iter().filter(|d| !d.is_pc() && can(d));
    let preferred = preferred.and_then(|id| phones().find(|d| d.id == id));
    preferred
        .filter(|d| d.is_online())
        .or_else(|| phones().find(|d| d.is_online()))
        .or(preferred)
        .or_else(|| phones().next())
}
