// SPDX-License-Identifier: GPL-3.0-or-later
//! Typed rows for the Messages conversation list and open conversation, so
//! the list models diff and send only what changed without building JSON.

use super::*;

/// One conversation row, matching the shape `thread_json` / `chat_thread_json`
/// and `mark_thread` produced.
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

/// One audio attachment on an MMS message row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioRow {
    pub url: String,
    pub mime: String,
    pub size: String,
}

/// One message row, matching the shape `message_json` / `chat_message_json`
/// produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRow {
    pub id: String,
    pub body: String,
    pub date: i64,
    pub outgoing: bool,
    pub status: String,
    pub images: Vec<String>,
    pub audios: Vec<AudioRow>,
    pub attachments: u32,
    pub sender: Option<String>,
    pub code: Option<String>,
}

/// The phone's picture of a conversation's person, else this computer's
/// contact's photo URL, else "".
pub(super) fn photo_url_for(t: &SmsThread, photo: Option<&PathBuf>) -> String {
    let local;
    let photo = match (photo, t.addresses.as_slice()) {
        (None, [address]) => {
            local = crate::local_contacts::find(address).and_then(|f| f.photo);
            local.as_ref()
        }
        _ => photo,
    };
    photo.map(|p| crate::icons::file_url(p)).unwrap_or_default()
}

pub(super) fn thread_row(t: &SmsThread, photo: Option<&PathBuf>) -> ThreadRow {
    ThreadRow {
        id: t.id.clone(),
        title: title_of(t),
        addresses: t.addresses.join(", "),
        snippet: t.snippet.clone(),
        date: t.date,
        unread: t.unread,
        fresh: t.fresh.map_or(t.unread, |f| f.min(t.unread)),
        group: t.addresses.len() > 1,
        photo: photo_url_for(t, photo),
        is_chat: false,
        app: String::new(),
        app_name: "SMS".to_owned(),
        app_icon: String::new(),
        can_reply: true,
        last_sender: String::new(),
        active: true,
        marked_unread: false,
        archived: false,
    }
}

pub(super) fn chat_thread_row(
    t: &ChatThreadRecord,
    photo: Option<&PathBuf>,
    app_icon: Option<&PathBuf>,
) -> ThreadRow {
    ThreadRow {
        id: t.thread_id.clone(),
        title: t.title.clone(),
        addresses: String::new(),
        snippet: t.snippet.clone(),
        date: t.updated_ms,
        unread: t.unread,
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
        marked_unread: false,
        archived: false,
    }
}

/// Applies local unread/snippet/archived state to `row`, as [`mark_thread`]
/// does for the JSON representation.
pub(super) fn mark_thread_row(row: &mut ThreadRow, local: &messages_local::Local, id: &str, date: i64) {
    row.unread = local.unread_of(id, date, row.unread);
    if local.snippet_hidden(id, date) {
        row.snippet.clear();
    }
    row.marked_unread = local.is_marked_unread(id);
    row.archived = local.is_archived(id);
}

/// Reuses `prev`'s detected one-time code when the message body is unchanged,
/// avoiding rescanning every message in the open conversation on each update.
fn code_for(body: &str, outgoing: bool, prev: Option<&MessageRow>) -> Option<String> {
    if outgoing {
        return None;
    }
    match prev {
        Some(old) if !old.outgoing && old.body == body => old.code.clone(),
        _ => one_time_code(body),
    }
}

pub(super) fn message_row(
    m: &SmsMessage,
    pictures: &HashMap<String, PathBuf>,
    sender: Option<String>,
    prev: Option<&MessageRow>,
) -> MessageRow {
    let mut images = Vec::new();
    let mut audios = Vec::new();
    let mut others = 0u32;
    for p in &m.parts {
        if p.mime.starts_with("image/") {
            images.push(pictures.get(&p.id).map(|f| crate::icons::file_url(f)).unwrap_or_default());
        } else if p.mime.starts_with("audio/") {
            audios.push(AudioRow {
                url: pictures.get(&p.id).map(|f| crate::icons::file_url(f)).unwrap_or_default(),
                mime: p.mime.clone(),
                size: format_attachment_size(p.size as usize),
            });
        } else {
            others = others.saturating_add(1);
        }
    }
    let code = code_for(&m.body, m.outgoing, prev);
    MessageRow {
        id: m.id.clone(),
        body: m.body.clone(),
        date: m.date,
        outgoing: m.outgoing,
        status: m.status.clone().unwrap_or_default(),
        images,
        audios,
        attachments: others,
        sender: if m.outgoing { None } else { sender },
        code,
    }
}

