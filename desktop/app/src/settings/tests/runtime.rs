// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn pins_keep_their_order_and_unpin_cleanly() {
    let _store = ScopedStore::new();
    set_pinned_apps_all(std::collections::HashMap::new());
    set_app_pinned("phone", "com.a", true);
    set_app_pinned("phone", "com.b", true);
    set_app_pinned("phone", "com.a", true);
    assert_eq!(pinned_apps("phone"), ["com.b", "com.a"]);
    set_app_pinned("phone", "com.b", false);
    set_app_pinned("phone", "com.a", false);
    assert!(pinned_apps("phone").is_empty());
    assert!(!pinned_apps_all().contains_key("phone"));
    for i in 0..MAX_PINNED_APPS + 5 {
        set_app_pinned("phone", &format!("com.p{i}"), true);
    }
    assert_eq!(pinned_apps("phone").len(), MAX_PINNED_APPS);
    set_pinned_apps_all(std::collections::HashMap::new());
}

#[test]
fn a_pinned_app_moves_to_anothers_place() {
    let _store = ScopedStore::new();
    let pins: Vec<String> = ["a", "b", "c", "d"].map(String::from).into();
    set_pinned_apps_all([("phone".into(), pins.clone()), ("other".into(), pins.clone())].into());
    // Forward: after the one it's dropped on. Back: before it.
    assert!(move_pinned_app("phone", "a", "c"));
    assert_eq!(pinned_apps("phone"), ["b", "c", "a", "d"]);
    assert!(move_pinned_app("phone", "d", "b"));
    assert_eq!(pinned_apps("phone"), ["d", "b", "c", "a"]);
    // Nothing to do, or something that isn't pinned there.
    assert!(!move_pinned_app("phone", "b", "b"));
    assert!(!move_pinned_app("phone", "b", "gone"));
    assert!(!move_pinned_app("phone", "gone", "b"));
    assert!(!move_pinned_app("unknown", "a", "b"));
    assert!(!pinned_apps_all().contains_key("unknown"));
    assert_eq!(pinned_apps("phone"), ["d", "b", "c", "a"]);
    assert_eq!(pinned_apps("other"), pins, "each phone has its own order");
    // A new pin goes last.
    set_app_pinned("phone", "e", true);
    assert_eq!(pinned_apps("phone"), ["d", "b", "c", "a", "e"]);
}

#[test]
fn pinning_on_every_phone_joins_the_pins_and_leaves_each_phone_its_own() {
    let _store = ScopedStore::new();
    let keys = |list: &[&str]| -> Vec<String> { list.iter().map(|k| (*k).to_owned()).collect() };
    let paired = keys(&["tablet", "phone", "bare"]);
    set_pinned_apps_all(
        [
            ("phone".into(), keys(&["com.a", "com.b"])),
            ("tablet".into(), keys(&["com.c", "com.a"])),
            ("gone".into(), keys(&["com.old"])),
        ]
        .into(),
    );
    assert_eq!(shared_pinned_apps(), None, "each phone on its own unless asked");
    // On: joined in the phones' order, without one that's no longer paired.
    set_pin_apps_everywhere(&paired, true);
    for device in ["phone", "tablet", "bare", "paired-later"] {
        assert_eq!(pinned_apps(device), ["com.c", "com.a", "com.b"], "{device}");
    }
    // Pinning, moving and unpinning reach every phone, whichever it's done on.
    set_app_pinned("bare", "com.d", true);
    assert!(move_pinned_app("paired-later", "com.d", "com.c"));
    set_app_pinned("tablet", "com.a", false);
    for device in ["phone", "tablet", "bare"] {
        assert_eq!(pinned_apps(device), ["com.d", "com.c", "com.b"], "{device}");
    }
    // On again changes nothing.
    set_pin_apps_everywhere(&paired, true);
    assert_eq!(pinned_apps("phone"), ["com.d", "com.c", "com.b"]);
    // Off: every phone keeps its pins, and goes its own way.
    set_pin_apps_everywhere(&paired, false);
    assert_eq!(shared_pinned_apps(), None);
    for device in ["phone", "tablet", "bare", "gone"] {
        assert_eq!(pinned_apps(device), ["com.d", "com.c", "com.b"], "{device}");
    }
    assert!(move_pinned_app("phone", "com.b", "com.d"));
    set_app_pinned("tablet", "com.c", false);
    assert_eq!(pinned_apps("phone"), ["com.b", "com.d", "com.c"]);
    assert_eq!(pinned_apps("tablet"), ["com.d", "com.b"]);
    assert_eq!(pinned_apps("bare"), ["com.d", "com.c", "com.b"]);
    // Off again leaves them alone.
    set_pin_apps_everywhere(&paired, false);
    assert_eq!(pinned_apps("tablet"), ["com.d", "com.b"]);
}

#[test]
fn pinning_on_every_phone_starts_and_ends_empty_too() {
    let _store = ScopedStore::new();
    set_pinned_apps_all(std::collections::HashMap::new());
    set_pin_apps_everywhere(&["phone".to_owned()], true);
    assert_eq!(shared_pinned_apps(), Some(Vec::new()), "on, with nothing pinned yet");
    set_app_pinned("phone", "com.a", true);
    set_app_pinned("phone", "com.a", false);
    set_pin_apps_everywhere(&["phone".to_owned()], false);
    assert!(pinned_apps_all().is_empty(), "a phone with none is left out");
}

