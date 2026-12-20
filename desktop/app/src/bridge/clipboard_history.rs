// SPDX-License-Identifier: GPL-3.0-or-later
//! `ClipboardHistory`: the local clipboard history as a Qt list model,
//! newest first, updated in place (insert, remove, change) so a new clip or
//! a pin sends QML one row instead of the whole history, previews included.

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_QString_QVariant, QHashPair_i32_QByteArray, QList, QModelIndex, QString,
    QVariant,
};
use nectarlink_core::{ClipboardHistoryEntry, ClipboardItemKind};

use super::{Edit, diff};
use crate::state::Changes;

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
        type QList_QVariant = cxx_qt_lib::QList<cxx_qt_lib::QVariant>;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, count)]
        // Clips that aren't pinned: what Clear history would remove.
        #[qproperty(i32, unpinned_count, cxx_name = "unpinnedCount")]
        // Goes up whenever a row changes, moves or comes and goes, for
        // bindings that read the rows through items().
        #[qproperty(i32, revision)]
        type ClipboardHistory = super::ClipboardHistoryRust;
    }

    // Inherited from QAbstractListModel.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(
            self: Pin<&mut ClipboardHistory>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut ClipboardHistory>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(
            self: Pin<&mut ClipboardHistory>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut ClipboardHistory>);
        #[inherit]
        fn index(self: &ClipboardHistory, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut ClipboardHistory>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &ClipboardHistory, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &ClipboardHistory) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &ClipboardHistory, parent: &QModelIndex) -> i32;

        /// Every clip as a plain object with the keys the history JSON had
        /// (`id`, `kind`, `text`, `imageDataUrl`, `deviceName`, `incoming`,
        /// `timestamp`, `pinned`), for QML that filters and groups clips.
        /// Read it with `revision` in the binding so it's read again.
        #[qinvokable]
        fn items(self: &ClipboardHistory) -> QList_QVariant;
    }

    impl cxx_qt::Threading for ClipboardHistory {}
    impl cxx_qt::Initialize for ClipboardHistory {}
}

/// One clip as the model shows it. The text and preview are kept as
/// `QString`s: they're the bulk of a row, so each is converted once and
/// shared with QML from then on instead of on every read.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    id: String,
    kind: &'static str,
    text: QString,
    image_data_url: QString,
    device_name: String,
    incoming: bool,
    timestamp: i64,
    pinned: bool,
}

impl Row {
    /// The row for `entry`, reusing `prev`'s preview when it has one.
    fn new(entry: ClipboardHistoryEntry, image_data_url: String, prev: Option<&Row>) -> Self {
        let image_data_url = match prev {
            Some(old) if same_text(&old.image_data_url, &image_data_url) => old.image_data_url.clone(),
            _ => QString::from(&image_data_url),
        };
        let text = match prev {
            Some(old) if same_text(&old.text, &entry.text) => old.text.clone(),
            _ => QString::from(&entry.text),
        };
        Self {
            id: entry.id,
            kind: match entry.kind {
                ClipboardItemKind::Text => "text",
                ClipboardItemKind::Image => "image",
            },
            text,
            image_data_url,
            device_name: entry.device_name,
            incoming: entry.incoming,
            timestamp: entry.timestamp,
            pinned: entry.pinned,
        }
    }
}

/// Whether `q` holds `s`, compared without converting either.
fn same_text(q: &QString, s: &str) -> bool {
    q.as_slice().iter().copied().eq(s.encode_utf16())
}

/// The rows for the history, reusing previews already converted in `old`.
fn rows_from(items: Vec<(ClipboardHistoryEntry, String)>, old: &[Row]) -> Vec<Row> {
    let by_id: std::collections::HashMap<&str, &Row> = old.iter().map(|r| (r.id.as_str(), r)).collect();
    items
        .into_iter()
        .map(|(entry, url)| {
            let prev = by_id.get(entry.id.as_str()).copied();
            Row::new(entry, url, prev)
        })
        .collect()
}

#[derive(Default)]
pub struct ClipboardHistoryRust {
    count: i32,
    unpinned_count: i32,
    revision: i32,
    rows: Vec<Row>,
}

