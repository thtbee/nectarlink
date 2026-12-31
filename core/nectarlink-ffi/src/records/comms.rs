// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

/// The recognized kind of a text clip (`docs/protocol/clipboard.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ClipKind {
    WebLink,
    StreetAddress,
    PhoneNumber,
    TrackingNumber,
    Email,
}

impl From<core::ClipKind> for ClipKind {
    fn from(k: core::ClipKind) -> Self {
        match k {
            core::ClipKind::WebLink => ClipKind::WebLink,
            core::ClipKind::StreetAddress => ClipKind::StreetAddress,
            core::ClipKind::PhoneNumber => ClipKind::PhoneNumber,
            core::ClipKind::TrackingNumber => ClipKind::TrackingNumber,
            core::ClipKind::Email => ClipKind::Email,
        }
    }
}

/// A context chip suggestion for a received text clip.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClipSuggestion {
    pub kind: ClipKind,
    pub action_label: String,
    pub target: String,
}

/// Never prints the target text (protocol v0 §11).
impl std::fmt::Debug for ClipSuggestion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipSuggestion").field("kind", &self.kind).finish_non_exhaustive()
    }
}

impl From<core::ClipSuggestion> for ClipSuggestion {
    fn from(s: core::ClipSuggestion) -> Self {
        ClipSuggestion { kind: s.kind.into(), action_label: s.action_label().into(), target: s.target }
    }
}

/// A conversation (docs/protocol/sms.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct SmsThread {
    pub id: String,
    /// The other people's numbers (more than one: a group).
    pub addresses: Vec<String>,
    /// Their contact names, in the same order ("" when not a contact).
    pub names: Vec<String>,
    /// The latest message's text, or a description like "Photo".
    pub snippet: String,
    /// Unix milliseconds.
    pub date: i64,
    pub unread: u32,
    /// Of the unread, the new ones not yet seen on the phone (with a notification); None when
    /// the phone can't tell them from the others.
    pub fresh: Option<u32>,
    /// The contact's photo (one-person conversations): a JPEG of at most 16 KB.
    pub photo: Option<Vec<u8>>,
}

/// Where a page of conversations or messages ended: its last one's date (Unix milliseconds) and ID.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SmsPlace {
    pub date: i64,
    pub id: String,
}

/// A message a search found.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct SmsFound {
    pub thread: String,
    /// The message's ID, as `sms_messages` gives it.
    pub message: String,
    /// Unix milliseconds.
    pub date: i64,
    pub outgoing: bool,
    /// Its whole text: the core cuts it to a short piece.
    pub text: String,
}

/// What a search found, and the conversations that's in, each once.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct SmsResults {
    pub found: Vec<SmsFound>,
    pub threads: Vec<SmsThread>,
}

/// A message in a conversation.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct SmsMessage {
    pub id: String,
    pub thread: String,
    /// Who sent it (received), or the recipient (sent).
    pub address: String,
    pub body: String,
    /// Unix milliseconds.
    pub date: i64,
    pub outgoing: bool,
    /// Sent messages: "sent", "pending" or "failed".
    pub status: Option<String>,
    /// Pictures and other attachments, fetched with `sms_part`.
    pub parts: Vec<SmsPart>,
    /// The SIM it came in on or went out from (an id from `sms_sims`), when known.
    pub sim: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SmsPart {
    pub id: String,
    pub mime: String,
    pub size: u64,
}

/// An attachment's bytes.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct SmsPartData {
    pub mime: String,
    pub data: Vec<u8>,
}

/// What a PC's backup reads (docs/protocol/backup.md, #755).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum BackupSet {
    /// Texts (`content://sms`).
    Sms,
    /// Picture messages (`content://mms`), with their addresses and parts.
    Mms,
    /// The call history (`CallLog.Calls`).
    Calls,
}

