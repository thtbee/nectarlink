// SPDX-License-Identifier: GPL-3.0-or-later
//! `TimelineModel`: paged, searchable local history of everything that moved
//! between this PC and paired devices (files, folders, clipboard items, links,
//! saved photos, voice recordings, and screen mirroring / webcam sessions).
//! Loads 100 entries per page on demand so QML never instantiates all 5,000
//! retained entries at once.

use crate::i18n::tr;
use std::{path::Path, pin::Pin};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant};
use nectarlink_core::{DeviceId, Error, LinkState, TimelineEntry, TimelineKind, TimelineQuery};
use serde_json::json;

use super::{Edit, diff};
use crate::{
    bridge::app::{describe, show_message},
    core_host,
    state::Changes,
};

const PAGE_SIZE: u32 = 100;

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
        #[qproperty(i32, count)]
        #[qproperty(bool, has_any)]
        #[qproperty(bool, has_more)]
        #[qproperty(bool, page_active)]
        #[qproperty(QString, search_query)]
        #[qproperty(QString, kind_filter)]
        #[qproperty(QString, device_filter)]
        type TimelineModel = super::TimelineModelRust;
    }

    // Inherited from QAbstractListModel.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(
            self: Pin<&mut TimelineModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut TimelineModel>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(
            self: Pin<&mut TimelineModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut TimelineModel>);
        #[inherit]
        fn index(self: &TimelineModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut TimelineModel>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &TimelineModel, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &TimelineModel) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &TimelineModel, parent: &QModelIndex) -> i32;

        /// Loads the next 100-entry page when `has_more` is true.
        #[qinvokable]
        fn load_more(self: Pin<&mut TimelineModel>);
        /// Opens a file, photo, recording, or web link in its default application.
        #[qinvokable]
        fn open_entry(self: &TimelineModel, entry_id: &QString);
        /// Reveals a saved file, folder, photo, or recording in File Explorer.
        #[qinvokable]
        fn reveal_entry(self: &TimelineModel, entry_id: &QString);
        /// Copies a clip, link URL, or saved photo to the Windows clipboard.
        #[qinvokable]
        fn copy_entry(self: &TimelineModel, entry_id: &QString);
        /// Sends a file, folder, clip, or link again to `device` (or the entry's device when `""`).
        #[qinvokable]
        fn send_again(self: &TimelineModel, entry_id: &QString, device: &QString);
        /// Removes one entry from the local timeline.
        #[qinvokable]
        fn remove_entry(self: Pin<&mut TimelineModel>, entry_id: &QString);
        /// Clears the entire local timeline.
        #[qinvokable]
        fn clear_all(self: Pin<&mut TimelineModel>);
    }

    impl cxx_qt::Threading for TimelineModel {}
    impl cxx_qt::Initialize for TimelineModel {}
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    entry: TimelineEntry,
    prev_timestamp: i64,
    device_name: String,
    title: String,
    subtitle: String,
    /// A clip's whole text, when its title shows only part of it.
    full_text: String,
    thumb_url: String,
    primary_path: String,
    item_count: u32,
    can_open: bool,
    can_show_in_folder: bool,
    can_copy: bool,
    can_send_again: bool,
}

#[derive(Default)]
pub struct TimelineModelRust {
    count: i32,
    has_any: bool,
    has_more: bool,
    page_active: bool,
    refresh_pending: bool,
    search_query: QString,
    kind_filter: QString,
    device_filter: QString,
    rows: Vec<Row>,
}

const ROLES: &[&str] = &[
    "entryId",
    "kind",
    "direction",
    "incoming",
    "deviceId",
    "deviceName",
    "timestamp",
    "prevTimestamp",
    "title",
    "subtitle",
    "fullText",
    "sizeBytes",
    "durationSecs",
    "itemCount",
    "thumbUrl",
    "canOpen",
    "canShowInFolder",
    "canCopy",
    "canSendAgain",
];
const USER_ROLE: i32 = 0x0100;

fn role_value(row: &Row, role: &str) -> QVariant {
    let text = |s: &str| QVariant::from(&QString::from(s));
    let e = &row.entry;
    match role {
        "entryId" => text(&e.id.to_string()),
        "kind" => text(e.kind.as_str()),
        "direction" => text(if e.incoming { "incoming" } else { "outgoing" }),
        "incoming" => QVariant::from(&e.incoming),
        "deviceId" => text(&e.device_id.to_string()),
        "deviceName" => text(&row.device_name),
        "timestamp" => QVariant::from(&(e.timestamp as f64)),
        "prevTimestamp" => QVariant::from(&(row.prev_timestamp as f64)),
        "title" => text(&row.title),
        "subtitle" => text(&row.subtitle),
        "fullText" => text(&row.full_text),
        "sizeBytes" => QVariant::from(&(e.size_bytes as f64)),
        "durationSecs" => QVariant::from(&(e.duration_secs as i32)),
        "itemCount" => QVariant::from(&(row.item_count as i32)),
        "thumbUrl" => text(&row.thumb_url),
        "canOpen" => QVariant::from(&row.can_open),
        "canShowInFolder" => QVariant::from(&row.can_show_in_folder),
        "canCopy" => QVariant::from(&row.can_copy),
        "canSendAgain" => QVariant::from(&row.can_send_again),
        _ => QVariant::default(),
    }
}

