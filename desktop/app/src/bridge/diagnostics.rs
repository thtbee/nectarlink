// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `Diagnostics`: what Settings and the Connection Doctor show about how this
//! PC connects and what it keeps: the Doctor's checks and link test, the
//! relays, this PC's Bluetooth beacon and link, Wake-on-LAN, the logs, and
//! the local data Storage and privacy lists and clears.

use std::pin::Pin;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;
use nectarlink_core::{DeviceId, LinkState};

use super::app::{emit_toast, show_message};
use crate::{core_host, i18n::tr, state::Changes};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// The Connection Doctor's findings, as JSON: [{ id, outcome:
        /// "ok" | "warn" | "fail", title, detail, fix? }].
        #[qproperty(QString, doctor_checks)]
        /// Checking, or fixing.
        #[qproperty(bool, doctor_busy)]
        /// The Doctor's link test results, as JSON: [{ title, detail, ok }],
        /// one per connected device; "" before a test.
        #[qproperty(QString, link_test_results)]
        /// A link test is running.
        #[qproperty(bool, link_test_busy)]
        #[qproperty(QString, relay_probes)]
        #[qproperty(bool, relay_check_busy)]
        /// What this PC's Bluetooth can do for its beacon (#862): "ready",
        /// "broadcasting", "no_adapter", "bt_off", "cant_advertise", or ""
        /// before it's known.
        #[qproperty(QString, pc_beacon)]
        /// Where the Bluetooth link stands (#313): "off", "no_adapter",
        /// "bt_off", "not_paired", "ready", "waiting", "connected", or ""
        /// before it's known.
        #[qproperty(QString, bluetooth_link_status)]
        /// How "Bluetooth only" stands for each phone (#1905), as JSON by its ID:
        /// { on, there, possible } (`bluetooth_link::only_json`).
        #[qproperty(QString, bluetooth_only_phones)]
        /// Where this PC's key is kept, on Linux: "file", "afterRestart" (it moves to
        /// the keyring then), "keyring" or "leaving" (it comes out at the next start);
        /// "" where there's no keyring to switch on.
        #[qproperty(QString, key_place)]
        /// Primary physical adapter used for Wake-on-LAN ("" when none).
        #[qproperty(QString, wake_adapter)]
        /// `"enabled"`, `"disabled"`, `"unknown"`, or `"none"`.
        #[qproperty(QString, wake_state)]
        /// Local storage and retention counts/sizes for Settings → Data & storage, as JSON.
        #[qproperty(QString, data_retention_summary)]
        type Diagnostics = super::DiagnosticsRust;

        /// The Bluetooth link was turned on, or "Turn on Bluetooth": turns
        /// this PC's Bluetooth on if it's off, and looks for phones now.
        #[qinvokable]
        #[cxx_name = "turnOnBluetoothLink"]
        fn turn_on_bluetooth_link(self: &Diagnostics);
        /// "Pair over Bluetooth": opens the system's Bluetooth settings.
        #[qinvokable]
        #[cxx_name = "pairOverBluetooth"]
        fn pair_over_bluetooth(self: &Diagnostics);
        /// Settings is back in front: the Bluetooth link looks again.
        #[qinvokable]
        #[cxx_name = "recheckBluetoothLink"]
        fn recheck_bluetooth_link(self: &Diagnostics);
        /// Reaches a phone over nothing but Bluetooth, or in every way again.
        #[qinvokable]
        #[cxx_name = "setBluetoothOnly"]
        fn set_bluetooth_only(self: &Diagnostics, device: &QString, on: bool);
        /// Opens the Connection Doctor and checks the connection.
        #[qinvokable]
        fn run_doctor(self: Pin<&mut Diagnostics>);
        /// Runs one of the Doctor's fixes ("firewall", "network-settings",
        /// "reconnect"), then checks again.
        #[qinvokable]
        fn doctor_fix(self: Pin<&mut Diagnostics>, fix: &QString);
        /// Measures the round trip and speed to each connected device (#726);
        /// the results land in `link_test_results`.
        #[qinvokable]
        fn test_connection(self: Pin<&mut Diagnostics>);
        /// The folder with the app's logs, as a file URL.
        #[qinvokable]
        fn logs_url(self: &Diagnostics) -> QString;
        /// The end of the app's log, for the log viewer: the lines holding `filter`.
        #[qinvokable]
        #[cxx_name = "findLog"]
        fn find_log(self: &Diagnostics, filter: &QString);
        /// Recomputes `data_retention_summary` from local stores and disk caches.
        #[qinvokable]
        fn refresh_data_retention(self: Pin<&mut Diagnostics>);
        /// Keeps this PC's key in the keyring, or not (Linux). `key_place` follows.
        #[qinvokable]
        fn keep_key_in_keyring(self: &Diagnostics, on: bool);
        #[qinvokable]
        fn relay_snapshot(self: &Diagnostics) -> QString;
        #[qinvokable]
        fn edit_relay(self: &Diagnostics, url: &QString, action: &QString) -> QString;
        #[qinvokable]
        fn check_relays(self: Pin<&mut Diagnostics>);
        #[qinvokable]
        fn network_interfaces(self: &Diagnostics) -> QString;
        #[qinvokable]
        fn select_relay_interface(self: Pin<&mut Diagnostics>, name: &QString) -> QString;
        /// Clears local notification history (in memory, on disk, and cached notification images).
        #[qinvokable]
        fn clear_notification_history(self: Pin<&mut Diagnostics>);
        /// Clears cached SMS/MMS threads, chat threads/messages, and downloaded attachment files.
        #[qinvokable]
        fn clear_message_cache(self: Pin<&mut Diagnostics>);
        /// Clears cached photo thumbnails and viewer files on disk (without touching phone photos).
        #[qinvokable]
        fn clear_photo_thumbnails(self: Pin<&mut Diagnostics>);
        /// Gives back the space that opened files take in the phones' folders. They stay on
        /// the phones.
        #[qinvokable]
        fn free_phone_copies(self: Pin<&mut Diagnostics>);
        /// Clears received file transfer history records (without deleting saved files in Downloads).
        #[qinvokable]
        fn clear_received_file_history(self: Pin<&mut Diagnostics>);
        /// Clears all local histories and caches across all 6 categories while keeping paired devices and settings intact.
        #[qinvokable]
        fn clear_everything(self: Pin<&mut Diagnostics>);

        /// The log's last lines with `filter` in them, for `findLog`.
        #[qsignal]
        #[cxx_name = "logFound"]
        fn log_found(self: Pin<&mut Diagnostics>, filter: QString, text: QString);
        /// Show the Connection Doctor.
        #[qsignal]
        fn doctor_requested(self: Pin<&mut Diagnostics>);
    }

    impl cxx_qt::Threading for Diagnostics {}
    impl cxx_qt::Initialize for Diagnostics {}
}

