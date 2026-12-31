// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Held while settings are written, and while they're read for a change.
pub(super) static SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The settings this process runs with, and the ones saved on disk.
///
/// `runtime` holds the value each part of the app reads through this
/// module's functions (the tray's clicks, the clipboard lists, the window's
/// place and the rest). It changes only through their setters, as each value
/// did when it had a static of its own: saving the file never changes it, as
/// some of them are only taken up at the next start (USB debugging). Fields
/// without such a function aren't kept up to date here and are never read.
///
/// `saved` is the settings file in `dir` as this process last read or wrote
/// it: read once, by the first reader at startup (see [`saved`]), and
/// replaced by every save to `dir` that goes through this module.
///
/// Every save to `dir` happens under [`SAVE_LOCK`], so saves are one at a
/// time, in order: [`Settings::update`] on the caller's thread, and the
/// changes handed to the store ([`save_changes`], [`save_in_background`])
/// on one writer thread. Each reads the file, makes its changes on it and
/// writes it whole (temp file, flush, rename), so a change made by hand or
/// by another writer in between is kept.
pub(super) struct SettingsStore {
    pub(super) runtime: std::sync::RwLock<Settings>,
    /// Moves whenever either clipboard exclusion list changes.
    pub(super) clipboard_excluded_gen: std::sync::atomic::AtomicU64,
    /// The data folder `saved` comes from, set by the first read.
    dir: std::sync::OnceLock<PathBuf>,
    saved: std::sync::RwLock<Option<std::sync::Arc<Settings>>>,
    /// What was wrong with the file at the first read, until it was said.
    trouble: std::sync::Mutex<Option<Trouble>>,
    /// Changes the writer thread still has to save.
    writer: std::sync::Mutex<Writer>,
    /// Wakes the writer thread, and whoever waits in [`flush`].
    writer_wake: std::sync::Condvar,
    /// How many times `saved` was read from disk: once.
    pub(super) startup_reads: std::sync::atomic::AtomicU32,
    /// How many times the file was read to save a change on it.
    merge_reads: std::sync::atomic::AtomicU32,
    /// How many times the file was written.
    pub(super) writes: std::sync::atomic::AtomicU32,
    /// Called at the points of a save a test stops it at.
    #[cfg(test)]
    pub(super) pause: std::sync::Mutex<Option<PauseHook>>,
}

impl SettingsStore {
    /// Every runtime value at its default, as before anything is applied,
    /// and nothing read yet.
    fn new() -> Self {
        SettingsStore {
            runtime: std::sync::RwLock::new(Settings::default()),
            clipboard_excluded_gen: std::sync::atomic::AtomicU64::new(0),
            dir: std::sync::OnceLock::new(),
            saved: std::sync::RwLock::new(None),
            trouble: std::sync::Mutex::new(None),
            writer: std::sync::Mutex::new(Writer::default()),
            writer_wake: std::sync::Condvar::new(),
            startup_reads: std::sync::atomic::AtomicU32::new(0),
            merge_reads: std::sync::atomic::AtomicU32::new(0),
            writes: std::sync::atomic::AtomicU32::new(0),
            #[cfg(test)]
            pause: std::sync::Mutex::new(None),
        }
    }

    /// Whether `dir` is the data folder this store keeps the saved settings of.
    pub(super) fn keeps(&self, dir: &Path) -> bool {
        self.dir.get().is_some_and(|kept| kept == dir)
    }

