// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Writes down what goes between this PC and an iPhone, byte for byte, and
//! plays it again: what a real iPhone did becomes a test ([`replay`]).
//!
//! **A recording has everything in it**: names, messages, sign-in codes. It's
//! kept in memory until someone asks for its text.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use crate::{
    Channel,
    clock::Now,
    session::{Event, Fault, Memory, Op, Session},
};

/// One line of a recording: when, and what.
#[derive(Clone, PartialEq, Eq)]
pub struct Entry {
    pub at: Duration,
    pub what: What,
}

/// Never prints a value.
impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Entry({:?})", self.at)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum What {
    Connected(bool),
    ServicesChanged,
    /// What a look at the services found.
    Found(Result<Vec<Channel>, Fault>),
    /// Something done, and how it went.
    Did(Op, Result<Vec<u8>, Fault>),
    /// Something the iPhone sent.
    Value(Channel, Vec<u8>),
}

impl std::fmt::Debug for What {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "What")
    }
}

/// The most lines kept: weeks of an ordinary iPhone.
const MOST: usize = 500_000;

/// A recording going on, in the order a [`crate::runner`] took things in.
/// Clones are the same one.
#[derive(Clone, Default)]
pub struct Recording(Arc<Mutex<Vec<Entry>>>);

impl std::fmt::Debug for Recording {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Recording({} entries)", self.len())
    }
}

impl Recording {
    pub(crate) fn add(&self, now: Now, what: What) {
        let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if entries.len() < MOST {
            entries.push(Entry { at: now.at, what });
        }
    }

    pub fn len(&self) -> usize {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The whole recording as text, one entry a line.
    pub fn text(&self) -> String {
        let entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
        entries.iter().map(|e| line(e) + "\n").collect()
    }
}

// ---- As text ----

const NAMES: [(Channel, &str); 7] = [
    (Channel::NotificationSource, "notifications"),
    (Channel::ControlPoint, "control"),
    (Channel::DataSource, "data"),
    (Channel::RemoteCommand, "remote"),
    (Channel::EntityUpdate, "entity"),
    (Channel::EntityAttribute, "attribute"),
    (Channel::BatteryLevel, "battery"),
];

fn name(channel: Channel) -> &'static str {
    NAMES.iter().find(|(c, _)| *c == channel).map_or("", |(_, n)| n)
}

fn channel(name: &str) -> Option<Channel> {
    NAMES.iter().find(|(_, n)| *n == name).map(|(c, _)| *c)
}

fn hex(bytes: &[u8]) -> String {
    // Something stands there for nothing at all, so a line's parts can be counted.
    if bytes.is_empty() { "-".into() } else { bytes.iter().map(|b| format!("{b:02x}")).collect() }
}

fn bytes(hex: &str) -> Option<Vec<u8>> {
    if hex == "-" {
        return Some(Vec::new());
    }
    if !hex.is_ascii() || !hex.len().is_multiple_of(2) {
        return None;
    }
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect()
}

fn fault_text(fault: Fault) -> String {
    match fault {
        Fault::NotAllowed => "!not-allowed".into(),
        Fault::Gone => "!gone".into(),
        Fault::Failed => "!failed".into(),
        Fault::Code(code) => format!("!{code:02x}"),
    }
}

fn result_text(result: &Result<Vec<u8>, Fault>) -> String {
    match result {
        Ok(value) => hex(value),
        Err(fault) => fault_text(*fault),
    }
}

fn result(text: &str) -> Option<Result<Vec<u8>, Fault>> {
    Some(match text.strip_prefix('!') {
        None => Ok(bytes(text)?),
        Some("not-allowed") => Err(Fault::NotAllowed),
        Some("gone") => Err(Fault::Gone),
        Some("failed") => Err(Fault::Failed),
        Some(code) => Err(Fault::Code(u8::from_str_radix(code, 16).ok()?)),
    })
}

