// SPDX-License-Identifier: MPL-2.0
//! Photos and gallery (docs/protocol/photos.md): a phone announces each new
//! photo or screenshot to PCs with a preview, lists its albums and items,
//! serves thumbnails in batches, and sends full photos or videos (as a files
//! transfer) when a PC asks for them.

use std::{
    collections::HashMap,
    io::SeekFrom,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, UNIX_EPOCH},
};

use bytes::Bytes;
use iroh::endpoint::{RecvStream, SendStream, VarInt};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, ProtocolError,
    messages::{
        PhotoAlbum, PhotoAlbumsGet, PhotoAlbumsList, PhotoBackupNow, PhotoBackupState, PhotoDelete, PhotoGet,
        PhotoItem, PhotoItems, PhotoListGet, PhotoNew, PhotoRead, PhotoReadMeta, PhotoSending, PhotoThumb,
        PhotoThumbsGet, PhotoThumbsList, PhotosChanged, PhotosDeleted, StreamHeader, is_valid_photo_id,
        photos, types,
    },
    read_frame, write_frame,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt};

use crate::{
    Error, Result,
    events::NodeEvent,
    node::Shared,
    session::Session,
    transfer::{FileSource, PhotoFiles, safe_file_name},
};

/// How long a phone may take to answer: reading a library with tens of
/// thousands of photos, or one whose pictures are in the cloud, takes far
/// longer than other requests. A connection that ends doesn't wait for it.
const PHOTOS_TIMEOUT: Duration = Duration::from_secs(60);

/// The device toggle that allows photos and gallery access for a device.
pub(crate) const TOGGLE: &str = "photos";

impl Shared {
    /// PCs that show photos and are allowed them, now: not one the phone is
    /// away from while it holds what's new.
    fn photo_targets(&self) -> Vec<Arc<Session>> {
        self.live_sessions()
            .into_iter()
            .filter(|s| self.photo_target(s) && !self.holds_new_things(s))
            .collect()
    }

    fn photo_target(&self, session: &Session) -> bool {
        let peer = &session.peer;
        self.is_desktop(peer)
            && self.toggle_on(peer, TOGGLE)
            && self.store.get_peer(peer).ok().flatten().is_some_and(|p| p.caps.contains(photos::SHOW))
    }

    /// The phone is back near `session`'s PC: its photos can be read again,
    /// the ones taken since too.
    pub(crate) async fn send_photos_changed(&self, session: &Session) {
        if self.photo_target(session)
            && let Ok(env) = Envelope::new(types::PHOTOS_CHANGED, &PhotosChanged {})
        {
            let _ = session.send(env).await;
        }
    }

    pub(crate) async fn photo_taken(&self, photo: PhotoNew) -> Result<()> {
        // An oversized preview costs the preview, not the photo.
        let Some(photo) = photo.with_valid_thumb() else {
            return Err(Error::Protocol("invalid photo".into()));
        };
        let env = Envelope::new(types::PHOTOS_NEW, &photo)?;
        for session in self.photo_targets() {
            let _ = session.send(env.clone()).await;
        }
        Ok(())
    }

    pub(crate) async fn photos_changed(&self) {
        let Ok(env) = Envelope::new(types::PHOTOS_CHANGED, &PhotosChanged {}) else { return };
        for session in self.photo_targets() {
            let _ = session.send(env.clone()).await;
        }
    }
}

// ---- A PC asking ----

fn allowed(shared: &Shared, peer: &DeviceId) -> Result<()> {
    if shared.toggle_on(peer, TOGGLE) { Ok(()) } else { Err(Error::Denied) }
}

/// Lists a phone's photo and video albums (`photos.albums`).
pub(crate) async fn albums(shared: &Shared, session: &Session) -> Result<Vec<PhotoAlbum>> {
    allowed(shared, &session.peer)?;
    let env = Envelope::new(types::PHOTOS_ALBUMS, &PhotoAlbumsGet {})?;
    let PhotoAlbumsList { albums } =
        session.request(env, PHOTOS_TIMEOUT).await?.expect_body(types::PHOTOS_ALBUMS_LIST)?;
    Ok(sanitize_albums(albums))
}

/// Lists a phone's photos and videos (`photos.list`), newest first.
pub(crate) async fn list(
    shared: &Shared,
    session: &Session,
    album: Option<String>,
    before: Option<(i64, String)>,
    limit: u32,
) -> Result<PhotoItems> {
    allowed(shared, &session.peer)?;
    let album = album.map(|a| a.trim().to_owned()).filter(|a| !a.is_empty());
    let (before, before_id) = before.map_or((None, None), |(date, id)| (Some(date), Some(id)));
    let limit = limit.clamp(1, photos::MAX_PAGE);
    let env = Envelope::new(types::PHOTOS_LIST, &PhotoListGet { album, before, before_id, limit })?;
    let PhotoItems { items, limited } =
        session.request(env, PHOTOS_TIMEOUT).await?.expect_body(types::PHOTOS_ITEMS)?;
    let mut items = sanitize_items(items);
    items.truncate(limit as usize);
    Ok(PhotoItems { items, limited })
}

