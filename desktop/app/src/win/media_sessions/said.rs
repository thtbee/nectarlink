// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What each session last said about its playback and timeline, copied out of
//! Windows' objects as the session says it (#1510).
//!
//! `GetPlaybackInfo` and `GetTimelineProperties` give out an object the
//! session keeps, without a lock. On every update Windows lets the old one go
//! and puts a new one in its place, so a thread that asks at that moment can
//! get one that's being freed: the heap is corrupt from then on, and the app
//! ends when it's noticed, usually as the timeline is released. Windows sends
//! a session's change events right after the swap, on the queue that did it
//! and one at a time, so nothing is swapped while a handler of the session
//! runs. They're read there and nowhere else, except once for a session that
//! says nothing (see [`QUIET`]).

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, TimelinePropertiesChangedEventArgs,
};

use super::*;

/// How long a new session may say nothing before it's read without waiting
/// for it to: a paused player can stay quiet for hours.
pub(super) const QUIET: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Playback {
    pub(super) status: GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    /// The controls it offers.
    pub(super) play: bool,
    pub(super) pause: bool,
    pub(super) toggle: bool,
    pub(super) next: bool,
    pub(super) previous: bool,
    pub(super) seek: bool,
    pub(super) rate: f64,
}

impl Playback {
    pub(super) fn is_playing(&self) -> bool {
        self.status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
    }

    pub(super) fn is_paused(&self) -> bool {
        self.status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused
    }

    pub(super) fn is_closed(&self) -> bool {
        self.status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed
    }
}

/// Now, as [`Timeline::updated`] counts it.
fn now_ticks() -> i64 {
    let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    (unix + WINDOWS_TO_UNIX_SECS * 1000) * 10_000
}

/// In Windows' 100 ns ticks; `updated` since 1601.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Timeline {
    pub(super) start: i64,
    pub(super) end: i64,
    pub(super) position: i64,
    pub(super) updated: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Said {
    pub(super) playback: Option<Playback>,
    pub(super) timeline: Option<Timeline>,
}

/// What a session said, and how it's known.
#[derive(Debug)]
pub(super) struct Heard {
    said: Option<Said>,
    /// It came from the session's own events, or its one read is done.
    settled: bool,
    since: Instant,
    /// How often it said something.
    times: u64,
}

impl Heard {
    /// A session seen first at `now`; `before` is what the one it replaces
    /// said. Windows makes new sessions for every player whenever one player
    /// comes or goes, so a paused one would drop out of the list for a moment.
    pub(super) fn new(before: Option<Said>, now: Instant) -> Self {
        Heard { said: before, settled: false, since: now, times: 0 }
    }

    /// The session said so in one of its events.
    pub(super) fn say(&mut self, said: Said) {
        self.said = Some(said);
        self.settled = true;
        self.times += 1;
    }

    /// The session took a command to play (`play`) or pause; it had said
    /// something `times` times before that. Some players don't say that they
    /// did it (#1157), so until one speaks up it counts as done, at `now` ([`now_ticks`]).
    pub(super) fn did(&mut self, times: u64, play: bool, now: i64) {
        if self.times != times {
            return;
        }
        let Some(said) = self.said.as_mut() else { return };
        let Some(playback) = said.playback.as_mut() else { return };
        if playback.is_playing() != play
            && let Some(timeline) = said.timeline.as_mut()
        {
            // It stops where it got to, and goes on from there.
            if playback.is_playing() {
                let ms = (now - timeline.updated) / 10_000;
                let played = i64::try_from(played_since(ms, playback.rate)).unwrap_or(0);
                timeline.position = timeline
                    .position
                    .saturating_add(played.saturating_mul(10_000))
                    .min(timeline.end.max(timeline.position));
            }
            timeline.updated = now;
        }
        if play {
            playback.status = GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
            playback.pause = true;
        } else {
            playback.status = GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused;
            playback.play = true;
        }
    }

    pub(super) fn times(&self) -> u64 {
        self.times
    }

    /// Whether to read it once, as it has said nothing for [`QUIET`].
    pub(super) fn read_due(&self, now: Instant) -> bool {
        !self.settled && now.saturating_duration_since(self.since) >= QUIET
    }

    /// What that read gave: its events are newer, should one have come since.
    pub(super) fn read(&mut self, said: Said) {
        if !self.settled {
            self.say(said);
        }
    }

    pub(super) fn is_settled(&self) -> bool {
        self.settled
    }

    pub(super) fn said(&self) -> Option<Said> {
        self.said
    }
}

/// A session, watched for as long as Windows lists it.
#[derive(Clone)]
pub(super) struct Watched {
    pub(super) session: Session,
    pub(super) aumid: String,
    heard: Arc<Mutex<Heard>>,
}

impl PartialEq for Watched {
    fn eq(&self, other: &Self) -> bool {
        self.session == other.session
    }
}

fn lock(heard: &Mutex<Heard>) -> MutexGuard<'_, Heard> {
    heard.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes in what `sender` says, from one of its event handlers.
