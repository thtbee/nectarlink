// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The release channels' feeds: one small JSON file per channel, which the
//! release and nightly workflows publish on the repository's `channels`
//! branch and copy to the project's own address (`own_place.rs`).
//!
//! A feed only ever points at this project's release downloads on GitHub, and
//! lists each file's SHA-256, which the updaters check before installing.
//! The apps read it signed, from `<channel>.sig.json`, and only once its
//! Ed25519 and ML-DSA-65 signatures hold against the keys built into the app
//! (`nectarlink-feed-signature`): whoever changes the feed without the key
//! changes nothing. The plain `<channel>.json` beside it is for 0.1.6 and
//! older.
//!
//! A feed also says when it was signed (`seq`, `signed_at`; see
//! [`signature::Stamp`]). The app remembers the highest `seq` it took for
//! each channel and refuses a lower one, so whoever serves the feed can't
//! hand out an older signed one again: the last one taken still stands then.
//! A feed signed longer ago than the channel's limit reads as "no update
//! known". Feeds signed before these
//! existed have neither and are read as before.
//!
//! The project's own address is asked first. GitHub is asked when that gives
//! nothing usable (it can't be reached, answers with an error, or with
//! something that isn't a feed, isn't signed or isn't news), and also:
//!
//! - when somebody waits for the answer or a device told of a new version
//!   ([`Again::both`]), and by the update task: a new version is at GitHub some
//!   minutes earlier, and a copy GitHub's servers keep may be minutes old;
//! - once a day, so a copy at our address that isn't renewed any more never
//!   keeps an update from anyone.
//!
//! Of two feeds the one signed last counts. Both are held to the same rules:
//! the signatures decide, never the address. GitHub's is a conditional GET,
//! which costs next to nothing while nothing changed.
//!
//! The PC app also leaves the signed feed beside the installer it downloaded
//! ([`signed_with`]). The update task reads that one ([`read_left`]) when it
//! reaches neither place.
//!
//! ```json
//! { "schema": 1, "channel": "nightly", "version": "0.1.5-nightly.7",
//!   "name": "Amber Clover", "published": "2026-11-03T10:17:00Z",
//!   "notes": "https://github.com/thtbee/nectarlink/releases/tag/v0.1.5-nightly.7",
//!   "files": [{ "name": "Nectarlink-0.1.5-nightly.7-x64-setup.exe",
//!               "url": "https://github.com/thtbee/nectarlink/releases/download/…",
//!               "sha256": "…", "size": 41234567 }],
//!   "seq": 1762165020, "signed_at": 1762165020 }
//! ```

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

use nectarlink_feed_signature::{self as signature, Freshness, PublicKeys, Stamp};
use serde::Deserialize;

use crate::{
    http::{Fresh, Http},
    own_place,
    version::{self, Channel},
};

/// Where the feeds are: `<FEEDS><channel>.sig.json`.
const FEEDS: &str = "https://raw.githubusercontent.com/offhive/nectarlink/channels/";
/// The project on GitHub, as it's called now and as it was before it moved: the only places a feed's
/// notes and files may be. GitHub sends the old address on.
const PROJECTS: [&str; 2] =
    ["https://github.com/offhive/nectarlink/", "https://github.com/thtbee/nectarlink/"];
/// Where the feeds say their files are (`write-feed.py`): under the old name, as versions up to
/// 0.1.9-nightly.1 take nothing else.
pub const RELEASE_DOWNLOADS: &str = "https://github.com/thtbee/nectarlink/releases/download/";
const SCHEMA: u32 = 1;

/// A channel's newest build.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Feed {
    pub schema: u32,
    pub channel: String,
    pub version: String,
    /// A nightly's name ("Amber Clover"), or a release's.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub published: Option<String>,
    pub notes: String,
    pub files: Vec<FeedFile>,
    /// The oldest version that may still run, when an older one has a hole that was fixed since:
    /// a PC doesn't go back below it. Feeds before 0.1.9 have none.
    #[serde(default)]
    pub oldest_ok: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FeedFile {
    pub name: String,
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

/// A channel's last feed: its ETag, the feed, and its signed stamp.
type Cached = (String, Feed, Stamp);
/// A channel's last feed as it was served, signatures and all, what it says, and its stamp.
type Signed = (Vec<u8>, Feed, Stamp);

/// What's kept between checks.
struct Kept {
    /// The last copy of each feed from GitHub, its stamp and its ETag, for
    /// conditional checks.
    cache: Mutex<Option<HashMap<Channel, Cached>>>,
    /// The highest `seq` taken for each channel, wherever it came from; loaded
    /// from `file` on first use.
    highest: Mutex<Option<HashMap<Channel, u64>>>,
    file: fn() -> Option<PathBuf>,
    /// The last feed taken for each channel, wherever it came from, still signed, for
    /// [`signed_with`] and [`last_taken`].
    signed: Mutex<Option<HashMap<Channel, Signed>>>,
    /// When GitHub was last asked for each channel, in Unix seconds.
    github_asked: Mutex<Option<HashMap<Channel, u64>>>,
}

impl Kept {
    const fn new(file: fn() -> Option<PathBuf>) -> Kept {
        Kept {
            cache: Mutex::new(None),
            highest: Mutex::new(None),
            file,
            signed: Mutex::new(None),
            github_asked: Mutex::new(None),
        }
    }
}

static KEPT: Kept = Kept::new(seq_file);
/// Where the app keeps [`Kept::highest`], in its data folder. The updater (no data
/// folder of its own) keeps it in memory only: it installs nothing older than
/// what runs anyway.
const SEQ_FILE: &str = "feed-seq.json";
static DATA_DIR: OnceLock<fn() -> Option<PathBuf>> = OnceLock::new();

/// Says where [`SEQ_FILE`] is kept, before the first feed is read.
pub fn keep_seq_in(data_dir: fn() -> Option<PathBuf>) {
    let _ = DATA_DIR.set(data_dir);
}

/// A file name an updater may save under: plain characters only, never a path.
pub fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.contains("..")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
}

/// Whether `url` is one of the project's pages or files on GitHub.
pub fn on_github(url: &str) -> bool {
    PROJECTS.iter().any(|project| url.starts_with(project))
}

/// Whether `url` is a file of one of the project's releases: the only ones a feed may name.
pub fn is_release_download(url: &str) -> bool {
    PROJECTS
        .iter()
        .filter_map(|project| url.strip_prefix(project)?.strip_prefix("releases/download/"))
        .any(|file| !file.contains(".."))
}

