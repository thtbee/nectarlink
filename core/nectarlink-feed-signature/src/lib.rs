// SPDX-License-Identifier: MPL-2.0
//! Signed update feeds.
//!
//! Each channel's feed (`desktop/update/src/feed.rs`) lists the files of the
//! newest build with their SHA-256, so whoever can change the feed decides
//! what the apps install. The release workflows therefore also publish the
//! feed signed, as `<channel>.sig.json` beside it:
//!
//! ```json
//! { "v": 1, "key": "2026-12", "feed": "<the feed's exact text>",
//!   "ed25519": "<base64>", "ml_dsa_65": "<base64>" }
//! ```
//!
//! Both signatures cover the same message (see [`message`]) and both must
//! hold against a key built into the app ([`PINNED`]): Ed25519 is the
//! long-proven one, ML-DSA-65 (FIPS 204) the one a quantum computer can't
//! forge. Feed and signatures travel in one file, so a cache can never pair
//! a new feed with an old signature.
//!
//! The private key never touches the apps or the repository: it's a GitHub
//! secret the workflows read (see the `nectarlink-feed-signature` tool).
//!
//! The feed itself says when it was signed (see [`Stamp`]), so whoever
//! serves it can't hand out an older one than an install already took, and
//! one that has sat too long reads as "no update known" ([`freshness`]).

use std::fmt;

use aws_lc_rs::{
    rand::{SecureRandom, SystemRandom},
    signature::{self, Ed25519KeyPair, KeyPair, ML_DSA_65_SIGNING, PqdsaKeyPair, UnparsedPublicKey},
};
use data_encoding::BASE64;
use serde::{Deserialize, Serialize};

/// The envelope format this version writes and reads.
pub const FORMAT: u32 = 1;
/// A signed feed is a few KB; anything near this is not one.
pub const MAX_ENVELOPE: usize = 64 * 1024;
/// Keeps these signatures from meaning anything anywhere else.
const CONTEXT: &[u8] = b"nectarlink-update-feed-v1";
const SECRET_PREFIX: &str = "nectarlink-feed-key-v1";
const SEED: usize = 32;

/// A signing key's public halves, base64.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicKeys<'a> {
    /// Names the key in an envelope, so a new key can join before the old
    /// one is retired.
    pub id: &'a str,
    pub ed25519: &'a str,
    pub ml_dsa_65: &'a str,
}

/// The keys feeds may be signed with. The release workflows sign with the
/// first; the backup's secret is only kept offline, so if the first is lost,
/// feeds move to the backup without waiting for an app update. A key that
/// leaks stays trusted by every install until a release that drops it
/// reaches it, so then that release comes first, signed with the backup.
pub const PINNED: &[PublicKeys<'static>] = &[
    PublicKeys {
        id: "2026-12",
        ed25519: "C7IJnhqE+OpKxiOa7uyMo9Sk3b3ow/dMFa7cIadXtn0=",
        ml_dsa_65: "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",
    },
    PublicKeys {
        id: "2026-12-backup",
        ed25519: "AN+bhkahI/ACp5ano5Aijhd9m3lYZoH1EuAmtpR3ObE=",
        ml_dsa_65: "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",
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Not a signed feed this version reads.
    Malformed(&'static str),
    /// Signed with a key this app doesn't know.
    UnknownKey(String),
    /// A signature doesn't hold: the feed was changed or forged.
    BadSignature,
    /// A key (pinned or secret) isn't one.
    Key(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(what) => write!(f, "not a signed feed: {what}"),
            Self::UnknownKey(id) => write!(f, "signed with an unknown key ({id})"),
            Self::BadSignature => f.write_str("the feed's signature doesn't match"),
            Self::Key(what) => write!(f, "bad key: {what}"),
        }
    }
}

impl std::error::Error for Error {}

/// Format 1. Anything else in it is refused: a change bumps `v`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    v: u32,
    key: String,
    feed: String,
    ed25519: String,
    ml_dsa_65: String,
}

/// What both signatures cover: the context, the key's name and the feed.
fn message(key: &str, feed: &str) -> Vec<u8> {
    let mut message = Vec::with_capacity(CONTEXT.len() + key.len() + feed.len() + 2);
    message.extend_from_slice(CONTEXT);
    message.push(0);
    message.extend_from_slice(key.as_bytes());
    message.push(0);
    message.extend_from_slice(feed.as_bytes());
    message
}

