// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// The session for this PC's player `player`, by its ID or else by its app.
pub(super) fn session_for(player: &str) -> Result<Watched, MediaError> {
    let aumid = strip_instance_suffix(player);
    with_sessions(|ids| {
        ids.session_for(player)
            .or_else(|| {
                ids.all()
                    .map(|(_, session)| session)
                    .find(|s| s.aumid == aumid && s.playback().is_some_and(|p| !p.is_closed()))
            })
            .cloned()
    })
    .ok_or(MediaError::NotFound)
}

/// One call that makes a session play or pause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    Play,
    Pause,
    Toggle,
}

/// The calls that make a session play (`play`) or pause, tried in order
/// until one works: the one asked for, then the session's play/pause toggle
/// when it offers one (`toggle`) and isn't already where it's asked to be.
/// Some players offer only the toggle, or don't take the button they show
/// (#1157).
pub(super) fn play_pause_tries(play: bool, playing: bool, toggle: bool) -> Vec<Call> {
    let mut tries = vec![if play { Call::Play } else { Call::Pause }];
    if toggle && playing != play {
        tries.push(Call::Toggle);
    }
    tries
}

/// Runs a command on `session`: how it went, for the log.
fn run_on(watched: &Watched, action: MediaAction, position: Option<u64>) -> Result<&'static str, MediaError> {
    let session = &watched.session;
    let failed = |e: windows::core::Error| MediaError::Failed(e.to_string());
    let call = match action {
        MediaAction::Play | MediaAction::Pause => {
            let play = action == MediaAction::Play;
            // Before it said anything, a toggle could undo what's asked.
            let (playing, toggle) = watched.playback().map_or((play, false), |p| (p.is_playing(), p.toggle));
            let mut error = None;
            for call in play_pause_tries(play, playing, toggle) {
                let done = match call {
                    Call::Play => session.TryPlayAsync(),
                    Call::Pause => session.TryPauseAsync(),
                    Call::Toggle => session.TryTogglePlayPauseAsync(),
                }
                .and_then(|op| answer(|done| op.when(done)));
                match done {
                    Ok(true) => return Ok(if call == Call::Toggle { "toggled" } else { "done" }),
                    Ok(false) => {}
                    Err(e) => error = Some(e),
                }
            }
            return Err(error.map_or(MediaError::Unsupported, failed));
        }
        MediaAction::Next => session.TrySkipNextAsync(),
        MediaAction::Previous => session.TrySkipPreviousAsync(),
        MediaAction::Seek => {
            let ticks = i64::try_from(position.unwrap_or(0)).unwrap_or(0).saturating_mul(10_000);
            session.TryChangePlaybackPositionAsync(ticks)
        }
    };
    if call.and_then(|op| answer(|done| op.when(done))).map_err(failed)? {
        Ok("done")
    } else {
        Err(MediaError::Unsupported)
    }
}

/// Runs a command from a phone or NectarLink on one of this PC's sessions,
/// then looks at the sessions again shortly after, in case the player doesn't
/// say what changed (#1157).
pub fn command(player: &str, action: MediaAction, position: Option<u64>) -> Result<(), MediaError> {
    // SAFETY: ensures the caller thread is in the multithreaded COM apartment before WinRT async calls.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    RECHECK.get().ok_or(MediaError::Unsupported)?;
    let result = session_for(player).and_then(|session| {
        let times = session.times();
        let result = run_on(&session, action, position);
        if result.is_ok() && matches!(action, MediaAction::Play | MediaAction::Pause) {
            session.did(times, action == MediaAction::Play);
        }
        result
    });
    let state = match &result {
        Ok(how) => *how,
        Err(MediaError::NotFound) => "not_found",
        Err(MediaError::Unsupported) => "refused",
        Err(MediaError::Failed(_)) => "failed",
    };
    tracing::debug!(
        kind = action.as_str(),
        session = %log_id(&aumid_for(player)),
        state,
        "media command on this PC"
    );
    recheck_soon();
    result.map(|_| ())
}

/// Reads the sessions again in a moment, and once more a little later.
fn recheck_soon() {
    let Some(recheck) = RECHECK.get().cloned() else { return };
    let spawned = std::thread::Builder::new().name("media-recheck".into()).spawn(move || {
        let mut slept = Duration::ZERO;
        for at in RECHECK_AFTER {
            std::thread::sleep(at.saturating_sub(slept));
            slept = at;
            if recheck.send(()).is_err() {
                return;
            }
        }
    });
    if let Err(e) = spawned {
        tracing::debug!(error = %e, "can't read the media sessions again");
    }
}

