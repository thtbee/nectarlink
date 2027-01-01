// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Sharper app icons from phones (`mirror.apps.icons`): the PNG files kept of
//! them, `<data>/cache/app-icons/<device>/<app>-<rev>.png`, and which ones to
//! ask a phone for next ([`HdIconsState`]).
//!
//! An icon's revision is the phone's own word for it
//! (`PhoneApp::icon_rev`); it can't be worked out from the icon's bytes.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use nectarlink_core::is_app_key;
pub use nectarlink_core::is_icon_rev;

use crate::icons::{PNG_SIGNATURE, is_picture, safe_name};

/// Requests in a row that may fail before the queue waits for a new need.
const MAX_FAILURES: u8 = 3;

/// Whether `device` can name a directory: what a device ID is written as,
/// letters and digits, so never a separator, `..` or nothing at all.
fn is_device_name(device: &str) -> bool {
    !device.is_empty() && device.len() <= 128 && device.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub fn device_dir(data_dir: &Path, device: &str) -> PathBuf {
    let device = if is_device_name(device) { device } else { "_" };
    data_dir.join("cache").join("app-icons").join(device)
}

fn icon_file_name(key: &str, rev: &str) -> String {
    format!("{}-{rev}.png", safe_name(key))
}

/// `None` unless all of `device`, `key` and `rev` are safe in a path.
pub fn file_path(data_dir: &Path, device: &str, key: &str, rev: &str) -> Option<PathBuf> {
    (is_device_name(device) && is_app_key(key) && is_icon_rev(rev))
        .then(|| device_dir(data_dir, device).join(icon_file_name(key, rev)))
}

/// Keeps an app's icon, only a PNG the app shows ([`is_picture`]). A file
/// already holding it isn't rewritten.
pub fn save(data_dir: &Path, device: &str, key: &str, rev: &str, png: &[u8]) -> Option<PathBuf> {
    if !png.starts_with(PNG_SIGNATURE) || !is_picture(png) {
        return None;
    }
    let path = file_path(data_dir, device, key, rev)?;
    if fs::read(&path).is_ok_and(|kept| kept == png) {
        return Some(path);
    }
    match write_atomic(&path, png) {
        Ok(()) => Some(path),
        Err(e) => {
            // The kind only: the path says which apps a phone has.
            tracing::warn!(kind = ?e.kind(), "can't keep an app's icon");
            None
        }
    }
}

/// Writes beside `path` and renames over it, so a picture is never read half
/// written. The temporary file's name is its own: two writers don't share it.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::Builder::new().suffix(".tmp").tempfile_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// The icons kept in `dir` (a [`device_dir`]) of the apps and revisions in
/// `revs` (app key to revision), by app key. With `prune`, every other `.png`
/// there is deleted: icons of old revisions and of apps that are gone.
pub fn scan(dir: &Path, revs: &HashMap<String, String>, prune: bool) -> HashMap<String, PathBuf> {
    let mut have = HashMap::new();
    let Ok(entries) = fs::read_dir(dir) else { return have };
    // By file name: a clone's key (`pkg.10`) can't be read back out of one.
    let wanted: HashMap<String, &String> = revs
        .iter()
        .filter(|(key, rev)| is_app_key(key) && is_icon_rev(rev))
        .map(|(key, rev)| (icon_file_name(key, rev), key))
        .collect();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if let Some(&key) = wanted.get(name) {
            have.insert(key.clone(), entry.path());
        } else if prune && name.ends_with(".png") {
            let _ = fs::remove_file(entry.path());
        }
    }
    have
}

pub fn remove_device(data_dir: &Path, device: &str) {
    if !is_device_name(device) {
        return;
    }
    if let Err(e) = fs::remove_dir_all(device_dir(data_dir, device))
        && e.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(kind = ?e.kind(), "can't delete a phone's app icons");
    }
}

