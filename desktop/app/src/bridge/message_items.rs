// SPDX-License-Identifier: GPL-3.0-or-later
//! `MessageItems`: the open conversation's messages as a Qt list model,
//! newest first (matching `messageList`'s `ListView.BottomToTop`), updated in
//! place so a new text inserts row 0 without rebuilding existing bubbles.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    pin::Pin,
    sync::{Mutex, OnceLock},
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_QString_QVariant, QHashPair_i32_QByteArray, QList, QModelIndex, QString,
    QStringList, QVariant,
};

use super::{Edit, diff};
use crate::messages::{AudioRow, MessageRow};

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
        #[qproperty(i32, count)]
        // Goes up whenever a row changes, moves or comes and goes, for
        // bindings that read order() or items().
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

        /// The row index of the message with `id` (newest first), or -1.
        #[qinvokable]
        #[cxx_name = "indexOfId"]
        fn index_of_id(self: &MessageItems, id: &QString) -> i32;
        /// The id of the message at `row` (newest first), or "" past the end.
        #[qinvokable]
        #[cxx_name = "idAt"]
        fn id_at(self: &MessageItems, row: i32) -> QString;
        /// Message IDs oldest first, matching selection and copy order.
        #[qinvokable]
        fn order(self: &MessageItems) -> QStringList;
        /// Non-empty bodies of `ids`, oldest first, joined by newlines.
        #[qinvokable]
        #[cxx_name = "textOf"]
        fn text_of(self: &MessageItems, ids: &QStringList) -> QString;
        /// Every message oldest first as a plain object with the keys the
        /// legacy JSON had (`id`, `body`, ...).
        #[qinvokable]
        fn items(self: &MessageItems) -> QList_QVariant;
    }

    impl cxx_qt::Threading for MessageItems {}
    impl cxx_qt::Initialize for MessageItems {}
}

/// One message as the model stores it, newest first. Strings are kept as
/// `QString`s, converted once and reused across updates while unchanged.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    id: String,
    id_q: QString,
    body_raw: String,
    body: QString,
    date: i64,
    outgoing: bool,
    status: QString,
    images_raw: Vec<String>,
    images: QString,
    audios_raw: Vec<AudioRow>,
    audios: QString,
    attachments: i32,
    sender: QString,
    code: QString,
    // The chronologically previous message (`rows[i + 1]` in newest-first
    // order), used for day and group sender separators.
    has_prev: bool,
    prev_date: i64,
    prev_sender: QString,
}

fn same_text(q: &QString, s: &str) -> bool {
    q.as_slice().iter().copied().eq(s.encode_utf16())
}

fn reuse(prev: Option<&QString>, s: &str) -> QString {
    match prev {
        Some(old) if same_text(old, s) => old.clone(),
        _ => QString::from(s),
    }
}

fn empty_array_json() -> QString {
    QString::from("[]")
}

fn images_json(images: &[String], prev: Option<&Row>) -> QString {
    if let Some(old) = prev
        && old.images_raw == images
    {
        return old.images.clone();
    }
    if images.is_empty() {
        empty_array_json()
    } else {
        QString::from(&serde_json::to_string(images).unwrap_or_else(|_| "[]".to_owned()))
    }
}

fn audios_json(audios: &[AudioRow], prev: Option<&Row>) -> QString {
    if let Some(old) = prev
        && old.audios_raw == audios
    {
        return old.audios.clone();
    }
    if audios.is_empty() {
        empty_array_json()
    } else {
        let value = serde_json::Value::Array(
            audios
                .iter()
                .map(|a| serde_json::json!({ "url": a.url, "mime": a.mime, "size": a.size }))
                .collect(),
        );
        QString::from(&value.to_string())
    }
}

fn rows_from(messages: &[MessageRow], old: &[Row]) -> Vec<Row> {
    let by_id: HashMap<&str, &Row> = old.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut out = Vec::with_capacity(messages.len());
    for (i, m) in messages.iter().enumerate() {
        let prev = by_id.get(m.id.as_str()).copied();
        let before = messages.get(i + 1);
        let sender_str = m.sender.as_deref().unwrap_or("");
        let code_str = m.code.as_deref().unwrap_or("");
        let prev_sender_str = before.and_then(|b| b.sender.as_deref()).unwrap_or("");
        out.push(Row {
            id: m.id.clone(),
            id_q: reuse(prev.map(|p| &p.id_q), &m.id),
            body_raw: m.body.clone(),
            body: reuse(prev.map(|p| &p.body), &m.body),
            date: m.date,
            outgoing: m.outgoing,
            status: reuse(prev.map(|p| &p.status), &m.status),
            images_raw: m.images.clone(),
            images: images_json(&m.images, prev),
            audios_raw: m.audios.clone(),
            audios: audios_json(&m.audios, prev),
            attachments: i32::try_from(m.attachments).unwrap_or(i32::MAX),
            sender: reuse(prev.map(|p| &p.sender), sender_str),
            code: reuse(prev.map(|p| &p.code), code_str),
            has_prev: before.is_some(),
            prev_date: before.map_or(0, |b| b.date),
            prev_sender: reuse(prev.map(|p| &p.prev_sender), prev_sender_str),
        });
    }
    out
}

