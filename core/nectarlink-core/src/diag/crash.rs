// SPDX-License-Identifier: MPL-2.0
//! Crashes, kept on this device: what went wrong and where, never what the
//! app was working on.
//!
//! - [`begin_run`] marks a run as started and says how the previous one
//!   ended. A run that never reached [`end_run`] ended badly: a crash, but
//!   also a power cut, a forced quit or a frozen app ended from Task Manager,
//!   so a run that ended badly only counts as a crash with a record from it.
//!   [`note_ending`] says beforehand that the system or an update is ending it.
//! - [`install_panic_hook`] keeps a record of every Rust panic.
//! - [`record`] keeps one the app found another way (Windows' crash events,
//!   Android's exit reasons).
//!
//! Records live in `<dir>/crashes/`, the newest [`KEEP`], each a few hundred
//! bytes. A record's [`CrashRecord::sig`] stays the same for the same bug
//! across versions and line changes, so reports of it can be grouped.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::health::Code;

/// How many crash records are kept.
pub const KEEP: usize = 5;
const RUN_FILE: &str = "run.json";
const CRASH_DIR: &str = "crashes";
/// The longest message or location kept.
const MAX_TEXT: usize = 200;

/// One crash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashRecord {
    /// The same for the same bug: 12 hex digits.
    pub sig: String,
    /// `panic`, `native` (Windows' record of a crash), `exception`
    /// (Android's Java/Kotlin), `anr`, or `caught` (an exception the app
    /// caught and carried on from: in reports, never on the crash card).
    pub kind: String,
    /// Where: `crate/src/file.rs:12:5`, a module name, a class.
    pub location: String,
    /// What, as far as it's safe to keep: fixed text, never values.
    pub message: String,
    /// The thread's name, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    pub version: String,
    /// Seconds since 1970 (UTC).
    pub at: u64,
    /// [`location`](Self::location) with line numbers, from the phone's
    /// Java and Kotlin crashes: with the version's mapping file they say
    /// which code ran where R8 merged classes. Not part of the signature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<String>,
    /// The root cause's top frames in any code, with line numbers (the phone's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    /// The version code (the phone's): builds with one version name told apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<u64>,
    /// How the phone's memory looked when it ran out (an `OutOfMemoryError`),
    /// or what the PC's process held when the system had no thread or no
    /// resources left for it:
    /// sizes in MB and counts, never contents. Not part of the signature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
}

/// How the previous run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviousRun {
    pub version: String,
    /// When it started, in seconds since 1970.
    pub started: u64,
    /// Whether it quit normally.
    pub clean: bool,
    /// What was ending it, if it was told ([`note_ending`]).
    pub ending: Option<Ending>,
    /// Whether the PC has started again since; `None` when it can't be told
    /// (0.1.7 and older didn't keep what that takes).
    pub rebooted: Option<bool>,
}

/// What ends a run from outside, known before it's over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ending {
    /// The PC shuts down or restarts, or the user signs out.
    Shutdown,
    /// NectarLink's own update replaces it.
    Update,
}