/// A generation no queue has had, so a fetch left over from a phone that was
/// forgotten can't pass for one of its new queue.
fn new_generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// One phone's sharper icons: what's kept, what was asked for, and what to
/// ask the phone for next. Holds no Qt and does no I/O.
///
/// One fetch runs at a time. It starts when a method returns its generation,
/// takes batches with [`next_batch`](Self::next_batch), and reports each with
/// [`finish_batch`](Self::finish_batch), [`fail_transient`](Self::fail_transient)
/// or [`mark_disabled`](Self::mark_disabled). A newer generation ends it.
#[derive(Debug, Default)]
pub struct HdIconsState {
    revs: HashMap<String, String>,
    have: HashMap<String, PathBuf>,
    /// Apps the phone sent no icon for, not asked again until its next list.
    none: HashSet<String>,
    /// Every app whose icon was ever needed, across lists.
    interest: HashSet<String>,
    /// Newest need first.
    queue: VecDeque<String>,
    /// The phone's list came over this connection, and it sends icons.
    live: bool,
    busy: bool,
    failures: u8,
    generation: u64,
}

impl HdIconsState {
    pub fn have(&self) -> &HashMap<String, PathBuf> {
        &self.have
    }

    pub fn icon_path(&self, key: &str) -> Option<&PathBuf> {
        self.have.get(key)
    }

    /// Takes the saved list, to show kept icons before the phone answers. A
    /// list the phone sent over this connection wins. Returns whether the
    /// icons to show changed.
    pub fn apply_saved(&mut self, revs: HashMap<String, String>, have: HashMap<String, PathBuf>) -> bool {
        if self.live {
            return false;
        }
        let changed = self.have != have;
        self.revs = revs;
        self.have = have;
        changed
    }

    /// Takes the phone's own list; `supported` says it sends icons. Every
    /// needed app not kept is queued again, including ones it had nothing for.
    /// Returns whether the icons to show changed, and the fetch to start.
    pub fn apply_live(
        &mut self,
        revs: HashMap<String, String>,
        have: HashMap<String, PathBuf>,
        supported: bool,
    ) -> (bool, Option<u64>) {
        let changed = self.have != have;
        self.revs = revs;
        self.have = have;
        self.none.clear();
        self.failures = 0;
        self.live = supported;
        self.busy = false;
        self.generation = new_generation();
        let mut queue = std::mem::take(&mut self.queue);
        queue.retain(|key| self.wanted(key));
        let mut rest: Vec<String> =
            self.interest.iter().filter(|key| self.wanted(key) && !queue.contains(key)).cloned().collect();
        rest.sort_unstable();
        queue.extend(rest);
        self.queue = queue;
        (changed, self.start())
    }

    /// The icon of `key` is on screen: moves it to the front if there's one to
    /// fetch. Returns the generation of the fetch to start, if any.
    pub fn need(&mut self, key: String) -> Option<u64> {
        if self.wanted(&key) {
            self.queue.retain(|queued| *queued != key);
            self.queue.push_front(key.clone());
            // Asked for again: worth another try after a bad moment.
            self.failures = 0;
        }
        self.interest.insert(key);
        self.start()
    }

    /// Up to `max_batch` apps to ask for, or `None` when the fetch of
    /// `generation` is over.
    pub fn next_batch(&mut self, generation: u64, max_batch: usize) -> Option<Vec<String>> {
        if generation != self.generation || !self.live {
            return None;
        }
        let mut batch = Vec::new();
        while batch.len() < max_batch
            && let Some(key) = self.queue.pop_front()
        {
            if self.wanted(&key) {
                batch.push(key);
            }
        }
        if batch.is_empty() {
            self.busy = false;
            return None;
        }
        Some(batch)
    }

    /// The phone answered for `requested`. Apps missing from `saved` (key,
    /// revision, file) aren't asked again; a newer revision replaces the
    /// list's. Returns whether the icons changed and whether the fetch goes on.
    pub fn finish_batch(
        &mut self,
        generation: u64,
        requested: &[String],
        saved: Vec<(String, String, PathBuf)>,
    ) -> (bool, bool) {
        if generation != self.generation {
            return (false, false);
        }
        self.failures = 0;
        let mut changed = false;
        let mut got = HashSet::new();
        for (key, rev, path) in saved {
            if !requested.contains(&key) {
                continue;
            }
            got.insert(key.clone());
            self.revs.insert(key.clone(), rev);
            changed |= self.have.insert(key, path.clone()).as_ref() != Some(&path);
        }
        self.none.extend(requested.iter().filter(|key| !got.contains(*key)).cloned());
        let mut queue = std::mem::take(&mut self.queue);
        queue.retain(|key| self.wanted(key));
        self.queue = queue;
        if !self.live || self.queue.is_empty() {
            self.busy = false;
        }
        (changed, self.busy)
    }

