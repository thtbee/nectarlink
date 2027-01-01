// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! How the last update went: `update-result.json` beside the program, where
//! only administrators can write. The updater writes it, and setup
//! (`nectarlink.nsi`, `UpdateResult`) once it has started. Settings and
//! problem reports show it, and the daily count has its [`Outcome`] and
//! nothing else of it.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Beside the program. Setup writes it too.
const FILE: &str = "update-result.json";

/// How an update ended. The names are in the file, which another version may
/// have written: never change one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Setup runs, or was cut off.
    Installing,
    Worked,
    /// The feed couldn't be read.
    Check,
    /// The build found isn't one to install.
    Refused,
    /// No folder only administrators can change for the download.
    NoFolder,
    /// Not downloaded, or not the file the feed names.
    Download,
    /// Setup didn't start.
    NotStarted,
    NoSpace,
    /// Another program had one of the files open.
    InUse,
    /// Setup couldn't unpack its files.
    Unpack,
    /// Setup unpacks the new version beside the old one, or was cut off there.
    Unpacking,
    /// The new version is unpacked and waits to be tried (the app's `updater/trial.rs`), or was cut off there.
    Unpacked,
    /// The new version didn't run on this PC. Nothing was changed.
    Trial,
    /// Nobody tried it: no copy of the app was there to.
    NoAnswer,
    /// It runs, but somebody used the PC again. It's installed another time.
    PutOff,
    /// The new version never ran properly, so the one before (`from`) is back.
    WentBack,
    /// The user went back to the one before (`from`).
    TakenBack,
    /// Setup stopped for a reason of its own, or a newer version wrote one this doesn't know.
    #[serde(other)]
    Other,
}

impl Outcome {
    /// Whether that's how it ended, not only how far it is.
    pub fn is_final(self) -> bool {
        !matches!(self, Outcome::Unpacking | Outcome::Unpacked | Outcome::Installing)
    }
}

/// The last update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Last {
    /// The version it was to replace. Empty when that isn't known.
    #[serde(default)]
    pub from: String,
    /// The version it was to bring. Empty when none was found.
    #[serde(default)]
    pub to: String,
    pub outcome: Outcome,
    /// When, in Unix seconds: when the file was written.
    #[serde(skip)]
    pub at: u64,
}

/// The last update in the install folder `dir`, `None` when there was none (or before 0.1.9).
pub fn last(dir: &Path) -> Option<Last> {
    // The time and the text of one file: another may take its place meanwhile.
    let mut file = std::fs::File::open(dir.join(FILE)).ok()?;
    let at = file.metadata().and_then(|meta| meta.modified()).ok()?;
    let mut text = Vec::new();
    std::io::Read::read_to_end(&mut file, &mut text).ok()?;
    let mut last: Last = serde_json::from_slice(&text).ok()?;
    // Shown to the user and in reports: versions only.
    for version in [&mut last.from, &mut last.to] {
        if crate::version::compare(version, "0.0.0").is_none() || version.len() > 64 {
            version.clear();
        }
    }
    last.at = at.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    Some(last)
}

