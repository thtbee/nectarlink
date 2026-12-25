// SPDX-License-Identifier: GPL-3.0-or-later
//! What the app keeps about notifications between runs: the user's rules
//! for apps (and those apps' names), whether history is kept, the history
//! itself, and the notifications cleared here, so they don't come back when
//! the app starts again and the phone sends them. JSON files in the data
//! folder, written in the background shortly after a change.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};

use nectarlink_core::state_file::{self, Kept};
use serde::{Deserialize, Serialize};

use crate::{
    core_host,
    state::{AppRule, AppState, Changes, ClearedPost, HistoryEntry, unix_ms},
};

const RULES_FILE: &str = "notification-rules.json";
const HISTORY_FILE: &str = "notification-history.json";
const CLEARED_FILE: &str = "notification-cleared.json";
/// Changes come in bursts (a phone reconnecting resends everything).
const SAVE_DELAY: Duration = Duration::from_secs(2);

/// Serializes snapshot-through-write/remove for `notification-rules.json` and
/// `notification-history.json`, including `clear_disk`, so a slow save can
/// never overlap or overwrite a newer clear. Holds which of the files couldn't
/// be read yet: those aren't written over.
static RULES_HISTORY_LOCK: Mutex<Unread> =
    Mutex::new(Unread { rules: false, history: false, cleared: false });
/// Serializes snapshot-through-write/remove for `notification-cleared.json`
/// and tracks the last persisted set.
static SAVED_CLEARED: Mutex<Option<Vec<Cleared>>> = Mutex::new(None);
/// A save is waiting for its [`SAVE_DELAY`] to pass.
static RULES_PENDING: AtomicBool = AtomicBool::new(false);
static CLEARED_PENDING: AtomicBool = AtomicBool::new(false);

/// Files that are there but couldn't be read (security software holding them,
/// say). Until they can be, what's in them isn't known.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Unread {
    rules: bool,
    history: bool,
    cleared: bool,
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
}

