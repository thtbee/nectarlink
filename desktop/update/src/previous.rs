// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The version before the one that's installed, kept to go back to, and the rules for that.
//!
//! Any signed-in user can ask the update task to go back, so asking must not be a way to bring an
//! old hole back: the task only goes back to the version in `previous`, for [`KEPT_FOR`], and
//! never below the oldest version the signed feed still allows. All of that is in
//! `HKLM\Software\Nectarlink`, which only administrators can change.

use crate::version::is_newer;

/// How long the version before is kept: 14 days.
pub const KEPT_FOR: u64 = 14 * 86_400;

/// Whether to keep `version` when it's replaced: only one this updater `put` there itself. One
/// that came without it, older or newer, can't put its copy of the data back, nor say whether it
/// can use what's there. Nor one below `oldest_ok`, which it wouldn't go back to.
pub fn worth_keeping(version: &str, put: Option<&str>, oldest_ok: Option<&str>) -> bool {
    put == Some(version) && !oldest_ok.is_some_and(|oldest| is_newer(oldest, version))
}

/// The version before, and what's known about the one that replaced it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Previous {
    pub version: String,
    /// Until when it's kept, in Unix seconds.
    pub until: u64,
    /// The version that's installed ran properly at least once.
    pub ran_well: bool,
}

/// Who wants to go back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The new version never ran properly.
    ItFailed,
    /// The user, with **Go back**.
    Asked,
}

/// Whether to go back to `version` now, or why not. `oldest_ok` is the oldest version that may
/// run, from the signed feed.
pub fn may_go_back(
    version: &str,
    why: Why,
    previous: Option<&Previous>,
    now: u64,
    oldest_ok: Option<&str>,
) -> Result<(), &'static str> {
    let Some(previous) = previous else { return Err("no version before is kept") };
    if previous.version != version {
        return Err("that isn't the version that's kept");
    }
    // A clock set back can't make it last longer than from now.
    if now >= previous.until || previous.until - now > KEPT_FOR {
        return Err("it was kept long enough");
    }
    if oldest_ok.is_some_and(|oldest| is_newer(oldest, version)) {
        return Err("it has a hole that was fixed since");
    }
    if why == Why::ItFailed && previous.ran_well {
        return Err("the installed version runs");
    }
    Ok(())
}

/// The oldest version allowed that comes with `version`: never above that itself, or a slip in the
/// file it's from would refuse the way back for good, as it only ever goes up.
pub fn believable(oldest_ok: Option<String>, version: &str) -> Option<String> {
    oldest_ok
        .filter(|oldest| crate::version::compare(oldest, version).is_some() && !is_newer(oldest, version))
}

/// The newer of two versions, for the oldest one allowed, which only ever goes up.
pub fn newest(a: Option<String>, b: Option<String>) -> Option<String> {
    match (a, b) {
        (Some(a), Some(b)) => Some(if is_newer(&b, &a) { b } else { a }),
        (a, b) => a.or(b),
    }
}

#[cfg(windows)]
mod kept {
    use super::*;
    use crate::win::registry::{self, KEY};

    const VERSION: &str = "Previous";
    const UNTIL: &str = "PreviousUntil";
    const RAN_WELL: &str = "RanWell";
    const BAD: &str = "BadVersion";
    const OLDEST_OK: &str = "OldestOk";
    const PUT: &str = "PutInPlace";

