// SPDX-License-Identifier: MPL-2.0
//! The clipboard service (docs/protocol/clipboard.md): copied text and
//! images sent to a paired device, which puts them on its own clipboard.
//! Text goes on the control stream; images on a stream of their own.

use std::{sync::Arc, time::Duration};

use iroh::endpoint::{RecvStream, SendStream};
use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode,
    messages::{ClipImage, ClipSet, StreamHeader, clip, types},
    read_frame, write_frame,
};

use crate::{
    Error, Result, clipboard_history::Began, error::net, events::NodeEvent, node::Shared, session::Session,
};

mod exchanged;
mod order;
mod payload;
mod picture;
#[cfg(test)]
mod tests;

pub(crate) use exchanged::Exchanged;
pub use order::Copied;
pub(crate) use order::{Incoming, Outgoing, Turn};

/// How long an image may take to arrive, or to be answered: generous, for
/// a large screenshot on a slow link.
const IMAGE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long the receiver waits for its reply frame to be written and
/// acknowledged before releasing the incoming stream slot.
const IMAGE_REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// Remote capability for receiving images.
const IMAGE_CAPABILITY: &str = "clip.image";

/// The device toggle that allows the clipboard for a device.
pub(crate) const TOGGLE: &str = "clipboard";
/// The device toggle that takes a device's clipboard here (on by default). With it
/// off, this device still sends its clipboard there, but takes nothing back (#453).
pub(crate) const RECEIVE_TOGGLE: &str = "clipboard_receive";

/// Whether `peer`'s clipboard may be put on this device's.
fn accepts(shared: &Shared, peer: &crate::DeviceId) -> bool {
    shared.toggle_on(peer, TOGGLE) && shared.toggle_on(peer, RECEIVE_TOGGLE)
}

/// Whether two PNG or JPEG files show the same picture, as NectarLink sees it when
/// a copied picture comes back: also after another app saved it again, as a JPEG or
/// without its transparency. False when either can't be read.
pub fn same_picture(a: &[u8], b: &[u8]) -> bool {
    match (picture::Picture::read(a), picture::Picture::read(b)) {
        (Some(a), Some(b)) => a.shows_same(&b),
        _ => false,
    }
}

/// Handles `clip.set`. Returns false for other message types.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    if env.t != types::CLIP_SET {
        return Ok(false);
    }
    let reply = take_text(shared, session.peer, env).await;
    session.send(reply.reply_to(env.id)).await?;
    Ok(true)
}

