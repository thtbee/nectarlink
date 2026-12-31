// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Media between this PC and paired phones (docs/protocol/media.md): what
//! plays on a phone shows in the app and in Windows' media flyout, where
//! it can be controlled; what plays on this PC goes to the phones (see
//! `win::media_sessions`).

use crate::i18n::tr;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_core::{DeviceId, Error, MediaAction, NodeEvent};

use crate::{
    bridge::app::{describe, show_message},
    core_host,
    platform::smtc,
    state::PlayerView,
};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Artwork files by (device, art key), for players that only send a key.
static ART: Mutex<Option<HashMap<(DeviceId, String), PathBuf>>> = Mutex::new(None);
/// Extracted Material 3 color scheme JSON by artwork file path.
static ART_SCHEMES: Mutex<Option<HashMap<PathBuf, String>>> = Mutex::new(None);
/// Artwork file for the currently active local PC media player (if any).
static LOCAL_ART: Mutex<Option<PathBuf>> = Mutex::new(None);
/// Artwork files kept per device (older ones are deleted).
const KEPT_ART: usize = 12;
/// This PC's own artwork kept on disk (the `pc-` files: what its players show,
/// by player, track and album). Every new track adds up to three, and nothing
/// else ever removed them.
const KEPT_LOCAL_ART: usize = 90;
/// The folder is tidied on the first change and then every this many.
const LOCAL_ART_TIDY_EVERY: usize = 24;

fn art_dir() -> PathBuf {
    core_host::host().data_dir.join("cache").join("art")
}

/// Computes or returns the cached Material 3 scheme JSON (`{"seed":...,"light":...,"dark":...}`)
/// for an artwork image file on disk.
pub fn scheme_for_path(path: &std::path::Path) -> String {
    if let Some(existing) = lock(&ART_SCHEMES).as_ref().and_then(|m| m.get(path)).cloned() {
        return existing;
    }
    let json = crate::platform::wallpaper::artwork_scheme_from_path(path).unwrap_or_default();
    let mut cache = lock(&ART_SCHEMES);
    let map = cache.get_or_insert_default();
    if map.len() > 64 {
        map.clear();
    }
    map.insert(path.to_path_buf(), json.clone());
    json
}

fn cached_or_async_scheme(path: &std::path::Path) -> String {
    /// Artwork whose scheme is being worked out: each media refresh asks again until it's
    /// ready, and one worker per file is enough.
    static PENDING: Mutex<Option<std::collections::HashSet<PathBuf>>> = Mutex::new(None);
    if let Some(existing) = lock(&ART_SCHEMES).as_ref().and_then(|m| m.get(path)).cloned() {
        return existing;
    }
    if !lock(&PENDING).get_or_insert_default().insert(path.to_path_buf()) {
        return String::new();
    }
    let path_owned = path.to_path_buf();
    let spawned = nectarlink_core::threads::spawn("media-art-scheme", move || {
        let _ = scheme_for_path(&path_owned);
        if let Some(pending) = lock(&PENDING).as_mut() {
            pending.remove(&path_owned);
        }
        core_host::host().hub.changed(crate::state::Changes::MEDIA);
    });
    if spawned.is_none()
        && let Some(pending) = lock(&PENDING).as_mut()
    {
        // The next refresh asks again.
        pending.remove(path);
    }
    String::new()
}

/// Returns the active media artwork path and its Material 3 color scheme JSON,
/// prioritizing:
/// 1. Any currently playing phone player with artwork
/// 2. Any currently playing local PC player with artwork
/// 3. Any paused phone player with artwork
/// 4. Any paused local PC player with artwork
pub fn active_artwork() -> Option<(PathBuf, String)> {
    let phone_playing = core_host::host()
        .hub
        .read(|s| s.media.iter().find(|p| p.player.playing && p.art.is_some()).and_then(|p| p.art.clone()));
    if let Some(path) = phone_playing {
        let colors = cached_or_async_scheme(&path);
        return Some((path, colors));
    }
    let local_playing = lock(&LOCAL_PLAYERS).iter().any(|(p, ..)| p.playing);
    if local_playing && let Some(path) = lock(&LOCAL_ART).clone() {
        let colors = cached_or_async_scheme(&path);
        return Some((path, colors));
    }
    let phone_any = core_host::host().hub.read(|s| s.media.iter().find_map(|p| p.art.clone()));
    if let Some(path) = phone_any {
        let colors = cached_or_async_scheme(&path);
        return Some((path, colors));
    }
    if let Some(path) = lock(&LOCAL_ART).clone() {
        let colors = cached_or_async_scheme(&path);
        return Some((path, colors));
    }
    None
}

/// Saves the artwork in a media event; returns every player's artwork file
/// by player ID.
pub fn save_art(event: &NodeEvent) -> HashMap<String, PathBuf> {
    let NodeEvent::MediaChanged { device, players } = event else { return HashMap::new() };
    let mut guard = lock(&ART);
    let art = guard.get_or_insert_default();
    let mut found = HashMap::new();
    for player in players {
        let Some(key) = &player.art_key else { continue };
        let slot = (*device, key.clone());
        if let Some(bytes) = player.art.as_ref().filter(|b| crate::icons::is_picture(b)) {
            let ext = if bytes.starts_with(b"\x89PNG") { "png" } else { "jpg" };
            // Keys are the sender's; the file name is ours.
            let name = format!("{}-{:016x}.{ext}", device.short(), fnv(key));
            let path = art_dir().join(name);
            let written = std::fs::create_dir_all(art_dir()).and_then(|()| std::fs::write(&path, bytes));
            match written {
                Ok(()) => {
                    art.insert(slot.clone(), path);
                }
                Err(e) => tracing::warn!(error = %e, "can't save artwork"),
            }
        }
        if let Some(path) = art.get(&slot) {
            found.insert(player.id.clone(), path.clone());
        }
    }
    prune(art, *device, players.iter().filter_map(|p| p.art_key.clone()).collect());
    drop(guard);
    // The colours take a moment to work out, and every other event waits here.
    for path in found.values() {
        let _ = cached_or_async_scheme(path);
    }
    tidy_phone_art();
    found
}

/// Phones' artwork kept on disk, all phones together. Each run only knows of
/// its own files ([`prune`]); this has the ones of runs before it go too.
const KEPT_PHONE_ART: usize = 4 * KEPT_ART;

/// Deletes old artwork of phones now and then, off this thread.
fn tidy_phone_art() {
    static SAVED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    if !SAVED.fetch_add(1, std::sync::atomic::Ordering::Relaxed).is_multiple_of(LOCAL_ART_TIDY_EVERY) {
        return;
    }
    let in_use: Vec<PathBuf> = lock(&ART).iter().flat_map(|art| art.values().cloned()).collect();
    let dir = art_dir();
    nectarlink_core::threads::spawn("media-art-prune", move || {
        let removed = prune_files(&dir, KEPT_PHONE_ART, &in_use, |name| !name.starts_with(LOCAL_PREFIX));
        if removed > 0 {
            tracing::debug!(removed, "old artwork of phones removed");
        }
    });
}

/// Deletes the artwork of a phone that isn't paired any more.
pub fn forget_art(device: DeviceId) {
    if let Some(art) = lock(&ART).as_mut() {
        art.retain(|(d, _), _| *d != device);
    }
    let theirs = format!("{}-", device.short());
    prune_files(&art_dir(), 0, &[], |name| name.starts_with(&theirs));
}

/// Deletes the artwork kept on disk, but for what's shown now.
pub fn clear_art() {
    let mut shown: Vec<PathBuf> =
        core_host::host().hub.read(|s| s.media.iter().filter_map(|p| p.art.clone()).collect());
    shown.extend(lock(&LOCAL_ART).clone());
    shown.extend(lock(&LOCAL_PLAYER_ART).iter().flat_map(|art| art.values().cloned()));
    if let Some(art) = lock(&ART).as_mut() {
        art.retain(|_, path| shown.contains(path));
    }
    prune_files(&art_dir(), 0, &shown, |_| true);
}