impl PreviousRun {
    /// Why a run that didn't quit ended, for the daily count, now that
    /// `version` runs and it left no crash. `None` when that run couldn't have
    /// said (0.1.7 and older): most of those ended with the PC, and counting
    /// them as unexplained would put them on the version that runs now.
    pub fn unclean_code(&self, version: &str) -> Option<Code> {
        Some(match self.ending {
            Some(Ending::Shutdown) => Code::Shutdown,
            Some(Ending::Update) => Code::Update,
            None if self.rebooted.is_none() => return None,
            // Nothing was said and the PC is a later start: the power went, a
            // blue screen, a held button.
            None if self.rebooted == Some(true) => Code::Power,
            // Setup ends a copy that doesn't quit in time, or another user's.
            None if self.version != version => Code::Update,
            None => Code::Ok,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RunFile {
    version: String,
    started: u64,
    clean: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ending: Option<Ending>,
    /// How long the PC had been on when it started, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    uptime: Option<u64>,
}

struct Config {
    dir: PathBuf,
    version: String,
}

static CONFIG: OnceLock<Config> = OnceLock::new();

/// How the app describes its threads and memory, for a panic from the system
/// having none left to give ([`set_resource_probe`]).
static RESOURCES: OnceLock<fn() -> Option<String>> = OnceLock::new();

/// Sets how a panic from the system refusing a new thread, or from the I/O
/// driver failing ([`on_io_driver_panic`]), notes what the process held then
/// (threads, handles, memory: counts and sizes only), so a report tells a leak
/// from a PC short of memory (#1222, #1698). Only the first call counts.
pub fn set_resource_probe(probe: fn() -> Option<String>) {
    let _ = RESOURCES.set(probe);
}

/// Whether a panic's message, as raised, says the system wouldn't start a
/// thread: std's `thread::spawn` or tokio's blocking pool.
fn out_of_threads(message: &str) -> bool {
    message.starts_with("failed to spawn thread") || message.starts_with("OS can't spawn worker thread")
}

/// Who hears that tokio's I/O driver failed ([`on_io_driver_panic`]).
static IO_DRIVER_PANIC: OnceLock<fn(Option<i32>)> = OnceLock::new();

/// Has `then` called, with the system's error code if the panic gave one, when
/// tokio's I/O driver panics (#1698): Windows had no resources left for a poll
/// (error 1450 or 10055). That runtime never handles its connections again. The
/// panic ends the worker, and `mio` still counts the failed poll as going on
/// (`is_polling`), so the next worker to poll panics as well.
///
/// `then` runs inside the panic hook, on the thread that panicked: it may set a
/// flag and wake a thread, no more. Only the first call counts.
pub fn on_io_driver_panic(then: fn(Option<i32>)) {
    let _ = IO_DRIVER_PANIC.set(then);
}

/// Whether a panic at `location` with this message, as raised, is tokio's I/O
/// driver failing: the poll that failed, or `mio` refusing the one after it.
fn io_driver_failed(location: Option<&str>, message: &str) -> bool {
    message.starts_with("unexpected error when polling the I/O driver")
        || (message.contains("is_polling")
            && location.is_some_and(|l| normalize_location(l).starts_with("mio/")))
}

/// Marks this run as started (in `dir`, by this `version`) and returns how
/// the one before ended, if there was one. Also where [`record`] and the
/// panic hook write; only the first call counts. `uptime`: how long the PC
/// has been on, in seconds, sleep included; `None` when it can't be told.
pub fn begin_run(dir: &Path, version: &str, uptime: Option<u64>) -> Option<PreviousRun> {
    configure(dir, version);
    let now = now();
    let _one_at_a_time = RUN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let previous = read_run(dir).map(|run| PreviousRun {
        rebooted: run.uptime.zip(uptime).map(|(then, up)| rebooted(run.started, then, now, up)),
        version: run.version,
        started: run.started,
        clean: run.clean,
        ending: run.ending,
    });
    write_run(dir, RunFile { version: version.to_owned(), started: now, clean: false, ending: None, uptime });
    previous
}

/// Held while the run file is read and written: a shutdown is noted on a
/// thread of its own.
static RUN_LOCK: Mutex<()> = Mutex::new(());

/// How far a PC's clock may be corrected between two starts of the app without
/// it looking like a restart, in seconds.
const CLOCK_SLACK: u64 = 10 * 60;

/// Whether the PC started again between `started`, when it had been on for
/// `uptime_then`, and `now`, when it has been on for `uptime`.
fn rebooted(started: u64, uptime_then: u64, now: u64, uptime: u64) -> bool {
    uptime < uptime_then
        || uptime.saturating_add(CLOCK_SLACK) < uptime_then.saturating_add(now.saturating_sub(started))
}

fn read_run(dir: &Path) -> Option<RunFile> {
    serde_json::from_slice(&fs::read(dir.join(RUN_FILE)).ok()?).ok()
}

/// Where [`record`] and the panic hook write, without marking a run (for
/// Android, where the system ends apps all the time and says why instead).
/// Only the first call counts.
pub fn configure(dir: &Path, version: &str) {
    let _ = CONFIG.set(Config { dir: dir.to_owned(), version: version.to_owned() });
}

/// The diagnostics folder [`configure`] named, if it was called.
pub fn dir() -> Option<&'static Path> {
    CONFIG.get().map(|c| c.dir.as_path())
}

/// Marks this run as ended normally.
pub fn end_run() {
    let Some(config) = CONFIG.get() else { return };
    let _one_at_a_time = RUN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let run = read_run(&config.dir);
    let (started, uptime) = run.map_or_else(|| (now(), None), |run| (run.started, run.uptime));
    let version = config.version.clone();
    write_run(&config.dir, RunFile { version, started, clean: true, ending: None, uptime });
}

/// Notes that `ending` is about to end this run, so one that doesn't get to
/// quit isn't taken for a crash nobody saw; `None` when it was called off.
/// Quitting after all counts as that.
pub fn note_ending(ending: Option<Ending>) {
    let Some(config) = CONFIG.get() else { return };
    note_ending_in(&config.dir, ending);
}

fn note_ending_in(dir: &Path, ending: Option<Ending>) {
    let _one_at_a_time = RUN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(run) = read_run(dir).filter(|run| !run.clean) {
        write_run(dir, RunFile { ending, ..run });
    }
}

fn write_run(dir: &Path, run: RunFile) {
    let _ = fs::create_dir_all(dir);
    if let Ok(json) = serde_json::to_vec(&run) {
        let tmp = dir.join("run.json.tmp");
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(tmp, dir.join(RUN_FILE));
        }
    }
}

/// The version [`configure`] or [`begin_run`] was given.
pub fn version() -> String {
    CONFIG.get().map(|c| c.version.clone()).unwrap_or_default()
}

/// Keeps a record of every Rust panic from now on, then lets the panic go
/// on as before (the previous hook still runs). Only the first call counts.
pub fn install_panic_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(install_panic_hook_now);
}

fn install_panic_hook_now() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
        let fixed = info.payload().downcast_ref::<&'static str>().copied();
        let formatted = info.payload().downcast_ref::<String>().map(String::as_str);
        let thread = std::thread::current().name().map(str::to_owned);
        let version = CONFIG.get().map_or("", |c| c.version.as_str());
        let mut record = panic_record(location.as_deref(), fixed, formatted, thread, version, now());
        let raised = formatted.or(fixed).unwrap_or_default();
        let driver_failed = io_driver_failed(location.as_deref(), raised);
        if driver_failed || out_of_threads(raised) {
            record.memory = RESOURCES.get().and_then(|probe| probe());
        }
        // log-ok: the message is the record's, already cut to its fixed part.
        tracing::error!(sig = %record.sig, location = %record.location, "panic: {}", record.message);
        if let Some(config) = CONFIG.get() {
            save(&config.dir, &record);
        }
        if driver_failed && let Some(then) = IO_DRIVER_PANIC.get() {
            then(os_error_code(raised));
        }
        previous(info);
    }));
}