fn is_key_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The feed inside a signed envelope, once both signatures hold against a
/// [`PINNED`] key.
pub fn open(envelope: &[u8]) -> Result<String, Error> {
    open_with(envelope, PINNED)
}

/// [`open`], against `keys`.
pub fn open_with(envelope: &[u8], keys: &[PublicKeys<'_>]) -> Result<String, Error> {
    if envelope.len() > MAX_ENVELOPE {
        return Err(Error::Malformed("too large"));
    }
    let envelope: Envelope = serde_json::from_slice(envelope).map_err(|_| Error::Malformed("not JSON"))?;
    if envelope.v != FORMAT {
        return Err(Error::Malformed("an unknown format"));
    }
    let key = keys.iter().find(|k| k.id == envelope.key).ok_or_else(|| {
        Error::UnknownKey(envelope.key.chars().filter(|c| !c.is_control()).take(32).collect())
    })?;
    let ed25519 =
        BASE64.decode(envelope.ed25519.as_bytes()).map_err(|_| Error::Malformed("Ed25519 signature"))?;
    let ml_dsa_65 =
        BASE64.decode(envelope.ml_dsa_65.as_bytes()).map_err(|_| Error::Malformed("ML-DSA-65 signature"))?;
    let ed25519_key = BASE64.decode(key.ed25519.as_bytes()).map_err(|_| Error::Key("Ed25519 public key"))?;
    let ml_dsa_65_key =
        BASE64.decode(key.ml_dsa_65.as_bytes()).map_err(|_| Error::Key("ML-DSA-65 public key"))?;
    let message = message(&envelope.key, &envelope.feed);
    UnparsedPublicKey::new(&signature::ED25519, &ed25519_key)
        .verify(&message, &ed25519)
        .map_err(|_| Error::BadSignature)?;
    UnparsedPublicKey::new(&signature::ML_DSA_65, &ml_dsa_65_key)
        .verify(&message, &ml_dsa_65)
        .map_err(|_| Error::BadSignature)?;
    Ok(envelope.feed)
}

/// How long a stable feed stays news: releases can legitimately be months
/// apart.
pub const STABLE_MAX_AGE: u64 = 180 * 24 * 3600;
/// How long a nightly (or any other) feed stays news: nightlies come every
/// few days.
pub const NIGHTLY_MAX_AGE: u64 = 60 * 24 * 3600;

/// When a feed was signed, from the feed's own JSON (`"seq"` and
/// `"signed_at"`, Unix seconds), so both signatures cover it. Feeds signed
/// before these existed have neither, and are read as before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stamp {
    /// Only grows from one feed of a channel to the next: the publish time,
    /// so a workflow needs no state to make one.
    pub seq: Option<u64>,
    /// When it was signed.
    pub signed_at: Option<u64>,
}

impl Stamp {
    /// The stamp in an opened feed's text. Anything that isn't a whole
    /// number of seconds counts as missing.
    pub fn of(feed: &str) -> Self {
        let Ok(serde_json::Value::Object(json)) = serde_json::from_str(feed) else {
            return Self::default();
        };
        Self {
            seq: json.get("seq").and_then(serde_json::Value::as_u64),
            signed_at: json.get("signed_at").and_then(serde_json::Value::as_u64),
        }
    }
}

/// What a feed's stamp says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    /// News: read it, and remember its `seq` (if it has one) as the
    /// channel's highest.
    Fresh,
    /// Older than a feed this install already took for the channel: someone
    /// is serving an old one again. Refused.
    Replayed { seq: u64, highest: u64 },
    /// Signed longer ago than the channel's limit: read as "no update
    /// known", never as an error. Its `seq` still counts as seen.
    Stale { days: u64 },
}

/// The limit for `channel` (`"stable"`, `"nightly"`).
pub fn max_age(channel: &str) -> u64 {
    if channel == "stable" { STABLE_MAX_AGE } else { NIGHTLY_MAX_AGE }
}

