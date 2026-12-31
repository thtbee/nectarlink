// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn a_disk_thumbnail_only_returns_to_the_same_visible_file() {
    let mut s = State { shown: true, ..State::default() };
    let key = ThumbKey::new(DeviceId([1; 32]), "a.jpg".into(), 12, 1);
    s.wanted_thumbs.insert(key.path.clone(), key.clone());
    assert!(s.wants_thumb(0, 0, &key));
    assert!(!s.wants_thumb(1, 0, &key));
    assert!(!s.wants_thumb(0, 1, &key));
    s.wanted_thumbs.get_mut(&key.path).unwrap().size += 1;
    assert!(!s.wants_thumb(0, 0, &key));
    s.wanted_thumbs.clear();
    assert!(!s.wants_thumb(0, 0, &key));
}

/// Files that keep arriving in the folder shown: it's listed once at a time, every answer
/// counts, and what changed meanwhile is listed once more after a moment.
#[test]
fn a_folder_that_keeps_changing_is_listed_one_at_a_time() {
    let start = Instant::now();
    let mut folder = Folder { status: Status::Ready, ..Folder::default() };
    assert!(folder.note_change(), "the first change lists it");
    folder.ask(start);
    folder.refreshing = true;
    let visit = folder.visit;
    for _ in 0..20 {
        assert!(!folder.note_change(), "it's being listed");
    }
    assert_eq!(folder.visit, visit, "so the answer on its way still counts");

    folder.refreshing = false;
    let rest = folder.rest(start + Duration::from_secs(1));
    assert_eq!(rest, Duration::from_secs(4), "longer than the listing took");
    assert!(!folder.note_change(), "and it's left alone for that long");
    assert!(folder.rested(visit), "then once more, for all of them");

    folder.ask(start);
    let visit = folder.visit;
    folder.rest(start);
    assert!(!folder.rested(visit), "nothing changed since");
    assert!(folder.note_change(), "a later change lists it at once");

    // Listed anew meanwhile, by hand say: the rest before that is over without a word.
    folder.ask(start);
    folder.rest(start);
    assert!(!folder.note_change());
    assert!(!folder.rested(visit));
    assert!(folder.rested(folder.visit));
    // A change while a folder opens isn't missed.
    let mut opening = Folder { status: Status::Loading, ..Folder::default() };
    assert!(!opening.note_change());
    opening.status = Status::Ready;
    assert!(opening.rested(0));
    // One that can't be read isn't asked for again and again.
    let mut failed = Folder { status: Status::Failed, ..Folder::default() };
    assert!(!failed.note_change() && !failed.rested(0));
}

fn file(name: &str, size: u64, modified: i64) -> StorageEntry {
    StorageEntry { name: name.into(), size, modified, is_dir: false }
}

fn dir(name: &str) -> StorageEntry {
    StorageEntry { name: name.into(), size: 0, modified: 1, is_dir: true }
}

fn names(entries: Vec<&StorageEntry>) -> Vec<&str> {
    entries.into_iter().map(|e| e.name.as_str()).collect()
}

#[test]
fn copies_drag_only_for_the_same_files_unchanged() {
    let device = DeviceId([2; 32]);
    let mut s = State { device: Some(device), ..State::default() };
    s.folder.path = "DCIM".into();
    s.folder.entries = vec![file("a.jpg", 10, 1_700_000_000_000), dir("Trip")];
    let copies = vec![PathBuf::from("drag/1/a.jpg"), PathBuf::from("drag/1/Trip")];
    let mtime = storage_thumbs::normalize_mtime(1_700_000_000_000);
    s.dragged = Some(Dragged {
        device,
        picked: vec![
            ("DCIM/Trip".into(), 0, storage_thumbs::normalize_mtime(1)),
            ("DCIM/a.jpg".into(), 10, mtime),
        ],
        copies: copies.clone(),
    });
    let here = |_: &Path| true;
    let paths = |list: &[&str]| list.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>();
    assert_eq!(s.drag_copies(&paths(&["DCIM/a.jpg", "DCIM/Trip"]), here), Some(copies.clone()));
    assert_eq!(s.drag_copies(&paths(&["DCIM/Trip", "DCIM/a.jpg", "DCIM/a.jpg"]), here), Some(copies));
    assert_eq!(s.drag_copies(&paths(&["DCIM/a.jpg"]), here), None, "another pick");
    assert_eq!(s.drag_copies(&paths(&["DCIM/a.jpg", "DCIM/Trip"]), |_: &Path| false), None, "copies gone");

    s.folder.entries[0].size = 11;
    assert_eq!(s.drag_copies(&paths(&["DCIM/a.jpg", "DCIM/Trip"]), here), None, "changed on the phone");
    s.folder.entries[0].size = 10;
    s.device = Some(DeviceId([3; 32]));
    assert_eq!(s.drag_copies(&paths(&["DCIM/a.jpg", "DCIM/Trip"]), here), None, "another phone");
}

