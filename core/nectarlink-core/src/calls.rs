// SPDX-License-Identifier: MPL-2.0
//! Calls (docs/protocol/calls.md): a phone tells its PCs when a call rings,
//! is answered and ends; a PC can answer, decline or silence it. The call's
//! sound can move to the PC (`call_audio`).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use nectarlink_protocol::{
    Envelope, ErrorCode, ProtocolError,
    messages::{
        CallAction, CallDial, CallLog, CallLogChanged, CallLogEntry, CallLogGet, CallSims, CallState, calls,
        is_dtmf_digit, is_oversized_picture, types,
    },
};

use crate::{DeviceId, Error, Result, events::NodeEvent, node::Shared, session::Session};

/// The device toggle that allows calls for a device.
pub(crate) const TOGGLE: &str = "calls";

/// What a PC can ask a phone to do with a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallCommand {
    Answer,
    /// Declines a ringing call, or hangs up an active one.
    Decline,
    /// Stops the ringing; the call still rings on for the caller.
    Silence,
    /// Mutes (true) or unmutes the phone's microphone on the call.
    Mute(bool),
    /// The speaker (true) or the earpiece.
    Speaker(bool),
    /// Puts the call on hold (true) or takes it off.
    Hold(bool),
    /// A keypad tone: `0`-`9`, `*` or `#`.
    Dtmf(char),
    /// The call's volume up (true) or down.
    Volume(bool),
}

impl CallCommand {
    pub fn as_str(self) -> &'static str {
        match self {
            CallCommand::Answer => calls::ANSWER,
            CallCommand::Decline => calls::DECLINE,
            CallCommand::Silence => calls::SILENCE,
            CallCommand::Mute(true) => calls::MUTE,
            CallCommand::Mute(false) => calls::UNMUTE,
            CallCommand::Speaker(true) => calls::SPEAKER,
            CallCommand::Speaker(false) => calls::EARPIECE,
            CallCommand::Hold(true) => calls::HOLD,
            CallCommand::Hold(false) => calls::UNHOLD,
            CallCommand::Dtmf(_) => calls::DTMF,
            CallCommand::Volume(true) => calls::VOLUME_UP,
            CallCommand::Volume(false) => calls::VOLUME_DOWN,
        }
    }

    /// The command for an action (and, for `dtmf`, its digit).
    pub fn parse(action: &str, digit: Option<&str>) -> Option<CallCommand> {
        Some(match action {
            calls::ANSWER => CallCommand::Answer,
            calls::DECLINE => CallCommand::Decline,
            calls::SILENCE => CallCommand::Silence,
            calls::MUTE => CallCommand::Mute(true),
            calls::UNMUTE => CallCommand::Mute(false),
            calls::SPEAKER => CallCommand::Speaker(true),
            calls::EARPIECE => CallCommand::Speaker(false),
            calls::HOLD => CallCommand::Hold(true),
            calls::UNHOLD => CallCommand::Hold(false),
            calls::DTMF => CallCommand::Dtmf(digit.filter(|d| is_dtmf_digit(d))?.chars().next()?),
            calls::VOLUME_UP => CallCommand::Volume(true),
            calls::VOLUME_DOWN => CallCommand::Volume(false),
            _ => return None,
        })
    }

    /// The `digit` field it goes with.
    fn digit(self) -> Option<String> {
        match self {
            CallCommand::Dtmf(c) => Some(c.to_string()),
            _ => None,
        }
    }

    /// Whether it applies to a call in `state` ("ringing" or "active"),
    /// and whether it needs the phone to control the call (`call.incall`).
    fn fits(self, state: &str) -> bool {
        match self {
            CallCommand::Answer | CallCommand::Silence => state == calls::RINGING,
            CallCommand::Decline => true,
            _ => state == calls::ACTIVE,
        }
    }

    fn needs_in_call(self) -> bool {
        matches!(
            self,
            CallCommand::Mute(_) | CallCommand::Speaker(_) | CallCommand::Hold(_) | CallCommand::Dtmf(_)
        )
    }
}

/// How long a call can ring. Phones stop ringing within a minute or so; a
/// call still "ringing" after this is one whose end was never reported (the
/// app was stopped, say), and must not ring again on a PC that connects.
const RINGING_AT_MOST: Duration = Duration::from_secs(90);

#[derive(Debug)]
enum ActionFailure {
    PlatformRefused,
    WorkerFailed,
}

/// The phone's calls ringing or in progress, for PCs that connect while they
/// go on, each with when it started ringing: its own call and those in apps,
/// which go on beside it. The latest is last, and the one it's on.
#[derive(Debug, Default)]
pub(crate) struct Current(Mutex<Vec<(CallState, Instant)>>);

