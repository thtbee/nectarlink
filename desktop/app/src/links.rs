// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Links and power between this PC and paired devices
//! (docs/protocol/actions.md): links a phone or another PC shares (web URLs,
//! YouTube/video links with playback timestamps, and `geo:` / map locations)
//! open in the PC's browser; a copied link, video, or address can be handed
//! off to the phone from the tray or Command Palette, or to another PC from
//! its page on Home (#731); a phone can lock this PC or put it to sleep.

use crate::i18n::tr;
use nectarlink_core::{
    ClipKind, DeviceId, Error, FeatureState, HandoffKind, HandoffLink, LinkState, PowerAction,
    address_to_geo_uri, classify_clip, extract_handoff_link, format_video_timestamp, geo_to_maps_https,
    with_video_timestamp,
};

use crate::{
    bridge::app::describe,
    core_host,
    platform::{
        clipboard, shell,
        toast::{self, Toast},
    },
};

/// The toast "device" for link notices.
pub const TOAST_GROUP: &str = "links";

/// Resolves `url` for [`open_here`], converting `geo:` URIs to HTTPS map links
/// and rejecting invalid `geo:` URIs instead of passing them to the OS handler.
fn resolve_open_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.get(..4).is_some_and(|scheme| scheme.eq_ignore_ascii_case("geo:")) {
        return geo_to_maps_https(trimmed).ok_or_else(|| "invalid geo URI".into());
    }
    Ok(url.to_owned())
}

/// Opens a link a phone sent (`http://`, `https://`, or `geo:`), in the default browser.
pub fn open_here(url: &str) -> Result<(), String> {
    let target = resolve_open_url(url)?;
    shell::open_url(&target)
}

/// Locks this PC, puts it to sleep, hibernates, restarts or shuts it down, or
/// turns its screens off (a phone asked).
pub fn power(action: PowerAction) -> Result<(), String> {
    tracing::info!(action = action.as_str(), "a phone asked");
    match action {
        PowerAction::Lock => {
            let res = shell::lock();
            if res.is_ok() {
                crate::deck::session_lock_changed();
            }
            res
        }
        PowerAction::Sleep => shell::sleep(),
        PowerAction::Hibernate => shell::hibernate(),
        PowerAction::Shutdown => shell::shutdown(),
        PowerAction::Restart => shell::restart(),
        PowerAction::ScreenOff => shell::screen_off(),
    }
}

/// `text` as a link this app may open for someone else (a phone, or a Timeline entry
/// recorded from one): `http://`, `https://` or `geo:` only.
pub fn as_link(text: &str) -> Option<&str> {
    let text = text.trim();
    if text.len() > 4096 || text.chars().any(char::is_whitespace) {
        return None;
    }
    // By characters: `http://` is 7 bytes, so a host like `bücher.de` puts
    // byte 8 inside one.
    let lower = text.chars().take(8).collect::<String>().to_ascii_lowercase();
    let web = lower.starts_with("http://") || lower.starts_with("https://");
    let geo = text.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("geo:")) && text.len() > 4;
    (web || geo).then_some(text)
}

/// Enriches a Handoff link with the PC's active media playback timestamp if it
/// is a video link without an explicit timestamp.
pub fn enrich_handoff_link(mut link: HandoffLink) -> HandoffLink {
    if link.kind == HandoffKind::VideoLink
        && link.timestamp_secs.is_none()
        && let Some(secs) = crate::media::local_playback_position_secs()
    {
        link.url = with_video_timestamp(&link.url, secs);
        link.timestamp_secs = Some(secs);
        link.label = format!("{} · {}", link.label, format_video_timestamp(secs));
    }
    link
}

/// Extracts a rich [`HandoffLink`] from arbitrary text (supporting `http://`/`https://`
/// links, YouTube/video links with timestamps, `geo:` URIs, map links, and street addresses).
pub fn handoff_from_text(text: &str) -> Option<HandoffLink> {
    if let Some(h) = extract_handoff_link(text) {
        return Some(enrich_handoff_link(h));
    }
    if let Some(s) = classify_clip(text)
        && s.kind == ClipKind::StreetAddress
    {
        let geo = address_to_geo_uri(text.trim());
        return extract_handoff_link(&geo);
    }
    None
}

/// Whether `text` can be handed off as a link, video with timestamp, or map location.
pub fn is_handoff_text(text: &str) -> bool {
    handoff_from_text(text).is_some()
}

/// The link or street address on the clipboard, to fill in where the user
/// is about to send one, else `None`. A clip marked private (a password
/// manager) is never read out.
pub fn copied_handoff_text() -> Option<String> {
    let text = clipboard::peek_text()?;
    handoff_text(&text)
}

/// The link in `text` (its first web or `geo:` link), or `text` itself,
/// trimmed, when it's a street address; `None` for anything else.
fn handoff_text(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.len() > 4096 {
        return None;
    }
    if let Some(link) = extract_handoff_link(text) {
        return Some(link.url);
    }
    classify_clip(text).filter(|s| s.kind == ClipKind::StreetAddress).map(|_| text.to_owned())
}

/// Extracts a rich [`HandoffLink`] from the current Windows clipboard (supporting
/// `http://`/`https://` links, YouTube/video links with timestamps, `geo:` URIs,
/// map links, and copied street addresses).
pub fn handoff_from_clipboard() -> Option<HandoffLink> {
    // Only the text, never a copied image: this runs on the window's thread.
    handoff_from_text(&clipboard::peek_text()?)
}

