// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the UI shows, kept in plain Rust: the core's events and the UI's own
//! commands are folded into [`AppState`], and Qt objects are told which parts
//! changed so they can refresh. Nothing here touches Qt, so it is unit-tested.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::{Instant, SystemTime},
};

use nectarlink_core::{
    Battery, CapabilityMatrix, DeviceId, DeviceInfo, DeviceKind, DiscoveredDevice, LinkState, LocalSendPeer,
    MediaPlayer, NodeEvent, Notification, PairedDevice, PairingEvent, PairingFailure, PhoneToggles,
    PowerLevel, Transfer, TransferState,
};

/// Which parts of the state changed, so listeners refresh only what they show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Changes(u64);

impl Changes {
    pub const NONE: Changes = Changes(0);
    pub const STATUS: Changes = Changes(1);
    pub const DEVICES: Changes = Changes(1 << 1);
    pub const DISCOVERED: Changes = Changes(1 << 2);
    pub const PAIRING: Changes = Changes(1 << 3);
    pub const CAPABILITIES: Changes = Changes(1 << 4);
    pub const RINGING: Changes = Changes(1 << 5);
    pub const NOTIFICATIONS: Changes = Changes(1 << 6);
    pub const TRANSFERS: Changes = Changes(1 << 7);
    pub const MEDIA: Changes = Changes(1 << 8);
    /// Notification history, or whether it's kept.
    pub const HISTORY: Changes = Changes(1 << 9);
    /// Apps that sent notifications, and the user's rules for them.
    pub const APPS: Changes = Changes(1 << 10);
    /// An update was found (see crate::updater).
    pub const UPDATE: Changes = Changes(1 << 11);
    /// A phone's text messages (kept by crate::messages).
    pub const MESSAGES: Changes = Changes(1 << 12);
    /// Mirroring a phone's screen (kept by crate::mirror).
    pub const MIRROR: Changes = Changes(1 << 13);
    /// A call in progress on a phone (kept by crate::calls).
    pub const CALLS: Changes = Changes(1 << 14);
    /// A phone's photo gallery (kept by crate::photos).
    pub const PHOTOS: Changes = Changes(1 << 15);
    /// Remote input, screen-mirror or audio prompt state, or AI agent updates.
    pub const REMOTE: Changes = Changes(1 << 16);
    /// A phone's quick settings toggles.
    pub const TOGGLES: Changes = Changes(1 << 17);
    /// This PC's Deck layout or live state (kept by crate::deck).
    pub const DECK: Changes = Changes(1 << 18);
    /// Phone as a webcam state or preferences (kept by crate::webcam).
    pub const WEBCAM: Changes = Changes(1 << 19);
    /// Encrypted local clipboard history (kept by nectarlink_core).
    pub const CLIPBOARD: Changes = Changes(1 << 20);
    /// Local cross-device timeline (kept by nectarlink_core).
    pub const TIMELINE: Changes = Changes(1 << 21);
    /// Continuity Camera capture request or fallback paste prompt state.
    pub const CONTINUITY: Changes = Changes(1 << 22);
    /// Command Palette open/search/results state (kept by crate::command_palette).
    pub const PALETTE: Changes = Changes(1 << 23);
    /// Data retention & local storage summary (Settings → Data & storage).
    pub const DATA_RETENTION: Changes = Changes(1 << 24);
    /// LocalSend LAN interop settings or discovered peers changed.
    pub const LOCALSEND: Changes = Changes(1 << 25);
    /// Desktop preferences changed from a background/remote event.
    pub const PREFS: Changes = Changes(1 << 26);
    /// High-frequency per-device metrics (RTT, battery, power) changed without structural device changes.
    pub const DEVICE_METRICS: Changes = Changes(1 << 27);
    /// Offline send queue items changed.
    pub const QUEUE: Changes = Changes(1 << 28);
    /// Phone as microphone state or output (kept by crate::phone_mic).
    pub const MIC: Changes = Changes(1 << 29);
    /// Photo backup settings or progress (kept by crate::photo_backup).
    pub const PHOTO_BACKUP: Changes = Changes(1 << 30);
    /// Installing the phone app over USB (kept by crate::phone_install).
    pub const PHONE_INSTALL: Changes = Changes(1 << 31);
    /// The phone's files in the app (kept by crate::phone_files).
    pub const PHONE_FILES: Changes = Changes(1 << 32);
    /// The phone picture on Home: a phone's wallpaper, the custom picture
    /// (kept by crate::phone_picture).
    pub const PHONE_PICTURE: Changes = Changes(1 << 33);
    /// Sharing by QR code (kept by crate::web_share).
    pub const WEB_SHARE: Changes = Changes(1 << 34);
    /// Texts and calls backup progress (kept by crate::texts_backup), and the
    /// contacts backup's (kept by crate::contacts_backup).
    pub const TEXTS_BACKUP: Changes = Changes(1 << 35);
    /// Laser pointer overlay position or visibility.
    pub const LASER: Changes = Changes(1 << 36);
    /// Something shared from another app waits for its device (kept by crate::send_to).
    pub const SHARE_TO: Changes = Changes(1 << 37);
    /// What a synced folder's row says (kept by crate::folder_sync).
    pub const FOLDER_SYNC: Changes = Changes(1 << 38);
    /// AI agents: what they did, their settings, or a request for the user
    /// (kept by crate::agents).
    pub const AGENTS: Changes = Changes(1 << 39);
    /// adb commands on a phone: what runs, whether adb reaches it, and the saved ones
    /// (kept by crate::adb_commands).
    pub const ADB_COMMANDS: Changes = Changes(1 << 40);
    /// The video playing in the Photos viewer (kept by crate::video_player).
    pub const VIDEO: Changes = Changes(1 << 41);
    /// A Wi-Fi network on its way to or from a phone (kept by crate::wifi_share).
    pub const WIFI_SHARE: Changes = Changes(1 << 42);
    /// NectarLink's own pop-ups for phone notifications (kept by crate::own_popups).
    pub const OWN_POPUPS: Changes = Changes(1 << 43);
    /// How an iPhone's Bluetooth bridge stands, or its setup (kept by crate::iphone_bridge).
    pub const IPHONE_BLUETOOTH: Changes = Changes(1 << 44);

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn intersects(self, other: Changes) -> bool {
        self.0 & other.0 != 0
    }
}

impl std::ops::BitOr for Changes {
    type Output = Changes;
    fn bitor(self, rhs: Changes) -> Changes {
        Changes(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for Changes {
    fn bitor_assign(&mut self, rhs: Changes) {
        self.0 |= rhs.0;
    }
}

mod app;
mod asks;
mod events;
mod history;
mod hub;
mod notifications;
mod phones;
mod transfers;
mod views;

pub use app::*;
pub use asks::*;
pub use history::*;
pub use hub::*;
pub use notifications::{ClearedPost, is_own_message};
pub use phones::*;
pub use views::*;

#[cfg(test)]
mod tests;
