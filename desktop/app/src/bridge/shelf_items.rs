// SPDX-License-Identifier: GPL-3.0-or-later
//! `ShelfItems`: what the slide-out Shelf shows beside the clipboard history
//! (the device it sends to, the paired devices, the latest photo and
//! screenshot, the current clip and the recent received files), while it's
//! open. Each part is a property of its own that changes only when the part
//! does, and the received files are a list model updated row by row: a file
//! arriving doesn't send QML the clip's preview again, and a device going
//! offline doesn't make the files' rows again.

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
        // The recent received files: the model's rows.
        #[qproperty(i32, count)]
        // Goes up whenever a file row changes, moves or comes and goes, for
        // bindings that read the files through items().
        #[qproperty(i32, revision)]
        #[qproperty(bool, has_device, cxx_name = "hasDevice")]
        #[qproperty(QString, device_id, cxx_name = "deviceId")]
        #[qproperty(QString, device_name, cxx_name = "deviceName")]
        #[qproperty(bool, device_is_pc, cxx_name = "deviceIsPc")]
        #[qproperty(bool, online)]
        // The paired devices: `[{ id, name, isPc, online, canClip }]`, online first.
        #[qproperty(QList_QVariant, devices)]
        // `{ id, name, date, thumbUrl, localPath }`, or undefined.
        #[qproperty(QVariant, latest_photo, cxx_name = "latestPhoto")]
        #[qproperty(QVariant, latest_screenshot, cxx_name = "latestScreenshot")]
        // `{ id, kind, text, imageDataUrl, deviceName, localPath }`, or undefined.
        #[qproperty(QVariant, current_clip, cxx_name = "currentClip")]
        type ShelfItems = super::ShelfItemsRust;
    }

    // Inherited from QAbstractListModel.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(self: Pin<&mut ShelfItems>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut ShelfItems>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(self: Pin<&mut ShelfItems>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut ShelfItems>);
        #[inherit]
        fn index(self: &ShelfItems, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut ShelfItems>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &ShelfItems, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &ShelfItems) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &ShelfItems, parent: &QModelIndex) -> i32;

        /// Every received file as a plain object with the keys the Shelf's
        /// JSON had (`name`, `path`, `size`, `deviceName`), for QML that
        /// filters them. Read it with `revision` in the binding so it's read
        /// again.
        #[qinvokable]
        fn items(self: &ShelfItems) -> QList_QVariant;
    }

    impl cxx_qt::Threading for ShelfItems {}
    impl cxx_qt::Initialize for ShelfItems {}
}

/// A paired device the Shelf can send to.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ShelfDevice {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) is_pc: bool,
    pub(super) online: bool,
    /// It takes clipboard clips (#1297).
    pub(super) can_clip: bool,
}

/// The latest photo or screenshot.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ShelfMedia {
    pub(super) id: String,
    pub(super) name: String,
    /// Seconds or milliseconds, as its source keeps it.
    pub(super) date: i64,
    pub(super) thumb_url: String,
    pub(super) local_path: String,
}

/// What's on the clipboard now.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ShelfClip {
    /// The history clip's id; empty for the live clipboard's text.
    pub(super) id: String,
    pub(super) kind: &'static str,
    pub(super) text: String,
    pub(super) image_data_url: String,
    pub(super) device_name: String,
}

/// A file received from a device.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ShelfFile {
    pub(super) name: String,
    pub(super) path: String,
    pub(super) size: u64,
    pub(super) device_name: String,
}

/// Everything the Shelf shows besides the clipboard history; the default is
/// a closed Shelf's (nothing).
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Shelf {
    pub(super) has_device: bool,
    pub(super) device_id: String,
    pub(super) device_name: String,
    pub(super) device_is_pc: bool,
    pub(super) online: bool,
    pub(super) devices: Vec<ShelfDevice>,
    pub(super) latest_photo: Option<ShelfMedia>,
    pub(super) latest_screenshot: Option<ShelfMedia>,
    pub(super) current_clip: Option<ShelfClip>,
    /// Up to 5, newest first.
    pub(super) recent_files: Vec<ShelfFile>,
}

#[derive(Default)]
pub struct ShelfItemsRust {
    count: i32,
    revision: i32,
    has_device: bool,
    device_id: QString,
    device_name: QString,
    device_is_pc: bool,
    online: bool,
    devices: QList<QVariant>,
    latest_photo: QVariant,
    latest_screenshot: QVariant,
    current_clip: QVariant,
    /// What the properties and rows show; its files are the rows.
    shown: Shelf,
}

/// The ShelfItems' thread handle while QML has it.
static SHELF_ITEMS: OnceLock<Mutex<Option<CxxQtThread<qobject::ShelfItems>>>> = OnceLock::new();
/// A refresh asked for with [`refresh`] is queued and will see later changes.
static SCHEDULED: AtomicBool = AtomicBool::new(false);

