// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What's playing as the user's Discord status (#925), off by default.
//!
//! It talks to the Discord app on this PC through Discord's local Rich
//! Presence IPC: a named pipe on Windows (`\\.\pipe\discord-ipc-N`), a Unix
//! socket elsewhere (`discord-ipc-N` in `$XDG_RUNTIME_DIR`, `$TMPDIR` or
//! `/tmp`). What's shown leaves the PC only through Discord's own client.
//! NectarLink makes no network call of its own here, except to find the
//! song's cover once the user turns that on ([`covers`]).
//!
//! The protocol is small: every frame is a little-endian `u32` opcode, a
//! little-endian `u32` length and that many bytes of JSON. A handshake
//! (opcode 0) names the Discord application, Discord answers `READY`, and
//! each `SET_ACTIVITY` command (opcode 1) sets or, without an activity,
//! clears the status. Discord clears it too when the pipe closes, so it goes
//! when NectarLink quits.
//!
//! One worker thread owns the pipe, so the UI thread never waits on Discord.
//! The hub wakes it when what's playing changes; while nothing should show it
//! sleeps. While something plays and Discord isn't running it tries again
//! every [`RETRY`], so a Discord started later picks the status up quietly.
//!
//! It shows the player tray actions use (`media::current_player`'s order),
//! only while it plays, and never one from an app hidden on this PC
//! (Settings › Notifications), nor anything while the PC is locked.
//!
//! The picture is the song's cover, or NectarLink's icon, with the player's
//! own icon in its corner ([`players`]).

mod covers;
mod players;
mod song;

use std::{
    collections::BTreeSet,
    io::{self, Read, Write},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, UNIX_EPOCH},
};

use serde_json::{Value, json};

use self::{
    covers::{Covers, Track},
    players::Player,
    song::Song,
};
use crate::{i18n::tr, state::PlayerView};

// The NectarLink application on the Discord developer portal.
pub const DISCORD_APP_ID: &str = "1581099485755473922";

/// The Rich Presence art asset's key for NectarLink's icon, uploaded to the
/// Discord application (developer portal › Rich Presence › Art Assets).
const OWN_IMAGE: &str = "nectarlink";

/// How long after a failed connection to Discord it tries again, while
/// something plays.
const RETRY: Duration = Duration::from_secs(30);
/// The least time between two activity updates: Discord takes 5 every 20
/// seconds, and quick changes in a row fold into one.
const MIN_GAP: Duration = Duration::from_secs(4);
/// While something plays, how often it looks whether the PC was locked or
/// unlocked, where the system doesn't say.
const LOCK_LOOK: Duration = Duration::from_secs(30);
/// After Windows says the session was locked or unlocked, it looks again
/// this much later, in case the session didn't show it yet.
const LOCK_FOLLOW_UP: Duration = Duration::from_secs(3);
/// How long a look at the lock holds: media updates can come every second,
/// and finding out can take a moment (a D-Bus call on Linux).
const LOCK_SEEN_FOR: Duration = Duration::from_secs(2);
/// The longest Discord may take to answer a frame.
const ANSWER_WAIT: Duration = Duration::from_secs(5);
/// The largest frame it reads; Discord's answers are a few hundred bytes.
const MAX_FRAME: usize = 64 * 1024;
/// Discord's limits for an activity's text fields, in UTF-16 units.
const TEXT_MIN: usize = 2;
const TEXT_MAX: usize = 128;

/// The frame opcodes.
const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

/// The switch in Settings, and whether the worker runs.
static ENABLED: AtomicBool = AtomicBool::new(false);
/// The switch for the song's cover. It does nothing while the status is off.
static COVERS: AtomicBool = AtomicBool::new(false);
/// Windows said the session was locked or unlocked.
static LOCK_CHANGED: AtomicBool = AtomicBool::new(false);
/// Wakes the worker.
static WAKE: OnceLock<mpsc::Sender<()>> = OnceLock::new();

/// Whether the app has a Discord application to show the status as. Without
/// one the switch stays out of Settings.
pub fn available() -> bool {
    !DISCORD_APP_ID.trim().is_empty()
}

/// Turns the Discord status on or off; it follows at once. Any thread.
pub fn set_enabled(on: bool) {
    let on = on && available();
    let was = ENABLED.swap(on, Ordering::AcqRel);
    if on {
        start();
    }
    if was != on {
        wake();
    }
}

/// Turns the song's cover on or off; it follows at once. Any thread.
pub fn set_covers_enabled(on: bool) {
    if COVERS.swap(on, Ordering::AcqRel) != on {
        wake();
    }
}

/// Windows reported that the session was locked or unlocked.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn session_lock_changed() {
    if ENABLED.load(Ordering::Acquire) {
        LOCK_CHANGED.store(true, Ordering::Release);
        wake();
    }
}

fn wake() {
    if let Some(wake) = WAKE.get() {
        let _ = wake.send(());
    }
}

/// Starts the worker once, and has the hub wake it when what's playing, or
/// which apps are hidden, changes.
fn start() {
    WAKE.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("discord-presence".into()).spawn(move || run(&rx));
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "no Discord status worker");
        }
        if let Some(host) = crate::core_host::try_host() {
            let changes = tx.clone();
            host.hub.subscribe(crate::state::Changes::MEDIA | crate::state::Changes::APPS, move || {
                // Only while on; a send fails once the worker is gone.
                !ENABLED.load(Ordering::Acquire) || changes.send(()).is_ok()
            });
        }
        tx
    });
}

