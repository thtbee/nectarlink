// SPDX-License-Identifier: MPL-2.0
//! Text messages (docs/protocol/sms.md): a PC lists a phone's
//! conversations and their messages, fetches pictures in them, and sends
//! texts through the phone; the phone says when something changed.

use std::sync::Arc;

use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode, MAX_FRAME_LEN,
    messages::{
        CallSims, SmsAttachment, SmsChanged, SmsDelete, SmsFound, SmsMarkRead, SmsMarkUnread, SmsMessage,
        SmsMessages, SmsMessagesGet, SmsPartData, SmsPartGet, SmsPlace, SmsResults, SmsSearch, SmsSend,
        SmsThread, SmsThreads, SmsThreadsGet, calls, is_oversized_picture, sms, types,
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
            if !self.holds_new_things(&session) {
                let _ = session.send(env.clone()).await;
            }
        }
    }

    /// The phone is back near `session`'s PC: says that texts and calls
    /// changed, which it kept quiet about, and which call is going on.
    pub(crate) async fn send_missed_texts_and_calls(&self, session: &Arc<Session>) {
        if self.sms_target(session)
            && let Ok(env) = Envelope::new(types::SMS_CHANGED, &SmsChanged { thread: None })
        {
            let _ = session.send(env).await;
        }
        self.send_call_log_changed(session).await;
        self.send_call_state(session).await;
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
    list_threads(shared, session, SmsThreadsGet { limit, ..Default::default() }).await
}

/// The conversations after `before`, newest first. `Unsupported` from a phone that doesn't
/// offer it.
pub(crate) async fn threads_before(
    shared: &Shared,
    session: &Session,
    before: SmsPlace,
    limit: u32,
) -> Result<Vec<SmsThread>> {
    allowed(shared, &session.peer)?;
    if !peer_offers(shared, session, sms::HISTORY) {
        return Err(Error::Unsupported);
    }
    let get = SmsThreadsGet { limit, before: Some(before.clone()), with: Vec::new() };
    let mut threads = list_threads(shared, session, get).await?;
    // Never the same again, or asking on wouldn't end.
    threads.retain(|t| before.is_followed_by(t.date, &t.id));
    Ok(threads)
}

/// The conversations with exactly `people`, however their numbers are written. `Unsupported`
/// from a phone that doesn't offer it.
pub(crate) async fn threads_with(
    shared: &Shared,
    session: &Session,
    people: Vec<String>,
) -> Result<Vec<SmsThread>> {
    allowed(shared, &session.peer)?;
    if !peer_offers(shared, session, sms::HISTORY) {
        return Err(Error::Unsupported);
    }
    if people.is_empty() {
        return Ok(Vec::new());
    }
    list_threads(shared, session, SmsThreadsGet { limit: sms::MAX_PAGE, before: None, with: people }).await
}

async fn list_threads(shared: &Shared, session: &Session, mut get: SmsThreadsGet) -> Result<Vec<SmsThread>> {
    allowed(shared, &session.peer)?;
    get.limit = get.limit.clamp(1, sms::MAX_PAGE);
    if !get.is_valid() {
        return Err(Error::Protocol("invalid conversations".into()));
    }
    let env = Envelope::new(types::SMS_THREADS, &get)?;
    let answer = session.request(env, crate::session::REQUEST_TIMEOUT).await?;
    let SmsThreads { mut threads } = answer.expect_body(types::SMS_THREADS).map_err(Error::of_answer)?;
    threads.truncate(get.limit as usize);
    drop_bad_photos(&mut threads);
    Ok(threads)
}

fn drop_bad_photos(threads: &mut [SmsThread]) {
    for t in threads {
        if t.photo.as_ref().is_some_and(|p| p.len() > sms::MAX_PHOTO_BYTES || is_oversized_picture(p)) {
            t.photo = None;
        }
    }
}

