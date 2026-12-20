// SPDX-License-Identifier: GPL-3.0-or-later
//! `MessageThreads`: the active (unarchived) conversations on the Messages page
//! as a Qt list model, newest first, updated in place with `logic::rows::diff`
//! so a new text or reading a conversation sends QML the changed row instead of
//! serializing and reparsing the whole list.

use std::{
    cell::Cell,
    pin::Pin,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_QString_QVariant, QHashPair_i32_QByteArray, QList, QModelIndex, QString,
    QVariant,
};

use super::{Edit, diff};
use crate::messages::{self, ThreadRow};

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
        /// Conversations currently shown (after `search`).
        #[qproperty(i32, count)]
        /// All unarchived conversations before `search`.
        #[qproperty(i32, total_count, cxx_name = "totalCount")]
        /// Goes up whenever a row changes, moves, comes or goes, or search changes.
        #[qproperty(i32, revision)]
        /// True when any unarchived conversation has a badge or was marked unread here.
        #[qproperty(bool, has_fresh_or_marked_unread, cxx_name = "hasFreshOrMarkedUnread")]
        /// True when any unarchived conversation has texts the phone calls unread.
        #[qproperty(bool, has_phone_unread, cxx_name = "hasPhoneUnread")]
        /// Search query from the Messages page (matches names by pinyin too).
        #[qproperty(QString, search, READ, WRITE = set_search, NOTIFY)]
        type MessageThreads = super::MessageThreadsRust;
    }

    unsafe extern "RustQt" {
        #[cxx_name = "setSearch"]
        fn set_search(self: Pin<&mut MessageThreads>, search: QString);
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

        /// IDs of the currently shown conversations (matching `search`), in display order.
        #[qinvokable]
        fn ids(self: &MessageThreads) -> QList_QVariant;
        /// One conversation by ID (searching all unarchived conversations, even if
        /// hidden by `search`), as a plain object with the JSON's keys, or undefined.
        #[qinvokable]
        fn thread(self: &MessageThreads, id: &QString) -> QVariant;
    }

    impl cxx_qt::Threading for MessageThreads {}
    impl cxx_qt::Initialize for MessageThreads {}
}

#[derive(Default)]
pub struct MessageThreadsRust {
    count: i32,
    total_count: i32,
    revision: i32,
    has_fresh_or_marked_unread: bool,
    has_phone_unread: bool,
    search: QString,
    /// All unarchived conversations for the current phone and app filter, newest first.
    all_rows: Vec<ThreadRow>,
    /// The conversations currently shown in the model (filtered by `search`).
    rows: Vec<ThreadRow>,
}

/// The `MessageThreads` thread handle while QML has it.
static MESSAGE_THREADS: OnceLock<Mutex<Option<CxxQtThread<qobject::MessageThreads>>>> = OnceLock::new();
/// A queued refresh is already pending.
static SCHEDULED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The `MessageThreads` QML made, on the Qt thread that made it, from
    /// `initialize` until `drop`: [`apply_now`] updates it in place before
    /// `Messages.thread` changes.
    static LIVE: Cell<*mut qobject::MessageThreads> = const { Cell::new(std::ptr::null_mut()) };
    /// `MessageThreads` is applying an update on this thread now.
    static REFRESHING: Cell<bool> = const { Cell::new(false) };
}

