// SPDX-License-Identifier: MPL-2.0
//! The doorbell (docs/protocol/doorbell.md): a PC wakes the app of a sleeping
//! iPhone over Bluetooth, so it connects and takes what waits for it.
//!
//! A ring says "connect to me" and nothing else: a counter and a tag only that
//! PC and that iPhone can make. The PC's app has the Bluetooth
//! ([`Doorbell`]); this makes the rings, keeps the keys and decides when one
//! is worth it. The iPhone's app keeps its own key and counters, since iOS can
//! wake it before there's a node: it only needs [`check_ring`] and [`hello`].

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, RwLock},
    time::{Duration, Instant},
};

use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode,
    capabilities::DOORBELL,
    messages::{DoorbellOffer, chat, types},
};
use tokio::sync::{Notify, watch as signal};

use crate::{
    Error, NodeEvent, Result,
    node::Shared,
    session::{REQUEST_TIMEOUT, Session},
    store::Heard,
};

/// The service the PC has, and its two characteristics. Fixed and public.
pub const SERVICE_UUID: &str = "897a1ec5-cd77-489f-bd2e-103751a0e779";
/// PC to iPhone, notified: a ring.
pub const RING_UUID: &str = "8785472e-418d-4a40-9b58-fb6b884b0af1";
/// iPhone to PC, written after each connection: which paired iPhone this is.
pub const HELLO_UUID: &str = "345adffc-753d-4349-9086-27e32313c8e3";

/// Bytes in a ring or a hello: the counter, then the tag.
pub const LEN: usize = 16;
const RING: &[u8] = b"nectarlink-doorbell-v1";
const HELLO: &[u8] = b"nectarlink-doorbell-hello-v1";

/// By itself the PC rings a phone at most this often.
const RING_GAP: Duration = Duration::from_secs(30);
/// Asked for by the user, sooner; still not faster than a tap can bounce.
const WAKE_GAP: Duration = Duration::from_secs(2);
/// How long after a new key was first heard the PC answers each hello with a
/// ring: that's how the iPhone knows, while it's set up, that this is the PC.
const PROVES_FOR: Duration = Duration::from_secs(3 * 60);
/// After a ring nobody came for, the next ones while something still waits.
const RING_AGAIN: [Duration; 4] = [
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(15 * 60),
    Duration::from_secs(60 * 60),
];

// ---- The bytes ----

fn message(key: &[u8; 32], context: &[u8], counter: u64) -> [u8; LEN] {
    let mut hasher = blake3::Hasher::new_keyed(key);
    hasher.update(context);
    hasher.update(&counter.to_le_bytes());
    let mut out = [0; LEN];
    out[..8].copy_from_slice(&counter.to_le_bytes());
    out[8..].copy_from_slice(&hasher.finalize().as_bytes()[..8]);
    out
}

/// The counter of `bytes`, when they were made with `key` for `context` and
/// the counter is above `last`.
fn checked(key: &[u8; 32], context: &[u8], last: u64, bytes: &[u8]) -> Option<u64> {
    let counter = u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
    let expected = message(key, context, counter);
    // Compared whole, whatever differs.
    let same = bytes.len() == LEN && bytes.iter().zip(&expected).fold(0, |d, (a, b)| d | (a ^ b)) == 0;
    (same && counter > last).then_some(counter)
}

/// The counter of a ring made with `key`, or `None` for one that isn't, or
/// isn't newer than `last`, the counter of the last one taken.
pub fn check_ring(key: &[u8; 32], last: u64, ring: &[u8]) -> Option<u64> {
    checked(key, RING, last, ring)
}

/// What the iPhone writes after each connection. The counter is
/// [`next_counter`]'s.
pub fn hello(key: &[u8; 32], counter: u64) -> [u8; LEN] {
    message(key, HELLO, counter)
}

/// The counter after `last`: the time, so one from a database put back from an
/// older copy still goes on; one more than the last when the clock was set back.
pub fn next_counter(last: u64) -> u64 {
    let now = u64::try_from(crate::now_unix_ms()).unwrap_or(0);
    now.max(last.saturating_add(1))
}

// ---- The PC's app ----

/// Why the PC can't be found over Bluetooth now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoBluetooth {
    /// It has none, or none that can do this.
    Missing,
    Off,
}

