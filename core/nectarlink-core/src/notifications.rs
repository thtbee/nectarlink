// SPDX-License-Identifier: MPL-2.0
//! Notification mirroring (docs/protocol/notifications.md).
//!
//! On the phone, [`Feed`] holds the notifications currently showing (as the
//! app reports them) and keeps every allowed PC in sync: a snapshot when a
//! session starts or the user changes what that PC may see, then each post
//! and removal. On the PC, incoming events become [`NodeEvent`]s, and the
//! user's dismissals, replies and actions go back as requests.

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, Mutex},
};

use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode,
    messages::{
        DeviceKind, Notification, NotifyAction, NotifyActionChat, NotifyHide, NotifyHold, NotifyKey,
        NotifySnapshot, notify_limits::SNAPSHOT_ITEMS, types,
    },
};

use crate::{
    Result,
    events::NodeEvent,
    features::{Role, role_of},
    node::Shared,
    session::Session,
};

/// The device toggle that allows notifications for a device.
pub(crate) const TOGGLE: &str = "notifications";
/// Offered by phones and tablets that show a paired device's notifications.
pub const SHOW: &str = "notify.show";
/// Understands `notify.hide`: keeps the notifications of apps a PC hides (#701).
pub const HIDE: &str = "notify.hide";
/// Takes `notify.posted.same_pictures`: keeps a notification's picture and
/// avatars across its updates, so a phone needn't send them again each time.
pub const SAME_PICTURES: &str = types::NOTIFY_POSTED_SAME_PICTURES;
/// Gives conversations their ID, and checks which chat a reply or button is for.
pub const CHAT_ID: &str = "notify.chat_id";

/// A snapshot stays well under the 1 MiB frame limit (v0 §3).
const SNAPSHOT_BUDGET: usize = 768 * 1024;
/// Maximum cached app icons in memory.
const MAX_CACHED_ICONS: usize = 256;
/// How many notifications past a snapshot's worth are remembered as still in the shade.
const MAX_DROPPED: usize = 200;
/// Phone side: past this many notifications remembered for one session, the
/// pictures each got are forgotten, and the next posts send theirs again.
const MAX_SENT_PICTURES: usize = 2 * SNAPSHOT_ITEMS;

/// Dismissals sent to one device at a time; the rest wait their turn. A
/// device runs only so many requests like these at once and turns the rest
/// away, so clearing a long list in one go left most of it on the phone
/// (#1209).
pub(crate) const DISMISSALS_AT_ONCE: usize = 8;

/// Why the phone couldn't dismiss a notification or run its action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationError {
    /// The notification or action no longer exists.
    NotFound,
    /// This device can't do it (e.g. no notification access).
    Unsupported,
    /// Anything else; the string is for logs and never holds content.
    Failed(String),
}

/// The phone's current notifications, plus app icons for sending once per
/// session.
#[derive(Default)]
pub(crate) struct Feed {
    /// On a PC: phones have been asked to hold their notifications, and any
    /// still arriving are dropped.
    holding: std::sync::atomic::AtomicBool,
    inner: Mutex<FeedState>,
}

#[derive(Default)]
struct FeedState {
    /// Set once the app reports notifications: only a device that mirrors
    /// its notifications sends snapshots.
    active: bool,
    items: HashMap<String, Notification>,
    /// Ones that made room here but are still in the phone's shade, with their app: when
    /// they go there, they go on the PCs too.
    dropped: VecDeque<(String, String)>,
    icons: HashMap<String, Vec<u8>>,
    peer_icons: HashMap<(DeviceId, String), Vec<u8>>,
    /// On a phone: the apps each PC hides, read from the store once.
    hidden: HashMap<DeviceId, BTreeSet<String>>,
    /// On a PC: the apps hidden here, once the app has said (`None` before:
    /// nothing is sent, so a phone keeps what it was last told).
    hiding: Option<BTreeSet<String>>,
    /// On a PC: the picture and avatars each phone's notifications last came
    /// with, put back into an update that leaves them out.
    kept: HashMap<(DeviceId, String), Pictures>,
    /// On a PC: what each phone's notifications show, to say which one a reply or a
    /// button is meant for.
    shown: HashMap<(DeviceId, String), NotificationShown>,
    /// The turns for dismissals going to each device ([`DISMISSALS_AT_ONCE`]).
    dismiss_turns: HashMap<DeviceId, Arc<tokio::sync::Semaphore>>,
}

/// What a notification shows, as far as a reply or a button depends on it: an app can show
/// another chat in the same notification later.
#[derive(Clone)]
pub struct NotificationShown {
    chat: Option<NotifyActionChat>,
    title: String,
    /// Each button's ID and title.
    buttons: Vec<(String, String)>,
}

/// Never prints whose chat it is (protocol v0 §11).
impl std::fmt::Debug for NotificationShown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationShown").finish_non_exhaustive()
    }
}

impl NotificationShown {
    /// Whether `now`, the same notification later, still is about this chat: by the chat when
    /// both say which, else by the title.
    pub fn is_still(&self, now: &Notification) -> bool {
        match (&self.chat, &now.conversation) {
            (Some(chat), Some(c)) => chat.is_still(c),
            _ => self.title.trim() == now.title.as_deref().unwrap_or_default().trim(),
        }
    }

    /// The chat, and for a button (not a reply) the title of `action`, to send with it.
    pub(crate) fn asked(&self, action: &str, reply: bool) -> (Option<NotifyActionChat>, Option<String>) {
        let label = self.buttons.iter().find(|(id, _)| !reply && id == action).map(|(_, t)| t.clone());
        (self.chat.clone(), label)
    }

    pub fn of(n: &Notification) -> Self {
        Self {
            title: n.title.clone().unwrap_or_default(),
            chat: n.conversation.as_ref().map(|c| NotifyActionChat {
                id: c.id.clone(),
                title: c.title.clone(),
                group: c.group,
            }),
            buttons: n.actions.iter().filter(|a| !a.reply).map(|a| (a.id.clone(), a.title.clone())).collect(),
        }
    }
}

/// `n` as a peer without [`CHAT_ID`] gets it.
fn without_chat_id(mut n: Notification) -> Notification {
    if let Some(c) = n.conversation.as_mut() {
        c.id = None;
        c.unnamed = false;
    }
    n
}

/// A notification's picture and avatars, as it last came.
#[derive(Clone)]
struct Pictures {
    image: Option<Vec<u8>>,
    avatar: Option<Vec<u8>>,
    /// Each message's avatar, in order.
    avatars: Vec<Option<Vec<u8>>>,
}

