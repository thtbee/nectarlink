// SPDX-License-Identifier: MPL-2.0
use std::{fmt, path::PathBuf, sync::Arc};

use nectarlink_protocol::messages::{DeviceInfo, PowerLevel};

use crate::media::{MediaAction, MediaError};
use crate::{identity::KeyProtector, notifications::NotificationError};

/// The port the Linux apps take at their first start, if it's free: the one
/// `install.sh` opens in the firewall.
pub const DEFAULT_PORT: u16 = 7718;

/// What a [`Node`](crate::Node) deletes from this device as it starts, before anything can
/// read it: for people who want each session to begin empty (#1810). The app gives it once
/// for each time it was closed, not when only its window opens again.
///
/// Pinned clips, files, what still waits to be sent, devices and settings always stay.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StartEmpty {
    /// The clipboard history, but for pinned clips.
    pub clipboard: bool,
    /// The list of finished transfers. Never the files.
    pub transfers: bool,
    /// The chats: notes between devices that went out or came in, and the conversations
    /// collected from other apps' notifications.
    pub chats: bool,
    /// The rest of the Timeline.
    pub timeline: bool,
}

impl StartEmpty {
    /// Whether anything is to go.
    pub fn any(self) -> bool {
        self != Self::default()
    }
}

/// Configuration for starting a [`Node`](crate::Node).
#[derive(Clone)]
pub struct NodeConfig {
    /// Directory for the device key, trust store and caches.
    pub data_dir: PathBuf,
    /// This device's description, sent to peers.
    pub device: DeviceInfo,
    /// On a computer, what tells the account this app runs in from the others there
    /// (a Windows SID, a user ID), so a device paired with two of them keeps both.
    /// It never leaves this device: each peer gets a hash of it made for that peer
    /// alone, and only with an install ID in `device`. `None` on phones.
    pub account: Option<String>,
    /// On a computer, what its hardware says it is (the UUID in its firmware), so two
    /// computers with a copy of one system stay two devices. Goes out as `account` does:
    /// only as a hash made for each peer. `None` where the system doesn't tell.
    pub computer: Option<String>,
    /// The app version, e.g. "0.1.0".
    pub app_version: String,
    /// This device's power level (phones) or [`PowerLevel::NotApplicable`].
    pub power: PowerLevel,
    /// Allow connections through relay servers ("Reach my phone away from
    /// home"). Off by default: LAN only.
    pub away_mode: bool,
    /// Connect only through a USB cable: no Wi-Fi, mobile data or relay
    /// connections, and no local discovery. Off by default.
    pub usb_only: bool,
    /// Enable relay interface selection on Linux. An empty name uses system routing.
    #[cfg(target_os = "linux")]
    pub network_interface: Option<String>,
    /// Discover and announce on the local network via mDNS.
    pub lan_discovery: bool,
    /// Start as after [`Node::suspend`](crate::Node::suspend): nothing is dialed or
    /// accepted until [`Node::resume`](crate::Node::resume). For an app its system started
    /// without showing it.
    pub asleep: bool,
    /// Fixed UDP port to listen on (0 = any). A fixed port makes firewall
    /// rules simpler on the desktop.
    pub port: u16,
    /// Tried when any port will do and none was used before, so that a firewall
    /// rule made before the first start is for the right one ([`DEFAULT_PORT`]).
    /// The port in use is remembered: one that already has another keeps it.
    pub first_port: Option<u16>,
    /// How the device key is protected at rest. `None` uses the platform
    /// default (DPAPI on Windows).
    pub key_protector: Option<std::sync::Arc<dyn KeyProtector>>,
    /// Where received files go once complete. `None`: a `received` folder
    /// in `data_dir`.
    pub downloads_dir: Option<PathBuf>,
    /// `downloads_dir` is a folder the user picked. The app never makes one that's
    /// gone, as the user removed it: files go to `copied_on_from` then, if there is one.
    pub downloads_dir_picked: bool,
    /// The app copies files received into this folder on to another before it
    /// deletes them, so receiving there needs room for that copy too.
    pub copied_on_from: Option<PathBuf>,
    /// Capabilities this device offers beyond the ones every build does
    /// (docs/protocol/capabilities.md), e.g. `media.control`.
    pub capabilities: Vec<String>,
    /// TCP/UDP port for LocalSend v2.1 interop (defaults to 53317, or
    /// `NECTARLINK_LOCALSEND_PORT` when set).
    pub localsend_port: u16,
    /// Loopback TCP port on a phone (`127.0.0.1:<port>`) for the USB tunnel
    /// (`adb forward tcp:0 tcp:<usb_port>`). Typically `Some(53319)` on
    /// phones and `None` on PCs.
    pub usb_port: Option<u16>,
    /// Pair only with another device: one that turns out to be reached at this
    /// device's own address (another app here) is refused, unless adb opened
    /// the tunnel it comes through. Phones turn this on.
    pub pair_other_devices_only: bool,
    /// How long a password from another device stays on this clipboard.
    pub private_clip_lifetime: std::time::Duration,
    /// ADB server address on a PC (`127.0.0.1:5037`) for automatic USB
    /// detection, port forwarding, and USB auto-pairing.
    pub adb_server: Option<std::net::SocketAddr>,
    /// What's deleted from this device before anything can read it. Nothing by default.
    pub start_empty: StartEmpty,
    /// How connections pace bulk data (file transfers): the congestion
    /// controller and the flow-control windows.
    pub transport: TransportTuning,
    /// Tests only (the `test-support` feature): keep each connection on the
    /// path it opened on, so it doesn't move to the direct path two test nodes
    /// on one machine also have.
    #[cfg(feature = "test-support")]
    pub pin_first_path: bool,
    /// Tests only: how long a connection that didn't come through the cable waits before
    /// it's ignored, as on a busy device.
    #[cfg(feature = "test-support")]
    pub slow_to_ignore: std::time::Duration,
    /// Tests only (the `test-support` feature): bind LocalSend to port `0` so
    /// the OS picks a free port atomically rather than mapping `0` to `53317`.
    #[cfg(feature = "test-support")]
    pub localsend_ephemeral_port: bool,
    /// Tests only (the `test-support` feature): `false` keeps LocalSend off
    /// its multicast group (no announces sent or read, no asking this
    /// computer's LocalSend ports at start), so it lists only the peers a test
    /// probes. Every node of every test on one machine announces from one
    /// address, and the per-address cap would drop a test's own peer for them.
    #[cfg(feature = "test-support")]
    pub localsend_multicast: bool,
}

/// The congestion controller for connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Congestion {
    /// Loss-based (RFC 9438), noq's default: grows fast until the network
    /// drops packets, filling router buffers on the way.
    Cubic,
    /// Model-based (BBRv3): sends at the measured bottleneck rate and keeps
    /// the queue short.
    Bbr3,
    /// Loss-based (RFC 9002, the QUIC specification's own), with gentler
    /// growth than Cubic. Every lost packet costs it seconds on Wi-Fi.
    NewReno,
    /// By loss and by how long packets wait (`congestion.rs`). The default:
    /// see docs/technical/transfer-speed.md.
    Steady,
}

/// Transport settings for bulk data. The defaults are what ships; the
/// environment can override them for measurements on real networks:
/// `NECTARLINK_CONGESTION` (`cubic`, `bbr3`, `newreno`, `steady`) and
/// `NECTARLINK_WINDOW_MB` (the per-stream window; the connection gets twice it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransportTuning {
    pub congestion: Congestion,
    /// Bytes a single stream may have in flight.
    pub stream_window: u32,
    /// Bytes all streams of a connection may have in flight together.
    pub connection_window: u32,
    /// Hand the system several packets per send (UDP segmentation offload).
    /// Off for a network interface that refuses it, which costs a connection's
    /// first packets each time.
    pub segmentation_offload: bool,
}

