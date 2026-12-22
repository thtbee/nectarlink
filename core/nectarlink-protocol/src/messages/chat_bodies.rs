// SPDX-License-Identifier: MPL-2.0

use super::*;
use serde::{Deserialize, Serialize};

/// The chat between two paired devices (#698, docs/protocol/chat.md).
pub mod chat {
    /// Takes `chat.message`, `chat.edit` and `chat.delete`.
    pub const CAP: &str = "chat.messages";
    /// A note's ID: up to 64 ASCII letters, digits and `-`.
    pub const ID_BYTES: usize = 64;
    /// A note's text.
    pub const TEXT_CHARS: usize = 8192;

    pub(crate) fn valid_id(id: &str) -> bool {
        !id.is_empty() && id.len() <= ID_BYTES && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }

    pub(crate) fn valid_text(text: &str) -> bool {
        !text.trim().is_empty() && text.chars().count() <= TEXT_CHARS
    }
}

/// Body of `chat.message`: a note, by the ID its writer gave it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub text: String,
}

/// Never prints the note's text (protocol v0 §11).
impl std::fmt::Debug for ChatMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatMessage").field("id", &self.id).finish_non_exhaustive()
    }
}

impl ChatMessage {
    pub fn is_valid(&self) -> bool {
        chat::valid_id(&self.id) && chat::valid_text(&self.text)
    }
}

/// Body of `chat.edit`: a note's new text.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatEdit {
    pub id: String,
    pub text: String,
}

/// Never prints the note's text (protocol v0 §11).
impl std::fmt::Debug for ChatEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatEdit").field("id", &self.id).finish_non_exhaustive()
    }
}

impl ChatEdit {
    pub fn is_valid(&self) -> bool {
        chat::valid_id(&self.id) && chat::valid_text(&self.text)
    }
}

/// Body of `chat.delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatDelete {
    pub id: String,
}

impl ChatDelete {
    pub fn is_valid(&self) -> bool {
        chat::valid_id(&self.id)
    }
}

/// Body of `notify.hide`: the apps (package names) hidden on the PC, whose
/// notifications the phone keeps to itself. The whole list each time; an
/// empty one sends everything again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyHide {
    pub apps: Vec<String>,
}

impl NotifyHide {
    /// The list within the spec's limits: names as a notification's `app`
    /// can be (1 to 256 characters, no control characters), at most
    /// [`notify_limits::HIDDEN_APPS`] of them, each once.
    pub fn sanitized(self) -> std::collections::BTreeSet<String> {
        use notify_limits::*;
        self.apps
            .into_iter()
            .filter(|app| {
                !app.is_empty() && app.chars().count() <= TITLE_CHARS && !app.chars().any(char::is_control)
            })
            .take(HIDDEN_APPS)
            .collect()
    }
}

/// Body of `notify.hold`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyHold {
    pub held: bool,
}

/// Body of `notify.removed` and `notify.dismiss`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyKey {
    pub key: String,
}

/// Never prints the key, which names the app and its conversation (protocol v0 §11).
impl std::fmt::Debug for NotifyKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotifyKey").finish_non_exhaustive()
    }
}

/// Body of `notify.action`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyAction {
    pub key: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
    /// The conversation the PC showed under this key. The phone does nothing when the
    /// key belongs to another one by now. Only for a phone that offers `notify.chat_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<NotifyActionChat>,
    /// The button's title as the PC showed it: an app may put another button in its
    /// place. Only for a phone that offers `notify.chat_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// The conversation a `notify.action` is meant for.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifyActionChat {
    /// [`NotificationConversation::id`], when the phone gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub group: bool,
}

/// Never prints the chat's title (protocol v0 §11).
impl std::fmt::Debug for NotifyActionChat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotifyActionChat").field("group", &self.group).finish_non_exhaustive()
    }
}

impl NotifyActionChat {
    /// Whether `now`, the conversation a notification shows, is still this one: by its ID
    /// when both have one, else by its name. A group without a name of its own is called
    /// after its latest sender, so there only being a group counts.
    pub fn is_still(&self, now: &NotificationConversation) -> bool {
        match (&self.id, &now.id) {
            (Some(id), Some(now_id)) => id == now_id,
            _ => self.group == now.group && (now.unnamed || self.title.trim() == now.title.trim()),
        }
    }
}

impl std::fmt::Debug for NotifyAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotifyAction").field("action", &self.action).finish_non_exhaustive()
    }
}
