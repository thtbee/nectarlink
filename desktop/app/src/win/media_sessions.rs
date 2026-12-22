// SPDX-License-Identifier: GPL-3.0-or-later
//! What plays on this PC, for paired phones (docs/protocol/media.md): the
//! sessions apps report to Windows (Global System Media Transport
//! Controls), and commands from a phone sent to them.
//!
//! NectarLink's own session (a phone's media in the flyout) is left out, so
//! a phone never gets its own music back.

#![allow(unsafe_code)]

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Mutex, OnceLock, mpsc},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nectarlink_core::{MediaAction, MediaError, MediaPlayer};
use windows::{
    ApplicationModel::AppInfo,
    Foundation::TypedEventHandler,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    },
    Media::MediaPlaybackType,
    Storage::Streams::DataReader,
    Win32::{
        System::Com::{CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        UI::{
            Shell::{AO_NONE, ApplicationActivationManager, IApplicationActivationManager},
            WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
        },
    },
    core::{HSTRING, PCWSTR},
};

use super::toast::AUMID;

/// The largest artwork sent as is; larger pictures are scaled down.
const ART_BYTES: u64 = 256 * 1024;
/// Short settle window so burst updates (title + artwork + timeline) coalesce without noticeable lag.
const SETTLE: Duration = Duration::from_millis(50);
const MAX_SETTLE: Duration = Duration::from_millis(150);
/// Windows' clock starts in 1601; Unix time in 1970.
const WINDOWS_TO_UNIX_SECS: i64 = 11_644_473_600;
const MAX_ID_BYTES: usize = 256;

type OnChange = Box<dyn Fn(Vec<MediaPlayer>) + Send + Sync>;

static MANAGER: OnceLock<GlobalSystemMediaTransportControlsSessionManager> = OnceLock::new();
/// Wakes the watcher to read the sessions again.
static RECHECK: OnceLock<mpsc::Sender<()>> = OnceLock::new();
/// When the sessions are read again after a command from NectarLink: some
/// players (AIMP, Spotifast) don't always say they paused or played, and
/// Now playing, the media icon and the next Play or pause went by what they
/// said before (#1157).
const RECHECK_AFTER: [Duration; 2] = [Duration::from_millis(350), Duration::from_millis(1200)];
static SESSIONS: Mutex<Option<SessionIds<GlobalSystemMediaTransportControlsSession>>> = Mutex::new(None);
/// Players that say they play a video (most browsers say "music" for
/// everything, so this is a hint, not the whole answer).
static VIDEO: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn with_sessions<T>(f: impl FnOnce(&mut SessionIds<GlobalSystemMediaTransportControlsSession>) -> T) -> T {
    f(SESSIONS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// How long an app has to answer. Its media session is served by the app
/// itself: one that hangs would hold up the media of every other app.
const ANSWER_WITHIN: Duration = Duration::from_secs(3);

/// Waits for what `ask` started, but not longer than [`ANSWER_WITHIN`]. `ask`
/// gets what to call with the answer: `answer(|done| operation.when(done))`.
fn answer<T: 'static>(ask: impl FnOnce(Done<T>) -> windows::core::Result<()>) -> windows::core::Result<T> {
    /// An answer on its way to the thread that asked.
    struct Handover<T>(T);
    // SAFETY: Windows gives the answer on a thread of the multithreaded
    // apartment, and only threads of that apartment ask here, so the objects
    // in it are used from where they may be.
    unsafe impl<T> Send for Handover<T> {}

    let (tx, rx) = mpsc::channel::<Handover<windows::core::Result<T>>>();
    ask(Box::new(move |result| {
        let _ = tx.send(Handover(result));
    }))?;
    match rx.recv_timeout(ANSWER_WITHIN) {
        Ok(Handover(result)) => result,
        Err(_) => Err(windows::core::Error::new(
            windows::Win32::Foundation::ERROR_TIMEOUT.to_hresult(),
            "the app didn't answer",
        )),
    }
}

/// Takes an operation's result once it's there.
type Done<T> = Box<dyn FnOnce(windows::core::Result<T>) + Send>;

fn truncate_id_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Strips a multi-window instance suffix (`#2`, `#3`, ...) added by [`SessionIds`].
pub(crate) fn strip_instance_suffix(player: &str) -> &str {
    let Some((base, suffix)) = player.rsplit_once('#') else {
        return player;
    };
    if !suffix.is_empty()
        && suffix.bytes().all(|b| b.is_ascii_digit())
        && !suffix.starts_with('0')
        && suffix != "1"
    {
        base
    } else {
        player
    }
}

fn format_instance_id(aumid: &str, n: usize) -> String {
    let suffix = format!("#{n}");
    let prefix = truncate_id_bytes(aumid, MAX_ID_BYTES.saturating_sub(suffix.len()));
    format!("{prefix}{suffix}")
}

struct TrackedSession<S> {
    session: S,
    id: String,
    aumid: String,
}

/// Assigns stable per-session IDs when one app exposes several concurrent SMTC
/// sessions (e.g. multiple MPC-BE windows), matching Android's `id#2`, `id#3` scheme.
struct SessionIds<S> {
    entries: Vec<TrackedSession<S>>,
}

impl<S> Default for SessionIds<S> {
    fn default() -> Self {
        Self { entries: Vec::new() }
    }
}

impl<S: PartialEq + Clone> SessionIds<S> {
    fn sync(&mut self, live: &[(S, String)]) {
        self.entries.retain(|entry| live.iter().any(|(session, _)| session == &entry.session));
        for (session, aumid) in live {
            if self.entries.iter().any(|entry| &entry.session == session) {
                continue;
            }
            let base = truncate_id_bytes(aumid, MAX_ID_BYTES);
            let mut id = if !self.entries.iter().any(|entry| entry.id == base) {
                base.to_owned()
            } else {
                let mut n = 2usize;
                loop {
                    let candidate = format_instance_id(aumid, n);
                    if !self.entries.iter().any(|entry| entry.id == candidate) {
                        break candidate;
                    }
                    n += 1;
                }
            };
            if id.is_empty() {
                id = "media".to_owned();
            }
            self.entries.push(TrackedSession { session: session.clone(), id, aumid: aumid.clone() });
        }
    }

    fn id_for(&self, session: &S) -> Option<&str> {
        self.entries.iter().find(|entry| &entry.session == session).map(|entry| entry.id.as_str())
    }

    fn session_for(&self, id: &str) -> Option<&S> {
        self.entries.iter().find(|entry| entry.id == id).map(|entry| &entry.session)
    }

    fn aumid_for(&self, id: &str) -> Option<&str> {
        self.entries.iter().find(|entry| entry.id == id).map(|entry| entry.aumid.as_str())
    }
}

fn aumid_for(player: &str) -> String {
    with_sessions(|ids| ids.aumid_for(player).map(str::to_owned))
        .unwrap_or_else(|| strip_instance_suffix(player).to_owned())
}

/// Whether this PC's player `id` says it plays a video.
pub fn says_video(id: &str) -> bool {
    VIDEO.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|v| v.contains(id))
}

