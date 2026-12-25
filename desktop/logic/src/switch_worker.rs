// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! One background thread for the slow part of flipping a switch: a device's
//! toggle written to the database and what follows it, or a setting written
//! to the system (starting at sign-in, the update task's choice). The switch
//! moves at once and the GUI thread never waits on the disk.
//!
//! Jobs run one at a time in the order they were sent, so quick off-on-off
//! clicks end in the last state. A job reports a failure itself, back on the
//! GUI thread, so the switch can ease back and say why.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Mutex, MutexGuard, mpsc},
};

type Job = Box<dyn FnOnce() + Send + 'static>;

static QUEUE: Mutex<Option<mpsc::Sender<Job>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs `job` on the switches' thread, after the ones sent before it.
pub fn run(job: impl FnOnce() + Send + 'static) {
    let mut job: Job = Box::new(job);
    let mut queue = lock(&QUEUE);
    if let Some(sender) = queue.as_ref() {
        match sender.send(job) {
            Ok(()) => return,
            // The thread is gone: start another.
            Err(mpsc::SendError(back)) => job = back,
        }
    }
    let (sender, jobs) = mpsc::channel::<Job>();
    let started = nectarlink_core::threads::spawn("switches", move || {
        for job in jobs {
            run_one(job);
        }
    });
    if started.is_some() {
        match sender.send(job) {
            Ok(()) => {
                *queue = Some(sender);
                return;
            }
            Err(mpsc::SendError(back)) => job = back,
        }
    }
    *queue = None;
    drop(queue);
    // Better a moment on the GUI thread than a change that's lost.
    run_one(job);
}

/// A job that panics loses only itself.
fn run_one(job: Job) {
    if catch_unwind(AssertUnwindSafe(job)).is_err() {
        tracing::warn!("a switch's background work failed");
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, Mutex, mpsc},
        time::Duration,
    };

    #[test]
    fn jobs_run_in_the_order_sent_and_a_panic_loses_only_itself() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (done, finished) = mpsc::channel();
        for n in 0..20 {
            let seen = Arc::clone(&seen);
            super::run(move || {
                if n == 7 {
                    panic!("a job that fails");
                }
                seen.lock().unwrap().push(n);
            });
        }
        super::run(move || done.send(()).unwrap());
        finished.recv_timeout(Duration::from_secs(10)).expect("the jobs ran");
        let expected: Vec<i32> = (0..20).filter(|&n| n != 7).collect();
        assert_eq!(*seen.lock().unwrap(), expected);
    }

    #[test]
    fn sending_a_job_does_not_wait_for_it() {
        let (release, wait) = mpsc::channel::<()>();
        let (done, finished) = mpsc::channel();
        // Holds the thread until the test lets it go: `run` still returns.
        super::run(move || {
            let _ = wait.recv_timeout(Duration::from_secs(10));
        });
        super::run(move || done.send(()).unwrap());
        assert!(finished.try_recv().is_err(), "the second job waits its turn");
        release.send(()).unwrap();
        finished.recv_timeout(Duration::from_secs(10)).expect("then it runs");
    }
}
