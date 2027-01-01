// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Keeps one iPhone's texts at hand, on a thread of its own: opens its
//! mailbox, looks for new ones when something says there may be, sends, and
//! fetches contacts and calls when asked.

use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use crate::{
    Door, Reach, ReachError,
    map::{Entry, Folder, Mailbox, when},
    obex,
    pbap::{Call, Contact, PhoneBook},
    store::{SENT_HERE, Store, Text},
};

/// How long to wait before the next try to open the mailbox.
const AGAIN: [Duration; 5] = [
    Duration::from_secs(15),
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(2 * 60),
    Duration::from_secs(5 * 60),
];
/// How often the mailbox is looked into without a sign: the iPhone says when a
/// text comes, and this finds out when that stopped working.
const LOOK_EVERY: Duration = Duration::from_secs(3 * 60);
/// How many of the latest texts are looked at, the first time and then.
const FIRST: u16 = 200;
const LATEST: u16 = 40;
/// Calls asked for.
const CALLS: u16 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Starting,
    NotPaired,
    /// Out of reach, or its Bluetooth is off.
    Away,
    /// In reach, but it doesn't give this PC its texts.
    NotAllowed,
    On,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    State(State),
    /// What's at hand changed; `new` came in just now, oldest first. Empty for
    /// what was there before, and for what was read.
    Changed {
        new: Vec<Text>,
    },
}

/// Why something asked for wasn't done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failed {
    Away,
    NotAllowed,
    /// That's no number a text can go to.
    NotANumber,
    /// The iPhone said no.
    Refused,
}

type Done<T> = Box<dyn FnOnce(Result<T, Failed>) + Send>;

enum Job {
    /// Something may be new.
    Look,
    /// The user or the system says it may work now.
    Retry,
    Send {
        to: String,
        body: String,
        done: Done<()>,
    },
    MarkRead {
        thread: String,
    },
    Contacts(Done<Vec<Contact>>),
    Calls(Done<Vec<Call>>),
    Stop,
}

/// This PC's clock.
pub struct Clock {
    pub unix_ms: Box<dyn Fn() -> i64 + Send>,
    /// How far this PC's time zone is from UTC at a local time, both in
    /// milliseconds. The iPhone's own zone isn't said, and is taken for it.
    pub offset_ms: Box<dyn Fn(i64) -> i64 + Send>,
}

impl std::fmt::Debug for Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Clock")
    }
}

/// One iPhone's texts. They stop with the last of these.
#[derive(Clone)]
pub struct Handle {
    jobs: Sender<Job>,
    store: Arc<Mutex<Store>>,
}

impl std::fmt::Debug for Handle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Handle")
    }
}

fn lock(store: &Mutex<Store>) -> MutexGuard<'_, Store> {
    store.lock().unwrap_or_else(|e| e.into_inner())
}

impl Handle {
    /// The texts at hand.
    pub fn store(&self) -> MutexGuard<'_, Store> {
        lock(&self.store)
    }

    fn job(&self, job: Job) {
        // One that ended drops the job, and whoever asked hears nothing: the
        // caller's channel closes.
        let _ = self.jobs.send(job);
    }

    /// Something may be new: the iPhone said so, here or as a notification.
    pub fn look(&self) {
        self.job(Job::Look);
    }

    pub fn retry(&self) {
        self.job(Job::Retry);
    }

    pub fn send(&self, to: String, body: String, done: impl FnOnce(Result<(), Failed>) + Send + 'static) {
        self.job(Job::Send { to, body, done: Box::new(done) });
    }

    /// Counts a conversation as read here, and asks the iPhone to.
    pub fn mark_read(&self, thread: String) {
        self.job(Job::MarkRead { thread });
    }

    pub fn contacts(&self, done: impl FnOnce(Result<Vec<Contact>, Failed>) + Send + 'static) {
        self.job(Job::Contacts(Box::new(done)));
    }

    pub fn calls(&self, done: impl FnOnce(Result<Vec<Call>, Failed>) + Send + 'static) {
        self.job(Job::Calls(Box::new(done)));
    }

    pub fn stop(&self) {
        self.job(Job::Stop);
    }
}

