// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::{fs, path::PathBuf};

use super::*;
use crate::folder_sync::tests::Two;

fn version(size: u64, modified: i64) -> PhoneVersion {
    PhoneVersion { size, modified }
}

const fn program(pid: u32) -> Option<Program> {
    Some(Program { pid, started: 1 })
}

/// Three programs that stay open, and all of a Mac's.
const EDITOR: Option<Program> = program(1);
const VIEWER: Option<Program> = program(2);
const OTHER: Option<Program> = program(3);
const ANY: Option<Program> = None;

/// A program that runs once, like `cp`: with this number or a higher one, it has ended
/// before the next does anything.
const ENDED: u32 = 1000;

fn versions() -> Versions {
    Versions { runs: |who| who.pid < ENDED, ..Versions::default() }
}

const OLD: PhoneVersion = PhoneVersion { size: 1, modified: 10 };
const NEW: PhoneVersion = PhoneVersion { size: 2, modified: 20 };
const OWN: PhoneVersion = PhoneVersion { size: 3, modified: 30 };

#[test]
fn the_phones_version_is_kept_unless_it_is_the_one_a_save_was_made_from() {
    assert_eq!(place(None, None), Place::Over(None));
    assert_eq!(place(Some(OLD), None), Place::Over(None));
    assert_eq!(place(Some(OLD), Some(OLD)), Place::Over(Some(OLD)));
    assert_eq!(place(Some(OLD), Some(NEW)), Place::Keeping(NEW));
    assert_eq!(place(None, Some(NEW)), Place::Keeping(NEW));
}

#[test]
fn what_one_program_reads_isnt_what_another_has() {
    let mut versions = versions();
    let base = |versions: &Versions, who| versions.base(who, "A.txt", Some(NEW));
    assert_eq!(base(&versions, EDITOR), Some(NEW), "what the folder showed");
    versions.seen(EDITOR, "a.txt", OLD);
    versions.seen(VIEWER, "a.txt", OLD);
    assert_eq!(base(&versions, OTHER), Some(OLD), "it may be from any that runs");
    // Programs here share a file, as on this PC's own disk.
    versions.saved(EDITOR, "a.txt", &Saved::There { version: OWN, over: Some(OLD) }, true);
    assert_eq!([EDITOR, VIEWER, OTHER].map(|who| base(&versions, who)), [Some(OWN); 3]);

    // The phone's is another by now, and one program shows it.
    versions.seen(VIEWER, "a.txt", NEW);
    assert_eq!([EDITOR, VIEWER, OTHER].map(|who| base(&versions, who)), [Some(OWN), None, None]);
    // One that never had another saves. The editor didn't see what it had.
    versions.seen(OTHER, "a.txt", NEW);
    let next = version(4, 40);
    versions.saved(OTHER, "a.txt", &Saved::There { version: next, over: Some(NEW) }, true);
    assert_eq!([EDITOR, VIEWER, OTHER].map(|who| base(&versions, who)), [Some(OWN), None, Some(next)]);
    // Once the phone's is kept elsewhere, nobody can replace any more of it.
    let last = version(5, 50);
    versions.saved(EDITOR, "a.txt", &Saved::Kept { version: last, phones: String::new() }, true);
    assert_eq!([EDITOR, VIEWER, OTHER].map(|who| base(&versions, who)), [Some(last); 3]);
}

#[test]
fn the_same_bytes_from_one_program_tell_nothing_of_another() {
    let mut versions = versions();
    versions.seen(EDITOR, "a.txt", OLD);
    let copies = program(ENDED);
    versions.saved(copies, "a.txt", &Saved::Same(NEW), true);
    assert_eq!(versions.base(EDITOR, "a.txt", Some(NEW)), Some(OLD));
    assert_eq!(versions.base(copies, "a.txt", None), Some(NEW));
    // A Mac doesn't say that they are two.
    versions.seen(ANY, "b.txt", OLD);
    versions.saved(ANY, "b.txt", &Saved::Same(NEW), true);
    assert_eq!(versions.base(ANY, "b.txt", Some(NEW)), None);
}

