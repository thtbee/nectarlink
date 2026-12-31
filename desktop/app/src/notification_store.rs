// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the app keeps about notifications between runs: the user's rules
//! for apps (and those apps' names), whether history is kept, the history
//! itself, and the notifications cleared here, so they don't come back when
//! the app starts again and the phone sends them. Files in the data folder,
//! written in the background shortly after a change.
//!
//! The rules are settings, in plain JSON. The other two tell what came in and
//! from whom, so they're sealed with a [`DataKey`] the platform's key store
//! holds. Up to 0.1.7 they were plain JSON too: such a file is taken over once,
//! and goes only when what it held has been read back from the sealed one.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};

use nectarlink_core::{
    DataKey, DeviceId, KeyProtector,
    state_file::{self, Kept, beside},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    core_host,
    state::{AppRule, AppState, Changes, ClearedPost, HistoryEntry, unix_ms},
};

const RULES_FILE: &str = "notification-rules.json";
const HISTORY: SealedList =
    SealedList { sealed: "notification-history.enc", plain: "notification-history.json" };
const CLEARED: SealedList =
    SealedList { sealed: "notification-cleared.enc", plain: "notification-cleared.json" };
/// The key both are sealed with, itself sealed by the platform's key store.
pub const KEY_FILE: &str = "notifications.key";
/// Changes come in bursts (a phone reconnecting resends everything).
const SAVE_DELAY: Duration = Duration::from_secs(2);
/// How long a file that couldn't be opened is kept aside: longer than any
/// history, so nothing in it would still be shown.
const KEEP_ASIDE: Duration = Duration::from_secs(31 * 24 * 3600);

/// Serializes snapshot-through-write/remove for the rules and the history,
/// including `clear_disk`, so a slow save can never overlap or overwrite a newer
/// clear. Holds which of the files weren't read yet: those aren't written over.
/// Taken before the hub's lock, never while holding it.
static UNREAD: Mutex<Unread> = Mutex::new(Unread { rules: true, history: true, cleared: true });
/// Serializes snapshot-through-write/remove for the cleared notifications
/// and tracks the last persisted set.
static SAVED_CLEARED: Mutex<Option<Vec<Cleared>>> = Mutex::new(None);
/// What seals the two lists, once the platform's key store is known.
static SEAL: OnceLock<DataKey> = OnceLock::new();
/// The key store has opened this PC's own key in this run. What it still can't
/// open then is another account's, another PC's or damaged, not just locked.
static KEY_STORE_OPENS: AtomicBool = AtomicBool::new(false);
/// The user starts without history (#1810), and the last run's couldn't be deleted yet: it
/// isn't read either, and goes as soon as it can.
static HISTORY_LEFT: AtomicBool = AtomicBool::new(false);
/// This run started without the history of the last one, so what's missing in it says nothing.
static STARTED_EMPTY: AtomicBool = AtomicBool::new(false);
/// A save is waiting for its [`SAVE_DELAY`] to pass.
static RULES_PENDING: AtomicBool = AtomicBool::new(false);
static CLEARED_PENDING: AtomicBool = AtomicBool::new(false);

/// Files whose contents aren't known: not read yet, or there but not readable
/// (security software holding them, or a key store that's locked).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Unread {
    rules: bool,
    history: bool,
    cleared: bool,
}

fn unread() -> MutexGuard<'static, Unread> {
    UNREAD.lock().unwrap_or_else(|e| e.into_inner())
}

/// A list or a map kept sealed, and the plain file an earlier version kept it in.
pub(crate) struct SealedList {
    pub(crate) sealed: &'static str,
    pub(crate) plain: &'static str,
}

/// What reading a sealed file found.
enum Opened<T> {
    List(T),
    Missing,
    /// Something holds the file: it can be read later.
    Held,
    /// It was read, but the key doesn't open it.
    Locked,
}

impl SealedList {
    /// What's kept, or `None` while that can't be known. A plain file an earlier
    /// version left is `join`ed to it (the sealed list, then the plain one) and
    /// sealed. `give_up`: a file the key doesn't open is set aside.
    pub(crate) fn read<T: Default + Serialize + DeserializeOwned, P: DeserializeOwned>(
        &self,
        dir: &Path,
        seal: &DataKey,
        wait: bool,
        give_up: bool,
        join: impl FnOnce(T, P) -> T,
    ) -> Option<T> {
        let path = dir.join(self.sealed);
        let sealed = match open_list(&path, seal, wait) {
            Opened::List(list) => list,
            Opened::Missing => T::default(),
            Opened::Locked if give_up => {
                tracing::warn!(file = self.sealed, "can't open this here; set aside, starting empty");
                state_file::set_aside(&path);
                if path.exists() {
                    return None;
                }
                T::default()
            }
            Opened::Held => return None,
            Opened::Locked => {
                // Every save tries again, so only the start says so.
                if wait {
                    tracing::warn!(file = self.sealed, "can't open this now; left as it is");
                }
                return None;
            }
        };
        let plain_path = dir.join(self.plain);
        let plain: Kept<P> =
            if wait { state_file::read(&plain_path) } else { state_file::read_once(&plain_path) };
        let plain = match plain {
            Kept::Read(plain) => plain,
            Kept::Missing | Kept::Corrupt => {
                // Half a write from before; nothing reads it.
                let _ = remove(&beside(&plain_path, ".tmp"));
                return Some(sealed);
            }
            Kept::Unreadable(_) => return None,
        };
        let list = join(sealed, plain);
        match self.save(dir, seal, &list) {
            Ok(()) => tracing::info!(file = self.sealed, "sealed what an earlier version kept in plain text"),
            // It stays where it was, and the next save tries again.
            Err(e) => tracing::warn!(error = %e, file = self.plain, "can't seal this yet"),
        }
        Some(list)
    }

    /// Keeps `list`, or nothing when it's empty. A plain file goes once the
    /// sealed one was read back.
    pub(crate) fn save(&self, dir: &Path, seal: &DataKey, list: &impl Serialize) -> std::io::Result<()> {
        let json = serde_json::to_vec(list).map_err(std::io::Error::other)?;
        if json == b"[]" || json == b"{}" {
            return self.remove(dir);
        }
        let path = dir.join(self.sealed);
        state_file::write_private(&path, &seal.protect(&json)?)?;
        let plain = dir.join(self.plain);
        if plain.exists() {
            if seal.unprotect(&state_file::read_bytes(&path)?)? != json {
                return Err(std::io::Error::other("the sealed file doesn't read back the same"));
            }
            remove(&beside(&plain, ".tmp"))?;
            remove(&plain)?;
        }
        Ok(())
    }

    /// Removes the list, sealed or plain.
    fn remove(&self, dir: &Path) -> std::io::Result<()> {
        for name in [self.sealed, self.plain] {
            let path = dir.join(name);
            remove(&beside(&path, ".tmp"))?;
            remove(&path)?;
        }
        Ok(())
    }

