// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

fn device(n: u8) -> DeviceId {
    DeviceId([n; 32])
}

fn item(key: &str, size: u64) -> Item {
    Item { key: key.into(), name: "IMG_1.jpg".into(), size, video: false }
}

fn entry(name: &str, modified: i64, is_dir: bool) -> StorageEntry {
    StorageEntry { name: name.into(), size: 10, modified, is_dir }
}

#[test]
fn keys_say_what_they_name() {
    assert_eq!(key_of(Kind::Photo, "media:7"), "photo:media:7");
    assert_eq!(parse_key("photo:media:7"), Some((Kind::Photo, "media:7")));
    assert_eq!(parse_key("file:Download/a b.pdf"), Some((Kind::File, "Download/a b.pdf")));
    assert_eq!(
        parse_key("shared:C:/Users/me/Downloads/x.zip"),
        Some((Kind::Shared, "C:/Users/me/Downloads/x.zip"))
    );
    assert_eq!(parse_key("photo:"), None, "an empty ID names nothing");
    assert_eq!(parse_key("other:1"), None);
}

#[test]
fn a_pressed_item_comes_once_and_a_late_answer_is_dropped() {
    let mut s = State::default();
    let d = device(1);
    let photo = item("photo:1", 100);
    let (token, _) = s.begin(d, &photo, false, |_| true).expect("begun");
    assert!(s.begin(d, &photo, false, |_| true).is_none(), "it's on its way already");
    assert_eq!(s.state_of(d, "photo:1", |_| true), ItemState::Getting { done: 0, total: 100 });

    let path = PathBuf::from("staged/IMG_1.jpg");
    assert!(s.finish(token, Ok(path.clone())));
    assert!(!s.finish(token, Ok(path.clone())), "an answer counts once");
    assert_eq!(s.state_of(d, "photo:1", |_| true), ItemState::Ready);
    assert_eq!(s.ready[&(d, "photo:1".to_owned())], path);
    assert!(s.begin(d, &photo, false, |_| true).is_none(), "here already: dragged as it is");

    // The staged file went (an hour on): it comes again.
    assert_eq!(s.state_of(d, "photo:1", |_| false), ItemState::Idle);
    assert!(s.begin(d, &photo, false, |_| false).is_some());
}

#[test]
fn a_cancelled_item_leaves_nothing_and_its_answer_is_ignored() {
    let mut s = State::default();
    let d = device(1);
    let (token, _) = s.begin(d, &item("file:Download/a.pdf", 10), false, |_| true).unwrap();
    let stopped = s.stop(None);
    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0].key, "file:Download/a.pdf");
    assert!(!s.finish(token, Ok(PathBuf::from("x"))), "what comes after is deleted");
    assert_eq!(s.state_of(d, "file:Download/a.pdf", |_| true), ItemState::Idle);
    assert!(s.problem.is_empty());
}

#[test]
fn stopping_one_phone_leaves_the_other_ones_jobs() {
    let mut s = State::default();
    s.begin(device(1), &item("photo:1", 1), false, |_| true).unwrap();
    s.begin(device(2), &item("photo:1", 1), false, |_| true).unwrap();
    let stopped = s.stop(Some(device(1)));
    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0].device, device(1));
    assert!(s.job_of(device(2), "photo:1").is_some());
}

