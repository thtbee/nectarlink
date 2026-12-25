// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn clipboard_excluded_apps_match_case_path_null_and_empty() {
    let excluded = vec!["KeePassXC.exe".to_owned(), r"C:\Tools\Bitwarden.exe".to_owned()];

    // Empty list never excludes.
    assert!(!is_excluded_owner(Some(r"C:\Program Files\KeePassXC\KeePassXC.exe"), &[]));

    // Null / empty owner is never excluded.
    assert!(!is_excluded_owner(None, &excluded));
    assert!(!is_excluded_owner(Some(""), &excluded));
    assert!(!is_excluded_owner(Some("   "), &excluded));

    // Case-insensitive match, full path vs bare executable name.
    assert!(is_excluded_owner(Some(r"C:\Program Files\KeePassXC\keepassxc.exe"), &excluded));
    assert!(is_excluded_owner(Some("KEEPASSXC.EXE"), &excluded));
    assert!(is_excluded_owner(Some("C:/Program Files/KeePassXC/KeePassXC.exe"), &excluded));

    // Path in list matched against a different directory with the same exe name.
    assert!(is_excluded_owner(Some(r"D:\Portable\bitwarden.EXE"), &excluded));

    // Non-matching apps and folder-name traps must not match.
    assert!(!is_excluded_owner(Some(r"C:\Windows\System32\notepad.exe"), &excluded));
    assert!(!is_excluded_owner(Some(r"C:\KeePassXC.exe\other.exe"), &excluded));
    assert!(!is_excluded_owner(Some(r"C:\Tools\my_keepassxc.exe"), &excluded));
}

#[test]
fn clipboard_excluded_apps_default_empty_sanitize_and_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let def = Settings::default();
    assert!(def.clipboard_excluded_apps.is_empty());
    assert!(
        !serde_json::to_string(&def).unwrap().contains("clipboardExcludedApps"),
        "an empty list isn't written"
    );

    // Older settings file without the field migrates safely to an empty list.
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert!(Settings::load(dir.path()).clipboard_excluded_apps.is_empty());

    // Paths, blanks, duplicates (different case) and snake_case alias sanitize cleanly.
    fs::write(
        dir.path().join(FILE_NAME),
        r#"{ "clipboard_excluded_apps": ["C:\\Program Files\\KeePassXC\\KeePassXC.exe", "keepassxc.exe", "", "  ", ".", "..", "notepad.exe"] }"#,
    )
    .unwrap();
    let loaded = Settings::load(dir.path());
    assert_eq!(loaded.clipboard_excluded_apps, ["KeePassXC.exe", "notepad.exe"]);

    // Cap is respected.
    let many: Vec<String> = (0..MAX_CLIPBOARD_EXCLUDED_APPS + 10).map(|i| format!("app{i}.exe")).collect();
    assert_eq!(normalize_clipboard_excluded_apps(many).len(), MAX_CLIPBOARD_EXCLUDED_APPS);

    // Add / remove helpers deduplicate and match case-insensitively.
    let list = with_clipboard_excluded_app(Vec::new(), r"C:\Apps\Vault.exe");
    assert_eq!(list, ["Vault.exe"]);
    let list = with_clipboard_excluded_app(list, "vault.exe");
    assert_eq!(list, ["Vault.exe"]);
    let list = without_clipboard_excluded_app(list, "VAULT.EXE");
    assert!(list.is_empty());

    // Round-trip through save/load.
    let saved = Settings {
        clipboard_excluded_apps: vec!["KeePassXC.exe".into(), "1Password.exe".into()],
        clipboard_history_excluded_apps: vec!["Signal.exe".into()],
        ..Settings::default()
    };
    saved.save(dir.path()).unwrap();
    let reloaded = Settings::load(dir.path());
    assert_eq!(reloaded.clipboard_excluded_apps, ["KeePassXC.exe", "1Password.exe"]);
    assert_eq!(reloaded.clipboard_history_excluded_apps, ["Signal.exe"]);
}