/// Model roles (Qt::UserRole + n). `clipId` is the JSON's `id`: QML can't
/// declare a property named `id`.
const ROLES: &[&str] =
    &["clipId", "kind", "text", "imageDataUrl", "deviceName", "incoming", "timestamp", "pinned"];
const USER_ROLE: i32 = 0x0100;

/// The keys `items()` gives each clip, in role order.
const ITEM_KEYS: &[&str] =
    &["id", "kind", "text", "imageDataUrl", "deviceName", "incoming", "timestamp", "pinned"];

fn role_id(name: &str) -> i32 {
    ROLES.iter().position(|r| *r == name).map_or(USER_ROLE, |i| USER_ROLE + i as i32)
}

fn role_value(row: &Row, role: &str) -> QVariant {
    match role {
        "clipId" => QVariant::from(&QString::from(&row.id)),
        "kind" => QVariant::from(&QString::from(row.kind)),
        "text" => QVariant::from(&row.text),
        "imageDataUrl" => QVariant::from(&row.image_data_url),
        "deviceName" => QVariant::from(&QString::from(&row.device_name)),
        "incoming" => QVariant::from(&row.incoming),
        // A JS number, as the JSON's was.
        "timestamp" => QVariant::from(&(row.timestamp as f64)),
        "pinned" => QVariant::from(&row.pinned),
        _ => QVariant::default(),
    }
}

/// Only the roles that differ, so pinning a clip doesn't make its preview
/// image binding run again.
fn changed_roles(old: &Row, new: &Row) -> QList<i32> {
    let mut roles = QList::<i32>::default();
    let mut push = |name: &str| roles.append(role_id(name));
    if old.id != new.id {
        push("clipId");
    }
    if old.kind != new.kind {
        push("kind");
    }
    if old.text != new.text {
        push("text");
    }
    if old.image_data_url != new.image_data_url {
        push("imageDataUrl");
    }
    if old.device_name != new.device_name {
        push("deviceName");
    }
    if old.incoming != new.incoming {
        push("incoming");
    }
    if old.timestamp != new.timestamp {
        push("timestamp");
    }
    if old.pinned != new.pinned {
        push("pinned");
    }
    roles
}

impl cxx_qt::Initialize for qobject::ClipboardHistory {
    fn initialize(mut self: Pin<&mut Self>) {
        // The Shelf and Home's clipboard sheet show the history in their
        // first frame.
        self.as_mut().refresh();
        super::subscribe(self.qt_thread(), Changes::CLIPBOARD, Self::refresh);
    }
}