/// Deletes a device's artwork beyond the newest few, never what's in use.
fn prune(art: &mut HashMap<(DeviceId, String), PathBuf>, device: DeviceId, in_use: Vec<String>) {
    let mut theirs: Vec<(String, PathBuf)> =
        art.iter().filter(|((d, _), _)| *d == device).map(|((_, k), p)| (k.clone(), p.clone())).collect();
    if theirs.len() <= KEPT_ART {
        return;
    }
    theirs.sort_by_key(|(_, path)| std::fs::metadata(path).and_then(|m| m.modified()).ok());
    let excess = theirs.len() - KEPT_ART;
    for (key, path) in theirs.into_iter().filter(|(k, _)| !in_use.contains(k)).take(excess) {
        let _ = std::fs::remove_file(&path);
        art.remove(&(device, key));
    }
}

/// What the names of this PC's own artwork start with.
const LOCAL_PREFIX: &str = "pc-";

/// Deletes this PC's own artwork in `dir` beyond the newest `keep`, never
/// what's `in_use`. Returns how many went. A file that's wanted again is
/// simply read from the player and written again.
fn prune_local_art(dir: &std::path::Path, keep: usize, in_use: &[PathBuf]) -> usize {
    prune_files(dir, keep, in_use, |name| name.starts_with(LOCAL_PREFIX))
}

/// Deletes the files in `dir` whose name is `one_of` these beyond the newest
/// `keep`, never what's `in_use`. Returns how many went.
fn prune_files(
    dir: &std::path::Path,
    keep: usize,
    in_use: &[PathBuf],
    one_of: impl Fn(&str) -> bool,
) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let mut ours: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| one_of(&e.file_name().to_string_lossy()))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if ours.len() <= keep {
        return 0;
    }
    ours.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    ours.into_iter()
        .skip(keep)
        .filter(|(_, path)| !in_use.contains(path))
        .filter(|(_, path)| std::fs::remove_file(path).is_ok())
        .count()
}

fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Keeps Windows' media flyout showing what plays on the phones.
pub fn update_flyout() {
    let current = core_host::host().hub.read(|s| {
        // A player that's playing wins; then the first one shown.
        let pick = s.media.iter().find(|p| p.player.playing).or_else(|| s.media.first())?;
        let device = s.name_of(&pick.device).unwrap_or_default();
        Some(smtc::Shown { device: pick.device, device_name: device, view: pick.clone() })
    });
    smtc::show(current);
}

/// What the flyout or the keyboard's media keys asked for.
pub fn on_flyout(device: DeviceId, player: String, action: MediaAction, position: Option<u64>) {
    choose(device, &player);
    send(device, player, action, position, false);
}

/// Sentinel DeviceId representing this PC's own local media players in QML `MediaList`.
pub const LOCAL_DEVICE: DeviceId = DeviceId([0; 32]);

/// Play one at a time (#867): Play pressed in NectarLink pauses the others first.
static EXCLUSIVE_PLAYBACK: AtomicBool = AtomicBool::new(false);

pub fn set_exclusive_playback(on: bool) {
    EXCLUSIVE_PLAYBACK.store(on, Ordering::Relaxed);
}

fn exclusive_playback() -> bool {
    EXCLUSIVE_PLAYBACK.load(Ordering::Relaxed)
}

/// The players to pause before `target` plays, with Play one at a time on:
/// every other one that's playing and can pause, on the phones and this PC.
/// A player on this PC is paused even when it doesn't offer Pause: some
/// offer only a play/pause toggle, which pausing falls back to (#1157).
fn players_to_pause(
    target: (DeviceId, &str),
    phones: &[PlayerView],
    locals: &[PlayerView],
) -> Vec<(DeviceId, String)> {
    phones
        .iter()
        .chain(locals)
        .filter(|p| {
            p.player.playing && (p.device == LOCAL_DEVICE || p.player.actions.iter().any(|a| a == "pause"))
        })
        .filter(|p| (p.device, p.player.id.as_str()) != target)
        .map(|p| (p.device, p.player.id.clone()))
        .collect()
}

/// This PC's players that play now, by ID: as their sessions say at this
/// moment when that can be told (`fresh`), among the players shown, else as
/// last seen. A player doesn't always say at once that it started or
/// stopped (#1157).
fn playing_locals(locals: &[PlayerView], fresh: Option<&[String]>) -> Vec<String> {
    locals
        .iter()
        .filter(|p| match fresh {
            Some(ids) => ids.contains(&p.player.id),
            None => p.player.playing,
        })
        .map(|p| p.player.id.clone())
        .collect()
}

/// The player last played, paused or skipped in NectarLink, or picked in Now
/// playing, or that last started playing on its own (#1083). With nothing
/// playing, the tray acts on it, so Play resumes what the user paused and not
/// another paused player.
static REMEMBERED: Mutex<Option<(DeviceId, String)>> = Mutex::new(None);

/// Makes `player` the remembered one; true if that changed it.
fn remember(device: DeviceId, player: &str) -> bool {
    let mut remembered = lock(&REMEMBERED);
    if remembered.as_ref().is_some_and(|(d, p)| *d == device && p == player) {
        return false;
    }
    *remembered = Some((device, player.to_owned()));
    true
}

/// The remembered player (#1083), if any; it may have gone since.
pub fn remembered() -> Option<(DeviceId, String)> {
    lock(&REMEMBERED).clone()
}

/// Picked in Now playing (#1083): the tray acts on it too.
pub fn choose(device: DeviceId, player: &str) {
    if remember(device, player) {
        core_host::host().hub.changed(crate::state::Changes::MEDIA);
    }
}

/// The first of `players` that plays and wasn't among `was_playing` (the IDs
/// of those that played before): one that started playing.
fn started_playing<'a>(
    was_playing: &[String],
    players: &'a [nectarlink_core::MediaPlayer],
) -> Option<&'a str> {
    players.iter().find(|p| p.playing && !was_playing.contains(&p.id)).map(|p| p.id.as_str())
}

/// Runs a command on a phone's player (or this PC's local player if `device == LOCAL_DEVICE`); says so if it didn't work.
pub fn command(device: DeviceId, player: String, action: MediaAction, position: Option<u64>) {
    choose(device, &player);
    let location = if device == LOCAL_DEVICE { "pc" } else { "phone" };
    let exclusive = action == MediaAction::Play && exclusive_playback();
    tracing::debug!(kind = action.as_str(), location, exclusive, "media command");
    if exclusive {
        // Play one at a time: the others pause first, off this thread. This
        // PC's players are asked again there whether they play.
        let phones = core_host::host().hub.read(|s| s.media.clone());
        let others = players_to_pause((device, &player), &phones, &local_views());
        core_host::spawn(play_after_pauses(std::sync::Arc::new(Live), (device, player), others, PAUSE_WAIT));
        return;
    }
    if device == LOCAL_DEVICE {
        // This PC's sessions block for a moment, so they're driven off this thread.
        nectarlink_core::threads::spawn("media-command", move || Live.run_local(&player, action, position));
        return;
    }
    send(device, player, action, position, true);
}

/// How long Play one at a time waits for the other players to pause before
/// playing anyway, so a phone that doesn't answer never holds Play back.
const PAUSE_WAIT: std::time::Duration = std::time::Duration::from_millis(1250);

/// Where media commands go: this PC's sessions and the phones. A trait so the
/// order of Play one at a time can be tested with slow stand-ins.
trait MediaTargets: Send + Sync + 'static {
    /// Runs a command on one of this PC's sessions; blocks until it's done.
    fn run_local(&self, player: &str, action: MediaAction, position: Option<u64>);
    /// This PC's players that play now, asked again (blocks for a moment):
    /// one may not have said yet that it plays.
    fn playing_here(&self) -> Vec<String> {
        Vec::new()
    }
    /// Runs a command on a phone's player; done when the phone has answered.
    /// `tell` shows the user a failure.
    fn run_phone(
        &self,
        device: DeviceId,
        player: String,
        action: MediaAction,
        position: Option<u64>,
        tell: bool,
    ) -> impl Future<Output = ()> + Send;
}

/// The real players.
struct Live;

impl MediaTargets for Live {
    fn run_local(&self, player: &str, action: MediaAction, position: Option<u64>) {
        if let Err(e) = crate::platform::media_sessions::command(player, action, position) {
            tracing::debug!(error = ?e, "media command on this PC failed");
        }
    }

    fn playing_here(&self) -> Vec<String> {
        playing_locals(&local_views(), crate::platform::media_sessions::playing_now().as_deref())
    }

    fn run_phone(
        &self,
        device: DeviceId,
        player: String,
        action: MediaAction,
        position: Option<u64>,
        tell: bool,
    ) -> impl Future<Output = ()> + Send {
        send_now(device, player, action, position, tell)
    }
}