/// How long a PC waits for a phone to look through all its messages: with years of them, longer
/// than for an ordinary request.
const SEARCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The messages with `text` in them after `before`, newest first; none found: there's no more.
/// `Unsupported` from a phone that doesn't offer it.
pub(crate) async fn search(
    shared: &Shared,
    session: &Session,
    text: String,
    before: Option<SmsPlace>,
    limit: u32,
) -> Result<SmsResults> {
    allowed(shared, &session.peer)?;
    if !peer_offers(shared, session, sms::HISTORY) {
        return Err(Error::Unsupported);
    }
    let limit = limit.clamp(1, sms::MAX_PAGE);
    let search = SmsSearch { text, before, limit };
    if !search.is_valid() {
        return Err(Error::Protocol("invalid search".into()));
    }
    let env = Envelope::new(types::SMS_SEARCH, &search)?;
    let mut results: SmsResults = session
        .request(env, SEARCH_TIMEOUT)
        .await?
        .expect_body(types::SMS_SEARCH)
        .map_err(Error::of_answer)?;
    results.found.truncate(limit as usize);
    if let Some(before) = &search.before {
        results.found.retain(|f| before.is_followed_by(f.date, &f.message));
    }
    results.threads.truncate(limit as usize);
    drop_bad_photos(&mut results.threads);
    Ok(results)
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
    // As long as a delete gets: a phone that took longer (a picture message, a sleeping
    // radio) still sent it, and the user, told it failed, sent it again.
    let (reply, went_out) = session.request_tracked(env, CHANGE_TIMEOUT).await;
    reply.map_err(|e| unanswered(e, went_out))?.expect(types::OK)?;
    Ok(())
}

