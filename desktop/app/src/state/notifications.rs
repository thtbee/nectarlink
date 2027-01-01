// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// A notification cleared here: what tells it from a new one under its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClearedPost {
    /// The post time it had.
    pub when: i64,
    /// It was a download under way, so its later posts are the same one
    /// (#1723): apps give each step a new time.
    pub download: bool,
    /// The phone still has to say that it removed it, as it does for a
    /// dismissal; the next removal is that and not the download's end.
    pub echo: bool,
}

/// Whether `n` shows a download (an upload, an export) under way: it has a
/// plain progress bar. One with stages or stops is a ride or a delivery, whose
/// steps are news.
fn is_download(n: &Notification) -> bool {
    n.live.as_ref().is_some_and(|l| {
        (l.indeterminate || l.max.is_some_and(|max| max > 0)) && l.segments.is_empty() && l.points.is_empty()
    })
}

/// Whether the newest message `n` shows is the phone user's own: a messaging app adds what
/// you answer to the conversation's notification, from the phone or from here.
pub fn is_own_message(n: &Notification) -> bool {
    n.conversation.as_ref().and_then(|c| c.messages.last()).is_some_and(|m| m.self_sent)
}

impl AppState {
    /// Updates an existing live notification in place (so `ListView.add` animations
    /// don't re-run on progress updates) or inserts at its sorted position.
    pub(super) fn upsert_notification(
        &mut self,
        device: DeviceId,
        mut notification: Notification,
    ) -> Changes {
        notification.icon = None;
        notification.image = None;
        let changes = self.note_app(device, &notification);
        if notification.live.is_some()
            && let Some(existing) = self.notifications.iter_mut().find(|n| {
                n.device == device && n.notification.key == notification.key && n.notification.live.is_some()
            })
        {
            existing.notification = notification;
            return changes;
        }
        self.notifications.retain(|n| !(n.device == device && n.notification.key == notification.key));
        changes | self.insert_notification(device, notification)
    }

    /// Adds a notification (live items first, then newest first), without its icon.
    pub(super) fn insert_notification(
        &mut self,
        device: DeviceId,
        mut notification: Notification,
    ) -> Changes {
        // Icons and pictures live on disk (see crate::notifications).
        notification.icon = None;
        notification.image = None;
        let changes = self.note_app(device, &notification);
        let is_live = notification.live.is_some();
        let at = self.notifications.partition_point(|n| {
            let existing_live = n.notification.live.is_some();
            match (existing_live, is_live) {
                (true, false) => true,
                (false, true) => false,
                _ => n.notification.when >= notification.when,
            }
        });
        self.notifications.insert(at, NotificationView { device, notification });
        self.notifications.truncate(MAX_NOTIFICATIONS);
        changes
    }

    /// Keeps the name of an app that sent a notification, and which device it came from.
    fn note_app(&mut self, device: DeviceId, n: &Notification) -> Changes {
        let mut changes = Changes::NONE;
        if self.app_names.get(&n.app) != Some(&n.app_name) {
            self.app_names.insert(n.app.clone(), n.app_name.clone());
            changes |= Changes::APPS;
        }
        if self.app_senders.entry(n.app.clone()).or_default().insert(device) {
            changes |= Changes::APPS;
        }
        changes
    }

    /// The history says who sent the apps on the list too, also those from before
    /// that was kept with them.
    pub fn note_senders_from_history(&mut self) {
        for h in &self.history {
            let app = &h.notification.app;
            if self.app_names.contains_key(app) {
                self.app_senders.entry(app.clone()).or_default().insert(h.device);
            }
        }
    }

    /// `device` sent its whole list: what's on it, cleared here or not, is an app it uses.
    pub(super) fn note_list(&mut self, device: DeviceId, items: &[Notification]) -> Changes {
        if self.device(&device).is_none() {
            return Changes::NONE;
        }
        self.listed_devices.insert(device);
        let mut changes = Changes::NONE;
        for n in items.iter().filter(|n| self.app_names.contains_key(&n.app)) {
            if self.app_senders.entry(n.app.clone()).or_default().insert(device) {
                changes |= Changes::APPS;
            }
        }
        changes | self.forget_old_apps()
    }

    /// Whether the user chose how the app's notifications show.
    fn has_chosen_rule(&self, app: &str) -> bool {
        self.app_rule(app) != AppRule::Show
            || self.newer_app_rules.contains_key(app)
            || self.own_popup_apps.contains(app)
    }

    /// Takes `apps` off the list, but for those with a rule the user chose.
    fn forget_unruled(&mut self, apps: Vec<String>) -> Changes {
        let mut changes = Changes::NONE;
        for app in apps {
            if !self.has_chosen_rule(&app) {
                changes |= self.forget_app(&app);
            }
        }
        changes
    }

