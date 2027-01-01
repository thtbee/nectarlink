// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

mod comms;
mod device;
mod files_deck;
mod media;
mod wifi_share;

pub use comms::*;
pub use device::*;
pub use files_deck::*;
pub use media::*;
pub use wifi_share::*;

// ---- Records and enums ----

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeviceToggle {
    pub name: String,
    pub enabled: bool,
}

/// Everything the UI needs to know about, as it happens.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Event {
    DeviceAdded {
        device: PairedDevice,
    },
    DeviceRemoved {
        id: String,
    },
    LinkChanged {
        id: String,
        link: Link,
    },
    PeerInfoChanged {
        id: String,
        info: DeviceInfo,
    },
    PeerPowerChanged {
        id: String,
        power: PowerLevel,
    },
    /// A paired PC asks the user to allow something on this phone
    /// (`perm.ask`): `"power"`, `"permission:<id>"` or `"allow:<toggle>"`.
    PermissionAsked {
        id: String,
        what: String,
    },
    /// A paired PC offers a Wi-Fi network: ask the user, then `wifi_accept`, or
    /// `wifi_finish` with a no.
    WifiOffered {
        id: String,
        offer: WifiOffer,
    },
    /// An offer that wasn't answered is over: take the question away.
    WifiOfferEnded {
        id: String,
        offer: String,
    },
    /// How a network this phone offered ended.
    WifiShareEnded {
        id: String,
        offer: String,
        end: WifiShareEnd,
    },
    Battery {
        id: String,
        battery: Battery,
    },
    /// A device heard of a new NectarLink build on `channel` ("stable" or
    /// "nightly"): check that channel's feed now.
    UpdateHint {
        id: String,
        channel: String,
        version: String,
    },
    /// A device asked this one to start (or stop) ringing.
    Ring {
        id: String,
        on: bool,
    },
    RemoteRing {
        id: String,
        on: bool,
    },
    Discovered {
        device: DiscoveredDevice,
    },
    DiscoveryExpired {
        id: String,
    },
    /// Show this 6-digit code and ask the user whether it matches.
    PairingCode {
        peer: String,
        code: String,
        /// What the other device says it is.
        device: DeviceInfo,
        /// It started this itself, over the network, while a pairing screen
        /// was open here: say who asks before showing the code.
        asked: bool,
    },
    Paired {
        device: PairedDevice,
    },
    PairingFailed {
        failure: PairingFailure,
    },
    Capabilities {
        id: String,
        features: Vec<Feature>,
    },
    NotificationsReset {
        id: String,
        items: Vec<Notification>,
    },
    NotificationPosted {
        id: String,
        notification: Notification,
    },
    NotificationRemoved {
        id: String,
        key: String,
    },
    /// A device put text on this phone's clipboard.
    ClipboardReceived {
        id: String,
    },
    /// The local clipboard history changed.
    ClipboardHistoryChanged,
    /// A file transfer started, progressed or finished.
    Transfer {
        transfer: Transfer,
    },
    /// A device's media players (all of them; empty when nothing plays
    /// there, or media is off for it).
    MediaChanged {
        id: String,
        players: Vec<MediaPlayer>,
    },
    /// A paired phone took a photo (PCs only; phones announce theirs).
    PhotoAdded {
        id: String,
        photo_id: String,
    },
    /// A call on a paired phone changed (PCs only; phones report theirs).
    CallChanged {
        id: String,
        call_id: String,
    },
    /// A paired phone's call history changed (PCs only).
    CallLogChanged {
        id: String,
    },
    /// A paired phone's contacts changed (PCs only).
    ContactsChanged {
        id: String,
    },
    /// A paired device making a problem report asks for this phone's recent
    /// activity log: ask the user, then `report_log_answer`.
    DiagLogAsked {
        id: String,
    },
    /// The log asked for with `report_ask` arrived (`shared`) or was
    /// declined; `report_prepare` now includes it.
    ReportLogArrived {
        id: String,
        shared: bool,
    },
    /// A paired phone's screen (session 0) or app window started or
    /// stopped showing (PCs only).
    Mirroring {
        id: String,
        session: u32,
        on: bool,
    },
    /// A paired phone's messages changed (PCs only).
    SmsChanged {
        id: String,
        thread: Option<String>,
    },
    /// A paired phone's photo library changed (PCs only).
    PhotosChanged {
        id: String,
    },
    /// How a paired PC's backup of this phone's photos is going.
    PhotoBackup {
        id: String,
        backup: PhotoBackup,
    },
    /// A photo for a PC's backup is on its way, which isn't told as a transfer:
    /// `sent` of `total` bytes. `over` when it ended, however it did.
    PhotoBackupSending {
        id: String,
        sent: u64,
        total: u64,
        over: bool,
    },
    /// A paired phone asked to control this PC while `remote_input` is off
    /// (PCs only).
    RemoteInputRequested {
        id: String,
    },
    /// A paired phone's quick settings state (PCs only).
    PhoneToggles {
        id: String,
        toggles: PhoneToggles,
    },
    /// Proximity awareness (#862): this phone's verdict for PC `id` changed,
    /// or what it listens for. `None` when it stops judging that PC.
    Proximity {
        id: String,
        view: Option<ProximityView>,
    },
    /// PC `id` asked to change this phone's limits for it ("Ask on phone"):
    /// offer its "When you're away" settings.
    ProximityAsked {
        id: String,
    },
    /// A paired PC's stored Wake-on-LAN addresses changed (phones only).
    WakeInfoChanged {
        id: String,
        can_wake: bool,
    },
    /// Reconnecting to a paired device by itself was turned off or back on
    /// (`set_reconnect`).
    ReconnectChanged {
        id: String,
        on: bool,
    },
    /// A paired device is reached over nothing but Bluetooth now, or in every way again
    /// (`set_bluetooth_only`). `there`: it's on over there though not here. `possible`:
    /// it can be turned on here now.
    BluetoothOnlyChanged {
        id: String,
        on: bool,
        there: bool,
        possible: bool,
    },
    /// A paired device was found to have removed this one, or connected again after that.
    RemovedByPeer {
        id: String,
        removed: bool,
    },
    /// iPhone: a paired PC turned out to be too old for a phone that sleeps, or was
    /// updated since (`PairedDevice.too_old`). Also after a check that found it's still
    /// too old.
    TooOldChanged {
        id: String,
        too_old: bool,
    },
    /// iPhone: a paired PC ended the doorbell, or this iPhone did (`end_doorbell`).
    /// Its key and its Bluetooth accessory can go.
    DoorbellEnded {
        id: String,
    },
    /// iPhone, after `resume`: the new sockets don't work. Shut the node down and start
    /// it again.
    NetworkStuck,
    /// What Bonjour should announce for this device changed
    /// (`NectarlinkNode::bonjour_announcement`).
    LanAnnouncementChanged,
    /// A paired PC's Deck layout arrived or changed (phones only).
    DeckLayout {
        id: String,
        layout: DeckLayout,
    },
    /// A paired PC's live Deck state arrived or changed (phones only).
    DeckState {
        id: String,
        state: DeckState,
    },
    /// The audio outputs of a paired PC this phone looks at (`watch_pc_outputs`),
    /// each with its own volume (phones only).
    PcOutputs {
        id: String,
        outputs: Vec<PcOutput>,
    },
    /// How this phone's controller on a paired PC vibrates now, as a game there asked: 0 to
    /// 255 for the heavy and the light motor. Repeated while either is above 0, so without one
    /// for a second it's over (phones only).
    PadRumble {
        id: String,
        strong: u8,
        weak: u8,
    },
    /// The screens of a paired PC this phone looks at (`watch_pc_backlights`),
    /// each with its brightness (phones only).
    PcBacklights {
        id: String,
        backlights: Vec<PcBacklight>,
    },
    /// A paired phone's camera started or stopped streaming as a webcam
    /// (PCs only).
    Webcam {
        id: String,
        on: bool,
    },
    /// A paired PC asked to browse this phone's storage while `storage` is off
    /// (phones only).
    StorageRequested {
        id: String,
    },
    /// A folder on a paired phone changed (PCs only).
    StorageChanged {
        id: String,
        path: String,
    },
    /// The local cross-device timeline changed.
    TimelineChanged,
    /// A paired device sent a note in the chat between them (#698).
    ChatReceived {
        id: String,
        note_id: String,
        text: String,
    },
    /// A paired device changed a note it had sent, to `text`, or a note in the chat
    /// with it was deleted there (null).
    ChatChanged {
        id: String,
        note_id: String,
        text: Option<String>,
    },
    /// The LocalSend compatibility setting or discovered LocalSend peers changed.
    LocalSendChanged,
    /// A PCM audio frame arrived from a paired PC (`audio.pcm`).
    PcAudioFrame {
        device: String,
        sample_rate: u32,
        channels: u8,
        pcm: Vec<u8>,
    },
    /// A paired PC's microphone for the call in progress (`call.audio`):
    /// 16 kHz mono 16-bit PCM to put into the call.
    CallAudioUplink {
        device: String,
        pcm: Vec<u8>,
    },
    /// A paired PC's test sound (`call.audio.test`): 16 kHz mono 16-bit PCM
    /// for the phone's speaker. The core sends it back to the PC itself.
    CallAudioTestUplink {
        device: String,
        pcm: Vec<u8>,
    },
    /// The test with a paired PC ended: the speaker goes quiet.
    CallAudioTestEnded {
        device: String,
    },
    /// A paired PC started streaming its screen to this phone (`mirror` video stream config).
    PcMirrorConfig {
        id: String,
        codec: String,
        width: u32,
        height: u32,
        /// Which of the PC's screens it shows (`PcDisplay::id`), when the PC says.
        display: Option<u32>,
    },
    /// An encoded video frame arrived from a paired PC's screen stream.
    PcMirrorFrame {
        id: String,
        keyframe: bool,
        time_us: u64,
        data: Vec<u8>,
    },
    /// A paired PC's screen stream ended.
    PcMirrorEnded {
        id: String,
    },
    /// The PC couldn't start or continue sharing its screen.
    PcMirrorCaptureFailed {
        id: String,
    },
    /// The PC doesn't show this phone the screen or webcam it asked for: its user said
    /// no, nobody answered, or it doesn't ask again yet. Not sent by a PC before 0.1.9.
    PcMirrorRefused {
        id: String,
    },
    /// The PC didn't take this phone's camera (`camera`) or microphone: another phone is
    /// its webcam or microphone. Not sent by a PC before 0.1.9.
    OtherPhoneInUse {
        id: String,
        camera: bool,
    },
    /// Windows shows its secure desktop on the PC whose screen this phone
    /// views (`on`): a UAC prompt or Ctrl+Alt+Del, or with `locked` the lock
    /// screen. Its picture holds and input waits until it's answered on the
    /// PC. `on: false` when the PC's own desktop is back (#1110).
    PcMirrorSecureScreen {
        id: String,
        on: bool,
        locked: bool,
    },
    /// A UAC consent prompt on a paired Windows PC started a live,
    /// authenticated session. `yes_to_sign` is what this phone's answer key signs,
    /// after the owner's finger, to say Yes to it (`answer_secure_desktop`).
    SecureDesktopActive {
        id: String,
        session_id: Vec<u8>,
        width: u32,
        height: u32,
        yes_to_sign: Vec<u8>,
    },
    /// One authenticated picture of that prompt (JPEG).
    SecureDesktopFrame {
        id: String,
        session_id: Vec<u8>,
        width: u32,
        height: u32,
        jpeg: Vec<u8>,
    },
    /// The PC went quiet (`live` false: the picture is stale, and no answer is
    /// sent) or came back.
    SecureDesktopLive {
        id: String,
        session_id: Vec<u8>,
        live: bool,
    },
    /// The session ended.
    SecureDesktopEnded {
        id: String,
        session_id: Vec<u8>,
        reason: String,
    },
    /// A paired PC's setup step asks to enroll this phone for its admin
    /// prompts and shows a code on its screen. Any paired PC can ask, so the code
    /// box opens only once the owner says so (`open_secure_desktop_code`), and what's
    /// typed goes to `submit_secure_desktop_code`. `replaces_pin` when this phone
    /// trusts another key for that PC; `retry` after a code that didn't match.
    SecureDesktopEnrollAsk {
        id: String,
        replaces_pin: bool,
        retry: bool,
    },
    /// Enrollment finished (`enrolled`) or stopped, with a reason such as
    /// `code_mismatch`, `cancelled`, `timeout` or `busy`.
    SecureDesktopEnrollEnded {
        id: String,
        enrolled: bool,
        reason: String,
    },
    /// Another phone's screen isn't shown here any more, or won't be: once
    /// for each `phone_screen_ask` that gave no reason itself.
    PhoneScreenOver {
        id: String,
        why: PhoneScreenEnd,
    },
    /// The phone shown here refuses the taps and keys sent to it.
    PhoneScreenTouchBlocked {
        id: String,
    },
    /// The persistent outgoing send queue changed.
    QueueChanged,
    /// Pending outgoing queue items were dropped because the peer was unpaired.
    QueueDroppedOnUnpair {
        device_id: String,
        device_name: String,
        dropped_count: u32,
    },
}

