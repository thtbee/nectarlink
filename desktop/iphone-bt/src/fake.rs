// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A pretend iPhone, for tests: it answers as Apple's public formats say, and
//! can be told to misbehave. [`Bench`] runs a [`Runner`] against it on a clock
//! that only moves when told to, so an hour out of reach takes no time.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{Receiver, channel},
    },
    time::Duration,
};

use crate::{
    Channel,
    ams::{self, Command, Field},
    ancs::{self, Action, Flags, category},
    clock::{self, Now},
    radio::{Adapter, Heard, Link, OpenError, Radio, Tell},
    runner::{Msg, Out, Runner, Status},
    session::{Act, ActError, Alert, Event, Fault, Op},
};

/// A notification on the pretend iPhone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Note {
    pub app: String,
    pub title: String,
    pub subtitle: String,
    pub message: String,
    /// As ANCS writes it; empty is left out.
    pub date: String,
    pub category: u8,
    pub silent: bool,
    pub positive: String,
    pub negative: String,
}

impl Note {
    /// A message that can be cleared.
    pub fn new(app: &str, title: &str, message: &str) -> Note {
        Note {
            app: app.into(),
            title: title.into(),
            message: message.into(),
            category: 4,
            negative: "Clear".into(),
            ..Note::default()
        }
    }

    pub fn call(app: &str, who: &str) -> Note {
        Note {
            app: app.into(),
            title: who.into(),
            category: category::INCOMING_CALL,
            positive: "Answer".into(),
            negative: "Decline".into(),
            ..Note::default()
        }
    }
}

/// What the pretend iPhone plays.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Song {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub elapsed: f64,
    pub duration: f64,
}

/// How the pretend iPhone behaves.
#[derive(Debug)]
pub struct Behaviour {
    pub adapter: Adapter,
    pub bonded: bool,
    pub in_reach: bool,
    /// Its user allowed this PC the notifications.
    pub allowed: bool,
    /// Not allowed shows as silence rather than an error.
    pub refuses_silently: bool,
    /// It hides the notification service, as from a PC it isn't paired with.
    pub hides_notifications: bool,
    pub has_media: bool,
    pub has_battery: bool,
    /// The most bytes in one value: answers are cut there.
    pub piece: usize,
    /// It forgets to say that what it sends first was there before.
    pub forgets_pre_existing: bool,
    /// Every event comes this often.
    pub repeats: usize,
    /// It never answers a question.
    pub mute: bool,
}

#[derive(Default)]
struct Linked {
    tell: Option<Tell>,
    connected: bool,
    listens: BTreeSet<Channel>,
    watches: BTreeSet<[u8; 2]>,
    loaded: String,
}

struct State {
    how: Behaviour,
    notes: BTreeMap<u32, Note>,
    names: BTreeMap<String, String>,
    next_uid: u32,
    battery: u8,
    song: Option<Song>,
    commands: Vec<u8>,
    link: Linked,
    /// Everything written to it: for tests of what was asked.
    written: Vec<Op>,
    pressed: Vec<(String, Action)>,
    played: Vec<Command>,
    opened: usize,
}

/// See the module's own words. Clones are the same iPhone.
#[derive(Clone)]
pub struct Iphone(Arc<Mutex<State>>);

impl std::fmt::Debug for Iphone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Iphone")
    }
}

/// The pretend iPhone's Bluetooth address.
pub const ADDRESS: &str = "A4:83:E7:12:34:56";

