// SPDX-License-Identifier: MPL-2.0

use super::*;
use serde::{Deserialize, Serialize};

// ---- Messages (docs/protocol/sms.md) ----

pub mod sms {
    /// Offered by phones that share their text messages.
    pub const READ: &str = "sms.read";
    /// Offered by phones that send texts when a PC asks.
    pub const SEND: &str = "sms.send";
    /// Offered by PCs that show text messages.
    pub const SHOW: &str = "sms.show";
    /// Offered by phones that list the SIMs they text from (`sms.sims`) and
    /// send on the one a PC picks (`sms.send`'s `sim`).
    pub const SIMS: &str = "sms.sims";
    /// Offered by phones that mark a conversation's texts read in the phone's
    /// own messages when a PC asks (`sms.mark_read`).
    pub const MARK_READ: &str = "sms.mark_read";
    /// Offered by phones that send one group text (MMS) to several numbers
    /// when `sms.send` asks with `group` (#720). Phones without it send a
    /// separate text to each number.
    pub const GROUP: &str = "sms.group";
    /// Offered by phones that mark a conversation's latest received text
    /// unread in the phone's own messages when a PC asks (`sms.mark_unread`).
    pub const MARK_UNREAD: &str = "sms.mark_unread";
    /// Offered by phones that delete a conversation or messages from the
    /// phone's own messages when a PC asks (`sms.delete`).
    pub const DELETE: &str = "sms.delete";
    /// Offered by phones that give all their conversations page by page (`sms.threads`'s
    /// `before`), those with certain people (its `with`), and look through all their texts
    /// (`sms.search`).
    pub const HISTORY: &str = "sms.history";
    /// Words to look for with `sms.search`: at most this many bytes.
    pub const MAX_SEARCH_BYTES: usize = 256;
    /// The piece of a message `sms.search` answers with: about this many characters.
    pub const PIECE_CHARS: usize = 160;
    /// Most messages one `sms.delete` names.
    pub const MAX_DELETE: usize = 100;
    /// Most conversations or messages in one answer.
    pub const MAX_PAGE: u32 = 100;
    /// A text sent from a PC: at most this many bytes.
    pub const MAX_SEND_BYTES: usize = 8 * 1024;
    /// At most this many recipients.
    pub const MAX_RECIPIENTS: usize = 20;
    /// A picture in a message, fetched with `sms.part`: at most this many bytes.
    pub const MAX_PART_BYTES: usize = 900 * 1024;
    /// Most image attachments in one `sms.send` message.
    pub const MAX_ATTACHMENTS: usize = 1;
    /// An image sent with `sms.send` (MMS): at most this many bytes.
    pub const MAX_ATTACHMENT_BYTES: usize = MAX_PART_BYTES;
    /// A contact's photo with a conversation: a JPEG of at most this many bytes.
    pub const MAX_PHOTO_BYTES: usize = 16 * 1024;
}

/// A conversation, as `sms.threads` lists it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsThread {
    pub id: String,
    /// The other people's numbers (more than one: a group).
    pub addresses: Vec<String>,
    /// Their contact names, in the same order (empty when not a contact).
    #[serde(default)]
    pub names: Vec<String>,
    /// The latest message's text (or a description, like "Photo").
    #[serde(default)]
    pub snippet: String,
    /// The latest message, in Unix milliseconds.
    pub date: i64,
    /// Unread messages.
    #[serde(default)]
    pub unread: u32,
    /// Of the unread, the new ones the phone hasn't shown as seen yet (those with a
    /// notification, as against a conversation that is only left unread). Missing from a
    /// phone that doesn't tell them apart: every unread one counts then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fresh: Option<u32>,
    /// The contact's photo (one-person conversations), a JPEG.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub photo: Option<Vec<u8>>,
}

/// Never prints numbers, names or text (protocol v0 §11).
impl std::fmt::Debug for SmsThread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsThread")
            .field("id", &self.id)
            .field("people", &self.addresses.len())
            .field("unread", &self.unread)
            .finish_non_exhaustive()
    }
}

/// A picture (or other attachment) in a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsPart {
    /// Fetched with `sms.part`.
    pub id: String,
    pub mime: String,
    #[serde(default)]
    pub size: u64,
}

