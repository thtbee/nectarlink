// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What's waiting on each paired device: texts that came in and weren't read
//! here, and missed calls that weren't looked at. The navigation rail shows
//! them for the device shown (on Messages and Calls) and the total of the
//! others on the device button. Read again when a phone says its texts or its
//! calls changed, a call was missed or it comes back online, each time only
//! what changed: a chat's notification says nothing about either, and reading
//! them for it would only keep a sleeping phone's link awake (#1729).
//! Texts are counted by conversation: the rail says how many of those in the
//! list have a badge there, so the two never disagree. Texts the phone still
//! calls unread after they were read here don't count: only its own messaging
//! app can clear its count, so using it would keep a number up that nothing
//! here could take away. A phone that doesn't say which texts are new (rather
//! than left unread) counts only what arrives after it was first read.
//! The app's icons (Dock, taskbar, tray) show the total for every phone
//! (`app_badge`).
//! Notifications count the same way (#1104): those that came since the
//! Notifications page was last open, or a notification was opened here, not
//! everything still on the phone. Settings can count everything instead.

use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use nectarlink_core::{CapabilityMatrix, DataKey, DeviceId, Error, FeatureState, LinkState, NodeEvent};
use serde::{Deserialize, Serialize};

use crate::{conversation_marks, core_host, notification_store::SealedList};

/// What was looked at, by device: a map of [`Remembered`]. Sealed, because a
/// notification's key can name a person ([`conversation_marks`]).
pub(crate) const FILE: SealedList = SealedList { sealed: "badges.enc", plain: "badges.json" };
/// How long after a file couldn't be read it's tried again.
const TRY_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_secs(5);

/// Calls read to count from. As many conversations as the page lists.
const CALLS: u32 = 25;
/// Most texts of a conversation read to tell the new ones.
const MESSAGES: u32 = 20;
/// How long after a notification goes a phone with something waiting is read again.
const RECHECK_AFTER: std::time::Duration = std::time::Duration::from_millis(1500);
/// Most notifications kept as looked at, per phone: twice what the feed holds.
const SEEN_KEPT: usize = 2 * crate::state::MAX_NOTIFICATIONS;

/// A notification that was looked at: the phone's key for it and when it
/// was posted, so the same key posted again (a new message in a chat) counts.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
struct SeenNote {
    key: String,
    when: i64,
}

impl SeenNote {
    fn of(n: &nectarlink_core::Notification) -> Self {
        Self { key: n.key.clone(), when: n.when }
    }
}

/// What is kept for a phone between runs. Dates are the phone's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Remembered {
    /// Each conversation's latest message when the phone was first read:
    /// texts up to there don't count. `None` until read.
    #[serde(default)]
    texts: Option<HashMap<String, i64>>,
    /// `Some` once the chats read from notifications count. Empty: which there were doesn't
    /// matter, and a chat's ID has its name in it.
    #[serde(default)]
    chats: Option<HashMap<String, i64>>,
    /// Missed calls up to here were looked at. `None` until read.
    #[serde(default)]
    calls_seen: Option<i64>,
    /// The notifications looked at: what the phone first listed, then what
    /// was on the Notifications page or opened here. `None` until listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notifications: Option<Vec<SeenNote>>,
}

impl Remembered {
    /// Drops what was looked at, but for the notifications `shown` says are still there.
    fn forget(&mut self, shown: impl Fn(&str) -> bool) {
        self.texts = None;
        if let Some(notifications) = &mut self.notifications {
            notifications.retain(|n| shown(&n.key));
        }
    }
}

/// A conversation of a phone, as last read.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Conversation {
    id: String,
    /// Its latest message.
    date: i64,
    /// The phone's count, which includes texts read here.
    unread: u32,
    /// Those of them that are new, not left unread, when the phone says.
    fresh: Option<u32>,
    /// When the received texts that could be new were, when the phone said.
    incoming: Option<Vec<i64>>,
}

/// What a phone has waiting, as last read from it.
#[derive(Debug, Default)]
struct Waiting {
    texts: Vec<Conversation>,
    /// When its missed calls were.
    missed: Vec<i64>,
    /// Which [`read`] each is from.
    texts_from: u64,
    missed_from: u64,
}

impl Waiting {
    /// Takes what the read with this number gave, unless a later one was here first.
    fn take(&mut self, number: u64, texts: Option<Vec<Conversation>>, missed: Option<Vec<i64>>) {
        if let Some(texts) = texts.filter(|_| number > self.texts_from) {
            (self.texts, self.texts_from) = (texts, number);
        }
        if let Some(missed) = missed.filter(|_| number > self.missed_from) {
            (self.missed, self.missed_from) = (missed, number);
        }
    }
}

/// What to read from a phone.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Parts {
    texts: bool,
    calls: bool,
}

impl Parts {
    /// Only what an earlier read couldn't get.
    const OWED: Self = Self { texts: false, calls: false };
    const TEXTS: Self = Self { texts: true, calls: false };
    const CALLS: Self = Self { texts: false, calls: true };
    const ALL: Self = Self { texts: true, calls: true };

    fn and(self, other: Self) -> Self {
        Self { texts: self.texts || other.texts, calls: self.calls || other.calls }
    }

    fn only(self, other: Self) -> Self {
        Self { texts: self.texts && other.texts, calls: self.calls && other.calls }
    }

    fn without(self, other: Self) -> Self {
        Self { texts: self.texts && !other.texts, calls: self.calls && !other.calls }
    }

    /// What a phone gives this PC now.
    fn allowed(matrix: &CapabilityMatrix) -> Self {
        let works = |feature| matrix.state(feature) == Some(FeatureState::Available);
        Self { texts: works("messages.sms"), calls: works("calls.log") }
    }
}

#[derive(Debug, Default)]
struct Badges {
    /// The device shown.
    device: Option<DeviceId>,
    waiting: HashMap<DeviceId, Waiting>,
    /// The Calls page is showing: what's missed now is seen.
    calls_open: bool,
    /// The Notifications page is on screen: what's there now is seen.
    notifications_open: bool,
    remembered: HashMap<DeviceId, Remembered>,
    /// Whether what was kept has been read, so it can be saved.
    read: bool,
    /// When that was tried last.
    tried: Option<std::time::Instant>,
    /// Every device has been read once.
    started: bool,
    /// What the rail shows: texts, missed calls and active notifications, plus
    /// each device's total for texts and missed calls (JSON).
    shown: (u32, u32, u32, String),
    /// Devices with a text that counts, as last counted.
    pending: std::collections::HashSet<DeviceId>,
    /// What couldn't be read from a phone last time, though it may give it: read with the
    /// next thing.
    owed: HashMap<DeviceId, Parts>,
    /// What a phone doesn't let this PC read: read once it does.
    refused: HashMap<DeviceId, Parts>,
    /// Devices about to be read again after a notification went.
    rechecking: std::collections::HashSet<DeviceId>,
}