macro_rules! private_debug {
    ($($t:ty),*) => {$(
        /// Never prints numbers, names or text (protocol v0 §11).
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($t)).finish_non_exhaustive()
            }
        }
    )*};
}

private_debug!(
    SmsThread,
    SmsFound,
    SmsResults,
    SmsMessage,
    SmsPartData,
    SmsAttachment,
    CallLogEntry,
    ContactNumber,
    Contact
);

private_debug!(
    PhotoAlbum,
    PhotoItem,
    PhotoThumb,
    StorageEntry,
    ClipboardHistoryEntry,
    TimelineEntry,
    FfiQueueItem,
    FfiQueueFile,
    WatchFileOffer,
    RemoteStorageEntry,
    PcWindow,
    crate::HandoffLink,
    crate::OutgoingReport
);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum NectarlinkError {
    #[error("device is not paired")]
    NotPaired,
    #[error("device is offline")]
    Offline,
    #[error("the operation was denied")]
    Denied,
    #[error("declined")]
    Declined,
    #[error("timed out")]
    Timeout,
    /// `this_device`: whether this app (true) or the other device's app
    /// (false) needs an update.
    #[error("an app is too old for this connection")]
    VersionTooOld { this_device: bool },
    #[error("not supported by the other device")]
    Unsupported,
    #[error("it no longer exists")]
    NotFound,
    /// A LocalSend device that doesn't encrypt: the user has to agree first
    /// (`localsend_allow_unencrypted`).
    #[error("the device doesn't encrypt what you send")]
    Unencrypted,
    #[error("too large to send")]
    TooLarge,
    #[error("the other device is out of space")]
    NoSpace,
    #[error("send queue is full ({kind:?}: requested={requested}, used={used}, limit={limit})")]
    QueueFull { kind: QueueFullKind, requested: u64, used: u64, limit: u64 },
    #[error("no pairing in progress")]
    NotPairing,
    #[error("invalid pairing link")]
    InvalidPairingLink,
    #[error("invalid device ID")]
    InvalidDeviceId,
    #[error("network error: {reason}")]
    Network { reason: String },
    #[error("storage error: {reason}")]
    Storage { reason: String },
    #[error("internal error: {reason}")]
    Internal { reason: String },
    /// The PC won't start an unlock this phone asked for, or this phone
    /// didn't ask (#981). A PC before 0.1.7 gives [`NectarlinkError::Denied`].
    #[error("can't unlock the PC: {reason:?}")]
    PcUnlockRefused { reason: PcUnlockRefusal },
}

