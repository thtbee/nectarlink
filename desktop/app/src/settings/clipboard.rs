// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// The longest timed incognito (#1611): a day. The Shelf offers 15 minutes
/// and an hour.
pub const MAX_INCOGNITO_MINUTES: u32 = 24 * 60;

/// When incognito started at `now_secs` for `minutes` ends, in Unix
/// seconds; `None` for no end (0 or fewer minutes: until it's turned off).
pub fn incognito_until_after(now_secs: u64, minutes: i32) -> Option<u64> {
    let minutes = u32::try_from(minutes).ok().filter(|&m| m > 0)?.min(MAX_INCOGNITO_MINUTES);
    Some(now_secs.saturating_add(u64::from(minutes) * 60))
}

/// Whether timed incognito that ends at `until` is over at `now_secs`.
pub fn incognito_is_due(until: Option<u64>, now_secs: u64) -> bool {
    until.is_some_and(|until| now_secs >= until)
}

/// When timed incognito ends (#1611), or `None`.
pub fn incognito_until() -> Option<u64> {
    read_runtime(|s| s.incognito_until)
}

pub fn set_incognito_until(until: Option<u64>) {
    change_runtime(|s| s.incognito_until = until);
}

/// Sets and saves when timed incognito ends (`None`: it doesn't).
pub fn remember_incognito_until(until: Option<u64>) {
    set_incognito_until(until);
    save_value_in_background(&crate::core_host::host().data_dir, "incognitoUntil", |settings| {
        settings.incognito_until = until;
    });
}

/// Held while incognito starts, turns on or off, or ends when due (#1611),
/// so an end checked before a change can't land after it.
static INCOGNITO_CHANGES: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Runs `change`, which starts incognito or turns it on or off, with no
/// end of timed incognito in between.
pub fn change_incognito<T>(change: impl FnOnce() -> T) -> T {
    let _held = INCOGNITO_CHANGES.lock().unwrap_or_else(|e| e.into_inner());
    change()
}

/// Ends timed incognito whose end was `checked`, if that's still its end and
/// it's due at `now_secs`: `end` turns it off and forgets the end, and says
/// whether it did. Incognito started or changed since `checked` was read has
/// another end, or none, and is left alone. Whether it ended.
pub fn end_incognito_at(checked: Option<u64>, now_secs: u64, end: impl FnOnce() -> bool) -> bool {
    change_incognito(|| {
        let until = incognito_until();
        until == checked && incognito_is_due(until, now_secs) && end()
    })
}

/// Most apps kept out of clipboard history (#1279).
pub const MAX_CLIPBOARD_EXCLUDED_APPS: usize = 64;

/// How an app on the clipboard exclusion list is handled (#1279).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardAppExclusion {
    /// Kept out of clipboard history and never synced to other devices.
    Excluded,
    /// Kept out of clipboard history, while its latest copy still syncs.
    HistoryOnly,
}

impl ClipboardAppExclusion {
    pub fn as_str(self) -> &'static str {
        match self {
            ClipboardAppExclusion::Excluded => "excluded",
            ClipboardAppExclusion::HistoryOnly => "history_only",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "history_only" | "history-only" | "historyonly" => ClipboardAppExclusion::HistoryOnly,
            _ => ClipboardAppExclusion::Excluded,
        }
    }
}

/// Decision for a copied clipboard item (#1279).
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardPolicy {
    /// Marked sensitive / private by a password manager or OS hint. Takes
    /// precedence over a history-only rule; only full exclusion is stricter.
    Private,
    /// App is fully excluded: neither recorded in history nor synced.
    Excluded,
    /// App is history-only excluded: synced live, never recorded in history.
    SyncWithoutHistory,
    /// Normal clipboard item: synced and recorded in history as usual.
    Allow,
}

/// The executable file name from a full path or bare file name, trimmed.
pub fn executable_name(path_or_name: &str) -> Option<&str> {
    let trimmed = path_or_name.trim().trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return None;
    }
    let name = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed).trim();
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 260
        || name.chars().any(char::is_control)
    {
        return None;
    }
    Some(name)
}

/// Normalizes a single excluded-app entry (path or executable file name) to
/// its executable file name.
pub fn normalize_clipboard_excluded_app(raw: &str) -> Option<String> {
    executable_name(raw).map(str::to_owned)
}