/// Moves photos and videos to a phone's trash (`photos.delete`), in as many
/// requests as it takes; returns how many went.
pub(crate) async fn delete(shared: &Shared, session: &Session, mut ids: Vec<String>) -> Result<u32> {
    allowed(shared, &session.peer)?;
    ids.retain(|id| is_valid_photo_id(id));
    let mut deleted = 0u32;
    for batch in ids.chunks(photos::MAX_THUMB_BATCH) {
        let env = Envelope::new(types::PHOTOS_DELETE, &PhotoDelete { ids: batch.to_vec() })?;
        let PhotosDeleted { count } =
            session.request(env, PHOTOS_TIMEOUT).await?.expect_body(types::PHOTOS_DELETED)?;
        if count as usize > batch.len() {
            return Err(Error::Protocol("invalid photo delete count".into()));
        }
        deleted = deleted.checked_add(count).ok_or(Error::TooLarge)?;
    }
    Ok(deleted)
}

/// Fetches small JPEG thumbnails for a batch of item IDs (`photos.thumbs`).
pub(crate) async fn thumbs(
    shared: &Shared,
    session: &Session,
    mut ids: Vec<String>,
) -> Result<Vec<PhotoThumb>> {
    allowed(shared, &session.peer)?;
    ids.retain(|id| is_valid_photo_id(id));
    ids.truncate(photos::MAX_THUMB_BATCH);
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let env = Envelope::new(types::PHOTOS_THUMBS, &PhotoThumbsGet { ids })?;
    let PhotoThumbsList { thumbs } =
        session.request(env, PHOTOS_TIMEOUT).await?.expect_body(types::PHOTOS_THUMBS_LIST)?;
    let mut thumbs = sanitize_thumbs(thumbs);
    thumbs.truncate(photos::MAX_THUMB_BATCH);
    Ok(thumbs)
}

/// Asks a phone for a photo or video; returns the transfer that brings it.
pub(crate) async fn fetch(shared: &Shared, session: &Session, id: String) -> Result<String> {
    fetch_many(shared, session, vec![id]).await
}

/// A part of a photo or video on a phone ([`crate::Node::photo_read`]).
#[derive(Clone, PartialEq, Eq)]
pub struct PhotoPart {
    /// The whole file's size.
    pub size: u64,
    /// The file's last change on the phone (Unix milliseconds, 0 when
    /// unknown). With another size or change than before, it's another file.
    pub modified: i64,
    pub data: Bytes,
}

impl std::fmt::Debug for PhotoPart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoPart")
            .field("size", &self.size)
            .field("modified", &self.modified)
            .field("bytes", &self.data.len())
            .finish()
    }
}

/// How long either side of a `photos/read` waits for the other to go on.
const READ_TIMEOUT: Duration = Duration::from_secs(20);
/// How long a PC waits for a phone's answer to `photos/read`. The phone may ask its user
/// first when it can't tell that it's near, and then still has to open the file.
const READ_ANSWER_TIMEOUT: Duration =
    Duration::from_millis(crate::proximity::tuning::ALLOW_ONCE_TIMEOUT_MS).saturating_add(READ_TIMEOUT);

/// Reads up to `length` bytes of the photo or video `id`, from `offset`.
pub(crate) async fn read(
    shared: &Shared,
    session: &Session,
    id: &str,
    offset: u64,
    length: u64,
) -> Result<PhotoPart> {
    allowed(shared, &session.peer)?;
    let read = PhotoRead { id: id.to_owned(), offset, length: length.min(photos::MAX_READ) };
    if !read.is_valid() {
        return Err(Error::Protocol("invalid photo ID".into()));
    }
    if !shared.offers(&session.peer, photos::STREAM)? {
        return Err(Error::Unsupported);
    }
    let (mut send, mut recv) = session.open_bi().await?;
    let header = StreamHeader { svc: photos::SERVICE.into(), op: photos::OP_READ.into(), v: photos::VERSION };
    write_frame(&mut send, &Envelope::new(types::STREAM, &header)?.to_cbor()).await?;
    write_frame(&mut send, &Envelope::new(types::PHOTOS_READ, &read)?.with_id(1).to_cbor()).await?;
    let _ = send.finish();
    let meta = read_answer(&mut recv).await?;
    if meta.length > read.length || meta.length > meta.size.saturating_sub(offset) {
        return Err(Error::Protocol("photos.read sent too much".into()));
    }
    let mut data = Vec::with_capacity(meta.length as usize);
    while (data.len() as u64) < meta.length {
        let left = meta.length as usize - data.len();
        match tokio::time::timeout(READ_TIMEOUT, recv.read_chunk(left)).await {
            Ok(Ok(Some(chunk))) => data.extend_from_slice(&chunk),
            // Cut short: the phone couldn't read it all, or the link went.
            Ok(Ok(None) | Err(_)) => return Err(Error::Offline),
            Err(_) => return Err(Error::Timeout),
        }
    }
    Ok(PhotoPart { size: meta.size, modified: meta.modified, data: data.into() })
}