fn queue_refresh() {
    let Some(qt) =
        MESSAGE_THREADS.get().and_then(|cell| cell.lock().unwrap_or_else(|e| e.into_inner()).clone())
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

/// Updates `MessageThreads` in place on the Qt thread with `threads` (from
/// `Messages::update_view`), so the conversation list is current before
/// `Messages.thread` changes. Falls back to a queued refresh off-thread or on
/// reentrancy; before QML instantiates the singleton, `initialize` loads it.
pub(super) fn apply_now(threads: Vec<ThreadRow>) {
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
    unsafe { Pin::new_unchecked(&mut *live) }.apply(threads);
}

impl cxx_qt::Initialize for qobject::MessageThreads {
    fn initialize(mut self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        *MESSAGE_THREADS.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()) = Some(qt);
        // SAFETY: only the address is kept for `apply_now`; the object is never moved out of.
        let live: *mut qobject::MessageThreads = unsafe { self.as_mut().get_unchecked_mut() };
        LIVE.with(|cell| cell.set(live));
        // Show the conversations in the first frame when MessagesPage loads.
        self.as_mut().refresh();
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

/// Model roles (Qt::UserRole + n): the keys of the JSON `MessagesPage` parsed,
/// except `id`, which is `threadId` (QML cannot declare a property named `id`).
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

/// The keys `thread(id)` gives a plain JS object, in role order.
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

fn role_value(row: &ThreadRow, role: &str) -> QVariant {
    let text = |s: &str| QVariant::from(&QString::from(s));
    match role {
        "threadId" => text(&row.id),
        "title" => text(&row.title),
        "addresses" => text(&row.addresses),
        "snippet" => text(&row.snippet),
        // A JS number, as the JSON's was.
        "date" => QVariant::from(&(row.date as f64)),
        "unread" => QVariant::from(&i32::try_from(row.unread).unwrap_or(i32::MAX)),
        "fresh" => QVariant::from(&i32::try_from(row.fresh).unwrap_or(i32::MAX)),
        "group" => QVariant::from(&row.group),
        "photo" => text(&row.photo),
        "isChat" => QVariant::from(&row.is_chat),
        "app" => text(&row.app),
        "appName" => text(&row.app_name),
        "appIcon" => text(&row.app_icon),
        "canReply" => QVariant::from(&row.can_reply),
        "lastSender" => text(&row.last_sender),
        "active" => QVariant::from(&row.active),
        "markedUnread" => QVariant::from(&row.marked_unread),
        "archived" => QVariant::from(&row.archived),
        _ => QVariant::default(),
    }
}

/// Only the roles that differ, so a new text updating `snippet`/`date`/`unread`
/// does not re-run the delegate's avatar or photo bindings.
pub(crate) fn changed_roles(old: &ThreadRow, new: &ThreadRow) -> QList<i32> {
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

/// Matches a conversation against the search box: names (title and last sender)
/// also match by pinyin, and the rest matches as typed.
pub(crate) fn matches_query(query: &str, row: &ThreadRow) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return true;
    }
    let plain =
        format!("{} {} {} {} {}", row.title, row.addresses, row.app_name, row.last_sender, row.snippet);
    let names = format!("{} {}", row.title, row.last_sender);
    crate::search::matches(query, &plain, &names)
}

fn thread_object(row: &ThreadRow) -> QVariant {
    let mut item = QHash::<QHashPair_QString_QVariant>::default();
    for (key, role) in ITEM_KEYS.iter().zip(ROLES) {
        item.insert(QString::from(*key), role_value(row, role));
    }
    QVariant::from(&item)
}

/// UTF-16 units QML reads for `row` (for `messages_update_cost`): all roles on
/// an insert, or only the roles in `roles` on a `dataChanged`.
#[cfg(test)]
pub(crate) fn row_utf16_units(row: &ThreadRow, roles: Option<&QList<i32>>) -> usize {
    let field_units = |name: &str| -> usize {
        match name {
            "threadId" => row.id.encode_utf16().count(),
            "title" => row.title.encode_utf16().count(),
            "addresses" => row.addresses.encode_utf16().count(),
            "snippet" => row.snippet.encode_utf16().count(),
            "photo" => row.photo.encode_utf16().count(),
            "app" => row.app.encode_utf16().count(),
            "appName" => row.app_name.encode_utf16().count(),
            "appIcon" => row.app_icon.encode_utf16().count(),
            "lastSender" => row.last_sender.encode_utf16().count(),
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

impl qobject::MessageThreads {
    fn refresh(self: Pin<&mut Self>) {
        self.apply(messages::thread_rows());
    }

    fn apply(mut self: Pin<&mut Self>, new_all: Vec<ThreadRow>) {
        let outer = REFRESHING.with(|r| r.replace(true));
        let all_changed = self.all_rows != new_all;
        let total_count = new_all.len() as i32;
        let has_fresh_or_marked = new_all.iter().any(|r| r.fresh > 0 || r.marked_unread);
        let has_phone_unread = new_all.iter().any(|r| r.unread > 0);
        self.as_mut().rust_mut().all_rows = new_all;
        self.as_mut().set_total_count(total_count);
        self.as_mut().set_has_fresh_or_marked_unread(has_fresh_or_marked);
        self.as_mut().set_has_phone_unread(has_phone_unread);
        let rows_changed = self.as_mut().apply_filtered();
        if all_changed || rows_changed {
            let revision = self.revision().wrapping_add(1).max(0);
            self.as_mut().set_revision(revision);
        }
        REFRESHING.with(|r| r.set(outer));
    }

    fn apply_filtered(mut self: Pin<&mut Self>) -> bool {
        let query = String::from(&self.search);
        let trimmed = query.trim();
        let filtered: Vec<ThreadRow> = if trimmed.is_empty() {
            self.all_rows.clone()
        } else {
            self.all_rows.iter().filter(|r| matches_query(trimmed, r)).cloned().collect()
        };
        let root = QModelIndex::default();
        let edits = diff(&self.rows, &filtered, |r| r.id.clone());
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
                        self.as_mut().rust_mut().rows.insert(row, filtered[row].clone());
                        self.as_mut().end_insert_rows();
                    }
                }
                Edit::Change(row) => {
                    let roles = changed_roles(&self.rows[row], &filtered[row]);
                    self.as_mut().rust_mut().rows[row] = filtered[row].clone();
                    let index = self.index(row as i32, 0, &root);
                    self.as_mut().data_changed(&index, &index, &roles);
                }
            }
        }
        let count = self.rows.len() as i32;
        self.as_mut().set_count(count);
        changed
    }

    pub fn set_search(mut self: Pin<&mut Self>, search: QString) {
        if self.search == search {
            return;
        }
        self.as_mut().rust_mut().search = search;
        self.as_mut().search_changed();
        let outer = REFRESHING.with(|r| r.replace(true));
        if self.as_mut().apply_filtered() {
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
        let mut out = QList::<QVariant>::default();
        for row in &self.rows {
            out.append(QVariant::from(&QString::from(&row.id)));
        }
        out
    }

    pub fn thread(&self, id: &QString) -> QVariant {
        let wanted = String::from(id);
        if wanted.is_empty() {
            return QVariant::default();
        }
        self.all_rows.iter().find(|r| r.id == wanted).map_or_else(QVariant::default, thread_object)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use nectarlink_core::{ChatThreadRecord, DeviceId, SmsThread};
    use serde_json::{Value, json};

    use super::*;
    use crate::bridge::{
        bench::Lcg,
        pins::{bridge_members, fn_body, owned, sorted, sources},
    };
    use crate::messages::{chat_thread_json, chat_thread_row, mark_thread, sms_thread_row, thread_json};
    use crate::messages_local::Local;

    /// Reads a row back through its `QVariant` roles, as QML sees them.
    fn row_as_json(row: &ThreadRow) -> Value {
        let mut map = serde_json::Map::new();
        for (key, role) in ITEM_KEYS.iter().zip(ROLES) {
            let value = role_value(row, role);
            let json = match value.type_name() {
                "QString" => Value::from(String::from(&value.value_or_default::<QString>())),
                "bool" => Value::from(value.value_or_default::<bool>()),
                "int" => Value::from(value.value_or_default::<i32>()),
                "double" => Value::from(value.value_or_default::<f64>() as i64),
                other => panic!("{key}: unexpected QVariant type {other}"),
            };
            map.insert((*key).to_owned(), json);
        }
        Value::Object(map)
    }

    /// Reads `thread_object` back through its `QVariantHash`.
    fn object_as_json(variant: &QVariant) -> Value {
        let hash = variant.value::<QHash<QHashPair_QString_QVariant>>().expect("QVariantHash");
        let mut map = serde_json::Map::new();
        for (k, v) in hash.iter() {
            let json = match v.type_name() {
                "QString" => Value::from(String::from(&v.value_or_default::<QString>())),
                "bool" => Value::from(v.value_or_default::<bool>()),
                "int" => Value::from(v.value_or_default::<i32>()),
                "double" => Value::from(v.value_or_default::<f64>() as i64),
                other => panic!("{}: unexpected QVariant type {other}", String::from(k)),
            };
            map.insert(String::from(k), json);
        }
        Value::Object(map)
    }

    fn apply_edits(old: &[ThreadRow], new: &[ThreadRow]) -> (Vec<ThreadRow>, Vec<Edit>) {
        let mut rows = old.to_vec();
        let edits = diff(old, new, |r| r.id.clone());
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

    fn old_threads_json(
        sms: &[SmsThread],
        chats: &[ChatThreadRecord],
        photos: &HashMap<String, PathBuf>,
        app_icons: &HashMap<String, PathBuf>,
        seen: &HashMap<String, i64>,
        local: &Local,
    ) -> Vec<Value> {
        let mut combined: Vec<(i64, String, Value)> = Vec::new();
        for t in sms {
            if local.thread_hidden(&t.id, t.date) || local.is_archived(&t.id) {
                continue;
            }
            let mut v = thread_json(t, photos.get(&t.id));
            if seen.get(&t.id).is_some_and(|s| *s >= t.date) {
                v["fresh"] = json!(0);
            }
            mark_thread(&mut v, local, &t.id, t.date);
            combined.push((t.date, t.id.clone(), v));
        }
        for ct in chats {
            if local.thread_hidden(&ct.thread_id, ct.updated_ms) || local.is_archived(&ct.thread_id) {
                continue;
            }
            let mut v = chat_thread_json(ct, photos.get(&ct.thread_id), app_icons.get(&ct.app));
            mark_thread(&mut v, local, &ct.thread_id, ct.updated_ms);
            combined.push((ct.updated_ms, ct.thread_id.clone(), v));
        }
        combined.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        combined.into_iter().map(|(_, _, v)| v).collect()
    }

    fn new_threads_rows(
        sms: &[SmsThread],
        chats: &[ChatThreadRecord],
        photos: &HashMap<String, PathBuf>,
        app_icons: &HashMap<String, PathBuf>,
        seen: &HashMap<String, i64>,
        local: &Local,
    ) -> Vec<ThreadRow> {
        let mut rows: Vec<ThreadRow> = Vec::new();
        for t in sms {
            if local.thread_hidden(&t.id, t.date) || local.is_archived(&t.id) {
                continue;
            }
            rows.push(sms_thread_row(t, photos.get(&t.id), seen.get(&t.id).copied(), local));
        }
        for ct in chats {
            if local.thread_hidden(&ct.thread_id, ct.updated_ms) || local.is_archived(&ct.thread_id) {
                continue;
            }
            rows.push(chat_thread_row(ct, photos.get(&ct.thread_id), app_icons.get(&ct.app), local));
        }
        rows.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
        rows
    }

    // Differential test: random event tapes (new SMS/chat texts, read/seen,
    // mark unread, archive/unarchive, delete, photo arrival, search queries)
    // land the model's rows on the exact objects the old JSON gave, with no
    // resets and exact changed_roles.
    #[test]
    fn random_thread_tapes_match_old_json_and_land_without_reset() {
        let peer = DeviceId([7; 32]);
        for seed in 0..80u64 {
            let mut rng = Lcg(seed + 1);
            let mut sms: Vec<SmsThread> = Vec::new();
            let mut chats: Vec<ChatThreadRecord> = Vec::new();
            let mut photos: HashMap<String, PathBuf> = HashMap::new();
            let mut app_icons: HashMap<String, PathBuf> = HashMap::new();
            let mut seen: HashMap<String, i64> = HashMap::new();
            let mut local = Local::default();
            let mut shown: Vec<ThreadRow> = Vec::new();
            let mut next_id = 0usize;
            let mut clock = 1_765_000_000_000i64;

            for _ in 0..50 {
                clock += 1_000;
                match rng.below(9) {
                    0 | 1 => {
                        next_id += 1;
                        let group = rng.below(4) == 0;
                        sms.push(SmsThread {
                            id: format!("t{next_id}"),
                            addresses: if group {
                                vec![format!("+1555{next_id:04}"), format!("+1666{next_id:04}")]
                            } else {
                                vec![format!("+1555{next_id:04}")]
                            },
                            names: if group {
                                vec![format!("Alice {next_id}"), format!("Bob {next_id}")]
                            } else {
                                vec![format!("Person {next_id}")]
                            },
                            snippet: format!("hello {next_id}"),
                            date: clock,
                            unread: rng.below(4) as u32,
                            fresh: (rng.below(2) == 0).then(|| rng.below(4) as u32),
                            photo: None,
                        });
                    }
                    2 => {
                        next_id += 1;
                        let app = if rng.below(2) == 0 { "com.whatsapp" } else { "org.telegram.messenger" };
                        let app_name = if app == "com.whatsapp" { "WhatsApp" } else { "Telegram" };
                        chats.push(ChatThreadRecord {
                            peer,
                            thread_id: format!("chat:{app}:{next_id}"),
                            app: app.into(),
                            app_name: app_name.into(),
                            notification_key: format!("k{next_id}"),
                            reply_action_id: (rng.below(3) != 0).then(|| "r1".into()),
                            title: format!("Chat {next_id}"),
                            is_group: rng.below(3) == 0,
                            snippet: format!("msg {next_id}"),
                            last_sender: (rng.below(2) == 0).then(|| "Sam".into()),
                            updated_ms: clock,
                            unread: rng.below(5) as u32,
                            active: rng.below(4) != 0,
                            avatar: None,
                            app_icon: None,
                        });
                        if rng.below(2) == 0 {
                            app_icons.insert(app.into(), PathBuf::from(format!("/tmp/{app}.png")));
                        }
                    }
                    3 if !sms.is_empty() => {
                        let at = rng.below(sms.len());
                        sms[at].date = clock;
                        sms[at].snippet = format!("new text at {clock}");
                        sms[at].unread += 1;
                    }
                    4 if !sms.is_empty() => {
                        let at = rng.below(sms.len());
                        seen.insert(sms[at].id.clone(), sms[at].date);
                    }
                    5 if !sms.is_empty() => {
                        let at = rng.below(sms.len());
                        let id = sms[at].id.clone();
                        if local.is_marked_unread(&id) {
                            local.clear_unread(&id);
                        } else {
                            local.mark_unread(&id);
                        }
                    }
                    6 if !sms.is_empty() => {
                        let at = rng.below(sms.len());
                        let id = sms[at].id.clone();
                        if local.is_archived(&id) {
                            local.unarchive_thread(&id);
                        } else {
                            local.archive_thread(&id);
                        }
                    }
                    7 if !sms.is_empty() => {
                        let at = rng.below(sms.len());
                        let (id, date) = (sms[at].id.clone(), sms[at].date);
                        local.delete_thread(&id, date);
                    }
                    8 if !sms.is_empty() => {
                        let at = rng.below(sms.len());
                        let id = sms[at].id.clone();
                        photos.insert(id.clone(), PathBuf::from(format!("/tmp/photo-{id}.jpg")));
                    }
                    _ => {}
                }

                let expected_json = old_threads_json(&sms, &chats, &photos, &app_icons, &seen, &local);
                let next_rows = new_threads_rows(&sms, &chats, &photos, &app_icons, &seen, &local);
                let (applied, edits) = apply_edits(&shown, &next_rows);
                assert_eq!(applied, next_rows, "seed {seed}");
                assert!(edits.len() <= shown.len() + next_rows.len(), "seed {seed}: too many edits");

                let actual_json: Vec<Value> = applied.iter().map(row_as_json).collect();
                assert_eq!(actual_json, expected_json, "seed {seed}: model roles diverge from old JSON");
                if let Some(first) = applied.first() {
                    assert_eq!(object_as_json(&thread_object(first)), expected_json[0], "seed {seed}");
                }
                shown = applied;
            }
        }
        assert_eq!(ITEM_KEYS.len(), ROLES.len());
    }

    #[test]
    fn reading_a_conversation_is_one_change_with_only_unread_roles() {
        let local = Local::default();
        let threads: Vec<SmsThread> = (0..30)
            .map(|i| SmsThread {
                id: format!("t{i}"),
                addresses: vec![format!("+1555{i:04}")],
                names: vec![format!("Person {i}")],
                snippet: format!("hello {i}"),
                date: 1_000_000 - i as i64 * 1000,
                unread: 2,
                fresh: Some(2),
                photo: None,
            })
            .collect();
        let before: Vec<ThreadRow> = threads.iter().map(|t| sms_thread_row(t, None, None, &local)).collect();
        let mut after = before.clone();
        after[12].unread = 0;
        after[12].fresh = 0;
        let edits = diff(&before, &after, |r| r.id.clone());
        assert_eq!(edits, [Edit::Change(12)]);
        let roles = changed_roles(&before[12], &after[12]);
        assert_eq!(roles.len(), 2);
        assert_eq!(roles.get(0), Some(&role_id("unread")));
        assert_eq!(roles.get(1), Some(&role_id("fresh")));
    }

    #[test]
    fn search_matches_names_by_pinyin_and_plain_fields_as_typed() {
        let local = Local::default();
        let row = sms_thread_row(
            &SmsThread {
                id: "t1".into(),
                addresses: vec!["+86 138 0000 0000".into()],
                names: vec!["微信".into()],
                snippet: "hello from Shanghai".into(),
                date: 100,
                unread: 0,
                fresh: None,
                photo: None,
            },
            None,
            None,
            &local,
        );
        assert!(matches_query("", &row));
        assert!(matches_query("wx", &row));
        assert!(matches_query("weixin", &row));
        assert!(matches_query("138 0000", &row));
        assert!(matches_query("SHANGHAI", &row));
        assert!(!matches_query("tokyo", &row));
    }

    // W2-BRIDGE-PIN: properties and invokables MessagesPage reads on MessageThreads.
    #[test]
    fn message_threads_keeps_every_property_and_invokable_qml_reads() {
        let members = bridge_members(&sources(&["src/bridge/message_threads.rs"]));
        assert_eq!(
            sorted(members.properties),
            sorted(owned(&[
                "count: i32",
                "totalCount: i32",
                "revision: i32",
                "hasFreshOrMarkedUnread: bool",
                "hasPhoneUnread: bool",
                "search: QString (READ, WRITE = set_search, NOTIFY)",
            ]))
        );
        for invokable in ["ids() -> QList_QVariant", "thread(&QString) -> QVariant"] {
            assert!(
                members.invokables.contains(&invokable.to_owned()),
                "missing {invokable} in {:?}",
                members.invokables
            );
        }
    }

    // MessageThreads loads the conversations as QML makes it, so the first
    // frame of MessagesPage never flashes empty.
    #[test]
    fn message_threads_starts_with_the_threads() {
        let init = fn_body(
            &sources(&["src/bridge/message_threads.rs"]),
            "impl cxx_qt::Initialize for qobject::MessageThreads",
            "initialize",
        );
        assert!(init.contains("self.as_mut().refresh();"), "{init}");
    }
}
