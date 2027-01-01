// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

/// How a Wi-Fi network is protected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum WifiSecurity {
    /// WPA2, or WPA2 and WPA3 mixed.
    Psk,
    /// WPA3 only.
    Sae,
    Open,
    /// Without a password, but encrypted (Enhanced Open).
    Owe,
}

impl From<core::WifiSecurity> for WifiSecurity {
    fn from(security: core::WifiSecurity) -> Self {
        match security {
            core::WifiSecurity::Psk => WifiSecurity::Psk,
            core::WifiSecurity::Sae => WifiSecurity::Sae,
            core::WifiSecurity::Open => WifiSecurity::Open,
            core::WifiSecurity::Owe => WifiSecurity::Owe,
        }
    }
}

impl From<WifiSecurity> for core::WifiSecurity {
    fn from(security: WifiSecurity) -> Self {
        match security {
            WifiSecurity::Psk => core::WifiSecurity::Psk,
            WifiSecurity::Sae => core::WifiSecurity::Sae,
            WifiSecurity::Open => core::WifiSecurity::Open,
            WifiSecurity::Owe => core::WifiSecurity::Owe,
        }
    }
}

/// One Wi-Fi network with what it takes to join it.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct WifiNetwork {
    /// Its name as the system wants it, not always text.
    pub ssid: Vec<u8>,
    /// Its name as it's safe to show.
    pub name: String,
    pub security: WifiSecurity,
    pub hidden: bool,
    /// Null for a network without a password.
    pub password: Option<String>,
}

/// A network a PC offers, without its password.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct WifiOffer {
    pub id: String,
    /// Its name as it's safe to show.
    pub name: String,
    pub security: WifiSecurity,
    /// It doesn't show itself, so a device that has it asks for it by name.
    pub hidden: bool,
}

macro_rules! private_debug {
    ($($t:ty),*) => {$(
        /// Never prints the network's name or password.
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($t)).finish_non_exhaustive()
            }
        }
    )*};
}

private_debug!(WifiNetwork, WifiOffer);

impl From<core::WifiNetwork> for WifiNetwork {
    fn from(network: core::WifiNetwork) -> Self {
        WifiNetwork {
            ssid: network.ssid().to_vec(),
            name: network.shown_name(),
            security: network.security().into(),
            hidden: network.hidden(),
            password: network.key().map(str::to_owned),
        }
    }
}

impl TryFrom<WifiNetwork> for core::WifiNetwork {
    type Error = WifiNetworkProblem;

    fn try_from(network: WifiNetwork) -> Result<Self, WifiNetworkProblem> {
        let key = network.password.map(Into::into);
        Ok(core::WifiNetwork::new(network.ssid, network.security.into(), network.hidden, key)?)
    }
}

impl From<core::WifiOffered> for WifiOffer {
    fn from(offer: core::WifiOffered) -> Self {
        WifiOffer {
            id: offer.id.to_string(),
            name: core::shown_ssid(&offer.ssid),
            security: offer.security.into(),
            hidden: offer.hidden,
        }
    }
}

/// Why a network can't be shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum WifiNetworkProblem {
    /// A QR code of something else.
    #[error("not a Wi-Fi network")]
    NotWifi,
    /// The name is empty or too long, or the password isn't 8 to 63 plain characters.
    #[error("not a network name and password")]
    Typed,
    /// It has a person's own work or school login.
    #[error("a work or school network")]
    Work,
    /// It has no password, so there's nothing to give.
    #[error("a network without a password")]
    NoPassword,
    /// WEP, or a raw key instead of a password.
    #[error("a network to add by hand")]
    ByHand,
}

impl From<core::WifiRefusal> for WifiNetworkProblem {
    fn from(refusal: core::WifiRefusal) -> Self {
        match refusal {
            core::WifiRefusal::NotWifi => WifiNetworkProblem::NotWifi,
            core::WifiRefusal::Name | core::WifiRefusal::Password => WifiNetworkProblem::Typed,
            core::WifiRefusal::Work => WifiNetworkProblem::Work,
            core::WifiRefusal::Wep | core::WifiRefusal::RawKey => WifiNetworkProblem::ByHand,
        }
    }
}

