// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `ChatModel`: the chat with one paired device (#698), oldest first, for the
//! Chat page; and what the page asks of it (send, change, delete). The notes
//! are timeline entries of kind `message`, so the model reads them from the
//! timeline and follows its changes. The files, photos and recordings that
//! went between the two show among them as attachments, from the same
//! timeline; those still to go come from the send queue and stand where they
//! were added, one row for each send, until the timeline has it.

use std::{
    path::{Path, PathBuf},
    pin::Pin,
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QUrl, QVariant};
use nectarlink_core::{
    DeviceId, LinkState, NoteState, QueueItem, QueueKind, QueueStatus, TimelineEntry, TimelineKind,
    TimelineQuery, TransferState,
};
use serde_json::json;

use super::{
    Edit, diff,
    entry_files::{self, Files},
    timeline::{self, Attachment},
};
use crate::{
    bridge::app::show_message,
    chat, chat_paste, core_host,
    i18n::tr,
    state::{AppState, Changes},
    transfers,
    worker::Latest,
};

/// Items read at first, and how many more each `loadMore` adds.
const PAGE_SIZE: u32 = 200;

/// The files of one waiting send the page is given to list and cancel alone. A send can
/// have 5,000; cancelling one brings the next into the list.
const LISTED_FILES: usize = 200;

/// The timeline kinds the chat shows: notes, and what was sent as files.
const KINDS: [TimelineKind; 4] =
    [TimelineKind::Message, TimelineKind::File, TimelineKind::Photo, TimelineKind::Recording];

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;

        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qml_singleton]
        /// The device whose chat is shown ("" for none).
        #[qproperty(QString, device)]
        #[qproperty(QString, device_name)]
        /// It's connected now.
        #[qproperty(bool, online)]
        /// Its app takes chat notes (as last heard).
        #[qproperty(bool, supported)]
        #[qproperty(i32, count)]
        /// The chat has notes on this PC, to clear (files alone stay).
        #[qproperty(bool, has_notes)]
        /// Some of the notes shown haven't gone out yet.
        #[qproperty(bool, has_waiting_notes)]
        /// Older items can be loaded.
        #[qproperty(bool, has_more)]
        /// A note is on its way.
        #[qproperty(bool, sending)]
        /// The chat was just opened and isn't read yet.
        #[qproperty(bool, loading)]
        /// The copied files or picture to ask about, as JSON (`{ picture, names, more, summary,
        /// preview, problem, ready }`, see `crate::chat_paste`), "" for none.
        #[qproperty(QString, pasted)]
        /// Goes up whenever any chat changes, for what shows a chat's latest note.
        #[qproperty(i32, revision)]
        type ChatModel = super::ChatModelRust;
    }

    // Inherited from QAbstractListModel.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(self: Pin<&mut ChatModel>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut ChatModel>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(self: Pin<&mut ChatModel>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut ChatModel>);
        #[inherit]
        fn index(self: &ChatModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut ChatModel>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &ChatModel, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &ChatModel) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &ChatModel, parent: &QModelIndex) -> i32;

        /// Writes `text` as a note to the device shown: it goes out now, or once it connects.
        #[qinvokable]
        fn send(self: Pin<&mut ChatModel>, text: &QString);
        /// Changes the text of a note this PC sent.
        #[qinvokable]
        fn edit(self: &ChatModel, note_id: &QString, text: &QString);
        /// Lets a note that couldn't be sent wait to go out again.
        #[qinvokable]
        fn retry_note(self: &ChatModel, note_id: &QString);
        /// Cancels file `index`, called `name`, of the queued send `queue_id`; its others go.
        #[qinvokable]
        fn cancel_queued_file(self: &ChatModel, queue_id: &QString, index: i32, name: &QString);
        /// Deletes a note, here and on the device.
        #[qinvokable]
        fn remove(self: &ChatModel, note_id: &QString);
        /// Clears the notes in this chat on this PC.
        #[qinvokable]
        fn clear_notes(self: Pin<&mut ChatModel>) -> bool;
        /// Reads older items too, when `has_more`.
        #[qinvokable]
        fn load_more(self: Pin<&mut ChatModel>);
        /// Opens an attachment's file.
        #[qinvokable]
        fn open_attachment(self: &ChatModel, entry_id: &QString);
        /// Shows an attachment's file in the file manager.
        #[qinvokable]
        fn show_attachment_in_folder(self: &ChatModel, entry_id: &QString);
        /// The chat's pictures shown in place, oldest first, as JSON
        /// (`[{ entryId, title, url, size, timestamp, incoming, canCopy }]`), for the viewer.
        #[qinvokable]
        fn pictures(self: &ChatModel) -> QString;
        /// Copies an attachment's picture to the clipboard.
        #[qinvokable]
        fn copy_attachment(self: &ChatModel, entry_id: &QString);
        /// Saves a copy of an attachment's file as `url` (a `file:` URL or path).
        #[qinvokable]
        fn save_attachment_as(self: &ChatModel, entry_id: &QString, url: &QString);
        /// Takes an attachment out of the chat (and this PC's timeline).
        #[qinvokable]
        fn remove_attachment(self: &ChatModel, entry_id: &QString);
        /// Takes copied files or a copied picture to ask about them: `pasted` says what they
        /// are. False when a paste means text.
        #[qinvokable]
        fn offer_paste(self: Pin<&mut ChatModel>) -> bool;
        /// Sends what `pasted` says to the device shown.
        #[qinvokable]
        fn send_pasted(self: Pin<&mut ChatModel>);
        /// Lets go of what `pasted` says, unsent.
        #[qinvokable]
        fn drop_pasted(self: Pin<&mut ChatModel>);
        /// Whether the chat shown is in front (its page in the active window),
        /// so a note that comes in needs no notification.
        #[qinvokable]
        fn set_in_front(self: &ChatModel, on: bool);
        /// The latest item in the chat with `device` as JSON (`{ kind, text,
        /// incoming, timestamp }`, `text` being an attachment's name), or ""
        /// when there's none.
        #[qinvokable]
        fn latest(self: &ChatModel, device: &QString) -> QString;
        /// The latest `count` items in the chat with `device`, oldest first,
        /// as a JSON list shaped like `latest` (Home's Chat card, #476).
        #[qinvokable]
        fn recent(self: &ChatModel, device: &QString, count: i32) -> QString;

        /// A note couldn't be sent: its text, to put back in the box.
        #[qsignal]
        fn send_failed(self: Pin<&mut ChatModel>, device: QString, text: QString);
    }

    impl cxx_qt::Threading for ChatModel {}
    impl cxx_qt::Initialize for ChatModel {}
}