/// What Discord should show now.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Want {
    /// Nothing plays, or not in an app that may show.
    Nothing,
    /// Something plays but the PC is locked: nothing shows, and it looks
    /// again.
    Locked,
    /// The status, without its cover, and what to find that by.
    Show(Activity, Box<Track>),
}

impl Want {
    fn activity(&self) -> Option<&Activity> {
        match self {
            Want::Show(activity, _) => Some(activity),
            _ => None,
        }
    }
}

fn want_now(locked: impl FnOnce() -> bool) -> Want {
    if !ENABLED.load(Ordering::Acquire) {
        return Want::Nothing;
    }
    let Some(host) = crate::core_host::try_host() else { return Want::Nothing };
    let (phones, hidden) = host.hub.read(|s| (s.media.clone(), s.hidden_apps()));
    let locals = crate::media::local_views();
    let Some(view) = pick(&phones, &locals, &hidden) else { return Want::Nothing };
    let Some(activity) = Activity::from_view(view) else { return Want::Nothing };
    if locked() { Want::Locked } else { Want::Show(activity, Box::new(track_of(view))) }
}

/// What to find the cover of what `view` plays by.
fn track_of(view: &PlayerView) -> Track {
    let player = &view.player;
    let title = player.title.as_deref().unwrap_or_default();
    // A phone sends the picture, never its address.
    let own = (view.device == crate::media::LOCAL_DEVICE)
        .then(|| crate::platform::media_sessions::cover_url(&player.id, title))
        .flatten();
    Track {
        song: Song::of(title, player.artist.as_deref(), player.album.as_deref()),
        own_cover: own.and_then(|url| covers::shareable(&url)),
    }
}

/// Puts the cover that's known into `want`, or, with the switch off or
/// nothing to show, has none looked for.
fn add_cover(want: &mut Want, covers: &mut Covers, on: bool) {
    match want {
        _ if !on => covers.clear(),
        Want::Show(activity, track) => activity.cover = covers.of(track),
        Want::Nothing | Want::Locked => covers.stop(),
    }
}

/// The worker: keeps Discord's status in step with [`want_now`].
fn run(wake: &mpsc::Receiver<()>) {
    let mut link: Option<Session<connect::Stream>> = None;
    // What Discord has from us (`None`: nothing, or cleared).
    let mut shown: Option<Activity> = None;
    let mut last_send: Option<Instant> = None;
    // No connection attempt before then.
    let mut next_try: Option<Instant> = None;
    let mut follow_up: Option<Instant> = None;
    // The last look at the lock: when, and whether the PC was locked.
    let mut lock_seen: Option<(Instant, bool)> = None;
    let mut covers = Covers::default();
    loop {
        if LOCK_CHANGED.swap(false, Ordering::AcqRel) {
            follow_up = Some(Instant::now() + LOCK_FOLLOW_UP);
            lock_seen = None;
        }
        let mut want = want_now(|| match lock_seen {
            Some((at, locked)) if at.elapsed() < LOCK_SEEN_FOR => locked,
            _ => {
                let locked = crate::platform::session_locked();
                lock_seen = Some((Instant::now(), locked));
                locked
            }
        });
        let covers_on = COVERS.load(Ordering::Acquire) && ENABLED.load(Ordering::Acquire);
        add_cover(&mut want, &mut covers, covers_on);
        let mut wait: Option<Duration> = None;
        let mut sooner = |d: Duration| wait = Some(wait.map_or(d, |w: Duration| w.min(d)));
        let target = want.activity();
        let differs = match (target, shown.as_ref()) {
            (Some(a), Some(b)) => !a.same_as(b),
            (None, None) => false,
            _ => true,
        };
        if differs {
            let gap = last_send.map(|t| t.elapsed()).filter(|e| *e < MIN_GAP);
            if let Some(elapsed) = gap {
                sooner(MIN_GAP - elapsed);
            } else {
                let mut fresh = false;
                let may_try = next_try.is_none_or(|t| Instant::now() >= t);
                if link.is_none() && target.is_some() && may_try {
                    match connect::open().and_then(|stream| Session::open(stream, DISCORD_APP_ID)) {
                        Ok(session) => {
                            link = Some(session);
                            fresh = true;
                            next_try = None;
                        }
                        Err(e) => {
                            tracing::debug!(error = %e, "Discord isn't there");
                            next_try = Some(Instant::now() + RETRY);
                        }
                    }
                }
                if let Some(session) = link.as_mut() {
                    let via = tr!("DiscordPresence", "via NectarLink");
                    match session.set_activity(target, std::process::id(), &via) {
                        Ok(()) => {
                            shown = target.cloned();
                            last_send = Some(Instant::now());
                        }
                        Err(e) => {
                            tracing::debug!(error = %e, "Discord stopped answering");
                            link = None;
                            shown = None;
                            // A pipe that broke since the last update gets one
                            // more try at once; a new one that fails waits.
                            next_try = fresh.then(|| Instant::now() + RETRY);
                            if !fresh {
                                continue;
                            }
                        }
                    }
                }
                if link.is_none() && target.is_some() {
                    sooner(next_try.map_or(RETRY, |t| t.saturating_duration_since(Instant::now())));
                }
            }
        }
        // The status is out as it can be for now: only then is its cover
        // looked for, and it follows in an update of its own.
        if let Want::Show(activity, track) = &want
            && covers_on
            && activity.cover.is_none()
            && link.is_some()
            && shown.as_ref().is_some_and(|s| activity.same_as(s))
            && let Some(later) = covers.find(track, self::wake)
        {
            sooner(later);
        }
        if !ENABLED.load(Ordering::Acquire) && shown.is_none() && link.is_some() {
            if let Some(session) = link.take() {
                session.close();
            }
            next_try = None;
        }
        if want != Want::Nothing {
            sooner(LOCK_LOOK);
            if let Some(at) = follow_up {
                match at.checked_duration_since(Instant::now()) {
                    Some(left) => sooner(left),
                    None => follow_up = None,
                }
            }
        }
        let woke = match wait {
            Some(wait) => !matches!(wake.recv_timeout(wait), Err(mpsc::RecvTimeoutError::Disconnected)),
            None => wake.recv().is_ok(),
        };
        if !woke {
            return;
        }
        while wake.try_recv().is_ok() {}
    }
}

