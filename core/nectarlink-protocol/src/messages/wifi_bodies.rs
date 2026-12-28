// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

// ---- One Wi-Fi network for the other device (docs/protocol/wifi.md) ----

/// Sharing one Wi-Fi network its user picked. Nothing here asks for, lists or
/// reads the other device's networks, and nothing may be added that does.
pub mod wifi {
    /// Shows its user a network the other device sends, and adds it when they agree.
    pub const JOIN: &str = "wifi.join";

    /// WPA2, or WPA2 and WPA3 mixed.
    pub const PSK: &str = "psk";
    /// WPA3 only.
    pub const SAE: &str = "sae";
    /// No password.
    pub const OPEN: &str = "open";
    /// No password, but encrypted (Enhanced Open).
    pub const OWE: &str = "owe";

    pub const JOINED: &str = "joined";
    pub const SAVED: &str = "saved";
    pub const SHOWN: &str = "shown";
    pub const EXISTS: &str = "exists";
    pub const DECLINED: &str = "declined";
    pub const FAILED: &str = "failed";

    /// A network's name is 1 to this many bytes, which needn't be text.
    pub const MAX_SSID_BYTES: usize = 32;
    /// A password's length, in printable ASCII characters.
    pub const KEY_LEN: std::ops::RangeInclusive<usize> = 8..=63;

    /// Whether `key` is a password every system takes, for WPA2 and WPA3 alike.
    pub fn is_valid_key(key: &str) -> bool {
        KEY_LEN.contains(&key.len()) && key.bytes().all(|b| (0x20..=0x7E).contains(&b))
    }

    /// Whether a network of kind `sec` has a password; `None` for a kind this version
    /// doesn't know.
    pub fn has_key(sec: &str) -> Option<bool> {
        match sec {
            PSK | SAE => Some(true),
            OPEN | OWE => Some(false),
            _ => None,
        }
    }
}

/// Body of `wifi.offer`: a network its user wants to give this device. The
/// password isn't in it: the receiver asks for that once its user agrees.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiOffer {
    #[serde(with = "serde_bytes")]
    pub offer: [u8; 16],
    #[serde(with = "serde_bytes")]
    pub ssid: Vec<u8>,
    pub sec: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// Never prints the network's name: it can tell where someone lives.
impl std::fmt::Debug for WifiOffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WifiOffer").finish_non_exhaustive()
    }
}

impl WifiOffer {
    /// Whether the name's length is right. Its kind is judged apart ([`wifi::has_key`]).
    pub fn is_valid(&self) -> bool {
        (1..=wifi::MAX_SSID_BYTES).contains(&self.ssid.len())
    }
}

/// Body of the request `wifi.key`, and of `wifi.cancel`: which offer it's about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiOfferId {
    #[serde(with = "serde_bytes")]
    pub offer: [u8; 16],
}

/// Body of the answer `wifi.key`: the password, or none for a network without one.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiKey {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// Never prints the password.
impl std::fmt::Debug for WifiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WifiKey").finish_non_exhaustive()
    }
}

impl WifiKey {
    /// Whether it fits a network of kind `sec`.
    pub fn is_valid_for(&self, sec: &str) -> bool {
        match wifi::has_key(sec) {
            Some(true) => self.key.as_deref().is_some_and(wifi::is_valid_key),
            Some(false) => self.key.is_none(),
            None => false,
        }
    }
}

/// Body of `wifi.result`: how it ended on the device that got the offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiResult {
    #[serde(with = "serde_bytes")]
    pub offer: [u8; 16],
    /// `wifi::SAVED` and the others; one that isn't known counts as `wifi::SHOWN`.
    pub result: String,
}
