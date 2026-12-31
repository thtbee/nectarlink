// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The release channels' feeds: one small JSON file per channel, which the
//! release and nightly workflows publish on the repository's `channels`
//! branch. Checking one is a conditional GET: while nothing changed, GitHub
//! answers 304 with no body, so checking often costs next to nothing.
//!
//! A feed only ever points at this repository's release downloads, and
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
//! When GitHub gives no usable feed (it can't be reached, answers with an
//! error, or with something that isn't a feed or isn't signed), the same
//! signed feed is read from the second place (`second_place.rs`) and held to
//! the same rules. Not when GitHub says that nothing changed, or serves a
//! signed feed that isn't news.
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
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use nectarlink_feed_signature::{self as signature, Freshness, PublicKeys, Stamp};
use serde::Deserialize;

use crate::{
    http::{Fresh, Http},
    second_place,
    version::{self, Channel},
};

/// Where the feeds are: `<FEEDS><channel>.sig.json`.
const FEEDS: &str = "https://raw.githubusercontent.com/thtbee/nectarlink/channels/";
/// The only place a feed's files may come from.
pub const RELEASE_DOWNLOADS: &str = "https://github.com/thtbee/nectarlink/releases/download/";
/// Release notes live on the repository's own pages.
const NOTES: &str = "https://github.com/thtbee/nectarlink/";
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
    /// GitHub gave no usable feed the last time one was read, and the second place did.
    second_gave: AtomicBool,
}

