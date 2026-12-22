// SPDX-License-Identifier: MPL-2.0
//! Backup of a phone's contacts on a PC, as vCards (docs/protocol/backup.md
//! §2.3, #1591). Read-only, like the rest of the service: nothing here, on
//! either side, writes a contact.
//!
//! The phone writes each contact's vCard itself, so a person kept in several
//! accounts is one card with everything in it. Its answers carry a `mark` that
//! stands for the contacts as they are: a PC that has a backup sends it back,
//! and a phone where nothing changed says so without reading a contact.

use std::sync::Arc;

use nectarlink_protocol::{
    Envelope, ErrorCode, MAX_FRAME_LEN,
    messages::{BackupCard, BackupContacts, BackupContactsGet, backup, types},
};

use super::{FRAME_MARGIN, LIST_TIMEOUT};
use crate::{Error, Result, node::Shared, session::Session};

/// The device toggle that allows a backup of contacts. Off by default; the
/// one that shares contacts has to be on too.
pub const TOGGLE: &str = "contacts_backup";

/// Contacts asked for per page: the phone writes each one's vCard for it.
const PAGE: u32 = 100;
/// More than this many bytes of contacts isn't an address book.
const MAX_BOOK_BYTES: usize = 256 * 1024 * 1024;
/// More pages than this either, whatever is on them.
const MAX_PAGES: usize = 20_000;

fn both_on(shared: &Shared, session: &Session) -> bool {
    shared.toggle_on(&session.peer, TOGGLE) && shared.toggle_on(&session.peer, crate::contacts::TOGGLE)
}

// ---- A PC asking ----

/// A page of the phone's contacts after its number `after` for the last one.
/// Cards that aren't whole vCards are left out and counted.
pub(crate) async fn page(
    shared: &Shared,
    session: &Session,
    after: i64,
    seen: Option<String>,
) -> Result<BackupContacts> {
    if !both_on(shared, session) {
        return Err(Error::Denied);
    }
    if !shared.offers(&session.peer, backup::CONTACTS).unwrap_or(false) {
        return Err(Error::Unsupported);
    }
    let get = BackupContactsGet { after: after.max(0), limit: PAGE, seen };
    if !get.is_valid() {
        return Err(Error::Protocol("invalid contacts page".into()));
    }
    let env = Envelope::new(types::BACKUP_CONTACTS, &get)?;
    let mut page: BackupContacts =
        session.request(env, LIST_TIMEOUT).await?.expect_body(types::BACKUP_CONTACTS)?;
    let mut last = get.after;
    let in_order = page.cards.iter().all(|c| std::mem::replace(&mut last, c.id) < c.id);
    if !in_order
        || page.cards.len() > get.limit as usize
        || page.next.is_some_and(|next| next < last || next <= get.after)
    {
        return Err(Error::Protocol("invalid contacts page".into()));
    }
    let sent = page.cards.len();
    page.cards.retain(BackupCard::is_valid);
    page.left_out = page.left_out.saturating_add((sent - page.cards.len()) as u32);
    page.mark = page.mark.filter(|mark| !mark.is_empty() && mark.len() <= backup::MAX_MARK_BYTES);
    Ok(page)
}

/// All of a phone's contacts.
#[derive(Clone, PartialEq, Eq)]
pub struct Book {
    /// Each contact's vCard, in the phone's order.
    pub cards: Vec<Vec<u8>>,
    /// Stands for the contacts as they were when reading them began.
    pub mark: Option<String>,
    /// Contacts the phone couldn't read, or too large to send.
    pub left_out: u32,
}

/// Never prints who is in it (protocol v0 §11).
impl std::fmt::Debug for Book {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Book").field("cards", &self.cards.len()).field("left_out", &self.left_out).finish()
    }
}