/// A picture message's part, for a backup: its number (`_id`) and columns.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupPartRow {
    pub id: i64,
    pub cols: std::collections::HashMap<String, String>,
}

/// One text, picture message or call, for a backup: its number (`_id`) and
/// every column Android has for it that isn't empty, as text.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupRow {
    pub id: i64,
    pub cols: std::collections::HashMap<String, String>,
    /// Picture messages: its address rows (`content://mms/<id>/addr`).
    pub addrs: Vec<std::collections::HashMap<String, String>>,
    /// Picture messages: its part rows (`content://mms/part`).
    pub parts: Vec<BackupPartRow>,
}

/// A page of rows for a backup. `readable` is false when Android doesn't
/// let this app read that set (no permission): `rows` is empty then.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupPage {
    pub readable: bool,
    pub rows: Vec<BackupRow>,
}

/// A piece of a picture message's part: its whole size, and bytes from the
/// asked offset.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupPartChunk {
    pub size: u64,
    pub data: Vec<u8>,
}

/// One contact's vCard, for a backup (#1591), and its number (`_id`).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupCard {
    pub id: i64,
    pub card: Vec<u8>,
}

/// A page of contacts for a backup. `readable` is false when Android doesn't
/// let this app read them (no permission): the rest is empty then.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupContactsPage {
    pub readable: bool,
    /// Nothing changed since the mark the PC sent: no cards.
    pub same: bool,
    /// In increasing `id`.
    pub cards: Vec<BackupCard>,
    /// There may be more after this number.
    pub next: Option<i64>,
    /// First page: stands for the contacts as they are now.
    pub mark: Option<String>,
    /// Contacts on this page that couldn't be read.
    pub left_out: u32,
}

impl std::fmt::Debug for BackupCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupCard").field("id", &self.id).field("bytes", &self.card.len()).finish()
    }
}

// Rows carry message content: their Debug output names sizes only.
impl std::fmt::Debug for BackupPartRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupPartRow").field("id", &self.id).field("cols", &self.cols.len()).finish()
    }
}

impl std::fmt::Debug for BackupRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupRow")
            .field("id", &self.id)
            .field("cols", &self.cols.len())
            .field("addrs", &self.addrs.len())
            .field("parts", &self.parts.len())
            .finish()
    }
}

impl std::fmt::Debug for BackupPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupPage")
            .field("readable", &self.readable)
            .field("rows", &self.rows.len())
            .finish()
    }
}

impl std::fmt::Debug for BackupPartChunk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupPartChunk").field("size", &self.size).field("data", &self.data.len()).finish()
    }
}

/// An outgoing MMS image attachment (`image/jpeg` or `image/png`).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct SmsAttachment {
    pub mime: String,
    pub data: Vec<u8>,
}

/// One SIM (or calling app) this phone places calls with
/// (docs/protocol/calls.md, `call.sims`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CallSim {
    /// Stays the same while the SIM is in: what `call_dial_on` gets back.
    pub id: String,
    /// What Android shows for it, such as "SIM 1 · Airtel".
    pub label: String,
    /// Whether the phone calls with it without asking.
    pub is_default: bool,
}

/// An app in a voice chat on this phone now (docs/protocol/calls.md §2.7).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VoiceChatApp {
    pub pkg: String,
    pub name: String,
}

/// One call in this phone's call history (docs/protocol/calls.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct CallLogEntry {
    pub id: String,
    /// Who called, or who was called ("" when withheld).
    pub number: String,
    /// The contact's name, when the number is a contact.
    pub name: Option<String>,
    /// "incoming", "outgoing", "missed" or "rejected".
    pub direction: String,
    /// Unix milliseconds.
    pub date: i64,
    /// Seconds on the call (0 when missed or not answered).
    pub duration: u32,
    /// The contact's photo: a JPEG of at most 16 KB.
    pub photo: Option<Vec<u8>>,
}

/// One phone number on a contact (docs/protocol/contacts.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct ContactNumber {
    pub number: String,
    pub label: Option<String>,
}

