// SPDX-License-Identifier: MPL-2.0
//! What a PC takes from an iPhone over Bluetooth, with no app open on it
//! (docs/protocol/bluetooth.md, "An iPhone's notifications"): notifications, calls, what plays and the
//! battery level. The PC's app reads them ([`IphoneBridge`]) and hands them in
//! here ([`Node::bridge_notification`](crate::Node::bridge_notification) and the rest); they go on as the same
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
    messages::{Battery, BridgePart, BridgeState, types},
};
use tokio::sync::oneshot;

use crate::{CallCommand, Error, MediaAction, Result, node::Shared, session::Session};

/// What the keys of notifications that came over Bluetooth start with.
pub const KEY_PREFIX: &str = "ancs:";
/// What the IDs of calls that came over Bluetooth start with. Like every call
/// in an app (#434), one has no mute, speaker, hold or keypad here.
pub const CALL_PREFIX: &str = "app:ancs:";
/// What the IDs of calls that go through this PC start with, as through a
/// car: these have everything.
pub const HANDS_FREE_PREFIX: &str = "hfp:";
/// The ID of an iPhone's player: it shows one at a time.
pub const PLAYER: &str = "ams";
/// What [`crate::MediaPlayer`]'s actions has for a player whose volume goes in steps.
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
    /// Call this number.
    Dial(String),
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
    pub(crate) app: RwLock<Option<Arc<dyn IphoneBridge>>>,
    /// On a PC, how the bridge to each iPhone stands; on an iPhone, how each
    /// PC says it does.
    pub(crate) states: Mutex<HashMap<DeviceId, BridgeState>>,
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
    pub(crate) fn battery(&self, phone: DeviceId, level: u8) -> Battery {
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
    pub(crate) async fn over_bluetooth(&self, phone: DeviceId, command: BridgeCommand) -> Result<()> {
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
        if !id.starts_with(CALL_PREFIX) && !id.starts_with(HANDS_FREE_PREFIX) {
            return None;
        }
        if !self.toggle_on(&phone, crate::calls::TOGGLE) {
            return Some(Err(Error::Denied));
        }
        Some(self.over_bluetooth(phone, BridgeCommand::Call { id: id.to_owned(), command }).await)
    }

    /// Calls `number` through this PC, or `None` when `phone` calls by its app.
    pub(crate) async fn bridged_dial(&self, phone: DeviceId, number: &str) -> Option<Result<()>> {
        if self.bridges.state(&phone).hfp != BridgePart::On {
            return None;
        }
        if !self.toggle_on(&phone, crate::calls::TOGGLE) {
            return Some(Err(Error::Denied));
        }
        Some(self.over_bluetooth(phone, BridgeCommand::Dial(number.to_owned())).await)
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