impl Book {
    /// The contacts as one vCard file: the cards one after the other.
    pub fn to_vcf(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.cards.iter().map(|c| c.len() + 2).sum());
        for card in &self.cards {
            out.extend_from_slice(card.trim_ascii());
            out.extend_from_slice(b"\r\n");
        }
        out
    }

    /// The same for the same contacts, whatever order the phone gives them in:
    /// it numbers them anew when it joins or splits people.
    pub fn digest(&self) -> String {
        let mut cards: Vec<[u8; 32]> =
            self.cards.iter().map(|card| *blake3::hash(card.trim_ascii()).as_bytes()).collect();
        cards.sort_unstable();
        blake3::hash(&cards.concat()).to_hex().to_string()
    }
}

/// Reads all of `peer`'s contacts; `progress` hears how many so far. `None`
/// when nothing changed since the backup whose [`Book::mark`] is `seen`.
pub async fn read(
    node: &crate::Node,
    peer: crate::DeviceId,
    mut seen: Option<String>,
    mut progress: impl FnMut(usize),
) -> Result<Option<Book>> {
    let asked = seen.is_some();
    let mut book = Book { cards: Vec::new(), mark: None, left_out: 0 };
    let (mut after, mut bytes) = (0, 0usize);
    for n in 0..MAX_PAGES {
        let page = node.backup_contacts(peer, after, seen.take()).await?;
        if n == 0 {
            if page.same && asked {
                return Ok(None);
            }
            book.mark = page.mark;
        }
        book.left_out = book.left_out.saturating_add(page.left_out);
        bytes = bytes.saturating_add(page.cards.iter().map(|c| c.card.len()).sum());
        if bytes > MAX_BOOK_BYTES {
            return Err(Error::TooLarge);
        }
        book.cards.extend(page.cards.into_iter().map(|c| c.card));
        progress(book.cards.len());
        match page.next {
            Some(next) => after = next,
            None => return Ok(Some(book)),
        }
    }
    Err(Error::TooLarge)
}

// ---- The phone answering ----