impl Default for TransportTuning {
    fn default() -> Self {
        // Room for a file transfer to keep the link busy through Wi-Fi's
        // latency spikes (the QUIC defaults suit ~100 Mbit/s at 100 ms).
        TransportTuning {
            congestion: Congestion::Steady,
            stream_window: 16 << 20,
            connection_window: 32 << 20,
            segmentation_offload: true,
        }
    }
}

impl TransportTuning {
    /// The defaults, with any `NECTARLINK_CONGESTION` / `NECTARLINK_WINDOW_MB` override.
    pub fn from_env() -> Self {
        Self::parse(
            std::env::var("NECTARLINK_CONGESTION").ok().as_deref(),
            std::env::var("NECTARLINK_WINDOW_MB").ok().as_deref(),
        )
    }

    /// What makes the controller for each path of a connection.
    pub fn controller(&self) -> Arc<dyn iroh::endpoint::ControllerFactory + Send + Sync> {
        match self.congestion {
            Congestion::Cubic => Arc::new(noq_proto::congestion::CubicConfig::default()),
            Congestion::Bbr3 => Arc::new(noq_proto::congestion::Bbr3Config::default()),
            Congestion::NewReno => Arc::new(noq_proto::congestion::NewRenoConfig::default()),
            Congestion::Steady => Arc::new(crate::congestion::SteadyConfig),
        }
    }

    /// The defaults with the given overrides; unknown values keep the default.
    pub fn parse(congestion: Option<&str>, window_mb: Option<&str>) -> Self {
        let mut tuning = TransportTuning::default();
        match congestion.map(|c| c.trim().to_ascii_lowercase()).as_deref() {
            Some("cubic") => tuning.congestion = Congestion::Cubic,
            Some("bbr" | "bbr3") => tuning.congestion = Congestion::Bbr3,
            Some("steady") => tuning.congestion = Congestion::Steady,
            Some("newreno" | "reno") => tuning.congestion = Congestion::NewReno,
            _ => {}
        }
        if let Some(mb) =
            window_mb.and_then(|w| w.trim().parse::<u32>().ok()).filter(|mb| (1..=1024).contains(mb))
        {
            tuning.stream_window = mb << 20;
            tuning.connection_window = (mb << 20).saturating_mul(2);
        }
        tuning
    }
}

impl NodeConfig {
    pub fn new(data_dir: impl Into<PathBuf>, device: DeviceInfo, app_version: impl Into<String>) -> Self {
        let localsend_port = std::env::var("NECTARLINK_LOCALSEND_PORT")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(crate::LOCALSEND_DEFAULT_PORT);
        NodeConfig {
            data_dir: data_dir.into(),
            device,
            account: None,
            computer: None,
            app_version: app_version.into(),
            power: PowerLevel::NotApplicable,
            away_mode: false,
            usb_only: false,
            #[cfg(target_os = "linux")]
            network_interface: None,
            lan_discovery: true,
            asleep: false,
            port: 0,
            first_port: None,
            key_protector: None,
            downloads_dir: None,
            downloads_dir_picked: false,
            copied_on_from: None,
            capabilities: vec![nectarlink_protocol::capabilities::CAMERA_CONTINUITY.into()],
            localsend_port,
            usb_port: None,
            pair_other_devices_only: false,
            private_clip_lifetime: std::time::Duration::from_secs(60),
            adb_server: None,
            start_empty: StartEmpty::default(),
            transport: TransportTuning::from_env(),
            #[cfg(feature = "test-support")]
            pin_first_path: false,
            #[cfg(feature = "test-support")]
            slow_to_ignore: std::time::Duration::ZERO,
            #[cfg(feature = "test-support")]
            localsend_ephemeral_port: false,
            #[cfg(feature = "test-support")]
            localsend_multicast: true,
        }
    }
}

impl fmt::Debug for NodeConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NodeConfig")
            .field("data_dir", &self.data_dir)
            .field("device", &self.device)
            .field("app_version", &self.app_version)
            .field("power", &self.power)
            .field("away_mode", &self.away_mode)
            .field("usb_only", &self.usb_only)
            .field("lan_discovery", &self.lan_discovery)
            .field("asleep", &self.asleep)
            .field("port", &self.port)
            .field("localsend_port", &self.localsend_port)
            .field("usb_port", &self.usb_port)
            .field("adb_server", &self.adb_server)
            .field("transport", &self.transport)
            .field("downloads_dir", &self.downloads_dir)
            .finish_non_exhaustive()
    }
}

