// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The PC shuts down or restarts, or the user signs out, while NectarLink
//! runs. Quitting takes longer than the system gives (Windows ends a program
//! within about 5 s of telling it), so what a quit saves is saved at once, and
//! the run is noted as ended by the system rather than taken for a crash.

// A Mac asks its apps to quit, and waits.
#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use nectarlink_core::diag::{
    crash::{self, Ending},
    health,
};

/// How long saving may hold up the system.
const SAVE_WITHIN: Duration = Duration::from_millis(2500);
/// Of that, for the settings: the history is saved after them.
const SETTINGS_WITHIN: Duration = Duration::from_millis(1500);

/// Set while the system ends the session.
static ENDING: AtomicBool = AtomicBool::new(false);

/// Whether the system ends the session, rather than the user this app.
pub fn is_ending() -> bool {
    ENDING.load(Ordering::Acquire)
}

/// The system ends the session now: notes it, and saves.
pub fn ending() {
    ENDING.store(true, Ordering::Release);
    crash::note_ending(Some(Ending::Shutdown));
    save();
}

/// It was called off: the run goes on.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn called_off() {
    ENDING.store(false, Ordering::Release);
    crash::note_ending(None);
}

/// Saves what a normal quit saves, in [`SAVE_WITHIN`].
pub fn save() {
    let started = Instant::now();
    // A few ms, and first: there may not be time for more.
    health::flush();
    let saved = within(SAVE_WITHIN, || {
        let settings = crate::settings::flush(SETTINGS_WITHIN);
        if let Some(host) = crate::core_host::try_host() {
            crate::notification_store::flush(&host.data_dir);
        }
        crate::photo_backup::flush(SETTINGS_WITHIN);
        settings
    });
    let ms = started.elapsed().as_millis() as u64;
    match saved {
        Some(true) => tracing::info!(ms, "saved before the app ends"),
        _ => tracing::warn!(ms, "not everything was saved before the app ends"),
    }
}

fn take<J>(job: &Mutex<Option<J>>) -> Option<J> {
    job.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// What `job` gives, or `None` when it takes longer than `limit`: it goes on
/// by itself then, for as long as the program lives. When the system won't start
/// a thread it runs here, without the limit, rather than not at all.
fn within<T: Send + 'static>(limit: Duration, job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (done, result) = mpsc::channel();
    // Shared, as a thread that can't be started takes what it was given with it.
    let job = Arc::new(Mutex::new(Some(job)));
    let theirs = Arc::clone(&job);
    let started = std::thread::Builder::new().name("session-end".into()).spawn(move || {
        if let Some(job) = take(&theirs) {
            let _ = done.send(job());
        }
    });
    match started {
        Ok(_) => result.recv_timeout(limit).ok(),
        Err(_) => take(&job).map(|job| job()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_never_holds_up_a_shutdown() {
        assert_eq!(within(Duration::from_secs(5), || 7), Some(7));
        let started = Instant::now();
        let stuck = within(Duration::from_millis(50), || std::thread::sleep(Duration::from_secs(10)));
        assert_eq!(stuck, None);
        assert!(started.elapsed() < Duration::from_secs(5));
        // What Windows gives a program with no window on screen.
        assert!(SETTINGS_WITHIN < SAVE_WITHIN && SAVE_WITHIN < Duration::from_secs(5));
    }
}
