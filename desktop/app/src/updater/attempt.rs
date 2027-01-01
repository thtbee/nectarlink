// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What's kept of an update handed to [`TASK`], so one the task can't install
//! isn't tried over and over: the app quits before it can hear how the task
//! got on, so the attempt is written down first and forgotten once a version
//! at least as new runs. While it's still there at a start, the task failed.

use serde::{Deserialize, Serialize};

use super::*;

const ATTEMPT_FILE: &str = "update-attempt.json";
const HOUR: u64 = 3600;

/// The last update the task was asked to install.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Attempt {
    pub(super) version: String,
    /// How often the task was asked for this version.
    pub(super) count: u32,
    /// The last time, in Unix seconds.
    pub(super) at: u64,
    /// The user has been told this version didn't install.
    pub(super) told: bool,
    /// How many of them the daily count has as failed.
    pub(super) counted: u32,
}

/// How long to leave a version alone after `count` attempts, in seconds. Never
/// for good: what was in the way may be gone, and the next one weeks away.
fn wait_after(count: u32) -> u64 {
    match count {
        0 => 0,
        1 => HOUR,
        2 => 6 * HOUR,
        3 => 24 * HOUR,
        _ => 72 * HOUR,
    }
}

/// Whether `version` may install by itself at `now`. A newer version than the
/// one that failed starts over, after the shortest wait. A clock set back
/// counts as time gone by, so it can't hold an update back for good.
pub(super) fn may_try(now: u64, last: Option<&Attempt>, version: &str) -> bool {
    let Some(last) = last else { return true };
    let count = if last.version == version { last.count } else { last.count.min(1) };
    now.abs_diff(last.at) >= wait_after(count)
}

/// The record after asking the task for `version` at `now`.
#[cfg(any(windows, test))]
pub(super) fn after_asking(last: Option<Attempt>, version: &str, now: u64) -> Attempt {
    match last {
        Some(last) if last.version == version => {
            Attempt { count: last.count.saturating_add(1), at: now, ..last }
        }
        _ => Attempt { version: version.to_owned(), count: 1, at: now, ..Attempt::default() },
    }
}

pub(super) fn read(data_dir: &Path) -> Option<Attempt> {
    let text = std::fs::read_to_string(data_dir.join(ATTEMPT_FILE)).ok()?;
    serde_json::from_str(&text).ok().filter(|attempt: &Attempt| attempt.count > 0)
}

fn write(data_dir: &Path, attempt: &Attempt) -> std::io::Result<()> {
    let text = serde_json::to_string(attempt).map_err(std::io::Error::other)?;
    std::fs::write(data_dir.join(ATTEMPT_FILE), text)
}

pub(super) fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether the task may be asked for `version` without the user, now.
pub(super) fn may_try_now(version: &str) -> bool {
    may_try(now(), read(&core_host::host().data_dir).as_ref(), version)
}

/// Whether the task was asked for `version` and it didn't install: "Update"
/// then asks for an administrator instead of handing it over again. What
/// failed with another version says nothing about this one, and somebody
/// without administrator rights couldn't go on.
pub(super) fn task_failed(data_dir: &Path, version: &str) -> bool {
    read(data_dir).is_some_and(|attempt| attempt.version == version)
}

/// Whether the update has failed more than once: the first time may have been bad
/// luck, and it's tried again soon.
pub(super) fn failed_again(data_dir: &Path) -> bool {
    read(data_dir).is_some_and(|attempt| attempt.count > 1)
}

/// Notes that the task is about to be asked for `version`.
#[cfg(any(windows, test))]
pub(super) fn note_asked(data_dir: &Path, version: &str) -> std::io::Result<()> {
    write(data_dir, &after_asking(read(data_dir), version, now()))
}

/// The attempt just noted wasn't one after all: `before` is what there was.
#[cfg(any(windows, test))]
pub(super) fn put_back(data_dir: &Path, before: Option<Attempt>) {
    let done = match before {
        Some(before) => write(data_dir, &before),
        None => std::fs::remove_file(data_dir.join(ATTEMPT_FILE)),
    };
    if let Err(e) = done {
        tracing::debug!(error = %e, "couldn't take the attempt back");
    }
}

/// This version is running: an attempt at it (or an older one) went through.
pub(super) fn settle(data_dir: &Path, current: &str) {
    if read(data_dir).is_some_and(|attempt| !is_newer(&attempt.version, current)) {
        let _ = std::fs::remove_file(data_dir.join(ATTEMPT_FILE));
    }
}

/// An attempt that's still there when the app starts failed. Returns why the first time it's
/// asked, from what the task and setup wrote (`last`) since then. Not when this PC went back:
/// that's counted where it's said ([`tell_if_back`]).
pub(super) fn newly_failed(data_dir: &Path, last: Option<&result::Last>) -> Option<Outcome> {
    let attempt = read(data_dir).filter(|attempt| attempt.count > attempt.counted)?;
    let outcome = last
        .filter(|last| last.at >= attempt.at && last.outcome != Outcome::Worked)
        // Nothing was written: the task didn't get that far.
        .map_or(Outcome::NotStarted, |last| last.outcome);
    if let Err(e) = write(data_dir, &Attempt { counted: attempt.count, ..attempt }) {
        tracing::debug!(error = %e, "couldn't note that the failed update was counted");
    }
    (!matches!(outcome, Outcome::WentBack | Outcome::TakenBack)).then_some(outcome)
}

/// The attempt that was just made failed while the app went on: it's counted already.
#[cfg(any(windows, test))]
pub(super) fn note_counted(data_dir: &Path) {
    if let Some(attempt) = read(data_dir)
        && let Err(e) = write(data_dir, &Attempt { counted: attempt.count, ..attempt })
    {
        tracing::debug!(error = %e, "couldn't note that the failed update was counted");
    }
}

