// SPDX-License-Identifier: MPL-2.0

use super::*;
use serde::{Deserialize, Serialize};

// ---- A phone's wallpaper on a PC's Home (docs/protocol/wallpaper.md) ----

pub mod wallpaper {
    /// Offered by a phone that answers `wallpaper.watch` (0.1.7 and later),
    /// whether or not it can read its wallpaper right now: `wallpaper.image`
    /// says why when it can't.
    pub const SEND: &str = "wallpaper.send";
    /// Most bytes in one picture: a PC drops a bigger one.
    pub const MAX_BYTES: usize = 80 * 1024;
    /// Longest side of a picture a phone sends, in pixels: it fits in 360 by
    /// 780 at the phone screen's shape, about twice what a PC's Home draws.
    pub const MAX_SIDE: u32 = 780;

    // Why a phone sends no picture (`Wallpaper::why`).
    /// A live wallpaper: the PC keeps its own look.
    pub const LIVE: &str = "live";
    /// The phone needs a permission its user can give: All files access on
    /// Android 13 and later, the photos permission before.
    pub const ACCESS: &str = "access";
    /// This build of the phone's app can't read it (the Google Play build on
    /// Android 13 and later, which doesn't ask for All files access).
    pub const STORE: &str = "store";
    /// The phone's user turned Photos off for this PC.
    pub const OFF: &str = "off";
    /// It couldn't be read for another reason.
    pub const NONE: &str = "none";
    /// Every reason, for checking what arrives.
    pub const WHYS: [&str; 5] = [LIVE, ACCESS, STORE, OFF, NONE];

    /// Whether `jpeg` is a picture a PC may keep: a JPEG within [`MAX_BYTES`]
    /// and [`MAX_SIDE`] pixels per side. Whoever shows it still decodes it
    /// with care.
    pub fn is_valid_jpeg(jpeg: &[u8]) -> bool {
        super::valid_jpeg_within(jpeg, MAX_BYTES, MAX_SIDE)
    }
}

/// Body of `wallpaper.watch` (PC to phone): `on` asks for the wallpaper now
/// and after every change, for as long as the session lasts; off stops it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallpaperWatch {
    #[serde(default)]
    pub on: bool,
}

/// Body of `wallpaper.image` (phone to PC): the home-screen wallpaper as a
/// small JPEG, or no picture and why (`wallpaper::LIVE` and the rest).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wallpaper {
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub jpeg: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

/// Never prints the picture.
impl std::fmt::Debug for Wallpaper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wallpaper")
            .field("bytes", &self.jpeg.as_ref().map(Vec::len))
            .field("why", &self.why)
            .finish()
    }
}

impl Wallpaper {
    /// A picture to send.
    pub fn picture(jpeg: Vec<u8>) -> Self {
        Wallpaper { jpeg: Some(jpeg), why: String::new() }
    }

    /// No picture, because of `why` (one of [`wallpaper::WHYS`]).
    pub fn without(why: &str) -> Self {
        Wallpaper { jpeg: None, why: why.to_owned() }
    }

    /// What a PC keeps of it: a picture that is a JPEG within the limit, or
    /// no picture and a known reason (`none` for one this version doesn't
    /// know, or a picture it can't take).
    pub fn sanitized(self) -> Self {
        match self.jpeg {
            Some(jpeg) if wallpaper::is_valid_jpeg(&jpeg) => Wallpaper::picture(jpeg),
            Some(_) => Wallpaper::without(wallpaper::NONE),
            None if wallpaper::WHYS.contains(&self.why.as_str()) => Wallpaper::without(&self.why),
            None => Wallpaper::without(wallpaper::NONE),
        }
    }
}
