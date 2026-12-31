// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- State ----

#[derive(Debug, Default)]
pub(super) struct Folder {
    pub(super) status: Status,
    /// The folder shown, relative to the phone's storage ("" for its root).
    pub(super) path: String,
    pub(super) entries: Vec<StorageEntry>,
    /// Bumped on each listing asked for, so a slow answer isn't shown late.
    pub(super) visit: u64,
    /// Listed again while what's there stays shown.
    pub(super) refreshing: bool,
    /// When the phone was last asked for it.
    pub(super) asked: Option<Instant>,
    /// It was just listed, and is left alone for a moment ([`crate::worker::rest_after`]).
    pub(super) resting: bool,
    /// The phone said it changed while it was being listed, or right after.
    pub(super) changed: bool,
}

impl Folder {
    /// The phone is asked for it now: the answer has every change before this.
    pub(super) fn ask(&mut self, now: Instant) {
        self.visit += 1;
        self.asked = Some(now);
        self.resting = false;
        self.changed = false;
    }

    /// The phone said it changed. Whether to list it now; while it's being listed, and for a
    /// moment after, once more is enough for all that changes ([`Self::rested`]).
    pub(super) fn note_change(&mut self) -> bool {
        self.changed = self.refreshing || self.resting || self.status == Status::Loading;
        !self.changed && self.status == Status::Ready
    }

    /// The phone answered: how long the folder is left alone now.
    pub(super) fn rest(&mut self, now: Instant) -> Duration {
        self.resting = true;
        let took = self.asked.map_or(Duration::ZERO, |asked| now.saturating_duration_since(asked));
        crate::worker::rest_after(took)
    }

    /// The rest after the listing `visit` is over. Whether to list it once more.
    pub(super) fn rested(&mut self, visit: u64) -> bool {
        if self.visit != visit {
            return false;
        }
        self.resting = false;
        std::mem::take(&mut self.changed) && self.status == Status::Ready
    }
}

/// What a job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Open,
    Save,
    Upload,
    Delete,
    Rename,
    NewFolder,
    Move,
    /// Brings files and folders over to drag them onto the PC.
    Drag,
}

impl JobKind {
    pub fn as_str(self) -> &'static str {
        match self {
            JobKind::Open => "open",
            JobKind::Save => "save",
            JobKind::Upload => "upload",
            JobKind::Delete => "delete",
            JobKind::Rename => "rename",
            JobKind::NewFolder => "newFolder",
            JobKind::Move => "move",
            JobKind::Drag => "drag",
        }
    }
}

#[derive(Debug)]
pub(super) struct Job {
    pub(super) token: u64,
    pub(super) kind: JobKind,
    /// The one file or folder it's for ("" for several).
    pub(super) name: String,
    pub(super) files: usize,
    pub(super) files_done: usize,
    pub(super) bytes: u64,
    pub(super) bytes_done: u64,
    /// It waits for the phone to come back.
    pub(super) waiting: bool,
    /// It began while the phone was only connected over the internet.
    pub(super) relayed: bool,
    pub(super) stop: CancellationToken,
    pub(super) shown_at: Instant,
}

/// Files and folders brought over to drag onto the PC.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Dragged {
    pub(super) device: DeviceId,
    /// The phone's paths, each with its size and date when it came, sorted.
    pub(super) picked: Vec<(String, u64, i64)>,
    /// What the drag carries: their copies here.
    pub(super) copies: Vec<PathBuf>,
}