/// Puts the text of a `clip.set` from `peer` on the clipboard, if its switch allows that;
/// the answer to it.
pub(crate) async fn take_text(shared: &Arc<Shared>, peer: DeviceId, env: &Envelope) -> Envelope {
    let (number, began) = (shared.incoming_clips.number(), shared.clipboard_history.began());
    if !accepts(shared, &peer) {
        Envelope::error(ErrorCode::Denied, "the clipboard is off for this device")
    } else {
        match env.body::<ClipSet>() {
            Ok(clip) if clip.is_valid() => {
                // Its clipboard has this now, and no picture that was there before.
                shared.exchanged_pictures.has_text(peer);
                let platform = shared.platform.clone();
                let text = clip.text;
                let html = clip.html;
                let rtf = clip.rtf;
                let sensitive = clip.sensitive;
                let no_history = clip.no_history;
                let clear_platform = platform.clone();
                // Behind a picture that's being written: this one is newer.
                let newest = shared.incoming_clips.to_write(number).await;
                let written = {
                    let text = text.clone();
                    tokio::task::spawn_blocking(move || {
                        // A newer one from another device was quicker.
                        let Some(mut newest) = newest else { return Ok(()) };
                        let written = if sensitive {
                            platform.set_clipboard_private(&text)
                        } else if no_history {
                            platform.set_clipboard_no_history(&text, html.as_deref(), rtf.as_deref())
                        } else {
                            platform.set_clipboard_rich(&text, html.as_deref(), rtf.as_deref())
                        };
                        if written.is_ok() {
                            newest.set(number, sensitive.then_some(text));
                        }
                        written
                    })
                    .await
                };
                if let Ok(Ok(())) = written {
                    shared.outgoing_clips.received(peer);
                }
                match written {
                    // No history, Timeline or suggestion: nothing keeps a password.
                    Ok(Ok(())) if sensitive => {
                        *shared.last_clip_suggestion.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        shared.emit(NodeEvent::ClipboardReceived { device: peer });
                        let lifetime = shared.private_clip_lifetime;
                        let cancel = shared.cancel.clone();
                        let its_time = async move {
                            tokio::select! {
                                _ = tokio::time::sleep(lifetime) => {}
                                _ = cancel.cancelled() => {}
                            }
                        };
                        shared.incoming_clips.clear_private_after(number, its_time, move |text| {
                            clear_platform.clear_clipboard_private(text);
                        });
                        Envelope::empty(types::OK)
                    }
                    Ok(Ok(())) => {
                        if !no_history {
                            record_text(shared, peer, text.clone(), true, began).await;
                        }
                        let suggestion = crate::clip_kind::classify_clip(&text);
                        if let Some(ref s) = suggestion {
                            tracing::debug!(from = %peer.short(), kind = ?s.kind, "classified received clipboard text");
                        }
                        *shared.last_clip_suggestion.lock().unwrap_or_else(|e| e.into_inner()) =
                            suggestion.map(|s| (peer, s));
                        shared.emit(NodeEvent::ClipboardReceived { device: peer });
                        Envelope::empty(types::OK)
                    }
                    Ok(Err(reason)) => {
                        tracing::warn!(reason, "can't write the clipboard");
                        Envelope::error(ErrorCode::Internal, "can't write the clipboard")
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "clipboard writer failed");
                        Envelope::error(ErrorCode::Internal, "can't write the clipboard")
                    }
                }
            }
            _ => Envelope::error(ErrorCode::BadMessage, "clipboard text is empty or too large"),
        }
    }
}

/// An image to send.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OutgoingImage<'a> {
    pub(crate) mime: &'a str,
    pub(crate) bytes: &'a [u8],
    pub(crate) skip_history: bool,
    pub(crate) no_history: bool,
    pub(crate) began: Began,
    /// Its place among the clips for that device, when a newer one ends it. `None` for one
    /// the user sent: it always goes.
    pub(crate) replaceable: Option<Turn>,
}

/// How sending an image ended, when nothing went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageSent {
    Arrived,
    /// A newer clip goes there instead.
    Replaced,
}

/// A stream that's reset when it's dropped before [`Self::done`]. By itself it would send
/// what was already written, and the other side would take that for the whole image.
struct Unfinished(Option<SendStream>);

impl Unfinished {
    fn done(mut self) {
        self.0 = None;
    }
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        if let Some(mut send) = self.0.take() {
            let _ = send.reset(0u32.into());
        }
    }
}