/// Platform services the app provides to the core.
///
/// Implemented by each app (Windows, Android). Calls may come from any
/// thread and must not block for long.
pub trait Platform: Send + Sync + 'static {
    /// This device's part of a problem report a paired device is making
    /// (`diag.ask`, docs/protocol/diag.md): what it says about itself, and
    /// its checks as `(check, outcome)`. Versions, hardware and settings
    /// from fixed lists, never names. `None` when it has nothing to add.
    fn diag_facts(&self) -> Option<(crate::diag::report::DeviceFacts, Vec<(String, String)>)> {
        None
    }

    /// Start ringing loudly (find my device), even on silent.
    fn start_ringing(&self) {}
    /// Stop ringing.
    fn stop_ringing(&self) {}

    /// Dismiss one of this device's notifications (a PC dismissed it).
    fn dismiss_notification(&self, _key: &str) -> Result<(), NotificationError> {
        Err(NotificationError::Unsupported)
    }
    /// Run an action of one of this device's notifications; `reply` holds
    /// the text for a reply action.
    fn run_notification_action(
        &self,
        _key: &str,
        _action: &str,
        _reply: Option<&str>,
    ) -> Result<(), NotificationError> {
        Err(NotificationError::Unsupported)
    }

    /// Put text on this device's clipboard (a paired device sent it).
    /// `Err` holds a reason for logs, never the text.
    fn set_clipboard(&self, _text: &str) -> Result<(), String> {
        Err("this device has no clipboard".into())
    }

    /// Put text (with optional HTML and RTF rich text) on this device's
    /// clipboard. Defaults to calling [`Platform::set_clipboard`].
    fn set_clipboard_rich(&self, text: &str, _html: Option<&str>, _rtf: Option<&str>) -> Result<(), String> {
        self.set_clipboard(text)
    }

    /// Put text the sender keeps out of clipboard history
    /// (`ClipSet::no_history`) on this device's clipboard. Defaults to
    /// [`Platform::set_clipboard_rich`]; a device whose clipboard is itself a
    /// record (a server's clipboard file) refuses it.
    fn set_clipboard_no_history(
        &self,
        text: &str,
        html: Option<&str>,
        rtf: Option<&str>,
    ) -> Result<(), String> {
        self.set_clipboard_rich(text, html, rtf)
    }

    /// Put a password or the like on this device's clipboard, marked private so
    /// clipboard tools leave it alone. Defaults to [`Platform::set_clipboard`].
    fn set_clipboard_private(&self, text: &str) -> Result<(), String> {
        self.set_clipboard(text)
    }

    /// Take a password a device sent off this clipboard, if `text` is still what's
    /// there. Anything copied since stays. Defaults to doing nothing.
    fn clear_clipboard_private(&self, _text: &str) {}

    /// Put an image on this device's clipboard (a paired device sent it).
    /// `mime` is `image/png` or `image/jpeg`.
    fn set_clipboard_image(&self, _mime: &str, _bytes: &[u8]) -> Result<(), String> {
        Err("this device has no clipboard".into())
    }

    /// Put an image on the active clipboard without adding it to history.
    fn set_clipboard_image_no_history(&self, mime: &str, bytes: &[u8]) -> Result<(), String> {
        self.set_clipboard_image(mime, bytes)
    }

    /// Requests a fresh biometric prompt for an already locked, signed-in
    /// session. `Err` says which check failed, for the phone to show.
    fn unlock_from_phone(&self, _phone: crate::DeviceId) -> Result<(), crate::unlock::FromPhoneRefusal> {
        Err(crate::unlock::FromPhoneRefusal::NotReady)
    }

    /// A paired phone asks this Linux PC to start an unlock: tells the lock screen
    /// that waits for it to begin an ordinary attempt. Unlocks nothing itself.
    /// `Err` says why there is none, for the phone to show. It must not block.
    fn linux_unlock_from_phone(
        &self,
        _phone: crate::DeviceId,
    ) -> Result<(), crate::unlock::FromPhoneRefusal> {
        Err(crate::unlock::FromPhoneRefusal::NotReady)
    }

    /// Lock or sleep this PC (a paired phone asked). A lock runs before the
    /// phone gets its answer, which says whether it worked; the others run
    /// after it. `Err` holds a reason for logs.
    fn power(&self, _action: crate::actions::PowerAction) -> Result<(), String> {
        Err("this device doesn't lock or sleep on request".into())
    }

    /// Whether a computer could be reaching this device through adb right
    /// now (USB debugging on with a cable in, or wireless debugging on). The
    /// USB tunnel's loopback port is open to any app on a phone, so pairing
    /// through it without pairing mode is only taken while this is true.
    /// True where nothing tells otherwise.
    fn adb_may_be_connected(&self) -> bool {
        true
    }

    /// Open a web link a paired device sent (http or https; checked).
    fn open_link(&self, _from: &nectarlink_protocol::DeviceId, _url: &str) -> Result<(), String> {
        Err("this device doesn't open links".into())
    }

    /// Show or update an ongoing or completed task notification sent by a paired
    /// device (`task.notify`, `docs/protocol/actions.md`).
    fn task_notify(
        &self,
        _from: &nectarlink_protocol::DeviceId,
        _task: &crate::TaskNotify,
    ) -> Result<(), String> {
        Err("this device doesn't show task notifications".into())
    }

    /// List photo and video albums on this phone (`photos.albums`).
    fn photo_albums(&self) -> Result<Vec<crate::PhotoAlbum>, String> {
        Err("this device doesn't share photos".into())
    }

    /// List photos and videos on this phone (or in `album`), newest first by
    /// date and then by a stable order of its own (`photos.list`). `before`
    /// is the previous page's last item (date and ID): list only what comes
    /// after it in that order; from the latest when `None`.
    fn photo_list(
        &self,
        _album: Option<&str>,
        _before: Option<(i64, &str)>,
        _limit: u32,
    ) -> Result<Vec<crate::PhotoItem>, String> {
        Err("this device doesn't share photos".into())
    }

    /// Small JPEG thumbnails for the requested item IDs (`photos.thumbs`).
    /// Items whose thumbnail can't be generated are omitted rather than
    /// failing the batch.
    fn photo_thumbs(&self, _ids: &[String]) -> Result<Vec<crate::PhotoThumb>, String> {
        Err("this device doesn't share photos".into())
    }

    /// Move these photos and videos to this phone's trash (`photos.delete`).
    /// Returns how many went: Android may not allow it.
    fn photo_delete(&self, _ids: &[String]) -> Result<u32, String> {
        Err("this device doesn't share photos".into())
    }

    /// Open a photo or video on this phone for sending it to a PC that asked
    /// (`photos.get`). `Err` (a reason for logs) when it's gone. `shows`: the
    /// PC asked only to show it, and shows these still image formats
    /// (lowercase extensions). A photo in another one is sent as a JPEG of
    /// it named `….jpg`, where this phone can make one. Empty: as it is.
    fn open_photo(&self, _id: &str, _shows: &[String]) -> Result<crate::OutgoingFile, String> {
        Err("this device doesn't share photos".into())
    }

    /// Like [`open_photo`](Self::open_photo) for a PC that keeps the photo and
    /// asked for JPEG: a HEIC or HEIF photo at its full size, with its date
    /// and place, named `….jpg`; anything else, and a photo this phone can't
    /// convert, as it is.
    fn open_photo_as_jpeg(&self, id: &str) -> Result<crate::OutgoingFile, String> {
        self.open_photo(id, &[])
    }

    /// The video of the Live Photo `id`; `None` for any other photo.
    fn open_live_video(&self, _id: &str) -> Option<crate::OutgoingFile> {
        None
    }

    /// Open the photo or video `id` to read a part of it (`photos.read`): a
    /// file that can be sought in, opened anew each time, as [`open_photo`](Self::open_photo)
    /// without formats gives it. `None` when it's gone, `Err` (a reason for
    /// logs) when it's there but can't be read now. A PC that plays a video
    /// asks for each MB of it, so what's costly is best done once and kept
    /// until a while after [`photo_read_over`](Self::photo_read_over). This may take as long as it
    /// has to: the PC waits, or stops the read.
    fn open_photo_to_read(&self, id: &str) -> Result<Option<crate::OutgoingFile>, String> {
        Ok(self
            .open_photo(id, &[])
            .inspect_err(|reason| tracing::info!(reason, "a photo to read from can't be opened"))
            .ok())
    }

    /// A read of `id` ended: called once for each
    /// [`open_photo_to_read`](Self::open_photo_to_read), also while that is still
    /// running, when the PC doesn't wait for it any more. It comes from another
    /// thread, so when the PC gives up at once it can even be the first of the
    /// two. Must not block.
    fn photo_read_over(&self, _id: &str) {}

    /// Whether opening a photo can take long: one that's only in the cloud has
    /// to come from there first. A PC that asks for photos then hears at once
    /// that they're coming, and they're opened after that.
    fn photos_open_slowly(&self) -> bool {
        false
    }

    /// The transfer an opened photo's file was for is over: a copy made for it
    /// can go.
    fn photo_file_done(&self, _path: &std::path::Path) {}

    /// Whether this phone's user chose which photos the app may see, so there
    /// are more than [`photo_list`](Self::photo_list) gives.
    fn photos_limited(&self) -> bool {
        false
    }

    /// Open a platform content reference (such as an Android `content://` URI
    /// with a persisted read permission) as a seekable file so queued transfers
    /// can read it at send time without copying it into `queue_staging` first.
    /// `Err` (a reason for logs) when the reference is gone or can't be read.
    fn open_uri(&self, _uri: &str) -> Result<std::fs::File, String> {
        Err("this device doesn't open content URIs".into())
    }

    /// Where a phone's screen (`session` 0, with its sound) or app window
    /// goes on this PC, when it starts streaming (after
    /// [`Node::mirror_start`](crate::Node::mirror_start)). `None` refuses
    /// the stream.
    fn mirror_sink(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _session: u32,
    ) -> Option<std::sync::Arc<dyn crate::MirrorSink>> {
        None
    }

    /// Keep PC screen starts and stops in control-stream order. Opt in only
    /// when the callbacks schedule capture without waiting for user consent.
    fn ordered_pc_mirror_control(&self) -> bool {
        false
    }

    /// A PC asked for this phone's screen: ask the user, then (if they
    /// agree) stream it with [`Node::mirror_open`](crate::Node::mirror_open).
    /// Or, with `options.app`, for an app in a window of its own: run it on
    /// a display of its own and stream that (no asking: that's Elevated).
    /// The stream's config packets carry `options.session`. `Err` (a
    /// reason for logs) when it can't.
    fn mirror_requested(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _options: &crate::MirrorStart,
    ) -> Result<(), String> {
        Err("this device doesn't share its screen".into())
    }

    /// Whether a PC that was allowed to use this one's screen as a monitor once,
    /// and lost its connection a moment ago, may have it back without a question:
    /// only while the person who said yes can still be the one at this PC. `false`
    /// when it's locked, or in any doubt.
    fn monitor_may_come_back(&self) -> bool {
        false
    }

    /// Whether another device than `peer` sees this PC's screen now, or did a moment ago
    /// and may be back at once. A monitor that comes back by itself waits for that.
    fn screen_is_anothers(&self, _peer: &nectarlink_protocol::DeviceId) -> bool {
        false
    }

    /// Whether this phone may be asked about or shown to another one now:
    /// unlocked, saying who looks, and used by someone here. Asked before a
    /// question goes up, when it's answered, and twice a second while the
    /// other one sees this screen; anything but `Ready` ends that.
    fn phone_screen_look(&self) -> crate::PhoneScreenLook {
        crate::PhoneScreenLook::Locked
    }
    /// Another phone or tablet asks to see this one's screen: ask this phone's
    /// user, then answer with
    /// [`Node::phone_screen_answer`](crate::Node::phone_screen_answer). After a
    /// yes, ask Android for the capture and stream it with
    /// [`Node::phone_screen_open`](crate::Node::phone_screen_open).
    fn phone_screen_asked(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _question: crate::PhoneScreenQuestion,
    ) -> crate::PhoneScreenAsk {
        crate::PhoneScreenAsk::CantAsk
    }
    /// The question or view `ask` is over: take the question away, stop the
    /// capture and lift every finger. May come for one that never went up.
    fn phone_screen_over(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _ask: u64,
        _why: crate::PhoneScreenEnd,
    ) {
    }
    /// A finger, a key or text from the device that sees this screen (checked,
    /// and only while it does). In order; must return quickly.
    fn phone_screen_input(&self, _peer: &nectarlink_protocol::DeviceId, _input: crate::MirrorInput) {}

    /// This PC's app windows, for a phone to pick one to view (`mirror.windows`).
    fn mirror_windows(&self, _previews: bool) -> Vec<crate::MirrorWindow> {
        Vec::new()
    }

    /// Screens available to this phone, default first (`mirror.displays`).
    /// None where it can only share the main one. A portal-based platform may
    /// return none until the phone's session is granted.
    fn mirror_displays(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _want_previews: bool,
    ) -> Vec<crate::MirrorDisplay> {
        Vec::new()
    }

    /// The PC stopped watching: stop sharing the screen or app window.
    fn mirror_stop_requested(&self, _peer: &nectarlink_protocol::DeviceId, _session: u32) {}

    /// The same from a device that numbers its mirrorings (`MirrorStart::run`): it's for the one
    /// with the number `run` and those before it. One the app started since, with a higher number,
    /// goes on: every stop comes here, also a late one, as a question about it may still be up. So
    /// an app that offers `MIRROR_RUN` compares the numbers itself. With `asked_here` it's one
    /// that this device asked the other for, and the number is this device's own.
    fn mirror_run_stopped(
        &self,
        peer: &nectarlink_protocol::DeviceId,
        session: u32,
        _run: u64,
        _asked_here: bool,
    ) {
        self.mirror_stop_requested(peer, session);
    }

    /// This phone's user doesn't let `peer` see it now: its mirroring was switched off, or the phone
    /// moved away from a PC that may only while it's near. What ran is stopped as always
    /// ([`Self::mirror_stop_requested`]), and nothing is kept for `peer` to come back to, as after
    /// a lost connection.
    fn mirror_forbidden(&self, _peer: &nectarlink_protocol::DeviceId) {}

    /// A paired PC asked to uninstall `pkg` (`mirror.apps.uninstall`, D349).
    /// `Ok` once it's gone; `Err` (a reason for logs) when it can't.
    fn app_uninstall_requested(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _pkg: &str,
    ) -> Result<(), String> {
        Err("this device doesn't uninstall apps".into())
    }

    /// A paired PC asked to do `action` (one of
    /// `nectarlink_protocol::messages::app_manage::ACTIONS`) to `pkg`, an app
    /// of the phone's main user (`mirror.apps.manage`, #762). The core has
    /// checked the PC may mirror and the message; the phone checks its own
    /// switch and the apps it protects. `Ok` once it's done.
    fn app_manage_requested(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _pkg: &str,
        _action: &str,
    ) -> Result<(), crate::AppManageRefusal> {
        Err(crate::AppManageRefusal::Unsupported)
    }

    /// A paired phone asked this PC to play its sound (`mirror.listen.ask`, #398).
    fn phone_sound_asked(&self, _peer: &nectarlink_protocol::DeviceId) {}

    /// A paired phone asked this PC to show its screen (`mirror.view.ask`): ask for it
    /// with [`Node::mirror_start`](crate::Node::mirror_start), as when the PC's own user
    /// does.
    fn phone_offers_screen(&self, _peer: &nectarlink_protocol::DeviceId) {}

    /// The PC's mouse or keyboard on this phone's mirrored screen or app
    /// window (checked, and only while it offers `mirror.input`, or
    /// `mirror.virtual_display` for app windows). Must return quickly.
    fn mirror_input(&self, _peer: &nectarlink_protocol::DeviceId, _session: u32, _input: crate::MirrorInput) {
    }

    /// Whether another PC may use its mouse on the screen it sees of this one at all.
    /// Without it `mirror.mouse` is dropped, and nobody is asked about it.
    fn takes_pc_mouse(&self) -> bool {
        false
    }

    /// The mouse of another PC on the screen it sees of this one (checked:
    /// `peer` may see it and use this PC's mouse and keyboard now). In order.
    fn mirror_mouse(&self, _peer: &nectarlink_protocol::DeviceId, _mouse: crate::MirrorMouse) {}

    /// The stylus of a phone viewing this PC's screen, as a pen tablet
    /// (checked: this PC offers `mirror.pen`, shares its screen with that
    /// phone and takes its input). `samples` are the ones not had before,
    /// oldest first, and none when the phone only repeated itself to say the
    /// pen is still where it was. Runs for every pen datagram: must not block.
    fn mirror_pen(&self, _peer: &nectarlink_protocol::DeviceId, _samples: &[crate::PenSample]) {}

    /// The PC's mouse came over the edge of its screen to this phone
    /// (`pointer.enter`), at `edge`, `y` of the way along it: show a pointer of
    /// this phone's own there, and say how its screen and moves measure. `Err`
    /// (a reason for logs) when it can't (it needs Elevated).
    fn pointer_enter(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _edge: crate::PointerEdge,
        _y: f32,
    ) -> Result<crate::PointerScreen, String> {
        Err("this device doesn't take the PC's mouse".into())
    }

    /// The PC's mouse moved on this phone. Must return quickly.
    fn pointer_move(&self, _peer: &nectarlink_protocol::DeviceId, _moved: crate::PointerMove) {}

    /// Where the pointer the PC's mouse moves is; `None` when it isn't showing.
    fn pointer_where(&self, _peer: &nectarlink_protocol::DeviceId) -> Option<crate::PointerAt> {
        None
    }

    /// The PC's mouse went back to the PC: put the pointer away.
    fn pointer_leave(&self, _peer: &nectarlink_protocol::DeviceId) {}

    /// The PC's decoder needs a fresh start: encode a keyframe next.
    fn mirror_keyframe_requested(&self, _peer: &nectarlink_protocol::DeviceId, _session: u32) {}

    /// The PC clicked a notification (its key) of the app in its window
    /// `session`, which is open: open its screen there (#879). Must return
    /// quickly.
    fn mirror_open_notification(&self, _peer: &nectarlink_protocol::DeviceId, _session: u32, _key: &str) {}

    /// The PC resized an app window (`session` != 0): resize its display and
    /// restart its encoder at `width x height` pixels, at `dpi` when given or
    /// `zoom` percent of the display's usual density when absent.
    fn mirror_resize_requested(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _session: u32,
        _width: u32,
        _height: u32,
        _zoom: u32,
        _dpi: Option<u32>,
    ) {
    }

    /// The PC wants this phone's sound sent to it, or left on the phone, while
    /// mirroring its screen.
    fn mirror_sound_requested(&self, _peer: &nectarlink_protocol::DeviceId, _on: bool) {}

    /// The other side set how loud the phone's sound plays on the PC
    /// (`0..=100`, #577): the PC's slider, or the phone's volume keys.
    fn mirror_volume_changed(&self, _peer: &nectarlink_protocol::DeviceId, _level: u8) {}

    /// The PC wants this phone's mirrored screen in landscape or portrait.
    fn mirror_rotate_requested(&self, _peer: &nectarlink_protocol::DeviceId, _landscape: bool) {}

    /// The PC changed `stay_awake` or `screen_off` while mirroring this phone's
    /// screen (`session == 0`).
    fn mirror_power_requested(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _stay_awake: bool,
        _screen_off: bool,
    ) {
    }

    /// The apps a PC may open in windows of their own (launchable ones),
    /// with small PNG icons (a PC asked). With `with_off`, also the launchable
    /// apps the user turned off, marked `off`, for a PC that may turn them on
    /// again (#762).
    fn phone_apps(&self, _with_off: bool) -> Result<Vec<crate::PhoneApp>, String> {
        Err("this device doesn't open apps in windows".into())
    }

    /// `mirror.apps.icons`: sharper icons of 1 to
    /// [`MIRROR_MAX_ICON_BATCH`](crate::MIRROR_MAX_ICON_BATCH) apps from
    /// [`phone_apps`](Self::phone_apps), each once, the main user's with no
    /// `user_id`. Answer with a PNG
    /// ([`is_valid_hd_icon`](crate::is_valid_hd_icon)) and the app list's
    /// revision ([`is_icon_rev`](crate::is_icon_rev)) under the same `pkg` and
    /// `user_id`; an app may be left out.
    fn phone_app_icons(&self, _apps: &[crate::AppIconKey]) -> Result<Vec<crate::PhoneAppIcon>, String> {
        Err("this device doesn't send app icons".into())
    }

    /// Every app of the phone's main user, for a PC that looks after them
    /// (`mirror.apps.all`, #762): preinstalled ones and ones without an icon
    /// too, turned off and removed ones, each marked (`system`, `off`,
    /// `removed`, `no_launcher`). No icons needed. Only a phone that offers
    /// `mirror.apps.all` is asked.
    fn all_phone_apps(&self) -> Result<Vec<crate::PhoneApp>, String> {
        Err("this device doesn't list all its apps".into())
    }

    /// This phone's latest conversations, newest first (a PC asked).
    fn sms_threads(&self, _limit: u32) -> Result<Vec<crate::SmsThread>, String> {
        Err("this device has no messages".into())
    }

    /// A conversation's messages before `before` (Unix ms; the latest when
    /// `None`), newest first.
    fn sms_messages(
        &self,
        _thread: &str,
        _before: Option<i64>,
        _limit: u32,
    ) -> Result<Vec<crate::SmsMessage>, String> {
        Err("this device has no messages".into())
    }

    /// The conversations after `before`, in the order of
    /// [`SmsPlace::order`](nectarlink_protocol::messages::SmsPlace::order), the greatest first
    /// (a PC asked; offered as `sms.history`).
    fn sms_threads_before(
        &self,
        _before: &crate::SmsPlace,
        _limit: u32,
    ) -> Result<Vec<crate::SmsThread>, String> {
        Err("this device has no messages".into())
    }

    /// The conversations with exactly `people`, their numbers however they're written (a PC
    /// asked; offered as `sms.history`).
    fn sms_threads_with(&self, _people: &[String]) -> Result<Vec<crate::SmsThread>, String> {
        Err("this device has no messages".into())
    }

    /// The messages with `text` in them after `before`, in the same order, each with its whole
    /// text, and the conversations they're in (a PC asked; offered as `sms.history`).
    fn sms_search(
        &self,
        _text: &str,
        _before: Option<&crate::SmsPlace>,
        _limit: u32,
    ) -> Result<crate::SmsResults, String> {
        Err("this device has no messages".into())
    }

    /// Send a text (checked: 1-20 recipients, not empty).
    fn sms_send(&self, _to: &[String], _body: &str) -> Result<(), String> {
        Err("this device doesn't send texts".into())
    }

    /// Send a text or MMS with optional image attachments (checked: 1-20
    /// recipients, body or attachments non-empty, attachment MIME and sizes
    /// within limits).
    fn send_sms_with_attachments(
        &self,
        to: &[String],
        body: &str,
        attachments: &[crate::SmsAttachment],
    ) -> Result<(), String> {
        if attachments.is_empty() {
            self.sms_send(to, body)
        } else {
            Err("MMS attachments are not supported on this device".into())
        }
    }

    /// The SIMs this phone texts from, and the one it uses without asking
    /// (a PC asked; offered as `sms.sims`).
    fn sms_sims(&self) -> Result<nectarlink_protocol::messages::CallSims, String> {
        Ok(Default::default())
    }

    /// Like [`send_sms_with_attachments`](Self::send_sms_with_attachments),
    /// on the SIM `sim` (an id from [`sms_sims`](Self::sms_sims)).
    fn send_sms_on(
        &self,
        to: &[String],
        body: &str,
        attachments: &[crate::SmsAttachment],
        _sim: &str,
    ) -> Result<(), String> {
        self.send_sms_with_attachments(to, body, attachments)
    }

    /// One group text (MMS) to everyone in `to`, so their replies go to the
    /// group (#720; offered as `sms.group`), on the SIM `sim` (an id from
    /// [`sms_sims`](Self::sms_sims)) or the default. Checked like
    /// [`send_sms_with_attachments`](Self::send_sms_with_attachments), with
    /// at least two numbers.
    fn send_group_sms(
        &self,
        _to: &[String],
        _body: &str,
        _attachments: &[crate::SmsAttachment],
        _sim: Option<&str>,
    ) -> Result<(), String> {
        Err("group texts aren't supported on this device".into())
    }

    /// Marks the received texts of the conversation `thread` read in the
    /// phone's own messages (a PC asked; offered as `sms.mark_read`).
    fn sms_mark_read(&self, _thread: &str) -> Result<(), String> {
        Err("this device can't mark texts read".into())
    }

    /// Marks the latest received text of the conversation `thread` (or the
    /// received text `message` names) unread in the phone's own messages (a PC
    /// asked; offered as `sms.mark_unread`).
    fn sms_mark_unread(&self, _thread: &str, _message: Option<&str>) -> Result<(), String> {
        Err("this device can't mark texts unread".into())
    }

    /// Deletes the conversation `thread`, or only the messages `messages`
    /// (ids from `sms_messages`) of it, from the phone's own messages (a PC
    /// asked, after its user chose to; offered as `sms.delete`). `before` (ms)
    /// comes with a whole conversation and only then: only what's dated up to
    /// the end of that second goes, so a text that arrived after the PC last
    /// looked stays.
    fn sms_delete(&self, _thread: &str, _messages: &[String], _before: Option<i64>) -> Result<(), String> {
        Err("this device can't delete texts".into())
    }

    /// A picture in a message: its type and bytes.
    fn sms_part(&self, _id: &str) -> Result<(String, Vec<u8>), String> {
        Err("this device has no messages".into())
    }

    /// Up to `limit` whole rows of `set` (texts, picture messages or the call
    /// history) whose phone number for the row (Android's `_id`) is greater
    /// than `after`, in increasing order, for a PC's backup
    /// (docs/protocol/backup.md). `Ok(None)` when this phone may not read that
    /// set (Android doesn't allow it). The core checks the switches first.
    fn backup_rows(
        &self,
        _set: crate::backup::BackupSet,
        _after: i64,
        _limit: u32,
    ) -> Result<Option<Vec<crate::backup::BackupRow>>, String> {
        Ok(None)
    }

    /// A picture message part's whole size, and at most `max` of its bytes
    /// from `offset` (none past the end), for a PC's backup.
    fn backup_part(&self, _id: i64, _offset: u64, _max: u32) -> Result<(u64, Vec<u8>), String> {
        Err("this device has no messages".into())
    }

    /// Up to `limit` contacts, as vCards, whose phone number for the contact
    /// (Android's `_id`) is greater than `after`, in increasing order, for a
    /// PC's backup (docs/protocol/backup.md §2.3). With `seen` and nothing
    /// changed since, only `same`. `Ok(None)` when this phone may not read
    /// its contacts. The core checks the switches first.
    fn backup_contacts(
        &self,
        _after: i64,
        _limit: u32,
        _seen: Option<&str>,
    ) -> Result<Option<crate::backup::BackupContacts>, String> {
        Ok(None)
    }

    /// Before replaying an active cellular call, report its end if the phone
    /// is idle. Return false if the state can't be checked.
    fn end_call_if_idle(&self, _id: &str) -> bool {
        false
    }

    /// Answer, decline or silence this phone's call `id` (a PC asked; the
    /// core checked it's the call in progress).
    fn call_command(&self, _id: &str, _command: crate::CallCommand) -> Result<(), String> {
        Err("this device doesn't take calls".into())
    }

    /// This phone's recent calls before `before` (Unix ms; the latest when
    /// `None`), newest first (a PC asked).
    fn call_log(&self, _before: Option<i64>, _limit: u32) -> Result<Vec<crate::CallLogEntry>, String> {
        Err("this device has no call history".into())
    }

    /// Place a call to `number` (or open the dialer with it filled in) on
    /// this phone (a PC asked; checked not blank).
    fn call_dial(&self, _number: &str) -> Result<(), String> {
        Err("this device doesn't place calls".into())
    }

    /// The SIMs (and calling apps) this phone places calls with, and the one
    /// it uses without asking (a PC asked; offered as `call.sims`).
    fn call_sims(&self) -> Result<nectarlink_protocol::messages::CallSims, String> {
        Ok(Default::default())
    }

    /// Like [`call_dial`](Self::call_dial), on the SIM `sim` (an id from
    /// [`call_sims`](Self::call_sims)).
    fn call_dial_on(&self, number: &str, _sim: &str) -> Result<(), String> {
        self.call_dial(number)
    }

    /// This phone's contacts matching `query` (or all with phone numbers
    /// when `None`), favorites first then alphabetical, skipping `offset`
    /// (a PC asked).
    fn contacts(
        &self,
        _query: Option<&str>,
        _offset: u32,
        _limit: u32,
    ) -> Result<Vec<crate::Contact>, String> {
        Err("this device has no contacts".into())
    }

    /// Play on phone: a paired PC offers to stream what `player` plays
    /// (`title`). The phone shows the offer; taking it starts mirroring with
    /// `watch` set to `player`. With `file`, the phone plays that video file
    /// itself instead, read with [`Node::watch_file_read`](crate::Node::watch_file_read).
    fn watch_offered(
        &self,
        _from: &nectarlink_protocol::DeviceId,
        _player: &str,
        _title: Option<&str>,
        _file: Option<&nectarlink_protocol::messages::WatchFile>,
    ) -> Result<(), String> {
        Err("this device doesn't show a PC's playback".into())
    }

    /// Run a command on one of this device's media players (a paired device
    /// asked); `position` is set for [`MediaAction::Seek`].
    fn media_command(
        &self,
        _player: &str,
        _action: MediaAction,
        _position: Option<u64>,
    ) -> Result<(), MediaError> {
        Err(MediaError::Unsupported)
    }

    /// Inject pointer, keyboard or presentation input from a paired phone
    /// (`docs/protocol/remote.md`).
    fn remote_input(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _input: crate::RemoteInput,
    ) -> Result<(), String> {
        Err("this device doesn't take remote input".into())
    }

    /// Sets a paired phone's game controller on this PC to `pad`, plugging
    /// it in if needed, or unplugs it (`None`) (`docs/protocol/remote.md`
    /// §3.1). With `wait` (a reliable request), returns once it's done, and
    /// [`crate::PAD_DRIVER_MISSING`] when the platform's driver isn't there;
    /// without, it must not block (it runs for every datagram).
    fn remote_pad(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _pad: Option<crate::PadState>,
        _wait: bool,
    ) -> Result<(), String> {
        Err("this device has no game controller".into())
    }

    /// Everything a paired phone has down on this PC now
    /// (`docs/protocol/remote.md` §3.5). It comes again every 100 ms while
    /// anything is down. The platform ignores one that isn't newer, by session and
    /// then `n`, and lets go of everything a second after the last. Must not
    /// block: the session's next message waits for it.
    fn remote_hold(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _hold: crate::RemoteHold,
    ) -> Result<(), String> {
        Err("this device holds no keys".into())
    }

    /// This phone's home-screen wallpaper for a PC's Home
    /// (`docs/protocol/wallpaper.md`): a JPEG of [`crate::wallpaper::MAX_SIDE`]
    /// pixels and [`crate::wallpaper::MAX_BYTES`] at most, or no picture and
    /// why (`crate::wallpaper::LIVE` and the rest). Called off the async
    /// runtime: reading and shrinking the picture may take a moment.
    fn phone_wallpaper(&self) -> crate::Wallpaper {
        crate::Wallpaper::without(crate::wallpaper::NONE)
    }

    /// Change one of this phone's quick settings (`phone.toggle.set`,
    /// `docs/protocol/toggles.md`). `id` and `value` have been validated and
    /// checked against this phone's capabilities. `Err` holds a reason for logs.
    fn set_phone_toggle(&self, _id: &str, _value: &crate::PhoneToggleValue) -> Result<(), String> {
        Err("this device has no phone toggles".into())
    }

    /// Unlock the PC with this phone (ADR 0009), enrolling: after asking its
    /// owner, and only with a strong biometric, wrap `key` with a key kept in
    /// the phone's secure hardware for `pc` and `user` and return it wrapped.
    /// Blocks while the owner answers (up to [`crate::unlock::ENROLL_TTL`]).
    fn unlock_wrap(
        &self,
        _pc: &nectarlink_protocol::DeviceId,
        _ask: &crate::unlock::Ask,
        _key: &[u8],
    ) -> Result<Vec<u8>, crate::unlock::KeyRefusal> {
        Err(crate::unlock::KeyRefusal::Unsupported)
    }

    /// Unlock the PC with this phone: after the owner's strong biometric,
    /// unwrap `wrapped` and return the key. Blocks while the owner answers (up
    /// to [`crate::unlock::REQUEST_TTL`]).
    fn unlock_unwrap(
        &self,
        _pc: &nectarlink_protocol::DeviceId,
        _ask: &crate::unlock::Ask,
        _wrapped: &[u8],
    ) -> Result<Vec<u8>, crate::unlock::KeyRefusal> {
        Err(crate::unlock::KeyRefusal::Unsupported)
    }

    /// Unlock the PC with this phone: delete the keys kept for `pc` (for
    /// `user`, or all of them).
    fn unlock_forget(&self, _pc: &nectarlink_protocol::DeviceId, _user: Option<&str>) {}

    /// Enroll a per-account biometric key and return its uncompressed P-256 public point.
    fn linux_unlock_enroll(
        &self,
        _pc: &nectarlink_protocol::DeviceId,
        _ask: &crate::linux_unlock::Ask,
        _attempt: &crate::linux_unlock::Attempt,
    ) -> Result<Vec<u8>, crate::unlock::KeyRefusal> {
        Err(crate::unlock::KeyRefusal::Unsupported)
    }

    /// Sign a Linux challenge with the enrolled key after a fresh biometric.
    fn linux_unlock_sign(
        &self,
        _pc: &nectarlink_protocol::DeviceId,
        _uid: u32,
        _transcript: &[u8],
        _attempt: &crate::linux_unlock::Attempt,
    ) -> Result<Vec<u8>, crate::unlock::KeyRefusal> {
        Err(crate::unlock::KeyRefusal::Unsupported)
    }

    /// Delete the corresponding key for this PC, or all of its Linux keys.
    fn linux_unlock_forget(&self, _pc: &nectarlink_protocol::DeviceId, _uid: Option<u32>) {}

    /// Run a Deck tile's action on this PC (`deck.press`, `docs/protocol/deck.md`).
    /// `tile` has been validated against the current Deck layout and the
    /// required per-device toggles (`remote_input`, plus `commands` for
    /// `run_command` tiles). `Err` holds a reason for logs.
    fn deck_press(&self, _from: &nectarlink_protocol::DeviceId, _tile: &str) -> Result<(), String> {
        Err("this device has no deck actions".into())
    }

    /// Change this PC's master speaker volume (`0..=100`) and/or mute state
    /// (`pc.audio.set`, `docs/protocol/deck.md` §2.5). `volume` and `muted`
    /// have been validated and the per-device permission checked.
    fn set_pc_audio(
        &self,
        _from: &nectarlink_protocol::DeviceId,
        _volume: Option<u8>,
        _muted: Option<bool>,
    ) -> Result<(), String> {
        Err("this device has no PC audio controls".into())
    }

    /// The same for the phone's volume buttons (`pc.audio.set` with `keys`,
    /// #643). A PC can press its own volume keys instead, so its volume
    /// pop-up shows; by default it's [`Self::set_pc_audio`].
    fn set_pc_audio_by_keys(
        &self,
        from: &nectarlink_protocol::DeviceId,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<(), String> {
        self.set_pc_audio(from, volume, muted)
    }

    /// Turn this PC's Wi-Fi and/or Bluetooth on or off (`pc.radio.set`,
    /// #636). The per-device permission has been checked.
    fn set_pc_radio(
        &self,
        _from: &nectarlink_protocol::DeviceId,
        _wifi: Option<bool>,
        _bluetooth: Option<bool>,
    ) -> Result<(), String> {
        Err("this device can't switch its radios".into())
    }

    /// Make `id`, one of this PC's `output_devices`, the default audio output
    /// (`pc.audio.set { output }`). The ID has been validated and the
    /// per-device permission checked.
    fn set_pc_audio_output(&self, _from: &nectarlink_protocol::DeviceId, _id: &str) -> Result<(), String> {
        Err("this device can't switch its audio output".into())
    }

    /// This PC's audio outputs that are there now, each with its own volume
    /// and mute (`pc.outputs`, `docs/protocol/deck.md` §2.8). Read only while
    /// a phone looks at them. Call [`crate::Node::pc_outputs_changed`] after a change.
    fn pc_outputs(&self) -> Vec<crate::PcOutput> {
        Vec::new()
    }

    /// Change the volume (`0..=100`) and/or mute of `id`, one of
    /// [`Self::pc_outputs`], and of no other output (`pc.output.set`). The
    /// per-device permission has been checked.
    fn set_pc_output(
        &self,
        _from: &nectarlink_protocol::DeviceId,
        _id: &str,
        _volume: Option<u8>,
        _muted: Option<bool>,
    ) -> Result<(), String> {
        Err("this device has no audio outputs to set".into())
    }

    /// A phone looks at [`Self::pc_outputs`] now (`on`), or none does any
    /// more: follow the volume of every output only meanwhile.
    fn watch_pc_outputs(&self, _on: bool) {}

    /// This PC's screens whose brightness it can set now, each with its level
    /// (`pc.backlights`, `docs/protocol/deck.md` §2.9). Read only while a phone
    /// looks at them. Call [`crate::Node::pc_backlights_changed`] after a change.
    fn pc_backlights(&self) -> Vec<crate::PcBacklight> {
        Vec::new()
    }

    /// Set the brightness (`0..=100`) of `id`, one of [`Self::pc_backlights`],
    /// and of no other screen (`pc.backlight.set`). The per-device permission has
    /// been checked. `Err` holds a reason for logs.
    fn set_pc_backlight(
        &self,
        _from: &nectarlink_protocol::DeviceId,
        _id: &str,
        _brightness: u8,
    ) -> Result<(), String> {
        Err("this device can't set its screens' brightness".into())
    }

    /// A phone looks at [`Self::pc_backlights`] now (`on`), or none does any
    /// more: look for changes made on the PC only meanwhile.
    fn watch_pc_backlights(&self, _on: bool) {}

    /// List immediate children of `path` (`""` for the shared storage root) on
    /// this phone (`storage.list`, `docs/protocol/storage.md`).
    fn storage_list(&self, _path: &str) -> Result<Vec<crate::StorageEntry>, crate::StorageError> {
        Err(crate::StorageError::Unsupported)
    }

    /// What tells the storage `path` is on from another one, such as an SD card's own ID: two
    /// cards can have the same name. `None` when that can't be told.
    fn storage_id(&self, _path: &str) -> Option<String> {
        None
    }

    /// How much room the storage `path` is on has. `None` when that can't be told.
    fn storage_space(&self, _path: &str) -> Option<crate::StorageSpace> {
        None
    }

    /// Open a file in this phone's shared storage for ranged reading (`storage.read`).
    fn storage_open_read(&self, _path: &str) -> Result<crate::StorageReadFile, crate::StorageError> {
        Err(crate::StorageError::Unsupported)
    }

    /// A folder on the same storage as `path` where an upload to it waits until
    /// it's whole, so [`Self::storage_write`] can rename it into place. `None`
    /// uses the app's own data folder.
    fn storage_staging_dir(&self, _path: &str) -> Option<std::path::PathBuf> {
        None
    }

    /// Commit a fully staged upload (`staged`) to `path` in this phone's shared
    /// storage (`storage.write`).
    fn storage_write(
        &self,
        _path: &str,
        _staged: &std::path::Path,
        _modified: Option<i64>,
    ) -> Result<crate::StorageWriteDone, crate::StorageError> {
        Err(crate::StorageError::Unsupported)
    }

    /// Create directory `path` in this phone's shared storage (`storage.mkdir`).
    fn storage_mkdir(&self, _path: &str) -> Result<(), crate::StorageError> {
        Err(crate::StorageError::Unsupported)
    }

    /// Rename or move `from` to `to` in this phone's shared storage (`storage.rename`).
    /// With `replace`, a file already at `to` is replaced; without it, or with a
    /// folder there, the rename fails.
    fn storage_rename(&self, _from: &str, _to: &str, _replace: bool) -> Result<(), crate::StorageError> {
        Err(crate::StorageError::Unsupported)
    }

    /// Delete `path` in this phone's shared storage (`storage.delete`). Media
    /// items move to the phone's trash where supported; otherwise deletion
    /// requires `confirmed == true`.
    fn storage_delete(&self, _path: &str, _confirmed: bool) -> Result<(), crate::StorageError> {
        Err(crate::StorageError::Unsupported)
    }

    /// Delete the folder at `path` in this phone's shared storage only if
    /// nothing at all is in it, also nothing `storage_list` leaves out.
    fn storage_remove_empty_folder(&self, _path: &str) -> Result<(), crate::StorageError> {
        Err(crate::StorageError::Unsupported)
    }

    /// Return a small JPEG thumbnail (<= 32 KiB, ~256 px) for a photo or video
    /// at `path` in this phone's shared storage (`storage.thumb`).
    fn storage_thumb(&self, _path: &str) -> Result<Vec<u8>, crate::StorageError> {
        Err(crate::StorageError::Unsupported)
    }

    /// Where a phone's webcam video stream goes on this PC when it starts
    /// streaming (`docs/protocol/webcam.md`). `None` refuses the stream.
    fn webcam_sink(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
    ) -> Option<std::sync::Arc<dyn crate::WebcamSink>> {
        None
    }

    /// A PC asked this phone to start streaming its camera (or updated camera /
    /// resolution while already streaming): prompt the user for consent (or
    /// update the running stream) and stream with [`Node::webcam_open`](crate::Node::webcam_open).
    fn webcam_requested(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _options: &crate::WebcamStart,
    ) -> Result<(), String> {
        Err("this device doesn't stream a camera".into())
    }

    /// Where a phone's microphone goes on this PC when it starts streaming
    /// (`docs/protocol/mic.md`). `None` refuses the stream.
    fn mic_sink(&self, _peer: &nectarlink_protocol::DeviceId) -> Option<std::sync::Arc<dyn crate::MicSink>> {
        None
    }

    /// A paired PC asked for this phone's microphone: ask the user, then
    /// stream with [`Node::mic_open`](crate::Node::mic_open).
    fn mic_requested(&self, _peer: &nectarlink_protocol::DeviceId) -> Result<(), String> {
        Err("this device doesn't stream its microphone".into())
    }

    /// The PC stopped listening to this phone's microphone: stop recording.
    fn mic_stop_requested(&self, _peer: &nectarlink_protocol::DeviceId) {}

    /// Phone side (#862): PC `pc` (named `pc_name`) asks for something
    /// "Mirroring and control only while I'm near" covers, and this phone
    /// can't tell whether it's near (Bluetooth off, Nearby devices not
    /// allowed, the PC not sending its signal). Ask the owner "Allow once?"
    /// on the phone and block until they answer; `what` says what's asked
    /// (`mirror`, `app_window`, `sound`, `camera`, `microphone`, `storage`,
    /// `photo_delete`, `phone_toggle`). The default refuses.
    fn proximity_allow_once(&self, _pc: &nectarlink_protocol::DeviceId, _pc_name: &str, _what: &str) -> bool {
        false
    }

    /// Where a call's sound from a phone goes on this PC (`call.audio`):
    /// `Some` only while this PC asked that phone for it.
    fn call_audio_sink(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
    ) -> Option<std::sync::Arc<dyn crate::MicSink>> {
        None
    }

    /// Where a test's sound comes back to on this PC (`call.audio.test`):
    /// `Some` only while this PC asked that phone for a test.
    fn call_audio_test_sink(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
    ) -> Option<std::sync::Arc<dyn crate::MicSink>> {
        None
    }

    /// A paired PC asked for call `call_id`'s sound: get ready to carry it,
    /// then stream with [`Node::call_audio_open`](crate::Node::call_audio_open).
    /// An error refuses (the phone can't reach the call's sound).
    fn call_audio_requested(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _call_id: &str,
    ) -> Result<(), String> {
        Err("this device doesn't carry a call's sound".into())
    }

    /// A paired PC asked which apps are in a voice chat on this phone now.
    fn call_audio_apps(&self, _peer: &nectarlink_protocol::DeviceId) -> crate::CallAudioApps {
        Default::default()
    }

    /// A paired PC asked for an app's voice chat: the app `package`, or the
    /// app call `call_id`. As [`Platform::call_audio_requested`]; the error
    /// says why, and the PC shows it.
    fn call_audio_app_requested(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _package: Option<&str>,
        _call_id: Option<&str>,
    ) -> Result<(), String> {
        Err("this device doesn't carry an app's voice chat".into())
    }

    /// The other side stopped the call's sound (`call.audio.stop`).
    fn call_audio_stop_requested(&self, _peer: &nectarlink_protocol::DeviceId) {}

    /// The phone stopped carrying the call's sound by itself while the call
    /// went on (`call.audio.stop` with reason `lost`): its system stopped
    /// letting it reach the sound. The sound is back on the phone; a PC says so.
    fn call_audio_lost(&self, peer: &nectarlink_protocol::DeviceId) {
        self.call_audio_stop_requested(peer);
    }

    /// The PC stopped using this phone's webcam: stop streaming.
    fn webcam_stop_requested(&self, _peer: &nectarlink_protocol::DeviceId) {}

    /// The PC's webcam decoder needs a fresh keyframe (`webcam.keyframe`).
    fn webcam_keyframe_requested(&self, _peer: &nectarlink_protocol::DeviceId) {}

    /// A PC asked this phone to change how its camera focuses, exposes and
    /// balances white (`webcam.control`, `docs/protocol/webcam.md` §5): apply
    /// all of it or none, and answer with what the camera can do now and
    /// where its controls are. Only called when the phone offers `camera.controls`.
    fn webcam_control_requested(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _control: &crate::WebcamControl,
    ) -> Result<crate::WebcamControls, crate::WebcamControlRefusal> {
        Err(crate::WebcamControlRefusal::Unsupported)
    }

    /// A phone told this PC what its camera can do and where its controls are
    /// (`webcam.controls`), on its own: the stream started, the camera
    /// changed or its user changed a control on the phone.
    fn webcam_controls_reported(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _controls: &crate::WebcamControls,
    ) {
    }

    /// A paired PC requested a Continuity Camera capture (`camera.capture.request`).
    /// Return `Ok(())` if the phone launched or queued the capture UI, or `Err(reason)` if unavailable.
    fn camera_capture_requested(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _request: &crate::CameraCaptureRequest,
    ) -> Result<(), String> {
        Err("camera capture not supported on this device".into())
    }

    /// The peer cancelled an in-flight Continuity Camera capture (`camera.capture.cancel`).
    fn camera_capture_cancelled(&self, _peer: &nectarlink_protocol::DeviceId, _request_id: &str) {}

    /// PC side: a paired phone with `remote_input` on opened or checked remote
    /// control (`remote.check`). Used on Windows to wake the secure-desktop
    /// helper if `winsta0\Winlogon` is already up.
    fn remote_checked(&self, _peer: &nectarlink_protocol::DeviceId) {}

    /// PC side: a phone with remote control on sent an `sd.*` message for the
    /// SYSTEM helper or the elevated setup step. The desktop app relays it
    /// unread; it can't read or forge what's inside.
    fn secure_desktop_message(
        &self,
        _peer: &nectarlink_protocol::DeviceId,
        _env: nectarlink_protocol::Envelope,
    ) {
    }

    /// PC side: `peer` disconnected, was unpaired, or lost remote control, so
    /// any secure-desktop relay or enrollment for it stops.
    fn secure_desktop_peer_gone(&self, _peer: &nectarlink_protocol::DeviceId) {}
}