#[derive(Default)]
pub struct DiagnosticsRust {
    doctor_checks: QString,
    doctor_busy: bool,
    link_test_results: QString,
    link_test_busy: bool,
    relay_probes: QString,
    relay_check_busy: bool,
    relay_check_generation: u64,
    relay_check_task: Option<tokio::task::AbortHandle>,
    pc_beacon: QString,
    bluetooth_link_status: QString,
    bluetooth_only_phones: QString,
    key_place: QString,
    wake_adapter: QString,
    wake_state: QString,
    data_retention_summary: QString,
    retention_refresh: RetentionRefresh,
}

/// The Diagnostics' thread handle while QML has it.
static DIAGNOSTICS: std::sync::OnceLock<std::sync::Mutex<Option<CxxQtThread<qobject::Diagnostics>>>> =
    std::sync::OnceLock::new();

/// Opens the Connection Doctor and checks the connection (any thread), as
/// the Command Palette's "Connection Doctor" does. The main window, which
/// listens for the Doctor, reads Diagnostics, so QML has it by then.
pub(crate) fn run_doctor() {
    let qt = DIAGNOSTICS.get().and_then(|cell| cell.lock().unwrap_or_else(|e| e.into_inner()).clone());
    if let Some(qt) = qt {
        let _ = qt.queue(|object| object.run_doctor());
    }
}