#[test]
fn a_pressed_file_waits_for_a_phone_that_went_away() {
    let mut s = State::default();
    let d = device(1);
    s.begin(d, &item("photo:1", 1), false, |_| true).unwrap();
    s.begin(d, &item("file:Download/hovered.pdf", 1), true, |_| true).unwrap();
    s.begin(device(2), &item("photo:1", 1), false, |_| true).unwrap();
    let (_, cancel) = s.begin(d, &item("file:Download/a.pdf", 1), false, |_| true).unwrap();
    let stopped = s.phone_left(d);
    assert_eq!(stopped.len(), 2);
    assert!(stopped.iter().all(|job| job.device == d));
    assert!(s.job_of(d, "file:Download/a.pdf").is_some() && s.job_of(device(2), "photo:1").is_some());
    assert!(!cancel.is_cancelled());
    assert_eq!(s.stop(Some(d)).len(), 1, "closing the tray ends the wait");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_to_drag_comes_whole_or_not_at_all() {
    let two = crate::folder_sync::tests::Two::start().await;
    let data = vec![3u8; 700_000];
    std::fs::write(two.phone_root.path().join("a.pdf"), &data).unwrap();
    let here = tempfile::tempdir().unwrap();
    let dir = here.path().join("1");
    let dest = dir.join("a.pdf");
    let cancel = CancellationToken::new();
    let read = async |remote: &str| {
        jobs::read_to_file(&two.pc, two.phone_id, remote.into(), &dir, &dest, 0, &cancel).await
    };
    assert!(matches!(read("gone.pdf").await, Err(Error::NotFound)));
    assert!(!dest.exists());
    read("a.pdf").await.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), data);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no part of it is left");
    std::fs::remove_file(&dest).unwrap();
    cancel.cancel();
    assert!(matches!(read("a.pdf").await, Err(Error::Cancelled)));
    assert!(!dest.exists());
    two.stop().await;
}

#[test]
fn only_a_pressed_item_says_why_it_failed() {
    let mut s = State::default();
    let d = device(1);
    let (spec, _) = s.begin(d, &item("photo:1", 1), true, |_| true).unwrap();
    s.finish(spec, Err("no".into()));
    assert!(s.problem.is_empty(), "resting the pointer on it asked for nothing");
    assert_eq!(s.state_of(d, "photo:1", |_| true), ItemState::Failed("no".into()));

    let (pressed, _) = s.begin(d, &item("photo:1", 1), false, |_| true).unwrap();
    assert_eq!(
        s.state_of(d, "photo:1", |_| true),
        ItemState::Getting { done: 0, total: 1 },
        "it tries again"
    );
    s.finish(pressed, Err("no".into()));
    assert_eq!(s.problem, "no");
    s.begin(d, &item("photo:2", 1), false, |_| true).unwrap();
    assert!(s.problem.is_empty(), "the next press starts afresh");
}

#[test]
fn pressing_an_item_coming_on_spec_makes_it_wanted() {
    let mut s = State::default();
    let d = device(1);
    let (token, _) = s.begin(d, &item("photo:1", 1), true, |_| true).unwrap();
    assert!(s.begin(d, &item("photo:1", 1), false, |_| true).is_none());
    s.finish(token, Err("no".into()));
    assert_eq!(s.problem, "no", "pressed, so it says why");
}

#[test]
fn few_items_come_on_spec_at_once() {
    let mut s = State::default();
    let d = device(1);
    for i in 0..PREFETCH_AT_ONCE {
        assert!(s.begin(d, &item(&format!("photo:{i}"), 1), true, |_| true).is_some());
    }
    assert!(
        s.begin(d, &item("photo:x", 1), true, |_| true).is_none(),
        "sweeping across the tray brings no more"
    );
    assert!(s.begin(d, &item("photo:x", 1), false, |_| true).is_some(), "a press always does");
}

#[test]
fn progress_reaches_qml_at_a_steady_pace() {
    let mut s = State::default();
    let (token, _) = s.begin(device(1), &item("file:Download/a", 0), false, |_| true).unwrap();
    let start = Instant::now();
    assert!(s.progress(token, 10, 100, start));
    assert!(!s.progress(token, 20, 100, start + Duration::from_millis(10)), "too soon");
    assert_eq!(
        s.state_of(device(1), "file:Download/a", |_| true),
        ItemState::Getting { done: 20, total: 100 }
    );
    assert!(s.progress(token, 30, 100, start + PROGRESS_EVERY + Duration::from_millis(1)));
    assert!(!s.progress(token + 1, 1, 1, start + Duration::from_secs(5)), "no such job");
}

#[test]
fn states_say_how_far_along_an_item_is() {
    let getting = state_json(&ItemState::Getting { done: 25, total: 100 }).unwrap();
    assert_eq!(getting["state"], "getting");
    assert_eq!(getting["progress"], 0.25);
    assert_eq!(state_json(&ItemState::Getting { done: 5, total: 0 }).unwrap()["progress"], -1.0);
    assert_eq!(state_json(&ItemState::Ready).unwrap()["state"], "ready");
    let failed = state_json(&ItemState::Failed("gone".into())).unwrap();
    assert_eq!((failed["state"].as_str(), failed["why"].as_str()), (Some("failed"), Some("gone")));
    assert_eq!(state_json(&ItemState::Idle), None, "idle items aren't listed");
}

