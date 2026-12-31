// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn names_windows_cant_store_are_left_out() {
    for name in ["photo.jpg", "Notes", ".nomedia", "a b.txt", "café.png"] {
        assert!(windows_can_store(name), "{name}");
    }
    // #463: Android allows these, and one of them failed the whole listing.
    for name in ["aux.c", "AUX", "a:b.txt", "trailing.", "space ", "C:x", "what?", "com1.log"] {
        assert!(!windows_can_store(name), "{name}");
    }
}

#[test]
fn whats_in_the_phones_trash_isnt_shown() {
    let entry = |name: &str, is_dir: bool| nectarlink_core::StorageEntry {
        name: name.into(),
        size: 0,
        modified: 0,
        is_dir,
    };
    assert!(in_trash(&entry(".trashed-1769000000-a.jpg", false)));
    assert!(in_trash(&entry(".trashed-1769000000-été-2.jpg", false)));
    for name in [".trashed-a.jpg", ".trashed--a.jpg", ".trashed-17-", "trashed-17-a.jpg", ".trashé-17-a"] {
        assert!(!in_trash(&entry(name, false)), "{name}");
    }
    assert!(!in_trash(&entry(".trashed-17-folder", true)), "Android has only files there");
}

#[test]
fn a_burst_of_changes_reads_a_folder_now_and_once_more() {
    let phone = DeviceId([1; 32]);
    let other = DeviceId([2; 32]);
    let mut rereads = Rereads::default();
    assert!(rereads.begin(phone, "DCIM"), "the first change reads it");
    for _ in 0..50 {
        assert!(!rereads.begin(phone, "DCIM"), "the rest wait for that read");
    }
    assert!(rereads.begin(phone, "Download"), "another folder is its own");
    assert!(rereads.begin(other, "DCIM"), "and another phone's");
    assert!(rereads.finish(phone, "DCIM"), "once more for what came meanwhile");
    assert!(!rereads.finish(phone, "DCIM"), "and that's all");
    assert!(rereads.begin(phone, "DCIM"), "a later change reads it again");
    assert!(!rereads.finish(phone, "DCIM"));
    assert!(!rereads.finish(phone, "Download"));
    assert!(!rereads.finish(other, "DCIM"));
    assert!(rereads.0.is_empty(), "nothing left behind");
}

/// Files that go into a folder one after the other, for a minute.
#[tokio::test(start_paused = true)]
async fn a_folder_that_keeps_changing_is_left_alone_between_two_reads() {
    use std::{cell::Cell, sync::Mutex, time::Duration};
    let phone = DeviceId([1; 32]);
    let rereads = Mutex::new(Rereads::default());
    let start = tokio::time::Instant::now();
    let (reads, last) = (Cell::new(0), Cell::new(start));
    let changed = || {
        reread(&rereads, phone, "DCIM", || async {
            last.set(tokio::time::Instant::now());
            tokio::time::sleep(Duration::from_secs(1)).await;
            reads.set(reads.get() + 1);
        })
    };
    let changes = async {
        while start.elapsed() < Duration::from_secs(60) {
            tokio::time::sleep(Duration::from_millis(250)).await;
            // Being read, or just was: noted, which takes no time.
            changed().await;
        }
    };
    tokio::join!(changed(), changes);
    assert!((10..=14).contains(&reads.get()), "a second of every five: {}", reads.get());
    assert!(last.get().duration_since(start) >= Duration::from_secs(60), "and once after the last change");
    assert!(rereads.lock().unwrap().0.is_empty());
}

