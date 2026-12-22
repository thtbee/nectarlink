// SPDX-License-Identifier: MPL-2.0
//! Remembers a phone whose network interface refuses UDP segmentation offload
//! (several packets in one send). The QUIC library finds out by losing the
//! first packets of the first connection, which then takes ten seconds longer
//! to come up, and forgets it when the app ends. So after two starts in a row
//! saw that, the next ones begin with it off.

use std::{
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tracing::{Event, Subscriber, field::Visit};
use tracing_subscriber::{Layer, layer::Context};

/// How many starts have to see a refusal before it's believed: one may have
/// been a network of the moment, such as a VPN.
const BELIEVED: u32 = 2;

/// Offload gets another chance after this long: a system update may have
/// brought a driver that takes it.
const FORGET_AFTER: Duration = Duration::from_secs(30 * 24 * 3600);

static FILE: OnceLock<PathBuf> = OnceLock::new();

/// How many starts saw a refusal, and when the last one did, in Unix seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Refusals {
    starts: u32,
    last: u64,
}

impl Refusals {
    fn parse(text: &str) -> Option<Refusals> {
        let (starts, last) = text.trim().split_once(' ')?;
        Some(Refusals { starts: starts.parse().ok()?, last: last.parse().ok()? })
    }

    fn believed(self, now: u64) -> bool {
        self.starts >= BELIEVED && now.saturating_sub(self.last) < FORGET_AFTER.as_secs()
    }

    fn one_more(before: Option<Refusals>, now: u64) -> Refusals {
        Refusals { starts: before.map_or(0, |r| r.starts).saturating_add(1), last: now }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn read(file: &Path) -> Option<Refusals> {
    Refusals::parse(&std::fs::read_to_string(file).ok()?)
}

/// Where it's remembered. Call once, before the first node starts.
pub(crate) fn init(dir: &Path) {
    let _ = FILE.set(dir.join("udp-offload"));
}

/// Whether to start without offload.
pub(crate) fn refused() -> bool {
    FILE.get().and_then(|file| read(file)).is_some_and(|r| r.believed(now()))
}

/// Writes a refusal down, once per run of the app.
fn note_refusal() {
    static NOTED: AtomicBool = AtomicBool::new(false);
    let Some(file) = FILE.get() else { return };
    if NOTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let file = file.clone();
    // Off the network's thread, which logged it.
    let _ = std::thread::Builder::new().name("udp-offload".into()).spawn(move || {
        let Refusals { starts, last } = Refusals::one_more(read(&file), now());
        let _ = std::fs::write(&file, format!("{starts} {last}"));
    });
}

/// Hears the QUIC library say it: there's no other sign of it.
pub(crate) struct OffloadWatch;

impl<S: Subscriber> Layer<S> for OffloadWatch {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        if event.metadata().target().starts_with("noq_udp") && says_halted(event) {
            note_refusal();
        }
    }
}

fn says_halted(event: &Event<'_>) -> bool {
    struct Halted(bool);
    impl Visit for Halted {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                self.0 |= format!("{value:?}").contains("halting segmentation offload");
            }
        }
    }
    let mut halted = Halted(false);
    event.record(&mut halted);
    halted.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_starts_that_saw_a_refusal_turn_offload_off_for_a_while() {
        let day = 24 * 3600;
        let t = 1_800_000_000;
        let once = Refusals::one_more(None, t);
        assert!(!once.believed(t), "one may have been a network of the moment");
        let twice = Refusals::one_more(Some(once), t + day);
        assert!(twice.believed(t + 2 * day));
        // Tried again after a month; refused once more, it's off again at once.
        assert!(!twice.believed(t + 40 * day));
        assert!(Refusals::one_more(Some(twice), t + 40 * day).believed(t + 41 * day));
    }

    #[test]
    fn reads_what_it_wrote_and_nothing_else() {
        assert_eq!(Refusals::parse("2 1800000000"), Some(Refusals { starts: 2, last: 1_800_000_000 }));
        for bad in ["", "2", "x 1", "2 y"] {
            assert_eq!(Refusals::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn hears_the_quic_library_and_not_others() {
        use std::sync::{Arc, Mutex};

        use tracing_subscriber::prelude::*;

        struct Heard(Arc<Mutex<Vec<bool>>>);
        impl<S: Subscriber> Layer<S> for Heard {
            fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
                self.0.lock().unwrap().push(says_halted(event));
            }
        }
        let heard = Arc::new(Mutex::new(Vec::new()));
        tracing::subscriber::with_default(tracing_subscriber::registry().with(Heard(heard.clone())), || {
            let e = "I/O error (os error 5)";
            tracing::info!("`libc::sendmsg` failed with {e}; halting segmentation offload");
            tracing::info!("something else");
        });
        assert_eq!(*heard.lock().unwrap(), [true, false]);
    }
}
