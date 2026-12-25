// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Photos and videos from a phone (docs/protocol/photos.md):
//! - Windows notification with preview when a new photo or screenshot is taken,
//!   to open, save, or copy it.
//! - The Photos gallery page: albums, paged items newest-first, on-demand
//!   batched thumbnails cached on disk, in-app viewer, Save (to a chosen
//!   folder or `Downloads\Nectarlink`), Copy to clipboard, and Open in the
//!   Windows Photos app or default video player.

use crate::i18n::tr;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use nectarlink_core::{
    DeviceId, Direction, Error, FeatureState, LinkState, NodeEvent, Photo, PhotoAlbum, PhotoItem, PhotoItems,
    PhotoThumb, Transfer, TransferState,
};
use serde_json::{Value, json};

use crate::{
    bridge::app::{describe, show_message},
    core_host,
    messages::Status,
    platform::toast::{self, Toast},
    state::Changes,
};

/// The toast "device" for photos; their key is `<device ID> <photo ID>`.
pub const TOAST_GROUP: &str = "photos";
pub const ACTION_SAVE: &str = "save";
pub const ACTION_COPY: &str = "copy";

/// Items requested per gallery page, and thumbnails requested per batch.
const PAGE: u32 = 80;
const THUMB_BATCH: usize = 24;
const MAX_THUMB_IN_FLIGHT: usize = 4;
pub const GALLERY_SELECTION_LIMIT: usize = 500;

mod actions;
mod cache;
mod deliver;
mod gallery;
mod seen;
mod share;
mod state;
mod thumbs;
mod versions;
mod viewer;

pub use actions::*;
pub use cache::*;
pub(crate) use deliver::*;
pub use gallery::*;
pub(crate) use seen::*;
pub use share::*;
pub use state::*;
pub use thumbs::*;
pub(crate) use versions::*;
pub use viewer::*;

#[cfg(test)]
mod tests;
