// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! One connection to an iPhone, without a radio: takes what was found and
//! received ([`Session::found`], [`Session::notified`], [`Session::done`]),
//! says what to do next ([`Session::next`]), one thing at a time, and gives
//! [`Event`]s.
//!
//! **Never twice.** An iPhone numbers its notifications anew in every
//! connection and first sends what it still shows. Those come out together as
//! one [`Event::Snapshot`], never as new ones, under a key made from what they
//! say, so the same notification has the same key every time ([`Memory`]
//! outlives the connection).
//!
//! **Calls are not notifications** here: clearing an incoming call's
//! notification declines the call, so one never gets into the list.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    time::Duration,
};

use crate::{
    Channel,
    ams::{self, Command, Field},
    ancs::{self, Action, Answer, Attribute, Flags, Happened, Progress, category},
    battery,
    clock::{self, Now},
};

/// Something to do on the connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Ask to be told when the value changes.
    Subscribe(Channel),
    Unsubscribe(Channel),
    /// Write, and wait for the iPhone's word that it took it.
    Write(Channel, Vec<u8>),
    Read(Channel),
}

/// Why an [`Op`] didn't work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The iPhone doesn't allow it (yet): not paired, or not allowed by its user.
    NotAllowed,
    /// The service's own error.
    Code(u8),
    /// The connection is gone.
    Gone,
    Failed,
}

impl Fault {
    /// An error byte of the attribute protocol.
    pub fn from_att(code: u8) -> Fault {
        match code {
            // Insufficient authentication, authorization, encryption key size, encryption.
            0x05 | 0x08 | 0x0C | 0x0F => Fault::NotAllowed,
            code => Fault::Code(code),
        }
    }
}

/// How one of the three services stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Part {
    /// The iPhone doesn't show it.
    #[default]
    Missing,
    /// Being set up.
    Waiting,
    /// It's there, but the iPhone's user hasn't allowed it.
    Blocked,
    On,
}

/// How the connection's parts stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Parts {
    pub notifications: Part,
    pub media: Part,
    pub battery: Part,
    /// A notification came in this connection, so they're allowed for sure:
    /// an iPhone that wasn't told Allow can stay silent without an error.
    pub heard: bool,
}

/// A notification.
#[derive(Clone, PartialEq, Eq)]
pub struct Alert {
    /// The same for the same notification, in every connection.
    pub key: String,
    /// The app's ID, e.g. `com.apple.MobileSMS`.
    pub app: String,
    pub app_name: String,
    pub title: String,
    pub subtitle: String,
    pub message: String,
    /// Unix milliseconds.
    pub when: i64,
    pub category: u8,
    /// It arrived without a sound.
    pub silent: bool,
    /// The one button with a word of its own, if it has one.
    pub positive: Option<String>,
    /// A second one: only when it does something else than clear the notification.
    pub negative: Option<String>,
    /// Whether it can be cleared on the iPhone from here.
    pub clears: bool,
}

/// Never prints what it says.
impl std::fmt::Debug for Alert {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Alert")
            .field("app", &self.app)
            .field("category", &self.category)
            .field("silent", &self.silent)
            .field("clears", &self.clears)
            .finish_non_exhaustive()
    }
}

/// Where a call is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallStage {
    Ringing,
    Active,
    Ended,
}

/// A call the iPhone shows.
#[derive(Clone, PartialEq, Eq)]
pub struct Call {
    /// This call's, from ringing to its end.
    pub id: u64,
    pub stage: CallStage,
    pub incoming: bool,
    /// Who: the contact's name, or the number.
    pub name: String,
    /// `com.apple.mobilephone`, or another app with calls.
    pub app: String,
    pub app_name: String,
    /// The iPhone takes a yes: answer.
    pub answers: bool,
    /// The iPhone takes a no: decline, or end.
    pub ends: bool,
}

/// Never prints who.
impl std::fmt::Debug for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Call")
            .field("id", &self.id)
            .field("stage", &self.stage)
            .field("app", &self.app)
            .field("answers", &self.answers)
            .field("ends", &self.ends)
            .finish_non_exhaustive()
    }
}

/// What the iPhone plays.
#[derive(Clone, PartialEq, Default)]
pub struct Media {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    /// Milliseconds.
    pub duration: Option<u64>,
    /// Milliseconds, when this was given out.
    pub position: Option<u64>,
    /// 0 to 1.
    pub volume: Option<f64>,
    pub commands: Vec<Command>,
}

/// Never prints what plays.
impl std::fmt::Debug for Media {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Media")
            .field("playing", &self.playing)
            .field("commands", &self.commands)
            .finish_non_exhaustive()
    }
}

/// What the session has to tell.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Parts(Parts),
    /// Everything the iPhone shows, in place of what was known: nothing of it is new.
    Snapshot(Vec<Alert>),
    /// A new notification, or the one with this key says something else.
    Posted(Alert),
    Removed(String),
    Call(Call),
    /// Nothing plays with `None`.
    Media(Option<Media>),
    Battery(u8),
    /// How an action asked for with [`Session::act`] went.
    Acted(u64, Result<(), ActError>),
}

/// Why an action wasn't done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActError {
    /// The notification or call isn't there any more.
    Gone,
    /// The iPhone isn't connected.
    NotConnected,
    /// It has no such action.
    Unsupported,
    /// The iPhone didn't do it.
    Refused,
}