    /// The saved settings, when `dir` is the folder this store keeps.
    fn saved_in(&self, dir: &Path) -> Option<std::sync::Arc<Settings>> {
        if !self.keeps(dir) {
            return None;
        }
        self.saved.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// See [`saved`].
    pub(super) fn saved(&self, dir: &Path) -> std::sync::Arc<Settings> {
        if let Some(saved) = self.saved_in(dir) {
            return saved;
        }
        // Under the save lock, so a save can't land between the read and
        // keeping it: it's in what's read, or it comes after and replaces it.
        let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(saved) = self.saved_in(dir) {
            return saved;
        }
        let (loaded, trouble) = Settings::load_repaired(dir);
        let loaded = std::sync::Arc::new(loaded);
        if self.dir.get().is_none() {
            *self.trouble.lock().unwrap_or_else(|e| e.into_inner()) = trouble;
            self.startup_reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            *self.saved.write().unwrap_or_else(|e| e.into_inner()) = Some(loaded.clone());
            // Set last: a reader that sees the folder finds the settings.
            let _ = self.dir.set(dir.to_path_buf());
        }
        loaded
    }

    /// Keeps `settings` as what's saved in `dir`, after they were written
    /// there (or found there unchanged). Called under the save lock.
    pub(super) fn note_saved(&self, dir: &Path, settings: &Settings) {
        if self.keeps(dir) {
            *self.saved.write().unwrap_or_else(|e| e.into_inner()) =
                Some(std::sync::Arc::new(settings.clone()));
        }
    }

    /// The saved settings as last read or written, or the defaults before
    /// the first read.
    fn last_saved(&self) -> Settings {
        self.saved.read().unwrap_or_else(|e| e.into_inner()).as_deref().cloned().unwrap_or_default()
    }

    /// What a change to the file in `dir` (the folder this store keeps) is
    /// made on, and what the file is taken to hold now, so a change that
    /// leaves it as it is isn't written. Normally both are the file as it
    /// is, so a change made there by hand is kept. A file that's gone, can't
    /// be read or isn't settings gets the settings this process last read
    /// or wrote back, not the defaults, and so does a value in it that doesn't
    /// fit. Called under the save lock.
    fn read_for_change(&self, dir: &Path) -> (Settings, Option<Settings>) {
        self.merge_reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match Settings::read_disk(dir) {
            OnDisk::Read { settings, lost } if lost.is_empty() => ((*settings).clone(), Some(*settings)),
            OnDisk::Read { settings, lost } => {
                tracing::warn!(?lost, "settings that can't be read; keeping what they were");
                keep_original(&Settings::path(dir));
                let last = self.last_saved();
                (settings.with_from(&last, &lost).unwrap_or(last), None)
            }
            // Read as the defaults, so a change that leaves them makes no file.
            OnDisk::Missing => (self.last_saved(), Some(Settings::default())),
            OnDisk::Unreadable(e) => {
                tracing::warn!(error = %e, "can't read settings; saving the ones read before");
                (self.last_saved(), None)
            }
            OnDisk::Corrupt(e) => {
                tracing::warn!(error = %e, "settings file is corrupt; saving the ones read before");
                keep_original(&Settings::path(dir));
                (self.last_saved(), None)
            }
        }
    }

    /// Makes `pending`, then `change`, on the file in `dir` (the folder this
    /// store keeps), writes it if that changed it, and keeps the result as
    /// what's saved. Called under the save lock.
    pub(super) fn commit_locked(
        &self,
        dir: &Path,
        pending: &Patch,
        change: impl FnOnce(&mut Settings),
    ) -> std::io::Result<()> {
        let (base, on_disk) = self.read_for_change(dir);
        let mut settings = match pending.apply(&base) {
            Ok(settings) => settings,
            Err(e) => {
                // Only a value this build can't read back does this, and
                // trying again wouldn't change that.
                tracing::error!(error = %e, "can't make the settings changes; they're dropped");
                base
            }
        };
        change(&mut settings);
        if on_disk.as_ref() != Some(&settings) {
            settings.save_locked(dir)?;
            self.writes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        // What's saved and the changes in flight change together, under the
        // writer's lock: what's planned is never the new file with the older
        // changes it was made from on top again.
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        self.note_saved(dir, &settings);
        writer.in_flight = Patch::default();
        Ok(())
    }

    /// Takes the changes waiting for the writer, to save them now, and
    /// whether the after-save callback follows them.
    pub(super) fn take_pending(&self) -> (Patch, bool) {
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        writer.busy = true;
        writer.in_flight = writer.pending.clone();
        (std::mem::take(&mut writer.pending), std::mem::take(&mut writer.notify))
    }

    /// The settings as they'll be once everything handed to the writer is
    /// saved. Called with the writer's lock.
    fn planned(&self, writer: &Writer) -> Settings {
        let saved = self.last_saved();
        let waiting = writer.in_flight.clone().then(writer.pending.clone());
        waiting.apply(&saved).unwrap_or(saved)
    }

    /// After changes taken with [`Self::take_pending`] were saved, or failed
    /// to: saved, the callback that follows them is due; failed, they wait
    /// again, before any handed over since, and are tried again later.
    /// Called under the save lock, by the save that took them: the changes
    /// in flight and the busy mark are only ever another save's after it.
    pub(super) fn finish(self: &std::sync::Arc<Self>, pending: Patch, notify: bool, saved: bool) {
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        writer.busy = false;
        writer.in_flight = Patch::default();
        if saved {
            writer.retry_at = None;
            writer.retry_wait = std::time::Duration::ZERO;
            writer.after_save_due |= notify;
        } else if !pending.is_empty() {
            writer.pending = pending.then(std::mem::take(&mut writer.pending));
            writer.notify |= notify;
            writer.retry_wait = if writer.retry_wait.is_zero() {
                RETRY_FIRST
            } else {
                (writer.retry_wait * 2).min(RETRY_MOST)
            };
            writer.retry_at = Some(std::time::Instant::now() + writer.retry_wait);
        }
        if writer.after_save_due || !writer.pending.is_empty() {
            self.wake(writer);
        } else {
            drop(writer);
            self.writer_wake.notify_all();
        }
    }

    /// Saves what's waiting for the writer, under the save lock.
    fn write_pending(self: &std::sync::Arc<Self>) {
        let Some(dir) = self.dir.get() else {
            // Only a store that keeps a folder is handed changes.
            tracing::error!("settings changes with no folder to save them in; dropped");
            let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
            writer.pending = Patch::default();
            writer.notify = false;
            return;
        };
        let guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (pending, notify) = self.take_pending();
        let result = if pending.is_empty() {
            Ok(())
        } else {
            #[cfg(test)]
            self.pause_at(Pause::WriterTookChanges);
            self.commit_locked(dir, &pending, |_| {})
        };
        if let Err(e) = &result {
            tracing::warn!(error = %e, "can't save settings; trying again");
        }
        self.finish(pending, notify, result.is_ok());
        drop(guard);
    }

    /// Runs the after-save callback while it's due, on this thread. It's
    /// marked running until it returns, so [`Self::flush`] waits for it; when
    /// it's already running elsewhere, that run calls it again once done.
    fn run_after_save(&self) {
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        if writer.after_save_running {
            return;
        }
        while std::mem::take(&mut writer.after_save_due) {
            let hook = writer.after_save;
            writer.after_save_running = true;
            drop(writer);
            if let Some(hook) = hook {
                hook();
            }
            writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
            writer.after_save_running = false;
        }
        drop(writer);
        self.writer_wake.notify_all();
    }

    /// Makes sure the writer thread runs and sees what changed. False when
    /// no thread could be started.
    fn wake(self: &std::sync::Arc<Self>, mut writer: std::sync::MutexGuard<'_, Writer>) -> bool {
        if !writer.running {
            writer.running = true;
            let store = std::sync::Arc::clone(self);
            let started =
                std::thread::Builder::new().name("save-settings".into()).spawn(move || store.run_writer());
            if let Err(e) = started {
                writer.running = false;
                drop(writer);
                tracing::warn!(error = %e, "can't start the settings writer");
                return false;
            }
        }
        drop(writer);
        self.writer_wake.notify_all();
        true
    }

    /// Hands `patch` to the writer. With `after_save`, that runs once it's on disk.
    fn submit(self: &std::sync::Arc<Self>, patch: Patch, after_save: Option<fn()>) {
        if patch.is_empty() {
            return;
        }
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        writer.pending = std::mem::take(&mut writer.pending).then(patch);
        if let Some(hook) = after_save {
            writer.after_save = Some(hook);
            writer.notify = true;
        }
        self.start_writing(writer);
    }

    /// Wakes the writer for what was just handed to it; without a thread,
    /// saves it here: better a moment on this thread than a lost change.
    fn start_writing(self: &std::sync::Arc<Self>, writer: std::sync::MutexGuard<'_, Writer>) {
        if !self.wake(writer) {
            self.write_pending();
            self.run_after_save();
        }
    }

    /// The writer thread: saves what's handed to it, a failed save again
    /// after a wait, and runs the after-save callback. It ends after
    /// [`WRITER_IDLE`] with nothing to do; the next change starts another.
    fn run_writer(self: std::sync::Arc<Self>) {
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if writer.after_save_due && !writer.after_save_running {
                drop(writer);
                self.run_after_save();
                writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
                continue;
            }
            if !writer.pending.is_empty() {
                let wait = writer
                    .retry_at
                    .map(|at| at.saturating_duration_since(std::time::Instant::now()))
                    .filter(|wait| !wait.is_zero());
                if let Some(wait) = wait {
                    writer = self.writer_wake.wait_timeout(writer, wait).unwrap_or_else(|e| e.into_inner()).0;
                } else {
                    drop(writer);
                    self.write_pending();
                    writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
                }
                continue;
            }
            let (guard, waited) =
                self.writer_wake.wait_timeout(writer, WRITER_IDLE).unwrap_or_else(|e| e.into_inner());
            writer = guard;
            if waited.timed_out()
                && writer.pending.is_empty()
                && !writer.after_save_due
                && !writer.after_save_running
            {
                writer.running = false;
                return;
            }
        }
    }

    /// See [`flush`].
    fn flush(self: &std::sync::Arc<Self>, timeout: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        // A save that failed is tried again now, not after its wait.
        writer.retry_at = None;
        let mut tried_here = false;
        loop {
            if writer.pending.is_empty()
                && !writer.busy
                && !writer.after_save_due
                && !writer.after_save_running
            {
                return true;
            }
            let now = std::time::Instant::now();
            if now >= deadline {
                return false;
            }
            if !writer.running && !tried_here {
                tried_here = true;
                self.start_writing(writer);
                writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
                continue;
            }
            self.writer_wake.notify_all();
            writer =
                self.writer_wake.wait_timeout(writer, deadline - now).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

/// The points of a save a test can stop it at.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pause {
    /// A direct update has saved its file; what it took from the writer
    /// isn't marked done yet.
    UpdateSaved,
    /// The writer thread took the changes waiting for it and is about to
    /// save them.
    WriterTookChanges,
}

#[cfg(test)]
type PauseHook = std::sync::Arc<dyn Fn(Pause) + Send + Sync>;

#[cfg(test)]
impl SettingsStore {
    pub(super) fn pause_at(&self, at: Pause) {
        let hook = self.pause.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(hook) = hook {
            hook(at);
        }
    }
}

/// How long the writer thread waits for more to save before it ends.
const WRITER_IDLE: std::time::Duration = std::time::Duration::from_secs(10);
/// The wait before a failed save is tried again, doubled after each
/// failure in a row up to [`RETRY_MOST`].
const RETRY_FIRST: std::time::Duration = std::time::Duration::from_millis(500);
const RETRY_MOST: std::time::Duration = std::time::Duration::from_secs(30);

/// What waits for the writer thread.
#[derive(Default)]
struct Writer {
    /// Changes not on disk yet, made on the file in this order. A key
    /// changed again holds its newest value, so a burst of changes is one
    /// save, and what waits never outgrows the settings' keys.
    pending: Patch,
    /// Whether `after_save` runs once `pending` is on disk.
    notify: bool,
    /// Runs on the writer thread after the Settings page's changes are on
    /// disk: the local API and agents follow what was saved.
    after_save: Option<fn()>,
    /// The changes `after_save` follows are on disk; it hasn't run yet.
    after_save_due: bool,
    /// `after_save` is running and hasn't returned yet.
    after_save_running: bool,
    /// A save is being written, with these changes (kept in `saved` once
    /// it's done).
    busy: bool,
    in_flight: Patch,
    /// The writer thread is running.
    running: bool,
    /// After a failed save: when it's tried again, and the wait before that.
    retry_at: Option<std::time::Instant>,
    retry_wait: std::time::Duration,
}

/// Changes to [`Settings`] by their key in the settings file: each changed
/// key's new value, or `None` for a key the file now leaves out. Saving
/// changes rather than whole settings keeps what others saved meanwhile.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Patch(
    pub(in crate::settings) std::collections::BTreeMap<String, Option<serde_json::Value>>,
);

impl Patch {
    /// The keys whose value differs between `base` and `new`. Not what's kept for a newer
    /// version: whoever made `new` may not have it, and nothing here changes it.
    pub(super) fn between(base: &Settings, new: &Settings) -> serde_json::Result<Patch> {
        let known = |settings: &Settings| {
            let mut object = settings_object(settings)?;
            object.retain(|key, _| key != IMPORT_LATER && !settings.newer.contains_key(key));
            serde_json::Result::Ok(object)
        };
        let (base, new) = (known(base)?, known(new)?);
        let mut changes = std::collections::BTreeMap::new();
        for (key, value) in &new {
            if base.get(key) != Some(value) {
                changes.insert(key.clone(), Some(value.clone()));
            }
        }
        for key in base.keys() {
            if !new.contains_key(key) {
                changes.insert(key.clone(), None);
            }
        }
        Ok(Patch(changes))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// These changes, then `later`'s: for a key both change, `later`'s value.
    pub(super) fn then(mut self, later: Patch) -> Patch {
        self.0.extend(later.0);
        self
    }

    /// `onto` with these changes made.
    pub(super) fn apply(&self, onto: &Settings) -> serde_json::Result<Settings> {
        if self.is_empty() {
            return Ok(onto.clone());
        }
        let mut object = settings_object(onto)?;
        for (key, value) in &self.0 {
            match value {
                Some(value) => {
                    object.insert(key.clone(), value.clone());
                }
                None => {
                    object.remove(key);
                }
            }
        }
        serde_json::from_value(serde_json::Value::Object(object))
    }
}

/// [`Settings::import_later`] in the file.
const IMPORT_LATER: &str = "importLater";

/// Puts `new` in the place of `saved`, which keeps what it has for a newer version.
fn replace_known(saved: &mut Settings, new: &Settings) {
    *saved = Settings {
        import_later: std::mem::take(&mut saved.import_later),
        newer: std::mem::take(&mut saved.newer),
        ..new.clone()
    };
}

/// Saves what's kept of imported files for a newer version ([`Settings::import_later`]).
pub fn save_import_later(dir: &Path, kept: Unknown) {
    save_value_in_background(dir, IMPORT_LATER, |settings| settings.import_later = kept);
}

/// `settings` as the settings file holds them.
pub(super) fn settings_object(
    settings: &Settings,
) -> serde_json::Result<serde_json::Map<String, serde_json::Value>> {
    match serde_json::to_value(settings)? {
        serde_json::Value::Object(object) => Ok(object),
        _ => Err(<serde_json::Error as serde::ser::Error>::custom("settings aren't a JSON object")),
    }
}

/// The store this thread uses, to hand to the writer thread.
pub(super) fn current_store() -> std::sync::Arc<SettingsStore> {
    #[cfg(test)]
    if let Some(store) = SCOPED_STORE.with(|scoped| scoped.borrow().clone()) {
        return store;
    }
    std::sync::Arc::clone(&STORE)
}

/// Saves the Settings page's changes in the background: the fields that
/// differ between `settings` and `base`, what the page handed over last
/// (`None` before its first save: what's saved). Only changes are saved,
/// so a field another part of the app saved meanwhile, which the page
/// still shows as before, keeps the newer value. Changes handed over in
/// quick succession are saved together. `after_save` runs on the writer
/// thread once they're on disk.
pub fn save_changes(dir: &Path, base: Option<&Settings>, settings: &Settings, after_save: fn()) {
    let store = current_store();
    if !store.keeps(dir) {
        // Not the folder whose settings this process keeps: written whole, here.
        match Settings::update(dir, |saved| replace_known(saved, settings)) {
            Ok(()) => after_save(),
            Err(e) => tracing::warn!(error = %e, "can't save preferences"),
        }
        return;
    }
    let base = match base {
        Some(base) => base.clone(),
        None => store.planned(&store.writer.lock().unwrap_or_else(|e| e.into_inner())),
    };
    match Patch::between(&base, settings) {
        Ok(patch) => store.submit(patch, Some(after_save)),
        Err(e) => {
            // Never with fields this build saves; then the whole settings, as before.
            tracing::error!(error = %e, "can't tell what changed in the preferences; saving them whole");
            match Settings::update(dir, |saved| replace_known(saved, settings)) {
                Ok(()) => after_save(),
                Err(e) => tracing::warn!(error = %e, "can't save preferences"),
            }
        }
    }
}

/// Saves one change in the background, after every change handed over
/// before it. `change` is made on the settings as they'll be once those are
/// saved, under the writer's lock, so it must not call back into this module.
// The app's single values are saved with `save_value_in_background` now;
// this stays for a change that may leave the settings as planned.
#[cfg_attr(not(test), allow(dead_code))]
pub fn save_in_background(dir: &Path, change: impl FnOnce(&mut Settings)) {
    queue_change(dir, None, change);
}

/// Saves the value `change` sets for `key` (as the settings file names it)
/// in the background, in order as [`save_in_background`] does, even when
/// it's the value already planned: the file may hold another, edited there
/// meanwhile, and this one is meant.
pub(super) fn save_value_in_background(dir: &Path, key: &str, change: impl FnOnce(&mut Settings)) {
    queue_change(dir, Some(key), change);
}

/// See [`save_in_background`]; with `key`, that key's value is saved
/// whether it changed or not.
fn queue_change(dir: &Path, key: Option<&str>, change: impl FnOnce(&mut Settings)) {
    let store = current_store();
    if !store.keeps(dir) {
        if let Err(e) = Settings::update(dir, change) {
            tracing::warn!(error = %e, "can't save settings");
        }
        return;
    }
    let mut writer = store.writer.lock().unwrap_or_else(|e| e.into_inner());
    let base = store.planned(&writer);
    let mut changed = base.clone();
    change(&mut changed);
    let patch = Patch::between(&base, &changed).and_then(|mut patch| {
        if let Some(key) = key {
            patch.0.insert(key.to_owned(), settings_object(&changed)?.remove(key));
        }
        Ok(patch)
    });
    match patch {
        Ok(patch) if patch.is_empty() => {}
        Ok(patch) => {
            writer.pending = std::mem::take(&mut writer.pending).then(patch);
            store.start_writing(writer);
        }
        Err(e) => tracing::error!(error = %e, "can't tell what changed in the settings; not saved"),
    }
}

/// Waits until the changes handed to the writer are on disk and their
/// callback has run, or `timeout` passes; whether they are. A save that
/// failed is tried again at once. For quitting.
pub fn flush(timeout: std::time::Duration) -> bool {
    current_store().flush(timeout)
}

/// The settings saved in `dir`, shared by everything that reads them at
/// startup: logging, the privacy cleanup before the core starts, the core's
/// configuration, the runtime values and the Settings page. The file is
/// read the first time they're asked for; after that this is what this
/// process last read or wrote there, with every save through this module
/// in it. A change made to the file by hand meanwhile is picked up by the
/// next [`Settings::update`], which reads the file, and by
/// [`Settings::load`], which always does.
///
/// Must not be called while a change is being saved (from inside an
/// update's closure): it takes the save lock.
pub fn saved(dir: &Path) -> std::sync::Arc<Settings> {
    with_store(|store| store.saved(dir))
}

/// What was wrong with the settings file when the app started, for whoever says it: once.
pub fn take_trouble() -> Option<Trouble> {
    with_store(|store| store.trouble.lock().unwrap_or_else(|e| e.into_inner()).take())
}

/// The settings in `dir` as they'll be once every change handed over is saved:
/// what the Settings page compares itself with. Never reads the file once the
/// settings were read, so a file that's held, broken or a moment behind can't
/// undo a choice just made.
pub fn planned(dir: &Path) -> Settings {
    let store = current_store();
    if !store.keeps(dir) {
        return (*store.saved(dir)).clone();
    }
    let writer = store.writer.lock().unwrap_or_else(|e| e.into_inner());
    store.planned(&writer)
}

/// The app's settings store.
static STORE: std::sync::LazyLock<std::sync::Arc<SettingsStore>> =
    std::sync::LazyLock::new(|| std::sync::Arc::new(SettingsStore::new()));

#[cfg(test)]
thread_local! {
    /// A test's own store, while its [`ScopedStore`] lives.
    pub(super) static SCOPED_STORE: std::cell::RefCell<Option<std::sync::Arc<SettingsStore>>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs `f` with the store this thread uses: the app's, or in a test that
/// asked for one, its own.
pub(super) fn with_store<R>(f: impl FnOnce(&SettingsStore) -> R) -> R {
    #[cfg(test)]
    if let Some(store) = SCOPED_STORE.with(|scoped| scoped.borrow().clone()) {
        return f(&store);
    }
    let store: &SettingsStore = &STORE;
    f(store)
}

/// Reads the runtime settings. `read` runs under the store's lock, so it
/// must not call back into this module.
pub(super) fn read_runtime<R>(read: impl FnOnce(&Settings) -> R) -> R {
    with_store(|store| read(&store.runtime.read().unwrap_or_else(|e| e.into_inner())))
}

/// Changes the runtime settings. `change` runs under the store's lock, so
/// it must not call back into this module; side effects come after it.
pub(super) fn change_runtime<R>(change: impl FnOnce(&mut Settings) -> R) -> R {
    with_store(|store| change(&mut store.runtime.write().unwrap_or_else(|e| e.into_inner())))
}

/// A store of its own for the test thread that holds it, so tests that set
/// runtime values never see each other's. The thread goes back to the
/// store it had when this drops.
#[cfg(test)]
pub(super) struct ScopedStore {
    previous: Option<std::sync::Arc<SettingsStore>>,
}

#[cfg(test)]
impl ScopedStore {
    pub(super) fn new() -> Self {
        Self::using(std::sync::Arc::new(SettingsStore::new()))
    }

    /// `store` for this thread too: another thread of a test shares the
    /// store of the thread that made it, from [`current_store`].
    pub(super) fn using(store: std::sync::Arc<SettingsStore>) -> Self {
        let previous = SCOPED_STORE.with(|scoped| scoped.borrow_mut().replace(store));
        ScopedStore { previous }
    }
}

#[cfg(test)]
impl Drop for ScopedStore {
    fn drop(&mut self) {
        let previous = self.previous.take();
        SCOPED_STORE.with(|scoped| *scoped.borrow_mut() = previous);
    }
}
