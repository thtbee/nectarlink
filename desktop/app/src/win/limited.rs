// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Asks of other programs that may never be answered: a call into an Explorer
//! window waits for as long as that window hangs, and can't be called off.

use std::{
    sync::{Condvar, Mutex, MutexGuard, mpsc},
    time::{Duration, Instant},
};

use crate::worker::guard;

/// Runs a job on a thread of its own and waits only so long for it. One job
/// at a time: while one hangs no other starts, so at most one thread is lost.
pub struct Limited {
    name: &'static str,
    limit: Duration,
    /// When the job that runs now started.
    since: Mutex<Option<Instant>>,
    ended: Condvar,
}

/// Why a job has no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unanswered {
    /// It took longer than the limit and runs on. What it returns is dropped.
    Late,
    /// It never started: one before it hangs, or there's no thread for it.
    NotRun,
}

/// Lets the next job start, also after one that panicked or got no thread.
struct Running(&'static Limited);

impl Drop for Running {
    fn drop(&mut self) {
        *self.0.lock() = None;
        self.0.ended.notify_all();
    }
}

impl Limited {
    pub const fn new(name: &'static str, limit: Duration) -> Self {
        Self { name, limit, since: Mutex::new(None), ended: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Instant>> {
        self.since.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What `job` returns, if it does within the limit.
    pub fn run<R: Send + 'static>(
        &'static self,
        job: impl FnOnce() -> R + Send + 'static,
    ) -> Result<R, Unanswered> {
        {
            let mut since = self.lock();
            while let Some(started) = *since {
                // The one before gets the rest of its time, and no more.
                let left = (started + self.limit).saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(Unanswered::NotRun);
                }
                since = self.ended.wait_timeout(since, left).unwrap_or_else(|e| e.into_inner()).0;
            }
            *since = Some(Instant::now());
        }
        let running = Running(self);
        let (sender, answer) = mpsc::channel();
        let name = self.name;
        let thread = nectarlink_core::threads::spawn(name, move || {
            let _running = running;
            guard(name, move || {
                let _ = sender.send(job());
            });
        });
        if thread.is_none() {
            return Err(Unanswered::NotRun);
        }
        answer.recv_timeout(self.limit).map_err(|_| Unanswered::Late)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_that_hangs_is_left_behind_and_no_other_joins_it() {
        static JOBS: Limited = Limited::new("test-limited", Duration::from_millis(50));
        let (release, hangs) = mpsc::channel::<()>();
        let job = move || {
            let _ = hangs.recv();
        };
        assert_eq!(JOBS.run(job), Err(Unanswered::Late));
        for _ in 0..3 {
            assert_eq!(JOBS.run::<()>(|| panic!("it isn't started")), Err(Unanswered::NotRun));
        }
        // Once it's over, the next ones run again.
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while JOBS.lock().is_some() {
            assert!(Instant::now() < until, "it never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        // On a busy machine even this one can be late.
        assert_ne!(JOBS.run(|| 7), Err(Unanswered::NotRun));
    }

    #[test]
    fn jobs_at_the_same_time_wait_for_each_other() {
        static JOBS: Limited = Limited::new("test-limited-turns", Duration::from_secs(20));
        let threads: Vec<_> = (0..4)
            .map(|n| {
                std::thread::spawn(move || {
                    JOBS.run(move || {
                        std::thread::sleep(Duration::from_millis(20));
                        n
                    })
                })
            })
            .collect();
        for (n, thread) in threads.into_iter().enumerate() {
            assert_eq!(thread.join().unwrap(), Ok(n));
        }
    }

    #[test]
    fn one_that_panics_lets_the_next_one_run() {
        static JOBS: Limited = Limited::new("test-limited-panics", Duration::from_secs(20));
        assert_eq!(JOBS.run::<()>(|| panic!("this one fails")), Err(Unanswered::Late));
        assert_eq!(JOBS.run(|| 7), Ok(7));
    }
}