/// What an action is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// Clear the notification with this key.
    Clear(String),
    /// Run the notification's own button.
    Press(String, Action),
    /// Answer (yes), decline or end (no) this call.
    Call(u64, Action),
    Media(Command),
}

/// How long the iPhone's first list must be quiet before it counts as whole.
const SETTLE: Duration = Duration::from_millis(1500);
/// With nothing at all in it, longer: an empty list takes everything away.
const SETTLE_EMPTY: Duration = Duration::from_secs(10);
/// The first list is given out by then even when some of it is still being read.
const SETTLE_AT_MOST: Duration = Duration::from_secs(120);
/// An answer that stops coming is given up on.
const ANSWER_WITHIN: Duration = Duration::from_secs(5);
const BLOCKED_RETRY: Duration = Duration::from_secs(15);
const BLOCKED_RETRY_LATER: Duration = Duration::from_secs(60);
/// After this many tries a blocked service is asked less often.
const BLOCKED_TRIES: u32 = 40;
/// How long a silent subscription is left alone before it's made again: one
/// made before the iPhone's user tapped Allow never says anything, and one the
/// iPhone still had from the last time doesn't start over.
const SILENT: [Duration; 5] = [
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(120),
    Duration::from_secs(600),
];
/// After an incoming call stops ringing, how long its "active call" may take.
const ANSWERED_WITHIN: Duration = Duration::from_secs(3);
/// Player values come in a burst: they're given out together.
const MEDIA_TOGETHER: Duration = Duration::from_millis(150);
/// The most notifications kept track of. An iPhone shows far fewer.
const MOST: usize = 400;
/// How long a removal that came before its notification is remembered.
const EARLY_REMOVAL: Duration = Duration::from_secs(5);
/// A notification dated this long before it arrived, while the first list is
/// still coming, belongs to that list whatever its flags say.
const OLD_SECS: i64 = 60;
/// A new notification's date is believed when it's this close to now; the
/// iPhone's clock can be in another time zone.
const DATE_NEAR_SECS: i64 = 10 * 60;

/// What outlives a connection.
#[derive(Debug, Default)]
pub struct Memory {
    /// When a notification with this key was, as first given out. The oldest first.
    seen: VecDeque<(String, i64)>,
    /// Apps' names. They hardly change.
    names: HashMap<String, String>,
    /// The words on the second button and the apps that use them, to know the
    /// one that means Clear in the iPhone's language.
    words: HashMap<String, HashSet<String>>,
    calls: u64,
}

impl Memory {
    fn seen(&self, key: &str) -> Option<i64> {
        self.seen.iter().find(|(k, _)| k == key).map(|(_, when)| *when)
    }

    fn see(&mut self, key: &str, when: i64) {
        if self.seen(key).is_none() {
            if self.seen.len() >= 2 * MOST {
                self.seen.pop_front();
            }
            self.seen.push_back((key.to_owned(), when));
        }
    }

    fn note_word(&mut self, word: &str, app: &str) {
        if !word.is_empty() && (self.words.len() < 64 || self.words.contains_key(word)) {
            let apps = self.words.entry(word.to_owned()).or_default();
            if apps.len() < 2 {
                apps.insert(app.to_owned());
            }
        }
    }

    /// Whether a second button with this word only clears the notification: two
    /// apps with nothing in common wouldn't both call theirs so otherwise.
    fn means_clear(&self, word: &str) -> bool {
        matches!(word, "" | "Clear" | "Dismiss") || self.words.get(word).is_some_and(|apps| apps.len() >= 2)
    }
}

/// A notification the iPhone has.
#[derive(Debug)]
struct Item {
    flags: Flags,
    category: u8,
    /// It was there before this connection.
    old: bool,
    /// Its text, once read.
    text: Option<Text>,
    /// Given out under this key.
    key: Option<String>,
    /// Unix milliseconds, once given out.
    when: i64,
}

#[derive(Clone, PartialEq, Eq)]
struct Text {
    app: String,
    title: String,
    subtitle: String,
    message: String,
    date: String,
    positive: String,
    negative: String,
}

impl std::fmt::Debug for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Text").field("app", &self.app).finish_non_exhaustive()
    }
}

/// What the Control Point was last asked for.
#[derive(Debug)]
struct Asked {
    about: About,
    answer: Answer,
    /// Given up on by then.
    until: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum About {
    Item(u32),
    App(String),
}

/// What an operation in flight was for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum For {
    Setup,
    /// The Control Point's question in [`Session::asked`].
    Ask,
    Act(u64),
    /// One of several for the same act: how it goes is nobody's news.
    Along,
    /// The whole value of a cut one.
    Whole(Field),
}

#[derive(Debug)]
struct LiveCall {
    call: Call,
    uid: Option<u32>,
    /// It stopped ringing: over by then, unless an active call takes its place.
    over_at: Option<Duration>,
}

/// One service's own subscription, tried again when it's blocked.
#[derive(Debug, Default)]
struct Try {
    part: Part,
    tries: u32,
    again: Option<Duration>,
}

impl Try {
    /// It didn't work: how it stands now, and when to try again.
    fn failed(&mut self, now: Now, fault: Fault) {
        self.part = if fault == Fault::NotAllowed { Part::Blocked } else { Part::Waiting };
        self.tries += 1;
        self.again =
            Some(now.at + if self.tries > BLOCKED_TRIES { BLOCKED_RETRY_LATER } else { BLOCKED_RETRY });
    }