/// The PC's app, which has the Bluetooth.
pub trait Doorbell: Send + Sync {
    /// Lets `phone` find this PC for a while, to set the doorbell up. May take
    /// some seconds.
    fn show(&self, phone: DeviceId) -> std::result::Result<(), NoBluetooth>;

    /// Sends `ring` to `phone`. False when it isn't connected over Bluetooth
    /// now. Quick: it's handed to the system, not waited for. When that turns
    /// out not to have sent it, `Node::doorbell_missed` says so.
    fn ring(&self, phone: DeviceId, ring: [u8; LEN]) -> bool;

    /// The doorbell of `phone` ended.
    fn forget(&self, phone: DeviceId);
}

/// What the user wants from the phone that's being woken, besides taking what
/// waits for it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Wants {
    /// It should ring, to be found.
    pub ring: bool,
    /// It should unlock this PC.
    pub unlock: bool,
}

/// When a phone was rung, and whether it's worth ringing again.
#[derive(Debug, Default)]
struct Pace {
    /// The last ring by itself, or when the phone was last here.
    last: Option<Instant>,
    /// Rings by itself since then.
    tries: usize,
    /// The last of them reached the phone's Bluetooth.
    reached: bool,
    /// When a new key was first heard.
    new_since: Option<Instant>,
    /// When the newest thing that waited then was queued.
    newest: i64,
    /// It has a session.
    here: bool,
    /// Visits so far ([`Shared::visited`]).
    visits: u64,
    /// Rings so far that never went out ([`Shared::doorbell_missed`]).
    missed: u64,
    /// What still waits stayed behind when it last came by.
    left_over: bool,
    /// The last ring the user asked for, what for, and until when that counts.
    woken: Option<Instant>,
    wants: Option<(Wants, Instant)>,
}

impl Pace {
    /// When the next ring by itself may go. `newest` is when the newest thing
    /// that waits was queued; `None` while nothing waits.
    fn due(&self, newest: Option<i64>, now: Instant) -> Option<Instant> {
        let newest = newest?;
        let Some(last) = self.last else { return Some(now) };
        // Something new is worth a ring of its own.
        let gap = if newest > self.newest || self.tries == 0 {
            RING_GAP
        } else {
            RING_AGAIN[(self.tries - 1).min(RING_AGAIN.len() - 1)]
        };
        Some(last + gap)
    }

    fn rang(&mut self, newest: i64, reached: bool, now: Instant) {
        if newest > self.newest {
            self.tries = 0;
            self.left_over = false;
        }
        self.last = Some(now);
        self.tries += 1;
        self.reached = reached;
        self.newest = newest;
    }

    /// The last ring didn't go out after all.
    fn missed(&mut self) {
        self.missed += 1;
        self.reached = false;
        (self.wants, self.woken) = (None, None);
    }

    /// A session began or ended: what waits after it gets a quick ring again.
    fn is_here(&mut self, here: bool, now: Instant) {
        if self.here != here {
            self.here = here;
            self.last = Some(now);
            self.tries = 0;
            self.reached = false;
            self.left_over = false;
        }
    }

    /// It came by for what waits. Something it leaves behind is too big for a
    /// visit, and the phone said so: that isn't rung for every half minute.
    fn came_by(&mut self, newest: Option<i64>, now: Instant) {
        self.visits += 1;
        self.last = Some(now);
        self.tries = RING_AGAIN.len();
        self.newest = newest.unwrap_or(0);
        self.left_over = true;
    }

    /// The visit ended in the middle: what still waits isn't too big for one.
    fn broke_off(&mut self) {
        self.tries = 1;
        self.left_over = false;
    }

    /// Bluetooth has it back: a ring that found nobody is worth another try at
    /// once. One that reached it isn't: at the edge of reach it comes back all
    /// the time.
    fn in_reach(&mut self) {
        if self.left_over {
            return;
        }
        if self.reached {
            self.tries = 0;
        } else {
            self.last = None;
        }
    }

    /// Whether the phone still has to see that this is the PC it chose.
    fn proves(&self, now: Instant) -> bool {
        self.new_since.is_some_and(|since| now.duration_since(since) < PROVES_FOR)
    }
}