/// A contact on this phone (docs/protocol/contacts.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct Contact {
    pub id: String,
    pub name: String,
    pub numbers: Vec<ContactNumber>,
    pub starred: bool,
    /// A JPEG of at most 16 KB.
    pub photo: Option<Vec<u8>>,
}

/// A call on this phone (docs/protocol/calls.md).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct Call {
    /// This app's ID for the call, the same while it lasts.
    pub id: String,
    pub state: CallPhase,
    pub incoming: bool,
    pub number: Option<String>,
    /// The contact's name, when the number is a contact.
    pub name: Option<String>,
    /// The contact's photo: a JPEG of at most 64 KB, sent while ringing.
    pub photo: Option<Vec<u8>>,
    /// With `Ended`: it rang and nobody answered.
    pub missed: bool,
    /// With `Active`: when it was answered, in Unix milliseconds.
    pub since: Option<i64>,
    /// With `Active`, when this app controls the call (its in-call service
    /// is bound): mute, speaker and hold.
    pub controls: Option<CallControls>,
    /// The app the call is in (`WhatsApp`...), when it isn't a phone call
    /// (#434): answered, declined and ended through that app's notification.
    #[uniffi(default = None)]
    pub app: Option<String>,
    /// With `Ringing` and a missed `Ended`: whether this phone's Do Not
    /// Disturb keeps the call from ringing (#1058); `Some(false)` when it
    /// rings through. PCs following the phone's DND show no pop-up for it.
    #[uniffi(default = None)]
    pub quiet: Option<bool>,
    /// With `Ringing`: this phone stopped ringing for the call (its volume
    /// key, or a PC's Silence) while it still rings for the caller. PCs stop
    /// their own ring and keep showing the call.
    #[uniffi(default = false)]
    pub silenced: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct CallControls {
    pub muted: bool,
    pub speaker: bool,
    pub held: bool,
    pub can_hold: bool,
}

/// Never prints the number, name or photo (protocol v0 §11).
impl std::fmt::Debug for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Call").field("id", &self.id).field("state", &self.state).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CallPhase {
    Ringing,
    Active,
    Ended,
}

/// What a PC asked of a call.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum CallCommand {
    Answer,
    /// Decline a ringing call, or hang up an active one.
    Decline,
    /// Stop the ringing.
    Silence,
    /// Mute (true) or unmute the microphone on the call.
    Mute {
        on: bool,
    },
    /// The speaker (true) or the earpiece.
    Speaker {
        on: bool,
    },
    /// Put the call on hold (true) or take it off.
    Hold {
        on: bool,
    },
    /// A keypad tone: "0"-"9", "*" or "#".
    Dtmf {
        digit: String,
    },
    /// The call's volume up (true) or down.
    Volume {
        up: bool,
    },
}

/// Whether a clipboard history item is text or an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ClipboardItemKind {
    Text,
    Image,
}

impl From<core::ClipboardItemKind> for ClipboardItemKind {
    fn from(k: core::ClipboardItemKind) -> Self {
        match k {
            core::ClipboardItemKind::Text => ClipboardItemKind::Text,
            core::ClipboardItemKind::Image => ClipboardItemKind::Image,
        }
    }
}

/// One clip in the local clipboard history.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClipboardHistoryEntry {
    pub id: String,
    pub kind: ClipboardItemKind,
    pub text: String,
    pub mime: Option<String>,
    pub device_name: String,
    pub incoming: bool,
    pub timestamp: i64,
    pub pinned: bool,
}

impl From<core::ClipboardHistoryEntry> for ClipboardHistoryEntry {
    fn from(e: core::ClipboardHistoryEntry) -> Self {
        ClipboardHistoryEntry {
            id: e.id,
            kind: e.kind.into(),
            text: e.text,
            mime: e.mime,
            device_name: e.device_name,
            incoming: e.incoming,
            timestamp: e.timestamp,
            pinned: e.pinned,
        }
    }
}