/// Tidies the user's excluded-app list: file names only, deduplicated
/// case-insensitively in order, capped at [`MAX_CLIPBOARD_EXCLUDED_APPS`].
pub fn normalize_clipboard_excluded_apps(apps: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(apps.len().min(MAX_CLIPBOARD_EXCLUDED_APPS));
    for app in apps {
        if kept.len() >= MAX_CLIPBOARD_EXCLUDED_APPS {
            break;
        }
        let Some(name) = normalize_clipboard_excluded_app(&app) else {
            continue;
        };
        if !kept.iter().any(|existing| existing.eq_ignore_ascii_case(&name)) {
            kept.push(name);
        }
    }
    kept
}

/// Tidies the full-exclusion and history-only-exclusion lists together:
/// file names only, deduplicated case-insensitively across both lists (full
/// exclusion wins if an app appears in both), with a combined cap of
/// [`MAX_CLIPBOARD_EXCLUDED_APPS`].
pub fn normalize_clipboard_exclusion_lists(
    excluded: Vec<String>,
    history_only: Vec<String>,
) -> (Vec<String>, Vec<String>) {
    let clean_excluded = normalize_clipboard_excluded_apps(excluded);
    let remaining = MAX_CLIPBOARD_EXCLUDED_APPS.saturating_sub(clean_excluded.len());
    let mut clean_history_only: Vec<String> = Vec::with_capacity(history_only.len().min(remaining));
    for app in history_only {
        if clean_history_only.len() >= remaining {
            break;
        }
        let Some(name) = normalize_clipboard_excluded_app(&app) else {
            continue;
        };
        if clean_excluded.iter().any(|existing| existing.eq_ignore_ascii_case(&name))
            || clean_history_only.iter().any(|existing| existing.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        clean_history_only.push(name);
    }
    (clean_excluded, clean_history_only)
}

/// Whether `owner_path` (from `QueryFullProcessImageNameW`, or `None` when
/// Windows reports no clipboard owner) matches any app in `excluded`, by
/// executable file name, case-insensitively.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn is_excluded_owner(owner_path: Option<&str>, excluded: &[String]) -> bool {
    if excluded.is_empty() {
        return false;
    }
    let Some(owner_name) = owner_path.and_then(executable_name) else {
        return false;
    };
    excluded
        .iter()
        .filter_map(|entry| executable_name(entry))
        .any(|entry| entry.eq_ignore_ascii_case(owner_name))
}

/// Decides how a copied item should be handled (#1279), the strictest rule
/// winning:
///
/// 1. An app set to **Excluded**: neither saved nor sent, even with **Sync
///    copied passwords** on, as before history-only rules existed.
/// 2. Password-manager and OS-sensitive markers (`is_sensitive`): never in
///    history, and sent only as a private clip by the user's choice. A
///    history-only rule never makes them sync as a normal clip.
/// 3. An app set to **History only**: synced, never saved to history.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn decide_clipboard_policy(
    is_sensitive: bool,
    owner_path: Option<&str>,
    excluded: &[String],
    history_only: &[String],
) -> ClipboardPolicy {
    if is_excluded_owner(owner_path, excluded) {
        return ClipboardPolicy::Excluded;
    }
    if is_sensitive {
        return ClipboardPolicy::Private;
    }
    if is_excluded_owner(owner_path, history_only) {
        return ClipboardPolicy::SyncWithoutHistory;
    }
    ClipboardPolicy::Allow
}

/// Apps kept out of clipboard history and clipboard sync (#1279), by
/// executable file name.
pub fn clipboard_excluded_apps() -> Vec<String> {
    read_runtime(|s| s.clipboard_excluded_apps.clone())
}

/// Apps kept out of clipboard history while still syncing their latest copy
/// (#1279), by executable file name.
pub fn clipboard_history_excluded_apps() -> Vec<String> {
    read_runtime(|s| s.clipboard_history_excluded_apps.clone())
}

/// Both live exclusion lists (`(excluded, history_only)`), read together.
pub fn clipboard_exclusion_lists() -> (Vec<String>, Vec<String>) {
    read_runtime(|s| (s.clipboard_excluded_apps.clone(), s.clipboard_history_excluded_apps.clone()))
}

/// Replaces both live exclusion lists and bumps the generation counter when
/// either changes.
pub fn set_clipboard_exclusion_lists(excluded: Vec<String>, history_only: Vec<String>) {
    let (clean_excluded, clean_history_only) = normalize_clipboard_exclusion_lists(excluded, history_only);
    with_store(|store| {
        let mut s = store.runtime.write().unwrap_or_else(|e| e.into_inner());
        if s.clipboard_excluded_apps != clean_excluded
            || s.clipboard_history_excluded_apps != clean_history_only
        {
            s.clipboard_excluded_apps = clean_excluded;
            s.clipboard_history_excluded_apps = clean_history_only;
            // Still under the lock, so whoever sees the new count reads the new lists.
            store.clipboard_excluded_gen.fetch_add(1, std::sync::atomic::Ordering::Release);
        }
    });
}

