// SPDX-License-Identifier: MPL-2.0

use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct StoredEntry {
    #[serde(flatten)]
    pub(super) entry: ClipboardHistoryEntry,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) pin_order: Option<usize>,
    #[serde(default)]
    pub(super) image_hash: Option<u64>,
    /// The image's size in bytes (0 for text).
    #[serde(default)]
    pub(super) size: u64,
    /// Monotonic recency counter so re-copied items move to the top even when
    /// copied within the same second as another clip (#1293).
    #[serde(default)]
    pub(super) seq: u64,
}

pub(super) const READ_RETRY: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, Default)]
pub(super) enum IndexRead {
    #[default]
    Ready,
    Failed(Instant),
    Retrying,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct StoredState {
    #[serde(skip)]
    pub(super) index_read: IndexRead,
    #[serde(default = "default_enabled")]
    pub(super) enabled: bool,
    #[serde(default)]
    pub(super) next_id: u64,
    #[serde(default)]
    pub(super) next_seq: u64,
    #[serde(default)]
    pub(super) items: Vec<StoredEntry>,
    #[serde(default)]
    pub(super) incognito: bool,
    #[serde(default = "default_max_items")]
    pub(super) max_items: usize,
    #[serde(default = "default_retention_secs")]
    pub(super) retention_secs: i64,
    #[serde(default = "default_move_to_top")]
    pub(super) move_to_top: bool,
}

fn default_enabled() -> bool {
    true
}

pub(super) fn default_max_items() -> usize {
    MAX_CLIPBOARD_HISTORY
}

pub(super) fn default_retention_secs() -> i64 {
    MAX_CLIPBOARD_AGE_SECS
}

fn default_move_to_top() -> bool {
    true
}

impl StoredState {
    pub(super) fn require_readable(&self) -> Result<(), Error> {
        if !matches!(self.index_read, IndexRead::Ready) {
            return Err(Error::Internal("clipboard history is unavailable".into()));
        }
        Ok(())
    }
}

impl Default for StoredState {
    fn default() -> Self {
        Self {
            index_read: IndexRead::Ready,
            enabled: true,
            next_id: 1,
            next_seq: 1,
            items: Vec::new(),
            incognito: false,
            max_items: default_max_items(),
            retention_secs: default_retention_secs(),
            move_to_top: default_move_to_top(),
        }
    }
}

/// What the user chose for the history. Also kept in a file of its own, unsealed: when the
/// history can't be opened, these must not go back to their defaults with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Choices {
    enabled: bool,
    incognito: bool,
    max_items: usize,
    retention_secs: i64,
    move_to_top: bool,
}

impl Choices {
    pub(super) fn of(state: &StoredState) -> Self {
        Self {
            enabled: state.enabled,
            incognito: state.incognito,
            max_items: state.max_items,
            retention_secs: state.retention_secs,
            move_to_top: state.move_to_top,
        }
    }

    /// An empty history with these choices.
    pub(super) fn into_state(self) -> StoredState {
        StoredState {
            enabled: self.enabled,
            incognito: self.incognito,
            max_items: self.max_items.max(1),
            retention_secs: self.retention_secs.max(0),
            move_to_top: self.move_to_top,
            ..StoredState::default()
        }
    }
}

/// Parses current `StoredState` JSON or migrates legacy v0.1 clipboard history JSON
/// (entries missing `kind`/`html`/`rtf`/`pinned` fields or stored as a top-level array).
pub(super) fn parse_stored_state(plain: &[u8]) -> Option<StoredState> {
    let mut state = if let Ok(s) = serde_json::from_slice::<StoredState>(plain) {
        s
    } else if let Ok(raw_items) = serde_json::from_slice::<Vec<serde_json::Value>>(plain) {
        let mut items = Vec::with_capacity(raw_items.len());
        for (idx, val) in raw_items.into_iter().enumerate() {
            if let Ok(entry) = serde_json::from_value::<StoredEntry>(val.clone())
                && (!entry.entry.text.is_empty() || entry.entry.mime.is_some())
            {
                items.push(entry);
                continue;
            }
            // Legacy v0.1 format: `{ id: 1, direction: "received", peer_name: "Pixel", timestamp: 123, content: { type: "text", text: "..." }, pinned: false }`
            let id = match val.get("id") {
                Some(serde_json::Value::String(s)) if !s.is_empty() => s.clone(),
                Some(serde_json::Value::Number(n)) => {
                    format!("clip_{:08}", n.as_u64().unwrap_or((idx + 1) as u64))
                }
                _ => format!("clip_{:08}", idx + 1),
            };
            let device_name = val
                .get("device_name")
                .or_else(|| val.get("peer_name"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let incoming = val.get("incoming").and_then(serde_json::Value::as_bool).unwrap_or_else(|| {
                val.get("direction")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|d| d.eq_ignore_ascii_case("received"))
            });
            let timestamp = val.get("timestamp").and_then(serde_json::Value::as_i64).unwrap_or(0);
            let pinned = val.get("pinned").and_then(serde_json::Value::as_bool).unwrap_or(false);
            let mut text = val.get("text").and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
            let mut mime = val.get("mime").and_then(serde_json::Value::as_str).map(str::to_owned);
            let mut kind = match val.get("kind").and_then(serde_json::Value::as_str) {
                Some("image") => ClipboardItemKind::Image,
                _ => ClipboardItemKind::Text,
            };
            if let Some(content) = val.get("content") {
                if text.is_empty()
                    && let Some(t) = content.get("text").and_then(serde_json::Value::as_str)
                {
                    text = t.to_owned();
                }
                if mime.is_none()
                    && let Some(m) = content.get("mime").and_then(serde_json::Value::as_str)
                {
                    mime = Some(m.to_owned());
                    kind = ClipboardItemKind::Image;
                }
            }
            if text.is_empty() && mime.is_some() {
                kind = ClipboardItemKind::Image;
            }
            items.push(StoredEntry {
                entry: ClipboardHistoryEntry {
                    id,
                    kind,
                    text,
                    mime,
                    device_name,
                    device_id: None,
                    incoming,
                    timestamp,
                    pinned,
                },
                pin_order: None,
                image_hash: val.get("image_hash").and_then(serde_json::Value::as_u64),
                size: val.get("size").and_then(serde_json::Value::as_u64).unwrap_or(0),
                seq: 0,
            });
        }
        let next_id = (items.len() as u64).saturating_add(1);
        StoredState { next_id, items, ..StoredState::default() }
    } else {
        return None;
    };

    for item in &mut state.items {
        if item.entry.kind == ClipboardItemKind::Text
            && item.entry.text.is_empty()
            && item.entry.mime.is_some()
        {
            item.entry.kind = ClipboardItemKind::Image;
        }
    }
    if state.next_id == 0 {
        state.next_id = (state.items.len() as u64).saturating_add(1);
    }
    let min_next_seq = state.items.iter().map(|i| i.seq).max().unwrap_or(0).saturating_add(1);
    if state.next_seq < min_next_seq {
        state.next_seq = min_next_seq;
    }
    state.max_items = state.max_items.max(1);
    state.retention_secs = state.retention_secs.max(0);
    Some(state)
}
