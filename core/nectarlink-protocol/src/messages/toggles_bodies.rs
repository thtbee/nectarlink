// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

// ---- Phone toggles (docs/protocol/toggles.md) ----

/// Capability IDs for `phone.toggles` and `phone.toggle.set`.
pub mod toggles {
    pub const READ: &str = "toggles.read";
    pub const RINGER: &str = "toggles.ringer";
    pub const VOLUME: &str = "toggles.volume";
    pub const FLASHLIGHT: &str = "toggles.flashlight";
    pub const DND: &str = "toggles.dnd";
    pub const BRIGHTNESS: &str = "toggles.brightness";
    pub const WIFI: &str = "toggles.wifi";
    pub const BLUETOOTH: &str = "toggles.bluetooth";
    /// Turns location on or off (#746). Newer phones only: a PC shows the
    /// switch only when the phone offers it.
    pub const LOCATION: &str = "toggles.location";
    /// Changes the ring, notification and alarm volumes (#1447). Newer phones only.
    pub const VOLUMES: &str = "toggles.volumes";
    /// Turns automatic brightness on or off (#1447). Newer phones only.
    pub const AUTO_BRIGHTNESS: &str = "toggles.auto_brightness";
    /// Phone advertises `PC_ACTIVE_WANT` when "Quiet while you use the PC" is on,
    /// and clears `pc_active` itself on disconnect so PCs only send transitions
    /// instead of refreshing `pc_active` every 30 s (#852).
    pub const PC_ACTIVE_OPT_IN: &str = "toggles.pc_active.opt_in";
    /// Phone wants `pc_active` updates right now ("Quiet while you use the PC" is on).
    pub const PC_ACTIVE_WANT: &str = "toggles.pc_active.want";
    pub const SHOW: &str = "toggles.show";
}

/// Toggle IDs in `phone.toggle.set`.
pub mod toggle_ids {
    pub const DND: &str = "dnd";
    pub const RINGER: &str = "ringer";
    pub const FLASHLIGHT: &str = "flashlight";
    pub const VOLUME: &str = "volume";
    pub const BRIGHTNESS: &str = "brightness";
    pub const WIFI: &str = "wifi";
    pub const BLUETOOTH: &str = "bluetooth";
    pub const LOCATION: &str = "location";
    pub const RING_VOLUME: &str = "ring_volume";
    pub const NOTIFICATION_VOLUME: &str = "notification_volume";
    pub const ALARM_VOLUME: &str = "alarm_volume";
    pub const AUTO_BRIGHTNESS: &str = "auto_brightness";
    pub const HOTSPOT: &str = "hotspot";
    pub const PC_ACTIVE: &str = "pc_active";
    pub const ALL: &[&str] = &[
        DND,
        RINGER,
        FLASHLIGHT,
        VOLUME,
        BRIGHTNESS,
        WIFI,
        BLUETOOTH,
        LOCATION,
        RING_VOLUME,
        NOTIFICATION_VOLUME,
        ALARM_VOLUME,
        AUTO_BRIGHTNESS,
        HOTSPOT,
        PC_ACTIVE,
    ];
}

/// Ringer modes for [`PhoneToggles::ringer`] and `phone.toggle.set` (`id = "ringer"`).
pub mod ringer_modes {
    pub const RING: &str = "ring";
    pub const VIBRATE: &str = "vibrate";
    pub const SILENT: &str = "silent";
}

/// Body of `phone.toggles` (`docs/protocol/toggles.md` §2.1): a phone's
/// current quick settings state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneToggles {
    pub dnd: bool,
    /// `"ring"`, `"vibrate"` or `"silent"`.
    pub ringer: String,
    /// `None` when the phone has no flash unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flashlight: Option<bool>,
    /// Media volume, `0..=100`.
    pub volume: u8,
    /// Screen brightness, `0..=100`.
    pub brightness: u8,
    pub wifi: bool,
    pub bluetooth: bool,
    /// Location is on (#746); `None` from phones that don't share it, and
    /// left out on the wire then, so older apps on either side are unaffected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<bool>,
    /// Ring volume, `0..=100` (#1447); this and the three below are `None`
    /// from phones that don't share them, and left out on the wire then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ring_volume: Option<u8>,
    /// Notification volume, `0..=100`. Many phones tie it to the ring volume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification_volume: Option<u8>,
    /// Alarm volume, `0..=100`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alarm_volume: Option<u8>,
    /// Automatic brightness is on; `None` too on a phone without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_brightness: Option<bool>,
}

impl PhoneToggles {
    pub fn is_valid(&self) -> bool {
        matches!(self.ringer.as_str(), ringer_modes::RING | ringer_modes::VIBRATE | ringer_modes::SILENT)
            && self.volume <= 100
            && self.brightness <= 100
            && [self.ring_volume, self.notification_volume, self.alarm_volume]
                .into_iter()
                .flatten()
                .all(|v| v <= 100)
    }

    /// Validates `ringer` and clamps the volumes and `brightness` to `0..=100`.
    pub fn sanitized(mut self) -> Option<Self> {
        if !matches!(self.ringer.as_str(), ringer_modes::RING | ringer_modes::VIBRATE | ringer_modes::SILENT)
        {
            return None;
        }
        self.volume = self.volume.min(100);
        self.brightness = self.brightness.min(100);
        for level in [&mut self.ring_volume, &mut self.notification_volume, &mut self.alarm_volume] {
            *level = level.map(|v| v.min(100));
        }
        Some(self)
    }
}

/// A toggle value in [`PhoneToggleSet`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PhoneToggleValue {
    Bool(bool),
    Level(u8),
    Mode(String),
}

/// Body of `phone.toggle.set` (`docs/protocol/toggles.md` §2.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneToggleSet {
    pub id: String,
    pub value: PhoneToggleValue,
}

impl PhoneToggleSet {
    /// Checks that `id` is a known toggle and `value` has the type and range
    /// that toggle accepts.
    pub fn is_valid(&self) -> bool {
        match (self.id.as_str(), &self.value) {
            (
                toggle_ids::DND
                | toggle_ids::FLASHLIGHT
                | toggle_ids::WIFI
                | toggle_ids::BLUETOOTH
                | toggle_ids::LOCATION
                | toggle_ids::AUTO_BRIGHTNESS
                | toggle_ids::HOTSPOT
                | toggle_ids::PC_ACTIVE,
                PhoneToggleValue::Bool(_),
            ) => true,
            (
                toggle_ids::VOLUME
                | toggle_ids::RING_VOLUME
                | toggle_ids::NOTIFICATION_VOLUME
                | toggle_ids::ALARM_VOLUME
                | toggle_ids::BRIGHTNESS,
                PhoneToggleValue::Level(n),
            ) => *n <= 100,
            (toggle_ids::RINGER, PhoneToggleValue::Mode(m)) => {
                matches!(m.as_str(), ringer_modes::RING | ringer_modes::VIBRATE | ringer_modes::SILENT)
            }
            _ => false,
        }
    }
}