/// A note, or a file, photo or recording that went between the two.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    /// For a send still in the queue, what the timeline will have once it's sent, with
    /// its place in the queue, negative, as the ID.
    entry: TimelineEntry,
    files: Files,
    /// A note's ID ("" for an attachment).
    note_id: String,
    attachment: Option<Attachment>,
    /// Files still to go.
    queued: Option<Queued>,
    prev_timestamp: i64,
}

/// How a send in the queue stands.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Queued {
    id: String,
    /// "waiting", "sending", "paused" or "failed".
    state: &'static str,
    /// In thousandths, of its bytes.
    progress: u32,
    /// Why it failed.
    reason: String,
    /// The files that can be cancelled one by one, the first [`LISTED_FILES`]; none for a
    /// single file or once the sending began.
    files: Vec<String>,
    file_count: usize,
}

impl Row {
    /// Takes what was found of an attachment's files since; whether that changed anything.
    fn renew_files(&mut self) -> bool {
        let renewed = self.files.renew();
        if renewed {
            self.attachment = Some(timeline::attachment(&self.entry, &self.files));
        }
        renewed
    }

    /// Stays the same while the row is shown, also as its files go from the queue to the
    /// timeline: both know the send by its transfer's ID.
    fn key(&self) -> String {
        match (&self.queued, &self.entry.ref_id) {
            (Some(queued), _) => format!("send:{}", queued.id),
            (None, Some(id)) if self.attachment.is_some() && !self.entry.incoming => format!("send:{id}"),
            _ => self.entry.id.to_string(),
        }
    }

    fn kind(&self) -> &'static str {
        match self.entry.kind {
            TimelineKind::Message => "note",
            other => other.as_str(),
        }
    }
}

pub struct ChatModelRust {
    device: QString,
    device_name: QString,
    online: bool,
    supported: bool,
    count: i32,
    has_notes: bool,
    has_waiting_notes: bool,
    has_more: bool,
    sending: bool,
    loading: bool,
    pasted: QString,
    revision: i32,
    rows: Vec<Row>,
    /// How many of the latest notes are read.
    limit: u32,
    /// How many were for the rows there are.
    shown_limit: u32,
}

impl Default for ChatModelRust {
    fn default() -> Self {
        Self {
            device: QString::default(),
            device_name: QString::default(),
            online: false,
            supported: false,
            count: 0,
            has_notes: false,
            has_waiting_notes: false,
            has_more: false,
            sending: false,
            loading: false,
            pasted: QString::default(),
            revision: 0,
            rows: Vec::new(),
            limit: PAGE_SIZE,
            shown_limit: PAGE_SIZE,
        }
    }
}

const ROLES: &[&str] = &[
    "entryId",
    "kind",
    "noteId",
    "text",
    "incoming",
    "timestamp",
    "prevTimestamp",
    "title",
    "size",
    "thumbUrl",
    "itemCount",
    "canOpen",
    "canShowInFolder",
    "media",
    "mediaUrl",
    "noteState",
    "queueId",
    "queueState",
    "progress",
    "reason",
    "files",
    "fileCount",
];
const USER_ROLE: i32 = 0x0100;

fn role_value(row: &Row, role: &str) -> QVariant {
    let text = |s: &str| QVariant::from(&QString::from(s));
    let e = &row.entry;
    let a = row.attachment.as_ref();
    let q = row.queued.as_ref();
    match role {
        "entryId" => text(&e.id.to_string()),
        "kind" => text(row.kind()),
        "noteId" => text(&row.note_id),
        "text" => text(if a.is_some() { "" } else { &e.detail }),
        "incoming" => QVariant::from(&e.incoming),
        "timestamp" => QVariant::from(&(e.timestamp as f64)),
        "prevTimestamp" => QVariant::from(&(row.prev_timestamp as f64)),
        "title" => text(a.map_or("", |a| &a.title)),
        "size" => text(a.map_or("", |a| &a.size)),
        "thumbUrl" => text(a.map_or("", |a| &a.thumb_url)),
        "itemCount" => QVariant::from(&(a.map_or(1, |a| a.item_count) as i32)),
        "canOpen" => QVariant::from(&a.is_some_and(|a| a.can_open)),
        "canShowInFolder" => QVariant::from(&a.is_some_and(|a| a.can_show_in_folder)),
        "media" => text(a.map_or("", |a| a.media)),
        "mediaUrl" => text(a.map_or("", |a| &a.media_url)),
        "noteState" => text(match e.note_state() {
            NoteState::Sent => "",
            NoteState::Waiting => "waiting",
            NoteState::Failed => "failed",
        }),
        "queueId" => text(q.map_or("", |q| &q.id)),
        "queueState" => text(q.map_or("", |q| q.state)),
        "progress" => QVariant::from(&(q.map_or(0.0, |q| f64::from(q.progress) / 1000.0))),
        "reason" => text(q.map_or("", |q| &q.reason)),
        "files" => text(&q.map_or_else(|| "[]".to_owned(), |q| json!(q.files).to_string())),
        "fileCount" => QVariant::from(&(q.map_or(0, |q| q.file_count) as i32)),
        _ => QVariant::default(),
    }
}

