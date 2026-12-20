// SPDX-License-Identifier: GPL-3.0-or-later
//! `MessageList`: the open conversation's messages as a Qt list model, newest
//! first (matching `ListView.BottomToTop`), updated in place so a new text
//! inserts one row and skips scanning OTP codes or serializing attachments
//! on unchanged messages.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QStringList, QVariant,
};

use super::{diff, Edit};
use crate::messages::{self, AudioItem, MessageItem};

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
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, count)]
        // Goes up only when message IDs or their order change, so in-place
        // status/picture edits don't rebuild messageOrder or prune selection.
        #[qproperty(i32, order_revision, cxx_name = "orderRevision")]
        type MessageList = super::MessageListRust;
    }

    // Inherited from QAbstractListModel.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(self: Pin<&mut MessageList>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut MessageList>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(self: Pin<&mut MessageList>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut MessageList>);
        #[inherit]
        fn index(self: &MessageList, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut MessageList>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &MessageList, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &MessageList) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &MessageList, parent: &QModelIndex) -> i32;

        /// The row index of the message with `id`, or -1.
        #[qinvokable]
        #[cxx_name = "indexOfId"]
        fn index_of_id(self: &MessageList, id: &QString) -> i32;
        /// Message IDs in reading order (oldest first). Read it with
        /// `orderRevision` in the binding.
        #[qinvokable]
        fn order(self: &MessageList) -> QStringList;
        /// Non-empty bodies of the messages in `ids`, oldest first, joined by `\n`.
        #[qinvokable]
        #[cxx_name = "textOf"]
        fn text_of(self: &MessageList, ids: &QStringList) -> QString;
    }

    impl cxx_qt::Threading for MessageList {}
    impl cxx_qt::Initialize for MessageList {}
}

/// One message as the model shows it. Strings and derived OTP codes are kept
/// on the row so unchanged messages reuse their `QString`s without scanning
/// or serializing again.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    id: String,
    body: QString,
    date: i64,
    outgoing: bool,
    status: QString,
    images: Vec<String>,
    images_json: QString,
    audios: Vec<AudioItem>,
    audios_json: QString,
    attachments: usize,
    sender: QString,
    code: QString,
    has_prev: bool,
    prev_date: i64,
    prev_sender: QString,
}

impl Row {
    fn new(
        item: &MessageItem,
        prev: Option<&Row>,
        has_prev: bool,
        prev_date: i64,
        prev_sender: QString,
        empty_list: &QString,
    ) -> Self {
        let reuse = |old: Option<&QString>, s: &str| match old {
            Some(q) if same_text(q, s) => q.clone(),
            _ => QString::from(s),
        };
        let body_same = prev.is_some_and(|p| same_text(&p.body, &item.body));
        let body = if body_same {
            prev.map(|p| p.body.clone()).unwrap_or_default()
        } else {
            QString::from(&item.body)
        };
        let code = if item.outgoing {
            QString::default()
        } else if body_same && prev.is_some_and(|p| !p.outgoing) {
            prev.map(|p| p.code.clone()).unwrap_or_default()
        } else {
            messages::one_time_code(&item.body).map(|c| QString::from(&c)).unwrap_or_default()
        };
        let images_json = match prev {
            Some(p) if p.images == item.images => p.images_json.clone(),
            _ if item.images.is_empty() => empty_list.clone(),
            _ => QString::from(&serde_json::to_string(&item.images).unwrap_or_else(|_| "[]".into())),
        };
        let audios_json = match prev {
            Some(p) if p.audios == item.audios => p.audios_json.clone(),
            _ if item.audios.is_empty() => empty_list.clone(),
            _ => QString::from(&messages::audio_items_value(&item.audios).to_string()),
        };
        let sender_str = item.sender.as_deref().unwrap_or_default();
        Self {
            id: item.id.clone(),
            body,
            date: item.date,
            outgoing: item.outgoing,
            status: reuse(prev.map(|p| &p.status), &item.status),
            images: item.images.clone(),
            images_json,
            audios: item.audios.clone(),
            audios_json,
            attachments: item.attachments,
            sender: reuse(prev.map(|p| &p.sender), sender_str),
            code,
            has_prev,
            prev_date,
            prev_sender,
        }
    }
}