impl Badges {
    /// Notes how reading `parts` from a phone went, by what went wrong with each.
    fn note_read(&mut self, device: DeviceId, parts: Parts, texts: Option<&Error>, calls: Option<&Error>) {
        let failed = Parts { texts: texts.is_some(), calls: calls.is_some() };
        let no = Parts {
            texts: texts.is_some_and(crate::messages::refused),
            calls: calls.is_some_and(crate::messages::refused),
        };
        let owed = self.owed.remove(&device).unwrap_or_default().and(failed.without(no));
        if owed != Parts::default() {
            self.owed.insert(device, owed);
        }
        let refused = self.refused.remove(&device).unwrap_or_default().without(parts).and(no);
        if refused != Parts::default() {
            self.refused.insert(device, refused);
        }
    }

    /// What the phone refused before and gives now, to be read.
    fn now_allowed(&mut self, matrix: &CapabilityMatrix) -> Parts {
        let Some(refused) = self.refused.get_mut(&matrix.device) else { return Parts::default() };
        let now = refused.only(Parts::allowed(matrix));
        *refused = refused.without(now);
        now
    }
}

static BADGES: Mutex<Option<Badges>> = Mutex::new(None);

fn state<T>(f: impl FnOnce(&mut Badges) -> T) -> T {
    let mut guard = BADGES.lock().unwrap_or_else(|e| e.into_inner());
    let badges = guard.get_or_insert_default();
    // What was kept comes first: nothing may be saved over it before.
    load(badges);
    f(badges)
}

/// What the file holds, or `None` while it can't be read; see [`SealedList::read`].
fn read_file(dir: &Path, seal: &DataKey, wait: bool, give_up: bool) -> Option<HashMap<String, Remembered>> {
    let join = |mut sealed: HashMap<String, Remembered>, plain: HashMap<String, Remembered>| {
        // The plain one is an earlier version's, which was used last.
        sealed.extend(plain);
        for remembered in sealed.values_mut() {
            remembered.chats = remembered.chats.take().map(|_| HashMap::new());
        }
        sealed
    };
    FILE.read(dir, seal, wait, give_up, join)
}

/// Reads the file now, if it wasn't yet: what opens it is known, or has just become so.
pub fn read_now() {
    state(|b| {
        b.tried = None;
        load(b);
    });
}

fn load(b: &mut Badges) {
    if b.read || b.tried.is_some_and(|at| at.elapsed() < TRY_AGAIN_AFTER) {
        return;
    }
    // Until the platform's key store is known, the file can't be opened.
    let (Some(dir), Some(seal)) = (core_host::try_data_dir(), conversation_marks::seal()) else { return };
    let first = b.tried.is_none();
    b.tried = Some(std::time::Instant::now());
    let Some(read) = read_file(dir, &seal, first, conversation_marks::give_up()) else { return };
    b.read = true;
    for (id, kept) in read {
        // What was looked at since the app started is newer.
        if let Ok(id) = id.parse() {
            b.remembered.entry(id).or_insert(kept);
        }
    }
}

/// Writes what was looked at, one save after the other: it's asked for with the
/// lock held, so the last one written is the newest.
static SAVES: crate::worker::Worker = crate::worker::Worker::new("badges-save");

/// Saves away from here: opening the Notifications page asks for it, and waiting
/// for the disk would hold the page up.
fn save(b: &Badges) {
    let Some(dir) = core_host::try_data_dir().filter(|_| b.read) else { return };
    let Some(seal) = conversation_marks::seal() else { return };
    write_later(dir, seal, b.remembered.iter().map(|(id, r)| (id.to_string(), r.clone())).collect());
}

fn write_later(dir: &Path, seal: Arc<DataKey>, kept: HashMap<String, Remembered>) {
    let dir = dir.to_owned();
    SAVES.run(move || {
        if let Err(e) = FILE.save(&dir, &seal, &kept) {
            tracing::debug!(error = %e, "can't save what was looked at");
        }
    });
}

/// Forgets what was looked at on every phone, but for the notifications still shown and the
/// date of the missed calls: what's there now is read again, and is old.
pub fn clear() {
    let shown: std::collections::HashSet<(DeviceId, String)> = core_host::try_host()
        .map(|host| {
            host.hub
                .read(|s| s.notifications.iter().map(|n| (n.device, n.notification.key.clone())).collect())
        })
        .unwrap_or_default();
    let devices: Vec<DeviceId> = state(|b| {
        // What the file had isn't wanted any more, whether it could be read or not.
        b.read = true;
        for (device, r) in &mut b.remembered {
            r.forget(|key| shown.contains(&(*device, key.to_owned())));
        }
        if let Some(dir) = core_host::try_data_dir() {
            SAVES.run(move || {
                if let Err(e) = FILE.erase(dir) {
                    tracing::warn!(error = %e, "can't remove what was looked at");
                }
            });
        }
        save(b);
        b.remembered.keys().copied().collect()
    });
    for device in devices {
        refresh(device);
    }
    publish();
}

/// Waits until what was asked to be saved is on the disk, for `within` at most.
/// Whether it is. For quitting.
pub fn flush(within: std::time::Duration) -> bool {
    let (done, wait) = std::sync::mpsc::channel();
    SAVES.run(move || {
        let _ = done.send(());
    });
    wait.recv_timeout(within).is_ok()
}

/// What says which messages of a phone's conversations are new: the list, the badges and the local
/// API all ask this, so none shows another number than the others.
#[derive(Debug, Default)]
pub(crate) struct News {
    /// Its text conversations, as last read from the phone.
    texts: Vec<Conversation>,
    /// What was there at first, `None` until the phone was read.
    texts_base: Option<HashMap<String, i64>>,
    /// The phone was read, so its chats from notifications count.
    chats_read: bool,
    seen: HashMap<String, i64>,
    local: crate::messages_local::Local,
    /// The conversation being read, which has nothing new.
    open: Option<String>,
}

/// What's known of `device` now. Asks [`crate::messages`]: not with its lock held.
pub(crate) fn news(device: DeviceId) -> News {
    gather(device, true)
}

/// [`news`], or without `seen` only for what the badges read: the files of what was read here
/// aren't read when nothing of that could count.
fn gather(device: DeviceId, seen: bool) -> News {
    let (texts, remembered) = state(|b| {
        let texts = b.waiting.get(&device).map(|w| w.texts.clone()).unwrap_or_default();
        (texts, b.remembered.get(&device).cloned().unwrap_or_default())
    });
    let seen = seen || texts.iter().any(|c| c.unread > 0 && c.fresh != Some(0));
    News {
        texts,
        texts_base: remembered.texts,
        chats_read: remembered.chats.is_some(),
        seen: if seen { crate::messages::seen_for(device) } else { HashMap::new() },
        local: crate::messages_local::read(device),
        open: crate::messages::open_thread_of(device),
    }
}

impl News {
    /// The new messages of a text conversation as the phone lists it.
    pub(crate) fn in_texts(&self, t: &nectarlink_core::SmsThread) -> u32 {
        // The badges asked for its texts, unless it has a newer one since.
        match self.texts.iter().find(|c| c.id == t.id && c.date == t.date) {
            Some(known) => self.in_conversation(known),
            None => self.in_conversation(&Conversation {
                id: t.id.clone(),
                date: t.date,
                unread: t.unread,
                fresh: t.fresh,
                incoming: None,
            }),
        }
    }

    /// The new messages of a chat read from its notifications. What's kept here is cleared once
    /// it's read here, so all of the unread count.
    pub(crate) fn in_chat(&self, t: &nectarlink_core::ChatThreadRecord) -> u32 {
        if !self.chats_read || self.open.as_ref() == Some(&t.thread_id) {
            return 0;
        }
        self.local.counted_of(&t.thread_id, t.updated_ms, t.unread)
    }

