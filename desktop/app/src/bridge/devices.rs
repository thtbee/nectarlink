// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `DeviceList`: the paired devices as a Qt list model, updated in place
//! (insert, remove, change) so QML delegates keep their state and animate.

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant};
use nectarlink_core::{ConnectionPath, DeviceKind, LinkState, PowerLevel};

use super::{Edit, diff};
use crate::{
    core_host,
    state::{Changes, DeviceView},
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
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, count)]
        // Goes up whenever a row changes, moves or comes and goes, for
        // bindings that read rows through deviceIdAt and deviceNameAt.
        #[qproperty(i32, revision)]
        type DeviceList = super::DeviceListRust;
    }

    // Inherited from QAbstractListModel.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(self: Pin<&mut DeviceList>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut DeviceList>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(self: Pin<&mut DeviceList>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut DeviceList>);
        #[inherit]
        fn index(self: &DeviceList, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut DeviceList>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &DeviceList, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &DeviceList) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &DeviceList, parent: &QModelIndex) -> i32;
        /// The row of a device ID, or -1.
        #[qinvokable]
        #[cxx_name = "rowOf"]
        fn row_of(self: &DeviceList, device_id: &QString) -> i32;
        #[qinvokable]
        #[cxx_name = "deviceIdAt"]
        fn device_id_at(self: &DeviceList, row: i32) -> QString;
        #[qinvokable]
        #[cxx_name = "deviceNameAt"]
        fn device_name_at(self: &DeviceList, row: i32) -> QString;
        /// One role of a row by its name (such as "kind" or "online"), or
        /// nothing for a row or role that isn't there.
        #[qinvokable]
        #[cxx_name = "roleAt"]
        fn role_at(self: &DeviceList, row: i32, role: &QString) -> QVariant;
    }

    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    impl cxx_qt::Threading for DeviceList {}
    impl cxx_qt::Initialize for DeviceList {}
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    device: DeviceView,
    screen_json: String,
    /// The name the user gave it, part of the row so renaming it updates the row.
    nickname: Option<String>,
}

impl Row {
    #[cfg(test)]
    fn from_device(device: DeviceView) -> Self {
        Self::from_device_reusing(device, None)
    }

    fn from_device_reusing(device: DeviceView, prev: Option<&Row>) -> Self {
        let screen_json = match prev {
            Some(old) if old.device.info.screen == device.info.screen => old.screen_json.clone(),
            _ => device.info.screen.as_ref().and_then(|s| serde_json::to_string(s).ok()).unwrap_or_default(),
        };
        let nickname = crate::settings::nickname_for(&device.id.to_string());
        Self { device, screen_json, nickname }
    }

    /// The name shown: the nickname, or the device's own.
    fn shown_name(&self) -> &str {
        self.nickname.as_deref().unwrap_or(&self.device.info.name)
    }
}

fn role_id(name: &str) -> i32 {
    ROLES.iter().position(|r| *r == name).map_or(USER_ROLE, |i| USER_ROLE + i as i32)
}

