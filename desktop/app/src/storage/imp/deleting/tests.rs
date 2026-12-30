// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use std::{fs, path::PathBuf, sync::atomic::Ordering};

use super::*;
use crate::folder_sync::tests::Two;

/// A phone, and what this PC does with its folder.
struct Phone(Two);

impl Phone {
    async fn new() -> Self {
        Self(Two::start().await)
    }

    fn at(&self, rel: &str) -> PathBuf {
        self.0.phone_root.path().join(rel)
    }

    /// The phone's file is this now. Each text has a length of its own, so that a version
    /// can be told from the next also within a millisecond.
    fn has(&self, rel: &str, text: &str) {
        fs::create_dir_all(self.at(rel).parent().unwrap()).unwrap();
        fs::write(self.at(rel), text).unwrap();
    }

    fn text(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.at(rel)).ok()
    }

    /// `rel` as it's shown here now.
    async fn file(&self, rel: &str) -> Item {
        let there = phone_version(&self.0.pc, self.0.phone_id, rel).await.unwrap();
        assert!(there.is_some(), "{rel}");
        Item { rel: rel.into(), kind: Kind::File(there) }
    }

    async fn only(&self, items: &[Item]) -> bool {
        phone_has_only(&self.0.pc, self.0.phone_id, &Deletes::default(), items).await.unwrap()
    }

    async fn left(&self, items: Vec<Item>) {
        delete_left(&self.0.pc, self.0.phone_id, &Deletes::default(), items).await;
    }

    async fn deleted(&self, deletes: &Deletes, rel: &str, shown: Option<PhoneVersion>) -> bool {
        delete_deleted(&self.0.pc, self.0.phone_id, deletes, rel, shown).await.unwrap()
    }
}

fn folder(rel: &str, listed: bool) -> Item {
    Item { rel: rel.into(), kind: Kind::Folder { listed } }
}