pub(super) fn chat_message_row(m: &ChatMessageRecord, failed: bool, prev: Option<&MessageRow>) -> MessageRow {
    let sender = if m.self_sent {
        None
    } else {
        m.sender.as_ref().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
    };
    let code = code_for(&m.text, m.self_sent, prev);
    MessageRow {
        id: m.id.to_string(),
        body: m.text.clone(),
        date: m.time_ms,
        outgoing: m.self_sent,
        status: if failed {
            "failed".to_owned()
        } else if m.id < 0 {
            "pending".to_owned()
        } else {
            String::new()
        },
        images: Vec::new(),
        audios: Vec::new(),
        attachments: 0,
        sender,
        code,
    }
}

/// Builds the non-archived conversation rows shown under `app_filter`, newest
/// first, matching [`view`]'s sorting and filtering.
pub(super) fn build_threads(
    s: &State,
    hidden: &BTreeSet<String>,
    local: &messages_local::Local,
) -> Vec<ThreadRow> {
    let app_filter = shown_filter(&s.app_filter, hidden);
    let mut rows: Vec<ThreadRow> = Vec::new();
    if app_filter.is_empty() || app_filter == "sms" {
        for t in &s.threads {
            if local.thread_hidden(&t.id, t.date) || local.is_archived(&t.id) {
                continue;
            }
            let mut row = thread_row(t, s.photos.get(&t.id));
            if s.seen.get(&t.id).is_some_and(|seen| *seen >= t.date) {
                row.fresh = 0;
            }
            mark_thread_row(&mut row, local, &t.id, t.date);
            rows.push(row);
        }
    }
    if app_filter != "sms" {
        for ct in s.chat_threads.iter().filter(|ct| !hidden.contains(&ct.app) && chat_app_visible(&ct.app)) {
            if (app_filter.is_empty() || ct.app == app_filter)
                && !local.thread_hidden(&ct.thread_id, ct.updated_ms)
                && !local.is_archived(&ct.thread_id)
            {
                let mut row = chat_thread_row(ct, s.photos.get(&ct.thread_id), s.app_icons.get(&ct.app));
                mark_thread_row(&mut row, local, &ct.thread_id, ct.updated_ms);
                rows.push(row);
            }
        }
    }
    rows.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
    rows
}