impl Pictures {
    /// What `n` shows, or `None` when it has no picture or avatar at all.
    fn of(n: &Notification) -> Option<Pictures> {
        let conversation = n.conversation.as_ref();
        let pictures = Pictures {
            image: n.image.clone(),
            avatar: conversation.and_then(|c| c.avatar.clone()),
            avatars: conversation
                .map(|c| c.messages.iter().map(|m| m.avatar.clone()).collect())
                .unwrap_or_default(),
        };
        let any = pictures.image.is_some()
            || pictures.avatar.is_some()
            || pictures.avatars.iter().any(Option::is_some);
        any.then_some(pictures)
    }

    /// Puts these back into `n`, which came without them. The phone leaves
    /// them out only when they're the same, its messages included (see
    /// [`pictures_hash`]), so each message gets the avatar at its place.
    fn put_back(&self, n: &mut Notification) {
        if n.image.is_none() {
            n.image.clone_from(&self.image);
        }
        if let Some(c) = n.conversation.as_mut() {
            if c.avatar.is_none() {
                c.avatar.clone_from(&self.avatar);
            }
            if c.messages.len() == self.avatars.len() {
                for (m, avatar) in c.messages.iter_mut().zip(&self.avatars) {
                    if m.avatar.is_none() {
                        m.avatar.clone_from(avatar);
                    }
                }
            }
        }
    }
}

/// A fingerprint of `n`'s picture and avatars, each message's in its place;
/// `None` when it has none.
fn pictures_hash(n: &Notification) -> Option<u64> {
    let conversation = n.conversation.as_ref();
    let any = n.image.is_some()
        || conversation.is_some_and(|c| c.avatar.is_some() || c.messages.iter().any(|m| m.avatar.is_some()));
    if !any {
        return None;
    }
    let mut h = DefaultHasher::new();
    n.image.hash(&mut h);
    conversation.map(|c| &c.avatar).hash(&mut h);
    if let Some(c) = conversation {
        c.messages.len().hash(&mut h);
        for m in &c.messages {
            m.avatar.hash(&mut h);
        }
    }
    Some(h.finish())
}

/// `n` without its picture and avatars.
fn without_pictures(mut n: Notification) -> Notification {
    n.image = None;
    if let Some(c) = n.conversation.as_mut() {
        c.avatar = None;
        for m in &mut c.messages {
            m.avatar = None;
        }
    }
    n
}

/// Phone side: whether a post of `key` with pictures `hash` can leave them out
/// for a peer: only for one that `keeps` them across updates, and only when
/// they're what it got last time. A peer from before gets them every time,
/// and nothing is noted for it.
fn leaves_out_pictures(keeps: bool, sent: &mut HashMap<String, u64>, key: &str, hash: Option<u64>) -> bool {
    keeps && same_pictures_as_sent(sent, key, hash)
}

/// Phone side: notes the pictures (`hash`) a peer that keeps them gets with
/// the notification `key` now, in `sent` (what it got with each). Whether
/// they're what it got last time, so they can be left out.
fn same_pictures_as_sent(sent: &mut HashMap<String, u64>, key: &str, hash: Option<u64>) -> bool {
    let Some(hash) = hash else {
        sent.remove(key);
        return false;
    };
    if sent.len() >= MAX_SENT_PICTURES && !sent.contains_key(key) {
        sent.clear();
    }
    sent.insert(key.to_owned(), hash) == Some(hash)
}