/// Returns only the Qt roles that actually differ between `old` and `new`, so
/// high-frequency RTT or battery updates don't force QML delegates to
/// re-evaluate all 33 bindings on every tick.
fn changed_roles(old: &Row, new: &Row) -> QList<i32> {
    let mut roles = QList::<i32>::default();
    let mut push = |name: &str| roles.append(role_id(name));
    if old.id != new.id {
        push("deviceId");
    }
    if old.shown_name() != new.shown_name() {
        push("name");
    }
    if old.info.name != new.info.name {
        push("rawName");
    }
    if old.nickname.is_some() != new.nickname.is_some() {
        push("hasNickname");
    }
    if old.info.kind != new.info.kind {
        push("kind");
    }
    if old.info.os != new.info.os {
        push("os");
    }
    if old.info.os_ver != new.info.os_ver {
        push("osVersion");
    }
    if old.info.model != new.info.model {
        push("model");
    }
    if old.link != new.link {
        if matches!(old.link, LinkState::Online { .. }) != matches!(new.link, LinkState::Online { .. }) {
            push("online");
        }
        let path_key = |l: &LinkState| match l {
            LinkState::Online { path, .. } => (0u8, *path as u8),
            LinkState::Connecting => (1, 0),
            LinkState::Offline { .. } => (2, 0),
        };
        if path_key(&old.link) != path_key(&new.link) {
            push("path");
        }
        let rtt = |l: &LinkState| match l {
            LinkState::Online { rtt_ms, .. } => Some(*rtt_ms),
            _ => None,
        };
        if rtt(&old.link) != rtt(&new.link) {
            push("rttMs");
        }
        let last_seen = |l: &LinkState| match l {
            LinkState::Offline { last_seen } => *last_seen,
            _ => None,
        };
        if last_seen(&old.link) != last_seen(&new.link) {
            push("lastSeen");
        }
    }
    if old.battery != new.battery {
        let ob = old.battery.as_ref();
        let nb = new.battery.as_ref();
        if ob.map(|b| b.level) != nb.map(|b| b.level) {
            push("battery");
        }
        if ob.is_some_and(|b| b.charging) != nb.is_some_and(|b| b.charging) {
            push("charging");
        }
        if ob.and_then(|b| b.plugged.as_deref()) != nb.and_then(|b| b.plugged.as_deref()) {
            push("batteryPlugged");
        }
        if ob.and_then(|b| b.full_in) != nb.and_then(|b| b.full_in) {
            push("batteryFullIn");
        }
        if ob.and_then(|b| b.cell_bars) != nb.and_then(|b| b.cell_bars) {
            push("cellBars");
        }
        if ob.and_then(|b| b.cell_type.as_deref()) != nb.and_then(|b| b.cell_type.as_deref()) {
            push("cellType");
        }
        if ob.and_then(|b| b.wifi_bars) != nb.and_then(|b| b.wifi_bars) {
            push("wifiBars");
        }
        if ob.and_then(|b| b.unplug_at) != nb.and_then(|b| b.unplug_at) {
            push("batteryUnplugAt");
        }
        if ob.and_then(|b| b.plug_in_at) != nb.and_then(|b| b.plug_in_at) {
            push("batteryPlugInAt");
        }
    }
    if old.power != new.power {
        push("power");
    }
    if old.paired_at != new.paired_at {
        push("pairedAt");
    }
    if old.info.accent != new.info.accent {
        push("accent");
    }
    if old.screen_json != new.screen_json {
        push("screen");
    }
    if old.reconnect != new.reconnect {
        push("reconnect");
    }
    if old.removed_by_peer != new.removed_by_peer {
        push("removedByPeer");
    }
    if old.asleep != new.asleep {
        push("asleep");
    }
    if old.sleeps != new.sleeps {
        push("sleeps");
    }
    if old.proximity != new.proximity {
        let op = old.proximity.as_ref();
        let np = new.proximity.as_ref();
        if op.map(|p| p.state) != np.map(|p| p.state) {
            push("proximity");
        }
        if op.and_then(|p| p.reason) != np.and_then(|p| p.reason) {
            push("proximityReason");
        }
        if op.is_some_and(|p| p.notifications_held()) != np.is_some_and(|p| p.notifications_held()) {
            push("notifyHeldAway");
        }
        if op.is_some_and(|p| p.gates.notify) != np.is_some_and(|p| p.gates.notify) {
            push("awayNotify");
        }
        if op.is_some_and(|p| p.gates.control) != np.is_some_and(|p| p.gates.control) {
            push("awayControl");
        }
        if op.map(|p| p.level) != np.map(|p| p.level) {
            push("proximityLevel");
        }
        if op.and_then(|p| p.rssi_dbm) != np.and_then(|p| p.rssi_dbm) {
            push("proximityRssi");
        }
    }
    roles
}

impl std::ops::Deref for Row {
    type Target = DeviceView;

    fn deref(&self) -> &Self::Target {
        &self.device
    }
}

#[derive(Default)]
pub struct DeviceListRust {
    count: i32,
    revision: i32,
    rows: Vec<Row>,
}

/// Model roles (Qt::UserRole + n).
const ROLES: &[&str] = &[
    "deviceId",
    "name",
    "rawName",
    "hasNickname",
    "kind",
    "os",
    "osVersion",
    "model",
    "online",
    "path",
    "rttMs",
    "battery",
    "charging",
    "batteryPlugged",
    "batteryFullIn",
    // The phone's own charging limits (#1219), or -1 when it sent none.
    "batteryUnplugAt",
    "batteryPlugInAt",
    "cellBars",
    "cellType",
    "wifiBars",
    "power",
    "lastSeen",
    "pairedAt",
    "accent",
    "screen",
    "reconnect",
    // It removed this PC: nothing dials it until they're paired again.
    "removedByPeer",
    // Its app isn't open, so it can't be reached: an iPhone, most of the day.
    "asleep",
    // It sleeps like that whenever its app isn't open, connected or not.
    "sleeps",
    // What the phone says about being near this PC (#862): "near", "away",
    // "unknown", or "" when it hasn't said.
    "proximity",
    // Why, when it can't tell ("bt_off", "no_permission", "pc_no_beacon").
    "proximityReason",
    // Whether this PC's notifications are held while the phone is away.
    "notifyHeldAway",
    // The phone's limits for this PC: notifications, mirroring and control.
    "awayNotify",
    "awayControl",
    // How near counts: "room", "network" or "desk".
    "proximityLevel",
    // The phone's signal while Settings measures "At the desk", or -999.
    "proximityRssi",
];
const USER_ROLE: i32 = 0x0100;