/// #1850: FastStone asks for the phone's folders on its window's thread, one
/// after the other, and each took the full wait.
#[tokio::test(start_paused = true)]
async fn a_phone_that_doesnt_answer_holds_a_program_up_once() {
    use nectarlink_core::Error;
    use std::{future::ready, sync::Arc, time::Duration};
    let silent: Arc<std::sync::atomic::AtomicBool> = Arc::default();
    let folder = |takes: u64| async move {
        // As the core has it: no answer within ten seconds is a timeout.
        tokio::time::sleep(Duration::from_secs(takes.min(10))).await;
        if takes < 10 { Ok(takes) } else { Err(Error::Timeout) }
    };
    let start = tokio::time::Instant::now();
    let waited = || start.elapsed().as_secs();
    assert!(
        matches!(list_for_program(Arc::clone(&silent), ready(()), folder(9)).await, Ok(9)),
        "slow, but it answers"
    );
    assert_eq!(waited(), 9);
    assert!(matches!(list_for_program(silent.clone(), ready(()), folder(60)).await, Err(Error::Timeout)));
    assert_eq!(waited(), 19, "the first one gets the full wait");
    for _ in 0..5 {
        assert!(matches!(list_for_program(silent.clone(), ready(()), folder(60)).await, Err(Error::Timeout)));
    }
    assert_eq!(waited(), 24, "a second each for the rest");

    // Those five end first, then one is answered, too late for who asked.
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert!(matches!(list_for_program(silent.clone(), ready(()), folder(5)).await, Err(Error::Timeout)));
    tokio::time::sleep(Duration::from_secs(5)).await;
    let before = waited();
    assert!(
        matches!(list_for_program(silent.clone(), ready(()), folder(5)).await, Ok(5)),
        "it answers again"
    );
    assert_eq!(waited() - before, 5);
}

/// Only a few folders are read at once: those a program gave up on mustn't wait in
/// line before the ones it asks for once the phone is back.
#[tokio::test(start_paused = true)]
async fn listings_given_up_on_dont_hold_up_the_next() {
    use nectarlink_core::Error;
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        time::Duration,
    };
    let silent: Arc<AtomicBool> = Arc::default();
    let limit = Arc::new(tokio::sync::Semaphore::new(4));
    let read = Arc::new(AtomicUsize::new(0));
    let start = tokio::time::Instant::now();
    let ask = || {
        let read = read.clone();
        let folder = async move {
            read.fetch_add(1, Ordering::Relaxed);
            // The phone says nothing for a minute, and is slow after that.
            if start.elapsed() < Duration::from_secs(60) {
                tokio::time::sleep(Duration::from_secs(10)).await;
                return Err(Error::Timeout);
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            Ok(())
        };
        list_for_program(silent.clone(), limit.clone().acquire_owned(), folder)
    };
    while start.elapsed() < Duration::from_secs(60) {
        assert!(matches!(ask().await, Err(Error::Timeout)));
    }
    let before = read.load(Ordering::Relaxed);
    let mut asked = 1;
    while ask().await.is_err() {
        asked += 1;
        assert!(asked < 20, "the phone has been back for long");
    }
    // One more: the turn of the last one before may have come just as it was given up.
    assert!(read.load(Ordering::Relaxed) - before <= asked + 1, "nothing is read that nobody waits for");
    assert!(start.elapsed() < Duration::from_secs(75));
}

#[test]
fn a_name_finds_what_the_phone_takes_for_the_same() {
    let entry =
        |name: &str| nectarlink_core::StorageEntry { name: name.into(), size: 1, modified: 1, is_dir: false };
    // "é" as one character on the phone.
    let entries = [entry("readme.txt"), entry("Caf\u{e9}.jpg"), entry("Makefile"), entry("makefile")];
    let found = |name: &str| find_named(&entries, name).map(|e| e.name.as_str());
    assert_eq!(found("readme.txt"), Some("readme.txt"));
    assert_eq!(found("README.txt"), Some("readme.txt"));
    assert_eq!(found("Cafe\u{301}.jpg"), Some("Caf\u{e9}.jpg"), "é as two characters, as macOS writes it");
    assert_eq!(found("makefile"), Some("makefile"), "the exact one first");
    assert_eq!(found("Makefile"), Some("Makefile"));
    assert_eq!(found("read me.txt"), None);
}

#[test]
fn a_placeholder_keeps_which_version_of_the_file_it_shows() {
    let version = PhoneVersion { size: 42, modified: 1_700_000_000_123 };
    assert_eq!(version_in(&identity_of(Some(version))), Some(version));
    assert_eq!(version_in(&identity_of(None)), None);
    assert!(!identity_of(None).is_empty());
    // Made by an earlier version, or not ours to read.
    assert_eq!(version_in(b"DCIM/a:1.jpg\x0042:1700000000123"), Some(version));
    assert_eq!(version_in(b"DCIM/a.jpg"), None);
    assert_eq!(version_in(b"DCIM/a.jpg\0x:1"), None);
    assert_eq!(version_in(&[0xff, 0, b'1']), None);
}

