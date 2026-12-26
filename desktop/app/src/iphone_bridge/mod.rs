// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! "iPhone over Bluetooth (Preview)": an iPhone's notifications, calls, music
//! and battery level on this PC with no app open on it (docs/protocol/bluetooth.md,
//! "An iPhone's notifications").
//!
//! Off until it's set up for one iPhone ([`setup`]). Each one set up has a
//! thread that keeps it connected (`nectarlink_iphone_bt::runner`); what comes
//! out is turned into what any phone sends ([`convert`]) and handed to the
//! core, so rules, pop-ups, history and copied codes work as always. What the
//! user does goes back the same way ([`Hand`]).
//!
//! A Mac has none of it: there the system itself looks after an iPhone.

#[cfg_attr(target_os = "macos", allow(dead_code))]
mod convert;
mod setup;
#[cfg(test)]
mod tests;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
};

use nectarlink_core::{
    CallState, DeviceId, Error, MediaPlayer, Node, NodeEvent, Notification,
    iphone_bridge::{BridgeCommand, CALL_PREFIX},
    state_file,
};
use nectarlink_iphone_bt::{
    runner::{Handle, Out, Status},
    session::{Call, CallStage, Event, Media, Part, Parts},
};
use nectarlink_protocol::messages::BridgeState;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::{core_host, state::Changes};

pub use setup::*;

/// Whether this PC can have one.
pub const SUPPORTED: bool = nectarlink_iphone_radio::SUPPORTED;

/// What came over Bluetooth at least once since it was set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Worked {
    pub notifications: bool,
    pub media: bool,
    pub battery: bool,
}

/// One iPhone that was set up, as it's kept on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Saved {
    device: String,
    /// Its Bluetooth address, and what Bluetooth calls it.
    address: String,
    name: String,
    #[serde(default)]
    worked: Worked,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    phones: Vec<Saved>,
}

/// Where what comes over Bluetooth goes: the core, or a test.
trait Sink {
    fn list(&self, phone: DeviceId, items: Vec<Notification>);
    fn posted(&self, phone: DeviceId, item: Notification);
    fn removed(&self, phone: DeviceId, key: String);
    fn call(&self, phone: DeviceId, call: CallState);
    fn media(&self, phone: DeviceId, player: Option<MediaPlayer>);
    fn battery(&self, phone: DeviceId, level: u8);
    fn state(&self, phone: DeviceId, state: BridgeState);
}

impl Sink for Node {
    fn list(&self, phone: DeviceId, items: Vec<Notification>) {
        self.bridge_notifications(phone, items);
    }
    fn posted(&self, phone: DeviceId, item: Notification) {
        self.bridge_notification(phone, item);
    }
    fn removed(&self, phone: DeviceId, key: String) {
        self.bridge_removed(phone, key);
    }
    fn call(&self, phone: DeviceId, call: CallState) {
        self.bridge_call(phone, call);
    }
    fn media(&self, phone: DeviceId, player: Option<MediaPlayer>) {
        self.bridge_media(phone, player);
    }
    fn battery(&self, phone: DeviceId, level: u8) {
        self.bridge_battery(phone, level);
    }
    fn state(&self, phone: DeviceId, state: BridgeState) {
        self.set_bridge_state(
            phone,
            crate::iphone_calls::with(&phone, crate::iphone_texts::with(&phone, state)),
        );
    }
}

/// An iPhone that is set up.
#[derive(Debug)]
struct Bridge {
    saved: Saved,
    status: Status,
    playing: Option<Media>,
    /// The calls that ring or go on, as they were last given out.
    calls: Vec<CallState>,
    battery: Option<u8>,
    handle: Option<Handle>,
}

impl Bridge {
    /// Takes away everything this bridge still has on this PC: it's turned
    /// off, and nothing would.
    fn clear(&mut self, phone: DeviceId, sink: &dyn Sink) {
        sink.list(phone, Vec::new());
        if self.playing.take().is_some() {
            sink.media(phone, None);
        }
        for call in self.calls.drain(..) {
            sink.call(phone, CallState { state: "ended".into(), ..call });
        }
        sink.state(phone, BridgeState::default());
    }

    fn new(saved: Saved) -> Bridge {
        Bridge {
            saved,
            status: Status::Starting,
            playing: None,
            calls: Vec::new(),
            battery: None,
            handle: None,
        }
    }

    /// Whether this bridge gave out `call`. While the iPhone's calls go through
    /// this PC it gives out no new one, not even its end: that would end the
    /// call that goes on there.
    fn has_told(&self, call: &Call) -> bool {
        let id = format!("{CALL_PREFIX}{}", call.id);
        self.calls.iter().any(|c| c.id == id)
    }