fn role_value(device: &Row, role: &str) -> QVariant {
    let text = |s: &str| QVariant::from(&QString::from(s));
    match role {
        "deviceId" => text(&device.id.to_string()),
        "name" => text(device.shown_name()),
        "rawName" => text(&device.info.name),
        "hasNickname" => QVariant::from(&device.nickname.is_some()),
        "kind" => text(match device.info.kind {
            DeviceKind::Phone => "phone",
            DeviceKind::Tablet => "tablet",
            DeviceKind::Desktop => "desktop",
            DeviceKind::Laptop => "laptop",
            DeviceKind::Server => "server",
            DeviceKind::Unknown => "unknown",
        }),
        "os" => text(&device.info.os),
        "osVersion" => text(&device.info.os_ver),
        "model" => text(device.info.model.as_deref().unwrap_or_default()),
        "online" => QVariant::from(&matches!(device.link, LinkState::Online { .. })),
        "path" => text(match device.link {
            LinkState::Online { path: ConnectionPath::Lan, .. } => "lan",
            LinkState::Online { path: ConnectionPath::Usb, .. } => "usb",
            LinkState::Online { path: ConnectionPath::Relay, .. } => "relay",
            LinkState::Online { path: ConnectionPath::Bluetooth, .. } => "bluetooth",
            LinkState::Online { path: ConnectionPath::UsbNetwork, .. } => "usbnet",
            LinkState::Connecting => "connecting",
            LinkState::Offline { .. } => "offline",
        }),
        "rttMs" => QVariant::from(&match device.link {
            LinkState::Online { rtt_ms, .. } => i32::try_from(rtt_ms).unwrap_or(i32::MAX),
            _ => -1,
        }),
        "battery" => QVariant::from(&device.battery.as_ref().map_or(-1, |b| i32::from(b.level))),
        "charging" => QVariant::from(&device.battery.as_ref().is_some_and(|b| b.charging)),
        "batteryPlugged" => {
            text(device.battery.as_ref().and_then(|b| b.plugged.as_deref()).unwrap_or_default())
        }
        "batteryFullIn" => {
            QVariant::from(&device.battery.as_ref().and_then(|b| b.full_in).map_or(-1, i32::from))
        }
        "batteryUnplugAt" => {
            QVariant::from(&device.battery.as_ref().and_then(|b| b.unplug_at).map_or(-1, i32::from))
        }
        "batteryPlugInAt" => {
            QVariant::from(&device.battery.as_ref().and_then(|b| b.plug_in_at).map_or(-1, i32::from))
        }
        "cellBars" => {
            QVariant::from(&device.battery.as_ref().and_then(|b| b.cell_bars).map_or(-1, i32::from))
        }
        "cellType" => text(device.battery.as_ref().and_then(|b| b.cell_type.as_deref()).unwrap_or_default()),
        "wifiBars" => {
            QVariant::from(&device.battery.as_ref().and_then(|b| b.wifi_bars).map_or(-1, i32::from))
        }
        "power" => text(match device.power {
            PowerLevel::Assist => "assist",
            PowerLevel::Elevated => "elevated",
            PowerLevel::NotApplicable => "n/a",
            PowerLevel::Basic | PowerLevel::Unknown => "basic",
        }),
        "lastSeen" => QVariant::from(&match device.link {
            LinkState::Offline { last_seen: Some(at) } => at as f64,
            _ => 0.0,
        }),
        "pairedAt" => QVariant::from(&(device.paired_at as f64)),
        "reconnect" => QVariant::from(&device.reconnect),
        "removedByPeer" => QVariant::from(&device.removed_by_peer),
        "asleep" => QVariant::from(&device.asleep),
        "sleeps" => QVariant::from(&device.sleeps),
        "accent" => {
            text(&device.info.accent.map(|argb| format!("#{:06X}", argb & 0x00FF_FFFF)).unwrap_or_default())
        }
        "screen" => text(&device.screen_json),
        "proximity" => text(device.proximity.as_ref().map_or("", |p| p.state.as_str())),
        "proximityReason" => {
            text(device.proximity.as_ref().and_then(|p| p.reason).map_or("", |r| r.as_str()))
        }
        "notifyHeldAway" => {
            QVariant::from(&device.proximity.as_ref().is_some_and(|p| p.notifications_held()))
        }
        "awayNotify" => QVariant::from(&device.proximity.as_ref().is_some_and(|p| p.gates.notify)),
        "awayControl" => QVariant::from(&device.proximity.as_ref().is_some_and(|p| p.gates.control)),
        "proximityLevel" => text(device.proximity.as_ref().map_or("", |p| p.level.as_str())),
        "proximityRssi" => {
            QVariant::from(&device.proximity.as_ref().and_then(|p| p.rssi_dbm).map_or(-999, i32::from))
        }
        _ => QVariant::default(),
    }
}

