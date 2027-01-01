// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Folder Sync (§3.6 P2): one-way (Phone → PC) and two-way folder
//! synchronization over the NectarLink storage service (`storage.list`,
//! `storage.read`, `storage.write`), with conflict-safe renaming so neither
//! side's edits are ever lost.

use crate::i18n::tr;
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Component, Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nectarlink_core::{
    ConnectionPath, DeviceId, LinkState, Node, NodeEvent, StorageFetchOptions, StorageVersion, state_file,
};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::{core_host, settings, storage::moving::SYNC};

mod baseline;
mod listing;
mod notes;
mod overlap;
mod patterns;
mod pcfs;
mod phonefs;
mod plan;
mod rules;
mod runner;

pub use baseline::*;
use listing::*;
pub use notes::*;
pub use overlap::*;
pub use patterns::*;
pub use pcfs::*;
use phonefs::*;
pub use plan::*;
pub use rules::*;
pub use runner::*;

/// The notification group for a sync in progress (#491); its key is the rule's ID.
pub const TOAST_GROUP: &str = "folder_sync";

/// Shows (`first`) or moves the notification for a sync of `rule` in progress.
fn show_progress(rule: &FolderSyncRule, phone: &str, done: usize, total: usize, first: bool) {
    let status = tr!("FolderSync", "Syncing with %1", phone);
    let label = tr!("FolderSync", "%1 of %2 files", done, total);
    let progress = crate::platform::toast::Progress {
        status,
        value: Some(if total == 0 { 1.0 } else { done as f64 / total as f64 }),
        label,
    };
    if first {
        crate::platform::toast::show(crate::platform::toast::Toast {
            device: TOAST_GROUP.into(),
            key: rule.id.clone(),
            title: rule.phone_folder.clone(),
            body: rule.pc_folder.clone(),
            attribution: "NectarLink".into(),
            icon: None,
            image: None,
            actions: Vec::new(),
            reply: None,
            silent: true,
            progress: Some(progress),
            call: false,
            persistent: false,
        });
    } else {
        crate::platform::toast::update_progress(TOAST_GROUP, &rule.id, progress);
    }
}

#[cfg(test)]
pub(crate) mod tests;
