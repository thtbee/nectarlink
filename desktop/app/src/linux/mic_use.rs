// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Whether an app records from NectarLink's virtual microphone
//! (`crate::phone_mic::auto_start`): PipeWire or PulseAudio tells each time
//! something starts or stops recording (`pactl subscribe`), and only then is
//! it asked what.

#![allow(unsafe_code)]

use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use super::vmic;

/// Nothing to look for in between: the sound server tells.
pub const LOOK_EVERY: Option<Duration> = None;

/// The wait before `pactl subscribe` is started again after it ended (the sound
/// server restarted, say), doubling up to the longest while it fails.
const AGAIN: Duration = Duration::from_secs(1);
const AGAIN_MAX: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Shared {
    /// Something started or stopped recording since the last look.
    recording_changed: AtomicBool,
    /// The sound server is another one, or is back.
    server_changed: AtomicBool,
    ended: AtomicBool,
    pactl: Mutex<Option<Child>>,
}

/// How soon the sound server is asked again when it gave no answer, and how often in a row: one
/// that never answers isn't asked for good.
const NO_ANSWER_AGAIN: Duration = Duration::from_secs(1);
const NO_ANSWER_MOST: u32 = 5;

/// What was seen last.
#[derive(Default)]
struct Seen {
    used: bool,
    /// Looks since then without an answer. It's as it was meanwhile: a call mustn't lose its
    /// microphone for that.
    unanswered: u32,
}

impl Seen {
    fn asks_again(&self) -> bool {
        (1..=NO_ANSWER_MOST).contains(&self.unanswered)
    }

    /// Looks if something `changed`, or the last look got no answer.
    fn look(&mut self, changed: bool, look: impl FnOnce() -> Result<bool, vmic::NoAnswer>) -> bool {
        if changed {
            self.unanswered = 0;
        } else if !self.asks_again() {
            return self.used;
        }
        match look() {
            Ok(used) => *self = Seen { used, unanswered: 0 },
            Err(vmic::NoAnswer) => self.unanswered += 1,
        }
        self.used
    }
}

pub struct MicUse {
    shared: Arc<Shared>,
    seen: Seen,
}

impl MicUse {
    /// Calls `changed` on another thread when it's time to look.
    pub fn new(changed: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new(Shared::default());
        let following = shared.clone();
        nectarlink_core::threads::spawn("mic-in-use-events", move || follow(&following, &changed));
        Self { shared, seen: Seen::default() }
    }

    /// Whether the sound server restarted since the last look.
    pub fn devices_changed(&mut self) -> bool {
        self.shared.server_changed.swap(false, Ordering::AcqRel)
    }

    /// Whether an app other than this one records from the virtual microphone.
    pub fn in_use(&mut self, _output: &str) -> bool {
        let changed = self.shared.recording_changed.swap(false, Ordering::AcqRel);
        self.seen.look(changed, look)
    }

    /// When to look again by itself: after a look without an answer.
    pub fn look_again(&self) -> Option<Duration> {
        self.seen.asks_again().then_some(NO_ANSWER_AGAIN)
    }
}

impl Drop for MicUse {
    fn drop(&mut self) {
        self.shared.ended.store(true, Ordering::Release);
        if let Some(pactl) = self.shared.pactl.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = pactl.kill();
        }
    }
}

fn look() -> Result<bool, vmic::NoAnswer> {
    let Some(source) = vmic::source_index()? else { return Ok(false) };
    let list = vmic::ask(&["list", "source-outputs"])?;
    Ok(list.is_some_and(|list| recorded(&list, &source, std::process::id())))
}

/// Whether `pactl list source-outputs` has one that records from `source` now
/// and isn't `own` process's, nor a sound settings page's level meter.
fn recorded(list: &str, source: &str, own: u32) -> bool {
    let own = format!("application.process.id = \"{own}\"");
    list.split("Source Output #").skip(1).any(|stream| {
        let has = |wanted: &str| stream.lines().any(|line| line.trim() == wanted);
        has(&format!("Source: {source}"))
            && !has("Corked: yes")
            && !has(&own)
            && !has("Resample method: peaks")
            && !has("media.name = \"Peak detect\"")
            && !has("stream.monitor = \"true\"")
    })
}