#[test]
fn shared_files_come_first_and_the_newest_shows_in_the_chip() {
    let mut s = State::default();
    let d = device(1);
    let now = Instant::now();
    assert!(!s.remember_shared(d, &[], now), "nothing shared");
    let (a, b, c) = (PathBuf::from("a.jpg"), PathBuf::from("b.pdf"), PathBuf::from("c.zip"));
    assert!(s.remember_shared(d, std::slice::from_ref(&a), now));
    let first = s.arrivals[&d].0;
    assert!(s.remember_shared(d, &[b.clone(), c.clone()], now));
    assert_eq!(s.shared[&d], [b.clone(), c.clone(), a.clone()]);
    assert_eq!(s.arrivals[&d].1, b, "the chip offers the first of the newest");
    assert!(s.arrivals[&d].0 > first, "a new chip each time");
    // Sent again: moved to the front, not listed twice.
    s.remember_shared(d, std::slice::from_ref(&a), now);
    assert_eq!(s.shared[&d], [a, b, c]);
    for i in 0..SHARED_KEPT + 3 {
        s.remember_shared(d, &[PathBuf::from(format!("{i}"))], now);
    }
    assert_eq!(s.shared[&d].len(), SHARED_KEPT);
}

#[test]
fn unpairing_a_phone_forgets_it() {
    let mut s = State::default();
    let (d, other) = (device(1), device(2));
    s.remember_shared(d, &[PathBuf::from("a")], Instant::now());
    s.remember_shared(other, &[PathBuf::from("b")], Instant::now());
    s.ready.insert((d, "photo:1".into()), PathBuf::from("x"));
    s.failed.insert((d, "photo:2".into()), "no".into());
    s.begin(d, &item("photo:3", 1), false, |_| true).unwrap();
    s.tray = Some(Tray {
        window: Window::screen(d),
        generation: 1,
        photos: Listing::default(),
        files: Listing::default(),
        thumbs: HashSet::new(),
    });
    let stopped = s.forget(d);
    assert_eq!(stopped.len(), 1);
    assert!(s.tray.is_none(), "its tray closes");
    assert!(s.ready.is_empty() && s.failed.is_empty() && !s.shared.contains_key(&d));
    assert!(!s.arrivals.contains_key(&d));
    assert!(s.shared.contains_key(&other), "the other phone's stay");
}

#[test]
fn ended_transfers_are_remembered_a_while() {
    let mut s = State::default();
    s.remember_ended("t1");
    s.remember_ended("t1");
    assert_eq!(s.ended.len(), 1);
    for i in 0..ENDED_KEPT + 5 {
        s.remember_ended(&format!("x{i}"));
    }
    assert_eq!(s.ended.len(), ENDED_KEPT);
    assert!(!s.ended.contains(&"t1".to_owned()), "the oldest go");
}

#[test]
fn downloads_lists_the_newest_files_only() {
    let items = file_items(
        "Download",
        vec![
            entry("old.pdf", 1, false),
            entry("Nectarlink", 9, true),
            entry(".pending-123-video.mp4", 8, false),
            entry("new.zip", 5, false),
        ],
    );
    let keys: Vec<&str> = items.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, ["file:Download/new.zip", "file:Download/old.pdf"]);
    assert_eq!(items[0].name, "new.zip");
    let many: Vec<StorageEntry> =
        (0..FILES_LISTED as i64 + 5).map(|i| entry(&format!("{i}.txt"), i, false)).collect();
    let items = file_items("Download", many);
    assert_eq!(items.len(), FILES_LISTED);
    assert_eq!(items[0].name, format!("{}.txt", FILES_LISTED + 4));
}

