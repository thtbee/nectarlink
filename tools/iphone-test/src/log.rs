// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the program saw: rows for its window, and the two files it writes
//! when it's told to. `counts` has times, app names and yes or no, nothing
//! else. Everything the iPhone said is only in `raw`, which stays on the PC.

use nectarlink_iphone_bt::{
    clock::write_date,
    runner::{Out, Status},
    session::{Alert, Call, CallStage, Event, Part},
};

/// What a row can be pressed for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum About {
    Notification(String),
    Call(u64),
}

/// One line of the window's list, the newest at the end.
#[derive(Clone, PartialEq, Eq)]
pub struct Row {
    pub time: String,
    pub app: String,
    pub title: String,
    pub words: String,
    pub about: About,
    /// What the two buttons are called; none where the iPhone offers none.
    pub yes: Option<String>,
    pub no: Option<String>,
    /// It's still on the iPhone.
    pub there: bool,
}

/// Never prints what it says.
impl std::fmt::Debug for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Row").field("app", &self.app).field("there", &self.there).finish_non_exhaustive()
    }
}

/// Everything since the program started.
#[derive(Debug, Default)]
pub struct Log {
    pub rows: Vec<Row>,
    /// Lines of `counts`.
    lines: Vec<String>,
    status: Status,
    connected: bool,
    lost_at: Option<i64>,
    pub notifications: usize,
    pub disconnections: usize,
    /// How long each way back took, in seconds away.
    away: Vec<i64>,
    phone_link: Option<bool>,
    /// Something came since the last save.
    pub unsaved: bool,
}

/// The list keeps the newest of this many.
const ROWS: usize = 5000;

impl Log {
    fn line(&mut self, at: i64, what: &str, app: &str, rest: &[(&str, &str)]) {
        let mut line = format!("{},{what},{}", pretty(at), csv(app));
        for (name, value) in rest {
            line.push_str(&format!(",{name}={value}"));
        }
        self.lines.push(line);
        self.unsaved = true;
    }

    /// Takes what came out of the bridge at `at` (this PC's wall clock in
    /// seconds). Whether the window has something new to show.
    pub fn take(&mut self, at: i64, out: Out) -> bool {
        match out {
            Out::Status(status) => self.stands(at, status),
            Out::Event(Event::Snapshot(alerts)) => {
                self.line(at, "list", "", &[("shown", &alerts.len().to_string())]);
                let kept: Vec<String> = alerts.iter().map(|a| a.key.clone()).collect();
                for row in &mut self.rows {
                    if let About::Notification(key) = &row.about {
                        row.there = kept.contains(key);
                    }
                }
                for alert in alerts {
                    self.notification(at, alert, false);
                }
            }
            Out::Event(Event::Posted(alert)) => self.notification(at, alert, true),
            Out::Event(Event::Removed(key)) => {
                let about = About::Notification(key);
                let gone = self.rows.iter_mut().rfind(|r| r.about == about && r.there);
                if let Some(row) = gone {
                    row.there = false;
                    let app = row.app.clone();
                    self.line(at, "gone", &app, &[]);
                }
            }
            Out::Event(Event::Call(call)) => self.call(at, call),
            Out::Event(Event::Battery(level)) => {
                self.line(at, "battery", "", &[("level", &level.to_string())])
            }
            Out::Event(Event::Media(media)) => {
                let playing = media.as_ref().is_some_and(|m| m.playing);
                let app = media.map(|m| m.app).unwrap_or_default();
                self.line(at, "music", &app, &[("playing", yes_no(playing))]);
                return false;
            }
            Out::Event(Event::Parts(_) | Event::Acted(..)) => return false,
        }
        true
    }

    fn stands(&mut self, at: i64, status: Status) {
        self.status = status;
        let connected = matches!(status, Status::Connected(_) | Status::NoNotifications(_));
        if connected && !self.connected {
            let away = self.lost_at.take().map(|lost| at - lost);
            self.away.extend(away);
            let away = away.map_or_else(|| "first".into(), |s| s.to_string());
            self.line(at, "connected", "", &[("seconds-away", &away)]);
        } else if !connected && self.connected {
            self.disconnections += 1;
            self.lost_at = Some(at);
            self.line(at, "not-connected", "", &[]);
        }
        self.connected = connected;
        let word = match status {
            Status::Connected(p) => match (p.notifications, p.heard) {
                (Part::On, true) => "notifications",
                (Part::On, false) => "listening",
                (Part::Blocked, _) => "not-allowed",
                _ => "looking",
            },
            Status::NoNotifications(_) => "no-notifications",
            Status::Starting => "starting",
            Status::NoBluetooth => "no-bluetooth",
            Status::BluetoothOff => "bluetooth-off",
            Status::NotPaired => "not-paired",
            Status::Away => return,
        };
        self.line(at, "state", "", &[("is", word)]);
    }