/// Whether `q` holds `s`, compared without converting either.
fn same_text(q: &QString, s: &str) -> bool {
    q.as_slice().iter().copied().eq(s.encode_utf16())
}

/// Builds model rows newest-first from `items` (oldest-first), computing each
/// row's preceding message metadata for day and sender separators in one pass.
fn rows_from(items: &[MessageItem], old: &[Row]) -> Vec<Row> {
    let by_id: HashMap<&str, &Row> = old.iter().map(|r| (r.id.as_str(), r)).collect();
    let empty_list = QString::from("[]");
    let mut rows = Vec::with_capacity(items.len());
    let mut prev_meta: Option<(i64, QString)> = None;
    for item in items {
        let prev = by_id.get(item.id.as_str()).copied();
        let (has_prev, prev_date, prev_sender) = match prev_meta {
            Some((date, sender)) => (true, date, sender),
            None => (false, 0, QString::default()),
        };
        let row = Row::new(item, prev, has_prev, prev_date, prev_sender, &empty_list);
        prev_meta = Some((row.date, row.sender.clone()));
        rows.push(row);
    }
    rows.reverse();
    rows
}

fn count_i32(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

fn order_ids(rows: &[Row]) -> QStringList {
    rows.iter().rev().map(|r| QString::from(&r.id)).collect()
}

fn join_bodies(rows: &[Row], wanted: &HashSet<String>) -> QString {
    let parts: Vec<String> = rows
        .iter()
        .rev()
        .filter(|r| wanted.contains(&r.id) && !r.body.is_empty())
        .map(|r| String::from(&r.body))
        .collect();
    QString::from(&parts.join("\n"))
}

#[derive(Default)]
pub struct MessageListRust {
    count: i32,
    order_revision: i32,
    rows: Vec<Row>,
    /// The last typed input applied, so texts in other conversations return immediately.
    source: Vec<MessageItem>,
}

/// The MessageList handle while QML has it.
static MESSAGE_LIST: OnceLock<Mutex<Option<CxxQtThread<qobject::MessageList>>>> = OnceLock::new();
/// A queued refresh is already pending and will see later changes.
static SCHEDULED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The MessageList QML made, on the Qt thread that made it, from its
    /// initialize until its drop: [`apply_now`] updates it in place.
    static LIVE: Cell<*mut qobject::MessageList> = const { Cell::new(std::ptr::null_mut()) };
    /// True while MessageList is applying an update on this thread.
    static REFRESHING: Cell<bool> = const { Cell::new(false) };
}

fn refresh() {
    let Some(qt) = MESSAGE_LIST.get().and_then(|cell| cell.lock().unwrap_or_else(|e| e.into_inner()).clone())
    else {
        return;
    };
    if SCHEDULED.swap(true, Ordering::AcqRel) {
        return;
    }
    let queued = qt.queue(|object| {
        // Cleared first so a change during the refresh queues another.
        SCHEDULED.store(false, Ordering::Release);
        object.apply(messages::message_items());
    });
    if queued.is_err() {
        SCHEDULED.store(false, Ordering::Release);
    }
}

/// Updates `MessageList` immediately from `Messages::update_view()` on the Qt
/// thread, before `Messages.thread` changes, so `onThreadChanged` always finds
/// the new conversation's messages already loaded.
pub(super) fn apply_now(items: Vec<MessageItem>) {
    let live = LIVE.with(Cell::get);
    if live.is_null() || REFRESHING.with(Cell::get) {
        refresh();
        return;
    }
    // SAFETY: LIVE is set only on the Qt thread that made the object, while
    // the object lives. REFRESHING guards against re-entrant mutable access.
    unsafe { Pin::new_unchecked(&mut *live) }.apply(items);
}

impl Drop for MessageListRust {
    fn drop(&mut self) {
        if let Some(cell) = MESSAGE_LIST.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        let _ = LIVE.try_with(|cell| cell.set(std::ptr::null_mut()));
    }
}

