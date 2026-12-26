// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What comes over Bluetooth as what any phone sends.

use std::collections::BTreeMap;

use nectarlink_core::{CallLogEntry, Contact, ContactNumber, Error, SmsMessage, SmsThread};
use nectarlink_iphone_texts::{
    map::when,
    pbap::{self, CallKind},
    runner::Failed,
    store::{Text, Thread},
};

pub fn error(failed: Failed) -> Error {
    match failed {
        Failed::Away => Error::Offline,
        Failed::NotAllowed => Error::Denied,
        Failed::NotANumber | Failed::Refused => Error::Unsupported,
    }
}

/// `names` has the phone book's, by conversation.
pub fn thread(thread: Thread, names: &BTreeMap<String, String>) -> SmsThread {
    let name = names.get(&thread.id).cloned().unwrap_or(thread.name);
    SmsThread {
        id: thread.id,
        addresses: vec![thread.address],
        names: if name.is_empty() { Vec::new() } else { vec![name] },
        snippet: thread.last.body,
        date: thread.last.date,
        unread: thread.unread,
        fresh: None,
        photo: None,
    }
}

pub fn message(text: Text) -> SmsMessage {
    SmsMessage {
        thread: text.thread(),
        id: format!("map:{}", text.handle),
        address: text.address,
        body: text.body,
        date: text.date,
        outgoing: text.outgoing,
        status: text.outgoing.then(|| "sent".to_owned()),
        parts: Vec::new(),
        sim: None,
    }
}

pub fn contacts(all: Vec<pbap::Contact>) -> Vec<Contact> {
    let label = |kind: &str| match kind {
        "CELL" | "IPHONE" => Some("mobile"),
        "HOME" => Some("home"),
        "WORK" => Some("work"),
        "FAX" => Some("fax"),
        _ => None,
    };
    let number =
        |(number, kind): (String, String)| ContactNumber { number, label: label(&kind).map(str::to_owned) };
    let contact = |(at, c): (usize, pbap::Contact)| Contact {
        id: format!("pbap:{at}"),
        name: c.name,
        numbers: c.numbers.into_iter().map(number).collect(),
        starred: false,
        photo: None,
    };
    all.into_iter().enumerate().map(contact).collect()
}

/// Calls, newest first. How long one was isn't said.
pub fn calls(all: Vec<pbap::Call>, offset_ms: &dyn Fn(i64) -> i64) -> Vec<CallLogEntry> {
    let call = |(at, c): (usize, pbap::Call)| {
        Some(CallLogEntry {
            id: format!("pbap:{}:{at}", c.at),
            number: c.number,
            name: c.name,
            direction: match c.kind {
                CallKind::Incoming => "incoming",
                CallKind::Outgoing => "outgoing",
                CallKind::Missed => "missed",
            }
            .to_owned(),
            date: when(&c.at, offset_ms)?,
            duration: 0,
            photo: None,
        })
    };
    let mut calls: Vec<CallLogEntry> = all.into_iter().enumerate().filter_map(call).collect();
    calls.sort_by_key(|c| std::cmp::Reverse(c.date));
    calls
}
