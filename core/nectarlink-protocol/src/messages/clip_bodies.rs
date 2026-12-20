// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};

// ---- Clipboard (docs/protocol/clipboard.md) ----

/// Largest clipboard text sent or accepted, in UTF-8 bytes.
pub const CLIP_MAX_BYTES: usize = 512 * 1024;

/// Body of `clip.set`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipSet {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtf: Option<String>,
    /// A password or the like: the receiver marks it private on its clipboard and
    /// keeps no record of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sensitive: bool,
    /// Kept out of clipboard history on both devices while still landing on the
    /// receiver's clipboard (#1279).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_history: bool,
}

impl ClipSet {
    /// Whether the text and optional rich-text fields are within the spec's limits.
    pub fn is_valid(&self) -> bool {
        if self.text.is_empty() {
            return false;
        }
        let html_len = self.html.as_ref().map_or(0, String::len);
        let rtf_len = self.rtf.as_ref().map_or(0, String::len);
        self.text.len().saturating_add(html_len).saturating_add(rtf_len) <= CLIP_MAX_BYTES
    }
}

/// Never prints content (protocol v0 §11).
impl std::fmt::Debug for ClipSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipSet")
            .field("bytes", &self.text.len())
            .field("has_html", &self.html.is_some())
            .field("has_rtf", &self.rtf.is_some())
            .field("no_history", &self.no_history)
            .finish()
    }
}

/// Clipboard images, which travel on their own stream.
pub mod clip {
    pub const SERVICE: &str = "clip";
    pub const OP_IMAGE: &str = "image";
    pub const VERSION: u32 = 1;
    pub const IMAGE: &str = "clip.image";
    /// The largest image sent or accepted.
    pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
    /// Image types a receiver accepts.
    pub const IMAGE_TYPES: &[&str] = &["image/png", "image/jpeg"];
}

/// Body of `clip.image`: what follows on the stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipImage {
    /// `image/png` or `image/jpeg`.
    pub mime: String,
    pub size: u64,
    /// Kept out of clipboard history on both devices while still landing on the
    /// receiver's clipboard (#1279).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_history: bool,
}

impl ClipImage {
    /// Whether the type and size are within the spec's limits.
    pub fn is_valid(&self) -> bool {
        clip::IMAGE_TYPES.contains(&self.mime.as_str()) && (1..=clip::MAX_IMAGE_BYTES).contains(&self.size)
    }
}
