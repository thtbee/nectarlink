// SPDX-License-Identifier: MPL-2.0

use super::*;
use serde::{Deserialize, Serialize};

// ---- Media (docs/protocol/media.md) ----

/// Limits from docs/protocol/media.md.
pub mod media_limits {
    pub const PLAYERS: usize = 8;
    pub const ID_BYTES: usize = 256;
    pub const TEXT_CHARS: usize = 256;
    pub const ART_KEY_BYTES: usize = 64;
    pub const ART_BYTES: usize = 256 * 1024;
}

/// What a player can be asked to do (`MediaPlayer::actions`,
/// `MediaCommand::action`).
pub mod media_actions {
    pub const PLAY: &str = "play";
    pub const PAUSE: &str = "pause";
    pub const NEXT: &str = "next";
    pub const PREVIOUS: &str = "previous";
    pub const SEEK: &str = "seek";
    pub const ALL: &[&str] = &[PLAY, PAUSE, NEXT, PREVIOUS, SEEK];
}

/// Something playing (or paused) on a device.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaPlayer {
    /// The device's ID for the player, stable while it exists (e.g. the
    /// app's package name).
    pub id: String,
    /// User-visible app name.
    pub app: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default)]
    pub playing: bool,
    /// Length, milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u64>,
    /// Position when this was sent, milliseconds; it moves on in real time
    /// while `playing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<u64>,
    /// Commands it takes, from [`media_actions`].
    #[serde(default)]
    pub actions: Vec<String>,
    /// Identifies the artwork; the same key means the same picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art_key: Option<String>,
    /// The artwork (JPEG or PNG), sent once per key and session.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub art: Option<Vec<u8>>,
}

/// Never prints what's playing (protocol v0 §11).
impl std::fmt::Debug for MediaPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaPlayer")
            .field("id", &self.id)
            .field("playing", &self.playing)
            .field("actions", &self.actions)
            .finish_non_exhaustive()
    }
}

impl MediaPlayer {
    /// Applies the spec's limits. `None` if it can't be shown (no ID, or
    /// nothing to show it by).
    pub fn sanitized(mut self) -> Option<MediaPlayer> {
        use media_limits::*;
        if self.id.is_empty() || self.id.len() > ID_BYTES {
            return None;
        }
        truncate_chars(&mut self.app, TEXT_CHARS);
        self.title = clean_text(self.title, TEXT_CHARS);
        self.artist = clean_text(self.artist, TEXT_CHARS);
        self.album = clean_text(self.album, TEXT_CHARS);
        if self.title.is_none() && self.app.trim().is_empty() {
            return None;
        }
        let mut seen = std::collections::HashSet::new();
        self.actions.retain(|a| media_actions::ALL.contains(&a.as_str()) && seen.insert(a.clone()));
        if let (Some(position), Some(duration)) = (self.position, self.duration) {
            self.position = Some(position.min(duration));
        }
        if self.art_key.as_ref().is_some_and(|k| k.is_empty() || k.len() > ART_KEY_BYTES) {
            self.art_key = None;
        }
        if self.art_key.is_none()
            || self
                .art
                .as_ref()
                .is_some_and(|a| a.is_empty() || a.len() > ART_BYTES || super::is_oversized_picture(a))
        {
            self.art = None;
        }
        Some(self)
    }
}

/// Body of `media.state`: every player, most relevant first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaState {
    pub players: Vec<MediaPlayer>,
}

/// Body of `media.command`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaCommand {
    pub player: String,
    pub action: String,
    /// For `seek`: where to, milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<u64>,
}

/// Play on phone (`docs/protocol/media.md` §4).
pub mod media_watch {
    /// Offered by phones that show a PC's playback streamed to them.
    pub const WATCH: &str = "media.watch";
    /// Offered by PCs that stream a player's picture and sound on request.
    pub const STREAM: &str = "media.stream";
    /// Stream service and operation for reading an offered file.
    pub const SERVICE: &str = "media";
    pub const OP_FILE: &str = "file";
    pub const VERSION: u32 = 1;
    /// The most one `media.file` read returns.
    pub const MAX_READ: u64 = 4 * 1024 * 1024;
}

/// A video file a PC player plays, offered with `media.watch` for the phone
/// to play itself (`docs/protocol/media.md` §4).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchFile {
    /// Its file name, for the phone's player to tell the format by.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
    /// Where the PC had got to, milliseconds.
    #[serde(default)]
    pub position: u64,
}

/// Never prints the file's name.
impl std::fmt::Debug for WatchFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WatchFile").field("size", &self.size).field("position", &self.position).finish()
    }
}

impl WatchFile {
    pub fn is_valid(&self) -> bool {
        (1..=media_limits::TEXT_CHARS).contains(&self.name.chars().count())
            && is_valid_file_name(&self.name)
            && self.size > 0
    }
}

/// Body of `media.file` on a `media/file` stream: read `length` bytes of
/// the offered file from `offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaFileRead {
    pub offset: u64,
    pub length: u64,
}

/// Body of `media.file.meta`: the file's size and how many bytes follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaFileMeta {
    pub size: u64,
    pub length: u64,
}

/// Body of `media.watch`: a PC offers to stream what a player of its own
/// plays to the phone.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaWatch {
    /// The PC's ID for the player, as in `media.state`.
    pub player: String,
    /// What it plays, to show with the offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// A video file the phone plays itself, read from the PC, instead of
    /// watching the PC's stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<WatchFile>,
}

/// Never prints what is played.
impl std::fmt::Debug for MediaWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaWatch")
            .field("player", &self.player)
            .field("title", &self.title.is_some())
            .field("file", &self.file)
            .finish()
    }
}

impl MediaWatch {
    pub fn is_valid(&self) -> bool {
        (1..=media_limits::ID_BYTES).contains(&self.player.len())
            && self.title.as_ref().is_none_or(|t| t.chars().count() <= media_limits::TEXT_CHARS)
            && self.file.as_ref().is_none_or(WatchFile::is_valid)
    }
}