fn line(entry: &Entry) -> String {
    let ms = entry.at.as_millis();
    match &entry.what {
        What::Connected(on) => format!("{ms} {}", if *on { "connected" } else { "gone" }),
        What::ServicesChanged => format!("{ms} services-changed"),
        What::Found(Ok(channels)) => {
            let names: Vec<&str> = channels.iter().map(|c| name(*c)).collect();
            format!("{ms} found {}", if names.is_empty() { "-".into() } else { names.join(",") })
        }
        What::Found(Err(fault)) => format!("{ms} found {}", fault_text(*fault)),
        What::Value(channel, value) => format!("{ms} value {} {}", name(*channel), hex(value)),
        What::Did(op, result) => {
            let result = result_text(result);
            match op {
                Op::Subscribe(c) => format!("{ms} listen {} {result}", name(*c)),
                Op::Unsubscribe(c) => format!("{ms} unlisten {} {result}", name(*c)),
                Op::Read(c) => format!("{ms} read {} {result}", name(*c)),
                Op::Write(c, value) => format!("{ms} write {} {} {result}", name(*c), hex(value)),
            }
        }
    }
}

fn entry(line: &str) -> Option<Entry> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    let at = Duration::from_millis(parts.first()?.parse().ok()?);
    let what = match parts[1..] {
        ["connected"] => What::Connected(true),
        ["gone"] => What::Connected(false),
        ["services-changed"] => What::ServicesChanged,
        ["found", "-"] => What::Found(Ok(Vec::new())),
        ["found", fault] if fault.starts_with('!') => What::Found(Err(result(fault)?.err()?)),
        ["found", names] => What::Found(Ok(names.split(',').map(channel).collect::<Option<_>>()?)),
        ["value", c, value] => What::Value(channel(c)?, bytes(value)?),
        ["listen", c, r] => What::Did(Op::Subscribe(channel(c)?), result(r)?),
        ["unlisten", c, r] => What::Did(Op::Unsubscribe(channel(c)?), result(r)?),
        ["read", c, r] => What::Did(Op::Read(channel(c)?), result(r)?),
        ["write", c, value, r] => What::Did(Op::Write(channel(c)?, bytes(value)?), result(r)?),
        _ => return None,
    };
    Some(Entry { at, what })
}

/// Why a recording can't be played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayError {
    /// This line isn't one of a recording (counted from 1).
    Unreadable(usize),
    /// At this line the iPhone was asked something else than it would be now.
    AskedOtherwise(usize),
}

/// What a session makes of a recording made at `start` (its clocks then).
/// What the user pressed isn't in it by itself, so those writes are passed over.
pub fn replay(text: &str, start: Now) -> Result<Vec<Event>, ReplayError> {
    let mut memory = Some(Memory::default());
    let mut session: Option<Session> = None;
    let mut events = Vec::new();
    let mut last = start;
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#')) {
        let Entry { at, what } = entry(line).ok_or(ReplayError::Unreadable(n + 1))?;
        let now = after(start, at);
        if let Some(s) = &mut session {
            pass(s, last, now);
        }
        last = now;
        match what {
            What::Connected(false) => {
                if let Some(s) = session.take() {
                    let (last, kept) = s.end();
                    events.extend(last);
                    memory = Some(kept);
                }
            }
            What::Connected(true) | What::ServicesChanged => {}
            What::Found(found) => {
                if let Ok(channels) = found {
                    session
                        .get_or_insert_with(|| Session::new(memory.take().unwrap_or_default()))
                        .found(channels);
                }
            }
            What::Value(channel, value) => {
                if let Some(s) = &mut session {
                    s.notified(now, channel, &value);
                }
            }
            What::Did(op, result) => {
                let pressed = matches!(&op, Op::Write(Channel::ControlPoint, v) if v.first() == Some(&2))
                    || matches!(op, Op::Write(Channel::RemoteCommand, _));
                if let (Some(s), false) = (&mut session, pressed) {
                    if s.next(now).as_ref() != Some(&op) {
                        return Err(ReplayError::AskedOtherwise(n + 1));
                    }
                    s.done(now, result);
                }
            }
        }
        if let Some(s) = &mut session {
            events.extend(s.events());
        }
    }
    if let Some(mut s) = session {
        // What was still due comes too.
        pass(&mut s, last, after(last, Duration::from_secs(120)));
        events.extend(s.end().0);
    }
    Ok(events)
}