/// Play one at a time (#867): pauses `others` (this PC's in order on one
/// blocking worker, the phones' at once) and waits until they're all done or
/// answered, at most `wait`, then plays `target`. Past `wait` it plays anyway;
/// the late pauses still finish on their own.
async fn play_after_pauses<T: MediaTargets>(
    targets: std::sync::Arc<T>,
    target: (DeviceId, String),
    others: Vec<(DeviceId, String)>,
    wait: std::time::Duration,
) {
    let (local, phones): (Vec<_>, Vec<_>) = others.into_iter().partition(|(d, _)| *d == LOCAL_DEVICE);
    let waiting = local.len() + phones.len();
    let mut pauses = tokio::task::JoinSet::new();
    {
        let targets = targets.clone();
        let target_here = (target.0 == LOCAL_DEVICE).then(|| target.1.clone());
        pauses.spawn_blocking(move || {
            let mut local: Vec<String> = local.into_iter().map(|(_, id)| id).collect();
            // One that plays now though it hadn't said so.
            for id in targets.playing_here() {
                if target_here.as_ref() != Some(&id) && !local.contains(&id) {
                    local.push(id);
                }
            }
            for id in local {
                targets.run_local(&id, MediaAction::Pause, None);
            }
        });
    }
    for (device, id) in phones {
        let targets = targets.clone();
        pauses.spawn(async move { targets.run_phone(device, id, MediaAction::Pause, None, false).await });
    }
    let all_done = async { while pauses.join_next().await.is_some() {} };
    if tokio::time::timeout(wait, all_done).await.is_err() {
        tracing::info!(waiting, "other players didn't pause in time; playing anyway");
        pauses.detach_all();
    }
    let (device, player) = target;
    if device == LOCAL_DEVICE {
        let _ =
            tokio::task::spawn_blocking(move || targets.run_local(&player, MediaAction::Play, None)).await;
    } else {
        targets.run_phone(device, player, MediaAction::Play, None, true).await;
    }
}

/// Whether opening/focusing a local PC player's source application is supported on this OS (#868).
pub fn can_open_app() -> bool {
    crate::platform::media_sessions::CAN_OPEN_APP
}

/// Opens or brings to the foreground the application owning a local PC media session (#868).
pub fn open_app(device: DeviceId, player: String, title: String) {
    if device != LOCAL_DEVICE || player.trim().is_empty() {
        return;
    }
    nectarlink_core::threads::spawn("media-open-app", move || {
        let _ = crate::platform::media_sessions::open_app(&player, &title);
    });
}

/// Picks the player that tray actions target: the remembered one (#1083) if
/// it plays, then a playing phone, then a playing PC player, then the
/// remembered one while it's still there, then a paused phone, then a paused
/// PC player.
fn pick_current_view<'a>(
    phone_players: &'a [PlayerView],
    local_players: &'a [PlayerView],
    remembered: Option<(DeviceId, &str)>,
) -> Option<&'a PlayerView> {
    let is_remembered =
        |p: &PlayerView| remembered.is_some_and(|(device, id)| p.device == device && p.player.id == id);
    let all = || phone_players.iter().chain(local_players);
    all()
        .find(|p| p.player.playing && is_remembered(p))
        .or_else(|| phone_players.iter().find(|p| p.player.playing))
        .or_else(|| local_players.iter().find(|p| p.player.playing))
        .or_else(|| all().find(|p| is_remembered(p)))
        .or_else(|| phone_players.first())
        .or_else(|| local_players.first())
}

/// The player tray actions target right now (on a phone or this PC), which
/// the media tray icon shows (#911).
pub fn current_player() -> Option<PlayerView> {
    current_player_of(|_| true)
}

/// As [`current_player`], of the players `keep` lets through.
pub fn current_player_of(keep: impl Fn(&PlayerView) -> bool) -> Option<PlayerView> {
    let mut phones = core_host::host().hub.read(|s| s.media.clone());
    phones.retain(&keep);
    let mut locals = local_views();
    locals.retain(&keep);
    let remembered = remembered();
    pick_current_view(&phones, &locals, remembered.as_ref().map(|(device, id)| (*device, id.as_str())))
        .cloned()
}

/// Moves a percentage volume by `steps` notches of `step_size`, clamped to `0..=100`.
fn step_volume(current: u8, steps: i32, step_size: i32) -> u8 {
    i32::from(current).saturating_add(steps.saturating_mul(step_size)).clamp(0, 100) as u8
}

/// Toggles play or pause on the current active player (phone or this PC).
pub fn toggle_play_pause_current() {
    let Some(current) = current_player() else { return };
    toggle_play_pause(current);
}

/// Play or Pause, whichever comes next for a player that plays (`playing`)
/// or doesn't.
fn play_or_pause(playing: bool) -> MediaAction {
    if playing { MediaAction::Pause } else { MediaAction::Play }
}

/// Plays or pauses `player`, whichever comes next. One on this PC goes by
/// what its session says at this moment, off this thread: a player that
/// didn't say it paused (AIMP, Spotifast) was paused again by a second
/// press instead of played (#1157).
pub fn toggle_play_pause(player: PlayerView) {
    if player.device != LOCAL_DEVICE {
        command(player.device, player.player.id, play_or_pause(player.player.playing), None);
        return;
    }
    let spawned = std::thread::Builder::new().name("media-play-pause".into()).spawn(move || {
        let now = crate::platform::media_sessions::is_playing(&player.player.id);
        let playing = now.unwrap_or(player.player.playing);
        tracing::debug!(
            asked_again = now.is_some(),
            was = player.player.playing,
            playing,
            "play or pause on this PC"
        );
        command(LOCAL_DEVICE, player.player.id, play_or_pause(playing), None);
    });
    if let Err(e) = spawned {
        tracing::debug!(error = %e, "can't play or pause on this PC");
    }
}

/// The latest skip: the player, its track, where it went and when. A player
/// takes a moment to say where it is now, and the next click counts from here.
struct Skipped {
    device: DeviceId,
    player: String,
    title: Option<String>,
    to: u64,
    at: Instant,
}

static SKIPPED: Mutex<Option<Skipped>> = Mutex::new(None);

/// How long a player gets to say where a skip took it.
const SKIP_SETTLES: Duration = Duration::from_secs(2);

/// A skip forward stops this short of the end, so it never becomes the next track.
const SKIP_END_MARGIN_MS: u64 = 1000;

/// Skips back or forward in what plays (#1830), by the length set for it.
/// Nothing happens where the player can't, or doesn't say where it is.
pub fn skip_current(forward: bool) {
    skip_steps(if forward { 1 } else { -1 });
}

/// Skips `steps` lengths at once, back when it's below zero: the wheel over the
/// media tray icon (#1854).
pub fn skip_steps(steps: i32) {
    if steps == 0 {
        return;
    }
    let forward = steps > 0;
    let Some(PlayerView { device, player, at, .. }) = current_player() else { return };
    let by = u64::from(crate::settings::skip_seconds()) * 1000 * u64::from(steps.unsigned_abs());
    let to = {
        let mut skipped = lock(&SKIPPED);
        let last = skipped.as_ref().filter(|s| {
            s.device == device
                && s.player == player.id
                && s.title == player.title
                && s.at.elapsed() < SKIP_SETTLES
        });
        let from = match last {
            Some(last) => Some((last.to, last.at.elapsed())),
            None => player.position.map(|p| (p, at.elapsed().unwrap_or_default())),
        };
        let Some(to) = from.and_then(|(from, since)| skip_to(&player, from, since, by, forward)) else {
            return;
        };
        let title = player.title.clone();
        *skipped = Some(Skipped { device, player: player.id.clone(), title, to, at: Instant::now() });
        to
    };
    choose(device, &player.id);
    seek_soon(device, player.id, to);
}

/// A place to go to in a player.
type Seek = (DeviceId, String, u64);

/// The newest skip that hasn't gone yet, and whether a thread sends them.
static SEEKS: Mutex<(Option<Seek>, bool)> = Mutex::new((None, false));

/// How long a skip is left alone before the next one goes.
const SEEK_EVERY: Duration = Duration::from_millis(150);

