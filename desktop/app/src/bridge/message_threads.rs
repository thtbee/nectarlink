// SPDX-License-Identifier: GPL-3.0-or-later
//! `MessageThreads`: the phone's non-archived conversations as a Qt list model,
//! newest first, updated in place (insert, remove, change) so an arriving text
//! sends QML one row instead of re-serializing and re-parsing the whole list.

use std::{
    cell::Cell,
    collections::HashMap,
    pin::Pin,
    sync::{Mutex, OnceLock},
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_QString_QVariant, QHashPair_i32_QByteArray, QList, QModelIndex, QString,
    QStringList, QVariant,
};

use super::{Edit, diff};
use crate::messages::ThreadRow;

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
        // bindings that read items(), ids() or getById().
        #[qproperty(i32, revision)]
        // True when at least one row has unread > 0 (for Mark all as read when
        // read state syncs with the phone).
        #[qproperty(bool, has_unread, cxx_name = "hasUnread")]
        // True when at least one row has fresh > 0 or was marked unread here.
        #[qproperty(bool, has_fresh_or_marked, cxx_name = "hasFreshOrMarked")]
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

        /// Every conversation as a plain object with the keys the legacy JSON
        /// had (`id`, `title`, ...), used only while searching.
        #[qinvokable]
        fn items(self: &MessageThreads) -> QList_QVariant;
        /// Conversation IDs in display order (newest first).
        #[qinvokable]
        fn ids(self: &MessageThreads) -> QStringList;
        /// The conversation with `id` as a plain object, or undefined.
        #[qinvokable]
        #[cxx_name = "getById"]
        fn get_by_id(self: &MessageThreads, id: &QString) -> QVariant;
    }

    impl cxx_qt::Threading for MessageThreads {}
    impl cxx_qt::Initialize for MessageThreads {}
}

/// One conversation as the model stores it. Strings are kept as `QString`s,
/// converted once and reused across updates while unchanged.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    id: String,
    id_q: QString,
    title: QString,
    addresses: QString,
    snippet: QString,
    date: i64,
    unread: i32,
    fresh: i32,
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

fn same_text(q: &QString, s: &str) -> bool {
    q.as_slice().iter().copied().eq(s.encode_utf16())
}

fn reuse(prev: Option<&QString>, s: &str) -> QString {
    match prev {
        Some(old) if same_text(old, s) => old.clone(),
        _ => QString::from(s),
    }
}

impl Row {
    fn from_thread(t: &ThreadRow, prev: Option<&Row>) -> Self {
        Self {
            id: t.id.clone(),
            id_q: reuse(prev.map(|p| &p.id_q), &t.id),
            title: reuse(prev.map(|p| &p.title), &t.title),
            addresses: reuse(prev.map(|p| &p.addresses), &t.addresses),
            snippet: reuse(prev.map(|p| &p.snippet), &t.snippet),
            date: t.date,
            unread: i32::try_from(t.unread).unwrap_or(i32::MAX),
            fresh: i32::try_from(t.fresh).unwrap_or(i32::MAX),
            group: t.group,
            photo: reuse(prev.map(|p| &p.photo), &t.photo),
            is_chat: t.is_chat,
            app: reuse(prev.map(|p| &p.app), &t.app),
            app_name: reuse(prev.map(|p| &p.app_name), &t.app_name),
            app_icon: reuse(prev.map(|p| &p.app_icon), &t.app_icon),
            can_reply: t.can_reply,
            last_sender: reuse(prev.map(|p| &p.last_sender), &t.last_sender),
            active: t.active,
            marked_unread: t.marked_unread,
            archived: t.archived,
        }
    }
}

fn rows_from(threads: &[ThreadRow], old: &[Row]) -> Vec<Row> {
    let by_id: HashMap<&str, &Row> = old.iter().map(|r| (r.id.as_str(), r)).collect();
    threads.iter().map(|t| Row::from_thread(t, by_id.get(t.id.as_str()).copied())).collect()
}

