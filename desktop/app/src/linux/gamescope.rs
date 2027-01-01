// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Gamescope sessions (Steam's Game Mode on SteamOS, Bazzite and similar).
//!
//! Gamescope is the whole display there. Its Xwayland root is black but for
//! the cursor, and there is no ScreenCast portal, but Gamescope publishes
//! what it shows as a PipeWire node named "gamescope" that any client in the
//! user's session can read. The screen is shared from that node directly.

use std::{os::fd::OwnedFd, os::unix::net::UnixStream, path::PathBuf, time::Duration};

use anyhow::{Context, Result};
use serde_json::Value;

use super::screen_portal::{ScreenSource, next_source_id};

/// The name Gamescope gives its PipeWire node.
const NODE_NAME: &str = "gamescope";

fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Whether this desktop session is Gamescope's own, from its environment.
/// `node_found` is asked only when the environment doesn't say.
///
/// A desktop that names itself as something else (Desktop Mode's Plasma
/// running a game in a nested Gamescope) is not a Gamescope session, even
/// though a "gamescope" node may exist there: its own portal shares the screen.
fn is_gamescope_session(var: impl Fn(&str) -> Option<String>, node_found: impl FnOnce() -> bool) -> bool {
    let named = |name: &str| var(name).map(|v| v.trim().to_ascii_lowercase()).filter(|v| !v.is_empty());
    let current = named("XDG_CURRENT_DESKTOP");
    let session = named("XDG_SESSION_DESKTOP");
    let says_gamescope = current.as_deref().is_some_and(|v| v.split(':').any(|d| d.trim() == NODE_NAME))
        || session.as_deref().is_some_and(|v| v.contains(NODE_NAME));
    if says_gamescope {
        return true;
    }
    if current.is_some() || session.is_some() {
        return false;
    }
    named("GAMESCOPE_WAYLAND_DISPLAY").is_some() || node_found()
}

/// Whether this desktop session is Gamescope's own.
pub(crate) fn session() -> bool {
    is_gamescope_session(env_var, || find_node().is_some())
}

/// The same from the environment alone, without running anything to find its node.
pub(crate) fn session_by_name() -> bool {
    is_gamescope_session(env_var, || false)
}

