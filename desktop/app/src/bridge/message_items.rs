// SPDX-License-Identifier: GPL-3.0-or-later
//! `MessageItems`: the open conversation's messages on the Messages page as a
//! Qt list model, newest first (matching `messageList`'s bottom-up `ListView`),
//! updated in place with `logic::rows::diff`. One-time code detection runs once
//! per new or edited message body and is reused on subsequent refreshes, so a
//! new text arriving sends QML one inserted row instead of rebuilding and
//! reparsing the whole conversation.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    pin::Pin,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QStringList, QVariant,
};

use super::{Edit, diff};
use crate::messages::{self, MessageAudio, MessageRow};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;

        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        type QList_QVariant = cxx_qt_lib::QList<cxx_qt_lib::QVariant>;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qml_singleton]
        /// Messages in the open conversation.
        #[qproperty(i32, count)]
        /// Goes up whenever a message changes, moves, comes or goes.
        #[qproperty(i32, revision)]
        type MessageItems = super::MessageItemsRust;
    }

    // Inherited from QAbstractListModel.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(
            self: Pin<&mut MessageItems>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut MessageItems>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(
            self: Pin<&mut MessageItems>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut MessageItems>);
        #[inherit]
        fn index(self: &MessageItems, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut MessageItems>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &MessageItems, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &MessageItems) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &MessageItems, parent: &QModelIndex) -> i32;

        /// Message IDs oldest first (for selection range, Select all, and copying).
        #[qinvokable]
        fn ids(self: &MessageItems) -> QList_QVariant;
        /// Row index (newest first) of the message with `id`, or `-1`.
        #[qinvokable]
        #[cxx_name = "indexOfId"]
        fn index_of_id(self: &MessageItems, id: &QString) -> i32;
        /// Non-empty message bodies of `ids`, oldest first, joined by newlines.
        #[qinvokable]
        #[cxx_name = "textOf"]
        fn text_of(self: &MessageItems, ids: &QStringList) -> QString;
    }

    impl cxx_qt::Threading for MessageItems {}
    impl cxx_qt::Initialize for MessageItems {}
}

/// One message row as the model holds it: the typed [`MessageRow`] plus its
/// detected one-time code, cached so unchanged messages never re-scan their
/// text on later updates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) row: MessageRow,
    pub(crate) code: String,
}

impl Row {
    pub(crate) fn new(row: MessageRow, prev: Option<&Row>) -> Self {
        let code = match prev {
            Some(old) if old.row.outgoing == row.outgoing && old.row.body == row.body => old.code.clone(),
            _ if row.outgoing => String::new(),
            _ => messages::one_time_code(&row.body).unwrap_or_default(),
        };
        Self { row, code }
    }
}

/// Builds model rows from `items`, reusing cached one-time codes from `old`.
pub(crate) fn rows_from(items: Vec<MessageRow>, old: &[Row]) -> Vec<Row> {
    let by_id: HashMap<&str, &Row> = old.iter().map(|r| (r.row.id.as_str(), r)).collect();
    items
        .into_iter()
        .map(|item| {
            let prev = by_id.get(item.id.as_str()).copied();
            Row::new(item, prev)
        })
        .collect()
}

#[derive(Default)]
pub struct MessageItemsRust {
    count: i32,
    revision: i32,
    /// Open conversation's messages, newest first.
    rows: Vec<Row>,
}

/// The `MessageItems` thread handle while QML has it.
static MESSAGE_ITEMS: OnceLock<Mutex<Option<CxxQtThread<qobject::MessageItems>>>> = OnceLock::new();
/// A queued refresh is already pending.
static SCHEDULED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The `MessageItems` QML made, on the Qt thread that made it, from
    /// `initialize` until `drop`: [`apply_now`] updates it in place before
    /// `Messages.thread` changes.
    static LIVE: Cell<*mut qobject::MessageItems> = const { Cell::new(std::ptr::null_mut()) };
    /// `MessageItems` is applying an update on this thread now.
    static REFRESHING: Cell<bool> = const { Cell::new(false) };
}

fn queue_refresh() {
    let Some(qt) =
        MESSAGE_ITEMS.get().and_then(|cell| cell.lock().unwrap_or_else(|e| e.into_inner()).clone())
    else {
        return;
    };
    if SCHEDULED.swap(true, Ordering::AcqRel) {
        return;
    }
    let queued = qt.queue(|object| {
        SCHEDULED.store(false, Ordering::Release);
        object.refresh();
    });
    if queued.is_err() {
        SCHEDULED.store(false, Ordering::Release);
    }
}