/// Goes to `to` in a player. The first skip goes at once. A wheel turns faster
/// than a player follows, so of those that come right after it only the newest
/// goes, and one thread sends them all: an older one can't come in last.
fn seek_soon(device: DeviceId, player: String, to: u64) {
    let sending = {
        let mut seeks = lock(&SEEKS);
        seeks.0 = Some((device, player, to));
        std::mem::replace(&mut seeks.1, true)
    };
    if sending {
        return;
    }
    let worker = nectarlink_core::threads::spawn("media-seek", || {
        while let Some((device, player, to)) = next_seek(&SEEKS) {
            if device == LOCAL_DEVICE {
                Live.run_local(&player, MediaAction::Seek, Some(to));
            } else {
                // A player that can't after all: nothing happens, and nothing is said.
                send(device, player, MediaAction::Seek, Some(to), false);
            }
            std::thread::sleep(SEEK_EVERY);
        }
    });
    if worker.is_none() {
        lock(&SEEKS).1 = false;
    }
}

/// The skip to send now. With none left, the thread that asks is done.
fn next_seek(seeks: &Mutex<(Option<Seek>, bool)>) -> Option<Seek> {
    let mut seeks = lock(seeks);
    let next = seeks.0.take();
    seeks.1 = next.is_some();
    next
}

/// Where a skip of `by` ms takes `player`, which was at `from` ms `since` ago:
/// never before the start, nor so close to the end that the next track comes.
/// `None` when it can't seek, or there's no telling where the end is.
fn skip_to(
    player: &nectarlink_core::MediaPlayer,
    from: u64,
    since: Duration,
    by: u64,
    forward: bool,
) -> Option<u64> {
    if !player.actions.iter().any(|a| a == MediaAction::Seek.as_str()) {
        return None;
    }
    let passed = if player.playing { u64::try_from(since.as_millis()).unwrap_or(u64::MAX) } else { 0 };
    let now = from.saturating_add(passed);
    let end = player.duration.filter(|d| *d > 0);
    if !forward {
        return Some(end.map_or(now, |end| now.min(end)).saturating_sub(by));
    }
    let last = end?.saturating_sub(SKIP_END_MARGIN_MS);
    (now < last).then(|| now.saturating_add(by).min(last))
}

/// Sets a player's volume: this PC's speakers, or the phone's media volume.
pub fn set_volume(device: DeviceId, level: u8) {
    let level = level.min(100);
    if device == LOCAL_DEVICE {
        // Off the caller's thread, the window's: it can take a moment. One
        // worker sets the newest level, so a slider can't end on an older one.
        static WANTED: Mutex<(Option<u8>, bool)> = Mutex::new((None, false));
        let working = {
            let mut wanted = lock(&WANTED);
            wanted.0 = Some(level);
            std::mem::replace(&mut wanted.1, true)
        };
        if !working {
            let worker = nectarlink_core::threads::spawn("speaker-level", || {
                loop {
                    let next = {
                        let mut wanted = lock(&WANTED);
                        let next = wanted.0.take();
                        wanted.1 = next.is_some();
                        next
                    };
                    let Some(level) = next else { break };
                    let _ = crate::platform::audio::set_speaker_volume(level);
                    crate::deck::broadcast_live_state();
                }
            });
            if worker.is_none() {
                lock(&WANTED).1 = false;
            }
        }
        return;
    }
    let Some(node) = core_host::node() else { return };
    core_host::host().hub.update(|s| {
        let Some(mut next) = s.toggles.get(&device).cloned() else { return crate::state::Changes::NONE };
        next.volume = level;
        s.set_toggles(device, Some(next))
    });
    core_host::spawn(async move {
        let level = nectarlink_core::PhoneToggleValue::Level(level);
        if let Err(e) = node.set_phone_toggle(device, "volume".into(), level).await {
            // Back to what the phone last said, not a volume it doesn't have.
            let latest = node.phone_toggles(device);
            core_host::host().hub.update(|s| s.set_toggles(device, latest));
            show_message(describe(&e));
        }
    });
}

/// How loud a phone gets back when it isn't known how loud it was: quiet, as
/// someone may have it in their ears.
const UNMUTED: u8 = 20;

/// Each phone's volume from before it was muted here.
static BEFORE_MUTE: Mutex<Option<HashMap<DeviceId, u8>>> = Mutex::new(None);

/// Mutes a phone's media, whose volume is `now`, or puts back what it was.
pub fn toggle_phone_mute(device: DeviceId, now: u8) {
    let level = after_mute_press(lock(&BEFORE_MUTE).get_or_insert_default(), device, now);
    set_volume(device, level);
}

fn after_mute_press(before: &mut HashMap<DeviceId, u8>, device: DeviceId, now: u8) -> u8 {
    if now > 0 {
        before.insert(device, now);
        return 0;
    }
    before.get(&device).copied().unwrap_or(UNMUTED)
}

/// Makes an iPhone one step louder or softer.
pub fn step_phone_volume(device: DeviceId, up: bool) {
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        if let Err(e) = node.bridge_volume(device, up).await {
            show_message(describe(&e));
        }
    });
}

/// Changes the volume of the current player by `steps` wheel notches of 5%.
pub fn adjust_volume_current(steps: i32) {
    if steps == 0 {
        return;
    }
    let Some(player) = current_player() else { return };
    let device = player.device;
    // An iPhone's goes one step a notch.
    if player.player.actions.iter().any(|a| a == nectarlink_core::iphone_bridge::VOLUME_STEPS) {
        for _ in 0..steps.unsigned_abs().min(5) {
            step_phone_volume(device, steps > 0);
        }
        return;
    }
    if device != LOCAL_DEVICE {
        let Some(current) = core_host::host().hub.read(|s| s.toggles.get(&device).map(|t| t.volume)) else {
            return;
        };
        let next = step_volume(current, steps, 5);
        if next != current {
            set_volume(device, next);
        }
        return;
    }
    // The audio endpoint calls can block for a moment, so they stay off the tray
    // thread. One worker at a time applies the notches in order: two reading the
    // same level at once would drop a notch, or set an older level last.
    if PC_WHEEL.push(steps)
        && nectarlink_core::threads::spawn("speaker-volume", || PC_WHEEL.drain(step_speaker_volume)).is_none()
    {
        PC_WHEEL.no_worker();
    }
}

/// Moves this PC's speaker volume by `steps` notches of 5%, unmuting on the way up.
fn step_speaker_volume(steps: i32) {
    let Some((current, muted)) = crate::platform::audio::speaker_state() else { return };
    let next = step_volume(current, steps, 5);
    if next != current {
        // Here, not by `set_volume`: the next notch counts from this level.
        let _ = crate::platform::audio::set_speaker_volume(next);
        crate::deck::broadcast_live_state();
    }
    if steps > 0 && muted {
        let _ = crate::platform::audio::set_speaker_mute(false);
        crate::deck::broadcast_live_state();
    }
}

/// Wheel notches for this PC's volume that no worker has applied yet.
static PC_WHEEL: WheelQueue = WheelQueue::new();

/// Wheel notches waiting for the one worker that applies them, so they're
/// applied one batch at a time, in order, and none is lost.
struct WheelQueue {
    state: Mutex<WheelState>,
}

struct WheelState {
    steps: i32,
    working: bool,
}

impl WheelQueue {
    const fn new() -> Self {
        Self { state: Mutex::new(WheelState { steps: 0, working: false }) }
    }

    /// Adds notches. True when no worker is running, so the caller starts one.
    fn push(&self, steps: i32) -> bool {
        let mut state = lock(&self.state);
        state.steps = state.steps.saturating_add(steps);
        !std::mem::replace(&mut state.working, true)
    }

    /// The worker [`push`](Self::push) asked for couldn't start: its notches
    /// are dropped, and the next notch starts one again.
    fn no_worker(&self) {
        let mut state = lock(&self.state);
        state.steps = 0;
        state.working = false;
    }

    /// The worker's loop: applies everything added since the last batch until
    /// nothing is left. Notches added while `apply` runs go in the next batch.
    fn drain(&self, mut apply: impl FnMut(i32)) {
        // If `apply` panics, the next notch starts a new worker.
        struct OnPanic<'a>(&'a WheelQueue);
        impl Drop for OnPanic<'_> {
            fn drop(&mut self) {
                if std::thread::panicking() {
                    lock(&self.0.state).working = false;
                }
            }
        }
        let _on_panic = OnPanic(self);
        loop {
            let steps = {
                let mut state = lock(&self.state);
                if state.steps == 0 {
                    // Still under the lock: a push after this starts a new worker.
                    state.working = false;
                    return;
                }
                std::mem::take(&mut state.steps)
            };
            apply(steps);
        }
    }
}

