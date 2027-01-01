// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[derive(Debug, Default)]
pub(super) struct State {
    pub(super) tray: Option<Tray>,
    pub(super) generation: u64,
    /// On their way, by token.
    pub(super) jobs: HashMap<u64, Job>,
    last_token: u64,
    /// Staged and ready to drag, by phone and key.
    pub(super) ready: HashMap<(DeviceId, String), PathBuf>,
    /// Why one didn't come.
    pub(super) failed: HashMap<(DeviceId, String), String>,
    /// Files each phone sent while mirrored, newest first.
    pub(super) shared: HashMap<DeviceId, Vec<PathBuf>>,
    /// Each phone's latest one, for the window's chip: a number telling it
    /// from the one before, the file, and when it came.
    pub(super) arrivals: HashMap<DeviceId, (u64, PathBuf, Instant)>,
    last_arrival: u64,
    pub(super) ended: VecDeque<String>,
    /// Why the last item the user asked for didn't come ("" when it did).
    pub(super) problem: String,
    progress_told: Option<Instant>,
}

impl State {
    pub(super) fn job_of(&self, device: DeviceId, key: &str) -> Option<(u64, &Job)> {
        self.jobs.iter().find(|(_, j)| j.device == device && j.key == key).map(|(t, j)| (*t, j))
    }

    /// Starts bringing `key` over: its token and how to cancel it, or `None`
    /// when it's here already, on its way, or too many are being brought
    /// over on spec.
    pub(super) fn begin(
        &mut self,
        device: DeviceId,
        item: &Item,
        prefetch: bool,
        exists: impl Fn(&Path) -> bool,
    ) -> Option<(u64, CancellationToken)> {
        if !prefetch {
            self.problem.clear();
        }
        if let Some(job) = self.jobs.values_mut().find(|j| j.device == device && j.key == item.key) {
            // Pressed while it was coming on spec: now it's wanted.
            job.prefetch &= prefetch;
            return None;
        }
        let at = (device, item.key.clone());
        if self.ready.get(&at).is_some_and(|p| exists(p.as_path())) {
            return None;
        }
        if prefetch && self.jobs.values().filter(|j| j.prefetch).count() >= PREFETCH_AT_ONCE {
            return None;
        }
        self.ready.remove(&at);
        self.failed.remove(&at);
        self.last_token += 1;
        let cancel = CancellationToken::new();
        self.jobs.insert(
            self.last_token,
            Job {
                device,
                key: item.key.clone(),
                name: item.name.clone(),
                done: 0,
                total: item.size,
                prefetch,
                transfer: None,
                cancel: cancel.clone(),
            },
        );
        Some((self.last_token, cancel))
    }

    /// Job `token` ended: whether it was still wanted.
    pub(super) fn finish(&mut self, token: u64, result: Result<PathBuf, String>) -> bool {
        let Some(job) = self.jobs.remove(&token) else { return false };
        let at = (job.device, job.key);
        match result {
            Ok(path) => {
                self.failed.remove(&at);
                self.ready.insert(at, path);
            }
            Err(why) => {
                // Only what the user pressed says why it didn't come.
                if !job.prefetch {
                    self.problem.clone_from(&why);
                }
                self.failed.insert(at, why);
            }
        }
        true
    }

    /// Takes the jobs of `device` (or all) off the list, for cancelling.
    pub(super) fn stop(&mut self, device: Option<DeviceId>) -> Vec<Job> {
        let tokens: Vec<u64> =
            self.jobs.iter().filter(|(_, j)| device.is_none_or(|d| j.device == d)).map(|(t, _)| *t).collect();
        tokens.into_iter().filter_map(|t| self.jobs.remove(&t)).collect()
    }

    /// `device` went away: takes its jobs off the list, for cancelling, but for the files
    /// that were pressed. Those wait for it.
    pub(super) fn phone_left(&mut self, device: DeviceId) -> Vec<Job> {
        let waits = |job: &Job| !job.prefetch && matches!(parse_key(&job.key), Some((Kind::File, _)));
        let tokens: Vec<u64> =
            self.jobs.iter().filter(|(_, j)| j.device == device && !waits(j)).map(|(t, _)| *t).collect();
        tokens.into_iter().filter_map(|t| self.jobs.remove(&t)).collect()
    }

    /// Job `token` has `done` of `total` bytes: whether QML should hear of
    /// it now (at most every [`PROGRESS_EVERY`]).
    pub(super) fn progress(&mut self, token: u64, done: u64, total: u64, now: Instant) -> bool {
        let Some(job) = self.jobs.get_mut(&token) else { return false };
        job.done = done;
        if total > 0 {
            job.total = total;
        }
        if self.progress_told.is_some_and(|at| now.duration_since(at) < PROGRESS_EVERY) {
            return false;
        }
        self.progress_told = Some(now);
        true
    }

    pub(super) fn state_of(&self, device: DeviceId, key: &str, exists: impl Fn(&Path) -> bool) -> ItemState {
        if let Some((_, job)) = self.job_of(device, key) {
            return ItemState::Getting { done: job.done, total: job.total };
        }
        let at = (device, key.to_owned());
        if self.ready.get(&at).is_some_and(|p| exists(p.as_path())) {
            return ItemState::Ready;
        }
        match self.failed.get(&at) {
            Some(why) => ItemState::Failed(why.clone()),
            None => ItemState::Idle,
        }
    }

    /// Files `device` just sent: listed first, and offered in its window's
    /// chip. Whether anything changed.
    pub(super) fn remember_shared(&mut self, device: DeviceId, paths: &[PathBuf], now: Instant) -> bool {
        let Some(newest) = paths.first() else { return false };
        let list = self.shared.entry(device).or_default();
        list.retain(|p| !paths.contains(p));
        for path in paths.iter().rev() {
            list.insert(0, path.clone());
        }
        list.truncate(SHARED_KEPT);
        self.last_arrival += 1;
        self.arrivals.insert(device, (self.last_arrival, newest.clone(), now));
        true
    }

    /// Whether `path` is one of the files a phone just shared, compared as
    /// [`path_key`] does.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(super) fn is_shared(&self, path: &Path) -> bool {
        let wanted = path_key(path);
        !wanted.is_empty() && self.shared.values().flatten().any(|p| path_key(p) == wanted)
    }

    pub(super) fn remember_ended(&mut self, transfer: &str) {
        if !self.ended.iter().any(|t| t == transfer) {
            self.ended.push_back(transfer.to_owned());
            while self.ended.len() > ENDED_KEPT {
                self.ended.pop_front();
            }
        }
    }

    /// `device` was unpaired: everything of it goes, its jobs returned for cancelling.
    pub(super) fn forget(&mut self, device: DeviceId) -> Vec<Job> {
        self.ready.retain(|(d, _), _| *d != device);
        self.failed.retain(|(d, _), _| *d != device);
        self.shared.remove(&device);
        self.arrivals.remove(&device);
        if self.tray.as_ref().is_some_and(|t| t.window.device == device) {
            self.tray = None;
            self.generation = self.generation.wrapping_add(1);
        }
        self.stop(Some(device))
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(super) fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}