impl Feed {
    pub(crate) fn is_holding(&self) -> bool {
        self.holding.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, FeedState> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_active(&self) -> bool {
        self.lock().active
    }

    /// Records an app icon received from a peer and returns the cached icon
    /// for `(peer, app)` when `incoming` is `None`.
    fn peer_icon(&self, peer: DeviceId, app: &str, incoming: Option<&[u8]>) -> Option<Vec<u8>> {
        let mut state = self.lock();
        let key = (peer, app.to_owned());
        if let Some(icon) = incoming {
            if !state.peer_icons.contains_key(&key)
                && state.peer_icons.len() >= MAX_CACHED_ICONS
                && let Some(evict) = state.peer_icons.keys().next().cloned()
            {
                state.peer_icons.remove(&evict);
            }
            state.peer_icons.insert(key, icon.to_vec());
            Some(icon.to_vec())
        } else {
            state.peer_icons.get(&key).cloned()
        }
    }

    pub(crate) fn clear_peer(&self, peer: &DeviceId) {
        let mut state = self.lock();
        state.peer_icons.retain(|(p, _), _| p != peer);
        state.kept.retain(|(p, _), _| p != peer);
        state.shown.retain(|(p, _), _| p != peer);
        state.hidden.remove(peer);
        state.dismiss_turns.remove(peer);
    }

    /// Waits for a turn to send `peer` a dismissal, held until the answer is
    /// in: a burst (Clear all, a whole app, the PC's own notification centre
    /// cleared) goes out [`DISMISSALS_AT_ONCE`] at a time.
    pub(crate) async fn dismiss_turn(&self, peer: DeviceId) -> Option<tokio::sync::OwnedSemaphorePermit> {
        let turns = self
            .lock()
            .dismiss_turns
            .entry(peer)
            .or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(DISMISSALS_AT_ONCE)))
            .clone();
        turns.acquire_owned().await.ok()
    }

    pub(crate) fn clear_all(&self) {
        let mut state = self.lock();
        state.items.clear();
        state.icons.clear();
        state.peer_icons.clear();
        state.kept.clear();
        state.shown.clear();
    }

    /// On a PC: notes what `n` from `peer` shows. At most a snapshot's worth for each phone.
    fn note_shown(&self, peer: DeviceId, n: &Notification) {
        let mut state = self.lock();
        let key = (peer, n.key.clone());
        if !state.shown.contains_key(&key)
            && state.shown.keys().filter(|(p, _)| *p == peer).count() >= SNAPSHOT_ITEMS
            && let Some(evict) = state.shown.keys().find(|(p, _)| *p == peer).cloned()
        {
            state.shown.remove(&evict);
        }
        state.shown.insert(key, NotificationShown::of(n));
    }

    /// On a PC: what a snapshot from `peer` shows replaces what was noted for it.
    fn note_snapshot_shown(&self, peer: DeviceId, items: &[Notification]) {
        let mut state = self.lock();
        state.shown.retain(|(p, _), _| *p != peer);
        for n in items.iter().take(SNAPSHOT_ITEMS) {
            state.shown.insert((peer, n.key.clone()), NotificationShown::of(n));
        }
    }

    /// On a PC: the chat the notification `key` from `peer` shows here, and for a
    /// button (not a reply) the title of `action`, to send with it.
    pub(crate) fn shown_as(
        &self,
        peer: DeviceId,
        key: &str,
        action: &str,
        reply: bool,
    ) -> (Option<NotifyActionChat>, Option<String>) {
        let state = self.lock();
        state.shown.get(&(peer, key.to_owned())).map_or((None, None), |shown| shown.asked(action, reply))
    }

    /// On a phone: whether the notification a PC acts on still shows the chat and the
    /// button that PC saw. One not kept here is left to the platform to find.
    fn is_as_shown(&self, asked: &NotifyAction) -> bool {
        let state = self.lock();
        let Some(now) = state.items.get(&asked.key) else { return true };
        let same_chat = asked
            .chat
            .as_ref()
            .is_none_or(|chat| now.conversation.as_ref().is_some_and(|c| chat.is_still(c)));
        let same_button = asked.label.as_ref().is_none_or(|label| {
            now.actions.iter().find(|a| a.id == asked.action).is_none_or(|a| &a.title == label)
        });
        same_chat && same_button
    }

    /// On a PC: keeps the pictures `n` came with from `peer`, for updates
    /// that leave them out. At most a snapshot's worth for each phone.
    fn keep_pictures(&self, peer: DeviceId, n: &Notification) {
        let mut state = self.lock();
        let key = (peer, n.key.clone());
        let Some(pictures) = Pictures::of(n) else {
            state.kept.remove(&key);
            return;
        };
        if !state.kept.contains_key(&key)
            && state.kept.keys().filter(|(p, _)| *p == peer).count() >= SNAPSHOT_ITEMS
            && let Some(evict) = state.kept.keys().find(|(p, _)| *p == peer).cloned()
        {
            state.kept.remove(&evict);
        }
        state.kept.insert(key, pictures);
    }

    /// On a PC: what a snapshot from `peer` shows replaces what was kept for it.
    fn keep_snapshot_pictures(&self, peer: DeviceId, items: &[Notification]) {
        let mut state = self.lock();
        state.kept.retain(|(p, _), _| *p != peer);
        for n in items.iter().take(SNAPSHOT_ITEMS) {
            if let Some(pictures) = Pictures::of(n) {
                state.kept.insert((peer, n.key.clone()), pictures);
            }
        }
    }

    /// On a PC: a notification from `peer` went away.
    fn forget_pictures(&self, peer: DeviceId, key: &str) {
        let key = (peer, key.to_owned());
        let mut state = self.lock();
        state.kept.remove(&key);
        state.shown.remove(&key);
    }

    /// On a PC: puts back the pictures kept for `n` from `peer`. Without any
    /// (none came, or they were let go), it stays without.
    fn put_back_pictures(&self, peer: DeviceId, n: &mut Notification) {
        if let Some(pictures) = self.lock().kept.get(&(peer, n.key.clone())) {
            pictures.put_back(n);
        }
    }

    /// Stores a notification (its icon separately); returns it without the
    /// icon, sanitized, or `None` if it can't be shown or there's nothing new
    /// to send (see [`unchanged_repost`]).
    fn post(&self, notification: Notification) -> Option<Notification> {
        let mut n = notification.sanitized()?;
        let icon = n.icon.take();
        let mut state = self.lock();
        state.active = true;
        if state.items.get(&n.key).is_some_and(|before| unchanged_repost(before, &n)) {
            return None;
        }
        if let Some(icon) = icon {
            if !state.icons.contains_key(&n.app)
                && state.icons.len() >= MAX_CACHED_ICONS
                && let Some(evict) = state.icons.keys().next().cloned()
            {
                state.icons.remove(&evict);
            }
            state.icons.insert(n.app.clone(), icon);
        }
        while state.items.len() >= SNAPSHOT_ITEMS && !state.items.contains_key(&n.key) {
            // One that's still going on (a call, a download) stays longest.
            let oldest = state
                .items
                .iter()
                .min_by_key(|(_, item)| (item.ongoing || item.live.is_some(), item.when))
                .map(|(k, _)| k.clone());
            let Some(oldest) = oldest.and_then(|key| state.items.remove(&key)) else { break };
            if state.dropped.len() >= MAX_DROPPED {
                state.dropped.pop_front();
            }
            state.dropped.push_back((oldest.key, oldest.app));
        }
        state.items.insert(n.key.clone(), n.clone());
        Some(n)
    }

    /// The app of the notification `key` showing now, if there's one.
    fn app_of(&self, key: &str) -> Option<String> {
        self.lock().items.get(key).map(|n| n.app.clone())
    }

    /// Forgets a notification; returns its app, or `None` if it wasn't here.
    fn remove(&self, key: &str) -> Option<String> {
        let mut state = self.lock();
        state.active = true;
        let dropped = state.dropped.iter().position(|(k, _)| k == key);
        let dropped = dropped.and_then(|at| state.dropped.remove(at)).map(|(_, app)| app);
        state.items.remove(key).map(|n| n.app).or(dropped)
    }

    fn reset(&self, items: Vec<Notification>) {
        let mut state = self.lock();
        state.active = true;
        state.items.clear();
        state.dropped.clear();
        for n in items.into_iter().filter_map(Notification::sanitized) {
            let mut n = n;
            if let Some(icon) = n.icon.take() {
                state.icons.insert(n.app.clone(), icon);
            }
            state.items.insert(n.key.clone(), n);
        }
    }

    /// The newest notifications that fit a frame, each app's icon attached
    /// once unless `session` already got it. For a peer that `keeps_pictures`,
    /// notes what each one's pictures were, so updates can leave the same ones out.
    /// A peer without [`CHAT_ID`] (`chat_ids` false) gets no conversation IDs.
    fn snapshot(
        &self,
        session: &Session,
        hidden: &BTreeSet<String>,
        keeps_pictures: bool,
        chat_ids: bool,
    ) -> NotifySnapshot {
        let state = self.lock();
        let mut items: Vec<&Notification> =
            state.items.values().filter(|n| !hidden.contains(&n.app)).collect();
        items.sort_by(|a, b| {
            b.live
                .is_some()
                .cmp(&a.live.is_some())
                .then_with(|| b.when.cmp(&a.when))
                .then_with(|| a.key.cmp(&b.key))
        });
        let mut sent = session.sent_icons();
        let mut budget = SNAPSHOT_BUDGET;
        let mut out = Vec::new();
        for n in items.into_iter().take(SNAPSHOT_ITEMS) {
            let n = if chat_ids { n.clone() } else { without_chat_id(n.clone()) };
            let Some(mut n) = fitted(n, budget) else { continue };
            budget -= approx_size(&n);
            if !sent.contains(&n.app)
                && let Some(icon) = state.icons.get(&n.app)
                && icon.len() <= budget
            {
                budget -= icon.len();
                sent.insert(n.app.clone());
                n.icon = Some(icon.clone());
            }
            out.push(n);
        }
        drop(sent);
        // Same lock order as everywhere: the feed, then the session.
        let mut sent_pictures = session.sent_pictures();
        sent_pictures.clear();
        if keeps_pictures {
            for n in &out {
                if let Some(hash) = pictures_hash(n) {
                    sent_pictures.insert(n.key.clone(), hash);
                }
            }
        }
        NotifySnapshot { items: out }
    }

    /// `n` with its app icon attached if `session` hasn't had it yet.
    fn for_session(&self, n: &Notification, session: &Session, chat_ids: bool) -> Notification {
        let mut n = if chat_ids { n.clone() } else { without_chat_id(n.clone()) };
        // Same lock order as `snapshot`: the feed, then the session.
        let icon = self.lock().icons.get(&n.app).cloned();
        if let Some(icon) = icon
            && session.sent_icons().insert(n.app.clone())
        {
            n.icon = Some(icon);
        }
        n
    }
}

