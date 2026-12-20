// SPDX-License-Identifier: GPL-3.0-or-later
//! `MessageThreads`: a phone's active (non-archived) conversations as a Qt
//! list model, newest first, updated in place (insert, remove, change) so a
//! new text sends QML one row instead of rebuilding all conversations.

use std::{
    cell::Cell,
    collections::HashMap,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_QString_QVariant, QHashPair_i32_QByteArray, QList, QModelIndex, QString,
    QStringList, QVariant,
};

use super::{diff, Edit};
use crate::messages::{self, ThreadItem};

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
        // bindings that read through items() or threadById().
        #[qproperty(i32, revision)]
        // Goes up only when row IDs or their order change, so in-place
        // snippet/unread edits don't rebuild threadOrder.
        #[qproperty(i32, order_revision, cxx_name = "orderRevision")]
        // True when any active conversation has a fresh badge or is marked unread here.
        #[qproperty(bool, has_fresh_or_marked, cxx_name = "hasFreshOrMarked")]
        // True when any active conversation is still unread on the phone.
        #[qproperty(bool, has_phone_unread, cxx_name = "hasPhoneUnread")]
        type MessageThreads = super::MessageThreadsRust;
    }

    // Inherited from QAbstractListModel.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(
            self: Pin<&mut MessageThreads>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut MessageThreads>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(
            self: Pin<&mut MessageThreads>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut MessageThreads>);
        #[inherit]
        fn index(self: &MessageThreads, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut MessageThreads>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &MessageThreads, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &MessageThreads) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &MessageThreads, parent: &QModelIndex) -> i32;

        /// Every active conversation as a plain object with the keys the
        /// threads JSON had, for QML search filtering. Read it with
        /// `revision` in the binding so it's read again.
        #[qinvokable]
        fn items(self: &MessageThreads) -> QList_QVariant;
        /// One active conversation as a plain object with the keys the threads
        /// JSON had, or undefined if absent.
        #[qinvokable]
        #[cxx_name = "threadById"]
        fn thread_by_id(self: &MessageThreads, id: &QString) -> QVariant;
        /// Active conversation IDs in display order (newest first). Read it
        /// with `orderRevision` in the binding.
        #[qinvokable]
        fn ids(self: &MessageThreads) -> QStringList;
    }

    impl cxx_qt::Threading for MessageThreads {}
    impl cxx_qt::Initialize for MessageThreads {}
}

/// One conversation as the model shows it. Strings are kept as `QString`s so
/// unchanged ones are converted once and shared with QML from then on.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    id: String,
    title: QString,
    addresses: QString,
    snippet: QString,
    date: i64,
    unread: u32,
    fresh: u32,
    group: bool,
    photo: QString,
    is_chat: bool,
    app: QString,
    app_name: QString,
    app_icon: QString,
    can_reply: bool,
    last_sender: QString,
    active: bool,
    marked_unread: bool,
    archived: bool,
}

impl Row {
    fn new(item: &ThreadItem, prev: Option<&Row>) -> Self {
        let reuse = |old: Option<&QString>, s: &str| match old {
            Some(q) if same_text(q, s) => q.clone(),
            _ => QString::from(s),
        };
        Self {
            id: item.id.clone(),
            title: reuse(prev.map(|p| &p.title), &item.title),
            addresses: reuse(prev.map(|p| &p.addresses), &item.addresses),
            snippet: reuse(prev.map(|p| &p.snippet), &item.snippet),
            date: item.date,
            unread: item.unread,
            fresh: item.fresh,
            group: item.group,
            photo: reuse(prev.map(|p| &p.photo), &item.photo),
            is_chat: item.is_chat,
            app: reuse(prev.map(|p| &p.app), &item.app),
            app_name: reuse(prev.map(|p| &p.app_name), &item.app_name),
            app_icon: reuse(prev.map(|p| &p.app_icon), &item.app_icon),
            can_reply: item.can_reply,
            last_sender: reuse(prev.map(|p| &p.last_sender), &item.last_sender),
            active: item.active,
            marked_unread: item.marked_unread,
            archived: item.archived,
        }
    }
}

/// Whether `q` holds `s`, compared without converting either.
fn same_text(q: &QString, s: &str) -> bool {
    q.as_slice().iter().copied().eq(s.encode_utf16())
}

fn rows_from(items: &[ThreadItem], old: &[Row]) -> Vec<Row> {
    let by_id: HashMap<&str, &Row> = old.iter().map(|r| (r.id.as_str(), r)).collect();
    items
        .iter()
        .map(|item| {
            let prev = by_id.get(item.id.as_str()).copied();
            Row::new(item, prev)
        })
        .collect()
}

