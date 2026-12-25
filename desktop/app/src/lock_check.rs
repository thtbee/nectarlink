// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Locking this PC and making sure it did. On every system the command that
//! locks only asks for it: it can succeed and leave the PC open, and whoever
//! asked from a phone, a rule or the Deck is told that.

use std::time::Duration;

/// How long a started lock may take to show before it counts as not done.
const LOCK_CHECK_FOR: Duration = Duration::from_secs(2);
/// How often the session is looked at meanwhile.
const LOCK_CHECK_EVERY: Duration = Duration::from_millis(100);

/// One way to start a lock: its name for the log, and the attempt.
pub type LockWay<'a> = (&'static str, &'a mut dyn FnMut() -> Result<(), String>);

/// Starts the lock each way in turn until the session shows it locked.
/// `locked` reads the session: `Some(true)` locked, `Some(false)` not,
/// `None` when the system doesn't say. An already locked PC is left as it is.
/// `stayed_open` is the answer when a lock started and nothing came of it.
/// Takes up to [`LOCK_CHECK_FOR`] for each way: not for the UI thread.
pub fn lock_and_check(
    ways: &mut [LockWay],
    stayed_open: &str,
    mut locked: impl FnMut() -> Option<bool>,
    mut pause: impl FnMut(Duration),
) -> Result<(), String> {
    if locked() == Some(true) {
        return Ok(());
    }
    let mut failure = stayed_open.to_owned();
    for (way, start) in ways.iter_mut() {
        if let Err(error) = (**start)() {
            failure = error;
            continue;
        }
        match wait_for_lock(&mut locked, &mut pause) {
            Some(true) => {
                tracing::info!(kind = *way, "locked");
                return Ok(());
            }
            // Started, and the system can't show more: take it as done.
            None => {
                tracing::info!(kind = *way, "lock started; the system doesn't say whether it's locked");
                return Ok(());
            }
            Some(false) => {
                tracing::warn!(kind = *way, "lock started but the PC stayed unlocked");
                failure = stayed_open.to_owned();
            }
        }
    }
    Err(failure)
}

/// Watches the session for [`LOCK_CHECK_FOR`]: `Some(true)` once it's
/// locked, `Some(false)` if the system said it's still unlocked, `None` if
/// it never said.
fn wait_for_lock(
    locked: &mut impl FnMut() -> Option<bool>,
    pause: &mut impl FnMut(Duration),
) -> Option<bool> {
    let mut seen = None;
    let looks = LOCK_CHECK_FOR.as_millis() / LOCK_CHECK_EVERY.as_millis();
    for _ in 0..looks {
        pause(LOCK_CHECK_EVERY);
        match locked() {
            Some(true) => return Some(true),
            Some(false) => seen = Some(false),
            None => {}
        }
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;

    type Way = Box<dyn FnMut() -> Result<(), String>>;

    /// How many times [`wait_for_lock`] looks at the session.
    fn looks() -> usize {
        (LOCK_CHECK_FOR.as_millis() / LOCK_CHECK_EVERY.as_millis()) as usize
    }

    /// Runs [`lock_and_check`] with ways that succeed or fail as given, and a
    /// session that reads `states` in turn (then the last one forever).
    /// Returns the result, which ways ran, and how many pauses it took.
    fn run_lock(
        outcomes: &[Result<(), &str>],
        states: &[Option<bool>],
    ) -> (Result<(), String>, Vec<usize>, usize) {
        let ran = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut starts: Vec<Way> = outcomes
            .iter()
            .enumerate()
            .map(|(i, outcome)| {
                let outcome = outcome.map_err(str::to_owned);
                let ran = ran.clone();
                Box::new(move || {
                    ran.borrow_mut().push(i);
                    outcome.clone()
                }) as Way
            })
            .collect();
        let mut ways: Vec<LockWay> = starts
            .iter_mut()
            .map(|start| ("test", &mut **start as &mut dyn FnMut() -> Result<(), String>))
            .collect();
        let mut read = 0;
        let mut pauses = 0;
        let result = lock_and_check(
            &mut ways,
            "it stayed open",
            || {
                let state = states[read.min(states.len() - 1)];
                read += 1;
                state
            },
            |_| pauses += 1,
        );
        let ran = ran.borrow().clone();
        (result, ran, pauses)
    }

    #[test]
    fn a_lock_that_shows_is_done_without_the_fallback() {
        let (result, ran, pauses) = run_lock(&[Ok(()), Ok(())], &[Some(false), Some(false), Some(true)]);
        assert_eq!(result, Ok(()));
        assert_eq!(ran, [0]);
        assert_eq!(pauses, 2, "it stops looking once locked");
    }

    #[test]
    fn a_lock_that_never_shows_tries_its_own_process_then_fails() {
        // #1160: LockWorkStation said yes, and the PC stayed unlocked.
        let (result, ran, pauses) = run_lock(&[Ok(()), Ok(())], &[Some(false)]);
        assert_eq!(result, Err("it stayed open".to_owned()));
        assert_eq!(ran, [0, 1]);
        assert_eq!(pauses, looks() * 2, "each way gets the full time");
    }

    #[test]
    fn the_fallback_can_succeed_where_the_app_cannot() {
        // Unlocked at the start and through the first way's whole wait.
        let mut states = vec![Some(false); looks() + 1];
        states.push(Some(true));
        let (result, ran, _) = run_lock(&[Ok(()), Ok(())], &states);
        assert_eq!(result, Ok(()));
        assert_eq!(ran, [0, 1]);
    }

    #[test]
    fn a_refused_lock_reports_the_last_error() {
        let (result, ran, pauses) =
            run_lock(&[Err("Access is denied."), Err("rundll32 exited with 1")], &[Some(false)]);
        assert_eq!(result, Err("rundll32 exited with 1".to_owned()));
        assert_eq!(ran, [0, 1]);
        assert_eq!(pauses, 0, "nothing started, nothing to watch");
        let (result, ran, _) = run_lock(&[Err("Access is denied."), Ok(())], &[Some(false), Some(true)]);
        assert_eq!(result, Ok(()), "the fallback locked");
        assert_eq!(ran, [0, 1]);
    }

    #[test]
    fn an_already_locked_pc_or_an_unknown_state_counts_as_locked() {
        let (result, ran, _) = run_lock(&[Ok(()), Ok(())], &[Some(true)]);
        assert_eq!(result, Ok(()));
        assert!(ran.is_empty(), "nothing to do");
        // The system doesn't say: the lock started, and that's all there is to know.
        let (result, ran, _) = run_lock(&[Ok(()), Ok(())], &[None]);
        assert_eq!(result, Ok(()));
        assert_eq!(ran, [0]);
    }
}
