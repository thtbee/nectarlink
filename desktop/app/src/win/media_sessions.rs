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

/// How long seeking is kept through a moment without it, and how far past
/// its end a track's held timeline may run.
const TIMELINE_HOLD: Duration = Duration::from_secs(10);

/// Players' timelines as last reported. Apps (browsers above all) report an
/// empty timeline, or stop offering seeking, around play and pause or
/// between updates, sometimes for longer stretches; each gap reached the
/// phone, and its media controls dropped the seek bar until play or pause
/// brought the timeline back (#392). For the same track, a missing timeline
/// is carried on from the last one for as long as that track would still be
/// playing, and seeking that drops out alone is kept for [`TIMELINE_HOLD`].
#[derive(Default)]
struct SteadyTimelines {
    seen: HashMap<String, SeenTimeline>,
}

struct SeenTimeline {
    title: Option<String>,
    duration: u64,
    position: u64,
    playing: bool,
    /// When the app last reported this timeline itself.
    at: Instant,
    /// When the app last offered seeking.
    seek_at: Option<Instant>,
}

impl SeenTimeline {
    /// Whether this timeline still stands in for one the app stopped
    /// reporting: while paused, or until the track would have ended.
    fn lasts(&self, now: Instant) -> bool {
        let since = now.saturating_duration_since(self.at);
        !self.playing
            || since < TIMELINE_HOLD
            || self.position.saturating_add(since.as_millis() as u64) < self.duration
    }

    /// Whether the app offered seeking while it still reported this timeline.
    fn could_seek(&self) -> bool {
        self.seek_at.is_some_and(|at| self.at.saturating_duration_since(at) < TIMELINE_HOLD)
    }
}

impl SteadyTimelines {
    fn steady(&mut self, players: &mut [MediaPlayer], now: Instant) {
        self.seen.retain(|id, _| players.iter().any(|p| &p.id == id));
        for p in players.iter_mut() {
            let offers_seek = p.actions.iter().any(|a| a == "seek");
            let same_track = self.seen.get(&p.id).filter(|s| s.title == p.title);
            let held = |at: Instant| now.saturating_duration_since(at) < TIMELINE_HOLD;
            if let (Some(duration), Some(position)) = (p.duration, p.position) {
                let seek_at = if offers_seek { Some(now) } else { same_track.and_then(|s| s.seek_at) };
                if !offers_seek && seek_at.is_some_and(held) {
                    p.actions.push("seek".to_owned());
                }
                self.seen.insert(
                    p.id.clone(),
                    SeenTimeline {
                        title: p.title.clone(),
                        duration,
                        position,
                        playing: p.playing,
                        at: now,
                        seek_at,
                    },
                );
            } else if let Some(s) = same_track.filter(|s| s.lasts(now)) {
                let moved =
                    if s.playing { now.saturating_duration_since(s.at).as_millis() as u64 } else { 0 };
                let position = s.position.saturating_add(moved).min(s.duration);
                let (duration, could_seek) = (s.duration, s.could_seek());
                // A player that stops reporting its timeline as it pauses
                // stays where the first look saw it paused, rather than
                // running on as if it still played (#1157), and runs on
                // from there once it plays again.
                let (paused_now, resumed_now) = (s.playing && !p.playing, !s.playing && p.playing);
                p.duration = Some(duration);
                p.position = Some(position);
                if !offers_seek && could_seek {
                    p.actions.push("seek".to_owned());
                }
                if (paused_now || resumed_now)
                    && let Some(seen) = self.seen.get_mut(&p.id)
                {
                    seen.position = position;
                    seen.playing = p.playing;
                    if resumed_now {
                        seen.at = now;
                    }
                }
            } else {
                self.seen.remove(&p.id);
            }
        }
    }
}

/// Compares two snapshots of [`MediaPlayer`]s while ignoring normal linear playback
/// position progression so the 4-second poll does not trigger spurious UI/network updates.
fn players_meaningfully_changed(old: &[MediaPlayer], new: &[MediaPlayer], elapsed: Duration) -> bool {
    if old.len() != new.len() {
        return true;
    }
    let elapsed_ms = elapsed.as_millis() as u64;
    for (a, b) in old.iter().zip(new.iter()) {
        if a.id != b.id
            || a.app != b.app
            || a.title != b.title
            || a.artist != b.artist
            || a.album != b.album
            || a.playing != b.playing
            || a.duration != b.duration
            || a.actions != b.actions
            || a.art_key != b.art_key
            || a.art.is_some() != b.art.is_some()
        {
            return true;
        }
        match (a.position, b.position) {
            (None, None) => {}
            (Some(_), None) | (None, Some(_)) => return true,
            (Some(old_pos), Some(new_pos)) => {
                let expected = if a.playing {
                    old_pos.saturating_add(elapsed_ms).min(a.duration.unwrap_or(u64::MAX))
                } else {
                    old_pos
                };
                if new_pos.abs_diff(expected) > 1500 {
                    return true;
                }
            }
        }
    }
    false
}

fn watch(
    session: &GlobalSystemMediaTransportControlsSession,
    changed: &mpsc::Sender<()>,
) -> windows::core::Result<()> {
    session.MediaPropertiesChanged(&TypedEventHandler::new({
        let changed = changed.clone();
        move |_, _| {
            let _ = changed.send(());
            Ok(())
        }
    }))?;
    session.PlaybackInfoChanged(&TypedEventHandler::new({
        let changed = changed.clone();
        move |_, _| {
            let _ = changed.send(());
            Ok(())
        }
    }))?;
    session.TimelinePropertiesChanged(&TypedEventHandler::new({
        let changed = changed.clone();
        move |_, _| {
            let _ = changed.send(());
            Ok(())
        }
    }))?;
    Ok(())
}