/// A message in a conversation.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMessage {
    pub id: String,
    pub thread: String,
    /// Who sent it (incoming), or the recipient (sent).
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub body: String,
    /// Unix milliseconds.
    pub date: i64,
    /// Sent from this phone (false: received).
    #[serde(default)]
    pub outgoing: bool,
    /// For sent messages: `sent`, `pending` or `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<SmsPart>,
    /// The SIM it came in on or went out from (an id from `sms.sims`), when
    /// the phone knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim: Option<String>,
}

/// Never prints numbers or text (protocol v0 §11).
impl std::fmt::Debug for SmsMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsMessage")
            .field("id", &self.id)
            .field("thread", &self.thread)
            .field("outgoing", &self.outgoing)
            .field("parts", &self.parts.len())
            .finish_non_exhaustive()
    }
}

/// Where a page ended: the date and ID of its last conversation or message. Lists run from the
/// newest on and, of one date, from the higher number (a picture message before a text), so
/// nothing is left out or given twice when dates repeat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsPlace {
    /// Unix milliseconds.
    pub date: i64,
    pub id: String,
}

impl SmsPlace {
    /// What the lists go by, the greatest first.
    pub fn order(date: i64, id: &str) -> (i64, bool, u64) {
        let digits = id.strip_prefix("sms:").or_else(|| id.strip_prefix("mms:")).unwrap_or(id);
        (date, id.starts_with("mms:"), digits.parse().unwrap_or(0))
    }

    /// Whether what has this `date` and `id` comes after this place.
    pub fn is_followed_by(&self, date: i64, id: &str) -> bool {
        Self::order(date, id) < Self::order(self.date, &self.id)
    }
}

/// Body of `sms.threads`: the latest conversations, newest first; those after `before`; or only
/// those with exactly the people of `with`. The last two only to a phone offering `sms.history`:
/// one from before it gives the latest anyway.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsThreadsGet {
    pub limit: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<SmsPlace>,
    /// Their numbers, however they're written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub with: Vec<String>,
}

/// Never prints numbers (protocol v0 §11).
impl std::fmt::Debug for SmsThreadsGet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsThreadsGet")
            .field("limit", &self.limit)
            .field("before", &self.before)
            .field("with", &self.with.len())
            .finish()
    }
}

impl SmsThreadsGet {
    pub fn is_valid(&self) -> bool {
        self.before.as_ref().is_none_or(|b| SmsMarkRead { thread: b.id.clone() }.is_valid())
            && (self.before.is_none() || self.with.is_empty())
            && self.with.len() <= sms::MAX_RECIPIENTS
            && self
                .with
                .iter()
                .all(|a| (1..=64).contains(&a.trim().len()) && !a.chars().any(char::is_control))
    }
}

/// Answer to `sms.threads`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsThreads {
    pub threads: Vec<SmsThread>,
}

/// Body of `sms.messages`: a conversation's messages before `before`
/// (Unix milliseconds; the latest when missing), newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMessagesGet {
    pub thread: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<i64>,
    pub limit: u32,
}

/// Answer to `sms.messages`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMessages {
    pub messages: Vec<SmsMessage>,
}

/// Body of `sms.search`: messages that have `text` in them, in every conversation, newest first;
/// those after `before`. Only to a phone offering `sms.history`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsSearch {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<SmsPlace>,
    pub limit: u32,
}

/// Never prints what is looked for (protocol v0 §11).
impl std::fmt::Debug for SmsSearch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsSearch")
            .field("bytes", &self.text.len())
            .field("before", &self.before)
            .field("limit", &self.limit)
            .finish()
    }
}

impl SmsSearch {
    pub fn is_valid(&self) -> bool {
        !self.text.trim().is_empty()
            && self.text.len() <= sms::MAX_SEARCH_BYTES
            && !self.text.chars().any(char::is_control)
            && self.before.as_ref().is_none_or(|b| is_message_id(&b.id))
    }
}

/// A message `sms.search` found.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsFound {
    pub thread: String,
    /// The message's ID, as `sms.messages` lists it.
    pub message: String,
    /// Unix milliseconds.
    pub date: i64,
    /// Sent from this phone (false: received).
    #[serde(default)]
    pub outgoing: bool,
    /// A short piece of it, around what was looked for.
    #[serde(default)]
    pub text: String,
}

impl SmsFound {
    pub fn place(&self) -> SmsPlace {
        SmsPlace { date: self.date, id: self.message.clone() }
    }
}

/// Never prints text (protocol v0 §11).
impl std::fmt::Debug for SmsFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsFound")
            .field("thread", &self.thread)
            .field("message", &self.message)
            .field("outgoing", &self.outgoing)
            .finish_non_exhaustive()
    }
}

