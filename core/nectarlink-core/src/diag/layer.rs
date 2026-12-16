// SPDX-License-Identifier: MPL-2.0
//! The `tracing` layer that writes the activity log, fail-closed.
//!
//! For each event it writes the time (UTC), the level, where it came from and
//! the message, then its fields:
//!
//! - numbers and true/false values always;
//! - text only for a field named in [`SAFE_FIELDS`], names used for codes,
//!   counts, kinds and short IDs. Any other field is written as
//!   `name=<hidden>`, so a new log line that carries a name, a message or a
//!   file can't leak it by accident;
//! - from other libraries (iroh and so on), text fields are hidden too,
//!   errors included, except an error that is (or comes from) an OS error,
//!   written as its kind and OS code (`io:AddrNotAvailable/os10049`). An
//!   error given as text (`error = %e` or `?e`) counts as one when its text
//!   carries the OS code, as `(os error 10049)` or `Os { code: 10049, .. }`.
//!
//! All text written, the message included, goes through [`redact::text`]
//! first. The message is meant to be fixed text; one that's built from
//! values is still written, minus folders and addresses.
//!
//! [`RedactedLayer`] writes the same text to a platform log (logcat), which
//! other apps and adb can read.

use std::{
    error::Error,
    fmt::{self, Write as _},
    io::Write as _,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, fmt::MakeWriter, layer::Context};

use super::{redact, ring::RingLog};

/// Fields whose text is written. Each one carries a code, a kind, a count, a
/// version or a short device ID, never something a person typed or named.
pub const SAFE_FIELDS: &[&str] = &[
    "addr",
    "backend",
    "channel",
    "code",
    "codec",
    "congestion",
    "device",
    "error",
    "feature",
    "format",
    "from",
    "hotkey",
    "kind",
    "language",
    "layout",
    "location",
    "path",
    "peer",
    "reason",
    "retry_in",
    "session",
    "sig",
    "state",
    "t",
    "trigger",
    "version",
];

/// Writes events to a [`RingLog`], dropping noisy non-error `iroh::net_report`
/// events (such as QAD address-varies warnings on home NATs) so they can't
/// crowd out activity in problem reports.
#[derive(Debug)]
pub struct RingLayer {
    ring: Arc<RingLog>,
}

impl RingLayer {
    /// The first layer made is the app's own log: what a report includes
    /// ([`super::ring::active_files`]).
    pub fn new(ring: Arc<RingLog>) -> RingLayer {
        super::ring::set_active(&ring);
        RingLayer { ring }
    }
}

impl<S: Subscriber> Layer<S> for RingLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        if is_net_report(meta.target()) && *meta.level() != Level::ERROR {
            return;
        }
        let mut line = String::with_capacity(128);
        write_time(&mut line, SystemTime::now());
        let _ = write!(line, " {} ", level_letter(*meta.level()));
        write_event(&mut line, event);
        line.push('\n');
        self.ring.append(line.as_bytes());
    }
}

/// Writes events to a platform log (logcat on Android) as the activity log
/// writes them, minus the time and level, which the platform log keeps
/// itself: the same fields hidden and the same text redacted. Other apps
/// with log access, and anyone with adb, can read a platform log.
#[derive(Debug)]
pub struct RedactedLayer<W> {
    writer: W,
}

impl<W> RedactedLayer<W> {
    /// Writes each event to a writer from `writer`, made for that event (so
    /// one that sets the log priority from the level can).
    pub fn new(writer: W) -> RedactedLayer<W> {
        RedactedLayer { writer }
    }
}

impl<S, W> Layer<S> for RedactedLayer<W>
where
    S: Subscriber,
    W: for<'a> MakeWriter<'a> + 'static,
{
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let mut line = String::with_capacity(128);
        write_event(&mut line, event);
        line.push('\n');
        // Android's writer sends the line when it's dropped; flushing it as
        // well would send it twice.
        let _ = self.writer.make_writer_for(event.metadata()).write_all(line.as_bytes());
    }
}

/// Writes `target: message fields` for `event`, with text fields hidden or
/// redacted as the module docs say.
fn write_event(line: &mut String, event: &Event<'_>) {
    let target = event.metadata().target();
    let _ = write!(line, "{target}:");
    let mut fields = Fields { ours: is_ours(target), message: None, rest: String::new() };
    event.record(&mut fields);
    if let Some(message) = fields.message {
        line.push(' ');
        line.push_str(&message);
    }
    line.push_str(&fields.rest);
}

/// Whether `target` is NectarLink's own code, whose field names follow
/// [`SAFE_FIELDS`].
pub(crate) fn is_ours(target: &str) -> bool {
    target.starts_with("nectarlink")
}