/// Every session but NectarLink's own, playing ones first (with Windows'
/// current session first within each group).
fn snapshot(
    live: &[(GlobalSystemMediaTransportControlsSession, String)],
    current: Option<&GlobalSystemMediaTransportControlsSession>,
    art: &mut ArtCache,
) -> Vec<MediaPlayer> {
    let mut players: Vec<(bool, MediaPlayer)> = live
        .iter()
        .filter_map(|(session, aumid)| {
            let id =
                with_sessions(|ids| ids.id_for(session).map(str::to_owned)).unwrap_or_else(|| aumid.clone());
            match player(session, id, aumid, art) {
                Ok(Some(p)) => Some((current.is_some_and(|c| c == session), p)),
                Ok(None) => None,
                Err(e) => {
                    tracing::debug!(error = %e, "can't read a media session");
                    None
                }
            }
        })
        .collect();
    {
        let mut guard = VIDEO.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(set) = guard.as_mut() {
            set.retain(|id| players.iter().any(|(_, p)| &p.id == id));
        }
    }
    let now = Instant::now();
    for (_, p) in &players {
        if p.playing {
            paused_for_call(|s| s.observe_playing(&p.id, now));
        }
    }
    sort_snapshot(&mut players);
    players.into_iter().map(|(_, p)| p).collect()
}

/// Orders Windows media sessions with playing players first, then Windows'
/// current session within each group (#1574).
fn sort_snapshot(players: &mut [(bool, MediaPlayer)]) {
    players.sort_by_key(|(is_current, p)| (!p.playing, !*is_current));
}

/// Whether a session's app ID is NectarLink's own: the process's ID, or the
/// sparse package's (`Nectarlink.Desktop_<publisher>!Nectarlink`) when the
/// app runs with package identity.
fn is_own_id(id: &str) -> bool {
    id.eq_ignore_ascii_case(AUMID)
        || id.get(..AUMID.len() + 1).is_some_and(|p| p.eq_ignore_ascii_case(&format!("{AUMID}_")))
}

fn player(
    session: &GlobalSystemMediaTransportControlsSession,
    id: String,
    raw_aumid: &str,
    art: &mut ArtCache,
) -> windows::core::Result<Option<MediaPlayer>> {
    if is_own_id(raw_aumid) {
        return Ok(None);
    }
    let info = session.GetPlaybackInfo()?;
    let status = info.PlaybackStatus()?;
    if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed {
        return Ok(None);
    }
    let properties = session.TryGetMediaPropertiesAsync()?.join()?;
    // A phone's media this PC shows in the flyout, under whatever ID Windows
    // gives it: sending it on would play a phone's music back to it (#653).
    let raw = |s: windows::core::Result<HSTRING>| s.map(|s| s.to_string_lossy()).unwrap_or_default();
    if super::smtc::is_published(&raw(properties.Title()), &raw(properties.Artist())) {
        return Ok(None);
    }
    let text = |s: windows::core::Result<HSTRING>| {
        s.ok().map(|s| s.to_string_lossy()).filter(|s| !s.trim().is_empty())
    };
    let mut title = text(properties.Title());
    let artist = text(properties.Artist()).filter(|a| !is_opaque_id(a));
    let album = text(properties.AlbumTitle()).filter(|a| !is_opaque_id(a));
    if title.is_none() {
        return Ok(None);
    }
    let video =
        properties.PlaybackType().and_then(|t| t.Value()).is_ok_and(|t| t == MediaPlaybackType::Video);
    {
        let mut guard = VIDEO.lock().unwrap_or_else(|e| e.into_inner());
        let set = guard.get_or_insert_default();
        if video {
            set.insert(id.clone());
        } else {
            set.remove(&id);
        }
    }
    let playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let controls = info.Controls()?;
    let mut actions = Vec::new();
    for (on, action) in [
        (controls.IsPlayEnabled()?, "play"),
        (controls.IsPauseEnabled()?, "pause"),
        (controls.IsNextEnabled()?, "next"),
        (controls.IsPreviousEnabled()?, "previous"),
        (controls.IsPlaybackPositionEnabled()?, "seek"),
    ] {
        if on {
            actions.push(action.to_owned());
        }
    }

    let timeline = session.GetTimelineProperties()?;
    let ms = |ticks: i64| u64::try_from(ticks / 10_000).unwrap_or(0);
    let duration = ms(timeline.EndTime()?.duration - timeline.StartTime()?.duration);
    let (duration, position) = if duration > 0 {
        let mut position = ms(timeline.Position()?.duration);
        // The position is as of the last update; it has moved on since.
        if playing {
            let updated = timeline.LastUpdatedTime()?.universal_time;
            let updated_ms = updated / 10_000 - WINDOWS_TO_UNIX_SECS * 1000;
            let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            position = position.saturating_add(u64::try_from(now_ms - updated_ms).unwrap_or(0));
        }
        (Some(duration), Some(position.min(duration)))
    } else {
        (None, None)
    };

    let mut resolved_app = app_name(raw_aumid);
    let is_browser_app = matches!(
        resolved_app.as_str(),
        "Browser" | "Media" | "Chrome" | "Edge" | "Brave" | "Firefox" | "Vivaldi" | "Opera" | "Zen"
    );
    if is_browser_app
        && let Some(t) = title.clone()
        && let Some((clean_title, site)) = t.rsplit_once(" on ")
    {
        let site = site.trim();
        let clean_title = clean_title.trim();
        if !site.is_empty() && !clean_title.is_empty() && site.len() <= 28 && !is_opaque_id(site) {
            resolved_app = site.to_owned();
            title = Some(clean_title.to_owned());
        }
    }
    let has_smtc_thumb = properties.Thumbnail().is_ok();
    let (art_key, art_bytes) =
        art.get(raw_aumid, &title, &artist, &album, has_smtc_thumb, || thumbnail(&properties)).unzip();
    Ok(Some(MediaPlayer {
        app: resolved_app,
        id,
        title,
        artist,
        album,
        playing,
        duration,
        position,
        actions,
        art_key,
        art: art_bytes,
    }))
}

const MAX_ART_ATTEMPTS: u8 = 8;

type CachedArtEntry = (u8, Option<(String, Vec<u8>)>);

