// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// One conversation row as the Messages page shows it (SMS or mirrored chat).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadItem {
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

/// One audio attachment on an MMS message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioItem {
    pub url: String,
    pub mime: String,
    pub size: String,
}

/// One message row in the open conversation (SMS or mirrored chat), without
/// the derived OTP `code` so updates skip scanning unchanged messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageItem {
    pub id: String,
    pub body: String,
    pub date: i64,
    pub outgoing: bool,
    pub status: String,
    pub images: Vec<String>,
    pub audios: Vec<AudioItem>,
    pub attachments: usize,
    pub sender: Option<String>,
}

pub(super) fn thread_item(t: &SmsThread, photo: Option<&PathBuf>) -> ThreadItem {
    // The phone's picture of a person, else this computer's contact's.
    let local;
    let photo = match (photo, t.addresses.as_slice()) {
        (None, [address]) => {
            local = crate::local_contacts::find(address).and_then(|f| f.photo);
            local.as_ref()
        }
        _ => photo,
    };
    ThreadItem {
        id: t.id.clone(),
        title: title_of(t),
        addresses: t.addresses.join(", "),
        snippet: t.snippet.clone(),
        date: t.date,
        unread: t.unread,
        // The new ones, with a notification on the phone: what the badge counts. The rest of
        // the unread are only shown bold. A phone that doesn't tell them apart counts all.
        fresh: t.fresh.map_or(t.unread, |f| f.min(t.unread)),
        group: t.addresses.len() > 1,
        photo: photo.map(|p| crate::icons::file_url(p)).unwrap_or_default(),
        is_chat: false,
        app: String::new(),
        app_name: "SMS".into(),
        app_icon: String::new(),
        can_reply: true,
        last_sender: String::new(),
        active: true,
        marked_unread: false,
        archived: false,
    }
}

