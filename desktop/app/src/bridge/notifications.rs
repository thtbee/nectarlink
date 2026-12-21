// SPDX-License-Identifier: GPL-3.0-or-later
//! `NotificationModel`: phone notifications (newest first) as a Qt list
//! model, plus the commands QML runs on them.

use crate::i18n::tr;
use std::{
    collections::{HashMap, HashSet},
    pin::Pin,
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant};
use nectarlink_core::DeviceId;

use super::{Edit, diff};
use crate::{
    core_host, icons,
    state::{AppRule, AppState, Changes, NotificationView, SentReply},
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
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qproperty(i32, count)]
        #[qproperty(i32, visible_count, cxx_name = "visibleCount")]
        #[qproperty(bool, has_dismissible, cxx_name = "hasDismissible")]
        /// Non-live notifications from apps allowed to alert on Nectar Island.
        #[qproperty(i32, alert_count, cxx_name = "alertCount")]
        /// Incremented whenever a new or updated alertable notification arrives.
        #[qproperty(i32, alert_revision, cxx_name = "alertRevision")]
        /// Keep a day of history.
        #[qproperty(bool, history_enabled, cxx_name = "historyEnabled", READ, NOTIFY)]
        /// Apps that sent notifications, as JSON sorted by name:
        /// [{ "app", "name", "icon", "rule": "show" | "quiet" | "hidden" }].
        #[qproperty(QString, apps, READ, NOTIFY)]
        /// Non-empty when a recent dismissal can be undone in the feed.
        #[qproperty(QString, undo_label, cxx_name = "undoLabel", READ, NOTIFY)]
        /// The newest notification's app name, title, app icon (a file
        /// URL or ""), device ID and key, for the Island (#325).
        #[qproperty(QString, latest_app, cxx_name = "latestApp")]
        #[qproperty(QString, latest_title, cxx_name = "latestTitle")]
        #[qproperty(QString, latest_icon, cxx_name = "latestIcon")]
        #[qproperty(QString, latest_device, cxx_name = "latestDevice")]
        #[qproperty(QString, latest_key, cxx_name = "latestKey")]
        /// What the Notifications page searches for. While it's set, the rows
        /// are only the notifications that match, each on its own, so a match
        /// inside a collapsed group shows too. Counts ignore it.
        #[qproperty(QString, search, READ, WRITE = set_search, NOTIFY)]
        #[qproperty(QString, preview_device, cxx_name = "previewDevice", READ, WRITE = set_preview_device, NOTIFY)]
        #[qproperty(i32, preview_limit, cxx_name = "previewLimit", READ, WRITE = set_preview_limit, NOTIFY)]
        #[qproperty(QString, device_filter, cxx_name = "deviceFilter", READ, WRITE = set_device_filter, NOTIFY)]
        type NotificationModel = super::NotificationModelRust;
    }

    unsafe extern "RustQt" {
        #[cxx_name = "setPreviewDevice"]
        fn set_preview_device(self: Pin<&mut NotificationModel>, value: QString);
        #[cxx_name = "setPreviewLimit"]
        fn set_preview_limit(self: Pin<&mut NotificationModel>, value: i32);
        #[cxx_name = "setDeviceFilter"]
        fn set_device_filter(self: Pin<&mut NotificationModel>, value: QString);
        #[cxx_name = "setSearch"]
        fn set_search(self: Pin<&mut NotificationModel>, search: QString);
    }

    // Inherited from QAbstractListModel.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(
            self: Pin<&mut NotificationModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut NotificationModel>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(
            self: Pin<&mut NotificationModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut NotificationModel>);
        #[inherit]
        fn index(self: &NotificationModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut NotificationModel>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &NotificationModel, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &NotificationModel) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &NotificationModel, parent: &QModelIndex) -> i32;

        /// How many notifications a device has here.
        #[qinvokable]
        #[cxx_name = "countFor"]
        fn count_for(self: &NotificationModel, device: &QString) -> i32;
        /// Dismisses it here and on the phone.
        #[qinvokable]
        fn dismiss(self: &NotificationModel, device: &QString, key: &QString);
        /// Dismisses all notifications from one app on a device (here and on the phone).
        #[qinvokable]
        #[cxx_name = "dismissGroup"]
        fn dismiss_group(self: &NotificationModel, device: &QString, app: &QString);
        /// Dismisses all of a device's notifications (or all devices' when `device` is empty).
        #[qinvokable]
        #[cxx_name = "dismissAll"]
        fn dismiss_all(self: &NotificationModel, device: &QString);
        /// Toggles whether an app's notification group is expanded in the feed.
        #[qinvokable]
        #[cxx_name = "toggleGroup"]
        fn toggle_group(self: &NotificationModel, app: &QString);
        /// Restores the most recently dismissed notification or group to the PC feed.
        #[qinvokable]
        #[cxx_name = "undoDismiss"]
        fn undo_dismiss(self: &NotificationModel);
        /// Hides the undo banner.
        #[qinvokable]
        #[cxx_name = "clearUndo"]
        fn clear_undo(self: &NotificationModel);
        /// Runs one of its actions on the phone.
        #[qinvokable]
        #[cxx_name = "runAction"]
        fn run_action(self: &NotificationModel, device: &QString, key: &QString, action: &QString);
        /// It was opened here: the Notifications badge stops counting it (#1104).
        #[qinvokable]
        #[cxx_name = "markSeen"]
        fn mark_seen(self: &NotificationModel, device: &QString, key: &QString);
        /// Opens a text or call notification in Messages or Calls, when that's
        /// turned on and the phone can show it there; false means to open the
        /// phone's app instead.
        #[qinvokable]
        #[cxx_name = "openInApp"]
        fn open_in_app(self: &NotificationModel, device: &QString, key: &QString) -> bool;
        /// Whether the phone can show it in Messages or Calls. The caller checks
        /// `Preferences.openNotificationsInApp` itself (#1512).
        #[qinvokable]
        #[cxx_name = "canOpenInApp"]
        fn can_open_in_app(self: &NotificationModel, device: &QString, key: &QString) -> bool;
        /// Sends a reply through its reply action.
        #[qinvokable]
        fn reply(self: &NotificationModel, device: &QString, key: &QString, action: &QString, text: &QString);
        /// "show", "quiet" (no pop-ups) or "hidden".
        #[qinvokable]
        #[cxx_name = "appRule"]
        fn app_rule(self: &NotificationModel, app: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "setAppRule"]
        fn set_app_rule(self: &NotificationModel, app: &QString, rule: &QString);
        /// Takes an app off the per-app list, with its rule (#1063). It comes
        /// back with its next notification.
        #[qinvokable]
        #[cxx_name = "removeApp"]
        fn remove_app(self: &NotificationModel, app: &QString);
        #[qinvokable]
        #[cxx_name = "setHistoryEnabled"]
        fn set_history_enabled_by_user(self: &NotificationModel, on: bool);
        #[qinvokable]
        #[cxx_name = "clearHistory"]
        fn clear_history(self: &NotificationModel);
        /// Copies a detected one-time code to the PC clipboard without syncing it back.
        #[qinvokable]
        #[cxx_name = "copyCode"]
        fn copy_code(self: &NotificationModel, code: &QString);
        /// Copies a notification's text (and its title, when given) to the PC clipboard.
        #[qinvokable]
        #[cxx_name = "copyText"]
        fn copy_text(self: &NotificationModel, title: &QString, text: &QString);
    }

    impl cxx_qt::Threading for NotificationModel {}
    impl cxx_qt::Initialize for NotificationModel {}
}