#[test]
fn hidden_apps_are_kept_for_each_phone_and_shown_again_cleanly() {
    let _store = ScopedStore::new();
    set_hidden_apps_all(std::collections::HashMap::new());
    set_app_hidden("phone", "com.a", true);
    set_app_hidden("phone", "com.a", true);
    set_app_hidden("phone", "com.b.10", true);
    set_app_hidden("tablet", "com.a", true);
    assert_eq!(hidden_apps("phone"), ["com.a", "com.b.10"]);
    assert_eq!(hidden_apps("tablet"), ["com.a"]);
    set_app_hidden("phone", "", true);
    set_app_hidden("", "com.c", true);
    assert_eq!(hidden_apps("phone").len(), 2, "no blank key or phone");
    set_app_hidden("phone", "com.a", false);
    set_app_hidden("phone", "com.b.10", false);
    assert!(!hidden_apps_all().contains_key("phone"), "a phone with none is left out");
    assert_eq!(hidden_apps("tablet"), ["com.a"]);
    set_hidden_apps_all(std::collections::HashMap::new());
}

#[test]
fn hiding_on_every_phone_joins_the_lists_and_leaves_each_phone_its_own() {
    let _store = ScopedStore::new();
    let keys = |list: &[&str]| -> Vec<String> { list.iter().map(|k| (*k).to_owned()).collect() };
    let paired = keys(&["phone", "tablet"]);
    set_hidden_apps_all(
        [
            ("phone".into(), keys(&["com.a", "com.b.10"])),
            ("tablet".into(), keys(&["com.c", "com.a"])),
            ("gone".into(), keys(&["com.old"])),
        ]
        .into(),
    );
    assert_eq!(shared_hidden_apps(), None, "each phone on its own unless asked");
    // On: joined, without the list of a phone that's no longer paired.
    set_hide_apps_everywhere(&paired, true);
    for device in ["phone", "tablet", "paired-later"] {
        assert_eq!(hidden_apps(device), ["com.a", "com.b.10", "com.c"], "{device}");
    }
    // Hiding and showing reach every phone. A work profile's copy is its own app.
    set_app_hidden("tablet", "com.d", true);
    set_app_hidden("tablet", "com.d", true);
    set_app_hidden("phone", "com.a", false);
    set_app_hidden("phone", "com.b", true);
    assert_eq!(hidden_apps("phone"), ["com.b.10", "com.c", "com.d", "com.b"]);
    assert_eq!(hidden_apps("tablet"), hidden_apps("phone"));
    // On again changes nothing.
    set_hide_apps_everywhere(&paired, true);
    assert_eq!(hidden_apps("phone").len(), 4);
    // Off: every phone keeps what it hides now, and goes its own way.
    set_hide_apps_everywhere(&paired, false);
    assert_eq!(shared_hidden_apps(), None);
    for device in ["phone", "tablet", "gone"] {
        assert_eq!(hidden_apps(device), ["com.b.10", "com.c", "com.d", "com.b"], "{device}");
    }
    set_app_hidden("phone", "com.c", false);
    assert_eq!(hidden_apps("tablet").len(), 4);
    // Off again leaves the lists alone.
    set_hide_apps_everywhere(&paired, false);
    assert_eq!(hidden_apps("phone").len(), 3);
}

#[test]
fn hiding_on_every_phone_starts_and_ends_empty_too() {
    let _store = ScopedStore::new();
    set_hidden_apps_all(std::collections::HashMap::new());
    set_hide_apps_everywhere(&["phone".to_owned()], true);
    assert_eq!(shared_hidden_apps(), Some(Vec::new()), "on, with nothing hidden yet");
    set_app_hidden("phone", "com.a", true);
    set_app_hidden("phone", "com.a", false);
    set_hide_apps_everywhere(&["phone".to_owned()], false);
    assert!(hidden_apps_all().is_empty(), "a phone with none is left out");
}

#[test]
fn turned_off_apps_show_unless_left_out_for_that_phone() {
    let _store = ScopedStore::new();
    set_apps_hide_off_phones(Vec::new());
    assert!(!apps_hide_off("phone"), "shown by default, as they always were");
    set_apps_hide_off("phone", true);
    set_apps_hide_off("phone", true);
    assert!(apps_hide_off("phone"));
    assert!(!apps_hide_off("tablet"));
    assert_eq!(apps_hide_off_phones(), ["phone"]);
    set_apps_hide_off("phone", false);
    assert!(apps_hide_off_phones().is_empty());
}

fn group(id: &str, device: &str, name: &str, apps: &[&str]) -> AppGroup {
    AppGroup {
        id: id.into(),
        device: device.into(),
        name: name.into(),
        apps: apps.iter().map(|a| (*a).to_owned()).collect(),
    }
}