/// `now`, and `more` later.
fn after(now: Now, more: Duration) -> Now {
    Now {
        at: now.at + more,
        unix_ms: now.unix_ms + more.as_millis() as i64,
        local_secs: now.local_secs + more.as_secs() as i64,
    }
}

/// Lets the time from `from` to `to` go by, each thing at its own moment.
fn pass(session: &mut Session, from: Now, to: Now) {
    // What stays due needs an answer first: it isn't waited for here.
    for _ in 0..1000 {
        let Some(due) = session.due().filter(|due| *due < to.at) else { break };
        session.tick(after(from, due.saturating_sub(from.at)));
    }
    session.tick(to);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_reads_back_as_it_was() {
        let entries = [
            What::Connected(true),
            What::Connected(false),
            What::ServicesChanged,
            What::Found(Ok(vec![Channel::NotificationSource, Channel::BatteryLevel])),
            What::Found(Ok(Vec::new())),
            What::Found(Err(Fault::Gone)),
            What::Value(Channel::DataSource, vec![0, 255, 16]),
            What::Value(Channel::DataSource, Vec::new()),
            What::Did(Op::Subscribe(Channel::DataSource), Ok(Vec::new())),
            What::Did(Op::Subscribe(Channel::NotificationSource), Err(Fault::NotAllowed)),
            What::Did(Op::Unsubscribe(Channel::NotificationSource), Err(Fault::Failed)),
            What::Did(Op::Read(Channel::BatteryLevel), Ok(vec![80])),
            What::Did(Op::Write(Channel::ControlPoint, vec![1, 0]), Err(Fault::Code(0xA2))),
        ];
        for what in entries {
            let entry_ = Entry { at: Duration::from_millis(1234), what };
            let text = line(&entry_);
            assert!(entry(&text) == Some(entry_), "{text}");
        }
        for bad in [
            "",
            "x connected",
            "1",
            "1 value data",
            "1 value data 0",
            "1 value nothing 00",
            "1 value data é0",
        ] {
            assert!(entry(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_recording_plays_the_same_again() {
        use crate::fake::{Bench, Iphone, Note, START, Song};
        let phone = Iphone::default();
        phone.how(|h| h.piece = 20);
        phone.post(Note::new("com.apple.MobileSMS", "Anna", "Hi"));
        phone.play(Some(Song {
            app: "Music".into(),
            title: "A long enough title".into(),
            ..Song::default()
        }));
        let recording = Recording::default();
        let mut bench = Bench::recorded(phone, recording.clone());
        bench.secs(20);
        bench.phone.post(Note::new("net.whatsapp.WhatsApp", "Ben", "Dinner?"));
        bench.phone.post(Note::call("com.apple.mobilephone", "Mum"));
        bench.secs(10);
        bench.phone.in_reach(false);
        bench.secs(100);
        bench.phone.in_reach(true);
        bench.secs(130);
        let events: Vec<Event> = bench
            .out()
            .into_iter()
            .filter_map(|o| if let crate::runner::Out::Event(e) = o { Some(e) } else { None })
            .collect();

        let start = Now { at: Duration::ZERO, unix_ms: START * 1000, local_secs: START };
        let text = recording.text();
        let mut again = replay(&text, start).unwrap();
        // The recording stops in the middle, where the replay hangs up.
        again.truncate(events.len());
        let kinds = |events: &[Event]| -> Vec<String> { events.iter().map(kind).collect() };
        assert_eq!(kinds(&again), kinds(&events));

        // Asked in another order, it's said where they part.
        let other = text.replacen("listen data", "read battery", 1);
        assert!(matches!(replay(&other, start), Err(ReplayError::AskedOtherwise(_))));
        assert_eq!(replay("1 nonsense", start), Err(ReplayError::Unreadable(1)));
    }

    /// An event by what it's about: a track's place in time can be off by a turn.
    fn kind(event: &Event) -> String {
        match event {
            Event::Snapshot(alerts) => format!("list of {}", alerts.len()),
            Event::Posted(alert) => format!("posted {}", alert.title),
            Event::Media(media) => format!("plays {:?}", media.as_ref().map(|m| &m.title)),
            Event::Call(call) => format!("call {} {:?}", call.name, call.stage),
            other => format!("{other:?}"),
        }
    }
}