/// Whether `target` is `iroh::net_report` (or one of its submodules). Its
/// warnings (notably QAD address varying by destination on home NATs) fire
/// repeatedly and are expected rather than actionable.
pub(crate) fn is_net_report(target: &str) -> bool {
    target == "iroh::net_report" || target.starts_with("iroh::net_report::")
}

fn level_letter(level: Level) -> char {
    match level {
        Level::ERROR => 'E',
        Level::WARN => 'W',
        Level::INFO => 'I',
        Level::DEBUG => 'D',
        Level::TRACE => 'T',
    }
}

struct Fields {
    ours: bool,
    message: Option<String>,
    rest: String,
}

impl Fields {
    fn shows_text(&self, field: &Field) -> bool {
        self.ours && SAFE_FIELDS.contains(&field.name())
    }

    /// Another library's error: written only as an OS error's kind and code.
    fn their_error(&self, field: &Field) -> bool {
        !self.ours && field.name() == "error"
    }

    fn push(&mut self, field: &Field, value: &str) {
        let _ = write!(self.rest, " {}=", field.name());
        if value.is_empty() || value.contains([' ', '"', '=']) {
            let _ = write!(self.rest, "\"{}\"", value.replace('"', "'"));
        } else {
            self.rest.push_str(value);
        }
    }

    fn hidden(&mut self, field: &Field) {
        let _ = write!(self.rest, " {}=<hidden>", field.name());
    }

    fn text(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(redact::text(value));
        } else if self.shows_text(field) {
            let value = redact::text(value);
            self.push(field, &value);
        } else if self.their_error(field)
            && let Some(code) = os_error_code(value)
        {
            self.push(field, &io_summary(&std::io::Error::from_raw_os_error(code)));
        } else {
            self.hidden(field);
        }
    }
}

/// `io:Kind/osN` for an I/O error, `io:Kind` when it has no OS code.
fn io_summary(io: &std::io::Error) -> String {
    let code = io.raw_os_error().map(|c| format!("/os{c}")).unwrap_or_default();
    format!("io:{:?}{code}", io.kind())
}