/// The phone's answer to a `photos/read`, before the bytes.
async fn read_answer(recv: &mut (impl AsyncRead + Unpin)) -> Result<PhotoReadMeta> {
    let answer = tokio::time::timeout(READ_ANSWER_TIMEOUT, read_frame(recv));
    let reply = match answer.await.map_err(|_| Error::Timeout)?? {
        Some(bytes) => Envelope::from_cbor(&bytes)?,
        None => return Err(Error::Offline),
    };
    match reply.expect_body(types::PHOTOS_READ_META) {
        Err(ProtocolError::Remote { code: ErrorCode::Busy, .. }) => Err(Error::Busy),
        meta => Ok(meta?),
    }
}

/// Asks a phone for a photo to show, not to keep: one in a format not in
/// `shows` (lowercase extensions) comes as a JPEG, from a phone that can make
/// one. Older phones send it as it is.
pub(crate) async fn fetch_to_show(
    shared: &Shared,
    session: &Session,
    id: String,
    shows: Vec<String>,
) -> Result<String> {
    fetch_inner(shared, session, PhotoGet { ids: vec![id], shows, ..Default::default() }, false, None).await
}

/// Asks a phone for one or more photos or videos in a single transfer.
pub(crate) async fn fetch_many(shared: &Shared, session: &Session, ids: Vec<String>) -> Result<String> {
    fetch_many_to(shared, session, ids, None).await
}

/// Like [`fetch_many`], optionally saving directly into `save_to` so incoming
/// bytes are staged and space-checked on that volume.
pub(crate) async fn fetch_many_to(
    shared: &Shared,
    session: &Session,
    ids: Vec<String>,
    save_to: Option<std::path::PathBuf>,
) -> Result<String> {
    fetch_inner(shared, session, PhotoGet { ids, ..Default::default() }, false, save_to).await
}

/// Like [`fetch_many_to`], with HEIC photos made JPEG by a phone that can.
pub(crate) async fn fetch_many_as_jpeg_to(
    shared: &Shared,
    session: &Session,
    ids: Vec<String>,
    save_to: std::path::PathBuf,
) -> Result<String> {
    fetch_inner(shared, session, PhotoGet { ids, jpeg: true, ..Default::default() }, false, Some(save_to))
        .await
}

/// Asks for one item for a photo backup: like [`fetch_quietly`], and with
/// `live` a Live Photo brings its video too.
pub(crate) async fn fetch_for_backup(
    shared: &Shared,
    session: &Session,
    id: String,
    live: bool,
    save_to: std::path::PathBuf,
) -> Result<String> {
    let get = PhotoGet { ids: vec![id], backup: true, live, ..Default::default() };
    fetch_inner(shared, session, get, true, Some(save_to)).await
}

/// Like [`fetch_many`], but the transfer leaves nothing in the Timeline.
pub(crate) async fn fetch_quietly(shared: &Shared, session: &Session, ids: Vec<String>) -> Result<String> {
    fetch_inner(shared, session, PhotoGet { ids, ..Default::default() }, true, None).await
}

async fn fetch_inner(
    shared: &Shared,
    session: &Session,
    mut get: PhotoGet,
    quiet: bool,
    save_to: Option<std::path::PathBuf>,
) -> Result<String> {
    allowed(shared, &session.peer)?;
    get.ids.retain(|id| is_valid_photo_id(id));
    get.ids.truncate(photos::MAX_GET_ITEMS);
    if get.ids.is_empty() {
        return Err(Error::Protocol("no photo IDs requested".into()));
    }
    get.id = if get.ids.len() == 1 { get.ids[0].clone() } else { String::new() };
    let _pending_target = save_to.as_ref().map(|_| shared.begin_pending_photo_fetch(session.peer));
    let env = Envelope::new(types::PHOTOS_GET, &get)?;
    let reply = session.request(env, PHOTOS_TIMEOUT).await?;
    let PhotoSending { transfer } = reply.expect_body(types::PHOTOS_SENDING)?;
    if !nectarlink_protocol::messages::is_valid_transfer_id(&transfer) {
        return Err(Error::Protocol("invalid transfer id".into()));
    }
    expect_transfer(shared, session.peer, &transfer, quiet, save_to);
    drop(_pending_target);
    Ok(transfer)
}

/// Notes what the transfer `id` is for that `peer` just said brings the photos. Its
/// offer and its cancel come on their own, and can be here before this.
pub(crate) fn expect_transfer(
    shared: &Shared,
    peer: DeviceId,
    id: &str,
    quiet: bool,
    save_to: Option<std::path::PathBuf>,
) {
    if let Some(dir) = save_to {
        shared.set_incoming_save_to(peer, id, dir);
    }
    if quiet {
        crate::transfer::mark_quiet_transfer(shared, peer, id);
    } else {
        crate::transfer::mark_photo_transfer(shared, peer, id);
    }
    shared.tell_early_cancel(id, peer);
}

