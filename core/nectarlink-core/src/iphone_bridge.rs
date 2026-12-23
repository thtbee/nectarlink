// SPDX-License-Identifier: MPL-2.0
//! What a PC takes from an iPhone over Bluetooth, with no app open on it
//! (docs/protocol/bluetooth.md, "An iPhone's notifications"): notifications, calls, what plays and the
//! battery level. The PC's app reads them ([`IphoneBridge`]) and hands them in
//! here ([`Node::bridge_notification`] and the rest); they go on as the same
//! events another phone's do, so rules, history, pop-ups and copied codes work
//! alike, and what the user does with them goes back over Bluetooth.
//!
//! The iPhone's own app learns only how the bridge stands (`bridge.state`).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, RwLock},
};

use nectarlink_protocol::{
    DeviceId, Envelope, capabilities as cap,
    messages::{Battery, BridgeState, CallState, MediaPlayer, Notification, notify_limits, types},
};
use tokio::sync::oneshot;

use crate::{CallCommand, Error, MediaAction, Node, NodeEvent, Result, node::Shared, session::Session};

/// What the keys of notifications that came over Bluetooth start with.
pub const KEY_PREFIX: &str = "ancs:";
/// What the IDs of calls that came over Bluetooth start with. Like every call
/// in an app (#434), one has no mute, speaker, hold or keypad here.
pub const CALL_PREFIX: &str = "app:ancs:";
/// The ID of an iPhone's player: it shows one at a time.
pub const PLAYER: &str = "ams";
/// What [`MediaPlayer::actions`] has for a player whose volume goes in steps.
pub const VOLUME_STEPS: &str = "volume_steps";

/// Something to do on an iPhone over Bluetooth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeCommand {
    /// Clear the notification with this key.
    Dismiss(String),
    /// Run a notification's button.
    Action {
        key: String,
        action: String,
    },
    Call {
        id: String,
        command: CallCommand,
    },
    Media(MediaAction),
    /// One step louder, or softer.
    Volume {
        up: bool,
    },
}

/// The PC's app, which has the Bluetooth.
pub trait IphoneBridge: Send + Sync {
    /// Does `command` on `phone`; the receiver hears how it went. Never waits.
    fn run(&self, phone: DeviceId, command: BridgeCommand) -> oneshot::Receiver<Result<()>>;

    /// Hands in again everything `phone` shows: it was held back or turned off.
    fn list_again(&self, phone: DeviceId);
}