fn send(device: DeviceId, player: String, action: MediaAction, position: Option<u64>, tell: bool) {
    core_host::spawn(send_now(device, player, action, position, tell));
}

/// Runs a command on a phone's player and waits for its answer; `tell` shows a failure.
async fn send_now(device: DeviceId, player: String, action: MediaAction, position: Option<u64>, tell: bool) {
    let Some(node) = core_host::node() else { return };
    let result = node.media_command(device, player, action, position).await;
    let message = match result {
        Ok(()) => return,
        Err(Error::NotFound) => tr!("Media", "That player isn't playing anymore."),
        Err(Error::Unsupported) => tr!("Media", "That player can't do that."),
        Err(Error::Denied) => tr!("Media", "Media is turned off for that device."),
        Err(e) => describe(&e),
    };
    tracing::debug!(message, "media command failed");
    if tell {
        show_message(message);
    }
}

/// The hub's view of a player, with when its position was measured.
pub fn view(device: DeviceId, mut player: nectarlink_core::MediaPlayer, art: Option<PathBuf>) -> PlayerView {
    player.art = None;
    PlayerView { device, player, art, at: std::time::SystemTime::now() }
}

/// Folds a media event into the hub (artwork saved first) and updates the
/// flyout.
pub fn on_event(event: &NodeEvent) {
    let changed = match event {
        NodeEvent::MediaChanged { device, players } => {
            let was_playing: Vec<String> = core_host::host().hub.read(|s| {
                s.media
                    .iter()
                    .filter(|p| p.device == *device && p.player.playing)
                    .map(|p| p.player.id.clone())
                    .collect()
            });
            // A phone's player that started playing takes over (#1083).
            if let Some(id) = started_playing(&was_playing, players) {
                remember(*device, id);
            }
            let art = save_art(event);
            let views = players.iter().map(|p| view(*device, p.clone(), art.get(&p.id).cloned())).collect();
            core_host::host().hub.update(|s| s.set_media(*device, views));
            true
        }
        // Offline or unpaired devices' players are cleared by the hub.
        NodeEvent::LinkChanged { .. } | NodeEvent::DeviceRemoved(_) => true,
        _ => false,
    };
    if changed {
        update_flyout();
    }
}

/// Latest local media players on this PC and when they were sampled.
static LOCAL_PLAYERS: Mutex<Vec<(nectarlink_core::MediaPlayer, std::time::SystemTime, std::time::Instant)>> =
    Mutex::new(Vec::new());
/// Saved artwork paths by player ID for local PC media sessions.
static LOCAL_PLAYER_ART: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);
/// Tracks when this PC's players paused so paused sessions stay ordered by
/// most recently paused across Windows and Linux (#1574).
static LOCAL_PAUSE_ORDER: Mutex<Option<LocalPauseOrder>> = Mutex::new(None);

#[derive(Default)]
struct LocalPauseOrder {
    was_playing: HashSet<String>,
    paused_seq: HashMap<String, u64>,
    next_seq: u64,
}

impl LocalPauseOrder {
    /// Updates pause recency for live sessions and orders `players`:
    /// playing first (preserving platform order), then most recently paused,
    /// then paused sessions that were never seen playing.
    fn observe_and_order(&mut self, players: &mut [nectarlink_core::MediaPlayer]) {
        self.paused_seq.retain(|id, _| players.iter().any(|p| !p.playing && p.id == *id));
        for p in players.iter() {
            if !p.playing && self.was_playing.contains(&p.id) {
                self.next_seq = self.next_seq.wrapping_add(1);
                self.paused_seq.insert(p.id.clone(), self.next_seq);
            }
        }
        self.was_playing = players.iter().filter(|p| p.playing).map(|p| p.id.clone()).collect();
        players.sort_by_key(|p| {
            if p.playing {
                (0u8, 0u64)
            } else if let Some(&seq) = self.paused_seq.get(&p.id) {
                (1u8, u64::MAX - seq)
            } else {
                (2u8, 0u64)
            }
        });
    }
}

/// Returns `PlayerView`s for all active local media sessions on this PC so
/// the Desktop UI can display and control PC media alongside phone media.
pub fn local_views() -> Vec<PlayerView> {
    let guard = lock(&LOCAL_PLAYERS);
    let art_guard = lock(&LOCAL_PLAYER_ART);
    guard
        .iter()
        .map(|(p, sampled_sys, _)| {
            let mut player = p.clone();
            let art = art_guard.as_ref().and_then(|m| m.get(&player.id)).cloned();
            player.art = None;
            PlayerView { device: LOCAL_DEVICE, player, art, at: *sampled_sys }
        })
        .collect()
}

/// Returns the current playback position in seconds of the active local media
/// player on this PC (if any player has a non-zero position).
pub fn local_playback_position_secs() -> Option<u32> {
    let guard = lock(&LOCAL_PLAYERS);
    let (player, _, sampled_at) = guard
        .iter()
        .find(|(p, _, _)| p.playing && p.position.is_some_and(|pos| pos > 0))
        .or_else(|| guard.iter().find(|(p, _, _)| p.position.is_some_and(|pos| pos > 0)))?;
    let base_ms = player.position?;
    let extra_ms = if player.playing { sampled_at.elapsed().as_millis() as u64 } else { 0 };
    let total_ms = match player.duration {
        Some(dur) if dur > 0 => base_ms.saturating_add(extra_ms).min(dur),
        _ => base_ms.saturating_add(extra_ms),
    };
    let secs = (total_ms / 1000) as u32;
    (secs > 0).then_some(secs)
}