#[test]
fn a_drag_says_only_what_went_wrong() {
    assert_eq!(drag_message(&SaveReport { saved: 3, ..SaveReport::default() }), None);
    let failed = drag_message(&SaveReport { saved: 2, failed: 1, ..SaveReport::default() }).unwrap();
    assert!(failed.contains('1'), "{failed}");
    assert!(drag_message(&SaveReport { saved: 0, failed: 2, ..SaveReport::default() }).is_some());
    assert!(drag_message(&SaveReport { saved: 1, left_out: true, ..SaveReport::default() }).is_some());
}

#[test]
fn old_drags_are_swept() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("0011223344556677");
    let kept = dir.path().join("8899aabbccddeeff");
    let fresh = dir.path().join("0123456789abcdef");
    for d in [&old, &kept, &fresh] {
        std::fs::create_dir_all(d).unwrap();
    }
    let long_ago = std::time::SystemTime::now() - KEEP_DRAGGED - Duration::from_secs(60);
    for d in [&old, &kept] {
        let _ = std::fs::File::open(d).and_then(|f| f.set_modified(long_ago));
    }
    // Not every system lets a folder's time be set: only check when it took.
    let aged = std::fs::metadata(&old).and_then(|m| m.modified()).is_ok_and(|t| t <= long_ago);
    sweep_dragged(dir.path());
    if aged {
        assert!(!old.exists() && !kept.exists(), "old drags go, the latest one too");
    }
    assert!(fresh.exists(), "a recent one stays");
    sweep_dragged(&dir.path().join("missing"));
}

#[test]
fn a_drag_carries_only_what_it_brought_over() {
    // A folder a crash left behind, with a file of the same name in it.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.jpg"), b"another session's").unwrap();
    std::fs::write(dir.path().join("a (2).jpg"), b"this drag's").unwrap();
    std::fs::create_dir(dir.path().join("Trip")).unwrap();
    let top = [dir.path().join("a (2).jpg"), dir.path().join("Trip"), dir.path().join("failed.mp4")];
    assert_eq!(
        present(&top, Path::exists),
        vec![dir.path().join("a (2).jpg"), dir.path().join("Trip")],
        "the stale file stays out, and so does one that didn't come"
    );
    let names: HashSet<String> = (0..64).map(|_| drag_folder_name()).collect();
    assert_eq!(names.len(), 64, "each drag gets a folder of its own");
    assert!(names.iter().all(|n| n.len() == 16 && n.chars().all(|c| c.is_ascii_hexdigit())));
}

#[test]
fn a_drag_needs_room_for_all_of_it_and_a_margin() {
    let gib = 1024 * 1024 * 1024;
    assert!(has_room(Some(10 * gib), gib));
    assert!(!has_room(Some(gib), gib), "the margin stays free");
    assert!(has_room(None, 100 * gib), "unknown free space doesn't refuse");
}

#[test]
fn names_sort_the_way_people_count() {
    assert_eq!(natural_cmp("IMG_2.jpg", "IMG_10.jpg"), Order::Less);
    assert_eq!(natural_cmp("img_10.jpg", "IMG_9.jpg"), Order::Greater);
    assert_eq!(natural_cmp("a", "B"), Order::Less, "any case");
    assert_eq!(natural_cmp("track 01", "track 1"), Order::Greater, "the same number, more zeros after");
    assert_eq!(natural_cmp("x", "x1"), Order::Less);
    assert_eq!(natural_cmp("Report", "report"), "Report".cmp("report"), "only case apart: still one order");
    assert_eq!(
        natural_cmp("99999999999999999999999", "100000000000000000000000"),
        Order::Less,
        "no overflow"
    );
}

#[test]
fn folders_come_first_whichever_way_the_rest_goes() {
    let entries =
        vec![file("b.txt", 5, 30), dir("Zed"), file("a.txt", 50, 10), dir("Alpha"), file("c.txt", 1, 20)];
    let mut options = Options::default();
    assert_eq!(names(shown_entries("", &entries, &options)), ["Alpha", "Zed", "a.txt", "b.txt", "c.txt"]);
    options.sort_by(SortKey::Date);
    assert!(options.descending, "newest first");
    assert_eq!(names(shown_entries("", &entries, &options)), ["Alpha", "Zed", "b.txt", "c.txt", "a.txt"]);
    options.sort_by(SortKey::Size);
    assert!(options.descending, "largest first");
    assert_eq!(names(shown_entries("", &entries, &options)), ["Alpha", "Zed", "a.txt", "b.txt", "c.txt"]);
    options.sort_by(SortKey::Size);
    assert!(!options.descending, "the same key again turns it round");
    assert_eq!(names(shown_entries("", &entries, &options)), ["Alpha", "Zed", "c.txt", "b.txt", "a.txt"]);
    options.sort_by(SortKey::Name);
    assert!(!options.descending, "names start from A");
    options.sort_by(SortKey::Name);
    assert_eq!(names(shown_entries("", &entries, &options)), ["Zed", "Alpha", "c.txt", "b.txt", "a.txt"]);
}

