// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
#[cfg(windows)]
fn phone_names_windows_cannot_store_are_skipped() {
    assert!(storable_here("IMG_001.jpg"));
    assert!(storable_here("Trip 2026"));
    assert!(!storable_here("C:evil.txt"));
    assert!(!storable_here("notes.txt:stream"));
    assert!(!storable_here("CON"));
    assert!(!storable_here("aux.txt"));
    assert!(!storable_here("trailing."));
}

fn entry(rel_path: &str, size: u64, modified_ms: i64) -> SyncEntry {
    SyncEntry { rel_path: rel_path.into(), size, modified_ms }
}

/// Files synced with one date on both sides.
fn baseline<const N: usize>(files: [(&str, u64, i64); N]) -> Baseline {
    files.into_iter().map(|(path, size, ms)| (sync_key(path), same(size, ms))).collect()
}

fn same(size: u64, ms: i64) -> Synced {
    Synced::new(size, ms, ms)
}

fn pull(path: &str) -> SyncAction {
    SyncAction::PullToPc { phone_path: path.into(), pc_path: path.into() }
}

fn push(path: &str) -> SyncAction {
    SyncAction::PushToPhone { pc_path: path.into(), phone_path: path.into() }
}

fn conflict(path: &str, conflict_rel_path: &str) -> SyncAction {
    SyncAction::ConflictRenamePcAndPull {
        phone_path: path.into(),
        pc_path: path.into(),
        conflict_rel_path: conflict_rel_path.into(),
    }
}

fn conflict_on_phone(path: &str, conflict_rel_path: &str) -> SyncAction {
    SyncAction::ConflictRenamePhoneAndPush {
        pc_path: path.into(),
        phone_path: path.into(),
        conflict_rel_path: conflict_rel_path.into(),
    }
}

fn rule(mode: &str, remove_deleted: bool) -> FolderSyncRule {
    FolderSyncRule {
        id: "r".into(),
        phone_id: DeviceId([6; 32]).to_string(),
        phone_folder: "Notes".into(),
        pc_folder: "C:\\Notes".into(),
        mode: mode.into(),
        enabled: true,
        remove_deleted,
        ignore_patterns: Vec::new(),
        include_dotfiles: false,
    }
}

fn listing(files: &[SyncEntry]) -> Listing {
    let mut out = Listing { files: files.to_vec(), ..Default::default() };
    out.finish();
    out
}

/// What leaves the PC and the phone, both ways with the option on.
fn plan_two_way_removals(
    phone: &[SyncEntry],
    pc: &[SyncEntry],
    base: &Baseline,
) -> (Vec<String>, Vec<String>) {
    let plan = plan_rule_removals(&rule(MODE_TWO_WAY, true), &listing(phone), &listing(pc), base);
    (plan.from_pc, plan.from_phone)
}

#[test]
fn removals_only_touch_what_was_synced_and_left_alone() {
    let phone = vec![entry("kept.jpg", 1, 1_000)];
    let pc = vec![
        entry("kept.jpg", 1, 1_000),
        entry("gone.jpg", 2, 2_000),
        entry("edited.jpg", 9, 9_000),
        entry("only_on_pc.jpg", 3, 3_000),
    ];
    let base = baseline([("kept.jpg", 1, 1_000), ("gone.jpg", 2, 2_000), ("edited.jpg", 4, 4_000)]);
    assert_eq!(plan_removals(&phone, &pc, &base), vec!["gone.jpg".to_owned()]);
}

#[test]
fn a_synced_copy_keeps_the_phones_date() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.jpg");
    std::fs::write(&path, b"x").unwrap();
    keep_phone_date(&path, 1_700_000_000_000);
    let read = read_pc_entries(dir.path());
    assert_eq!(read[0].modified_ms, 1_700_000_000_000);
}

#[test]
fn a_date_no_pc_has_leaves_the_synced_copy_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.jpg");
    std::fs::write(&path, b"x").unwrap();
    // Microseconds where milliseconds belong, and the largest number there is.
    for date in [1_700_000_000_000_000, i64::MAX] {
        keep_phone_date(&path, date);
        assert_eq!(std::fs::read(&path).unwrap(), b"x");
    }
}

#[test]
fn both_ways_a_deletion_on_either_side_goes_across() {
    let phone = vec![entry("keep.txt", 1, 1_000), entry("gone_from_pc.txt", 2, 2_000)];
    let pc = vec![entry("keep.txt", 1, 1_000), entry("gone_from_phone.txt", 3, 3_000)];
    let base =
        baseline([("keep.txt", 1, 1_000), ("gone_from_pc.txt", 2, 2_000), ("gone_from_phone.txt", 3, 3_000)]);
    let (from_pc, from_phone) = plan_two_way_removals(&phone, &pc, &base);
    assert_eq!(from_pc, vec!["gone_from_phone.txt".to_owned()]);
    assert_eq!(from_phone, vec!["gone_from_pc.txt".to_owned()]);
}

#[test]
fn both_ways_a_file_changed_since_or_never_synced_stays() {
    let phone = vec![entry("edited.txt", 9, 9_000), entry("new_on_phone.txt", 4, 4_000)];
    let pc = vec![entry("other.txt", 1, 1_000)];
    let base = baseline([("edited.txt", 2, 2_000)]);
    assert_eq!(plan_two_way_removals(&phone, &pc, &base), (Vec::new(), Vec::new()));
}

#[test]
fn both_ways_an_emptied_side_removes_nothing_from_the_other() {
    let files = vec![entry("a.txt", 1, 1_000), entry("b.txt", 2, 2_000)];
    let base = baseline([("a.txt", 1, 1_000), ("b.txt", 2, 2_000)]);
    assert_eq!(plan_two_way_removals(&[], &files, &base), (Vec::new(), Vec::new()));
    assert_eq!(plan_two_way_removals(&files, &[], &base), (Vec::new(), Vec::new()));
}

#[test]
fn most_of_a_folder_vanishing_at_once_removes_nothing() {
    let names: Vec<String> = (0..30).map(|i| format!("{i}.txt")).collect();
    let base: Baseline = names.iter().map(|n| (n.clone(), same(1, 1_000))).collect();
    let all: Vec<SyncEntry> = names.iter().map(|n| entry(n, 1, 1_000)).collect();
    // 20 of 30 gone from the phone: too many at once.
    assert_eq!(plan_two_way_removals(&all[20..], &all, &base), (Vec::new(), Vec::new()));
    // 5 gone: an ordinary clean-up.
    assert_eq!(plan_two_way_removals(&all[5..], &all, &base).0.len(), 5);
    // A small folder is small enough to empty by hand, down to one file left.
    assert!(!too_many_removals(MANY_REMOVALS, MANY_REMOVALS + 1));
}

#[test]
fn an_empty_phone_folder_removes_nothing() {
    let pc = vec![entry("a.jpg", 1, 1_000)];
    let base = baseline([("a.jpg", 1, 1_000)]);
    assert!(plan_removals(&[], &pc, &base).is_empty());
}

#[test]
fn one_way_pc_to_phone_pushes_new_and_changed_and_never_pulls() {
    let phone = vec![
        entry("same.txt", 5, 5_000),
        entry("on_phone_only.txt", 6, 6_000),
        entry("bigger.txt", 1, 7_000),
        entry("older_edit.txt", 8, 90_000),
    ];
    let pc = vec![
        entry("same.txt", 5, 5_000),
        entry("new.txt", 3, 3_000),
        entry("bigger.txt", 2, 7_000),
        entry("older_edit.txt", 8, 10_000),
    ];
    let base = baseline([("older_edit.txt", 8, 90_000)]);
    let actions = plan_two_way_sync_with_date(&phone, &pc, &base, MODE_PC_TO_PHONE, "MYPC", "20260420");
    // bigger.txt was never synced: the phone's own is kept beside the PC's.
    assert_eq!(
        actions,
        vec![
            push("new.txt"),
            conflict_on_phone("bigger.txt", "bigger (conflict-20260420-MYPC).txt"),
            push("older_edit.txt")
        ]
    );
}

#[test]
fn a_rule_saved_before_the_removal_option_keeps_files() {
    let rule: FolderSyncRule = serde_json::from_str(
        r#"{"id":"r","phoneId":"p","phoneFolder":"Download","pcFolder":"d","mode":"two_way","enabled":true}"#,
    )
    .unwrap();
    assert!(!rule.remove_deleted);
}

#[test]
fn a_completed_pass_cannot_restore_removed_or_retargeted_folders() {
    let rule: FolderSyncRule = serde_json::from_str(
        r#"{"id":"r","phoneId":"p","phoneFolder":"Download","pcFolder":"d","mode":"two_way","enabled":true}"#,
    )
    .unwrap();
    assert!(still_syncing(&rule, std::slice::from_ref(&rule)));
    assert!(!still_syncing(&rule, &[]));
    let mut changed = rule.clone();
    changed.pc_folder = "new".into();
    assert!(!still_syncing(&rule, &[changed]));
}

#[test]
fn wifi_only_holds_back_the_relay_and_nothing_else() {
    let on = |path| LinkState::Online { path, rtt_ms: 5 };
    assert!(!link_allows_sync(&on(ConnectionPath::Relay), true));
    assert!(link_allows_sync(&on(ConnectionPath::Lan), true));
    assert!(link_allows_sync(&on(ConnectionPath::Usb), true));
    assert!(link_allows_sync(&LinkState::Connecting, true));
    assert!(link_allows_sync(&on(ConnectionPath::Relay), false));
    assert!(!link_allows_sync(&on(ConnectionPath::Bluetooth), false));
}

#[test]
fn conflict_file_name_inserts_suffix_before_extension() {
    assert_eq!(
        conflict_file_name("notes/todo.txt", "20260420", "DESKTOP-1"),
        "notes/todo (conflict-20260420-DESKTOP-1).txt"
    );
    assert_eq!(conflict_file_name("README", "20260420", "MYPC"), "README (conflict-20260420-MYPC)");
}

#[test]
fn one_way_phone_to_pc_pulls_new_and_updated_files() {
    let phone = vec![
        SyncEntry { rel_path: "IMG_001.jpg".into(), size: 1200, modified_ms: 10_000 },
        SyncEntry { rel_path: "IMG_002.jpg".into(), size: 2500, modified_ms: 20_000 },
    ];
    let pc = vec![
        SyncEntry { rel_path: "IMG_001.jpg".into(), size: 1200, modified_ms: 10_000 },
        SyncEntry { rel_path: "PC_ONLY.png".into(), size: 900, modified_ms: 30_000 },
    ];
    let actions =
        plan_two_way_sync_with_date(&phone, &pc, &HashMap::new(), "one_way_phone_to_pc", "MYPC", "20260420");
    assert_eq!(actions, vec![pull("IMG_002.jpg")]);
}

#[test]
fn two_way_sync_pushes_pc_only_and_pulls_phone_only() {
    let phone = vec![SyncEntry { rel_path: "from_phone.txt".into(), size: 100, modified_ms: 5_000 }];
    let pc = vec![SyncEntry { rel_path: "from_pc.txt".into(), size: 200, modified_ms: 6_000 }];
    let actions = plan_two_way_sync_with_date(&phone, &pc, &HashMap::new(), "two_way", "MYPC", "20260420");
    assert_eq!(actions, vec![pull("from_phone.txt"), push("from_pc.txt")]);
}

#[test]
fn two_way_sync_resolves_simultaneous_edits_with_conflict_copy() {
    let baseline = baseline([("shared.txt", 100, 1_000)]);

    let phone = vec![SyncEntry { rel_path: "shared.txt".into(), size: 150, modified_ms: 8_000 }];
    let pc = vec![SyncEntry { rel_path: "shared.txt".into(), size: 180, modified_ms: 9_000 }];

    let actions = plan_two_way_sync_with_date(&phone, &pc, &baseline, "two_way", "OFFICEPC", "20260420");
    assert_eq!(actions, vec![conflict("shared.txt", "shared (conflict-20260420-OFFICEPC).txt")]);
}

