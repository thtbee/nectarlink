// SPDX-License-Identifier: MPL-2.0
//! Events the core pushes to the UI. UIs render from these; they never poll.

use std::path::PathBuf;

use nectarlink_protocol::{
    DeviceId,
    messages::{Battery, CameraCaptureMode, DeviceInfo, MediaPlayer, Notification, PowerLevel},
};

use crate::{features::CapabilityMatrix, transfer::Transfer};

/// How a session is currently carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionPath {
    /// A direct connection on the local network.
    Lan,
    /// Over a USB cable (ADB port forward).
    Usb,
    /// Through a relay server (away mode).
    Relay,
    /// Over Bluetooth, when nothing else reaches the device: only light
    /// messages go over it (see [`crate::bluetooth::allows`]).
    Bluetooth,
    /// A direct path over the phone's USB tethering (RNDIS or NCM): a USB
    /// cable like [`ConnectionPath::Usb`], carried as a network (#726).
    UsbNetwork,
}

impl ConnectionPath {
    /// Over a USB cable, through adb's tunnel or the phone's USB tethering.
    pub fn is_cable(self) -> bool {
        matches!(self, ConnectionPath::Usb | ConnectionPath::UsbNetwork)
    }
}

/// Connection state of a paired device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkState {
    Offline { last_seen: Option<i64> },
    Connecting,
    Online { path: ConnectionPath, rtt_ms: u32 },
}

/// A device this device is paired with.
#[derive(Debug, Clone, PartialEq)]
pub struct PairedDevice {
    pub id: DeviceId,
    pub info: DeviceInfo,
    /// Unix seconds.
    pub paired_at: i64,
    pub link: LinkState,
    /// Whether a stored Wake-on-LAN address (`pc.wake_info`) is available
    /// for this device.
    pub can_wake: bool,
    /// Whether this device reconnects to it by itself (see
    /// [`Node::set_reconnect`](crate::Node::set_reconnect)).
    pub reconnect: bool,
    /// Whether it's reached over nothing but Bluetooth
    /// ([`Node::set_bluetooth_only`](crate::Node::set_bluetooth_only)).
    pub bluetooth_only: bool,
    /// Whether that's on over there though not here: it turned this device away on another
    /// path. It ends once the two are connected over Bluetooth, or when it's off there too.
    pub bluetooth_only_there: bool,
    /// Whether it can be turned on here now: both apps keep a Bluetooth link up.
    pub can_be_bluetooth_only: bool,
    /// Whether it turned this device away because it was removed over there. Nothing
    /// dials it then, until it's paired again or the user asks for a refresh.
    pub removed_by_peer: bool,
    /// Whether it's a device whose system stops the app whenever it isn't open (an
    /// iPhone), connected or not. It comes and goes all day: nothing should run,
    /// alert or count because it connected or disconnected.
    pub sleeps: bool,
    /// Whether it's asleep now ([`Node::is_asleep`](crate::Node::is_asleep)): not
    /// connected, and not gone either.
    pub asleep: bool,
    /// On a device that sleeps: whether that one doesn't know such devices, so this
    /// one doesn't reconnect to it until it's updated. Turning reconnecting on again
    /// ([`Node::set_reconnect`](crate::Node::set_reconnect)) checks once.
    pub too_old: bool,
}

/// A device found on the local network that could be paired with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredDevice {
    pub id: DeviceId,
    /// The name it announces, if any.
    pub name: Option<String>,
}

/// Why pairing failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingFailure {
    /// The pairing code, proof or confirmation didn't match.
    Rejected,
    /// The user (on either device) declined.
    Declined,
    /// It was cancelled on the other device, or its pairing screen closed.
    Cancelled,
    /// Pairing mode expired before anyone connected.
    Expired,
    /// The other device couldn't be reached.
    Unreachable,
    /// The other device was reached but isn't showing its pairing screen,
    /// so it refused (nobody can start pairing with it uninvited, #514).
    NotPairing,
    /// The other device's NectarLink is too old for this one, which sleeps: update it
    /// there, then pair again. Nothing was stored.
    TooOld,
    /// Anything else; the string is for logs.
    Other(String),
}

