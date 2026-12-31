// SPDX-License-Identifier: MPL-2.0
//! Continuity Camera: a paired PC asks a phone to take a photo or scan a
//! document (`camera.capture.request`), and the phone streams the captured
//! image back on a dedicated `camera` / `result` stream.

use std::{sync::Arc, time::Duration};

use iroh::endpoint::{RecvStream, SendStream};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode,
    messages::{
        CameraCaptureCancel, CameraCaptureMode, CameraCaptureOk, CameraCaptureRequest,
        CameraCaptureResultMeta, StreamHeader, continuity_camera, types,
    },
    read_frame, write_frame,
};
use tokio::sync::Notify;

use crate::{Error, NodeEvent, Result, error::net, node::Shared, session::Session};

/// Per-device toggle that gates Continuity Camera along with photo sharing.
pub const TOGGLE: &str = "photos";

/// How long a picture on its way may stand still. A slow link takes as long as
/// it needs: a scan can be megabytes, and a relay over mobile data is slow.
const STALLED: Duration = Duration::from_secs(20);
const CHUNK_BYTES: usize = 64 * 1024;

/// How long a capture this device asked for may take: the phone's user
/// takes the photo or scan.
const CAPTURE_WAIT: Duration = Duration::from_secs(10 * 60);

/// A capture this device asked for and hasn't received.
struct Asked {
    peer: DeviceId,
    request_id: String,
    at: std::time::Instant,
    /// Ends the stream its picture is coming on, if one is.
    arriving: Option<Arc<Notify>>,
}

impl Asked {
    fn new(peer: DeviceId, request_id: String) -> Self {
        Self { peer, request_id, at: std::time::Instant::now(), arriving: None }
    }

    fn is(&self, peer: &DeviceId, request_id: &str) -> bool {
        self.peer == *peer && self.request_id == request_id
    }
}

/// A result is saved only for one of these, never for a picture a phone sends
/// unasked.
static ASKED: std::sync::Mutex<Vec<Asked>> = std::sync::Mutex::new(Vec::new());

fn asked() -> std::sync::MutexGuard<'static, Vec<Asked>> {
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    asked.retain(|a| a.at.elapsed() < CAPTURE_WAIT);
    asked
}

/// The picture of `request_id` is coming from `peer`; `None` if it isn't
/// outstanding. It stays asked for until it's all here, so one cut off can be
/// sent again. One comes at a time, as each is held in memory: what this
/// returns fires once a newer stream has taken this one's place.
fn expects(peer: &DeviceId, request_id: &str) -> Option<Arc<Notify>> {
    let mut asked = asked();
    let entry = asked.iter_mut().find(|a| a.is(peer, request_id))?;
    entry.at = std::time::Instant::now();
    let replaced = Arc::new(Notify::new());
    if let Some(older) = entry.arriving.replace(replaced.clone()) {
        older.notify_one();
    }
    Some(replaced)
}

/// Takes the outstanding request `request_id` to `peer`, if there is one.
fn take_asked(peer: &DeviceId, request_id: &str) -> bool {
    let mut asked = asked();
    let before = asked.len();
    asked.retain(|a| !a.is(peer, request_id));
    asked.len() < before
}

/// Whether a Continuity Camera `request_id` meets the protocol bounds.
pub fn valid_request_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= continuity_camera::MAX_ID_BYTES && !id.chars().any(char::is_control)
}

fn detail_for_mode(mode: CameraCaptureMode) -> &'static str {
    match mode {
        CameraCaptureMode::Photo => "Continuity Camera · Photo",
        CameraCaptureMode::Scan => "Continuity Camera · Document scan",
    }
}

pub(crate) async fn request_on_session(
    shared: &Shared,
    session: &Session,
    request_id: String,
    mode: CameraCaptureMode,
) -> Result<()> {
    if !valid_request_id(&request_id) {
        return Err(Error::Protocol("invalid continuity camera request_id".into()));
    }
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    let env = Envelope::new(
        types::CAMERA_CAPTURE_REQUEST,
        &CameraCaptureRequest { request_id: request_id.clone(), mode },
    )?;
    session.send(env).await?;
    asked().push(Asked::new(session.peer, request_id));
    Ok(())
}

