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
//! hand out an older signed one again; a feed signed longer ago than the
//! channel's limit reads as "no update known". Feeds signed before these
//! existed have neither and are read as before.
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

use std::{collections::HashMap, path::Path, sync::Mutex};

use nectarlink_feed_signature::{self as signature, Freshness, PublicKeys, Stamp};
use serde::Deserialize;

use crate::version::{self, Channel};

/// What a conditional GET found.
#[derive(Debug, PartialEq, Eq)]
pub enum Fresh {
    /// The same as the copy with that ETag.
    NotModified,
    /// New content, and its ETag when the server gave one.
    Changed { body: Vec<u8>, etag: Option<String> },
}

/// Fetches a URL unless it's unchanged since the ETag, up to a number of bytes.
pub type Get<'a> = &'a dyn Fn(&str, usize, Option<&str>) -> Result<Fresh, String>;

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
    /// a PC doesn't go back below it. Feeds before 0.1.8 have none.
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

/// The last copy of each feed, its stamp and its ETag, for conditional checks.
static CACHE: Mutex<Option<HashMap<Channel, Cached>>> = Mutex::new(None);
/// The highest `seq` taken for each channel; loaded from [`SEQ_FILE`] on
/// first use.
static HIGHEST: Mutex<Option<HashMap<Channel, u64>>> = Mutex::new(None);
/// Where the app keeps [`HIGHEST`], in its data folder. The updater (no data
/// folder of its own) keeps it in memory only: it installs nothing older than
/// what runs anyway.
pub const SEQ_FILE: &str = "feed-seq.json";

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

/// A feed that may be read, or `None` (with a log line) for one that isn't
/// news: a replay, or signed too long ago. Neither is an error, so a check
/// never fails over one.
fn take(channel: Channel, feed: Feed, stamp: Stamp, seq_file: Option<&Path>) -> Option<Feed> {
    let mut highest = HIGHEST.lock().unwrap_or_else(|e| e.into_inner());
    let highest = highest.get_or_insert_with(|| {
        seq_file
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map_or_else(HashMap::new, |text| parse_highest(&text))
    });
    let (verdict, changed) = judge(highest, channel, stamp, unix_now());
    if changed
        && let Some(path) = seq_file
        && let Err(e) = std::fs::write(path, highest_text(highest))
    {
        tracing::debug!(error = %e, "couldn't keep the feed's sequence");
    }
    match verdict {
        Freshness::Fresh => Some(feed),
        Freshness::Replayed { seq, highest } => {
            tracing::warn!(
                channel = channel.as_str(),
                seq,
                highest,
                "refused the feed: it's older than one already read"
            );
            None
        }
        Freshness::Stale { days } => {
            tracing::info!(
                channel = channel.as_str(),
                days,
                "the feed was signed too long ago; no update known"
            );
            None
        }
    }
}

/// The channel's feed, read with `get`; [`SEQ_FILE`] is at `seq_file`. `Ok(None)`: none is published (yet), or the one
/// served isn't news ([`take`]). Errors are network trouble or a feed that
/// isn't one, or isn't signed.
pub fn fetch(channel: Channel, seq_file: Option<&Path>, get: Get<'_>) -> Result<Option<Feed>, String> {
    let url = format!("{FEEDS}{}.sig.json", channel.as_str());
    let cached =
        CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|c| c.get(&channel).cloned());
    match get(&url, signature::MAX_ENVELOPE, cached.as_ref().map(|(etag, ..)| etag.as_str())) {
        // Judged again: a feed that sat unchanged may have grown stale.
        Ok(Fresh::NotModified) => {
            Ok(cached.and_then(|(_, feed, stamp)| take(channel, feed, stamp, seq_file)))
        }
        Ok(Fresh::Changed { body, etag }) => {
            let (feed, stamp) = read_signed(&body, channel, signature::PINNED)?;
            let Some(feed) = take(channel, feed, stamp, seq_file) else { return Ok(None) };
            let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
            let cache = cache.get_or_insert_default();
            match etag {
                Some(etag) => cache.insert(channel, (etag, feed.clone(), stamp)),
                None => cache.remove(&channel),
            };
            Ok(Some(feed))
        }
        Err(e) if e == "HTTP 404" => Ok(None),
        Err(e) => Err(e),
    }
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
