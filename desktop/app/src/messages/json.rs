// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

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

pub(super) fn message_json(
    m: &SmsMessage,
    pictures: &HashMap<String, PathBuf>,
    sender: Option<String>,
) -> Value {
    // One that came but can't be shown counts with the other attachments.
    let unshown = |p: &SmsPart| pictures.get(&p.id).is_some_and(|f| f.as_os_str().is_empty());
    let is_image = |p: &SmsPart| p.mime.starts_with("image/") && !unshown(p);
    let images: Vec<Value> = m
        .parts
        .iter()
        .filter(|p| is_image(p))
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
    let others = m.parts.iter().filter(|p| !is_image(p) && !p.mime.starts_with("audio/")).count();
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

/// `sent`: what's known of a reply from here that the store doesn't have ("failed", "unsure").
pub(super) fn chat_message_json(m: &ChatMessageRecord, sent: Option<&str>) -> Value {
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
        "status": sent.unwrap_or(if m.id < 0 { "pending" } else { "" }),
        "images": [],
        "audios": [],
        "attachments": 0,
        "sender": sender,
        "code": if m.self_sent { None } else { one_time_code(&m.text) },
    })
}
