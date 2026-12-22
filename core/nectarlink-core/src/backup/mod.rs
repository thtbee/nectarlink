// SPDX-License-Identifier: MPL-2.0
//! Backup of a phone's texts, picture messages and call history on a PC
//! (docs/protocol/backup.md, #755). Read-only: nothing is written to or
//! deleted from the phone.
//!
//! The PC pages through each set with `backup.list` and keeps every row it
//! hasn't seen before in an encrypted [`Vault`]: a row is known by a keyed hash
//! of what it says (who, when, what), never by the phone's own number for it,
//! which another phone or a restored one reuses. A picture message's
//! attachments are fetched (`backup.part`) only when the message is new, so
//! each backup after the first reads little more than the lists.
//!
//! [`export`] writes the whole backup out as one JSON file the user keeps.
//!
//! The phone's contacts are a backup of their own (#1591), with their own
//! switch: [`read_contacts`] gets them all as vCards, for a file.

mod contacts;
mod export;
mod vault;

use std::sync::Arc;

pub(crate) use contacts::page as contacts_page;
pub use contacts::{Book, TOGGLE as CONTACTS_TOGGLE, read as read_contacts};
pub use export::{EXPORT_FORMAT, EXPORT_VERSION, export, export_part_path};
pub use nectarlink_protocol::messages::{
    BackupCard, BackupColumns, BackupContacts, BackupPartRow, BackupRow, BackupSet,
    backup::{CONTACTS, CONTACTS_SHOW, MAX_CARD_BYTES, MAX_CHUNK, MAX_PAGE, MAX_PART_BYTES, READ, SHOW},
};
use nectarlink_protocol::{
    Envelope, ErrorCode, MAX_FRAME_LEN, ProtocolError,
    messages::{BackupList, BackupListGet, BackupPartData, BackupPartGet, backup, types},
};
pub use vault::{Counts, StoredItem, StoredPart, Vault, VaultError};

use crate::{Error, Result, node::Shared, session::Session};

/// The device toggle that allows a backup between two devices. Off by default.
pub const TOGGLE: &str = "backup";

/// Rows asked for per page.
const PAGE: u32 = 200;
/// Room left in a frame for the envelope around a page.
const FRAME_MARGIN: usize = 4 * 1024;
/// How long a PC waits for a page or a piece of an attachment: the phone reads
/// hundreds of rows and their picture messages' addresses and parts.
const LIST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// The device toggle a set also needs, on both devices: the one that shares
/// texts, or the one that shares calls.
pub fn set_toggle(set: BackupSet) -> &'static str {
    match set {
        BackupSet::Sms | BackupSet::Mms => crate::sms::TOGGLE,
        BackupSet::Calls => crate::calls::TOGGLE,
    }
}

// ---- A PC asking ----

fn allowed(shared: &Shared, session: &Session, set: BackupSet) -> Result<()> {
    if !shared.toggle_on(&session.peer, TOGGLE) || !shared.toggle_on(&session.peer, set_toggle(set)) {
        return Err(Error::Denied);
    }
    if !shared.offers(&session.peer, READ).unwrap_or(false) {
        return Err(Error::Unsupported);
    }
    Ok(())
}

/// Up to `limit` rows of `set` after the phone's row number `after`, in
/// increasing order; none once there are no more. `Unsupported` when the
/// phone may not read that set (Android doesn't allow it).
pub(crate) async fn list(
    shared: &Shared,
    session: &Session,
    set: BackupSet,
    after: i64,
    limit: u32,
) -> Result<Vec<BackupRow>> {
    allowed(shared, session, set)?;
    let get = BackupListGet { set, after: after.max(0), limit: limit.clamp(1, backup::MAX_PAGE) };
    let env = Envelope::new(types::BACKUP_LIST, &get)?;
    let BackupList { rows } = session.request(env, LIST_TIMEOUT).await?.expect_body(types::BACKUP_LIST)?;
    if !rows_in_order(&rows, get.after) || rows.len() > get.limit as usize {
        return Err(Error::Protocol("invalid backup page".into()));
    }
    Ok(rows)
}

/// Whether every row checks out and their numbers rise from past `after`.
fn rows_in_order(rows: &[BackupRow], after: i64) -> bool {
    let mut last = after;
    rows.iter().all(|row| {
        let ok = row.is_valid() && row.id > last;
        last = row.id;
        ok
    })
}

