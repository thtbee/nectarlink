// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// How many days history is kept: the user's choice (#442), one of
/// [`HISTORY_DAY_CHOICES`]; a day unless they picked another.
static HISTORY_DAYS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
/// What Settings offers.
pub const HISTORY_DAY_CHOICES: [u32; 4] = [1, 3, 7, 30];
/// How much history a day of it holds at most; longer history holds more.
pub(super) const HISTORY_PER_DAY: usize = 300;
/// The most history kept however long it lasts, so the file stays small.
pub(super) const MAX_HISTORY_EVER: usize = 3000;

/// One of the choices, or a day for anything else (a value from a newer version, say).
pub(super) fn valid_history_days(days: u32) -> u32 {
    if HISTORY_DAY_CHOICES.contains(&days) { days } else { 1 }
}

/// Keeps history for `days` from now on.
pub fn set_history_days(days: u32) {
    HISTORY_DAYS.store(valid_history_days(days), std::sync::atomic::Ordering::Relaxed);
}

pub fn history_days() -> u32 {
    HISTORY_DAYS.load(std::sync::atomic::Ordering::Relaxed)
}

/// How long history is kept, in milliseconds.
#[cfg(test)]
pub fn history_ms() -> i64 {
    days_ms(history_days())
}

pub(super) fn days_ms(days: u32) -> i64 {
    i64::from(days) * 24 * 3600 * 1000
}

/// How much history `days` of it holds.
pub(super) fn max_history_for(days: u32) -> usize {
    (HISTORY_PER_DAY * days as usize).min(MAX_HISTORY_EVER)
}

/// What a one-time code in kept history reads as.
const CODE_HIDDEN: &str = "••••••";

/// Takes the one-time codes out of a notification that's kept: history stays
/// on the disk for up to 30 days. A picture that came with one goes too.
/// Returns whether there was one.
pub(crate) fn hide_codes(n: &mut nectarlink_core::Notification) -> bool {
    let hidden = {
        let mut parts: Vec<&str> = Vec::new();
        parts.extend([&n.title, &n.text, &n.sub].into_iter().map(|part| part.as_deref().unwrap_or_default()));
        parts.extend(n.actions.iter().map(|a| a.title.as_str()));
        parts.extend(n.conversation.iter().flat_map(|c| &c.messages).map(|m| m.text.as_str()));
        let hidden = nectarlink_core::otp::redact_parts(&parts, CODE_HIDDEN);
        if parts == hidden {
            return false;
        }
        hidden
    };
    let mut hidden = hidden.into_iter();
    for part in [&mut n.title, &mut n.text, &mut n.sub] {
        let clean = hidden.next();
        if part.is_some() {
            *part = clean;
        }
    }
    let rest = n
        .actions
        .iter_mut()
        .map(|a| &mut a.title)
        .chain(n.conversation.iter_mut().flat_map(|c| &mut c.messages).map(|m| &mut m.text));
    for (part, clean) in rest.zip(hidden) {
        *part = clean;
    }
    n.image = None;
    true
}

impl AppState {
    /// Keeps notifications that went away, while history is on.
    pub(super) fn remember(&mut self, gone: Vec<NotificationView>) -> Changes {
        if !self.history_enabled || gone.is_empty() {
            return Changes::NONE;
        }
        let now = unix_ms(SystemTime::now());
        for mut view in gone {
            if hide_codes(&mut view.notification) {
                self.notification_images.remove(&(view.device, view.notification.key.clone()));
            }
            self.history
                .retain(|h| !(h.device == view.device && h.notification.key == view.notification.key));
            self.history.insert(
                0,
                HistoryEntry { device: view.device, notification: view.notification, removed_at: now },
            );
        }
        self.prune_history(now);
        Changes::HISTORY
    }

    /// Drops history older than the user keeps it (a day unless they chose
    /// longer), and beyond the most kept.
    pub fn prune_history(&mut self, now: i64) -> Changes {
        self.prune_history_for(now, history_days())
    }

    pub(super) fn prune_history_for(&mut self, now: i64, days: u32) -> Changes {
        let before = self.history.len();
        let keep = days_ms(days);
        self.history.retain(|h| now - h.removed_at < keep);
        self.history.truncate(max_history_for(days));
        if self.history.len() == before { Changes::NONE } else { Changes::HISTORY }
    }

    pub fn set_history_enabled(&mut self, on: bool) -> Changes {
        if self.history_enabled == on {
            return Changes::NONE;
        }
        self.history_enabled = on;
        if !on {
            self.history.clear();
            self.history_whole = false;
            self.notification_images.clear();
            // Notifications still showing lose their pictures too.
            return Changes::HISTORY | Changes::NOTIFICATIONS;
        }
        Changes::HISTORY
    }

    pub fn clear_history(&mut self) -> Changes {
        if self.history.is_empty() && self.notification_images.is_empty() {
            return Changes::NONE;
        }
        self.history.clear();
        self.history_whole = false;
        self.notification_images.clear();
        // Notifications still showing lose their pictures too.
        Changes::HISTORY | Changes::NOTIFICATIONS
    }

    pub fn clear_notification_history(&mut self) -> Changes {
        self.clear_history()
    }
}
