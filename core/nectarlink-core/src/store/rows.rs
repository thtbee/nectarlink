// SPDX-License-Identifier: MPL-2.0

use super::*;

pub(super) const SELECT_SEND_QUEUE: &str = "SELECT id, seq, peer_id, kind, status, created_at, expires_at, \
     next_retry_ms, attempts, title, detail, payload_json, bytes_total, bytes_done, \
     files_total, files_done, error_msg, payload_blob IS NOT NULL FROM send_queue";

pub(super) const SELECT_SEND_QUEUE_WITH_BLOB: &str = "SELECT id, seq, peer_id, kind, status, created_at, expires_at, \
     next_retry_ms, attempts, title, detail, payload_json, bytes_total, bytes_done, \
     files_total, files_done, error_msg, payload_blob IS NOT NULL, payload_blob FROM send_queue";

pub(super) struct RawQueueRow {
    id: String,
    seq: i64,
    peer_str: String,
    kind_str: String,
    status_str: String,
    created_at: i64,
    expires_at: i64,
    next_retry_ms: i64,
    attempts: i64,
    title: String,
    detail: String,
    payload_json: String,
    bytes_total: i64,
    bytes_done: i64,
    files_total: i64,
    files_done: i64,
    error_msg: Option<String>,
    has_blob: bool,
    payload_blob: Option<Vec<u8>>,
}

impl RawQueueRow {
    pub(super) fn id(&self) -> &str {
        &self.id
    }

    pub(super) fn kind(&self) -> &str {
        &self.kind_str
    }

    /// The device it's for, as stored.
    pub(super) fn peer(&self) -> &str {
        &self.peer_str
    }
}

pub(super) fn raw_queue_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawQueueRow> {
    Ok(RawQueueRow {
        id: row.get(0)?,
        seq: row.get(1)?,
        peer_str: row.get(2)?,
        kind_str: row.get(3)?,
        status_str: row.get(4)?,
        created_at: row.get(5)?,
        expires_at: row.get(6)?,
        next_retry_ms: row.get(7)?,
        attempts: row.get(8)?,
        title: row.get(9)?,
        detail: row.get(10)?,
        payload_json: row.get(11)?,
        bytes_total: row.get(12)?,
        bytes_done: row.get(13)?,
        files_total: row.get(14)?,
        files_done: row.get(15)?,
        error_msg: row.get(16)?,
        has_blob: row.get(17)?,
        payload_blob: None,
    })
}