    /// The texts of one conversation that came in and weren't read here: when it
    /// has something after what was there at first, what was read here and where it was deleted
    /// here, the received texts after all three, or the phone's count when it couldn't say which.
    /// A phone that says how many are new needs nothing of the first: its old unread ones aren't,
    /// and it never has more new ones than it says. Marked unread here adds nothing: that's only
    /// shown bold.
    fn in_conversation(&self, c: &Conversation) -> u32 {
        let base = match (&self.texts_base, c.fresh) {
            (_, Some(0)) | (None, None) => return 0,
            (_, Some(_)) => None,
            (Some(base), None) => base.get(&c.id),
        };
        if self.open.as_ref() == Some(&c.id) {
            return 0;
        }
        let cleared = self.local.cleared_at(&c.id);
        let after =
            [base, self.seen.get(&c.id), cleared.as_ref()].into_iter().flatten().copied().max().unwrap_or(0);
        if c.date <= after {
            return 0;
        }
        let new = match &c.incoming {
            Some(dates) => dates.iter().filter(|d| **d > after).count() as u32,
            // Back after a deletion here, the phone's count has the deleted texts too.
            None if cleared.is_some() => c.unread.min(1),
            None => c.unread,
        };
        self.local.counted_of(&c.id, c.date, new.min(c.fresh.unwrap_or(u32::MAX)))
    }

    /// What the conversations add to the phone's badge: one for each with something new, as the
    /// list shows them. Not the chats of apps hidden on the PC (#700).
    fn total(
        &self,
        chats: &[nectarlink_core::ChatThreadRecord],
        hidden: &std::collections::BTreeSet<String>,
    ) -> u32 {
        let chats = chats.iter().filter(|t| !hidden.contains(&t.app)).filter(|t| self.in_chat(t) > 0);
        self.with_texts() + chats.count() as u32
    }

    /// How many text conversations have something new.
    fn with_texts(&self) -> u32 {
        self.texts.iter().filter(|c| self.in_conversation(c) > 0).count() as u32
    }
}

/// How many of `device`'s conversations have something new: the number on Messages in the rail,
/// or without its `chats` read from notifications.
pub(crate) fn conversations_with_news(device: DeviceId, chats: bool) -> u32 {
    if chats { counts(device, false).0 } else { gather(device, false).with_texts() }
}

/// Missed calls after `seen`.
fn unseen_missed(missed: &[i64], seen: i64) -> u32 {
    missed.iter().filter(|date| **date > seen).count() as u32
}

/// Shows the counts of `device` on the rail (none for no device).
pub fn watch(device: Option<DeviceId>) {
    let (changed, first) = state(|b| {
        load(b);
        let first = !std::mem::replace(&mut b.started, true);
        let changed = b.device != device;
        b.device = device;
        (changed, first)
    });
    if first {
        // The others' totals are on the device button: read them all once.
        let all: Vec<DeviceId> = core_host::host().hub.read(|s| s.devices.iter().map(|d| d.id).collect());
        for id in all {
            refresh(id);
        }
    } else if changed && let Some(id) = device {
        refresh(id);
    }
    if changed {
        publish();
    }
}

/// The Calls page is showing (or not): its missed calls are being looked at.
pub fn set_calls_open(open: bool) {
    state(|b| b.calls_open = open);
    publish();
}

/// The Notifications page is on screen (or not): what it shows is looked at.
pub fn set_notifications_open(open: bool) {
    state(|b| b.notifications_open = open);
    if open {
        mark_notifications_seen(None);
    }
    publish();
}

/// A notification was opened, acted on or answered here: it's looked at.
pub fn notification_seen(device: DeviceId, key: &str) {
    if mark_notifications_seen(Some((device, key))) {
        publish();
    }
}

/// What a phone's notifications now are, added to what was looked at
/// before: those shown now first, then the others newest first, without
/// older posts of a key shown now, up to [`SEEN_KEPT`].
fn merge_seen(before: Option<Vec<SeenNote>>, now: Vec<SeenNote>) -> Vec<SeenNote> {
    let mut kept = std::collections::HashSet::new();
    let keys: std::collections::HashSet<String> = now.iter().map(|s| s.key.clone()).collect();
    let mut out: Vec<SeenNote> = now.into_iter().filter(|s| kept.insert(s.clone())).collect();
    let mut rest: Vec<SeenNote> = before
        .unwrap_or_default()
        .into_iter()
        .filter(|s| !keys.contains(&s.key) && kept.insert(s.clone()))
        .collect();
    rest.sort_by_key(|s| std::cmp::Reverse(s.when));
    out.extend(rest);
    out.truncate(SEEN_KEPT);
    out
}

/// Marks the notifications in the feed as looked at: all of them, or one
/// (`device` and key). Says whether anything changed.
fn mark_notifications_seen(only: Option<(DeviceId, &str)>) -> bool {
    let Some(host) = core_host::try_host() else { return false };
    let shown: Vec<(DeviceId, SeenNote)> = host.hub.read(|s| {
        s.notifications
            .iter()
            .filter(|n| only.is_none_or(|(device, key)| n.device == device && n.notification.key == key))
            .map(|n| (n.device, SeenNote::of(&n.notification)))
            .collect()
    });
    let mut by_device: HashMap<DeviceId, Vec<SeenNote>> = HashMap::new();
    for (device, seen) in shown {
        by_device.entry(device).or_default().push(seen);
    }
    state(|b| {
        let mut changed = false;
        for (device, now) in by_device {
            let r = b.remembered.entry(device).or_default();
            let before = r.notifications.take();
            let merged = merge_seen(before.clone(), now);
            changed |= before.as_ref() != Some(&merged);
            r.notifications = Some(merged);
        }
        if changed {
            save(b);
        }
        changed
    })
}

/// A phone's notifications came: the first list a phone sends is what was
/// there before, already seen; after that only what was looked at is.
fn notifications_came(device: DeviceId, first_list: Option<&[nectarlink_core::Notification]>) {
    state(|b| {
        let r = b.remembered.entry(device).or_default();
        if r.notifications.is_some() {
            return;
        }
        r.notifications = Some(
            first_list
                .map(|items| merge_seen(None, items.iter().map(SeenNote::of).collect()))
                .unwrap_or_default(),
        );
        save(b);
    });
}

/// Reads a phone's conversations and calls again.
pub fn refresh(device: DeviceId) {
    read(device, Parts::ALL, false);
}