/// Starts keeping the texts of the iPhone at `address`. `out` is called on the
/// thread this runs on, and mustn't wait.
pub fn start(
    reach: Box<dyn Reach>,
    address: &str,
    clock: Clock,
    out: impl FnMut(Out) + Send + 'static,
) -> std::io::Result<Handle> {
    let (jobs, inbox) = mpsc::channel();
    let store = Arc::new(Mutex::new(Store::default()));
    let runner = Runner {
        reach,
        address: address.to_owned(),
        clock,
        out: Box::new(out),
        store: store.clone(),
        mailbox: None,
        state: State::Starting,
        tries: 0,
        first: true,
        sent: 0,
    };
    std::thread::Builder::new().name("iphone-texts".into()).spawn(move || runner.run(&inbox))?;
    Ok(Handle { jobs, store })
}

struct Runner {
    reach: Box<dyn Reach>,
    address: String,
    clock: Clock,
    out: Box<dyn FnMut(Out) + Send>,
    store: Arc<Mutex<Store>>,
    mailbox: Option<Mailbox>,
    state: State,
    /// Tries to open it that failed in a row.
    tries: usize,
    /// Nothing was looked at yet: what's there isn't new.
    first: bool,
    /// Texts sent from here.
    sent: u64,
}

impl Runner {
    fn run(mut self, inbox: &Receiver<Job>) {
        let mut next = Instant::now();
        loop {
            let job = match inbox.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(Job::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(job) => job,
                Err(RecvTimeoutError::Timeout) => Job::Look,
            };
            match job {
                Job::Look | Job::Retry | Job::Stop => {
                    let _ = self.look();
                    // Only a look puts off the next one: whatever else is asked
                    // for mustn't hold up new texts.
                    next = Instant::now()
                        + if self.mailbox.is_some() {
                            LOOK_EVERY
                        } else {
                            AGAIN[self.tries.saturating_sub(1).min(AGAIN.len() - 1)]
                        };
                }
                Job::Send { to, body, done } => done(self.send(&to, &body)),
                Job::MarkRead { thread } => self.mark_read(&thread),
                Job::Contacts(done) => done(self.book(PhoneBook::contacts)),
                Job::Calls(done) => done(self.book(|b| b.calls(CALLS))),
            }
        }
        if let Some(mailbox) = self.mailbox.take() {
            mailbox.close();
        }
    }

    fn says(&mut self, state: State) {
        if self.state != state {
            self.state = state;
            (self.out)(Out::State(state));
        }
    }

    fn cant(&mut self, why: ReachError) -> Failed {
        let (state, failed) = match why {
            ReachError::NotPaired => (State::NotPaired, Failed::Away),
            ReachError::Away => (State::Away, Failed::Away),
            ReachError::NotAllowed => (State::NotAllowed, Failed::NotAllowed),
            ReachError::Failed(why) => {
                tracing::debug!(why, "no link to an iPhone's texts");
                (State::Away, Failed::Away)
            }
        };
        self.says(state);
        failed
    }

    fn mailbox(&mut self) -> Result<&mut Mailbox, Failed> {
        if self.mailbox.is_none() {
            self.tries += 1;
            let stream = match self.reach.open(&self.address, Door::Messages) {
                Ok(stream) => stream,
                Err(why) => return Err(self.cant(why)),
            };
            let mut mailbox = match Mailbox::open(stream) {
                Ok(mailbox) => mailbox,
                Err(e) => {
                    tracing::debug!(error = %e, "an iPhone's mailbox didn't open");
                    let refused = matches!(e, obex::Error::Refused(_));
                    return Err(self.cant(if refused { ReachError::NotAllowed } else { ReachError::Away }));
                }
            };
            // Without it new texts are found by the notifications, or a look.
            if let Err(e) = mailbox.ask_for_news() {
                tracing::debug!(error = %e, "an iPhone doesn't say when texts come");
            }
            self.mailbox = Some(mailbox);
            self.tries = 0;
            self.says(State::On);
        }
        self.mailbox.as_mut().ok_or(Failed::Away)
    }

    /// What `result` says about the link: one that ended is let go of.
    fn went<T>(&mut self, result: obex::Result<T>) -> Result<T, Failed> {
        result.map_err(|e| {
            if e.ends_it() {
                tracing::debug!(error = %e, "the link to an iPhone's texts ended");
                self.mailbox = None;
                self.says(State::Away);
                Failed::Away
            } else {
                Failed::Refused
            }
        })
    }