/// Answer to `sms.search`. With nothing found, there's no more.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsResults {
    pub found: Vec<SmsFound>,
    /// The conversations they're in, each once, as `sms.threads` lists them.
    #[serde(default)]
    pub threads: Vec<SmsThread>,
}

/// An image attachment sent with `sms.send` (MMS).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsAttachment {
    /// `"image/jpeg"` or `"image/png"`.
    pub mime: String,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

impl std::fmt::Debug for SmsAttachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsAttachment").field("mime", &self.mime).field("bytes", &self.data.len()).finish()
    }
}

impl SmsAttachment {
    pub fn is_valid(&self) -> bool {
        matches!(
            self.mime.as_str(),
            "image/jpeg"
                | "image/png"
                | "image/gif"
                | "image/webp"
                | "audio/mp4"
                | "audio/m4a"
                | "audio/aac"
                | "audio/mpeg"
                | "audio/ogg"
                | "audio/wav"
                | "audio/amr"
                | "audio/3gpp"
        ) && !self.data.is_empty()
            && self.data.len() <= sms::MAX_ATTACHMENT_BYTES
    }
}

/// Body of `sms.send`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsSend {
    pub to: Vec<String>,
    #[serde(default)]
    pub body: String,
    /// Optional image attachment(s) to send as MMS.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<SmsAttachment>,
    /// The SIM to send on (an id from `sms.sims`); the phone's default when
    /// missing. Phones from before this send on their default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim: Option<String>,
    /// One group text to everyone in `to` (MMS, so replies go to the group),
    /// not a text to each (#720). Only to a phone offering `sms.group`: one
    /// from before it ignores this and texts each number.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub group: bool,
}

/// Never prints numbers or text (protocol v0 §11).
impl std::fmt::Debug for SmsSend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsSend")
            .field("to", &self.to.len())
            .field("bytes", &self.body.len())
            .field("attachments", &self.attachments.len())
            .field("sim", &self.sim)
            .field("group", &self.group)
            .finish()
    }
}

impl SmsSend {
    pub fn is_valid(&self) -> bool {
        self.sim.as_deref().is_none_or(is_valid_sim_id)
            && (1..=sms::MAX_RECIPIENTS).contains(&self.to.len())
            && self.to.iter().all(|a| (1..=64).contains(&a.trim().len()) && !a.chars().any(char::is_control))
            && (!self.body.trim().is_empty() || !self.attachments.is_empty())
            && self.body.len() <= sms::MAX_SEND_BYTES
            && self.attachments.len() <= sms::MAX_ATTACHMENTS
            && self.attachments.iter().all(SmsAttachment::is_valid)
    }
}

/// Body of `sms.part`: send this attachment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsPartGet {
    pub id: String,
}

/// Answer to `sms.part`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsPartData {
    pub mime: String,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

impl std::fmt::Debug for SmsPartData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmsPartData").field("mime", &self.mime).field("bytes", &self.data.len()).finish()
    }
}

/// Body of `sms.mark_read`: mark this conversation's received texts read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMarkRead {
    pub thread: String,
}

impl SmsMarkRead {
    /// A conversation is the phone's number for it: digits only.
    pub fn is_valid(&self) -> bool {
        (1..=18).contains(&self.thread.len()) && self.thread.bytes().all(|b| b.is_ascii_digit())
    }
}

/// A message's id as `sms.messages` lists it: `sms:` for a text, `mms:` for a
/// picture message, then its number in digits.
fn is_message_id(id: &str) -> bool {
    let digits = id.strip_prefix("sms:").or_else(|| id.strip_prefix("mms:")).unwrap_or_default();
    (1..=18).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Body of `sms.mark_unread`: mark this conversation's latest received text
/// unread, or the received text `message` (an id from `sms.messages`) names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsMarkUnread {
    pub thread: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl SmsMarkUnread {
    /// Numbers only: nothing but digits (and `mms:`) reaches the phone's shell.
    pub fn is_valid(&self) -> bool {
        SmsMarkRead { thread: self.thread.clone() }.is_valid()
            && self.message.as_deref().is_none_or(is_message_id)
    }
}

/// Body of `sms.delete`: delete a conversation, or only the messages named,
/// from the phone's own messages. Not undoable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsDelete {
    pub thread: String,
    /// Message ids from `sms.messages`; none: the whole conversation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub messages: Vec<String>,
    /// For a whole conversation, and required for it: the date (ms) of its newest message the
    /// PC showed, so a text that arrived since isn't deleted unseen. The phone keeps everything
    /// dated after the end of that second. Never sent with `messages`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<i64>,
}