/// Reads `parts` from a phone again, and what an earlier read couldn't get.
/// With `known`, a conversation that's as it was keeps the texts read before.
fn read(device: DeviceId, parts: Parts, known: bool) {
    static READS: AtomicU64 = AtomicU64::new(1);
    let Some(node) = core_host::node() else { return };
    let parts = state(|b| b.owed.remove(&device)).unwrap_or_default().and(parts);
    if parts == Parts::default() {
        return;
    }
    let number = READS.fetch_add(1, Ordering::Relaxed);
    core_host::spawn(async move {
        let threads =
            if parts.texts { Some(node.sms_threads(device, crate::messages::THREADS).await) } else { None };
        let log = if parts.calls { Some(node.call_log(device, None, CALLS).await) } else { None };
        let (threads, no_texts) = split(threads);
        let (log, no_calls) = split(log);
        let missed = log.map(|entries| {
            entries.into_iter().filter(|e| e.direction == "missed").map(|e| e.date).collect::<Vec<_>>()
        });
        // The first time, what's there is old.
        state(|b| {
            b.note_read(device, parts, no_texts.as_ref(), no_calls.as_ref());
            let r = b.remembered.entry(device).or_default();
            if let Some(threads) = &threads
                && r.texts.is_none()
            {
                r.texts = Some(threads.iter().map(|t| (t.id.clone(), t.date)).collect());
            }
            if let Some(missed) = &missed
                && r.calls_seen.is_none()
            {
                r.calls_seen = Some(missed.iter().copied().max().unwrap_or(0));
            }
            if r.chats.is_none() {
                r.chats = Some(HashMap::new());
            }
            save(b);
        });
        tracing::info!(
            device = %device.short(),
            conversations = threads.as_ref().map(Vec::len),
            missed = missed.as_ref().map(Vec::len),
            "read what's waiting on a phone"
        );
        // A missed call counts now: which texts are new can take a few more requests.
        if missed.is_some() {
            state(|b| b.waiting.entry(device).or_default().take(number, None, missed));
            publish();
        }
        let Some(threads) = threads else { return };
        let texts = conversations(&node, device, &threads, known).await;
        state(|b| b.waiting.entry(device).or_default().take(number, Some(texts), None));
        publish();
        // The list goes by the same.
        crate::messages::news_changed(device);
        // Last: it can take many requests, one after the other. It has them counted again
        // when a chat turns out to be texts.
        crate::messages::compare_chats(&node, device, &threads).await;
    });
}

/// What a read gave, and what went wrong with it.
fn split<T>(read: Option<Result<T, Error>>) -> (Option<T>, Option<Error>) {
    match read {
        Some(Ok(got)) => (Some(got), None),
        Some(Err(e)) => (None, Some(e)),
        None => (None, None),
    }
}

/// The phone's conversations, with the received texts that could be new in
/// those that have something after what was read here. With `known`, those
/// read before for a conversation that's as it was then aren't read again.
async fn conversations(
    node: &nectarlink_core::Node,
    device: DeviceId,
    threads: &[nectarlink_core::SmsThread],
    known: bool,
) -> Vec<Conversation> {
    let (base, before) = state(|b| {
        let base = b.remembered.get(&device).and_then(|r| r.texts.clone()).unwrap_or_default();
        let before = b.waiting.get(&device).filter(|_| known).map(|w| w.texts.clone()).unwrap_or_default();
        (base, before)
    });
    let seen = crate::messages::seen_for(device);
    let mut out = Vec::new();
    for t in threads {
        let base = if t.fresh.is_some() { 0 } else { base.get(&t.id).copied().unwrap_or(0) };
        let after = base.max(seen.get(&t.id).copied().unwrap_or(0));
        let mut c =
            Conversation { id: t.id.clone(), date: t.date, unread: t.unread, fresh: t.fresh, incoming: None };
        if could_count(&c, after) {
            c.incoming = match read_before(&before, &c) {
                Some(dates) => Some(dates),
                None => node
                    .sms_messages(device, c.id.clone(), None, c.unread.min(MESSAGES))
                    .await
                    .ok()
                    .map(|m| m.into_iter().filter(|m| !m.outgoing).map(|m| m.date).collect()),
            };
        }
        out.push(c);
    }
    out
}

/// Whether a conversation may have a text that counts, so which ones came in is
/// worth reading: something after `after`, and not only texts the phone calls old.
fn could_count(c: &Conversation, after: i64) -> bool {
    c.unread > 0 && c.fresh != Some(0) && c.date > after
}

/// The received texts read `before` for a conversation that's still as it was then.
fn read_before(before: &[Conversation], now: &Conversation) -> Option<Vec<i64>> {
    before
        .iter()
        .find(|c| c.id == now.id && (c.date, c.unread, c.fresh) == (now.date, now.unread, now.fresh))
        .and_then(|c| c.incoming.clone())
}

/// A call was missed on a phone: its log has it a moment later.
pub fn missed_call(device: DeviceId) {
    core_host::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        read(device, Parts::CALLS, false);
    });
}

/// A notification went from a phone that has a text waiting: it may have
/// been dealt with there (the messaging app's own "Mark as read" button, say),
/// which changes its messages in an order that can't be told in advance. Read
/// the list again once it has settled: the phone also says when its texts
/// change, so what a conversation holds is read again only if it looks
/// different there. Only while a text waits: notifications come and go all the
/// time.
fn recheck_if_waiting(device: DeviceId) {
    let schedule = state(|b| b.pending.contains(&device) && b.rechecking.insert(device));
    if !schedule {
        return;
    }
    core_host::spawn(async move {
        tokio::time::sleep(RECHECK_AFTER).await;
        state(|b| b.rechecking.remove(&device));
        read(device, Parts::TEXTS, true);
    });
}

/// What of a phone changed with `event`, by its own word: its texts or its
/// calls. A chat read from its notifications is in the store here, so nothing
/// has to be read from the phone for it.
fn changed_parts(event: &NodeEvent) -> Option<(DeviceId, Parts)> {
    match event {
        NodeEvent::SmsChanged { device, thread: Some(thread) } if thread.starts_with("chat:") => {
            Some((*device, Parts::OWED))
        }
        NodeEvent::SmsChanged { device, .. } => Some((*device, Parts::TEXTS)),
        NodeEvent::CallLogChanged { device } => Some((*device, Parts::CALLS)),
        _ => None,
    }
}

pub fn on_event(event: &NodeEvent) {
    if let Some((device, parts)) = changed_parts(event) {
        read(device, parts, false);
        // A chat counts from the store.
        publish();
        return;
    }
    match event {
        // Chats read from their notifications are counted from the store.
        NodeEvent::NotificationPosted { device, .. } => {
            notifications_came(*device, None);
            publish();
        }
        NodeEvent::NotificationsReset { device, items } => {
            notifications_came(*device, Some(items));
            publish();
        }
        NodeEvent::NotificationRemoved { device, .. } => {
            publish();
            recheck_if_waiting(*device);
        }
        // A new connection: what came while it was away. Not another path on
        // the same one, which on a flapping link is every few seconds.
        NodeEvent::LinkChanged { device, link: LinkState::Online { .. } }
            if core_host::link_is_news(device) =>
        {
            refresh(*device);
        }
        // Its texts or calls were allowed, there or here.
        NodeEvent::Capabilities(matrix) => {
            let parts = state(|b| b.now_allowed(matrix));
            if parts != Parts::default() {
                read(matrix.device, parts, false);
            }
        }
        NodeEvent::DeviceRemoved(device) => {
            state(|b| {
                if b.remembered.remove(device).is_some() {
                    save(b);
                }
                b.waiting.remove(device);
                b.owed.remove(device);
                b.refused.remove(device);
                if b.device == Some(*device) {
                    b.device = None;
                }
            });
            publish();
        }
        _ => {}
    }
}