/// A picture message's attachment from `offset` on: its whole size, and the
/// next bytes (none past the end). `TooLarge` for one over
/// [`MAX_PART_BYTES`], which isn't backed up; `NotFound` for one the phone
/// couldn't read (gone, or its file unreadable).
pub(crate) async fn part(shared: &Shared, session: &Session, id: i64, offset: u64) -> Result<(u64, Vec<u8>)> {
    allowed(shared, session, BackupSet::Mms)?;
    let get = BackupPartGet { id, offset };
    if !get.is_valid() {
        return Err(Error::Protocol("invalid attachment".into()));
    }
    let env = Envelope::new(types::BACKUP_PART, &get)?;
    let data: BackupPartData = match session.request(env, LIST_TIMEOUT).await?.expect_body(types::BACKUP_PART)
    {
        Ok(data) => data,
        Err(ProtocolError::Remote { code: ErrorCode::FrameTooLarge, .. }) => return Err(Error::TooLarge),
        Err(ProtocolError::Remote { code: ErrorCode::Internal | ErrorCode::NotFound, .. }) => {
            return Err(Error::NotFound);
        }
        Err(e) => return Err(e.into()),
    };
    if data.size > backup::MAX_PART_BYTES {
        return Err(Error::TooLarge);
    }
    if !data.is_valid() || offset.saturating_add(data.data.len() as u64) > data.size {
        return Err(Error::Protocol("invalid attachment piece".into()));
    }
    Ok((data.size, data.data))
}

// ---- The phone answering ----

/// Handles `backup.*`. Returns false for other types.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let answered = match env.t.as_str() {
        types::BACKUP_LIST | types::BACKUP_PART => answer(shared, session, env).await,
        types::BACKUP_CONTACTS => contacts::answer(shared, session, env).await,
        _ => return Ok(false),
    };
    let reply = answered.unwrap_or_else(|e| {
        tracing::debug!(error = %e, "bad backup request");
        Envelope::error(ErrorCode::BadMessage, "invalid request")
    });
    session.send(reply.reply_to(env.id)).await?;
    Ok(true)
}

async fn answer(shared: &Arc<Shared>, session: &Session, env: &Envelope) -> Result<Envelope> {
    if !shared.we_offer(READ) {
        return Ok(Envelope::error(ErrorCode::Unsupported, "this phone doesn't share a backup"));
    }
    let set = if env.t == types::BACKUP_LIST { env.body::<BackupListGet>()?.set } else { BackupSet::Mms };
    if !shared.toggle_on(&session.peer, TOGGLE) || !shared.toggle_on(&session.peer, set_toggle(set)) {
        return Ok(Envelope::error(ErrorCode::Denied, "backup is off for this device"));
    }
    // It reads texts and calls by row, new ones too: it goes on once the phone is back.
    if shared.away_since(&session.peer).is_some() {
        return Ok(crate::proximity::away());
    }
    let platform = shared.platform.clone();
    let result = if env.t == types::BACKUP_LIST {
        let get: BackupListGet = env.body()?;
        if !get.is_valid() {
            return Ok(Envelope::error(ErrorCode::BadMessage, "invalid page"));
        }
        tokio::task::spawn_blocking(move || match platform.backup_rows(get.set, get.after, get.limit)? {
            None => Ok(Envelope::error(ErrorCode::Unsupported, "this phone doesn't allow reading these")),
            Some(rows) => fit_page(page_after(rows, get.after, get.limit)),
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()))
    } else {
        let get: BackupPartGet = env.body()?;
        if !get.is_valid() {
            return Ok(Envelope::error(ErrorCode::BadMessage, "invalid attachment"));
        }
        tokio::task::spawn_blocking(move || {
            let (size, data) = platform.backup_part(get.id, get.offset, backup::MAX_CHUNK as u32)?;
            if size > backup::MAX_PART_BYTES {
                return Ok(Envelope::error(ErrorCode::FrameTooLarge, "too large"));
            }
            let body = BackupPartData { size, data };
            if !body.is_valid() || get.offset.saturating_add(body.data.len() as u64) > size {
                return Err("the attachment piece didn't check out".to_owned());
            }
            Envelope::new(types::BACKUP_PART, &body).map_err(|e| e.to_string())
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()))
    };
    Ok(result.unwrap_or_else(|reason| {
        tracing::warn!(reason, t = env.t, "a backup request failed");
        Envelope::error(ErrorCode::Internal, "the phone couldn't do it")
    }))
}