#[derive(Default)]
pub(crate) struct State {
    app: RwLock<Option<Arc<dyn Doorbell>>>,
    paces: Mutex<HashMap<DeviceId, Pace>>,
    /// Something changed: work out again when to ring.
    look: Arc<Notify>,
    /// Some phone's ring didn't go out: whoever waits for one looks.
    misses: signal::Sender<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    fn app(&self) -> Option<Arc<dyn Doorbell>> {
        self.app.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// `peer` has no doorbell any more, or isn't paired: its keys went already.
    pub(crate) fn gone(&self, peer: &DeviceId) {
        lock(&self.paces).remove(peer);
        if let Some(app) = self.app() {
            app.forget(*peer);
        }
    }
}

/// On both sides.
impl Shared {
    /// Ends the doorbell with `peer` here: its keys, and what the app does for it.
    pub(crate) fn forget_doorbell(&self, peer: &DeviceId) {
        if let Err(e) = self.store.forget_doorbell(peer) {
            tracing::warn!(peer = %peer.short(), error = %e, "can't forget a doorbell key");
        }
        self.doorbell.gone(peer);
        self.emit(NodeEvent::DoorbellChanged { device: *peer, set: false });
    }

    /// Ends the doorbell with `peer` on both sides. A device that isn't
    /// connected hears it when it next is.
    pub(crate) async fn end_doorbell(&self, peer: DeviceId) -> Result<()> {
        self.forget_doorbell(&peer);
        self.store.owe_doorbell_end(&peer, true)?;
        if let Some(session) = self.session(&peer) {
            self.send_doorbell_end(&session).await;
        }
        Ok(())
    }

    /// Tells a device that connected that its doorbell ended meanwhile.
    pub(crate) async fn send_doorbell_end(&self, session: &Arc<Session>) {
        if matches!(self.store.owes_doorbell_end(&session.peer), Ok(true))
            && session.send(Envelope::empty(types::DOORBELL_FORGET)).await.is_ok()
        {
            let _ = self.store.owe_doorbell_end(&session.peer, false);
        }
    }

    /// iPhone side: asks `pc` for a new key. The PC can be found over
    /// Bluetooth from then on, for a while. The app keeps the key.
    pub(crate) async fn doorbell_setup(&self, pc: DeviceId) -> Result<[u8; 32]> {
        let session = self.session(&pc).ok_or(Error::Offline)?;
        self.store.owe_doorbell_end(&pc, false)?;
        let reply = session.request(Envelope::empty(types::DOORBELL_SETUP), REQUEST_TIMEOUT).await?;
        reply.expect(types::DOORBELL_OFFER)?;
        let offer: DoorbellOffer = reply.body()?;
        offer.key.try_into().map_err(|_| Error::Protocol("a doorbell key of another length".into()))
    }
}

/// When the PC rings.
impl Shared {
    /// Rings `phone` once. False when there's no doorbell with it, or it isn't
    /// connected over Bluetooth.
    fn ring_once(&self, phone: &DeviceId) -> bool {
        let Some(app) = self.doorbell.app() else { return false };
        let Ok(Some((key, counter))) = self.store.next_ring(phone) else { return false };
        app.ring(*phone, message(&key, RING, counter))
    }

    fn newest_waiting(&self, phone: &DeviceId) -> Option<i64> {
        let notes = matches!(self.offers(phone, chat::CAP), Ok(true));
        self.store.newest_waiting(phone, notes, crate::now_unix_ms()).ok().flatten()
    }

