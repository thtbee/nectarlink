// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

// ---- What the page shows ----

/// One conversation row (SMS or mirrored chat), newest first in [`View::threads`]
/// and [`View::archived_threads`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadRow {
    pub id: String,
    pub title: String,
    pub addresses: String,
    pub snippet: String,
    pub date: i64,
    pub unread: u32,
    pub fresh: u32,
    pub group: bool,
    pub photo: String,
    pub is_chat: bool,
    pub app: String,
    pub app_name: String,
    pub app_icon: String,
    pub can_reply: bool,
    pub last_sender: String,
    pub active: bool,
    pub marked_unread: bool,
    pub archived: bool,
}

impl ThreadRow {
    /// Serializes the row as the JSON object QML parsed before `MessageThreads`.
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "addresses": self.addresses,
            "snippet": self.snippet,
            "date": self.date,
            "unread": self.unread,
            "fresh": self.fresh,
            "group": self.group,
            "photo": self.photo,
            "isChat": self.is_chat,
            "app": self.app,
            "appName": self.app_name,
            "appIcon": self.app_icon,
            "canReply": self.can_reply,
            "lastSender": self.last_sender,
            "active": self.active,
            "markedUnread": self.marked_unread,
            "archived": self.archived,
        })
    }
}

/// One voice note / audio part on an MMS message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageAudio {
    pub url: String,
    pub mime: String,
    pub size: String,
}

impl MessageAudio {
    pub fn to_json(&self) -> Value {
        json!({
            "url": self.url,
            "mime": self.mime,
            "size": self.size,
        })
    }
}

/// One message row in the open conversation, newest first (the order
/// `MessagesPage`'s bottom-up `ListView` shows). One-time code detection runs
/// in the list model per new/edited body instead of on every refresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRow {
    pub id: String,
    pub body: String,
    pub date: i64,
    pub outgoing: bool,
    pub status: String,
    pub images: Vec<String>,
    pub audios: Vec<MessageAudio>,
    pub attachments: usize,
    /// Sender name in a group or chat, or empty when outgoing / unknown.
    pub sender: String,
    /// Whether a chronologically earlier message precedes this one.
    pub has_prev: bool,
    /// Timestamp of the earlier message (`0` when `!has_prev`).
    pub prev_date: i64,
    /// Sender of the earlier message (`""` when `!has_prev` or none).
    pub prev_sender: String,
}

impl MessageRow {
    /// Serializes the row as the JSON object QML parsed before `MessageItems`.
    #[cfg(test)]
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "body": self.body,
            "date": self.date,
            "outgoing": self.outgoing,
            "status": self.status,
            "images": self.images,
            "audios": self.audios.iter().map(MessageAudio::to_json).collect::<Vec<_>>(),
            "attachments": self.attachments,
            "sender": if self.sender.is_empty() { None } else { Some(&self.sender) },
            "code": if self.outgoing { None } else { one_time_code(&self.body) },
        })
    }
}

/// Everything the page shows, for QML.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub device: Option<DeviceId>,
    pub status: Status,
    pub threads: Vec<ThreadRow>,
    pub thread: Option<String>,
    /// Open conversation's messages, newest first.
    pub messages: Vec<MessageRow>,
    pub more: bool,
    pub loading_older: bool,
    pub sending: bool,
    pub compose_to: Option<String>,
    pub compose_name: Option<String>,
    /// Text a clicked link starts the message with, or "".
    pub compose_body: String,
    pub app_filter: String,
    /// The phone deletes texts when asked (it offers `sms.delete`): deleting here can delete there too.
    pub phone_can_delete: bool,
    /// Marking a conversation unread here marks it on the phone too: the phone offers
    /// `sms.mark_unread` and the user turned on syncing the read state.
    pub unread_syncs: bool,
    pub archived_threads: Vec<ThreadRow>,
    pub available_apps: Value,
    pub has_chat_threads: bool,
    pub current_is_chat: bool,
    pub current_app_name: String,
    pub current_can_reply: bool,
    pub current_is_group: bool,
    pub has_attachment: bool,
    pub attachment_preview: String,
    pub attachment_name: String,
    pub attachment_size: String,
    pub attachment_error: String,
    /// The phone's SIMs to text from, when it has two or more:
    /// `[{ "id", "label" }]`.
    pub sims: Value,
    /// The one the open conversation sends on, or "".
    pub sim: String,
    /// A message to bring into view and highlight, or "".
    pub focus_message: String,
    /// Whether the phone sends one group text to several numbers (#720).
    pub can_group: bool,
}

