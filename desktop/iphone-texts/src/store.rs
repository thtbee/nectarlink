// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The texts at hand, as conversations. In memory only: an iPhone gives a PC
//! no history to go back to, and what it gave isn't kept on disk.

use std::collections::BTreeMap;

/// The most texts kept. The oldest go first.
const MOST: usize = 2000;
/// How many of a number's last digits tell two people apart, whatever country
/// or trunk prefix is written before them.
const TELLING: usize = 9;

#[derive(Clone, PartialEq, Eq, Default)]
pub struct Text {
    /// The iPhone's name for it.
    pub handle: String,
    /// The other person: a number, or for some a word or mail address.
    pub address: String,
    pub name: String,
    pub body: String,
    /// Unix milliseconds.
    pub date: i64,
    pub outgoing: bool,
    pub read: bool,
}

/// Never prints whom or what.
impl std::fmt::Debug for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Text")
            .field("handle", &self.handle)
            .field("date", &self.date)
            .field("outgoing", &self.outgoing)
            .field("read", &self.read)
            .finish_non_exhaustive()
    }
}

impl Text {
    pub fn thread(&self) -> String {
        thread_of(&self.address)
    }
}

/// The conversation with `address`, as a number in digits: the same for one
/// person's number however it's written.
pub fn thread_of(address: &str) -> String {
    let digits: String = address.chars().filter(char::is_ascii_digit).collect();
    let is_number = !address.chars().any(char::is_alphabetic) && !digits.is_empty();
    let telling = if is_number {
        digits[digits.len().saturating_sub(TELLING)..].to_owned()
    } else {
        address.trim().to_lowercase()
    };
    let hash = blake3::hash(telling.as_bytes());
    let number = u64::from_le_bytes(hash.as_bytes()[..8].try_into().expect("eight bytes"));
    // At most 15 digits, as the core takes them.
    (number % 1_000_000_000_000_000).to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thread {
    pub id: String,
    pub address: String,
    pub name: String,
    pub last: Text,
    pub unread: u32,
}

#[derive(Debug, Default)]
pub struct Store {
    /// By handle.
    texts: BTreeMap<String, Text>,
}

impl Store {
    pub fn has(&self, handle: &str) -> bool {
        self.texts.contains_key(handle)
    }

    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }

    /// Adds or replaces a text.
    pub fn put(&mut self, text: Text) {
        self.texts.insert(text.handle.clone(), text);
        while self.texts.len() > MOST {
            let oldest = self.texts.values().min_by_key(|t| t.date).map(|t| t.handle.clone());
            let Some(oldest) = oldest else { return };
            self.texts.remove(&oldest);
        }
    }

    /// A text sent from here, by the name this side gave it, once the iPhone
    /// lists it under its own.
    pub fn settle(&mut self, listed: &Text) {
        let same = |t: &Text| {
            t.outgoing
                && t.handle.starts_with(SENT_HERE)
                && t.body == listed.body
                && t.thread() == listed.thread()
                && (t.date - listed.date).abs() < 10 * 60 * 1000
        };
        let ours = self.texts.values().find(|t| same(t)).map(|t| t.handle.clone());
        if let Some(ours) = ours {
            self.texts.remove(&ours);
        }
    }

    /// Whether that was news.
    pub fn set_read(&mut self, handle: &str) -> bool {
        self.texts.get_mut(handle).is_some_and(|t| !std::mem::replace(&mut t.read, true))
    }

    /// The handles of a conversation's unread texts.
    pub fn unread(&self, thread: &str) -> Vec<String> {
        let unread = self.texts.values().filter(|t| !t.read && !t.outgoing && t.thread() == thread);
        unread.map(|t| t.handle.clone()).collect()
    }

    /// The latest conversations, newest first.
    pub fn threads(&self, limit: usize) -> Vec<Thread> {
        let mut threads: BTreeMap<String, Thread> = BTreeMap::new();
        for text in self.texts.values() {
            let id = text.thread();
            let thread = threads.entry(id.clone()).or_insert_with(|| Thread {
                id,
                address: text.address.clone(),
                name: String::new(),
                last: text.clone(),
                unread: 0,
            });
            if text.date > thread.last.date {
                thread.last = text.clone();
            }
            // How they write their own number is the better one to answer to.
            if !text.outgoing {
                thread.address.clone_from(&text.address);
            }
            if thread.name.is_empty() {
                thread.name.clone_from(&text.name);
            }
            thread.unread += u32::from(!text.read && !text.outgoing);
        }
        let mut threads: Vec<Thread> = threads.into_values().collect();
        threads.sort_by_key(|t| std::cmp::Reverse(t.last.date));
        threads.truncate(limit);
        threads
    }

    /// A conversation's texts before `before`, newest first.
    pub fn texts(&self, thread: &str, before: Option<i64>, limit: usize) -> Vec<Text> {
        let of = |t: &&Text| t.thread() == thread && before.is_none_or(|b| t.date < b);
        let mut texts: Vec<Text> = self.texts.values().filter(of).cloned().collect();
        texts.sort_by(|a, b| (b.date, &b.handle).cmp(&(a.date, &a.handle)));
        texts.truncate(limit);
        texts
    }
}

/// How the handle of a text sent from here starts, until the iPhone gives its own.
pub const SENT_HERE: &str = "here-";