impl TimelineModelRust {
    fn take_refresh(&mut self) -> bool {
        self.refresh_pending = !self.page_active;
        self.page_active
    }
}

impl cxx_qt::Initialize for qobject::TimelineModel {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().on_search_query_changed(Self::reset_and_refresh).release();
        self.as_mut().on_kind_filter_changed(Self::reset_and_refresh).release();
        self.as_mut().on_device_filter_changed(Self::reset_and_refresh).release();
        self.as_mut().rust_mut().refresh_pending = true;
        self.as_mut()
            .on_page_active_changed(|model| {
                if model.page_active && model.refresh_pending {
                    model.refresh();
                }
            })
            .release();
        super::subscribe(
            self.qt_thread(),
            Changes::TIMELINE | Changes::DEVICES | Changes::CLIPBOARD | Changes::STATUS,
            Self::refresh,
        );
    }
}

impl qobject::TimelineModel {
    fn current_query(&self, offset: u32, limit: u32) -> TimelineQuery {
        let search_raw = String::from(&self.search_query);
        let search = search_raw.trim();
        let kind_raw = String::from(&self.kind_filter);
        let device_raw = String::from(&self.device_filter);
        TimelineQuery {
            kind: TimelineKind::from_str_opt(kind_raw.trim()),
            device: device_raw.trim().parse::<DeviceId>().ok(),
            search: (!search.is_empty()).then(|| search.to_owned()),
            offset,
            limit,
        }
    }

    fn reset_and_refresh(self: Pin<&mut Self>) {
        self.refresh_with_limit(PAGE_SIZE);
    }

    fn refresh(mut self: Pin<&mut Self>) {
        // Clipboard and status changes can arrive long after leaving the page.
        if !self.as_mut().rust_mut().take_refresh() {
            return;
        }
        let loaded = (self.rows.len() as u32).clamp(PAGE_SIZE, 5_000);
        self.refresh_with_limit(loaded);
    }