#[test]
fn a_read_that_comes_after_the_save_that_replaced_it_changes_nothing() {
    for who in [EDITOR, ANY] {
        let mut versions = versions();
        versions.seen(who, "a.txt", OLD);
        versions.saved(who, "a.txt", &Saved::There { version: OWN, over: Some(OLD) }, true);
        versions.seen(who, "a.txt", OLD);
        assert_eq!(versions.base(who, "a.txt", None), Some(OWN));
        // Made from what another is still writing, it can be from anything.
        versions.seen_unsaved(who, "a.txt");
        versions.seen(who, "a.txt", OWN);
        assert_eq!(versions.base(who, "a.txt", None), None);
    }
}

/// A search through the whole phone, or a backup of it.
#[test]
fn what_is_kept_of_read_files_stays_small_and_loses_nothing() {
    let mut versions = versions();
    versions.seen(EDITOR, "open.txt", OLD);
    for n in 0..5 * SWEEP_AT as u32 {
        versions.seen(program(ENDED + n % 7), &format!("{n}.txt"), OLD);
        versions.seen(program(ENDED + n), "log.txt", OLD);
    }
    assert!(versions.files.len() <= SWEEP_AT, "{}", versions.files.len());
    assert!(versions.files["log.txt"].programs.len() <= MOST_PROGRAMS);
    assert_eq!(versions.base(EDITOR, "open.txt", Some(NEW)), Some(OLD));

    // Without telling who reads, nobody is known to have ended.
    for n in 0..=MOST_FILES {
        versions.seen(ANY, &format!("{n}.txt"), OLD);
    }
    assert!(versions.files.len() < MOST_FILES);
    assert_eq!(versions.base(ANY, "0.txt", Some(NEW)), None, "it was read, but which one?");
    versions.saved(ANY, "0.txt", &Saved::Kept { version: OWN, phones: String::new() }, true);
    assert_eq!(versions.base(ANY, "0.txt", Some(NEW)), Some(OWN));
}

#[test]
fn a_mount_made_anew_knows_what_was_read_before_until_the_phone_is_unpaired() {
    let device = DeviceId([77; 32]);
    lock(&versions_of(device)).seen(ANY, "a.txt", OLD);
    let base = || lock(&versions_of(device)).base(ANY, "a.txt", Some(NEW));
    assert_eq!(base(), Some(OLD));
    forget_versions(device);
    assert_eq!(base(), Some(NEW));
}

/// A PC, a phone, and what the PC knows of its files.
struct Folder {
    two: Two,
    versions: Mutex<Versions>,
    mine: PathBuf,
    _dir: tempfile::TempDir,
}

/// How programs save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Empties the file and writes it anew: VS Code, `cp`, `>`, Vim with a symbolic link.
    Empties,
    /// Writes a new file and renames it over the old one: Kate, GNOME Text Editor, `rsync`,
    /// `sed -i`, TextEdit.
    RenamesOver,
    /// Moves the old file aside, writes a new one and deletes the old: Vim, LibreOffice.
    MovesAside,
}

const WAYS: [Way; 3] = [Way::Empties, Way::RenamesOver, Way::MovesAside];