pub(super) fn raw_queue_row_with_blob(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawQueueRow> {
    let mut r = raw_queue_row(row)?;
    r.payload_blob = row.get(18)?;
    Ok(r)
}

pub(super) fn lookup_peer_name_conn(c: &Connection, peer: &DeviceId) -> String {
    c.query_row("SELECT name FROM peers WHERE id = ?1", [peer.as_bytes().as_slice()], |r| {
        r.get::<_, String>(0)
    })
    .ok()
    .filter(|s| !s.trim().is_empty())
    .unwrap_or_else(|| peer.short().to_owned())
}

/// Whether the paired device `peer_str` (as `send_queue` has it) is one that sleeps, for
/// callers that hold the database already.
pub(super) fn peer_sleeps_conn(c: &Connection, peer_str: &str) -> rusqlite::Result<bool> {
    let Ok(peer) = peer_str.parse::<DeviceId>() else { return Ok(false) };
    let record = c
        .prepare_cached(&format!("{SELECT} WHERE id = ?1"))?
        .query_row([peer.as_bytes().as_slice()], row_to_peer)
        .optional()?;
    Ok(record.is_some_and(|record| crate::node::peer_sleeps(&record)))
}

/// Decoded row from `send_queue`: `(item, payload, payload_blob, next_retry_ms)`.
pub type DecodedQueueRow = (QueueItem, QueuePayload, Option<Vec<u8>>, i64);

/// Decodes a row, or `None` for one this version can't read: a payload from a newer
/// one, or sealed content the key store doesn't open (now, or ever again).
pub(super) fn decode_queue_row(
    c: &Connection,
    seal: &QueueSeal,
    raw: &mut RawQueueRow,
    include_blob: bool,
) -> Option<DecodedQueueRow> {
    let payload = seal.payload(&raw.payload_json)?;
    let mut blob = None;
    if include_blob {
        blob = raw.payload_blob.take();
        if raw.payload_json.starts_with(SEALED_PREFIX)
            && let Some(sealed) = blob.take()
        {
            blob = Some(seal.open(&sealed)?);
        }
    }
    let mut item = plain_queue_item(c, raw)?;
    if QueueKind::from_str_opt(&raw.kind_str).is_none() {
        item.kind = payload.kind();
    }
    if raw.payload_json.starts_with(SEALED_PREFIX) {
        (item.title, item.detail) = payload.title_and_detail();
    }
    item.files = payload.files_vec();
    Some((item, payload, blob, raw.next_retry_ms))
}

/// A row as its plain columns tell it, without its files: what's shown of one whose
/// payload can't be read, so the user can still remove it.
pub(super) fn plain_queue_item(c: &Connection, raw: &RawQueueRow) -> Option<QueueItem> {
    let peer = raw.peer_str.parse::<DeviceId>().ok()?;
    let kind = QueueKind::from_str_opt(&raw.kind_str).unwrap_or(QueueKind::Files);
    let error = raw.error_msg.clone();
    let status = match raw.status_str.as_str() {
        "sending" => QueueStatus::Sending,
        "failed" => QueueStatus::Failed { error: error.unwrap_or_else(|| "Failed to send".into()) },
        "expired" => {
            QueueStatus::Expired { error: error.unwrap_or_else(|| kind.expiry_error_message().into()) }
        }
        _ => QueueStatus::Waiting,
    };
    Some(QueueItem {
        id: raw.id.clone(),
        seq: raw.seq,
        peer,
        peer_name: lookup_peer_name_conn(c, &peer),
        kind,
        status,
        created_at: raw.created_at,
        expires_at: raw.expires_at,
        attempts: u32::try_from(raw.attempts.max(0)).unwrap_or(0),
        title: raw.title.clone(),
        detail: raw.detail.clone(),
        bytes_total: u64::try_from(raw.bytes_total.max(0)).unwrap_or(0),
        bytes_done: u64::try_from(raw.bytes_done.max(0)).unwrap_or(0),
        files_total: u32::try_from(raw.files_total.max(0)).unwrap_or(0),
        files_done: u32::try_from(raw.files_done.max(0)).unwrap_or(0),
        files: Vec::new(),
        // The bytes for one an older version began to send.
        started: kind.is_file_based() && (raw.has_blob || raw.bytes_done > 0),
    })
}

/// The first item of a lane.
pub(crate) enum QueueHead {
    Item(Box<DecodedQueueRow>),
    /// It can't be read now, for the `attempts`th time in a row counting from 0.
    Unreadable {
        id: String,
        attempts: u32,
    },
}

impl RawQueueRow {
    /// Reads it as a lane's first item.
    pub(super) fn into_head(mut self, c: &Connection, seal: &QueueSeal) -> QueueHead {
        let put_off = self.error_msg.as_deref() == Some(UNREADABLE);
        let attempts = u32::try_from(self.attempts.max(0)).unwrap_or(0);
        match decode_queue_row(c, seal, &mut self, true) {
            Some(mut row) => {
                if put_off {
                    // Those tries were ours to read it, not to send it.
                    row.0.attempts = 0;
                }
                QueueHead::Item(Box::new(row))
            }
            None => QueueHead::Unreadable { id: self.id, attempts: if put_off { attempts } else { 0 } },
        }
    }
}

pub(super) const SELECT: &str = "SELECT id, name, kind, os, os_ver, model, accent, paired_at, last_seen, last_addrs, \
     caps, power, wake_info, screen, install_id FROM peers";

/// The device's install ID when it's well formed (others are never stored).
pub(super) fn valid_install_id(info: &DeviceInfo) -> Option<&str> {
    info.install_id.as_deref().filter(|id| nectarlink_protocol::messages::is_valid_install_id(id))
}

pub(super) const SELECT_TIMELINE: &str = "SELECT id, kind, device_id, device_name, incoming, timestamp, \
     title, detail, target, size_bytes, duration_secs, ref_id FROM timeline";

pub(super) const SELECT_CHAT_THREADS: &str = "SELECT thread_id, app, app_name, notification_key, reply_action_id, \
     title, is_group, snippet, last_sender, updated_ms, unread, active, avatar, app_icon, ordinal, sealed_id \
     FROM chat_threads";

/// [`SELECT_CHAT_THREADS`] without the pictures, for counting.
pub(super) const SELECT_CHAT_THREADS_WITHOUT_PICTURES: &str = "SELECT thread_id, app, app_name, notification_key, \
     reply_action_id, title, is_group, snippet, last_sender, updated_ms, unread, active, NULL, NULL, ordinal, sealed_id \
     FROM chat_threads";

pub(super) fn row_to_chat_thread(
    peer: &DeviceId,
    seal: &ChatSeal<'_>,
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<ChatThreadRecord> {
    let is_group: i64 = row.get(6)?;
    let unread: i64 = row.get(10)?;
    let active: i64 = row.get(11)?;
    let title = seal.read_text(row, 5)?;
    // The second chat of one name reads "Alex (2)", so nobody takes it for the first.
    let title = match row.get::<_, i64>(14)? {
        n if n > 1 => format!("{title} ({n})"),
        _ => title,
    };
    Ok(ChatThreadRecord {
        peer: *peer,
        thread_id: seal.read_row(row, 0, 15)?.id,
        app: row.get(1)?,
        app_name: row.get(2)?,
        notification_key: seal.read_text(row, 3)?,
        reply_action_id: row.get(4)?,
        title,
        is_group: is_group != 0,
        snippet: seal.read_text(row, 7)?,
        last_sender: seal.read_optional(row, 8)?,
        updated_ms: row.get(9)?,
        unread: u32::try_from(unread.max(0)).unwrap_or(0),
        active: active != 0,
        avatar: seal.read_picture(row, 12)?,
        app_icon: row.get(13)?,
    })
}

/// `thread_id` is the chat's ID, which the row has only a hash of.
pub(super) fn row_to_chat_message(
    peer: &DeviceId,
    thread_id: &str,
    seal: &ChatSeal<'_>,
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<ChatMessageRecord> {
    let self_sent: i64 = row.get(4)?;
    Ok(ChatMessageRecord {
        id: row.get(0)?,
        peer: *peer,
        thread_id: thread_id.to_owned(),
        sender: seal.read_optional(row, 1)?,
        text: seal.read_text(row, 2)?,
        time_ms: row.get(3)?,
        self_sent: self_sent != 0,
        avatar: seal.read_picture(row, 5)?,
    })
}

pub(super) fn row_to_timeline(row: &rusqlite::Row<'_>) -> rusqlite::Result<TimelineEntry> {
    let id: i64 = row.get(0)?;
    let kind_str: String = row.get(1)?;
    let dev_bytes: Vec<u8> = row.get(2)?;
    let dev_arr: [u8; 32] = dev_bytes.try_into().map_err(|_| {
        rusqlite::Error::InvalidColumnType(2, "device_id".into(), rusqlite::types::Type::Blob)
    })?;
    let incoming: i64 = row.get(4)?;
    let size_bytes: i64 = row.get(9)?;
    let duration_secs: i64 = row.get(10)?;
    let kind = TimelineKind::from_str_opt(&kind_str).unwrap_or(TimelineKind::File);
    Ok(TimelineEntry {
        id,
        kind,
        device_id: DeviceId(dev_arr),
        device_name: row.get(3)?,
        incoming: incoming != 0,
        timestamp: row.get(5)?,
        title: row.get(6)?,
        detail: row.get(7)?,
        target: row.get(8)?,
        size_bytes: u64::try_from(size_bytes.max(0)).unwrap_or(0),
        duration_secs: u64::try_from(duration_secs.max(0)).unwrap_or(0),
        ref_id: row.get(11)?,
        clip_available: false,
    })
}

pub(super) fn encode_screen(screen: Option<&ScreenShape>) -> String {
    screen
        .cloned()
        .and_then(ScreenShape::sanitized)
        .and_then(|s| serde_json::to_string(&s).ok())
        .unwrap_or_default()
}

fn decode_screen(s: &str) -> Option<ScreenShape> {
    if s.is_empty() {
        return None;
    }
    serde_json::from_str::<ScreenShape>(s).ok().and_then(ScreenShape::sanitized)
}

pub(super) fn row_to_peer(row: &rusqlite::Row<'_>) -> rusqlite::Result<PeerRecord> {
    let id: Vec<u8> = row.get(0)?;
    let id: [u8; 32] = id
        .try_into()
        .map_err(|_| rusqlite::Error::InvalidColumnType(0, "id".into(), rusqlite::types::Type::Blob))?;
    let kind: String = row.get(2)?;
    let accent: Option<i64> = row.get(6)?;
    let addrs: String = row.get(9)?;
    let caps: String = row.get(10)?;
    let power: String = row.get(11)?;
    let wake_info: String = row.get(12)?;
    let screen: String = row.get(13)?;
    Ok(PeerRecord {
        id: DeviceId(id),
        info: DeviceInfo {
            name: row.get(1)?,
            kind: kind_from_str(&kind),
            os: row.get(3)?,
            os_ver: row.get(4)?,
            model: row.get(5)?,
            accent: accent.and_then(|a| u32::try_from(a).ok()),
            screen: decode_screen(&screen),
            install_id: row.get(14)?,
            app: None,
        },
        paired_at: row.get(7)?,
        last_seen: row.get(8)?,
        // Skip entries that no longer parse instead of failing the whole read.
        last_addrs: addrs.split(',').filter_map(|a| a.parse().ok()).collect(),
        caps: caps.split(',').filter(|c| !c.is_empty()).map(str::to_owned).collect(),
        power: power_from_str(&power),
        wake_info: PcWakeInfo::from_storage_str(&wake_info),
    })
}

pub(super) fn power_to_str(power: PowerLevel) -> &'static str {
    match power {
        PowerLevel::Basic | PowerLevel::Unknown => "basic",
        PowerLevel::Assist => "assist",
        PowerLevel::Elevated => "elevated",
        PowerLevel::NotApplicable => "n/a",
    }
}

fn power_from_str(power: &str) -> PowerLevel {
    match power {
        "assist" => PowerLevel::Assist,
        "elevated" => PowerLevel::Elevated,
        "n/a" => PowerLevel::NotApplicable,
        _ => PowerLevel::Basic,
    }
}

pub(super) fn kind_to_str(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Phone => "phone",
        DeviceKind::Tablet => "tablet",
        DeviceKind::Desktop => "desktop",
        DeviceKind::Laptop => "laptop",
        DeviceKind::Server => "server",
        DeviceKind::Unknown => "unknown",
    }
}

pub(super) fn kind_from_str(kind: &str) -> DeviceKind {
    match kind {
        "phone" => DeviceKind::Phone,
        "tablet" => DeviceKind::Tablet,
        "desktop" => DeviceKind::Desktop,
        "laptop" => DeviceKind::Laptop,
        "server" => DeviceKind::Server,
        _ => DeviceKind::Unknown,
    }
}