/// Checks a feed's content; files that don't pass are dropped.
fn validated(mut feed: Feed, channel: Channel) -> Result<Feed, String> {
    if feed.schema != SCHEMA {
        return Err(format!("feed schema {} (this version reads {SCHEMA})", feed.schema));
    }
    if Channel::parse(&feed.channel) != Some(channel) {
        return Err(format!("the {} feed says it's {}", channel.as_str(), feed.channel));
    }
    if version::compare(&feed.version, "0.0.0").is_none() || feed.version.len() > 64 {
        return Err(format!("not a version: {}", feed.version));
    }
    // A stable feed lists only releases, a nightly feed only nightlies.
    if version::channel_of(&feed.version) != channel {
        return Err(format!("{} isn't a {} build", feed.version, channel.as_str()));
    }
    if !on_github(&feed.notes) {
        feed.notes = format!("{}releases", PROJECTS[0]);
    }
    feed.oldest_ok = crate::previous::believable(feed.oldest_ok.filter(|v| v.len() <= 64), &feed.version);
    feed.name = feed.name.filter(|n| n.len() <= 64 && !n.chars().any(char::is_control));
    feed.files.retain(|f| {
        is_plain_name(&f.name)
            && is_release_download(&f.url)
            && f.sha256.len() == 64
            && f.sha256.chars().all(|c| c.is_ascii_hexdigit())
    });
    for file in &mut feed.files {
        file.sha256.make_ascii_lowercase();
    }
    Ok(feed)
}

/// The feed in a signed envelope, once its signatures hold against `keys`,
/// with its stamp.
fn read_signed(body: &[u8], channel: Channel, keys: &[PublicKeys<'_>]) -> Result<(Feed, Stamp), String> {
    let text = signature::open_with(body, keys).map_err(|e| format!("feed: {e}"))?;
    Ok((checked(&text, channel)?, Stamp::of(&text)))
}

/// The feed in `text`, whose signature holds, as far as its content passes.
pub(crate) fn checked(text: &str, channel: Channel) -> Result<Feed, String> {
    validated(serde_json::from_str(text).map_err(|e| format!("feed: {e}"))?, channel)
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Judges a feed's stamp against the highest `seq` taken for its channel,
/// and raises that unless the feed is a replay. Says whether it changed.
fn judge(highest: &mut HashMap<Channel, u64>, channel: Channel, stamp: Stamp, now: u64) -> (Freshness, bool) {
    let before = highest.get(&channel).copied();
    let verdict = signature::freshness(stamp, before, now, signature::max_age(channel.as_str()));
    if matches!(verdict, Freshness::Replayed { .. }) {
        return (verdict, false);
    }
    let after = signature::highest_after(stamp, before);
    if let Some(after) = after {
        highest.insert(channel, after);
    }
    (verdict, after != before)
}

fn seq_file() -> Option<PathBuf> {
    DATA_DIR.get().and_then(|data_dir| data_dir()).map(|dir| dir.join(SEQ_FILE))
}

fn parse_highest(text: &str) -> HashMap<Channel, u64> {
    serde_json::from_str::<HashMap<String, u64>>(text)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(channel, seq)| Some((Channel::parse(&channel)?, seq)))
        .collect()
}

fn highest_text(highest: &HashMap<Channel, u64>) -> String {
    let named: std::collections::BTreeMap<&str, u64> =
        highest.iter().map(|(channel, seq)| (channel.as_str(), *seq)).collect();
    serde_json::to_string(&named).unwrap_or_default()
}

/// What a signed feed comes to ([`take`]).
#[derive(Debug)]
enum Taken {
    News(Feed),
    /// Older than one already taken. It says nothing about what there is now.
    OlderCopy,
    /// Signed too long ago: no update known.
    TooOld,
}

/// Whether a feed may be read, with a log line for one that isn't news.
fn take(kept: &Kept, channel: Channel, feed: Feed, stamp: Stamp) -> Taken {
    let mut highest = kept.highest.lock().unwrap_or_else(|e| e.into_inner());
    let highest = highest.get_or_insert_with(|| {
        (kept.file)()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map_or_else(HashMap::new, |text| parse_highest(&text))
    });
    let (verdict, changed) = judge(highest, channel, stamp, unix_now());
    if changed
        && let Some(path) = (kept.file)()
        && let Err(e) = std::fs::write(&path, highest_text(highest))
    {
        tracing::debug!(error = %e, "couldn't keep the feed's sequence");
    }
    match verdict {
        Freshness::Fresh => Taken::News(feed),
        Freshness::Replayed { seq, highest } => {
            tracing::warn!(
                channel = channel.as_str(),
                seq,
                highest,
                "refused the feed: it's older than one already read"
            );
            Taken::OlderCopy
        }
        Freshness::Stale { days } => {
            tracing::info!(
                channel = channel.as_str(),
                days,
                "the feed was signed too long ago; no update known"
            );
            Taken::TooOld
        }
    }
}

/// What stands when a place serves an older copy than one already taken, as GitHub's servers may
/// for minutes after a release: the one taken last, while it isn't too old. An error when that was
/// before a restart, as nobody knows any more what it said.
fn last_taken(kept: &Kept, channel: Channel) -> Result<Option<Feed>, String> {
    let signed = kept.signed.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, feed, stamp)) = signed.as_ref().and_then(|signed| signed.get(&channel)) else {
        return Err("feed: older than one already read".into());
    };
    let max_age = signature::max_age(channel.as_str());
    let fresh = signature::freshness(*stamp, None, unix_now(), max_age) == Freshness::Fresh;
    Ok(fresh.then(|| feed.clone()))
}

/// The channel's feed, from the project's own address ([`own_place`]) and GitHub (see the top of
/// this file for when that's asked). `Ok(None)`: none is published (yet), or the newest there is was
/// signed too long ago. For an older copy than one already taken it's that one ([`last_taken`]).
/// Errors are network trouble or a feed that isn't one, or isn't signed, at both. `again` is one
/// check's: its next feed doesn't wait for a place that was just out of reach.
pub fn fetch(channel: Channel, http: Http, again: &mut Again) -> Result<Option<Feed>, String> {
    fetch_from(&Web { http, soon: again.soon }, channel, signature::PINNED, &KEPT, again)
}