/// Builds the open conversation's message rows, newest first (matching
/// `ListView.BottomToTop`), reusing unchanged OTP codes from `prev`.
pub(super) fn build_messages(
    s: &State,
    local: &messages_local::Local,
    prev: &[MessageRow],
) -> Vec<MessageRow> {
    let by_id: HashMap<&str, &MessageRow> =
        if prev.is_empty() { HashMap::new() } else { prev.iter().map(|r| (r.id.as_str(), r)).collect() };
    let open = s.thread.as_deref().unwrap_or_default();
    if open.starts_with("chat:") {
        // `shown_chat_messages` is oldest first; reversing gives newest first.
        shown_chat_messages(&s.chat_messages, local, open)
            .into_iter()
            .rev()
            .map(|m| {
                let id_str = m.id.to_string();
                let old = by_id.get(id_str.as_str()).copied();
                chat_message_row(m, s.failed_replies.iter().any(|f| f.id == m.id), old)
            })
            .collect()
    } else {
        let thread = s.thread.as_ref().and_then(|id| s.threads.iter().find(|t| &t.id == id));
        let group = thread.filter(|t| t.addresses.len() > 1);
        s.messages
            .iter()
            .filter(|m| !local.message_hidden(open, &m.id, m.date))
            .map(|m| {
                let old = by_id.get(m.id.as_str()).copied();
                message_row(m, &s.pictures, group.map(|t| sender_of(t, &m.address)), old)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_as_thread_json(r: &ThreadRow) -> Value {
        json!({
            "id": r.id,
            "title": r.title,
            "addresses": r.addresses,
            "snippet": r.snippet,
            "date": r.date,
            "unread": r.unread,
            "fresh": r.fresh,
            "group": r.group,
            "photo": r.photo,
            "isChat": r.is_chat,
            "app": r.app,
            "appName": r.app_name,
            "appIcon": r.app_icon,
            "canReply": r.can_reply,
            "lastSender": r.last_sender,
            "active": r.active,
            "markedUnread": r.marked_unread,
            "archived": r.archived,
        })
    }

    fn row_as_message_json(r: &MessageRow) -> Value {
        json!({
            "id": r.id,
            "body": r.body,
            "date": r.date,
            "outgoing": r.outgoing,
            "status": r.status,
            "images": r.images,
            "audios": r.audios.iter().map(|a| json!({
                "url": a.url,
                "mime": a.mime,
                "size": a.size,
            })).collect::<Vec<_>>(),
            "attachments": r.attachments,
            "sender": r.sender,
            "code": r.code,
        })
    }

    #[test]
    fn thread_and_chat_rows_match_legacy_json() {
        let sms = SmsThread {
            id: "42".into(),
            addresses: vec!["+15550100".into(), "+15550101".into()],
            names: vec!["Alice".into(), "".into()],
            snippet: "See you at 6".into(),
            date: 1_765_000_000_000,
            unread: 3,
            fresh: Some(2),
            photo: None,
        };
        let mut local = messages_local::Local::default();
        local.mark_unread("42");
        local.archive_thread("42");

        let mut old = thread_json(&sms, None);
        mark_thread(&mut old, &local, &sms.id, sms.date);
        let mut row = thread_row(&sms, None);
        mark_thread_row(&mut row, &local, &sms.id, sms.date);
        assert_eq!(row_as_thread_json(&row), old);

        let chat = ChatThreadRecord {
            peer: DeviceId([1; 32]),
            thread_id: "chat:com.whatsapp:alice".into(),
            app: "com.whatsapp".into(),
            app_name: " ".into(),
            notification_key: "k1".into(),
            reply_action_id: Some("reply-1".into()),
            title: "Alice".into(),
            is_group: true,
            snippet: "ping".into(),
            last_sender: Some("Alice".into()),
            updated_ms: 1_765_000_001_000,
            unread: 1,
            active: true,
            avatar: None,
            app_icon: None,
        };
        let mut old_chat = chat_thread_json(&chat, None, None);
        mark_thread(&mut old_chat, &local, &chat.thread_id, chat.updated_ms);
        let mut new_chat = chat_thread_row(&chat, None, None);
        mark_thread_row(&mut new_chat, &local, &chat.thread_id, chat.updated_ms);
        assert_eq!(row_as_thread_json(&new_chat), old_chat);
    }

    #[test]
    fn message_and_chat_message_rows_match_legacy_json_and_reuse_codes() {
        let mut pictures = HashMap::new();
        pictures.insert("p1".into(), PathBuf::from("/tmp/img.jpg"));
        pictures.insert("p2".into(), PathBuf::from("/tmp/voice.ogg"));
        let sms = SmsMessage {
            id: "m1".into(),
            thread: "t1".into(),
            address: "+15550100".into(),
            body: "Your verification code is 482910".into(),
            date: 1_765_000_002_000,
            outgoing: false,
            status: Some("delivered".into()),
            parts: vec![
                SmsPart { id: "p1".into(), mime: "image/jpeg".into(), size: 1200 },
                SmsPart { id: "p2".into(), mime: "audio/ogg".into(), size: 2048 },
                SmsPart { id: "p3".into(), mime: "application/pdf".into(), size: 4096 },
            ],
            sim: None,
        };
        let row = message_row(&sms, &pictures, Some("Alice".into()), None);
        let old = message_json(&sms, &pictures, Some("Alice".into()));
        assert_eq!(row_as_message_json(&row), old);
        assert_eq!(row.code.as_deref(), Some("482910"));

        // Unchanged body reuses the cached code even when passed in.
        let mut with_fake_code = row.clone();
        with_fake_code.code = Some("999999".into());
        let reused = message_row(&sms, &pictures, Some("Alice".into()), Some(&with_fake_code));
        assert_eq!(reused.code.as_deref(), Some("999999"));

        // Changed body computes the new code.
        let mut edited = sms.clone();
        edited.body = "Your verification code is 111222".into();
        let recomputed = message_row(&edited, &pictures, Some("Alice".into()), Some(&with_fake_code));
        assert_eq!(recomputed.code.as_deref(), Some("111222"));

        // Chat message rows match chat_message_json for pending, failed, and received.
        for (id, self_sent, failed) in [(-5, true, false), (7, true, true), (8, false, false)] {
            let chat = ChatMessageRecord {
                id,
                peer: DeviceId([1; 32]),
                thread_id: "chat:com.whatsapp:alice".into(),
                sender: (!self_sent).then(|| " Alice ".into()),
                text: "code is 654321".into(),
                time_ms: 1_765_000_003_000,
                self_sent,
                avatar: None,
            };
            assert_eq!(
                row_as_message_json(&chat_message_row(&chat, failed, None)),
                chat_message_json(&chat, failed)
            );
        }
    }
}