/// The record of a panic at `location` whose message was `fixed` text or
/// `formatted` from values. Formatted text keeps only what comes before its
/// first `: `, the fixed part of messages like "called `Result::unwrap()`
/// on an `Err` value: …", since the rest may be anything; see [`fixed_head`].
fn panic_record(
    location: Option<&str>,
    fixed: Option<&str>,
    formatted: Option<&str>,
    thread: Option<String>,
    version: &str,
    at: u64,
) -> CrashRecord {
    let message = match (fixed, formatted) {
        (Some(text), _) => text.to_owned(),
        (None, Some(text)) => match (ffi_panic(text), text.split_once(": ")) {
            (Some(kept), _) => kept.to_owned(),
            (None, Some((head, _))) => format!("{}: <details hidden>", fixed_head(head)),
            (None, None) => "<details hidden>".to_owned(),
        },
        (None, None) => "<no message>".to_owned(),
    };
    let message = cut(&super::redact::text(&message));
    let location = location.map(normalize_location).unwrap_or_else(|| "<unknown>".to_owned());
    // Without the line, so a moved line is still the same bug.
    let place = location.split(':').next().unwrap_or("");
    let sig = signature(&["panic", place, &message]);
    // An OS error's number and kind say which failure it was (#1188); they're
    // numbers and a fixed word, never anything of the user's. Not part of the
    // signature, so one bug stays one issue whatever error set it off.
    let message = match formatted.filter(|_| fixed.is_none()).and_then(os_error) {
        Some(os) => format!("{message} ({os})"),
        None => message,
    };
    CrashRecord {
        sig,
        kind: "panic".to_owned(),
        location,
        message,
        thread: thread.map(|t| cut(&super::redact::text(&t))),
        version: version.to_owned(),
        at,
        frames: None,
        cause: None,
        build: None,
        memory: None,
    }
}

/// The OS error in a formatted panic message, as "os error 10055, Uncategorized":
/// from an `io::Error` printed with `{:?}` (`Os { code: 10055, kind: Uncategorized, … }`)
/// or `{}` (`… (os error 10055)`). Only the digits and the kind's ASCII letters are
/// kept, never the message beside them.
fn os_error(text: &str) -> Option<String> {
    let code = os_error_digits(text)?;
    let kind = text.find(", kind: ").map(|i| &text[i + ", kind: ".len()..]).and_then(|rest| {
        let end = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
        (1..=40).contains(&end).then(|| &rest[..end])
    });
    Some(match kind {
        Some(kind) => format!("os error {code}, {kind}"),
        None => format!("os error {code}"),
    })
}

/// The digits of the OS error's number in a formatted panic message.
fn os_error_digits(text: &str) -> Option<&str> {
    fn digits(s: &str) -> Option<&str> {
        let s = s.trim_start_matches('-');
        let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        (end > 0 && end <= 12).then(|| &s[..end])
    }
    text.find("Os { code: ")
        .and_then(|i| digits(&text[i + "Os { code: ".len()..]))
        .or_else(|| text.rfind("(os error ").and_then(|i| digits(&text[i + "(os error ".len()..])))
}

/// The OS error's number in a formatted panic message, or any text that ends an
/// error with it as `std` does.
pub fn os_error_code(text: &str) -> Option<i32> {
    os_error_digits(text)?.parse().ok()
}

/// The whole of cxx's "panic in ffi function `label`, aborting.", the
/// second panic when one unwinds out of a Rust function that C++ (Qt)
/// called. Its label is that function's path in the code, such as
/// `nectarlink_desktop::bridge::app::ffi::AppController::trim_working_set`,
/// so it's kept: it's what says which call failed (#851). Anything else in
/// that place is not a label and is hidden like any formatted message.
fn ffi_panic(text: &str) -> Option<&str> {
    let label = text.strip_prefix("panic in ffi function ")?.strip_suffix(", aborting.")?;
    let code_path = !label.is_empty()
        && label.len() <= 160
        && label.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '<' | '>' | ' '));
    code_path.then_some(text)
}

