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
        is_dtmf_digit, types,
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

/// The phone's call in progress (ringing or active), for PCs that connect
/// while it's going on, with when it started ringing.
#[derive(Debug, Default)]
pub(crate) struct Current(Mutex<Option<(CallState, Instant)>>);

impl Current {
    pub(crate) fn get(&self) -> Option<CallState> {
        self.get_at(Instant::now())
    }

    async fn for_replay(&self, end_if_idle: impl FnOnce(&str) -> bool + Send + 'static) -> Option<CallState> {
        let call = self.get()?;
        if call.state != calls::ACTIVE || call.app.is_some() {
            return Some(call);
        }
        let id = call.id;
        let checked = id.clone();
        let ended = tokio::task::spawn_blocking(move || end_if_idle(&checked)).await.unwrap_or(false);
        // The platform reports the end asynchronously. Don't replay the old
        // snapshot or discard a different call that arrived during the check.
        if ended {
            self.0.lock().unwrap_or_else(|e| e.into_inner()).take_if(|(c, _)| c.id == id);
        }
        self.get()
    }

    fn get_at(&self, now: Instant) -> Option<CallState> {
        let current = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (call, since) = current.as_ref()?;
        let stale = call.state == calls::RINGING && now.saturating_duration_since(*since) > RINGING_AT_MOST;
        (!stale).then(|| call.clone())
    }

    fn set(&self, call: &CallState) {
        let mut current = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // The same call ringing again (an update) keeps when it started.
        let since = current
            .as_ref()
            .filter(|(c, _)| c.id == call.id && c.state == call.state)
            .map_or_else(Instant::now, |(_, since)| *since);
        if call.state == calls::ENDED {
            current.take_if(|(c, _)| c.id == call.id);
        } else {
            *current = Some((call.clone(), since));
        }
    }
}

/// On a PC: the call each phone last said was ringing or going on, as the
/// PC showed it. Its end can be lost with the link: the phone reconnects
/// before this PC noticed the old session drop, so no "offline" ends it
/// here (#1348). It ends when the phone says it has no call, or answers a
/// hang-up with "no such call".
#[derive(Debug, Default)]
pub(crate) struct Shown(Mutex<HashMap<DeviceId, CallState>>);

impl Shown {
    /// Notes a call the PC is told about.
    fn note(&self, device: DeviceId, call: &CallState) {
        let mut shown = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if call.state == calls::ENDED {
            shown.remove(&device);
        } else {
            shown.insert(device, call.clone());
        }
    }

    /// The call shown for `device` is over, if there's one (and it's `id`,
    /// when given): its `ended`, to tell the app.
    fn end(&self, device: DeviceId, id: Option<&str>) -> Option<CallState> {
        let mut shown = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if id.is_some_and(|id| shown.get(&device).is_none_or(|c| c.id != id)) {
            return None;
        }
        let call = shown.remove(&device)?;
        Some(CallState {
            state: calls::ENDED.into(),
            photo: None,
            missed: false,
            since: None,
            controls: None,
            quiet: None,
            ..call
        })
    }