/// What Home shows of a chat item: its kind, its text (an attachment's
/// name), who sent it and when.
fn summary(row: &Row) -> serde_json::Value {
    let text = row.attachment.as_ref().map_or(&row.entry.detail, |a| &a.title);
    let e = &row.entry;
    json!({ "kind": row.kind(), "text": text, "incoming": e.incoming, "timestamp": e.timestamp })
}

/// The chat as rows, oldest first, from timeline entries newest first: its
/// notes, and the files, photos and recordings, each on the side of the
/// device that sent it (`incoming` is the other device's). Attachments show
/// what's known of their files.
fn build_rows(newest_first: &[TimelineEntry]) -> Vec<Row> {
    let mut prev = 0;
    newest_first
        .iter()
        .rev()
        .filter_map(|e| {
            let files = Files::of(e);
            let (note_id, attachment) = match e.kind {
                TimelineKind::Message => (e.ref_id.as_deref().and_then(chat::note_id)?.to_owned(), None),
                TimelineKind::File | TimelineKind::Photo | TimelineKind::Recording => {
                    (String::new(), Some(timeline::attachment(e, &files)))
                }
                _ => return None,
            };
            let row =
                Row { entry: e.clone(), files, note_id, attachment, queued: None, prev_timestamp: prev };
            prev = e.timestamp;
            Some(row)
        })
        .collect()
}

/// The files, photos and recordings still to go to `peer`, in the order the chat has them.
fn queued_files(s: &AppState, peer: DeviceId) -> Vec<(TimelineEntry, Queued)> {
    let mut sends: Vec<_> = s
        .send_queue
        .iter()
        .filter(|item| item.peer == peer && item.kind.is_file_based())
        .map(|item| {
            let paused = s
                .transfers
                .iter()
                .any(|t| t.transfer.id == item.id && t.transfer.state == TransferState::Paused);
            (sent_entry(item), queued(item, paused))
        })
        .collect();
    sends.sort_by_key(|(entry, _)| (entry.timestamp, entry.id.unsigned_abs()));
    sends
}

/// The timeline entry `item` will have once it's sent, as far as the chat shows it.
fn sent_entry(item: &QueueItem) -> TimelineEntry {
    // A folder opens as one, once it's sent. Of several files the first gives the picture,
    // and a second says there are more, without looking for thousands on the disk.
    let shown = if item.kind == QueueKind::Folder { 0 } else { 2 };
    let paths: Vec<_> = item.files.iter().take(shown).map(|f| f.path.to_string_lossy()).collect();
    TimelineEntry {
        id: -item.seq,
        kind: if item.kind == QueueKind::Recording { TimelineKind::Recording } else { TimelineKind::File },
        device_id: item.peer,
        device_name: item.peer_name.clone(),
        incoming: false,
        timestamp: item.created_at / 1000,
        title: item.title.clone(),
        detail: String::new(),
        target: paths.join("\n"),
        size_bytes: item.bytes_total,
        duration_secs: 0,
        ref_id: Some(item.id.clone()),
        clip_available: false,
    }
}

fn queued(item: &QueueItem, paused: bool) -> Queued {
    let (state, reason) = match &item.status {
        QueueStatus::Failed { why } | QueueStatus::Expired { why } => {
            ("failed", transfers::queue_reason(why))
        }
        _ if paused => ("paused", String::new()),
        QueueStatus::Sending => ("sending", String::new()),
        QueueStatus::Waiting => ("waiting", String::new()),
    };
    let done = item.bytes_done.min(item.bytes_total);
    let one_by_one = item.files.len() > 1 && !item.started && item.status != QueueStatus::Sending;
    Queued {
        id: item.id.clone(),
        state,
        progress: if item.bytes_total == 0 {
            0
        } else {
            (done as f64 / item.bytes_total as f64 * 1000.0) as u32
        },
        reason,
        files: if one_by_one {
            item.files.iter().take(LISTED_FILES).map(|f| f.name.clone()).collect()
        } else {
            Vec::new()
        },
        file_count: item.files.len(),
    }
}

/// Puts the sends still in the queue among `rows`, where they were added. One the
/// timeline has already was sent a moment ago, and is only there.
fn with_queued(mut rows: Vec<Row>, sends: Vec<(TimelineEntry, Queued)>) -> Vec<Row> {
    let sent: std::collections::HashSet<String> = rows
        .iter()
        .filter(|r| r.attachment.is_some() && !r.entry.incoming)
        .filter_map(|r| r.entry.ref_id.clone())
        .collect();
    rows.extend(sends.into_iter().filter(|(_, queued)| !sent.contains(&queued.id)).map(|(entry, queued)| {
        let files = Files::of(&entry);
        let attachment = Some(timeline::attachment(&entry, &files));
        Row { entry, files, note_id: String::new(), attachment, queued: Some(queued), prev_timestamp: 0 }
    }));
    // The timeline's own order, and what's queued in the same second after it: that's
    // where it will be, with the newest ID, once it's sent.
    rows.sort_by_key(|r| (r.entry.timestamp, r.queued.is_some(), r.entry.id.unsigned_abs()));
    let mut prev = 0;
    for row in &mut rows {
        row.prev_timestamp = std::mem::replace(&mut prev, row.entry.timestamp);
    }
    rows
}

