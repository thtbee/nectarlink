// SPDX-License-Identifier: MPL-2.0
//! Text messages (docs/protocol/sms.md): a PC lists a phone's
//! conversations and their messages, fetches pictures in them, and sends
//! texts through the phone; the phone says when something changed.

use std::sync::Arc;

use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, MAX_FRAME_LEN,
    messages::{
        CallSims, SmsAttachment, SmsChanged, SmsDelete, SmsMarkRead, SmsMarkUnread, SmsMessage, SmsMessages,
        SmsMessagesGet, SmsPartData, SmsPartGet, SmsSend, SmsThread, SmsThreads, SmsThreadsGet, calls, sms,
        types,
    },
};

use crate::{Error, Result, events::NodeEvent, node::Shared, session::Session};

/// The device toggle that allows messages for a device.
pub(crate) const TOGGLE: &str = "messages";
/// Room left in a frame for the envelope around a list.
const FRAME_MARGIN: usize = 4 * 1024;
/// How long a PC waits for a phone to change its messages (`sms.mark_unread`, `sms.delete`).
/// The phone gives its shell up to 30 s per write (`SMS_WRITE_MS`) and then reads the result
/// back, so an answer can take longer than an ordinary request's: giving up before it would
/// tell the user the phone isn't connected after it deleted.
const CHANGE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(45);

impl Shared {
    fn sms_target(&self, session: &Session) -> bool {
        self.is_desktop(&session.peer)
            && self.toggle_on(&session.peer, TOGGLE)
            && self.store.get_peer(&session.peer).ok().flatten().is_some_and(|p| p.caps.contains(sms::SHOW))
    }

    pub(crate) async fn sms_changed(&self, thread: Option<String>) {
        let Ok(env) = Envelope::new(types::SMS_CHANGED, &SmsChanged { thread }) else { return };
        for session in self.live_sessions().into_iter().filter(|s| self.sms_target(s)) {
            let _ = session.send(env.clone()).await;
        }
    }

    fn offers_locally(&self, capability: &str) -> bool {
        self.we_offer(capability)
    }
}

// ---- A PC asking ----

fn allowed(shared: &Shared, peer: &DeviceId) -> Result<()> {
    if shared.toggle_on(peer, TOGGLE) { Ok(()) } else { Err(Error::Denied) }
}

pub(crate) async fn threads(shared: &Shared, session: &Session, limit: u32) -> Result<Vec<SmsThread>> {
    allowed(shared, &session.peer)?;
    let limit = limit.clamp(1, sms::MAX_PAGE);
    let env = Envelope::new(types::SMS_THREADS, &SmsThreadsGet { limit })?;
    let SmsThreads { mut threads } =
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect_body(types::SMS_THREADS)?;
    threads.truncate(limit as usize);
    for t in &mut threads {
        if t.photo.as_ref().is_some_and(|p| p.len() > sms::MAX_PHOTO_BYTES) {
            t.photo = None;
        }
    }
    Ok(threads)
}

pub(crate) async fn messages(
    shared: &Shared,
    session: &Session,
    thread: String,
    before: Option<i64>,
    limit: u32,
) -> Result<Vec<SmsMessage>> {
    allowed(shared, &session.peer)?;
    let limit = limit.clamp(1, sms::MAX_PAGE);
    let env = Envelope::new(types::SMS_MESSAGES, &SmsMessagesGet { thread, before, limit })?;
    let SmsMessages { mut messages } =
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect_body(types::SMS_MESSAGES)?;
    messages.truncate(limit as usize);
    Ok(messages)
}

/// The SIMs `session`'s phone texts from, to pick one for [`send`]; none from
/// a phone that doesn't list them.
pub(crate) async fn sims(shared: &Shared, session: &Session) -> Result<CallSims> {
    allowed(shared, &session.peer)?;
    if !peer_offers(shared, session, sms::SIMS) {
        return Ok(CallSims::default());
    }
    let env = Envelope::new(types::SMS_SIMS, &CallSims::default())?;
    let sims: CallSims =
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect_body(types::SMS_SIMS)?;
    if !sims.is_valid() {
        return Err(Error::Protocol("invalid SIM list".into()));
    }
    Ok(sims)
}