/// What a check that reads more than one feed knows about the places.
/// A new one for each check: nothing about them is kept.
#[derive(Debug, Default)]
pub struct Again {
    /// Ask GitHub too when our own address answers.
    both: bool,
    /// Give up on GitHub within seconds when it doesn't answer, and don't ask it for the next feed.
    soon: bool,
    own_out_of_reach: bool,
    github_out_of_reach: bool,
    answered: bool,
}

impl Again {
    /// For a check that has to know of the newest version there is: somebody asked for it, or heard
    /// of one.
    pub fn both() -> Again {
        Again { both: true, ..Again::default() }
    }

    /// [`Again::both`] for a check somebody waits for, which has another way when neither place
    /// answers.
    pub fn soon() -> Again {
        Again { soon: true, ..Again::both() }
    }

    /// Whether either place answered for any of the feeds, with whatever.
    pub fn answered(&self) -> bool {
        self.answered
    }
}

/// Whether a request that failed did reach the place. A 407 is from a proxy on
/// the way, which wants to know who's asking.
fn reached(error: &str) -> bool {
    error.starts_with("HTTP ") && error != "HTTP 407"
}

/// The two places, as a check asks them.
trait Places {
    fn own(&self, url: &str) -> Result<Vec<u8>, String>;
    fn github(&self, url: &str, etag: Option<&str>) -> Result<Fresh, String>;
}

struct Web {
    http: Http,
    soon: bool,
}

impl Places for Web {
    fn own(&self, url: &str) -> Result<Vec<u8>, String> {
        (self.http.get_direct)(url, signature::MAX_ENVELOPE)
    }

    fn github(&self, url: &str, etag: Option<&str>) -> Result<Fresh, String> {
        if self.soon {
            let body = (self.http.get_soon)(url, signature::MAX_ENVELOPE)?;
            return Ok(Fresh::Changed { body, etag: None });
        }
        (self.http.get_fresh)(url, signature::MAX_ENVELOPE, etag)
    }
}

const NOT_FOUND: &str = "HTTP 404";
/// GitHub is asked at least this often, whatever our own address says.
const GITHUB_EVERY: u64 = 24 * 3600;