/// Asks a paired phone to open its camera UI and capture a photo or scan a document.
pub(crate) async fn request(
    shared: &Shared,
    peer: DeviceId,
    request_id: String,
    mode: CameraCaptureMode,
) -> Result<()> {
    if !valid_request_id(&request_id) {
        return Err(Error::Protocol("invalid continuity camera request_id".into()));
    }
    if !shared.store.is_paired(&peer)? {
        return Err(Error::NotPaired);
    }
    if !shared.toggle_on(&peer, TOGGLE) {
        return Err(Error::Denied);
    }
    if !shared.store.has_active_messages_for_peer(&peer).unwrap_or(false)
        && let Some(session) = shared.session(&peer)
    {
        match request_on_session(shared, &session, request_id.clone(), mode).await {
            Ok(()) => return Ok(()),
            Err(e) if !crate::actions::is_transient_send_error(&e) => return Err(e),
            Err(_) => {}
        }
    }
    let id = crate::transfer::new_id();
    let payload = crate::QueuePayload::CameraRequest { request_id, mode };
    shared.store.enqueue_send_item(&id, &peer, &payload, None, crate::now_unix_ms())?;
    shared.emit(NodeEvent::QueueChanged);
    shared.queue_notify.notify_waiters();
    Ok(())
}

/// Cancels an in-flight Continuity Camera capture request on either side.
pub(crate) async fn cancel(
    shared: &Shared,
    peer: DeviceId,
    request_id: String,
    reason: Option<String>,
) -> Result<()> {
    if !valid_request_id(&request_id) {
        return Err(Error::Protocol("invalid continuity camera request_id".into()));
    }
    if !shared.store.is_paired(&peer)? {
        return Err(Error::NotPaired);
    }
    take_asked(&peer, &request_id);
    let session = shared.session(&peer).ok_or(Error::Offline)?;
    let env = Envelope::new(types::CAMERA_CAPTURE_CANCEL, &CameraCaptureCancel { request_id, reason })?;
    session.send(env).await
}