/// Sends an image on its own stream and waits for the receiver's answer.
pub(crate) async fn send_image(
    shared: &Arc<Shared>,
    session: &Session,
    image: OutgoingImage<'_>,
) -> Result<ImageSent> {
    let OutgoingImage { mime, bytes, skip_history, no_history, began, replaceable } = image;
    let skip_history = skip_history || no_history || shared.clipboard_history.policy().0;
    let peer = session.peer;
    let image = ClipImage { mime: mime.to_owned(), size: bytes.len() as u64, no_history };
    if image.size > clip::MAX_IMAGE_BYTES {
        return Err(Error::TooLarge);
    }
    if !image.is_valid() {
        return Err(Error::Internal("not a PNG or JPEG image".into()));
    }
    if !shared.toggle_on(&peer, TOGGLE) {
        return Err(Error::Denied);
    }
    let takes_images = shared.store.get_peer(&peer)?.is_some_and(|p| p.caps.contains(IMAGE_CAPABILITY));
    if !takes_images || (no_history && !session.clip_no_history) {
        return Err(Error::Unsupported);
    }
    let exchange = async {
        let (send, mut recv) = session.open_bi().await?;
        let mut stream = Unfinished(Some(send));
        let send = stream.0.as_mut().ok_or(Error::Offline)?;
        let header = StreamHeader { svc: clip::SERVICE.into(), op: clip::OP_IMAGE.into(), v: clip::VERSION };
        write_frame(send, &Envelope::new(types::STREAM, &header)?.to_cbor()).await?;
        write_frame(send, &Envelope::new(clip::IMAGE, &image)?.to_cbor()).await?;
        // A receiver that refuses stops reading; its answer still comes.
        let written = send.write_all(bytes).await;
        let _ = send.finish();
        let reply = read_frame(&mut recv).await?.ok_or(Error::Offline)?;
        stream.done();
        Envelope::from_cbor(&reply)?.expect(types::OK)?;
        written.map_err(net)?;
        Ok::<(), Error>(())
    };
    let newer = async {
        match replaceable {
            Some(turn) => shared.outgoing_clips.replaced(turn).await,
            None => std::future::pending().await,
        }
    };
    let sent = tokio::select! {
        // First, so one that's replaced already doesn't start.
        biased;
        () = newer => {
            tracing::debug!(to = %peer.short(), "a newer clip goes there: the picture before it ends");
            ImageSent::Replaced
        }
        sent = tokio::time::timeout(IMAGE_TIMEOUT, exchange) => {
            sent.map_err(|_| Error::Timeout)??;
            ImageSent::Arrived
        }
    };
    // Also one that was replaced: it was copied here.
    if !skip_history {
        record_image(shared, peer, image.mime, Arc::new(bytes.to_vec()), false, began).await;
    }
    Ok(sent)
}

/// Keeps a picture that went to or came from `peer` in the history and the Timeline, on
/// a blocking thread: sealing and writing one takes a while.
pub(crate) async fn record_image(
    shared: &Arc<Shared>,
    peer: DeviceId,
    mime: String,
    bytes: Arc<Vec<u8>>,
    incoming: bool,
    began: Began,
) {
    let shared = shared.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let peer_name = shared.peer_name(&peer);
        let history = &shared.clipboard_history;
        let from = incoming.then_some(peer);
        let recorded = history.record_image_from(&mime, &bytes, (&peer_name, from), incoming, began);
        if let Some((clip_id, evicted)) = recorded {
            shared.record_timeline_clip(peer, &peer_name, incoming, &mime, clip_id, evicted);
            shared.emit(NodeEvent::ClipboardHistoryChanged);
        }
    })
    .await;
}

/// Keeps a text that went to or came from `peer`, like [`record_image`].
pub(crate) async fn record_text(
    shared: &Arc<Shared>,
    peer: DeviceId,
    text: String,
    incoming: bool,
    began: Began,
) {
    let shared = shared.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let peer_name = shared.peer_name(&peer);
        let history = &shared.clipboard_history;
        let from = incoming.then_some(peer);
        let recorded = history.record_text_from(&text, &peer_name, incoming, from, began);
        if let Some((clip_id, evicted)) = recorded {
            shared.record_timeline_clip(peer, &peer_name, incoming, "text", clip_id, evicted);
            shared.emit(NodeEvent::ClipboardHistoryChanged);
        }
    })
    .await;
}