#[test]
fn clipboard_policy_decision_sensitive_always_wins_and_modes_behave() {
    let excluded = vec!["KeePassXC.exe".to_owned()];
    let history_only = vec!["Signal.exe".to_owned(), r"C:\Apps\Notes.exe".to_owned()];

    // A fully excluded app stays excluded even for its private copies, so
    // Sync copied passwords never sends them (the strictest rule wins).
    assert_eq!(
        decide_clipboard_policy(
            true,
            Some(r"C:\Program Files\KeePassXC\KeePassXC.exe"),
            &excluded,
            &history_only
        ),
        ClipboardPolicy::Excluded
    );

    // Password-manager / OS-sensitive markers win over a history-only rule
    // and over no rule at all: never a normal synced clip.
    assert_eq!(
        decide_clipboard_policy(true, Some(r"C:\Apps\Signal.exe"), &excluded, &history_only),
        ClipboardPolicy::Private
    );
    assert_eq!(
        decide_clipboard_policy(true, Some(r"C:\Windows\notepad.exe"), &excluded, &history_only),
        ClipboardPolicy::Private
    );
    assert_eq!(decide_clipboard_policy(true, None, &excluded, &history_only), ClipboardPolicy::Private);

    // Full exclusion blocks both history and sync.
    assert_eq!(
        decide_clipboard_policy(
            false,
            Some(r"C:\Program Files\KeePassXC\keepassxc.exe"),
            &excluded,
            &history_only
        ),
        ClipboardPolicy::Excluded
    );

    // History-only exclusion syncs without recording history.
    assert_eq!(
        decide_clipboard_policy(false, Some(r"C:\Apps\signal.EXE"), &excluded, &history_only),
        ClipboardPolicy::SyncWithoutHistory
    );
    assert_eq!(
        decide_clipboard_policy(false, Some(r"D:\Portable\NOTES.exe"), &excluded, &history_only),
        ClipboardPolicy::SyncWithoutHistory
    );

    // If an app appears in both lists, full exclusion wins.
    let overlap = vec!["KeePassXC.exe".to_owned()];
    assert_eq!(
        decide_clipboard_policy(false, Some("KeePassXC.exe"), &excluded, &overlap),
        ClipboardPolicy::Excluded
    );

    // Unlisted apps and unknown owners stay normal.
    assert_eq!(
        decide_clipboard_policy(false, Some(r"C:\Windows\notepad.exe"), &excluded, &history_only),
        ClipboardPolicy::Allow
    );
    assert_eq!(decide_clipboard_policy(false, None, &excluded, &history_only), ClipboardPolicy::Allow);
}