/// The player to show: the first playing phone player from an app that isn't
/// hidden on this PC, else the first playing player on this PC. A phone's
/// player ID is its app's package name.
fn pick<'a>(
    phones: &'a [PlayerView],
    locals: &'a [PlayerView],
    hidden: &BTreeSet<String>,
) -> Option<&'a PlayerView> {
    phones
        .iter()
        .filter(|p| !hidden.contains(phone_app(&p.player.id)))
        .chain(locals)
        .find(|p| p.player.playing)
}

/// The app of a phone player ID: an app with more than one player sends the
/// others as `package#2`, `package#3`; a package name never has a `#`.
fn phone_app(player_id: &str) -> &str {
    player_id.split('#').next().unwrap_or(player_id)
}

/// What the status shows: "Listening to" the player (the Discord
/// application's name where Discord doesn't take one), then the title, the
/// artist (or the app), and the time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    /// The title.
    pub details: String,
    /// The artist, or the app's name.
    pub state: Option<String>,
    /// When the track started and ends, in Unix milliseconds, when the player
    /// says where it is.
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    /// The player, when it has a name to show.
    pub player: Option<Player>,
    /// The cover's address, once it's known.
    pub cover: Option<String>,
}

impl Activity {
    /// For a player that plays and has a title.
    fn from_view(view: &PlayerView) -> Option<Activity> {
        let player = &view.player;
        if !player.playing {
            return None;
        }
        let text = |value: Option<&str>| value.map(str::trim).filter(|t| !t.is_empty()).map(fit);
        let details = text(player.title.as_deref())?;
        let state = text(player.artist.as_deref()).or_else(|| text(Some(&player.app)));
        let at_ms = view.at.duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as u64);
        let start_ms = match (at_ms, player.position) {
            (Some(at), Some(position)) => at.checked_sub(position),
            _ => None,
        };
        let end_ms = match (start_ms, player.duration, player.position) {
            (Some(start), Some(duration), Some(position)) if duration > position => {
                Some(start.saturating_add(duration))
            }
            _ => None,
        };
        let player = players::player(&player.id, &player.app);
        Some(Activity { details, state, start_ms, end_ms, player, cover: None })
    }

    /// The same status: a player's position report that moved the start by a
    /// second or two doesn't make a new one.
    fn same_as(&self, other: &Activity) -> bool {
        const SLACK_MS: u64 = 2_000;
        let close = |a: Option<u64>, b: Option<u64>| match (a, b) {
            (Some(a), Some(b)) => a.abs_diff(b) <= SLACK_MS,
            (None, None) => true,
            _ => false,
        };
        self.details == other.details
            && self.state == other.state
            && self.player == other.player
            && self.cover == other.cover
            && close(self.start_ms, other.start_ms)
            && close(self.end_ms, other.end_ms)
    }

    /// The activity object Discord takes. `named` puts the player's name
    /// after "Listening to": Discord's docs don't say its local pipe takes
    /// one.
    fn to_json(&self, via: &str, named: bool) -> Value {
        let mut activity = json!({
            // Listening.
            "type": 2,
            "details": self.details,
            "assets": self.pictures(via),
        });
        if named && let Some(player) = &self.player {
            activity["name"] = json!(fit(&player.name));
            // The name is what shows after "Listening to" in a member list.
            activity["status_display_type"] = json!(0);
        }
        if let Some(state) = &self.state {
            activity["state"] = json!(state);
        }
        let mut timestamps = serde_json::Map::new();
        if let Some(start) = self.start_ms {
            timestamps.insert("start".into(), json!(start / 1000));
        }
        if let Some(end) = self.end_ms {
            timestamps.insert("end".into(), json!(end / 1000));
        }
        if !timestamps.is_empty() {
            activity["timestamps"] = Value::Object(timestamps);
        }
        activity
    }

    /// The picture, with "via NectarLink", and the player in its corner.
    fn pictures(&self, via: &str) -> Value {
        let mut pictures = json!({
            "large_image": self.cover.as_deref().unwrap_or(OWN_IMAGE),
            "large_text": fit(via),
        });
        let icon = self.player.as_ref().and_then(|p| p.icon.as_deref());
        // For a player without an icon, NectarLink's: once is enough.
        if icon.is_some() || self.cover.is_some() {
            pictures["small_image"] = json!(icon.unwrap_or(OWN_IMAGE));
            pictures["small_text"] = json!(fit(self.player.as_ref().map_or(via, |p| p.name.as_str())));
        }
        pictures
    }
}