impl Default for Iphone {
    fn default() -> Iphone {
        let how = Behaviour {
            adapter: Adapter::On,
            bonded: true,
            in_reach: true,
            allowed: true,
            refuses_silently: false,
            hides_notifications: false,
            has_media: true,
            has_battery: true,
            piece: 182,
            forgets_pre_existing: false,
            repeats: 1,
            mute: false,
        };
        let names = [
            ("com.apple.MobileSMS", "Messages"),
            ("com.apple.mobilephone", "Phone"),
            ("net.whatsapp.WhatsApp", "WhatsApp"),
            ("com.apple.mobilemail", "Mail"),
        ];
        Iphone(Arc::new(Mutex::new(State {
            how,
            notes: BTreeMap::new(),
            names: names.map(|(id, name)| (id.to_owned(), name.to_owned())).into(),
            next_uid: 0,
            battery: 80,
            song: None,
            commands: vec![0, 1, 2, 3, 4, 5, 6],
            link: Linked::default(),
            written: Vec::new(),
            pressed: Vec::new(),
            played: Vec::new(),
            opened: 0,
        })))
    }
}

impl Iphone {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes how it behaves.
    pub fn how(&self, change: impl FnOnce(&mut Behaviour)) {
        change(&mut self.state().how);
    }

    pub fn name_app(&self, id: &str, name: &str) {
        self.state().names.insert(id.into(), name.into());
    }

    /// Shows a notification; its number in this connection.
    pub fn post(&self, note: Note) -> u32 {
        let mut s = self.state();
        s.next_uid += 1;
        let uid = s.next_uid;
        s.notes.insert(uid, note);
        s.say(0, uid, false);
        uid
    }

    /// Changes what a notification says.
    pub fn change(&self, uid: u32, change: impl FnOnce(&mut Note)) {
        let mut s = self.state();
        if let Some(note) = s.notes.get_mut(&uid) {
            change(note);
            s.say(1, uid, false);
        }
    }

    /// Takes a notification away, as its user does.
    pub fn remove(&self, uid: u32) {
        self.state().remove(uid);
    }

    /// The number a notification has now: another one after every connection.
    pub fn uid_of(&self, title: &str) -> Option<u32> {
        self.state().notes.iter().find(|(_, n)| n.title == title).map(|(uid, _)| *uid)
    }

    pub fn titles(&self) -> Vec<String> {
        self.state().notes.values().map(|n| n.title.clone()).collect()
    }

    pub fn set_battery(&self, level: u8) {
        let mut s = self.state();
        s.battery = level;
        s.value(Channel::BatteryLevel, vec![level]);
    }

    pub fn play(&self, song: Option<Song>) {
        let mut s = self.state();
        s.song = song;
        s.say_song();
    }

    /// Which commands its player takes, by Apple's numbers.
    pub fn takes(&self, commands: &[u8]) {
        let mut s = self.state();
        s.commands = commands.to_vec();
        s.value(Channel::RemoteCommand, commands.to_vec());
    }

    /// It walks out of reach, or comes back.
    pub fn in_reach(&self, on: bool) {
        let mut s = self.state();
        s.how.in_reach = on;
        s.connect(on);
    }

    /// Its user taps Allow, or turns it off.
    pub fn allow(&self, on: bool) {
        self.state().how.allowed = on;
    }

    /// Sends `value` whatever it is.
    pub fn send_raw(&self, channel: Channel, value: &[u8]) {
        self.state().value(channel, value.to_vec());
    }

    pub fn services_changed(&self) {
        let s = self.state();
        if let Some(tell) = &s.link.tell {
            tell(Heard::ServicesChanged);
        }
    }

    pub fn is_connected(&self) -> bool {
        self.state().link.connected
    }

    /// The notifications' titles whose action was run, and which.
    pub fn pressed(&self) -> Vec<(String, Action)> {
        self.state().pressed.clone()
    }

    pub fn played(&self) -> Vec<Command> {
        self.state().played.clone()
    }

    pub fn written(&self) -> Vec<Op> {
        self.state().written.clone()
    }

    /// How often a link to it was opened.
    pub fn opened(&self) -> usize {
        self.state().opened
    }

    pub fn radio(&self) -> FakeRadio {
        FakeRadio(self.clone())
    }
}

impl State {
    fn value(&self, channel: Channel, value: Vec<u8>) {
        if self.link.connected
            && self.link.listens.contains(&channel)
            && let Some(tell) = &self.link.tell
        {
            tell(Heard::Value(channel, value));
        }
    }

