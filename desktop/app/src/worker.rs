// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Work that takes too long where it's asked for: the thread that hands out
//! the core's events, or the interface's. A [`Worker`] runs its jobs one after
//! another on a thread of its own; a [`Coalesced`] job runs once for many asks.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Sender},
    },
    time::{Duration, Instant},
};

type Job = Box<dyn FnOnce() + Send>;

/// One thread, started by its first job, that runs jobs in the order given.
pub struct Worker {
    name: &'static str,
    jobs: OnceLock<Option<Sender<Job>>>,
}

impl Worker {
    pub const fn new(name: &'static str) -> Self {
        Self { name, jobs: OnceLock::new() }
    }

    /// Runs `job` after the ones before it. Without a thread (the system can't
    /// start one) it runs here, rather than not at all.
    pub fn run(&self, job: impl FnOnce() + Send + 'static) {
        let jobs = self.jobs.get_or_init(|| {
            let (sender, receiver) = mpsc::channel::<Job>();
            let name = self.name;
            nectarlink_core::threads::spawn(name, move || {
                for job in receiver {
                    guard(name, job);
                }
            })
            .map(|_| sender)
        });
        let job: Job = Box::new(job);
        match jobs {
            Some(jobs) => {
                if let Err(unsent) = jobs.send(job) {
                    guard(self.name, unsent.0);
                }
            }
            None => {
                guard(self.name, job);
            }
        }
    }
}

/// Runs `job`; a panic in it is logged (the crash hook has its place) and goes
/// no further. Returns whether it ran to its end.
pub fn guard(name: &'static str, job: impl FnOnce()) -> bool {
    // What a job shares is behind locks that already take a poisoned guard.
    let ended = catch_unwind(AssertUnwindSafe(job)).is_ok();
    if !ended {
        // `name` is one of the app's fixed names, never a value of the user's.
        tracing::error!(job = name, "a job failed; going on without it");
    }
    ended
}

/// How long a folder of the phone's that keeps changing is left alone once it was read, which
/// took `took`: reading it again and again mustn't take more of the phone than what's changing it.
pub fn rest_after(took: Duration) -> Duration {
    const LONGEST: Duration = Duration::from_secs(10);
    took.saturating_mul(4).min(LONGEST)
}

/// What a page shows, worked out on a thread of its own from what's on disk or
/// in the database. Answers come in the order they were asked for, and an ask
/// that a newer one has overtaken isn't worked out at all.
pub struct Latest {
    worker: Worker,
    asked: AtomicU64,
}

impl Latest {
    pub const fn new(name: &'static str) -> Self {
        Self { worker: Worker::new(name), asked: AtomicU64::new(0) }
    }

    /// Works out `compute` and hands it to `show` (on the worker's thread).
    pub fn ask<R: 'static>(
        &'static self,
        compute: impl FnOnce() -> R + Send + 'static,
        show: impl FnOnce(R) + Send + 'static,
    ) {
        let ask = self.asked.fetch_add(1, Ordering::AcqRel) + 1;
        self.worker.run(move || {
            if self.asked.load(Ordering::Acquire) == ask {
                show(compute());
            }
        });
    }
}

/// A job asked for more often than it needs to run: asks made while one is
/// waiting are answered by that one, and runs start at least `gap` apart.
pub struct Coalesced {
    worker: Worker,
    gap: Duration,
    asked: AtomicBool,
    last: Mutex<Option<Instant>>,
}

impl Coalesced {
    pub const fn new(name: &'static str, gap: Duration) -> Self {
        Self { worker: Worker::new(name), gap, asked: AtomicBool::new(false), last: Mutex::new(None) }
    }

    /// Has `job` run soon; it sees everything that changed before this call.
    pub fn ask(&'static self, job: fn()) {
        if self.asked.swap(true, Ordering::AcqRel) {
            return;
        }
        self.worker.run(move || {
            let last = *self.last.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(wait) = last.and_then(|last| (last + self.gap).checked_duration_since(Instant::now()))
            {
                std::thread::sleep(wait);
            }
            // Before the job reads anything: a change during it asks again.
            self.asked.store(false, Ordering::Release);
            *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
            job();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn jobs_run_in_order_and_a_failed_one_doesnt_stop_the_rest() {
        static WORKER: Worker = Worker::new("test-worker");
        let (tx, rx) = mpsc::channel();
        for n in 0..5 {
            let tx = tx.clone();
            WORKER.run(move || {
                assert_ne!(n, 2, "this one fails");
                tx.send(n).unwrap();
            });
        }
        let ran: Vec<i32> = (0..4).map(|_| rx.recv_timeout(Duration::from_secs(10)).unwrap()).collect();
        assert_eq!(ran, [0, 1, 3, 4]);
    }

    #[test]
    fn asks_overtaken_before_their_turn_are_left_out() {
        static LATEST: Latest = Latest::new("test-latest");
        let (tx, rx) = mpsc::channel();
        let (go, wait) = mpsc::channel::<()>();
        let first = tx.clone();
        LATEST.ask(
            move || {
                let _ = wait.recv_timeout(Duration::from_secs(10));
                0
            },
            move |n| first.send(n).unwrap(),
        );
        // The first is being worked out; of these only the last is.
        std::thread::sleep(Duration::from_millis(50));
        for n in 1..=5 {
            let tx = tx.clone();
            LATEST.ask(move || n, move |n| tx.send(n).unwrap());
        }
        go.send(()).unwrap();
        drop(tx);
        let shown: Vec<i32> = std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(10)).ok()).collect();
        assert_eq!(shown, [0, 5]);
    }

    #[test]
    fn many_asks_share_a_run_and_the_last_one_is_never_missed() {
        static ASKS: AtomicUsize = AtomicUsize::new(0);
        static SEEN: AtomicUsize = AtomicUsize::new(0);
        static RUNS: AtomicUsize = AtomicUsize::new(0);
        static JOB: Coalesced = Coalesced::new("test-coalesced", Duration::from_millis(50));
        for _ in 0..200 {
            ASKS.fetch_add(1, Ordering::SeqCst);
            JOB.ask(|| {
                RUNS.fetch_add(1, Ordering::SeqCst);
                SEEN.store(ASKS.load(Ordering::SeqCst), Ordering::SeqCst);
            });
        }
        let until = Instant::now() + Duration::from_secs(10);
        while SEEN.load(Ordering::SeqCst) < 200 {
            assert!(Instant::now() < until, "the last ask wasn't answered");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(RUNS.load(Ordering::SeqCst) < 200);
    }
}