impl Current {
    /// The call the phone is on: the one that came last.
    pub(crate) fn get(&self) -> Option<CallState> {
        self.all_at(Instant::now()).pop()
    }

    /// The call `id`, also with another one ringing over it.
    pub(crate) fn find(&self, id: &str) -> Option<CallState> {
        self.all_at(Instant::now()).into_iter().find(|c| c.id == id)
    }

    /// The phone's own call, not one in an app.
    pub(crate) fn phone_call(&self) -> Option<CallState> {
        self.all_at(Instant::now()).into_iter().rfind(|c| c.app.is_none())
    }

    /// Every call going on, for a PC that connects, the one the phone is on last.
    async fn for_replay(&self, end_if_idle: impl FnOnce(&str) -> bool + Send + 'static) -> Vec<CallState> {
        if let Some(call) = self.phone_call().filter(|c| c.state == calls::ACTIVE) {
            let id = call.id;
            let checked = id.clone();
            let ended = tokio::task::spawn_blocking(move || end_if_idle(&checked)).await.unwrap_or(false);
            // The platform reports the end asynchronously. Don't replay the old
            // snapshot or discard a different call that arrived during the check.
            if ended {
                self.0.lock().unwrap_or_else(|e| e.into_inner()).retain(|(c, _)| c.id != id);
            }
        }
        self.all_at(Instant::now())
    }

    fn all_at(&self, now: Instant) -> Vec<CallState> {
        let current = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let stale = |call: &CallState, since: Instant| {
            call.state == calls::RINGING && now.saturating_duration_since(since) > RINGING_AT_MOST
        };
        current.iter().filter(|(call, since)| !stale(call, *since)).map(|(call, _)| call.clone()).collect()
    }

    /// Notes what became of `call`. When the one the phone was on ended, the
    /// one it's back on, if any.
    fn set(&self, call: &CallState) -> Option<CallState> {
        let was_on = {
            let mut current = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if call.state == calls::ENDED {
                let last = current.last().is_some_and(|(c, _)| c.id == call.id);
                current.retain(|(c, _)| c.id != call.id);
                last
            } else if let Some((known, since)) = current.iter_mut().find(|(c, _)| c.id == call.id) {
                // The same call ringing again (an update) keeps when it started.
                if known.state != call.state {
                    *since = Instant::now();
                }
                *known = call.clone();
                false
            } else {
                // The phone reports one call of its own at a time, and one in each app: an
                // earlier one is over, even if its end wasn't reported.
                current.retain(|(c, _)| c.app != call.app);
                current.push((call.clone(), Instant::now()));
                false
            }
        };
        was_on.then(|| self.get()).flatten()
    }
}

/// On a PC: the calls each phone said were ringing or going on, as the PC
/// showed them, with the session it last said so on. A call's end can be lost
/// with the link: the phone reconnects before this PC noticed the old session
/// drop, so no "offline" ends it here (#1348). It ends when the phone says it
/// has no call, answers a hang-up with "no such call", or goes on to other
/// calls without naming it again.
#[derive(Debug, Default)]
pub(crate) struct Shown(Mutex<HashMap<DeviceId, Vec<(u64, CallState)>>>);

impl Shown {
    /// Notes a call the PC is told about on session `epoch`. Gives the `ended`
    /// of calls from an earlier session that must be over by now: a phone has
    /// one call of its own, and one from before 0.1.8 only names its latest
    /// call when it reconnects. For another that rang, see [`Self::unnamed`].
    fn note(&self, device: DeviceId, epoch: u64, call: &CallState) -> Vec<CallState> {
        let mut shown = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let calls = shown.entry(device).or_default();
        calls.retain(|(_, c)| c.id != call.id);
        let over = calls
            .extract_if(.., |(noted, c)| {
                *noted != epoch
                    && (call.state == calls::ENDED
                        || (c.state == calls::RINGING && c.app == call.app)
                        || (c.app.is_none() && call.app.is_none()))
            })
            .map(|(_, c)| ended(c))
            .collect();
        if call.state != calls::ENDED {
            calls.push((epoch, call.clone()));
        }
        if calls.is_empty() {
            shown.remove(&device);
        }
        over
    }

    /// Whether a call that rang in an earlier session than `epoch` hasn't been named in it.
    fn has_unnamed(&self, device: DeviceId, epoch: u64) -> bool {
        let shown = self.0.lock().unwrap_or_else(|e| e.into_inner());
        shown.get(&device).is_some_and(|calls| calls.iter().any(|(at, c)| rang_before(*at, c, epoch)))
    }

