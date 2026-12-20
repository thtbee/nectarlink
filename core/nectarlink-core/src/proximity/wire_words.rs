// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---- Words on the wire ----

impl State {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            State::Near => wire::NEAR,
            State::Away => wire::AWAY,
            State::Unknown => wire::UNKNOWN,
        }
    }

    /// A state from a newer phone that this version doesn't know reads as
    /// unknown: never near.
    #[must_use]
    pub fn parse(word: &str) -> Self {
        match word {
            wire::NEAR => State::Near,
            wire::AWAY => State::Away,
            _ => State::Unknown,
        }
    }
}

impl Reason {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Usb => wire::REASON_USB,
            Reason::Ble => wire::REASON_BLE,
            Reason::Network => wire::REASON_NETWORK,
            Reason::Relay => wire::REASON_RELAY,
            Reason::NotHeard => wire::REASON_NOT_HEARD,
            Reason::Far => wire::REASON_FAR,
            Reason::BtOff => wire::REASON_BT_OFF,
            Reason::NoPermission => wire::REASON_NO_PERMISSION,
            Reason::PcNoBeacon => wire::REASON_PC_NO_BEACON,
            Reason::Override => wire::REASON_OVERRIDE,
        }
    }

    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            wire::REASON_USB => Reason::Usb,
            wire::REASON_BLE => Reason::Ble,
            wire::REASON_NETWORK => Reason::Network,
            wire::REASON_RELAY => Reason::Relay,
            wire::REASON_NOT_HEARD => Reason::NotHeard,
            wire::REASON_FAR => Reason::Far,
            wire::REASON_BT_OFF => Reason::BtOff,
            wire::REASON_NO_PERMISSION => Reason::NoPermission,
            wire::REASON_PC_NO_BEACON => Reason::PcNoBeacon,
            wire::REASON_OVERRIDE => Reason::Override,
            _ => return None,
        })
    }
}

impl Level {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Room => wire::LEVEL_ROOM,
            Level::Network => wire::LEVEL_NETWORK,
            Level::Desk => wire::LEVEL_DESK,
        }
    }

    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            wire::LEVEL_ROOM => Level::Room,
            wire::LEVEL_NETWORK => Level::Network,
            wire::LEVEL_DESK => Level::Desk,
            _ => return None,
        })
    }

    /// Whether this level listens for the PC's beacon.
    #[must_use]
    pub fn uses_bluetooth(self) -> bool {
        !matches!(self, Level::Network)
    }
}

impl PcBeacon {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            PcBeacon::Ready => wire::BEACON_READY,
            PcBeacon::Broadcasting => wire::BEACON_BROADCASTING,
            PcBeacon::NoAdapter => wire::BEACON_NO_ADAPTER,
            PcBeacon::BtOff => wire::BEACON_BT_OFF,
            PcBeacon::CantAdvertise => wire::BEACON_CANT_ADVERTISE,
        }
    }

    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            wire::BEACON_READY => PcBeacon::Ready,
            wire::BEACON_BROADCASTING => PcBeacon::Broadcasting,
            wire::BEACON_NO_ADAPTER => PcBeacon::NoAdapter,
            wire::BEACON_BT_OFF => PcBeacon::BtOff,
            wire::BEACON_CANT_ADVERTISE => PcBeacon::CantAdvertise,
            _ => return None,
        })
    }
}