#[test]
fn photos_say_which_are_videos() {
    let page = vec![
        PhotoItem {
            id: "1".into(),
            name: "IMG.jpg".into(),
            date: 2,
            size: 5,
            width: 1,
            height: 1,
            duration: None,
            album: None,
            edited: None,
            live: false,
        },
        PhotoItem {
            id: "2".into(),
            name: "VID.mp4".into(),
            date: 1,
            size: 9,
            width: 1,
            height: 1,
            duration: Some(3000),
            album: None,
            edited: None,
            live: false,
        },
    ];
    let items = photo_items(&page);
    assert_eq!(items[0], Item { key: "photo:1".into(), name: "IMG.jpg".into(), size: 5, video: false });
    assert!(items[1].video);
}

#[test]
fn a_section_says_first_what_the_phone_allows() {
    assert_eq!(section_status(false, None, Status::Ready), Status::Offline);
    assert_eq!(section_status(true, Some(Status::Off), Status::Idle), Status::Off);
    assert_eq!(section_status(true, None, Status::Loading), Status::Loading);
    assert_eq!(blocked(Some(FeatureState::Available)), None);
    assert_eq!(blocked(None), Some(Status::Unsupported), "an older phone that doesn't offer it");
}

#[test]
fn sizes_read_plainly() {
    assert_eq!(size_text(0), "");
    assert_eq!(size_text(512), "512 B");
    assert_eq!(size_text(2048), "2 KB");
    assert_eq!(size_text(5 * 1024 * 1024 + 300_000), "5.3 MB");
    assert_eq!(size_text(3 << 30), "3.0 GB");
}

#[test]
fn staged_files_keep_the_phones_name() {
    assert_eq!(staged_name("IMG_1.HEIC", Some("heic")), "IMG_1.HEIC");
    assert_eq!(staged_name("Screenshot", Some("png")), "Screenshot.png", "the extension it came with");
    assert_eq!(staged_name("README", None), "README", "no extension made up");
    assert_eq!(staged_name("a:b?.pdf", None), "a_b_.pdf");
    assert_eq!(staged_name("CON.txt", None), "_CON.txt");
    assert_eq!(staged_name("  ", None), "file");
}

#[test]
fn staging_links_or_moves_into_the_items_own_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("mirror-drag");
    let src = tmp.path().join("full-1.jpg");
    std::fs::write(&src, b"photo").unwrap();

    let dir = staging_dir(&root, device(1), 7);
    let staged = stage(&src, &dir, "IMG_1", false).unwrap();
    assert_eq!(staged, dir.join("IMG_1.jpg"));
    assert_eq!(std::fs::read(&staged).unwrap(), b"photo");
    assert!(src.exists(), "the gallery's copy stays");

    let received = tmp.path().join("IMG_2.jpg");
    std::fs::write(&received, b"two").unwrap();
    let dir2 = staging_dir(&root, device(1), 8);
    let moved = stage(&received, &dir2, "IMG_2.jpg", true).unwrap();
    assert!(!received.exists(), "nothing is left in the received files folder");
    assert_eq!(std::fs::read(&moved).unwrap(), b"two");

    remove_staged(&root, &moved);
    assert!(!dir2.exists(), "its folder goes with it");
    assert!(dir.exists());
    // Never anything outside the staging area.
    remove_staged(&root, &src);
    assert!(src.exists());
}

#[test]
fn pruning_spares_what_is_on_its_way_and_keeps_within_budget() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("mirror-drag");
    let write = |token: u64, bytes: usize| {
        let dir = staging_dir(&root, device(1), token);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("f.bin"), vec![0u8; bytes]).unwrap();
        dir
    };
    let (a, b, busy) = (write(1, 10), write(2, 10), write(3, 10));
    let busy_set: HashSet<PathBuf> = [busy.clone()].into();

    // Young and within budget: all stay.
    prune(&root, SystemTime::now(), KEEP_STAGED, 1000, &busy_set);
    assert!(a.exists() && b.exists() && busy.exists());

    // Over budget: the busy one counts, and one of the others goes.
    prune(&root, SystemTime::now(), KEEP_STAGED, 25, &busy_set);
    assert!(busy.exists());
    assert_eq!([a.exists(), b.exists()].iter().filter(|e| **e).count(), 1);

    // An hour on, all but the busy one go.
    prune(&root, SystemTime::now() + KEEP_STAGED + Duration::from_secs(60), KEEP_STAGED, 1000, &busy_set);
    assert!(!a.exists() && !b.exists());
    assert!(busy.exists());

    // Nothing busy: the phone's folder goes once empty.
    prune(&root, SystemTime::now() + KEEP_STAGED * 2, KEEP_STAGED, 1000, &HashSet::new());
    assert!(!root.join(device(1).to_string()).exists());
    assert!(root.exists(), "the staging folder itself stays");
}

