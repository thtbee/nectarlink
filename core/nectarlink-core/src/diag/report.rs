// SPDX-License-Identifier: MPL-2.0
//! A problem report: what the user says went wrong, and what this device
//! (and, when it agrees, the paired one) can tell about it, as one plain
//! text the user reads in full before it goes anywhere.
//!
//! Everything in it is either the user's own words, or comes from places
//! that are private by construction: system facts (versions, models), the
//! Doctor's check ids, [`health`] counts, [`crash`] records and the
//! [`super::ring`] log. [`Report::render`] makes the text; [`Report::issue_url`]
//! a link to a new GitHub issue with the short parts filled in, since a link
//! can't carry the log.

use std::{
    collections::HashMap,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use super::{
    crash::CrashRecord,
    health::{self, Day},
    layer, redact,
};

/// The report format's version, in its first line.
pub const SCHEMA: u32 = 1;
/// The largest report: what a GitHub issue can hold, with room to spare.
pub const MAX_BYTES: usize = 60 * 1024;
/// The longest description kept.
pub const MAX_TEXT: usize = 4000;
/// How much of the log the report takes from each device.
const MAX_LOG_BYTES: usize = 24 * 1024;
/// Repeated identical log lines within this window collapse into one line
/// with the first occurrence's timestamp and a repeat count.
const COLLAPSE_WINDOW_SECS: u64 = 10 * 60;
const REPO: &str = "https://github.com/offhive/nectarlink";
/// The longest link made: GitHub refuses ones not much longer.
const MAX_URL: usize = 6000;

/// What the problem is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Connection,
    AppWindows,
    Clipboard,
    Audio,
    Calls,
    Files,
    Notifications,
    Other,
}

impl Area {
    pub const ALL: &'static [Area] = &[
        Area::Connection,
        Area::AppWindows,
        Area::Clipboard,
        Area::Audio,
        Area::Calls,
        Area::Files,
        Area::Notifications,
        Area::Other,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Area::Connection => "connection",
            Area::AppWindows => "app-windows",
            Area::Clipboard => "clipboard",
            Area::Audio => "audio",
            Area::Calls => "calls",
            Area::Files => "files",
            Area::Notifications => "notifications",
            Area::Other => "other",
        }
    }

    /// Its name in English, as reports are read by the maintainers.
    pub fn label(self) -> &'static str {
        match self {
            Area::Connection => "Connection",
            Area::AppWindows => "Mirroring and app windows",
            Area::Clipboard => "Clipboard",
            Area::Audio => "Audio",
            Area::Calls => "Calls and messages",
            Area::Files => "Files and photos",
            Area::Notifications => "Notifications",
            Area::Other => "Something else",
        }
    }

    pub fn parse(id: &str) -> Option<Area> {
        Area::ALL.iter().copied().find(|a| a.id() == id)
    }

    /// The area a crash in `location` or a failing `feature` most likely
    /// belongs to.
    pub fn guess(location: Option<&str>, feature: Option<health::Feature>) -> Area {
        use health::Feature as F;
        if let Some(loc) = location {
            let loc = loc.to_ascii_lowercase();
            for (needle, area) in [
                ("mirror", Area::AppWindows),
                ("clipboard", Area::Clipboard),
                ("audio", Area::Audio),
                ("sound", Area::Audio),
                ("mic", Area::Audio),
                ("call", Area::Calls),
                ("sms", Area::Calls),
                ("transfer", Area::Files),
                ("photo", Area::Files),
                ("storage", Area::Files),
                ("notification", Area::Notifications),
                ("node", Area::Connection),
                ("session", Area::Connection),
                ("iroh", Area::Connection),
            ] {
                if loc.contains(needle) {
                    return area;
                }
            }
        }
        match feature {
            Some(F::Connect | F::Drop | F::Pairing) => Area::Connection,
            Some(F::Mirror | F::AppWindow) => Area::AppWindows,
            Some(F::Clipboard) => Area::Clipboard,
            Some(F::Webcam | F::Mic) => Area::Audio,
            Some(F::Files) => Area::Files,
            _ => Area::Other,
        }
    }
}

/// What a device says about itself: versions and hardware, never names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceFacts {
    /// `PC` or `Phone`.
    pub role: String,
    pub app_version: String,
    /// `stable` or `nightly`.
    pub channel: String,
    /// How it was installed: `setup`, `portable`, `apk`, `deb`...
    pub install: String,
    /// `Windows 11 26100`, `Android 16`.
    pub os: String,
    pub arch: String,
    /// The phone's maker and model, or the PC's graphics.
    pub hardware: Vec<String>,
    /// Other facts as `name: value`, all from fixed lists (power level,
    /// battery saver, permissions on or off).
    pub extra: Vec<(String, String)>,
}

