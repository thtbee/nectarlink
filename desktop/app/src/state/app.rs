// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

pub fn unix_ms(time: SystemTime) -> i64 {
    time.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Finished transfers kept in the list.
pub const MAX_FINISHED_TRANSFERS: usize = 20;

/// The most notifications kept; the oldest go first.
pub const MAX_NOTIFICATIONS: usize = 200;

#[derive(Debug, Default)]
pub struct AppState {
    pub status: Option<CoreStatus>,
    /// What this PC's Bluetooth can do for its beacon, once known (#862).
    pub own_beacon: Option<nectarlink_core::PcBeacon>,
    /// Where the Bluetooth link stands, once its loop has looked (#313).
    pub bluetooth_link: Option<crate::bluetooth_link::LinkStatus>,
    /// Paired devices, in pairing order.
    pub devices: Vec<DeviceView>,
    pub discovered: Vec<DiscoveredDevice>,
    pub pairing: PairingView,
    /// Shown beside the QR code, which goes on working.
    pub pairing_ask: Option<PairingAsk>,
    pub matrices: HashMap<DeviceId, CapabilityMatrix>,
    /// Bumped whenever `matrices` changes.
    pub matrices_version: u32,
    /// Latest quick settings toggles per paired phone.
    pub toggles: HashMap<DeviceId, PhoneToggles>,
    /// Bumped whenever `toggles` changes.
    pub toggles_version: u32,
    /// The device that asked this PC to ring, while it rings.
    pub ringing_from: Option<DeviceId>,
    pub ringing_devices: BTreeSet<DeviceId>,
    /// Phone notifications, newest first.
    pub notifications: Vec<NotificationView>,
    /// Bumped whenever an alertable notification (non-live, and one that
    /// [`AppState::pops_up`]) is posted with new or changed content and kept in `notifications`, so
    /// Nectar Island alerts on real arrivals (including same-key updates)
    /// without reacting to Live Updates, Quiet apps, snapshots or undo.
    pub notification_alert_revision: u32,
    /// The `(device, key)` of the most recent notification that bumped
    /// `notification_alert_revision`, while it is still in `notifications`.
    pub last_alert_notification: Option<(DeviceId, String)>,
    /// Notifications in `notifications` that made a sound or popped up on the phone at some
    /// time: many apps post theirs again quietly, which doesn't make it a quiet one.
    pub alerted: HashSet<(DeviceId, String)>,
    /// App icon files by package name.
    pub app_icons: HashMap<String, PathBuf>,
    /// Picture files of notifications that have one, by device and key.
    pub notification_images: HashMap<(DeviceId, String), PathBuf>,
    /// Replies sent from this PC, per notification, oldest first.
    pub replies: HashMap<(DeviceId, String), Vec<SentReply>>,
    /// File transfers, newest first.
    pub transfers: Vec<TransferView>,
    /// Media players on paired devices, each device's in its order.
    pub media: Vec<PlayerView>,
    /// Apps that sent notifications (package → name), and the user's rules
    /// for those that aren't shown normally.
    pub app_names: BTreeMap<String, String>,
    /// Which devices sent them. An app without an entry is from before this was kept.
    pub app_senders: BTreeMap<String, BTreeSet<DeviceId>>,
    /// When the icon of an app without an entry there was saved (Unix seconds).
    pub old_app_icons: BTreeMap<String, i64>,
    /// The devices that sent their whole notification list since the app started.
    pub listed_devices: BTreeSet<DeviceId>,
    /// `history` has all that was kept before the app started.
    pub history_whole: bool,
    pub app_rules: BTreeMap<String, AppRule>,
    pub newer_app_rules: BTreeMap<String, serde_json::Value>,
    /// What else a newer version keeps for an app, which stays in the file.
    pub newer_app_fields: BTreeMap<String, crate::settings::Unknown>,
    /// Apps whose notifications pop up as NectarLink's own (`crate::own_popups`).
    pub own_popup_apps: BTreeSet<String>,
    /// Of the apps with [`AppRule::NotWhenOpen`], those whose version for
    /// this PC was open when their last notification came.
    pub open_here: BTreeSet<String>,
    /// Apps whose notification groups are currently expanded in the feed.
    pub expanded_apps: BTreeSet<String>,
    /// Most recently dismissed notification(s) for in-feed undo.
    pub last_dismissed: Vec<NotificationView>,
    pub last_dismissed_label: String,
    /// Notifications cleared here, by device and key. The phone can't always
    /// remove them (missed calls, alarms) or isn't reachable yet, and its next
    /// list (after a reconnect, or Refresh) mustn't bring them back. A newer
    /// post under the same key shows again, unless it's a cleared download
    /// that goes on.
    pub cleared: HashMap<(DeviceId, String), ClearedPost>,
    /// Notifications that went away, newest first, while history is kept.
    pub history: Vec<HistoryEntry>,
    pub history_enabled: bool,
    /// What phones ask this PC's user: to control it, view it or play its sound.
    pub asks: Asks,
    /// Active laser pointer overlay (`(device, x, y)` in `0.0..=1.0`).
    pub laser: Option<(DeviceId, f32, f32)>,
    /// This PC's physical adapters and Wake-on-LAN readiness.
    pub wake: crate::platform::wol::WakeStatus,
    /// Whether LocalSend LAN interop is enabled and whether port 53317 is bound for receiving.
    pub localsend_enabled: bool,
    pub localsend_receiving: bool,
    /// Discovered LocalSend peers on the LAN.
    pub localsend_peers: Vec<LocalSendPeer>,
    /// Persistent outbound queue items waiting for an offline device or in flight.
    pub send_queue: Vec<nectarlink_core::QueueItem>,
}

impl AppState {
    pub fn core_status(&self) -> CoreStatus {
        self.status.clone().unwrap_or(CoreStatus::Starting)
    }

    pub fn device(&self, id: &DeviceId) -> Option<&DeviceView> {
        self.devices.iter().find(|d| d.id == *id)
    }

    /// Whether `id` is an iPhone that can't do `feature`, or doesn't yet: such a
    /// phone isn't offered for it.
    pub fn rules_out(&self, id: &DeviceId, feature: &str) -> bool {
        use nectarlink_core::{FeatureState, features::UnsupportedReason};
        matches!(
            self.matrices.get(id).and_then(|m| m.state(feature)),
            Some(FeatureState::Unsupported {
                reason: UnsupportedReason::NotOnIphone | UnsupportedReason::NotYetOnIphone
            })
        )
    }

    /// The phone something meant for "the phone" goes to, never another PC: the one
    /// selected when it's connected, else the only connected one. With several connected
    /// and none of them selected, or none connected, `None`: the user has to say.
    pub fn the_phone(&self, selected: Option<&DeviceId>) -> Option<&DeviceView> {
        let mut online = self
            .devices
            .iter()
            .filter(|d| !d.is_pc() && matches!(d.link, nectarlink_core::LinkState::Online { .. }));
        let first = online.clone().find(|d| Some(&d.id) == selected);
        first.or_else(|| online.next().filter(|_| online.next().is_none()))
    }

    pub(super) fn device_mut(&mut self, id: &DeviceId) -> Option<&mut DeviceView> {
        self.devices.iter_mut().find(|d| d.id == *id)
    }

    /// A name for any device we know of (paired, nearby, or LocalSend peer).
    /// If the user set a custom nickname for a paired device on this PC, it takes precedence.
    pub fn name_of(&self, id: &DeviceId) -> Option<String> {
        crate::settings::nickname_for(&id.to_string())
            .or_else(|| self.device(id).map(|d| d.info.name.clone()))
            .or_else(|| self.discovered.iter().find(|d| d.id == *id).and_then(|d| d.name.clone()))
            .or_else(|| self.localsend_peers.iter().find(|p| p.id == *id).map(|p| p.alias.clone()))
    }

    /// `id`'s name for a question or a sign that something is on, told apart
    /// from another paired device that shows the same one: with its model where
    /// that differs, else by which was paired first.
    pub fn distinct_name(&self, id: &DeviceId) -> String {
        let name = self.name_of(id).unwrap_or_else(|| id.short());
        let shown = |d: &DeviceId| self.name_of(d).unwrap_or_default().trim().to_lowercase();
        let same: Vec<&DeviceView> =
            self.devices.iter().filter(|d| shown(&d.id) == name.trim().to_lowercase()).collect();
        let Some(this) = same.iter().find(|d| d.id == *id).filter(|_| same.len() > 1) else { return name };
        if let Some(model) = this.info.model.as_deref()
            && same.iter().all(|d| d.id == *id || d.info.model.as_deref() != Some(model))
        {
            return format!("{name} ({model})");
        }
        let place = same.iter().filter(|d| (d.paired_at, d.id.0) <= (this.paired_at, this.id.0)).count();
        if place > 1 { format!("{name} ({place})") } else { name }
    }

    /// Sorts paired devices so connected (`Online`) phones appear first, then
    /// `Connecting`, then `Offline` (most recently seen first, falling back to
    /// `paired_at` order).
    pub(super) fn sort_devices(&mut self) {
        let tier = |link: &LinkState| match link {
            LinkState::Online { .. } => 0u8,
            LinkState::Connecting => 1u8,
            LinkState::Offline { .. } => 2u8,
        };
        let last_seen = |link: &LinkState| match link {
            LinkState::Offline { last_seen } => last_seen.unwrap_or(0),
            _ => 0,
        };
        self.devices.sort_by(|a, b| {
            tier(&a.link)
                .cmp(&tier(&b.link))
                .then_with(|| last_seen(&b.link).cmp(&last_seen(&a.link)))
                .then_with(|| a.paired_at.cmp(&b.paired_at))
        });
    }

    /// Replaces the device list (at startup, or after an event-channel lag).
    /// Preserves event-only fields (`battery`, `power`, and while not offline,
    /// `proximity`) for still-paired devices so a lag resync stays aligned with
    /// [`nectarlink_core::Resync`].
    pub fn set_devices(&mut self, devices: Vec<PairedDevice>) -> Changes {
        let mut previous: HashMap<DeviceId, DeviceView> = self.devices.drain(..).map(|d| (d.id, d)).collect();
        self.devices = devices
            .into_iter()
            .map(|d| {
                let mut view = DeviceView::from(d);
                if let Some(prev) = previous.remove(&view.id) {
                    view.battery = prev.battery;
                    view.power = prev.power;
                    if !matches!(view.link, LinkState::Offline { .. }) {
                        view.proximity = prev.proximity;
                    }
                }
                view
            })
            .collect();
        self.sort_devices();
        Changes::DEVICES
    }

    pub(super) fn update_device(&mut self, id: &DeviceId, f: impl FnOnce(&mut DeviceView)) -> Changes {
        let Some(device) = self.device_mut(id) else { return Changes::NONE };
        let before = device.clone();
        f(device);
        if *device == before { Changes::NONE } else { Changes::DEVICES }
    }

    pub(super) fn update_device_metrics(
        &mut self,
        id: &DeviceId,
        f: impl FnOnce(&mut DeviceView),
    ) -> Changes {
        let Some(device) = self.device_mut(id) else { return Changes::NONE };
        let before = device.clone();
        f(device);
        if *device == before { Changes::NONE } else { Changes::DEVICE_METRICS }
    }

    pub(super) fn apply_pairing(&mut self, event: &PairingEvent) -> Changes {
        let hosting = matches!(self.pairing, PairingView::Starting | PairingView::Hosting { .. });
        let next = match event {
            // A device the user didn't pick doesn't take the QR code away.
            PairingEvent::SasCode { peer, code, device, asked: true } if hosting => {
                self.pairing_ask = Some(PairingAsk {
                    peer: *peer,
                    code: code.clone(),
                    name: device.name.clone(),
                    kind: device.kind,
                });
                return Changes::PAIRING;
            }
            PairingEvent::SasCode { peer, code, device, .. } => {
                PairingView::Comparing { peer: *peer, code: code.clone(), kind: device.kind }
            }
            PairingEvent::Paired(device) => PairingView::Paired {
                device: device.id,
                name: device.info.name.clone(),
                kind: device.info.kind,
            },
            // The ask is over; the QR code still works.
            PairingEvent::Failed(failure)
                if hosting && *failure != PairingFailure::Expired && self.pairing_ask.is_some() =>
            {
                self.pairing_ask = None;
                return Changes::PAIRING;
            }
            // The end of an ask this user turned down, or the other one took back.
            PairingEvent::Failed(PairingFailure::Declined | PairingFailure::Cancelled) if hosting => {
                return Changes::NONE;
            }
            // The QR code ran out after it left the screen: that says nothing about
            // the pairing shown now, or why it failed.
            PairingEvent::Failed(PairingFailure::Expired) if !hosting => return Changes::NONE,
            PairingEvent::Failed(failure) => {
                // The core reports failures of attempts the UI isn't showing
                // (e.g. a stranger's wrong code while idle); keep idle then.
                if self.pairing == PairingView::Idle {
                    return Changes::NONE;
                }
                PairingView::Failed(failure.clone())
            }
        };
        self.set_pairing(next)
    }

    /// Takes in what a device asks this PC's user.
    pub fn ask(
        &mut self,
        device: DeviceId,
        kind: AskKind,
        options: Option<nectarlink_core::MirrorStart>,
    ) -> Changes {
        let changed = self.asks.add(device, kind, options, Instant::now());
        // `Prompts` tells the core of one that isn't shown.
        if changed || self.asks.has_unanswered_control() { Changes::REMOTE } else { Changes::NONE }
    }

    /// Takes away what a device asked about `kind`.
    pub fn withdraw_ask(&mut self, device: DeviceId, kind: AskKind) -> Changes {
        if self.asks.withdraw(device, Some(kind), Instant::now()) { Changes::REMOTE } else { Changes::NONE }
    }

    /// `device` took its question back itself.
    pub fn ask_given_up(&mut self, device: DeviceId, kind: AskKind) -> Changes {
        if self.asks.gave_up(device, kind, Instant::now()) { Changes::REMOTE } else { Changes::NONE }
    }

    pub fn set_matrix(&mut self, matrix: CapabilityMatrix) -> Changes {
        self.matrices.insert(matrix.device, matrix);
        self.matrices_version = self.matrices_version.wrapping_add(1);
        Changes::CAPABILITIES
    }

    pub fn set_toggles(&mut self, device: DeviceId, toggles: Option<PhoneToggles>) -> Changes {
        let changed = match toggles {
            Some(t) if self.toggles.get(&device) == Some(&t) => false,
            Some(t) => {
                self.toggles.insert(device, t);
                true
            }
            None => self.toggles.remove(&device).is_some(),
        };
        if changed {
            self.toggles_version = self.toggles_version.wrapping_add(1);
            Changes::TOGGLES
        } else {
            Changes::NONE
        }
    }

    pub fn set_pairing(&mut self, next: PairingView) -> Changes {
        if self.pairing == next {
            return Changes::NONE;
        }
        // It goes with the QR code it was shown beside, but not when that one only runs out:
        // `Pairing` puts a new one there, and the device still waits for an answer.
        if !matches!(
            next,
            PairingView::Starting
                | PairingView::Hosting { .. }
                | PairingView::Failed(PairingFailure::Expired)
        ) {
            self.pairing_ask = None;
        }
        self.pairing = next;
        Changes::PAIRING
    }

    /// Takes the open ask, to show its code or turn it down.
    pub fn take_pairing_ask(&mut self) -> Option<PairingAsk> {
        self.pairing_ask.take()
    }

    pub fn set_wake(&mut self, next: crate::platform::wol::WakeStatus) -> Changes {
        if self.wake == next {
            return Changes::NONE;
        }
        self.wake = next;
        Changes::STATUS
    }
}