/// Whether to say that the update didn't install: once for each version.
pub(super) fn should_tell(data_dir: &Path) -> bool {
    let Some(attempt) = read(data_dir) else { return true };
    if attempt.told {
        return false;
    }
    if let Err(e) = write(data_dir, &Attempt { told: true, ..attempt }) {
        tracing::debug!(error = %e, "couldn't note that the failed update was told");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(version: &str, count: u32, at: u64) -> Attempt {
        Attempt { version: version.into(), count, at, ..Attempt::default() }
    }

    #[test]
    fn an_update_put_off_for_the_user_doesnt_count_as_an_attempt() {
        let dir = tempfile::tempdir().unwrap();
        for earlier in [None, Some(asked("0.2.0", 2, 7))] {
            if let Some(earlier) = &earlier {
                write(dir.path(), earlier).unwrap();
            }
            note_asked(dir.path(), "0.2.0").unwrap();
            put_back(dir.path(), earlier.clone());
            assert_eq!(read(dir.path()), earlier);
        }
    }

    #[test]
    fn an_update_that_failed_waits_longer_each_time() {
        assert!(may_try(0, None, "0.2.0"));
        for (count, wait) in [(1, HOUR), (2, 6 * HOUR), (3, 24 * HOUR), (4, 72 * HOUR), (90, 72 * HOUR)] {
            let last = asked("0.2.0", count, 1_000_000);
            assert!(!may_try(1_000_000 + wait - 1, Some(&last), "0.2.0"), "{count}");
            assert!(may_try(1_000_000 + wait, Some(&last), "0.2.0"), "{count}");
        }
    }

    #[test]
    fn a_newer_version_is_tried_again_after_the_shortest_wait() {
        let last = asked("0.2.0", 4, 1_000_000);
        assert!(!may_try(1_000_000 + HOUR - 1, Some(&last), "0.2.1"));
        assert!(may_try(1_000_000 + HOUR, Some(&last), "0.2.1"));
        // The clock was ahead when it failed.
        assert!(may_try(1_000_000 - 2 * HOUR, Some(&last), "0.2.1"));
    }

    #[test]
    fn an_attempt_stays_until_that_version_runs_and_is_told_once() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), None);
        note_asked(dir.path(), "0.2.0").unwrap();
        assert!(!failed_again(dir.path()));
        note_asked(dir.path(), "0.2.0").unwrap();
        assert!(failed_again(dir.path()));
        settle(dir.path(), "0.1.9");
        assert_eq!(read(dir.path()).map(|a| (a.version, a.count)), Some(("0.2.0".into(), 2)));
        // "Update" goes through the task again for the next version.
        assert!(task_failed(dir.path(), "0.2.0") && !task_failed(dir.path(), "0.2.1"));
        assert!(should_tell(dir.path()));
        assert!(!should_tell(dir.path()));
        // Another try at the same version doesn't tell it again; a newer one does.
        note_asked(dir.path(), "0.2.0").unwrap();
        assert!(!should_tell(dir.path()));
        note_asked(dir.path(), "0.2.1").unwrap();
        assert!(should_tell(dir.path()) && !failed_again(dir.path()));
        settle(dir.path(), "0.2.1");
        assert_eq!(read(dir.path()), None);
    }

    #[test]
    fn each_failed_attempt_is_counted_once_with_its_reason() {
        let dir = tempfile::tempdir().unwrap();
        let last = |outcome, at| result::Last { from: String::new(), to: "0.2.0".into(), outcome, at };
        assert_eq!(newly_failed(dir.path(), None), None);
        note_asked(dir.path(), "0.2.0").unwrap();
        let asked_at = read(dir.path()).unwrap().at;
        // What's written is from an update before this one.
        let old = last(Outcome::NoSpace, asked_at - 1);
        assert_eq!(newly_failed(dir.path(), Some(&old)), Some(Outcome::NotStarted));
        assert_eq!(newly_failed(dir.path(), Some(&old)), None, "once");
        note_asked(dir.path(), "0.2.0").unwrap();
        let now = last(Outcome::InUse, asked_at + 5);
        assert_eq!(newly_failed(dir.path(), Some(&now)), Some(Outcome::InUse));
        assert_eq!(newly_failed(dir.path(), Some(&now)), None);
        note_asked(dir.path(), "0.2.0").unwrap();
        note_counted(dir.path());
        assert_eq!(newly_failed(dir.path(), Some(&now)), None, "counted when it failed");
        // It was installed, never ran and went back.
        note_asked(dir.path(), "0.2.0").unwrap();
        let back = last(Outcome::WentBack, asked_at + 9);
        assert_eq!(newly_failed(dir.path(), Some(&back)), None, "counted where it's said");
        // A note from a version that didn't count yet.
        std::fs::write(dir.path().join(ATTEMPT_FILE), r#"{"version":"0.2.0","count":2,"at":5,"told":true}"#)
            .unwrap();
        assert_eq!(newly_failed(dir.path(), None), Some(Outcome::NotStarted));
    }

    #[test]
    fn only_the_version_the_task_didnt_install_asks_for_an_administrator() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!task_failed(dir.path(), "0.2.0"));
        note_asked(dir.path(), "0.2.0").unwrap();
        assert!(task_failed(dir.path(), "0.2.0"));
        assert!(!task_failed(dir.path(), "0.2.1"), "the one with the fix");
    }

    #[test]
    fn a_damaged_record_is_no_record() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(ATTEMPT_FILE), "{").unwrap();
        assert_eq!(read(dir.path()), None);
        assert!(should_tell(dir.path()));
    }
}
