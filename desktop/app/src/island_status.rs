// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What other programs on this PC show in Nectar Island (#1506): a small
//! status each, sent over the local automation API (`POST /v1/island`) by a
//! program the user allowed. Kept in memory only, until the program takes it
//! away or its time is over. Everything in it was written by that program: it's
//! short, one line each, drawn as plain text, and never without its name.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nectarlink_actions::island;
use serde::{Deserialize, Serialize};

/// Most programs with a status at once.
const MAX_AT_ONCE: usize = 4;
/// How long a program waits between two of its statuses.
const PAUSE: Duration = Duration::from_secs(1);
const TEXT_CHARS: usize = 60;
const LABEL_CHARS: usize = 24;
const VALUE_CHARS: usize = 32;
/// The lines the opened Island has room for. The time takes one.
const MAX_LINES: usize = 3;
/// How long a status stays when the program doesn't say, and the least and most it can say.
const STAYS: u64 = 10 * 60;
const STAYS_LEAST: u64 = 5;
const STAYS_MOST: u64 = 24 * 60 * 60;
/// The furthest an end or a reset can be: a year and a day.
const FURTHEST: i64 = 366 * 24 * 60 * 60;

/// The icons a program can have, by their names in Icons.qml. None that stands for a call, a
/// notification, a warning or a lock: those are NectarLink's own to show.
pub const ICONS: [&str; 24] = [
    "alarm",
    "apps",
    "battery",
    "bolt",
    "book",
    "check",
    "code",
    "coffee",
    "dashboard",
    "desktop",
    "download",
    "file",
    "folder",
    "gamepad",
    "globe",
    "heart",
    "history",
    "home",
    "moon",
    "person",
    "refresh",
    "sparkle",
    "star",
    "terminal",
];
const DEFAULT_ICON: &str = "apps";

/// A status as a program sends it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sent {
    icon: Option<String>,
    text: String,
    value: Option<f64>,
    ends_at: Option<i64>,
    resets_at: Option<i64>,
    lines: Vec<SentLine>,
    seconds: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SentLine {
    label: String,
    value: String,
}

/// A line of the opened Island.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Line {
    label: String,
    value: String,
}

/// A status that may be shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    icon: String,
    text: String,
    /// 0 to 100.
    value: Option<u8>,
    /// When it ends or resets, in Unix seconds.
    ends_at: Option<i64>,
    resets_at: Option<i64>,
    lines: Vec<Line>,
    #[serde(skip)]
    stays: Duration,
}

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or_default()
}

/// `sent` as it can be shown, or the API's word for what's wrong with it.
pub fn check(sent: Sent, now: i64) -> Result<Status, &'static str> {
    let icon = sent.icon.unwrap_or_else(|| DEFAULT_ICON.to_owned());
    if !ICONS.contains(&icon.as_str()) {
        return Err("invalid_icon");
    }
    let text = island::text(&sent.text, TEXT_CHARS);
    if text.is_empty() {
        return Err("invalid_text");
    }
    let value = match sent.value {
        Some(value) if !(0.0..=100.0).contains(&value) => return Err("invalid_value"),
        value => value.map(|value| value.round() as u8),
    };
    let times = [sent.ends_at, sent.resets_at];
    if times.iter().all(Option::is_some)
        || times.iter().flatten().any(|at| !(0..=now + FURTHEST).contains(at))
    {
        return Err("invalid_time");
    }
    let room = MAX_LINES - times.iter().flatten().count();
    let lines: Vec<Line> = sent
        .lines
        .iter()
        .take(room + 1)
        .map(|line| Line {
            label: island::text(&line.label, LABEL_CHARS),
            value: island::text(&line.value, VALUE_CHARS),
        })
        .collect();
    if lines.len() > room || lines.iter().any(|line| line.label.is_empty() && line.value.is_empty()) {
        return Err("invalid_lines");
    }
    let stays = sent.seconds.unwrap_or(STAYS);
    if !(STAYS_LEAST..=STAYS_MOST).contains(&stays) {
        return Err("invalid_seconds");
    }
    Ok(Status {
        icon,
        text,
        value,
        ends_at: sent.ends_at,
        resets_at: sent.resets_at,
        lines,
        stays: Duration::from_secs(stays),
    })
}

/// Why a status isn't shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotShown {
    /// The program's last one was less than a second ago.
    TooOften,
    /// Other programs have all the places.
    TooMany,
}

#[derive(Debug, Serialize)]
struct Shown {
    program: String,
    /// Which time the program shows something: another one once it has taken it away.
    start: u64,
    #[serde(flatten)]
    status: Status,
    #[serde(skip)]
    until: Instant,
}

/// What's shown, the newest program first.
#[derive(Debug, Default)]
struct Board {
    shown: Vec<Shown>,
    /// When each program last changed its status. Kept when it goes, so that coming and going
    /// counts too, and only for programs the user allowed.
    changed: HashMap<String, Instant>,
    starts: u64,
}