#[derive(Default)]
pub struct MessageItemsRust {
    count: i32,
    revision: i32,
    rows: Vec<Row>,
}

static MESSAGE_ITEMS: OnceLock<Mutex<Option<CxxQtThread<qobject::MessageItems>>>> = OnceLock::new();

thread_local! {
    /// The live `MessageItems` singleton on the Qt thread that made it, from
    /// `initialize` until `drop`: [`apply_now`] updates it in place before
    /// `Messages.thread` changes, so `onThreadChanged` always finds the new
    /// conversation's messages already loaded.
    static LIVE: Cell<*mut qobject::MessageItems> = const { Cell::new(std::ptr::null_mut()) };
    static REFRESHING: Cell<bool> = const { Cell::new(false) };
}

/// Applies `messages` (newest first) to the live model immediately on the Qt
/// thread. Before QML makes the singleton there's nothing to update;
/// `initialize` loads the current list when it starts.
pub(super) fn apply_now(messages: &[MessageRow]) {
    let live = LIVE.with(Cell::get);
    if live.is_null() {
        return;
    }
    if REFRESHING.with(Cell::get) {
        if let Some(qt) =
            MESSAGE_ITEMS.get().and_then(|c| c.lock().unwrap_or_else(|e| e.into_inner()).clone())
        {
            let owned = messages.to_vec();
            let _ = qt.queue(move |object| object.apply_rows(&owned));
        }
        return;
    }
    let outer = REFRESHING.with(|r| r.replace(true));
    // SAFETY: LIVE is set only on the thread that made the object, while it
    // lives, and REFRESHING prevents re-entrant mutable access.
    unsafe { Pin::new_unchecked(&mut *live) }.apply_rows(messages);
    REFRESHING.with(|r| r.set(outer));
}

/// Model roles (Qt::UserRole + n). `messageId` is the JSON's `id`: QML can't
/// declare a property named `id`. `hasPrev`, `prevDate` and `prevSender` hold
/// the chronologically previous message's fields so `ListView.BottomToTop`
/// delegates render day and sender separators directly without a SyncModel.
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

fn role_value(row: &Row, role: &str) -> QVariant {
    match role {
        "messageId" => QVariant::from(&row.id_q),
        "body" => QVariant::from(&row.body),
        "date" => QVariant::from(&(row.date as f64)),
        "outgoing" => QVariant::from(&row.outgoing),
        "status" => QVariant::from(&row.status),
        "images" => QVariant::from(&row.images),
        "audios" => QVariant::from(&row.audios),
        "attachments" => QVariant::from(&row.attachments),
        "sender" => QVariant::from(&row.sender),
        "code" => QVariant::from(&row.code),
        "hasPrev" => QVariant::from(&row.has_prev),
        "prevDate" => QVariant::from(&(row.prev_date as f64)),
        "prevSender" => QVariant::from(&row.prev_sender),
        _ => QVariant::default(),
    }
}

/// Only the roles that differ between `old` and `new`, so a picture URL
/// arriving doesn't re-evaluate unrelated bindings on the bubble.
fn changed_roles(old: &Row, new: &Row) -> QList<i32> {
    let mut roles = QList::<i32>::default();
    let mut push = |name: &str| roles.append(role_id(name));
    if old.id_q != new.id_q {
        push("messageId");
    }
    if old.body != new.body {
        push("body");
    }
    if old.date != new.date {
        push("date");
    }
    if old.outgoing != new.outgoing {
        push("outgoing");
    }
    if old.status != new.status {
        push("status");
    }
    if old.images != new.images {
        push("images");
    }
    if old.audios != new.audios {
        push("audios");
    }
    if old.attachments != new.attachments {
        push("attachments");
    }
    if old.sender != new.sender {
        push("sender");
    }
    if old.code != new.code {
        push("code");
    }
    if old.has_prev != new.has_prev {
        push("hasPrev");
    }
    if old.prev_date != new.prev_date {
        push("prevDate");
    }
    if old.prev_sender != new.prev_sender {
        push("prevSender");
    }
    roles
}

