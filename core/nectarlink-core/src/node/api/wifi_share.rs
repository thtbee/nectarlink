// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{WifiNetwork, WifiOfferId, WifiOutcome, wifi_share};

impl Node {
    // ---- One Wi-Fi network for another device (docs/protocol/wifi.md) ----
    //
    // For a person's own tap only. The local API, agents, the command line, the Deck and
    // automations have no way here, and must not get one.

    /// Offers `network`, which the user just picked, to `peer` as `offer`, a new ID
    /// ([`WifiOfferId::new`]) that [`Node::wifi_cancel`] takes at once. How it ended comes as
    /// [`NodeEvent::WifiShareEnded`]. `Busy` while another network is on its way between the
    /// two, or after too many; `Denied` with the switch off on either; `Offline` when `peer`
    /// isn't connected: nothing waits for it.
    pub async fn wifi_offer(&self, peer: DeviceId, offer: WifiOfferId, network: WifiNetwork) -> Result<()> {
        let session = self.connected(&peer)?;
        wifi_share::offer(&self.shared, &session, offer, network).await
    }

    /// Takes back an offer nobody answered yet, also while it's being sent. True when `peer`
    /// had fetched the password by then: it has it, whatever it does with it.
    pub async fn wifi_cancel(&self, peer: DeviceId, offer: WifiOfferId) -> bool {
        wifi_share::cancel(&self.shared, peer, offer).await
    }

    /// The user agreed to a network `peer` offered: fetches it with its password, once.
    /// Say what became of it with [`Node::wifi_finish`]; after an error that's done already.
    /// `NotFound` when the offer is over.
    pub async fn wifi_accept(&self, peer: DeviceId, offer: WifiOfferId) -> Result<WifiNetwork> {
        let session = self.connected(&peer)?;
        wifi_share::accept(&self.shared, &session, offer).await
    }

    /// Tells `peer` what became of the network it offered. Before joining it, which may cut
    /// the connection.
    pub async fn wifi_finish(&self, peer: DeviceId, offer: WifiOfferId, outcome: WifiOutcome) {
        wifi_share::finish(&self.shared, peer, offer, outcome).await;
    }
}
