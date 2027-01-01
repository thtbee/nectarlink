// SPDX-License-Identifier: MPL-2.0
use nectarlink_protocol::{ErrorCode, ProtocolError, pairing::PairingUriError};

/// Which side of a connection an issue is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Local,
    Remote,
}

/// Which limit refused an item from the persistent send queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueFullKind {
    /// Active queued items reached [`crate::MAX_QUEUE_ACTIVE_ITEMS`].
    TooManyItems,
    /// Staged (copied) bytes for this item plus what is already waiting exceed
    /// [`crate::MAX_QUEUE_ACTIVE_BYTES`].
    BytesLimit,
    /// A single clipboard image exceeds [`crate::MAX_QUEUE_CLIPBOARD_IMAGE_BYTES`].
    ClipboardImageTooLarge,
}

/// Structured details when the persistent send queue refuses an item, so the UI
/// can build a translated message instead of showing English text from the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueFullError {
    pub kind: QueueFullKind,
    /// Size of the refused item (bytes for byte limits, `1` for item count).
    pub requested: u64,
    /// Amount currently waiting or sending in the queue (bytes or items).
    pub used: u64,
    /// Limit that was exceeded (bytes or items).
    pub limit: u64,
}

impl std::fmt::Display for QueueFullError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.kind {
            QueueFullKind::TooManyItems => {
                write!(f, "send queue is full ({} of {} items waiting)", self.used, self.limit)
            }
            QueueFullKind::BytesLimit => {
                write!(
                    f,
                    "send queue is full ({} bytes picked, {} bytes waiting, {} bytes limit)",
                    self.requested, self.used, self.limit
                )
            }
            QueueFullKind::ClipboardImageTooLarge => {
                write!(
                    f,
                    "clipboard image is too large for the send queue ({} bytes, {} bytes limit)",
                    self.requested, self.limit
                )
            }
        }
    }
}

/// Errors returned by the core. Variants are chosen so the UI can act on
/// them; details are for logs and never contain personal content.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("device is not paired")]
    NotPaired,
    #[error("device is offline")]
    Offline,
    #[error("the operation was denied")]
    Denied,
    #[error("declined on this device")]
    Declined,
    /// Pairing was cancelled on the other device.
    #[error("cancelled on the other device")]
    Cancelled,
    /// The phone refused because it's away from this PC ("Mirroring and
    /// control only while I'm near", #862).
    #[error("the phone is away from this PC")]
    PhoneAway,
    /// The phone asks before it shares its screen, and doesn't share it with
    /// this PC now, so it doesn't take its mouse either.
    #[error("the phone asks before it shares its screen")]
    AsksFirst,
    /// Another mouse is on the device, or its own is on yet another one, so it
    /// doesn't take this one.
    #[error("another mouse is on the device")]
    PointerBusy,
    /// The phone does as much for this PC as it does at once (a read of a photo or
    /// video, [`Node::photo_read`](crate::Node::photo_read), or of its texts or
    /// calls): asking again in a moment works.
    #[error("the phone is busy")]
    Busy,
    /// The PC won't start an unlock this phone asked for, or this phone
    /// didn't ask: the reason says which check failed (#981).
    #[error("can't unlock the PC: {0}")]
    PcUnlockRefused(crate::unlock::PcUnlockRefusal),
    #[error("the operation timed out")]
    Timeout,
    #[error("the {side:?} app is too old for this connection")]
    VersionTooOld { side: Side },
    #[error("not supported by the other device")]
    Unsupported,
    #[error("it no longer exists")]
    NotFound,
    /// A LocalSend device that takes files over plain HTTP: the user has to agree first
    /// ([`Node::localsend_allow_unencrypted`](crate::Node::localsend_allow_unencrypted)).
    #[error("it doesn't encrypt what you send; confirm it in the app, under LocalSend on Home")]
    Unencrypted,
    #[error("too large to send")]
    TooLarge,
    #[error("the other device is out of space")]
    NoSpace,
    #[error("{0}")]
    QueueFull(QueueFullError),
    #[error("no pairing in progress")]
    NotPairing,
    #[error("invalid pairing link: {0}")]
    InvalidPairingLink(#[from] PairingUriError),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("storage error: {0}")]
    Storage(String),
    /// `identity.key` is there but can't be opened here: Windows reset the
    /// user's password, or the folder came from another computer. Trying again
    /// may help; [`crate::set_device_key_aside`] starts over with a new key.
    #[error("can't open this device's key: {0}")]
    DeviceKey(String),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("internal error: {0}")]
    Internal(String),
}