/// `text` within Discord's 2 to 128 UTF-16 units: cut with an ellipsis when
/// longer, padded with a zero-width space when shorter.
fn fit(text: &str) -> String {
    let units = |s: &str| s.encode_utf16().count();
    let mut out = text.to_owned();
    if units(&out) > TEXT_MAX {
        let mut cut = String::new();
        for c in text.chars() {
            if units(&cut) + c.len_utf16() > TEXT_MAX - 1 {
                break;
            }
            cut.push(c);
        }
        out = format!("{}…", cut.trim_end());
    }
    while units(&out) < TEXT_MIN {
        out.push('\u{200B}');
    }
    out
}

/// Writes one frame.
fn write_frame(out: &mut impl Write, op: u32, payload: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(payload).map_err(io::Error::other)?;
    let len = u32::try_from(body.len()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&op.to_le_bytes());
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(&body);
    out.write_all(&frame)?;
    out.flush()
}

/// Reads one frame: its opcode and JSON.
fn read_frame(input: &mut impl Read) -> io::Result<(u32, Value)> {
    let mut header = [0u8; 8];
    input.read_exact(&mut header)?;
    let op = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
    }
    let mut body = vec![0u8; len];
    input.read_exact(&mut body)?;
    let value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
    };
    Ok((op, value))
}

/// Discord closed the connection, with its reason.
fn closed(payload: &Value) -> io::Error {
    let message = payload.get("message").and_then(Value::as_str).unwrap_or("closed");
    io::Error::new(io::ErrorKind::ConnectionAborted, format!("Discord: {message}"))
}

/// A connection to Discord that said `READY`.
struct Session<S: Read + Write> {
    stream: S,
    nonce: u64,
    /// Discord turned a status with the player's name down: it goes without
    /// for as long as the connection lasts.
    nameless: bool,
}

impl<S: Read + Write> Session<S> {
    /// Says hello for `app_id` and waits for `READY`.
    fn open(mut stream: S, app_id: &str) -> io::Result<Self> {
        write_frame(&mut stream, OP_HANDSHAKE, &json!({ "v": 1, "client_id": app_id }))?;
        let mut session = Session { stream, nonce: 0, nameless: false };
        session.answer(|payload| payload.get("evt").and_then(Value::as_str) == Some("READY"))?;
        Ok(session)
    }

    /// Sets the status to `activity`, or clears it.
    fn set_activity(&mut self, activity: Option<&Activity>, pid: u32, via: &str) -> io::Result<()> {
        let named = !self.nameless && activity.is_some_and(|a| a.player.is_some());
        let mut refusal = self.send_activity(activity.map(|a| a.to_json(via, named)), pid)?;
        if named && refusal.is_some() {
            self.nameless = true;
            refusal = self.send_activity(activity.map(|a| a.to_json(via, false)), pid)?;
        }
        if let Some(reason) = refusal {
            // Discord turned the activity down; the pipe still works.
            tracing::debug!(reason, "Discord didn't take the status");
        }
        Ok(())
    }

    /// Sends one `SET_ACTIVITY` and returns Discord's reason if it turns it
    /// down.
    fn send_activity(&mut self, activity: Option<Value>, pid: u32) -> io::Result<Option<String>> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        let mut args = json!({ "pid": pid });
        if let Some(activity) = activity {
            args["activity"] = activity;
        }
        let command = json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce });
        write_frame(&mut self.stream, OP_FRAME, &command)?;
        let answer = self.answer(|payload| payload.get("nonce").and_then(Value::as_str) == Some(&nonce))?;
        let refused = answer.get("evt").and_then(Value::as_str) == Some("ERROR");
        let reason = answer.pointer("/data/message").and_then(Value::as_str).unwrap_or_default();
        Ok(refused.then(|| reason.to_owned()))
    }

    /// Reads frames until the one `wanted` picks, answering pings on the way.
    fn answer(&mut self, wanted: impl Fn(&Value) -> bool) -> io::Result<Value> {
        // Discord answers each command at once; anything else in between is
        // a ping or a stray event.
        for _ in 0..8 {
            let (op, payload) = read_frame(&mut self.stream)?;
            match op {
                OP_FRAME if wanted(&payload) => return Ok(payload),
                OP_FRAME | OP_PONG => {}
                OP_PING => write_frame(&mut self.stream, OP_PONG, &payload)?,
                OP_CLOSE => return Err(closed(&payload)),
                _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "unknown opcode")),
            }
        }
        Err(io::Error::new(io::ErrorKind::InvalidData, "no answer from Discord"))
    }

    /// Says goodbye; Discord clears the status.
    fn close(mut self) {
        let _ = write_frame(&mut self.stream, OP_CLOSE, &json!({}));
    }
}