#[test]
fn kind_sorts_by_what_a_file_is_then_by_name() {
    let entries = vec![file("song.mp3", 1, 1), file("b.pdf", 1, 1), file("a.zip", 1, 1), file("a.pdf", 1, 1)];
    let options = Options { sort: SortKey::Kind, ..Options::default() };
    assert_eq!(names(shown_entries("", &entries, &options)), ["a.pdf", "b.pdf", "song.mp3", "a.zip"]);
}

#[test]
fn equal_dates_keep_names_in_order() {
    let entries = vec![file("b", 1, 5), file("a", 1, 5), file("c", 1, 9)];
    let options = Options { sort: SortKey::Date, descending: true, ..Options::default() };
    assert_eq!(names(shown_entries("", &entries, &options)), ["c", "a", "b"]);
}

#[test]
fn hidden_files_and_androids_folders_stay_out_of_sight_until_asked() {
    let entries =
        vec![dir("Android"), dir("LOST.DIR"), dir(".thumbnails"), file(".nomedia", 0, 1), dir("DCIM")];
    let mut options = Options::default();
    assert_eq!(names(shown_entries("", &entries, &options)), ["DCIM"]);
    assert_eq!(
        names(shown_entries("DCIM", &[dir("Android"), file(".x", 1, 1)], &options)),
        ["Android"],
        "only the root's Android folder is the system's"
    );
    options.show_hidden = true;
    assert_eq!(shown_entries("", &entries, &options).len(), 5);
}

#[test]
fn search_finds_names_in_any_case() {
    let entries = vec![file("Holiday.JPG", 1, 1), file("notes.txt", 1, 1), dir("Holidays 2025")];
    let options = Options { query: "  holi ".into(), ..Options::default() };
    assert_eq!(names(shown_entries("", &entries, &options)), ["Holidays 2025", "Holiday.JPG"]);
    assert!(matches_query("Ünïcode", "ÜNÏ"));
    assert!(matches_query("anything", ""));
}

#[test]
fn a_row_says_what_the_file_is() {
    let r = row("Download", &file("Setup.EXE", 2048, 7));
    assert_eq!(r["path"], "Download/Setup.EXE");
    assert_eq!(r["kind"], "other");
    assert_eq!(r["sizeText"], "2 KB");
    assert_eq!(r["runsCode"], true);
    assert_eq!(r["media"], false);
    let r = row("", &file("IMG_1.heic", 3 * 1024 * 1024, 7));
    assert_eq!(r["path"], "IMG_1.heic");
    assert_eq!(r["kind"], "image");
    assert_eq!(r["media"], true, "the phone moves it to its trash");
    let r = row("", &dir("Music"));
    assert_eq!(r["kind"], "folder");
    assert_eq!(r["sizeText"], "");
    assert_eq!(r["media"], false, "a folder is deleted, not trashed");
}

#[test]
fn kinds_and_extensions() {
    assert_eq!(extension(".nomedia"), "");
    assert_eq!(extension("archive.tar.GZ"), "gz");
    assert_eq!(extension("README"), "");
    assert_eq!(extension("trailing."), "");
    assert_eq!(kind_of("a.apk", false), Kind::Package);
    assert_eq!(kind_of("a.apk", true), Kind::Folder);
    assert_eq!(kind_of("Voice 001.m4a", false), Kind::Audio);
    assert_eq!(kind_of("clip.MP4", false), Kind::Video);
    assert_eq!(kind_of("report.docx", false), Kind::Document);
    assert_eq!(kind_of("backup.7z", false), Kind::Archive);
    assert!(runs_code("script.PS1"));
    assert!(runs_code("install.msi"));
    assert!(!runs_code("photo.jpg"));
    assert!(!runs_code(".exe"), "a dot file has no extension");
    assert!(is_thumbnailable("IMG_001.JPG", false));
    assert!(is_thumbnailable("clip.mp4", false));
    assert!(!is_thumbnailable("IMG_001.JPG", true), "folders never request thumbnails");
    assert!(!is_thumbnailable("diagram.svg", false));
    assert!(!is_thumbnailable("report.pdf", false));
    assert!(!is_thumbnailable("song.mp3", false));
}

#[test]
fn sizes_read_as_people_say_them() {
    assert_eq!(size_text(0), "0 B");
    assert_eq!(size_text(1023), "1023 B");
    assert_eq!(size_text(1024), "1 KB");
    assert_eq!(size_text(1536), "2 KB");
    assert_eq!(size_text(5 * 1024 * 1024 + 512 * 1024), "5.5 MB");
    assert_eq!(size_text(3 * 1024 * 1024 * 1024), "3.0 GB");
}