pub(super) fn chat_thread_item(
    t: &ChatThreadRecord,
    photo: Option<&PathBuf>,
    app_icon: Option<&PathBuf>,
) -> ThreadItem {
    ThreadItem {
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

pub fn thread_item_json(t: &ThreadItem) -> Value {
    json!({
        "id": t.id,
        "title": t.title,
        "addresses": t.addresses,
        "snippet": t.snippet,
        "date": t.date,
        "unread": t.unread,
        "fresh": t.fresh,
        "group": t.group,
        "photo": t.photo,
        "isChat": t.is_chat,
        "app": t.app,
        "appName": t.app_name,
        "appIcon": t.app_icon,
        "canReply": t.can_reply,
        "lastSender": t.last_sender,
        "active": t.active,
        "markedUnread": t.marked_unread,
        "archived": t.archived,
    })
}

pub fn thread_items_json(items: &[ThreadItem]) -> Value {
    Value::Array(items.iter().map(thread_item_json).collect())
}

#[cfg(test)]
pub(super) fn thread_json(t: &SmsThread, photo: Option<&PathBuf>) -> Value {
    // The phone's picture of a person, else this computer's contact's.
    let local;
    let photo = match (photo, t.addresses.as_slice()) {
        (None, [address]) => {
            local = crate::local_contacts::find(address).and_then(|f| f.photo);
            local.as_ref()
        }
        _ => photo,
    };
    json!({
        "id": t.id,
        "title": title_of(t),
        "addresses": t.addresses.join(", "),
        "snippet": t.snippet,
        "date": t.date,
        "unread": t.unread,
        // The new ones, with a notification on the phone: what the badge counts. The rest of
        // the unread are only shown bold. A phone that doesn't tell them apart counts all.
        "fresh": t.fresh.map_or(t.unread, |f| f.min(t.unread)),
        "group": t.addresses.len() > 1,
        "photo": photo.map(|p| crate::icons::file_url(p)).unwrap_or_default(),
        "isChat": false,
        "app": "",
        "appName": "SMS",
        "appIcon": "",
        "canReply": true,
        "lastSender": "",
        "active": true,
    })
}

#[cfg(test)]
pub(super) fn chat_thread_json(
    t: &ChatThreadRecord,
    photo: Option<&PathBuf>,
    app_icon: Option<&PathBuf>,
) -> Value {
    json!({
        "id": t.thread_id,
        "title": t.title,
        "addresses": "",
        "snippet": t.snippet,
        "date": t.updated_ms,
        "unread": t.unread,
        "fresh": t.unread,
        "group": t.is_group,
        "photo": photo.map(|p| crate::icons::file_url(p)).unwrap_or_default(),
        "isChat": true,
        "app": t.app,
        "appName": if t.app_name.trim().is_empty() { &t.app } else { &t.app_name },
        "appIcon": app_icon.map(|p| crate::icons::file_url(p)).unwrap_or_default(),
        "canReply": t.active && t.reply_action_id.is_some(),
        "lastSender": t.last_sender.clone().unwrap_or_default(),
        "active": t.active,
    })
}

pub(super) fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// A group member's name, or their number.
pub(super) fn sender_of(thread: &SmsThread, address: &str) -> String {
    let wanted = digits(address);
    thread
        .addresses
        .iter()
        .position(|a| digits(a) == wanted)
        .and_then(|i| thread.names.get(i))
        .filter(|n| !n.trim().is_empty())
        .cloned()
        .or_else(|| crate::local_contacts::find(address).map(|f| f.name))
        .unwrap_or_else(|| address.to_owned())
}

/// A one-time code in a text ("243928 is your OTP"): 4 to 8 digits (or
/// common alphanumeric formats like "G-123456") near an OTP keyword.
pub fn one_time_code(body: &str) -> Option<String> {
    nectarlink_core::otp::one_time_code(body)
}

pub(super) fn message_item(
    m: &SmsMessage,
    pictures: &HashMap<String, PathBuf>,
    sender: Option<String>,
) -> MessageItem {
    let images: Vec<String> = m
        .parts
        .iter()
        .filter(|p| p.mime.starts_with("image/"))
        .map(|p| pictures.get(&p.id).map(|f| crate::icons::file_url(f)).unwrap_or_default())
        .collect();
    let audios: Vec<AudioItem> = m
        .parts
        .iter()
        .filter(|p| p.mime.starts_with("audio/"))
        .map(|p| AudioItem {
            url: pictures.get(&p.id).map(|f| crate::icons::file_url(f)).unwrap_or_default(),
            mime: p.mime.clone(),
            size: format_attachment_size(p.size as usize),
        })
        .collect();
    let attachments =
        m.parts.iter().filter(|p| !p.mime.starts_with("image/") && !p.mime.starts_with("audio/")).count();
    MessageItem {
        id: m.id.clone(),
        body: m.body.clone(),
        date: m.date,
        outgoing: m.outgoing,
        status: m.status.clone().unwrap_or_default(),
        images,
        audios,
        attachments,
        sender: if m.outgoing { None } else { sender },
    }
}

pub(super) fn chat_message_item(m: &ChatMessageRecord, failed: bool) -> MessageItem {
    let sender = if m.self_sent {
        None
    } else {
        m.sender.as_ref().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
    };
    MessageItem {
        id: m.id.to_string(),
        body: m.text.clone(),
        date: m.time_ms,
        outgoing: m.self_sent,
        status: if failed {
            "failed".into()
        } else if m.id < 0 {
            "pending".into()
        } else {
            String::new()
        },
        images: Vec::new(),
        audios: Vec::new(),
        attachments: 0,
        sender,
    }
}

pub(crate) fn audio_items_value(audios: &[AudioItem]) -> Value {
    Value::Array(
        audios
            .iter()
            .map(|a| {
                json!({
                    "url": a.url,
                    "mime": a.mime,
                    "size": a.size,
                })
            })
            .collect(),
    )
}

#[cfg(test)]
pub fn message_item_json(m: &MessageItem) -> Value {
    json!({
        "id": m.id,
        "body": m.body,
        "date": m.date,
        "outgoing": m.outgoing,
        "status": m.status,
        "images": m.images,
        "audios": audio_items_value(&m.audios),
        "attachments": m.attachments,
        "sender": m.sender,
        "code": if m.outgoing { None } else { one_time_code(&m.body) },
    })
}

#[cfg(test)]
pub fn message_items_json(items: &[MessageItem]) -> Value {
    Value::Array(items.iter().map(message_item_json).collect())
}

#[cfg(test)]
pub(super) fn message_json(
    m: &SmsMessage,
    pictures: &HashMap<String, PathBuf>,
    sender: Option<String>,
) -> Value {
    let images: Vec<Value> = m
        .parts
        .iter()
        .filter(|p| p.mime.starts_with("image/"))
        .map(|p| json!(pictures.get(&p.id).map(|f| crate::icons::file_url(f)).unwrap_or_default()))
        .collect();
    let audios: Vec<Value> = m
        .parts
        .iter()
        .filter(|p| p.mime.starts_with("audio/"))
        .map(|p| {
            json!({
                "url": pictures.get(&p.id).map(|f| crate::icons::file_url(f)).unwrap_or_default(),
                "mime": p.mime,
                "size": format_attachment_size(p.size as usize),
            })
        })
        .collect();
    let others =
        m.parts.iter().filter(|p| !p.mime.starts_with("image/") && !p.mime.starts_with("audio/")).count();
    json!({
        "id": m.id,
        "body": m.body,
        "date": m.date,
        "outgoing": m.outgoing,
        "status": m.status.clone().unwrap_or_default(),
        "images": images,
        "audios": audios,
        "attachments": others,
        "sender": if m.outgoing { None } else { sender },
        "code": if m.outgoing { None } else { one_time_code(&m.body) },
    })
}

#[cfg(test)]
pub(super) fn chat_message_json(m: &ChatMessageRecord, failed: bool) -> Value {
    let sender = if m.self_sent {
        None
    } else {
        m.sender.as_ref().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
    };
    json!({
        "id": m.id.to_string(),
        "body": m.text,
        "date": m.time_ms,
        "outgoing": m.self_sent,
        "status": if failed { "failed" } else if m.id < 0 { "pending" } else { "" },
        "images": [],
        "audios": [],
        "attachments": 0,
        "sender": sender,
        "code": if m.self_sent { None } else { one_time_code(&m.text) },
    })
}