    /// `device` was unpaired: apps only it sent leave the list.
    pub(super) fn forget_apps_of(&mut self, device: DeviceId) -> Changes {
        self.listed_devices.remove(&device);
        let mut changes = Changes::NONE;
        let mut gone = Vec::new();
        for (app, senders) in &mut self.app_senders {
            if senders.remove(&device) {
                changes |= Changes::APPS;
                if senders.is_empty() {
                    gone.push(app.clone());
                }
            }
        }
        changes | self.forget_unruled(gone) | self.forget_old_apps()
    }

    /// Lets go of apps whose devices were all unpaired while nothing here heard of it.
    /// `paired`: the devices there are.
    pub fn keep_apps_of(&mut self, paired: &[DeviceId]) -> Changes {
        let before = self.app_senders.clone();
        let mut gone = Vec::new();
        for (app, senders) in &mut self.app_senders {
            senders.retain(|device| paired.contains(device));
            if senders.is_empty() {
                gone.push(app.clone());
            }
        }
        let changes = if self.app_senders == before { Changes::NONE } else { Changes::APPS };
        let mut changes = changes | self.forget_unruled(gone);
        if paired.iter().all(|id| self.device(id).is_some()) {
            changes |= self.forget_old_apps();
        }
        changes
    }

    /// A phone paired again as a new device: the apps it sent are the new one's.
    pub fn move_app_senders(&mut self, old: DeviceId, new: DeviceId) -> Changes {
        let mut changes = Changes::NONE;
        for senders in self.app_senders.values_mut() {
            if senders.remove(&old) {
                senders.insert(new);
                changes = Changes::APPS;
            }
        }
        changes
    }

    /// Apps from before their senders were kept leave the list when a device that's paired
    /// now can't have been the first to send them: their icon was saved before any of these
    /// was paired. One of these may still send such an app too, so that's looked at first:
    /// not before each phone has sent its whole list, and only with the history there to say
    /// what went away. Whatever can't be told stays.
    pub(super) fn forget_old_apps(&mut self) -> Changes {
        let oldest = self.devices.iter().map(|d| d.paired_at).min();
        if oldest.is_some() {
            let phones_listed =
                self.devices.iter().filter(|d| !d.is_pc()).all(|d| self.listed_devices.contains(&d.id));
            if !phones_listed || !self.history_enabled || !self.history_whole || self.history.is_empty() {
                return Changes::NONE;
            }
        }
        let gone = self
            .app_names
            .keys()
            .filter(|app| !self.app_senders.contains_key(*app))
            .filter(|app| {
                oldest.is_none_or(|paired| self.old_app_icons.get(*app).is_some_and(|at| *at < paired))
            })
            .cloned()
            .collect();
        self.forget_unruled(gone)
    }

    /// The rule for an app's notifications.
    pub fn app_rule(&self, app: &str) -> AppRule {
        self.app_rules.get(app).copied().unwrap_or_default()
    }

    /// Whether the app's rule lets `notification` pop up and make a sound. A
    /// one-time code does even while the app is open here: it's for something
    /// else on this PC.
    pub fn pops_up(&self, notification: &Notification) -> bool {
        match self.app_rule(&notification.app) {
            AppRule::Show => true,
            AppRule::NotWhenOpen => {
                !self.open_here.contains(&notification.app)
                    || crate::notifications::notification_otp(notification).is_some()
            }
            AppRule::Quiet | AppRule::Hidden => false,
        }
    }

    /// Keeps whether an app's version for this PC is open, for [`Self::pops_up`].
    pub fn set_open_here(&mut self, app: &str, open: bool) {
        if open {
            self.open_here.insert(app.to_owned());
        } else {
            self.open_here.remove(app);
        }
    }

    /// Whether `notification` can alert on Nectar Island: non-live and from an
    /// app whose rule allows pop-ups ([`Self::pops_up`]).
    pub fn is_alertable_notification(&self, notification: &Notification) -> bool {
        notification.live.is_none() && self.pops_up(notification)
    }

    /// The apps whose notifications are hidden on the PC; their chats stay
    /// out of Messages too (#530).
    pub fn hidden_apps(&self) -> BTreeSet<String> {
        self.app_rules
            .iter()
            .filter(|(_, rule)| **rule == AppRule::Hidden)
            .map(|(app, _)| app.clone())
            .collect()
    }