    fn due(&mut self, now: Now) -> bool {
        self.again.take_if(|at| *at <= now.at).is_some()
    }
}

/// See the module's own words.
#[derive(Debug, Default)]
pub struct Session {
    memory: Memory,
    has: BTreeSet<Channel>,
    events: Vec<Event>,
    told: Option<Parts>,
    /// Asked for by the user: before everything else.
    urgent: VecDeque<(Op, For)>,
    queue: VecDeque<(Op, For)>,
    in_flight: Option<(Op, For)>,

    ancs: Try,
    heard: bool,
    /// When the subscription was made.
    since: Duration,
    /// How often it was made again for being silent.
    silent: usize,
    silent_again: Option<Duration>,
    items: BTreeMap<u32, Item>,
    /// To read: new ones first, then what was there before.
    to_read: VecDeque<u32>,
    to_read_old: VecDeque<u32>,
    asked: Option<Asked>,
    /// How often an item's or app's answer went wrong: read once more, then left.
    wrong: HashMap<String, u8>,
    /// The whole list is due by then; `None` while nothing changed in it.
    list_due: Option<Duration>,
    listed: bool,
    removed_early: VecDeque<(u32, Duration)>,

    /// Rarely more than one: another can ring during a call.
    calls: Vec<LiveCall>,

    ams: Try,
    media: Media,
    /// Seconds into the track, how fast it goes, and when that was so.
    elapsed: Option<(f64, f64, Duration)>,
    media_due: Option<Duration>,
    media_told: bool,

    battery: Try,
}

impl Session {
    pub fn new(memory: Memory) -> Session {
        Session { memory, ..Session::default() }
    }

    /// Ends the connection: what goes with it, and what the next one keeps.
    pub fn end(mut self) -> (Vec<Event>, Memory) {
        self.end_calls();
        self.stop_media();
        self.give_up_acts();
        (self.events, self.memory)
    }

    /// What the user asked for and wasn't done won't be: it was about numbers
    /// that don't count any more.
    fn give_up_acts(&mut self) {
        for (_, what) in self.urgent.drain(..).chain(self.in_flight.take()) {
            if let For::Act(id) = what {
                self.events.push(Event::Acted(id, Err(ActError::NotConnected)));
            }
        }
    }

    /// What happened since the last call.
    pub fn events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    pub fn parts(&self) -> Parts {
        Parts {
            notifications: self.ancs.part,
            media: self.ams.part,
            battery: self.battery.part,
            heard: self.heard,
        }
    }

    fn tell_parts(&mut self) {
        let parts = self.parts();
        if self.told != Some(parts) {
            self.told = Some(parts);
            self.events.push(Event::Parts(parts));
        }
    }

    /// The iPhone's services were looked at: these characteristics are there.
    /// Everything starts over, as it must when services come and go.
    pub fn found(&mut self, channels: impl IntoIterator<Item = Channel>) {
        self.has = channels.into_iter().collect();
        self.queue.clear();
        self.give_up_acts();
        let has = |all: &[Channel]| all.iter().all(|c| self.has.contains(c));
        let ancs = has(&[Channel::NotificationSource, Channel::ControlPoint, Channel::DataSource]);
        let ams = has(&[Channel::EntityUpdate]);
        let battery = has(&[Channel::BatteryLevel]);

        self.forget_list();
        self.heard = false;
        self.silent = 0;
        self.ancs = Try::default();
        self.ams = Try::default();
        self.battery = Try::default();
        if ancs {
            self.start_ancs();
        }
        if battery {
            self.start_battery();
        }
        if ams {
            self.start_ams();
        } else {
            self.stop_media();
        }
        self.tell_parts();
    }

    /// Nothing the iPhone numbered counts any more.
    fn forget_list(&mut self) {
        self.items.clear();
        self.to_read.clear();
        self.to_read_old.clear();
        self.asked = None;
        self.wrong.clear();
        self.list_due = None;
        self.listed = false;
        self.removed_early.clear();
        self.silent_again = None;
        self.end_calls();
    }

    fn start_ancs(&mut self) {
        if self.ancs.tries > 0 {
            // What may be left of the last try would keep the iPhone from starting over.
            self.setup(Op::Unsubscribe(Channel::NotificationSource));
        }
        self.ancs.part = Part::Waiting;
        // The answers' channel first: the other one starts talking at once.
        self.setup(Op::Subscribe(Channel::DataSource));
        self.setup(Op::Subscribe(Channel::NotificationSource));
    }

    fn start_ams(&mut self) {
        self.ams.part = Part::Waiting;
        self.setup(Op::Subscribe(Channel::EntityUpdate));
        if self.has.contains(&Channel::RemoteCommand) {
            self.setup(Op::Subscribe(Channel::RemoteCommand));
        }
        for watch in ams::WATCH {
            self.setup(Op::Write(Channel::EntityUpdate, watch.to_vec()));
        }
    }

    fn start_battery(&mut self) {
        self.battery.part = Part::Waiting;
        self.setup(Op::Subscribe(Channel::BatteryLevel));
        self.setup(Op::Read(Channel::BatteryLevel));
    }

    fn setup(&mut self, op: Op) {
        self.queue.push_back((op, For::Setup));
    }