    /// A transient failure: requeues `batch`. Returns whether the fetch goes
    /// on; after [`MAX_FAILURES`] in a row it waits for the next need or list.
    pub fn fail_transient(&mut self, generation: u64, batch: Vec<String>) -> bool {
        if generation != self.generation {
            return false;
        }
        for key in batch.into_iter().rev() {
            if self.wanted(&key) && !self.queue.contains(&key) {
                self.queue.push_front(key);
            }
        }
        self.failures = self.failures.saturating_add(1);
        if self.failures >= MAX_FAILURES || !self.live || self.queue.is_empty() {
            self.busy = false;
        }
        self.busy
    }

    /// The phone won't send icons now (it can't, or mirroring is off): nothing
    /// more until its next list. No app counts as having none.
    pub fn mark_disabled(&mut self, generation: u64) {
        if generation != self.generation {
            return;
        }
        self.live = false;
        self.busy = false;
        self.queue.clear();
    }

    /// The phone went offline: what's kept still shows, and nothing is asked
    /// for until its next list.
    pub fn reset_offline(&mut self) {
        self.generation = new_generation();
        self.live = false;
        self.busy = false;
        self.queue.clear();
    }

    /// Whether the phone has an icon for `key` that is still to fetch.
    fn wanted(&self, key: &str) -> bool {
        self.revs.contains_key(key) && !self.have.contains_key(key) && !self.none.contains(key)
    }

    fn start(&mut self) -> Option<u64> {
        if !self.live || self.busy || self.queue.is_empty() {
            return None;
        }
        self.busy = true;
        Some(self.generation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start of a PNG of 96 by 96 pixels.
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x60\0\0\0\x60";
    const DEVICE: &str = "ybndrfg8ejkmcpqx";

    fn revs(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, r)| ((*k).to_owned(), (*r).to_owned())).collect()
    }