/// [`last`], to compare later ones with. One that's being written right now is waited for: taken
/// for none, it would look like a new one afterwards.
pub fn last_so_far(dir: &Path) -> Option<Last> {
    for _ in 0..10 {
        let last = last(dir);
        if last.is_some() || !dir.join(FILE).exists() {
            return last;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    None
}

/// Notes in the install folder `dir` how the update from one version to another went. Needs
/// administrator rights.
pub fn note(dir: &Path, from: &str, to: &str, outcome: Outcome) -> std::io::Result<()> {
    let text = serde_json::to_string(&Last { from: from.into(), to: to.into(), outcome, at: 0 })?;
    // Whole or not at all: the app reads it while it changes.
    let partial = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&partial, text)?;
    // Whoever reads the old one at this moment, such as a virus scanner, may be in the way.
    let mut tries = 20;
    loop {
        match std::fs::rename(&partial, dir.join(FILE)) {
            Err(_) if tries > 0 => tries -= 1,
            done => return done,
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// How an update that was waited for ended, once it did: a final result that isn't the one from
/// `before`. Not by its time: that's in seconds, and one from just before can have the same.
pub fn ended_since(before: Option<&Last>, now: Option<Last>) -> Option<Outcome> {
    now.filter(|now| Some(now) != before && now.outcome.is_final()).map(|now| now.outcome)
}

/// Whether setup wrote in `log`, after its first `before` bytes, that it's over. That's the last
/// thing it does, and all that setups without this updater say.
pub fn setup_is_over(log: &[u8], before: usize) -> bool {
    let new = String::from_utf8_lossy(log.get(before..).unwrap_or(log)).into_owned();
    new.lines().any(|line| line.starts_with("setup finished") || line.starts_with("setup stopped"))
}

/// One line for a problem report: `no_space (0.1.8 to 0.1.9, 3 days ago)`.
pub fn for_report(last: &Last, now: u64) -> String {
    let outcome = serde_json::to_value(last.outcome).ok();
    let outcome = outcome.as_ref().and_then(|name| name.as_str()).unwrap_or("other");
    let or_unknown = |version: &str| if version.is_empty() { "?".to_owned() } else { version.to_owned() };
    let days = now.saturating_sub(last.at) / 86_400;
    format!("{outcome} ({} to {}, {days} days ago)", or_unknown(&last.from), or_unknown(&last.to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_is_read_back_with_the_time_it_was_written() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(last(dir.path()), None);
        note(dir.path(), "0.1.8", "0.1.9", Outcome::NoSpace).unwrap();
        let last = last(dir.path()).unwrap();
        assert_eq!((last.from.as_str(), last.to.as_str()), ("0.1.8", "0.1.9"));
        assert_eq!(last.outcome, Outcome::NoSpace);
        assert!(last.at > 1_700_000_000);
        assert_eq!(for_report(&last, last.at + 3 * 86_400), "no_space (0.1.8 to 0.1.9, 3 days ago)");
    }

    #[test]
    fn a_result_thats_being_written_is_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(last_so_far(dir.path()), None, "none yet, and no wait");
        std::fs::write(dir.path().join(FILE), "{").unwrap();
        let path = dir.path().to_owned();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(120));
            note(&path, "0.1.8", "0.1.9", Outcome::Worked).unwrap();
        });
        assert_eq!(last_so_far(dir.path()).map(|last| last.outcome), Some(Outcome::Worked));
        writer.join().unwrap();
    }

    #[test]
    fn a_result_from_the_same_second_isnt_the_one_waited_for() {
        let last = |to: &str, outcome| Last { from: "0.1.9".into(), to: to.into(), outcome, at: 7 };
        let before = last("0.1.9", Outcome::Worked);
        assert_eq!(ended_since(Some(&before), Some(before.clone())), None);
        assert_eq!(ended_since(Some(&before), Some(last("0.1.10", Outcome::Installing))), None);
        let ended = ended_since(Some(&before), Some(last("0.1.10", Outcome::Other)));
        assert_eq!(ended, Some(Outcome::Other));
        assert_eq!(ended_since(None, Some(before)), Some(Outcome::Worked), "the first there is");
        assert_eq!(ended_since(None, None), None);
    }

    #[test]
    fn only_what_setup_wrote_since_then_counts() {
        let before = "setup finished\r\n";
        for (more, over) in [
            ("", false),
            ("[5] unpacked 0.2.0; waiting for its trial\n", false),
            ("[5] installing 0.2.0\nsetup finished\r\n", true),
            ("setup stopped: some files were in use\r\n[9] 0.2.0 not installed: ...\n", true),
        ] {
            let log = format!("{before}{more}");
            assert_eq!(setup_is_over(log.as_bytes(), before.len()), over, "{more}");
        }
        assert!(setup_is_over(before.as_bytes(), 500), "it was started anew");
    }

    #[test]
    fn what_setup_writes_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        // `UpdateResult` in nectarlink.nsi. A first install has no version before it.
        std::fs::write(&path, r#"{"from":"","to":"0.1.9-nightly.3","outcome":"in_use"}"#).unwrap();
        let read = last(dir.path()).unwrap();
        assert_eq!((read.from.as_str(), read.to.as_str()), ("", "0.1.9-nightly.3"));
        assert_eq!(read.outcome, Outcome::InUse);
        // From a version after this one: still a result, and nothing but versions is shown.
        std::fs::write(&path, r#"{"from":"<b>","to":"0.2.0","outcome":"moon_phase","more":1}"#).unwrap();
        let read = last(dir.path()).unwrap();
        assert_eq!((read.from.as_str(), read.to.as_str(), read.outcome), ("", "0.2.0", Outcome::Other));
        assert!(for_report(&read, 0).starts_with("other (? to 0.2.0"));
        std::fs::write(&path, "{").unwrap();
        assert_eq!(last(dir.path()), None);
    }
}