/// Shows the Shelf's items again (any thread): what it shows now while it's
/// open, nothing once it has closed. A call while one is queued is covered
/// by that one. Before QML first makes the model (as the Shelf first opens)
/// there's nothing to update; making it shows the items.
pub(super) fn refresh() {
    let Some(qt) = SHELF_ITEMS.get().and_then(|cell| cell.lock().unwrap_or_else(|e| e.into_inner()).clone())
    else {
        return;
    };
    if SCHEDULED.swap(true, Ordering::AcqRel) {
        return;
    }
    let queued = qt.queue(|object| {
        // Cleared first so a change during the refresh queues another.
        SCHEDULED.store(false, Ordering::Release);
        object.refresh();
    });
    if queued.is_err() {
        SCHEDULED.store(false, Ordering::Release);
    }
}

thread_local! {
    /// The ShelfItems QML made, on the Qt thread that made it, from its
    /// initialize until its drop: [`refresh_now`] updates it in place.
    static LIVE: Cell<*mut qobject::ShelfItems> = const { Cell::new(std::ptr::null_mut()) };
    /// The ShelfItems is refreshing on this thread now.
    static REFRESHING: Cell<bool> = const { Cell::new(false) };
}

/// Shows the Shelf's items again at once, for a change the Shelf shows
/// before anything else happens: opening it (shelfOpen makes ShelfWindow,
/// which reads the items in its first frame, and a drop on it reads the
/// device), picking its device, its refresh button. Off the Qt thread,
/// before QML makes the model (making it loads the items), or while it's
/// refreshing, it's [`refresh`]'s queued one.
pub(super) fn refresh_now() {
    let Some(live) = refresh_in_place() else {
        refresh();
        return;
    };
    // SAFETY: LIVE is set only on the thread that made the object, while
    // the object lives, so it points at a live ShelfItems on this thread.
    // No refresh of it is running (REFRESHING), so nothing else holds it
    // mutably here.
    unsafe { Pin::new_unchecked(&mut *live) }.refresh();
}

/// The ShelfItems [`refresh_now`] can refresh in place on this thread: the
/// one QML made here, unless it's refreshing now. `None` queues it instead.
fn refresh_in_place() -> Option<*mut qobject::ShelfItems> {
    let live = LIVE.with(Cell::get);
    (!live.is_null() && !REFRESHING.with(Cell::get)).then_some(live)
}

impl cxx_qt::Initialize for qobject::ShelfItems {
    fn initialize(mut self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        *SHELF_ITEMS.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner()) = Some(qt.clone());
        // SAFETY: only the address is kept, for refresh_now; the object
        // isn't moved out of.
        let live: *mut qobject::ShelfItems = unsafe { self.as_mut().get_unchecked_mut() };
        LIVE.with(|cell| cell.set(live));
        // QML makes the model as the Shelf first opens, when ShelfWindow
        // reads it: its first frame shows the items.
        self.as_mut().refresh();
        // One subscription for all of these, so a burst of them lists the
        // Downloads folder once.
        super::subscribe(
            qt.clone(),
            Changes::CLIPBOARD
                | Changes::TIMELINE
                | Changes::DEVICES
                | Changes::STATUS
                | Changes::CAPABILITIES
                | Changes::PHOTOS,
            Self::refresh,
        );
        // Progress comes about five times a second per transfer, and each
        // refresh lists the Downloads folder, so only a change the Shelf
        // shows refreshes it.
        super::subscribe(qt, Changes::TRANSFERS, |object| {
            if super::clipboard_overlays::is_shelf_open()
                && super::clipboard_overlays::shelf_transfers_changed()
            {
                object.refresh();
            }
        });
    }
}

impl Drop for ShelfItemsRust {
    fn drop(&mut self) {
        if let Some(cell) = SHELF_ITEMS.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        let _ = LIVE.try_with(|cell| cell.set(std::ptr::null_mut()));
    }
}

/// Model roles (Qt::UserRole + n), the keys of the JSON's `recentFiles`.
const ROLES: &[&str] = &["name", "path", "size", "deviceName"];
const USER_ROLE: i32 = 0x0100;

fn role_id(name: &str) -> i32 {
    ROLES.iter().position(|r| *r == name).map_or(USER_ROLE, |i| USER_ROLE + i as i32)
}

fn text(s: &str) -> QVariant {
    QVariant::from(&QString::from(s))
}

/// A JS number, as the JSON's numbers were.
fn number(n: f64) -> QVariant {
    QVariant::from(&n)
}

fn flag(b: bool) -> QVariant {
    QVariant::from(&b)
}

/// A plain object for QML from its keys and values.
fn object<const N: usize>(pairs: [(&str, QVariant); N]) -> QVariant {
    let mut item = QHash::<QHashPair_QString_QVariant>::default();
    for (key, value) in pairs {
        item.insert(QString::from(key), value);
    }
    QVariant::from(&item)
}

fn file_role(file: &ShelfFile, role: &str) -> QVariant {
    match role {
        "name" => text(&file.name),
        "path" => text(&file.path),
        "size" => number(file.size as f64),
        "deviceName" => text(&file.device_name),
        _ => QVariant::default(),
    }
}

/// Only the roles that differ, so a file's new size doesn't run its other
/// bindings again.
fn changed_roles(old: &ShelfFile, new: &ShelfFile) -> QList<i32> {
    let mut roles = QList::<i32>::default();
    for (differs, name) in [
        (old.name != new.name, "name"),
        (old.path != new.path, "path"),
        (old.size != new.size, "size"),
        (old.device_name != new.device_name, "deviceName"),
    ] {
        if differs {
            roles.append(role_id(name));
        }
    }
    roles
}