fn items_of(rows: &[Row]) -> QList<QVariant> {
    let mut list = QList::<QVariant>::default();
    for row in rows.iter().rev() {
        let mut item = QHash::<QHashPair_QString_QVariant>::default();
        item.insert(QString::from("id"), QVariant::from(&row.id_q));
        item.insert(QString::from("body"), QVariant::from(&row.body));
        item.insert(QString::from("date"), QVariant::from(&(row.date as f64)));
        item.insert(QString::from("outgoing"), QVariant::from(&row.outgoing));
        item.insert(QString::from("status"), QVariant::from(&row.status));
        let images: QStringList = row.images_raw.iter().map(QString::from).collect();
        item.insert(QString::from("images"), QVariant::from(&images));
        let mut audios = QList::<QVariant>::default();
        for a in &row.audios_raw {
            let mut audio = QHash::<QHashPair_QString_QVariant>::default();
            audio.insert(QString::from("url"), QVariant::from(&QString::from(&a.url)));
            audio.insert(QString::from("mime"), QVariant::from(&QString::from(&a.mime)));
            audio.insert(QString::from("size"), QVariant::from(&QString::from(&a.size)));
            audios.append(QVariant::from(&audio));
        }
        item.insert(QString::from("audios"), QVariant::from(&audios));
        item.insert(QString::from("attachments"), QVariant::from(&row.attachments));
        item.insert(
            QString::from("sender"),
            if row.sender.is_empty() { QVariant::default() } else { QVariant::from(&row.sender) },
        );
        item.insert(
            QString::from("code"),
            if row.code.is_empty() { QVariant::default() } else { QVariant::from(&row.code) },
        );
        list.append(QVariant::from(&item));
    }
    list
}

fn text_of_ids(rows: &[Row], ids: &[String]) -> String {
    let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let mut parts = Vec::new();
    for row in rows.iter().rev() {
        if wanted.contains(row.id.as_str()) && !row.body_raw.is_empty() {
            parts.push(row.body_raw.as_str());
        }
    }
    parts.join("\n")
}

impl cxx_qt::Initialize for qobject::MessageItems {
    fn initialize(mut self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        *MESSAGE_ITEMS.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()) = Some(qt);
        // SAFETY: only the address is kept, for apply_now; the object isn't moved out of.
        let live: *mut qobject::MessageItems = unsafe { self.as_mut().get_unchecked_mut() };
        LIVE.with(|cell| cell.set(live));
        let initial = crate::messages::messages_list();
        self.apply_rows(&initial);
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

impl qobject::MessageItems {
    fn apply_rows(mut self: Pin<&mut Self>, messages: &[MessageRow]) {
        let new = rows_from(messages, &self.rows);
        let root = QModelIndex::default();
        let edits = diff(&self.rows, &new, |r| r.id.clone());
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
            self.set_revision(revision);
        }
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

    pub fn index_of_id(&self, id: &QString) -> i32 {
        let id = String::from(id);
        self.rows.iter().position(|r| r.id == id).map_or(-1, |i| i as i32)
    }

    pub fn id_at(&self, row: i32) -> QString {
        usize::try_from(row).ok().and_then(|i| self.rows.get(i)).map(|r| r.id_q.clone()).unwrap_or_default()
    }

    pub fn order(&self) -> QStringList {
        self.rows.iter().rev().map(|r| r.id_q.clone()).collect()
    }

    pub fn text_of(&self, ids: &QStringList) -> QString {
        let wanted: Vec<String> = ids.iter().map(String::from).collect();
        QString::from(&text_of_ids(&self.rows, &wanted))
    }

    pub fn items(&self) -> QList<QVariant> {
        items_of(&self.rows)
    }
}

#[cfg(test)]
pub(crate) struct BenchState {
    rows: Vec<Row>,
}

#[cfg(test)]
impl BenchState {
    pub(crate) fn new(messages: &[MessageRow]) -> Self {
        Self { rows: rows_from(messages, &[]) }
    }

