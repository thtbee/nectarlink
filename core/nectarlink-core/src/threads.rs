// SPDX-License-Identifier: MPL-2.0
//! Starting a thread for one job without ending the app when the system
//! won't start one (#1222).
//!
//! `std::thread::spawn` panics when the OS refuses a new thread (Windows
//! does once it's short of memory). Where the spawn runs inside a Qt or
//! JNI callback, that panic can't unwind and the whole app ends. A job
//! that runs again later (a save, a refresh, a command) loses only that
//! one run instead.

use std::{io, thread::JoinHandle};

/// Runs `job` on a new thread named `name`. `None` when the system can't
/// start one: the job is dropped and a warning logged, never a panic.
pub fn spawn<F, T>(name: &str, job: F) -> Option<JoinHandle<T>>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    started(name, std::thread::Builder::new().name(name.to_owned()).spawn(job))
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

#[cfg(test)]
mod tests {
    use super::*;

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