    fn refresh_with_limit(mut self: Pin<&mut Self>, limit: u32) {
        let Some(node) = core_host::node() else { return };
        let mut all_entries = Vec::new();
        let mut has_more = false;
        let mut offset = 0u32;
        while offset < limit {
            let chunk = (limit - offset).min(nectarlink_core::MAX_TIMELINE_PAGE_LIMIT);
            let query = self.current_query(offset, chunk);
            let Ok(page) = node.timeline_page(&query) else { break };
            let fetched = page.entries.len() as u32;
            has_more = page.has_more;
            all_entries.extend(page.entries);
            if !has_more || fetched == 0 {
                break;
            }
            offset += fetched;
        }
        let new = build_rows(&all_entries, None);
        let has_any = if !all_entries.is_empty() {
            true
        } else {
            let q = self.current_query(0, 1);
            if q.kind.is_none() && q.device.is_none() && q.search.is_none() {
                false
            } else {
                node.timeline_page(&TimelineQuery { limit: 1, ..TimelineQuery::default() })
                    .is_ok_and(|p| !p.entries.is_empty())
            }
        };
        self.as_mut().set_has_any(has_any);
        self.as_mut().set_has_more(has_more);

        let root = QModelIndex::default();
        for edit in diff(&self.rows, &new, |r| r.entry.id) {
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
                    self.as_mut().rust_mut().rows[row] = new[row].clone();
                    let index = self.index(row as i32, 0, &root);
                    self.as_mut().data_changed(&index, &index, &QList::default());
                }
            }
        }
        let count = self.rows.len() as i32;
        self.set_count(count);
    }

    pub fn load_more(mut self: Pin<&mut Self>) {
        if !self.page_active || !self.has_more {
            return;
        }
        let Some(node) = core_host::node() else { return };
        let offset = self.rows.len() as u32;
        let query = self.current_query(offset, PAGE_SIZE);
        let Ok(page) = node.timeline_page(&query) else { return };
        self.as_mut().set_has_more(page.has_more);

        if page.entries.is_empty() {
            return;
        }
        let last_ts = self.rows.last().map(|r| r.entry.timestamp);
        let appended = build_rows(&page.entries, last_ts);
        let start = self.rows.len() as i32;
        let end = start + (appended.len() as i32) - 1;
        let root = QModelIndex::default();
        // SAFETY: appending a contiguous slice at the end of `rows`.
        unsafe {
            self.as_mut().begin_insert_rows(&root, start, end);
            self.as_mut().rust_mut().rows.extend(appended);
            self.as_mut().end_insert_rows();
        }
        let count = self.rows.len() as i32;
        self.set_count(count);
    }

    pub fn open_entry(&self, entry_id: &QString) {
        if let Some(row) = self.find_row(entry_id) {
            open(&row.entry, &row.primary_path);
        }
    }

    pub fn reveal_entry(&self, entry_id: &QString) {
        if let Some(row) = self.find_row(entry_id) {
            reveal(&row.primary_path);
        }
    }

    pub fn copy_entry(&self, entry_id: &QString) {
        let Some(row) = self.find_row(entry_id) else { return };
        match row.entry.kind {
            TimelineKind::Clip => {
                if let Some(clip_id) = row.entry.ref_id.as_deref() {
                    crate::clipboard::copy_history_item(clip_id);
                }
            }
            TimelineKind::Link => {
                let url = if row.entry.target.is_empty() { &row.entry.title } else { &row.entry.target };
                match crate::platform::clipboard::write(url) {
                    Ok(()) => show_message(tr!("Timeline", "Copied link to clipboard.")),
                    Err(e) => show_message(e),
                }
            }
            TimelineKind::Photo | TimelineKind::File => copy_image(Path::new(&row.primary_path)),
            TimelineKind::Message => match crate::platform::clipboard::write(&row.entry.detail) {
                Ok(()) => show_message(tr!("Timeline", "Copied to clipboard.")),
                Err(e) => show_message(e),
            },
            _ => {}
        }
    }

    pub fn send_again(&self, entry_id: &QString, device: &QString) {
        let Some(row) = self.find_row(entry_id) else { return };
        let target_device = resolve_target_device(device, Some(row.entry.device_id));
        let Some(target_device) = target_device else {
            return show_message(tr!("Timeline", "No phone is paired yet."));
        };
        let (device_name, is_online) = core_host::host().hub.read(|s| {
            let name = s.name_of(&target_device).unwrap_or_else(|| tr!("App", "your phone"));
            let online = s.device(&target_device).is_some_and(|d| matches!(d.link, LinkState::Online { .. }));
            (name, online)
        });

        match row.entry.kind {
            TimelineKind::File | TimelineKind::Photo | TimelineKind::Recording => {
                let paths = existing_paths(&row.entry.target);
                if paths.is_empty() {
                    return show_message(tr!("Timeline", "That file was moved or deleted."));
                }
                crate::transfers::send(target_device, paths);
                if is_online {
                    show_message(tr!("Timeline", "Sending to %1…", device_name));
                }
            }
            TimelineKind::Clip => {
                let Some(clip_id) = row.entry.ref_id.clone() else { return };
                let Some(node) = core_host::node() else { return };
                core_host::spawn(async move {
                    match node.resend_clipboard_history(target_device, &clip_id).await {
                        Ok(()) => {
                            if !crate::bridge::app::show_offline_queued_toast(target_device, None) {
                                show_message(tr!("Timeline", "Sent clip to %1.", device_name));
                            }
                        }
                        Err(Error::NotFound) => {
                            show_message(tr!("Timeline", "That clip is no longer in clipboard history."))
                        }
                        Err(e) => show_message(describe(&e)),
                    }
                });
            }
            TimelineKind::Link => {
                let url = if row.entry.target.is_empty() {
                    row.entry.title.clone()
                } else {
                    row.entry.target.clone()
                };
                if !url.is_empty() {
                    crate::links::send_to(target_device, url);
                }
            }
            TimelineKind::Message => {
                let text = row.entry.detail.clone();
                crate::chat::send(target_device, text, move |failed| {
                    if failed.is_none() {
                        show_message(tr!("Timeline", "Sent note to %1.", device_name));
                    }
                });
            }
            TimelineKind::Session => {}
        }
    }

    pub fn remove_entry(self: Pin<&mut Self>, entry_id: &QString) {
        if let Ok(id) = String::from(entry_id).parse::<i64>() {
            remove(id);
        }
    }

    pub fn clear_all(self: Pin<&mut Self>) {
        if let Some(Err(e)) = core_host::node().map(|node| node.clear_timeline()) {
            tracing::warn!(error = %e, "can't clear the Timeline");
            show_message(tr!("Timeline", "The Timeline couldn't be cleared. Try again."));
        }
    }

    fn find_row(&self, entry_id: &QString) -> Option<&Row> {
        let id = String::from(entry_id).parse::<i64>().ok()?;
        self.rows.iter().find(|r| r.entry.id == id)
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

/// Opens what an entry points at: a file, photo or recording's (first) file
/// at `primary_path`, or a link's page. The Timeline and the chat share it.
pub(super) fn open(entry: &TimelineEntry, primary_path: &str) {
    match entry.kind {
        TimelineKind::File | TimelineKind::Photo | TimelineKind::Recording => {
            if !primary_path.is_empty() {
                let path = Path::new(primary_path);
                if path.exists() {
                    crate::transfers::open(path);
                } else {
                    show_message(tr!("Timeline", "That file was moved or deleted."));
                }
            }
        }
        TimelineKind::Link => {
            let url = if entry.target.is_empty() { &entry.title } else { &entry.target };
            // Entries come from other devices: open web and map links only.
            match crate::links::as_link(url) {
                Some(url) => {
                    if let Err(e) = crate::links::open_here(url) {
                        show_message(e);
                    }
                }
                None => show_message(tr!("Timeline", "That isn't a web link.")),
            }
        }
        TimelineKind::Clip | TimelineKind::Session | TimelineKind::Message => {}
    }
}

/// Copies the picture at `path` to the clipboard. The Timeline and the chat share it.
pub(super) fn copy_image(path: &Path) {
    if !path.exists() {
        return show_message(tr!("Timeline", "That photo was moved or deleted."));
    }
    let mime = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("png") => "image/png",
        _ => "image/jpeg",
    };
    match std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| crate::platform::clipboard::write_image(mime, &bytes))
    {
        Ok(()) => show_message(tr!("Timeline", "Copied to clipboard.")),
        Err(_) => show_message(tr!("Timeline", "The photo couldn't be copied to the clipboard.")),
    }
}

