// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! An iPhone's texts, contacts and recent calls on this PC over Bluetooth, as
//! an iPhone gives them to a car (docs/protocol/bluetooth.md, "An iPhone's
//! texts"). A switch on the page of the iPhone's Bluetooth ([`crate::iphone_bridge`]),
//! off until it's turned on, for an iPhone that is set up there.
//!
//! Texts stay in memory only. The Messages, Calls and Contacts pages ask the
//! core for them as for any phone's ([`Hand`]).

mod convert;
#[cfg(test)]
mod tests;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};

use nectarlink_core::{
    CallLogEntry, Contact, DeviceId, Error, Node, SmsMessage, SmsThread, iphone_texts::IphoneTexts,
    state_file,
};
use nectarlink_iphone_texts::{
    Reach,
    runner::{self, Clock, Failed, Handle, Out, State},
    store::thread_of,
};
use nectarlink_protocol::messages::{BridgePart, BridgeState};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::core_host;

/// The app an iPhone's texts come with, as its notifications name it.
const MESSAGES_APP: &str = "com.apple.MobileSMS";
/// How long the phone book and the list of calls are good for.
const BOOK_FOR: Duration = Duration::from_secs(30 * 60);
const CALLS_FOR: Duration = Duration::from_secs(5 * 60);

/// One iPhone this is on for, as it's kept on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Saved {
    device: String,
    address: String,
    /// Each came at least once.
    #[serde(default)]
    texts: bool,
    #[serde(default)]
    calls: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    phones: Vec<Saved>,
}

/// Something fetched, and when.
type Kept<T> = Option<(Instant, Arc<Vec<T>>)>;

struct Phone {
    saved: Saved,
    handle: Option<Handle>,
    state: State,
    /// The phone book said no.
    book_refused: bool,
    contacts: Kept<Contact>,
    calls: Kept<CallLogEntry>,
}

impl Phone {
    fn new(saved: Saved) -> Phone {
        Phone {
            saved,
            handle: None,
            state: State::Starting,
            book_refused: false,
            contacts: None,
            calls: None,
        }
    }

    /// Texts, then calls and contacts. What came once stays on while the
    /// iPhone is away, until something is really in the way.
    fn parts(&self) -> (BridgePart, BridgePart) {
        let part = |refused: bool, worked: bool| match self.state {
            State::NotPaired => BridgePart::Blocked,
            _ if refused => BridgePart::Blocked,
            _ if worked => BridgePart::On,
            _ => BridgePart::Setup,
        };
        (part(self.state == State::NotAllowed, self.saved.texts), part(self.book_refused, self.saved.calls))
    }
}

/// What the rest of the app hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum News {
    /// How it stands.
    State,
    Texts,
    /// It can be asked from now on: what a page asked before was in vain.
    Open,
    /// What's on disk.
    Save,
}

/// Every iPhone this is on for.
struct Phones {
    all: Mutex<BTreeMap<DeviceId, Phone>>,
    /// The way to them, once this PC's Bluetooth has one.
    reach: Box<dyn Fn() -> Option<Box<dyn Reach>> + Send + Sync>,
    news: Box<dyn Fn(DeviceId, News) + Send + Sync>,
}

impl Phones {
    fn all(&self) -> MutexGuard<'_, BTreeMap<DeviceId, Phone>> {
        self.all.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn handle(&self, phone: &DeviceId) -> Option<Handle> {
        self.all().get(phone)?.handle.clone()
    }

    /// Turns it on for `phone`. What needs the system happens on a thread of its
    /// own: this is called by the user's click and from async code, and neither
    /// can wait for Bluetooth.
    fn add(self: &Arc<Self>, phone: DeviceId, saved: Saved) {
        let address = saved.address.clone();
        let old = self.all().insert(phone, Phone::new(saved));
        if let Some(handle) = old.and_then(|p| p.handle) {
            handle.stop();
        }
        let this = self.clone();
        nectarlink_core::threads::spawn("iphone-texts-open", move || this.open(phone, &address));
    }

    fn open(self: &Arc<Self>, phone: DeviceId, address: &str) {
        let Some(reach) = (self.reach)() else { return };
        let this = self.clone();
        let handle = match runner::start(reach, address, clock(), move |out| this.came(phone, out)) {
            Ok(handle) => handle,
            Err(e) => return tracing::warn!(error = %e, "can't start reading an iPhone's texts"),
        };
        {
            let mut all = self.all();
            match all.get_mut(&phone) {
                Some(p) if p.handle.is_none() && p.saved.address == address => p.handle = Some(handle),
                // Turned off, or on anew, while this was opening.
                _ => return handle.stop(),
            }
        }
        // Whether it gives its calls shows only by asking.
        self.fetch_calls(phone, |_| {});
        if self.state(&phone) == State::On {
            // It was quicker than this.
            self.fetch_contacts(phone, |_| {});
        }
        (self.news)(phone, News::Open);
    }