/// Follows the sound server until the [`MicUse`] is dropped.
fn follow(shared: &Shared, changed: &impl Fn()) {
    let mut wait = AGAIN;
    while !shared.ended.load(Ordering::Acquire) {
        let started = Instant::now();
        if let Err(error) = follow_once(shared, changed) {
            tracing::debug!(%error, "can't follow what records; the phone's microphone won't start by itself");
            return;
        }
        if started.elapsed() > AGAIN_MAX {
            wait = AGAIN;
        }
        let until = Instant::now() + wait;
        while Instant::now() < until && !shared.ended.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(250));
        }
        wait = (wait * 2).min(AGAIN_MAX);
    }
}

/// Until `pactl` ends. An error when it can't start: it isn't installed.
fn follow_once(shared: &Shared, changed: &impl Fn()) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;

    let mut cmd = Command::new("pactl");
    cmd.arg("subscribe").env("LC_ALL", "C").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    // SAFETY: `prctl(PR_SET_PDEATHSIG, SIGTERM)` is async-signal-safe.
    unsafe {
        cmd.pre_exec(|| {
            let _ = libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    let stdout = child.stdout.take();
    {
        let mut pactl = shared.pactl.lock().unwrap_or_else(|e| e.into_inner());
        if shared.ended.load(Ordering::Acquire) {
            let _ = child.kill();
        }
        *pactl = Some(child);
    }
    // What was there before may be gone, and something may record already.
    shared.server_changed.store(true, Ordering::Release);
    shared.recording_changed.store(true, Ordering::Release);
    changed();
    if let Some(stdout) = stdout {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line.contains(" on source-output ") {
                shared.recording_changed.store(true, Ordering::Release);
                changed();
            }
        }
    }
    if let Some(mut child) = shared.pactl.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    shared.recording_changed.store(true, Ordering::Release);
    changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As `pactl list source-outputs` prints it with PipeWire 1.6, shortened.
    fn stream(source: u32, corked: &str, name: &str, pid: u32) -> String {
        format!(
            "Source Output #57\n\tDriver: PipeWire\n\tClient: 56\n\tSource: {source}\n\tCorked: {corked}\n\
             \tMute: no\n\tResample method: PipeWire\n\tProperties:\n\t\tapplication.name = \"{name}\"\n\
             \t\tmedia.name = \"{name}\"\n\t\tapplication.process.id = \"{pid}\"\n\n"
        )
    }

    #[test]
    fn an_app_that_records_the_virtual_microphone_uses_it() {
        assert!(recorded(&stream(51, "no", "Firefox", 4511), "51", 100));
        assert!(!recorded("", "51", 100));
        // Another microphone, whose number only starts the same.
        assert!(!recorded(&stream(5, "no", "Firefox", 4511), "51", 100));
        assert!(!recorded(&stream(511, "no", "Firefox", 4511), "51", 100));
        let both = stream(34, "no", "OBS", 4) + &stream(51, "no", "Firefox", 4511);
        assert!(recorded(&both, "51", 100));
    }

    #[test]
    fn a_sound_server_that_says_nothing_ends_no_call() {
        for used in [true, false] {
            let mut seen = Seen { used, unanswered: 0 };
            assert_eq!(seen.look(true, || Err(vmic::NoAnswer)), used);
            assert_eq!(seen.look(false, || Ok(!used)), !used, "asked again, it says so");
            assert!(!seen.asks_again());
        }
    }

    #[test]
    fn a_sound_server_that_never_answers_isnt_asked_for_good() {
        let mut seen = Seen::default();
        let mut asked = 0;
        let mut look = |seen: &mut Seen, changed| {
            seen.look(changed, || {
                asked += 1;
                Err(vmic::NoAnswer)
            });
            asked
        };
        assert_eq!(look(&mut seen, false), 0, "nothing changed");
        look(&mut seen, true);
        for _ in 0..20 {
            look(&mut seen, false);
        }
        assert_eq!(look(&mut seen, false), 1 + NO_ANSWER_MOST);
        assert!(!seen.asks_again());
        // Something records or stops: it's asked as often once more.
        assert_eq!(look(&mut seen, true), 2 + NO_ANSWER_MOST);
        assert!(seen.asks_again());
    }

    #[test]
    fn a_paused_stream_a_level_meter_and_nectarlink_itself_dont_count() {
        assert!(!recorded(&stream(51, "yes", "Firefox", 4511), "51", 100));
        assert!(!recorded(&stream(51, "no", "Peak detect", 4511), "51", 100));
        assert!(!recorded(&stream(51, "no", "NectarLink", 100), "51", 100));
        let meter = stream(51, "no", "pavucontrol", 9).replace("method: PipeWire", "method: peaks");
        assert!(!recorded(&meter, "51", 100));
    }
}