#[test]
fn app_groups_are_kept_whole_or_not_at_all() {
    let many: Vec<String> = (0..MAX_GROUP_APPS + 3).map(|n| format!("com.example.a{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let kept = normalize_app_groups(vec![
        group("a", "phone", "  Updates\n", &["com.a", "com.a", "not a key", "com.b.10"]),
        group("a", "phone", "Twice", &["com.a"]),
        group("b", "phone", " ", &["com.a"]),
        group("c", "phone", "Empty", &[]),
        group("d", "", "Nobody's", &["com.a"]),
        group("not/an/id", "phone", "Odd", &["com.a"]),
        group("e", "phone", "Many", &many),
    ]);
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0], group("a", "phone", "Updates", &["com.a", "com.b.10"]));
    assert_eq!(kept[1].apps.len(), MAX_GROUP_APPS, "as many as the phone opens");
}

#[test]
fn an_app_group_follows_its_phone() {
    let mut settings = Settings {
        app_groups: vec![group("a", "old", "Updates", &["com.a"]), group("b", "tablet", "Work", &["com.b"])],
        ..Settings::default()
    };
    assert!(settings.move_device("old", "new"));
    assert_eq!(settings.app_groups[0].device, "new", "paired again");
    assert_eq!(settings.app_groups[1].device, "tablet");
}

#[test]
fn hidden_apps_are_tidied_when_read() {
    let hidden = std::collections::HashMap::from([
        (
            "phone".to_owned(),
            vec!["com.a".to_owned(), " ".to_owned(), "com.a".to_owned(), "com.b".to_owned()],
        ),
        ("".to_owned(), vec!["com.c".to_owned()]),
        ("tablet".to_owned(), vec![String::new()]),
    ]);
    let settings = Settings {
        hidden_apps: hidden,
        shared_hidden_apps: Some(vec!["com.a".into(), String::new(), "com.a".into()]),
        shared_pinned_apps: Some(vec!["com.b".into(), " ".into(), "com.a".into(), "com.b".into()]),
        apps_hide_off: vec!["phone".into(), "".into(), "phone".into()],
        ..Settings::default()
    }
    .sanitized();
    assert_eq!(
        settings.hidden_apps,
        std::collections::HashMap::from([("phone".to_owned(), vec!["com.a".to_owned(), "com.b".to_owned()])])
    );
    assert_eq!(settings.shared_hidden_apps, Some(vec!["com.a".to_owned()]));
    assert_eq!(settings.shared_pinned_apps, Some(vec!["com.b".to_owned(), "com.a".to_owned()]));
    assert_eq!(settings.apps_hide_off, ["phone"]);
}

#[test]
fn keep_screen_off_adds_and_removes_a_phone_once() {
    let on = with_keep_screen_off(vec!["a".into()], "b", true);
    assert_eq!(on, ["a", "b"]);
    assert_eq!(with_keep_screen_off(on.clone(), "b", true), ["a", "b"]);
    assert_eq!(with_keep_screen_off(on, "a", false), ["b"]);
}

#[test]
fn pinning_to_the_sidebar_appends_once_up_to_the_cap() {
    let list = with_rail_pinned(Vec::new(), "aaa", true);
    let list = with_rail_pinned(list, "bbb", true);
    assert_eq!(list, ["aaa", "bbb"]);
    assert_eq!(with_rail_pinned(list.clone(), "aaa", true), ["aaa", "bbb"], "no duplicates");
    assert_eq!(with_rail_pinned(list.clone(), "aaa", false), ["bbb"]);
    assert_eq!(with_rail_pinned(list.clone(), "zzz", false), ["aaa", "bbb"], "unknown IDs change nothing");
    assert_eq!(with_rail_pinned(list.clone(), "", true), ["aaa", "bbb"], "not a device ID");
    assert_eq!(with_rail_pinned(list, "a/b", true), ["aaa", "bbb"], "not a device ID");

    let mut full = Vec::new();
    for i in 0..MAX_RAIL_DEVICES + 3 {
        full = with_rail_pinned(full, &format!("dev{i}"), true);
    }
    assert_eq!(full.len(), MAX_RAIL_DEVICES);
    assert_eq!(full.last().map(String::as_str), Some(format!("dev{}", MAX_RAIL_DEVICES - 1).as_str()));
}

#[test]
fn moving_a_pinned_device_keeps_it_inside_the_list() {
    let list = || vec!["a".to_owned(), "b".to_owned(), "c".to_owned(), "d".to_owned()];
    assert_eq!(with_rail_moved(list(), "c", 0), ["c", "a", "b", "d"]);
    assert_eq!(with_rail_moved(list(), "a", 3), ["b", "c", "d", "a"]);
    assert_eq!(with_rail_moved(list(), "a", 1), ["b", "a", "c", "d"]);
    assert_eq!(with_rail_moved(list(), "b", 99), ["a", "c", "d", "b"], "past the end goes last");
    assert_eq!(with_rail_moved(list(), "b", 1), list(), "same place");
    assert_eq!(with_rail_moved(list(), "x", 0), list(), "not pinned");
}

#[test]
fn unpaired_devices_drop_out_only_once_the_device_list_is_known() {
    let list = vec!["a".to_owned(), "gone".to_owned(), "b".to_owned()];
    let paired = ["b".to_owned(), "a".to_owned()];
    assert_eq!(rail_devices_among(list.clone(), &paired), ["a", "b"], "the user's order stays");
    assert_eq!(rail_devices_among(list.clone(), &[]), list, "nothing loaded yet: nothing dropped");
}