impl Kept {
    const fn new(file: fn() -> Option<PathBuf>) -> Kept {
        Kept {
            cache: Mutex::new(None),
            highest: Mutex::new(None),
            file,
            signed: Mutex::new(None),
            second_gave: AtomicBool::new(false),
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
    if !feed.notes.starts_with(NOTES) {
        feed.notes = format!("{NOTES}releases");
    }
    feed.oldest_ok = crate::previous::believable(feed.oldest_ok.filter(|v| v.len() <= 64), &feed.version);
    feed.name = feed.name.filter(|n| n.len() <= 64 && !n.chars().any(char::is_control));
    feed.files.retain(|f| {
        is_plain_name(&f.name)
            && f.url.starts_with(RELEASE_DOWNLOADS)
            && !f.url[RELEASE_DOWNLOADS.len()..].contains("..")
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

/// The channel's feed, from GitHub or, when that doesn't give one, from the
/// second place ([`second_place`]). `Ok(None)`: none is published (yet), or
/// the one GitHub served is too old. For an older copy than one already taken
/// it's that one ([`last_taken`]). Errors are network trouble or
/// a feed that isn't one, or isn't signed, at both. `again` is one check's: its
/// next feed doesn't wait for a second place that was just out of reach.
pub fn fetch(channel: Channel, http: Http, again: &mut Again) -> Result<Option<Feed>, String> {
    fetch_from(&Web { http, soon: again.soon }, channel, signature::PINNED, &KEPT, again)
}

/// What a check that reads more than one feed knows about the places.
/// A new one for each check: nothing about them is kept.
#[derive(Debug, Default)]
pub struct Again {
    /// Give up on a place that doesn't answer within seconds, and don't ask it for the next feed.
    soon: bool,
    github_out_of_reach: bool,
    second_out_of_reach: bool,
    answered: bool,
}

impl Again {
    /// For a check somebody waits for, which has another way when neither place answers.
    pub fn soon() -> Again {
        Again { soon: true, ..Again::default() }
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
    fn github(&self, url: &str, etag: Option<&str>) -> Result<Fresh, String>;
    fn second(&self, url: &str) -> Result<Vec<u8>, String>;
}

struct Web {
    http: Http,
    soon: bool,
}

impl Places for Web {
    fn github(&self, url: &str, etag: Option<&str>) -> Result<Fresh, String> {
        if self.soon {
            // Without redirects: the feed's address has none, and the usual way follows them.
            let body = (self.http.get_direct)(url, signature::MAX_ENVELOPE)?;
            return Ok(Fresh::Changed { body, etag: None });
        }
        (self.http.get_fresh)(url, signature::MAX_ENVELOPE, etag)
    }

    fn second(&self, url: &str) -> Result<Vec<u8>, String> {
        (self.http.get_direct)(url, signature::MAX_ENVELOPE)
    }
}

const NOT_FOUND: &str = "HTTP 404";

fn fetch_from(
    places: &dyn Places,
    channel: Channel,
    keys: &[PublicKeys<'_>],
    kept: &Kept,
    again: &mut Again,
) -> Result<Option<Feed>, String> {
    let github = from_github(places, channel, keys, kept, again);
    if github.is_ok() {
        kept.second_gave.store(false, Ordering::Relaxed);
    }
    let github = match github {
        Ok(Taken::News(feed)) => return Ok(Some(feed)),
        Ok(Taken::OlderCopy) => return last_taken(kept, channel),
        Ok(Taken::TooOld) => return Ok(None),
        Err(e) => e,
    };
    if again.second_out_of_reach {
        return Err(github);
    }
    match from_second(places, channel, keys, kept, again) {
        Ok(feed) => {
            kept.second_gave.store(true, Ordering::Relaxed);
            tracing::info!(
                channel = channel.as_str(),
                error = github,
                "GitHub gave no feed; the second place did"
            );
            Ok(Some(feed))
        }
        // Neither has one: none is published.
        Err(e) if e == NOT_FOUND && github == NOT_FOUND => Ok(None),
        Err(e) => Err(format!("GitHub: {github}; second place: {e}")),
    }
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

/// The second place's feed, held to all that GitHub's is. One that isn't news
/// is an error here: GitHub failed, so nobody knows whether there's an update.
/// It never gets into the cache, whose ETags are GitHub's.
fn from_second(
    places: &dyn Places,
    channel: Channel,
    keys: &[PublicKeys<'_>],
    kept: &Kept,
    again: &mut Again,
) -> Result<Feed, String> {
    let answer = places.second(&second_place::feed_url(channel));
    let answered = answer.as_ref().map_or_else(|e| reached(e), |_| true);
    again.second_out_of_reach = !answered;
    again.answered |= answered;
    let body = answer?;
    let (feed, stamp) = read_signed(&body, channel, keys)?;
    let Taken::News(feed) = take(kept, channel, feed, stamp) else {
        return Err("feed: older than one already read, or too old".into());
    };
    keep_signed(kept, channel, &body, &feed, stamp);
    Ok(feed)
}

fn keep_signed(kept: &Kept, channel: Channel, body: &[u8], feed: &Feed, stamp: Stamp) {
    let mut signed = kept.signed.lock().unwrap_or_else(|e| e.into_inner());
    signed.get_or_insert_default().insert(channel, (body.to_vec(), feed.clone(), stamp));
}

/// Whether the last feed read came from the second place, as GitHub gave none.
pub fn second_gave_last() -> bool {
    KEPT.second_gave.load(Ordering::Relaxed)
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
            FeedFile { name: "..\\setup.exe".into(), ..good.clone() },
            FeedFile { sha256: "xyz".into(), ..good.clone() },
            good,
        ];
        f.notes = "https://evil.example/notes".into();
        let checked = validated(f, Channel::Nightly).unwrap();
        assert_eq!(checked.files.len(), 1);
        assert!(checked.notes.starts_with(NOTES));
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
            r#"{{"schema":1,"channel":"stable","version":"{version}","notes":"{NOTES}releases","files":[],"seq":{seq},"signed_at":{seq}}}"#
        )
    }

    /// GitHub's answer to a check with this ETag.
    type GithubAnswer<'a> = Box<dyn Fn(Option<&str>) -> Result<Fresh, String> + 'a>;

    /// What each place answers, and who was asked.
    struct Fake<'a> {
        github: GithubAnswer<'a>,
        second: Box<dyn Fn() -> Result<Vec<u8>, String> + 'a>,
        asked: std::cell::RefCell<Vec<String>>,
    }

    impl<'a> Fake<'a> {
        fn new(
            github: impl Fn(Option<&str>) -> Result<Fresh, String> + 'a,
            second: impl Fn() -> Result<Vec<u8>, String> + 'a,
        ) -> Fake<'a> {
            Fake { github: Box::new(github), second: Box::new(second), asked: Default::default() }
        }

        fn check(&self, keys: &[PublicKeys<'_>], kept: &Kept) -> Result<Option<String>, String> {
            fetch_from(self, Channel::Stable, keys, kept, &mut Again::default())
                .map(|feed| feed.map(|feed| feed.version))
        }

        fn second_asked(&self) -> usize {
            self.asked
                .borrow()
                .iter()
                .filter(|url| url.starts_with("https://downloads.nectarlink.org/"))
                .count()
        }
    }

    impl Places for Fake<'_> {
        fn github(&self, url: &str, etag: Option<&str>) -> Result<Fresh, String> {
            self.asked.borrow_mut().push(url.into());
            (self.github)(etag)
        }

        fn second(&self, url: &str) -> Result<Vec<u8>, String> {
            self.asked.borrow_mut().push(url.into());
            (self.second)()
        }
    }

    fn changed(body: &str, etag: Option<&str>) -> Result<Fresh, String> {
        Ok(Fresh::Changed { body: body.into(), etag: etag.map(str::to_owned) })
    }

    #[test]
    fn the_second_place_isnt_asked_when_github_answers() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let now = unix_now();
        let new = key.seal(&feed_text("0.1.8", now)).unwrap();
        let kept = Kept::new(|| None);
        let places = Fake::new(
            |etag| if etag == Some("one") { Ok(Fresh::NotModified) } else { changed(&new, Some("one")) },
            || panic!("asked the second place"),
        );
        assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())));
        assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())), "not modified");
        assert_eq!(
            places.asked.borrow().as_slice(),
            [format!("{FEEDS}stable.sig.json"), format!("{FEEDS}stable.sig.json")]
        );
        // An older feed served again, and one signed long ago, are GitHub's answer too.
        let old = key.seal(&feed_text("0.1.7", now - 60)).unwrap();
        let places = Fake::new(|_| changed(&old, None), || panic!("asked the second place"));
        assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())), "what was taken stands");
        let stale = key.seal(&feed_text("0.1.7", now - 200 * DAY)).unwrap();
        let places = Fake::new(|_| changed(&stale, None), || panic!("asked the second place"));
        assert_eq!(places.check(&keys, &Kept::new(|| None)), Ok(None));
    }

    #[test]
    fn the_second_place_is_asked_when_github_has_no_usable_feed() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let new = key.seal(&feed_text("0.1.8", unix_now())).unwrap();
        let (other, ..) = self::key();
        let forged = other.seal(&feed_text("9.9.9", unix_now())).unwrap();
        let github: [Result<Fresh, String>; 9] = [
            Err("connect: could not resolve".into()),
            Err("receive: timed out".into()),
            Err("HTTP 404".into()),
            Err("HTTP 429".into()),
            Err("HTTP 503".into()),
            Err("HTTP 301".into()),
            changed("<html>moved</html>", None),
            changed(&feed_text("9.9.9", unix_now()), None),
            changed(&forged, Some("theirs")),
        ];
        for answer in &github {
            let kept = Kept::new(|| None);
            let places = Fake::new(
                |_| match answer {
                    Ok(Fresh::Changed { body, etag }) => {
                        Ok(Fresh::Changed { body: body.clone(), etag: etag.clone() })
                    }
                    Ok(Fresh::NotModified) => Ok(Fresh::NotModified),
                    Err(e) => Err(e.clone()),
                },
                || Ok(new.clone().into_bytes()),
            );
            assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())), "{answer:?}");
            assert_eq!(
                places.asked.borrow().as_slice(),
                [
                    format!("{FEEDS}stable.sig.json"),
                    "https://downloads.nectarlink.org/channels/stable.sig.json".to_owned()
                ]
            );
            // Nothing is kept of where it came from: GitHub is asked again, without an ETag.
            assert!(kept.cache.lock().unwrap().is_none());
        }
    }

    #[test]
    fn the_second_place_is_held_to_the_same_rules() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let now = unix_now();
        let seal = |version: &str, seq| key.seal(&feed_text(version, seq)).unwrap();
        let (new, old, stale) = (seal("0.1.8", now), seal("0.1.7", now - 60), seal("0.1.7", now - 200 * DAY));
        let (other, ..) = self::key();
        let forged = other.seal(&feed_text("9.9.9", now)).unwrap();
        let changed_feed = new.replace("0.1.8", "9.9.9");
        let kept = Kept::new(|| None);
        let up = Fake::new(|_| changed(&new, None), || panic!("asked the second place"));
        assert_eq!(up.check(&keys, &kept), Ok(Some("0.1.8".into())));
        // An older one than GitHub gave before, one signed too long ago, one of another key's, a
        // changed one, an unsigned one, and none at all.
        for (body, new_here) in [
            (old, false),
            (stale, true),
            (forged, true),
            (changed_feed, true),
            (feed_text("9.9.9", now), true),
            ("<html></html>".to_owned(), true),
        ] {
            let places = Fake::new(|_| Err("HTTP 503".into()), || Ok(body.clone().into_bytes()));
            let fresh = Kept::new(|| None);
            let failed = places.check(&keys, if new_here { &fresh } else { &kept });
            assert!(
                failed.as_ref().is_err_and(|e| e.starts_with("GitHub: HTTP 503; second place: feed: ")),
                "{failed:?}"
            );
        }
        // And what it does give counts for GitHub's next answer.
        let kept = Kept::new(|| None);
        let places = Fake::new(|_| Err("HTTP 503".into()), || Ok(new.clone().into_bytes()));
        assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())));
        let old = seal("0.1.7", now - 60);
        let places = Fake::new(|_| changed(&old, None), || panic!("asked the second place"));
        assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())));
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
            Fake::new(move |_| changed(&body, Some(etag)), || panic!("asked the second place"))
        };
        let kept = Kept::new(|| None);
        assert_eq!(serves(&new, "new").check(&keys, &kept), Ok(Some("0.1.8".into())));
        for _ in 0..2 {
            assert_eq!(serves(&old, "old").check(&keys, &kept), Ok(Some("0.1.8".into())));
        }
        // GitHub is still asked for what changed since the good one, not since the older copy.
        let places = Fake::new(
            |etag| if etag == Some("new") { Ok(Fresh::NotModified) } else { panic!("asked with {etag:?}") },
            || panic!("asked the second place"),
        );
        assert_eq!(places.check(&keys, &kept), Ok(Some("0.1.8".into())));
        // After a restart only the highest `seq` is known: a failed check, never "nothing newer".
        let kept = Kept::new(|| None);
        *kept.highest.lock().unwrap() = Some(HashMap::from([(Channel::Stable, now)]));
        assert!(serves(&old, "old").check(&keys, &kept).is_err());
        assert_eq!(serves(&new, "new").check(&keys, &kept), Ok(Some("0.1.8".into())));
        // A withdrawn release is a newer feed that names an older version.
        let withdrawn = key.seal(&feed_text("0.1.7", now + 60)).unwrap();
        assert_eq!(serves(&withdrawn, "gone").check(&keys, &kept), Ok(Some("0.1.7".into())));
    }

    #[test]
    fn both_failing_is_an_error_unless_neither_has_a_feed() {
        let kept = Kept::new(|| None);
        let places = Fake::new(|_| Err("HTTP 404".into()), || Err("HTTP 404".into()));
        assert_eq!(places.check(&[], &kept), Ok(None));
        let places = Fake::new(|_| Err("HTTP 404".into()), || Err("HTTP 503".into()));
        assert_eq!(places.check(&[], &kept), Err("GitHub: HTTP 404; second place: HTTP 503".into()));
    }

    #[test]
    fn a_check_without_internet_waits_for_the_second_place_once() {
        let kept = Kept::new(|| None);
        let offline = Fake::new(|_| Err("connect: no route".into()), || Err("connect: no route".into()));
        let mut again = Again::default();
        for channel in [Channel::Stable, Channel::Nightly] {
            assert!(fetch_from(&offline, channel, &[], &kept, &mut again).is_err());
        }
        assert_eq!(offline.second_asked(), 1);
        // The next check asks again, and one that answered with an error is asked for each feed.
        assert!(fetch_from(&offline, Channel::Stable, &[], &kept, &mut Again::default()).is_err());
        assert_eq!(offline.second_asked(), 2);
        let broken = Fake::new(|_| Err("connect: no route".into()), || Err("HTTP 503".into()));
        let mut again = Again::default();
        for channel in [Channel::Stable, Channel::Nightly] {
            assert!(fetch_from(&broken, channel, &[], &kept, &mut again).is_err());
        }
        assert_eq!(broken.second_asked(), 2);
    }

    #[test]
    fn a_check_that_cant_wait_asks_a_place_out_of_reach_once() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let check = |places: &Fake<'_>, mut again: Again| {
            let kept = Kept::new(|| None);
            let found = [Channel::Nightly, Channel::Stable]
                .map(|channel| fetch_from(places, channel, &keys, &kept, &mut again).is_ok());
            let second = places.second_asked();
            (found, places.asked.borrow().len() - second, second, again.answered())
        };
        let offline = || Fake::new(|_| Err("connect: no route".into()), || Err("connect: no route".into()));
        assert_eq!(check(&offline(), Again::soon()), ([false; 2], 1, 1, false));
        assert_eq!(check(&offline(), Again::default()), ([false; 2], 2, 1, false));
        // Only GitHub is out of reach: the second place still gives each feed.
        let new = key.seal(&feed_text("0.1.8", unix_now())).unwrap();
        let places = Fake::new(|_| Err("connect: no route".into()), || Ok(new.clone().into_bytes()));
        assert_eq!(check(&places, Again::soon()), ([false, true], 1, 2, true));
        // An error is an answer, and says nothing about the next feed.
        let places = Fake::new(|_| Err("HTTP 503".into()), || Err("HTTP 503".into()));
        assert_eq!(check(&places, Again::soon()), ([false; 2], 2, 2, true));
    }

    #[test]
    fn a_check_knows_whether_either_place_answered() {
        let (key, ed25519, ml_dsa_65) = key();
        let keys = [PublicKeys { id: "test", ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 }];
        let new = key.seal(&feed_text("0.1.8", unix_now())).unwrap();
        let no_route = || Err::<Fresh, String>("connect: no route".into());
        let answered = |github: &dyn Fn() -> Result<Fresh, String>, second: Result<&str, &str>| {
            let places = Fake::new(|_| github(), || second.map(Into::into).map_err(Into::into));
            let mut again = Again::default();
            let _ = fetch_from(&places, Channel::Stable, &keys, &Kept::new(|| None), &mut again);
            again.answered()
        };
        assert!(!answered(&no_route, Err("receive: timed out")));
        // A proxy that wants a sign-in isn't either place.
        assert!(!answered(&|| Err("HTTP 407".into()), Err("HTTP 407")));
        assert!(answered(&no_route, Err("HTTP 503")));
        assert!(answered(&|| Err("HTTP 503".into()), Err("connect: no route")));
        assert!(answered(&|| changed("<html></html>", None), Err("connect: no route")));
        assert!(answered(&no_route, Ok("<html></html>")));
        assert!(answered(&no_route, Ok(new.as_str())));
        assert!(answered(&|| changed(&new, None), Err("connect: no route")));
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
        let from_github = Fake::new(|_| changed(&new, Some("one")), || panic!("asked the second place"));
        let from_second = Fake::new(|_| Err("HTTP 503".into()), || Ok(new.clone().into_bytes()));
        for places in [from_github, from_second] {
            let kept = Kept::new(|| None);
            assert_eq!(signed_in(&kept, name, &sha256), None);
            places.check(&keys, &kept).unwrap();
            let second_gave = || kept.second_gave.load(Ordering::Relaxed);
            assert_eq!(second_gave(), places.second_asked() > 0);
            assert_eq!(signed_in(&kept, name, &sha256).as_deref(), Some(new.as_bytes()));
            assert_eq!(signed_in(&kept, name, &"cd".repeat(32)), None, "another file");
            assert_eq!(signed_in(&kept, "Nectarlink-0.1.9-x64-setup.exe", &sha256), None);
            // One that's refused takes nothing's place.
            let old = Fake::new(|_| changed(&replayed, None), || panic!("asked the second place"));
            assert_eq!(old.check(&keys, &kept), Ok(Some("0.1.8".into())));
            assert_eq!(signed_in(&kept, name, &sha256).as_deref(), Some(new.as_bytes()));
            assert!(!second_gave(), "GitHub answers again");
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