/// Increments whenever [`set_clipboard_exclusion_lists`] changes either list,
/// so cached clipboard peeks re-check the owner.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn clipboard_excluded_generation() -> u64 {
    with_store(|store| store.clipboard_excluded_gen.load(std::sync::atomic::Ordering::Acquire))
}

/// Cheap check so clipboard reads skip Win32 owner lookups when the full
/// exclusion list is empty.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn has_clipboard_excluded_apps() -> bool {
    read_runtime(|s| !s.clipboard_excluded_apps.is_empty())
}

/// Cheap check so clipboard reads skip Win32 owner lookups when both
/// exclusion lists are empty.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn has_clipboard_exclusion_rules() -> bool {
    read_runtime(|s| !s.clipboard_excluded_apps.is_empty() || !s.clipboard_history_excluded_apps.is_empty())
}

/// Adds `app` (a file name or full path) to `apps` if valid and not already
/// present (case-insensitive), keeping the cap.
#[cfg_attr(not(test), allow(dead_code))]
pub fn with_clipboard_excluded_app(mut apps: Vec<String>, app: &str) -> Vec<String> {
    if let Some(name) = normalize_clipboard_excluded_app(app) {
        apps.push(name);
    }
    normalize_clipboard_excluded_apps(apps)
}

/// Removes `app` from `apps` (case-insensitive match on executable file name).
pub fn without_clipboard_excluded_app(mut apps: Vec<String>, app: &str) -> Vec<String> {
    let Some(target) = executable_name(app) else {
        return apps;
    };
    apps.retain(|existing| executable_name(existing).is_none_or(|name| !name.eq_ignore_ascii_case(target)));
    apps
}

/// Adds `app` to the exclusion lists with `mode` if valid and not already
/// present in either list (case-insensitive), keeping the combined cap.
pub fn add_clipboard_excluded_app(
    mut excluded: Vec<String>,
    mut history_only: Vec<String>,
    app: &str,
    mode: ClipboardAppExclusion,
) -> (Vec<String>, Vec<String>) {
    let Some(name) = normalize_clipboard_excluded_app(app) else {
        return normalize_clipboard_exclusion_lists(excluded, history_only);
    };
    let already_present = excluded.iter().chain(history_only.iter()).any(|existing| {
        executable_name(existing).is_some_and(|existing_name| existing_name.eq_ignore_ascii_case(&name))
    });
    if !already_present {
        match mode {
            ClipboardAppExclusion::Excluded => excluded.push(name),
            ClipboardAppExclusion::HistoryOnly => history_only.push(name),
        }
    }
    normalize_clipboard_exclusion_lists(excluded, history_only)
}

/// Removes `app` from both exclusion lists (case-insensitive match on
/// executable file name).
pub fn remove_clipboard_excluded_app(
    excluded: Vec<String>,
    history_only: Vec<String>,
    app: &str,
) -> (Vec<String>, Vec<String>) {
    (without_clipboard_excluded_app(excluded, app), without_clipboard_excluded_app(history_only, app))
}

/// Switches an already-listed app between full exclusion and history-only
/// exclusion, preserving its stored casing.
pub fn set_clipboard_excluded_app_mode(
    excluded: Vec<String>,
    history_only: Vec<String>,
    app: &str,
    mode: ClipboardAppExclusion,
) -> (Vec<String>, Vec<String>) {
    let Some(target) = executable_name(app) else {
        return normalize_clipboard_exclusion_lists(excluded, history_only);
    };
    let existing_name = excluded
        .iter()
        .chain(history_only.iter())
        .find(|entry| executable_name(entry).is_some_and(|name| name.eq_ignore_ascii_case(target)))
        .cloned();
    let Some(name) = existing_name else {
        return normalize_clipboard_exclusion_lists(excluded, history_only);
    };
    let (mut next_excluded, mut next_history_only) =
        remove_clipboard_excluded_app(excluded, history_only, target);
    match mode {
        ClipboardAppExclusion::Excluded => next_excluded.push(name),
        ClipboardAppExclusion::HistoryOnly => next_history_only.push(name),
    }
    normalize_clipboard_exclusion_lists(next_excluded, next_history_only)
}