/// Gamescope's screen, when this is a Gamescope session and its node is there.
pub(crate) fn screen_source() -> Option<ScreenSource> {
    let mut looked = None;
    let session = is_gamescope_session(env_var, || looked.insert(find_node()).is_some());
    if !session {
        return None;
    }
    let node = looked.unwrap_or_else(find_node);
    if node.is_none() {
        tracing::info!("Gamescope session without its PipeWire screen node");
    }
    let node = node?;
    Some(ScreenSource {
        id: next_source_id(),
        node_id: node.id,
        serial: node.serial,
        size: node.size,
        made: false,
        output: None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Node {
    id: u32,
    serial: Option<u64>,
    size: Option<(u32, u32)>,
}

fn find_node() -> Option<Node> {
    let out = super::run_cmd_timeout("pw-dump", &[], Duration::from_secs(3))?;
    if !out.status.success() {
        return None;
    }
    node_from_dump(&out.stdout)
}

/// Gamescope's video node in `pw-dump`'s JSON: a node named "gamescope"
/// that is a video source (or doesn't say), not a stream reading it.
fn node_from_dump(json: &[u8]) -> Option<Node> {
    let objects: Vec<Value> = serde_json::from_slice(json).ok()?;
    objects.iter().find_map(|object| {
        if !object.get("type")?.as_str()?.ends_with(":Node") {
            return None;
        }
        let info = object.get("info")?;
        let props = info.get("props")?;
        let prop = |key: &str| props.get(key).and_then(Value::as_str);
        if prop("node.name") != Some(NODE_NAME) && prop("media.name") != Some(NODE_NAME) {
            return None;
        }
        if prop("media.class").is_some_and(|class| !class.starts_with("Video/Source")) {
            return None;
        }
        let id = u32::try_from(object.get("id")?.as_u64()?).ok().filter(|&id| id != 0 && id != u32::MAX)?;
        let serial = props.get("object.serial").and_then(Value::as_u64).filter(|&serial| serial != 0);
        let params = info.get("params");
        let size = ["Format", "EnumFormat"]
            .iter()
            .filter_map(|kind| params?.get(*kind)?.as_array())
            .flatten()
            .find_map(|format| format_size(format.get("size")?));
        Some(Node { id, serial, size })
    })
}

/// A format's size: a fixed `{width, height}`, or a range's default.
fn format_size(size: &Value) -> Option<(u32, u32)> {
    let size = size.get("default").unwrap_or(size);
    let side =
        |key: &str| u32::try_from(size.get(key)?.as_u64()?).ok().filter(|side| (1..=65_536).contains(side));
    Some((side("width")?, side("height")?))
}

/// The PipeWire daemon's socket, found as libpipewire finds it.
fn pipewire_socket(var: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty());
    let remote = set("PIPEWIRE_REMOTE").unwrap_or_else(|| "pipewire-0".to_owned());
    if remote.starts_with('/') {
        return Some(PathBuf::from(remote));
    }
    let dir = set("PIPEWIRE_RUNTIME_DIR").or_else(|| set("XDG_RUNTIME_DIR"))?;
    Some(PathBuf::from(dir).join(remote))
}

/// A new connection to the session's PipeWire, for one capture process: the
/// portal hands over the same kind of socket, scoped to what was shared.
pub(crate) fn connect_pipewire() -> Result<OwnedFd> {
    let path = pipewire_socket(env_var).context("can't find the PipeWire socket")?;
    let stream =
        UnixStream::connect(&path).with_context(|| format!("connect to PipeWire at {}", path.display()))?;
    Ok(stream.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name: &str| vars.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_owned())
    }

    #[test]
    fn game_mode_says_so_in_its_environment() {
        let never = || -> bool { panic!("the environment already says") };
        assert!(is_gamescope_session(env(&[("XDG_CURRENT_DESKTOP", "gamescope")]), never));
        assert!(is_gamescope_session(env(&[("XDG_CURRENT_DESKTOP", "Gamescope:KDE")]), never));
        assert!(is_gamescope_session(env(&[("XDG_SESSION_DESKTOP", "gamescope-session-steam")]), never));
        assert!(is_gamescope_session(
            env(&[("XDG_CURRENT_DESKTOP", "gamescope"), ("WAYLAND_DISPLAY", "gamescope-0")]),
            never
        ));
    }

    #[test]
    fn a_desktop_running_a_nested_gamescope_is_not_game_mode() {
        let never = || -> bool { panic!("the environment already says") };
        let nested = [("XDG_CURRENT_DESKTOP", "KDE"), ("GAMESCOPE_WAYLAND_DISPLAY", "gamescope-0")];
        assert!(!is_gamescope_session(env(&nested), never));
        assert!(!is_gamescope_session(env(&[("XDG_SESSION_DESKTOP", "KDE")]), never));
        assert!(!is_gamescope_session(env(&[("XDG_CURRENT_DESKTOP", "GNOME")]), never));
    }

    #[test]
    fn an_unnamed_session_is_gamescope_by_its_display_or_node() {
        let never = || -> bool { panic!("GAMESCOPE_WAYLAND_DISPLAY already says") };
        assert!(is_gamescope_session(env(&[("GAMESCOPE_WAYLAND_DISPLAY", "gamescope-0")]), never));
        assert!(is_gamescope_session(env(&[("XDG_CURRENT_DESKTOP", " ")]), || true));
        assert!(!is_gamescope_session(env(&[]), || false));
        assert!(!is_gamescope_session(env(&[("GAMESCOPE_WAYLAND_DISPLAY", "")]), || false));
    }

    #[test]
    fn finds_gamescopes_video_node_in_pw_dump() {
        let dump = br#"[
            {"id": 0, "type": "PipeWire:Interface:Core", "info": {"props": {"core.name": "pipewire-0"}}},
            {"id": 71, "type": "PipeWire:Interface:Node", "info": {"props": {
                "node.name": "gamescope", "media.class": "Stream/Input/Video", "object.serial": 900}}},
            {"id": 66, "type": "PipeWire:Interface:Client", "info": {"props": {"application.name": "gamescope"}}},
            {"id": 68, "type": "PipeWire:Interface:Node", "info": {
                "props": {"node.name": "gamescope", "media.class": "Video/Source", "object.serial": 4242},
                "params": {"EnumFormat": [
                    {"mediaType": "video", "mediaSubtype": "raw", "format": "NV12",
                     "size": {"width": 1280, "height": 800}},
                    {"mediaType": "video", "mediaSubtype": "raw", "format": "BGRx",
                     "size": {"width": 1280, "height": 800}}
                ]}
            }}
        ]"#;
        assert_eq!(node_from_dump(dump), Some(Node { id: 68, serial: Some(4242), size: Some((1280, 800)) }));
    }

    #[test]
    fn a_node_without_a_class_or_format_is_still_used() {
        let dump = br#"[{"id": 52, "type": "PipeWire:Interface:Node",
            "info": {"props": {"media.name": "gamescope"}, "params": {}}}]"#;
        assert_eq!(node_from_dump(dump), Some(Node { id: 52, serial: None, size: None }));
        let ranged = br#"[{"id": 52, "type": "PipeWire:Interface:Node",
            "info": {"props": {"node.name": "gamescope"}, "params": {"Format": [{"size": {
                "default": {"width": 1920, "height": 1080},
                "min": {"width": 1, "height": 1}, "max": {"width": 8192, "height": 8192}}}]}}}]"#;
        assert_eq!(node_from_dump(ranged).and_then(|node| node.size), Some((1920, 1080)));
    }

    #[test]
    fn no_node_without_gamescope_or_valid_json() {
        let other = br#"[{"id": 40, "type": "PipeWire:Interface:Node",
            "info": {"props": {"node.name": "xdg-desktop-portal-kde", "media.class": "Video/Source"}}}]"#;
        assert_eq!(node_from_dump(other), None);
        assert_eq!(node_from_dump(b"not json"), None);
        assert_eq!(node_from_dump(b"[]"), None);
    }

    #[test]
    fn the_pipewire_socket_is_found_as_libpipewire_finds_it() {
        assert_eq!(
            pipewire_socket(env(&[("XDG_RUNTIME_DIR", "/run/user/1000")])),
            Some(PathBuf::from("/run/user/1000/pipewire-0"))
        );
        assert_eq!(
            pipewire_socket(env(&[
                ("XDG_RUNTIME_DIR", "/run/user/1000"),
                ("PIPEWIRE_RUNTIME_DIR", "/run/pipewire"),
                ("PIPEWIRE_REMOTE", "pipewire-1"),
            ])),
            Some(PathBuf::from("/run/pipewire/pipewire-1"))
        );
        assert_eq!(
            pipewire_socket(env(&[("PIPEWIRE_REMOTE", "/tmp/pw.sock")])),
            Some(PathBuf::from("/tmp/pw.sock"))
        );
        assert_eq!(pipewire_socket(env(&[])), None);
    }
}