#[derive(Debug, Default)]
pub(super) struct State {
    pub(super) device: Option<DeviceId>,
    /// Bumped when another phone is opened, so late answers are dropped.
    pub(super) generation: u64,
    pub(super) connected: bool,
    /// Whether the Files view is on screen: changes on the phone refresh it
    /// only then (it lists the folder again as it comes back).
    pub(super) shown: bool,
    pub(super) folder: Folder,
    /// The phone's root, for the places.
    pub(super) root: Vec<StorageEntry>,
    pub(super) options: Options,
    /// The folder's rows as QML reads them, and how many are hidden.
    pub(super) rows: Arc<String>,
    pub(super) shown_count: usize,
    pub(super) hidden_count: usize,
    pub(super) job: Option<Job>,
    pub(super) last_job: u64,
    /// Files the phone has no trash for, waiting to be deleted for good or kept.
    pub(super) untrashable: Vec<String>,
    /// Why the path typed in the path bar wasn't opened ("" for nothing to say).
    pub(super) path_problem: String,
    /// Bumped by each path typed and by opening another folder, so the answer
    /// to a path typed earlier neither opens it nor says it's missing.
    pub(super) typed: u64,
    /// Copies Open brought over in this run: (phone, path) -> (size, modified, copy).
    pub(super) opened: HashMap<(DeviceId, String), (u64, i64, PathBuf)>,
    /// Loaded thumbnail `file:` URLs for the folder shown: path -> (size, modified, url).
    pub(super) thumbs: HashMap<String, (u64, i64, String)>,
    /// Bumped whenever `thumbs` changes, so delegates update without resetting the list.
    pub(super) thumb_revision: u64,
    /// What's here to drag out, for the phone shown.
    pub(super) dragged: Option<Dragged>,
    /// Rows currently visible in the Files view that still want a thumbnail.
    pub(super) wanted_thumbs: HashMap<String, ThumbKey>,
    /// Disk lookups not yet registered with the phone scheduler.
    pub(super) checking_thumbs: HashSet<(u64, ThumbKey)>,
    /// Subset of `wanted_thumbs` registered as active waiters in `storage_thumbs`.
    pub(super) active_thumb_keys: HashMap<String, ThumbKey>,
    /// Keys the phone has no thumbnail for.
    pub(super) failed_thumbs: HashSet<ThumbKey>,
    /// Keys whose thumbnail didn't come (a timeout, a lost connection), and
    /// when: asked for again after a while.
    pub(super) late_thumbs: HashMap<ThumbKey, Instant>,
}

impl State {
    pub(super) fn wants_thumb(&self, generation: u64, visit: u64, key: &ThumbKey) -> bool {
        self.shown
            && self.generation == generation
            && self.folder.visit == visit
            && self.wanted_thumbs.get(&key.path) == Some(key)
    }

    /// A path was typed: its number, which answers to earlier ones no longer match.
    pub(super) fn ask_typed(&mut self) -> u64 {
        self.typed = self.typed.wrapping_add(1);
        self.typed
    }

    /// Another folder is being opened (a refresh of the one shown isn't):
    /// a path typed before it is no longer wanted.
    pub(super) fn navigated(&mut self, path: &str, quiet: bool) {
        if !(quiet && self.folder.path == path) {
            self.typed = self.typed.wrapping_add(1);
        }
    }

    /// Whether the answer to path `typed` asked on `generation` still counts.
    pub(super) fn typed_still_wanted(&self, generation: u64, typed: u64) -> bool {
        self.generation == generation && self.typed == typed
    }

    /// Lists the folder shown again from what's known.
    pub(super) fn relist(&mut self) {
        let shown = shown_entries(&self.folder.path, &self.folder.entries, &self.options);
        self.shown_count = shown.len();
        self.hidden_count = if self.options.show_hidden {
            0
        } else {
            self.folder.entries.iter().filter(|e| is_hidden(&self.folder.path, e)).count()
        };
        self.rows =
            Arc::new(Value::Array(shown.iter().map(|e| row(&self.folder.path, e)).collect()).to_string());
    }

    /// The entry at `path` in the folder shown.
    pub(super) fn find(&self, path: &str) -> Option<&StorageEntry> {
        let name = self.name_in_folder(path)?;
        self.folder.entries.iter().find(|e| e.name == name)
    }