    fn connect(&mut self, on: bool) {
        let on = on && self.how.in_reach && self.how.bonded && self.how.adapter == Adapter::On;
        if self.link.connected == on || self.link.tell.is_none() {
            return;
        }
        self.link.connected = on;
        self.link.listens.clear();
        self.link.watches.clear();
        if on {
            // New numbers for everything, as in every new session.
            let notes = std::mem::take(&mut self.notes);
            for note in notes.into_values() {
                self.next_uid += 1;
                self.notes.insert(self.next_uid, note);
            }
        }
        if let Some(tell) = &self.link.tell {
            tell(Heard::Connected(on));
        }
    }

    fn say(&self, event: u8, uid: u32, was_there: bool) {
        let note = self.notes.get(&uid);
        let mut flags = 0;
        if let Some(note) = note {
            if note.silent {
                flags |= Flags::SILENT;
            }
            if !note.positive.is_empty() {
                flags |= Flags::POSITIVE_ACTION;
            }
            if !note.negative.is_empty() {
                flags |= Flags::NEGATIVE_ACTION;
            }
        }
        if was_there && !self.how.forgets_pre_existing {
            flags |= Flags::PRE_EXISTING;
        }
        let mut value = vec![event, flags, note.map_or(0, |n| n.category), 1];
        value.extend(uid.to_le_bytes());
        if self.how.allowed {
            for _ in 0..self.how.repeats {
                self.value(Channel::NotificationSource, value.clone());
            }
        }
    }

    fn remove(&mut self, uid: u32) {
        if self.notes.contains_key(&uid) {
            self.say(2, uid, false);
            self.notes.remove(&uid);
        }
    }

    fn answer(&self, bytes: &[u8]) {
        if !self.how.mute {
            for piece in bytes.chunks(self.how.piece.max(1)) {
                self.value(Channel::DataSource, piece.to_vec());
            }
        }
    }

    fn field(&self, field: Field) -> String {
        let Some(song) = &self.song else { return String::new() };
        match field {
            Field::App => song.app.clone(),
            Field::Playback => {
                format!(
                    "{},{:.1},{:.3}",
                    u8::from(song.playing),
                    f64::from(u8::from(song.playing)),
                    song.elapsed
                )
            }
            Field::Volume => "0.5".into(),
            Field::Artist => song.artist.clone(),
            Field::Album => song.album.clone(),
            Field::Title => song.title.clone(),
            Field::Duration => format!("{:.3}", song.duration),
        }
    }

    fn say_field(&self, field: Field) {
        let ids = field.ids();
        if !self.link.watches.contains(&ids) {
            return;
        }
        let value = self.field(field);
        let room = self.how.piece.max(4) - 3;
        let truncated = value.len() > room;
        let mut out = vec![ids[0], ids[1], u8::from(truncated)];
        out.extend(value.as_bytes().iter().take(room));
        self.value(Channel::EntityUpdate, out);
    }

    fn say_song(&self) {
        for field in FIELDS {
            self.say_field(field);
        }
    }