#[test]
fn clipboard_exclusion_lists_normalize_disjoint_and_switch_modes() {
    let dir = tempfile::tempdir().unwrap();
    let def = Settings::default();
    assert!(def.clipboard_history_excluded_apps.is_empty());
    assert!(
        !serde_json::to_string(&def).unwrap().contains("clipboardHistoryExcludedApps"),
        "an empty history-only list isn't written"
    );

    // Overlapping app in both lists stays only in full exclusion.
    let (ex, hist) = normalize_clipboard_exclusion_lists(
        vec!["KeePassXC.exe".into()],
        vec!["keepassxc.exe".into(), r"C:\Apps\Signal.exe".into(), "signal.exe".into()],
    );
    assert_eq!(ex, ["KeePassXC.exe"]);
    assert_eq!(hist, ["Signal.exe"]);

    // Combined cap applies across both lists.
    let many_ex: Vec<String> = (0..MAX_CLIPBOARD_EXCLUDED_APPS - 2).map(|i| format!("ex{i}.exe")).collect();
    let many_hist: Vec<String> = (0..10).map(|i| format!("hi{i}.exe")).collect();
    let (capped_ex, capped_hist) = normalize_clipboard_exclusion_lists(many_ex, many_hist);
    assert_eq!(capped_ex.len() + capped_hist.len(), MAX_CLIPBOARD_EXCLUDED_APPS);
    assert_eq!(capped_hist.len(), 2);

    // Add, toggle mode, and remove preserve casing and keep lists disjoint.
    let (ex, hist) = add_clipboard_excluded_app(
        Vec::new(),
        Vec::new(),
        r"C:\Apps\Signal.exe",
        ClipboardAppExclusion::Excluded,
    );
    assert_eq!(ex, ["Signal.exe"]);
    assert!(hist.is_empty());

    // Adding the same app again doesn't overwrite or duplicate it.
    let (ex, hist) = add_clipboard_excluded_app(ex, hist, "signal.exe", ClipboardAppExclusion::HistoryOnly);
    assert_eq!(ex, ["Signal.exe"]);
    assert!(hist.is_empty());

    // Switching mode moves the app cleanly and keeps its casing.
    let (ex, hist) =
        set_clipboard_excluded_app_mode(ex, hist, "SIGNAL.EXE", ClipboardAppExclusion::HistoryOnly);
    assert!(ex.is_empty());
    assert_eq!(hist, ["Signal.exe"]);

    // Switching mode on an unlisted app is a no-op.
    let (ex, hist) = set_clipboard_excluded_app_mode(ex, hist, "Other.exe", ClipboardAppExclusion::Excluded);
    assert!(ex.is_empty());
    assert_eq!(hist, ["Signal.exe"]);

    // Removing removes from whichever list holds it.
    let (ex, hist) = remove_clipboard_excluded_app(ex, hist, "signal.exe");
    assert!(ex.is_empty());
    assert!(hist.is_empty());

    // snake_case alias loads and sanitizes disjointly.
    fs::write(
        dir.path().join(FILE_NAME),
        r#"{ "clipboard_excluded_apps": ["Vault.exe"], "clipboard_history_excluded_apps": ["vault.exe", "C:\\Apps\\Notes.exe"] }"#,
    )
    .unwrap();
    let loaded = Settings::load(dir.path());
    assert_eq!(loaded.clipboard_excluded_apps, ["Vault.exe"]);
    assert_eq!(loaded.clipboard_history_excluded_apps, ["Notes.exe"]);

    // A list saved before History only existed keeps every app fully
    // excluded after the upgrade, and saves back unchanged.
    fs::write(dir.path().join(FILE_NAME), r#"{ "clipboardExcludedApps": ["KeePassXC.exe", "Notes.exe"] }"#)
        .unwrap();
    let upgraded = Settings::load(dir.path());
    assert_eq!(upgraded.clipboard_excluded_apps, ["KeePassXC.exe", "Notes.exe"]);
    assert!(upgraded.clipboard_history_excluded_apps.is_empty());
    assert_eq!(
        decide_clipboard_policy(
            false,
            Some(r"C:\Apps\Notes.exe"),
            &upgraded.clipboard_excluded_apps,
            &upgraded.clipboard_history_excluded_apps
        ),
        ClipboardPolicy::Excluded
    );
    upgraded.save(dir.path()).unwrap();
    let saved = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(!saved.contains("clipboardHistoryExcludedApps"));
    assert_eq!(Settings::load(dir.path()).clipboard_excluded_apps, ["KeePassXC.exe", "Notes.exe"]);
}

#[test]
fn timed_incognito_ends_after_its_minutes_and_not_before() {
    assert_eq!(incognito_until_after(1_000, 15), Some(1_000 + 15 * 60));
    assert_eq!(incognito_until_after(1_000, 60), Some(1_000 + 3_600));
    assert_eq!(incognito_until_after(1_000, 0), None, "until it's turned off");
    assert_eq!(incognito_until_after(1_000, -5), None);
    assert_eq!(
        incognito_until_after(0, i32::MAX),
        Some(u64::from(MAX_INCOGNITO_MINUTES) * 60),
        "a day at most"
    );
    assert_eq!(incognito_until_after(u64::MAX, 15), Some(u64::MAX));
    let until = incognito_until_after(1_000, 15);
    assert!(!incognito_is_due(until, 1_000 + 15 * 60 - 1));
    assert!(incognito_is_due(until, 1_000 + 15 * 60));
    assert!(incognito_is_due(until, 1_000_000), "after a restart long past it");
    assert!(!incognito_is_due(None, u64::MAX), "no end never ends");
}

#[test]
fn timed_incognito_keeps_its_end_time_not_a_countdown() {
    let _store = ScopedStore::new();
    set_incognito_until(Some(1_800_000_000));
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings { incognito_until: incognito_until(), ..Settings::default() };
    settings.save(dir.path()).unwrap();
    let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
    assert!(text.contains("\"incognitoUntil\": 1800000000"), "{text}");
    assert_eq!(Settings::load(dir.path()).incognito_until, Some(1_800_000_000));
    let zero = Settings { incognito_until: Some(0), ..Settings::default() }.sanitized();
    assert_eq!(zero.incognito_until, None);
    set_incognito_until(None);
    assert_eq!(incognito_until(), None);
}

#[test]
fn timed_incognito_ends_only_the_session_whose_end_was_checked() {
    let _store = ScopedStore::new();
    let ended = std::cell::Cell::new(0);
    let end = || {
        ended.set(ended.get() + 1);
        set_incognito_until(None);
        true
    };
    // The end read at 100 is due at 200, but incognito was started again
    // for a later end before it ended: that one stays.
    set_incognito_until(Some(10_000));
    assert!(!end_incognito_at(Some(100), 200, end));
    assert_eq!((ended.get(), incognito_until()), (0, Some(10_000)));
    // Or turned on with no end.
    set_incognito_until(None);
    assert!(!end_incognito_at(Some(100), 200, end));
    assert_eq!(ended.get(), 0);
    // Not due yet.
    set_incognito_until(Some(100));
    assert!(!end_incognito_at(Some(100), 99, end));
    assert_eq!((ended.get(), incognito_until()), (0, Some(100)));
    // The end that was checked, and due.
    assert!(end_incognito_at(Some(100), 200, end));
    assert_eq!((ended.get(), incognito_until()), (1, None));
    // Turning it off didn't work: it stays, end and all.
    set_incognito_until(Some(100));
    assert!(!end_incognito_at(Some(100), 200, || false));
    assert_eq!(incognito_until(), Some(100));
}

#[test]
fn incognito_started_while_one_ends_waits_and_stays_on() {
    use std::sync::mpsc;
    use std::time::Duration;
    let _store = ScopedStore::new();
    set_incognito_until(Some(100));
    let (ending_tx, ending) = mpsc::channel();
    let (go, go_rx) = mpsc::channel::<()>();
    let (started_tx, started) = mpsc::channel();

    // The timer ends the session that ended at 100, and is held between
    // its check and turning incognito off.
    let store = current_store();
    let timer = std::thread::spawn(move || {
        let _store = ScopedStore::using(store);
        end_incognito_at(Some(100), 200, || {
            ending_tx.send(()).unwrap();
            go_rx.recv().unwrap();
            set_incognito_until(None);
            true
        })
    });
    ending.recv().unwrap();

    // Meanwhile the Shelf starts a new session, which waits for that end.
    let store = current_store();
    let shelf = std::thread::spawn(move || {
        let _store = ScopedStore::using(store);
        change_incognito(|| set_incognito_until(Some(10_000)));
        started_tx.send(()).unwrap();
    });
    assert!(
        started.recv_timeout(Duration::from_millis(200)).is_err(),
        "a new session doesn't start in the middle of an end"
    );
    go.send(()).unwrap();
    assert!(timer.join().unwrap(), "the old session ended");
    shelf.join().unwrap();
    started.recv().unwrap();
    assert_eq!(incognito_until(), Some(10_000), "the new session is still on");
}