/// The platform's rows as a page: past `after`, in increasing order, at most
/// `limit`, each cut to what a row may hold.
fn page_after(mut rows: Vec<BackupRow>, after: i64, limit: u32) -> Vec<BackupRow> {
    rows.retain(|r| r.id > after);
    rows.sort_by_key(|r| r.id);
    rows.dedup_by_key(|r| r.id);
    rows.truncate(limit as usize);
    rows.into_iter().map(sanitize_row).collect()
}

/// A row cut to what the protocol allows: columns with an empty or overlong
/// name or an overlong value are left out, and so are extra columns,
/// addresses and parts.
fn sanitize_row(mut row: BackupRow) -> BackupRow {
    fn columns(cols: BackupColumns) -> BackupColumns {
        cols.into_iter()
            .filter(|(name, value)| {
                (1..=backup::MAX_COLUMN_NAME).contains(&name.len())
                    && !name.chars().any(char::is_control)
                    && value.len() <= backup::MAX_VALUE_BYTES
            })
            .take(backup::MAX_COLUMNS)
            .collect()
    }
    row.cols = columns(row.cols);
    row.addrs.truncate(backup::MAX_ENTRIES);
    row.addrs = row.addrs.into_iter().map(columns).collect();
    row.parts.retain(|p| p.id > 0);
    row.parts.truncate(backup::MAX_ENTRIES);
    for part in &mut row.parts {
        part.cols = columns(std::mem::take(&mut part.cols));
    }
    row
}

/// The envelope for as many of `rows` (in increasing order) as fit in a
/// frame, dropping the last ones. A first row too large on its own loses its
/// largest values until it fits, so a page always moves the backup on.
fn fit_page(mut rows: Vec<BackupRow>) -> std::result::Result<Envelope, String> {
    let wrap = |rows: Vec<BackupRow>| Envelope::new(types::BACKUP_LIST, &BackupList { rows });
    let fits = |env: &Envelope| env.to_cbor().len() + FRAME_MARGIN <= MAX_FRAME_LEN;
    loop {
        let env = wrap(rows.clone()).map_err(|e| e.to_string())?;
        if fits(&env) {
            return Ok(env);
        }
        if rows.len() > 1 {
            let keep = rows.len() - rows.len().div_ceil(4);
            rows.truncate(keep.max(1));
            continue;
        }
        let Some(row) = rows.first_mut() else { return Ok(env) };
        if !drop_largest_value(row) {
            return Err("a row is too large to send".into());
        }
    }
}

/// Leaves out the row's largest column value (its own, an address's or a
/// part's). False when there's nothing left to leave out.
fn drop_largest_value(row: &mut BackupRow) -> bool {
    let mut largest: Option<(usize, usize, String)> = None;
    let tables = std::iter::once(&row.cols).chain(row.addrs.iter()).chain(row.parts.iter().map(|p| &p.cols));
    for (table, cols) in tables.enumerate() {
        for (name, value) in cols {
            if largest.as_ref().is_none_or(|(_, len, _)| value.len() > *len) {
                largest = Some((table, value.len(), name.clone()));
            }
        }
    }
    let Some((table, _, name)) = largest else { return false };
    let addrs = row.addrs.len();
    match table {
        0 => row.cols.remove(&name),
        t if t <= addrs => row.addrs[t - 1].remove(&name),
        t => row.parts[t - 1 - addrs].cols.remove(&name),
    };
    true
}

// ---- A whole backup ----

/// What one backup did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunReport {
    /// Rows new to the backup, by set.
    pub added: Counts,
    /// Sets left out: the phone doesn't allow reading them, or they're off.
    pub skipped: Vec<BackupSet>,
    /// Picture messages with an attachment that couldn't be read this time: asked for
    /// again in the next few backups.
    pub unread: u32,
    /// Sets that stopped partway (the phone failed or answered wrongly):
    /// tried again next time. The others still ran.
    pub failed: Vec<BackupSet>,
}

impl RunReport {
    /// Every set ran to its end.
    pub fn complete(&self) -> bool {
        self.failed.is_empty()
    }
}

/// Where a backup is, for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub set: BackupSet,
    /// Rows of the set looked at so far.
    pub seen: u64,
    /// Of them, new to the backup.
    pub added: u64,
}