#[test]
fn the_pinned_list_is_cleaned_up_when_read() {
    let mut raw =
        vec![" abc ".to_owned(), "abc".to_owned(), String::new(), "../x".to_owned(), "x".repeat(65)];
    raw.extend((0..MAX_RAIL_DEVICES + 2).map(|i| format!("dev{i}")));
    let kept = normalize_rail_devices(raw);
    assert_eq!(kept.len(), MAX_RAIL_DEVICES);
    assert_eq!(kept[0], "abc");
    assert_eq!(kept[1], "dev0");

    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), r#"{ "railDevices": ["b", "a", "b", "", "no spaces"] }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).rail_devices, ["b", "a"]);
    fs::write(dir.path().join(FILE_NAME), r#"{ "theme": "bloom" }"#).unwrap();
    assert!(Settings::load(dir.path()).rail_devices.is_empty(), "a file from before #873 pins nothing");

    Settings::default().save(dir.path()).unwrap();
    let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(!text.contains("railDevices"), "nothing pinned leaves it out of the file");
    let pinned = Settings { rail_devices: vec!["b".into(), "a".into()], ..Settings::default() };
    pinned.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).rail_devices, ["b", "a"], "order kept");
}

#[test]
fn rail_pages_order_is_normalized_moved_and_persisted() {
    assert_eq!(effective_rail_pages(&[]), DEFAULT_RAIL_PAGES);
    assert!(is_default_rail_pages(&[]));
    assert!(normalize_rail_pages(DEFAULT_RAIL_PAGES.iter().map(|s| (*s).to_owned()).collect()).is_empty());

    // Unknown, duplicate, and pinned keys are stripped; missing defaults append in order.
    let cleaned = normalize_rail_pages(vec![
        "home".into(),
        "Photos".into(),
        "photos".into(),
        "bogus".into(),
        "settings".into(),
        "messages".into(),
    ]);
    assert_eq!(cleaned, ["photos", "messages", "notifications", "calls", "apps", "deck", "guide", "adb"]);

    // Moving a movable page reorders; moving it back restores default (empty).
    let moved = with_rail_page_moved(Vec::new(), "photos", 0);
    assert_eq!(moved, ["photos", "notifications", "messages", "calls", "apps", "deck", "guide", "adb"]);
    assert!(!is_default_rail_pages(&moved));
    let back = with_rail_page_moved(moved.clone(), "photos", 3);
    assert!(back.is_empty(), "moving back to default stores empty");

    // Pinned or unknown pages do not move.
    assert_eq!(with_rail_page_moved(moved.clone(), "home", 4), moved);
    assert_eq!(with_rail_page_moved(moved.clone(), "settings", 0), moved);
    assert_eq!(with_rail_page_moved(moved.clone(), "unknown", 2), moved);

    // Disk round-trip: default omits the key, custom order persists.
    let dir = tempfile::tempdir().unwrap();
    Settings::default().save(dir.path()).unwrap();
    let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(!text.contains("railPages"), "default order stays out of the file");

    let custom = Settings { rail_pages: moved.clone(), ..Settings::default() };
    custom.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).rail_pages, moved, "custom order survives restart");

    // Hand-edited partial list on disk fills in the rest without losing the user's order.
    fs::write(dir.path().join(FILE_NAME), r#"{ "railPages": ["deck", "home", "calls", "deck"] }"#).unwrap();
    assert_eq!(
        Settings::load(dir.path()).rail_pages,
        ["deck", "calls", "notifications", "messages", "photos", "apps", "guide", "adb"]
    );
}

#[test]
fn sidebar_pages_hide_and_show_but_home_and_settings_stay() {
    assert!(normalize_hidden_rail_pages(&[]).is_empty());
    // Known movable keys only, each once, in the default order.
    let cleaned = normalize_hidden_rail_pages(&[
        "guide".into(),
        "Home".into(),
        "settings".into(),
        "bogus".into(),
        " Photos ".into(),
        "guide".into(),
    ]);
    assert_eq!(cleaned, ["photos", "guide"]);

    let hidden = with_rail_page_hidden(&[], "deck", true);
    assert_eq!(hidden, ["deck"]);
    let hidden = with_rail_page_hidden(&hidden, "messages", true);
    assert_eq!(hidden, ["messages", "deck"]);
    assert_eq!(with_rail_page_hidden(&hidden, "messages", true), hidden, "hiding twice keeps one");
    assert_eq!(with_rail_page_hidden(&hidden, "deck", false), ["messages"]);
    assert_eq!(with_rail_page_hidden(&hidden, "home", true), hidden, "Home can't be hidden");
    assert_eq!(with_rail_page_hidden(&hidden, "settings", true), hidden, "Settings can't be hidden");
    assert_eq!(with_rail_page_hidden(&hidden, "bogus", true), hidden);

    // On disk: nothing hidden stays out of the file; a hidden page survives a restart.
    let dir = tempfile::tempdir().unwrap();
    Settings::default().save(dir.path()).unwrap();
    let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(!text.contains("hiddenRailPages"), "no hidden pages stays out of the file");
    Settings { hidden_rail_pages: vec!["apps".into()], ..Settings::default() }.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).hidden_rail_pages, ["apps"]);
    fs::write(dir.path().join(FILE_NAME), r#"{ "hiddenRailPages": ["settings", "guide", "home"] }"#).unwrap();
    assert_eq!(
        Settings::load(dir.path()).hidden_rail_pages,
        ["guide"],
        "a hand-edited file can't hide Settings"
    );
}