/// Model roles (Qt::UserRole + n). `messageId` is the JSON's `id`: QML can't
/// declare a property named `id`. `images` and `audios` are per-row JSON
/// arrays (usually `"[]"`) so list models and test stubs match cleanly.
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
        "messageId" => QVariant::from(&QString::from(&row.id)),
        "body" => QVariant::from(&row.body),
        "date" => QVariant::from(&(row.date as f64)),
        "outgoing" => QVariant::from(&row.outgoing),
        "status" => QVariant::from(&row.status),
        "images" => QVariant::from(&row.images_json),
        "audios" => QVariant::from(&row.audios_json),
        "attachments" => QVariant::from(&count_i32(row.attachments)),
        "sender" => QVariant::from(&row.sender),
        "code" => QVariant::from(&row.code),
        "hasPrev" => QVariant::from(&row.has_prev),
        "prevDate" => QVariant::from(&(row.prev_date as f64)),
        "prevSender" => QVariant::from(&row.prev_sender),
        _ => QVariant::default(),
    }
}

/// Only the roles that differ, so a picture arriving doesn't rerun text,
/// sender or separator bindings.
fn changed_roles(old: &Row, new: &Row) -> QList<i32> {
    let mut roles = QList::<i32>::default();
    for (differs, name) in [
        (old.id != new.id, "messageId"),
        (old.body != new.body, "body"),
        (old.date != new.date, "date"),
        (old.outgoing != new.outgoing, "outgoing"),
        (old.status != new.status, "status"),
        (old.images != new.images || old.images_json != new.images_json, "images"),
        (old.audios != new.audios || old.audios_json != new.audios_json, "audios"),
        (old.attachments != new.attachments, "attachments"),
        (old.sender != new.sender, "sender"),
        (old.code != new.code, "code"),
        (old.has_prev != new.has_prev, "hasPrev"),
        (old.prev_date != new.prev_date, "prevDate"),
        (old.prev_sender != new.prev_sender, "prevSender"),
    ] {
        if differs {
            roles.append(role_id(name));
        }
    }
    roles
}

impl cxx_qt::Initialize for qobject::MessageList {
    fn initialize(mut self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        *MESSAGE_LIST.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()) = Some(qt);
        // SAFETY: only the address is kept, for apply_now; the object isn't moved out of.
        let live: *mut qobject::MessageList = unsafe { self.as_mut().get_unchecked_mut() };
        LIVE.with(|cell| cell.set(live));
        // QML makes the model as MessagesPage opens: its first frame shows the open conversation.
        self.as_mut().apply(messages::message_items());
    }
}