#[test]
fn places_list_the_known_folders_the_phone_has() {
    let root = vec![dir("Music"), dir("download"), dir("Signal"), file("DCIM", 1, 1), dir("Pictures")];
    assert_eq!(
        places(&root),
        json!([
            { "name": "", "path": "" },
            { "name": "download", "path": "download" },
            { "name": "Pictures", "path": "Pictures" },
            { "name": "Music", "path": "Music" }
        ]),
        "in their own order, as the phone names them, folders only"
    );
    assert_eq!(places(&[]), json!([{ "name": "", "path": "" }]));
}

#[test]
fn names_are_checked_before_they_reach_the_phone() {
    let entries = vec![file("notes.txt", 1, 1), dir("Work")];
    assert_eq!(check_name("  plan.txt ", &entries, None), Ok("plan.txt".into()));
    assert_eq!(check_name("   ", &entries, None), Err(NameProblem::Empty));
    assert_eq!(check_name("a/b", &entries, None), Err(NameProblem::Invalid));
    assert_eq!(check_name("a\\b", &entries, None), Err(NameProblem::Invalid));
    assert_eq!(check_name("..", &entries, None), Err(NameProblem::Invalid));
    assert_eq!(check_name(&"x".repeat(256), &entries, None), Err(NameProblem::Invalid));
    assert_eq!(check_name("work", &entries, None), Err(NameProblem::Taken), "any case");
    assert_eq!(check_name("Notes.TXT", &entries, Some("notes.txt")), Ok("Notes.TXT".into()), "only its case");
    assert_eq!(check_name("work", &entries, Some("notes.txt")), Err(NameProblem::Taken));
    // An accent as its own character, as a Mac writes it.
    let entries = vec![file("Caf\u{e9}.txt", 1, 1)];
    assert_eq!(check_name("Cafe\u{301}.txt", &entries, None), Err(NameProblem::Taken));
    assert_eq!(
        check_name("Cafe\u{301}.txt", &entries, Some("Caf\u{e9}.txt")),
        Ok("Cafe\u{301}.txt".into()),
        "only how its accent is written"
    );
}

#[test]
fn a_taken_name_gets_a_number() {
    let taken = ["a.txt", "a (2).txt", "folder", ".bashrc"];
    let is_taken = |n: &str| taken.contains(&n);
    assert_eq!(free_name("b.txt", is_taken), "b.txt");
    assert_eq!(free_name("a.txt", is_taken), "a (3).txt");
    assert_eq!(free_name("folder", is_taken), "folder (2)");
    assert_eq!(free_name(".bashrc", is_taken), ".bashrc (2)", "a dot file has no extension to keep");
}

#[test]
fn local_names_are_ones_windows_takes() {
    assert_eq!(local_name("what?.txt"), "what_.txt");
    assert_eq!(local_name("CON.txt"), "_CON.txt");
    assert_eq!(local_name("ends with dot."), "ends with dot");
    assert_eq!(local_name("Makefile"), "Makefile", "no extension is added");
}

/// An automatic update would end it halfway.
#[test]
fn a_save_or_send_on_the_files_page_counts_as_a_copy() {
    super::jobs::advance(0, 0, 64);
    assert!(moving::FOLDER.is_moving(None, Instant::now()));
}

#[test]
fn one_job_at_a_time_with_its_progress() {
    let mut s = State::default();
    let (first, stop) = s.begin_job(JobKind::Save, "a".into()).unwrap();
    assert!(s.begin_job(JobKind::Open, "b".into()).is_none(), "the second waits for the first");
    s.job_mut(first).unwrap().files = 2;
    let start = s.job.as_ref().unwrap().shown_at;
    assert!(!s.advance(first, 0, 10, start), "not shown again straight away");
    assert!(s.advance(first, 0, 10, start + PROGRESS_EVERY), "shown after a moment");
    assert!(!s.advance(first + 1, 1, 0, start), "someone else's progress changes nothing");
    assert!(s.advance(first, 2, 0, start + PROGRESS_EVERY), "the last file shows at once");
    let job = s.job.as_ref().unwrap();
    assert_eq!((job.files_done, job.bytes_done), (2, 20));
    assert!(!stop.is_cancelled());
    assert!(!s.finish_job(first + 1));
    assert!(s.finish_job(first));
    assert!(!s.finish_job(first), "a job ends once");
    let (second, _) = s.begin_job(JobKind::Open, "b".into()).unwrap();
    assert_ne!(first, second);
}

