// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which build a feed offers this install, and which one the updater takes.

use std::path::Path;

use crate::{
    download::{holds_installer, read_left_feed},
    feed::{self, RELEASE_DOWNLOADS},
    second_place,
    version::{self, Channel, is_newer},
};

/// A newer build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    /// A nightly's name ("Amber Clover"), when its feed gave one.
    pub name: Option<String>,
    pub notes_url: String,
    pub installer_url: String,
    pub installer_name: String,
    /// The installer's SHA-256, from the signed feed.
    pub sha256: String,
    /// The installer's size in bytes, from the signed feed; 0 when it doesn't say.
    pub size: u64,
}

impl Update {
    /// Its installer, to be downloaded.
    pub fn wanted(&self) -> second_place::Wanted<'_> {
        second_place::Wanted {
            version: &self.version,
            name: &self.installer_name,
            url: &self.installer_url,
            sha256: &self.sha256,
            size: self.size,
        }
    }
}

/// What a check that gave up `soon` found, or else what `left` gives, if neither place `answered`,
/// or else what one with more `patience` finds.
pub fn or_left(
    soon: Result<Option<Update>, String>,
    answered: bool,
    left: impl FnOnce() -> Result<Update, String>,
    patience: impl FnOnce() -> Result<Option<Update>, String>,
) -> Result<Option<Update>, String> {
    let error = match soon {
        Ok(found) => return Ok(found),
        Err(e) => e,
    };
    if answered {
        return patience();
    }
    match left() {
        Ok(update) => {
            tracing::info!(error, "neither place answered; the app's download is signed for");
            Ok(Some(update))
        }
        Err(left) => patience().map_err(|e| format!("{e}; the app's download: {left}")),
    }
}

/// The update in the download folder `dir`, by the signed feed that lies there: newer than
/// `current`, from a feed `channel` reads, and only if the very installer the feed names lies
/// beside it. With the oldest version that feed allows.
pub fn left_update(
    dir: &Path,
    channel: Channel,
    current: &str,
    suffixes: &[&str],
    keys: &[nectarlink_feed_signature::PublicKeys<'_>],
) -> Result<(Update, Option<String>), String> {
    let signed = read_left_feed(dir).map_err(|e| format!("no feed: {e}"))?;
    let found = feed::read_left(&signed, feeds_for(channel), keys)?;
    let update = feed_update_for(&found, current, suffixes).ok_or("nothing newer for this PC")?;
    if !holds_installer(dir, &update).map_err(|e| format!("no installer: {e}"))? {
        return Err("not the installer its feed names".into());
    }
    Ok((update, found.oldest_ok))
}

/// The feeds an install on `channel` reads.
fn feeds_for(channel: Channel) -> &'static [Channel] {
    match channel {
        Channel::Stable => &[Channel::Stable],
        Channel::Nightly => &[Channel::Stable, Channel::Nightly],
    }
}

/// From the channel feeds: Stable reads the stable feed, Nightly both (a
/// release newer than the last nightly is for nightly installs too). Only
/// signed feeds count (feed.rs), wherever they come from, so there's no
/// other way to learn of a build: one would let whoever can change the releases
/// get around the signature.
///
/// `fetch` reads one channel's feed.
pub fn latest_for(
    channel: Channel,
    current: &str,
    suffixes: &[&str],
    mut fetch: impl FnMut(Channel) -> Result<Option<feed::Feed>, String>,
) -> Result<Option<Update>, String> {
    let mut newest: Option<Update> = None;
    let mut failed = None;
    for &feed_channel in feeds_for(channel) {
        match fetch(feed_channel) {
            Ok(Some(found)) => {
                if let Some(update) = feed_update_for(&found, current, suffixes)
                    && newest.as_ref().is_none_or(|n| is_newer(&update.version, &n.version))
                {
                    newest = Some(update);
                }
            }
            Ok(None) => {}
            Err(e) => {
                tracing::info!(channel = feed_channel.as_str(), error = %e, "couldn't read the feed");
                failed = Some(e);
            }
        }
    }
    // A feed that failed is said unless the other found an update anyway:
    // "up to date" would hide a feed that's broken or tampered with.
    match failed {
        Some(e) if newest.is_none() => Err(e),
        _ => Ok(newest),
    }
}

/// Where an update's notes are: the project's page on GitHub, and nowhere
/// else, whatever the feed or the API says.
pub fn notes_url(given: &str) -> String {
    const PROJECT: &str = "https://github.com/thtbee/nectarlink/";
    let safe = given.starts_with(PROJECT)
        && given.len() <= 512
        && given.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\'));
    if safe { given.to_owned() } else { format!("{PROJECT}releases") }
}

/// The feed's build as an update for an install that takes `suffixes`, best first, if it's newer
/// and has a file for it.
pub fn feed_update_for(found: &feed::Feed, current: &str, suffixes: &[&str]) -> Option<Update> {
    if !is_newer(&found.version, current) {
        return None;
    }
    let file =
        suffixes.iter().find_map(|suffix| found.files.iter().find(|f| is_installer_name(&f.name, suffix)))?;
    Some(Update {
        version: found.version.clone(),
        name: found.name.clone(),
        notes_url: notes_url(&found.notes),
        installer_url: file.url.clone(),
        installer_name: file.name.clone(),
        sha256: file.sha256.clone(),
        size: file.size,
    })
}

/// Whether `name` is one of our files ending in `suffix`. The name becomes
/// a file name under %TEMP%: a plain name only, never a path.
pub fn is_installer_name(name: &str, suffix: &str) -> bool {
    name.ends_with(suffix)
        && (name.starts_with("Nectarlink-")
            || name.starts_with("nectarlink_")
            || name.starts_with("nectarlink-"))
        && feed::is_plain_name(name)
}

/// What this kind of PC takes.
#[cfg(windows)]
pub fn install_suffixes() -> &'static [&'static str] {
    if cfg!(target_arch = "aarch64") { &["-arm64-setup.exe"] } else { &["-x64-setup.exe"] }
}

/// What the update service installs, checked again however the update was
/// found: a build strictly newer than `current`, a release when `channel` is
/// Stable, an installer for this kind of install from this repository's
/// releases, and a SHA-256 to check it by.
pub fn service_accepts_for(
    update: &Update,
    channel: Channel,
    current: &str,
    suffixes: &[&str],
) -> Result<(), &'static str> {
    let official =
        |url: &str| url.starts_with(RELEASE_DOWNLOADS) && !url[RELEASE_DOWNLOADS.len()..].contains("..");
    if version::compare(&update.version, current).is_none() || !is_newer(&update.version, current) {
        return Err("not newer than the installed version");
    }
    if channel == Channel::Stable && version::channel_of(&update.version) != Channel::Stable {
        return Err("not a release, and this PC follows Stable");
    }
    if !suffixes.iter().any(|suffix| is_installer_name(&update.installer_name, suffix)) {
        return Err("not an installer for this PC");
    }
    if !official(&update.installer_url) {
        return Err("not from this project's releases");
    }
    if update.sha256.len() != 64 || !update.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("no checksum to check it by");
    }
    Ok(())
}
