// SPDX-License-Identifier: MPL-2.0
//! Starting a thread for one job without ending the app when the system
//! won't start one (#1222).
//!
//! `std::thread::spawn` panics when the OS refuses a new thread (Windows
//! does once it's short of memory). Where the spawn runs inside a Qt or
//! JNI callback, that panic can't unwind and the whole app ends. A job
//! that runs again later (a save, a refresh, a command) loses only that
//! one run instead. Work that's split over several threads at once goes on
//! with the ones it got ([`on_several`], [`both`]).

use std::{
    io,
    thread::{Builder, JoinHandle},
};

/// Runs `job` on a new thread named `name`. `None` when the system can't
/// start one: the job is dropped and a warning logged, never a panic.
pub fn spawn<F, T>(name: &str, job: F) -> Option<JoinHandle<T>>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    started(name, Builder::new().name(name.to_owned()).spawn(job))
}

fn started<T>(name: &str, spawned: io::Result<JoinHandle<T>>) -> Option<JoinHandle<T>> {
    match spawned {
        Ok(handle) => Some(handle),
        Err(error) => {
            // `name` is one of the app's fixed thread names, never a value of the user's.
            tracing::warn!(kind = name, %error, "can't start a thread; skipped that job");
            None
        }
    }
}

/// Runs `work` on up to `threads` threads at once, this one among them, and
/// returns once all are done. Each takes its share of the work from something
/// they have in common, so the ones the system starts, or this one alone, do
/// all of it.
pub fn on_several(threads: usize, work: impl Fn() + Sync) {
    on_several_from(Builder::new, threads, work);
}

fn on_several_from(builder: fn() -> Builder, threads: usize, work: impl Fn() + Sync) {
    std::thread::scope(|scope| {
        for _ in 1..threads {
            if let Err(error) = builder().spawn_scoped(scope, &work) {
                tracing::debug!(%error, "can't start a thread; going on with fewer");
                break;
            }
        }
        work();
    });
}

/// Runs `left` and `right` at once, `right` on this thread; one after the
/// other when the system can't start a thread. An error of either is the
/// result, as is `left` panicking.
pub fn both<T: Send>(
    left: impl Fn() -> io::Result<T> + Sync,
    right: impl FnOnce() -> io::Result<T>,
) -> io::Result<(T, T)> {
    both_from(Builder::new, left, right)
}

fn both_from<T: Send>(
    builder: fn() -> Builder,
    left: impl Fn() -> io::Result<T> + Sync,
    right: impl FnOnce() -> io::Result<T>,
) -> io::Result<(T, T)> {
    std::thread::scope(|scope| {
        let started = builder().spawn_scoped(scope, &left);
        let right = right();
        let left = match started {
            Ok(thread) => thread.join().map_err(|_| io::Error::other("a thread panicked"))?,
            Err(error) => {
                tracing::debug!(%error, "can't start a thread; doing its part here");
                left()
            }
        };
        Ok((left?, right?))
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    use super::*;

    /// A thread no system starts: its stack is larger than any address space.
    fn refused() -> Builder {
        Builder::new().stack_size(usize::MAX / 4 + 1)
    }

    #[test]
    fn the_system_refuses_a_thread_with_an_impossible_stack() {
        assert!(refused().spawn(|| ()).is_err());
    }

    #[test]
    fn shared_work_is_done_with_or_without_more_threads() {
        for builder in [Builder::new as fn() -> Builder, refused] {
            for threads in [0, 1, 4] {
                let next = AtomicUsize::new(0);
                let done = Mutex::new(Vec::new());
                on_several_from(builder, threads, || {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= 100 {
                            break;
                        }
                        done.lock().unwrap().push(i);
                    }
                });
                let mut done = done.into_inner().unwrap();
                done.sort_unstable();
                assert_eq!(done, (0..100).collect::<Vec<_>>(), "{threads} threads");
            }
        }
    }

    #[test]
    fn both_halves_are_done_with_or_without_a_thread() {
        let failed = || Err::<i32, _>(io::Error::other("failed"));
        for builder in [Builder::new as fn() -> Builder, refused] {
            assert_eq!(both_from(builder, || Ok(1), || Ok(2)).unwrap(), (1, 2));
            assert!(both_from(builder, failed, || Ok(2)).is_err());
            assert!(both_from(builder, || Ok(1), failed).is_err());
        }
    }

    #[test]
    fn a_job_runs_on_a_named_thread() {
        let handle = spawn("threads-test", || std::thread::current().name().map(str::to_owned));
        let name = handle.expect("the thread starts").join().expect("the job doesn't panic");
        assert_eq!(name.as_deref(), Some("threads-test"));
    }

    #[test]
    fn a_thread_the_system_refuses_skips_the_job_without_panicking() {
        let refused: io::Result<JoinHandle<()>> =
            Err(io::Error::new(io::ErrorKind::OutOfMemory, "not enough memory resources"));
        assert!(started("threads-test", refused).is_none());
    }
}
