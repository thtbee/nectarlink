// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::{fs, path::PathBuf};

use super::*;
use crate::folder_sync::tests::Two;

fn version(size: u64, modified: i64) -> PhoneVersion {
    PhoneVersion { size, modified }
}

fn beside(path: &str) -> Beside {
    Beside { path: path.into(), version: version(7, 70) }
}

#[test]
fn a_file_is_made_from_what_was_read_here_or_else_from_what_was_listed() {
    let mut versions = Versions::default();
    let (read, listed) = (version(1, 10), version(2, 20));
    assert_eq!(versions.origin("a.txt", None), Origin::default());
    assert_eq!(versions.origin("a.txt", Some(listed)).base, Some(listed));
    versions.seen("a.txt", read);
    assert_eq!(versions.origin("A.txt", Some(listed)).base, Some(read), "an older one was read");
    let own = version(3, 30);
    versions.saved("a.txt", &Saved::There(own), true);
    assert_eq!(versions.origin("a.txt", Some(listed)).base, Some(own), "our own save is known");
}

#[test]
fn a_copy_beside_the_phones_is_used_again_until_the_phones_is_read() {
    let mut versions = Versions::default();
    let copy = beside("a (conflict).txt");
    versions.saved("a.txt", &Saved::Beside(copy.clone()), true);
    let origin = versions.origin("a.txt", Some(version(2, 20)));
    assert_eq!(origin, Origin { base: None, copy: Some(copy.clone()) }, "never over the one listed now");
    versions.seen("a.txt", version(2, 20));
    assert_eq!(versions.origin("a.txt", None), Origin { base: Some(version(2, 20)), copy: None });
    // A change to a part of the phone's file isn't the start of another program's save.
    versions.saved("b.txt", &Saved::Beside(copy), false);
    assert_eq!(versions.origin("b.txt", None).copy, None);
}

/// A PC, a phone with `notes.txt`, and what the PC knows of it.
struct Folder {
    two: Two,
    versions: Mutex<Versions>,
    mine: PathBuf,
    _dir: tempfile::TempDir,
}

