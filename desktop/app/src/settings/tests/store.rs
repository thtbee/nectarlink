// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

fn startup_reads() -> u32 {
    with_store(|store| store.startup_reads.load(std::sync::atomic::Ordering::Relaxed))
}

#[test]
fn the_settings_file_is_read_once_for_every_startup_reader() {
    let _store = ScopedStore::new();
    let dir = tempfile::tempdir().unwrap();
    Settings { amoled: true, ..Settings::default() }.save(dir.path()).unwrap();
    // Logging, the privacy cleanup, the runtime values, the core's
    // configuration and the Settings page, from threads at once.
    let store = SCOPED_STORE.with(|scoped| scoped.borrow().clone()).unwrap();
    let reads: Vec<std::sync::Arc<Settings>> = std::thread::scope(|scope| {
        let readers: Vec<_> = (0..5)
            .map(|_| {
                let store = store.clone();
                let dir = dir.path();
                scope.spawn(move || store.saved(dir))
            })
            .collect();
        readers.into_iter().map(|r| r.join().unwrap()).collect()
    });
    assert!(reads.iter().all(|r| std::sync::Arc::ptr_eq(r, &reads[0])));
    assert!(reads[0].amoled);
    assert!(std::sync::Arc::ptr_eq(&saved(dir.path()), &reads[0]));
    assert_eq!(startup_reads(), 1);

    // Every save through this module is in it, without another read.
    Settings::update(dir.path(), |s| s.comb_motion = false).unwrap();
    let after = saved(dir.path());
    assert!(after.amoled && !after.comb_motion);
    assert_eq!(*after, Settings::load(dir.path()));
    Settings { theme: Theme::Graphite, ..(*after).clone() }.save(dir.path()).unwrap();
    assert_eq!(saved(dir.path()).theme, Theme::Graphite);
    assert_eq!(startup_reads(), 1);

    // A change by hand is in the next update, which reads the file.
    fs::write(Settings::path(dir.path()), r#"{ "amoled": false, "combMotion": false }"#).unwrap();
    assert!(saved(dir.path()).amoled, "the file isn't read again by itself");
    Settings::update(dir.path(), |s| s.backdrop = false).unwrap();
    let after = saved(dir.path());
    assert!(!after.amoled && !after.backdrop && !after.comb_motion);
    assert_eq!(startup_reads(), 1);

    // An update that changes nothing still takes in what it read.
    fs::write(Settings::path(dir.path()), r#"{ "enterSends": true }"#).unwrap();
    Settings::update(dir.path(), |_| {}).unwrap();
    assert!(saved(dir.path()).enter_sends);

    // Another folder is read each time and leaves this one alone.
    let other = tempfile::tempdir().unwrap();
    Settings { sync_passwords: true, ..Settings::default() }.save(other.path()).unwrap();
    assert!(saved(other.path()).sync_passwords);
    Settings::update(other.path(), |s| s.sync_passwords = false).unwrap();
    assert!(!saved(other.path()).sync_passwords);
    assert!(!saved(dir.path()).sync_passwords);
    assert!(saved(dir.path()).enter_sends);
    assert_eq!(startup_reads(), 1);
}

/// Settings with a value in every field, the ones left out of the file
/// when empty included.
fn every_field_set() -> Settings {
    Settings {
        media_player_custom_order: vec!["spotify".into()],
        keep_screen_off: vec!["abc".to_owned()],
        device_nicknames: std::collections::HashMap::from([("abc".to_owned(), "Work phone".to_owned())]),
        pinned_apps: std::collections::HashMap::from([(
            "abc".to_owned(),
            vec!["com.example.notes".to_owned()],
        )]),
        home_layouts: {
            let catalog = crate::home_layout::Catalog::phone();
            let mut layouts = crate::home_layout::HomeLayouts::default();
            let hidden = catalog
                .default
                .apply(&crate::home_layout::Op::Hide { card: "chat".into() }, &catalog)
                .unwrap();
            layouts.set("abc", hidden);
            layouts.set(crate::home_layout::DEFAULT_PHONE, catalog.default.clone());
            layouts.corrupt = Some("{\"cards\":7}".into());
            layouts
        },
        rail_devices: vec!["def".to_owned(), "abc".to_owned()],
        rail_pages: vec![
            "messages".to_owned(),
            "notifications".to_owned(),
            "calls".to_owned(),
            "photos".to_owned(),
            "apps".to_owned(),
            "deck".to_owned(),
            "guide".to_owned(),
            "adb".to_owned(),
        ],
        shelf_device: Some("ybndrfg8".to_owned()),
        shelf_geometry: Some([20, 100, 440, 600]),
        start_with_windows: Some(true),
        recordings_folder: Some(PathBuf::from("recordings")),
        webcam_phone: Some("abc".to_owned()),
        phone_mic_output: Some("{0.0.0.00000000}.{cable}".into()),
        phone_mic_phone: Some("abc".to_owned()),
        call_mic: Some("{0.0.1.00000000}.{headset}".into()),
        call_speaker: Some("{0.0.0.00000000}.{headset}".into()),
        webcam_file: Some("clip.mp4".into()),
        received_folder: Some(PathBuf::from("received")),
        phones_folder: Some(PathBuf::from("phones")),
        clipboard_excluded_apps: vec!["KeePassXC.exe".into()],
        clipboard_history_excluded_apps: vec!["Signal.exe".into()],
        beside_places: vec![BesidePlace {
            device: "abc".into(),
            side: "left".into(),
            monitor: "monitor-1".into(),
            off: false,
        }],
        beside_left_out: vec!["monitor-2".into()],
        phone_beside: "abc".into(),
        phone_beside_side: "left".into(),
        phone_beside_last: "abc".into(),
        beside_options: std::collections::HashMap::from([(
            "abc".to_owned(),
            BesideDeviceOptions {
                zone_position: "middle".into(),
                zone_height: 25,
                dwell_ms: 0,
                drag_to_scroll: true,
                ..Default::default()
            },
        )]),
        folder_sync_rules: vec![crate::folder_sync::FolderSyncRule {
            id: "rule".into(),
            phone_id: "abc".into(),
            phone_folder: "DCIM/Camera".into(),
            pc_folder: "photos".into(),
            mode: crate::folder_sync::MODE_TWO_WAY.into(),
            enabled: true,
            remove_deleted: true,
            ignore_patterns: vec!["*.tmp".into()],
            include_dotfiles: true,
        }],
        adb_commands: true,
        adb_saved_commands: vec![crate::adb_commands::SavedAdbCommand {
            id: "adb-1".into(),
            name: "Unlock".into(),
            command: "shell input text 4711".into(),
            commands: Vec::new(),
            keys: "Ctrl+Alt+1".into(),
        }],
        automation_rules: vec![crate::automations::AutomationRule {
            id: "rule".into(),
            name: "Quiet calls".into(),
            enabled: true,
            trigger: "call_ringing".into(),
            action_kind: "mute_pc".into(),
            action_arg: String::new(),
            device: None,
        }],
        pc_audio_phone: Some("abc".into()),
        pc_audio_phones: vec!["abc".into()],
        obs_password: Some("obs".into()),
        window_screen: Some("DP-1".into()),
        window_x: Some(180),
        window_y: Some(120),
        ring_sound: Some(PathBuf::from("bell.ogg")),
        ..Settings::default()
    }
}

fn writes() -> u32 {
    with_store(|store| store.writes.load(std::sync::atomic::Ordering::Relaxed))
}

const FLUSH: std::time::Duration = std::time::Duration::from_secs(10);

#[test]
fn a_patch_holds_only_what_changed_and_makes_it_on_other_settings() {
    let base = Settings::default();
    let new = Settings {
        amoled: true,
        shelf_device: Some("abc".into()),
        keep_screen_off: vec!["x".into()],
        ..Settings::default()
    };
    let patch = Patch::between(&base, &new).unwrap();
    assert_eq!(
        patch.0.keys().map(String::as_str).collect::<Vec<_>>(),
        ["amoled", "keepScreenOff", "shelfDevice"]
    );
    assert_eq!(patch.apply(&base).unwrap(), new);
    assert!(Patch::between(&new, &new).unwrap().is_empty());

    // Made on other settings, the rest of those stays as it was.
    let other = Settings { theme: Theme::Hive, seed: "honey".into(), ..every_field_set() };
    let made = patch.apply(&other).unwrap();
    let expected = Settings {
        amoled: true,
        shelf_device: Some("abc".into()),
        keep_screen_off: vec!["x".into()],
        ..other.clone()
    };
    assert_eq!(made, expected);

    // A key the file leaves out again goes back to its default, and a
    // later change to a key wins.
    let back = Patch::between(&new, &base).unwrap();
    assert_eq!(back.0.get("shelfDevice"), Some(&None));
    assert_eq!(patch.clone().then(back.clone()).apply(&new).unwrap(), base);
    assert_eq!(back.then(patch).apply(&base).unwrap(), new);

    // Every field reads back as it was.
    let full = every_field_set();
    let all = Patch::between(&Settings::default(), &full).unwrap();
    assert_eq!(all.apply(&Settings::default()).unwrap(), full);
    assert_eq!(
        Patch::between(&full, &Settings::default()).unwrap().apply(&full).unwrap(),
        Settings::default()
    );
}

#[test]
fn the_pages_changes_are_saved_and_keep_what_others_saved_meanwhile() {
    static AFTER_SAVE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    fn after_save() {
        AFTER_SAVE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    let _store = ScopedStore::new();
    let dir = tempfile::tempdir().unwrap();
    // What the page started from.
    let page = (*saved(dir.path())).clone();
    // Another part of the app saves while the page still shows the old value.
    Settings::update(dir.path(), |s| s.walkthrough_completed = true).unwrap();
    let changed = Settings { amoled: true, ..page.clone() };
    save_changes(dir.path(), Some(&page), &changed, after_save);
    assert!(flush(FLUSH));
    let on_disk = Settings::load(dir.path());
    assert!(on_disk.amoled, "the page's change");
    assert!(on_disk.walkthrough_completed, "kept, though the page still had it off");
    assert_eq!(*saved(dir.path()), on_disk);
    assert_eq!(AFTER_SAVE.load(std::sync::atomic::Ordering::SeqCst), 1);

    // Nothing changed since the last save: nothing is saved, nothing runs.
    let before = writes();
    save_changes(dir.path(), Some(&changed), &changed, after_save);
    assert!(flush(FLUSH));
    assert_eq!(writes(), before);
    assert_eq!(AFTER_SAVE.load(std::sync::atomic::Ordering::SeqCst), 1);

    // Before its first save, the page is compared with what's saved.
    let first = Settings { comb_motion: false, ..on_disk.clone() };
    save_changes(dir.path(), None, &first, after_save);
    assert!(flush(FLUSH));
    assert_eq!(Settings::load(dir.path()), first);
    assert_eq!(AFTER_SAVE.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn a_queued_change_and_a_direct_update_are_saved_in_the_order_they_came() {
    let _store = ScopedStore::new();
    let dir = tempfile::tempdir().unwrap();
    saved(dir.path());
    {
        // Held, so the writer thread can't save these first.
        let _held = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        save_in_background(dir.path(), |s| s.star_prompt_minutes = 1);
        save_in_background(dir.path(), |s| s.amoled = true);
    }
    Settings::update(dir.path(), |s| {
        assert_eq!(s.star_prompt_minutes, 1, "the change queued before comes first");
        s.star_prompt_minutes = 2;
    })
    .unwrap();
    save_in_background(dir.path(), |s| {
        assert_eq!(s.star_prompt_minutes, 2, "made on what the update saved");
        s.star_prompt_minutes += 1;
    });
    assert!(flush(FLUSH));
    let on_disk = Settings::load(dir.path());
    assert_eq!(on_disk.star_prompt_minutes, 3);
    assert!(on_disk.amoled);
}

#[test]
fn saves_from_two_threads_at_once_keep_both_changes() {
    let _store = ScopedStore::new();
    let store = SCOPED_STORE.with(|scoped| scoped.borrow().clone()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    saved(dir.path());
    const ROUNDS: u32 = 50;
    std::thread::scope(|scope| {
        for queued in [false, true] {
            let store = store.clone();
            let dir = dir.path();
            scope.spawn(move || {
                SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = Some(store));
                for _ in 0..ROUNDS {
                    if queued {
                        save_in_background(dir, |s| s.community_prompt_count += 1);
                    } else {
                        Settings::update(dir, |s| s.star_prompt_minutes += 1).unwrap();
                    }
                }
                SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = None);
            });
        }
    });
    assert!(flush(FLUSH));
    let on_disk = Settings::load(dir.path());
    assert_eq!(on_disk.star_prompt_minutes, ROUNDS);
    assert_eq!(on_disk.community_prompt_count, ROUNDS);
}

#[test]
fn a_failed_save_waits_and_is_saved_once_the_file_can_be_written() {
    static AFTER_SAVE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    fn after_save() {
        AFTER_SAVE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    let _store = ScopedStore::new();
    let dir = tempfile::tempdir().unwrap();
    Settings::update(dir.path(), |s| s.amoled = true).unwrap();
    let page = (*saved(dir.path())).clone();
    // A folder where the temp file goes: every write fails.
    let tmp = Settings::path(dir.path()).with_extension("json.tmp");
    fs::create_dir(&tmp).unwrap();
    let changed = Settings { comb_motion: false, ..page.clone() };
    save_changes(dir.path(), Some(&page), &changed, after_save);
    assert!(!flush(std::time::Duration::from_millis(300)), "it can't be saved yet");
    assert!(Settings::load(dir.path()).comb_motion, "the old file is whole");
    assert_eq!(AFTER_SAVE.load(std::sync::atomic::Ordering::SeqCst), 0, "only after a save");
    // A direct update fails and says so; the change waiting stays.
    assert!(Settings::update(dir.path(), |s| s.backdrop = false).is_err());
    save_in_background(dir.path(), |s| s.enter_sends = true);

    // Quitting with changes waiting: they're saved once the file can be written.
    fs::remove_dir(&tmp).unwrap();
    assert!(flush(FLUSH));
    let on_disk = Settings::load(dir.path());
    assert!(on_disk.amoled && !on_disk.comb_motion && on_disk.enter_sends);
    assert!(on_disk.backdrop, "the update that failed isn't saved later");
    assert_eq!(AFTER_SAVE.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(!tmp.exists());
}

#[test]
fn a_burst_of_changes_from_the_page_is_one_save() {
    let _store = ScopedStore::new();
    let dir = tempfile::tempdir().unwrap();
    let mut page = (*saved(dir.path())).clone();
    {
        // Held while the burst comes, as a save in progress would be.
        let _held = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        for i in 0..100 {
            let next = Settings { amoled: i % 2 == 0, star_prompt_minutes: i, ..page.clone() };
            save_changes(dir.path(), Some(&page), &next, || {});
            page = next;
        }
    }
    assert!(flush(FLUSH));
    assert_eq!(writes(), 1, "100 changes, one save");
    let on_disk = Settings::load(dir.path());
    assert_eq!(on_disk.star_prompt_minutes, 99);
    assert!(!on_disk.amoled);
}

#[test]
fn a_newer_builds_key_stays_through_queued_changes() {
    let _store = ScopedStore::new();
    let dir = tempfile::tempdir().unwrap();
    let path = Settings::path(dir.path());
    fs::write(&path, r#"{ "theme": "graphite", "someFutureSetting": 1 }"#).unwrap();
    let page = (*saved(dir.path())).clone();
    save_changes(dir.path(), Some(&page), &page, || {});
    save_in_background(dir.path(), |s| s.theme = Theme::Graphite);
    Settings::update(dir.path(), |_| {}).unwrap();
    assert!(flush(FLUSH));
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("someFutureSetting"), "{text}");

    save_in_background(dir.path(), |s| s.amoled = true);
    assert!(flush(FLUSH));
    // As the Settings page does, which hands over settings without it.
    let changed = Settings { newer: Unknown::new(), comb_motion: false, ..page.clone() };
    save_changes(dir.path(), Some(&page), &changed, || {});
    save_import_later(dir.path(), Unknown::from_iter([("orbitView".to_owned(), true.into())]));
    assert_eq!(planned(dir.path()).import_later.len(), 1, "also before it's on disk");
    assert!(flush(FLUSH));
    let mut on_disk: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let object = on_disk.as_object_mut().unwrap();
    assert_eq!(object.remove("someFutureSetting"), Some(1.into()));
    assert_eq!(object.remove("importLater"), Some(serde_json::json!({ "orbitView": true })));
    assert_eq!(on_disk["combMotion"], false);
    assert_eq!(on_disk["theme"], "graphite");
    assert_eq!(on_disk["amoled"], true);
    assert_eq!(sorted_keys(&on_disk), ALWAYS_SAVED_KEYS);
}

#[test]
fn a_file_gone_or_corrupt_meanwhile_gets_the_last_saved_settings_back() {
    let _store = ScopedStore::new();
    let dir = tempfile::tempdir().unwrap();
    let path = Settings::path(dir.path());
    Settings::update(dir.path(), |s| {
        s.amoled = true;
        s.theme = Theme::Graphite;
    })
    .unwrap();
    saved(dir.path());

    fs::write(&path, "{ not json").unwrap();
    save_in_background(dir.path(), |s| s.comb_motion = false);
    assert!(flush(FLUSH));
    let on_disk = Settings::load(dir.path());
    assert!(on_disk.amoled && on_disk.theme == Theme::Graphite && !on_disk.comb_motion);
    assert_eq!(super::persistence::set_aside(dir.path()).len(), 1, "set aside, not deleted");

    // A value that doesn't fit is what it was; the rest of the edit counts.
    let mut edited = serde_json::to_value(&on_disk).unwrap();
    edited["amoled"] = "yes".into();
    edited["enterSends"] = true.into();
    fs::write(&path, edited.to_string()).unwrap();
    Settings::update(dir.path(), |s| s.star_prompt_minutes = 5).unwrap();
    let on_disk = Settings::load(dir.path());
    assert!(on_disk.amoled && on_disk.enter_sends && on_disk.star_prompt_minutes == 5);

    fs::remove_file(&path).unwrap();
    Settings::update(dir.path(), |s| s.backdrop = false).unwrap();
    let on_disk = Settings::load(dir.path());
    assert!(on_disk.amoled && !on_disk.comb_motion && !on_disk.backdrop);
}

#[test]
fn a_new_install_gets_no_file_until_something_changes() {
    let _store = ScopedStore::new();
    let dir = tempfile::tempdir().unwrap();
    let page = (*saved(dir.path())).clone();
    Settings::update(dir.path(), |_| {}).unwrap();
    save_changes(dir.path(), Some(&page), &page, || {});
    assert!(flush(FLUSH));
    assert!(!Settings::path(dir.path()).exists());
    assert_eq!(writes(), 0);
}

#[test]
fn a_change_the_writer_takes_while_an_update_finishes_still_counts() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::mpsc;
    use std::time::Duration;
    let _store = ScopedStore::new();
    let store = SCOPED_STORE.with(|scoped| scoped.borrow().clone()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    saved(dir.path());

    // Each pause point stops once, says so, and waits to be let go.
    let (reached_tx, reached) = mpsc::channel::<Pause>();
    let (go_update_tx, go_update) = mpsc::channel::<()>();
    let (go_writer_tx, go_writer) = mpsc::channel::<()>();
    let go = [std::sync::Mutex::new(go_update), std::sync::Mutex::new(go_writer)];
    let first = [AtomicBool::new(true), AtomicBool::new(true)];
    *store.pause.lock().unwrap() = Some(std::sync::Arc::new(move |at: Pause| {
        let index = match at {
            Pause::UpdateSaved => 0,
            Pause::WriterTookChanges => 1,
        };
        if first[index].swap(false, SeqCst) {
            let _ = reached_tx.send(at);
            let _ = go[index].lock().unwrap().recv_timeout(Duration::from_secs(10));
        }
    }));

    let update = {
        let store = store.clone();
        let dir = dir.path().to_path_buf();
        std::thread::spawn(move || {
            SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = Some(store));
            Settings::update(&dir, |s| s.star_prompt_minutes = 1)
        })
    };
    // The update has saved its file and not yet marked what it took done.
    assert_eq!(reached.recv_timeout(Duration::from_secs(10)).unwrap(), Pause::UpdateSaved);
    // A change for the writer, which takes it as soon as it may save.
    save_in_background(dir.path(), |s| s.community_prompt_count += 1);
    // Whether the writer got to save it before the update was done.
    let took = reached.recv_timeout(Duration::from_millis(500));
    go_update_tx.send(()).unwrap();
    update.join().unwrap().unwrap();
    // Made on the settings as they'll be: with the first change in
    // them, whether the writer holds it or it still waits.
    save_in_background(dir.path(), |s| s.community_prompt_count += 1);
    go_writer_tx.send(()).unwrap();
    assert!(flush(FLUSH));
    let on_disk = Settings::load(dir.path());
    assert_eq!(on_disk.star_prompt_minutes, 1);
    assert_eq!(on_disk.community_prompt_count, 2, "the writer had taken the first change: {took:?}");
}

/// Waits until `flag` is set, for at most 10 s.
fn wait_for(flag: &std::sync::atomic::AtomicBool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !flag.load(std::sync::atomic::Ordering::SeqCst) {
        assert!(std::time::Instant::now() < deadline, "waited 10 s");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn flush_waits_for_the_after_save_callback_to_finish() {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
    static STARTED: AtomicBool = AtomicBool::new(false);
    static LET_GO: AtomicBool = AtomicBool::new(false);
    static DONE: AtomicU32 = AtomicU32::new(0);
    fn after_save() {
        STARTED.store(true, SeqCst);
        wait_for(&LET_GO);
        DONE.fetch_add(1, SeqCst);
    }
    let _store = ScopedStore::new();
    let dir = tempfile::tempdir().unwrap();
    let page = (*saved(dir.path())).clone();
    save_changes(dir.path(), Some(&page), &Settings { amoled: true, ..page.clone() }, after_save);
    wait_for(&STARTED);
    // The change is on disk and the callback is running: not done yet.
    let early = flush(std::time::Duration::from_millis(300));
    LET_GO.store(true, SeqCst);
    assert!(!early, "flush returned while the after-save callback was still running");
    assert!(flush(FLUSH));
    assert_eq!(DONE.load(SeqCst), 1, "flush returned before the callback finished");
}

#[test]
fn a_change_made_while_an_update_finishes_is_made_on_what_the_update_saved() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::mpsc;
    use std::time::Duration;
    static IN_CALLBACK: AtomicBool = AtomicBool::new(false);
    static LET_CALLBACK_GO: AtomicBool = AtomicBool::new(false);
    fn after_save() {
        IN_CALLBACK.store(true, SeqCst);
        wait_for(&LET_CALLBACK_GO);
    }
    let _store = ScopedStore::new();
    let store = SCOPED_STORE.with(|scoped| scoped.borrow().clone()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let page = (*saved(dir.path())).clone();

    // The direct update stops once its file is saved, until let go.
    let (reached_tx, reached) = mpsc::channel::<Pause>();
    let (go_tx, go) = mpsc::channel::<()>();
    let go = std::sync::Mutex::new(go);
    *store.pause.lock().unwrap() = Some(std::sync::Arc::new(move |at: Pause| {
        if at == Pause::UpdateSaved {
            let _ = reached_tx.send(at);
            let _ = go.lock().unwrap().recv_timeout(Duration::from_secs(10));
        }
    }));

    // The writer thread is kept in its after-save callback, so the
    // changes below wait for the direct update to take them.
    save_changes(dir.path(), Some(&page), &Settings { amoled: true, ..page.clone() }, after_save);
    wait_for(&IN_CALLBACK);
    save_in_background(dir.path(), |s| {
        s.star_prompt_minutes = 1;
        s.community_prompt_count = 1;
    });
    let update = {
        let store = store.clone();
        let dir = dir.path().to_path_buf();
        std::thread::spawn(move || {
            SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = Some(store));
            Settings::update(&dir, |s| {
                assert_eq!(s.star_prompt_minutes, 1, "takes the changes waiting first");
                s.star_prompt_minutes = 2;
                s.community_prompt_count = 2;
            })
        })
    };
    // The update has saved its file and not yet marked what it took done.
    assert_eq!(reached.recv_timeout(Duration::from_secs(10)).unwrap(), Pause::UpdateSaved);
    // Back to the value the update took from the writer, and one made
    // from the saved value: both come after the update.
    save_in_background(dir.path(), |s| s.star_prompt_minutes = 1);
    save_in_background(dir.path(), |s| s.community_prompt_count += 10);
    go_tx.send(()).unwrap();
    update.join().unwrap().unwrap();
    LET_CALLBACK_GO.store(true, SeqCst);
    assert!(flush(FLUSH));
    let on_disk = Settings::load(dir.path());
    assert_eq!(on_disk.star_prompt_minutes, 1, "set back after the update, so saved");
    assert_eq!(on_disk.community_prompt_count, 12, "made on the update's 2");
}

#[test]
fn a_remembered_value_is_saved_over_one_edited_into_the_file() {
    let _store = ScopedStore::new();
    let dir = tempfile::tempdir().unwrap();
    let start = (*saved(dir.path())).clone();
    assert!(!start.popups_paused);
    // Edited outside this process, as this process still plans the old values.
    let edited = Settings { popups_paused: true, phone_sound_volume: 7, ..start.clone() };
    fs::write(Settings::path(dir.path()), serde_json::to_string_pretty(&edited).unwrap()).unwrap();

    save_popups_paused(dir.path(), false);
    save_phone_sound_volume(dir.path(), start.phone_sound_volume);
    assert!(flush(FLUSH));
    let on_disk = Settings::load(dir.path());
    assert!(!on_disk.popups_paused, "remembered as not paused");
    assert_eq!(on_disk.phone_sound_volume, start.phone_sound_volume);
}

#[test]
fn a_choice_on_its_way_to_the_file_is_already_planned() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let _store = ScopedStore::new();
    let store = SCOPED_STORE.with(|scoped| scoped.borrow().clone()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    saved(dir.path());
    let (reached, may_go) =
        (std::sync::Arc::new(AtomicBool::new(false)), std::sync::Arc::new(AtomicBool::new(false)));
    let (hook_reached, hook_go) = (reached.clone(), may_go.clone());
    *store.pause.lock().unwrap() = Some(std::sync::Arc::new(move |at: Pause| {
        if at == Pause::WriterTookChanges {
            hook_reached.store(true, SeqCst);
            wait_for(&hook_go);
        }
    }));
    save_in_background(dir.path(), |s| s.color_mode = ColorMode::Dark);
    wait_for(&reached);
    // The writer has it and hasn't written it yet.
    assert_ne!(Settings::load(dir.path()).color_mode, ColorMode::Dark);
    assert_eq!(planned(dir.path()).color_mode, ColorMode::Dark);
    may_go.store(true, SeqCst);
    assert!(flush(std::time::Duration::from_secs(10)));
    // Nor does a file that can't be read any more turn it into the defaults.
    std::fs::write(Settings::path(dir.path()), "{ broken").unwrap();
    assert_eq!(planned(dir.path()).color_mode, ColorMode::Dark);
}