    /// What to do next, if anything. Its result goes to [`Session::done`]
    /// before the next one is asked for.
    pub fn next(&mut self, now: Now) -> Option<Op> {
        if self.in_flight.is_some() {
            return None;
        }
        let writes_control = |op: &Op| matches!(op, Op::Write(Channel::ControlPoint, _));
        // One command at a time: a press waits for the answer that is coming.
        let next = if self.asked.is_none() || self.urgent.front().is_some_and(|(op, _)| !writes_control(op)) {
            self.urgent.pop_front()
        } else {
            None
        };
        let next = next.or_else(|| self.queue.pop_front()).or_else(|| self.ask(now));
        self.in_flight.clone_from(&next);
        next.map(|(op, _)| op)
    }

    /// Whether [`Session::next`] has something at once.
    pub fn has_work(&self) -> bool {
        self.in_flight.is_none()
            && (!self.queue.is_empty()
                || (self.asked.is_none()
                    && (!self.urgent.is_empty()
                        || (self.ancs.part == Part::On
                            && (self.nameless().is_some()
                                || self
                                    .to_read
                                    .iter()
                                    .chain(&self.to_read_old)
                                    .any(|u| self.items.contains_key(u)))))))
    }

    /// An app whose name some read notification waits for.
    fn nameless(&self) -> Option<&String> {
        self.items.values().filter(|i| i.key.is_none()).find_map(|i| {
            let app = &i.text.as_ref()?.app;
            (!app.is_empty() && !self.memory.names.contains_key(app)).then_some(app)
        })
    }

    /// The next question for the Control Point.
    fn ask(&mut self, now: Now) -> Option<(Op, For)> {
        if self.asked.is_some() || self.ancs.part != Part::On {
            return None;
        }
        let about = match self.nameless().cloned() {
            Some(app) => About::App(app),
            None => loop {
                let uid = self.to_read.pop_front().or_else(|| self.to_read_old.pop_front())?;
                if self.items.contains_key(&uid) {
                    break About::Item(uid);
                }
            },
        };
        let (command, answer) = match &about {
            About::App(app) => (ancs::app_name(app), Answer::to_app(app)),
            About::Item(uid) => {
                let attributes = attributes_for(self.items.get(uid)?.flags);
                (ancs::notification_attributes(*uid, &attributes), Answer::to_notification(*uid, &attributes))
            }
        };
        self.asked = Some(Asked { about, answer, until: now.at + ANSWER_WITHIN });
        Some((Op::Write(Channel::ControlPoint, command), For::Ask))
    }

    /// How the operation last given by [`Session::next`] went; what was read
    /// with a [`Op::Read`].
    pub fn done(&mut self, now: Now, result: Result<Vec<u8>, Fault>) {
        let Some((op, what)) = self.in_flight.take() else { return };
        match what {
            For::Act(id) => {
                let result = match result {
                    Ok(_) => Ok(()),
                    Err(Fault::Gone) => Err(ActError::NotConnected),
                    Err(Fault::Code(ancs::error::INVALID_PARAMETER)) => Err(ActError::Gone),
                    Err(_) => Err(ActError::Refused),
                };
                self.events.push(Event::Acted(id, result));
            }
            // Refused: it's gone, or was never there. Its answer never comes.
            For::Ask => match result {
                Ok(_) => {}
                // Its user turned notifications off for this PC.
                Err(Fault::NotAllowed) => {
                    self.forget_list();
                    self.ancs.failed(now, Fault::NotAllowed);
                    self.tell_parts();
                }
                Err(fault) => {
                    if let Some(asked) = self.asked.take() {
                        self.no_answer(now, asked.about, matches!(fault, Fault::Code(_)));
                    }
                }
            },
            For::Along => {}
            For::Whole(field) => match (op, result) {
                (Op::Write(..), Ok(_)) => {
                    self.queue.push_front((Op::Read(Channel::EntityAttribute), For::Whole(field)));
                }
                (Op::Read(_), Ok(value)) => self.media_value(now, field, crate::text(&value)),
                _ => {}
            },
            For::Setup => self.set_up(now, op, result),
        }
    }

    fn set_up(&mut self, now: Now, op: Op, result: Result<Vec<u8>, Fault>) {
        let (Op::Subscribe(channel) | Op::Unsubscribe(channel) | Op::Write(channel, _) | Op::Read(channel)) =
            &op;
        let channel = *channel;
        match (channel.service(), result) {
            // Only turned off to be turned on again.
            _ if matches!(op, Op::Unsubscribe(_)) => {}
            (crate::Service::Notifications, Err(fault)) => {
                self.drop_setup(crate::Service::Notifications);
                self.ancs.failed(now, fault);
            }
            (crate::Service::Notifications, Ok(_)) => {
                if channel == Channel::NotificationSource {
                    self.ancs.part = Part::On;
                    self.ancs.tries = 0;
                    self.since = now.at;
                    // Values can arrive before the word that listening worked.
                    if !self.heard {
                        self.list_due = Some(now.at + SETTLE_EMPTY);
                        self.silent_again = Some(now.at + SILENT[self.silent.min(SILENT.len() - 1)]);
                    }
                }
            }
            (crate::Service::Media, Err(fault)) => {
                // A player that takes no commands can still be shown.
                if channel != Channel::RemoteCommand {
                    self.drop_setup(crate::Service::Media);
                    self.ams.failed(now, fault);
                }
            }
            (crate::Service::Media, Ok(_)) => {
                if matches!(op, Op::Write(..)) {
                    self.ams.part = Part::On;
                }
            }
            (crate::Service::Battery, Ok(value)) => {
                self.battery.part = Part::On;
                if matches!(op, Op::Read(_)) {
                    self.battery_value(&value);
                }
            }
            (crate::Service::Battery, Err(fault)) => {
                // Either of the two is enough: it says when it changes, or it's read.
                if matches!(op, Op::Read(_)) && self.battery.part != Part::On {
                    self.battery.failed(now, fault);
                }
            }
        }
        self.tell_parts();
    }

