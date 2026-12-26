// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Keeps one iPhone connected and its [`Session`] going: opens the link, looks
//! for the services, starts over when the iPhone comes back, Bluetooth is
//! turned on again or this PC wakes. [`start`] runs it on a thread of its own;
//! tests step a [`Runner`] through a time of their own.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::Duration,
};

use crate::{
    Channel,
    clock::Now,
    radio::{Adapter, Heard, Link, OpenError, Radio, Tell},
    record::{Recording, What},
    session::{Act, ActError, Event, Fault, Memory, Part, Parts, Session},
};

/// How the bridge to an iPhone stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Starting,
    /// This PC has no Bluetooth.
    NoBluetooth,
    BluetoothOff,
    /// The iPhone isn't paired with this PC any more.
    NotPaired,
    /// It isn't in reach, or its Bluetooth is off.
    Away,
    Connected(Parts),
    /// Connected for a while, but it shows no notifications to this PC: a
    /// pairing from before, which both sides must forget.
    NoNotifications(Parts),
}

/// What comes out of a runner.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant, reason = "a few a minute; boxing would only add an allocation")]
pub enum Out {
    Status(Status),
    Event(Event),
}

/// What goes in.
pub enum Msg {
    /// From the link opened at that turn.
    Heard(u64, Heard),
    Act(Act, Reply),
    /// Give the whole list out again.
    ListAgain,
    /// Try again at once: the user asked, or this PC woke.
    Refresh,
    Stop,
}

impl std::fmt::Debug for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Msg::Heard(turn, heard) => write!(f, "Heard({turn}, {heard:?})"),
            Msg::Act(..) => write!(f, "Act"),
            Msg::ListAgain => write!(f, "ListAgain"),
            Msg::Refresh => write!(f, "Refresh"),
            Msg::Stop => write!(f, "Stop"),
        }
    }
}

/// Who asked for an act hears how it went.
pub type Reply = Box<dyn FnOnce(Result<(), ActError>) + Send>;

pub type Clock = Box<dyn Fn() -> Now + Send>;

/// The loop wakes at least this often.
const AT_LEAST: Duration = Duration::from_secs(5);
/// Longer than that between two turns: this PC slept, and the link with it.
const SLEPT: Duration = Duration::from_secs(20);
const ADAPTER_EVERY: Duration = Duration::from_secs(30);
/// While it's off or missing.
const ADAPTER_AGAIN: Duration = Duration::from_secs(5);
/// Between tries to open the link.
const OPEN_AGAIN: [u64; 5] = [5, 10, 20, 40, 60];
/// Between tries to reach an iPhone that's away; the last one repeats.
const REACH_AGAIN: [u64; 7] = [2, 5, 10, 20, 30, 60, 120];
/// After this many tries the link is opened anew: a stale one never connects.
const REOPEN_AFTER: usize = 5;
/// Between looks for the notifications while they're missing.
const LOOK_AGAIN: [u64; 6] = [2, 4, 8, 15, 30, 60];
const LOOK_AFTER_CHANGE: Duration = Duration::from_millis(500);
/// Missing for that long, it isn't just slow.
const MISSING_AFTER: Duration = Duration::from_secs(25);

fn nth(waits: &[u64], n: usize) -> Duration {
    Duration::from_secs(waits[n.min(waits.len() - 1)])
}

/// One iPhone's bridge, step by step.
pub struct Runner<R: Radio> {
    radio: R,
    address: String,
    clock: Clock,
    messages: Sender<Msg>,
    out: Box<dyn FnMut(Out) + Send>,
    recording: Option<Recording>,

    status: Status,
    last: Option<Now>,
    adapter: Option<Adapter>,
    adapter_due: Duration,

    link: Option<Box<dyn Link>>,
    /// Which link: a message from an earlier one is old news.
    turn: u64,
    opens: usize,
    open_due: Duration,
    reaches: usize,
    reach_due: Duration,

    memory: Option<Memory>,
    session: Option<Session>,
    connected_at: Duration,
    looks: usize,
    look_due: Option<Duration>,
    found: Option<Vec<Channel>>,

