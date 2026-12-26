// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What a system's Bluetooth has to do for [`crate::runner`]: hold a link to
//! one paired iPhone and run one [`Op`] at a time on it. Windows, Linux and
//! the pretend iPhone each have one.

use std::sync::Arc;

use crate::{
    Channel,
    session::{Fault, Op},
};

/// This PC's Bluetooth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adapter {
    Missing,
    Off,
    On,
}

/// What a link says by itself.
#[derive(Clone, PartialEq, Eq)]
pub enum Heard {
    Connected(bool),
    /// The iPhone's services came or went, or Bluetooth lost track of them.
    ServicesChanged,
    Value(Channel, Vec<u8>),
}

/// Never prints a value: it can be part of a message.
impl std::fmt::Debug for Heard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Heard::Connected(on) => write!(f, "Connected({on})"),
            Heard::ServicesChanged => write!(f, "ServicesChanged"),
            Heard::Value(channel, value) => write!(f, "Value({channel:?}, {} bytes)", value.len()),
        }
    }
}

/// Where a link says it. Called from any thread; never waits.
pub type Tell = Arc<dyn Fn(Heard) + Send + Sync>;

/// Why there's no link to an iPhone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// It isn't paired with this PC (any more).
    NotPaired,
    /// For the log.
    Failed(String),
}

pub trait Radio {
    fn adapter(&mut self) -> Adapter;

    /// Starts keeping a link to the paired iPhone with this Bluetooth address.
    /// It needn't be in reach.
    fn open(&mut self, address: &str, tell: Tell) -> Result<Box<dyn Link>, OpenError>;
}

/// A link to one iPhone, in reach or not. Dropping it lets go of the iPhone.
pub trait Link: Send {
    fn is_connected(&self) -> bool;

    /// Tries to reach the iPhone now. Whether it did shows in
    /// [`Link::is_connected`] or comes as [`Heard::Connected`].
    fn reach(&mut self);

    /// Which characteristics the iPhone has; `fresh` asks the iPhone rather
    /// than what the system remembers of it. What was listened to before ends.
    fn look(&mut self, fresh: bool) -> Result<Vec<Channel>, Fault>;

    /// Runs `op` to its end; what was read, or nothing.
    fn run(&mut self, op: &Op) -> Result<Vec<u8>, Fault>;
}

/// A Bluetooth address as text, e.g. `A4:83:E7:12:34:56`.
pub fn address_text(address: u64) -> String {
    let b = address.to_be_bytes();
    format!("{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}", b[2], b[3], b[4], b[5], b[6], b[7])
}

/// The number of an address written with [`address_text`].
pub fn parse_address(text: &str) -> Option<u64> {
    let mut parts = text.split(':');
    let mut address = 0u64;
    for _ in 0..6 {
        let part = parts.next().filter(|p| p.len() == 2)?;
        address = address << 8 | u64::from(u8::from_str_radix(part, 16).ok()?);
    }
    parts.next().is_none().then_some(address)
}