    pub(crate) fn forget(&self, device: &DeviceId) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(device);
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
        self.calls.set(&call);
        if call.state != calls::ENDED {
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

    /// Tells a PC that just connected about the call going on, or that
    /// there's none: one it still shows from before the link dropped ended
    /// meanwhile, and its end never reached it (#1348).
    pub(crate) async fn send_call_state(&self, session: &Arc<Session>) {
        if !self.call_target(session) || self.holds_new_things(session) {
            return;
        }
        // From a phone only: calls in apps come without `call.state` (#434).
        let platform = self.platform.clone();
        let call = match self.calls.for_replay(move |id| platform.end_call_if_idle(id)).await {
            Some(call) => call,
            None if self.reports_calls() => CallState::no_call(),
            None => return,
        };
        if self.can_send_state(session, &call)
            && let Ok(env) = Envelope::new(types::CALL_STATE, &call)
        {
            let _ = session.send(env).await;
        }
    }

    /// Whether this device is a phone, whose calls PCs show.
    fn reports_calls(&self) -> bool {
        matches!(
            self.local.read().unwrap_or_else(|e| e.into_inner()).device.kind,
            crate::DeviceKind::Phone | crate::DeviceKind::Tablet
        )
    }

    /// Tells the app the call shown for `device` is over (and that it's
    /// `id`, when given), if there's one.
    fn end_shown_call(&self, device: DeviceId, id: Option<&str>) {
        if let Some(call) = self.shown_calls.end(device, id)
            && self.we_offer(calls::SHOW)
            && self.toggle_on(&device, TOGGLE)
        {
            self.emit(NodeEvent::Call { device, call });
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
    let CallLog { mut entries } =
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect_body(types::CALL_LOG)?;
    entries.truncate(limit as usize);
    for e in &mut entries {
        if e.photo.as_ref().is_some_and(|p| p.len() > calls::MAX_LOG_PHOTO_BYTES) {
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
            let call: CallState = env.body()?;
            if call.says_no_call() {
                shared.end_shown_call(peer, None);
                return Ok(true);
            }
            let shows = shared.we_offer(calls::SHOW);
            if shows && call.is_valid() && shared.toggle_on(&peer, TOGGLE) {
                shared.shown_calls.note(peer, &call);
                shared.emit(NodeEvent::Call { device: peer, call });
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
            let current = shared.calls.get();
            let offers = |cap: &str| shared.we_offer(cap);
            let command = CallCommand::parse(&action, digit.as_deref());
            // A call in an app (#434) is answered, declined and ended through the app's own
            // buttons, which the phone reports only when it has them: no call control needed,
            // and none of the phone call's mute, speaker, hold, keypad or silence.
            let app_call = current.as_ref().is_some_and(|c| c.id == id && c.app.is_some());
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
                    (Some(command), Some(call)) if call.id == id && command.fits(&call.state) => {
                        let platform = shared.platform.clone();
                        match tokio::task::spawn_blocking(move || {
                            platform.call_command(&id, command).map_err(|_| ActionFailure::PlatformRefused)
                        })
                        .await
                        .unwrap_or(Err(ActionFailure::WorkerFailed))
                        {
                            Ok(()) => Envelope::empty(types::OK),
                            // The call ended meanwhile (a second Hang up, say): it's not there to act on.
                            Err(_) if shared.calls.get().is_none_or(|c| c.id != call.id) => {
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
                    if e.photo.as_ref().is_some_and(|p| p.len() > calls::MAX_LOG_PHOTO_BYTES) {
                        e.photo = None;
                    }
                }
                crate::sms::fit(entries, |entries| Envelope::new(types::CALL_LOG, &CallLog { entries }))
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
        current.set(&call("1", calls::RINGING));
        assert!(current.for_replay(|_| true).await.is_some());
        current.set(&CallState { app: Some("Chat".into()), ..call("app:1", calls::ACTIVE) });
        assert!(current.for_replay(|_| true).await.is_some());
        current.set(&call("1", calls::ACTIVE));
        assert!(current.for_replay(|_| false).await.is_some());
        assert!(current.for_replay(|id| id == "1").await.is_none());
        assert!(current.get().is_none());

        current.set(&call("2", calls::ACTIVE));
        let other = current.clone();
        let replay = current
            .for_replay(move |_| {
                other.set(&call("3", calls::ACTIVE));
                true
            })
            .await;
        assert_eq!(replay.unwrap().id, "3");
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

    #[test]
    fn only_calls_in_progress_are_kept() {
        let current = Current::default();
        let call = CallState {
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
        current.set(&call);
        assert_eq!(current.get().map(|c| c.id), Some("7".into()));
        current.set(&CallState { state: calls::ENDED.into(), ..call });
        assert!(current.get().is_none());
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
        assert!(shown.end(phone, None).is_none());

        shown.note(phone, &call("7", calls::RINGING));
        shown.note(phone, &call("7", calls::ACTIVE));
        shown.note(other, &call("9", calls::ACTIVE));
        let ended = shown.end(phone, None).expect("the call shown ends");
        assert_eq!((ended.id.as_str(), ended.state.as_str()), ("7", calls::ENDED));
        // Not a missed call, and nothing of the call in progress.
        assert!(!ended.missed && ended.photo.is_none() && ended.since.is_none() && ended.quiet.is_none());
        assert_eq!(ended.name.as_deref(), Some("Sam"));
        // Once: a second "no call" has nothing more to end.
        assert!(shown.end(phone, None).is_none());
        // Another phone's call goes on.
        assert!(shown.end(other, Some("8")).is_none(), "a hang-up of another call");
        assert_eq!(shown.end(other, Some("9")).map(|c| c.id), Some("9".into()));

        // An end the phone did send leaves nothing to end.
        shown.note(phone, &call("10", calls::ACTIVE));
        shown.note(phone, &call("10", calls::ENDED));
        assert!(shown.end(phone, None).is_none());

        // An unpaired phone's call is forgotten.
        shown.note(phone, &call("11", calls::ACTIVE));
        shown.forget(&phone);
        assert!(shown.end(phone, None).is_none());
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
        assert!(current.get_at(start + Duration::from_secs(60)).is_some());
        // Its end never reported: a PC connecting later isn't told it rings.
        assert!(current.get_at(start + Duration::from_secs(120)).is_none());

        // A call in progress stays, however long it lasts.
        current.set(&CallState { state: calls::ACTIVE.into(), ..ringing });
        assert!(current.get_at(start + Duration::from_secs(3600)).is_some());
    }
}