/// Judges a feed's stamp against the highest `seq` this install took for
/// the channel before, at `now` (Unix seconds). A feed without a `seq` is
/// accepted only before any stamped feed has been seen for the channel; a
/// feed without a `signed_at` passes the age check, and a clock behind the
/// signer's makes nothing stale.
pub fn freshness(stamp: Stamp, highest: Option<u64>, now: u64, max_age: u64) -> Freshness {
    if let Some(highest) = highest {
        match stamp.seq {
            Some(seq) if seq < highest => return Freshness::Replayed { seq, highest },
            None => return Freshness::Replayed { seq: 0, highest },
            Some(_) => {}
        }
    }
    match stamp.signed_at {
        Some(signed_at) if now.saturating_sub(signed_at) > max_age => {
            Freshness::Stale { days: (now - signed_at) / (24 * 3600) }
        }
        _ => Freshness::Fresh,
    }
}

/// What the channel's highest `seq` becomes after a feed that wasn't
/// [`Freshness::Replayed`].
pub fn highest_after(stamp: Stamp, highest: Option<u64>) -> Option<u64> {
    match (stamp.seq, highest) {
        (Some(seq), Some(highest)) => Some(seq.max(highest)),
        (seq, highest) => seq.or(highest),
    }
}

/// A signing key: two 32-byte seeds, one per algorithm, kept as a single
/// line of text (`nectarlink-feed-key-v1:<id>:<base64>`).
pub struct SigningKey {
    id: String,
    ed25519: Ed25519KeyPair,
    ml_dsa_65: PqdsaKeyPair,
}

impl fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SigningKey").field("id", &self.id).finish_non_exhaustive()
    }
}

impl SigningKey {
    /// A new key named `id`, and its secret line. The line is the only copy.
    pub fn generate(id: &str) -> Result<(Self, String), Error> {
        if !is_key_id(id) {
            return Err(Error::Key("the name takes letters, digits and dashes, up to 32"));
        }
        let mut seeds = [0u8; 2 * SEED];
        SystemRandom::new().fill(&mut seeds).map_err(|_| Error::Key("no randomness"))?;
        let line = format!("{SECRET_PREFIX}:{id}:{}", BASE64.encode(&seeds));
        let key = Self::from_seeds(id, &seeds);
        seeds.fill(0);
        Ok((key?, line))
    }

    /// The key in a secret line.
    pub fn parse(line: &str) -> Result<Self, Error> {
        let mut parts = line.trim().splitn(3, ':');
        let (Some(SECRET_PREFIX), Some(id), Some(seeds)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(Error::Key("not a NectarLink feed key"));
        };
        if !is_key_id(id) {
            return Err(Error::Key("a key name"));
        }
        let mut seeds = BASE64.decode(seeds.as_bytes()).map_err(|_| Error::Key("the seeds' encoding"))?;
        let key = if seeds.len() == 2 * SEED {
            Self::from_seeds(id, &seeds)
        } else {
            Err(Error::Key("the seeds' length"))
        };
        seeds.fill(0);
        key
    }