/// Asks a phone to mark a conversation's texts read in its own messages.
/// `Unsupported` from a phone that doesn't offer it.
pub(crate) async fn mark_read(shared: &Shared, session: &Session, thread: String) -> Result<()> {
    allowed(shared, &session.peer)?;
    if !peer_offers(shared, session, sms::MARK_READ) {
        return Err(Error::Unsupported);
    }
    let body = SmsMarkRead { thread };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid conversation".into()));
    }
    let env = Envelope::new(types::SMS_MARK_READ, &body)?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Asks a phone to mark a conversation's latest received text (or the one
/// `message` names) unread in its own messages. `Unsupported` from a phone
/// that doesn't offer it.
pub(crate) async fn mark_unread(
    shared: &Shared,
    session: &Session,
    thread: String,
    message: Option<String>,
) -> Result<()> {
    allowed(shared, &session.peer)?;
    if !peer_offers(shared, session, sms::MARK_UNREAD) {
        return Err(Error::Unsupported);
    }
    let body = SmsMarkUnread { thread, message };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid conversation".into()));
    }
    let env = Envelope::new(types::SMS_MARK_UNREAD, &body)?;
    session.request(env, CHANGE_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Asks a phone to delete a conversation (`messages` empty) or those of its
/// messages from its own messages. Not undoable. `before` (ms), required for a whole
/// conversation and refused with `messages`, keeps its newer texts: only what the PC showed is
/// deleted. `Unsupported` from a phone that doesn't offer it.
pub(crate) async fn delete(
    shared: &Shared,
    session: &Session,
    thread: String,
    messages: Vec<String>,
    before: Option<i64>,
) -> Result<()> {
    allowed(shared, &session.peer)?;
    if !peer_offers(shared, session, sms::DELETE) {
        return Err(Error::Unsupported);
    }
    let body = SmsDelete { thread, messages, before };
    if !body.is_valid() {
        return Err(Error::Protocol("invalid conversation".into()));
    }
    let env = Envelope::new(types::SMS_DELETE, &body)?;
    session.request(env, CHANGE_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

fn peer_offers(shared: &Shared, session: &Session, cap: &str) -> bool {
    shared.store.peer_has_cap(&session.peer, cap).unwrap_or(false)
}

/// Sends a text through `session`'s phone, on `sim` (an id from [`sims`]) or
/// its default. With `group` and more than one number, one group text to them
/// all (#720), only through a phone offering `sms.group`: a phone without it
/// would text each number, so it isn't asked.
pub(crate) async fn send(
    shared: &Shared,
    session: &Session,
    to: Vec<String>,
    body: String,
    attachments: Vec<SmsAttachment>,
    sim: Option<String>,
    group: bool,
) -> Result<()> {
    allowed(shared, &session.peer)?;
    let group = group && to.len() > 1;
    if group && !peer_offers(shared, session, sms::GROUP) {
        return Err(Error::Unsupported);
    }
    let sim = sim.filter(|_| peer_offers(shared, session, sms::SIMS));
    let send = SmsSend { to, body, attachments, sim, group };
    if !send.is_valid() {
        let any_oversized = send.attachments.iter().any(|a| a.data.len() > sms::MAX_ATTACHMENT_BYTES);
        return Err(
            if send.body.len() > sms::MAX_SEND_BYTES
                || any_oversized
                || send.attachments.len() > sms::MAX_ATTACHMENTS
            {
                Error::TooLarge
            } else {
                Error::Protocol("invalid text".into())
            },
        );
    }
    let env = Envelope::new(types::SMS_SEND, &send)?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

pub(crate) async fn part(shared: &Shared, session: &Session, id: String) -> Result<(String, Vec<u8>)> {
    allowed(shared, &session.peer)?;
    let env = Envelope::new(types::SMS_PART, &SmsPartGet { id })?;
    let SmsPartData { mime, data } =
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect_body(types::SMS_PART)?;
    if data.len() > sms::MAX_PART_BYTES {
        return Err(Error::TooLarge);
    }
    let mime = mime.trim().to_owned();
    if mime.is_empty() || mime.chars().any(char::is_control) {
        return Err(Error::Protocol("invalid MMS part mime".into()));
    }
    Ok((mime, data))
}

// ---- The phone answering ----

/// Handles `sms.*`. Returns false for other types.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    if env.t == types::SMS_CHANGED {
        let SmsChanged { thread } = env.body()?;
        if shared.offers_locally(sms::SHOW) && shared.toggle_on(&session.peer, TOGGLE) {
            shared.emit(NodeEvent::SmsChanged { device: session.peer, thread });
        }
        return Ok(true);
    }
    if ![
        types::SMS_THREADS,
        types::SMS_MESSAGES,
        types::SMS_SEND,
        types::SMS_PART,
        types::SMS_SIMS,
        types::SMS_MARK_READ,
        types::SMS_MARK_UNREAD,
        types::SMS_DELETE,
    ]
    .contains(&env.t.as_str())
    {
        return Ok(false);
    }
    // Reading the phone's messages takes a moment: not on the session's loop.
    let (shared, session, env) = (shared.clone(), session.clone(), env.clone());
    tokio::spawn(async move {
        let reply = answer(&shared, &session, &env).await.unwrap_or_else(|e| {
            tracing::debug!(error = %e, "bad messages request");
            Envelope::error(ErrorCode::BadMessage, "invalid request")
        });
        let _ = session.send(reply.reply_to(env.id)).await;
    });
    Ok(true)
}

async fn answer(shared: &Arc<Shared>, session: &Session, env: &Envelope) -> Result<Envelope> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Ok(Envelope::error(ErrorCode::Denied, "messages are off for this device"));
    }
    let needs = match env.t.as_str() {
        types::SMS_SEND => sms::SEND,
        types::SMS_SIMS => sms::SIMS,
        types::SMS_MARK_READ => sms::MARK_READ,
        types::SMS_MARK_UNREAD => sms::MARK_UNREAD,
        types::SMS_DELETE => sms::DELETE,
        _ => sms::READ,
    };
    if !shared.offers_locally(needs) {
        return Ok(Envelope::error(ErrorCode::Unsupported, "this phone doesn't share messages"));
    }
    let platform = shared.platform.clone();
    let blocking = |f: Box<dyn FnOnce() -> std::result::Result<Envelope, String> + Send>| async move {
        tokio::task::spawn_blocking(f).await.unwrap_or_else(|e| Err(e.to_string()))
    };
    let result = match env.t.as_str() {
        types::SMS_THREADS => {
            let SmsThreadsGet { limit } = env.body()?;
            blocking(Box::new(move || {
                let mut threads = platform.sms_threads(limit.clamp(1, sms::MAX_PAGE))?;
                for t in &mut threads {
                    if t.photo.as_ref().is_some_and(|p| p.len() > sms::MAX_PHOTO_BYTES) {
                        t.photo = None;
                    }
                }
                fit(threads, |threads| Envelope::new(types::SMS_THREADS, &SmsThreads { threads }))
            }))
            .await
        }
        types::SMS_MESSAGES => {
            let SmsMessagesGet { thread, before, limit } = env.body()?;
            blocking(Box::new(move || {
                let messages = platform.sms_messages(&thread, before, limit.clamp(1, sms::MAX_PAGE))?;
                fit(messages, |messages| Envelope::new(types::SMS_MESSAGES, &SmsMessages { messages }))
            }))
            .await
        }
        types::SMS_SEND => {
            let send: SmsSend = env.body()?;
            if !send.is_valid() {
                return Ok(Envelope::error(ErrorCode::BadMessage, "invalid text"));
            }
            // A SIM only from a phone that lists them; one that doesn't sends on its default.
            let sim = send.sim.clone().filter(|_| shared.offers_locally(sms::SIMS));
            // One group text only from a phone that offers it; asked anyway, it says so
            // rather than texting each number.
            let group = send.group && send.to.len() > 1;
            if group && !shared.offers_locally(sms::GROUP) {
                return Ok(Envelope::error(ErrorCode::Unsupported, "this phone doesn't send group texts"));
            }
            blocking(Box::new(move || {
                match sim {
                    _ if group => {
                        platform.send_group_sms(&send.to, &send.body, &send.attachments, sim.as_deref())
                    }
                    Some(sim) => platform.send_sms_on(&send.to, &send.body, &send.attachments, &sim),
                    None => platform.send_sms_with_attachments(&send.to, &send.body, &send.attachments),
                }
                .map(|()| Envelope::empty(types::OK))
            }))
            .await
        }
        types::SMS_MARK_READ => {
            let request: SmsMarkRead = env.body()?;
            if !request.is_valid() {
                return Ok(Envelope::error(ErrorCode::BadMessage, "invalid conversation"));
            }
            blocking(Box::new(move || {
                platform.sms_mark_read(&request.thread).map(|()| Envelope::empty(types::OK))
            }))
            .await
        }
        types::SMS_MARK_UNREAD => {
            let request: SmsMarkUnread = env.body()?;
            if !request.is_valid() {
                return Ok(Envelope::error(ErrorCode::BadMessage, "invalid conversation"));
            }
            blocking(Box::new(move || {
                platform
                    .sms_mark_unread(&request.thread, request.message.as_deref())
                    .map(|()| Envelope::empty(types::OK))
            }))
            .await
        }
        types::SMS_DELETE => {
            let request: SmsDelete = env.body()?;
            if !request.is_valid() {
                return Ok(Envelope::error(ErrorCode::BadMessage, "invalid conversation"));
            }
            blocking(Box::new(move || {
                platform
                    .sms_delete(&request.thread, &request.messages, request.before)
                    .map(|()| Envelope::empty(types::OK))
            }))
            .await
        }
        types::SMS_SIMS => {
            blocking(Box::new(move || {
                let mut sims = platform.sms_sims()?;
                sims.sims.truncate(calls::MAX_SIMS);
                if !sims.is_valid() {
                    return Err("the phone's SIM list didn't check out".to_owned());
                }
                Envelope::new(types::SMS_SIMS, &sims).map_err(|e| e.to_string())
            }))
            .await
        }
        _ => {
            let SmsPartGet { id } = env.body()?;
            blocking(Box::new(move || {
                let (mime, data) = platform.sms_part(&id)?;
                if data.len() > sms::MAX_PART_BYTES {
                    return Ok(Envelope::error(ErrorCode::FrameTooLarge, "too large"));
                }
                Envelope::new(types::SMS_PART, &SmsPartData { mime, data }).map_err(|e| e.to_string())
            }))
            .await
        }
    };
    Ok(result.unwrap_or_else(|reason| {
        tracing::warn!(reason, t = env.t, "a messages request failed");
        Envelope::error(ErrorCode::Internal, "the phone couldn't do it")
    }))
}