    fn remove(&self, phone: &DeviceId) -> bool {
        let Some(old) = self.all().remove(phone) else { return false };
        if let Some(handle) = old.handle {
            handle.stop();
        }
        true
    }

    /// Something came from `phone`.
    fn came(self: &Arc<Self>, phone: DeviceId, out: Out) {
        let mut save = false;
        let news = {
            let mut all = self.all();
            let Some(p) = all.get_mut(&phone) else { return };
            match out {
                Out::State(state) => {
                    p.state = state;
                    save = state == State::On && !std::mem::replace(&mut p.saved.texts, true);
                    News::State
                }
                Out::Changed { .. } => News::Texts,
            }
        };
        if save {
            (self.news)(phone, News::Save);
        }
        if let (News::State, State::On) = (news, self.state(&phone)) {
            // Who is who: names for the numbers.
            self.fetch_contacts(phone, |_| {});
        }
        (self.news)(phone, news);
    }

    fn state(&self, phone: &DeviceId) -> State {
        self.all().get(phone).map_or(State::Starting, |p| p.state)
    }

    /// The phone book answered: whether it gives anything.
    fn book_said(&self, phone: DeviceId, result: Result<(), Failed>) {
        let (changed, save) = {
            let mut all = self.all();
            let Some(p) = all.get_mut(&phone) else { return };
            let before = p.parts();
            match result {
                Ok(()) => p.book_refused = false,
                Err(Failed::NotAllowed | Failed::Refused) => p.book_refused = true,
                Err(_) => return,
            }
            let save = result.is_ok() && !std::mem::replace(&mut p.saved.calls, true);
            (p.parts() != before, save)
        };
        if save {
            (self.news)(phone, News::Save);
        }
        if changed {
            (self.news)(phone, News::State);
        }
    }

    fn fetch_contacts(
        self: &Arc<Self>,
        phone: DeviceId,
        done: impl FnOnce(Result<Arc<Vec<Contact>>, Error>) + Send + 'static,
    ) {
        let kept = self.all().get(&phone).and_then(|p| fresh(&p.contacts, BOOK_FOR));
        if let Some(kept) = kept {
            return done(Ok(kept));
        }
        let Some(handle) = self.handle(&phone) else { return done(Err(Error::Offline)) };
        let this = self.clone();
        handle.contacts(move |result| {
            this.book_said(phone, result.as_ref().map(drop).map_err(|e| *e));
            let contacts = result.map_err(convert::error).map(|all| Arc::new(convert::contacts(all)));
            if let Ok(contacts) = &contacts {
                if let Some(p) = this.all().get_mut(&phone) {
                    p.contacts = Some((Instant::now(), contacts.clone()));
                }
                // Names for the numbers.
                (this.news)(phone, News::Texts);
            }
            done(contacts);
        });
    }

    fn fetch_calls(
        self: &Arc<Self>,
        phone: DeviceId,
        done: impl FnOnce(Result<Arc<Vec<CallLogEntry>>, Error>) + Send + 'static,
    ) {
        let kept = self.all().get(&phone).and_then(|p| fresh(&p.calls, CALLS_FOR));
        if let Some(kept) = kept {
            return done(Ok(kept));
        }
        let Some(handle) = self.handle(&phone) else { return done(Err(Error::Offline)) };
        let this = self.clone();
        handle.calls(move |result| {
            this.book_said(phone, result.as_ref().map(drop).map_err(|e| *e));
            let calls = result.map_err(convert::error).map(|all| Arc::new(convert::calls(all, &offset_ms)));
            if let (Ok(calls), Some(p)) = (&calls, this.all().get_mut(&phone)) {
                p.calls = Some((Instant::now(), calls.clone()));
            }
            done(calls);
        });
    }

    /// Names by conversation, from the phone book.
    fn names(&self, phone: &DeviceId) -> BTreeMap<String, String> {
        let contacts = self.all().get(phone).and_then(|p| p.contacts.as_ref().map(|(_, c)| c.clone()));
        let contacts = contacts.iter().flat_map(|c| c.iter()).filter(|c| !c.name.is_empty());
        contacts.flat_map(|c| c.numbers.iter().map(|n| (thread_of(&n.number), c.name.clone()))).collect()
    }
}

