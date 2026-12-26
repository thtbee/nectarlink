// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The iPhone's texts: what is there, one of them, a new one.

use crate::{
    Stream,
    message::{self, Message},
    obex::{self, Client, Error, To, param},
};

const TARGET: [u8; 16] =
    [0xBB, 0x58, 0x2B, 0x40, 0x42, 0x0C, 0x11, 0xDB, 0xB0, 0xDE, 0x08, 0x00, 0x20, 0x0C, 0x9A, 0x66];
/// Of the service the iPhone brings news to.
const NEWS_TARGET: [u8; 16] =
    [0xBB, 0x58, 0x2B, 0x41, 0x42, 0x0C, 0x11, 0xDB, 0xB0, 0xDE, 0x08, 0x00, 0x20, 0x0C, 0x9A, 0x66];

const LISTING: &str = "x-bt/MAP-msg-listing";
const MESSAGE: &str = "x-bt/message";
const STATUS: &str = "x-bt/messageStatus";
const REGISTRATION: &str = "x-bt/MAP-NotificationRegistration";

const MAX_COUNT: u8 = 0x01;
const OFFSET: u8 = 0x02;
const ATTACHMENT: u8 = 0x0A;
const TRANSPARENT: u8 = 0x0B;
const RETRY: u8 = 0x0C;
const NOTIFY: u8 = 0x0E;
const FIELDS: u8 = 0x10;
const SUBJECT_LENGTH: u8 = 0x13;
const CHARSET: u8 = 0x14;
const INDICATOR: u8 = 0x17;
const VALUE: u8 = 0x18;

/// Subject, date, sender and recipient with name and address, kind, size,
/// whether it's text, read and sent.
const WANTED: u32 = 0x1 | 0x2 | 0x4 | 0x8 | 0x10 | 0x20 | 0x40 | 0x80 | 0x100 | 0x800 | 0x1000;
/// The longest beginning of a text a list may carry.
const LONGEST_SUBJECT: u8 = 255;

/// The folders looked into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folder {
    Inbox,
    Sent,
}

impl Folder {
    const fn name(self) -> &'static str {
        match self {
            Folder::Inbox => "inbox",
            Folder::Sent => "sent",
        }
    }
}

/// A text as a list has it.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Entry {
    pub handle: String,
    /// The text, or its beginning.
    pub subject: String,
    /// Bytes of the whole text, 0 when it isn't said.
    pub size: usize,
    /// `YYYYMMDDTHHMMSS` on the iPhone's clock, or with an offset after it.
    pub date: String,
    pub sender: (String, String),
    pub recipient: (String, String),
    pub read: bool,
}

/// Never prints whom or what.
impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry")
            .field("handle", &self.handle)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// The iPhone's texts, open.
#[derive(Debug)]
pub struct Mailbox(Client);

impl Mailbox {
    /// Opens it, and stands in `telecom/msg`, where the folders are.
    pub fn open(stream: Box<dyn Stream>) -> obex::Result<Mailbox> {
        let mut client = Client::connect(stream, &TARGET)?;
        client.go(To::Top)?;
        client.go(To::Into("telecom"))?;
        client.go(To::Into("msg"))?;
        Ok(Mailbox(client))
    }

    /// The latest `count` texts of `folder`, newest first.
    pub fn list(&mut self, folder: Folder, count: u16) -> obex::Result<Vec<Entry>> {
        let mut params = Vec::new();
        param(&mut params, MAX_COUNT, &count.to_be_bytes());
        param(&mut params, OFFSET, &[0, 0]);
        param(&mut params, SUBJECT_LENGTH, &[LONGEST_SUBJECT]);
        param(&mut params, FIELDS, &WANTED.to_be_bytes());
        let answer = self.0.get(LISTING, folder.name(), &params)?;
        Ok(entries(&String::from_utf8_lossy(&answer.body)))
    }

    pub fn read(&mut self, handle: &str) -> obex::Result<Message> {
        let mut params = Vec::new();
        param(&mut params, ATTACHMENT, &[0]);
        // UTF-8.
        param(&mut params, CHARSET, &[1]);
        let answer = self.0.get(MESSAGE, handle, &params)?;
        message::read(&answer.body).ok_or(Error::Strange("no text in the message"))
    }

    /// Sends `text` to `to`; the new text's handle, where the iPhone says.
    /// `None` when `to` isn't a number.
    pub fn send(&mut self, to: &str, text: &str) -> Option<obex::Result<Option<String>>> {
        let body = message::compose(to, text)?;
        let mut params = Vec::new();
        // Kept among the sent ones, and tried again without a network.
        param(&mut params, TRANSPARENT, &[0]);
        param(&mut params, RETRY, &[1]);
        param(&mut params, CHARSET, &[1]);
        Some(self.0.put(MESSAGE, "outbox", &params, &body).map(|a| a.name.filter(|n| !n.is_empty())))
    }

    /// Asks for the text to count as read. An iPhone may take this and do nothing.
    pub fn mark_read(&mut self, handle: &str) -> obex::Result<()> {
        let mut params = Vec::new();
        param(&mut params, INDICATOR, &[0]);
        param(&mut params, VALUE, &[1]);
        self.0.put(STATUS, handle, &params, b"0").map(drop)
    }