impl qobject::ClipboardHistory {
    fn refresh(mut self: Pin<&mut Self>) {
        let new = rows_from(crate::clipboard::history_items(), &self.rows);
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
        let unpinned = self.rows.iter().filter(|r| !r.pinned).count() as i32;
        self.as_mut().set_unpinned_count(unpinned);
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
}

fn items_of(rows: &[Row]) -> QList<QVariant> {
    let mut list = QList::<QVariant>::default();
    for row in rows {
        let mut item = QHash::<QHashPair_QString_QVariant>::default();
        for (key, role) in ITEM_KEYS.iter().zip(ROLES) {
            item.insert(QString::from(*key), role_value(row, role));
        }
        list.append(QVariant::from(&item));
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    // The Shelf and Home's clipboard sheet show the history in their first
    // frame, as AppController's clipboardHistory, set in its initialize, was:
    // ClipboardHistory loads it as QML makes it, not in a queued refresh.
    #[test]
    fn clipboard_history_starts_with_the_history() {
        let body = crate::bridge::pins::fn_body(
            &crate::bridge::pins::sources(&["src/bridge/clipboard_history.rs"]),
            "impl cxx_qt::Initialize for qobject::ClipboardHistory",
            "initialize",
        );
        let load = body.find("self.as_mut().refresh();").unwrap_or_else(|| panic!("not loaded:\n{body}"));
        let subscribe = body.find("super::subscribe(").unwrap();
        assert!(load < subscribe, "{body}");
    }

    fn entry(id: &str, kind: ClipboardItemKind, text: &str, pinned: bool) -> ClipboardHistoryEntry {
        ClipboardHistoryEntry {
            id: id.into(),
            kind,
            text: text.into(),
            mime: (kind == ClipboardItemKind::Image).then(|| "image/png".into()),
            device_name: "Pixel 9".into(),
            device_id: None,
            incoming: true,
            timestamp: 1_700_000_000,
            pinned,
        }
    }

    /// One clip as QML parsed it from `AppController.clipboardHistory`
    /// before this model (`clipboard::history_item_json`). `items()` must
    /// give QML the same object.
    fn old_json_item(entry: ClipboardHistoryEntry, image_data_url: String) -> serde_json::Value {
        let kind = match entry.kind {
            ClipboardItemKind::Text => "text",
            ClipboardItemKind::Image => "image",
        };
        serde_json::json!({
            "id": entry.id,
            "kind": kind,
            "text": entry.text,
            "imageDataUrl": image_data_url,
            "deviceName": entry.device_name,
            "incoming": entry.incoming,
            "timestamp": entry.timestamp,
            "pinned": entry.pinned,
        })
    }

    /// A row's `items()` object as JSON, read back through its QVariants.
    fn item_json(row: &Row) -> serde_json::Value {
        let mut object = serde_json::Map::new();
        for (key, role) in ITEM_KEYS.iter().zip(ROLES) {
            let value = role_value(row, role);
            // By the stored type: a QVariant converts between most of them.
            let json = match value.type_name() {
                "QString" => serde_json::Value::from(String::from(&value.value_or_default::<QString>())),
                "bool" => serde_json::Value::from(value.value_or_default::<bool>()),
                "double" => serde_json::Value::from(value.value_or_default::<f64>() as i64),
                other => panic!("{key}: a QVariant of {other}"),
            };
            object.insert((*key).to_owned(), json);
        }
        serde_json::Value::Object(object)
    }

    // The Shelf reads items() where it parsed the history JSON: the same
    // keys with the same values, so its filters and groups don't change.
    #[test]
    fn items_match_the_history_json_qml_parsed() {
        let cases = [
            (entry("c1", ClipboardItemKind::Text, "hello", true), String::new()),
            (entry("c2", ClipboardItemKind::Image, "", false), "data:image/png;base64,AAAA".to_owned()),
            (entry("c3", ClipboardItemKind::Text, "ünïcødé ✓ \"quoted\"\n", false), String::new()),
        ];
        for (e, url) in cases {
            let row = Row::new(e.clone(), url.clone(), None);
            assert_eq!(item_json(&row), old_json_item(e, url));
        }
        assert_eq!(ITEM_KEYS.len(), ROLES.len());
    }

    #[test]
    fn a_made_preview_is_reused_and_a_new_one_shows() {
        let image = entry("c2", ClipboardItemKind::Image, "", false);
        let waiting = Row::new(image.clone(), String::new(), None);
        assert!(waiting.image_data_url.is_empty());
        // The preview arrives: the row changes, in that role only.
        let made = Row::new(image.clone(), "data:image/png;base64,AAAA".into(), Some(&waiting));
        assert_eq!(String::from(&made.image_data_url), "data:image/png;base64,AAAA");
        let roles = changed_roles(&waiting, &made);
        assert_eq!(roles.len(), 1);
        assert_eq!(roles.get(0), Some(&role_id("imageDataUrl")));
        // Pinned later: the same preview, only the pin changes.
        let mut pinned = image;
        pinned.pinned = true;
        let again = Row::new(pinned, "data:image/png;base64,AAAA".into(), Some(&made));
        let roles = changed_roles(&made, &again);
        assert_eq!(roles.len(), 1);
        assert_eq!(roles.get(0), Some(&role_id("pinned")));
    }

    /// Applies the edits the way `refresh` does.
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

    /// A small deterministic generator, so a failing tape can be replayed.
    struct Lcg(u64);
    impl Lcg {
        fn below(&mut self, n: usize) -> usize {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 33) as usize) % n.max(1)
        }
    }