impl Folder {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mine = dir.path().join("mine");
        let folder = Self { two: Two::start().await, versions: Mutex::default(), mine, _dir: dir };
        folder.on_phone("notes.txt", "from the phone");
        folder
    }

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

    fn text(&self, name: &str) -> Option<String> {
        self.files().into_iter().find(|(there, _)| there == name).map(|(_, text)| text)
    }

    /// What the PC's versions beside the phone's hold.
    fn copies(&self) -> Vec<String> {
        let files = self.files().into_iter();
        files.filter(|(name, _)| name.contains("(conflict-")).map(|(_, text)| text).collect()
    }

    async fn there(&self, rel: &str) -> Option<PhoneVersion> {
        phone_version(&self.two.pc, self.two.phone_id, rel).await.unwrap()
    }

    async fn read(&self, rel: &str) {
        let there = self.there(rel).await.unwrap();
        lock(&self.versions).seen(rel, there);
    }

    async fn save(&self, rel: &str, text: &str) -> Saved {
        self.save_listed(rel, text, None).await
    }

    /// Writes all of `rel` anew, as a program does that opens it emptied.
    async fn save_listed(&self, rel: &str, text: &str, listed: Option<PhoneVersion>) -> Saved {
        fs::write(&self.mine, text).unwrap();
        let origin = lock(&self.versions).origin(rel, listed);
        let saved = save(&self.two.pc, self.two.phone_id, rel, &self.mine, &origin).await.unwrap();
        lock(&self.versions).saved(rel, &saved, true);
        saved
    }

    async fn rename(&self, from: &str, to: &str) -> String {
        rename(&self.two.pc, self.two.phone_id, &self.versions, from, to, true).await.unwrap()
    }

    async fn delete(&self, rel: &str) -> Option<String> {
        delete(&self.two.pc, self.two.phone_id, &self.versions, rel).await.unwrap()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_save_never_replaces_what_the_phone_changed_since_it_was_read() {
    let f = Folder::new().await;
    f.read("notes.txt").await;
    // Saved twice: the second is made from the first.
    f.save("notes.txt", "first save here").await;
    f.save("notes.txt", "the second save here").await;
    assert_eq!(f.files(), [("notes.txt".into(), "the second save here".into())]);

    f.on_phone("notes.txt", "changed on the phone meanwhile");
    assert!(matches!(f.save("notes.txt", "third").await, Saved::Beside(_)));
    assert_eq!(f.text("notes.txt").unwrap(), "changed on the phone meanwhile");
    assert_eq!(f.copies(), ["third"]);
    // The program goes on, and saves again: into the same copy.
    f.save("notes.txt", "fourth save").await;
    assert_eq!(f.text("notes.txt").unwrap(), "changed on the phone meanwhile");
    assert_eq!(f.copies(), ["fourth save"]);
    // The copy was changed on the phone as well: that stays too.
    let copy = f.files().into_iter().find(|(name, _)| name.contains("(conflict-")).unwrap().0;
    f.on_phone(&copy, "the copy, edited on the phone");
    f.save("notes.txt", "the fifth").await;
    let mut copies = f.copies();
    copies.sort();
    assert_eq!(copies, ["the copy, edited on the phone", "the fifth"]);

    // Opened anew, the phone's version is what the next save replaces.
    f.read("notes.txt").await;
    assert!(matches!(f.save("notes.txt", "from the phone's version").await, Saved::There(_)));
    assert_eq!(f.text("notes.txt").unwrap(), "from the phone's version");
    f.two.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_file_goes_beside_one_the_phone_got_of_that_name() {
    let f = Folder::new().await;
    assert!(matches!(f.save("new.txt", "new here").await, Saved::There(_)));
    f.save("notes.txt", "nobody saw the phone's").await;
    assert_eq!(f.text("notes.txt").unwrap(), "from the phone");
    assert_eq!(f.copies(), ["nobody saw the phone's"]);

    // Replaced on purpose: the folder showed it.
    f.on_phone("other.txt", "listed");
    let listed = f.there("other.txt").await;
    f.save_listed("other.txt", "put over it", listed).await;
    assert_eq!(f.text("other.txt").unwrap(), "put over it");
    // The very same text is no conflict.
    f.on_phone("same.txt", "same");
    assert!(matches!(f.save("same.txt", "same").await, Saved::There(_)));
    assert_eq!(f.copies().len(), 1);
    f.two.stop().await;
}

/// How many editors save: a new file, renamed over the old one.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_by_renaming_keeps_what_the_phone_changed() {
    let f = Folder::new().await;
    f.read("notes.txt").await;
    f.save(".notes.tmp", "saved by renaming").await;
    assert_eq!(f.rename(".notes.tmp", "notes.txt").await, "notes.txt");
    f.save(".notes.tmp", "and once more").await;
    assert_eq!(f.rename(".notes.tmp", "notes.txt").await, "notes.txt", "our own save is known");
    assert_eq!(f.files(), [("notes.txt".into(), "and once more".into())]);

    f.on_phone("notes.txt", "changed on the phone meanwhile");
    for text in ["third", "a fourth save"] {
        f.save(".notes.tmp", text).await;
        assert_ne!(f.rename(".notes.tmp", "notes.txt").await, "notes.txt");
        assert_eq!(f.text("notes.txt").unwrap(), "changed on the phone meanwhile");
        assert_eq!(f.copies(), [text]);
        assert_eq!(f.files().len(), 2);
    }

    // A file nobody opened here is replaced, as `mv` does.
    f.on_phone("target.txt", "never read here");
    assert_eq!(f.rename("notes.txt", "target.txt").await, "target.txt");
    assert_eq!(f.text("target.txt").unwrap(), "changed on the phone meanwhile");
    f.two.stop().await;
}

/// Some programs move the old file aside, write the new one, and delete the old.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_moved_aside_with_a_change_nobody_saw_isnt_deleted() {
    let f = Folder::new().await;
    f.read("notes.txt").await;
    f.rename("notes.txt", "notes.txt~").await;
    f.save("notes.txt", "nothing changed there").await;
    assert_eq!(f.delete("notes.txt~").await, None);
    assert_eq!(f.files(), [("notes.txt".into(), "nothing changed there".into())]);

    f.on_phone("notes.txt", "changed on the phone meanwhile");
    f.rename("notes.txt", "notes.txt~").await;
    f.save("notes.txt", "saved here").await;
    assert!(f.delete("notes.txt~").await.is_some());
    assert_eq!(f.text("notes.txt").unwrap(), "saved here");
    assert_eq!(f.copies(), ["changed on the phone meanwhile"]);

    // Only moved and deleted by hand: it goes.
    f.read("notes.txt").await;
    f.on_phone("notes.txt", "changed once more on the phone");
    f.rename("notes.txt", "elsewhere.txt").await;
    assert_eq!(f.delete("elsewhere.txt").await, None);
    assert_eq!(f.files().len(), 1);
    f.two.stop().await;
}

/// What Finder sends can't be read twice, so its place is settled first.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_sent_as_it_comes_in_goes_beside_a_changed_one() {
    let f = Folder::new().await;
    let (node, phone) = (&f.two.pc, f.two.phone_id);
    f.read("notes.txt").await;
    let origin = |f: &Folder| lock(&f.versions).origin("notes.txt", None);
    let (path, replaces, moved) = place_for(node, phone, "notes.txt", &origin(&f)).await.unwrap();
    assert_eq!((path.as_str(), replaces.len(), moved), ("notes.txt", 1, false));

    f.on_phone("notes.txt", "changed on the phone meanwhile");
    for text in ["one", "another"] {
        let (path, replaces, moved) = place_for(node, phone, "notes.txt", &origin(&f)).await.unwrap();
        assert!(moved);
        let (pieces, arriving) = tokio::sync::mpsc::channel(1);
        pieces.send(text.as_bytes().to_vec()).await.unwrap();
        drop(pieces);
        let sent = node.storage_write_pieces(phone, path.as_str(), text.len() as u64, replaces, arriving);
        let done = sent.await.unwrap();
        let saved = placed(node, phone, path, moved, done).await;
        lock(&f.versions).saved("notes.txt", &saved, true);
        assert_eq!(f.text("notes.txt").unwrap(), "changed on the phone meanwhile");
        assert_eq!(f.copies(), [text]);
    }
    f.two.stop().await;
}
