// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the app makes of how the last update went ([`nectarlink_update::result`]): the words for
//! Settings and the notice, and the code for the daily count.

use nectarlink_core::diag::health::{self, Code, Feature};
pub use nectarlink_update::result::{Last, Outcome, for_report};

use super::Stopped;
use crate::i18n::tr;

/// The last update on this PC, `None` when there was none (or before 0.1.9).
pub fn last() -> Option<Last> {
    nectarlink_update::result::last(std::env::current_exe().ok()?.parent()?)
}

/// [`last`], to compare later ones with.
#[cfg(windows)]
pub(super) fn last_so_far() -> Option<Last> {
    nectarlink_update::result::last_so_far(std::env::current_exe().ok()?.parent()?)
}

/// What the daily count and the report's health lines say.
fn code(outcome: Outcome) -> Code {
    match outcome {
        // Put off, it isn't counted.
        Outcome::Unpacking | Outcome::Unpacked | Outcome::Installing | Outcome::PutOff => Code::Interrupted,
        Outcome::Worked => Code::Ok,
        Outcome::Check => Code::Unreachable,
        Outcome::Refused => Code::Rejected,
        Outcome::NoFolder => Code::NoFolder,
        Outcome::Download => Code::Download,
        Outcome::NotStarted => Code::NotStarted,
        Outcome::NoSpace => Code::NoSpace,
        Outcome::InUse => Code::InUse,
        Outcome::Unpack => Code::Unpack,
        Outcome::Trial => Code::Trial,
        Outcome::NoAnswer => Code::NoAnswer,
        Outcome::WentBack => Code::WentBack,
        Outcome::TakenBack => Code::TakenBack,
        Outcome::Other => Code::Other,
    }
}

/// Why it didn't install, for the user; empty when it did.
pub(super) fn reason(outcome: Outcome) -> String {
    match outcome {
        Outcome::Worked => String::new(),
        Outcome::Download => tr!("Updater", "It couldn't be downloaded."),
        Outcome::NoSpace => tr!("Updater", "There wasn't enough free space on your drive."),
        Outcome::InUse => tr!("Updater", "Another program was using NectarLink's files."),
        Outcome::Trial => tr!("Updater", "It didn't run on this PC."),
        Outcome::WentBack => tr!("Updater", "It didn't start, so the older version is back."),
        Outcome::TakenBack => tr!("Updater", "You went back to the older version."),
        // Without a version to name, or put off, Settings doesn't show it.
        Outcome::Check
        | Outcome::Installing
        | Outcome::Unpacking
        | Outcome::Unpacked
        | Outcome::NoAnswer
        | Outcome::PutOff
        | Outcome::Refused
        | Outcome::NoFolder
        | Outcome::NotStarted
        | Outcome::Unpack
        | Outcome::Other => tr!("Updater", "Setup couldn't finish."),
    }
}

/// For the notice right after it failed, where there's more to say than "try again".
pub(super) fn stopped(outcome: Outcome) -> Option<Stopped> {
    match outcome {
        Outcome::NoSpace => Some(Stopped::NoSpace),
        Outcome::InUse => Some(Stopped::InUse),
        Outcome::Trial => Some(Stopped::Trial),
        _ => None,
    }
}

/// Counts it for the daily count: `worked`, or the reason it didn't.
pub(super) fn count(outcome: Outcome) {
    health::count(Feature::AppUpdate, code(outcome));
}

/// The last update for Settings: the version, when, why it didn't install (empty when it
/// did), and whether setup by hand may still do it, as JSON. Empty when there was none, there's
/// no version to name, or it was only put off.
pub fn last_update_json() -> String {
    last().filter(is_shown).map_or_else(String::new, |last| for_settings(&last))
}

fn is_shown(last: &Last) -> bool {
    !last.to.is_empty() && last.outcome != Outcome::PutOff
}

fn for_settings(last: &Last) -> String {
    let (version, at, why) = (&last.to, last.at, reason(last.outcome));
    serde_json::json!({ "version": version, "at": at, "why": why, "byHand": by_hand(last.outcome) })
        .to_string()
}

/// Whether trying again would end the same way, while setup, which has no trial, may work: a trial
/// can also fail for want of time or room.
fn by_hand(outcome: Outcome) -> bool {
    matches!(outcome, Outcome::Trial | Outcome::NoAnswer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_version_that_stayed_has_no_reason() {
        for outcome in
            [Outcome::Installing, Outcome::Check, Outcome::Download, Outcome::Trial, Outcome::Other]
        {
            assert!(!reason(outcome).is_empty() && code(outcome).is_failure(), "{outcome:?}");
        }
        assert!(reason(Outcome::Worked).is_empty());
        assert_eq!(code(Outcome::Worked), Code::Ok);
    }

    #[test]
    fn settings_says_nothing_of_an_update_that_was_put_off() {
        let last = |outcome| Last { from: "0.1.9".into(), to: "0.2.0".into(), outcome, at: 7 };
        assert!(is_shown(&last(Outcome::NoAnswer)) && !is_shown(&last(Outcome::PutOff)));
    }

    #[test]
    fn after_a_failed_trial_settings_offers_setup_by_hand() {
        let last = |outcome| Last { from: "0.1.9".into(), to: "0.2.0".into(), outcome, at: 7 };
        for (outcome, by_hand) in [(Outcome::Trial, true), (Outcome::Worked, false), (Outcome::InUse, false)]
        {
            let shown: serde_json::Value = serde_json::from_str(&for_settings(&last(outcome))).unwrap();
            assert_eq!(
                (&shown["version"], &shown["byHand"]),
                (&"0.2.0".into(), &by_hand.into()),
                "{outcome:?}"
            );
        }
    }
}