#[test]
fn quiet_passes_slow_the_poller_down_to_ten_minutes() {
    let base = Duration::from_secs(u64::from(DEFAULT_INTERVAL_SECS));
    assert_eq!(poll_wait(base, 0), Duration::from_secs(60));
    assert_eq!(poll_wait(base, 1), Duration::from_secs(120));
    assert_eq!(poll_wait(base, 2), Duration::from_secs(240));
    assert_eq!(poll_wait(base, 3), Duration::from_secs(480));
    assert_eq!(poll_wait(base, 4), POLL_SLOWEST);
    assert_eq!(poll_wait(base, u32::MAX), POLL_SLOWEST);

    assert!(!found_work(&SyncReport::default()));
    assert!(!found_work(&SyncReport { held_back: 1, unreadable: 1, refused: 1, ..Default::default() }));
    assert!(found_work(&SyncReport { copied: 1, ..Default::default() }));
    assert!(found_work(&SyncReport { removed: 1, ..Default::default() }));
    assert!(found_work(&SyncReport { failed: 1, ..Default::default() }), "it tries again soon");
}

#[test]
fn sync_interval_choices_backoff_and_local_cadence() {
    for valid in INTERVAL_CHOICES_SECS {
        assert_eq!(sane_interval_secs(valid), valid);
    }
    for invalid in [0, 1, 4, 10, 45, 120, 600, 3600, u32::MAX] {
        assert_eq!(sane_interval_secs(invalid), DEFAULT_INTERVAL_SECS, "invalid {invalid}");
    }

    // 5 s doubles through 10, 20, 40, 80, 160, 320 and caps at 10 min (#1599).
    let fastest = Duration::from_secs(5);
    assert_eq!(poll_wait(fastest, 0), Duration::from_secs(5));
    assert_eq!(poll_wait(fastest, 1), Duration::from_secs(10));
    assert_eq!(poll_wait(fastest, 6), Duration::from_secs(320));
    assert_eq!(poll_wait(fastest, 7), POLL_SLOWEST);
    assert_eq!(poll_wait(fastest, u32::MAX), POLL_SLOWEST);

    // 15 s doubles through 30, 60, 120, 240, 480 and caps at 10 min.
    let fast = Duration::from_secs(15);
    assert_eq!(poll_wait(fast, 0), Duration::from_secs(15));
    assert_eq!(poll_wait(fast, 1), Duration::from_secs(30));
    assert_eq!(poll_wait(fast, 2), Duration::from_secs(60));
    assert_eq!(poll_wait(fast, 3), Duration::from_secs(120));
    assert_eq!(poll_wait(fast, 4), Duration::from_secs(240));
    assert_eq!(poll_wait(fast, 5), Duration::from_secs(480));
    assert_eq!(poll_wait(fast, 6), POLL_SLOWEST);
    assert_eq!(poll_wait(fast, u32::MAX), POLL_SLOWEST);
    assert_eq!(local_check_interval(fast, poll_wait(fast, 0)), None);
    assert_eq!(local_check_interval(fast, poll_wait(fast, 1)), Some(fast));

    // 30 s doubles through 60, 120, 240, 480 and caps at 10 min.
    let half = Duration::from_secs(30);
    assert_eq!(poll_wait(half, 0), Duration::from_secs(30));
    assert_eq!(poll_wait(half, 1), Duration::from_secs(60));
    assert_eq!(poll_wait(half, 4), Duration::from_secs(480));
    assert_eq!(poll_wait(half, 5), POLL_SLOWEST);

    // 5 min doubles once to 10 min.
    let five = Duration::from_secs(300);
    assert_eq!(poll_wait(five, 0), Duration::from_secs(300));
    assert_eq!(poll_wait(five, 1), POLL_SLOWEST);
    assert_eq!(local_check_interval(five, poll_wait(five, 1)), Some(five));

    // 15 min is longer than 10 min and must not be clamped shorter.
    let fifteen = Duration::from_secs(900);
    assert_eq!(poll_wait(fifteen, 0), Duration::from_secs(900));
    assert_eq!(poll_wait(fifteen, 1), Duration::from_secs(900));
    assert_eq!(poll_wait(fifteen, u32::MAX), Duration::from_secs(900));
    assert_eq!(local_check_interval(fifteen, poll_wait(fifteen, 1)), None);
}

#[test]
fn a_folder_that_took_too_long_to_read_is_said_so() {
    use nectarlink_core::Error;
    assert!(went_away(&Error::Offline, false) && went_away(&Error::Offline, true));
    assert!(went_away(&Error::Timeout, false));
    assert!(!went_away(&Error::Timeout, true), "the phone is there");
    assert!(!went_away(&Error::NotFound, false));
}

#[test]
fn a_short_interval_gives_way_to_slow_folders_and_battery_saver() {
    let (five, minute) = (Duration::from_secs(5), Duration::from_secs(60));
    // A folder listed in no time keeps the chosen interval.
    assert_eq!(paced(five, Duration::ZERO, false), five);
    assert_eq!(paced(five, Duration::from_millis(400), false), five);
    // One that takes longer waits ten times that, up to two minutes.
    assert_eq!(paced(five, Duration::from_secs(2), false), Duration::from_secs(20));
    assert_eq!(paced(five, minute, false), LISTING_REST_MOST);
    assert_eq!(paced(five, Duration::MAX, false), LISTING_REST_MOST);
    // Battery saver: once a minute at most, or slower for a slower folder.
    assert_eq!(paced(five, Duration::ZERO, true), SAVER_FASTEST);
    assert_eq!(paced(five, Duration::from_secs(9), true), Duration::from_secs(90));
    // Neither ever makes a longer choice shorter.
    let quarter = Duration::from_secs(900);
    assert_eq!(paced(quarter, minute, true), quarter);
}

#[test]
fn a_change_on_the_phone_counts_only_inside_a_synced_folder() {
    let phone = DeviceId([6; 32]);
    let rule = FolderSyncRule {
        id: "r".into(),
        phone_id: phone.to_string(),
        phone_folder: "DCIM/Camera".into(),
        pc_folder: "C:\\Phone".into(),
        mode: MODE_PHONE_TO_PC.into(),
        enabled: true,
        remove_deleted: false,
        ignore_patterns: Vec::new(),
        include_dotfiles: false,
    };
    assert!(rule_covers(&rule, &phone, "DCIM/Camera"));
    assert!(rule_covers(&rule, &phone, "/DCIM/Camera/2026/"));
    assert!(!rule_covers(&rule, &phone, "DCIM/Camera2"), "another folder with a longer name");
    assert!(!rule_covers(&rule, &phone, "DCIM"));
    assert!(!rule_covers(&rule, &phone, "Download"));
    assert!(!rule_covers(&rule, &DeviceId([7; 32]), "DCIM/Camera"), "another phone");
    assert!(!rule_covers(&FolderSyncRule { enabled: false, ..rule.clone() }, &phone, "DCIM/Camera"));
    let everything = FolderSyncRule { phone_folder: "/".into(), ..rule };
    assert!(rule_covers(&everything, &phone, "Download"));
}

#[test]
fn a_file_changed_on_this_pc_changes_the_fingerprint() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("sub")).unwrap();
    std::fs::write(dir.path().join("sub").join("a.txt"), b"one").unwrap();
    let rule = FolderSyncRule {
        id: "r".into(),
        phone_id: DeviceId([6; 32]).to_string(),
        phone_folder: "Documents".into(),
        pc_folder: dir.path().to_string_lossy().into_owned(),
        mode: MODE_TWO_WAY.into(),
        enabled: true,
        remove_deleted: false,
        ignore_patterns: Vec::new(),
        include_dotfiles: false,
    };
    let rules = [rule.clone()];
    let before = fingerprint_of(&rules);
    assert_eq!(fingerprint_of(&rules), before, "nothing changed");
    std::fs::write(dir.path().join("sub").join("a.txt"), b"three").unwrap();
    let edited = fingerprint_of(&rules);
    assert_ne!(edited, before, "a file edited");
    std::fs::write(dir.path().join("b.txt"), b"new").unwrap();
    assert_ne!(fingerprint_of(&rules), edited, "a file added");
    let off = [FolderSyncRule { enabled: false, ..rule }];
    assert_eq!(fingerprint_of(&off), fingerprint_of(&[]), "a rule that's off isn't looked at");
}

/// The folder of a phone that's away isn't gone through, whoever else is connected.
#[test]
fn only_folders_whose_phone_is_there_are_looked_at() {
    let (here, away) = (DeviceId([6; 32]), DeviceId([7; 32]));
    let rule = |id: &str, phone: DeviceId, enabled| FolderSyncRule {
        id: id.into(),
        phone_id: phone.to_string(),
        phone_folder: "Documents".into(),
        pc_folder: "unused".into(),
        mode: MODE_TWO_WAY.into(),
        enabled,
        remove_deleted: false,
        ignore_patterns: Vec::new(),
        include_dotfiles: false,
    };
    let rules = vec![rule("a", here, true), rule("b", away, true), rule("c", here, false)];
    let ids = |there: &[DeviceId]| -> Vec<String> {
        let there = there.iter().copied().collect();
        with_phone_there(rules.clone(), &there).into_iter().map(|r| r.id).collect()
    };
    assert_eq!(ids(&[here]), ["a"]);
    assert_eq!(ids(&[here, away]), ["a", "b"]);
    assert!(ids(&[DeviceId([8; 32])]).is_empty(), "only a tablet that syncs nothing");
}

#[test]
fn read_pc_entries_scans_subfolders_and_skips_part_files() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("albums").join("2026");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(dir.path().join("root.txt"), b"root").unwrap();
    std::fs::write(sub.join("photo.jpg"), b"123456").unwrap();
    std::fs::write(sub.join(".photo.jpg.nectarlink.part"), b"partial").unwrap();

    let entries = read_pc_entries(dir.path());
    let paths: Vec<&str> = entries.iter().map(|e| e.rel_path.as_str()).collect();
    assert_eq!(paths, vec!["albums/2026/photo.jpg", "root.txt"]);
}

#[tokio::test]
async fn streaming_part_file_verifies_size_and_blake3_and_cleans_up_on_truncation() {
    let dir = tempfile::tempdir().unwrap();
    let payload = vec![0x5Au8; 150_000];
    let expected_hash = blake3::hash(&payload);
    let dest = dir.path().join("nested").join("video.mp4");

    let hash = write_verified_part_file(&payload[..], payload.len() as u64, &dest).await.unwrap();
    assert_eq!(hash, expected_hash);
    assert_eq!(std::fs::read(&dest).unwrap(), payload);
    assert!(!temp_part_path(&dest).unwrap().exists());

    // Truncated stream must fail and remove the `.nectarlink.part` file.
    let bad_dest = dir.path().join("nested").join("truncated.mp4");
    let res = write_verified_part_file(&payload[..1024], payload.len() as u64, &bad_dest).await;
    assert!(res.is_err());
    assert!(!bad_dest.exists());
    assert!(!temp_part_path(&bad_dest).unwrap().exists());
}

#[test]
fn phone_folders_are_tidied_and_kept_inside_storage() {
    assert_eq!(phone_folder_path("DCIM/Camera").as_deref(), Some("DCIM/Camera"));
    assert_eq!(phone_folder_path(" /Download/ ").as_deref(), Some("Download"));
    assert_eq!(phone_folder_path(r"Documents\Notes\.").as_deref(), Some("Documents/Notes"));
    assert_eq!(
        phone_folder_path("WhatsApp/Media/ WhatsApp Images ").as_deref(),
        Some("WhatsApp/Media/WhatsApp Images")
    );
    assert_eq!(phone_folder_path(""), None);
    assert_eq!(phone_folder_path(" / "), None);
    assert_eq!(phone_folder_path("Download/../../data"), None);
}

/// The folder from #1166: spaces, Chinese characters, and typed from the
/// root of the phone's storage as Android file managers show it.
const ACE_FOLDER: &str = "一加 Ace 5 Pro玩机文件";