fn devices_list(devices: &[ShelfDevice]) -> QList<QVariant> {
    let mut list = QList::<QVariant>::default();
    for d in devices {
        list.append(object([
            ("id", text(&d.id)),
            ("name", text(&d.name)),
            ("isPc", flag(d.is_pc)),
            ("online", flag(d.online)),
            ("canClip", flag(d.can_clip)),
        ]));
    }
    list
}

/// The latest photo or screenshot, or undefined for QML.
fn media_value(media: Option<&ShelfMedia>) -> QVariant {
    media.map_or_else(QVariant::default, |m| {
        object([
            ("id", text(&m.id)),
            ("name", text(&m.name)),
            ("date", number(m.date as f64)),
            ("thumbUrl", text(&m.thumb_url)),
            ("localPath", text(&m.local_path)),
        ])
    })
}

/// The current clip, or undefined for QML.
fn clip_value(clip: Option<&ShelfClip>) -> QVariant {
    clip.map_or_else(QVariant::default, |c| {
        object([
            ("id", text(&c.id)),
            ("kind", text(c.kind)),
            ("text", text(&c.text)),
            ("imageDataUrl", text(&c.image_data_url)),
            ("deviceName", text(&c.device_name)),
            ("localPath", text("")),
        ])
    })
}

fn items_of(files: &[ShelfFile]) -> QList<QVariant> {
    let mut list = QList::<QVariant>::default();
    for file in files {
        let mut item = QHash::<QHashPair_QString_QVariant>::default();
        for role in ROLES {
            item.insert(QString::from(*role), file_role(file, role));
        }
        list.append(QVariant::from(&item));
    }
    list
}

impl qobject::ShelfItems {
    /// What the Shelf shows now while it's open, else nothing.
    fn refresh(self: Pin<&mut Self>) {
        let shelf = if super::clipboard_overlays::is_shelf_open() {
            super::clipboard_overlays::compute_shelf_items(super::app::current_device())
        } else {
            Shelf::default()
        };
        // QML may react to a change it shows by asking for a refresh_now:
        // that one is queued, not run inside this one.
        let outer = REFRESHING.with(|r| r.replace(true));
        self.apply(shelf);
        REFRESHING.with(|r| r.set(outer));
    }

    /// Shows `new`, changing only the parts that differ from what's shown.
    fn apply(mut self: Pin<&mut Self>, mut new: Shelf) {
        self.as_mut().set_has_device(new.has_device);
        self.as_mut().set_device_id(QString::from(&new.device_id));
        self.as_mut().set_device_name(QString::from(&new.device_name));
        self.as_mut().set_device_is_pc(new.device_is_pc);
        self.as_mut().set_online(new.online);
        if self.shown.devices != new.devices {
            self.as_mut().set_devices(devices_list(&new.devices));
        }
        if self.shown.latest_photo != new.latest_photo {
            self.as_mut().set_latest_photo(media_value(new.latest_photo.as_ref()));
        }
        if self.shown.latest_screenshot != new.latest_screenshot {
            self.as_mut().set_latest_screenshot(media_value(new.latest_screenshot.as_ref()));
        }
        if self.shown.current_clip != new.current_clip {
            self.as_mut().set_current_clip(clip_value(new.current_clip.as_ref()));
        }
        let files = std::mem::take(&mut new.recent_files);
        self.as_mut().apply_files(&files);
        // The rows are the files now; keep the rest to compare with next time.
        new.recent_files = files;
        self.as_mut().rust_mut().shown = new;
    }