/// The newest `limit` entries of lists read newest first, one per kind (each
/// its kind's newest `limit`, and whether that kind has older ones), newest
/// first; and whether there are older ones.
fn newest_first(lists: Vec<(Vec<TimelineEntry>, bool)>, limit: usize) -> (Vec<TimelineEntry>, bool) {
    let mut has_more = false;
    let mut all = Vec::new();
    for (entries, more) in lists {
        has_more |= more;
        all.extend(entries);
    }
    // The timeline's own order.
    all.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then(b.id.cmp(&a.id)));
    if all.len() > limit {
        all.truncate(limit);
        has_more = true;
    }
    (all, has_more)
}

impl cxx_qt::Initialize for qobject::ChatModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("ChatModel");
        self.as_mut().on_device_changed(Self::device_switched).release();
        super::subscribe(
            self.qt_thread(),
            Changes::TIMELINE | Changes::DEVICES | Changes::CAPABILITIES | Changes::STATUS,
            Self::refresh,
        );
        super::subscribe(self.qt_thread(), Changes::QUEUE | Changes::TRANSFERS, Self::refresh_queue);
    }
}

/// A chat as read from the database, with what's known of the files it names.
#[derive(Default)]
struct Loaded {
    rows: Vec<Row>,
    has_notes: bool,
    has_more: bool,
}

impl Loaded {
    /// Reads the chat, not on the GUI thread. Its files are waited for a moment, so
    /// that nothing in it changes size once it shows; `late` runs when they take longer.
    fn read(
        node: &nectarlink_core::Node,
        peer: DeviceId,
        limit: u32,
        late: impl FnOnce() + Send + 'static,
    ) -> Loaded {
        static LOOKS: Latest = Latest::new("chat-files");
        // The queue first: a send goes on the timeline before it leaves the queue, so one
        // that's through meanwhile is in one of the two, and never in neither.
        let sends = core_host::host().hub.read(|s| queued_files(s, peer));
        let (entries, has_more) = read_chat(node, peer, limit);
        let named = entries.iter().chain(sends.iter().map(|(entry, _)| entry));
        entry_files::look(&LOOKS, named, entry_files::WAIT, late);
        Loaded {
            rows: with_queued(build_rows(&entries), sends),
            has_notes: node.has_chat_notes(peer).unwrap_or(false),
            has_more,
        }
    }
}

impl qobject::ChatModel {
    fn peer(&self) -> Option<DeviceId> {
        super::parse_device(&self.device)
    }

    fn device_switched(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().limit = PAGE_SIZE;
        chat::set_shown(self.peer());
        // The other chat goes at once; until this one is read, it isn't called empty.
        let opens = self.peer().is_some() && core_host::node().is_some();
        self.as_mut().set_loading(opens);
        self.as_mut().show(Loaded::default(), PAGE_SIZE);
        self.refresh();
    }

    /// Something changed: reads the chat again away from the GUI thread.
    fn refresh(mut self: Pin<&mut Self>) {
        static READS: Latest = Latest::new("chat-read");
        self.as_mut().refresh_device();
        let (Some(peer), Some(node)) = (self.peer(), core_host::node()) else {
            let limit = self.limit;
            self.as_mut().set_loading(false);
            return self.show(Loaded::default(), limit);
        };
        let limit = self.limit;
        let qt = self.qt_thread();
        let filled = self.qt_thread();
        let late = move || {
            let _ = filled.queue(Self::renew_files);
        };
        READS.ask(
            move || Loaded::read(&node, peer, limit, late),
            move |loaded| {
                let _ = qt.queue(move |mut model| {
                    // Another chat was opened, or more of it, meanwhile.
                    if model.peer() == Some(peer) && model.limit == limit {
                        model.as_mut().show(loaded, limit);
                        model.set_loading(false);
                    }
                });
            },
        );
    }

    /// The send queue changed, several times a second while files go: shows how far they
    /// are. Files added, sent or gone take the chat read again, which has them on the
    /// timeline by then; until it's read a row stays as it is, so none blinks.
    fn refresh_queue(mut self: Pin<&mut Self>) {
        let Some(peer) = self.peer() else { return };
        let sends = core_host::host().hub.read(|s| queued_files(s, peer));
        let same = self
            .rows
            .iter()
            .filter_map(|r| r.queued.as_ref())
            .map(|q| (&q.id, &q.files, q.file_count))
            .eq(sends.iter().map(|(_, q)| (&q.id, &q.files, q.file_count)));
        if !same {
            return self.refresh();
        }
        let root = QModelIndex::default();
        for (_, queued) in sends {
            let at = self.rows.iter().position(|r| r.queued.as_ref().is_some_and(|q| q.id == queued.id));
            let Some(row) = at.filter(|&row| self.rows[row].queued.as_ref() != Some(&queued)) else {
                continue;
            };
            let old = self.rows[row].clone();
            self.as_mut().rust_mut().rows[row].queued = Some(queued);
            let roles = super::changed_roles(ROLES, USER_ROLE, |r| {
                (role_value(&old, r), role_value(&self.rows[row], r))
            });
            let index = self.index(row as i32, 0, &root);
            self.as_mut().data_changed(&index, &index, &roles);
        }
    }

    /// Shows what was found of the attachments' files since their rows were made.
    fn renew_files(mut self: Pin<&mut Self>) {
        let root = QModelIndex::default();
        for row in 0..self.rows.len() {
            // A row can name thousands of files: copied only when it changes.
            if !self.rows[row].files.clone().renew() {
                continue;
            }
            let mut now = self.rows[row].clone();
            now.renew_files();
            let roles = super::changed_roles(ROLES, USER_ROLE, |r| {
                (role_value(&self.rows[row], r), role_value(&now, r))
            });
            self.as_mut().rust_mut().rows[row] = now;
            let index = self.index(row as i32, 0, &root);
            self.as_mut().data_changed(&index, &index, &roles);
        }
    }