/// Runs a Doctor fix (if any), then the checks, off the UI thread; the
/// findings land in `doctor_checks`.
fn diagnose_in_background(mut object: Pin<&mut qobject::Diagnostics>, fix: Option<String>) {
    if object.doctor_busy {
        return;
    }
    object.as_mut().set_doctor_busy(true);
    let qt = object.qt_thread();
    let spawned = std::thread::Builder::new().name("doctor".into()).spawn(move || {
        if let Some(fix) = fix {
            crate::doctor::fix(&fix);
            // A reconnect needs a moment to show, and so do the phones of an adb just started.
            if fix == "reconnect" || fix == "start-adb" {
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let checks = std::panic::catch_unwind(|| crate::doctor::diagnose(&crate::doctor::gather(), now))
            .unwrap_or_default();
        let json = serde_json::to_string(&checks).unwrap_or_else(|_| "[]".into());
        let _ = qt.queue(move |mut object| {
            object.as_mut().set_doctor_checks(QString::from(&json));
            object.set_doctor_busy(false);
        });
    });
    if spawned.is_err() {
        object.set_doctor_busy(false);
    }
}

#[derive(Default)]
struct RetentionRefresh {
    scheduled: bool,
    running: bool,
    pending: bool,
}

impl RetentionRefresh {
    fn schedule(&mut self) -> bool {
        !std::mem::replace(&mut self.scheduled, true)
    }

    fn start(&mut self) -> bool {
        self.pending = self.running;
        self.running = true;
        !self.pending
    }

    fn finish(&mut self) -> bool {
        self.running = false;
        std::mem::take(&mut self.pending)
    }
}

fn spawn_data_retention_refresh(qt: CxxQtThread<qobject::Diagnostics>) {
    #[cfg(target_os = "linux")]
    core_host::look_for_keyring();
    core_host::spawn(async move {
        let summary = tokio::task::spawn_blocking(compute_data_retention_json).await;
        let _ = qt.queue(move |mut object| {
            if let Ok(summary) = summary {
                let q = QString::from(&summary);
                if *object.data_retention_summary() != q {
                    object.as_mut().set_data_retention_summary(q);
                }
            }
            if object.as_mut().rust_mut().retention_refresh.finish() {
                object.refresh_data_retention();
            }
        });
    });
}

fn compute_data_retention_json() -> String {
    let counts = core_host::node().map(|n| n.data_retention_counts()).unwrap_or_default();
    let (notification_history, notification_history_enabled, transfer_records) =
        core_host::host().hub.read(|s| {
            let finished = s.transfers.iter().filter(|t| t.transfer.state.is_finished()).count();
            (s.history.len(), s.history_enabled, finished)
        });
    let notification_image_bytes = crate::notifications::cached_image_bytes();
    data_retention_json(
        &counts,
        (notification_history, notification_history_enabled, notification_image_bytes),
        transfer_records,
        crate::messages::cache_stats(),
        crate::photos::cache_stats(),
        crate::storage::copies_here(),
    )
}

/// What Storage and privacy lists, as QML reads it: the core's counts, then
/// notification history (count, on, image bytes), finished transfers, cached
/// texts (threads, messages, attachment bytes), photo thumbnails (files, bytes) and the
/// phones' files that are downloaded in their folders (files, bytes).
fn data_retention_json(
    counts: &nectarlink_core::DataRetentionCounts,
    (notification_history, notification_history_enabled, notification_image_bytes): (usize, bool, u64),
    transfer_records: usize,
    (cached_sms_threads, cached_sms_messages, message_attachment_bytes): (usize, usize, u64),
    (photo_thumb_files, photo_thumb_bytes): (usize, u64),
    (phone_copies, phone_copy_bytes): (usize, u64),
) -> String {
    serde_json::json!({
        "clipboardItems": counts.clipboard_items,
        "clipboardBytes": counts.clipboard_bytes,
        "timelineItems": counts.timeline_items,
        "timelineRetentionDays": counts.timeline_retention_days,
        "notificationHistory": notification_history,
        "notificationHistoryEnabled": notification_history_enabled,
        "notificationImageBytes": notification_image_bytes,
        "chatThreads": counts.chat_threads,
        "chatMessages": counts.chat_messages,
        "cachedSmsThreads": cached_sms_threads,
        "cachedSmsMessages": cached_sms_messages,
        "messageAttachmentBytes": message_attachment_bytes,
        "photoThumbFiles": photo_thumb_files,
        "photoThumbBytes": photo_thumb_bytes,
        "phoneCopies": phone_copies,
        "phoneCopyBytes": phone_copy_bytes,
        "receivedFileRecords": counts.received_file_records as usize + transfer_records,
    })
    .to_string()
}

impl cxx_qt::Initialize for qobject::Diagnostics {
    fn initialize(mut self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("Diagnostics");
        // What's known now: QML may make this long after startup.
        self.as_mut().refresh();
        let qt = self.qt_thread();
        *DIAGNOSTICS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()) =
            Some(qt.clone());
        // What AppController's refresh listened to when it set these.
        super::subscribe(
            qt.clone(),
            Changes::STATUS
                | Changes::DEVICES
                | Changes::CAPABILITIES
                | Changes::RINGING
                | Changes::REMOTE
                | Changes::TOGGLES
                | Changes::QUEUE,
            Self::refresh,
        );
        // Listen to retention-affecting changes, but only refresh while Settings is
        // open (SettingsPage refreshes on demand when opened).
        super::subscribe(
            qt,
            Changes::DATA_RETENTION
                | Changes::CLIPBOARD
                | Changes::TIMELINE
                | Changes::HISTORY
                | Changes::MESSAGES
                | Changes::PHOTOS,
            |mut object| {
                if super::app::settings_page_shown()
                    && object.as_mut().rust_mut().retention_refresh.schedule()
                {
                    let qt = object.qt_thread();
                    core_host::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                        let _ = qt.queue(|mut object| {
                            object.as_mut().rust_mut().retention_refresh.scheduled = false;
                            if super::app::settings_page_shown() {
                                object.refresh_data_retention();
                            }
                        });
                    });
                }
            },
        );
    }
}