/// Where Discord's socket may be, in order, from the environment: the
/// runtime and temporary folders, and the Flatpak and Snap Discords' folders
/// in each.
#[cfg_attr(windows, allow(dead_code))]
fn socket_paths(env: impl Fn(&str) -> Option<String>) -> Vec<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    for key in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Some(dir) = env(key).filter(|d| !d.trim().is_empty()) {
            let dir = std::path::PathBuf::from(dir);
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    let tmp = std::path::PathBuf::from("/tmp");
    if !dirs.contains(&tmp) {
        dirs.push(tmp);
    }
    let mut paths = Vec::new();
    for dir in &dirs {
        for place in [dir.clone(), dir.join("app/com.discordapp.Discord"), dir.join("snap.discord")] {
            for n in 0..10 {
                paths.push(place.join(format!("discord-ipc-{n}")));
            }
        }
    }
    paths
}

/// Opening the pipe to the Discord app on this PC.
mod connect {
    use std::io;

    #[cfg(windows)]
    pub use win::Stream;

    #[cfg(unix)]
    pub type Stream = std::os::unix::net::UnixStream;

    /// The first Discord pipe that answers.
    #[cfg(windows)]
    pub fn open() -> io::Result<Stream> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION;
        let mut last = io::Error::from(io::ErrorKind::NotFound);
        for n in 0..10 {
            let name = format!(r"\\.\pipe\discord-ipc-{n}");
            // Whoever made the pipe can see who opened it, and no more.
            let mut options = std::fs::OpenOptions::new();
            options.read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0);
            match options.open(&name) {
                Ok(file) => return Ok(Stream(file)),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Whether `path` is there and belongs to this user: anyone can make one
    /// in `/tmp`, and Discord runs as the user.
    #[cfg(unix)]
    #[allow(unsafe_code)]
    pub(super) fn is_own(path: &std::path::Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: `geteuid` has no preconditions and can't fail.
        let me = unsafe { libc::geteuid() };
        std::fs::metadata(path).is_ok_and(|found| found.uid() == me)
    }

    /// The first Discord socket that answers.
    #[cfg(unix)]
    pub fn open() -> io::Result<Stream> {
        let mut last = io::Error::from(io::ErrorKind::NotFound);
        for path in super::socket_paths(|key| std::env::var(key).ok()) {
            if !is_own(&path) {
                continue;
            }
            match std::os::unix::net::UnixStream::connect(&path) {
                Ok(stream) => {
                    stream.set_read_timeout(Some(super::ANSWER_WAIT))?;
                    stream.set_write_timeout(Some(super::ANSWER_WAIT))?;
                    return Ok(stream);
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    #[cfg(windows)]
    mod win {
        use std::{
            fs::File,
            io::{self, Read, Write},
            time::{Duration, Instant},
        };

        /// The pipe. A read waits for Discord's answer at most
        /// [`super::super::ANSWER_WAIT`]: a plain read on a synchronous pipe
        /// would wait for ever.
        pub struct Stream(pub File);

        impl Read for Stream {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                let deadline = Instant::now() + super::super::ANSWER_WAIT;
                // Only while an answer is due, and briefly.
                while crate::platform::pipe_bytes_waiting(&self.0)? == 0 {
                    if Instant::now() >= deadline {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
                self.0.read(buf)
            }
        }

        impl Write for Stream {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.0.write(buf)
            }

            fn flush(&mut self) -> io::Result<()> {
                self.0.flush()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use nectarlink_core::{DeviceId, MediaPlayer};

    use super::*;

    fn player(id: &str, playing: bool) -> MediaPlayer {
        MediaPlayer {
            id: id.into(),
            app: "Spotify".into(),
            title: Some("Song".into()),
            artist: Some("Artist".into()),
            album: None,
            playing,
            duration: Some(200_000),
            position: Some(50_000),
            actions: Vec::new(),
            art_key: None,
            art: None,
        }
    }

    fn view(device: DeviceId, player: MediaPlayer) -> PlayerView {
        PlayerView { device, player, art: None, at: UNIX_EPOCH + Duration::from_secs(1_000) }
    }

    const PHONE: DeviceId = DeviceId([7; 32]);

    #[test]
    fn a_playing_track_becomes_a_listening_status_with_its_times() {
        let activity = Activity::from_view(&view(PHONE, player("app", true))).expect("shown");
        assert_eq!(activity.details, "Song");
        assert_eq!(activity.state.as_deref(), Some("Artist"));
        // Sampled at 1,000 s, 50 s in, 200 s long.
        assert_eq!(activity.start_ms, Some(950_000));
        assert_eq!(activity.end_ms, Some(1_150_000));
        let json = activity.to_json("via NectarLink", true);
        assert_eq!(json["type"], 2);
        assert_eq!(json["details"], "Song");
        assert_eq!(json["state"], "Artist");
        assert_eq!(json["timestamps"]["start"], 950);
        assert_eq!(json["timestamps"]["end"], 1_150);
        assert_eq!(json["name"], "Spotify");
        assert_eq!(json["status_display_type"], 0);
        assert!(json.get("buttons").is_none());
    }

    #[test]
    fn the_picture_is_the_cover_or_our_icon_with_the_players_in_its_corner() {
        let cover = "https://coverartarchive.org/release-group/x/front-500";
        let known = Activity::from_view(&view(PHONE, player("com.spotify.music", true))).unwrap();
        let assets = known.to_json("via NectarLink", true)["assets"].clone();
        assert_eq!(assets["large_image"], OWN_IMAGE);
        assert_eq!(assets["large_text"], "via NectarLink");
        assert!(assets["small_image"].as_str().unwrap().ends_with("/spotify.png"));
        assert_eq!(assets["small_text"], "Spotify");
        let covered = Activity { cover: Some(cover.into()), ..known.clone() };
        let assets = covered.to_json("via NectarLink", true)["assets"].clone();
        assert_eq!(assets["large_image"], cover);
        assert_eq!(assets["large_text"], "via NectarLink");
        assert_eq!(assets["small_text"], "Spotify");
        assert!(!known.same_as(&covered), "the cover goes out in an update of its own");

        // A player without an icon: ours, once.
        let mut p = player("com.example.tunes", true);
        p.app = "Tunes".into();
        let unknown = Activity::from_view(&view(PHONE, p)).unwrap();
        let json = unknown.to_json("via NectarLink", true);
        assert_eq!(json["name"], "Tunes");
        assert_eq!(json["assets"], json!({ "large_image": OWN_IMAGE, "large_text": "via NectarLink" }));
        let covered = Activity { cover: Some(cover.into()), ..unknown };
        let assets = covered.to_json("via NectarLink", true)["assets"].clone();
        assert_eq!(assets["small_image"], OWN_IMAGE);
        assert_eq!(assets["small_text"], "Tunes");

        // One without a name keeps the Discord application's.
        let mut p = player("F0DC299D809B9700", true);
        p.app = "Browser".into();
        let json = Activity::from_view(&view(PHONE, p)).unwrap().to_json("via NectarLink", true);
        assert!(json.get("name").is_none() && json.get("status_display_type").is_none());
    }

    #[test]
    fn a_cover_is_only_for_a_status_that_shows_with_its_switch_on() {
        let own = "https://i.scdn.co/image/ab67";
        let shows = || {
            let view = view(PHONE, player("app", true));
            let track = Track { own_cover: Some(own.into()), ..track_of(&view) };
            Want::Show(Activity::from_view(&view).unwrap(), Box::new(track))
        };
        let mut covers = Covers::default();
        let mut want = shows();
        add_cover(&mut want, &mut covers, false);
        assert_eq!(want.activity().unwrap().cover, None, "the switch is off");
        add_cover(&mut want, &mut covers, true);
        assert_eq!(want.activity().unwrap().cover.as_deref(), Some(own));
        // Locked, hidden, paused, or the status is off: nothing to add to.
        for nothing in [Want::Locked, Want::Nothing] {
            let mut want = nothing;
            add_cover(&mut want, &mut covers, true);
            assert!(want.activity().is_none());
        }
    }

    #[test]
    fn a_phones_track_is_looked_for_by_its_title_and_artist() {
        let track = track_of(&view(PHONE, player("com.spotify.music", true)));
        assert_eq!(track.own_cover, None);
        let song = track.song.expect("a song");
        assert_eq!((song.title.as_str(), song.artist.as_str(), song.album), ("Song", "Artist", None));
        let mut p = player("com.spotify.music", true);
        p.artist = None;
        assert_eq!(track_of(&view(PHONE, p)).song, None);
    }

    #[test]
    fn without_an_artist_the_app_shows_and_without_a_position_no_time() {
        let mut p = player("app", true);
        p.artist = Some("  ".into());
        p.position = None;
        let activity = Activity::from_view(&view(PHONE, p)).expect("shown");
        assert_eq!(activity.state.as_deref(), Some("Spotify"));
        assert_eq!((activity.start_ms, activity.end_ms), (None, None));
        assert!(activity.to_json("x", true).get("timestamps").is_none());

        // No duration, or a position past it: the start only.
        let mut p = player("app", true);
        p.duration = None;
        let activity = Activity::from_view(&view(PHONE, p)).expect("shown");
        assert_eq!((activity.start_ms, activity.end_ms), (Some(950_000), None));
        let mut p = player("app", true);
        p.duration = Some(10_000);
        assert_eq!(Activity::from_view(&view(PHONE, p)).expect("shown").end_ms, None);
    }

    #[test]
    fn nothing_shows_while_paused_or_without_a_title() {
        assert_eq!(Activity::from_view(&view(PHONE, player("app", false))), None);
        let mut p = player("app", true);
        p.title = Some(" ".into());
        assert_eq!(Activity::from_view(&view(PHONE, p)), None);
        let mut p = player("app", true);
        p.title = None;
        assert_eq!(Activity::from_view(&view(PHONE, p)), None);
    }

    #[test]
    fn hidden_phone_apps_never_show_and_a_playing_pc_player_does_instead() {
        let phones = [view(PHONE, player("com.secret", true)), view(PHONE, player("com.paused", false))];
        let locals = [view(crate::media::LOCAL_DEVICE, player("pc", true))];
        let hidden: BTreeSet<String> = ["com.secret".to_owned()].into();
        assert_eq!(pick(&phones, &locals, &hidden).map(|p| p.player.id.as_str()), Some("pc"));
        assert_eq!(
            pick(&phones, &locals, &BTreeSet::new()).map(|p| p.player.id.as_str()),
            Some("com.secret")
        );
        assert!(pick(&phones, &[], &hidden).is_none(), "the paused one doesn't show");
        assert!(pick(&[], &[], &hidden).is_none());
    }

    #[test]
    fn every_player_of_a_hidden_app_stays_hidden() {
        let phones = [view(PHONE, player("com.secret#2", true)), view(PHONE, player("com.secret#3", true))];
        let hidden: BTreeSet<String> = ["com.secret".to_owned()].into();
        assert!(pick(&phones, &[], &hidden).is_none());
        let other = [view(PHONE, player("com.other#2", true))];
        assert_eq!(pick(&other, &[], &hidden).map(|p| p.player.id.as_str()), Some("com.other#2"));
    }

    #[test]
    fn a_moved_start_of_a_second_is_the_same_status_but_a_new_track_is_not() {
        let a = Activity::from_view(&view(PHONE, player("app", true))).unwrap();
        let mut b = a.clone();
        b.start_ms = b.start_ms.map(|s| s + 1_500);
        b.end_ms = b.end_ms.map(|s| s + 1_500);
        assert!(a.same_as(&b));
        b.start_ms = b.start_ms.map(|s| s + 5_000);
        assert!(!a.same_as(&b), "a seek");
        let mut c = a.clone();
        c.details = "Other".into();
        assert!(!a.same_as(&c));
        let mut d = a.clone();
        d.end_ms = None;
        assert!(!a.same_as(&d));
    }

    #[test]
    fn text_fits_discords_limits() {
        assert_eq!(fit("Song"), "Song");
        assert_eq!(fit("A"), "A\u{200B}");
        let long = "x".repeat(300);
        let cut = fit(&long);
        assert_eq!(cut.encode_utf16().count(), TEXT_MAX);
        assert!(cut.ends_with('…'));
        // Astral characters are two UTF-16 units each and never split.
        let emoji = "🎵".repeat(100);
        let cut = fit(&emoji);
        assert!(cut.encode_utf16().count() <= TEXT_MAX);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn frames_are_opcode_length_and_json() {
        let mut out = Vec::new();
        write_frame(&mut out, OP_FRAME, &json!({ "a": 1 })).unwrap();
        assert_eq!(&out[..4], &1u32.to_le_bytes());
        assert_eq!(&out[4..8], &7u32.to_le_bytes());
        assert_eq!(&out[8..], br#"{"a":1}"#);
        let (op, value) = read_frame(&mut Cursor::new(out)).unwrap();
        assert_eq!((op, value), (OP_FRAME, json!({ "a": 1 })));
    }

    #[test]
    fn bad_frames_are_refused() {
        let mut huge = Vec::new();
        huge.extend_from_slice(&1u32.to_le_bytes());
        huge.extend_from_slice(&(MAX_FRAME as u32 + 1).to_le_bytes());
        assert_eq!(read_frame(&mut Cursor::new(huge)).unwrap_err().kind(), io::ErrorKind::InvalidData);
        let mut short = Vec::new();
        short.extend_from_slice(&1u32.to_le_bytes());
        short.extend_from_slice(&10u32.to_le_bytes());
        short.extend_from_slice(b"{}");
        assert_eq!(read_frame(&mut Cursor::new(short)).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        let mut garbage = Vec::new();
        garbage.extend_from_slice(&1u32.to_le_bytes());
        garbage.extend_from_slice(&3u32.to_le_bytes());
        garbage.extend_from_slice(b"{x}");
        assert_eq!(read_frame(&mut Cursor::new(garbage)).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    /// Discord's side of a pipe: what it will say, and what it was told.
    struct FakeDiscord {
        says: Cursor<Vec<u8>>,
        told: Vec<u8>,
    }

    impl FakeDiscord {
        fn saying(frames: &[(u32, Value)]) -> Self {
            let mut says = Vec::new();
            for (op, payload) in frames {
                write_frame(&mut says, *op, payload).unwrap();
            }
            FakeDiscord { says: Cursor::new(says), told: Vec::new() }
        }

        fn told(&self) -> Vec<(u32, Value)> {
            let mut input = Cursor::new(self.told.clone());
            let mut frames = Vec::new();
            while (input.position() as usize) < self.told.len() {
                frames.push(read_frame(&mut input).unwrap());
            }
            frames
        }
    }

    impl Read for FakeDiscord {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.says.read(buf)
        }
    }

    impl Write for FakeDiscord {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.told.write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_session_shakes_hands_sets_and_clears_the_status() {
        let discord = FakeDiscord::saying(&[
            (OP_FRAME, json!({ "cmd": "DISPATCH", "evt": "READY", "data": {} })),
            (OP_PING, json!({ "n": 1 })),
            (OP_FRAME, json!({ "cmd": "SET_ACTIVITY", "nonce": "1", "data": {} })),
            (
                OP_FRAME,
                json!({ "cmd": "SET_ACTIVITY", "nonce": "2", "evt": "ERROR", "data": { "message": "x" } }),
            ),
        ]);
        let mut session = Session::open(discord, "123").unwrap();
        let activity = Activity::from_view(&view(PHONE, player("app", true))).unwrap();
        session.set_activity(Some(&activity), 42, "via NectarLink").unwrap();
        session.set_activity(None, 42, "via NectarLink").unwrap();
        let told = session.stream.told();
        assert_eq!(told[0], (OP_HANDSHAKE, json!({ "v": 1, "client_id": "123" })));
        assert_eq!(told[1].0, OP_FRAME);
        assert_eq!(told[1].1["cmd"], "SET_ACTIVITY");
        assert_eq!(told[1].1["nonce"], "1");
        assert_eq!(told[1].1["args"]["pid"], 42);
        assert_eq!(told[1].1["args"]["activity"]["details"], "Song");
        assert_eq!(told[2], (OP_PONG, json!({ "n": 1 })), "the ping is answered");
        assert_eq!(told[3].1["nonce"], "2");
        assert!(told[3].1["args"].get("activity").is_none(), "clearing sends no activity");
        assert_eq!(told.len(), 4);
    }

    #[test]
    fn a_status_turned_down_goes_once_more_without_the_players_name() {
        let ok = |nonce: &str| (OP_FRAME, json!({ "cmd": "SET_ACTIVITY", "nonce": nonce, "data": {} }));
        let refused = |nonce: &str| {
            let data = json!({ "code": 4000, "message": "child \"activity\" fails" });
            (OP_FRAME, json!({ "cmd": "SET_ACTIVITY", "nonce": nonce, "evt": "ERROR", "data": data }))
        };
        let ready = (OP_FRAME, json!({ "cmd": "DISPATCH", "evt": "READY", "data": {} }));
        let activity = Activity::from_view(&view(PHONE, player("app", true))).unwrap();
        let named = |told: &(u32, Value)| told.1["args"]["activity"].get("name").is_some();

        let discord = FakeDiscord::saying(&[ready.clone(), refused("1"), ok("2"), ok("3")]);
        let mut session = Session::open(discord, "123").unwrap();
        session.set_activity(Some(&activity), 42, "via").unwrap();
        session.set_activity(Some(&activity), 42, "via").unwrap();
        let told = session.stream.told();
        assert_eq!(told.len(), 4);
        assert!(named(&told[1]) && !named(&told[2]), "tried once more without it");
        assert_eq!(told[2].1["args"]["activity"]["details"], "Song");
        assert!(!named(&told[3]), "and not again on this connection");

        // Turned down both times: that's all.
        let discord = FakeDiscord::saying(&[ready.clone(), refused("1"), refused("2"), refused("3")]);
        let mut session = Session::open(discord, "123").unwrap();
        session.set_activity(Some(&activity), 42, "via").unwrap();
        assert_eq!(session.stream.told().len(), 3);
        session.set_activity(Some(&activity), 42, "via").unwrap();
        assert_eq!(session.stream.told().len(), 4);

        // Taken: it keeps the name.
        let discord = FakeDiscord::saying(&[ready, ok("1"), ok("2")]);
        let mut session = Session::open(discord, "123").unwrap();
        session.set_activity(Some(&activity), 42, "via").unwrap();
        session.set_activity(Some(&activity), 42, "via").unwrap();
        assert!(session.stream.told()[1..].iter().all(named));
    }

    #[test]
    fn a_refused_handshake_or_a_closed_pipe_is_an_error() {
        let discord =
            FakeDiscord::saying(&[(OP_CLOSE, json!({ "code": 4000, "message": "Invalid Client ID" }))]);
        let error = Session::open(discord, "bad").err().expect("refused");
        assert_eq!(error.kind(), io::ErrorKind::ConnectionAborted);
        assert!(error.to_string().contains("Invalid Client ID"));
        let discord = FakeDiscord::saying(&[]);
        assert!(Session::open(discord, "123").is_err(), "nothing answered");
    }

    #[test]
    fn sockets_are_looked_for_in_the_runtime_and_temporary_folders() {
        let paths = socket_paths(|key| match key {
            "XDG_RUNTIME_DIR" => Some("/run/user/1000".into()),
            "TMPDIR" => Some("/tmp".into()),
            _ => None,
        });
        let path = |dir: &str, name: &str| std::path::Path::new(dir).join(name);
        assert_eq!(paths[0], path("/run/user/1000", "discord-ipc-0"));
        assert!(paths.contains(&path("/run/user/1000/app/com.discordapp.Discord", "discord-ipc-0")));
        assert!(paths.contains(&path("/tmp/snap.discord", "discord-ipc-3")));
        assert!(paths.contains(&path("/tmp", "discord-ipc-9")));
        // Two folders, three places in each, ten sockets in each place.
        assert_eq!(paths.len(), 2 * 3 * 10);
    }

    #[test]
    fn without_an_application_id_the_switch_stays_away() {
        assert_eq!(available(), !DISCORD_APP_ID.trim().is_empty());
        if !available() {
            set_enabled(true);
            assert!(!ENABLED.load(Ordering::Acquire));
        }
    }
}