/// Artwork per track, read once: reading it takes a moment.
/// If a player updates its title before its thumbnail stream is ready, we retry
/// on subsequent snapshots instead of permanently locking out `None`, and also
/// persist resolved covers on disk by track hash and album hash.
#[derive(Default)]
struct ArtCache {
    by_track: HashMap<String, CachedArtEntry>,
    by_album: HashMap<String, (String, Vec<u8>)>,
}

impl ArtCache {
    fn track_key(
        id: &str,
        title: &Option<String>,
        artist: &Option<String>,
        album: &Option<String>,
    ) -> String {
        format!("{id}\u{1}{title:?}\u{1}{artist:?}\u{1}{album:?}")
    }

    fn album_key(id: &str, artist: &Option<String>, album: &Option<String>) -> Option<String> {
        let album_str = album.as_deref().map(str::trim).filter(|s| !s.is_empty())?;
        let artist_str = artist.as_deref().map(str::trim).unwrap_or("");
        Some(format!("{id}\u{1}{artist_str}\u{1}{album_str}"))
    }

    fn track_disk_path(track: &str) -> Option<std::path::PathBuf> {
        Some(
            crate::core_host::try_data_dir()?
                .join("cache")
                .join("art")
                .join(format!("pc-track-{:016x}.img", fnv(track.as_bytes()))),
        )
    }

    fn album_disk_path(album: &str) -> Option<std::path::PathBuf> {
        Some(
            crate::core_host::try_data_dir()?
                .join("cache")
                .join("art")
                .join(format!("pc-album-{:016x}.img", fnv(album.as_bytes()))),
        )
    }

    fn get(
        &mut self,
        id: &str,
        title: &Option<String>,
        artist: &Option<String>,
        album: &Option<String>,
        has_smtc_thumb: bool,
        read: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Option<(String, Vec<u8>)> {
        let track = Self::track_key(id, title, artist, album);
        if let Some((_, Some(cached))) = self.by_track.get(&track) {
            return Some(cached.clone());
        }
        let alb_key = Self::album_key(id, artist, album);
        let disk_path = Self::track_disk_path(&track);
        // Bounded on every path in: covers read back from disk used to skip this.
        if self.by_track.len() > 32 {
            self.by_track.clear();
        }
        if self.by_album.len() > 32 {
            self.by_album.clear();
        }
        if !self.by_track.contains_key(&track)
            && let Some(path) = disk_path.as_ref()
            && let Ok(bytes) = std::fs::read(path)
            && !bytes.is_empty()
        {
            let entry = (format!("{:016x}", fnv(&bytes)), bytes);
            if let Some(ak) = alb_key.as_ref() {
                self.by_album.insert(ak.clone(), entry.clone());
            }
            self.by_track.insert(track, (1, Some(entry.clone())));
            return Some(entry);
        }

        let prev_attempts = self.by_track.get(&track).map_or(0, |(a, _)| *a);
        if prev_attempts >= MAX_ART_ATTEMPTS && !has_smtc_thumb {
            return None;
        }
        let attempts = prev_attempts.saturating_add(1);
        let resolved = if has_smtc_thumb { read() } else { None };
        if let Some(bytes) = resolved {
            if let Some(path) = disk_path.as_ref() {
                let _ = std::fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new(".")))
                    .and_then(|()| std::fs::write(path, &bytes));
            }
            if let Some(ak) = alb_key.as_ref()
                && let Some(album_path) = Self::album_disk_path(ak)
            {
                let _ = std::fs::create_dir_all(album_path.parent().unwrap_or(std::path::Path::new(".")))
                    .and_then(|()| std::fs::write(album_path, &bytes));
            }
            let entry = (format!("{:016x}", fnv(&bytes)), bytes);
            if let Some(ak) = alb_key {
                self.by_album.insert(ak, entry.clone());
            }
            self.by_track.insert(track, (attempts, Some(entry.clone())));
            return Some(entry);
        }

        // Fall back to cached album artwork if GSMTC reported no thumbnail or after initial read attempt.
        if (!has_smtc_thumb || attempts >= 2)
            && let Some(ak) = alb_key.as_ref()
        {
            if let Some(cached_album) = self.by_album.get(ak).cloned() {
                self.by_track.insert(track, (attempts, Some(cached_album.clone())));
                return Some(cached_album);
            }
            if let Some(album_path) = Self::album_disk_path(ak)
                && let Ok(bytes) = std::fs::read(&album_path)
                && !bytes.is_empty()
            {
                let entry = (format!("{:016x}", fnv(&bytes)), bytes);
                self.by_album.insert(ak.clone(), entry.clone());
                self.by_track.insert(track, (attempts, Some(entry.clone())));
                return Some(entry);
            }
        }

        self.by_track.insert(track, (attempts, None));
        None
    }

    fn needs_retry(&self, players: &[MediaPlayer]) -> bool {
        players.iter().any(|p| {
            p.art.is_none()
                && self
                    .by_track
                    .get(&Self::track_key(strip_instance_suffix(&p.id), &p.title, &p.artist, &p.album))
                    .is_some_and(|(attempts, cached)| cached.is_none() && *attempts < MAX_ART_ATTEMPTS)
        })
    }
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

