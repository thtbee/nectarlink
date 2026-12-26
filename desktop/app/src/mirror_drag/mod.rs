// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Dragging files out of a mirror window onto the PC (D845).
//!
//! Android shows no other device a drag inside the phone's apps: a mirror
//! window sees a picture and sends touches, so a long-press in the phone's
//! gallery can't be carried past the window's edge. What a window can do,
//! with every app and every phone, is offer the phone's files itself:
//!
//! - **Just shared**: files the mirrored phone sends to this PC (from any
//!   app's share sheet, "NectarLink") while one of its windows is showing.
//!   They're on this PC already: a chip in the window drags them at once.
//! - **Photos**: the phone's latest photos and videos (`photos.get`), and
//!   **Downloads**: the newest files in its Download folder
//!   (`storage.read`). Each section shows only when the phone offers it and
//!   both sides allow it (`files.recent_photos` with `files.send`,
//!   `files.browse_phone`), so nothing new goes over the wire.
//!
//! A photo or file comes over when the pointer rests on it (small ones) or
//! presses it, into `<data_dir>/cache/mirror-drag/<device>/<token>/<name>`,
//! and the system drag starts once it's here (`start_external_drag`, the
//! file under its own name). The window never waits on the phone: the tile
//! shows how far along it is, and closing the tray cancels what's on its
//! way. Staged files go after an hour, beyond 2 GB, when the phone is
//! unpaired, and at each start and quit.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use nectarlink_core::{
    ConnectionPath, DeviceId, Direction, Error, FeatureState, LinkState, Node, NodeEvent, PhotoItem,
    StorageEntry, Transfer, TransferState,
};
use serde_json::{Map, Value, json};
use tokio::sync::Notify;

use crate::{
    core_host,
    i18n::tr,
    messages::Status,
    mirror::{self, Phase, Window},
    photos,
};

/// Photos and videos listed, newest first.
const PHOTOS_LISTED: u32 = 30;
/// Files of the Download folder listed, newest first.
const FILES_LISTED: usize = 30;
/// The phone's Download folder, relative to its storage.
const DOWNLOADS: &str = "Download";
/// Thumbnails asked for at a time (the protocol's limit).
const THUMB_BATCH: usize = 24;
/// Files shared lately kept per phone.
const SHARED_KEPT: usize = 12;
/// How long a file just shared offers itself in the window's chip.
const ARRIVAL_FRESH: Duration = Duration::from_secs(60);
/// The largest file brought over just because the pointer rests on it.
const PREFETCH_MAX: u64 = 24 << 20;
/// Files brought over that way at once.
const PREFETCH_AT_ONCE: usize = 2;
/// How long a staged file stays for the app it was dropped on to read.
const KEEP_STAGED: Duration = Duration::from_secs(60 * 60);
/// The most staged files may take; the oldest go first.
const STAGED_BUDGET: u64 = 2 << 30;
/// How often QML hears how far along a file is.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
const STREAM_CHUNK: usize = 64 * 1024;
/// A phone that sends nothing for this long has stopped.
const STREAM_TIMEOUT: Duration = Duration::from_secs(30);
/// Transfers that failed lately: a photo's transfer can fail before the
/// phone's answer says which it was.
const ENDED_KEPT: usize = 32;

/// What a tray item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// One of the phone's photos or videos, by its ID.
    Photo,
    /// A file in the phone's storage, by its path there.
    File,
    /// A file the phone sent to this PC, by its path here.
    Shared,
}

impl Kind {
    fn prefix(self) -> &'static str {
        match self {
            Kind::Photo => "photo:",
            Kind::File => "file:",
            Kind::Shared => "shared:",
        }
    }
}

/// An item's key for QML (`photo:<id>`, `file:<path>`, `shared:<path>`).
fn key_of(kind: Kind, id: &str) -> String {
    format!("{}{id}", kind.prefix())
}

/// What a key names, and its ID.
fn parse_key(key: &str) -> Option<(Kind, &str)> {
    [Kind::Photo, Kind::File, Kind::Shared]
        .into_iter()
        .find_map(|kind| key.strip_prefix(kind.prefix()).map(|id| (kind, id)))
        .filter(|(_, id)| !id.is_empty())
}

/// One thing the tray offers.
#[derive(Debug, Clone, PartialEq)]
struct Item {
    key: String,
    name: String,
    /// Bytes, 0 when not known.
    size: u64,
    video: bool,
}

#[derive(Debug, Default)]
struct Listing {
    status: Status,
    items: Vec<Item>,
}

/// The tray, open in one mirror window at a time.
#[derive(Debug)]
struct Tray {
    window: Window,
    /// Bumped each time it opens, so a late answer isn't shown.
    generation: u64,
    photos: Listing,
    files: Listing,
    /// Photo IDs whose thumbnail is on disk.
    thumbs: HashSet<String>,
}

/// A photo or file on its way.
#[derive(Debug)]
struct Job {
    device: DeviceId,
    key: String,
    name: String,
    done: u64,
    total: u64,
    /// Asked for because the pointer rested on it, not pressed.
    prefetch: bool,
    /// For a photo: the transfer bringing it, once the phone says.
    transfer: Option<String>,
    cancel: Arc<Notify>,
}

