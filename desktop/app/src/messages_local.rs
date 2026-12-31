// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What was done with conversations on this PC: deleted, marked unread,
//! archived. This is a layer over what the phone lists: the phone is asked to
//! delete (only when the user chose it, each time) or to mark unread (only
//! when read state is synced) as well, and a phone that can't or won't leaves
//! its conversations and messages as they were. Archiving is this PC's alone.
//! Kept by device in `messages-local.enc` in the data folder, sealed because a
//! chat's ID has a name in it ([`crate::conversation_marks`]), and dropped with
//! the phone.
//!
//! Dates are the phone's, from the conversation's latest message. A mark
//! applies up to the date it was made at, so a message that arrives later
//! shows again: a deleted conversation shows with only what is newer.
//!
//! Chat messages deleted one by one are kept hidden by the store itself
//! (`Node::delete_chat_message`), so they aren't here.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use nectarlink_core::{DataKey, DeviceId};
use serde::{Deserialize, Serialize};

use crate::{conversation_marks, core_host, notification_store::SealedList};

pub(crate) const FILE: SealedList = SealedList { sealed: "messages-local.enc", plain: "messages-local.json" };
/// How long after a failed read it is tried again.
const RETRY_AFTER: Duration = Duration::from_secs(5);

/// What was done on one phone, by conversation ID (`chat:...` for the chats
/// read from notifications).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Local {
    /// Deleted: messages up to this date are hidden. By [`mark`].
    cleared: BTreeMap<String, i64>,
    /// Texts deleted one by one, by conversation: each one's ID and date. The
    /// phone reuses a deleted text's ID for a later one, so the ID alone
    /// could hide a text that was never deleted.
    deleted_texts: BTreeMap<String, BTreeSet<(String, i64)>>,
    /// Conversations whose latest message was deleted: no snippet up to this date.
    blanked: BTreeMap<String, i64>,
    /// Marked unread, until opened.
    unread: BTreeSet<String>,
    /// Archived: listed apart, under Archived, until unarchived or deleted. Only on this PC.
    /// Kept under another name than the `archived` map an older version wrote, which is ignored.
    #[serde(rename = "archivedIds")]
    archived: BTreeSet<String>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn is_chat(thread: &str) -> bool {
    thread.starts_with("chat:")
}

/// What a deletion is kept under. A chat's ID has its name in it, which goes with the
/// chat: a hash of it still tells it when an old notification brings it back.
fn mark(thread: &str) -> Cow<'_, str> {
    if is_chat(thread) && !thread.starts_with("chat:#") {
        Cow::Owned(format!("chat:#{}", &blake3::hash(thread.as_bytes()).to_hex()[..32]))
    } else {
        Cow::Borrowed(thread)
    }
}

impl Local {
    fn is_empty(&self) -> bool {
        *self == Local::default()
    }

    /// Deletes `thread` (latest message `date`): what it has now is hidden.
    pub fn delete_thread(&mut self, thread: &str, date: i64) {
        let at = self.cleared.entry(mark(thread).into_owned()).or_insert(date);
        *at = (*at).max(date);
        let at = *at;
        self.unread.remove(thread);
        self.blanked.remove(thread);
        // A newer message brings it back to the main list, not to Archived.
        self.archived.remove(thread);
        // What the whole conversation's deletion hides needs no entry of its own.
        if let Some(texts) = self.deleted_texts.get_mut(thread) {
            texts.retain(|(_, date)| *date > at);
            if texts.is_empty() {
                self.deleted_texts.remove(thread);
            }
        }
    }

    /// Puts right what an earlier version kept otherwise: the date of a message stamped in the
    /// future, which hid all that came until then (no deletion reaches past `now_ms`), and
    /// deletions under a chat's name.
    fn tidy(&mut self, now_ms: i64) {
        for (thread, at) in std::mem::take(&mut self.cleared) {
            let at = at.min(now_ms);
            let kept = self.cleared.entry(mark(&thread).into_owned()).or_insert(at);
            *kept = (*kept).max(at);
        }
    }

    /// Drops what names a chat. Which ones were deleted stays: an old notification would
    /// bring them back.
    fn forget_chats(&mut self) {
        self.blanked.retain(|thread, _| !is_chat(thread));
        self.unread.retain(|thread| !is_chat(thread));
        self.archived.retain(|thread| !is_chat(thread));
    }

    /// Whether `thread`, with its latest message from `date`, has nothing left to show.
    pub fn thread_hidden(&self, thread: &str, date: i64) -> bool {
        self.cleared.get(mark(thread).as_ref()).is_some_and(|at| date <= *at)
    }

