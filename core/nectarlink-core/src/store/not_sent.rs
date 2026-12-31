// SPDX-License-Identifier: MPL-2.0
//! Why something in the send queue didn't go out.

use std::fmt;

/// Why an item of the send queue wasn't sent. The apps say it in the user's language; a
/// reason one of them doesn't know doesn't compile there.
///
/// The database keeps [`as text`](fmt::Display) what 0.1.8 and older write and read, so
/// going back to one of them still shows it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(into = "String", from = "String")]
pub enum NotSent {
    /// The other device said no.
    Refused,
    /// Sending files to that device is off here.
    SharingOff,
    Unreachable,
    /// The other device has no room for it.
    PeerFull,
    /// NectarLink ended meanwhile.
    Interrupted,
    /// What arrived wasn't what was sent.
    Damaged,
    /// The file is gone.
    FileGone {
        name: String,
    },
    /// The file changed since, and can't be sent as it is now.
    FileChanged {
        name: String,
    },
    FileUnreadable {
        name: String,
    },
    /// A file that isn't known by name couldn't be read.
    FilesUnreadable,
    /// What another app shared can't be opened any more.
    ShareAgain,
    /// The connection dropped, and there's no room here to keep a copy for later.
    NoRoomToKeep,
    /// It went out, but nothing came back: it may have arrived.
    NoAnswer,
    /// Tried several times.
    GaveUp,
    /// It waited when NectarLink went back to an older version, and only goes when asked to.
    PausedOlder,
    /// A camera request waited longer than 2 minutes.
    ExpiredRequest,
    /// Waited longer than 24 hours.
    ExpiredDay,
    /// Waited longer than 7 days.
    ExpiredWeek,
    /// Waited longer than 14 days, for a device that sleeps.
    ExpiredTwoWeeks,
    /// Anything else.
    Failed,
}

const FILE_GONE: &str = "File was deleted before sending: ";
const FILE_CHANGED: &str = "File was modified before sending: ";
const FILE_UNREADABLE: &str = "Cannot read source file: ";

impl fmt::Display for NotSent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NotSent::FileGone { name } => return write!(f, "{FILE_GONE}{name}"),
            NotSent::FileChanged { name } => return write!(f, "{FILE_CHANGED}{name}"),
            NotSent::FileUnreadable { name } => return write!(f, "{FILE_UNREADABLE}{name}"),
            NotSent::Refused => "Refused by receiving device",
            NotSent::SharingOff => "File sharing is disabled for this device",
            NotSent::Unreachable => "Device unreachable",
            NotSent::PeerFull => "Not enough storage space on receiving device",
            NotSent::Interrupted => "Interrupted by shutdown",
            NotSent::Damaged => "BLAKE3 integrity check failed",
            NotSent::FilesUnreadable => "Cannot read source files",
            NotSent::ShareAgain => "Has to be shared again",
            NotSent::NoRoomToKeep => "Not enough storage space here to send it later",
            NotSent::NoAnswer => "Sent, but the device didn't answer",
            NotSent::GaveUp => "Transfer failed after 5 attempts",
            NotSent::PausedOlder => "Paused after going back to an older version",
            NotSent::ExpiredRequest => "Expired (camera requests expire after 2 minutes)",
            NotSent::ExpiredDay => "Expired (waited more than 24 hours)",
            NotSent::ExpiredWeek => "Expired (waited more than 7 days)",
            NotSent::ExpiredTwoWeeks => "Expired (waited more than 14 days)",
            NotSent::Failed => "Failed to send",
        })
    }
}