    fn notification(&mut self, at: i64, alert: Alert, new: bool) {
        let about = About::Notification(alert.key.clone());
        let words = [alert.subtitle.trim(), alert.message.trim()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let clear = alert.clears.then(|| "Clear".to_owned());
        let row = Row {
            time: pretty(at)[11..].to_owned(),
            app: alert.app_name.clone(),
            title: alert.title.clone(),
            words,
            about,
            yes: alert.positive.clone(),
            no: alert.negative.clone().or(clear),
            there: true,
        };
        if let Some(known) = self.rows.iter_mut().rfind(|r| r.about == row.about) {
            let time = known.time.clone();
            *known = Row { time, ..row };
            if !new {
                return;
            }
        } else {
            self.push(row);
        }
        if new {
            self.notifications += 1;
        }
        let what = if new { "notification" } else { "was-there" };
        let has_words = !alert.message.trim().is_empty();
        let number = has_number(&format!("{} {}", alert.title, alert.message));
        self.line(
            at,
            what,
            &alert.app_name,
            &[
                ("title", yes_no(!alert.title.trim().is_empty())),
                ("words", yes_no(has_words)),
                ("number", yes_no(number)),
                ("silent", yes_no(alert.silent)),
                ("yes-button", yes_no(alert.positive.is_some())),
                ("no-button", yes_no(alert.negative.is_some() || alert.clears)),
            ],
        );
    }

    fn call(&mut self, at: i64, call: Call) {
        let about = About::Call(call.id);
        let (what, words) = match (call.stage, call.incoming) {
            (CallStage::Ringing, _) => ("call-ringing", "is calling"),
            (CallStage::Active, true) => ("call-answered", "Call, answered"),
            (CallStage::Active, false) => ("call-outgoing", "Call"),
            (CallStage::Ended, _) => ("call-ended", "Call, over"),
        };
        let row = Row {
            time: pretty(at)[11..].to_owned(),
            app: call.app_name.clone(),
            title: call.name.clone(),
            words: words.into(),
            about,
            yes: call.answers.then(|| "Answer".into()),
            no: call.ends.then(|| if call.stage == CallStage::Active { "End" } else { "Decline" }.into()),
            there: call.stage != CallStage::Ended,
        };
        if let Some(known) = self.rows.iter_mut().rfind(|r| r.about == row.about) {
            let time = known.time.clone();
            *known = Row { time, ..row };
        } else {
            self.push(row);
        }
        self.line(
            at,
            what,
            &call.app_name,
            &[
                ("name", yes_no(!call.name.trim().is_empty())),
                ("yes-button", yes_no(call.answers)),
                ("no-button", yes_no(call.ends)),
            ],
        );
    }

    fn push(&mut self, row: Row) {
        self.rows.push(row);
        let extra = self.rows.len().saturating_sub(ROWS);
        self.rows.drain(..extra);
    }

    /// A button was pressed for a row of `app`, and whether the iPhone did it.
    pub fn pressed(&mut self, at: i64, app: &str, button: &str, done: bool) {
        self.line(at, "pressed", app, &[("button", button), ("done", yes_no(done))]);
    }

    /// Something of "Test texts" was tried.
    pub fn tried(&mut self, at: i64, (what, how): &crate::trial::Tried) {
        let how: Vec<(&str, &str)> = how.iter().map(|(name, value)| (*name, value.as_str())).collect();
        self.line(at, what, "", &how);
    }

    /// The iPhone said by itself that a text came.
    pub fn brought_news(&mut self, at: i64) {
        self.line(at, "texts-news", "", &[]);
    }

    /// Whether Phone Link runs, each time that changes.
    pub fn phone_link(&mut self, at: i64, runs: bool) {
        if self.phone_link.replace(runs) != Some(runs) {
            self.line(at, "phone-link", "", &[("runs", yes_no(runs))]);
        }
    }

    /// The state in big letters, and what to do about it.
    pub fn words(&self) -> (&'static str, &'static str) {
        match self.status {
            Status::Connected(p) => match (p.notifications, p.heard) {
                (Part::On, true) => ("Connected", "Notifications come in. You can go on with the test."),
                (Part::On, false) => (
                    "Connected",
                    "No notification came yet. Have a message sent. If nothing comes: on the iPhone, Settings › Bluetooth, the ⓘ next to this PC, Share System Notifications.",
                ),
                (Part::Blocked, _) => (
                    "Connected, but not allowed",
                    "On the iPhone: Settings › Bluetooth, the ⓘ next to this PC, turn on Share System Notifications.",
                ),
                _ => ("Connected", "Looking for the iPhone's notifications. This can take half a minute."),
            },
            Status::NoNotifications(_) => (
                "Connected, but it shows no notifications",
                "Remove the iPhone in Windows and this PC on the iPhone, then pair them again, once.",
            ),
            Status::Starting => ("Starting", ""),
            Status::NoBluetooth => ("Not connected", "This PC has no Bluetooth."),
            Status::BluetoothOff => ("Not connected", "Bluetooth is off on this PC. Turn it on."),
            Status::NotPaired => (
                "Not connected",
                "The iPhone isn't paired with this PC for notifications. Remove it in Windows and this PC on the iPhone, then pair them again.",
            ),
            Status::Away => (
                "Not connected",
                "The iPhone isn't in range, or its Bluetooth is off. It comes back by itself.",
            ),
        }
    }

    /// The `counts` file.
    pub fn counts(&self) -> String {
        let longest = self.away.iter().max().map_or_else(|| "none".into(), |s| s.to_string());
        let mut text = format!(
            "# iphone-test {} counts: times, app names, yes or no. No names, no words.\n\
             # notifications={} disconnections={} returns={} longest-away-seconds={longest}\n\
             time,what,app,details\n",
            env!("CARGO_PKG_VERSION"),
            self.notifications,
            self.disconnections,
            self.away.len(),
        );
        for line in &self.lines {
            text.push_str(line);
            text.push('\n');
        }
        text
    }
}

fn yes_no(yes: bool) -> &'static str {
    if yes { "yes" } else { "no" }
}

