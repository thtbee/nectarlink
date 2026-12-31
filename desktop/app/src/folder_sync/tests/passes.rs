// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whole passes between a PC and a phone where something goes wrong or
//! changes on the way: no file is lost without a copy.

use super::*;

const MODES: [&str; 3] = [MODE_TWO_WAY, MODE_PHONE_TO_PC, MODE_PC_TO_PHONE];

fn locked_on_pc(dir: &Path) -> DirEntries {
    if dir.file_name().is_some_and(|name| name == "locked") {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    read_dir(dir)
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn text(root: &Path, rel: &str) -> Option<String> {
    std::fs::read_to_string(root.join(rel)).ok()
}

/// Every file under `root`, by its path.
fn files(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
        for item in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
            let name = format!("{prefix}{}", item.file_name().to_string_lossy());
            if item.file_type().unwrap().is_dir() {
                walk(&item.path(), &format!("{name}/"), out);
            } else {
                out.push(name);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, "", &mut out);
    out.sort();
    out
}

/// One rule on its own folders on both sides.
struct Folders<'a> {
    two: &'a Two,
    rule: FolderSyncRule,
    pc: PathBuf,
    phone: PathBuf,
    records: Baseline,
    /// What the last pass put on the disk before it copied anything: all that's
    /// left if the app is killed before the pass ends.
    saved_first: Option<Baseline>,
}

impl<'a> Folders<'a> {
    fn new(two: &'a Two, folder: &str, mode: &str, remove_deleted: bool) -> Self {
        let (pc, phone) = (two.pc_sync.path().join(folder), two.phone_root.path().join(folder));
        std::fs::create_dir_all(&pc).unwrap();
        std::fs::create_dir_all(&phone).unwrap();
        let rule = FolderSyncRule {
            id: folder.into(),
            phone_id: two.phone_id.to_string(),
            phone_folder: folder.into(),
            pc_folder: pc.to_string_lossy().into_owned(),
            ..rule(mode, remove_deleted)
        };
        Folders { two, rule, pc, phone, records: Baseline::new(), saved_first: None }
    }

    async fn run(&mut self, read: fn(&Path) -> DirEntries, go_on: impl Fn(Step) -> GoOn) -> SyncReport {
        let mut pass = pass(&self.two.pc, &self.rule, &self.rule.phone_folder, &self.pc);
        pass.pc_files.read_dir = read;
        let saved = &mut self.saved_first;
        *saved = None;
        let save = |records| {
            *saved = Some(records);
            async { true }
        };
        let (report, records, _) =
            sync_rule_pass(&pass, self.records.clone(), save, go_on, |_, _, _| {}).await;
        self.records = records.expect("both folders can be read");
        assert!(report.listing > Duration::ZERO, "it says what listing the phone took");
        SyncReport { listing: Duration::ZERO, ..report }
    }

    async fn sync(&mut self) -> SyncReport {
        self.run(read_dir, |_| GoOn::Yes).await
    }

    /// Writes `rel` on both sides alike, date included.
    fn both(&self, rel: &str, body: &str) {
        for root in [&self.pc, &self.phone] {
            write(root, rel, body);
            keep_phone_date(&root.join(rel), 1_700_000_000_000);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_folder_that_cant_be_read_loses_and_copies_nothing() {
    let two = Two::start().await;
    for (n, (mode, deletes)) in MODES.into_iter().flat_map(|m| [(m, true), (m, false)]).enumerate() {
        let mut s = Folders::new(&two, &format!("pc{n}"), mode, deletes);
        for i in 0..5 {
            s.both(&format!("locked/{i}.txt"), "kept");
        }
        s.both("gone.txt", "gone");
        s.both("other.txt", "other");
        assert_eq!(s.sync().await, SyncReport::default(), "alike on both sides, {mode}");
        assert_eq!(s.records.len(), 7);

        // One file really is deleted on the PC meanwhile, or was it moved into
        // the folder that can't be read?
        std::fs::remove_file(s.pc.join("gone.txt")).unwrap();
        let (records, on_phone) = (s.records.clone(), files(&s.phone));
        let report = s.run(locked_on_pc, |_| GoOn::Yes).await;
        assert_eq!(files(&s.phone), on_phone, "{mode} {deletes}");
        // It waits where a deletion would go across. Phone to PC, and both ways
        // without the option, bring it back as ever.
        let waits = (mode == MODE_TWO_WAY && deletes) || mode == MODE_PC_TO_PHONE;
        assert_eq!(files(&s.pc).len(), if waits { 6 } else { 7 }, "{mode} {deletes}");
        assert!(files(&s.pc).iter().all(|f| !f.contains("conflict")), "{mode} {deletes}");
        assert_eq!(report.removed, 0);
        for i in 0..5 {
            let key = format!("locked/{i}.txt");
            assert_eq!(s.records.get(&key), records.get(&key), "its record stays, {mode}");
        }

        // It can be read again: what was deleted goes, nothing else does.
        let report = s.sync().await;
        assert_eq!((report.failed, report.kept_both), (0, 0));
        let gone_everywhere = mode == MODE_TWO_WAY && deletes;
        assert_eq!(text(&s.phone, "gone.txt").is_none(), gone_everywhere, "{mode} {deletes}");
        assert_eq!(files(&s.phone).len(), if gone_everywhere { 6 } else { 7 });
    }
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_folder_that_cant_be_read_isnt_written_over() {
    let two = Two::start().await;
    for (n, (mode, deletes)) in MODES.into_iter().flat_map(|m| [(m, true), (m, false)]).enumerate() {
        let mut s = Folders::new(&two, &format!("phone{n}"), mode, deletes);
        for i in 0..5 {
            s.both(&format!("locked/{i}.txt"), "synced");
        }
        s.both("gone.txt", "gone");
        s.both("other.txt", "other");
        s.sync().await;

        write(&s.phone, "locked/0.txt", "edited on the phone");
        std::fs::remove_file(s.phone.join("gone.txt")).unwrap();
        let records = s.records.clone();
        two.locked.lock().unwrap().insert(format!("phone{n}/locked"));
        for _ in 0..2 {
            let report = s.sync().await;
            assert_eq!((report.removed, report.failed), (0, 0), "{mode} {deletes}");
            assert_eq!(text(&s.phone, "locked/0.txt").as_deref(), Some("edited on the phone"));
            assert_eq!(text(&s.pc, "locked/0.txt").as_deref(), Some("synced"));
            assert_eq!(files(&s.pc).len(), 7, "nothing leaves the PC, {mode} {deletes}");
            assert_eq!(s.records.get("locked/0.txt"), records.get("locked/0.txt"));
        }

        two.locked.lock().unwrap().clear();
        s.sync().await;
        assert_eq!(text(&s.phone, "locked/0.txt").as_deref(), Some("edited on the phone"), "{mode}");
        let on_pc = if mode == MODE_PC_TO_PHONE { "synced" } else { "edited on the phone" };
        assert_eq!(text(&s.pc, "locked/0.txt").as_deref(), Some(on_pc), "{mode}");
        assert!(files(&s.pc).iter().chain(&files(&s.phone)).all(|f| !f.contains("conflict")));
    }
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_to_pc_keeps_what_was_edited_on_the_pc() {
    let two = Two::start().await;
    let mut s = Folders::new(&two, "edits", MODE_PHONE_TO_PC, true);
    s.both("photo.jpg", "original");
    s.both("both.txt", "original");
    s.sync().await;

    // Edited on the PC alone: it stays, pass after pass.
    write(&s.pc, "photo.jpg", "cropped here");
    write(&s.pc, "both.txt", "PC's edit");
    for _ in 0..2 {
        assert_eq!(s.sync().await, SyncReport::default());
        assert_eq!(text(&s.pc, "photo.jpg").as_deref(), Some("cropped here"));
    }
    // Edited on the phone too: its version comes, the PC's is kept beside it.
    write(&s.phone, "both.txt", "the phone's edit");
    assert_eq!(s.sync().await.kept_both, 1);
    assert_eq!(text(&s.pc, "both.txt").as_deref(), Some("the phone's edit"));
    let kept = files(&s.pc).into_iter().find(|f| f.starts_with("both (conflict-")).unwrap();
    assert_eq!(text(&s.pc, &kept).as_deref(), Some("PC's edit"));
    // Deleted on the phone: the PC's own version doesn't go with it.
    std::fs::remove_file(s.phone.join("photo.jpg")).unwrap();
    assert_eq!(s.sync().await.removed, 0);
    assert_eq!(text(&s.pc, "photo.jpg").as_deref(), Some("cropped here"));
    assert_eq!(files(&s.phone), ["both.txt"], "nothing went to the phone");

    // A first pass over a folder with files of its own.
    let mut s = Folders::new(&two, "first", MODE_PHONE_TO_PC, false);
    write(&s.phone, "IMG_1.jpg", "a photo");
    write(&s.pc, "IMG_1.jpg", "another photo altogether");
    s.both("alike.jpg", "same bytes");
    keep_phone_date(&s.pc.join("alike.jpg"), 1_600_000_000_000);
    assert_eq!(s.sync().await.kept_both, 1);
    assert_eq!(text(&s.pc, "IMG_1.jpg").as_deref(), Some("a photo"));
    assert_eq!(files(&s.pc).len(), 3, "one conflict copy, none for the files alike");
    assert_eq!(s.sync().await, SyncReport::default(), "and none on later passes");
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pc_to_phone_keeps_what_was_edited_on_the_phone() {
    let two = Two::start().await;
    let mut s = Folders::new(&two, "edits", MODE_PC_TO_PHONE, false);
    s.both("notes/phone.txt", "original");
    s.both("notes/both.txt", "original");
    s.both("pc.txt", "original");
    s.sync().await;

    write(&s.phone, "notes/phone.txt", "edited on the phone");
    write(&s.phone, "notes/both.txt", "edited on the phone");
    write(&s.pc, "notes/both.txt", "edited on the PC as well");
    write(&s.pc, "pc.txt", "edited on the PC");
    let report = s.sync().await;
    assert_eq!((report.copied, report.kept_both, report.failed), (2, 1, 0));
    assert_eq!(text(&s.phone, "notes/phone.txt").as_deref(), Some("edited on the phone"));
    assert_eq!(text(&s.phone, "notes/both.txt").as_deref(), Some("edited on the PC as well"));
    assert_eq!(text(&s.phone, "pc.txt").as_deref(), Some("edited on the PC"));
    let kept = files(&s.phone).into_iter().find(|f| f.starts_with("notes/both (conflict-")).unwrap();
    assert_eq!(text(&s.phone, &kept).as_deref(), Some("edited on the phone"));
    assert_eq!(files(&s.pc).len(), 3, "nothing came to the PC");
    assert_eq!(s.sync().await, SyncReport::default());

    // A first pass over a folder with files of its own: same size or not.
    let mut s = Folders::new(&two, "first", MODE_PC_TO_PHONE, false);
    write(&s.pc, "same size.txt", "aaaa");
    write(&s.phone, "same size.txt", "bbbb");
    keep_phone_date(&s.phone.join("same size.txt"), 1_600_000_000_000);
    s.both("alike.txt", "same bytes");
    keep_phone_date(&s.phone.join("alike.txt"), 1_600_000_000_000);
    assert_eq!(s.sync().await.kept_both, 1);
    assert_eq!(text(&s.phone, "same size.txt").as_deref(), Some("aaaa"));
    assert_eq!(files(&s.phone).len(), 3, "one conflict copy, none for the files alike");
    assert_eq!(s.sync().await, SyncReport::default());
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pc_to_phone_creates_a_missing_phone_folder_on_first_sync() {
    let two = Two::start().await;
    let pc = two.pc_sync.path().join("new-target");
    let phone = two.phone_root.path().join("Backup/NewTarget");
    std::fs::create_dir_all(&pc).unwrap();
    write(&pc, "doc.txt", "from pc");
    assert!(!phone.exists(), "the phone folder isn't there yet");

    let rule = FolderSyncRule {
        id: "new-target".into(),
        phone_id: two.phone_id.to_string(),
        phone_folder: "Backup/NewTarget".into(),
        pc_folder: pc.to_string_lossy().into_owned(),
        ..rule(MODE_PC_TO_PHONE, false)
    };
    let mut pass_ref = pass(&two.pc, &rule, &rule.phone_folder, &pc);
    pass_ref.first_pass = true;
    let (report, baseline, _) =
        sync_rule_pass(&pass_ref, Baseline::new(), |_| async { true }, |_| GoOn::Yes, |_, _, _| {}).await;
    assert_eq!((report.copied, report.failed, report.unreadable), (1, 0, 0));
    assert!(report.listing > Duration::ZERO);
    assert_eq!(text(&phone, "doc.txt").as_deref(), Some("from pc"));
    assert!(baseline.is_some(), "first pass completes");

    // Once a rule has completed its initial pass, a vanished phone folder is
    // reported unreadable rather than silently recreated (e.g. an unmounted SD
    // card), even if its saved baseline is currently empty.
    pass_ref.first_pass = false;
    std::fs::remove_dir_all(&phone).unwrap();
    let (report, baseline2, notes) =
        sync_rule_pass(&pass_ref, Baseline::new(), |_| async { true }, |_| GoOn::Yes, |_, _, _| {}).await;
    assert_eq!((report.copied, report.unreadable), (0, 1));
    assert!(baseline2.is_none());
    assert!(notes.is_some());
    assert!(!phone.exists());
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_file_that_changes_during_a_pass_is_left_for_the_next() {
    let two = Two::start().await;
    let mut s = Folders::new(&two, "during", MODE_TWO_WAY, true);
    for name in ["edited.txt", "deleted here.txt", "back.txt", "other.txt"] {
        s.both(name, "synced");
    }
    s.sync().await;

    // The PC's edit is about to replace the phone's file, and the PC's
    // deletion about to remove another, when both change on the phone.
    write(&s.pc, "edited.txt", "the PC's edit");
    std::fs::remove_file(s.pc.join("deleted here.txt")).unwrap();
    std::fs::remove_file(s.pc.join("back.txt")).unwrap();
    let (pc, phone) = (s.pc.clone(), s.phone.clone());
    let report = s
        .run(read_dir, move |_| {
            write(&phone, "edited.txt", "edited on the phone meanwhile");
            write(&phone, "deleted here.txt", "written on meanwhile");
            // Saved by a program that writes a new file.
            write(&pc, "back.txt", "saved again on the PC");
            GoOn::Yes
        })
        .await;
    assert_eq!((report.copied, report.removed, report.failed), (0, 0, 0));
    assert_eq!(text(&s.phone, "edited.txt").as_deref(), Some("edited on the phone meanwhile"));
    assert_eq!(text(&s.phone, "deleted here.txt").as_deref(), Some("written on meanwhile"));
    assert_eq!(text(&s.phone, "back.txt").as_deref(), Some("synced"));

    // The next pass sorts them out: both edits kept, the others copied.
    let report = s.sync().await;
    assert_eq!((report.copied, report.kept_both, report.removed), (3, 1, 0));
    assert_eq!(text(&s.pc, "edited.txt").as_deref(), Some("edited on the phone meanwhile"));
    assert_eq!(text(&s.pc, "deleted here.txt").as_deref(), Some("written on meanwhile"));
    assert_eq!(text(&s.phone, "back.txt").as_deref(), Some("saved again on the PC"));
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_waits_between_two_files_of_a_pass() {
    let two = Two::start().await;
    let mut s = Folders::new(&two, "update", MODE_TWO_WAY, true);
    write(&s.pc, "to the phone.txt", "from the PC");
    write(&s.phone, "to the PC.txt", "from the phone");
    let moving = std::cell::Cell::new(false);
    let report = s
        .run(read_dir, |_| {
            // Asked before each file: the first has gone across by the second.
            moving.set(SYNC.is_moving(two.pc.storage_moved_at(), Instant::now()));
            GoOn::Yes
        })
        .await;
    assert_eq!((report.copied, report.failed), (2, 0));
    assert!(moving.get());
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deletions_go_across_only_while_the_rule_says_so() {
    let two = Two::start().await;
    let mut s = Folders::new(&two, "deletes", MODE_TWO_WAY, true);
    for name in ["from pc.txt", "from phone.txt", "other.txt"] {
        s.both(name, "synced");
    }
    s.sync().await;
    std::fs::remove_file(s.pc.join("from pc.txt")).unwrap();
    std::fs::remove_file(s.phone.join("from phone.txt")).unwrap();

    // The option was turned off while the pass ran.
    let off = [FolderSyncRule { remove_deleted: false, ..s.rule.clone() }];
    let rule = s.rule.clone();
    let go_on = |step| if rule_goes_on(&rule, &off, step) { GoOn::Yes } else { GoOn::Stop };
    assert_eq!(s.run(read_dir, go_on).await.removed, 0);
    assert_eq!((files(&s.phone).len(), files(&s.pc).len()), (2, 2));

    assert_eq!(s.sync().await.removed, 2);
    assert_eq!((files(&s.phone).len(), files(&s.pc).len()), (1, 1));
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phones_trash_stays_on_the_phone_with_dotfiles_on() {
    let two = Two::start().await;
    let mut s = Folders::new(&two, "Camera", MODE_TWO_WAY, true);
    s.rule.include_dotfiles = true;
    for name in ["a.jpg", "b.jpg", ".note"] {
        s.both(name, "old");
    }
    s.sync().await;
    std::fs::remove_file(s.pc.join("a.jpg")).unwrap();
    assert_eq!(s.sync().await.removed, 1);
    let trashed = ".trashed-1800000000-a.jpg";
    assert_eq!(files(&s.phone), [".note", trashed, "b.jpg"], "the phone put it in its trash");
    assert_eq!(s.sync().await, SyncReport::default());
    assert_eq!(files(&s.pc), [".note", "b.jpg"], "and it doesn't come back from there");

    // Copied and recorded by an earlier version. Gone from one side, it stays on the other.
    let (gone_here, gone_there) = (".trashed-1700000000-c.jpg", ".trashed-1700000000-d.jpg");
    write(&s.phone, gone_here, "old");
    write(&s.pc, gone_there, "old");
    let date = 1_700_000_000_000;
    for (root, name) in [(&s.phone, gone_here), (&s.pc, gone_there)] {
        keep_phone_date(&root.join(name), date);
        s.records.insert(sync_key(name), Synced::new(3, date, date));
    }
    assert_eq!(s.sync().await, SyncReport::default());
    assert_eq!(files(&s.phone), [".note", gone_here, trashed, "b.jpg"]);
    assert_eq!(files(&s.pc), [".note", gone_there, "b.jpg"]);
    assert!(!s.records.contains_key(gone_here) && !s.records.contains_key(gone_there));
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_the_bin_cant_take_stays_on_the_pc() {
    let two = Two::start().await;
    for mode in [MODE_TWO_WAY, MODE_PHONE_TO_PC] {
        let mut s = Folders::new(&two, mode, mode, true);
        s.both("video.mp4", "synced");
        s.both("other.txt", "synced");
        s.sync().await;
        std::fs::remove_file(s.phone.join("video.mp4")).unwrap();
        for _ in 0..2 {
            let mut pass = pass(&two.pc, &s.rule, &s.rule.phone_folder, &s.pc);
            pass.pc_files.remove = |_| Err(NotRecycled::NoBin);
            let (report, records, notes) =
                sync_rule_pass(&pass, s.records.clone(), |_| async { true }, |_| GoOn::Yes, |_, _, _| {})
                    .await;
            assert_eq!((report.no_bin, report.removed, report.copied), (1, 0, 0), "{mode}");
            s.records = records.unwrap();
            let notes = notes.unwrap();
            assert!(notes.warns() && notes.text().contains("Recycle Bin"), "its row says so");
            assert_eq!(text(&s.pc, "video.mp4").as_deref(), Some("synced"));
            assert_eq!(files(&s.phone), ["other.txt"], "and it doesn't go back to the phone");
        }
    }
    two.stop().await;
}

/// Lets a pass bring back `copies` of the `missing` files to `emptied` before the phone goes
/// away. By the files that are there: how often a copy asks whether to go on is its own affair.
fn stops_after(copies: usize, missing: usize, emptied: &Path) -> impl Fn(Step) -> GoOn {
    move |_| {
        let back = (0..missing).filter(|i| emptied.join(format!("{i:02}.txt")).exists()).count();
        if back < copies { GoOn::Yes } else { GoOn::WaitForWifi }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pass_cut_short_while_files_come_back_deletes_nothing_later() {
    let two = Two::start().await;
    // How many go missing, of how many, and how many come back before the phone
    // goes away: all of them, and most of them at once.
    let cases = [(20, 20, 12), (18, 30, 8)];
    let runs = cases.into_iter().flat_map(|case| {
        [(true, false), (true, true), (false, false), (false, true)]
            .map(|(on_pc, killed)| (case, on_pc, killed))
    });
    for (n, ((missing, all, back), on_pc, killed)) in runs.enumerate() {
        let what = format!("{missing} of {all}, on the PC: {on_pc}, killed: {killed}");
        let mut s = Folders::new(&two, &format!("back{n}"), MODE_TWO_WAY, true);
        for i in 0..all {
            s.both(&format!("{i:02}.txt"), &format!("document {i}"));
        }
        s.sync().await;
        assert_eq!(s.records.len(), all);
        let emptied = if on_pc { s.pc.clone() } else { s.phone.clone() };
        for i in 0..missing {
            std::fs::remove_file(emptied.join(format!("{i:02}.txt"))).unwrap();
        }

        let report = s.run(read_dir, stops_after(back, missing, &emptied)).await;
        assert_eq!((report.copied, report.removed, report.held_back), (back, 0, 1), "{what}");
        let saved = s.saved_first.take().expect("saved before the first copy");
        assert!((0..missing).all(|i| !saved.contains_key(&format!("{i:02}.txt"))), "{what}");
        if killed {
            s.records = saved;
        }
        // The phone goes away again at once, then stays.
        s.run(read_dir, stops_after(0, missing, &emptied)).await;
        let report = s.sync().await;
        assert_eq!((report.removed, report.failed, report.kept_both), (0, 0, 0), "{what}");
        for root in [&s.pc, &s.phone] {
            assert_eq!(files(root).len(), all, "{what}");
            assert_eq!(text(root, "00.txt").as_deref(), Some("document 0"));
        }
        assert_eq!(s.records.len(), all, "{what}");

        // One the user deletes now still goes across.
        std::fs::remove_file(emptied.join("03.txt")).unwrap();
        assert_eq!(s.sync().await.removed, 1, "{what}");
        assert!(s.saved_first.is_none(), "nothing came back");
        assert_eq!((files(&s.pc).len(), files(&s.phone).len()), (all - 1, all - 1), "{what}");
    }
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_cant_come_back_stays_on_the_other_side() {
    let two = Two::start().await;
    for on_pc in [true, false] {
        let folder = if on_pc { "stuck-pc" } else { "stuck-phone" };
        let mut s = Folders::new(&two, folder, MODE_TWO_WAY, true);
        for i in 0..5 {
            s.both(&format!("{i}.txt"), "kept");
        }
        s.both("sub/hidden.txt", "kept");
        s.sync().await;
        let (emptied, whole) =
            if on_pc { (s.pc.clone(), s.phone.clone()) } else { (s.phone.clone(), s.pc.clone()) };
        for file in files(&emptied) {
            std::fs::remove_file(emptied.join(file)).unwrap();
        }
        two.locked.lock().unwrap().insert(format!("{folder}/3.txt"));
        if on_pc {
            // Can't be listed meanwhile, so it doesn't come back with the others.
            two.locked.lock().unwrap().insert(format!("{folder}/sub"));
        }

        let first = s.sync().await;
        assert_eq!((first.copied, first.failed), (if on_pc { 4 } else { 5 }, 1));
        two.locked.lock().unwrap().remove(&format!("{folder}/sub"));
        for _ in 0..2 {
            let report = s.sync().await;
            assert_eq!((report.removed, report.failed), (0, 1), "{folder}");
            assert_eq!(files(&whole).len(), 6, "{folder}");
            assert_eq!(files(&emptied).len(), 5, "{folder}");
        }

        two.locked.lock().unwrap().clear();
        assert_eq!(s.sync().await.copied, 1);
        assert_eq!(files(&emptied), files(&whole));
    }
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn records_nothing_vouches_for_delete_nothing() {
    let two = Two::start().await;
    for (n, mode) in [MODE_TWO_WAY, MODE_PHONE_TO_PC].into_iter().enumerate() {
        let mut s = Folders::new(&two, &format!("doubt{n}"), mode, true);
        for name in ["gone here.txt", "gone there.txt", "locked/a.txt", "stays.txt"] {
            s.both(name, "kept");
        }
        s.sync().await;
        // What an older version's pass left when it was cut short, with nothing
        // to tell it from what the user deleted.
        std::fs::remove_file(s.pc.join("gone here.txt")).unwrap();
        std::fs::remove_file(s.phone.join("gone there.txt")).unwrap();
        two.locked.lock().unwrap().insert(format!("doubt{n}/locked"));
        let pass = Pass { doubtful: true, ..pass(&two.pc, &s.rule, &s.rule.phone_folder, &s.pc) };
        let (report, records, _) =
            sync_rule_pass(&pass, s.records.clone(), |_| async { true }, |_| GoOn::Yes, |_, _, _| {}).await;
        assert_eq!((report.removed, report.failed), (0, 0), "{mode}");
        s.records = records.unwrap();
        assert!(!s.records.contains_key("locked/a.txt"), "nobody can say about this one now");
        two.locked.lock().unwrap().clear();

        std::fs::remove_file(s.pc.join("locked/a.txt")).unwrap();
        assert_eq!(s.sync().await.removed, 0, "{mode}");
        assert_eq!(files(&s.pc).len(), 4, "{mode}");
        assert_eq!(files(&s.phone).len(), if mode == MODE_TWO_WAY { 4 } else { 3 }, "{mode}");
        // From here on a deletion is one again.
        std::fs::remove_file(s.phone.join("stays.txt")).unwrap();
        assert_eq!(s.sync().await.removed, 1, "{mode}");
        assert_eq!(text(&s.pc, "stays.txt"), None);
    }
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_emptied_phone_folder_never_empties_the_pcs_later() {
    let two = Two::start().await;
    // Emptied, or most of it gone at once.
    for (n, left) in [0, 5].into_iter().enumerate() {
        let mut s = Folders::new(&two, &format!("emptied{n}"), MODE_PHONE_TO_PC, true);
        let all = if left == 0 { 6 } else { 20 };
        for i in 0..all {
            s.both(&format!("{i:02}.jpg"), "photo");
        }
        s.sync().await;
        for i in left..all {
            std::fs::remove_file(s.phone.join(format!("{i:02}.jpg"))).unwrap();
        }
        assert_eq!(s.sync().await.removed, 0);
        // New photos make it look like an ordinary folder again.
        for i in 0..30 {
            write(&s.phone, &format!("new {i}.jpg"), "new");
        }
        for _ in 0..2 {
            assert_eq!(s.sync().await.removed, 0);
        }
        assert_eq!(files(&s.pc).len(), all + 30);
        std::fs::remove_file(s.phone.join("new 1.jpg")).unwrap();
        assert_eq!(s.sync().await.removed, 1, "one deleted since");
    }
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_the_drive_has_no_room_for_isnt_brought_over() {
    const MIB: u64 = 1024 * 1024;
    let two = Two::start().await;
    let mut s = Folders::new(&two, "room", MODE_TWO_WAY, true);
    write(&s.phone, "a big one.mp4", &"x".repeat(2 * MIB as usize));
    write(&s.phone, "small.txt", "small");
    write(&s.pc, "from here.txt", "goes to the phone");
    for _ in 0..2 {
        let mut pass = pass(&two.pc, &s.rule, &s.rule.phone_folder, &s.pc);
        pass.retry_failed = false;
        pass.pc_files.free_space = |_| Some(65 * MIB);
        let (report, records, notes) =
            sync_rule_pass(&pass, s.records.clone(), |_| async { true }, |_| GoOn::Yes, |_, _, _| {}).await;
        assert_eq!((report.no_room, report.failed), (1, 0));
        assert!(!found_work(&SyncReport { copied: 0, ..report }), "it isn't looked for more often");
        let notes = notes.unwrap();
        assert!(notes.warns() && notes.text().contains("room"), "{}", notes.text());
        assert_ne!(report_text(&SyncReport { copied: 0, ..report }), report_text(&SyncReport::default()));
        s.records = records.unwrap();
        assert_eq!(files(&s.pc), ["from here.txt", "small.txt"]);
        assert_eq!(files(&s.phone).len(), 3, "and it isn't taken for deleted");
    }
    // Room again, but the phone is on mobile data: not yet.
    let mut pass = pass(&two.pc, &s.rule, &s.rule.phone_folder, &s.pc);
    (pass.retry_failed, pass.phone_away) = (false, true);
    let (report, ..) =
        sync_rule_pass(&pass, s.records.clone(), |_| async { true }, |_| GoOn::Yes, |_, _, _| {}).await;
    assert_eq!((report.copied, report.no_room, report.failed), (0, 0, 0));
    pass.phone_away = false;
    let (report, ..) =
        sync_rule_pass(&pass, s.records.clone(), |_| async { true }, |_| GoOn::Yes, |_, _, _| {}).await;
    assert_eq!((report.copied, report.no_room), (1, 0));
    two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_comes_back_before_its_record_is_off_the_disk() {
    let two = Two::start().await;
    let mut s = Folders::new(&two, "unsaved", MODE_TWO_WAY, true);
    for i in 0..3 {
        s.both(&format!("{i}.txt"), "kept");
    }
    s.sync().await;
    for i in 0..3 {
        std::fs::remove_file(s.pc.join(format!("{i}.txt"))).unwrap();
    }
    write(&s.phone, "new.txt", "new");
    let pass = pass(&two.pc, &s.rule, &s.rule.phone_folder, &s.pc);
    let (report, records, _) =
        sync_rule_pass(&pass, s.records.clone(), |_| async { false }, |_| GoOn::Yes, |_, _, _| {}).await;
    // A new file on the PC would be enough to make the others look deleted.
    assert_eq!((report.copied, report.removed, report.failed), (0, 0, 4));
    assert!(records.is_none(), "and the old records stay, so the next pass tries again");
    assert!(files(&s.pc).is_empty());
    assert_eq!(s.sync().await.copied, 4);
    two.stop().await;
}

#[test]
fn a_pass_stops_when_its_rule_changes() {
    let began = rule(MODE_TWO_WAY, true);
    let now = |rule: FolderSyncRule| [rule];
    assert!(rule_goes_on(&began, &now(began.clone()), Step::Remove));
    let kept = now(FolderSyncRule { remove_deleted: false, ..began.clone() });
    assert!(rule_goes_on(&began, &kept, Step::Copy) && !rule_goes_on(&began, &kept, Step::Remove));
    for changed in [
        FolderSyncRule { enabled: false, ..began.clone() },
        FolderSyncRule { mode: MODE_PHONE_TO_PC.into(), ..began.clone() },
        FolderSyncRule { pc_folder: "D:\\Elsewhere".into(), ..began.clone() },
        FolderSyncRule { ignore_patterns: vec!["*.txt".into()], ..began.clone() },
    ] {
        assert!(!rule_goes_on(&began, &now(changed), Step::Copy));
    }
    assert!(!rule_goes_on(&began, &[], Step::Copy), "removed");
}

#[test]
fn a_listing_cut_short_hides_only_what_it_didnt_show() {
    let mut phone = Listing { files: vec![entry("Camera/1.jpg", 1, 1)], ..Default::default() };
    phone.unreadable.insert("camera".into());
    phone.finish();
    assert!(!phone.hides("camera/1.jpg"), "listed, so it can be copied");
    assert!(phone.hides("camera/2.jpg"));
    assert!(phone.hides("camera/trip/3.jpg"));
    assert!(!phone.hides("camera2/2.jpg"));
    let mut whole = Listing::default();
    whole.unreadable.insert(String::new());
    assert!(whole.hides("a.jpg") && whole.hides("camera/2.jpg"));
}

#[test]
fn a_folder_moved_out_of_reach_isnt_deleted_on_the_other_side() {
    let base = baseline([("Work/Plans/a.txt", 1, 1), ("Work/b.txt", 1, 1), ("c.txt", 1, 1)]);
    let mut pc = Listing { files: vec![entry("Work/b.txt", 1, 1)], ..Default::default() };
    pc.finish();
    let phone = listing(&[entry("Work/Plans/a.txt", 1, 1), entry("Work/b.txt", 1, 1), entry("c.txt", 1, 1)]);
    let leaves = |pc: &Listing| {
        let records = hidden_records(&base, &phone, pc, false);
        plan_rule_removals(&rule(MODE_TWO_WAY, true), &phone, pc, &records).from_phone
    };
    assert_eq!(leaves(&pc), ["Work/Plans/a.txt", "c.txt"], "both deleted");
    // Plans sits four folders deep now, where nothing is read.
    pc.too_deep.insert("old/2025/work/plans".into());
    pc.note_moved_too_deep(&base);
    assert_eq!(leaves(&pc), ["c.txt"]);
    assert!(pc.hides("work/plans/a.txt"), "and it isn't copied back either");
}

#[test]
#[cfg(windows)]
fn a_file_windows_hides_later_isnt_deleted_on_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "Folder.jpg", "art");
    write(dir.path(), "song.mp3", "song");
    let status =
        std::process::Command::new("attrib").args(["+h", "+s"]).arg(dir.path().join("Folder.jpg")).status();
    assert!(status.unwrap().success());
    let pc = list_pc_entries(dir.path(), &IgnoreMatcher::default(), read_dir).unwrap();
    let song = pc.files[0].clone();
    assert_eq!(song.rel_path, "song.mp3");
    let phone = listing(&[entry("Folder.jpg", 3, 1), song]);
    let base = baseline([("Folder.jpg", 3, 1), ("song.mp3", 4, 1)]);
    let records = hidden_records(&base, &phone, &pc, false);
    assert_eq!(
        plan_rule_removals(&rule(MODE_TWO_WAY, true), &phone, &pc, &records),
        Removals::default(),
        "it's still on the PC"
    );
}

/// A rule from `phone_folder` to `pc_folder`, on this one phone.
fn pair(id: &str, phone_folder: &str, pc_folder: &Path, mode: &str) -> FolderSyncRule {
    FolderSyncRule {
        id: id.into(),
        phone_folder: phone_folder.into(),
        pc_folder: pc_folder.to_string_lossy().into_owned(),
        ..rule(mode, true)
    }
}

#[test]
fn rules_that_share_a_folder_are_paused_unless_both_only_come_from_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let (x, y) = (dir.path().join("X"), dir.path().join("Y"));
    let paused = |rules: &[FolderSyncRule]| {
        let mut ids: Vec<String> = paused_rules(rules).into_keys().collect();
        ids.sort();
        ids
    };
    let other_phone =
        |rule: FolderSyncRule| FolderSyncRule { phone_id: DeviceId([9; 32]).to_string(), ..rule };

    for mode in [MODE_TWO_WAY, MODE_PC_TO_PHONE] {
        let camera = pair("a", "DCIM/Camera", &x, mode);
        for shares in [
            pair("b", "Download", &x, MODE_PHONE_TO_PC),
            pair("b", "Download", &x.join("Sub"), MODE_PHONE_TO_PC),
            pair("b", "Download", dir.path(), MODE_PHONE_TO_PC),
            // The same phone folder, inside it or around it.
            pair("b", "dcim/camera", &y, MODE_PHONE_TO_PC),
            pair("b", "DCIM/Camera/Trip", &y, MODE_TWO_WAY),
            pair("b", "DCIM", &y, MODE_TWO_WAY),
            // Two phones into one folder here.
            other_phone(pair("b", "Download", &x, MODE_PHONE_TO_PC)),
        ] {
            assert_eq!(paused(&[camera.clone(), shares.clone()]), ["a", "b"], "{shares:?}");
            let off = FolderSyncRule { enabled: false, ..shares.clone() };
            assert!(paused(&[camera.clone(), off]).is_empty(), "one is off");
            assert!(first_clash(std::slice::from_ref(&shares), std::slice::from_ref(&camera)).is_some());
        }
        for apart in [
            pair("b", "Download", &y, mode),
            pair("b", "DCIM/Camera2", &dir.path().join("X2"), mode),
            other_phone(pair("b", "DCIM/Camera", &y, mode)),
        ] {
            assert!(paused(&[camera.clone(), apart.clone()]).is_empty(), "{apart:?}");
            assert!(first_clash(&[apart], std::slice::from_ref(&camera)).is_none());
        }
    }

    // Phone to PC, both: nothing goes back to the phone.
    let rules = [pair("a", "DCIM/Camera", &x, MODE_PHONE_TO_PC), pair("b", "Download", &x, MODE_PHONE_TO_PC)];
    assert!(paused(&rules).is_empty());
    // The very same pair is still one too many.
    let twice = pair("c", "Download", &x, MODE_PHONE_TO_PC);
    assert_eq!(first_clash(&[twice], &rules).map(|(shared, ..)| shared), Some(Shared::Both));
    // Several added at once are held against each other too.
    let both = [pair("", "Music", &y, MODE_TWO_WAY), pair("", "Movies", &y, MODE_TWO_WAY)];
    assert_eq!(first_clash(&both, &[]).map(|(shared, ..)| shared), Some(Shared::OnPc));
}

#[test]
fn a_link_to_a_synced_folder_is_that_folder() {
    let dir = tempfile::tempdir().unwrap();
    let (real, link) = (dir.path().join("real"), dir.path().join("link"));
    std::fs::create_dir(&real).unwrap();
    assert!(make_dir_link(&link, &real));
    let rules = [
        pair("a", "Music", &real, MODE_TWO_WAY),
        pair("b", "Movies", &link.join("not made yet"), MODE_TWO_WAY),
    ];
    assert_eq!(paused_rules(&rules).len(), 2);
    #[cfg(windows)]
    {
        let shouted = PathBuf::from(real.to_string_lossy().to_uppercase().replace('\\', "/"));
        let rules = [pair("a", "Music", &real, MODE_TWO_WAY), pair("b", "Movies", &shouted, MODE_TWO_WAY)];
        assert_eq!(paused_rules(&rules).len(), 2, "case and slashes don't make another folder");
    }
}

#[test]
fn folders_with_the_same_name_get_folders_of_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().to_string_lossy().into_owned();
    let picked: Vec<String> = ["WhatsApp/Media", "Telegram/Media", "Download"].map(String::from).into();
    let at = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
    assert_eq!(
        pc_folders_for(&picked, &base, true, &[]),
        [at("WhatsApp Media"), at("Telegram Media"), at("Download")]
    );
    // A rule added earlier has the plain name.
    assert_eq!(pc_folders_for(&picked[1..2], &base, true, &[at("Media")]), [at("Telegram Media")]);
    assert_eq!(pc_folders_for(&picked[1..2], &base, true, &[]), [at("Media")]);
    assert_eq!(pc_folders_for(&picked, &base, false, &[]), [base.clone(), base.clone(), base]);
    if dirs::document_dir().is_some() {
        let suggested = pc_folders_for(&picked, "", true, &[]);
        assert!(suggested[0] != suggested[1] && suggested[0].ends_with("Phone WhatsApp Media"));
    }
}

#[test]
fn sync_now_says_what_it_couldnt_do() {
    let text = |report: SyncReport| report_text(&report);
    let nothing = SyncReport::default();
    assert_eq!(text(nothing), "Folders are up to date.");
    for trouble in [
        SyncReport { pc_unreadable: 1, ..nothing },
        SyncReport { unreadable: 1, ..nothing },
        SyncReport { stopped: 1, ..nothing },
        SyncReport { no_bin: 1, ..nothing },
        SyncReport { no_room: 1, ..nothing },
    ] {
        assert_ne!(text(trouble), "Folders are up to date.", "{trouble:?}");
        assert_ne!(text(SyncReport { copied: 1, ..trouble }), text(trouble));
    }
    let partly = text(SyncReport { copied: 1, unreadable: 1, ..nothing });
    assert!(partly.starts_with("Files synced: 1. Folders that couldn't be synced: 1."), "{partly}");
    let both = text(SyncReport { copied: 3, kept_both: 2, ..nothing });
    assert!(both.contains("Changed on both sides") && both.contains(": 2."), "{both}");
}

#[test]
fn a_row_says_first_what_needs_the_user() {
    assert_eq!(RuleNotes::default().text(), "");
    assert!(!RuleNotes { too_deep: 2, conflicts: 1, ..Default::default() }.warns());
    let notes = RuleNotes { unreadable: 1, too_deep: 2, ..Default::default() };
    assert!(notes.warns());
    let lines: Vec<String> = notes.text().lines().map(Into::into).collect();
    assert!(lines.len() == 2 && lines[0].starts_with("Folders that couldn't be read: 1."), "{lines:?}");
    let paused = RuleNotes::stopped("Paused".into());
    assert_eq!(RuleNotes { too_deep: 2, ..paused }.text(), "Paused");
}

/// The card is pulled out in the middle of a pass: no more files are sent for it, nothing is
/// deleted for that, and the rest goes once it's back.
#[tokio::test(flavor = "multi_thread")]
async fn a_pass_stops_when_the_phones_card_is_pulled_out() {
    let two = Two::start().await;
    let mut s = Folders::new(&two, "Card", MODE_TWO_WAY, true);
    s.both("synced.txt", "both have it");
    assert_eq!(s.sync().await, SyncReport::default());
    for name in ["1/a.txt", "2/b.txt", "3/c.txt", "4/d.txt", "e.txt"] {
        write(&s.pc, name, name);
    }
    two.pulled.lock().unwrap().insert("Card".into(), 2);
    let report = s.sync().await;
    assert_eq!((report.copied, report.failed, report.unreadable, report.removed), (2, 0, 1, 0));
    assert_eq!(files(&s.phone).len(), 3);
    assert_eq!(files(&s.pc).len(), 6, "all of them are still here");

    two.pulled.lock().unwrap().clear();
    let report = s.sync().await;
    assert_eq!((report.copied, report.failed, report.unreadable, report.removed), (3, 0, 0, 0));
    assert_eq!(files(&s.phone), files(&s.pc));
    two.stop().await;
}
