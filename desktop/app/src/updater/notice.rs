// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! When the notification about a new version pops up, instead of only waiting
//! in the notification center: at once when updates don't install by
//! themselves, and after a day when they do and this one still hasn't. Once
//! for each version, also over restarts, so what was told is kept on disk.

use serde::{Deserialize, Serialize};

use super::*;

const NOTICES_FILE: &str = "update-notices.json";
/// How long an update that installs by itself may wait before it's told, in seconds.
const TOLD_AFTER: u64 = 24 * 3600;
/// The versions kept: a switch of channels goes back to one from before.
const KEPT: usize = 8;

/// A version this PC heard of.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Notice {
    version: String,
    /// When it did, in Unix seconds.
    known_at: u64,
    /// Its notification popped up.
    shown: bool,
}

/// Whether the notification about a version known since `known_at` pops up at
/// `now`. `by_itself`: updates install by themselves. A clock set back counts
/// as time gone by, as it does for an install that failed ([`attempt`]).
fn pops_up(known_at: u64, shown: bool, by_itself: bool, now: u64) -> bool {
    !shown && (!by_itself || now.abs_diff(known_at) >= TOLD_AFTER)
}

/// What's kept once `version` was looked at, and whether it pops up now.
/// While an update is `installing` nothing does.
fn look(
    mut notices: Vec<Notice>,
    version: &str,
    by_itself: bool,
    installing: bool,
    now: u64,
) -> (Vec<Notice>, bool) {
    let at = notices.iter().position(|notice| notice.version == version).unwrap_or_else(|| {
        notices.push(Notice { version: version.to_owned(), known_at: now, shown: false });
        notices.len() - 1
    });
    let notice = &mut notices[at];
    let pops = !installing && pops_up(notice.known_at, notice.shown, by_itself, now);
    notice.shown |= pops;
    let old = notices.len().saturating_sub(KEPT);
    notices.drain(..old);
    (notices, pops)
}

fn read(data_dir: &Path) -> Vec<Notice> {
    std::fs::read_to_string(data_dir.join(NOTICES_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write(data_dir: &Path, notices: &[Notice]) -> std::io::Result<()> {
    let text = serde_json::to_string(notices).map_err(std::io::Error::other)?;
    std::fs::write(data_dir.join(NOTICES_FILE), text)
}

/// [`look`] with what's on disk. One that can't be written down doesn't pop
/// up, or it would again and again.
fn look_on_disk(data_dir: &Path, version: &str, by_itself: bool, installing: bool, now: u64) -> bool {
    let before = read(data_dir);
    let (after, pops) = look(before.clone(), version, by_itself, installing, now);
    if after == before {
        return pops;
    }
    match write(data_dir, &after) {
        Ok(()) => pops,
        Err(e) => {
            tracing::debug!(error = %e, "couldn't note the update's notification");
            false
        }
    }
}

/// Whether the notification about `version` pops up now. A yes counts as shown.
pub(super) fn pops_up_now(version: &str) -> bool {
    // A check from Settings and the schedule can both ask.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    look_on_disk(
        &core_host::host().data_dir,
        version,
        // Not where nothing would do it: on Linux, without the update task, or when another
        // account turned it off.
        AUTO_INSTALL.load(Ordering::Relaxed)
            && can_install_unattended()
            && task_may_install()
            && task_installs(),
        crate::bridge::updater::installing_now(),
        attempt::now(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_000_000;

    #[test]
    fn it_pops_up_at_once_or_after_a_day_and_never_again() {
        // Updates don't install by themselves: at once.
        assert!(pops_up(NOW, false, false, NOW));
        // They do: once it waited for a whole day.
        assert!(!pops_up(NOW, false, true, NOW));
        assert!(!pops_up(NOW, false, true, NOW + TOLD_AFTER - 1));
        assert!(pops_up(NOW, false, true, NOW + TOLD_AFTER));
        // The clock was ahead when it was found.
        assert!(!pops_up(NOW, false, true, NOW - 60));
        assert!(pops_up(NOW, false, true, NOW - TOLD_AFTER));
        for by_itself in [false, true] {
            assert!(!pops_up(NOW, true, by_itself, NOW + 30 * TOLD_AFTER), "{by_itself}");
        }
    }

    #[test]
    fn each_version_pops_up_once_whichever_rule_comes_first() {
        // At once, then the switch is turned on and a day goes by.
        let (notices, pops) = look(Vec::new(), "0.1.9", false, false, NOW);
        assert!(pops);
        let (notices, pops) = look(notices, "0.1.9", true, false, NOW + TOLD_AFTER);
        assert!(!pops);
        // A newer one has its own day, from when it was found.
        let (notices, pops) = look(notices, "0.2.0", true, false, NOW + TOLD_AFTER);
        assert!(!pops);
        let (notices, pops) = look(notices, "0.2.0", true, false, NOW + 2 * TOLD_AFTER);
        assert!(pops);
        // The switch is turned off, and another channel offers the first again.
        let (notices, pops) = look(notices, "0.2.0", false, false, NOW + 2 * TOLD_AFTER);
        assert!(!pops);
        let (_, pops) = look(notices, "0.1.9", false, false, NOW + 2 * TOLD_AFTER);
        assert!(!pops);
    }

    #[test]
    fn nothing_pops_up_while_an_update_installs() {
        let (notices, pops) = look(Vec::new(), "0.1.9", false, true, NOW);
        assert!(!pops);
        // It failed: it still hasn't been told.
        assert!(look(notices, "0.1.9", false, false, NOW + 60).1);
    }

    #[test]
    fn a_restart_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!look_on_disk(dir.path(), "0.1.9", true, false, NOW));
        assert!(!look_on_disk(dir.path(), "0.1.9", true, false, NOW + TOLD_AFTER / 2));
        assert!(look_on_disk(dir.path(), "0.1.9", true, false, NOW + TOLD_AFTER));
        assert!(!look_on_disk(dir.path(), "0.1.9", true, false, NOW + 2 * TOLD_AFTER));
        assert!(!look_on_disk(dir.path(), "0.1.9", false, false, NOW + 2 * TOLD_AFTER));
    }

    #[test]
    fn one_that_cant_be_noted_stays_quiet() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!look_on_disk(&dir.path().join("gone"), "0.1.9", false, false, NOW));
    }

    #[test]
    fn only_the_last_versions_are_kept() {
        let mut notices = Vec::new();
        for n in 0..KEPT + 3 {
            notices = look(notices, &format!("0.1.{n}"), false, false, NOW).0;
        }
        assert_eq!(notices.len(), KEPT);
        assert_eq!(notices.last().map(|notice| notice.version.as_str()), Some("0.1.10"));
    }
}
