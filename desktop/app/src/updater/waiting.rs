// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Since when this version has had an update waiting for a quiet moment. The first one that was
//! ready counts: with a newer one every day or two, each starting over, none would ever have waited
//! long enough. Kept over restarts, until another version runs or there's nothing to install.

use serde::{Deserialize, Serialize};

use super::*;

const WAITING_FILE: &str = "update-waiting.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Waiting {
    /// The version that runs, and would be replaced.
    version: String,
    /// When the first update was ready, in Unix seconds.
    since: u64,
}

fn read(data_dir: &Path, running: &str) -> Option<u64> {
    let text = std::fs::read_to_string(data_dir.join(WAITING_FILE)).ok()?;
    let waiting: Waiting = serde_json::from_str(&text).ok()?;
    (waiting.version == running).then_some(waiting.since)
}

/// An update for the version `running` has been ready for as long as `ready`.
pub(super) fn note(data_dir: &Path, running: &str, ready: Duration, now: u64) {
    if read(data_dir, running).is_some() {
        return;
    }
    let waiting = Waiting { version: running.to_owned(), since: now.saturating_sub(ready.as_secs()) };
    let written = serde_json::to_string(&waiting)
        .map_err(std::io::Error::other)
        .and_then(|text| std::fs::write(data_dir.join(WAITING_FILE), text));
    if let Err(e) = written {
        tracing::debug!(error = %e, "couldn't note since when an update waits");
    }
}

/// How long updates have waited by `now`, `None` when none was ready yet. A clock that was changed
/// counts as time gone by, as for an install that failed ([`attempt`]).
pub(super) fn so_far(data_dir: &Path, running: &str, now: u64) -> Option<Duration> {
    read(data_dir, running).map(|since| Duration::from_secs(now.abs_diff(since)))
}

/// Nothing waits any more, or updates don't install by themselves.
pub(super) fn forget(data_dir: &Path) {
    let _ = std::fs::remove_file(data_dir.join(WAITING_FILE));
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;
    const DAY: u64 = 24 * 3600;

    #[test]
    fn a_newer_update_doesnt_start_the_wait_over() {
        let dir = tempfile::tempdir().unwrap();
        let waited = |day: u64| so_far(dir.path(), "0.1.9", NOW + day * DAY);
        assert_eq!(waited(0), None);
        // A new Nightly each day, whose installer was just downloaded.
        for day in 0..4 {
            note(dir.path(), "0.1.9", Duration::from_secs(60), NOW + day * DAY);
            let waits = waited(day);
            assert_eq!(waits, Some(Duration::from_secs(day * DAY + 60)));
            assert_eq!(holds_back(true, waits), day < 3, "files are copied all the time, day {day}");
        }
    }

    #[test]
    fn the_wait_ends_with_the_version_that_runs_or_with_the_update() {
        let dir = tempfile::tempdir().unwrap();
        note(dir.path(), "0.1.9", Duration::ZERO, NOW);
        assert_eq!(so_far(dir.path(), "0.1.10", NOW + DAY), None, "it was installed");
        note(dir.path(), "0.1.10", Duration::ZERO, NOW + DAY);
        assert_eq!(so_far(dir.path(), "0.1.10", NOW + 2 * DAY), Some(Duration::from_secs(DAY)));
        forget(dir.path());
        assert_eq!(so_far(dir.path(), "0.1.10", NOW + 2 * DAY), None);
        std::fs::write(dir.path().join(WAITING_FILE), "{").unwrap();
        assert_eq!(so_far(dir.path(), "0.1.10", NOW), None);
    }
}