/// The parts the user can leave out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    pub devices: bool,
    pub checks: bool,
    pub health: bool,
    pub crashes: bool,
    pub log: bool,
}

impl Default for Parts {
    fn default() -> Parts {
        Parts { devices: true, checks: true, health: true, crashes: true, log: true }
    }
}

/// One device's part of a report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DevicePart {
    pub facts: DeviceFacts,
    /// Doctor checks: id and `ok`, `info`, `warn` or `fail`.
    pub checks: Vec<(String, String)>,
    pub health: Vec<Day>,
    pub crashes: Vec<CrashRecord>,
    pub log: Vec<String>,
}

/// A report, before it's rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Random, so the same report sent twice is filed once.
    pub id: String,
    pub area: Area,
    /// The user's own name for the area, with [`Area::Other`].
    pub other_area: String,
    pub text: String,
    pub just_now: bool,
    pub parts: Parts,
    pub devices: Vec<DevicePart>,
    /// What couldn't be included and why: `phone_offline`, `phone_declined`...
    pub missing: Vec<String>,
    /// When it was made, in seconds since 1970.
    pub at: u64,
}

impl Report {
    pub fn new(area: Area, other_area: &str, text: &str, just_now: bool) -> Report {
        Report {
            id: random_id(),
            area,
            other_area: user_text(other_area, 60),
            text: user_text(text, MAX_TEXT),
            just_now,
            parts: Parts::default(),
            devices: Vec::new(),
            missing: Vec::new(),
            at: now(),
        }
    }

    fn area_line(&self) -> String {
        if self.area == Area::Other && !self.other_area.is_empty() {
            format!("{} ({})", self.area.label(), self.other_area)
        } else {
            self.area.label().to_owned()
        }
    }