fn count_i32(n: u32) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

#[derive(Default)]
pub struct MessageThreadsRust {
    count: i32,
    revision: i32,
    order_revision: i32,
    has_fresh_or_marked: bool,
    has_phone_unread: bool,
    rows: Vec<Row>,
    /// The last typed input applied, so unchanged refreshes return immediately.
    source: Vec<ThreadItem>,
}

/// The MessageThreads handle while QML has it.
static MESSAGE_THREADS: OnceLock<Mutex<Option<CxxQtThread<qobject::MessageThreads>>>> = OnceLock::new();
/// A queued refresh is already pending and will see later changes.
static SCHEDULED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The MessageThreads QML made, on the Qt thread that made it, from its
    /// initialize until its drop: [`apply_now`] updates it in place.
    static LIVE: Cell<*mut qobject::MessageThreads> = const { Cell::new(std::ptr::null_mut()) };
    /// True while MessageThreads is applying an update on this thread.
    static REFRESHING: Cell<bool> = const { Cell::new(false) };
}

fn refresh() {
    let Some(qt) =
        MESSAGE_THREADS.get().and_then(|cell| cell.lock().unwrap_or_else(|e| e.into_inner()).clone())
    else {
        return;
    };
    if SCHEDULED.swap(true, Ordering::AcqRel) {
        return;
    }
    let queued = qt.queue(|object| {
        // Cleared first so a change during the refresh queues another.
        SCHEDULED.store(false, Ordering::Release);
        object.apply(messages::thread_items());
    });
    if queued.is_err() {
        SCHEDULED.store(false, Ordering::Release);
    }
}

/// Updates `MessageThreads` immediately from `Messages::update_view()` on the
/// Qt thread so `openThread` and `threadList` stay in sync with
/// `Messages.thread` without an extra queued event-loop turn.
pub(super) fn apply_now(items: Vec<ThreadItem>) {
    let live = LIVE.with(Cell::get);
    if live.is_null() || REFRESHING.with(Cell::get) {
        refresh();
        return;
    }
    // SAFETY: LIVE is set only on the Qt thread that made the object, while
    // the object lives. REFRESHING guards against re-entrant mutable access.
    unsafe { Pin::new_unchecked(&mut *live) }.apply(items);
}

impl Drop for MessageThreadsRust {
    fn drop(&mut self) {
        if let Some(cell) = MESSAGE_THREADS.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        let _ = LIVE.try_with(|cell| cell.set(std::ptr::null_mut()));
    }
}

/// Model roles (Qt::UserRole + n). `threadId` is the JSON's `id`: QML can't
/// declare a property named `id`.
const ROLES: &[&str] = &[
    "threadId",
    "title",
    "addresses",
    "snippet",
    "date",
    "unread",
    "fresh",
    "group",
    "photo",
    "isChat",
    "app",
    "appName",
    "appIcon",
    "canReply",
    "lastSender",
    "active",
    "markedUnread",
    "archived",
];
const USER_ROLE: i32 = 0x0100;

/// The keys `items()` and `threadById()` give each conversation, in role order.
const ITEM_KEYS: &[&str] = &[
    "id",
    "title",
    "addresses",
    "snippet",
    "date",
    "unread",
    "fresh",
    "group",
    "photo",
    "isChat",
    "app",
    "appName",
    "appIcon",
    "canReply",
    "lastSender",
    "active",
    "markedUnread",
    "archived",
];

fn role_id(name: &str) -> i32 {
    ROLES.iter().position(|r| *r == name).map_or(USER_ROLE, |i| USER_ROLE + i as i32)
}

fn role_value(row: &Row, role: &str) -> QVariant {
    match role {
        "threadId" => QVariant::from(&QString::from(&row.id)),
        "title" => QVariant::from(&row.title),
        "addresses" => QVariant::from(&row.addresses),
        "snippet" => QVariant::from(&row.snippet),
        "date" => QVariant::from(&(row.date as f64)),
        "unread" => QVariant::from(&count_i32(row.unread)),
        "fresh" => QVariant::from(&count_i32(row.fresh)),
        "group" => QVariant::from(&row.group),
        "photo" => QVariant::from(&row.photo),
        "isChat" => QVariant::from(&row.is_chat),
        "app" => QVariant::from(&row.app),
        "appName" => QVariant::from(&row.app_name),
        "appIcon" => QVariant::from(&row.app_icon),
        "canReply" => QVariant::from(&row.can_reply),
        "lastSender" => QVariant::from(&row.last_sender),
        "active" => QVariant::from(&row.active),
        "markedUnread" => QVariant::from(&row.marked_unread),
        "archived" => QVariant::from(&row.archived),
        _ => QVariant::default(),
    }
}

