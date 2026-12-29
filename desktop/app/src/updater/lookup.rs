// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// The newest build for this install's channel, if it's newer than this one.
pub(super) fn latest() -> Result<Option<Update>, String> {
    latest_for(channel(), env!("CARGO_PKG_VERSION"))
}

/// From the channel feeds: Stable reads the stable feed, Nightly both (a
/// release newer than the last nightly is for nightly installs too). Only
/// signed feeds count (feed.rs), from GitHub or the second place, so there's no
/// other way to learn of a build: one would let whoever can change the releases
/// get around the signature.
fn latest_for(channel: Channel, current: &str) -> Result<Option<Update>, String> {
    let feeds: &[Channel] = match channel {
        Channel::Stable => &[Channel::Stable],
        Channel::Nightly => &[Channel::Stable, Channel::Nightly],
    };
    let mut newest: Option<Update> = None;
    let mut failed = None;
    let mut again = feed::Again::default();
    for &feed_channel in feeds {
        match feed::fetch(feed_channel, &mut again) {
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