/// A row: the notification plus what the UI needs to show it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    view: NotificationView,
    device_name: String,
    /// A file URL, or "" (the UI then shows the app's initial).
    icon_url: String,
    /// The notification's picture as a file URL, or "".
    image_url: String,
    /// Replies sent from this PC.
    replies: Vec<SentReply>,
    /// Total notifications in this `(device, app)` group (`1` if ungrouped or live).
    group_count: i32,
    /// Index within the `(device, app)` group (`0` is the newest / lead item).
    group_index: i32,
    /// Whether this `(device, app)` group is currently expanded.
    group_expanded: bool,
    /// Short preview of older notifications in the group when collapsed.
    group_summary: String,
}

#[derive(Default)]
pub struct NotificationModelRust {
    count: i32,
    visible_count: i32,
    has_dismissible: bool,
    alert_count: i32,
    alert_revision: i32,
    history_enabled: bool,
    apps: QString,
    undo_label: QString,
    latest_app: QString,
    latest_title: QString,
    latest_icon: QString,
    latest_device: QString,
    latest_key: QString,
    preview_device: QString,
    preview_limit: i32,
    device_filter: QString,
    search: QString,
    rows: Vec<Row>,
    /// Notifications per device (`DeviceId` as text), search or not.
    device_counts: HashMap<String, i32>,
}

/// Model roles (Qt::UserRole + n).
const ROLES: &[&str] = &[
    "deviceId",
    "deviceName",
    "key",
    "app",
    "appName",
    "title",
    "text",
    "sub",
    "when",
    "iconUrl",
    "imageUrl",
    "actions",
    "replyAction",
    "replyLabel",
    "silent",
    "ongoing",
    "replies",
    "otpCode",
    "live",
    "groupCount",
    "groupIndex",
    "groupExpanded",
    "groupSummary",
];
const USER_ROLE: i32 = 0x0100;

fn role_value(row: &Row, role: &str) -> QVariant {
    let text = |s: &str| QVariant::from(&QString::from(s));
    let n = &row.view.notification;
    let reply = n.actions.iter().find(|a| a.reply);
    match role {
        "deviceId" => text(&row.view.device.to_string()),
        "deviceName" => text(&row.device_name),
        "key" => text(&n.key),
        "app" => text(&n.app),
        "appName" => text(&n.app_name),
        "title" => text(n.title.as_deref().unwrap_or_default()),
        "text" => text(n.text.as_deref().unwrap_or_default()),
        "sub" => text(n.sub.as_deref().unwrap_or_default()),
        "when" => QVariant::from(&(n.when as f64)),
        "iconUrl" => text(&row.icon_url),
        "imageUrl" => text(&row.image_url),
        // Buttons other than the reply, as JSON: [{ "id", "title" }].
        "actions" => text(
            &serde_json::Value::from(
                n.actions
                    .iter()
                    .filter(|a| !a.reply)
                    .map(|a| serde_json::json!({ "id": a.id, "title": a.title }))
                    .collect::<Vec<_>>(),
            )
            .to_string(),
        ),
        "replyAction" => text(reply.map_or("", |a| a.id.as_str())),
        "replyLabel" => text(reply.map_or("", |a| a.title.as_str())),
        "silent" => QVariant::from(&n.silent),
        "ongoing" => QVariant::from(&n.ongoing),
        // As JSON: [{ "text", "pending" }].
        "replies" => text(
            &serde_json::Value::from(
                row.replies
                    .iter()
                    .map(|r| serde_json::json!({ "text": r.text, "pending": r.pending }))
                    .collect::<Vec<_>>(),
            )
            .to_string(),
        ),
        "otpCode" => text(&crate::notifications::notification_otp(n).unwrap_or_default()),
        "live" => match &n.live {
            Some(live) => text(
                &serde_json::json!({
                    "progress": live.progress.unwrap_or(0),
                    "max": live.max.unwrap_or(0),
                    "indeterminate": live.indeterminate,
                    "chip": live.chip.as_deref().unwrap_or_default(),
                    "segments": live.segments.iter().map(|s| serde_json::json!({
                        "length": s.length,
                        "color": s.color.map(|c| format!("#{:06X}", c & 0x00FF_FFFF)).unwrap_or_default(),
                    })).collect::<Vec<_>>(),
                    "points": live.points.iter().map(|p| serde_json::json!({
                        "position": p.position,
                        "color": p.color.map(|c| format!("#{:06X}", c & 0x00FF_FFFF)).unwrap_or_default(),
                    })).collect::<Vec<_>>(),
                    "chronometer": live.chronometer,
                    "countdown": live.countdown,
                    "when": n.when,
                })
                .to_string(),
            ),
            None => text(""),
        },
        "groupCount" => QVariant::from(&row.group_count),
        "groupIndex" => QVariant::from(&row.group_index),
        "groupExpanded" => QVariant::from(&row.group_expanded),
        "groupSummary" => text(&row.group_summary),
        _ => QVariant::default(),
    }
}

fn rule_name(rule: AppRule) -> &'static str {
    match rule {
        AppRule::Show => "show",
        AppRule::Quiet => "quiet",
        AppRule::Hidden => "hidden",
    }
}

/// The apps list for Settings (see the `apps` property).
fn apps_json(s: &AppState) -> String {
    let mut apps: Vec<(&String, &String)> = s.app_names.iter().collect();
    apps.sort_by_key(|(app, name)| (name.to_lowercase(), (*app).clone()));
    serde_json::Value::from(
        apps.into_iter()
            .map(|(app, name)| {
                serde_json::json!({
                    "app": app,
                    "name": name,
                    "icon": s.app_icons.get(app).map(|p| icons::file_url(p)).unwrap_or_default(),
                    "rule": rule_name(s.app_rule(app)),
                })
            })
            .collect::<Vec<_>>(),
    )
    .to_string()
}

fn make_row(
    s: &AppState,
    view: &NotificationView,
    group_count: i32,
    group_index: i32,
    group_expanded: bool,
    group_summary: String,
) -> Row {
    Row {
        device_name: s.name_of(&view.device).unwrap_or_default(),
        icon_url: s.app_icons.get(&view.notification.app).map(|p| icons::file_url(p)).unwrap_or_default(),
        image_url: s
            .notification_images
            .get(&(view.device, view.notification.key.clone()))
            .map(|p| icons::file_url(p))
            .unwrap_or_default(),
        replies: s.replies.get(&(view.device, view.notification.key.clone())).cloned().unwrap_or_default(),
        view: view.clone(),
        group_count,
        group_index,
        group_expanded,
        group_summary,
    }
}

