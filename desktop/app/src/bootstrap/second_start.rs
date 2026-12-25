// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A start while another copy holds the data folder. A copy that runs takes
//! the request over; one that's on its way out can't, so the new start waits
//! for it to end and carries on in its place.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use crate::{
    launch::{self, Request},
    platform::single_instance::{self, Instance, PrimaryInstance},
};

/// The longest a copy may take to quit (`quit_watchdog::DEADLINE`), and a bit.
pub(crate) const QUITTING_TAKES: Duration = Duration::from_secs(12);
const LOOK_EVERY: Duration = Duration::from_millis(200);

/// Leaves `request` for the running copy and wakes it. Returns the data
/// folder's lock when that copy ended (within `wait`) without taking it:
/// `request` is then this start's own to handle.
pub(crate) fn pass_on(data_dir: &Path, request: &Request, wait: Duration) -> Option<PrimaryInstance> {
    let queued = match launch::queue(data_dir, request) {
        Ok(path) => Some(path),
        // Without the request, the running instance still shows itself.
        Err(e) => {
            tracing::warn!(error = %e, "can't pass the request on");
            None
        }
    };
    single_instance::wake(data_dir);
    // There's nothing to carry on with after asking a copy to quit.
    let queued = queued.filter(|_| *request != Request::Quit)?;
    let primary = take_over(data_dir, wait, || !queued.exists())?;
    let _ = std::fs::remove_file(&queued);
    Some(primary)
}

/// Waits (at most `wait`) for the copy holding `data_dir` to end, and takes its
/// place. Gives up as soon as `handled` says there's nothing left to do.
pub(crate) fn take_over(
    data_dir: &Path,
    wait: Duration,
    handled: impl Fn() -> bool,
) -> Option<PrimaryInstance> {
    match wait_for_place(|| acquire(data_dir), wait, handled) {
        Waited::Ours(primary) => Some(primary),
        Waited::Handled | Waited::Held | Waited::Failed(_) => None,
    }
}

/// How long a reopened copy may take to find out that it can run here at all:
/// well under what the copy before it waits for that (`core_stop`).
pub(crate) const ANSWER_WITHIN: Duration = Duration::from_secs(5);

/// Takes the place of the copy that opened this one because its core stopped.
/// `ready` tells that copy that it can end, so before it this one makes sure that
/// the system still gives it a lock and what the core runs on (`runtime`). If not,
/// this one is to end: the other stays open and says that NectarLink stopped.
///
/// After `ready` there's no way back. It waits, `wait` at most, for the other to
/// end, which is longer than that lets itself take, and a check that fails is
/// tried again: it says nothing about the other copy.
pub(crate) fn replace(
    data_dir: &Path,
    runtime: impl Fn() -> std::io::Result<()>,
    ready: impl FnOnce(),
    wait: Duration,
) -> Place {
    #[cfg(windows)]
    let held = || single_instance::is_held(data_dir);
    // The lock's own check is the only one there.
    #[cfg(not(windows))]
    let held = || None;
    let runtime = || runtime().map_err(|e| e.to_string());
    match can_run(|| acquire(data_dir), held, runtime, ANSWER_WITHIN) {
        CanRun::Alone(primary) => {
            ready();
            primary.map_or(Place::Unlocked, Place::Ours)
        }
        CanRun::Next => {
            ready();
            replace_with(|| acquire(data_dir), held, wait)
        }
        CanRun::No(error) => Place::Unable(error),
    }
}

/// Whether a reopened copy can run here.
enum CanRun {
    /// The copy that opened it has ended already. There's nobody to leave it to,
    /// so it goes on whatever it can get, with the lock or without.
    Alone(Option<PrimaryInstance>),
    /// Once the copy that opened it has ended.
    Next,
    /// Not now, and why.
    No(String),
}