impl SmsDelete {
    /// Numbers only, and not a long list: nothing but digits (and `mms:`)
    /// reaches the phone's shell. A whole conversation always has its
    /// `before`, so nothing deletes a conversation without a bound; named
    /// messages never have one.
    pub fn is_valid(&self) -> bool {
        let bounded = if self.messages.is_empty() {
            self.before.is_some_and(|before| before > 0)
        } else {
            self.before.is_none()
        };
        SmsMarkRead { thread: self.thread.clone() }.is_valid()
            && bounded
            && self.messages.len() <= sms::MAX_DELETE
            && self.messages.iter().all(|id| is_message_id(id))
    }
}

/// Body of `sms.changed`: messages changed in this conversation (or in
/// any, when missing).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmsChanged {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
}

// ---- Backup (docs/protocol/backup.md) ----

pub mod backup {
    /// Offered by phones that let a PC read their texts, picture messages and
    /// call history whole, for a backup (`backup.list`, `backup.part`).
    pub const READ: &str = "backup.read";
    /// Offered by PCs that keep such a backup.
    pub const SHOW: &str = "backup.show";
    /// Most rows asked for in one `backup.list`.
    pub const MAX_PAGE: u32 = 500;
    /// Most columns in one row.
    pub const MAX_COLUMNS: usize = 128;
    /// A column's name: at most this many bytes.
    pub const MAX_COLUMN_NAME: usize = 64;
    /// A column's value: at most this many bytes.
    pub const MAX_VALUE_BYTES: usize = 256 * 1024;
    /// Most addresses or parts in one picture message.
    pub const MAX_ENTRIES: usize = 64;
    /// Most bytes of an attachment in one `backup.part` answer.
    pub const MAX_CHUNK: usize = 512 * 1024;
    /// An attachment larger than this isn't backed up.
    pub const MAX_PART_BYTES: u64 = 64 * 1024 * 1024;
    /// Offered by phones that let a PC read their contacts whole, as vCards,
    /// for a backup (`backup.contacts`, #1591).
    pub const CONTACTS: &str = "backup.contacts";
    /// Offered by PCs that keep such a backup.
    pub const CONTACTS_SHOW: &str = "backup.contacts.show";
    /// Most contacts asked for in one `backup.contacts`.
    pub const MAX_CARDS: u32 = 200;
    /// One contact's vCard: at most this many bytes, photo and all.
    pub const MAX_CARD_BYTES: usize = 256 * 1024;
    /// What stands for the state of a phone's contacts: at most this many bytes.
    pub const MAX_MARK_BYTES: usize = 64;
}

/// What a backup reads: the phone's texts, its picture messages, or its call history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackupSet {
    Sms,
    Mms,
    Calls,
}

impl BackupSet {
    pub const ALL: [BackupSet; 3] = [BackupSet::Sms, BackupSet::Mms, BackupSet::Calls];

    pub fn as_str(self) -> &'static str {
        match self {
            BackupSet::Sms => "sms",
            BackupSet::Mms => "mms",
            BackupSet::Calls => "calls",
        }
    }
}

/// One row of the phone's messages or call history: each column Android has
/// for it, as text, by the column's name. Empty columns are left out.
pub type BackupColumns = std::collections::BTreeMap<String, String>;

fn columns_valid(cols: &BackupColumns) -> bool {
    cols.len() <= backup::MAX_COLUMNS
        && cols.iter().all(|(name, value)| {
            (1..=backup::MAX_COLUMN_NAME).contains(&name.len())
                && !name.chars().any(char::is_control)
                && value.len() <= backup::MAX_VALUE_BYTES
        })
}

/// Body of `backup.list`: up to `limit` rows of `set` whose phone number for
/// the row is greater than `after`, in that order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupListGet {
    pub set: BackupSet,
    #[serde(default)]
    pub after: i64,
    pub limit: u32,
}

impl BackupListGet {
    pub fn is_valid(&self) -> bool {
        self.after >= 0 && (1..=backup::MAX_PAGE).contains(&self.limit)
    }
}