/// The notifications the feed shows: all but those of hidden apps.
fn visible(s: &AppState) -> impl Iterator<Item = &NotificationView> {
    s.notifications.iter().filter(|view| s.app_rule(&view.notification.app) != AppRule::Hidden)
}

/// The search text as the page compares it: trimmed and lowercased.
fn normalize_search(search: &str) -> String {
    search.trim().to_lowercase()
}

/// Whether a notification contains `query` (already normalized) in its app
/// name, title, text, subtext or phone name. The fields are joined with
/// spaces, like the page's own filter, so a query can span two of them.
fn matches_search(s: &AppState, view: &NotificationView, query: &str) -> bool {
    let n = &view.notification;
    let device = s.name_of(&view.device).unwrap_or_default();
    let fields = [
        n.app_name.as_str(),
        n.title.as_deref().unwrap_or_default(),
        n.text.as_deref().unwrap_or_default(),
        n.sub.as_deref().unwrap_or_default(),
        device.as_str(),
    ];
    fields.into_iter().filter(|f| !f.is_empty()).collect::<Vec<_>>().join(" ").to_lowercase().contains(query)
}

/// Builds display rows from [`AppState`], keeping Live Updates ungrouped at the top
/// and grouping regular notifications by `(device, app)` in order of each app's
/// newest notification. Collapsed groups emit only their lead item (`group_index == 0`).
///
/// With a search, every notification is checked, including the older ones in
/// collapsed groups, and each match is its own row, in the same order. The
/// groups' expanded state isn't touched, so clearing the search restores it.
fn build_rows(s: &AppState, search: &str, device: Option<DeviceId>, limit: usize) -> Vec<Row> {
    let query = normalize_search(search);
    let visible: Vec<&NotificationView> =
        visible(s).filter(|v| device.is_none_or(|id| id == v.device)).collect();
    let mut rows = Vec::with_capacity(visible.len().min(limit));
    // Group regular notifications in a single O(N) pass, preserving newest-first order.
    let mut groups: HashMap<(DeviceId, &str), Vec<&NotificationView>> = HashMap::new();
    for &view in &visible {
        if view.notification.live.is_none() {
            groups.entry((view.device, view.notification.app.as_str())).or_default().push(view);
        }
    }
    let mut seen_groups: HashSet<(DeviceId, &str)> = HashSet::with_capacity(groups.len());

    for &view in &visible {
        if rows.len() >= limit {
            break;
        }
        if view.notification.live.is_some() {
            if query.is_empty() || matches_search(s, view, &query) {
                rows.push(make_row(s, view, 1, 0, false, String::new()));
            }
            continue;
        }
        let group_key = (view.device, view.notification.app.as_str());
        if !seen_groups.insert(group_key) {
            continue;
        }
        let Some(members) = groups.get(&group_key) else {
            continue;
        };
        if !query.is_empty() {
            for &member in members.iter().filter(|v| matches_search(s, v, &query)).take(limit - rows.len()) {
                rows.push(make_row(s, member, 1, 0, false, String::new()));
            }
            continue;
        }
        let group_count = members.len() as i32;
        let group_expanded = group_count > 1 && s.is_app_expanded(group_key.1);
        let group_summary = if group_count > 1 {
            members[1..].iter().filter_map(|v| summary_line(v)).take(2).collect::<Vec<_>>().join(" · ")
        } else {
            String::new()
        };
        rows.push(make_row(s, members[0], group_count, 0, group_expanded, group_summary));
        if group_expanded {
            for (idx, &member) in members.iter().enumerate().skip(1).take(limit - rows.len()) {
                rows.push(make_row(s, member, group_count, idx as i32, true, String::new()));
            }
        }
    }
    rows
}

/// What an older notification adds to its group's summary: its title, or
/// its text when the title is blank, trimmed.
fn summary_line(view: &NotificationView) -> Option<&str> {
    let n = &view.notification;
    n.title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| n.text.as_deref().filter(|t| !t.trim().is_empty()))
        .map(str::trim)
}

/// Home's preview: the first `limit` rows of `device`'s feed, the same rows
/// [`build_rows`] makes without a search. `build_rows` groups every
/// notification first, a map entry and a list per app, for the few rows
/// the card shows; here the apps that reach the preview are found first and
/// one more pass over the feed counts and summarizes only those.
fn preview_rows(s: &AppState, device: DeviceId, limit: usize) -> Vec<Row> {
    enum Entry<'a> {
        Live(&'a NotificationView),
        Group(usize),
    }
    struct Group<'a> {
        app: &'a str,
        lead: &'a NotificationView,
        expandable: bool,
        count: usize,
        /// The members after the lead the preview can show, when expanded.
        more: Vec<&'a NotificationView>,
        summary: [&'a str; 2],
        summary_len: usize,
    }
    let most = limit.min(s.notifications.len());
    let mut entries: Vec<Entry> = Vec::with_capacity(most);
    let mut groups: Vec<Group> = Vec::new();
    // Each entry makes at least one row, so `limit` of them are enough.
    for view in visible(s).filter(|v| v.device == device) {
        if entries.len() >= limit {
            break;
        }
        if view.notification.live.is_some() {
            entries.push(Entry::Live(view));
            continue;
        }
        let app = view.notification.app.as_str();
        if groups.iter().any(|g| g.app == app) {
            continue;
        }
        entries.push(Entry::Group(groups.len()));
        groups.push(Group {
            app,
            lead: view,
            expandable: s.is_app_expanded(app),
            count: 0,
            more: Vec::new(),
            summary: [""; 2],
            summary_len: 0,
        });
    }
    if !groups.is_empty() {
        // A group's app isn't hidden (it came from the visible feed), so
        // its members need no rule lookup; the first one met is its lead.
        for view in s.notifications.iter().filter(|v| v.device == device && v.notification.live.is_none()) {
            let Some(g) = groups.iter_mut().find(|g| g.app == view.notification.app) else {
                continue;
            };
            g.count += 1;
            if g.count == 1 {
                continue;
            }
            if g.expandable && g.more.len() + 1 < limit {
                g.more.push(view);
            }
            if g.summary_len < 2
                && let Some(line) = summary_line(view)
            {
                g.summary[g.summary_len] = line;
                g.summary_len += 1;
            }
        }
    }
    let mut rows = Vec::with_capacity(most);
    for entry in entries {
        if rows.len() >= limit {
            break;
        }
        match entry {
            Entry::Live(view) => rows.push(make_row(s, view, 1, 0, false, String::new())),
            Entry::Group(i) => {
                let g = &groups[i];
                let group_count = g.count as i32;
                let group_expanded = group_count > 1 && g.expandable;
                let group_summary =
                    if group_count > 1 { g.summary[..g.summary_len].join(" · ") } else { String::new() };
                rows.push(make_row(s, g.lead, group_count, 0, group_expanded, group_summary));
                if group_expanded {
                    for (idx, &member) in g.more.iter().enumerate().take(limit - rows.len()) {
                        rows.push(make_row(s, member, group_count, idx as i32 + 1, true, String::new()));
                    }
                }
            }
        }
    }
    rows
}