    /// The `ended` of those: a phone names all its calls at once when it reconnects, and
    /// doesn't ring for long.
    fn unnamed(&self, device: DeviceId, epoch: u64) -> Vec<CallState> {
        let mut shown = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(calls) = shown.get_mut(&device) else { return Vec::new() };
        let over =
            calls.extract_if(.., |(at, c)| rang_before(*at, c, epoch)).map(|(_, c)| ended(c)).collect();
        if calls.is_empty() {
            shown.remove(&device);
        }
        over
    }

    /// The calls shown for `device` are over (or only `id`, when given):
    /// their `ended`, to tell the app.
    fn end(&self, device: DeviceId, id: Option<&str>) -> Vec<CallState> {
        let mut shown = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(calls) = shown.get_mut(&device) else { return Vec::new() };
        let over =
            calls.extract_if(.., |(_, c)| id.is_none_or(|id| c.id == id)).map(|(_, c)| ended(c)).collect();
        if calls.is_empty() {
            shown.remove(&device);
        }
        over
    }

    pub(crate) fn forget(&self, device: &DeviceId) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(device);
    }
}

/// Whether `call`, last named in session `at`, rang before session `epoch`.
fn rang_before(at: u64, call: &CallState, epoch: u64) -> bool {
    at < epoch && call.state == calls::RINGING
}

/// How long after a phone reconnected its calls are all named.
const NAMES_ITS_CALLS_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);

/// The end of `call`, which the phone never told.
fn ended(call: CallState) -> CallState {
    CallState {
        state: calls::ENDED.into(),
        photo: None,
        missed: false,
        since: None,
        controls: None,
        quiet: None,
        ..call
    }
}

/// The end of `call` without who it was or that it was missed.
fn ended_unnamed(call: &CallState) -> CallState {
    CallState { number: None, name: None, photo: None, missed: false, ..call.clone() }
}

fn can_show_state(call: &CallState, supports_silence: impl FnOnce() -> bool) -> bool {
    call.state != calls::RINGING || !call.silenced || supports_silence()
}

impl Shared {
    fn can_send_state(&self, session: &Session, call: &CallState) -> bool {
        can_show_state(call, || self.offers(&session.peer, calls::SILENCED).unwrap_or(false))
    }

    /// Whether this PC takes calls from `session`'s phone.
    fn call_target(&self, session: &Session) -> bool {
        self.is_desktop(&session.peer)
            && self.toggle_on(&session.peer, TOGGLE)
            && self.store.get_peer(&session.peer).ok().flatten().is_some_and(|p| p.caps.contains(calls::SHOW))
    }

    pub(crate) async fn call_changed(&self, call: CallState) -> Result<()> {
        if !call.is_valid() {
            return Err(if call.photo.as_ref().is_some_and(|p| p.len() > calls::MAX_PHOTO_BYTES) {
                Error::TooLarge
            } else {
                Error::Protocol("invalid call".into())
            });
        }
        // The call another one rang over goes on. PCs from before 0.1.8 took it as over
        // with that one, so they all hear of it again.
        let back = self.calls.set(&call);
        let back = match &back {
            Some(call) => Some((call, Envelope::new(types::CALL_STATE, call)?)),
            None => None,
        };
        if call.state == calls::ENDED {
            self.sound_ended_with(&call.id);
        } else {
            // A real call rings or is under way: a sound test would cut into it.
            self.stop_call_audio_tests();
        }
        let env = Envelope::new(types::CALL_STATE, &call)?;
        for session in self.live_sessions().into_iter().filter(|s| self.call_target(s)) {
            if self.holds_new_things(&session) {
                // Only that it's over, for a PC still showing it from before: not who
                // called since.
                if call.state == calls::ENDED
                    && let Ok(env) = Envelope::new(types::CALL_STATE, &ended_unnamed(&call))
                {
                    let _ = session.send(env).await;
                }
                continue;
            }
            if self.can_send_state(&session, &call) {
                let _ = session.send(env.clone()).await;
            }
            if let Some((call, env)) = &back
                && self.can_send_state(&session, call)
            {
                let _ = session.send(env.clone()).await;
            }
        }
        Ok(())
    }

    pub(crate) async fn call_log_changed(&self) {
        for session in self.live_sessions() {
            if !self.holds_new_things(&session) {
                self.send_call_log_changed(&session).await;
            }
        }
    }

    pub(crate) async fn send_call_log_changed(&self, session: &Session) {
        if self.call_target(session)
            && let Ok(env) = Envelope::new(types::CALL_LOG_CHANGED, &CallLogChanged {})
        {
            let _ = session.send(env).await;
        }
    }