    acts: u64,
    replies: HashMap<u64, Reply>,
}

impl<R: Radio> std::fmt::Debug for Runner<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runner")
            .field("status", &self.status)
            .field("turn", &self.turn)
            .finish_non_exhaustive()
    }
}

impl<R: Radio> Runner<R> {
    /// A bridge to the iPhone at `address`. What the link says comes back
    /// through `messages`, to be handed to [`Runner::step`].
    pub fn new(
        radio: R,
        address: &str,
        clock: Clock,
        messages: Sender<Msg>,
        out: impl FnMut(Out) + Send + 'static,
    ) -> Runner<R> {
        Runner {
            radio,
            address: address.to_owned(),
            clock,
            messages,
            out: Box::new(out),
            recording: None,
            status: Status::Starting,
            last: None,
            adapter: None,
            adapter_due: Duration::ZERO,
            link: None,
            turn: 0,
            opens: 0,
            open_due: Duration::ZERO,
            reaches: 0,
            reach_due: Duration::ZERO,
            memory: Some(Memory::default()),
            session: None,
            connected_at: Duration::ZERO,
            looks: 0,
            look_due: None,
            found: None,
            acts: 0,
            replies: HashMap::new(),
        }
    }

    /// Writes everything down from here on, as it's taken in.
    #[must_use]
    pub fn recorded(mut self, recording: Recording) -> Runner<R> {
        self.recording = Some(recording);
        self
    }

    fn record(&self, what: impl FnOnce() -> What) {
        if let Some(recording) = &self.recording {
            recording.add((self.clock)(), what());
        }
    }

    /// How long the next [`Runner::step`] may wait for a message.
    pub fn wait(&self) -> Duration {
        if self.session.as_ref().is_some_and(Session::has_work) {
            return Duration::ZERO;
        }
        let now = (self.clock)().at;
        let link = match (&self.link, &self.session) {
            (None, _) if self.adapter == Some(Adapter::On) => Some(self.open_due),
            (Some(_), None) => Some(self.reach_due),
            _ => None,
        };
        let session = self.session.as_ref().and_then(Session::due);
        [Some(self.adapter_due), link, self.look_due, session]
            .into_iter()
            .flatten()
            .map(|at| at.saturating_sub(now))
            .min()
            .unwrap_or(AT_LEAST)
            .min(AT_LEAST)
    }

    /// Takes a message, if one came, and does what is due. False after [`Msg::Stop`].
    pub fn step(&mut self, message: Option<Msg>) -> bool {
        let now = (self.clock)();
        if let Some(last) = self.last {
            let wall = Duration::from_millis((now.unix_ms - last.unix_ms).max(0) as u64);
            if now.at.saturating_sub(last.at).max(wall) > SLEPT {
                self.restart(now);
            }
        }
        match message {
            None => {}
            Some(Msg::Stop) => {
                self.close(now);
                return false;
            }
            Some(Msg::Refresh) => self.restart(now),
            Some(Msg::ListAgain) => {
                if let Some(session) = &mut self.session {
                    session.list_again(now);
                }
            }
            Some(Msg::Act(act, reply)) => match &mut self.session {
                Some(session) => {
                    self.acts += 1;
                    self.replies.insert(self.acts, reply);
                    session.act(self.acts, act);
                }
                None => reply(Err(ActError::NotConnected)),
            },
            Some(Msg::Heard(turn, heard)) if turn == self.turn && self.link.is_some() => match heard {
                Heard::Connected(true) => self.connected(now),
                Heard::Connected(false) => self.lost(now),
                Heard::ServicesChanged => {
                    self.record(|| What::ServicesChanged);
                    self.looks = 0;
                    self.found = None;
                    if self.session.is_some() {
                        self.look_due = Some(now.at + LOOK_AFTER_CHANGE);
                    }
                }
                Heard::Value(channel, value) => {
                    self.record(|| What::Value(channel, value.clone()));
                    if let Some(session) = &mut self.session {
                        session.notified(now, channel, &value);
                    }
                }
            },
            Some(Msg::Heard(..)) => {}
        }
        self.check_adapter(now);
        self.check_link(now);
        self.look(now);
        self.work();
        self.tell();
        self.last = Some((self.clock)());
        true
    }

