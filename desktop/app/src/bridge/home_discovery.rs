// SPDX-License-Identifier: GPL-3.0-or-later
//! `HomeDiscovery`: what Home and the rail show about the phones beyond the
//! device list: the event-driven Home card summary (unread texts, missed
//! calls, the latest photo), the rail's badges, Continuity Camera, and the
//! LocalSend devices nearby.
//!
//! QML makes it with the main window, not at startup: the badges, the Home
//! summary and LocalSend's copy in the hub live in Rust, and the object shows
//! them once it's there.

use std::{
    pin::Pin,
    sync::{Mutex, OnceLock},
};

use cxx_qt::{CxxQtThread, Threading};
use cxx_qt_lib::QString;
use nectarlink_core::{DeviceId, FeatureState, LinkState};

use super::app::{describe, show_message};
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
        /// Bumped whenever the Home card's summary (unread messages, missed calls,
        /// latest photo) changes for the watched phone.
        #[qproperty(i32, home_summary_revision)]
        /// What the rail's badges show: texts not read here and missed calls
        /// not looked at (for the phone shown), plus active notifications across
        /// all paired phones.
        #[qproperty(i32, unread_messages_badge)]
        #[qproperty(i32, missed_calls_badge)]
        #[qproperty(i32, notifications_badge)]
        /// What's waiting on each device, texts and missed calls together:
        /// `{ "<device ID>": count }`, left out when none.
        #[qproperty(QString, device_badges)]
        /// Continuity Camera state (in-flight request and fallback paste prompt).
        #[qproperty(bool, continuity_camera_busy)]
        #[qproperty(QString, continuity_camera_status)]
        #[qproperty(bool, continuity_paste_prompt_visible)]
        #[qproperty(QString, continuity_paste_prompt_title)]
        #[qproperty(QString, continuity_paste_prompt_body)]
        /// LocalSend LAN sharing state and discovered peers (`[{ id, alias, deviceModel, deviceType, fingerprint, ip, port, protocol }]`).
        #[qproperty(bool, localsend_enabled)]
        #[qproperty(bool, localsend_receiving)]
        #[qproperty(QString, localsend_peers_json)]
        /// Paired devices that answer LocalSend nearby and aren't listed:
        /// they send through NectarLink. The card says so while there are any.
        #[qproperty(i32, localsend_paired_hidden)]
        type HomeDiscovery = super::HomeDiscoveryRust;

        /// Enables or disables LocalSend LAN discovery and file sharing.
        #[qinvokable]
        fn toggle_localsend(self: Pin<&mut HomeDiscovery>, enabled: bool);
        /// Triggers an immediate LocalSend multicast/HTTP discovery announcement.
        #[qinvokable]
        fn refresh_localsend(self: Pin<&mut HomeDiscovery>);
        /// Starts a Continuity Camera capture (`"photo"` or `"scan"`) on the active phone.
        #[qinvokable]
        fn start_continuity_camera(self: &HomeDiscovery, mode: &QString);
        /// Cancels an active Continuity Camera capture request.
        #[qinvokable]
        fn cancel_continuity_camera(self: &HomeDiscovery);
        /// Pastes the captured Continuity Camera image into the current external window.
        #[qinvokable]
        fn confirm_continuity_paste(self: &HomeDiscovery);
        /// Dismisses the missing-window paste confirmation prompt, keeping the image on the clipboard.
        #[qinvokable]
        fn dismiss_continuity_paste(self: &HomeDiscovery);
        /// Tells the event-driven Home summary which phone the Home page is showing (`""` when hidden).
        #[qinvokable]
        fn watch_home_summary(self: &HomeDiscovery, device: &QString);
        /// Counts the rail's badges for this phone ("" for none).
        #[qinvokable]
        #[cxx_name = "watchBadges"]
        fn watch_badges(self: &HomeDiscovery, device: &QString);
        /// The Calls page is showing (or not).
        #[qinvokable]
        #[cxx_name = "setCallsOpen"]
        fn set_calls_open(self: &HomeDiscovery, open: bool);
        /// The Notifications page is on screen (or not): what it shows is looked at (#1104).
        #[qinvokable]
        #[cxx_name = "setNotificationsOpen"]
        fn set_notifications_open(self: &HomeDiscovery, open: bool);
        /// Glanceable Home summary for `device` as JSON.
        #[qinvokable]
        fn home_summary(self: &HomeDiscovery, device: &QString) -> QString;
    }

    impl cxx_qt::Threading for HomeDiscovery {}
    impl cxx_qt::Initialize for HomeDiscovery {}
}