fn thumbnail(
    properties: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Vec<u8>> {
    let read = || -> windows::core::Result<Vec<u8>> {
        let stream = properties.Thumbnail()?.OpenReadAsync()?.join()?;
        let size = stream.Size()?;
        let to_load = u32::try_from(size).ok().filter(|&n| n > 0).unwrap_or(512 * 1024);
        let reader = DataReader::CreateDataReader(&stream)?;
        let loaded = reader.LoadAsync(to_load)?.join()?;
        let mut bytes = vec![0u8; loaded as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = read().ok().filter(|b| !b.is_empty())?;
    let is_png_or_jpeg = bytes.starts_with(b"\x89PNG") || bytes.starts_with(b"\xFF\xD8\xFF");
    if is_png_or_jpeg && bytes.len() as u64 <= ART_BYTES {
        return Some(bytes);
    }
    // Either non-PNG/JPEG (e.g. WebP/BMP from browser SMTC) or larger than ART_BYTES:
    // transcode/scale to PNG so Qt and Android always receive standard PNG/JPEG bytes.
    let bitmap = super::image::decode(&bytes).ok()?;
    if (bytes.len() as u64) <= ART_BYTES
        && let Ok(png) = super::image::encode_png(&bitmap)
        && (png.len() as u64) <= ART_BYTES
    {
        return Some(png);
    }
    for max_side in [360, 280, 220, 160] {
        if let Ok(small) = super::image::encode_png(&super::image::scale_to(&bitmap, max_side))
            && (small.len() as u64) <= ART_BYTES
        {
            return Some(small);
        }
    }
    None
}

/// Returns true if `s` looks like an opaque hex hash (e.g. `F0DC299D809B9700`
/// or `308046B0AF4A39CB` used by Chromium/Gecko AUMIDs) or a raw GUID/CRX id.
fn is_opaque_id(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.len() >= 8
        && trimmed.chars().any(|c| c.is_ascii_digit())
        && trimmed.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
    {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("_crx_")
        || lower.starts_with("crx_")
        || lower.starts_with('{')
        || lower.contains("._crx_")
}

/// Looks up `Software\Classes\AppUserModelId\<id>` (`DisplayName`) in the Windows Registry,
/// where unpackaged Win32 browsers (Chrome, Brave, Edge, Firefox, Zen) register their hashed AUMIDs.
fn registry_aumid_display_name(id: &str) -> Option<String> {
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
    };
    let subkey = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{id}"));
    let value_name = HSTRING::from("DisplayName");
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut buf = [0u16; 256];
        let mut byte_len = (buf.len() * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                root,
                &subkey,
                &value_name,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut byte_len),
            )
        };
        if status.is_ok() && byte_len >= 2 {
            let len = (byte_len as usize / 2).saturating_sub(1);
            let name = String::from_utf16_lossy(&buf[..len]).trim().to_owned();
            if !name.is_empty() && !name.starts_with('@') && !is_opaque_id(&name) {
                return Some(name);
            }
        }
    }
    None
}

static APP_NAME_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

/// The app's name as Windows shows it, or a readable form of its ID (memoized per AUMID).
fn app_name(id: &str) -> String {
    let cache = APP_NAME_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(cached) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned() {
        return cached;
    }
    let resolved = (|| {
        let display = AppInfo::GetFromAppUserModelId(&HSTRING::from(id))
            .and_then(|info| info.DisplayInfo()?.DisplayName());
        if let Ok(name) = display {
            let name = name.to_string_lossy();
            if !name.trim().is_empty() && !is_opaque_id(&name) {
                return name;
            }
        }
        if let Some(reg_name) = registry_aumid_display_name(id) {
            return reg_name;
        }
        readable_name(id)
    })();
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_owned(), resolved.clone());
    resolved
}

/// "Spotify.exe" → "Spotify", `C:\…\vlc.exe` → "vlc", "Microsoft.ZuneMusic_8wekyb3d8bbwe!App" → "Media Player",
/// "F0DC299D809B9700" → "Browser".
fn readable_name(id: &str) -> String {
    let id = id.rsplit(['\\', '/']).next().unwrap_or(id);
    let id = id.split('!').next().unwrap_or(id);
    let id = id.split("._crx_").next().unwrap_or(id);
    let base = id.split('_').next().unwrap_or(id);
    let base = base.strip_suffix(".exe").or_else(|| base.strip_suffix(".EXE")).unwrap_or(base);
    let base = base.split('.').next_back().unwrap_or(base).trim();
    let base = match base.rsplit_once('-') {
        Some((prefix, suffix))
            if !prefix.is_empty() && suffix.len() >= 8 && suffix.chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            prefix
        }
        _ => base,
    };
    if base.is_empty() {
        return "Media".into();
    }
    if is_opaque_id(base) {
        return "Browser".into();
    }
    match base.to_ascii_lowercase().as_str() {
        "msedge" => "Edge".into(),
        "chrome" => "Chrome".into(),
        "brave" => "Brave".into(),
        "firefox" => "Firefox".into(),
        "zunemusic" => "Media Player".into(),
        "zunevideo" => "Movies & TV".into(),
        "spotifymusic" | "spotify" => "Spotify".into(),
        "applemusicwin" => "Apple Music".into(),
        _ => base.to_owned(),
    }
}

pub const CAN_OPEN_APP: bool = true;

fn activate_aumid(aumid: &str) -> bool {
    if aumid.trim().is_empty() {
        return false;
    }
    // SAFETY: initializes COM on this worker thread and invokes Windows Shell's local COM activation manager.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let Ok(manager) = CoCreateInstance::<_, IApplicationActivationManager>(
            &ApplicationActivationManager,
            None,
            CLSCTX_LOCAL_SERVER,
        ) else {
            return false;
        };
        manager.ActivateApplication(&HSTRING::from(aumid), PCWSTR::null(), AO_NONE).is_ok()
    }
}

/// What kind of app ID a session has, for the log: never the ID itself,
/// which can be a path with the user's name in it.
fn id_kind(aumid: &str) -> &'static str {
    let id = strip_instance_suffix(aumid.trim()).to_ascii_lowercase();
    if id.contains('!') {
        "packaged"
    } else if id.ends_with(".exe") && id.contains(['\\', '/']) {
        "exe_path"
    } else if id.ends_with(".exe") {
        "exe"
    } else {
        "name"
    }
}

/// A short hash of a session's app ID, so the log's lines about one player
/// can be told from another's without saying which it is.
fn log_id(aumid: &str) -> String {
    let hash = fnv(aumid.as_bytes());
    format!("{:08x}", (hash ^ (hash >> 32)) as u32)
}

/// How Open the player's app went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opened {
    /// One of its shown windows came up.
    Window,
    /// Its hidden window (the app in the notification area) showed again.
    Restored,
    /// A window found by the media's title, for an ID that names no program.
    ByTitle,
    /// Windows activated the app by its ID.
    Activated,
    /// The app was started again, which brings up a running copy.
    Launched,
    Failed,
}