#[derive(Default)]
pub struct MessageThreadsRust {
    count: i32,
    revision: i32,
    has_unread: bool,
    has_fresh_or_marked: bool,
    rows: Vec<Row>,
}

static MESSAGE_THREADS: OnceLock<Mutex<Option<CxxQtThread<qobject::MessageThreads>>>> = OnceLock::new();

thread_local! {
    /// The live `MessageThreads` singleton on the Qt thread that made it,
    /// from `initialize` until `drop`: [`apply_now`] updates it in place
    /// synchronously with `Messages::update_view`.
    static LIVE: Cell<*mut qobject::MessageThreads> = const { Cell::new(std::ptr::null_mut()) };
    static REFRESHING: Cell<bool> = const { Cell::new(false) };
}

/// Applies `threads` to the live model immediately on the Qt thread. Before
/// QML makes the singleton there's nothing to update; `initialize` loads the
/// current list when it starts.
pub(super) fn apply_now(threads: &[ThreadRow]) {
    let live = LIVE.with(Cell::get);
    if live.is_null() {
        return;
    }
    if REFRESHING.with(Cell::get) {
        if let Some(qt) =
            MESSAGE_THREADS.get().and_then(|c| c.lock().unwrap_or_else(|e| e.into_inner()).clone())
        {
            let owned = threads.to_vec();
            let _ = qt.queue(move |object| object.apply_rows(&owned));
        }
        return;
    }
    let outer = REFRESHING.with(|r| r.replace(true));
    // SAFETY: LIVE is set only on the thread that made the object, while it
    // lives, and REFRESHING prevents re-entrant mutable access.
    unsafe { Pin::new_unchecked(&mut *live) }.apply_rows(threads);
    REFRESHING.with(|r| r.set(outer));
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

/// The keys `items()` and `getById()` give each conversation, in role order.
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
        "threadId" => QVariant::from(&row.id_q),
        "title" => QVariant::from(&row.title),
        "addresses" => QVariant::from(&row.addresses),
        "snippet" => QVariant::from(&row.snippet),
        "date" => QVariant::from(&(row.date as f64)),
        "unread" => QVariant::from(&row.unread),
        "fresh" => QVariant::from(&row.fresh),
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

/// Only the roles that differ between `old` and `new`.
fn changed_roles(old: &Row, new: &Row) -> QList<i32> {
    let mut roles = QList::<i32>::default();
    let mut push = |name: &str| roles.append(role_id(name));
    if old.id_q != new.id_q {
        push("threadId");
    }
    if old.title != new.title {
        push("title");
    }
    if old.addresses != new.addresses {
        push("addresses");
    }
    if old.snippet != new.snippet {
        push("snippet");
    }
    if old.date != new.date {
        push("date");
    }
    if old.unread != new.unread {
        push("unread");
    }
    if old.fresh != new.fresh {
        push("fresh");
    }
    if old.group != new.group {
        push("group");
    }
    if old.photo != new.photo {
        push("photo");
    }
    if old.is_chat != new.is_chat {
        push("isChat");
    }
    if old.app != new.app {
        push("app");
    }
    if old.app_name != new.app_name {
        push("appName");
    }
    if old.app_icon != new.app_icon {
        push("appIcon");
    }
    if old.can_reply != new.can_reply {
        push("canReply");
    }
    if old.last_sender != new.last_sender {
        push("lastSender");
    }
    if old.active != new.active {
        push("active");
    }
    if old.marked_unread != new.marked_unread {
        push("markedUnread");
    }
    if old.archived != new.archived {
        push("archived");
    }
    roles
}

impl cxx_qt::Initialize for qobject::MessageThreads {
    fn initialize(mut self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        *MESSAGE_THREADS.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()) = Some(qt);
        // SAFETY: only the address is kept, for apply_now; the object isn't moved out of.
        let live: *mut qobject::MessageThreads = unsafe { self.as_mut().get_unchecked_mut() };
        LIVE.with(|cell| cell.set(live));
        let initial = crate::messages::threads_list();
        self.apply_rows(&initial);
    }
}