#[test]
fn a_folder_typed_from_the_storage_root_is_kept_relative_to_it() {
    for typed in [
        format!("/storage/emulated/0/{ACE_FOLDER}"),
        format!("storage/emulated/0/{ACE_FOLDER}/"),
        format!(" /storage/emulated/0/{ACE_FOLDER} "),
        format!(r"\storage\emulated\0\{ACE_FOLDER}"),
        format!("/Storage/Emulated/0/{ACE_FOLDER}"),
        format!("/storage/self/primary/{ACE_FOLDER}"),
        format!("/sdcard/{ACE_FOLDER}"),
        format!("/mnt/sdcard/{ACE_FOLDER}"),
        ACE_FOLDER.to_owned(),
    ] {
        assert_eq!(phone_folder_path(&typed).as_deref(), Some(ACE_FOLDER), "{typed}");
    }
    // Another user's storage, and the folders inside.
    assert_eq!(
        phone_folder_path(&format!("/storage/emulated/10/Download/{ACE_FOLDER}")).as_deref(),
        Some(format!("Download/{ACE_FOLDER}").as_str())
    );
    // The root alone is the whole storage, which can't be typed, as "/" can't.
    assert_eq!(phone_folder_path("/storage/emulated/0"), None);
    assert_eq!(phone_folder_path("/sdcard/"), None);
    // Still kept inside the storage.
    assert_eq!(phone_folder_path("/storage/emulated/0/../../data"), None);
    // Only a storage root is taken off: folders that merely share a name stay.
    for kept in
        ["storage/Download", "storage/emulated/Download", "storage/emulated/x/Download", "Music/sdcard"]
    {
        assert_eq!(phone_folder_path(kept).as_deref(), Some(kept), "{kept}");
    }
}

#[test]
fn a_rule_saved_as_the_storage_root_alone_syncs_nothing() {
    // Saved before #1166 from a typed `/sdcard`: a folder the phone couldn't
    // find then, which mustn't turn into all of its storage now.
    let phone = DeviceId([6; 32]);
    for saved in ["storage/emulated/0", "sdcard", "/storage/emulated/10/", "SDCard", "mnt/sdcard"] {
        assert_eq!(phone_storage_relative(saved), None, "{saved}");
        let rule = FolderSyncRule {
            id: "r".into(),
            phone_id: phone.to_string(),
            phone_folder: saved.into(),
            pc_folder: "C:\\Phone".into(),
            mode: MODE_TWO_WAY.into(),
            enabled: true,
            remove_deleted: true,
            ignore_patterns: Vec::new(),
            include_dotfiles: false,
        };
        assert!(!rule_covers(&rule, &phone, "Download"), "{saved}");
        assert!(!rule_covers(&rule, &phone, ""), "{saved}");
    }
    // A folder inside it is still that folder.
    assert_eq!(phone_storage_relative("sdcard/Download").as_deref(), Some("Download"));
    assert_eq!(phone_storage_relative("DCIM").as_deref(), Some("DCIM"));
}

#[test]
fn a_rule_saved_with_the_storage_root_reads_the_folder_inside_it() {
    // Saved before #1166: the leading "/" went, the root stayed.
    let saved = format!("storage/emulated/0/{ACE_FOLDER}");
    assert_eq!(phone_storage_relative(&saved).as_deref(), Some(ACE_FOLDER));
    // What's listed and copied on the phone.
    assert_eq!(join_phone_path(&saved, ""), ACE_FOLDER);
    assert_eq!(join_phone_path(&saved, "截图/2026 12.png"), format!("{ACE_FOLDER}/截图/2026 12.png"));
    // Rules saved as intended are untouched.
    assert_eq!(join_phone_path(ACE_FOLDER, "a b.txt"), format!("{ACE_FOLDER}/a b.txt"));
    assert_eq!(join_phone_path("/DCIM/Camera/", "x.jpg"), "DCIM/Camera/x.jpg");
    assert_eq!(join_phone_path("/", "Download"), "Download");
    assert_eq!(join_phone_path("", ""), "");

    let phone = DeviceId([6; 32]);
    let rule = FolderSyncRule {
        id: "r".into(),
        phone_id: phone.to_string(),
        phone_folder: saved,
        pc_folder: format!("D:\\文档\\1重要文件\\{ACE_FOLDER}"),
        mode: MODE_PHONE_TO_PC.into(),
        enabled: true,
        remove_deleted: false,
        ignore_patterns: Vec::new(),
        include_dotfiles: false,
    };
    // A change the phone reports in the folder brings the next pass forward.
    assert!(rule_covers(&rule, &phone, ACE_FOLDER));
    assert!(rule_covers(&rule, &phone, &format!("{ACE_FOLDER}/截图")));
    assert!(!rule_covers(&rule, &phone, "Download"));
}

#[test]
fn suggested_folders_follow_the_kind_of_folder() {
    let Some(pictures) = dirs::picture_dir() else { return };
    assert_eq!(suggested_pc_folder("DCIM/Camera"), Some(pictures.join("Phone Camera")));
    // "Keep each folder's name": the phone folder's own name inside the chosen one.
    let base = std::env::temp_dir();
    let base_text = base.to_string_lossy().into_owned();
    assert_eq!(
        pc_folder_keeping_name(&base_text, "DCIM/Camera"),
        Some(base.join("Camera").to_string_lossy().into_owned())
    );
    assert_eq!(
        pc_folder_keeping_name(&base.join("Camera").to_string_lossy(), "DCIM/Camera"),
        Some(base.join("Camera").to_string_lossy().into_owned()),
        "already that folder"
    );
    assert_eq!(pc_folder_keeping_name(&base_text, ".."), None);
    assert_eq!(pc_folder_keeping_name("  ", "Download"), None);
    assert_eq!(suggested_pc_folder("Pictures/Screenshots"), Some(pictures.join("Phone Screenshots")));
    if let Some(documents) = dirs::document_dir() {
        assert_eq!(suggested_pc_folder("Download"), Some(documents.join("Phone Download")));
    }
    assert_eq!(suggested_pc_folder(".."), None);
}

#[test]
fn reconcile_baseline_prunes_vanished_and_records_matching_entries() {
    let base = baseline([
        ("vanished.txt", 10, 1_000),
        ("pc_only.txt", 20, 2_000),
        ("diverged.txt", 30, 3_000),
        ("synced.txt", 40, 4_000),
    ]);
    let phone = vec![
        entry("diverged.txt", 31, 9_000),
        entry("synced.txt", 40, 5_000),
        entry("newly_matched.txt", 50, 6_000),
    ];
    let pc = vec![
        entry("pc_only.txt", 20, 2_000),
        entry("diverged.txt", 32, 9_500),
        entry("synced.txt", 40, 6_500),
        entry("newly_matched.txt", 50, 7_500),
    ];

    let updated = reconcile_baseline(base, &phone, &pc);
    assert!(!updated.contains_key("vanished.txt"));
    assert_eq!(updated.get("pc_only.txt"), Some(&same(20, 2_000)));
    assert_eq!(updated.get("diverged.txt"), Some(&same(30, 3_000)));
    assert_eq!(updated.get("synced.txt"), Some(&Synced::new(40, 5_000, 6_500)));
    assert_eq!(updated.get("newly_matched.txt"), Some(&Synced::new(50, 6_000, 7_500)));
    assert_eq!(updated.len(), 4);
}

#[test]
fn filter_removed_actions_drops_only_scheduled_removals() {
    let actions = vec![
        pull("del_phone.txt"),
        pull("keep_pull.txt"),
        push("del_pc.txt"),
        push("keep_push.txt"),
        conflict("del_pc.txt", "del_pc (conflict).txt"),
    ];
    let filtered = filter_removed_actions(actions, &["del_pc.txt".to_owned()], &["del_phone.txt".to_owned()]);
    assert_eq!(
        filtered,
        vec![pull("keep_pull.txt"), push("keep_push.txt"), conflict("del_pc.txt", "del_pc (conflict).txt"),]
    );
}

/// Everything a pass would do: copies, and removals with the option on.
fn pass_over(phone: &[SyncEntry], pc: &[SyncEntry], base: &Baseline, mode: &str) -> Vec<String> {
    let mut todo: Vec<String> = plan_two_way_sync_with_date(phone, pc, base, mode, "PC", "20261130")
        .iter()
        .map(|a| format!("{a:?}"))
        .collect();
    let (from_pc, from_phone) = plan_two_way_removals(phone, pc, base);
    todo.extend(from_pc.into_iter().map(|p| format!("remove {p} from the PC")));
    todo.extend(from_phone.into_iter().map(|p| format!("remove {p} from the phone")));
    todo
}

#[test]
fn a_phone_that_cant_keep_dates_gets_nothing_again() {
    // Two songs went to the phone. It couldn't set their dates, so it
    // lists the time they were written, hours after the PC's.
    let pc = vec![entry("a.mp3", 4_000_000, 1_700_000_000_000), entry("b.mp3", 5_000_000, 1_700_000_100_000)];
    let phone =
        vec![entry("a.mp3", 4_000_000, 1_764_500_000_000), entry("b.mp3", 5_000_000, 1_764_500_003_000)];
    // What the pass recorded, with the phone's dates read back after the copy.
    let base = reconcile_baseline(
        HashMap::from([
            (sync_key("a.mp3"), Synced::new(4_000_000, 1_764_500_000_000, 1_700_000_000_000)),
            (sync_key("b.mp3"), Synced::new(5_000_000, 1_764_500_003_000, 1_700_000_100_000)),
        ]),
        &phone,
        &pc,
    );
    assert_eq!(base.len(), 2, "kept although the dates differ");
    for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE] {
        assert_eq!(pass_over(&phone, &pc, &base, mode), Vec::<String>::new(), "{mode}");
    }

    // An edit on either side still goes across.
    let edited_pc = vec![entry("a.mp3", 4_100_000, 1_764_600_000_000), pc[1].clone()];
    assert_eq!(
        plan_two_way_sync_with_date(&phone, &edited_pc, &base, MODE_TWO_WAY, "PC", "20261130"),
        vec![push("a.mp3")]
    );
    let edited_phone = vec![phone[0].clone(), entry("b.mp3", 5_000_000, 1_764_600_000_000)];
    assert_eq!(
        plan_two_way_sync_with_date(&edited_phone, &pc, &base, MODE_TWO_WAY, "PC", "20261130"),
        vec![pull("b.mp3")]
    );
}

/// Puts `file` on a side, over the file it matches by [`sync_key`].
fn put(side: &mut Vec<SyncEntry>, file: SyncEntry) {
    side.retain(|e| sync_key(&e.rel_path) != sync_key(&file.rel_path));
    side.push(file);
    side.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
}

/// A phone that can't set a file's date: what it receives lists the time
/// it was written. `answers_actual`: it answers a write with that time, as
/// from 0.1.6. Before, it answered with the date it was asked for.
#[derive(Clone, Copy)]
struct Phone {
    answers_actual: bool,
    /// How far its clock is ahead of the PC's.
    ahead_ms: i64,
}

const PHONE: Phone = Phone { answers_actual: true, ahead_ms: 0 };
const OLD_PHONE: Phone = Phone { answers_actual: false, ahead_ms: 0 };

/// The copies of one two-way pass as [`sync_now`] makes them, at `now_ms`
/// by the PC's clock. Returns how many there were and the writes whose
/// dates are checked against the phone's listing afterwards.
fn copy_pass(
    phone: &mut Vec<SyncEntry>,
    pc: &mut Vec<SyncEntry>,
    base: &mut Baseline,
    now_ms: i64,
    peer: Phone,
) -> (usize, Vec<(String, WriteWindow)>) {
    let actions = plan_two_way_sync_with_date(phone, pc, base, MODE_TWO_WAY, "PC", "20261130");
    let (from_pc, from_phone) = plan_two_way_removals(phone, pc, base);
    assert!(from_pc.is_empty() && from_phone.is_empty());
    *base = reconcile_baseline(std::mem::take(base), phone, pc);
    let mut unsure = Vec::new();
    for action in &actions {
        match action {
            SyncAction::PushToPhone { pc_path, phone_path } => {
                let src = pc.iter().find(|e| &e.rel_path == pc_path).unwrap().clone();
                let written = now_ms + peer.ahead_ms;
                put(phone, entry(phone_path, src.size, written));
                let done = nectarlink_core::StorageWriteDone {
                    size: src.size,
                    modified: if peer.answers_actual { written } else { src.modified_ms },
                    actual: peer.answers_actual,
                };
                let window = WriteWindow { from_ms: now_ms - 300, to_ms: now_ms };
                let copied = pushed(&done, Some(src.modified_ms), window);
                base.insert(sync_key(pc_path), copied.synced);
                unsure.extend(copied.unsure.map(|w| (sync_key(pc_path), w)));
            }
            SyncAction::PullToPc { phone_path, pc_path } => {
                let src = phone.iter().find(|e| &e.rel_path == phone_path).unwrap().clone();
                put(pc, entry(pc_path, src.size, src.modified_ms));
                base.insert(sync_key(phone_path), same(src.size, src.modified_ms));
            }
            SyncAction::ConflictRenamePcAndPull { .. } | SyncAction::ConflictRenamePhoneAndPush { .. } => {
                panic!("no conflict here: {action:?}")
            }
        }
    }
    (actions.len(), unsure)
}