impl Default for AppEntry {
    fn default() -> Self {
        AppEntry { name: String::new(), rule: serde_json::json!(AppRule::Show), expanded: false }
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

/// What `path` holds, or the default; `unread` is set when that isn't known.
fn read<T: for<'de> Deserialize<'de> + Default>(path: &Path, unread: &mut bool, wait: bool) -> T {
    let kept = if wait { state_file::read(path) } else { state_file::read_once(path) };
    *unread = matches!(kept, Kept::Unreadable(_));
    kept.or_default()
}

/// Loads what was kept into the state.
pub fn load(dir: &Path, state: &mut AppState) {
    let mut unread = Unread { rules: true, history: true, cleared: true };
    load_unread(dir, &mut unread, state, true);
    if unread != Unread::default() {
        *RULES_HISTORY_LOCK.lock().unwrap_or_else(|e| e.into_inner()) = unread;
    }
}

/// Reads the files still `unread` into the state. What was changed since the
/// app started stays on top of them. `wait`: tries for a moment where
/// something holds a file, which only the start has time for.
fn load_unread(dir: &Path, unread: &mut Unread, state: &mut AppState, wait: bool) {
    if unread.rules {
        let rules: Rules = read(&dir.join(RULES_FILE), &mut unread.rules, wait);
        if !unread.rules {
            add_rules(dir, state, rules);
        }
    }
    // Whether history is kept at all is in the rules.
    if unread.history && !unread.rules {
        if state.history_enabled {
            let mut history: Vec<HistoryEntry> = read(&dir.join(HISTORY_FILE), &mut unread.history, wait);
            // An earlier version may have kept one-time codes in it.
            for entry in &mut history {
                crate::state::hide_codes(&mut entry.notification);
            }
            history.append(&mut state.history);
            state.history = history;
            state.prune_history(unix_ms(SystemTime::now()));
        } else {
            unread.history = false;
        }
    }
    if unread.cleared {
        let cleared: Vec<Cleared> = read(&dir.join(CLEARED_FILE), &mut unread.cleared, wait);
        for c in cleared {
            // Devices unpaired since are dropped when they're removed; a bad ID is skipped.
            if let Ok(device) = c.device.parse() {
                let kept = ClearedPost { when: c.when, download: c.download, echo: false };
                let post = state.cleared.entry((device, c.key)).or_insert(kept);
                if post.when < kept.when {
                    *post = kept;
                }
            }
        }
    }
}

fn add_rules(dir: &Path, state: &mut AppState, rules: Rules) {
    state.history_enabled = rules.history;
    for (app, entry) in rules.apps {
        if !entry.name.is_empty() {
            state.app_names.entry(app.clone()).or_insert(entry.name);
        }
        if entry.expanded {
            state.expanded_apps.insert(app.clone());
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

/// Immediately removes the on-disk notification history file (`notification-history.json`)
/// and cached notification images in `cache/images/`.
pub fn clear_disk() {
    let data_dir = &core_host::host().data_dir;
    clear_disk_in(data_dir);
    crate::notifications::clear_cached_images();
}

fn clear_disk_in(data_dir: &Path) {
    {
        let _guard = RULES_HISTORY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = remove(&data_dir.join(HISTORY_FILE));
    }
    {
        let mut saved = SAVED_CLEARED.lock().unwrap_or_else(|e| e.into_inner());
        let _ = remove(&data_dir.join(CLEARED_FILE));
        if saved.is_some() {
            *saved = Some(Vec::new());
        }
    }
}

/// Reads the files that couldn't be read at the start, if they can be now.
fn catch_up(dir: &Path) {
    let mut unread = RULES_HISTORY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if *unread == Unread::default() {
        return;
    }
    core_host::host().hub.update(|s| {
        load_unread(dir, &mut unread, s, false);
        Changes::APPS | Changes::HISTORY | Changes::NOTIFICATIONS
    });
}

fn flush_rules_and_history(dir: &Path, read_state: impl FnOnce() -> (Rules, Vec<HistoryEntry>)) {
    let unread = RULES_HISTORY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if unread.rules {
        return;
    }
    let (rules, history) = read_state();
    if let Err(e) = state_file::write_json(&dir.join(RULES_FILE), &rules) {
        tracing::warn!(error = %e, "can't save notification rules");
    }
    let history_file = dir.join(HISTORY_FILE);
    let saved = if unread.history {
        Ok(())
    } else if rules.history && !history.is_empty() {
        state_file::write_json(&history_file, &history)
    } else {
        remove(&history_file)
    };
    if let Err(e) = saved {
        tracing::warn!(error = %e, "can't save notification history");
    }
}

fn flush_cleared(dir: &Path, read_state: impl FnOnce() -> Vec<Cleared>) {
    let mut saved = SAVED_CLEARED.lock().unwrap_or_else(|e| e.into_inner());
    let cleared = read_state();
    if saved.as_ref() == Some(&cleared) {
        return;
    }
    let file = dir.join(CLEARED_FILE);
    let written = if cleared.is_empty() { remove(&file) } else { state_file::write_json(&file, &cleared) };
    match written {
        Ok(()) => *saved = Some(cleared),
        Err(e) => tracing::warn!(error = %e, "can't save the cleared notifications"),
    }
}

fn snapshot(state: &AppState) -> (Rules, Vec<HistoryEntry>) {
    let mut keys: std::collections::BTreeSet<&String> = state.app_names.keys().collect();
    keys.extend(state.app_rules.keys());
    keys.extend(state.expanded_apps.iter());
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
    catch_up(dir);
    flush_rules_and_history(dir, || core_host::host().hub.read(snapshot));
}

fn save_cleared(dir: &Path) {
    catch_up(dir);
    if !RULES_HISTORY_LOCK.lock().unwrap_or_else(|e| e.into_inner()).cleared {
        flush_cleared(dir, || core_host::host().hub.read(cleared_snapshot));
    }
}

/// Saves after changes from now on, and lets history older than the user keeps it go
/// while the app runs.
pub fn start(dir: PathBuf) {
    save_cleared_on_change(dir.clone());
    let pruner = std::thread::Builder::new().name("prune-history".into()).spawn(|| {
        loop {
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
    *SAVED_CLEARED.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(core_host::host().hub.read(cleared_snapshot));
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
    use nectarlink_core::{DeviceId, Notification};

    use super::*;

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
        state_file::write_json(&dir.path().join(HISTORY_FILE), &history).unwrap();

        let mut loaded = AppState::default();
        load(dir.path(), &mut loaded);
        assert!(loaded.history_enabled);
        assert_eq!(loaded.app_rule("com.chat"), AppRule::Quiet);
        assert_eq!(loaded.app_rule("com.game"), AppRule::Hidden);
        assert_eq!(loaded.app_rule("com.both"), AppRule::NotWhenOpen);
        assert_eq!(rules.apps["com.both"].rule, "notWhenOpen", "the name in the file");
        assert_eq!(loaded.app_rule("com.other"), AppRule::Show);
        assert!(loaded.is_app_expanded("com.chat"));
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
        let mut unread = Unread { rules: true, history: true, cleared: true };
        let mut state = AppState { history_enabled: true, ..AppState::default() };
        load_unread(dir.path(), &mut unread, &mut state, false);
        assert_eq!(unread, Unread { rules: true, history: true, cleared: false });

        // The user changes a rule, and then the file can be read.
        state.set_app_rule("com.chat", AppRule::Hidden);
        fs::remove_dir(&rules_file).unwrap();
        state_file::write_json(&rules_file, &snapshot(&kept).0).unwrap();
        load_unread(dir.path(), &mut unread, &mut state, false);
        assert_eq!(unread, Unread::default());
        assert_eq!(state.app_rule("com.game"), AppRule::Hidden, "still hidden");
        assert_eq!(state.app_rule("com.chat"), AppRule::Hidden, "the newer choice");
        assert!(!state.history_enabled, "history stays off");
    }

    #[test]
    fn apps_get_the_icons_an_earlier_run_kept() {
        let dir = tempfile::tempdir().unwrap();
        let png = b"\x89PNG\r\n\x1a\nicon";
        let kept = crate::icons::save(dir.path(), "com.chat", png).unwrap();
        crate::icons::save(dir.path(), "com.removed", png).unwrap();
        let mut state = AppState::default();
        state.app_names.insert("com.chat".into(), "Chat".into());
        state.app_names.insert("com.new".into(), "New".into());
        let (rules, _) = snapshot(&state);
        state_file::write_json(&dir.path().join(RULES_FILE), &rules).unwrap();

        let mut loaded = AppState::default();
        load(dir.path(), &mut loaded);
        assert_eq!(loaded.app_icons.get("com.chat"), Some(&kept));
        assert!(!loaded.app_icons.contains_key("com.new"), "no icon kept: the letter shows");
        assert!(!loaded.app_icons.contains_key("com.removed"), "only apps on the list");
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

        let mut loaded = AppState::default();
        load(dir.path(), &mut loaded);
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
        state_file::write_json(&dir.path().join(CLEARED_FILE), &cleared).unwrap();

        let mut loaded = AppState::default();
        load(dir.path(), &mut loaded);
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
        let raw = serde_json::json!({"history":false,"apps":{"a":{"rule":"future"},"b":{"rule":"quiet"}}});
        state_file::write_json(&dir.path().join(RULES_FILE), &raw).unwrap();
        let mut state = AppState::default();
        load(dir.path(), &mut state);
        assert!(!state.history_enabled);
        assert_eq!(state.app_rule("a"), AppRule::Quiet);
        assert_eq!(state.app_rule("b"), AppRule::Quiet);
        state.set_app_rule("b", AppRule::Show);
        assert_eq!(snapshot(&state).0.apps["a"].rule, "future");
    }

    #[test]
    fn missing_or_broken_files_start_fresh() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = AppState::default();
        load(dir.path(), &mut state);
        assert!(state.history_enabled, "on by default");
        fs::write(dir.path().join(RULES_FILE), b"{ nope").unwrap();
        let mut state = AppState::default();
        load(dir.path(), &mut state);
        assert!(state.app_rules.is_empty());
    }

    #[test]
    fn clear_disk_serializes_with_inflight_history_and_cleared_flushes() {
        let dir = tempfile::tempdir().unwrap();
        let dir_path = dir.path().to_path_buf();
        let phone = DeviceId([3; 32]);
        let mut state = AppState { history_enabled: true, ..AppState::default() };
        state.history.push(HistoryEntry {
            device: phone,
            notification: note("a", "com.chat"),
            removed_at: unix_ms(SystemTime::now()),
        });
        let (rules, history) = snapshot(&state);

        // Hold RULES_HISTORY_LOCK inside flush_rules_and_history while clear_disk_in starts;
        // clear_disk_in must wait for the in-flight write and remove the stale history file.
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (proceed_tx, proceed_rx) = std::sync::mpsc::channel();
        let write_dir = dir_path.clone();
        let writer = std::thread::spawn(move || {
            flush_rules_and_history(&write_dir, || {
                entered_tx.send(()).unwrap();
                proceed_rx.recv().unwrap();
                (rules, history)
            });
        });
        entered_rx.recv().unwrap();
        let clear_dir = dir_path.clone();
        let clearer = std::thread::spawn(move || clear_disk_in(&clear_dir));
        // Give clearer a moment to block on RULES_HISTORY_LOCK, then release the writer.
        std::thread::sleep(Duration::from_millis(20));
        proceed_tx.send(()).unwrap();
        writer.join().unwrap();
        clearer.join().unwrap();
        assert!(
            !dir_path.join(HISTORY_FILE).exists(),
            "clear_disk_in must not be overwritten by an in-flight history flush"
        );

        // Same for cleared notifications: an in-flight flush followed by clear_disk_in leaves no file.
        *SAVED_CLEARED.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let cleared = vec![Cleared { device: phone.to_string(), key: "k".into(), when: 1, download: false }];
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (proceed_tx, proceed_rx) = std::sync::mpsc::channel();
        let write_dir = dir_path.clone();
        let writer = std::thread::spawn(move || {
            flush_cleared(&write_dir, || {
                entered_tx.send(()).unwrap();
                proceed_rx.recv().unwrap();
                cleared
            });
        });
        entered_rx.recv().unwrap();
        let clear_dir = dir_path.clone();
        let clearer = std::thread::spawn(move || clear_disk_in(&clear_dir));
        std::thread::sleep(Duration::from_millis(20));
        proceed_tx.send(()).unwrap();
        writer.join().unwrap();
        clearer.join().unwrap();
        assert!(
            !dir_path.join(CLEARED_FILE).exists(),
            "clear_disk_in must not be overwritten by an in-flight cleared flush"
        );
        *SAVED_CLEARED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}