impl Drop for DiagnosticsRust {
    fn drop(&mut self) {
        if let Some(cell) = DIAGNOSTICS.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
}

impl qobject::Diagnostics {
    /// This PC's beacon, its Bluetooth link and Wake-on-LAN, as the hub has them.
    fn refresh(mut self: Pin<&mut Self>) {
        let hub = &core_host::host().hub;
        let pc_beacon = hub.read(|s| s.own_beacon.map_or("", |b| b.as_str()));
        self.as_mut().set_pc_beacon(QString::from(pc_beacon));
        let bluetooth_link = hub.read(|s| s.bluetooth_link.map_or("", |b| b.as_str()));
        self.as_mut().set_bluetooth_link_status(QString::from(bluetooth_link));
        let only = hub.read(crate::bluetooth_link::only_json);
        self.as_mut().set_bluetooth_only_phones(QString::from(&only));
        self.as_mut().set_key_place(QString::from(core_host::key_place()));
        let (wake_adapter, wake_state) =
            hub.read(|s| (s.wake.primary().map(|a| a.label.clone()).unwrap_or_default(), s.wake.state_str()));
        self.as_mut().set_wake_adapter(QString::from(&wake_adapter));
        self.as_mut().set_wake_state(QString::from(wake_state));
    }

    pub fn keep_key_in_keyring(&self, on: bool) {
        #[cfg(target_os = "linux")]
        core_host::keep_key_in_keyring(on);
        #[cfg(not(target_os = "linux"))]
        let _ = on;
    }