/// One whole two-way pass: the copies, then the phone's listing read back.
fn two_way_pass(
    phone: &mut Vec<SyncEntry>,
    pc: &mut Vec<SyncEntry>,
    base: &mut Baseline,
    now_ms: i64,
    peer: Phone,
) -> usize {
    let (copies, unsure) = copy_pass(phone, pc, base, now_ms, peer);
    keep_listed_phone_dates(base, &unsure, phone);
    copies
}

#[test]
fn a_finished_sync_with_a_phone_that_cant_keep_dates_finds_nothing_to_do() {
    for peer in [PHONE, OLD_PHONE] {
        // Music ⇄ D:\Música, both ways. Two songs on the PC go to the phone.
        let mut pc = vec![
            entry("Bad Bunny/Canci\u{f3}n.mp3", 4_000_000, 1_700_000_000_000),
            entry("Rosalía.mp3", 5_000_000, 1_700_000_100_000),
        ];
        let mut phone = vec![entry("Podcast.mp3", 1_000, 1_700_000_200_000)];
        let mut base = Baseline::new();
        let mut now = 1_764_500_000_000;
        assert_eq!(two_way_pass(&mut phone, &mut pc, &mut base, now, peer), 3, "the first pass copies");
        assert_eq!(phone[0].modified_ms, now, "the phone kept the time it wrote the song");

        // Every pass after that, a minute apart, finds nothing to do.
        for _ in 0..5 {
            now += 60_000;
            assert_eq!(two_way_pass(&mut phone, &mut pc, &mut base, now, peer), 0);
        }

        // With one date for both sides, as before, the next pass saw both songs
        // as changed on the phone: "2 of 2 files".
        let one_date: Baseline = base.iter().map(|(k, s)| (k.clone(), same(s.size, s.pc_ms))).collect();
        let before = plan_two_way_sync_with_date(&phone, &pc, &one_date, MODE_TWO_WAY, "PC", "20261130");
        assert_eq!(before.len(), 2);
    }
}

#[test]
fn an_old_phone_with_its_clock_off_gets_one_copy_back_and_then_nothing() {
    // Its listing can't be told from an edit, so the song comes back once.
    let peer = Phone { answers_actual: false, ahead_ms: 90_000 };
    let mut pc = vec![entry("song.mp3", 4_000, 1_700_000_000_000)];
    let mut phone = vec![entry("other.mp3", 1, 1)];
    let mut base = Baseline::new();
    let mut now = 1_764_500_000_000;
    assert_eq!(two_way_pass(&mut phone, &mut pc, &mut base, now, peer), 2);
    now += 60_000;
    assert_eq!(two_way_pass(&mut phone, &mut pc, &mut base, now, peer), 1);
    for _ in 0..3 {
        now += 60_000;
        assert_eq!(two_way_pass(&mut phone, &mut pc, &mut base, now, peer), 0);
    }
}

#[test]
fn an_edit_on_the_phone_while_a_pass_finishes_is_not_lost() {
    for peer in [PHONE, OLD_PHONE] {
        let mut pc = vec![entry("notes.txt", 100, 1_700_000_000_000)];
        let mut phone = vec![entry("other.txt", 1, 1)];
        let mut base = Baseline::new();
        let now = 1_764_500_000_000;

        // The pass sends notes.txt. Before it reads the phone's folder back,
        // someone edits the phone's copy and keeps its length.
        let (copies, unsure) = copy_pass(&mut phone, &mut pc, &mut base, now, peer);
        assert_eq!(copies, 2);
        put(&mut phone, entry("notes.txt", 100, now + 20_000));
        keep_listed_phone_dates(&mut base, &unsure, &phone);

        // The next pass brings the edit to the PC.
        let next = plan_two_way_sync_with_date(&phone, &pc, &base, MODE_TWO_WAY, "PC", "20261130");
        assert_eq!(next, vec![pull("notes.txt")]);

        // Edited on the PC too by then: both are kept.
        let edited_pc = vec![entry("notes.txt", 140, now + 40_000), entry("other.txt", 1, 1)];
        let next = plan_two_way_sync_with_date(&phone, &edited_pc, &base, MODE_TWO_WAY, "PC", "20261130");
        assert_eq!(next, vec![conflict("notes.txt", "notes (conflict-20261130-PC).txt")]);
    }
}

#[test]
fn files_sharing_a_name_on_one_side_are_left_alone() {
    // The PC folder has both encodings of the accent, or both cases on a
    // folder set to tell case apart: two files with the same size and date
    // and different contents. Only one ever went to the phone, which has
    // just one file under that name, and it's been deleted there.
    for (a, b) in [("Canci\u{f3}n.mp3", "Cancio\u{301}n.mp3"), ("Song.mp3", "song.mp3")] {
        let mut pc = vec![
            entry(a, 3_000, 1_700_000_000_000),
            entry(b, 3_000, 1_700_000_000_000),
            entry("other.mp3", 1, 1),
        ];
        pc.sort_by(|x, y| x.rel_path.cmp(&y.rel_path));
        let phone = vec![entry("other.mp3", 1, 1)];
        let base = baseline([(a, 3_000, 1_700_000_000_000), ("other.mp3", 1, 1)]);
        assert_eq!(ambiguous_keys(&phone, &pc), HashSet::from([sync_key(a)]));
        for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE] {
            assert_eq!(pass_over(&phone, &pc, &base, mode), Vec::<String>::new(), "{a} {mode}");
        }
        assert!(plan_removals(&phone, &pc, &base).is_empty());
        // The record stays, marked: once one is left, it may be the other one.
        let kept = reconcile_baseline(base.clone(), &phone, &pc);
        assert_eq!(kept[&sync_key(a)], Synced { unverified: true, ..base[&sync_key(a)] });
        assert_eq!(kept[&sync_key("other.mp3")], base[&sync_key("other.mp3")]);

        // With the phone's copy still there, nothing is copied over either.
        let phone = vec![entry(a, 2_000, 1_764_000_000_000), entry("other.mp3", 1, 1)];
        for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE] {
            assert_eq!(pass_over(&phone, &pc, &base, mode), Vec::<String>::new(), "{a} {mode}");
        }

        // Two on the phone and one on the PC: the same.
        let (phone, pc) = (pc, phone);
        for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE] {
            assert_eq!(pass_over(&phone, &pc, &base, mode), Vec::<String>::new(), "{a} {mode}");
        }
        let other_pc = vec![entry("other.mp3", 1, 1)];
        let (_, from_phone) = plan_two_way_removals(&phone, &other_pc, &base);
        assert!(from_phone.is_empty());
    }
}

#[test]
fn an_ambiguous_file_is_compared_byte_for_byte_once_its_twin_is_gone() {
    let pc = vec![entry("Song.mp3", 3_000, 1_000), entry("song.mp3", 3_000, 1_000)];
    let phone = vec![entry("Song.mp3", 3_000, 1_000)];
    let key = sync_key("song.mp3");
    let base = reconcile_baseline(baseline([("Song.mp3", 3_000, 1_000)]), &phone, &pc);
    assert_eq!(base.get(&key), Some(&Synced { unverified: true, ..same(3_000, 1_000) }));
    // One is removed on the PC. The other looks like the phone's, but its
    // size and date can't tell which one is left.
    let mut base = reconcile_baseline(base, &phone, &pc[..1]);
    assert!(base[&key].unverified, "alike dates don't clear it");
    for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC] {
        assert_eq!(
            plan_two_way_sync_with_date(&phone, &pc[..1], &base, mode, "PC", "20261201"),
            vec![conflict("Song.mp3", "Song (conflict-20261201-PC).mp3")],
            "{mode}"
        );
    }
    // One way to the phone too: a same-size edit dated within two seconds of
    // the phone's copy isn't missed, and the phone's isn't written over.
    let compared = vec![conflict_on_phone("Song.mp3", "Song (conflict-20261201-PC).mp3")];
    assert_eq!(
        plan_two_way_sync_with_date(&phone, &pc[..1], &base, MODE_PC_TO_PHONE, "PC", "20261201"),
        compared
    );
    let edited = vec![entry("Song.mp3", 3_000, 2_500)];
    assert_eq!(
        plan_two_way_sync_with_date(&phone, &edited, &base, MODE_PC_TO_PHONE, "PC", "20261201"),
        compared
    );

    // The copy finds the same bytes and records them: nothing is left to do.
    base.insert(key, same(3_000, 1_000));
    for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE] {
        assert_eq!(pass_over(&phone, &pc[..1], &base, mode), Vec::<String>::new(), "{mode}");
    }
}

#[test]
fn a_record_kept_while_a_name_was_shared_never_removes_the_other_file() {
    // Song.mp3 is synced both ways, beside other.mp3.
    let t0 = 1_700_000_000_000;
    let synced = entry("Song.mp3", 3_000, t0);
    let other = entry("other.mp3", 1, 1);
    let both = [synced.clone(), other.clone()];
    let mut base = reconcile_baseline(Baseline::new(), &both, &both);

    // The PC folder is set to tell case apart, and song.mp3 shows up in it:
    // other bytes with the same size and date. The phone's Song.mp3 is
    // deleted. other.mp3 keeps the phone folder from looking emptied.
    let twin = entry("song.mp3", 3_000, t0);
    let phone = vec![other.clone()];
    let pc = vec![synced.clone(), other.clone(), twin.clone()];
    assert_eq!(pass_over(&phone, &pc, &base, MODE_TWO_WAY), Vec::<String>::new());
    assert!(plan_removals(&phone, &pc, &base).is_empty());
    base = reconcile_baseline(base, &phone, &pc);

    // Then the PC's Song.mp3 is removed. Only the twin is left, and it
    // never went to the phone. On the record's word it would be recycled.
    let pc = vec![other.clone(), twin.clone()];
    let taken_at_its_word: Baseline =
        base.iter().map(|(k, s)| (k.clone(), Synced { unverified: false, ..*s })).collect();
    assert_eq!(plan_removals(&phone, &pc, &taken_at_its_word), vec!["song.mp3".to_owned()]);

    // It stays, both ways and one way, and goes to the phone instead.
    assert!(plan_removals(&phone, &pc, &base).is_empty());
    assert_eq!(plan_two_way_removals(&phone, &pc, &base), (Vec::new(), Vec::new()));
    assert_eq!(
        plan_two_way_sync_with_date(&phone, &pc, &base, MODE_TWO_WAY, "PC", "20261201"),
        vec![push("song.mp3")]
    );
    assert!(plan_two_way_sync_with_date(&phone, &pc, &base, MODE_PHONE_TO_PC, "PC", "20261201").is_empty());

    // Had the phone kept its Song.mp3, the twin edited since wouldn't
    // replace it either: both are kept unless they hold the same bytes.
    let phone = vec![synced.clone(), other.clone()];
    let pc = vec![other.clone(), entry("song.mp3", 3_000, t0 + 60_000)];
    assert_eq!(
        plan_two_way_sync_with_date(&phone, &pc, &taken_at_its_word, MODE_TWO_WAY, "PC", "20261201"),
        vec![SyncAction::PushToPhone { pc_path: "song.mp3".into(), phone_path: "Song.mp3".into() }]
    );
    let kept_both = SyncAction::ConflictRenamePcAndPull {
        phone_path: "Song.mp3".into(),
        pc_path: "song.mp3".into(),
        conflict_rel_path: "song (conflict-20261201-PC).mp3".into(),
    };
    for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC] {
        assert_eq!(
            plan_two_way_sync_with_date(&phone, &pc, &base, mode, "PC", "20261201"),
            vec![kept_both.clone()],
            "{mode}"
        );
    }
    // Gone from the PC too, the phone's copy isn't removed on the record's word.
    let (_, from_phone) = plan_two_way_removals(&phone, std::slice::from_ref(&other), &base);
    assert!(from_phone.is_empty());
}

