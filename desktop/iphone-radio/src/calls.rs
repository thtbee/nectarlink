// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! An iPhone's calls through this PC, as through a car: on Linux, where
//! PipeWire 1.4 and later is the hands-free set and tells apps of the calls
//! over D-Bus (`org.pipewire.Telephony`). The sound needs nothing from here.

#[cfg(target_os = "linux")]
pub use crate::system::calls::start;

/// Whether this system can do it at all.
pub const SUPPORTED: bool = cfg!(target_os = "linux");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// It rings here.
    Ringing,
    /// The other side is being called.
    Calling,
    Active,
    Held,
}

/// A call the iPhone has.
#[derive(Clone, PartialEq, Eq)]
pub struct Call {
    /// The same for as long as the call lasts.
    pub id: String,
    pub stage: Stage,
    /// Empty when it's withheld.
    pub number: String,
    pub name: String,
}

/// Never prints who it is.
impl std::fmt::Debug for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Call").field("id", &self.id).field("stage", &self.stage).finish_non_exhaustive()
    }
}

/// How the line to the iPhone stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// The PipeWire that runs has no such service: it's older than 1.4, or it's
    /// turned off there.
    NoService,
    /// The iPhone isn't connected as a phone.
    Away,
    On,
}

/// What comes from the line, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    Line(Line),
    /// Every call there is now.
    Calls(Vec<Call>),
}

/// Something to do on the line.
#[derive(Clone, PartialEq, Eq)]
pub enum Act {
    Answer(String),
    /// Ends a call, or declines one that rings.
    HangUp(String),
    Dial(String),
    /// Tones of the keypad: digits, `*` and `#`.
    Tones(String),
    /// What is held goes on, and what goes on is held.
    Swap,
}

/// Never prints a number.
impl std::fmt::Debug for Act {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Act::Answer(_) => "Answer",
            Act::HangUp(_) => "HangUp",
            Act::Dial(_) => "Dial",
            Act::Tones(_) => "Tones",
            Act::Swap => "Swap",
        })
    }
}

/// Why something wasn't done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failed {
    /// The iPhone isn't connected.
    Away,
    /// It isn't possible now, or that's no number.
    NotNow,
    Refused,
}

/// Where [`Heard`] goes. Called from one thread; never waits.
pub type Tell = Box<dyn FnMut(Heard) + Send>;

/// The line to one iPhone. It ends when this is dropped.
pub trait Phone: Send + Sync {
    /// Blocks until the iPhone took it or didn't.
    fn act(&self, act: &Act) -> Result<(), Failed>;

    /// Tries at once to connect the iPhone as a phone.
    fn retry(&self);

    /// Gives its calls back to the iPhone. Blocks a moment.
    fn let_go(&self);
}

/// Connects the iPhone at `address` as a phone, now and whenever it's back.
#[cfg(not(target_os = "linux"))]
pub fn start(_address: &str, _tell: Tell) -> Result<Box<dyn Phone>, String> {
    Err("this system gives no app a phone's calls".into())
}
