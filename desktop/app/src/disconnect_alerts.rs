// SPDX-License-Identifier: GPL-3.0-or-later
//! Disconnect alerts (#1245): an optional PC notification when a connected
//! phone disconnects and stays disconnected past a short debounce, so brief
//! reconnect blips and app quits stay quiet.

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use nectarlink_core::{DeviceId, LinkState, NodeEvent};

use crate::{
    core_host,
    i18n::tr,
    link_change::LinkChange,
    platform::toast::{self, Toast},
};

/// The toast "device" for disconnect alerts; their key is the phone's ID.
pub const TOAST_GROUP: &str = "disconnect";

/// How long a phone stays offline before we show a disconnect notification,
/// so a brief Wi-Fi/USB handoff or reconnect blip doesn't pop up.
const DEBOUNCE: Duration = Duration::from_secs(5);

static ENABLED: AtomicBool = AtomicBool::new(false);
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
static TRACKER: Mutex<Option<Tracker>> = Mutex::new(None);

fn tracker<T>(f: impl FnOnce(&mut Tracker) -> T) -> T {
    f(TRACKER.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Tracker::default))
}

/// Turns disconnect alerts on or off. Turning them off cancels any pending
/// debounced notifications.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if !on {
        tracker(Tracker::clear);
    }
}

/// Stops any pending or future disconnect alerts while NectarLink quits.
pub fn shutdown() {
    SHUTTING_DOWN.store(true, Ordering::Release);
    tracker(Tracker::clear);
}

fn quitting() -> bool {
    SHUTTING_DOWN.load(Ordering::Acquire)
        || crate::bridge::app::is_quit_requested()
        || crate::bridge::native::ffi::app_quit_in_progress()
}

/// Tracks pending debounced disconnects per device.
#[derive(Debug, Default)]
struct Tracker {
    next_seq: u64,
    pending: HashMap<DeviceId, u64>,
}

impl Tracker {
    fn schedule(&mut self, device: DeviceId) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        let seq = self.next_seq;
        self.pending.insert(device, seq);
        seq
    }

    fn cancel(&mut self, device: &DeviceId) -> bool {
        self.pending.remove(device).is_some()
    }

    fn take_if_current(&mut self, device: &DeviceId, seq: u64) -> bool {
        if self.pending.get(device) == Some(&seq) {
            self.pending.remove(device);
            true
        } else {
            false
        }
    }

    fn clear(&mut self) {
        self.pending.clear();
    }
}

/// Whether a link transition should arm a debounced disconnect alert.
fn should_schedule(enabled: bool, quitting: bool, is_pc: bool, change: LinkChange) -> bool {
    enabled && !quitting && !is_pc && change == LinkChange::Disconnected
}

/// Whether a debounced disconnect alert should still show when its timer fires.
fn should_fire(enabled: bool, quitting: bool, is_pc: bool, is_online: bool) -> bool {
    enabled && !quitting && !is_pc && !is_online
}

fn build_toast(device: DeviceId, name: &str) -> Toast {
    let display =
        if name.trim().is_empty() { tr!("DisconnectAlerts", "Your phone") } else { name.to_owned() };
    Toast {
        device: TOAST_GROUP.into(),
        key: device.to_string(),
        title: tr!("DisconnectAlerts", "%1 disconnected", display),
        body: tr!("DisconnectAlerts", "Lost connection to this PC."),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        persistent: false,
        silent: false,
        progress: None,
        call: false,
    }
}

/// Handles non-link device events: unpairing a device cancels any pending
/// disconnect alert and clears any existing disconnect toast for it.
pub fn on_event(event: &NodeEvent) {
    if let NodeEvent::DeviceRemoved(device) = event {
        tracker(|t| t.cancel(device));
        toast::remove(TOAST_GROUP, &device.to_string());
    }
}

/// Follows [`LinkTracker`] transitions for `device`.
pub fn on_link_change(device: DeviceId, change: LinkChange) {
    match change {
        LinkChange::Connected | LinkChange::Moved => {
            tracker(|t| t.cancel(&device));
            toast::remove(TOAST_GROUP, &device.to_string());
        }
        LinkChange::Disconnected => {
            let enabled = ENABLED.load(Ordering::Relaxed);
            if !enabled || quitting() {
                return;
            }
            let Some(host) = core_host::try_host() else { return };
            let Some(is_pc) = host.hub.read(|s| s.device(&device).map(|d| d.is_pc())) else {
                return;
            };
            if !should_schedule(enabled, quitting(), is_pc, change) {
                return;
            }
            let seq = tracker(|t| t.schedule(device));
            core_host::spawn(async move {
                tokio::time::sleep(DEBOUNCE).await;
                fire_if_still_disconnected(device, seq);
            });
        }
        LinkChange::RoundTrip | LinkChange::StillOffline => {}
    }
}