/// `n` with as many of its pictures as `budget` has room for, or `None` if even its text
/// is too much. A busy group carries an avatar with every message: it's still worth having
/// without them, as the PC takes what's missing from a snapshot for gone.
fn fitted(mut n: Notification, budget: usize) -> Option<Notification> {
    if approx_size(&n) > budget {
        n.image = None;
    }
    if approx_size(&n) > budget
        && let Some(chat) = &mut n.conversation
    {
        chat.avatar = None;
        chat.messages.iter_mut().for_each(|m| m.avatar = None);
    }
    (approx_size(&n) <= budget).then_some(n)
}

/// Whether `items`, a phone's snapshot, may leave out some of what it shows: there are as
/// many as fit, or it's over half of what a phone sends at most. A phone on 0.1.7 stopped at
/// the first one that didn't fit.
fn may_be_cut_short(items: &[Notification]) -> bool {
    let size = |n: &Notification| approx_size(n) + n.icon.as_ref().map_or(0, Vec::len);
    items.len() >= SNAPSHOT_ITEMS || items.iter().map(size).sum::<usize>() > SNAPSHOT_BUDGET / 2
}

/// Encoded size, roughly (text plus a little CBOR overhead per field).
fn approx_size(n: &Notification) -> usize {
    let text = [&n.title, &n.text, &n.sub].iter().map(|s| s.as_ref().map_or(0, String::len)).sum::<usize>();
    let actions = n.actions.iter().map(|a| a.id.len() + a.title.len() + 16).sum::<usize>();
    let live = n.live.as_ref().map_or(0, |l| {
        l.chip.as_ref().map_or(0, String::len) + (l.segments.len() + l.points.len()) * 16 + 32
    });
    let conv = n.conversation.as_ref().map_or(0, |c| {
        c.title.len()
            + c.avatar.as_ref().map_or(0, Vec::len)
            + c.messages
                .iter()
                .map(|m| {
                    m.sender.as_ref().map_or(0, String::len)
                        + m.text.len()
                        + m.avatar.as_ref().map_or(0, Vec::len)
                        + 32
                })
                .sum::<usize>()
            + 32
    });
    n.key.len()
        + n.app.len()
        + n.app_name.len()
        + text
        + actions
        + live
        + conv
        + n.image.as_ref().map_or(0, Vec::len)
        + 64
}

impl Shared {
    /// Whether the user allows notifications for `peer` on this device.
    pub(crate) fn notifications_allowed(&self, peer: &DeviceId) -> bool {
        self.toggle_on(peer, TOGGLE)
    }

    /// Sessions that should get this phone's notifications: connected
    /// devices that show them (PCs, and phones or tablets that offer
    /// `notify.show`) and the user allows.
    fn notification_targets(&self) -> Vec<Arc<Session>> {
        self.live_sessions()
            .into_iter()
            .filter(|s| {
                self.shows_notifications(&s.peer)
                    && self.notifications_allowed(&s.peer)
                    && !self.notifications_held(s)
            })
            .collect()
    }

    /// Whether `peer` keeps a notification's pictures across its updates
    /// ([`SAME_PICTURES`]). One from before (0.1.6 and earlier) gets them
    /// with every post, as it always did.
    fn keeps_pictures(&self, peer: &DeviceId) -> bool {
        self.store.peer(peer).ok().flatten().is_some_and(|p| p.caps.contains(SAME_PICTURES))
    }

    /// Whether `peer` gives and checks conversation IDs ([`CHAT_ID`]).
    pub(crate) fn tells_chats_apart(&self, peer: &DeviceId) -> bool {
        self.store.peer_has_cap(peer, CHAT_ID).unwrap_or(false)
    }

    pub(crate) fn is_desktop(&self, peer: &DeviceId) -> bool {
        self.store.peer(peer).ok().flatten().is_some_and(|p| role_of(&p.info) == Some(Role::Desktop))
    }

    /// Whether `peer` shows this device's notifications: a PC does, and a
    /// phone or tablet that offers `notify.show`. A server without a screen
    /// (#731) never does: nobody would read them there.
    pub(crate) fn shows_notifications(&self, peer: &DeviceId) -> bool {
        self.store.peer(peer).ok().flatten().is_some_and(|p| {
            p.info.kind != DeviceKind::Server
                && (role_of(&p.info) == Some(Role::Desktop) || p.caps.contains(SHOW))
        })
    }

    /// Whether this device is a server without a screen (#731), which keeps
    /// no phone's notifications, even from a phone too old to know it.
    fn is_headless(&self) -> bool {
        self.local.read().unwrap_or_else(|e| e.into_inner()).device.kind == DeviceKind::Server
    }

    /// On a phone: the apps `peer` hides, whose notifications stay here.
    /// On a phone: whether `session`'s device has the notification `key` to
    /// act on. Only what this phone sends it counts, not everything in the
    /// shade, and nothing while they're held for it because the phone is away.
    fn has_notification(&self, session: &Session, key: &str) -> bool {
        !self.holds_new_things(session)
            && self.notifications.app_of(key).is_some_and(|app| !self.hidden_by(&session.peer).contains(&app))
    }

    fn hidden_by(&self, peer: &DeviceId) -> BTreeSet<String> {
        if let Some(hidden) = self.notifications.lock().hidden.get(peer) {
            return hidden.clone();
        }
        let stored = self.store.notify_hidden(peer).unwrap_or_default();
        // The PC may have sent a new list since: that one stays.
        self.notifications.lock().hidden.entry(*peer).or_insert(stored).clone()
    }

    /// On a PC: sets the apps hidden here and tells connected phones, which
    /// then keep those apps' notifications to themselves.
    pub(crate) async fn set_hidden_apps(&self, apps: BTreeSet<String>) {
        let changed = {
            let mut state = self.notifications.lock();
            let changed = state.hiding.as_ref() != Some(&apps);
            state.hiding = Some(apps);
            changed
        };
        if changed {
            for session in self.live_sessions() {
                self.send_hidden_apps(&session).await;
            }
        }
    }