#[test]
fn the_rows_follow_the_options() {
    let mut s = State::default();
    s.folder.entries = vec![file("b.txt", 1, 1), dir(".cache"), file("a.txt", 1, 1)];
    s.relist();
    assert_eq!((s.shown_count, s.hidden_count), (2, 1));
    let rows: Value = serde_json::from_str(&s.rows).unwrap();
    assert_eq!(rows[0]["name"], "a.txt");
    s.options.query = "b".into();
    s.relist();
    assert_eq!(s.shown_count, 1);
    s.options.show_hidden = true;
    s.options.query.clear();
    s.relist();
    assert_eq!((s.shown_count, s.hidden_count), (3, 0));
    assert_eq!(s.find("a.txt").map(|e| e.size), Some(1));
    s.folder.path = "Download".into();
    assert!(s.find("a.txt").is_none(), "paths are in the folder shown");
    assert!(s.find("Download/a.txt").is_some());
}

#[test]
fn a_drop_names_around_whats_there_and_walks_folders() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    let album = base.join("Album");
    std::fs::create_dir_all(album.join("Inner")).unwrap();
    std::fs::write(base.join("notes.txt"), b"hello").unwrap();
    std::fs::write(album.join("one.jpg"), b"12").unwrap();
    std::fs::write(album.join("Inner").join("two.jpg"), b"123").unwrap();

    let plan = plan_upload(
        &[base.join("notes.txt"), album.clone(), base.join("missing.bin")],
        "Download",
        &["NOTES.txt".into()],
    );
    assert_eq!(plan.dirs, ["Download/Album", "Download/Album/Inner"]);
    let remotes: Vec<&str> = plan.files.iter().map(|f| f.remote.as_str()).collect();
    assert_eq!(remotes, ["Download/notes (2).txt", "Download/Album/Inner/two.jpg", "Download/Album/one.jpg"]);
    assert_eq!(plan.files[0].size, 5);
    assert_eq!(plan.left_out, 1, "the file that isn't there");

    let root = plan_upload(&[base.join("notes.txt")], "", &[]);
    assert_eq!(root.files[0].remote, "notes.txt", "the phone's root");
}

/// The phone takes both ways to write an accent for one name, and would put the
/// file sent in place of its own.
#[test]
fn a_name_with_its_accents_written_another_way_is_taken() {
    let temp = tempfile::tempdir().unwrap();
    let (one, two) = ("R\u{e9}sum\u{e9}", "Re\u{301}sume\u{301}");
    for (here, there) in [(one, two), (two, one)] {
        let source = temp.path().join(format!("{here}.pdf"));
        std::fs::write(&source, b"mine").unwrap();
        let plan = plan_upload(&[source], "Documents", &[format!("{there}.pdf").to_uppercase()]);
        let remote = &plan.files[0].remote;
        assert!(remote.ends_with(" (2).pdf"), "{remote}");

        let moving = format!("Download/{here}.pdf");
        let plan = plan_move(std::slice::from_ref(&moving), "Documents", &[format!("{there}.pdf")]);
        assert_eq!(plan, [(moving, format!("Documents/{here} (2).pdf"))]);
    }

    let mut taken = HashSet::new();
    let first = reserve(temp.path(), &format!("{one}.txt"), &mut taken);
    let second = reserve(temp.path(), &format!("{two}.txt"), &mut taken);
    assert_eq!(first.file_name().unwrap().to_str(), Some(format!("{one}.txt").as_str()));
    assert_eq!(second.file_name().unwrap().to_str(), Some(format!("{two} (2).txt").as_str()));

    // Both in one folder, where this PC keeps them apart.
    let album = temp.path().join("Album");
    std::fs::create_dir(&album).unwrap();
    for name in [one, two] {
        std::fs::write(album.join(name), name).unwrap();
    }
    let here = std::fs::read_dir(&album).unwrap().count();
    let plan = plan_upload(&[album], "Documents", &[]);
    let remotes: HashSet<String> = plan.files.iter().map(|f| name_key(&f.remote)).collect();
    assert_eq!((plan.files.len(), remotes.len()), (here, here));
}

#[test]
fn a_typed_path_reads_as_the_phone_names_it() {
    assert_eq!(typed_path("DCIM/Camera").as_deref(), Some("DCIM/Camera"));
    assert_eq!(typed_path("  /DCIM/Camera/ ").as_deref(), Some("DCIM/Camera"), "slashes around it go");
    assert_eq!(typed_path("\\DCIM\\Screenshots").as_deref(), Some("DCIM/Screenshots"), "Windows slashes");
    assert_eq!(typed_path("\"/sdcard/Download\"").as_deref(), Some("Download"), "quotes and /sdcard");
    assert_eq!(typed_path("/storage/emulated/0/Pictures//Saved").as_deref(), Some("Pictures/Saved"));
    assert_eq!(typed_path("/Storage/Self/Primary/Music").as_deref(), Some("Music"), "any case");
    assert_eq!(typed_path("/mnt/sdcard").as_deref(), Some(""), "the root");
    assert_eq!(typed_path("/").as_deref(), Some(""));
    assert_eq!(typed_path("").as_deref(), Some(""));
    assert_eq!(
        typed_path("/storage/emulated/legacy/DCIM").as_deref(),
        Some("storage/emulated/legacy/DCIM"),
        "only a numbered user is the root"
    );
    assert_eq!(typed_path("sdcardfolder/x").as_deref(), Some("sdcardfolder/x"), "a whole name only");
    assert_eq!(typed_path("DCIM/../Android"), None, "no way out");
    assert_eq!(typed_path("./DCIM"), None);
    assert_eq!(typed_path(&"a/".repeat(40)), None, "too deep");
    assert_eq!(shown_path("DCIM/Camera"), "/DCIM/Camera");
    assert_eq!(shown_path(""), "/");
}