    /// The device's name and what it can do now, which take no database.
    fn refresh_device(mut self: Pin<&mut Self>) {
        // Never negative: QML reads it as `revision >= 0`.
        let revision = self.revision.checked_add(1).unwrap_or(0);
        self.as_mut().set_revision(revision);
        let peer = self.peer();
        let (name, online) = peer
            .map(|id| {
                core_host::host().hub.read(|s| {
                    let online = s.device(&id).is_some_and(|d| matches!(d.link, LinkState::Online { .. }));
                    (s.name_of(&id).unwrap_or_default(), online)
                })
            })
            .unwrap_or_default();
        let node = core_host::node();
        let supported = match (peer, &node) {
            (Some(id), Some(node)) => node.peer_offers(id, nectarlink_protocol::messages::chat::CAP),
            _ => false,
        };
        self.as_mut().set_device_name(QString::from(&name));
        self.as_mut().set_online(online);
        self.set_supported(supported);
    }

    /// Shows a chat read up to `limit` items.
    fn show(mut self: Pin<&mut Self>, loaded: Loaded, limit: u32) {
        let Loaded { rows: new, has_notes, has_more } = loaded;
        self.as_mut().rust_mut().shown_limit = limit;
        self.as_mut().set_has_notes(has_notes);
        self.as_mut().set_has_waiting_notes(new.iter().any(|r| r.entry.note_state() == NoteState::Waiting));
        self.as_mut().set_has_more(has_more);
        let root = QModelIndex::default();
        for edit in diff(&self.rows, &new, Row::key) {
            match edit {
                Edit::Remove(row) => {
                    let r = row as i32;
                    // SAFETY: row exists; begin/end are balanced.
                    unsafe {
                        self.as_mut().begin_remove_rows(&root, r, r);
                        self.as_mut().rust_mut().rows.remove(row);
                        self.as_mut().end_remove_rows();
                    }
                }
                Edit::Insert(row) => {
                    let r = row as i32;
                    // SAFETY: row <= len; begin/end are balanced.
                    unsafe {
                        self.as_mut().begin_insert_rows(&root, r, r);
                        self.as_mut().rust_mut().rows.insert(row, new[row].clone());
                        self.as_mut().end_insert_rows();
                    }
                }
                Edit::Change(row) => {
                    let (old, now) = (&self.rows[row], &new[row]);
                    let roles =
                        super::changed_roles(ROLES, USER_ROLE, |r| (role_value(old, r), role_value(now, r)));
                    self.as_mut().rust_mut().rows[row] = new[row].clone();
                    let index = self.index(row as i32, 0, &root);
                    self.as_mut().data_changed(&index, &index, &roles);
                }
            }
        }
        let count = self.rows.len() as i32;
        self.as_mut().set_count(count);
        // A look may have ended while these were on their way here.
        self.renew_files();
    }

    pub fn send(mut self: Pin<&mut Self>, text: &QString) {
        let text = String::from(text);
        let Some(peer) = self.peer() else { return };
        if text.trim().is_empty() || self.sending {
            return;
        }
        self.as_mut().set_sending(true);
        let qt = self.qt_thread();
        // The device it was for: another may be shown by the time it fails.
        let device = peer.to_string();
        chat::send(peer, text, move |failed| {
            let _ = qt.queue(move |mut object| {
                object.as_mut().set_sending(false);
                if let Some(text) = failed {
                    object.send_failed(QString::from(&device), QString::from(&text));
                }
            });
        });
    }

    pub fn edit(&self, note_id: &QString, text: &QString) {
        if let Some(peer) = self.peer() {
            chat::edit(peer, String::from(note_id), String::from(text));
        }
    }

    pub fn retry_note(&self, note_id: &QString) {
        if let Some(peer) = self.peer() {
            chat::retry(peer, &String::from(note_id));
        }
    }

    pub fn cancel_queued_file(&self, queue_id: &QString, index: i32, name: &QString) {
        if let Ok(index) = u32::try_from(index) {
            transfers::cancel_queued_file(&String::from(queue_id), index, &String::from(name));
        }
    }

    pub fn remove(&self, note_id: &QString) {
        if let Some(peer) = self.peer() {
            chat::delete(peer, String::from(note_id));
        }
    }

    pub fn clear_notes(mut self: Pin<&mut Self>) -> bool {
        let (Some(peer), Some(node)) = (self.peer(), core_host::node()) else { return false };
        if let Err(e) = node.clear_chat_notes(peer) {
            tracing::warn!(error = %e, "can't clear chat notes");
            show_message(tr!("Chat", "Couldn't clear chat."));
            return false;
        }
        self.as_mut().rust_mut().limit = PAGE_SIZE;
        self.refresh();
        true
    }

    pub fn load_more(mut self: Pin<&mut Self>) {
        // One page at a time: the reader may ask again while it's read.
        if !self.has_more || self.limit != self.shown_limit {
            return;
        }
        let limit = self.limit.saturating_add(PAGE_SIZE);
        self.as_mut().rust_mut().limit = limit;
        self.refresh();
    }

    pub fn open_attachment(&self, entry_id: &QString) {
        if let Some((row, a)) = self.find_attachment(entry_id) {
            timeline::open(&row.entry, &a.primary_path);
        }
    }

    pub fn show_attachment_in_folder(&self, entry_id: &QString) {
        if let Some((_, a)) = self.find_attachment(entry_id) {
            timeline::reveal(&a.primary_path);
        }
    }

    pub fn pictures(&self) -> QString {
        QString::from(&pictures_json(&self.rows))
    }

    pub fn copy_attachment(&self, entry_id: &QString) {
        if let Some((_, a)) = self.find_attachment(entry_id) {
            timeline::copy_image(Path::new(&a.primary_path));
        }
    }

    pub fn save_attachment_as(&self, entry_id: &QString, url: &QString) {
        let Some((_, a)) = self.find_attachment(entry_id) else { return };
        if let Some(to) = local_path(url) {
            save_copy(PathBuf::from(&a.primary_path), to);
        }
    }

