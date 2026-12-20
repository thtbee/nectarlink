// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

// ---- What the page shows ----

/// Everything the page shows, for QML.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub device: Option<DeviceId>,
    pub status: Status,
    pub threads: Value,
    pub thread: Option<String>,
    pub messages: Value,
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
    pub archived_threads: Value,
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

/// The non-archived conversation rows currently shown, newest first.
pub fn threads_list() -> Vec<ThreadRow> {
    let hidden = core_host::try_host().map(|host| host.hub.read(AppState::hidden_apps)).unwrap_or_default();
    state(|s| {
        let local = s.device.map(messages_local::read).unwrap_or_default();
        build_threads(s, &hidden, &local)
    })
}

/// The open conversation's message rows currently shown, newest first.
pub fn messages_list() -> Vec<MessageRow> {
    state(|s| {
        let local = s.device.map(messages_local::read).unwrap_or_default();
        build_messages(s, &local, &[])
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
        let mut combined: Vec<(i64, String, Value)> = Vec::new();
        let mut archived_combined: Vec<(i64, String, Value)> = Vec::new();
        if app_filter.is_empty() || app_filter == "sms" {
            for t in &s.threads {
                if local.thread_hidden(&t.id, t.date) {
                    continue;
                }
                let archived = local.is_archived(&t.id);
                let mut json = thread_json(t, s.photos.get(&t.id));
                // Read here: nothing new to badge. The phone still calls it unread (it is, until
                // read there or the read state is synced), so it stays bold.
                if s.seen.get(&t.id).is_some_and(|seen| *seen >= t.date) {
                    json["fresh"] = json!(0);
                }
                mark_thread(&mut json, &local, &t.id, t.date);
                if archived {
                    archived_combined.push((t.date, t.id.clone(), json));
                } else {
                    combined.push((t.date, t.id.clone(), json));
                }
            }
        }
        if app_filter != "sms" {
            for ct in
                s.chat_threads.iter().filter(|ct| !hidden.contains(&ct.app) && chat_app_visible(&ct.app))
            {
                if (app_filter.is_empty() || ct.app == app_filter)
                    && !local.thread_hidden(&ct.thread_id, ct.updated_ms)
                {
                    let archived = local.is_archived(&ct.thread_id);
                    let mut json =
                        chat_thread_json(ct, s.photos.get(&ct.thread_id), s.app_icons.get(&ct.app));
                    mark_thread(&mut json, &local, &ct.thread_id, ct.updated_ms);
                    if archived {
                        archived_combined.push((ct.updated_ms, ct.thread_id.clone(), json));
                    } else {
                        combined.push((ct.updated_ms, ct.thread_id.clone(), json));
                    }
                }
            }
        }
        combined.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        archived_combined.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let threads = Value::Array(combined.into_iter().map(|(_, _, v)| v).collect());
        let archived_threads = Value::Array(archived_combined.into_iter().map(|(_, _, v)| v).collect());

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

        let messages = if current_is_chat {
            let open = open_id.unwrap_or_default();
            Value::Array(
                shown_chat_messages(&s.chat_messages, &local, open)
                    .into_iter()
                    .map(|m| chat_message_json(m, s.failed_replies.iter().any(|f| f.id == m.id)))
                    .collect(),
            )
        } else {
            // In a group, who sent each message (by contact name when known).
            let thread = s.thread.as_ref().and_then(|id| s.threads.iter().find(|t| &t.id == id));
            let group = thread.filter(|t| t.addresses.len() > 1);
            let open = s.thread.as_deref().unwrap_or_default();
            Value::Array(
                s.messages
                    .iter()
                    .rev()
                    .filter(|m| !local.message_hidden(open, &m.id, m.date))
                    .map(|m| message_json(m, &s.pictures, group.map(|t| sender_of(t, &m.address))))
                    .collect(),
            )
        };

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
/// unread text, a deleted latest text leaves no snippet.
pub(super) fn mark_thread(json: &mut Value, local: &messages_local::Local, id: &str, date: i64) {
    let unread = u32::try_from(json["unread"].as_u64().unwrap_or(0)).unwrap_or(u32::MAX);
    json["unread"] = json!(local.unread_of(id, date, unread));
    if local.snippet_hidden(id, date) {
        json["snippet"] = json!("");
    }
    json["markedUnread"] = json!(local.is_marked_unread(id));
    json["archived"] = json!(local.is_archived(id));
}