/// Kind of cross-device activity recorded in the local timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TimelineKind {
    File,
    Clip,
    Link,
    Photo,
    Recording,
    Session,
    Message,
}

impl From<core::TimelineKind> for TimelineKind {
    fn from(k: core::TimelineKind) -> Self {
        match k {
            core::TimelineKind::File => TimelineKind::File,
            core::TimelineKind::Clip => TimelineKind::Clip,
            core::TimelineKind::Link => TimelineKind::Link,
            core::TimelineKind::Photo => TimelineKind::Photo,
            core::TimelineKind::Recording => TimelineKind::Recording,
            core::TimelineKind::Session => TimelineKind::Session,
            core::TimelineKind::Message => TimelineKind::Message,
        }
    }
}

impl From<TimelineKind> for core::TimelineKind {
    fn from(k: TimelineKind) -> Self {
        match k {
            TimelineKind::File => core::TimelineKind::File,
            TimelineKind::Clip => core::TimelineKind::Clip,
            TimelineKind::Link => core::TimelineKind::Link,
            TimelineKind::Photo => core::TimelineKind::Photo,
            TimelineKind::Recording => core::TimelineKind::Recording,
            TimelineKind::Session => core::TimelineKind::Session,
            TimelineKind::Message => core::TimelineKind::Message,
        }
    }
}

/// One item in the local cross-device timeline.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct TimelineEntry {
    pub id: i64,
    pub kind: TimelineKind,
    pub device_id: String,
    pub device_name: String,
    pub incoming: bool,
    pub timestamp: i64,
    pub title: String,
    pub detail: String,
    /// Where it is (a path or link). For a chat's note: `waiting` or `sending` until the
    /// other device has it, `failed` when it can't be sent, else empty.
    pub target: String,
    pub size_bytes: u64,
    pub duration_secs: u64,
    pub ref_id: Option<String>,
    pub clip_available: bool,
    /// Always null: the app loads a clip's picture when it shows it.
    pub image_data_url: Option<String>,
}

impl From<core::TimelineEntry> for TimelineEntry {
    fn from(e: core::TimelineEntry) -> Self {
        let (title, detail, target) =
            if e.kind == core::TimelineKind::Clip && !e.title.is_empty() && e.title != "Image clip" {
                let raw = e.title.clone();
                let (friendly, raw_detail) = core::format_clip_display(&e.title);
                let det = raw_detail.unwrap_or(e.detail);
                let tgt = if e.target.is_empty() { raw } else { e.target };
                (friendly, det, tgt)
            } else {
                (e.title, e.detail, e.target)
            };
        TimelineEntry {
            id: e.id,
            kind: e.kind.into(),
            device_id: e.device_id.to_string(),
            device_name: e.device_name,
            incoming: e.incoming,
            timestamp: e.timestamp,
            title,
            detail,
            target,
            size_bytes: e.size_bytes,
            duration_secs: e.duration_secs,
            ref_id: e.ref_id,
            clip_available: e.clip_available,
            image_data_url: None,
        }
    }
}

/// A paged result from the local timeline.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TimelinePage {
    pub items: Vec<TimelineEntry>,
    pub has_more: bool,
    pub total: u32,
}

impl From<core::TimelinePage> for TimelinePage {
    fn from(p: core::TimelinePage) -> Self {
        TimelinePage {
            items: p.entries.into_iter().map(Into::into).collect(),
            has_more: p.has_more,
            total: p.total,
        }
    }
}

/// Retention policy for the local timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct TimelineRetention {
    pub max_days: u32,
    pub max_entries: u32,
}

impl From<core::TimelineRetention> for TimelineRetention {
    fn from(r: core::TimelineRetention) -> Self {
        TimelineRetention { max_days: r.max_days, max_entries: r.max_entries }
    }
}