/// Whether the picture at `path` can go to the clipboard (GIFs can't).
pub(super) fn can_copy_image(path: &str) -> bool {
    let ext = Path::new(path).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    matches!(ext.as_deref(), Some("jpg" | "jpeg" | "png" | "webp" | "bmp"))
}

/// What the chat can show of a file in place (#766): "image" for a picture
/// it can draw, "video" for a video, or "" for anything else.
pub(super) fn media_kind(path: &str) -> &'static str {
    let ext = Path::new(path).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp") => "image",
        Some("mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "3gp") => "video",
        _ => "",
    }
}

/// Shows an entry's saved file, folder, photo or recording in File Explorer.
pub(super) fn reveal(primary_path: &str) {
    if !primary_path.is_empty() {
        let path = Path::new(primary_path);
        if path.exists() {
            crate::transfers::show_in_folder(path);
        } else {
            show_message(tr!("Timeline", "That file was moved or deleted."));
        }
    }
}

/// Removes one entry from this PC's timeline (the other device keeps its own).
pub(super) fn remove(id: i64) {
    if let Some(Err(e)) = core_host::node().map(|node| node.delete_timeline_entry(id)) {
        tracing::warn!(error = %e, "can't remove a Timeline entry");
        show_message(tr!("Timeline", "That entry couldn't be removed. Try again."));
    }
}

/// What the chat shows of a file, photo or recording entry (#698): the same
/// name, thumbnail, path and actions as its Timeline row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Attachment {
    pub title: String,
    /// The size in words ("" when it isn't known).
    pub size: String,
    pub thumb_url: String,
    pub primary_path: String,
    pub item_count: u32,
    pub can_open: bool,
    pub can_show_in_folder: bool,
    /// "image" or "video" when it's one file the chat shows in place (#766), else "".
    pub media: &'static str,
    /// The file's own `file:` URL when it's shown in place ("" otherwise).
    pub media_url: String,
}

pub(super) fn attachment(entry: &TimelineEntry) -> Attachment {
    let (title, _, thumb_url, primary_path, item_count, can_open, can_show_in_folder, _, _) =
        describe_entry(entry, &entry.device_name);
    // One file that's on this PC: several open as a set, as before.
    let media = if can_open && item_count == 1 { media_kind(&primary_path) } else { "" };
    let media_url = match media {
        "" => String::new(),
        "image" => crate::icons::picture_url(Path::new(&primary_path)),
        _ => crate::icons::file_url(Path::new(&primary_path)),
    };
    // Named like a picture, but not one: opened like any other file.
    let media = if media_url.is_empty() { "" } else { media };
    Attachment {
        title,
        size: if entry.size_bytes > 0 { format_bytes(entry.size_bytes) } else { String::new() },
        thumb_url,
        primary_path,
        item_count,
        can_open,
        can_show_in_folder,
        media,
        media_url,
    }
}

fn resolve_target_device(requested: &QString, fallback: Option<DeviceId>) -> Option<DeviceId> {
    if let Some(id) = super::parse_device(requested) {
        return Some(id);
    }
    core_host::host().hub.read(|s| {
        // The entry's own device, online or not (it's queued until it's
        // back): sending it to another phone instead would surprise.
        if let Some(id) = fallback.filter(|id| s.devices.iter().any(|d| d.id == *id)) {
            return Some(id);
        }
        s.devices
            .iter()
            .find(|d| matches!(d.link, LinkState::Online { .. }))
            .map(|d| d.id)
            .or_else(|| s.devices.first().map(|d| d.id))
    })
}

fn existing_paths(target: &str) -> Vec<std::path::PathBuf> {
    target
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .filter(|p| p.exists())
        .collect()
}

fn build_rows(entries: &[TimelineEntry], initial_prev_ts: Option<i64>) -> Vec<Row> {
    let device_names: std::collections::HashMap<DeviceId, String> =
        core_host::host().hub.read(|s| s.devices.iter().map(|d| (d.id, d.info.name.clone())).collect());

    let mut rows = Vec::with_capacity(entries.len());
    let mut prev_ts = initial_prev_ts.unwrap_or(0);
    for entry in entries {
        let device_name = device_names
            .get(&entry.device_id)
            .cloned()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| entry.device_name.clone());
        let (title, subtitle, thumb_url, primary_path, item_count, can_open, can_show, can_copy, can_send) =
            describe_entry(entry, &device_name);
        rows.push(Row {
            entry: entry.clone(),
            prev_timestamp: prev_ts,
            device_name,
            title,
            subtitle,
            full_text: if entry.kind == TimelineKind::Message {
                note_full_text(entry)
            } else {
                clip_full_text(entry)
            },
            thumb_url,
            primary_path,
            item_count,
            can_open,
            can_show_in_folder: can_show,
            can_copy,
            can_send_again: can_send,
        });
        prev_ts = entry.timestamp;
    }
    rows
}