    fn check_adapter(&mut self, now: Now) {
        if now.at < self.adapter_due {
            return;
        }
        let adapter = self.radio.adapter();
        self.adapter_due = now.at + if adapter == Adapter::On { ADAPTER_EVERY } else { ADAPTER_AGAIN };
        if self.adapter.replace(adapter) == Some(adapter) {
            return;
        }
        match adapter {
            Adapter::On => {
                self.opens = 0;
                self.open_due = now.at;
            }
            Adapter::Off | Adapter::Missing => {
                self.close(now);
                self.status(if adapter == Adapter::Off { Status::BluetoothOff } else { Status::NoBluetooth });
            }
        }
    }

    fn check_link(&mut self, now: Now) {
        if self.adapter != Some(Adapter::On) {
            return;
        }
        if self.link.is_none() && now.at >= self.open_due {
            self.turn += 1;
            let (turn, messages) = (self.turn, self.messages.clone());
            let tell: Tell = Arc::new(move |heard| {
                let _ = messages.send(Msg::Heard(turn, heard));
            });
            match self.radio.open(&self.address, tell) {
                Ok(link) => {
                    self.link = Some(link);
                    self.reaches = 0;
                    self.reach_due = now.at;
                }
                Err(e) => {
                    self.open_due = now.at + nth(&OPEN_AGAIN, self.opens);
                    self.opens += 1;
                    self.status(if e == OpenError::NotPaired { Status::NotPaired } else { Status::Away });
                }
            }
        }
        let Some(link) = &mut self.link else { return };
        if self.session.is_none() && !link.is_connected() && now.at >= self.reach_due {
            if self.reaches >= REOPEN_AFTER {
                self.reaches = 0;
                self.close(now);
                self.status(Status::Away);
                return;
            }
            link.reach();
            self.reach_due = (self.clock)().at + nth(&REACH_AGAIN, self.reaches);
            self.reaches += 1;
        }
        // Its word that it connected can be lost: it's asked as well.
        match (self.link.as_ref().is_some_and(|l| l.is_connected()), self.session.is_some()) {
            (true, false) => self.connected(now),
            (false, true) => self.lost(now),
            (false, false) => self.status(Status::Away),
            (true, true) => {}
        }
    }

    fn connected(&mut self, now: Now) {
        if self.session.is_some() {
            return;
        }
        self.record(|| What::Connected(true));
        self.opens = 0;
        self.reaches = 0;
        self.session = Some(Session::new(self.memory.take().unwrap_or_default()));
        self.connected_at = now.at;
        self.looks = 0;
        self.found = None;
        self.look_due = Some(now.at);
    }

    /// The iPhone is out of reach; the link waits for it.
    fn lost(&mut self, now: Now) {
        self.look_due = None;
        self.reach_due = now.at + nth(&REACH_AGAIN, 0);
        if let Some(session) = self.session.take() {
            self.record(|| What::Connected(false));
            let (events, memory) = session.end();
            self.memory = Some(memory);
            self.emit(events);
        }
        if self.link.is_some() {
            self.status(Status::Away);
        }
    }

    fn close(&mut self, now: Now) {
        // Gone first: what comes next says how it stands, not that it's away.
        self.link = None;
        self.lost(now);
        self.open_due = now.at + Duration::from_secs(1);
    }

    fn restart(&mut self, now: Now) {
        self.close(now);
        self.opens = 0;
        self.reaches = 0;
        self.open_due = now.at;
        self.adapter_due = now.at;
    }

    fn look(&mut self, now: Now) {
        if self.look_due.is_none_or(|at| now.at < at) {
            return;
        }
        let (Some(link), Some(session)) = (&mut self.link, &mut self.session) else {
            self.look_due = None;
            return;
        };
        let result = link.look(self.looks > 0);
        if let Some(recording) = &self.recording {
            recording.add((self.clock)(), What::Found(result.clone()));
        }
        let missing = match &result {
            Ok(channels) => !channels.contains(&Channel::NotificationSource),
            Err(_) => true,
        };
        self.look_due = missing.then(|| (self.clock)().at + nth(&LOOK_AGAIN, self.looks));
        self.looks += 1;
        match result {
            Ok(channels) => {
                if self.found.as_ref() != Some(&channels) {
                    session.found(channels.iter().copied());
                    self.found = Some(channels);
                }
            }
            Err(Fault::Gone) => self.lost(now),
            Err(_) => {}
        }
    }