/// The app filter the list follows: one on an app that has since been hidden (or
/// when third-party chat apps are turned off for Messages) shows everything remaining.
pub(super) fn shown_filter<'a>(app_filter: &'a str, hidden: &BTreeSet<String>) -> &'a str {
    if hidden.contains(app_filter)
        || (!app_filter.is_empty() && app_filter != "sms" && !chat_app_visible(app_filter))
    {
        ""
    } else {
        app_filter
    }
}

/// Builds one SMS conversation row, applying seen-here and local overrides.
pub(crate) fn sms_thread_row(
    t: &SmsThread,
    photo: Option<&PathBuf>,
    seen: Option<i64>,
    local: &messages_local::Local,
) -> ThreadRow {
    // The phone's picture of a person, else this computer's contact's.
    let local_photo;
    let photo = match (photo, t.addresses.as_slice()) {
        (None, [address]) => {
            local_photo = crate::local_contacts::find(address).and_then(|f| f.photo);
            local_photo.as_ref()
        }
        _ => photo,
    };
    // The new ones, with a notification on the phone: what the badge counts. The rest of
    // the unread are only shown bold. A phone that doesn't tell them apart counts all.
    let mut fresh = t.fresh.map_or(t.unread, |f| f.min(t.unread));
    // Read here: nothing new to badge. The phone still calls it unread (it is, until
    // read there or the read state is synced), so it stays bold.
    if seen.is_some_and(|seen| seen >= t.date) {
        fresh = 0;
    }
    ThreadRow {
        id: t.id.clone(),
        title: title_of(t),
        addresses: t.addresses.join(", "),
        snippet: if local.snippet_hidden(&t.id, t.date) { String::new() } else { t.snippet.clone() },
        date: t.date,
        unread: local.unread_of(&t.id, t.date, t.unread),
        fresh,
        group: t.addresses.len() > 1,
        photo: photo.map(|p| crate::icons::file_url(p)).unwrap_or_default(),
        is_chat: false,
        app: String::new(),
        app_name: "SMS".to_owned(),
        app_icon: String::new(),
        can_reply: true,
        last_sender: String::new(),
        active: true,
        marked_unread: local.is_marked_unread(&t.id),
        archived: local.is_archived(&t.id),
    }
}

/// Builds one mirrored chat conversation row, applying local overrides.
pub(crate) fn chat_thread_row(
    t: &ChatThreadRecord,
    photo: Option<&PathBuf>,
    app_icon: Option<&PathBuf>,
    local: &messages_local::Local,
) -> ThreadRow {
    ThreadRow {
        id: t.thread_id.clone(),
        title: t.title.clone(),
        addresses: String::new(),
        snippet: if local.snippet_hidden(&t.thread_id, t.updated_ms) {
            String::new()
        } else {
            t.snippet.clone()
        },
        date: t.updated_ms,
        unread: local.unread_of(&t.thread_id, t.updated_ms, t.unread),
        fresh: t.unread,
        group: t.is_group,
        photo: photo.map(|p| crate::icons::file_url(p)).unwrap_or_default(),
        is_chat: true,
        app: t.app.clone(),
        app_name: if t.app_name.trim().is_empty() { t.app.clone() } else { t.app_name.clone() },
        app_icon: app_icon.map(|p| crate::icons::file_url(p)).unwrap_or_default(),
        can_reply: t.active && t.reply_action_id.is_some(),
        last_sender: t.last_sender.clone().unwrap_or_default(),
        active: t.active,
        marked_unread: local.is_marked_unread(&t.thread_id),
        archived: local.is_archived(&t.thread_id),
    }
}