    /// Rings those that something waits for, and says when to look again.
    fn ring_the_waiting(&self) -> Option<Instant> {
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        for peer in self.store.list_peers().unwrap_or_default() {
            let phone = peer.id;
            if !self.doorbell_is_set(&phone) {
                continue;
            }
            let here = self.session(&phone).is_some();
            lock(&self.doorbell.paces).entry(phone).or_default().is_here(here, now);
            // One told to stay disconnected isn't woken by itself.
            if here || !self.reconnects(&phone) {
                continue;
            }
            let Some(newest) = self.newest_waiting(&phone) else { continue };
            let due = |shared: &Self| {
                lock(&shared.doorbell.paces).get(&phone).and_then(|pace| pace.due(Some(newest), now))
            };
            let Some(mut at) = due(self) else { continue };
            if at <= now {
                let misses = |shared: &Self| lock(&shared.doorbell.paces).get(&phone).map_or(0, |p| p.missed);
                let before = misses(self);
                let rang = self.ring_once(&phone);
                tracing::debug!(phone = %phone.short(), rang, "doorbell");
                // Out of reach counts too: it's tried again just as rarely, and
                // at once when Bluetooth has it back (`doorbell_hello`).
                let mut paces = lock(&self.doorbell.paces);
                let pace = paces.entry(phone).or_default();
                let reached = rang && pace.missed == before;
                pace.rang(newest, reached, now);
                drop(paces);
                at = due(self).unwrap_or(now + RING_GAP);
            }
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        next
    }
}

/// Rings by itself, for as long as the node runs: whenever something is queued
/// for a sleeping phone, and again while it still waits.
async fn watch(shared: std::sync::Weak<Shared>) {
    let (mut events, look, cancel) = {
        let Some(shared) = shared.upgrade() else { return };
        (shared.subscribe(), shared.doorbell.look.clone(), shared.cancel.clone())
    };
    loop {
        let next = {
            let Some(shared) = shared.upgrade() else { return };
            // Reads the store: not on a task's own thread.
            tokio::task::spawn_blocking(move || shared.ring_the_waiting()).await.ok().flatten()
        };
        let timer = async {
            match next {
                Some(at) => tokio::time::sleep_until(at.into()).await,
                None => std::future::pending().await,
            }
        };
        let changed = async {
            loop {
                match events.recv().await {
                    Ok(NodeEvent::QueueChanged | NodeEvent::ReconnectChanged { .. }) => return true,
                    // Another round-trip time isn't news.
                    Ok(NodeEvent::LinkChanged { device, .. }) => {
                        let Some(shared) = shared.upgrade() else { return false };
                        let here = shared.session(&device).is_some();
                        if lock(&shared.doorbell.paces).get(&device).is_some_and(|p| p.here != here) {
                            return true;
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => return true,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return false,
                }
            }
        };
        tokio::select! {
            () = cancel.cancelled() => return,
            () = timer => {}
            () = look.notified() => {}
            goes_on = changed => if !goes_on { return },
        }
    }
}

/// What the PC's app does.
impl Shared {
    /// Something that isn't in the send queue waits for a device that isn't connected.
    pub(crate) fn look_at_doorbell(&self) {
        self.doorbell.look.notify_one();
    }

    pub(crate) fn set_doorbell(self: &Arc<Self>, app: Arc<dyn Doorbell>) {
        let first = self.doorbell.app.write().unwrap_or_else(|e| e.into_inner()).replace(app).is_none();
        if first {
            self.runtime.spawn(watch(Arc::downgrade(self)));
        }
    }

    /// The answer to `doorbell.setup`: a new key, once `phone` can find this PC.
    fn offer_doorbell(&self, phone: &DeviceId) -> Envelope {
        let Some(app) = self.doorbell.app().filter(|_| self.we_offer(DOORBELL)) else {
            return Envelope::error(ErrorCode::Unsupported, "no doorbell");
        };
        match app.show(*phone) {
            Ok(()) => {}
            Err(NoBluetooth::Off) => return Envelope::error(ErrorCode::Busy, "bluetooth is off"),
            Err(NoBluetooth::Missing) => return Envelope::error(ErrorCode::Unsupported, "no bluetooth"),
        }
        let key: [u8; 32] = rand::random();
        let offer = self.store.offer_doorbell_key(phone, &key);
        let offer = offer
            .and_then(|()| Ok(Envelope::new(types::DOORBELL_OFFER, &DoorbellOffer { key: key.to_vec() })?));
        offer.unwrap_or_else(|e| {
            tracing::warn!(phone = %phone.short(), error = %e, "can't keep a doorbell key");
            Envelope::error(ErrorCode::Internal, "no key")
        })
    }

    /// Whether `phone` has set its doorbell up: its hello was heard.
    pub(crate) fn doorbell_is_set(&self, phone: &DeviceId) -> bool {
        matches!(self.store.doorbell_key(phone), Ok(Some(_)))
    }

    /// Which paired iPhone wrote `hello`. From then on the key it was made
    /// with is the one that counts, and what waits for it is rung for.
    pub(crate) fn doorbell_hello(&self, hello: &[u8]) -> Option<DeviceId> {
        let (phone, heard) = self.store.list_peers().ok()?.into_iter().find_map(|peer| {
            let heard =
                self.store.take_doorbell_hello(&peer.id, |key, last| checked(key, HELLO, last, hello));
            Some((peer.id, heard.ok()??))
        })?;
        if heard == Heard::NewKey {
            let (here, now) = (self.session(&phone).is_some(), Instant::now());
            let mut paces = lock(&self.doorbell.paces);
            let pace = paces.entry(phone).or_default();
            // It's set up with the app open. Noted now, or nobody would notice it leave.
            pace.is_here(here, now);
            pace.new_since = Some(now);
            drop(paces);
            self.emit(NodeEvent::DoorbellChanged { device: phone, set: true });
        }
        Some(phone)
    }

    /// The app can ring `phone` from now on: it said hello. While its doorbell
    /// is new it gets a ring for that, which only this PC can make.
    pub(crate) fn doorbell_ready(&self, phone: &DeviceId) {
        let proves = {
            let now = Instant::now();
            let mut paces = lock(&self.doorbell.paces);
            let pace = paces.entry(*phone).or_default();
            pace.in_reach();
            let proves = pace.proves(now);
            if proves {
                // What waits rings a while after this one.
                pace.last = Some(now);
            }
            proves
        };
        if proves && !self.ring_once(phone) {
            tracing::info!(phone = %phone.short(), "a new doorbell got no first ring");
        }
        self.doorbell.look.notify_one();
    }

    /// The app was told to ring `phone`, and the system didn't send it: whoever
    /// waits for the iPhone needn't any longer.
    pub(crate) fn doorbell_missed(&self, phone: &DeviceId) {
        tracing::info!(phone = %phone.short(), "a ring didn't go out");
        lock(&self.doorbell.paces).entry(*phone).or_default().missed();
        self.doorbell.misses.send_replace(());
    }

    /// `phone` came by for what waits for it, without a session: it was woken.
    // The visit itself is `node/visit.rs`.
    #[allow(dead_code)]
    pub(crate) fn visited(&self, phone: &DeviceId) {
        let newest = self.newest_waiting(phone);
        lock(&self.doorbell.paces).entry(*phone).or_default().came_by(newest, Instant::now());
        self.doorbell.look.notify_one();
        self.emit(NodeEvent::Visited { device: *phone });
    }

    /// The visit of `phone` was cut off before everything that fits it was
    /// handed over: it's rung for again soon, not in an hour.
    pub(crate) fn visit_broke_off(&self, phone: &DeviceId) {
        if let Some(pace) = lock(&self.doorbell.paces).get_mut(phone) {
            pace.broke_off();
        }
        self.doorbell.look.notify_one();
    }

    /// What `phone` was woken for, while the user still waits for it.
    #[allow(dead_code)]
    pub(crate) fn doorbell_wants(&self, phone: &DeviceId) -> Wants {
        let paces = lock(&self.doorbell.paces);
        let wants = paces.get(phone).and_then(|pace| pace.wants);
        wants.filter(|(_, until)| *until > Instant::now()).map(|(wants, _)| wants).unwrap_or_default()
    }

    /// Whether an unlock could follow. Otherwise its owner would be asked to open the app for
    /// one that's refused.
    fn may_unlock_when_woken(&self, phone: &DeviceId) -> bool {
        self.toggle_on(phone, crate::unlock::TOGGLE) && self.reconnects(phone)
    }

    /// Rings `phone` so its owner can unlock this PC, which waits `within` for
    /// that. False when it can't be rung.
    pub(crate) fn call_for_unlock(&self, phone: &DeviceId, within: Duration) -> bool {
        if !self.doorbell_is_set(phone) || !self.may_unlock_when_woken(phone) {
            return false;
        }
        let wants = Wants { ring: false, unlock: true };
        lock(&self.doorbell.paces).entry(*phone).or_default().wants = Some((wants, Instant::now() + within));
        self.ring_once(phone)
    }

    /// Wakes `phone` for the user and waits until it came, `within` at most.
    pub(crate) async fn ring_doorbell(&self, phone: DeviceId, wants: Wants, within: Duration) -> Result<()> {
        if self.session(&phone).is_some() {
            return Ok(());
        }
        if !self.doorbell_is_set(&phone) {
            return Err(Error::Unsupported);
        }
        if wants.unlock && !self.may_unlock_when_woken(&phone) {
            return Err(Error::Denied);
        }
        let mut events = self.subscribe();
        let mut misses = self.doorbell.misses.subscribe();
        let now = Instant::now();
        let (visits, missed, again) = {
            let mut paces = lock(&self.doorbell.paces);
            let pace = paces.entry(phone).or_default();
            pace.wants = Some((wants, now + within));
            let again = pace.woken.is_some_and(|last| now.duration_since(last) < WAKE_GAP);
            if !again {
                pace.woken = Some(now);
            }
            (pace.visits, pace.missed, again)
        };
        if !again && !self.ring_once(&phone) {
            if let Some(pace) = lock(&self.doorbell.paces).get_mut(&phone) {
                (pace.wants, pace.woken) = (None, None);
            }
            return Err(Error::Offline);
        }
        let came = || {
            self.session(&phone).is_some()
                || lock(&self.doorbell.paces).get(&phone).is_some_and(|pace| pace.visits != visits)
        };
        let comes = async {
            while !came() {
                if lock(&self.doorbell.paces).get(&phone).is_none_or(|pace| pace.missed != missed) {
                    return Err(Error::Offline);
                }
                tokio::select! {
                    event = events.recv() => {
                        if matches!(event, Err(tokio::sync::broadcast::error::RecvError::Closed)) {
                            return Err(Error::Offline);
                        }
                    }
                    _ = misses.changed() => {}
                }
            }
            Ok(())
        };
        tokio::time::timeout(within, comes).await.unwrap_or(Err(Error::Timeout))
    }
}

/// Handles `doorbell.*`. Returns false for other types.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    match env.t.as_str() {
        types::DOORBELL_SETUP => {
            let shared = shared.clone();
            let offered = tokio::task::spawn_blocking(move || shared.offer_doorbell(&peer)).await;
            let reply = offered.unwrap_or_else(|_| Envelope::error(ErrorCode::Internal, "no doorbell"));
            session.send(reply.reply_to(env.id)).await?;
        }
        types::DOORBELL_FORGET => {
            let shared_ = shared.clone();
            let _ = tokio::task::spawn_blocking(move || shared_.forget_doorbell(&peer)).await;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_is_a_counter_and_a_tag_only_the_two_can_make() {
        let key = [7; 32];
        let ring = message(&key, RING, 5);
        assert_eq!(ring[..8], 5u64.to_le_bytes());
        // Worked out apart from the code: BLAKE3 keyed, over the words and the counter.
        let mut text = RING.to_vec();
        text.extend(5u64.to_le_bytes());
        assert_eq!(ring[8..], blake3::keyed_hash(&key, &text).as_bytes()[..8]);

        assert_eq!(check_ring(&key, 4, &ring), Some(5));
        assert_eq!(check_ring(&key, 5, &ring), None, "heard before");
        assert_eq!(check_ring(&[8; 32], 4, &ring), None, "another PC's");
        assert_eq!(check_ring(&key, 0, &hello(&key, 5)), None, "a hello is no ring");
        for at in 0..LEN {
            let mut other = ring;
            other[at] ^= 1;
            assert_eq!(check_ring(&key, 4, &other), None, "byte {at}");
            assert_eq!(check_ring(&key, 0, &ring[..at]), None, "cut at {at}");
        }
        assert_eq!(check_ring(&key, 0, &[ring.as_slice(), &[0]].concat()), None);
    }

    #[test]
    fn a_counter_is_the_time_and_never_goes_back() {
        let now = u64::try_from(crate::now_unix_ms()).unwrap();
        assert!((now..now + 60_000).contains(&next_counter(0)));
        assert_eq!(next_counter(u64::MAX / 2), u64::MAX / 2 + 1, "the clock was set back");
    }

    #[test]
    fn it_rings_at_once_then_ever_more_rarely() {
        let start = Instant::now();
        let mut pace = Pace::default();
        assert_eq!(pace.due(None, start), None, "nothing waits");
        assert_eq!(pace.due(Some(1), start), Some(start));
        pace.rang(1, true, start);
        for minutes in [1, 5, 15, 60, 60] {
            let last = pace.last.unwrap();
            let due = pace.due(Some(1), last).unwrap();
            assert_eq!(due - last, Duration::from_secs(minutes * 60));
            pace.rang(1, false, due);
        }
        // Something new doesn't wait an hour, and neither does an iPhone that
        // Bluetooth has back.
        let last = pace.last.unwrap();
        assert_eq!(pace.due(Some(2), last), Some(last + RING_GAP));
        pace.in_reach();
        assert_eq!(pace.due(Some(1), last), Some(last));
    }

    #[test]
    fn what_waits_after_it_was_here_gets_a_quick_ring() {
        let start = Instant::now();
        let mut pace = Pace::default();
        for _ in 0..4 {
            pace.rang(1, true, start);
        }
        pace.is_here(true, start);
        let left = start + Duration::from_secs(5);
        pace.is_here(false, left);
        assert_eq!(pace.due(Some(1), left), Some(left + RING_GAP));
        // Said again, it changes nothing.
        pace.is_here(false, left + Duration::from_secs(9));
        assert_eq!(pace.due(Some(1), left), Some(left + RING_GAP));
    }

    #[test]
    fn what_a_visit_leaves_behind_is_rung_for_once_an_hour() {
        let start = Instant::now();
        let mut pace = Pace::default();
        pace.rang(7, true, start);
        pace.came_by(Some(7), start);
        let hour = Duration::from_secs(60 * 60);
        assert_eq!(pace.due(Some(7), start), Some(start + hour));
        pace.in_reach();
        assert_eq!(pace.due(Some(7), start), Some(start + hour), "Bluetooth came back");
        assert_eq!(pace.due(Some(8), start), Some(start + RING_GAP), "something new");
    }

    #[test]
    fn something_new_after_a_visit_or_backoff_starts_its_own_pace() {
        let start = Instant::now();
        let mut pace = Pace::default();
        pace.rang(7, true, start);
        pace.came_by(Some(7), start);
        let next = start + RING_GAP;
        pace.rang(8, false, next);
        assert_eq!(pace.due(Some(8), next), Some(next + RING_AGAIN[0]));
        pace.in_reach();
        assert_eq!(pace.due(Some(8), next), Some(next), "Bluetooth came back for the new one");

        // After full backoff on one item, a newer item also restarts at RING_AGAIN[0].
        let mut pace = Pace::default();
        for _ in 0..=RING_AGAIN.len() {
            pace.rang(1, true, start);
        }
        pace.rang(2, true, next);
        assert_eq!(pace.due(Some(2), next), Some(next + RING_AGAIN[0]));
    }

    /// At the edge of reach Bluetooth has it back every few seconds.
    #[test]
    fn an_iphone_that_comes_and_goes_isnt_rung_each_time() {
        let start = Instant::now();
        let mut pace = Pace::default();
        pace.rang(1, false, start);
        pace.in_reach();
        assert_eq!(pace.due(Some(1), start), Some(start), "nobody heard the last one");
        pace.rang(1, true, start);
        for _ in 0..5 {
            pace.in_reach();
            assert_eq!(pace.due(Some(1), start), Some(start + RING_GAP));
        }
        // It was taken for sent, and wasn't.
        pace.rang(1, true, start);
        pace.missed();
        pace.in_reach();
        assert_eq!(pace.due(Some(1), start), Some(start));
    }

    #[test]
    fn a_visit_that_was_cut_off_doesnt_wait_an_hour() {
        let start = Instant::now();
        let mut pace = Pace::default();
        pace.came_by(Some(7), start);
        pace.broke_off();
        assert_eq!(pace.due(Some(7), start), Some(start + RING_AGAIN[0]));
        pace.in_reach();
        assert_eq!(pace.due(Some(7), start), Some(start), "or until Bluetooth has it back");
    }

    #[test]
    fn a_new_doorbell_proves_itself_for_three_minutes() {
        let start = Instant::now();
        let mut pace = Pace::default();
        assert!(!pace.proves(start));
        pace.new_since = Some(start);
        assert!(pace.proves(start) && pace.proves(start + PROVES_FOR - Duration::from_secs(1)));
        assert!(!pace.proves(start + PROVES_FOR));
    }
}