/// A sign-in code is four digits or more in a row; whether one can be read is
/// what the test asks, never which.
fn has_number(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_digit() && c != '-')
        .any(|run| run.bytes().filter(u8::is_ascii_digit).count() >= 4)
}

/// An app's name as one field.
fn csv(name: &str) -> String {
    name.replace(['"', ',', '\n', '\r'], " ").trim().to_owned()
}

/// `2026-12-24 10:15:00`.
pub fn pretty(at: i64) -> String {
    let d = write_date(at);
    format!("{}-{}-{} {}:{}:{}", &d[..4], &d[4..6], &d[6..8], &d[9..11], &d[11..13], &d[13..15])
}

/// What a file saved now is called: `counts-2026-12-24-1015.csv`.
pub fn file_name(what: &str, at: i64, ending: &str) -> String {
    format!("{what}-{}.{ending}", pretty(at)[..16].replace(':', "").replace(' ', "-"))
}

/// What stands on top of a raw file.
pub const RAW_HEAD: &str = "# iphone-test raw: everything the iPhone sent, names, messages and codes included.\n\
# Keep it on this PC. Never put it on the internet.\n";

#[cfg(test)]
mod tests {
    use nectarlink_iphone_bt::{
        fake::{Bench, Iphone, Note, START},
        session::Act,
    };

    use super::*;

    struct Test {
        bench: Bench,
        log: Log,
        at: i64,
    }

    impl Test {
        fn new() -> Test {
            Test { bench: Bench::with(Iphone::default()), log: Log::default(), at: START }
        }
        fn secs(&mut self, secs: u64) {
            for _ in 0..secs {
                self.bench.secs(1);
                self.at += 1;
                for out in self.bench.out() {
                    self.log.take(self.at, out);
                }
            }
        }
    }