#[test]
fn a_typed_path_answers_only_while_nothing_else_was_opened() {
    let mut s = State { folder: Folder { path: "/DCIM".into(), ..Folder::default() }, ..State::default() };
    let first = s.ask_typed();
    assert!(s.typed_still_wanted(0, first));
    s.navigated("/DCIM", true);
    assert!(s.typed_still_wanted(0, first), "a refresh of the folder shown leaves it");
    let second = s.ask_typed();
    assert!(!s.typed_still_wanted(0, first), "a second path typed replaces the first");
    assert!(s.typed_still_wanted(0, second));
    s.navigated("/Music", false);
    assert!(!s.typed_still_wanted(0, second), "opening another folder replaces it");
    let third = s.ask_typed();
    assert!(!s.typed_still_wanted(1, third), "another phone drops it");
}

#[test]
fn a_move_names_around_whats_there_and_never_into_itself() {
    let paths = vec![
        "Download/report.pdf".to_owned(),
        "Download/Receipts".to_owned(),
        "Download/Report.PDF".to_owned(),
        "Download/report.pdf".to_owned(),
        "Documents/keep.txt".to_owned(),
        "../escape".to_owned(),
    ];
    let plan = plan_move(&paths, "Documents", &["REPORT.pdf".into()]);
    assert_eq!(
        plan,
        [
            ("Download/report.pdf".to_owned(), "Documents/report (2).pdf".to_owned()),
            ("Download/Receipts".to_owned(), "Documents/Receipts".to_owned()),
            ("Download/Report.PDF".to_owned(), "Documents/Report (3).PDF".to_owned()),
        ],
        "taken names get a number; the same path once; what's there already and bad paths stay"
    );
    // A folder can't go into itself or a folder in it.
    assert!(plan_move(&["Download".into()], "Download", &[]).is_empty());
    assert!(plan_move(&["Download".into()], "Download/Receipts", &[]).is_empty());
    assert_eq!(
        plan_move(&["Download".into()], "Downloads", &[]),
        [("Download".to_owned(), "Downloads/Download".to_owned())],
        "a folder whose name only starts the same"
    );
    // To the root.
    assert_eq!(plan_move(&["DCIM/a.jpg".into()], "", &[]), [("DCIM/a.jpg".to_owned(), "a.jpg".to_owned())]);
}

#[test]
fn a_move_says_what_happened() {
    let one =
        MoveReport { moved: 1, single: Some("a.jpg".into()), to: "/DCIM".into(), ..MoveReport::default() };
    assert_eq!(one.message().as_deref(), Some("Moved a.jpg to /DCIM."));
    let some = MoveReport { moved: 2, failed: 1, to: "/DCIM".into(), ..MoveReport::default() };
    assert_eq!(some.message().as_deref(), Some("Moved 2 items to /DCIM. 1 couldn't be moved."));
    assert_eq!(MoveReport::default().message(), None, "nothing done, nothing said");
}

#[test]
fn a_delete_says_what_happened() {
    let report = DeleteReport { trashed: 2, ..DeleteReport::default() };
    assert!(report.message().is_some());
    assert_eq!(DeleteReport::default().message(), None, "nothing done, nothing said");
    let report = DeleteReport { untrashable: vec!["a.pdf".into()], ..DeleteReport::default() };
    assert_eq!(report.message(), None, "what waits is asked about in the list");
}