/// How many notifications the feed has per device, whatever the search.
fn device_counts(s: &AppState) -> HashMap<String, i32> {
    let mut counts = HashMap::new();
    for view in visible(s) {
        *counts.entry(view.device.to_string()).or_insert(0) += 1;
    }
    counts
}

/// Notifications that can alert on Nectar Island: non-live notifications
/// from apps whose rule allows pop-ups.
fn alertable(s: &AppState) -> impl Iterator<Item = &NotificationView> {
    s.notifications.iter().filter(|view| s.is_alertable_notification(&view.notification))
}

/// How many alertable (non-live, non-quiet, non-hidden) notifications are in the feed.
fn alertable_count(s: &AppState) -> i32 {
    alertable(s).count() as i32
}

/// The notification Nectar Island should show: the most recent alertable
/// post if it is still in the feed, otherwise the newest alertable one.
fn latest(s: &AppState) -> (String, String, String, String, String) {
    let chosen = s
        .last_alert_notification
        .as_ref()
        .and_then(|(device, key)| {
            alertable(s).find(|view| view.device == *device && view.notification.key == *key)
        })
        .or_else(|| alertable(s).max_by_key(|view| view.notification.when));
    chosen
        .map(|view| {
            let n = &view.notification;
            let app = if n.app_name.trim().is_empty() { n.app.clone() } else { n.app_name.clone() };
            let icon = s.app_icons.get(&n.app).map(|p| icons::file_url(p)).unwrap_or_default();
            (app, n.title.clone().unwrap_or_default(), icon, view.device.to_string(), n.key.clone())
        })
        .unwrap_or_default()
}

fn dismissible_for(s: &AppState, device: Option<DeviceId>) -> Vec<NotificationView> {
    s.notifications
        .iter()
        .filter(|n| {
            device.is_none_or(|id| n.device == id)
                && !n.notification.ongoing
                && s.app_rule(&n.notification.app) != AppRule::Hidden
        })
        .cloned()
        .collect()
}

fn key_of(row: &Row) -> (DeviceId, String) {
    (row.view.device, row.view.notification.key.clone())
}

impl cxx_qt::Initialize for qobject::NotificationModel {
    fn initialize(self: Pin<&mut Self>) {
        super::subscribe(
            self.qt_thread(),
            Changes::NOTIFICATIONS | Changes::DEVICES | Changes::APPS | Changes::HISTORY,
            Self::refresh,
        );
    }
}

impl qobject::NotificationModel {
    pub fn set_preview_device(mut self: Pin<&mut Self>, value: QString) {
        if self.preview_device == value {
            return;
        }
        self.as_mut().rust_mut().preview_device = value;
        self.as_mut().preview_device_changed();
        self.refresh();
    }

    pub fn set_preview_limit(mut self: Pin<&mut Self>, value: i32) {
        if self.preview_limit == value {
            return;
        }
        self.as_mut().rust_mut().preview_limit = value;
        self.as_mut().preview_limit_changed();
        self.refresh();
    }

    pub fn set_device_filter(mut self: Pin<&mut Self>, value: QString) {
        if self.device_filter == value {
            return;
        }
        self.as_mut().rust_mut().device_filter = value;
        self.as_mut().device_filter_changed();
        self.refresh();
    }

    pub fn set_search(mut self: Pin<&mut Self>, search: QString) {
        if self.search == search {
            return;
        }
        self.as_mut().rust_mut().search = search;
        self.as_mut().search_changed();
        self.refresh();
    }

    fn refresh(mut self: Pin<&mut Self>) {
        let preview = String::from(&self.preview_device);
        if !preview.is_empty() {
            let limit = self.preview_limit.max(0) as usize;
            let rows = preview
                .parse::<DeviceId>()
                .ok()
                .filter(|_| limit > 0)
                .map_or_else(Vec::new, |id| core_host::host().hub.read(|s| preview_rows(s, id, limit)));
            self.update_rows(rows);
            return;
        }
        let search = String::from(&self.search);
        let device = String::from(&self.device_filter);
        let (
            new,
            apps,
            history,
            undo_label,
            (app, title, icon, latest_dev, latest_k),
            counts,
            alert_count,
            alert_revision,
        ) = core_host::host().hub.read(|s| {
            (
                match device.parse::<DeviceId>() {
                    Ok(id) => build_rows(s, &search, Some(id), usize::MAX),
                    Err(_) if device.is_empty() => build_rows(s, &search, None, usize::MAX),
                    Err(_) => Vec::new(),
                },
                apps_json(s),
                s.history_enabled,
                s.last_dismissed_label.clone(),
                latest(s),
                device_counts(s),
                alertable_count(s),
                s.notification_alert_revision as i32,
            )
        });
        if String::from(&self.apps) != apps {
            self.as_mut().set_apps(QString::from(&apps));
        }
        if String::from(&self.undo_label) != undo_label {
            self.as_mut().set_undo_label(QString::from(&undo_label));
        }
        self.as_mut().set_history_enabled(history);
        self.as_mut().update_rows(new);
        // Before alertRevision: the Island reads these when alertRevision changes.
        self.as_mut().set_latest_app(QString::from(&app));
        self.as_mut().set_latest_title(QString::from(&title));
        self.as_mut().set_latest_icon(QString::from(&icon));
        self.as_mut().set_latest_device(QString::from(&latest_dev));
        self.as_mut().set_latest_key(QString::from(&latest_k));
        let count: i32 = counts.values().sum();
        let redistributed = count == self.count && counts != self.device_counts;
        self.as_mut().rust_mut().device_counts = counts;
        self.as_mut().set_alert_count(alert_count);
        self.as_mut().set_alert_revision(alert_revision);
        if redistributed {
            // Home reads countFor() on this signal even when the total is unchanged.
            self.count_changed();
        } else {
            self.set_count(count);
        }
    }