/// Fills each newest-first row's previous-message metadata (`has_prev`,
/// `prev_date`, `prev_sender`) from the chronologically earlier row (`i + 1`).
pub(crate) fn attach_prev(rows: &mut [MessageRow]) {
    for i in 0..rows.len() {
        if i + 1 < rows.len() {
            let prev_date = rows[i + 1].date;
            let prev_sender = rows[i + 1].sender.clone();
            rows[i].has_prev = true;
            rows[i].prev_date = prev_date;
            rows[i].prev_sender = prev_sender;
        } else {
            rows[i].has_prev = false;
            rows[i].prev_date = 0;
            rows[i].prev_sender.clear();
        }
    }
}

/// Builds newest-first rows for an SMS conversation (`messages` is newest first).
pub(crate) fn sms_message_rows(
    messages: &[SmsMessage],
    pictures: &HashMap<String, PathBuf>,
    group: Option<&SmsThread>,
    local: &messages_local::Local,
    open: &str,
) -> Vec<MessageRow> {
    let mut rows: Vec<MessageRow> = messages
        .iter()
        .filter(|m| !local.message_hidden(open, &m.id, m.date))
        .map(|m| {
            let images = m
                .parts
                .iter()
                .filter(|p| p.mime.starts_with("image/"))
                .map(|p| pictures.get(&p.id).map(|f| crate::icons::file_url(f)).unwrap_or_default())
                .collect();
            let audios = m
                .parts
                .iter()
                .filter(|p| p.mime.starts_with("audio/"))
                .map(|p| MessageAudio {
                    url: pictures.get(&p.id).map(|f| crate::icons::file_url(f)).unwrap_or_default(),
                    mime: p.mime.clone(),
                    size: format_attachment_size(p.size as usize),
                })
                .collect();
            let attachments = m
                .parts
                .iter()
                .filter(|p| !p.mime.starts_with("image/") && !p.mime.starts_with("audio/"))
                .count();
            let sender = if m.outgoing {
                String::new()
            } else {
                group.map(|t| sender_of(t, &m.address)).unwrap_or_default()
            };
            MessageRow {
                id: m.id.clone(),
                body: m.body.clone(),
                date: m.date,
                outgoing: m.outgoing,
                status: m.status.clone().unwrap_or_default(),
                images,
                audios,
                attachments,
                sender,
                has_prev: false,
                prev_date: 0,
                prev_sender: String::new(),
            }
        })
        .collect();
    attach_prev(&mut rows);
    rows
}

/// Builds newest-first rows for a mirrored chat conversation.
pub(crate) fn chat_message_rows(
    messages: &[ChatMessageRecord],
    failed_replies: &[ChatMessageRecord],
    local: &messages_local::Local,
    open: &str,
) -> Vec<MessageRow> {
    let mut rows: Vec<MessageRow> = shown_chat_messages(messages, local, open)
        .into_iter()
        .rev()
        .map(|m| {
            let failed = failed_replies.iter().any(|f| f.id == m.id);
            let sender = if m.self_sent {
                String::new()
            } else {
                m.sender.as_ref().map(|s| s.trim().to_owned()).unwrap_or_default()
            };
            let status = if failed {
                "failed"
            } else if m.id < 0 {
                "pending"
            } else {
                ""
            };
            MessageRow {
                id: m.id.to_string(),
                body: m.text.clone(),
                date: m.time_ms,
                outgoing: m.self_sent,
                status: status.to_owned(),
                images: Vec::new(),
                audios: Vec::new(),
                attachments: 0,
                sender,
                has_prev: false,
                prev_date: 0,
                prev_sender: String::new(),
            }
        })
        .collect();
    attach_prev(&mut rows);
    rows
}

