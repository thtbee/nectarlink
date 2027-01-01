// SPDX-License-Identifier: MPL-2.0
//! Makes the feed signing key and signs feeds with it.
//!
//! ```text
//! nectarlink-feed-signature new-key <name> <secret file> <public file>
//! nectarlink-feed-signature seal <feed.json> <out.sig.json>
//! nectarlink-feed-signature open <file.sig.json>
//! ```
//!
//! `new-key` writes the secret line to a new file (never over one) and the
//! public halves, as an entry for `PINNED`, to another. Put the secret in the
//! feed-signing environment's secrets and somewhere offline, then delete the
//! file:
//!
//! ```text
//! gh secret set FEED_SIGNING_KEY --env feed-signing --repo offhive/nectarlink < <secret file>
//! ```
//!
//! `seal` reads the key from `FEED_SIGNING_KEY` and refuses one that isn't
//! pinned, so the apps can always open what it writes, and a feed without a
//! current `seq` and `signed_at`, so the apps can tell it from an older one. `open` checks a signed
//! feed against the pinned keys and prints the feed.

use std::{
    fs,
    io::{self, Write},
    path::Path,
    process::ExitCode,
};

use nectarlink_feed_signature::{PINNED, PublicKeys, SigningKey, Stamp, open, open_with};

const KEY_VARIABLE: &str = "FEED_SIGNING_KEY";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["new-key", name, secret, public] => new_key(name, Path::new(secret), Path::new(public)),
        ["seal", feed, out] => seal(Path::new(feed), Path::new(out)),
        ["open", envelope] => open_file(Path::new(envelope)),
        _ => Err("usage: nectarlink-feed-signature new-key <name> <secret file> <public file>\n       \
                  nectarlink-feed-signature seal <feed.json> <out.sig.json>\n       \
                  nectarlink-feed-signature open <file.sig.json>"
            .into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn create_new(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

fn new_key(name: &str, secret: &Path, public: &Path) -> Result<(), String> {
    let (key, line) = SigningKey::generate(name).map_err(|e| e.to_string())?;
    let (ed25519, ml_dsa_65) = key.public_keys();
    let entry = format!(
        "    PublicKeys {{\n        id: \"{name}\",\n        ed25519: \"{ed25519}\",\n        ml_dsa_65: \"{ml_dsa_65}\",\n    }},\n"
    );
    // The public file first: if it can't be written, no secret is left behind.
    create_new(public)
        .and_then(|mut f| f.write_all(entry.as_bytes()))
        .map_err(|e| format!("{}: {e}", public.display()))?;
    create_new(secret)
        .and_then(|mut f| {
            f.write_all(line.as_bytes()).and_then(|()| f.write_all(b"\n")).and_then(|()| f.sync_all())
        })
        .map_err(|e| format!("{}: {e}", secret.display()))?;
    println!("Made the feed signing key \"{name}\".");
    println!("Secret: {} (keep it out of the repository)", secret.display());
    println!("Public: {} (the entry for PINNED)", public.display());
    println!();
    println!("Next:");
    println!(
        "  gh secret set {KEY_VARIABLE} --env feed-signing --repo offhive/nectarlink < \"{}\"",
        secret.display()
    );
    println!("  then keep a copy of the secret file offline and delete this one.");
    Ok(())
}

fn seal(feed: &Path, out: &Path) -> Result<(), String> {
    let line = std::env::var(KEY_VARIABLE).map_err(|_| format!("{KEY_VARIABLE} isn't set"))?;
    let key = SigningKey::parse(&line).map_err(|e| format!("{KEY_VARIABLE}: {e}"))?;
    let (ed25519, ml_dsa_65) = key.public_keys();
    let own = PublicKeys { id: key.id(), ed25519: &ed25519, ml_dsa_65: &ml_dsa_65 };
    if !PINNED.contains(&own) {
        return Err(format!("the key \"{}\" isn't pinned, so the apps would refuse what it signs", key.id()));
    }
    let text = fs::read_to_string(feed).map_err(|e| format!("{}: {e}", feed.display()))?;
    check_stamp(Stamp::of(&text), unix_now())?;
    let envelope = key.seal(&text).map_err(|e| e.to_string())?;
    // Opened again the way the apps will, before it's published.
    let opened = open_with(envelope.as_bytes(), &[own]).map_err(|e| e.to_string())?;
    if opened != text {
        return Err("the signed feed doesn't open to the feed".into());
    }
    fs::write(out, envelope).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("Signed {} with \"{}\" into {}", feed.display(), key.id(), out.display());
    Ok(())
}

/// How far a feed's `signed_at` may be from the signer's clock: it's written
/// moments before it's signed.
const STAMP_SLACK: u64 = 24 * 3600;

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The feed says when it's signed (write-feed.py), so the apps can refuse
/// it served again later; one without that, or written long ago, isn't
/// signed.
fn check_stamp(stamp: Stamp, now: u64) -> Result<(), String> {
    let (Some(seq), Some(signed_at)) = (stamp.seq, stamp.signed_at) else {
        return Err("the feed has no \"seq\" and \"signed_at\"; write it with write-feed.py".into());
    };
    if signed_at.abs_diff(now) > STAMP_SLACK {
        return Err(format!("the feed says it's signed at {signed_at}, but it's {now} now"));
    }
    // It's the time too. Every install refuses a feed with a lower one than it has taken,
    // so a slip here would stop updates on the channel for good.
    if seq.abs_diff(now) > STAMP_SLACK {
        return Err(format!("the feed's \"seq\" is {seq}, but it's {now} now"));
    }
    Ok(())
}

fn open_file(envelope: &Path) -> Result<(), String> {
    let bytes = fs::read(envelope).map_err(|e| format!("{}: {e}", envelope.display()))?;
    let feed = open(&bytes).map_err(|e| e.to_string())?;
    print!("{feed}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_feed_stamped_just_now_is_signed() {
        let now = 1_800_000_000;
        let stamp = |seq, signed_at| Stamp { seq, signed_at };
        assert!(check_stamp(stamp(Some(now), Some(now)), now).is_ok());
        assert!(check_stamp(stamp(Some(now), Some(now - 600)), now).is_ok());
        assert!(check_stamp(stamp(None, Some(now)), now).is_err());
        assert!(check_stamp(stamp(Some(now), None), now).is_err());
        assert!(check_stamp(stamp(None, None), now).is_err());
        assert!(check_stamp(stamp(Some(now), Some(now - 2 * STAMP_SLACK)), now).is_err());
        assert!(check_stamp(stamp(Some(now), Some(now + 2 * STAMP_SLACK)), now).is_err());
        assert!(check_stamp(stamp(Some(now * 1000), Some(now)), now).is_err(), "milliseconds");
        assert!(check_stamp(stamp(Some(now - 2 * STAMP_SLACK), Some(now)), now).is_err());
    }
}