/// The fixed part of a formatted panic message before its first `: `. Some
/// messages quote a value before any `: `, such as a string slicing panic
/// ("byte index 5 is not a char boundary; it is inside 'é' (bytes 4..6) of
/// `Code: 1234`"), so a quote left open is cut off there, and what's between
/// quotes is hidden.
fn fixed_head(head: &str) -> String {
    let head = match head.matches('`').count() % 2 {
        1 => &head[..head.rfind('`').unwrap_or(head.len())],
        _ => head,
    };
    let mut out = String::with_capacity(head.len());
    let mut quote = None;
    for c in head.chars() {
        match quote {
            Some(q) if c == q => {
                out.push('…');
                out.push(c);
                quote = None;
            }
            Some(_) => {}
            None if c == '\'' || c == '"' => {
                out.push(c);
                quote = Some(c);
            }
            None => out.push(c),
        }
    }
    // A quote left open: cut it off with what followed.
    if let Some(q) = quote
        && let Some(at) = out.rfind(q)
    {
        out.truncate(at);
    }
    out.trim_end().to_owned()
}

/// A source location as `crate/src/file.rs:line:col`: a library's from its
/// registry folder without the version, the app's own as it is. The same for a
/// build that keeps its machine's paths out (scripts/build-paths.py) as for one
/// that doesn't, so both give a crash the same signature.
fn normalize_location(location: &str) -> String {
    let slashed = location.replace('\\', "/");
    let trimmed = if let Some(at) = slashed.find("/registry/src/") {
        // …/registry/src/<index>/<crate>-<version>/src/lib.rs
        let rest = &slashed[at + "/registry/src/".len()..];
        let mut parts = rest.splitn(3, '/');
        let _index = parts.next();
        let krate = parts.next().unwrap_or("");
        let file = parts.next().unwrap_or("");
        let name = match krate.rfind('-') {
            Some(dash) if krate[dash + 1..].starts_with(|c: char| c.is_ascii_digit()) => &krate[..dash],
            _ => krate,
        };
        format!("{name}/{file}")
    } else if let Some(at) = slashed.find("/rustc/") {
        // /rustc/<hash>/library/core/src/…
        let rest = &slashed[at + "/rustc/".len()..];
        format!("rust/{}", rest.split_once('/').map_or(rest, |(_, path)| path))
    } else if let Some(rest) = slashed.strip_prefix("/nectarlink-src/") {
        // Our own code, compiled into another of our crates.
        rest.to_owned()
    } else {
        slashed
    };
    cut(&super::redact::text(&trimmed))
}

/// Keeps `record` for this device, newest [`KEEP`] only. Never fails: a
/// record that can't be written is lost.
pub fn record(record: &CrashRecord) {
    if let Some(config) = CONFIG.get() {
        save(&config.dir, record);
    }
}

fn save(dir: &Path, record: &CrashRecord) {
    let crashes = dir.join(CRASH_DIR);
    if fs::create_dir_all(&crashes).is_err() {
        return;
    }
    let Ok(json) = serde_json::to_vec_pretty(record) else { return };
    let _ = fs::write(crashes.join(format!("{:011}-{}.json", record.at, record.sig)), json);
    let mut names: Vec<_> = fs::read_dir(&crashes)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    for old in names.iter().rev().skip(KEEP) {
        let _ = fs::remove_file(crashes.join(old));
    }
}

/// The crash records kept here, newest first.
pub fn records(dir: &Path) -> Vec<CrashRecord> {
    let mut records: Vec<CrashRecord> = fs::read_dir(dir.join(CRASH_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| fs::read(e.path()).ok())
        .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
        .collect();
    records.sort_by_key(|r| std::cmp::Reverse(r.at));
    records
}

/// Whether the run before this one crashed: it ended badly and left a
/// record from while it ran.
pub fn crashed(previous: &PreviousRun, records: &[CrashRecord]) -> Option<CrashRecord> {
    if previous.clean {
        return None;
    }
    records.iter().find(|r| r.at >= previous.started).cloned()
}

/// 12 hex digits of SHA-256 over `parts`.
pub fn signature(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part.as_bytes());
        hash.update([0]);
    }
    hash.finalize().iter().take(6).map(|b| format!("{b:02x}")).collect()
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_TEXT) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What the crash card has shown: signatures, and whether it's turned off.
#[derive(Debug, Default, Serialize, Deserialize)]
struct CardFile {
    #[serde(default)]
    shown: Vec<String>,
    #[serde(default)]
    off: bool,
}

const CARD_FILE: &str = "crash-card.json";
/// How recent a crash the card offers to report.
const CARD_DAYS: u64 = 7;