fn fire_if_still_disconnected(device: DeviceId, seq: u64) {
    let enabled = ENABLED.load(Ordering::Relaxed);
    let is_quitting = quitting();
    if !enabled || is_quitting {
        tracker(|t| t.take_if_current(&device, seq));
        return;
    }
    if !tracker(|t| t.take_if_current(&device, seq)) {
        return;
    }
    let Some(host) = core_host::try_host() else { return };
    let state = host.hub.read(|s| {
        let d = s.device(&device)?;
        let online = matches!(d.link, LinkState::Online { .. });
        let name = s.name_of(&device).unwrap_or_else(|| d.info.name.clone());
        Some((d.is_pc(), online, name))
    });
    let Some((is_pc, is_online, name)) = state else { return };
    if !should_fire(enabled, is_quitting, is_pc, is_online) {
        return;
    }
    toast::show(build_toast(device, &name));
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    const PHONE: DeviceId = DeviceId([0x42; 32]);
    const OTHER: DeviceId = DeviceId([0x43; 32]);

    #[test]
    fn only_a_real_phone_disconnect_when_enabled_and_not_quitting_schedules() {
        assert!(should_schedule(true, false, false, LinkChange::Disconnected));
        assert!(!should_schedule(false, false, false, LinkChange::Disconnected), "setting off");
        assert!(!should_schedule(true, true, false, LinkChange::Disconnected), "app quitting");
        assert!(!should_schedule(true, false, true, LinkChange::Disconnected), "paired PC, not phone");
        assert!(!should_schedule(true, false, false, LinkChange::StillOffline), "already offline at start");
        assert!(!should_schedule(true, false, false, LinkChange::Connected));
        assert!(!should_schedule(true, false, false, LinkChange::Moved), "path handoff is not disconnect");
        assert!(!should_schedule(true, false, false, LinkChange::RoundTrip));
    }

    #[test]
    fn fire_check_requires_enabled_not_quitting_phone_and_still_offline() {
        assert!(should_fire(true, false, false, false));
        assert!(!should_fire(false, false, false, false), "turned off during debounce");
        assert!(!should_fire(true, true, false, false), "started quitting during debounce");
        assert!(!should_fire(true, false, true, false), "paired PC");
        assert!(!should_fire(true, false, false, true), "reconnected before firing");
    }

    #[test]
    fn reconnect_blip_cancels_the_pending_disconnect() {
        let mut t = Tracker::default();
        let seq = t.schedule(PHONE);
        assert!(t.cancel(&PHONE));
        assert!(!t.take_if_current(&PHONE, seq), "reconnected in time");
    }

    #[test]
    fn a_newer_disconnect_supersedes_an_older_timer() {
        let mut t = Tracker::default();
        let first = t.schedule(PHONE);
        let second = t.schedule(PHONE);
        assert_ne!(first, second);
        assert!(!t.take_if_current(&PHONE, first), "stale timer does not fire");
        assert!(t.take_if_current(&PHONE, second), "latest timer fires once");
        assert!(!t.take_if_current(&PHONE, second), "cannot fire twice");
    }

    #[test]
    fn clear_cancels_every_pending_device() {
        let mut t = Tracker::default();
        let a = t.schedule(PHONE);
        let b = t.schedule(OTHER);
        t.clear();
        assert!(!t.take_if_current(&PHONE, a));
        assert!(!t.take_if_current(&OTHER, b));
    }

    #[test]
    fn toast_uses_its_own_group_and_phone_name() {
        let t = build_toast(PHONE, "Pixel 9");
        assert_eq!(t.device, TOAST_GROUP);
        assert_eq!(t.key, PHONE.to_string());
        assert!(t.device.parse::<DeviceId>().is_err(), "can't be taken for a phone device ID");
        assert_eq!(t.title, "Pixel 9 disconnected");
        assert_eq!(t.body, "Lost connection to this PC.");

        let unnamed = build_toast(PHONE, "   ");
        assert_eq!(unnamed.title, "Your phone disconnected");
    }

    #[tokio::test]
    async fn debounced_task_skips_when_cancelled_and_fires_when_still_disconnected() {
        let tracker = Arc::new(Mutex::new(Tracker::default()));

        // Short reconnect blip: cancelled before the timer wakes.
        let seq1 = tracker.lock().unwrap().schedule(PHONE);
        let t1 = tracker.clone();
        let task1 = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            t1.lock().unwrap().take_if_current(&PHONE, seq1)
        });
        tokio::time::sleep(Duration::from_millis(5)).await;
        tracker.lock().unwrap().cancel(&PHONE);
        assert!(!task1.await.unwrap(), "blip cancelled before debounce elapsed");

        // Sustained disconnect: stays pending until the timer wakes.
        let seq2 = tracker.lock().unwrap().schedule(PHONE);
        let t2 = tracker.clone();
        let task2 = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            t2.lock().unwrap().take_if_current(&PHONE, seq2)
        });
        assert!(task2.await.unwrap(), "sustained disconnect fires after debounce");
    }
}