    // Random event tapes (new clips, deletes, pins, moves to the top, text
    // edits, previews arriving) land the model exactly on the new history,
    // never by a reset, and a single pin is a single row change.
    #[test]
    fn random_history_tapes_land_on_the_new_rows() {
        for seed in 0..200u64 {
            let mut rng = Lcg(seed);
            let mut history: Vec<(ClipboardHistoryEntry, String)> = Vec::new();
            let mut rows: Vec<Row> = Vec::new();
            let mut next_id = 0;
            for _ in 0..60 {
                match rng.below(6) {
                    0 | 1 => {
                        next_id += 1;
                        let kind = if rng.below(2) == 0 {
                            ClipboardItemKind::Text
                        } else {
                            ClipboardItemKind::Image
                        };
                        history.insert(
                            0,
                            (
                                entry(&format!("c{next_id}"), kind, &format!("t{next_id}"), false),
                                String::new(),
                            ),
                        );
                        history.truncate(50);
                    }
                    2 if !history.is_empty() => {
                        let at = rng.below(history.len());
                        history.remove(at);
                    }
                    3 if !history.is_empty() => {
                        let at = rng.below(history.len());
                        history[at].0.pinned = !history[at].0.pinned;
                    }
                    4 if !history.is_empty() => {
                        let at = rng.below(history.len());
                        let item = history.remove(at);
                        history.insert(0, item);
                    }
                    5 if !history.is_empty() => {
                        let at = rng.below(history.len());
                        if history[at].0.kind == ClipboardItemKind::Image {
                            history[at].1 = format!("data:image/png;base64,{at}");
                        } else {
                            history[at].0.text.push('!');
                        }
                    }
                    _ => {}
                }
                let new = rows_from(history.clone(), &rows);
                let (applied, edits) = apply(&rows, &new);
                assert_eq!(applied, new, "seed {seed}");
                assert!(edits.len() <= rows.len() + new.len(), "seed {seed}: more edits than rows");
                rows = applied;
            }
        }
        // One pin: one change, nothing else.
        let history: Vec<_> = (0..50)
            .map(|i| (entry(&format!("c{i}"), ClipboardItemKind::Text, "x", false), String::new()))
            .collect();
        let rows = rows_from(history.clone(), &[]);
        let mut pinned = history;
        pinned[7].0.pinned = true;
        let (_, edits) = apply(&rows, &rows_from(pinned, &rows));
        assert_eq!(edits, [Edit::Change(7)]);
    }

    fn env_or(name: &str, default: usize) -> usize {
        std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
    }

    /// Median, min and max of `samples` in microseconds, for printing.
    fn spread(samples: &mut [u128]) -> String {
        samples.sort_unstable();
        let (min, max) = (samples[0], samples[samples.len() - 1]);
        format!("median {} us, range {min}-{max} us", samples[samples.len() / 2])
    }

    /// The bytes of one row QML is sent: its strings and a few numbers.
    fn row_bytes(row: &Row) -> usize {
        row.id.len()
            + row.kind.len()
            + row.device_name.len()
            + 2 * row.text.len() as usize
            + 2 * row.image_data_url.len() as usize
            + 16
    }