/// Watches this PC's media; `on_change` gets every player after each
/// change (on the watcher's thread).
pub fn start(on_change: impl Fn(Vec<MediaPlayer>) + Send + Sync + 'static) {
    let on_change: OnChange = Box::new(on_change);
    let spawned = std::thread::Builder::new().name("media-sessions".into()).spawn(move || {
        if let Err(e) = run(&on_change) {
            tracing::warn!(error = %e, "can't watch this PC's media");
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't watch this PC's media");
    }
}

fn run(on_change: &OnChange) -> windows::core::Result<()> {
    // SAFETY: COM for this thread, which lives as long as the app.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.join()?;
    let (changed, changes) = mpsc::channel::<()>();
    let signal = changed.clone();
    manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
        let _ = signal.send(());
        Ok(())
    }))?;
    let signal_current = changed.clone();
    let _ = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        let _ = signal_current.send(());
        Ok(())
    }));
    let _ = MANAGER.set(manager.clone());
    let _ = RECHECK.set(changed.clone());

    let mut watched: Vec<GlobalSystemMediaTransportControlsSession> = Vec::new();
    let mut art = ArtCache::default();
    let mut timelines = SteadyTimelines::default();
    let mut last: Option<(Vec<MediaPlayer>, Instant)> = None;
    loop {
        // Hook up sessions that are new since last time, keeping their COM wrappers alive.
        let sessions: Vec<GlobalSystemMediaTransportControlsSession> = match manager.GetSessions() {
            Ok(list) => list.into_iter().collect(),
            Err(e) => {
                tracing::debug!(error = %e, "can't list media sessions");
                Vec::new()
            }
        };
        for session in &sessions {
            if !watched.contains(session) {
                match watch(session, &changed) {
                    Ok(()) => watched.push(session.clone()),
                    Err(e) => tracing::debug!(error = %e, "can't watch a media session"),
                }
            }
        }
        // A session that ends and comes back is hooked up again.
        watched.retain(|s| sessions.contains(s));
        let live: Vec<(GlobalSystemMediaTransportControlsSession, String)> = sessions
            .into_iter()
            .filter_map(|session| {
                let aumid = session.SourceAppUserModelId().ok()?.to_string_lossy();
                (!is_own_id(&aumid)).then_some((session, aumid))
            })
            .collect();
        with_sessions(|ids| ids.sync(&live));
        let current = manager.GetCurrentSession().ok();
        let mut players = snapshot(&live, current.as_ref(), &mut art);
        timelines.steady(&mut players, Instant::now());
        let retry_soon = art.needs_retry(&players);
        let any_playing = players.iter().any(|p| p.playing);
        let has_sessions = !live.is_empty();
        let should_emit = match &last {
            None => true,
            Some((prev, prev_at)) => players_meaningfully_changed(prev, &players, prev_at.elapsed()),
        };
        if should_emit {
            on_change(players.clone());
            last = Some((players, Instant::now()));
        }
        let wait = rescan_after(retry_soon, any_playing, has_sessions, crate::core_host::has_online_device());
        match changes.recv_timeout(wait) {
            Ok(()) => {
                let deadline = Instant::now() + MAX_SETTLE;
                while let Some(rem) = deadline.checked_duration_since(Instant::now()) {
                    if changes.recv_timeout(rem.min(SETTLE)).is_err() {
                        break;
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

/// How long to wait for a change event before looking at the sessions again
/// anyway: some players (browsers above all) don't report everything. Soon
/// while a track's artwork is still loading; every 4 s while something plays
/// or a phone is connected, as a newly opened player should show up in moments;
/// rarely when nothing plays and no phone is there to show it to.
fn rescan_after(retry_soon: bool, any_playing: bool, has_sessions: bool, phone_online: bool) -> Duration {
    if retry_soon {
        Duration::from_millis(400)
    } else if any_playing || phone_online {
        Duration::from_secs(4)
    } else if has_sessions {
        Duration::from_secs(30)
    } else {
        Duration::from_secs(60)
    }
}

mod art;
mod control;
mod names;
mod open;
mod snapshot;
mod timelines;

use super::{audio, image, player_window, smtc};
use art::*;
pub use control::*;
use names::*;
pub use open::*;
use snapshot::*;
use timelines::*;

#[cfg(test)]
mod tests;