impl Drop for MessageThreadsRust {
    fn drop(&mut self) {
        if let Some(cell) = MESSAGE_THREADS.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        let _ = LIVE.try_with(|cell| cell.set(std::ptr::null_mut()));
    }
}

impl qobject::MessageThreads {
    fn apply_rows(mut self: Pin<&mut Self>, threads: &[ThreadRow]) {
        let new = rows_from(threads, &self.rows);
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
        let has_unread = self.rows.iter().any(|r| r.unread > 0);
        let has_fresh_or_marked = self.rows.iter().any(|r| r.fresh > 0 || r.marked_unread);
        self.as_mut().set_has_unread(has_unread);
        self.as_mut().set_has_fresh_or_marked(has_fresh_or_marked);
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

    pub fn items(&self) -> QList<QVariant> {
        items_of(&self.rows)
    }

    pub fn ids(&self) -> QStringList {
        self.rows.iter().map(|r| r.id_q.clone()).collect()
    }

    pub fn get_by_id(&self, id: &QString) -> QVariant {
        let id = String::from(id);
        self.rows.iter().find(|r| r.id == id).map_or_else(QVariant::default, item_value)
    }
}

#[cfg(test)]
pub(crate) struct BenchState {
    rows: Vec<Row>,
}

#[cfg(test)]
impl BenchState {
    pub(crate) fn new(threads: &[ThreadRow]) -> Self {
        Self { rows: rows_from(threads, &[]) }
    }