fn notice(title: &str, body: &str) {
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: "notice".into(),
        title: title.into(),
        body: body.into(),
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: true,
        progress: None,
        call: false,
        persistent: false,
    });
}

/// "Open copied link on phone" (tray / Command Palette): opens the link, video
/// with timestamp, or map location on the clipboard on a connected phone.
pub fn open_copied_link_on_phone() {
    if clipboard::peek_text().is_none() {
        return notice(
            &tr!("Links", "Copy a link or address first"),
            &tr!(
                "Links",
                "Copy a web link, video URL, or street address, then choose this again to open it on your phone."
            ),
        );
    }
    let Some(handoff) = handoff_from_clipboard() else {
        return notice(
            &tr!("Links", "That's not a link or address"),
            &tr!(
                "Links",
                "Copy a web link (https://…), geo: URI, or street address, then choose this again."
            ),
        );
    };
    let node = core_host::node();
    let phone = core_host::host().hub.read(|s| {
        s.devices
            .iter()
            .filter(|d| matches!(d.link, LinkState::Online { .. }))
            .find(|d| {
                s.matrices.get(&d.id).and_then(|m| m.state("device.links_to_phone"))
                    == Some(FeatureState::Available)
            })
            .or_else(|| {
                s.devices.iter().find(|d| {
                    node.as_ref().and_then(|n| n.device_toggles(d.id).ok()).is_none_or(|toggles| {
                        toggles.into_iter().find(|(k, _)| *k == "links_to_phone").is_none_or(|(_, on)| on)
                    })
                })
            })
            .map(|d| (d.id, s.name_of(&d.id).unwrap_or_else(|| d.info.name.clone())))
    });
    let Some((phone, name)) = phone else {
        return notice(
            &tr!("Links", "No phone to open it on"),
            &tr!("Links", "Pair a phone first, or turn on opening links on your phone."),
        );
    };
    send(phone, name, handoff);
}

/// Opens `url` (or a street address / link snippet) on `device`, a phone or
/// another PC, showing a toast notification with the outcome.
pub fn send_to(device: DeviceId, url: String) {
    let name = core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_else(|| tr!("App", "your phone"));
    let handoff = handoff_from_text(&url).unwrap_or(HandoffLink {
        kind: HandoffKind::WebLink,
        label: url.clone(),
        url,
        timestamp_secs: None,
        map_query: None,
    });
    send(device, name, handoff);
}

fn send(device: DeviceId, name: String, handoff: HandoffLink) {
    let Some(node) = core_host::node() else { return };
    // Another PC opens it in its browser right away (#731); a phone shows a
    // notification to tap.
    let to_pc = core_host::host().hub.read(|s| s.device(&device).is_some_and(|d| d.is_pc()));
    core_host::spawn(async move {
        let body = match handoff.kind {
            _ if to_pc => tr!("Links", "It opened in the browser there."),
            HandoffKind::MapLocation => {
                tr!("Links", "%1: tap the notification on your phone to open in Maps.", handoff.label)
            }
            HandoffKind::VideoLink if handoff.timestamp_secs.is_some() => {
                tr!("Links", "%1: tap the notification on your phone to continue watching.", handoff.label)
            }
            _ => tr!("Links", "Tap the notification on your phone to open it."),
        };
        match node.open_link(device, handoff.url).await {
            Ok(()) => {
                if !crate::bridge::app::show_offline_queued_toast(device, None) {
                    notice(&tr!("Links", "Sent to %1", name), &body);
                }
            }
            Err(Error::Unsupported) => {
                notice(&tr!("Links", "Couldn't send it"), &tr!("Links", "Update NectarLink on %1.", name))
            }
            Err(e) => notice(&tr!("Links", "Couldn't send it"), &describe(&e)),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_links_are_recognized() {
        assert_eq!(as_link("  https://example.com/a?b \n"), Some("https://example.com/a?b"));
        assert_eq!(as_link("HTTP://X.ORG"), Some("HTTP://X.ORG"));
        assert_eq!(as_link("http://bücher.de"), Some("http://bücher.de"));
        assert_eq!(as_link("geo:37.7749,-122.4194?q=SF"), Some("geo:37.7749,-122.4194?q=SF"));
        assert_eq!(as_link("see https://example.com"), None);
        assert_eq!(as_link("javascript:alert(1)"), None);
        assert_eq!(as_link("https://a.com b"), None);
    }

    #[test]
    fn only_a_handoff_link_fills_in_the_copied_link() {
        assert_eq!(handoff_text("  https://example.com/a \n").as_deref(), Some("https://example.com/a"));
        assert_eq!(
            handoff_text("Look at https://example.com/b today").as_deref(),
            Some("https://example.com/b")
        );
        assert_eq!(handoff_text("geo:37.7749,-122.4194").as_deref(), Some("geo:37.7749,-122.4194"));
        assert_eq!(handoff_text("just some words"), None);
        assert_eq!(handoff_text("javascript:alert(1)"), None);
        assert_eq!(handoff_text(""), None);
        assert_eq!(handoff_text(&format!("https://example.com/{}", "a".repeat(5000))), None);
    }

    #[test]
    fn open_here_refuses_unconvertible_geo_uris() {
        assert!(open_here("geo:0,0").is_err());
        assert!(open_here("GEO:").is_err());
        assert!(open_here("  geo:0,0?q=  ").is_err());
        assert!(resolve_open_url("geo:37.7749,-122.4194").is_ok_and(|u| u.starts_with("https://")));
        assert_eq!(resolve_open_url("https://example.com/a").as_deref(), Ok("https://example.com/a"));
    }
}