    fn drop_setup(&mut self, service: crate::Service) {
        self.queue.retain(|(op, what)| {
            let (Op::Subscribe(c) | Op::Unsubscribe(c) | Op::Write(c, _) | Op::Read(c)) = op;
            *what != For::Setup || c.service() != service
        });
    }

    /// The iPhone sent a value.
    pub fn notified(&mut self, now: Now, channel: Channel, value: &[u8]) {
        match channel {
            Channel::NotificationSource => {
                if let Some(event) = ancs::event(value) {
                    self.happened(now, event);
                }
            }
            Channel::DataSource => self.answered(now, value),
            Channel::EntityUpdate => {
                if let Some(update) = ams::update(value) {
                    if update.truncated && self.has.contains(&Channel::EntityAttribute) {
                        self.queue.push_back((
                            Op::Write(Channel::EntityAttribute, update.field.ids().to_vec()),
                            For::Whole(update.field),
                        ));
                    }
                    self.media_value(now, update.field, update.value);
                }
            }
            Channel::RemoteCommand => {
                let commands = ams::commands(value);
                if self.media.commands != commands {
                    self.media.commands = commands;
                    self.media_changed(now);
                }
            }
            Channel::BatteryLevel => self.battery_value(value),
            Channel::ControlPoint | Channel::EntityAttribute => {}
        }
    }

    fn battery_value(&mut self, value: &[u8]) {
        if let Some(level) = battery::level(value) {
            self.events.push(Event::Battery(level));
        }
    }

    // ---- Notifications ----

    fn happened(&mut self, now: Now, event: ancs::Event) {
        if !self.heard {
            self.heard = true;
            self.silent_again = None;
            self.tell_parts();
        }
        let uid = event.uid;
        match event.happened {
            Happened::Added | Happened::Modified => {
                let early = self.removed_early.iter().any(|(u, at)| *u == uid && now.at < *at);
                if early {
                    return;
                }
                let old = event.flags.has(Flags::PRE_EXISTING);
                if let Some(item) = self.items.get_mut(&uid) {
                    // It says something else now: read it again.
                    item.flags = event.flags;
                    item.category = event.category;
                    item.old = old;
                } else {
                    if self.items.len() >= MOST {
                        return;
                    }
                    let (flags, category) = (event.flags, event.category);
                    self.items.insert(uid, Item { flags, category, old, text: None, key: None, when: 0 });
                }
                let queue = if old { &mut self.to_read_old } else { &mut self.to_read };
                if !queue.contains(&uid) {
                    // A ringing phone doesn't wait.
                    if is_call(event.category) { queue.push_front(uid) } else { queue.push_back(uid) }
                }
                if old {
                    self.list_due = Some(now.at + SETTLE);
                } else if !self.listed {
                    // The list may still be coming: a new one doesn't make it whole.
                    self.list_due = self.list_due.or(Some(now.at + SETTLE));
                }
            }
            Happened::Removed => match self.items.remove(&uid) {
                Some(item) => self.item_gone(now, uid, item),
                None => {
                    self.removed_early.retain(|(_, at)| now.at < *at);
                    if self.removed_early.len() < MOST {
                        self.removed_early.push_back((uid, now.at + EARLY_REMOVAL));
                    }
                }
            },
        }
    }

    fn item_gone(&mut self, now: Now, uid: u32, item: Item) {
        if let Some(at) = self.calls.iter().position(|c| c.uid == Some(uid)) {
            if self.calls[at].call.stage == CallStage::Ringing {
                self.calls[at].uid = None;
                self.calls[at].over_at = Some(now.at + ANSWERED_WITHIN);
            } else {
                self.end_call(at);
            }
        }
        if let Some(key) = item.key
            && !self.items.values().any(|i| i.key.as_ref() == Some(&key))
        {
            self.events.push(Event::Removed(key));
        }
    }

    fn answered(&mut self, now: Now, piece: &[u8]) {
        let Some(asked) = self.asked.as_mut() else { return };
        match asked.answer.push(piece) {
            Progress::More => {
                if asked.answer.has_begun() {
                    asked.until = now.at + ANSWER_WITHIN;
                }
            }
            Progress::Wrong => {
                if let Some(asked) = self.asked.take() {
                    self.no_answer(now, asked.about, false);
                }
            }
            Progress::Done(values) => {
                let Some(asked) = self.asked.take() else { return };
                match asked.about {
                    About::App(app) => {
                        let name = values.into_iter().next().filter(|n| !n.trim().is_empty());
                        self.named(now, app, name);
                    }
                    About::Item(uid) => self.read_item(now, uid, values),
                }
            }
        }
    }