fn version_of(item: &Item) -> Option<PhoneVersion> {
    match item.kind {
        Kind::File(version) => version,
        Kind::Folder { .. } => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_left_takes_only_what_was_shown_with_it() {
    let phone = Phone::new().await;
    for older in [false, true] {
        phone.0.older.store(older, Ordering::Relaxed);
        phone.has("Trip/a.txt", "a");
        phone.has("Trip/Day 1/b.txt", "bb");
        phone.has("Trip/Day 2/c.txt", "ccc");
        let mut items = vec![folder("Trip", true), phone.file("Trip/a.txt").await];
        items.extend([folder("Trip/Day 1", true), phone.file("Trip/Day 1/b.txt").await]);
        items.extend([folder("Trip/Day 2", true), phone.file("Trip/Day 2/c.txt").await]);
        assert!(phone.only(&items).await);

        // One it didn't show, and one edited since.
        phone.has("Trip/Day 1/new.txt", "came since");
        assert!(!phone.only(&items).await, "one more file");
        fs::remove_file(phone.at("Trip/Day 1/new.txt")).unwrap();
        phone.has("Trip/Day 2/c.txt", "edited");
        assert!(!phone.only(&items).await, "another version");
        phone.has("Trip/Day 1/new.txt", "came since");

        phone.left(items).await;
        assert_eq!(phone.text("Trip/a.txt"), None);
        assert_eq!(phone.text("Trip/Day 1/b.txt"), None);
        assert_eq!(phone.text("Trip/Day 1/new.txt").as_deref(), Some("came since"));
        assert_eq!(phone.text("Trip/Day 2/c.txt").as_deref(), Some("edited"));

        // Shown again and deleted again, all of it goes.
        let mut items = vec![folder("Trip", true)];
        items.extend([folder("Trip/Day 1", true), phone.file("Trip/Day 1/new.txt").await]);
        items.extend([folder("Trip/Day 2", true), phone.file("Trip/Day 2/c.txt").await]);
        assert!(phone.only(&items).await);
        phone.left(items).await;
        assert!(!phone.at("Trip").exists(), "older: {older}");
    }
    phone.0.stop().await;
}

/// The phone leaves some files out of its listing, and only it can say that they're there.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_with_something_the_phone_doesnt_list_stays() {
    let phone = Phone::new().await;
    phone.has("Notes/.nectarlink-old-1-notes.txt", "the only copy");
    phone.has("Notes/a.txt", "a");
    let items = vec![folder("Notes", true), phone.file("Notes/a.txt").await];
    phone.left(items).await;
    assert_eq!(phone.text("Notes/a.txt"), None);
    assert_eq!(phone.text("Notes/.nectarlink-old-1-notes.txt").as_deref(), Some("the only copy"));
    phone.0.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_nobody_opened_goes_with_what_opening_it_would_show() {
    let phone = Phone::new().await;
    phone.has("Old/a.txt", "a");
    phone.has("Old/Deep/Deeper/b.txt", "bb");
    fs::create_dir_all(phone.at("Old/Empty")).unwrap();
    let items = [folder("Old", false)];
    assert!(!phone.only(&items).await, "it can't be moved: nobody knows what's in it");
    phone.left(items.to_vec()).await;
    assert!(!phone.at("Old").exists());

    // Windows can't have a file of this name either, so only elsewhere.
    #[cfg(not(windows))]
    {
        phone.has("Calls/a.m4a", "a");
        phone.has("Calls/Call 12:30.m4a", "bb");
        phone.left(vec![folder("Calls", false)]).await;
        assert_eq!(phone.text("Calls/a.m4a"), None);
        assert_eq!(phone.text("Calls/Call 12:30.m4a").as_deref(), Some("bb"));
    }
    phone.0.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_file_goes_only_in_the_version_that_was_shown() {
    let phone = Phone::new().await;
    let deletes = Deletes::default();
    phone.has("a.txt", "old");
    let shown = phone.file("a.txt").await;
    phone.has("a.txt", "edited on the phone");
    assert!(!phone.only(std::slice::from_ref(&shown)).await);
    assert!(!phone.deleted(&deletes, "a.txt", version_of(&shown)).await);
    assert!(!phone.deleted(&deletes, "a.txt", None).await, "nobody knows which was shown");
    phone.left(vec![shown]).await;
    assert_eq!(phone.text("a.txt").as_deref(), Some("edited on the phone"));

    let shown = phone.file("a.txt").await;
    assert!(phone.only(std::slice::from_ref(&shown)).await);
    assert!(phone.deleted(&deletes, "a.txt", version_of(&shown)).await);
    assert_eq!(phone.text("a.txt"), None);
    // Gone already is as good.
    assert!(phone.only(std::slice::from_ref(&shown)).await);
    assert!(phone.deleted(&deletes, "a.txt", version_of(&shown)).await);
    phone.0.stop().await;
}

/// Explorer deletes the files in a folder, then the folder, and Windows reports them all at
/// about the same time.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_folder_waits_for_its_files_and_stays_with_others_in_it() {
    let phone = Phone::new().await;
    let deletes = Arc::new(Deletes::default());
    for older in [false, true] {
        phone.0.older.store(older, Ordering::Relaxed);
        phone.has("Trip/a.txt", "a");
        let shown = version_of(&phone.file("Trip/a.txt").await);
        let file = deletes.begin("Trip/a.txt");
        let _folder = deletes.begin("Trip");
        let (folder_gone, file_gone) = tokio::join!(phone.deleted(&deletes, "Trip", None), async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert!(phone.at("Trip/a.txt").exists(), "the folder waits");
            let gone = phone.deleted(&deletes, "Trip/a.txt", shown).await;
            drop(file);
            gone
        });
        assert!(file_gone && folder_gone, "older: {older}");
        assert!(!phone.at("Trip").exists());

        phone.has("Trip/not shown.txt", "b");
        assert!(!phone.deleted(&deletes, "Trip", None).await);
        assert_eq!(phone.text("Trip/not shown.txt").as_deref(), Some("b"), "older: {older}");
        fs::remove_dir_all(phone.at("Trip")).unwrap();
    }
    phone.0.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_became_a_file_on_the_phone_stays_one() {
    let phone = Phone::new().await;
    phone.has("Trip", "a file by now");
    assert!(!phone.deleted(&Deletes::default(), "Trip", None).await);
    phone.left(vec![folder("Trip", true)]).await;
    assert_eq!(phone.text("Trip").as_deref(), Some("a file by now"));
    phone.0.stop().await;
}

#[tokio::test]
async fn what_is_deleted_covers_what_is_in_it_until_it_ended() {
    let deletes = Arc::new(Deletes::default());
    let one = deletes.begin("DCIM/Trip");
    let again = deletes.begin("dcim/trip");
    assert!(deletes.covers("DCIM/Trip") && deletes.covers("DCIM/Trip/a.jpg"));
    assert!(!deletes.covers("DCIM") && !deletes.covers("DCIM/Trip 2"));
    assert!(deletes.any_in("DCIM"));
    assert!(!deletes.any_in("DCIM/Trip"), "it doesn't wait for itself");
    drop(one);
    assert!(deletes.covers("DCIM/Trip"), "deleted twice");
    let waiting = tokio::spawn({
        let deletes = Arc::clone(&deletes);
        async move {
            deletes.none_in("DCIM").await;
            deletes.none_over("DCIM/Trip/a.jpg").await;
        }
    });
    drop(again);
    tokio::time::timeout(Duration::from_secs(10), waiting).await.unwrap().unwrap();
    assert!(!deletes.covers("DCIM/Trip"));
}

#[tokio::test(start_paused = true)]
async fn a_folder_isnt_filled_while_things_in_it_are_deleted() {
    let deletes = Arc::new(Deletes::default());
    assert!(!deletes.disturbs("") && !deletes.disturbs("DCIM"));
    let one = deletes.begin("DCIM/Trip/a.jpg");
    assert!(deletes.disturbs("dcim/trip"));
    assert!(!deletes.disturbs("DCIM") && !deletes.disturbs(""), "what's beside the folder can come");
    drop(one);
    assert!(!deletes.disturbs("DCIM/Trip"));
    // The folder itself, and all in it.
    deletes.announce("DCIM/Trip");
    assert!(deletes.disturbs("DCIM") && deletes.disturbs("DCIM/Trip") && deletes.disturbs("DCIM/Trip/Day 1"));
    assert!(!deletes.disturbs("DCIM/Trip 2") && !deletes.disturbs("Music"));
}

/// Android keeps what's in its trash in the folder it was in, and goes by the name.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_of_photos_goes_and_they_stay_in_the_phones_trash() {
    let phone = Phone::new().await;
    for older in [false, true] {
        phone.0.older.store(older, Ordering::Relaxed);
        // One the user put in the trash before, and two of the same name.
        phone.has("DCIM/Trip/.trashed-1700000000-old.jpg", "old");
        phone.has("DCIM/Trip/a.jpg", "a");
        phone.has("DCIM/Trip/Day 1/a.jpg", "a of day 1");
        phone.has("DCIM/Trip/notes.txt", "n");
        let mut items = vec![folder("DCIM/Trip", true), phone.file("DCIM/Trip/a.jpg").await];
        items.push(phone.file("DCIM/Trip/notes.txt").await);
        items.extend([folder("DCIM/Trip/Day 1", true), phone.file("DCIM/Trip/Day 1/a.jpg").await]);
        assert!(phone.only(&items).await, "what's in the trash isn't lost by a move");
        phone.left(items).await;
        assert!(!phone.at("DCIM/Trip").exists(), "older: {older}");
        let mut trash: Vec<(String, String)> = fs::read_dir(phone.at("DCIM"))
            .unwrap()
            .map(|entry| entry.unwrap())
            .map(|entry| {
                (entry.file_name().into_string().unwrap(), fs::read_to_string(entry.path()).unwrap())
            })
            .collect();
        trash.sort();
        let names: Vec<&str> = trash.iter().map(|(name, _)| name.as_str()).collect();
        let wanted =
            [".trashed-1700000000-old.jpg", ".trashed-1800000000-a 2.jpg", ".trashed-1800000000-a.jpg"];
        assert_eq!(names, wanted);
        let mut texts: Vec<&str> = trash.iter().map(|(_, text)| text.as_str()).collect();
        texts.sort();
        assert_eq!(texts, ["a", "a of day 1", "old"], "none took the place of another");
        fs::remove_dir_all(phone.at("DCIM")).unwrap();

        // At the top, and not with something else in it.
        phone.has("Trip/b.jpg", "b");
        phone.has("Trip/new.txt", "came since");
        phone.left(vec![folder("Trip", true), phone.file("Trip/b.jpg").await]).await;
        assert_eq!(phone.text("Trip/new.txt").as_deref(), Some("came since"));
        assert_eq!(phone.text("Trip/.trashed-1800000000-b.jpg").as_deref(), Some("b"));
        fs::remove_file(phone.at("Trip/new.txt")).unwrap();
        assert!(remove_folder(&phone.0.pc, phone.0.phone_id, "Trip").await.unwrap());
        assert!(!phone.at("Trip").exists());
        assert_eq!(phone.text(".trashed-1800000000-b.jpg").as_deref(), Some("b"));
        fs::remove_file(phone.at(".trashed-1800000000-b.jpg")).unwrap();
    }
    phone.0.stop().await;
}

/// Up to 0.1.7 File Explorer showed what's in the phone's trash, and may still.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_in_the_phones_trash_is_never_deleted_from_here() {
    const OLD: &str = ".trashed-1700000000-old.jpg";
    let phone = Phone::new().await;
    let deletes = Deletes::default();
    let at = format!("Trip/{OLD}");
    phone.has(&at, "old");
    let shown = phone.file(&at).await;
    assert!(phone.deleted(&deletes, &at, version_of(&shown)).await, "it needn't show again");
    assert_eq!(phone.text(&at).as_deref(), Some("old"));
    assert!(phone.only(&[folder("Trip", true), shown.clone()]).await);
    phone.left(vec![folder("Trip", true), shown]).await;
    assert!(!phone.at("Trip").exists());
    assert_eq!(phone.text(OLD).as_deref(), Some("old"), "beside its folder, still in the trash");
    phone.0.stop().await;
}

/// The phone turns away more than eight requests at once.
#[tokio::test(flavor = "multi_thread")]
async fn many_files_that_left_at_once_all_go() {
    let phone = Phone::new().await;
    let deletes = Arc::new(Deletes::default());
    let mut items = Vec::new();
    for n in 0..60 {
        phone.has(&format!("DCIM/{n}.jpg"), "photo");
        items.push(phone.file(&format!("DCIM/{n}.jpg")).await);
    }
    let left = tokio::task::JoinSet::from_iter(items.into_iter().map(|item| {
        let (pc, device, deletes) = (phone.0.pc.clone(), phone.0.phone_id, Arc::clone(&deletes));
        async move { delete_left(&pc, device, &deletes, vec![item]).await }
    }));
    left.join_all().await;
    let kept = fs::read_dir(phone.at("DCIM")).unwrap().flatten();
    let kept: Vec<_> = kept.filter(|e| !e.file_name().to_string_lossy().starts_with(".trashed-")).collect();
    assert!(kept.is_empty(), "{} stayed", kept.len());
    phone.0.stop().await;
}