    /// Runs `rows_from`, `diff` and `changed_roles` (without emitting Qt
    /// signals), returning `(edits, utf16_units_sent)`.
    pub(crate) fn apply(&mut self, messages: &[MessageRow]) -> (usize, usize) {
        let new = rows_from(messages, &self.rows);
        let edits = diff(&self.rows, &new, |r| r.id.clone());
        let mut units = 0usize;
        for edit in &edits {
            match *edit {
                Edit::Remove(r) => {
                    self.rows.remove(r);
                }
                Edit::Insert(r) => {
                    let row = new[r].clone();
                    units += row_utf16_units(&row);
                    self.rows.insert(r, row);
                }
                Edit::Change(r) => {
                    let roles = changed_roles(&self.rows[r], &new[r]);
                    for i in 0..roles.len() {
                        if let Some(id) = roles.get(i)
                            && let Some(name) = ROLES.get((*id - USER_ROLE) as usize)
                        {
                            units += role_utf16_units(&new[r], name);
                        }
                    }
                    self.rows[r] = new[r].clone();
                }
            }
        }
        (edits.len(), units)
    }
}

#[cfg(test)]
fn role_utf16_units(row: &Row, role: &str) -> usize {
    match role {
        "messageId" => row.id_q.len() as usize,
        "body" => row.body.len() as usize,
        "status" => row.status.len() as usize,
        "images" => row.images.len() as usize,
        "audios" => row.audios.len() as usize,
        "sender" => row.sender.len() as usize,
        "code" => row.code.len() as usize,
        "prevSender" => row.prev_sender.len() as usize,
        _ => 4,
    }
}

#[cfg(test)]
fn row_utf16_units(row: &Row) -> usize {
    ROLES.iter().map(|role| role_utf16_units(row, role)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::bench::Lcg;

    fn msg(id: &str, body: &str, date: i64, outgoing: bool) -> MessageRow {
        MessageRow {
            id: id.into(),
            body: body.into(),
            date,
            outgoing,
            status: String::new(),
            images: Vec::new(),
            audios: Vec::new(),
            attachments: 0,
            sender: None,
            code: None,
        }
    }

    fn old_json_item(m: &MessageRow) -> serde_json::Value {
        serde_json::json!({
            "id": m.id,
            "body": m.body,
            "date": m.date,
            "outgoing": m.outgoing,
            "status": m.status,
            "images": m.images,
            "audios": m.audios.iter().map(|a| serde_json::json!({
                "url": a.url,
                "mime": a.mime,
                "size": a.size,
            })).collect::<Vec<_>>(),
            "attachments": m.attachments,
            "sender": m.sender,
            "code": m.code,
        })
    }

    fn row_as_old_json(row: &Row) -> serde_json::Value {
        let text = |role: &str| String::from(&role_value(row, role).value_or_default::<QString>());
        let sender = text("sender");
        let code = text("code");
        serde_json::json!({
            "id": text("messageId"),
            "body": text("body"),
            "date": role_value(row, "date").value_or_default::<f64>() as i64,
            "outgoing": role_value(row, "outgoing").value_or_default::<bool>(),
            "status": text("status"),
            "images": serde_json::from_str::<serde_json::Value>(&text("images")).unwrap(),
            "audios": serde_json::from_str::<serde_json::Value>(&text("audios")).unwrap(),
            "attachments": role_value(row, "attachments").value_or_default::<i32>(),
            "sender": if sender.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(sender) },
            "code": if code.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(code) },
        })
    }

    fn apply(old: &[Row], new: &[Row]) -> (Vec<Row>, Vec<Edit>) {
        let mut rows = old.to_vec();
        let edits = diff(old, new, |r| r.id.clone());
        for edit in &edits {
            match *edit {
                Edit::Remove(r) => {
                    rows.remove(r);
                }
                Edit::Insert(r) => rows.insert(r, new[r].clone()),
                Edit::Change(r) => rows[r] = new[r].clone(),
            }
        }
        (rows, edits)
    }

    #[test]
    fn roles_match_legacy_json_including_attachments_and_codes() {
        let mut m = msg("m1", "Your code is 123456", 1_765_000_000_000, false);
        m.status = "delivered".into();
        m.images = vec!["file:///tmp/a.jpg".into(), "file:///tmp/b.png".into()];
        m.audios = vec![AudioRow {
            url: "file:///tmp/voice.ogg".into(),
            mime: "audio/ogg".into(),
            size: "12 KB".into(),
        }];
        m.attachments = 1;
        m.sender = Some("Alice".into());
        m.code = Some("123456".into());

        let rows = rows_from(&[m.clone()], &[]);
        assert_eq!(row_as_old_json(&rows[0]), old_json_item(&m));
        assert!(!rows[0].has_prev);
        assert_eq!(rows[0].prev_date, 0);
        assert_eq!(String::from(&rows[0].prev_sender), "");
    }