impl Board {
    fn show(&mut self, program: &str, status: Status, now: Instant) -> Result<(), NotShown> {
        self.expire(now);
        self.changed.retain(|_, at| now.saturating_duration_since(*at) < PAUSE);
        if self.changed.contains_key(program) {
            return Err(NotShown::TooOften);
        }
        let until = now + status.stays;
        if let Some(shown) = self.shown.iter_mut().find(|s| s.program == program) {
            shown.status = status;
            shown.until = until;
        } else {
            if self.shown.len() >= MAX_AT_ONCE {
                return Err(NotShown::TooMany);
            }
            self.starts += 1;
            self.shown.insert(0, Shown { program: program.to_owned(), start: self.starts, status, until });
        }
        self.changed.insert(program.to_owned(), now);
        Ok(())
    }

    /// Whether `program` had one. Its name counts in any case, as in the list of programs.
    fn take_away(&mut self, program: &str) -> bool {
        let before = self.shown.len();
        self.shown.retain(|s| !s.program.eq_ignore_ascii_case(program));
        self.shown.len() != before
    }

    /// Takes away what's over. Whether anything was.
    fn expire(&mut self, now: Instant) -> bool {
        let before = self.shown.len();
        self.shown.retain(|s| s.until > now);
        self.shown.len() != before
    }

    /// When the next one is over.
    fn next_end(&self) -> Option<Instant> {
        self.shown.iter().map(|s| s.until).min()
    }

    fn json(&self) -> String {
        serde_json::to_string(&self.shown).unwrap_or_else(|_| "[]".to_owned())
    }
}

static BOARD: LazyLock<Mutex<Board>> = LazyLock::new(Mutex::default);

fn board() -> MutexGuard<'static, Board> {
    BOARD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What's shown now, as QML reads it (`Agents.islandStatuses`).
pub fn shown() -> String {
    board().json()
}

/// Shows `status` for `program`, which the user allowed, in the place of its last one.
pub fn show(program: &str, status: Status, now: Instant) -> Result<(), NotShown> {
    board().show(program, status, now)?;
    changed();
    Ok(())
}

/// Takes `program`'s status away, if it has one.
pub fn take_away(program: &str) {
    let gone = board().take_away(program);
    if gone {
        changed();
    }
}

/// Takes all of them away: the API is off, or paused.
pub fn clear() {
    let had = !std::mem::take(&mut board().shown).is_empty();
    if had {
        changed();
    }
}

/// Tells the Island, and sees to it that what's over goes.
fn changed() {
    #[cfg(not(test))]
    {
        crate::core_host::host().hub.changed(crate::state::Changes::AGENTS);
        watch_ends();
    }
    #[cfg(test)]
    let _ = board().next_end();
}