    fn control(&mut self, command: &[u8]) -> Result<(), Fault> {
        let uid_at = |b: &[u8]| Some(u32::from_le_bytes(b.get(..4)?.try_into().ok()?));
        let invalid = Err(Fault::Code(ancs::error::INVALID_COMMAND));
        match command {
            [0, rest @ ..] => {
                let Some(uid) = uid_at(rest) else { return invalid };
                let Some(note) = self.notes.get(&uid) else {
                    return Err(Fault::Code(ancs::error::INVALID_PARAMETER));
                };
                let mut answer = vec![0];
                answer.extend(uid.to_le_bytes());
                let mut asks = &rest[4..];
                while let [id, more @ ..] = asks {
                    let (value, limited) = match id {
                        0 => (&note.app, false),
                        1 => (&note.title, true),
                        2 => (&note.subtitle, true),
                        3 => (&note.message, true),
                        5 => (&note.date, false),
                        6 => (&note.positive, false),
                        7 => (&note.negative, false),
                        _ => return invalid,
                    };
                    let mut value = value.as_bytes();
                    asks = more;
                    if limited {
                        let [a, b, more @ ..] = asks else { return invalid };
                        value = &value[..value.len().min(usize::from(u16::from_le_bytes([*a, *b])))];
                        asks = more;
                    }
                    answer.push(*id);
                    answer.extend((value.len() as u16).to_le_bytes());
                    answer.extend(value);
                }
                self.answer(&answer);
                Ok(())
            }
            [1, rest @ ..] => {
                let Some(end) = rest.iter().position(|b| *b == 0) else { return invalid };
                let app = String::from_utf8_lossy(&rest[..end]).into_owned();
                if rest[end + 1..] != [0] {
                    return invalid;
                }
                let Some(name) = self.names.get(&app) else {
                    return Err(Fault::Code(ancs::error::INVALID_PARAMETER));
                };
                let mut answer = vec![1];
                answer.extend(&rest[..=end]);
                answer.push(0);
                answer.extend((name.len() as u16).to_le_bytes());
                answer.extend(name.as_bytes());
                self.answer(&answer);
                Ok(())
            }
            [2, rest @ ..] => {
                let Some(uid) = uid_at(rest) else { return invalid };
                let action = match rest.get(4..) {
                    Some([0]) => Action::Positive,
                    Some([1]) => Action::Negative,
                    _ => return invalid,
                };
                let Some(note) = self.notes.get(&uid).cloned() else {
                    return Err(Fault::Code(ancs::error::INVALID_PARAMETER));
                };
                self.pressed.push((note.title.clone(), action));
                match (note.category, action) {
                    (category::INCOMING_CALL, Action::Positive) => {
                        self.remove(uid);
                        self.next_uid += 1;
                        let active = Note {
                            category: category::ACTIVE_CALL,
                            positive: String::new(),
                            negative: "End".into(),
                            ..note
                        };
                        let uid = self.next_uid;
                        self.notes.insert(uid, active);
                        self.say(0, uid, false);
                    }
                    (_, Action::Negative) => self.remove(uid),
                    (_, Action::Positive) => {}
                }
                Ok(())
            }
            _ => Err(Fault::Code(ancs::error::UNKNOWN_COMMAND)),
        }
    }

    fn run(&mut self, op: &Op) -> Result<Vec<u8>, Fault> {
        if !self.link.connected {
            return Err(Fault::Gone);
        }
        self.written.push(op.clone());
        match op {
            Op::Subscribe(channel) => {
                let notifications = channel.service() == crate::Service::Notifications;
                if notifications && !self.how.allowed && !self.how.refuses_silently {
                    return Err(Fault::from_att(0x08));
                }
                self.link.listens.insert(*channel);
                match channel {
                    Channel::NotificationSource if self.how.allowed => {
                        for uid in self.notes.keys() {
                            self.say(0, *uid, true);
                        }
                    }
                    // Listening before Allow stays silent for good.
                    Channel::NotificationSource => {
                        self.link.listens.remove(channel);
                    }
                    Channel::RemoteCommand if self.song.is_some() => {
                        self.value(Channel::RemoteCommand, self.commands.clone());
                    }
                    _ => {}
                }
                Ok(Vec::new())
            }
            Op::Unsubscribe(channel) => {
                self.link.listens.remove(channel);
                Ok(Vec::new())
            }
            Op::Write(Channel::ControlPoint, command) => self.control(command).map(|()| Vec::new()),
            Op::Write(Channel::EntityUpdate, watch) => {
                if !self.link.listens.contains(&Channel::EntityUpdate) {
                    return Err(Fault::Code(ams::error::INVALID_STATE));
                }
                let [entity, attributes @ ..] = watch.as_slice() else {
                    return Err(Fault::Code(ams::error::INVALID_COMMAND));
                };
                for attribute in attributes {
                    self.link.watches.insert([*entity, *attribute]);
                }
                for field in FIELDS.into_iter().filter(|f| f.ids()[0] == *entity) {
                    self.say_field(field);
                }
                Ok(Vec::new())
            }
            Op::Write(Channel::EntityAttribute, ids) => {
                let field = FIELDS.into_iter().find(|f| f.ids().as_slice() == ids.as_slice());
                let Some(field) = field else { return Err(Fault::Code(ams::error::INVALID_COMMAND)) };
                self.link.loaded = self.field(field);
                Ok(Vec::new())
            }
            Op::Write(Channel::RemoteCommand, command) => {
                let [id] = command.as_slice() else { return Err(Fault::Failed) };
                if !self.commands.contains(id) {
                    return Err(Fault::Failed);
                }
                self.played.extend(ams::commands(command));
                if let Some(song) = &mut self.song {
                    song.playing = match id {
                        0 => true,
                        1 => false,
                        2 => !song.playing,
                        _ => song.playing,
                    };
                }
                self.say_song();
                Ok(Vec::new())
            }
            Op::Read(Channel::EntityAttribute) => Ok(self.link.loaded.clone().into_bytes()),
            Op::Read(Channel::BatteryLevel) => Ok(vec![self.battery]),
            Op::Write(..) | Op::Read(_) => Err(Fault::from_att(0x06)),
        }
    }
}