/// What a device answers, with `BUSY`, when a file doesn't fit on it.
pub(crate) const NO_SPACE: &str = "not enough space";

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl From<ProtocolError> for Error {
    fn from(err: ProtocolError) -> Self {
        match err {
            ProtocolError::Remote { code, msg } => match code {
                ErrorCode::Busy if msg == NO_SPACE => Error::NoSpace,
                ErrorCode::Denied if msg == crate::pairing::CANCELLED => Error::Cancelled,
                ErrorCode::Denied | ErrorCode::Busy => Error::Denied,
                ErrorCode::Unpaired => Error::NotPaired,
                ErrorCode::Unsupported if msg == crate::mirror::ASKS_FIRST => Error::AsksFirst,
                ErrorCode::Unsupported => Error::Unsupported,
                ErrorCode::NotFound => Error::NotFound,
                ErrorCode::VersionTooOld => Error::VersionTooOld { side: Side::Local },
                ErrorCode::Other(code) if code == crate::proximity::PHONE_AWAY => Error::PhoneAway,
                ErrorCode::Other(code) if code == crate::pointer::ERR_POINTER_BUSY => Error::PointerBusy,
                // Logged and shown: no more than a line of the other device's own words.
                other => Error::Protocol(format!("{other}: {msg}").chars().take(200).collect()),
            },
            ProtocolError::Io(e) => Error::Network(e.to_string()),
            ProtocolError::Closed => Error::Offline,
            other => Error::Protocol(other.to_string()),
        }
    }
}

impl Error {
    /// Whether a file wasn't written because another version of it is there than the ones it
    /// may replace ([`crate::Node::storage_write_over`]).
    pub fn is_another_version(&self) -> bool {
        let code = nectarlink_protocol::messages::storage::CHANGED;
        matches!(self, Error::Protocol(why) if why.strip_prefix(code).is_some_and(|rest| rest.starts_with(':')))
    }

    /// The answer to something a device is asked for again later: one that's
    /// too busy now didn't refuse it, as `From` takes it to.
    pub(crate) fn of_answer(err: ProtocolError) -> Self {
        match err {
            ProtocolError::Remote { code: ErrorCode::Busy, .. } => Error::Busy,
            err => err.into(),
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(err: rusqlite::Error) -> Self {
        Error::Storage(err.to_string())
    }
}

/// Converts any network-layer error into [`Error::Network`].
pub(crate) fn net(err: impl std::fmt::Display) -> Error {
    Error::Network(err.to_string())
}

/// Like [`net`], with every cause after it ("Service 'mdns' error: Cannot
/// bind to IPv4 or IPv6"): the top error alone often says too little (#466).
pub(crate) fn net_chain(err: &(dyn std::error::Error + 'static)) -> Error {
    let mut text = err.to_string();
    let mut cause = err.source();
    while let Some(next) = cause {
        let more = next.to_string();
        if !text.contains(&more) {
            text.push_str(": ");
            text.push_str(&more);
        }
        cause = next.source();
    }
    Error::Network(text)
}

#[cfg(test)]
mod chain_tests {
    use super::*;

    #[derive(Debug)]
    struct Outer(std::io::Error);
    impl std::fmt::Display for Outer {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Service 'mdns' error")
        }
    }
    impl std::error::Error for Outer {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }

    #[test]
    fn a_busy_device_doesnt_refuse() {
        let remote = |code| ProtocolError::Remote { code, msg: "too many requests at once".into() };
        assert!(matches!(Error::of_answer(remote(ErrorCode::Busy)), Error::Busy));
        assert!(matches!(Error::of_answer(remote(ErrorCode::Denied)), Error::Denied));
        assert!(matches!(Error::of_answer(remote(ErrorCode::Unsupported)), Error::Unsupported));
    }

    #[test]
    fn a_network_error_keeps_its_causes() {
        let err = Outer(std::io::Error::other("Cannot bind to IPv4 or IPv6"));
        let Error::Network(text) = net_chain(&err) else { panic!("not a network error") };
        assert_eq!(text, "Service 'mdns' error: Cannot bind to IPv4 or IPv6");
    }
}