    /// Removes the list and every copy of it, also those set aside.
    pub(crate) fn erase(&self, dir: &Path) -> std::io::Result<()> {
        let removed = self.remove(dir);
        for name in [self.sealed, self.plain] {
            remove(&beside(&dir.join(name), ".bad"))?;
        }
        removed
    }
}

fn open_list<T: DeserializeOwned>(path: &Path, seal: &DataKey, wait: bool) -> Opened<T> {
    let bytes = if wait { state_file::read_bytes(path) } else { fs::read(path) };
    let bytes = match bytes {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Opened::Missing,
        Err(e) => {
            tracing::warn!(error = %e, "can't read a sealed file");
            return Opened::Held;
        }
    };
    let json = match seal.unprotect(&bytes) {
        Ok(json) => json,
        Err(e) => {
            tracing::debug!(error = %e, "can't open a sealed file");
            return Opened::Locked;
        }
    };
    match serde_json::from_slice(&json) {
        Ok(list) => Opened::List(list),
        Err(_) => {
            tracing::warn!("a sealed file isn't what it should be; set aside");
            state_file::set_aside(path);
            Opened::Missing
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Rules {
    /// Keep a day of history.
    history: bool,
    /// Per app (package name): its name, and its rule if not "show".
    apps: BTreeMap<String, AppEntry>,
}

impl Default for Rules {
    fn default() -> Self {
        Rules { history: true, apps: BTreeMap::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct AppEntry {
    name: String,
    rule: serde_json::Value,
    expanded: bool,
    /// Its notifications pop up as NectarLink's own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    own_popups: bool,
    /// The devices that sent its notifications. Versions before 0.1.9 didn't keep them.
    #[serde(skip_serializing_if = "Option::is_none")]
    phones: Option<Vec<String>>,
    /// What a newer version keeps for it.
    #[serde(flatten)]
    newer: crate::settings::Unknown,
}

impl Default for AppEntry {
    fn default() -> Self {
        AppEntry {
            name: String::new(),
            rule: serde_json::json!(AppRule::Show),
            expanded: false,
            own_popups: false,
            phones: None,
            newer: Default::default(),
        }
    }
}

/// A notification cleared here: which post (its key and post time) on which device.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Cleared {
    device: String,
    key: String,
    when: i64,
    /// A download under way (#1723); earlier versions didn't keep it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    download: bool,
}

fn cleared_snapshot(state: &AppState) -> Vec<Cleared> {
    let mut cleared: Vec<Cleared> = state
        .cleared
        .iter()
        .map(|((device, key), c)| Cleared {
            device: device.to_string(),
            key: key.clone(),
            when: c.when,
            download: c.download,
        })
        .collect();
    cleared.sort();
    cleared
}

/// Deletes the last run's history, before anything here is read. That needs no key, so a key
/// store that's still locked doesn't matter. Which notifications were cleared here stays:
/// they'd come back otherwise. Their pictures go at every start.
pub fn start_empty_at(dir: &Path) {
    HISTORY_LEFT.store(true, Ordering::Release);
    STARTED_EMPTY.store(true, Ordering::Release);
    may_read_history(dir, &unread(), &HISTORY_LEFT);
}

/// Whether some of the history [`start_empty_at`] should have deleted is still there.
pub fn history_left() -> bool {
    HISTORY_LEFT.load(Ordering::Acquire)
}

/// Whether the history on the disk may be read. One that's `left` from before an empty start
/// is deleted first, and never once this run has a history of its own.
fn may_read_history(dir: &Path, unread: &Unread, left: &AtomicBool) -> bool {
    if !unread.history || !left.load(Ordering::Acquire) {
        return true;
    }
    match HISTORY.erase(dir) {
        Ok(()) => {
            left.store(false, Ordering::Release);
            true
        }
        Err(e) => {
            tracing::warn!(error = %e, "can't start without notification history yet");
            false
        }
    }
}

/// Loads the rules, which the first window needs. The sealed lists come with
/// [`open`], once the platform's key store is known.
pub fn load(dir: &Path) {
    let mut unread = unread();
    core_host::host().hub.update(|s| load_rules(dir, &mut unread, s, true));
}

/// Opens the sealed lists with the platform's key `store`. Before the core
/// starts: a phone's notifications come right after, and those cleared here
/// must stay away.
pub fn open(dir: &Path, store: Arc<dyn KeyProtector>) {
    SEAL.get_or_init(|| DataKey::new(dir, KEY_FILE, store));
    read_rest(dir, true);
}

/// The key store opened this PC's own key: a list it still can't open is set
/// aside, so what comes from now on is kept.
pub fn key_store_opens(dir: &Path) {
    KEY_STORE_OPENS.store(true, Ordering::Release);
    // Also with no list left to read: with a key that doesn't open, nothing would be kept.
    if let Some(Err(e)) = SEAL.get().map(DataKey::set_aside_unreadable) {
        tracing::warn!(error = %e, "can't read the notifications' key yet");
    }
    read_rest(dir, true);
}

/// Reads the files still unread into the state, if they can be now. What was
/// changed since the app started stays on top of them. `wait`: tries for a
/// moment where something holds a file, which only the start has time for.
fn read_rest(dir: &Path, wait: bool) {
    let mut unread = unread();
    if *unread == Unread::default() {
        return;
    }
    let hub = &core_host::host().hub;
    if unread.rules {
        hub.update(|s| load_rules(dir, &mut unread, s, wait));
    }
    let Some(seal) = SEAL.get() else { return };
    // Whether history is kept at all is in the rules.
    let may_read = may_read_history(dir, &unread, &HISTORY_LEFT);
    let keeps_history = (!unread.rules && may_read).then(|| hub.read(|s| s.history_enabled));
    let give_up = KEY_STORE_OPENS.load(Ordering::Acquire);
    // Not while the state is locked: a key store can take its time.
    let found = Found::read(dir, seal, &mut unread, keeps_history, wait, give_up);
    let whole = keeps_history == Some(true) && !unread.history && !STARTED_EMPTY.load(Ordering::Acquire);
    if whole || !found.history.is_empty() || !found.cleared.is_empty() {
        hub.update(|s| {
            s.history_whole |= whole;
            found.add_to(s)
        });
    }
}

fn load_rules(dir: &Path, unread: &mut Unread, state: &mut AppState, wait: bool) -> Changes {
    if !unread.rules {
        return Changes::NONE;
    }
    let path = dir.join(RULES_FILE);
    let rules: Kept<Rules> = if wait { state_file::read(&path) } else { state_file::read_once(&path) };
    if matches!(rules, Kept::Unreadable(_)) {
        return Changes::NONE;
    }
    unread.rules = false;
    add_rules(dir, state, rules.or_default());
    Changes::APPS | Changes::HISTORY | Changes::NOTIFICATIONS
}

/// What the sealed lists held.
#[derive(Default)]
struct Found {
    history: Vec<HistoryEntry>,
    cleared: Vec<Cleared>,
}

impl Found {
    /// Reads the lists still `unread`. `keeps_history` is what the rules say, once
    /// they're known. `give_up`: see [`SealedList::read`].
    fn read(
        dir: &Path,
        seal: &DataKey,
        unread: &mut Unread,
        keeps_history: Option<bool>,
        wait: bool,
        give_up: bool,
    ) -> Self {
        let mut found = Self::default();
        if !unread.history && !unread.cleared {
            return found;
        }
        if give_up {
            match seal.set_aside_unreadable() {
                Ok(true) => tracing::warn!("the notifications' key can't be opened here; set aside"),
                Ok(false) => {}
                // Held by something: what it seals isn't given up on for that.
                Err(e) => {
                    tracing::warn!(error = %e, "can't read the notifications' key yet");
                    return found;
                }
            }
        }
        match keeps_history {
            Some(true) if unread.history => {
                let join = |sealed: Vec<HistoryEntry>, mut plain: Vec<HistoryEntry>| {
                    hide_codes(&mut plain);
                    join_history(sealed, plain)
                };
                if let Some(mut history) = HISTORY.read(dir, seal, wait, give_up, join) {
                    // An earlier version may have kept one-time codes in it.
                    hide_codes(&mut history);
                    found.history = history;
                    unread.history = false;
                }
            }
            Some(false) => unread.history = false,
            _ => {}
        }
        if unread.cleared {
            let join = |mut sealed: Vec<Cleared>, plain: Vec<Cleared>| {
                sealed.extend(plain);
                sealed
            };
            if let Some(cleared) = CLEARED.read(dir, seal, wait, give_up, join) {
                found.cleared = cleared;
                unread.cleared = false;
            }
        }
        found
    }

    fn add_to(self, state: &mut AppState) -> Changes {
        if !self.history.is_empty() && state.history_enabled {
            state.history = join_history(std::mem::take(&mut state.history), self.history);
            state.note_senders_from_history();
            state.prune_history(unix_ms(SystemTime::now()));
        }
        for c in self.cleared {
            // Devices unpaired since are dropped when they're removed; a bad ID is skipped.
            if let Ok(device) = c.device.parse() {
                let kept = ClearedPost { when: c.when, download: c.download, echo: false };
                let post = state.cleared.entry((device, c.key)).or_insert(kept);
                if post.when < kept.when {
                    *post = kept;
                }
            }
        }
        Changes::HISTORY | Changes::NOTIFICATIONS
    }
}

fn hide_codes(history: &mut [HistoryEntry]) {
    for entry in history {
        crate::state::hide_codes(&mut entry.notification);
    }
}

/// Both histories as one, newest first, with each notification once, as when it
/// went away last.
fn join_history(newer: Vec<HistoryEntry>, older: Vec<HistoryEntry>) -> Vec<HistoryEntry> {
    let mut all = newer;
    all.extend(older);
    all.sort_by_key(|h| std::cmp::Reverse(h.removed_at));
    let mut seen = HashSet::new();
    all.retain(|h| seen.insert((h.device, h.notification.key.clone())));
    all
}

fn add_rules(dir: &Path, state: &mut AppState, rules: Rules) {
    state.history_enabled = rules.history;
    for (app, entry) in rules.apps {
        let newer = crate::settings::within_limits(entry.newer);
        if !newer.is_empty() {
            state.newer_app_fields.insert(app.clone(), newer);
        }
        match entry.phones {
            // A bad ID is skipped.
            Some(phones) => state
                .app_senders
                .entry(app.clone())
                .or_default()
                .extend(phones.iter().filter_map(|id| id.parse::<DeviceId>().ok())),
            None => {
                if let Some(at) = icon_saved(dir, &app) {
                    state.old_app_icons.insert(app.clone(), at);
                }
            }
        }
        if !entry.name.is_empty() {
            state.app_names.entry(app.clone()).or_insert(entry.name);
        }
        if entry.expanded {
            state.expanded_apps.insert(app.clone());
        }
        if entry.own_popups {
            state.own_popup_apps.insert(app.clone());
        }
        if state.app_rules.contains_key(&app) {
            continue;
        }
        let rule = AppRule::deserialize(&entry.rule).unwrap_or_else(|_| {
            // Keep notifications in the feed without raising an alert.
            state.newer_app_rules.insert(app.clone(), entry.rule);
            AppRule::Quiet
        });
        if rule != AppRule::Show {
            state.app_rules.insert(app, rule);
        }
    }
    // Their icons as an earlier run kept them (#1072). A phone sends an app's
    // icon only with its notifications, so the per-app list would otherwise
    // show letters until each app posts again.
    for app in state.app_names.keys() {
        if !state.app_icons.contains_key(app)
            && let Some(path) = crate::icons::existing(dir, app)
        {
            state.app_icons.insert(app.clone(), path);
        }
    }
}

/// When `app`'s icon was saved, in Unix seconds. The same icon sent again isn't written
/// again, so that's when it first came, or last looked different.
fn icon_saved(dir: &Path, app: &str) -> Option<i64> {
    let saved = fs::metadata(crate::icons::existing(dir, app)?).ok()?.modified().ok()?;
    Some(unix_ms(saved) / 1000)
}

/// Immediately removes the notification history and the list of cleared
/// notifications from the disk, with every copy of them, and the cached
/// notification pictures.
pub fn clear_disk() {
    clear_disk_in(&core_host::host().data_dir, SEAL.get());
    crate::notifications::clear_cached_images();
}

fn clear_disk_in(data_dir: &Path, seal: Option<&DataKey>) {
    let erase = |list: &SealedList| {
        if let Err(e) = list.erase(data_dir) {
            tracing::warn!(error = %e, file = list.sealed, "can't remove all of this");
        }
    };
    let _guard = unread();
    erase(&HISTORY);
    {
        let mut saved = SAVED_CLEARED.lock().unwrap_or_else(|e| e.into_inner());
        erase(&CLEARED);
        if saved.is_some() {
            *saved = Some(Vec::new());
        }
    }
    remove_aside(data_dir, KEY_FILE);
    // Nothing is sealed with it any more, so an unreadable one can go.
    if let Some(seal) = seal {
        seal.replace_unreadable();
    }
}

/// Removes what was set aside from `name`.
pub(crate) fn remove_aside(dir: &Path, name: &str) {
    let _ = remove(&beside(&dir.join(name), ".bad"));
}

fn remove_old_copies(dir: &Path) {
    remove_old(dir, &[&HISTORY, &CLEARED], KEY_FILE);
}

/// Lets go of what was set aside from `lists`, sealed with the key in `key_file`, so long
/// ago that nothing in it would still be shown.
pub(crate) fn remove_old(dir: &Path, lists: &[&SealedList], key_file: &str) {
    let aside = |name: &str| beside(&dir.join(name), ".bad");
    let old = |path: &Path| {
        fs::metadata(path)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > KEEP_ASIDE))
    };
    for copy in lists.iter().flat_map(|list| [list.sealed, list.plain]).map(aside) {
        if old(&copy) {
            let _ = remove(&copy);
        }
    }
    // The key stays as long as something it may open.
    if !lists.iter().any(|list| aside(list.sealed).exists()) {
        let _ = remove(&aside(key_file));
    }
}

fn flush_rules_and_history(
    dir: &Path,
    seal: Option<&DataKey>,
    read_state: impl FnOnce() -> (Rules, Vec<HistoryEntry>),
) {
    let mut unread = unread();
    if unread.rules {
        return;
    }
    let (rules, history) = read_state();
    if let Err(e) = state_file::write_json(&dir.join(RULES_FILE), &rules) {
        tracing::warn!(error = %e, "can't save notification rules");
    }
    let saved = if !rules.history {
        // Turned off: nothing of it stays, whether it could be read or not.
        unread.history = false;
        HISTORY.erase(dir)
    } else if let Some(seal) = seal.filter(|_| !unread.history) {
        HISTORY.save(dir, seal, &history)
    } else {
        Ok(())
    };
    if let Err(e) = saved {
        tracing::warn!(error = %e, "can't save notification history");
    }
}

fn flush_cleared(dir: &Path, seal: &DataKey, read_state: impl FnOnce() -> Vec<Cleared>) {
    let mut saved = SAVED_CLEARED.lock().unwrap_or_else(|e| e.into_inner());
    let cleared = read_state();
    if saved.as_ref() == Some(&cleared) {
        return;
    }
    match CLEARED.save(dir, seal, &cleared) {
        Ok(()) => *saved = Some(cleared),
        Err(e) => tracing::warn!(error = %e, "can't save the cleared notifications"),
    }
}

fn snapshot(state: &AppState) -> (Rules, Vec<HistoryEntry>) {
    let mut keys: std::collections::BTreeSet<&String> = state.app_names.keys().collect();
    keys.extend(state.app_rules.keys());
    keys.extend(state.expanded_apps.iter());
    keys.extend(state.own_popup_apps.iter());
    keys.extend(state.newer_app_fields.keys());
    let apps = keys
        .into_iter()
        .map(|app| {
            (
                app.clone(),
                AppEntry {
                    name: state.app_names.get(app).cloned().unwrap_or_default(),
                    rule: state
                        .newer_app_rules
                        .get(app)
                        .cloned()
                        .unwrap_or_else(|| serde_json::json!(state.app_rule(app))),
                    expanded: state.is_app_expanded(app),
                    own_popups: state.own_popup_apps.contains(app),
                    phones: state
                        .app_senders
                        .get(app)
                        .map(|senders| senders.iter().map(ToString::to_string).collect()),
                    newer: state.newer_app_fields.get(app).cloned().unwrap_or_default(),
                },
            )
        })
        .collect();
    (Rules { history: state.history_enabled, apps }, state.history.clone())
}

/// Saves what still waits for its delay. For quitting.
pub fn flush(dir: &Path) {
    if RULES_PENDING.swap(false, Ordering::AcqRel) {
        save_rules_and_history(dir);
    }
    if CLEARED_PENDING.swap(false, Ordering::AcqRel) {
        save_cleared(dir);
    }
}

fn save_rules_and_history(dir: &Path) {
    read_rest(dir, false);
    flush_rules_and_history(dir, SEAL.get(), || core_host::host().hub.read(snapshot));
}

fn save_cleared(dir: &Path) {
    read_rest(dir, false);
    if let Some(seal) = SEAL.get().filter(|_| !unread().cleared) {
        flush_cleared(dir, seal, || core_host::host().hub.read(cleared_snapshot));
    }
}

/// Saves after changes from now on, and lets history older than the user keeps it go
/// while the app runs.
pub fn start(dir: PathBuf) {
    save_cleared_on_change(dir.clone());
    let copies = dir.clone();
    crate::messages::prune_files();
    let pruner = std::thread::Builder::new().name("prune-history".into()).spawn(move || {
        loop {
            remove_old_copies(&copies);
            crate::conversation_marks::remove_old_copies(&copies);
            std::thread::sleep(Duration::from_secs(600));
            core_host::host().hub.update(|s| s.prune_history(unix_ms(SystemTime::now())));
            // Their pictures too: an always-on PC otherwise keeps them until a restart.
            crate::notifications::prune_images();
        }
    });
    if let Err(e) = pruner {
        tracing::warn!(error = %e, "history won't be trimmed while running");
    }
    core_host::host().hub.subscribe(Changes::APPS | Changes::HISTORY, move || {
        if !RULES_PENDING.swap(true, Ordering::AcqRel) {
            let dir = dir.clone();
            let spawned = std::thread::Builder::new().name("save-notifications".into()).spawn(move || {
                std::thread::sleep(SAVE_DELAY);
                // Unless quitting did it already.
                if RULES_PENDING.swap(false, Ordering::AcqRel) {
                    save_rules_and_history(&dir);
                }
            });
            if spawned.is_err() {
                RULES_PENDING.store(false, Ordering::Release);
            }
        }
        true
    });
}

/// Saves the notifications cleared here after they change: they come with
/// notification changes, which are frequent, so only a different set is written.
fn save_cleared_on_change(dir: PathBuf) {
    core_host::host().hub.subscribe(Changes::NOTIFICATIONS, move || {
        if !CLEARED_PENDING.swap(true, Ordering::AcqRel) {
            let dir = dir.clone();
            let spawned = std::thread::Builder::new().name("save-cleared".into()).spawn(move || {
                std::thread::sleep(SAVE_DELAY);
                if CLEARED_PENDING.swap(false, Ordering::AcqRel) {
                    save_cleared(&dir);
                }
            });
            if spawned.is_err() {
                CLEARED_PENDING.store(false, Ordering::Release);
            }
        }
        true
    });
}

fn remove(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use nectarlink_core::Notification;

    use super::*;

    /// Stands in for the platform's key store, as one account sees it: it can be
    /// locked, and opens nothing another account sealed.
    #[derive(Default)]
    struct Store {
        account: u8,
        locked: AtomicBool,
    }

    impl KeyProtector for Store {
        fn id(&self) -> u8 {
            9
        }
        fn protect(&self, plaintext: &[u8]) -> std::io::Result<Vec<u8>> {
            if self.locked.load(Ordering::SeqCst) {
                return Err(std::io::Error::other("locked"));
            }
            Ok(std::iter::once(self.account).chain(plaintext.iter().map(|b| b ^ 0x5a)).collect())
        }
        fn unprotect(&self, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
            match sealed.split_first() {
                Some((account, sealed))
                    if *account == self.account && !self.locked.load(Ordering::SeqCst) =>
                {
                    Ok(sealed.iter().map(|b| b ^ 0x5a).collect())
                }
                _ => Err(std::io::Error::other("can't open it")),
            }
        }
    }

    /// The lists' key as a new start has it, for an `account`.
    fn seal(dir: &Path, account: u8) -> DataKey {
        DataKey::new(dir, KEY_FILE, Arc::new(Store { account, ..Store::default() }))
    }

    const NOTHING_READ: Unread = Unread { rules: true, history: true, cleared: true };

    /// Reads what's still `unread` into `state`, as the app does with its hub.
    fn read_into(dir: &Path, seal: &DataKey, unread: &mut Unread, state: &mut AppState, give_up: bool) {
        load_rules(dir, unread, state, false);
        let keeps = (!unread.rules).then_some(state.history_enabled);
        Found::read(dir, seal, unread, keeps, false, give_up).add_to(state);
    }

    /// The state after a start, and what couldn't be read.
    fn started(dir: &Path, seal: &DataKey, give_up: bool) -> (AppState, Unread) {
        let (mut state, mut unread) = (AppState::default(), NOTHING_READ);
        read_into(dir, seal, &mut unread, &mut state, give_up);
        (state, unread)
    }

    /// A notification that went away `ago` milliseconds before now.
    fn gone(key: &str, ago: i64) -> HistoryEntry {
        HistoryEntry {
            device: DeviceId([1; 32]),
            notification: note(key, "com.chat"),
            removed_at: unix_ms(SystemTime::now()) - ago,
        }
    }

    fn keys(history: &[HistoryEntry]) -> Vec<&str> {
        history.iter().map(|h| h.notification.key.as_str()).collect()
    }

    /// Everything in the folder as one, to look for what mustn't be there.
    fn on_disk(dir: &Path) -> Vec<u8> {
        fs::read_dir(dir).unwrap().flatten().flat_map(|e| fs::read(e.path()).unwrap_or_default()).collect()
    }

    fn has(bytes: &[u8], text: &str) -> bool {
        bytes.windows(text.len()).any(|w| w == text.as_bytes())
    }

    #[test]
    fn a_plain_history_is_sealed_once_and_then_removed() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join(HISTORY.plain);
        state_file::write_json(&plain, &[gone("a-new", 10), gone("a-old", 20)]).unwrap();
        fs::write(beside(&plain, ".tmp"), b"a-half").unwrap();
        let old = [Cleared {
            device: DeviceId([1; 32]).to_string(),
            key: "sms|555".into(),
            when: 7,
            download: false,
        }];
        state_file::write_json(&dir.path().join(CLEARED.plain), &old).unwrap();

        let (state, unread) = started(dir.path(), &seal(dir.path(), 1), false);
        assert_eq!(unread, Unread::default());
        assert_eq!(keys(&state.history), ["a-new", "a-old"]);
        assert_eq!(state.cleared.len(), 1);
        assert!(!plain.exists() && !beside(&plain, ".tmp").exists());
        assert!(!dir.path().join(CLEARED.plain).exists());
        let disk = on_disk(dir.path());
        assert!(!has(&disk, "a-new") && !has(&disk, "com.chat") && !has(&disk, "sms|555"));

        // And the next start reads the sealed ones.
        let (state, _) = started(dir.path(), &seal(dir.path(), 1), false);
        assert_eq!(keys(&state.history), ["a-new", "a-old"]);
        assert_eq!(state.cleared.len(), 1);
    }

    /// The power goes after each step of taking over a plain file: the next start
    /// has the whole history, once, and finishes.
    #[test]
    fn taking_over_a_plain_history_can_stop_anywhere() {
        let kept = [gone("new", 10), gone("old", 20)];
        // What's there when it stops: the key, the sealed list half written, the sealed list.
        for steps in 0..=3 {
            let dir = tempfile::tempdir().unwrap();
            let sealed = dir.path().join(HISTORY.sealed);
            if steps >= 1 {
                let bytes = seal(dir.path(), 1).protect(&serde_json::to_vec(&kept).unwrap()).unwrap();
                match steps {
                    2 => fs::write(beside(&sealed, ".tmp"), &bytes[..bytes.len() / 2]).unwrap(),
                    3 => fs::write(&sealed, &bytes).unwrap(),
                    _ => {}
                }
            }
            state_file::write_json(&dir.path().join(HISTORY.plain), &kept).unwrap();

            let (state, unread) = started(dir.path(), &seal(dir.path(), 1), false);
            assert_eq!(unread, Unread::default(), "after {steps}");
            assert_eq!(keys(&state.history), ["new", "old"], "after {steps}");
            assert!(!dir.path().join(HISTORY.plain).exists(), "after {steps}");
            let (state, _) = started(dir.path(), &seal(dir.path(), 1), false);
            assert_eq!(keys(&state.history), ["new", "old"], "after {steps}");
        }
    }

    #[test]
    fn a_plain_history_stays_while_it_cant_be_sealed() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join(HISTORY.plain);
        state_file::write_json(&plain, &[gone("a", 10)]).unwrap();
        let locked = Store { locked: AtomicBool::new(true), ..Store::default() };
        let seal = DataKey::new(dir.path(), KEY_FILE, Arc::new(locked));
        let (state, _) = started(dir.path(), &seal, false);
        assert_eq!(keys(&state.history), ["a"], "still shown");
        assert!(plain.exists());
        assert!(!dir.path().join(HISTORY.sealed).exists());
    }

    /// Back to 0.1.7, which starts a plain history of its own, and here again.
    #[test]
    fn what_an_earlier_version_kept_meanwhile_is_added() {
        let dir = tempfile::tempdir().unwrap();
        let key = seal(dir.path(), 1);
        HISTORY.save(dir.path(), &key, &[gone("both", 40), gone("before", 50)]).unwrap();
        state_file::write_json(&dir.path().join(HISTORY.plain), &[gone("since", 10), gone("both", 20)])
            .unwrap();
        let (state, _) = started(dir.path(), &key, false);
        assert_eq!(keys(&state.history), ["since", "both", "before"]);
        assert!(!dir.path().join(HISTORY.plain).exists());
    }

    #[test]
    fn a_history_that_wont_open_is_left_then_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        HISTORY.save(dir.path(), &seal(dir.path(), 1), &[gone("theirs", 10)]).unwrap();
        let (sealed, key) = (dir.path().join(HISTORY.sealed), dir.path().join(KEY_FILE));
        let before = (fs::read(&sealed).unwrap(), fs::read(&key).unwrap());

        // Another account, or a key store that's locked: nothing changes, and nothing is saved over.
        let (state, unread) = started(dir.path(), &seal(dir.path(), 2), false);
        assert!(state.history.is_empty());
        assert!(unread.history && !unread.rules);
        assert_eq!((fs::read(&sealed).unwrap(), fs::read(&key).unwrap()), before);

        // The key store works, so it's not only locked: both are kept under other names.
        let ours = seal(dir.path(), 2);
        let (state, unread) = started(dir.path(), &ours, true);
        assert!(state.history.is_empty());
        assert_eq!(unread, Unread::default());
        assert_eq!(fs::read(beside(&sealed, ".bad")).unwrap(), before.0);
        assert_eq!(fs::read(beside(&key, ".bad")).unwrap(), before.1);
        HISTORY.save(dir.path(), &ours, &[gone("ours", 10)]).unwrap();
        let (state, _) = started(dir.path(), &seal(dir.path(), 2), false);
        assert_eq!(keys(&state.history), ["ours"]);
        // They're new, so they stay for now.
        remove_old_copies(dir.path());
        assert!(beside(&sealed, ".bad").exists() && beside(&key, ".bad").exists());
    }

    #[test]
    fn a_key_that_went_missing_costs_only_what_it_sealed() {
        let dir = tempfile::tempdir().unwrap();
        HISTORY.save(dir.path(), &seal(dir.path(), 1), &[gone("lost", 10)]).unwrap();
        fs::remove_file(dir.path().join(KEY_FILE)).unwrap();
        let (_, unread) = started(dir.path(), &seal(dir.path(), 1), false);
        assert!(unread.history, "not written over");
        let (_, unread) = started(dir.path(), &seal(dir.path(), 1), true);
        assert_eq!(unread, Unread::default());
        assert!(beside(&dir.path().join(HISTORY.sealed), ".bad").exists());
    }

    #[test]
    fn a_locked_key_store_is_tried_again_and_what_came_meanwhile_stays() {
        let dir = tempfile::tempdir().unwrap();
        HISTORY.save(dir.path(), &seal(dir.path(), 0), &[gone("before", 100)]).unwrap();
        let store = Arc::new(Store { locked: AtomicBool::new(true), ..Store::default() });
        let key = DataKey::new(dir.path(), KEY_FILE, store.clone());
        let (mut state, mut unread) = started(dir.path(), &key, false);
        assert!(unread.history);
        state.history.push(gone("meanwhile", 10));
        store.locked.store(false, Ordering::SeqCst);
        read_into(dir.path(), &key, &mut unread, &mut state, false);
        assert_eq!(unread, Unread::default());
        assert_eq!(keys(&state.history), ["meanwhile", "before"]);
    }

    /// What was kept is gone from the disk without being opened, a key store that's locked
    /// or not, and what was cleared here stays cleared.
    #[test]
    fn starting_empty_deletes_the_history_unread_and_only_once() {
        for locked in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let before = seal(dir.path(), 0);
            HISTORY.save(dir.path(), &before, &[gone("before", 100)]).unwrap();
            let cleared =
                Cleared { device: DeviceId([1; 32]).to_string(), key: "k".into(), when: 7, download: false };
            CLEARED.save(dir.path(), &before, &[cleared]).unwrap();
            // What 0.1.7 kept, and what was set aside.
            state_file::write_json(&dir.path().join(HISTORY.plain), &[gone("older", 200)]).unwrap();
            let aside = beside(&dir.path().join(HISTORY.sealed), ".bad");
            fs::write(&aside, b"x").unwrap();

            let left = AtomicBool::new(true);
            assert!(may_read_history(dir.path(), &NOTHING_READ, &left));
            assert!(!left.load(Ordering::SeqCst));
            assert!(!dir.path().join(HISTORY.sealed).exists() && !aside.exists());
            assert!(!dir.path().join(HISTORY.plain).exists());

            let store = Arc::new(Store { locked: AtomicBool::new(locked), ..Store::default() });
            let key = DataKey::new(dir.path(), KEY_FILE, store.clone());
            let (mut state, mut unread) = started(dir.path(), &key, false);
            assert!(state.history.is_empty());
            state.history.push(gone("today", 10));
            store.locked.store(false, Ordering::SeqCst);
            read_into(dir.path(), &key, &mut unread, &mut state, false);
            assert_eq!(unread, Unread::default());
            assert_eq!(keys(&state.history), ["today"], "nothing comes once it opens");
            assert_eq!(state.cleared.len(), 1);

            // This run's history is kept: only a start takes it.
            HISTORY.save(dir.path(), &key, &state.history).unwrap();
            assert!(may_read_history(dir.path(), &NOTHING_READ, &left));
            assert_eq!(keys(&started(dir.path(), &key, false).0.history), ["today"]);
        }
    }

    #[test]
    fn a_history_that_cant_be_deleted_isnt_read_and_goes_later() {
        let dir = tempfile::tempdir().unwrap();
        let left = AtomicBool::new(true);
        // Removing a folder as a file fails, as one that's held does.
        let sealed = dir.path().join(HISTORY.sealed);
        fs::create_dir(&sealed).unwrap();
        assert!(!may_read_history(dir.path(), &NOTHING_READ, &left));
        assert!(left.load(Ordering::SeqCst), "the app says so");

        // Once this run's own history is what's on the disk, it's never touched.
        let own = Unread { history: false, ..NOTHING_READ };
        assert!(may_read_history(dir.path(), &own, &left));
        assert!(sealed.exists());

        fs::remove_dir(&sealed).unwrap();
        fs::write(&sealed, b"the last run's").unwrap();
        assert!(may_read_history(dir.path(), &NOTHING_READ, &left));
        assert!(!sealed.exists() && !left.load(Ordering::SeqCst));
    }

    fn note(key: &str, app: &str) -> Notification {
        Notification {
            key: key.into(),
            app: app.into(),
            app_name: app.to_uppercase(),
            title: Some("Hi".into()),
            text: None,
            sub: None,
            when: 1,
            actions: Vec::new(),
            silent: false,
            ongoing: false,
            sounded: false,
            lock_screen: Default::default(),
            icon: None,
            image: None,
            live: None,
            conversation: None,
        }
    }

    #[test]
    fn rules_and_history_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = AppState { history_enabled: true, ..AppState::default() };
        state.app_names.insert("com.chat".into(), "Chat".into());
        state.set_app_rule("com.chat", AppRule::Quiet);
        state.set_app_rule("com.game", AppRule::Hidden);
        state.set_app_rule("com.both", AppRule::NotWhenOpen);
        state.set_app_expanded("com.chat", true);
        state.set_own_popups("com.bank", true);
        let now = unix_ms(SystemTime::now());
        state.history.push(HistoryEntry {
            device: DeviceId([1; 32]),
            notification: note("a", "com.chat"),
            removed_at: now,
        });
        state.history.push(HistoryEntry {
            device: DeviceId([1; 32]),
            notification: note("old", "com.chat"),
            removed_at: now - crate::state::history_ms() - 1,
        });
        let (rules, history) = snapshot(&state);
        state_file::write_json(&dir.path().join(RULES_FILE), &rules).unwrap();
        HISTORY.save(dir.path(), &seal(dir.path(), 1), &history).unwrap();
        assert!(!has(&on_disk(dir.path()), "\"Hi\""), "sealed");

        let (loaded, _) = started(dir.path(), &seal(dir.path(), 1), false);
        assert!(loaded.history_enabled);
        assert_eq!(loaded.app_rule("com.chat"), AppRule::Quiet);
        assert_eq!(loaded.app_rule("com.game"), AppRule::Hidden);
        assert_eq!(loaded.app_rule("com.both"), AppRule::NotWhenOpen);
        assert_eq!(rules.apps["com.both"].rule, "notWhenOpen", "the name in the file");
        assert_eq!(loaded.app_rule("com.other"), AppRule::Show);
        assert!(loaded.is_app_expanded("com.chat"));
        assert_eq!(loaded.own_popup_apps.iter().collect::<Vec<_>>(), ["com.bank"]);
        assert!(!loaded.is_app_expanded("com.other"));
        assert_eq!(loaded.app_names.get("com.chat").map(String::as_str), Some("Chat"));
        assert_eq!(loaded.history.len(), 1, "a day old is gone");
        assert_eq!(loaded.history[0].notification.key, "a");
    }

    #[test]
    fn rules_that_cant_be_read_are_read_later_under_what_changed_since() {
        let dir = tempfile::tempdir().unwrap();
        let mut kept = AppState { history_enabled: false, ..AppState::default() };
        kept.app_names.insert("com.game".into(), "Game".into());
        kept.set_app_rule("com.game", AppRule::Hidden);
        kept.set_app_rule("com.chat", AppRule::Quiet);
        kept.cleared
            .insert((DeviceId([1; 32]), "k".into()), ClearedPost { when: 5, download: false, echo: false });

        // Reading a folder fails, as reading a file someone holds does.
        let rules_file = dir.path().join(RULES_FILE);
        fs::create_dir(&rules_file).unwrap();
        let key = seal(dir.path(), 1);
        let mut unread = NOTHING_READ;
        let mut state = AppState { history_enabled: true, ..AppState::default() };
        read_into(dir.path(), &key, &mut unread, &mut state, false);
        assert_eq!(unread, Unread { rules: true, history: true, cleared: false });

        // The user changes a rule, and then the file can be read.
        state.set_app_rule("com.chat", AppRule::Hidden);
        fs::remove_dir(&rules_file).unwrap();
        state_file::write_json(&rules_file, &snapshot(&kept).0).unwrap();
        read_into(dir.path(), &key, &mut unread, &mut state, false);
        assert_eq!(unread, Unread::default());
        assert_eq!(state.app_rule("com.game"), AppRule::Hidden, "still hidden");
        assert_eq!(state.app_rule("com.chat"), AppRule::Hidden, "the newer choice");
        assert!(!state.history_enabled, "history stays off");
    }

    #[test]
    fn apps_get_the_icons_an_earlier_run_kept() {
        let dir = tempfile::tempdir().unwrap();
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x08\0\0\0\x08icon";
        let kept = crate::icons::save(dir.path(), "com.chat", png).unwrap();
        crate::icons::save(dir.path(), "com.removed", png).unwrap();
        let mut state = AppState::default();
        state.app_names.insert("com.chat".into(), "Chat".into());
        state.app_names.insert("com.new".into(), "New".into());
        let (rules, _) = snapshot(&state);
        state_file::write_json(&dir.path().join(RULES_FILE), &rules).unwrap();

        let (loaded, _) = started(dir.path(), &seal(dir.path(), 1), false);
        assert_eq!(loaded.app_icons.get("com.chat"), Some(&kept));
        assert!(!loaded.app_icons.contains_key("com.new"), "no icon kept: the letter shows");
        assert!(!loaded.app_icons.contains_key("com.removed"), "only apps on the list");
    }

    #[test]
    fn which_phones_sent_an_app_is_kept_and_an_older_file_still_reads() {
        let dir = tempfile::tempdir().unwrap();
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x08\0\0\0\x08icon";
        crate::icons::save(dir.path(), "com.old", png).unwrap();
        crate::icons::save(dir.path(), "com.chat", png).unwrap();
        let phone = DeviceId([1; 32]);
        let raw = serde_json::json!({ "history": true, "apps": {
            "com.old": { "name": "Old", "rule": "show", "expanded": false },
            "com.chat": { "name": "Chat", "rule": "quiet", "phones": [phone.to_string(), "nope"] },
        }});
        state_file::write_json(&dir.path().join(RULES_FILE), &raw).unwrap();
        let key = seal(dir.path(), 1);
        let (loaded, _) = started(dir.path(), &key, false);
        assert_eq!(loaded.app_senders.keys().collect::<Vec<_>>(), ["com.chat"]);
        assert!(loaded.app_senders["com.chat"].iter().eq([&phone]), "a bad ID is skipped");
        assert_eq!(loaded.old_app_icons.keys().collect::<Vec<_>>(), ["com.old"]);

        // Saved again, the old one still says that nobody knows.
        let saved = serde_json::to_value(snapshot(&loaded).0).unwrap();
        assert!(saved["apps"]["com.old"].get("phones").is_none());
        assert_eq!(saved["apps"]["com.chat"]["phones"], serde_json::json!([phone.to_string()]));

        // The history knows about it.
        HISTORY
            .save(
                dir.path(),
                &key,
                &[HistoryEntry {
                    device: phone,
                    notification: note("a", "com.old"),
                    removed_at: unix_ms(SystemTime::now()),
                }],
            )
            .unwrap();
        let (loaded, _) = started(dir.path(), &seal(dir.path(), 1), false);
        assert!(loaded.app_senders["com.old"].contains(&phone));
    }

    #[test]
    fn a_removed_app_is_gone_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = AppState::default();
        state.app_names.insert("com.gone".into(), "Gone".into());
        state.app_names.insert("com.chat".into(), "Chat".into());
        state.set_app_rule("com.gone", AppRule::Hidden);
        state.set_app_expanded("com.gone", true);
        state.forget_app("com.gone");
        let (rules, _) = snapshot(&state);
        state_file::write_json(&dir.path().join(RULES_FILE), &rules).unwrap();

        let (loaded, _) = started(dir.path(), &seal(dir.path(), 1), false);
        assert!(!loaded.app_names.contains_key("com.gone"));
        assert_eq!(loaded.app_rule("com.gone"), AppRule::Show);
        assert!(!loaded.is_app_expanded("com.gone"));
        assert!(loaded.app_names.contains_key("com.chat"));
    }

    #[test]
    fn a_notification_cleared_here_stays_cleared_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let phone = DeviceId([2; 32]);
        let mut state = AppState::default();
        state.cleared.insert((phone, "call".into()), ClearedPost { when: 1, download: false, echo: true });
        state.cleared.insert((phone, "file".into()), ClearedPost { when: 1, download: true, echo: true });
        let mut cleared = cleared_snapshot(&state);
        // A device ID that doesn't parse is left out, not the whole file.
        cleared.push(Cleared { device: "nope".into(), key: "x".into(), when: 1, download: false });
        CLEARED.save(dir.path(), &seal(dir.path(), 1), &cleared).unwrap();
        assert!(!has(&on_disk(dir.path()), "file"), "sealed");

        let (loaded, _) = started(dir.path(), &seal(dir.path(), 1), false);
        assert_eq!(loaded.cleared.len(), 2);
        // The phone sends the same post again when it reconnects: still cleared.
        assert!(loaded.is_cleared(phone, &note("call", "com.dialer")));
        // A new post with the same key comes back.
        assert!(!loaded.is_cleared(phone, &Notification { when: 2, ..note("call", "com.dialer") }));
        // A download cleared while it ran stays away as it goes on, not at its end (#1723).
        let done = Notification { when: 2, ..note("file", "com.files") };
        let live = nectarlink_core::NotificationLive {
            v: 1,
            progress: Some(40),
            max: Some(100),
            indeterminate: false,
            chip: None,
            segments: Vec::new(),
            points: Vec::new(),
            chronometer: false,
            countdown: false,
        };
        assert!(loaded.is_cleared(phone, &Notification { live: Some(live), ..done.clone() }));
        assert!(!loaded.is_cleared(phone, &done));
        // A file from an earlier version has no word on downloads.
        let old: Cleared = serde_json::from_str(r#"{"device":"d","key":"k","when":1}"#).unwrap();
        assert!(!old.download);
    }

    #[test]
    fn newer_rules_are_quiet_and_survive_other_edits() {
        let dir = tempfile::tempdir().unwrap();
        let raw = serde_json::json!({"history":false,"apps":{
            "a":{"rule":"future"},"b":{"rule":"quiet","ring_tone":"bell"}}});
        state_file::write_json(&dir.path().join(RULES_FILE), &raw).unwrap();
        let (mut state, _) = started(dir.path(), &seal(dir.path(), 1), false);
        assert!(!state.history_enabled);
        assert_eq!(state.app_rule("a"), AppRule::Quiet);
        assert_eq!(state.app_rule("b"), AppRule::Quiet);
        state.set_app_rule("b", AppRule::Show);
        let saved = serde_json::to_value(snapshot(&state).0).unwrap();
        assert_eq!(saved["apps"]["a"]["rule"], "future");
        assert_eq!(saved["apps"]["b"]["ring_tone"], "bell", "what a newer version keeps for an app");
        state.forget_app("b");
        assert!(!snapshot(&state).0.apps.contains_key("b"));
    }

    #[test]
    fn missing_or_broken_files_start_fresh() {
        let dir = tempfile::tempdir().unwrap();
        let (state, _) = started(dir.path(), &seal(dir.path(), 1), false);
        assert!(state.history_enabled, "on by default");
        fs::write(dir.path().join(RULES_FILE), b"{ nope").unwrap();
        let (state, _) = started(dir.path(), &seal(dir.path(), 1), false);
        assert!(state.app_rules.is_empty());
    }

    #[test]
    fn clear_disk_serializes_with_inflight_history_and_cleared_flushes() {
        let dir = tempfile::tempdir().unwrap();
        let dir_path = dir.path().to_path_buf();
        *unread() = Unread::default();
        let key = Arc::new(seal(dir.path(), 1));
        // What an earlier version left, and what was set aside, go too.
        let copies = [HISTORY.plain, HISTORY.sealed, CLEARED.sealed]
            .map(|name| beside(&dir_path.join(name), ".bad"))
            .into_iter()
            .chain([dir_path.join(HISTORY.plain), beside(&dir_path.join(HISTORY.plain), ".tmp")]);
        let copies: Vec<PathBuf> = copies.collect();
        for copy in &copies {
            fs::write(copy, b"[]").unwrap();
        }
        let phone = DeviceId([3; 32]);
        let mut state = AppState { history_enabled: true, ..AppState::default() };
        state.history.push(HistoryEntry {
            device: phone,
            notification: note("a", "com.chat"),
            removed_at: unix_ms(SystemTime::now()),
        });
        let (rules, history) = snapshot(&state);

        // Hold UNREAD's lock inside flush_rules_and_history while clear_disk_in starts;
        // clear_disk_in must wait for the in-flight write and remove the stale history file.
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (proceed_tx, proceed_rx) = std::sync::mpsc::channel();
        let (write_dir, write_key) = (dir_path.clone(), key.clone());
        let writer = std::thread::spawn(move || {
            flush_rules_and_history(&write_dir, Some(&*write_key), || {
                entered_tx.send(()).unwrap();
                proceed_rx.recv().unwrap();
                (rules, history)
            });
        });
        entered_rx.recv().unwrap();
        let (clear_dir, clear_key) = (dir_path.clone(), key.clone());
        let clearer = std::thread::spawn(move || clear_disk_in(&clear_dir, Some(&*clear_key)));
        // Give clearer a moment to block on that lock, then release the writer.
        std::thread::sleep(Duration::from_millis(20));
        proceed_tx.send(()).unwrap();
        writer.join().unwrap();
        clearer.join().unwrap();
        assert!(
            !dir_path.join(HISTORY.sealed).exists(),
            "clear_disk_in must not be overwritten by an in-flight history flush"
        );
        assert!(copies.iter().all(|copy| !copy.exists()), "nor leave a copy");

        // Same for cleared notifications: an in-flight flush followed by clear_disk_in leaves no file.
        *SAVED_CLEARED.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let cleared = vec![Cleared { device: phone.to_string(), key: "k".into(), when: 1, download: false }];
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (proceed_tx, proceed_rx) = std::sync::mpsc::channel();
        let (write_dir, write_key) = (dir_path.clone(), key.clone());
        let writer = std::thread::spawn(move || {
            flush_cleared(&write_dir, &write_key, || {
                entered_tx.send(()).unwrap();
                proceed_rx.recv().unwrap();
                cleared
            });
        });
        entered_rx.recv().unwrap();
        let (clear_dir, clear_key) = (dir_path.clone(), key.clone());
        let clearer = std::thread::spawn(move || clear_disk_in(&clear_dir, Some(&*clear_key)));
        std::thread::sleep(Duration::from_millis(20));
        proceed_tx.send(()).unwrap();
        writer.join().unwrap();
        clearer.join().unwrap();
        assert!(
            !dir_path.join(CLEARED.sealed).exists(),
            "clear_disk_in must not be overwritten by an in-flight cleared flush"
        );
        *SAVED_CLEARED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}