    /// The report as it's sent, at most [`MAX_BYTES`]: the user's words
    /// first, then each device, logs last so that's what's cut if too long.
    pub fn render(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "NectarLink problem report (format {SCHEMA}, id {})", self.id);
        let _ = writeln!(out, "Area: {}", self.area_line());
        let _ = writeln!(out, "Happened just now: {}", if self.just_now { "yes" } else { "no" });
        out.push_str("\n## What happened\n\n");
        out.push_str(if self.text.is_empty() { "(nothing written)" } else { &self.text });
        out.push('\n');
        let p = self.parts;
        for device in &self.devices {
            let role = &device.facts.role;
            if p.devices {
                let f = &device.facts;
                let _ = write!(out, "\n## About the {}\n\n", role.to_ascii_lowercase());
                if !f.app_version.is_empty() {
                    let _ = writeln!(out, "- NectarLink {} ({}, {})", f.app_version, f.channel, f.install);
                }
                let _ = writeln!(out, "- {}", format!("{} {}", f.os, f.arch).trim());
                for h in &f.hardware {
                    let _ = writeln!(out, "- {h}");
                }
                for (name, value) in &f.extra {
                    let _ = writeln!(out, "- {name}: {value}");
                }
            }
            if p.checks && !device.checks.is_empty() {
                let _ = write!(out, "\n## What the {} checked\n\n", role.to_ascii_lowercase());
                for (id, outcome) in &device.checks {
                    let _ = writeln!(out, "- {id}: {outcome}");
                }
            }
            if p.health && !device.health.is_empty() {
                let _ =
                    write!(out, "\n## How features have been doing on the {}\n\n", role.to_ascii_lowercase());
                for day in device.health.iter().rev().take(7) {
                    let cells: Vec<String> = day
                        .counts
                        .iter()
                        .map(|(feature, codes)| {
                            let codes: Vec<String> =
                                codes.iter().map(|(code, n)| format!("{code} {n}")).collect();
                            format!("{feature} ({})", codes.join(", "))
                        })
                        .collect();
                    let _ = writeln!(out, "- {}: {}", day.day, cells.join("; "));
                }
            }
            if p.crashes && !device.crashes.is_empty() {
                let _ = write!(out, "\n## Crashes on the {}\n\n", role.to_ascii_lowercase());
                for c in device.crashes.iter().take(3) {
                    let build = c.build.map(|b| format!(", build {b}")).unwrap_or_default();
                    let _ = writeln!(
                        out,
                        "- {} {} at {}: {} (version {}{build}, {})",
                        c.sig,
                        c.kind,
                        c.location,
                        c.message,
                        c.version,
                        utc(c.at)
                    );
                    // Only a native crash's (the PC's, #1099): those names are
                    // checked for it, a phone's can hold anything a library put there.
                    if let Some(thread) = c.thread.as_ref().filter(|_| c.kind == "native") {
                        let _ = writeln!(out, "  - thread: {thread}");
                    }
                    if let Some(frames) = &c.frames {
                        let _ = writeln!(out, "  - frames: {frames}");
                    }
                    if let Some(cause) = &c.cause {
                        let _ = writeln!(out, "  - cause: {cause}");
                    }
                    if let Some(memory) = &c.memory {
                        let _ = writeln!(out, "  - memory: {memory}");
                    }
                }
            }
        }
        let missing: Vec<String> = self
            .missing
            .iter()
            .cloned()
            .chain(
                [
                    (!p.devices).then(|| "part_removed:devices".to_owned()),
                    (!p.checks).then(|| "part_removed:checks".to_owned()),
                    (!p.health).then(|| "part_removed:health".to_owned()),
                    (!p.crashes).then(|| "part_removed:crashes".to_owned()),
                    (!p.log).then(|| "part_removed:log".to_owned()),
                ]
                .into_iter()
                .flatten(),
            )
            .collect();
        if !missing.is_empty() {
            let _ = write!(out, "\nNot included: {}\n", missing.join(", "));
        }
        if p.log {
            let logs: Vec<_> = self.devices.iter().filter(|d| !d.log.is_empty()).collect();
            for (at, device) in logs.iter().enumerate() {
                let _ = write!(out, "\n## Recent activity log ({})\n\n", device.facts.role);
                // Its share of what's left. The newest lines matter most, so it's the
                // oldest that go when there are too many.
                let share = MAX_BYTES.saturating_sub(out.len()) / (logs.len() - at);
                let mut room = share.saturating_sub(128);
                let fits = device.log.iter().rev().take_while(|line| {
                    let had = room;
                    room = room.saturating_sub(line.len() + 1);
                    had > line.len()
                });
                let fits = fits.count();
                if fits < device.log.len() {
                    out.push_str("(the older lines didn't fit)\n");
                }
                for line in &device.log[device.log.len() - fits..] {
                    out.push_str(line);
                    out.push('\n');
                }
            }
        }
        truncate(&mut out, MAX_BYTES);
        out
    }

    /// A new GitHub issue with the area, versions and description filled
    /// in (the report form's fields). The full report doesn't fit in a link;
    /// it's pasted into the form's Report box.
    pub fn issue_url(&self) -> String {
        let versions: Vec<String> = self
            .devices
            .iter()
            .map(|d| format!("{} {} ({})", d.facts.role, d.facts.app_version, d.facts.os))
            .collect();
        let title = format!("[{}] {}", self.area.label(), first_words(&self.text, 60));
        let mut url = url::Url::parse(&format!("{REPO}/issues/new")).expect("fixed URL");
        url.query_pairs_mut()
            .append_pair("template", "app-report.yml")
            .append_pair("title", &title)
            .append_pair("area", &self.area_line())
            .append_pair("versions", &versions.join("; "))
            .append_pair("what", "");
        let room = MAX_URL.saturating_sub(url.as_str().len());
        let what = cut_encoded(self.text.trim(), room);
        let mut link = String::from(url);
        link.extend(url::form_urlencoded::byte_serialize(what.as_bytes()));
        link
    }
}

/// The log lines a report takes from `files` (newest last): with "just
/// now", everything from the last 5 minutes plus warnings and errors from
/// the last day; otherwise the newest lines. Noisy `iroh::net_report`
/// warnings are dropped and repeated identical lines within
/// [`COLLAPSE_WINDOW_SECS`] collapse into one line with a count. At most
/// [`MAX_LOG_BYTES`].
pub fn log_lines(files: &[PathBuf], just_now: bool, now_secs: u64) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    // The previous file first: it's older.
    for file in files.iter().rev() {
        if let Ok(text) = fs::read_to_string(file) {
            lines.extend(text.lines().map(str::to_owned));
        }
    }
    let keep: Vec<String> = lines
        .into_iter()
        .filter(|l| !is_dropped_report_line(l))
        .filter(|l| {
            if !just_now {
                return true;
            }
            match line_time(l) {
                Some(t) => {
                    let age = now_secs.saturating_sub(t);
                    age <= 5 * 60 || (age <= 86_400 && matches!(line_level(l), Some('W' | 'E')))
                }
                None => false,
            }
        })
        .collect();
    let collapsed = collapse_repeated(keep);
    // The newest lines that fit.
    let mut size = 0;
    let mut out: Vec<String> = collapsed
        .into_iter()
        .rev()
        .take_while(|l| {
            size += l.len() + 1;
            size <= MAX_LOG_BYTES
        })
        .collect();
    out.reverse();
    out
}