    /// Asks the iPhone to say when something changes, for as long as this
    /// stays open. It connects to this PC's own service for that ([`hear`]).
    pub fn ask_for_news(&mut self) -> obex::Result<()> {
        let mut params = Vec::new();
        param(&mut params, NOTIFY, &[1]);
        self.0.put(REGISTRATION, "", &params, b"0").map(drop)
    }

    pub fn close(self) {
        self.0.end();
    }
}

/// Listens to an iPhone that connected to bring news, until it leaves. What
/// changed is looked up anyway, so `news` only hears that something did.
pub fn hear(stream: &mut dyn Stream, mut news: impl FnMut()) -> obex::Result<()> {
    obex::serve(stream, &NEWS_TARGET, |report| {
        if elements(&String::from_utf8_lossy(&report.body), "event").next().is_some() {
            news();
        }
    })
}

// ---- The lists: flat XML ----

fn entries(xml: &str) -> Vec<Entry> {
    let entry = |element: &str| {
        let value = |name: &str| attribute(element, name).unwrap_or_default();
        let handle = value("handle");
        // It goes back as a name: nothing but its digits.
        let is_handle = (1..=40).contains(&handle.len()) && handle.bytes().all(|b| b.is_ascii_hexdigit());
        is_handle.then(|| Entry {
            subject: value("subject"),
            size: value("size").parse().unwrap_or(0),
            date: value("datetime"),
            sender: (value("sender_name"), value("sender_addressing")),
            recipient: (value("recipient_name"), value("recipient_addressing")),
            read: value("read").eq_ignore_ascii_case("yes"),
            handle,
        })
    };
    elements(xml, "msg").filter_map(entry).collect()
}

/// What is between `<name ` and `>` for each such element. A `>` inside quotes
/// is text.
fn elements<'a>(xml: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    let mut rest = xml;
    std::iter::from_fn(move || {
        loop {
            let after = &rest[rest.find('<')? + 1..];
            let mut quote = None;
            let end = after.char_indices().find(|(_, c)| {
                match quote {
                    Some(q) if q == *c => quote = None,
                    Some(_) => {}
                    None if matches!(c, '"' | '\'') => quote = Some(*c),
                    None => return *c == '>',
                }
                false
            });
            let end = end?.0;
            let element = &after[..end];
            rest = &after[end + 1..];
            if let Some(attributes) = element.strip_prefix(name)
                && attributes.starts_with(|c: char| c.is_whitespace())
            {
                return Some(attributes);
            }
        }
    })
}

/// The value of attribute `name`, unescaped.
fn attribute(element: &str, name: &str) -> Option<String> {
    let mut rest = element;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        let equals = rest.find('=')?;
        let key = rest[..equals].trim();
        let value = rest[equals + 1..].trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let value = &value[1..];
        let end = value.find(quote)?;
        if key == name {
            return Some(unescape(&value[..end]));
        }
        rest = &value[end + 1..];
    }
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // Names and numbers are short; anything else is an "&" someone wrote.
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(i, _)| i);
        let known = end.and_then(|end| {
            let name = &rest[1..end];
            let number = || {
                let digits = name.strip_prefix('#')?;
                let code = match digits.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => digits.parse(),
                };
                char::from_u32(code.ok()?)
            };
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => number(),
            };
            Some((c?, end + 1))
        });
        match known {
            Some((c, length)) => {
                out.push(c);
                rest = &rest[length..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// `YYYYMMDDTHHMMSS`, with `Z` or an offset after it or on the iPhone's own
/// clock, as Unix milliseconds. `offset_ms` is that clock's distance from UTC
/// at a local time given in milliseconds.
pub fn when(text: &str, offset_ms: impl Fn(i64) -> i64) -> Option<i64> {
    let text = text.trim();
    let number = |range: std::ops::Range<usize>| -> Option<i64> {
        let digits = text.get(range)?;
        digits.bytes().all(|b| b.is_ascii_digit()).then(|| digits.parse().ok())?
    };
    if !matches!(text.as_bytes().get(8), Some(b'T' | b't')) {
        return None;
    }
    let (year, month, day) = (number(0..4)?, number(4..6)?, number(6..8)?);
    let (hour, minute) = (number(9..11)?, number(11..13)?);
    let second = number(13..15).unwrap_or(0);
    let real =
        (1..=12).contains(&month) && (1..=31).contains(&day) && hour < 24 && minute < 60 && second < 61;
    if !real {
        return None;
    }
    // Days since 1970 of a civil date, with the year starting in March.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let days =
        era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + (153 * m + 2) / 5 + day - 1 - 719_468;
    let local = (days * 86_400 + hour * 3600 + minute * 60 + second) * 1000;
    let rest = text.get(15..).unwrap_or("");
    let offset = match rest.as_bytes().first() {
        Some(b'Z' | b'z') => 0,
        Some(sign @ (b'+' | b'-')) => {
            let minutes = number(16..18)? * 60 + number(18..20).unwrap_or(0);
            minutes * 60_000 * if *sign == b'-' { -1 } else { 1 }
        }
        _ => offset_ms(local),
    };
    Some(local - offset)
}

#[cfg(any(test, feature = "fake"))]
pub(crate) const MAP_TARGET: [u8; 16] = TARGET;
#[cfg(any(test, feature = "fake"))]
pub(crate) const MNS_TARGET: [u8; 16] = NEWS_TARGET;