    /// Tells a PC that just connected about the calls going on, or that
    /// there's none: one it still shows from before the link dropped ended
    /// meanwhile, and its end never reached it (#1348).
    pub(crate) async fn send_call_state(&self, session: &Arc<Session>) {
        if !self.call_target(session) || self.holds_new_things(session) {
            return;
        }
        // From a phone only: calls in apps come without `call.state` (#434).
        let platform = self.platform.clone();
        let mut calls = self.calls.for_replay(move |id| platform.end_call_if_idle(id)).await;
        if calls.is_empty() && self.reports_calls() {
            calls.push(CallState::no_call());
        }
        for call in calls {
            if self.can_send_state(session, &call)
                && let Ok(env) = Envelope::new(types::CALL_STATE, &call)
            {
                let _ = session.send(env).await;
            }
        }
    }

    /// Whether this device is a phone, whose calls PCs show.
    fn reports_calls(&self) -> bool {
        matches!(
            self.local.read().unwrap_or_else(|e| e.into_inner()).device.kind,
            crate::DeviceKind::Phone | crate::DeviceKind::Tablet
        )
    }

    /// Tells the app the calls shown for `device` are over (only `id`, when
    /// given), if there are any.
    fn end_shown_call(&self, device: DeviceId, id: Option<&str>) {
        let over = self.shown_calls.end(device, id);
        if self.we_offer(calls::SHOW) && self.toggle_on(&device, TOGGLE) {
            for call in over {
                self.emit(NodeEvent::Call { device, call });
            }
        }
    }
}

fn action_error(command: CallCommand, error: ProtocolError) -> Error {
    match error {
        ProtocolError::Remote { code: ErrorCode::Internal, .. } if command == CallCommand::Decline => {
            Error::Declined
        }
        other => other.into(),
    }
}

pub(crate) async fn command(
    shared: &Shared,
    session: &Session,
    id: String,
    command: CallCommand,
) -> Result<()> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    let action = CallAction { id, action: command.as_str().into(), digit: command.digit() };
    let env = Envelope::new(types::CALL_ACTION, &action)?;
    let result = session
        .request(env, crate::session::REQUEST_TIMEOUT)
        .await?
        .expect(types::OK)
        .map_err(|e| action_error(command, e));
    // Hanging up a call the phone no longer has: it's over, whatever this PC
    // still shows (its end was lost with the link, #1348).
    if matches!(result, Err(Error::NotFound)) && command == CallCommand::Decline {
        shared.end_shown_call(session.peer, Some(&action.id));
    }
    result?;
    Ok(())
}

pub(crate) async fn log(
    shared: &Shared,
    session: &Session,
    before: Option<i64>,
    limit: u32,
) -> Result<Vec<CallLogEntry>> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    let limit = limit.clamp(1, calls::MAX_LOG_PAGE);
    let env = Envelope::new(types::CALL_LOG, &CallLogGet { before, limit })?;
    let answer = session.request(env, crate::session::REQUEST_TIMEOUT).await?;
    let CallLog { mut entries } = answer.expect_body(types::CALL_LOG).map_err(Error::of_answer)?;
    entries.truncate(limit as usize);
    for e in &mut entries {
        if e.photo.as_ref().is_some_and(|p| p.len() > calls::MAX_LOG_PHOTO_BYTES || is_oversized_picture(p)) {
            e.photo = None;
        }
    }
    Ok(entries)
}

pub(crate) async fn dial(
    shared: &Shared,
    session: &Session,
    number: String,
    sim: Option<String>,
) -> Result<()> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    // A phone from before `call.sims` dials on its own default either way.
    let sim = sim.filter(|_| peer_offers(shared, session, calls::SIMS));
    let dial = CallDial { number: number.trim().to_owned(), sim };
    if !dial.is_valid() {
        return Err(if dial.number.len() > calls::MAX_TEXT_BYTES {
            Error::TooLarge
        } else {
            Error::Protocol("invalid phone number".into())
        });
    }
    let env = Envelope::new(types::CALL_DIAL, &dial)?;
    session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
    Ok(())
}

/// Whether the device on `session` said it offers `cap` (in its last hello
/// or capability update).
fn peer_offers(shared: &Shared, session: &Session, cap: &str) -> bool {
    shared.store.peer_has_cap(&session.peer, cap).unwrap_or(false)
}

/// The phone's SIMs, to pick one for [`dial`]; none from a phone that
/// doesn't list them.
pub(crate) async fn sims(shared: &Shared, session: &Session) -> Result<CallSims> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Err(Error::Denied);
    }
    if !peer_offers(shared, session, calls::SIMS) {
        return Ok(CallSims::default());
    }
    let env = Envelope::empty(types::CALL_SIMS);
    let sims: CallSims =
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect_body(types::CALL_SIMS)?;
    if !sims.is_valid() {
        return Err(Error::Protocol("invalid SIM list".into()));
    }
    Ok(sims)
}

