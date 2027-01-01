// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `TransferList`: file transfers (newest first) as a Qt list model, plus
//! the commands QML runs on them.

use std::{path::PathBuf, pin::Pin};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QStringList, QUrl, QVariant,
};
use nectarlink_core::{Direction, TransferFailure, TransferState};

use super::{Edit, diff};
use crate::{
    core_host,
    i18n::tr,
    state::{Changes, TransferView},
    transfers,
};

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
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, count)]
        /// Transfers still waiting or running.
        #[qproperty(i32, active)]
        /// JSON array of items in the persistent outgoing send queue.
        #[qproperty(QString, send_queue, cxx_name = "sendQueue")]
        /// Number of active (`waiting` or `sending`) items in the send queue.
        #[qproperty(i32, waiting_count, cxx_name = "waitingCount")]
        /// Whether any item in the send queue is `failed` or `expired`.
        #[qproperty(bool, has_failed_or_expired_queue, cxx_name = "hasFailedOrExpiredQueue")]
        type TransferList = super::TransferListRust;
    }

    // Inherited from QAbstractListModel.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(
            self: Pin<&mut TransferList>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut TransferList>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(
            self: Pin<&mut TransferList>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut TransferList>);
        #[inherit]
        fn index(self: &TransferList, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut TransferList>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &TransferList, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &TransferList) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &TransferList, parent: &QModelIndex) -> i32;

        /// Sends files (as `file:` URLs, from a picker or a drop) to a device.
        #[qinvokable]
        fn send(self: &TransferList, device: &QString, urls: &QStringList);
        /// Hands off a document (as `file:` URLs) to a device and asks the
        /// receiver to open it with its default app once it arrives.
        #[qinvokable]
        #[cxx_name = "sendHandoff"]
        fn send_handoff(self: &TransferList, device: &QString, urls: &QStringList);
        #[qinvokable]
        fn accept(self: &TransferList, id: &QString);
        #[qinvokable]
        fn cancel(self: &TransferList, id: &QString);
        #[qinvokable]
        fn pause(self: &TransferList, id: &QString);
        #[qinvokable]
        fn resume(self: &TransferList, id: &QString);
        /// Opens what a finished incoming transfer saved (its first file).
        #[qinvokable]
        fn open(self: &TransferList, id: &QString);
        #[qinvokable]
        #[cxx_name = "showInFolder"]
        fn show_in_folder(self: &TransferList, id: &QString);
        #[qinvokable]
        #[cxx_name = "clearFinished"]
        fn clear_finished(self: &TransferList);
        #[qinvokable]
        #[cxx_name = "cancelQueueItem"]
        fn cancel_queue_item(self: &TransferList, id: &QString);
        #[qinvokable]
        #[cxx_name = "cancelAllQueued"]
        fn cancel_all_queued(self: &TransferList, device: &QString);
        #[qinvokable]
        #[cxx_name = "retryQueueItem"]
        fn retry_queue_item(self: &TransferList, id: &QString);
        #[qinvokable]
        #[cxx_name = "clearFinishedQueue"]
        fn clear_finished_queue(self: &TransferList);
    }

    impl cxx_qt::Threading for TransferList {}
    impl cxx_qt::Initialize for TransferList {}
}

#[derive(Debug, Clone, PartialEq)]
struct Row {
    view: TransferView,
    device_name: String,
}

#[derive(Default)]
pub struct TransferListRust {
    count: i32,
    active: i32,
    send_queue: QString,
    waiting_count: i32,
    has_failed_or_expired_queue: bool,
    rows: Vec<Row>,
}

/// Model roles (Qt::UserRole + n).
const ROLES: &[&str] = &[
    "transferId",
    "deviceId",
    "deviceName",
    "incoming",
    "recording",
    "title",
    "fileCount",
    "total",
    "done",
    "progress",
    "rate",
    "status",
    "reason",
    "savedPath",
];
const USER_ROLE: i32 = 0x0100;