/// What's waiting on `device`: texts and chats, then missed calls, and whether
/// any of the first are texts.
fn counts(device: DeviceId, watched: bool) -> (u32, u32, bool) {
    let known = state(|b| {
        b.remembered.get(&device)?;
        Some(b.waiting.get(&device)?.missed.clone())
    });
    let Some(missed) = known else { return (0, 0, false) };
    let news = gather(device, false);
    let hidden = core_host::try_host()
        .map(|host| host.hub.read(crate::state::AppState::hidden_apps))
        .unwrap_or_default();
    let chats: Vec<_> = core_host::node()
        .map(|node| {
            let last = crate::messages::last_listed(news.texts.iter().map(|c| c.date));
            let listed = |id: &str| news.texts.iter().any(|c| c.id == id);
            crate::messages::chat_threads_to_count(&node, device, last, listed)
        })
        .unwrap_or_default()
        .into_iter()
        .filter(|ct| crate::messages::chat_app_visible(&ct.app))
        .collect();
    let messages = news.total(&chats, &hidden);
    let any_text = news.with_texts() > 0;
    // On the Calls page what's missed is seen as it comes.
    let calls_seen = state(|b| {
        let seen = b.remembered.get(&device).and_then(|r| r.calls_seen)?;
        if watched
            && b.calls_open
            && let Some(latest) = missed.iter().max().copied().filter(|d| *d > seen)
        {
            if let Some(r) = b.remembered.get_mut(&device) {
                r.calls_seen = Some(latest);
            }
            save(b);
            return Some(latest);
        }
        Some(seen)
    });
    (messages, calls_seen.map_or(0, |seen| unseen_missed(&missed, seen)), any_text)
}

/// Whether `n` was looked at: the same post (key and time) or, for a live
/// item (a delivery, a timer), the same key, since it changes as it goes.
fn was_seen(seen: &[SeenNote], n: &nectarlink_core::Notification) -> bool {
    seen.iter().any(|s| s.key == n.key && (s.when == n.when || n.live.is_some()))
}

/// Dismissible notifications shown in the feed (not ongoing, not hidden):
/// all of them, or with `seen` only those not looked at. A phone missing
/// from `seen` was never listed, so all of its count.
fn count_active_notifications(
    notifications: &[crate::state::NotificationView],
    is_hidden: impl Fn(&str) -> bool,
    seen: Option<&HashMap<DeviceId, Vec<SeenNote>>>,
) -> u32 {
    notifications
        .iter()
        .filter(|n| !n.notification.ongoing && !is_hidden(&n.notification.app))
        .filter(|n| {
            seen.is_none_or(|seen| !seen.get(&n.device).is_some_and(|s| was_seen(s, &n.notification)))
        })
        .count() as u32
}

fn active_notifications() -> u32 {
    let everything = crate::settings::notification_badge_all();
    // On the page, what comes is seen as it comes, whatever is counted.
    if state(|b| b.notifications_open) {
        mark_notifications_seen(None);
    }
    let seen: Option<HashMap<DeviceId, Vec<SeenNote>>> = (!everything).then(|| {
        state(|b| b.remembered.iter().filter_map(|(id, r)| Some((*id, r.notifications.clone()?))).collect())
    });
    core_host::try_host()
        .map(|host| {
            host.hub.read(|s| {
                count_active_notifications(
                    &s.notifications,
                    |app| s.app_rule(app) == crate::state::AppRule::Hidden,
                    seen.as_ref(),
                )
            })
        })
        .unwrap_or(0)
}

/// Has the counts worked out soon, and the rail told if they changed. Not here:
/// it reads every phone's chats from disk, and it's asked for with each
/// notification that comes or goes.
pub fn publish() {
    static PUBLISH: crate::worker::Coalesced =
        crate::worker::Coalesced::new("badges", std::time::Duration::from_millis(100));
    PUBLISH.ask(publish_now);
}

fn publish_now() {
    let (watched, devices) = state(|b| (b.device, b.remembered.keys().copied().collect::<Vec<_>>()));
    let mut totals = serde_json::Map::new();
    let mut with_texts = std::collections::HashSet::new();
    let mut shown = (0, 0);
    let mut waiting = 0;
    for device in devices {
        let (texts, missed, any_text) = counts(device, watched == Some(device));
        if watched == Some(device) {
            shown = (texts, missed);
        }
        if texts + missed > 0 {
            totals.insert(device.to_string(), (texts + missed).into());
            waiting += texts + missed;
        }
        if any_text {
            with_texts.insert(device);
        }
    }
    // The app's own icons, with every phone's texts and missed calls.
    crate::app_badge::set_count(waiting);
    let notifications = active_notifications();
    let all = serde_json::Value::Object(totals).to_string();
    let changed = state(|b| {
        b.pending = with_texts;
        let now = (shown.0, shown.1, notifications, all.clone());
        let changed = b.shown != now;
        b.shown = now;
        changed
    });
    if changed {
        tracing::info!(
            texts = shown.0,
            missed = shown.1,
            notifications,
            devices = %all,
            "badges changed"
        );
        crate::bridge::home_discovery::show_badges(shown.0, shown.1, notifications, &all);
    }
}

#[cfg(test)]
mod tests {
    use nectarlink_core::Notification;

    use super::*;

    use crate::messages_local::Local;
    use std::collections::BTreeSet;

    fn conversation(id: &str, date: i64, unread: u32, incoming: Option<Vec<i64>>) -> Conversation {
        Conversation { id: id.into(), date, unread, fresh: None, incoming }
    }

    #[test]
    fn saves_are_written_in_order_and_quitting_waits_for_them() {
        let dir = tempfile::tempdir().unwrap();
        for n in 0..20 {
            let kept = Remembered { calls_seen: Some(n), ..Default::default() };
            write_later(dir.path(), seal(dir.path()), HashMap::from([("aa".to_owned(), kept)]));
        }
        assert!(flush(std::time::Duration::from_secs(20)));
        let kept = read_file(dir.path(), &seal(dir.path()), false, false).unwrap();
        assert_eq!(kept["aa"].calls_seen, Some(19));
    }

    /// The file's key as a start has it.
    fn seal(dir: &Path) -> Arc<DataKey> {
        let store = Arc::new(nectarlink_core::PlainKeyProtector);
        Arc::new(DataKey::new(dir, conversation_marks::KEY_FILE, store))
    }