/// Handles `camera.capture.*` messages on the control stream.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    match env.t.as_str() {
        types::CAMERA_CAPTURE_REQUEST => {
            let req: CameraCaptureRequest = env.body()?;
            if !valid_request_id(&req.request_id) {
                return Err(Error::Protocol("invalid continuity camera request_id".into()));
            }
            if !shared.toggle_on(&session.peer, TOGGLE) {
                let cancel = Envelope::new(
                    types::CAMERA_CAPTURE_CANCEL,
                    &CameraCaptureCancel {
                        request_id: req.request_id,
                        reason: Some("photos sharing is turned off".into()),
                    },
                )?;
                let _ = session.send(cancel).await;
                return Ok(true);
            }
            match shared.platform.camera_capture_requested(&session.peer, &req) {
                Ok(()) => {
                    let ok = Envelope::new(
                        types::CAMERA_CAPTURE_OK,
                        &CameraCaptureOk { request_id: req.request_id.clone() },
                    )?;
                    let _ = session.send(ok).await;
                    shared.emit(NodeEvent::CameraCaptureRequested {
                        device: session.peer,
                        request_id: req.request_id,
                        mode: req.mode,
                    });
                }
                Err(reason) => {
                    let cancel = Envelope::new(
                        types::CAMERA_CAPTURE_CANCEL,
                        &CameraCaptureCancel { request_id: req.request_id, reason: Some(reason) },
                    )?;
                    let _ = session.send(cancel).await;
                }
            }
            Ok(true)
        }
        types::CAMERA_CAPTURE_OK => {
            let ok: CameraCaptureOk = env.body()?;
            if !valid_request_id(&ok.request_id) {
                return Err(Error::Protocol("invalid continuity camera request_id".into()));
            }
            Ok(true)
        }
        types::CAMERA_CAPTURE_CANCEL => {
            let cancel: CameraCaptureCancel = env.body()?;
            if !valid_request_id(&cancel.request_id) {
                return Err(Error::Protocol("invalid continuity camera request_id".into()));
            }
            shared.platform.camera_capture_cancelled(&session.peer, &cancel.request_id);
            shared.emit(NodeEvent::CameraCaptureCancelled {
                device: session.peer,
                request_id: cancel.request_id,
                reason: cancel.reason,
            });
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Sends a captured photo or scanned document from the phone to the requesting PC.
pub(crate) async fn send_result(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    meta: CameraCaptureResultMeta,
    bytes: Vec<u8>,
) -> Result<()> {
    if !valid_request_id(&meta.request_id) {
        return Err(Error::Protocol("invalid continuity camera request_id".into()));
    }
    if meta.file_name.trim().is_empty() || meta.file_name.len() > continuity_camera::MAX_NAME_BYTES {
        return Err(Error::Protocol("invalid continuity camera file_name".into()));
    }
    if !matches!(meta.mime.as_str(), "image/jpeg" | "image/png") {
        return Err(Error::Protocol("unsupported continuity camera mime".into()));
    }
    if meta.size > continuity_camera::MAX_IMAGE_BYTES
        || bytes.len() as u64 > continuity_camera::MAX_IMAGE_BYTES
    {
        return Err(Error::TooLarge);
    }
    if meta.size == 0 || bytes.len() as u64 != meta.size {
        return Err(Error::Protocol("continuity camera size mismatch".into()));
    }
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }

    let safe_name = crate::transfer::safe_file_name(&meta.file_name);
    let clean_meta = CameraCaptureResultMeta { file_name: safe_name.clone(), ..meta };

    let sent = async {
        let (mut send, mut recv) = session.open_bi().await?;
        let header = StreamHeader {
            svc: continuity_camera::SERVICE.into(),
            op: continuity_camera::OP_RESULT.into(),
            v: continuity_camera::VERSION,
        };
        moving(write_frame(&mut send, &Envelope::new(types::STREAM, &header)?.to_cbor())).await??;
        moving(write_frame(
            &mut send,
            &Envelope::new(continuity_camera::RESULT_META, &clean_meta)?.to_cbor(),
        ))
        .await??;
        for chunk in bytes.chunks(CHUNK_BYTES) {
            if let Err(e) = moving(send.write_all(chunk)).await? {
                let _ = send.finish();
                if let Ok(Ok(Some(reply_bytes))) = moving(read_frame(&mut recv)).await
                    && let Ok(env) = Envelope::from_cbor(&reply_bytes)
                {
                    env.expect(types::OK)?;
                }
                return Err(net(e));
            }
        }
        let _ = send.finish();
        // The last megabytes are still on their way. The PC says so when they stall,
        // and a lost connection ends this too, so this limit is only a last resort.
        let reply = tokio::time::timeout(CAPTURE_WAIT, read_frame(&mut recv))
            .await
            .map_err(|_| Error::Timeout)??
            .ok_or(Error::Offline)?;
        Envelope::from_cbor(&reply)?.expect(types::OK)?;
        Ok::<(), Error>(())
    };
    sent.await?;

    let _ = shared.record_timeline(crate::timeline::NewTimelineEntry {
        kind: crate::TimelineKind::Photo,
        device_id: session.peer,
        device_name: shared.peer_name(&session.peer),
        incoming: false,
        timestamp: crate::now_unix(),
        title: safe_name,
        detail: detail_for_mode(clean_meta.mode).into(),
        target: String::new(),
        size_bytes: clean_meta.size,
        duration_secs: 0,
        ref_id: None,
    });

    Ok(())
}

/// One step of a transfer, which may take [`STALLED`] at most.
async fn moving<T>(step: impl Future<Output = T>) -> Result<T> {
    tokio::time::timeout(STALLED, step).await.map_err(|_| Error::Timeout)
}

/// Reads all `size` bytes of a picture, however slowly they come.
async fn read_picture(
    recv: &mut (impl tokio::io::AsyncRead + Unpin),
    size: usize,
    stalled: Duration,
) -> std::result::Result<Vec<u8>, (ErrorCode, &'static str)> {
    use tokio::io::AsyncReadExt;
    let mut data = Vec::with_capacity(size.min(CHUNK_BYTES));
    let mut buf = vec![0u8; CHUNK_BYTES];
    while data.len() < size {
        let want = (size - data.len()).min(buf.len());
        match tokio::time::timeout(stalled, recv.read(&mut buf[..want])).await {
            Ok(Ok(n)) if n > 0 => data.extend_from_slice(&buf[..n]),
            Err(_) => return Err((ErrorCode::Internal, "continuity camera transfer timed out")),
            _ => return Err((ErrorCode::BadMessage, "continuity camera stream ended early")),
        }
    }
    Ok(data)
}