    /// The received files' rows as single inserts, removes and changes,
    /// never a reset.
    fn apply_files(mut self: Pin<&mut Self>, new: &[ShelfFile]) {
        let root = QModelIndex::default();
        let edits = diff(&self.shown.recent_files, new, |f| f.path.clone());
        let changed = !edits.is_empty();
        for edit in edits {
            match edit {
                Edit::Remove(row) => {
                    let r = row as i32;
                    // SAFETY: row exists; begin/end are balanced.
                    unsafe {
                        self.as_mut().begin_remove_rows(&root, r, r);
                        self.as_mut().rust_mut().shown.recent_files.remove(row);
                        self.as_mut().end_remove_rows();
                    }
                }
                Edit::Insert(row) => {
                    let r = row as i32;
                    // SAFETY: row <= len; begin/end are balanced.
                    unsafe {
                        self.as_mut().begin_insert_rows(&root, r, r);
                        self.as_mut().rust_mut().shown.recent_files.insert(row, new[row].clone());
                        self.as_mut().end_insert_rows();
                    }
                }
                Edit::Change(row) => {
                    let roles = changed_roles(&self.shown.recent_files[row], &new[row]);
                    self.as_mut().rust_mut().shown.recent_files[row] = new[row].clone();
                    let index = self.index(row as i32, 0, &root);
                    self.as_mut().data_changed(&index, &index, &roles);
                }
            }
        }
        let count = self.shown.recent_files.len() as i32;
        self.as_mut().set_count(count);
        if changed {
            let revision = self.revision().wrapping_add(1).max(0);
            self.set_revision(revision);
        }
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let row = usize::try_from(index.row()).ok();
        let role = usize::try_from(role - USER_ROLE).ok().and_then(|r| ROLES.get(r));
        match (row.and_then(|r| self.shown.recent_files.get(r)), role) {
            (Some(file), Some(role)) => file_role(file, role),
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
        self.shown.recent_files.len() as i32
    }

    pub fn items(&self) -> QList<QVariant> {
        items_of(&self.shown.recent_files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::pins::{bridge_members, owned, sorted, sources};

    /// A QML value read back as JSON, by its stored type: what QML would
    /// see of it.
    fn json_of(value: &QVariant) -> serde_json::Value {
        match value.type_name() {
            // Invalid: undefined in QML, where the JSON had null.
            "" => serde_json::Value::Null,
            "QString" => serde_json::Value::from(String::from(&value.value_or_default::<QString>())),
            "bool" => serde_json::Value::from(value.value_or_default::<bool>()),
            "double" => serde_json::Value::from(value.value_or_default::<f64>() as i64),
            other => {
                let hash = value
                    .value::<QHash<QHashPair_QString_QVariant>>()
                    .unwrap_or_else(|| panic!("a QVariant of {other}"));
                serde_json::Value::Object(hash.iter().map(|(k, v)| (String::from(k), json_of(v))).collect())
            }
        }
    }

    fn list_json(list: &QList<QVariant>) -> serde_json::Value {
        serde_json::Value::Array(list.iter().map(json_of).collect())
    }

    fn device(n: usize, online: bool) -> ShelfDevice {
        ShelfDevice {
            id: format!("{n:064}"),
            name: format!("Device {n}"),
            is_pc: n % 2 == 1,
            online,
            can_clip: n % 3 != 2,
        }
    }

    fn file(n: usize) -> ShelfFile {
        ShelfFile {
            name: format!("received {n}.jpg"),
            path: format!("C:\\Users\\someone\\Downloads\\NectarLink\\received {n}.jpg"),
            size: 1_234_567 + n as u64,
            device_name: "Pixel 9".into(),
        }
    }

    fn media(n: usize, shot: bool) -> ShelfMedia {
        ShelfMedia {
            id: (1000 + n).to_string(),
            name: if shot { format!("Screenshot_{n}.png") } else { format!("PXL_{n}.jpg") },
            date: 1_765_000_000_000 + n as i64,
            thumb_url: format!("file:///C:/Users/someone/AppData/Local/NectarLink/thumbs/{n}.jpg"),
            local_path: if shot {
                format!("C:\\Users\\someone\\Pictures\\Screenshot_{n}.png")
            } else {
                String::new()
            },
        }
    }

    fn sample() -> Shelf {
        Shelf {
            has_device: true,
            device_id: "a".repeat(64),
            device_name: "Pixel 9".into(),
            device_is_pc: false,
            online: true,
            devices: vec![device(0, true), device(1, true), device(2, false)],
            latest_photo: Some(media(1, false)),
            latest_screenshot: Some(media(2, true)),
            current_clip: Some(ShelfClip {
                id: "clip-1".into(),
                kind: "image",
                text: "ünïcødé ✓ \"quoted\"\n".into(),
                image_data_url: "data:image/png;base64,AAAA".into(),
                device_name: "Pixel 9".into(),
            }),
            recent_files: (0..5).map(file).collect(),
        }
    }

    // ShelfWindow reads each part where it parsed the shelfItems JSON: the
    // same keys with the same values, so its bindings don't change. A part
    // the JSON had as null is undefined now, which the Shelf's checks treat
    // the same.
    #[test]
    fn parts_match_the_shelf_json_qml_parsed() {
        let empty = Shelf::default();
        for s in [sample(), empty] {
            let old: serde_json::Value = serde_json::from_str(&old_shelf_json(&s)).unwrap();
            assert_eq!(old["hasDevice"], s.has_device);
            assert_eq!(old["deviceId"], s.device_id.as_str());
            assert_eq!(old["deviceName"], s.device_name.as_str());
            assert_eq!(old["deviceIsPc"], s.device_is_pc);
            assert_eq!(old["online"], s.online);
            assert_eq!(list_json(&devices_list(&s.devices)), old["devices"]);
            assert_eq!(json_of(&media_value(s.latest_photo.as_ref())), old["latestPhoto"]);
            assert_eq!(json_of(&media_value(s.latest_screenshot.as_ref())), old["latestScreenshot"]);
            assert_eq!(json_of(&clip_value(s.current_clip.as_ref())), old["currentClip"]);
            assert_eq!(list_json(&items_of(&s.recent_files)), old["recentFiles"]);
        }
        // Every role is a file's key, in items() too.
        assert_eq!(ROLES.to_vec(), ["name", "path", "size", "deviceName"]);
    }

    /// Applies the files' edits the way `apply_files` does.
    fn apply(old: &[ShelfFile], new: &[ShelfFile]) -> (Vec<ShelfFile>, Vec<Edit>) {
        let mut rows = old.to_vec();
        let edits = diff(old, new, |f| f.path.clone());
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

    // Random tapes (a file received, one deleted, one saved again over the
    // old one, the list from scratch) land the rows exactly on the new
    // files, never by a reset; a file's new size is one row change with one
    // role.
    #[test]
    fn random_file_tapes_land_on_the_new_rows() {
        use crate::bridge::bench::Lcg;
        for seed in 0..200u64 {
            let mut rng = Lcg(seed);
            let mut files: Vec<ShelfFile> = Vec::new();
            let mut rows: Vec<ShelfFile> = Vec::new();
            let mut next = 0;
            for _ in 0..60 {
                match rng.below(4) {
                    0 | 1 => {
                        next += 1;
                        files.insert(0, file(next));
                        files.truncate(5);
                    }
                    2 if !files.is_empty() => {
                        let at = rng.below(files.len());
                        files.remove(at);
                    }
                    3 if !files.is_empty() => {
                        let at = rng.below(files.len());
                        files[at].size += 1;
                        let again = files.remove(at);
                        files.insert(rng.below(files.len() + 1), again);
                    }
                    _ => {
                        files.clear();
                        for _ in 0..rng.below(6) {
                            next += 1;
                            files.push(file(next));
                        }
                    }
                }
                let (applied, edits) = apply(&rows, &files);
                assert_eq!(applied, files, "seed {seed}");
                assert!(edits.len() <= rows.len() + files.len(), "seed {seed}: more edits than rows");
                rows = applied;
            }
        }
        let files: Vec<ShelfFile> = (0..5).map(file).collect();
        let mut bigger = files.clone();
        bigger[3].size += 10;
        let (_, edits) = apply(&files, &bigger);
        assert_eq!(edits, [Edit::Change(3)]);
        let roles = changed_roles(&files[3], &bigger[3]);
        assert_eq!(roles.len(), 1);
        assert_eq!(roles.get(0), Some(&role_id("size")));
    }

    // W2-BRIDGE-PIN: what ShelfWindow reads on ShelfItems, as shelfItems'
    // JSON keys were (its roles are pinned with the other list models').
    #[test]
    fn shelf_items_keeps_every_property_and_invokable_qml_reads() {
        let members = bridge_members(&sources(&["src/bridge/shelf_items.rs"]));
        assert_eq!(
            sorted(members.properties),
            sorted(owned(&[
                "count: i32",
                "revision: i32",
                "hasDevice: bool",
                "deviceId: QString",
                "deviceName: QString",
                "deviceIsPc: bool",
                "online: bool",
                "devices: QList_QVariant",
                "latestPhoto: QVariant",
                "latestScreenshot: QVariant",
                "currentClip: QVariant",
            ]))
        );
        assert!(
            members.invokables.contains(&"items() -> QList_QVariant".to_owned()),
            "{:?}",
            members.invokables
        );
    }

    /// The body of the first `fn name(` after `anchor` in `file`, from its
    /// `{` to the matching `}`.
    fn body(file: &str, anchor: &str, name: &str) -> String {
        let source = sources(&[file]);
        let from = source.find(anchor).unwrap_or_else(|| panic!("no {anchor:?}"));
        let at = from + source[from..].find(&format!("fn {name}(")).unwrap_or_else(|| panic!("no fn {name}"));
        let open = at + source[at..].find('{').unwrap();
        let mut depth = 0;
        for (i, c) in source[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return source[open + 1..open + i].to_owned();
            }
        }
        panic!("fn {name} has no end");
    }

    // QML makes ShelfItems as the Shelf first opens, when ShelfWindow reads
    // it: the items it shows then are there in its first frame, as the
    // shelfItems JSON was, not a queued refresh later.
    #[test]
    fn shelf_items_starts_with_the_items() {
        let init = body(
            "src/bridge/shelf_items.rs",
            "impl cxx_qt::Initialize for qobject::ShelfItems",
            "initialize",
        );
        let refresh = init.find("self.as_mut().refresh();").unwrap_or_else(|| panic!("no refresh:\n{init}"));
        let subscribe = init.find("super::subscribe(").unwrap();
        assert!(refresh < subscribe, "{init}");
    }

    // Opening the Shelf fills ShelfItems before ShelfWindow is made (it's
    // made on shelfOpen), so the window never shows an empty Shelf first and
    // a drop right after it opens finds ShelfItems.deviceId. Picking its
    // device and its refresh button show the change at once too, as the
    // shelfItems JSON did; other changes stay queued.
    /// refresh_now refreshes in place only on the thread QML made the
    /// object on, and never inside a refresh that is running (QML reacting
    /// to a change it shows): there it, and before QML makes the object
    /// at all, falls back to the queued refresh. The in-place refresh itself
    /// needs an object QML made, so the pointer here is never followed.
    #[test]
    fn refresh_now_runs_in_place_only_on_the_live_object_outside_a_refresh() {
        // Unit tests make no ShelfItems: no Qt thread to queue on.
        assert!(SHELF_ITEMS.get().is_none_or(|cell| cell.lock().unwrap().is_none()));

        // Before QML makes it: queued, and with no Qt thread nothing is.
        assert!(refresh_in_place().is_none());
        refresh_now();
        assert!(!SCHEDULED.load(Ordering::Acquire), "nothing queued without a Qt thread");

        let live = std::ptr::NonNull::<qobject::ShelfItems>::dangling().as_ptr();
        LIVE.with(|cell| cell.set(live));
        assert_eq!(refresh_in_place(), Some(live), "the live object, outside a refresh");

        REFRESHING.with(|r| r.set(true));
        assert!(refresh_in_place().is_none(), "queued while a refresh is running");
        // Takes the queued path, so the dangling pointer is never followed.
        refresh_now();
        assert!(!SCHEDULED.load(Ordering::Acquire));
        REFRESHING.with(|r| r.set(false));
        assert_eq!(refresh_in_place(), Some(live));

        // Its drop clears it: queued again.
        LIVE.with(|cell| cell.set(std::ptr::null_mut()));
        assert!(refresh_in_place().is_none());

        // Another thread never sees this one's object.
        LIVE.with(|cell| cell.set(live));
        let elsewhere = std::thread::spawn(|| refresh_in_place().is_none()).join().unwrap();
        assert!(elsewhere, "off the Qt thread it's queued");
        LIVE.with(|cell| cell.set(std::ptr::null_mut()));
    }

    #[test]
    fn opening_the_shelf_fills_its_items_before_the_window_reads_them() {
        let overlays = "src/bridge/clipboard_overlays.rs";
        let open = body(overlays, "impl qobject::ClipboardOverlays", "open_shelf");
        let fill = open.find("shelf_items::refresh_now();").unwrap_or_else(|| panic!("not filled:\n{open}"));
        let shown = open.find("set_shelf_open(true)").unwrap();
        assert!(fill < shown, "{open}");
        for name in ["set_shelf_device", "refresh_shelf"] {
            let b = body(overlays, "impl qobject::ClipboardOverlays", name);
            assert!(b.contains("shelf_items::refresh_now();"), "{name}:\n{b}");
            assert!(!b.contains("shelf_items::refresh();"), "{name}:\n{b}");
        }
    }

    // ---- H5 measurement (S-MODELS-HOT): what one Shelf change costs ----

    /// The shelfItems JSON QML parsed before ShelfItems:
    /// compute_shelf_items_json's object, key for key, from what it gathered.
    fn old_shelf_json(s: &Shelf) -> String {
        let media = |m: &Option<ShelfMedia>| match m {
            Some(m) => serde_json::json!({
                "id": m.id,
                "name": m.name,
                "date": m.date,
                "thumbUrl": m.thumb_url,
                "localPath": m.local_path,
            }),
            None => serde_json::Value::Null,
        };
        let devices: Vec<serde_json::Value> = s
            .devices
            .iter()
            .map(|d| {
                serde_json::json!({
                    "id": d.id,
                    "name": d.name,
                    "isPc": d.is_pc,
                    "online": d.online,
                    "canClip": d.can_clip,
                })
            })
            .collect();
        let clip = match &s.current_clip {
            Some(c) => serde_json::json!({
                "id": c.id,
                "kind": c.kind,
                "text": c.text,
                "imageDataUrl": c.image_data_url,
                "deviceName": c.device_name,
                "localPath": "",
            }),
            None => serde_json::Value::Null,
        };
        let files: Vec<serde_json::Value> = s
            .recent_files
            .iter()
            .map(|f| {
                serde_json::json!({
                    "name": f.name,
                    "path": f.path,
                    "size": f.size,
                    "deviceName": f.device_name,
                })
            })
            .collect();
        serde_json::json!({
            "hasDevice": s.has_device,
            "deviceId": s.device_id,
            "deviceName": s.device_name,
            "deviceIsPc": s.device_is_pc,
            "online": s.online,
            "devices": devices,
            "latestPhoto": media(&s.latest_photo),
            "latestScreenshot": media(&s.latest_screenshot),
            "currentClip": clip,
            "recentFiles": files,
        })
        .to_string()
    }

    /// Steps 3 and 5 of compute_shelf_items against `dirs`, as it runs
    /// them on every refresh: list the folders, take each file's metadata,
    /// sort newest first, find the latest photo and screenshot, then fill the
    /// recent files from them (here nothing came from transfers or the
    /// timeline, so all 5 do). Returns how many files it saw.
    fn old_downloads_scan(dirs: &[std::path::PathBuf]) -> usize {
        let mut dl_files: Vec<(i64, u64, std::path::PathBuf, String)> = Vec::new();
        for entries in dirs.iter().filter_map(|dir| std::fs::read_dir(dir).ok()) {
            for e in entries.flatten() {
                let p = e.path();
                let Ok(meta) = e.metadata() else { continue };
                if !meta.is_file() {
                    continue;
                }
                let Some(name) = p.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
                    continue;
                };
                let ts = meta
                    .modified()
                    .ok()
                    .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as i64);
                dl_files.push((ts, meta.len(), p, name));
            }
        }
        dl_files.sort_by_key(|f| std::cmp::Reverse(f.0));
        let (mut photo_ts, mut shot_ts) = (-1i64, -1i64);
        let mut latest = Vec::new();
        for (ts, _, p, name) in &dl_files {
            let ext = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
            if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
                continue;
            }
            let is_shot = name.to_ascii_lowercase().contains("screenshot");
            if (is_shot && *ts > shot_ts) || (!is_shot && *ts > photo_ts) {
                if is_shot {
                    shot_ts = *ts;
                } else {
                    photo_ts = *ts;
                }
                latest.push(crate::icons::file_url(p));
            }
        }
        let mut recent = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (_, _, p, _) in &dl_files {
            if recent.len() >= 5 {
                break;
            }
            if !p.exists() || !p.is_file() {
                continue;
            }
            let path_str = p.to_string_lossy().into_owned();
            if !seen.insert(path_str.to_ascii_lowercase()) {
                continue;
            }
            let size = std::fs::metadata(p).map_or(0, |m| m.len());
            recent.push((path_str, size));
        }
        assert!(!latest.is_empty() && recent.len() == 5usize.min(dl_files.len()));
        dl_files.len()
    }