impl cxx_qt::Initialize for qobject::DeviceList {
    fn initialize(self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("DeviceList");
        super::subscribe(self.qt_thread(), Changes::DEVICES | Changes::DEVICE_METRICS, Self::refresh);
    }
}

impl qobject::DeviceList {
    fn refresh(mut self: Pin<&mut Self>) {
        let new: Vec<Row> = core_host::host().hub.read(|s| {
            s.devices
                .iter()
                .map(|d| {
                    let prev = self.rows.iter().find(|r| r.id == d.id);
                    Row::from_device_reusing(d.clone(), prev)
                })
                .collect()
        });
        let root = QModelIndex::default();
        let edits = diff(&self.rows, &new, |d| d.id);
        let mut identity_changed = false;
        for edit in edits {
            match edit {
                Edit::Remove(row) => {
                    identity_changed = true;
                    let r = row as i32;
                    // SAFETY: row exists; begin/end are balanced.
                    unsafe {
                        self.as_mut().begin_remove_rows(&root, r, r);
                        self.as_mut().rust_mut().rows.remove(row);
                        self.as_mut().end_remove_rows();
                    }
                }
                Edit::Insert(row) => {
                    identity_changed = true;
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
                    if self.rows[row].id != new[row].id
                        || self.rows[row].shown_name() != new[row].shown_name()
                    {
                        identity_changed = true;
                    }
                    self.as_mut().rust_mut().rows[row] = new[row].clone();
                    if !roles.is_empty() {
                        let index = self.index(row as i32, 0, &root);
                        self.as_mut().data_changed(&index, &index, &roles);
                    }
                }
            }
        }
        let count = self.rows.len() as i32;
        self.as_mut().set_count(count);
        if identity_changed {
            let revision = self.revision().wrapping_add(1).max(0);
            self.set_revision(revision);
        }
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let row = usize::try_from(index.row()).ok();
        let role = usize::try_from(role - USER_ROLE).ok().and_then(|r| ROLES.get(r));
        match (row.and_then(|r| self.rows.get(r)), role) {
            (Some(device), Some(role)) => role_value(device, role),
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

    pub fn row_of(&self, device_id: &QString) -> i32 {
        let id = String::from(device_id);
        self.rows.iter().position(|d| d.id.to_string() == id).map_or(-1, |r| r as i32)
    }

    pub fn device_id_at(&self, row: i32) -> QString {
        usize::try_from(row)
            .ok()
            .and_then(|i| self.rows.get(i))
            .map(|d| QString::from(&d.id.to_string()))
            .unwrap_or_default()
    }

    pub fn device_name_at(&self, row: i32) -> QString {
        usize::try_from(row)
            .ok()
            .and_then(|i| self.rows.get(i))
            .map(|d| QString::from(d.shown_name()))
            .unwrap_or_default()
    }

    pub fn role_at(&self, row: i32, role: &QString) -> QVariant {
        usize::try_from(row)
            .ok()
            .and_then(|i| self.rows.get(i))
            .map(|d| role_value(d, &String::from(role)))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use nectarlink_core::{DeviceId, DeviceInfo};

    use super::*;

    fn device(n: u8, name: &str) -> DeviceView {
        DeviceView {
            id: DeviceId([n; 32]),
            info: DeviceInfo {
                name: name.into(),
                kind: DeviceKind::Phone,
                os: "android".into(),
                os_ver: "16".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
                app: None,
            },
            paired_at: i64::from(n),
            link: LinkState::Offline { last_seen: None },
            battery: None,
            power: PowerLevel::Basic,
            reconnect: true,
            removed_by_peer: false,
            bluetooth_only: Default::default(),
            sleeps: false,
            asleep: false,
            proximity: None,
        }
    }

    #[test]
    fn roles_cover_the_device() {
        let mut d = device(5, "Pixel");
        d.link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 7 };
        d.battery = Some(nectarlink_core::Battery {
            level: 64,
            charging: true,
            plugged: Some("usb".into()),
            full_in: Some(42),
            cell_bars: Some(4),
            cell_type: Some("5G".into()),
            wifi_bars: Some(3),
            unplug_at: Some(80),
            plug_in_at: None,
            saver: false,
        });
        d.info.accent = Some(0xFF8A5100);
        d.info.screen = Some(nectarlink_core::ScreenShape {
            v: 1,
            aspect: 0.45,
            corners: None,
            cutouts: Vec::new(),
            cutout_path: None,
        });
        let d = Row::from_device(d);
        assert_eq!(role_value(&d, "name").value::<QString>().map(String::from).as_deref(), Some("Pixel"));
        assert_eq!(role_value(&d, "online").value::<bool>(), Some(true));
        assert_eq!(role_value(&d, "rttMs").value::<i32>(), Some(7));
        assert_eq!(role_value(&d, "battery").value::<i32>(), Some(64));
        assert_eq!(
            role_value(&d, "batteryPlugged").value::<QString>().map(String::from).as_deref(),
            Some("usb")
        );
        assert_eq!(role_value(&d, "batteryFullIn").value::<i32>(), Some(42));
        assert_eq!(role_value(&d, "batteryUnplugAt").value::<i32>(), Some(80));
        assert_eq!(role_value(&d, "batteryPlugInAt").value::<i32>(), Some(-1));
        assert_eq!(role_value(&d, "cellBars").value::<i32>(), Some(4));
        assert_eq!(role_value(&d, "cellType").value::<QString>().map(String::from).as_deref(), Some("5G"));
        assert_eq!(role_value(&d, "wifiBars").value::<i32>(), Some(3));
        assert_eq!(role_value(&d, "accent").value::<QString>().map(String::from).as_deref(), Some("#8A5100"));
        assert!(
            role_value(&d, "screen")
                .value::<QString>()
                .map(String::from)
                .unwrap_or_default()
                .contains("\"aspect\":0.45")
        );
    }

    #[test]
    fn path_role_names_each_way_of_connecting() {
        let path = |link| {
            let mut d = device(1, "Pixel");
            d.link = link;
            role_value(&Row::from_device(d), "path").value::<QString>().map(String::from).unwrap_or_default()
        };
        let online = |path| LinkState::Online { path, rtt_ms: 1 };
        assert_eq!(path(online(ConnectionPath::Lan)), "lan");
        assert_eq!(path(online(ConnectionPath::Usb)), "usb");
        assert_eq!(path(online(ConnectionPath::UsbNetwork)), "usbnet");
        assert_eq!(path(online(ConnectionPath::Relay)), "relay");
        assert_eq!(path(online(ConnectionPath::Bluetooth)), "bluetooth");
        assert_eq!(path(LinkState::Connecting), "connecting");
    }

    #[test]
    fn changed_roles_reports_only_modified_metrics() {
        let mut a = device(5, "Pixel");
        a.link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 7 };
        let mut b = a.clone();
        b.link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 19 };
        let row_a = Row::from_device(a);
        let row_b = Row::from_device_reusing(b, Some(&row_a));
        let roles = changed_roles(&row_a, &row_b);
        assert_eq!(roles.len(), 1);
        assert_eq!(roles.get(0).copied(), Some(role_id("rttMs")));
    }