fn fresh<T>(kept: &Kept<T>, good_for: Duration) -> Option<Arc<Vec<T>>> {
    kept.as_ref().filter(|(at, _)| at.elapsed() < good_for).map(|(_, all)| all.clone())
}

fn unix_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// This PC's distance from UTC at a local time. The time is off by that much
/// when it's looked up, which matters for an hour twice a year.
fn offset_ms(local_ms: i64) -> i64 {
    crate::photo_backup::local_offset_ms(local_ms)
}

fn clock() -> Clock {
    Clock { unix_ms: Box::new(unix_ms), offset_ms: Box::new(offset_ms) }
}

/// What the core asks for.
struct Hand(Arc<Phones>);

impl IphoneTexts for Hand {
    fn threads(&self, phone: DeviceId, limit: usize) -> Vec<SmsThread> {
        let Some(handle) = self.0.handle(&phone) else { return Vec::new() };
        let threads = handle.store().threads(limit);
        let names = self.0.names(&phone);
        threads.into_iter().map(|t| convert::thread(t, &names)).collect()
    }

    fn messages(&self, phone: DeviceId, thread: &str, before: Option<i64>, limit: usize) -> Vec<SmsMessage> {
        let Some(handle) = self.0.handle(&phone) else { return Vec::new() };
        let texts = handle.store().texts(thread, before, limit);
        texts.into_iter().map(convert::message).collect()
    }

    fn send(&self, phone: DeviceId, to: String, body: String) -> oneshot::Receiver<Result<(), Error>> {
        let (say, hears) = oneshot::channel();
        match self.0.handle(&phone) {
            Some(handle) => handle.send(to, body, move |r| {
                let _ = say.send(r.map_err(convert::error));
            }),
            None => {
                let _ = say.send(Err(Error::Offline));
            }
        }
        hears
    }

    fn mark_read(&self, phone: DeviceId, thread: String) {
        if let Some(handle) = self.0.handle(&phone) {
            handle.mark_read(thread);
        }
    }

    fn contacts(&self, phone: DeviceId) -> oneshot::Receiver<Result<Vec<Contact>, Error>> {
        let (say, hears) = oneshot::channel();
        self.0.fetch_contacts(phone, move |all| {
            let _ = say.send(all.map(|a| a.to_vec()));
        });
        hears
    }

    fn calls(&self, phone: DeviceId) -> oneshot::Receiver<Result<Vec<CallLogEntry>, Error>> {
        let (say, hears) = oneshot::channel();
        self.0.fetch_calls(phone, move |all| {
            let _ = say.send(all.map(|a| a.to_vec()));
        });
        hears
    }
}

// ---- In the app ----

static PHONES: OnceLock<Arc<Phones>> = OnceLock::new();
static FILE: OnceLock<PathBuf> = OnceLock::new();

/// The iPhones it was on for.
fn read(file: &Path) -> Vec<(DeviceId, Saved)> {
    let kept: File = state_file::read(file).or_default();
    kept.phones.into_iter().filter_map(|s| Some((s.device.parse().ok()?, s))).collect()
}

fn save() {
    let (Some(phones), Some(file)) = (PHONES.get(), FILE.get()) else { return };
    let kept = File { phones: phones.all().values().map(|p| p.saved.clone()).collect() };
    let done =
        if kept.phones.is_empty() && !file.exists() { Ok(()) } else { state_file::write_json(file, &kept) };
    if let Err(e) = done {
        tracing::warn!(error = %e, "can't keep which iPhones give this PC their texts");
    }
}

fn news(phone: DeviceId, what: News) {
    match what {
        News::State => {
            if let Some(phones) = PHONES.get() {
                tracing::info!(phone = %phone.short(), state = ?phones.state(&phone), "an iPhone's texts");
            }
            crate::iphone_bridge::say_state(phone);
        }
        News::Texts => {
            if let Some(node) = core_host::node() {
                node.iphone_texts_changed(phone, None);
            }
        }
        News::Open => {
            if let Some(node) = core_host::node() {
                node.iphone_texts_changed(phone, None);
                node.iphone_calls_changed(phone);
            }
        }
        News::Save => save(),
    }
}

/// This PC's Bluetooth for texts, opened when the first iPhone needs it.
#[cfg(not(target_os = "macos"))]
fn reach() -> Option<Box<dyn Reach>> {
    use nectarlink_iphone_radio::texts::Doors;
    static DOORS: OnceLock<Option<Doors>> = OnceLock::new();
    let doors = DOORS.get_or_init(|| {
        let opened = Doors::open(Arc::new(|from: Option<&str>| said_something(from)));
        opened.map_err(|e| tracing::warn!(error = %e, "no way to an iPhone's texts")).ok()
    });
    doors.as_ref().map(Doors::reach)
}