/// Why no answer came to a text: [`Error::Timeout`] when the phone was asked and may have sent
/// it, also when the link went before it answered; [`Error::Offline`] when it surely didn't.
pub(crate) fn unanswered(error: Error, went_out: bool) -> Error {
    match error {
        Error::Offline | Error::Timeout if went_out => Error::Timeout,
        Error::Offline | Error::Timeout => Error::Offline,
        other => other,
    }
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
        types::SMS_SEARCH,
    ]
    .contains(&env.t.as_str())
    {
        return Ok(false);
    }
    let reply = answer(shared, session, env).await.unwrap_or_else(|e| {
        tracing::debug!(error = %e, "bad messages request");
        Envelope::error(ErrorCode::BadMessage, "invalid request")
    });
    session.send(reply.reply_to(env.id)).await?;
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
        types::SMS_SEARCH => sms::HISTORY,
        _ => sms::READ,
    };
    if !shared.offers_locally(needs) {
        return Ok(Envelope::error(ErrorCode::Unsupported, "this phone doesn't share messages"));
    }
    if matches!(env.t.as_str(), types::SMS_SEND | types::SMS_DELETE)
        && let Err(refusal) =
            crate::proximity::check_in_time(shared, session, crate::proximity::Trusted::Texts).await
    {
        return Ok(refusal);
    }
    // Texts that came in since then stay on this phone while it's away.
    let away_since = shared.away_since(&session.peer);
    let platform = shared.platform.clone();
    let blocking = |f: Box<dyn FnOnce() -> std::result::Result<Envelope, String> + Send>| async move {
        tokio::task::spawn_blocking(f).await.unwrap_or_else(|e| Err(e.to_string()))
    };
    let result = match env.t.as_str() {
        types::SMS_THREADS => {
            let get: SmsThreadsGet = env.body()?;
            if !get.is_valid() {
                return Ok(Envelope::error(ErrorCode::BadMessage, "invalid conversations"));
            }
            let history = get.before.is_some() || !get.with.is_empty();
            if history && !shared.offers_locally(sms::HISTORY) {
                return Ok(Envelope::error(ErrorCode::Unsupported, "this phone only lists its latest"));
            }
            blocking(Box::new(move || {
                let limit = get.limit.clamp(1, sms::MAX_PAGE);
                let newest = |thread: &str, before| platform.sms_messages(thread, before, 1);
                let mut threads = if let Some(before) = &get.before {
                    threads_after(
                        before,
                        limit,
                        away_since,
                        |before, limit| match before {
                            Some(before) => platform.sms_threads_before(before, limit),
                            None => platform.sms_threads(limit),
                        },
                        newest,
                    )?
                } else if !get.with.is_empty() {
                    let mut threads = platform.sms_threads_with(&get.with)?;
                    if let Some(since) = away_since {
                        threads = as_they_were(threads, since, newest)?;
                    }
                    threads.truncate(limit as usize);
                    threads
                } else {
                    threads_page(limit, away_since, |limit| platform.sms_threads(limit), newest)?
                };
                drop_bad_photos(&mut threads);
                fit_without_photos(
                    threads,
                    |t| t.photo = None,
                    |threads| Envelope::new(types::SMS_THREADS, &SmsThreads { threads }),
                )
            }))
            .await
        }
        types::SMS_MESSAGES => {
            let SmsMessagesGet { thread, before, limit } = env.body()?;
            blocking(Box::new(move || {
                let limit = limit.clamp(1, sms::MAX_PAGE);
                let messages = messages_page(before, limit, away_since, |before| {
                    platform.sms_messages(&thread, before, limit)
                })?;
                fit(messages, |messages| Envelope::new(types::SMS_MESSAGES, &SmsMessages { messages }))
            }))
            .await
        }
        types::SMS_SEARCH => {
            let search: SmsSearch = env.body()?;
            if !search.is_valid() {
                return Ok(Envelope::error(ErrorCode::BadMessage, "invalid search"));
            }
            blocking(Box::new(move || {
                let text = search.text.trim();
                let SmsResults { mut found, mut threads } = search_page(
                    search.before,
                    search.limit.clamp(1, sms::MAX_PAGE),
                    away_since,
                    |before, limit| platform.sms_search(text, before, limit),
                    |thread, before| platform.sms_messages(thread, before, 1),
                )?;
                for f in &mut found {
                    f.text = piece_of(&f.text, text);
                }
                drop_bad_photos(&mut threads);
                fit_without_photos(
                    threads,
                    |t| t.photo = None,
                    |threads| {
                        let found = found.clone();
                        Envelope::new(types::SMS_SEARCH, &SmsResults { found, threads })
                    },
                )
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

/// One page of a conversation, newest first. With `away_since`, without the
/// texts that came in from then on; those sent from the phone stay.
fn messages_page(
    before: Option<i64>,
    limit: u32,
    away_since: Option<i64>,
    read: impl Fn(Option<i64>) -> std::result::Result<Vec<SmsMessage>, String>,
) -> std::result::Result<Vec<SmsMessage>, String> {
    let page = read(before)?;
    let Some(since) = away_since.filter(|since| page.iter().any(|m| !m.outgoing && m.date >= *since)) else {
        return Ok(page);
    };
    let mut messages: Vec<SmsMessage> = page.into_iter().filter(|m| m.outgoing && m.date >= since).collect();
    messages.extend(read(Some(since))?);
    messages.truncate(limit as usize);
    Ok(messages)
}

/// The latest conversations, at most `limit`. With `away_since`, as they were then: more are read,
/// so that leaving some out doesn't make the list shorter than asked for, which a PC takes for
/// all there are.
fn threads_page(
    limit: u32,
    away_since: Option<i64>,
    list: impl Fn(u32) -> std::result::Result<Vec<SmsThread>, String>,
    newest: impl Fn(&str, Option<i64>) -> std::result::Result<Vec<SmsMessage>, String>,
) -> std::result::Result<Vec<SmsThread>, String> {
    let Some(since) = away_since else { return list(limit) };
    let mut threads = as_they_were(list(sms::MAX_PAGE)?, since, newest)?;
    threads.truncate(limit as usize);
    Ok(threads)
}

/// The conversations after `before`, at most `limit`. With `away_since`, those that got something
/// since are where they were then: each may belong on this page, wherever it's listed now.
/// `list`: a page after a place, or from the newest on.
fn threads_after(
    before: &SmsPlace,
    limit: u32,
    away_since: Option<i64>,
    list: impl Fn(Option<&SmsPlace>, u32) -> std::result::Result<Vec<SmsThread>, String>,
    newest: impl Fn(&str, Option<i64>) -> std::result::Result<Vec<SmsMessage>, String>,
) -> std::result::Result<Vec<SmsThread>, String> {
    let Some(since) = away_since else { return list(Some(before), limit) };
    let mut changed = Vec::new();
    let mut page = list(None, sms::MAX_PAGE)?;
    while let Some(last) = page.last().map(|t| SmsPlace { date: t.date, id: t.id.clone() }) {
        changed.extend(page.into_iter().filter(|t| t.date >= since));
        if last.date < since {
            break;
        }
        page = list(Some(&last), sms::MAX_PAGE)?;
    }
    let mut threads = as_they_were(changed, since, newest)?;
    // The others are all from before then.
    let then = SmsPlace { date: since, id: "0".into() };
    let start = if before.date >= since { &then } else { before };
    threads.extend(list(Some(start), limit)?);
    threads.retain(|t| before.is_followed_by(t.date, &t.id));
    threads.sort_by_key(|t| std::cmp::Reverse(SmsPlace::order(t.date, &t.id)));
    threads.truncate(limit as usize);
    Ok(threads)
}

/// Up to `limit` of the messages a search finds after `before`. With `away_since`, without those
/// that came in from then on, their conversations as they were: nothing shows here that the list
/// and the conversation itself hide. More are read in place of the ones left out, as an answer
/// with nothing in it says there's no more.
fn search_page(
    mut before: Option<SmsPlace>,
    limit: u32,
    away_since: Option<i64>,
    read: impl Fn(Option<&SmsPlace>, u32) -> std::result::Result<SmsResults, String>,
    newest: impl Fn(&str, Option<i64>) -> std::result::Result<Vec<SmsMessage>, String>,
) -> std::result::Result<SmsResults, String> {
    let mut results = SmsResults::default();
    let mut checked = std::collections::HashSet::new();
    while results.found.len() < limit as usize {
        let page = read(before.as_ref(), limit)?;
        // A phone gives as many as it's asked for, while it has them.
        let is_last = page.found.len() < limit as usize;
        before = page.found.last().map(|f| f.place());
        let fresh: Vec<SmsThread> =
            page.threads.into_iter().filter(|t| checked.insert(t.id.clone())).collect();
        if let Some(since) = away_since {
            results.threads.extend(as_they_were(fresh, since, &newest)?);
        } else {
            results.threads.extend(fresh);
        }
        let shows = |f: &SmsFound| {
            (f.outgoing || away_since.is_none_or(|since| f.date < since))
                // The phone's store can hold messages of a conversation that's gone.
                && results.threads.iter().any(|t| t.id == f.thread)
        };
        results.found.extend(page.found.into_iter().filter(shows));
        if is_last {
            break;
        }
    }
    results.found.truncate(limit as usize);
    results.threads.retain(|t| results.found.iter().any(|f| f.thread == t.id));
    if away_since.is_some() {
        results.threads.sort_by_key(|t| std::cmp::Reverse(SmsPlace::order(t.date, &t.id)));
    }
    Ok(results)
}

/// The piece of `body` around `text`, on one line, with … where it's cut.
fn piece_of(body: &str, text: &str) -> String {
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let line: Vec<char> = body.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
    if line.len() <= sms::PIECE_CHARS {
        return line.into_iter().collect();
    }
    let text: Vec<char> = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().map(fold).collect();
    let found = line
        .windows(text.len().max(1))
        .position(|w| w.iter().copied().map(fold).eq(text.iter().copied()))
        .unwrap_or(0);
    // A little of what comes before it, from the start of a word: a row shows only its first words.
    let mut start = found.saturating_sub(sms::PIECE_CHARS / 10).min(line.len() - sms::PIECE_CHARS);
    if start > 0 {
        start = (start..found).find(|i| line[*i - 1] == ' ').unwrap_or(start);
    }
    let end = (start + sms::PIECE_CHARS).min(line.len());
    let mut piece = String::new();
    if start > 0 {
        piece.push('…');
    }
    piece.extend(&line[start..end]);
    if end < line.len() {
        piece.push('…');
    }
    piece
}

/// `threads` as they were before the texts that came in from `since` on. One
/// that has nothing older is left out.
fn as_they_were(
    threads: Vec<SmsThread>,
    since: i64,
    newest: impl Fn(&str, Option<i64>) -> std::result::Result<Vec<SmsMessage>, String>,
) -> std::result::Result<Vec<SmsThread>, String> {
    let mut shown = Vec::with_capacity(threads.len());
    for mut thread in threads {
        if thread.date >= since {
            thread.unread = 0;
            thread.fresh = thread.fresh.map(|_| 0);
            // Its newest text is the user's own: that one can show.
            let own = newest(&thread.id, None)?.first().is_some_and(|m| m.outgoing);
            if !own {
                let Some(last) = newest(&thread.id, Some(since))?.into_iter().next() else { continue };
                thread.snippet = last.body;
                thread.date = last.date;
            }
        }
        shown.push(thread);
    }
    shown.sort_by_key(|t| std::cmp::Reverse(SmsPlace::order(t.date, &t.id)));
    Ok(shown)
}

/// [`fit`], for items with a photo: the photos go first, from the last items on, so that names
/// and numbers aren't left out for them.
pub(crate) fn fit_without_photos<T: Clone>(
    mut items: Vec<T>,
    drop_photo: impl Fn(&mut T),
    wrap: impl Fn(Vec<T>) -> std::result::Result<Envelope, nectarlink_protocol::ProtocolError>,
) -> std::result::Result<Envelope, String> {
    let mut with_photos = items.len();
    while with_photos > 0 {
        let env = wrap(items.clone()).map_err(|e| e.to_string())?;
        if env.to_cbor().len() + FRAME_MARGIN <= MAX_FRAME_LEN {
            return Ok(env);
        }
        let keep = with_photos / 2;
        items[keep..with_photos].iter_mut().for_each(&drop_photo);
        with_photos = keep;
    }
    fit(items, wrap)
}

/// The envelope for as many of `items` (newest first) as fit in a frame. The other side can't
/// tell a cut list from a short one: it asks on until nothing new comes.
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
    fn only_a_text_the_phone_never_got_surely_wasnt_sent() {
        for lost in [|| Error::Offline, || Error::Timeout] {
            assert!(matches!(unanswered(lost(), true), Error::Timeout));
            assert!(matches!(unanswered(lost(), false), Error::Offline));
        }
        assert!(matches!(unanswered(Error::Denied, true), Error::Denied));
    }

    fn text(date: i64, outgoing: bool) -> SmsMessage {
        SmsMessage {
            id: date.to_string(),
            thread: "1".into(),
            address: "+1555".into(),
            body: format!("at {date}"),
            date,
            outgoing,
            status: None,
            parts: Vec::new(),
            sim: None,
        }
    }

    /// Reads `all` (newest first) as a phone does.
    fn read(all: &[SmsMessage], before: Option<i64>, limit: usize) -> Vec<SmsMessage> {
        all.iter().filter(|m| before.is_none_or(|b| m.date < b)).take(limit).cloned().collect()
    }

    #[test]
    fn texts_that_came_in_while_away_are_left_out_of_a_page() {
        let all = [text(60, false), text(50, true), text(40, false), text(30, false), text(20, false)];
        let page = |before, limit: u32, since| {
            let messages =
                messages_page(before, limit, since, |b| Ok(read(&all, b, limit as usize))).unwrap();
            messages.iter().map(|m| m.date).collect::<Vec<_>>()
        };
        assert_eq!(page(None, 3, None), [60, 50, 40], "near: everything");
        assert_eq!(page(None, 3, Some(35)), [50, 30, 20], "a full page without the new ones");
        assert_eq!(page(Some(30), 3, Some(35)), [20], "older pages are as they were");
        assert_eq!(page(None, 3, Some(70)), [60, 50, 40], "nothing new");
        assert!(page(None, 3, Some(0)).iter().all(|d| *d == 50), "all of it came in while away");
    }

    #[test]
    fn conversations_show_as_they_were_before_going_away() {
        let thread = |id: &str, date| SmsThread {
            id: id.into(),
            addresses: vec!["+1555".into()],
            names: Vec::new(),
            snippet: "newest".into(),
            date,
            unread: 2,
            fresh: Some(1),
            photo: None,
        };
        let threads = vec![thread("in", 60), thread("own", 55), thread("new", 50), thread("old", 30)];
        let shown = as_they_were(threads, 40, |id, before| {
            let all = match id {
                "in" => vec![text(60, false), text(20, false)],
                "own" => vec![text(55, true)],
                _ => vec![text(50, false)],
            };
            Ok(read(&all, before, 1))
        })
        .unwrap();
        let shown: Vec<_> =
            shown.iter().map(|t| (t.id.as_str(), t.snippet.as_str(), t.date, t.unread)).collect();
        assert_eq!(shown, [("own", "newest", 55, 0), ("old", "newest", 30, 2), ("in", "at 20", 20, 0)]);
    }

    fn found(date: i64, thread: &str, outgoing: bool) -> SmsFound {
        SmsFound {
            thread: thread.into(),
            message: format!("sms:{date}"),
            date,
            outgoing,
            text: format!("tea at {date}"),
        }
    }

    fn conversation(id: &str, date: i64) -> SmsThread {
        SmsThread {
            id: id.into(),
            addresses: vec!["+1555".into()],
            names: Vec::new(),
            snippet: format!("at {date}"),
            date,
            unread: 1,
            fresh: Some(1),
            photo: None,
        }
    }

    #[test]
    fn a_search_shows_nothing_that_came_in_while_away() {
        // By conversation: "1" has a new text and older ones, "2" only new ones, "3" one sent
        // from the phone meanwhile.
        let all = [
            found(70, "1", false),
            found(65, "2", false),
            found(60, "3", true),
            found(50, "1", false),
            found(30, "1", false),
            found(20, "3", false),
        ];
        let asked = std::cell::Cell::new(0);
        let read = |before: Option<&SmsPlace>, limit: u32| {
            asked.set(asked.get() + 1);
            let found: Vec<SmsFound> = all
                .iter()
                .filter(|f| before.is_none_or(|b| b.is_followed_by(f.date, &f.message)))
                .take(limit as usize)
                .cloned()
                .collect();
            let threads = [conversation("1", 70), conversation("2", 65), conversation("3", 60)]
                .into_iter()
                .filter(|t| found.iter().any(|f| f.thread == t.id))
                .collect();
            Ok(SmsResults { found, threads })
        };
        let newest = |thread: &str, before: Option<i64>| {
            let of: Vec<SmsMessage> =
                all.iter().filter(|f| f.thread == thread).map(|f| text(f.date, f.outgoing)).collect();
            Ok(self::read(&of, before, 1))
        };
        let search = |before, limit, since| {
            let r = search_page(before, limit, since, read, newest).unwrap();
            let threads: Vec<_> =
                r.threads.iter().map(|t| (t.id.clone(), t.date, t.snippet.clone(), t.unread)).collect();
            (r.found.iter().map(|f| f.date).collect::<Vec<_>>(), threads)
        };

        let (near, _) = search(None, 10, None);
        assert_eq!(near, [70, 65, 60, 50, 30, 20], "near: everything");
        assert_eq!(asked.get(), 1);

        let (away, threads) = search(None, 10, Some(55));
        assert_eq!(away, [60, 50, 30, 20], "what came in stays on the phone; what was sent from it shows");
        // Nor do the new texts show as the latest ones of the conversations found.
        assert_eq!(
            threads,
            [("3".to_owned(), 60, "at 60".to_owned(), 0), ("1".to_owned(), 50, "at 50".to_owned(), 0)]
        );

        // A page with only new ones isn't the end: the PC would stop asking.
        assert_eq!(search(None, 2, Some(55)).0, [60, 50]);
        assert_eq!(search(Some(found(50, "1", false).place()), 2, Some(55)).0, [30, 20]);
        assert_eq!(search(None, 10, Some(0)).0, [60], "all that came in, came while away");
    }

    #[test]
    fn a_search_reads_on_when_a_pages_only_hits_are_in_a_hidden_conversation() {
        // Conversation "2" started while away (outgoing at 60, then an incoming reply at 65 that
        // didn't match the search). Its newest text came in while away and it has nothing older,
        // so the conversation is hidden and its outgoing hit must not fill a page and stop before
        // older hits in conversation "1".
        let all = [found(60, "2", true), found(50, "1", false)];
        let read = |before: Option<&SmsPlace>, limit: u32| {
            let found: Vec<SmsFound> = all
                .iter()
                .filter(|f| before.is_none_or(|b| b.is_followed_by(f.date, &f.message)))
                .take(limit as usize)
                .cloned()
                .collect();
            let threads = [conversation("2", 65), conversation("1", 50)]
                .into_iter()
                .filter(|t| found.iter().any(|f| f.thread == t.id))
                .collect();
            Ok(SmsResults { found, threads })
        };
        let newest = |thread: &str, before: Option<i64>| {
            let of = match thread {
                "2" => vec![text(65, false), text(60, true)],
                _ => vec![text(50, false)],
            };
            Ok(self::read(&of, before, 1))
        };

        let r = search_page(None, 1, Some(55), read, newest).unwrap();
        assert_eq!(r.found.iter().map(|f| f.date).collect::<Vec<_>>(), [50]);
        assert_eq!(r.threads.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["1"]);
    }

    #[test]
    fn older_conversations_go_on_from_the_last_one_also_while_away() {
        // Two of one date where a page ends; the two newest got a text while away.
        let all = [
            conversation("9", 90),
            conversation("8", 80),
            conversation("7", 50),
            conversation("12", 40),
            conversation("5", 40),
            conversation("4", 30),
        ];
        let list = |before: Option<&SmsPlace>, limit: u32| {
            let after = |t: &&SmsThread| before.is_none_or(|b| b.is_followed_by(t.date, &t.id));
            Ok(all.iter().filter(after).take(limit as usize).cloned().collect())
        };
        // "9" had something at 35 before; "8" is new altogether.
        let newest = |thread: &str, before: Option<i64>| {
            let of =
                if thread == "9" { vec![text(90, false), text(35, false)] } else { vec![text(80, false)] };
            Ok(read(&of, before, 1))
        };
        let page = |date, id: &str, limit, since| -> Vec<String> {
            let place = SmsPlace { date, id: id.into() };
            let page = threads_after(&place, limit, since, list, newest).unwrap();
            page.into_iter().map(|t| t.id).collect()
        };
        assert_eq!(page(40, "12", 10, None), ["5", "4"]);
        assert_eq!(page(50, "7", 1, None), ["12"]);
        assert_eq!(page(50, "7", 10, Some(60)), ["12", "5", "9", "4"], "where it was then");
        assert_eq!(page(40, "5", 1, Some(60)), ["9"]);
        assert_eq!(page(35, "9", 10, Some(60)), ["4"], "and only once");
        assert_eq!(page(70, "3", 2, Some(60)), ["7", "12"]);
    }

    #[test]
    fn a_long_message_is_cut_around_what_was_looked_for() {
        assert_eq!(piece_of("See\n you  there", "you"), "See you there");
        let long = format!("{} The KEY is under the mat. {}", "blah ".repeat(60), "more ".repeat(60));
        let piece = piece_of(&long, "key IS");
        assert!(piece.starts_with("…blah") && piece.ends_with('…'), "{piece}");
        assert!(piece.contains("The KEY is under the mat."), "{piece}");
        assert!(piece.chars().count() <= sms::PIECE_CHARS + 2);
        // Found by the phone though not as it's written here: its start.
        assert!(piece_of(&long, "nothing like it").starts_with("blah blah"));
        assert!(piece_of(&format!("{}Ключ", "я ".repeat(200)), "ключ").ends_with("Ключ"));
    }

    /// A list shorter than asked for says there are no others, and the PC then forgets what was
    /// deleted or archived there.
    #[test]
    fn leaving_out_a_new_conversation_doesnt_shorten_the_list() {
        let all: Vec<SmsThread> = (0..80)
            .map(|i| SmsThread {
                id: i.to_string(),
                addresses: vec!["+1555".into()],
                names: Vec::new(),
                snippet: String::new(),
                date: 100 - i,
                unread: 0,
                fresh: None,
                photo: None,
            })
            .collect();
        let page = |limit, since| {
            let list = |limit: u32| Ok(all.iter().take(limit as usize).cloned().collect());
            // Nothing older in the ones that wrote since.
            let newest = |_: &str, before: Option<i64>| {
                Ok(if before.is_none() { vec![text(100, false)] } else { Vec::new() })
            };
            let shown = threads_page(limit, since, list, newest).unwrap();
            (shown.len(), shown[0].id.clone())
        };
        assert_eq!(page(60, None), (60, "0".into()));
        assert_eq!(page(60, Some(98)), (60, "3".into()));
        assert_eq!(page(100, Some(98)), (77, "3".into()), "all there are");
    }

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

    #[test]
    fn photos_make_way_for_the_rest_of_a_list() {
        let thread = |i: usize| SmsThread {
            id: i.to_string(),
            addresses: vec![format!("+1555{i}")],
            names: vec!["Sam".into()],
            snippet: "hi".into(),
            date: i as i64,
            unread: 0,
            fresh: None,
            photo: Some(vec![7; 16 * 1024]),
        };
        let env = fit_without_photos(
            (0..200).map(thread).collect(),
            |t| t.photo = None,
            |threads| Envelope::new(types::SMS_THREADS, &SmsThreads { threads }),
        )
        .unwrap();
        assert!(env.to_cbor().len() <= MAX_FRAME_LEN);
        let SmsThreads { threads } = env.body().unwrap();
        assert_eq!(threads.len(), 200, "nobody is left out for a photo");
        assert!(threads[0].photo.is_some() && threads[199].photo.is_none());
    }
}