/// Which limit refused an item from the persistent send queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum QueueFullKind {
    TooManyItems,
    BytesLimit,
    ClipboardImageTooLarge,
}

impl From<core::QueueFullKind> for QueueFullKind {
    fn from(kind: core::QueueFullKind) -> Self {
        match kind {
            core::QueueFullKind::TooManyItems => QueueFullKind::TooManyItems,
            core::QueueFullKind::BytesLimit => QueueFullKind::BytesLimit,
            core::QueueFullKind::ClipboardImageTooLarge => QueueFullKind::ClipboardImageTooLarge,
        }
    }
}

/// Why "Unlock PC" didn't start, for the phone to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PcUnlockRefusal {
    /// Unlocking is off for the other device, here or on the PC.
    Off,
    /// Not on the same network (or the USB cable) as the PC.
    Away,
    /// The PC isn't locked.
    NotLocked,
    /// The PC needs its password typed once since NectarLink started there.
    PasswordFirst,
    /// The account on the PC isn't set up to unlock with this phone.
    NotEnrolled,
    /// The PC can't unlock with a phone right now.
    NotReady,
    /// The PC is already waiting on an unlock from a phone.
    Busy,
    /// The PC was asked too often, and takes no more for some minutes.
    TooOften,
}

impl From<core::unlock::PcUnlockRefusal> for PcUnlockRefusal {
    fn from(reason: core::unlock::PcUnlockRefusal) -> Self {
        use nectarlink_core::unlock::PcUnlockRefusal as R;
        match reason {
            R::Off => PcUnlockRefusal::Off,
            R::Away => PcUnlockRefusal::Away,
            R::NotLocked => PcUnlockRefusal::NotLocked,
            R::PasswordFirst => PcUnlockRefusal::PasswordFirst,
            R::NotEnrolled => PcUnlockRefusal::NotEnrolled,
            R::NotReady => PcUnlockRefusal::NotReady,
            R::Busy => PcUnlockRefusal::Busy,
            R::TooOften => PcUnlockRefusal::TooOften,
        }
    }
}