/// Updates `MessageItems` in place on the Qt thread with `items` (from
/// `Messages::update_view`), BEFORE `Messages.thread` changes so `onThreadChanged`
/// sees the new conversation's messages already loaded. Falls back to a queued
/// refresh on reentrancy; before QML instantiates the singleton, `initialize`
/// loads the current conversation's messages directly.
pub(super) fn apply_now(items: Vec<MessageRow>) {
    let live = LIVE.with(Cell::get);
    if live.is_null() {
        return;
    }
    if REFRESHING.with(Cell::get) {
        queue_refresh();
        return;
    }
    // SAFETY: LIVE is set only on the Qt thread that created the singleton,
    // cleared in Drop, and REFRESHING guards against mutable aliasing.
    unsafe { Pin::new_unchecked(&mut *live) }.apply(items);
}

impl cxx_qt::Initialize for qobject::MessageItems {
    fn initialize(mut self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        *MESSAGE_ITEMS.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()) = Some(qt);
        // SAFETY: only the address is kept for `apply_now`; the object is never moved out of.
        let live: *mut qobject::MessageItems = unsafe { self.as_mut().get_unchecked_mut() };
        LIVE.with(|cell| cell.set(live));
        // Load the open conversation's messages in the first frame.
        self.as_mut().refresh();
    }
}

impl Drop for MessageItemsRust {
    fn drop(&mut self) {
        if let Some(cell) = MESSAGE_ITEMS.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        let _ = LIVE.try_with(|cell| cell.set(std::ptr::null_mut()));
    }
}

/// Model roles (Qt::UserRole + n): the keys of the message JSON `MessagesPage`
/// parsed (except `id`, which is `messageId`), plus `hasPrev`, `prevDate` and
/// `prevSender` for day separators and group sender grouping.
const ROLES: &[&str] = &[
    "messageId",
    "body",
    "date",
    "outgoing",
    "status",
    "images",
    "audios",
    "attachments",
    "sender",
    "code",
    "hasPrev",
    "prevDate",
    "prevSender",
];
const USER_ROLE: i32 = 0x0100;

fn role_id(name: &str) -> i32 {
    ROLES.iter().position(|r| *r == name).map_or(USER_ROLE, |i| USER_ROLE + i as i32)
}

fn images_json(images: &[String]) -> String {
    if images.is_empty() { String::new() } else { serde_json::to_string(images).unwrap_or_default() }
}

fn audios_json(audios: &[MessageAudio]) -> String {
    if audios.is_empty() {
        String::new()
    } else {
        serde_json::Value::Array(audios.iter().map(MessageAudio::to_json).collect()).to_string()
    }
}

fn role_value(row: &Row, role: &str) -> QVariant {
    let text = |s: &str| QVariant::from(&QString::from(s));
    let m = &row.row;
    match role {
        "messageId" => text(&m.id),
        "body" => text(&m.body),
        // A JS number, as the JSON's was.
        "date" => QVariant::from(&(m.date as f64)),
        "outgoing" => QVariant::from(&m.outgoing),
        "status" => text(&m.status),
        // Empty string when there are none (the common case), JSON array otherwise.
        "images" => text(&images_json(&m.images)),
        "audios" => text(&audios_json(&m.audios)),
        "attachments" => QVariant::from(&i32::try_from(m.attachments).unwrap_or(i32::MAX)),
        "sender" => text(&m.sender),
        "code" => text(&row.code),
        "hasPrev" => QVariant::from(&m.has_prev),
        "prevDate" => QVariant::from(&(m.prev_date as f64)),
        "prevSender" => text(&m.prev_sender),
        _ => QVariant::default(),
    }
}

/// Only the roles that differ, so a picture arriving only updates `images` and
/// loading older messages only updates `hasPrev`/`prevDate`/`prevSender` on the
/// previously oldest bubble.
pub(crate) fn changed_roles(old: &Row, new: &Row) -> QList<i32> {
    let mut roles = QList::<i32>::default();
    let (a, b) = (&old.row, &new.row);
    for (differs, name) in [
        (a.id != b.id, "messageId"),
        (a.body != b.body, "body"),
        (a.date != b.date, "date"),
        (a.outgoing != b.outgoing, "outgoing"),
        (a.status != b.status, "status"),
        (a.images != b.images, "images"),
        (a.audios != b.audios, "audios"),
        (a.attachments != b.attachments, "attachments"),
        (a.sender != b.sender, "sender"),
        (old.code != new.code, "code"),
        (a.has_prev != b.has_prev, "hasPrev"),
        (a.prev_date != b.prev_date, "prevDate"),
        (a.prev_sender != b.prev_sender, "prevSender"),
    ] {
        if differs {
            roles.append(role_id(name));
        }
    }
    roles
}