fn role_value(row: &Row, role: &str) -> QVariant {
    let text = |s: &str| QVariant::from(&QString::from(s));
    let t = &row.view.transfer;
    match role {
        "transferId" => text(&t.id),
        "deviceId" => text(&t.device.to_string()),
        "deviceName" => text(&row.device_name),
        "incoming" => QVariant::from(&(t.direction == Direction::Incoming)),
        "recording" => QVariant::from(&t.recording),
        "title" => text(&match t.names.as_slice() {
            [one] => one.clone(),
            [first, rest @ ..] => tr!("Transfers", "%1 and %2 more", first, rest.len()),
            [] => String::new(),
        }),
        "fileCount" => QVariant::from(&i32::try_from(t.files).unwrap_or(i32::MAX)),
        "total" => QVariant::from(&(t.total as f64)),
        "done" => QVariant::from(&(shown_done(t) as f64)),
        "progress" => QVariant::from(&if t.total == 0 { 1.0 } else { shown_done(t) as f64 / t.total as f64 }),
        "rate" => QVariant::from(&row.view.rate),
        "status" => text(match t.state {
            TransferState::Requested => "requested",
            TransferState::Waiting if t.reading.is_some() => "preparing",
            TransferState::Waiting => "waiting",
            TransferState::Running => "running",
            TransferState::Paused => "paused",
            TransferState::Done { .. } => "done",
            TransferState::Failed(_) => "failed",
            TransferState::Cancelled => "cancelled",
        }),
        "reason" => text(match &t.state {
            TransferState::Failed(TransferFailure::Denied) => "denied",
            TransferState::Failed(TransferFailure::Unreachable) => "unreachable",
            TransferState::Failed(TransferFailure::NoSpace) => "noSpace",
            TransferState::Failed(TransferFailure::Integrity) => "integrity",
            TransferState::Failed(TransferFailure::Interrupted) => "interrupted",
            TransferState::Failed(
                TransferFailure::ShareAgain | TransferFailure::NoSpaceToWait | TransferFailure::Other(_),
            ) => "other",
            _ => "",
        }),
        "savedPath" => text(&saved_path(row).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()),
        _ => QVariant::default(),
    }
}

/// The bytes a row counts: read so far while the files are being prepared,
/// then sent or received.
fn shown_done(t: &nectarlink_core::Transfer) -> u64 {
    t.reading.unwrap_or(t.done)
}

fn saved_path(row: &Row) -> Option<PathBuf> {
    match &row.view.transfer.state {
        TransferState::Done { saved } => saved.first().cloned(),
        _ => None,
    }
}

impl cxx_qt::Initialize for qobject::TransferList {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("TransferList");
        self.as_mut().set_send_queue(QString::from("[]"));
        super::subscribe(
            self.qt_thread(),
            Changes::TRANSFERS | Changes::DEVICES | Changes::LOCALSEND | Changes::QUEUE,
            Self::refresh,
        );
    }
}

fn role_id(name: &str) -> i32 {
    ROLES.iter().position(|r| *r == name).map_or(USER_ROLE, |i| USER_ROLE + i as i32)
}

/// Returns only the Qt roles that actually changed between two transfer snapshots,
/// so progress ticks only update `done`/`progress`/`rate`.
fn changed_roles(old: &Row, new: &Row) -> QList<i32> {
    let mut roles = QList::<i32>::default();
    let mut push = |name: &str| roles.append(role_id(name));
    let (ot, nt) = (&old.view.transfer, &new.view.transfer);
    if ot.id != nt.id {
        push("transferId");
    }
    if ot.device != nt.device {
        push("deviceId");
    }
    if old.device_name != new.device_name {
        push("deviceName");
    }
    if ot.direction != nt.direction {
        push("incoming");
    }
    if ot.recording != nt.recording {
        push("recording");
    }
    if ot.names != nt.names {
        push("title");
    }
    if ot.files != nt.files {
        push("fileCount");
    }
    if ot.total != nt.total {
        push("total");
    }
    let moved = shown_done(ot) != shown_done(nt);
    if moved {
        push("done");
    }
    if ot.total != nt.total || moved {
        push("progress");
    }
    if old.view.rate != new.view.rate {
        push("rate");
    }
    if ot.state != nt.state || ot.reading.is_some() != nt.reading.is_some() {
        push("status");
        push("reason");
        if saved_path(old) != saved_path(new) {
            push("savedPath");
        }
    }
    roles
}