/// A platform that does nothing; useful for tests and headless tools.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopPlatform;

impl Platform for NoopPlatform {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_overrides_parse_and_bad_values_keep_the_defaults() {
        let default = TransportTuning::default();
        assert_eq!(TransportTuning::parse(None, None), default);
        assert_eq!(default.congestion, Congestion::Steady);
        assert_eq!(TransportTuning::parse(Some("cubic"), None).congestion, Congestion::Cubic);
        assert_eq!(TransportTuning::parse(Some(" BBR3 "), None).congestion, Congestion::Bbr3);
        assert_eq!(TransportTuning::parse(Some("bbr"), None).congestion, Congestion::Bbr3);
        assert_eq!(TransportTuning::parse(Some("newreno"), None).congestion, Congestion::NewReno);
        assert_eq!(TransportTuning::parse(Some("steady"), None).congestion, Congestion::Steady);
        assert_eq!(TransportTuning::parse(Some("vegas"), None), default, "unknown controller");
        let small = TransportTuning::parse(None, Some("4"));
        assert_eq!((small.stream_window, small.connection_window), (4 << 20, 8 << 20));
        assert_eq!(TransportTuning::parse(None, Some("0")), default, "a zero window would stall");
        assert_eq!(TransportTuning::parse(None, Some("lots")), default);
    }
}