    #[test]
    fn a_plain_file_is_sealed_without_the_names_of_chats_and_then_gone() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join(FILE.plain);
        let kept = r#"{"aa":{"texts":{"1":5},"chats":{"chat:wa:maya":9},"calls_seen":7,
            "notifications":[{"key":"0|wa|1|maya","when":3}]}}"#;
        std::fs::write(&plain, kept).unwrap();
        for start in 0..2 {
            let kept = read_file(dir.path(), &seal(dir.path()), false, false).unwrap();
            let aa = &kept["aa"];
            assert_eq!((aa.texts.as_ref().map(|t| t["1"]), aa.calls_seen), (Some(5), Some(7)), "{start}");
            assert_eq!(aa.chats, Some(HashMap::new()), "they count, and none is named");
            assert_eq!(aa.notifications, Some(vec![seen("0|wa|1|maya", 3)]));
            assert!(!plain.exists());
            for file in std::fs::read_dir(dir.path()).unwrap().flatten() {
                let bytes = std::fs::read(file.path()).unwrap();
                assert!(!bytes.windows(4).any(|w| w == b"maya"), "{:?}", file.file_name());
            }
        }
    }

    #[test]
    fn clearing_forgets_all_but_what_is_still_shown() {
        let mut r = Remembered {
            texts: Some(HashMap::from([("1".into(), 5)])),
            chats: Some(HashMap::new()),
            calls_seen: Some(7),
            notifications: Some(vec![seen("shown", 1), seen("gone", 2)]),
        };
        r.forget(|key| key == "shown");
        assert_eq!(r.texts, None, "read again, all of them are old");
        assert_eq!(r.notifications, Some(vec![seen("shown", 1)]));
        assert_eq!((r.chats, r.calls_seen), (Some(HashMap::new()), Some(7)));
    }

    /// A connection's first read is still at it when a text or a missed call comes and is read.
    #[test]
    fn an_older_read_never_takes_the_place_of_a_newer_one() {
        let mut waiting = Waiting::default();
        let texts = |date| Some(vec![conversation("1", date, 1, None)]);
        waiting.take(2, texts(200), None);
        waiting.take(3, None, Some(vec![300]));
        waiting.take(1, texts(100), Some(Vec::new()));
        assert_eq!((waiting.texts[0].date, &waiting.missed[..]), (200, &[300][..]));
        // Each goes by its own: a read of the calls alone says nothing of the texts.
        waiting.take(4, texts(400), None);
        assert_eq!((waiting.texts[0].date, &waiting.missed[..]), (400, &[300][..]));
    }

    fn note_view(device_byte: u8, key: &str, app: &str, ongoing: bool) -> crate::state::NotificationView {
        crate::state::NotificationView {
            device: DeviceId([device_byte; 32]),
            notification: Notification {
                key: key.into(),
                app: app.into(),
                app_name: app.into(),
                title: Some("Title".into()),
                text: Some("Body".into()),
                sub: None,
                when: 100,
                actions: Vec::new(),
                silent: false,
                ongoing,
                sounded: false,
                lock_screen: Default::default(),
                icon: None,
                image: None,
                live: None,
                conversation: None,
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn count(
        texts: &[Conversation],
        base: Option<&HashMap<String, i64>>,
        seen: &HashMap<String, i64>,
        chats: &[nectarlink_core::ChatThreadRecord],
        chats_read: bool,
        hidden: &BTreeSet<String>,
        open: Option<&str>,
        local: &Local,
    ) -> u32 {
        let news = News {
            texts: texts.to_vec(),
            texts_base: base.cloned(),
            chats_read,
            seen: seen.clone(),
            local: local.clone(),
            open: open.map(str::to_owned),
        };
        news.total(chats, hidden)
    }

    fn unread_texts(
        texts: &[Conversation],
        base: &HashMap<String, i64>,
        seen: &HashMap<String, i64>,
        open: Option<&str>,
    ) -> u32 {
        count(texts, Some(base), seen, &[], false, &BTreeSet::new(), open, &Local::default())
    }

    fn chat(id: &str, app: &str, updated_ms: i64, unread: u32) -> nectarlink_core::ChatThreadRecord {
        nectarlink_core::ChatThreadRecord {
            peer: DeviceId([1; 32]),
            thread_id: id.into(),
            app: app.into(),
            app_name: String::new(),
            notification_key: String::new(),
            reply_action_id: None,
            title: String::new(),
            is_group: false,
            snippet: String::new(),
            last_sender: None,
            updated_ms,
            unread,
            active: true,
            avatar: None,
            app_icon: None,
        }
    }

    #[test]
    fn active_notifications_badge_skips_ongoing_and_hidden_apps() {
        let items = vec![
            note_view(1, "k1", "com.chat", false),
            note_view(2, "k2", "com.mail", false),
            note_view(1, "k3", "com.vpn", true),
            note_view(2, "k4", "com.noisy", false),
        ];
        assert_eq!(count_active_notifications(&items, |app| app == "com.noisy", None), 2);
        assert_eq!(count_active_notifications(&[], |_| false, None), 0);
    }

    fn seen(key: &str, when: i64) -> SeenNote {
        SeenNote { key: key.into(), when }
    }

    #[test]
    fn notifications_count_only_what_came_since_they_were_looked_at() {
        let items = vec![
            note_view(1, "k1", "com.chat", false),
            note_view(1, "k2", "com.mail", false),
            note_view(2, "k3", "com.chat", false),
            note_view(1, "k4", "com.vpn", true),
        ];
        // k1 was looked at; phone 2 was never listed, so all of its count.
        let looked = HashMap::from([(DeviceId([1; 32]), vec![seen("k1", 100)])]);
        assert_eq!(count_active_notifications(&items, |_| false, Some(&looked)), 2);
        // Everything looked at: nothing, until the same key is posted again.
        let looked = HashMap::from([
            (DeviceId([1; 32]), vec![seen("k1", 100), seen("k2", 100)]),
            (DeviceId([2; 32]), vec![seen("k3", 100)]),
        ]);
        assert_eq!(count_active_notifications(&items, |_| false, Some(&looked)), 0);
        let mut again = items.clone();
        again[0].notification.when = 200;
        assert_eq!(count_active_notifications(&again, |_| false, Some(&looked)), 1);
        // Counting everything on the phone ignores what was looked at.
        assert_eq!(count_active_notifications(&items, |_| false, None), 3);
        // A key looked at on one phone says nothing about another's.
        let looked = HashMap::from([(DeviceId([1; 32]), vec![seen("k3", 100)])]);
        let only_other = vec![note_view(2, "k3", "com.chat", false)];
        assert_eq!(count_active_notifications(&only_other, |_| false, Some(&looked)), 1);
    }

    #[test]
    fn a_live_item_moving_on_stays_looked_at() {
        let mut live = note_view(1, "ride", "com.taxi", false);
        live.notification.live = Some(nectarlink_core::NotificationLive::default());
        live.notification.when = 500;
        let looked = HashMap::from([(DeviceId([1; 32]), vec![seen("ride", 100)])]);
        assert_eq!(count_active_notifications(&[live.clone()], |_| false, Some(&looked)), 0);
        live.notification.live = None;
        assert_eq!(count_active_notifications(&[live], |_| false, Some(&looked)), 1);
    }

    #[test]
    fn what_was_looked_at_keeps_the_shown_first_and_stays_bounded() {
        // Shown now first, then the rest newest first, with no older post of a shown key.
        let merged = merge_seen(
            Some(vec![seen("a", 10), seen("b", 30), seen("c", 20)]),
            vec![seen("b", 40), seen("d", 5)],
        );
        assert_eq!(merged, vec![seen("b", 40), seen("d", 5), seen("c", 20), seen("a", 10)]);
        // The same post twice is kept once.
        assert_eq!(merge_seen(None, vec![seen("a", 1), seen("a", 1)]), vec![seen("a", 1)]);
        // Never more than SEEN_KEPT, dropping the oldest of what isn't shown.
        let before: Vec<SeenNote> = (0..SEEN_KEPT as i64).map(|i| seen(&format!("old{i}"), i)).collect();
        let merged = merge_seen(Some(before), vec![seen("new", 0)]);
        assert_eq!(merged.len(), SEEN_KEPT);
        assert_eq!(merged[0], seen("new", 0));
        assert!(!merged.contains(&seen("old0", 0)));
        assert!(merged.contains(&seen(&format!("old{}", SEEN_KEPT - 1), SEEN_KEPT as i64 - 1)));
    }

    #[test]
    fn what_was_kept_before_notifications_were_counted_still_reads() {
        let old: Remembered =
            serde_json::from_str(r#"{"texts":{"1":5},"chats":null,"calls_seen":7}"#).unwrap();
        assert_eq!(old.notifications, None);
        assert_eq!(old.calls_seen, Some(7));
        let kept = Remembered { notifications: Some(vec![seen("k", 9)]), ..Remembered::default() };
        let back: Remembered = serde_json::from_slice(&serde_json::to_vec(&kept).unwrap()).unwrap();
        assert_eq!(back, kept);
    }

    #[test]
    fn a_conversation_marked_unread_is_only_bold_and_not_counted() {
        let base = HashMap::new();
        let none = HashMap::new();
        let mut local = Local::default();
        local.mark_unread("1");
        local.mark_unread("chat:wa:maya");
        let texts = vec![conversation("1", 300, 2, Some(vec![300, 200]))];
        let chats = vec![chat("chat:wa:maya", "wa", 50, 3)];
        // Two conversations with something new: marked unread adds nothing on top.
        assert_eq!(count(&texts, Some(&base), &none, &chats, true, &BTreeSet::new(), None, &local), 2);
        // With nothing new, marked ones don't count.
        let quiet = vec![conversation("1", 300, 0, Some(vec![]))];
        let read = vec![chat("chat:wa:maya", "wa", 50, 0)];
        let hidden = BTreeSet::new();
        assert_eq!(count(&quiet, Some(&base), &none, &read, true, &hidden, None, &local), 0);
        assert_eq!(count(&quiet, None, &none, &read, false, &hidden, None, &local), 0);
    }

    #[test]
    fn chats_of_hidden_apps_never_count() {
        let base = HashMap::new();
        let none = HashMap::new();
        let mut local = Local::default();
        local.mark_unread("chat:wa:maya");
        let chats = vec![chat("chat:wa:maya", "wa", 50, 3), chat("chat:sig:ali", "sig", 60, 1)];
        let hidden = BTreeSet::from(["wa".to_owned()]);
        assert_eq!(count(&[], Some(&base), &none, &chats, true, &hidden, None, &local), 1);
    }

    #[test]
    fn a_conversation_deleted_here_counts_only_what_came_after() {
        let base = HashMap::new();
        let none = HashMap::new();
        let hidden = BTreeSet::new();
        let mut local = Local::default();
        local.delete_thread("1", 200);
        // Deleted: nothing, whatever the phone says.
        let texts = vec![conversation("1", 200, 4, Some(vec![200, 150, 100, 90]))];
        assert_eq!(count(&texts, Some(&base), &none, &[], false, &hidden, None, &local), 0);
        // Back with one new text: the conversation counts again.
        let texts = vec![conversation("1", 300, 5, Some(vec![300, 200, 150, 100, 90]))];
        assert_eq!(count(&texts, Some(&base), &none, &[], false, &hidden, None, &local), 1);
        // When the phone couldn't say which, one.
        let texts = vec![conversation("1", 300, 5, None)];
        assert_eq!(count(&texts, Some(&base), &none, &[], false, &hidden, None, &local), 1);
    }

    #[test]
    fn only_new_received_texts_not_read_here_count() {
        let base = HashMap::from([("1".to_owned(), 100), ("2".to_owned(), 200)]);
        let none = HashMap::new();
        // The phone says 2 unread, but one of them was there at first.
        let texts = vec![conversation("1", 300, 2, Some(vec![300, 90]))];
        assert_eq!(unread_texts(&texts, &base, &none, None), 1);
        // Read here up to the newest: nothing. Up to a text before it: that one.
        let seen = HashMap::from([("1".to_owned(), 300)]);
        assert_eq!(unread_texts(&texts, &base, &seen, None), 0);
        let texts = vec![conversation("1", 400, 3, Some(vec![400, 300, 250]))];
        assert_eq!(unread_texts(&texts, &base, &seen, None), 1);
        // A conversation that wasn't there at first counts from its start, once
        // whatever it holds.
        let texts = vec![conversation("9", 50, 2, Some(vec![50, 40]))];
        assert_eq!(unread_texts(&texts, &base, &none, None), 1);
        // Nothing after what was there: not counted, whatever the phone says.
        let texts = vec![conversation("2", 200, 5, None)];
        assert_eq!(unread_texts(&texts, &base, &none, None), 0);
        // When the phone couldn't say which texts, its count stands.
        let texts = vec![conversation("2", 250, 3, None)];
        assert_eq!(unread_texts(&texts, &base, &none, None), 1);
        // The one being read doesn't count.
        let texts = vec![conversation("1", 300, 2, Some(vec![300]))];
        assert_eq!(unread_texts(&texts, &base, &none, Some("1")), 0);
    }

    // The rail's number is how many conversations in the list have a badge.
    #[test]
    fn the_count_is_the_conversations_with_a_badge_in_the_list() {
        // What each looks like to begin with, all there before the PC was.
        let base: HashMap<String, i64> = (1..=4).map(|i| (i.to_string(), 100)).collect();
        let fresh = |id: &str, unread: u32, fresh: u32| Conversation {
            fresh: Some(fresh),
            ..conversation(id, 100, unread, Some(vec![100; unread as usize]))
        };
        // Badges of 1, 2 and 8, and one the phone calls old: only bold there.
        let texts = [fresh("1", 1, 1), fresh("2", 2, 2), fresh("3", 9, 8), fresh("4", 5, 0)];
        assert_eq!(unread_texts(&texts, &base, &HashMap::new(), None), 3);
        // Opening one takes one off, not eight.
        assert_eq!(unread_texts(&texts, &base, &HashMap::new(), Some("3")), 2);
        let seen = HashMap::from([("3".to_owned(), 100)]);
        assert_eq!(unread_texts(&texts, &base, &seen, None), 2);
        // Chats count as they show too, from when the phone was first read.
        let chats = [chat("chat:wa:maya", "wa", 50, 3), chat("chat:wa:ali", "wa", 60, 0)];
        let chats = |read| {
            count(&[], Some(&base), &HashMap::new(), &chats, read, &BTreeSet::new(), None, &Local::default())
        };
        assert_eq!((chats(true), chats(false)), (1, 0));
    }

    /// The list, the badges and the local API ask the same for a conversation's number.
    #[test]
    fn a_conversations_number_is_the_same_wherever_it_shows() {
        let listed = |id: &str, date, unread, fresh| nectarlink_core::SmsThread {
            id: id.into(),
            addresses: vec!["+15550100".into()],
            names: Vec::new(),
            snippet: String::new(),
            date,
            unread,
            fresh,
            photo: None,
        };
        let mut news = News {
            texts: vec![conversation("1", 300, 4, Some(vec![300, 250, 90]))],
            texts_base: Some(HashMap::from([("1".into(), 100), ("2".into(), 200)])),
            chats_read: true,
            ..News::default()
        };
        // The phone counts four; two came since it was first read, as the badges know.
        assert_eq!(news.in_texts(&listed("1", 300, 4, None)), 2);
        assert_eq!(news.with_texts(), 1);
        // Left unread there from before: the list showed all of them, the badges none.
        assert_eq!(news.in_texts(&listed("2", 200, 5, None)), 0);
        // One the badges didn't ask about, further down the list.
        assert_eq!(news.in_texts(&listed("70", 50, 3, None)), 3);
        // A phone that says how many are new never has more, whatever else is unread.
        assert_eq!(news.in_texts(&listed("3", 300, 3, Some(1))), 1);
        assert_eq!(news.in_texts(&listed("3", 300, 3, Some(9))), 3);
        assert_eq!(news.in_texts(&listed("3", 300, 3, Some(0))), 0);
        // Read here, then open, then deleted here.
        news.seen.insert("1".into(), 250);
        assert_eq!(news.in_texts(&listed("1", 300, 4, None)), 1);
        assert_eq!(news.in_chat(&chat("chat:wa:maya", "wa", 50, 3)), 3);
        news.open = Some("1".into());
        assert_eq!((news.in_texts(&listed("1", 300, 4, None)), news.with_texts()), (0, 0));
        news.open = None;
        news.local.delete_thread("1", 300);
        news.local.delete_thread("chat:wa:maya", 50);
        assert_eq!(news.in_texts(&listed("1", 300, 4, None)), 0);
        assert_eq!(news.in_chat(&chat("chat:wa:maya", "wa", 50, 3)), 0);
        // Never read: which are new isn't known, unless the phone says.
        let unread = News::default();
        assert_eq!(unread.in_texts(&listed("1", 300, 4, None)), 0);
        assert_eq!(unread.in_texts(&listed("1", 300, 4, Some(2))), 2);
    }

    /// One notification of a chat costs no read from the phone, and what changed
    /// there is read on its own (#1729).
    #[test]
    fn only_what_changed_on_the_phone_is_read_again() {
        let device = DeviceId([7; 32]);
        let texts =
            |thread: Option<&str>| NodeEvent::SmsChanged { device, thread: thread.map(str::to_owned) };
        assert_eq!(changed_parts(&texts(Some("chat:com.chat:maya"))), Some((device, Parts::OWED)));
        assert_eq!(changed_parts(&texts(Some("12"))), Some((device, Parts::TEXTS)));
        assert_eq!(changed_parts(&texts(None)), Some((device, Parts::TEXTS)));
        assert_eq!(changed_parts(&NodeEvent::CallLogChanged { device }), Some((device, Parts::CALLS)));
        let notification = note_view(7, "k", "com.chat", false).notification;
        assert_eq!(changed_parts(&NodeEvent::NotificationPosted { device, notification }), None);
        // What couldn't be read before comes along.
        assert_eq!(Parts::CALLS.and(Parts::OWED), Parts::CALLS);
        assert_eq!(Parts::CALLS.and(Parts::TEXTS), Parts::ALL);
    }

    /// What a phone doesn't allow isn't asked for at each chat's notification, and is read
    /// once it's allowed.
    #[test]
    fn what_a_phone_refuses_is_read_once_its_allowed() {
        let device = DeviceId([7; 32]);
        let matrix = |works: &[&'static str]| CapabilityMatrix {
            device,
            features: works.iter().map(|id| (*id, FeatureState::Available)).collect(),
        };
        let (texts, calls) = ("messages.sms", "calls.log");
        let mut b = Badges::default();
        b.note_read(device, Parts::ALL, Some(&Error::Unsupported), Some(&Error::Denied));
        assert_eq!(b.owed.get(&device), None);
        assert_eq!(b.now_allowed(&matrix(&[])), Parts::default());
        assert_eq!(b.now_allowed(&matrix(&[texts])), Parts::TEXTS);
        assert_eq!(b.now_allowed(&matrix(&[texts])), Parts::default(), "once");
        b.note_read(device, Parts::TEXTS, None, None);
        assert_eq!(b.now_allowed(&matrix(&[texts, calls])), Parts::CALLS);

        // One that didn't answer, or is busy, is asked with the next thing.
        b.note_read(device, Parts::ALL, Some(&Error::Timeout), Some(&Error::Busy));
        assert_eq!(b.owed.remove(&device), Some(Parts::ALL));
        assert_eq!(b.now_allowed(&matrix(&[texts, calls])), Parts::default());
        // Read after all: nothing is left to wait for.
        b.note_read(device, Parts::ALL, None, Some(&Error::Unsupported));
        b.note_read(device, Parts::ALL, None, None);
        assert_eq!(b.now_allowed(&matrix(&[texts, calls])), Parts::default());
        assert!(b.owed.is_empty());
    }

    #[test]
    fn a_conversation_is_read_only_when_it_could_count_and_looks_different() {
        let known = Conversation { fresh: Some(1), ..conversation("1", 300, 2, Some(vec![300, 200])) };
        assert!(could_count(&known, 299));
        assert!(!could_count(&known, 300), "read here");
        // Left unread on the phone long ago: never counted, so never read.
        let old = Conversation { fresh: Some(0), ..known.clone() };
        assert!(!could_count(&old, 0));
        assert_eq!(unread_texts(std::slice::from_ref(&old), &HashMap::new(), &HashMap::new(), None), 0);
        assert!(could_count(&conversation("1", 300, 2, None), 0), "the phone doesn't say which are new");

        let before = [known.clone()];
        let now = Conversation { incoming: None, ..known.clone() };
        assert_eq!(read_before(&before, &now), Some(vec![300, 200]));
        for changed in [
            Conversation { date: 400, ..now.clone() },
            Conversation { unread: 1, ..now.clone() },
            Conversation { fresh: Some(2), ..now.clone() },
            Conversation { id: "2".into(), ..now.clone() },
        ] {
            assert_eq!(read_before(&before, &changed), None);
        }
        assert_eq!(read_before(std::slice::from_ref(&now), &now), None, "couldn't be read before");
    }

    #[test]
    fn missed_calls_count_until_looked_at() {
        assert_eq!(unseen_missed(&[100, 200, 300], 150), 2);
        assert_eq!(unseen_missed(&[100, 200, 300], 300), 0);
        assert_eq!(unseen_missed(&[], 0), 0);
    }

    // The rail reads HomeDiscovery.deviceBadges: each device's texts and
    // missed calls together, by device ID, listing only devices with some.
    #[test]
    fn device_badges_keep_the_shape_qml_reads() {
        let busy = DeviceId([0xB1; 32]);
        let quiet = DeviceId([0xB2; 32]);
        state(|b| {
            for (device, missed) in [(busy, vec![20, 30, 5]), (quiet, vec![5])] {
                let remembered =
                    Remembered { texts: Some(HashMap::new()), calls_seen: Some(10), ..Default::default() };
                b.remembered.insert(device, remembered);
                b.waiting.insert(device, Waiting { missed, ..Default::default() });
            }
        });
        publish_now();
        let shown = state(|b| {
            for device in [busy, quiet] {
                b.remembered.remove(&device);
                b.waiting.remove(&device);
            }
            b.shown.3.clone()
        });
        let badges: serde_json::Value = serde_json::from_str(&shown).expect("valid JSON");
        assert!(badges.is_object());
        assert_eq!(badges[busy.to_string()], serde_json::json!(2), "two missed calls after the last look");
        assert!(badges.get(quiet.to_string()).is_none(), "nothing waiting: not listed");
    }
}