/// Backs up `peer`'s texts, picture messages and call history into `vault`:
/// every row it doesn't have yet. `progress` hears after each page.
///
/// A set the phone fails on is left in [`RunReport::failed`] and the others
/// still run; only losing the phone (`Offline`) or the backup's own file
/// stops it all. The last backup's time moves on only when every set ran.
pub async fn run(
    node: &crate::Node,
    peer: crate::DeviceId,
    vault: &mut Vault,
    mut progress: impl FnMut(Progress),
) -> Result<RunReport> {
    let mut report = RunReport::default();
    for set in BackupSet::ALL {
        match run_set(node, peer, vault, set, &mut report, &mut progress).await {
            Ok(()) => {}
            Err(Error::Offline | Error::NotPaired) => return Err(Error::Offline),
            Err(e @ Error::Storage(_)) => return Err(e),
            Err(e) => {
                tracing::warn!(error = %e, set = set.as_str(), "a set of the backup stopped partway");
                report.failed.push(set);
            }
        }
    }
    if report.complete() {
        vault.set_last_backup(now_ms()).map_err(vault_error)?;
    }
    Ok(report)
}

/// Backs up one set, page by page.
async fn run_set(
    node: &crate::Node,
    peer: crate::DeviceId,
    vault: &mut Vault,
    set: BackupSet,
    report: &mut RunReport,
    progress: &mut impl FnMut(Progress),
) -> Result<()> {
    let mut after = 0i64;
    let mut seen = 0u64;
    let mut added = 0u64;
    loop {
        let rows = match node.backup_list(peer, set, after, PAGE).await {
            Ok(rows) => rows,
            Err(Error::Unsupported | Error::Denied) if after == 0 => {
                report.skipped.push(set);
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let Some(last) = rows.last() else { return Ok(()) };
        after = last.id;
        // Texts and calls are kept a page at a time, in one write.
        let mut fresh = Vec::new();
        for row in rows {
            seen += 1;
            let item = StoredItem::from_row(set, &row);
            let id = vault.identity(set, &item);
            if vault.has(&id).map_err(vault_error)? {
                if set != BackupSet::Mms {
                    continue;
                }
                // Parts the phone couldn't read in an earlier backup: once more.
                let wanted = vault.missing(&id).map_err(vault_error)?;
                if wanted.is_empty() {
                    continue;
                }
                match fetch_parts(node, peer, &row, Some(&wanted)).await {
                    Ok(Fetched { parts, missing }) => {
                        vault.fill_parts(set, &id, &parts).map_err(vault_error)?;
                        vault.note_missing(&id, &missing).map_err(vault_error)?;
                        report.unread += u32::from(!missing.is_empty());
                    }
                    Err(e @ (Error::Offline | Error::NotPaired)) => return Err(e),
                    Err(e) => {
                        tracing::debug!(error = %e, "a picture message's missing parts couldn't be read");
                        report.unread += 1;
                    }
                }
                continue;
            }
            if set != BackupSet::Mms {
                fresh.push((id, item));
                continue;
            }
            let Fetched { parts, missing } = match fetch_parts(node, peer, &row, None).await {
                Ok(fetched) => fetched,
                Err(e @ (Error::Offline | Error::NotPaired)) => return Err(e),
                Err(e) => {
                    tracing::debug!(error = %e, "a picture message's attachments couldn't be read");
                    report.unread += 1;
                    continue;
                }
            };
            if vault.add(set, &id, &item, &parts).map_err(vault_error)? {
                added += 1;
                report.added.add(set, 1);
                vault.note_missing(&id, &missing).map_err(vault_error)?;
                report.unread += u32::from(!missing.is_empty());
            }
        }
        if !fresh.is_empty() {
            let new = vault.add_all(set, &fresh).map_err(vault_error)?;
            added += new;
            report.added.add(set, new);
        }
        progress(Progress { set, seen, added });
    }
}

/// What [`fetch_parts`] got: each part's bytes, by its place in the message.
struct Fetched {
    parts: Vec<(usize, Vec<u8>)>,
    /// The parts the phone couldn't read this time.
    missing: Vec<usize>,
}

/// The bytes of each of a picture message's parts that has some, or only of those
/// `wanted`. A part that is too large is left out, and one the phone can't read
/// (`NotFound`: gone, or its provider busy for a moment) is reported as missing; the
/// message is kept without their bytes. Anything else (the phone gone, a wrong answer)
/// fails the message, to be tried again next time.
async fn fetch_parts(
    node: &crate::Node,
    peer: crate::DeviceId,
    row: &BackupRow,
    wanted: Option<&[usize]>,
) -> Result<Fetched> {
    let mut out = Fetched { parts: Vec::new(), missing: Vec::new() };
    for (index, part) in row.parts.iter().enumerate() {
        if !vault::part_has_data(&part.cols) || wanted.is_some_and(|w| !w.contains(&index)) {
            continue;
        }
        let mut data = Vec::new();
        loop {
            let (size, chunk) = match node.backup_part(peer, part.id, data.len() as u64).await {
                Ok(piece) => piece,
                // Too large to back up: the message is kept without its bytes.
                Err(Error::TooLarge) if data.is_empty() => {
                    data.clear();
                    break;
                }
                Err(Error::NotFound) => {
                    tracing::debug!(part = index, "a picture message's part couldn't be read this time");
                    out.missing.push(index);
                    data.clear();
                    break;
                }
                Err(e) => return Err(e),
            };
            if chunk.is_empty() {
                if (data.len() as u64) < size {
                    return Err(Error::Protocol("the attachment ended early".into()));
                }
                break;
            }
            data.extend_from_slice(&chunk);
            if data.len() as u64 >= size {
                break;
            }
        }
        if !data.is_empty() {
            out.parts.push((index, data));
        }
    }
    Ok(out)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn vault_error(e: VaultError) -> Error {
    Error::Storage(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cols(pairs: &[(&str, &str)]) -> BackupColumns {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    fn row(id: i64, body: &str) -> BackupRow {
        BackupRow { id, cols: cols(&[("body", body), ("date", "1")]), addrs: Vec::new(), parts: Vec::new() }
    }

    #[test]
    fn a_page_keeps_rows_past_the_cursor_in_order_once_each() {
        let page = page_after(vec![row(9, "c"), row(3, "a"), row(5, "b"), row(5, "b"), row(1, "old")], 2, 2);
        assert_eq!(page.iter().map(|r| r.id).collect::<Vec<_>>(), vec![3, 5]);
    }

    #[test]
    fn a_row_is_cut_to_what_the_protocol_allows() {
        let mut big = row(1, "x");
        big.cols.insert(String::new(), "empty name".into());
        big.cols.insert("bad\nname".into(), "y".into());
        big.cols.insert("huge".into(), "z".repeat(backup::MAX_VALUE_BYTES + 1));
        big.addrs = vec![BackupColumns::new(); backup::MAX_ENTRIES + 3];
        big.parts = vec![
            BackupPartRow { id: 0, cols: BackupColumns::new() },
            BackupPartRow { id: 4, cols: cols(&[("ct", "image/png")]) },
        ];
        let cut = sanitize_row(big);
        assert!(cut.is_valid());
        assert_eq!(cut.cols.keys().cloned().collect::<Vec<_>>(), vec!["body", "date"]);
        assert_eq!(cut.addrs.len(), backup::MAX_ENTRIES);
        assert_eq!(cut.parts.len(), 1);
    }

    #[test]
    fn a_full_page_is_cut_to_fit_a_frame_keeping_the_first_rows() {
        let rows: Vec<BackupRow> = (1..=40).map(|i| row(i, &"x".repeat(60_000))).collect();
        let env = fit_page(rows).unwrap();
        assert!(env.to_cbor().len() <= MAX_FRAME_LEN);
        let BackupList { rows } = env.body().unwrap();
        assert!(rows.len() > 5 && rows.len() < 40, "{}", rows.len());
        assert_eq!(rows[0].id, 1, "the backup moves on from the start");
        assert!(rows_in_order(&rows, 0));
    }

    #[test]
    fn a_row_too_large_for_a_frame_still_moves_the_backup_on() {
        let mut huge = row(7, "hello");
        for i in 0..8 {
            huge.cols.insert(format!("extra{i}"), "y".repeat(backup::MAX_VALUE_BYTES));
        }
        let env = fit_page(vec![huge, row(8, "next")]).unwrap();
        assert!(env.to_cbor().len() <= MAX_FRAME_LEN);
        let BackupList { rows } = env.body().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, 7);
        assert_eq!(rows[0].cols.get("body").map(String::as_str), Some("hello"), "small values stay");
    }

    #[test]
    fn a_page_out_of_order_or_from_before_the_cursor_is_refused() {
        assert!(rows_in_order(&[row(3, "a"), row(4, "b")], 2));
        assert!(!rows_in_order(&[row(4, "a"), row(3, "b")], 0));
        assert!(!rows_in_order(&[row(2, "a")], 2));
        assert!(!rows_in_order(&[row(5, "a"), row(5, "b")], 0));
        assert!(rows_in_order(&[], 9));
    }

    #[test]
    fn texts_need_the_messages_switch_and_calls_the_calls_switch() {
        assert_eq!(set_toggle(BackupSet::Sms), "messages");
        assert_eq!(set_toggle(BackupSet::Mms), "messages");
        assert_eq!(set_toggle(BackupSet::Calls), "calls");
    }
}