/// Only the roles that differ, so an unread or snippet update doesn't rerun
/// photo, app-icon or title bindings.
fn changed_roles(old: &Row, new: &Row) -> QList<i32> {
    let mut roles = QList::<i32>::default();
    for (differs, name) in [
        (old.id != new.id, "threadId"),
        (old.title != new.title, "title"),
        (old.addresses != new.addresses, "addresses"),
        (old.snippet != new.snippet, "snippet"),
        (old.date != new.date, "date"),
        (old.unread != new.unread, "unread"),
        (old.fresh != new.fresh, "fresh"),
        (old.group != new.group, "group"),
        (old.photo != new.photo, "photo"),
        (old.is_chat != new.is_chat, "isChat"),
        (old.app != new.app, "app"),
        (old.app_name != new.app_name, "appName"),
        (old.app_icon != new.app_icon, "appIcon"),
        (old.can_reply != new.can_reply, "canReply"),
        (old.last_sender != new.last_sender, "lastSender"),
        (old.active != new.active, "active"),
        (old.marked_unread != new.marked_unread, "markedUnread"),
        (old.archived != new.archived, "archived"),
    ] {
        if differs {
            roles.append(role_id(name));
        }
    }
    roles
}

fn item_value(row: &Row) -> QVariant {
    let mut item = QHash::<QHashPair_QString_QVariant>::default();
    for (key, role) in ITEM_KEYS.iter().zip(ROLES) {
        item.insert(QString::from(*key), role_value(row, role));
    }
    QVariant::from(&item)
}

fn items_of(rows: &[Row]) -> QList<QVariant> {
    let mut list = QList::<QVariant>::default();
    for row in rows {
        list.append(item_value(row));
    }
    list
}

impl cxx_qt::Initialize for qobject::MessageThreads {
    fn initialize(mut self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        *MESSAGE_THREADS.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()) = Some(qt);
        // SAFETY: only the address is kept, for apply_now; the object isn't moved out of.
        let live: *mut qobject::MessageThreads = unsafe { self.as_mut().get_unchecked_mut() };
        LIVE.with(|cell| cell.set(live));
        // QML makes the model as MessagesPage opens: its first frame shows the conversations.
        self.as_mut().apply(messages::thread_items());
    }
}

impl qobject::MessageThreads {
    fn apply(mut self: Pin<&mut Self>, items: Vec<ThreadItem>) {
        if self.source == items {
            return;
        }
        let outer = REFRESHING.with(|r| r.replace(true));
        let new = rows_from(&items, &self.rows);
        let root = QModelIndex::default();
        let edits = diff(&self.rows, &new, |r| r.id.clone());
        let changed = !edits.is_empty();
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
        let has_fresh_or_marked = self.rows.iter().any(|r| r.fresh > 0 || r.marked_unread);
        self.as_mut().set_has_fresh_or_marked(has_fresh_or_marked);
        let has_phone_unread = self.rows.iter().any(|r| r.unread > 0);
        self.as_mut().set_has_phone_unread(has_phone_unread);
        if order_changed {
            let order_revision = self.order_revision().wrapping_add(1).max(0);
            self.as_mut().set_order_revision(order_revision);
        }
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

    pub fn items(&self) -> QList<QVariant> {
        items_of(&self.rows)
    }

    pub fn thread_by_id(&self, id: &QString) -> QVariant {
        self.rows.iter().find(|r| same_text(id, &r.id)).map_or_else(QVariant::default, item_value)
    }

    pub fn ids(&self) -> QStringList {
        self.rows.iter().map(|r| QString::from(&r.id)).collect()
    }
}

/// Benchmark harness for `messages_update_cost`, mirroring `apply` without Qt signals.
#[cfg(test)]
pub(crate) struct BenchThreads {
    rows: Vec<Row>,
    source: Vec<ThreadItem>,
}

#[cfg(test)]
impl BenchThreads {
    pub(crate) fn new(items: Vec<ThreadItem>) -> Self {
        let rows = rows_from(&items, &[]);
        Self { rows, source: items }
    }