/// UTF-16 units QML reads for `row` (for `messages_update_cost`): all roles on
/// an insert, or only the roles in `roles` on a `dataChanged`.
#[cfg(test)]
pub(crate) fn row_utf16_units(row: &Row, roles: Option<&QList<i32>>) -> usize {
    let m = &row.row;
    let field_units = |name: &str| -> usize {
        match name {
            "messageId" => m.id.encode_utf16().count(),
            "body" => m.body.encode_utf16().count(),
            "status" => m.status.encode_utf16().count(),
            "images" => images_json(&m.images).encode_utf16().count(),
            "audios" => audios_json(&m.audios).encode_utf16().count(),
            "sender" => m.sender.encode_utf16().count(),
            "code" => row.code.encode_utf16().count(),
            "prevSender" => m.prev_sender.encode_utf16().count(),
            _ => 0,
        }
    };
    match roles {
        None => ROLES.iter().map(|r| field_units(r)).sum(),
        Some(list) => list
            .iter()
            .filter_map(|id| usize::try_from(*id - USER_ROLE).ok().and_then(|i| ROLES.get(i)))
            .map(|r| field_units(r))
            .sum(),
    }
}

impl qobject::MessageItems {
    fn refresh(self: Pin<&mut Self>) {
        self.apply(messages::message_rows());
    }

