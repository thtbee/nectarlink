// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

impl AppState {
    /// Folds one core event into the state.
    pub fn apply(&mut self, event: &NodeEvent) -> Changes {
        let mut changes = self.apply_event(event);
        if let NodeEvent::NotificationsReset { device, items } = event {
            changes |= self.note_list(*device, items);
        }
        if changes.intersects(Changes::NOTIFICATIONS) {
            self.note_alerted(event);
            self.prune_replies();
        }
        changes
    }

    fn apply_event(&mut self, event: &NodeEvent) -> Changes {
        match event {
            NodeEvent::DeviceAdded(device) => {
                match self.device_mut(&device.id) {
                    Some(existing) => {
                        existing.info = device.info.clone();
                        existing.paired_at = device.paired_at;
                    }
                    None => {
                        self.devices.push(DeviceView::from(device.clone()));
                    }
                }
                self.sort_devices();
                Changes::DEVICES
            }
            NodeEvent::DeviceRemoved(id) => {
                let before = self.devices.len();
                self.devices.retain(|d| d.id != *id);
                let mut changes = Changes::NONE;
                if self.devices.len() != before {
                    changes |= Changes::DEVICES;
                }
                if self.matrices.remove(id).is_some() {
                    self.matrices_version = self.matrices_version.wrapping_add(1);
                    changes |= Changes::CAPABILITIES;
                }
                if self.toggles.remove(id).is_some() {
                    self.toggles_version = self.toggles_version.wrapping_add(1);
                    changes |= Changes::TOGGLES;
                }
                if self.ringing_devices.remove(id) {
                    changes |= Changes::RINGING;
                }
                if self.ringing_from == Some(*id) {
                    self.ringing_from = None;
                    changes |= Changes::RINGING;
                }
                if self.asks.withdraw(*id, None, Instant::now()) {
                    changes |= Changes::REMOTE;
                }
                if self.laser.is_some_and(|(d, _, _)| d == *id) {
                    self.laser = None;
                    changes |= Changes::LASER;
                }
                let notifications = self.notifications.len();
                self.notifications.retain(|n| n.device != *id);
                if self.last_alert_notification.as_ref().is_some_and(|(d, _)| d == id) {
                    self.last_alert_notification = None;
                }
                if self.notifications.len() != notifications {
                    changes |= Changes::NOTIFICATIONS;
                }
                // Nothing of an unpaired phone's stays, nor comes back with Undo.
                let kept = (self.history.len(), self.last_dismissed.len(), self.cleared.len());
                // Before its history goes: an empty one says nothing about older apps.
                if self.devices.len() != before {
                    changes |= self.forget_apps_of(*id);
                }
                self.history.retain(|h| h.device != *id);
                self.last_dismissed.retain(|n| n.device != *id);
                self.notification_images.retain(|(device, _), _| device != id);
                self.cleared.retain(|(device, _), _| device != id);
                if self.history.len() != kept.0 {
                    // Saved again without them.
                    changes |= Changes::HISTORY;
                }
                if self.last_dismissed.len() != kept.1 || self.cleared.len() != kept.2 {
                    changes |= Changes::NOTIFICATIONS;
                }
                let transfers = self.transfers.len();
                self.transfers.retain(|t| t.transfer.device != *id);
                if self.transfers.len() != transfers {
                    changes |= Changes::TRANSFERS;
                }
                let queue_len = self.send_queue.len();
                self.send_queue.retain(|q| q.peer != *id);
                if self.send_queue.len() != queue_len {
                    changes |= Changes::QUEUE | Changes::TRANSFERS;
                }
                changes | self.set_media(*id, Vec::new())
            }
            NodeEvent::ReconnectChanged { device, on } => self.update_device(device, |d| d.reconnect = *on),
            NodeEvent::RemovedByPeer { device, removed } => {
                self.update_device(device, |d| d.removed_by_peer = *removed)
            }
            NodeEvent::BluetoothOnlyChanged { device, on, there, possible } => {
                let now = super::BluetoothOnly { on: *on, there: *there, possible: *possible };
                self.update_device(device, |d| d.bluetooth_only = now)
            }
            NodeEvent::AsleepChanged { device, asleep } => self.update_device(device, |d| {
                d.asleep = *asleep;
                // Only a device that sleeps is ever asleep.
                d.sleeps |= *asleep;
            }),
            NodeEvent::LinkChanged { device, link } => {
                let tier_or_path_changed = self.device(device).is_some_and(|d| {
                    !matches!(
                        (&d.link, link),
                        (LinkState::Online { path: p1, .. }, LinkState::Online { path: p2, .. }) if p1 == p2
                    )
                });
                let mut changes = if tier_or_path_changed {
                    let c = self.update_device(device, |d| d.link = link.clone());
                    if !c.is_empty() {
                        self.sort_devices();
                        c | Changes::DEVICE_METRICS
                    } else {
                        c
                    }
                } else {
                    self.update_device_metrics(device, |d| d.link = link.clone())
                };
                // A device that comes back sends what plays and its toggles then.
                if matches!(link, LinkState::Offline { .. }) {
                    changes |= self.set_toggles(*device, None);
                    // What plays on an iPhone comes over Bluetooth, with its app closed or not.
                    let stays = self.media.iter().filter(|p| {
                        p.device == *device && p.player.id == nectarlink_core::iphone_bridge::PLAYER
                    });
                    let stays: Vec<PlayerView> = stays.cloned().collect();
                    changes |= self.set_media(*device, stays);
                    changes |= self.update_device_metrics(device, |d| d.proximity = None);
                    if self.laser.is_some_and(|(d, _, _)| d == *device) {
                        self.laser = None;
                        changes |= Changes::LASER;
                    }
                }
                changes
            }
            NodeEvent::PeerInfoChanged { device, info } => {
                self.update_device(device, |d| d.info = info.clone())
            }
            NodeEvent::PeerPowerChanged { device, power } => {
                self.update_device_metrics(device, |d| d.power = *power)
            }
            NodeEvent::Battery { device, battery } => {
                self.update_device_metrics(device, |d| d.battery = Some(battery.clone()))
            }
            NodeEvent::Proximity { device, view } => {
                self.update_device_metrics(device, |d| d.proximity = view.clone())
            }
            NodeEvent::PhoneToggles { device, toggles } => self.set_toggles(*device, Some(toggles.clone())),
            NodeEvent::Capabilities(matrix) => {
                if self.matrices.get(&matrix.device) == Some(matrix) {
                    return Changes::NONE;
                }
                self.set_matrix(matrix.clone())
            }
            NodeEvent::Ring { device, on } => {
                let next = if *on {
                    Some(*device)
                } else {
                    self.ringing_from.filter(|id| id != device)
                };
                if self.ringing_from == next {
                    return Changes::NONE;
                }
                self.ringing_from = next;
                Changes::RINGING
            }
            NodeEvent::RemoteRing { device, on } => {
                let changed = if *on {
                    self.ringing_devices.insert(*device)
                } else {
                    self.ringing_devices.remove(device)
                };
                if changed { Changes::RINGING } else { Changes::NONE }
            }
            NodeEvent::RemoteInputRequested { device } => {
                self.ask(*device, AskKind::Control, None)
            }
            NodeEvent::PcMirrorRequested { device, options } => {
                let kind = if options.camera { AskKind::Webcam } else { AskKind::Screen };
                self.ask(*device, kind, Some(options.clone()))
            }
            NodeEvent::Discovered(found) => {
                match self.discovered.iter_mut().find(|d| d.id == found.id) {
                    Some(existing) if existing == found => return Changes::NONE,
                    Some(existing) => *existing = found.clone(),
                    None => self.discovered.push(found.clone()),
                }
                Changes::DISCOVERED
            }
            NodeEvent::DiscoveryExpired(id) => {
                let before = self.discovered.len();
                self.discovered.retain(|d| d.id != *id);
                if self.discovered.len() == before { Changes::NONE } else { Changes::DISCOVERED }
            }
            NodeEvent::Pairing(event) => self.apply_pairing(event),
            NodeEvent::NotificationsReset { device, items } => {
                self.notification_images.retain(|(d, key), _| {
                    d != device || items.iter().any(|n| n.key == *key)
                        || self.last_dismissed.iter().any(|n| n.device == *d && n.notification.key == *key)
                });
                // What the phone no longer shows can't come back as the same post.
                let cleared_before = self.cleared.len();
                self.cleared.retain(|(d, key), _| d != device || items.iter().any(|i| i.key == *key));
                let cleared_pruned = self.cleared.len() != cleared_before;
                // Still there: the phone didn't remove it, so it won't say so.
                for ((d, _), cleared) in &mut self.cleared {
                    cleared.echo &= d != device;
                }
                let before = self.notifications.len();
                // What's gone since the last list went away on the phone.
                let gone: Vec<NotificationView> = self
                    .notifications
                    .iter()
                    .filter(|n| n.device == *device && !items.iter().any(|i| i.key == n.notification.key))
                    .cloned()
                    .collect();
                self.notifications.retain(|n| n.device != *device);
                // One that's still on the phone stays the one that alerted.
                if self
                    .last_alert_notification
                    .as_ref()
                    .is_some_and(|(d, key)| d == device && !items.iter().any(|i| i.key == *key))
                {
                    self.last_alert_notification = None;
                }
                if before == self.notifications.len() && items.is_empty() && !cleared_pruned {
                    return Changes::NONE;
                }
                let mut changes = Changes::NOTIFICATIONS;
                for n in items {
                    if !self.is_cleared(*device, n) {
                        changes |= self.insert_notification(*device, n.clone());
                    }
                }
                changes | self.remember(gone)
            }
            NodeEvent::NotificationPosted { device, notification } => {
                if self.is_cleared(*device, notification) {
                    return Changes::NONE;
                }
                self.cleared.remove(&(*device, notification.key.clone()));
                // The user's own message: it's no news, and whatever alerted before it is answered.
                let alertable = self.is_alertable_notification(notification) && !is_own_message(notification);
                let existing_present = self
                    .notifications
                    .iter()
                    .any(|n| n.device == *device && n.notification.key == notification.key);
                let unchanged = alertable
                    && self.notifications.iter().any(|n| {
                        n.device == *device
                            && n.notification.key == notification.key
                            && n.notification.live.is_none()
                            && n.notification.when == notification.when
                            && n.notification.title == notification.title
                            && n.notification.text == notification.text
                            && n.notification.sub == notification.sub
                    });
                let changes = Changes::NOTIFICATIONS | self.upsert_notification(*device, notification.clone());
                let kept = self
                    .notifications
                    .iter()
                    .any(|n| n.device == *device && n.notification.key == notification.key);
                if alertable && !unchanged && !(notification.silent && existing_present) && kept {
                    self.notification_alert_revision = self.notification_alert_revision.wrapping_add(1);
                    self.last_alert_notification = Some((*device, notification.key.clone()));
                } else if !alertable
                    && self
                        .last_alert_notification
                        .as_ref()
                        .is_some_and(|(d, k)| d == device && k == &notification.key)
                {
                    self.last_alert_notification = None;
                }
                changes
            }
            NodeEvent::NotificationRemoved { device, key } => {
                if !self.last_dismissed.iter().any(|n| n.device == *device && n.notification.key == *key) {
                    self.notification_images.remove(&(*device, key.clone()));
                }
                let Some(at) =
                    self.notifications.iter().position(|n| n.device == *device && n.notification.key == *key)
                else {
                    return if self.cleared_removed(*device, key) {
                        Changes::NOTIFICATIONS
                    } else {
                        Changes::NONE
                    };
                };
                let gone = self.notifications.remove(at);
                if self.last_alert_notification.as_ref().is_some_and(|(d, k)| d == device && k == key) {
                    self.last_alert_notification = None;
                }
                Changes::NOTIFICATIONS | self.remember(vec![gone])
            }
            // Feedback (crate::clipboard), notifications (crate::photos,
            // crate::calls) and state kept elsewhere (crate::messages,
            // crate::mirror).
            NodeEvent::ClipboardReceived { .. }
            | NodeEvent::PhotoAdded { .. }
            | NodeEvent::PhotosChanged { .. }
            // crate::photo_backup
            | NodeEvent::PhotoBackupWanted { .. }
            | NodeEvent::PhotoBackup { .. }
            | NodeEvent::PhotoBackupSending { .. }
            | NodeEvent::Call { .. }
            | NodeEvent::CallLogChanged { .. }
            | NodeEvent::ContactsChanged { .. }
            // crate::report_requests
            | NodeEvent::DiagLogAsked { .. }
            | NodeEvent::DiagLog { .. }
            | NodeEvent::SmsChanged { .. }
            | NodeEvent::Mirroring { .. }
            | NodeEvent::MirrorNotice { .. }
            | NodeEvent::PhoneScreenOver { .. }
            | NodeEvent::PhoneScreenTouchBlocked { .. }
            | NodeEvent::MirrorEnded { .. }
            | NodeEvent::WakeInfoChanged { .. }
            | NodeEvent::DeckLayout { .. }
            | NodeEvent::DeckState { .. }
            // Another PC's outputs: only a phone looks at them.
            | NodeEvent::PcOutputs { .. }
            // Only a phone gets it.
            | NodeEvent::PadRumble { .. }
            | NodeEvent::PcBacklights { .. }
            | NodeEvent::StorageRequested { .. }
            | NodeEvent::StorageChanged { .. }
            | NodeEvent::Webcam { .. }
            | NodeEvent::Mic { .. }
            | NodeEvent::PcAudioFrame { .. }
            | NodeEvent::CallAudioUplink { .. }
            | NodeEvent::CallAudioTestUplink { .. }
            | NodeEvent::CallAudioTestEnded { .. }
            | NodeEvent::CameraCaptureRequested { .. }
            | NodeEvent::CameraCaptureCancelled { .. }
            // The updater acts on it (update_relay); nothing shows.
            | NodeEvent::UpdateHint { .. }
            // Only a device that offers perm.ask gets one, and this PC doesn't.
            | NodeEvent::PermissionAsked { .. }
            // Automations act on it; a phone's own word shows by `Proximity`.
            | NodeEvent::PhoneWalked { .. }
            // Only a phone gets it.
            | NodeEvent::ProximityAsked { .. }
            // crate::doorbell acts on them.
            | NodeEvent::DoorbellChanged { .. }
            | NodeEvent::Visited { .. }
            // Only a phone that sleeps gets them.
            | NodeEvent::TooOldChanged { .. }
            | NodeEvent::NetworkStuck
            | NodeEvent::LanAnnouncementChanged
            | NodeEvent::SecureDesktopActive { .. }
            | NodeEvent::SecureDesktopFrame { .. }
            | NodeEvent::SecureDesktopLive { .. }
            | NodeEvent::SecureDesktopEnded { .. }
            | NodeEvent::SecureDesktopEnrollAsk { .. }
            | NodeEvent::SecureDesktopEnrollEnded { .. }
            // crate::wifi_share
            | NodeEvent::WifiOffered { .. }
            | NodeEvent::WifiOfferEnded { .. }
            | NodeEvent::WifiShareEnded { .. }
            // crate::phone_picture keeps it.
            | NodeEvent::Wallpaper { .. } => Changes::NONE,
            NodeEvent::CameraCaptureReceived { .. } => Changes::TIMELINE,
            NodeEvent::ClipboardHistoryChanged => Changes::CLIPBOARD | Changes::TIMELINE,
            NodeEvent::TimelineChanged => Changes::TIMELINE,
            // The note is on the timeline already (TimelineChanged).
            NodeEvent::ChatReceived { .. } | NodeEvent::ChatChanged { .. } => Changes::NONE,
            NodeEvent::LocalSendChanged => Changes::LOCALSEND,
            NodeEvent::QueueChanged | NodeEvent::QueueDropped { .. } | NodeEvent::QueueDroppedOnUnpair { .. } => {
                Changes::QUEUE | Changes::TRANSFERS
            }
            // The gallery's own downloads (for its viewer, or the clipboard)
            // aren't files the user keeps.
            NodeEvent::Transfer(transfer)
                if crate::photos::is_private(&transfer.id) || crate::photo_backup::claims(transfer) =>
            {
                self.forget_transfer(&transfer.id)
            }
            NodeEvent::Transfer(transfer) => self.update_transfer(transfer.clone(), Instant::now()),
            // With artwork saved first (see crate::media).
            NodeEvent::MediaChanged { .. } => Changes::NONE,
        }
    }
}
