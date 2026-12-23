// SPDX-License-Identifier: MPL-2.0
//! The IDs agents get for chats and notifications. The app's own ID for a chat
//! has the chat's name in it, and a notification's key has a tag its app chose,
//! so both would put other people's text in a field that is read as an ID.
//! Agents get a digest of it instead, always the same one for the same chat or
//! notification. The app's own ID, which agents got before, still works too.

use nectarlink_core::{DeviceId, Node};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::host::ActionHost;

/// What a chat's ID starts with. The app's own ones start with `chat:`.
const CHAT: &str = "chat-";
/// What a notification's key starts with.
const NOTE: &str = "note-";

fn digest(prefix: &str, own: &str) -> String {
    let hash = Sha256::digest(own.as_bytes());
    format!("{prefix}{}", data_encoding::HEXLOWER.encode(&hash[..16]))
}

/// The ID an agent gets for the chat the app knows as `own`.
pub(crate) fn chat(own: &str) -> String {
    digest(CHAT, own)
}

/// The key an agent gets for the notification the app knows as `own`.
pub(crate) fn notification(own: &str) -> String {
    digest(NOTE, own)
}

/// The ID an agent gets for the conversation in an `sms.changed` event: a
/// chat's as [`chat`] makes it, a text conversation's as it is.
pub(crate) fn conversation(own: &str) -> String {
    if own.starts_with("chat:") { chat(own) } else { own.to_owned() }
}

/// `args` of `action` with the chat or notification an agent named turned back
/// into the app's own ID. One that names nothing here is left as it is, and
/// the action says so.
pub(crate) fn taken(
    action: &str,
    mut args: Value,
    device: Option<DeviceId>,
    node: Option<&Node>,
    host: &dyn ActionHost,
) -> Value {
    let Some(device) = device else { return args };
    let field = match action {
        "chat.messages" | "chat.reply" => "thread",
        "notification.dismiss" | "notification.action" | "notification.reply" => "key",
        _ => return args,
    };
    let Some(Value::String(given)) = args.get_mut(field) else { return args };
    let own = if field == "thread" {
        node.filter(|_| given.starts_with(CHAT)).and_then(|node| {
            let threads = node.chat_threads_without_pictures(device);
            threads.into_iter().map(|t| t.thread_id).find(|own| chat(own) == *given)
        })
    } else if given.starts_with(NOTE) {
        host.notifications()
            .into_iter()
            .filter(|(d, _)| *d == device)
            .map(|(_, n)| n.key)
            .find(|own| notification(own) == *given)
    } else {
        None
    };
    if let Some(own) = own {
        *given = own;
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_the_same_each_time_and_has_none_of_the_text() {
        let own = "chat:com.whatsapp:family \u{202E}dinner";
        let id = chat(own);
        assert_eq!(id, chat(own));
        assert_ne!(id, chat("chat:com.whatsapp:family"));
        assert_eq!(id.len(), CHAT.len() + 32);
        assert!(id[CHAT.len()..].bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(conversation(own), id);
        assert_eq!(conversation("42"), "42", "a text conversation has a number");
        assert!(!notification("0|com.chat|1|family dinner|10123").contains("family"));
    }
}