impl qobject::MessageList {
    fn apply(mut self: Pin<&mut Self>, items: Vec<MessageItem>) {
        if self.source == items {
            return;
        }
        let outer = REFRESHING.with(|r| r.replace(true));
        let new = rows_from(&items, &self.rows);
        let root = QModelIndex::default();
        let edits = diff(&self.rows, &new, |r| r.id.clone());
        let order_changed = edits.iter().any(|e| matches!(e, Edit::Insert(_) | Edit::Remove(_)));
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
        self.as_mut().rust_mut().source = items;
        let count = self.rows.len() as i32;
        self.as_mut().set_count(count);
        if order_changed {
            let order_revision = self.order_revision().wrapping_add(1).max(0);
            self.as_mut().set_order_revision(order_revision);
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

    pub fn index_of_id(&self, id: &QString) -> i32 {
        self.rows.iter().position(|r| same_text(id, &r.id)).map_or(-1, |i| i as i32)
    }

    pub fn order(&self) -> QStringList {
        order_ids(&self.rows)
    }

    pub fn text_of(&self, ids: &QStringList) -> QString {
        let wanted: HashSet<String> = QList::<QString>::from(ids).iter().map(String::from).collect();
        join_bodies(&self.rows, &wanted)
    }
}

/// Benchmark harness for `messages_update_cost`, mirroring `apply` without Qt signals.
#[cfg(test)]
pub(crate) struct BenchMessages {
    rows: Vec<Row>,
    source: Vec<MessageItem>,
}

#[cfg(test)]
impl BenchMessages {
    pub(crate) fn new(items: Vec<MessageItem>) -> Self {
        let rows = rows_from(&items, &[]);
        Self { rows, source: items }
    }

    pub(crate) fn update(&mut self, items: Vec<MessageItem>) -> (usize, usize) {
        if self.source == items {
            return (0, 0);
        }
        let new = rows_from(&items, &self.rows);
        let edits = diff(&self.rows, &new, |r| r.id.clone());
        let mut units = 0usize;
        for edit in &edits {
            match *edit {
                Edit::Remove(r) => {
                    self.rows.remove(r);
                }
                Edit::Insert(r) => {
                    units += row_units(&new[r]);
                    self.rows.insert(r, new[r].clone());
                }
                Edit::Change(r) => {
                    let roles = changed_roles(&self.rows[r], &new[r]);
                    for &role in roles.iter() {
                        units += role_units(&new[r], role);
                    }
                    self.rows[r] = new[r].clone();
                }
            }
        }
        self.source = items;
        (units, edits.len())
    }
}

#[cfg(test)]
fn row_units(row: &Row) -> usize {
    row.id.encode_utf16().count()
        + row.body.len() as usize
        + row.status.len() as usize
        + row.images_json.len() as usize
        + row.audios_json.len() as usize
        + row.sender.len() as usize
        + row.code.len() as usize
        + row.prev_sender.len() as usize
        + 12
}

#[cfg(test)]
fn role_units(row: &Row, id: i32) -> usize {
    match ROLES.get((id - USER_ROLE) as usize).copied() {
        Some("messageId") => row.id.encode_utf16().count(),
        Some("body") => row.body.len() as usize,
        Some("date") | Some("prevDate") => 4,
        Some("status") => row.status.len() as usize,
        Some("images") => row.images_json.len() as usize,
        Some("audios") => row.audios_json.len() as usize,
        Some("sender") => row.sender.len() as usize,
        Some("code") => row.code.len() as usize,
        Some("prevSender") => row.prev_sender.len() as usize,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::pins::{bridge_members, fn_body, owned, sorted, sources};

    fn msg(id: &str, body: &str, date: i64, outgoing: bool) -> MessageItem {
        MessageItem {
            id: id.into(),
            body: body.into(),
            date,
            outgoing,
            status: String::new(),
            images: Vec::new(),
            audios: Vec::new(),
            attachments: 0,
            sender: None,
        }
    }

    /// The JSON shape QML previously built in `MessagesPage.messageRows`
    /// (oldest-first `message_item_json` reversed with `hasPrev`, `prevDate`,
    /// `prevSender`), normalizing `null` sender/code to `""` and nested lists
    /// to their JSON strings.
    fn old_rows_json(items: &[MessageItem]) -> serde_json::Value {
        let mut out = Vec::with_capacity(items.len());
        for i in (0..items.len()).rev() {
            let mut value = messages::message_item_json(&items[i]);
            let obj = value.as_object_mut().unwrap();
            if obj["sender"].is_null() {
                obj.insert("sender".into(), serde_json::Value::from(""));
            }
            if obj["code"].is_null() {
                obj.insert("code".into(), serde_json::Value::from(""));
            }
            let images = serde_json::to_string(&obj["images"]).unwrap();
            let audios = serde_json::to_string(&obj["audios"]).unwrap();
            obj.insert("images".into(), serde_json::Value::from(images));
            obj.insert("audios".into(), serde_json::Value::from(audios));
            let before = (i > 0).then(|| &items[i - 1]);
            obj.insert("hasPrev".into(), serde_json::Value::from(before.is_some()));
            obj.insert("prevDate".into(), serde_json::Value::from(before.map_or(0, |b| b.date)));
            obj.insert(
                "prevSender".into(),
                serde_json::Value::from(before.and_then(|b| b.sender.as_deref()).unwrap_or("")),
            );
            out.push(value);
        }
        serde_json::Value::Array(out)
    }

    fn row_json(row: &Row) -> serde_json::Value {
        let mut object = serde_json::Map::new();
        for &role in ROLES {
            let key = if role == "messageId" { "id" } else { role };
            let value = role_value(row, role);
            let json = match value.type_name() {
                "QString" => serde_json::Value::from(String::from(&value.value_or_default::<QString>())),
                "bool" => serde_json::Value::from(value.value_or_default::<bool>()),
                "int" => serde_json::Value::from(value.value_or_default::<i32>()),
                "double" => serde_json::Value::from(value.value_or_default::<f64>() as i64),
                other => panic!("{role}: a QVariant of {other}"),
            };
            object.insert(key.to_owned(), json);
        }
        serde_json::Value::Object(object)
    }

    fn apply_rows(old: &[Row], new: &[Row]) -> (Vec<Row>, Vec<Edit>) {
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
    fn message_list_starts_with_the_messages() {
        let body = fn_body(
            &sources(&["src/bridge/message_list.rs"]),
            "impl cxx_qt::Initialize for qobject::MessageList",
            "initialize",
        );
        assert!(body.contains("self.as_mut().apply(messages::message_items());"), "{body}");
    }

    #[test]
    fn message_list_updates_before_thread_changes() {
        let body = fn_body(&sources(&["src/bridge/messages.rs"]), "impl qobject::Messages", "update_view");
        let apply =
            body.find("super::message_list::apply_now(").unwrap_or_else(|| panic!("not applied:\n{body}"));
        let thread = body.find("set_thread(").unwrap();
        assert!(apply < thread, "{body}");
    }

    // W2-BRIDGE-PIN: what MessagesPage reads on MessageList (its roles are
    // pinned with the other list models' in bridge/app.rs).
    #[test]
    fn message_list_keeps_every_property_and_invokable_qml_reads() {
        let members = bridge_members(&sources(&["src/bridge/message_list.rs"]));
        assert_eq!(sorted(members.properties), sorted(owned(&["count: i32", "orderRevision: i32"])));
        for needed in
            ["indexOfId(&QString) -> i32", "order() -> QStringList", "textOf(&QStringList) -> QString"]
        {
            assert!(
                members.invokables.contains(&needed.to_owned()),
                "{needed} missing: {:?}",
                members.invokables
            );
        }
    }

    #[test]
    fn rows_match_the_messages_json_qml_parsed() {
        let mut first = msg("m1", "243928 is your OTP", 1000, false);
        first.sender = Some("Alice".into());
        let mut second = msg("m2", "ünïcødé ✓ \"quoted\"\n", 2000, true);
        second.status = "failed".into();
        second.images = vec!["file:///cache/a.jpg".into(), String::new()];
        second.audios = vec![AudioItem {
            url: "file:///cache/v.ogg".into(),
            mime: "audio/ogg".into(),
            size: "12 KB".into(),
        }];
        second.attachments = 2;
        let items = [first, second];
        let rows = rows_from(&items, &[]);
        let actual = serde_json::Value::Array(rows.iter().map(row_json).collect());
        assert_eq!(actual, old_rows_json(&items));
    }

    #[test]
    fn new_message_and_older_page_leave_existing_rows_unchanged() {
        let base: Vec<MessageItem> = (10..20).map(|i| msg(&format!("m{i}"), "hi", i * 1000, false)).collect();
        let rows = rows_from(&base, &[]);

        // New text arriving: one insert at index 0, nothing else touched.
        let mut with_new = base.clone();
        with_new.push(msg("m20", "latest", 20_000, true));
        let (rows, edits) = apply_rows(&rows, &rows_from(&with_new, &rows));
        assert_eq!(edits, [Edit::Insert(0)]);

        // Older messages loaded above: appended at the end, plus one Change on the previously oldest row.
        let mut with_older: Vec<MessageItem> =
            (5..10).map(|i| msg(&format!("m{i}"), "older", i * 1000, false)).collect();
        with_older.extend(with_new.clone());
        let (rows, edits) = apply_rows(&rows, &rows_from(&with_older, &rows));
        let changes: Vec<Edit> = edits.iter().copied().filter(|e| matches!(e, Edit::Change(_))).collect();
        assert_eq!(changes, [Edit::Change(10)]);
        assert!(edits.iter().filter(|e| matches!(e, Edit::Insert(_))).count() == 5);
        assert!(edits.iter().all(|e| !matches!(e, Edit::Remove(_))));

        // A picture arriving changes only the `images` role of that row.
        let mut with_pic = with_older;
        let last = with_pic.len() - 1;
        with_pic[last].images.push("file:///cache/pic.jpg".into());
        let new = rows_from(&with_pic, &rows);
        let roles = changed_roles(&rows[0], &new[0]);
        let names: Vec<&str> = roles.iter().map(|&id| ROLES[(id - USER_ROLE) as usize]).collect();
        assert_eq!(names, ["images"]);
    }

    // Differential test: random event tapes (new texts, older pages, status
    // updates, pictures/audios arriving, deletes, edits, conversation switches)
    // land the model rows exactly on the old reversed JSON with prev metadata,
    // never by a reset.
    #[test]
    fn random_message_tapes_land_on_the_new_rows() {
        use crate::bridge::bench::Lcg;
        for seed in 0..200u64 {
            let mut rng = Lcg(seed);
            let mut items: Vec<MessageItem> = Vec::new();
            let mut rows: Vec<Row> = Vec::new();
            let mut next_id = 100usize;
            let mut oldest_id = 100usize;
            for step in 0..60i64 {
                match rng.below(8) {
                    0 | 1 => {
                        next_id += 1;
                        let mut m = msg(
                            &format!("m{next_id}"),
                            if rng.below(4) == 0 { "482910 is your OTP" } else { "hello" },
                            10_000 + step * 1000,
                            rng.below(2) == 0,
                        );
                        if !m.outgoing && rng.below(2) == 0 {
                            m.sender = Some("Alice".into());
                        }
                        items.push(m);
                    }
                    2 if oldest_id > 0 => {
                        oldest_id -= 1;
                        let mut m = msg(&format!("m{oldest_id}"), "old", oldest_id as i64 * 10, false);
                        m.sender = Some("Bob".into());
                        items.insert(0, m);
                    }
                    3 if !items.is_empty() => {
                        items.remove(rng.below(items.len()));
                    }
                    4 if !items.is_empty() => {
                        let at = rng.below(items.len());
                        items[at].status = match rng.below(3) {
                            0 => "pending".into(),
                            1 => "sent".into(),
                            _ => "failed".into(),
                        };
                    }
                    5 if !items.is_empty() => {
                        let at = rng.below(items.len());
                        items[at].images.push(format!("file:///cache/{step}.jpg"));
                    }
                    6 if !items.is_empty() => {
                        let at = rng.below(items.len());
                        items[at].audios.push(AudioItem {
                            url: format!("file:///cache/{step}.ogg"),
                            mime: "audio/ogg".into(),
                            size: "10 KB".into(),
                        });
                    }
                    7 => {
                        items.clear();
                        oldest_id = next_id;
                    }
                    _ => {}
                }
                let expected = old_rows_json(&items);
                let new = rows_from(&items, &rows);
                let (applied, edits) = apply_rows(&rows, &new);
                assert_eq!(applied, new, "seed {seed} step {step}");
                assert!(edits.len() <= rows.len() + new.len(), "seed {seed} step {step}");
                let actual = serde_json::Value::Array(applied.iter().map(row_json).collect());
                assert_eq!(actual, expected, "seed {seed} step {step}");
                rows = applied;
            }
        }
    }

    #[test]
    fn order_and_text_of_follow_oldest_first_order() {
        let items =
            [msg("m1", "first", 100, false), msg("m2", "", 200, true), msg("m3", "third", 300, false)];
        let rows = rows_from(&items, &[]);
        let ids: Vec<String> = QList::<QString>::from(&order_ids(&rows)).iter().map(String::from).collect();
        assert_eq!(ids, ["m1", "m2", "m3"]);
        let wanted: HashSet<String> = ["m3", "m1", "m2"].into_iter().map(String::from).collect();
        assert_eq!(String::from(&join_bodies(&rows, &wanted)), "first\nthird");
    }
}