/// The envelope for as many of `items` (newest first) as fit in a frame.
pub(crate) fn fit<T: Clone>(
    mut items: Vec<T>,
    wrap: impl Fn(Vec<T>) -> std::result::Result<Envelope, nectarlink_protocol::ProtocolError>,
) -> std::result::Result<Envelope, String> {
    let had_items = !items.is_empty();
    loop {
        let env = wrap(items.clone()).map_err(|e| e.to_string())?;
        if env.to_cbor().len() + FRAME_MARGIN <= MAX_FRAME_LEN {
            return Ok(env);
        }
        // Drop the oldest quarter and try again. With nothing left, an
        // empty list would read as "there's none", so it's an error.
        let keep = items.len() - items.len().div_ceil(4);
        items.truncate(keep);
        if items.is_empty() && had_items {
            return Err("the newest item is too large to send".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_too_large_for_a_frame_is_an_error_not_an_empty_list() {
        let message = SmsMessage {
            id: "1".into(),
            thread: "1".into(),
            address: "+1555".into(),
            body: "x".repeat(MAX_FRAME_LEN),
            date: 1,
            outgoing: false,
            status: None,
            parts: Vec::new(),
            sim: None,
        };
        let wrap = |messages| Envelope::new(types::SMS_MESSAGES, &SmsMessages { messages });
        assert!(fit(vec![message], wrap).is_err());
        assert!(fit(Vec::<SmsMessage>::new(), wrap).is_ok(), "an empty list is still fine");
    }

    #[test]
    fn long_lists_are_cut_to_fit_a_frame() {
        let message = |i: usize| SmsMessage {
            id: i.to_string(),
            thread: "1".into(),
            address: "+1555".into(),
            body: "x".repeat(20_000),
            date: i as i64,
            outgoing: false,
            status: None,
            parts: Vec::new(),
            sim: None,
        };
        let env = fit((0..100).map(message).collect(), |messages| {
            Envelope::new(types::SMS_MESSAGES, &SmsMessages { messages })
        })
        .unwrap();
        assert!(env.to_cbor().len() <= MAX_FRAME_LEN);
        let SmsMessages { messages } = env.body().unwrap();
        assert!(messages.len() >= 30 && messages.len() < 100, "{}", messages.len());
        assert_eq!(messages[0].id, "0", "the newest stay");
    }
}
