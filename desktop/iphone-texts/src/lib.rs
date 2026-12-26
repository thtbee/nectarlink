// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What an iPhone gives a computer it is paired with over classic Bluetooth,
//! as it gives a car: its texts ([`map`], Message Access Profile), its
//! contacts and recent calls ([`pbap`], Phone Book Access Profile). Both speak
//! OBEX ([`obex`]) over a plain stream.
//!
//! No system code. [`runner`] keeps one iPhone's texts at hand through a
//! [`Reach`], which Windows and Linux each implement. The pretend iPhone in
//! `fake` is one too, so everything above the real one is tested without
//! Bluetooth.
//!
//! Written from the Bluetooth SIG's public specifications: "Message Access
//! Profile" 1.4, "Phone Book Access Profile" 1.2, and OBEX as "Generic Object
//! Exchange Profile" describes it; vCard from RFC 2426.

pub mod map;
pub mod message;
pub mod obex;
pub mod pbap;
pub mod runner;
pub mod store;
pub mod vcard;

#[cfg(any(test, feature = "fake"))]
pub mod fake;

#[cfg(test)]
mod tests;

use std::io::{Read, Write};

/// A link to one of the iPhone's services. A read that gets nothing for
/// [`ANSWER_WITHIN`] fails: whoever makes the link sees to that.
pub trait Stream: Read + Write + Send {}

impl<T: Read + Write + Send> Stream for T {}

/// How long an iPhone may take for one answer.
pub const ANSWER_WITHIN: std::time::Duration = std::time::Duration::from_secs(20);

/// The services of an iPhone, by the Bluetooth SIG's short numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Door {
    /// Message Access Server.
    Messages,
    /// Phonebook Access, Phonebook Server Equipment.
    PhoneBook,
}

impl Door {
    pub const fn uuid16(self) -> u16 {
        match self {
            Door::Messages => 0x1132,
            Door::PhoneBook => 0x112F,
        }
    }
}

/// The service this PC has, which the iPhone connects to when a text comes:
/// Message Notification Server.
pub const NEWS_UUID16: u16 = 0x1133;

/// Why there's no link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReachError {
    /// It isn't paired with this PC, or not the classic way.
    NotPaired,
    /// It isn't near, or its Bluetooth is off.
    Away,
    /// It has no such service, or doesn't give it to this PC: its user turns
    /// that on in Settings › Bluetooth.
    NotAllowed,
    /// For the log.
    Failed(String),
}

/// This PC's Bluetooth, as far as links to one iPhone go.
pub trait Reach: Send {
    /// Opens `door` of the iPhone at `address`. Blocks until it did or can't.
    fn open(&mut self, address: &str, door: Door) -> Result<Box<dyn Stream>, ReachError>;
}
