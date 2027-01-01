// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Whether the core is running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreStatus {
    Starting,
    Ready {
        device_id: DeviceId,
        name: String,
    },
    Failed(String),
    /// This PC's key is there but can't be opened: the core waits for the user
    /// to have it tried again, or start over with a new one.
    KeyLocked(String),
    /// Waiting for the keyring that seals the device key; the text says why
    /// and what to do. Only Linux uses it.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    WaitingForKeyring {
        message: String,
        /// The key isn't there, or there's no keyring: the user may want a new one.
        may_start_over: bool,
    },
    /// It ran, and stopped for good (`core_stop`): the app has to open again.
    Stopped {
        /// Windows had no resources left, rather than another error.
        resources: bool,
        /// It's being opened again now.
        reopening: bool,
    },
}

/// How "Bluetooth only" stands for a device (`PairedDevice::bluetooth_only`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct BluetoothOnly {
    pub on: bool,
    /// It's on over there though not here.
    pub there: bool,
    /// It can be turned on here now.
    pub possible: bool,
}

/// A paired device as the UI shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceView {
    pub id: DeviceId,
    pub info: DeviceInfo,
    pub paired_at: i64,
    pub link: LinkState,
    pub battery: Option<Battery>,
    pub power: PowerLevel,
    /// Whether this PC reconnects to it by itself (`Node::set_reconnect`).
    pub reconnect: bool,
    /// Whether it removed this PC over there (`PairedDevice::removed_by_peer`).
    pub removed_by_peer: bool,
    /// Whether it's only reached over Bluetooth, and whether it can be.
    pub bluetooth_only: BluetoothOnly,
    /// Whether it sleeps whenever its app isn't open, connected or not
    /// (`PairedDevice::sleeps`): an iPhone does.
    pub sleeps: bool,
    /// Whether it's asleep now, which is no fault (`PairedDevice::asleep`).
    pub asleep: bool,
    /// What the phone last said about being near this PC (#862), while
    /// connected.
    pub proximity: Option<nectarlink_core::ProximityView>,
}

impl DeviceView {
    /// Whether it's another PC (a desktop, laptop or headless server) rather than a phone or
    /// tablet. A kind this version doesn't know goes by its OS, as on Home.
    pub fn is_pc(&self) -> bool {
        use nectarlink_core::DeviceKind;
        match self.info.kind {
            DeviceKind::Desktop | DeviceKind::Laptop | DeviceKind::Server => true,
            DeviceKind::Phone | DeviceKind::Tablet => false,
            DeviceKind::Unknown => matches!(self.info.os.as_str(), "windows" | "macos" | "linux"),
        }
    }

    /// An iPhone or iPad.
    pub fn is_iphone(&self) -> bool {
        self.info.os == "ios"
    }

    /// Whether copies here stop going to this phone by themselves: it limits
    /// clipboard sync to while it's near, and it isn't (#862). Sending a
    /// copy yourself still works.
    pub fn clipboard_paused_away(&self) -> bool {
        self.proximity
            .as_ref()
            .is_some_and(|p| p.gates.clipboard && p.state != nectarlink_core::ProximityState::Near)
    }
}

impl From<PairedDevice> for DeviceView {
    fn from(d: PairedDevice) -> Self {
        DeviceView {
            id: d.id,
            info: d.info,
            paired_at: d.paired_at,
            link: d.link,
            battery: None,
            power: PowerLevel::Basic,
            reconnect: d.reconnect,
            removed_by_peer: d.removed_by_peer,
            bluetooth_only: BluetoothOnly {
                on: d.bluetooth_only,
                there: d.bluetooth_only_there,
                possible: d.can_be_bluetooth_only,
            },
            sleeps: d.sleeps,
            asleep: d.asleep,
            proximity: None,
        }
    }
}

/// A player on a paired device (docs/protocol/media.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerView {
    pub device: DeviceId,
    /// Without its artwork, which is in `art`.
    pub player: MediaPlayer,
    pub art: Option<PathBuf>,
    /// When `player.position` was current.
    pub at: SystemTime,
}

/// The pairing screen's state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PairingView {
    #[default]
    Idle,
    /// Asking the core for a pairing link.
    Starting,
    /// Showing a QR code for this link until `expires_at`.
    Hosting {
        uri: String,
        expires_at: SystemTime,
    },
    /// Dialing a nearby device that is in pairing mode.
    Connecting {
        peer: DeviceId,
    },
    /// Both screens show this code; the user confirms it matches.
    Comparing {
        peer: DeviceId,
        code: String,
        /// What the other device says it is.
        kind: DeviceKind,
    },
    /// This user confirmed; waiting for the other device.
    Confirmed {
        peer: DeviceId,
        code: String,
    },
    Paired {
        device: DeviceId,
        name: String,
        kind: DeviceKind,
    },
    Failed(PairingFailure),
}

/// A device that asks to pair by comparing codes while the pairing screen
/// shows something else. Its code shows once the user takes it up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingAsk {
    pub peer: DeviceId,
    pub code: String,
    pub name: String,
    pub kind: DeviceKind,
}

/// A phone notification as the UI shows it. The icon bytes are kept on disk
/// (see [`AppState::app_icons`]), not here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationView {
    pub device: DeviceId,
    pub notification: Notification,
}

/// What the user wants from an app's notifications on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppRule {
    /// In the feed, and as Windows notifications.
    #[default]
    Show,
    /// In the feed only: no pop-ups or sounds.
    Quiet,
    /// [`AppRule::Quiet`] while the app's own version for this PC is open
    /// (`crate::desktop_apps`), otherwise [`AppRule::Show`].
    #[serde(rename = "notWhenOpen")]
    NotWhenOpen,
    /// Not shown at all.
    Hidden,
}

/// A notification that went away on the phone (or was dismissed here).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub device: DeviceId,
    pub notification: Notification,
    /// Unix milliseconds.
    pub removed_at: i64,
}

/// A reply sent from this PC to a notification, shown under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentReply {
    pub text: String,
    pub state: ReplyState,
}

/// What became of a reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyState {
    /// Still on its way to the phone.
    Pending,
    Sent,
    /// It didn't go out.
    Failed,
    /// The phone got it and never answered: it may have gone out.
    Unsure,
}

/// A file transfer as the UI shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct TransferView {
    pub transfer: Transfer,
    /// Recent speed, bytes per second (0 when not running).
    pub rate: f64,
    /// When progress was last reported.
    pub(crate) sampled: Instant,
}