/// Splits a formatted activity-log line (`<utc> <level> <target>: <rest>`)
/// into its level letter, target, and everything after the timestamp.
fn parse_line(line: &str) -> Option<(char, &str, &str)> {
    let (_, rest) = line.split_once(' ')?;
    let (level_str, body) = rest.split_once(' ')?;
    let [b] = level_str.as_bytes() else { return None };
    if !b.is_ascii_uppercase() {
        return None;
    }
    let target = body.split_once(": ").map(|(t, _)| t).or_else(|| body.strip_suffix(':'))?;
    Some((*b as char, target, rest))
}

/// Drops non-error `iroh::net_report` lines (such as QAD-varies warnings on
/// home NATs), even when they were already written to disk by an older run.
fn is_dropped_report_line(line: &str) -> bool {
    parse_line(line).is_some_and(|(level, target, _)| layer::is_net_report(target) && level != 'E')
}

/// Collapses repeated identical lines within [`COLLAPSE_WINDOW_SECS`] into one
/// line carrying the first occurrence's timestamp and ` (repeated N times)`.
///
/// Third-party targets (`iroh::*`, `n0_*`, etc.) collapse across intervening
/// lines within the window so alternating network warnings can't crowd the
/// report. NectarLink's own targets only collapse consecutive identical
/// repeats, preserving state transitions such as connect/disconnect.
fn collapse_repeated(lines: Vec<String>) -> Vec<String> {
    struct Entry {
        line: String,
        count: usize,
    }

    let mut entries: Vec<Entry> = Vec::with_capacity(lines.len());
    // Third-party targets: key ("<level> <target>: <rest>") -> (entry index, first timestamp).
    let mut external: HashMap<String, (usize, u64)> = HashMap::new();
    // Consecutive identical repeats from our own targets: (key, first timestamp) of `entries.last()`.
    let mut last_ours: Option<(String, u64)> = None;

    for line in lines {
        let Some((_, target, key)) = parse_line(&line) else {
            last_ours = None;
            entries.push(Entry { line, count: 1 });
            continue;
        };
        let Some(time) = line_time(&line) else {
            last_ours = None;
            entries.push(Entry { line, count: 1 });
            continue;
        };

        if layer::is_ours(target) {
            if let Some((last_key, first_time)) = &last_ours
                && last_key.as_str() == key
                && time.abs_diff(*first_time) <= COLLAPSE_WINDOW_SECS
            {
                if let Some(last) = entries.last_mut() {
                    last.count += 1;
                }
                continue;
            }
            last_ours = Some((key.to_owned(), time));
            entries.push(Entry { line, count: 1 });
        } else {
            if let Some((idx, first_time)) = external.get(key)
                && time.abs_diff(*first_time) <= COLLAPSE_WINDOW_SECS
            {
                entries[*idx].count += 1;
                continue;
            }
            let idx = entries.len();
            external.insert(key.to_owned(), (idx, time));
            last_ours = None;
            entries.push(Entry { line, count: 1 });
        }
    }

    entries
        .into_iter()
        .map(|entry| {
            if entry.count > 1 {
                format!("{} (repeated {} times)", entry.line, entry.count)
            } else {
                entry.line
            }
        })
        .collect()
}

/// The time at the start of a log line (`2026-11-20T10:01:02.123456Z`).
fn line_time(line: &str) -> Option<u64> {
    let date = line.get(..10)?;
    let time = line.get(11..19)?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut t = time.split(':').map(|p| p.parse::<i64>().ok());
    let (h, min, s) = (t.next()??, t.next()??, t.next()??);
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    u64::try_from(days * 86_400 + h * 3600 + min * 60 + s).ok()
}

fn line_level(line: &str) -> Option<char> {
    line.split(' ').nth(1).and_then(|l| l.chars().next())
}

/// This device's part: its `facts` and Doctor `checks`, the health days
/// and crash records kept in `diag_dir`, and the log in `log_dir`.
pub fn local_part(
    diag_dir: &Path,
    log_dir: &Path,
    facts: DeviceFacts,
    checks: Vec<(String, String)>,
    just_now: bool,
) -> DevicePart {
    let files = [log_dir.join(super::ring::CURRENT), log_dir.join(super::ring::PREVIOUS)];
    DevicePart {
        facts,
        checks,
        health: health::days(diag_dir),
        crashes: super::crash::records(diag_dir),
        log: log_lines(&files, just_now, now()),
    }
}

/// The area a crash in the last 15 minutes, or the feature that failed most
/// today, points to: what Report a problem starts on.
pub fn guess_area(diag_dir: &Path) -> Area {
    let now = now();
    let crash = super::crash::records(diag_dir).into_iter().find(|r| now.saturating_sub(r.at) < 15 * 60);
    Area::guess(crash.as_ref().map(|r| r.location.as_str()), recent_failure(diag_dir))
}