/// How far along an item is.
#[derive(Debug, Clone, PartialEq)]
enum ItemState {
    Idle,
    /// Bytes done of the total (0 when not known yet).
    Getting {
        done: u64,
        total: u64,
    },
    Ready,
    Failed(String),
}

mod jobs;
mod state;
mod tray;
mod view;

pub use jobs::*;
use state::*;
pub use tray::*;
pub use view::*;

// ---- Telling QML ----

type Notifier = Box<dyn Fn() + Send>;
static NOTIFIER: Mutex<Option<Notifier>> = Mutex::new(None);
/// A system drag is under way (its own event loop runs): QML hears of
/// changes when it ends, not during it.
static DRAGGING: AtomicBool = AtomicBool::new(false);
static MISSED: AtomicBool = AtomicBool::new(false);

/// Sets what tells the `MirrorDrag` object to show the state again.
pub fn set_notifier(notify: impl Fn() + Send + 'static) {
    *NOTIFIER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(notify));
}

fn changed() {
    if DRAGGING.load(Ordering::Acquire) {
        MISSED.store(true, Ordering::Release);
        return;
    }
    if let Some(notify) = NOTIFIER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        notify();
    }
}

/// A system drag started (`true`) or ended.
pub fn set_dragging(on: bool) {
    DRAGGING.store(on, Ordering::Release);
    if !on && MISSED.swap(false, Ordering::AcqRel) {
        changed();
    }
}

// ---- Dragging ----

/// The file to drag for `key`: a tray item that's here, or a file the phone
/// just shared.
pub fn drag_path(key: &str) -> Option<PathBuf> {
    let (kind, id) = parse_key(key)?;
    state(|s| -> Option<PathBuf> {
        match kind {
            Kind::Shared => {
                let path = PathBuf::from(id);
                s.shared.values().any(|paths| paths.contains(&path)).then_some(path)
            }
            Kind::Photo | Kind::File => {
                let device = s.tray.as_ref()?.window.device;
                s.ready.get(&(device, key.to_owned())).cloned()
            }
        }
    })
    .filter(|p| p.exists())
}

/// The chip for `device`'s file just shared was dragged or closed.
pub fn dismiss_arrival(device: DeviceId) {
    if state(|s| s.arrivals.remove(&device).is_some()) {
        changed();
    }
}

// ---- Events ----

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::Transfer(t) => on_transfer(t),
        NodeEvent::LinkChanged { device, link: LinkState::Offline { .. } } => {
            let stopped = state(|s| s.stop(Some(*device)));
            cancel(stopped);
            changed();
        }
        NodeEvent::LinkChanged { device, link: LinkState::Online { .. } } => {
            let retry = state(|s| {
                let tray = s.tray.as_mut().filter(|t| t.window.device == *device)?;
                for listing in [&mut tray.photos, &mut tray.files] {
                    if listing.status != Status::Ready {
                        listing.status = Status::Idle;
                    }
                }
                Some(())
            });
            if retry.is_some() {
                load();
                changed();
            }
        }
        NodeEvent::Capabilities(matrix) => {
            if state(|s| s.tray.as_ref().is_some_and(|t| t.window.device == matrix.device)) {
                load();
                changed();
            }
        }
        NodeEvent::DeviceRemoved(device) => {
            let stopped = state(|s| s.forget(*device));
            cancel(stopped);
            let dir = staging_root().join(device.to_string());
            let _ = std::thread::Builder::new().name("mirror-drag-forget".into()).spawn(move || {
                let _ = std::fs::remove_dir_all(dir);
            });
            changed();
        }
        _ => {}
    }
}

fn on_transfer(t: &Transfer) {
    if t.direction != Direction::Incoming {
        return;
    }
    // A photo on its way for a drag: how far along.
    let token =
        state(|s| s.jobs.iter().find(|(_, j)| j.transfer.as_deref() == Some(t.id.as_str())).map(|(k, _)| *k));
    if let Some(token) = token
        && matches!(t.state, TransferState::Running | TransferState::Waiting)
    {
        progress(token, t.done, t.total);
        return;
    }
    match &t.state {
        TransferState::Failed(_) | TransferState::Cancelled => state(|s| s.remember_ended(&t.id)),
        TransferState::Done { saved } => shared(t, saved),
        _ => {}
    }
}

/// Files a phone sent while one of its windows is showing: offered for
/// dragging. Not the ones the PC asked for (photos, backups, recordings).
fn shared(t: &Transfer, saved: &[PathBuf]) {
    if t.recording || photos::handles(&t.id) || crate::photo_backup::claims(t) {
        return;
    }
    // A photo asked for here whose transfer the phone hasn't named yet.
    let ours = state(|s| {
        s.jobs
            .values()
            .any(|j| j.device == t.device && j.transfer.is_none() && t.names.first() == Some(&j.name))
    });
    if ours {
        return;
    }
    let mirrored =
        mirror::windows().iter().any(|(w, shown)| w.device == t.device && shown.phase == Phase::Showing);
    if !mirrored {
        return;
    }
    let paths: Vec<PathBuf> = saved.iter().filter(|p| p.exists()).cloned().collect();
    if state(|s| s.remember_shared(t.device, &paths, Instant::now())) {
        changed();
    }
}

#[cfg(test)]
mod tests;