fn collect_threads(
    s: &State,
    hidden: &BTreeSet<String>,
    local: &messages_local::Local,
) -> (Vec<ThreadRow>, Vec<ThreadRow>) {
    let app_filter = shown_filter(&s.app_filter, hidden);
    let mut threads = Vec::new();
    let mut archived_threads = Vec::new();
    if app_filter.is_empty() || app_filter == "sms" {
        for t in &s.threads {
            if local.thread_hidden(&t.id, t.date) {
                continue;
            }
            let row = sms_thread_row(t, s.photos.get(&t.id), s.seen.get(&t.id).copied(), local);
            if row.archived {
                archived_threads.push(row);
            } else {
                threads.push(row);
            }
        }
    }
    if app_filter != "sms" {
        for ct in s.chat_threads.iter().filter(|ct| !hidden.contains(&ct.app) && chat_app_visible(&ct.app)) {
            if (app_filter.is_empty() || ct.app == app_filter)
                && !local.thread_hidden(&ct.thread_id, ct.updated_ms)
            {
                let row = chat_thread_row(ct, s.photos.get(&ct.thread_id), s.app_icons.get(&ct.app), local);
                if row.archived {
                    archived_threads.push(row);
                } else {
                    threads.push(row);
                }
            }
        }
    }
    threads.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
    archived_threads.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
    (threads, archived_threads)
}

fn collect_messages(s: &State, local: &messages_local::Local) -> Vec<MessageRow> {
    let open_id = s.thread.as_deref();
    let current_is_chat = open_id.is_some_and(|id| id.starts_with("chat:"));
    if current_is_chat {
        let open = open_id.unwrap_or_default();
        chat_message_rows(&s.chat_messages, &s.failed_replies, local, open)
    } else {
        // In a group, who sent each message (by contact name when known).
        let thread = s.thread.as_ref().and_then(|id| s.threads.iter().find(|t| &t.id == id));
        let group = thread.filter(|t| t.addresses.len() > 1);
        let open = s.thread.as_deref().unwrap_or_default();
        sms_message_rows(&s.messages, &s.pictures, group, local, open)
    }
}

/// The active (unarchived) conversation rows now shown, newest first.
pub fn thread_rows() -> Vec<ThreadRow> {
    let hidden = core_host::try_host().map(|host| host.hub.read(AppState::hidden_apps)).unwrap_or_default();
    state(|s| {
        let local = s.device.map(messages_local::read).unwrap_or_default();
        collect_threads(s, &hidden, &local).0
    })
}

/// The open conversation's message rows now shown, newest first.
pub fn message_rows() -> Vec<MessageRow> {
    state(|s| {
        let local = s.device.map(messages_local::read).unwrap_or_default();
        collect_messages(s, &local)
    })
}