impl Opened {
    fn as_str(self) -> &'static str {
        match self {
            Opened::Window => "window",
            Opened::Restored => "restored",
            Opened::ByTitle => "by_title",
            Opened::Activated => "activated",
            Opened::Launched => "launched",
            Opened::Failed => "failed",
        }
    }
}

/// Opens or brings to the front the app that owns this PC's media session
/// `player` (#868): one of its windows (`player_window`), its hidden main
/// window when it sits in the notification area (#1157), activation by its
/// ID for a packaged app, a window with the media's title for an ID that
/// names no program, else starting it again, which an app that only runs
/// once answers by showing itself.
pub fn open_app(player: &str, title: &str) -> bool {
    let player = player.trim();
    if player.is_empty() {
        return false;
    }
    let aumid = aumid_for(player);
    let (opened, front) = open_app_by(&aumid, title);
    tracing::debug!(
        kind = id_kind(&aumid),
        session = %log_id(&aumid),
        state = opened.as_str(),
        front,
        "open the player's app"
    );
    opened != Opened::Failed
}

/// [`open_app`] for app ID `aumid`; whether the window ended up in front,
/// where that's known.
fn open_app_by(aumid: &str, title: &str) -> (Opened, bool) {
    use super::player_window::{self, Bring};
    let found = player_window::find(aumid);
    if let Some(bring) = player_window::choose(&found.windows, title) {
        let (shows, front) = player_window::bring_up(bring);
        if shows {
            return (
                if matches!(bring, Bring::Restore(_)) { Opened::Restored } else { Opened::Window },
                front,
            );
        }
    }
    let packaged = aumid.contains('!');
    if packaged && activate_aumid(aumid) {
        return (Opened::Activated, false);
    }
    if found.process.is_none()
        && let Some(win) = crate::platform::browser::focus_window_for(aumid, title)
        && crate::platform::tray::focus_window(win.hwnd.0 as isize)
    {
        return (Opened::ByTitle, false);
    }
    let path = player_window::wanted(aumid).path.filter(|p| Path::new(p).is_file());
    let running = found.process.as_ref().map(|(pid, _)| *pid);
    if let Some(path) = path.or_else(|| found.process.map(|(_, path)| path)) {
        player_window::allow_front(running);
        if crate::platform::shell::launch_app(Path::new(&path)).is_ok() {
            return (Opened::Launched, false);
        }
    }
    if !packaged && activate_aumid(aumid) {
        return (Opened::Activated, false);
    }
    (Opened::Failed, false)
}

/// The session for this PC's player `player`.
fn session_for(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    player: &str,
) -> Result<GlobalSystemMediaTransportControlsSession, MediaError> {
    if let Some(session) = with_sessions(|ids| ids.session_for(player).cloned()) {
        return Ok(session);
    }
    let aumid = aumid_for(player);
    manager
        .GetSessions()
        .map_err(|e| MediaError::Failed(e.to_string()))?
        .into_iter()
        .find(|s| {
            s.SourceAppUserModelId().is_ok_and(|id| id == aumid)
                && s.GetPlaybackInfo()
                    .and_then(|info| info.PlaybackStatus())
                    .is_ok_and(|st| st != GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed)
        })
        .ok_or(MediaError::NotFound)
}

/// One call that makes a session play or pause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    Play,
    Pause,
    Toggle,
}

/// The calls that make a session play (`play`) or pause, tried in order
/// until one works: the one asked for, then the session's play/pause toggle
/// when it offers one (`toggle`) and isn't already where it's asked to be.
/// Some players offer only the toggle, or don't take the button they show
/// (#1157).
fn play_pause_tries(play: bool, playing: bool, toggle: bool) -> Vec<Call> {
    let mut tries = vec![if play { Call::Play } else { Call::Pause }];
    if toggle && playing != play {
        tries.push(Call::Toggle);
    }
    tries
}