    fn keys(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|k| (*k).to_owned()).collect()
    }

    fn kept(key: &str, rev: &str) -> (String, String, PathBuf) {
        (key.to_owned(), rev.to_owned(), PathBuf::from(format!("{key}-{rev}.png")))
    }

    /// A phone whose list has `apps` at revision `aa`, none kept, nothing asked.
    fn live(apps: &[&str]) -> HdIconsState {
        let mut state = HdIconsState::default();
        let listed: Vec<(&str, &str)> = apps.iter().map(|a| (*a, "aa")).collect();
        assert_eq!(state.apply_live(revs(&listed), HashMap::new(), true), (false, None));
        state
    }

    #[test]
    fn icons_are_named_by_app_and_revision() {
        let data = Path::new("data");
        let dir = data.join("cache").join("app-icons").join(DEVICE);
        assert_eq!(device_dir(data, DEVICE), dir);
        assert_eq!(
            file_path(data, DEVICE, "com.example.app", "0a1b2c3d4e5f6789"),
            Some(dir.join("com.example.app-0a1b2c3d4e5f6789.png"))
        );
        // A clone's or work app's own key.
        assert_eq!(
            file_path(data, DEVICE, "com.example.app.10", "ff"),
            Some(dir.join("com.example.app.10-ff.png"))
        );
        // What a device ID is written as is taken.
        let id = nectarlink_core::DeviceId([0x5a; 32]).to_string();
        assert!(file_path(data, &id, "com.example.app", "ff").is_some(), "{id}");
    }

    #[test]
    fn nothing_that_could_leave_the_folder_is_taken() {
        let data = tempfile::tempdir().unwrap();
        let data = data.path();
        for key in ["", "app", "../evil", "com.a/b", "com.example.app.0", "com.example.app-ff"] {
            assert_eq!(file_path(data, DEVICE, key, "ff"), None, "{key}");
            assert_eq!(save(data, DEVICE, key, "ff", PNG), None, "{key}");
        }
        for rev in ["", "FF", "g", "../f", "f.f", &"f".repeat(33)] {
            assert_eq!(file_path(data, DEVICE, "com.example.app", rev), None, "{rev}");
        }
        for device in ["", ".", "..", "a/b", r"a\b", "../x", "/etc"] {
            assert_eq!(file_path(data, device, "com.example.app", "ff"), None, "{device}");
            assert_eq!(save(data, device, "com.example.app", "ff", PNG), None, "{device}");
            assert_eq!(device_dir(data, device), data.join("cache").join("app-icons").join("_"), "{device}");
        }
        assert_eq!(save(data, DEVICE, "com.example.app", "ff", b"GIF89a"), None, "only PNG");
        assert_eq!(save(data, DEVICE, "com.example.app", "ff", &PNG[..12]), None, "no size");
        let narrow = [&PNG[..16], &[0, 0, 0, 1, 0, 0, 0, 96]].concat();
        assert_eq!(save(data, DEVICE, "com.example.app", "ff", &narrow), None, "too narrow to scale");

        // Deleting a device that isn't one deletes nothing.
        let path = save(data, DEVICE, "com.example.app", "ff", PNG).unwrap();
        for device in ["", ".", "..", "../app-icons"] {
            remove_device(data, device);
        }
        assert!(path.is_file());
    }

    #[test]
    fn icons_are_saved_whole_and_deleted_with_their_device() {
        let data = tempfile::tempdir().unwrap();
        let data = data.path();
        let path = save(data, DEVICE, "com.example.app", "ff", PNG).unwrap();
        assert_eq!(fs::read(&path).unwrap(), PNG);
        // The same icon again, then other bytes under the same revision.
        assert_eq!(save(data, DEVICE, "com.example.app", "ff", PNG), Some(path.clone()));
        let other = [PNG, b"2"].concat();
        assert_eq!(save(data, DEVICE, "com.example.app", "ff", &other), Some(path.clone()));
        assert_eq!(fs::read(&path).unwrap(), other);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "no temporary file left");

        let kept = save(data, "otherphone", "com.example.app", "ff", PNG).unwrap();
        remove_device(data, DEVICE);
        assert!(!device_dir(data, DEVICE).exists());
        assert!(kept.is_file(), "another phone's stays");
        remove_device(data, DEVICE);
    }

    #[test]
    fn a_scan_finds_what_is_listed_and_prunes_the_rest() {
        let data = tempfile::tempdir().unwrap();
        let data = data.path();
        let dir = device_dir(data, DEVICE);
        let listed = revs(&[("com.example.app", "bb"), ("com.example.app.10", "bb"), ("com.gone.not", "cc")]);
        assert!(scan(&dir, &listed, true).is_empty(), "no folder yet");
        assert!(!dir.exists());

        let app = save(data, DEVICE, "com.example.app", "bb", PNG).unwrap();
        let clone = save(data, DEVICE, "com.example.app.10", "bb", PNG).unwrap();
        let old = save(data, DEVICE, "com.example.app", "aa", PNG).unwrap();
        let uninstalled = save(data, DEVICE, "com.example.old", "bb", PNG).unwrap();
        let writing = dir.join(".tmp123.tmp");
        fs::write(&writing, b"half").unwrap();
        fs::create_dir(dir.join("folder.png")).unwrap();

        let want = HashMap::from([
            ("com.example.app".to_owned(), app.clone()),
            ("com.example.app.10".to_owned(), clone.clone()),
        ]);
        assert_eq!(scan(&dir, &listed, false), want);
        assert!(old.is_file() && uninstalled.is_file(), "nothing deleted without prune");

        assert_eq!(scan(&dir, &listed, true), want);
        assert!(app.is_file() && clone.is_file());
        assert!(!old.exists() && !uninstalled.exists());
        assert!(writing.is_file(), "a file being written stays");
        assert!(dir.join("folder.png").is_dir());
    }

    #[test]
    fn saved_icons_show_without_asking_the_phone() {
        let mut state = HdIconsState::default();
        let have = HashMap::from([("com.a.one".to_owned(), PathBuf::from("one.png"))]);
        assert!(state.apply_saved(revs(&[("com.a.one", "aa"), ("com.a.two", "aa")]), have.clone()));
        assert!(!state.apply_saved(revs(&[("com.a.one", "aa"), ("com.a.two", "aa")]), have.clone()));
        assert_eq!(state.icon_path("com.a.one"), Some(&PathBuf::from("one.png")));
        assert_eq!(state.have(), &have);
        assert!(!state.live);
        assert_eq!(state.need("com.a.two".into()), None, "offline");
        assert_eq!(state.next_batch(0, 16), None);

        // A saved list read late doesn't undo the phone's own.
        state.apply_live(revs(&[("com.a.one", "bb")]), HashMap::new(), true);
        assert!(!state.apply_saved(revs(&[("com.a.one", "aa")]), have));
        assert_eq!(state.icon_path("com.a.one"), None);
    }

    #[test]
    fn the_phones_list_queues_what_was_asked_for_again() {
        let mut state = HdIconsState::default();
        for key in ["com.a.one", "com.a.two", "com.a.norev", "com.a.kept"] {
            assert_eq!(state.need(key.into()), None, "nothing listed yet");
        }
        let have = HashMap::from([("com.a.kept".to_owned(), PathBuf::from("kept.png"))]);
        let listed = revs(&[("com.a.one", "aa"), ("com.a.two", "aa"), ("com.a.kept", "aa")]);
        let (changed, first) = state.apply_live(listed.clone(), have.clone(), true);
        assert!(changed);
        let first = first.unwrap();
        let batch = state.next_batch(first, 16).unwrap();
        assert_eq!(batch, keys(&["com.a.one", "com.a.two"]));
        assert_eq!(state.finish_batch(first, &batch, Vec::new()), (false, false));
        assert_eq!(state.need("com.a.one".into()), None, "nothing to fetch");

        // The next list asks again, under a new generation.
        let (changed, second) = state.apply_live(listed.clone(), have, true);
        assert!(!changed);
        let second = second.unwrap();
        assert!(second > first);
        assert!(state.none.is_empty());
        assert_eq!(state.next_batch(first, 16), None, "the old fetch is over");
        assert_eq!(state.next_batch(second, 16), Some(keys(&["com.a.one", "com.a.two"])));

        // A phone that sends no icons is never asked.
        assert_eq!(state.apply_live(listed, HashMap::new(), false).1, None);
        assert_eq!(state.need("com.a.one".into()), None);
    }

    #[test]
    fn the_newest_need_goes_first_and_once() {
        let mut state = live(&["com.a.one", "com.a.two", "com.a.three"]);
        let generation = state.need("com.a.one".into()).unwrap();
        assert_eq!(state.need("com.a.two".into()), None, "one fetch at a time");
        state.need("com.a.three".into());
        state.need("com.a.two".into());
        state.need("com.a.unlisted".into());
        assert_eq!(state.next_batch(generation, 2), Some(keys(&["com.a.two", "com.a.three"])));
        assert_eq!(state.next_batch(generation, 2), Some(keys(&["com.a.one"])));
        assert_eq!(state.next_batch(generation, 2), None);
        assert!(!state.busy);
    }

    #[test]
    fn an_app_the_phone_sends_nothing_for_is_not_asked_again() {
        let mut state = live(&["com.a.one", "com.a.blank", "com.a.later"]);
        let generation = state.need("com.a.blank".into()).unwrap();
        state.need("com.a.one".into());
        let batch = state.next_batch(generation, 16).unwrap();
        // Asked for while the request is out.
        state.need("com.a.later".into());
        state.need("com.a.one".into());
        let answer = vec![kept("com.a.one", "aa"), kept("com.a.unasked", "aa")];
        assert_eq!(state.finish_batch(generation, &batch, answer), (true, true));
        assert_eq!(state.icon_path("com.a.one"), Some(&PathBuf::from("com.a.one-aa.png")));
        assert_eq!(state.icon_path("com.a.unasked"), None);
        assert_eq!(state.need("com.a.blank".into()), None);
        assert_eq!(state.next_batch(generation, 16), Some(keys(&["com.a.later"])));
        // The icon changed since the list: what came is what's kept.
        let answer = vec![kept("com.a.later", "bb")];
        assert_eq!(state.finish_batch(generation, &keys(&["com.a.later"]), answer), (true, false));
        assert_eq!(state.revs["com.a.later"], "bb");
        assert_eq!(state.need("com.a.later".into()), None);
    }

    #[test]
    fn an_answer_to_an_old_fetch_changes_nothing() {
        let mut state = live(&["com.a.one"]);
        let old = state.need("com.a.one".into()).unwrap();
        let batch = state.next_batch(old, 16).unwrap();
        let (_, new) = state.apply_live(revs(&[("com.a.one", "bb")]), HashMap::new(), true);
        let new = new.unwrap();
        assert_eq!(state.finish_batch(old, &batch, vec![kept("com.a.one", "aa")]), (false, false));
        assert!(!state.fail_transient(old, batch.clone()));
        state.mark_disabled(old);
        assert!(state.live && state.busy);
        assert_eq!(state.icon_path("com.a.one"), None);
        assert_eq!(state.next_batch(new, 16), Some(batch));
        // Another phone's queue, or this one's after it was forgotten.
        let mut again = live(&["com.a.one"]);
        assert!(again.need("com.a.one".into()).unwrap() > new);
    }

    #[test]
    fn a_failing_request_stops_after_three_tries() {
        let mut state = live(&["com.a.one", "com.a.two"]);
        let generation = state.need("com.a.two".into()).unwrap();
        state.need("com.a.one".into());
        for tries in 1..=3 {
            let batch = state.next_batch(generation, 16).unwrap();
            assert_eq!(batch, keys(&["com.a.one", "com.a.two"]), "in the same order");
            assert_eq!(state.fail_transient(generation, batch), tries < 3);
        }
        assert!(!state.busy && state.none.is_empty());
        // Asked for again: it tries again, three times over.
        assert_eq!(state.need("com.a.two".into()), Some(generation));
        assert_eq!(state.failures, 0);
        let batch = state.next_batch(generation, 16).unwrap();
        assert_eq!(batch, keys(&["com.a.two", "com.a.one"]));
        assert!(state.fail_transient(generation, batch));

        // So does the phone's next list.
        state.failures = MAX_FAILURES;
        state.busy = false;
        let (_, next) = state.apply_live(revs(&[("com.a.one", "aa")]), HashMap::new(), true);
        assert!(next.is_some());
        assert_eq!(state.failures, 0);
    }

    #[test]
    fn being_turned_down_or_offline_marks_no_app_as_without_an_icon() {
        let mut state = live(&["com.a.one", "com.a.two"]);
        let generation = state.need("com.a.one".into()).unwrap();
        let _ = state.next_batch(generation, 1).unwrap();
        state.need("com.a.two".into());
        state.mark_disabled(generation);
        assert!(!state.live && !state.busy && state.queue.is_empty());
        assert!(state.none.is_empty());
        assert_eq!(state.next_batch(generation, 16), None);
        assert_eq!(state.need("com.a.one".into()), None);

        let listed = revs(&[("com.a.one", "aa"), ("com.a.two", "aa")]);
        let generation = state.apply_live(listed.clone(), HashMap::new(), true).1.unwrap();
        let _ = state.next_batch(generation, 1).unwrap();
        state.reset_offline();
        assert!(!state.live && !state.busy && state.queue.is_empty());
        assert!(state.none.is_empty());
        assert_eq!(state.finish_batch(generation, &keys(&["com.a.one"]), Vec::new()), (false, false));
        assert!(state.none.is_empty());
        assert_eq!(state.need("com.a.one".into()), None);

        // Back again: everything asked for is fetched.
        let generation = state.apply_live(listed, HashMap::new(), true).1.unwrap();
        let mut batch = state.next_batch(generation, 16).unwrap();
        batch.sort();
        assert_eq!(batch, keys(&["com.a.one", "com.a.two"]));
    }
}
