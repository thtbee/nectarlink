// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What an iPhone tells a PC it is paired with over Bluetooth, with no app
//! open on it: its notifications and calls (Apple Notification Center
//! Service, [`ancs`]), what plays ([`ams`], Apple Media Service) and its
//! battery level ([`battery`], the Bluetooth SIG's service).
//!
//! No system code. [`session::Session`] turns bytes into events and says what
//! to write next; [`runner`] keeps one iPhone connected through a [`radio`],
//! which Windows and Linux each implement (`nectarlink-iphone-radio`). The
//! pretend iPhone in `fake` is such a radio too, so everything above the real
//! one is tested without Bluetooth.
//!
//! Written from the public formats: Apple's "Apple Notification Center Service
//! (ANCS) Specification" and "Apple Media Service Reference", and the
//! Bluetooth SIG's Battery Service.

pub mod ams;
pub mod ancs;
pub mod battery;
pub mod clock;
pub mod radio;
pub mod record;
pub mod runner;
pub mod session;

#[cfg(any(test, feature = "fake"))]
pub mod fake;

#[cfg(test)]
mod tests;

/// The services looked for on an iPhone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Service {
    /// Notifications and calls.
    Notifications,
    /// What plays.
    Media,
    Battery,
}

impl Service {
    pub const ALL: [Service; 3] = [Service::Notifications, Service::Battery, Service::Media];

    pub const fn uuid(self) -> u128 {
        match self {
            Service::Notifications => 0x7905F431_B5CE_4E99_A40F_4B1E122D00D0,
            Service::Media => 0x89D3502B_0F36_433A_8EF4_C502AD55F8DC,
            Service::Battery => short(0x180F),
        }
    }
}

/// The characteristics read, written or listened to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Channel {
    NotificationSource,
    ControlPoint,
    DataSource,
    RemoteCommand,
    EntityUpdate,
    EntityAttribute,
    BatteryLevel,
}

impl Channel {
    pub const ALL: [Channel; 7] = [
        Channel::NotificationSource,
        Channel::ControlPoint,
        Channel::DataSource,
        Channel::RemoteCommand,
        Channel::EntityUpdate,
        Channel::EntityAttribute,
        Channel::BatteryLevel,
    ];

    pub const fn service(self) -> Service {
        match self {
            Channel::NotificationSource | Channel::ControlPoint | Channel::DataSource => {
                Service::Notifications
            }
            Channel::RemoteCommand | Channel::EntityUpdate | Channel::EntityAttribute => Service::Media,
            Channel::BatteryLevel => Service::Battery,
        }
    }

    pub const fn uuid(self) -> u128 {
        match self {
            Channel::NotificationSource => 0x9FBF120D_6301_42D9_8C58_25E699A21DBD,
            Channel::ControlPoint => 0x69D1D8F3_45E1_49A8_9821_9BBDFDAAD9D9,
            Channel::DataSource => 0x22EAC6E9_24D6_4BB5_BE44_B36ACE7C7BFB,
            Channel::RemoteCommand => 0x9B3C81D8_57B1_4A8A_B8DF_0E56F7CA51C2,
            Channel::EntityUpdate => 0x2F7CABCE_808D_411F_9A0C_BB92BA96C102,
            Channel::EntityAttribute => 0xC6B2F38C_23AB_46D8_A6AB_A3A870BBD5D7,
            Channel::BatteryLevel => short(0x2A19),
        }
    }
}

/// A 16-bit number of the Bluetooth SIG's as a full UUID.
const fn short(id: u16) -> u128 {
    0x00000000_0000_1000_8000_00805F9B34FB | ((id as u128) << 96)
}

/// `uuid` the way BlueZ and most tools write it.
pub fn uuid_text(uuid: u128) -> String {
    let h = format!("{uuid:032x}");
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// Text from the iPhone: valid as far as it goes. A value cut at a number of
/// bytes can end inside a character, which is left out.
pub(crate) fn text(bytes: &[u8]) -> String {
    let whole = match std::str::from_utf8(bytes) {
        Ok(s) => return s.to_owned(),
        // Cut short at the end: what came before is whole.
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        Err(_) => bytes.len(),
    };
    String::from_utf8_lossy(&bytes[..whole]).into_owned()
}