/// The feature that failed most today, if any did.
fn recent_failure(diag_dir: &Path) -> Option<health::Feature> {
    use health::Feature;
    let today = health::days(diag_dir).pop().filter(|day| day.day == health::today())?;
    today
        .counts
        .iter()
        .filter_map(|(feature, codes)| {
            let failed: u32 = codes
                .iter()
                .filter(|(code, _)| health::Code::parse(code).is_some_and(health::Code::is_failure))
                .map(|(_, n)| n)
                .sum();
            (failed > 0).then(|| (Feature::parse(feature), failed))
        })
        .filter(|(f, _)| !matches!(f, Some(Feature::Crash | Feature::UncleanExit) | None))
        .max_by_key(|(_, n)| *n)
        .and_then(|(f, _)| f)
}

/// What the user typed, as a report keeps it: at most `max` characters,
/// tabs and line breaks kept, other control characters (which could hide
/// text) dropped, and folders and addresses treated like the log's.
pub fn user_text(text: &str, max: usize) -> String {
    let kept: String = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200b}'..='\u{200f}'))
        .take(max)
        .collect();
    // Line by line, so line breaks survive the log's own cleaning.
    kept.split('\n')
        .map(|line| redact::text(line).trim_end().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// Whether `text` looks like it has an email address or phone number in
/// it, so the user can be asked whether they mean to make it public.
pub fn looks_like_contact(text: &str) -> bool {
    let email = text.split_whitespace().any(|w| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
        w.split_once('@').is_some_and(|(user, host)| !user.is_empty() && host.contains('.'))
    });
    let mut run = 0;
    let mut phone = false;
    for c in text.chars() {
        if c.is_ascii_digit() {
            run += 1;
            if run >= 9 {
                phone = true;
            }
        } else if !matches!(c, ' ' | '-' | '(' | ')' | '.' | '+') {
            run = 0;
        }
    }
    email || phone
}

/// As much of `text` as takes at most `max` bytes in a link: a letter outside Latin takes
/// six to twelve there.
fn cut_encoded(text: &str, max: usize) -> String {
    let encoded = |c: char| {
        let mut utf8 = [0u8; 4];
        url::form_urlencoded::byte_serialize(c.encode_utf8(&mut utf8).as_bytes()).map(str::len).sum::<usize>()
    };
    let mut left = max.saturating_sub(encoded('…'));
    let mut out = String::new();
    for c in text.chars() {
        let Some(rest) = left.checked_sub(encoded(c)) else {
            out.push('…');
            break;
        };
        left = rest;
        out.push(c);
    }
    out
}

fn first_words(text: &str, max: usize) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    if line.chars().count() <= max {
        return line.to_owned();
    }
    let cut: String = line.chars().take(max).collect();
    match cut.rfind(' ') {
        Some(at) if at > max / 2 => format!("{}…", &cut[..at]),
        _ => format!("{cut}…"),
    }
}

fn truncate(text: &mut String, max: usize) {
    if text.len() > max {
        let mut at = max;
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
    }
}

fn utc(secs: u64) -> String {
    let (y, m, d) = super::layer::civil_from_days((secs / 86_400) as i64);
    let rem = secs % 86_400;
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", rem / 3600, rem % 3600 / 60)
}