impl Folder {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mine = dir.path().join("mine");
        Self { two: Two::start().await, versions: Mutex::new(versions()), mine, _dir: dir }
    }

    /// The phone's file is this now. Each text has a length of its own, so that a version
    /// can be told from the next also within a millisecond.
    fn on_phone(&self, name: &str, text: &str) {
        fs::write(self.two.phone_root.path().join(name), text).unwrap();
    }

    /// Every file on the phone, by name.
    fn files(&self) -> Vec<(String, String)> {
        let mut files: Vec<(String, String)> = fs::read_dir(self.two.phone_root.path())
            .unwrap()
            .map(|entry| entry.unwrap())
            .map(|entry| {
                (entry.file_name().into_string().unwrap(), fs::read_to_string(entry.path()).unwrap())
            })
            .collect();
        files.sort();
        files
    }

    /// Has the phone's folder hold `name` with `text`, and `kept` beside it, and nothing else.
    fn holds(&self, name: &str, text: &str, kept: &[&str], why: &str) {
        let (copies, rest): (Vec<_>, Vec<_>) =
            self.files().into_iter().partition(|(name, _)| name.contains("(conflict-"));
        assert_eq!(rest, [(name.to_owned(), text.to_owned())], "{why}");
        let mut copies: Vec<String> = copies.into_iter().map(|(_, text)| text).collect();
        let mut kept: Vec<String> = kept.iter().map(|text| (*text).to_owned()).collect();
        copies.sort();
        kept.sort();
        assert_eq!(copies, kept, "{why}");
    }

    fn clear(&self) {
        for (name, _) in self.files() {
            fs::remove_file(self.two.phone_root.path().join(name)).unwrap();
        }
        *lock(&self.versions) = versions();
    }

    async fn there(&self, rel: &str) -> Option<PhoneVersion> {
        phone_version(&self.two.pc, self.two.phone_id, rel).await.unwrap()
    }

    async fn read(&self, who: Option<Program>, rel: &str) {
        let there = self.there(rel).await.unwrap();
        lock(&self.versions).seen(who, rel, there);
    }

    /// Writes all of `rel` anew, with the folder just listed.
    async fn write(&self, who: Option<Program>, rel: &str, text: &str) -> Saved {
        let listed = self.there(rel).await;
        self.write_listed(who, rel, text, listed).await
    }

    async fn write_listed(
        &self,
        who: Option<Program>,
        rel: &str,
        text: &str,
        listed: Option<PhoneVersion>,
    ) -> Saved {
        fs::write(&self.mine, text).unwrap();
        let base = lock(&self.versions).base(who, rel, listed);
        let saved = save(&self.two.pc, self.two.phone_id, rel, &self.mine, base).await.unwrap();
        lock(&self.versions).saved(who, rel, &saved, true);
        saved
    }

    async fn rename(&self, who: Option<Program>, from: &str, to: &str) -> Option<String> {
        rename(&self.two.pc, self.two.phone_id, &self.versions, who, from, to, true).await.unwrap()
    }

    async fn delete(&self, who: Option<Program>, rel: &str) -> Option<PhonesKept> {
        delete(&self.two.pc, self.two.phone_id, &self.versions, who, rel).await.unwrap()
    }

    async fn save(&self, way: Way, who: Option<Program>, rel: &str, text: &str) {
        match way {
            Way::Empties => {
                self.write(who, rel, text).await;
            }
            Way::RenamesOver => {
                self.write(who, ".new.tmp", text).await;
                self.rename(who, ".new.tmp", rel).await;
            }
            Way::MovesAside => {
                let aside = format!("{rel}~");
                self.rename(who, rel, &aside).await;
                self.write(who, rel, text).await;
                self.delete(who, &aside).await;
            }
        }
    }
}

/// Each way to save, in a program of its own and in one of a Mac's.
fn everyone() -> impl Iterator<Item = (Way, Option<Program>, String)> {
    WAYS.into_iter().flat_map(|way| [EDITOR, ANY].map(|who| (way, who, format!("{way:?} by {who:?}"))))
}

#[tokio::test(flavor = "multi_thread")]
async fn ordinary_editing_never_makes_a_copy() {
    let f = Folder::new().await;
    for (way, who, why) in everyone() {
        f.on_phone("a.txt", "from the phone");
        f.read(who, "a.txt").await;
        for text in ["first", "the second", "and the third"] {
            f.save(way, who, "a.txt", text).await;
            f.holds("a.txt", text, &[], &why);
            // Kate reads back what it saved, and a preview is made.
            f.read(who, "a.txt").await;
            f.read(who.and(VIEWER), "a.txt").await;
        }
        f.clear();
    }
    f.two.stop().await;
}

/// The phone, then the PC, which opens the file again or reloads it, and so on.
#[tokio::test(flavor = "multi_thread")]
async fn editing_in_turn_reaches_the_phones_file_and_keeps_each_version_once() {
    let f = Folder::new().await;
    for (way, who, why) in everyone() {
        f.on_phone("a.txt", "p");
        f.read(who, "a.txt").await;
        let mut kept = Vec::new();
        for turn in 1..4 {
            let phones = "phone's ".repeat(turn);
            f.on_phone("a.txt", &phones);
            f.read(who, "a.txt").await;
            f.read(who, "a.txt").await;
            kept.push(phones);
            for text in ["mine ".repeat(turn), "mine too ".repeat(turn)] {
                f.save(way, who, "a.txt", &text).await;
                let kept: Vec<&str> = kept.iter().map(String::as_str).collect();
                f.holds("a.txt", &text, &kept, &why);
                f.read(who, "a.txt").await;
            }
        }
        f.clear();
    }
    f.two.stop().await;
}