/// The I/O error among `error`'s causes, if one is.
fn io_cause<'a>(error: &'a (dyn Error + 'static)) -> Option<&'a std::io::Error> {
    let mut cause = error.source();
    while let Some(e) = cause {
        if let Some(io) = e.downcast_ref::<std::io::Error>() {
            return Some(io);
        }
        cause = e.source();
    }
    None
}

/// The OS error code an error's text carries: `(os error 10049)` at the end
/// of an I/O error's Display, or `Os { code: 10049, .. }` in its Debug.
fn os_error_code(text: &str) -> Option<i32> {
    ["(os error ", "Os { code: "].iter().find_map(|marker| {
        let (_, after) = text.rsplit_once(*marker)?;
        let digits = after.split(|c: char| !c.is_ascii_digit() && c != '-').next()?;
        digits.parse().ok()
    })
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        // `%x` arrives here too, written with its Display.
        if field.name() == "message" || self.shows_text(field) || self.their_error(field) {
            self.text(field, &format!("{value:?}"));
        } else {
            self.hidden(field);
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.text(field, value);
    }

    fn record_error(&mut self, field: &Field, value: &(dyn Error + 'static)) {
        if let Some(io) = value.downcast_ref::<std::io::Error>() {
            self.push(field, &io_summary(io));
        } else if self.shows_text(field) {
            self.text(field, &value.to_string());
        } else if self.their_error(field)
            && let Some(io) = io_cause(value)
        {
            // Another library's error that comes from an I/O error: only that.
            self.push(field, &io_summary(io));
        } else {
            self.hidden(field);
        }
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.push(field, &value.to_string());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.push(field, &value.to_string());
    }

    fn record_i128(&mut self, field: &Field, value: i128) {
        self.push(field, &value.to_string());
    }

    fn record_u128(&mut self, field: &Field, value: u128) {
        self.push(field, &value.to_string());
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.push(field, &value.to_string());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.push(field, if value { "true" } else { "false" });
    }
}

/// Writes `at` as `2026-11-20T10:01:02.123456Z`.
fn write_time(out: &mut String, at: SystemTime) {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs();
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    let rem = secs % 86_400;
    let _ = write!(
        out,
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:06}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        since.subsec_micros()
    );
}

/// The date `days` after 1970-01-01 (Howard Hinnant's algorithm).
pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use std::{fs, time::Duration};

    use tracing_subscriber::prelude::*;

    use super::*;

    fn logged(f: impl FnOnce()) -> String {
        let dir = tempfile::tempdir().unwrap();
        let ring = Arc::new(RingLog::open(dir.path(), 1 << 20).unwrap());
        let subscriber = tracing_subscriber::registry().with(RingLayer::new(ring.clone()));
        tracing::subscriber::with_default(subscriber, f);
        fs::read_to_string(&ring.files()[0]).unwrap()
    }

    /// What a [`RedactedLayer`] gives the platform log.
    fn platform_logged(f: impl FnOnce()) -> String {
        #[derive(Clone, Default)]
        struct Captured(Arc<std::sync::Mutex<Vec<u8>>>);
        impl std::io::Write for Captured {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let captured = Captured::default();
        let writer = captured.clone();
        let subscriber = tracing_subscriber::registry().with(RedactedLayer::new(move || writer.clone()));
        tracing::subscriber::with_default(subscriber, f);
        String::from_utf8(captured.0.lock().unwrap().clone()).unwrap()
    }

    #[test]
    fn the_platform_log_gets_the_activity_logs_redacted_text() {
        let emit = || {
            tracing::warn!(
                target: "nectarlink_core::canary",
                title = "CANARY-NOTE Mum",
                peer = "ybndrfg8",
                count = 3,
                "posted to 203.0.113.77:53319"
            );
            tracing::warn!(target: "iroh::canary", path = "CANARY-THIRD-PARTY", "library line");
        };
        let platform = platform_logged(emit);
        for marker in ["CANARY-", "Mum", "203.0.113.77"] {
            assert!(!platform.contains(marker), "{marker} reached the platform log:\n{platform}");
        }
        assert!(platform.contains("title=<hidden>"), "{platform}");
        assert!(platform.contains("peer=ybndrfg8 count=3"), "{platform}");
        // The activity log's lines, without their time and level.
        let ring = logged(emit);
        let bodies: Vec<&str> = ring.lines().filter_map(|line| line.splitn(3, ' ').nth(2)).collect();
        assert_eq!(platform.lines().collect::<Vec<_>>(), bodies);
    }

    /// Personal details the way real code tends to log them by mistake: none
    /// may reach the file.
    #[test]
    fn canary_personal_details_never_reach_the_log() {
        let file = "/media/usb/Holiday Photos/CANARY-FILE.jpg";
        let out = logged(|| {
            let target = "nectarlink_core::canary";
            tracing::info!(target: "nectarlink_core::canary", text = "CANARY-NOTE dinner at 7", "notification posted");
            tracing::info!(target: "nectarlink_core::canary", name = "CANARY-NAME Mum", "contact synced");
            tracing::info!(target: "nectarlink_core::canary", clip = "CANARY-CLIP hunter2", "clipboard sent");
            tracing::info!(target: "nectarlink_core::canary", url = "https://CANARY-URL.example/x", "link opened");
            tracing::info!(target: "nectarlink_core::canary", number = "+447700900123", "sms sent");
            tracing::warn!(target: "nectarlink_core::canary", error = format!("can't open {file}: denied"), "send failed");
            tracing::warn!(target: "nectarlink_core::canary", "dialing 203.0.113.77:53319 for {target}");
            tracing::warn!(target: "iroh::canary", path = "CANARY-THIRD-PARTY", "library line");
        });
        for marker in ["CANARY-", "dinner", "Mum", "hunter2", "+4477", "Holiday", "203.0.113.77"] {
            assert!(!out.contains(marker), "{marker} reached the log:\n{out}");
        }
        assert_eq!(out.lines().count(), 8, "{out}");
    }

    #[test]
    fn fields_not_on_the_list_are_hidden() {
        let out = logged(|| {
            tracing::warn!(
                target: "nectarlink_core::test",
                peer = "ybndrfg8",
                title = "Mum: dinner at 7?",
                count = 3,
                ok = true,
                "notification shown"
            );
        });
        assert!(out.contains(" W nectarlink_core::test: notification shown"), "{out}");
        assert!(out.contains("peer=ybndrfg8"), "{out}");
        assert!(out.contains("title=<hidden>"), "{out}");
        assert!(out.contains("count=3 ok=true"), "{out}");
        assert!(!out.contains("Mum"), "{out}");
    }

    #[test]
    fn other_libraries_keep_only_numbers_and_io_errors() {
        let err = std::io::Error::from_raw_os_error(10049);
        let out = logged(|| {
            tracing::warn!(
                target: "swarm_discovery",
                error = &err as &(dyn Error + 'static),
                peer = "x",
                port = 5353,
                "can't join multicast"
            );
        });
        assert!(out.contains("can't join multicast"), "{out}");
        assert!(out.contains("error=io:"), "{out}");
        assert!(out.contains("/os10049"), "{out}");
        assert!(out.contains("peer=<hidden>"), "{out}");
        assert!(out.contains("port=5353"), "{out}");
    }

    #[test]
    fn other_libraries_errors_given_as_text_keep_only_the_os_error() {
        #[derive(Debug)]
        struct Wrapped(std::io::Error);
        impl fmt::Display for Wrapped {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "CANARY-WRAPPED relay handshake failed")
            }
        }
        impl Error for Wrapped {
            fn source(&self) -> Option<&(dyn Error + 'static)> {
                Some(&self.0)
            }
        }
        let shown = "CANARY-DISPLAY can't bind to bees-pc.local: refused (os error 98)";
        let io = std::io::Error::from_raw_os_error(2);
        let wrapped = Wrapped(std::io::Error::from_raw_os_error(13));
        let out = logged(|| {
            tracing::warn!(target: "iroh::net", error = %shown, "bind failed");
            tracing::warn!(target: "iroh::net", error = ?io, "open failed");
            tracing::warn!(target: "iroh::net", error = %"CANARY-PLAIN no route to bee@example.com", "dial failed");
            tracing::warn!(target: "iroh::net", error = "CANARY-STR certificate for DESKTOP-7QK2L1M", "tls failed");
            tracing::warn!(target: "iroh::net", error = &wrapped as &(dyn Error + 'static), "relay failed");
        });
        assert!(!out.contains("CANARY-"), "{out}");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 5, "{out}");
        assert!(lines[0].contains("bind failed error=io:") && lines[0].ends_with("/os98"), "{out}");
        assert!(lines[1].contains("open failed error=io:") && lines[1].ends_with("/os2"), "{out}");
        assert!(lines[2].ends_with("dial failed error=<hidden>"), "{out}");
        assert!(lines[3].ends_with("tls failed error=<hidden>"), "{out}");
        assert!(lines[4].contains("relay failed error=io:") && lines[4].ends_with("/os13"), "{out}");
    }

    #[test]
    fn our_own_errors_keep_their_redacted_text() {
        let out = logged(|| {
            tracing::warn!(target: "nectarlink_core::x", error = %"can't reach the phone: timed out", "send failed");
        });
        assert!(out.contains("error=\"can't reach the phone: timed out\""), "{out}");
    }

    #[test]
    fn addresses_in_messages_become_their_kind() {
        let out = logged(|| {
            let at = "192.168.1.169:53319";
            tracing::info!(target: "iroh::net", "found peer at {at}");
        });
        assert!(out.contains("found peer at lan-v4:53319"), "{out}");
        assert!(!out.contains("192.168"), "{out}");
    }

    #[test]
    fn one_event_is_one_line() {
        let out = logged(|| {
            tracing::error!(target: "nectarlink_core::x", error = "first\nE nectarlink: forged", "failed");
        });
        assert_eq!(out.lines().count(), 1, "{out}");
    }

    #[test]
    fn net_report_warnings_are_skipped_in_ring_log_but_errors_stay() {
        let out = logged(|| {
            tracing::warn!(
                target: "iroh::net_report::report",
                "IPv4 address detected by QAD varies by destination"
            );
            tracing::warn!(target: "iroh::net_report", "probe failed");
            tracing::info!(target: "iroh::net_report::report", "report updated");
            tracing::error!(target: "iroh::net_report::reportgen", "task panicked");
            tracing::warn!(target: "iroh::protocol", "Accepting incoming connection ended with error: timed out");
            tracing::warn!(target: "nectarlink_core::session", "heartbeat timed out");
        });
        assert!(!out.contains("QAD varies"), "{out}");
        assert!(!out.contains("probe failed"), "{out}");
        assert!(!out.contains("report updated"), "{out}");
        assert!(out.contains(" E iroh::net_report::reportgen: task panicked"), "{out}");
        assert!(out.contains(" W iroh::protocol: Accepting incoming connection"), "{out}");
        assert!(out.contains(" W nectarlink_core::session: heartbeat timed out"), "{out}");
        assert_eq!(out.lines().count(), 3, "{out}");
    }

    #[test]
    fn times_are_utc() {
        let mut s = String::new();
        write_time(&mut s, UNIX_EPOCH + Duration::from_secs(1_763_632_862) + Duration::from_micros(5));
        assert_eq!(s, "2025-11-20T10:01:02.000005Z");
        s.clear();
        write_time(&mut s, UNIX_EPOCH + Duration::from_secs(951_782_400));
        assert_eq!(s, "2000-02-29T00:00:00.000000Z");
    }
}