pub fn view() -> View {
    // Read before taking the Messages lock so the two locks never nest.
    let hidden = core_host::try_host().map(|host| host.hub.read(AppState::hidden_apps)).unwrap_or_default();
    let device = state(|s| s.device);
    let node = core_host::node();
    let offers = |cap: &str| device.zip(node.as_ref()).is_some_and(|(d, n)| n.peer_offers(d, cap));
    let can_group = offers(nectarlink_core::SMS_GROUP);
    let phone_can_delete = offers(nectarlink_core::SMS_DELETE);
    let unread_syncs = MARK_READ_ON_PHONE.load(Ordering::Relaxed) && offers(nectarlink_core::SMS_MARK_UNREAD);
    state(|s| {
        let app_filter = shown_filter(&s.app_filter, &hidden);
        // What was deleted or marked unread here (not on the phone).
        let local = s.device.map(messages_local::read).unwrap_or_default();
        let (threads, archived_threads) = collect_threads(s, &hidden, &local);

        let mut apps = vec![json!({ "key": "", "label": "All" }), json!({ "key": "sms", "label": "SMS" })];
        let mut seen = HashSet::new();
        for ct in s.chat_threads.iter().filter(|ct| !hidden.contains(&ct.app) && chat_app_visible(&ct.app)) {
            if !ct.app.is_empty() && seen.insert(ct.app.clone()) {
                let label = if ct.app_name.trim().is_empty() { ct.app.clone() } else { ct.app_name.clone() };
                apps.push(json!({ "key": ct.app, "label": label }));
            }
        }
        let available_apps = Value::Array(apps);

        let open_id = s.thread.as_deref();
        let current_is_chat = open_id.is_some_and(|id| id.starts_with("chat:"));
        let (current_app_name, current_can_reply, current_is_group) = if current_is_chat {
            let ct = open_id.and_then(|id| s.chat_threads.iter().find(|c| c.thread_id == id));
            (
                ct.map(|c| if c.app_name.trim().is_empty() { "Chat".into() } else { c.app_name.clone() })
                    .unwrap_or_else(|| "Chat".into()),
                ct.is_some_and(|c| c.active && c.reply_action_id.is_some()),
                ct.is_some_and(|c| c.is_group),
            )
        } else {
            let sms_thread = open_id.and_then(|id| s.threads.iter().find(|t| t.id == id));
            ("SMS".into(), true, sms_thread.is_some_and(|t| t.addresses.len() > 1))
        };

        let messages = collect_messages(s, &local);

        let (has_attachment, attachment_preview, attachment_name, attachment_size, attachment_error) =
            match &s.staged_attachment {
                Some(att) => (
                    true,
                    att.preview_url.clone(),
                    att.name.clone(),
                    att.size_text.clone(),
                    att.error.clone(),
                ),
                None => (false, String::new(), String::new(), String::new(), String::new()),
            };

        View {
            device: s.device,
            status: s.status,
            threads,
            thread: s.thread.clone(),
            messages,
            more: if current_is_chat { false } else { s.more },
            loading_older: if current_is_chat { false } else { s.loading_older },
            sending: s.sending,
            compose_to: s.compose_to.clone(),
            compose_name: s.compose_name.clone(),
            compose_body: s.compose_body.clone().unwrap_or_default(),
            app_filter: app_filter.to_owned(),
            phone_can_delete,
            unread_syncs,
            archived_threads,
            available_apps,
            has_chat_threads: s
                .chat_threads
                .iter()
                .any(|ct| !hidden.contains(&ct.app) && chat_app_visible(&ct.app)),
            current_is_chat,
            current_app_name,
            current_can_reply,
            current_is_group,
            has_attachment,
            attachment_preview,
            attachment_name,
            attachment_size,
            attachment_error,
            sims: if s.sims.sims.len() < 2 {
                json!([])
            } else {
                Value::Array(
                    s.sims.sims.iter().map(|sim| json!({ "id": sim.id, "label": sim.label })).collect(),
                )
            },
            sim: s.sim().unwrap_or_default(),
            focus_message: s.focus_message.clone().unwrap_or_default(),
            can_group,
        }
    })
}

/// Texts in the open conversation (or a new one) go out on `sim` from now on.
pub fn choose_sim(sim: String) {
    state(|s| {
        let key = s.thread.clone().unwrap_or_default();
        s.chosen_sims.insert(key, sim);
    });
    changed();
}

/// Who a conversation is with: contact names (the phone's, else this computer's), or numbers.
pub fn title_of(thread: &SmsThread) -> String {
    thread
        .addresses
        .iter()
        .enumerate()
        .map(|(i, address)| {
            thread
                .names
                .get(i)
                .filter(|n| !n.trim().is_empty())
                .cloned()
                .or_else(|| crate::local_contacts::find(address).map(|f| f.name))
                .unwrap_or_else(|| address.clone())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Shows what was done to a conversation here: marked unread counts as one
/// unread text, a deleted latest text leaves no snippet. Kept for the
/// differential tests against the old JSON path.
#[cfg(test)]
pub(crate) fn mark_thread(json: &mut Value, local: &messages_local::Local, id: &str, date: i64) {
    let unread = u32::try_from(json["unread"].as_u64().unwrap_or(0)).unwrap_or(u32::MAX);
    json["unread"] = json!(local.unread_of(id, date, unread));
    if local.snippet_hidden(id, date) {
        json["snippet"] = json!("");
    }
    json["markedUnread"] = json!(local.is_marked_unread(id));
    json["archived"] = json!(local.is_archived(id));
}
