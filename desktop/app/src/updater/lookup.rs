// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// The newest build for this install's channel, if it's newer than this one.
pub(super) fn latest() -> Result<Option<Update>, String> {
    latest_for(channel(), env!("CARGO_PKG_VERSION"), &mut feed::Again::default())
}

/// [`latest`] for the update task and the elevated update. When neither place can be reached, as
/// on a PC going to sleep or behind a proxy only the user's account knows, it's the update whose
/// signed feed the app left beside its download ([`left_update`]). The app waits for this with its
/// window open, so it gives the places seconds at first, and the usual time only when there's
/// nothing left to go by.
pub(super) fn latest_or_left() -> Result<Option<Update>, String> {
    let current = env!("CARGO_PKG_VERSION");
    let mut again = feed::Again::soon();
    let soon = latest_for(channel(), current, &mut again);
    let left = || -> Result<Update, String> {
        let dir = existing_staging_dir().ok_or("no download folder")?;
        left_update(&dir, channel(), current, install_suffixes(), nectarlink_feed_signature::PINNED)
    };
    or_left(soon, again.answered(), left, latest)
}

/// What a check that gave up `soon` found, or else what `left` gives, if neither place `answered`,
/// or else what one with more `patience` finds.
pub(super) fn or_left(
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
/// beside it.
pub(super) fn left_update(
    dir: &Path,
    channel: Channel,
    current: &str,
    suffixes: &[&str],
    keys: &[nectarlink_feed_signature::PublicKeys<'_>],
) -> Result<Update, String> {
    let signed = read_left_feed(dir).map_err(|e| format!("no feed: {e}"))?;
    let found = feed::read_left(&signed, feeds_for(channel), keys)?;
    let update = feed_update_for(&found, current, suffixes).ok_or("nothing newer for this PC")?;
    if !holds_installer(dir, &update).map_err(|e| format!("no installer: {e}"))? {
        return Err("not the installer its feed names".into());
    }
    Ok(update)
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
fn latest_for(channel: Channel, current: &str, again: &mut feed::Again) -> Result<Option<Update>, String> {
    let mut newest: Option<Update> = None;
    let mut failed = None;
    for &feed_channel in feeds_for(channel) {
        match feed::fetch(feed_channel, again) {
            Ok(Some(found)) => {
                crate::update_relay::seen(feed_channel, &found.version);
                if let Some(update) = feed_update(&found, current)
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
pub(super) fn notes_url(given: &str) -> String {
    const PROJECT: &str = "https://github.com/thtbee/nectarlink/";
    let safe = given.starts_with(PROJECT)
        && given.len() <= 512
        && given.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\'));
    if safe { given.to_owned() } else { format!("{PROJECT}releases") }
}

/// The feed's build as an update for this install, if it's newer and has
/// a file for this kind of install.
fn feed_update(found: &feed::Feed, current: &str) -> Option<Update> {
    feed_update_for(found, current, install_suffixes())
}

/// [`feed_update`], for an install that takes `suffixes`, best first.
pub(super) fn feed_update_for(found: &feed::Feed, current: &str, suffixes: &[&str]) -> Option<Update> {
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