    /// On a PC: tells a phone that understands it which apps are hidden here.
    pub(crate) async fn send_hidden_apps(&self, session: &Arc<Session>) {
        let Some(apps) = self.notifications.lock().hiding.clone() else { return };
        let understands =
            self.store.get_peer(&session.peer).ok().flatten().is_some_and(|p| p.caps.contains(HIDE));
        if understands
            && let Ok(env) =
                Envelope::new(types::NOTIFY_HIDE, &NotifyHide { apps: apps.into_iter().collect() })
        {
            let _ = session.send(env).await;
        }
    }

    /// Sends this phone's notifications to one PC: everything when the
    /// user allows it, an empty list (which clears the PC) when not.
    pub(crate) async fn send_notification_snapshot(&self, session: &Arc<Session>) {
        let _guard = session.notify_send.lock().await;
        self.send_notification_snapshot_locked(session).await;
    }

    /// [`send_notification_snapshot`](Self::send_notification_snapshot) with
    /// `session.notify_send` already held.
    pub(crate) async fn send_notification_snapshot_locked(&self, session: &Arc<Session>) {
        if !self.notifications.is_active()
            || !self.shows_notifications(&session.peer)
            || self.notifications_held(session)
        {
            return;
        }
        let snapshot = if self.notifications_allowed(&session.peer) {
            let keeps = self.keeps_pictures(&session.peer);
            let chat_ids = self.tells_chats_apart(&session.peer);
            self.notifications.snapshot(session, &self.hidden_by(&session.peer), keeps, chat_ids)
        } else {
            session.sent_icons().clear();
            session.sent_pictures().clear();
            NotifySnapshot { items: Vec::new() }
        };
        if let Ok(env) = Envelope::new(types::NOTIFY_SNAPSHOT, &snapshot) {
            let _ = session.send(env).await;
        }
    }

    /// On a PC: asks every connected phone to hold its notifications, or to carry
    /// on and send what it shows now. Stored items are left alone either way.
    pub(crate) async fn hold_notifications(&self, held: bool) {
        self.notifications.holding.store(held, std::sync::atomic::Ordering::Relaxed);
        for session in self.live_sessions() {
            self.send_notification_hold(&session, held).await;
            if !held {
                let _ = session.send(Envelope::empty(types::NOTIFY_SYNC)).await;
            }
        }
        if !held {
            self.bridges.list_all_again();
        }
    }

    /// Tells a phone that just connected, while this PC is holding.
    pub(crate) async fn send_held_notifications(&self, session: &Arc<Session>) {
        if self.notifications.is_holding() {
            self.send_notification_hold(session, true).await;
        }
    }

    async fn send_notification_hold(&self, session: &Arc<Session>, held: bool) {
        if let Ok(env) = Envelope::new(types::NOTIFY_HOLD, &NotifyHold { held }) {
            let _ = session.send(env).await;
        }
    }

    /// Sends a notification that appeared or changed to every PC that shows
    /// it. To one that keeps pictures across updates, an update whose picture
    /// and avatars are the same as it last got goes without them: a progress
    /// or live notification is posted again and again with the same picture,
    /// up to 160 KiB each time.
    pub(crate) async fn notification_posted(&self, notification: Notification) {
        let Some(n) = self.notifications.post(notification) else { return };
        let pictures = pictures_hash(&n);
        let mut plain: Option<Notification> = None;
        for session in self.notification_targets() {
            // An app the PC hides: its notifications stay on this phone (#701).
            if self.hidden_by(&session.peer).contains(&n.app) {
                continue;
            }
            let _guard = session.notify_send.lock().await;
            if self.notifications_held(&session) {
                continue;
            }
            let same = {
                let keeps = self.keeps_pictures(&session.peer);
                let mut sent = session.sent_pictures();
                leaves_out_pictures(keeps, &mut sent, &n.key, pictures)
            };
            let chat_ids = self.tells_chats_apart(&session.peer);
            let env = if same {
                let plain = plain.get_or_insert_with(|| without_pictures(n.clone()));
                Envelope::new(
                    types::NOTIFY_POSTED_SAME_PICTURES,
                    &self.notifications.for_session(plain, &session, chat_ids),
                )
            } else {
                Envelope::new(types::NOTIFY_POSTED, &self.notifications.for_session(&n, &session, chat_ids))
            };
            if let Ok(env) = env {
                let _ = session.send(env).await;
            }
        }
    }

    pub(crate) async fn notification_removed(&self, key: String) {
        let Some(app) = self.notifications.remove(&key) else { return };
        let env = Envelope::new(types::NOTIFY_REMOVED, &NotifyKey { key: key.clone() }).ok();
        for session in self.live_sessions() {
            // Forgetting the sent pictures and sending the removal happen under the
            // same lock as a post, so a post of the same key can't land in between.
            let _guard = session.notify_send.lock().await;
            session.sent_pictures().remove(&key);
            // A key names its app, so a hidden app's removals stay here too (#701).
            if !self.shows_notifications(&session.peer)
                || !self.notifications_allowed(&session.peer)
                || self.notifications_held(&session)
                || self.hidden_by(&session.peer).contains(&app)
            {
                continue;
            }
            if let Some(env) = &env {
                let _ = session.send(env.clone()).await;
            }
        }
    }

    pub(crate) async fn notifications_reset(&self, items: Vec<Notification>) {
        self.notifications.reset(items);
        for session in self.live_sessions() {
            self.send_notification_snapshot(&session).await;
        }
    }
}

/// Whether `now` is `before` posted again with nothing new: apps repost a
/// notification when anything in it changes, much of which isn't mirrored
/// (a timer ticking, a progress bar the phone shows but we don't, an
/// ongoing status refreshed), and each repost sent everything again, its
/// pictures and conversation avatars included. A repost that alerts on the
/// phone still goes, so the PC can alert too.
fn unchanged_repost(before: &Notification, now: &Notification) -> bool {
    if !now.silent {
        return false;
    }
    let Notification {
        key: b_key,
        app: b_app,
        app_name: b_app_name,
        title: b_title,
        text: b_text,
        sub: b_sub,
        when: b_when,
        actions: b_actions,
        silent: _,
        sounded: _,
        ongoing: b_ongoing,
        lock_screen: b_lock_screen,
        icon: b_icon,
        image: b_image,
        live: b_live,
        conversation: b_conversation,
    } = before;
    let Notification {
        key: n_key,
        app: n_app,
        app_name: n_app_name,
        title: n_title,
        text: n_text,
        sub: n_sub,
        when: n_when,
        actions: n_actions,
        silent: _,
        sounded: _,
        ongoing: n_ongoing,
        lock_screen: n_lock_screen,
        icon: n_icon,
        image: n_image,
        live: n_live,
        conversation: n_conversation,
    } = now;
    b_when == n_when
        && b_ongoing == n_ongoing
        && b_lock_screen == n_lock_screen
        && b_key == n_key
        && b_app == n_app
        && b_app_name == n_app_name
        && b_title == n_title
        && b_text == n_text
        && b_sub == n_sub
        && b_actions == n_actions
        && b_live == n_live
        && b_icon == n_icon
        && b_image == n_image
        && b_conversation == n_conversation
}