    fn state(&self) -> BridgeState {
        convert::state(self.status, self.saved.worked)
    }

    /// Notes what works. Whether that's news to keep.
    fn note(&mut self, parts: Parts) -> bool {
        let worked = &mut self.saved.worked;
        let before = *worked;
        // Listening alone proves nothing: an iPhone that wasn't told Allow is silent.
        worked.notifications |= parts.notifications == Part::On && parts.heard;
        worked.media |= parts.media == Part::On;
        worked.battery |= parts.battery == Part::On;
        *worked != before
    }

    /// Takes what came out of the bridge to `phone` and passes it on. Whether
    /// what's kept on disk changed.
    fn take(&mut self, phone: DeviceId, out: Out, sink: &dyn Sink) -> bool {
        let mut keep = false;
        match out {
            Out::Status(status) => {
                self.status = status;
                if let Status::Connected(parts) = status {
                    keep = self.note(parts);
                }
                sink.state(phone, self.state());
            }
            // The state goes first: what comes next counts on it.
            Out::Event(Event::Parts(parts)) => {
                self.status = match self.status {
                    Status::NoNotifications(_) if parts.notifications == Part::Missing => {
                        Status::NoNotifications(parts)
                    }
                    _ => Status::Connected(parts),
                };
                keep = self.note(parts);
                sink.state(phone, self.state());
            }
            Out::Event(Event::Snapshot(alerts)) => {
                sink.list(phone, alerts.into_iter().map(convert::notification).collect());
            }
            Out::Event(Event::Posted(alert)) => sink.posted(phone, convert::notification(alert)),
            Out::Event(Event::Removed(key)) => sink.removed(phone, key),
            Out::Event(Event::Call(call)) => {
                let call = convert::call(call, now_ms());
                self.calls.retain(|c| c.id != call.id);
                if call.state != "ended" {
                    self.calls.push(call.clone());
                }
                sink.call(phone, call);
            }
            Out::Event(Event::Media(media)) => {
                sink.media(phone, media.as_ref().map(convert::player));
                self.playing = media;
            }
            Out::Event(Event::Battery(level)) => {
                self.battery = Some(level);
                sink.battery(phone, level);
            }
            // Whoever asked hears it.
            Out::Event(Event::Acted(..)) => {}
        }
        keep
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

static BRIDGES: Mutex<BTreeMap<DeviceId, Bridge>> = Mutex::new(BTreeMap::new());
static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

fn bridges() -> MutexGuard<'static, BTreeMap<DeviceId, Bridge>> {
    BRIDGES.lock().unwrap_or_else(|e| e.into_inner())
}

fn file(dir: &Path) -> PathBuf {
    dir.join("iphone-bluetooth.json")
}

/// The iPhones set up, from disk.
fn read(dir: &Path) -> BTreeMap<DeviceId, Bridge> {
    let file: File = state_file::read(&file(dir)).or_default();
    let known = |s: Saved| Some((s.device.parse::<DeviceId>().ok()?, Bridge::new(s)));
    file.phones.into_iter().filter_map(known).collect()
}

fn save() {
    let Some(dir) = DATA_DIR.get() else { return };
    let kept = File { phones: bridges().values().map(|b| b.saved.clone()).collect() };
    let path = file(dir);
    let done =
        if kept.phones.is_empty() && !path.exists() { Ok(()) } else { state_file::write_json(&path, &kept) };
    if let Err(e) = done {
        tracing::warn!(error = %e, "can't keep which iPhones are set up over Bluetooth");
    }
}

/// Starts the bridges that were set up. The node must run.
pub fn start(node: &Node, data_dir: &Path) {
    if !SUPPORTED || DATA_DIR.set(data_dir.to_owned()).is_err() {
        return;
    }
    node.set_iphone_bridge(Arc::new(Hand));
    let paired: Vec<DeviceId> = node.paired_devices().unwrap_or_default().into_iter().map(|d| d.id).collect();
    let mut kept = read(data_dir);
    // One that was unpaired while the app wasn't running.
    kept.retain(|device, _| paired.contains(device));
    let phones: Vec<DeviceId> = kept.keys().copied().collect();
    *bridges() = kept;
    for phone in phones {
        run(phone);
    }
}

/// Runs the bridge to `phone`, which is set up.
fn run(phone: DeviceId) {
    let Some((address, state)) = bridges().get(&phone).map(|b| (b.saved.address.clone(), b.state())) else {
        return;
    };
    if let Some(node) = core_host::node() {
        node.state(phone, state);
    }
    match open(phone, &address) {
        Ok(handle) => {
            if let Some(bridge) = bridges().get_mut(&phone) {
                bridge.handle = handle;
            }
        }
        Err(e) => tracing::warn!(error = %e, "can't start the Bluetooth bridge to an iPhone"),
    }
    changed();
}

#[cfg(not(target_os = "macos"))]
fn open(phone: DeviceId, address: &str) -> std::io::Result<Option<Handle>> {
    let clock = Box::new(clock());
    nectarlink_iphone_bt::runner::start(
        nectarlink_iphone_radio::SystemRadio::new,
        address,
        clock,
        None,
        move |out| came(phone, out),
    )
    .map(Some)
}

#[cfg(target_os = "macos")]
fn open(_phone: DeviceId, _address: &str) -> std::io::Result<Option<Handle>> {
    let _ = came as fn(DeviceId, Out);
    Ok(None)
}

/// This PC's three clocks.
#[cfg(not(target_os = "macos"))]
fn clock() -> impl Fn() -> nectarlink_iphone_bt::clock::Now + Send {
    let started = std::time::Instant::now();
    move || {
        let unix_ms = now_ms();
        nectarlink_iphone_bt::clock::Now {
            at: started.elapsed(),
            unix_ms,
            local_secs: (unix_ms + crate::photo_backup::local_offset_ms(unix_ms)) / 1000,
        }
    }
}

/// The Bluetooth address of `phone`, if it's set up.
pub fn address(phone: &DeviceId) -> Option<String> {
    bridges().get(phone).map(|b| b.saved.address.clone())
}

/// Says again how the bridge to `phone` stands: its texts do otherwise.
pub fn say_state(phone: DeviceId) {
    let Some(state) = bridges().get(&phone).map(Bridge::state) else { return };
    if let Some(node) = core_host::node() {
        node.state(phone, state);
    }
    changed();
}

/// Something came out of the bridge to `phone`.
fn came(phone: DeviceId, out: Out) {
    let Some(node) = core_host::node() else { return };
    match &out {
        Out::Event(Event::Posted(alert)) => crate::iphone_texts::notified(&phone, &alert.app),
        Out::Event(Event::Call(call)) => {
            if call.stage == CallStage::Ended {
                crate::iphone_texts::call_ended(phone);
            }
            let known = bridges().get(&phone).is_some_and(|b| b.has_told(call));
            if !known && crate::iphone_calls::has_line(&phone) {
                return;
            }
        }
        _ => {}
    }
    let shows = matches!(out, Out::Status(_) | Out::Event(Event::Parts(_) | Event::Battery(_)));
    if let Out::Status(status) = &out {
        tracing::info!(phone = %phone.short(), ?status, "iPhone over Bluetooth");
    }
    let keep = match bridges().get_mut(&phone) {
        Some(bridge) => bridge.take(phone, out, &node),
        None => return,
    };
    if keep {
        save();
    }
    if shows {
        changed();
    }
}

fn changed() {
    if let Some(host) = core_host::try_host() {
        host.hub.changed(Changes::IPHONE_BLUETOOTH);
    }
}

/// Sets up the bridge to `phone`, whose Bluetooth address is `address`.
fn set_up(phone: DeviceId, address: &str, name: &str) {
    let saved = Saved {
        device: phone.to_string(),
        address: address.to_owned(),
        name: name.to_owned(),
        worked: Worked::default(),
    };
    let old: Vec<Bridge> = {
        let mut all = bridges();
        // One iPhone is one Bluetooth device: chosen again for another, it moves.
        let same: Vec<DeviceId> =
            all.iter().filter(|(d, b)| **d == phone || b.saved.address == address).map(|(d, _)| *d).collect();
        let old = same.iter().filter_map(|d| all.remove(d)).collect();
        all.insert(phone, Bridge::new(saved));
        old
    };
    stop(old);
    save();
    crate::iphone_texts::belongs_to(phone, address);
    crate::iphone_calls::belongs_to(phone, address);
    run(phone);
}

/// Ends the bridge to `phone` for good. The pairing in the system's Bluetooth
/// settings stays: it may be used for something else.
pub fn remove(phone: DeviceId) {
    let Some(mut old) = bridges().remove(&phone) else { return };
    crate::iphone_texts::set(phone, false);
    crate::iphone_calls::set(phone, false);
    if let Some(node) = core_host::node() {
        old.clear(phone, &node);
    }
    stop(vec![old]);
    save();
    changed();
}

/// Ends bridges without holding anyone up: letting go of a link can take a moment.
fn stop(old: Vec<Bridge>) {
    let handles: Vec<Handle> = old.into_iter().filter_map(|b| b.handle).collect();
    if !handles.is_empty() {
        nectarlink_core::threads::spawn("iphone-bt-stop", move || handles.into_iter().for_each(Handle::stop));
    }
}

/// Tries again at once: the user asked, or this PC woke up.
pub fn refresh() {
    bridges().values().filter_map(|b| b.handle.as_ref()).for_each(Handle::refresh);
    crate::iphone_texts::refresh();
    crate::iphone_calls::refresh();
}

/// Whether the phone at this Bluetooth address (as a number) has a bridge. Such
/// an iPhone takes no NectarLink link over classic Bluetooth, and trying one
/// would only bother it.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn has_address(address: u64) -> bool {
    let text = nectarlink_iphone_bt::radio::address_text(address);
    bridges().values().any(|b| b.saved.address == text)
}