/// Why a network couldn't be offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum WifiOfferFailure {
    #[error("not connected")]
    Offline,
    /// Wi-Fi sharing is off, here or there.
    #[error("turned off")]
    Off,
    /// Another network is on its way, or there were too many.
    #[error("busy")]
    Busy,
    /// The other app is too old for it.
    #[error("not supported by the other device")]
    Unsupported,
    #[error("it didn't work")]
    Failed,
}

impl From<core::Error> for WifiOfferFailure {
    fn from(error: core::Error) -> Self {
        match error {
            core::Error::Offline | core::Error::NotPaired => WifiOfferFailure::Offline,
            core::Error::Denied => WifiOfferFailure::Off,
            core::Error::Busy => WifiOfferFailure::Busy,
            core::Error::Unsupported => WifiOfferFailure::Unsupported,
            _ => WifiOfferFailure::Failed,
        }
    }
}

/// What became of a network on the device it was offered to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum WifiOutcome {
    Joined,
    Saved,
    Shown,
    Exists,
    Declined,
    Failed,
}

impl From<core::WifiOutcome> for WifiOutcome {
    fn from(outcome: core::WifiOutcome) -> Self {
        match outcome {
            core::WifiOutcome::Joined => WifiOutcome::Joined,
            core::WifiOutcome::Saved => WifiOutcome::Saved,
            core::WifiOutcome::Shown => WifiOutcome::Shown,
            core::WifiOutcome::Exists => WifiOutcome::Exists,
            core::WifiOutcome::Declined => WifiOutcome::Declined,
            core::WifiOutcome::Failed => WifiOutcome::Failed,
        }
    }
}

impl From<WifiOutcome> for core::WifiOutcome {
    fn from(outcome: WifiOutcome) -> Self {
        match outcome {
            WifiOutcome::Joined => core::WifiOutcome::Joined,
            WifiOutcome::Saved => core::WifiOutcome::Saved,
            WifiOutcome::Shown => core::WifiOutcome::Shown,
            WifiOutcome::Exists => core::WifiOutcome::Exists,
            WifiOutcome::Declined => core::WifiOutcome::Declined,
            WifiOutcome::Failed => core::WifiOutcome::Failed,
        }
    }
}

/// How an offer this phone made ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum WifiShareEnd {
    /// What the PC says, and whether it fetched the password.
    Answered { outcome: WifiOutcome, given: bool },
    /// Nobody answered in time; the password stayed here.
    NoAnswer,
    /// The password went over, and nothing was heard after.
    Unheard,
    /// The connection ended or sharing was turned off; the password stayed here.
    Closed,
}

impl From<core::WifiShareEnd> for WifiShareEnd {
    fn from(end: core::WifiShareEnd) -> Self {
        match end {
            core::WifiShareEnd::Answered { outcome, given } => {
                WifiShareEnd::Answered { outcome: outcome.into(), given }
            }
            core::WifiShareEnd::NoAnswer => WifiShareEnd::NoAnswer,
            core::WifiShareEnd::Unheard => WifiShareEnd::Unheard,
            core::WifiShareEnd::Closed => WifiShareEnd::Closed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_network_crosses_whole_and_prints_nothing() {
        let network = core::WifiNetwork::from_qr("WIFI:T:SAE;S:Cafe Lumen;P:correct horse;H:true;;").unwrap();
        let record = WifiNetwork::from(network.clone());
        assert_eq!((record.name.as_str(), record.password.as_deref()), ("Cafe Lumen", Some("correct horse")));
        let printed = format!("{record:?}");
        assert!(!printed.contains("Lumen") && !printed.contains("horse"));
        assert_eq!(core::WifiNetwork::try_from(record.clone()).unwrap(), network);
        let short = WifiNetwork { password: Some("short".into()), ..record };
        assert_eq!(core::WifiNetwork::try_from(short), Err(WifiNetworkProblem::Typed));
    }
}