impl From<&str> for NotSent {
    fn from(text: &str) -> Self {
        let named = |start: &str| text.strip_prefix(start).map(str::to_owned);
        if let Some(name) = named(FILE_GONE) {
            return NotSent::FileGone { name };
        }
        if let Some(name) = named(FILE_CHANGED) {
            return NotSent::FileChanged { name };
        }
        if let Some(name) = named(FILE_UNREADABLE) {
            return NotSent::FileUnreadable { name };
        }
        // The kind of error follows, for the logs.
        if text.starts_with("can't read a file") {
            return NotSent::FilesUnreadable;
        }
        if text.starts_with("can't read the send queue") {
            return NotSent::GaveUp;
        }
        match text {
            // Before 0.1.8 a refusal was kept in the words of the error.
            "Refused by receiving device" | "the operation was denied" | "declined on this device" => {
                NotSent::Refused
            }
            "File sharing is disabled for this device" => NotSent::SharingOff,
            "Device unreachable" | "device is offline" | "the operation timed out" => NotSent::Unreachable,
            "Not enough storage space on receiving device" | "the other device is out of space" => {
                NotSent::PeerFull
            }
            "Interrupted by shutdown" => NotSent::Interrupted,
            "BLAKE3 integrity check failed" => NotSent::Damaged,
            "Cannot read source files" | "a file got shorter while sending" => NotSent::FilesUnreadable,
            "Has to be shared again" => NotSent::ShareAgain,
            "Not enough storage space here to send it later" => NotSent::NoRoomToKeep,
            "Sent, but the device didn't answer" => NotSent::NoAnswer,
            "Transfer failed after 5 attempts" => NotSent::GaveUp,
            "Paused after going back to an older version" => NotSent::PausedOlder,
            "Expired (camera requests expire after 2 minutes)" => NotSent::ExpiredRequest,
            "Expired (waited more than 24 hours)" => NotSent::ExpiredDay,
            "Expired (waited more than 7 days)" => NotSent::ExpiredWeek,
            "Expired (waited more than 14 days)" => NotSent::ExpiredTwoWeeks,
            _ => NotSent::Failed,
        }
    }
}

impl From<String> for NotSent {
    fn from(text: String) -> Self {
        text.as_str().into()
    }
}

impl From<NotSent> for String {
    fn from(why: NotSent) -> Self {
        why.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What released versions keep in the database: these words never change.
    #[test]
    fn every_reason_is_kept_in_the_words_released_versions_know() {
        let name = || "a: b.txt".to_owned();
        for (why, text) in [
            (NotSent::Refused, "Refused by receiving device"),
            (NotSent::SharingOff, "File sharing is disabled for this device"),
            (NotSent::Unreachable, "Device unreachable"),
            (NotSent::PeerFull, "Not enough storage space on receiving device"),
            (NotSent::Interrupted, "Interrupted by shutdown"),
            (NotSent::Damaged, "BLAKE3 integrity check failed"),
            (NotSent::FileGone { name: name() }, "File was deleted before sending: a: b.txt"),
            (NotSent::FileChanged { name: name() }, "File was modified before sending: a: b.txt"),
            (NotSent::FileUnreadable { name: name() }, "Cannot read source file: a: b.txt"),
            (NotSent::FilesUnreadable, "Cannot read source files"),
            (NotSent::ShareAgain, "Has to be shared again"),
            (NotSent::NoRoomToKeep, "Not enough storage space here to send it later"),
            (NotSent::NoAnswer, "Sent, but the device didn't answer"),
            (NotSent::GaveUp, "Transfer failed after 5 attempts"),
            (NotSent::PausedOlder, "Paused after going back to an older version"),
            (NotSent::ExpiredRequest, "Expired (camera requests expire after 2 minutes)"),
            (NotSent::ExpiredDay, "Expired (waited more than 24 hours)"),
            (NotSent::ExpiredWeek, "Expired (waited more than 7 days)"),
            (NotSent::ExpiredTwoWeeks, "Expired (waited more than 14 days)"),
            (NotSent::Failed, "Failed to send"),
        ] {
            assert_eq!(why.to_string(), text);
            assert_eq!(NotSent::from(text), why);
        }
    }

    #[test]
    fn what_older_versions_or_an_error_wrote_is_understood() {
        for (text, why) in [
            ("the operation was denied", NotSent::Refused),
            ("the operation timed out", NotSent::Unreachable),
            ("can't read a file: permission denied", NotSent::FilesUnreadable),
            ("can't read a file", NotSent::FilesUnreadable),
            ("a file got shorter while sending", NotSent::FilesUnreadable),
            ("can't read the send queue: database is locked", NotSent::GaveUp),
            ("protocol error: something of the other device's", NotSent::Failed),
            ("", NotSent::Failed),
        ] {
            assert_eq!(NotSent::from(text), why, "{text}");
        }
    }
}