    pub fn set_app_rule(&mut self, app: &str, rule: AppRule) -> Changes {
        let replaced = self.newer_app_rules.remove(app).is_some();
        let changed = match rule {
            AppRule::Show => self.app_rules.remove(app).is_some(),
            rule => self.app_rules.insert(app.to_owned(), rule) != Some(rule),
        };
        if changed || replaced {
            Changes::APPS | Changes::NOTIFICATIONS | Changes::HISTORY | Changes::MESSAGES
        } else {
            Changes::NONE
        }
    }

    /// Whether an app's notifications pop up as NectarLink's own (#1732).
    pub fn set_own_popups(&mut self, app: &str, on: bool) -> Changes {
        let changed =
            if on { self.own_popup_apps.insert(app.to_owned()) } else { self.own_popup_apps.remove(app) };
        if changed { Changes::APPS } else { Changes::NONE }
    }

    /// Takes an app off the Settings list (#1063), with what was kept for it:
    /// its name, its rule and whether its group was open. Its icon file stays,
    /// shared with Apps and history. Its next notification brings it back as
    /// a new app, shown normally.
    pub fn forget_app(&mut self, app: &str) -> Changes {
        self.newer_app_rules.remove(app);
        self.newer_app_fields.remove(app);
        self.app_senders.remove(app);
        let named = self.app_names.remove(app).is_some();
        let rule = self.app_rules.remove(app);
        let expanded = self.expanded_apps.remove(app);
        let own_popups = self.own_popup_apps.remove(app);
        let mut changes = Changes::NONE;
        if named || rule.is_some() || expanded || own_popups {
            changes |= Changes::APPS;
        }
        if rule.is_some() {
            changes |= Changes::NOTIFICATIONS | Changes::HISTORY | Changes::MESSAGES;
        }
        if expanded {
            changes |= Changes::NOTIFICATIONS;
        }
        changes
    }

    /// Whether an app's notification group is expanded in the PC feed.
    pub fn is_app_expanded(&self, app: &str) -> bool {
        self.expanded_apps.contains(app)
    }

    pub fn set_app_expanded(&mut self, app: &str, expanded: bool) -> Changes {
        let changed =
            if expanded { self.expanded_apps.insert(app.to_owned()) } else { self.expanded_apps.remove(app) };
        if changed { Changes::APPS | Changes::NOTIFICATIONS } else { Changes::NONE }
    }

    pub fn toggle_app_expanded(&mut self, app: &str) -> Changes {
        let next = !self.is_app_expanded(app);
        self.set_app_expanded(app, next)
    }

    /// Whether `n` is a post the user cleared here, or the next step of a
    /// download they cleared. What ends the download (done, failed) isn't.
    pub fn is_cleared(&self, device: DeviceId, n: &Notification) -> bool {
        self.cleared
            .get(&(device, n.key.clone()))
            .is_some_and(|c| if c.download { is_download(n) } else { c.when == n.when })
    }

    /// Remembers that the user cleared a notification here (before it's
    /// removed); false when it isn't in the feed.
    pub fn mark_cleared(&mut self, device: DeviceId, key: &str) -> bool {
        let Some(n) = self.notifications.iter().find(|n| n.device == device && n.notification.key == key)
        else {
            return false;
        };
        let n = &n.notification;
        let post = ClearedPost { when: n.when, download: is_download(n), echo: !n.ongoing };
        self.cleared.insert((device, key.to_owned()), post);
        true
    }

    /// The phone removed a notification that isn't in the feed. After the
    /// answer to the dismissal itself, that's the end of a cleared download,
    /// and the next one under its key shows. Returns whether an entry was
    /// removed from `self.cleared` so the cleared store can persist it.
    pub(super) fn cleared_removed(&mut self, device: DeviceId, key: &str) -> bool {
        let id = (device, key.to_owned());
        match self.cleared.get_mut(&id) {
            Some(c) if c.download && c.echo => {
                c.echo = false;
                false
            }
            Some(c) if c.download => self.cleared.remove(&id).is_some(),
            _ => false,
        }
    }

    /// What Clear all takes: the notifications of `device`, or of every phone, that
    /// the phone lets go, but for apps hidden here.
    pub fn dismissible(&self, device: Option<DeviceId>) -> impl Iterator<Item = &NotificationView> {
        self.notifications.iter().filter(move |n| {
            device.is_none_or(|id| n.device == id)
                && !n.notification.ongoing
                && self.app_rule(&n.notification.app) != AppRule::Hidden
        })
    }

    /// Keeps which notifications made a sound or popped up on the phone ([`Self::alerted`]).
    pub(super) fn note_alerted(&mut self, event: &NodeEvent) {
        match event {
            NodeEvent::NotificationPosted { device, notification } if !notification.silent => {
                self.alerted.insert((*device, notification.key.clone()));
            }
            NodeEvent::NotificationsReset { device, items } => {
                self.alerted.extend(items.iter().filter(|n| !n.silent).map(|n| (*device, n.key.clone())));
            }
            _ => {}
        }
        let there = &self.notifications;
        self.alerted.retain(|(d, key)| there.iter().any(|n| n.device == *d && n.notification.key == *key));
    }