#[test]
fn the_shelf_device_is_kept_only_when_it_can_be_a_device_id() {
    assert_eq!(normalize_shelf_device(Some(" abc ".into())), Some("abc".into()));
    assert_eq!(normalize_shelf_device(Some(String::new())), None);
    assert_eq!(normalize_shelf_device(Some("../x".into())), None);
    assert_eq!(normalize_shelf_device(Some("x".repeat(65))), None);
    assert_eq!(normalize_shelf_device(None), None);

    let dir = tempfile::tempdir().unwrap();
    Settings::default().save(dir.path()).unwrap();
    let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(!text.contains("shelfDevice"), "none picked leaves it out of the file");
    assert_eq!(Settings::load(dir.path()).shelf_device, None, "a file from before #1167 picks none");

    fs::write(dir.path().join(FILE_NAME), r#"{ "shelfDevice": "no spaces" }"#).unwrap();
    assert_eq!(Settings::load(dir.path()).shelf_device, None);
    let picked = Settings { shelf_device: Some("abc".into()), ..Settings::default() };
    picked.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).shelf_device, Some("abc".into()));
}

#[test]
fn received_files_go_to_the_default_until_a_folder_is_chosen() {
    let default = PathBuf::from("Downloads").join("Nectarlink");
    assert_eq!(pick_received_folder(None, default.clone()), (default.clone(), false));
    assert_eq!(
        pick_received_folder(Some(Path::new("")), default.clone()),
        (default, false),
        "an empty path is no choice"
    );
}

#[test]
fn received_files_go_to_the_chosen_folder_while_it_takes_files() {
    let dir = tempfile::tempdir().unwrap();
    let default = dir.path().join("default");
    let (picked, passed_over) = pick_received_folder(Some(dir.path()), default);
    assert_eq!(picked, dir.path());
    assert!(!passed_over);
    let left: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
    assert!(left.is_empty(), "the check leaves nothing behind");
}