/// The program still has the old version, whoever looks at the new one meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_the_program_didnt_see_is_kept_once() {
    let f = Folder::new().await;
    for (way, who, why) in everyone() {
        for looks in [false, true] {
            f.on_phone("a.txt", "before");
            f.read(who, "a.txt").await;
            f.on_phone("a.txt", "changed on the phone");
            if looks {
                f.read(who.and(VIEWER), "a.txt").await;
            }
            for text in ["mine", "mine again", "and once more"] {
                f.save(way, who, "a.txt", text).await;
                f.holds("a.txt", text, &["changed on the phone"], &why);
            }
            f.clear();
        }
    }
    f.two.stop().await;
}

/// `cp` or `rsync` from the phone and back, each time another process.
#[tokio::test(flavor = "multi_thread")]
async fn programs_that_ended_dont_count() {
    let f = Folder::new().await;
    for way in [Way::Empties, Way::RenamesOver] {
        f.on_phone("a.txt", "one");
        f.read(program(ENDED), "a.txt").await;
        f.on_phone("a.txt", "another");
        f.read(program(ENDED + 1), "a.txt").await;
        for (n, text) in ["edited", "edited more"].into_iter().enumerate() {
            f.save(way, program(ENDED + 2 + n as u32), "a.txt", text).await;
            f.holds("a.txt", text, &[], "cp");
        }
        // An editor still has the first of them. It's replaced all the same.
        f.read(EDITOR, "a.txt").await;
        f.on_phone("a.txt", "changed on the phone");
        f.save(way, program(ENDED + 9), "a.txt", "put there").await;
        f.holds("a.txt", "put there", &["changed on the phone"], "cp");
        f.clear();
    }
    // `sed -i` reads first, as a new program: it has the newest.
    f.on_phone("a.txt", "one");
    f.read(EDITOR, "a.txt").await;
    f.on_phone("a.txt", "another");
    f.read(program(ENDED), "a.txt").await;
    f.save(Way::RenamesOver, program(ENDED), "a.txt", "another, by sed").await;
    f.holds("a.txt", "another, by sed", &[], "sed");
    // The editor saw neither.
    f.save(Way::Empties, EDITOR, "a.txt", "the editor's").await;
    f.holds("a.txt", "the editor's", &["another, by sed"], "the editor");
    f.two.stop().await;
}

/// `>>` has all of the phone's text in what it saves, whatever was read before.
#[tokio::test(flavor = "multi_thread")]
async fn adding_to_the_end_keeps_nothing() {
    let f = Folder::new().await;
    f.on_phone("a.txt", "one");
    f.read(VIEWER, "a.txt").await;
    f.on_phone("a.txt", "one, two");
    f.read(VIEWER, "a.txt").await;
    for text in ["one, two, three", "one, two, three, four"] {
        fs::write(&f.mine, text).unwrap();
        let there = f.there("a.txt").await;
        let saved = save(&f.two.pc, f.two.phone_id, "a.txt", &f.mine, there).await.unwrap();
        lock(&f.versions).saved(program(ENDED), "a.txt", &saved, false);
        f.holds("a.txt", text, &[], ">>");
    }
    f.two.stop().await;
}