#[derive(Default)]
pub struct HomeDiscoveryRust {
    home_summary_revision: i32,
    unread_messages_badge: i32,
    missed_calls_badge: i32,
    notifications_badge: i32,
    device_badges: QString,
    continuity_camera_busy: bool,
    continuity_camera_status: QString,
    continuity_paste_prompt_visible: bool,
    continuity_paste_prompt_title: QString,
    continuity_paste_prompt_body: QString,
    localsend_enabled: bool,
    localsend_receiving: bool,
    localsend_peers_json: QString,
    localsend_paired_hidden: i32,
}

/// The HomeDiscovery's thread handle while QML has it.
static HOME_DISCOVERY: OnceLock<Mutex<Option<CxxQtThread<qobject::HomeDiscovery>>>> = OnceLock::new();

fn home_discovery() -> Option<CxxQtThread<qobject::HomeDiscovery>> {
    HOME_DISCOVERY.get()?.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// What the rail's badges show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Badges {
    texts: u32,
    missed: u32,
    notifications: u32,
    devices: String,
}

/// The badges as badges.rs last sent them, for a HomeDiscovery QML makes later.
static BADGES: Mutex<Option<Badges>> = Mutex::new(None);

/// Sets the rail's badges (from any thread).
pub(crate) fn show_badges(texts: u32, missed: u32, notifications: u32, devices: &str) {
    let badges = Badges { texts, missed, notifications, devices: devices.to_owned() };
    *BADGES.lock().unwrap_or_else(|e| e.into_inner()) = Some(badges.clone());
    if let Some(qt) = home_discovery() {
        let _ = qt.queue(move |object| object.show_badges(&badges));
    }
}

/// LocalSend's state as the node has it now, copied into the hub, which
/// names LocalSend devices from it (`AppState::name_of`). AppController keeps
/// the copy current whether or not QML has made HomeDiscovery.
pub(super) fn sync_localsend() -> (bool, bool, Vec<nectarlink_core::LocalSendPeer>) {
    let (enabled, receiving, peers) = match core_host::node() {
        Some(node) => (node.localsend_enabled(), node.localsend_receiving(), node.localsend_peers()),
        None => (false, false, Vec::new()),
    };
    core_host::host().hub.update(|s| {
        s.localsend_enabled = enabled;
        s.localsend_receiving = receiving;
        s.localsend_peers = peers.clone();
        Changes::NONE
    });
    (enabled, receiving, peers)
}

impl cxx_qt::Initialize for qobject::HomeDiscovery {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().set_localsend_peers_json(QString::from("[]"));
        self.as_mut().refresh_localsend_state();
        let qt = self.qt_thread();
        super::attach(&HOME_DISCOVERY, qt.clone(), || {
            // What's known now: the main window may open long after startup.
            let badges = BADGES.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(badges) = badges {
                self.as_mut().show_badges(&badges);
            }
            self.as_mut().refresh_continuity();
        });
        super::subscribe(qt.clone(), Changes::CONTINUITY, Self::refresh_continuity);
        super::subscribe(qt, Changes::LOCALSEND | Changes::STATUS, Self::refresh_localsend_state);
    }
}

impl Drop for HomeDiscoveryRust {
    fn drop(&mut self) {
        if let Some(cell) = HOME_DISCOVERY.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
}

impl qobject::HomeDiscovery {
    fn show_badges(mut self: Pin<&mut Self>, badges: &Badges) {
        self.as_mut().set_device_badges(QString::from(&badges.devices));
        self.as_mut().set_unread_messages_badge(badges.texts as i32);
        self.as_mut().set_missed_calls_badge(badges.missed as i32);
        self.as_mut().set_notifications_badge(badges.notifications as i32);
    }