const FIELDS: [Field; 7] =
    [Field::App, Field::Playback, Field::Volume, Field::Artist, Field::Album, Field::Title, Field::Duration];

/// The Bluetooth of a PC with the pretend iPhone near it.
#[derive(Debug, Clone)]
pub struct FakeRadio(Iphone);

impl Radio for FakeRadio {
    fn adapter(&mut self) -> Adapter {
        self.0.state().how.adapter
    }

    fn open(&mut self, address: &str, tell: Tell) -> Result<Box<dyn Link>, OpenError> {
        let mut s = self.0.state();
        if !s.how.bonded || address != ADDRESS {
            return Err(OpenError::NotPaired);
        }
        s.opened += 1;
        s.link = Linked { tell: Some(tell), ..Linked::default() };
        Ok(Box::new(FakeLink(self.0.clone())))
    }
}

struct FakeLink(Iphone);

impl Link for FakeLink {
    fn is_connected(&self) -> bool {
        self.0.state().link.connected
    }

    fn reach(&mut self) {
        self.0.state().connect(true);
    }

    fn look(&mut self, _fresh: bool) -> Result<Vec<Channel>, Fault> {
        let mut s = self.0.state();
        if !s.link.connected {
            return Err(Fault::Gone);
        }
        s.link.listens.clear();
        s.link.watches.clear();
        Ok(Channel::ALL
            .into_iter()
            .filter(|c| match c.service() {
                crate::Service::Notifications => !s.how.hides_notifications,
                crate::Service::Media => s.how.has_media,
                crate::Service::Battery => s.how.has_battery,
            })
            .collect())
    }

    fn run(&mut self, op: &Op) -> Result<Vec<u8>, Fault> {
        self.0.state().run(op)
    }
}

impl Drop for FakeLink {
    fn drop(&mut self) {
        let mut s = self.0.state();
        s.link.connected = false;
        s.link.tell = None;
    }
}

/// 24 December 2026, 10:00 in UTC, in Unix seconds.
pub const START: i64 = 1_798_106_400;

/// A PC and the pretend iPhone, on a clock of their own.
pub struct Bench {
    pub phone: Iphone,
    runner: Runner<FakeRadio>,
    inbox: Receiver<Msg>,
    out: Arc<Mutex<Vec<Out>>>,
    at: Arc<Mutex<Duration>>,
}

impl std::fmt::Debug for Bench {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bench").field("runner", &self.runner).finish_non_exhaustive()
    }
}

impl Default for Bench {
    fn default() -> Bench {
        Bench::with(Iphone::default())
    }
}