    #[test]
    fn new_message_at_top_is_one_insert_and_older_load_updates_only_the_boundary() {
        let initial = vec![msg("m2", "second", 2000, false), msg("m1", "first", 1000, true)];
        let rows = rows_from(&initial, &[]);

        // New text arrives at index 0: one insert, existing bubbles untouched.
        let mut with_new = initial.clone();
        with_new.insert(0, msg("m3", "third", 3000, false));
        let new_rows = rows_from(&with_new, &rows);
        let (rows, edits) = apply(&rows, &new_rows);
        assert_eq!(edits, [Edit::Insert(0)]);
        assert!(rows[0].has_prev);
        assert_eq!(rows[0].prev_date, 2000);

        // Older message loads at the bottom: m1 gains hasPrev, nothing else changes.
        let mut with_older = with_new;
        let mut m0 = msg("m0", "zero", 500, false);
        m0.sender = Some("Bob".into());
        with_older.push(m0);
        let older_rows = rows_from(&with_older, &rows);
        let (rows, edits) = apply(&rows, &older_rows);
        assert_eq!(edits, [Edit::Change(2), Edit::Insert(3)]);
        let changed = changed_roles(&new_rows[2], &rows[2]);
        assert_eq!(changed.len(), 3);
        assert!(changed.contains(&role_id("hasPrev")));
        assert!(changed.contains(&role_id("prevDate")));
        assert!(changed.contains(&role_id("prevSender")));
        assert_eq!(String::from(&rows[2].prev_sender), "Bob");
    }

    #[test]
    fn text_of_returns_matching_non_empty_bodies_oldest_first() {
        let rows = rows_from(
            &[msg("m3", "newest", 3000, false), msg("m2", "", 2000, false), msg("m1", "oldest", 1000, true)],
            &[],
        );
        assert_eq!(text_of_ids(&rows, &["m3".into(), "m2".into(), "m1".into()]), "oldest\nnewest");
        assert_eq!(text_of_ids(&rows, &["m2".into()]), "");
    }

    #[test]
    fn random_message_tapes_match_old_json_without_resets() {
        for seed in 0..100u64 {
            let mut rng = Lcg(seed);
            // Stored newest first, as the model holds them.
            let mut messages: Vec<MessageRow> = (0..15)
                .rev()
                .map(|i| msg(&format!("m{i}"), &format!("body {i}"), i * 100, i % 2 == 0))
                .collect();
            let mut rows: Vec<Row> = Vec::new();
            let mut next_id = 15i64;
            for step in 0..60 {
                match rng.below(5) {
                    0 => {
                        let id = next_id;
                        next_id += 1;
                        messages.insert(0, msg(&format!("m{id}"), &format!("new {step}"), id * 100, false));
                    }
                    1 if !messages.is_empty() => {
                        let at = rng.below(messages.len());
                        messages.remove(at);
                    }
                    2 if !messages.is_empty() => {
                        let at = rng.below(messages.len());
                        messages[at].body = format!("edited {step}");
                    }
                    3 if !messages.is_empty() => {
                        let at = rng.below(messages.len());
                        messages[at].images.push(format!("file:///tmp/img{step}.jpg"));
                    }
                    4 => {
                        let oldest = messages.last().map_or(0, |m| m.date);
                        messages.push(msg(&format!("old{step}"), "older", oldest - 100, true));
                    }
                    _ => {}
                }
                let old_json: Vec<_> = messages.iter().rev().map(old_json_item).collect();
                let new = rows_from(&messages, &rows);
                let (applied, edits) = apply(&rows, &new);
                assert_eq!(applied, new, "seed {seed} step {step}");
                assert!(edits.len() <= rows.len() + new.len(), "seed {seed} step {step}");
                // Model is newest first; legacy JSON was oldest first.
                let model_json: Vec<_> = applied.iter().rev().map(row_as_old_json).collect();
                assert_eq!(model_json, old_json, "seed {seed} step {step}");
                // Verify prev metadata matches oldest-first neighbor.
                for (i, r) in applied.iter().enumerate() {
                    let before = messages.get(i + 1);
                    assert_eq!(r.has_prev, before.is_some());
                    assert_eq!(r.prev_date, before.map_or(0, |b| b.date));
                    assert_eq!(
                        String::from(&r.prev_sender),
                        before.and_then(|b| b.sender.as_deref()).unwrap_or("")
                    );
                }
                rows = applied;
            }
        }
    }
}