    fn refresh_continuity(mut self: Pin<&mut Self>) {
        let view = crate::continuity_camera::view();
        self.as_mut().set_continuity_camera_busy(view.busy);
        self.as_mut().set_continuity_camera_status(QString::from(&view.status));
        self.as_mut().set_continuity_paste_prompt_visible(view.paste_prompt_visible);
        self.as_mut().set_continuity_paste_prompt_title(QString::from(&view.paste_prompt_title));
        self.as_mut().set_continuity_paste_prompt_body(QString::from(&view.paste_prompt_body));
    }

    fn refresh_localsend_state(mut self: Pin<&mut Self>) {
        let (enabled, receiving, peers) = sync_localsend();
        let json = localsend_peers_json(peers);
        self.as_mut().set_localsend_enabled(enabled);
        self.as_mut().set_localsend_receiving(receiving);
        self.as_mut().set_localsend_peers_json(QString::from(&json));
        let hidden = core_host::node().filter(|_| enabled).map_or(0, |node| node.localsend_paired_hidden());
        self.as_mut().set_localsend_paired_hidden(i32::try_from(hidden).unwrap_or(i32::MAX));
    }

    pub fn toggle_localsend(mut self: Pin<&mut Self>, enabled: bool) {
        if let Some(node) = core_host::node()
            && let Err(e) = node.set_localsend_enabled(enabled)
        {
            show_message(describe(&e));
        }
        self.as_mut().refresh_localsend_state();
        core_host::host().hub.changed(Changes::LOCALSEND);
    }

    pub fn refresh_localsend(mut self: Pin<&mut Self>) {
        if let Some(node) = core_host::node() {
            node.refresh_localsend();
        }
        self.as_mut().refresh_localsend_state();
    }

    pub fn start_continuity_camera(&self, mode: &QString) {
        let idx = super::app::current_device().max(0) as usize;
        crate::continuity_camera::start_for_index(idx, &String::from(mode));
    }

    pub fn cancel_continuity_camera(&self) {
        crate::continuity_camera::cancel();
    }

    pub fn confirm_continuity_paste(&self) {
        crate::continuity_camera::confirm_paste();
    }

    pub fn dismiss_continuity_paste(&self) {
        crate::continuity_camera::dismiss_paste();
    }

    pub fn watch_badges(&self, device: &QString) {
        crate::badges::watch(super::parse_device(device));
    }

    pub fn set_calls_open(&self, open: bool) {
        crate::badges::set_calls_open(open);
    }

    pub fn set_notifications_open(&self, open: bool) {
        crate::badges::set_notifications_open(open);
    }

    pub fn watch_home_summary(&self, device: &QString) {
        watch_home(super::parse_device(device));
    }

