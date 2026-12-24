// SPDX-License-Identifier: MPL-2.0
//! What a PC takes from an iPhone over Bluetooth ([`crate::iphone_bridge`]).

use std::sync::Arc;

use nectarlink_protocol::messages::{BridgeState, CallState, notify_limits};

use super::*;
use crate::iphone_bridge::{BridgeCommand, IphoneBridge, VOLUME_STEPS};

/// What a PC's app does with its Bluetooth bridge to an iPhone. Everything is
/// left out while the user doesn't allow it for the phone.
impl Node {
    /// The app takes what's to be done over Bluetooth from now on.
    pub fn set_iphone_bridge(&self, app: Arc<dyn IphoneBridge>) {
        *self.shared.bridges.app.write().unwrap_or_else(|e| e.into_inner()) = Some(app);
    }

    /// How the bridge to `phone` stands: what works with it follows
    /// (`setUpBluetooth` until then), and the iPhone is told.
    pub fn set_bridge_state(&self, phone: DeviceId, state: BridgeState) {
        if lock(&self.shared.bridges.states).insert(phone, state) == Some(state) {
            return;
        }
        self.shared.refresh_capabilities(&phone);
        if let Some(session) = self.shared.session(&phone) {
            let shared = self.shared.clone();
            self.shared.runtime.spawn(async move { shared.send_bridge_state(&session).await });
        }
    }

    /// How the bridge between this device and `peer` stands: on an iPhone, as
    /// that PC last said.
    pub fn bridge_state(&self, peer: DeviceId) -> BridgeState {
        self.shared.bridges.state(&peer)
    }

    /// Everything `phone` shows: none of it is new.
    pub fn bridge_notifications(&self, phone: DeviceId, items: Vec<Notification>) {
        let shared = &self.shared;
        if shared.notifications_allowed(&phone) && !shared.notifications.is_holding() {
            let mut items: Vec<Notification> =
                items.into_iter().filter_map(Notification::sanitized).collect();
            // The newest, when it's more than a phone may send.
            let extra = items.len().saturating_sub(notify_limits::SNAPSHOT_ITEMS);
            items.drain(..extra);
            shared.emit(NodeEvent::NotificationsReset { device: phone, items });
        }
    }

    /// A new notification on `phone`, or a changed one with the same key.
    pub fn bridge_notification(&self, phone: DeviceId, notification: Notification) {
        let shared = &self.shared;
        if shared.notifications_allowed(&phone)
            && !shared.notifications.is_holding()
            && let Some(notification) = notification.sanitized()
        {
            shared.emit(NodeEvent::NotificationPosted { device: phone, notification });
        }
    }

    pub fn bridge_removed(&self, phone: DeviceId, key: String) {
        if self.shared.notifications_allowed(&phone) {
            self.shared.emit(NodeEvent::NotificationRemoved { device: phone, key });
        }
    }

    /// A call on `phone` rang, was answered or ended.
    pub fn bridge_call(&self, phone: DeviceId, call: CallState) {
        // Its end is told whatever the switch says now.
        let over = call.state == nectarlink_protocol::messages::calls::ENDED;
        if call.is_valid() && (over || self.shared.toggle_on(&phone, crate::calls::TOGGLE)) {
            self.shared.emit(NodeEvent::Call { device: phone, call });
        }
    }

    /// What `phone` plays, or nothing.
    pub fn bridge_media(&self, phone: DeviceId, player: Option<MediaPlayer>) {
        if self.shared.toggle_on(&phone, crate::media::TOGGLE) {
            // Its own action for the volume isn't one other devices know.
            let steps = player.as_ref().is_some_and(|p| p.actions.iter().any(|a| a == VOLUME_STEPS));
            let mut players: Vec<MediaPlayer> = player.and_then(MediaPlayer::sanitized).into_iter().collect();
            if steps {
                players.iter_mut().for_each(|p| p.actions.push(VOLUME_STEPS.to_owned()));
            }
            self.shared.emit(NodeEvent::MediaChanged { device: phone, players });
        }
    }

    /// `phone`'s battery level. Its app says more while it's connected.
    pub fn bridge_battery(&self, phone: DeviceId, level: u8) {
        if level <= 100 && self.shared.session(&phone).is_none() {
            let battery = self.shared.bridges.battery(phone, level);
            self.shared.emit(NodeEvent::Battery { device: phone, battery });
        }
    }

    /// Makes `phone` one step louder or softer.
    pub async fn bridge_volume(&self, phone: DeviceId, up: bool) -> Result<()> {
        if !self.shared.toggle_on(&phone, crate::media::TOGGLE) {
            return Err(Error::Denied);
        }
        self.shared.over_bluetooth(phone, BridgeCommand::Volume { up }).await
    }
}