    /// The name of what's at `path`, when that's in the folder shown.
    fn name_in_folder<'a>(&self, path: &'a str) -> Option<&'a str> {
        let name = match self.folder.path.as_str() {
            "" => path,
            folder => path.strip_prefix(folder)?.strip_prefix('/')?,
        };
        (!name.is_empty() && !name.contains('/')).then_some(name)
    }

    /// The entries at `paths` in the folder shown, in that order, with their
    /// paths. One pass over the folder, however many are picked.
    pub(super) fn find_all(&self, paths: &[String]) -> Vec<(String, StorageEntry)> {
        let by_name: HashMap<&str, &StorageEntry> =
            self.folder.entries.iter().map(|e| (e.name.as_str(), e)).collect();
        paths
            .iter()
            .filter_map(|path| {
                let entry = by_name.get(self.name_in_folder(path)?)?;
                Some((path.clone(), (*entry).clone()))
            })
            .collect()
    }

    /// Starts a job: its number and what stops it, or `None` while another runs.
    pub(super) fn begin_job(&mut self, kind: JobKind, name: String) -> Option<(u64, CancellationToken)> {
        if self.job.is_some() {
            return None;
        }
        self.last_job += 1;
        let stop = CancellationToken::new();
        self.job = Some(Job {
            token: self.last_job,
            kind,
            name,
            files: 0,
            files_done: 0,
            bytes: 0,
            bytes_done: 0,
            waiting: false,
            relayed: false,
            stop: stop.clone(),
            shown_at: Instant::now(),
        });
        Some((self.last_job, stop))
    }

    pub(super) fn job_mut(&mut self, token: u64) -> Option<&mut Job> {
        self.job.as_mut().filter(|j| j.token == token)
    }

    /// Counts what job `token` did; whether it's time to show it.
    pub(super) fn advance(&mut self, token: u64, files: usize, bytes: u64, now: Instant) -> bool {
        let Some(job) = self.job_mut(token) else { return false };
        job.files_done += files;
        job.bytes_done = job.bytes_done.saturating_add(bytes);
        if now.duration_since(job.shown_at) >= PROGRESS_EVERY || (files > 0 && job.files_done >= job.files) {
            job.shown_at = now;
            return true;
        }
        false
    }

    /// The copies to drag for `paths` (in the folder shown), when they're
    /// here and the phone's files haven't changed since they came.
    pub(super) fn drag_copies(
        &self,
        paths: &[String],
        exists: impl Fn(&Path) -> bool,
    ) -> Option<Vec<PathBuf>> {
        let dragged = self.dragged.as_ref().filter(|d| Some(d.device) == self.device)?;
        let mut wanted: Vec<&str> = paths.iter().map(String::as_str).collect();
        wanted.sort_unstable();
        wanted.dedup();
        if wanted.len() != dragged.picked.len() {
            return None;
        }
        let by_name: HashMap<&str, &StorageEntry> =
            self.folder.entries.iter().map(|e| (e.name.as_str(), e)).collect();
        let same = wanted.iter().zip(&dragged.picked).all(|(path, (was, size, modified))| {
            *path == was
                && self.name_in_folder(path).and_then(|name| by_name.get(name)).is_some_and(|e| {
                    e.size == *size && storage_thumbs::normalize_mtime(e.modified) == *modified
                })
        });
        (same && !dragged.copies.is_empty() && dragged.copies.iter().all(|c| exists(c.as_path())))
            .then(|| dragged.copies.clone())
    }

    /// Ends job `token`: whether it was the one running.
    pub(super) fn finish_job(&mut self, token: u64) -> bool {
        if self.job.as_ref().is_some_and(|j| j.token == token) {
            self.job = None;
            return true;
        }
        false
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(super) fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// A system drag out of the list is under way (its own event loop runs):
/// the list hears of changes when it ends, so no row it started from goes
/// meanwhile.
static DRAGGING: AtomicBool = AtomicBool::new(false);
static MISSED: AtomicBool = AtomicBool::new(false);

pub(super) fn changed() {
    if DRAGGING.load(Ordering::Acquire) {
        MISSED.store(true, Ordering::Release);
        return;
    }
    core_host::host().hub.changed(Changes::PHONE_FILES);
}

/// A system drag out of the list started (`true`) or ended.
pub fn set_dragging(on: bool) {
    DRAGGING.store(on, Ordering::Release);
    if !on && MISSED.swap(false, Ordering::AcqRel) {
        changed();
    }
}

pub(super) fn show_message(text: String) {
    crate::bridge::app::show_message(text);
}

/// What the Files view shows.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub device: Option<DeviceId>,
    pub status: Status,
    pub refreshing: bool,
    pub connected: bool,
    pub can_write: bool,
    pub folder: String,
    pub crumbs: Value,
    pub places: Value,
    pub rows: Arc<String>,
    pub shown: usize,
    pub total: usize,
    pub hidden: usize,
    pub sort: SortKey,
    pub descending: bool,
    pub query: String,
    pub show_hidden: bool,
    pub job: Option<JobKind>,
    pub job_name: String,
    pub job_files: usize,
    pub job_files_done: usize,
    pub job_bytes: u64,
    pub job_bytes_done: u64,
    /// It waits for the phone to come back.
    pub job_waiting: bool,
    pub untrashable: usize,
    pub path_problem: String,
    pub thumb_revision: u64,
    /// The phone's paths whose copies are here to drag out.
    pub drag_ready: Vec<String>,
}