    fn look(&mut self) -> Result<(), Failed> {
        let count = if self.first { FIRST } else { LATEST };
        let inbox = self.mailbox()?.list(Folder::Inbox, count);
        let inbox = self.went(inbox)?;
        // Not every iPhone shows what was sent.
        let sent = self.mailbox()?.list(Folder::Sent, count);
        let sent = match self.went(sent) {
            Err(Failed::Refused) => Vec::new(),
            other => other?,
        };
        let (mut new, mut changed) = (Vec::new(), false);
        for (entry, outgoing) in inbox.iter().map(|e| (e, false)).chain(sent.iter().map(|e| (e, true))) {
            if lock(&self.store).has(&entry.handle) {
                // Read here stays read here: an iPhone may not take our word for it.
                changed |= entry.read && lock(&self.store).set_read(&entry.handle);
                continue;
            }
            let text = self.text(entry, outgoing)?;
            let mut store = lock(&self.store);
            if outgoing {
                store.settle(&text);
            } else if !self.first && !text.read {
                new.push(text.clone());
            }
            store.put(text);
            changed = true;
        }
        self.first = false;
        new.sort_by_key(|t| t.date);
        if changed {
            (self.out)(Out::Changed { new });
        }
        Ok(())
    }

    /// The whole of a listed text.
    fn text(&mut self, entry: &Entry, outgoing: bool) -> Result<Text, Failed> {
        let mut body = entry.subject.clone();
        let (mut name, mut address) = if outgoing { &entry.recipient } else { &entry.sender }.clone();
        if entry.size > body.len() || body.is_empty() || address.is_empty() {
            let whole = self.mailbox()?.read(&entry.handle);
            match self.went(whole) {
                Ok(whole) => {
                    body = whole.text;
                    let other = if outgoing { whole.to.into_iter().next() } else { whole.from };
                    if let Some((n, a)) = other {
                        address = if address.is_empty() { a } else { address };
                        name = if name.is_empty() { n } else { name };
                    }
                }
                // Its beginning is better than nothing.
                Err(Failed::Refused) => {}
                Err(e) => return Err(e),
            }
        }
        let now = (self.clock.unix_ms)();
        let date = when(&entry.date, &self.clock.offset_ms).unwrap_or(now);
        // A name that's only the number again says nothing.
        let name = if name == address { String::new() } else { name };
        Ok(Text {
            handle: entry.handle.clone(),
            address,
            name,
            body,
            date,
            outgoing,
            read: entry.read || outgoing,
        })
    }

    fn send(&mut self, to: &str, body: &str) -> Result<(), Failed> {
        let sent = self.mailbox()?.send(to, body).ok_or(Failed::NotANumber)?;
        let handle = self.went(sent)?;
        self.sent += 1;
        let text = Text {
            handle: handle.unwrap_or_else(|| format!("{SENT_HERE}{}", self.sent)),
            address: to.to_owned(),
            name: String::new(),
            body: body.to_owned(),
            date: (self.clock.unix_ms)(),
            outgoing: true,
            read: true,
        };
        lock(&self.store).put(text);
        (self.out)(Out::Changed { new: Vec::new() });
        Ok(())
    }

    fn mark_read(&mut self, thread: &str) {
        let unread = lock(&self.store).unread(thread);
        if unread.is_empty() {
            return;
        }
        for handle in &unread {
            lock(&self.store).set_read(handle);
        }
        (self.out)(Out::Changed { new: Vec::new() });
        for handle in &unread {
            let Ok(mailbox) = self.mailbox() else { return };
            let said = mailbox.mark_read(handle);
            // One that won't isn't asked about the others.
            if self.went(said).is_err() {
                return;
            }
        }
    }

    /// Opens the phone book for one question.
    fn book<T>(&mut self, ask: impl FnOnce(&mut PhoneBook) -> obex::Result<T>) -> Result<T, Failed> {
        let stream = self.reach.open(&self.address, Door::PhoneBook).map_err(|why| match why {
            ReachError::NotAllowed => Failed::NotAllowed,
            _ => Failed::Away,
        })?;
        let failed = |e: obex::Error| match e {
            obex::Error::Refused(_) => Failed::NotAllowed,
            _ => Failed::Away,
        };
        let mut book = PhoneBook::open(stream).map_err(failed)?;
        let answer = ask(&mut book).map_err(failed);
        book.close();
        answer
    }
}