    /// A question whose answer won't come (`refused`: the iPhone said no) or
    /// can't be used.
    fn no_answer(&mut self, now: Now, about: About, refused: bool) {
        let key = match &about {
            About::Item(uid) => format!("#{uid}"),
            About::App(app) => app.clone(),
        };
        let times = self.wrong.entry(key).or_default();
        *times += 1;
        let again = !refused && *times < 3;
        match about {
            About::App(app) if !again => self.named(now, app, None),
            // The name is asked for again as long as something waits for it.
            About::App(_) => {}
            About::Item(uid) if again => match self.items.get(&uid) {
                Some(item) if item.old => self.to_read_old.push_front(uid),
                Some(_) => self.to_read.push_front(uid),
                None => {}
            },
            About::Item(uid) => {
                // It's gone, or can't be read: nothing to show.
                if let Some(item) = self.items.remove(&uid) {
                    self.item_gone(now, uid, item);
                }
            }
        }
    }

    fn named(&mut self, now: Now, app: String, name: Option<String>) {
        let name = name.unwrap_or_else(|| name_from_id(&app));
        self.memory.names.insert(app.clone(), name);
        let waiting: Vec<u32> = self
            .items
            .iter()
            .filter(|(_, i)| i.key.is_none() && i.text.as_ref().is_some_and(|t| t.app == app))
            .map(|(uid, _)| *uid)
            .collect();
        for uid in waiting {
            self.whole(now, uid);
        }
    }

    fn read_item(&mut self, now: Now, uid: u32, values: Vec<String>) {
        let Some(item) = self.items.get_mut(&uid) else { return };
        let mut values = values.into_iter();
        let mut next = || values.next().unwrap_or_default();
        let (app, title, subtitle, message, date) = (next(), next(), next(), next(), next());
        let positive = if item.flags.has(Flags::POSITIVE_ACTION) { next() } else { String::new() };
        let negative = if item.flags.has(Flags::NEGATIVE_ACTION) { next() } else { String::new() };
        let text = Text { app, title, subtitle, message, date, positive, negative };
        if !is_call(item.category) && item.flags.has(Flags::NEGATIVE_ACTION) {
            self.memory.note_word(&text.negative, &text.app);
        }
        let named = text.app.is_empty() || self.memory.names.contains_key(&text.app);
        if item.text.as_ref() == Some(&text) && item.key.is_some() {
            return;
        }
        item.text = Some(text);
        // The next question is for the app's name, unless it's known.
        if named {
            self.whole(now, uid);
        }
    }

    /// A notification's text and its app's name are here.
    fn whole(&mut self, now: Now, uid: u32) {
        let Some(item) = self.items.get(&uid) else { return };
        if is_call(item.category) {
            return self.call_seen(uid);
        }
        let Some(text) = &item.text else { return };
        let key = match &item.key {
            // The same one with another text keeps its key while this connection lasts.
            Some(key) => key.clone(),
            None => {
                let key = key_of(text);
                let other = |i: &Item| {
                    i.key.as_ref() == Some(&key) && i.text.as_ref().map(key_of) != Some(key.clone())
                };
                // Another one had this text before and says something else now.
                if self.items.values().any(other) { format!("{key}-{uid}") } else { key }
            }
        };
        let date = clock::parse_date(&text.date);
        // Its flags can be wrong: one from before that isn't marked.
        let old = item.old
            || (item.key.is_none()
                && !self.listed
                && (self.memory.seen(&key).is_some()
                    || date.is_some_and(|d| {
                        d < now.local_secs - now.at.saturating_sub(self.since).as_secs() as i64 - OLD_SECS
                    })));
        let shown_already = item.key.is_none() && self.items.values().any(|i| i.key.as_ref() == Some(&key));
        // The same time as the first time, which is how a cleared one is known.
        let when = self.memory.seen(&key).unwrap_or_else(|| {
            let dated = date.map(|d| now.unix_ms - (now.local_secs - d) * 1000);
            match (date, dated) {
                (Some(d), Some(ms)) if old || (now.local_secs - d).abs() <= DATE_NEAR_SECS => {
                    ms.min(now.unix_ms)
                }
                _ => now.unix_ms,
            }
        });
        let Some(item) = self.items.get_mut(&uid) else { return };
        item.key = Some(key.clone());
        item.old = old;
        item.when = when;
        self.memory.see(&key, when);
        if old || !self.listed {
            // It's in the list that's coming; a new one shows right away as well.
            self.list_due = self.list_due.or(Some(now.at + SETTLE));
        }
        if !old
            && !shown_already
            && let Some(alert) = self.alert(uid)
        {
            self.events.push(Event::Posted(alert));
        }
    }

    fn alert(&self, uid: u32) -> Option<Alert> {
        let item = self.items.get(&uid)?;
        let (text, key) = (item.text.as_ref()?, item.key.as_ref()?);
        let has_negative = item.flags.has(Flags::NEGATIVE_ACTION);
        let clears = has_negative && self.memory.means_clear(&text.negative);
        let button = |word: &String| (!word.trim().is_empty()).then(|| word.trim().to_owned());
        Some(Alert {
            key: key.clone(),
            app: text.app.clone(),
            app_name: self.memory.names.get(&text.app).cloned().unwrap_or_default(),
            title: text.title.clone(),
            subtitle: text.subtitle.clone(),
            message: text.message.clone(),
            when: item.when,
            category: item.category,
            silent: item.flags.has(Flags::SILENT),
            positive: button(&text.positive),
            negative: if clears { None } else { button(&text.negative) },
            clears,
        })
    }