#[test]
fn an_edit_on_the_pc_while_its_bytes_are_compared_is_not_recorded_as_synced() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("notes.txt");
    let part = temp_part_path(&dest).unwrap();
    let conflict_dst = dir.path().join("notes (conflict-20261201-PC).txt");
    let then = UNIX_EPOCH + Duration::from_millis(1_700_000_000_000);
    let set_date = |at: SystemTime| {
        std::fs::OpenOptions::new().write(true).open(&dest).unwrap().set_modified(at).unwrap();
    };
    let both_hold = |bytes: &[u8]| {
        std::fs::write(&dest, bytes).unwrap();
        set_date(then);
        std::fs::write(&part, bytes).unwrap();
    };

    // Read as it was, then edited before the comparison ends: once with a
    // new date and the same length, once with a new length and the old date.
    for (edit, date) in [(&b"edit"[..], then + Duration::from_secs(30)), (b"edited", then)] {
        both_hold(b"same");
        let settled = settle_conflict_hashing(&part, blake3::hash(b"same"), &dest, &conflict_dst, |path| {
            let read = hash_file(path);
            std::fs::write(path, edit).unwrap();
            set_date(date);
            read
        });
        assert_eq!(settled.unwrap(), Settled::Changed);
        assert_eq!(std::fs::read(&dest).unwrap(), edit, "the edit stays");
        assert!(!part.exists());
        assert!(!conflict_dst.exists());
    }

    // Left alone, it's alike, with the date it had while it was read.
    both_hold(b"same");
    let settled = settle_conflict(&part, blake3::hash(b"same"), &dest, &conflict_dst).unwrap();
    assert_eq!(settled, Settled::Alike { pc_ms: 1_700_000_000_000 });
    assert!(!part.exists());
}

#[test]
fn edits_on_both_sides_while_a_twin_was_there_become_a_conflict_copy() {
    // Música/song.mp3 is synced both ways.
    let song = "M\u{fa}sica/song.mp3";
    let t0 = 1_700_000_000_000;
    let phone = vec![entry(song, 4_000, t0)];
    let pc = vec![entry(song, 4_000, t0)];
    let mut base = reconcile_baseline(Baseline::new(), &phone, &pc);
    let record = base[&sync_key(song)];

    // A twin spelled with the accent as two characters shows up on the PC.
    // While it's there, both copies are edited and keep their length.
    let twin = entry("Mu\u{301}sica/song.mp3", 9_000, t0 + 60_000);
    let phone = vec![entry(song, 4_000, t0 + 120_000)];
    let mut pc = vec![entry(song, 4_000, t0 + 180_000), twin];
    pc.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    for _ in 0..3 {
        assert!(plan_two_way_sync_with_date(&phone, &pc, &base, MODE_TWO_WAY, "PC", "20261201").is_empty());
        assert_eq!(plan_two_way_removals(&phone, &pc, &base), (Vec::new(), Vec::new()));
        base = reconcile_baseline(base, &phone, &pc);
        assert_eq!(
            base[&sync_key(song)],
            Synced { unverified: true, ..record },
            "kept, marked, while the name is shared"
        );
    }

    // The twin is removed. Neither edit replaces the other.
    pc.retain(|e| e.rel_path == song);
    assert_eq!(
        plan_two_way_sync_with_date(&phone, &pc, &base, MODE_TWO_WAY, "PC", "20261201"),
        vec![conflict(song, "M\u{fa}sica/song (conflict-20261201-PC).mp3")]
    );
}

#[test]
fn a_first_pass_over_folders_already_alike_makes_no_conflict_copies() {
    // Paired for the first time. One song has the same date on both sides,
    // the other a different one, as a copy made without its date has.
    let phone = vec![entry("a.mp3", 4, 1_700_000_000_000), entry("b.mp3", 3, 1_700_000_000_000)];
    let pc = vec![entry("a.mp3", 4, 1_700_000_000_000), entry("b.mp3", 3, 1_764_000_000_000)];
    let actions = plan_two_way_sync_with_date(&phone, &pc, &Baseline::new(), MODE_TWO_WAY, "PC", "20261201");
    // The newer date isn't taken as the copy to keep.
    assert_eq!(actions, vec![conflict("b.mp3", "b (conflict-20261201-PC).mp3")]);

    // The copy finds the same bytes on both sides: nothing moves.
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("b.mp3");
    let part = temp_part_path(&dest).unwrap();
    std::fs::write(&dest, b"abc").unwrap();
    std::fs::write(&part, b"abc").unwrap();
    let settled =
        settle_conflict(&part, blake3::hash(b"abc"), &dest, &dir.path().join("b (conflict-20261201-PC).mp3"));
    assert!(matches!(settled.unwrap(), Settled::Alike { .. }));
    assert_eq!(std::fs::read(&dest).unwrap(), b"abc");
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, vec![std::ffi::OsString::from("b.mp3")]);
}

#[test]
fn a_pc_edit_during_a_pull_gets_a_conflict_copy() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("notes");
    let part = temp_part_path(&dest).unwrap();
    std::fs::write(&dest, b"old").unwrap();
    let listed = Some((3, mtime_ms(&std::fs::metadata(&dest).unwrap())));
    assert!(still_as_listed(&dest, listed).unwrap());
    for snapshot in [listed, None] {
        std::fs::write(&dest, b"edited").unwrap();
        std::fs::write(&part, b"phone").unwrap();
        let conflict = dir.path().join(if snapshot.is_some() { "changed" } else { "new" });
        assert!(!still_as_listed(&dest, snapshot).unwrap());
        assert_eq!(place_pull(&part, &dest, snapshot, || conflict.clone()).unwrap(), Pulled::KeptBoth);
        assert!(!part.exists());
        assert_eq!(std::fs::read(&dest).unwrap(), b"phone");
        assert_eq!(std::fs::read(&conflict).unwrap(), b"edited");
    }
}

#[test]
fn two_conflicts_the_same_day_keep_both_copies() {
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("notes");
    std::fs::create_dir(&notes).unwrap();
    let dest = notes.join("todo.txt");
    let part = temp_part_path(&dest).unwrap();
    let conflict_dst = dir.path().join(conflict_file_name("notes/todo.txt", "20261201", "PC"));

    let mut kept = Vec::new();
    for (pc_edit, phone_edit) in [(&b"pc one"[..], &b"phone one"[..]), (b"pc two", b"phone two")] {
        std::fs::write(&dest, pc_edit).unwrap();
        std::fs::write(&part, phone_edit).unwrap();
        let Settled::Placed(Some(path)) =
            settle_conflict(&part, blake3::hash(phone_edit), &dest, &conflict_dst).unwrap()
        else {
            panic!("the PC's copy should be kept");
        };
        assert_eq!(std::fs::read(&dest).unwrap(), phone_edit);
        assert!(!part.exists());
        kept.push(path);
    }
    assert_eq!(
        kept,
        vec![
            notes.join("todo (conflict-20261201-PC).txt"),
            notes.join("todo (conflict-20261201-PC) (2).txt")
        ]
    );
    assert_eq!(std::fs::read(&kept[0]).unwrap(), b"pc one");
    assert_eq!(std::fs::read(&kept[1]).unwrap(), b"pc two");
    // Neither is listed as a file to sync.
    assert_eq!(read_pc_entries(dir.path()).len(), 1);
}

#[test]
fn case_and_accent_spelling_dont_split_a_file_in_two() {
    // The phone has an album folder in lower case and the song name with
    // its accent as two characters, the way a Mac writes it. The PC has
    // the folder capitalised and the accent as one character. Both file
    // systems call these one file, so copying either way lands on the other
    // and the pair used to swap the file twice every minute.
    let phone = vec![entry("bad bunny/Cancio\u{301}n.mp3", 3_000_000, 1_700_000_000_000)];
    let pc = vec![entry("Bad Bunny/Canci\u{f3}n.mp3", 3_000_000, 1_700_000_000_000)];
    for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE] {
        assert_eq!(pass_over(&phone, &pc, &Baseline::new(), mode), Vec::<String>::new(), "{mode}");
    }
    let base = reconcile_baseline(Baseline::new(), &phone, &pc);
    assert_eq!(base.len(), 1);
    assert_eq!(pass_over(&phone, &pc, &base, MODE_TWO_WAY), Vec::<String>::new());

    // A change copies over the other side's own spelling of the file.
    let edited = vec![entry("Bad Bunny/Canci\u{f3}n.mp3", 3_100_000, 1_764_600_000_000)];
    assert_eq!(
        plan_two_way_sync_with_date(&phone, &edited, &base, MODE_TWO_WAY, "PC", "20261130"),
        vec![SyncAction::PushToPhone {
            pc_path: "Bad Bunny/Canci\u{f3}n.mp3".into(),
            phone_path: "bad bunny/Cancio\u{301}n.mp3".into(),
        }]
    );
}