    pub fn home_summary(&self, device: &QString) -> QString {
        let Some(id) = super::parse_device(device) else { return QString::default() };
        QString::from(&home_summary_json(id))
    }
}

/// The LocalSend devices nearby, as Home's LocalSend card reads them.
fn localsend_peers_json(peers: Vec<nectarlink_core::LocalSendPeer>) -> String {
    let entries: Vec<serde_json::Value> = peers
        .into_iter()
        .map(|p| {
            serde_json::json!({
                "id": p.id.to_string(),
                "alias": p.alias,
                "deviceModel": p.device_model.unwrap_or_default(),
                "deviceType": p.device_type,
                "fingerprint": p.fingerprint,
                "ip": p.ip,
                "port": p.port,
                "protocol": p.protocol,
            })
        })
        .collect();
    serde_json::Value::Array(entries).to_string()
}

// ---- Event-driven Home card summary (never polled) ----

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct HomeDeviceSummary {
    pub(super) sms_loaded: bool,
    pub(super) sms_busy: bool,
    pub(super) unread_messages: u32,
    pub(super) unread_sender: String,
    pub(super) calls_loaded: bool,
    pub(super) calls_busy: bool,
    pub(super) missed_calls: u32,
    pub(super) missed_caller: String,
    pub(super) photo_loaded: bool,
    pub(super) photo_busy: bool,
    pub(super) photo_id: String,
    pub(super) photo_name: String,
    pub(super) photo_date: i64,
    pub(super) photo_thumb: String,
    pub(super) photo_is_video: bool,
    pub(super) photo_is_screenshot: bool,
}

#[derive(Debug, Default)]
struct HomeSummaryStore {
    watched: Option<DeviceId>,
    devices: std::collections::HashMap<DeviceId, HomeDeviceSummary>,
}

static HOME_SUMMARY: Mutex<Option<HomeSummaryStore>> = Mutex::new(None);

/// The last summary for one device, for owners that only read it.
pub(super) fn device_summary(dev: &DeviceId) -> Option<HomeDeviceSummary> {
    home_store(|s| s.devices.get(dev).cloned())
}

fn home_store<T>(f: impl FnOnce(&mut HomeSummaryStore) -> T) -> T {
    f(HOME_SUMMARY.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// The summary of a phone changed: Home reads it again, and the Shelf, which
/// shows its latest photo, rebuilds while it's open.
fn bump_home_summary() {
    if let Some(qt) = home_discovery() {
        let _ = qt.queue(|mut object| {
            let rev = object.home_summary_revision.wrapping_add(1);
            object.as_mut().set_home_summary_revision(rev);
        });
    }
    super::clipboard_overlays::refresh_shelf_items();
}

/// Lets go of the summaries while the window is closed to the tray.
pub(super) fn release_home_summary() {
    home_store(|s| {
        s.watched = None;
        s.devices.clear();
    });
}

/// An unpaired phone's Home layout (#476) goes with it, here and on disk.
pub(super) fn forget_home_layout(device: &str) {
    if crate::settings::with_home_layouts(|all| all.forget(device)) {
        let forgotten = crate::settings::Settings::update(&core_host::host().data_dir, |s| {
            s.home_layouts.forget(device);
        });
        if let Err(e) = forgotten {
            tracing::warn!(error = %e, "can't forget an unpaired phone's Home layout");
        }
    }
}

fn home_summary_json(device: DeviceId) -> String {
    home_store(|s| {
        let Some(d) = s.devices.get(&device) else { return String::new() };
        serde_json::json!({
            "smsReady": d.sms_loaded,
            "unreadMessages": d.unread_messages,
            "unreadSender": d.unread_sender,
            "callsReady": d.calls_loaded,
            "missedCalls": d.missed_calls,
            "missedCaller": d.missed_caller,
            "photoReady": d.photo_loaded,
            "photoId": d.photo_id,
            "photoName": d.photo_name,
            "photoDate": d.photo_date,
            "photoThumb": d.photo_thumb,
            "photoIsVideo": d.photo_is_video,
            "photoIsScreenshot": d.photo_is_screenshot,
        })
        .to_string()
    })
}

fn watch_home(device: Option<DeviceId>) {
    crate::command_palette::set_preferred_device(device);
    home_store(|s| s.watched = device);
    if let Some(id) = device {
        refresh_home_if_needed(id, false, false, false);
    }
}

pub(crate) fn update_home_sms(device: DeviceId, threads: &[nectarlink_core::SmsThread]) {
    // What was deleted on this PC doesn't count, nor does what is only unread (bold in the list):
    // the new texts, which the phone has a notification for, do.
    let local = crate::messages_local::read(device);
    let unread_of = |t: &nectarlink_core::SmsThread| {
        local.counted_of(&t.id, t.date, t.fresh.map_or(t.unread, |f| f.min(t.unread)))
    };
    let changed = home_store(|s| {
        let entry = s.devices.entry(device).or_default();
        let unread_messages: u32 = threads.iter().map(unread_of).sum();
        let unread_sender =
            threads.iter().find(|t| unread_of(t) > 0).map(crate::messages::title_of).unwrap_or_default();
        let prev = (entry.sms_loaded, entry.unread_messages, entry.unread_sender.clone());
        entry.sms_loaded = true;
        entry.sms_busy = false;
        entry.unread_messages = unread_messages;
        entry.unread_sender = unread_sender;
        prev != (entry.sms_loaded, entry.unread_messages, entry.unread_sender.clone())
    });
    if changed {
        bump_home_summary();
    }
}

pub(crate) fn update_home_calls(device: DeviceId, entries: &[nectarlink_core::CallLogEntry]) {
    let changed = home_store(|s| {
        let entry = s.devices.entry(device).or_default();
        let missed_calls = entries.iter().filter(|e| e.direction == "missed").count() as u32;
        let missed_caller = entries
            .iter()
            .find(|e| e.direction == "missed")
            .map(|e| {
                e.name
                    .clone()
                    .filter(|n| !n.trim().is_empty())
                    .or_else(|| Some(e.number.clone()).filter(|n| !n.is_empty()))
                    // A withheld number comes with no number at all.
                    .unwrap_or_else(|| tr!("Calls", "Unknown caller"))
            })
            .unwrap_or_default();
        let prev = (entry.calls_loaded, entry.missed_calls, entry.missed_caller.clone());
        entry.calls_loaded = true;
        entry.calls_busy = false;
        entry.missed_calls = missed_calls;
        entry.missed_caller = missed_caller;
        prev != (entry.calls_loaded, entry.missed_calls, entry.missed_caller.clone())
    });
    if changed {
        bump_home_summary();
    }
}

pub(crate) fn on_home_event(event: &nectarlink_core::NodeEvent) {
    use nectarlink_core::NodeEvent;
    let watched = home_store(|s| s.watched);
    let shelf_active = super::clipboard_overlays::is_shelf_open();
    match event {
        NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } if watched == Some(*device) => {
            // A new connection reads it all again; another path on the same
            // one only fills in what hasn't loaded yet.
            let news = core_host::link_is_news(device);
            refresh_home_if_needed(*device, news, news, news);
        }
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } => {
            home_store(|s| {
                if let Some(d) = s.devices.get_mut(device) {
                    d.sms_busy = false;
                    d.calls_busy = false;
                    d.photo_busy = false;
                }
            });
        }
        NodeEvent::Capabilities(matrix) if watched == Some(matrix.device) => {
            refresh_home_if_needed(matrix.device, false, false, false);
        }
        NodeEvent::SmsChanged { device, .. } if watched == Some(*device) => {
            refresh_home_if_needed(*device, true, false, false);
        }
        NodeEvent::CallLogChanged { device } if watched == Some(*device) => {
            refresh_home_if_needed(*device, false, true, false);
        }
        NodeEvent::Call { device, call } if watched == Some(*device) && call.state == "ended" => {
            let dev = *device;
            core_host::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(650)).await;
                refresh_home_if_needed(dev, false, true, false);
            });
        }
        NodeEvent::PhotoAdded { device, photo } if watched == Some(*device) || shelf_active => {
            let thumb_url = crate::photos::write_thumb(*device, &photo.id, &photo.thumb)
                .or_else(|| {
                    let p = crate::photos::thumb_path(*device, &photo.id);
                    p.exists().then_some(p)
                })
                .map(|p| crate::icons::file_url(&p))
                .unwrap_or_default();
            home_store(|s| {
                let entry = s.devices.entry(*device).or_default();
                entry.photo_loaded = true;
                entry.photo_busy = false;
                entry.photo_id.clone_from(&photo.id);
                entry.photo_name.clone_from(&photo.name);
                entry.photo_date = photo.taken;
                entry.photo_thumb = thumb_url;
                entry.photo_is_video = photo.id.starts_with("video:");
                entry.photo_is_screenshot = photo.screenshot;
            });
            bump_home_summary();
        }
        NodeEvent::PhotosChanged { device } if watched == Some(*device) || shelf_active => {
            if watched == Some(*device) {
                refresh_home_if_needed(*device, false, false, true);
            } else {
                refresh_shelf_photo_if_needed(*device, true);
            }
        }
        NodeEvent::DeviceRemoved(device) => {
            home_store(|s| {
                s.devices.remove(device);
                if s.watched == Some(*device) {
                    s.watched = None;
                }
            });
        }
        _ => {}
    }
}