/// A phone that was paired with NectarLink again keeps its bridge.
pub fn move_device(old: DeviceId, new: DeviceId) -> bool {
    let Some(bridge) = bridges().remove(&old) else { return false };
    let (address, name) = (bridge.saved.address.clone(), bridge.saved.name.clone());
    stop(vec![bridge]);
    let texts = crate::iphone_texts::view(&old).is_some();
    let calls = crate::iphone_calls::view(&old).is_some();
    crate::iphone_texts::set(old, false);
    crate::iphone_calls::set(old, false);
    set_up(new, &address, &name);
    if texts {
        crate::iphone_texts::set(new, true);
    }
    if calls {
        crate::iphone_calls::set(new, true);
    }
    true
}

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::DeviceRemoved(phone) => remove(*phone),
        // Held back or turned off, everything it shows is asked for again.
        NodeEvent::DeviceAdded(_) => changed(),
        _ => {}
    }
}

/// Does over Bluetooth what the core asks for.
struct Hand;

impl nectarlink_core::iphone_bridge::IphoneBridge for Hand {
    fn run(&self, phone: DeviceId, command: BridgeCommand) -> oneshot::Receiver<Result<(), Error>> {
        if let Some(hears) = crate::iphone_calls::run(phone, &command) {
            return hears;
        }
        let (said, hears) = oneshot::channel();
        let clearing = matches!(command, BridgeCommand::Dismiss(_));
        let all = bridges();
        let Some(bridge) = all.get(&phone) else {
            let _ = said.send(Err(Error::Offline));
            return hears;
        };
        match (convert::act(command, bridge.playing.as_ref()), &bridge.handle) {
            (Err(e), _) => {
                let _ = said.send(Err(e));
            }
            (Ok(_), None) => {
                let _ = said.send(Err(Error::Offline));
            }
            (Ok(act), Some(handle)) => handle.act(act, move |result| {
                let _ = said.send(convert::went(clearing, result));
            }),
        }
        hears
    }