#[test]
fn what_was_synced_before_carries_over() {
    // Kept by path, with one date for both sides, before 0.1.6.
    let saved: RuleBaselineMap =
        serde_json::from_str(r#"{"rule":{"Rock/Song.mp3":[5,1000]}}"#).map(keyed).unwrap();
    assert_eq!(saved["rule"].files.get("rock/song.mp3"), Some(&same(5, 1_000)));
    // Two files kept apart then share a key now: neither record stands for both.
    let saved: RuleBaselineMap =
        serde_json::from_str(r#"{"rule":{"Song.mp3":[5,1000],"song.mp3":[6,2000],"a.mp3":[1,1]}}"#)
            .map(keyed)
            .unwrap();
    assert_eq!(saved["rule"].files.keys().collect::<Vec<_>>(), vec!["a.mp3"]);

    // Nothing vouches for these: what's missing comes back once.
    assert!(!saved["rule"].vouched_for("p", None));

    let now = Synced::new(5, 2_000, 1_000);
    let text = serde_json::to_string(&HashMap::from([("rock/song.mp3", now)])).unwrap();
    assert_eq!(text, r#"{"rock/song.mp3":[5,2000,1000]}"#);
    let back: Baseline = serde_json::from_str(&text).unwrap();
    assert_eq!(back.get("rock/song.mp3"), Some(&now));

    // A record kept while its name was shared stays marked across restarts.
    let marked = Synced { unverified: true, ..now };
    let text = serde_json::to_string(&HashMap::from([("rock/song.mp3", marked)])).unwrap();
    assert_eq!(text, r#"{"rock/song.mp3":[5,2000,1000,true]}"#);
    let back: Baseline = serde_json::from_str(&text).unwrap();
    assert_eq!(back.get("rock/song.mp3"), Some(&marked));
}

#[test]
fn records_say_which_version_wrote_them_and_what_they_are_about() {
    let files = baseline([("a.txt", 5, 1_000)]);
    let records = RuleRecords::new(files.clone(), "phone", Some(7));
    let map = RuleBaselineMap::from([("new".into(), records.clone())]);
    let mut text = serde_json::to_string(&map).unwrap();
    // One rule's records can still be an older version's: its phone was away.
    text.insert_str(1, r#""old":{"by":[5,1000],"files":[6,2000]},"#);
    let back: RuleBaselineMap = serde_json::from_str(&text).unwrap();
    assert_eq!(back["new"], records);
    assert_eq!((&back["old"].by, back["old"].files.len()), (&None, 2));
    let again: RuleBaselineMap = serde_json::from_str(&serde_json::to_string(&back).unwrap()).unwrap();
    assert_eq!(again, back, "and stay so until its pass");

    assert!(records.vouched_for("phone", Some(7)));
    assert!(!records.vouched_for("phone", Some(8)), "another folder in its place");
    assert!(!records.vouched_for("paired anew", Some(7)));
    assert!(records.vouched_for("phone", None), "this file system doesn't say");
    assert!(RuleRecords::new(files, "phone", None).vouched_for("phone", Some(7)));

    let dir = tempfile::tempdir().unwrap();
    assert_eq!(folder_made(dir.path()), folder_made(dir.path()));
    assert_eq!(folder_made(&dir.path().join("missing")), None);
}

#[test]
fn what_doesnt_fit_waits_for_room_and_not_for_time() {
    let mut backoff = Backoff::default();
    let start = Instant::now();
    let states = (Some((1, 1_000)), None);
    backoff.no_room("r", "a.mp4", states, start);
    assert!(backoff.had_no_room("r", "a.mp4", states) && !backoff.waiting("r", "a.mp4", states, start));
    assert!(!backoff.had_no_room("r", "a.mp4", (Some((2, 1_000)), None)), "another version");
    // The drive filled up halfway: it isn't brought over again at once.
    backoff.failed("r", "a.mp4", states, start);
    assert!(!backoff.had_no_room("r", "a.mp4", states));
    backoff.no_room("r", "a.mp4", states, start);
    assert!(backoff.had_no_room("r", "a.mp4", states) && backoff.waiting("r", "a.mp4", states, start));
    backoff.succeeded("r", "a.mp4");
    assert!(!backoff.had_no_room("r", "a.mp4", states));
}

#[test]
fn a_copy_that_keeps_failing_waits_longer_each_time() {
    let mut backoff = Backoff::default();
    let start = Instant::now();
    let states = (Some((1, 1_000)), None);
    assert!(!backoff.waiting("r", "a.mp3", states, start));

    backoff.failed("r", "a.mp3", states, start);
    assert!(backoff.waiting("r", "a.mp3", states, start + Duration::from_secs(60)));
    assert!(!backoff.waiting("r", "a.mp3", states, start + RETRY_FIRST));
    assert!(!backoff.waiting("other", "a.mp3", states, start), "per rule");
    assert!(!backoff.waiting("r", "a.mp3", (Some((2, 5_000)), None), start), "changed since");

    backoff.failed("r", "a.mp3", states, start + RETRY_FIRST);
    assert!(backoff.waiting("r", "a.mp3", states, start + RETRY_FIRST * 2));
    for _ in 0..10 {
        backoff.failed("r", "a.mp3", states, start);
    }
    assert!(!backoff.waiting("r", "a.mp3", states, start + RETRY_MOST), "an hour at most");

    backoff.succeeded("r", "a.mp3");
    assert!(!backoff.waiting("r", "a.mp3", states, start));
    backoff.failed("r", "b.mp3", states, start);
    backoff.forget_rule("r");
    assert!(!backoff.waiting("r", "b.mp3", states, start));
}

#[test]
#[cfg(windows)]
fn windows_hidden_and_system_files_stay_on_the_pc() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("song.mp3"), b"x").unwrap();
    std::fs::write(dir.path().join("desktop.ini"), b"[.ShellClassInfo]").unwrap();
    std::fs::write(dir.path().join("AlbumArtSmall.jpg"), b"x").unwrap();
    std::fs::write(dir.path().join("hid by me.mp3"), b"x").unwrap();
    let rock = dir.path().join("Rock");
    std::fs::create_dir(&rock).unwrap();
    std::fs::write(rock.join("song.mp3"), b"x").unwrap();
    let attrib = |flags: &[&str], path: &Path| {
        let status = std::process::Command::new("attrib").args(flags).arg(path).status().unwrap();
        assert!(status.success());
    };
    attrib(&["+h", "+s"], &dir.path().join("desktop.ini"));
    attrib(&["+h", "+s"], &dir.path().join("AlbumArtSmall.jpg"));
    attrib(&["+h"], &dir.path().join("hid by me.mp3"));
    // A folder with its own icon is marked system, and its songs still sync.
    attrib(&["+s"], &rock);
    let paths: Vec<String> = read_pc_entries(dir.path()).into_iter().map(|e| e.rel_path).collect();
    assert_eq!(paths, vec!["Rock/song.mp3".to_owned(), "hid by me.mp3".to_owned(), "song.mp3".to_owned()]);
}

fn make_dir_link(link: &Path, target: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        // Always test NTFS junctions on Windows (no Developer Mode or admin needed).
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .status()
            .is_ok_and(|s| s.success())
    }
}

fn make_file_link(link: &Path, target: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }
}

#[test]
fn resolve_inside_pc_dir_rejects_traversal_and_symlinks() {
    let root = tempfile::tempdir().unwrap();
    let pc_dir = root.path().join("synced");
    let outside = root.path().join("outside");
    std::fs::create_dir_all(&pc_dir).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let victim = outside.join("victim.txt");
    std::fs::write(&victim, b"keep").unwrap();

    assert!(resolve_inside_pc_dir(&pc_dir, "nested/new.txt").is_ok());
    assert!(ensure_parent_dirs_inside_pc_dir(&pc_dir, "nested/new.txt").is_ok());
    assert!(pc_dir.join("nested").is_dir());
    assert!(resolve_inside_pc_dir(&pc_dir, "../outside/victim.txt").is_err());
    assert!(resolve_inside_pc_dir(&pc_dir, "").is_err());

    let link = pc_dir.join("sub");
    assert!(make_dir_link(&link, &outside), "creating test directory symlink/junction failed");
    assert!(resolve_inside_pc_dir(&pc_dir, "sub/victim.txt").is_err());
    assert!(resolve_inside_pc_dir(&pc_dir, "sub/new.txt").is_err());
    assert!(ensure_parent_dirs_inside_pc_dir(&pc_dir, "sub/deeper/new.txt").is_err());
    assert!(!outside.join("deeper").exists());
    assert_eq!(std::fs::read(&victim).unwrap(), b"keep");

    // Error-path cleanup must never delete files outside `pc_dir` through a dir symlink.
    let outside_part = outside.join(".victim.txt.nectarlink.part");
    std::fs::write(&outside_part, b"outside").unwrap();
    safe_remove_part(&pc_dir, "sub/victim.txt", &link.join(".victim.txt.nectarlink.part"));
    assert!(outside_part.exists());

    // File symlinks (live and dangling) are also rejected by resolve & settle_conflict_hashing.
    let file_link = pc_dir.join("linked.txt");
    let dangling_link = pc_dir.join("dangling.txt");
    if make_file_link(&file_link, &victim) {
        assert!(resolve_inside_pc_dir(&pc_dir, "linked.txt").is_err());
        let part = pc_dir.join(".linked.txt.nectarlink.part");
        std::fs::write(&part, b"phone").unwrap();
        let conflict_dst = pc_dir.join("linked (conflict-20260101-PC).txt");
        assert!(
            settle_conflict_hashing(&part, blake3::hash(b"phone"), &file_link, &conflict_dst, hash_file)
                .is_err()
        );
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
        if make_file_link(&dangling_link, &outside.join("missing.txt")) {
            assert!(resolve_inside_pc_dir(&pc_dir, "dangling.txt").is_err());
        }
    }
}

#[test]
fn skipped_symlinks_block_pulls_and_two_way_phone_deletions_without_tripping_threshold() {
    let root = tempfile::tempdir().unwrap();
    let pc_dir = root.path().join("synced");
    let outside = root.path().join("outside");
    std::fs::create_dir_all(&pc_dir).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(pc_dir.join("keep.txt"), b"ok").unwrap();
    let link = pc_dir.join("Docs");
    assert!(make_dir_link(&link, &outside), "creating test directory symlink/junction failed");

    let pc = list_pc_entries(&pc_dir, &IgnoreMatcher::default(), read_dir).unwrap();
    assert_eq!(pc.files.len(), 1);
    assert!(pc.hides(&sync_key("Docs/report.txt")));
    assert!(!pc.hides(&sync_key("Docs2/report.txt")));
    assert!(!pc.hides("keep.txt"));

    // More than MANY_REMOVALS (10) files under the skipped symlink must not trip
    // `too_many_removals` and cancel the genuine deletion of `gone.txt`.
    let mut phone_files = vec![entry("keep.txt", 2, 1000), entry("gone.txt", 5, 1000)];
    let mut last_synced = baseline([("keep.txt", 2, 1000), ("gone.txt", 5, 1000)]);
    for i in 0..12 {
        let rel = format!("Docs/file_{i}.txt");
        phone_files.push(entry(&rel, 10, 1000));
        last_synced.insert(sync_key(&rel), same(10, 1000));
    }
    let phone = listing(&phone_files);
    let records = hidden_records(&last_synced, &phone, &pc, false);
    let plan = plan_rule_removals(&rule(MODE_TWO_WAY, true), &phone, &pc, &records);
    assert_eq!(plan.from_phone, vec!["gone.txt".to_owned()]);

    let actions = filter_hidden_actions(
        vec![
            pull("Docs/report.txt"),
            pull("other.txt"),
            conflict("Docs/report.txt", "Docs/report (conflict-20260101-PC).txt"),
        ],
        &phone,
        &pc,
    );
    assert_eq!(actions, vec![pull("other.txt")]);
}

fn pats(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn ignore_matcher_handles_globs_directories_root_anchors_and_negation() {
    let matcher = IgnoreMatcher::new(
        &pats(&[
            "# Rime & general rules",
            "*.tmp",
            "!keep.tmp",
            "node_modules/",
            "/build",
            "out/**",
            "!out/keep.me",
            "*.userdb",
            "*.userdb.old*",
        ]),
        false,
    );

    // Globs and negation.
    assert!(matcher.is_ignored("scratch.tmp", false));
    assert!(matcher.is_ignored("sub/scratch.tmp", false));
    assert!(!matcher.is_ignored("keep.tmp", false));
    assert!(!matcher.is_ignored("sub/keep.tmp", false));

    // Directory-only rule matches directory and children, not a plain file with the same name.
    assert!(matcher.is_ignored("node_modules", true));
    assert!(!matcher.should_descend_dir("node_modules"));
    assert!(matcher.is_ignored("node_modules/pkg/index.js", false));
    assert!(matcher.is_ignored("sub/node_modules", true));
    assert!(!matcher.is_ignored("node_modules", false));

    // Root-anchored `/build` ignores root `build` (file or dir), not `sub/build`.
    assert!(matcher.is_ignored("build", true));
    assert!(!matcher.should_descend_dir("build"));
    assert!(matcher.is_ignored("build/default.yaml", false));
    assert!(!matcher.is_ignored("sub/build", true));
    assert!(matcher.should_descend_dir("sub/build"));
    assert!(!matcher.is_ignored("sub/build/default.yaml", false));

    // `out/**` lets `out` be entered so `!out/keep.me` can re-include a file inside it.
    assert!(matcher.should_descend_dir("out"));
    assert!(matcher.is_ignored("out/artifact.o", false));
    assert!(!matcher.is_ignored("out/keep.me", false));

    // Rime userdb example from #1489: live db ignored, exported `.userdb.txt` synced.
    assert!(matcher.is_ignored("luna_pinyin.userdb", true));
    assert!(matcher.is_ignored("luna_pinyin.userdb/LOCK", false));
    assert!(matcher.is_ignored("luna_pinyin.userdb.old.1", true));
    assert!(!matcher.is_ignored("luna_pinyin.userdb.txt", false));
    assert!(!matcher.is_ignored("default.custom.yaml", false));
}

#[test]
fn ignore_matcher_handles_dotfiles_default_explicit_opt_in_and_switch() {
    // Default: dotfiles and dot-directories are ignored.
    let default_matcher = IgnoreMatcher::new(&[], false);
    assert!(default_matcher.is_ignored(".env", false));
    assert!(default_matcher.is_ignored("sub/.env", false));
    assert!(default_matcher.is_ignored(".git", true));
    assert!(!default_matcher.should_descend_dir(".git"));
    assert!(default_matcher.is_ignored(".git/config", false));
    assert!(!default_matcher.is_ignored("notes.txt", false));

    // Default off, with explicit `!` opt-in for specific dotfiles and nested paths.
    let opt_in = IgnoreMatcher::new(
        &pats(&["!.env", "!/.editorconfig", "!.config/settings.json", "!.rime/", ".rime/*.tmp"]),
        false,
    );
    assert!(!opt_in.is_ignored(".env", false));
    assert!(!opt_in.is_ignored("sub/.env", false));
    assert!(opt_in.is_ignored(".secret", false));
    assert!(!opt_in.is_ignored(".editorconfig", false));
    assert!(opt_in.is_ignored("sub/.editorconfig", false));

    // `.config` is entered only because `!.config/settings.json` targets inside it;
    // `.git` is still pruned and `.config/other.txt` stays ignored.
    assert!(!opt_in.should_descend_dir(".git"));
    assert!(opt_in.should_descend_dir(".config"));
    assert!(!opt_in.is_ignored(".config/settings.json", false));
    assert!(opt_in.is_ignored(".config/other.txt", false));
    assert!(opt_in.is_ignored(".config/.hidden", false));

    // `!.rime/` opts in the whole dot-directory, while still honoring later excludes
    // and still skipping nested dotfiles inside it.
    assert!(opt_in.should_descend_dir(".rime"));
    assert!(!opt_in.is_ignored(".rime/default.yaml", false));
    assert!(opt_in.is_ignored(".rime/cache.tmp", false));
    assert!(opt_in.is_ignored(".rime/.local", false));

    // Switch ON: all dotfiles sync unless excluded by a pattern.
    let all_dots = IgnoreMatcher::new(&pats(&[".git/", "*.tmp"]), true);
    assert!(!all_dots.is_ignored(".env", false));
    assert!(!all_dots.is_ignored(".config/settings.json", false));
    assert!(all_dots.should_descend_dir(".config"));
    assert!(all_dots.is_ignored(".git", true));
    assert!(!all_dots.should_descend_dir(".git"));
    assert!(all_dots.is_ignored(".git/HEAD", false));
    assert!(all_dots.is_ignored(".scratch.tmp", false));

    // The phone's trash never syncs, even when a pattern asks for it. Only files are in it.
    for matcher in [&all_dots, &IgnoreMatcher::new(&pats(&["!.trashed-*"]), false)] {
        assert!(matcher.is_ignored(".trashed-1700000000-a.jpg", false));
        assert!(matcher.is_ignored("sub/.Trashed-1700000000-a.jpg", false));
        assert!(!matcher.is_ignored(".trashed-notes.txt", false));
    }
    assert!(!all_dots.is_ignored(".trashed-1700000000-folder", true));
    assert!(!all_dots.is_ignored(".trashed-1700000000-folder/a.jpg", false));
}

#[test]
fn ignore_patterns_dont_care_about_case_on_any_system() {
    let matcher = IgnoreMatcher::new(
        &pats(&["*.tmp", "build/", "!.env", "!.Config/App.ini", "*.txt", "!README.txt"]),
        false,
    );
    assert!(matcher.is_ignored("A.TMP", false));
    assert!(matcher.is_ignored("BUILD", true));
    assert!(matcher.is_ignored("Build/out.o", false));
    assert!(!matcher.is_ignored(".ENV", false));
    assert!(matcher.should_descend_dir(".config"));
    assert!(!matcher.is_ignored(".config/app.ini", false));

    // A file let back in by a pattern with capitals is copied like any other,
    // though it's looked up in lower case by then.
    let actions = vec![pull("README.txt"), pull("notes.txt"), pull(".Config/App.ini")];
    assert_eq!(
        filter_ignored_actions(actions, &IgnoredEntries::default(), &matcher),
        vec![pull("README.txt"), pull(".Config/App.ini")]
    );
}

#[test]
fn rule_json_backward_compatibility_and_pattern_parsing_validation() {
    // Older saved rules without ignorePatterns / includeDotfiles keep today's defaults.
    let legacy: FolderSyncRule = serde_json::from_str(
        r#"{"id":"r","phoneId":"p","phoneFolder":"Download","pcFolder":"d","mode":"two_way","enabled":true}"#,
    )
    .unwrap();
    assert!(legacy.ignore_patterns.is_empty());
    assert!(!legacy.include_dotfiles);
    let serialized = serde_json::to_string(&legacy).unwrap();
    assert!(!serialized.contains("ignorePatterns"));
    assert!(!serialized.contains("includeDotfiles"));

    let parsed = parse_ignore_patterns("build/\r\n\n  \n*.tmp\n!keep.tmp\n# comment\n");
    assert_eq!(parsed, pats(&["build/", "*.tmp", "!keep.tmp", "# comment"]));
    assert!(validate_ignore_patterns("build/\n*.tmp\n!keep.tmp\n# ok").is_none());
    let err = validate_ignore_patterns("build/\n[unclosed\n*.tmp");
    assert_eq!(err.map(|(line, _)| line), Some(2));
}

#[test]
fn pc_scan_and_fingerprint_apply_ignore_patterns_and_always_skip_internal_files() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("build")).unwrap();
    std::fs::create_dir_all(dir.path().join(".config")).unwrap();
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    std::fs::write(dir.path().join("keep.txt"), b"ok").unwrap();
    std::fs::write(dir.path().join("scratch.tmp"), b"tmp").unwrap();
    std::fs::write(dir.path().join("build/gen.bin"), b"gen").unwrap();
    std::fs::write(dir.path().join(".env"), b"env").unwrap();
    std::fs::write(dir.path().join(".config/settings.json"), b"{}").unwrap();
    std::fs::write(dir.path().join(".config/other.txt"), b"x").unwrap();
    std::fs::write(dir.path().join(".git/HEAD"), b"ref").unwrap();
    std::fs::write(dir.path().join(".keep.txt.nectarlink.part"), b"part").unwrap();
    std::fs::write(dir.path().join("keep (conflict-20261216-PC).txt"), b"c").unwrap();

    let matcher = IgnoreMatcher::new(&pats(&["build/", "*.tmp", "!.env", "!.config/settings.json"]), false);
    let paths: Vec<String> =
        read_pc_entries_filtered(dir.path(), &matcher).into_iter().map(|e| e.rel_path).collect();
    assert_eq!(paths, vec![".config/settings.json", ".env", "keep.txt"]);

    // Even with include_dotfiles = true, NectarLink temp and conflict files stay skipped.
    let all_dots = IgnoreMatcher::new(&pats(&[".git/"]), true);
    let paths: Vec<String> =
        read_pc_entries_filtered(dir.path(), &all_dots).into_iter().map(|e| e.rel_path).collect();
    assert_eq!(
        paths,
        vec![
            ".config/other.txt",
            ".config/settings.json",
            ".env",
            "build/gen.bin",
            "keep.txt",
            "scratch.tmp"
        ]
    );

    // Changing an ignored file does not change the poller fingerprint; changing an included dotfile does.
    let rule = FolderSyncRule {
        id: "r".into(),
        phone_id: DeviceId([6; 32]).to_string(),
        phone_folder: "Rime".into(),
        pc_folder: dir.path().to_string_lossy().into_owned(),
        mode: MODE_TWO_WAY.into(),
        enabled: true,
        remove_deleted: false,
        ignore_patterns: pats(&["build/", "*.tmp", "!.env"]),
        include_dotfiles: false,
    };
    let before = fingerprint_of(std::slice::from_ref(&rule));
    std::fs::write(dir.path().join("scratch.tmp"), b"changed ignored file").unwrap();
    std::fs::write(dir.path().join("build/gen.bin"), b"changed build output").unwrap();
    assert_eq!(fingerprint_of(std::slice::from_ref(&rule)), before, "ignored edits stay invisible");
    std::fs::write(dir.path().join(".env"), b"updated env").unwrap();
    assert_ne!(fingerprint_of(std::slice::from_ref(&rule)), before, "included dotfile edit wakes poller");
}