    #[test]
    fn counts_say_what_happened_and_nothing_of_what_was_said() {
        let mut test = Test::new();
        test.secs(20);
        let phone = test.bench.phone.clone();
        phone.post(Note::new("com.apple.MobileSMS", "Secret Anna", "Your code is 482913"));
        phone.post(Note {
            positive: "Reply".into(),
            ..Note::new("net.whatsapp.WhatsApp", "Ben Secret", "Hello")
        });
        test.secs(1);
        let caller = phone.post(Note::call("com.apple.mobilephone", "Secret Mum"));
        test.secs(1);
        phone.remove(caller);
        phone.in_reach(false);
        test.secs(300);
        phone.in_reach(true);
        test.secs(130);
        let counts = test.log.counts();
        assert!(
            !counts.contains("Secret") && !counts.contains("482913") && !counts.contains("Hello"),
            "{counts}"
        );
        assert!(counts.contains(",notification,Messages,title=yes,words=yes,number=yes,"), "{counts}");
        assert!(
            counts.contains(",notification,WhatsApp,title=yes,words=yes,number=no,silent=no,yes-button=yes,")
        );
        assert!(counts.contains(",call-ringing,Phone,name=yes,yes-button=yes,no-button=yes"));
        assert!(counts.contains("notifications=2 disconnections=1 returns=1"), "{counts}");
        assert!(counts.contains("not-connected") && counts.contains("seconds-away=first"));
        assert!(test.log.unsaved);
        // What was there before counts as that, not as new.
        assert_eq!(counts.matches(",notification,").count(), 2);
    }

    #[test]
    fn rows_have_the_iphones_buttons_until_its_gone() {
        let mut test = Test::new();
        test.secs(20);
        let phone = test.bench.phone.clone();
        phone
            .post(Note { positive: "Mark as Read".into(), ..Note::new("com.apple.MobileSMS", "Anna", "Hi") });
        phone.post(Note::call("com.apple.mobilephone", "Mum"));
        test.secs(1);
        let row = |log: &Log, title: &str| log.rows.iter().find(|r| r.title == title).cloned().unwrap();
        let anna = row(&test.log, "Anna");
        assert_eq!((anna.yes.as_deref(), anna.no.as_deref()), (Some("Mark as Read"), Some("Clear")));
        let mum = row(&test.log, "Mum");
        assert_eq!((mum.yes.as_deref(), mum.no.as_deref()), (Some("Answer"), Some("Decline")));
        let About::Call(id) = mum.about else { panic!() };
        test.bench.act(Act::Call(id, nectarlink_iphone_bt::ancs::Action::Positive));
        test.secs(1);
        assert_eq!(row(&test.log, "Mum").no.as_deref(), Some("End"));
        let About::Notification(key) = anna.about else { panic!() };
        test.bench.act(Act::Clear(key));
        test.secs(1);
        assert!(!row(&test.log, "Anna").there);
        assert_eq!(test.log.rows.len(), 2, "one line each, however often it changed");
    }

    #[test]
    fn a_trial_is_a_line_for_each_thing() {
        let mut log = Log::default();
        log.tried(START, &("texts-inbox", vec![("done", "yes".into()), ("count", "3".into())]));
        log.brought_news(START);
        assert!(log.counts().contains(",texts-inbox,,done=yes,count=3\n") && log.unsaved);
        assert!(log.counts().contains(",texts-news,"));
    }

    #[test]
    fn phone_link_is_noted_when_it_changes() {
        let mut log = Log::default();
        for runs in [false, false, true, true, false] {
            log.phone_link(START, runs);
        }
        assert_eq!(log.counts().matches("phone-link").count(), 3);
    }

    #[test]
    fn times_and_names_are_written_plainly() {
        assert_eq!(pretty(START), "2026-12-24 10:00:00");
        assert_eq!(file_name("counts", START, "csv"), "counts-2026-12-24-1000.csv");
        assert_eq!(csv("Mail, \"work\""), "Mail   work");
        assert!(has_number("G-482913 is your code") && has_number("123-456") && !has_number("7 of 20"));
    }

    #[test]
    fn every_state_has_words() {
        let mut log = Log::default();
        for status in [Status::NoBluetooth, Status::BluetoothOff, Status::NotPaired, Status::Away] {
            log.take(START, Out::Status(status));
            assert_eq!(log.words().0, "Not connected");
            assert!(!log.words().1.is_empty());
        }
    }
}
