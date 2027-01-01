// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Phones that sleep: iOS suspends an iPhone's app whenever it isn't open, so
//! an iPhone leaves many times a day without anything being wrong. The core
//! works out which device is asleep (`PairedDevice::asleep`); this is what
//! the app says and does about it.

use std::sync::Mutex;

use nectarlink_core::{DeviceId, NodeEvent, QueueItem, QueueKind};

use crate::{
    core_host,
    i18n::tr,
    platform::toast::{self, Toast},
};

/// The toast "device" for things that waited too long; their key is the
/// queued item's ID.
pub const TOAST_GROUP: &str = "waited";
/// The "Send again" toast action.
pub const ACTION_AGAIN: &str = "again";

/// Whether `device` sleeps whenever its app isn't open, connected or not: its
/// coming and going says nothing about where it is.
pub fn sleeps(device: &DeviceId) -> bool {
    #[cfg(test)]
    if SLEEPERS.with(|s| s.borrow().contains(device)) {
        return true;
    }
    let known = core_host::try_host()
        .is_some_and(|host| host.hub.read(|s| s.device(device).is_some_and(|d| d.sleeps)));
    // One paired a moment ago says so in its first greeting.
    known
        || core_host::node()
            .is_some_and(|node| node.peer_offers(*device, nectarlink_protocol::capabilities::PRESENCE_SLEEPS))
}

/// The name of `device` if it's asleep now.
pub fn asleep(device: &DeviceId) -> Option<String> {
    core_host::try_host()?.hub.read(|s| {
        let view = s.device(device).filter(|d| d.asleep)?;
        Some(s.name_of(device).unwrap_or_else(|| view.info.name.clone()))
    })
}

/// What a command that needs `name` awake says.
pub fn wake_it(name: &str) -> String {
    tr!("Errors", "%1 is asleep. Open NectarLink on it and try again.", name)
}

/// What's said when something is queued for `name`, which is asleep.
pub fn sends_when_opened(name: &str) -> String {
    tr!("SendTo", "%1 is asleep. Sends when you open NectarLink on it.", name)
}

/// What's said when something is queued for `name`, which this PC wakes over
/// Bluetooth.
pub fn sends_when_woken(name: &str) -> String {
    tr!("SendTo", "%1 is asleep. Waking it to send.", name)
}

/// The links that waited too long, newest last, by the queued item's ID: the
/// core keeps none once its time is up, and Send again needs it.
static DROPPED_LINKS: Mutex<Vec<(String, DeviceId, String)>> = Mutex::new(Vec::new());
const LINKS_KEPT: usize = 20;

/// Says when something that waited for a sleeping device ran out of time:
/// it's gone from the queue without anyone looking. Not for what was copied:
/// that's old by then, and nobody misses it.
pub fn on_event(event: &NodeEvent) {
    if let NodeEvent::QueueDropped { item, link } = event
        && says_dropped(item.kind)
    {
        if let Some(link) = link {
            let mut links = DROPPED_LINKS.lock().unwrap_or_else(|e| e.into_inner());
            links.push((item.id.clone(), item.peer, link.clone()));
            let extra = links.len().saturating_sub(LINKS_KEPT);
            links.drain(..extra);
        }
        let name = core_host::try_host()
            .and_then(|host| host.hub.read(|s| s.name_of(&item.peer)))
            .unwrap_or_else(|| item.peer_name.clone());
        toast::show(dropped_toast(item, &name));
    }
}

fn says_dropped(kind: QueueKind) -> bool {
    kind.is_file_based() || kind == QueueKind::Link
}

fn dropped_toast(item: &QueueItem, name: &str) -> Toast {
    let title = crate::transfers::queued_title(item);
    Toast {
        device: TOAST_GROUP.into(),
        key: item.id.clone(),
        title: tr!("Transfers", "Not sent to %1", name),
        body: tr!("Transfers", "%1 waited two weeks for %2 and was dropped.", title, name),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: vec![(ACTION_AGAIN.into(), tr!("Transfers", "Send again"))],
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    }
}

/// The user clicked the notification (`action` None) or one of its buttons.
pub fn on_toast(item: &str, action: Option<&str>) {
    match action {
        Some(ACTION_AGAIN) => {
            let link = {
                let mut links = DROPPED_LINKS.lock().unwrap_or_else(|e| e.into_inner());
                links.iter().position(|(id, ..)| id == item).map(|at| links.remove(at))
            };
            match link {
                Some((_, device, link)) => crate::links::send_to(device, link),
                None => crate::transfers::retry_queue_item(item),
            }
        }
        Some(_) => {}
        None => crate::bridge::app::request_activation(),
    }
}

// The devices that sleep, on this thread (tests).
#[cfg(test)]
thread_local! {
    pub(crate) static SLEEPERS: std::cell::RefCell<Vec<DeviceId>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use nectarlink_core::QueueStatus;

    #[test]
    fn what_was_dropped_can_be_sent_again() {
        let item = QueueItem {
            id: "q-1".into(),
            seq: 1,
            peer: DeviceId([3; 32]),
            peer_name: "Anna's iPhone".into(),
            kind: QueueKind::Files,
            status: QueueStatus::Expired { why: String::new().into() },
            created_at: 100,
            expires_at: 200,
            attempts: 0,
            title: "Holiday.mp4".into(),
            detail: String::new(),
            bytes_total: 1000,
            bytes_done: 0,
            files_total: 1,
            files_done: 0,
            files: Vec::new(),
            started: false,
        };
        let toast = dropped_toast(&item, "Anna's iPhone");
        assert_eq!((toast.device.as_str(), toast.key.as_str()), (TOAST_GROUP, "q-1"));
        assert_eq!(toast.body, "Holiday.mp4 waited two weeks for Anna's iPhone and was dropped.");
        assert_eq!(toast.actions, [(ACTION_AGAIN.to_owned(), "Send again".to_owned())]);
        assert!(says_dropped(item.kind) && says_dropped(QueueKind::Link) && says_dropped(QueueKind::Folder));
        assert!(!says_dropped(QueueKind::Clipboard) && !says_dropped(QueueKind::TaskNotify));
    }

    #[test]
    fn a_device_nobody_knows_is_not_asleep() {
        let device = DeviceId([4; 32]);
        assert!(!sleeps(&device));
        assert_eq!(asleep(&device), None);
        SLEEPERS.with(|s| s.borrow_mut().push(device));
        assert!(sleeps(&device));
        SLEEPERS.with(|s| s.borrow_mut().clear());
    }
}