/// Receives a Continuity Camera capture result stream on the PC.
pub(crate) async fn receive_result(
    shared: Arc<Shared>,
    peer: DeviceId,
    mut send: SendStream,
    mut recv: RecvStream,
) {
    let reply = match take_result(&shared, peer, &mut recv).await {
        Ok(()) => Envelope::empty(types::OK),
        Err((code, msg)) => Envelope::error(code, msg),
    };
    if reply.t != types::OK {
        let _ = recv.stop(0u32.into());
    }
    let _ = write_frame(&mut send, &reply.to_cbor()).await;
    let _ = send.finish();
    let _ = tokio::time::timeout(Duration::from_secs(2), send.stopped()).await;
}

async fn take_result(
    shared: &Arc<Shared>,
    peer: DeviceId,
    recv: &mut RecvStream,
) -> std::result::Result<(), (ErrorCode, &'static str)> {
    let meta = moving(read_frame(recv))
        .await
        .ok()
        .and_then(|frame| frame.ok().flatten())
        .and_then(|bytes| Envelope::from_cbor(&bytes).ok())
        .and_then(|env| env.expect_body::<CameraCaptureResultMeta>(continuity_camera::RESULT_META).ok())
        .ok_or((ErrorCode::BadMessage, "invalid continuity camera metadata"))?;

    if !valid_request_id(&meta.request_id) {
        return Err((ErrorCode::BadMessage, "invalid request_id"));
    }
    if !matches!(meta.mime.as_str(), "image/jpeg" | "image/png") {
        return Err((ErrorCode::BadMessage, "unsupported continuity camera format"));
    }
    if meta.size == 0 || meta.size > continuity_camera::MAX_IMAGE_BYTES {
        return Err((ErrorCode::BadMessage, "invalid continuity camera size"));
    }
    if !shared.toggle_on(&peer, TOGGLE) {
        return Err((ErrorCode::Denied, "photos sharing is turned off"));
    }
    let Some(replaced) = expects(&peer, &meta.request_id) else {
        return Err((ErrorCode::Denied, "no capture was asked for"));
    };

    let size = usize::try_from(meta.size).map_err(|_| (ErrorCode::BadMessage, "image too large"))?;
    let data = tokio::select! {
        () = replaced.notified() => return Err((ErrorCode::Busy, "the picture is coming on another stream")),
        // After this long it's no longer asked for.
        data = tokio::time::timeout(CAPTURE_WAIT, read_picture(recv, size, STALLED)) => {
            data.map_err(|_| (ErrorCode::Internal, "continuity camera transfer timed out"))??
        }
    };
    // Cancelled meanwhile, or sent twice at once.
    if !take_asked(&peer, &meta.request_id) {
        return Err((ErrorCode::Denied, "no capture was asked for"));
    }

    let default_ext = if meta.mime == "image/png" { "png" } else { "jpg" };
    let fallback_name = match meta.mode {
        CameraCaptureMode::Photo => format!("Photo.{default_ext}"),
        CameraCaptureMode::Scan => format!("Scan.{default_ext}"),
    };
    let raw_name = if meta.file_name.trim().is_empty() { &fallback_name } else { &meta.file_name };
    // Safe to save on any system: `C:x.jpg` must not become a path on drive C.
    let safe_name = crate::transfer::storable_name(&crate::transfer::safe_file_name(raw_name));

    let downloads_dir = shared.downloads_dir();
    let name = safe_name.clone();
    let saves = shared.clone();
    let (saved, data) = tokio::task::spawn_blocking(move || {
        (save_capture(&saves.folder_to_save_in(downloads_dir), &name, &data), data)
    })
    .await
    .map_err(|_| (ErrorCode::Internal, "can't save continuity camera capture"))?;
    let saved_path = match saved {
        Ok(dest) => Some(dest),
        Err(e) => {
            tracing::warn!(error = %e, "can't save continuity camera capture");
            None
        }
    };

    // Without a file there's nothing for the timeline to open.
    if let Some(path) = &saved_path {
        let _ = shared.record_timeline(crate::timeline::NewTimelineEntry {
            kind: crate::TimelineKind::Photo,
            device_id: peer,
            device_name: shared.peer_name(&peer),
            incoming: true,
            timestamp: crate::now_unix(),
            title: safe_name.clone(),
            detail: detail_for_mode(meta.mode).into(),
            target: path.to_string_lossy().into_owned(),
            size_bytes: meta.size,
            duration_secs: 0,
            ref_id: None,
        });
    }
    let saved = saved_path.is_some();

    shared.emit(NodeEvent::CameraCaptureReceived {
        device: peer,
        request_id: meta.request_id,
        mode: meta.mode,
        file_name: safe_name,
        mime: meta.mime,
        width: meta.width,
        height: meta.height,
        data,
        saved_path,
    });

    // It's on the clipboard here, but kept nowhere: the phone keeps it then.
    if saved { Ok(()) } else { Err((ErrorCode::Internal, "can't save continuity camera capture")) }
}

