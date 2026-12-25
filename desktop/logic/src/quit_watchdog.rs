// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A deadline for quitting. Each step of shutting down can block (a sync root
//! that won't disconnect, a network task that won't stop), and a process that
//! stays after "shutting down" keeps the next start out ("already running")
//! and can leave Explorer waiting on the phone folders. So after
//! [`DEADLINE`] the process ends anyway, and the log says which step hung.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    time::Duration,
};

/// How long quitting may take before the process ends anyway.
pub const DEADLINE: Duration = Duration::from_secs(10);

/// The steps of quitting, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Step {
    Started,
    Ui,
    Decoders,
    PcSound,
    PcMirror,
    Photos,
    LocalApi,
    Agents,
    Beacon,
    Webcam,
    Storage,
    Network,
    Core,
    Qt,
    Diagnostics,
}

impl Step {
    const ALL: [Self; 15] = [
        Self::Started,
        Self::Ui,
        Self::Decoders,
        Self::PcSound,
        Self::PcMirror,
        Self::Photos,
        Self::LocalApi,
        Self::Agents,
        Self::Beacon,
        Self::Webcam,
        Self::Storage,
        Self::Network,
        Self::Core,
        Self::Qt,
        Self::Diagnostics,
    ];

    fn from_u8(value: u8) -> Self {
        Self::ALL.get(usize::from(value)).copied().unwrap_or(Self::Started)
    }

    /// The name the log shows.
    pub fn name(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Ui => "ui",
            Self::Decoders => "decoders",
            Self::PcSound => "pc sound",
            Self::PcMirror => "pc mirror",
            Self::Photos => "photos",
            Self::LocalApi => "local api",
            Self::Agents => "agents",
            Self::Beacon => "bluetooth beacon",
            Self::Webcam => "webcam",
            Self::Storage => "storage",
            Self::Network => "network",
            Self::Core => "core",
            Self::Qt => "qt",
            Self::Diagnostics => "diagnostics",
        }
    }
}

/// Runs `on_stuck` with the current step if quitting isn't [`Watchdog::done`]
/// within the deadline.
#[derive(Debug)]
pub struct Watchdog {
    step: Arc<AtomicU8>,
    done: mpsc::Sender<()>,
}

impl Watchdog {
    pub fn start(after: Duration, on_stuck: impl FnOnce(Step) + Send + 'static) -> Self {
        let step = Arc::new(AtomicU8::new(Step::Started as u8));
        let (done, finished) = mpsc::channel::<()>();
        let seen = Arc::clone(&step);
        let spawned = std::thread::Builder::new().name("quit-watchdog".into()).spawn(move || {
            // Disconnected means the watchdog was dropped: quitting got past
            // the steps it watches, or unwound.
            if let Err(RecvTimeoutError::Timeout) = finished.recv_timeout(after) {
                on_stuck(Step::from_u8(seen.load(Ordering::SeqCst)));
            }
        });
        if let Err(error) = spawned {
            tracing::warn!(%error, "no quit watchdog");
        }
        Self { step, done }
    }

    /// Marks the step that's about to run.
    pub fn at(&self, step: Step) {
        self.step.store(step as u8, Ordering::SeqCst);
    }

    /// Every step finished in time.
    pub fn done(self) {
        let _ = self.done.send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hung_step_is_named_after_the_deadline() {
        let (tx, rx) = mpsc::channel();
        let watchdog = Watchdog::start(Duration::from_millis(50), move |step| tx.send(step).unwrap());
        watchdog.at(Step::Ui);
        watchdog.at(Step::Storage);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(Step::Storage));
    }

    #[test]
    fn quitting_in_time_never_fires() {
        let (tx, rx) = mpsc::channel();
        let watchdog = Watchdog::start(Duration::from_millis(100), move |step| tx.send(step).unwrap());
        watchdog.at(Step::Diagnostics);
        watchdog.done();
        assert_eq!(rx.recv_timeout(Duration::from_millis(400)), Err(RecvTimeoutError::Disconnected));
    }

    #[test]
    fn every_step_reads_back_as_itself() {
        for step in Step::ALL {
            assert_eq!(Step::from_u8(step as u8), step);
        }
        assert_eq!(Step::from_u8(200), Step::Started);
    }
}