    /// Gives the whole list out once it's quiet and read.
    fn list(&mut self, now: Now) {
        if self.list_due.is_none_or(|at| now.at < at) {
            return;
        }
        let reading = !self.to_read_old.is_empty()
            || matches!(&self.asked, Some(Asked { about: About::Item(uid), .. }) if self.items.get(uid).is_some_and(|i| i.old))
            || self.items.values().any(|i| i.old && !is_call(i.category) && i.key.is_none());
        if reading && now.at < self.since + SETTLE_AT_MOST {
            self.list_due = Some(now.at + SETTLE / 3);
            return;
        }
        self.list_due = None;
        self.listed = true;
        let mut keys = HashSet::new();
        let mut alerts: Vec<Alert> = self
            .items
            .iter()
            .filter(|(_, i)| !is_call(i.category))
            .filter_map(|(uid, _)| self.alert(*uid))
            .filter(|a| keys.insert(a.key.clone()))
            .collect();
        alerts.sort_by_key(|a| a.when);
        self.events.push(Event::Snapshot(alerts));
    }

    /// Everything shown now, for whoever wants it again.
    pub fn list_again(&mut self, now: Now) {
        if self.listed {
            self.list_due = Some(now.at);
            self.tick(now);
        }
    }

    // ---- Calls ----

    fn call_seen(&mut self, uid: u32) {
        let Some(item) = self.items.get(&uid) else { return };
        let Some(text) = &item.text else { return };
        let ringing = item.category == category::INCOMING_CALL;
        let name = [&text.title, &text.message, &text.subtitle]
            .into_iter()
            .find(|t| !t.trim().is_empty())
            .cloned()
            .unwrap_or_default();
        let answers = ringing && item.flags.has(Flags::POSITIVE_ACTION);
        let ends = item.flags.has(Flags::NEGATIVE_ACTION);
        let app_name = self.memory.names.get(&text.app).cloned().unwrap_or_default();
        let app = text.app.clone();
        let stage = if ringing { CallStage::Ringing } else { CallStage::Active };
        // The same one said again, or the call that rang and was answered.
        let same = self.calls.iter().position(|c| c.uid == Some(uid)).or_else(|| {
            let answered = |c: &LiveCall| c.call.stage == CallStage::Ringing && c.call.app == app;
            (!ringing).then(|| self.calls.iter().position(answered)).flatten()
        });
        let (id, incoming) = match same {
            Some(at) => (self.calls[at].call.id, self.calls[at].call.incoming),
            None => {
                self.memory.calls += 1;
                (self.memory.calls, ringing)
            }
        };
        let call = Call { id, stage, incoming, name, app, app_name, answers, ends };
        let live = LiveCall { call: call.clone(), uid: Some(uid), over_at: None };
        let changed = match same {
            Some(at) => std::mem::replace(&mut self.calls[at], live).call != call,
            None => {
                self.calls.push(live);
                true
            }
        };
        if changed {
            self.events.push(Event::Call(call));
        }
    }

    fn end_call(&mut self, at: usize) {
        let call = self.calls.remove(at).call;
        let ended = Call { stage: CallStage::Ended, answers: false, ends: false, ..call };
        self.events.push(Event::Call(ended));
    }

    fn end_calls(&mut self) {
        while !self.calls.is_empty() {
            self.end_call(0);
        }
    }

    // ---- Music ----

    fn media_value(&mut self, now: Now, field: Field, value: String) {
        let ms = |v: f64| (v * 1000.0) as u64;
        match field {
            Field::App => self.media.app = value,
            Field::Title => self.media.title = value,
            Field::Artist => self.media.artist = value,
            Field::Album => self.media.album = value,
            Field::Duration => self.media.duration = ams::number(&value).filter(|d| *d > 0.0).map(ms),
            Field::Volume => self.media.volume = ams::number(&value).map(|v| v.min(1.0)),
            Field::Playback => {
                let playback = ams::playback(&value).unwrap_or_default();
                self.media.playing = playback.playing;
                let rate = if playback.playing { playback.rate } else { 0.0 };
                self.elapsed = playback.elapsed.map(|e| (e, rate, now.at));
            }
        }
        self.media_changed(now);
    }

    fn media_changed(&mut self, now: Now) {
        self.media_due = self.media_due.or(Some(now.at + MEDIA_TOGETHER));
    }

    fn stop_media(&mut self) {
        self.media = Media::default();
        self.elapsed = None;
        self.media_due = None;
        if std::mem::take(&mut self.media_told) {
            self.events.push(Event::Media(None));
        }
    }

    fn tell_media(&mut self, now: Now) {
        self.media_due = None;
        if self.media.app.trim().is_empty() && self.media.title.trim().is_empty() {
            if std::mem::take(&mut self.media_told) {
                self.events.push(Event::Media(None));
            }
            return;
        }
        let position = self.elapsed.map(|(elapsed, rate, since)| {
            let ms = ((elapsed + rate * now.at.saturating_sub(since).as_secs_f64()) * 1000.0) as u64;
            self.media.duration.map_or(ms, |d| ms.min(d))
        });
        self.media_told = true;
        self.events.push(Event::Media(Some(Media { position, ..self.media.clone() })));
    }

    // ---- What the user does ----