#[test]
fn only_a_file_that_got_longer_counts_as_appended_to() {
    const HOUR: i64 = 3_600_000;
    let date = 1_700_000_000_123;
    let look = |size: u64, modified: i64| PhoneVersion { size, modified };
    let appended = |identity: &[u8], here| was_appended_to(size_in(identity), version_in(identity), here);

    // Fetched or sent by this version: whatever happens to its date.
    for version in [Some(look(42, date)), None] {
        let noted = identity_with_size(version, 42);
        assert_eq!((size_in(&noted), version_in(&noted)), (Some(42), version));
        for modified in [date, date - 123, date - 1_123, date + 877, date - 5 * HOUR, date + 5 * HOUR, 0] {
            assert!(!appended(&noted, look(42, modified)), "{modified}");
            assert!(appended(&noted, look(43, modified)), "{modified}");
        }
    }

    // By a Nightly or 0.1.8, which noted the phone's version alone. The phone's date can be another
    // than the file has here, and so can the size it gave.
    let nightly = identity_of(Some(look(42, date)));
    assert_eq!(size_in(&nightly), None);
    for modified in [date, date - 1_123, date + 877, date - 5 * HOUR, date + 5 * HOUR] {
        assert!(!appended(&nightly, look(42, modified)), "{modified}");
    }
    assert!(!appended(&nightly, look(43, date)) && !appended(&nightly, look(41, date + HOUR)));
    assert!(appended(&nightly, look(43, date + HOUR)));

    // By 0.1.7, which noted the path, also of a file whose name is a number.
    for old in [&b"DCIM/a.jpg"[..], b"42", b"\0"] {
        assert_eq!(size_in(old), None);
        assert!(!appended(old, look(43, date + HOUR)));
    }
    assert_eq!(size_in(b"42\x0042:1700000000123"), None);
}

#[test]
fn a_file_edited_on_the_phone_is_shown_anew() {
    let old = PhoneVersion { size: 10, modified: 1_700_000_000_000 };
    let new = PhoneVersion { size: 25, modified: 1_700_000_900_000 };
    assert_eq!(compare_shown(Some(old), old, old, true), Shown::Current);
    assert_eq!(compare_shown(Some(old), old, new, true), Shown::Outdated);
    assert_eq!(compare_shown(Some(old), old, new, false), Shown::Outdated);
    // Sent from here: the date on the PC stays its own.
    assert_eq!(compare_shown(Some(new), old, new, true), Shown::Current);
    // An older file put back on the phone.
    assert_eq!(compare_shown(Some(new), new, old, true), Shown::Outdated);
    // Without a version kept, only what's certain counts.
    assert_eq!(compare_shown(None, old, old, true), Shown::Current);
    assert_eq!(compare_shown(None, old, new, true), Shown::Outdated);
    assert_eq!(compare_shown(None, new, old, true), Shown::MaybeNewer);
    assert_eq!(compare_shown(None, new, old, false), Shown::Outdated, "nothing here to lose");
}

#[test]
fn a_file_of_the_phones_nobody_saw_here_is_never_replaced() {
    let version = |size, modified| PhoneVersion { size, modified };
    let (seen, edited, ours) = (version(10, 1_000), version(25, 9_000), version(30, 5_000));
    // Nothing there, whatever was: nothing to lose.
    assert_eq!(sending(None, ours, None), Sending::Over(vec![]));
    assert_eq!(sending(Some(seen), ours, None), Sending::Over(vec![]));
    // Made from what's there, or sent before.
    assert_eq!(sending(Some(seen), ours, Some(seen)), Sending::Over(vec![seen]));
    assert_eq!(sending(Some(seen), ours, Some(ours)), Sending::Over(vec![ours]));
    // Edited there since, or a file this PC never showed.
    assert_eq!(sending(Some(seen), ours, Some(edited)), Sending::KeepBoth(edited));
    assert_eq!(sending(None, ours, Some(edited)), Sending::KeepBoth(edited));
    // As long as the one here: only what's in it can tell, not even the same date.
    assert_eq!(sending(None, ours, Some(ours)), Sending::Compare(ours));
    let as_long = version(30, 8_000);
    assert_eq!(sending(None, ours, Some(as_long)), Sending::Compare(as_long));
    assert_eq!(sending(Some(seen), ours, Some(as_long)), Sending::Compare(as_long));
    // Too large to read back.
    let huge = version(MOST_COMPARED + 1, 5_000);
    assert_eq!(sending(None, huge, Some(huge)), Sending::KeepBoth(huge));
}

