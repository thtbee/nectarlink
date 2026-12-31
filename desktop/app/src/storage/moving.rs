// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whether files are being copied from or to a phone's folder, in File Explorer or on the Files page,
//! or deleted there, or synced, so that an automatic update waits for them. Only what moved in the last minute counts: a copy that hangs,
//! or that waits for a phone, holds nothing back.

use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

const LATELY: Duration = Duration::from_secs(60);

/// The phone's folder in File Explorer, and the Files page. The next file of a copy comes after a moment, so this goes
/// on for [`LATELY`] after one.
pub(crate) static FOLDER: Moving = Moving::new(true);
/// Folder sync. Over with the pass: a folder with a file that changes all the time is synced every
/// minute or more often.
pub(crate) static SYNC: Moving = Moving::new(false);

pub(crate) struct Moving {
    state: Mutex<State>,
    goes_on: bool,
}

#[derive(Clone, Copy)]
struct State {
    under_way: usize,
    /// When the first of those under way began.
    since: Option<Instant>,
    moved: Option<Instant>,
}

impl Moving {
    const fn new(goes_on: bool) -> Self {
        Self { state: Mutex::new(State { under_way: 0, since: None, moved: None }), goes_on }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Something the core copies begins, until the answer is dropped: how far it is, the core knows.
    pub(crate) fn begin(&self) -> UnderWay<'_> {
        let mut state = self.state();
        state.under_way += 1;
        state.since.get_or_insert_with(Instant::now);
        UnderWay(self)
    }

    /// Part of a file came or went just now, or a file was deleted on the phone.
    pub(crate) fn moved(&self) {
        self.state().moved = Some(Instant::now());
    }

    /// `core`: when the core last copied something, for whomever.
    pub(crate) fn is_moving(&self, core: Option<Instant>, now: Instant) -> bool {
        let State { since, moved, .. } = *self.state();
        let core = core.filter(|at| since.is_some_and(|since| *at >= since));
        [moved, core].into_iter().flatten().any(|at| now.saturating_duration_since(at) < LATELY)
    }
}

pub(crate) struct UnderWay<'a>(&'a Moving);

impl Drop for UnderWay<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.under_way -= 1;
        if state.under_way == 0 {
            state.since = None;
            if !self.0.goes_on {
                state.moved = None;
            }
        }
    }
}

/// Whether files are being copied from or to the phone's folder, or by a folder sync.
pub(crate) fn copying() -> bool {
    let core = crate::core_host::node().and_then(|node| node.storage_moved_at());
    let now = Instant::now();
    FOLDER.is_moving(core, now) || SYNC.is_moving(core, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_counts_for_a_minute_after_its_last_piece() {
        let folder = Moving::new(true);
        assert!(!folder.is_moving(None, Instant::now()));
        folder.moved();
        let now = Instant::now();
        assert!(folder.is_moving(None, now), "between two files too");
        assert!(folder.is_moving(None, now + LATELY / 2));
        assert!(!folder.is_moving(None, now + LATELY), "one that hangs");
    }

    #[test]
    fn an_upload_counts_while_the_core_sends_something_of_it() {
        let folder = Moving::new(true);
        let before = Instant::now();
        assert!(!folder.is_moving(Some(before), before), "somebody else's copy");
        let upload = folder.begin();
        let sent = Instant::now();
        assert!(!folder.is_moving(None, sent), "nothing of it went yet");
        assert!(folder.is_moving(Some(sent), sent));
        assert!(!folder.is_moving(Some(sent), sent + LATELY), "the phone takes no more of it");
        drop(upload);
        assert!(!folder.is_moving(Some(sent), sent), "it failed");
    }

    #[test]
    fn a_sync_counts_until_its_pass_ends() {
        let sync = Moving::new(false);
        let (first, second) = (sync.begin(), sync.begin());
        sync.moved();
        drop(first);
        assert!(sync.is_moving(None, Instant::now()));
        drop(second);
        assert!(!sync.is_moving(Some(Instant::now()), Instant::now()));
        let _next = sync.begin();
        assert!(!sync.is_moving(None, Instant::now()), "the next pass has moved nothing yet");
    }
}
