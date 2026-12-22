// SPDX-License-Identifier: GPL-3.0-or-later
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
    let until = Instant::now() + wait;
    loop {
        if handled() {
            return None;
        }
        match single_instance::acquire(data_dir) {
            Ok(Instance::Primary(primary)) => return Some(primary),
            Ok(Instance::Secondary) => {}
            Err(_) => return None,
        }
        if Instant::now() >= until {
            return None;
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