    /// Where a deleted conversation starts: messages up to here are hidden.
    pub fn cleared_at(&self, thread: &str) -> Option<i64> {
        self.cleared.get(mark(thread).as_ref()).copied()
    }

    /// Deletes messages one by one: `texts` are texts' IDs and dates (none for
    /// a chat, whose store keeps them hidden). `last` is the conversation's
    /// latest message's date when it's among them, so the list stops showing
    /// its text.
    pub fn delete_messages<'a>(
        &mut self,
        thread: &str,
        texts: impl IntoIterator<Item = (&'a str, i64)>,
        last: Option<i64>,
    ) {
        let mut texts = texts.into_iter().map(|(id, date)| (id.to_owned(), date)).peekable();
        if texts.peek().is_some() {
            self.deleted_texts.entry(thread.to_owned()).or_default().extend(texts);
        }
        if let Some(date) = last {
            let at = self.blanked.entry(thread.to_owned()).or_insert(date);
            *at = (*at).max(date);
        }
    }

    /// Whether the text `id` of `thread`, sent at `date`, was deleted.
    pub fn message_hidden(&self, thread: &str, id: &str, date: i64) -> bool {
        self.thread_hidden(thread, date)
            || self.deleted_texts.get(thread).is_some_and(|texts| texts.contains(&(id.to_owned(), date)))
    }

    /// Whether the list shows no text for `thread`, whose latest message is from `date`.
    pub fn snippet_hidden(&self, thread: &str, date: i64) -> bool {
        self.blanked.get(thread).is_some_and(|at| date <= *at)
    }

    pub fn mark_unread(&mut self, thread: &str) {
        self.unread.insert(thread.to_owned());
    }

    /// Opened: it's read. Whether it was marked.
    pub fn clear_unread(&mut self, thread: &str) -> bool {
        self.unread.remove(thread)
    }

    pub fn is_marked_unread(&self, thread: &str) -> bool {
        self.unread.contains(thread)
    }

    pub fn is_archived(&self, thread: &str) -> bool {
        self.archived.contains(thread)
    }

    /// Lists `thread` under Archived. It still counts towards the badges and still notifies.
    pub fn archive_thread(&mut self, thread: &str) {
        self.archived.insert(thread.to_owned());
    }

    /// Back to the main list. Whether it was archived.
    pub fn unarchive_thread(&mut self, thread: &str) -> bool {
        self.archived.remove(thread)
    }

    /// How many unread `thread` shows, with its latest message from `date`,
    /// given `count`, what is unread in it otherwise: none when it's deleted,
    /// at least one when it's marked unread. Counted once either way.
    pub fn unread_of(&self, thread: &str, date: i64, count: u32) -> u32 {
        if self.thread_hidden(thread, date) {
            0
        } else if self.is_marked_unread(thread) {
            count.max(1)
        } else {
            count
        }
    }

    /// How many of `thread`'s new texts count towards a badge, given `count`: none when it's
    /// deleted here. Marked unread doesn't add one: that's only shown bold, as on the phone.
    pub fn counted_of(&self, thread: &str, date: i64, count: u32) -> u32 {
        if self.thread_hidden(thread, date) { 0 } else { count }
    }

    /// Forgets what newer messages made stale, given the conversations as
    /// listed now (`(id, latest message date)`), so a deleted latest message
    /// stays blanked only until a newer one arrives. `chats` says which kind
    /// they are. When `complete`, the list has every conversation of that
    /// kind, and what was kept for the others goes: they're gone from the
    /// phone. A chat deleted here is gone from the store too, so its deletion
    /// stays until the store would have aged out what it hid (`now_ms`).
    /// Whether anything changed.
    pub fn reconcile<'a>(
        &mut self,
        listed: impl IntoIterator<Item = (&'a str, i64)>,
        chats: bool,
        complete: bool,
        now_ms: i64,
    ) -> bool {
        let before = self.clone();
        let mut ids = BTreeSet::new();
        for (thread, date) in listed {
            if self.blanked.get(thread).is_some_and(|at| date > *at) {
                self.blanked.remove(thread);
            }
            ids.insert(thread);
        }
        if complete {
            let gone = |thread: &String| is_chat(thread) == chats && !ids.contains(thread.as_str());
            let aged = now_ms.saturating_sub(nectarlink_core::CHAT_RETENTION_SECS.saturating_mul(1000));
            let marks: BTreeSet<Cow<'_, str>> = ids.iter().map(|thread| mark(thread)).collect();
            self.cleared.retain(|thread, at| {
                is_chat(thread) != chats || marks.contains(thread.as_str()) || (chats && *at >= aged)
            });
            self.deleted_texts.retain(|thread, _| !gone(thread));
            self.blanked.retain(|thread, _| !gone(thread));
            self.unread.retain(|thread| !gone(thread));
            self.archived.retain(|thread| !gone(thread));
        }
        *self != before
    }