    pub fn unix_now() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
    }

    /// The version that's kept, if one is.
    pub fn read() -> Option<Previous> {
        Some(Previous {
            version: registry::text(KEY, VERSION)?,
            until: registry::text(KEY, UNTIL)?.parse().ok()?,
            ran_well: registry::number(KEY, RAN_WELL) == Some(1),
        })
    }

    /// `version` was just replaced and is kept.
    pub fn keep(version: &str) -> Result<(), String> {
        registry::remove(KEY, RAN_WELL);
        registry::set_text(KEY, UNTIL, &(unix_now() + KEPT_FOR).to_string())?;
        registry::set_text(KEY, VERSION, version)
    }

    pub fn forget() {
        for name in [VERSION, UNTIL, RAN_WELL] {
            registry::remove(KEY, name);
        }
    }

    pub fn note_ran_well() -> Result<(), String> {
        registry::set_number(KEY, RAN_WELL, 1)
    }

    /// The version this updater put in place last. Setups without it don't know of this, so it isn't
    /// the installed one after them.
    pub fn put_in_place() -> Option<String> {
        registry::text(KEY, PUT)
    }

    pub fn set_put_in_place(version: &str) -> Result<(), String> {
        registry::set_text(KEY, PUT, version)
    }

    pub fn forget_put_in_place() {
        registry::remove(KEY, PUT);
    }

    /// The version this PC went back from: it isn't offered or installed again, only a newer one.
    pub fn bad_version() -> Option<String> {
        registry::text(KEY, BAD)
    }

    pub fn set_bad_version(version: &str) -> Result<(), String> {
        registry::set_text(KEY, BAD, version)
    }

    /// Installed by hand, `version` gets another chance.
    pub fn forgive(version: &str) {
        if bad_version().as_deref() == Some(version) {
            registry::remove(KEY, BAD);
        }
    }

    /// The oldest version that may run, as far as is known by now.
    pub fn oldest_known() -> Option<String> {
        registry::text(KEY, OLDEST_OK)
    }

    /// The oldest version that may run, as far as the feeds and setup said, with what one just said.
    pub fn oldest_ok(heard: Option<String>) -> Option<String> {
        let known = oldest_known();
        let oldest = newest(known.clone(), heard);
        if oldest != known
            && let Some(oldest) = &oldest
        {
            let _ = registry::set_text(KEY, OLDEST_OK, oldest);
        }
        oldest
    }
}
#[cfg(windows)]
pub use kept::*;

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn kept(ran_well: bool) -> Previous {
        Previous { version: "0.1.9".into(), until: NOW + 86_400, ran_well }
    }

    #[test]
    fn only_a_version_that_came_with_the_updater_is_kept() {
        let keep = |version, put| worth_keeping(version, put, Some("0.1.9-nightly.1"));
        assert!(keep("0.1.9-nightly.1", Some("0.1.9-nightly.1")));
        // From before it, or a later one it was taken out of.
        assert!(!keep("0.1.8", None));
        assert!(!keep("0.1.10", Some("0.1.9")));
        // It had an updater, and is older than any that may run.
        assert!(!keep("0.1.8-nightly.10", Some("0.1.8-nightly.10")));
        assert!(worth_keeping("0.1.9", Some("0.1.9"), None));
    }

    #[test]
    fn going_back_is_for_the_kept_version_and_only_for_a_while() {
        let ask = |version, now, kept: Option<&Previous>| may_go_back(version, Why::Asked, kept, now, None);
        assert_eq!(ask("0.1.9", NOW, Some(&kept(true))), Ok(()));
        assert!(ask("0.1.9", NOW, None).is_err());
        for other in ["0.1.7", "0.1.10", "", "0.1.9 "] {
            assert!(ask(other, NOW, Some(&kept(true))).is_err(), "{other}");
        }
        assert!(ask("0.1.9", NOW + 86_400, Some(&kept(true))).is_err(), "after its time");
        // The clock was ahead when it was kept, or is set back now.
        assert!(ask("0.1.9", NOW - KEPT_FOR, Some(&kept(true))).is_err());
    }

    #[test]
    fn never_below_a_version_with_a_fixed_hole() {
        let ask = |oldest| may_go_back("0.1.9", Why::Asked, Some(&kept(true)), NOW, oldest);
        assert_eq!(ask(Some("0.1.9")), Ok(()));
        assert_eq!(ask(Some("0.1.8")), Ok(()));
        assert!(ask(Some("0.1.10")).is_err());
        assert_eq!(newest(Some("0.1.9".into()), Some("0.1.10".into())).as_deref(), Some("0.1.10"));
        assert_eq!(newest(Some("0.1.9".into()), Some("0.1.8".into())).as_deref(), Some("0.1.9"));
        assert_eq!(newest(None, Some("0.1.8".into())).as_deref(), Some("0.1.8"));
        assert_eq!(newest(Some("0.1.9".into()), None).as_deref(), Some("0.1.9"));
    }

    #[test]
    fn nightlies_of_one_version_go_back_to_each_other() {
        let previous = Previous { version: "0.1.9-nightly.1".into(), ..kept(true) };
        let ask = |oldest| may_go_back("0.1.9-nightly.1", Why::Asked, Some(&previous), NOW, Some(oldest));
        // What goes into every feed and setup from the first version that can go back.
        let first = include_str!("../../../.github/scripts/oldest-ok.txt").trim();
        assert!(is_newer(first, "0.1.8"), "the last one without the updater");
        assert_eq!(ask("0.1.9-nightly.1"), Ok(()));
        assert!(ask("0.1.9-nightly.2").is_err());
        assert!(ask("0.1.9").is_err(), "a release is newer than its nightlies");
    }

    #[test]
    fn a_version_never_says_that_it_is_too_old_itself() {
        let from = |version| believable(Some("0.1.9".into()), version);
        assert_eq!(from("0.1.9").as_deref(), Some("0.1.9"));
        assert_eq!(from("0.1.10-nightly.1").as_deref(), Some("0.1.9"));
        assert_eq!(from("0.1.9-nightly.3"), None);
        assert_eq!(believable(Some("0.19".into()), "0.1.9"), None);
        assert_eq!(believable(None, "0.1.9"), None);
    }

    #[test]
    fn by_itself_only_from_a_version_that_never_ran() {
        let ask = |ran_well| may_go_back("0.1.9", Why::ItFailed, Some(&kept(ran_well)), NOW, None);
        assert_eq!(ask(false), Ok(()));
        assert!(ask(true).is_err());
    }
}
