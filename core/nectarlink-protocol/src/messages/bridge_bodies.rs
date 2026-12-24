// SPDX-License-Identifier: MPL-2.0
//! A PC's Bluetooth bridge to an iPhone (docs/protocol/bluetooth.md, "An iPhone's notifications"): what
//! the iPhone gives the PC over Bluetooth with no app open. What comes over it
//! never crosses this protocol; the iPhone is only told how it stands.

use serde::{Deserialize, Serialize};

/// How one part of the bridge stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum BridgePart {
    /// Not set up, or not something this PC does. A word this version doesn't
    /// know reads as this too.
    #[default]
    Off,
    /// Set up, but nothing came over it yet.
    Setup,
    /// Something is in the way that the user can clear: a permission on the
    /// iPhone, or a pairing that has to be made again.
    Blocked,
    /// It works. It stays so while the iPhone is out of reach.
    On,
}

impl BridgePart {
    pub const fn as_str(self) -> &'static str {
        match self {
            BridgePart::Off => "off",
            BridgePart::Setup => "setup",
            BridgePart::Blocked => "blocked",
            BridgePart::On => "on",
        }
    }
}

impl From<String> for BridgePart {
    fn from(word: String) -> Self {
        match word.as_str() {
            "setup" => BridgePart::Setup,
            "blocked" => BridgePart::Blocked,
            "on" => BridgePart::On,
            _ => BridgePart::Off,
        }
    }
}

impl From<BridgePart> for String {
    fn from(part: BridgePart) -> Self {
        part.as_str().to_owned()
    }
}

/// `bridge.state`: how the PC's bridge to this iPhone stands, by the Bluetooth
/// service each part comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BridgeState {
    /// Notifications, and who is calling.
    #[serde(default)]
    pub ancs: BridgePart,
    /// What plays.
    #[serde(default)]
    pub ams: BridgePart,
    #[serde(default)]
    pub battery: BridgePart,
    /// Texts.
    #[serde(default)]
    pub map: BridgePart,
    /// Recent calls, and contacts while the app isn't there.
    #[serde(default)]
    pub pbap: BridgePart,
    /// Calls with their sound, through the PC as through a car.
    #[serde(default)]
    pub hfp: BridgePart,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Envelope, messages::types};

    #[test]
    fn the_state_is_written_in_words_and_read_from_any_version() {
        let state = BridgeState {
            ancs: BridgePart::On,
            ams: BridgePart::Setup,
            battery: BridgePart::Blocked,
            map: BridgePart::On,
            pbap: BridgePart::Setup,
            hfp: BridgePart::On,
        };
        let env = Envelope::new(types::BRIDGE_STATE, &state).unwrap();
        assert_eq!(env.body::<BridgeState>().unwrap(), state);
        // One that says less, and one that says more in words of its own.
        let words = |pairs: &[(&str, &str)]| {
            let map: std::collections::BTreeMap<&str, &str> = pairs.iter().copied().collect();
            Envelope::new(types::BRIDGE_STATE, &map).unwrap().body::<BridgeState>().unwrap()
        };
        assert_eq!(words(&[]), BridgeState::default());
        assert_eq!(
            words(&[("ancs", "on"), ("ams", "resting"), ("fax", "on")]),
            BridgeState { ancs: BridgePart::On, ..BridgeState::default() }
        );
    }
}