pub fn view() -> View {
    let device = state(|s| s.device);
    // The phone says what it allows as it connects: asked each time, as Settings does.
    let can_write = device
        .zip(core_host::node())
        .is_some_and(|(d, node)| node.peer_offers(d, nectarlink_core::STORAGE_WRITE));
    state(|s| View {
        device: s.device,
        status: s.folder.status,
        refreshing: s.folder.refreshing,
        connected: s.connected,
        can_write,
        folder: s.folder.path.clone(),
        crumbs: crumbs(&s.folder.path),
        places: places(&s.root),
        rows: s.rows.clone(),
        shown: s.shown_count,
        total: s.folder.entries.len(),
        hidden: s.hidden_count,
        sort: s.options.sort,
        descending: s.options.descending,
        query: s.options.query.clone(),
        show_hidden: s.options.show_hidden,
        job: s.job.as_ref().map(|j| j.kind),
        job_name: s.job.as_ref().map(|j| j.name.clone()).unwrap_or_default(),
        job_files: s.job.as_ref().map_or(0, |j| j.files),
        job_files_done: s.job.as_ref().map_or(0, |j| j.files_done),
        job_bytes: s.job.as_ref().map_or(0, |j| j.bytes),
        job_bytes_done: s.job.as_ref().map_or(0, |j| j.bytes_done),
        job_waiting: s.job.as_ref().is_some_and(|j| j.waiting),
        untrashable: s.untrashable.len(),
        path_problem: s.path_problem.clone(),
        thumb_revision: s.thumb_revision,
        drag_ready: s
            .dragged
            .as_ref()
            .filter(|d| Some(d.device) == s.device)
            .map(|d| d.picked.iter().map(|(path, _, _)| path.clone()).collect())
            .unwrap_or_default(),
    })
}

pub(super) fn is_online(device: DeviceId) -> bool {
    core_host::host()
        .hub
        .read(|s| s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. })))
}

/// Why something didn't work, in a sentence.
pub(super) fn why(error: &Error) -> String {
    match error {
        Error::Denied => tr!("PhoneFiles", "The phone doesn't share its files with this PC."),
        Error::Offline | Error::NotPaired | Error::Timeout => tr!("PhoneFiles", "The phone isn't connected."),
        Error::NotFound => tr!("PhoneFiles", "That's gone from the phone."),
        Error::Unsupported => tr!("PhoneFiles", "The phone doesn't let this PC change its files."),
        Error::Io(_) => tr!("PhoneFiles", "This PC couldn't write the file."),
        _ => tr!("PhoneFiles", "The phone couldn't do that."),
    }
}

/// [`why`], for a file that was to come here: then it's this PC that's full.
pub(super) fn why_not_here(error: &Error) -> String {
    match error {
        Error::NoSpace => tr!("Setup", "Not enough space on the disk."),
        error => why(error),
    }
}
