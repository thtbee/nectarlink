// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What plays on this PC, for paired phones (`docs/protocol/media.md`): active
//! MPRIS2 media sessions on Linux via native in-process `zbus` D-Bus queries
//! and signal subscriptions (`PropertiesChanged`, `Seeked`, `NameOwnerChanged`),
//! artwork resolution/caching, and remote transport commands.
//!
//! NectarLink's own MPRIS session (`org.mpris.MediaPlayer2.nectarlink`) is
//! excluded so a phone never gets its own music echoed back.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use nectarlink_core::{MediaAction, MediaError, MediaPlayer};
use zbus::zvariant::{ObjectPath, OwnedValue};

/// Maximum inline artwork payload (256 KiB); larger covers are scaled and JPEG-encoded.
const ART_BYTES: u64 = 256 * 1024;
const ACTIVE_REFRESH_INTERVAL: Duration = Duration::from_secs(3);
const IDLE_REFRESH_INTERVAL: Duration = Duration::from_secs(10);
/// With no phone connected and nothing playing, the players are looked at less
/// often (MPRIS signals still wake the loop at once).
const OFFLINE_IDLE_REFRESH_INTERVAL: Duration = Duration::from_secs(15);
const OFFLINE_EMPTY_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const SIGNAL_COALESCE_WINDOW: Duration = Duration::from_millis(60);
const CALL_PAUSE_TTL: Duration = Duration::from_secs(60 * 30);

/// How long to wait for an MPRIS signal before looking at the players again anyway.
fn refresh_after(any_playing: bool, has_players: bool, phone_online: bool) -> Duration {
    if any_playing {
        ACTIVE_REFRESH_INTERVAL
    } else if phone_online {
        IDLE_REFRESH_INTERVAL
    } else if has_players {
        OFFLINE_IDLE_REFRESH_INTERVAL
    } else {
        OFFLINE_EMPTY_REFRESH_INTERVAL
    }
}

type OnChange = Box<dyn Fn(Vec<MediaPlayer>) + Send + Sync>;

static STARTED: OnceLock<()> = OnceLock::new();
static PAUSED_FOR_CALL: Mutex<Option<PausedForCall>> = Mutex::new(None);
static CALL_MEDIA: Mutex<()> = Mutex::new(());
/// The `https` covers the players say they show: player, title, address.
static COVER_URLS: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());
/// The longest address kept; some players put the whole picture in one.
const COVER_URL_MAX: usize = 1024;

const PLAYER_PREFIX: &str = "org.mpris.MediaPlayer2.";
/// How long a player has to answer: one that hangs mustn't hold up the rest,
/// or a call that wants the others paused.
const PLAYER_ANSWER: Duration = Duration::from_millis(1500);

/// The bus the players are asked on, kept between looks.
static PLAYER_BUS: Mutex<Option<zbus::blocking::Connection>> = Mutex::new(None);

/// The players' bus and the players on it. A bus that went away is connected
/// to again once.
fn players_on_bus() -> Option<(zbus::blocking::Connection, Vec<String>)> {
    for _ in 0..2 {
        let conn = {
            let mut kept = PLAYER_BUS.lock().unwrap_or_else(|e| e.into_inner());
            if kept.is_none() {
                *kept = super::session_bus_within(PLAYER_ANSWER).ok();
            }
            kept.clone()?
        };
        if let Some(buses) = list_mpris_buses(&conn) {
            return Some((conn, buses));
        }
        *PLAYER_BUS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    None
}

#[derive(Debug)]
struct PausedForCall {
    players: Vec<String>,
    paused_at: Instant,
}

impl PausedForCall {
    fn take_valid(&mut self, now: Instant) -> Vec<String> {
        let taken = std::mem::take(&mut self.players);
        if now.saturating_duration_since(self.paused_at) <= CALL_PAUSE_TTL { taken } else { Vec::new() }
    }

    fn observe_playing(&mut self, id: &str, now: Instant) {
        if now.saturating_duration_since(self.paused_at) >= Duration::from_millis(600) {
            self.players.retain(|p| p != id);
        }
    }
}

/// The `https` address of the cover `player` shows with `title`, when it says
/// one.
pub fn cover_url(player: &str, title: &str) -> Option<String> {
    let covers = COVER_URLS.lock().unwrap_or_else(|e| e.into_inner());
    covers.iter().find(|(p, t, _)| p == player && t == title).map(|(_, _, url)| url.clone())
}

fn https_cover(player: &RawMprisPlayer) -> Option<(String, String, String)> {
    let url = player.art_url.as_deref()?;
    let https = url.get(..8).is_some_and(|start| start.eq_ignore_ascii_case("https://"));
    (https && url.len() <= COVER_URL_MAX).then(|| (player.id.clone(), player.title.clone(), url.to_owned()))
}

/// Whether the MPRIS session for `id` corresponds to a video player or browser.
pub fn says_video(id: &str) -> bool {
    let lower = id.trim().to_ascii_lowercase();
    for needle in [
        "vlc",
        "mpv",
        "totem",
        "celluloid",
        "haruna",
        "dragon",
        "smplayer",
        "kodi",
        "chrome",
        "chromium",
        "firefox",
        "brave",
        "vivaldi",
        "opera",
        "msedge",
        "zen",
    ] {
        if lower.contains(needle) {
            return true;
        }
    }
    false
}

/// Raw MPRIS player record before artwork bytes are loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawMprisPlayer {
    pub id: String,
    pub app: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub playing: bool,
    pub duration: Option<u64>,
    pub position: Option<u64>,
    pub actions: Vec<String>,
    pub art_url: Option<String>,
}