fn fetch_from(
    places: &dyn Places,
    channel: Channel,
    keys: &[PublicKeys<'_>],
    kept: &Kept,
    again: &mut Again,
) -> Result<Option<Feed>, String> {
    let own = from_own(places, channel, keys, kept, again);
    if let Ok(Taken::News(feed)) = &own
        && !again.both
        && !github_is_due(kept, channel)
    {
        return Ok(Some(feed.clone()));
    }
    // Judged after ours: it's only news when it was signed at the same time or later.
    match (own, from_github(places, channel, keys, kept, again)) {
        (_, Ok(Taken::News(feed))) => Ok(Some(feed)),
        (Ok(Taken::News(feed)), github) => {
            tracing::debug!(channel = channel.as_str(), ?github, "GitHub has no newer feed");
            Ok(Some(feed))
        }
        (Ok(Taken::OlderCopy), _) | (_, Ok(Taken::OlderCopy)) => last_taken(kept, channel),
        (_, Ok(Taken::TooOld)) => Ok(None),
        // Nobody knows whether there's an update.
        (Ok(Taken::TooOld), Err(github)) => {
            Err(format!("nectarlink.org: feed: signed too long ago; GitHub: {github}"))
        }
        // Neither has one: none is published.
        (Err(own), Err(github)) if own == NOT_FOUND && github == NOT_FOUND => Ok(None),
        (Err(own), Err(github)) => Err(format!("nectarlink.org: {own}; GitHub: {github}")),
    }
}

/// Whether GitHub wasn't asked for the channel's feed for a day, or since this program started.
fn github_is_due(kept: &Kept, channel: Channel) -> bool {
    let asked = kept.github_asked.lock().unwrap_or_else(|e| e.into_inner());
    let last = asked.as_ref().and_then(|asked| asked.get(&channel));
    last.is_none_or(|&last| unix_now().abs_diff(last) >= GITHUB_EVERY)
}

fn from_github(
    places: &dyn Places,
    channel: Channel,
    keys: &[PublicKeys<'_>],
    kept: &Kept,
    again: &mut Again,
) -> Result<Taken, String> {
    if again.soon && again.github_out_of_reach {
        return Err("out of reach for the feed before".into());
    }
    let url = format!("{FEEDS}{}.sig.json", channel.as_str());
    let cached =
        kept.cache.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|c| c.get(&channel).cloned());
    let answer = places.github(&url, cached.as_ref().map(|(etag, ..)| etag.as_str()));
    // Also when it didn't answer: where it's blocked, one check a day waits for it.
    let mut asked = kept.github_asked.lock().unwrap_or_else(|e| e.into_inner());
    asked.get_or_insert_default().insert(channel, unix_now());
    drop(asked);
    let answered = answer.as_ref().map_or_else(|e| reached(e), |_| true);
    again.github_out_of_reach = !answered;
    again.answered |= answered;
    match answer? {
        // Judged again: a feed that sat unchanged may have grown stale.
        Fresh::NotModified => {
            let (_, feed, stamp) = cached.ok_or("feed: not modified, and none is kept")?;
            Ok(take(kept, channel, feed, stamp))
        }
        Fresh::Changed { body, etag } => {
            let (feed, stamp) = read_signed(&body, channel, keys)?;
            let feed = match take(kept, channel, feed, stamp) {
                Taken::News(feed) => feed,
                other => return Ok(other),
            };
            keep_signed(kept, channel, &body, &feed, stamp);
            let mut cache = kept.cache.lock().unwrap_or_else(|e| e.into_inner());
            let cache = cache.get_or_insert_default();
            match etag {
                Some(etag) => cache.insert(channel, (etag, feed.clone(), stamp)),
                None => cache.remove(&channel),
            };
            Ok(Taken::News(feed))
        }
    }
}

/// Our own address' feed, held to all that GitHub's is. It never gets into the cache, whose ETags
/// are GitHub's.
fn from_own(
    places: &dyn Places,
    channel: Channel,
    keys: &[PublicKeys<'_>],
    kept: &Kept,
    again: &mut Again,
) -> Result<Taken, String> {
    if again.own_out_of_reach {
        return Err("out of reach for the feed before".into());
    }
    let answer = places.own(&own_place::feed_url(channel));
    let answered = answer.as_ref().map_or_else(|e| reached(e), |_| true);
    again.own_out_of_reach = !answered;
    again.answered |= answered;
    let body = answer?;
    let (feed, stamp) = read_signed(&body, channel, keys)?;
    let taken = take(kept, channel, feed, stamp);
    if let Taken::News(feed) = &taken {
        keep_signed(kept, channel, &body, feed, stamp);
    }
    Ok(taken)
}

fn keep_signed(kept: &Kept, channel: Channel, body: &[u8], feed: &Feed, stamp: Stamp) {
    let mut signed = kept.signed.lock().unwrap_or_else(|e| e.into_inner());
    signed.get_or_insert_default().insert(channel, (body.to_vec(), feed.clone(), stamp));
}

/// The signed feed, exactly as it was served, that names the file `name` with this SHA-256.
pub fn signed_with(name: &str, sha256: &str) -> Option<Vec<u8>> {
    signed_in(&KEPT, name, sha256)
}

fn signed_in(kept: &Kept, name: &str, sha256: &str) -> Option<Vec<u8>> {
    let signed = kept.signed.lock().unwrap_or_else(|e| e.into_inner());
    let names_it = |feed: &Feed| feed.files.iter().any(|f| f.name == name && f.sha256 == sha256);
    signed.as_ref()?.values().find(|(_, feed, _)| names_it(feed)).map(|(body, ..)| body.clone())
}

/// A signed feed from a file on this PC that any account may have written, for one of `channels`:
/// held to the signatures, the content checks and the age limit of one from the network. It also
/// has to say when it was signed. No `seq` is looked at or raised: the update task keeps none.
pub fn read_left(body: &[u8], channels: &[Channel], keys: &[PublicKeys<'_>]) -> Result<Feed, String> {
    let mut refused = "feed: no channel to read it for".to_owned();
    for &channel in channels {
        let (feed, stamp) = match read_signed(body, channel, keys) {
            Ok(read) => read,
            Err(e) => {
                refused = e;
                continue;
            }
        };
        if stamp.signed_at.is_none() {
            return Err("feed: it doesn't say when it was signed".into());
        }
        return match signature::freshness(stamp, None, unix_now(), signature::max_age(channel.as_str())) {
            Freshness::Fresh => Ok(feed),
            _ => Err("feed: signed too long ago".into()),
        };
    }
    Err(refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(channel: &str, version: &str) -> Feed {
        Feed {
            schema: 1,
            channel: channel.into(),
            version: version.into(),
            name: Some("Amber Clover".into()),
            published: None,
            notes: "https://github.com/thtbee/nectarlink/releases/tag/v1".into(),
            files: vec![FeedFile {
                name: "Nectarlink-0.1.5-nightly.7-x64-setup.exe".into(),
                url: format!("{RELEASE_DOWNLOADS}v0.1.5-nightly.7/Nectarlink-0.1.5-nightly.7-x64-setup.exe"),
                sha256: "A".repeat(64),
                size: 1,
            }],
            oldest_ok: Some("0.1.4".into()),
        }
    }

    #[test]
    fn a_good_feed_passes_with_its_hash_lowercased() {
        let checked = validated(feed("nightly", "0.1.5-nightly.7"), Channel::Nightly).unwrap();
        assert_eq!(checked.files.len(), 1);
        assert_eq!(checked.files[0].sha256, "a".repeat(64));
        assert_eq!(checked.name.as_deref(), Some("Amber Clover"));
    }

    #[test]
    fn the_oldest_version_allowed_is_a_version_or_nothing() {
        let checked = |oldest: &str| {
            let mut feed = feed("stable", "0.1.5");
            feed.oldest_ok = Some(oldest.into());
            validated(feed, Channel::Stable).unwrap().oldest_ok
        };
        assert_eq!(checked("0.1.4").as_deref(), Some("0.1.4"));
        assert_eq!(checked("everything"), None);
        assert_eq!(checked("0.1.6"), None, "newer than the feed's own version");
        let plain = r#"{"schema":1,"channel":"stable","version":"0.1.7","notes":"","files":[]}"#;
        assert_eq!(serde_json::from_str::<Feed>(plain).unwrap().oldest_ok, None);
    }

    #[test]
    fn feeds_must_match_their_channel_and_schema() {
        assert!(validated(feed("stable", "0.1.5-nightly.7"), Channel::Nightly).is_err());
        assert!(validated(feed("nightly", "0.1.5"), Channel::Nightly).is_err());
        assert!(validated(feed("stable", "0.1.5-nightly.7"), Channel::Stable).is_err());
        assert!(validated(feed("stable", "0.1.5"), Channel::Stable).is_ok());
        let mut newer = feed("stable", "0.1.5");
        newer.schema = 2;
        assert!(validated(newer, Channel::Stable).is_err());
        assert!(validated(feed("stable", "latest"), Channel::Stable).is_err());
    }

    #[test]
    fn files_from_elsewhere_or_with_odd_names_are_dropped() {
        let mut f = feed("nightly", "0.1.5-nightly.7");
        let good = f.files[0].clone();
        f.files = vec![
            FeedFile { url: "https://evil.example/Nectarlink-setup.exe".into(), ..good.clone() },
            FeedFile { url: format!("{RELEASE_DOWNLOADS}../../other/x.exe"), ..good.clone() },
            FeedFile {
                url: "https://github.com/someone/other/releases/download/v1/x.exe".into(),
                ..good.clone()
            },
            FeedFile { name: "..\\setup.exe".into(), ..good.clone() },
            FeedFile { sha256: "xyz".into(), ..good.clone() },
            good,
        ];
        f.notes = "https://evil.example/notes".into();
        let checked = validated(f, Channel::Nightly).unwrap();
        assert_eq!(checked.files.len(), 1);
        assert_eq!(checked.notes, "https://github.com/offhive/nectarlink/releases");
    }

    #[test]
    fn a_feed_names_only_this_projects_releases() {
        assert!(is_release_download(&format!("{RELEASE_DOWNLOADS}v0.1.9/x-x64-setup.exe")));
        for owner in ["thtbee", "offhive"] {
            let project = format!("https://github.com/{owner}/nectarlink");
            assert!(is_release_download(&format!("{project}/releases/download/v1/x")), "{owner}");
            for url in [
                format!("http://github.com/{owner}/nectarlink/releases/download/v1/x"),
                format!("https://github.com.evil.example/{owner}/nectarlink/releases/download/v1/x"),
                format!("https://github.com/an-owner/{owner}/nectarlink/releases/download/v1/x"),
                format!("https://github.com/{owner}-x/nectarlink/releases/download/v1/x"),
                format!("https://github.com/x{owner}/nectarlink/releases/download/v1/x"),
                format!("https://github.com/{owner}/other/releases/download/v1/x"),
                format!("{project}.evil/releases/download/v1/x"),
                format!("{project}/raw/main/x"),
                format!("{project}/releases/download/../x"),
            ] {
                assert!(!is_release_download(&url), "{url}");
            }
        }
        assert!(!is_release_download("https://github.com/an-owner/nectarlink/releases/download/v1/x"));
        let mut other = feed("stable", "0.1.5");
        other.notes = "https://github.com/an-owner/nectarlink/releases/tag/v0.1.5".into();
        let notes = validated(other, Channel::Stable).unwrap().notes;
        assert_eq!(notes, "https://github.com/offhive/nectarlink/releases");
    }

    #[test]
    fn a_feed_may_name_either_address_of_the_project() {
        for owner in ["thtbee", "offhive"] {
            let mut named = feed("stable", "0.1.9");
            named.notes = format!("https://github.com/{owner}/nectarlink/releases/tag/v0.1.9");
            named.files[0].url =
                format!("https://github.com/{owner}/nectarlink/releases/download/v0.1.9/x.exe");
            let checked = validated(named.clone(), Channel::Stable).unwrap();
            assert_eq!(checked.notes, named.notes);
            assert_eq!(checked.files.len(), 1, "{owner}");
            assert_eq!(checked.files[0].url, named.files[0].url);
        }
    }

    #[test]
    fn only_a_feed_signed_with_a_pinned_key_is_read() {
        let json = r#"{"schema":1,"channel":"stable","version":"0.1.7","notes":"https://github.com/thtbee/nectarlink/releases/tag/v0.1.7","files":[]}"#;
        let (key, _) = signature::SigningKey::generate("test").unwrap();
        let (ed25519, ml_dsa_65) = key.public_keys();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let signed = key.seal(json).unwrap();
        assert_eq!(read_signed(signed.as_bytes(), Channel::Stable, &keys).unwrap().0.version, "0.1.7");
        // Signed, but for the other channel: the feed's own checks still run.
        assert!(read_signed(signed.as_bytes(), Channel::Nightly, &keys).is_err());
        // The plain feed, a changed one, or one no pinned key signed: refused.
        assert!(read_signed(json.as_bytes(), Channel::Stable, &keys).is_err());
        let changed = signed.replace("0.1.7", "0.1.8");
        assert!(read_signed(changed.as_bytes(), Channel::Stable, &keys).is_err());
        assert!(read_signed(signed.as_bytes(), Channel::Stable, &[]).is_err());
    }

    fn key() -> (signature::SigningKey, String, String) {
        let (key, _) = signature::SigningKey::generate("test").unwrap();
        let (ed25519, ml_dsa_65) = key.public_keys();
        (key, ed25519, ml_dsa_65)
    }

    fn feed_text(version: &str, seq: u64) -> String {
        format!(
            r#"{{"schema":1,"channel":"stable","version":"{version}","notes":"{}releases","files":[],"seq":{seq},"signed_at":{seq}}}"#,
            PROJECTS[1]
        )
    }

    /// GitHub's answer to a check with this ETag.
    type GithubAnswer<'a> = Box<dyn Fn(Option<&str>) -> Result<Fresh, String> + 'a>;

    /// What each place answers, and who was asked.
    struct Fake<'a> {
        own: Box<dyn Fn() -> Result<Vec<u8>, String> + 'a>,
        github: GithubAnswer<'a>,
        asked: std::cell::RefCell<Vec<String>>,
    }

    impl<'a> Fake<'a> {
        fn new(
            own: impl Fn() -> Result<Vec<u8>, String> + 'a,
            github: impl Fn(Option<&str>) -> Result<Fresh, String> + 'a,
        ) -> Fake<'a> {
            Fake { own: Box::new(own), github: Box::new(github), asked: Default::default() }
        }

        fn check(&self, keys: &[PublicKeys<'_>], kept: &Kept) -> Result<Option<String>, String> {
            self.check_with(Again::default(), keys, kept)
        }

        fn check_with(
            &self,
            mut again: Again,
            keys: &[PublicKeys<'_>],
            kept: &Kept,
        ) -> Result<Option<String>, String> {
            fetch_from(self, Channel::Stable, keys, kept, &mut again)
                .map(|feed| feed.map(|feed| feed.version))
        }

        /// How often our own address was asked, and GitHub.
        fn asked(&self) -> (usize, usize) {
            let asked = self.asked.borrow();
            let own = asked.iter().filter(|url| url.starts_with("https://downloads.nectarlink.org/")).count();
            (own, asked.len() - own)
        }
    }

    impl Places for Fake<'_> {
        fn own(&self, url: &str) -> Result<Vec<u8>, String> {
            self.asked.borrow_mut().push(url.into());
            (self.own)()
        }

        fn github(&self, url: &str, etag: Option<&str>) -> Result<Fresh, String> {
            self.asked.borrow_mut().push(url.into());
            (self.github)(etag)
        }
    }

    fn changed(body: &str, etag: Option<&str>) -> Result<Fresh, String> {
        Ok(Fresh::Changed { body: body.into(), etag: etag.map(str::to_owned) })
    }

    fn gives(body: &str) -> Result<Vec<u8>, String> {
        Ok(body.as_bytes().to_vec())
    }

    /// GitHub was asked for the stable feed so many seconds ago.
    fn github_asked(kept: &Kept, ago: u64) {
        *kept.github_asked.lock().unwrap() = Some(HashMap::from([(Channel::Stable, unix_now() - ago)]));
    }

    #[test]
    fn github_is_asked_too_when_somebody_waits_and_once_a_day() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let now = unix_now();
        let new = key.seal(&feed_text("0.1.8", now)).unwrap();
        let places = || Fake::new(|| gives(&new), |_| Err("connect: no route".into()));
        let kept = Kept::new(|| None);
        // The first one since the start, and then none for a day, though GitHub didn't answer.
        for asked in [(1, 1), (1, 0), (1, 0)] {
            let places = places();
            assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())));
            assert_eq!(places.asked(), asked);
        }
        github_asked(&kept, DAY - 60);
        let early = places();
        early.check(&keys, &kept).unwrap();
        assert_eq!(early.asked(), (1, 0));
        github_asked(&kept, DAY);
        let due = places();
        due.check(&keys, &kept).unwrap();
        assert_eq!(due.asked(), (1, 1));
        // Each channel counts on its own.
        let nightly = places();
        assert!(fetch_from(&nightly, Channel::Nightly, &keys, &kept, &mut Again::default()).is_err());
        assert_eq!(nightly.asked(), (1, 1));
        for again in [Again::both(), Again::soon()] {
            let places = places();
            assert_eq!(places.check_with(again, &keys, &kept), Ok(Some("0.1.8".into())));
            assert_eq!(places.asked(), (1, 1));
        }
    }

    #[test]
    fn the_feed_signed_last_counts_wherever_it_came_from() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let now = unix_now();
        let new = key.seal(&feed_text("0.1.9", now)).unwrap();
        let old = key.seal(&feed_text("0.1.8", now - 60)).unwrap();
        for (own, github) in [(&new, &old), (&old, &new), (&new, &new)] {
            let kept = Kept::new(|| None);
            let places = Fake::new(|| gives(own), |_| changed(github, None));
            assert_eq!(places.check_with(Again::both(), &keys, &kept), Ok(Some("0.1.9".into())));
            assert_eq!(kept.highest.lock().unwrap().as_ref().unwrap()[&Channel::Stable], now);
        }
        // A withdrawn release is a newer feed that names an older version.
        let withdrawn = key.seal(&feed_text("0.1.7", now + 60)).unwrap();
        for (own, github) in [(&withdrawn, &new), (&new, &withdrawn)] {
            let places = Fake::new(|| gives(own), |_| changed(github, None));
            let found = places.check_with(Again::both(), &keys, &Kept::new(|| None));
            assert_eq!(found, Ok(Some("0.1.7".into())));
        }
        // Our own address gave the newer one before GitHub says that nothing changed there.
        let kept = Kept::new(|| None);
        let places = Fake::new(|| Err("HTTP 503".into()), |_| changed(&old, Some("one")));
        assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())));
        let places = Fake::new(
            || gives(&new),
            |etag| if etag == Some("one") { Ok(Fresh::NotModified) } else { panic!("asked with {etag:?}") },
        );
        assert_eq!(places.check_with(Again::both(), &keys, &kept), Ok(Some("0.1.9".into())));
    }

    #[test]
    fn github_is_asked_when_our_address_has_no_usable_feed() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let now = unix_now();
        let new = key.seal(&feed_text("0.1.8", now)).unwrap();
        let old = key.seal(&feed_text("0.1.7", now - 60)).unwrap();
        let stale = key.seal(&feed_text("0.1.7", now - 200 * DAY)).unwrap();
        let (other, ..) = self::key();
        let forged = other.seal(&feed_text("9.9.9", now)).unwrap();
        let own: [Result<Vec<u8>, String>; 11] = [
            Err("connect: could not resolve".into()),
            Err("receive: timed out".into()),
            Err("HTTP 404".into()),
            Err("HTTP 429".into()),
            Err("HTTP 503".into()),
            Err("HTTP 301".into()),
            gives("<html>moved</html>"),
            gives(&feed_text("9.9.9", now)),
            gives(&forged),
            gives(&new.replace("0.1.8", "9.9.9")),
            gives(&stale),
        ];
        for answer in &own {
            let kept = Kept::new(|| None);
            github_asked(&kept, 0);
            let places = Fake::new(|| answer.clone(), |_| changed(&new, None));
            assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())), "{answer:?}");
            assert_eq!(
                places.asked.borrow().as_slice(),
                [
                    "https://downloads.nectarlink.org/channels/stable.sig.json".to_owned(),
                    format!("{FEEDS}stable.sig.json")
                ]
            );
        }
        // And when it still has an older one than was read before.
        let kept = Kept::new(|| None);
        *kept.highest.lock().unwrap() = Some(HashMap::from([(Channel::Stable, now)]));
        github_asked(&kept, 0);
        let places = Fake::new(|| gives(&old), |_| changed(&new, None));
        assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())));
    }

    #[test]
    fn github_is_held_to_the_same_rules() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let now = unix_now();
        let new = key.seal(&feed_text("0.1.8", now)).unwrap();
        let stale = key.seal(&feed_text("0.1.7", now - 200 * DAY)).unwrap();
        let (other, ..) = self::key();
        let forged = other.seal(&feed_text("9.9.9", now)).unwrap();
        for body in [forged, new.replace("0.1.8", "9.9.9"), feed_text("9.9.9", now), "<html>".to_owned()] {
            let places = Fake::new(|| Err("HTTP 503".into()), |_| changed(&body, Some("theirs")));
            let kept = Kept::new(|| None);
            let failed = places.check(&keys, &kept);
            assert!(
                failed.as_ref().is_err_and(|e| e.starts_with("nectarlink.org: HTTP 503; GitHub: feed: ")),
                "{failed:?}"
            );
            assert!(kept.cache.lock().unwrap().is_none());
            // Nor does it take anything from ours.
            let places = Fake::new(|| gives(&new), |_| changed(&body, None));
            assert_eq!(places.check_with(Again::both(), &keys, &kept), Ok(Some("0.1.8".into())));
        }
        // One signed long ago says that no update is known.
        for own in [Err("HTTP 503".to_owned()), gives(&stale)] {
            let places = Fake::new(|| own.clone(), |_| changed(&stale, None));
            assert_eq!(places.check(&keys, &Kept::new(|| None)), Ok(None));
        }
        // Without GitHub nobody knows that.
        let places = Fake::new(|| gives(&stale), |_| Err("connect: no route".into()));
        assert!(places.check(&keys, &Kept::new(|| None)).is_err());
    }

    #[test]
    fn an_older_copy_of_the_feed_takes_nothing_back() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let now = unix_now();
        let new = key.seal(&feed_text("0.1.8", now)).unwrap();
        let old = key.seal(&feed_text("0.1.7", now - 60)).unwrap();
        let serves = |body: &str, etag: &'static str| {
            let body = body.to_owned();
            Fake::new(|| Err("HTTP 503".into()), move |_| changed(&body, Some(etag)))
        };
        let kept = Kept::new(|| None);
        assert_eq!(serves(&new, "new").check(&keys, &kept), Ok(Some("0.1.8".into())));
        for _ in 0..2 {
            assert_eq!(serves(&old, "old").check(&keys, &kept), Ok(Some("0.1.8".into())));
        }
        // The same from our own address, whether GitHub answers or not.
        for github in [Err("connect: no route".to_owned()), Ok(())] {
            let places = Fake::new(
                || gives(&old),
                |_| match &github {
                    Err(e) => Err(e.clone()),
                    Ok(()) => changed(&old, Some("old")),
                },
            );
            assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())));
        }
        // GitHub is still asked for what changed since the good one, not since the older copy.
        let places = Fake::new(
            || Err("HTTP 503".into()),
            |etag| if etag == Some("new") { Ok(Fresh::NotModified) } else { panic!("asked with {etag:?}") },
        );
        assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())));
        // After a restart only the highest `seq` is known: a failed check, never "nothing newer".
        let kept = Kept::new(|| None);
        *kept.highest.lock().unwrap() = Some(HashMap::from([(Channel::Stable, now)]));
        assert!(serves(&old, "old").check(&keys, &kept).is_err());
        assert_eq!(serves(&new, "new").check(&keys, &kept), Ok(Some("0.1.8".into())));
    }

    #[test]
    fn both_failing_is_an_error_unless_neither_has_a_feed() {
        let kept = Kept::new(|| None);
        let places = Fake::new(|| Err("HTTP 404".into()), |_| Err("HTTP 404".into()));
        assert_eq!(places.check(&[], &kept), Ok(None));
        let places = Fake::new(|| Err("HTTP 503".into()), |_| Err("HTTP 404".into()));
        assert_eq!(places.check(&[], &kept), Err("nectarlink.org: HTTP 503; GitHub: HTTP 404".into()));
    }

    #[test]
    fn a_check_asks_a_place_out_of_reach_once() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let check = |places: &Fake<'_>, mut again: Again| {
            let kept = Kept::new(|| None);
            let found = [Channel::Nightly, Channel::Stable]
                .map(|channel| fetch_from(places, channel, &keys, &kept, &mut again).is_ok());
            (found, places.asked(), again.answered())
        };
        let offline = || Fake::new(|| Err("connect: no route".into()), |_| Err("connect: no route".into()));
        assert_eq!(check(&offline(), Again::soon()), ([false; 2], (1, 1), false));
        // With patience GitHub gets another try: the network may be on its way.
        assert_eq!(check(&offline(), Again::default()), ([false; 2], (1, 2), false));
        // Only GitHub is out of reach: ours still gives each feed.
        let new = key.seal(&feed_text("0.1.8", unix_now())).unwrap();
        let places = Fake::new(|| gives(&new), |_| Err("connect: no route".into()));
        assert_eq!(check(&places, Again::soon()), ([false, true], (2, 1), true));
        // An error is an answer, and says nothing about the next feed.
        let places = Fake::new(|| Err("HTTP 503".into()), |_| Err("HTTP 503".into()));
        assert_eq!(check(&places, Again::soon()), ([false; 2], (2, 2), true));
    }

    #[test]
    fn a_check_knows_whether_either_place_answered() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let new = key.seal(&feed_text("0.1.8", unix_now())).unwrap();
        let no_route = || Err::<Fresh, String>("connect: no route".into());
        let answered = |own: Result<&str, &str>, github: &dyn Fn() -> Result<Fresh, String>| {
            let places = Fake::new(|| own.map(Into::into).map_err(Into::into), |_| github());
            let mut again = Again::default();
            let _ = fetch_from(&places, Channel::Stable, &keys, &Kept::new(|| None), &mut again);
            again.answered()
        };
        assert!(!answered(Err("receive: timed out"), &no_route));
        // A proxy that wants a sign-in isn't either place.
        assert!(!answered(Err("HTTP 407"), &|| Err("HTTP 407".into())));
        assert!(answered(Err("HTTP 503"), &no_route));
        assert!(answered(Err("connect: no route"), &|| Err("HTTP 503".into())));
        assert!(answered(Err("connect: no route"), &|| changed("<html></html>", None)));
        assert!(answered(Ok("<html></html>"), &no_route));
        assert!(answered(Ok(new.as_str()), &no_route));
        assert!(answered(Err("connect: no route"), &|| changed(&new, None)));
    }

    #[test]
    fn the_signed_feed_is_kept_as_it_was_served() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let now = unix_now();
        let name = "Nectarlink-0.1.8-x64-setup.exe";
        let sha256 = "ab".repeat(32);
        let file = format!(
            r#""files":[{{"name":"{name}","url":"{RELEASE_DOWNLOADS}v0.1.8/{name}","sha256":"{sha256}"}}]"#
        );
        let seal = |seq| key.seal(&feed_text("0.1.8", seq).replace(r#""files":[]"#, &file)).unwrap();
        let (new, replayed) = (seal(now), seal(now - 60));
        // Whichever place it came from.
        let from_own = Fake::new(|| gives(&new), |_| Err("HTTP 503".into()));
        let from_github = Fake::new(|| Err("HTTP 503".into()), |_| changed(&new, Some("one")));
        for places in [from_own, from_github] {
            let kept = Kept::new(|| None);
            assert_eq!(signed_in(&kept, name, &sha256), None);
            places.check(&keys, &kept).unwrap();
            assert_eq!(signed_in(&kept, name, &sha256).as_deref(), Some(new.as_bytes()));
            assert_eq!(signed_in(&kept, name, &"cd".repeat(32)), None, "another file");
            assert_eq!(signed_in(&kept, "Nectarlink-0.1.9-x64-setup.exe", &sha256), None);
            // One that's refused takes nothing's place.
            let old = Fake::new(|| gives(&replayed), |_| changed(&replayed, None));
            assert_eq!(old.check(&keys, &kept), Ok(Some("0.1.8".into())));
            assert_eq!(signed_in(&kept, name, &sha256).as_deref(), Some(new.as_bytes()));
        }
    }

    #[test]
    fn a_feed_left_on_the_pc_is_held_to_the_same_rules() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let now = unix_now();
        let both = [Channel::Stable, Channel::Nightly];
        let read = |body: &str, channels: &[Channel]| {
            read_left(body.as_bytes(), channels, &keys).map(|feed| feed.version)
        };
        let good = key.seal(&feed_text("0.1.8", now)).unwrap();
        assert_eq!(read(&good, &[Channel::Stable]), Ok("0.1.8".into()));
        assert_eq!(read(&good, &both), Ok("0.1.8".into()));
        // For a channel this PC doesn't follow, or none at all.
        let nightly = feed_text("0.1.8-nightly.10", now).replace("stable", "nightly");
        let nightly = key.seal(&nightly).unwrap();
        assert_eq!(read(&nightly, &both), Ok("0.1.8-nightly.10".into()));
        assert!(read(&nightly, &[Channel::Stable]).is_err());
        assert!(read(&good, &[]).is_err());
        // Too old for its channel.
        let old = key.seal(&feed_text("0.1.8", now - 181 * DAY)).unwrap();
        assert_eq!(read(&old, &both), Err("feed: signed too long ago".into()));
        let old = feed_text("0.1.8-nightly.10", now - 61 * DAY).replace("stable", "nightly");
        assert_eq!(read(&key.seal(&old).unwrap(), &both), Err("feed: signed too long ago".into()));
        // Without a date.
        let undated = feed_text("0.1.8", now).replace(&format!(r#","seq":{now},"signed_at":{now}"#), "");
        assert!(read(&key.seal(&undated).unwrap(), &both).is_err());
        // Another key's, a changed one, the opened feed, and no feed.
        let (other, ..) = self::key();
        assert!(read(&other.seal(&feed_text("0.1.8", now)).unwrap(), &both).is_err());
        assert!(read(&good.replace("0.1.8", "0.1.9"), &both).is_err());
        assert!(read(&feed_text("0.1.8", now), &both).is_err());
        assert!(read("", &both).is_err());
    }

    const DAY: u64 = 24 * 3600;
    const NOW: u64 = 1_800_000_000;

    fn stamped(seq: u64, signed_at: u64) -> Stamp {
        Stamp { seq: Some(seq), signed_at: Some(signed_at) }
    }

    #[test]
    fn a_signed_stamp_is_read_and_an_unstamped_feed_still_reads() {
        let json = format!(
            r#"{{"schema":1,"channel":"stable","version":"0.1.7","notes":"https://github.com/thtbee/nectarlink/releases/tag/v0.1.7","files":[],"seq":{NOW},"signed_at":{NOW}}}"#
        );
        let (key, _) = signature::SigningKey::generate("test").unwrap();
        let (ed25519, ml_dsa_65) = key.public_keys();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let (feed, stamp) = read_signed(key.seal(&json).unwrap().as_bytes(), Channel::Stable, &keys).unwrap();
        assert_eq!(feed.version, "0.1.7");
        assert_eq!(stamp, stamped(NOW, NOW));
        let old = json.replace(&format!(r#","seq":{NOW},"signed_at":{NOW}"#), "");
        let (feed, stamp) = read_signed(key.seal(&old).unwrap().as_bytes(), Channel::Stable, &keys).unwrap();
        assert_eq!(feed.version, "0.1.7");
        assert_eq!(stamp, Stamp::default());
    }

    #[test]
    fn a_feed_older_than_one_taken_is_refused_per_channel() {
        let mut highest = HashMap::new();
        assert_eq!(judge(&mut highest, Channel::Nightly, stamped(NOW, NOW), NOW), (Freshness::Fresh, true));
        // The same feed again: still news, nothing to keep.
        assert_eq!(judge(&mut highest, Channel::Nightly, stamped(NOW, NOW), NOW), (Freshness::Fresh, false));
        // An older one served again: refused, and the highest stays.
        assert_eq!(
            judge(&mut highest, Channel::Nightly, stamped(NOW - 60, NOW - 60), NOW),
            (Freshness::Replayed { seq: NOW - 60, highest: NOW }, false)
        );
        assert_eq!(highest.get(&Channel::Nightly), Some(&NOW));
        // Each channel counts on its own.
        assert_eq!(
            judge(&mut highest, Channel::Stable, stamped(NOW - 60, NOW - 60), NOW),
            (Freshness::Fresh, true)
        );
        // Once a stamped feed has been seen on a channel, an unstamped one is
        // refused and forgets nothing; an unseen channel still accepts it.
        assert_eq!(
            judge(&mut highest, Channel::Nightly, Stamp::default(), NOW),
            (Freshness::Replayed { seq: 0, highest: NOW }, false)
        );
        assert_eq!(highest.get(&Channel::Nightly), Some(&NOW));
        let mut fresh_channel = HashMap::new();
        assert_eq!(
            judge(&mut fresh_channel, Channel::Nightly, Stamp::default(), NOW),
            (Freshness::Fresh, false)
        );
    }

    #[test]
    fn a_feed_signed_long_ago_is_no_news_but_counts_as_seen() {
        let mut highest = HashMap::new();
        // A stable feed may sit for months; a nightly one not for as long.
        assert_eq!(
            judge(&mut highest, Channel::Stable, stamped(NOW - 100 * DAY, NOW - 100 * DAY), NOW).0,
            Freshness::Fresh
        );
        assert_eq!(
            judge(&mut highest, Channel::Nightly, stamped(NOW - 100 * DAY, NOW - 100 * DAY), NOW),
            (Freshness::Stale { days: 100 }, true)
        );
        assert_eq!(
            judge(&mut highest, Channel::Stable, stamped(NOW - 200 * DAY, NOW - 200 * DAY), NOW),
            (Freshness::Replayed { seq: NOW - 200 * DAY, highest: NOW - 100 * DAY }, false)
        );
        assert_eq!(highest.get(&Channel::Nightly), Some(&(NOW - 100 * DAY)));
    }

    #[test]
    fn the_highest_seq_is_kept_as_json() {
        let highest = HashMap::from([(Channel::Stable, 5), (Channel::Nightly, NOW)]);
        let text = highest_text(&highest);
        assert_eq!(text, format!(r#"{{"nightly":{NOW},"stable":5}}"#));
        assert_eq!(parse_highest(&text), highest);
        // A damaged file or an unknown channel: forgotten, not fatal.
        assert!(parse_highest("not json").is_empty());
        assert_eq!(parse_highest(r#"{"canary":3,"stable":4}"#), HashMap::from([(Channel::Stable, 4)]));
    }

    #[test]
    fn real_json_parses() {
        let json = br#"{"schema":1,"channel":"nightly","version":"0.1.5-nightly.7","name":"Amber Clover",
            "published":"2026-11-03T10:17:00Z","notes":"https://github.com/thtbee/nectarlink/releases/tag/v0.1.5-nightly.7",
            "files":[{"name":"Nectarlink-0.1.5-nightly.7-android.apk",
            "url":"https://github.com/thtbee/nectarlink/releases/download/v0.1.5-nightly.7/Nectarlink-0.1.5-nightly.7-android.apk",
            "sha256":"0000000000000000000000000000000000000000000000000000000000000000","size":12}],"later":"ignored"}"#;
        let parsed: Feed = serde_json::from_slice(json).unwrap();
        assert_eq!(validated(parsed, Channel::Nightly).unwrap().files.len(), 1);
    }
}
