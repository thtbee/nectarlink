// SPDX-License-Identifier: GPL-3.0-or-later
//! Global Command Palette (`PLAN.md` §3.9): instant fuzzy search over local
//! actions, contacts, conversations, mirrorable apps, quick settings toggles,
//! navigation pages, clipboard history, and recent files.
//!
//! Designed so that:
//! - Opening builds candidates synchronously from in-memory state and local
//!   SQLite in a few milliseconds (< 100 ms end-to-end to visible popup).
//! - Closing drops the candidate vector (`shrink_to_fit`) so the palette costs
//!   zero memory and zero CPU while closed.

use crate::i18n::tr;
use std::{collections::HashSet, path::PathBuf, sync::Mutex, time::Instant};

use nectarlink_core::{ClipboardItemKind, DeviceId, LinkState, PhoneToggleValue, TimelineKind};
use serde_json::{Value, json};

use crate::{
    bridge::app::{describe, show_message},
    core_host,
    search::{PinyinMatch, pinyin_finds},
    settings::Settings,
    state::Changes,
};

/// Maximum number of search results serialized to QML per keystroke.
const MAX_RESULTS: usize = 24;

/// UI-level navigation or sheet action returned by [`execute`] when a command
/// needs `AppController` to switch pages or open a modal sheet in the main window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteUiAction {
    NavigatePage {
        page: String,
        device_index: Option<usize>,
    },
    StartChat {
        device_id: String,
        number: String,
        name: String,
    },
    OpenDialer {
        device_id: String,
        number: String,
    },
    OpenHandoffFilePicker {
        device_index: Option<usize>,
    },
    OpenDoctor,
    /// Share by QR code (#1229).
    OpenWebShare,
    OpenPairing,
    OpenWalkthrough,
    CustomizeHome,
}

#[derive(Debug, Clone)]
pub(crate) struct PaletteCandidate {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub category: String,
    pub icon: String,
    pub badge: String,
    pub shortcut: String,
    pub keywords: String,
    pub base_boost: i64,
}

impl PaletteCandidate {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "subtitle": self.subtitle,
            "category": self.category,
            "icon": self.icon,
            "badge": self.badge,
            "shortcut": self.shortcut,
        })
    }
}

#[derive(Debug, Default)]
struct PaletteState {
    open: bool,
    opened_at: Option<Instant>,
    last_open_ms: f64,
    candidates: Vec<PaletteCandidate>,
    preferred_device: Option<DeviceId>,
}

static STATE: Mutex<PaletteState> = Mutex::new(PaletteState {
    open: false,
    opened_at: None,
    last_open_ms: 0.0,
    candidates: Vec::new(),
    preferred_device: None,
});

fn with_state<T>(f: impl FnOnce(&mut PaletteState) -> T) -> T {
    f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Updates the preferred primary phone for the Command Palette (synced with
/// `AppController.primaryDeviceId` when that device is online).
pub fn set_preferred_device(id: Option<DeviceId>) {
    with_state(|s| s.preferred_device = id);
}

/// Opens the Command Palette, snapshots local candidates into memory, notifies
/// QML via `Changes::PALETTE`, and returns the initial JSON results list.
pub fn open() -> String {
    let t0 = Instant::now();
    let candidates = build_candidates();
    let initial = filter_and_rank(&candidates, "");
    let json = serialize_results(&initial);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    with_state(|s| {
        s.open = true;
        s.opened_at = Some(t0);
        s.last_open_ms = elapsed_ms;
        s.candidates = candidates;
    });
    core_host::host().hub.changed(Changes::PALETTE);
    json
}

/// Closes the Command Palette and frees all cached candidates so it costs
/// nothing while closed.
pub fn close() {
    let was_open = with_state(|s| {
        let prev = s.open;
        s.open = false;
        s.opened_at = None;
        s.candidates.clear();
        s.candidates.shrink_to_fit();
        prev
    });
    if was_open {
        core_host::host().hub.changed(Changes::PALETTE);
    }
}

/// Whether the Command Palette popup is currently open.
pub fn is_open() -> bool {
    with_state(|s| s.open)
}

/// Called by QML as soon as the Command Palette window is visible on screen.
/// Records and returns the end-to-end latency in milliseconds from [`open`].
pub fn mark_shown() -> f64 {
    let ms = with_state(|s| {
        if let Some(t0) = s.opened_at {
            s.last_open_ms = t0.elapsed().as_secs_f64() * 1000.0;
        }
        s.last_open_ms
    });
    tracing::info!(open_ms = format!("{ms:.2}"), "command palette shown");
    ms
}

/// Returns the most recent open-to-visible latency in milliseconds.
pub fn last_open_ms() -> f64 {
    with_state(|s| s.last_open_ms)
}

/// Searches the Command Palette candidates for `query` and returns a JSON array
/// of matching items ordered by relevance.
pub fn search(query: &str) -> String {
    let results = with_state(|s| {
        if s.candidates.is_empty() {
            s.candidates = build_candidates();
        }
        filter_and_rank(&s.candidates, query)
    });
    serialize_results(&results)
}

fn serialize_results(items: &[PaletteCandidate]) -> String {
    Value::Array(items.iter().take(MAX_RESULTS).map(PaletteCandidate::to_json).collect()).to_string()
}

mod candidates;
mod execute;
mod rank;

use candidates::*;
pub use execute::*;
pub(crate) use rank::*;

#[cfg(test)]
mod tests;