/// Vim moves the old file aside: another program's version isn't the one that was there.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_version_stays_older_when_a_new_file_takes_the_place() {
    let f = Folder::new().await;
    for changes in [false, true] {
        f.on_phone("a.txt", "before");
        f.read(EDITOR, "a.txt").await;
        if changes {
            f.on_phone("a.txt", "changed on the phone");
        }
        f.read(OTHER, "a.txt").await;
        f.save(Way::MovesAside, OTHER, "a.txt", "with that change").await;
        f.holds("a.txt", "with that change", &[], "Vim had the newest");
        f.save(Way::RenamesOver, EDITOR, "a.txt", "without").await;
        // Only between programs here, it's as on this PC's own disk.
        let kept: &[&str] = if changes { &["with that change"] } else { &[] };
        f.holds("a.txt", "without", kept, "the editor had the old one");
        f.clear();
    }
    f.two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_file_goes_in_place_of_one_nobody_saw_which_is_kept() {
    let f = Folder::new().await;
    assert!(matches!(f.write(EDITOR, "a.txt", "new here").await, Saved::There { .. }));
    f.clear();
    // The phone got one after the folder was listed.
    f.on_phone("a.txt", "the phone's own");
    assert!(matches!(f.write_listed(EDITOR, "a.txt", "nobody saw it", None).await, Saved::Kept { .. }));
    f.holds("a.txt", "nobody saw it", &["the phone's own"], "not listed");
    f.clear();
    // Replaced on purpose: the folder showed it.
    f.on_phone("a.txt", "listed");
    f.write(EDITOR, "a.txt", "put over it").await;
    f.holds("a.txt", "put over it", &[], "listed");
    // The very same text is no conflict.
    f.on_phone("a.txt", "same");
    assert!(matches!(f.write(EDITOR, "a.txt", "same").await, Saved::Same(_)));
    f.holds("a.txt", "same", &[], "the same");
    f.two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_files_by_hand_does_what_it_says() {
    let f = Folder::new().await;
    // Nobody opened them: as `mv` does.
    f.on_phone("a.txt", "never read here");
    f.on_phone("b.txt", "neither");
    assert_eq!(f.rename(OTHER, "b.txt", "a.txt").await, None);
    f.holds("a.txt", "neither", &[], "mv");
    // A file with a change nobody saw, moved and deleted by hand, goes.
    f.read(EDITOR, "a.txt").await;
    f.on_phone("a.txt", "changed on the phone");
    f.rename(EDITOR, "a.txt", "c.txt").await;
    assert_eq!(f.delete(EDITOR, "c.txt").await, None);
    assert_eq!(f.files(), []);
    f.two.stop().await;
}

/// What Finder sends can't be read twice, so its place is settled first.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_sent_as_it_comes_in_keeps_a_changed_one_once() {
    let f = Folder::new().await;
    let (node, phone) = (&f.two.pc, f.two.phone_id);
    f.on_phone("a.txt", "before");
    f.read(ANY, "a.txt").await;
    f.on_phone("a.txt", "changed on the phone");
    for text in ["one", "another"] {
        let base = lock(&f.versions).base(ANY, "a.txt", None);
        let (path, over) = place_for(node, phone, "a.txt", base).await.unwrap();
        let (pieces, arriving) = tokio::sync::mpsc::channel(1);
        pieces.send(text.as_bytes().to_vec()).await.unwrap();
        drop(pieces);
        let replaces = over.into_iter().map(Into::into).collect();
        let sent = node.storage_write_pieces(phone, path.as_str(), text.len() as u64, replaces, arriving);
        let done = sent.await.unwrap();
        let saved = placed(node, phone, "a.txt", (path, over), done).await;
        lock(&f.versions).saved(ANY, "a.txt", &saved, true);
        f.holds("a.txt", text, &["changed on the phone"], text);
    }
    f.two.stop().await;
}

/// What the notification names is the phone's version, whichever way the program saves.
#[tokio::test(flavor = "multi_thread")]
async fn the_name_given_for_the_phones_version_is_where_it_is() {
    let f = Folder::new().await;
    for way in WAYS {
        f.on_phone("a.txt", "before");
        f.read(EDITOR, "a.txt").await;
        f.on_phone("a.txt", "changed on the phone");
        let (of, path) = match way {
            Way::Empties => match f.write(EDITOR, "a.txt", "mine").await {
                Saved::Kept { phones, .. } => ("a.txt".to_owned(), phones),
                saved => panic!("{saved:?}"),
            },
            Way::RenamesOver => {
                f.write(EDITOR, ".new.tmp", "mine").await;
                ("a.txt".to_owned(), f.rename(EDITOR, ".new.tmp", "a.txt").await.unwrap())
            }
            Way::MovesAside => {
                f.rename(EDITOR, "a.txt", "a.txt~").await;
                f.write(EDITOR, "a.txt", "mine").await;
                let kept = f.delete(EDITOR, "a.txt~").await.unwrap();
                (kept.of, kept.path)
            }
        };
        assert_eq!(of, "a.txt", "{way:?}");
        assert!(f.files().contains(&(path, "changed on the phone".into())), "{way:?}");
        f.holds("a.txt", "mine", &["changed on the phone"], "saved");
        f.clear();
    }
    f.two.stop().await;
}

/// The phone writes to the file right after a save got there: that isn't ours.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_phone_writes_right_after_a_save_isnt_taken_for_it() {
    let f = Folder::new().await;
    let sent = version(4, 1);
    f.on_phone("a.txt", "mine");
    let there = f.there("a.txt").await.unwrap();
    assert_eq!(with_its_date(&f.two.pc, f.two.phone_id, "a.txt", sent).await, there);
    f.on_phone("a.txt", "written since");
    assert_eq!(with_its_date(&f.two.pc, f.two.phone_id, "a.txt", sent).await, sent);
    f.two.stop().await;
}