#[test]
fn a_missing_or_unusable_folder_falls_back_to_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let default = dir.path().join("default");
    let missing = dir.path().join("unplugged drive");
    assert_eq!(pick_received_folder(Some(&missing), default.clone()), (default.clone(), true));

    let file = dir.path().join("notes.txt");
    fs::write(&file, b"not a folder").unwrap();
    assert_eq!(pick_received_folder(Some(&file), default.clone()), (default.clone(), true));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = dir.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
        // Root writes anywhere; the check only means something for others.
        if fs::write(locked.join("probe"), b"").is_err() {
            assert_eq!(pick_received_folder(Some(&locked), default.clone()), (default, true));
        }
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn the_received_folder_is_kept_only_when_chosen() {
    let chosen: Settings = serde_json::from_str(r#"{ "receivedFolder": "D:\\Phone" }"#).unwrap();
    assert_eq!(chosen.received_folder, Some(PathBuf::from(r"D:\Phone")));
    let json = serde_json::to_string(&Settings::default()).unwrap();
    assert!(!json.contains("receivedFolder"), "the default isn't written");
    assert_eq!(serde_json::from_str::<Settings>("{}").unwrap().received_folder, None);
}

/// Sets every runtime value that has no side effect outside this module
/// from `s`, as [`Settings::apply_runtime`] does.
fn set_runtime_values(s: &Settings) {
    set_tray_left_click(&s.tray_left_click);
    set_tray_double_click(&s.tray_double_click);
    set_tray_middle_click(&s.tray_middle_click);
    set_tray_middle_double_click(&s.tray_middle_double_click);
    set_media_tray_left_click(&s.media_tray_left_click);
    set_media_tray_double_click(&s.media_tray_double_click);
    set_media_tray_middle_click(&s.media_tray_middle_click);
    set_media_tray_middle_double_click(&s.media_tray_middle_double_click);
    set_media_tray_wheel(&s.media_tray_wheel);
    set_skip_seconds(s.skip_seconds);
    set_clipboard_auto_copy_received_files(s.clipboard_auto_copy_received_files);
    set_open_shared_files(s.open_shared_files);
    set_enter_sends(s.enter_sends);
    set_sync_wifi_only(s.sync_wifi_only);
    set_sync_passwords(s.sync_passwords);
    set_smaller_copied_photo_png(s.smaller_copied_photo_png);
    set_clipboard_exclusion_lists(
        s.clipboard_excluded_apps.clone(),
        s.clipboard_history_excluded_apps.clone(),
    );
    set_keep_popups_paused(s.keep_popups_paused);
    set_usb_debugging(s.usb_debugging);
    set_adb_commands(s.adb_commands);
    set_adb_saved_commands(s.adb_saved_commands.clone());
    set_notification_badge_all(s.notification_badge_all);
    set_mirror_quality(&s.mirror_quality);
    set_pc_screen_quality(s.pc_screen_resolution, s.pc_screen_fps);
    set_extra_monitor_follows(s.extra_monitor_follows);
    set_obs_settings(s.obs_port, s.obs_password.clone());
    set_nectar_island(s.nectar_island);
    set_nectar_island_calls(s.nectar_island_calls);
    set_menu_bar_status(s.menu_bar_status);
    set_pc_audio_phones(s.pc_audio_phones.clone());
    set_share_pc_storage(s.share_pc_storage);
    set_battery_full_threshold(s.battery_full_threshold);
    set_battery_low_threshold(s.battery_low_threshold);
    set_phone_sound_buffer_ms(s.phone_sound_buffer_ms);
    set_keep_screen_off_phones(s.keep_screen_off.clone());
    set_own_name(s.own_name.clone());
    set_device_nicknames(s.device_nicknames.clone());
    set_home_layouts_all(s.home_layouts.clone());
    set_rail_devices(s.rail_devices.clone());
    set_rail_pages(s.rail_pages.clone());
    set_hidden_rail_pages(&s.hidden_rail_pages);
    set_shelf_device(s.shelf_device.clone());
    set_window_geometry(
        s.window_screen.clone(),
        s.window_x,
        s.window_y,
        s.window_width,
        s.window_height,
        s.window_maximized,
    );
    set_ring_sound(s.ring_sound.clone());
    set_clear_photo_thumbnails_on_disconnect(s.clear_photo_thumbnails_on_disconnect);
    set_iphone_photos_as_jpeg(s.iphone_photos_as_jpeg);
}

/// Every runtime value [`set_runtime_values`] sets reads back as `s` has it.
fn assert_runtime_values(s: &Settings) {
    let click = |key: &str| TrayClickAction::parse(key).unwrap();
    assert_eq!(tray_left_click(), click(&s.tray_left_click));
    assert_eq!(tray_double_click(), click(&s.tray_double_click));
    assert_eq!(tray_middle_click(), click(&s.tray_middle_click));
    assert_eq!(tray_middle_double_click(), click(&s.tray_middle_double_click));
    assert_eq!(media_tray_left_click(), click(&s.media_tray_left_click));
    assert_eq!(media_tray_double_click(), click(&s.media_tray_double_click));
    assert_eq!(media_tray_middle_click(), click(&s.media_tray_middle_click));
    assert_eq!(media_tray_middle_double_click(), click(&s.media_tray_middle_double_click));
    assert_eq!(media_tray_wheel() == MediaTrayWheelAction::Skip, s.media_tray_wheel == "skip");
    assert_eq!(skip_seconds(), s.skip_seconds);
    assert_eq!(clipboard_auto_copy_received_files(), s.clipboard_auto_copy_received_files);
    assert_eq!(open_shared_files(), s.open_shared_files);
    assert_eq!(enter_sends(), s.enter_sends);
    assert_eq!(sync_wifi_only(), s.sync_wifi_only);
    assert_eq!(sync_passwords(), s.sync_passwords);
    assert_eq!(smaller_copied_photo_png(), s.smaller_copied_photo_png);
    assert_eq!(clipboard_excluded_apps(), s.clipboard_excluded_apps);
    assert_eq!(clipboard_history_excluded_apps(), s.clipboard_history_excluded_apps);
    assert_eq!(
        clipboard_exclusion_lists(),
        (s.clipboard_excluded_apps.clone(), s.clipboard_history_excluded_apps.clone())
    );
    assert_eq!(has_clipboard_excluded_apps(), !s.clipboard_excluded_apps.is_empty());
    assert_eq!(
        has_clipboard_exclusion_rules(),
        !s.clipboard_excluded_apps.is_empty() || !s.clipboard_history_excluded_apps.is_empty()
    );
    assert_eq!(keep_popups_paused(), s.keep_popups_paused);
    assert_eq!(usb_debugging(), s.usb_debugging);
    assert_eq!(adb_commands(), s.adb_commands);
    assert_eq!(adb_saved_commands(), s.adb_saved_commands);
    assert_eq!(notification_badge_all(), s.notification_badge_all);
    assert_eq!(mirror_quality(), crate::mirror::Quality::parse(&s.mirror_quality));
    #[cfg(any(windows, target_os = "linux"))]
    assert_eq!(pc_screen_quality(), (s.pc_screen_resolution, s.pc_screen_fps));
    assert_eq!(extra_monitor_follows(), s.extra_monitor_follows);
    assert_eq!(obs_settings(), (s.obs_port, s.obs_password.clone()));
    assert_eq!(nectar_island(), s.nectar_island);
    assert_eq!(nectar_island_calls(), s.nectar_island_calls);
    assert_eq!(menu_bar_status(), s.menu_bar_status);
    assert_eq!(pc_audio_phones(), s.pc_audio_phones);
    assert_eq!(share_pc_storage(), s.share_pc_storage);
    assert_eq!(battery_full_threshold(), s.battery_full_threshold);
    assert_eq!(battery_low_threshold(), s.battery_low_threshold);
    assert_eq!(phone_sound_buffer_ms(), u32::from(s.phone_sound_buffer_ms));
    assert_eq!(keep_screen_off_phones(), s.keep_screen_off);
    assert_eq!(own_name(), s.own_name);
    assert_eq!(device_nicknames(), s.device_nicknames);
    assert_eq!(home_layouts_all(), s.home_layouts);
    assert_eq!(rail_devices(), s.rail_devices);
    assert_eq!(rail_pages(), s.rail_pages);
    assert_eq!(hidden_rail_pages(), s.hidden_rail_pages);
    assert_eq!(shelf_device(), s.shelf_device);
    assert_eq!(
        window_geometry(),
        (
            s.window_screen.clone(),
            s.window_x,
            s.window_y,
            s.window_width,
            s.window_height,
            s.window_maximized
        )
    );
    assert_eq!(ring_sound(), s.ring_sound);
    assert_eq!(clear_photo_thumbnails_on_disconnect(), s.clear_photo_thumbnails_on_disconnect);
    assert_eq!(iphone_photos_as_jpeg(), s.iphone_photos_as_jpeg);
}

#[test]
fn every_runtime_value_starts_at_the_default_and_reads_back_what_was_set() {
    let _store = ScopedStore::new();
    let defaults = Settings::default();
    assert_runtime_values(&defaults);

    let chosen = Settings {
        hidden_rail_pages: vec!["calls".into(), "deck".into()],
        tray_left_click: "flyout".into(),
        tray_double_click: "send_files".into(),
        tray_middle_click: "play_pause".into(),
        tray_middle_double_click: "toggle_window".into(),
        media_tray_left_click: "next".into(),
        media_tray_double_click: "open".into(),
        media_tray_middle_click: "none".into(),
        media_tray_middle_double_click: "page:photos".into(),
        media_tray_wheel: "skip".into(),
        skip_seconds: 15,
        clipboard_auto_copy_received_files: false,
        open_shared_files: true,
        enter_sends: true,
        sync_wifi_only: true,
        sync_passwords: true,
        smaller_copied_photo_png: true,
        clipboard_excluded_apps: vec!["KeePassXC.exe".into()],
        clipboard_history_excluded_apps: vec!["Signal.exe".into()],
        keep_popups_paused: true,
        usb_debugging: false,
        adb_commands: true,
        adb_saved_commands: vec![crate::adb_commands::SavedAdbCommand {
            id: "adb-1".into(),
            name: "Model".into(),
            command: String::new(),
            commands: vec!["shell getprop ro.product.model".into(), "shell id".into()],
            keys: "Ctrl+Alt+1".into(),
        }],
        notification_badge_all: true,
        mirror_quality: "sharper".into(),
        pc_screen_resolution: 1080,
        pc_screen_fps: 60,
        extra_monitor_follows: false,
        obs_port: 4460,
        obs_password: Some("sealed".into()),
        nectar_island: true,
        nectar_island_calls: false,
        menu_bar_status: false,
        pc_audio_phones: vec!["abc".into()],
        share_pc_storage: true,
        battery_full_threshold: 80,
        battery_low_threshold: 20,
        phone_sound_buffer_ms: 100,
        keep_screen_off: vec!["abc".into()],
        own_name: "Desk".into(),
        device_nicknames: std::collections::HashMap::from([("abc".to_owned(), "Work phone".to_owned())]),
        home_layouts: {
            let catalog = crate::home_layout::Catalog::phone();
            let mut layouts = crate::home_layout::HomeLayouts::default();
            let hidden = catalog
                .default
                .apply(&crate::home_layout::Op::Hide { card: "chat".into() }, &catalog)
                .unwrap();
            layouts.set("abc", hidden);
            layouts
        },
        rail_devices: vec!["def".into(), "abc".into()],
        rail_pages: vec![
            "messages".into(),
            "notifications".into(),
            "calls".into(),
            "photos".into(),
            "apps".into(),
            "deck".into(),
            "guide".into(),
            "adb".into(),
        ],
        shelf_device: Some("ybndrfg8".into()),
        window_screen: Some("DP-1".into()),
        window_x: Some(180),
        window_y: Some(120),
        window_width: 1400,
        window_height: 900,
        window_maximized: true,
        ring_sound: Some(PathBuf::from("bell.ogg")),
        clear_photo_thumbnails_on_disconnect: true,
        iphone_photos_as_jpeg: true,
        ..Settings::default()
    };
    set_runtime_values(&chosen);
    assert_runtime_values(&chosen);

    // The setters tidy what they're given, as loading a file does.
    let generation = clipboard_excluded_generation();
    set_clipboard_exclusion_lists(vec!["KeePassXC.exe".into()], vec!["Signal.exe".into()]);
    assert_eq!(clipboard_excluded_generation(), generation, "the same lists aren't a change");
    set_clipboard_exclusion_lists(vec![r"C:\Apps\KeePassXC.exe".into(), "keepassxc.EXE".into()], vec![]);
    assert_eq!(clipboard_excluded_apps(), ["KeePassXC.exe"]);
    assert!(clipboard_history_excluded_apps().is_empty());
    assert!(clipboard_excluded_generation() > generation);
    set_battery_full_threshold(10);
    set_battery_low_threshold(90);
    set_phone_sound_buffer_ms(5000);
    assert_eq!((battery_full_threshold(), battery_low_threshold(), phone_sound_buffer_ms()), (50, 50, 500));
    set_pc_screen_quality(999, 999);
    #[cfg(any(windows, target_os = "linux"))]
    assert_eq!(pc_screen_quality(), (0, 0));
    set_rail_devices(vec!["not an id!".into(), "abc".into(), "abc".into()]);
    assert_eq!(rail_devices(), ["abc"]);
    assert!(unpin_rail_device("abc"));
    assert!(!unpin_rail_device("abc"));
    assert!(rail_devices().is_empty());
    let phone = nectarlink_core::DeviceId([7; 32]);
    let id = phone.to_string();
    assert_eq!(pc_audio_at_start(true, Some(&id)), (true, Some(phone)), "on the phone that turned it on");
    assert_eq!(pc_audio_at_start(true, None), (true, None), "turned on here: the first that's connected");
    assert_eq!(pc_audio_at_start(true, Some("abc")), (false, None), "never on another one instead");
    assert_eq!(pc_audio_at_start(false, Some(&id)), (false, None));
    set_pc_audio_phones(vec!["abc".into(), "def".into()]);
    assert!(forget_pc_audio_phone("abc"));
    assert!(!forget_pc_audio_phone("abc"));
    assert_eq!(pc_audio_phones(), ["def"]);
    set_rail_pages(DEFAULT_RAIL_PAGES.iter().map(|&p| p.to_owned()).collect());
    assert!(rail_pages().is_empty(), "the default order is kept as empty");
    set_hidden_rail_pages(&["Deck".into(), "home".into(), "settings".into(), "calls".into(), "deck".into()]);
    assert_eq!(hidden_rail_pages(), ["calls", "deck"], "Home and Settings never hide");
    set_shelf_device(Some(" not an id ".into()));
    assert_eq!(shelf_device(), None);
    set_window_geometry(Some("  ".into()), Some(5), None, 1, 99_999, false);
    assert_eq!(window_geometry(), (None, None, None, MIN_WINDOW_WIDTH, MAX_WINDOW_HEIGHT, false));
    set_nickname("abc", Some("  Desk phone ".into()));
    assert_eq!(nickname_for("abc").as_deref(), Some("Desk phone"));
    set_nickname("abc", Some("   ".into()));
    assert_eq!(nickname_for("abc"), None);
    with_home_layouts(|all| all.set("def", crate::home_layout::Catalog::phone().default.clone()));
    assert!(!home_layouts_all().is_empty());

    set_runtime_values(&defaults);
    assert_runtime_values(&defaults);
}

#[test]
fn a_test_store_keeps_its_runtime_values_to_its_own_thread() {
    let outer = ScopedStore::new();
    set_own_name("Outer".into());
    {
        let _inner = ScopedStore::new();
        assert_eq!(own_name(), "", "a new store starts at the defaults");
        set_own_name("Inner".into());
        assert_eq!(own_name(), "Inner");
    }
    assert_eq!(own_name(), "Outer", "the outer store comes back");
    let elsewhere = std::thread::spawn(|| {
        let _store = ScopedStore::new();
        own_name()
    });
    assert_eq!(elsewhere.join().unwrap(), "", "another thread never sees it");
    drop(outer);
    let _again = ScopedStore::new();
    assert_eq!(own_name(), "");
}

#[test]
fn runtime_values_set_from_many_threads_at_once_all_stay() {
    let _store = ScopedStore::new();
    let store = SCOPED_STORE.with(|scoped| scoped.borrow().clone()).unwrap();
    const THREADS: usize = 8;
    std::thread::scope(|scope| {
        for t in 0..THREADS {
            let store = store.clone();
            scope.spawn(move || {
                // Each thread uses the test's store, not the app's.
                SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = Some(store));
                for i in 0..MAX_PINNED_APPS + 5 {
                    set_app_pinned(&format!("phone{t}"), &format!("com.app{i}"), true);
                    set_nickname(&format!("phone{t}"), Some(format!("Phone {t}")));
                }
                SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = None);
            });
        }
    });
    for t in 0..THREADS {
        assert_eq!(pinned_apps(&format!("phone{t}")).len(), MAX_PINNED_APPS);
        assert_eq!(nickname_for(&format!("phone{t}")), Some(format!("Phone {t}")));
    }
}

/// The fields older versions read are only for a file without places: here they'd
/// bring the last device back.
#[test]
fn the_last_device_around_the_monitors_can_be_taken_away() {
    // On Windows this starts and stops what follows the mouse, for the whole process.
    let _turn = crate::input_share::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let _store = ScopedStore::new();
    let device = nectarlink_core::DeviceId([7; 32]).to_string();
    let place = BesidePlace {
        device: device.clone(),
        side: "right".into(),
        monitor: "m1".into(),
        ..BesidePlace::default()
    };
    set_beside_places(vec![place.clone()]);
    assert_eq!(beside_places(), [place]);
    assert_eq!(
        read_runtime(|s| (s.phone_beside.clone(), s.phone_beside_side.clone())),
        (device, "right".into())
    );
    set_beside_places(Vec::new());
    assert_eq!(beside_places(), []);
    assert_eq!(read_runtime(|s| (s.phone_beside.clone(), s.phone_beside_side.clone())), Default::default());
    // Nor does the file bring it back at the next start.
    let saved = serde_json::to_string(&read_runtime(Settings::clone)).unwrap();
    assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap().sanitized().beside_places, []);
}