// ---- How the PC's backup is going ----

fn shows_backup(shared: &Shared, peer: &DeviceId) -> bool {
    shared.store.get_peer(peer).ok().flatten().is_some_and(|p| p.caps.contains(photos::BACKUP))
}

/// Asks a PC to look for this phone's new photos now (`photos.backup.now`).
pub(crate) async fn backup_now(shared: &Shared, session: &Session) -> Result<()> {
    if !shows_backup(shared, &session.peer) {
        return Err(Error::Unsupported);
    }
    session.send(Envelope::new(types::PHOTOS_BACKUP_NOW, &PhotoBackupNow {})?).await
}

/// Tells a phone that shows it how its backup is going (`photos.backup.state`).
pub(crate) async fn tell_backup(shared: &Shared, session: &Session, state: &PhotoBackupState) -> Result<()> {
    if !shows_backup(shared, &session.peer) {
        return Ok(());
    }
    session.send(Envelope::new(types::PHOTOS_BACKUP_STATE, state)?).await
}

// ---- The phone answering ----

/// Handles `photos.*`. Returns false for other types.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    match env.t.as_str() {
        types::PHOTOS_NEW => {
            let photo: PhotoNew = env.body()?;
            let shows = shared.we_offer(photos::SHOW);
            if shows
                && shared.toggle_on(&peer, TOGGLE)
                && let Some(photo) = photo.with_valid_thumb()
            {
                shared.emit(NodeEvent::PhotoAdded { device: peer, photo });
            }
            Ok(true)
        }
        types::PHOTOS_CHANGED => {
            let PhotosChanged {} = env.body()?;
            let shows = shared.we_offer(photos::SHOW);
            if shows && shared.toggle_on(&peer, TOGGLE) {
                shared.emit(NodeEvent::PhotosChanged { device: peer });
            }
            Ok(true)
        }
        types::PHOTOS_BACKUP_NOW => {
            let PhotoBackupNow {} = env.body()?;
            // Told also when this PC doesn't take the phone's photos: it says so then.
            if shared.we_offer(photos::SHOW) && shared.we_offer(photos::BACKUP) {
                shared.emit(NodeEvent::PhotoBackupWanted { device: peer });
            }
            Ok(true)
        }
        types::PHOTOS_BACKUP_STATE => {
            let state: PhotoBackupState = env.body()?;
            if !shared.we_offer(photos::SHOW) && shared.we_offer(photos::BACKUP) {
                shared.emit(NodeEvent::PhotoBackup { device: peer, state });
            }
            Ok(true)
        }
        types::PHOTOS_DELETE => {
            let PhotoDelete { mut ids } = env.body()?;
            ids.retain(|id| is_valid_photo_id(id));
            ids.truncate(photos::MAX_THUMB_BATCH);
            let near = if shared.toggle_on(&peer, TOGGLE) {
                crate::proximity::check(shared, session, crate::proximity::Trusted::PhotoDelete).await
            } else {
                Ok(())
            };
            let reply = if let Err(refusal) = near {
                refusal
            } else if shared.toggle_on(&peer, TOGGLE) {
                let platform = shared.platform.clone();
                let done = tokio::task::spawn_blocking(move || platform.photo_delete(&ids)).await;
                match done.unwrap_or_else(|e| Err(e.to_string())) {
                    Ok(count) => Envelope::new(types::PHOTOS_DELETED, &PhotosDeleted { count })?,
                    Err(reason) => {
                        tracing::warn!(reason, "can't delete photos");
                        Envelope::error(ErrorCode::Internal, "the phone couldn't delete them")
                    }
                }
            } else {
                Envelope::error(ErrorCode::Denied, "photos are off for this device")
            };
            session.send(reply.reply_to(env.id)).await?;
            Ok(true)
        }
        types::PHOTOS_ALBUMS | types::PHOTOS_LIST | types::PHOTOS_THUMBS => {
            let reply = answer_query(shared, peer, env).await.unwrap_or_else(|e| {
                tracing::debug!(error = %e, "bad photos request");
                Envelope::error(ErrorCode::BadMessage, "invalid request")
            });
            session.send(reply.reply_to(env.id)).await?;
            Ok(true)
        }
        types::PHOTOS_GET => {
            let get: PhotoGet = env.body()?;
            if shared.toggle_on(&peer, TOGGLE)
                && let Err(refusal) =
                    crate::proximity::check(shared, session, crate::proximity::Trusted::Photos).await
            {
                session.send(refusal.reply_to(env.id)).await?;
                return Ok(true);
            }
            let mut start_transfer = None;
            let reply = match send_photos(shared, peer, &get).await {
                Ok((transfer, ready)) => {
                    start_transfer = Some(ready);
                    Envelope::new(types::PHOTOS_SENDING, &PhotoSending { transfer })?
                }
                Err(Error::Denied) => {
                    Envelope::error(ErrorCode::Denied, "photos or files are off for this device")
                }
                Err(Error::Unsupported) => {
                    Envelope::error(ErrorCode::Unsupported, "this phone doesn't share photos")
                }
                Err(Error::NotFound) => Envelope::error(ErrorCode::NotFound, "no such photo"),
                Err(Error::Protocol(_)) => Envelope::error(ErrorCode::BadMessage, "invalid photo request"),
                Err(e) => {
                    tracing::warn!(error = %e, "can't send a photo");
                    Envelope::error(ErrorCode::Internal, "can't send it")
                }
            };
            let send_res = session.send(reply.reply_to(env.id)).await;
            if send_res.is_ok()
                && let Some(ready) = start_transfer
            {
                let _ = ready.send(());
            }
            send_res?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

async fn answer_query(shared: &Arc<Shared>, peer: DeviceId, env: &Envelope) -> Result<Envelope> {
    if !shared.toggle_on(&peer, TOGGLE) {
        return Ok(Envelope::error(ErrorCode::Denied, "photos are off for this device"));
    }
    if !shared.we_offer(photos::READ) {
        return Ok(Envelope::error(ErrorCode::Unsupported, "this phone doesn't share photos"));
    }
    // Refused without a question on the phone: the PC's Home and Photos read
    // these on their own. Opening one asks.
    if !shared.proximity_allows_now(&peer) {
        return Ok(crate::proximity::away());
    }
    // Photos from then on stay on this phone while it's away.
    let away_since = shared.away_since(&peer);
    let platform = shared.platform.clone();
    let result = match env.t.as_str() {
        types::PHOTOS_ALBUMS => {
            let PhotoAlbumsGet {} = env.body()?;
            tokio::task::spawn_blocking(move || {
                let mut albums = sanitize_albums(platform.photo_albums()?);
                if let Some(since) = away_since {
                    for album in albums.iter_mut().filter(|a| a.cover.is_some()) {
                        let older = platform.photo_list(Some(&album.id), Some((since, "")), 1)?;
                        album.cover = sanitize_items(older).into_iter().next().map(|item| item.id);
                    }
                }
                crate::sms::fit(albums, |albums| {
                    Envelope::new(types::PHOTOS_ALBUMS_LIST, &PhotoAlbumsList { albums })
                })
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        }
        types::PHOTOS_LIST => {
            let PhotoListGet { album, before, before_id, limit } = env.body()?;
            let album = album.map(|a| a.trim().to_owned()).filter(|a| !a.is_empty());
            let limit = limit.clamp(1, photos::MAX_PAGE);
            // An older PC sends only `before`: everything from that date on
            // was on its pages.
            let before_id = before_id.filter(|id| is_valid_photo_id(id)).unwrap_or_default();
            tokio::task::spawn_blocking(move || {
                let before = match (before, away_since) {
                    (Some(date), Some(since)) if date >= since => Some((since, "")),
                    (None, Some(since)) => Some((since, "")),
                    (before, _) => before.map(|date| (date, before_id.as_str())),
                };
                let items = sanitize_items(platform.photo_list(album.as_deref(), before, limit)?);
                let limited = platform.photos_limited();
                crate::sms::fit(items, |items| {
                    Envelope::new(types::PHOTOS_ITEMS, &PhotoItems { items, limited })
                })
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        }
        types::PHOTOS_THUMBS => {
            let PhotoThumbsGet { mut ids } = env.body()?;
            ids.retain(|id| is_valid_photo_id(id));
            ids.truncate(photos::MAX_THUMB_BATCH);
            if ids.is_empty() {
                return Envelope::new(types::PHOTOS_THUMBS_LIST, &PhotoThumbsList { thumbs: Vec::new() })
                    .map_err(Into::into);
            }
            tokio::task::spawn_blocking(move || {
                let thumbs = sanitize_thumbs(platform.photo_thumbs(&ids)?);
                crate::sms::fit(thumbs, |thumbs| {
                    Envelope::new(types::PHOTOS_THUMBS_LIST, &PhotoThumbsList { thumbs })
                })
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        }
        _ => unreachable!(),
    };
    Ok(result.unwrap_or_else(|reason| {
        tracing::warn!(reason, "a photos request failed");
        Envelope::error(ErrorCode::Internal, "the phone couldn't read photos")
    }))
}

fn sanitize_albums(albums: Vec<PhotoAlbum>) -> Vec<PhotoAlbum> {
    albums
        .into_iter()
        .filter_map(|mut a| {
            let id = a.id.trim().to_owned();
            let name = a.name.trim().to_owned();
            if id.is_empty() || name.is_empty() || a.count == 0 {
                return None;
            }
            a.id = id;
            a.name = name;
            a.cover = a.cover.filter(|c| is_valid_photo_id(c));
            Some(a)
        })
        .collect()
}

fn sanitize_items(items: Vec<PhotoItem>) -> Vec<PhotoItem> {
    items
        .into_iter()
        .filter_map(|mut item| {
            if !is_valid_photo_id(&item.id) {
                return None;
            }
            item.name = safe_file_name(&item.name);
            item.album = item.album.map(|a| a.trim().to_owned()).filter(|a| !a.is_empty());
            Some(item)
        })
        .collect()
}

fn sanitize_thumbs(thumbs: Vec<PhotoThumb>) -> Vec<PhotoThumb> {
    thumbs.into_iter().filter(|t| is_valid_photo_id(&t.id) && photos::is_valid_thumb(&t.data)).collect()
}

async fn send_photos(
    shared: &Arc<Shared>,
    peer: DeviceId,
    get: &PhotoGet,
) -> Result<(String, tokio::sync::oneshot::Sender<()>)> {
    if !shared.toggle_on(&peer, TOGGLE) {
        return Err(Error::Denied);
    }
    if !shared.we_offer(photos::READ) {
        return Err(Error::Unsupported);
    }
    let shows = get.shown_formats();
    let mut ids = get.requested_ids();
    ids.retain(|id| is_valid_photo_id(id));
    if ids.is_empty() {
        return Err(Error::Protocol("no valid photo IDs".into()));
    }
    // Only for a phone that shows the backup itself.
    let quiet = get.backup && shared.we_offer(photos::BACKUP);
    let platform = shared.platform.clone();
    let (as_jpeg, live) = (get.jpeg, get.live);
    let slow = platform.photos_open_slowly();
    let open = move || {
        let mut out = Vec::with_capacity(ids.len());
        for id in &ids {
            let opened =
                if as_jpeg { platform.open_photo_as_jpeg(id) } else { platform.open_photo(id, &shows) };
            match opened {
                Ok(file) => {
                    out.push(file);
                    if live {
                        out.extend(platform.open_live_video(id));
                    }
                }
                // Gone since it was listed: the others still go, and the PC counts what came.
                Err(reason) => tracing::info!(reason, "a requested photo can't be opened"),
            }
        }
        out
    };
    let files = if slow {
        PhotoFiles::Later(Box::new(open))
    } else {
        let files = tokio::task::spawn_blocking(open).await.map_err(|e| Error::Internal(e.to_string()))?;
        if files.is_empty() {
            return Err(Error::NotFound);
        }
        PhotoFiles::Open(files)
    };
    crate::transfer::send_photos_files(shared, peer, files, quiet).await
}

/// How many `photos/read` streams one PC gets served at once, and how many it
/// may have open with the ones waiting their turn.
const READS_AT_ONCE: usize = 4;
const READS_OPEN: usize = 16;
/// How much of a read goes to the PC at a time.
const READ_PIECE: usize = 256 * 1024;
/// The code a `photos/read` stream is reset with when it ends before the
/// length its answer promised.
const READ_BROKE_OFF: u32 = 1;

/// The `photos/read` streams each PC has open, and the turns they take.
#[derive(Default)]
pub(crate) struct Reads(Mutex<HashMap<DeviceId, PcReads>>);

struct PcReads {
    open: usize,
    turns: Arc<tokio::sync::Semaphore>,
}

/// One of a PC's open reads, counted until dropped.
struct OpenRead<'a> {
    reads: &'a Reads,
    pc: DeviceId,
    turns: Arc<tokio::sync::Semaphore>,
}

impl Reads {
    /// `None` when `pc` has too many open.
    fn enter(&self, pc: DeviceId) -> Option<OpenRead<'_>> {
        let mut pcs = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let entry = pcs.entry(pc).or_insert_with(|| PcReads {
            open: 0,
            turns: Arc::new(tokio::sync::Semaphore::new(READS_AT_ONCE)),
        });
        if entry.open >= READS_OPEN {
            return None;
        }
        entry.open += 1;
        Some(OpenRead { reads: self, pc, turns: entry.turns.clone() })
    }
}

/// Tells the platform once that a read it was asked to open a photo for is over.
struct ReadOver {
    platform: Arc<dyn crate::Platform>,
    id: String,
    state: Arc<AtomicU8>,
}

const NOT_ASKED: u8 = 0;
const ASKED: u8 = 1;
const OVER: u8 = 2;

impl Drop for ReadOver {
    fn drop(&mut self) {
        // Over before the platform was asked: then it isn't any more.
        if self.state.swap(OVER, Ordering::SeqCst) == ASKED {
            self.platform.photo_read_over(&self.id);
        }
    }
}

impl Drop for OpenRead<'_> {
    fn drop(&mut self) {
        let mut pcs = self.reads.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = pcs.get_mut(&self.pc) {
            entry.open -= 1;
            if entry.open == 0 {
                pcs.remove(&self.pc);
            }
        }
    }
}

/// Serves an incoming `photos/read` stream on the phone (its header already
/// read): one range of one photo or video.
pub(crate) async fn serve_read(
    shared: Arc<Shared>,
    session: &Session,
    mut send: SendStream,
    mut recv: RecvStream,
) {
    let Ok(Ok(Some(bytes))) = tokio::time::timeout(READ_TIMEOUT, read_frame(&mut recv)).await else {
        return;
    };
    let Ok(env) = Envelope::from_cbor(&bytes) else { return };
    // The PC stops the stream when it no longer needs the read: so does this.
    let stopped = send.stopped();
    tokio::select! {
        () = answer_read(&shared, session, &env, &mut send) => {}
        _ = stopped => {}
    }
}

async fn answer_read(shared: &Arc<Shared>, session: &Session, env: &Envelope, send: &mut SendStream) {
    let refusal = match env.expect_body::<PhotoRead>(types::PHOTOS_READ) {
        Ok(read) if read.is_valid() => match shared.photo_reads.enter(session.peer) {
            Some(open) => {
                let Ok(_turn) = open.turns.acquire().await else { return };
                let state = Arc::new(AtomicU8::new(NOT_ASKED));
                // Until the last byte is sent, or the PC stops the stream.
                let _over =
                    ReadOver { platform: shared.platform.clone(), id: read.id.clone(), state: state.clone() };
                match open_range(shared, session, &read, state).await {
                    Ok((file, meta)) => {
                        let Ok(reply) = Envelope::new(types::PHOTOS_READ_META, &meta) else { return };
                        let reply = reply.reply_to(env.id).to_cbor();
                        if write_frame(send, &reply).await.is_ok() {
                            send_range(file, meta.length, send).await;
                        }
                        return;
                    }
                    Err(refusal) => refusal,
                }
            }
            None => Envelope::error(ErrorCode::Busy, "too many reads at once"),
        },
        _ => Envelope::error(ErrorCode::BadMessage, "invalid photos.read"),
    };
    let _ = write_frame(send, &refusal.reply_to(env.id).to_cbor()).await;
    let _ = send.finish();
}

/// The file `read` asks for, at its offset, once everything `photos.get` goes
/// by allows it.
async fn open_range(
    shared: &Arc<Shared>,
    session: &Session,
    read: &PhotoRead,
    state: Arc<AtomicU8>,
) -> std::result::Result<(tokio::fs::File, PhotoReadMeta), Envelope> {
    let peer = session.peer;
    let on = || shared.toggle_on(&peer, TOGGLE) && shared.toggle_on(&peer, crate::transfer::TOGGLE);
    if on() {
        crate::proximity::check(shared, session, crate::proximity::Trusted::Photos).await?;
    }
    if !on() {
        return Err(Envelope::error(ErrorCode::Denied, "photos or files are off for this device"));
    }
    if !shared.we_offer(photos::READ) || !shared.we_offer(photos::STREAM) {
        return Err(Envelope::error(ErrorCode::Unsupported, "this phone doesn't send parts of photos"));
    }
    let platform = shared.platform.clone();
    let id = read.id.clone();
    let opened = tokio::task::spawn_blocking(move || -> Result<(std::fs::File, u64, i64)> {
        if state.compare_exchange(NOT_ASKED, ASKED, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return Err(Error::Cancelled);
        }
        let file = platform.open_photo_to_read(&id).map_err(Error::Internal)?.ok_or(Error::NotFound)?;
        let file = match file.source {
            FileSource::File(file) => file,
            FileSource::Path(path) => std::fs::File::open(path)?,
            FileSource::Resolved(path) => crate::transfer::own_file::open_resolved(&path)?,
            FileSource::Uri(uri) => platform.open_uri(&uri).map_err(Error::Internal)?,
        };
        let meta = file.metadata()?;
        let modified = meta
            .modified()
            .ok()
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .and_then(|at| i64::try_from(at.as_millis()).ok())
            .unwrap_or(0);
        Ok((file, meta.len(), modified))
    })
    .await
    .unwrap_or_else(|e| Err(Error::Internal(e.to_string())));
    let cant_read = |e: &dyn std::fmt::Display| {
        tracing::warn!(error = %e, "can't read a photo");
        Envelope::error(ErrorCode::Internal, "can't read it")
    };
    let (file, size, modified) = match opened {
        Ok(opened) => opened,
        Err(Error::NotFound) => return Err(Envelope::error(ErrorCode::NotFound, "no such photo")),
        Err(e) => return Err(cant_read(&e)),
    };
    let offset = read.offset.min(size);
    let length = read.length.min(photos::MAX_READ).min(size - offset);
    let mut file = tokio::fs::File::from_std(file);
    if length > 0
        && let Err(e) = file.seek(SeekFrom::Start(offset)).await
    {
        return Err(cant_read(&e));
    }
    Ok((file, PhotoReadMeta { size, modified, length }))
}

/// Sends the next `length` bytes of `file`, or resets the stream when they
/// can't all be read, so the PC never takes a part for the whole.
async fn send_range(mut file: tokio::fs::File, length: u64, send: &mut SendStream) {
    let mut left = length as usize;
    while left > 0 {
        let mut piece = vec![0u8; left.min(READ_PIECE)];
        if file.read_exact(&mut piece).await.is_err() {
            let _ = send.reset(VarInt::from_u32(READ_BROKE_OFF));
            return;
        }
        left -= piece.len();
        match tokio::time::timeout(READ_TIMEOUT, send.write_chunk(piece.into())).await {
            Ok(Ok(())) => {}
            _ => {
                let _ = send.reset(VarInt::from_u32(READ_BROKE_OFF));
                return;
            }
        }
    }
    let _ = send.finish();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone may be asking its user, so the wait outlasts that question. A phone that
    /// never answers doesn't keep the PC waiting for good.
    #[tokio::test(start_paused = true)]
    async fn the_answer_to_a_read_is_waited_for_longer_than_the_phones_question() {
        let question = Duration::from_millis(crate::proximity::tuning::ALLOW_ONCE_TIMEOUT_MS);
        let meta = PhotoReadMeta { size: 10, modified: 1, length: 5 };
        let late = Envelope::new(types::PHOTOS_READ_META, &meta).unwrap().to_cbor();
        let (mut pc, mut phone) = tokio::io::duplex(4096);
        let answering = tokio::spawn(async move {
            tokio::time::sleep(question + Duration::from_secs(5)).await;
            write_frame(&mut phone, &late).await.unwrap();
        });
        let got = read_answer(&mut pc).await.unwrap();
        assert_eq!((got.size, got.modified, got.length), (10, 1, 5));
        answering.await.unwrap();

        let (mut pc, _silent) = tokio::io::duplex(4096);
        let never = tokio::time::timeout(question * 2, read_answer(&mut pc)).await;
        assert!(matches!(never, Ok(Err(Error::Timeout))), "{never:?}");
    }

    #[tokio::test]
    async fn a_busy_phone_isnt_taken_for_one_that_refuses() {
        for (code, busy) in [(ErrorCode::Busy, true), (ErrorCode::Denied, false)] {
            let (mut pc, mut phone) = tokio::io::duplex(4096);
            write_frame(&mut phone, &Envelope::error(code, "no").to_cbor()).await.unwrap();
            let answer = read_answer(&mut pc).await;
            assert!(matches!(answer, Err(Error::Busy)) == busy, "{answer:?}");
            assert!(matches!(answer, Err(Error::Denied)) != busy, "{answer:?}");
        }
    }

    #[test]
    fn sanitizing_cleans_albums_items_and_thumbs() {
        let albums = sanitize_albums(vec![
            PhotoAlbum { id: " b1 ".into(), name: " Camera ".into(), count: 3, cover: Some("p1".into()) },
            PhotoAlbum { id: "b2".into(), name: "Empty".into(), count: 0, cover: None },
            PhotoAlbum { id: "b3".into(), name: "Bad cover".into(), count: 1, cover: Some("bad id".into()) },
        ]);
        assert_eq!(albums.len(), 2);
        assert_eq!((albums[0].id.as_str(), albums[0].name.as_str()), ("b1", "Camera"));
        assert_eq!(albums[1].cover, None);

        let items = sanitize_items(vec![
            PhotoItem {
                id: "p1".into(),
                name: "../IMG_001.jpg".into(),
                date: 100,
                size: 10,
                width: 800,
                height: 600,
                duration: None,
                album: Some(" b1 ".into()),
                edited: None,
                live: false,
            },
            PhotoItem {
                id: "bad id".into(),
                name: "x.jpg".into(),
                date: 90,
                size: 10,
                width: 0,
                height: 0,
                duration: None,
                album: None,
                edited: None,
                live: false,
            },
        ]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "IMG_001.jpg");
        assert_eq!(items[0].album.as_deref(), Some("b1"));

        let jpeg = |width: u16, height: u16| {
            vec![
                0xff,
                0xd8,
                0xff,
                0xc0,
                0x00,
                0x0b,
                8,
                (height >> 8) as u8,
                height as u8,
                (width >> 8) as u8,
                width as u8,
                1,
                1,
                0x11,
                0,
                0xff,
                0xd9,
            ]
        };
        let thumbs = sanitize_thumbs(vec![
            PhotoThumb { id: "p1".into(), data: jpeg(256, 256) },
            PhotoThumb { id: "p2".into(), data: Vec::new() },
            PhotoThumb { id: "p3".into(), data: vec![0; photos::MAX_THUMB_BYTES + 1] },
            PhotoThumb { id: "p4".into(), data: jpeg(2049, 256) },
            PhotoThumb { id: "p5".into(), data: vec![0xff, 0xd8] },
            // Phones before 0.1.7 sent Android's thumbnails unscaled.
            PhotoThumb { id: "p6".into(), data: jpeg(270, 600) },
            PhotoThumb { id: "p7".into(), data: jpeg(1000, 750) },
        ]);
        let ids: Vec<_> = thumbs.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["p1", "p6", "p7"]);
    }
}