/// Caches resolved artwork bytes by URL so repeated polls do not re-read disk.
#[derive(Default)]
struct ArtCache {
    by_url: HashMap<String, Option<(String, Vec<u8>)>>,
}

impl ArtCache {
    fn resolve(&mut self, art_url: Option<&str>) -> Option<(String, Vec<u8>)> {
        let url = art_url?.trim();
        if url.is_empty() {
            return None;
        }
        // A cover inside its own address would be kept twice.
        let key = if url.starts_with(DATA_URL) {
            format!("{DATA_URL}{:016x}", fnv(url.as_bytes()))
        } else {
            url.to_owned()
        };
        if let Some(cached) = self.by_url.get(&key) {
            return cached.clone();
        }
        // Players name a cover before they have written it: look again next time.
        if resolve_art_file_url(url).is_some_and(|path| !path.exists()) {
            return None;
        }
        if self.by_url.len() > 64 {
            self.by_url.clear();
        }
        let loaded = load_art_from_url(url);
        self.by_url.insert(key, loaded.clone());
        loaded
    }
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) =
                ((bytes[i + 1] as char).to_digit(16), (bytes[i + 2] as char).to_digit(16))
        {
            out.push(((hi << 4) | lo) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Resolves a `file://` MPRIS `artUrl` (with percent-encoding) to a local filesystem path.
pub(crate) fn resolve_art_file_url(art_url: &str) -> Option<PathBuf> {
    let trimmed = art_url.trim().trim_matches('\'').trim_matches('"').trim();
    let rest = trimmed.strip_prefix("file://")?;
    let decoded = percent_decode(rest);
    if decoded.trim().is_empty() { None } else { Some(PathBuf::from(decoded)) }
}

const DATA_URL: &str = "data:";
/// The largest cover read, before it's scaled down.
const MAX_SOURCE: u64 = 32 * 1024 * 1024;

/// The picture inside a `data:image/...;base64,` address.
fn data_url_bytes(url: &str) -> Option<Vec<u8>> {
    let (kind, data) = url.strip_prefix(DATA_URL)?.split_once(',')?;
    if !kind.starts_with("image/") || !kind.ends_with(";base64") || data.len() as u64 > MAX_SOURCE {
        return None;
    }
    data_encoding::BASE64.decode(data.trim().as_bytes()).ok()
}

fn file_bytes(path: PathBuf) -> Option<Vec<u8>> {
    let file = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_SOURCE {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_SOURCE + 1).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn load_art_from_url(art_url: &str) -> Option<(String, Vec<u8>)> {
    let bytes = match resolve_art_file_url(art_url) {
        Some(path) => file_bytes(path)?,
        None => data_url_bytes(art_url)?,
    };
    if bytes.is_empty() || bytes.len() as u64 > MAX_SOURCE {
        return None;
    }
    let is_png_or_jpeg = bytes.starts_with(b"\x89PNG") || bytes.starts_with(b"\xFF\xD8\xFF");
    if is_png_or_jpeg && (bytes.len() as u64) <= ART_BYTES {
        let key = format!("{:016x}", fnv(&bytes));
        return Some((key, bytes));
    }
    let bitmap = super::image::decode(&bytes).ok()?;
    for max_side in [360, 280, 220, 160] {
        let scaled = super::image::scale_to(&bitmap, max_side);
        if let Ok(jpeg) = super::image::encode_jpeg(&scaled, 85)
            && (jpeg.len() as u64) <= ART_BYTES
        {
            let key = format!("{:016x}", fnv(&jpeg));
            return Some((key, jpeg));
        }
    }
    None
}

/// Watches this PC's active MPRIS2 media sessions on a background thread;
/// `on_change` is invoked whenever the player list or playback state meaningfully changes.
pub fn start<F>(on_change: F)
where
    F: Fn(Vec<MediaPlayer>) + Send + Sync + 'static,
{
    if STARTED.set(()).is_err() {
        return;
    }
    let on_change: OnChange = Box::new(on_change);
    let spawned = std::thread::Builder::new().name("media-sessions".into()).spawn(move || run(&on_change));
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't spawn Linux media-sessions watcher");
    }
}

fn run(on_change: &OnChange) {
    let (wake_tx, wake_rx) = mpsc::channel::<()>();
    spawn_dbus_signal_watchers(wake_tx);

    let mut art_cache = ArtCache::default();
    let mut last: Option<(Vec<MediaPlayer>, Instant)> = None;
    loop {
        let players = snapshot(&mut art_cache);
        let any_playing = players.iter().any(|p| p.playing);
        let has_players = !players.is_empty();
        let should_emit = match &last {
            None => true,
            Some((prev, prev_at)) => players_meaningfully_changed(prev, &players, prev_at.elapsed()),
        };
        if should_emit {
            on_change(players.clone());
            last = Some((players, Instant::now()));
        }
        let wait_timeout = refresh_after(any_playing, has_players, crate::core_host::has_online_device());
        if wake_rx.recv_timeout(wait_timeout).is_ok() {
            while wake_rx.recv_timeout(SIGNAL_COALESCE_WINDOW).is_ok() {}
        }
    }
}

fn spawn_dbus_signal_watchers(wake_tx: mpsc::Sender<()>) {
    let tx_props = wake_tx.clone();
    let _ = std::thread::Builder::new().name("mpris-props-watch".into()).spawn(move || {
        loop {
            let Ok(conn) = super::session_bus() else {
                std::thread::sleep(Duration::from_secs(5));
                continue;
            };
            let Ok(rule) = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .path("/org/mpris/MediaPlayer2")
                .map(|b| b.build())
            else {
                return;
            };
            let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, &conn, None) else {
                std::thread::sleep(Duration::from_secs(5));
                continue;
            };
            for msg in iter {
                let Ok(msg) = msg else { break };
                let hdr = msg.header();
                let member = hdr.member().map(|m| m.as_str()).unwrap_or("");
                if matches!(member, "PropertiesChanged" | "Seeked") && tx_props.send(()).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });

    let _ = std::thread::Builder::new().name("mpris-owner-watch".into()).spawn(move || {
        loop {
            let Ok(conn) = super::session_bus() else {
                std::thread::sleep(Duration::from_secs(5));
                continue;
            };
            let Ok(rule) = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface("org.freedesktop.DBus")
                .and_then(|b| b.member("NameOwnerChanged"))
                // Every program that connects changes a name: only players matter.
                .and_then(|b| b.arg0ns("org.mpris.MediaPlayer2"))
                .map(|b| b.build())
            else {
                return;
            };
            let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, &conn, None) else {
                std::thread::sleep(Duration::from_secs(5));
                continue;
            };
            for msg in iter {
                let Ok(msg) = msg else { break };
                if let Ok((name, _old_owner, _new_owner)) =
                    msg.body().deserialize::<(String, String, String)>()
                    && let Some(suffix) = name.strip_prefix("org.mpris.MediaPlayer2.")
                    && !is_excluded_player(suffix)
                    && wake_tx.send(()).is_err()
                {
                    return;
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// Compares two snapshots of [`MediaPlayer`]s while ignoring normal linear playback
/// position progression so periodic polling does not trigger spurious UI/network updates.
pub(crate) fn players_meaningfully_changed(
    old: &[MediaPlayer],
    new: &[MediaPlayer],
    elapsed: Duration,
) -> bool {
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

fn snapshot(art_cache: &mut ArtCache) -> Vec<MediaPlayer> {
    let raw_players = query_players();
    *COVER_URLS.lock().unwrap_or_else(|e| e.into_inner()) =
        raw_players.iter().filter_map(https_cover).collect();
    let now = Instant::now();
    let mut players = Vec::with_capacity(raw_players.len());
    for raw in raw_players {
        if raw.playing
            && let Ok(mut guard) = PAUSED_FOR_CALL.lock()
            && let Some(state) = guard.as_mut()
        {
            state.observe_playing(&raw.id, now);
        }
        let (art_key, art) = art_cache.resolve(raw.art_url.as_deref()).unzip();
        players.push(MediaPlayer {
            app: raw.app,
            id: raw.id,
            title: Some(raw.title),
            artist: raw.artist,
            album: raw.album,
            playing: raw.playing,
            duration: raw.duration,
            position: raw.position,
            actions: raw.actions,
            art_key,
            art,
        });
    }
    players.sort_by_key(|p| !p.playing);
    players
}

fn deserialize_string_list(msg: &zbus::message::Message) -> Option<Vec<String>> {
    let body = msg.body();
    body.deserialize::<Vec<String>>().ok().or_else(|| body.deserialize::<(Vec<String>,)>().ok().map(|(v,)| v))
}

fn deserialize_properties_map(msg: &zbus::message::Message) -> Option<HashMap<String, OwnedValue>> {
    let body = msg.body();
    body.deserialize::<HashMap<String, OwnedValue>>()
        .ok()
        .or_else(|| body.deserialize::<(HashMap<String, OwnedValue>,)>().ok().map(|(m,)| m))
}

fn deserialize_property_value(msg: &zbus::message::Message) -> Option<OwnedValue> {
    let body = msg.body();
    body.deserialize::<OwnedValue>().ok().or_else(|| body.deserialize::<(OwnedValue,)>().ok().map(|(v,)| v))
}

fn val_as_str(v: &OwnedValue) -> Option<String> {
    if let Ok(s) = <&str>::try_from(v) {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    if let Ok(op) = <ObjectPath<'_>>::try_from(&**v) {
        let s = op.as_str().trim();
        if !s.is_empty() {
            return Some(s.to_owned());
        }
    }
    None
}

fn val_as_artist(v: &OwnedValue) -> Option<String> {
    if let Some(s) = val_as_str(v) {
        return Some(s);
    }
    if let Ok(cloned) = v.try_clone()
        && let Ok(list) = Vec::<String>::try_from(cloned)
    {
        let joined: Vec<&str> =
            list.iter().map(String::as_str).map(str::trim).filter(|s| !s.is_empty()).collect();
        if !joined.is_empty() {
            return Some(joined.join(", "));
        }
    }
    None
}

fn val_as_i64(v: &OwnedValue) -> Option<i64> {
    i64::try_from(v)
        .ok()
        .or_else(|| u64::try_from(v).ok().and_then(|u| i64::try_from(u).ok()))
        .or_else(|| i32::try_from(v).ok().map(i64::from))
        .or_else(|| u32::try_from(v).ok().map(i64::from))
        .or_else(|| f64::try_from(v).ok().filter(|f| f.is_finite()).map(|f| f as i64))
}

fn val_as_bool(v: &OwnedValue) -> Option<bool> {
    bool::try_from(v).ok()
}

fn val_as_dict(v: &OwnedValue) -> Option<HashMap<String, OwnedValue>> {
    let cloned = v.try_clone().ok()?;
    HashMap::<String, OwnedValue>::try_from(cloned).ok()
}

pub(crate) fn parse_zbus_player_properties(
    bus_name: &str,
    root_props: Option<&HashMap<String, OwnedValue>>,
    player_props: &HashMap<String, OwnedValue>,
) -> Option<RawMprisPlayer> {
    let short_id = bus_name.strip_prefix("org.mpris.MediaPlayer2.").unwrap_or(bus_name);
    if is_excluded_player(short_id) {
        return None;
    }

    let metadata = player_props.get("Metadata").and_then(val_as_dict)?;
    let raw_title = metadata.get("xesam:title").and_then(val_as_str)?;
    let status = player_props.get("PlaybackStatus").and_then(val_as_str).unwrap_or_default();
    let artist = metadata.get("xesam:artist").and_then(val_as_artist);
    let album = metadata.get("xesam:album").and_then(val_as_str);
    let art_url = metadata.get("mpris:artUrl").and_then(val_as_str);
    let duration_us = metadata.get("mpris:length").and_then(val_as_i64).filter(|&v| v > 0);
    let position_us = player_props.get("Position").and_then(val_as_i64).filter(|&v| v >= 0);

    let duration = duration_us.map(|us| (us as u64) / 1000).filter(|&ms| ms > 0);
    let position = position_us.map(|us| {
        let ms = (us as u64) / 1000;
        duration.map_or(ms, |d| ms.min(d))
    });

    let identity = root_props.and_then(|r| {
        r.get("Identity").and_then(val_as_str).or_else(|| r.get("DesktopEntry").and_then(val_as_str))
    });
    let mut app = identity.unwrap_or_else(|| readable_player_app(short_id));
    let mut title = raw_title;
    if (says_video(short_id) || says_video(&app))
        && let Some((clean, site)) = title.rsplit_once(" on ")
    {
        let site = site.trim();
        let clean = clean.trim();
        if !site.is_empty() && !clean.is_empty() && site.len() <= 28 {
            app = site.to_owned();
            title = clean.to_owned();
        }
    }

    let mut actions = Vec::new();
    if player_props.get("CanPlay").and_then(val_as_bool).unwrap_or(true) {
        actions.push("play".to_owned());
    }
    if player_props.get("CanPause").and_then(val_as_bool).unwrap_or(true) {
        actions.push("pause".to_owned());
    }
    if player_props.get("CanGoNext").and_then(val_as_bool).unwrap_or(true) {
        actions.push("next".to_owned());
    }
    if player_props.get("CanGoPrevious").and_then(val_as_bool).unwrap_or(true) {
        actions.push("previous".to_owned());
    }
    if player_props.get("CanSeek").and_then(val_as_bool).unwrap_or(duration.is_some()) {
        actions.push("seek".to_owned());
    }

    Some(RawMprisPlayer {
        id: short_id.to_owned(),
        app,
        title,
        artist,
        album,
        playing: status.eq_ignore_ascii_case("Playing"),
        duration,
        position,
        actions,
        art_url,
    })
}

fn list_mpris_buses(conn: &zbus::blocking::Connection) -> Option<Vec<String>> {
    let reply = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "ListNames",
            &(),
        )
        .ok()?;
    let all_names = deserialize_string_list(&reply)?;
    let mut buses = Vec::new();
    for name in all_names {
        let trimmed = name.trim();
        if let Some(suffix) = trimmed.strip_prefix("org.mpris.MediaPlayer2.")
            && !is_excluded_player(suffix)
            && !buses.iter().any(|existing| existing == trimmed)
        {
            buses.push(trimmed.to_owned());
        }
    }
    Some(buses)
}

fn query_players() -> Vec<RawMprisPlayer> {
    let Some((conn, buses)) = players_on_bus() else { return Vec::new() };
    buses.iter().filter_map(|bus| read_player(&conn, bus)).collect()
}

fn read_player(conn: &zbus::blocking::Connection, bus: &str) -> Option<RawMprisPlayer> {
    let all = |interface: &str| {
        conn.call_method(
            Some(bus),
            "/org/mpris/MediaPlayer2",
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &(interface,),
        )
        .ok()
        .and_then(|msg| deserialize_properties_map(&msg))
    };
    // One that doesn't answer this isn't asked, and waited for, again.
    let player_props = all("org.mpris.MediaPlayer2.Player")?;
    let root_props = all("org.mpris.MediaPlayer2");
    parse_zbus_player_properties(bus, root_props.as_ref(), &player_props)
}

fn is_excluded_player(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower == "nectarlink"
        || lower == "playerctld"
        || lower.starts_with("nectarlink.")
        || lower.ends_with(".nectarlink")
        || lower.ends_with(".playerctld")
}

fn readable_player_app(id: &str) -> String {
    let stripped = id.strip_prefix("org.mpris.MediaPlayer2.").unwrap_or(id);
    let base = stripped.split('.').next().unwrap_or(stripped).trim();
    match base.to_ascii_lowercase().as_str() {
        "" => "Media".to_owned(),
        "spotify" | "spotifymusic" => "Spotify".to_owned(),
        "vlc" => "VLC".to_owned(),
        "firefox" => "Firefox".to_owned(),
        "chromium" => "Chromium".to_owned(),
        "chrome" | "google-chrome" => "Chrome".to_owned(),
        "brave" => "Brave".to_owned(),
        "msedge" | "edge" => "Edge".to_owned(),
        "mpv" => "mpv".to_owned(),
        "rhythmbox" => "Rhythmbox".to_owned(),
        "amberol" => "Amberol".to_owned(),
        "elisa" => "Elisa".to_owned(),
        "audacious" => "Audacious".to_owned(),
        "clementine" => "Clementine".to_owned(),
        "strawberry" => "Strawberry".to_owned(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => "Media".to_owned(),
            }
        }
    }
}

fn mpris_bus_name(player: &str) -> String {
    let trimmed = player.trim();
    if trimmed.starts_with("org.mpris.MediaPlayer2.") {
        trimmed.to_owned()
    } else {
        format!("org.mpris.MediaPlayer2.{trimmed}")
    }
}

/// Computes the relative MPRIS2 `Seek(Offset: x)` delta in microseconds from a
/// target position (`target_us`) and current position (`current_us`).
pub(crate) fn compute_seek_offset_us(target_us: i64, current_us: i64) -> i64 {
    target_us.saturating_sub(current_us)
}

/// The bus name of `player` (the first one for an empty name) among `buses`.
fn target_bus(buses: Vec<String>, player: &str) -> Option<String> {
    let trimmed = player.trim();
    if trimmed.is_empty() {
        return buses.into_iter().next();
    }
    let exact = mpris_bus_name(trimmed);
    if buses.iter().any(|b| b == &exact) {
        return Some(exact);
    }
    let prefix = format!("{exact}.");
    if let Some(found) = buses.into_iter().find(|b| b.starts_with(&prefix)) {
        return Some(found);
    }
    Some(exact)
}

fn zbus_player_command(
    conn: &zbus::blocking::Connection,
    bus_name: &str,
    action: MediaAction,
    position: Option<u64>,
) -> bool {
    match action {
        MediaAction::Play => conn
            .call_method(
                Some(bus_name),
                "/org/mpris/MediaPlayer2",
                Some("org.mpris.MediaPlayer2.Player"),
                "Play",
                &(),
            )
            .is_ok(),
        MediaAction::Pause => conn
            .call_method(
                Some(bus_name),
                "/org/mpris/MediaPlayer2",
                Some("org.mpris.MediaPlayer2.Player"),
                "Pause",
                &(),
            )
            .is_ok(),
        MediaAction::Next => conn
            .call_method(
                Some(bus_name),
                "/org/mpris/MediaPlayer2",
                Some("org.mpris.MediaPlayer2.Player"),
                "Next",
                &(),
            )
            .is_ok(),
        MediaAction::Previous => conn
            .call_method(
                Some(bus_name),
                "/org/mpris/MediaPlayer2",
                Some("org.mpris.MediaPlayer2.Player"),
                "Previous",
                &(),
            )
            .is_ok(),
        MediaAction::Seek => {
            let pos_us = i64::try_from(position.unwrap_or(0)).unwrap_or(0).saturating_mul(1000);
            if let Ok(meta_msg) = conn.call_method(
                Some(bus_name),
                "/org/mpris/MediaPlayer2",
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &("org.mpris.MediaPlayer2.Player", "Metadata"),
            ) && let Some(meta_val) = deserialize_property_value(&meta_msg)
                && let Some(meta_dict) = val_as_dict(&meta_val)
                && let Some(track_id_str) = meta_dict.get("mpris:trackid").and_then(val_as_str)
                && let Ok(track_id) = ObjectPath::try_from(track_id_str.as_str())
                && conn
                    .call_method(
                        Some(bus_name),
                        "/org/mpris/MediaPlayer2",
                        Some("org.mpris.MediaPlayer2.Player"),
                        "SetPosition",
                        &(track_id, pos_us),
                    )
                    .is_ok()
            {
                return true;
            }

            let cur_us = conn
                .call_method(
                    Some(bus_name),
                    "/org/mpris/MediaPlayer2",
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &("org.mpris.MediaPlayer2.Player", "Position"),
                )
                .ok()
                .and_then(|msg| deserialize_property_value(&msg))
                .and_then(|v| val_as_i64(&v))
                .unwrap_or(0);
            let offset_us = compute_seek_offset_us(pos_us, cur_us);
            conn.call_method(
                Some(bus_name),
                "/org/mpris/MediaPlayer2",
                Some("org.mpris.MediaPlayer2.Player"),
                "Seek",
                &(offset_us,),
            )
            .is_ok()
        }
    }
}

pub fn command(player: &str, action: MediaAction, position: Option<u64>) -> Result<(), MediaError> {
    let trimmed = player.trim();
    if trimmed.starts_with('-') || trimmed.chars().any(char::is_control) {
        return Err(MediaError::Failed("invalid player identifier".into()));
    }

    super::non_tokio(|| {
        let (conn, buses) =
            players_on_bus().ok_or_else(|| MediaError::Failed("the session bus didn't answer".into()))?;
        let bus = target_bus(buses, trimmed).ok_or(MediaError::NotFound)?;
        if zbus_player_command(&conn, &bus, action, position) {
            Ok(())
        } else {
            Err(MediaError::Failed(format!("{bus} didn't take {action:?}")))
        }
    })
}

pub fn pause_for_call_now() {
    pause_playing(true, false);
}

pub fn pause_for_automation_now(discard_notification_pause: bool) {
    pause_playing(false, discard_notification_pause);
}

fn pause_playing(remember: bool, discard_previous: bool) {
    let _serial = CALL_MEDIA.lock().unwrap_or_else(|e| e.into_inner());
    if discard_previous {
        PAUSED_FOR_CALL.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
    let paused = super::non_tokio(|| {
        let Some((conn, buses)) = players_on_bus() else { return Vec::new() };
        let mut paused = Vec::new();
        for bus in buses {
            let is_playing = conn
                .call_method(
                    Some(bus.as_str()),
                    "/org/mpris/MediaPlayer2",
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &("org.mpris.MediaPlayer2.Player", "PlaybackStatus"),
                )
                .ok()
                .and_then(|msg| deserialize_property_value(&msg))
                .and_then(|v| val_as_str(&v))
                .is_some_and(|s| s.eq_ignore_ascii_case("Playing"));
            if is_playing && zbus_player_command(&conn, &bus, MediaAction::Pause, None) {
                paused.push(bus.strip_prefix(PLAYER_PREFIX).unwrap_or(&bus).to_owned());
            }
        }
        paused
    });

    if remember
        && !paused.is_empty()
        && let Ok(mut guard) = PAUSED_FOR_CALL.lock()
    {
        *guard = Some(PausedForCall { players: paused, paused_at: Instant::now() });
    }
}

pub const CAN_OPEN_APP: bool = false;

pub fn open_app(_player: &str, _title: &str) -> bool {
    false
}

/// Whether a player plays now, asked again: MPRIS players say when they
/// change, so Play or pause goes by what was last seen.
pub fn is_playing(_player: &str) -> Option<bool> {
    None
}

/// The players that play now, asked again: as for [`is_playing`], what was
/// last seen is used.
pub fn playing_now() -> Option<Vec<String>> {
    None
}

pub fn resume_after_call_now() {
    let _serial = CALL_MEDIA.lock().unwrap_or_else(|e| e.into_inner());
    let players = PAUSED_FOR_CALL
        .lock()
        .ok()
        .and_then(|mut g| g.as_mut().map(|p| p.take_valid(Instant::now())))
        .unwrap_or_default();
    if players.is_empty() {
        return;
    }
    super::non_tokio(|| {
        let Some((conn, _)) = players_on_bus() else { return };
        for player in players {
            zbus_player_command(&conn, &mpris_bus_name(&player), MediaAction::Play, None);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::test_bus::TestBus;

    struct FakePlayer;

    #[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
    impl FakePlayer {
        #[zbus(property)]
        fn playback_status(&self) -> String {
            "Playing".to_owned()
        }

        #[zbus(property)]
        fn metadata(&self) -> HashMap<String, OwnedValue> {
            let title = zbus::zvariant::Value::from("Song");
            HashMap::from([("xesam:title".to_owned(), OwnedValue::try_from(title).unwrap())])
        }
    }

    /// A player that is on the bus and never answers.
    struct HungPlayer;

    #[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
    impl HungPlayer {
        #[zbus(property)]
        async fn playback_status(&self) -> String {
            std::future::pending().await
        }
    }

    #[test]
    fn a_player_that_hangs_doesnt_hold_up_the_others() {
        let Some(bus) = TestBus::start() else { return };
        let path = "/org/mpris/MediaPlayer2";
        let hung = format!("{PLAYER_PREFIX}hung");
        let fine = format!("{PLAYER_PREFIX}fine");
        let _hung =
            bus.connect().name(hung.clone()).unwrap().serve_at(path, HungPlayer).unwrap().build().unwrap();
        let _fine =
            bus.connect().name(fine.clone()).unwrap().serve_at(path, FakePlayer).unwrap().build().unwrap();
        let conn = bus.connect().method_timeout(Duration::from_millis(300)).build().unwrap();
        let mut buses = list_mpris_buses(&conn).unwrap();
        buses.sort();
        assert_eq!(buses, [fine, hung]);
        let started = Instant::now();
        let players: Vec<_> = buses.iter().filter_map(|b| read_player(&conn, b)).collect();
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(players.len(), 1);
        assert_eq!((players[0].id.as_str(), players[0].playing), ("fine", true));
    }

    #[test]
    fn a_command_goes_to_the_named_player_or_the_first() {
        let buses = || vec![format!("{PLAYER_PREFIX}vlc.instance42"), format!("{PLAYER_PREFIX}spotify")];
        assert_eq!(target_bus(buses(), "spotify").unwrap(), format!("{PLAYER_PREFIX}spotify"));
        assert_eq!(target_bus(buses(), "vlc").unwrap(), format!("{PLAYER_PREFIX}vlc.instance42"));
        assert_eq!(target_bus(buses(), "").unwrap(), format!("{PLAYER_PREFIX}vlc.instance42"));
        assert_eq!(target_bus(Vec::new(), ""), None);
    }

    #[test]
    fn skips_oversized_covers_before_decoding() {
        let cover = tempfile::NamedTempFile::new().unwrap();
        cover.as_file().set_len(32 * 1024 * 1024 + 1).unwrap();
        assert!(load_art_from_url(&format!("file://{}", cover.path().display())).is_none());
    }

    #[test]
    fn a_cover_inside_its_address_is_read_and_a_late_file_is_found() {
        let png = b"\x89PNG small";
        let url = format!("data:image/png;base64,{}", data_encoding::BASE64.encode(png));
        assert_eq!(load_art_from_url(&url).unwrap().1, png);
        assert!(load_art_from_url("data:text/plain;base64,aGk=").is_none());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cover.png");
        let url = format!("file://{}", path.display());
        let mut cache = ArtCache::default();
        assert!(cache.resolve(Some(&url)).is_none());
        fs::write(&path, png).unwrap();
        assert_eq!(cache.resolve(Some(&url)).unwrap().1, png);
    }

    #[test]
    fn players_are_looked_at_as_before_while_a_phone_is_connected() {
        assert_eq!(refresh_after(true, true, false), ACTIVE_REFRESH_INTERVAL);
        assert_eq!(refresh_after(false, true, true), IDLE_REFRESH_INTERVAL);
        assert_eq!(refresh_after(false, false, true), IDLE_REFRESH_INTERVAL);
        assert_eq!(refresh_after(false, true, false), OFFLINE_IDLE_REFRESH_INTERVAL);
        assert_eq!(refresh_after(false, false, false), OFFLINE_EMPTY_REFRESH_INTERVAL);
    }

    fn sample_player(id: &str, playing: bool, position: Option<u64>) -> MediaPlayer {
        MediaPlayer {
            id: id.to_owned(),
            app: "Spotify".to_owned(),
            title: Some("Track 1".to_owned()),
            artist: Some("Artist".to_owned()),
            album: Some("Album".to_owned()),
            playing,
            duration: Some(200_000),
            position,
            actions: vec!["play".to_owned(), "pause".to_owned(), "seek".to_owned()],
            art_key: None,
            art: None,
        }
    }

    #[test]
    fn players_meaningfully_changed_ignores_linear_progress_and_detects_seeks() {
        let old = vec![sample_player("spotify", true, Some(10_000))];
        // 2 seconds later, position is 12_100 ms (within 1500 ms of expected 12_000 ms)
        let normal_tick = vec![sample_player("spotify", true, Some(12_100))];
        assert!(!players_meaningfully_changed(&old, &normal_tick, Duration::from_secs(2)));

        // User seeked forward to 45_000 ms
        let seeked = vec![sample_player("spotify", true, Some(45_000))];
        assert!(players_meaningfully_changed(&old, &seeked, Duration::from_secs(2)));

        // Playback paused
        let paused = vec![sample_player("spotify", false, Some(12_000))];
        assert!(players_meaningfully_changed(&old, &paused, Duration::from_secs(2)));
    }

    #[test]
    fn resolves_art_file_url_with_percent_encoding() {
        assert_eq!(
            resolve_art_file_url("file:///path/with%20spaces/cover%231.png"),
            Some(PathBuf::from("/path/with spaces/cover#1.png"))
        );
        assert!(resolve_art_file_url("https://example.com/cover.jpg").is_none());
        assert!(resolve_art_file_url("").is_none());
    }

    #[test]
    fn only_an_https_cover_address_is_kept() {
        let player = |art_url: Option<&str>| RawMprisPlayer {
            id: "spotify".into(),
            app: "Spotify".into(),
            title: "Song".into(),
            artist: None,
            album: None,
            playing: true,
            duration: None,
            position: None,
            actions: Vec::new(),
            art_url: art_url.map(str::to_owned),
        };
        let url = "https://i.scdn.co/image/ab67";
        assert_eq!(https_cover(&player(Some(url))), Some(("spotify".into(), "Song".into(), url.into())));
        let long = format!("https://example.org/{}", "a".repeat(COVER_URL_MAX));
        for other in [None, Some("file:///tmp/a.jpg"), Some("data:image/png;base64,AA"), Some(long.as_str())]
        {
            assert_eq!(https_cover(&player(other)), None);
        }
    }

    #[test]
    fn paused_for_call_expires_after_ttl() {
        let start = Instant::now();
        let mut state = PausedForCall { players: vec!["spotify".to_string()], paused_at: start };
        let expired = state.take_valid(start + CALL_PAUSE_TTL + Duration::from_secs(1));
        assert!(expired.is_empty());
    }

    #[test]
    fn parses_zbus_getall_player_properties_and_seek_offset() {
        use zbus::zvariant::Value;

        let mut meta: HashMap<&str, Value<'_>> = HashMap::new();
        meta.insert("xesam:title", Value::from("Instant Crush"));
        meta.insert("xesam:artist", Value::from(vec!["Daft Punk", "Julian Casablancas"]));
        meta.insert("xesam:album", Value::from("Random Access Memories"));
        meta.insert("mpris:length", Value::from(337_000_000_i64));
        meta.insert("mpris:artUrl", Value::from("file:///tmp/ram.jpg"));

        let mut player_props: HashMap<String, OwnedValue> = HashMap::new();
        player_props
            .insert("PlaybackStatus".to_owned(), OwnedValue::try_from(Value::from("Playing")).unwrap());
        player_props
            .insert("Position".to_owned(), OwnedValue::try_from(Value::from(45_000_000_i64)).unwrap());
        player_props.insert("Metadata".to_owned(), OwnedValue::try_from(Value::from(meta)).unwrap());
        player_props.insert("CanPlay".to_owned(), OwnedValue::try_from(Value::from(true)).unwrap());
        player_props.insert("CanPause".to_owned(), OwnedValue::try_from(Value::from(true)).unwrap());
        player_props.insert("CanSeek".to_owned(), OwnedValue::try_from(Value::from(true)).unwrap());

        let parsed =
            parse_zbus_player_properties("org.mpris.MediaPlayer2.spotify", None, &player_props).unwrap();
        assert_eq!(parsed.id, "spotify");
        assert_eq!(parsed.app, "Spotify");
        assert_eq!(parsed.title, "Instant Crush");
        assert_eq!(parsed.artist.as_deref(), Some("Daft Punk, Julian Casablancas"));
        assert_eq!(parsed.album.as_deref(), Some("Random Access Memories"));
        assert!(parsed.playing);
        assert_eq!(parsed.duration, Some(337_000));
        assert_eq!(parsed.position, Some(45_000));
        assert_eq!(parsed.art_url.as_deref(), Some("file:///tmp/ram.jpg"));

        assert_eq!(compute_seek_offset_us(60_000_000, 45_000_000), 15_000_000);
        assert_eq!(compute_seek_offset_us(10_000_000, 45_000_000), -35_000_000);
    }

    #[test]
    fn paused_for_call_returns_players_within_ttl() {
        let start = Instant::now();
        let mut state =
            PausedForCall { players: vec!["spotify".to_string(), "vlc".to_string()], paused_at: start };
        let valid = state.take_valid(start + Duration::from_secs(10));
        assert_eq!(valid, vec!["spotify".to_string(), "vlc".to_string()]);
        assert!(state.take_valid(start + Duration::from_secs(11)).is_empty());
    }
}