/// Why the other device couldn't be reached to pair
/// ([`PairingFailure::Unreachable`]), as far as this device can tell: for what
/// the user is told, and the daily count says which of the four it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingUnreached {
    /// This device is on no network the other one could be on: none at all,
    /// or only mobile data or a VPN.
    NoNetwork,
    /// The other device is on another network than this one.
    OtherNetwork,
    /// It was heard on this network, but doesn't let this device in, as its
    /// firewall does.
    ShutOut,
    /// On the same network, as far as can be told, but nothing came back: its
    /// firewall, or a router that keeps devices apart.
    NoAnswer,
}

/// Progress of a pairing ceremony.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant, reason = "a few events per pairing; boxing would only add an allocation")]
pub enum PairingEvent {
    /// Show this 6-digit code and ask the user to confirm it matches.
    SasCode {
        peer: DeviceId,
        code: String,
        /// What the other device says it is, for the question.
        device: DeviceInfo,
        /// The other device started this over the network while a pairing
        /// screen was open here: say who asks first, rather than put the code
        /// over what the user is doing (scanning, showing a QR code).
        asked: bool,
    },
    Paired(PairedDevice),
    Failed(PairingFailure),
}

/// Everything the UI needs to know about.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeEvent {
    DeviceAdded(PairedDevice),
    DeviceRemoved(DeviceId),
    LinkChanged {
        device: DeviceId,
        link: LinkState,
    },
    PeerInfoChanged {
        device: DeviceId,
        info: DeviceInfo,
    },
    PeerPowerChanged {
        device: DeviceId,
        power: PowerLevel,
    },
    /// What works with a device changed (see `docs/architecture/capabilities.md`).
    Capabilities(CapabilityMatrix),
    /// A paired device asks the user to allow something here (`perm.ask`,
    /// docs/protocol/v0.md §7.5): `"power"`, `"permission:<id>"` or
    /// `"allow:<toggle>"`. The app shows where to allow it.
    PermissionAsked {
        device: DeviceId,
        what: String,
    },
    /// `device` offers a Wi-Fi network: ask the user, then
    /// [`Node::wifi_accept`](crate::Node::wifi_accept) or
    /// [`Node::wifi_finish`](crate::Node::wifi_finish) with a no.
    WifiOffered {
        device: DeviceId,
        offer: crate::WifiOffered,
    },
    /// An offer that wasn't answered here is over: taken back, too old, or the connection
    /// ended.
    WifiOfferEnded {
        device: DeviceId,
        offer: crate::WifiOfferId,
    },
    /// How a network this device offered `device` ended.
    WifiShareEnded {
        device: DeviceId,
        offer: crate::WifiOfferId,
        end: crate::WifiShareEnd,
    },
    Battery {
        device: DeviceId,
        battery: Battery,
    },
    /// `device` heard of a new NectarLink build on `channel` (`event.update`):
    /// worth checking that channel's feed now rather than at the next turn.
    UpdateHint {
        device: DeviceId,
        channel: String,
        version: String,
    },
    Ring {
        device: DeviceId,
        on: bool,
    },
    /// Whether a paired device is ringing at our request.
    RemoteRing {
        device: DeviceId,
        on: bool,
    },
    Discovered(DiscoveredDevice),
    DiscoveryExpired(DeviceId),
    Pairing(PairingEvent),
    /// Everything a phone shows now, replacing what was known before (no
    /// alerts for these). Empty when the phone stopped sharing them.
    NotificationsReset {
        device: DeviceId,
        items: Vec<Notification>,
    },
    /// A new notification, or an update of the one with the same key.
    NotificationPosted {
        device: DeviceId,
        notification: Notification,
    },
    NotificationRemoved {
        device: DeviceId,
        key: String,
    },
    /// A device put text on this device's clipboard.
    ClipboardReceived {
        device: DeviceId,
    },
    /// The local clipboard history changed (a clip was added, pinned, deleted, or cleared).
    ClipboardHistoryChanged,
    /// A file transfer started, progressed or finished.
    Transfer(Transfer),
    /// A device's media players changed (all of them; empty when nothing
    /// plays there, or the user turned media off for it). Artwork is
    /// attached when it's new for this session; keep it by `art_key`.
    MediaChanged {
        device: DeviceId,
        players: Vec<MediaPlayer>,
    },
    /// A phone took a photo or screenshot (with a preview); fetch it with
    /// [`Node::fetch_photo`](crate::Node::fetch_photo).
    PhotoAdded {
        device: DeviceId,
        photo: crate::Photo,
    },
    /// A phone's photo or video library changed.
    PhotosChanged {
        device: DeviceId,
    },
    /// A phone asked for its photos to be backed up now; how that goes is told with
    /// [`Node::tell_photo_backup`](crate::Node::tell_photo_backup).
    PhotoBackupWanted {
        device: DeviceId,
    },
    /// How a PC's backup of this phone's photos is going.
    PhotoBackup {
        device: DeviceId,
        state: crate::PhotoBackupState,
    },
    /// A photo for a PC's backup is on its way, instead of a [`Transfer`](Self::Transfer)
    /// for it: `sent` of `total` bytes. `over` when it ended, however it did.
    PhotoBackupSending {
        device: DeviceId,
        sent: u64,
        total: u64,
        over: bool,
    },
    /// A call on a phone rang, was answered or ended.
    Call {
        device: DeviceId,
        call: crate::CallState,
    },
    /// A phone's call history changed.
    CallLogChanged {
        device: DeviceId,
    },
    /// A phone's contacts changed.
    ContactsChanged {
        device: DeviceId,
    },
    /// A paired device making a problem report asks for this device's
    /// recent activity log: ask the user, then `Node::diag_log_answer`.
    DiagLogAsked {
        device: DeviceId,
    },
    /// The log asked for with `Node::diag_ask`: `None` when its user said
    /// no. Lines are already private (docs/guide/privacy-and-security.md).
    DiagLog {
        device: DeviceId,
        nonce: u64,
        lines: Option<Vec<String>>,
    },
    /// A phone's screen started or stopped showing here.
    Mirroring {
        device: DeviceId,
        /// Which mirroring: 0 for the screen, others for app windows.
        session: u32,
        on: bool,
    },
    /// A phone says something about a mirroring shown here (`mirror.notice`),
    /// by code (`mirror::NOTICE_*`), or this side does that the connection went
    /// (`MIRROR_CONNECTION_LOST`, or `MIRROR_PHONE_ASLEEP`); `Mirroring` with `on: false` follows that one.
    MirrorNotice {
        device: DeviceId,
        session: u32,
        code: String,
    },
    /// Another phone's screen isn't shown here any more, or won't be: once for
    /// each question it was asked ([`crate::Node::phone_screen_ask`]).
    PhoneScreenOver {
        device: DeviceId,
        why: crate::PhoneScreenEnd,
    },
    /// The phone shown here refuses taps and keys sent to it (Xiaomi, until
    /// USB debugging (Security settings) is on).
    PhoneScreenTouchBlocked {
        device: DeviceId,
    },
    /// A phone ended a mirroring shown here and said why (`mirror.stop`'s
    /// `reason`): an app window's app couldn't start. `Mirroring` with `on:
    /// false` follows.
    MirrorEnded {
        device: DeviceId,
        session: u32,
        reason: String,
    },
    /// A phone's messages changed: in `thread`, or anywhere when `None`.
    SmsChanged {
        device: DeviceId,
        thread: Option<String>,
    },
    /// A paired phone asked to control this PC's mouse and keyboard while its
    /// `remote_input` toggle is off (emitted once per phone so the UI can show
    /// a one-time prompt; again if nobody answered that:
    /// [`crate::Node::remote_input_unanswered`]).
    RemoteInputRequested {
        device: DeviceId,
    },
    /// A paired phone asked to view this PC's screen while its `pc_mirror`
    /// toggle is off (so the PC UI can prompt the person at the PC).
    PcMirrorRequested {
        device: DeviceId,
        options: crate::MirrorStart,
    },
    /// A phone's home-screen wallpaper arrived (after
    /// [`Node::watch_wallpaper`](crate::Node::watch_wallpaper), and again
    /// when it changes): a checked JPEG, or no picture and why.
    Wallpaper {
        device: DeviceId,
        wallpaper: crate::Wallpaper,
    },
    /// A paired phone's quick settings state (on connect and on change).
    PhoneToggles {
        device: DeviceId,
        toggles: crate::PhoneToggles,
    },
    /// Proximity awareness (#862). On a phone: its verdict for PC `device`
    /// changed (or what it listens for). On a PC: what phone `device` said,
    /// `None` once it disconnects.
    Proximity {
        device: DeviceId,
        view: Option<crate::proximity::View>,
    },
    /// On a PC: phone `device` confirmed it moved away from this PC (`away`)
    /// or came back, for the "When phone moves away" and "When phone comes
    /// back" rules. Never from "can't tell" or the override.
    PhoneWalked {
        device: DeviceId,
        away: bool,
    },
    /// On a phone: PC `pc` asked to change this phone's limits for it
    /// ("Ask on phone"), so the app offers those settings.
    ProximityAsked {
        pc: DeviceId,
    },
    /// A paired PC's stored Wake-on-LAN info arrived, changed, or was cleared.
    WakeInfoChanged {
        device: DeviceId,
        can_wake: bool,
    },
    /// Reconnecting to a paired device by itself was turned off or back on
    /// ([`Node::set_reconnect`](crate::Node::set_reconnect)).
    ReconnectChanged {
        device: DeviceId,
        on: bool,
    },
    /// A paired device is reached over nothing but Bluetooth now, or in every way again
    /// ([`PairedDevice::bluetooth_only`]), or whether it can be changed (`there`:
    /// [`PairedDevice::bluetooth_only_there`], `possible`:
    /// [`PairedDevice::can_be_bluetooth_only`]). Also sent when nothing in it did.
    BluetoothOnlyChanged {
        device: DeviceId,
        on: bool,
        there: bool,
        possible: bool,
    },
    /// A paired device was found to have removed this one (`removed`), or it connected
    /// again after that ([`PairedDevice::removed_by_peer`]).
    RemovedByPeer {
        device: DeviceId,
        removed: bool,
    },
    /// A paired device that sleeps fell asleep or isn't asleep any more: it connected,
    /// was away for 12 hours, or was told to stay disconnected
    /// ([`PairedDevice::asleep`]). Right before the [`NodeEvent::LinkChanged`] it
    /// belongs to.
    AsleepChanged {
        device: DeviceId,
        asleep: bool,
    },
    /// The doorbell with a device ([`crate::doorbell`]) was set up, on a PC, or
    /// ended, on both sides.
    DoorbellChanged {
        device: DeviceId,
        set: bool,
    },
    /// A sleeping phone was woken and came by for what waits for it. It has no
    /// session and counts as asleep all the while.
    Visited {
        device: DeviceId,
    },
    /// On a device that sleeps: a paired device turned out not to know such devices, or
    /// to know them again ([`PairedDevice::too_old`]).
    TooOldChanged {
        device: DeviceId,
        too_old: bool,
    },
    /// What the system should announce for this device changed
    /// ([`Node::system_announcement`](crate::Node::system_announcement)).
    LanAnnouncementChanged,
    /// After [`Node::resume`](crate::Node::resume): the new sockets take nothing. The app
    /// shuts the node down and starts it again.
    NetworkStuck,
    /// A paired PC's Deck layout arrived or changed (`docs/protocol/deck.md`).
    DeckLayout {
        device: DeviceId,
        layout: crate::DeckLayout,
    },
    /// A paired PC's live Deck state arrived or changed (`docs/protocol/deck.md`).
    DeckState {
        device: DeviceId,
        state: crate::DeckState,
    },
    /// The audio outputs of a paired PC this phone looks at, each with its
    /// own volume ([`Node::watch_pc_outputs`](crate::Node::watch_pc_outputs), #1731).
    PcOutputs {
        device: DeviceId,
        outputs: Vec<crate::PcOutput>,
    },
    /// How this phone's controller on a paired PC vibrates now, as a game there asked
    /// (`remote.rumble`): 0 to 255 for each motor. Repeated while either is above 0, so
    /// without one for a second it's over.
    PadRumble {
        device: DeviceId,
        strong: u8,
        weak: u8,
    },
    /// The screens of a paired PC this phone looks at, each with its brightness
    /// ([`Node::watch_pc_backlights`](crate::Node::watch_pc_backlights)).
    PcBacklights {
        device: DeviceId,
        backlights: Vec<crate::PcBacklight>,
    },
    /// A paired device asked for this device's files while its toggle for them
    /// is off (`storage` on a phone, `pc_folders` on a PC). Emitted once per
    /// device, so the app can say so.
    StorageRequested {
        device: DeviceId,
    },
    /// A folder in a paired phone's shared storage changed (`docs/protocol/storage.md`).
    StorageChanged {
        device: DeviceId,
        path: String,
    },
    /// A paired phone's webcam stream started or stopped arriving on this PC.
    Webcam {
        device: DeviceId,
        on: bool,
        /// It stopped because the connection went: nobody stopped it.
        lost: bool,
    },
    /// A paired phone's microphone started or stopped arriving on this PC.
    Mic {
        device: DeviceId,
        on: bool,
        /// As in [`NodeEvent::Webcam`].
        lost: bool,
    },
    /// A paired PC's microphone for the call in progress (`call.audio`):
    /// 16 kHz mono 16-bit PCM for this phone to put into the call.
    CallAudioUplink {
        device: DeviceId,
        pcm: Vec<u8>,
    },
    /// A paired PC's test sound (`call.audio.test`): 16 kHz mono 16-bit PCM
    /// for this phone's speaker. The core sends it back to the PC itself.
    CallAudioTestUplink {
        device: DeviceId,
        pcm: Vec<u8>,
    },
    /// The test with a paired PC ended: the phone's speaker goes quiet.
    CallAudioTestEnded {
        device: DeviceId,
    },
    /// A paired PC requested a Continuity Camera capture on this phone.
    CameraCaptureRequested {
        device: DeviceId,
        request_id: String,
        mode: CameraCaptureMode,
    },
    /// A paired phone completed a Continuity Camera capture and sent the image to this PC.
    CameraCaptureReceived {
        device: DeviceId,
        request_id: String,
        mode: CameraCaptureMode,
        file_name: String,
        mime: String,
        width: u32,
        height: u32,
        data: Vec<u8>,
        saved_path: Option<PathBuf>,
    },
    /// A Continuity Camera capture was cancelled by the peer.
    CameraCaptureCancelled {
        device: DeviceId,
        request_id: String,
        reason: Option<String>,
    },
    /// The local timeline of items shared with paired devices changed.
    TimelineChanged,
    /// A paired device sent a note in the chat between them (#698), also on
    /// the timeline; for a notification while the chat isn't open.
    ChatReceived {
        device: DeviceId,
        id: String,
        text: String,
    },
    /// A paired device changed a note it had sent, to `text`, or a note in the chat with
    /// it was deleted there (`None`): for a notification that still shows it.
    ChatChanged {
        device: DeviceId,
        id: String,
        text: Option<String>,
    },
    /// LocalSend interop state or discovered LocalSend peers changed.
    LocalSendChanged,
    /// A PCM audio frame arrived from a paired PC (`audio.pcm`).
    PcAudioFrame {
        device: DeviceId,
        sample_rate: u32,
        channels: u8,
        pcm: Vec<u8>,
    },
    /// The persistent outgoing send queue changed.
    QueueChanged,
    /// Something queued for a device that sleeps waited as long as it may and won't be
    /// sent. Files stay in the queue as expired, for sending them again
    /// ([`Node::retry_queue_item`](crate::Node::retry_queue_item)); the rest is gone,
    /// so `link` has a link's address.
    QueueDropped {
        item: crate::QueueItem,
        link: Option<String>,
    },
    /// Queued outgoing items were dropped because a device was unpaired.
    QueueDroppedOnUnpair {
        peer: DeviceId,
        peer_name: String,
        dropped_count: u32,
    },
    /// Phone side: a UAC consent prompt on a paired Windows PC started a live,
    /// authenticated session (its first record decrypted). `yes_to_sign` is what
    /// this phone's answer key signs, after the owner's finger, to say Yes to it.
    SecureDesktopActive {
        device: DeviceId,
        session_id: [u8; 16],
        width: u32,
        height: u32,
        yes_to_sign: Vec<u8>,
    },
    /// Phone side: one authenticated picture of that prompt.
    SecureDesktopFrame {
        device: DeviceId,
        session_id: [u8; 16],
        width: u32,
        height: u32,
        jpeg: Vec<u8>,
    },
    /// Phone side: the helper went quiet (`live` false: the picture is stale, and
    /// no answer is sent) or came back.
    SecureDesktopLive {
        device: DeviceId,
        session_id: [u8; 16],
        live: bool,
    },
    /// Phone side: the session ended.
    SecureDesktopEnded {
        device: DeviceId,
        session_id: [u8; 16],
        reason: String,
    },
    /// Phone side: a PC's elevated setup step asks to enroll this phone and
    /// shows a code on its screen. Any paired PC can ask: the code box opens only
    /// once the owner says so (`Node::open_secure_desktop_code`). `replaces_pin`
    /// when this phone already trusts another key for that PC; `retry` after
    /// a code that didn't match (the PC now shows a new one).
    SecureDesktopEnrollAsk {
        device: DeviceId,
        replaces_pin: bool,
        retry: bool,
    },
    /// Phone side: enrollment finished (`enrolled`) or stopped, with a reason.
    SecureDesktopEnrollEnded {
        device: DeviceId,
        enrolled: bool,
        reason: String,
    },
}