#[derive(Debug)]
struct TestStoragePlatform {
    storage: Option<nectarlink_core::FolderStorage>,
    /// Folders that can't be listed right now.
    locked: std::sync::Arc<Mutex<HashSet<String>>>,
    /// It's from before 0.1.8: asked for an empty folder, it deletes any.
    older: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The IDs of the storages that folders at the top are on, if it's not the phone's own.
    cards: std::sync::Arc<Mutex<HashMap<String, Option<String>>>>,
    /// Folders at the top whose card is pulled out once this many more files came to them.
    pulled: std::sync::Arc<Mutex<HashMap<String, usize>>>,
}

impl TestStoragePlatform {
    /// Whether the card `path` is on is out.
    fn is_out(&self, path: &str) -> bool {
        let top = path.split('/').next().unwrap_or(path);
        self.pulled.lock().unwrap().get(top) == Some(&0)
    }
}

impl nectarlink_core::Platform for TestStoragePlatform {
    fn storage_id(&self, path: &str) -> Option<String> {
        if self.older.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let top = path.split('/').next().unwrap_or(path);
        let card = self.cards.lock().unwrap().get(top).cloned();
        card.unwrap_or_else(|| Some("internal".into()))
    }
    fn storage_list(
        &self,
        path: &str,
    ) -> Result<Vec<nectarlink_core::StorageEntry>, nectarlink_core::StorageError> {
        if self.locked.lock().unwrap().contains(path) {
            return Err(nectarlink_core::StorageError::Failed("busy".into()));
        }
        if self.is_out(path) {
            return Err(nectarlink_core::StorageError::NotFound);
        }
        self.storage.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?.list(path)
    }
    fn storage_open_read(
        &self,
        path: &str,
    ) -> Result<nectarlink_core::StorageReadFile, nectarlink_core::StorageError> {
        if self.locked.lock().unwrap().contains(path) {
            return Err(nectarlink_core::StorageError::Failed("busy".into()));
        }
        self.storage.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?.open_read(path)
    }
    fn storage_write(
        &self,
        path: &str,
        staged: &Path,
        modified: Option<i64>,
    ) -> Result<nectarlink_core::StorageWriteDone, nectarlink_core::StorageError> {
        if self.locked.lock().unwrap().contains(path) {
            return Err(nectarlink_core::StorageError::Failed("busy".into()));
        }
        let top = path.split('/').next().unwrap_or(path).to_owned();
        if let Some(left) = self.pulled.lock().unwrap().get_mut(&top) {
            assert!(*left > 0, "a file was sent for a card that's out");
            *left -= 1;
        }
        self.storage.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?.write(path, staged, modified)
    }
    fn storage_mkdir(&self, path: &str) -> Result<(), nectarlink_core::StorageError> {
        if self.is_out(path) {
            return Err(nectarlink_core::StorageError::NotFound);
        }
        self.storage.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?.mkdir(path)
    }
    fn storage_rename(
        &self,
        from: &str,
        to: &str,
        replace: bool,
    ) -> Result<(), nectarlink_core::StorageError> {
        self.storage.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?.rename(from, to, replace)
    }
    /// As the phone app does with All files access (`PhoneStorage.kt`): a photo, video or
    /// song goes to Android's trash, which renames it in its folder. One that's in there
    /// already is deleted, and so is a folder with all it has. The listing shows both. As
    /// Android does, it gives one whose name is taken a number.
    fn storage_delete(&self, path: &str, confirmed: bool) -> Result<(), nectarlink_core::StorageError> {
        let storage = self.storage.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?;
        let (folder, name) = path.rsplit_once('/').map_or(("", path), |(folder, name)| (folder, name));
        let media = [".jpg", ".mp4", ".mp3"].iter().any(|ending| name.ends_with(ending));
        if media && !name.starts_with(".trashed-") && storage.open_read(path).is_ok() {
            let slash = if folder.is_empty() { "" } else { "/" };
            let (stem, ending) = name.rsplit_once('.').unwrap_or((name, ""));
            let named = |number: u32| match number {
                0 => format!("{folder}{slash}.trashed-1800000000-{name}"),
                _ => format!("{folder}{slash}.trashed-1800000000-{stem} ({number}).{ending}"),
            };
            let free = (0..100).map(named).find(|to| storage.open_read(to).is_err());
            return storage.rename(path, &free.expect("a free name"), false);
        }
        storage.delete(path, confirmed)
    }
    fn storage_remove_empty_folder(&self, path: &str) -> Result<(), nectarlink_core::StorageError> {
        if self.older.load(std::sync::atomic::Ordering::Relaxed) {
            return self.storage_delete(path, true);
        }
        self.storage.as_ref().ok_or(nectarlink_core::StorageError::Unsupported)?.remove_empty_folder(path)
    }
}

fn remove_file(path: &Path) -> Result<(), NotRecycled> {
    std::fs::remove_file(path).map_err(|e| NotRecycled::Failed(e.to_string()))
}

/// A pass of `rule` with the phone it names.
fn pass<'a>(node: &'a Node, rule: &'a FolderSyncRule, phone_folder: &'a str, pc_dir: &'a Path) -> Pass<'a> {
    Pass {
        node,
        peer: rule.phone_id.parse().unwrap(),
        rule,
        pc_dir,
        phone_folder,
        pc_hostname: "TESTPC",
        retry_failed: true,
        first_pass: false,
        doubtful: false,
        phone_away: false,
        pc_files: PcFiles { read_dir, remove: remove_file, free_space: |_| None },
    }
}