fn card_file(dir: &Path) -> CardFile {
    fs::read(dir.join(CARD_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_card_file(dir: &Path, file: &CardFile) {
    if let Ok(json) = serde_json::to_vec(file) {
        let _ = fs::write(dir.join(CARD_FILE), json);
    }
}

/// A record's kind for an exception the app caught and carried on from.
pub const CAUGHT: &str = "caught";

/// The crash the crash card should offer to report: the newest one from
/// this `version` in the last week that it hasn't shown, unless the card
/// is turned off. Once per crash per version. Never a caught exception.
pub fn for_card(dir: &Path, version: &str, now: u64) -> Option<CrashRecord> {
    let file = card_file(dir);
    if file.off {
        return None;
    }
    records(dir).into_iter().find(|r| {
        r.kind != CAUGHT
            && r.version == version
            && now.saturating_sub(r.at) < CARD_DAYS * 86_400
            && !file.shown.iter().any(|s| *s == format!("{}@{}", r.sig, r.version))
    })
}

/// The card was shown for `record` (sent, looked at, or put away): not again.
pub fn card_shown(dir: &Path, record: &CrashRecord) {
    let mut file = card_file(dir);
    let key = format!("{}@{}", record.sig, record.version);
    if !file.shown.contains(&key) {
        file.shown.push(key);
        let drop = file.shown.len().saturating_sub(50);
        file.shown.drain(..drop);
    }
    save_card_file(dir, &file);
}

/// "Don't ask about crashes": the card stays away.
pub fn card_off(dir: &Path) {
    let mut file = card_file(dir);
    file.off = true;
    save_card_file(dir, &file);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runs_end_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        // As 0.1.7 and older wrote it.
        fs::write(path.join(RUN_FILE), r#"{"version":"0.1.5","started":100,"clean":false}"#).unwrap();
        let previous = read_run(path).unwrap();
        assert!(!previous.clean && previous.ending.is_none() && previous.uptime.is_none());
        note_ending_in(path, Some(Ending::Shutdown));
        let noted = read_run(path).unwrap();
        assert_eq!((noted.ending, noted.started, noted.clean), (Some(Ending::Shutdown), 100, false));
        // Called off, then again.
        note_ending_in(path, None);
        assert_eq!(read_run(path).unwrap().ending, None);
        write_run(path, RunFile { clean: true, ending: None, ..noted });
        // It quit before the note came: that stays.
        note_ending_in(path, Some(Ending::Shutdown));
        let ended = read_run(path).unwrap();
        assert!(ended.clean && ended.started == 100 && ended.ending.is_none());
    }

    #[test]
    fn a_run_that_didnt_quit_says_why_where_it_can_be_told() {
        let gone = PreviousRun {
            version: "0.1.8".into(),
            started: 100,
            clean: false,
            ending: None,
            rebooted: Some(false),
        };
        assert_eq!(gone.unclean_code("0.1.8"), Some(Code::Ok), "Task Manager, or a crash nobody saw");
        assert_eq!(gone.unclean_code("0.1.9"), Some(Code::Update), "setup ended it");
        let unknown = PreviousRun { rebooted: None, ..gone.clone() };
        assert_eq!(unknown.unclean_code("0.1.9"), None, "0.1.7 couldn't say: not counted");
        let off = PreviousRun { rebooted: Some(true), ..gone.clone() };
        assert_eq!(off.unclean_code("0.1.8"), Some(Code::Power));
        assert_eq!(off.unclean_code("0.1.9"), Some(Code::Power), "updated only after the PC came back");
        let told = PreviousRun { ending: Some(Ending::Shutdown), ..off.clone() };
        assert_eq!(told.unclean_code("0.1.9"), Some(Code::Shutdown));
        let updating = PreviousRun { ending: Some(Ending::Update), ..gone };
        assert_eq!(updating.unclean_code("0.1.8"), Some(Code::Update));
        // What was said counts, also where the PC's time on can't be read.
        let told_only = PreviousRun { rebooted: None, ..told };
        assert_eq!(told_only.unclean_code("0.1.9"), Some(Code::Shutdown));
    }

    #[test]
    fn the_io_driver_failing_is_told_from_other_panics() {
        const TOKIO: &str = r"C:\Users\x\.cargo\registry\src\index.crates.io-1949\tokio-1.55.0\src\runtime\io\driver.rs:231:23";
        const MIO: &str = r"C:\Users\x\.cargo\registry\src\index.crates.io-1949\mio-1.2.6\src\sys\windows\selector.rs:440:9";
        let failed = "unexpected error when polling the I/O driver: Os { code: 1450, kind: Uncategorized, \
                      message: \"Insufficient system resources exist to complete the requested service.\" }";
        assert!(io_driver_failed(Some(TOKIO), failed));
        assert_eq!(os_error_code(failed), Some(1450));
        let no_buffers = failed.replace("1450", "10055");
        assert_eq!(os_error_code(&no_buffers), Some(10055));
        // The next poll of the same driver.
        let refused = "assertion failed: !self.is_polling.swap(true, Ordering::AcqRel)";
        assert!(io_driver_failed(Some(MIO), refused));
        assert_eq!(os_error_code(refused), None);
        // As a build without its machine's paths names it.
        let moved = TOKIO.replace(r"C:\Users\x\.cargo", "/.cargo");
        assert!(io_driver_failed(Some(&moved), failed));
        // Anything else stops one task at most.
        assert!(!io_driver_failed(Some("desktop/app/src/x.rs:1:1"), refused));
        assert!(!io_driver_failed(Some(MIO), "called `Option::unwrap()` on a `None` value"));
        assert!(!io_driver_failed(Some(TOKIO), "OS can't spawn worker thread: Os { code: 1450 }"));
        assert!(!io_driver_failed(None, ""));
    }

    #[test]
    fn a_restart_of_the_pc_shows_in_how_long_it_has_been_on() {
        const HOUR: u64 = 3600;
        let started = 1_795_000_000;
        // On for 5 hours then, an hour ago.
        assert!(!rebooted(started, 5 * HOUR, started + HOUR, 6 * HOUR));
        // On for less than then, or for less than the time since.
        assert!(rebooted(started, 5 * HOUR, started + HOUR, 60));
        assert!(rebooted(started, 60, started + 9 * HOUR, 2 * HOUR));
        // The clock was put right by a few minutes, or back.
        assert!(!rebooted(started, 5 * HOUR, started + HOUR + 300, 6 * HOUR));
        assert!(!rebooted(started, 5 * HOUR, started - HOUR, 6 * HOUR));
    }

    #[test]
    fn only_a_run_that_ended_badly_with_a_record_crashed() {
        let record = panic_record(Some("a.rs:1:1"), Some("boom"), None, None, "0.1.6", 150);
        let badly = PreviousRun {
            version: "0.1.6".into(),
            started: 100,
            clean: false,
            ending: None,
            rebooted: Some(false),
        };
        assert_eq!(crashed(&badly, std::slice::from_ref(&record)), Some(record.clone()));
        // Power cut or Task Manager: ended badly, nothing recorded.
        assert_eq!(crashed(&badly, &[]), None);
        // A record from an older run isn't this one's.
        let older = PreviousRun { started: 200, ..badly.clone() };
        assert_eq!(crashed(&older, std::slice::from_ref(&record)), None);
        let clean = PreviousRun { clean: true, ..badly };
        assert_eq!(crashed(&clean, &[record]), None);
    }

    #[test]
    fn formatted_panic_messages_keep_only_their_fixed_part() {
        let r = panic_record(
            Some("core/nectarlink-core/src/node.rs:10:5"),
            None,
            Some("called `Result::unwrap()` on an `Err` value: \"Mum's number 0712345678\""),
            Some("node".into()),
            "0.1.6",
            1,
        );
        assert_eq!(r.message, "called `Result::unwrap()` on an `Err` value: <details hidden>");
        assert!(!r.message.contains("0712"));
        let bare = panic_record(None, None, Some("Mum said hi"), None, "0.1.6", 1);
        assert_eq!(bare.message, "<details hidden>");
    }

    #[test]
    fn an_os_error_keeps_its_number_and_kind_only() {
        let debug = r#"unexpected error when polling the I/O driver: Os { code: 10055, kind: Uncategorized, message: "An operation on a socket could not be performed because C:\Users\Mum" }"#;
        let r = panic_record(Some("tokio/src/runtime/io/driver.rs:9:5"), None, Some(debug), None, "0.1.7", 1);
        assert_eq!(
            r.message,
            "unexpected error when polling the I/O driver: <details hidden> (os error 10055, Uncategorized)"
        );
        assert!(!r.message.contains("Mum"));
        let plain =
            panic_record(None, None, Some("bind failed: Access is denied. (os error 5)"), None, "0.1.7", 1);
        assert_eq!(plain.message, "bind failed: <details hidden> (os error 5)");
        // The same bug with another error code is still one signature.
        let other = panic_record(
            Some("tokio/src/runtime/io/driver.rs:9:5"),
            None,
            Some(
                "unexpected error when polling the I/O driver: Os { code: 10022, kind: InvalidInput, message: \"x\" }",
            ),
            None,
            "0.1.7",
            1,
        );
        assert_eq!(other.sig, r.sig);
        assert_eq!(os_error("no error here"), None);
        assert_eq!(os_error("Os { code: 12345678901234567890, kind: X }"), None, "too long to be a code");
    }

    #[test]
    fn a_thread_the_system_refused_is_told_apart() {
        assert!(out_of_threads(
            r#"failed to spawn thread: Os { code: 8, kind: OutOfMemory, message: "Not enough memory resources are available to process this command." }"#
        ));
        assert!(out_of_threads("OS can't spawn worker thread: Not enough memory resources (os error 8)"));
        assert!(!out_of_threads("bind failed: Access is denied. (os error 5)"));
        assert!(!out_of_threads(""));
    }

    #[test]
    fn a_panic_out_of_a_qt_call_says_which_function() {
        // #851: a thread that couldn't start, inside a function Qt called.
        let label = "nectarlink_desktop::bridge::app::ffi::AppController::trim_working_set";
        let r = panic_record(
            Some("/rustc/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/cxx-1.0.202/src/unwind.rs:37:9"),
            None,
            Some(&format!("panic in ffi function {label}, aborting.")),
            None,
            "0.1.7",
            1,
        );
        assert_eq!(r.message, format!("panic in ffi function {label}, aborting."));
        // cxx's own operator shims have this form too.
        let operator = "panic in ffi function <nectarlink_desktop::ffi::Size as PartialEq>::eq, aborting.";
        assert_eq!(panic_record(None, None, Some(operator), None, "0.1.7", 1).message, operator);
        // Anything that isn't a path in the code is hidden as before.
        for other in [
            "panic in ffi function Mum's phone, aborting.",
            "panic in ffi function C:\\Users\\mum\\a.txt, aborting.",
            "panic in ffi function , aborting.",
            "panic in ffi function a::b",
        ] {
            assert!(
                panic_record(None, None, Some(other), None, "0.1.7", 1).message.ends_with("<details hidden>"),
                "{other}"
            );
        }
    }

    #[test]
    fn a_value_quoted_before_the_first_colon_stays_out() {
        // A string slicing panic quotes the text before any ": ".
        let r = panic_record(
            None,
            None,
            Some(
                "byte index 5 is not a char boundary; it is inside 'é' (bytes 4..6) of `Code: 1234 from Mum`",
            ),
            None,
            "0.1.6",
            1,
        );
        assert_eq!(
            r.message,
            "byte index 5 is not a char boundary; it is inside '…' (bytes 4..6) of: <details hidden>"
        );
        assert!(!r.message.contains("Code") && !r.message.contains('é'));
    }

    #[test]
    fn the_same_bug_has_the_same_signature_across_versions_and_lines() {
        let a = panic_record(Some("core/src/node.rs:10:5"), Some("boom"), None, None, "0.1.6", 1);
        let b = panic_record(Some("core/src/node.rs:42:9"), Some("boom"), None, None, "0.1.7", 2);
        let c = panic_record(Some("core/src/store.rs:10:5"), Some("boom"), None, None, "0.1.6", 1);
        assert_eq!(a.sig, b.sig);
        assert_ne!(a.sig, c.sig);
        assert_eq!(a.sig.len(), 12);
    }

    #[test]
    fn library_locations_lose_the_build_machine_and_version() {
        assert_eq!(
            normalize_location(
                r"C:\Users\runner\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\iroh-0.95.1\src\magicsock.rs:812:9"
            ),
            "iroh/src/magicsock.rs:812:9"
        );
        assert_eq!(
            normalize_location("/rustc/abc123/library/core/src/option.rs:2033:5"),
            "rust/library/core/src/option.rs:2033:5"
        );
        assert_eq!(normalize_location(r"desktop\app\src\mirror.rs:9:1"), "desktop/app/src/mirror.rs:9:1");
    }

    /// 0.1.7 and earlier named the build machine's folders; scripts/build-paths.py
    /// rewrites them. A crash both can have must stay one signature.
    #[test]
    fn a_build_without_its_machines_paths_gives_the_same_signature() {
        let sig = |location: &str| panic_record(Some(location), Some("boom"), None, None, "0.1.8", 1).sig;
        for (before, now) in [
            (
                r"C:\Users\runneradmin\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\iroh-1.3.0\src\socket.rs:8:9",
                r"/.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\iroh-1.3.0\src\socket.rs:8:9",
            ),
            (
                "/home/runner/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/h2-0.4.19/src/lib.rs:8:9",
                "/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/h2-0.4.19/src/lib.rs:8:9",
            ),
            ("/rustc/abc123/library/core/src/option.rs:1:5", "/rustc/def456/library/core/src/option.rs:1:5"),
            (
                "core/nectarlink-core/src/node/mod.rs:3:1",
                "/nectarlink-src/core/nectarlink-core/src/node/mod.rs:3:1",
            ),
            (
                r"core\nectarlink-core\src\node\mod.rs:3:1",
                r"/nectarlink-src\core\nectarlink-core\src\node\mod.rs:3:1",
            ),
        ] {
            assert_eq!(normalize_location(before), normalize_location(now));
            assert_eq!(sig(before), sig(now), "{now}");
        }
    }

    #[test]
    fn signatures_match_the_phone_apps() {
        // android/.../diag/CrashesTest.kt checks the same value.
        assert_eq!(
            signature(&["exception", "app.nectarlink.android.Foo.bar", "java.lang.IllegalStateException"]),
            "b3af6c6e31db"
        );
    }

    #[test]
    fn only_the_newest_records_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        for at in 0..8 {
            save(dir.path(), &panic_record(Some("a.rs:1:1"), Some("boom"), None, None, "0.1.6", 1000 + at));
        }
        let kept = records(dir.path());
        assert_eq!(kept.len(), KEEP);
        assert_eq!(kept[0].at, 1007);
        assert_eq!(kept[KEEP - 1].at, 1003);
    }

    #[test]
    fn the_card_offers_each_crash_once_until_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        let now = 2_000_000_000;
        let crash = |sig: &str, version: &str, at: u64| CrashRecord {
            sig: sig.into(),
            kind: "panic".into(),
            location: "core/src/node.rs:1:1".into(),
            message: "boom".into(),
            thread: None,
            version: version.into(),
            at,
            frames: None,
            cause: None,
            build: None,
            memory: None,
        };
        fs::create_dir_all(dir.path().join(CRASH_DIR)).unwrap();
        for c in [
            crash("aaaaaaaaaaaa", "0.1.6", now - 60),
            crash("bbbbbbbbbbbb", "0.1.5", now - 30),
            crash("cccccccccccc", "0.1.6", now - 8 * 86_400),
        ] {
            fs::write(
                dir.path().join(CRASH_DIR).join(format!("{}.json", c.sig)),
                serde_json::to_vec(&c).unwrap(),
            )
            .unwrap();
        }
        let first = for_card(dir.path(), "0.1.6", now).unwrap();
        assert_eq!(first.sig, "aaaaaaaaaaaa");
        card_shown(dir.path(), &first);
        assert_eq!(for_card(dir.path(), "0.1.6", now), None);
        // The same crash in a newer version is offered again.
        fs::write(
            dir.path().join(CRASH_DIR).join("new.json"),
            serde_json::to_vec(&crash("aaaaaaaaaaaa", "0.1.7", now)).unwrap(),
        )
        .unwrap();
        assert!(for_card(dir.path(), "0.1.7", now).is_some());
        card_off(dir.path());
        assert_eq!(for_card(dir.path(), "0.1.7", now), None);
    }

    #[test]
    fn a_phone_record_keeps_its_frames_and_an_old_one_still_reads() {
        let dir = tempfile::tempdir().unwrap();
        let crashes = dir.path().join(CRASH_DIR);
        fs::create_dir_all(&crashes).unwrap();
        // As Crashes.kt writes them: 0.1.6, then 0.1.7 with the new fields.
        fs::write(
            crashes.join("00000000001-aaaaaaaaaaaa.json"),
            r#"{"sig":"aaaaaaaaaaaa","kind":"exception","location":"app.nectarlink.android.X.y","message":"java.lang.IllegalStateException","version":"0.1.6","at":1,"thread":"main"}"#,
        )
        .unwrap();
        fs::write(
            crashes.join("00000000002-aaaaaaaaaaaa.json"),
            r#"{"sig":"aaaaaaaaaaaa","kind":"exception","location":"app.nectarlink.android.X.y","message":"java.lang.IllegalStateException","version":"0.1.7","at":2,"thread":"main","frames":"app.nectarlink.android.X.y:12","cause":"android.widget.Toast.<init>:3","build":10700,"memory":"max 256 MB, total 256 MB, free 0 MB, native 88 MB, binder proxies 6012, threads 143"}"#,
        )
        .unwrap();
        let kept = records(dir.path());
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].frames.as_deref(), Some("app.nectarlink.android.X.y:12"));
        assert_eq!(kept[0].cause.as_deref(), Some("android.widget.Toast.<init>:3"));
        assert_eq!(kept[0].build, Some(10_700));
        assert_eq!(
            kept[0].memory.as_deref(),
            Some("max 256 MB, total 256 MB, free 0 MB, native 88 MB, binder proxies 6012, threads 143")
        );
        assert_eq!(
            (&kept[1].frames, &kept[1].cause, kept[1].build, &kept[1].memory),
            (&None, &None, None, &None)
        );
        // A record without them is written as before.
        let json = serde_json::to_string(&kept[1]).unwrap();
        assert!(!json.contains("frames") && !json.contains("build") && !json.contains("memory"), "{json}");
    }

    #[test]
    fn a_caught_exception_never_gets_the_crash_card() {
        let dir = tempfile::tempdir().unwrap();
        let now = 2_000_000_000;
        let caught = CrashRecord {
            sig: "dddddddddddd".into(),
            kind: CAUGHT.into(),
            location: "Platform.setClipboard < app.nectarlink.android.core.PhoneClipboard.write".into(),
            message: "java.lang.SecurityException".into(),
            thread: None,
            version: "0.1.6".into(),
            at: now - 60,
            frames: None,
            cause: None,
            build: None,
            memory: None,
        };
        fs::create_dir_all(dir.path().join(CRASH_DIR)).unwrap();
        fs::write(dir.path().join(CRASH_DIR).join("caught.json"), serde_json::to_vec(&caught).unwrap())
            .unwrap();
        assert_eq!(for_card(dir.path(), "0.1.6", now), None);
        // It's still kept, for problem reports.
        assert_eq!(records(dir.path()).len(), 1);
    }
}