/// A picture message's attachment (or text, or slide layout), as a row.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPartRow {
    /// The phone's number for the part: its bytes come with `backup.part`.
    pub id: i64,
    pub cols: BackupColumns,
}

/// Never prints what the part holds (protocol v0 §11).
impl std::fmt::Debug for BackupPartRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupPartRow").field("id", &self.id).field("columns", &self.cols.len()).finish()
    }
}

/// One text, picture message or call.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupRow {
    /// The phone's number for the row (Android's `_id`), increasing: the
    /// next page starts after the last one. Not the same on another phone.
    pub id: i64,
    pub cols: BackupColumns,
    /// Picture messages: who sent it and who it went to, as rows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addrs: Vec<BackupColumns>,
    /// Picture messages: its parts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<BackupPartRow>,
}

/// Never prints numbers or text (protocol v0 §11).
impl std::fmt::Debug for BackupRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupRow")
            .field("id", &self.id)
            .field("columns", &self.cols.len())
            .field("addrs", &self.addrs.len())
            .field("parts", &self.parts.len())
            .finish()
    }
}

impl BackupRow {
    pub fn is_valid(&self) -> bool {
        self.id > 0
            && columns_valid(&self.cols)
            && self.addrs.len() <= backup::MAX_ENTRIES
            && self.parts.len() <= backup::MAX_ENTRIES
            && self.addrs.iter().all(columns_valid)
            && self.parts.iter().all(|p| p.id > 0 && columns_valid(&p.cols))
    }
}

/// Answer to `backup.list`: rows in increasing `id`. None left: an empty list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupList {
    pub rows: Vec<BackupRow>,
}

/// Body of `backup.part`: an attachment's bytes from `offset` on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPartGet {
    pub id: i64,
    #[serde(default)]
    pub offset: u64,
}

impl BackupPartGet {
    pub fn is_valid(&self) -> bool {
        self.id > 0 && self.offset <= backup::MAX_PART_BYTES
    }
}

/// Answer to `backup.part`: the attachment's whole `size`, and its bytes
/// from the asked offset (at most [`backup::MAX_CHUNK`]; none at the end).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPartData {
    pub size: u64,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

impl std::fmt::Debug for BackupPartData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupPartData").field("size", &self.size).field("bytes", &self.data.len()).finish()
    }
}

impl BackupPartData {
    pub fn is_valid(&self) -> bool {
        self.size <= backup::MAX_PART_BYTES && self.data.len() <= backup::MAX_CHUNK
    }
}

/// Body of `backup.contacts`: up to `limit` contacts whose phone number for
/// the contact is greater than `after`, in that order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupContactsGet {
    #[serde(default)]
    pub after: i64,
    pub limit: u32,
    /// The `mark` of the backup the PC has: while it still holds, the phone
    /// answers `same` and reads no contact. Only with the first page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<String>,
}

impl BackupContactsGet {
    pub fn is_valid(&self) -> bool {
        self.after >= 0
            && (1..=backup::MAX_CARDS).contains(&self.limit)
            && self.seen.as_ref().is_none_or(|mark| mark.len() <= backup::MAX_MARK_BYTES)
    }
}

/// One contact, as the phone writes its vCard.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupCard {
    /// The phone's number for the contact (Android's `_id`).
    pub id: i64,
    #[serde(with = "serde_bytes")]
    pub card: Vec<u8>,
}

/// Never prints who it is (protocol v0 §11).
impl std::fmt::Debug for BackupCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupCard").field("id", &self.id).field("bytes", &self.card.len()).finish()
    }
}

impl BackupCard {
    /// One whole vCard of a size that's backed up.
    pub fn is_valid(&self) -> bool {
        let card = self.card.trim_ascii();
        self.id > 0
            && self.card.len() <= backup::MAX_CARD_BYTES
            && card.get(..11).is_some_and(|start| start.eq_ignore_ascii_case(b"BEGIN:VCARD"))
            && card.len() >= 20
            && card[card.len() - 9..].eq_ignore_ascii_case(b"END:VCARD")
            && !card.contains(&0)
    }
}

/// Answer to `backup.contacts`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupContacts {
    /// In increasing `id`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<BackupCard>,
    /// There may be more: ask again with this as `after`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<i64>,
    /// Contacts on this page the phone couldn't read, or too large to send.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub left_out: u32,
    /// First page: stands for the contacts as they are now. Another value once
    /// one is added, changed or removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    /// Nothing changed since `seen`: no cards follow.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub same: bool,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}