// An exception in the app's answer (the key protector's): an error the core
// handles, never a panic (#846).
impl From<uniffi::UnexpectedUniFFICallbackError> for NectarlinkError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        NectarlinkError::Internal { reason: e.reason }
    }
}

impl From<core::Error> for NectarlinkError {
    fn from(e: core::Error) -> Self {
        match e {
            core::Error::NotPaired => NectarlinkError::NotPaired,
            core::Error::Offline => NectarlinkError::Offline,
            core::Error::Denied | core::Error::PhoneAway | core::Error::Busy | core::Error::PointerBusy => {
                NectarlinkError::Denied
            }
            core::Error::Declined | core::Error::Cancelled => NectarlinkError::Declined,
            core::Error::Timeout => NectarlinkError::Timeout,
            core::Error::VersionTooOld { side } => {
                NectarlinkError::VersionTooOld { this_device: side == core::Side::Local }
            }
            core::Error::Unsupported | core::Error::AsksFirst => NectarlinkError::Unsupported,
            core::Error::NotFound => NectarlinkError::NotFound,
            core::Error::Unencrypted => NectarlinkError::Unencrypted,
            core::Error::TooLarge => NectarlinkError::TooLarge,
            core::Error::NoSpace => NectarlinkError::NoSpace,
            core::Error::QueueFull(err) => NectarlinkError::QueueFull {
                kind: err.kind.into(),
                requested: err.requested,
                used: err.used,
                limit: err.limit,
            },
            core::Error::NotPairing => NectarlinkError::NotPairing,
            core::Error::InvalidPairingLink(_) => NectarlinkError::InvalidPairingLink,
            core::Error::Network(reason) => NectarlinkError::Network { reason },
            core::Error::Storage(reason) | core::Error::DeviceKey(reason) => {
                NectarlinkError::Storage { reason }
            }
            core::Error::Io(e) => NectarlinkError::Storage { reason: e.to_string() },
            core::Error::Protocol(reason) | core::Error::Internal(reason) => {
                NectarlinkError::Internal { reason }
            }
            core::Error::PcUnlockRefused(reason) => {
                NectarlinkError::PcUnlockRefused { reason: reason.into() }
            }
        }
    }
}

pub(super) type Result<T, E = NectarlinkError> = std::result::Result<T, E>;