    /// Runs `rows_from`, `diff` and `changed_roles` (without emitting Qt
    /// signals), returning `(edits, utf16_units_sent)`.
    pub(crate) fn apply(&mut self, threads: &[ThreadRow]) -> (usize, usize) {
        let new = rows_from(threads, &self.rows);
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
        let _has_unread = self.rows.iter().any(|r| r.unread > 0);
        let _has_fresh_or_marked = self.rows.iter().any(|r| r.fresh > 0 || r.marked_unread);
        (edits.len(), units)
    }
}

#[cfg(test)]
fn role_utf16_units(row: &Row, role: &str) -> usize {
    match role {
        "threadId" => row.id_q.len() as usize,
        "title" => row.title.len() as usize,
        "addresses" => row.addresses.len() as usize,
        "snippet" => row.snippet.len() as usize,
        "photo" => row.photo.len() as usize,
        "app" => row.app.len() as usize,
        "appName" => row.app_name.len() as usize,
        "appIcon" => row.app_icon.len() as usize,
        "lastSender" => row.last_sender.len() as usize,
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

    fn thread(id: &str, title: &str, date: i64, unread: u32, fresh: u32) -> ThreadRow {
        ThreadRow {
            id: id.into(),
            title: title.into(),
            addresses: "+15550100".into(),
            snippet: format!("snippet for {id}"),
            date,
            unread,
            fresh,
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

    fn old_json_item(t: &ThreadRow) -> serde_json::Value {
        serde_json::json!({
            "id": t.id,
            "title": t.title,
            "addresses": t.addresses,
            "snippet": t.snippet,
            "date": t.date,
            "unread": t.unread,
            "fresh": t.fresh,
            "group": t.group,
            "photo": t.photo,
            "isChat": t.is_chat,
            "app": t.app,
            "appName": t.app_name,
            "appIcon": t.app_icon,
            "canReply": t.can_reply,
            "lastSender": t.last_sender,
            "active": t.active,
            "markedUnread": t.marked_unread,
            "archived": t.archived,
        })
    }

    fn item_json(row: &Row) -> serde_json::Value {
        let mut object = serde_json::Map::new();
        for (key, role) in ITEM_KEYS.iter().zip(ROLES) {
            let value = role_value(row, role);
            let json = match value.type_name() {
                "QString" => serde_json::Value::from(String::from(&value.value_or_default::<QString>())),
                "bool" => serde_json::Value::from(value.value_or_default::<bool>()),
                "int" => serde_json::Value::from(value.value_or_default::<i32>()),
                "double" => serde_json::Value::from(value.value_or_default::<f64>() as i64),
                other => panic!("{key}: unexpected QVariant type {other}"),
            };
            object.insert((*key).to_owned(), json);
        }
        serde_json::Value::Object(object)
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
    fn roles_match_legacy_json_shape() {
        assert_eq!(ITEM_KEYS.len(), ROLES.len());
        let mut t = thread("t1", "Alice \"A\" ✓", 1_765_000_000_123, 4, 2);
        t.is_chat = true;
        t.app = "com.whatsapp".into();
        t.app_name = "WhatsApp".into();
        t.last_sender = "Bob".into();
        t.marked_unread = true;
        let row = Row::from_thread(&t, None);
        assert_eq!(item_json(&row), old_json_item(&t));
    }

    #[test]
    fn random_thread_tapes_match_old_json_without_resets() {
        for seed in 0..100u64 {
            let mut rng = Lcg(seed);
            let mut threads: Vec<ThreadRow> = (0..12)
                .map(|i| thread(&format!("t{i}"), &format!("Contact {i}"), 10_000 - i * 100, 0, 0))
                .collect();
            let mut rows: Vec<Row> = Vec::new();
            let mut next_id = 12usize;
            for step in 0..50 {
                let date = 10_000 + step as i64 * 10;
                match rng.below(6) {
                    0 if !threads.is_empty() => {
                        let at = rng.below(threads.len());
                        threads[at].snippet = format!("new {step}");
                        threads[at].date = date;
                        threads[at].unread += 1;
                        threads[at].fresh = threads[at].unread;
                    }
                    1 => {
                        let id = format!("t{next_id}");
                        next_id += 1;
                        threads.push(thread(&id, &format!("New {id}"), date, 1, 1));
                    }
                    2 if !threads.is_empty() => {
                        let at = rng.below(threads.len());
                        threads.remove(at);
                    }
                    3 if !threads.is_empty() => {
                        let at = rng.below(threads.len());
                        threads[at].unread = 0;
                        threads[at].fresh = 0;
                        threads[at].marked_unread = false;
                    }
                    4 if !threads.is_empty() => {
                        let at = rng.below(threads.len());
                        threads[at].marked_unread = !threads[at].marked_unread;
                    }
                    5 if !threads.is_empty() => {
                        let at = rng.below(threads.len());
                        threads[at].photo = format!("file:///tmp/p{step}.jpg");
                    }
                    _ => {}
                }
                threads.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
                let old_json: Vec<_> = threads.iter().map(old_json_item).collect();
                let new = rows_from(&threads, &rows);
                let (applied, edits) = apply(&rows, &new);
                assert_eq!(applied, new, "seed {seed} step {step}");
                assert!(edits.len() <= rows.len() + new.len(), "seed {seed} step {step}");
                let model_json: Vec<_> = applied.iter().map(item_json).collect();
                assert_eq!(model_json, old_json, "seed {seed} step {step}");
                rows = applied;
            }
        }
    }

    #[test]
    fn updating_one_thread_in_place_changes_only_that_rows_roles() {
        let mut threads: Vec<ThreadRow> =
            (0..20).map(|i| thread(&format!("t{i}"), &format!("Contact {i}"), 10_000 - i, 2, 1)).collect();
        let rows = rows_from(&threads, &[]);
        threads[5].unread = 0;
        threads[5].fresh = 0;
        let new = rows_from(&threads, &rows);
        let (_, edits) = apply(&rows, &new);
        assert_eq!(edits, [Edit::Change(5)]);
        let roles = changed_roles(&rows[5], &new[5]);
        assert_eq!(roles.len(), 2);
        assert!(roles.contains(&role_id("unread")));
        assert!(roles.contains(&role_id("fresh")));
    }
}