    /// The bytes of a part QML is sent: its strings and 8 per flag or number.
    fn media_bytes(m: Option<&ShelfMedia>) -> usize {
        m.map_or(0, |m| m.id.len() + m.name.len() + m.thumb_url.len() + m.local_path.len() + 8)
    }

    fn clip_bytes(c: Option<&ShelfClip>) -> usize {
        c.map_or(0, |c| {
            c.id.len() + c.kind.len() + c.text.len() + c.image_data_url.len() + c.device_name.len()
        })
    }

    fn file_bytes(f: &ShelfFile) -> usize {
        f.name.len() + f.path.len() + f.device_name.len() + 8
    }

    /// `ShelfItems::apply` without the Qt signals: each part that differs
    /// made into what QML gets, the files' row edits applied. Returns the
    /// bytes QML is sent and the row edits.
    fn apply_without_signals(shown: &mut Shelf, new: Shelf) -> (usize, usize) {
        // The scalars go through their setters, which compare.
        let mut bytes = 0;
        let ids = (QString::from(&new.device_id), QString::from(&new.device_name));
        if shown.device_id != new.device_id || shown.device_name != new.device_name {
            bytes += 2 * (ids.0.len() + ids.1.len()) as usize;
        }
        if shown.devices != new.devices {
            let list = devices_list(&new.devices);
            assert_eq!(list.len() as usize, new.devices.len());
            bytes += new.devices.iter().map(|d| d.id.len() + d.name.len() + 24).sum::<usize>();
        }
        for (old, part) in
            [(&shown.latest_photo, &new.latest_photo), (&shown.latest_screenshot, &new.latest_screenshot)]
        {
            if old != part {
                let _value = media_value(part.as_ref());
                bytes += media_bytes(part.as_ref());
            }
        }
        if shown.current_clip != new.current_clip {
            let _value = clip_value(new.current_clip.as_ref());
            bytes += clip_bytes(new.current_clip.as_ref());
        }
        let edits = diff(&shown.recent_files, &new.recent_files, |f| f.path.clone());
        for edit in &edits {
            match *edit {
                Edit::Remove(r) => {
                    shown.recent_files.remove(r);
                }
                Edit::Insert(r) => {
                    shown.recent_files.insert(r, new.recent_files[r].clone());
                    bytes += file_bytes(&new.recent_files[r]);
                }
                Edit::Change(r) => {
                    let _roles = changed_roles(&shown.recent_files[r], &new.recent_files[r]);
                    shown.recent_files[r] = new.recent_files[r].clone();
                    bytes += file_bytes(&new.recent_files[r]);
                }
            }
        }
        let files = std::mem::take(&mut shown.recent_files);
        *shown = Shelf { recent_files: files, ..new };
        (bytes, edits.len())
    }