    /// What was done in a session whose file couldn't be read, added to what
    /// the file says once it can be: deletions are never undone. A mark taken
    /// off meanwhile comes back, which a click on the conversation undoes.
    fn merge(&mut self, other: Local) {
        for (thread, at) in other.cleared {
            let mine = self.cleared.entry(thread).or_insert(at);
            *mine = (*mine).max(at);
        }
        for (thread, texts) in other.deleted_texts {
            self.deleted_texts.entry(thread).or_default().extend(texts);
        }
        for (thread, at) in other.blanked {
            let mine = self.blanked.entry(thread).or_insert(at);
            *mine = (*mine).max(at);
        }
        self.unread.extend(other.unread);
        self.archived.extend(other.archived);
    }
}

/// Everything kept, by device.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    devices: BTreeMap<String, Local>,
}

impl Kept {
    /// Reads the file, or `None` while it can't be: held by another program, or the key store
    /// is locked. It must not be written over then. For `wait` and `give_up` see
    /// [`SealedList::read`].
    fn load(dir: &Path, seal: &DataKey, wait: bool, give_up: bool) -> Option<Kept> {
        // The plain file of an earlier version, or of one gone back to for a while.
        let join = |sealed, plain: Kept| {
            let mut both = Kept { devices: sealed };
            both.merge(plain, &BTreeSet::new());
            both.tidy();
            both.devices
        };
        let mut kept = Kept { devices: FILE.read(dir, seal, wait, give_up, join)? };
        kept.tidy();
        Some(kept)
    }

    fn save(&self, dir: &Path, seal: &DataKey) -> std::io::Result<()> {
        FILE.save(dir, seal, &self.devices)
    }

    fn tidy(&mut self) {
        let now = now_ms();
        self.devices.values_mut().for_each(|local| local.tidy(now));
    }

    /// Adds what was done in a session that couldn't read the file to what the
    /// file says, without the phones unpaired meanwhile.
    fn merge(&mut self, session: Kept, forgotten: &BTreeSet<String>) {
        for (device, local) in session.devices {
            self.devices.entry(device).or_default().merge(local);
        }
        self.devices.retain(|device, _| !forgotten.contains(device));
    }
}

/// The kept state, and whether it can be saved.
#[derive(Debug, Default)]
struct Shelf {
    dir: Option<PathBuf>,
    /// What seals the file, in tests. Otherwise [`conversation_marks::seal`].
    own_seal: Option<Arc<DataKey>>,
    kept: Kept,
    /// The file was read (or there is none): saving can't lose anything.
    /// Until then, what is done stays in memory and the file is read again.
    read: bool,
    tried: Option<Instant>,
    /// Phones unpaired while the file couldn't be read.
    forgotten: BTreeSet<String>,
}

impl Shelf {
    fn new(dir: Option<PathBuf>) -> Shelf {
        let mut shelf = Shelf { read: dir.is_none(), dir, ..Shelf::default() };
        shelf.try_read(true);
        shelf
    }

    /// Reads the file if it wasn't yet, at most every [`RETRY_AFTER`] unless `now`.
    fn try_read(&mut self, now: bool) {
        let Some(dir) = self.dir.clone().filter(|_| !self.read) else { return };
        // Until the platform's key store is known, the file can't be opened.
        let Some(seal) = self.seal() else { return };
        if !now && self.tried.is_some_and(|at| at.elapsed() < RETRY_AFTER) {
            return;
        }
        let first = self.tried.is_none();
        self.tried = Some(Instant::now());
        match Kept::load(&dir, &seal, now, conversation_marks::give_up()) {
            Some(mut kept) => {
                let session = std::mem::take(&mut self.kept);
                let changed = session != Kept::default() || !self.forgotten.is_empty();
                kept.merge(session, &std::mem::take(&mut self.forgotten));
                self.kept = kept;
                self.read = true;
                if changed {
                    self.save();
                }
            }
            None if first => {
                tracing::warn!("can't read what was done with conversations; not saving until it can be");
            }
            None => {}
        }
    }

    fn seal(&self) -> Option<Arc<DataKey>> {
        self.own_seal.clone().or_else(conversation_marks::seal)
    }