    pub fn remove_attachment(&self, entry_id: &QString) {
        // One still in the queue isn't on the timeline: it's cancelled there.
        if let Some((row, _)) = self.find_attachment(entry_id).filter(|(row, _)| row.queued.is_none()) {
            timeline::remove(row.entry.id);
            chat_paste::removed(&row.entry.target);
        }
    }

    pub fn offer_paste(mut self: Pin<&mut Self>) -> bool {
        if self.peer().is_none() {
            return false;
        }
        let qt = self.qt_thread();
        let looked = move |json: String| {
            let _ = qt.queue(move |mut model| {
                // Not once it was answered.
                if !model.pasted.is_empty() {
                    model.as_mut().set_pasted(QString::from(&json));
                }
            });
        };
        let Some(json) = chat_paste::offer(looked) else { return false };
        self.as_mut().set_pasted(QString::from(&json));
        true
    }

    pub fn send_pasted(mut self: Pin<&mut Self>) {
        if let Some(peer) = self.peer() {
            chat_paste::send(peer);
        }
        self.as_mut().set_pasted(QString::default());
    }

    pub fn drop_pasted(mut self: Pin<&mut Self>) {
        chat_paste::forget();
        self.as_mut().set_pasted(QString::default());
    }

    fn find_attachment(&self, entry_id: &QString) -> Option<(&Row, &Attachment)> {
        let id = String::from(entry_id).parse::<i64>().ok()?;
        let row = self.rows.iter().find(|r| r.entry.id == id)?;
        Some((row, row.attachment.as_ref()?))
    }

    pub fn set_in_front(&self, on: bool) {
        chat::set_in_front(on);
    }

    pub fn latest(&self, device: &QString) -> QString {
        let (Some(peer), Some(node)) = (super::parse_device(device), core_host::node()) else {
            return QString::default();
        };
        let (entries, _) = read_chat(&node, peer, 1);
        match build_rows(&entries).pop() {
            Some(row) => QString::from(&summary(&row).to_string()),
            None => QString::default(),
        }
    }

    pub fn recent(&self, device: &QString, count: i32) -> QString {
        let (Some(peer), Some(node)) = (super::parse_device(device), core_host::node()) else {
            return QString::from("[]");
        };
        let (entries, _) = read_chat(&node, peer, count.clamp(1, 20) as u32);
        let rows: Vec<serde_json::Value> = build_rows(&entries).iter().map(summary).collect();
        QString::from(&serde_json::Value::Array(rows).to_string())
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let row = usize::try_from(index.row()).ok();
        let role = usize::try_from(role - USER_ROLE).ok().and_then(|r| ROLES.get(r));
        match (row.and_then(|r| self.rows.get(r)), role) {
            (Some(row), Some(role)) => role_value(row, role),
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut roles = QHash::<QHashPair_i32_QByteArray>::default();
        for (i, name) in ROLES.iter().enumerate() {
            roles.insert(USER_ROLE + i as i32, QByteArray::from(*name));
        }
        roles
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.rows.len() as i32
    }
}

/// The pictures among `rows` that show in place, oldest first, as JSON for the viewer.
fn pictures_json(rows: &[Row]) -> String {
    let pictures: Vec<_> = rows
        .iter()
        .filter_map(|r| r.attachment.as_ref().filter(|a| a.media == "image").map(|a| (r, a)))
        .map(|(r, a)| {
            json!({
                "entryId": r.entry.id.to_string(),
                "title": a.title,
                "url": a.media_url,
                "size": a.size,
                "timestamp": r.entry.timestamp,
                "incoming": r.entry.incoming,
                "canCopy": timeline::can_copy_image(&a.primary_path),
            })
        })
        .collect();
    serde_json::Value::Array(pictures).to_string()
}

/// A local path from a `file:` URL (or a path as it is).
fn local_path(url: &QString) -> Option<PathBuf> {
    let raw = QUrl::from(url)
        .to_local_file()
        .map(|p| String::from(&p))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| String::from(url));
    let raw = raw.trim();
    (!raw.is_empty()).then(|| PathBuf::from(raw))
}

/// Saves a copy of the file at `from` as `to`, off the UI thread.
fn save_copy(from: PathBuf, to: PathBuf) {
    nectarlink_core::threads::spawn("chat-save-copy", move || {
        if !from.exists() {
            return show_message(tr!("Chat", "That file was moved or deleted."));
        }
        // Saved over itself: it's already there.
        let same = to.exists() && std::fs::canonicalize(&from).ok() == std::fs::canonicalize(&to).ok();
        let copied = if same { Ok(0) } else { std::fs::copy(&from, &to) };
        match copied {
            Ok(_) => {
                let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                show_message(tr!("Chat", "Saved %1.", name));
            }
            Err(e) => {
                tracing::warn!(error = %e, "can't save a copy of a chat file");
                show_message(tr!("Chat", "The file couldn't be saved there. Choose another folder."));
            }
        }
    });
}

/// The latest `limit` items in the chat with `peer`, newest first, and
/// whether there are older ones.
fn read_chat(node: &nectarlink_core::Node, peer: DeviceId, limit: u32) -> (Vec<TimelineEntry>, bool) {
    let lists = KINDS.iter().map(|&kind| read_kind(node, peer, kind, limit)).collect();
    newest_first(lists, limit as usize)
}