fn hear(sender: Option<&Session>, heard: &Mutex<Heard>, changed: &mpsc::Sender<()>) {
    if let Some(session) = sender {
        let said = read(session);
        lock(heard).say(said);
    }
    let _ = changed.send(());
}

impl Watched {
    /// Hooks up `session`; `changed` is told after each of its events.
    pub(super) fn new(
        session: Session,
        aumid: String,
        before: Option<Said>,
        changed: &mpsc::Sender<()>,
    ) -> windows::core::Result<Self> {
        let heard = Arc::new(Mutex::new(Heard::new(before, Instant::now())));
        // The handlers hold what was heard, not the session: it owns them.
        session.MediaPropertiesChanged(
            &TypedEventHandler::<Session, MediaPropertiesChangedEventArgs>::new({
                let (heard, changed) = (heard.clone(), changed.clone());
                move |sender, _| {
                    hear(sender.as_ref(), &heard, &changed);
                    Ok(())
                }
            }),
        )?;
        session.PlaybackInfoChanged(&TypedEventHandler::<Session, PlaybackInfoChangedEventArgs>::new({
            let (heard, changed) = (heard.clone(), changed.clone());
            move |sender, _| {
                hear(sender.as_ref(), &heard, &changed);
                Ok(())
            }
        }))?;
        session.TimelinePropertiesChanged(
            &TypedEventHandler::<Session, TimelinePropertiesChangedEventArgs>::new({
                let (heard, changed) = (heard.clone(), changed.clone());
                move |sender, _| {
                    hear(sender.as_ref(), &heard, &changed);
                    Ok(())
                }
            }),
        )?;
        Ok(Watched { session, aumid, heard })
    }

    /// Reads a session that has stayed quiet, once. This is the one read off
    /// the session's own queue.
    pub(super) fn read_if_quiet(&self, now: Instant) {
        if !lock(&self.heard).read_due(now) {
            return;
        }
        let said = read(&self.session);
        lock(&self.heard).read(said);
    }

    /// How often it said something, for [`Watched::did`].
    pub(super) fn times(&self) -> u64 {
        lock(&self.heard).times()
    }

    /// See [`Heard::did`].
    pub(super) fn did(&self, times: u64, play: bool) {
        lock(&self.heard).did(times, play, now_ticks());
    }

    /// Whether it's still to be heard or read.
    pub(super) fn is_waiting(&self) -> bool {
        !lock(&self.heard).is_settled()
    }

    pub(super) fn said(&self) -> Option<Said> {
        lock(&self.heard).said()
    }

    pub(super) fn playback(&self) -> Option<Playback> {
        self.said().and_then(|said| said.playback)
    }

    pub(super) fn is_playing(&self) -> bool {
        self.playback().is_some_and(|p| p.is_playing())
    }
}

/// Copies what `session` says now. Only from its own event handlers (see the
/// module's notes), and once from [`Watched::read_if_quiet`].
fn read(session: &Session) -> Said {
    let playback = || -> windows::core::Result<Playback> {
        let info = session.GetPlaybackInfo()?;
        let controls = info.Controls()?;
        Ok(Playback {
            status: info.PlaybackStatus()?,
            play: controls.IsPlayEnabled()?,
            pause: controls.IsPauseEnabled()?,
            toggle: controls.IsPlayPauseToggleEnabled().unwrap_or(false),
            next: controls.IsNextEnabled()?,
            previous: controls.IsPreviousEnabled()?,
            seek: controls.IsPlaybackPositionEnabled()?,
            rate: info.PlaybackRate().and_then(|rate| rate.Value()).unwrap_or(1.0),
        })
    };
    let timeline = || -> windows::core::Result<Timeline> {
        let timeline = session.GetTimelineProperties()?;
        Ok(Timeline {
            start: timeline.StartTime()?.duration,
            end: timeline.EndTime()?.duration,
            position: timeline.Position()?.duration,
            updated: timeline.LastUpdatedTime()?.universal_time,
        })
    };
    Said { playback: playback().ok(), timeline: timeline().ok() }
}

/// Brings `watched` in line with the sessions Windows lists: one entry per
/// session for as long as it's listed, and none for NectarLink's own.
pub(super) fn sync_watched(watched: &mut Vec<Watched>, sessions: Vec<Session>, changed: &mpsc::Sender<()>) {
    let (kept, mut gone): (Vec<_>, Vec<_>) =
        std::mem::take(watched).into_iter().partition(|w| sessions.contains(&w.session));
    *watched = kept;
    for session in sessions {
        if watched.iter().any(|w| w.session == session) {
            continue;
        }
        let Ok(aumid) = session.SourceAppUserModelId() else { continue };
        let aumid = aumid.to_string_lossy();
        if is_own_id(&aumid) {
            continue;
        }
        let before = gone.iter().position(|w| w.aumid == aumid).and_then(|at| gone.remove(at).said());
        match Watched::new(session, aumid, before, changed) {
            Ok(new) => watched.push(new),
            Err(e) => tracing::debug!(error = %e, "can't watch a media session"),
        }
    }
}