pub(super) async fn answer(shared: &Arc<Shared>, session: &Session, env: &Envelope) -> Result<Envelope> {
    if !shared.we_offer(backup::CONTACTS) {
        return Ok(Envelope::error(ErrorCode::Unsupported, "this phone doesn't share a contacts backup"));
    }
    if !both_on(shared, session) {
        return Ok(Envelope::error(ErrorCode::Denied, "the contacts backup is off for this device"));
    }
    // Everyone in the phone, new ones too: it goes on once the phone is back.
    if shared.away_since(&session.peer).is_some() {
        return Ok(crate::proximity::away());
    }
    let get: BackupContactsGet = env.body()?;
    if !get.is_valid() {
        return Ok(Envelope::error(ErrorCode::BadMessage, "invalid page"));
    }
    let platform = shared.platform.clone();
    let result = tokio::task::spawn_blocking(move || {
        match platform.backup_contacts(get.after, get.limit, get.seen.as_deref())? {
            None => Ok(Envelope::error(ErrorCode::Unsupported, "this phone doesn't allow reading contacts")),
            Some(page) => fit_page(page, get.limit),
        }
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    Ok(result.unwrap_or_else(|reason| {
        tracing::warn!(reason, t = env.t, "a backup request failed");
        Envelope::error(ErrorCode::Internal, "the phone couldn't do it")
    }))
}

/// The envelope for as many of the page's cards as fit in a frame: the last
/// ones wait for the next page. Any that can't be sent at all are counted.
fn fit_page(mut page: BackupContacts, limit: u32) -> std::result::Result<Envelope, String> {
    if page.same {
        page = BackupContacts { same: true, mark: page.mark, ..BackupContacts::default() };
    }
    let read = page.cards.len();
    page.cards.retain(BackupCard::is_valid);
    page.left_out = page.left_out.saturating_add((read - page.cards.len()) as u32);
    loop {
        let env = Envelope::new(types::BACKUP_CONTACTS, &page).map_err(|e| e.to_string())?;
        let fits = env.to_cbor().len() + FRAME_MARGIN <= MAX_FRAME_LEN;
        if fits && page.cards.len() <= limit as usize {
            return Ok(env);
        }
        // Two cards always fit (MAX_CARD_BYTES), so this page still moves on.
        let keep = (page.cards.len() - page.cards.len().div_ceil(4)).min(limit as usize);
        page.cards.truncate(keep);
        let Some(last) = page.cards.last() else { return Err("a page is too large to send".into()) };
        page.next = Some(last.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: i64, fill: usize) -> BackupCard {
        let card = format!("BEGIN:VCARD\r\nVERSION:2.1\r\nNOTE:{}\r\nEND:VCARD\r\n", "x".repeat(fill));
        BackupCard { id, card: card.into_bytes() }
    }

    #[test]
    fn only_a_whole_vcard_counts_as_one() {
        assert!(card(1, 0).is_valid());
        assert!(!card(0, 0).is_valid());
        assert!(!card(1, backup::MAX_CARD_BYTES).is_valid());
        for bad in ["", "BEGIN:VCARD", "END:VCARD", "BEGIN:VCARD\r\nFN:A\r\n", "BEGIN:VCARD\0\r\nEND:VCARD"] {
            assert!(!BackupCard { id: 1, card: bad.into() }.is_valid(), "{bad:?}");
        }
    }

    #[test]
    fn a_page_too_large_for_a_frame_leaves_the_last_ones_for_the_next() {
        let cards: Vec<_> = (1..=8).map(|id| card(id, 200 * 1024)).collect();
        let page = BackupContacts { cards, mark: Some("m".into()), ..BackupContacts::default() };
        let env = fit_page(page, 100).unwrap();
        assert!(env.to_cbor().len() <= MAX_FRAME_LEN);
        let sent: BackupContacts = env.body().unwrap();
        assert!(!sent.cards.is_empty() && sent.cards.len() < 8);
        assert_eq!(sent.next, sent.cards.last().map(|c| c.id));
        assert_eq!((sent.left_out, sent.mark.as_deref()), (0, Some("m")));
    }

    #[test]
    fn a_page_keeps_where_it_got_to_when_nobody_on_it_could_be_read() {
        let broken = BackupCard { id: 4, card: b"nothing".to_vec() };
        let page = BackupContacts { cards: vec![broken], next: Some(4), ..BackupContacts::default() };
        let sent: BackupContacts = fit_page(page, 100).unwrap().body().unwrap();
        assert_eq!((sent.cards.len(), sent.next, sent.left_out), (0, Some(4), 1));
    }

    #[test]
    fn the_digest_is_the_same_in_any_order_and_the_file_holds_every_card() {
        let book = |ids: &[usize]| Book {
            cards: ids.iter().map(|n| card(1, *n).card).collect(),
            mark: None,
            left_out: 0,
        };
        assert_eq!(book(&[1, 2, 3]).digest(), book(&[3, 1, 2]).digest());
        assert_ne!(book(&[1, 2, 3]).digest(), book(&[1, 2]).digest());
        assert_ne!(book(&[1]).digest(), book(&[2]).digest());
        let vcf = String::from_utf8(book(&[1, 2]).to_vcf()).unwrap();
        assert_eq!(vcf.matches("BEGIN:VCARD\r\n").count(), 2);
        assert_eq!(vcf.matches("END:VCARD\r\n").count(), 2);
        assert!(!vcf.contains("\r\n\r\n"));
    }

    #[test]
    fn nobody_is_named_in_a_debug_line() {
        let card = BackupCard { id: 3, card: b"BEGIN:VCARD\r\nFN:Ada\r\nEND:VCARD".to_vec() };
        let book = Book { cards: vec![card.card.clone()], mark: None, left_out: 0 };
        let page = BackupContacts { cards: vec![card], ..BackupContacts::default() };
        assert!(!format!("{page:?} {book:?}").contains("Ada"));
    }
}