/// One task that waits for the next end while anything is shown, and looks again on a change.
#[cfg(not(test))]
fn watch_ends() {
    use std::sync::atomic::{AtomicBool, Ordering};

    use tokio::sync::Notify;

    static WATCHING: AtomicBool = AtomicBool::new(false);
    static AGAIN: Notify = Notify::const_new();

    AGAIN.notify_one();
    {
        // Under the board's lock, as where the task ends: it never ends with something shown.
        let board = board();
        if board.next_end().is_none() || WATCHING.swap(true, Ordering::AcqRel) {
            return;
        }
    }
    crate::core_host::spawn(async {
        loop {
            let (gone, next) = {
                let mut board = board();
                let gone = board.expire(Instant::now());
                let next = board.next_end();
                if next.is_none() {
                    WATCHING.store(false, Ordering::Release);
                }
                (gone, next)
            };
            if gone {
                crate::core_host::host().hub.changed(crate::state::Changes::AGENTS);
            }
            let Some(next) = next else { return };
            tokio::select! {
                () = tokio::time::sleep_until(next.into()) => {}
                () = AGAIN.notified() => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn checked(sent: Value) -> Result<Status, &'static str> {
        check(serde_json::from_value(sent).unwrap(), NOW)
    }

    fn status(text: &str, seconds: u64) -> Status {
        checked(json!({ "text": text, "seconds": seconds })).unwrap()
    }

    fn programs(board: &Board) -> Vec<&str> {
        board.shown.iter().map(|s| s.program.as_str()).collect()
    }

    #[test]
    fn a_status_is_short_and_plain() {
        let full = checked(json!({
            "icon": "sparkle", "text": "62%\n left\u{202E}", "value": 61.6, "resetsAt": NOW + 3600,
            "lines": [{ "label": "Session", "value": "62%" }, { "label": "Week", "value": "x".repeat(99) }],
            "unknown": true,
        }))
        .unwrap();
        assert_eq!((full.text.as_str(), full.value), ("62% left", Some(62)));
        assert_eq!(full.lines[1].value.chars().count(), VALUE_CHARS);
        let plain = status("hi", STAYS);
        assert_eq!((plain.icon.as_str(), plain.value, plain.stays.as_secs()), (DEFAULT_ICON, None, STAYS));
        assert_eq!(checked(json!({ "text": "hi" })).unwrap(), plain);
    }

    #[test]
    fn what_cant_be_shown_is_refused_with_its_reason() {
        let line = json!({ "label": "a", "value": "b" });
        for (sent, why) in [
            (json!({}), "invalid_text"),
            (json!({ "text": " \u{200B}\n" }), "invalid_text"),
            (json!({ "text": "a", "icon": "warning" }), "invalid_icon"),
            (json!({ "text": "a", "icon": "file:///c:/a.png" }), "invalid_icon"),
            (json!({ "text": "a", "value": 101 }), "invalid_value"),
            (json!({ "text": "a", "value": -1 }), "invalid_value"),
            (json!({ "text": "a", "endsAt": NOW, "resetsAt": NOW }), "invalid_time"),
            (json!({ "text": "a", "endsAt": i64::MAX }), "invalid_time"),
            (json!({ "text": "a", "lines": [line, line, line, line] }), "invalid_lines"),
            (json!({ "text": "a", "endsAt": NOW, "lines": [line, line, line] }), "invalid_lines"),
            (json!({ "text": "a", "lines": [{}] }), "invalid_lines"),
            (json!({ "text": "a", "seconds": 1 }), "invalid_seconds"),
            (json!({ "text": "a", "seconds": 999_999 }), "invalid_seconds"),
        ] {
            assert_eq!(checked(sent.clone()).unwrap_err(), why, "{sent}");
        }
        assert!(checked(json!({ "text": "a", "lines": [line, line, line] })).is_ok());
    }

    #[test]
    fn a_status_goes_when_its_time_is_over() {
        let (mut board, start) = (Board::default(), Instant::now());
        let at = |seconds| start + Duration::from_secs(seconds);
        board.show("Build", status("1 of 9", 10), at(0)).unwrap();
        board.show("Quota", status("62%", 60), at(0)).unwrap();
        assert_eq!(board.next_end(), Some(at(10)));
        assert!(!board.expire(at(9)));
        board.show("Build", status("2 of 9", 10), at(9)).unwrap();
        assert!(!board.expire(at(11)), "each one starts its time again");
        assert!(board.expire(at(19)));
        assert_eq!(programs(&board), ["Quota"]);
        assert!(board.take_away("quota") && !board.take_away("quota"));
        assert_eq!((board.next_end(), board.json().as_str()), (None, "[]"));
    }

    #[test]
    fn a_program_has_one_status_and_changes_it_once_a_second() {
        let (mut board, start) = (Board::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        board.show("Build", status("1", 60), at(0)).unwrap();
        assert_eq!(board.show("Build", status("2", 60), at(900)), Err(NotShown::TooOften));
        board.take_away("Build");
        assert_eq!(board.show("Build", status("2", 60), at(900)), Err(NotShown::TooOften));
        board.show("Build", status("3", 60), at(1_000)).unwrap();
        let first = board.shown[0].start;
        board.show("Quota", status("62%", 60), at(1_000)).unwrap();
        board.show("Build", status("4", 60), at(2_000)).unwrap();
        assert_eq!(programs(&board), ["Quota", "Build"], "a change doesn't put it in front");
        assert_eq!((board.shown[1].start, board.shown[1].status.text.as_str()), (first, "4"));
    }

    #[test]
    fn only_so_many_programs_show_something_at_once() {
        let (mut board, now) = (Board::default(), Instant::now());
        for n in 0..MAX_AT_ONCE {
            board.show(&format!("Program {n}"), status("a", 60), now).unwrap();
        }
        assert_eq!(board.show("One more", status("a", 60), now), Err(NotShown::TooMany));
        board.take_away("Program 0");
        board.show("One more", status("a", 60), now).unwrap();
    }

    #[test]
    fn the_island_gets_what_it_shows_and_every_icon_is_there() {
        let mut board = Board::default();
        let sent = json!({ "text": "62% left", "value": 62, "resetsAt": NOW,
                           "lines": [{ "label": "Week", "value": "80%" }] });
        board.show("CC Switch", checked(sent).unwrap(), Instant::now()).unwrap();
        let shown: Value = serde_json::from_str(&board.json()).unwrap();
        assert_eq!(
            shown,
            json!([{ "program": "CC Switch", "start": 1, "icon": "apps", "text": "62% left", "value": 62,
                     "endsAt": null, "resetsAt": NOW, "lines": [{ "label": "Week", "value": "80%" }] }])
        );
        let icons = include_str!("../qml/Icons.qml");
        for icon in ICONS {
            assert!(icons.contains(&format!("readonly property string {icon}: ")), "{icon}");
        }
    }
}