async fn wait_online_peer(events: &mut tokio::sync::broadcast::Receiver<NodeEvent>, peer: DeviceId) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(!left.is_zero(), "timed out waiting for peer to come online");
        if let Ok(Ok(NodeEvent::LinkChanged { device, link: LinkState::Online { .. } })) =
            tokio::time::timeout(left, events.recv()).await
            && device == peer
        {
            return;
        }
    }
}

/// A PC and a phone, paired and connected over real QUIC storage streams.
pub(crate) struct Two {
    pub(crate) pc: Node,
    pub(crate) phone: Node,
    pub(crate) phone_id: DeviceId,
    /// The PC's synced folder.
    pc_sync: tempfile::TempDir,
    /// The phone's shared storage.
    pub(crate) phone_root: tempfile::TempDir,
    /// Folders the phone can't list right now, and files it can't read or write.
    locked: std::sync::Arc<Mutex<HashSet<String>>>,
    /// The phone's app is from before 0.1.8.
    pub(crate) older: std::sync::Arc<std::sync::atomic::AtomicBool>,
    // Only the test with File Explorer changes them.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) cards: std::sync::Arc<Mutex<HashMap<String, Option<String>>>>,
    /// How many more files a folder at the top takes before its card is pulled out.
    pulled: std::sync::Arc<Mutex<HashMap<String, usize>>>,
    _state: [tempfile::TempDir; 2],
}

impl Two {
    pub(crate) async fn start() -> Self {
        nectarlink_core::stay_on_loopback();
        use nectarlink_core::{
            DeviceInfo, DeviceKind, FolderStorage, NodeConfig, PlainKeyProtector, STORAGE_READ, STORAGE_WRITE,
        };
        use std::sync::Arc;

        let state = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let phone_root = tempfile::tempdir().unwrap();
        let locked = Arc::new(Mutex::new(HashSet::new()));
        let older = Arc::default();
        let cards = Arc::default();
        let pulled = Arc::default();
        let make_info = |name: &str, kind: DeviceKind| DeviceInfo {
            name: name.into(),
            kind,
            os: if kind == DeviceKind::Phone { "android" } else { "windows" }.into(),
            os_ver: "test".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        };

        let mut pc_cfg = NodeConfig::new(state[0].path(), make_info("PC", DeviceKind::Desktop), "0.1.8-test");
        pc_cfg.lan_discovery = false;
        pc_cfg.away_mode = false;
        pc_cfg.key_protector = Some(Arc::new(PlainKeyProtector));
        let platform = TestStoragePlatform {
            storage: None,
            locked: Arc::default(),
            older: Arc::default(),
            cards: Arc::default(),
            pulled: Arc::default(),
        };
        let pc = Node::start(pc_cfg, Arc::new(platform)).await.unwrap();

        // Phone advertises only the existing storage capabilities (compatible with older peers).
        let mut phone_cfg =
            NodeConfig::new(state[1].path(), make_info("Phone", DeviceKind::Phone), "0.1.7-older");
        phone_cfg.lan_discovery = false;
        phone_cfg.away_mode = false;
        phone_cfg.key_protector = Some(Arc::new(PlainKeyProtector));
        phone_cfg.capabilities = vec![STORAGE_READ.into(), STORAGE_WRITE.into()];
        let platform = TestStoragePlatform {
            storage: Some(FolderStorage::new(phone_root.path())),
            locked: locked.clone(),
            older: Arc::clone(&older),
            cards: Arc::clone(&cards),
            pulled: Arc::clone(&pulled),
        };
        let phone = Node::start(phone_cfg, Arc::new(platform)).await.unwrap();

        let mut pc_events = pc.events();
        let mut phone_events = phone.events();
        let uri = pc.pairing_start_qr().await.unwrap();
        tokio::time::timeout(Duration::from_secs(20), phone.pairing_join(&uri.to_uri()))
            .await
            .unwrap()
            .unwrap();
        let (pc_id, phone_id) = (pc.device_id(), phone.device_id());
        wait_online_peer(&mut phone_events, pc_id).await;
        wait_online_peer(&mut pc_events, phone_id).await;
        phone.set_device_toggle(pc_id, "storage", true).unwrap();
        pc.set_device_toggle(phone_id, "storage", true).unwrap();

        let pc_sync = tempfile::tempdir().unwrap();
        Two { pc, phone, phone_id, pc_sync, phone_root, locked, older, cards, pulled, _state: state }
    }

    pub(crate) async fn stop(self) {
        self.pc.shutdown().await;
        self.phone.shutdown().await;
    }
}

mod passes;

/// End-to-end two-device sync over real QUIC storage streams: verifies
/// protocol compatibility with standard `storage.read`/`storage.write` peers,
/// ignored files are never sent either way, explicit dotfile opt-in works,
/// and a previously-synced file that becomes ignored is never deleted on
/// either side even when `remove_deleted` is enabled.
#[test]
fn only_a_sync_that_takes_a_while_shows_its_progress() {
    let (a_moment, a_while) = (Duration::from_millis(300), Duration::from_secs(5));
    assert!(!worth_showing(a_moment, 0), "one edited note");
    assert!(!worth_showing(a_moment, 40));
    assert!(worth_showing(a_while, 40));
    assert!(!worth_showing(a_while, 0), "it's done");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_device_folder_sync_skips_ignored_files_and_never_deletes_newly_ignored_files() {
    let two = Two::start().await;
    let (pc, phone_id, pc_sync) = (&two.pc, two.phone_id, &two.pc_sync);
    let phone_rime = two.phone_root.path().join("Rime");
    std::fs::create_dir_all(&phone_rime).unwrap();

    // Initial files on both sides (Rime scenario from #1489 + later-ignored temp file).
    std::fs::create_dir_all(pc_sync.path().join("build")).unwrap();
    std::fs::create_dir_all(pc_sync.path().join("luna.userdb")).unwrap();
    std::fs::write(pc_sync.path().join("default.custom.yaml"), b"pc scheme").unwrap();
    std::fs::write(pc_sync.path().join("luna.userdb.txt"), b"snapshot").unwrap();
    std::fs::write(pc_sync.path().join("build/compiled.bin"), b"pc build").unwrap();
    std::fs::write(pc_sync.path().join("luna.userdb/LOCK"), b"pc lock").unwrap();
    std::fs::write(pc_sync.path().join(".rime.yaml"), b"opted-in dotfile").unwrap();
    std::fs::write(pc_sync.path().join(".secret"), b"pc secret").unwrap();
    std::fs::write(pc_sync.path().join("will_ignore_untouched.tmp"), b"synced first").unwrap();
    std::fs::write(pc_sync.path().join("will_ignore_edited.tmp"), b"before edit").unwrap();

    std::fs::create_dir_all(phone_rime.join("build")).unwrap();
    std::fs::write(phone_rime.join("phone_phrases.txt"), b"phone phrases").unwrap();
    std::fs::write(phone_rime.join("build/phone.bin"), b"phone build").unwrap();
    std::fs::write(phone_rime.join("phone.userdb.old.1"), b"old db").unwrap();
    std::fs::write(phone_rime.join(".phone_hidden"), b"phone dot").unwrap();

    let mut rule = FolderSyncRule {
        id: "rime".into(),
        phone_id: phone_id.to_string(),
        phone_folder: "Rime".into(),
        pc_folder: pc_sync.path().to_string_lossy().into_owned(),
        mode: MODE_TWO_WAY.into(),
        enabled: true,
        remove_deleted: true,
        ignore_patterns: pats(&["/build", "*.userdb", "*.userdb.old*", "!.rime.yaml"]),
        include_dotfiles: false,
    };

    // Pass 1: syncs eligible files and explicit dotfile, skips ignored and other dotfiles.
    let started = std::time::Instant::now();
    let (report, baseline, _) = sync_rule_pass(
        &pass(pc, &rule, "Rime", pc_sync.path()),
        Baseline::new(),
        |_| async { true },
        |_| GoOn::Yes,
        // A few small files are over before anybody needs a notification.
        |_, _, _| assert!(started.elapsed() >= Duration::from_secs(5), "a quick pass says nothing"),
    )
    .await;
    let baseline = baseline.expect("pass 1 completes");
    assert_eq!(report.failed, 0);
    assert_eq!(report.copied, 6, "4 pc->phone + .rime.yaml + 1 phone->pc");

    // Regular files and explicit dotfile synced both ways.
    assert_eq!(std::fs::read(phone_rime.join("default.custom.yaml")).unwrap(), b"pc scheme");
    assert_eq!(std::fs::read(phone_rime.join("luna.userdb.txt")).unwrap(), b"snapshot");
    assert_eq!(std::fs::read(phone_rime.join(".rime.yaml")).unwrap(), b"opted-in dotfile");
    assert_eq!(std::fs::read(phone_rime.join("will_ignore_untouched.tmp")).unwrap(), b"synced first");
    assert_eq!(std::fs::read(phone_rime.join("will_ignore_edited.tmp")).unwrap(), b"before edit");
    assert_eq!(std::fs::read(pc_sync.path().join("phone_phrases.txt")).unwrap(), b"phone phrases");

    // Ignored files and non-opted-in dotfiles were never sent either way.
    assert!(!phone_rime.join("build/compiled.bin").exists());
    assert!(!phone_rime.join("luna.userdb/LOCK").exists());
    assert!(!phone_rime.join(".secret").exists());
    assert!(!pc_sync.path().join("build/phone.bin").exists());
    assert!(!pc_sync.path().join("phone.userdb.old.1").exists());
    assert!(!pc_sync.path().join(".phone_hidden").exists());

    // Pass 2: `*.tmp` is added to ignore_patterns while `remove_deleted` is true.
    // - `will_ignore_untouched.tmp` is deleted on the PC and left unchanged on the phone:
    //   it must NOT be deleted on the phone (stays untouched, stops syncing).
    // - `will_ignore_edited.tmp` is edited on the phone:
    //   its edit must NOT be pulled to the PC.
    rule.ignore_patterns.push("*.tmp".into());
    std::fs::remove_file(pc_sync.path().join("will_ignore_untouched.tmp")).unwrap();
    std::fs::write(phone_rime.join("will_ignore_edited.tmp"), b"edited on phone after ignore").unwrap();

    let (report2, baseline2, _) = sync_rule_pass(
        &pass(pc, &rule, "Rime", pc_sync.path()),
        baseline,
        |_| async { true },
        |_| GoOn::Yes,
        |_, _, _| {},
    )
    .await;
    let baseline2 = baseline2.expect("pass 2 completes");
    assert_eq!(report2.copied, 0);
    assert_eq!(report2.removed, 0);
    assert_eq!(report2.failed, 0);
    assert_eq!(
        std::fs::read(phone_rime.join("will_ignore_untouched.tmp")).unwrap(),
        b"synced first",
        "newly-ignored file is never deleted on the other device"
    );
    assert!(!pc_sync.path().join("will_ignore_untouched.tmp").exists());
    assert_eq!(
        std::fs::read(pc_sync.path().join("will_ignore_edited.tmp")).unwrap(),
        b"before edit",
        "newly-ignored file stops syncing edits"
    );
    assert!(!baseline2.contains_key("will_ignore_untouched.tmp"), "dropped from baseline once ignored");
    assert!(!baseline2.contains_key("will_ignore_edited.tmp"), "dropped from baseline once ignored");

    // Pass 3: turning `include_dotfiles` on syncs remaining dotfiles both ways.
    rule.include_dotfiles = true;
    let (report3, _, _) = sync_rule_pass(
        &pass(pc, &rule, "Rime", pc_sync.path()),
        baseline2,
        |_| async { true },
        |_| GoOn::Yes,
        |_, _, _| {},
    )
    .await;
    assert_eq!(report3.failed, 0);
    assert_eq!(std::fs::read(phone_rime.join(".secret")).unwrap(), b"pc secret");
    assert_eq!(std::fs::read(pc_sync.path().join(".phone_hidden")).unwrap(), b"phone dot");

    two.stop().await;
}