    pub fn turn_on_bluetooth_link(&self) {
        crate::bluetooth_link::turn_on();
    }

    pub fn pair_over_bluetooth(&self) {
        crate::bluetooth_link::pair();
    }

    pub fn recheck_bluetooth_link(&self) {
        crate::bluetooth_link::poke();
    }

    pub fn set_bluetooth_only(&self, device: &QString, on: bool) {
        let (Some(id), Some(node)) = (super::parse_device(device), core_host::node()) else { return };
        if let Err(e) = node.set_bluetooth_only(id, on) {
            show_message(super::app::describe(&e));
        }
        // It's tried at once, not after the wait an earlier try left.
        crate::bluetooth_link::poke();
    }

    pub fn run_doctor(mut self: Pin<&mut Self>) {
        self.as_mut().doctor_requested();
        // A test from an earlier visit says nothing about now.
        if !*self.link_test_busy() {
            self.as_mut().set_link_test_results(QString::default());
        }
        diagnose_in_background(self, None);
    }

    pub fn doctor_fix(self: Pin<&mut Self>, fix: &QString) {
        diagnose_in_background(self, Some(String::from(fix)));
    }

    pub fn test_connection(mut self: Pin<&mut Self>) {
        if *self.link_test_busy() {
            return;
        }
        let Some(node) = core_host::node() else { return };
        let devices: Vec<(DeviceId, String)> = core_host::host().hub.read(|s| {
            s.devices
                .iter()
                .filter(|d| matches!(d.link, LinkState::Online { .. }))
                .map(|d| (d.id, s.name_of(&d.id).unwrap_or_else(|| d.info.name.clone())))
                .collect()
        });
        self.as_mut().set_link_test_busy(true);
        let qt = self.qt_thread();
        core_host::spawn(async move {
            let mut rows = Vec::with_capacity(devices.len().max(1));
            // One device at a time: each test fills the link for a moment.
            for (id, name) in &devices {
                rows.push(crate::doctor::link_test_row(name, &node.link_test(*id, false).await));
            }
            if rows.is_empty() {
                rows.push(crate::doctor::no_device_to_test());
            }
            let json = serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into());
            let _ = qt.queue(move |mut object| {
                object.as_mut().set_link_test_results(QString::from(&json));
                object.set_link_test_busy(false);
            });
        });
    }

    pub fn find_log(&self, filter: &QString) {
        // Up to 4 MB of files: not on the GUI thread.
        let qt = self.qt_thread();
        let filter = String::from(filter);
        nectarlink_core::threads::spawn("log-viewer", move || {
            let text = crate::logging::tail(&filter);
            let _ = qt.queue(move |object| object.log_found(QString::from(&filter), QString::from(&text)));
        });
    }

    pub fn logs_url(&self) -> QString {
        let dir = crate::logging::logs_dir(&core_host::host().data_dir);
        QString::from(&crate::icons::file_url(&dir))
    }

    pub fn refresh_data_retention(mut self: Pin<&mut Self>) {
        if self.as_mut().rust_mut().retention_refresh.start() {
            spawn_data_retention_refresh(self.qt_thread());
        }
    }

    pub fn relay_snapshot(&self) -> QString {
        let json = core_host::node().and_then(|node| serde_json::to_string(&node.relay_snapshot()).ok());
        QString::from(json.as_deref().unwrap_or("null"))
    }

