// SPDX-License-Identifier: MPL-2.0
//! Waking a sleeping iPhone over Bluetooth ([`crate::doorbell`]).

use std::sync::Arc;

use super::*;
use crate::doorbell::{Doorbell, Wants};

/// On a PC.
impl Node {
    /// The app has the Bluetooth for it from now on. Phones with something
    /// waiting for them are rung by themselves.
    pub fn set_doorbell(&self, app: Arc<dyn Doorbell>) {
        self.shared.set_doorbell(app);
    }

    /// Whether `phone` can be woken: it set the doorbell up with this PC.
    pub fn doorbell_is_set(&self, phone: &DeviceId) -> bool {
        self.shared.doorbell_is_set(phone)
    }

    /// Which paired iPhone wrote `hello` over Bluetooth, `None` when it's from
    /// none of them, or was heard before.
    pub fn doorbell_hello(&self, hello: &[u8]) -> Option<DeviceId> {
        self.shared.doorbell_hello(hello)
    }

    /// The app can ring `phone` from now on: call it after
    /// [`Node::doorbell_hello`] said who it is. What waits is rung for, and a
    /// doorbell that is new gets a first ring, so the iPhone can check that it
    /// chose the right PC.
    pub fn doorbell_ready(&self, phone: &DeviceId) {
        self.shared.doorbell_ready(phone);
    }

    /// The app took a ring for `phone`, and then Bluetooth didn't send it.
    pub fn doorbell_missed(&self, phone: &DeviceId) {
        self.shared.doorbell_missed(phone);
    }

    /// Rings `phone` now, because the user asked, and waits until it came,
    /// `within` at most. `Unsupported` without a doorbell, `Offline` when it
    /// isn't in reach, `Timeout` when it was rung and didn't come, and
    /// `Denied` for an unlock when that phone may not unlock this PC.
    pub async fn ring_doorbell(&self, phone: DeviceId, wants: Wants, within: Duration) -> Result<()> {
        self.shared.ring_doorbell(phone, wants, within).await
    }
}

/// On an iPhone, and [`Node::end_doorbell`] on a PC too.
impl Node {
    /// Asks `pc` for a doorbell key, which the app keeps. For the next three
    /// minutes the PC can be found over Bluetooth. `Unsupported` when it has
    /// none, `Denied` while it's off.
    pub async fn doorbell_setup(&self, pc: DeviceId) -> Result<[u8; 32]> {
        self.shared.doorbell_setup(pc).await
    }

    /// Ends the doorbell with `peer`. One that isn't connected hears it when it
    /// next is.
    pub async fn end_doorbell(&self, peer: DeviceId) -> Result<()> {
        self.shared.end_doorbell(peer).await
    }
}