    /// Does `act` on the iPhone; [`Event::Acted`] with `id` says how it went.
    pub fn act(&mut self, id: u64, act: Act) {
        let command = match act {
            Act::Clear(key) => self.uids(&key).and_then(|uids| {
                let clears = |uid: &u32| self.alert(*uid).is_some_and(|a| a.clears);
                // A second button that does something else isn't pressed to clear it.
                if uids.iter().all(clears) {
                    Ok((uids, Action::Negative))
                } else {
                    Err(ActError::Unsupported)
                }
            }),
            Act::Press(key, action) => self.uids(&key).and_then(|uids| {
                let flag = match action {
                    Action::Positive => Flags::POSITIVE_ACTION,
                    Action::Negative => Flags::NEGATIVE_ACTION,
                };
                let uid = uids[0];
                if self.items[&uid].flags.has(flag) {
                    Ok((vec![uid], action))
                } else {
                    Err(ActError::Unsupported)
                }
            }),
            Act::Call(call, action) => match self.calls.iter().find(|c| c.call.id == call) {
                Some(LiveCall { uid: Some(uid), call, .. }) => {
                    let can = if action == Action::Positive { call.answers } else { call.ends };
                    if can { Ok((vec![*uid], action)) } else { Err(ActError::Unsupported) }
                }
                _ => Err(ActError::Gone),
            },
            Act::Media(command) => {
                if self.media.commands.contains(&command) && self.has.contains(&Channel::RemoteCommand) {
                    let op = Op::Write(Channel::RemoteCommand, vec![command as u8]);
                    self.urgent.push_back((op, For::Act(id)));
                } else {
                    self.events.push(Event::Acted(id, Err(ActError::Unsupported)));
                }
                return;
            }
        };
        match command {
            Err(e) => self.events.push(Event::Acted(id, Err(e))),
            Ok((uids, action)) => {
                let last = uids.len() - 1;
                for (i, uid) in uids.into_iter().enumerate() {
                    // Said twice in the same words: both go, and the last one answers.
                    let what = if i == last { For::Act(id) } else { For::Along };
                    self.urgent
                        .push_back((Op::Write(Channel::ControlPoint, ancs::perform(uid, action)), what));
                }
            }
        }
    }

    fn uids(&self, key: &str) -> Result<Vec<u32>, ActError> {
        let uids: Vec<u32> =
            self.items.iter().filter(|(_, i)| i.key.as_deref() == Some(key)).map(|(uid, _)| *uid).collect();
        if uids.is_empty() { Err(ActError::Gone) } else { Ok(uids) }
    }

    // ---- Time ----

    /// Does what was due. To be called at [`Session::due`], or more often.
    pub fn tick(&mut self, now: Now) {
        if self.asked.as_ref().is_some_and(|a| a.until <= now.at)
            && !matches!(self.in_flight, Some((_, For::Ask)))
            && let Some(asked) = self.asked.take()
        {
            self.no_answer(now, asked.about, false);
        }
        self.list(now);
        if self.media_due.is_some_and(|at| at <= now.at) {
            self.tell_media(now);
        }
        while let Some(at) = self.calls.iter().position(|c| c.over_at.is_some_and(|at| at <= now.at)) {
            self.end_call(at);
        }
        if self.ancs.due(now) {
            self.start_ancs();
        }
        if self.ams.due(now) {
            self.start_ams();
        }
        if self.battery.due(now) {
            self.start_battery();
        }
        if self.silent_again.take_if(|at| *at <= now.at).is_some() {
            self.silent += 1;
            // Nothing was numbered yet, so nothing is lost by starting over.
            self.setup(Op::Unsubscribe(Channel::NotificationSource));
            self.setup(Op::Subscribe(Channel::NotificationSource));
        }
    }

    /// When [`Session::tick`] has something to do.
    pub fn due(&self) -> Option<Duration> {
        [
            self.asked.as_ref().map(|a| a.until),
            self.list_due,
            self.media_due,
            self.calls.iter().filter_map(|c| c.over_at).min(),
            self.ancs.again,
            self.ams.again,
            self.battery.again,
            self.silent_again,
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

fn is_call(category: u8) -> bool {
    matches!(category, category::INCOMING_CALL | category::ACTIVE_CALL)
}

fn attributes_for(flags: Flags) -> Vec<Attribute> {
    let mut attributes =
        vec![Attribute::App, Attribute::Title, Attribute::Subtitle, Attribute::Message, Attribute::Date];
    if flags.has(Flags::POSITIVE_ACTION) {
        attributes.push(Attribute::PositiveLabel);
    }
    if flags.has(Flags::NEGATIVE_ACTION) {
        attributes.push(Attribute::NegativeLabel);
    }
    attributes
}

/// What every key of these starts with.
pub const KEY_PREFIX: &str = "ancs:";

/// The key of a notification: from what it says, since the iPhone's numbers
/// change with every connection.
fn key_of(text: &Text) -> String {
    let mut hasher = blake3::Hasher::new();
    for part in [&text.app, &text.date, &text.title, &text.message] {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    format!("{KEY_PREFIX}{}", &hasher.finalize().to_hex()[..32])
}

/// A name for an app whose own can't be read: the last part of its ID.
fn name_from_id(app: &str) -> String {
    match app {
        "com.apple.MobileSMS" => return "Messages".into(),
        "com.apple.mobilephone" => return "Phone".into(),
        "com.apple.mobilemail" => return "Mail".into(),
        "com.apple.mobilecal" => return "Calendar".into(),
        _ => {}
    }
    let last = app.rsplit('.').find(|p| !p.is_empty()).unwrap_or(app);
    let mut chars = last.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}