/// The latest `limit` entries of `kind` with `peer`, newest first, and
/// whether there are older ones.
fn read_kind(
    node: &nectarlink_core::Node,
    peer: DeviceId,
    kind: TimelineKind,
    limit: u32,
) -> (Vec<TimelineEntry>, bool) {
    let mut entries = Vec::new();
    let mut has_more = false;
    let mut offset = 0u32;
    while offset < limit {
        let chunk = (limit - offset).min(nectarlink_core::MAX_TIMELINE_PAGE_LIMIT);
        let query =
            TimelineQuery { kind: Some(kind), device: Some(peer), search: None, offset, limit: chunk };
        let Ok(page) = node.timeline_page(&query) else { break };
        let fetched = page.entries.len() as u32;
        has_more = page.has_more;
        entries.extend(page.entries);
        if !has_more || fetched == 0 {
            break;
        }
        offset += fetched;
    }
    (entries, has_more)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: i64, ref_id: Option<&str>, timestamp: i64, incoming: bool) -> TimelineEntry {
        TimelineEntry {
            id,
            kind: TimelineKind::Message,
            device_id: DeviceId([1; 32]),
            device_name: "Pixel".into(),
            incoming,
            timestamp,
            title: String::new(),
            detail: format!("note {id}"),
            target: String::new(),
            size_bytes: 0,
            duration_secs: 0,
            ref_id: ref_id.map(Into::into),
            clip_available: false,
        }
    }

    #[test]
    fn notes_read_newest_first_show_oldest_first_with_the_one_before() {
        let entries = [
            note(3, Some("chat:c"), 300, false),
            note(2, None, 200, true),
            note(1, Some("chat:a"), 100, true),
        ];
        let rows = build_rows(&entries);
        assert_eq!(rows.len(), 2, "an entry without a note ID isn't a note");
        assert_eq!(
            (rows[0].note_id.as_str(), rows[0].prev_timestamp, rows[0].entry.incoming),
            ("a", 0, true)
        );
        assert_eq!(
            (rows[1].note_id.as_str(), rows[1].prev_timestamp, rows[1].entry.incoming),
            ("c", 100, false)
        );
        assert_eq!(rows[1].entry.detail, "note 3");
    }

    fn sent(id: i64, kind: TimelineKind, timestamp: i64, incoming: bool, target: &str) -> TimelineEntry {
        TimelineEntry {
            kind,
            title: format!("file {id}"),
            detail: String::new(),
            target: target.into(),
            size_bytes: 2048,
            ref_id: Some(format!("transfer-{id}")),
            ..note(id, None, timestamp, incoming)
        }
    }

    #[test]
    fn files_photos_and_recordings_sit_among_the_notes_in_time_order() {
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("beach.png");
        std::fs::write(&photo, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x08\0\0\0\x08").unwrap();
        let photo = photo.to_string_lossy().into_owned();
        let (entries, has_more) = newest_first(
            vec![
                (vec![note(5, Some("chat:e"), 500, true), note(1, Some("chat:a"), 100, false)], false),
                (vec![sent(4, TimelineKind::File, 400, false, "C:\\gone\\report.pdf")], false),
                (vec![sent(3, TimelineKind::Photo, 300, true, &photo)], false),
                (vec![sent(2, TimelineKind::Recording, 200, true, "")], false),
            ],
            10,
        );
        assert!(!has_more);
        let mut rows = build_rows(&entries);
        assert!(rows[3].attachment.as_ref().unwrap().can_open, "not called gone before it was looked for");
        entry_files::look_now(&entries);
        for row in &mut rows {
            row.renew_files();
        }
        assert_eq!(rows, build_rows(&entries));
        let order: Vec<_> = rows.iter().map(|r| (r.entry.id, r.kind())).collect();
        assert_eq!(order, [(1, "note"), (2, "recording"), (3, "photo"), (4, "file"), (5, "note")]);
        let sides: Vec<_> = rows.iter().map(|r| r.entry.incoming).collect();
        assert_eq!(sides, [false, true, true, false, true], "each on the side of whoever sent it");
        let prev: Vec<_> = rows.iter().map(|r| r.prev_timestamp).collect();
        assert_eq!(prev, [0, 100, 200, 300, 400]);

        assert!(rows[0].attachment.is_none());
        let image = rows[2].attachment.as_ref().unwrap();
        assert_eq!(image.title, "file 3");
        assert_eq!(image.size, "2 KB");
        assert!(image.thumb_url.starts_with("file:///"), "a photo on this PC shows itself");
        assert!(image.can_open && image.can_show_in_folder);
        assert_eq!(image.media, "image", "a picture on this PC opens in the chat's viewer");
        assert_eq!(image.media_url, image.thumb_url);
        assert_eq!(rows[3].attachment.as_ref().unwrap().media, "", "a file that's gone opens nowhere");
        assert_eq!(rows[1].attachment.as_ref().unwrap().media, "");

        let pictures: serde_json::Value = serde_json::from_str(&pictures_json(&rows)).unwrap();
        let pictures = pictures.as_array().unwrap();
        assert_eq!(pictures.len(), 1, "only pictures shown in place go to the viewer");
        assert_eq!(pictures[0]["entryId"], "3");
        assert_eq!(pictures[0]["url"], image.media_url.as_str());
        assert_eq!(pictures[0]["incoming"], true);
        let gone = rows[3].attachment.as_ref().unwrap();
        assert!(gone.thumb_url.is_empty() && !gone.can_open && !gone.can_show_in_folder);
    }

    fn waiting(seq: i64, id: &str, names: &[&str], at: i64) -> QueueItem {
        QueueItem {
            id: id.into(),
            seq,
            peer: DeviceId([1; 32]),
            peer_name: "Pixel".into(),
            kind: QueueKind::Files,
            status: QueueStatus::Waiting,
            created_at: at * 1000 + 400,
            expires_at: 0,
            attempts: 0,
            title: names[0].into(),
            detail: String::new(),
            bytes_total: 2048,
            bytes_done: 0,
            files_total: names.len() as u32,
            files_done: 0,
            files: names
                .iter()
                .map(|name| nectarlink_core::QueuedFileSpec {
                    path: PathBuf::from("C:\\gone").join(name),
                    uri: None,
                    name: (*name).into(),
                    folder: None,
                    size: 1024,
                    mtime_ms: 0,
                    staged: false,
                    resolved: false,
                    blake3: None,
                })
                .collect(),
            started: false,
        }
    }

    fn sends(items: &[QueueItem]) -> Vec<(TimelineEntry, Queued)> {
        items.iter().map(|item| (sent_entry(item), queued(item, false))).collect()
    }

    #[test]
    fn files_that_wait_stand_where_they_were_added_and_stay_there_once_sent() {
        let notes = [note(2, Some("chat:b"), 300, false), note(1, Some("chat:a"), 100, true)];
        let queue = [waiting(7, "t1", &["a.pdf"], 200), waiting(8, "t2", &["b.pdf", "c.pdf"], 200)];
        let before = with_queued(build_rows(&notes), sends(&queue));
        let states: Vec<_> = before.iter().map(|r| r.queued.as_ref().map(|q| q.state)).collect();
        assert_eq!(states, [None, Some("waiting"), Some("waiting"), None]);
        let prev: Vec<_> = before.iter().map(|r| r.prev_timestamp).collect();
        assert_eq!(prev, [0, 100, 200, 200]);
        assert!(before[1].queued.as_ref().unwrap().files.is_empty(), "a single file is cancelled as it is");
        assert_eq!(before[2].queued.as_ref().unwrap().files, ["b.pdf", "c.pdf"]);

        // The first is through: the timeline has it, the queue still does for a moment.
        let mut entry = sent(3, TimelineKind::File, 200, false, "C:\\gone\\a.pdf");
        entry.ref_id = Some("t1".into());
        entry.title = "a.pdf".into();
        let entries = [notes[0].clone(), entry, notes[1].clone()];
        for queue in [&queue[..], &queue[1..]] {
            let after = with_queued(build_rows(&entries), sends(queue));
            let keys = |rows: &[Row]| rows.iter().map(Row::key).collect::<Vec<_>>();
            assert_eq!(keys(&after), keys(&before), "the same rows in the same places");
            assert!(after[1].queued.is_none(), "once, as sent");
            assert_eq!(diff(&before, &after, Row::key), [Edit::Change(1)]);
        }
    }

    #[test]
    fn a_queued_send_says_how_it_stands() {
        let mut item = waiting(1, "t", &["a.pdf", "b.pdf"], 100);
        item.status = QueueStatus::Sending;
        item.started = true;
        item.bytes_done = 512;
        let going = queued(&item, false);
        assert_eq!((going.state, going.progress), ("sending", 250));
        assert!(going.files.is_empty(), "they go together by now");
        assert_eq!(going.file_count, 2);
        assert_eq!(queued(&item, true).state, "paused");
        item.status = QueueStatus::Failed { why: nectarlink_core::NotSent::Unreachable };
        let failed = queued(&item, true);
        assert_eq!((failed.state, failed.reason.as_str()), ("failed", "Device unreachable"));
        let many: Vec<String> = (0..600).map(|n| format!("{n}.jpg")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let many = queued(&waiting(2, "t", &many, 100), false);
        assert_eq!((many.files.len(), many.file_count), (LISTED_FILES, 600));
    }

    #[test]
    fn other_kinds_and_other_messages_stay_out_of_the_chat() {
        let link = TimelineEntry { kind: TimelineKind::Link, ..note(2, None, 200, true) };
        let clip = TimelineEntry { kind: TimelineKind::Clip, ..note(3, None, 300, true) };
        let rows = build_rows(&[clip, link, note(1, Some("chat:a"), 100, true)]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].note_id, "a");
    }

    #[test]
    fn only_the_newest_items_across_kinds_are_kept() {
        let (entries, has_more) = newest_first(
            vec![
                (vec![note(4, Some("chat:d"), 400, true), note(1, Some("chat:a"), 100, true)], false),
                (
                    vec![
                        sent(3, TimelineKind::File, 300, false, ""),
                        sent(2, TimelineKind::File, 300, true, ""),
                    ],
                    false,
                ),
            ],
            3,
        );
        let ids: Vec<_> = entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, [4, 3, 2], "newest first, the later of two at the same second first");
        assert!(has_more, "one was left out");

        let (entries, has_more) = newest_first(vec![(vec![note(1, Some("chat:a"), 100, true)], true)], 5);
        assert_eq!(entries.len(), 1);
        assert!(has_more, "a kind with older entries means there's more");
    }

    #[test]
    fn pictures_and_videos_are_told_apart_by_their_names() {
        let dir = tempfile::tempdir().unwrap();
        let save = |name: &str, content: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, content).unwrap();
            path.to_string_lossy().into_owned()
        };
        let file = |name: &str| save(name, b"\xff\xd8\xff\xc0\0\x11\x08\0\x08\0\x08");
        let media = |target: &str| {
            let entry = sent(1, TimelineKind::File, 100, true, target);
            entry_files::look_now([&entry]);
            timeline::attachment(&entry, &Files::of(&entry)).media
        };
        assert_eq!(media(&file("IMG_1.JPG")), "image");
        assert_eq!(media(&file("clip.webp")), "image");
        assert_eq!(media(&file("trip.mp4")), "video");
        assert_eq!(media(&file("VID_2.MOV")), "video");
        assert_eq!(media(&save("note.jpg", b"<svg/>")), "", "a picture by name only is a file");
        assert_eq!(media(&file("report.pdf")), "", "other files open in their own app");
        assert_eq!(media(&file("photo.heic")), "", "Qt can't draw HEIC");
        let two = format!("{}\n{}", file("a.jpg"), file("b.jpg"));
        assert_eq!(media(&two), "", "several files open as before");
    }
}