    fn save(&self) {
        if !self.read {
            return;
        }
        if let (Some(dir), Some(seal)) = (&self.dir, self.seal())
            && let Err(e) = self.kept.save(dir, &seal)
        {
            tracing::warn!(error = %e, "can't save what was done with conversations");
        }
    }

    fn update<T>(&mut self, device: &str, f: impl FnOnce(&mut Local) -> T) -> T {
        let local = self.kept.devices.entry(device.to_owned()).or_default();
        let before = local.clone();
        let out = f(local);
        let changed = *local != before;
        if local.is_empty() {
            self.kept.devices.remove(device);
        }
        if changed {
            self.save();
        }
        out
    }

    fn move_device(&mut self, old: &str, new: &str) -> bool {
        let Some(local) = self.kept.devices.remove(old) else { return false };
        self.kept.devices.entry(new.to_owned()).or_default().merge(local);
        self.save();
        true
    }

    fn forget(&mut self, device: &str) {
        if !self.read {
            self.forgotten.insert(device.to_owned());
        }
        if self.kept.devices.remove(device).is_some() {
            self.save();
        }
    }
}

impl Shelf {
    /// Everything goes, the file and what was set aside too.
    fn clear(&mut self) {
        self.kept = Kept::default();
        self.forgotten.clear();
        // What it had isn't wanted any more, whether it could be read or not.
        self.read = true;
        if let Some(dir) = &self.dir
            && let Err(e) = FILE.erase(dir)
        {
            tracing::warn!(error = %e, "can't remove what was done with conversations");
        }
    }

    fn forget_chats(&mut self) {
        let before = self.kept.devices.clone();
        self.kept.devices.values_mut().for_each(Local::forget_chats);
        self.kept.devices.retain(|_, local| !local.is_empty());
        if self.kept.devices != before {
            self.save();
        }
    }
}

static KEPT: Mutex<Option<Shelf>> = Mutex::new(None);

/// Runs `f` on the kept state, reading it first on the first use (and again
/// while it couldn't be read).
fn shelf<T>(f: impl FnOnce(&mut Shelf) -> T) -> T {
    let mut guard = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let shelf = match guard.as_mut() {
        Some(shelf) => {
            shelf.try_read(false);
            shelf
        }
        None => guard.insert(Shelf::new(core_host::try_host().map(|h| h.data_dir.clone()))),
    };
    f(shelf)
}

/// What was done on `device`.
pub fn read(device: DeviceId) -> Local {
    shelf(|s| s.kept.devices.get(&device.to_string()).cloned().unwrap_or_default())
}

/// Changes what was done on `device`, and keeps it if `f` changed anything.
pub fn update<T>(device: DeviceId, f: impl FnOnce(&mut Local) -> T) -> T {
    shelf(|s| s.update(&device.to_string(), f))
}

/// What was done on `old` goes to `new`, the same phone paired again: its
/// conversations are the same ones. Whether there was anything.
pub fn move_device(old: DeviceId, new: DeviceId) -> bool {
    shelf(|s| s.move_device(&old.to_string(), &new.to_string()))
}

/// Reads the file now, if it wasn't yet: what opens it is known, or has just become so.
pub fn read_now() {
    shelf(|s| s.try_read(true));
}

/// Forgets what was done with every phone's conversations.
pub fn clear() {
    shelf(Shelf::clear);
}

/// The user starts without the chats: what was done with them goes too, but for which were
/// deleted.
pub fn forget_chats() {
    shelf(Shelf::forget_chats);
}

/// A phone was unpaired: what was done to its conversations goes with it.
pub fn forget(device: DeviceId) {
    shelf(|s| s.forget(&device.to_string()));
}

#[cfg(test)]
mod tests {
    use std::fs;

    use nectarlink_core::PlainKeyProtector;

    use super::*;

    /// The files' key as a start has it.
    fn seal(dir: &Path) -> Arc<DataKey> {
        Arc::new(DataKey::new(dir, conversation_marks::KEY_FILE, Arc::new(PlainKeyProtector)))
    }

    fn load(dir: &Path) -> Kept {
        Kept::load(dir, &seal(dir), false, false).expect("it can be read")
    }

    fn save(kept: &Kept, dir: &Path) {
        kept.save(dir, &seal(dir)).unwrap();
    }

    /// Whether `text` is in any file of the folder, or in a file's name.
    fn on_disk(dir: &Path, text: &str) -> bool {
        fs::read_dir(dir).unwrap().flatten().any(|e| {
            e.file_name().to_string_lossy().contains(text)
                || fs::read(e.path()).is_ok_and(|b| b.windows(text.len()).any(|w| w == text.as_bytes()))
        })
    }