#[test]
fn reserve_avoids_case_only_collisions_and_dangling_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let mut taken = HashSet::new();

    // Files and folders differing only in case get numbered names so saving on
    // Windows or macOS never silently overwrites or merges them.
    let first = reserve(dir.path(), "Notes.txt", &mut taken);
    let second = reserve(dir.path(), "notes.txt", &mut taken);
    assert_eq!(first, dir.path().join("Notes.txt"));
    assert_eq!(second, dir.path().join("notes (2).txt"));

    let folder_a = reserve(dir.path(), "Work", &mut taken);
    let folder_b = reserve(dir.path(), "work", &mut taken);
    assert_eq!(folder_a, dir.path().join("Work"));
    assert_eq!(folder_b, dir.path().join("work (2)"));

    // A dangling symlink (or broken NTFS junction on Windows) is treated as
    // occupied rather than overwritten/followed.
    let link = dir.path().join("report.txt");
    let missing_target = dir.path().join("nonexistent-target.txt");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&missing_target, &link).unwrap();
        assert!(!link.exists());
        let reserved = reserve(dir.path(), "report.txt", &mut taken);
        assert_eq!(reserved, dir.path().join("report (2).txt"));
    }
    #[cfg(windows)]
    {
        let target_dir = dir.path().join("temp-junction-target");
        std::fs::create_dir(&target_dir).unwrap();
        let junction = dir.path().join("linked-folder");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&target_dir)
            .status()
            .unwrap();
        assert!(status.success());
        std::fs::remove_dir(&target_dir).unwrap();
        assert!(!junction.exists(), "junction target is gone");
        let reserved = reserve(dir.path(), "linked-folder", &mut taken);
        assert_eq!(reserved, dir.path().join("linked-folder (2)"));
        if std::os::windows::fs::symlink_file(&missing_target, &link).is_ok() {
            let reserved = reserve(dir.path(), "report.txt", &mut taken);
            assert_eq!(reserved, dir.path().join("report (2).txt"));
        }
    }
}

#[tokio::test]
async fn open_exclusive_dest_refuses_existing_file_and_dangling_symlink_without_touching_them() {
    let dir = tempfile::tempdir().unwrap();
    let existing = dir.path().join("keep.txt");
    std::fs::write(&existing, b"original").unwrap();

    let mut created = false;
    let err = open_exclusive_dest(dir.path(), &existing, &mut created).await.unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert!(!created, "pre-existing file must not be marked created for error cleanup");
    assert_eq!(std::fs::read(&existing).unwrap(), b"original");

    let fresh = dir.path().join("sub").join("fresh.txt");
    let _file = open_exclusive_dest(dir.path(), &fresh, &mut created).await.unwrap();
    assert!(created);

    let outside = dir.path().join("outside-target.txt");
    let dangling = dir.path().join("dangling.txt");
    let created_file_link = {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, &dangling).unwrap();
            true
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_file(&outside, &dangling).is_ok()
        }
    };
    if created_file_link {
        let mut link_created = false;
        let err = open_exclusive_dest(dir.path(), &dangling, &mut link_created).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert!(!link_created);
        assert!(!outside.exists(), "dangling symlink target must never be created");
    }
}

#[tokio::test]
async fn ensure_dir_under_and_open_exclusive_dest_refuse_dir_symlinks_and_junctions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("dest");
    let outside = dir.path().join("outside");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&outside).unwrap();

    let linked = root.join("linked");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &linked).unwrap();
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&linked)
            .arg(&outside)
            .status()
            .unwrap();
        assert!(status.success());
    }

    assert!(ensure_dir_under(&root, &linked).await.is_err());
    assert!(ensure_dir_under(&root, &linked.join("nested")).await.is_err());
    assert!(!outside.join("nested").exists(), "must not create directories through a symlink/junction");

    let mut created = false;
    let err = open_exclusive_dest(&root, &linked.join("escape.txt"), &mut created).await.unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert!(!created);
    assert!(!outside.join("escape.txt").exists(), "must not write files through a symlink/junction");

    let err = open_exclusive_dest(&root, &linked.join("nested").join("escape.txt"), &mut created)
        .await
        .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert!(!created);
    assert!(!outside.join("nested").exists());

    // Normal nested directories under `root` still succeed one level at a time.
    let nested = root.join("a").join("b");
    ensure_dir_under(&root, &nested).await.unwrap();
    assert!(nested.is_dir());
}

/// The name a copy gets here decides, not the phone's: Windows drops dots and
/// spaces at its end.
#[test]
fn only_documents_pictures_sound_and_video_open_from_the_phone() {
    for name in [
        "setup.exe",
        "invoice.pdf.exe.",
        "setup.exe ",
        "a.exe . .",
        "RUN.BAT",
        "macro.docm",
        "disk.iso",
        "page.chm",
    ] {
        assert!(runs_code(name), "{name}");
        assert!(!opens_here(name), "{name}");
    }
    for name in
        ["report.pdf", "Notes.TXT", "budget.xlsx", "photo.HEIC", "clip.3gp", "song.opus", "report.pdf. "]
    {
        assert!(opens_here(name), "{name}");
    }
    // Not known to run anything, and not known to be safe either.
    for name in ["README", "drawing.svg", "page.html", "backup.zip", "app.apk", ".exe", "a.xyz"] {
        assert!(!opens_here(name), "{name}");
    }
}

#[test]
fn a_photo_is_known_by_its_name_here() {
    for name in ["IMG_1.jpg", "IMG_2.HEIC", "clip.mp4", "raw.dng", "shot.CR3"] {
        assert!(is_picture_or_video(name), "{name}");
    }
    for name in ["IMG_2041.jpg.js", "IMG_1.jpg.exe.", "photo", "photo.svg", "photo.docm", "song.mp3"] {
        assert!(!is_picture_or_video(name), "{name}");
    }
}