    fn from_seeds(id: &str, seeds: &[u8]) -> Result<Self, Error> {
        let (ed25519, ml_dsa_65) = seeds.split_at(SEED);
        Ok(Self {
            id: id.to_owned(),
            ed25519: Ed25519KeyPair::from_seed_unchecked(ed25519).map_err(|_| Error::Key("Ed25519 seed"))?,
            ml_dsa_65: PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, ml_dsa_65)
                .map_err(|_| Error::Key("ML-DSA-65 seed"))?,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// The public halves, base64, for [`PINNED`].
    pub fn public_keys(&self) -> (String, String) {
        (
            BASE64.encode(self.ed25519.public_key().as_ref()),
            BASE64.encode(self.ml_dsa_65.public_key().as_ref()),
        )
    }

    /// `feed`, signed: the envelope to publish as `<channel>.sig.json`.
    pub fn seal(&self, feed: &str) -> Result<String, Error> {
        let message = message(&self.id, feed);
        let ed25519 = self.ed25519.sign(&message);
        let mut ml_dsa_65 = vec![0u8; ML_DSA_65_SIGNING.signature_len()];
        let len = self
            .ml_dsa_65
            .sign(&message, &mut ml_dsa_65)
            .map_err(|_| Error::Key("ML-DSA-65 signing failed"))?;
        ml_dsa_65.truncate(len);
        let envelope = Envelope {
            v: FORMAT,
            key: self.id.clone(),
            feed: feed.to_owned(),
            ed25519: BASE64.encode(ed25519.as_ref()),
            ml_dsa_65: BASE64.encode(&ml_dsa_65),
        };
        let mut text =
            serde_json::to_string_pretty(&envelope).map_err(|_| Error::Malformed("unserializable"))?;
        text.push('\n');
        if text.len() > MAX_ENVELOPE {
            return Err(Error::Malformed("too large"));
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = "{\"schema\":1,\"channel\":\"nightly\",\"version\":\"0.1.7-nightly.1\"}\n";

    fn key(id: &str) -> (SigningKey, String, String) {
        let (key, _) = SigningKey::generate(id).unwrap();
        let (ed, ml) = key.public_keys();
        (key, ed, ml)
    }

    fn rewrite(envelope: &str, field: &str, value: serde_json::Value) -> Vec<u8> {
        let mut json: serde_json::Value = serde_json::from_str(envelope).unwrap();
        json[field] = value;
        serde_json::to_vec(&json).unwrap()
    }

    #[test]
    fn a_sealed_feed_opens_to_its_exact_text() {
        let (key, ed, ml) = key("2026-12");
        let keys = [PublicKeys { id: "2026-12", ed25519: &ed, ml_dsa_65: &ml }];
        let envelope = key.seal(FEED).unwrap();
        assert_eq!(open_with(envelope.as_bytes(), &keys).unwrap(), FEED);
        assert!(envelope.len() < 16 * 1024, "{} bytes", envelope.len());
    }

    #[test]
    fn an_envelope_with_more_in_it_is_refused() {
        let (key, ed, ml) = key("k1");
        let keys = [PublicKeys { id: "k1", ed25519: &ed, ml_dsa_65: &ml }];
        let envelope = key.seal(FEED).unwrap();
        let more = rewrite(&envelope, "expires", "2027-01-01".into());
        assert_eq!(open_with(&more, &keys), Err(Error::Malformed("not JSON")));
    }

    #[test]
    fn a_changed_feed_or_signature_is_refused() {
        let (key, ed, ml) = key("k1");
        let keys = [PublicKeys { id: "k1", ed25519: &ed, ml_dsa_65: &ml }];
        let envelope = key.seal(FEED).unwrap();
        let changed = rewrite(&envelope, "feed", FEED.replace("nightly.1", "nightly.9").into());
        assert_eq!(open_with(&changed, &keys), Err(Error::BadSignature));

        // Each signature counts on its own: the other one holding isn't enough.
        let (other, _, _) = self::key("k1");
        let forged = other.seal(FEED).unwrap();
        let forged: serde_json::Value = serde_json::from_str(&forged).unwrap();
        for field in ["ed25519", "ml_dsa_65"] {
            let swapped = rewrite(&envelope, field, forged[field].clone());
            assert_eq!(open_with(&swapped, &keys), Err(Error::BadSignature), "{field}");
        }
    }

    #[test]
    fn only_a_pinned_key_opens_it() {
        let (key, ed, ml) = key("old");
        let (_, other_ed, other_ml) = self::key("new");
        let envelope = key.seal(FEED).unwrap();
        assert_eq!(
            open_with(
                envelope.as_bytes(),
                &[PublicKeys { id: "new", ed25519: &other_ed, ml_dsa_65: &other_ml }]
            ),
            Err(Error::UnknownKey("old".into()))
        );
        // The right name with another key's halves.
        assert_eq!(
            open_with(
                envelope.as_bytes(),
                &[PublicKeys { id: "old", ed25519: &other_ed, ml_dsa_65: &other_ml }]
            ),
            Err(Error::BadSignature)
        );
        // While a key is replaced, both are pinned.
        let both = [
            PublicKeys { id: "new", ed25519: &other_ed, ml_dsa_65: &other_ml },
            PublicKeys { id: "old", ed25519: &ed, ml_dsa_65: &ml },
        ];
        assert_eq!(open_with(envelope.as_bytes(), &both).unwrap(), FEED);
        // The name is signed too: relabelling the envelope breaks it.
        let relabelled = rewrite(&envelope, "key", "new".into());
        assert_eq!(open_with(&relabelled, &both), Err(Error::BadSignature));
    }

    #[test]
    fn what_isnt_a_signed_feed_is_refused() {
        let (key, ed, ml) = key("k");
        let keys = [PublicKeys { id: "k", ed25519: &ed, ml_dsa_65: &ml }];
        assert!(matches!(open_with(FEED.as_bytes(), &keys), Err(Error::Malformed(_))));
        assert!(matches!(open_with(b"", &keys), Err(Error::Malformed(_))));
        assert!(matches!(open_with(&vec![b' '; MAX_ENVELOPE + 1], &keys), Err(Error::Malformed(_))));
        let envelope = key.seal(FEED).unwrap();
        assert!(matches!(open_with(&rewrite(&envelope, "v", 2.into()), &keys), Err(Error::Malformed(_))));
        assert!(matches!(
            open_with(&rewrite(&envelope, "ml_dsa_65", "%%".into()), &keys),
            Err(Error::Malformed(_))
        ));
        // No pinned keys: nothing opens.
        assert!(matches!(open_with(envelope.as_bytes(), &[]), Err(Error::UnknownKey(_))));
    }

    #[test]
    fn a_secret_line_round_trips_and_never_shows() {
        let (key, line) = SigningKey::generate("2026-12").unwrap();
        assert!(line.starts_with("nectarlink-feed-key-v1:2026-12:"));
        let again = SigningKey::parse(&format!("  {line}\n")).unwrap();
        assert_eq!(again.id(), "2026-12");
        assert_eq!(again.public_keys(), key.public_keys());
        let seeds = line.rsplit(':').next().unwrap();
        assert!(!format!("{again:?}").contains(seeds));

        for bad in [
            "",
            "nectarlink-feed-key-v1:2026-12",
            "nectarlink-feed-key-v2:2026-12:AAAA",
            "nectarlink-feed-key-v1:bad id:AAAA",
            "nectarlink-feed-key-v1:k:AAAA",
            "nectarlink-feed-key-v1:k:%%%%",
        ] {
            let error = SigningKey::parse(bad).unwrap_err();
            assert!(matches!(error, Error::Key(_)), "{bad}: {error}");
        }
        assert!(SigningKey::generate("has space").is_err());
        assert!(SigningKey::generate("").is_err());
    }

    const DAY: u64 = 24 * 3600;
    const NOW: u64 = 1_800_000_000;

    #[test]
    fn a_stamp_is_read_from_the_feed_and_old_feeds_have_none() {
        let stamped = r#"{"schema":1,"seq":1799999000,"signed_at":1799999001,"later":"ignored"}"#;
        assert_eq!(Stamp::of(stamped), Stamp { seq: Some(1_799_999_000), signed_at: Some(1_799_999_001) });
        assert_eq!(Stamp::of(FEED), Stamp::default());
        // Not whole seconds, or not a feed: as if missing.
        assert_eq!(Stamp::of(r#"{"seq":"12","signed_at":-1}"#), Stamp::default());
        assert_eq!(Stamp::of(r#"{"seq":1.5}"#), Stamp::default());
        assert_eq!(Stamp::of("[1,2]"), Stamp::default());
        assert_eq!(Stamp::of(""), Stamp::default());
    }

    #[test]
    fn the_stamp_is_signed_with_the_feed() {
        let (key, ed, ml) = key("k1");
        let keys = [PublicKeys { id: "k1", ed25519: &ed, ml_dsa_65: &ml }];
        let feed = format!("{{\"schema\":1,\"seq\":{NOW},\"signed_at\":{NOW}}}\n");
        let envelope = key.seal(&feed).unwrap();
        let opened = open_with(envelope.as_bytes(), &keys).unwrap();
        assert_eq!(Stamp::of(&opened).seq, Some(NOW));
        // Moving the stamp forward breaks the signatures.
        let moved = rewrite(&envelope, "feed", feed.replace(&NOW.to_string(), &(NOW + 1).to_string()).into());
        assert_eq!(open_with(&moved, &keys), Err(Error::BadSignature));
    }

    #[test]
    fn a_feed_older_than_one_already_taken_is_a_replay() {
        let stamp = |seq| Stamp { seq: Some(seq), signed_at: Some(seq) };
        assert_eq!(
            freshness(stamp(NOW - 10), Some(NOW), NOW, NIGHTLY_MAX_AGE),
            Freshness::Replayed { seq: NOW - 10, highest: NOW }
        );
        // The same feed again (an unchanged feed, checked again) and newer ones are news.
        assert_eq!(freshness(stamp(NOW), Some(NOW), NOW, NIGHTLY_MAX_AGE), Freshness::Fresh);
        assert_eq!(freshness(stamp(NOW + 5), Some(NOW), NOW, NIGHTLY_MAX_AGE), Freshness::Fresh);
        // Nothing taken before: anything goes.
        assert_eq!(freshness(stamp(1), None, NOW, u64::MAX), Freshness::Fresh);
    }

    #[test]
    fn a_feed_signed_too_long_ago_is_stale_not_an_error() {
        let signed = |at| Stamp { seq: Some(at), signed_at: Some(at) };
        assert_eq!(max_age("stable"), STABLE_MAX_AGE);
        assert_eq!(max_age("nightly"), NIGHTLY_MAX_AGE);
        // A stable feed sits for months.
        assert_eq!(freshness(signed(NOW - 179 * DAY), None, NOW, max_age("stable")), Freshness::Fresh);
        assert_eq!(
            freshness(signed(NOW - 181 * DAY), None, NOW, max_age("stable")),
            Freshness::Stale { days: 181 }
        );
        assert_eq!(freshness(signed(NOW - 59 * DAY), None, NOW, max_age("nightly")), Freshness::Fresh);
        assert_eq!(
            freshness(signed(NOW - 61 * DAY), None, NOW, max_age("nightly")),
            Freshness::Stale { days: 61 }
        );
        // A clock behind the signer's: signed "in the future" is fresh.
        assert_eq!(freshness(signed(NOW + DAY), None, NOW, max_age("nightly")), Freshness::Fresh);
        // A replay is said before staleness.
        assert_eq!(
            freshness(signed(NOW - 200 * DAY), Some(NOW), NOW, max_age("stable")),
            Freshness::Replayed { seq: NOW - 200 * DAY, highest: NOW }
        );
    }

    #[test]
    fn an_unstamped_feed_is_read_as_before() {
        assert_eq!(freshness(Stamp::default(), None, NOW, NIGHTLY_MAX_AGE), Freshness::Fresh);
        // And it doesn't forget the highest seen.
        assert_eq!(highest_after(Stamp::default(), Some(NOW)), Some(NOW));
        assert_eq!(highest_after(Stamp::default(), None), None);
    }

    #[test]
    fn unstamped_feed_rejected_after_stamped_seen() {
        assert_eq!(
            freshness(Stamp::default(), Some(NOW), NOW, NIGHTLY_MAX_AGE),
            Freshness::Replayed { seq: 0, highest: NOW }
        );
        assert_eq!(
            freshness(Stamp { seq: None, signed_at: Some(NOW) }, Some(NOW), NOW, NIGHTLY_MAX_AGE),
            Freshness::Replayed { seq: 0, highest: NOW }
        );
    }

    #[test]
    fn the_highest_seq_only_grows() {
        let seq = |seq| Stamp { seq: Some(seq), signed_at: None };
        assert_eq!(highest_after(seq(NOW), None), Some(NOW));
        assert_eq!(highest_after(seq(NOW + 1), Some(NOW)), Some(NOW + 1));
        assert_eq!(highest_after(seq(NOW - 1), Some(NOW)), Some(NOW));
    }

    #[test]
    fn the_public_keys_have_the_algorithms_sizes() {
        let (_, ed, ml) = key("k");
        assert_eq!(BASE64.decode(ed.as_bytes()).unwrap().len(), 32);
        assert_eq!(BASE64.decode(ml.as_bytes()).unwrap().len(), 1952);
    }

    // Without a pinned key the apps refuse every feed, so no build could ever
    // update itself again.
    #[test]
    fn a_key_is_pinned() {
        assert!(!PINNED.is_empty(), "pin the release key: nectarlink-feed-signature new-key");
    }

    #[test]
    fn pinned_keys_are_well_formed() {
        for key in PINNED {
            assert!(is_key_id(key.id), "{}", key.id);
            assert_eq!(BASE64.decode(key.ed25519.as_bytes()).unwrap().len(), 32, "{}", key.id);
            assert_eq!(BASE64.decode(key.ml_dsa_65.as_bytes()).unwrap().len(), 1952, "{}", key.id);
        }
        let mut ids: Vec<_> = PINNED.iter().map(|k| k.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PINNED.len(), "key names are unique");
    }
}