    /// Whether `n` made a sound or popped up on the phone, if not with its last update.
    pub fn has_alerted(&self, n: &NotificationView) -> bool {
        !n.notification.silent || self.alerted.contains(&(n.device, n.notification.key.clone()))
    }

    /// Records a user-initiated dismissal so the feed can offer Undo.
    pub fn record_dismissed(&mut self, views: Vec<NotificationView>, label: String) -> Changes {
        if views.is_empty() {
            return Changes::NONE;
        }
        self.clear_undo();
        self.last_dismissed = views;
        self.last_dismissed_label = label;
        Changes::NOTIFICATIONS
    }

    /// Restores the most recently dismissed notification(s) to the PC feed.
    pub fn undo_dismiss(&mut self) -> Changes {
        let views = std::mem::take(&mut self.last_dismissed);
        self.last_dismissed_label.clear();
        if views.is_empty() {
            return Changes::NONE;
        }
        let mut changes = Changes::NOTIFICATIONS;
        for view in views {
            let before = self.history.len();
            self.history
                .retain(|h| !(h.device == view.device && h.notification.key == view.notification.key));
            if self.history.len() != before {
                changes |= Changes::HISTORY;
            }
            self.notifications
                .retain(|n| !(n.device == view.device && n.notification.key == view.notification.key));
            self.cleared.remove(&(view.device, view.notification.key.clone()));
            changes |= self.insert_notification(view.device, view.notification);
        }
        changes
    }

    pub fn clear_undo(&mut self) -> Changes {
        if self.last_dismissed.is_empty() && self.last_dismissed_label.is_empty() {
            return Changes::NONE;
        }
        for view in self.last_dismissed.drain(..) {
            if !self
                .notifications
                .iter()
                .any(|n| n.device == view.device && n.notification.key == view.notification.key)
            {
                self.notification_images.remove(&(view.device, view.notification.key));
            }
        }
        self.last_dismissed_label.clear();
        Changes::NOTIFICATIONS
    }

    /// Records where a notification's picture is stored.
    pub fn set_notification_image(&mut self, key: (DeviceId, String), path: PathBuf) -> Changes {
        if self.notification_images.get(&key) == Some(&path) {
            return Changes::NONE;
        }
        self.notification_images.insert(key, path);
        Changes::NOTIFICATIONS
    }

    /// Applies a notification event along with where its pictures were saved
    /// (`None`: the notification came without one).
    pub fn apply_with_images(
        &mut self,
        event: &NodeEvent,
        images: Vec<((DeviceId, String), Option<PathBuf>)>,
    ) -> Changes {
        // A snapshot leaves pictures out when it runs short of room, so there a
        // missing picture only means "none" for a notification this PC hasn't
        // seen yet (a new post under a reused key). Single posts always carry theirs.
        let unchanged: Vec<(DeviceId, String)> = match event {
            NodeEvent::NotificationsReset { device, items } => items
                .iter()
                .filter(|n| {
                    n.image.is_none()
                        && self.notifications.iter().any(|v| {
                            v.device == *device
                                && v.notification.key == n.key
                                && v.notification.when == n.when
                                && v.notification.title == n.title
                                && v.notification.text == n.text
                        })
                })
                .map(|n| (*device, n.key.clone()))
                .collect(),
            _ => Vec::new(),
        };
        let mut changes = self.apply(event);
        for (key, path) in images {
            if self.cleared.contains_key(&key)
                && !self.notifications.iter().any(|n| n.device == key.0 && n.notification.key == key.1)
            {
                continue;
            }
            changes |= match path {
                Some(path) => self.set_notification_image(key, path),
                None if unchanged.contains(&key) => Changes::NONE,
                None => self.clear_notification_image(&key),
            };
        }
        changes
    }

    /// Forgets a notification's picture. Apps reuse a key for new posts (X
    /// does), and one without a picture must not show the previous one's.
    pub fn clear_notification_image(&mut self, key: &(DeviceId, String)) -> Changes {
        if self.notification_images.remove(key).is_some() { Changes::NOTIFICATIONS } else { Changes::NONE }
    }

    /// Records where an app's icon is stored.
    pub fn set_app_icon(&mut self, app: &str, path: PathBuf) -> Changes {
        if self.app_icons.get(app) == Some(&path) {
            return Changes::NONE;
        }
        self.app_icons.insert(app.to_owned(), path);
        Changes::NOTIFICATIONS | Changes::APPS
    }
}