    /// H5 measurement for S-MODELS-HOT `shelfItems`: what one change costs
    /// the UI thread while the Shelf is open. Every clipboard, timeline,
    /// device, status, capability and photo change (and each transfer that
    /// saves a file) gathers what the Shelf shows again, which lists the
    /// Downloads folder (the same before and after ShelfItems). Before, the
    /// whole object (with the current clip's preview as a data URL) became
    /// JSON, the setter converted it to a QString and compared it, and QML
    /// parsed it all again; now only the parts that differ reach QML, and the
    /// received files change row by row. The tape cycles a new clip (every
    /// NECTARLINK_BENCH_IMAGE_EVERY-th an image), a received file, a device
    /// going on or offline, a new latest photo, and a change the Shelf
    /// doesn't show. QML's half is in tests/qml/bench/bench_shelf_items.qml.
    ///
    /// cargo test -p nectarlink-desktop --release shelf_items_update_cost -- --ignored --nocapture
    ///
    /// NECTARLINK_BENCH_UPDATES (default 200), NECTARLINK_BENCH_DEVICES (3),
    /// NECTARLINK_BENCH_PREVIEW_KB (32), NECTARLINK_BENCH_IMAGE_EVERY (2) and
    /// NECTARLINK_BENCH_DOWNLOADS (400 files in the scanned folder).
    #[test]
    #[ignore = "a measurement: run it with --ignored --nocapture"]
    fn shelf_items_update_cost() {
        use crate::bridge::bench::{Lcg, env_or, spread, timed};

        let updates = env_or("NECTARLINK_BENCH_UPDATES", 200).max(5);
        let device_count = env_or("NECTARLINK_BENCH_DEVICES", 3).max(1);
        let preview =
            format!("data:image/png;base64,{}", "A".repeat(env_or("NECTARLINK_BENCH_PREVIEW_KB", 32) << 10));
        let image_every = env_or("NECTARLINK_BENCH_IMAGE_EVERY", 2).max(1);
        let downloads = env_or("NECTARLINK_BENCH_DOWNLOADS", 400).max(1);

        // A Downloads folder: photos, screenshots and other files.
        let dir = tempfile::tempdir().unwrap();
        for i in 0..downloads {
            let name = match i % 4 {
                0 => format!("Screenshot_2026{i:05}.png"),
                1 => format!("IMG_2026{i:05}.jpg"),
                2 => format!("report {i}.pdf"),
                _ => format!("archive {i}.zip"),
            };
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let dirs = vec![dir.path().to_path_buf()];

        let mut shelf = Shelf {
            has_device: true,
            device_id: "a".repeat(64),
            device_name: "Pixel 9".into(),
            device_is_pc: false,
            online: true,
            devices: (0..device_count)
                .map(|i| ShelfDevice { online: true, can_clip: true, ..device(i, true) })
                .collect(),
            latest_photo: Some(media(0, false)),
            latest_screenshot: Some(media(0, true)),
            current_clip: None,
            recent_files: (0..5).map(file).collect(),
        };

        let mut rng = Lcg(11);
        let (mut scan_ns, mut json_ns) = (Vec::with_capacity(updates), Vec::with_capacity(updates));
        let (mut new_ns, mut items_ns) = (Vec::with_capacity(updates), Vec::new());
        let (mut bytes, mut sent, mut clips, mut files_seen) = (0usize, 0usize, 0usize, 0usize);
        let (mut new_bytes, mut new_sent, mut edit_count) = (0usize, 0usize, 0usize);
        let mut last = QString::from(&old_shelf_json(&shelf));
        let mut shown = shelf.clone();
        for update in 0..updates {
            match update % 5 {
                0 => {
                    clips += 1;
                    let image = clips.is_multiple_of(image_every);
                    shelf.current_clip = Some(ShelfClip {
                        id: format!("clip-{clips}"),
                        kind: if image { "image" } else { "text" },
                        text: if image {
                            String::new()
                        } else {
                            format!("copied text {clips}, a link or a note")
                        },
                        image_data_url: if image { preview.clone() } else { String::new() },
                        device_name: "Pixel 9".into(),
                    });
                }
                1 => {
                    shelf.recent_files.insert(0, file(100 + update));
                    shelf.recent_files.truncate(5);
                }
                2 => {
                    let at = rng.below(shelf.devices.len());
                    shelf.devices[at].online = !shelf.devices[at].online;
                }
                3 => shelf.latest_photo = Some(media(update, false)),
                _ => {}
            }

            // Both: compute_shelf_items' folder scan.
            let (seen, ns) = timed(|| old_downloads_scan(&dirs));
            files_seen = seen;
            scan_ns.push(ns);
            // Old: the object, its QString, and the setter's compare.
            let ((json, changed), ns) = timed(|| {
                let json = old_shelf_json(&shelf);
                let q = QString::from(&json);
                let changed = q != last;
                last = q;
                (json, changed)
            });
            json_ns.push(ns);
            if changed {
                sent += 1;
                bytes += json.len();
            }
            // New: ShelfItems::apply, without the Qt signals.
            let input = shelf.clone();
            let ((part_bytes, edits), ns) = timed(|| apply_without_signals(&mut shown, input));
            new_ns.push(ns);
            assert_eq!(shown, shelf);
            if part_bytes > 0 || edits > 0 {
                new_sent += 1;
            }
            new_bytes += part_bytes;
            edit_count += edits;
            // The Shelf reads the files again when a row changed.
            if edits > 0 {
                let (list, ns) = timed(|| items_of(&shown.recent_files));
                items_ns.push(ns);
                assert_eq!(list.len() as usize, shown.recent_files.len());
            }
        }
        println!(
            "[PERF] shelf items: {updates} updates, {device_count} devices, {}-byte image previews every \
             {image_every} clips, {files_seen} files in Downloads",
            preview.len()
        );
        println!("[PERF] both Downloads scan: {}", spread(&mut scan_ns));
        println!(
            "[PERF] old  JSON property: {}; {sent} of {updates} updates sent, {} bytes per sent update",
            spread(&mut json_ns),
            bytes / sent.max(1)
        );
        println!(
            "[PERF] new  ShelfItems apply: {}; {new_sent} of {updates} updates sent, {} bytes per sent update, \
             {:.2} file row edits per update",
            spread(&mut new_ns),
            new_bytes / new_sent.max(1),
            edit_count as f64 / updates as f64
        );
        println!("[PERF] new  Shelf items() on a file change: {}", spread(&mut items_ns));
    }
}