/// Receives an image (the stream header was read) and puts it on the
/// clipboard.
pub(crate) async fn receive_image(
    shared: Arc<Shared>,
    peer: DeviceId,
    mut send: SendStream,
    mut recv: RecvStream,
) {
    let reply = match tokio::time::timeout(IMAGE_TIMEOUT, take_image(&shared, peer, &mut recv)).await {
        Ok(Ok(())) => Envelope::empty(types::OK),
        Ok(Err((code, msg))) => Envelope::error(code, msg),
        Err(_) => Envelope::error(ErrorCode::Internal, "the image took too long"),
    };
    if reply.t != types::OK {
        let _ = recv.stop(0u32.into());
    }
    // Bound both writing the reply and waiting for the sender to see it so a
    // stalled peer can't pin an incoming stream slot indefinitely.
    let _ = tokio::time::timeout(IMAGE_REPLY_TIMEOUT, async {
        if write_frame(&mut send, &reply.to_cbor()).await.is_ok() {
            let _ = send.finish();
            let _ = send.stopped().await;
        }
    })
    .await;
}

async fn take_image(
    shared: &Arc<Shared>,
    peer: DeviceId,
    recv: &mut RecvStream,
) -> std::result::Result<(), (ErrorCode, &'static str)> {
    const BUSY: (ErrorCode, &str) = (ErrorCode::Busy, "busy with other images");
    let (number, began) = (shared.incoming_clips.number(), shared.clipboard_history.began());
    let _one_from_it = shared.incoming_clips.arriving(peer).await.ok_or(BUSY)?;
    let image = read_frame(recv)
        .await
        .ok()
        .flatten()
        .and_then(|bytes| Envelope::from_cbor(&bytes).ok())
        .and_then(|env| env.expect_body::<ClipImage>(clip::IMAGE).ok())
        .filter(ClipImage::is_valid)
        .ok_or((ErrorCode::BadMessage, "invalid image"))?;
    if !accepts(shared, &peer) {
        return Err((ErrorCode::Denied, "the clipboard is off for this device"));
    }
    #[cfg(feature = "test-support")]
    shared.holds.pass("clip.image_begins").await;
    let bytes = payload::read(recv, image.size).await.map_err(|refused| match refused {
        payload::Refused::Size => (ErrorCode::BadMessage, "invalid image"),
        payload::Refused::EndedEarly => (ErrorCode::BadMessage, "the image ended early"),
    })?;
    #[cfg(feature = "test-support")]
    shared.holds.pass("clip.image_read").await;
    let bytes = Arc::new(bytes);
    // Held until both blocking tasks below are over, also when the time runs out here.
    let one_unpacked = Arc::new(shared.incoming_clips.unpacking().await.ok_or(BUSY)?);
    // Before it's on the clipboard, where another app can copy it again at once.
    shared.exchanged_pictures.received(peer, bytes.clone(), one_unpacked.clone()).await;
    let platform = shared.platform.clone();
    let mime = image.mime;
    let no_history = image.no_history;
    let newest = shared.incoming_clips.to_write(number).await;
    let written = tokio::task::spawn_blocking(move || {
        let _one_unpacked = one_unpacked;
        // A newer clip came while this one was on its way: only the history gets this one,
        // as if it had been replaced on the clipboard.
        let Some(mut newest) = newest else { return Ok((mime, bytes, false)) };
        let written = if no_history {
            platform.set_clipboard_image_no_history(&mime, &bytes)
        } else {
            platform.set_clipboard_image(&mime, &bytes)
        };
        written.map(|()| {
            newest.set(number, None);
            (mime, bytes, true)
        })
    })
    .await;
    match written {
        Ok(Ok((mime, bytes, on_clipboard))) => {
            if !no_history {
                record_image(shared, peer, mime, bytes, true, began).await;
            }
            if on_clipboard {
                shared.outgoing_clips.received(peer);
                shared.emit(NodeEvent::ClipboardReceived { device: peer });
            }
            Ok(())
        }
        Ok(Err(reason)) => {
            tracing::warn!(reason, "can't put an image on the clipboard");
            Err((ErrorCode::Internal, "can't write the clipboard"))
        }
        Err(e) => {
            tracing::warn!(error = %e, "clipboard writer failed");
            Err((ErrorCode::Internal, "can't write the clipboard"))
        }
    }
}