/// Whether this PC's player `player` plays now, as its session last said
/// rather than as last shown: for Play or pause (#1157). `None` when it can't
/// be told.
pub fn is_playing(player: &str) -> Option<bool> {
    // Under the lock: a session let go here would need COM on this thread.
    with_sessions(|ids| {
        let session = ids.session_for(player).or_else(|| {
            let aumid = strip_instance_suffix(player);
            ids.all().map(|(_, session)| session).find(|s| s.aumid == aumid)
        })?;
        session.playback().map(|p| p.is_playing())
    })
}

/// This PC's players that play now, by player ID, as their sessions last
/// said: for Play one at a time (#1157). `None` when it can't be told.
pub fn playing_now() -> Option<Vec<String>> {
    RECHECK.get()?;
    Some(with_sessions(|ids| {
        ids.all().filter(|(_, session)| session.is_playing()).map(|(id, _)| id.to_owned()).collect()
    }))
}

/// Every session now, with its ID.
fn all_sessions() -> Vec<(String, Watched)> {
    with_sessions(|ids| ids.all().map(|(id, session)| (id.to_owned(), session.clone())).collect())
}

/// Tracks which PC media sessions were actively playing when a phone call
/// started and were paused by NectarLink, so only those sessions are resumed
/// when the call ends.
///
/// A session the user starts again during the call is left alone at its end:
/// it counts as started again once a look at the sessions begun after the
/// pause saw it paused and then playing (#1618). A look begun before the
/// pause, or one that still sees it playing because the player hasn't paused
/// yet (a browser tab can take a while), says nothing about the user, and
/// once dropped the session stayed paused after the call.
#[derive(Debug, Default)]
pub(crate) struct PausedForCall {
    /// Each paused session, and whether it has been seen paused since.
    pub(super) sessions: HashMap<String, bool>,
    paused_at: Option<Instant>,
}

impl PausedForCall {
    /// `id` was paused; `now` is when its pause was done.
    pub fn record_paused(&mut self, id: String, now: Instant) {
        self.sessions.insert(id, false);
        self.paused_at = Some(now);
    }

    /// A look at the sessions begun at `looked_at` saw `id` playing or not.
    pub fn observe(&mut self, id: &str, playing: bool, looked_at: Instant) {
        if self.paused_at.is_none_or(|paused| looked_at < paused) {
            return;
        }
        match self.sessions.get_mut(id) {
            Some(seen_paused) if !playing => *seen_paused = true,
            Some(true) => {
                self.sessions.remove(id);
            }
            _ => {}
        }
    }

    pub fn take_to_resume(&mut self) -> HashSet<String> {
        self.paused_at = None;
        std::mem::take(&mut self.sessions).into_keys().collect()
    }
}

static PAUSED_FOR_CALL: Mutex<Option<PausedForCall>> = Mutex::new(None);

/// Held while pausing or resuming for a call, so the two never interleave
/// (a call that rings only briefly resumes what its pause recorded).
static CALL_MEDIA: Mutex<()> = Mutex::new(());

pub(super) fn paused_for_call<T>(f: impl FnOnce(&mut PausedForCall) -> T) -> T {
    f(PAUSED_FOR_CALL.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// Pauses playing media and remembers the sessions for temporary interruptions.
pub fn pause_for_call_now() {
    pause_playing(true, false);
}

pub fn pause_for_automation_now(discard_notification_pause: bool) {
    pause_playing(false, discard_notification_pause);
}

fn pause_playing(remember: bool, discard_previous: bool) {
    let _com = super::audio::ComGuard::new();
    let _serial = CALL_MEDIA.lock().unwrap_or_else(|e| e.into_inner());
    if discard_previous {
        paused_for_call(PausedForCall::take_to_resume);
    }
    for (id, watched) in all_sessions() {
        if !watched.is_playing() {
            continue;
        }
        if run_on(&watched, MediaAction::Pause, None).is_ok() && remember {
            tracing::debug!(session = %id, "temporarily paused PC media");
            paused_for_call(|p| p.record_paused(id, Instant::now()));
        }
    }
}

/// Resumes only the PC media sessions still paused by a temporary interruption.
pub fn resume_after_call_now() {
    let _com = super::audio::ComGuard::new();
    let _serial = CALL_MEDIA.lock().unwrap_or_else(|e| e.into_inner());
    let ids = paused_for_call(PausedForCall::take_to_resume);
    if ids.is_empty() {
        return;
    }
    for (id, watched) in all_sessions() {
        if !ids.contains(&id) {
            continue;
        }
        // One that doesn't say it paused (#1157) still counts as playing. If it really
        // plays, being told to play changes nothing.
        if watched.playback().is_some_and(|p| p.is_paused() || p.is_playing()) {
            let _ = run_on(&watched, MediaAction::Play, None);
            tracing::debug!(session = %id, "resumed PC media after interruption");
        }
    }
}