    #[test]
    fn changed_roles_never_miss_a_role_whose_value_changed() {
        let mut full = device(5, "Pixel");
        full.info.model = Some("Pixel 9".into());
        full.info.accent = Some(0xFF8A5100);
        full.info.screen = Some(nectarlink_core::ScreenShape {
            v: 1,
            aspect: 0.45,
            corners: None,
            cutouts: Vec::new(),
            cutout_path: None,
        });
        full.link = LinkState::Online { path: ConnectionPath::Lan, rtt_ms: 7 };
        full.battery = Some(nectarlink_core::Battery {
            level: 64,
            charging: true,
            plugged: Some("usb".into()),
            full_in: Some(42),
            cell_bars: Some(4),
            cell_type: Some("5G".into()),
            wifi_bars: Some(3),
            unplug_at: None,
            plug_in_at: None,
            saver: false,
        });
        type Change = Box<dyn Fn(&mut DeviceView)>;
        let changes: Vec<(&str, Change)> = vec![
            ("renamed", Box::new(|d: &mut DeviceView| d.info.name = "Pixel 9 Pro".into())),
            ("kind", Box::new(|d: &mut DeviceView| d.info.kind = DeviceKind::Tablet)),
            ("os", Box::new(|d: &mut DeviceView| d.info.os = "ios".into())),
            ("os version", Box::new(|d: &mut DeviceView| d.info.os_ver = "17".into())),
            ("model", Box::new(|d: &mut DeviceView| d.info.model = None)),
            ("accent", Box::new(|d: &mut DeviceView| d.info.accent = None)),
            ("screen", Box::new(|d: &mut DeviceView| d.info.screen = None)),
            (
                "path",
                Box::new(|d: &mut DeviceView| {
                    d.link = LinkState::Online { path: ConnectionPath::Relay, rtt_ms: 7 }
                }),
            ),
            (
                "usb network",
                Box::new(|d: &mut DeviceView| {
                    d.link = LinkState::Online { path: ConnectionPath::UsbNetwork, rtt_ms: 7 }
                }),
            ),
            ("connecting", Box::new(|d: &mut DeviceView| d.link = LinkState::Connecting)),
            (
                "offline",
                Box::new(|d: &mut DeviceView| d.link = LinkState::Offline { last_seen: Some(1_700_000_000) }),
            ),
            ("never seen", Box::new(|d: &mut DeviceView| d.link = LinkState::Offline { last_seen: None })),
            ("no battery", Box::new(|d: &mut DeviceView| d.battery = None)),
            ("level", Box::new(|d: &mut DeviceView| d.battery.as_mut().unwrap().level = 63)),
            ("charging", Box::new(|d: &mut DeviceView| d.battery.as_mut().unwrap().charging = false)),
            ("plugged", Box::new(|d: &mut DeviceView| d.battery.as_mut().unwrap().plugged = None)),
            ("full in", Box::new(|d: &mut DeviceView| d.battery.as_mut().unwrap().full_in = Some(41))),
            ("cell bars", Box::new(|d: &mut DeviceView| d.battery.as_mut().unwrap().cell_bars = Some(2))),
            (
                "cell type",
                Box::new(|d: &mut DeviceView| d.battery.as_mut().unwrap().cell_type = Some("LTE".into())),
            ),
            ("wifi bars", Box::new(|d: &mut DeviceView| d.battery.as_mut().unwrap().wifi_bars = None)),
            ("unplug at", Box::new(|d: &mut DeviceView| d.battery.as_mut().unwrap().unplug_at = Some(85))),
            ("plug in at", Box::new(|d: &mut DeviceView| d.battery.as_mut().unwrap().plug_in_at = Some(20))),
            ("power", Box::new(|d: &mut DeviceView| d.power = PowerLevel::Elevated)),
            ("paired at", Box::new(|d: &mut DeviceView| d.paired_at += 1)),
            ("reconnect", Box::new(|d: &mut DeviceView| d.reconnect = false)),
            ("removed there", Box::new(|d: &mut DeviceView| d.removed_by_peer = true)),
            ("asleep", Box::new(|d: &mut DeviceView| d.asleep = true)),
            ("sleeps", Box::new(|d: &mut DeviceView| d.sleeps = true)),
        ];
        for (what, change) in &changes {
            let mut other = full.clone();
            change(&mut other);
            let (a, b) = (Row::from_device(full.clone()), Row::from_device(other));
            for (old, new) in [(&a, &b), (&b, &a)] {
                let roles = changed_roles(old, new);
                assert!(!roles.is_empty(), "{what}: nothing reported");
                for role in ROLES {
                    if role_value(old, role) != role_value(new, role) {
                        assert!(roles.contains(&role_id(role)), "{what}: {role} changed but wasn't reported");
                    }
                }
            }
        }
        // Nothing changed: no update at all.
        let row = Row::from_device(full.clone());
        assert!(changed_roles(&row, &Row::from_device_reusing(full, Some(&row))).is_empty());
    }
}