fn random_id() -> String {
    let bytes: [u8; 8] = rand::random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        let mut r = Report::new(Area::Files, "", "Sending a big video fails at 90%.\nEvery time.", true);
        r.devices.push(DevicePart {
            facts: DeviceFacts {
                role: "PC".into(),
                app_version: "0.1.6".into(),
                channel: "stable".into(),
                install: "setup".into(),
                os: "Windows 11 26100".into(),
                arch: "x64".into(),
                hardware: vec!["NVIDIA GeForce RTX 3050".into()],
                extra: vec![],
            },
            checks: vec![("firewall".into(), "ok".into())],
            health: vec![],
            crashes: vec![],
            log: vec!["2026-11-20T10:01:02.000000Z W nectarlink_core::transfer: send failed".into()],
        });
        r
    }

    #[test]
    fn a_report_reads_top_to_bottom() {
        let text = report().render();
        assert!(text.starts_with("NectarLink problem report (format 1, id "), "{text}");
        assert!(text.contains("Area: Files and photos"));
        assert!(text.contains("## What happened\n\nSending a big video fails at 90%.\nEvery time."));
        assert!(text.contains("## About the pc\n\n- NectarLink 0.1.6 (stable, setup)"));
        assert!(text.contains("- firewall: ok"));
        assert!(text.contains("## Recent activity log (PC)"));
    }

    #[test]
    fn a_phone_crash_shows_its_frames_cause_and_build() {
        let mut r = report();
        let crash = |frames: Option<&str>, build: Option<u64>| CrashRecord {
            sig: "0123456789ab".into(),
            kind: "exception".into(),
            location: "app.nectarlink.android.X.y".into(),
            message: "java.lang.IllegalArgumentException".into(),
            thread: None,
            version: "0.1.7".into(),
            at: 0,
            frames: frames.map(str::to_owned),
            cause: frames
                .map(|_| "androidx.compose.ui.layout.LayoutNodeSubcompositionsState.subcompose:1499".into()),
            build,
            memory: None,
        };
        r.devices[0].crashes = vec![crash(Some("app.nectarlink.android.X.y:12"), Some(10_700))];
        let text = r.render();
        assert!(
            text.contains(
                "- 0123456789ab exception at app.nectarlink.android.X.y: java.lang.IllegalArgumentException \
                 (version 0.1.7, build 10700, 1970-01-01 00:00 UTC)\n  \
                 - frames: app.nectarlink.android.X.y:12\n  \
                 - cause: androidx.compose.ui.layout.LayoutNodeSubcompositionsState.subcompose:1499\n"
            ),
            "{text}"
        );
        // A record without them (a PC's, or a 0.1.6 phone's) reads as before,
        // and a phone's thread name stays out.
        r.devices[0].crashes =
            vec![CrashRecord { thread: Some("OkHttp https://example.com".into()), ..crash(None, None) }];
        let text = r.render();
        assert!(text.contains("(version 0.1.7, 1970-01-01 00:00 UTC)\n"), "{text}");
        assert!(!text.contains("frames:") && !text.contains("cause:"), "{text}");
        assert!(!text.contains("memory:"), "{text}");
        assert!(!text.contains("thread:") && !text.contains("OkHttp"), "{text}");
    }

    #[test]
    fn a_pc_crash_outside_rust_shows_its_thread_and_stack() {
        let mut r = report();
        r.devices[0].crashes = vec![CrashRecord {
            sig: "fb12b5e6490e".into(),
            kind: "native".into(),
            location: "nectarlink-desktop.exe+0xa1b2c".into(),
            message: "exception c0000005 (read null+0x18)".into(),
            thread: Some("QQuickPixmapReader".into()),
            version: "0.1.7".into(),
            at: 0,
            frames: Some("nectarlink-desktop.exe+0xa1b2c, Qt6Core.dll+0x2b1c0".into()),
            cause: None,
            build: None,
            memory: None,
        }];
        let text = r.render();
        assert!(
            text.contains(
                "- fb12b5e6490e native at nectarlink-desktop.exe+0xa1b2c: exception c0000005 (read null+0x18) \
                 (version 0.1.7, 1970-01-01 00:00 UTC)\n  \
                 - thread: QQuickPixmapReader\n  \
                 - frames: nectarlink-desktop.exe+0xa1b2c, Qt6Core.dll+0x2b1c0\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn a_phone_out_of_memory_crash_shows_how_its_memory_looked() {
        let mut r = report();
        r.devices[0].crashes = vec![CrashRecord {
            sig: "0123456789ab".into(),
            kind: "exception".into(),
            location: "app.nectarlink.android.X.y".into(),
            message: "java.lang.OutOfMemoryError".into(),
            thread: None,
            version: "0.1.7".into(),
            at: 0,
            frames: None,
            cause: None,
            build: None,
            memory: Some(
                "max 256 MB, total 256 MB, free 0 MB, native 88 MB, binder proxies 6012, threads 143".into(),
            ),
        }];
        let text = r.render();
        assert!(
            text.contains(
                "java.lang.OutOfMemoryError (version 0.1.7, 1970-01-01 00:00 UTC)\n  \
                 - memory: max 256 MB, total 256 MB, free 0 MB, native 88 MB, binder proxies 6012, threads 143\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn removed_parts_are_gone_and_say_so() {
        let mut r = report();
        r.parts.log = false;
        r.parts.checks = false;
        let text = r.render();
        assert!(!text.contains("send failed"));
        assert!(!text.contains("firewall"));
        assert!(text.contains("Not included: part_removed:checks, part_removed:log"));
    }

    #[test]
    fn a_report_never_grows_past_its_cap() {
        let mut r = report();
        r.devices[0].log = (0..200).map(|n| format!("{n:03} {}", "x".repeat(1000))).collect();
        let mut second = r.devices[0].clone();
        second.log.push("the moment it went wrong".into());
        r.devices.push(second);
        let text = r.render();
        assert!(text.len() <= MAX_BYTES);
        assert!(text.contains("the moment it went wrong"), "the newest lines of both logs are there");
        assert!(text.matches("\n199 x").count() == 2 && !text.contains("\n000 x"));
    }

    #[test]
    fn hidden_characters_are_dropped_from_what_the_user_types() {
        assert_eq!(user_text("ok\u{202e}evil\u{0007}\r\n second line ", 100), "okevil\n second line");
        assert_eq!(user_text("abcdef", 3), "abc");
    }

    #[test]
    fn contact_details_are_spotted() {
        assert!(looks_like_contact("mail me at alice@example.com"));
        assert!(looks_like_contact("call +44 7700 900123"));
        assert!(!looks_like_contact("version 0.1.6 on Android 16, 90% done"));
    }

    #[test]
    fn the_issue_link_is_encoded_and_short() {
        let mut r = report();
        r.text = format!("a&b=c#d {}", "long ".repeat(1000));
        let url = r.issue_url();
        assert!(url.starts_with("https://github.com/offhive/nectarlink/issues/new?template=app-report.yml&"));
        assert!(url.contains("a%26b%3Dc%23d"), "{url}");
        assert!(url.len() <= MAX_URL, "{}", url.len());
        assert!(!url.contains("send failed"));
        // Each of these takes nine bytes in a link. Every line of it counts.
        r.text = format!("पहली पंक्ति\n{}", "समस्या ".repeat(500));
        let url = r.issue_url();
        assert!(url.len() <= MAX_URL && url.len() > MAX_URL - 40, "{}", url.len());
        let what = url::Url::parse(&url).unwrap();
        let what = what.query_pairs().find(|(k, _)| k == "what").unwrap().1.into_owned();
        assert!(what.starts_with("पहली पंक्ति\nसमस्या") && what.ends_with('…'), "{what}");
    }

    #[test]
    fn areas_round_trip_and_are_guessed() {
        for a in Area::ALL {
            assert_eq!(Area::parse(a.id()), Some(*a));
        }
        assert_eq!(Area::guess(Some("desktop/app/src/mirror.rs:1:1"), None), Area::AppWindows);
        assert_eq!(Area::guess(None, Some(health::Feature::Drop)), Area::Connection);
        assert_eq!(Area::guess(None, None), Area::Other);
    }

    #[test]
    fn just_now_keeps_the_last_minutes_and_the_days_warnings() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nectarlink.log");
        let now = line_time("2026-11-20T12:00:00Z").unwrap();
        fs::write(
            &file,
            "2026-11-19T10:00:00.0Z W x: too old\n\
             2026-11-20T08:00:00.0Z I x: old info\n\
             2026-11-20T08:00:00.0Z W x: warning today\n\
             2026-11-20T11:58:00.0Z I x: just now\n",
        )
        .unwrap();
        let lines = log_lines(std::slice::from_ref(&file), true, now);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].ends_with("warning today") && lines[1].ends_with("just now"));
        assert_eq!(log_lines(&[file], false, now).len(), 4);
    }

    #[test]
    fn net_report_warnings_are_dropped_from_report_log_while_errors_stay() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nectarlink.log");
        let now = line_time("2026-12-16T22:32:00Z").unwrap();
        fs::write(
            &file,
            "2026-12-16T22:30:00.000001Z W iroh::net_report::report: IPv4 address detected by QAD varies by destination\n\
             2026-12-16T22:30:25.000002Z W iroh::net_report::report: IPv4 address detected by QAD varies by destination\n\
             2026-12-16T22:30:30.000003Z W iroh::net_report: probe failed\n\
             2026-12-16T22:30:35.000004Z E iroh::net_report::reportgen: task panicked\n\
             2026-12-16T22:31:56.808256Z I nectarlink_core::node: connected peer=a7ipusfx path=Lan\n",
        )
        .unwrap();
        for just_now in [true, false] {
            let lines = log_lines(std::slice::from_ref(&file), just_now, now);
            assert_eq!(lines.len(), 2, "just_now={just_now}: {lines:?}");
            assert!(lines[0].contains("E iroh::net_report::reportgen: task panicked"), "{lines:?}");
            assert!(lines[1].contains("I nectarlink_core::node: connected peer=a7ipusfx"), "{lines:?}");
        }
    }

    #[test]
    fn repeated_network_warnings_collapse_within_window_keeping_first_timestamp() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nectarlink.log");
        let now = line_time("2026-12-16T22:45:00Z").unwrap();
        fs::write(
            &file,
            "2026-12-16T22:21:14.222656Z W n0_dns_resolver::system_config: failed to read system DNS configuration, using fallback err=<hidden>\n\
             2026-12-16T22:22:00.100000Z W iroh::socket::transports::relay::actor: The relay is rate-limiting this endpoint\n\
             2026-12-16T22:22:03.200000Z W iroh::socket::transports::relay::actor: The relay is rate-limiting this endpoint\n\
             2026-12-16T22:26:16.647408Z W n0_dns_resolver::system_config: failed to read system DNS configuration, using fallback err=<hidden>\n\
             2026-12-16T22:27:00.300000Z W iroh::socket::transports::relay::actor: The relay is rate-limiting this endpoint\n\
             2026-12-16T22:27:01.000000Z E iroh::socket::transports::relay::actor: The relay is rate-limiting this endpoint\n\
             2026-12-16T22:35:00.400000Z W iroh::socket::transports::relay::actor: The relay is rate-limiting this endpoint\n",
        )
        .unwrap();
        let lines = log_lines(&[file], true, now);
        assert_eq!(
            lines,
            vec![
                "2026-12-16T22:21:14.222656Z W n0_dns_resolver::system_config: failed to read system DNS configuration, using fallback err=<hidden> (repeated 2 times)",
                "2026-12-16T22:22:00.100000Z W iroh::socket::transports::relay::actor: The relay is rate-limiting this endpoint (repeated 3 times)",
                "2026-12-16T22:27:01.000000Z E iroh::socket::transports::relay::actor: The relay is rate-limiting this endpoint",
                "2026-12-16T22:35:00.400000Z W iroh::socket::transports::relay::actor: The relay is rate-limiting this endpoint",
            ]
        );
    }

    #[test]
    fn our_own_crates_stay_unaffected_unless_consecutive_identical_repeats() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nectarlink.log");
        let now = line_time("2026-12-16T22:35:00Z").unwrap();
        fs::write(
            &file,
            "2026-12-16T22:31:00.000000Z I nectarlink_core::node: connected peer=a7ipusfx path=Lan\n\
             2026-12-16T22:31:10.000000Z I nectarlink_core::node: disconnected peer=a7ipusfx reason=closed\n\
             2026-12-16T22:31:20.000000Z I nectarlink_core::node: connected peer=a7ipusfx path=Lan\n\
             2026-12-16T22:31:21.000000Z I nectarlink_core::node: connected peer=coxc7ap8 path=Lan\n\
             2026-12-16T22:32:35.059419Z I nectarlink_desktop::badges: read what's waiting on a phone device=coxc7ap8\n\
             2026-12-16T22:32:35.721417Z I nectarlink_desktop::badges: read what's waiting on a phone device=coxc7ap8\n\
             2026-12-16T22:32:36.100000Z I nectarlink_desktop::badges: read what's waiting on a phone device=coxc7ap8\n",
        )
        .unwrap();
        let lines = log_lines(&[file], true, now);
        assert_eq!(
            lines,
            vec![
                "2026-12-16T22:31:00.000000Z I nectarlink_core::node: connected peer=a7ipusfx path=Lan",
                "2026-12-16T22:31:10.000000Z I nectarlink_core::node: disconnected peer=a7ipusfx reason=closed",
                "2026-12-16T22:31:20.000000Z I nectarlink_core::node: connected peer=a7ipusfx path=Lan",
                "2026-12-16T22:31:21.000000Z I nectarlink_core::node: connected peer=coxc7ap8 path=Lan",
                "2026-12-16T22:32:35.059419Z I nectarlink_desktop::badges: read what's waiting on a phone device=coxc7ap8 (repeated 3 times)",
            ]
        );
    }

    #[test]
    fn collapsed_repeats_do_not_crowd_useful_lines_out_of_report_window() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nectarlink.log");
        let now = line_time("2026-12-16T22:35:00Z").unwrap();
        let mut text = String::from(
            "2026-12-16T22:30:00.000000Z E nectarlink_core::session: app window failed to open\n",
        );
        // 300 copies of a ~200-byte warning (~60 KiB) would overflow MAX_LOG_BYTES on their own.
        for i in 0..300 {
            let min = 30 + (i / 60);
            let sec = i % 60;
            let _ = writeln!(
                text,
                "2026-12-16T22:{min:02}:{sec:02}.000000Z W iroh::socket::transports::relay::actor: The relay is rate-limiting this endpoint; outbound relay traffic is being throttled"
            );
        }
        text.push_str(
            "2026-12-16T22:34:59.000000Z I nectarlink_core::node: connected peer=a7ipusfx path=Lan\n",
        );
        fs::write(&file, text).unwrap();

        let lines = log_lines(&[file], true, now);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].contains("app window failed to open"), "{lines:?}");
        assert_eq!(
            lines[1],
            "2026-12-16T22:30:00.000000Z W iroh::socket::transports::relay::actor: The relay is rate-limiting this endpoint; outbound relay traffic is being throttled (repeated 300 times)"
        );
        assert!(lines[2].contains("connected peer=a7ipusfx"), "{lines:?}");
    }
}