#[cfg(target_os = "macos")]
fn reach() -> Option<Box<dyn Reach>> {
    let _ = said_something as fn(Option<&str>);
    None
}

/// The iPhone at `address`, or one that wasn't named, says that something came.
fn said_something(address: Option<&str>) {
    let Some(phones) = PHONES.get() else { return };
    let named = |p: &&Phone| address.is_none_or(|a| p.saved.address.eq_ignore_ascii_case(a));
    phones.all().values().filter(named).filter_map(|p| p.handle.as_ref()).for_each(Handle::look);
}

/// Starts it for the iPhones it was on for. The node must run, and the bridges
/// must be read already.
pub fn start(node: &Node, data_dir: &Path) {
    if !crate::iphone_bridge::SUPPORTED || FILE.set(data_dir.join("iphone-texts.json")).is_err() {
        return;
    }
    let phones = Arc::new(Phones { all: Mutex::default(), reach: Box::new(reach), news: Box::new(news) });
    if PHONES.set(phones.clone()).is_err() {
        return;
    }
    node.set_iphone_texts(Arc::new(Hand(phones.clone())));
    let kept = FILE.get().map(|f| read(f)).unwrap_or_default();
    for (phone, saved) in kept {
        // It belongs to the iPhone's Bluetooth: gone with it.
        if crate::iphone_bridge::address(&phone).as_deref() == Some(saved.address.as_str()) {
            phones.add(phone, saved);
            crate::iphone_bridge::say_state(phone);
        }
    }
}

/// Turns it on or off for `phone`, which is set up over Bluetooth.
pub fn set(phone: DeviceId, on: bool) {
    let Some(phones) = PHONES.get() else { return };
    if on {
        let Some(address) = crate::iphone_bridge::address(&phone) else { return };
        phones.add(phone, Saved { device: phone.to_string(), address, texts: false, calls: false });
    } else if !phones.remove(&phone) {
        return;
    }
    save();
    crate::iphone_bridge::say_state(phone);
}

/// The Bluetooth device at `address` is `phone` from now on: turned off for
/// whoever had it, and for `phone` with another one.
pub fn belongs_to(phone: DeviceId, address: &str) {
    let Some(phones) = PHONES.get() else { return };
    let other = |(d, p): (&DeviceId, &Phone)| ((*d == phone) != (p.saved.address == address)).then_some(*d);
    let others: Vec<DeviceId> = phones.all().iter().filter_map(other).collect();
    others.into_iter().for_each(|d| set(d, false));
}

/// Adds how texts and calls stand to how the bridge to `phone` does.
pub fn with(phone: &DeviceId, state: BridgeState) -> BridgeState {
    let parts = PHONES.get().and_then(|p| p.all().get(phone).map(Phone::parts));
    let (map, pbap) = parts.unwrap_or_default();
    BridgeState { map, pbap, ..state }
}

/// How it stands, for the page; `None` while it's off.
pub fn view(phone: &DeviceId) -> Option<serde_json::Value> {
    let all = PHONES.get()?.all();
    let p = all.get(phone)?;
    let (texts, calls) = p.parts();
    Some(serde_json::json!({
        "texts": texts.as_str(),
        "calls": calls.as_str(),
        "here": p.state == State::On,
    }))
}

/// A notification of `app` came from `phone`: with Messages, so did a text.
pub fn notified(phone: &DeviceId, app: &str) {
    if app == MESSAGES_APP
        && let Some(handle) = PHONES.get().and_then(|p| p.handle(phone))
    {
        handle.look();
    }
}

/// A call of `phone` ended: its list has one more.
pub fn call_ended(phone: DeviceId) {
    let Some(phones) = PHONES.get() else { return };
    match phones.all().get_mut(&phone) {
        Some(p) => p.calls = None,
        None => return,
    }
    if let Some(node) = core_host::node() {
        node.iphone_calls_changed(phone);
    }
}

/// The name `phone`'s phone book has for `number`, if it was read.
pub fn name_of(phone: &DeviceId, number: &str) -> Option<String> {
    PHONES.get()?.names(phone).remove(&thread_of(number))
}

/// Tries again at once: the user asked, or this PC woke up.
pub fn refresh() {
    let Some(phones) = PHONES.get() else { return };
    phones.all().values().filter_map(|p| p.handle.as_ref()).for_each(Handle::retry);
}