    pub fn edit_relay(&self, url: &QString, action: &QString) -> QString {
        use nectarlink_core::relays::{RelayEdit, RelayEditError};
        let Some(node) = core_host::node() else {
            return QString::from("unavailable");
        };
        let action = match action.to_string().as_str() {
            "add" => RelayEdit::Add,
            "enable" => RelayEdit::Enable,
            "disable" => RelayEdit::Disable,
            "remove" => RelayEdit::Remove,
            _ => return QString::from("failed"),
        };
        match node.edit_relay(&url.to_string(), action) {
            Ok(()) => QString::default(),
            Err(RelayEditError::InvalidAddress) => QString::from("invalid"),
            Err(RelayEditError::Duplicate) => QString::from("duplicate"),
            Err(RelayEditError::Limit) => QString::from("limit"),
            Err(err) => {
                tracing::warn!(%err, "can't save relay settings");
                QString::from("failed")
            }
        }
    }

    pub fn network_interfaces(&self) -> QString {
        #[cfg(target_os = "linux")]
        {
            let interfaces = nectarlink_core::direct_network::network_interfaces();
            let json = serde_json::to_string(&interfaces).ok();
            QString::from(json.as_deref().unwrap_or("[]"))
        }
        #[cfg(not(target_os = "linux"))]
        QString::from("[]")
    }