/// The entry's own preview, when it holds a picture the app shows.
fn picture_data_url(entry: &TimelineEntry) -> Option<String> {
    let url = entry.image_data_url.as_ref()?;
    let (_, data) = url.split_once(";base64,")?;
    // 16 characters are the 12 bytes a picture is known by.
    let head = data_encoding::BASE64.decode(data.get(..data.len().min(16))?.as_bytes()).ok()?;
    crate::icons::is_picture(&head).then(|| url.clone())
}

fn describe_entry(
    entry: &TimelineEntry,
    device_name: &str,
) -> (String, String, String, String, u32, bool, bool, bool, bool) {
    let dev = if device_name.is_empty() { tr!("Timeline", "device") } else { device_name.to_owned() };
    // Whole phrases, so a language can put the name where it goes.
    let who = match (entry.kind, entry.incoming) {
        (TimelineKind::Link, true) => tr!("Timeline", "Opened from %1", dev),
        (TimelineKind::Link, false) => tr!("Timeline", "Opened on %1", dev),
        (TimelineKind::Photo, _) => tr!("Timeline", "Saved from %1", dev),
        (TimelineKind::Recording, _) => tr!("Timeline", "Recorded on %1", dev),
        (TimelineKind::Session, _) => tr!("Timeline", "With %1", dev),
        (_, true) => tr!("Timeline", "From %1", dev),
        (_, false) => tr!("Timeline", "Sent to %1", dev),
    };

    match entry.kind {
        TimelineKind::File | TimelineKind::Photo | TimelineKind::Recording => {
            let paths = existing_paths(&entry.target);
            let item_count =
                entry.target.lines().map(str::trim).filter(|s| !s.is_empty()).count().max(1) as u32;
            let primary_path = paths
                .first()
                .map(|p| p.to_string_lossy().into_owned())
                .or_else(|| {
                    entry.target.lines().next().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
                })
                .unwrap_or_default();
            let exists = !paths.is_empty();
            let title = if entry.title.is_empty() {
                match entry.kind {
                    TimelineKind::Photo => "Photo".into(),
                    TimelineKind::Recording => tr!("Timeline", "Voice recording"),
                    _ => "File".into(),
                }
            } else {
                entry.title.clone()
            };
            let mut parts = vec![who];
            if entry.size_bytes > 0 {
                parts.push(format_bytes(entry.size_bytes));
            }
            if !entry.detail.is_empty() {
                parts.push(entry.detail.clone());
            }
            let is_image_ext = exists
                && Path::new(&primary_path).extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp")
                });
            let thumb = picture_data_url(entry).unwrap_or_else(|| {
                if is_image_ext {
                    return crate::icons::picture_url(Path::new(&primary_path));
                }
                String::new()
            });
            let is_image_photo = !thumb.is_empty()
                && Path::new(&primary_path).extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp" | "bmp")
                });
            (
                title,
                parts.join(" · "),
                thumb,
                primary_path,
                item_count,
                exists,
                exists,
                is_image_photo,
                exists,
            )
        }
        TimelineKind::Clip => {
            let clip_thumb = entry
                .ref_id
                .as_deref()
                .and_then(crate::clipboard::thumb_for_clip)
                .or_else(|| picture_data_url(entry))
                .unwrap_or_default();
            let available = entry.clip_available;
            let mut raw_detail: Option<String> = None;
            let title = if !entry.title.is_empty() && entry.title != "Image clip" {
                let (friendly, detail) = nectarlink_core::format_clip_display(&entry.title);
                raw_detail = detail;
                friendly
            } else if !clip_thumb.is_empty() || entry.detail == "image" {
                tr!("Timeline", "Copied image")
            } else {
                tr!("Timeline", "Clip (removed from clipboard history)")
            };
            let mut parts = vec![who];
            if entry.size_bytes > 0 {
                parts.push(format_bytes(entry.size_bytes));
            }
            if let Some(detail) = raw_detail {
                parts.push(detail);
            }
            (title, parts.join(" · "), clip_thumb, String::new(), 1, false, false, available, available)
        }
        TimelineKind::Link => {
            let url = if entry.target.is_empty() { entry.title.clone() } else { entry.target.clone() };
            let title = if entry.title.is_empty() { url.clone() } else { entry.title.clone() };
            let mut parts = vec![who];
            if !entry.detail.is_empty() {
                parts.push(entry.detail.clone());
            } else if !url.is_empty() && url != title {
                parts.push(url.clone());
            }
            let lower = url.chars().take(8).collect::<String>().to_ascii_lowercase();
            let valid =
                lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("geo:");
            (title, parts.join(" · "), String::new(), String::new(), 1, valid, false, !url.is_empty(), valid)
        }
        TimelineKind::Message => {
            // The first line; the whole note opens up below it.
            let title = entry.detail.trim().lines().next().unwrap_or_default().to_owned();
            let can = !entry.detail.trim().is_empty();
            (title, who, String::new(), String::new(), 1, false, false, can, can)
        }
        TimelineKind::Session => {
            let title = match entry.session_kind() {
                Some(kind) => crate::i18n::session_title(kind),
                None if entry.title.is_empty() => tr!("Timeline", "Session"),
                None => entry.title.clone(),
            };
            let mut parts = vec![who];
            if !entry.detail.is_empty() {
                parts.push(entry.detail.clone());
            }
            if entry.duration_secs > 0 {
                parts.push(format_duration(entry.duration_secs as u32));
            } else {
                parts.push(tr!("Timeline", "In progress"));
            }
            (title, parts.join(" · "), String::new(), String::new(), 1, false, false, false, false)
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn format_duration(secs: u32) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

/// Compact JSON summary of the latest 4 timeline items for the Home page card.
pub fn preview_json() -> String {
    let Some(node) = core_host::node() else {
        return "[]".into();
    };
    // Home's Timeline card shows up to 8 (#476).
    let Ok(page) = node.timeline_page(&TimelineQuery { limit: 8, ..TimelineQuery::default() }) else {
        return "[]".into();
    };
    let rows = build_rows(&page.entries, None);
    let items: Vec<serde_json::Value> = rows.into_iter().map(preview_item_json).collect();
    serde_json::Value::Array(items).to_string()
}

/// One row of Home's Timeline card, as QML reads it.
fn preview_item_json(r: Row) -> serde_json::Value {
    json!({
        "id": r.entry.id.to_string(),
        "kind": r.entry.kind.as_str(),
        "incoming": r.entry.incoming,
        "deviceName": r.device_name,
        "timestamp": r.entry.timestamp,
        "title": r.title,
        "subtitle": r.subtitle,
        "thumbUrl": r.thumb_url,
    })
}

/// The most of a clip's text the Timeline shows when a row is opened up.
const FULL_TEXT_MAX: usize = 20_000;

/// A text clip's whole text when its row's title shows only part of it (a
/// first line, the first words or a link's domain), so the row can open up
/// to show the rest (#442). Empty otherwise.
fn clip_full_text(entry: &TimelineEntry) -> String {
    if entry.kind != TimelineKind::Clip || entry.title == "Image clip" {
        return String::new();
    }
    let text = entry.title.trim();
    if text.is_empty() {
        return String::new();
    }
    let (shown, _) = nectarlink_core::format_clip_display(text);
    if !text.contains('\n') && shown == text {
        return String::new();
    }
    match text.char_indices().nth(FULL_TEXT_MAX) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// How much of a note's first line its row shows before it offers the rest.
const NOTE_TITLE_CHARS: usize = 80;

/// A chat note's whole text when its row's title (the first line) shows
/// only part of it. Empty otherwise.
fn note_full_text(entry: &TimelineEntry) -> String {
    let text = entry.detail.trim();
    if !text.contains('\n') && text.chars().count() <= NOTE_TITLE_CHARS {
        return String::new();
    }
    match text.char_indices().nth(FULL_TEXT_MAX) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_changes_need_only_one_refresh_on_return() {
        let mut model = TimelineModelRust::default();
        for _ in 0..10 {
            assert!(!model.take_refresh());
        }
        model.page_active = true;
        assert!(model.refresh_pending && model.take_refresh());
        assert!(!model.refresh_pending);
    }

    #[test]
    fn notes_show_their_first_line_and_offer_the_rest() {
        let note = |text: &str| TimelineEntry {
            detail: text.into(),
            ref_id: Some("chat:a".into()),
            ..sample_entry(TimelineKind::Message, String::new())
        };
        let (title, subtitle, _, _, _, can_open, can_show, can_copy, can_send) =
            describe_entry(&note("milk\neggs"), "Pixel");
        assert_eq!((title.as_str(), subtitle.as_str()), ("milk", "From Pixel"));
        assert!(!can_open && !can_show && can_copy && can_send);
        assert_eq!(note_full_text(&note("milk\neggs")), "milk\neggs");
        assert_eq!(note_full_text(&note("milk")), "");
        let long = "word ".repeat(20);
        assert_eq!(note_full_text(&note(&long)), long.trim());
    }

    fn sample_entry(kind: TimelineKind, target: String) -> TimelineEntry {
        TimelineEntry {
            id: 1,
            kind,
            device_id: DeviceId([1; 32]),
            device_name: "Pixel".into(),
            incoming: true,
            timestamp: 1_700_000_000,
            title: "sample".into(),
            detail: String::new(),
            target,
            size_bytes: 1024,
            duration_secs: 0,
            ref_id: None,
            clip_available: false,
            image_data_url: None,
        }
    }

    #[test]
    fn clip_rows_offer_their_whole_text_only_when_the_title_shows_part_of_it() {
        let clip = |title: &str| TimelineEntry {
            title: title.into(),
            ..sample_entry(TimelineKind::Clip, String::new())
        };
        assert_eq!(clip_full_text(&clip("Replace")), "");
        assert_eq!(clip_full_text(&clip("Replace\nwith this line")), "Replace\nwith this line");
        let long = "word ".repeat(20);
        assert_eq!(clip_full_text(&clip(&long)), long.trim());
        assert_eq!(clip_full_text(&clip("Image clip")), "");
        assert_eq!(clip_full_text(&clip("  ")), "");
        let note = TimelineEntry { title: "a\nb".into(), ..sample_entry(TimelineKind::Link, String::new()) };
        assert_eq!(clip_full_text(&note), "");
        let huge = "é".repeat(FULL_TEXT_MAX + 5);
        assert_eq!(clip_full_text(&clip(&huge)).chars().count(), FULL_TEXT_MAX + 1);
    }

    #[test]
    fn a_copied_image_shows_only_when_it_is_a_picture() {
        let shown = |mime: &str, bytes: &[u8]| {
            let url = format!("data:{mime};base64,{}", data_encoding::BASE64.encode(bytes));
            let clip = TimelineEntry {
                image_data_url: Some(url.clone()),
                ..sample_entry(TimelineKind::Clip, String::new())
            };
            picture_data_url(&clip) == Some(url)
        };
        assert!(shown("image/png", b"\x89PNG\r\n\x1a\n and the rest of it"));
        assert!(shown("image/webp", b"RIFF\x10\0\0\0WEBPVP8 "));
        assert!(!shown("image/jpeg", b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"));
        assert!(!shown("image/jpeg", b""));
    }

    #[test]
    fn describe_entry_resolves_thumbnails_and_copyability_for_image_files() {
        let dir = tempfile::tempdir().unwrap();
        let png_path = dir.path().join("screenshot.png");
        let webp_path = dir.path().join("photo.webp");
        let bmp_path = dir.path().join("bitmap.bmp");
        let gif_path = dir.path().join("anim.gif");
        let svg_path = dir.path().join("vector.svg");
        let named_jpg_path = dir.path().join("vector.jpg");
        let pdf_path = dir.path().join("doc.pdf");
        std::fs::write(&png_path, b"\x89PNG\r\n\x1a\n").unwrap();
        std::fs::write(&webp_path, b"RIFF\x04\0\0\0WEBP").unwrap();
        std::fs::write(&bmp_path, b"BM\x36\0").unwrap();
        std::fs::write(&gif_path, b"GIF89a").unwrap();
        std::fs::write(&svg_path, b"<svg/>").unwrap();
        std::fs::write(&named_jpg_path, b"<svg/>").unwrap();
        std::fs::write(&pdf_path, b"pdf").unwrap();

        // 1. TimelineKind::File with an existing .png, .webp, or .bmp resolves a file:// thumbnail URL and can_copy = true.
        let (_, _, png_thumb, _, _, can_open, _, can_copy_png, _) = describe_entry(
            &sample_entry(TimelineKind::File, png_path.to_string_lossy().into_owned()),
            "Pixel",
        );
        assert!(can_open);
        assert!(png_thumb.starts_with("file:///"), "expected file:// thumb URL, got {png_thumb}");
        assert!(can_copy_png);

        let (_, _, webp_thumb, _, _, _, _, can_copy_webp, _) = describe_entry(
            &sample_entry(TimelineKind::File, webp_path.to_string_lossy().into_owned()),
            "Pixel",
        );
        assert!(webp_thumb.starts_with("file:///"), "expected file:// thumb URL for WebP, got {webp_thumb}");
        assert!(can_copy_webp);

        let (_, _, bmp_thumb, _, _, _, _, can_copy_bmp, _) = describe_entry(
            &sample_entry(TimelineKind::File, bmp_path.to_string_lossy().into_owned()),
            "Pixel",
        );
        assert!(bmp_thumb.starts_with("file:///"), "expected file:// thumb URL for BMP, got {bmp_thumb}");
        assert!(can_copy_bmp);

        // 2. TimelineKind::File with an existing .gif resolves a file:// thumbnail URL, but can_copy = false.
        let (_, _, gif_thumb, _, _, _, _, can_copy_gif, _) = describe_entry(
            &sample_entry(TimelineKind::File, gif_path.to_string_lossy().into_owned()),
            "Pixel",
        );
        assert!(gif_thumb.starts_with("file:///"), "expected file:// thumb URL for GIF, got {gif_thumb}");
        assert!(!can_copy_gif);

        // An SVG shows as a file, whatever it's called, and still opens.
        for path in [&svg_path, &named_jpg_path] {
            let entry = sample_entry(TimelineKind::File, path.to_string_lossy().into_owned());
            let (_, _, thumb, _, _, can_open, _, _, _) = describe_entry(&entry, "Pixel");
            assert_eq!(thumb, "", "{}", path.display());
            assert!(can_open);
            let shown = attachment(&entry);
            assert_eq!((shown.media, shown.media_url.as_str()), ("", ""));
        }

        // 3. Non-image files do not get an image thumbnail URL.
        let (_, _, pdf_thumb, _, _, _, _, can_copy_pdf, _) = describe_entry(
            &sample_entry(TimelineKind::File, pdf_path.to_string_lossy().into_owned()),
            "Pixel",
        );
        assert!(pdf_thumb.is_empty());
        assert!(!can_copy_pdf);
    }

    // What Home's Timeline card reads from ClipboardOverlays.timelinePreview:
    // field names, types and kind names stay put.
    #[test]
    fn preview_rows_keep_the_shape_qml_reads() {
        let row = Row {
            entry: TimelineEntry { id: 42, ..sample_entry(TimelineKind::File, String::new()) },
            prev_timestamp: 0,
            device_name: "Pixel 9".into(),
            title: "holiday.jpg".into(),
            subtitle: "From Pixel 9".into(),
            full_text: String::new(),
            thumb_url: "file:///C:/holiday.jpg".into(),
            primary_path: String::new(),
            item_count: 1,
            can_open: true,
            can_show_in_folder: true,
            can_copy: true,
            can_send_again: true,
        };
        assert_eq!(
            preview_item_json(row),
            json!({
                "id": "42",
                "kind": "file",
                "incoming": true,
                "deviceName": "Pixel 9",
                "timestamp": 1_700_000_000,
                "title": "holiday.jpg",
                "subtitle": "From Pixel 9",
                "thumbUrl": "file:///C:/holiday.jpg",
            })
        );
        let kinds = [
            TimelineKind::File,
            TimelineKind::Clip,
            TimelineKind::Link,
            TimelineKind::Photo,
            TimelineKind::Recording,
            TimelineKind::Session,
            TimelineKind::Message,
        ]
        .map(TimelineKind::as_str);
        assert_eq!(kinds, ["file", "clip", "link", "photo", "recording", "session", "message"]);
    }

    #[test]
    fn preview_is_an_empty_list_without_a_node() {
        assert_eq!(preview_json(), "[]");
    }

    /// build_rows without the hub: each entry's own device name.
    fn rows_of(entries: &[TimelineEntry]) -> Vec<Row> {
        let mut prev_ts = 0;
        entries
            .iter()
            .map(|entry| {
                let device_name = entry.device_name.clone();
                let (
                    title,
                    subtitle,
                    thumb_url,
                    primary_path,
                    item_count,
                    can_open,
                    can_show,
                    can_copy,
                    can_send,
                ) = describe_entry(entry, &device_name);
                let row = Row {
                    entry: entry.clone(),
                    prev_timestamp: prev_ts,
                    device_name,
                    title,
                    subtitle,
                    full_text: if entry.kind == TimelineKind::Message {
                        note_full_text(entry)
                    } else {
                        clip_full_text(entry)
                    },
                    thumb_url,
                    primary_path,
                    item_count,
                    can_open,
                    can_show_in_folder: can_show,
                    can_copy,
                    can_send_again: can_send,
                };
                prev_ts = entry.timestamp;
                row
            })
            .collect()
    }

    /// H5 measurement for timelinePreview: what ClipboardOverlays' refresh of
    /// Home's Timeline card costs on the UI thread. It runs on every
    /// clipboard, timeline, devices, status and capabilities change, and
    /// preview_json reads the latest 8 entries, describes each, makes the
    /// JSON (an image clip's preview as a data URL), and the setter's QString
    /// and compare follow; Home parses it only when it differs. The tape is
    /// mostly refreshes where the 8 don't change (a device or status change)
    /// and every 10th a new entry at the top, every 3rd entry an image clip.
    /// The node's SQLite page read isn't timed here (it needs a node).
    ///
    /// cargo test -p nectarlink-desktop --release timeline_preview_update_cost -- --ignored --nocapture
    ///
    /// NECTARLINK_BENCH_UPDATES (default 500), NECTARLINK_BENCH_PREVIEW_KB (32)
    /// and NECTARLINK_BENCH_IMAGE_EVERY (3).
    #[test]
    #[ignore = "a measurement: run it with --ignored --nocapture"]
    fn timeline_preview_update_cost() {
        use crate::bridge::bench::{env_or, spread, timed};

        let updates = env_or("NECTARLINK_BENCH_UPDATES", 500).max(10);
        let preview = format!(
            "data:image/png;base64,iVBORw0KGgoAAAAN{}",
            "A".repeat(env_or("NECTARLINK_BENCH_PREVIEW_KB", 32) << 10)
        );
        let image_every = env_or("NECTARLINK_BENCH_IMAGE_EVERY", 3).max(1);
        let entry = |n: usize| {
            let image = n.is_multiple_of(image_every);
            TimelineEntry {
                id: n as i64,
                title: if image { "Image clip".into() } else { format!("copied text {n}, a link or a note") },
                image_data_url: image.then(|| preview.clone()),
                timestamp: 1_700_000_000 + n as i64,
                clip_available: true,
                ..sample_entry(TimelineKind::Clip, String::new())
            }
        };
        let mut entries: Vec<TimelineEntry> = (0..8).rev().map(entry).collect();
        let mut next = 8;

        let (mut refresh_ns, mut sent, mut bytes) = (Vec::with_capacity(updates), 0usize, 0usize);
        let mut last = QString::default();
        for update in 0..updates {
            if update % 10 == 9 {
                entries.insert(0, entry(next));
                entries.truncate(8);
                next += 1;
            }
            // preview_json after the page read, then the setter's compare.
            let ((json, changed), ns) = timed(|| {
                let items: Vec<serde_json::Value> =
                    rows_of(&entries).into_iter().map(preview_item_json).collect();
                let json = serde_json::Value::Array(items).to_string();
                let q = QString::from(&json);
                let changed = q != last;
                last = q;
                (json, changed)
            });
            refresh_ns.push(ns);
            if changed {
                sent += 1;
                bytes += json.len();
            }
        }
        println!(
            "[PERF] timeline preview: {updates} refreshes of 8 entries, a {}-byte image preview every {image_every}",
            preview.len()
        );
        println!(
            "[PERF] old  refresh: {}; {sent} of {updates} refreshes changed it, {} bytes per change",
            spread(&mut refresh_ns),
            bytes / sent.max(1)
        );
    }
}
