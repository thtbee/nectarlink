// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The Apple Notification Center Service's bytes: what the iPhone sends when
//! a notification comes, changes or goes ([`event`]), the commands that ask
//! for more ([`notification_attributes`], [`app_name`]) or act on it
//! ([`perform`]), and the answers, which come in pieces ([`Answer`]).

/// What happened to a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Happened {
    Added,
    Modified,
    Removed,
}

/// The categories that matter here; the others are ordinary notifications.
pub mod category {
    pub const INCOMING_CALL: u8 = 1;
    pub const MISSED_CALL: u8 = 2;
    /// A call going on. Apple's list ends at 11 and calls the rest reserved;
    /// iPhones are reported to send this one.
    pub const ACTIVE_CALL: u8 = 12;
}

/// The event flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags(pub u8);

impl Flags {
    pub const SILENT: u8 = 1 << 0;
    pub const IMPORTANT: u8 = 1 << 1;
    /// It was there before this connection.
    pub const PRE_EXISTING: u8 = 1 << 2;
    pub const POSITIVE_ACTION: u8 = 1 << 3;
    pub const NEGATIVE_ACTION: u8 = 1 << 4;

    pub const fn has(self, flag: u8) -> bool {
        self.0 & flag != 0
    }
}

/// One value of the Notification Source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub happened: Happened,
    pub flags: Flags,
    pub category: u8,
    /// How many the iPhone shows in that category.
    pub count: u8,
    /// The iPhone's number for it, in this connection only.
    pub uid: u32,
}

/// Reads a Notification Source value. `None` for one that is too short, or an
/// event this doesn't know.
pub fn event(value: &[u8]) -> Option<Event> {
    let [id, flags, category, count, uid @ ..] = value.get(..8)? else { return None };
    let happened = match id {
        0 => Happened::Added,
        1 => Happened::Modified,
        2 => Happened::Removed,
        _ => return None,
    };
    let uid = u32::from_le_bytes(uid.try_into().ok()?);
    Some(Event { happened, flags: Flags(*flags), category: *category, count: *count, uid })
}

/// What can be asked about a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Attribute {
    App = 0,
    Title = 1,
    Subtitle = 2,
    Message = 3,
    Date = 5,
    PositiveLabel = 6,
    NegativeLabel = 7,
}

impl Attribute {
    /// The most bytes of it that are asked for. Those without a limit in the
    /// command are short; an answer that claims more isn't one.
    pub const fn limit(self) -> u16 {
        match self {
            Attribute::Title | Attribute::Subtitle => 512,
            Attribute::Message => 4096,
            Attribute::App | Attribute::Date | Attribute::PositiveLabel | Attribute::NegativeLabel => 1024,
        }
    }

    const fn is_limited(self) -> bool {
        matches!(self, Attribute::Title | Attribute::Subtitle | Attribute::Message)
    }
}

const GET_NOTIFICATION: u8 = 0;
const GET_APP: u8 = 1;
const PERFORM: u8 = 2;
/// An app's name as people know it.
const DISPLAY_NAME: u8 = 0;
const APP_NAME_LIMIT: u16 = 1024;

/// The Control Point command that asks for `attributes` of notification `uid`.
pub fn notification_attributes(uid: u32, attributes: &[Attribute]) -> Vec<u8> {
    let mut command = vec![GET_NOTIFICATION];
    command.extend(uid.to_le_bytes());
    for a in attributes {
        command.push(*a as u8);
        if a.is_limited() {
            command.extend(a.limit().to_le_bytes());
        }
    }
    command
}

/// The Control Point command that asks for the name of the app `id`.
pub fn app_name(id: &str) -> Vec<u8> {
    let mut command = vec![GET_APP];
    command.extend(id.bytes().filter(|b| *b != 0));
    command.extend([0, DISPLAY_NAME]);
    command
}

/// Which of a notification's two actions to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Action {
    Positive = 0,
    Negative = 1,
}

/// The Control Point command that runs `action` of notification `uid`.
pub fn perform(uid: u32, action: Action) -> Vec<u8> {
    let mut command = vec![PERFORM];
    command.extend(uid.to_le_bytes());
    command.push(action as u8);
    command
}

/// The errors ANCS answers a command with.
pub mod error {
    pub const UNKNOWN_COMMAND: u8 = 0xA0;
    pub const INVALID_COMMAND: u8 = 0xA1;
    /// It names something that isn't there (any more).
    pub const INVALID_PARAMETER: u8 = 0xA2;
    pub const ACTION_FAILED: u8 = 0xA3;
}

/// How far an [`Answer`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// More has to come.
    More,
    /// The values, in the order they were asked for. An empty one is missing.
    Done(Vec<String>),
    /// Not the answer to what was asked: nothing of it can be used.
    Wrong,
}

/// Puts the answer to one command together. It comes in pieces as long as the
/// connection carries, cut anywhere.
#[derive(Debug)]
pub struct Answer {
    /// How it must start: the command and what it was about.
    head: Vec<u8>,
    /// What was asked for, with the most bytes each may have.
    asked: Vec<(u8, u16)>,
    got: Vec<u8>,
}

impl Answer {
    pub fn to_notification(uid: u32, attributes: &[Attribute]) -> Answer {
        let mut head = vec![GET_NOTIFICATION];
        head.extend(uid.to_le_bytes());
        Answer { head, asked: attributes.iter().map(|a| (*a as u8, a.limit())).collect(), got: Vec::new() }
    }

    pub fn to_app(id: &str) -> Answer {
        let mut head = app_name(id);
        head.pop();
        Answer { head, asked: vec![(DISPLAY_NAME, APP_NAME_LIMIT)], got: Vec::new() }
    }

    /// Whether any of it came.
    pub fn has_begun(&self) -> bool {
        !self.got.is_empty()
    }

    /// Takes the next piece. One that can't start this answer is left out: the
    /// rest of an earlier answer, given up on.
    pub fn push(&mut self, piece: &[u8]) -> Progress {
        if self.got.is_empty() {
            let n = piece.len().min(self.head.len());
            if piece[..n] != self.head[..n] {
                return Progress::More;
            }
        }
        self.got.extend_from_slice(piece);
        self.read()
    }

    fn read(&self) -> Progress {
        let n = self.got.len().min(self.head.len());
        if self.got[..n] != self.head[..n] {
            return Progress::Wrong;
        }
        let Some(mut rest) = self.got.get(self.head.len()..) else { return Progress::More };
        let mut values = Vec::with_capacity(self.asked.len());
        for (id, limit) in &self.asked {
            let Some(got) = rest.first() else { return Progress::More };
            if got != id {
                return Progress::Wrong;
            }
            let Some(len) = rest.get(1..3) else { return Progress::More };
            let len = u16::from_le_bytes([len[0], len[1]]);
            if len > *limit {
                return Progress::Wrong;
            }
            let Some(value) = rest.get(3..3 + usize::from(len)) else { return Progress::More };
            values.push(crate::text(value));
            rest = &rest[3 + usize::from(len)..];
        }
        Progress::Done(values)
    }
}