impl Bench {
    pub fn with(phone: Iphone) -> Bench {
        Bench::recorded(phone, crate::record::Recording::default())
    }

    /// Like [`Bench::with`], with everything written down.
    pub fn recorded(phone: Iphone, recording: crate::record::Recording) -> Bench {
        let (messages, inbox) = channel();
        let out: Arc<Mutex<Vec<Out>>> = Arc::default();
        let at: Arc<Mutex<Duration>> = Arc::default();
        let (sink, clock) = (out.clone(), at.clone());
        let clock = Box::new(move || Bench::now(*clock.lock().unwrap_or_else(|e| e.into_inner())));
        let runner = Runner::new(phone.radio(), ADDRESS, clock, messages, move |o| {
            sink.lock().unwrap_or_else(|e| e.into_inner()).push(o);
        })
        .recorded(recording);
        Bench { phone, runner, inbox, out, at }
    }

    fn now(at: Duration) -> Now {
        let secs = START + at.as_secs() as i64;
        Now { at, unix_ms: START * 1000 + at.as_millis() as i64, local_secs: secs }
    }

    /// The date the iPhone writes now, `ago` seconds back.
    pub fn date(&self, ago: i64) -> String {
        clock::write_date(Bench::now(self.time()).local_secs - ago)
    }

    fn time(&self) -> Duration {
        *self.at.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Lets `time` go by, with everything that happens in it.
    pub fn run(&mut self, time: Duration) {
        let end = self.time() + time;
        loop {
            // A message takes no time here.
            while let Ok(message) = self.inbox.try_recv() {
                self.runner.step(Some(message));
            }
            let wait = self.runner.wait();
            let next = self.time() + wait;
            if next > end {
                break;
            }
            *self.at.lock().unwrap_or_else(|e| e.into_inner()) = next;
            self.runner.step(None);
        }
        *self.at.lock().unwrap_or_else(|e| e.into_inner()) = end;
    }

    pub fn secs(&mut self, secs: u64) {
        self.run(Duration::from_secs(secs));
    }

    /// The PC sleeps for so long: nothing here runs meanwhile.
    pub fn sleep(&mut self, time: Duration) {
        *self.at.lock().unwrap_or_else(|e| e.into_inner()) += time;
        self.runner.step(None);
    }

    pub fn step(&mut self, message: Msg) {
        self.runner.step(Some(message));
    }

    /// Does `act` and says how it went, once half a second went by.
    pub fn act(&mut self, act: Act) -> Option<Result<(), ActError>> {
        let result = Arc::new(Mutex::new(None));
        let sink = result.clone();
        self.runner.step(Some(Msg::Act(
            act,
            Box::new(move |r| *sink.lock().unwrap_or_else(|e| e.into_inner()) = Some(r)),
        )));
        self.run(Duration::from_millis(500));
        *result.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Everything that came out since the last call.
    pub fn out(&mut self) -> Vec<Out> {
        std::mem::take(&mut *self.out.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// The events since the last call, without the statuses.
    pub fn events(&mut self) -> Vec<Event> {
        self.out()
            .into_iter()
            .filter_map(|o| if let Out::Event(e) = o { Some(e) } else { None })
            .filter(|e| !matches!(e, Event::Parts(_)))
            .collect()
    }

    /// The statuses since the last call.
    pub fn statuses(&mut self) -> Vec<Status> {
        self.out().into_iter().filter_map(|o| if let Out::Status(s) = o { Some(s) } else { None }).collect()
    }
}

/// The titles of the new notifications among `events`.
pub fn posted(events: &[Event]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| if let Event::Posted(a) = e { Some(a.title.as_str()) } else { None })
        .collect()
}

/// The last whole list among `events`.
pub fn list(events: &[Event]) -> Option<&[Alert]> {
    events.iter().rev().find_map(|e| if let Event::Snapshot(a) = e { Some(a.as_slice()) } else { None })
}