/// What plays on this PC changed: tell the phones and refresh Desktop UI.
pub fn local_changed(mut players: Vec<nectarlink_core::MediaPlayer>) {
    lock(&LOCAL_PAUSE_ORDER).get_or_insert_default().observe_and_order(&mut players);
    let now_sys = std::time::SystemTime::now();
    let now = std::time::Instant::now();
    {
        let mut local = lock(&LOCAL_PLAYERS);
        let was_playing: Vec<String> =
            local.iter().filter(|(p, ..)| p.playing).map(|(p, ..)| p.id.clone()).collect();
        // One of this PC's players that started playing takes over (#1083).
        if let Some(id) = started_playing(&was_playing, &players) {
            remember(LOCAL_DEVICE, id);
        }
        *local = players.iter().cloned().map(|p| (p, now_sys, now)).collect();
    }
    let mut per_player_art = HashMap::new();
    for p in &players {
        if let Some(bytes) = p.art.as_ref().filter(|b| crate::icons::is_picture(b)) {
            let key = p.art_key.as_deref().unwrap_or(&p.id);
            let ext = if bytes.starts_with(b"\x89PNG") { "png" } else { "jpg" };
            let path = art_dir().join(format!("pc-{:016x}.{ext}", fnv(key)));
            if !path.exists() {
                let _ = std::fs::create_dir_all(art_dir()).and_then(|()| std::fs::write(&path, bytes));
            }
            let _ = scheme_for_path(&path);
            per_player_art.insert(p.id.clone(), path);
        }
    }
    let chosen_art = players
        .iter()
        .find(|p| p.playing && per_player_art.contains_key(&p.id))
        .or_else(|| players.iter().find(|p| per_player_art.contains_key(&p.id)))
        .and_then(|p| per_player_art.get(&p.id).cloned());
    static CHANGES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    if CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed).is_multiple_of(LOCAL_ART_TIDY_EVERY) {
        let in_use: Vec<PathBuf> = per_player_art.values().cloned().collect();
        let dir = art_dir();
        nectarlink_core::threads::spawn("media-art-prune", move || {
            let removed = prune_local_art(&dir, KEPT_LOCAL_ART, &in_use);
            if removed > 0 {
                tracing::debug!(removed, "old artwork of this PC's players removed");
            }
        });
    }
    *lock(&LOCAL_PLAYER_ART) = Some(per_player_art);
    *lock(&LOCAL_ART) = chosen_art;
    core_host::host().hub.changed(crate::state::Changes::MEDIA);
    crate::deck::on_local_media_changed(&players);
    static UPDATES: OnceLock<tokio::sync::watch::Sender<Vec<nectarlink_core::MediaPlayer>>> = OnceLock::new();
    let updates = UPDATES.get_or_init(|| {
        let (tx, mut rx) = tokio::sync::watch::channel(Vec::new());
        core_host::spawn(async move {
            let Some(node) = core_host::wait_for_node().await else { return };
            while rx.changed().await.is_ok() {
                let players = rx.borrow_and_update().clone();
                node.media_changed(players).await;
            }
        });
        tx
    });
    updates.send_replace(players);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unmuting_a_phone_gives_back_its_own_volume() {
        let (one, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let mut before = HashMap::new();
        assert_eq!(after_mute_press(&mut before, one, 15), 0);
        assert_eq!(after_mute_press(&mut before, one, 0), 15);
        assert_eq!(after_mute_press(&mut before, one, 60), 0);
        assert_eq!(after_mute_press(&mut before, one, 0), 60);
        assert_eq!(after_mute_press(&mut before, other, 0), UNMUTED, "muted on the phone itself");
    }

    #[test]
    fn wheel_notches_queue_for_one_worker() {
        let queue = WheelQueue::new();
        assert!(queue.push(1), "the first notch starts a worker");
        assert!(!queue.push(2), "later ones join it");
        let mut applied = Vec::new();
        queue.drain(|steps| {
            applied.push(steps);
            // Added while a batch is applied: comes in the next one.
            if applied.len() == 1 {
                assert!(!queue.push(-1));
            }
        });
        assert_eq!(applied, [3, -1]);
        assert!(queue.push(1), "once drained, the next notch starts a worker again");
    }

    #[test]
    fn a_wheel_worker_that_never_started_doesnt_hold_up_the_next_notch() {
        let queue = WheelQueue::new();
        assert!(queue.push(2));
        // The system couldn't start the thread (#1222).
        queue.no_worker();
        assert!(queue.push(1), "the next notch starts a worker again");
        let mut applied = Vec::new();
        queue.drain(|steps| applied.push(steps));
        assert_eq!(applied, [1], "the lost notches aren't applied late");
    }

    #[test]
    fn wheel_notches_from_many_threads_all_land_in_order() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, AtomicI32, Ordering},
        };
        let queue = Arc::new(WheelQueue::new());
        let level = Arc::new(AtomicI32::new(0));
        let busy = Arc::new(AtomicBool::new(false));
        let workers: Vec<_> = (0..8)
            .map(|i| {
                let (queue, level, busy) = (queue.clone(), level.clone(), busy.clone());
                std::thread::spawn(move || {
                    let mut started = Vec::new();
                    for _ in 0..200 {
                        let steps = if i % 2 == 0 { 2 } else { -1 };
                        if queue.push(steps) {
                            let (queue, level, busy) = (queue.clone(), level.clone(), busy.clone());
                            started.push(std::thread::spawn(move || {
                                queue.drain(|steps| {
                                    assert!(!busy.swap(true, Ordering::SeqCst), "one worker at a time");
                                    // Read, then set, like the speaker volume.
                                    let current = level.load(Ordering::SeqCst);
                                    std::thread::yield_now();
                                    level.store(current + steps, Ordering::SeqCst);
                                    busy.store(false, Ordering::SeqCst);
                                })
                            }));
                        }
                    }
                    started
                })
            })
            .collect();
        for worker in workers {
            for started in worker.join().unwrap() {
                started.join().unwrap();
            }
        }
        // 4 threads x 200 x +2 and 4 threads x 200 x -1.
        assert_eq!(level.load(Ordering::SeqCst), 800);
    }

    #[test]
    fn a_panicking_worker_does_not_block_the_wheel() {
        let queue = WheelQueue::new();
        assert!(queue.push(1));
        let caught =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| queue.drain(|_| panic!("audio"))));
        assert!(caught.is_err());
        assert!(queue.push(1), "the next notch starts a new worker");
    }

    #[test]
    fn this_pcs_old_artwork_goes_and_the_rest_stays() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, age_secs: u64| {
            let path = dir.path().join(name);
            let f = std::fs::File::create(&path).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age_secs)).unwrap();
            path
        };
        let oldest = file("pc-track-01.img", 500);
        let in_use = file("pc-02.png", 400);
        let newer = file("pc-album-03.img", 300);
        let newest = file("pc-track-04.img", 200);
        let phones = file("386j39qo-05.jpg", 900);

        let removed = prune_local_art(dir.path(), 2, std::slice::from_ref(&in_use));
        assert_eq!(removed, 1);
        assert!(!oldest.exists(), "the oldest of this PC's goes");
        assert!(in_use.exists(), "what a player is showing stays");
        assert!(newer.exists() && newest.exists());
        assert!(phones.exists(), "a phone's artwork isn't this one's to remove");
        assert_eq!(prune_local_art(dir.path(), 10, &[]), 0);

        // Phones' files, those of earlier runs too, go by age as well.
        let old = file("386j39qo-01.jpg", 1000);
        let others = |name: &str| !name.starts_with(LOCAL_PREFIX);
        assert_eq!(prune_files(dir.path(), 1, &[], others), 1);
        assert!(!old.exists() && phones.exists());
        assert!(newer.exists() && newest.exists());
        // One phone is unpaired: only its files go.
        let other = file("zzzzzzzz-01.jpg", 10);
        assert_eq!(prune_files(dir.path(), 0, &[], |name| name.starts_with("386j39qo-")), 1);
        assert!(!phones.exists() && other.exists());
    }

    fn player(device: DeviceId, id: &str, playing: bool, actions: &[&str]) -> PlayerView {
        PlayerView {
            device,
            player: nectarlink_core::MediaPlayer {
                id: id.into(),
                app: id.into(),
                title: None,
                artist: None,
                album: None,
                playing,
                duration: None,
                position: None,
                actions: actions.iter().map(|a| (*a).to_owned()).collect(),
                art_key: None,
                art: None,
            },
            art: None,
            at: std::time::UNIX_EPOCH,
        }
    }

    #[test]
    fn a_skip_stays_in_the_track_and_only_where_the_player_seeks() {
        let track = |playing, duration| {
            let mut p = player(LOCAL_DEVICE, "podcast", playing, &["pause", "seek"]).player;
            p.duration = duration;
            p
        };
        let since = Duration::from_secs(3);
        let hour = Some(3_600_000);
        // From where it is by now: a playing one has moved on since it last said.
        assert_eq!(skip_to(&track(true, hour), 60_000, since, 10_000, true), Some(73_000));
        assert_eq!(skip_to(&track(true, hour), 60_000, since, 10_000, false), Some(53_000));
        assert_eq!(skip_to(&track(false, hour), 60_000, since, 30_000, true), Some(90_000));
        // Not before the start, and never the next track.
        assert_eq!(skip_to(&track(false, hour), 4_000, since, 10_000, false), Some(0));
        assert_eq!(skip_to(&track(false, hour), 3_595_000, since, 10_000, true), Some(3_599_000));
        assert_eq!(skip_to(&track(false, hour), 3_599_500, since, 10_000, true), None, "not backwards");
        assert_eq!(skip_to(&track(true, hour), 3_599_000, since * 9, 10_000, false), Some(3_590_000));
        assert_eq!(skip_to(&track(true, Some(500)), 0, since, 5_000, true), None);
        // A live stream has no end to stay before; back is fine.
        for none in [None, Some(0)] {
            assert_eq!(skip_to(&track(false, none), 60_000, since, 10_000, true), None);
            assert_eq!(skip_to(&track(false, none), 60_000, since, 10_000, false), Some(50_000));
        }
        let mut fixed = track(true, hour);
        fixed.actions.retain(|a| a != "seek");
        assert_eq!(skip_to(&fixed, 60_000, since, 10_000, true), None);
        assert_eq!(skip_to(&fixed, 60_000, since, 10_000, false), None);
    }

    #[test]
    fn of_skips_that_come_together_only_the_newest_goes() {
        let seeks = Mutex::new((None, true));
        for to in [10_000, 20_000, 30_000] {
            lock(&seeks).0 = Some((LOCAL_DEVICE, "podcast".to_owned(), to));
        }
        assert_eq!(next_seek(&seeks), Some((LOCAL_DEVICE, "podcast".to_owned(), 30_000)));
        assert!(lock(&seeks).1, "the thread goes on: another may come while it sends");
        assert_eq!(next_seek(&seeks), None);
        assert!(!lock(&seeks).1, "the next skip starts a thread again");
    }

    /// Stand-in players for Play one at a time: this PC's pauses take
    /// `local_pause`, a phone answers a pause after `phone_pause` (`None`:
    /// never). Everything done is logged in order.
    struct Slow {
        log: Mutex<Vec<String>>,
        local_pause: std::time::Duration,
        phone_pause: Option<std::time::Duration>,
        /// What this PC's sessions say plays, asked again.
        here: Vec<String>,
    }

    impl Slow {
        fn new(local_pause_ms: u64, phone_pause_ms: Option<u64>) -> std::sync::Arc<Self> {
            Self::with_here(local_pause_ms, phone_pause_ms, &[])
        }

        fn with_here(
            local_pause_ms: u64,
            phone_pause_ms: Option<u64>,
            here: &[&str],
        ) -> std::sync::Arc<Self> {
            std::sync::Arc::new(Self {
                log: Mutex::new(Vec::new()),
                local_pause: std::time::Duration::from_millis(local_pause_ms),
                phone_pause: phone_pause_ms.map(std::time::Duration::from_millis),
                here: here.iter().map(|id| (*id).to_owned()).collect(),
            })
        }

        fn log(&self) -> Vec<String> {
            lock(&self.log).clone()
        }
    }

    impl MediaTargets for Slow {
        fn run_local(&self, player: &str, action: MediaAction, _: Option<u64>) {
            if action == MediaAction::Pause {
                std::thread::sleep(self.local_pause);
            }
            lock(&self.log).push(format!("{action:?} {player}"));
        }

        fn playing_here(&self) -> Vec<String> {
            self.here.clone()
        }

        fn run_phone(
            &self,
            _: DeviceId,
            player: String,
            action: MediaAction,
            _: Option<u64>,
            _: bool,
        ) -> impl Future<Output = ()> + Send {
            let delay =
                if action == MediaAction::Pause { self.phone_pause } else { Some(std::time::Duration::ZERO) };
            async move {
                match delay {
                    Some(delay) => tokio::time::sleep(delay).await,
                    None => std::future::pending::<()>().await,
                }
                lock(&self.log).push(format!("{action:?} {player}"));
            }
        }
    }

    const PHONE: DeviceId = DeviceId([7; 32]);
    const LONG: std::time::Duration = std::time::Duration::from_secs(5);

    #[tokio::test(flavor = "multi_thread")]
    async fn this_pcs_player_plays_only_after_the_others_paused() {
        let slow = Slow::new(80, Some(150));
        let others = vec![(LOCAL_DEVICE, "spotify".to_owned()), (PHONE, "music".to_owned())];
        play_after_pauses(slow.clone(), (LOCAL_DEVICE, "aimp".into()), others, LONG).await;
        let log = slow.log();
        assert_eq!(log.len(), 3, "{log:?}");
        assert_eq!(log[2], "Play aimp", "both pauses come first: {log:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_phones_player_plays_only_after_this_pc_paused() {
        let slow = Slow::new(150, Some(0));
        let others = vec![(LOCAL_DEVICE, "spotify".to_owned()), (LOCAL_DEVICE, "vlc".to_owned())];
        play_after_pauses(slow.clone(), (PHONE, "music".into()), others, LONG).await;
        assert_eq!(slow.log(), ["Pause spotify", "Pause vlc", "Play music"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_phone_that_never_answers_doesnt_hold_play_back() {
        let slow = Slow::new(0, None);
        let others = vec![(PHONE, "music".to_owned()), (LOCAL_DEVICE, "spotify".to_owned())];
        let wait = std::time::Duration::from_millis(200);
        let started = std::time::Instant::now();
        play_after_pauses(slow.clone(), (LOCAL_DEVICE, "aimp".into()), others, wait).await;
        let took = started.elapsed();
        assert_eq!(slow.log(), ["Pause spotify", "Play aimp"], "plays without the phone's answer");
        assert!(took >= wait, "it waited for the phone first ({took:?})");
        assert!(took < LONG, "but not for long ({took:?})");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_late_pause_still_lands_after_playing_anyway() {
        let slow = Slow::new(0, Some(300));
        let wait = std::time::Duration::from_millis(100);
        let started = std::time::Instant::now();
        play_after_pauses(
            slow.clone(),
            (LOCAL_DEVICE, "aimp".into()),
            vec![(PHONE, "music".to_owned())],
            wait,
        )
        .await;
        assert!(started.elapsed() >= wait, "it waited for the phone first");
        assert_eq!(slow.log(), ["Play aimp"]);
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        assert_eq!(slow.log(), ["Play aimp", "Pause music"], "the phone still pauses, just late");
    }

    #[test]
    fn players_to_pause_skips_the_one_pressed() {
        let locals = [
            player(LOCAL_DEVICE, "spotify", true, &["pause"]),
            player(LOCAL_DEVICE, "aimp", true, &["pause"]),
        ];
        assert_eq!(
            players_to_pause((LOCAL_DEVICE, "aimp"), &[], &locals),
            [(LOCAL_DEVICE, "spotify".to_owned())]
        );
    }

    #[test]
    fn players_to_pause_skips_paused_players() {
        let locals = [
            player(LOCAL_DEVICE, "spotify", false, &["play"]),
            player(LOCAL_DEVICE, "aimp", false, &["play"]),
        ];
        assert!(players_to_pause((LOCAL_DEVICE, "aimp"), &[], &locals).is_empty());
    }

    #[test]
    fn players_to_pause_skips_phone_players_that_cannot_pause() {
        let phones = [player(PHONE, "radio", true, &["next"])];
        assert!(players_to_pause((LOCAL_DEVICE, "aimp"), &phones, &[]).is_empty());
        // This PC's are paused anyway: pausing falls back to their play/pause toggle.
        let locals = [player(LOCAL_DEVICE, "spotifast", true, &["next"])];
        assert_eq!(
            players_to_pause((LOCAL_DEVICE, "aimp"), &[], &locals),
            [(LOCAL_DEVICE, "spotifast".to_owned())]
        );
    }

    #[test]
    fn this_pcs_players_that_play_now_go_by_what_their_sessions_say_now() {
        let locals = [
            player(LOCAL_DEVICE, "aimp", false, &["play"]),
            player(LOCAL_DEVICE, "spotifast", true, &["pause"]),
            player(LOCAL_DEVICE, "vlc", false, &["play"]),
        ];
        // Asked again: AIMP plays though it hadn't said so, Spotifast paused.
        let fresh = ["aimp".to_owned(), "nectarlink-own".to_owned()];
        assert_eq!(playing_locals(&locals, Some(fresh.as_slice())), ["aimp"]);
        // Can't be asked: as last seen.
        assert_eq!(playing_locals(&locals, None), ["spotifast"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn play_one_at_a_time_pauses_a_player_that_plays_without_having_said_so() {
        // AIMP plays, but NectarLink last saw it paused; VLC is the one pressed.
        let slow = Slow::with_here(0, Some(0), &["aimp", "vlc"]);
        play_after_pauses(slow.clone(), (LOCAL_DEVICE, "vlc".into()), Vec::new(), LONG).await;
        assert_eq!(slow.log(), ["Pause aimp", "Play vlc"], "the one pressed isn't paused");
        // Listed and found again: paused once.
        let slow = Slow::with_here(0, Some(0), &["aimp"]);
        let others = vec![(LOCAL_DEVICE, "aimp".to_owned())];
        play_after_pauses(slow.clone(), (PHONE, "music".into()), others, LONG).await;
        assert_eq!(slow.log(), ["Pause aimp", "Play music"]);
    }

    #[test]
    fn play_or_pause_is_the_other_one() {
        assert_eq!(play_or_pause(true), MediaAction::Pause);
        assert_eq!(play_or_pause(false), MediaAction::Play);
    }

    #[test]
    fn players_to_pause_includes_phone_and_pc_players() {
        let phone = DeviceId([7; 32]);
        let other_phone = DeviceId([8; 32]);
        let phones = [
            player(phone, "com.music", true, &["pause"]),
            // Same player ID on another phone: a different player.
            player(other_phone, "aimp", true, &["pause", "next"]),
        ];
        let locals = [
            player(LOCAL_DEVICE, "spotify", true, &["pause"]),
            player(LOCAL_DEVICE, "aimp", false, &["play"]),
        ];
        assert_eq!(
            players_to_pause((LOCAL_DEVICE, "aimp"), &phones, &locals),
            [
                (phone, "com.music".to_owned()),
                (other_phone, "aimp".to_owned()),
                (LOCAL_DEVICE, "spotify".to_owned())
            ]
        );
        // Pressed on a phone: this PC's playing player pauses, the phone's own doesn't.
        assert_eq!(
            players_to_pause((phone, "com.music"), &phones, &locals),
            [(other_phone, "aimp".to_owned()), (LOCAL_DEVICE, "spotify".to_owned())]
        );
    }

    /// [`pick_current_view`]'s device, player ID and whether it plays.
    fn pick(
        phones: &[PlayerView],
        locals: &[PlayerView],
        remembered: Option<(DeviceId, &str)>,
    ) -> Option<(DeviceId, String, bool)> {
        pick_current_view(phones, locals, remembered)
            .map(|p| (p.device, p.player.id.clone(), p.player.playing))
    }

    #[test]
    fn tray_media_helpers_pick_active_player_and_clamp_volume() {
        // Playing PC player beats a paused phone player.
        let picked =
            pick(&[player(PHONE, "p1", false, &[])], &[player(LOCAL_DEVICE, "pc1", true, &[])], None);
        assert_eq!(picked, Some((LOCAL_DEVICE, "pc1".into(), true)));

        // Playing phone player beats a playing PC player.
        let picked = pick(&[player(PHONE, "p1", true, &[])], &[player(LOCAL_DEVICE, "pc1", true, &[])], None);
        assert_eq!(picked, Some((PHONE, "p1".into(), true)));

        // Paused phone player is picked when nothing is playing.
        let picked =
            pick(&[player(PHONE, "p1", false, &[])], &[player(LOCAL_DEVICE, "pc1", false, &[])], None);
        assert_eq!(picked, Some((PHONE, "p1".into(), false)));

        assert!(pick(&[], &[], None).is_none());

        assert_eq!(step_volume(50, 1, 5), 55);
        assert_eq!(step_volume(98, 2, 5), 100);
        assert_eq!(step_volume(3, -1, 5), 0);
    }

    #[test]
    fn with_nothing_playing_the_tray_acts_on_the_player_last_controlled() {
        // #1083: YouTube was paused earlier, then Spotify was paused from the tray.
        let locals =
            [player(LOCAL_DEVICE, "youtube", false, &[]), player(LOCAL_DEVICE, "spotify", false, &[])];
        assert_eq!(
            pick(&[], &locals, Some((LOCAL_DEVICE, "spotify"))),
            Some((LOCAL_DEVICE, "spotify".into(), false))
        );
        // It beats a paused phone player too, and a phone's can be remembered.
        let phones = [player(PHONE, "com.music", false, &[]), player(PHONE, "com.podcasts", false, &[])];
        assert_eq!(
            pick(&phones, &locals, Some((LOCAL_DEVICE, "spotify"))),
            Some((LOCAL_DEVICE, "spotify".into(), false))
        );
        assert_eq!(
            pick(&phones, &locals, Some((PHONE, "com.podcasts"))),
            Some((PHONE, "com.podcasts".into(), false))
        );
    }

    #[test]
    fn a_playing_player_still_takes_over_from_a_paused_remembered_one() {
        let phones = [player(PHONE, "com.music", true, &[])];
        let locals =
            [player(LOCAL_DEVICE, "youtube", true, &[]), player(LOCAL_DEVICE, "spotify", false, &[])];
        assert_eq!(
            pick(&[], &locals, Some((LOCAL_DEVICE, "spotify"))),
            Some((LOCAL_DEVICE, "youtube".into(), true))
        );
        assert_eq!(
            pick(&phones, &locals, Some((LOCAL_DEVICE, "spotify"))),
            Some((PHONE, "com.music".into(), true))
        );
    }

    #[test]
    fn the_remembered_player_wins_among_those_playing() {
        let phones = [player(PHONE, "com.music", true, &[])];
        let locals = [player(LOCAL_DEVICE, "youtube", true, &[]), player(LOCAL_DEVICE, "spotify", true, &[])];
        assert_eq!(
            pick(&phones, &locals, Some((LOCAL_DEVICE, "spotify"))),
            Some((LOCAL_DEVICE, "spotify".into(), true))
        );
    }

    #[test]
    fn a_remembered_player_that_closed_is_passed_over() {
        let locals = [player(LOCAL_DEVICE, "youtube", false, &[])];
        assert_eq!(
            pick(&[], &locals, Some((LOCAL_DEVICE, "spotify"))),
            Some((LOCAL_DEVICE, "youtube".into(), false))
        );
        // The same player ID on another device is another player.
        let phones = [player(PHONE, "com.music", false, &[])];
        let other_phone = DeviceId([8; 32]);
        assert_eq!(
            pick(&phones, &locals, Some((other_phone, "com.music"))),
            Some((PHONE, "com.music".into(), false))
        );
    }

    #[test]
    fn a_player_that_starts_playing_is_found() {
        let now = |list: &[(&str, bool)]| -> Vec<nectarlink_core::MediaPlayer> {
            list.iter().map(|(id, playing)| player(LOCAL_DEVICE, id, *playing, &[]).player).collect()
        };
        let was = vec!["youtube".to_owned()];
        assert_eq!(started_playing(&was, &now(&[("youtube", true), ("spotify", true)])), Some("spotify"));
        assert_eq!(
            started_playing(&was, &now(&[("youtube", true), ("spotify", false)])),
            None,
            "still playing"
        );
        assert_eq!(started_playing(&[], &now(&[("spotify", false)])), None, "paused");
        assert_eq!(started_playing(&[], &now(&[("vlc", true)])), Some("vlc"), "a new player, playing");
    }

    #[test]
    fn remembering_says_when_it_changed() {
        // The one test that touches the shared slot.
        assert!(remember(PHONE, "com.music"));
        assert!(!remember(PHONE, "com.music"), "the same player again");
        assert!(remember(LOCAL_DEVICE, "com.music"), "the same ID on this PC is another player");
        assert_eq!(remembered(), Some((LOCAL_DEVICE, "com.music".to_owned())));
    }

    #[test]
    fn local_pause_order_puts_playing_first_then_most_recently_paused() {
        let mut order = LocalPauseOrder::default();
        let make = |list: &[(&str, bool)]| -> Vec<nectarlink_core::MediaPlayer> {
            list.iter().map(|(id, playing)| player(LOCAL_DEVICE, id, *playing, &[]).player).collect()
        };
        fn ids(list: &[nectarlink_core::MediaPlayer]) -> Vec<&str> {
            list.iter().map(|p| p.id.as_str()).collect()
        }

        // Three players playing, plus one already paused from before.
        let mut snap = make(&[("chrome", true), ("ytm", true), ("spotify", true), ("vlc", false)]);
        order.observe_and_order(&mut snap);
        assert_eq!(ids(&snap), ["chrome", "ytm", "spotify", "vlc"]);

        // Pause chrome first: playing stay first, chrome is ahead of never-played vlc.
        let mut snap = make(&[("vlc", false), ("chrome", false), ("ytm", true), ("spotify", true)]);
        order.observe_and_order(&mut snap);
        assert_eq!(ids(&snap), ["ytm", "spotify", "chrome", "vlc"]);

        // Pause spotify next: spotify is more recently paused than chrome.
        let mut snap = make(&[("chrome", false), ("vlc", false), ("spotify", false), ("ytm", true)]);
        order.observe_and_order(&mut snap);
        assert_eq!(ids(&snap), ["ytm", "spotify", "chrome", "vlc"]);

        // Resume chrome: moves back to playing; spotify stays the most recently paused.
        let mut snap = make(&[("spotify", false), ("vlc", false), ("ytm", true), ("chrome", true)]);
        order.observe_and_order(&mut snap);
        assert_eq!(ids(&snap), ["ytm", "chrome", "spotify", "vlc"]);

        // Spotify closes and later reopens already paused: no longer treated as recently paused.
        let mut snap = make(&[("ytm", true), ("chrome", true), ("vlc", false)]);
        order.observe_and_order(&mut snap);
        let mut snap = make(&[("ytm", true), ("chrome", false), ("vlc", false)]);
        order.observe_and_order(&mut snap);
        let mut snap = make(&[("spotify", false), ("vlc", false), ("chrome", false), ("ytm", true)]);
        order.observe_and_order(&mut snap);
        assert_eq!(ids(&snap), ["ytm", "chrome", "spotify", "vlc"]);
    }
}