#[test]
fn many_picked_files_are_found_in_one_pass_in_their_order() {
    let mut s = State::default();
    s.folder.path = "DCIM/Camera".into();
    s.folder.entries = vec![file("a.jpg", 1, 1), file("b.jpg", 2, 1), dir("Trip")];
    let paths: Vec<String> = [
        "DCIM/Camera/Trip",
        "DCIM/Camera/a.jpg",
        "DCIM/Camera/gone.jpg",
        "DCIM/a.jpg",
        "DCIM/Camera/Trip/x.jpg",
    ]
    .map(String::from)
    .to_vec();
    let found = s.find_all(&paths);
    assert_eq!(found.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), &paths[..2]);
    assert_eq!(found[1].1.size, 1);
    assert_eq!(s.find("DCIM/Camera/b.jpg").unwrap().size, 2);
    assert!(s.find("DCIM/Camera").is_none());
    assert!(s.find("DCIM/Camera2/b.jpg").is_none());
    s.folder.path = String::new();
    assert_eq!(s.find("a.jpg").unwrap().name, "a.jpg");
}

#[test]
fn a_date_no_pc_has_leaves_the_copy_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.jpg");
    std::fs::write(&path, b"jpg").unwrap();
    // Microseconds where milliseconds belong, and the largest number there is.
    for date in [1_577_836_800_000_000, i64::MAX] {
        mark_and_date(&path, date);
        assert_eq!(std::fs::read(&path).unwrap(), b"jpg");
    }
}

#[test]
fn a_copy_keeps_the_phones_date_with_its_mark() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.jpg");
    std::fs::write(&path, b"jpg").unwrap();
    let taken = 1_577_836_800_000;
    mark_and_date(&path, taken);
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(modified.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(), taken as u128);
    #[cfg(windows)]
    {
        let mut stream = path.into_os_string();
        stream.push(":Zone.Identifier");
        assert!(std::fs::read_to_string(stream).unwrap().contains("ZoneId=3"));
    }
}

#[test]
fn read_only_copies_go_at_the_end_too() {
    let data = tempfile::tempdir().unwrap();
    let copy = data.path().join("cache").join("phone-files").join("0011").join("notes.txt");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::write(&copy, b"from the phone").unwrap();
    make_read_only(&copy);
    assert!(std::fs::metadata(&copy).unwrap().permissions().readonly());
    clean_up_at(data.path());
    assert!(!data.path().join("cache").join("phone-files").exists());
}

/// Saving many files goes on after the Wi-Fi blinked, also when it did between two of them.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_waits_for_the_phone_and_stop_ends_the_wait() {
    let two = crate::folder_sync::tests::Two::start().await;
    let (pc_id, phone_id) = (two.pc.device_id(), two.phone_id);
    let photo = vec![7u8; 300_000];
    let there = two.phone_root.path().join("a.jpg");
    std::fs::write(&there, &photo).unwrap();
    let date = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    std::fs::OpenOptions::new().write(true).open(&there).unwrap().set_modified(date).unwrap();

    let here = tempfile::tempdir().unwrap();
    let dest = here.path().join("Trip").join("a.jpg");
    let read = async |stop: &CancellationToken| {
        let reading = read_to_file(&two.pc, phone_id, "a.jpg".into(), here.path(), &dest, 0, stop);
        tokio::time::timeout(Duration::from_secs(60), reading).await.expect("it ends")
    };
    let offline = async || {
        two.phone.set_reconnect(pc_id, false).unwrap();
        for _ in 0..2_000 {
            if two.pc.session_epoch(&phone_id).is_none() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the phone stays connected");
    };

    offline().await;
    let stop = CancellationToken::new();
    let stopping = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(dest.exists(), "it waits, with its place taken");
        let at = Instant::now();
        stop.cancel();
        at
    };
    let (ended, stopped_at) = tokio::join!(read(&stop), stopping);
    assert!(matches!(ended, Err(Failed::Stopped)), "{ended:?}");
    assert!(stopped_at.elapsed() < Duration::from_secs(5), "at once");
    assert!(!dest.exists(), "nothing is left of it");

    let back = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        two.phone.set_reconnect(pc_id, true).unwrap();
    };
    let going = CancellationToken::new();
    let (ended, ()) = tokio::join!(read(&going), back);
    ended.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), photo);
    assert_eq!(std::fs::metadata(&dest).unwrap().modified().unwrap(), date);

    // A file that's there already is neither replaced nor removed.
    let taken = read(&CancellationToken::new()).await;
    assert!(matches!(taken, Err(Failed::Error(Error::Io(_)))), "{taken:?}");
    assert_eq!(std::fs::read(&dest).unwrap(), photo);
    two.stop().await;
}