/// Handles `call.*`. Returns false for other types.
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    let peer = session.peer;
    match env.t.as_str() {
        types::CALL_STATE => {
            let mut call: CallState = env.body()?;
            call.photo = call.photo.filter(|p| !is_oversized_picture(p));
            if call.says_no_call() {
                shared.end_shown_call(peer, None);
                return Ok(true);
            }
            let shows = shared.we_offer(calls::SHOW);
            if shows && call.is_valid() && shared.toggle_on(&peer, TOGGLE) {
                let over = shared.shown_calls.note(peer, session.epoch, &call);
                // The one there is first: an app that hears of the end alone would take the
                // phone as free, and a call that only got another ID as a new one.
                shared.emit(NodeEvent::Call { device: peer, call });
                for over in over {
                    shared.emit(NodeEvent::Call { device: peer, call: over });
                }
                if shared.shown_calls.has_unnamed(peer, session.epoch) {
                    let (node, epoch) = (shared.clone(), session.epoch);
                    shared.runtime.spawn(async move {
                        tokio::time::sleep(NAMES_ITS_CALLS_WITHIN).await;
                        // Gone again before it named them all: the next session tells.
                        if node.session(&peer).is_none_or(|now| now.epoch != epoch) {
                            return;
                        }
                        for over in node.shown_calls.unnamed(peer, epoch) {
                            node.emit(NodeEvent::Call { device: peer, call: over });
                        }
                    });
                }
            }
            Ok(true)
        }
        types::CALL_LOG_CHANGED => {
            let CallLogChanged {} = env.body()?;
            let shows = shared.we_offer(calls::SHOW);
            if shows && shared.toggle_on(&peer, TOGGLE) {
                shared.emit(NodeEvent::CallLogChanged { device: peer });
            }
            Ok(true)
        }
        types::CALL_ACTION => {
            let CallAction { id, action, digit } = env.body()?;
            let current = shared.calls.find(&id);
            let offers = |cap: &str| shared.we_offer(cap);
            let command = CallCommand::parse(&action, digit.as_deref());
            // A call in an app (#434) is answered, declined and ended through the app's own
            // buttons, which the phone reports only when it has them: no call control needed,
            // and none of the phone call's mute, speaker, hold, keypad or silence.
            let app_call = current.as_ref().is_some_and(|c| c.app.is_some());
            let reply = if !shared.toggle_on(&peer, TOGGLE) {
                Envelope::error(ErrorCode::Denied, "calls are off for this device")
            } else if app_call && command.is_some_and(|c| c.needs_in_call() || c == CallCommand::Silence) {
                Envelope::error(ErrorCode::Unsupported, "an app call doesn't take that action")
            } else if !app_call
                && (!offers(calls::CONTROL)
                    || command.is_some_and(|c| c.needs_in_call() && !offers(calls::IN_CALL)))
            {
                Envelope::error(ErrorCode::Unsupported, "this phone doesn't take that call action")
            } else {
                match (command, current) {
                    (None, _) => Envelope::error(ErrorCode::Unsupported, "unknown action"),
                    (Some(command), Some(call)) if command.fits(&call.state) => {
                        let platform = shared.platform.clone();
                        match tokio::task::spawn_blocking(move || {
                            platform.call_command(&id, command).map_err(|_| ActionFailure::PlatformRefused)
                        })
                        .await
                        .unwrap_or(Err(ActionFailure::WorkerFailed))
                        {
                            Ok(()) => Envelope::empty(types::OK),
                            // The call ended meanwhile (a second Hang up, say): it's not there to act on.
                            Err(_) if shared.calls.find(&call.id).is_none() => {
                                Envelope::error(ErrorCode::NotFound, "no such call")
                            }
                            Err(reason) => {
                                tracing::warn!(?reason, action = command.as_str(), "a call action failed");
                                Envelope::error(ErrorCode::Internal, "the phone couldn't do it")
                            }
                        }
                    }
                    _ => Envelope::error(ErrorCode::NotFound, "no such call"),
                }
            };
            session.send(reply.reply_to(env.id)).await?;
            Ok(true)
        }
        types::CALL_LOG | types::CALL_DIAL | types::CALL_SIMS => {
            let reply = answer_log_or_dial(shared, session, env).await.unwrap_or_else(|e| {
                tracing::debug!(error = %e, "bad call request");
                Envelope::error(ErrorCode::BadMessage, "invalid request")
            });
            session.send(reply.reply_to(env.id)).await?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

async fn answer_log_or_dial(shared: &Arc<Shared>, session: &Session, env: &Envelope) -> Result<Envelope> {
    if !shared.toggle_on(&session.peer, TOGGLE) {
        return Ok(Envelope::error(ErrorCode::Denied, "calls are off for this device"));
    }
    let offers = |cap: &str| shared.we_offer(cap);
    let platform = shared.platform.clone();
    let result = match env.t.as_str() {
        types::CALL_SIMS => {
            if !offers(calls::SIMS) {
                return Ok(Envelope::error(ErrorCode::Unsupported, "this phone doesn't list its SIMs"));
            }
            tokio::task::spawn_blocking(move || {
                let mut sims = platform.call_sims()?;
                sims.sims.truncate(calls::MAX_SIMS);
                if !sims.is_valid() {
                    return Err("the phone's SIM list didn't check out".to_owned());
                }
                Envelope::new(types::CALL_SIMS, &sims).map_err(|e| e.to_string())
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        }
        types::CALL_LOG => {
            if !offers(calls::LOG) {
                return Ok(Envelope::error(ErrorCode::Unsupported, "this phone doesn't share recent calls"));
            }
            let CallLogGet { before, limit } = env.body()?;
            let limit = limit.clamp(1, calls::MAX_LOG_PAGE);
            // Calls since the phone went away stay on it.
            let since = shared.away_since(&session.peer);
            let before = before.into_iter().chain(since).min();
            tokio::task::spawn_blocking(move || {
                let mut entries = platform.call_log(before, limit)?;
                for e in &mut entries {
                    if e.photo
                        .as_ref()
                        .is_some_and(|p| p.len() > calls::MAX_LOG_PHOTO_BYTES || is_oversized_picture(p))
                    {
                        e.photo = None;
                    }
                }
                crate::sms::fit_without_photos(
                    entries,
                    |e| e.photo = None,
                    |entries| Envelope::new(types::CALL_LOG, &CallLog { entries }),
                )
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        }
        _ => {
            if !offers(calls::DIAL) {
                return Ok(Envelope::error(ErrorCode::Unsupported, "this phone doesn't place calls"));
            }
            let dial: CallDial = env.body()?;
            if !dial.is_valid() {
                return Ok(Envelope::error(ErrorCode::BadMessage, "invalid number"));
            }
            if let Err(refusal) =
                crate::proximity::check_in_time(shared, session, crate::proximity::Trusted::Dial).await
            {
                return Ok(refusal);
            }
            let number = dial.number.trim().to_owned();
            let sim = dial.sim.filter(|_| offers(calls::SIMS));
            tokio::task::spawn_blocking(move || {
                match sim.as_deref() {
                    Some(sim) => platform.call_dial_on(&number, sim),
                    None => platform.call_dial(&number),
                }
                .map(|()| Envelope::empty(types::OK))
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        }
    };
    Ok(result.unwrap_or_else(|reason| {
        tracing::warn!(reason, t = env.t, "a call request failed");
        Envelope::error(ErrorCode::Internal, "the phone couldn't do it")
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_refused_hang_up_gets_the_specific_error() {
        let remote = |code| ProtocolError::Remote { code, msg: "the phone couldn't do it".into() };
        assert!(matches!(action_error(CallCommand::Decline, remote(ErrorCode::Internal)), Error::Declined));
        assert!(matches!(action_error(CallCommand::Answer, remote(ErrorCode::Internal)), Error::Protocol(_)));
        assert!(matches!(action_error(CallCommand::Decline, remote(ErrorCode::NotFound)), Error::NotFound));
    }

    #[tokio::test]
    async fn reconnect_checks_active_cellular_calls_and_preserves_replacements() {
        let current = Arc::new(Current::default());
        let ids = |calls: Vec<CallState>| calls.into_iter().map(|c| c.id).collect::<Vec<_>>();
        current.set(&call("1", calls::RINGING));
        assert_eq!(ids(current.for_replay(|_| true).await), ["1"]);
        let app = CallState { app: Some("Chat".into()), ..call("app:1", calls::ACTIVE) };
        current.set(&app);
        assert_eq!(ids(current.for_replay(|_| true).await), ["1", "app:1"]);
        current.set(&call("1", calls::ACTIVE));
        assert_eq!(ids(current.for_replay(|_| false).await), ["1", "app:1"]);
        // Only the phone's own call is checked: the app's goes on.
        assert_eq!(ids(current.for_replay(|id| id == "1").await), ["app:1"]);
        current.set(&CallState { state: calls::ENDED.into(), ..app });
        assert!(current.get().is_none());

        current.set(&call("2", calls::ACTIVE));
        let other = current.clone();
        let replay = current
            .for_replay(move |_| {
                other.set(&call("3", calls::ACTIVE));
                true
            })
            .await;
        assert_eq!(ids(replay), ["3"]);
        current.set(&call("2", calls::ENDED));
        assert_eq!(current.get().unwrap().id, "3");
    }

    #[test]
    fn commands_round_trip() {
        let all = [
            CallCommand::Answer,
            CallCommand::Decline,
            CallCommand::Silence,
            CallCommand::Mute(true),
            CallCommand::Mute(false),
            CallCommand::Speaker(true),
            CallCommand::Speaker(false),
            CallCommand::Hold(true),
            CallCommand::Hold(false),
            CallCommand::Dtmf('#'),
            CallCommand::Volume(true),
            CallCommand::Volume(false),
        ];
        for c in all {
            assert_eq!(CallCommand::parse(c.as_str(), c.digit().as_deref()), Some(c));
        }
        assert_eq!(CallCommand::parse("transfer", None), None);
        assert_eq!(CallCommand::parse("dtmf", Some("12")), None);
        assert_eq!(CallCommand::parse("dtmf", Some("x")), None);
        assert_eq!(CallCommand::parse("dtmf", None), None);
    }

    #[test]
    fn commands_fit_the_call() {
        assert!(CallCommand::Answer.fits("ringing") && !CallCommand::Answer.fits("active"));
        assert!(CallCommand::Mute(true).fits("active") && !CallCommand::Mute(true).fits("ringing"));
        assert!(CallCommand::Decline.fits("ringing") && CallCommand::Decline.fits("active"));
        assert!(CallCommand::Volume(true).fits("active") && !CallCommand::Volume(true).needs_in_call());
    }

    fn call(id: &str, state: &str) -> CallState {
        CallState {
            id: id.into(),
            state: state.into(),
            incoming: true,
            number: Some("+15550100".into()),
            name: Some("Sam".into()),
            photo: Some(vec![0xff, 0xd8]),
            missed: false,
            since: Some(1),
            controls: None,
            app: None,
            quiet: Some(false),
            silenced: false,
        }
    }

    #[test]
    fn only_silenced_ringing_needs_a_new_pc() {
        let mut state = call("7", calls::RINGING);
        assert!(can_show_state(&state, || false));
        state.silenced = true;
        assert_eq!([false, true].map(|pc| can_show_state(&state, || pc)), [false, true]);
        for next in [calls::ACTIVE, calls::ENDED] {
            state.state = next.into();
            assert!(can_show_state(&state, || false));
        }
    }

    /// #1348: a call whose end was lost with the link ends when the phone
    /// says it has none, or answers a hang-up with "no such call".
    #[test]
    fn a_call_shown_on_a_pc_ends_when_the_phone_has_none() {
        let (phone, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let shown = Shown::default();
        // Nothing shown, nothing to end.
        assert!(shown.end(phone, None).is_empty());

        shown.note(phone, 1, &call("7", calls::RINGING));
        shown.note(phone, 1, &call("7", calls::ACTIVE));
        shown.note(other, 1, &call("9", calls::ACTIVE));
        let ended = shown.end(phone, None).pop().expect("the call shown ends");
        assert_eq!((ended.id.as_str(), ended.state.as_str()), ("7", calls::ENDED));
        // Not a missed call, and nothing of the call in progress.
        assert!(!ended.missed && ended.photo.is_none() && ended.since.is_none() && ended.quiet.is_none());
        assert_eq!(ended.name.as_deref(), Some("Sam"));
        // Once: a second "no call" has nothing more to end.
        assert!(shown.end(phone, None).is_empty());
        // Another phone's call goes on.
        assert!(shown.end(other, Some("8")).is_empty(), "a hang-up of another call");
        assert_eq!(shown.end(other, Some("9")).len(), 1);

        // An end the phone did send leaves nothing to end.
        shown.note(phone, 1, &call("10", calls::ACTIVE));
        shown.note(phone, 1, &call("10", calls::ENDED));
        assert!(shown.end(phone, None).is_empty());

        // An unpaired phone's call is forgotten.
        shown.note(phone, 1, &call("11", calls::ACTIVE));
        shown.forget(&phone);
        assert!(shown.end(phone, None).is_empty());
    }

    fn app_call(id: &str, state: &str) -> CallState {
        CallState { app: Some("Chat".into()), number: None, ..call(id, state) }
    }

    /// A phone call that rings during an app's call, and ends: the app's goes on.
    #[test]
    fn a_call_that_ends_leaves_the_one_it_rang_over() {
        let current = Current::default();
        current.set(&app_call("app:1", calls::ACTIVE));
        assert_eq!(current.set(&call("1", calls::RINGING)), None);
        assert_eq!(current.get().unwrap().id, "1");
        assert!(current.find("app:1").is_some(), "it can still be ended");
        assert_eq!(current.phone_call().unwrap().id, "1");
        // The app updates its call: the ringing one is still the one the phone is on.
        current.set(&app_call("app:1", calls::ACTIVE));
        assert_eq!(current.get().unwrap().id, "1");
        assert_eq!(current.set(&call("1", calls::ENDED)).unwrap().id, "app:1");
        assert_eq!(current.set(&call("1", calls::ENDED)), None, "said once");
        assert_eq!(current.set(&app_call("app:1", calls::ENDED)), None);
        assert!(current.get().is_none());

        // The other way round, and the app's call ending under the phone's.
        current.set(&call("2", calls::ACTIVE));
        current.set(&app_call("app:2", calls::RINGING));
        assert_eq!(current.set(&call("2", calls::ENDED)), None, "still on the app's");
        assert_eq!(current.get().unwrap().id, "app:2");
        // One whose end was never reported doesn't stay behind the next.
        current.set(&app_call("app:3", calls::ACTIVE));
        assert!(current.find("app:2").is_none());
    }

    /// On the PC an end is for its own call, and a call whose end was lost with the link
    /// still goes, also with a phone that only names its latest call when it reconnects.
    #[test]
    fn an_end_is_for_its_own_call_and_a_lost_one_still_goes() {
        let phone = DeviceId([1; 32]);
        let ids = |calls: Vec<CallState>| calls.into_iter().map(|c| c.id).collect::<Vec<_>>();
        let shown = Shown::default();
        shown.note(phone, 1, &app_call("app:1", calls::ACTIVE));
        shown.note(phone, 1, &call("1", calls::RINGING));
        assert!(shown.note(phone, 1, &call("1", calls::ENDED)).is_empty());
        // The phone has no such call: the PC's is taken away.
        assert_eq!(ids(shown.end(phone, Some("app:1"))), ["app:1"]);

        // Reconnected, and the phone rings with another call: its own from before is over.
        shown.note(phone, 1, &call("2", calls::ACTIVE));
        assert_eq!(ids(shown.note(phone, 2, &call("3", calls::RINGING))), ["2"]);
        shown.note(phone, 2, &call("3", calls::ENDED));

        // An app's call the phone didn't name again: over at the latest with the next end.
        shown.note(phone, 2, &app_call("app:4", calls::ACTIVE));
        assert!(shown.note(phone, 3, &call("5", calls::RINGING)).is_empty());
        assert_eq!(ids(shown.note(phone, 3, &call("5", calls::ENDED))), ["app:4"]);

        // It rang during an app's call as the phone reconnected, which names the app's first.
        shown.note(phone, 2, &call("20", calls::RINGING));
        assert!(shown.note(phone, 3, &app_call("app:21", calls::ACTIVE)).is_empty());
        assert!(shown.has_unnamed(phone, 3));
        shown.note(phone, 3, &call("20", calls::RINGING));
        assert!(!shown.has_unnamed(phone, 3) && shown.unnamed(phone, 3).is_empty());
        // Not named by then: it's over, and the app's call goes on.
        shown.note(phone, 4, &app_call("app:21", calls::ACTIVE));
        assert_eq!(ids(shown.unnamed(phone, 4)), ["20"]);
        assert_eq!(ids(shown.end(phone, None)), ["app:21"]);

        // Named again, it goes on.
        shown.note(phone, 3, &app_call("app:6", calls::ACTIVE));
        shown.note(phone, 4, &app_call("app:6", calls::ACTIVE));
        shown.note(phone, 4, &call("7", calls::RINGING));
        assert!(shown.note(phone, 4, &call("7", calls::ENDED)).is_empty());
        // A phone with no call at all ends everything.
        shown.note(phone, 4, &call("8", calls::RINGING));
        assert_eq!(ids(shown.end(phone, None)), ["app:6", "8"]);
    }

    #[test]
    fn no_call_is_not_a_call() {
        let none = CallState::no_call();
        assert!(none.says_no_call() && !none.is_valid());
        assert!(!call("7", calls::ACTIVE).says_no_call());
    }

    #[test]
    fn a_call_left_ringing_goes_stale() {
        let current = Current::default();
        let ringing = CallState {
            id: "7".into(),
            state: calls::RINGING.into(),
            incoming: true,
            number: None,
            name: None,
            photo: None,
            missed: false,
            since: None,
            controls: None,
            app: None,
            quiet: None,
            silenced: false,
        };
        let start = Instant::now();
        current.set(&ringing);
        // Still ringing a minute in, and after an update for the same call.
        current.set(&ringing);
        assert_eq!(current.all_at(start + Duration::from_secs(60)).len(), 1);
        // Its end never reported: a PC connecting later isn't told it rings.
        assert!(current.all_at(start + Duration::from_secs(120)).is_empty());

        // A call in progress stays, however long it lasts.
        current.set(&CallState { state: calls::ACTIVE.into(), ..ringing });
        assert_eq!(current.all_at(start + Duration::from_secs(3600)).len(), 1);
    }
}
