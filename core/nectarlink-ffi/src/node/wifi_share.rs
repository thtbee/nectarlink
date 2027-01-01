// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

/// The network in a Wi-Fi QR code's text.
#[uniffi::export]
pub fn wifi_from_qr(text: String) -> std::result::Result<WifiNetwork, WifiNetworkProblem> {
    let network = core::WifiNetwork::from_qr(&text)?;
    if !network.security().has_key() {
        return Err(WifiNetworkProblem::NoPassword);
    }
    Ok(network.into())
}

/// A network the user typed: its name, and its WPA password.
#[uniffi::export]
pub fn wifi_typed(name: String, password: String) -> std::result::Result<WifiNetwork, WifiNetworkProblem> {
    // A keyboard adds a space after a word it completed.
    let ssid = name.trim_end().as_bytes().to_vec();
    let network = core::WifiNetwork::new(ssid, core::WifiSecurity::Psk, false, Some(password.into()))?;
    Ok(network.into())
}

/// Whether [`wifi_from_qr`] is for this text at all, so a camera passes other codes by.
#[uniffi::export]
pub fn is_wifi_qr(text: String) -> bool {
    text.get(..5).is_some_and(|head| head.eq_ignore_ascii_case("WIFI:"))
}

/// An ID for a new offer.
#[uniffi::export]
pub fn wifi_new_offer() -> String {
    core::WifiOfferId::new().to_string()
}

#[uniffi::export]
impl NectarlinkNode {
    // ---- One Wi-Fi network for another device (docs/protocol/wifi.md) ----

    /// Offers a network the user just picked to a paired PC, as `offer` (`wifi_new_offer`).
    /// How it ended comes as a `WifiShareEnded` event.
    pub async fn wifi_offer(
        &self,
        id: String,
        offer: String,
        network: WifiNetwork,
    ) -> std::result::Result<(), WifiOfferFailure> {
        let id = parse_id(&id).map_err(|_| WifiOfferFailure::Offline)?;
        let offer = offer.parse().map_err(|_: core::Error| WifiOfferFailure::Failed)?;
        let network = network.try_into().map_err(|_: WifiNetworkProblem| WifiOfferFailure::Failed)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.wifi_offer(id, offer, network).await?) }).await
    }

    /// Takes back an offer nobody answered yet, also while it's being sent. True when the PC
    /// had the password by then.
    pub async fn wifi_cancel(&self, id: String, offer: String) -> Result<bool> {
        let (id, offer) = (parse_id(&id)?, offer.parse()?);
        let node = self.node.clone();
        Ok(self.run(async move { node.wifi_cancel(id, offer).await }).await)
    }

    /// The user agreed to a network a PC offered: fetches it with its password, once.
    pub async fn wifi_accept(&self, id: String, offer: String) -> Result<WifiNetwork> {
        let (id, offer) = (parse_id(&id)?, offer.parse()?);
        let node = self.node.clone();
        self.run(async move { Ok(node.wifi_accept(id, offer).await?.into()) }).await
    }

    /// Tells the PC what became of the network it offered.
    pub async fn wifi_finish(&self, id: String, offer: String, outcome: WifiOutcome) -> Result<()> {
        let (id, offer) = (parse_id(&id)?, offer.parse()?);
        let node = self.node.clone();
        self.run(async move { node.wifi_finish(id, offer, outcome.into()).await }).await;
        Ok(())
    }
}