fn can_run(
    mut acquire: impl FnMut() -> Result<Instance, String>,
    held: impl Fn() -> Option<bool>,
    runtime: impl Fn() -> Result<(), String>,
    within: Duration,
) -> CanRun {
    let until = Instant::now() + within;
    loop {
        let error = match acquire() {
            Ok(Instance::Primary(primary)) => return CanRun::Alone(Some(primary)),
            Ok(Instance::Secondary) => match runtime() {
                Ok(()) => return CanRun::Next,
                Err(e) => e,
            },
            Err(e) => e,
        };
        if Instant::now() >= until {
            return if held() == Some(false) { CanRun::Alone(None) } else { CanRun::No(error) };
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// What came of waiting in [`replace`].
#[derive(Debug)]
pub(crate) enum Place {
    /// The other copy has ended, and the lock is this one's.
    Ours(PrimaryInstance),
    /// The other copy has ended, and the system still gives no lock.
    Unlocked,
    /// The other copy still runs.
    Taken,
    /// This one can't run here, and why. The other copy still does, and hasn't
    /// been told to end.
    Unable(String),
}

fn replace_with(
    acquire: impl FnMut() -> Result<Instance, String>,
    held: impl Fn() -> Option<bool>,
    wait: Duration,
) -> Place {
    match wait_for_place(acquire, wait, || false) {
        Waited::Ours(primary) => Place::Ours(primary),
        Waited::Handled | Waited::Held => Place::Taken,
        Waited::Failed(error) => {
            tracing::warn!(error, "the single-instance check kept failing");
            // Where it can't be told, the time is up for the other copy too: it
            // ends itself well before.
            if held() == Some(true) { Place::Taken } else { Place::Unlocked }
        }
    }
}

fn acquire(data_dir: &Path) -> Result<Instance, String> {
    single_instance::acquire(data_dir).map_err(|e| e.to_string())
}

/// How [`wait_for_place`] ended.
enum Waited {
    Ours(PrimaryInstance),
    /// There's nothing left to do.
    Handled,
    /// Another copy held the lock to the end.
    Held,
    /// The last check failed, so whether one does isn't known.
    Failed(String),
}

fn wait_for_place(
    mut acquire: impl FnMut() -> Result<Instance, String>,
    wait: Duration,
    handled: impl Fn() -> bool,
) -> Waited {
    let until = Instant::now() + wait;
    loop {
        if handled() {
            return Waited::Handled;
        }
        let last = match acquire() {
            Ok(Instance::Primary(primary)) => return Waited::Ours(primary),
            Ok(Instance::Secondary) => Waited::Held,
            Err(e) => Waited::Failed(e),
        };
        if Instant::now() >= until {
            return last;
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(data_dir: &Path) -> PrimaryInstance {
        match single_instance::acquire(data_dir) {
            Ok(Instance::Primary(primary)) => primary,
            _ => panic!("nothing else runs here"),
        }
    }

    #[test]
    fn a_request_nobody_takes_is_kept_when_the_running_copy_ends() {
        let dir = tempfile::tempdir().unwrap();
        let quitting = running(dir.path());
        std::thread::scope(|scope| {
            let started =
                scope.spawn(|| pass_on(dir.path(), &Request::Show, Duration::from_secs(10)).is_some());
            std::thread::sleep(Duration::from_millis(300));
            drop(quitting);
            assert!(started.join().unwrap(), "the new start goes on");
        });
        assert!(launch::drain(dir.path()).is_empty(), "its own request isn't handled twice");
    }

    #[test]
    fn a_running_copy_that_takes_the_request_ends_the_wait() {
        let dir = tempfile::tempdir().unwrap();
        let _running = running(dir.path());
        std::thread::scope(|scope| {
            let started =
                scope.spawn(|| pass_on(dir.path(), &Request::Show, Duration::from_secs(10)).is_some());
            let until = Instant::now() + Duration::from_secs(5);
            while launch::drain(dir.path()).is_empty() {
                assert!(Instant::now() < until, "the request never came");
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(!started.join().unwrap());
        });
    }

    /// Checks that fail `failures` times first, as when Windows has nothing to give.
    fn failing(data_dir: &Path, failures: usize) -> impl FnMut() -> Result<Instance, String> {
        let mut left = failures;
        move || {
            if left > 0 {
                left -= 1;
                return Err("no system resources".into());
            }
            acquire(data_dir)
        }
    }

    #[test]
    fn a_failed_check_is_tried_again_until_the_lock_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let old = running(dir.path());
        std::thread::scope(|scope| {
            let new = scope.spawn(|| {
                replace_with(failing(dir.path(), 2), || panic!("not needed"), Duration::from_secs(10))
            });
            std::thread::sleep(Duration::from_millis(900));
            assert!(!new.is_finished(), "it doesn't run beside the old copy");
            drop(old);
            assert!(matches!(new.join().unwrap(), Place::Ours(_)));
        });
    }

    #[test]
    fn with_no_lock_to_be_had_it_goes_by_whether_the_old_copy_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let short = Duration::from_millis(300);
        let never = || failing(dir.path(), usize::MAX);
        let started = Instant::now();
        assert!(matches!(replace_with(never(), || Some(false), short), Place::Unlocked));
        assert!(started.elapsed() >= short, "only once its time is up");
        assert!(matches!(replace_with(never(), || Some(true), short), Place::Taken));
        // By then the old copy has ended itself.
        assert!(matches!(replace_with(never(), || None, short), Place::Unlocked));
        // A copy that's still there keeps its place, whatever came before.
        let _old = running(dir.path());
        assert!(matches!(replace_with(failing(dir.path(), 1), || Some(false), short), Place::Taken));
        assert!(matches!(replace(dir.path(), || Ok(()), || (), short), Place::Taken));
    }

    #[test]
    fn it_only_says_its_ready_once_it_can_run_here() {
        let dir = tempfile::tempdir().unwrap();
        let old = running(dir.path());
        let short = Duration::from_millis(300);
        let fine = || Ok(());
        let nothing_left = || Err("no system resources".to_owned());
        // No answer about the lock, or nothing for the core to run on.
        let never = || failing(dir.path(), usize::MAX);
        assert!(matches!(can_run(never(), || Some(true), fine, short), CanRun::No(_)));
        assert!(matches!(can_run(never(), || None, fine, short), CanRun::No(_)), "it was there a moment ago");
        let asked = || acquire(dir.path());
        assert!(matches!(can_run(asked, || Some(true), nothing_left, short), CanRun::No(_)));
        // A failure that passes is none.
        assert!(matches!(can_run(failing(dir.path(), 1), || Some(true), fine, short), CanRun::Next));
        // With the old copy gone there's nobody to leave it to.
        assert!(matches!(can_run(never(), || Some(false), fine, short), CanRun::Alone(None)));
        drop(old);
        assert!(matches!(can_run(asked, || Some(false), nothing_left, short), CanRun::Alone(Some(_))));
    }

    #[test]
    fn the_old_copy_isnt_told_to_end_for_one_that_cant_run() {
        let dir = tempfile::tempdir().unwrap();
        let _old = running(dir.path());
        let place = replace(
            dir.path(),
            || Err(std::io::Error::other("no system resources")),
            || panic!("it isn't ready"),
            Duration::from_secs(10),
        );
        assert!(matches!(place, Place::Unable(_)));
    }

    #[test]
    fn a_copy_that_can_run_says_so_before_it_waits() {
        let dir = tempfile::tempdir().unwrap();
        let old = std::sync::Mutex::new(Some(running(dir.path())));
        // The old copy ends when it hears it.
        let ready = || drop(old.lock().unwrap().take());
        assert!(matches!(replace(dir.path(), || Ok(()), ready, Duration::from_secs(10)), Place::Ours(_)));
    }

    #[test]
    fn asking_a_copy_to_quit_never_takes_its_place() {
        let dir = tempfile::tempdir().unwrap();
        let _running = running(dir.path());
        let asked = Instant::now();
        assert!(pass_on(dir.path(), &Request::Quit, Duration::from_secs(10)).is_none());
        assert!(asked.elapsed() < Duration::from_secs(5));
        assert_eq!(launch::drain(dir.path()), [Request::Quit]);
    }
}