    /// H5 measurement for S-MODELS-PILOT: what one clipboard change costs the
    /// UI thread on the bridge side, the old way (the whole history as JSON,
    /// converted to a QString and compared by the property's setter) and
    /// through this model (rows, diff, the edits applied), plus the Shelf's
    /// items() read. The tape alternates a new clip at the top (the oldest
    /// one dropped) with pinning or unpinning a clip. QML's JSON.parse half
    /// is in tests/qml/bench/bench_clipboard_history.qml.
    ///
    /// cargo test -p nectarlink-desktop --release clipboard_history_update_cost -- --ignored --nocapture
    ///
    /// NECTARLINK_BENCH_CLIPS (default 500; the core keeps 50 unpinned clips,
    /// so 50 is the everyday size), NECTARLINK_BENCH_UPDATES (200),
    /// NECTARLINK_BENCH_PREVIEW_KB (32, one 240 px PNG preview as base64) and
    /// NECTARLINK_BENCH_IMAGE_EVERY (4: every 4th clip is an image).
    #[test]
    #[ignore = "a measurement: run it with --ignored --nocapture"]
    fn clipboard_history_update_cost() {
        let clips = env_or("NECTARLINK_BENCH_CLIPS", 500).max(2);
        let updates = env_or("NECTARLINK_BENCH_UPDATES", 200).max(1);
        let preview =
            format!("data:image/png;base64,{}", "A".repeat(env_or("NECTARLINK_BENCH_PREVIEW_KB", 32) << 10));
        let image_every = env_or("NECTARLINK_BENCH_IMAGE_EVERY", 4).max(1);
        let mut next = 0usize;
        let mut clip = |pinned: bool| {
            next += 1;
            let image = next.is_multiple_of(image_every);
            let kind = if image { ClipboardItemKind::Image } else { ClipboardItemKind::Text };
            let text = if image {
                String::new()
            } else {
                format!("clip {next}: some copied text, a link or a note")
            };
            (
                entry(&format!("c{next}"), kind, &text, pinned),
                if image { preview.clone() } else { String::new() },
            )
        };
        let mut history: Vec<_> = (0..clips).map(|_| clip(false)).collect();
        let mut rng = Lcg(7);

        let mut old_us = Vec::with_capacity(updates);
        let mut new_us = Vec::with_capacity(updates);
        let mut items_us = Vec::with_capacity(updates);
        let (mut old_bytes, mut new_bytes, mut edit_count) = (0usize, 0usize, 0usize);
        let mut old_q = QString::default();
        let mut rows = rows_from(history.clone(), &[]);
        for update in 0..updates {
            if update % 2 == 0 {
                history.insert(0, clip(false));
                history.truncate(clips);
            } else {
                let at = rng.below(history.len());
                history[at].0.pinned = !history[at].0.pinned;
            }

            // Old: AppController's CLIPBOARD refresh.
            let input = history.clone();
            let start = std::time::Instant::now();
            let json =
                serde_json::Value::Array(input.into_iter().map(|(e, url)| old_json_item(e, url)).collect())
                    .to_string();
            let q = QString::from(&json);
            let unchanged = q == old_q;
            old_q = q;
            old_us.push(start.elapsed().as_micros());
            assert!(!unchanged);
            old_bytes += json.len();

            // New: ClipboardHistory::refresh, without the Qt signals.
            let input = history.clone();
            let start = std::time::Instant::now();
            let new = rows_from(input, &rows);
            let edits = diff(&rows, &new, |r| r.id.clone());
            for edit in &edits {
                match *edit {
                    Edit::Remove(r) => {
                        rows.remove(r);
                    }
                    Edit::Insert(r) => rows.insert(r, new[r].clone()),
                    Edit::Change(r) => {
                        let _roles = changed_roles(&rows[r], &new[r]);
                        rows[r] = new[r].clone();
                    }
                }
            }
            new_us.push(start.elapsed().as_micros());
            for edit in &edits {
                if let Edit::Insert(r) | Edit::Change(r) = *edit {
                    new_bytes += row_bytes(&rows[r]);
                }
            }
            edit_count += edits.len();
            assert_eq!(rows, new);

            // The Shelf, while it's open, reads every clip again.
            let start = std::time::Instant::now();
            let list = items_of(&rows);
            items_us.push(start.elapsed().as_micros());
            assert_eq!(list.len() as usize, rows.len());
        }
        println!(
            "[PERF] clipboard history: {clips} clips, {updates} updates, {}-byte previews",
            preview.len()
        );
        println!(
            "[PERF] old  JSON property: {}; {} bytes per update",
            spread(&mut old_us),
            old_bytes / updates
        );
        println!(
            "[PERF] new  model refresh: {}; {} bytes and {:.1} row edits per update",
            spread(&mut new_us),
            new_bytes / updates,
            edit_count as f64 / updates as f64
        );
        println!("[PERF] new  Shelf items(): {}", spread(&mut items_us));
    }
}
