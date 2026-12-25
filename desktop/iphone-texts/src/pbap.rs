// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The iPhone's phone book: contacts and recent calls.

use crate::{
    Stream,
    obex::{self, Client, find_param, param},
    vcard,
};

const TARGET: [u8; 16] =
    [0x79, 0x61, 0x35, 0xF0, 0xF0, 0xC5, 0x11, 0xD8, 0x09, 0x66, 0x08, 0x00, 0x20, 0x0C, 0x9A, 0x66];
const KIND: &str = "x-bt/phonebook";
const CONTACTS: &str = "telecom/pb.vcf";
const CALLS: &str = "telecom/cch.vcf";

const MAX_COUNT: u8 = 0x04;
const OFFSET: u8 = 0x05;
const FIELDS: u8 = 0x06;
const FORMAT: u8 = 0x07;
const SIZE: u8 = 0x08;

/// Version, name, numbers, and when a call was: no pictures, notes or addresses.
const WANTED: u64 = 1 | 1 << 1 | 1 << 2 | 1 << 7 | 1 << 28;
/// Contacts asked for at a time, so no answer takes too long.
const PAGE: u16 = 500;
/// More than this is no phone book of a person's.
const MOST_CONTACTS: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    pub name: String,
    /// Each with its kind, as [`vcard::numbers`] gives them.
    pub numbers: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallKind {
    Incoming,
    Outgoing,
    Missed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub kind: CallKind,
    pub number: String,
    pub name: Option<String>,
    /// As the iPhone's own clock said, `YYYYMMDDTHHMMSS`; with a `Z` it's UTC.
    pub at: String,
}

/// The phone book, open.
#[derive(Debug)]
pub struct PhoneBook(Client);

impl PhoneBook {
    pub fn open(stream: Box<dyn Stream>) -> obex::Result<PhoneBook> {
        Client::connect(stream, &TARGET).map(PhoneBook)
    }

    fn page(&mut self, book: &str, offset: u16, count: u16) -> obex::Result<obex::Answer> {
        let mut params = Vec::new();
        param(&mut params, FIELDS, &WANTED.to_be_bytes());
        // vCard 3.0: always UTF-8.
        param(&mut params, FORMAT, &[1]);
        param(&mut params, MAX_COUNT, &count.to_be_bytes());
        param(&mut params, OFFSET, &offset.to_be_bytes());
        self.0.get(KIND, book, &params)
    }

    /// How many entries `book` has, where the iPhone says.
    fn size(&mut self, book: &str) -> obex::Result<Option<usize>> {
        let answer = self.page(book, 0, 0)?;
        let size = find_param(&answer.params, SIZE).and_then(|v| v.try_into().ok()).map(u16::from_be_bytes);
        Ok(size.map(usize::from))
    }

    /// Everyone in it with a name and a number.
    pub fn contacts(&mut self) -> obex::Result<Vec<Contact>> {
        let size = self.size(CONTACTS)?.unwrap_or(MOST_CONTACTS).min(MOST_CONTACTS);
        let mut contacts = Vec::new();
        let mut at = 0;
        while at < size {
            let offset = u16::try_from(at).unwrap_or(u16::MAX);
            let answer = self.page(CONTACTS, offset, PAGE)?;
            let cards = vcard::cards(&String::from_utf8_lossy(&answer.body));
            let count = cards.len();
            contacts.extend(cards.iter().filter_map(|c| contact(c)));
            at += count;
            if count < usize::from(PAGE) {
                break;
            }
        }
        Ok(contacts)
    }

    /// The latest `count` calls, newest first.
    pub fn calls(&mut self, count: u16) -> obex::Result<Vec<Call>> {
        let answer = self.page(CALLS, 0, count)?;
        let cards = vcard::cards(&String::from_utf8_lossy(&answer.body));
        Ok(cards.iter().filter_map(|c| call(c)).collect())
    }

    pub fn close(self) {
        self.0.end();
    }
}

fn contact(card: &[vcard::Line]) -> Option<Contact> {
    let numbers = vcard::numbers(card);
    // The first entry is the iPhone itself, and some have no number.
    (!numbers.is_empty()).then(|| Contact { name: vcard::name(card).unwrap_or_default(), numbers })
}

fn call(card: &[vcard::Line]) -> Option<Call> {
    let when = card.iter().find(|l| l.name == "X-IRMC-CALL-DATETIME")?;
    let says = |word: &str| when.params.iter().any(|p| p.strip_prefix("TYPE=").unwrap_or(p) == word);
    let kind = if says("MISSED") {
        CallKind::Missed
    } else if says("DIALED") {
        CallKind::Outgoing
    } else {
        CallKind::Incoming
    };
    // A withheld number comes empty.
    let number = vcard::numbers(card).into_iter().next().map(|(n, _)| n).unwrap_or_default();
    let name = vcard::name(card).filter(|n| *n != number);
    Some(Call { kind, number, name, at: when.value.trim().to_owned() })
}

#[cfg(any(test, feature = "fake"))]
pub(crate) const PBAP_TARGET: [u8; 16] = TARGET;