/// Fetches the phone's latest photo for the Shelf when it isn't known yet
/// (or `force_photo`).
pub(super) fn refresh_shelf_photo_if_needed(device: DeviceId, force_photo: bool) {
    let (online, photos_avail) = core_host::host().hub.read(|s| {
        let online = s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. }));
        let avail = s.matrices.get(&device).and_then(|m| m.state("files.recent_photos"))
            == Some(FeatureState::Available);
        (online, avail)
    });
    if !online || !photos_avail {
        return;
    }
    let do_photo = home_store(|s| {
        let d = s.devices.entry(device).or_default();
        let should = !d.photo_busy && (force_photo || !d.photo_loaded);
        if should {
            d.photo_busy = true;
        }
        should
    });
    if do_photo {
        spawn_home_photo_fetch(device);
    }
}

fn spawn_home_photo_fetch(device: DeviceId) {
    let Some(node) = core_host::node() else {
        home_store(|s| {
            if let Some(d) = s.devices.get_mut(&device) {
                d.photo_busy = false;
            }
        });
        return;
    };
    core_host::spawn(async move {
        let Ok(items) = crate::photos::list(&node, device, None, None, 1).await else {
            home_store(|s| {
                if let Some(d) = s.devices.get_mut(&device) {
                    d.photo_busy = false;
                }
            });
            return;
        };
        let Some(item) = items.into_iter().next() else {
            home_store(|s| {
                let d = s.devices.entry(device).or_default();
                d.photo_loaded = true;
                d.photo_busy = false;
                d.photo_id.clear();
                d.photo_name.clear();
                d.photo_date = 0;
                d.photo_thumb.clear();
            });
            bump_home_summary();
            return;
        };
        let mut disk_path = crate::photos::thumb_path(device, &item.id);
        if !disk_path.exists()
            && let Ok(thumbs) = node.photo_thumbs(device, vec![item.id.clone()]).await
            && let Some(first) = thumbs.into_iter().next()
            && let Some(saved) = crate::photos::write_thumb(device, &first.id, &first.data)
        {
            disk_path = saved;
        }
        let thumb_url = if disk_path.exists() { crate::icons::file_url(&disk_path) } else { String::new() };
        let lower_name = item.name.to_ascii_lowercase();
        let is_screenshot = lower_name.contains("screenshot")
            || item.album.as_deref().is_some_and(|a| a.to_ascii_lowercase().contains("screenshot"));
        let is_video = item.duration.is_some() || item.id.starts_with("video:");
        home_store(|s| {
            let d = s.devices.entry(device).or_default();
            d.photo_loaded = true;
            d.photo_busy = false;
            d.photo_id = item.id;
            d.photo_name = item.name;
            d.photo_date = item.date;
            d.photo_thumb = thumb_url;
            d.photo_is_video = is_video;
            d.photo_is_screenshot = is_screenshot;
        });
        bump_home_summary();
    });
}