impl qobject::TransferList {
    fn refresh(mut self: Pin<&mut Self>) {
        let localsend_peers = core_host::node().map(|n| n.localsend_peers()).unwrap_or_default();
        let new: Vec<Row> = core_host::host().hub.read(|s| {
            s.transfers
                .iter()
                .map(|view| {
                    let device_name = s
                        .name_of(&view.transfer.device)
                        .or_else(|| {
                            localsend_peers
                                .iter()
                                .find(|p| p.id == view.transfer.device)
                                .map(|p| p.alias.clone())
                        })
                        .unwrap_or_default();
                    Row { device_name, view: view.clone() }
                })
                .collect()
        });
        let root = QModelIndex::default();
        for edit in diff(&self.rows, &new, |r| r.view.transfer.id.clone()) {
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
                    if !roles.is_empty() {
                        let index = self.index(row as i32, 0, &root);
                        self.as_mut().data_changed(&index, &index, &roles);
                    }
                }
            }
        }
        let count = self.rows.len() as i32;
        let active = self.rows.iter().filter(|r| !r.view.transfer.state.is_finished()).count() as i32;
        let (queue_json, waiting_count, has_failed_or_expired) = transfers::send_queue_snapshot();
        self.as_mut().set_count(count);
        self.as_mut().set_active(active);
        self.as_mut().set_send_queue(QString::from(&queue_json));
        self.as_mut().set_waiting_count(waiting_count);
        self.set_has_failed_or_expired_queue(has_failed_or_expired);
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

    pub fn send(&self, device: &QString, urls: &QStringList) {
        let Some(device) = super::parse_device(device) else { return };
        let paths: Vec<PathBuf> = QList::<QString>::from(urls)
            .iter()
            .filter_map(|url| QUrl::from(url).to_local_file().map(|path| String::from(&path)))
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .collect();
        transfers::send(device, paths);
    }

    pub fn send_handoff(&self, device: &QString, urls: &QStringList) {
        let Some(device) = super::parse_device(device) else { return };
        let paths: Vec<PathBuf> = QList::<QString>::from(urls)
            .iter()
            .filter_map(|url| QUrl::from(url).to_local_file().map(|path| String::from(&path)))
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .collect();
        transfers::send_handoff(device, paths);
    }

    pub fn accept(&self, id: &QString) {
        transfers::accept(&String::from(id));
    }

    pub fn cancel(&self, id: &QString) {
        transfers::cancel(&String::from(id));
    }

    pub fn pause(&self, id: &QString) {
        transfers::pause(&String::from(id));
    }

    pub fn resume(&self, id: &QString) {
        transfers::resume(&String::from(id));
    }

    fn row(&self, id: &QString) -> Option<&Row> {
        let id = String::from(id);
        self.rows.iter().find(|r| r.view.transfer.id == id)
    }

    pub fn open(&self, id: &QString) {
        if let Some(path) = self.row(id).and_then(saved_path) {
            transfers::open(&path);
        }
    }

    pub fn show_in_folder(&self, id: &QString) {
        if let Some(path) = self.row(id).and_then(saved_path) {
            transfers::show_in_folder(&path);
        }
    }

    pub fn clear_finished(&self) {
        core_host::host().hub.update(|s| s.clear_finished_transfers());
    }

    pub fn cancel_queue_item(&self, id: &QString) {
        transfers::cancel_queue_item(&String::from(id));
    }

    pub fn cancel_all_queued(&self, device: &QString) {
        transfers::cancel_all_queued(super::parse_device(device));
    }

    pub fn retry_queue_item(&self, id: &QString) {
        transfers::retry_queue_item(&String::from(id));
    }

    pub fn clear_finished_queue(&self) {
        transfers::clear_finished_queue(None);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use nectarlink_core::{DeviceId, Transfer};

    use super::*;

    #[test]
    fn roles_describe_the_transfer() {
        let mut row = Row {
            view: TransferView {
                transfer: Transfer {
                    id: "t".into(),
                    device: DeviceId([3; 32]),
                    direction: Direction::Incoming,
                    names: vec!["a.jpg".into(), "b.jpg".into(), "c.jpg".into()],
                    files: 3,
                    total: 400,
                    done: 100,
                    reading: None,
                    state: TransferState::Done { saved: vec![PathBuf::from(r"C:\Downloads\a.jpg")] },
                    recording: false,
                    markers: Vec::new(),
                    open_on_arrival: false,
                    share_on_arrival: false,
                },
                rate: 0.0,
                sampled: Instant::now(),
            },
            device_name: "Pixel".into(),
        };
        let text =
            |r: &Row, role| role_value(r, role).value::<QString>().map(String::from).unwrap_or_default();
        assert_eq!(text(&row, "title"), "a.jpg and 2 more");
        assert_eq!(text(&row, "status"), "done");
        assert_eq!(text(&row, "savedPath"), r"C:\Downloads\a.jpg");
        assert_eq!(role_value(&row, "progress").value::<f64>(), Some(0.25));
        assert_eq!(role_value(&row, "incoming").value::<bool>(), Some(true));

        // Its files still being read: how far that is.
        row.view.transfer.state = TransferState::Waiting;
        assert_eq!(text(&row, "status"), "waiting");
        let waiting = row.clone();
        row.view.transfer.reading = Some(200);
        assert_eq!(text(&row, "status"), "preparing");
        assert_eq!(role_value(&row, "progress").value::<f64>(), Some(0.5));
        let changed = changed_roles(&waiting, &row);
        for role in ["done", "progress", "status"] {
            assert!(changed.iter().any(|r| *r == role_id(role)), "{role}");
        }
        row.view.transfer.reading = None;

        row.view.transfer.state = TransferState::Paused;
        assert_eq!(text(&row, "status"), "paused");
        assert_eq!(text(&row, "reason"), "");

        row.view.transfer.state = TransferState::Failed(TransferFailure::Integrity);
        assert_eq!(text(&row, "status"), "failed");
        assert_eq!(text(&row, "reason"), "integrity");
    }

    #[test]
    fn a_progress_tick_updates_only_the_progress_roles_and_no_change_is_missed() {
        let running = Row {
            view: TransferView {
                transfer: Transfer {
                    id: "t".into(),
                    device: DeviceId([3; 32]),
                    direction: Direction::Outgoing,
                    names: vec!["a.jpg".into()],
                    files: 1,
                    total: 400,
                    done: 100,
                    reading: None,
                    state: TransferState::Running,
                    recording: false,
                    markers: Vec::new(),
                    open_on_arrival: false,
                    share_on_arrival: false,
                },
                rate: 1000.0,
                sampled: Instant::now(),
            },
            device_name: "Pixel".into(),
        };
        let mut tick = running.clone();
        tick.view.transfer.done = 200;
        tick.view.rate = 1200.0;
        let roles = changed_roles(&running, &tick);
        let names: Vec<&str> = ROLES.iter().copied().filter(|r| roles.contains(&role_id(r))).collect();
        assert_eq!(names, ["done", "progress", "rate"]);

        type Change = Box<dyn Fn(&mut Row)>;
        let changes: Vec<Change> = vec![
            Box::new(|r: &mut Row| r.view.transfer.id = "u".into()),
            Box::new(|r: &mut Row| r.view.transfer.device = DeviceId([4; 32])),
            Box::new(|r: &mut Row| r.device_name = "Tablet".into()),
            Box::new(|r: &mut Row| r.view.transfer.direction = Direction::Incoming),
            Box::new(|r: &mut Row| r.view.transfer.recording = true),
            Box::new(|r: &mut Row| r.view.transfer.names.push("b.jpg".into())),
            Box::new(|r: &mut Row| r.view.transfer.files = 2),
            Box::new(|r: &mut Row| r.view.transfer.total = 800),
            Box::new(|r: &mut Row| r.view.transfer.state = TransferState::Paused),
            Box::new(|r: &mut Row| r.view.transfer.state = TransferState::Failed(TransferFailure::NoSpace)),
            Box::new(|r: &mut Row| {
                r.view.transfer.state = TransferState::Done { saved: vec![PathBuf::from("a.jpg")] }
            }),
        ];
        for change in &changes {
            let mut other = running.clone();
            change(&mut other);
            for (old, new) in [(&running, &other), (&other, &running)] {
                let roles = changed_roles(old, new);
                for role in ROLES {
                    if role_value(old, role) != role_value(new, role) {
                        assert!(roles.contains(&role_id(role)), "{role} changed but wasn't reported");
                    }
                }
            }
        }
        assert!(changed_roles(&running, &running.clone()).is_empty());
    }
}