/// Runs a command on `session`: how it went, for the log.
fn run_on(
    session: &GlobalSystemMediaTransportControlsSession,
    action: MediaAction,
    position: Option<u64>,
) -> Result<&'static str, MediaError> {
    let failed = |e: windows::core::Error| MediaError::Failed(e.to_string());
    let call = match action {
        MediaAction::Play | MediaAction::Pause => {
            let play = action == MediaAction::Play;
            let info = session.GetPlaybackInfo().map_err(failed)?;
            let playing = info
                .PlaybackStatus()
                .is_ok_and(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
            let toggle = info.Controls().and_then(|c| c.IsPlayPauseToggleEnabled()).unwrap_or(false);
            let mut error = None;
            for call in play_pause_tries(play, playing, toggle) {
                let done = match call {
                    Call::Play => session.TryPlayAsync(),
                    Call::Pause => session.TryPauseAsync(),
                    Call::Toggle => session.TryTogglePlayPauseAsync(),
                }
                .and_then(|op| op.join());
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
    if call.and_then(|op| op.join()).map_err(failed)? { Ok("done") } else { Err(MediaError::Unsupported) }
}

/// Runs a command from a phone or NectarLink on one of this PC's sessions,
/// then reads the sessions again shortly after, in case the player doesn't
/// say what changed (#1157).
pub fn command(player: &str, action: MediaAction, position: Option<u64>) -> Result<(), MediaError> {
    // SAFETY: ensures the caller thread is in the multithreaded COM apartment before WinRT async calls.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let manager = MANAGER.get().ok_or(MediaError::Unsupported)?;
    let result = session_for(manager, player).and_then(|session| run_on(&session, action, position));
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

/// Whether this PC's player `player` plays now, as its session says at this
/// moment rather than as last seen: for Play or pause (#1157). `None` when
/// it can't be told.
pub fn is_playing(player: &str) -> Option<bool> {
    // SAFETY: COM for the calling thread, as for a command.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let manager = MANAGER.get()?;
    let session = session_for(manager, player).ok()?;
    let status = session.GetPlaybackInfo().and_then(|info| info.PlaybackStatus()).ok()?;
    Some(status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
}

/// This PC's players that play now, by player ID, as their sessions say at
/// this moment: for Play one at a time (#1157). `None` when it can't be told.
pub fn playing_now() -> Option<Vec<String>> {
    // SAFETY: COM for the calling thread, as for a command.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let manager = MANAGER.get()?;
    let sessions = manager.GetSessions().ok()?;
    let playing = sessions
        .into_iter()
        .filter_map(|session| {
            let aumid = session.SourceAppUserModelId().ok()?.to_string_lossy();
            if is_own_id(&aumid) {
                return None;
            }
            let status = session.GetPlaybackInfo().and_then(|info| info.PlaybackStatus()).ok()?;
            (status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                .then(|| with_sessions(|ids| ids.id_for(&session).map(str::to_owned)).unwrap_or(aumid))
        })
        .collect();
    Some(playing)
}

/// Tracks which PC media sessions were actively playing when a phone call
/// started and were paused by NectarLink, so only those sessions are resumed
/// when the call ends.
#[derive(Debug, Default)]
pub(crate) struct PausedForCall {
    sessions: HashSet<String>,
    paused_at: Option<Instant>,
}

impl PausedForCall {
    pub fn record_paused(&mut self, id: String, now: Instant) {
        self.sessions.insert(id);
        self.paused_at = Some(now);
    }

    /// If a session we paused was manually resumed by the user during the call
    /// (after the initial pause settled), drop it so a subsequent manual pause
    /// during the call won't be overridden when the call ends.
    pub fn observe_playing(&mut self, id: &str, now: Instant) {
        if self.paused_at.is_some_and(|t| now.duration_since(t) >= Duration::from_millis(600)) {
            self.sessions.remove(id);
        }
    }

    pub fn take_to_resume(&mut self) -> HashSet<String> {
        self.paused_at = None;
        std::mem::take(&mut self.sessions)
    }
}

static PAUSED_FOR_CALL: Mutex<Option<PausedForCall>> = Mutex::new(None);

/// Held while pausing or resuming for a call, so the two never interleave
/// (a call that rings only briefly resumes what its pause recorded).
static CALL_MEDIA: Mutex<()> = Mutex::new(());

fn paused_for_call<T>(f: impl FnOnce(&mut PausedForCall) -> T) -> T {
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
    let Some(manager) = MANAGER.get().cloned() else { return };
    let _com = super::audio::ComGuard::new();
    let _serial = CALL_MEDIA.lock().unwrap_or_else(|e| e.into_inner());
    if discard_previous {
        paused_for_call(PausedForCall::take_to_resume);
    }
    let Ok(sessions) = manager.GetSessions() else { return };
    let now = Instant::now();
    for session in sessions {
        let Ok(id_h) = session.SourceAppUserModelId() else { continue };
        let raw_aumid = id_h.to_string_lossy();
        if is_own_id(&raw_aumid) {
            continue;
        }
        let is_playing = session
            .GetPlaybackInfo()
            .and_then(|info| info.PlaybackStatus())
            .is_ok_and(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
        if !is_playing {
            continue;
        }
        let id = with_sessions(|ids| ids.id_for(&session).map(str::to_owned)).unwrap_or(raw_aumid);
        if session.TryPauseAsync().and_then(|op| op.join()).unwrap_or(false) && remember {
            tracing::debug!(session = %id, "temporarily paused PC media");
            paused_for_call(|p| p.record_paused(id, now));
        }
    }
}

/// Resumes only the PC media sessions still paused by a temporary interruption.
pub fn resume_after_call_now() {
    let Some(manager) = MANAGER.get().cloned() else { return };
    let _com = super::audio::ComGuard::new();
    let _serial = CALL_MEDIA.lock().unwrap_or_else(|e| e.into_inner());
    let ids = paused_for_call(PausedForCall::take_to_resume);
    if ids.is_empty() {
        return;
    }
    let Ok(sessions) = manager.GetSessions() else { return };
    for session in sessions {
        let Ok(id_h) = session.SourceAppUserModelId() else { continue };
        let raw_aumid = id_h.to_string_lossy();
        let id = with_sessions(|tracked| tracked.id_for(&session).map(str::to_owned)).unwrap_or(raw_aumid);
        if !ids.contains(&id) {
            continue;
        }
        let is_paused = session
            .GetPlaybackInfo()
            .and_then(|info| info.PlaybackStatus())
            .is_ok_and(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused);
        if is_paused {
            let _ = session.TryPlayAsync().and_then(|op| op.join());
            tracing::debug!(session = %id, "resumed PC media after interruption");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_are_looked_for_every_few_seconds_while_a_phone_is_connected() {
        let secs = |d: Duration| d.as_secs_f32();
        assert_eq!(rescan_after(true, false, false, false), Duration::from_millis(400));
        // A phone shows the media centre: a new, paused or quiet player shows up in moments.
        assert_eq!(secs(rescan_after(false, false, true, true)), 4.0);
        assert_eq!(secs(rescan_after(false, false, false, true)), 4.0);
        assert_eq!(secs(rescan_after(false, true, true, false)), 4.0);
        // No phone and nothing playing: change events, and a rare look.
        assert_eq!(secs(rescan_after(false, false, true, false)), 30.0);
        assert_eq!(secs(rescan_after(false, false, false, false)), 60.0);
    }

    #[test]
    fn nectarlinks_own_sessions_are_left_out() {
        assert!(is_own_id("Nectarlink.Desktop"));
        assert!(is_own_id("Nectarlink.Desktop_x9vsc3j3gdrmg!Nectarlink"));
        assert!(!is_own_id("Spotify.exe"));
        assert!(!is_own_id("Nectarlink.DesktopOther"));
        assert!(!is_own_id("Nectar"));
    }

    fn playing(title: &str, timeline: Option<(u64, u64)>, seek: bool) -> MediaPlayer {
        MediaPlayer {
            id: "Chrome".into(),
            app: "Chrome".into(),
            title: Some(title.into()),
            artist: None,
            album: None,
            playing: true,
            duration: timeline.map(|t| t.0),
            position: timeline.map(|t| t.1),
            actions: [Some("pause"), seek.then_some("seek")]
                .into_iter()
                .flatten()
                .map(str::to_owned)
                .collect(),
            art_key: None,
            art: None,
        }
    }

    #[test]
    fn a_moment_without_a_timeline_keeps_the_seek_bar() {
        let mut steady = SteadyTimelines::default();
        let start = Instant::now();
        let mut first = [playing("Clip", Some((600_000, 10_000)), true)];
        steady.steady(&mut first, start);

        // The app drops its timeline and seeking for a moment.
        let mut blip = [playing("Clip", None, false)];
        steady.steady(&mut blip, start + Duration::from_secs(2));
        assert_eq!(blip[0].duration, Some(600_000));
        assert_eq!(blip[0].position, Some(12_000));
        assert!(blip[0].actions.iter().any(|a| a == "seek"));

        // Seeking alone dropping out is held too.
        let mut no_seek = [playing("Clip", Some((600_000, 13_000)), false)];
        steady.steady(&mut no_seek, start + Duration::from_secs(3));
        assert!(no_seek[0].actions.iter().any(|a| a == "seek"));
    }

    #[test]
    fn a_long_stretch_without_a_timeline_keeps_the_seek_bar_while_the_track_plays() {
        let mut steady = SteadyTimelines::default();
        let start = Instant::now();
        steady.steady(&mut [playing("Clip", Some((600_000, 10_000)), true)], start);

        // The app reports no timeline and no seeking for two minutes.
        let mut gap = [playing("Clip", None, false)];
        steady.steady(&mut gap, start + Duration::from_secs(120));
        assert_eq!(gap[0].duration, Some(600_000));
        assert_eq!(gap[0].position, Some(130_000));
        assert!(gap[0].actions.iter().any(|a| a == "seek"));

        // Seeking it had stopped offering before then isn't brought back.
        let mut steady = SteadyTimelines::default();
        steady.steady(&mut [playing("Clip", Some((600_000, 10_000)), true)], start);
        let at = start + TIMELINE_HOLD * 2;
        steady.steady(&mut [playing("Clip", Some((600_000, 30_000)), false)], at);
        let mut gap = [playing("Clip", None, false)];
        steady.steady(&mut gap, at + Duration::from_secs(1));
        assert_eq!(gap[0].duration, Some(600_000));
        assert!(!gap[0].actions.iter().any(|a| a == "seek"));
    }

    #[test]
    fn a_lasting_or_new_track_without_a_timeline_shows_none() {
        let mut steady = SteadyTimelines::default();
        let start = Instant::now();
        steady.steady(&mut [playing("Clip", Some((600_000, 10_000)), true)], start);

        let mut next = [playing("Another", None, false)];
        steady.steady(&mut next, start + Duration::from_secs(1));
        assert_eq!(next[0].duration, None);
        assert!(!next[0].actions.iter().any(|a| a == "seek"));

        // Carried on past where the track would have ended, it stops.
        steady.steady(&mut [playing("Clip", Some((15_000, 10_000)), true)], start);
        let mut ended = [playing("Clip", None, false)];
        steady.steady(&mut ended, start + Duration::from_secs(5) + TIMELINE_HOLD);
        assert_eq!(ended[0].duration, None);

        let mut seekless = [playing("Clip", Some((600_000, 10_000)), false)];
        steady.steady(&mut seekless, start + TIMELINE_HOLD * 3);
        assert!(!seekless[0].actions.iter().any(|a| a == "seek"));
    }

    #[test]
    fn a_player_that_pauses_without_a_timeline_stops_where_it_paused() {
        let secs = Duration::from_secs;
        let paused = |p: MediaPlayer| MediaPlayer { playing: false, ..p };
        let mut steady = SteadyTimelines::default();
        let start = Instant::now();
        steady.steady(&mut [playing("Song", Some((300_000, 10_000)), true)], start);
        // Paused 2 s on, and the timeline went with it.
        let mut first = [paused(playing("Song", None, false))];
        steady.steady(&mut first, start + secs(2));
        assert_eq!(first[0].position, Some(12_000));
        // Still paused a while later: the bar stays there.
        let mut later = [paused(playing("Song", None, false))];
        steady.steady(&mut later, start + secs(30));
        assert_eq!(later[0].position, Some(12_000));
        // Playing again, it runs on from there.
        let mut again = [playing("Song", None, false)];
        steady.steady(&mut again, start + secs(40));
        assert_eq!(again[0].position, Some(12_000));
        let mut on = [playing("Song", None, false)];
        steady.steady(&mut on, start + secs(45));
        assert_eq!(on[0].position, Some(17_000));
    }

    #[test]
    fn play_or_pause_falls_back_to_the_toggle_only_to_change_state() {
        use Call::*;
        // The button asked for first; the toggle when it's offered and the
        // player isn't already there.
        assert_eq!(play_pause_tries(false, true, true), [Pause, Toggle]);
        assert_eq!(play_pause_tries(true, false, true), [Play, Toggle]);
        // Already there: a toggle would undo it.
        assert_eq!(play_pause_tries(false, false, true), [Pause]);
        assert_eq!(play_pause_tries(true, true, true), [Play]);
        // No toggle offered.
        assert_eq!(play_pause_tries(false, true, false), [Pause]);
    }

    #[test]
    fn app_ids_are_logged_by_kind_and_a_short_hash() {
        assert_eq!(id_kind("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "packaged");
        assert_eq!(id_kind(r"C:\Program Files\AIMP\AIMP.exe"), "exe_path");
        assert_eq!(id_kind("AIMP.exe"), "exe");
        assert_eq!(id_kind("mpc-be64.exe#2"), "exe");
        assert_eq!(id_kind("Spotifast"), "name");
        let id = log_id(r"C:\Users\someone\AIMP\AIMP.exe");
        assert_eq!(id.len(), 8);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(!id.contains("someone"));
        assert_eq!(id, log_id(r"C:\Users\someone\AIMP\AIMP.exe"), "the same player reads the same");
        assert_ne!(id, log_id("AIMP.exe"));
    }

    #[test]
    fn app_ids_read_as_names() {
        assert_eq!(readable_name("Spotify.exe"), "Spotify");
        assert_eq!(readable_name(r"C:\Program Files\VideoLAN\vlc.exe"), "vlc");
        assert_eq!(readable_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Media Player");
        assert_eq!(readable_name("F0DC299D809B9700"), "Browser");
        assert_eq!(readable_name("Chrome"), "Chrome");
        assert_eq!(readable_name(""), "Media");
    }

    #[test]
    fn artwork_is_read_once_per_track() {
        let mut cache = ArtCache::default();
        let mut reads = 0;
        let title = Some("Song".to_owned());
        let album = Some("Album".to_owned());
        for _ in 0..3 {
            let art = cache.get("app", &title, &None, &album, true, || {
                reads += 1;
                Some(vec![1, 2, 3])
            });
            assert_eq!(art.map(|(_, b)| b), Some(vec![1, 2, 3]));
        }
        assert_eq!(reads, 1);
        assert!(cache.get("app", &Some("Other".into()), &None, &None, false, || None).is_none());
        let album_fallback = cache.get("app", &Some("Track 2".into()), &None, &album, false, || None);
        assert_eq!(album_fallback.map(|(_, b)| b), Some(vec![1, 2, 3]));
    }

    #[test]
    fn paused_for_call_resumes_only_what_we_paused_and_drops_user_resumed() {
        let mut state = PausedForCall::default();
        let t0 = Instant::now();
        state.record_paused("Spotify.exe".into(), t0);
        state.record_paused("vlc.exe".into(), t0);

        // Immediate settle notification right after pause does not drop the session.
        state.observe_playing("Spotify.exe", t0 + Duration::from_millis(100));
        assert!(state.sessions.contains("Spotify.exe"));

        // User manually resumes Spotify during the call (after settle window).
        state.observe_playing("Spotify.exe", t0 + Duration::from_secs(2));
        assert!(!state.sessions.contains("Spotify.exe"));

        // When the call ends, only VLC is resumed, and only once.
        let resumed = state.take_to_resume();
        assert_eq!(resumed, HashSet::from(["vlc.exe".to_owned()]));
        assert!(state.take_to_resume().is_empty());
    }

    #[test]
    fn session_ids_disambiguate_same_app_and_stay_stable_when_one_closes() {
        let mut tracker = SessionIds::default();
        tracker.sync(&[
            (1u32, "mpc-be64.exe".to_owned()),
            (2u32, "mpc-be64.exe".to_owned()),
            (3u32, "mpc-be64.exe".to_owned()),
        ]);
        assert_eq!(tracker.id_for(&1), Some("mpc-be64.exe"));
        assert_eq!(tracker.id_for(&2), Some("mpc-be64.exe#2"));
        assert_eq!(tracker.id_for(&3), Some("mpc-be64.exe#3"));
        assert_eq!(tracker.session_for("mpc-be64.exe#2"), Some(&2));
        assert_eq!(tracker.aumid_for("mpc-be64.exe#2"), Some("mpc-be64.exe"));

        // Close window 1: windows 2 and 3 keep their assigned IDs.
        tracker.sync(&[(2u32, "mpc-be64.exe".to_owned()), (3u32, "mpc-be64.exe".to_owned())]);
        assert_eq!(tracker.id_for(&1), None);
        assert_eq!(tracker.id_for(&2), Some("mpc-be64.exe#2"));
        assert_eq!(tracker.id_for(&3), Some("mpc-be64.exe#3"));

        // Close window 2: window 3 keeps #3; opening window 4 reuses the base AUMID.
        tracker.sync(&[(3u32, "mpc-be64.exe".to_owned()), (4u32, "mpc-be64.exe".to_owned())]);
        assert_eq!(tracker.id_for(&3), Some("mpc-be64.exe#3"));
        assert_eq!(tracker.id_for(&4), Some("mpc-be64.exe"));

        // Long AUMIDs stay within the 256-byte protocol limit when suffixed.
        let long_aumid = "a".repeat(255);
        tracker.sync(&[(10u32, long_aumid.clone()), (11u32, long_aumid)]);
        assert!(tracker.id_for(&10).unwrap().len() <= MAX_ID_BYTES);
        let suffixed = tracker.id_for(&11).unwrap();
        assert!(suffixed.ends_with("#2"));
        assert!(suffixed.len() <= MAX_ID_BYTES);
    }

    #[test]
    fn strip_instance_suffix_removes_only_numeric_instance_tags() {
        assert_eq!(strip_instance_suffix("mpc-be64.exe#2"), "mpc-be64.exe");
        assert_eq!(strip_instance_suffix("mpc-be64.exe#12"), "mpc-be64.exe");
        assert_eq!(strip_instance_suffix(r"C:\C#\mpc-be64.exe"), r"C:\C#\mpc-be64.exe");
        assert_eq!(strip_instance_suffix(r"C:\C#\mpc-be64.exe#2"), r"C:\C#\mpc-be64.exe");
        assert_eq!(strip_instance_suffix("mpc-be64.exe#1"), "mpc-be64.exe#1");
        assert_eq!(strip_instance_suffix("mpc-be64.exe#02"), "mpc-be64.exe#02");
        assert_eq!(
            strip_instance_suffix("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify#2"),
            "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"
        );
    }

    #[test]
    fn snapshot_sort_puts_playing_before_paused_and_current_first_in_each_group() {
        let make = |id: &str, is_playing: bool| MediaPlayer {
            id: id.into(),
            playing: is_playing,
            ..playing("Song", None, false)
        };
        let mut list = vec![
            (true, make("ytm-rs", false)),
            (false, make("chrome", true)),
            (false, make("vlc", false)),
            (true, make("spotify", true)),
        ];
        sort_snapshot(&mut list);
        let ids: Vec<&str> = list.iter().map(|(_, p)| p.id.as_str()).collect();
        assert_eq!(ids, ["spotify", "chrome", "ytm-rs", "vlc"]);
    }
}