fn refresh_home_if_needed(device: DeviceId, force_sms: bool, force_calls: bool, force_photo: bool) {
    let (online, sms_avail, calls_avail, photos_avail) = core_host::host().hub.read(|s| {
        let online = s.devices.iter().any(|d| d.id == device && matches!(d.link, LinkState::Online { .. }));
        let m = s.matrices.get(&device);
        let avail = |f: &str| m.and_then(|m| m.state(f)) == Some(FeatureState::Available);
        (online, avail("messages.sms"), avail("calls.log"), avail("files.recent_photos"))
    });
    let Some(node) = core_host::node().filter(|_| online) else { return };
    let (do_sms, do_calls, do_photo) = home_store(|s| {
        if s.watched != Some(device) {
            return (false, false, false);
        }
        let d = s.devices.entry(device).or_default();
        let do_sms = sms_avail && !d.sms_busy && (force_sms || !d.sms_loaded);
        let do_calls = calls_avail && !d.calls_busy && (force_calls || !d.calls_loaded);
        let do_photo = photos_avail && !d.photo_busy && (force_photo || !d.photo_loaded);
        if do_sms {
            d.sms_busy = true;
        }
        if do_calls {
            d.calls_busy = true;
        }
        if do_photo {
            d.photo_busy = true;
        }
        (do_sms, do_calls, do_photo)
    });
    if do_sms {
        let node = node.clone();
        core_host::spawn(async move {
            match node.sms_threads(device, 40).await {
                Ok(mut threads) => {
                    crate::messages::drop_cleared_unread(&node, device, &mut threads).await;
                    update_home_sms(device, &threads);
                }
                Err(_) => home_store(|s| {
                    if let Some(d) = s.devices.get_mut(&device) {
                        d.sms_busy = false;
                    }
                }),
            }
        });
    }
    if do_calls {
        let node = node.clone();
        core_host::spawn(async move {
            match node.call_log(device, None, 25).await {
                Ok(entries) => update_home_calls(device, &entries),
                Err(_) => home_store(|s| {
                    if let Some(d) = s.devices.get_mut(&device) {
                        d.calls_busy = false;
                    }
                }),
            }
        });
    }
    if do_photo {
        spawn_home_photo_fetch(device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::pins::{bridge_members, camel, initialize_sets, owned, parse, sorted, sources};

    const SOURCES: &[&str] = &["src/bridge/home_discovery.rs"];

    /// Every property QML reads on HomeDiscovery, with its type.
    const PROPERTIES: &[&str] = &[
        "homeSummaryRevision: i32",
        "unreadMessagesBadge: i32",
        "missedCallsBadge: i32",
        "notificationsBadge: i32",
        "deviceBadges: QString",
        "continuityCameraBusy: bool",
        "continuityCameraStatus: QString",
        "continuityPastePromptVisible: bool",
        "continuityPastePromptTitle: QString",
        "continuityPastePromptBody: QString",
        "localsendEnabled: bool",
        "localsendReceiving: bool",
        "localsendPeersJson: QString",
        "localsendPairedHidden: i32",
    ];

    #[test]
    fn home_discovery_keeps_every_property_qml_reads() {
        let members = bridge_members(&sources(SOURCES));
        assert_eq!(sorted(members.properties), sorted(owned(PROPERTIES)));
    }

    #[test]
    fn home_discovery_keeps_every_invokable_and_signal_qml_calls() {
        let members = bridge_members(&sources(SOURCES));
        let invokables = [
            "toggleLocalsend(bool)",
            "refreshLocalsend()",
            "startContinuityCamera(&QString)",
            "cancelContinuityCamera()",
            "confirmContinuityPaste()",
            "dismissContinuityPaste()",
            "watchHomeSummary(&QString)",
            "watchBadges(&QString)",
            "setCallsOpen(bool)",
            "setNotificationsOpen(bool)",
            "homeSummary(&QString) -> QString",
        ];
        assert_eq!(sorted(members.invokables), sorted(owned(&invokables)));
        assert!(members.signals.is_empty());
    }

    // Before `initialize` runs, every property holds its type's default.
    #[test]
    fn home_discovery_properties_start_empty() {
        let h = HomeDiscoveryRust::default();
        let mut declared = Vec::new();
        for (name, value) in [
            ("device_badges", &h.device_badges),
            ("continuity_camera_status", &h.continuity_camera_status),
            ("continuity_paste_prompt_title", &h.continuity_paste_prompt_title),
            ("continuity_paste_prompt_body", &h.continuity_paste_prompt_body),
            ("localsend_peers_json", &h.localsend_peers_json),
        ] {
            assert_eq!(*value, QString::default(), "{name}");
            declared.push(format!("{}: QString", camel(name)));
        }
        for (name, value) in [
            ("continuity_camera_busy", h.continuity_camera_busy),
            ("continuity_paste_prompt_visible", h.continuity_paste_prompt_visible),
            ("localsend_enabled", h.localsend_enabled),
            ("localsend_receiving", h.localsend_receiving),
        ] {
            assert!(!value, "{name}");
            declared.push(format!("{}: bool", camel(name)));
        }
        for (name, value) in [
            ("home_summary_revision", h.home_summary_revision),
            ("unread_messages_badge", h.unread_messages_badge),
            ("missed_calls_badge", h.missed_calls_badge),
            ("notifications_badge", h.notifications_badge),
            ("localsend_paired_hidden", h.localsend_paired_hidden),
        ] {
            assert_eq!(value, 0, "{name}");
            declared.push(format!("{}: i32", camel(name)));
        }
        assert_eq!(sorted(declared), sorted(owned(PROPERTIES)));
    }

    // What QML sees once `initialize` has run, before any refresh: LocalSend
    // starts with no devices; the badges and Continuity Camera are read from
    // what Rust holds.
    #[test]
    fn home_discovery_initialize_sets_the_start_values_qml_reads() {
        let set = initialize_sets(&sources(SOURCES), "HomeDiscovery");
        assert_eq!(set, vec![("localsend_peers_json".to_owned(), r#"QString::from("[]")"#.to_owned())]);
    }

    // A HomeDiscovery QML makes after badges.rs sent the badges starts with
    // them: show_badges keeps the last ones.
    #[test]
    fn the_last_badges_wait_for_home_discovery() {
        show_badges(2, 1, 4, r#"{"a":3}"#);
        let kept = BADGES.lock().unwrap().clone();
        assert_eq!(
            kept,
            Some(Badges { texts: 2, missed: 1, notifications: 4, devices: r#"{"a":3}"#.to_owned() })
        );
    }

    // Home's cards read HomeDiscovery.homeSummary(device).
    #[test]
    fn home_summary_keeps_the_shape_qml_reads() {
        let device = DeviceId([0xA7; 32]);
        home_store(|s| {
            s.devices.insert(
                device,
                HomeDeviceSummary {
                    sms_loaded: true,
                    sms_busy: false,
                    unread_messages: 3,
                    unread_sender: "Sam".into(),
                    calls_loaded: true,
                    calls_busy: false,
                    missed_calls: 1,
                    missed_caller: "Alex".into(),
                    photo_loaded: true,
                    photo_busy: false,
                    photo_id: "p1".into(),
                    photo_name: "IMG_1.jpg".into(),
                    photo_date: 1_700_000_000,
                    photo_thumb: "data:image/jpeg;base64,AAAA".into(),
                    photo_is_video: false,
                    photo_is_screenshot: true,
                },
            )
        });
        let summary = home_summary_json(device);
        home_store(|s| s.devices.remove(&device));
        assert_eq!(
            parse(&summary),
            serde_json::json!({
                "smsReady": true,
                "unreadMessages": 3,
                "unreadSender": "Sam",
                "callsReady": true,
                "missedCalls": 1,
                "missedCaller": "Alex",
                "photoReady": true,
                "photoId": "p1",
                "photoName": "IMG_1.jpg",
                "photoDate": 1_700_000_000,
                "photoThumb": "data:image/jpeg;base64,AAAA",
                "photoIsVideo": false,
                "photoIsScreenshot": true,
            })
        );
        assert_eq!(home_summary_json(DeviceId([0xA8; 32])), "", "a phone Home hasn't read yet");
    }

    // Home's LocalSend card reads HomeDiscovery.localsendPeersJson.
    #[test]
    fn localsend_peers_keep_the_shape_qml_reads() {
        let id = DeviceId([0x5C; 32]);
        let peer = |device_model: Option<&str>| nectarlink_core::LocalSendPeer {
            id,
            alias: "Nice Mango".into(),
            device_model: device_model.map(Into::into),
            device_type: "mobile".into(),
            fingerprint: "ab12".into(),
            ip: "192.168.1.20".into(),
            port: 53317,
            protocol: "https".into(),
        };
        assert_eq!(
            parse(&localsend_peers_json(vec![peer(Some("Pixel 9")), peer(None)])),
            serde_json::json!([
                {
                    "id": id.to_string(),
                    "alias": "Nice Mango",
                    "deviceModel": "Pixel 9",
                    "deviceType": "mobile",
                    "fingerprint": "ab12",
                    "ip": "192.168.1.20",
                    "port": 53317,
                    "protocol": "https",
                },
                {
                    "id": id.to_string(),
                    "alias": "Nice Mango",
                    "deviceModel": "",
                    "deviceType": "mobile",
                    "fingerprint": "ab12",
                    "ip": "192.168.1.20",
                    "port": 53317,
                    "protocol": "https",
                },
            ])
        );
        assert_eq!(localsend_peers_json(Vec::new()), "[]");
    }
}