    /// Runs what the session wants, one thing at a time.
    fn work(&mut self) {
        // Values that came meanwhile are messages: they're taken between turns.
        for _ in 0..8 {
            let now = (self.clock)();
            let (Some(link), Some(session)) = (&mut self.link, &mut self.session) else { return };
            session.tick(now);
            let Some(op) = session.next(now) else { break };
            let result = link.run(&op);
            if let Some(recording) = &self.recording {
                recording.add((self.clock)(), What::Did(op, result.clone()));
            }
            let gone = matches!(result, Err(Fault::Gone));
            session.done((self.clock)(), result);
            if gone {
                self.lost(now);
                return;
            }
        }
        if let Some(session) = &mut self.session {
            let events = session.events();
            self.emit(events);
        }
    }

    fn tell(&mut self) {
        let Some(session) = &self.session else { return };
        let parts = session.parts();
        let waited = (self.clock)().at.saturating_sub(self.connected_at) >= MISSING_AFTER;
        self.status(if parts.notifications == Part::Missing && waited && self.looks > 1 {
            Status::NoNotifications(parts)
        } else {
            Status::Connected(parts)
        });
    }

    fn emit(&mut self, events: Vec<Event>) {
        for event in events {
            match event {
                Event::Acted(id, result) => {
                    if let Some(reply) = self.replies.remove(&id) {
                        reply(result);
                    }
                }
                event => (self.out)(Out::Event(event)),
            }
        }
    }

    fn status(&mut self, status: Status) {
        if self.status != status {
            self.status = status;
            (self.out)(Out::Status(status));
        }
    }
}

/// A running bridge. Dropping it ends it.
#[derive(Debug)]
pub struct Handle {
    messages: Sender<Msg>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Handle {
    /// Does `act` on the iPhone; `reply` hears how it went.
    pub fn act(&self, act: Act, reply: impl FnOnce(Result<(), ActError>) + Send + 'static) {
        if let Err(e) = self.messages.send(Msg::Act(act, Box::new(reply)))
            && let Msg::Act(_, reply) = e.0
        {
            reply(Err(ActError::NotConnected));
        }
    }

    pub fn list_again(&self) {
        let _ = self.messages.send(Msg::ListAgain);
    }

    pub fn refresh(&self) {
        let _ = self.messages.send(Msg::Refresh);
    }

    /// Ends the bridge and waits until its link is let go.
    pub fn stop(mut self) {
        let _ = self.messages.send(Msg::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.messages.send(Msg::Stop);
    }
}

/// Runs a bridge to the iPhone at `address` on a thread of its own, on which
/// `radio` is made and `out` is called. `recording` takes everything down.
pub fn start<R: Radio>(
    radio: impl FnOnce() -> R + Send + 'static,
    address: &str,
    clock: Clock,
    recording: Option<Recording>,
    out: impl FnMut(Out) + Send + 'static,
) -> std::io::Result<Handle> {
    let (messages, inbox) = channel();
    let (address, sender) = (address.to_owned(), messages.clone());
    let thread = std::thread::Builder::new().name("iphone-bt".into()).spawn(move || {
        let mut runner = Runner::new(radio(), &address, clock, sender, out);
        runner.recording = recording;
        run(runner, &inbox);
    })?;
    Ok(Handle { messages, thread: Some(thread) })
}

fn run<R: Radio>(mut runner: Runner<R>, inbox: &Receiver<Msg>) {
    loop {
        let message = match inbox.recv_timeout(runner.wait()) {
            Ok(message) => Some(message),
            Err(RecvTimeoutError::Timeout) => None,
            // It holds a sender itself, so this can't be.
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if !runner.step(message) {
            return;
        }
    }
}