    fn list_again(&self, phone: DeviceId) {
        let all = bridges();
        let Some(bridge) = all.get(&phone) else { return };
        if let Some(handle) = &bridge.handle {
            handle.list_again();
        }
        // The player isn't in the list.
        if let (Some(media), Some(node)) = (&bridge.playing, core_host::node()) {
            node.bridge_media(phone, Some(convert::player(media)));
        }
    }
}

/// How the bridge to `phone` stands, for its page; `None` when it isn't set up.
pub fn view(phone: DeviceId) -> Option<serde_json::Value> {
    let all = bridges();
    let bridge = all.get(&phone)?;
    let parts = match bridge.status {
        Status::Connected(parts) | Status::NoNotifications(parts) => parts,
        _ => Parts::default(),
    };
    let word = |part: Part| match part {
        Part::Missing => "missing",
        Part::Waiting => "waiting",
        Part::Blocked => "blocked",
        Part::On => "on",
    };
    Some(serde_json::json!({
        "name": bridge.saved.name,
        "status": match bridge.status {
            Status::Starting => "starting",
            Status::NoBluetooth => "noBluetooth",
            Status::BluetoothOff => "bluetoothOff",
            Status::NotPaired => "notPaired",
            Status::Away => "away",
            Status::Connected(_) => "connected",
            Status::NoNotifications(_) => "noNotifications",
        },
        "notifications": word(parts.notifications),
        "media": word(parts.media),
        "battery": word(parts.battery),
        // Something came in this connection, or ever.
        "heard": parts.heard,
        "worked": bridge.saved.worked.notifications,
        "level": bridge.battery,
        // Texts, contacts and recent calls; null while that's off.
        "texts": crate::iphone_texts::view(&phone),
        // Calls through this PC, where it can; null while that's off.
        "canCall": crate::iphone_calls::SUPPORTED,
        "calls": crate::iphone_calls::view(&phone),
    }))
}