    #[test]
    fn a_plain_file_is_sealed_once_and_then_gone() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join(FILE.plain);
        let kept = br#"{"devices":{"aa":{"cleared":{"chat:wa:maya":200,"8":5},"archivedIds":["chat:wa:ali"],"unread":["10"]}}}"#;
        for sealed_already in [false, true] {
            // Cut off before the plain file went: both are there.
            if !sealed_already {
                assert!(!dir.path().join(FILE.sealed).exists());
            }
            fs::write(&plain, kept).unwrap();
            for start in 0..2 {
                let kept = load(dir.path());
                let aa = &kept.devices["aa"];
                assert!(aa.thread_hidden("chat:wa:maya", 200) && aa.thread_hidden("8", 5), "start {start}");
                assert!(aa.is_archived("chat:wa:ali") && aa.is_marked_unread("10"));
                assert!(!plain.exists() && dir.path().join(FILE.sealed).exists());
                assert!(!on_disk(dir.path(), "maya") && !on_disk(dir.path(), "chat:"));
            }
        }
    }

    /// A key store that's locked: everything that seals or opens fails.
    struct Locked;

    impl nectarlink_core::KeyProtector for Locked {
        fn id(&self) -> u8 {
            9
        }
        fn protect(&self, _: &[u8]) -> std::io::Result<Vec<u8>> {
            Err(std::io::Error::other("locked"))
        }
        fn unprotect(&self, _: &[u8]) -> std::io::Result<Vec<u8>> {
            Err(std::io::Error::other("locked"))
        }
    }

    #[test]
    fn with_a_locked_key_store_nothing_is_lost_or_written_in_plain() {
        let dir = tempfile::tempdir().unwrap();
        let mut kept = Kept::default();
        kept.devices.insert("aa".into(), stored_for("10"));
        save(&kept, dir.path());
        let sealed = fs::read(dir.path().join(FILE.sealed)).unwrap();

        let locked = Arc::new(DataKey::new(dir.path(), conversation_marks::KEY_FILE, Arc::new(Locked)));
        let mut shelf =
            Shelf { dir: Some(dir.path().to_owned()), own_seal: Some(locked), ..Shelf::default() };
        shelf.try_read(true);
        shelf.update("aa", |l| l.archive_thread("chat:wa:maya"));
        assert!(!shelf.read);
        assert_eq!(fs::read(dir.path().join(FILE.sealed)).unwrap(), sealed);
        assert!(!on_disk(dir.path(), "maya"));

        // Unlocked: both are kept.
        shelf.own_seal = Some(seal(dir.path()));
        shelf.try_read(true);
        let aa = &load(dir.path()).devices["aa"];
        assert!(aa.is_marked_unread("10") && aa.is_archived("chat:wa:maya"));
    }

    #[test]
    fn a_deleted_chat_leaves_no_name_and_stays_deleted() {
        let mut local = Local::default();
        local.archive_thread("chat:wa:maya");
        local.mark_unread("chat:wa:maya");
        local.delete_messages("chat:wa:maya", [], Some(90));
        local.delete_thread("chat:wa:maya", 100);
        assert!(!serde_json::to_string(&local).unwrap().contains("maya"));
        assert!(local.thread_hidden("chat:wa:maya", 100));
        assert!(!local.thread_hidden("chat:wa:maya", 101) && !local.thread_hidden("chat:wa:ali", 100));
        // Back with a newer message: the list has it, and the date still counts.
        let now = nectarlink_core::CHAT_RETENTION_SECS * 1000 + 1_000;
        assert!(!local.reconcile([("chat:wa:maya", 101)], true, true, now));
        assert_eq!(local.cleared_at("chat:wa:maya"), Some(100));
        assert!(local.reconcile([], true, true, now));
        assert_eq!(local.cleared_at("chat:wa:maya"), None);
    }

    #[test]
    fn clearing_takes_every_copy_and_starting_without_chats_only_theirs() {
        let dir = tempfile::tempdir().unwrap();
        let mut shelf =
            Shelf { dir: Some(dir.path().to_owned()), own_seal: Some(seal(dir.path())), ..Shelf::default() };
        shelf.try_read(true);
        shelf.update("aa", |l| {
            l.archive_thread("chat:wa:maya");
            l.archive_thread("7");
            l.delete_thread("chat:wa:ali", 100);
            l.delete_thread("8", 100);
        });
        shelf.forget_chats();
        let aa = &load(dir.path()).devices["aa"];
        assert!(!aa.is_archived("chat:wa:maya") && aa.is_archived("7"));
        assert!(aa.thread_hidden("chat:wa:ali", 100) && aa.thread_hidden("8", 100));

        for name in ["messages-local.json", "messages-local.json.bad", "messages-local.enc.bad"] {
            fs::write(dir.path().join(name), b"{}").unwrap();
        }
        shelf.clear();
        assert!(!on_disk(dir.path(), "messages-local"));
        assert_eq!(load(dir.path()), Kept::default());
    }

    #[test]
    fn a_deletion_from_the_future_doesnt_hide_what_comes_now() {
        let mut local = Local::default();
        local.delete_thread("chat:a", 9_000);
        local.delete_thread("7", 100);
        local.tidy(1_000);
        assert!(!local.thread_hidden("chat:a", 1_001));
        assert_eq!((local.cleared_at("chat:a"), local.cleared_at("7")), (Some(1_000), Some(100)));
    }

    #[test]
    fn a_deleted_conversation_shows_again_with_only_what_is_newer() {
        let mut local = Local::default();
        local.delete_thread("7", 100);
        assert!(local.thread_hidden("7", 100), "what the phone still lists stays hidden");
        assert!(!local.thread_hidden("7", 101), "a new message shows it");
        assert!(local.message_hidden("7", "sms:1", 90));
        assert!(local.message_hidden("7", "sms:2", 100));
        assert!(!local.message_hidden("7", "sms:3", 101));
        assert!(!local.message_hidden("8", "sms:1", 90), "another conversation");
        // Deleting again later hides more, never less.
        local.delete_thread("7", 150);
        local.delete_thread("7", 120);
        assert_eq!(local.cleared_at("7"), Some(150));
    }

    #[test]
    fn deleting_a_conversation_drops_its_other_marks() {
        let mut local = Local::default();
        local.mark_unread("7");
        local.delete_messages("7", [("sms:1", 50), ("sms:9", 300)], None);
        local.delete_thread("7", 100);
        assert!(!local.is_marked_unread("7"));
        // The text it already hides needs no entry; a newer one keeps its own.
        assert_eq!(local.deleted_texts.get("7").map(BTreeSet::len), Some(1));
        assert!(local.message_hidden("7", "sms:9", 300));
    }

    #[test]
    fn a_deleted_message_does_not_come_back() {
        let mut local = Local::default();
        local.delete_messages("7", [("sms:5", 500)], None);
        assert!(local.message_hidden("7", "sms:5", 500));
        assert!(!local.message_hidden("7", "sms:6", 500));
        assert!(!local.snippet_hidden("7", 500), "it wasn't the latest");
        // The latest: the list shows no text for it, until a newer message.
        local.delete_messages("7", [("mms:9", 600)], Some(600));
        assert!(local.snippet_hidden("7", 600));
        assert!(!local.snippet_hidden("7", 601));
        assert!(local.reconcile([("7", 601)], false, false, 0));
        assert!(!local.snippet_hidden("7", 600));
    }

    #[test]
    fn a_reused_text_id_does_not_hide_a_new_text() {
        let mut local = Local::default();
        local.delete_messages("7", [("sms:5", 500)], None);
        // The phone gives the next text, in this conversation or another, the same ID.
        assert!(!local.message_hidden("7", "sms:5", 900));
        assert!(!local.message_hidden("8", "sms:5", 500));
        assert!(local.message_hidden("7", "sms:5", 500));
    }

    #[test]
    fn a_chat_message_only_blanks_the_snippet_here() {
        let mut local = Local::default();
        local.delete_messages("chat:a:b", [], Some(70));
        assert!(local.snippet_hidden("chat:a:b", 70));
        assert!(local.deleted_texts.is_empty(), "the store hides chat messages");
    }

    #[test]
    fn unread_stays_until_opened() {
        let mut local = Local::default();
        local.mark_unread("7");
        local.mark_unread("chat:a:b");
        assert!(local.is_marked_unread("7"));
        assert!(local.clear_unread("7"));
        assert!(!local.clear_unread("7"));
        assert!(!local.is_marked_unread("7"));
    }

    #[test]
    fn a_conversation_counts_once() {
        let mut local = Local::default();
        assert_eq!(local.unread_of("7", 100, 3), 3);
        local.mark_unread("7");
        assert_eq!(local.unread_of("7", 100, 0), 1, "marked: one");
        assert_eq!(local.unread_of("7", 100, 3), 3, "marked with three: still three");
        local.delete_thread("7", 100);
        assert_eq!(local.unread_of("7", 100, 3), 0, "deleted: none");
        assert_eq!(local.unread_of("7", 101, 1), 1, "back with a newer text");
    }

    #[test]
    fn marked_unread_adds_nothing_to_a_badge() {
        let mut local = Local::default();
        local.mark_unread("7");
        assert_eq!(local.counted_of("7", 100, 0), 0, "only bold");
        assert_eq!(local.counted_of("7", 100, 3), 3);
        local.delete_thread("7", 100);
        assert_eq!(local.counted_of("7", 100, 3), 0, "deleted: none");
        assert_eq!(local.counted_of("7", 101, 1), 1, "back with a newer text");
    }

    #[test]
    fn what_was_kept_for_conversations_the_phone_no_longer_has_goes() {
        let day = 86_400_000;
        let now = 1_000 * day;
        let mut local = Local::default();
        local.delete_thread("1", 10);
        local.delete_messages("2", [("sms:3", 30)], Some(30));
        local.mark_unread("3");
        local.mark_unread("chat:gone");
        local.delete_thread("chat:old", now - 100 * day);
        local.delete_thread("chat:recent", now - day);

        // A list that may have stopped short keeps everything.
        assert!(!local.reconcile([("3", 40)], false, false, now));
        assert!(local.cleared_at("1").is_some());

        // A whole list: texts the phone dropped go, chats stay.
        assert!(local.reconcile([("3", 40)], false, true, now));
        assert_eq!(local.cleared_at("1"), None);
        assert!(!local.message_hidden("2", "sms:3", 30));
        assert!(local.is_marked_unread("3"));
        assert!(local.is_marked_unread("chat:gone"));

        // The chats: a deleted one stays deleted while the store could still have its messages.
        assert!(local.reconcile([], true, true, now));
        assert!(!local.is_marked_unread("chat:gone"));
        assert_eq!(local.cleared_at("chat:old"), None);
        assert!(local.cleared_at("chat:recent").is_some());
        assert!(local.is_marked_unread("3"), "texts aren't touched by the chats' list");
    }

    #[test]
    fn what_was_done_survives_a_restart_and_goes_with_the_phone() {
        let dir = tempfile::tempdir().unwrap();
        let mut kept = Kept::default();
        let mut local = Local::default();
        local.delete_thread("8", 200);
        local.delete_messages("9", [("sms:1", 50)], Some(50));
        local.mark_unread("10");
        kept.devices.insert("aa".into(), local.clone());
        kept.devices.insert("bb".into(), Local::default());
        save(&kept, dir.path());

        let loaded = load(dir.path());
        assert_eq!(loaded.devices.get("aa"), Some(&local));
        assert!(loaded.devices.get("aa").unwrap().thread_hidden("8", 200));
        assert!(loaded.devices.get("aa").unwrap().message_hidden("9", "sms:1", 50));

        // The last phone gone: no file left.
        save(&Kept::default(), dir.path());
        assert!(!dir.path().join(FILE.sealed).exists());
        assert_eq!(load(dir.path()), Kept::default());
    }

    #[test]
    fn archived_threads_round_trip() {
        let mut local = Local::default();
        assert!(!local.is_archived("7"));
        local.archive_thread("7");
        assert!(local.is_archived("7"));
        assert!(local.unarchive_thread("7"));
        assert!(!local.unarchive_thread("7"));
        assert!(!local.is_archived("7"));
    }

    #[test]
    fn archived_conversations_are_saved_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut local = Local::default();
        local.archive_thread("7");
        local.archive_thread("chat:a:b");
        let mut kept = Kept::default();
        kept.devices.insert("aa".into(), local.clone());
        save(&kept, dir.path());

        let text = serde_json::to_string(&kept).unwrap();
        assert!(text.contains(r#""archivedIds":["7","chat:a:b"]"#), "{text}");
        let loaded = load(dir.path());
        assert_eq!(loaded.devices.get("aa"), Some(&local));
        assert!(loaded.devices["aa"].is_archived("7") && loaded.devices["aa"].is_archived("chat:a:b"));
    }

    #[test]
    fn the_old_archived_map_is_ignored_next_to_archived_ids() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(FILE.plain),
            br#"{"devices":{"aa":{"archived":{"7":100},"archivedIds":["8"],"unread":["10"]}}}"#,
        )
        .unwrap();
        let loaded = load(dir.path());
        assert!(!on_disk(dir.path(), ".bad"), "nothing moved aside");
        let local = loaded.devices.get("aa").expect("the device is kept");
        assert!(local.is_archived("8"));
        assert!(!local.is_archived("7"), "the old map archives nothing");
        assert!(local.is_marked_unread("10"));
    }

    #[test]
    fn deleting_an_archived_conversation_unarchives_it() {
        let mut local = Local::default();
        local.archive_thread("7");
        local.delete_thread("7", 100);
        assert!(!local.is_archived("7"), "a newer text shows it in the main list");
    }

    #[test]
    fn archived_conversations_the_phone_no_longer_has_go() {
        let mut local = Local::default();
        local.archive_thread("3");
        local.archive_thread("4");
        local.archive_thread("chat:a:b");
        // A list that may have stopped short keeps them.
        assert!(!local.reconcile([("3", 40)], false, false, 0));
        assert!(local.is_archived("4"));
        // A whole list of texts: the text it lacks goes, chats stay.
        assert!(local.reconcile([("3", 40)], false, true, 0));
        assert!(local.is_archived("3"));
        assert!(!local.is_archived("4"));
        assert!(local.is_archived("chat:a:b"));
        // The whole list of chats.
        assert!(local.reconcile([], true, true, 0));
        assert!(!local.is_archived("chat:a:b"));
        assert!(local.is_archived("3"), "texts aren't touched by the chats' list");
    }

    #[test]
    fn archived_conversations_from_a_session_that_couldnt_read_the_file_are_kept() {
        let mut file = Local::default();
        file.archive_thread("1");
        let mut session = Local::default();
        session.archive_thread("2");
        file.merge(session);
        assert!(file.is_archived("1") && file.is_archived("2"));
    }

    #[test]
    fn a_file_with_fields_from_before_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(FILE.plain),
            br#"{"devices":{"aa":{"archived":{"7":100},"deleted":["sms:1"],"cleared":{"8":200},"unread":["10"]}}}"#,
        )
        .unwrap();
        let loaded = load(dir.path());
        let local = loaded.devices.get("aa").expect("the device is kept");
        assert!(local.thread_hidden("8", 200));
        assert!(local.is_marked_unread("10"));
        assert!(!local.message_hidden("1", "sms:1", 5), "a bare ID hides nothing");
    }

    #[test]
    fn a_broken_file_is_moved_aside_not_written_over() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE.plain), b"{ nope").unwrap();
        assert_eq!(load(dir.path()), Kept::default());
        assert_eq!(fs::read(dir.path().join("messages-local.json.bad")).unwrap(), b"{ nope");
        assert!(!dir.path().join(FILE.plain).exists());
    }

    #[test]
    fn a_file_that_cant_be_read_is_never_saved_over() {
        let dir = tempfile::tempdir().unwrap();
        let mut kept = Kept::default();
        let mut stored = Local::default();
        stored.delete_thread("8", 200);
        stored.mark_unread("10");
        kept.devices.insert("aa".into(), stored);
        kept.devices.insert("gone".into(), stored_for("1"));
        save(&kept, dir.path());
        let file = dir.path().join(FILE.sealed);
        let on_disk = fs::read(&file).unwrap();

        // The file can't be read: a folder where it should be stands in for a
        // file another program holds.
        let held = tempfile::tempdir().unwrap();
        fs::create_dir(held.path().join(FILE.sealed)).unwrap();
        let mut shelf = Shelf {
            dir: Some(held.path().to_owned()),
            own_seal: Some(seal(held.path())),
            ..Shelf::default()
        };
        shelf.try_read(false);
        assert!(!shelf.read);
        shelf.update("aa", |l| l.delete_thread("9", 300));
        shelf.forget("gone");
        assert!(held.path().join(FILE.sealed).is_dir(), "nothing written over it");

        // Readable again: what the file had and what was done meanwhile, together.
        let mut shelf = Shelf { dir: Some(dir.path().to_owned()), own_seal: Some(seal(dir.path())), ..shelf };
        shelf.try_read(true);
        assert!(shelf.read);
        let aa = shelf.kept.devices.get("aa").unwrap();
        assert!(aa.thread_hidden("8", 200) && aa.thread_hidden("9", 300));
        assert!(aa.is_marked_unread("10"));
        assert!(!shelf.kept.devices.contains_key("gone"), "unpaired meanwhile");
        assert_ne!(fs::read(&file).unwrap(), on_disk, "saved with both");
        assert_eq!(load(dir.path()), shelf.kept);
    }

    fn stored_for(thread: &str) -> Local {
        let mut local = Local::default();
        local.mark_unread(thread);
        local
    }
}