/// Runs a conversation write on a blocking thread and gives back the thread it
/// changed, if any. A snapshot can hold dozens of conversations, and SQLite
/// waits on the disk, which mustn't hold up the async workers (two on Android)
/// that every session runs on.
async fn on_store(
    shared: &Arc<Shared>,
    write: impl FnOnce(&crate::store::Store) -> Result<Option<String>> + Send + 'static,
) -> Option<String> {
    let shared = shared.clone();
    tokio::task::spawn_blocking(move || write(&shared.store)).await.ok()?.ok().flatten()
}

/// Handles a `notify.*` message on a session. Returns false for other types.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    // A server without a screen (#731) shows nothing and keeps nothing: an
    // older phone that takes it for a PC still sends, so it is dropped here.
    if matches!(
        env.t.as_str(),
        types::NOTIFY_SNAPSHOT
            | types::NOTIFY_POSTED
            | types::NOTIFY_POSTED_SAME_PICTURES
            | types::NOTIFY_REMOVED
    ) && shared.is_headless()
    {
        return Ok(true);
    }
    match env.t.as_str() {
        // ---- On the PC ----
        // This iPhone's come over Bluetooth: an empty list of its app's would take them away.
        types::NOTIFY_SNAPSHOT if shared.has_bridge(&peer) => {}
        types::NOTIFY_SNAPSHOT => {
            if shared.notifications_allowed(&peer) && !shared.notifications.is_holding() {
                let snapshot: NotifySnapshot = env.body()?;
                let whole = !may_be_cut_short(&snapshot.items);
                let items: Vec<Notification> = snapshot
                    .items
                    .into_iter()
                    .filter_map(Notification::sanitized)
                    .take(SNAPSHOT_ITEMS)
                    .collect();
                shared.notifications.keep_snapshot_pictures(peer, &items);
                shared.notifications.note_snapshot_shown(peer, &items);
                let mut chats = Vec::new();
                for n in &items {
                    // Every item: this also keeps the app's icon for later notifications.
                    let cached_icon = shared.notifications.peer_icon(peer, &n.app, n.icon.as_deref());
                    if crate::store::is_chat_notification(n) {
                        chats.push((n.clone(), cached_icon));
                    }
                }
                // Without any too: chats that stopped showing can't be replied to.
                let changed_thread = on_store(shared, move |store| {
                    store.upsert_chat_notifications_batch(&peer, &chats, whole)
                })
                .await;
                if let Some(thread) = changed_thread {
                    shared.emit(NodeEvent::SmsChanged { device: peer, thread: Some(thread) });
                }
                shared.emit(NodeEvent::NotificationsReset { device: peer, items });
            }
        }
        // A post, or one that left out the picture and avatars it had last time.
        types::NOTIFY_POSTED | types::NOTIFY_POSTED_SAME_PICTURES => {
            if shared.notifications_allowed(&peer)
                && !shared.notifications.is_holding()
                && let Some(mut notification) = env.body::<Notification>()?.sanitized()
            {
                if env.t == types::NOTIFY_POSTED_SAME_PICTURES {
                    shared.notifications.put_back_pictures(peer, &mut notification);
                } else {
                    shared.notifications.keep_pictures(peer, &notification);
                }
                shared.notifications.note_shown(peer, &notification);
                let cached_icon =
                    shared.notifications.peer_icon(peer, &notification.app, notification.icon.as_deref());
                let changed_thread = if crate::store::is_chat_notification(&notification) {
                    let n = notification.clone();
                    on_store(shared, move |store| {
                        store.upsert_chat_notification(&peer, &n, cached_icon.as_deref(), false)
                    })
                    .await
                } else if notification.live.is_none() {
                    let key = notification.key.clone();
                    on_store(shared, move |store| store.mark_chat_notification_replaced(&peer, &key)).await
                } else {
                    None
                };
                if let Some(thread) = changed_thread {
                    shared.emit(NodeEvent::SmsChanged { device: peer, thread: Some(thread) });
                }
                shared.emit(NodeEvent::NotificationPosted { device: peer, notification });
            }
        }
        types::NOTIFY_REMOVED => {
            let NotifyKey { key } = env.body()?;
            if shared.notifications_allowed(&peer)
                && !key.is_empty()
                && key.len() <= nectarlink_protocol::messages::notify_limits::KEY_BYTES
            {
                shared.notifications.forget_pictures(peer, &key);
                let removed = key.clone();
                if let Some(thread) =
                    on_store(shared, move |store| store.mark_chat_notification_removed(&peer, &removed)).await
                {
                    shared.emit(NodeEvent::SmsChanged { device: peer, thread: Some(thread) });
                }
                shared.emit(NodeEvent::NotificationRemoved { device: peer, key });
            }
        }
        // ---- On the phone ----
        types::NOTIFY_SYNC => {
            let _guard = session.notify_send.lock().await;
            session.sent_icons().clear();
            shared.send_notification_snapshot_locked(session).await;
        }
        types::NOTIFY_HOLD => {
            let NotifyHold { held } = env.body()?;
            let _guard = session.notify_send.lock().await;
            session.hold_notifications(held);
        }
        types::NOTIFY_HIDE => {
            let apps = env.body::<NotifyHide>()?.sanitized();
            if apps != shared.hidden_by(&peer) {
                if let Err(e) = shared.store.set_notify_hidden(&peer, &apps) {
                    tracing::warn!(error = %e, "can't keep the apps a PC hides");
                }
                shared.notifications.lock().hidden.insert(peer, apps);
                // What that PC should have now: a newly hidden app's notifications
                // leave it, a shown one's come back.
                shared.send_notification_snapshot(session).await;
            }
        }
        types::NOTIFY_DISMISS => {
            let NotifyKey { key } = env.body()?;
            // Dismissing needs no capability: a PC clears its own forwarded
            // notifications (#705), and a device that can't answers unsupported.
            let reply = match toggle_allowed(shared, &peer) {
                Err(reply) => reply,
                // Gone, or never sent there: what it wanted, either way.
                Ok(()) if shared.is_phone() && !shared.has_notification(session, &key) => {
                    Envelope::empty(types::OK)
                }
                Ok(()) => {
                    let platform = shared.platform.clone();
                    match run_blocking(move || platform.dismiss_notification(&key)).await {
                        // Already gone is what the PC wanted.
                        Ok(()) | Err(NotificationError::NotFound) => Envelope::empty(types::OK),
                        Err(e) => error_reply(e),
                    }
                }
            };
            session.send(reply.reply_to(env.id)).await?;
        }
        types::NOTIFY_ACTION => {
            let asked: NotifyAction = env.body()?;
            if !shared.notifications.is_as_shown(&asked) && allowed(shared, &peer).is_ok() {
                let gone = error_reply(NotificationError::NotFound);
                session.send(gone.reply_to(env.id)).await?;
                return Ok(true);
            }
            let NotifyAction { key, action, reply, .. } = asked;
            let reply = reply.map(|mut text| {
                if let Some((cut, _)) =
                    text.char_indices().nth(nectarlink_protocol::messages::notify_limits::TEXT_CHARS)
                {
                    text.truncate(cut);
                }
                text
            });
            let answer = match allowed(shared, &peer) {
                Err(answer) => answer,
                Ok(()) if !shared.has_notification(session, &key) => error_reply(NotificationError::NotFound),
                Ok(()) => {
                    let platform = shared.platform.clone();
                    match run_blocking(move || {
                        platform.run_notification_action(&key, &action, reply.as_deref())
                    })
                    .await
                    {
                        Ok(()) => Envelope::empty(types::OK),
                        Err(e) => error_reply(e),
                    }
                }
            };
            session.send(answer.reply_to(env.id)).await?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Whether a PC may act on this phone's notifications; the error reply if not.
fn allowed(shared: &Shared, peer: &DeviceId) -> std::result::Result<(), Envelope> {
    if !shared.we_offer("notify.reply") {
        return Err(Envelope::error(ErrorCode::Unsupported, "notification actions are not available"));
    }
    toggle_allowed(shared, peer)
}

/// Whether the user lets `peer` have this device's notifications.
fn toggle_allowed(shared: &Shared, peer: &DeviceId) -> std::result::Result<(), Envelope> {
    if !shared.notifications_allowed(peer) {
        return Err(Envelope::error(ErrorCode::Denied, "notifications are off for this device"));
    }
    Ok(())
}

fn error_reply(e: NotificationError) -> Envelope {
    match e {
        NotificationError::NotFound => Envelope::error(ErrorCode::NotFound, "no longer exists"),
        NotificationError::Unsupported => Envelope::error(ErrorCode::Unsupported, "not available"),
        NotificationError::Failed(reason) => {
            tracing::warn!(reason, "notification action failed");
            Envelope::error(ErrorCode::Internal, "failed")
        }
    }
}

/// Platform calls may touch the OS; keep them off the async workers.
async fn run_blocking(
    f: impl FnOnce() -> std::result::Result<(), NotificationError> + Send + 'static,
) -> std::result::Result<(), NotificationError> {
    tokio::task::spawn_blocking(f).await.unwrap_or_else(|e| Err(NotificationError::Failed(e.to_string())))
}

/// Per-session record of which apps' icons were sent.
pub(crate) type SentIcons = Mutex<HashSet<String>>;
/// Per-session record of the pictures each notification was sent with, by key.
pub(crate) type SentPictures = Mutex<HashMap<String, u64>>;

#[cfg(test)]
mod tests {
    use super::*;

    fn notification(text: &str, silent: bool) -> Notification {
        Notification {
            key: "0|com.example|1|null|10001".into(),
            app: "com.example".into(),
            app_name: "Example".into(),
            title: Some("Delivery".into()),
            text: Some(text.into()),
            sub: None,
            when: 1_700_000_000_000,
            actions: Vec::new(),
            silent,
            ongoing: false,
            sounded: false,
            lock_screen: Default::default(),
            icon: Some(vec![0x89, b'P', b'N', b'G']),
            image: None,
            live: None,
            conversation: None,
        }
    }

    #[test]
    fn a_silent_repost_with_nothing_new_is_not_sent_again() {
        let feed = Feed::default();
        assert!(feed.post(notification("On its way", false)).is_some(), "the first post goes");
        assert!(feed.post(notification("On its way", true)).is_none(), "nothing new");
        assert!(feed.post(notification("On its way", true)).is_none(), "still nothing new");
        let changed = feed.post(notification("Arriving now", true)).expect("new text goes");
        assert_eq!(changed.text.as_deref(), Some("Arriving now"));
        assert!(changed.icon.is_none(), "the icon is kept apart from what's sent");
    }

    #[test]
    fn a_repost_that_alerts_again_still_goes() {
        let feed = Feed::default();
        assert!(feed.post(notification("Reminder", false)).is_some());
        assert!(feed.post(notification("Reminder", false)).is_some(), "it rang again on the phone");
    }

    fn with_pictures(text: &str, image: u8, avatar: u8) -> Notification {
        use nectarlink_protocol::messages::{NotificationChatMessage, NotificationConversation};
        let message = |text: &str, avatar: Option<Vec<u8>>| NotificationChatMessage {
            sender: avatar.as_ref().map(|_| "Sam".to_owned()),
            text: text.into(),
            time: 1_700_000_000_000,
            self_sent: avatar.is_none(),
            avatar,
        };
        Notification {
            image: Some(vec![0xFF, 0xD8, image]),
            conversation: Some(NotificationConversation {
                v: 1,
                id: None,
                unnamed: false,
                title: "Sam".into(),
                group: false,
                avatar: Some(vec![avatar, 1]),
                messages: vec![
                    message("Hi", Some(vec![avatar, 2])),
                    message("Hey", None),
                    message(text, Some(vec![avatar, 3])),
                ],
            }),
            ..notification(text, true)
        }
    }

    #[test]
    fn the_pictures_fingerprint_changes_with_any_picture_and_only_then() {
        assert_eq!(pictures_hash(&notification("Plain", true)), None, "nothing to leave out");
        let first = pictures_hash(&with_pictures("Uploading", 1, 7));
        assert!(first.is_some());
        assert_eq!(pictures_hash(&with_pictures("Half way", 1, 7)), first, "new text, same pictures");
        assert_ne!(pictures_hash(&with_pictures("Half way", 2, 7)), first, "another picture");
        assert_ne!(pictures_hash(&with_pictures("Half way", 1, 8)), first, "other avatars");
        let mut shifted = with_pictures("Half way", 1, 7);
        shifted.conversation.as_mut().unwrap().messages.remove(1);
        assert_ne!(pictures_hash(&shifted), first, "the avatars sit at other messages");
        let only_avatars = Notification { image: None, ..with_pictures("x", 1, 7) };
        assert!(pictures_hash(&only_avatars).is_some(), "avatars alone count");
    }

    #[test]
    fn the_same_pictures_are_left_out_only_after_a_peer_got_them() {
        let mut sent = HashMap::new();
        let key = "k";
        assert!(!same_pictures_as_sent(&mut sent, key, Some(1)), "the first post carries them");
        assert!(same_pictures_as_sent(&mut sent, key, Some(1)), "the same again: left out");
        assert!(!same_pictures_as_sent(&mut sent, key, Some(2)), "a new picture goes");
        assert!(same_pictures_as_sent(&mut sent, key, Some(2)));
        assert!(!same_pictures_as_sent(&mut sent, key, None), "none: nothing to leave out");
        assert!(!sent.contains_key(key));
        assert!(!same_pictures_as_sent(&mut sent, key, Some(2)), "after none, they go again");

        // A PC from before keeps nothing: it gets the pictures with every post.
        let mut old_pc = HashMap::new();
        for _ in 0..3 {
            assert!(!leaves_out_pictures(false, &mut old_pc, key, Some(1)));
        }
        assert!(old_pc.is_empty());
        assert!(!leaves_out_pictures(true, &mut old_pc, key, Some(1)));
        assert!(leaves_out_pictures(true, &mut old_pc, key, Some(1)));

        // Past the cap the memory starts over: posts carry their pictures again.
        for i in 0..MAX_SENT_PICTURES {
            same_pictures_as_sent(&mut sent, &format!("n{i}"), Some(9));
        }
        assert!(sent.len() <= MAX_SENT_PICTURES);
        assert!(!same_pictures_as_sent(&mut sent, key, Some(2)));
    }

    #[test]
    fn a_pc_puts_back_the_pictures_an_update_left_out() {
        let feed = Feed::default();
        let phone = DeviceId([3; 32]);
        let other = DeviceId([4; 32]);
        let full = with_pictures("Uploading", 1, 7);
        feed.keep_pictures(phone, &full);

        let mut update = without_pictures(with_pictures("Half way", 1, 7));
        assert!(update.image.is_none() && pictures_hash(&update).is_none());
        feed.put_back_pictures(phone, &mut update);
        assert!(update == with_pictures("Half way", 1, 7), "the picture and every avatar back in place");

        // Another phone's notification with the same key has nothing kept.
        let mut theirs = without_pictures(with_pictures("Half way", 1, 7));
        feed.put_back_pictures(other, &mut theirs);
        assert!(theirs.image.is_none());

        // Gone, then posted again without pictures: it stays without.
        feed.forget_pictures(phone, &full.key);
        let mut again = without_pictures(full.clone());
        feed.put_back_pictures(phone, &mut again);
        assert!(again.image.is_none());

        // A snapshot replaces what was kept for that phone.
        feed.keep_pictures(phone, &full);
        feed.keep_snapshot_pictures(phone, &[notification("Plain", true)]);
        let mut after = without_pictures(full.clone());
        feed.put_back_pictures(phone, &mut after);
        assert!(after.image.is_none());

        // A post without any picture lets go of the old ones.
        feed.keep_pictures(phone, &full);
        feed.keep_pictures(phone, &Notification { key: full.key.clone(), ..notification("Plain", true) });
        let mut plain = without_pictures(full);
        feed.put_back_pictures(phone, &mut plain);
        assert!(plain.image.is_none());
    }

    #[test]
    fn a_pc_keeps_at_most_a_snapshots_worth_of_pictures_for_each_phone() {
        let feed = Feed::default();
        let phone = DeviceId([5; 32]);
        for i in 0..SNAPSHOT_ITEMS + 10 {
            feed.keep_pictures(phone, &Notification { key: format!("n{i}"), ..with_pictures("x", 1, 7) });
        }
        assert_eq!(feed.lock().kept.len(), SNAPSHOT_ITEMS);
        feed.clear_peer(&phone);
        assert!(feed.lock().kept.is_empty());
    }

    #[test]
    fn a_big_chat_goes_without_its_avatars_when_room_is_short() {
        let mut busy = with_pictures("See you there", 1, 7);
        busy.conversation.as_mut().unwrap().messages[0].avatar = Some(vec![7; 20_000]);
        assert_eq!(fitted(busy.clone(), 50_000).as_ref(), Some(&busy), "room for everything");

        let plain = fitted(busy.clone(), 2_000).expect("its text still fits");
        let chat = plain.conversation.as_ref().unwrap();
        assert!(plain.image.is_none() && chat.avatar.is_none());
        assert!(chat.messages.iter().all(|m| m.avatar.is_none()));
        assert_eq!(chat.messages.last().unwrap().text, "See you there");

        assert!(fitted(busy, 10).is_none());
    }

    #[test]
    fn a_full_snapshot_may_have_left_some_out() {
        let one = notification("On its way", false);
        assert!(!may_be_cut_short(&[]));
        assert!(!may_be_cut_short(&vec![one.clone(); SNAPSHOT_ITEMS - 1]));
        assert!(may_be_cut_short(&vec![one.clone(); SNAPSHOT_ITEMS]));
        let heavy = Notification { icon: Some(vec![0; SNAPSHOT_BUDGET / 2]), ..one };
        assert!(may_be_cut_short(&[heavy]));
    }

    #[test]
    fn one_that_made_room_still_leaves_the_pcs_when_it_goes() {
        let feed = Feed::default();
        for i in 0..=SNAPSHOT_ITEMS as i64 {
            let mut n = notification(&format!("Note {i}"), false);
            n.key = format!("key-{i}");
            n.when = 1_000 + i;
            n.ongoing = i == 0;
            assert!(feed.post(n).is_some());
        }
        assert!(feed.lock().items.contains_key("key-0"), "the oldest, but still going on");
        assert!(!feed.lock().items.contains_key("key-1"), "this one made room");
        assert_eq!(feed.remove("key-1").as_deref(), Some("com.example"));
        assert_eq!(feed.remove("key-1"), None, "once");
    }

    #[test]
    fn a_removed_notification_posted_again_goes() {
        let feed = Feed::default();
        assert!(feed.post(notification("On its way", true)).is_some());
        feed.remove("0|com.example|1|null|10001");
        assert!(feed.post(notification("On its way", true)).is_some());
    }

    #[test]
    fn unchanged_repost_ignores_only_silent_and_sounded() {
        let mut before = with_pictures("On its way", 1, 7);
        before.silent = false;
        before.sounded = true;

        let mut now = before.clone();
        now.silent = true;
        now.sounded = false;
        assert!(unchanged_repost(&before, &now));

        now.silent = false;
        assert!(!unchanged_repost(&before, &now), "alerting reposts must go");

        now.silent = true;
        let mut diff_ongoing = now.clone();
        diff_ongoing.ongoing = !before.ongoing;
        assert!(!unchanged_repost(&before, &diff_ongoing));

        let mut diff_when = now.clone();
        diff_when.when += 1;
        assert!(!unchanged_repost(&before, &diff_when));

        let mut diff_sub = now.clone();
        diff_sub.sub = Some("extra".into());
        assert!(!unchanged_repost(&before, &diff_sub));

        let mut diff_image = now.clone();
        diff_image.image = Some(vec![0xFF, 0xD8, 9]);
        assert!(!unchanged_repost(&before, &diff_image));
    }
}