#[test]
fn the_version_a_file_was_made_from_outlives_its_placeholder() {
    let version = |modified| PhoneVersion { size: 10, modified };
    let mut known = Known::default();
    known.note("Docs/Notes.docx", version(1));
    known.note("Docs/Sub/a.txt", version(2));
    known.note("Docs 2/a.txt", version(3));
    known.note("Docs", version(4));
    assert_eq!(known.get("docs/notes.docx"), Some(version(1)), "letter case doesn't count here");
    known.note("Docs/none.txt", version(-1));
    assert_eq!(known.get("Docs/none.txt"), None, "not a version the phone has");
    known.note("caf\u{e9}.txt", version(5));
    assert_eq!(known.get("cafe\u{301}.txt"), None, "another file to Windows");

    // Moved with its folder, whose neighbours stay.
    known.moved("Docs", "Old/Docs");
    assert_eq!(known.get("Docs/Notes.docx"), None);
    assert_eq!(known.get("Old/Docs/Notes.docx"), Some(version(1)));
    assert_eq!(known.get("Old/Docs/Sub/a.txt"), Some(version(2)));
    assert_eq!(known.get("Docs 2/a.txt"), Some(version(3)));

    // Deleted on the phone, but another one was sent there since.
    known.note("Old/Docs/Notes.docx", version(9));
    known.forget_version("Old/Docs/Notes.docx", version(1));
    assert_eq!(known.get("Old/Docs/Notes.docx"), Some(version(9)));
    known.forget_version("Old/Docs/Notes.docx", version(9));
    assert_eq!(known.get("Old/Docs/Notes.docx"), None);
    known.forget("old/docs");
    assert_eq!(known.get("Old/Docs/Sub/a.txt"), None);
    assert_eq!(known.0.len(), 2);
}

#[test]
fn a_file_saved_again_while_its_sent_is_sent_once_more() {
    let mut uploads = Uploads::default();
    assert!(uploads.begin("a.txt"));
    assert!(!uploads.begin("a.txt"), "the save during the upload");
    assert!(!uploads.begin("a.txt"), "and another");
    assert!(uploads.finish("a.txt", Sent::Done), "once more for what came meanwhile");
    assert!(!uploads.finish("a.txt", Sent::Done), "and that's all");
    // It changed without a word from Windows: the sender noticed.
    assert!(uploads.begin("a.txt"));
    assert!(uploads.finish("a.txt", Sent::Changed));
    assert!(!uploads.finish("a.txt", Sent::Done));
    assert!(uploads.active.is_empty());
}

#[test]
fn what_couldnt_be_sent_is_kept_and_tried_later() {
    let mut uploads = Uploads::default();
    assert_eq!(uploads.retry_in(), None, "nothing to send");
    for name in ["a.txt", "b.txt"] {
        assert!(uploads.begin(name));
    }
    assert!(!uploads.begin("a.txt"));
    assert!(!uploads.finish("a.txt", Sent::Waiting), "the phone is away: not again at once");
    assert!(!uploads.finish("b.txt", Sent::Busy));
    assert_eq!(uploads.unsent(), ["a.txt", "b.txt"]);
    assert_eq!(uploads.retry_in(), Some(Uploads::FIRST_RETRY));
    assert_eq!(uploads.retry_in(), None, "one task waits for all");
    uploads.retry_due();
    assert_eq!(uploads.retry_in(), Some(Uploads::FIRST_RETRY * 2));
    uploads.retry_due();
    for name in ["a.txt", "b.txt"] {
        assert!(uploads.begin(name), "tried again");
        assert!(!uploads.finish(name, Sent::Done));
    }
    assert!(uploads.unsent().is_empty());
    assert_eq!(uploads.delay, Uploads::FIRST_RETRY, "it went through: the wait starts over");
    for _ in 0..20 {
        uploads.waiting.insert("c.txt".into());
        assert!(uploads.retry_in().is_some());
        uploads.retry_due();
    }
    assert_eq!(uploads.delay, Uploads::LAST_RETRY);
}

#[test]
fn a_device_that_takes_no_changes_isnt_asked_again() {
    let mut uploads = Uploads::default();
    assert!(uploads.begin("a.txt"));
    assert!(!uploads.begin("a.txt"));
    assert!(!uploads.finish("a.txt", Sent::Refused));
    assert!(uploads.unsent().is_empty());
    assert_eq!(uploads.retry_in(), None);
}

