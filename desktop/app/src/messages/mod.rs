// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Text and chat messages on the PC (docs/protocol/sms.md,
//! docs/protocol/notifications.md §2.3): a phone's SMS conversations and
//! mirrored MessagingStyle chat conversations, read on demand and unified in
//! one inbox. Texts, MMS image attachments, and inline chat replies sent from
//! here go out through the phone.

use crate::i18n::tr;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use nectarlink_core::{
    CallSims, ChatMessageRecord, ChatThreadRecord, DeviceId, Error, LinkState, NodeEvent, SmsAttachment,
    SmsFound, SmsMessage, SmsPart, SmsPlace, SmsThread,
};
use serde_json::{Value, json};

use crate::{
    core_host, messages_local,
    state::{AppState, Changes},
};

/// Conversations listed, and messages read at a time. The badges read as many: chats are
/// compared with either list.
pub(crate) const THREADS: u32 = 60;
/// Most texts of a conversation deleted here and back read to count its new ones.
const UNREAD_LOOKBACK: u32 = 20;
const PAGE: u32 = 100;

/// Maximum MMS image attachment size (`nectarlink_protocol::messages::sms::MAX_ATTACHMENT_BYTES`).
pub const MAX_ATTACHMENT_BYTES: usize = 900 * 1024;

mod actions;
mod attachments;
mod events;
mod json;
mod older;
mod same_texts;
mod search;
mod state;
mod threads;
mod view;

pub use actions::*;
pub use attachments::*;
pub use events::*;
pub use json::*;
pub use older::*;
pub(crate) use same_texts::compare_chats;
use same_texts::{chats_of, forget_same_texts, left_chat, texts_of, without_texts};
pub use search::*;
pub use state::*;
pub use threads::*;
pub use view::*;

#[cfg(test)]
mod tests;