#[derive(Default)]
pub(crate) struct Bridges {
    app: RwLock<Option<Arc<dyn IphoneBridge>>>,
    /// On a PC, how the bridge to each iPhone stands; on an iPhone, how each
    /// PC says it does.
    states: Mutex<HashMap<DeviceId, BridgeState>>,
    /// The last battery level of each iPhone, from its app or over Bluetooth.
    batteries: Mutex<HashMap<DeviceId, Battery>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Bridges {
    pub(crate) fn state(&self, peer: &DeviceId) -> BridgeState {
        lock(&self.states).get(peer).copied().unwrap_or_default()
    }

    pub(crate) fn forget(&self, peer: &DeviceId) {
        lock(&self.states).remove(peer);
        lock(&self.batteries).remove(peer);
    }

    /// Notes what the iPhone's app said, which knows more than Bluetooth does.
    pub(crate) fn note_battery(&self, peer: DeviceId, battery: &Battery) {
        lock(&self.batteries).insert(peer, battery.clone());
    }

    fn app(&self) -> Option<Arc<dyn IphoneBridge>> {
        self.app.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn list_again(&self, phone: DeviceId) {
        if let Some(app) = self.app() {
            app.list_again(phone);
        }
    }

    /// Every iPhone's list again, once this PC takes notifications again.
    pub(crate) fn list_all_again(&self) {
        let phones: Vec<DeviceId> = lock(&self.states).keys().copied().collect();
        phones.into_iter().for_each(|p| self.list_again(p));
    }

    /// The level as it's now, with what it says about charging: Bluetooth gives
    /// a number only. One that went up is charging, one that went down isn't.
    fn battery(&self, phone: DeviceId, level: u8) -> Battery {
        let mut batteries = lock(&self.batteries);
        let before = batteries.get(&phone);
        let charging = match before {
            Some(b) if level > b.level => true,
            Some(b) if level < b.level => false,
            Some(b) => b.charging,
            None => false,
        };
        let battery = Battery {
            level,
            charging,
            plugged: None,
            full_in: None,
            cell_bars: None,
            cell_type: None,
            wifi_bars: None,
            unplug_at: None,
            plug_in_at: None,
            saver: false,
        };
        batteries.insert(phone, battery.clone());
        battery
    }
}

impl Shared {
    /// Runs `command` on an iPhone over Bluetooth.
    async fn over_bluetooth(&self, phone: DeviceId, command: BridgeCommand) -> Result<()> {
        let app = self.bridges.app().ok_or(Error::Offline)?;
        app.run(phone, command).await.unwrap_or(Err(Error::Offline))
    }

    /// What the user did with a notification that came over Bluetooth, or
    /// `None` when `key` isn't such a one's.
    pub(crate) async fn bridged_notification(
        &self,
        phone: DeviceId,
        key: &str,
        action: Option<&str>,
    ) -> Option<Result<()>> {
        if !key.starts_with(KEY_PREFIX) {
            return None;
        }
        let key = key.to_owned();
        let command = match action {
            None => BridgeCommand::Dismiss(key),
            Some(action) => BridgeCommand::Action { key, action: action.to_owned() },
        };
        Some(self.over_bluetooth(phone, command).await)
    }

    pub(crate) async fn bridged_call(
        &self,
        phone: DeviceId,
        id: &str,
        command: CallCommand,
    ) -> Option<Result<()>> {
        if !id.starts_with(CALL_PREFIX) {
            return None;
        }
        if !self.toggle_on(&phone, crate::calls::TOGGLE) {
            return Some(Err(Error::Denied));
        }
        Some(self.over_bluetooth(phone, BridgeCommand::Call { id: id.to_owned(), command }).await)
    }

    pub(crate) async fn bridged_media(
        &self,
        phone: DeviceId,
        player: &str,
        action: MediaAction,
    ) -> Option<Result<()>> {
        if player != PLAYER {
            return None;
        }
        Some(self.over_bluetooth(phone, BridgeCommand::Media(action)).await)
    }

    /// Whether this PC takes `phone`'s notifications over Bluetooth, so its
    /// app has nothing to say about them.
    pub(crate) fn has_bridge(&self, phone: &DeviceId) -> bool {
        self.we_offer(cap::BRIDGE_IOS) && self.bridges.state(phone) != BridgeState::default()
    }

    /// Brings what came over Bluetooth in line after a switch for the phone
    /// was turned on or off.
    pub(crate) fn bridge_toggled(&self, phone: DeviceId, enabled: bool) {
        if enabled && self.has_bridge(&phone) {
            self.bridges.list_again(phone);
        }
    }

    /// Tells an iPhone that connected how the bridge to it stands.
    pub(crate) async fn send_bridge_state(&self, session: &Arc<Session>) {
        if !self.we_offer(cap::BRIDGE_IOS) || !self.is_iphone(&session.peer) {
            return;
        }
        if let Ok(env) = Envelope::new(types::BRIDGE_STATE, &self.bridges.state(&session.peer)) {
            let _ = session.send(env).await;
        }
    }

    fn is_iphone(&self, peer: &DeviceId) -> bool {
        self.store.peer(peer).ok().flatten().is_some_and(|p| p.info.os == "ios")
    }

    /// On an iPhone: a PC says how its bridge to it stands.
    pub(crate) fn bridge_told(&self, pc: &DeviceId, state: BridgeState) {
        if lock(&self.bridges.states).insert(*pc, state) != Some(state) {
            self.refresh_capabilities(pc);
        }
    }
}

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