    pub fn select_relay_interface(self: Pin<&mut Self>, name: &QString) -> QString {
        #[cfg(target_os = "linux")]
        {
            let Some(node) = core_host::node() else { return QString::from("failed") };
            match node.set_relay_interface(&name.to_string()) {
                Ok(true) => {
                    self.start_relay_check(node);
                    QString::from("applied")
                }
                Ok(false) => QString::from("restart"),
                Err(error) => {
                    tracing::warn!(%error, "could not select relay network interface");
                    QString::from("failed")
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (self, name);
            QString::from("failed")
        }
    }

    pub fn check_relays(self: Pin<&mut Self>) {
        if *self.relay_check_busy() {
            return;
        }
        let Some(node) = core_host::node() else { return };
        self.start_relay_check(node);
    }

    fn start_relay_check(mut self: Pin<&mut Self>, node: nectarlink_core::Node) {
        if let Some(task) = self.as_mut().rust_mut().relay_check_task.take() {
            task.abort();
        }
        let generation = self.rust().relay_check_generation.wrapping_add(1);
        self.as_mut().rust_mut().relay_check_generation = generation;
        self.as_mut().set_relay_probes(QString::default());
        self.as_mut().set_relay_check_busy(true);
        let qt = self.qt_thread();
        let task = core_host::host().runtime.spawn(async move {
            let results = serde_json::to_string(&node.check_relays().await).unwrap_or_default();
            let _ = qt.queue(move |mut object| {
                if object.rust().relay_check_generation != generation {
                    return;
                }
                object.as_mut().set_relay_probes(QString::from(&results));
                object.as_mut().set_relay_check_busy(false);
            });
        });
        self.as_mut().rust_mut().relay_check_task = Some(task.abort_handle());
    }

    pub fn clear_notification_history(self: Pin<&mut Self>) {
        core_host::host().hub.update(|s| s.clear_notification_history() | Changes::DATA_RETENTION);
        self.clear_away(crate::notification_store::clear_disk);
    }

    /// Runs `clear` away from the GUI thread (it empties whole folders), then
    /// has the sizes worked out again.
    fn clear_away(&self, clear: impl FnOnce() + Send + 'static) {
        static CLEAR: crate::worker::Worker = crate::worker::Worker::new("clear-data");
        let qt = self.qt_thread();
        CLEAR.run(move || {
            clear();
            core_host::host().hub.changed(Changes::DATA_RETENTION);
            let _ = qt.queue(|object| object.refresh_data_retention());
        });
    }

    pub fn clear_message_cache(self: Pin<&mut Self>) {
        self.clear_away(|| {
            if let Some(Err(e)) = core_host::node().map(|node| node.clear_message_cache()) {
                tracing::warn!(error = %e, "can't clear the message cache");
                show_message(tr!("App", "Some messages couldn't be cleared. Try again."));
            }
            crate::messages::clear_cache();
        });
    }

    pub fn clear_photo_thumbnails(self: Pin<&mut Self>) {
        self.clear_away(crate::photos::clear_cache);
    }

    pub fn free_phone_copies(self: Pin<&mut Self>) {
        self.clear_away(|| {
            if !crate::storage::free_copies() {
                show_message(tr!(
                    "App",
                    "Some files keep their copy here for now: the phone isn't connected, or a program has them open."
                ));
            }
        });
    }

    pub fn clear_received_file_history(self: Pin<&mut Self>) {
        self.clear_away(|| {
            if let Some(Err(e)) = core_host::node().map(|node| node.clear_received_file_history()) {
                tracing::warn!(error = %e, "can't clear the received file history");
                show_message(tr!("App", "The received file history couldn't be cleared. Try again."));
            }
            core_host::host()
                .hub
                .update(|s| s.clear_transfer_history() | Changes::TIMELINE | Changes::DATA_RETENTION);
        });
    }

    pub fn clear_everything(self: Pin<&mut Self>) {
        self.clear_away(|| {
            let failed = match core_host::node().map(|node| node.clear_all_local_data()) {
                Some(Err(e)) => {
                    tracing::warn!(error = %e, "can't clear local data");
                    true
                }
                _ => false,
            };
            crate::clipboard::clear_history();
            core_host::host().hub.update(|s| {
                s.clear_notification_history()
                    | s.clear_transfer_history()
                    | Changes::CLIPBOARD
                    | Changes::TIMELINE
                    | Changes::DATA_RETENTION
            });
            crate::notification_store::clear_disk();
            crate::conversation_marks::clear(&core_host::host().data_dir);
            crate::agents::clear_activity();
            crate::messages::clear_cache();
            crate::photos::clear_cache();
            crate::calls::clear_photos();
            crate::media::clear_art();
            crate::chat_paste::sweep(std::time::Duration::ZERO);
            if failed {
                show_message(tr!("App", "Some history couldn't be cleared. Try again."));
            } else {
                emit_toast(tr!("App", "Cleared all local history and caches"));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::pins::parse;

    // The Connection Doctor reads Diagnostics.doctorChecks, which
    // diagnose_in_background writes as serde writes the doctor's checks.
    #[test]
    fn doctor_checks_keep_the_shape_qml_reads() {
        use crate::doctor::{Check, Outcome};
        let _: fn(&crate::doctor::Facts, i64) -> Vec<Check> = crate::doctor::diagnose;
        let check = |id: &str, outcome: Outcome, fix: Option<&'static str>| Check {
            id: id.into(),
            outcome,
            title: "Title".into(),
            detail: "Detail".into(),
            fix,
        };
        let checks = [
            check("a", Outcome::Fail, Some("firewall")),
            check("b", Outcome::Warn, None),
            check("c", Outcome::Ok, None),
        ];
        assert_eq!(
            parse(&serde_json::to_string(&checks).unwrap()),
            serde_json::json!([
                { "id": "a", "outcome": "fail", "title": "Title", "detail": "Detail", "fix": "firewall" },
                { "id": "b", "outcome": "warn", "title": "Title", "detail": "Detail" },
                { "id": "c", "outcome": "ok", "title": "Title", "detail": "Detail" },
            ])
        );
    }

    // The Doctor's link test reads Diagnostics.linkTestResults, which
    // test_connection writes as serde writes the doctor's rows.
    #[test]
    fn link_test_results_keep_the_shape_qml_reads() {
        use crate::doctor::LinkTestRow;
        let _: fn(&str, &nectarlink_core::Result<nectarlink_core::LinkTest>) -> LinkTestRow =
            crate::doctor::link_test_row;
        let rows = [
            LinkTestRow { title: "Pixel 9".into(), detail: "On this network".into(), ok: true },
            crate::doctor::no_device_to_test(),
        ];
        assert_eq!(
            parse(&serde_json::to_string(&rows).unwrap()),
            serde_json::json!([
                { "title": "Pixel 9", "detail": "On this network", "ok": true },
                { "title": "No phone is connected", "detail": "Connect your phone, then test again.", "ok": false },
            ])
        );
    }

    #[test]
    fn retention_bursts_schedule_one_walk_and_one_catch_up() {
        let mut refresh = RetentionRefresh::default();
        assert!(refresh.schedule());
        assert!(refresh.start());
        for _ in 0..100 {
            assert!(!refresh.schedule());
            assert!(!refresh.start());
        }
        assert!(refresh.finish());
        assert!(refresh.start());
        assert!(!refresh.finish());
    }

    // Settings' Storage and privacy reads Diagnostics.dataRetentionSummary.
    #[test]
    fn data_retention_keeps_the_shape_qml_reads() {
        let counts = nectarlink_core::DataRetentionCounts {
            clipboard_items: 4,
            clipboard_bytes: 2048,
            timeline_items: 12,
            timeline_retention_days: 30,
            chat_threads: 2,
            chat_messages: 9,
            received_file_records: 5,
        };
        assert_eq!(
            parse(&data_retention_json(&counts, (7, true, 4096), 3, (6, 120, 8192), (10, 65536), (3, 70))),
            serde_json::json!({
                "clipboardItems": 4,
                "clipboardBytes": 2048,
                "timelineItems": 12,
                "timelineRetentionDays": 30,
                "notificationHistory": 7,
                "notificationHistoryEnabled": true,
                "notificationImageBytes": 4096,
                "chatThreads": 2,
                "chatMessages": 9,
                "cachedSmsThreads": 6,
                "cachedSmsMessages": 120,
                "messageAttachmentBytes": 8192,
                "photoThumbFiles": 10,
                "photoThumbBytes": 65536,
                "phoneCopies": 3,
                "phoneCopyBytes": 70,
                // The core's received files and the finished transfers here.
                "receivedFileRecords": 8,
            })
        );
    }

    // The relay sheet reads Diagnostics.relaySnapshot() and relayProbes,
    // which are the core's types as serde writes them.
    #[test]
    fn relay_snapshot_and_probes_keep_the_shape_qml_reads() {
        use nectarlink_core::relays::{
            HomeRelay, RelayProbe, RelayRegion, RelayRoute, RelayServer, RelaySnapshot,
        };
        let url = "https://relay.example.net/";
        let snapshot = RelaySnapshot {
            servers: vec![RelayServer {
                url: url.into(),
                provider: "number 0".into(),
                region: RelayRegion::Europe,
                enabled: true,
            }],
            home: vec![HomeRelay { url: url.into(), connected: true, failed: false }],
            routes: vec![RelayRoute { device: "Pixel 9".into(), url: url.into() }],
        };
        assert_eq!(
            serde_json::to_value(&snapshot).unwrap(),
            serde_json::json!({
                "servers": [{ "url": url, "provider": "number 0", "region": "europe", "enabled": true }],
                "home": [{ "url": url, "connected": true, "failed": false }],
                "routes": [{ "device": "Pixel 9", "url": url }],
            })
        );
        let regions = [
            RelayRegion::NorthAmericaEast,
            RelayRegion::NorthAmericaWest,
            RelayRegion::Europe,
            RelayRegion::AsiaPacific,
            RelayRegion::Custom,
        ]
        .map(|r| serde_json::to_value(r).unwrap());
        assert_eq!(
            regions,
            ["north_america_east", "north_america_west", "europe", "asia_pacific", "custom"]
                .map(serde_json::Value::from)
        );
        let probes = vec![
            RelayProbe { url: url.into(), rtt_ms: Some(42), timed_out: false },
            RelayProbe { url: url.into(), rtt_ms: None, timed_out: true },
        ];
        assert_eq!(
            serde_json::to_value(&probes).unwrap(),
            serde_json::json!([
                { "url": url, "rtt_ms": 42, "timed_out": false },
                { "url": url, "rtt_ms": null, "timed_out": true },
            ])
        );
    }
}