    fn apply(mut self: Pin<&mut Self>, items: Vec<MessageRow>) {
        let outer = REFRESHING.with(|r| r.replace(true));
        let new = rows_from(items, &self.rows);
        let root = QModelIndex::default();
        let edits = diff(&self.rows, &new, |r| r.row.id.clone());
        let changed = !edits.is_empty();
        for edit in edits {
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
                    let roles = changed_roles(&self.rows[row], &new[row]);
                    self.as_mut().rust_mut().rows[row] = new[row].clone();
                    let index = self.index(row as i32, 0, &root);
                    self.as_mut().data_changed(&index, &index, &roles);
                }
            }
        }
        let count = self.rows.len() as i32;
        self.as_mut().set_count(count);
        if changed {
            let revision = self.revision().wrapping_add(1).max(0);
            self.as_mut().set_revision(revision);
        }
        REFRESHING.with(|r| r.set(outer));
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

    pub fn ids(&self) -> QList<QVariant> {
        // Oldest first, matching `MessagesPage.messageOrder` for selection and copying.
        let mut out = QList::<QVariant>::default();
        for row in self.rows.iter().rev() {
            out.append(QVariant::from(&QString::from(&row.row.id)));
        }
        out
    }

    pub fn index_of_id(&self, id: &QString) -> i32 {
        let wanted = String::from(id);
        if wanted.is_empty() {
            return -1;
        }
        self.rows.iter().position(|r| r.row.id == wanted).map_or(-1, |i| i as i32)
    }

    pub fn text_of(&self, ids: &QStringList) -> QString {
        let wanted: HashSet<String> =
            QList::<QString>::from(ids).iter().map(String::from).filter(|s| !s.is_empty()).collect();
        if wanted.is_empty() {
            return QString::default();
        }
        let joined: Vec<&str> = self
            .rows
            .iter()
            .rev()
            .filter(|r| wanted.contains(&r.row.id) && !r.row.body.is_empty())
            .map(|r| r.row.body.as_str())
            .collect();
        QString::from(&joined.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use nectarlink_core::{ChatMessageRecord, DeviceId, SmsMessage, SmsPart, SmsThread};
    use serde_json::{Value, json};

    use super::*;
    use crate::bridge::{
        bench::Lcg,
        pins::{bridge_members, fn_body, owned, sorted, sources},
    };
    use crate::messages::{chat_message_json, chat_message_rows, message_json, sms_message_rows};
    use crate::messages_local::Local;

    /// Reads one `Row` back through its `QVariant` roles into the JSON object
    /// the old `MessagesPage.messageRows` built (old JSON + `hasPrev`/`prevDate`/`prevSender`).
    fn row_as_json(row: &Row) -> Value {
        let str_role = |r: &str| String::from(&role_value(row, r).value_or_default::<QString>());
        let images_str = str_role("images");
        let images: Value =
            if images_str.is_empty() { json!([]) } else { serde_json::from_str(&images_str).unwrap() };
        let audios_str = str_role("audios");
        let audios: Value =
            if audios_str.is_empty() { json!([]) } else { serde_json::from_str(&audios_str).unwrap() };
        let sender = str_role("sender");
        let code = str_role("code");
        json!({
            "id": str_role("messageId"),
            "body": str_role("body"),
            "date": role_value(row, "date").value_or_default::<f64>() as i64,
            "outgoing": role_value(row, "outgoing").value_or_default::<bool>(),
            "status": str_role("status"),
            "images": images,
            "audios": audios,
            "attachments": role_value(row, "attachments").value_or_default::<i32>(),
            "sender": if sender.is_empty() { Value::Null } else { Value::from(sender) },
            "code": if code.is_empty() { Value::Null } else { Value::from(code) },
            "hasPrev": role_value(row, "hasPrev").value_or_default::<bool>(),
            "prevDate": role_value(row, "prevDate").value_or_default::<f64>() as i64,
            "prevSender": str_role("prevSender"),
        })
    }

    /// Replays the old QML `MessagesPage.messageRows` transform on the old
    /// oldest-first JSON array: reverses it and attaches `hasPrev`/`prevDate`/`prevSender`.
    fn old_message_rows_json(oldest_first: &[Value]) -> Vec<Value> {
        let mut out = Vec::with_capacity(oldest_first.len());
        for i in (0..oldest_first.len()).rev() {
            let mut item = oldest_first[i].clone();
            let before = if i > 0 { Some(&oldest_first[i - 1]) } else { None };
            item["hasPrev"] = json!(before.is_some());
            item["prevDate"] = json!(before.map_or(0, |b| b["date"].as_i64().unwrap_or(0)));
            item["prevSender"] = json!(before.and_then(|b| b["sender"].as_str()).unwrap_or(""));
            out.push(item);
        }
        out
    }

    fn apply_edits(old: &[Row], new: &[Row]) -> (Vec<Row>, Vec<Edit>) {
        let mut rows = old.to_vec();
        let edits = diff(old, new, |r| r.row.id.clone());
        for edit in &edits {
            match *edit {
                Edit::Remove(r) => {
                    rows.remove(r);
                }
                Edit::Insert(r) => rows.insert(r, new[r].clone()),
                Edit::Change(r) => {
                    let roles = changed_roles(&rows[r], &new[r]);
                    assert!(!roles.is_empty(), "Change edit must report at least one changed role");
                    rows[r] = new[r].clone();
                }
            }
        }
        (rows, edits)
    }

    fn sms_msg(id: &str, address: &str, body: &str, date: i64, outgoing: bool) -> SmsMessage {
        SmsMessage {
            id: id.into(),
            thread: "g1".into(),
            address: address.into(),
            body: body.into(),
            date,
            outgoing,
            status: outgoing.then(|| "sent".into()),
            parts: Vec::new(),
            sim: None,
        }
    }

    // Differential test: random event tapes on SMS conversations (new messages,
    // older pages appended, picture downloads, audio parts, status updates,
    // message deletions, conversation switches) produce the exact same rows as
    // the old JSON + QML messageRows transform, never resetting the model.
    #[test]
    fn random_sms_message_tapes_match_old_json_and_land_without_reset() {
        let group = SmsThread {
            id: "g1".into(),
            addresses: vec!["+15550100".into(), "+15550101".into()],
            names: vec!["Alice".into(), "Bob".into()],
            snippet: String::new(),
            date: 0,
            unread: 0,
            fresh: None,
            photo: None,
        };
        for seed in 0..80u64 {
            let mut rng = Lcg(seed + 11);
            let mut msgs: Vec<SmsMessage> = Vec::new();
            let mut pictures: HashMap<String, PathBuf> = HashMap::new();
            let mut local = Local::default();
            let mut shown: Vec<Row> = Vec::new();
            let mut next_id = 0usize;
            let mut newest_ts = 1_765_000_000_000i64;
            let mut oldest_ts = newest_ts;

            for _ in 0..50 {
                match rng.below(7) {
                    0 | 1 => {
                        next_id += 1;
                        newest_ts += 60_000;
                        let outgoing = rng.below(3) == 0;
                        let body = if rng.below(5) == 0 {
                            format!("Your verification code is {:06}", 100_000 + next_id)
                        } else {
                            format!("message {next_id}")
                        };
                        let addr = if rng.below(2) == 0 { "+15550100" } else { "+15550101" };
                        let mut m = sms_msg(&format!("m{next_id}"), addr, &body, newest_ts, outgoing);
                        if rng.below(4) == 0 {
                            m.parts.push(SmsPart {
                                id: format!("img{next_id}"),
                                mime: "image/jpeg".into(),
                                size: 42_000,
                            });
                        }
                        if rng.below(6) == 0 {
                            m.parts.push(SmsPart {
                                id: format!("aud{next_id}"),
                                mime: "audio/mp4".into(),
                                size: 12_000,
                            });
                        }
                        msgs.insert(0, m);
                    }
                    2 => {
                        // Load an older page (appended at the end of newest-first list).
                        for _ in 0..3 {
                            next_id += 1;
                            oldest_ts -= 60_000;
                            msgs.push(sms_msg(
                                &format!("old{next_id}"),
                                "+15550100",
                                &format!("older {next_id}"),
                                oldest_ts,
                                rng.below(2) == 0,
                            ));
                        }
                    }
                    3 if !msgs.is_empty() => {
                        // A picture finishes downloading.
                        let at = rng.below(msgs.len());
                        if let Some(part) = msgs[at].parts.first() {
                            pictures.insert(part.id.clone(), PathBuf::from(format!("/tmp/{}.jpg", part.id)));
                        }
                    }
                    4 if !msgs.is_empty() => {
                        // Delivery status or body changes.
                        let at = rng.below(msgs.len());
                        msgs[at].status = Some("failed".into());
                    }
                    5 if !msgs.is_empty() => {
                        // Delete one message locally.
                        let at = rng.below(msgs.len());
                        let (id, date) = (msgs[at].id.clone(), msgs[at].date);
                        local.delete_messages("g1", [(id.as_str(), date)], None);
                    }
                    6 => {
                        // Switch conversation (clear and start fresh).
                        msgs.clear();
                        local = Local::default();
                    }
                    _ => {}
                }

                let old_oldest_first: Vec<Value> = msgs
                    .iter()
                    .rev()
                    .filter(|m| !local.message_hidden("g1", &m.id, m.date))
                    .map(|m| {
                        let sender = if m.outgoing {
                            None
                        } else if m.address == "+15550100" {
                            Some("Alice".to_owned())
                        } else {
                            Some("Bob".to_owned())
                        };
                        message_json(m, &pictures, sender)
                    })
                    .collect();
                let expected = old_message_rows_json(&old_oldest_first);

                let next_items = sms_message_rows(&msgs, &pictures, Some(&group), &local, "g1");
                let next_rows = rows_from(next_items, &shown);
                let (applied, edits) = apply_edits(&shown, &next_rows);
                assert_eq!(applied, next_rows, "seed {seed}");
                assert!(edits.len() <= shown.len() + next_rows.len(), "seed {seed}: too many edits");

                let actual: Vec<Value> = applied.iter().map(row_as_json).collect();
                assert_eq!(actual, expected, "seed {seed}: model roles diverge from old JSON");
                shown = applied;
            }
        }
    }

    // Differential test for mirrored chat conversations (including pending and
    // failed replies and deleted-thread cutoff).
    #[test]
    fn chat_message_rows_match_old_json() {
        let peer = DeviceId([3; 32]);
        let record =
            |id: i64, sender: Option<&str>, text: &str, time_ms: i64, self_sent: bool| ChatMessageRecord {
                id,
                peer,
                thread_id: "chat:wa:1".into(),
                sender: sender.map(Into::into),
                text: text.into(),
                time_ms,
                self_sent,
                avatar: None,
            };
        let failed = vec![record(-2, None, "unsent", 400, true)];
        let stored = vec![
            record(1, Some("Ana"), "hello", 100, false),
            record(2, Some("Ana"), "243928 is your OTP", 200, false),
            record(-1, None, "sending", 300, true),
            failed[0].clone(),
        ];
        let local = Local::default();
        let old_oldest_first: Vec<Value> =
            stored.iter().map(|m| chat_message_json(m, failed.iter().any(|f| f.id == m.id))).collect();
        let expected = old_message_rows_json(&old_oldest_first);

        let items = chat_message_rows(&stored, &failed, &local, "chat:wa:1");
        let rows = rows_from(items, &[]);
        let actual: Vec<Value> = rows.iter().map(row_as_json).collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn a_new_text_is_one_insert_and_a_picture_arriving_changes_one_role() {
        let local = Local::default();
        let mut msgs: Vec<SmsMessage> = (0..20)
            .rev()
            .map(|i| {
                let mut m = sms_msg(&format!("m{i}"), "+1555", &format!("text {i}"), 1000 + i * 100, false);
                if i == 19 {
                    m.parts.push(SmsPart { id: "p1".into(), mime: "image/jpeg".into(), size: 1000 });
                }
                m
            })
            .collect();
        let mut pics = HashMap::new();
        let first = rows_from(sms_message_rows(&msgs, &pics, None, &local, "t"), &[]);

        // Picture arrives for the newest bubble (row 0): one Change, one role.
        pics.insert("p1".into(), PathBuf::from("/tmp/p1.jpg"));
        let with_pic = rows_from(sms_message_rows(&msgs, &pics, None, &local, "t"), &first);
        let (_, edits) = apply_edits(&first, &with_pic);
        assert_eq!(edits, [Edit::Change(0)]);
        let roles = changed_roles(&first[0], &with_pic[0]);
        assert_eq!(roles.len(), 1);
        assert_eq!(roles.get(0), Some(&role_id("images")));

        // New text arrives: one Insert at 0, nothing else touched.
        msgs.insert(0, sms_msg("m20", "+1555", "brand new", 5000, false));
        let with_new = rows_from(sms_message_rows(&msgs, &pics, None, &local, "t"), &with_pic);
        let (_, edits) = apply_edits(&with_pic, &with_new);
        assert_eq!(edits, [Edit::Insert(0)]);

        // Older message loaded at the bottom (oldest end): previous oldest
        // updates its prev_* roles only, and the older one is inserted after it.
        msgs.push(sms_msg("m_old", "+1555", "earlier", 500, false));
        let with_old = rows_from(sms_message_rows(&msgs, &pics, None, &local, "t"), &with_new);
        let (_, edits) = apply_edits(&with_new, &with_old);
        assert_eq!(edits, [Edit::Change(20), Edit::Insert(21)]);
        let roles = changed_roles(&with_new[20], &with_old[20]);
        assert_eq!(roles.len(), 2);
        assert_eq!(roles.get(0), Some(&role_id("hasPrev")));
        assert_eq!(roles.get(1), Some(&role_id("prevDate")));
    }

    // W2-BRIDGE-PIN: properties and invokables MessagesPage reads on MessageItems.
    #[test]
    fn message_items_keeps_every_property_and_invokable_qml_reads() {
        let members = bridge_members(&sources(&["src/bridge/message_items.rs"]));
        assert_eq!(sorted(members.properties), sorted(owned(&["count: i32", "revision: i32"])));
        for invokable in
            ["ids() -> QList_QVariant", "indexOfId(&QString) -> i32", "textOf(&QStringList) -> QString"]
        {
            assert!(
                members.invokables.contains(&invokable.to_owned()),
                "missing {invokable} in {:?}",
                members.invokables
            );
        }
    }

    // MessageItems loads the open conversation's messages as QML makes it, and
    // Messages::update_view updates both models BEFORE changing Messages.thread
    // so onThreadChanged positions messageList on the new conversation's rows.
    #[test]
    fn message_items_starts_loaded_and_updates_before_thread_changes() {
        let init = fn_body(
            &sources(&["src/bridge/message_items.rs"]),
            "impl cxx_qt::Initialize for qobject::MessageItems",
            "initialize",
        );
        assert!(init.contains("self.as_mut().refresh();"), "{init}");

        let update = fn_body(&sources(&["src/bridge/messages.rs"]), "impl qobject::Messages", "update_view");
        let threads_pos = update
            .find("message_threads::apply_now(")
            .unwrap_or_else(|| panic!("missing threads:\n{update}"));
        let items_pos =
            update.find("message_items::apply_now(").unwrap_or_else(|| panic!("missing items:\n{update}"));
        let thread_pos = update
            .find("self.as_mut().set_thread(")
            .unwrap_or_else(|| panic!("missing set_thread:\n{update}"));
        assert!(threads_pos < thread_pos, "{update}");
        assert!(items_pos < thread_pos, "{update}");
    }
}