    fn update_rows(mut self: Pin<&mut Self>, new: Vec<Row>) {
        let root = QModelIndex::default();
        for edit in diff(&self.rows, &new, key_of) {
            match edit {
                Edit::Remove(row) => {
                    let r = row as i32;
                    // SAFETY: row exists; begin/end are balanced.
                    unsafe {
                        self.as_mut().begin_remove_rows(&root, r, r);
                        self.as_mut().rust_mut().rows.remove(row);
                        self.as_mut().end_remove_rows();
                    }
                }
                Edit::Insert(row) => {
                    let r = row as i32;
                    // SAFETY: row <= len; begin/end are balanced.
                    unsafe {
                        self.as_mut().begin_insert_rows(&root, r, r);
                        self.as_mut().rust_mut().rows.insert(row, new[row].clone());
                        self.as_mut().end_insert_rows();
                    }
                }
                Edit::Change(row) => {
                    self.as_mut().rust_mut().rows[row] = new[row].clone();
                    let index = self.index(row as i32, 0, &root);
                    self.as_mut().data_changed(&index, &index, &QList::default());
                }
            }
        }
        self.as_mut().set_visible_count(new.len() as i32);
        self.as_mut().set_has_dismissible(new.iter().any(|r| {
            !r.view.notification.ongoing || (r.group_index == 0 && !r.group_expanded && r.group_count > 1)
        }));
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let row = usize::try_from(index.row()).ok();
        let role = usize::try_from(role - USER_ROLE).ok().and_then(|r| ROLES.get(r));
        match (row.and_then(|r| self.rows.get(r)), role) {
            (Some(row), Some(role)) => role_value(row, role),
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

    pub fn count_for(&self, device: &QString) -> i32 {
        self.device_counts.get(&String::from(device)).copied().unwrap_or(0)
    }

    pub fn dismiss(&self, device: &QString, key: &QString) {
        let dev_str = String::from(device);
        let key_str = String::from(key);
        if let Ok(dev_id) = dev_str.parse::<DeviceId>() {
            let found = core_host::host().hub.read(|s| {
                s.notifications.iter().find(|n| n.device == dev_id && n.notification.key == key_str).cloned()
            });
            // The phone won't dismiss these, so it would only come back.
            if found.as_ref().is_some_and(|v| v.notification.ongoing) {
                return;
            }
            if let Some(view) = found {
                let label = if view.notification.app_name.is_empty() {
                    tr!("Notifications", "Notification dismissed")
                } else {
                    tr!("Notifications", "Dismissed from %1", view.notification.app_name)
                };
                core_host::host().hub.update(|s| s.record_dismissed(vec![view], label));
            }
        }
        crate::notifications::dismiss(&dev_str, key_str);
    }

    pub fn dismiss_group(&self, device: &QString, app: &QString) {
        let dev_str = String::from(device);
        let app_str = String::from(app);
        let Ok(dev_id) = dev_str.parse::<DeviceId>() else { return };
        let views: Vec<NotificationView> = core_host::host().hub.read(|s| {
            s.notifications
                .iter()
                .filter(|n| n.device == dev_id && n.notification.app == app_str && !n.notification.ongoing)
                .cloned()
                .collect()
        });
        if views.is_empty() {
            return;
        }
        let app_name = views[0].notification.app_name.clone();
        let count = views.len();
        let label = if count == 1 {
            tr!("Notifications", "Dismissed from %1", app_name)
        } else {
            tr!("Notifications", "Dismissed %1 from %2", count, app_name)
        };
        let keys: Vec<String> = views.iter().map(|v| v.notification.key.clone()).collect();
        core_host::host().hub.update(|s| s.record_dismissed(views, label));
        for key in keys {
            crate::notifications::dismiss(&dev_str, key);
        }
    }

    pub fn dismiss_all(&self, device: &QString) {
        let dev_str = String::from(device);
        let filter_dev = if dev_str.is_empty() {
            None
        } else {
            let Ok(dev_id) = dev_str.parse::<DeviceId>() else { return };
            Some(dev_id)
        };
        let views = core_host::host().hub.read(|s| dismissible_for(s, filter_dev));
        if views.is_empty() {
            return;
        }
        let count = views.len();
        let label = if count == 1 {
            tr!("Notifications", "Notification dismissed")
        } else {
            tr!("Notifications", "Dismissed %1 notifications", count)
        };
        let targets: Vec<(String, String)> =
            views.iter().map(|v| (v.device.to_string(), v.notification.key.clone())).collect();
        core_host::host().hub.update(|s| s.record_dismissed(views, label));
        for (target_dev, key) in targets {
            crate::notifications::dismiss(&target_dev, key);
        }
    }

    pub fn toggle_group(&self, app: &QString) {
        let app_str = String::from(app);
        core_host::host().hub.update(|s| s.toggle_app_expanded(&app_str));
    }

    pub fn undo_dismiss(&self) {
        core_host::host().hub.update(AppState::undo_dismiss);
        crate::badges::publish();
    }

    pub fn clear_undo(&self) {
        core_host::host().hub.update(AppState::clear_undo);
    }

    pub fn run_action(&self, device: &QString, key: &QString, action: &QString) {
        crate::notifications::run_action(
            &String::from(device),
            String::from(key),
            String::from(action),
            None,
        );
    }

    pub fn app_rule(&self, app: &QString) -> QString {
        let rule = core_host::host().hub.read(|s| s.app_rule(&String::from(app)));
        QString::from(rule_name(rule))
    }

    pub fn set_app_rule(&self, app: &QString, rule: &QString) {
        let rule = match String::from(rule).as_str() {
            "quiet" => AppRule::Quiet,
            "hidden" => AppRule::Hidden,
            _ => AppRule::Show,
        };
        crate::notifications::set_app_rule(&String::from(app), rule);
    }

    pub fn remove_app(&self, app: &QString) {
        crate::notifications::forget_app(&String::from(app));
    }

    pub fn set_history_enabled_by_user(&self, on: bool) {
        core_host::host().hub.update(|s| s.set_history_enabled(on));
    }

    pub fn clear_history(&self) {
        core_host::host().hub.update(AppState::clear_history);
    }

    pub fn copy_code(&self, code: &QString) {
        crate::notifications::copy_otp(&String::from(code));
    }

    pub fn copy_text(&self, title: &QString, text: &QString) {
        crate::notifications::copy_text(&String::from(title), &String::from(text));
    }

    pub fn mark_seen(&self, device: &QString, key: &QString) {
        if let Ok(device) = String::from(device).parse::<DeviceId>() {
            crate::badges::notification_seen(device, &String::from(key));
        }
    }

    pub fn can_open_in_app(&self, device: &QString, key: &QString) -> bool {
        match String::from(device).parse::<DeviceId>() {
            Ok(device) => crate::notifications::can_open_in_app(device, &String::from(key)),
            Err(_) => false,
        }
    }

    pub fn open_in_app(&self, device: &QString, key: &QString) -> bool {
        match String::from(device).parse::<DeviceId>() {
            Ok(device) => crate::notifications::open_in_app(device, &String::from(key)),
            Err(_) => false,
        }
    }

    fn set_history_enabled(mut self: Pin<&mut Self>, on: bool) {
        if self.history_enabled != on {
            self.as_mut().rust_mut().history_enabled = on;
            self.history_enabled_changed();
        }
    }

    fn set_apps(mut self: Pin<&mut Self>, apps: QString) {
        self.as_mut().rust_mut().apps = apps;
        self.apps_changed();
    }

    fn set_undo_label(mut self: Pin<&mut Self>, label: QString) {
        self.as_mut().rust_mut().undo_label = label;
        self.undo_label_changed();
    }

    pub fn reply(&self, device: &QString, key: &QString, action: &QString, text: &QString) {
        let text = String::from(text).trim().to_owned();
        if text.is_empty() {
            return;
        }
        crate::notifications::run_action(
            &String::from(device),
            String::from(key),
            String::from(action),
            Some(text),
        );
    }
}

#[cfg(test)]
mod tests {
    use nectarlink_core::{NodeEvent, Notification, NotificationAction};

    use super::*;

    #[test]
    fn roles_describe_the_notification() {
        let row = Row {
            view: NotificationView {
                device: DeviceId([7; 32]),
                notification: Notification {
                    key: "k".into(),
                    app: "com.chat".into(),
                    app_name: "Chat".into(),
                    title: Some("Sam".into()),
                    text: Some("Your verification code is 482913".into()),
                    sub: None,
                    when: 1_760_000_000_000,
                    actions: vec![
                        NotificationAction { id: "r".into(), title: "Reply".into(), reply: true },
                        NotificationAction { id: "m".into(), title: "Mute".into(), reply: false },
                    ],
                    silent: false,
                    ongoing: false,
                    sounded: false,
                    icon: None,
                    image: None,
                    live: Some(nectarlink_core::NotificationLive {
                        v: 1,
                        progress: Some(40),
                        max: Some(100),
                        indeterminate: false,
                        chip: Some("5 min".into()),
                        segments: Vec::new(),
                        points: Vec::new(),
                        chronometer: false,
                        countdown: false,
                    }),
                    conversation: None,
                },
            },
            device_name: "Pixel".into(),
            icon_url: String::new(),
            image_url: "file:///C:/data/cache/images/1.jpg".into(),
            replies: vec![SentReply { text: "On my way".into(), pending: true }],
            group_count: 3,
            group_index: 0,
            group_expanded: false,
            group_summary: "Alex · Taylor".into(),
        };
        let text = |role| role_value(&row, role).value::<QString>().map(String::from).unwrap_or_default();
        assert_eq!(text("title"), "Sam");
        assert_eq!(text("text"), "Your verification code is 482913");
        assert_eq!(text("otpCode"), "482913");
        assert_eq!(text("replyAction"), "r");
        assert_eq!(text("actions"), r#"[{"id":"m","title":"Mute"}]"#);
        assert_eq!(role_value(&row, "when").value::<f64>(), Some(1_760_000_000_000.0));
        assert_eq!(text("replies"), r#"[{"pending":true,"text":"On my way"}]"#);
        assert!(text("live").contains(r#""chip":"5 min""#));
        assert_eq!(role_value(&row, "groupCount").value::<i32>(), Some(3));
        assert_eq!(role_value(&row, "groupIndex").value::<i32>(), Some(0));
        assert_eq!(role_value(&row, "groupExpanded").value::<bool>(), Some(false));
        assert_eq!(text("groupSummary"), "Alex · Taylor");
    }

    #[test]
    fn build_rows_groups_by_app_collapses_by_default_and_expands_on_toggle() {
        let phone = DeviceId([1; 32]);
        let mut s = AppState::default();
        let make = |key: &str, app: &str, title: &str, when: i64| Notification {
            key: key.into(),
            app: app.into(),
            app_name: app.into(),
            title: Some(title.into()),
            text: Some("body".into()),
            sub: None,
            when,
            actions: Vec::new(),
            silent: false,
            ongoing: false,
            sounded: false,
            icon: None,
            image: None,
            live: None,
            conversation: None,
        };
        s.apply(&NodeEvent::NotificationPosted {
            device: phone,
            notification: make("c1", "com.chat", "Oldest chat", 10),
        });
        s.apply(&NodeEvent::NotificationPosted {
            device: phone,
            notification: make("m1", "com.mail", "Mail 1", 20),
        });
        s.apply(&NodeEvent::NotificationPosted {
            device: phone,
            notification: make("c2", "com.chat", "Middle chat", 30),
        });
        s.apply(&NodeEvent::NotificationPosted {
            device: phone,
            notification: make("c3", "com.chat", "Newest chat", 40),
        });

        // Collapsed by default: 2 rows (lead chat + mail), total count 4.
        let collapsed = build_rows(&s, "", None, usize::MAX);
        assert_eq!(collapsed.len(), 2);
        assert_eq!(collapsed[0].view.notification.key, "c3");
        assert_eq!(collapsed[0].group_count, 3);
        assert_eq!(collapsed[0].group_index, 0);
        assert!(!collapsed[0].group_expanded);
        assert_eq!(collapsed[0].group_summary, "Middle chat · Oldest chat");
        assert_eq!(collapsed[1].view.notification.key, "m1");
        assert_eq!(collapsed[1].group_count, 1);

        // Expanding com.chat reveals all 3 chat notifications in newest-first order before mail.
        s.toggle_app_expanded("com.chat");
        let expanded = build_rows(&s, "", None, usize::MAX);
        assert_eq!(expanded.len(), 4);
        let keys: Vec<&str> = expanded.iter().map(|r| r.view.notification.key.as_str()).collect();
        assert_eq!(keys, ["c3", "c2", "c1", "m1"]);
        assert!(expanded[0].group_expanded);
        assert_eq!(expanded[1].group_index, 1);
        assert_eq!(expanded[2].group_index, 2);
        s.apply(&NodeEvent::NotificationPosted {
            device: DeviceId([2; 32]),
            notification: make("other", "com.chat", "Another phone", 50),
        });
        let preview = build_rows(&s, "", Some(phone), 2);
        assert_eq!(preview.len(), 2);
        assert_eq!(preview[0].view.notification.key, "c3");
        assert_eq!(preview[1].view.notification.key, "c2");
        assert_eq!(preview[0].group_count, 3);
    }

    #[test]
    fn search_finds_older_notifications_in_collapsed_groups_and_leaves_grouping_alone() {
        let phone = DeviceId([1; 32]);
        let mut s = AppState::default();
        let make = |key: &str, app: &str, title: &str, text: &str, when: i64| Notification {
            key: key.into(),
            app: app.into(),
            app_name: if app == "com.chat" { "Chat".into() } else { "Mail".into() },
            title: Some(title.into()),
            text: Some(text.into()),
            sub: None,
            when,
            actions: Vec::new(),
            silent: false,
            ongoing: false,
            sounded: false,
            icon: None,
            image: None,
            live: None,
            conversation: None,
        };
        for (key, app, title, text, when) in [
            ("c1", "com.chat", "Sam", "Dinner at eight?", 10),
            ("m1", "com.mail", "Receipt", "Your order shipped", 20),
            ("c2", "com.chat", "Alex", "See you there", 30),
            ("c3", "com.chat", "Sam", "Running late, sorry", 40),
            ("h1", "com.hidden", "Dinner plans", "Hidden app", 50),
        ] {
            s.apply(&NodeEvent::NotificationPosted {
                device: phone,
                notification: make(key, app, title, text, when),
            });
        }
        s.set_app_rule("com.hidden", AppRule::Hidden);
        let keys = |rows: &[Row]| rows.iter().map(|r| r.view.notification.key.clone()).collect::<Vec<_>>();

        // Only the oldest chat's body has it: it shows on its own, ungrouped.
        let found = build_rows(&s, "  DINNER ", None, usize::MAX);
        assert_eq!(keys(&found), ["c1"]);
        assert_eq!((found[0].group_count, found[0].group_index), (1, 0));
        assert!(!found[0].group_expanded);
        assert!(found[0].group_summary.is_empty());

        // Every match in the group, newest first; the query can span the title and the body.
        assert_eq!(keys(&build_rows(&s, "sam", None, usize::MAX)), ["c3", "c1"]);
        assert_eq!(keys(&build_rows(&s, "alex see", None, usize::MAX)), ["c2"]);
        assert_eq!(keys(&build_rows(&s, "chat", None, usize::MAX)), ["c3", "c2", "c1"]);
        assert!(build_rows(&s, "no such thing", None, usize::MAX).is_empty());

        // Counts and the Island's latest don't follow the search; hidden apps never count.
        assert_eq!(device_counts(&s).get(&phone.to_string()), Some(&4));
        assert_eq!(latest(&s).1, "Sam");

        // Clearing the search restores the collapsed group, then the user's expanded one.
        assert_eq!(keys(&build_rows(&s, "", None, usize::MAX)), ["c3", "m1"]);
        s.toggle_app_expanded("com.chat");
        assert_eq!(keys(&build_rows(&s, "dinner", None, usize::MAX)), ["c1"]);
        let expanded = build_rows(&s, "", None, usize::MAX);
        assert_eq!(keys(&expanded), ["c3", "c2", "c1", "m1"]);
        assert!(expanded[0].group_expanded);
    }

    #[test]
    fn dismissible_for_filters_by_device_or_clears_all() {
        let phone_a = DeviceId([1; 32]);
        let phone_b = DeviceId([2; 32]);
        let mut s = AppState::default();
        let make = |key: &str, app: &str, ongoing: bool| Notification {
            key: key.into(),
            app: app.into(),
            app_name: app.into(),
            title: Some(key.into()),
            text: Some("body".into()),
            sub: None,
            when: 100,
            actions: Vec::new(),
            silent: false,
            ongoing,
            sounded: false,
            icon: None,
            image: None,
            live: None,
            conversation: None,
        };
        s.apply(&NodeEvent::NotificationPosted {
            device: phone_a,
            notification: make("a1", "com.chat", false),
        });
        s.apply(&NodeEvent::NotificationPosted {
            device: phone_a,
            notification: make("a2", "com.vpn", true),
        });
        s.apply(&NodeEvent::NotificationPosted {
            device: phone_b,
            notification: make("b1", "com.mail", false),
        });
        s.apply(&NodeEvent::NotificationPosted {
            device: phone_b,
            notification: make("b2", "com.hidden", false),
        });
        s.set_app_rule("com.hidden", AppRule::Hidden);

        let only_a: Vec<String> =
            dismissible_for(&s, Some(phone_a)).into_iter().map(|v| v.notification.key).collect();
        assert_eq!(only_a, ["a1"]);

        let all: Vec<String> = dismissible_for(&s, None).into_iter().map(|v| v.notification.key).collect();
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|k| k == "a1"));
        assert!(all.iter().any(|k| k == "b1"));
    }

    #[test]
    fn alertable_count_and_latest_ignore_live_and_quiet_and_prefer_last_alert() {
        let phone_a = DeviceId([1; 32]);
        let phone_b = DeviceId([2; 32]);
        let mut s = AppState::default();
        let make = |key: &str, app: &str, app_name: &str, title: &str, when: i64| Notification {
            key: key.into(),
            app: app.into(),
            app_name: app_name.into(),
            title: Some(title.into()),
            text: Some("body".into()),
            sub: None,
            when,
            actions: Vec::new(),
            silent: false,
            ongoing: false,
            sounded: false,
            icon: None,
            image: None,
            live: None,
            conversation: None,
        };

        // Live Update stays in device_counts for the feed, but does not count for Island alerts.
        let mut live = make("l1", "com.clock", "Clock", "Timer", 500);
        live.live = Some(nectarlink_core::NotificationLive::default());
        s.apply(&NodeEvent::NotificationPosted { device: phone_a, notification: live });
        assert_eq!(device_counts(&s).get(&phone_a.to_string()), Some(&1));
        assert_eq!(alertable_count(&s), 0);
        assert_eq!(latest(&s), (String::new(), String::new(), String::new(), String::new(), String::new()));

        // Quiet app stays in device_counts for the feed, but does not hijack Island alerts.
        s.set_app_rule("com.quiet", AppRule::Quiet);
        s.apply(&NodeEvent::NotificationPosted {
            device: phone_a,
            notification: make("q1", "com.quiet", "QuietApp", "Muted", 600),
        });
        assert_eq!(device_counts(&s).get(&phone_a.to_string()), Some(&2));
        assert_eq!(alertable_count(&s), 0);
        assert_eq!(latest(&s), (String::new(), String::new(), String::new(), String::new(), String::new()));

        // Phone A posts a regular notification, then Phone B posts one with an earlier clock:
        // latest() prefers the notification that just alerted.
        s.apply(&NodeEvent::NotificationPosted {
            device: phone_a,
            notification: make("a1", "com.whatsapp", "WhatsApp", "Alice", 200),
        });
        assert_eq!(alertable_count(&s), 1);
        assert_eq!(
            latest(&s),
            ("WhatsApp".into(), "Alice".into(), String::new(), phone_a.to_string(), "a1".into())
        );

        s.apply(&NodeEvent::NotificationPosted {
            device: phone_b,
            notification: make("b1", "com.signal", "Signal", "Bob", 150),
        });
        assert_eq!(alertable_count(&s), 2);
        assert_eq!(
            latest(&s),
            ("Signal".into(), "Bob".into(), String::new(), phone_b.to_string(), "b1".into())
        );

        // Removing Phone B's notification falls back to Phone A's regular notification;
        // removing Phone A's drops alertable_count to 0 even though Live + Quiet remain.
        s.apply(&NodeEvent::NotificationRemoved { device: phone_b, key: "b1".into() });
        assert_eq!(alertable_count(&s), 1);
        assert_eq!(
            latest(&s),
            ("WhatsApp".into(), "Alice".into(), String::new(), phone_a.to_string(), "a1".into())
        );

        s.apply(&NodeEvent::NotificationRemoved { device: phone_a, key: "a1".into() });
        assert_eq!(device_counts(&s).get(&phone_a.to_string()), Some(&2));
        assert_eq!(alertable_count(&s), 0);
        assert_eq!(latest(&s), (String::new(), String::new(), String::new(), String::new(), String::new()));
    }

    // Home's preview path gives exactly the rows the full feed builder gives
    // for the same device and limit: random feeds of Live Updates, hidden
    // and expanded apps, blank titles and texts, two phones, limits 0 to 8.
    #[test]
    fn preview_rows_match_build_rows_on_random_feeds() {
        let phones = [DeviceId([1; 32]), DeviceId([2; 32])];
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) as usize) % n
        };
        let blank = ["", "  ", "\n"];
        for case in 0..400 {
            let mut s = AppState::default();
            let count = next(40);
            for n in 0..count {
                let mut notification = tape_notification(n, 5);
                notification.app = format!("com.app{}", next(5));
                if next(4) == 0 {
                    notification.title = Some(blank[next(3)].into());
                }
                if next(4) == 0 {
                    notification.text = if next(2) == 0 { None } else { Some(format!("  text {n}  ")) };
                }
                notification.live = if next(8) == 0 { tape_notification(49, 1).live } else { None };
                s.notifications.push(NotificationView { device: phones[next(2)], notification });
            }
            for app in 0..5 {
                let app = format!("com.app{app}");
                match next(5) {
                    0 => {
                        s.set_app_rule(&app, AppRule::Hidden);
                    }
                    1 | 2 => {
                        s.set_app_expanded(&app, true);
                    }
                    _ => {}
                }
            }
            for phone in phones {
                for limit in 0..=8 {
                    assert_eq!(
                        preview_rows(&s, phone, limit),
                        build_rows(&s, "", Some(phone), limit),
                        "case {case}, limit {limit}"
                    );
                }
            }
        }
    }

    /// A notification for the preview tapes: `n` picks its app (one of
    /// `apps`), and every 50th is a Live Update.
    fn tape_notification(n: usize, apps: usize) -> Notification {
        Notification {
            key: format!("k{n}"),
            app: format!("com.app{}", n % apps.max(1)),
            app_name: format!("App {}", n % apps.max(1)),
            title: (!n.is_multiple_of(7)).then(|| format!("Title {n}")),
            text: Some(format!("Some notification text, number {n}")),
            sub: None,
            when: 1_760_000_000_000 - n as i64,
            actions: Vec::new(),
            silent: false,
            ongoing: n.is_multiple_of(11),
            sounded: false,
            icon: None,
            image: None,
            live: if n % 50 == 49 {
                Some(nectarlink_core::NotificationLive {
                    v: 1,
                    progress: Some(40),
                    max: Some(100),
                    indeterminate: false,
                    chip: None,
                    segments: Vec::new(),
                    points: Vec::new(),
                    chronometer: false,
                    countdown: false,
                })
            } else {
                None
            },
            conversation: None,
        }
    }

    /// A feed of `count` notifications, newest first, in `apps` apps, a
    /// quarter of them from a second phone, one app hidden and one expanded.
    fn preview_tape(count: usize, apps: usize) -> (AppState, DeviceId) {
        let (phone, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let mut s = AppState {
            notifications: (0..count)
                .map(|n| NotificationView {
                    device: if n % 4 == 3 { other } else { phone },
                    notification: tape_notification(n, apps),
                })
                .collect(),
            ..AppState::default()
        };
        s.set_app_rule("com.app3", AppRule::Hidden);
        s.set_app_expanded("com.app1", true);
        (s, phone)
    }

    /// H5 measurement for P-NOTIF: what Home's notification preview
    /// (NotificationModel with previewDevice and previewLimit) costs per
    /// refresh, over feeds of 100, 1,000 and 10,000 notifications in 12
    /// apps, for previews of 3 and 6 rows. Every change to the feed runs it.
    ///
    /// cargo test -p nectarlink-desktop --release notification_preview_cost -- --ignored --nocapture
    ///
    /// NECTARLINK_BENCH_RUNS sets the runs per case (default 200).
    #[test]
    #[ignore = "a measurement: run it with --ignored --nocapture"]
    fn notification_preview_cost() {
        let runs: usize =
            std::env::var("NECTARLINK_BENCH_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(200).max(1);
        for count in [100, 1_000, 10_000] {
            let (s, phone) = preview_tape(count, 12);
            for limit in [3, 6] {
                let mut us: Vec<u128> = (0..runs)
                    .map(|_| {
                        let start = std::time::Instant::now();
                        let rows = preview_rows(&s, phone, limit);
                        let took = start.elapsed().as_micros();
                        assert!(rows.len() <= limit);
                        took
                    })
                    .collect();
                us.sort_unstable();
                println!(
                    "[PERF] notification preview: {count} notifications, limit {limit}: median {} us, range {}-{} us",
                    us[runs / 2],
                    us[0],
                    us[runs - 1]
                );
            }
        }
    }

    /// H5 measurement for NotificationList.apps: what NotificationList's
    /// refresh spends on it. The refresh runs on every notifications,
    /// devices, apps and history change (each notification that arrives),
    /// and apps_json builds every app's entry again, sorted by name, then
    /// converts the shown QString back to a String to compare; Settings
    /// parses it only when it differs. The tape is notifications arriving,
    /// every 25th from an app not seen before.
    ///
    /// cargo test -p nectarlink-desktop --release notification_apps_update_cost -- --ignored --nocapture
    ///
    /// NECTARLINK_BENCH_UPDATES (default 500) and NECTARLINK_BENCH_APPS (80).
    #[test]
    #[ignore = "a measurement: run it with --ignored --nocapture"]
    fn notification_apps_update_cost() {
        use crate::bridge::bench::{env_or, spread, timed};

        let updates = env_or("NECTARLINK_BENCH_UPDATES", 500).max(25);
        let count = env_or("NECTARLINK_BENCH_APPS", 80).max(1);
        let (mut s, _) = preview_tape(0, 1);
        let add_app = |s: &mut AppState, n: usize| {
            let app = format!("com.example.app{n}");
            if n.is_multiple_of(2) {
                let icon = format!("C:\\Users\\someone\\AppData\\Local\\NectarLink\\icons\\{app}.png");
                s.app_icons.insert(app.clone(), std::path::PathBuf::from(icon));
            }
            s.app_names.insert(app, format!("Example app {n}"));
        };
        for n in 0..count {
            add_app(&mut s, n);
        }

        let (mut refresh_ns, mut sent, mut bytes) = (Vec::with_capacity(updates), 0usize, 0usize);
        let mut shown = QString::from(&apps_json(&s));
        for update in 0..updates {
            if update % 25 == 24 {
                add_app(&mut s, count + update);
            }
            // NotificationList::refresh's apps: the JSON, and the compare
            // against the shown QString.
            let ((json, changed), ns) = timed(|| {
                let json = apps_json(&s);
                let changed = String::from(&shown) != json;
                if changed {
                    shown = QString::from(&json);
                }
                (json, changed)
            });
            refresh_ns.push(ns);
            if changed {
                sent += 1;
                bytes += json.len();
            }
        }
        println!("[PERF] notification apps: {updates} refreshes, {count} apps and one more every 25");
        println!(
            "[PERF] old  apps: {}; {sent} of {updates} refreshes changed it, {} bytes per change",
            spread(&mut refresh_ns),
            bytes / sent.max(1)
        );
    }
}