    pub(crate) fn update(&mut self, items: Vec<ThreadItem>) -> (usize, usize) {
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
        + row.title.len() as usize
        + row.addresses.len() as usize
        + row.snippet.len() as usize
        + row.photo.len() as usize
        + row.app.len() as usize
        + row.app_name.len() as usize
        + row.app_icon.len() as usize
        + row.last_sender.len() as usize
        + 16
}

#[cfg(test)]
fn role_units(row: &Row, id: i32) -> usize {
    match ROLES.get((id - USER_ROLE) as usize).copied() {
        Some("threadId") => row.id.encode_utf16().count(),
        Some("title") => row.title.len() as usize,
        Some("addresses") => row.addresses.len() as usize,
        Some("snippet") => row.snippet.len() as usize,
        Some("date") => 4,
        Some("photo") => row.photo.len() as usize,
        Some("app") => row.app.len() as usize,
        Some("appName") => row.app_name.len() as usize,
        Some("appIcon") => row.app_icon.len() as usize,
        Some("lastSender") => row.last_sender.len() as usize,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::pins::{bridge_members, fn_body, owned, sorted, sources};

    fn thread_item(id: &str, title: &str, snippet: &str, date: i64, unread: u32) -> ThreadItem {
        ThreadItem {
            id: id.into(),
            title: title.into(),
            addresses: "+15550100".into(),
            snippet: snippet.into(),
            date,
            unread,
            fresh: unread,
            group: false,
            photo: String::new(),
            is_chat: false,
            app: String::new(),
            app_name: "SMS".into(),
            app_icon: String::new(),
            can_reply: true,
            last_sender: String::new(),
            active: true,
            marked_unread: false,
            archived: false,
        }
    }

    /// A row's object as JSON, read back through its QVariants.
    fn row_json(row: &Row) -> serde_json::Value {
        let mut object = serde_json::Map::new();
        for (key, role) in ITEM_KEYS.iter().zip(ROLES) {
            let value = role_value(row, role);
            let json = match value.type_name() {
                "QString" => serde_json::Value::from(String::from(&value.value_or_default::<QString>())),
                "bool" => serde_json::Value::from(value.value_or_default::<bool>()),
                "int" => serde_json::Value::from(value.value_or_default::<i32>()),
                "double" => serde_json::Value::from(value.value_or_default::<f64>() as i64),
                other => panic!("{key}: a QVariant of {other}"),
            };
            object.insert((*key).to_owned(), json);
        }
        serde_json::Value::Object(object)
    }

    /// Applies the edits the way `apply` does.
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
    fn message_threads_starts_with_the_threads() {
        let body = fn_body(
            &sources(&["src/bridge/message_threads.rs"]),
            "impl cxx_qt::Initialize for qobject::MessageThreads",
            "initialize",
        );
        assert!(body.contains("self.as_mut().apply(messages::thread_items());"), "{body}");
    }

    #[test]
    fn message_threads_updates_before_thread_changes() {
        let body = fn_body(&sources(&["src/bridge/messages.rs"]), "impl qobject::Messages", "update_view");
        let apply =
            body.find("super::message_threads::apply_now(").unwrap_or_else(|| panic!("not applied:\n{body}"));
        let thread = body.find("set_thread(").unwrap();
        assert!(apply < thread, "{body}");
    }

    // W2-BRIDGE-PIN: what MessagesPage reads on MessageThreads (its roles are
    // pinned with the other list models' in bridge/app.rs).
    #[test]
    fn message_threads_keeps_every_property_and_invokable_qml_reads() {
        let members = bridge_members(&sources(&["src/bridge/message_threads.rs"]));
        assert_eq!(
            sorted(members.properties),
            sorted(owned(&[
                "count: i32",
                "revision: i32",
                "orderRevision: i32",
                "hasFreshOrMarked: bool",
                "hasPhoneUnread: bool",
            ]))
        );
        for needed in
            ["items() -> QList_QVariant", "threadById(&QString) -> QVariant", "ids() -> QStringList"]
        {
            assert!(
                members.invokables.contains(&needed.to_owned()),
                "{needed} missing: {:?}",
                members.invokables
            );
        }
    }

    #[test]
    fn items_match_the_threads_json_qml_parsed() {
        let mut group = thread_item("g1", "Alice, Bob", "+15550100, +15550101", 1_765_000_000_000, 3);
        group.group = true;
        group.fresh = 1;
        group.photo = "file:///cache/photo.jpg".into();
        group.marked_unread = true;

        let mut chat =
            thread_item("chat:com.whatsapp:1", "ünïcødé ✓ \"quoted\"\n", "hey", 1_765_000_001_000, 2);
        chat.addresses.clear();
        chat.is_chat = true;
        chat.app = "com.whatsapp".into();
        chat.app_name = "WhatsApp".into();
        chat.app_icon = "file:///cache/wa.png".into();
        chat.can_reply = false;
        chat.last_sender = "Carol".into();
        chat.active = false;

        for item in [thread_item("t1", "Sam", "see you", 100, 0), group, chat] {
            let expected = messages::thread_item_json(&item);
            let row = Row::new(&item, None);
            assert_eq!(row_json(&row), expected);
        }
        assert_eq!(ITEM_KEYS.len(), ROLES.len());
    }

    #[test]
    fn a_new_text_changes_only_the_changed_roles() {
        let old = Row::new(&thread_item("t0", "Sam", "hi", 100, 0), None);
        let mut next = thread_item("t0", "Sam", "on my way", 200, 1);
        next.fresh = 1;
        let new = Row::new(&next, Some(&old));
        let roles = changed_roles(&old, &new);
        let names: Vec<&str> = roles.iter().map(|&id| ROLES[(id - USER_ROLE) as usize]).collect();
        assert_eq!(names, ["snippet", "date", "unread", "fresh"]);
    }

    // Differential test: random event tapes (SMS and chat arriving, moving to
    // the top, unread/fresh changes, local marks, deletes, photos arriving)
    // land the model rows exactly on the sorted old JSON output, never by a
    // reset.
    #[test]
    fn random_thread_tapes_land_on_the_new_rows() {
        use crate::bridge::bench::Lcg;
        for seed in 0..200u64 {
            let mut rng = Lcg(seed);
            let mut items: Vec<ThreadItem> = Vec::new();
            let mut rows: Vec<Row> = Vec::new();
            let mut next_id = 0usize;
            for step in 0..60i64 {
                match rng.below(7) {
                    0 | 1 => {
                        next_id += 1;
                        let is_chat = rng.below(3) == 0;
                        let mut item = thread_item(
                            &if is_chat { format!("chat:app:{next_id}") } else { format!("t{next_id}") },
                            &format!("Person {next_id}"),
                            &format!("hello {next_id}"),
                            1000 + step * 10,
                            rng.below(4) as u32,
                        );
                        if is_chat {
                            item.is_chat = true;
                            item.app = "com.example.chat".into();
                            item.app_name = "Chat".into();
                            item.last_sender = "Bob".into();
                            item.addresses.clear();
                        }
                        items.push(item);
                    }
                    2 if !items.is_empty() => {
                        items.remove(rng.below(items.len()));
                    }
                    3 if !items.is_empty() => {
                        let at = rng.below(items.len());
                        items[at].date = 2000 + step * 10;
                        items[at].snippet = format!("new {step}");
                        items[at].unread += 1;
                        items[at].fresh = items[at].unread;
                    }
                    4 if !items.is_empty() => {
                        let at = rng.below(items.len());
                        items[at].marked_unread = !items[at].marked_unread;
                        items[at].unread = if items[at].marked_unread { items[at].unread.max(1) } else { 0 };
                        if items[at].unread == 0 {
                            items[at].fresh = 0;
                        }
                    }
                    5 if !items.is_empty() => {
                        let at = rng.below(items.len());
                        items[at].snippet.clear();
                    }
                    6 if !items.is_empty() => {
                        let at = rng.below(items.len());
                        items[at].photo = format!("file:///cache/p{at}.jpg");
                    }
                    _ => {}
                }
                items.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
                let expected_json = messages::thread_items_json(&items);
                let new = rows_from(&items, &rows);
                let (applied, edits) = apply_rows(&rows, &new);
                assert_eq!(applied, new, "seed {seed} step {step}");
                assert!(edits.len() <= rows.len() + new.len(), "seed {seed} step {step}");
                let actual_json = serde_json::Value::Array(applied.iter().map(row_json).collect());
                assert_eq!(actual_json, expected_json, "seed {seed} step {step}");
                rows = applied;
            }
        }
        // Moving one thread to the top is one remove + one insert.
        let mut items: Vec<ThreadItem> =
            (0..50).map(|i| thread_item(&format!("t{i}"), "Sam", "x", 1000 - i, 0)).collect();
        let rows = rows_from(&items, &[]);
        items[7].date = 2000;
        items[7].snippet = "ping".into();
        items.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
        let (_, edits) = apply_rows(&rows, &rows_from(&items, &rows));
        assert_eq!(edits, [Edit::Remove(7), Edit::Insert(0)]);
    }
}
