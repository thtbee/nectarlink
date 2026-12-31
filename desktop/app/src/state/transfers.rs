// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

impl AppState {
    /// Replaces the outbound send queue snapshot from the core.
    pub fn set_send_queue(&mut self, items: Vec<nectarlink_core::QueueItem>) -> Changes {
        self.send_queue = items;
        Changes::QUEUE | Changes::TRANSFERS
    }

    /// Replaces a device's players.
    pub fn set_media(&mut self, device: DeviceId, players: Vec<PlayerView>) -> Changes {
        let at = self.media.iter().position(|p| p.device == device).unwrap_or(self.media.len());
        if at == self.media.len() && players.is_empty() {
            return Changes::NONE;
        }
        self.media.retain(|p| p.device != device);
        let at = at.min(self.media.len());
        self.media.splice(at..at, players);
        Changes::MEDIA
    }

    /// Adds or updates a transfer, keeping a smoothed speed.
    pub fn update_transfer(&mut self, transfer: Transfer, now: Instant) -> Changes {
        let mut queue_updated = false;
        if let Some(q) = self.send_queue.iter_mut().find(|q| q.id == transfer.id) {
            q.bytes_done = transfer.done;
            if transfer.total > 0 {
                q.bytes_total = transfer.total;
            }
            queue_updated = true;
        }
        match self.transfers.iter_mut().find(|t| t.transfer.id == transfer.id) {
            Some(view) => {
                let running = transfer.state == TransferState::Running;
                let was_running = view.transfer.state == TransferState::Running;
                if !running || !was_running {
                    // State transition (e.g. Preparing/Waiting -> Running or Running -> Waiting):
                    // reset rate and anchor timestamp to current `done` baseline.
                    view.rate = 0.0;
                    view.sampled = now;
                    view.transfer = transfer;
                } else if transfer.done < view.transfer.done {
                    // Retry rolled back un-acknowledged buffered bytes after a disconnect.
                    view.rate = 0.0;
                    view.sampled = now;
                    view.transfer = transfer;
                } else if transfer.done > view.transfer.done {
                    let elapsed = now.saturating_duration_since(view.sampled).as_secs_f64();
                    if elapsed >= 0.15 {
                        // Cap single-window instantaneous rate to 500 MB/s so initial QUIC
                        // socket buffer fills cannot display multi-GB/s spikes.
                        let raw_instant = (transfer.done - view.transfer.done) as f64 / elapsed;
                        let instant = raw_instant.min(500.0 * 1024.0 * 1024.0);
                        view.rate =
                            if view.rate == 0.0 { instant } else { view.rate * 0.72 + instant * 0.28 };
                        view.sampled = now;
                        view.transfer = transfer;
                    } else {
                        // Keep `view.sampled` and `view.transfer.done` anchored until at least
                        // 150ms have elapsed so bytes accumulate over a meaningful window.
                        let baseline_done = view.transfer.done;
                        view.transfer = transfer;
                        view.transfer.done = baseline_done;
                    }
                } else {
                    // Duplicate or metadata-only update while running: if stalled > 2.5s, decay rate.
                    let elapsed = now.saturating_duration_since(view.sampled).as_secs_f64();
                    if elapsed > 2.5 {
                        view.rate = 0.0;
                    }
                    view.transfer = transfer;
                }
            }
            // Unpairing cancels a phone's transfers after removing their rows.
            None if transfer.state == TransferState::Cancelled => return Changes::NONE,
            None => self.transfers.insert(0, TransferView { transfer, rate: 0.0, sampled: now }),
        }
        // Keep every unfinished transfer and the latest finished ones.
        let mut finished = 0;
        self.transfers.retain(|t| {
            if !t.transfer.state.is_finished() {
                return true;
            }
            finished += 1;
            finished <= MAX_FINISHED_TRANSFERS
        });
        if queue_updated { Changes::TRANSFERS | Changes::QUEUE } else { Changes::TRANSFERS }
    }

    /// Forgets a transfer, finished or not.
    pub fn forget_transfer(&mut self, id: &str) -> Changes {
        let before = self.transfers.len();
        self.transfers.retain(|t| t.transfer.id != id);
        if self.transfers.len() == before { Changes::NONE } else { Changes::TRANSFERS }
    }

    /// Updates a finished transfer's saved paths (and file names) after its files
    /// are moved to their final folder, so Home's Open and Show in folder stay valid.
    pub fn update_transfer_saved(&mut self, id: &str, saved: Vec<PathBuf>) -> Changes {
        if saved.is_empty() {
            return Changes::NONE;
        }
        let Some(view) = self.transfers.iter_mut().find(|t| t.transfer.id == id) else {
            return Changes::NONE;
        };
        let TransferState::Done { saved: existing } = &view.transfer.state else {
            return Changes::NONE;
        };
        let names: Vec<String> =
            saved.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
        let names_changed = names.len() == saved.len() && view.transfer.names != names;
        if *existing == saved && !names_changed {
            return Changes::NONE;
        }
        if names_changed {
            view.transfer.names = names;
        }
        view.transfer.state = TransferState::Done { saved };
        Changes::TRANSFERS
    }

    /// Forgets finished transfers.
    pub fn clear_finished_transfers(&mut self) -> Changes {
        let before = self.transfers.len();
        self.transfers.retain(|t| !t.transfer.state.is_finished());
        if self.transfers.len() == before { Changes::NONE } else { Changes::TRANSFERS }
    }

    /// Clears finished transfer records from in-memory state.
    pub fn clear_transfer_history(&mut self) -> Changes {
        self.clear_finished_transfers()
    }

    /// Records a reply on its way to the phone.
    pub fn reply_sending(&mut self, device: DeviceId, key: &str, text: &str) -> Changes {
        let reply = SentReply { text: text.to_owned(), state: ReplyState::Pending };
        self.replies.entry((device, key.to_owned())).or_default().push(reply);
        Changes::NOTIFICATIONS
    }

    /// What became of a reply. One that didn't go out stays, until the same words do.
    pub fn reply_done(&mut self, device: DeviceId, key: &str, text: &str, state: ReplyState) -> Changes {
        let id = (device, key.to_owned());
        let Some(replies) = self.replies.get_mut(&id) else { return Changes::NONE };
        let on_its_way = |r: &SentReply| r.state == ReplyState::Pending && r.text == text;
        let Some(at) = replies.iter().position(on_its_way) else { return Changes::NONE };
        replies[at].state = state;
        if state == ReplyState::Sent {
            replies.retain(|r| r.text != text || !matches!(r.state, ReplyState::Failed | ReplyState::Unsure));
        }
        Changes::NOTIFICATIONS
    }

    /// Forgets replies to notifications that are gone.
    pub(super) fn prune_replies(&mut self) {
        let notifications = &self.notifications;
        self.replies.retain(|(device, key), _| {
            notifications.iter().any(|n| n.device == *device && n.notification.key == *key)
        });
    }
}