/// Writes a capture into `dir` under a free name, never over a file already
/// there, and marks it as from elsewhere.
fn save_capture(dir: &std::path::Path, name: &str, data: &[u8]) -> std::io::Result<std::path::PathBuf> {
    use std::io::Write;
    let _saving = crate::transfer::saving();
    std::fs::create_dir_all(dir)?;
    let (dest, mut file) = crate::transfer::at_free_name(dir, name, |dest| {
        std::fs::OpenOptions::new().write(true).create_new(true).open(dest)
    })?;
    if let Err(e) = file.write_all(data) {
        drop(file);
        let _ = std::fs::remove_file(&dest);
        return Err(e);
    }
    drop(file);
    crate::transfer::mark_from_elsewhere(&dest);
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_id_validation() {
        assert!(valid_request_id("req-1234"));
        assert!(!valid_request_id(""));
        assert!(!valid_request_id("bad\nid"));
        assert!(!valid_request_id(&"x".repeat(continuity_camera::MAX_ID_BYTES + 1)));
    }

    #[tokio::test]
    async fn a_slow_picture_arrives_and_a_stalled_one_doesnt() {
        use tokio::io::AsyncWriteExt;
        let stalled = Duration::from_millis(400);
        let (mut phone, mut pc) = tokio::io::duplex(1024);
        let slow = tokio::spawn(async move {
            // Longer than the limit in all, but never still for that long.
            for n in 0..10u8 {
                tokio::time::sleep(Duration::from_millis(60)).await;
                phone.write_all(&[n; 100]).await.unwrap();
            }
            phone
        });
        assert_eq!(read_picture(&mut pc, 1000, stalled).await.unwrap().len(), 1000);

        let mut phone = slow.await.unwrap();
        phone.write_all(&[1; 100]).await.unwrap();
        let error = read_picture(&mut pc, 1000, stalled).await.unwrap_err();
        assert_eq!(error.1, "continuity camera transfer timed out");
        drop(phone);
        let error = read_picture(&mut pc, 1000, stalled).await.unwrap_err();
        assert_eq!(error.1, "continuity camera stream ended early");
    }

    #[test]
    fn a_picture_cut_off_on_the_way_can_be_sent_again() {
        let pc_asked = DeviceId([77; 32]);
        asked().push(Asked::new(pc_asked, "req".into()));
        assert!(expects(&pc_asked, "req").is_some());
        assert!(expects(&pc_asked, "req").is_some(), "still wanted after a first try");
        assert!(expects(&pc_asked, "other").is_none());
        assert!(take_asked(&pc_asked, "req"));
        assert!(expects(&pc_asked, "req").is_none(), "but only once it has all arrived");
    }

    #[tokio::test]
    async fn a_picture_comes_on_one_stream_at_a_time() {
        let pc_asked = DeviceId([78; 32]);
        asked().push(Asked::new(pc_asked, "req".into()));
        let first = expects(&pc_asked, "req").unwrap();
        let second = expects(&pc_asked, "req").unwrap();
        let soon = Duration::from_millis(50);
        assert!(tokio::time::timeout(soon, first.notified()).await.is_ok(), "the older one ends");
        assert!(tokio::time::timeout(soon, second.notified()).await.is_err());
        assert!(take_asked(&pc_asked, "req"));
    }

    #[test]
    fn a_capture_never_replaces_a_file_already_saved() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Photo.jpg"), b"old").unwrap();
        let saved = save_capture(dir.path(), "Photo.jpg", b"new").unwrap();
        assert_eq!(saved, dir.path().join("Photo (2).jpg"));
        assert_eq!(std::fs::read(dir.path().join("Photo.jpg")).unwrap(), b"old");
        assert_eq!(std::fs::read(&saved).unwrap(), b"new");
    }
}