#[test]
fn clean_up_removes_the_staging_area() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = staging_dir(&staging_root_at(tmp.path()), device(1), 1);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.jpg"), b"x").unwrap();
    clean_up_at(tmp.path());
    assert!(!staging_root_at(tmp.path()).exists());
    assert!(tmp.path().exists());
}

#[test]
fn staged_files_are_told_apart_from_others() {
    let tmp = tempfile::tempdir().unwrap();
    let root = staging_root_at(tmp.path());
    let staged = staging_dir(&root, device(1), 7).join("IMG_1.jpg");
    assert!(is_staged_under(&root, &staged));
    assert!(!is_staged_under(&root, &root), "the folder itself isn't a staged file");
    assert!(!is_staged_under(&root, &tmp.path().join("cache").join("photos").join("IMG_1.jpg")));
    // A sibling whose name only starts the same isn't inside it.
    assert!(!is_staged_under(&root, &tmp.path().join("cache").join("mirror-drag-old").join("a.jpg")));
    assert!(!is_staged_under(Path::new(""), &staged));
}

#[test]
fn files_a_phone_just_shared_are_told_apart_from_others() {
    let tmp = tempfile::tempdir().unwrap();
    let received = tmp.path().join("Downloads").join("NectarLink").join("b.zip");
    let mut s = State::default();
    assert!(!s.is_shared(&received), "nothing shared yet");
    s.remember_shared(device(1), std::slice::from_ref(&received), Instant::now());
    assert!(s.is_shared(&received));
    assert!(!s.is_shared(&tmp.path().join("Downloads").join("b.zip")), "a file of the same name elsewhere");
    assert!(!s.is_shared(&tmp.path().join("Downloads").join("NectarLink")), "its folder");
    assert!(!s.is_shared(Path::new("")));
    // Unpairing the phone forgets what it shared.
    assert!(s.forget(device(1)).is_empty(), "nothing was on its way");
    assert!(!s.is_shared(&received));
}

#[cfg(windows)]
#[test]
fn shared_files_match_in_any_windows_spelling() {
    let mut s = State::default();
    let received = PathBuf::from(r"C:\Users\Me\Downloads\NectarLink\b.zip");
    s.remember_shared(device(2), &[received], Instant::now());
    for path in [
        r"c:\users\me\downloads\nectarlink\B.ZIP",
        r"\\?\C:\Users\Me\Downloads\NectarLink\b.zip",
        "C:/Users/Me/Downloads/NectarLink/b.zip",
    ] {
        assert!(s.is_shared(Path::new(path)), "{path}");
    }
}

#[cfg(windows)]
#[test]
fn staged_files_match_in_any_windows_spelling() {
    let root = Path::new(r"C:\Users\Me\AppData\Local\NectarLink\cache\mirror-drag");
    let inside = [
        r"c:\users\me\appdata\local\nectarlink\CACHE\Mirror-Drag\1\2\a.jpg",
        r"\\?\C:\Users\Me\AppData\Local\NectarLink\cache\mirror-drag\1\2\a.jpg",
        "C:/Users/Me/AppData/Local/NectarLink/cache/mirror-drag/1/2/a.jpg",
    ];
    for path in inside {
        assert!(is_staged_under(root, Path::new(path)), "{path}");
    }
    assert!(!is_staged_under(root, Path::new(r"C:\Users\Me\Downloads\a.jpg")));
}

#[test]
fn pictures_show_as_their_own_thumbnail() {
    assert!(is_picture(Path::new("C:/x/IMG.JPG")));
    assert!(is_picture(Path::new("a.webp")));
    assert!(!is_picture(Path::new("a.heic")), "Qt doesn't read HEIC");
    assert!(!is_picture(Path::new("a.pdf")));
    assert!(!is_picture(Path::new("noext")));
}