#[test]
fn a_failed_folder_waits_longer_each_time_up_to_half_an_hour() {
    let start = std::time::Instant::now();
    let mut retry = RetryLater::new("Pixel", "Pixel", start);
    assert!(retry.waits("Pixel", "Pixel", start));
    assert!(!retry.waits("Pixel", "Pixel", start + RetryLater::FIRST));

    let mut now = start + RetryLater::FIRST;
    retry.failed_again("Pixel", "Pixel", now);
    assert_eq!(retry.delay, RetryLater::FIRST * 2);
    assert!(retry.waits("Pixel", "Pixel", now + RetryLater::FIRST));
    for _ in 0..10 {
        now = retry.next;
        retry.failed_again("Pixel", "Pixel", now);
    }
    assert_eq!(retry.delay, RetryLater::MOST);
}

#[test]
fn a_renamed_phone_is_tried_again_at_once() {
    let now = std::time::Instant::now();
    let mut retry = RetryLater::new("Pixel", "Pixel", now);
    assert!(!retry.waits("Pixel 9", "Pixel 9", now));
    retry.failed_again("Pixel 9", "Pixel 9", now);
    assert_eq!(retry.delay, RetryLater::FIRST, "a new name starts the wait over");
}

#[test]
fn converts_unix_ms_to_filetime_and_back() {
    let unix_ms = 1_710_000_000_123i64;
    let ticks = unix_ms_to_filetime_ticks(unix_ms);
    assert_eq!(ticks, EPOCH_DIFF_100NS + unix_ms * 10_000);
    assert_eq!(filetime_ticks_to_unix_ms(ticks), unix_ms);
    assert_eq!(unix_ms_to_filetime_ticks(-500), EPOCH_DIFF_100NS);
    assert_eq!(
        filetime_ticks_to_unix_ms(unix_ms_to_filetime_ticks(-500)),
        crate::storage_thumbs::normalize_mtime(-500)
    );
    assert_eq!(filetime_ticks_to_unix_ms(EPOCH_DIFF_100NS - 500 * 10_000), 0);
    assert_eq!(filetime_ticks_to_unix_ms(0), 0);
}

#[test]
fn normalizes_relative_paths_and_sanitizes_folder_names() {
    let root = Path::new(r"C:\Users\alice\Nectarlink\Pixel 9");
    assert_eq!(relative_path_under_root(root, root), Some(String::new()));
    assert_eq!(
        relative_path_under_root(root, Path::new(r"C:\Users\alice\Nectarlink\Pixel 9\DCIM\Camera\a.jpg")),
        Some("DCIM/Camera/a.jpg".into())
    );
    assert_eq!(
        relative_path_under_root(root, Path::new(r"C:\Users\alice\Nectarlink\Pixel 9 Pro\DCIM")),
        None
    );
    // "İ" lowercases to two characters: the path still splits in the right place.
    let turkish = Path::new(r"C:\Users\alice\Nectarlink\İpek's Phone");
    assert_eq!(
        relative_path_under_root(turkish, Path::new(r"C:\Users\alice\Nectarlink\İpek's Phone\DCIM\a.jpg")),
        Some("DCIM/a.jpg".into())
    );
    assert_eq!(
        relative_path_under_root(root, Path::new(r"c:\users\ALICE\nectarlink\pixel 9\Download")),
        Some("Download".into())
    );

    assert_eq!(sanitize_folder_name("Pixel 9 (test)"), "Pixel 9 (test)");
    assert_eq!(sanitize_folder_name("My:Phone*1?"), "My Phone 1");
    assert_eq!(sanitize_folder_name("CON"), "CON phone");
}

#[test]
fn phones_with_the_same_name_get_their_own_folders() {
    let (a, b, c) = (DeviceId([1; 32]), DeviceId([2; 32]), DeviceId([3; 32]));
    let folders = folder_names([(a, "Galaxy A35"), (b, "galaxy a35"), (c, "Pixel 9")].into_iter());
    assert_eq!(folders[&a], format!("Galaxy A35 ({})", a.short()));
    assert_eq!(folders[&b], format!("galaxy a35 ({})", b.short()));
    assert_ne!(folders[&a].to_lowercase(), folders[&b].to_lowercase());
    // A phone with a name of its own keeps its plain folder.
    assert_eq!(folders[&c], "Pixel 9");
}
