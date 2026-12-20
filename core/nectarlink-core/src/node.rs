// SPDX-License-Identifier: MPL-2.0
//! [`Node`]: the core's entry point. Owns the network endpoint, the trust
//! store, live sessions and one reconnect supervisor per paired device.

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex, RwLock, Weak},
    time::Duration,
};

use iroh::{
    Endpoint, EndpointAddr, RelayMap, RelayMode, Watcher,
    address_lookup::{DnsAddressLookup, MemoryLookup, PkarrResolver},
    endpoint::{
        ConnectError, ConnectingError, Connection, ConnectionError, PortmapperConfig, QuicTransportConfig,
        VarInt, presets,
    },
    endpoint_info::{EndpointInfo, UserData},
    protocol::{AcceptError, ProtocolHandler, Router},
};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use nectarlink_protocol::{
    ALPN_PAIR, ALPN_SESSION, DeviceId, Envelope, ErrorCode, capabilities,
    messages::{
        Battery, ClipSet, DeviceInfo, DeviceKind, HelloUpdate, MediaCommand, MediaPlayer, Notification,
        NotifyAction, NotifyKey, PermAsk, PowerLevel, Ring, types,
    },
    pairing::PairingUri,
};
use tokio::sync::{Notify, broadcast};
use tokio_util::sync::CancellationToken;

use crate::{
    Error, NodeConfig, Platform, Result,
    events::{ConnectionPath, DiscoveredDevice, LinkState, NodeEvent, PairedDevice, PairingEvent},
    features::{self, CapabilityMatrix, DeviceFacts, MatrixInputs},
    identity,
    notifications::{self, Feed},
    pairing::{self, PairingState},
    relays::{
        self, HomeRelay, RelayEdit, RelayEditError, RelayProbe, RelayRoute, RelaySettings, RelaySnapshot,
    },
    session::{self, CLOSE_DUPLICATE, CLOSE_NORMAL, REQUEST_TIMEOUT, Session},
    store::Store,
    transfer,
};

const DIAL_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a peer has to confirm it read a transfer's cancel (see
/// `Shared::deliver_transfer_cancels`); a slow link can take a while.
const CANCEL_CONFIRM_TIMEOUT: Duration = Duration::from_secs(20);
const BACKOFF_MIN: Duration = Duration::from_secs(1);
/// The longest wait between redials of an offline device. Waking for a
/// handshake every 30 s all night kept phones from sleeping; a network change,
/// a LAN sighting, the PC dialing in or the phone being unlocked
/// (`network_changed`) all redial at once anyway.
const BACKOFF_MAX: Duration = Duration::from_secs(120);
/// The per-device setting behind [`Node::set_reconnect`], on unless the user
/// turned it off. Not one of the toggles the apps list.
const RECONNECT_TOGGLE: &str = "reconnect";
/// How long the device with the higher ID waits before dialing (see `maintain`).
const DEFER_DIAL: Duration = Duration::from_millis(750);
/// How long a phone plugged into a PC waits for the PC to dial through the cable before
/// dialing itself (see [`Shared::usb_tunnel_inbound`]).
const USB_DIAL_GRACE: Duration = Duration::from_secs(6);
/// Broadcast channel capacity for [`NodeEvent`]s: large enough to absorb initial
/// notification snapshots and multi-peer capability/state bursts without lagging
/// UI or FFI subscribers.
const EVENT_CAPACITY: usize = 2048;
/// A connection with no traffic for this long is dead, and a quiet one gets a
/// keep-alive this often. Both match iroh's own per-path limits (it pings an
/// idle path every 5 s and drops one silent for 15 s), so a device that
/// drops off shows as offline within ~15 s. Shorter kept the phone's Wi-Fi
/// and CPU from ever sleeping on a connected phone.
pub(crate) const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(5);
const IDLE_TIMEOUT: Duration = Duration::from_secs(15);
/// How often this device asks the LAN who's there (mDNS). Answers to others'
/// queries go out at once either way, so only a device showing a nearby list
/// (pairing) needs to ask often; asking every 700 ms all the time kept phones
/// awake (`Node::set_discovery_fast`). While the Android screen is off,
/// periodic announcements/queries slow further to [`MDNS_SCREEN_OFF`] without
/// stopping LAN discovery (`Node::set_screen_interactive`).
const MDNS_FAST: Duration = Duration::from_millis(700);
const MDNS_SLOW: Duration = Duration::from_secs(30);
const MDNS_SCREEN_OFF: Duration = Duration::from_secs(300);

/// Base mDNS query/announcement cadence for the current state.
fn mdns_cadence(fast: bool, screen_interactive: bool) -> Duration {
    if fast {
        MDNS_FAST
    } else if screen_interactive {
        MDNS_SLOW
    } else {
        MDNS_SCREEN_OFF
    }
}
/// How long opening a stream the PC asked for (its screen, an app window)
/// waits for the connection to come back if it just dropped or was replaced.
const STREAM_RECONNECT_WAIT: Duration = Duration::from_secs(10);

/// Capabilities every build offers.
const BASE_CAPABILITIES: &[&str] = &[
    capabilities::CORE_PING,
    capabilities::DEVICE_BATTERY,
    capabilities::DEVICE_RING,
    capabilities::FILES_TRANSFER,
    capabilities::CLIP_IMAGE,
    capabilities::CLIP_NO_HISTORY,
    capabilities::MEDIA_REMOTE,
    capabilities::LINK_OPEN,
    capabilities::TASK_NOTIFY,
    capabilities::UPDATE_HINT,
    capabilities::MIRROR_PACE,
    capabilities::DIAG_REPORT,
    capabilities::DIAG_LINK,
    capabilities::NOTIFY_HIDE,
    capabilities::NOTIFY_POSTED_SAME_PICTURES,
    capabilities::CHAT_MESSAGES,
];

/// What a server without a screen (`DeviceKind::Server`, #731) offers of
/// [`BASE_CAPABILITIES`]: it has no battery, browser, media, clipboard images
/// or notifications, so it doesn't claim them. The rest it adds itself.
const HEADLESS_BASE_CAPABILITIES: &[&str] = &[
    capabilities::CORE_PING,
    capabilities::DEVICE_RING,
    capabilities::FILES_TRANSFER,
    capabilities::UPDATE_HINT,
    capabilities::DIAG_LINK,
];

/// Offered by every phone and tablet: proximity awareness (#862), judged by
/// the PC's beacon in either form.
const PHONE_PROXIMITY: &[&str] = &[
    capabilities::PROXIMITY,
    capabilities::BEACON_PROXIMITY,
    capabilities::BEACON_UUID,
    capabilities::PROXIMITY_ASK,
];

/// This device's mutable description, sent to peers.
#[derive(Debug, Clone)]
pub(crate) struct LocalState {
    pub app_version: String,
    /// Never with an install ID: the app's is the install's secret, kept in
    /// `install_key` ([`crate::identity::split_install_secret`]).
    pub device: DeviceInfo,
    /// Makes the install ID each peer sees once a pairing is confirmed.
    pub install_key: Option<crate::identity::InstallKey>,
    pub power: PowerLevel,
    pub extra_capabilities: Vec<String>,
    pub battery: Option<Battery>,
    /// Watching adb for USB phones: can start a phone's Elevated helper over USB.
    pub adb: bool,
}

impl LocalState {
    /// This install's ID as `peer` sees it, if the app gave a secret.
    pub fn install_id_for(&self, peer: &DeviceId) -> Option<String> {
        self.install_key.as_ref().map(|key| key.id_for(peer))
    }

    /// The capabilities every build of this kind of device offers.
    fn base_capabilities(&self) -> &'static [&'static str] {
        if self.device.kind == DeviceKind::Server { HEADLESS_BASE_CAPABILITIES } else { BASE_CAPABILITIES }
    }

    pub fn capabilities(&self) -> Vec<String> {
        let mut caps: Vec<String> = self.base_capabilities().iter().map(|c| (*c).to_owned()).collect();
        if self.device.kind == DeviceKind::Server {
            // No camera to take photos into, and no beacon to judge nearness by.
        } else if matches!(self.device.kind, DeviceKind::Phone | DeviceKind::Tablet) {
            // Takes a PC's beacon secret (`crate::beacon`).
            caps.push(capabilities::BEACON_ROTATING.to_owned());
            // Judges nearness by it, in either form (`crate::proximity`).
            caps.extend(PHONE_PROXIMITY.iter().map(|c| (*c).to_owned()));
        } else {
            caps.push(capabilities::CAMERA_CONTINUITY.to_owned());
            caps.push(capabilities::PROXIMITY.to_owned());
        }
        for cap in &self.extra_capabilities {
            if !caps.contains(cap) {
                caps.push(cap.clone());
            }
        }
        if self.adb {
            caps.push(capabilities::ELEVATED_USB.to_owned());
        }
        caps
    }

    /// Whether this device offers `cap`: `capabilities()` without building the list.
    pub fn offers(&self, cap: &str) -> bool {
        let pc = matches!(self.device.kind, DeviceKind::Desktop | DeviceKind::Laptop | DeviceKind::Unknown);
        self.base_capabilities().contains(&cap)
            || (cap == capabilities::CAMERA_CONTINUITY && pc)
            || ((cap == capabilities::BEACON_ROTATING || PHONE_PROXIMITY.contains(&cap))
                && matches!(self.device.kind, DeviceKind::Phone | DeviceKind::Tablet))
            || (cap == capabilities::PROXIMITY && pc)
            || self.extra_capabilities.iter().any(|c| c == cap)
            || (self.adb && cap == capabilities::ELEVATED_USB)
    }
}

struct Supervisor {
    wake: Arc<Notify>,
    /// Set with a wake for a change on this device ([`DialView::own_change`]).
    own_change: Arc<std::sync::atomic::AtomicBool>,
    /// Set with a wake when Reconnect is turned back on
    /// ([`Shared::wake_supervisor_for_reconnect_on`]): the wait for a redial
    /// ends at once and the backoff starts over.
    reconnect_on: Arc<std::sync::atomic::AtomicBool>,
    cancel: CancellationToken,
}

/// A PC's reader of a phone's mirroring: the phone, the session, video or sound.
pub(crate) type MirrorStop = (DeviceId, u32, &'static str);

/// State shared by the node, its sessions and background tasks.
/// Notifications kept for listing and search as they arrive, at most: the
/// oldest goes first. (A full snapshot is what the phone shows, which Android
/// itself limits.)
const NOTIFICATION_HISTORY_MAX: usize = 1000;

pub(crate) struct Shared {
    pub id: DeviceId,
    secret: iroh::SecretKey,
    pub endpoint: Endpoint,
    pub store: Store,
    pub platform: Arc<dyn Platform>,
    pub local: RwLock<LocalState>,
    pub pairing: PairingState,
    pub cancel: CancellationToken,
    events: broadcast::Sender<NodeEvent>,
    /// What an app that fell behind the events needs again (see [`crate::Resync`]).
    latest: Mutex<crate::resync::LatestState>,
    sessions: Mutex<HashMap<DeviceId, Arc<Session>>>,
    links: Mutex<HashMap<DeviceId, LinkState>>,
    supervisors: Mutex<HashMap<DeviceId, Supervisor>>,
    discovered: Mutex<HashMap<DeviceId, DiscoveredDevice>>,
    /// Last LAN mDNS sighting per peer (timestamp and announced socket addresses).
    lan_seen: Mutex<HashMap<DeviceId, (std::time::Instant, Vec<SocketAddr>)>>,
    /// When each peer was last heard on the network itself: any mDNS
    /// announcement (`DiscoveryEvent::Heard`, even an unchanged one) or a
    /// LocalSend sighting. Unlike `lan_seen`, a lookup answered from mDNS's
    /// cache during a dial doesn't count.
    lan_heard: Mutex<HashMap<DeviceId, std::time::Instant>>,
    /// Peers whose dial timeouts already restarted mDNS since they were last
    /// connected or the network last changed: a peer that is simply off gets
    /// one restart, not one every cooldown all night.
    mdns_retried: Mutex<std::collections::HashSet<DeviceId>>,
    /// This device's addresses as the last network change found them, to
    /// tell a change that only brought an interface up from one that took
    /// something away. `None` until the first change.
    networks_seen: Mutex<Option<Arc<[netdev::ipnet::IpNet]>>>,
    /// Each paired device's LocalSend fingerprint, from its hello: the
    /// LocalSend nearby list leaves those devices out.
    paired_localsend: Mutex<HashMap<DeviceId, String>>,
    /// The newest build this device heard of, per channel (`announce_update`),
    /// for peers that connect later.
    update_hints: Mutex<HashMap<String, String>>,
    /// The running mDNS's task and its current query/announcement cadence
    /// (`install_mdns_locked`); `None` without LAN discovery.
    lan_discovery: Mutex<Option<(CancellationToken, Duration)>>,
    /// Whether the UI wants fast mDNS polling (nearby pairing screen open).
    discovery_fast: std::sync::atomic::AtomicBool,
    /// Whether the Android screen is interactive (on). When `false`, periodic
    /// mDNS announcements/queries slow to [`MDNS_SCREEN_OFF`].
    screen_interactive: std::sync::atomic::AtomicBool,
    /// Serializes starting, stopping, and cadence-swapping mDNS.
    /// Holds the last forced restart attempt across all peer supervisors.
    mdns_switch: Mutex<Option<std::time::Instant>>,
    /// LAN discovery should be running (it may have failed to start, #466).
    lan_wanted: std::sync::atomic::AtomicBool,
    /// A task is trying to start LAN discovery again.
    lan_retrying: std::sync::atomic::AtomicBool,
    /// Per incoming `(peer, offer_id)`: whose turn it is on its part files, and
    /// how to tell the one running to stop.
    #[allow(clippy::type_complexity)]
    pub(crate) incoming_turns:
        Mutex<HashMap<(DeviceId, String), (Arc<tokio::sync::Mutex<()>>, CancellationToken)>>,
    /// Consecutive dials per peer since last connected that didn't reach it
    /// directly: no answer, or only a path that isn't allowed. A dial the
    /// peer answered and then refused isn't one: the network worked.
    dial_failures: Mutex<HashMap<DeviceId, u32>>,
    /// Peers whose last answer to a dial was "reconnect off": the user
    /// turned reconnecting to this device off on that one.
    declined_by_peer: Mutex<std::collections::HashSet<DeviceId>>,
    /// Session connections per peer whose handshake is under way, from just before
    /// this device greets the other until the session is registered (or isn't).
    /// Turning reconnecting off closes them ([`Shared::begin_handshake`]).
    handshakes: Mutex<HashMap<DeviceId, Vec<Connection>>>,
    /// The last capability matrix emitted per device, to emit only changes.
    matrices: Mutex<HashMap<DeviceId, CapabilityMatrix>>,
    /// The toggles each peer has on for this device, as it last announced
    /// them (`hello.update.allows`). Kept while it's away; unknown for
    /// peers before 0.1.7.
    peer_allows: Mutex<HashMap<DeviceId, std::collections::BTreeSet<String>>>,
    pub(crate) away_mode: std::sync::atomic::AtomicBool,
    /// Only USB connections are allowed: nothing is dialed, accepted,
    /// announced or looked up over any network.
    usb_only: std::sync::atomic::AtomicBool,
    /// Whether this device has a network a paired device could be on: Wi-Fi,
    /// Ethernet, a VPN or its own hotspot (#397). True unless the platform
    /// says otherwise.
    local_network: std::sync::atomic::AtomicBool,
    /// The IPv4 addresses mDNS runs on, as the platform names them
    /// ([`Node::set_lan_addresses`]). Empty: the one the OS picks.
    mdns_addresses: Arc<std::sync::RwLock<std::collections::BTreeSet<std::net::Ipv4Addr>>>,
    /// This device's own networks (interface address and prefix, and whether
    /// it's a USB network) and the routers its default interface goes
    /// through: one cache, read again when a caller needs it fresher than it
    /// is or the network changed (`own_networks`, `default_gateways`,
    /// [`crate::session::Session::path`], [`crate::usb_net::LocalNetworks`]).
    pub(crate) local_nets: Arc<crate::usb_net::LocalNetworks>,
    /// Paired devices seen on a direct path at this device's default gateway,
    /// with that gateway: this device is on their hotspot, so every packet to
    /// any of their addresses goes to them first (#945).
    router_peers: Mutex<HashMap<DeviceId, crate::session::Gateway>>,
    relay_settings: Mutex<RelaySettings>,
    relay_map: RelayMap,
    /// Wakes the task that keeps the relays iroh checks against in line with
    /// how the paired devices are connected (`watch_relay_scope`).
    relay_scope: Arc<Notify>,
    #[cfg(target_os = "linux")]
    relay_connector: Option<crate::direct_network::RelayConnector>,
    memory: MemoryLookup,
    /// Publishes the home relay while internet lookups are on, kept across
    /// the lookups being rebuilt (`add_internet_lookups`).
    pkarr: Mutex<Option<Arc<crate::pkarr::Publisher>>>,
    /// This device's notifications, when it mirrors them (phones).
    pub notifications: Feed,
    /// Local notification history for fast listing and substring search.
    pub(crate) notification_history: Mutex<Vec<Notification>>,
    /// This device's media players (docs/protocol/media.md).
    pub players: crate::media::Players,
    pub(crate) rings: crate::ring::Rings,
    /// This phone's call in progress (docs/protocol/calls.md).
    pub(crate) calls: crate::calls::Current,
    /// On a PC: the call each phone last said was going on (#1348).
    pub(crate) shown_calls: crate::calls::Shown,
    /// This phone's quick settings state (docs/protocol/toggles.md).
    pub(crate) toggles: crate::toggles::Current,
    /// Who watches this phone's wallpaper, and which phones this PC asked
    /// for theirs (docs/protocol/wallpaper.md).
    pub(crate) wallpaper: crate::wallpaper::State,
    /// This PC's Wake-on-LAN adapter addresses (docs/protocol/actions.md).
    pub(crate) wake_info: crate::actions::CurrentWakeInfo,
    /// This PC's beacon secret once read or made (`crate::beacon`).
    beacon_key: Mutex<Option<[u8; 32]>>,
    /// Proximity awareness (#862): the phone's verdicts and gates, the PC's
    /// reports from phones (`crate::proximity`).
    pub(crate) proximity: crate::proximity::Hub,
    /// Active watched tasks on this PC (`task.notify`, `docs/protocol/actions.md`).
    pub(crate) tasks: crate::actions::ActiveTasks,
    /// This PC's Deck layout and live state, and connected PCs' Decks (docs/protocol/deck.md).
    pub(crate) deck: crate::deck::Current,
    /// Stop signals for phone screens shown here, by phone.
    pub(crate) mirror_stops: Mutex<HashMap<MirrorStop, Arc<tokio::sync::Notify>>>,
    /// Active outgoing mirror session IDs requested by peers (`(peer, session)`).
    pub(crate) outgoing_mirror_sessions: Mutex<std::collections::HashSet<(DeviceId, u32)>>,
    /// Peers granted one-time reverse-mirror consent for the current session.
    pub(crate) pc_mirror_sessions: Mutex<std::collections::HashSet<DeviceId>>,
    /// Phones allowed to view this PC's webcam for this connection only.
    pub(crate) pc_camera_sessions: Mutex<std::collections::HashSet<DeviceId>>,
    /// Phones whose view of this PC (session 0) is its webcam, not its screen,
    /// so stopping or revoking one leaves the other alone.
    pub(crate) pc_camera_views: Mutex<std::collections::HashSet<DeviceId>>,
    /// Play on phone offers this PC made, by phone: the player and when.
    pub(crate) watch_offers: Mutex<HashMap<DeviceId, crate::media::WatchOffer>>,
    /// Stop signals for phone webcam streams arriving here, by phone.
    pub(crate) webcam_stops: Mutex<HashMap<DeviceId, Arc<tokio::sync::Notify>>>,
    /// Stop signals for phone microphone streams arriving here, by phone.
    /// Problem-report requests in flight, both ways.
    pub(crate) diag_asks: crate::diag_ask::State,
    pub(crate) mic_stops: Mutex<HashMap<DeviceId, Arc<tokio::sync::Notify>>>,
    /// Stop signals for a call's sound arriving here, by peer.
    pub(crate) call_audio_stops: Mutex<HashMap<DeviceId, Arc<tokio::sync::Notify>>>,
    /// On a phone: the call whose sound it lost while the call went on, which
    /// stays on the phone from then on (`crate::call_audio`, #1343).
    pub(crate) call_audio_lost: Mutex<Option<String>>,
    /// Tests of a call's sound under way (no call), by peer, with their stop signals.
    pub(crate) call_audio_tests: Mutex<HashMap<DeviceId, Arc<tokio::sync::Notify>>>,
    /// Peers whose link test stream this device is answering now: one at a
    /// time each (`crate::link_test`).
    pub(crate) link_tests: Mutex<std::collections::HashSet<DeviceId>>,
    /// Per-peer rate limiters and prompt state for remote input.
    pub(crate) remote: Mutex<crate::remote::RemoteState>,
    /// Pens going to PCs and coming in from phones (`crate::pen`).
    pub(crate) pens: Mutex<crate::pen::Pens>,
    /// This PC's unlock requests to phones and its record of failures (ADR 0009).
    pub(crate) unlock_requests: Mutex<crate::unlock::Requests>,
    /// Phone side: each PC's declined or unanswered unlock prompts, so a PC can't
    /// keep asking this phone's owner.
    pub(crate) unlock_prompts: Mutex<HashMap<DeviceId, crate::unlock::Requests>>,
    pub(crate) linux_unlock_activity: crate::linux_unlock::Activity,
    /// Per-peer prompt state and open folders for the storage service.
    pub(crate) storage: Mutex<crate::storage::StorageState>,
    /// Encrypted-at-rest history of the last 50 clips exchanged with peers.
    pub(crate) clipboard_history: crate::clipboard_history::ClipboardHistoryStore,
    /// Smart suggestion for the most recently received text clip, if any.
    pub(crate) last_clip_suggestion: Mutex<Option<(DeviceId, crate::ClipSuggestion)>>,
    pub(crate) private_clip_lifetime: std::time::Duration,
    /// LocalSend v2.1 discovery, server, and outgoing transfers.
    pub(crate) localsend: crate::localsend::LocalSendState,
    /// Bound loopback TCP port for the phone-side USB tunnel listener (0 if disabled).
    pub(crate) usb_listener_port: std::sync::atomic::AtomicU16,
    /// Active loopback UDP bridge ports mapped to the `DeviceId` their `UsbHello` claimed.
    pub(crate) usb_bridge_ports: Arc<Mutex<HashMap<u16, DeviceId>>>,
    /// USB tunnels whose plaintext `UsbHello` arrived but whose QUIC identity is not yet verified.
    pub(crate) usb_pending: Mutex<HashMap<u16, PendingUsbTunnel>>,
    /// Loopback UDP bridge ports that carry a Bluetooth link rather than a USB cable.
    pub(crate) bt_bridge_ports: Arc<Mutex<std::collections::HashSet<u16>>>,
    /// Bound loopback TCP port the phone's Bluetooth links are piped into (0 if not started).
    pub(crate) bt_listener_port: std::sync::atomic::AtomicU16,
    /// Active USB tunnel peers mapped to their local UDP bridge address and cancellation token.
    pub(crate) usb_peers: Arc<Mutex<HashMap<DeviceId, (SocketAddr, CancellationToken)>>>,
    /// The adb serial, adb server, and local UDP bridge port each USB-tunnelled phone is on.
    pub(crate) usb_serials: Mutex<HashMap<DeviceId, (String, SocketAddr, u16)>>,
    /// Online wireless adb serials (`adb connect`, Wireless debugging) seen by the adb
    /// watcher, paired with their adb server address. Used only to start Elevated without
    /// opening a USB tunnel.
    pub(crate) wireless_adb_serials: Mutex<HashMap<String, SocketAddr>>,
    /// Elevated helpers started over adb (USB or wireless), by phone: each keeps the adb
    /// serial it was started on so it stops when that adb connection ends.
    pub(crate) usb_helpers: Mutex<HashMap<DeviceId, (String, tokio::task::JoinHandle<()>)>>,
    /// Peers whose USB tunnel this device accepted (a phone plugged into that PC).
    pub(crate) usb_inbound: Mutex<std::collections::HashSet<DeviceId>>,
    /// USB peers that are only paired by hand (Android emulators).
    pub(crate) usb_manual_pair: Mutex<std::collections::HashSet<DeviceId>>,
    /// Phone: the nonces PCs gave it through adb, each for that PC and good for one tunnel.
    pub(crate) usb_nonces: crate::usb::UsbNonces,
    /// Bridge ports of the USB tunnels adb opened: the ones this PC opened, and the ones
    /// a PC opened into this phone with a nonce it gave for itself first. Pairing over one needs no
    /// pairing mode ([`Shared::may_pair_over_usb`]).
    pub(crate) usb_adb_ports: Mutex<std::collections::HashSet<u16>>,
    /// Wakes the PC-side ADB watcher immediately on `refresh()` or `poke_usb()`.
    pub(crate) usb_poke: Arc<Notify>,
    /// Wakes the persistent send-queue coordinator when items are enqueued, retried, or sessions change.
    pub(crate) queue_notify: Arc<Notify>,
    /// How long offline clipboard sends wait before expiring (`OfflineClipboardExpiry::to_atomic`, #1300).
    pub(crate) offline_clipboard_expiry_ms: std::sync::atomic::AtomicI64,
    /// Wakes the clipboard history expiry task when a clip is saved or the limits change.
    pub(crate) clipboard_expiry: Arc<Notify>,
    /// Peers currently being drained by a per-peer queue runner task.
    /// Each device and lane whose queue is being worked through now.
    pub(crate) queue_active_peers: Mutex<std::collections::HashSet<(DeviceId, crate::store::QueueLane)>>,
    /// Number of wake-up ticks executed by `run_queue_coordinator`.
    pub(crate) queue_coordinator_ticks: std::sync::atomic::AtomicUsize,
    pub data_dir: std::path::PathBuf,
    /// Where received files go. It can change while the node runs; each
    /// transfer reads it once, so files already coming in keep their folder.
    downloads_dir: std::sync::RwLock<std::path::PathBuf>,
    /// Remembered save and staging folders for in-flight or paused incoming
    /// transfers (keyed by `(peer, offer_id)`), plus per-transfer destination overrides.
    pub(crate) incoming_targets: Mutex<HashMap<(DeviceId, String), IncomingTarget>>,
    /// In-flight `PHOTOS_GET` requests that expect a custom `save_to` folder,
    /// counted per peer so an early `FILES_OFFER` waits briefly for `PHOTOS_SENDING`.
    pub(crate) pending_photo_fetches: Mutex<HashMap<DeviceId, usize>>,
    pub(crate) pending_photo_notify: Arc<Notify>,
    /// Destination `.nectarlink-incoming` roots remembered across restarts so
    /// orphaned partials in custom folders (photo backup, Save to PC) are swept
    /// and resumed after restart.
    pub(crate) remembered_staging_roots: Mutex<std::collections::HashSet<std::path::PathBuf>>,
    /// Remembered staging roots that recently timed out on probe (e.g. offline
    /// SMB/mapped drive), skipped during cooldown so normal sends never stall.
    unresponsive_staging_roots: Mutex<HashMap<std::path::PathBuf, std::time::Instant>>,
    /// Serializes atomic writes to `incoming_roots.json` so concurrent updates
    /// never overwrite newer state with a stale snapshot.
    staging_roots_io_lock: Mutex<()>,
    /// Earlier `downloads_dir` values seen during this run, so a transfer
    /// started before `set_downloads_dir` still finds its staging folder.
    pub(crate) prior_downloads_dirs: Mutex<Vec<std::path::PathBuf>>,
    /// Running or paused transfers, to pause, resume, or cancel them.
    transfers: Mutex<HashMap<String, TransferControl>>,
    /// Transfer IDs cancelled by either side (persisted in `cancelled_transfers`),
    /// checked under `transfers` -> `cancelled_transfers` lock order so a cancel
    /// and a new offer/delivery can never race past each other.
    cancelled_transfers: Mutex<std::collections::HashSet<(DeviceId, String)>>,
    /// The node's runtime, for work started from non-async callers.
    pub(crate) runtime: tokio::runtime::Handle,
    /// One Away mode change at a time.
    away_switch: tokio::sync::Mutex<()>,
    /// Tests only (`test-support`): lets a test unpin a connection that started
    /// pinned to its initial path.
    #[cfg(feature = "test-support")]
    pin_first_path: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Tests only (`test-support`): places a test is stopping this node at.
    #[cfg(feature = "test-support")]
    pub(crate) holds: crate::test_support::Holds,
}

/// How long a receiver's resume that overtook its pause still counts: the
/// two travel on different streams of one connection, so well under this.
const EARLY_RESUME_WINDOW: Duration = Duration::from_secs(10);

pub(crate) struct IncomingTarget {
    pub save_to: std::path::PathBuf,
    pub staging_dir: Option<std::path::PathBuf>,
    pub on_destination: bool,
    pub updated_at: std::time::Instant,
}

/// RAII guard for an in-flight `PHOTOS_GET` request carrying a custom `save_to`.
pub(crate) struct PendingPhotoFetchGuard<'a> {
    shared: &'a Shared,
    peer: DeviceId,
}

impl Drop for PendingPhotoFetchGuard<'_> {
    fn drop(&mut self) {
        {
            let mut map = lock(&self.shared.pending_photo_fetches);
            if let Some(count) = map.get_mut(&self.peer) {
                if *count <= 1 {
                    map.remove(&self.peer);
                } else {
                    *count -= 1;
                }
            }
        }
        self.shared.pending_photo_notify.notify_waiters();
    }
}

/// Maximum number of custom `.nectarlink-incoming` roots remembered on disk for
/// startup orphan cleanup.
const MAX_REMEMBERED_STAGING_ROOTS: usize = 32;
/// How long `Node::start` waits for `downloads_dir/.nectarlink-incoming` cleanup
/// before continuing so an offline network share never hangs startup.
const STARTUP_CLEAN_TIMEOUT: Duration = Duration::from_secs(2);
/// Upper bound for probing a single remembered custom staging root for an
/// existing partial so an offline SMB/mapped drive never stalls incoming sends.
const REMEMBERED_ROOT_PROBE_TIMEOUT: Duration = Duration::from_millis(250);
/// Cooldown after a remembered staging root times out before probing it again.
const UNRESPONSIVE_ROOT_COOLDOWN: Duration = Duration::from_secs(60);

fn load_remembered_staging_roots(
    data_dir: &std::path::Path,
) -> std::collections::HashSet<std::path::PathBuf> {
    let path = data_dir.join("incoming_roots.json");
    let Ok(bytes) = std::fs::read(&path) else {
        return std::collections::HashSet::new();
    };
    serde_json::from_slice::<Vec<std::path::PathBuf>>(&bytes)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            p.is_absolute()
                && p.file_name().is_some_and(|n| n == transfer::INCOMING_STAGING_DIR)
                && p.parent().is_some()
        })
        .take(MAX_REMEMBERED_STAGING_ROOTS)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IncomingRegisterError {
    /// Another peer already owns this transfer ID.
    IdInUse,
    /// This transfer was already cancelled by either side.
    Cancelled,
}

pub(crate) struct TransferControl {
    pub cancel: CancellationToken,
    pub paused: tokio::sync::watch::Sender<bool>,
    pub peer: DeviceId,
    pub direction: transfer::Direction,
    pub paused_transfer: Option<transfer::Transfer>,
    pub running: bool,
    /// How an incoming transfer was last shown when its receive attempt
    /// ended (paused or waiting), so a cancel can still end its row.
    pub last: Option<transfer::Transfer>,
    /// When the receiver's `files.resume` came in while this sender didn't
    /// know it was paused yet: the resume travels on the control stream and
    /// can overtake the paused transfer stream's reset.
    pub early_resume: Option<std::time::Instant>,
    /// Driven by a local node task (such as `storage_save`) rather than a
    /// `files.*` stream, so pause/resume/cancel never send `files.resume` or
    /// `files.cancel` on the wire.
    pub local_only: bool,
}

pub(crate) struct PendingUsbTunnel {
    pub peer: DeviceId,
    pub name: String,
    pub bridge_addr: SocketAddr,
    pub cancel: CancellationToken,
    pub inbound: bool,
    pub auto_pair: bool,
    pub serial: Option<(String, SocketAddr)>,
    pub on_verified: Option<Box<dyn FnOnce() + Send>>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared").field("id", &self.id).finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub fn emit(&self, event: NodeEvent) {
        lock(&self.latest).note(&event);
        crate::diag::health::observe(&event);
        // No subscribers is fine; events are a UI convenience.
        let _ = self.events.send(event);
    }

    pub(crate) fn desired_mdns_cadence(&self) -> (bool, Duration) {
        use std::sync::atomic::Ordering::Relaxed;
        let fast = self.discovery_fast.load(Relaxed);
        let interactive = self.screen_interactive.load(Relaxed);
        (fast, mdns_cadence(fast, interactive))
    }

    /// Whether this device can be paired with nearby right now: it shows a
    /// pairing code (its pairing screen is open) or a list of nearby devices.
    fn open_to_nearby_pairing(&self) -> bool {
        self.discovery_fast.load(std::sync::atomic::Ordering::Relaxed) || self.pairing.is_hosting()
    }

    /// The name this device announces on the LAN now: its own while LAN
    /// discovery runs and it's open to nearby pairing, none otherwise.
    fn lan_announcement(&self) -> Option<UserData> {
        if lock(&self.lan_discovery).is_none() || !self.open_to_nearby_pairing() {
            return None;
        }
        lan_name(&self.local.read().unwrap_or_else(|e| e.into_inner()).device.name)
    }

    /// Puts this device's name in its mDNS announcement while it's open to
    /// nearby pairing, and takes it out again after. Anyone on the network
    /// sees what mDNS announces, and a name like "Bee's Galaxy S24" says
    /// whose device it is; paired devices find each other by ID and already
    /// know each other's names. Call after anything [`Self::lan_announcement`]
    /// reads changes.
    pub(crate) fn announce_name_on_lan(&self) {
        if self.endpoint.is_closed() {
            return;
        }
        let _switch = lock(&self.mdns_switch);
        self.endpoint.set_user_data_for_address_lookup(self.lan_announcement());
    }

    /// A device not paired with this one was seen on the LAN, with the name
    /// it announces. Only a device open to pairing announces one (versions
    /// before 0.1.7 always do), and only those can be paired with nearby, so
    /// one without a name leaves the nearby list.
    fn lan_device_seen(&self, id: DeviceId, name: Option<String>) {
        let Some(name) = name else {
            if self.usb_peer_addr(&id).is_none() && lock(&self.discovered).remove(&id).is_some() {
                self.emit(NodeEvent::DiscoveryExpired(id));
            }
            return;
        };
        let device = DiscoveredDevice { id, name: Some(name) };
        let is_new = lock(&self.discovered).insert(id, device.clone()).as_ref() != Some(&device);
        if is_new {
            self.emit(NodeEvent::Discovered(device));
        }
    }

    pub(crate) fn peer_name(&self, peer: &DeviceId) -> String {
        self.store
            .get_peer(peer)
            .ok()
            .flatten()
            .map(|p| p.info.name)
            .or_else(|| self.localsend.peer_name(peer))
            .unwrap_or_else(|| peer.short())
    }

    pub(crate) fn record_timeline(&self, mut entry: crate::timeline::NewTimelineEntry) -> Option<i64> {
        if entry.device_name.is_empty() {
            entry.device_name = self.peer_name(&entry.device_id);
        }
        let id = self.store.insert_timeline(&entry, crate::now_unix()).ok()?;
        self.emit(NodeEvent::TimelineChanged);
        Some(id)
    }

    pub(crate) fn record_timeline_clip(
        &self,
        peer: DeviceId,
        peer_name: &str,
        incoming: bool,
        detail: &str,
        clip_id: String,
        evicted_ids: Vec<String>,
    ) {
        // A first clip, or the only one left, sets when the next one expires.
        self.clipboard_expiry.notify_one();
        for evicted in evicted_ids {
            let _ = self.store.delete_timeline_by_ref(&evicted);
        }
        let _ = self.store.delete_timeline_by_ref(&clip_id);
        let _ = self.record_timeline(crate::timeline::NewTimelineEntry {
            kind: crate::TimelineKind::Clip,
            device_id: peer,
            device_name: peer_name.to_owned(),
            incoming,
            timestamp: crate::now_unix(),
            title: String::new(),
            detail: detail.to_owned(),
            target: String::new(),
            size_bytes: 0,
            duration_secs: 0,
            ref_id: Some(clip_id.clone()),
        });
        // Clearing history can race the timeline insert after a clip is recorded.
        if self.clipboard_history.entry(&clip_id).is_none()
            && self.store.delete_timeline_by_ref(&clip_id).unwrap_or(false)
        {
            self.emit(NodeEvent::TimelineChanged);
        }
    }

    pub(crate) fn notify_clipboard_pruned(&self, removed: Vec<String>) {
        if removed.is_empty() {
            return;
        }
        for id in removed {
            let _ = self.store.delete_timeline_by_ref(&id);
        }
        self.emit(NodeEvent::ClipboardHistoryChanged);
        self.emit(NodeEvent::TimelineChanged);
    }

    pub(crate) fn finish_timeline_session(&self, row_id: i64, duration_secs: u64) {
        if self.store.update_timeline_duration(row_id, duration_secs.max(1)).unwrap_or(false) {
            self.emit(NodeEvent::TimelineChanged);
        }
    }

    /// No Wi-Fi, Ethernet, VPN or own hotspot, and no mobile data allowed: nothing a dial
    /// could reach, so reconnecting waits instead of trying every two minutes
    /// (#397). A cable to the PC still counts.
    pub(crate) fn nothing_to_dial(&self, peer: &DeviceId) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let no_cable = self.usb_peer_addr(peer).is_none() && !self.usb_tunnel_inbound(peer);
        (self.usb_only() || (!self.local_network.load(Relaxed) && !self.away_mode.load(Relaxed))) && no_cable
    }

    /// Wakes every reconnect loop for a change on this device: its network
    /// came back or changed, or a setting that decides what it may dial.
    pub(crate) fn nudge_reconnect(&self) {
        for supervisor in lock(&self.supervisors).values() {
            supervisor.own_change.store(true, std::sync::atomic::Ordering::Relaxed);
            supervisor.wake.notify_one();
        }
    }

    /// Where received files go now.
    pub fn downloads_dir(&self) -> std::path::PathBuf {
        self.downloads_dir.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Where partly received files wait until complete (fallback when the
    /// destination folder can't host a `.nectarlink-incoming` folder).
    pub fn incoming_dir(&self) -> std::path::PathBuf {
        self.data_dir.join("incoming")
    }

    /// Marks a custom-destination `PHOTOS_GET` request to `peer` as in-flight
    /// so an incoming `FILES_OFFER` that arrives before `PHOTOS_SENDING` waits
    /// briefly for `set_incoming_save_to` to record the destination folder.
    pub(crate) fn begin_pending_photo_fetch(&self, peer: DeviceId) -> PendingPhotoFetchGuard<'_> {
        *lock(&self.pending_photo_fetches).entry(peer).or_insert(0) += 1;
        PendingPhotoFetchGuard { shared: self, peer }
    }

    /// Waits briefly when a custom-destination `PHOTOS_GET` to `peer` is still
    /// waiting for `PHOTOS_SENDING`, so `set_incoming_save_to` runs before
    /// `prepare_incoming_staging`.
    pub(crate) async fn wait_for_pending_photo_target(&self, peer: DeviceId, offer_id: &str) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        let key = (peer, offer_id.to_owned());
        loop {
            let notified = self.pending_photo_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let ready = {
                let has_target = lock(&self.incoming_targets).contains_key(&key);
                let pending = lock(&self.pending_photo_fetches).get(&peer).copied().unwrap_or(0);
                has_target || pending == 0
            };
            if ready {
                return;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                return;
            }
        }
    }

    /// Remembers a custom save folder for an expected incoming transfer (e.g.
    /// PC-initiated Photos > Save to PC or photo backup), so the transfer
    /// stages and checks free space on that destination volume.
    pub(crate) fn set_incoming_save_to(&self, peer: DeviceId, id: &str, save_to: std::path::PathBuf) {
        let now = std::time::Instant::now();
        {
            let mut map = lock(&self.incoming_targets);
            map.retain(|_, t| now.duration_since(t.updated_at) < Duration::from_secs(24 * 60 * 60));
            map.entry((peer, id.to_owned()))
                .and_modify(|t| {
                    if t.staging_dir.is_none() {
                        t.save_to = save_to.clone();
                        t.updated_at = now;
                    }
                })
                .or_insert(IncomingTarget {
                    save_to,
                    staging_dir: None,
                    on_destination: false,
                    updated_at: now,
                });
        }
        self.pending_photo_notify.notify_waiters();
    }

    fn snapshot_remembered_roots_to_probe(
        &self,
        skip_save_to: &std::path::Path,
        priors: &[std::path::PathBuf],
    ) -> Vec<std::path::PathBuf> {
        let now = std::time::Instant::now();
        let unresponsive = {
            let mut u = lock(&self.unresponsive_staging_roots);
            u.retain(|_, at| now.duration_since(*at) < UNRESPONSIVE_ROOT_COOLDOWN);
            u.keys().cloned().collect::<std::collections::HashSet<_>>()
        };
        let roots: Vec<std::path::PathBuf> = lock(&self.remembered_staging_roots).iter().cloned().collect();
        roots
            .into_iter()
            .filter(|root| {
                if unresponsive.contains(root) {
                    return false;
                }
                let Some(parent) = root.parent() else { return false };
                parent != skip_save_to && !priors.iter().any(|p| p == parent)
            })
            .collect()
    }

    fn mark_staging_root_unresponsive(&self, root: std::path::PathBuf) {
        lock(&self.unresponsive_staging_roots).insert(root, std::time::Instant::now());
    }

    /// Async entry point used by `transfer::receive`: keeps all mutexes dropped
    /// before filesystem I/O and bounds probes of remembered custom roots so an
    /// offline SMB/mapped drive never stalls brand-new transfers to Downloads.
    pub(crate) async fn prepare_incoming_staging_async(
        self: &Arc<Self>,
        peer: DeviceId,
        offer_id: &str,
    ) -> std::io::Result<(std::path::PathBuf, transfer::IncomingStaging)> {
        let peer_str = peer.to_string();
        let fallback_root = self.incoming_dir();
        let key = (peer, offer_id.to_owned());
        let existing_target = {
            let map = lock(&self.incoming_targets);
            map.get(&key).map(|t| (t.save_to.clone(), t.staging_dir.clone(), t.on_destination))
        };

        // 1. Resuming a transfer whose staging dir is already tracked and present.
        if let Some((save_to, Some(dir), on_destination)) = &existing_target {
            let dir_check = dir.clone();
            let safe = tokio::task::spawn_blocking(move || transfer::is_safe_staging_dir(&dir_check))
                .await
                .unwrap_or(false);
            if safe {
                if let Some(t) = lock(&self.incoming_targets).get_mut(&key) {
                    t.updated_at = std::time::Instant::now();
                }
                return Ok((
                    save_to.clone(),
                    transfer::IncomingStaging { dir: dir.clone(), on_destination: *on_destination },
                ));
            }
        }

        let preferred_save_to =
            existing_target.as_ref().map(|(s, _, _)| s.clone()).unwrap_or_else(|| self.downloads_dir());
        let priors: Vec<std::path::PathBuf> = lock(&self.prior_downloads_dirs).clone();

        // 2. Check preferred save folder and prior downloads_dirs without holding any mutex.
        let quick_match = {
            let preferred = preferred_save_to.clone();
            let priors_clone = priors.clone();
            let peer_s = peer_str.clone();
            let offer = offer_id.to_owned();
            tokio::task::spawn_blocking(move || {
                if !transfer::missing_mount_point(&preferred)
                    && transfer::is_real_staging_chain(
                        &preferred,
                        &[transfer::INCOMING_STAGING_DIR, &peer_s, &offer],
                    )
                {
                    let dir = preferred.join(transfer::INCOMING_STAGING_DIR).join(&peer_s).join(&offer);
                    return Some((preferred, transfer::IncomingStaging { dir, on_destination: true }));
                }
                for prior in &priors_clone {
                    if !transfer::missing_mount_point(prior)
                        && transfer::is_real_staging_chain(
                            prior,
                            &[transfer::INCOMING_STAGING_DIR, &peer_s, &offer],
                        )
                    {
                        let dir = prior.join(transfer::INCOMING_STAGING_DIR).join(&peer_s).join(&offer);
                        return Some((
                            prior.clone(),
                            transfer::IncomingStaging { dir, on_destination: true },
                        ));
                    }
                }
                None
            })
            .await
            .map_err(std::io::Error::other)?
        };

        let (save_to, staging) = if let Some(found) = quick_match {
            found
        } else {
            // 2b. When no explicit per-transfer target is known (possible post-restart
            //     resume into a custom folder), probe remembered custom roots in
            //     parallel with all mutexes dropped and a single tight total deadline
            //     so an offline SMB/mapped drive never stalls transfers to Downloads.
            let candidates = if existing_target.is_some() {
                Vec::new()
            } else {
                self.snapshot_remembered_roots_to_probe(&preferred_save_to, &priors)
            };
            let mut remembered_match = None;
            if !candidates.is_empty() {
                let mut pending: std::collections::HashSet<std::path::PathBuf> =
                    candidates.iter().cloned().collect();
                let mut set = tokio::task::JoinSet::new();
                for root in candidates {
                    let Some(save_parent) = root.parent().map(std::path::Path::to_path_buf) else {
                        pending.remove(&root);
                        continue;
                    };
                    let root_for_probe = root.clone();
                    let peer_s = peer_str.clone();
                    let offer = offer_id.to_owned();
                    set.spawn_blocking(move || {
                        let found = !transfer::missing_mount_point(&save_parent)
                            && transfer::is_real_staging_chain(
                                &save_parent,
                                &[transfer::INCOMING_STAGING_DIR, &peer_s, &offer],
                            );
                        let hit = found.then(|| (save_parent, root_for_probe.join(&peer_s).join(&offer)));
                        (root_for_probe, hit)
                    });
                }
                let deadline = tokio::time::Instant::now() + REMEMBERED_ROOT_PROBE_TIMEOUT;
                while let Ok(Some(res)) = tokio::time::timeout_at(deadline, set.join_next()).await {
                    if let Ok((probed_root, hit)) = res {
                        pending.remove(&probed_root);
                        if let Some((rem_save, rem_dir)) = hit {
                            remembered_match = Some((
                                rem_save,
                                transfer::IncomingStaging { dir: rem_dir, on_destination: true },
                            ));
                            break;
                        }
                    }
                }
                if remembered_match.is_none() {
                    for stuck_root in pending {
                        tracing::debug!(
                            path = %stuck_root.display(),
                            "timed out probing remembered staging root; cooling down"
                        );
                        self.mark_staging_root_unresponsive(stuck_root);
                    }
                }
            }

            if let Some(found) = remembered_match {
                found
            } else {
                // 2c. Legacy fallback partial or brand-new transfer on `preferred_save_to`.
                let preferred = preferred_save_to.clone();
                let fallback = fallback_root.clone();
                let peer_s = peer_str.clone();
                let offer = offer_id.to_owned();
                tokio::task::spawn_blocking(move || -> std::io::Result<_> {
                    let legacy = fallback.join(&peer_s).join(&offer);
                    if transfer::is_real_staging_chain(&fallback, &[&peer_s, &offer]) {
                        Ok((preferred, transfer::IncomingStaging { dir: legacy, on_destination: false }))
                    } else {
                        let chosen =
                            transfer::choose_incoming_staging(&preferred, &fallback, &peer_s, &offer)?;
                        Ok((preferred, chosen))
                    }
                })
                .await
                .map_err(std::io::Error::other)??
            }
        };

        if staging.on_destination {
            let shared = self.clone();
            let root = save_to.join(transfer::INCOMING_STAGING_DIR);
            let _ = tokio::task::spawn_blocking(move || shared.remember_staging_root(root)).await;
        }

        let now = std::time::Instant::now();
        let mut map = lock(&self.incoming_targets);
        map.retain(|_, t| now.duration_since(t.updated_at) < Duration::from_secs(24 * 60 * 60));
        map.insert(
            key,
            IncomingTarget {
                save_to: save_to.clone(),
                staging_dir: Some(staging.dir.clone()),
                on_destination: staging.on_destination,
                updated_at: now,
            },
        );
        Ok((save_to, staging))
    }

    /// Synchronous helper (used by unit tests) resolving and creating the save
    /// folder and staging directory for `(peer, offer_id)` without holding any
    /// mutex across filesystem I/O.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn prepare_incoming_staging(
        &self,
        peer: DeviceId,
        offer_id: &str,
    ) -> std::io::Result<(std::path::PathBuf, transfer::IncomingStaging)> {
        let peer_str = peer.to_string();
        let fallback_root = self.incoming_dir();
        let key = (peer, offer_id.to_owned());
        let existing_target = {
            let map = lock(&self.incoming_targets);
            map.get(&key).map(|t| (t.save_to.clone(), t.staging_dir.clone(), t.on_destination))
        };

        // 1. Resuming a transfer whose staging dir is already tracked and present
        //    as a real (non-symlink/non-junction) directory.
        if let Some((save_to, Some(dir), on_destination)) = &existing_target
            && transfer::is_safe_staging_dir(dir)
        {
            if let Some(t) = lock(&self.incoming_targets).get_mut(&key) {
                t.updated_at = std::time::Instant::now();
            }
            return Ok((
                save_to.clone(),
                transfer::IncomingStaging { dir: dir.clone(), on_destination: *on_destination },
            ));
        }

        let preferred_save_to =
            existing_target.as_ref().map(|(s, _, _)| s.clone()).unwrap_or_else(|| self.downloads_dir());

        // 2. Resuming an existing partial folder on disk: preferred save folder,
        //    any earlier downloads_dir from this session, remembered custom roots,
        //    or legacy data_dir/incoming. Locks are dropped before any filesystem I/O.
        let preferred_existing =
            preferred_save_to.join(transfer::INCOMING_STAGING_DIR).join(&peer_str).join(offer_id);
        let (save_to, staging) = if transfer::is_real_staging_chain(
            &preferred_save_to,
            &[transfer::INCOMING_STAGING_DIR, &peer_str, offer_id],
        ) {
            (preferred_save_to, transfer::IncomingStaging { dir: preferred_existing, on_destination: true })
        } else {
            let priors: Vec<std::path::PathBuf> = lock(&self.prior_downloads_dirs).clone();
            let prior_match = priors.iter().find_map(|prior| {
                (!transfer::missing_mount_point(prior)
                    && transfer::is_real_staging_chain(
                        prior,
                        &[transfer::INCOMING_STAGING_DIR, &peer_str, offer_id],
                    ))
                .then(|| {
                    (prior.clone(), prior.join(transfer::INCOMING_STAGING_DIR).join(&peer_str).join(offer_id))
                })
            });
            if let Some((prior_save, prior_dir)) = prior_match {
                (prior_save, transfer::IncomingStaging { dir: prior_dir, on_destination: true })
            } else {
                let remembered = self.snapshot_remembered_roots_to_probe(&preferred_save_to, &priors);
                let remembered_match = remembered.iter().find_map(|root| {
                    let save_parent = root.parent()?;
                    (!transfer::missing_mount_point(save_parent)
                        && transfer::is_real_staging_chain(
                            save_parent,
                            &[transfer::INCOMING_STAGING_DIR, &peer_str, offer_id],
                        ))
                    .then(|| (save_parent.to_path_buf(), root.join(&peer_str).join(offer_id)))
                });
                if let Some((rem_save, rem_dir)) = remembered_match {
                    (rem_save, transfer::IncomingStaging { dir: rem_dir, on_destination: true })
                } else {
                    let legacy = fallback_root.join(&peer_str).join(offer_id);
                    if transfer::is_real_staging_chain(&fallback_root, &[&peer_str, offer_id]) {
                        (preferred_save_to, transfer::IncomingStaging { dir: legacy, on_destination: false })
                    } else {
                        // 3. Brand-new transfer: stage on the save folder's volume,
                        //    falling back to data_dir/incoming if not writable.
                        let chosen = transfer::choose_incoming_staging(
                            &preferred_save_to,
                            &fallback_root,
                            &peer_str,
                            offer_id,
                        )?;
                        (preferred_save_to, chosen)
                    }
                }
            }
        };

        if staging.on_destination {
            self.remember_staging_root(save_to.join(transfer::INCOMING_STAGING_DIR));
        }

        let now = std::time::Instant::now();
        let mut map = lock(&self.incoming_targets);
        map.retain(|_, t| now.duration_since(t.updated_at) < Duration::from_secs(24 * 60 * 60));
        map.insert(
            key,
            IncomingTarget {
                save_to: save_to.clone(),
                staging_dir: Some(staging.dir.clone()),
                on_destination: staging.on_destination,
                updated_at: now,
            },
        );
        Ok((save_to, staging))
    }

    pub(crate) fn clear_incoming_target(&self, peer: DeviceId, id: &str) {
        lock(&self.incoming_targets).remove(&(peer, id.to_owned()));
    }

    /// Removes any partial staging directory for `(peer, id)` across the
    /// tracked target, the current downloads folder, earlier downloads folders,
    /// remembered custom roots, and the legacy `data_dir/incoming` fallback.
    pub(crate) async fn remove_incoming_staging_for(&self, peer: DeviceId, id: &str) {
        let mut dirs: Vec<std::path::PathBuf> = Vec::new();
        if let Some(target) = lock(&self.incoming_targets).remove(&(peer, id.to_owned()))
            && let Some(dir) = target.staging_dir
        {
            dirs.push(dir);
        }
        let peer_str = peer.to_string();
        let downloads = self.downloads_dir();
        dirs.push(downloads.join(transfer::INCOMING_STAGING_DIR).join(&peer_str).join(id));
        let priors: Vec<std::path::PathBuf> = lock(&self.prior_downloads_dirs).clone();
        for prior in &priors {
            dirs.push(prior.join(transfer::INCOMING_STAGING_DIR).join(&peer_str).join(id));
        }
        // Clean local fallback before remembered custom roots so an offline
        // remote share cannot delay removing a local partial.
        dirs.push(self.incoming_dir().join(&peer_str).join(id));
        for root in self.snapshot_remembered_roots_to_probe(&downloads, &priors) {
            dirs.push(root.join(&peer_str).join(id));
        }
        let handle = tokio::task::spawn_blocking(move || {
            for dir in dirs {
                if let Some(staging_root) = dir.parent().and_then(std::path::Path::parent)
                    && staging_root.file_name().is_some_and(|n| n == transfer::INCOMING_STAGING_DIR)
                    && let Some(save_parent) = staging_root.parent()
                    && transfer::missing_mount_point(save_parent)
                {
                    continue;
                }
                if transfer::is_safe_staging_dir(&dir) {
                    transfer::remove_incoming_staging(&dir);
                }
            }
        });
        let _ = tokio::time::timeout(STARTUP_CLEAN_TIMEOUT, handle).await;
    }

    fn staging_roots_file(&self) -> std::path::PathBuf {
        self.data_dir.join("incoming_roots.json")
    }

    fn write_staging_roots_atomic(&self, list: &[std::path::PathBuf]) {
        let path = self.staging_roots_file();
        let tmp = self.data_dir.join("incoming_roots.json.tmp");
        if let Ok(bytes) = serde_json::to_vec(list)
            && std::fs::write(&tmp, bytes).is_ok()
            && std::fs::rename(&tmp, &path).is_err()
        {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    fn remember_staging_root(&self, root: std::path::PathBuf) {
        if !root.is_absolute()
            || !root.file_name().is_some_and(|n| n == transfer::INCOMING_STAGING_DIR)
            || root.parent().is_none()
        {
            return;
        }
        let _io_guard = lock(&self.staging_roots_io_lock);
        let snapshot: Option<Vec<std::path::PathBuf>> = {
            let mut roots = lock(&self.remembered_staging_roots);
            if roots.contains(&root) {
                None
            } else {
                if roots.len() >= MAX_REMEMBERED_STAGING_ROOTS
                    && let Some(old) = roots.iter().next().cloned()
                {
                    // Evict an arbitrary stale root to stay bounded.
                    roots.remove(&old);
                }
                roots.insert(root);
                Some(roots.iter().cloned().collect())
            }
        };
        if let Some(list) = snapshot {
            self.write_staging_roots_atomic(&list);
        }
    }

    fn forget_staging_root(&self, root: &std::path::Path) {
        let _io_guard = lock(&self.staging_roots_io_lock);
        let snapshot: Option<Vec<std::path::PathBuf>> = {
            let mut roots = lock(&self.remembered_staging_roots);
            if roots.remove(root) { Some(roots.iter().cloned().collect()) } else { None }
        };
        if let Some(list) = snapshot {
            self.write_staging_roots_atomic(&list);
        }
    }

    fn has_active_incoming_transfers(&self) -> bool {
        lock(&self.transfers)
            .values()
            .any(|ctrl| ctrl.direction == transfer::Direction::Incoming && ctrl.running)
    }

    /// Where staged files for the persistent outgoing send queue live until delivered or cancelled.
    pub fn queue_staging_dir(&self) -> std::path::PathBuf {
        self.data_dir.join("queue_staging")
    }

    pub fn register_transfer(&self, id: &str, cancel: CancellationToken) {
        let (paused, _) = tokio::sync::watch::channel(false);
        lock(&self.transfers).insert(
            id.to_owned(),
            TransferControl {
                cancel,
                paused,
                peer: DeviceId([0; 32]),
                direction: transfer::Direction::Incoming,
                paused_transfer: None,
                running: true,
                last: None,
                early_resume: None,
                local_only: false,
            },
        );
    }

    /// Waits for this incoming transfer's turn: one that's still running from
    /// the same `peer` (its connection just dropped, and it may still be writing)
    /// is told to stop, and this returns once it has. Two receivers on one part
    /// file would scramble it. Keyed by `(peer, id)` so another paired device
    /// cannot cancel this peer's turn. The turn lasts as long as the returned guard.
    pub(crate) async fn incoming_turn(self: &Arc<Self>, peer: DeviceId, id: &str) -> transfer::IncomingTurn {
        let key = (peer, id.to_owned());
        let (lock, stop) = {
            let mut turns = lock(&self.incoming_turns);
            let entry = turns
                .entry(key.clone())
                .or_insert_with(|| (Arc::new(tokio::sync::Mutex::new(())), CancellationToken::new()));
            entry.1.cancel();
            entry.1 = CancellationToken::new();
            (entry.0.clone(), entry.1.clone())
        };
        let held = lock.lock_owned().await;
        transfer::IncomingTurn { shared: self.clone(), key, stop, held: Some(held) }
    }

    /// Returns `true` when `id` is already tracked in `transfers` for a
    /// different peer (including the LocalSend `DeviceId([0; 32])` sentinel),
    /// so a second peer reusing the same `offer_id` cannot clobber or cancel
    /// the owner's transfer.
    pub(crate) fn is_transfer_owned_by_other_peer(&self, id: &str, peer: DeviceId) -> bool {
        lock(&self.transfers).get(id).is_some_and(|ctrl| ctrl.peer != peer)
    }

    /// Returns whether `(peer, id)` was cancelled by either side.
    pub(crate) fn is_transfer_cancelled(&self, peer: DeviceId, id: &str) -> bool {
        if peer == DeviceId([0; 32]) || id.is_empty() {
            return false;
        }
        lock(&self.cancelled_transfers).contains(&(peer, id.to_owned()))
    }

    /// Records `(peer, id)` as cancelled in memory and SQLite so restarts and
    /// reconnects never revive it.
    pub(crate) fn record_transfer_cancelled(&self, peer: DeviceId, id: &str, notify_peer: bool) {
        if peer == DeviceId([0; 32]) || id.is_empty() {
            return;
        }
        lock(&self.cancelled_transfers).insert((peer, id.to_owned()));
        let _ = self.store.record_cancelled_transfer(&peer, id, crate::now_unix(), notify_peer);
    }

    pub(crate) fn clear_transfer_cancel_notification(&self, peer: DeviceId, id: &str) {
        if peer == DeviceId([0; 32]) || id.is_empty() {
            return;
        }
        let _ = self.store.clear_cancel_notification(&peer, id);
    }

    async fn send_pending_transfer_cancels(&self, session: &Session) {
        let pending = self.store.pending_cancel_notifications(&session.peer).unwrap_or_default();
        self.deliver_transfer_cancels(session, pending).await;
    }

    /// Tells the session's peer that the transfers `ids` were cancelled, and
    /// stops owing it that only once it has read them. `files.cancel` has no
    /// reply (nor in older versions), so a ping sent after them on the same
    /// ordered control stream confirms it: its answer means they were handled.
    /// A session that ends first leaves them owed, for the next one.
    pub(crate) async fn deliver_transfer_cancels(&self, session: &Session, ids: Vec<String>) {
        let mut sent = Vec::new();
        for id in ids {
            if let Ok(env) = Envelope::new(
                types::FILES_CANCEL,
                &nectarlink_protocol::messages::FilesControl { id: id.clone() },
            ) && session.send(env).await.is_ok()
            {
                sent.push(id);
            }
        }
        if sent.is_empty() {
            return;
        }
        let Ok(ping) = Envelope::new(types::PING, &nectarlink_protocol::messages::Ping { ts: 0 }) else {
            return;
        };
        if session.request(ping, CANCEL_CONFIRM_TIMEOUT).await.is_ok() {
            for id in sent {
                self.clear_transfer_cancel_notification(session.peer, &id);
            }
        }
    }

    /// [`deliver_transfer_cancels`](Self::deliver_transfer_cancels) for one
    /// transfer, on its own task, if `peer` is connected.
    pub(crate) fn notify_transfer_cancelled(self: &Arc<Self>, peer: DeviceId, id: String) {
        let Some(session) = self.session(&peer) else { return };
        let shared = self.clone();
        self.runtime.spawn(async move { shared.deliver_transfer_cancels(&session, vec![id]).await });
    }

    fn emit_cancelled_queued_file_transfer(&self, q_item: &crate::QueueItem, payload: &crate::QueuePayload) {
        let is_file_item = matches!(
            payload,
            crate::QueuePayload::Files { .. }
                | crate::QueuePayload::Folder { .. }
                | crate::QueuePayload::HandoffDocument { .. }
                | crate::QueuePayload::Recording { .. }
        );
        if !is_file_item {
            return;
        }
        let (recording, markers, open_on_arrival) = match payload {
            crate::QueuePayload::Recording { markers, .. } => (true, markers.clone(), false),
            crate::QueuePayload::HandoffDocument { .. } => (false, Vec::new(), true),
            _ => (false, Vec::new(), false),
        };
        let mut names: Vec<String> = Vec::new();
        let mut last_folder: Option<String> = None;
        for spec in &q_item.files {
            match spec.folder.as_deref().map(|f| f.split('/').next().unwrap_or(f)) {
                Some(top) if last_folder.as_deref() == Some(top) => {}
                Some(top) => {
                    names.push(top.to_owned());
                    last_folder = Some(top.to_owned());
                }
                None => {
                    names.push(spec.name.clone());
                    last_folder = None;
                }
            }
        }
        self.emit(NodeEvent::Transfer(transfer::Transfer {
            id: q_item.id.clone(),
            device: q_item.peer,
            direction: transfer::Direction::Outgoing,
            names,
            files: q_item.files_total as usize,
            total: q_item.bytes_total,
            done: q_item.bytes_done,
            state: transfer::TransferState::Cancelled,
            recording,
            markers,
            open_on_arrival,
            share_on_arrival: payload.share_on_arrival(),
        }));
    }

    /// Registers an incoming transfer control entry for `(id, peer)`, returning
    /// an error if `id` is already owned by another peer or already cancelled.
    pub(crate) fn try_register_incoming_transfer(
        &self,
        id: &str,
        peer: DeviceId,
        cancel: CancellationToken,
    ) -> std::result::Result<tokio::sync::watch::Receiver<bool>, IncomingRegisterError> {
        let mut map = lock(&self.transfers);
        if map.get(id).is_some_and(|ctrl| ctrl.peer != peer) {
            return Err(IncomingRegisterError::IdInUse);
        }
        if peer != DeviceId([0; 32]) && lock(&self.cancelled_transfers).contains(&(peer, id.to_owned())) {
            return Err(IncomingRegisterError::Cancelled);
        }
        let (paused, rx) = tokio::sync::watch::channel(false);
        map.insert(
            id.to_owned(),
            TransferControl {
                cancel,
                paused,
                peer,
                direction: transfer::Direction::Incoming,
                paused_transfer: None,
                running: true,
                last: None,
                early_resume: None,
                local_only: false,
            },
        );
        Ok(rx)
    }

    pub(crate) fn register_transfer_control(
        &self,
        id: &str,
        peer: DeviceId,
        direction: transfer::Direction,
        cancel: CancellationToken,
    ) -> tokio::sync::watch::Receiver<bool> {
        let (paused, rx) = tokio::sync::watch::channel(false);
        let running = direction == transfer::Direction::Incoming;
        lock(&self.transfers).insert(
            id.to_owned(),
            TransferControl {
                cancel,
                paused,
                peer,
                direction,
                paused_transfer: None,
                running,
                last: None,
                early_resume: None,
                local_only: false,
            },
        );
        rx
    }

    pub(crate) fn register_local_transfer_control(
        &self,
        id: &str,
        peer: DeviceId,
        direction: transfer::Direction,
        cancel: CancellationToken,
    ) -> tokio::sync::watch::Receiver<bool> {
        let (paused, rx) = tokio::sync::watch::channel(false);
        lock(&self.transfers).insert(
            id.to_owned(),
            TransferControl {
                cancel,
                paused,
                peer,
                direction,
                paused_transfer: None,
                running: true,
                last: None,
                early_resume: None,
                local_only: true,
            },
        );
        rx
    }

    pub(crate) fn ensure_transfer_control(
        &self,
        id: &str,
        peer: DeviceId,
        direction: transfer::Direction,
    ) -> (CancellationToken, tokio::sync::watch::Receiver<bool>) {
        let mut map = lock(&self.transfers);
        if peer != DeviceId([0; 32]) && lock(&self.cancelled_transfers).contains(&(peer, id.to_owned())) {
            if let Some(ctrl) = map.remove(id) {
                ctrl.cancel.cancel();
            }
            let cancel = CancellationToken::new();
            cancel.cancel();
            let (_paused, rx) = tokio::sync::watch::channel(false);
            return (cancel, rx);
        }
        if let Some(ctrl) = map.get_mut(id) {
            ctrl.running = true;
            return (ctrl.cancel.clone(), ctrl.paused.subscribe());
        }
        let cancel = CancellationToken::new();
        let (paused, rx) = tokio::sync::watch::channel(false);
        map.insert(
            id.to_owned(),
            TransferControl {
                cancel: cancel.clone(),
                paused,
                peer,
                direction,
                paused_transfer: None,
                running: true,
                last: None,
                early_resume: None,
                local_only: false,
            },
        );
        (cancel, rx)
    }

    pub(crate) fn mark_transfer_idle(&self, id: &str) {
        if let Some(ctrl) = lock(&self.transfers).get_mut(id) {
            ctrl.running = false;
        }
    }

    /// A send attempt ended paused, by this side or the receiver: stays
    /// paused and returns true, unless the receiver already resumed it
    /// ([`TransferControl::early_resume`]), when sending goes on.
    pub(crate) fn transfer_paused_by_attempt(&self, id: &str) -> bool {
        let mut transfers = lock(&self.transfers);
        let Some(ctrl) = transfers.get_mut(id) else { return true };
        if *ctrl.paused.borrow() {
            return true;
        }
        if ctrl.early_resume.take().is_some_and(|at| at.elapsed() < EARLY_RESUME_WINDOW) {
            return false;
        }
        let _ = ctrl.paused.send(true);
        true
    }

    /// An incoming receive attempt ended paused or waiting, as `transfer`
    /// shows: the record stays, no longer running, so Resume and Cancel still
    /// act on it. Returns false when it was cancelled meanwhile; the record is
    /// gone then and the caller reports the cancel, as nobody else will.
    pub(crate) fn incoming_attempt_ended(
        &self,
        id: &str,
        peer: DeviceId,
        transfer: &transfer::Transfer,
        cancel: &CancellationToken,
    ) -> bool {
        let mut map = lock(&self.transfers);
        if cancel.is_cancelled() {
            if map.get(id).is_some_and(|ctrl| ctrl.peer == peer) {
                map.remove(id);
            }
            return false;
        }
        if let Some(ctrl) = map.get_mut(id)
            && ctrl.peer == peer
        {
            ctrl.running = false;
            ctrl.last = Some(transfer.clone());
            if transfer.state == transfer::TransferState::Paused {
                let _ = ctrl.paused.send(true);
                ctrl.paused_transfer = Some(transfer.clone());
            }
        }
        true
    }

    /// The row to end for an incoming transfer this device has no record of
    /// (or no longer runs), from what was last shown for it.
    fn unfinished_incoming(&self, id: &str) -> Option<transfer::Transfer> {
        lock(&self.latest).unfinished_incoming(id)
    }

    pub(crate) fn resume_transfer_from_peer(&self, id: &str, peer: DeviceId) {
        let mut map = lock(&self.transfers);
        if peer != DeviceId([0; 32]) && lock(&self.cancelled_transfers).contains(&(peer, id.to_owned())) {
            return;
        }
        if let Some(ctrl) = map.get_mut(id)
            && (ctrl.peer == peer || ctrl.peer == DeviceId([0; 32]))
        {
            if !*ctrl.paused.borrow() && ctrl.direction == transfer::Direction::Outgoing {
                ctrl.early_resume = Some(std::time::Instant::now());
            }
            let _ = ctrl.paused.send(false);
            // An incoming one keeps what it showed until data arrives again.
            if ctrl.direction == transfer::Direction::Outgoing {
                ctrl.paused_transfer = None;
            }
        }
    }

    pub(crate) async fn cancel_transfer_from_peer(&self, id: &str, peer: DeviceId) {
        let (found_active_incoming, paused, was_running_outgoing) = {
            let mut map = lock(&self.transfers);
            if peer != DeviceId([0; 32]) && !id.is_empty() {
                lock(&self.cancelled_transfers).insert((peer, id.to_owned()));
            }
            if let Some(ctrl) = map.get_mut(id)
                && (ctrl.peer == peer || ctrl.peer == DeviceId([0; 32]))
            {
                ctrl.cancel.cancel();
                let mut paused = ctrl.paused_transfer.take();
                let running = ctrl.running;
                let direction = ctrl.direction;
                // An incoming one whose receive has returned: nothing else
                // will report the cancel.
                let ended_incoming = direction == transfer::Direction::Incoming && !running;
                if ended_incoming {
                    paused = paused.or_else(|| ctrl.last.take());
                }
                let ended_outgoing = direction == transfer::Direction::Outgoing && !running;
                if paused.is_some() || ended_incoming || ended_outgoing {
                    map.remove(id);
                }
                let active_incoming =
                    direction == transfer::Direction::Incoming && paused.is_none() && !ended_incoming;
                (active_incoming, paused, direction == transfer::Direction::Outgoing && running)
            } else {
                (false, None, false)
            }
        };
        if peer != DeviceId([0; 32]) && !id.is_empty() {
            let _ = self.store.record_cancelled_transfer(&peer, id, crate::now_unix(), false);
        }
        // Remove any queued outgoing transfer belonging to `peer` so a cancel
        // arriving while the item is Waiting, idle after disconnect, or after
        // restart never lets it start or resume again.
        if let Ok(Some((q_item, payload))) = self.store.remove_queue_item_for_peer(id, &peer) {
            transfer::cleanup_staging_id(self, id);
            self.emit(NodeEvent::QueueChanged);
            self.queue_notify.notify_waiters();
            if !was_running_outgoing {
                self.emit_cancelled_queued_file_transfer(&q_item, &payload);
            }
        }
        // Still shown as unfinished with no record (#1055): end the row too.
        let paused = if found_active_incoming {
            paused
        } else {
            paused.or_else(|| self.unfinished_incoming(id).filter(|t| t.device == peer))
        };
        if !found_active_incoming {
            self.remove_incoming_staging_for(peer, id).await;
        }
        if let Some(mut t) = paused {
            t.state = transfer::TransferState::Cancelled;
            self.emit(NodeEvent::Transfer(t));
        }
    }

    pub(crate) fn cancel_queue_or_transfer(self: &Arc<Self>, id: &str) -> Result<bool> {
        self.localsend.resolve_transfer_approval(id, false);
        // The live transfer is cancelled first, so a database error can't
        // leave it running.
        let target = {
            let mut map = lock(&self.transfers);
            if let Some(ctrl) = map.get_mut(id) {
                ctrl.cancel.cancel();
                if ctrl.local_only {
                    return Ok(true);
                }
                let peer = ctrl.peer;
                let direction = ctrl.direction;
                if peer != DeviceId([0; 32]) && !id.is_empty() {
                    lock(&self.cancelled_transfers).insert((peer, id.to_owned()));
                }
                let mut paused = ctrl.paused_transfer.take();
                let running = ctrl.running;
                // An incoming one whose receive has returned (paused or
                // waiting): nothing else will report the cancel (#1055).
                if direction == transfer::Direction::Incoming && !running {
                    paused = paused.or_else(|| ctrl.last.take());
                }
                if paused.is_some() || !running {
                    map.remove(id);
                }
                Some((peer, direction, paused, running))
            } else {
                // No record but still shown as unfinished: end the row.
                drop(map);
                let unfinished = self.unfinished_incoming(id);
                if let Some(ref t) = unfinished
                    && t.device != DeviceId([0; 32])
                    && !id.is_empty()
                {
                    lock(&self.cancelled_transfers).insert((t.device, id.to_owned()));
                }
                unfinished.map(|t| (t.device, t.direction, Some(t), false))
            }
        };
        // Persisted before the queue row goes, so a send of the same file
        // racing this cancel can't be folded into the dying row.
        if let Some(&(peer, ..)) = target.as_ref()
            && peer != DeviceId([0; 32])
            && !id.is_empty()
        {
            let _ = self.store.record_cancelled_transfer(&peer, id, crate::now_unix(), true);
        }
        let removed_queue = match self.store.remove_queue_item(id) {
            Ok(removed) => removed,
            // Only an error when there was nothing live to cancel either.
            Err(e) if target.is_none() => return Err(e),
            Err(e) => {
                tracing::warn!(error = %e, %id, "can't remove a cancelled send from the queue");
                None
            }
        };

        // Clips, links and the like aren't file transfers: the peer has
        // nothing to cancel and there's nothing to remember.
        let queued_file_peer = removed_queue
            .as_ref()
            .filter(|(q, payload)| {
                payload.kind().is_file_based() && q.peer != DeviceId([0; 32]) && !id.is_empty()
            })
            .map(|(q, _)| q.peer);
        if let Some((ref q_item, ref payload)) = removed_queue {
            if target.is_none()
                && let Some(peer) = queued_file_peer
            {
                lock(&self.cancelled_transfers).insert((peer, id.to_owned()));
                let _ = self.store.record_cancelled_transfer(&peer, id, crate::now_unix(), true);
            }
            transfer::cleanup_staging_id(self, id);
            self.emit(NodeEvent::QueueChanged);
            self.queue_notify.notify_waiters();
            let was_running = target.as_ref().is_some_and(|(_, _, _, running)| *running);
            if !was_running {
                self.emit_cancelled_queued_file_transfer(q_item, payload);
            }
        }

        if let Some((peer, direction, paused, _running)) = target {
            let was_paused = paused.is_some();
            if let Some(mut t) = paused {
                t.state = transfer::TransferState::Cancelled;
                self.emit(NodeEvent::Transfer(t));
            }
            if peer != DeviceId([0; 32]) {
                let shared = self.clone();
                let id_owned = id.to_owned();
                self.runtime.spawn(async move {
                    if was_paused && direction == transfer::Direction::Incoming {
                        shared.remove_incoming_staging_for(peer, &id_owned).await;
                    }
                    if let Some(session) = shared.session(&peer) {
                        shared.deliver_transfer_cancels(&session, vec![id_owned]).await;
                    }
                });
            }
            return Ok(true);
        }

        if removed_queue.is_some() {
            if let Some(peer) = queued_file_peer {
                self.notify_transfer_cancelled(peer, id.to_owned());
            }
            return Ok(true);
        }

        Ok(false)
    }

    pub fn unregister_transfer(&self, id: &str) {
        lock(&self.transfers).remove(id);
    }

    pub(crate) fn unregister_incoming_transfer(&self, id: &str, peer: DeviceId) {
        let mut map = lock(&self.transfers);
        if map.get(id).is_some_and(|ctrl| ctrl.peer == peer) {
            map.remove(id);
        }
    }

    /// Every connected device's session.
    pub fn live_sessions(&self) -> Vec<Arc<Session>> {
        lock(&self.sessions).values().filter(|s| s.is_alive()).cloned().collect()
    }

    /// Whether this device reconnects to `peer` by itself (see [`Node::set_reconnect`]).
    pub(crate) fn reconnects(&self, peer: &DeviceId) -> bool {
        self.store.toggle(peer, RECONNECT_TOGGLE).ok().flatten().unwrap_or(true)
    }

    /// Whether a device toggle (see [`features::DEVICE_TOGGLES`]) is on for
    /// `peer`; unknown toggles are off.
    pub fn toggle_on(&self, peer: &DeviceId, toggle: &str) -> bool {
        self.store
            .toggle(peer, toggle)
            .ok()
            .flatten()
            .or_else(|| features::toggle_default(toggle))
            .unwrap_or(false)
    }

    /// The capabilities this device offers right now.
    pub fn local_capabilities(&self) -> Vec<String> {
        self.local.read().unwrap_or_else(|e| e.into_inner()).capabilities()
    }

    /// Whether this device offers `cap` right now (checked per message, so it
    /// doesn't build the list).
    pub fn we_offer(&self, cap: &str) -> bool {
        self.local.read().unwrap_or_else(|e| e.into_inner()).offers(cap)
    }

    pub fn session(&self, peer: &DeviceId) -> Option<Arc<Session>> {
        lock(&self.sessions).get(peer).filter(|s| s.is_alive()).cloned()
    }

    fn set_link(&self, peer: DeviceId, link: LinkState) {
        let before = lock(&self.links).insert(peer, link.clone());
        if before.as_ref() != Some(&link) {
            // The way a device is connected changed, not just its round trip.
            let route = |link: &LinkState| match link {
                LinkState::Online { path, .. } => Some(*path),
                _ => None,
            };
            if before.as_ref().map(route) != Some(route(&link)) {
                self.relay_scope.notify_one();
                self.proximity_link_changed(peer);
            }
            self.emit(NodeEvent::LinkChanged { device: peer, link });
        }
    }

    pub fn link(&self, peer: &DeviceId, last_seen: Option<i64>) -> LinkState {
        lock(&self.links).get(peer).cloned().unwrap_or(LinkState::Offline { last_seen })
    }

    /// Publishes the session's current path and round-trip time, if it's
    /// still the peer's session (a replaced one has nothing to say).
    pub fn publish_online(&self, session: &Session) {
        let sessions = lock(&self.sessions);
        if sessions
            .get(&session.peer)
            .is_some_and(|current| std::ptr::eq(current.as_ref(), session) && current.is_alive())
        {
            self.set_link(session.peer, LinkState::Online { path: session.path(), rtt_ms: session.rtt_ms() });
        }
    }

    pub(crate) fn screen_interactive(&self) -> bool {
        self.screen_interactive.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn away_mode(&self) -> bool {
        self.away_mode.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn usb_only(&self) -> bool {
        self.usb_only.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Whether relays and internet lookups run: Away mode, unless only the cable is wanted.
    pub(crate) fn internet_on(&self) -> bool {
        self.away_mode() && !self.usb_only()
    }

    /// Whether iroh's network checks can leave out every relay but the home
    /// relay: this is a phone or tablet, no pairing screen is open, and every
    /// auto-reconnecting paired device is connected over a local path.
    pub(crate) fn trims_relays(&self) -> bool {
        let mobile = matches!(
            self.local.read().unwrap_or_else(|e| e.into_inner()).device.kind,
            DeviceKind::Phone | DeviceKind::Tablet
        );
        if !mobile
            || self.discovery_fast.load(std::sync::atomic::Ordering::Relaxed)
            || self.pairing.is_hosting()
        {
            return false;
        }
        let Ok(peers) = self.store.list_peers() else { return false };
        let kept: Vec<DeviceId> = peers.into_iter().map(|p| p.id).filter(|id| self.reconnects(id)).collect();
        let paths: Vec<Option<ConnectionPath>> = {
            let sessions = lock(&self.sessions);
            kept.iter().map(|id| sessions.get(id).filter(|s| s.is_alive()).map(|s| s.path())).collect()
        };
        all_local(&paths)
    }

    /// The relays iroh checks the network against: the enabled ones, or only
    /// the home relay while [`Self::trims_relays`] (see
    /// [`RelaySettings::probe_scope`]).
    fn relays_to_check(&self) -> RelayMap {
        let full = lock(&self.relay_settings).enabled_map(self.internet_on());
        if full.len() < 2 || !self.trims_relays() {
            return full;
        }
        let home = self.endpoint.home_relay_status().get().first().map(|relay| relay.url().clone());
        RelaySettings::probe_scope(full, home.as_ref())
    }

    pub(crate) fn is_allowed_peer_ip(&self, peer: &DeviceId, ip: std::net::IpAddr) -> bool {
        self.away_mode() || self.is_lan_peer_ip(peer, ip)
    }

    /// Whether `ip` reaches `peer` on this network (`session::is_lan_peer_ip`),
    /// from the addresses `peer` last announced over mDNS here.
    pub(crate) fn is_lan_peer_ip(&self, peer: &DeviceId, ip: std::net::IpAddr) -> bool {
        crate::session::is_lan_ip(ip)
            || lock(&self.lan_seen)
                .get(peer)
                .is_some_and(|(_, announced)| crate::session::is_lan_peer_ip(ip, announced))
            || crate::session::is_on_own_link(ip, &self.own_networks())
    }

    /// This device's own networks: the address and prefix of each interface
    /// that's up, from the OS (never the outside address a relay sees). Sessions
    /// ask on every heartbeat, so the list is shared rather than copied.
    pub(crate) fn own_networks(&self) -> Arc<[netdev::ipnet::IpNet]> {
        Arc::clone(&self.local_nets.get(crate::usb_net::NETS_FRESH).ips)
    }

    /// The routers this device's default interface sends through (an IPv4
    /// and an IPv6 one, usually), from the OS. Empty when the OS doesn't say.
    pub(crate) fn default_gateways(&self) -> Vec<crate::session::Gateway> {
        // Fresher: the hotspot check (`is_current_gateway`) admits a peer at
        // this router, and on a Mac nothing reports joining a new network.
        self.local_nets.get(crate::usb_net::LIVE_FRESH).gateways.clone()
    }

    /// Forgets the cached [`own_networks`](Self::own_networks) (and the
    /// gateways and USB networks read with them), so the next caller reads
    /// them from the OS.
    pub(crate) fn forget_own_networks(&self) {
        self.local_nets.forget();
    }

    /// The kinds of path a connection has (relay, usb, v4-private, v6-global
    /// and so on), for logs: never the addresses.
    pub(crate) fn path_kinds(&self, conn: &Connection) -> String {
        let kinds: Vec<&str> = conn
            .paths()
            .iter()
            .map(|p| {
                if p.is_relay() {
                    return "relay";
                }
                match p.remote_addr() {
                    iroh::TransportAddr::Ip(addr) if self.is_usb_addr(addr) => "usb",
                    iroh::TransportAddr::Ip(addr) => crate::session::address_kind(addr.ip()),
                    _ => "other",
                }
            })
            .collect();
        if kinds.is_empty() { "none".to_owned() } else { kinds.join(",") }
    }

    /// Whether `ip` is the peer's address on this network, strictly enough to unlock a
    /// PC with: a private, link-local or loopback address (never a tailnet or CGNAT
    /// one), or one the peer announced over mDNS here that's also on one of this
    /// device's own subnets. An address announced here once but reached later from
    /// elsewhere (a phone's mobile data address) doesn't count.
    pub(crate) fn is_unlock_local_ip(&self, peer: &DeviceId, ip: std::net::IpAddr) -> bool {
        let ip = ip.to_canonical();
        if crate::session::is_private_lan_ip(ip) {
            return true;
        }
        if crate::session::is_tailnet_ip(ip) {
            return false;
        }
        let announced = lock(&self.lan_seen)
            .get(peer)
            .is_some_and(|(_, addrs)| addrs.iter().any(|a| a.ip().to_canonical() == ip));
        announced
            && self.endpoint.addr().ip_addrs().any(|own| {
                let own = own.ip().to_canonical();
                !own.is_loopback() && crate::session::is_same_subnet(own, ip)
            })
    }

    pub(crate) fn is_connection_allowed(&self, conn: &Connection) -> bool {
        if self.usb_only() {
            return self.is_usb_connection(conn);
        }
        if self.away_mode() || self.is_usb_connection(conn) {
            return true;
        }
        // Any direct LAN (or USB) path will do: a connection often reports its
        // relay path first while the direct one comes up.
        let peer = crate::device_id(&conn.remote_id());
        let direct: Vec<SocketAddr> = conn
            .paths()
            .iter()
            .filter(|p| !p.is_relay())
            .filter_map(|p| match p.remote_addr() {
                iroh::TransportAddr::Ip(addr) => Some(*addr),
                _ => None,
            })
            .collect();
        let (usb, ip): (Vec<SocketAddr>, Vec<SocketAddr>) =
            direct.into_iter().partition(|a| self.is_usb_addr(a));
        if usb.iter().any(|a| self.is_usb_addr_for(&peer, a)) {
            return true;
        }
        if ip.is_empty() {
            return false;
        }
        // On the peer's hotspot, iroh keeps one direct path and may pick the
        // peer's mobile address over its hotspot one; that path still goes
        // straight to the peer, as its router (#945).
        let gateways = self.default_gateways();
        if let Some(gateway) = ip.iter().find_map(|a| crate::session::gateway_at(a.ip(), &gateways)) {
            lock(&self.router_peers).insert(peer, gateway);
        }
        ip.iter().any(|a| self.is_allowed_peer_ip(&peer, a.ip()))
            || lock(&self.router_peers)
                .get(&peer)
                .is_some_and(|g| crate::session::is_current_gateway(g, &gateways))
    }

    pub(crate) async fn wait_connection_allowed(&self, conn: &Connection) -> bool {
        if !self.usb_only() && (self.away_mode() || self.is_usb_connection(conn)) {
            return true;
        }
        // Up to 200 ms for a direct path, not just for the first path of any kind.
        for _ in 0..20 {
            if self.is_connection_allowed(conn) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.is_connection_allowed(conn)
    }

    /// Our direct addresses, for pairing links. Waits briefly for the
    /// endpoint to learn them right after startup; if no non-loopback
    /// interface is up yet (e.g. right after a PC restart while Wi-Fi is still
    /// associating), falls back to `127.0.0.1:<port>` from the bound socket.
    pub async fn direct_addrs(&self) -> Vec<SocketAddr> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let addrs: Vec<SocketAddr> = self
                .endpoint
                .addr()
                .ip_addrs()
                .copied()
                .filter(|a| self.away_mode() || self.is_pairing_addr(a.ip()))
                .collect();
            if addrs.iter().any(|a| !a.ip().is_loopback()) || tokio::time::Instant::now() >= deadline {
                if !addrs.is_empty() {
                    return addrs;
                }
                return self
                    .bound_v4_port()
                    .map(|port| vec![SocketAddr::from(([127, 0, 0, 1], port))])
                    .unwrap_or_default();
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// Whether a pairing link may name `ip`: a LAN address, or one of this
    /// device's own interface addresses on a network outside the private
    /// ranges (#774), so a phone there can reach it. Never the outside address
    /// a relay reports.
    fn is_pairing_addr(&self, ip: std::net::IpAddr) -> bool {
        crate::session::is_lan_ip(ip)
            || self.own_networks().iter().any(|net| {
                net.addr().to_canonical() == ip.to_canonical()
                    && crate::session::is_on_own_link(ip, std::slice::from_ref(net))
            })
    }

    /// Returns the wildcard IPv4 UDP port used by the USB bridge.
    pub(crate) fn bound_v4_port(&self) -> Option<u16> {
        self.endpoint
            .bound_sockets()
            .into_iter()
            .find(|addr| addr.is_ipv4() && addr.ip().is_unspecified() && addr.port() != 0)
            .map(|addr| addr.port())
    }

    pub(crate) fn register_usb_bridge_port(&self, port: u16, peer: DeviceId) {
        lock(&self.usb_bridge_ports).insert(port, peer);
    }

    pub(crate) fn cancel_pending_usb_port(&self, port: u16) {
        if let Some(pending) = lock(&self.usb_pending).remove(&port) {
            pending.cancel.cancel();
        }
    }

    pub(crate) fn is_usb_addr(&self, addr: &SocketAddr) -> bool {
        addr.ip().to_canonical().is_loopback() && lock(&self.usb_bridge_ports).contains_key(&addr.port())
    }

    pub(crate) fn is_usb_addr_for(&self, peer: &DeviceId, addr: &SocketAddr) -> bool {
        addr.ip().to_canonical().is_loopback() && lock(&self.usb_bridge_ports).get(&addr.port()) == Some(peer)
    }

    pub(crate) fn usb_peer_addr(&self, peer: &DeviceId) -> Option<SocketAddr> {
        lock(&self.usb_peers).get(peer).map(|(addr, _)| *addr)
    }

    pub(crate) fn is_bt_port(&self, port: u16) -> bool {
        lock(&self.bt_bridge_ports).contains(&port)
    }

    /// Whether `peer` has a tunnel over a USB cable (not over Bluetooth).
    pub(crate) fn has_cable(&self, peer: &DeviceId) -> bool {
        self.usb_peer_addr(peer).is_some_and(|addr| !self.is_bt_port(addr.port()))
    }

    pub(crate) fn usb_peer_or_pending_addr(&self, peer: &DeviceId) -> Option<(SocketAddr, bool)> {
        if let Some(addr) = self.usb_peer_addr(peer) {
            return Some((addr, false));
        }
        lock(&self.usb_pending).values().find(|p| &p.peer == peer).map(|p| (p.bridge_addr, true))
    }

    /// Whether `peer` is a PC this phone is plugged into: the PC dials through the cable.
    /// If this device dialed too (over Wi-Fi, say), the two connections would replace each
    /// other, and a Wi-Fi path that only works one way would keep breaking the USB one.
    pub(crate) fn usb_tunnel_inbound(&self, peer: &DeviceId) -> bool {
        lock(&self.usb_inbound).contains(peer) && self.usb_peer_addr(peer).is_some()
    }

    pub(crate) fn is_usb_connection(&self, conn: &Connection) -> bool {
        let peer = crate::device_id(&conn.remote_id());
        if self.has_cable(&peer) {
            return true;
        }
        conn.paths().iter().any(|p| match p.remote_addr() {
            iroh::TransportAddr::Ip(addr) => {
                self.is_usb_addr_for(&peer, addr) && !self.is_bt_port(addr.port())
            }
            _ => false,
        })
    }

    /// Whether pairing over `conn` may go without pairing mode: it comes through a USB
    /// cable's tunnel that adb opened ([`Shared::usb_adb_ports`]), and adb is on. Any app
    /// on a phone can reach the tunnel's port: a tunnel adb didn't open still carries
    /// sessions of PCs already paired (their keys are checked), but pairs only in pairing
    /// mode.
    pub(crate) fn may_pair_over_usb(&self, conn: &Connection) -> bool {
        if !self.is_usb_connection(conn) || !self.platform.adb_may_be_connected() {
            return false;
        }
        let peer = crate::device_id(&conn.remote_id());
        // The ports this connection came in on, and the tunnel this peer proved it is on.
        let mut ports: Vec<u16> = conn
            .paths()
            .iter()
            .filter_map(|p| match p.remote_addr() {
                iroh::TransportAddr::Ip(addr) if self.is_usb_addr_for(&peer, addr) => Some(addr.port()),
                _ => None,
            })
            .collect();
        ports.extend(self.usb_peer_addr(&peer).map(|addr| addr.port()));
        ports.retain(|port| !self.is_bt_port(*port));
        let adb_ports = lock(&self.usb_adb_ports);
        ports.iter().any(|port| adb_ports.contains(port))
    }

    /// Verifies that if `conn` uses a local USB bridge port, its QUIC TLS `DeviceId`
    /// matches the `UsbHello` recorded for that bridge port, promoting the pending
    /// USB tunnel only once authenticated.
    pub(crate) async fn verify_usb_connection(self: &Arc<Self>, conn: &Connection) -> bool {
        let peer = crate::device_id(&conn.remote_id());
        let has_pending_for_peer = || lock(&self.usb_pending).values().any(|p| p.peer == peer);
        let max_iters = if has_pending_for_peer() { 25 } else { 1 };
        for i in 0..max_iters {
            let mut matched_ports = Vec::new();
            for p in conn.paths().iter() {
                let iroh::TransportAddr::Ip(addr) = p.remote_addr() else { continue };
                if !addr.ip().to_canonical().is_loopback() {
                    continue;
                }
                let Some(expected) = lock(&self.usb_bridge_ports).get(&addr.port()).copied() else {
                    continue;
                };
                if expected != peer {
                    self.cancel_pending_usb_port(addr.port());
                    return false;
                }
                matched_ports.push(addr.port());
            }
            if !matched_ports.is_empty() {
                for port in matched_ports {
                    let pending = lock(&self.usb_pending).remove(&port);
                    if let Some(pending) = pending {
                        self.activate_usb_tunnel(pending);
                    }
                }
                return true;
            }
            if i + 1 < max_iters && has_pending_for_peer() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            } else {
                break;
            }
        }
        true
    }

    fn activate_usb_tunnel(self: &Arc<Self>, mut pending: PendingUsbTunnel) {
        let peer = pending.peer;
        let bridge_addr = pending.bridge_addr;
        let bridge_port = bridge_addr.port();
        if self.is_bt_port(bridge_port) && self.has_cable(&peer) {
            pending.cancel.cancel();
            return;
        }
        if let Some(cb) = pending.on_verified.take() {
            cb();
        }
        // Asked before the old tunnel closes below: a session iroh still runs
        // over it is left on a dead path, which nothing else ends until the
        // heartbeat gives up.
        let old_tunnel =
            lock(&self.usb_peers).get(&peer).map(|(addr, _)| *addr).filter(|addr| addr.port() != bridge_port);
        let on_old_tunnel =
            old_tunnel.and_then(|old| self.session(&peer).filter(|s| s.selected_path_uses(old)));
        if let Some((old_addr, old_cancel)) =
            lock(&self.usb_peers).insert(peer, (bridge_addr, pending.cancel))
            && old_addr != bridge_addr
        {
            old_cancel.cancel();
        }
        if pending.inbound {
            lock(&self.usb_inbound).insert(peer);
        } else {
            lock(&self.usb_inbound).remove(&peer);
            if pending.auto_pair {
                lock(&self.usb_manual_pair).remove(&peer);
            } else {
                lock(&self.usb_manual_pair).insert(peer);
            }
            if let Some((serial, adb_addr)) = pending.serial {
                lock(&self.usb_serials).insert(peer, (serial, adb_addr, bridge_port));
            }
        }
        self.note_discovered(peer, (!pending.name.is_empty()).then_some(pending.name));
        self.remember_addrs(&peer, &[bridge_addr]);
        if self.store.is_paired(&peer).unwrap_or(false) {
            self.start_supervisor(peer);
            self.wake_supervisor(&peer);
            if let Some(session) = self.session(&peer) {
                if on_old_tunnel.is_some_and(|s| Arc::ptr_eq(&s, &session)) {
                    session.close(CLOSE_NORMAL, b"tunnel replaced");
                } else {
                    self.publish_online(&session);
                }
            }
            self.refresh_capabilities(&peer);
        } else if !pending.inbound && pending.auto_pair {
            let s = self.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(100)).await;
                if !s.store.is_paired(&peer).unwrap_or(false) {
                    let _ = pairing::start_nearby(&s, peer).await;
                }
            });
        }
    }

    pub(crate) fn note_discovered(&self, peer: DeviceId, name: Option<String>) {
        if self.store.is_paired(&peer).unwrap_or(false) {
            return;
        }
        let device = DiscoveredDevice { id: peer, name };
        let is_new = lock(&self.discovered).insert(peer, device.clone()).as_ref() != Some(&device);
        if is_new {
            self.emit(NodeEvent::Discovered(device));
        }
    }

    /// Phone: a PC opened a tunnel into this phone; `from_adb` when its hello carried a
    /// nonce this phone was given through adb.
    pub(crate) fn on_usb_tunnel_accepted(
        self: &Arc<Self>,
        peer: DeviceId,
        name: String,
        bridge_addr: SocketAddr,
        cancel: CancellationToken,
        from_adb: bool,
    ) {
        let port = bridge_addr.port();
        if from_adb {
            lock(&self.usb_adb_ports).insert(port);
        } else {
            lock(&self.usb_adb_ports).remove(&port);
        }
        if let Some(old) = lock(&self.usb_pending).insert(
            port,
            PendingUsbTunnel {
                peer,
                name,
                bridge_addr,
                cancel: cancel.clone(),
                inbound: true,
                auto_pair: false,
                serial: None,
                on_verified: None,
            },
        ) {
            old.cancel.cancel();
        }
        let s = self.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = cancel.cancelled() => {}
                _ = tokio::time::sleep(DIAL_TIMEOUT + Duration::from_secs(5)) => {
                    s.cancel_pending_usb_port(port);
                }
            }
        });
    }

    /// PC: this PC opened a tunnel to `peer`. `from_adb` when it went through adb and adb
    /// didn't say something other than the phone's app answered it: only then may `peer`
    /// pair over it without pairing mode ([`Shared::may_pair_over_usb`]).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn on_usb_tunnel_connected(
        self: &Arc<Self>,
        peer: DeviceId,
        name: String,
        bridge_addr: SocketAddr,
        cancel: CancellationToken,
        auto_pair: bool,
        from_adb: bool,
        serial: Option<(String, SocketAddr)>,
        on_verified: Option<Box<dyn FnOnce() + Send>>,
    ) {
        let port = bridge_addr.port();
        // Unless it already ended: the port may come back for another. Under the bridge
        // ports' lock, so it can't end in between.
        let bridges = lock(&self.usb_bridge_ports);
        if from_adb && bridges.contains_key(&port) {
            lock(&self.usb_adb_ports).insert(port);
        } else {
            lock(&self.usb_adb_ports).remove(&port);
        }
        drop(bridges);
        if let Some(old) = lock(&self.usb_pending).insert(
            port,
            PendingUsbTunnel {
                peer,
                name,
                bridge_addr,
                cancel,
                inbound: false,
                auto_pair,
                serial,
                on_verified,
            },
        ) {
            old.cancel.cancel();
        }
        let s = self.clone();
        tokio::spawn(async move {
            s.probe_usb_tunnel(peer, bridge_addr).await;
        });
    }

    pub(crate) async fn on_usb_tunnel_disconnected(&self, peer: DeviceId, bridge_addr: SocketAddr) {
        let bridge_port = bridge_addr.port();
        // Keep `bridge_port` in `usb_bridge_ports` and `bt_bridge_ports` across
        // `network_change().await` (and until any dead-tunnel session is closed),
        // so path watchers classify the bridge address as USB or Bluetooth rather
        // than LAN while it is still selected. The guard cleans up on early
        // returns too.
        struct ForgetBridgePort<'a> {
            shared: &'a Shared,
            peer: DeviceId,
            port: u16,
        }
        impl Drop for ForgetBridgePort<'_> {
            fn drop(&mut self) {
                let mut bridges = lock(&self.shared.usb_bridge_ports);
                if bridges.get(&self.port) == Some(&self.peer) {
                    bridges.remove(&self.port);
                    lock(&self.shared.bt_bridge_ports).remove(&self.port);
                    // A check that finished while the port was still listed may
                    // have marked it as adb's again.
                    lock(&self.shared.usb_adb_ports).remove(&self.port);
                }
            }
        }
        let forget_port = ForgetBridgePort { shared: self, peer, port: bridge_port };

        // Asked before the tunnel is forgotten below: afterwards nothing says the
        // session ran over it, and a session still on the dead tunnel read as the LAN.
        let on_tunnel = self.session(&peer).filter(|s| s.uses_usb_bridge_port(bridge_port));
        lock(&self.usb_pending).remove(&bridge_port);
        lock(&self.usb_adb_ports).remove(&bridge_port);
        let removed = {
            let mut peers = lock(&self.usb_peers);
            if peers.get(&peer).is_some_and(|(addr, _)| *addr == bridge_addr) {
                peers.remove(&peer);
                lock(&self.usb_inbound).remove(&peer);
                lock(&self.usb_manual_pair).remove(&peer);
                let mut serials = lock(&self.usb_serials);
                if serials.get(&peer).is_some_and(|(_, _, port)| *port == bridge_port) {
                    serials.remove(&peer);
                }
                // An Elevated helper started over this phone's adb keeps running: the
                // tunnel also ends while the cable stays in (Wi-Fi came or went, a stalled
                // tunnel was recycled), and ending the helper then moved the phone off the
                // cable (#1272). It stops when adb loses the phone (`usb::reconcile_adb_devices`).
                true
            } else {
                false
            }
        };
        if !removed {
            return;
        }
        if !self.store.is_paired(&peer).unwrap_or(false) && !lock(&self.lan_seen).contains_key(&peer) {
            if lock(&self.discovered).remove(&peer).is_some() {
                self.emit(NodeEvent::DiscoveryExpired(peer));
            }
            return;
        }
        if let Ok(Some(record)) = self.store.get_peer(&peer) {
            self.remember_addrs(&peer, &record.last_addrs);
        }
        self.endpoint.network_change().await;
        let survived = if let Some(session) = self.session(&peer) {
            let rode_tunnel = on_tunnel.is_some_and(|s| Arc::ptr_eq(&s, &session));
            if rode_tunnel && !session.selected_path_avoids(bridge_addr) {
                session.close(CLOSE_NORMAL, b"tunnel disconnected");
                None
            } else {
                Some(session)
            }
        } else {
            None
        };
        drop(forget_port);
        if let Some(session) = survived {
            self.publish_online(&session);
        }
        self.wake_supervisor(&peer);
        self.refresh_capabilities(&peer);
    }

    pub(crate) fn retry_usb_auto_pair(self: &Arc<Self>) {
        let peers: Vec<DeviceId> = lock(&self.usb_peers).keys().copied().collect();
        let manual = lock(&self.usb_manual_pair).clone();
        for peer in peers.into_iter().filter(|p| !manual.contains(p)) {
            if !self.store.is_paired(&peer).unwrap_or(false) {
                let s = self.clone();
                tokio::spawn(async move {
                    let _ = pairing::start_nearby(&s, peer).await;
                });
            }
        }
    }

    /// Feeds known addresses of a peer into address lookup.
    pub fn remember_addrs(&self, peer: &DeviceId, addrs: &[SocketAddr]) {
        let allow_wan = self.internet_on();
        let usb_only = self.usb_only();
        let mut all: Vec<SocketAddr> = addrs
            .iter()
            .copied()
            .filter(|a| {
                if self.is_usb_addr_for(peer, a) {
                    true
                } else if usb_only || a.ip().is_loopback() {
                    false
                } else {
                    allow_wan || self.is_lan_peer_ip(peer, a.ip())
                }
            })
            .collect();
        if let Some(usb_addr) = self.usb_peer_addr(peer)
            && !all.contains(&usb_addr)
        {
            all.push(usb_addr);
        }
        if all.is_empty() && (allow_wan || usb_only) {
            return;
        }
        if let Ok(key) = crate::public_key(peer) {
            self.memory.add_endpoint_info(EndpointInfo::new(key).with_ip_addrs(all));
        }
    }

    /// Removes any cached non-LAN (cellular / public IPv6 / WAN) or stale loopback
    /// addresses for `peer` so `maintain` does not repeatedly dial a dead endpoint.
    pub(crate) fn purge_non_lan_addrs(&self, peer: &DeviceId) {
        if let Ok(Some(record)) = self.store.get_peer(peer) {
            let lan_only: Vec<SocketAddr> = record
                .last_addrs
                .iter()
                .copied()
                .filter(|a| !a.ip().to_canonical().is_loopback() && self.is_lan_peer_ip(peer, a.ip()))
                .collect();
            if lan_only.len() != record.last_addrs.len()
                && let Some(seen) = record.last_seen
            {
                let _ = self.store.record_seen(peer, seen, &lan_only);
            }
            self.remember_addrs(peer, &lan_only);
        }
    }

    /// Computes the capability matrix for a paired device from its last known
    /// capabilities, this device's state and the user's toggles.
    pub fn capability_matrix(&self, peer: &DeviceId) -> Result<CapabilityMatrix> {
        let record = self.store.get_peer(peer)?.ok_or(Error::NotPaired)?;
        let toggles = self.store.toggles(peer)?;
        let local = {
            let local = self.local.read().unwrap_or_else(|e| e.into_inner());
            DeviceFacts::new(&local.device, local.capabilities().into_iter().collect(), local.power)
        };
        let remote = DeviceFacts::new(&record.info, record.caps, record.power);
        let usb_only = self.usb_only();
        let mut paths = if usb_only { Vec::new() } else { vec![ConnectionPath::Lan] };
        if self.usb_peer_addr(peer).is_some()
            || self.session(peer).is_some_and(|s| s.path() == ConnectionPath::Usb)
        {
            paths.push(ConnectionPath::Usb);
        }
        if self.internet_on() {
            paths.push(ConnectionPath::Relay);
        }
        let allows = lock(&self.peer_allows).get(peer).cloned();
        Ok(features::compute(
            *peer,
            MatrixInputs {
                local: &local,
                peer: &remote,
                paths: &paths,
                toggles: &toggles,
                peer_allows: allows.as_ref(),
            },
        ))
    }

    /// Tells a peer which toggles this device has on for it
    /// (`hello.update.allows`), so it can show what's waiting on this side.
    pub(crate) async fn send_allows(&self, session: &Arc<Session>) {
        let Ok(toggles) = self.store.toggles(&session.peer) else { return };
        let allows = features::DEVICE_TOGGLES
            .iter()
            .filter(|(name, default)| toggles.get(*name).copied().unwrap_or(*default))
            .map(|(name, _)| (*name).to_owned())
            .collect();
        let update = HelloUpdate { allows: Some(allows), ..Default::default() };
        if let Ok(env) = Envelope::new(types::HELLO_UPDATE, &update) {
            let _ = session.send(env).await;
        }
    }

    /// Stores what a peer announced it allows this device, and recomputes
    /// its matrix. The matrix goes out even when it's the same (a switch
    /// behind another one that's off changes nothing in it), so Settings
    /// shows what the peer allows now.
    pub(crate) fn peer_allows_changed(&self, peer: &DeviceId, allows: Vec<String>) {
        let allows = features::sanitize_allows(allows);
        let changed = lock(&self.peer_allows).insert(*peer, allows.clone()).as_ref() != Some(&allows);
        if changed {
            self.emit_capabilities(peer, true);
        }
    }

    /// Recomputes a device's capability matrix and emits it if it changed.
    pub fn refresh_capabilities(&self, peer: &DeviceId) {
        self.emit_capabilities(peer, false);
    }

    /// Recomputes a device's capability matrix and emits it if it changed,
    /// or `always`.
    fn emit_capabilities(&self, peer: &DeviceId, always: bool) {
        let matrix = match self.capability_matrix(peer) {
            Ok(matrix) => matrix,
            Err(Error::NotPaired) => return,
            Err(e) => {
                tracing::warn!(peer = %peer.short(), error = %e, "failed to compute capabilities");
                return;
            }
        };
        let changed = lock(&self.matrices).insert(*peer, matrix.clone()).as_ref() != Some(&matrix);
        if changed || always {
            self.emit(NodeEvent::Capabilities(matrix));
        }
    }

    /// Recomputes every paired device's matrix (after a local change).
    fn refresh_all_capabilities(&self) {
        match self.store.list_peers() {
            Ok(peers) => peers.iter().for_each(|p| self.refresh_capabilities(&p.id)),
            Err(e) => tracing::warn!(error = %e, "failed to list peers"),
        }
    }

    /// Stores a newly paired device and starts keeping it connected.
    pub async fn complete_pairing(self: &Arc<Self>, peer: DeviceId, info: DeviceInfo) -> Result<()> {
        let info = info.sanitized();
        let paired_at = crate::now_unix();
        let mut reassigned_queue = false;
        // The same physical device paired again (after a reinstall it has a new identity):
        // move its history and queue to the new pairing and forget the old one. Only the
        // install ID decides; same-name devices (two family phones) stay separate.
        let online_peers: Vec<DeviceId> = self.live_sessions().into_iter().map(|s| s.peer).collect();
        let replaced: Vec<DeviceId> = match info.install_id.as_deref() {
            Some(install_id) => self
                .store
                .list_peers()
                .unwrap_or_default()
                .into_iter()
                .filter(|old| {
                    old.id != peer
                        && !online_peers.contains(&old.id)
                        && old.info.kind == info.kind
                        && old.info.install_id.as_deref() == Some(install_id)
                })
                .map(|old| old.id)
                .collect(),
            None => Vec::new(),
        };
        // Store the new pairing first: if that fails, the old one is untouched.
        // Storing it also moves the old entry's history and queue over.
        self.store.upsert_peer_skipping(&peer, &info, paired_at, &online_peers)?;
        for old in replaced {
            let _ = self.store.reassign_timeline(&old, &peer);
            let _ = self.store.reassign_send_queue_peer(&old, &peer);
            let _ = self.store.reassign_cancelled_transfers_peer(&old, &peer);
            {
                let mut cancelled = lock(&self.cancelled_transfers);
                let moved: Vec<String> =
                    cancelled.iter().filter(|(p, _)| *p == old).map(|(_, id)| id.clone()).collect();
                for id in moved {
                    cancelled.remove(&(old, id.clone()));
                    cancelled.insert((peer, id));
                }
            }
            reassigned_queue = true;
            let _ = self.forget_peer(&old).await;
            // Its row is already gone, so forget_peer doesn't announce it.
            self.emit(NodeEvent::DeviceRemoved(old));
        }
        tracing::info!(peer = %peer.short(), "paired");
        let device = PairedDevice {
            id: peer,
            info,
            paired_at,
            link: LinkState::Offline { last_seen: None },
            can_wake: false,
            reconnect: true,
        };
        self.emit(NodeEvent::DeviceAdded(device.clone()));
        self.emit(NodeEvent::Pairing(PairingEvent::Paired(device)));
        if reassigned_queue {
            self.emit(NodeEvent::QueueChanged);
        }
        // The nearby list on either side would keep offering the device it
        // just paired with until the mDNS entry expired (#514).
        if lock(&self.discovered).remove(&peer).is_some() {
            self.emit(NodeEvent::DiscoveryExpired(peer));
        }
        self.start_supervisor(peer);
        self.queue_notify.notify_waiters();
        Ok(())
    }

    /// This PC's beacon secret, made the first time it's needed.
    pub(crate) fn beacon_key(&self) -> Result<[u8; 32]> {
        let mut cached = lock(&self.beacon_key);
        if let Some(key) = *cached {
            return Ok(key);
        }
        let key = match self.store.own_beacon_key()? {
            Some(key) => key,
            None => {
                let key = crate::beacon::new_key();
                self.store.set_own_beacon_key(&key)?;
                key
            }
        };
        *cached = Some(key);
        Ok(key)
    }

    /// A new beacon secret, when this PC has one, for the phones still
    /// paired: a removed phone can't recognise the beacon any more.
    async fn renew_beacon_key(self: &Arc<Self>) {
        if !matches!(self.store.own_beacon_key(), Ok(Some(_))) {
            return;
        }
        let key = crate::beacon::new_key();
        if let Err(e) = self.store.set_own_beacon_key(&key) {
            tracing::warn!(error = %e, "can't renew the beacon secret");
            return;
        }
        *lock(&self.beacon_key) = Some(key);
        for session in self.live_sessions() {
            crate::beacon::send_key(self, &session).await;
        }
    }

    /// Removes a paired device locally (after we or the peer unpaired).
    pub async fn forget_peer(self: &Arc<Self>, peer: &DeviceId) -> Result<()> {
        let peer_name = self.peer_name(peer);
        // The Elevated helper this PC started for it over the cable goes too.
        crate::elevated_usb::stop_for_peer(self, peer);
        let linux_cleanup = self.linux_unlock_activity.begin_cleanup(*peer);
        // Keys a phone kept to unlock that PC (ADR 0009). The PC's sealed
        // passwords go with the device's row.
        {
            let (platform, pc) = (self.platform.clone(), *peer);
            let _ = tokio::task::spawn_blocking(move || platform.unlock_forget(&pc, None)).await;
        }
        let dropped_count = self
            .store
            .list_send_queue(Some(peer))
            .map(|items| {
                u32::try_from(
                    items
                        .iter()
                        .filter(|i| {
                            matches!(i.status, crate::QueueStatus::Waiting | crate::QueueStatus::Sending)
                        })
                        .count(),
                )
                .unwrap_or(u32::MAX)
            })
            .unwrap_or(0);
        let active_transfer_ids: Vec<String> = lock(&self.transfers)
            .iter()
            .filter(|(_, ctrl)| &ctrl.peer == peer)
            .map(|(id, ctrl)| {
                ctrl.cancel.cancel();
                id.clone()
            })
            .collect();
        for id in active_transfer_ids {
            lock(&self.transfers).remove(&id);
        }
        lock(&self.cancelled_transfers).retain(|(p, _)| p != peer);
        // One transaction: an error leaves both the device and its queue.
        let (existed, dropped_queue) = self.store.remove_peer_with_queue(peer)?;
        for (id, _) in &dropped_queue {
            transfer::cleanup_staging_id(self, id);
        }
        if let Some(sup) = lock(&self.supervisors).remove(peer) {
            sup.cancel.cancel();
        }
        if let Some(session) = lock(&self.sessions).remove(peer) {
            session.close(CLOSE_NORMAL, b"unpaired");
        }
        if existed {
            self.renew_beacon_key().await;
        }
        self.linux_unlock_activity.clear_failures(peer);
        let (platform, pc) = (self.platform.clone(), *peer);
        let _ = tokio::task::spawn_blocking(move || {
            let _cleanup = linux_cleanup;
            platform.linux_unlock_forget(&pc, None);
        })
        .await;
        lock(&self.links).remove(peer);
        lock(&self.lan_seen).remove(peer);
        lock(&self.lan_heard).remove(peer);
        lock(&self.mdns_retried).remove(peer);
        lock(&self.dial_failures).remove(peer);
        lock(&self.declined_by_peer).remove(peer);
        lock(&self.router_peers).remove(peer);
        lock(&self.matrices).remove(peer);
        lock(&self.peer_allows).remove(peer);
        lock(&self.remote).remove_peer(peer);
        lock(&self.pens).remove_peer(peer);
        lock(&self.storage).remove_peer(peer);
        lock(&self.storage).forget_saves(peer);
        self.toggles.remove_peer(peer);
        self.deck.remove_peer(peer);
        self.shown_calls.forget(peer);
        self.clear_remote_ring(*peer, None);
        let peer_id = *peer;
        self.stop_local_ring_if(move |ring| ring.peer == peer_id).await;
        self.notifications.clear_peer(peer);
        self.stop_webcam(peer);
        // The session was removed above, so `on_session_end` won't clear these:
        // a one-time "show my screen" must not outlive the pairing.
        lock(&self.pc_mirror_sessions).remove(peer);
        lock(&self.pc_camera_sessions).remove(peer);
        lock(&self.pc_camera_views).remove(peer);
        lock(&self.watch_offers).remove(peer);
        self.stop_mic(peer);
        self.stop_showing_all(peer);
        self.take_outgoing_mirror_sessions(peer);
        // Unpaired, it's a LocalSend device like any other again.
        if lock(&self.paired_localsend).remove(peer).is_some() {
            self.emit(NodeEvent::LocalSendChanged);
        }
        if !dropped_queue.is_empty() {
            self.emit(NodeEvent::QueueChanged);
            if dropped_count > 0 {
                self.emit(NodeEvent::QueueDroppedOnUnpair { peer: *peer, peer_name, dropped_count });
            }
        }
        if existed {
            self.emit(NodeEvent::DeviceRemoved(*peer));
        }
        Ok(())
    }

    /// Registers an established session, resolving duplicates: if both
    /// devices dialed at once, the connection opened by the device with the
    /// lower ID wins on both sides.
    fn register_session(
        self: &Arc<Self>,
        conn: Connection,
        dialer: DeviceId,
        streams: (iroh::endpoint::SendStream, iroh::endpoint::RecvStream),
        remote: nectarlink_protocol::messages::Hello,
    ) -> Option<Arc<Session>> {
        let peer = crate::device_id(&conn.remote_id());
        if conn.close_reason().is_some() {
            return None;
        }
        if !self.is_connection_allowed(&conn) {
            tracing::debug!(peer = %peer.short(), "refusing session on non-LAN path while away_mode is off");
            conn.close(VarInt::from_u32(CLOSE_NORMAL), b"away mode disabled");
            return None;
        }
        // Unpaired while the handshake ran (both sides check before it).
        if !self.store.is_paired(&peer).unwrap_or(false) {
            tracing::debug!(peer = %peer.short(), "refusing session: no longer paired");
            conn.close(VarInt::from_u32(ErrorCode::Unpaired.close_code()), b"unpaired");
            return None;
        }
        // Either side may have dialed: while the user has reconnecting off,
        // this device stays disconnected from that one.
        if !self.reconnects(&peer) {
            tracing::debug!(peer = %peer.short(), "refusing session: reconnecting is off for this device");
            conn.close(VarInt::from_u32(CLOSE_NORMAL), RECONNECT_OFF);
            return None;
        }
        let is_usb = self.is_usb_connection(&conn);
        // Read before the sessions lock, which the proximity side doesn't nest in.
        let held_while_away = self.holds_while_away(&peer);
        let mut sessions = lock(&self.sessions);
        // Shutting down: `Node::shutdown` cancels, then takes the sessions under
        // this lock, so one registered after that would outlive it.
        if self.cancel.is_cancelled() {
            drop(sessions);
            conn.close(VarInt::from_u32(CLOSE_NORMAL), SHUTTING_DOWN);
            return None;
        }
        if let Some(existing) = sessions.get(&peer).filter(|s| s.is_alive()) {
            if keeps_existing_session(is_usb, existing, dialer) {
                drop(sessions);
                conn.close(VarInt::from_u32(CLOSE_DUPLICATE), b"duplicate");
                return None;
            }
            existing.close(CLOSE_DUPLICATE, b"duplicate");
        }

        let localsend = remote.localsend_fingerprint().map(str::to_ascii_lowercase);
        let localsend_changed = {
            let mut known = lock(&self.paired_localsend);
            match &localsend {
                Some(f) => known.insert(peer, f.clone()).as_ref() != Some(f),
                None => known.remove(&peer).is_some(),
            }
        };
        if localsend_changed {
            self.emit(NodeEvent::LocalSendChanged);
        }
        let remote_device = remote.device.sanitized();
        if let Err(e) = self.store.update_info(&peer, &remote_device) {
            tracing::warn!(error = %e, "failed to update peer info");
        }
        // What the apps show is what's stored, so the event carries that.
        let effective_device = self.store.get_peer(&peer).ok().flatten().map(|p| p.info);
        let caps = features::sanitize_capabilities(remote.caps);
        if let Err(e) = self.store.update_capabilities(&peer, Some(&caps), Some(remote.power.effective())) {
            tracing::warn!(error = %e, "failed to update peer capabilities");
        }

        // The pen starts afresh with the session, before it can carry any:
        // the other side's numbering may have started over with it (its app
        // restarted).
        lock(&self.pens).remove_peer(&peer);
        let weak = Arc::downgrade(self);
        let no_history = caps.contains("clip.no_history");
        let session = Session::spawn(self, conn, dialer, streams, no_history, move |ended| {
            if let Some(shared) = weak.upgrade() {
                shared.on_session_end(&ended);
            }
        });
        // Held before it's in the map, where a notification posted now would find
        // it: replacing a held session must not let one out (prime_proximity below
        // is too late for that).
        session.hold_for_proximity(held_while_away);
        sessions.insert(peer, session.clone());
        drop(sessions);
        lock(&self.dial_failures).remove(&peer);
        lock(&self.declined_by_peer).remove(&peer);

        tracing::info!(peer = %peer.short(), path = ?session.path(), "connected");
        let allow_wan = self.away_mode();
        let addrs: Vec<SocketAddr> = session
            .remote_ip_addrs()
            .into_iter()
            .filter(|a| {
                !a.ip().to_canonical().is_loopback() && (allow_wan || self.is_lan_peer_ip(&peer, a.ip()))
            })
            .collect();
        let persisted_addrs = if addrs.is_empty() {
            self.store
                .get_peer(&peer)
                .ok()
                .flatten()
                .map(|r| {
                    r.last_addrs
                        .into_iter()
                        .filter(|a| {
                            !a.ip().to_canonical().is_loopback()
                                && (allow_wan || self.is_lan_peer_ip(&peer, a.ip()))
                        })
                        .collect()
                })
                .unwrap_or_default()
        } else {
            addrs
        };
        if let Err(e) = self.store.record_seen(&peer, crate::now_unix(), &persisted_addrs) {
            tracing::warn!(error = %e, "failed to record peer addresses");
        }
        self.remember_addrs(&peer, &persisted_addrs);
        if let Some(info) = effective_device {
            self.emit(NodeEvent::PeerInfoChanged { device: peer, info });
        }
        self.emit(NodeEvent::PeerPowerChanged { device: peer, power: remote.power.effective() });
        self.refresh_capabilities(&peer);
        // Before anything goes out on it: notifications held while away stay held.
        self.prime_proximity(&session);
        self.publish_online(&session);
        // Only now: nothing the peer sends is handled before it's online here.
        session.start();
        self.queue_notify.notify_waiters();

        // Unlock keys it was meant to forget while away. A task of its own: a
        // Linux forget waits for the phone's answer.
        {
            let (shared, session) = (self.clone(), session.clone());
            tokio::spawn(async move {
                let _ = crate::unlock::send_owed_forgets(shared, session).await;
            });
        }

        // Bring the peer up to date with state it may have missed.
        let battery = self.local.read().unwrap_or_else(|e| e.into_inner()).battery.clone();
        // Its own task: confirming the cancels waits for a reply.
        let (shared, s) = (self.clone(), session.clone());
        tokio::spawn(async move { shared.send_pending_transfer_cancels(&s).await });
        let shared = self.clone();
        let s = session.clone();
        tokio::spawn(async move {
            if let Some(battery) = battery
                && let Ok(env) = Envelope::new(types::EVENT_BATTERY, &battery)
            {
                let _ = s.send(env).await;
            }
            shared.send_media_state(&s).await;
            shared.send_held_notifications(&s).await;
            shared.send_hidden_apps(&s).await;
            shared.send_notification_snapshot(&s).await;
            shared.send_call_state(&s).await;
            shared.send_toggles_state(&s).await;
            shared.send_allows(&s).await;
            crate::actions::send_wake_info(&shared, &s).await;
            crate::beacon::send_key(&shared, &s).await;
            shared.send_proximity_hello(&s).await;
            crate::actions::send_active_tasks(&shared, &s).await;
            shared.send_deck(&s).await;
            shared.send_update_hints(&s).await;
        });
        Some(session)
    }

    fn on_session_end(&self, ended: &Arc<Session>) {
        let paired = self.store.is_paired(&ended.peer).unwrap_or(false);
        let mut sessions = lock(&self.sessions);
        let current = sessions.get(&ended.peer).is_some_and(|current| Arc::ptr_eq(current, ended));
        if current {
            sessions.remove(&ended.peer);
            self.clear_remote_ring(ended.peer, None);
            lock(&self.pc_mirror_sessions).remove(&ended.peer);
            lock(&self.pc_camera_sessions).remove(&ended.peer);
            lock(&self.pc_camera_views).remove(&ended.peer);
            lock(&self.watch_offers).remove(&ended.peer);
            lock(&self.pens).remove_peer(&ended.peer);
            lock(&self.storage).remove_peer(&ended.peer);
            self.toggles.remove_peer(&ended.peer);
            self.deck.remove_peer(&ended.peer);
            self.proximity_session_ended(&ended.peer);
            if paired {
                // Why, as QUIC tells it: timed out, closed by the other side...
                let reason = ended.conn.close_reason().map(|r| r.to_string()).unwrap_or_default();
                tracing::info!(peer = %ended.peer.short(), %reason, "disconnected");
                // Still under the lock: a new session for the peer can't
                // register (and say it's online) until this is said, so a
                // stale "offline" never lands after a fresh "online".
                self.set_link(ended.peer, LinkState::Offline { last_seen: Some(crate::now_unix()) });
            }
            drop(sessions);
            self.stop_showing_all(&ended.peer);
            self.stop_webcam(&ended.peer);
            self.stop_mic(&ended.peer);
            // A PC gone while its mouse was here can't send it back.
            if self.we_offer(crate::MIRROR_POINTER) {
                let peer = ended.peer;
                let platform = self.platform.clone();
                tokio::task::spawn_blocking(move || platform.pointer_leave(&peer));
            }
            let outgoing = self.take_outgoing_mirror_sessions(&ended.peer);
            if !outgoing.is_empty() {
                let peer = ended.peer;
                let platform = self.platform.clone();
                tokio::task::spawn_blocking(move || {
                    for session_id in outgoing {
                        platform.mirror_stop_requested(&peer, session_id);
                    }
                });
            }
            let _ = self.store.clear_send_queue_retry_delays(&ended.peer);
            self.queue_notify.notify_waiters();
        }
    }

    fn start_supervisor(self: &Arc<Self>, peer: DeviceId) {
        let mut supervisors = lock(&self.supervisors);
        if supervisors.contains_key(&peer) {
            return;
        }
        let wake = Arc::new(Notify::new());
        let own_change = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reconnect_on = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancel = self.cancel.child_token();
        supervisors.insert(
            peer,
            Supervisor {
                wake: wake.clone(),
                own_change: own_change.clone(),
                reconnect_on: reconnect_on.clone(),
                cancel: cancel.clone(),
            },
        );
        let signals = DialSignals { wake, own_change, reconnect_on };
        tokio::spawn(maintain(Arc::downgrade(self), peer, signals, cancel));
    }

    fn wake_supervisor(&self, peer: &DeviceId) {
        if let Some(sup) = lock(&self.supervisors).get(peer) {
            sup.wake.notify_one();
        }
    }

    /// [`Self::wake_supervisor`] for Reconnect turned back on: a change on
    /// this device ([`DialView::own_change`]), and one the user asked for, so
    /// it ends a wait for a redial whatever the cooldown on wakes, and starts
    /// the backoff over.
    fn wake_supervisor_for_reconnect_on(&self, peer: &DeviceId) {
        if let Some(sup) = lock(&self.supervisors).get(peer) {
            sup.own_change.store(true, std::sync::atomic::Ordering::Relaxed);
            sup.reconnect_on.store(true, std::sync::atomic::Ordering::Relaxed);
            sup.wake.notify_one();
        }
    }

    /// Forgets a Reconnect the supervisor hasn't acted on yet, as Reconnect
    /// was turned off again.
    fn forget_reconnect_on(&self, peer: &DeviceId) {
        if let Some(sup) = lock(&self.supervisors).get(peer) {
            sup.reconnect_on.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Dials a paired device and runs the handshake.
    async fn dial(self: &Arc<Self>, peer: DeviceId, lan_timeouts: &mut u32) -> Result<Arc<Session>> {
        struct CloseOnDrop(Option<Connection>);
        impl Drop for CloseOnDrop {
            fn drop(&mut self) {
                if let Some(conn) = self.0.take() {
                    conn.close(VarInt::from_u32(CLOSE_NORMAL), b"dial cancelled");
                }
            }
        }

        // Only a connect timeout continues the streak, not a stalled hello.
        let previous = std::mem::take(lan_timeouts);
        let usb = self.usb_peer_addr(&peer);
        let mut addr = EndpointAddr::new(crate::public_key(&peer)?);
        if let Some(usb_addr) = usb {
            addr = addr.with_ip_addr(usb_addr);
        } else if self.usb_only() {
            // No cable, and nothing else may be tried.
            return Err(Error::Offline);
        }
        let conn = match tokio::time::timeout(DIAL_TIMEOUT, self.endpoint.connect(addr, ALPN_SESSION)).await {
            Ok(Ok(conn)) => conn,
            Err(_)
            | Ok(Err(
                ConnectError::Connection { source: ConnectionError::TimedOut, .. }
                | ConnectError::Connecting {
                    source: ConnectingError::ConnectionError { source: ConnectionError::TimedOut, .. },
                    ..
                },
            )) => {
                if usb.is_none() && self.local_network.load(std::sync::atomic::Ordering::Relaxed) {
                    *lan_timeouts = previous.saturating_add(1);
                }
                self.count_unreached_dial(peer);
                return Err(Error::Timeout);
            }
            Ok(Err(e)) => {
                self.count_unreached_dial(peer);
                return Err(crate::error::net(e));
            }
        };
        let mut guard = CloseOnDrop(Some(conn));
        #[cfg(feature = "test-support")]
        self.holds.pass("dial.connected").await;
        let conn_ref = guard.0.as_ref().expect("connection present");
        let usb_verified = self.verify_usb_connection(conn_ref).await;
        if !usb_verified || !self.wait_connection_allowed(conn_ref).await {
            tracing::debug!(peer = %peer.short(), "refusing outgoing session on non-LAN path while away_mode is off");
            if let Some(c) = guard.0.take() {
                c.close(VarInt::from_u32(CLOSE_NORMAL), b"away mode disabled");
            }
            if usb_verified {
                // Reached, but over no direct path this device may use.
                self.count_unreached_dial(peer);
            }
            return Err(Error::Offline);
        }
        // The other device connected while this dialed (a dial can take many
        // seconds to reach a device that was off, and lands when it comes back):
        // no hello. Greeting would make a second session, and settling the pair
        // closes one with whatever was on its way over it. Except over the cable,
        // where it greets whenever `register_session` would let it replace the
        // session, by the same rule ([`keeps_existing_session`]). Not by the
        // session's path: that reads as the cable as soon as the peer has a
        // tunnel, also for a session that came up another way before it.
        if let Some(existing) = self.session(&peer)
            && (!self.is_usb_connection(conn_ref) || keeps_existing_session(true, &existing, self.id))
        {
            tracing::debug!(peer = %peer.short(), "not greeting: already connected");
            return Ok(existing);
        }
        // Reconnecting was turned off while this dialed: no hello, so the other
        // device doesn't register a session this one would close at once.
        let Some(_handshake) = self.begin_handshake(peer, conn_ref) else {
            tracing::debug!(peer = %peer.short(), "not greeting: shutting down, or reconnecting is off for this device");
            return Err(Error::Declined);
        };
        let hello = session::local_hello(self);
        let (send, recv, remote) = match session::handshake_dialer(conn_ref, &hello).await {
            Ok(parts) => parts,
            Err(e) => {
                self.note_dial_refusal(peer, conn_ref);
                return Err(e);
            }
        };
        let conn = guard.0.take().expect("connection present");
        let answered = conn.clone();
        match self.register_session(conn, self.id, (send, recv), remote).or_else(|| self.session(&peer)) {
            Some(session) => Ok(session),
            None => {
                self.note_dial_refusal(peer, &answered);
                Err(Error::Offline)
            }
        }
    }

    /// Counts a dial that didn't reach `peer` directly, for the Connection
    /// Doctor's AP isolation check.
    fn count_unreached_dial(&self, peer: DeviceId) {
        *lock(&self.dial_failures).entry(peer).or_insert(0) += 1;
    }

    /// Remembers that `peer` turned this dial away because reconnecting to
    /// this device is off on it (`reconnect off`, from its accept or its
    /// `register_session`).
    fn note_dial_refusal(&self, peer: DeviceId, conn: &Connection) {
        if closed_as_reconnect_off(conn) {
            lock(&self.declined_by_peer).insert(peer);
        }
    }

    /// Starts a session handshake with `peer` over `conn`, unless this node is
    /// shutting down or reconnecting to `peer` is off: then `conn` is closed
    /// (as turned away, for the switch), and `None`. Each is read and the
    /// handshake recorded under one lock, and shutting down or turning the
    /// switch off closes what's recorded afterwards ([`Self::close_handshakes`]),
    /// so a handshake that saw neither is closed: it can't greet the other
    /// device (which would register the session and show this one online) or
    /// register here after either.
    fn begin_handshake(&self, peer: DeviceId, conn: &Connection) -> Option<Handshake<'_>> {
        let mut handshakes = lock(&self.handshakes);
        if self.cancel.is_cancelled() {
            drop(handshakes);
            conn.close(VarInt::from_u32(CLOSE_NORMAL), SHUTTING_DOWN);
            return None;
        }
        if !self.reconnects(&peer) {
            drop(handshakes);
            conn.close(VarInt::from_u32(CLOSE_NORMAL), RECONNECT_OFF);
            return None;
        }
        handshakes.entry(peer).or_default().push(conn.clone());
        Some(Handshake { shared: self, peer, id: conn.stable_id() })
    }

    /// Closes the session handshakes under way with `peer`: reconnecting to it was
    /// just turned off.
    fn close_handshakes(&self, peer: &DeviceId) {
        let running = lock(&self.handshakes).remove(peer).unwrap_or_default();
        for conn in running {
            conn.close(VarInt::from_u32(CLOSE_NORMAL), RECONNECT_OFF);
        }
    }

    /// Closes every session handshake under way: this node is shutting down.
    fn close_all_handshakes(&self) {
        let running: Vec<_> = lock(&self.handshakes).drain().flat_map(|(_, conns)| conns).collect();
        for conn in running {
            conn.close(VarInt::from_u32(CLOSE_NORMAL), SHUTTING_DOWN);
        }
    }

    /// Verifies a newly connected USB tunnel by completing a QUIC TLS 1.3 handshake
    /// exclusively over `bridge_addr` before trusting `UsbHello`.
    pub(crate) async fn probe_usb_tunnel(self: &Arc<Self>, peer: DeviceId, bridge_addr: SocketAddr) {
        let Ok(key) = crate::public_key(&peer) else {
            self.cancel_pending_usb_port(bridge_addr.port());
            return;
        };
        let Ok(builder) = Endpoint::builder(presets::Minimal)
            .crypto_provider(crate::tls::provider())
            .secret_key(self.secret.clone())
            .relay_mode(RelayMode::Disabled)
            .portmapper_config(PortmapperConfig::Disabled)
            .clear_ip_transports()
            .bind_addr(SocketAddr::from(([127, 0, 0, 1], 0)))
        else {
            self.cancel_pending_usb_port(bridge_addr.port());
            return;
        };
        let Ok(probe_ep) = builder.bind().await else {
            self.cancel_pending_usb_port(bridge_addr.port());
            return;
        };
        let addr = EndpointAddr::new(key).with_ip_addr(bridge_addr);
        let Ok(Ok(conn)) = tokio::time::timeout(DIAL_TIMEOUT, probe_ep.connect(addr, ALPN_SESSION)).await
        else {
            self.cancel_pending_usb_port(bridge_addr.port());
            probe_ep.close().await;
            return;
        };
        if !self.verify_usb_connection(&conn).await || self.usb_peer_addr(&peer) != Some(bridge_addr) {
            self.cancel_pending_usb_port(bridge_addr.port());
        }
        conn.close(VarInt::from_u32(CLOSE_NORMAL), b"usb probe");
        probe_ep.close().await;
    }

    /// Sends a message to every connected device.
    /// Tells `session`'s peer of the newest builds this device heard of.
    async fn send_update_hints(&self, session: &Session) {
        if !self.offers(&session.peer, nectarlink_protocol::messages::UPDATE_HINT).unwrap_or(false) {
            return;
        }
        let hints: Vec<(String, String)> = lock(&self.update_hints).clone().into_iter().collect();
        for (channel, version) in hints {
            let hint = nectarlink_protocol::messages::UpdateHint { channel, version };
            if let Ok(env) = Envelope::new(types::EVENT_UPDATE, &hint) {
                let _ = session.send(env).await;
            }
        }
    }

    async fn broadcast(&self, env: Envelope) {
        for session in self.live_sessions() {
            if let Err(e) = session.send(env.clone()).await {
                tracing::debug!(peer = %session.peer.short(), error = %e, "broadcast failed");
            }
        }
    }
}

/// Awaits `dial_fut`, interrupting it (returning `None`) if `usb_ready()` becomes true
/// on a wake notification. If a non-USB wake arrives while `dial_fut` is still pending
/// and `dial_fut` eventually returns `Err`, re-notifies `wake` so the caller does not
/// sleep through its backoff with a dropped wake.
async fn await_dial_with_wake<T, E>(
    dial_fut: impl std::future::Future<Output = std::result::Result<T, E>>,
    wake: &Notify,
    mut usb_ready: impl FnMut() -> bool,
) -> Option<std::result::Result<T, E>> {
    tokio::pin!(dial_fut);
    let mut woke_during_dial = false;
    loop {
        tokio::select! {
            res = &mut dial_fut => {
                if res.is_err() && woke_during_dial {
                    wake.notify_one();
                }
                return Some(res);
            }
            _ = wake.notified() => {
                if usb_ready() {
                    return None;
                }
                woke_during_dial = true;
            }
        }
    }
}

/// Dials `peer`, interrupting an in-flight non-USB dial if a USB tunnel comes up while waiting.
async fn dial_with_usb_interrupt(
    node: &Arc<Shared>,
    peer: DeviceId,
    wake: &Notify,
    lan_timeouts: &mut u32,
    backoff: Duration,
) -> bool {
    let result = if node.usb_peer_addr(&peer).is_some() {
        node.dial(peer, lan_timeouts).await
    } else {
        let Some(result) = await_dial_with_wake(node.dial(peer, lan_timeouts), wake, || {
            node.usb_peer_addr(&peer).is_some() && node.session(&peer).is_none()
        })
        .await
        else {
            return true;
        };
        result
    };
    if let Err(error) = result {
        dial_failed(node, peer, &error, backoff, lan_timeouts, std::time::Instant::now());
        return false;
    }
    true
}

/// Minimum gap between wake-triggered backoff resets for one peer, so repeated
/// wakes (network watcher, Wake-on-LAN, USB, sightings) cannot keep hammering a
/// peer that is offline or refusing connections.
const WAKE_BACKOFF_RESET_COOLDOWN: Duration = Duration::from_secs(120);

/// Returns the backoff for the next retry after a failed dial: doubles up to
/// [`BACKOFF_MAX`] on timeout, or resets to [`BACKOFF_MIN`] when woken early
/// — at most once per [`WAKE_BACKOFF_RESET_COOLDOWN`] per device.
fn next_dial_backoff(
    backoff: Duration,
    woken: bool,
    now: std::time::Instant,
    last_wake_reset: &mut Option<std::time::Instant>,
) -> Duration {
    if woken && wake_resets(now, last_wake_reset) { BACKOFF_MIN } else { (backoff * 2).min(BACKOFF_MAX) }
}

/// Whether a wake at `now` may cut a wait short: at most once per
/// [`WAKE_BACKOFF_RESET_COOLDOWN`] per device. Records it when it may.
fn wake_resets(now: std::time::Instant, last_wake_reset: &mut Option<std::time::Instant>) -> bool {
    let can_reset =
        last_wake_reset.is_none_or(|prev| now.saturating_duration_since(prev) >= WAKE_BACKOFF_RESET_COOLDOWN);
    if can_reset {
        *last_wake_reset = Some(now);
    }
    can_reset
}

/// [`next_dial_backoff`], unless what woke the sleep after a failed dial was
/// Reconnect turned back on (`reconnect_on`): that starts the backoff over
/// without using up the cooldown, which is for wakes nobody asked for.
fn backoff_after_failed_dial(
    backoff: Duration,
    woken: bool,
    reconnect_on: bool,
    now: std::time::Instant,
    last_wake_reset: &mut Option<std::time::Instant>,
) -> Duration {
    if woken && reconnect_on { BACKOFF_MIN } else { next_dial_backoff(backoff, woken, now, last_wake_reset) }
}

/// How a wait before redialing ended ([`wait_before_redial`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RedialWait {
    /// The wait ran out, or a wake cut it short (once per cooldown).
    Over,
    /// Reconnect was turned back on: dial at once, the backoff back at
    /// [`BACKOFF_MIN`].
    ReconnectOn,
    /// The supervisor was cancelled.
    Cancelled,
}

/// Waits until `deadline` before redialing after a session ended. A wake (a
/// network change, a LAN sighting) ends it sooner, but only once per
/// [`WAKE_BACKOFF_RESET_COOLDOWN`]: they come often enough to undo the
/// backoff otherwise. Reconnect turned back on ends it whatever the cooldown.
async fn wait_before_redial(
    deadline: tokio::time::Instant,
    signals: &DialSignals,
    last_wake_reset: &mut Option<std::time::Instant>,
    cancel: &CancellationToken,
) -> RedialWait {
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return RedialWait::Over,
            _ = signals.wake.notified() => {
                if signals.take_reconnect_on() {
                    return RedialWait::ReconnectOn;
                }
                if wake_resets(std::time::Instant::now(), last_wake_reset) {
                    return RedialWait::Over;
                }
            }
            _ = cancel.cancelled() => return RedialWait::Cancelled,
        }
    }
}

/// A session has to last this long for its end to count as the other device
/// going away rather than the link flapping. Ending sooner backs off before
/// the next dial, so a session that keeps dying a minute or two in (a phone's
/// Wi-Fi dozing, a relay path that keeps dropping) doesn't redial, greet and
/// send its whole state again every time, all night.
const STABLE_SESSION: Duration = Duration::from_secs(10 * 60);
/// A session ending sooner than this most likely ran over a path that
/// doesn't hold (mobile data handing over, a non-LAN path the peer refused).
const SHORT_SESSION: Duration = Duration::from_secs(15);

/// After a session that lasted `lived` ended: `None` to dial again at once
/// with the backoff back at [`BACKOFF_MIN`], or the wait before dialing
/// (before jitter) and the backoff after it.
fn after_session(lived: Duration, backoff: Duration) -> Option<(Duration, Duration)> {
    if lived >= STABLE_SESSION { None } else { Some((backoff, (backoff * 2).min(BACKOFF_MAX))) }
}

/// What the reconnect loop does once a session ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionEnded {
    /// Dial again at once, the backoff back at [`BACKOFF_MIN`]: the session
    /// lasted, or another one has already replaced it.
    Redial,
    /// Wait `wait` (before jitter), then dial with `next` as the backoff.
    /// `purge_non_lan`: first forget the peer's non-LAN addresses, as the
    /// session died too soon for a path that holds.
    Wait { wait: Duration, next: Duration, purge_non_lan: bool },
}

/// After a session that lasted `lived` ended, with `replaced` when the peer
/// is already connected again through another one.
fn session_ended(lived: Duration, backoff: Duration, replaced: bool) -> SessionEnded {
    match after_session(lived, backoff) {
        Some((wait, next)) if !replaced => {
            SessionEnded::Wait { wait, next, purge_non_lan: lived < SHORT_SESSION }
        }
        _ => SessionEnded::Redial,
    }
}

/// What the reconnect loop knows of a peer it has no session with, read
/// once at the top of a pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DialView {
    /// Reconnecting to the peer is on ([`Shared::reconnects`]).
    reconnects: bool,
    /// No network or cable a dial could reach ([`Shared::nothing_to_dial`]).
    nothing_to_dial: bool,
    /// This phone is plugged into the peer, which dials through the cable
    /// ([`Shared::usb_tunnel_inbound`]).
    usb_inbound: bool,
    /// This plug-in already had its [`USB_DIAL_GRACE`].
    waited_for_usb: bool,
    /// A USB tunnel this device can dial through is ready.
    usb_outbound: bool,
    /// This device's ID is the higher of the two.
    higher_id: bool,
    /// The backoff is at [`BACKOFF_MIN`]: no dial failed since it was reset.
    backoff_at_min: bool,
    /// Woken for a change on this device since its last session or dial: its
    /// network came back or changed, or Reconnect was turned on. The other
    /// device has no reason to be dialing just now.
    own_change: bool,
}

/// The next thing the reconnect loop does for a peer it has no session with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DialStep {
    /// Don't dial: wait for a wake.
    Idle,
    /// Give the PC [`USB_DIAL_GRACE`] to dial through the cable first.
    AwaitUsbDial,
    /// Wait [`DEFER_DIAL`], then dial, so two devices coming up together
    /// don't both dial.
    DeferThenDial,
    /// Dial now.
    Dial,
}

fn dial_step(view: DialView) -> DialStep {
    // Reconnecting is off for this device, or there's no network it could
    // be on: don't dial until that changes (which wakes this loop).
    if !view.reconnects || view.nothing_to_dial {
        return DialStep::Idle;
    }
    // Plugged in: the PC dials through the cable. Dial only if it hasn't by then.
    if view.usb_inbound && !view.waited_for_usb {
        return DialStep::AwaitUsbDial;
    }
    // When both devices come up together they'd dial each other at once and
    // one connection would be dropped. The higher ID briefly defers so the
    // lower one usually wins; it still dials in case the other can't reach it.
    // Skip the deferral if an outbound USB tunnel is already ready, or when
    // what woke this was a change here: the other device lost this one and is
    // waiting out its backoff, so deferring only adds the wait.
    if view.higher_id && view.backoff_at_min && !view.usb_outbound && !view.own_change {
        return DialStep::DeferThenDial;
    }
    DialStep::Dial
}

/// Whether `existing`, a live session with a peer, stays when another
/// session with it comes up, one `dialer` opened (over the cable when
/// `is_usb`): `false` lets the new one replace it. [`Shared::register_session`]
/// settles a pair by this, and [`Shared::dial`] asks it before its hello, so
/// the two can't come apart. If both devices dialed at once, the connection
/// the lower ID opened wins on both sides.
fn keeps_existing_session(is_usb: bool, existing: &Session, dialer: DeviceId) -> bool {
    let tie_break = existing.dialer != dialer && existing.dialer < dialer;
    match (is_usb, existing.path()) {
        (true, ConnectionPath::Usb) => tie_break,
        // Already on the cable through the phone's USB tethering (#726):
        // one through adb's tunnel would only replace it with another way
        // over the same cable, and drop the session for nothing.
        (true, ConnectionPath::UsbNetwork) => true,
        // The cable beats any other way.
        (true, _) => false,
        (false, ConnectionPath::Usb) => true,
        // Two dials over the phone's USB tethering at once are both
        // "not adb" here, and each side may have registered the other's
        // first: only the dialer tie-break makes both keep the same one.
        // QUIC still picks the tethering path for whichever stays.
        (false, _) => tie_break,
    }
}

/// What wakes a peer's reconnect loop, and why ([`Supervisor`]).
struct DialSignals {
    wake: Arc<Notify>,
    own_change: Arc<std::sync::atomic::AtomicBool>,
    reconnect_on: Arc<std::sync::atomic::AtomicBool>,
}

impl DialSignals {
    /// Takes a Reconnect turned on that the loop hasn't acted on yet
    /// (`reconnect_on`). That is a change on this device whenever it lands,
    /// so it marks `own_change` again: the loop forgets changes made while
    /// connected once the session has ended, and a Reconnect turned on just
    /// then would lose its mark with them and wait `DEFER_DIAL` to dial.
    fn take_reconnect_on(&self) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let on = self.reconnect_on.swap(false, Relaxed);
        if on {
            self.own_change.store(true, Relaxed);
        }
        on
    }
}

/// Keeps one paired device connected: waits while a session is alive,
/// otherwise dials with exponential backoff. Woken early by LAN discovery.
async fn maintain(shared: Weak<Shared>, peer: DeviceId, signals: DialSignals, cancel: CancellationToken) {
    use std::sync::atomic::Ordering::Relaxed;
    let DialSignals { wake, own_change, reconnect_on } = &signals;
    let mut backoff = BACKOFF_MIN;
    let mut lan_timeouts = 0;
    let mut last_wake_reset: Option<std::time::Instant> = None;
    // Set once this phone has given its PC the chance to dial through the cable.
    let mut waited_for_usb = false;
    loop {
        let Some(node) = shared.upgrade() else { return };
        if cancel.is_cancelled() {
            return;
        }
        // A Reconnect turned on before this pass is answered by it: the pass
        // waits on the session that came up, dials (which clears it again,
        // for one turned on since), or idles with the backoff reset anyway.
        // Taken before looking for a session, so one turned on after the
        // session is found still ends the wait once it closes.
        signals.take_reconnect_on();
        if let Some(session) = node.session(&peer) {
            lan_timeouts = 0;
            waited_for_usb = false;
            lock(&node.mdns_retried).remove(&peer);
            drop(node);
            tokio::select! {
                _ = session.cancel.cancelled() => {}
                _ = cancel.cancelled() => return,
            }
            #[cfg(feature = "test-support")]
            if let Some(n) = shared.upgrade() {
                n.holds.pass("supervisor.session_ended").await;
            }
            // A change here while connected says nothing about why it ended.
            own_change.store(false, Relaxed);
            let lived = session.started.elapsed();
            let replaced = shared.upgrade().is_some_and(|n| n.session(&peer).is_some());
            let SessionEnded::Wait { wait, next, purge_non_lan } = session_ended(lived, backoff, replaced)
            else {
                backoff = BACKOFF_MIN;
                last_wake_reset = None;
                continue;
            };
            // A short-lived session (< 15s) just dropped (e.g. mobile data transition or
            // remote peer rejected non-LAN path): purge non-LAN addresses.
            if purge_non_lan && let Some(n) = shared.upgrade() {
                n.purge_non_lan_addrs(&peer);
            }
            // Sleep with exponential backoff so we never flap in a loop.
            let jitter = wait.mul_f64(rand::random::<f64>() * 0.2);
            let deadline = tokio::time::Instant::now() + wait + jitter;
            backoff = match wait_before_redial(deadline, &signals, &mut last_wake_reset, &cancel).await {
                RedialWait::Over => next,
                RedialWait::ReconnectOn => BACKOFF_MIN,
                RedialWait::Cancelled => return,
            };
            continue;
        }
        let usb_inbound = node.usb_tunnel_inbound(&peer);
        // Unplugged before the PC dialled: the next plug-in gets its grace again.
        if !usb_inbound {
            waited_for_usb = false;
        }
        let view = DialView {
            reconnects: node.reconnects(&peer),
            nothing_to_dial: node.nothing_to_dial(&peer),
            usb_inbound,
            waited_for_usb,
            usb_outbound: node.usb_peer_addr(&peer).is_some(),
            higher_id: node.id > peer,
            backoff_at_min: backoff == BACKOFF_MIN,
            own_change: own_change.load(Relaxed),
        };
        let step = dial_step(view);
        if matches!(step, DialStep::Dial | DialStep::DeferThenDial) {
            own_change.store(false, Relaxed);
            reconnect_on.store(false, Relaxed);
        }
        let ok = match step {
            DialStep::Idle => {
                lan_timeouts = 0;
                drop(node);
                tokio::select! {
                    _ = wake.notified() => {}
                    _ = cancel.cancelled() => return,
                }
                backoff = BACKOFF_MIN;
                last_wake_reset = None;
                waited_for_usb = false;
                continue;
            }
            DialStep::AwaitUsbDial => {
                waited_for_usb = true;
                drop(node);
                let deadline = tokio::time::Instant::now() + USB_DIAL_GRACE;
                loop {
                    tokio::select! {
                        _ = tokio::time::sleep_until(deadline) => break,
                        _ = wake.notified() => {}
                        _ = cancel.cancelled() => return,
                    }
                    if shared.upgrade().is_some_and(|n| n.session(&peer).is_some()) {
                        break;
                    }
                }
                continue;
            }
            DialStep::DeferThenDial => {
                #[cfg(feature = "test-support")]
                node.holds.pass("dial.deferred").await;
                drop(node);
                tokio::select! {
                    _ = tokio::time::sleep(DEFER_DIAL) => {}
                    _ = cancel.cancelled() => return,
                }
                let Some(again) = shared.upgrade() else { return };
                // Back to the top if it connected meanwhile, or if reconnecting was
                // turned off while this waited (dialing then would connect for a moment
                // and show this device online on the other side).
                if again.session(&peer).is_some() || !again.reconnects(&peer) {
                    continue;
                }
                dial_with_usb_interrupt(&again, peer, wake, &mut lan_timeouts, backoff).await
            }
            DialStep::Dial => {
                let ok = dial_with_usb_interrupt(&node, peer, wake, &mut lan_timeouts, backoff).await;
                drop(node);
                ok
            }
        };
        if ok {
            continue;
        }
        // Up to 20% jitter so many devices don't retry in lockstep.
        let jitter = backoff.mul_f64(rand::random::<f64>() * 0.2);
        let woken = tokio::select! {
            _ = tokio::time::sleep(backoff + jitter) => false,
            _ = wake.notified() => true,
            _ = cancel.cancelled() => return,
        };
        // A Reconnect turned on while the dial was under way: its wake came
        // back after the dial failed (`await_dial_with_wake`).
        let reconnect = woken && signals.take_reconnect_on();
        let now = std::time::Instant::now();
        backoff = backoff_after_failed_dial(backoff, woken, reconnect, now, &mut last_wake_reset);
    }
}

fn should_restart_mdns(
    timeouts: u32,
    seen_ago: Option<Duration>,
    restart_ago: Option<Duration>,
    pairing: bool,
) -> bool {
    !pairing
        && timeouts >= 3
        && seen_ago.is_none_or(|age| age >= Duration::from_secs(60))
        && restart_ago.is_none_or(|age| age >= Duration::from_secs(120))
}

/// Logs a failed dial at `now` and, when LAN dials keep timing out, restarts
/// mDNS once for this offline stretch. It doesn't wake the supervisor: a peer
/// the new mDNS finds wakes it (`DiscoveryEvent::Discovered`), and a wake for
/// one that isn't there would undo the backoff.
fn dial_failed(
    node: &Arc<Shared>,
    peer: DeviceId,
    error: &Error,
    backoff: Duration,
    timeouts: &mut u32,
    now: std::time::Instant,
) {
    let record = node.store.get_peer(&peer).ok().flatten();
    let saved = record.as_ref().map_or(&[][..], |r| r.last_addrs.as_slice());
    let mdns = lock(&node.lan_seen).get(&peer).map(|(_, addrs)| addrs.clone()).unwrap_or_default();
    // Dials resolve through mDNS's cache, which stamps `lan_seen` each time:
    // only a real announcement says the peer is out there now.
    let seen_ago = lock(&node.lan_heard).get(&peer).map(|at| now.saturating_duration_since(*at));
    let mdns_seen_ago_secs = seen_ago.map(|age| age.as_secs());
    let addresses_match =
        !mdns.is_empty() && saved.len() == mdns.len() && saved.iter().all(|a| mdns.contains(a));
    let local = node.local_nets.get(crate::usb_net::LIVE_FRESH);
    let interfaces = local.nets.chunk_by(|a, b| a.index == b.index).count();
    tracing::debug!(peer = %peer.short(), error = %error, retry_in = ?backoff,
        saved_addrs = saved.len(), ?mdns_seen_ago_secs, mdns_addrs = mdns.len(), addresses_match,
        interfaces, "dial failed");

    if record.is_none() || !should_restart_mdns(*timeouts, seen_ago, None, false) {
        return;
    }
    let mut last = lock(&node.mdns_switch);
    let Some(cadence) = lock(&node.lan_discovery).as_ref().map(|(_, c)| *c) else { return };
    let pairing = node.open_to_nearby_pairing() || node.pairing.ceremony_active();
    let latest = lock(&node.lan_heard).get(&peer).map(|at| now.saturating_duration_since(*at));
    if !should_restart_mdns(*timeouts, latest, last.map(|at| now.saturating_duration_since(at)), pairing)
        // The phone's screen is off: no searching the network (#800).
        || !node.screen_interactive()
        || lock(&node.mdns_retried).contains(&peer)
        || node.usb_only()
        || node.usb_peer_addr(&peer).is_some()
        || node.session(&peer).is_some()
        || !node.reconnects(&peer)
        || node.cancel.is_cancelled()
    {
        return;
    }
    // Charge failed attempts too. A bad interface must not cause a restart loop.
    *last = Some(now);
    *timeouts = 0;
    lock(&node.mdns_retried).insert(peer);
    if install_mdns_locked(node, cadence, false).is_err() {
        tracing::debug!(peer = %peer.short(), "could not restart mDNS after dial timeouts");
        return;
    }
    tracing::info!(peer = %peer.short(), saved_addrs = saved.len(), ?mdns_seen_ago_secs,
        mdns_addrs = mdns.len(), addresses_match, interfaces, "restarted mDNS after LAN dial timeouts");
}

/// Whether the other device closed `conn` because reconnecting to this one is
/// off on it.
fn closed_as_reconnect_off(conn: &Connection) -> bool {
    matches!(
        conn.close_reason(),
        Some(iroh::endpoint::ConnectionError::ApplicationClosed(close))
            if close.error_code == VarInt::from_u32(CLOSE_NORMAL) && close.reason.as_ref() == RECONNECT_OFF
    )
}

/// The reason a device gives when it turns away one it isn't reconnecting to.
const RECONNECT_OFF: &[u8] = b"reconnect off";
/// The reason a device shutting down gives for a connection it turns away:
/// the same as for the sessions it closes ([`Node::shutdown`]).
const SHUTTING_DOWN: &[u8] = b"shutdown";

/// A session handshake under way with a peer ([`Shared::begin_handshake`]);
/// dropped once the session is registered or the handshake failed.
struct Handshake<'a> {
    shared: &'a Shared,
    peer: DeviceId,
    id: usize,
}

impl Drop for Handshake<'_> {
    fn drop(&mut self) {
        let mut handshakes = lock(&self.shared.handshakes);
        if let Some(running) = handshakes.get_mut(&self.peer) {
            running.retain(|conn| conn.stable_id() != self.id);
            if running.is_empty() {
                handshakes.remove(&self.peer);
            }
        }
    }
}

/// Accepts `nectarlink/0` sessions from paired devices.
#[derive(Debug, Clone)]
struct SessionProtocol(Weak<Shared>);

impl ProtocolHandler for SessionProtocol {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let Some(shared) = self.0.upgrade() else { return Err(AcceptError::from_err(Error::Offline)) };
        let peer = crate::device_id(&conn.remote_id());
        if !shared.verify_usb_connection(&conn).await {
            tracing::debug!(peer = %peer.short(), "refusing session: USB hello identity mismatch");
            conn.close(VarInt::from_u32(ErrorCode::Denied.close_code()), b"usb identity mismatch");
            return Err(AcceptError::from_err(Error::Denied));
        }
        if !shared.store.is_paired(&peer).unwrap_or(false) {
            tracing::debug!(peer = %peer.short(), "refusing session from unpaired device");
            conn.close(VarInt::from_u32(ErrorCode::Unpaired.close_code()), b"unpaired");
            return Err(AcceptError::from_err(Error::NotPaired));
        }
        // "Stop reconnecting": refused before the handshake, so the device
        // dialing never registers the session and shows this one online for a
        // moment on each try. A switch turned off while the handshake runs closes
        // it (`Shared::begin_handshake`).
        let Some(_handshake) = shared.begin_handshake(peer, &conn) else {
            tracing::debug!(peer = %peer.short(), "refusing incoming session: shutting down, or reconnecting is off for this device");
            return Err(AcceptError::from_err(Error::Declined));
        };
        if !shared.wait_connection_allowed(&conn).await {
            tracing::debug!(peer = %peer.short(), "refusing incoming session on non-LAN path while away_mode is off");
            conn.close(VarInt::from_u32(CLOSE_NORMAL), b"away mode disabled");
            return Err(AcceptError::from_err(Error::Offline));
        }
        let hello = session::local_hello(&shared);
        match session::handshake_listener(&conn, &hello).await {
            Ok((send, recv, remote)) => {
                shared.register_session(conn, peer, (send, recv), remote);
                Ok(())
            }
            Err(e) => {
                tracing::debug!(peer = %peer.short(), error = %e, "incoming handshake failed");
                Err(AcceptError::from_err(e))
            }
        }
    }
}

/// Accepts `nectarlink-pair/0` connections while pairing.
#[derive(Debug, Clone)]
struct PairProtocol(Weak<Shared>);

impl ProtocolHandler for PairProtocol {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let Some(shared) = self.0.upgrade() else { return Err(AcceptError::from_err(Error::Offline)) };
        if !shared.verify_usb_connection(&conn).await {
            conn.close(VarInt::from_u32(ErrorCode::Denied.close_code()), b"usb identity mismatch");
            return Err(AcceptError::from_err(Error::Denied));
        }
        if !shared.wait_connection_allowed(&conn).await {
            tracing::debug!("refusing incoming pairing on non-LAN path while away_mode is off");
            conn.close(VarInt::from_u32(CLOSE_NORMAL), b"away mode disabled");
            return Err(AcceptError::from_err(Error::Offline));
        }
        pairing::accept(shared, conn).await;
        Ok(())
    }
}

/// See [`Node::peer_permissions`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerPermissions {
    pub power: PowerLevel,
    pub permissions: Vec<(features::Permission, bool)>,
    pub allows: Option<std::collections::BTreeSet<String>>,
    pub can_ask: bool,
}

/// The NectarLink engine. One per app.
///
/// Commands are async methods; everything that changes is reported through
/// [`Node::events`]. Cheap to clone.
#[derive(Clone)]
pub struct Node {
    shared: Arc<Shared>,
    router: Arc<Router>,
}

impl std::fmt::Debug for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Node").field("id", &self.shared.id).finish_non_exhaustive()
    }
}

impl Node {
    /// Loads or creates the device identity and trust store, starts
    /// networking, and begins reconnecting to paired devices.
    pub async fn start(config: NodeConfig, platform: Arc<dyn Platform>) -> Result<Node> {
        std::fs::create_dir_all(&config.data_dir)?;
        crate::store::keep_private(&config.data_dir);
        let protector = config.key_protector.clone().unwrap_or_else(identity::default_protector);
        let secret = identity::load_or_create(&config.data_dir, protector.as_ref())?;
        let store = Store::open(&config.data_dir)?;
        let relay_settings = store.relay_settings().unwrap_or_else(|err| {
            tracing::warn!(%err, "can't load relay settings; using defaults");
            RelaySettings::default()
        });
        let relay_map = relay_settings.enabled_map(config.away_mode && !config.usb_only);
        #[cfg(not(target_os = "linux"))]
        let proxy = None;
        #[cfg(target_os = "linux")]
        let relay_connector = match config.network_interface.as_ref().filter(|name| !name.is_empty()) {
            Some(name) => Some(crate::direct_network::RelayConnector::start(name.clone()).await?),
            None => None,
        };
        #[cfg(target_os = "linux")]
        let proxy = relay_connector.as_ref().map(|route| route.url());
        if let Err(e) = store.seal_queue_with(protector.clone()) {
            tracing::warn!(error = %e, "can't seal the send queue");
        }
        let _ = store.reset_interrupted_sending();
        let _ = store.expire_stale_queue_items(crate::now_unix_ms());
        let _ = store.prune_cancelled_transfers(
            crate::now_unix().saturating_sub(crate::store::CANCELLED_TRANSFER_RETENTION_SECS),
        );
        let cancelled_transfers: std::collections::HashSet<(DeviceId, String)> =
            store.list_cancelled_transfers().unwrap_or_default().into_iter().collect();
        let (clipboard_history, pruned) = crate::clipboard_history::ClipboardHistoryStore::open_with_pruned(
            &config.data_dir,
            protector.clone(),
        );
        for id in pruned {
            let _ = store.delete_timeline_by_ref(&id);
        }
        let localsend =
            crate::localsend::LocalSendState::open(&config.data_dir, protector, config.localsend_port)?;
        #[cfg(feature = "test-support")]
        let localsend =
            if config.localsend_ephemeral_port { localsend.with_ephemeral_port() } else { localsend };

        // A stable port lets paired devices reconnect to the addresses they
        // remember even where local discovery is blocked (guest Wi-Fi, some
        // routers and VPNs). Reuse the last one; take any free port if it's
        // gone, and remember that instead.
        let saved = if config.port == 0 { Ports::load(&config.data_dir) } else { None };
        let wanted =
            if config.port != 0 { Some(Ports { v4: config.port, v6: Some(config.port) }) } else { saved };
        #[cfg(feature = "test-support")]
        let pin_first_path =
            config.pin_first_path.then(|| Arc::new(std::sync::atomic::AtomicBool::new(true)));
        // Right after a restart the previous process may still be letting go
        // of the ports, so try them for a moment before taking others.
        let mut bound = bind_endpoint(
            &config,
            secret.clone(),
            wanted,
            relay_map.clone(),
            proxy,
            #[cfg(feature = "test-support")]
            pin_first_path.clone(),
        )
        .await;
        for _ in 0..PORT_RETRIES {
            if bound.is_ok() || wanted.is_none() {
                break;
            }
            tokio::time::sleep(PORT_RETRY_DELAY).await;
            bound = bind_endpoint(
                &config,
                secret.clone(),
                wanted,
                relay_map.clone(),
                proxy,
                #[cfg(feature = "test-support")]
                pin_first_path.clone(),
            )
            .await;
        }
        let endpoint = match bound {
            Ok(endpoint) => endpoint,
            Err(e) if config.port == 0 && wanted.is_some() => {
                tracing::info!(error = %e, "saved ports unavailable; using others");
                bind_endpoint(
                    &config,
                    secret.clone(),
                    None,
                    relay_map.clone(),
                    proxy,
                    #[cfg(feature = "test-support")]
                    pin_first_path.clone(),
                )
                .await?
            }
            Err(e) => return Err(e),
        };
        if config.port == 0
            && let Some(bound) = Ports::of(&endpoint.bound_sockets())
            && Some(bound) != saved
        {
            bound.save(&config.data_dir);
        }
        let id = crate::device_id(&endpoint.id());

        let lookups = endpoint.address_lookup().map_err(crate::error::net)?;
        let memory = MemoryLookup::new();
        lookups.add(memory.clone());

        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        let (device, install_key) = crate::identity::split_install_secret(config.device.clone());
        let shared = Arc::new(Shared {
            id,
            secret,
            endpoint: endpoint.clone(),
            store,
            platform,
            local: RwLock::new(LocalState {
                app_version: config.app_version.clone(),
                device,
                install_key,
                power: config.power,
                extra_capabilities: config.capabilities.clone(),
                battery: None,
                adb: config.adb_server.is_some(),
            }),
            pairing: PairingState::default(),
            cancel: CancellationToken::new(),
            events,
            latest: Mutex::default(),
            sessions: Mutex::new(HashMap::new()),
            links: Mutex::new(HashMap::new()),
            supervisors: Mutex::new(HashMap::new()),
            discovered: Mutex::new(HashMap::new()),
            lan_seen: Mutex::new(HashMap::new()),
            lan_heard: Mutex::new(HashMap::new()),
            mdns_retried: Mutex::new(std::collections::HashSet::new()),
            networks_seen: Mutex::new(None),
            paired_localsend: Mutex::new(HashMap::new()),
            update_hints: Mutex::new(HashMap::new()),
            lan_discovery: Mutex::new(None),
            discovery_fast: std::sync::atomic::AtomicBool::new(false),
            screen_interactive: std::sync::atomic::AtomicBool::new(true),
            mdns_switch: Mutex::new(None),
            lan_wanted: std::sync::atomic::AtomicBool::new(false),
            lan_retrying: std::sync::atomic::AtomicBool::new(false),
            incoming_turns: Mutex::new(HashMap::new()),
            dial_failures: Mutex::new(HashMap::new()),
            declined_by_peer: Mutex::new(std::collections::HashSet::new()),
            handshakes: Mutex::new(HashMap::new()),
            matrices: Mutex::new(HashMap::new()),
            peer_allows: Mutex::new(HashMap::new()),
            away_mode: std::sync::atomic::AtomicBool::new(config.away_mode),
            usb_only: std::sync::atomic::AtomicBool::new(config.usb_only),
            local_network: std::sync::atomic::AtomicBool::new(true),
            mdns_addresses: Arc::default(),
            local_nets: Default::default(),
            router_peers: Mutex::new(HashMap::new()),
            relay_settings: Mutex::new(relay_settings),
            relay_map,
            relay_scope: Arc::new(Notify::new()),
            #[cfg(target_os = "linux")]
            relay_connector,
            memory,
            pkarr: Mutex::new(None),
            notifications: Feed::default(),
            notification_history: Mutex::new(Vec::new()),
            players: Default::default(),
            rings: Default::default(),
            calls: Default::default(),
            shown_calls: Default::default(),
            toggles: Default::default(),
            wallpaper: Default::default(),
            wake_info: Default::default(),
            beacon_key: Mutex::new(None),
            proximity: Default::default(),
            tasks: Default::default(),
            deck: Default::default(),
            mirror_stops: Mutex::new(HashMap::new()),
            outgoing_mirror_sessions: Mutex::new(std::collections::HashSet::new()),
            pc_mirror_sessions: Mutex::new(std::collections::HashSet::new()),
            pc_camera_sessions: Mutex::new(std::collections::HashSet::new()),
            pc_camera_views: Mutex::new(std::collections::HashSet::new()),
            watch_offers: Mutex::new(HashMap::new()),
            webcam_stops: Mutex::new(HashMap::new()),
            mic_stops: Mutex::new(HashMap::new()),
            diag_asks: crate::diag_ask::State::default(),
            call_audio_stops: Mutex::new(HashMap::new()),
            call_audio_lost: Mutex::new(None),
            call_audio_tests: Mutex::new(HashMap::new()),
            link_tests: Mutex::new(std::collections::HashSet::new()),
            remote: Mutex::new(Default::default()),
            pens: Mutex::new(Default::default()),
            unlock_requests: Mutex::new(crate::unlock::Requests::new()),
            unlock_prompts: Mutex::new(HashMap::new()),
            linux_unlock_activity: crate::linux_unlock::Activity::default(),
            storage: Mutex::new(Default::default()),
            clipboard_history,
            last_clip_suggestion: Mutex::new(None),
            private_clip_lifetime: config.private_clip_lifetime,
            localsend,
            usb_listener_port: std::sync::atomic::AtomicU16::new(0),
            usb_bridge_ports: Arc::new(Mutex::new(HashMap::new())),
            usb_pending: Mutex::new(HashMap::new()),
            usb_peers: Arc::new(Mutex::new(HashMap::new())),
            bt_bridge_ports: Arc::new(Mutex::new(std::collections::HashSet::new())),
            bt_listener_port: std::sync::atomic::AtomicU16::new(0),
            usb_serials: Mutex::new(HashMap::new()),
            wireless_adb_serials: Mutex::new(HashMap::new()),
            usb_helpers: Mutex::new(HashMap::new()),
            usb_inbound: Mutex::new(std::collections::HashSet::new()),
            usb_manual_pair: Mutex::new(std::collections::HashSet::new()),
            usb_nonces: crate::usb::UsbNonces::default(),
            usb_adb_ports: Mutex::new(std::collections::HashSet::new()),
            usb_poke: Arc::new(Notify::new()),
            queue_notify: Arc::new(Notify::new()),
            offline_clipboard_expiry_ms: std::sync::atomic::AtomicI64::new(
                crate::OfflineClipboardExpiry::DEFAULT_MS,
            ),
            clipboard_expiry: Arc::new(Notify::new()),
            queue_active_peers: Mutex::new(std::collections::HashSet::new()),
            queue_coordinator_ticks: std::sync::atomic::AtomicUsize::new(0),
            data_dir: config.data_dir.clone(),
            downloads_dir: std::sync::RwLock::new(
                config.downloads_dir.clone().unwrap_or_else(|| config.data_dir.join("received")),
            ),
            incoming_targets: Mutex::new(HashMap::new()),
            pending_photo_fetches: Mutex::new(HashMap::new()),
            pending_photo_notify: Arc::new(Notify::new()),
            remembered_staging_roots: Mutex::new(load_remembered_staging_roots(&config.data_dir)),
            unresponsive_staging_roots: Mutex::new(HashMap::new()),
            staging_roots_io_lock: Mutex::new(()),
            prior_downloads_dirs: Mutex::new(Vec::new()),
            transfers: Mutex::new(HashMap::new()),
            cancelled_transfers: Mutex::new(cancelled_transfers),
            runtime: tokio::runtime::Handle::current(),
            away_switch: tokio::sync::Mutex::new(()),
            #[cfg(feature = "test-support")]
            pin_first_path,
            #[cfg(feature = "test-support")]
            holds: Default::default(),
        });

        // Clean local app-data `incoming/` synchronously before accepting
        // sessions. Clean `downloads_dir/.nectarlink-incoming` with a bounded
        // timeout so an offline mapped network drive never stalls `Node::start`,
        // and sweep any other remembered custom staging roots asynchronously.
        let incoming = shared.incoming_dir();
        let _ = tokio::task::spawn_blocking(move || {
            transfer::clean_incoming(&incoming);
        })
        .await;

        let dest_incoming = shared.downloads_dir().join(transfer::INCOMING_STAGING_DIR);
        let dest_for_clean = dest_incoming.clone();
        let dest_clean = tokio::task::spawn_blocking(move || {
            transfer::clean_incoming(&dest_for_clean);
        });
        if tokio::time::timeout(STARTUP_CLEAN_TIMEOUT, dest_clean).await.is_err() {
            tracing::debug!(
                path = %dest_incoming.display(),
                "timed out waiting for downloads_dir staging cleanup; continuing startup"
            );
        }

        let extra_roots: Vec<std::path::PathBuf> =
            lock(&shared.remembered_staging_roots).iter().filter(|r| **r != dest_incoming).cloned().collect();
        for root in extra_roots {
            let shared_bg = shared.clone();
            tokio::spawn(async move {
                let root_for_timeout = root.clone();
                let shared_for_block = shared_bg.clone();
                let handle = tokio::task::spawn_blocking(move || {
                    if root.parent().is_some_and(transfer::missing_mount_point) {
                        return;
                    }
                    transfer::clean_incoming_then(&root, || {
                        // Re-check existence under `staging_lock_for(&root)` so a
                        // concurrent transfer cannot recreate `.nectarlink-incoming`
                        // between sweeping and forgetting it, while never forgetting
                        // an unplugged removable drive.
                        if root.parent().is_some_and(std::path::Path::exists) && !root.exists() {
                            shared_for_block.forget_staging_root(&root);
                        }
                    });
                });
                if tokio::time::timeout(STARTUP_CLEAN_TIMEOUT, handle).await.is_err() {
                    shared_bg.mark_staging_root_unresponsive(root_for_timeout);
                }
            });
        }

        if shared.internet_on() {
            add_internet_lookups(&shared)?;
        }
        if config.lan_discovery {
            shared.lan_wanted.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if config.lan_discovery && !config.usb_only {
            // Right after sign-in the network may not be up yet, and mDNS can't
            // open its sockets: start without it and keep trying (#466).
            if let Err(e) = start_lan_discovery(&shared) {
                tracing::warn!(error = %e, "LAN discovery isn't available yet; trying again");
                retry_lan_discovery(&shared);
            }
        }
        if shared.localsend.enabled() && !config.usb_only {
            shared.localsend.start(&shared);
        }

        let router = Router::builder(endpoint)
            .accept(ALPN_SESSION, SessionProtocol(Arc::downgrade(&shared)))
            .accept(ALPN_PAIR, PairProtocol(Arc::downgrade(&shared)))
            .spawn();

        if let Some(preferred_port) = config.usb_port {
            crate::usb::start_phone_listener(&shared, preferred_port);
        }
        if let Some(adb_addr) = config.adb_server {
            crate::usb::start_adb_watcher(&shared, adb_addr);
        }

        for peer in shared.store.list_peers()? {
            // remember_addrs keeps only LAN addresses while away mode is off.
            // The stored list keeps the rest, for when it's turned on again.
            shared.remember_addrs(&peer.id, &peer.last_addrs);
            shared.start_supervisor(peer.id);
        }
        run_queue_coordinator(Arc::downgrade(&shared), shared.cancel.child_token());
        run_clipboard_expiry(
            Arc::downgrade(&shared),
            shared.clipboard_expiry.clone(),
            shared.cancel.child_token(),
        );
        watch_relay_scope(&shared);
        crate::proximity::start(&shared);
        tracing::info!(device = %id.short(), lan = config.lan_discovery, away = config.away_mode, "node started");
        Ok(Node { shared, router: Arc::new(router) })
    }

    /// Whether remote / mobile data connections outside the local Wi-Fi/LAN are allowed.
    pub fn away_mode(&self) -> bool {
        self.shared.away_mode()
    }

    /// Configured relays, the endpoint's home relays and routes in use by paired devices.
    pub fn relay_snapshot(&self) -> RelaySnapshot {
        let servers = lock(&self.shared.relay_settings).servers();
        let home = self
            .shared
            .endpoint
            .home_relay_status()
            .get()
            .into_iter()
            .map(|relay| HomeRelay {
                url: relay.url().to_string(),
                connected: relay.is_connected(),
                failed: relay.last_error().is_some(),
            })
            .collect();
        let mut routes: Vec<_> = self
            .shared
            .live_sessions()
            .into_iter()
            .filter_map(|session| {
                let url = session.relay_url()?.to_string();
                let device = self
                    .shared
                    .store
                    .get_peer(&session.peer)
                    .ok()
                    .flatten()
                    .map_or_else(|| session.peer.short(), |peer| peer.info.name);
                Some(RelayRoute { device, url })
            })
            .collect();
        routes.sort_by(|a, b| a.device.cmp(&b.device).then_with(|| a.url.cmp(&b.url)));
        RelaySnapshot { servers, home, routes }
    }

    /// Saves a relay change and updates the running endpoint without restarting the node.
    pub fn edit_relay(&self, url: &str, action: RelayEdit) -> std::result::Result<(), RelayEditError> {
        let mut settings = lock(&self.shared.relay_settings);
        let mut next = settings.clone();
        next.edit(url, action)?;
        self.shared.store.save_relay_settings(&next)?;
        *settings = next;
        drop(settings);

        let shared = self.shared.clone();
        self.shared.runtime.spawn(async move {
            let _one_at_a_time = shared.away_switch.lock().await;
            if apply_relays(&shared).await {
                shared.endpoint.network_change().await;
                shared.nudge_reconnect();
            }
        });
        Ok(())
    }

    /// Checks all listed relays on demand, even while Away mode is off.
    pub async fn check_relays(&self) -> Vec<RelayProbe> {
        let servers = lock(&self.shared.relay_settings).servers();
        #[cfg(not(target_os = "linux"))]
        let proxy = None;
        #[cfg(target_os = "linux")]
        let proxy = self.shared.relay_connector.as_ref().map(|route| route.url());
        relays::probe_servers(&self.shared.endpoint, servers, proxy).await
    }

    /// Changes the relay route and retires TCP connections on the old route.
    /// Returns false if the relay connector needs to be enabled on restart.
    #[cfg(target_os = "linux")]
    pub fn set_relay_interface(&self, name: &str) -> Result<bool> {
        crate::direct_network::validate_interface(name)?;
        let Some(connector) = &self.shared.relay_connector else { return Ok(false) };
        connector.select(name);
        let shared = self.shared.clone();
        self.shared.runtime.spawn(async move { shared.endpoint.network_change().await });
        Ok(true)
    }

    /// Tells the core whether this device has Wi-Fi, Ethernet, a VPN or its
    /// own hotspot or tethering (#397).
    /// Without any, and with mobile data off ([`Node::set_away_mode`]), paired
    /// devices aren't dialed until one comes back.
    pub fn set_local_network(&self, available: bool) {
        let was = self.shared.local_network.swap(available, std::sync::atomic::Ordering::Relaxed);
        if was != available {
            tracing::info!(available, "local network");
            if available {
                self.shared.nudge_reconnect();
            }
        }
    }

    /// Where received files go from now on. Transfers already under way keep
    /// the folder they started with.
    pub fn set_downloads_dir(&self, dir: std::path::PathBuf) {
        let prev = {
            let mut guard = self.shared.downloads_dir.write().unwrap_or_else(|e| e.into_inner());
            if *guard == dir {
                return;
            }
            std::mem::replace(&mut *guard, dir.clone())
        };
        {
            let mut priors = lock(&self.shared.prior_downloads_dirs);
            if !priors.contains(&prev) {
                priors.push(prev);
                if priors.len() > 16 {
                    priors.remove(0);
                }
            }
        }
        let dest_incoming = dir.join(transfer::INCOMING_STAGING_DIR);
        if !self.shared.has_active_incoming_transfers() {
            self.shared.runtime.spawn_blocking(move || transfer::clean_incoming(&dest_incoming));
        }
    }

    /// Where received files go now.
    pub fn downloads_dir(&self) -> std::path::PathBuf {
        self.shared.downloads_dir()
    }

    /// Names the IPv4 addresses mDNS runs on (Android): the phone's hotspot
    /// or tethering links and its Wi-Fi or Ethernet while it shares mobile
    /// data, or none to leave it on the interface the OS picks. Call
    /// [`Node::network_changed`] after, so the endpoint's own addresses
    /// follow. Other platforms pick their interfaces themselves and keep the
    /// list unused.
    pub fn set_lan_addresses(&self, addresses: impl IntoIterator<Item = std::net::Ipv4Addr>) {
        let next: std::collections::BTreeSet<std::net::Ipv4Addr> = addresses.into_iter().collect();
        let count = next.len();
        {
            let mut current = self.shared.mdns_addresses.write().unwrap_or_else(|e| e.into_inner());
            if *current == next {
                return;
            }
            *current = next;
        }
        tracing::info!(count, "mDNS addresses");
        #[cfg(target_os = "android")]
        {
            // mDNS only asks which addresses to use when the endpoint's own
            // change, which may already have happened: start it again, which
            // hands it the current ones.
            let _switch = lock(&self.shared.mdns_switch);
            let cadence = lock(&self.shared.lan_discovery).as_ref().map(|(_, c)| *c);
            if let Some(cadence) = cadence {
                let _runtime = self.shared.runtime.enter();
                if let Err(e) = install_mdns_locked(&self.shared, cadence, false) {
                    tracing::warn!(error = %e, "can't move mDNS to the new addresses");
                }
            }
        }
    }

    /// Enables or disables connecting over mobile data / non-LAN paths at runtime.
    pub fn set_away_mode(&self, enabled: bool) {
        let was = self.shared.away_mode.swap(enabled, std::sync::atomic::Ordering::Relaxed);
        if was != enabled {
            let shared = self.shared.clone();
            self.shared.runtime.spawn(async move { apply_internet_services(&shared).await });
            // Dialing may have waited for a local network (#397).
            if enabled {
                self.shared.nudge_reconnect();
            }
        }
        if !enabled {
            for session in self.shared.live_sessions() {
                if !self.shared.is_connection_allowed(&session.conn) {
                    tracing::info!(peer = %session.peer.short(), "closing non-LAN session after disabling away_mode");
                    session.close(CLOSE_NORMAL, b"away mode disabled");
                }
            }
            // Only what's dialled changes (remember_addrs keeps LAN addresses
            // now); the stored list keeps the others for turning it back on.
            if let Ok(peers) = self.shared.store.list_peers() {
                for peer in peers {
                    self.shared.remember_addrs(&peer.id, &peer.last_addrs);
                }
            }
        } else {
            if let Ok(peers) = self.shared.store.list_peers() {
                for peer in peers {
                    self.shared.remember_addrs(&peer.id, &peer.last_addrs);
                }
            }
            self.shared.nudge_reconnect();
        }
        self.shared.refresh_all_capabilities();
    }

    /// Whether only USB connections are allowed.
    pub fn usb_only(&self) -> bool {
        self.shared.usb_only()
    }

    /// Allows only connections through a USB cable, or all the others again.
    /// On, the sessions on any other path close, and mDNS, relays and internet
    /// lookups and LocalSend stop; off, they come back as Away mode, LAN
    /// discovery and the LocalSend setting say.
    pub fn set_usb_only(&self, enabled: bool) {
        let was = self.shared.usb_only.swap(enabled, std::sync::atomic::Ordering::Relaxed);
        if was == enabled {
            return;
        }
        if enabled {
            for session in self.shared.live_sessions() {
                if !self.shared.is_connection_allowed(&session.conn) {
                    tracing::info!(peer = %session.peer.short(), "closing session after turning on USB only");
                    session.close(CLOSE_NORMAL, b"usb only");
                }
            }
            // A LAN-only server and announcer, which the cable doesn't need.
            self.shared.localsend.stop(&self.shared);
        } else if self.shared.localsend.enabled() {
            self.shared.localsend.start(&self.shared);
        }
        let shared = self.shared.clone();
        self.shared.runtime.spawn(async move {
            apply_internet_services(&shared).await;
            if let Ok(peers) = shared.store.list_peers() {
                for peer in peers {
                    shared.remember_addrs(&peer.id, &peer.last_addrs);
                }
            }
            shared.refresh_all_capabilities();
            shared.nudge_reconnect();
        });
    }

    /// Stops all sessions and networking.
    pub async fn shutdown(&self) {
        self.shared.cancel.cancel();
        // No new sessions from here on: a handshake started before is closed, and
        // later ones are refused (`Shared::begin_handshake`, `register_session`).
        // The router still accepts until it shuts down below, and a device that
        // saw its session close dials again at once when something woke it.
        self.shared.close_all_handshakes();
        self.stop_ringing().await;
        crate::elevated_usb::stop_all(&self.shared);
        self.shared.localsend.stop(&self.shared);
        let sessions: Vec<_> = lock(&self.shared.sessions).drain().map(|(_, s)| s).collect();
        for session in sessions {
            session.close(CLOSE_NORMAL, SHUTTING_DOWN);
        }
        #[cfg(feature = "test-support")]
        self.shared.holds.pass("shutdown.sessions_closed").await;
        if let Err(e) = self.router.shutdown().await {
            tracing::warn!(error = %e, "router shutdown failed");
        }
        self.shared.endpoint.close().await;
        #[cfg(target_os = "linux")]
        if let Some(connector) = &self.shared.relay_connector {
            connector.close();
        }
    }

    pub fn device_id(&self) -> DeviceId {
        self.shared.id
    }

    /// Subscribes to node events. Each subscriber gets its own stream.
    pub fn events(&self) -> broadcast::Receiver<NodeEvent> {
        self.shared.events.subscribe()
    }

    /// The latest transfer states, rings and pairing step, as events: for an
    /// app that fell behind [`Node::events`], through [`crate::Resync`].
    pub fn latest_state(&self) -> Vec<NodeEvent> {
        lock(&self.shared.latest).snapshot()
    }

    /// This device's direct addresses (for diagnostics and tests).
    pub async fn direct_addrs(&self) -> Vec<SocketAddr> {
        self.shared.direct_addrs().await
    }

    /// Returns the loopback TCP port the phone-side USB tunnel listener is
    /// bound to, if enabled via [`NodeConfig::usb_port`].
    pub fn usb_port(&self) -> Option<u16> {
        let port = self.shared.usb_listener_port.load(std::sync::atomic::Ordering::Relaxed);
        (port != 0).then_some(port)
    }

    /// Connects a PC-side USB tunnel to a forwarded phone loopback TCP address
    /// (`127.0.0.1:<port>`) and returns the phone's [`DeviceId`]. `nonce` is one
    /// the phone was just given for this PC through adb ([`Node::allow_usb_pairing`]):
    /// without it, adb didn't vouch for the listener, and pairing over this tunnel, from
    /// either side, needs pairing mode.
    pub async fn connect_usb_tunnel(
        &self,
        forwarded_tcp: SocketAddr,
        nonce: Option<&str>,
    ) -> Result<DeviceId> {
        crate::usb::connect_usb_tunnel(&self.shared, forwarded_tcp, nonce).await
    }

    /// Phone: keeps a nonce the PC `pc` sent through adb, for the hello of the tunnel
    /// that PC opens next, and returns this phone's device ID for the PC to check. Pairing
    /// over a tunnel needs no pairing mode only when its hello carries such a nonce, for
    /// the PC that hello names. Each one is good once, for two minutes. `None` when `pc`
    /// isn't a device ID or `nonce` isn't one (32 hex digits).
    ///
    /// The platform calls this only for the shell or root (on Android, a provider that
    /// checks the caller's UID), never for anything an app can ask.
    pub fn allow_usb_pairing(&self, pc: &str, nonce: &str) -> Option<String> {
        let pc: DeviceId = pc.parse().ok()?;
        if pc == self.shared.id {
            return None;
        }
        self.shared.usb_nonces.allow(pc, nonce, std::time::Instant::now()).then(|| self.shared.id.to_string())
    }

    /// Phone: starts (once) the loopback listener the platform pipes each
    /// incoming Bluetooth link into, and returns its port.
    pub fn start_bluetooth_listener(&self) -> Option<u16> {
        crate::bluetooth::start_phone_listener(&self.shared)
    }

    /// PC: runs the session over a Bluetooth link the platform opened to a
    /// paired phone and exposes at `forwarded_tcp` (`127.0.0.1:<port>`).
    /// Returns the phone's ID; ends with an error for an unpaired phone, one
    /// that's already connected, or one on a cable.
    pub async fn connect_bluetooth(&self, forwarded_tcp: SocketAddr) -> Result<DeviceId> {
        crate::bluetooth::connect(&self.shared, forwarded_tcp).await
    }

    /// PC: the paired phones a Bluetooth link would help now, with their
    /// names: offline, reconnecting on, and not on a cable.
    pub fn bluetooth_wanted(&self) -> Vec<(DeviceId, String)> {
        crate::bluetooth::wanted(&self.shared)
    }

    // ---- Pairing ----

    /// Enters pairing mode and returns the link to show as a QR code.
    pub async fn pairing_start_qr(&self) -> Result<PairingUri> {
        pairing::start_host(&self.shared).await
    }

    /// Pairs with the device whose pairing link was scanned.
    pub async fn pairing_join(&self, uri: &str) -> Result<()> {
        let uri = PairingUri::parse(uri)?;
        if uri.id == self.shared.id {
            return Err(Error::Protocol("cannot pair a device with itself".into()));
        }
        pairing::join_qr(&self.shared, &uri).await
    }

    /// Starts nearby pairing with a discovered device. The other device must
    /// be in pairing mode (showing its pairing screen). The 6-digit code
    /// arrives as [`PairingEvent::SasCode`] on both devices.
    pub async fn pairing_start_nearby(&self, peer: DeviceId) -> Result<()> {
        pairing::start_nearby(&self.shared, peer).await
    }

    /// Answers the 6-digit code comparison shown via
    /// [`PairingEvent::SasCode`].
    pub fn pairing_confirm(&self, codes_match: bool) -> Result<()> {
        self.shared.pairing.decide(codes_match)
    }

    /// Leaves pairing mode and abandons any code comparison.
    pub fn pairing_cancel(&self) {
        pairing::cancel(&self.shared);
    }

    /// Whether this device is currently showing a pairing code.
    pub fn is_pairing(&self) -> bool {
        self.shared.pairing.is_hosting()
    }

    /// Adds addresses where a device can be reached. Used for "connect by IP"
    /// when local discovery is blocked (some routers and VPNs filter mDNS).
    pub fn add_known_addrs(&self, peer: DeviceId, addrs: &[SocketAddr]) {
        self.shared.remember_addrs(&peer, addrs);
        self.shared.wake_supervisor(&peer);
    }

    /// Tests only (`test-support`): stops this node the next time it passes
    /// `place`, until the returned hold is released or dropped. The places:
    /// `request.send` (a request has its session and is about to go out on it),
    /// `reply:<type>` (a reply of that type arrived and is about to reach the
    /// request waiting for it), `dial.connected` (a dial's connection is up and
    /// its hello not yet sent), `dial.deferred` (the reconnect loop is about to
    /// wait `DEFER_DIAL` before a dial), `supervisor.session_ended` (the
    /// reconnect loop saw its session end and has done nothing about it yet)
    /// and `shutdown.sessions_closed` ([`Node::shutdown`] closed the sessions
    /// and is about to stop accepting connections).
    #[cfg(feature = "test-support")]
    pub fn hold_at(&self, place: &str) -> crate::test_support::Hold {
        self.shared.holds.hold(place)
    }

    /// Tests only (`test-support`): unpins connections that were kept on their
    /// initial path and advertises this endpoint's bound loopback port as a
    /// fresh direct address so iroh starts a new NAT-traversal round right away
    /// (bypassing iroh's 5 s / 60 s re-holepunch intervals if the initial round
    /// already closed the direct path while pinned).
    #[cfg(feature = "test-support")]
    pub async fn unpin_first_path(&self) {
        if let Some(pinned) = &self.shared.pin_first_path {
            pinned.store(false, std::sync::atomic::Ordering::Relaxed);
            if let Some(port) = self.shared.bound_v4_port() {
                self.shared.endpoint.add_external_addr(SocketAddr::from(([127, 0, 0, 1], port))).await;
            }
            self.shared.endpoint.network_change().await;
        }
    }

    /// Tells the core the network may have changed (Wi-Fi switched, resumed
    /// from sleep). Paths are re-checked and offline devices are dialed right
    /// away instead of after their backoff. Harmless when nothing changed.
    pub async fn network_changed(&self) {
        self.shared.forget_own_networks();
        let networks = self.shared.own_networks();
        let seen = lock(&self.shared.networks_seen).replace(networks.clone());
        // An interface that only came up (the PC's own hotspot, a VPN) leaves
        // every working path as it was. Pinging each session with a 2 s
        // deadline then only risked closing healthy links, such as the phone
        // whose Wi-Fi the PC is on when the PC's own hotspot comes up (#1418).
        let check_sessions = !only_added(seen.as_deref(), &networks);
        if !check_sessions {
            tracing::info!(
                "the network change only added addresses; sessions kept without a reachability check"
            );
        }
        // A new network (a PC back from hibernate) may need mDNS again.
        lock(&self.shared.mdns_retried).clear();
        self.shared.endpoint.network_change().await;
        // A network that just came up may be what mDNS was waiting for (#466).
        if self.shared.lan_wanted.load(std::sync::atomic::Ordering::Relaxed)
            && !self.shared.usb_only()
            && lock(&self.shared.lan_discovery).is_none()
        {
            match start_lan_discovery(&self.shared) {
                Ok(()) => tracing::info!("LAN discovery started after a network change"),
                Err(e) => tracing::debug!(error = %e, "LAN discovery still isn't available"),
            }
        }
        for session in self.shared.live_sessions() {
            let shared = self.shared.clone();
            tokio::spawn(async move {
                crate::session::probe_after_network_change(&shared, &session, check_sessions).await;
            });
        }
        self.shared.nudge_reconnect();
    }

    /// Wakes the PC-side ADB watcher so newly plugged-in or newly started USB
    /// debugging sessions are probed immediately.
    pub fn poke_usb(&self) {
        self.shared.usb_poke.notify_one();
    }

    /// What a "refresh" button does: reconnects to devices that aren't
    /// connected, and brings connected ones back in sync both ways (their
    /// notifications and media here, this device's there).
    pub async fn refresh(&self) {
        self.shared.usb_poke.notify_one();
        self.shared.retry_usb_auto_pair();
        self.network_changed().await;
        self.shared.refresh_all_capabilities();
        self.shared.localsend.refresh(&self.shared);
        let local_device = self.shared.local.read().unwrap_or_else(|e| e.into_inner()).device.clone();
        let hello_env = Envelope::new(
            types::HELLO_UPDATE,
            &HelloUpdate { device: Some(local_device), ..Default::default() },
        )
        .ok();
        for session in self.shared.live_sessions() {
            if let Some(ref env) = hello_env {
                let _ = session.send(env.clone()).await;
            }
            let _ = session.send(Envelope::empty(types::NOTIFY_SYNC)).await;
            let _ = session.send(Envelope::empty(types::MEDIA_SYNC)).await;
            self.shared.send_notification_snapshot(&session).await;
            self.shared.send_media_state(&session).await;
            self.shared.send_toggles_state(&session).await;
            crate::actions::send_wake_info(&self.shared, &session).await;
            crate::actions::send_active_tasks(&self.shared, &session).await;
            self.shared.send_deck(&session).await;
        }
    }

    /// Devices discovered on the local network that aren't paired yet.
    /// Asks the LAN who's there often while a list of nearby devices is on
    /// screen (pairing), and rarely otherwise, which keeps phones asleep.
    /// No-op without LAN discovery.
    pub fn set_discovery_fast(&self, fast: bool) {
        self.shared.discovery_fast.store(fast, std::sync::atomic::Ordering::Relaxed);
        self.shared.relay_scope.notify_one();
        if let Err(e) = apply_mdns_cadence(&self.shared, fast) {
            tracing::warn!(error = %e, fast, "can't change how often mDNS asks");
        }
        self.shared.announce_name_on_lan();
    }

    /// Tells the core whether the device screen is interactive (on).
    ///
    /// When `false` (Android screen off), LAN discovery stays alive so incoming
    /// peer queries are still answered immediately and lookups remain intact,
    /// while periodic mDNS announcements/queries slow from [`MDNS_SLOW`] to
    /// [`MDNS_SCREEN_OFF`]. Turning the screen back on restores [`MDNS_SLOW`]
    /// right away.
    pub fn set_screen_interactive(&self, interactive: bool) {
        let was = self.shared.screen_interactive.swap(interactive, std::sync::atomic::Ordering::Relaxed);
        if let Err(e) = apply_mdns_cadence(&self.shared, false) {
            tracing::warn!(error = %e, interactive, "can't change mDNS screen-off cadence");
        }
        if was != interactive {
            self.shared.localsend.on_screen_interactive_changed(interactive);
        }
    }

    /// Whether the device screen is currently reported as interactive.
    pub fn screen_interactive(&self) -> bool {
        self.shared.screen_interactive.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn discovered_devices(&self) -> Vec<DiscoveredDevice> {
        lock(&self.shared.discovered).values().cloned().collect()
    }

    // ---- Paired devices ----

    pub fn paired_devices(&self) -> Result<Vec<PairedDevice>> {
        Ok(self
            .shared
            .store
            .list_peers()?
            .into_iter()
            .map(|p| PairedDevice {
                link: self.shared.link(&p.id, p.last_seen),
                can_wake: p.wake_info.as_ref().is_some_and(|w| !w.macs.is_empty()),
                reconnect: self.shared.reconnects(&p.id),
                id: p.id,
                info: p.info,
                paired_at: p.paired_at,
            })
            .collect())
    }

    /// Unpairs a device, telling it if it's connected.
    pub async fn unpair(&self, peer: DeviceId) -> Result<()> {
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        if let Some(session) = self.shared.session(&peer) {
            let _ = session.send(Envelope::empty(types::PAIR_REVOKE)).await;
            // Let the revoke reach the peer before the connection closes.
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        self.shared.forget_peer(&peer).await
    }

    /// Asks a paired device for its part of a problem report
    /// (docs/protocol/diag.md). With `log`, its user is asked to share the
    /// recent activity log too, which comes later as a `NodeEvent::DiagLog`.
    pub async fn diag_ask(
        &self,
        peer: DeviceId,
        log: bool,
        just_now: bool,
    ) -> Result<crate::diag_ask::PeerPart> {
        let session = self.connected(&peer)?;
        crate::diag_ask::ask(&self.shared, &session, log, just_now).await
    }

    /// This device's user answered `peer`'s request for the log.
    pub async fn diag_log_answer(&self, peer: DeviceId, share: bool) -> Result<()> {
        crate::diag_ask::answer_log(&self.shared, peer, share).await
    }

    /// Whether `peer` is still waiting for this device's user to answer its
    /// request for the log.
    pub fn diag_log_waiting(&self, peer: &DeviceId) -> bool {
        crate::diag_ask::is_waiting(&self.shared, peer)
    }

    /// Asks a device to start or stop ringing.
    pub async fn ring(&self, peer: DeviceId, on: bool) -> Result<()> {
        let session = self.connected(&peer)?;
        let _command = session.ring_command.lock().await;
        let token =
            if on { Some(self.shared.start_remote_ring(peer)) } else { self.shared.remote_ring_token(peer) };
        let reply = self.request(peer, Envelope::new(types::DEVICE_RING, &Ring { on, token })?).await;
        let result = reply.and_then(|reply| Ok(reply.expect(types::OK)?));
        if !on || result.is_err() {
            self.shared.clear_remote_ring(peer, token);
        }
        result
    }

    /// Stops the local alarm and informs the device that started it.
    pub async fn stop_ringing(&self) {
        self.shared.stop_local_ring_if(|_| true).await;
    }

    /// Sends a request to a connected device. If the connection is replaced
    /// mid-request (e.g. a duplicate connection was resolved), retries once
    /// on the new one, so requests must be idempotent.
    async fn request(&self, peer: DeviceId, env: Envelope) -> Result<Envelope> {
        let first = self.connected(&peer)?;
        #[cfg(feature = "test-support")]
        self.shared.holds.pass("request.send").await;
        match first.request_tracked(env.clone(), REQUEST_TIMEOUT).await {
            // The connection was replaced before the request went out: send it
            // on the new one. Once it went out it may have run (a reply to a
            // chat, a notification's action), so it isn't sent twice.
            (Err(Error::Offline), false) => match self.shared.session(&peer) {
                Some(next) if !Arc::ptr_eq(&next, &first) => next.request(env, REQUEST_TIMEOUT).await,
                _ => Err(Error::Offline),
            },
            (other, _) => other,
        }
    }

    /// Which session `peer` is connected through, as a number that changes
    /// with every new session; `None` while it's offline. A `LinkChanged`
    /// that keeps the path can still be a new connection: when the peer's
    /// app restarts and dials again, the new session replaces the old one
    /// and no "offline" goes out between them. Comparing this tells the two
    /// apart from a new round-trip time on the same session.
    pub fn session_epoch(&self, peer: &DeviceId) -> Option<u64> {
        self.shared.session(peer).map(|s| s.epoch)
    }

    /// How many heartbeat pings this device sent `peer` on the current
    /// session (tests: a quiet healthy link sends none after the first).
    #[doc(hidden)]
    pub fn heartbeat_pings(&self, peer: &DeviceId) -> u64 {
        self.connected(peer).map_or(0, |s| s.heartbeat_pings.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// What the current session with `peer` carried on its control stream
    /// since it started, by message type, busiest first (empty when not
    /// connected). Types and counts only.
    pub fn link_traffic(&self, peer: &DeviceId) -> Vec<crate::LinkTraffic> {
        self.shared.session(peer).map(|s| s.traffic.totals()).unwrap_or_default()
    }

    fn connected(&self, peer: &DeviceId) -> Result<Arc<Session>> {
        if !self.shared.store.is_paired(peer)? {
            return Err(Error::NotPaired);
        }
        self.shared.session(peer).ok_or(Error::Offline)
    }

    /// Like [`connected`](Self::connected), but waits up to [`STREAM_RECONNECT_WAIT`]
    /// for a connection that just dropped or was replaced to come back.
    ///
    /// Woken when a session starts or ends (`queue_notify`), not by polling.
    async fn connected_soon(&self, peer: &DeviceId) -> Result<Arc<Session>> {
        let deadline = tokio::time::Instant::now() + STREAM_RECONNECT_WAIT;
        let found = wait_until_notified(&self.shared.queue_notify, deadline, &self.shared.cancel, || {
            match self.connected(peer) {
                Err(Error::Offline) => None,
                other => Some(other),
            }
        })
        .await;
        found.unwrap_or(Err(Error::Offline))
    }

    // ---- Capabilities ----

    /// What works with a paired device, and how to unlock what doesn't.
    /// Changes arrive as [`NodeEvent::Capabilities`]. Before the device has
    /// connected once, its capabilities are unknown and most features show
    /// as locked.
    pub fn capabilities(&self, peer: DeviceId) -> Result<CapabilityMatrix> {
        self.shared.capability_matrix(&peer)
    }

    /// Measures the connection to a connected paired device on the path it
    /// uses now (#726): about a second of pings for the round trip, then a
    /// couple of seconds each way for throughput, capped in bytes. Throughput
    /// is left out over Bluetooth, with a device too old to answer, and
    /// through a relay unless `over_relay` (one side may be on mobile data).
    pub async fn link_test(&self, peer: DeviceId, over_relay: bool) -> Result<crate::LinkTest> {
        crate::link_test::run(&self.shared, peer, over_relay).await
    }

    /// What a paired device allows this one, for a Permissions screen:
    /// its power level, the Android permissions its features use and
    /// whether it has them (read from what it announces), the toggles it has
    /// on for this device (`None` before 0.1.7 or before it first said), and
    /// whether it takes [`Node::ask_peer`].
    pub fn peer_permissions(&self, peer: DeviceId) -> Result<PeerPermissions> {
        let record = self.shared.store.get_peer(&peer)?.ok_or(Error::NotPaired)?;
        let can_ask = record.caps.contains(PermAsk::CAP);
        Ok(PeerPermissions {
            power: record.power.effective(),
            permissions: features::phone_permissions(&record.caps),
            allows: lock(&self.shared.peer_allows).get(&peer).cloned(),
            can_ask,
        })
    }

    /// Asks a paired device to show where its user allows `what`
    /// (`perm.ask`, docs/protocol/v0.md §7.5): `"power"`,
    /// `"permission:<id>"` or `"allow:<toggle>"`. The device has to be
    /// connected and offer `perm.ask`.
    pub async fn ask_peer(&self, peer: DeviceId, what: &str) -> Result<()> {
        let ask = PermAsk { what: what.to_owned() };
        if !ask.is_valid() {
            return Err(Error::Protocol(format!("not something to ask for: {what:?}")));
        }
        if !self.shared.offers(&peer, PermAsk::CAP)? {
            return Err(Error::Unsupported);
        }
        let session = self.shared.session(&peer).ok_or(Error::Offline)?;
        session.send(Envelope::new(types::PERM_ASK, &ask)?).await
    }

    /// The per-device toggles (see [`features::DEVICE_TOGGLES`]) with their
    /// current values.
    pub fn device_toggles(&self, peer: DeviceId) -> Result<Vec<(&'static str, bool)>> {
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        let set = self.shared.store.toggles(&peer)?;
        Ok(features::DEVICE_TOGGLES
            .iter()
            .map(|(name, default)| (*name, set.get(*name).copied().unwrap_or(*default)))
            .collect())
    }

    /// Turns reconnecting to a paired device by itself off or back on.
    ///
    /// Off ("Stop reconnecting"): this device disconnects from it if
    /// connected, stops dialing it, and refuses its connections, until it's
    /// turned back on. It stays paired, and the setting is kept across
    /// restarts. On ("Reconnect"): it dials the device right away.
    pub fn set_reconnect(&self, peer: DeviceId, on: bool) -> Result<()> {
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        if self.shared.reconnects(&peer) == on {
            return Ok(());
        }
        self.shared.store.set_toggle(&peer, RECONNECT_TOGGLE, on)?;
        tracing::info!(peer = %peer.short(), on, "reconnecting");
        if on {
            lock(&self.shared.dial_failures).remove(&peer);
            self.shared.wake_supervisor_for_reconnect_on(&peer);
        } else {
            self.shared.forget_reconnect_on(&peer);
            self.shared.close_handshakes(&peer);
            if let Some(session) = self.shared.session(&peer) {
                session.close(CLOSE_NORMAL, RECONNECT_OFF);
            }
        }
        self.shared.emit(NodeEvent::ReconnectChanged { device: peer, on });
        self.shared.relay_scope.notify_one();
        Ok(())
    }

    /// Allows or disallows something for one device, e.g. `"clipboard"`.
    pub fn set_device_toggle(&self, peer: DeviceId, toggle: &str, enabled: bool) -> Result<()> {
        if features::toggle_default(toggle).is_none() {
            return Err(Error::Unsupported);
        }
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        let linux_cleanup = (toggle == crate::unlock::TOGGLE && !enabled)
            .then(|| self.shared.linux_unlock_activity.begin_cleanup(peer));
        self.shared.store.set_toggle(&peer, toggle, enabled)?;
        if toggle == crate::unlock::TOGGLE && enabled {
            // On again: a forget still owed from turning it off would only drop
            // keys made from now on.
            self.shared.store.clear_unlock_forget_pending(&peer)?;
        }
        self.shared.refresh_capabilities(&peer);
        if let Some(session) = self.shared.session(&peer) {
            let shared = self.shared.clone();
            self.shared.runtime.spawn(async move { shared.send_allows(&session).await });
        }
        if toggle == notifications::TOGGLE {
            self.notifications_toggled(peer, enabled);
        }
        if toggle == crate::media::TOGGLE {
            self.shared.media_toggled(peer, enabled);
        }
        if toggle == crate::toggles::TOGGLE {
            self.shared.toggles_toggled(peer, enabled);
        }
        if toggle == crate::wallpaper::TOGGLE {
            self.shared.wallpaper_toggled(peer);
        }
        if (toggle == crate::actions::POWER_TOGGLE || toggle == crate::deck::INPUT_TOGGLE)
            && let Some(session) = self.shared.session(&peer)
        {
            let shared = self.shared.clone();
            let is_power = toggle == crate::actions::POWER_TOGGLE;
            self.shared.runtime.spawn(async move {
                if is_power {
                    crate::actions::send_wake_info(&shared, &session).await;
                }
                shared.send_deck(&session).await;
            });
        }
        if let Some(linux_cleanup) = linux_cleanup {
            // Off on either side ends it: this side drops what it kept (the
            // sealed password on a PC, the keys on a phone), and tells the other.
            // The sealed passwords and what's owed are dealt with here, before
            // anything runs in the background, so turning it straight back on
            // (which drops what's owed) or quitting can't lose or outlive it.
            crate::unlock::record_forget(&self.shared, &peer, crate::unlock::FORGET_UNLOCK, None)?;
            if self.shared.we_offer(crate::linux_unlock::PC) {
                crate::unlock::record_forget(&self.shared, &peer, crate::unlock::FORGET_LINUX, None)?;
            }
            let shared = self.shared.clone();
            self.shared.runtime.spawn(async move {
                let (platform, still) = (shared.platform.clone(), shared.clone());
                let cleanup = linux_cleanup.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let _cleanup = cleanup;
                    // Turned back on meanwhile: any key there now is a new one.
                    if !still.toggle_on(&peer, crate::unlock::TOGGLE) {
                        platform.unlock_forget(&peer, None);
                        platform.linux_unlock_forget(&peer, None);
                    }
                })
                .await;
                let _ = crate::unlock::deliver_now(&shared, &peer).await;
                drop(linux_cleanup);
            });
        }
        if toggle == crate::storage::TOGGLE {
            if crate::storage::serves_phone_storage(&self.shared) {
                let mut st = self.shared.storage.lock().unwrap_or_else(|e| e.into_inner());
                if enabled {
                    st.clear_prompted(&peer);
                } else {
                    st.remove_peer(&peer);
                }
            } else if !enabled {
                for ctrl in lock(&self.shared.transfers).values() {
                    if ctrl.local_only && ctrl.peer == peer {
                        ctrl.cancel.cancel();
                    }
                }
            }
        }
        if toggle == crate::storage::REMOTE_FILES_TOGGLE && !enabled {
            self.shared.storage.lock().unwrap_or_else(|e| e.into_inner()).remove_remote_peer(&peer);
            if self.shared.session(&peer).is_some_and(|s| s.path() == crate::ConnectionPath::Relay) {
                for ctrl in lock(&self.shared.transfers).values() {
                    if ctrl.local_only && ctrl.peer == peer {
                        ctrl.cancel.cancel();
                    }
                }
            }
        }
        // The app stops a webcam view that's on (it knows which share is the webcam).
        if toggle == crate::mirror::PC_CAMERA_TOGGLE && !enabled {
            lock(&self.shared.pc_camera_sessions).remove(&peer);
        }
        if (toggle == crate::mirror::TOGGLE || toggle == crate::mirror::PC_MIRROR_TOGGLE) && !enabled {
            if toggle == crate::mirror::PC_MIRROR_TOGGLE {
                lock(&self.shared.pc_mirror_sessions).remove(&peer);
            }
            let mut sessions_to_stop = self.shared.stop_showing_all(&peer);
            for s in self.shared.take_outgoing_mirror_sessions(&peer) {
                if !sessions_to_stop.contains(&s) {
                    sessions_to_stop.push(s);
                }
            }
            if !sessions_to_stop.contains(&crate::MIRROR_SCREEN) {
                sessions_to_stop.push(crate::MIRROR_SCREEN);
            }
            // The screen's permission doesn't reach the webcam: a phone viewing
            // it keeps viewing (`pc_camera` stops that).
            if toggle == crate::mirror::PC_MIRROR_TOGGLE && lock(&self.shared.pc_camera_views).contains(&peer)
            {
                sessions_to_stop.retain(|s| *s != crate::MIRROR_SCREEN);
                self.shared.record_outgoing_mirror_session(peer, crate::MIRROR_SCREEN);
            }
            let platform = self.shared.platform.clone();
            let local_sessions = sessions_to_stop.clone();
            drop(self.shared.runtime.spawn_blocking(move || {
                for s in local_sessions {
                    platform.mirror_stop_requested(&peer, s);
                }
            }));
            if let Some(session) = self.shared.session(&peer) {
                self.shared.runtime.spawn(async move {
                    for s in sessions_to_stop {
                        let _ = crate::mirror::stop(&session, s, None).await;
                    }
                });
            }
        }
        // Calls or their sound turned off: a call sounding on the other device comes back.
        if (toggle == crate::call_audio::TOGGLE || toggle == crate::calls::TOGGLE) && !enabled {
            self.shared.stop_call_audio(&peer);
            self.shared.stop_call_audio_test(&peer);
            let platform = self.shared.platform.clone();
            drop(self.shared.runtime.spawn_blocking(move || platform.call_audio_stop_requested(&peer)));
            if let Some(session) = self.shared.session(&peer) {
                self.shared.runtime.spawn(async move {
                    let _ = crate::call_audio::stop(&session).await;
                });
            }
        }
        if toggle == crate::mic::TOGGLE && !enabled {
            self.shared.stop_mic(&peer);
            let platform = self.shared.platform.clone();
            drop(self.shared.runtime.spawn_blocking(move || platform.mic_stop_requested(&peer)));
            if let Some(session) = self.shared.session(&peer) {
                self.shared.runtime.spawn(async move {
                    let _ = crate::mic::stop(&session).await;
                });
            }
        }
        if toggle == crate::webcam::TOGGLE && !enabled {
            self.shared.stop_webcam(&peer);
            let platform = self.shared.platform.clone();
            drop(self.shared.runtime.spawn_blocking(move || platform.webcam_stop_requested(&peer)));
            if let Some(session) = self.shared.session(&peer) {
                self.shared.runtime.spawn(async move {
                    let _ = crate::webcam::stop(&session).await;
                });
            }
        }
        Ok(())
    }

    /// Grants or revokes one-time reverse-mirror consent (`pc_mirror`) for `peer`
    /// for the duration of its current session without persisting a toggle change.
    pub fn set_pc_mirror_session_allowed(&self, peer: DeviceId, allowed: bool) {
        let mut set = lock(&self.shared.pc_mirror_sessions);
        if allowed {
            set.insert(peer);
        } else {
            set.remove(&peer);
        }
    }

    /// Lets `peer` view this PC's webcam until it disconnects ("Allow once").
    pub fn set_pc_camera_session_allowed(&self, peer: DeviceId, allowed: bool) {
        let mut set = lock(&self.shared.pc_camera_sessions);
        if allowed {
            set.insert(peer);
        } else {
            set.remove(&peer);
        }
    }

    /// Says whether `peer` views this PC's webcam (`camera`) or its screen,
    /// for a view this PC started itself (its Allow on the consent prompt):
    /// the phone's stop then ends that view's own one-time allow.
    pub fn set_pc_camera_view(&self, peer: DeviceId, camera: bool) {
        let mut views = lock(&self.shared.pc_camera_views);
        if camera {
            views.insert(peer);
        } else {
            views.remove(&peer);
        }
    }

    /// Brings both sides in line after the user allowed or stopped
    /// notifications for a device.
    fn notifications_toggled(&self, peer: DeviceId, enabled: bool) {
        let shared = &self.shared;
        if shared.notifications.is_active() {
            // This phone: send the PC everything, or clear it.
            if let Some(session) = shared.session(&peer) {
                let task = shared.clone();
                shared.runtime.spawn(async move { task.send_notification_snapshot(&session).await });
            }
        } else if enabled {
            // This PC: ask the phone for what it shows now.
            if let Some(session) = shared.session(&peer) {
                shared.runtime.spawn(async move {
                    let _ = session.send(Envelope::empty(types::NOTIFY_SYNC)).await;
                });
            }
        } else {
            shared.emit(NodeEvent::NotificationsReset { device: peer, items: Vec::new() });
        }
    }

    // ---- Files (docs/protocol/files.md) ----

    /// Sends files to a paired device; returns the transfer's ID. Progress
    /// and the outcome arrive as [`NodeEvent::Transfer`]; the transfer
    /// waits for the device to connect and resumes after interruptions.
    pub async fn send_files(&self, peer: DeviceId, files: Vec<transfer::OutgoingFile>) -> Result<String> {
        transfer::send(&self.shared, peer, files).await
    }

    /// Hands off a document to a paired device and asks the receiver to open it
    /// with the default application once it arrives (`docs/protocol/files.md`).
    pub async fn send_handoff_files(
        &self,
        peer: DeviceId,
        files: Vec<transfer::OutgoingFile>,
    ) -> Result<String> {
        transfer::send_handoff(&self.shared, peer, files).await
    }

    /// Sends files to a paired device and asks it to show its share chooser
    /// once they arrive. Receivers without a chooser still save the files.
    pub async fn send_share_files(
        &self,
        peer: DeviceId,
        files: Vec<transfer::OutgoingFile>,
    ) -> Result<String> {
        transfer::send_share(&self.shared, peer, files).await
    }

    /// Sends a voice recording and its markers to a paired PC; returns the
    /// transfer's ID. Progress and the outcome arrive as
    /// [`NodeEvent::Transfer`]; the transfer waits for the PC to connect and
    /// resumes after interruptions.
    pub async fn send_recording(
        &self,
        peer: DeviceId,
        file: transfer::OutgoingFile,
        markers: Vec<transfer::RecordingMarker>,
    ) -> Result<String> {
        transfer::send_recording(&self.shared, peer, file, markers).await
    }

    /// Accepts an incoming transfer waiting for user confirmation (LocalSend).
    pub fn accept_transfer(&self, id: &str) {
        self.shared.localsend.resolve_transfer_approval(id, true);
    }

    /// Pauses an active transfer in either direction, preserving partial files
    /// on the receiver so it can be resumed later. Unknown IDs are ignored.
    pub fn pause_transfer(&self, id: &str) {
        if let Some(ctrl) = lock(&self.shared.transfers).get(id) {
            let _ = ctrl.paused.send(true);
        }
    }

    /// Resumes a manually paused transfer in either direction. Unknown IDs are ignored.
    pub fn resume_transfer(&self, id: &str) {
        let target = {
            let mut map = lock(&self.shared.transfers);
            if let Some(ctrl) = map.get_mut(id) {
                if ctrl.peer != DeviceId([0; 32])
                    && lock(&self.shared.cancelled_transfers).contains(&(ctrl.peer, id.to_owned()))
                {
                    return;
                }
                let _ = ctrl.paused.send(false);
                // An incoming one keeps what it showed until the sender
                // offers it again (that replaces the record): if the sender
                // no longer has it, Cancel still ends the row (#1055).
                if ctrl.direction == transfer::Direction::Outgoing {
                    ctrl.paused_transfer = None;
                }
                (!ctrl.local_only).then_some((ctrl.peer, ctrl.direction))
            } else {
                None
            }
        };
        if let Some((peer, transfer::Direction::Incoming)) = target
            && peer != DeviceId([0; 32])
            && let Some(session) = self.shared.session(&peer)
            && let Ok(env) = Envelope::new(
                types::FILES_RESUME,
                &nectarlink_protocol::messages::FilesControl { id: id.to_owned() },
            )
        {
            self.shared.runtime.spawn(async move {
                let _ = session.send(env).await;
            });
        }
    }

    /// Cancels a transfer in either direction (or declines a pending incoming
    /// LocalSend transfer). Unknown IDs are ignored.
    pub fn cancel_transfer(&self, id: &str) {
        let _ = self.shared.cancel_queue_or_transfer(id);
    }

    // ---- Persistent outgoing send queue ----

    /// Lists items in the persistent outgoing send queue (ordered by `seq ASC`),
    /// optionally filtered to a single paired `peer`.
    pub fn send_queue(&self, peer: Option<DeviceId>) -> Result<Vec<crate::QueueItem>> {
        self.shared.store.list_send_queue(peer.as_ref())
    }

    /// Returns the ID of the most recently queued active (`Waiting` or `Sending`)
    /// item for `peer`, if any.
    pub fn latest_queued_id_for_peer(&self, peer: DeviceId) -> Option<String> {
        self.shared
            .store
            .list_send_queue(Some(&peer))
            .ok()?
            .into_iter()
            .rev()
            .find(|i| matches!(i.status, crate::QueueStatus::Waiting | crate::QueueStatus::Sending))
            .map(|i| i.id)
    }

    /// Cancels and removes a single item from the outgoing send queue (and cancels
    /// its active file transfer and cleans up staged files if applicable).
    pub fn cancel_queue_item(&self, id: &str) -> Result<bool> {
        self.shared.cancel_queue_or_transfer(id)
    }

    /// Cancels all active (`Waiting` or `Sending`) items in the outgoing send queue
    /// (optionally filtered to `peer`) and returns the number of items cancelled.
    pub fn cancel_all_queue_items(&self, peer: Option<DeviceId>) -> Result<u32> {
        let items = self.shared.store.list_send_queue(peer.as_ref())?;
        let mut count: u32 = 0;
        for item in items {
            if matches!(item.status, crate::QueueStatus::Waiting | crate::QueueStatus::Sending)
                && self.shared.cancel_queue_or_transfer(&item.id).unwrap_or(false)
            {
                count = count.saturating_add(1);
            }
        }
        Ok(count)
    }

    /// Resets a failed or expired queue item back to `Waiting` so it retries immediately.
    pub fn retry_queue_item(&self, id: &str) -> Result<bool> {
        let retried = self.shared.store.retry_queue_item(id, crate::now_unix_ms())?;
        if retried {
            self.shared.emit(NodeEvent::QueueChanged);
            self.shared.queue_notify.notify_waiters();
        }
        Ok(retried)
    }

    /// Resets all failed or expired queue items (optionally filtered to `peer`)
    /// back to `Waiting` and returns the number of items reset.
    pub fn retry_all_failed_queue_items(&self, peer: Option<DeviceId>) -> Result<u32> {
        let count = self.shared.store.retry_all_failed_queue_items(peer.as_ref(), crate::now_unix_ms())?;
        if count > 0 {
            self.shared.emit(NodeEvent::QueueChanged);
            self.shared.queue_notify.notify_waiters();
        }
        Ok(count)
    }

    /// Removes all failed and expired items from the outgoing send queue
    /// (optionally filtered to `peer`), cleans up their staged files, and returns
    /// the number of items removed.
    pub fn clear_finished_queue_items(&self, peer: Option<DeviceId>) -> Result<u32> {
        let removed = self.shared.store.clear_finished_queue_items(peer.as_ref())?;
        for (id, _) in &removed {
            transfer::cleanup_staging_id(&self.shared, id);
        }
        let count = u32::try_from(removed.len()).unwrap_or(u32::MAX);
        if count > 0 {
            self.shared.emit(NodeEvent::QueueChanged);
        }
        Ok(count)
    }

    /// Alias for [`Node::clear_finished_queue_items`].
    pub fn clear_finished_queue(&self, peer: Option<DeviceId>) -> Result<u32> {
        self.clear_finished_queue_items(peer)
    }

    /// Sets how long clipboard items keep trying to send to offline devices (#1300)
    /// and updates or drops any already-waiting clipboard items immediately.
    pub fn set_offline_clipboard_expiry(&self, policy: crate::OfflineClipboardExpiry) -> Result<usize> {
        self.shared
            .offline_clipboard_expiry_ms
            .store(policy.to_atomic(), std::sync::atomic::Ordering::Relaxed);
        let changed = self.shared.store.apply_clipboard_queue_expiry(policy, crate::now_unix_ms())?;
        if changed > 0 {
            self.shared.emit(NodeEvent::QueueChanged);
        }
        self.shared.queue_notify.notify_waiters();
        Ok(changed)
    }

    /// Marks any `Waiting` queue items whose TTL has elapsed as `Expired` and
    /// returns the number of items expired.
    pub fn expire_stale_queue_items(&self) -> Result<u32> {
        let expired = self.shared.store.expire_stale_queue_items(crate::now_unix_ms())?;
        let count = u32::try_from(expired).unwrap_or(u32::MAX);
        if count > 0 {
            self.shared.emit(NodeEvent::QueueChanged);
        }
        Ok(count)
    }

    /// Returns the number of wake-up ticks executed by the background send-queue coordinator.
    #[doc(hidden)]
    pub fn queue_coordinator_ticks(&self) -> usize {
        self.shared.queue_coordinator_ticks.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Sets `attempts` and `next_retry_ms` on a waiting queue item and wakes the queue coordinator.
    #[doc(hidden)]
    pub fn debug_set_queue_retry_ms(&self, id: &str, attempts: u32, next_retry_ms: i64) -> Result<bool> {
        let updated =
            self.shared.store.mark_queue_retry_or_wait(id, attempts, next_retry_ms, Some("test retry"))?;
        self.shared.queue_notify.notify_waiters();
        Ok(updated)
    }

    // ---- LocalSend compatibility (docs/protocol/v0.md) ----

    /// Whether LocalSend v2.1 compatibility is enabled on this device.
    pub fn localsend_enabled(&self) -> bool {
        self.shared.localsend.enabled()
    }

    /// Turns LocalSend v2.1 compatibility on or off (persisted encrypted on disk).
    pub fn set_localsend_enabled(&self, enabled: bool) -> Result<()> {
        self.shared.localsend.set_enabled(&self.shared, enabled)?;
        if self.shared.usb_only() {
            // Remembered for when the other paths are back.
            self.shared.localsend.stop(&self.shared);
        }
        Ok(())
    }

    /// Whether this device's LocalSend HTTP/HTTPS server is actively bound and
    /// able to receive incoming files (false when turned off, or when TCP port
    /// 53317 is already owned by a standalone LocalSend process, or by NectarLink
    /// in another Android profile, on the same device: that one receives).
    pub fn localsend_receiving(&self) -> bool {
        self.shared.localsend.receiving()
    }

    /// Tests only (the `test-support` feature): the TCP port the LocalSend
    /// server actually bound to (useful with `localsend_ephemeral_port`).
    #[cfg(feature = "test-support")]
    pub fn localsend_bound_port(&self) -> u16 {
        self.shared.localsend.bound_port()
    }

    /// Returns the LocalSend peers currently discovered on the local network.
    /// LocalSend devices nearby, apart from paired devices that also answer
    /// LocalSend (a NectarLink phone does): those are reached as themselves.
    pub fn localsend_peers(&self) -> Vec<crate::LocalSendPeer> {
        let paired =
            lock(&self.shared.paired_localsend).values().cloned().collect::<std::collections::HashSet<_>>();
        let mut peers = self.shared.localsend.peers();
        peers.retain(|p| !paired.contains(&p.fingerprint.to_ascii_lowercase()));
        peers
    }

    /// Broadcasts a fresh LocalSend UDP multicast announcement and probes local ports.
    pub fn refresh_localsend(&self) {
        self.shared.localsend.refresh(&self.shared);
    }

    /// Probes `host:port` via the LocalSend v2.1 HTTP/HTTPS API and adds the peer if found.
    pub async fn probe_localsend_peer(&self, host: &str, port: u16) -> Result<crate::LocalSendPeer> {
        crate::localsend::probe_peer(&self.shared, host, port).await
    }

    // ---- Clipboard (docs/protocol/clipboard.md) ----

    /// Puts text on a paired device's clipboard. Fails with
    /// [`Error::Denied`] when the user turned the clipboard off for that
    /// device (here or there), and [`Error::TooLarge`] beyond
    /// [`crate::CLIP_MAX_BYTES`].
    pub async fn send_clipboard(&self, peer: DeviceId, text: String) -> Result<()> {
        self.send_clipboard_rich(peer, text, None, None).await
    }

    /// Puts text (and optional HTML and RTF rich text) on a paired device's
    /// clipboard. Rich-text fields that would push the payload beyond
    /// [`crate::CLIP_MAX_BYTES`] are dropped so the plain text still arrives.
    pub async fn send_clipboard_rich(
        &self,
        peer: DeviceId,
        text: String,
        html: Option<String>,
        rtf: Option<String>,
    ) -> Result<()> {
        self.send_clipboard_rich_with_history(peer, text, html, rtf, false).await
    }

    /// Sends text, skipping history for copies made during incognito even if
    /// the upload finishes after incognito ends.
    pub async fn send_clipboard_rich_with_history(
        &self,
        peer: DeviceId,
        text: String,
        html: Option<String>,
        rtf: Option<String>,
        skip_history: bool,
    ) -> Result<()> {
        self.send_clipboard_rich_with_options(peer, text, html, rtf, skip_history, false).await
    }

    /// Sends text with explicit history control: `skip_local_history` skips
    /// recording on this device (Incognito mode), while `no_history` skips
    /// recording on both devices (history-only excluded apps, #1279).
    pub async fn send_clipboard_rich_with_options(
        &self,
        peer: DeviceId,
        text: String,
        html: Option<String>,
        rtf: Option<String>,
        skip_local_history: bool,
        no_history: bool,
    ) -> Result<()> {
        let skip_history = skip_local_history || no_history || self.clipboard_history_policy().0;
        if text.is_empty() {
            return Ok(());
        }
        let max = nectarlink_protocol::messages::CLIP_MAX_BYTES;
        if text.len() > max {
            return Err(Error::TooLarge);
        }
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        if !self.shared.toggle_on(&peer, crate::clipboard::TOGGLE) {
            return Err(Error::Denied);
        }
        let mut used = text.len();
        let html = html.filter(|s| !s.trim().is_empty()).and_then(|s| {
            if used.saturating_add(s.len()) <= max {
                used += s.len();
                Some(s)
            } else {
                None
            }
        });
        let rtf = rtf.filter(|s| !s.trim().is_empty()).filter(|s| used.saturating_add(s.len()) <= max);
        if no_history {
            let session = self.connected(&peer)?;
            if !session.clip_no_history {
                return Err(Error::Unsupported);
            }
            let env =
                Envelope::new(types::CLIP_SET, &ClipSet { text, html, rtf, sensitive: false, no_history })?;
            session.request(env, REQUEST_TIMEOUT).await?.expect(types::OK)?;
            return Ok(());
        }
        let has_queue = self.shared.store.has_active_messages_for_peer(&peer).unwrap_or(false);
        if !has_queue && self.shared.session(&peer).is_some() {
            let env = Envelope::new(
                types::CLIP_SET,
                &ClipSet {
                    text: text.clone(),
                    html: html.clone(),
                    rtf: rtf.clone(),
                    sensitive: false,
                    no_history,
                },
            )?;
            match self.request(peer, env).await.and_then(|r| r.expect(types::OK).map_err(Into::into)) {
                Ok(()) => {
                    let peer_name = self.shared.peer_name(&peer);
                    if !skip_history
                        && let Some((clip_id, evicted)) =
                            self.shared.clipboard_history.record_text_with_id(&text, &peer_name, false)
                    {
                        self.shared.record_timeline_clip(peer, &peer_name, false, "text", clip_id, evicted);
                        self.shared.emit(NodeEvent::ClipboardHistoryChanged);
                    }
                    return Ok(());
                }
                Err(e) if !crate::actions::is_transient_send_error(&e) => return Err(e),
                Err(_) => {}
            }
        }
        let now_ms = crate::now_unix_ms();
        let policy = crate::OfflineClipboardExpiry::from_atomic(
            self.shared.offline_clipboard_expiry_ms.load(std::sync::atomic::Ordering::Relaxed),
        );
        let Some(expires_at) = policy.expires_at(now_ms) else {
            return Err(Error::Offline);
        };
        let id = transfer::new_id();
        let payload = crate::QueuePayload::Clipboard { text, html, rtf, skip_history, no_history };
        self.shared.store.enqueue_send_item_with_expiry(
            &id,
            &peer,
            &payload,
            None,
            now_ms,
            Some(expires_at),
        )?;
        self.shared.emit(NodeEvent::QueueChanged);
        self.shared.queue_notify.notify_waiters();
        Ok(())
    }

    /// Puts a password or the like on a connected device's clipboard, as the user
    /// chose to allow. Never recorded on either side and never queued:
    /// [`Error::Offline`] when the device isn't connected.
    pub async fn send_clipboard_private(&self, peer: DeviceId, text: String) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        if text.len() > nectarlink_protocol::messages::CLIP_MAX_BYTES {
            return Err(Error::TooLarge);
        }
        if !self.shared.store.is_paired(&peer)? {
            return Err(Error::NotPaired);
        }
        if !self.shared.toggle_on(&peer, crate::clipboard::TOGGLE) {
            return Err(Error::Denied);
        }
        self.connected(&peer)?;
        let env = Envelope::new(
            types::CLIP_SET,
            &ClipSet { text, html: None, rtf: None, sensitive: true, no_history: false },
        )?;
        self.request(peer, env).await?.expect(types::OK)?;
        Ok(())
    }

    /// Puts an image on a paired device's clipboard (`image/png` or
    /// `image/jpeg`), when the user copied one. [`Error::Unsupported`] when
    /// the device's app can't take images, [`Error::Denied`] when the user
    /// turned the clipboard off for it, and [`Error::TooLarge`] beyond
    /// [`crate::CLIP_MAX_IMAGE_BYTES`].
    pub async fn send_clipboard_image(&self, peer: DeviceId, mime: String, bytes: Vec<u8>) -> Result<()> {
        self.send_clipboard_image_with_history(peer, mime, bytes, false).await
    }

    /// Sends an image, optionally skipping history even if it is queued.
    pub async fn send_clipboard_image_with_history(
        &self,
        peer: DeviceId,
        mime: String,
        bytes: Vec<u8>,
        skip_history: bool,
    ) -> Result<()> {
        self.send_clipboard_image_inner(peer, mime, bytes, true, skip_history, false).await
    }

    /// Sends an image with explicit local and cross-device history control (#1279).
    pub async fn send_clipboard_image_with_options(
        &self,
        peer: DeviceId,
        mime: String,
        bytes: Vec<u8>,
        skip_local_history: bool,
        no_history: bool,
    ) -> Result<()> {
        self.send_clipboard_image_inner(peer, mime, bytes, true, skip_local_history, no_history).await
    }

    /// Sends an automatic clipboard image only over a live session.
    pub async fn send_clipboard_image_live(
        &self,
        peer: DeviceId,
        mime: String,
        bytes: Vec<u8>,
    ) -> Result<()> {
        self.send_clipboard_image_inner(peer, mime, bytes, false, false, false).await
    }

    async fn send_clipboard_image_inner(
        &self,
        peer: DeviceId,
        mime: String,
        bytes: Vec<u8>,
        queue_if_offline: bool,
        skip_local_history: bool,
        no_history: bool,
    ) -> Result<()> {
        let skip_history = skip_local_history || no_history || self.clipboard_history_policy().0;
        let Some(peer_rec) = self.shared.store.get_peer(&peer)? else {
            return Err(Error::NotPaired);
        };
        let image = nectarlink_protocol::messages::ClipImage {
            mime: mime.clone(),
            size: bytes.len() as u64,
            no_history,
        };
        if image.size > nectarlink_protocol::messages::clip::MAX_IMAGE_BYTES {
            return Err(Error::TooLarge);
        }
        if !image.is_valid() {
            return Err(Error::Internal("not a PNG or JPEG image".into()));
        }
        if !self.shared.toggle_on(&peer, crate::clipboard::TOGGLE) {
            return Err(Error::Denied);
        }
        if !peer_rec.caps.is_empty() && !peer_rec.caps.iter().any(|c| c == "clip.image") {
            return Err(Error::Unsupported);
        }
        if !queue_if_offline || no_history {
            let session = self.connected(&peer)?;
            return crate::clipboard::send_image(
                &self.shared,
                &session,
                &mime,
                &bytes,
                skip_history,
                no_history,
            )
            .await;
        }
        let has_queue = self.shared.store.has_active_messages_for_peer(&peer).unwrap_or(false);
        // Over Bluetooth it waits in the queue for a network path (#1220).
        if !has_queue && let Some(session) = self.shared.session(&peer).filter(|s| !s.on_bluetooth()) {
            match crate::clipboard::send_image(
                &self.shared,
                &session,
                &mime,
                &bytes,
                skip_history,
                no_history,
            )
            .await
            {
                Ok(()) => return Ok(()),
                Err(e) if !crate::actions::is_transient_send_error(&e) => return Err(e),
                Err(_) => {}
            }
        }
        let now_ms = crate::now_unix_ms();
        let policy = crate::OfflineClipboardExpiry::from_atomic(
            self.shared.offline_clipboard_expiry_ms.load(std::sync::atomic::Ordering::Relaxed),
        );
        let Some(expires_at) = policy.expires_at(now_ms) else {
            return Err(Error::Offline);
        };
        let id = transfer::new_id();
        let payload =
            crate::QueuePayload::ClipboardImage { mime, width: 0, height: 0, skip_history, no_history };
        self.shared.store.enqueue_send_item_with_expiry(
            &id,
            &peer,
            &payload,
            Some(&bytes),
            now_ms,
            Some(expires_at),
        )?;
        self.shared.emit(NodeEvent::QueueChanged);
        self.shared.queue_notify.notify_waiters();
        Ok(())
    }

    /// Whether the local clipboard history is enabled.
    pub fn clipboard_history_enabled(&self) -> bool {
        self.shared.clipboard_history.enabled()
    }

    /// Turns the local clipboard history on or off.
    pub fn set_clipboard_history_enabled(&self, enabled: bool) -> Result<()> {
        self.shared.clipboard_history.set_enabled(enabled)
    }

    /// Whether copying something already in clipboard history moves it to the
    /// top of recent clips (#1293).
    pub fn clipboard_history_move_to_top(&self) -> bool {
        self.shared.clipboard_history.move_to_top()
    }

    /// Sets whether copying something already in clipboard history moves it to
    /// the top of recent clips (#1293).
    pub fn set_clipboard_history_move_to_top(&self, move_to_top: bool) -> Result<()> {
        self.shared.clipboard_history.set_move_to_top(move_to_top)
    }

    /// Lists the local clipboard history (pinned in display order, then newest first),
    /// optionally filtered by `query`.
    pub fn clipboard_history(&self, query: Option<&str>) -> Vec<crate::ClipboardHistoryEntry> {
        self.shared.clipboard_history.list(query)
    }

    /// Decrypts and returns `(mime, bytes)` for an image entry in the
    /// clipboard history.
    pub fn clipboard_history_image(&self, id: &str) -> Option<(String, Vec<u8>)> {
        self.shared.clipboard_history.image_bytes(id)
    }

    /// Pins or unpins an entry in the clipboard history.
    pub fn pin_clipboard_history(&self, id: &str, pinned: bool) -> bool {
        let Ok(removed) = self.shared.clipboard_history.update_pin(id, pinned) else {
            return false;
        };
        if !pinned {
            // An unpinned clip ages again: it may now be the next to expire.
            self.shared.clipboard_expiry.notify_one();
        }
        if removed.is_empty() {
            self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        } else {
            self.shared.notify_clipboard_pruned(removed);
        }
        true
    }

    /// Moves a pinned clip before another pinned clip, or to the end.
    pub fn move_pinned_clipboard_history(&self, id: &str, before_id: Option<&str>) -> Result<()> {
        self.shared.clipboard_history.move_pinned(id, before_id)?;
        self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        Ok(())
    }

    /// Edits the saved text of a clip on this device. Its Timeline row keeps
    /// no copy of the text (it's read from history), so the Timeline shows
    /// and searches the edited text once it reloads.
    pub fn edit_clipboard_history_text(&self, id: &str, text: &str) -> Result<()> {
        let removed = self.shared.clipboard_history.edit_text(id, text)?;
        for duplicate in removed {
            let _ = self.shared.store.delete_timeline_by_ref(&duplicate);
        }
        self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        self.shared.emit(NodeEvent::TimelineChanged);
        Ok(())
    }

    /// Clears unpinned clips and their Timeline rows. Pinned clips stay.
    pub fn clear_recent_clipboard_history(&self) -> Result<()> {
        self.clear_clipboard_history_since(None)
    }

    /// Clears clips copied at or after the given Unix timestamp, preserving pins.
    pub fn clear_clipboard_history_since(&self, cutoff: Option<i64>) -> Result<()> {
        let removed = self.shared.clipboard_history.clear_recent(cutoff)?;
        self.shared.notify_clipboard_pruned(removed);
        Ok(())
    }

    /// Returns incognito mode, maximum items and retention in seconds (0 means forever).
    pub fn clipboard_history_policy(&self) -> (bool, usize, i64) {
        self.shared.clipboard_history.policy()
    }

    /// Saves clipboard history controls and immediately applies the new limits.
    pub fn set_clipboard_history_policy(
        &self,
        incognito: bool,
        max_items: usize,
        retention_secs: i64,
    ) -> Result<()> {
        let removed = self.shared.clipboard_history.set_policy(incognito, max_items, retention_secs)?;
        self.shared.clipboard_expiry.notify_one();
        self.shared.notify_clipboard_pruned(removed);
        Ok(())
    }

    /// How many saved clips these limits would delete now, so the app can ask first.
    pub fn clipboard_history_removed_by_policy(&self, max_items: usize, retention_secs: i64) -> usize {
        self.shared.clipboard_history.removed_by_policy(max_items, retention_secs)
    }

    /// Deletes one entry from the clipboard history.
    pub fn delete_clipboard_history(&self, id: &str) -> bool {
        let deleted = self.shared.clipboard_history.delete(id);
        let removed_tl = self.shared.store.delete_timeline_by_ref(id).unwrap_or(false);
        if deleted {
            self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        }
        if removed_tl {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        deleted
    }

    /// Clears the entire clipboard history and deletes its encrypted files from disk.
    pub fn clear_clipboard_history(&self) -> Result<()> {
        self.shared.clipboard_history.clear()?;
        let _ = self.shared.store.delete_timeline_clips();
        // Clips still waiting to send are clipboard history too.
        let _ = self
            .shared
            .store
            .remove_queue_items_of_kinds(&[crate::QueueKind::Clipboard, crate::QueueKind::ClipboardImage]);
        self.shared.emit(NodeEvent::QueueChanged);
        self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        self.shared.emit(NodeEvent::TimelineChanged);
        Ok(())
    }

    /// Copies a clipboard history entry back onto this device's OS clipboard.
    pub fn copy_clipboard_history(&self, id: &str) -> Result<()> {
        let entry = self.shared.clipboard_history.entry(id).ok_or(Error::NotFound)?;
        match entry.kind {
            crate::ClipboardItemKind::Text => {
                self.shared
                    .platform
                    .set_clipboard(&entry.text)
                    .map_err(|e| Error::Internal(e.to_string()))?;
            }
            crate::ClipboardItemKind::Image => {
                let (mime, bytes) = self.shared.clipboard_history.image_bytes(id).ok_or(Error::NotFound)?;
                self.shared
                    .platform
                    .set_clipboard_image(&mime, &bytes)
                    .map_err(|e| Error::Internal(e.to_string()))?;
            }
        }
        if self.shared.clipboard_history.touch_copied(id) {
            self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        }
        Ok(())
    }

    /// Sends a clipboard history entry to `peer` again.
    pub async fn resend_clipboard_history(&self, peer: DeviceId, id: &str) -> Result<()> {
        let entry = self.shared.clipboard_history.entry(id).ok_or(Error::NotFound)?;
        match entry.kind {
            crate::ClipboardItemKind::Text => self.send_clipboard(peer, entry.text).await,
            crate::ClipboardItemKind::Image => {
                let (mime, bytes) = self.shared.clipboard_history.image_bytes(id).ok_or(Error::NotFound)?;
                self.send_clipboard_image(peer, mime, bytes).await
            }
        }
    }

    /// Returns the smart suggestion classified for the most recently received
    /// text clip (`None` when the latest clip had no suggestion or was an OTP).
    pub fn last_clip_suggestion(&self) -> Option<(DeviceId, crate::ClipSuggestion)> {
        self.shared.last_clip_suggestion.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    // ---- Actions (docs/protocol/actions.md) ----

    /// Locks or sleeps a paired PC.
    pub async fn pc_power(&self, peer: DeviceId, action: crate::PowerAction) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::actions::pc_power(&self.shared, &session, action).await
    }

    /// Sets this PC's Wake-on-LAN adapter addresses (`pc.wake_info`) and sends
    /// them to every connected phone when they changed.
    pub async fn set_wake_info(&self, info: nectarlink_protocol::messages::PcWakeInfo) {
        let prev = self.shared.wake_info.get();
        let clean = self.shared.wake_info.set(info);
        if prev.as_ref() != Some(&clean) {
            for session in self.shared.live_sessions() {
                crate::actions::send_wake_info(&self.shared, &session).await;
            }
        }
    }

    /// Returns the stored Wake-on-LAN addresses for a paired PC, if any.
    pub fn wake_info(&self, peer: DeviceId) -> Result<Option<nectarlink_protocol::messages::PcWakeInfo>> {
        Ok(self.shared.store.get_peer(&peer)?.ok_or(Error::NotPaired)?.wake_info)
    }

    /// Sends Wake-on-LAN magic packets for a paired PC over UDP to its stored
    /// subnet broadcasts and `255.255.255.255` on ports 9 and 7, repeated a
    /// few times over ~2 s.
    pub async fn wake(&self, peer: DeviceId) -> Result<()> {
        self.wake_on(peer, None).await
    }

    /// [`Self::wake`], with each packet also sent on Android network
    /// `network` (`Network.getNetworkHandle()` of the phone's Wi-Fi or
    /// Ethernet), so it reaches the LAN when a VPN or mobile data is the
    /// default network.
    pub async fn wake_on(&self, peer: DeviceId, network: Option<u64>) -> Result<()> {
        crate::actions::wake(
            &self.shared,
            &peer,
            network,
            nectarlink_protocol::messages::wake::DEFAULT_PORTS,
            &[],
            4,
            Duration::from_millis(650),
        )
        .await
    }

    /// Sends Wake-on-LAN magic packets for a paired PC on custom UDP ports and
    /// additional target IPv4 addresses (used by tests).
    pub async fn wake_on_ports(
        &self,
        peer: DeviceId,
        ports: &[u16],
        extra_targets: &[std::net::Ipv4Addr],
    ) -> Result<()> {
        crate::actions::wake(&self.shared, &peer, None, ports, extra_targets, 2, Duration::from_millis(40))
            .await
    }

    /// Asks a connected paired peer on the target LAN to broadcast a Wake-on-LAN
    /// magic packet for `mac` (`wake.relay`).
    pub async fn wake_via_relay(
        &self,
        relay_peer: &DeviceId,
        mac: [u8; 6],
        broadcast: Option<std::net::Ipv4Addr>,
    ) -> Result<()> {
        let session = self.connected(relay_peer)?;
        let env = Envelope::new(
            types::WAKE_RELAY,
            &nectarlink_protocol::messages::WakeRelay { mac, broadcast: broadcast.map(|b| b.to_string()) },
        )?;
        session.request(env, REQUEST_TIMEOUT).await?.expect(types::OK)?;
        Ok(())
    }

    /// Sends a low-latency PCM audio frame (`audio.pcm`) to a connected paired device.
    /// Single sub-MTU frames (`<= 960` bytes) use a zero-HOL-blocking QUIC datagram;
    /// larger frames are sent intact as an `AUDIO_PCM` envelope so frame boundaries
    /// are never fragmented or partially lost.
    pub async fn send_pc_audio_pcm(
        &self,
        peer: &DeviceId,
        sample_rate: u32,
        channels: u8,
        pcm: Vec<u8>,
    ) -> Result<()> {
        if pcm.is_empty() {
            return Ok(());
        }
        if !self.shared.toggle_on(peer, crate::media::TOGGLE) {
            return Err(Error::Denied);
        }
        let session = self.connected(peer)?;
        if pcm.len() <= 960
            && session.conn.max_datagram_size().is_some_and(|max_dgram| 10 + pcm.len() <= max_dgram)
        {
            let mut pkt = Vec::with_capacity(10 + pcm.len());
            pkt.extend_from_slice(b"NLPA");
            pkt.extend_from_slice(&sample_rate.to_le_bytes());
            pkt.push(channels);
            pkt.push(0);
            pkt.extend_from_slice(&pcm);
            if session.send_datagram(bytes::Bytes::from(pkt)).is_ok() {
                return Ok(());
            }
        }
        let env = Envelope::new(
            types::AUDIO_PCM,
            &nectarlink_protocol::messages::AudioPcmFrame { sample_rate, channels, pcm },
        )?;
        session.try_send_realtime(env)
    }

    /// Opens a web link on a paired device.
    pub async fn open_link(&self, peer: DeviceId, url: String) -> Result<()> {
        crate::actions::open_link(&self.shared, peer, url).await
    }

    /// Sends an ongoing or completed task notification (`task.notify`) to a
    /// paired device (or to all connected devices that offer `task.notify`
    /// when `peer` is `None`).
    pub async fn task_notify(&self, peer: Option<DeviceId>, task: crate::TaskNotify) -> Result<()> {
        crate::actions::task_notify(&self.shared, peer, task).await
    }

    // ---- Screen mirroring (docs/protocol/mirror.md) ----

    /// Asks a paired phone for its screen. The phone asks its user; video
    /// then arrives through [`Platform::mirror_sink`](crate::Platform::mirror_sink).
    pub async fn mirror_start(&self, peer: DeviceId, options: crate::MirrorStart) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::start(&self.shared, &session, options).await
    }

    /// Stops showing a phone's screen or app window (`mirroring`), and
    /// tells the phone.
    pub async fn mirror_stop(&self, peer: DeviceId, mirroring: u32) {
        self.mirror_end(peer, mirroring, None).await;
    }

    /// [`mirror_stop`](Self::mirror_stop), saying why it ended (a phone's
    /// app window whose app couldn't start), for the PC to show its user.
    /// A reason over 300 bytes is cut short.
    pub async fn mirror_end(&self, peer: DeviceId, mirroring: u32, reason: Option<String>) {
        let reason = reason.map(|r| crate::mirror::cap_reason(&r)).filter(|r| !r.is_empty());
        self.shared.stop_showing(&peer, mirroring);
        if mirroring == crate::MIRROR_SCREEN {
            lock(&self.shared.pc_camera_views).remove(&peer);
        }
        if let Ok(session) = self.connected(&peer) {
            let _ = crate::mirror::stop(&session, mirroring, reason).await;
        }
    }

    /// Asks a phone for a keyframe (the decoder lost its place).
    pub async fn mirror_keyframe(&self, peer: DeviceId, mirroring: u32) {
        if let Ok(session) = self.connected(&peer) {
            crate::mirror::request_keyframe(&session, mirroring).await;
        }
    }

    /// Opens a notification in an existing mirrored app window.
    pub async fn mirror_open_notification(&self, peer: DeviceId, mirroring: u32, key: String) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::open_notification(&self.shared, &session, mirroring, key).await
    }

    /// Resizes an app window's display (`mirroring` != 0) on a phone; the app
    /// draws at `zoom` percent of its usual size (100: as it is).
    pub async fn mirror_resize(
        &self,
        peer: DeviceId,
        mirroring: u32,
        width: u32,
        height: u32,
        zoom: u32,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::resize(&self.shared, &session, mirroring, width, height, zoom).await
    }

    /// Updates `stay_awake` and `screen_off` while mirroring a phone's screen (`session == 0`).
    pub async fn mirror_power(&self, peer: DeviceId, stay_awake: bool, screen_off: bool) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::power(&self.shared, &session, stay_awake, screen_off).await
    }

    /// Turns a mirrored phone's screen to landscape or portrait (#473).
    pub async fn mirror_rotate(&self, peer: DeviceId, landscape: bool) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::rotate(&self.shared, &session, landscape).await
    }

    /// Tells `peer` how loud the phone's sound plays on the PC (`0..=100`,
    /// #577). Only to a device that offers `mirror.volume`.
    pub async fn mirror_volume(&self, peer: DeviceId, level: u8) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::volume(&self.shared, &session, level).await
    }

    /// Sends a mirrored phone's sound to this PC, or leaves it on the phone.
    pub async fn mirror_sound(&self, peer: DeviceId, on: bool) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::sound(&self.shared, &session, on).await
    }

    /// The PC's mouse and keyboard on a phone's mirrored screen or app window.
    pub async fn mirror_input(
        &self,
        peer: DeviceId,
        mirroring: u32,
        input: crate::MirrorInput,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::input(&self.shared, &session, mirroring, input).await
    }

    /// Sends this phone's stylus to a paired PC whose screen it views, as
    /// that PC's pen tablet (`docs/protocol/mirror.md` §4.2): `samples` in
    /// order, oldest first. Doesn't wait for the network, so the app can call
    /// it for every pen event; while the pen stays near the screen, the
    /// newest sample is repeated until it goes away. `Unsupported` for a PC
    /// that doesn't offer `mirror.pen`.
    pub fn mirror_pen(&self, peer: DeviceId, samples: &[crate::PenSample]) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::pen::send(&self.shared, &session, samples)
    }

    /// Sends a mirroring status to the viewer, by `code` (`mirror.notice`).
    /// Asks a paired PC to play this phone's sound (#398); only one that
    /// offers `mirror.listen.ask`. The PC then starts it as usual.
    pub async fn ask_pc_for_phone_sound(&self, pc: DeviceId) -> Result<()> {
        let session = self.connected(&pc)?;
        if !self.shared.offers(&pc, nectarlink_protocol::messages::mirror::LISTEN_ASK)? {
            return Err(Error::Unsupported);
        }
        let env = Envelope::empty(types::MIRROR_LISTEN_ASK);
        session.request(env, crate::session::REQUEST_TIMEOUT).await?.expect(types::OK)?;
        Ok(())
    }

    pub async fn mirror_notice(&self, peer: DeviceId, mirroring: u32, code: &str) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::notice(&session, mirroring, code).await
    }

    /// A paired PC's open windows, if that PC allows screen sharing.
    pub async fn mirror_windows(&self, peer: DeviceId) -> Result<Vec<crate::MirrorWindow>> {
        let session = self.connected(&peer)?;
        crate::mirror::windows(&self.shared, &session).await
    }

    /// A PC's screens, to pick the one to view (`MirrorStart::display`);
    /// empty from a PC that only shares its main one.
    pub async fn mirror_displays(&self, peer: DeviceId) -> Result<Vec<crate::MirrorDisplay>> {
        self.mirror_displays_with_previews(peer, false).await
    }

    pub async fn mirror_displays_with_previews(
        &self,
        peer: DeviceId,
        want_previews: bool,
    ) -> Result<Vec<crate::MirrorDisplay>> {
        let session = self.connected(&peer)?;
        crate::mirror::displays(&self.shared, &session, want_previews).await
    }

    /// The apps a phone can open in windows of their own (Elevated), by name.
    /// Asks a phone to uninstall `pkg` (D349); only one that offers
    /// `mirror.apps.uninstall`. `Ok` once the phone says it's gone.
    pub async fn uninstall_phone_app(&self, phone: DeviceId, pkg: String) -> Result<()> {
        let session = self.connected(&phone)?;
        if !self.shared.offers(&phone, nectarlink_protocol::messages::mirror::APP_UNINSTALL)? {
            return Err(Error::Unsupported);
        }
        let body = nectarlink_protocol::messages::AppUninstall { pkg };
        if !body.is_valid() {
            return Err(Error::Protocol("not an app".into()));
        }
        let env = Envelope::new(types::MIRROR_APP_UNINSTALL, &body)?;
        // The phone waits for the app to be gone before it answers.
        session.request(env, Duration::from_secs(20)).await?.expect(types::OK)?;
        Ok(())
    }

    pub async fn mirror_apps(&self, peer: DeviceId) -> Result<Vec<crate::PhoneApp>> {
        let session = self.connected(&peer)?;
        crate::mirror::apps(&self.shared, &session, false).await
    }

    /// Like [`mirror_apps`](Self::mirror_apps), with the apps turned off on
    /// the phone too (`off`), from a phone that looks after its apps for this
    /// PC (#762); from others, the same list.
    pub async fn mirror_apps_with_off(&self, peer: DeviceId) -> Result<Vec<crate::PhoneApp>> {
        let session = self.connected(&peer)?;
        crate::mirror::apps(&self.shared, &session, true).await
    }

    /// Every app of a phone's main user, without icons (#762): preinstalled
    /// ones and ones without an icon too, turned off and removed ones, each
    /// marked. Only from a phone that offers `mirror.apps.all`; others give
    /// [`Error::Unsupported`].
    pub async fn mirror_all_apps(&self, peer: DeviceId) -> Result<Vec<crate::PhoneApp>> {
        let session = self.connected(&peer)?;
        crate::mirror::all_apps(&self.shared, &session).await
    }

    /// Asks a phone to do `action` (one of [`crate::app_manage::ACTIONS`]) to
    /// one of its apps, `pkg` (#762). `Ok` once the phone checked it's done;
    /// the phone's own refusals come back as themselves.
    pub async fn manage_phone_app(
        &self,
        phone: DeviceId,
        pkg: String,
        action: &str,
    ) -> std::result::Result<(), crate::AppManageError> {
        let session = self.connected(&phone)?;
        if !self.shared.offers(&phone, nectarlink_protocol::messages::mirror::APP_MANAGE)? {
            return Err(Error::Unsupported.into());
        }
        let body = nectarlink_protocol::messages::AppManage { pkg, action: action.to_owned() };
        if !body.is_valid() || !crate::app_manage::is_action(action) {
            return Err(Error::Protocol("not an app or not an action".into()).into());
        }
        // Removing and restoring only go to a phone that takes them.
        if crate::app_manage::needs_all(action)
            && !self.shared.offers(&phone, nectarlink_protocol::messages::mirror::APP_LIST_ALL)?
        {
            return Err(Error::Unsupported.into());
        }
        let env = Envelope::new(types::MIRROR_APP_MANAGE, &body).map_err(Error::from)?;
        let reply = session.request(env, crate::mirror::APP_MANAGE_TIMEOUT).await?;
        crate::AppManageError::from_reply(&reply)
    }

    /// The PC's mouse goes over to `peer` at `edge`, `y` (0 to 1) of the way
    /// down: the phone's screen as its pointer sees it (#107).
    pub async fn pointer_enter(
        &self,
        peer: DeviceId,
        edge: crate::PointerEdge,
        y: f32,
    ) -> Result<crate::PointerScreen> {
        let session = self.connected(&peer)?;
        crate::mirror::pointer_enter(&self.shared, &session, edge, y).await
    }

    /// Moves the PC's mouse on `peer` by counts, with buttons held and the wheel turned.
    pub async fn pointer_move(&self, peer: DeviceId, moved: crate::PointerMove) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::pointer_move(&self.shared, &session, moved).await
    }

    /// Where the PC's mouse is on `peer`, in pixels.
    pub async fn pointer_where(&self, peer: DeviceId) -> Result<crate::PointerAt> {
        let session = self.connected(&peer)?;
        crate::mirror::pointer_where(&self.shared, &session).await
    }

    /// The PC's mouse came back from `peer`.
    pub async fn pointer_leave(&self, peer: DeviceId) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mirror::pointer_leave(&session).await
    }

    /// Opens this phone's video stream to a PC that asked for the screen
    /// or an app window.
    pub async fn mirror_open(&self, peer: DeviceId) -> Result<crate::MirrorStream> {
        self.open_mirror_stream(peer, false).await
    }

    /// Opens this phone's sound stream to a PC that asked for the screen
    /// with its sound.
    pub async fn mirror_open_audio(&self, peer: DeviceId) -> Result<crate::MirrorStream> {
        self.open_mirror_stream(peer, true).await
    }

    /// The PC asked for the stream a moment ago, but the connection it asked
    /// over can drop or be replaced (a reconnect, a duplicate connection
    /// resolved) before the stream opens. Waits for the connection to come
    /// back, and retries once on a new one.
    async fn open_mirror_stream(&self, peer: DeviceId, audio: bool) -> Result<crate::MirrorStream> {
        let first = self.connected_soon(&peer).await?;
        match crate::mirror::open(&self.shared, &first, audio).await {
            Err(err @ (Error::Offline | Error::Network(_))) => {
                let next = self.connected_soon(&peer).await?;
                if Arc::ptr_eq(&next, &first) {
                    return Err(err);
                }
                crate::mirror::open(&self.shared, &next, audio).await
            }
            other => other,
        }
    }

    // ---- Webcam (docs/protocol/webcam.md) ----

    /// Webcam codecs accepted by the connected receiver, in preference order.
    /// Older receivers advertise no HEVC capability and always use H.264.
    pub fn webcam_codecs(&self, peer: DeviceId) -> Result<Vec<String>> {
        let _ = self.connected(&peer)?;
        let record = self.shared.store.get_peer(&peer)?.ok_or(Error::NotPaired)?;
        let mut codecs = Vec::new();
        if record.caps.contains(crate::WEBCAM_HEVC) {
            codecs.push(crate::WEBCAM_H265.into());
        }
        codecs.push(crate::WEBCAM_H264.into());
        Ok(codecs)
    }

    /// Screen codecs accepted by the connected receiver, in preference order.
    /// Older receivers do not advertise HEVC and continue to use H.264.
    pub fn mirror_codecs(&self, peer: DeviceId) -> Result<Vec<String>> {
        let _ = self.connected(&peer)?;
        let record = self.shared.store.get_peer(&peer)?.ok_or(Error::NotPaired)?;
        let mut codecs = Vec::new();
        if record.caps.contains(crate::MIRROR_HEVC) {
            codecs.push(crate::MIRROR_H265.into());
        }
        codecs.push(crate::MIRROR_H264.into());
        Ok(codecs)
    }

    /// Asks a paired phone to start streaming its camera as a webcam.
    /// Video then arrives through [`Platform::webcam_sink`](crate::Platform::webcam_sink).
    pub async fn webcam_start(&self, peer: DeviceId, options: crate::WebcamStart) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::webcam::start(&self.shared, &session, options).await
    }

    /// Stops a webcam stream with `peer` (either direction) and tells `peer`.
    pub async fn webcam_stop(&self, peer: DeviceId) {
        self.shared.stop_webcam(&peer);
        if let Ok(session) = self.connected(&peer) {
            let _ = crate::webcam::stop(&session).await;
        }
    }

    /// Asks a phone for a fresh keyframe on the webcam stream.
    pub async fn webcam_keyframe(&self, peer: DeviceId) {
        if let Ok(session) = self.connected(&peer) {
            crate::webcam::request_keyframe(&session).await;
        }
    }

    /// Opens this phone's camera stream to a paired PC.
    pub async fn webcam_open(&self, peer: DeviceId) -> Result<crate::MirrorStream> {
        let session = self.connected(&peer)?;
        crate::webcam::open(&self.shared, &session).await
    }

    // ---- Phone as microphone (docs/protocol/mic.md) ----

    /// Asks a paired phone to stream its microphone; the phone asks its
    /// user. Sound then arrives through [`Platform::mic_sink`](crate::Platform::mic_sink).
    /// Asks `pc`, which this phone is plugged into over USB, to start this
    /// phone's Elevated helper from `apk` with `token` after running `grants`
    /// (`docs/protocol/elevated-usb.md`). Returns the helper's loopback port.
    pub async fn elevated_usb_start(
        &self,
        pc: DeviceId,
        apk: String,
        token: String,
        grants: Vec<String>,
    ) -> Result<u16> {
        let session = self.connected(&pc)?;
        crate::elevated_usb::start(
            &session,
            nectarlink_protocol::messages::ElevatedUsbStart { apk, token, grants },
        )
        .await
    }

    pub async fn mic_start(&self, peer: DeviceId) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::mic::start(&self.shared, &session).await
    }

    /// Stops a microphone stream with `peer` (either direction) and tells `peer`.
    pub async fn mic_stop(&self, peer: DeviceId) {
        self.shared.stop_mic(&peer);
        if let Ok(session) = self.connected(&peer) {
            let _ = crate::mic::stop(&session).await;
        }
    }

    /// Opens this phone's microphone stream to a paired PC.
    pub async fn mic_open(&self, peer: DeviceId) -> Result<crate::MirrorStream> {
        let session = self.connected(&peer)?;
        crate::mic::open(&self.shared, &session).await
    }

    // ---- A call's sound on a PC (docs/protocol/calls.md §2.6) ----

    /// Asks `phone` to carry call `call_id`'s sound to this PC. The other
    /// party then arrives through [`Platform::call_audio_sink`](crate::Platform::call_audio_sink);
    /// send this PC's microphone with [`Node::call_audio_open`].
    pub async fn call_audio_start(&self, phone: DeviceId, call_id: String) -> Result<()> {
        let session = self.connected(&phone)?;
        crate::call_audio::start(&self.shared, &session, call_id).await
    }

    /// Stops a call's sound with `peer` (either side) and tells `peer`.
    pub async fn call_audio_stop(&self, peer: DeviceId) {
        self.shared.stop_call_audio(&peer);
        if let Ok(session) = self.connected(&peer) {
            let _ = crate::call_audio::stop(&session).await;
        }
    }

    /// On a phone: stops carrying the call's sound to `pc` because the phone's
    /// system stopped letting it reach the sound while the call went on, and
    /// tells `pc` why (`call.audio.stop` with reason `lost`). The call stays on
    /// the phone: a PC that asks for its sound again is refused (#1343).
    /// `detail`, what the phone saw of it (which way failed and how), goes in
    /// this log and to the PC's (#1429).
    pub async fn call_audio_lost(&self, pc: DeviceId, detail: Option<String>) {
        let body = nectarlink_protocol::messages::CallAudioStop::lost_because(detail);
        tracing::warn!(
            peer = %pc.short(),
            detail = body.detail().unwrap_or("none"),
            "the call's sound stopped reaching the PC while the call went on"
        );
        self.shared.call_audio_lost_now();
        self.shared.stop_call_audio(&pc);
        if let Ok(session) = self.connected(&pc) {
            let _ = crate::call_audio::lost(&session, &body).await;
        }
    }

    /// Opens this device's side of a call's sound with `peer`: the PC's
    /// microphone (`uplink`) or the phone's other party (`downlink`).
    pub async fn call_audio_open(&self, peer: DeviceId, uplink: bool) -> Result<crate::MirrorStream> {
        let session = self.connected(&peer)?;
        crate::call_audio::open(&self.shared, &session, uplink).await
    }

    /// Asks `phone` for a test of a call's sound with no call: it plays what
    /// this PC sends on its speaker and sends it back. Send this PC's
    /// microphone with [`Node::call_audio_test_open`]; the phone's copy comes
    /// back through [`Platform::call_audio_test_sink`](crate::Platform::call_audio_test_sink).
    pub async fn call_audio_test_start(&self, phone: DeviceId) -> Result<()> {
        let session = self.connected(&phone)?;
        crate::call_audio::test_start(&self.shared, &session).await
    }

    /// Ends the test with `peer` and tells it.
    pub async fn call_audio_test_stop(&self, peer: DeviceId) {
        self.shared.stop_call_audio_test(&peer);
        if let Ok(session) = self.connected(&peer) {
            let _ = crate::call_audio::test_stop(&session).await;
        }
    }

    /// Opens this PC's microphone stream of the test `phone` agreed to.
    pub async fn call_audio_test_open(&self, phone: DeviceId) -> Result<crate::MirrorStream> {
        let session = self.connected(&phone)?;
        crate::call_audio::open_test(&self.shared, &session).await
    }

    // ---- Continuity Camera (docs/protocol/v0.md §Continuity Camera) ----

    /// Asks a paired phone to capture a photo or scan a document and stream the result back.
    pub async fn request_camera_capture(
        &self,
        peer: DeviceId,
        request_id: String,
        mode: crate::CameraCaptureMode,
    ) -> Result<()> {
        crate::continuity_camera::request(&self.shared, peer, request_id, mode).await
    }

    /// Cancels an in-flight Continuity Camera request on either side.
    pub async fn cancel_camera_capture(
        &self,
        peer: DeviceId,
        request_id: String,
        reason: Option<String>,
    ) -> Result<()> {
        crate::continuity_camera::cancel(&self.shared, peer, request_id, reason).await
    }

    /// Sends a captured photo or scanned document from this phone to the requesting PC.
    pub async fn send_camera_capture_result(
        &self,
        peer: DeviceId,
        meta: crate::CameraCaptureResultMeta,
        bytes: Vec<u8>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::continuity_camera::send_result(&self.shared, &session, meta, bytes).await
    }

    // ---- Messages (docs/protocol/sms.md) ----

    /// This phone's messages changed (in `thread`, or anywhere): connected
    /// PCs that show them catch up.
    pub async fn sms_changed(&self, thread: Option<String>) {
        self.shared.sms_changed(thread).await;
    }

    /// A paired phone's latest conversations, newest first.
    pub async fn sms_threads(&self, peer: DeviceId, limit: u32) -> Result<Vec<crate::SmsThread>> {
        let session = self.connected(&peer)?;
        crate::sms::threads(&self.shared, &session, limit).await
    }

    /// A conversation's messages before `before` (Unix ms; the latest when
    /// `None`), newest first.
    pub async fn sms_messages(
        &self,
        peer: DeviceId,
        thread: String,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<crate::SmsMessage>> {
        let session = self.connected(&peer)?;
        crate::sms::messages(&self.shared, &session, thread, before, limit).await
    }

    /// Sends a text through a paired phone.
    pub async fn sms_send(&self, peer: DeviceId, to: Vec<String>, body: String) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::sms::send(&self.shared, &session, to, body, Vec::new(), None, false).await
    }

    /// The SIMs a paired phone texts from (#474), to pick one for
    /// [`send_sms_on`](Self::send_sms_on); none from a phone that doesn't
    /// list them.
    pub async fn sms_sims(&self, peer: DeviceId) -> Result<crate::CallSims> {
        let session = self.connected(&peer)?;
        crate::sms::sims(&self.shared, &session).await
    }

    /// Asks a paired phone to mark a conversation's texts read in its own
    /// messages. `Unsupported` from a phone that doesn't offer it.
    pub async fn sms_mark_read(&self, peer: DeviceId, thread: String) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::sms::mark_read(&self.shared, &session, thread).await
    }

    /// Asks a paired phone to mark a conversation's latest received text (or the
    /// one `message` names) unread in its own messages. `Unsupported` from a
    /// phone that doesn't offer it.
    pub async fn sms_mark_unread(
        &self,
        peer: DeviceId,
        thread: String,
        message: Option<String>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::sms::mark_unread(&self.shared, &session, thread, message).await
    }

    /// Asks a paired phone to delete a conversation (`messages` empty) or just
    /// those messages from its own messages. Not undoable: only after the
    /// user chose it. For a whole conversation, `before` is the date (ms) of its
    /// newest message the user saw: a text that came after isn't deleted.
    /// `Unsupported` from a phone that doesn't offer it.
    pub async fn sms_delete(
        &self,
        peer: DeviceId,
        thread: String,
        messages: Vec<String>,
        before: Option<i64>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::sms::delete(&self.shared, &session, thread, messages, before).await
    }

    /// Sends a text or MMS through a paired phone on the SIM `sim` (an id
    /// from [`sms_sims`](Self::sms_sims)), or on its default when `None`.
    pub async fn send_sms_on(
        &self,
        peer: DeviceId,
        to: Vec<String>,
        body: String,
        attachments: Vec<crate::SmsAttachment>,
        sim: Option<String>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::sms::send(&self.shared, &session, to, body, attachments, sim, false).await
    }

    /// One group text to everyone in `to` through a paired phone, so their
    /// replies go to the group (#720), on `sim` or the phone's default.
    /// [`Error::Unsupported`] from a phone that can't (one without
    /// `sms.group`, which would text each number instead).
    pub async fn send_group_sms(
        &self,
        peer: DeviceId,
        to: Vec<String>,
        body: String,
        attachments: Vec<crate::SmsAttachment>,
        sim: Option<String>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::sms::send(&self.shared, &session, to, body, attachments, sim, true).await
    }

    /// Whether a paired phone sends one group text to several numbers (#720).
    pub fn peer_sends_group_sms(&self, peer: DeviceId) -> bool {
        self.peer_offers(peer, nectarlink_protocol::messages::sms::GROUP)
    }

    /// Sends a text or MMS with optional image attachments through a paired phone.
    pub async fn send_sms_with_attachments(
        &self,
        peer: impl std::borrow::Borrow<DeviceId>,
        to: Vec<String>,
        body: String,
        attachments: Vec<crate::SmsAttachment>,
    ) -> Result<()> {
        let session = self.connected(peer.borrow())?;
        crate::sms::send(&self.shared, &session, to, body, attachments, None, false).await
    }

    /// A picture in a message: its type and bytes.
    pub async fn sms_part(&self, peer: DeviceId, id: String) -> Result<(String, Vec<u8>)> {
        let session = self.connected(&peer)?;
        crate::sms::part(&self.shared, &session, id).await
    }

    // ---- Backup of texts and calls (#755) ----

    /// Up to `limit` whole rows of a paired phone's `set` after its row number
    /// `after`, in increasing order; none once there are no more. `Denied`
    /// while the backup or the set's switch is off on this side, `Unsupported`
    /// from a phone that doesn't offer it or may not read that set.
    pub async fn backup_list(
        &self,
        peer: DeviceId,
        set: crate::backup::BackupSet,
        after: i64,
        limit: u32,
    ) -> Result<Vec<crate::backup::BackupRow>> {
        let session = self.connected(&peer)?;
        crate::backup::list(&self.shared, &session, set, after, limit).await
    }

    /// A picture message part's whole size, and its next bytes from `offset`.
    pub async fn backup_part(&self, peer: DeviceId, id: i64, offset: u64) -> Result<(u64, Vec<u8>)> {
        let session = self.connected(&peer)?;
        crate::backup::part(&self.shared, &session, id, offset).await
    }

    // ---- Unified Conversations (MessagingStyle notification threads) ----

    /// Lists locally stored `MessagingStyle` chat threads for a paired phone,
    /// newest first.
    pub fn chat_threads(&self, peer: impl std::borrow::Borrow<DeviceId>) -> Vec<crate::ChatThreadRecord> {
        self.shared.store.chat_threads(peer.borrow()).unwrap_or_default()
    }

    /// Looks up a single `MessagingStyle` chat thread by ID (`chat:<app>:<title>`).
    pub fn chat_thread(
        &self,
        peer: impl std::borrow::Borrow<DeviceId>,
        thread_id: &str,
    ) -> Option<crate::ChatThreadRecord> {
        self.shared.store.chat_thread(peer.borrow(), thread_id).ok().flatten()
    }

    /// Lists up to `limit` messages in a locally stored `MessagingStyle` chat
    /// thread, newest first.
    pub fn chat_messages(
        &self,
        peer: impl std::borrow::Borrow<DeviceId>,
        thread_id: &str,
        limit: u32,
    ) -> Vec<crate::ChatMessageRecord> {
        self.shared.store.chat_messages(peer.borrow(), thread_id, limit as usize).unwrap_or_default()
    }

    /// Marks a locally stored `MessagingStyle` chat thread as read (`unread = 0`).
    pub fn mark_chat_thread_read(&self, peer: impl std::borrow::Borrow<DeviceId>, thread_id: &str) -> bool {
        self.shared.store.mark_chat_thread_read(peer.borrow(), thread_id).unwrap_or(false)
    }

    /// Deletes one message (by row ID) of a locally stored `MessagingStyle` chat thread.
    pub fn delete_chat_message(
        &self,
        peer: impl std::borrow::Borrow<DeviceId>,
        thread_id: &str,
        id: i64,
    ) -> bool {
        self.shared.store.delete_chat_message(peer.borrow(), thread_id, id).unwrap_or(false)
    }

    /// Deletes a single `MessagingStyle` chat thread and its messages.
    pub fn delete_chat_thread(&self, peer: impl std::borrow::Borrow<DeviceId>, thread_id: &str) -> bool {
        self.shared.store.delete_chat_thread(peer.borrow(), thread_id).unwrap_or(false)
    }

    /// Clears all locally stored `MessagingStyle` chat threads.
    pub fn clear_chat_threads(&self) -> usize {
        self.shared.store.clear_chat_threads().unwrap_or(0)
    }

    /// Upserts a `MessagingStyle` conversation notification into the local chat thread store.
    pub fn upsert_chat_notification(
        &self,
        peer: DeviceId,
        notification: &Notification,
        is_snapshot: bool,
    ) -> Result<Option<String>> {
        self.shared.store.upsert_chat_notification(
            &peer,
            notification,
            notification.icon.as_deref(),
            is_snapshot,
        )
    }

    /// Sends an inline reply to a `MessagingStyle` chat thread using its
    /// latest active notification key and reply action ID, and appends the
    /// outgoing message to the local thread history.
    pub async fn reply_chat_thread(
        &self,
        peer: impl std::borrow::Borrow<DeviceId>,
        thread_id: &str,
        text: String,
    ) -> Result<()> {
        let peer = *peer.borrow();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(Error::Protocol("empty reply".into()));
        }
        let thread = self.shared.store.chat_thread(&peer, thread_id)?.ok_or(Error::NotFound)?;
        if !thread.active || thread.notification_key.is_empty() {
            return Err(Error::NotFound);
        }
        let Some(action) = thread.reply_action_id else {
            return Err(Error::NotFound);
        };
        let key = thread.notification_key;
        let env =
            Envelope::new(types::NOTIFY_ACTION, &NotifyAction { key, action, reply: Some(trimmed.into()) })?;
        self.request(peer, env).await?.expect(types::OK)?;
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let _ = self.shared.store.append_chat_reply(&peer, thread_id, trimmed, now_ms);
        self.shared.emit(NodeEvent::SmsChanged { device: peer, thread: Some(thread_id.to_owned()) });
        Ok(())
    }

    // ---- Calls (docs/protocol/calls.md) ----

    /// A call on this phone rang, was answered or ended; sent to every
    /// connected PC the user allows (and to PCs that connect during it).
    pub async fn call_changed(&self, call: crate::CallState) -> Result<()> {
        self.shared.call_changed(call).await
    }

    /// Answers, declines or silences a call on a paired phone.
    pub async fn call_command(&self, peer: DeviceId, id: String, command: crate::CallCommand) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::calls::command(&self.shared, &session, id, command).await
    }

    /// This phone's call history changed: connected PCs that show it catch up.
    pub async fn call_log_changed(&self) {
        self.shared.call_log_changed().await;
    }

    /// A paired phone's recent calls before `before` (Unix ms; the latest
    /// when `None`), newest first.
    pub async fn call_log(
        &self,
        peer: DeviceId,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<crate::CallLogEntry>> {
        let session = self.connected(&peer)?;
        crate::calls::log(&self.shared, &session, before, limit).await
    }

    /// Asks a paired phone to place a call to `number` (or open the dialer
    /// with it filled in), on the SIM `sim` (an id from [`call_sims`](Self::call_sims))
    /// when given.
    pub async fn call_dial(&self, peer: DeviceId, number: String, sim: Option<String>) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::calls::dial(&self.shared, &session, number, sim).await
    }

    /// A paired phone's SIMs, to choose which one [`call_dial`](Self::call_dial)
    /// uses; empty for a phone that doesn't list them.
    pub async fn call_sims(&self, peer: DeviceId) -> Result<crate::CallSims> {
        let session = self.connected(&peer)?;
        crate::calls::sims(&self.shared, &session).await
    }

    // ---- Contacts (docs/protocol/contacts.md) ----

    /// This phone's contacts changed: connected PCs that show them catch up.
    pub async fn contacts_changed(&self) {
        self.shared.contacts_changed().await;
    }

    /// Lists or searches a paired phone's contacts (favorites first, then
    /// alphabetical), skipping `offset`.
    pub async fn contacts(
        &self,
        peer: DeviceId,
        query: Option<String>,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<crate::Contact>> {
        let session = self.connected(&peer)?;
        crate::contacts::list(&self.shared, &session, query, offset, limit).await
    }

    // ---- Photos (docs/protocol/photos.md) ----

    /// A photo or screenshot just appeared on this phone; announced to every
    /// connected PC the user allows. PCs then ask for it through
    /// [`Platform::open_photo`](crate::Platform::open_photo).
    pub async fn photo_taken(&self, photo: crate::Photo) -> Result<()> {
        self.shared.photo_taken(photo).await
    }

    /// This phone's photo or video library changed: connected PCs that show
    /// photos catch up.
    pub async fn photos_changed(&self) {
        self.shared.photos_changed().await;
    }

    /// Lists a paired phone's photo and video albums.
    pub async fn photo_albums(&self, peer: DeviceId) -> Result<Vec<crate::PhotoAlbum>> {
        let session = self.connected(&peer)?;
        crate::photos::albums(&self.shared, &session).await
    }

    /// Lists a paired phone's photos and videos (in `album`, or all when
    /// `None`), newest first: from the latest, or after `before`, the
    /// previous page's last item (its date and ID).
    pub async fn photo_list(
        &self,
        peer: DeviceId,
        album: Option<String>,
        before: Option<(i64, String)>,
        limit: u32,
    ) -> Result<Vec<crate::PhotoItem>> {
        let session = self.connected(&peer)?;
        crate::photos::list(&self.shared, &session, album, before, limit).await
    }

    /// Fetches small JPEG thumbnails for a batch of item IDs on a paired phone.
    pub async fn photo_thumbs(&self, peer: DeviceId, ids: Vec<String>) -> Result<Vec<crate::PhotoThumb>> {
        let session = self.connected(&peer)?;
        crate::photos::thumbs(&self.shared, &session, ids).await
    }

    /// Moves photos and videos to a phone's trash; returns how many went.
    pub async fn photos_delete(&self, peer: DeviceId, ids: Vec<String>) -> Result<u32> {
        let session = self.connected(&peer)?;
        crate::photos::delete(&self.shared, &session, ids).await
    }

    /// Asks a phone for a photo or video; returns the ID of the transfer
    /// that brings it (reported like any other).
    pub async fn fetch_photo(&self, peer: DeviceId, id: String) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch(&self.shared, &session, id).await
    }

    /// Asks a phone for a photo to show rather than keep; returns the
    /// transfer ID. `shows` lists the still image formats this PC can show
    /// (lowercase file extensions): a photo in another one (HEIC, say) comes
    /// as a JPEG from a phone from 0.1.6 on, and as it is from older ones.
    pub async fn fetch_photo_to_show(
        &self,
        peer: DeviceId,
        id: String,
        shows: Vec<String>,
    ) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch_to_show(&self.shared, &session, id, shows).await
    }

    /// Asks a phone for one or more photos or videos in a single transfer;
    /// returns the transfer ID.
    pub async fn fetch_photos(&self, peer: DeviceId, ids: Vec<String>) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch_many(&self.shared, &session, ids).await
    }

    /// Like [`fetch_photos`](Self::fetch_photos), saving directly into `save_to`
    /// so partial files are staged and space-checked on `save_to`'s drive.
    pub async fn fetch_photos_to(
        &self,
        peer: DeviceId,
        ids: Vec<String>,
        save_to: std::path::PathBuf,
    ) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch_many_to(&self.shared, &session, ids, Some(save_to)).await
    }

    /// Like [`fetch_photos`](Self::fetch_photos), for a backup: the files are
    /// saved as usual, but the transfer leaves nothing in the Timeline.
    pub async fn fetch_photos_quietly(&self, peer: DeviceId, ids: Vec<String>) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch_quietly(&self.shared, &session, ids).await
    }

    /// Like [`fetch_photos_quietly`](Self::fetch_photos_quietly), saving
    /// directly into `save_to` so partial files stay on `save_to`'s drive.
    pub async fn fetch_photos_quietly_to(
        &self,
        peer: DeviceId,
        ids: Vec<String>,
        save_to: std::path::PathBuf,
    ) -> Result<String> {
        let session = self.connected(&peer)?;
        crate::photos::fetch_quietly_to(&self.shared, &session, ids, Some(save_to)).await
    }

    /// Keeps a transfer started by [`fetch_photos_quietly`](Self::fetch_photos_quietly)
    /// quiet after a restart, when it resumes.
    pub fn keep_transfer_quiet(&self, peer: DeviceId, transfer_id: &str) {
        crate::transfer::mark_quiet_transfer(&self.shared, peer, transfer_id);
    }

    // ---- Unlock the PC with the phone (ADR 0009, docs/protocol/unlock.md) ----

    /// PC side: lets `phone` unlock this PC's locked session for the Windows
    /// user `user` (a security identifier; `user_name` is what the phone
    /// shows). The phone's owner agrees with a strong biometric. `password`
    /// is kept only sealed under a key the phone holds. Needs the `unlock`
    /// toggle on at both ends and a direct local connection.
    pub async fn unlock_enroll(
        &self,
        phone: DeviceId,
        user: &str,
        user_name: &str,
        password: crate::unlock::Secret,
    ) -> Result<()> {
        let session = self.connected(&phone)?;
        crate::unlock::enroll(&self.shared, &session, user, user_name, &password).await
    }

    /// Phone side: asks the paired PC to start a fresh biometric prompt.
    pub async fn unlock_from_phone(&self, pc: DeviceId) -> Result<()> {
        let session = self.connected(&pc)?;
        crate::unlock::request_from_phone(&self.shared, &session).await
    }

    /// PC side: asks `phone` to release `user`'s password for one unlock. The
    /// phone's owner confirms with their biometric. `Denied` when declined or
    /// locked out after repeated failures (a decline, no answer in time or a
    /// key that doesn't open the password count toward it); `Unsupported`
    /// when unlocking is off on either side or the phone stopped asking for a
    /// while; `Offline` when either side doesn't see the connection as local;
    /// `Declined` when the phone's prompt closed without its owner's answer
    /// (its system cancelled it, #929); `NotFound` when `user` isn't enrolled,
    /// the enrollment changed meanwhile, or the phone's key is gone (enroll
    /// again). None but `Denied` and `Timeout` count toward the lockout.
    pub async fn unlock_password(&self, phone: DeviceId, user: &str) -> Result<crate::unlock::Secret> {
        let session = self.connected(&phone)?;
        crate::unlock::password(&self.shared, &session, user).await
    }

    /// PC side: whether unlocking with a phone is locked out after repeated failures,
    /// so the lock screen can say so rather than "not confirmed".
    pub fn unlock_locked_out(&self) -> bool {
        lock(&self.shared.unlock_requests).locked_out(std::time::Instant::now()).is_some()
    }

    /// PC side: the Bluetooth beacon frame to broadcast now, or `None` when
    /// no paired phone needs one (`crate::beacon`). It changes every
    /// [`crate::beacon::WINDOW_SECS`]; call again at least that often.
    pub fn beacon_frame(&self) -> Option<[u8; crate::beacon::FRAME_LEN]> {
        let peers = self.shared.store.list_peers().ok()?;
        let for_proximity = self.shared.proximity_beacon_wanted(false);
        if !crate::beacon::wanted(peers.iter().map(|p| (p.info.kind, &p.caps)), for_proximity, false) {
            return None;
        }
        let key = self.shared.beacon_key().ok()?;
        Some(crate::beacon::frame(&key, crate::beacon::current_window()))
    }

    /// PC side: the beacon as a service UUID, for a PC that can't broadcast
    /// manufacturer data (macOS), or `None` when no paired phone that
    /// recognises that form needs it. Like [`Node::beacon_frame`], it changes
    /// every [`crate::beacon::WINDOW_SECS`].
    pub fn beacon_uuid(&self) -> Option<[u8; crate::beacon::UUID_LEN]> {
        let peers = self.shared.store.list_peers().ok()?;
        let for_proximity = self.shared.proximity_beacon_wanted(true);
        if !crate::beacon::wanted(peers.iter().map(|p| (p.info.kind, &p.caps)), for_proximity, true) {
            return None;
        }
        let key = self.shared.beacon_key().ok()?;
        Some(crate::beacon::uuid(&key, crate::beacon::current_window()))
    }

    /// Phone side: the service UUIDs `pc`'s beacon may show around now, for
    /// a PC that broadcasts that form (macOS); empty until `pc` has given its
    /// secret, or when it doesn't offer that form.
    pub fn peer_beacon_uuids(&self, pc: DeviceId) -> Vec<[u8; crate::beacon::UUID_LEN]> {
        if !self.shared.offers(&pc, crate::proximity::BEACON_UUID_CAP).unwrap_or(false) {
            return Vec::new();
        }
        match self.shared.store.peer_beacon_key(&pc) {
            Ok(Some(key)) => crate::beacon::uuids_around(&key, crate::beacon::current_window()),
            _ => Vec::new(),
        }
    }

    /// Phone side: this phone's proximity settings for PC `pc` (#862).
    pub fn proximity_settings(&self, pc: DeviceId) -> crate::proximity::Settings {
        self.shared.proximity_settings(&pc)
    }

    /// Phone side: changes this phone's proximity settings for PC `pc`. The
    /// PC hears the new limits with the next verdict.
    pub fn set_proximity_settings(&self, pc: DeviceId, settings: crate::proximity::Settings) -> Result<()> {
        if !self.shared.store.is_paired(&pc)? {
            return Err(Error::NotPaired);
        }
        self.shared.set_proximity_settings(pc, settings)
    }

    /// Phone side: whether this phone can listen for beacons (Bluetooth on,
    /// Nearby devices allowed, Android 12 or newer).
    pub fn set_proximity_radio(&self, radio: crate::proximity::Radio) {
        self.shared.set_proximity_radio(radio);
    }

    /// Phone side: "I'm at <PC>": counts as near PC `pc` for an hour, or
    /// cancels that.
    pub fn set_proximity_override(&self, pc: DeviceId, on: bool) {
        self.shared.set_proximity_override(pc, on);
    }

    /// Phone side: the app's scanner heard a beacon: the manufacturer data
    /// for company `0xFFFF` (13 bytes), or a 16-byte service UUID, at `rssi`
    /// dBm. Returns the paired PC it belongs to, if any.
    pub fn proximity_heard(&self, data: &[u8], rssi: i16) -> Option<DeviceId> {
        self.shared.proximity_heard(data, rssi)
    }

    /// Phone side: the PCs to listen for now, with the frames and UUIDs to
    /// filter on. It changes with each [`NodeEvent::Proximity`] and every
    /// [`crate::beacon::WINDOW_SECS`].
    pub fn proximity_scan_targets(&self) -> Vec<crate::proximity::ScanTarget> {
        self.shared.proximity_scan_targets()
    }

    /// Proximity with `peer`: on a phone, its verdict for PC `peer`; on a PC,
    /// what phone `peer` last said while connected.
    pub fn proximity(&self, peer: DeviceId) -> Option<crate::proximity::View> {
        self.shared.proximity_view(&peer).or_else(|| self.shared.proximity_report(&peer))
    }

    /// Phone side: the smoothed reading of PC `pc`'s beacon now, for
    /// "Measure where I sit" ([`crate::proximity::Thresholds::desk`]).
    pub fn proximity_median(&self, pc: DeviceId) -> Option<i16> {
        self.shared.proximity_median(&pc)
    }

    /// Whether automatic clipboard sync with `peer` is paused because the
    /// phone is away from the PC ("Clipboard sync only while I'm near").
    /// Sending it yourself still works.
    pub fn proximity_pauses_clipboard(&self, peer: DeviceId) -> bool {
        self.shared.proximity_pauses_clipboard(&peer)
    }

    /// PC side: whether this PC can broadcast its beacon, for phones that
    /// judge nearness by it (`pc.beacon_state`).
    pub async fn set_beacon_state(&self, beacon: crate::proximity::PcBeacon) {
        self.shared.set_own_beacon(beacon).await;
    }

    /// PC side: whether `phone` can show its proximity settings when asked
    /// ("Ask on phone"), while it's connected.
    pub fn can_ask_proximity_on_phone(&self, phone: DeviceId) -> bool {
        self.shared.offers(&phone, crate::proximity::ASK_CAP).unwrap_or(false)
    }

    /// PC side: asks `phone` to show its limits for this PC. False when it
    /// can't (not connected, or a version without it).
    pub async fn ask_proximity_on_phone(&self, phone: DeviceId) -> bool {
        self.shared.ask_proximity_on_phone(&phone).await
    }

    /// PC side: whether this PC has a "When phone moves away" or "When phone
    /// comes back" rule, and which phone its Settings show the reading of
    /// ("At the desk"), so phones judge nearness even with their limits off.
    pub async fn set_proximity_watch(&self, walk_away: bool, calibrating: Option<DeviceId>) {
        self.shared.set_proximity_watch(walk_away, calibrating).await;
    }

    /// Phone side: the frames `pc`'s beacon may show around now, to look for
    /// it; empty until `pc` has given its secret.
    pub fn peer_beacon_frames(&self, pc: DeviceId) -> Vec<[u8; crate::beacon::FRAME_LEN]> {
        match self.shared.store.peer_beacon_key(&pc) {
            Ok(Some(key)) => crate::beacon::frames_around(&key, crate::beacon::current_window()),
            _ => Vec::new(),
        }
    }

    /// Whether paired device `peer` offers `capability` (as last heard).
    pub fn peer_offers(&self, peer: DeviceId, capability: &str) -> bool {
        self.shared.offers(&peer, capability).unwrap_or(false)
    }

    /// PC side: the Windows users enrolled to unlock with `phone`, as
    /// `(security identifier, name)`.
    pub fn unlock_users(&self, phone: DeviceId) -> Result<Vec<(String, String)>> {
        Ok(self.shared.store.unlock_entries(&phone)?.into_iter().map(|e| (e.user, e.user_name)).collect())
    }

    /// PC side: stops `user` (or everyone) unlocking with `phone`. The phone
    /// is told now, or at its next connection.
    pub async fn unlock_forget(&self, phone: DeviceId, user: Option<&str>) -> Result<()> {
        crate::unlock::forget(&self.shared, &phone, user).await
    }

    /// Unlock forgets waiting for `peer`'s next connection, as (kind, user;
    /// `None` for everyone). Tests.
    #[doc(hidden)]
    pub fn debug_unlock_forgets_owed(&self, peer: &DeviceId) -> Vec<(String, Option<String>)> {
        let owed = self.shared.store.unlock_forget_pending(peer).unwrap_or_default();
        let mut owed: Vec<_> = owed.into_iter().map(|o| (o.kind, o.user)).collect();
        owed.sort();
        owed
    }

    /// Forgets as if telling `peer` failed (`kind` is [`crate::unlock::FORGET_UNLOCK`]
    /// or [`crate::unlock::FORGET_LINUX`]), or with `owed` false drops every
    /// forget owed to it, as an app that never sends them would. Tests.
    #[doc(hidden)]
    pub fn debug_unlock_forget_unsent(
        &self,
        peer: &DeviceId,
        kind: &str,
        user: Option<&str>,
        owed: bool,
    ) -> Result<()> {
        if owed {
            crate::unlock::record_forget(&self.shared, peer, kind, user)
        } else {
            self.shared.store.clear_unlock_forget_pending(peer)
        }
    }

    /// Enrolls a paired Android phone for this Linux account and returns its public key.
    /// The administrator's PAM enrollment tool decides whether to trust the key.
    pub async fn linux_unlock_enroll(&self, phone: DeviceId, uid: u32, user_name: &str) -> Result<Vec<u8>> {
        let session = self.connected(&phone)?;
        crate::linux_unlock::enroll(&self.shared, &session, uid, user_name).await
    }

    /// Why this PC refuses a Linux phone unlock with `phone` right now: its
    /// switch for the phone is off, or the connection isn't direct. `None`
    /// when this PC's own checks pass, so an [`Error::Denied`] came from the
    /// phone. For explaining a denial after the fact; the checks themselves
    /// run on every request.
    pub fn linux_unlock_refusal(&self, phone: DeviceId) -> Result<Option<crate::linux_unlock::Refusal>> {
        let session = self.connected(&phone)?;
        Ok(crate::linux_unlock::refusal(&self.shared, &session))
    }

    /// Asks the enrolled phone to sign one challenge. PAM independently verifies the signature.
    pub async fn linux_unlock_sign(
        &self,
        challenge: nectarlink_protocol::LinuxUnlockChallenge,
    ) -> Result<Vec<u8>> {
        if challenge.pc != self.shared.id {
            return Err(Error::Denied);
        }
        let session = self.connected(&challenge.phone)?;
        crate::linux_unlock::sign(&self.shared, &session, challenge).await
    }

    /// Requests deletion of the phone's key. The PAM trust record is managed separately.
    /// Ok once the phone has dropped it or, when the phone can't be reached
    /// now, once it's noted for the phone's next connection.
    pub async fn linux_unlock_forget(&self, phone: DeviceId, uid: u32) -> Result<()> {
        if !self.shared.store.is_paired(&phone)? {
            return Err(Error::NotPaired);
        }
        if !self.shared.we_offer(crate::linux_unlock::PC) {
            return Err(Error::Unsupported);
        }
        let _cleanup = self.shared.linux_unlock_activity.begin_cleanup(phone);
        crate::unlock::record_forget(
            &self.shared,
            &phone,
            crate::unlock::FORGET_LINUX,
            Some(&uid.to_string()),
        )?;
        match crate::unlock::deliver_now(&self.shared, &phone).await {
            Err(error) if crate::unlock::retry_later(&error) => Ok(()),
            other => other,
        }
    }

    // ---- Remote input (docs/protocol/remote.md) ----

    /// Checks whether a paired PC currently accepts remote input from this
    /// phone. If `remote_input` is off on the PC, returns [`Error::Denied`]
    /// and triggers the PC's one-time prompt the first time.
    pub async fn remote_check(&self, peer: DeviceId) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::check(&self.shared, &session).await
    }

    /// Sends a remote input event to a paired PC.
    pub async fn remote_input(&self, peer: DeviceId, input: crate::RemoteInput) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::input(&self.shared, &session, input).await
    }

    /// Sends relative pointer motion `(dx, dy)` in a QUIC datagram (never on
    /// the control stream).
    pub async fn remote_move(&self, peer: DeviceId, dx: f32, dy: f32) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::move_pointer(&self.shared, &session, dx, dy).await
    }

    /// Sends smooth scroll `(dx, dy)` in a QUIC datagram.
    pub async fn remote_scroll_fast(&self, peer: DeviceId, dx: f32, dy: f32) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::scroll_fast(&self.shared, &session, dx, dy).await
    }

    /// Sends the phone's game controller as it is now to a paired PC in a
    /// QUIC datagram (`docs/protocol/remote.md` §3.1).
    pub async fn remote_pad(&self, peer: DeviceId, pad: crate::PadState) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::pad(&self.shared, &session, pad).await
    }

    /// Sends a laser pointer update to a paired PC (`x`, `y` in `0.0..=1.0`).
    pub async fn remote_laser(&self, peer: DeviceId, on: bool, x: f32, y: f32) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::remote::laser(&self.shared, &session, on, x, y).await
    }

    // ---- Media (docs/protocol/media.md) ----

    /// This device's media players changed (most relevant first); sent to
    /// every connected device the user allows. Include each player's
    /// artwork every time: the core sends it once per device and session.
    pub async fn media_changed(&self, players: Vec<MediaPlayer>) {
        self.shared.media_changed(players).await;
    }

    /// Play on phone: offers `peer` (a phone) what this PC's `player` plays,
    /// streamed (`docs/protocol/media.md` §4). The phone shows the offer;
    /// taking it starts mirroring with `watch`, which this PC then allows
    /// for that phone and player.
    pub async fn offer_watch(&self, peer: DeviceId, player: String, title: Option<String>) -> Result<()> {
        crate::media::offer_watch(&self.shared, peer, player, title, None).await
    }

    /// Play on phone for a video file: offers `peer` the `file` this PC's
    /// `player` plays, at `position_ms`, for the phone to play itself. The
    /// phone reads it with [`Node::watch_file_read`] while the offer is open,
    /// and only that file.
    pub async fn offer_watch_file(
        &self,
        peer: DeviceId,
        player: String,
        title: Option<String>,
        file: std::path::PathBuf,
        position_ms: u64,
    ) -> Result<()> {
        crate::media::offer_watch(&self.shared, peer, player, title, Some((file, position_ms))).await
    }

    /// On the phone: reads up to `length` bytes (at most 4 MiB) from
    /// `offset` of the file the PC `peer` offered. Returns the file's size
    /// and the bytes (fewer at its end).
    pub async fn watch_file_read(&self, peer: DeviceId, offset: u64, length: u64) -> Result<(u64, Vec<u8>)> {
        let session = self.connected(&peer)?;
        crate::media::read_file(&session, offset, length).await
    }

    /// Runs a command on a paired device's media player.
    pub async fn media_command(
        &self,
        peer: DeviceId,
        player: String,
        action: crate::MediaAction,
        position: Option<u64>,
    ) -> Result<()> {
        if !self.shared.toggle_on(&peer, crate::media::TOGGLE) {
            return Err(Error::Denied);
        }
        let command = MediaCommand { player, action: action.as_str().into(), position };
        let env = Envelope::new(types::MEDIA_COMMAND, &command)?;
        self.request(peer, env).await?.expect(types::OK)?;
        Ok(())
    }

    // ---- Notifications (docs/protocol/notifications.md) ----

    /// A notification appeared or changed on this phone; sent to every
    /// connected PC the user allows. Include the app icon (PNG) each time:
    /// the core sends it once per PC and session.
    /// On a PC: phones send no notifications at all while `held`, and catch it
    /// up with what they show when it ends.
    pub async fn hold_notifications(&self, held: bool) {
        self.shared.hold_notifications(held).await;
    }

    /// On a PC: the apps (package names) hidden here (#701). Phones that offer
    /// `notify.hide` keep those apps' notifications to themselves; the list
    /// goes to each phone now and whenever one connects.
    pub async fn set_hidden_notification_apps(&self, apps: Vec<String>) {
        let apps = nectarlink_protocol::messages::NotifyHide { apps }.sanitized();
        self.shared.set_hidden_apps(apps).await;
    }

    pub async fn notification_posted(&self, notification: Notification) {
        if let Some(clean) = notification.clone().sanitized() {
            let mut hist = lock(&self.shared.notification_history);
            hist.retain(|n| n.key != clean.key);
            hist.push(clean);
            hist.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| a.key.cmp(&b.key)));
            // Kept in memory with icons and pictures: drop the oldest past the cap.
            hist.truncate(NOTIFICATION_HISTORY_MAX);
        }
        self.shared.notification_posted(notification).await;
    }

    /// A notification went away on this phone.
    pub async fn notification_removed(&self, key: String) {
        self.shared.notification_removed(key).await;
    }

    /// Everything this phone shows now (when the notification listener
    /// connects, or an empty list when access was revoked).
    pub async fn notifications_reset(&self, items: Vec<Notification>) {
        self.record_notification_history(items.clone());
        self.shared.notifications_reset(items).await;
    }

    /// Records a batch of notifications in the local notification history for
    /// listing and substring search.
    pub fn record_notification_history(&self, items: Vec<Notification>) {
        let mut clean: Vec<Notification> = items.into_iter().filter_map(Notification::sanitized).collect();
        clean.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| a.key.cmp(&b.key)));
        *lock(&self.shared.notification_history) = clean;
    }

    /// Lists notifications in the local history (newest first), optionally
    /// filtered by a case-insensitive substring `query` matching title, text,
    /// subtext, app display name, or package name.
    pub fn notification_history(&self, query: Option<&str>, limit: usize) -> Vec<Notification> {
        let q = query.map(str::trim).filter(|s| !s.is_empty()).map(str::to_ascii_lowercase);
        let hist = lock(&self.shared.notification_history);
        let cap = limit.max(1);
        hist.iter()
            .filter(|n| match q.as_deref() {
                None => true,
                Some(needle) => {
                    n.app.to_ascii_lowercase().contains(needle)
                        || n.app_name.to_ascii_lowercase().contains(needle)
                        || n.title.as_deref().is_some_and(|s| s.to_ascii_lowercase().contains(needle))
                        || n.text.as_deref().is_some_and(|s| s.to_ascii_lowercase().contains(needle))
                        || n.sub.as_deref().is_some_and(|s| s.to_ascii_lowercase().contains(needle))
                }
            })
            .take(cap)
            .cloned()
            .collect()
    }

    /// Dismisses a phone's notification there. Many at once take turns, so
    /// the phone takes every one of them (#1209).
    pub async fn dismiss_notification(&self, peer: DeviceId, key: String) -> Result<()> {
        let _turn = self.shared.notifications.dismiss_turn(peer).await;
        let env = Envelope::new(types::NOTIFY_DISMISS, &NotifyKey { key })?;
        self.request(peer, env).await?.expect(types::OK)?;
        Ok(())
    }

    /// Runs an action of a phone's notification; `reply` is the text for a
    /// reply action.
    pub async fn run_notification_action(
        &self,
        peer: DeviceId,
        key: String,
        action: String,
        reply: Option<String>,
    ) -> Result<()> {
        let env = Envelope::new(
            types::NOTIFY_ACTION,
            &NotifyAction { key: key.clone(), action, reply: reply.clone() },
        )?;
        self.request(peer, env).await?.expect(types::OK)?;
        if let Some(text) = reply.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64);
            if let Ok(Some(thread_id)) = self.shared.store.append_chat_reply_by_key(&peer, &key, text, now_ms)
            {
                self.shared.emit(NodeEvent::SmsChanged { device: peer, thread: Some(thread_id) });
            }
        }
        Ok(())
    }

    // ---- Phone toggles (docs/protocol/toggles.md) ----

    /// The latest quick settings reported by a connected phone, if any.
    pub fn phone_toggles(&self, peer: DeviceId) -> Option<crate::PhoneToggles> {
        self.shared.toggles.peer(&peer)
    }

    /// This phone's quick settings state (on startup and whenever any toggle
    /// changes); sent to every connected PC the user allows (and to PCs that
    /// connect later).
    pub async fn toggles_changed(&self, toggles: crate::PhoneToggles) -> Result<()> {
        self.shared.toggles_changed(toggles).await
    }

    /// Asks a paired phone to change one quick setting (`id`: `dnd`, `ringer`,
    /// `flashlight`, `volume`, `brightness`, `wifi`, `bluetooth`).
    pub async fn set_phone_toggle(
        &self,
        peer: DeviceId,
        id: String,
        value: crate::PhoneToggleValue,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::toggles::set(&self.shared, &session, id, value).await
    }

    // ---- A phone's wallpaper on a PC's Home (docs/protocol/wallpaper.md) ----

    /// PC: asks a connected phone that offers `wallpaper.send` for its
    /// home-screen wallpaper now and after every change (`on`), or to stop.
    /// What comes is [`NodeEvent::Wallpaper`]. Asked again on every
    /// connection: the phone forgets when the session ends. `Denied` while
    /// this PC's `photos` toggle for the phone is off.
    pub async fn watch_wallpaper(&self, phone: DeviceId, on: bool) -> Result<()> {
        let session = self.connected(&phone)?;
        crate::wallpaper::watch(&self.shared, &session, on).await
    }

    /// Phone: the home-screen wallpaper changed, or what may be read of it
    /// (All files access came or went). It's read again and sent to the
    /// PCs that watch it.
    pub async fn wallpaper_changed(&self) {
        crate::wallpaper::changed(&self.shared).await
    }

    // ---- Deck (docs/protocol/deck.md) ----

    /// The latest Deck layout reported by a connected PC, if any.
    pub fn deck_layout(&self, peer: DeviceId) -> Option<crate::DeckLayout> {
        self.shared.deck.peer_layout(&peer)
    }

    /// The latest live Deck state reported by a connected PC, if any.
    pub fn deck_state(&self, peer: DeviceId) -> Option<crate::DeckState> {
        self.shared.deck.peer_state(&peer)
    }

    /// Updates this PC's Deck layout and sends it to every connected phone
    /// when this device offers `deck.actions`.
    pub async fn set_deck_layout(&self, layout: crate::DeckLayout) -> Result<()> {
        self.shared.set_deck_layout(layout).await
    }

    /// Gives phones this PC's Deck tile pictures (#490): PNGs of at most
    /// [`crate::deck_image::MAX_BYTES`] and [`crate::deck_image::MAX_SIDE`]
    /// pixels a side, named in the layout by [`crate::deck::image_id`].
    pub fn set_deck_images(&self, images: Vec<Vec<u8>>) {
        self.shared.deck.set_local_images(images);
    }

    /// The picture `id` on a connected PC's Deck tile, once this phone has it.
    pub fn deck_image(&self, peer: DeviceId, id: &str) -> Option<Vec<u8>> {
        self.shared.deck.peer_image(&peer, id).map(|png| png.to_vec())
    }

    /// Updates this PC's live Deck state and sends it to every connected phone
    /// when it changed and this device offers `deck.actions`.
    pub async fn set_deck_state(&self, state: crate::DeckState) -> Result<()> {
        self.shared.set_deck_state(state).await
    }

    /// Asks a paired PC to run the action bound to `tile` (`deck.press`).
    pub async fn deck_press(&self, peer: DeviceId, tile: String) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::press(&self.shared, &session, tile).await
    }

    /// Asks a paired PC to change its master speaker volume (`0..=100`) and/or
    /// mute state (`pc.audio.set`).
    pub async fn set_pc_audio(&self, peer: DeviceId, volume: Option<u8>, muted: Option<bool>) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::set_pc_audio(&self.shared, &session, volume, muted, false).await
    }

    /// The same for this phone's volume buttons (#643): the PC may press its
    /// own volume keys, so its volume pop-up shows.
    pub async fn set_pc_audio_by_keys(
        &self,
        peer: DeviceId,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::set_pc_audio(&self.shared, &session, volume, muted, true).await
    }

    /// Asks a paired PC to make one of its `output_devices` (by `id`) its
    /// default audio output (`pc.audio.set { output }`).
    pub async fn set_pc_audio_output(&self, peer: DeviceId, output: String) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::set_pc_audio_output(&self.shared, &session, output).await
    }

    /// Asks a paired PC to turn its Wi-Fi and/or Bluetooth on or off
    /// (`pc.radio.set`, #636).
    pub async fn set_pc_radio(
        &self,
        peer: DeviceId,
        wifi: Option<bool>,
        bluetooth: Option<bool>,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::deck::set_pc_radio(&self.shared, &session, wifi, bluetooth).await
    }

    // ---- Phone storage (PC File Explorer) ----

    /// Lists a directory on a connected phone (`storage.list`).
    pub async fn storage_list(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
    ) -> Result<Vec<crate::StorageEntry>> {
        let session = self.connected(&peer)?;
        crate::storage::list(&self.shared, &session, path.into()).await
    }

    /// Convenience alias for [`Node::storage_list`] taking `&DeviceId` and `&str`.
    pub async fn list_storage(&self, peer: &DeviceId, path: &str) -> Result<Vec<crate::StorageEntry>> {
        self.storage_list(*peer, path).await
    }

    /// Fetches a small JPEG thumbnail (<= 32 KiB, ~256 px) for a photo or video
    /// at `path` on a connected phone (`storage.thumb`). Returns
    /// [`Error::Unsupported`] when the phone does not offer `storage.thumb`.
    pub async fn storage_thumb(&self, peer: DeviceId, path: impl Into<String>) -> Result<Vec<u8>> {
        let session = self.connected(&peer)?;
        crate::storage::thumb(&self.shared, &session, path.into()).await
    }

    /// Reads a byte range `[offset, offset + length)` (or to end of file if
    /// `length` is `None`) from `path` on a connected phone (`storage.read`).
    pub async fn storage_read(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        offset: u64,
        length: Option<u64>,
    ) -> Result<(crate::StorageReadMeta, Vec<u8>)> {
        let (meta, mut recv) = self.storage_read_stream(peer, path, offset, length).await?;
        let mut buf = Vec::with_capacity((meta.length.min(16 * 1024 * 1024)) as usize);
        while let Some(chunk) = recv.read_chunk(64 * 1024).await.map_err(|_| crate::Error::Offline)? {
            if (buf.len() + chunk.len()) as u64 > meta.length {
                return Err(crate::Error::Protocol("phone sent more bytes than length".into()));
            }
            buf.extend_from_slice(&chunk);
        }
        if buf.len() as u64 != meta.length {
            return Err(crate::Error::Offline);
        }
        Ok((meta, buf))
    }

    /// Opens a ranged read stream from `path` on a connected phone
    /// (`storage.read`), returning the metadata and raw QUIC receive stream.
    pub async fn storage_read_stream(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        offset: u64,
        length: Option<u64>,
    ) -> Result<(crate::StorageReadMeta, iroh::endpoint::RecvStream)> {
        let session = self.connected(&peer)?;
        crate::storage::open_read_stream(&self.shared, &session, path.into(), offset, length).await
    }

    /// Starts copying `path` from a connected phone's shared storage into
    /// `save_dir` in the background, emitting [`NodeEvent::Transfer`] updates
    /// and allowing pause, resume, and cancel through the normal transfer
    /// controls.
    pub async fn storage_save(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        save_dir: std::path::PathBuf,
        max_size: u64,
    ) -> Result<crate::StorageSaveStarted> {
        let session = self.connected(&peer)?;
        crate::storage::start_save(&self.shared, &session, path.into(), save_dir, max_size).await
    }

    /// Active and recent background storage-save transfers, newest first.
    pub fn storage_save_transfers(&self) -> Vec<crate::Transfer> {
        self.shared.storage.lock().unwrap_or_else(|e| e.into_inner()).saves()
    }

    /// One active or recent background storage-save transfer by ID.
    pub fn storage_save_transfer(&self, id: &str) -> Option<crate::Transfer> {
        self.shared.storage.lock().unwrap_or_else(|e| e.into_inner()).save(id)
    }

    /// Uploads a local file to `path` on a connected phone (`storage.write`).
    pub async fn storage_write(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        source: &std::path::Path,
    ) -> Result<crate::StorageWriteDone> {
        self.storage_write_with_id(peer, path, source, None, None).await
    }

    /// Uploads a local file to `path` on a connected phone (`storage.write`),
    /// reusing `id` when resuming an interrupted upload.
    pub async fn storage_write_with_id(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        source: &std::path::Path,
        id: Option<String>,
        stop_after: Option<u64>,
    ) -> Result<crate::StorageWriteDone> {
        let session = self.connected(&peer)?;
        let id = id.unwrap_or_else(crate::storage::new_upload_id);
        crate::storage::write_with_id(
            &self.shared,
            &session,
            id,
            path.into(),
            crate::FileSource::Path(source.to_path_buf()),
            None,
            stop_after,
        )
        .await
    }

    /// Creates a directory at `path` on a connected phone (`storage.mkdir`).
    pub async fn storage_mkdir(&self, peer: DeviceId, path: impl Into<String>) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::storage::mkdir(&self.shared, &session, path.into()).await
    }

    /// Renames or moves `from` to `to` on a connected phone (`storage.rename`).
    /// With `replace`, a file already at `to` is replaced, as a rename on a
    /// disk does; a phone from before 0.1.7 refuses that rename instead.
    pub async fn storage_rename(
        &self,
        peer: DeviceId,
        from: impl Into<String>,
        to: impl Into<String>,
        replace: bool,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::storage::rename(&self.shared, &session, from.into(), to.into(), replace).await
    }

    /// Deletes `path` on a connected phone (`storage.delete`).
    pub async fn storage_delete(
        &self,
        peer: DeviceId,
        path: impl Into<String>,
        confirmed: bool,
    ) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::storage::delete(&self.shared, &session, path.into(), confirmed).await
    }

    /// Notifies connected PCs that have `path` open in File Explorer that its
    /// contents changed (`storage.changed`, debounced to at most once per second).
    pub async fn storage_changed(&self, path: impl Into<String>) {
        crate::storage::notify_changed(&self.shared, path.into()).await;
    }

    /// Directory paths currently watched by any connected PC (most recently
    /// listed folders).
    pub fn storage_open_folders(&self) -> Vec<String> {
        self.shared.storage.lock().unwrap_or_else(|e| e.into_inner()).open_folders_all()
    }

    // ---- Local state reported by the app ----

    /// Reports this device's battery; forwarded to connected devices.
    pub async fn update_battery(&self, battery: Battery) {
        let battery = battery.sanitized();
        let changed = {
            let mut local = self.shared.local.write().unwrap_or_else(|e| e.into_inner());
            let changed = local.battery.as_ref() != Some(&battery);
            local.battery = Some(battery.clone());
            changed
        };
        if changed && let Ok(env) = Envelope::new(types::EVENT_BATTERY, &battery) {
            self.shared.broadcast(env).await;
        }
    }

    /// Tells connected devices, and ones that connect later, that `version`
    /// of NectarLink is out on `channel` ("stable" or "nightly"), so they can
    /// check without polling themselves. Only devices that take hints get it;
    /// a hint that isn't new for its channel isn't sent again.
    pub async fn announce_update(&self, channel: String, version: String) {
        let Some(hint) = nectarlink_protocol::messages::UpdateHint { channel, version }.sanitized() else {
            return;
        };
        let new = lock(&self.shared.update_hints).insert(hint.channel.clone(), hint.version.clone()).as_ref()
            != Some(&hint.version);
        if !new {
            return;
        }
        let Ok(env) = Envelope::new(types::EVENT_UPDATE, &hint) else { return };
        for session in self.shared.live_sessions() {
            if self.shared.offers(&session.peer, nectarlink_protocol::messages::UPDATE_HINT).unwrap_or(false)
                && let Err(e) = session.send(env.clone()).await
            {
                tracing::debug!(peer = %session.peer.short(), error = %e, "update hint not sent");
            }
        }
    }

    /// Updates this device's description (e.g. after a rename). Its install
    /// ID, the install's secret, is kept apart and never sent.
    pub async fn update_device_info(&self, device: DeviceInfo) {
        let (device, install_key) = crate::identity::split_install_secret(device.sanitized());
        {
            let mut local = self.shared.local.write().unwrap_or_else(|e| e.into_inner());
            local.device = device.clone();
            if install_key.is_some() {
                local.install_key = install_key;
            }
        }
        self.shared.announce_name_on_lan();
        let update = HelloUpdate { device: Some(device), ..Default::default() };
        if let Ok(env) = Envelope::new(types::HELLO_UPDATE, &update) {
            self.shared.broadcast(env).await;
        }
        self.shared.refresh_all_capabilities();
    }

    /// Tests only (the `test-support` feature): sends `env` to a connected
    /// `peer` as it is, the way an older or misbehaving device would.
    #[cfg(feature = "test-support")]
    pub async fn send_raw(&self, peer: &DeviceId, env: Envelope) -> Result<()> {
        let session = self.shared.session(peer).ok_or(Error::NotFound)?;
        session.send(env).await
    }

    /// Updates this device's Material You seed color (`accent`, ARGB) and
    /// broadcasts it to connected peers (`hello.update`).
    pub async fn update_accent(&self, accent: Option<u32>) {
        let device = {
            let mut local = self.shared.local.write().unwrap_or_else(|e| e.into_inner());
            if local.device.accent == accent {
                return;
            }
            local.device.accent = accent;
            local.device.clone()
        };
        let update = HelloUpdate { device: Some(device), ..Default::default() };
        if let Ok(env) = Envelope::new(types::HELLO_UPDATE, &update) {
            self.shared.broadcast(env).await;
        }
    }

    /// Updates this device's power level and the capabilities it offers
    /// beyond the built-in ones (they depend on permissions and add-ons).
    /// Nothing is sent when neither changed: a phone's app calls this each
    /// time it looks at its permissions again (coming back to the front,
    /// Elevated starting or stopping), and every call sent each PC the whole
    /// capability list and Deck.
    pub async fn update_power(&self, power: PowerLevel, extra_capabilities: Vec<String>) {
        let caps = {
            let mut local = self.shared.local.write().unwrap_or_else(|e| e.into_inner());
            if local.power == power && local.extra_capabilities == extra_capabilities {
                return;
            }
            local.power = power;
            local.extra_capabilities = extra_capabilities;
            local.capabilities()
        };
        let update = HelloUpdate { power: Some(power), caps: Some(caps), ..Default::default() };
        if let Ok(env) = Envelope::new(types::HELLO_UPDATE, &update) {
            self.shared.broadcast(env).await;
        }
        self.shared.refresh_all_capabilities();
        for session in self.shared.live_sessions() {
            self.shared.send_deck(&session).await;
        }
    }

    // ---- Chat (docs/protocol/chat.md) ----

    /// Sends a note to `peer` in the chat between them (#698) and puts it on
    /// this device's timeline; returns its ID. `peer` has to be connected and
    /// offer `chat.messages`.
    pub async fn send_chat(&self, peer: DeviceId, text: String) -> Result<String> {
        use nectarlink_protocol::messages::{ChatMessage, chat};
        let note = ChatMessage { id: crate::chat::new_id(), text };
        if !note.is_valid() {
            return Err(Error::Protocol("a chat note needs text, at most 8,192 characters".into()));
        }
        if !self.shared.offers(&peer, chat::CAP)? {
            return Err(Error::Unsupported);
        }
        self.request(peer, Envelope::new(types::CHAT_MESSAGE, &note)?).await?.expect(types::OK)?;
        crate::chat::record(&self.shared, peer, false, &note.id, &note.text);
        Ok(note.id)
    }

    /// Changes the text of a note this device sent `peer`. Here at once; on
    /// `peer` if it's connected.
    pub async fn edit_chat(&self, peer: DeviceId, id: String, text: String) -> Result<()> {
        let edit = nectarlink_protocol::messages::ChatEdit { id, text };
        if !edit.is_valid() {
            return Err(Error::Protocol("a chat note needs text, at most 8,192 characters".into()));
        }
        if !self.shared.store.edit_chat_note(&peer, &crate::chat::ref_id(&edit.id), false, &edit.text)? {
            return Err(Error::NotFound);
        }
        self.shared.emit(NodeEvent::TimelineChanged);
        if let Some(session) = self.shared.session(&peer)
            && let Ok(env) = Envelope::new(types::CHAT_EDIT, &edit)
        {
            let _ = session.send(env).await;
        }
        Ok(())
    }

    /// Deletes a note in the chat with `peer`, either one's. Here at once; on
    /// `peer` if it's connected.
    pub async fn delete_chat(&self, peer: DeviceId, id: String) -> Result<()> {
        let delete = nectarlink_protocol::messages::ChatDelete { id };
        if !delete.is_valid()
            || !self.shared.store.delete_chat_note(&peer, &crate::chat::ref_id(&delete.id))?
        {
            return Err(Error::NotFound);
        }
        self.shared.emit(NodeEvent::TimelineChanged);
        if let Some(session) = self.shared.session(&peer)
            && let Ok(env) = Envelope::new(types::CHAT_DELETE, &delete)
        {
            let _ = session.send(env).await;
        }
        Ok(())
    }

    /// Whether the local chat with this device contains any notes.
    pub fn has_chat_notes(&self, peer: DeviceId) -> Result<bool> {
        self.shared.store.has_chat_notes(&peer)
    }

    /// Clears local notes in the chat with this device.
    pub fn clear_chat_notes(&self, peer: DeviceId) -> Result<()> {
        if self.shared.store.clear_chat_notes(&peer)? > 0 {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        Ok(())
    }

    /// Sets the local age limit for chat notes and immediately applies it.
    /// Zero disables this limit.
    pub fn set_chat_retention_days(&self, days: u32) -> Result<()> {
        if self.shared.store.set_chat_retention_days(days, crate::now_unix())? > 0 {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        Ok(())
    }

    /// Expires local notes even when no new timeline entry is recorded.
    pub fn purge_chat_notes(&self) -> Result<()> {
        if self.shared.store.purge_chat_notes(crate::now_unix())? > 0 {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        Ok(())
    }

    /// How many chat notes keeping them `days` days would delete now, in
    /// every chat on this device. Zero for `0` (no age limit).
    pub fn chat_notes_older_than(&self, days: u32) -> Result<u64> {
        self.shared.store.count_chat_notes_older_than(days, crate::now_unix())
    }

    // ---- Timeline ----

    /// Returns the current retention policy for the local timeline.
    pub fn timeline_retention(&self) -> Result<crate::TimelineRetention> {
        self.shared.store.timeline_retention()
    }

    /// Sets the retention policy for the local timeline and runs auto-purge immediately.
    pub fn set_timeline_retention(&self, retention: crate::TimelineRetention) -> Result<()> {
        self.shared.store.set_timeline_retention(retention, crate::now_unix())?;
        self.shared.emit(NodeEvent::TimelineChanged);
        Ok(())
    }

    /// Queries one page of the local timeline, resolving linked clipboard items
    /// in memory without duplicating clip content in SQLite.
    pub fn timeline_page(&self, query: &crate::TimelineQuery) -> Result<crate::TimelinePage> {
        let matching_clip_refs: Vec<String> = match query.search.as_deref().map(str::trim) {
            Some(q) if !q.is_empty() => {
                self.shared.clipboard_history.list(Some(q)).into_iter().map(|c| c.id).collect()
            }
            _ => Vec::new(),
        };
        let mut page = self.shared.store.query_timeline(query, &matching_clip_refs)?;
        for entry in &mut page.entries {
            self.resolve_timeline_clip(entry);
            Self::resolve_timeline_link(entry);
        }
        Ok(page)
    }

    /// Records a custom local timeline entry (e.g. a saved mirror screenshot or
    /// mirror video recording) and emits [`NodeEvent::TimelineChanged`].
    #[allow(clippy::too_many_arguments)]
    pub fn record_timeline(
        &self,
        kind: crate::TimelineKind,
        peer: DeviceId,
        incoming: bool,
        title: String,
        detail: String,
        target: String,
        size_bytes: u64,
        duration_secs: u64,
        ref_id: Option<String>,
    ) -> Option<i64> {
        self.shared.record_timeline(crate::timeline::NewTimelineEntry {
            kind,
            device_id: peer,
            device_name: self.shared.peer_name(&peer),
            incoming,
            timestamp: crate::now_unix(),
            title,
            detail,
            target,
            size_bytes,
            duration_secs,
            ref_id,
        })
    }

    /// Updates a timeline entry matching `ref_id` (e.g. when a photo or voice
    /// recording finishes post-processing into its final destination).
    pub fn update_timeline_by_ref(
        &self,
        ref_id: &str,
        kind: crate::TimelineKind,
        title: &str,
        detail: &str,
        target: &str,
        size_bytes: u64,
    ) -> bool {
        let updated = self
            .shared
            .store
            .update_timeline_by_ref(ref_id, kind, title, detail, target, size_bytes)
            .unwrap_or(false);
        if updated {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        updated
    }

    /// Removes a timeline entry matching `ref_id` (e.g. private photo preview fetches).
    pub fn delete_timeline_by_ref(&self, ref_id: &str) -> bool {
        let deleted = self.shared.store.delete_timeline_by_ref(ref_id).unwrap_or(false);
        if deleted {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        deleted
    }

    /// Removes one entry from the local timeline by row ID.
    pub fn delete_timeline_entry(&self, id: i64) -> Result<bool> {
        let deleted = self.shared.store.delete_timeline(id)?;
        if deleted {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        Ok(deleted)
    }

    /// Clears all entries from the local timeline.
    pub fn clear_timeline(&self) -> Result<usize> {
        let removed = self.shared.store.clear_timeline()?;
        if removed > 0 {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        Ok(removed)
    }

    // ---- Data retention & privacy ----

    /// Returns current item/byte counts and retention settings across local history and caches.
    pub fn data_retention_counts(&self) -> DataRetentionCounts {
        let (clip_count, clip_bytes) = self.shared.clipboard_history.count_and_bytes();
        let timeline_items = self.shared.store.timeline_total_count().unwrap_or(0);
        let timeline_retention_days = self
            .shared
            .store
            .timeline_retention()
            .map(|r| r.max_days)
            .unwrap_or(crate::DEFAULT_TIMELINE_MAX_DAYS);
        let (chat_threads, chat_messages) = self.shared.store.chat_cache_counts().unwrap_or((0, 0));
        let received_file_records =
            self.shared.store.timeline_count_by_kind(crate::TimelineKind::File).unwrap_or(0);
        DataRetentionCounts {
            clipboard_items: u32::try_from(clip_count).unwrap_or(u32::MAX),
            clipboard_bytes: clip_bytes,
            timeline_items,
            timeline_retention_days,
            chat_threads,
            chat_messages,
            received_file_records,
        }
    }

    /// Clears all locally cached `MessagingStyle` chat threads and messages.
    pub fn clear_message_cache(&self) -> Result<()> {
        let removed = self.shared.store.clear_chat_threads()?;
        if removed > 0
            && let Ok(peers) = self.shared.store.list_peers()
        {
            for peer in peers {
                self.shared.emit(NodeEvent::SmsChanged { device: peer.id, thread: None });
            }
        }
        Ok(())
    }

    /// Clears all file transfer records (`TimelineKind::File`) from the local timeline
    /// without deleting downloaded files on disk.
    pub fn clear_received_file_history(&self) -> Result<()> {
        let removed = self.shared.store.delete_timeline_kind(crate::TimelineKind::File)?;
        if removed > 0 {
            self.shared.emit(NodeEvent::TimelineChanged);
        }
        Ok(())
    }

    /// Wipes all local history and caches (encrypted clipboard history + image files,
    /// timeline entries, and `MessagingStyle` conversation cache) while preserving
    /// device identity, paired devices, per-device feature toggles, and the outgoing send queue.
    pub fn clear_all_local_data(&self) -> Result<()> {
        self.shared.clipboard_history.clear()?;
        *self.shared.last_clip_suggestion.lock().unwrap_or_else(|e| e.into_inner()) = None;
        lock(&self.shared.notification_history).clear();
        self.shared.notifications.clear_all();
        self.shared.store.clear_all_history_and_cache()?;
        // Files waiting to send stay: they're only references, and the user
        // chose to send them. What's copied or linked goes with everything else.
        self.shared.store.remove_queue_items_of_kinds(&[
            crate::QueueKind::Clipboard,
            crate::QueueKind::ClipboardImage,
            crate::QueueKind::Link,
            crate::QueueKind::TaskNotify,
        ])?;
        self.shared.emit(NodeEvent::QueueChanged);
        self.shared.emit(NodeEvent::ClipboardHistoryChanged);
        self.shared.emit(NodeEvent::TimelineChanged);
        if let Ok(peers) = self.shared.store.list_peers() {
            for peer in peers {
                self.shared.emit(NodeEvent::SmsChanged { device: peer.id, thread: None });
            }
        }
        Ok(())
    }

    fn resolve_timeline_clip(&self, entry: &mut crate::TimelineEntry) {
        if entry.kind != crate::TimelineKind::Clip {
            return;
        }
        if let Some(ref_id) = entry.ref_id.as_deref()
            && let Some(clip) = self.shared.clipboard_history.entry(ref_id)
        {
            entry.clip_available = true;
            match clip.kind {
                crate::ClipboardItemKind::Text => {
                    entry.title = clip.text;
                    entry.detail = "text".into();
                }
                crate::ClipboardItemKind::Image => {
                    entry.title = "Image clip".into();
                    entry.detail = clip.mime.unwrap_or_else(|| "image/png".into());
                    if let Some((mime, bytes)) = self.shared.clipboard_history.image_bytes(ref_id) {
                        entry.image_data_url = Some(crate::timeline::encode_data_url(&mime, &bytes));
                    }
                }
            }
        } else {
            entry.clip_available = false;
            if entry.title.is_empty() {
                entry.title =
                    if entry.detail.contains("image") { "Image clip".into() } else { "Text clip".into() };
            }
        }
    }

    fn resolve_timeline_link(entry: &mut crate::TimelineEntry) {
        if entry.kind != crate::TimelineKind::Link {
            return;
        }
        let raw_url = if !entry.target.is_empty() {
            entry.target.clone()
        } else if !entry.title.is_empty() {
            entry.title.clone()
        } else {
            return;
        };
        let lower = raw_url.chars().take(8).collect::<String>().to_ascii_lowercase();
        let is_uri =
            lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("geo:");
        if !is_uri {
            return;
        }
        let title_lower = entry.title.chars().take(8).collect::<String>().to_ascii_lowercase();
        let title_is_raw_uri = entry.title.is_empty()
            || entry.title == raw_url
            || title_lower.starts_with("http://")
            || title_lower.starts_with("https://")
            || title_lower.starts_with("geo:");
        if title_is_raw_uri {
            let (friendly_title, detail) = crate::handoff::timeline_link_title_and_detail(&raw_url, None);
            entry.title = friendly_title;
            entry.detail = detail;
        } else if entry.detail != raw_url {
            entry.detail = raw_url;
        }
    }

    // ---- Connection Doctor diagnostics ----

    /// Returns LAN mDNS sighting and consecutive dial failure diagnostics for `peer`.
    pub fn peer_diagnostics(&self, peer: &DeviceId) -> PeerDiagnostics {
        let (mdns_seen_ago_secs, mdns_addrs) = match lock(&self.shared.lan_seen).get(peer) {
            Some((seen_at, addrs)) => (Some(seen_at.elapsed().as_secs()), addrs.clone()),
            None => (None, Vec::new()),
        };
        let dial_failures = lock(&self.shared.dial_failures).get(peer).copied().unwrap_or(0);
        let declined_by_peer = lock(&self.shared.declined_by_peer).contains(peer);
        let gateways = self.shared.default_gateways();
        let seen_at = lock(&self.shared.router_peers).get(peer).copied();
        let is_router = crate::session::is_peer_router(&mdns_addrs, seen_at.as_ref(), &gateways);
        PeerDiagnostics { mdns_seen_ago_secs, mdns_addrs, dial_failures, declined_by_peer, is_router }
    }

    /// Records a LAN discovery sighting for `peer` (e.g. from mDNS or LocalSend).
    pub fn record_lan_sighting(&self, peer: DeviceId, addrs: Vec<SocketAddr>) {
        let now = std::time::Instant::now();
        remember_sighting(&mut lock(&self.shared.lan_seen), peer, (now, addrs), |(at, _)| *at);
        remember_sighting(&mut lock(&self.shared.lan_heard), peer, now, |at| *at);
    }

    /// Increments the consecutive dial failure counter for `peer`.
    pub fn record_dial_failure(&self, peer: DeviceId) {
        *lock(&self.shared.dial_failures).entry(peer).or_insert(0) += 1;
    }
}

/// Per-peer discovery and connection diagnostics for the Connection Doctor.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PeerDiagnostics {
    /// Seconds since this peer was last seen announcing itself on LAN mDNS, if seen in this session.
    pub mdns_seen_ago_secs: Option<u64>,
    /// Last LAN IP/port addresses announced by this peer over mDNS.
    pub mdns_addrs: Vec<SocketAddr>,
    /// Consecutive dials since the peer last connected that didn't reach it
    /// directly (no answer, or no direct path).
    pub dial_failures: u32,
    /// The peer's last answer to a dial was that reconnecting to this device
    /// is off on it.
    #[serde(default)]
    pub declined_by_peer: bool,
    /// The peer is this device's router right now: this device is on its
    /// hotspot, so no router in between can be keeping them apart.
    #[serde(default)]
    pub is_router: bool,
}

/// Summary of locally stored history and cache counts for the Privacy & Data settings UI.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DataRetentionCounts {
    pub clipboard_items: u32,
    pub clipboard_bytes: u64,
    pub timeline_items: u32,
    pub timeline_retention_days: u32,
    pub chat_threads: u32,
    pub chat_messages: u32,
    pub received_file_records: u32,
}

const PORT_FILE: &str = "port";
/// Retrying the saved ports: 5 × 200 ms.
const PORT_RETRIES: usize = 5;
const PORT_RETRY_DELAY: Duration = Duration::from_millis(200);

/// The UDP ports the endpoint listens on, remembered across restarts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ports {
    v4: u16,
    /// None where the machine has no IPv6.
    v6: Option<u16>,
}

impl Ports {
    /// Reads "<v4> [<v6>]".
    fn load(dir: &std::path::Path) -> Option<Ports> {
        let text = std::fs::read_to_string(dir.join(PORT_FILE)).ok()?;
        let mut parts = text.split_whitespace().map(str::parse::<u16>);
        let v4 = parts.next()?.ok().filter(|p| *p != 0)?;
        let v6 = parts.next().and_then(Result::ok).filter(|p| *p != 0);
        Some(Ports { v4, v6 })
    }

    fn of(bound: &[SocketAddr]) -> Option<Ports> {
        let v4 = bound.iter().find(|a| a.is_ipv4() && a.ip().is_unspecified())?.port();
        let v6 = bound.iter().find(|a| a.is_ipv6() && a.ip().is_unspecified()).map(SocketAddr::port);
        Some(Ports { v4, v6 })
    }

    fn save(self, dir: &std::path::Path) {
        let text = match self.v6 {
            Some(v6) => format!("{} {v6}", self.v4),
            None => self.v4.to_string(),
        };
        if let Err(e) = std::fs::write(dir.join(PORT_FILE), text) {
            tracing::warn!(error = %e, "can't remember the ports");
        }
    }
}

/// Binds the endpoint on `ports`, or any free ports.
async fn bind_endpoint(
    config: &NodeConfig,
    secret: iroh::SecretKey,
    ports: Option<Ports>,
    relay_map: RelayMap,
    proxy: Option<&url::Url>,
    #[cfg(feature = "test-support")] pin_first_path: Option<Arc<std::sync::atomic::AtomicBool>>,
) -> Result<Endpoint> {
    let tuning = config.transport;
    let controller: std::sync::Arc<dyn iroh::endpoint::ControllerFactory + Send + Sync> = match tuning
        .congestion
    {
        crate::config::Congestion::Cubic => {
            std::sync::Arc::new(noq_proto::congestion::CubicConfig::default())
        }
        crate::config::Congestion::Bbr3 => std::sync::Arc::new(noq_proto::congestion::Bbr3Config::default()),
        crate::config::Congestion::NewReno => {
            std::sync::Arc::new(noq_proto::congestion::NewRenoConfig::default())
        }
    };
    tracing::info!(
        congestion = ?tuning.congestion,
        stream_window = tuning.stream_window,
        connection_window = tuning.connection_window,
        "transport"
    );
    let transport = QuicTransportConfig::builder()
        .keep_alive_interval(KEEP_ALIVE_INTERVAL)
        .max_idle_timeout(Some(IDLE_TIMEOUT.try_into().expect("the idle timeout fits a QUIC varint")))
        .stream_receive_window(VarInt::from_u32(tuning.stream_window))
        .receive_window(VarInt::from_u32(tuning.connection_window))
        .send_window(u64::from(tuning.connection_window))
        .congestion_controller_factory(controller)
        .build();
    let mut builder = Endpoint::builder(presets::Minimal)
        // Hybrid post-quantum key exchange first (src/tls.rs).
        .crypto_provider(crate::tls::provider())
        .secret_key(secret)
        .alpns(vec![ALPN_SESSION.to_vec(), ALPN_PAIR.to_vec()])
        // Keep a relay transport even in LAN mode, so it can be enabled later.
        .relay_mode(RelayMode::Custom(relay_map))
        .transport_config(transport);
    if let Some(proxy) = proxy {
        builder = builder.proxy_url(proxy.clone());
    }
    #[cfg(feature = "test-support")]
    if let Some(pinned) = pin_first_path {
        builder = builder.path_selector(std::sync::Arc::new(crate::test_support::PinFirstPath::new(pinned)));
    }
    if !config.away_mode || ports.is_some() {
        builder = builder.clear_ip_transports();
    }
    #[cfg(target_os = "linux")]
    if let Some(name) = config.network_interface.as_deref().filter(|name| !name.is_empty()) {
        builder = crate::direct_network::bind_lan_interface(builder, name, config.away_mode)?;
    }
    if !config.away_mode {
        let v4_port = ports.map_or(0, |p| p.v4);
        builder = builder
            .portmapper_config(PortmapperConfig::Disabled)
            .bind_addr(SocketAddr::from(([0, 0, 0, 0], v4_port)))
            .map_err(crate::error::net)?;
    } else if let Some(ports) = ports {
        builder = builder.bind_addr(SocketAddr::from(([0, 0, 0, 0], ports.v4))).map_err(crate::error::net)?;
        if let Some(v6) = ports.v6 {
            builder = builder.bind_addr(SocketAddr::from(([0u16; 8], v6))).map_err(crate::error::net)?;
        }
    }
    builder.bind().await.map_err(crate::error::net)
}

/// Whether going from the addresses `seen` at the last network change to
/// `now` only added some: every address seen is still there and at least one
/// is new. Nothing seen yet, or the same addresses (a resume from sleep),
/// doesn't count, so those changes still check their sessions.
fn only_added(seen: Option<&[netdev::ipnet::IpNet]>, now: &[netdev::ipnet::IpNet]) -> bool {
    let Some(seen) = seen else { return false };
    let addrs = |nets: &[netdev::ipnet::IpNet]| {
        nets.iter().map(|n| n.addr()).collect::<std::collections::BTreeSet<_>>()
    };
    let (seen, now) = (addrs(seen), addrs(now));
    seen.is_subset(&now) && now.len() > seen.len()
}

/// Whether every device in `paths` (one entry per auto-reconnecting paired
/// device, `None` while it's offline) is connected over a local path.
fn all_local(paths: &[Option<ConnectionPath>]) -> bool {
    !paths.is_empty()
        && paths.iter().all(|path| {
            matches!(
                path,
                Some(
                    ConnectionPath::Lan
                        | ConnectionPath::Usb
                        | ConnectionPath::UsbNetwork
                        | ConnectionPath::Bluetooth
                )
            )
        })
}

/// Reconciles the live relay map with [`Shared::relays_to_check`]. The
/// caller holds `away_switch`.
async fn apply_relays(shared: &Shared) -> bool {
    let desired = shared.relays_to_check();
    let mut changed = false;
    for config in desired.relays::<Vec<_>>() {
        if !shared.relay_map.contains(&config.url) {
            shared.endpoint.insert_relay(config.url.clone(), config).await;
            changed = true;
        }
    }
    for url in shared.relay_map.urls::<Vec<_>>() {
        if !desired.contains(&url) {
            shared.endpoint.remove_relay(&url).await;
            changed = true;
        }
    }
    changed
}

/// Keeps the relay map in line with [`Shared::relays_to_check`] as devices
/// connect, move between paths or drop, and as iroh picks a home relay.
/// Changing the map only changes what iroh's network checks probe: sessions
/// and their paths stay as they are.
fn watch_relay_scope(shared: &Arc<Shared>) {
    let weak = Arc::downgrade(shared);
    let wake = shared.relay_scope.clone();
    let cancel = shared.cancel.child_token();
    let mut home = shared.endpoint.home_relay_status();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = wake.notified() => {}
                changed = home.updated() => if changed.is_err() { return },
                _ = cancel.cancelled() => return,
            }
            let Some(shared) = weak.upgrade() else { return };
            let _one_at_a_time = shared.away_switch.lock().await;
            if apply_relays(&shared).await {
                tracing::debug!(relays = shared.relay_map.len(), "relays to check updated");
            }
        }
    });
}

/// Brings relays and internet lookups in line with Away mode, while running.
/// Off, nothing is published or looked up and no relay is picked or used. iroh
/// keeps its idle connection to the current home relay until the endpoint
/// closes (`handle_net_report_report` holds on to it), which needs a restart.
async fn apply_internet_services(shared: &Arc<Shared>) {
    let _one_at_a_time = shared.away_switch.lock().await;
    let on = shared.internet_on();
    apply_relays(shared).await;
    if shared.usb_only() {
        stop_lan_discovery(shared);
    } else if shared.lan_wanted.load(std::sync::atomic::Ordering::Relaxed)
        && lock(&shared.lan_discovery).is_none()
        && let Err(e) = start_lan_discovery(shared)
    {
        tracing::warn!(error = %e, "LAN discovery isn't available yet; trying again");
        retry_lan_discovery(shared);
    }
    let lookups = {
        let _switch = lock(&shared.mdns_switch);
        if lock(&shared.lan_discovery).is_some() {
            // Swapping mDNS clears the lookups and puts back what Away mode allows.
            let (_, cadence) = shared.desired_mdns_cadence();
            install_mdns_locked(shared, cadence, false)
        } else {
            shared.endpoint.address_lookup().map_err(crate::error::net).and_then(|lookups| {
                lookups.clear();
                lookups.add(shared.memory.clone());
                restore_internet_lookups(shared)
            })
        }
    };
    if let Err(e) = lookups {
        tracing::warn!(error = %e, "can't update address lookups");
    }
    shared.endpoint.network_change().await;
    tracing::info!(on, "internet services updated");
    if on {
        shared.nudge_reconnect();
    }
}

/// Stops mDNS, leaving only the lookups that need no network. Nearby devices
/// are forgotten: nothing keeps them fresh any more.
fn stop_lan_discovery(shared: &Arc<Shared>) {
    let _switch = lock(&shared.mdns_switch);
    let Some((cancel, _)) = lock(&shared.lan_discovery).take() else { return };
    cancel.cancel();
    let gone: Vec<DeviceId> = lock(&shared.discovered).drain().map(|(id, _)| id).collect();
    for id in gone {
        shared.emit(NodeEvent::DiscoveryExpired(id));
    }
    shared.endpoint.set_user_data_for_address_lookup(None);
}

/// mDNS, telling the LAN check what it finds while a device is being looked
/// up. The library tells its subscribers only about devices nobody was
/// looking up, so a paired device found while it was being dialed (right
/// after a restart) never counted as on this network, and a home network
/// numbered outside the private ranges refused it (#131).
struct SeenOnLan<T> {
    inner: T,
    seen: Arc<dyn Fn(&iroh::address_lookup::EndpointInfo) + Send + Sync>,
}

impl<T: std::fmt::Debug> std::fmt::Debug for SeenOnLan<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SeenOnLan").field(&self.inner).finish()
    }
}

impl<T: iroh::address_lookup::AddressLookup> iroh::address_lookup::AddressLookup for SeenOnLan<T> {
    fn publish(&self, data: &iroh::address_lookup::EndpointData) {
        self.inner.publish(data);
    }

    fn resolve(
        &self,
        endpoint_id: iroh::EndpointId,
    ) -> Option<
        n0_future::boxed::BoxStream<
            std::result::Result<iroh::address_lookup::Item, iroh::address_lookup::Error>,
        >,
    > {
        use n0_future::StreamExt;
        let seen = Arc::clone(&self.seen);
        let found = self.inner.resolve(endpoint_id)?;
        Some(Box::pin(found.inspect(move |item| {
            if let Ok(item) = item {
                seen(item.endpoint_info());
            }
        })))
    }
}

/// Notes that `info` was seen over mDNS here, so its addresses count as this network's.
fn record_mdns_sighting(shared: &Shared, info: &iroh::address_lookup::EndpointInfo) -> DeviceId {
    let id = crate::device_id(&info.endpoint_id);
    let addrs: Vec<SocketAddr> = info.ip_addrs().copied().collect();
    remember_sighting(&mut lock(&shared.lan_seen), id, (std::time::Instant::now(), addrs), |(at, _)| *at);
    id
}

/// Most devices whose LAN sightings are kept. Anything on the network can
/// announce itself under a new ID; the paired ones announce again and again,
/// so the one heard from longest ago goes first.
const MAX_LAN_SIGHTINGS: usize = 256;

/// Keeps `value` as `id`'s latest sighting in `map`, letting the oldest go
/// once [`MAX_LAN_SIGHTINGS`] devices are kept.
fn remember_sighting<V>(
    map: &mut HashMap<DeviceId, V>,
    id: DeviceId,
    value: V,
    at: impl Fn(&V) -> std::time::Instant,
) {
    if !map.contains_key(&id)
        && map.len() >= MAX_LAN_SIGHTINGS
        && let Some(oldest) = map.iter().min_by_key(|(_, v)| at(v)).map(|(peer, _)| *peer)
    {
        map.remove(&oldest);
    }
    map.insert(id, value);
}

/// Announces this device on the LAN and watches for others.
/// Tries to start LAN discovery again, waiting longer each time, until it
/// runs or the node stops (#466). One task at a time.
fn retry_lan_discovery(shared: &Arc<Shared>) {
    use std::sync::atomic::Ordering::AcqRel;
    if shared.lan_retrying.swap(true, AcqRel) {
        return;
    }
    let weak = Arc::downgrade(shared);
    let cancel = shared.cancel.clone();
    shared.runtime.spawn(async move {
        let mut wait = Duration::from_secs(2);
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(wait) => {}
            }
            let Some(shared) = weak.upgrade() else { break };
            if lock(&shared.lan_discovery).is_some() || shared.usb_only() {
                break; // A network change started it meanwhile, or only the cable is wanted.
            }
            match start_lan_discovery(&shared) {
                Ok(()) => {
                    tracing::info!("LAN discovery started");
                    break;
                }
                Err(e) => tracing::debug!(error = %e, "LAN discovery still isn't available"),
            }
            wait = (wait * 2).min(Duration::from_secs(60));
        }
        if let Some(shared) = weak.upgrade() {
            shared.lan_retrying.store(false, std::sync::atomic::Ordering::Release);
        }
    });
}

fn start_lan_discovery(shared: &Arc<Shared>) -> Result<()> {
    {
        let _switch = lock(&shared.mdns_switch);
        let (_, cadence) = shared.desired_mdns_cadence();
        install_mdns_locked(shared, cadence, false)?;
    }
    // The name goes out only while nearby pairing can use it.
    shared.announce_name_on_lan();
    Ok(())
}

/// `name` as mDNS can carry it, cut short to fit if it's too long.
fn lan_name(name: &str) -> Option<UserData> {
    let mut announced = name.to_owned();
    while announced.len() > UserData::MAX_LENGTH {
        announced.pop();
    }
    UserData::try_from(announced).ok()
}

/// Updates the running mDNS instance's cadence if LAN discovery is active and
/// the desired cadence changed. No-op without LAN discovery.
fn apply_mdns_cadence(shared: &Arc<Shared>, clear_discovered: bool) -> Result<()> {
    let _switch = lock(&shared.mdns_switch);
    let (fast, target) = shared.desired_mdns_cadence();
    let current = lock(&shared.lan_discovery).as_ref().map(|(_, c)| *c);
    if current.is_none_or(|c| c == target) {
        return Ok(());
    }
    let _runtime = shared.runtime.enter();
    install_mdns_locked(shared, target, clear_discovered && fast)
}

/// Starts mDNS with `cadence`, in place of the one running. iroh can't drop a
/// single address lookup, so a swap clears them all and puts the others back.
/// Callers must hold `shared.mdns_switch` and be inside `shared.runtime`.
fn install_mdns_locked(shared: &Arc<Shared>, cadence: Duration, clear_discovered: bool) -> Result<()> {
    let builder = MdnsAddressLookup::builder().service_name("nectarlink").discovery_cadence(cadence);
    // Every LAN interface, not just the one the OS picks for multicast, which
    // on a PC is often a Hyper-V, WSL or VPN adapter (#148).
    #[cfg(not(target_os = "android"))]
    let builder = builder.multicast_interfaces(is_mdns_interface);
    // A phone only uses the addresses the app names: while it shares mobile
    // data through its hotspot or tethering, the OS would pick mobile data,
    // where mDNS only wakes the radio and no PC hears it. Otherwise the app
    // names none and the OS picks Wi-Fi or Ethernet, as it always did.
    #[cfg(target_os = "android")]
    let builder = {
        let named = shared.mdns_addresses.clone();
        builder.multicast_interfaces(move |ip| named.read().unwrap_or_else(|e| e.into_inner()).contains(&ip))
    };
    let mdns = builder.build(shared.endpoint.id()).map_err(|e| crate::error::net_chain(&e))?;
    let lookups = shared.endpoint.address_lookup().map_err(crate::error::net)?;
    let cancel = shared.cancel.child_token();
    let previous = lock(&shared.lan_discovery).replace((cancel.clone(), cadence));
    let replacing = previous.is_some();
    if let Some((old, _)) = previous {
        old.cancel();
        lookups.clear();
        lookups.add(shared.memory.clone());
        // A nearby list just opened: start it fresh rather than keep what the
        // old mDNS saw, which will never expire now.
        if clear_discovered {
            let gone: Vec<DeviceId> = lock(&shared.discovered).drain().map(|(id, _)| id).collect();
            for id in gone {
                shared.emit(NodeEvent::DiscoveryExpired(id));
            }
        }
    }
    let recorder = Arc::downgrade(shared);
    lookups.add(SeenOnLan {
        inner: mdns.clone(),
        seen: Arc::new(move |info| {
            if let Some(shared) = recorder.upgrade() {
                record_mdns_sighting(&shared, info);
            }
        }),
    });

    let weak = Arc::downgrade(shared);
    tokio::spawn(async move {
        use n0_future::StreamExt;
        let mut events = mdns.subscribe().await;
        loop {
            let event = tokio::select! {
                _ = cancel.cancelled() => return,
                event = events.next() => match event { Some(e) => e, None => return },
            };
            let Some(shared) = weak.upgrade() else { return };
            match event {
                DiscoveryEvent::Discovered { endpoint_info, .. } => {
                    let id = record_mdns_sighting(&shared, &endpoint_info);
                    if shared.store.is_paired(&id).unwrap_or(false) {
                        shared.wake_supervisor(&id);
                        continue;
                    }
                    shared.lan_device_seen(id, endpoint_info.user_data().map(|d| d.to_string()));
                }
                DiscoveryEvent::Heard { endpoint_id } => {
                    let id = crate::device_id(&endpoint_id);
                    remember_sighting(&mut lock(&shared.lan_heard), id, std::time::Instant::now(), |at| *at);
                }
                DiscoveryEvent::Expired { endpoint_id } => {
                    let id = crate::device_id(&endpoint_id);
                    if shared.usb_peer_addr(&id).is_none() && lock(&shared.discovered).remove(&id).is_some() {
                        shared.emit(NodeEvent::DiscoveryExpired(id));
                    }
                }
                _ => {}
            }
        }
    });
    // A failed internet lookup must not leave the replacement mDNS task absent.
    if replacing {
        restore_internet_lookups(shared)?;
    }
    Ok(())
}

/// Whether mDNS should run on the interface with this address: anything but
/// loopback, link-local (no DHCP lease) and Tailscale, which carries no
/// multicast. Public-numbered LANs stay in (#131).
#[cfg(not(target_os = "android"))]
fn is_mdns_interface(ip: std::net::Ipv4Addr) -> bool {
    !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_unspecified()
        && !crate::session::is_tailnet_ip(std::net::IpAddr::V4(ip))
        && carries_multicast(ip)
}

/// On Linux, also leave out interfaces without the MULTICAST flag, such as
/// WireGuard and other point-to-point tunnels: every mDNS send on them fails
/// (WireGuard answers ENOKEY), and swarm-discovery logs an error for each one
/// on every round.
#[cfg(target_os = "linux")]
fn carries_multicast(ip: std::net::Ipv4Addr) -> bool {
    interface_carries_multicast(ip, &netdev::get_interfaces())
}

#[cfg(all(not(target_os = "linux"), not(target_os = "android")))]
fn carries_multicast(_ip: std::net::Ipv4Addr) -> bool {
    true
}

/// An address no interface reports (it may just have gone away) stays in, as
/// before this check.
#[cfg(target_os = "linux")]
fn interface_carries_multicast(ip: std::net::Ipv4Addr, interfaces: &[netdev::Interface]) -> bool {
    interfaces
        .iter()
        .find(|nic| nic.ipv4.iter().any(|net| net.addr() == ip))
        .is_none_or(netdev::Interface::is_multicast)
}

#[cfg(all(test, target_os = "linux"))]
mod mdns_interface_tests {
    use super::interface_carries_multicast;
    use std::net::Ipv4Addr;

    fn nic(addr: Ipv4Addr, flags: libc::c_int) -> netdev::Interface {
        let mut nic = netdev::Interface::dummy();
        nic.ipv4 = vec![netdev::ipnet::Ipv4Net::new(addr, 24).unwrap()];
        nic.flags = flags as u32;
        nic
    }

    #[test]
    fn point_to_point_tunnels_without_multicast_are_left_out() {
        let lan = Ipv4Addr::new(192, 168, 0, 222);
        let wireguard = Ipv4Addr::new(10, 99, 99, 132);
        let interfaces = [
            nic(lan, libc::IFF_UP | libc::IFF_BROADCAST | libc::IFF_MULTICAST | libc::IFF_RUNNING),
            nic(wireguard, libc::IFF_UP | libc::IFF_POINTOPOINT | libc::IFF_NOARP | libc::IFF_RUNNING),
        ];
        assert!(interface_carries_multicast(lan, &interfaces));
        assert!(!interface_carries_multicast(wireguard, &interfaces));
    }

    #[test]
    fn unknown_addresses_stay_in() {
        assert!(interface_carries_multicast(Ipv4Addr::new(10, 0, 0, 5), &[]));
    }
}

/// Adds the internet lookups Away mode uses. The home relay publisher is
/// made once and put back as it is each time the lookups are rebuilt (on
/// every mDNS pace change, so every screen on and off on a phone): a new one
/// would publish again at once and forget how long to wait after failures.
fn add_internet_lookups(shared: &Shared) -> Result<()> {
    use iroh::address_lookup::AddressLookupBuilder;
    let endpoint = &shared.endpoint;
    let lookups = endpoint.address_lookup().map_err(crate::error::net)?;
    let publisher = {
        let mut slot = lock(&shared.pkarr);
        match slot.as_ref() {
            Some(publisher) => Arc::clone(publisher),
            None => Arc::clone(slot.insert(Arc::new(crate::pkarr::Publisher::new(endpoint)?))),
        }
    };
    lookups.add(publisher);
    lookups.add(PkarrResolver::n0_dns().into_address_lookup(endpoint).map_err(crate::error::net)?);
    lookups.add(DnsAddressLookup::n0_dns().into_address_lookup(endpoint).map_err(crate::error::net)?);
    Ok(())
}

/// After the lookups were cleared: puts the internet ones back while they're
/// on, and otherwise stops publishing the home relay.
fn restore_internet_lookups(shared: &Shared) -> Result<()> {
    if shared.internet_on() {
        add_internet_lookups(shared)
    } else {
        lock(&shared.pkarr).take();
        Ok(())
    }
}

/// Waits until `check` returns `Some`, checking again each time `notify` wakes
/// its waiters, and gives up (`None`) at `deadline` or on `cancel`.
///
/// The wake-up is registered before each check, so a `notify_waiters` that
/// lands between a failed check and the wait is not lost.
pub(crate) async fn wait_until_notified<T>(
    notify: &Notify,
    deadline: tokio::time::Instant,
    cancel: &CancellationToken,
    mut check: impl FnMut() -> Option<T>,
) -> Option<T> {
    loop {
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if let Some(found) = check() {
            return Some(found);
        }
        if tokio::time::Instant::now() >= deadline {
            return None;
        }
        tokio::select! {
            () = &mut notified => {}
            () = cancel.cancelled() => return None,
            () = tokio::time::sleep_until(deadline) => {}
        }
    }
}

struct ActivePeerQueueGuard {
    weak: Weak<Shared>,
    peer: DeviceId,
    lane: crate::store::QueueLane,
}

impl Drop for ActivePeerQueueGuard {
    fn drop(&mut self) {
        if let Some(shared) = self.weak.upgrade() {
            lock(&shared.queue_active_peers).remove(&(self.peer, self.lane));
            if shared.session(&self.peer).is_some()
                && shared.store.has_active_queue_for_peer(&self.peer).unwrap_or(false)
            {
                shared.queue_notify.notify_waiters();
            }
        }
    }
}

/// Deletes clipboard history clips as they pass the age limit, and their
/// Timeline rows. It sleeps until the oldest unpinned clip is due, and is woken
/// when a clip is saved or the limits change. The hour cap only bounds how late
/// it can be after the PC or phone sleeps; there's no steady tick.
fn run_clipboard_expiry(owner: Weak<Shared>, wake: Arc<Notify>, cancel: CancellationToken) {
    const IDLE: Duration = Duration::from_secs(3600);
    tokio::spawn(async move {
        loop {
            let wait = {
                let Some(shared) = owner.upgrade() else { break };
                shared.clipboard_history.next_expiry().map_or(IDLE, |at| {
                    let secs = at.saturating_sub(crate::now_unix()).clamp(1, IDLE.as_secs() as i64);
                    Duration::from_secs(secs as u64)
                })
            };
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = wake.notified() => continue,
                _ = tokio::time::sleep(wait) => {}
            }
            let Some(shared) = owner.upgrade() else { break };
            let _ = tokio::task::spawn_blocking(move || {
                if let Ok(removed) = shared.clipboard_history.prune() {
                    shared.notify_clipboard_pruned(removed);
                }
            })
            .await;
        }
    });
}

fn run_queue_coordinator(weak: Weak<Shared>, cancel: CancellationToken) {
    tokio::spawn(async move {
        loop {
            if cancel.is_cancelled() {
                return;
            }
            let Some(shared) = weak.upgrade() else { return };
            shared.queue_coordinator_ticks.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let notify = shared.queue_notify.clone();
            let notified = notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            let now_ms = crate::now_unix_ms();
            if shared.store.expire_stale_queue_items(now_ms).unwrap_or(0) > 0 {
                shared.emit(NodeEvent::QueueChanged);
            }
            if let Ok(lanes) = shared.store.lanes_with_waiting_items() {
                for (peer, lane) in lanes {
                    if shared.session(&peer).is_some() {
                        let should_spawn = lock(&shared.queue_active_peers).insert((peer, lane));
                        if should_spawn {
                            let peer_weak = weak.clone();
                            let peer_cancel = cancel.child_token();
                            tokio::spawn(async move {
                                run_peer_queue(peer_weak, peer, lane, peer_cancel).await;
                            });
                        }
                    }
                }
            }
            let online_peers: Vec<DeviceId> = shared.live_sessions().into_iter().map(|s| s.peer).collect();
            // A lane with a worker on it is that worker's to retry; its guard wakes
            // this loop when it stops. Counting its due retries here made this loop
            // spin every 50 ms for as long as the worker stayed busy.
            let busy_lanes = lock(&shared.queue_active_peers).clone();
            let sleep_dur = match shared.store.next_queue_wake_ms(&online_peers, &busy_lanes).ok().flatten() {
                Some(wake_ms) if wake_ms <= now_ms => Some(Duration::from_millis(50)),
                Some(wake_ms) => Some(Duration::from_millis((wake_ms - now_ms) as u64)),
                None => None,
            };
            drop(shared);
            let sleep_fut = async move {
                match sleep_dur {
                    Some(d) => tokio::time::sleep(d).await,
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = &mut notified => {}
                _ = sleep_fut => {}
            }
        }
    });
}

/// Works through one lane of `peer`'s queue, oldest first, while it's online.
async fn run_peer_queue(
    weak: Weak<Shared>,
    peer: DeviceId,
    lane: crate::store::QueueLane,
    cancel: CancellationToken,
) {
    let _guard = ActivePeerQueueGuard { weak: weak.clone(), peer, lane };
    loop {
        if cancel.is_cancelled() {
            return;
        }
        let Some(shared) = weak.upgrade() else { return };
        let notify = shared.queue_notify.clone();
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

        let now_ms = crate::now_unix_ms();
        if shared.store.expire_stale_queue_items(now_ms).unwrap_or(0) > 0 {
            shared.emit(NodeEvent::QueueChanged);
        }

        let Some(session) = shared.session(&peer) else {
            let _ = shared.store.clear_send_queue_retry_delays(&peer);
            return;
        };

        let head = match shared.store.head_waiting_item_for_peer(&peer, lane) {
            Ok(Some(h)) => h,
            Ok(None) => return,
            Err(e) => {
                tracing::warn!(peer = %peer.short(), error = %e, "failed to query send queue head");
                return;
            }
        };

        let (item, payload, blob, next_retry_ms) = head;
        if next_retry_ms > now_ms {
            let wait_ms = (next_retry_ms - now_ms).min(15_000) as u64;
            let session_cancel = session.cancel.clone();
            drop(session);
            drop(shared);
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = session_cancel.cancelled() => continue,
                _ = &mut notified => continue,
                _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => continue,
            }
        }

        // A picture and the camera need more than a Bluetooth link carries:
        // they wait for a network path instead of failing (#1220). Files wait
        // in their own loop ([`transfer::deliver_queued_files`]).
        if matches!(
            payload,
            crate::QueuePayload::ClipboardImage { .. } | crate::QueuePayload::CameraRequest { .. }
        ) && session.on_bluetooth()
        {
            let session_cancel = session.cancel.clone();
            drop(session);
            drop(shared);
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = session_cancel.cancelled() => continue,
                _ = &mut notified => continue,
                _ = tokio::time::sleep(crate::bluetooth::LOOK_FOR_A_NETWORK_EVERY) => continue,
            }
        }

        match payload {
            crate::QueuePayload::Files { .. }
            | crate::QueuePayload::Folder { .. }
            | crate::QueuePayload::HandoffDocument { .. }
            | crate::QueuePayload::Recording { .. } => {
                drop(session);
                transfer::deliver_queued_files(&shared, &item, &payload).await;
            }
            _ => {
                deliver_queued_rpc(&shared, &session, &item, &payload, blob).await;
            }
        }
    }
}

async fn deliver_queued_rpc(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    item: &crate::QueueItem,
    payload: &crate::QueuePayload,
    blob: Option<Vec<u8>>,
) {
    let peer = item.peer;
    // Gone or no longer waiting (cleared, say): it must not go out now.
    if !matches!(shared.store.mark_queue_sending(&item.id), Ok(true)) {
        return;
    }
    shared.emit(NodeEvent::QueueChanged);

    let outcome: Result<()> = match payload {
        crate::QueuePayload::Clipboard { no_history: true, .. }
        | crate::QueuePayload::ClipboardImage { no_history: true, .. } => Err(Error::Denied),
        crate::QueuePayload::Clipboard { text, html, rtf, skip_history, no_history } => {
            if !shared.toggle_on(&peer, crate::clipboard::TOGGLE) {
                Err(Error::Denied)
            } else {
                match Envelope::new(
                    types::CLIP_SET,
                    &ClipSet {
                        text: text.clone(),
                        html: html.clone(),
                        rtf: rtf.clone(),
                        sensitive: false,
                        no_history: *no_history,
                    },
                ) {
                    Ok(env) => match session.request(env, REQUEST_TIMEOUT).await {
                        Ok(reply) => match reply.expect(types::OK) {
                            Ok(()) => {
                                let peer_name = shared.peer_name(&peer);
                                // Cleared while it was on its way: don't bring it back.
                                let recorded = if !*skip_history
                                    && !*no_history
                                    && shared.store.has_queue_item(&item.id)
                                {
                                    shared.clipboard_history.record_text_with_id(text, &peer_name, false)
                                } else {
                                    None
                                };
                                if let Some((clip_id, evicted)) = recorded {
                                    shared.record_timeline_clip(
                                        peer, &peer_name, false, "text", clip_id, evicted,
                                    );
                                    shared.emit(NodeEvent::ClipboardHistoryChanged);
                                }
                                Ok(())
                            }
                            Err(e) => Err(e.into()),
                        },
                        Err(e) => Err(e),
                    },
                    Err(e) => Err(e.into()),
                }
            }
        }
        crate::QueuePayload::ClipboardImage { mime, skip_history, no_history, .. } => match blob {
            Some(bytes) if !bytes.is_empty() => {
                crate::clipboard::send_image(shared, session, mime, &bytes, *skip_history, *no_history).await
            }
            _ => Err(Error::Internal("Queued clipboard image payload is missing".into())),
        },
        crate::QueuePayload::Link { url, title } => {
            crate::actions::open_link_on_session(shared, session, url.clone(), title.clone()).await
        }
        crate::QueuePayload::TaskNotify { task } => {
            crate::actions::task_notify_on_session(shared, session, task).await
        }
        crate::QueuePayload::CameraRequest { request_id, mode } => {
            crate::continuity_camera::request_on_session(shared, session, request_id.clone(), *mode).await
        }
        crate::QueuePayload::Files { .. }
        | crate::QueuePayload::Folder { .. }
        | crate::QueuePayload::HandoffDocument { .. }
        | crate::QueuePayload::Recording { .. } => {
            // File payloads go through the transfer path; reaching here is a bug, and the
            // item must fail rather than be reported as delivered.
            Err(Error::Internal("file payload routed to the message path".into()))
        }
    };

    match outcome {
        Ok(()) => {
            if persist_queue_state(&shared.cancel, &item.id, "complete", || {
                shared.store.complete_queue_item(&item.id)
            })
            .await
            .is_ok()
            {
                transfer::cleanup_staging_id(shared, &item.id);
                shared.emit(NodeEvent::QueueChanged);
            } else if !shared.cancel.is_cancelled() {
                // Delivery already succeeded: keep retrying DB completion in
                // the background without ever re-delivering, and only clean up
                // staging once the row is actually removed.
                let weak = Arc::downgrade(shared);
                let item_id = item.id.clone();
                let cancel = shared.cancel.clone();
                tokio::spawn(async move {
                    let completed = persist_queue_state_with_delays(
                        &cancel,
                        &item_id,
                        "complete_bg",
                        &QUEUE_COMPLETE_BG_RETRY_MS,
                        || {
                            let Some(shared) = weak.upgrade() else {
                                return Ok(None);
                            };
                            shared.store.complete_queue_item(&item_id)
                        },
                    )
                    .await
                    .is_ok();
                    if completed && let Some(shared) = weak.upgrade() {
                        transfer::cleanup_staging_id(&shared, &item_id);
                        shared.emit(NodeEvent::QueueChanged);
                    }
                });
            }
        }
        Err(e) if !crate::actions::is_transient_send_error(&e) => {
            let reason = e.to_string();
            if persist_queue_state(&shared.cancel, &item.id, "mark_failed", || {
                shared.store.mark_queue_failed(&item.id, &reason)
            })
            .await
            .is_ok()
            {
                shared.emit(NodeEvent::QueueChanged);
            }
        }
        Err(e) => {
            let reason = e.to_string();
            let peer_disconnected = !session.is_alive() || shared.session(&peer).is_none();
            if peer_disconnected {
                if persist_queue_state(&shared.cancel, &item.id, "mark_retry_disconnected", || {
                    shared.store.mark_queue_retry_or_wait(&item.id, 0, 0, Some(&reason))
                })
                .await
                .is_ok()
                {
                    if let Err(clear_err) =
                        persist_queue_state(&shared.cancel, &item.id, "clear_retry_delays", || {
                            shared.store.clear_send_queue_retry_delays(&peer)
                        })
                        .await
                    {
                        tracing::warn!(
                            peer = %peer.short(),
                            error = %clear_err,
                            "failed to clear send queue retry delays after disconnect"
                        );
                    }
                    shared.emit(NodeEvent::QueueChanged);
                }
            } else {
                const RETRY_BACKOFF_MS: [i64; 5] = [1_000, 2_000, 4_000, 8_000, 15_000];
                let attempts = item.attempts.saturating_add(1);
                if (attempts as usize) > RETRY_BACKOFF_MS.len() {
                    if persist_queue_state(&shared.cancel, &item.id, "mark_failed_exhausted", || {
                        shared.store.mark_queue_failed(&item.id, &reason)
                    })
                    .await
                    .is_ok()
                    {
                        shared.emit(NodeEvent::QueueChanged);
                    }
                } else {
                    let delay_ms = RETRY_BACKOFF_MS[(attempts as usize) - 1];
                    let next_retry = crate::now_unix_ms().saturating_add(delay_ms);
                    if persist_queue_state(&shared.cancel, &item.id, "mark_retry", || {
                        shared.store.mark_queue_retry_or_wait(&item.id, attempts, next_retry, Some(&reason))
                    })
                    .await
                    .is_ok()
                    {
                        shared.emit(NodeEvent::QueueChanged);
                    }
                }
            }
        }
    }
}

const QUEUE_PERSIST_RETRY_MS: [u64; 5] = [50, 100, 250, 500, 1_000];
const QUEUE_COMPLETE_BG_RETRY_MS: [u64; 5] = [2_000, 4_000, 8_000, 15_000, 30_000];

/// Retries a send-queue store transition with short backoff on transient store
/// errors. Only the state write is retried — never the network delivery.
pub(crate) async fn persist_queue_state<T>(
    cancel: &CancellationToken,
    item_id: &str,
    op: &'static str,
    write: impl FnMut() -> Result<T>,
) -> Result<T> {
    persist_queue_state_with_delays(cancel, item_id, op, &QUEUE_PERSIST_RETRY_MS, write).await
}

async fn persist_queue_state_with_delays<T>(
    cancel: &CancellationToken,
    item_id: &str,
    op: &'static str,
    retry_delays_ms: &[u64],
    mut write: impl FnMut() -> Result<T>,
) -> Result<T> {
    let mut attempt = 0usize;
    loop {
        match write() {
            Ok(v) => return Ok(v),
            Err(e) => {
                let Some(&delay_ms) = retry_delays_ms.get(attempt) else {
                    tracing::error!(
                        id = %item_id,
                        op,
                        error = %e,
                        attempts = attempt + 1,
                        "failed to persist send queue state after retries"
                    );
                    return Err(e);
                };
                tracing::warn!(
                    id = %item_id,
                    op,
                    error = %e,
                    attempt = attempt + 1,
                    delay_ms,
                    "send queue state write failed; retrying"
                );
                attempt += 1;
                tokio::select! {
                    _ = cancel.cancelled() => return Err(e),
                    _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod network_change_tests {
    use super::only_added;
    use netdev::ipnet::IpNet;

    fn nets(list: &[&str]) -> Vec<IpNet> {
        list.iter().map(|n| n.parse().unwrap()).collect()
    }

    #[test]
    fn the_pcs_own_hotspot_coming_up_only_adds() {
        // #1418: the PC on a phone's hotspot, then its Bluetooth hotspot's
        // adapter appears.
        let wifi = nets(&["10.111.193.110/24", "fe80::1/64"]);
        let both = nets(&["10.111.193.110/24", "fe80::1/64", "192.168.138.1/24"]);
        assert!(only_added(Some(&wifi[..]), &both));
    }

    #[test]
    fn a_change_that_takes_an_address_away_is_checked() {
        let both = nets(&["10.111.193.110/24", "192.168.138.1/24"]);
        assert!(!only_added(Some(&both[..]), &nets(&["10.111.193.110/24"])), "an interface went away");
        assert!(
            !only_added(Some(&both[..]), &nets(&["10.111.193.57/24", "192.168.138.1/24", "192.168.1.20/24"])),
            "a new address in place of an old one, even with one more"
        );
        assert!(!only_added(Some(&both[..]), &[]), "every address gone");
    }

    #[test]
    fn the_same_addresses_or_nothing_seen_yet_are_checked() {
        let wifi = nets(&["192.168.1.20/24"]);
        assert!(!only_added(Some(&wifi[..]), &wifi), "same addresses, as after a resume from sleep");
        assert!(!only_added(None, &wifi), "the first change after start");
        assert!(!only_added(Some(&wifi[..]), &nets(&["192.168.1.20/16"])), "only the prefix changed");
    }

    #[test]
    fn coming_back_from_no_network_only_adds() {
        assert!(only_added(Some(&[][..]), &nets(&["192.168.1.20/24"])));
    }
}

#[cfg(test)]
mod clipboard_expiry_tests {
    use super::*;
    use crate::config::NoopPlatform;
    use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

    #[tokio::test]
    async fn an_unpinned_clip_expires_on_time() {
        let dir = tempfile::tempdir().unwrap();
        let info = DeviceInfo {
            name: "Test".into(),
            kind: DeviceKind::Desktop,
            os: "windows".into(),
            os_ver: "11".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
        };
        let mut config = NodeConfig::new(dir.path().to_path_buf(), info, "0.0.0-test");
        config.lan_discovery = false;
        config.localsend_port = 0;
        let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();

        // With only a pin left, the expiry task sleeps for its idle hour.
        node.set_clipboard_history_policy(false, 50, 2).unwrap();
        assert!(node.shared.clipboard_history.record_text("hello", "This PC", false));
        let id = node.clipboard_history(None)[0].id.clone();
        assert!(node.pin_clipboard_history(&id, true));
        tokio::time::sleep(Duration::from_millis(200)).await;

        // Unpinned before its two seconds are up, it goes when they are.
        assert!(node.pin_clipboard_history(&id, false));
        assert_eq!(node.clipboard_history(None).len(), 1, "not expired yet");
        let gone = tokio::time::timeout(Duration::from_secs(10), async {
            while !node.clipboard_history(None).is_empty() {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await;
        assert!(gone.is_ok(), "the unpinned clip outlived its two seconds");
        node.shutdown().await;
    }
}

#[cfg(test)]
mod sighting_tests {
    use super::*;

    #[test]
    fn lan_sightings_are_bounded_and_the_oldest_goes_first() {
        let start = std::time::Instant::now();
        let mut seen: HashMap<DeviceId, std::time::Instant> = HashMap::new();
        let id = |n: usize| {
            let mut bytes = [0u8; 32];
            bytes[..8].copy_from_slice(&(n as u64).to_le_bytes());
            DeviceId(bytes)
        };
        for n in 0..MAX_LAN_SIGHTINGS {
            remember_sighting(&mut seen, id(n), start + Duration::from_secs(n as u64 + 1), |at| *at);
        }
        // Heard again: kept, and now the newest.
        remember_sighting(&mut seen, id(0), start + Duration::from_secs(10_000), |at| *at);
        assert_eq!(seen.len(), MAX_LAN_SIGHTINGS);
        // Someone new: the one heard from longest ago makes room.
        remember_sighting(&mut seen, id(MAX_LAN_SIGHTINGS), start + Duration::from_secs(10_001), |at| *at);
        assert_eq!(seen.len(), MAX_LAN_SIGHTINGS);
        assert!(seen.contains_key(&id(0)), "heard again recently");
        assert!(!seen.contains_key(&id(1)), "the oldest went");
        assert!(seen.contains_key(&id(MAX_LAN_SIGHTINGS)));
    }
}

#[cfg(test)]
mod away_tests {
    use super::*;
    use crate::config::NoopPlatform;
    use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

    async fn node(dir: &tempfile::TempDir, away: bool) -> Node {
        let mut config = NodeConfig::new(
            dir.path().to_path_buf(),
            DeviceInfo {
                name: "Test".into(),
                kind: DeviceKind::Desktop,
                os: "windows".into(),
                os_ver: "11".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
            },
            "0.0.0-test",
        );
        config.lan_discovery = false;
        config.away_mode = away;
        config.localsend_port = 0;
        Node::start(config, Arc::new(NoopPlatform)).await.unwrap()
    }

    fn lookups(node: &Node) -> usize {
        node.shared.endpoint.address_lookup().unwrap().len()
    }

    fn relays(node: &Node) -> usize {
        node.shared.endpoint.home_relay_status().get().len()
    }

    /// Waits for the switch, which runs in the background.
    async fn settled(node: &Node) {
        for _ in 0..200 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            if node.shared.away_switch.try_lock().is_ok() {
                tokio::time::sleep(Duration::from_millis(50)).await;
                if node.shared.away_switch.try_lock().is_ok() {
                    return;
                }
            }
        }
        panic!("the switch never finished");
    }

    /// The relays the endpoint may use.
    fn relay_urls(node: &Node) -> usize {
        node.shared.relay_map.urls::<Vec<_>>().len()
    }

    #[test]
    fn only_local_paths_let_relays_be_trimmed() {
        use ConnectionPath::*;
        assert!(all_local(&[Some(Lan)]));
        assert!(all_local(&[Some(Lan), Some(Usb), Some(Bluetooth)]));
        assert!(all_local(&[Some(UsbNetwork)]), "a phone on the cable through its USB tethering");
        assert!(!all_local(&[]), "nothing connected to keep");
        assert!(!all_local(&[Some(Lan), None]), "a device still to reach");
        assert!(!all_local(&[Some(Relay)]), "a device reached through a relay");
    }

    /// A phone with Connect over mobile data on.
    async fn away_phone(dir: &tempfile::TempDir) -> Node {
        let mut config = NodeConfig::new(
            dir.path().to_path_buf(),
            DeviceInfo {
                name: "Phone".into(),
                kind: DeviceKind::Phone,
                os: "android".into(),
                os_ver: "16".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
            },
            "0.0.0-test",
        );
        config.lan_discovery = false;
        config.away_mode = true;
        config.localsend_port = 0;
        Node::start(config, Arc::new(NoopPlatform)).await.unwrap()
    }

    #[tokio::test]
    async fn a_phone_trims_relays_only_while_its_pc_is_on_the_lan() {
        let (phone_dir, pc_dir) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
        let phone = away_phone(&phone_dir).await;
        let pc = node(&pc_dir, false).await;
        assert!(!phone.shared.trims_relays(), "nothing paired yet");

        let uri = pc.pairing_start_qr().await.unwrap();
        phone.pairing_join(&uri.to_uri()).await.unwrap();
        let pc_id = pc.shared.id;
        let until = |want: bool| {
            let phone = &phone;
            async move {
                for _ in 0..400 {
                    if phone.shared.trims_relays() == want {
                        return true;
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                false
            }
        };
        assert!(until(true).await, "the PC is connected over the LAN");
        assert_eq!(phone.shared.session(&pc_id).map(|s| s.path()), Some(ConnectionPath::Lan));

        phone.set_discovery_fast(true);
        assert!(!phone.shared.trims_relays(), "a pairing screen checks every relay");
        phone.set_discovery_fast(false);
        assert!(phone.shared.trims_relays());

        phone.set_reconnect(pc_id, false).unwrap();
        assert!(until(false).await, "no device left to keep connected");
        phone.set_reconnect(pc_id, true).unwrap();
        assert!(until(true).await, "connected again");

        pc.shutdown().await;
        assert!(until(false).await, "the PC dropped off");
        phone.shutdown().await;
    }

    #[tokio::test]
    async fn turning_away_off_stops_internet_services_without_a_restart() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir, true).await;
        let with_away = lookups(&node);
        assert!(with_away > 1, "started with internet lookups");
        assert!(relay_urls(&node) > 0, "started with relays");

        node.set_away_mode(false);
        settled(&node).await;
        assert_eq!(lookups(&node), 1, "only the in-memory lookup is left");
        assert_eq!(relay_urls(&node), 0, "no relay is left to use");
        assert!(!node.shared.internet_on());
        node.shutdown().await;
    }

    #[tokio::test]
    async fn the_home_relay_publisher_outlives_mdns_pace_changes() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut config = NodeConfig::new(
            dir.path().to_path_buf(),
            DeviceInfo {
                name: "Phone".into(),
                kind: DeviceKind::Phone,
                os: "android".into(),
                os_ver: "16".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
            },
            "0.0.0-test",
        );
        config.away_mode = true;
        config.localsend_port = 0;
        let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();
        let publisher = |node: &Node| lock(&node.shared.pkarr).clone();
        let first = publisher(&node).expect("Away mode publishes the home relay");

        // Each of these swaps mDNS for one at another pace, which rebuilds the lookups.
        node.set_screen_interactive(false);
        node.set_screen_interactive(true);
        node.set_discovery_fast(true);
        node.set_discovery_fast(false);
        let after = publisher(&node).expect("still publishing");
        assert!(Arc::ptr_eq(&first, &after), "the same publisher, its wait after failures kept");
        assert!(lookups(&node) > 1, "internet lookups still on");
        drop(after);

        node.set_away_mode(false);
        settled(&node).await;
        assert!(publisher(&node).is_none(), "nothing is published with Away mode off");
        assert_eq!(Arc::strong_count(&first), 1, "no lookup holds it any more");
        node.shutdown().await;
    }

    #[tokio::test]
    async fn turning_away_on_starts_internet_services_without_a_restart() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir, false).await;
        assert_eq!(lookups(&node), 1, "LAN only: nothing but the in-memory lookup");
        assert_eq!(relays(&node), 0);

        node.set_away_mode(true);
        settled(&node).await;
        assert!(lookups(&node) > 1, "internet lookups are on");
        assert!(relay_urls(&node) > 0, "relays are on");

        node.set_away_mode(false);
        settled(&node).await;
        assert_eq!(lookups(&node), 1);
        assert_eq!(relay_urls(&node), 0);
        node.shutdown().await;
    }

    #[tokio::test]
    async fn usb_only_stops_internet_services_and_dialing_until_turned_off() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir, true).await;
        assert!(lookups(&node) > 1, "started with internet lookups");
        let peer = DeviceId([9; 32]);
        assert!(!node.shared.nothing_to_dial(&peer), "a network and Away mode: worth dialing");

        node.set_usb_only(true);
        settled(&node).await;
        assert!(node.usb_only());
        assert_eq!(lookups(&node), 1, "only the in-memory lookup is left");
        assert!(node.shared.nothing_to_dial(&peer), "no cable: nothing to dial, whatever Away mode says");
        assert!(node.away_mode(), "Away mode keeps its own setting");

        node.set_usb_only(false);
        settled(&node).await;
        assert!(lookups(&node) > 1, "internet lookups are back");
        assert!(!node.shared.nothing_to_dial(&peer));
        node.shutdown().await;
    }

    #[tokio::test]
    async fn usb_only_stops_mdns_that_is_already_running_and_turning_it_off_starts_it_again() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut config = NodeConfig::new(
            dir.path().to_path_buf(),
            DeviceInfo {
                name: "Test".into(),
                kind: DeviceKind::Phone,
                os: "android".into(),
                os_ver: "14".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
            },
            "0.0.0-test",
        );
        config.localsend_port = 0;
        let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();
        let running = |node: &Node| lock(&node.shared.lan_discovery).is_some();
        // mDNS can fail to start where there's no multicast (a sandbox); that
        // can't say anything about the switch.
        if !running(&node) {
            node.shutdown().await;
            return;
        }

        node.set_usb_only(true);
        settled(&node).await;
        assert!(!running(&node), "mDNS keeps announcing the device while USB only is on");

        node.set_usb_only(false);
        settled(&node).await;
        assert!(running(&node), "mDNS is back once USB only is off");
        node.shutdown().await;
    }

    #[test]
    fn mdns_recovery_needs_three_timeouts_and_a_minute_without_a_sighting() {
        let seconds = |s| Some(Duration::from_secs(s));
        assert!(!should_restart_mdns(2, None, None, false));
        assert!(should_restart_mdns(3, None, None, false));
        assert!(!should_restart_mdns(8, seconds(59), None, false));
        assert!(should_restart_mdns(3, seconds(60), None, false));
    }

    #[test]
    fn mdns_recovery_respects_pairing_and_the_node_cooldown() {
        let seconds = |s| Some(Duration::from_secs(s));
        assert!(!should_restart_mdns(3, None, None, true));
        assert!(!should_restart_mdns(8, seconds(90), seconds(120), true));
        assert!(!should_restart_mdns(8, None, seconds(119), false));
        assert!(should_restart_mdns(8, None, seconds(120), false));
    }

    /// A node with LAN discovery on and a paired peer it has a supervisor
    /// for, or `None` where mDNS can't start (no multicast in a sandbox).
    async fn node_with_offline_peer(dir: &tempfile::TempDir) -> Option<(Node, DeviceId, Arc<Notify>)> {
        let info = DeviceInfo {
            name: "Test".into(),
            kind: DeviceKind::Desktop,
            os: "windows".into(),
            os_ver: "11".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
        };
        let mut config = NodeConfig::new(dir.path().to_path_buf(), info.clone(), "0.0.0-test");
        config.localsend_port = 0;
        let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();
        if lock(&node.shared.lan_discovery).is_none() {
            node.shutdown().await;
            return None;
        }
        let peer = DeviceId([9; 32]);
        node.shared.store.upsert_peer(&peer, &DeviceInfo { name: "Phone".into(), ..info }, 1).unwrap();
        let wake = Arc::new(Notify::new());
        let cancel = node.shared.cancel.child_token();
        lock(&node.shared.supervisors).insert(
            peer,
            Supervisor {
                wake: wake.clone(),
                own_change: Default::default(),
                reconnect_on: Default::default(),
                cancel,
            },
        );
        Some((node, peer, wake))
    }

    /// What `maintain` does for a peer that is off: `dials` LAN dials in a row
    /// each time out after [`DIAL_TIMEOUT`] (counted as `Shared::dial` counts
    /// them), go through the real `dial_failed`, then sleep the backoff unless
    /// woken, on simulated time from `*now`. Returns the backoff after the last
    /// one and when (from `start`) mDNS was restarted.
    async fn time_out_dials(
        node: &Node,
        peer: DeviceId,
        wake: &Notify,
        start: std::time::Instant,
        now: &mut std::time::Instant,
        dials: usize,
    ) -> (Duration, Vec<Duration>) {
        let (mut backoff, mut timeouts, mut last_wake_reset) = (BACKOFF_MIN, 0u32, None);
        let mut restarts = Vec::new();
        for _ in 0..dials {
            *now += DIAL_TIMEOUT;
            timeouts += 1;
            let before = *lock(&node.shared.mdns_switch);
            dial_failed(&node.shared, peer, &Error::Timeout, backoff, &mut timeouts, *now);
            if *lock(&node.shared.mdns_switch) != before {
                restarts.push(now.duration_since(start));
            }
            // A stored wake ends the backoff sleep at once.
            let woken = tokio::time::timeout(Duration::from_millis(5), wake.notified()).await.is_ok();
            if !woken {
                *now += backoff;
            }
            backoff = next_dial_backoff(backoff, woken, *now, &mut last_wake_reset);
        }
        (backoff, restarts)
    }

    #[tokio::test]
    async fn an_offline_peer_backs_off_to_the_max_with_one_mdns_restart() {
        let dir = tempfile::TempDir::new().unwrap();
        let Some((node, peer, wake)) = node_with_offline_peer(&dir).await else { return };
        let start = std::time::Instant::now();
        let mut now = start;

        // Three timeouts (about 48 s in) restart mDNS once. It used to wake the
        // supervisor too, which put the backoff back to 1 s, and the cooldowns
        // ran out together every ~121 s: dialing and restarting all night.
        let (backoff, restarts) = time_out_dials(&node, peer, &wake, start, &mut now, 12).await;
        assert_eq!(restarts.len(), 1, "one mDNS restart for the offline stretch: {restarts:?}");
        assert!(restarts[0] < Duration::from_secs(60), "the restart came after three timeouts: {restarts:?}");
        assert_eq!(backoff, BACKOFF_MAX, "the backoff reached its max");
        assert!(
            now.duration_since(start) > Duration::from_secs(10 * 60),
            "12 dials span well past the cooldowns"
        );

        // Still off: no more restarts, however long it stays away.
        let (_, restarts) = time_out_dials(&node, peer, &wake, start, &mut now, 12).await;
        assert!(restarts.is_empty(), "no restart every cooldown: {restarts:?}");

        // A network change (a PC back from hibernate on a new address) is worth
        // one more search.
        node.network_changed().await;
        let _ = tokio::time::timeout(Duration::from_millis(5), wake.notified()).await;
        let (_, restarts) = time_out_dials(&node, peer, &wake, start, &mut now, 3).await;
        assert_eq!(restarts.len(), 1, "mDNS restarts again after a network change");
        node.shutdown().await;
    }

    #[tokio::test]
    async fn a_phone_with_its_screen_off_does_not_restart_mdns_for_an_offline_peer() {
        let dir = tempfile::TempDir::new().unwrap();
        let Some((node, peer, wake)) = node_with_offline_peer(&dir).await else { return };
        node.set_screen_interactive(false);
        let start = std::time::Instant::now();
        let mut now = start;
        let (backoff, restarts) = time_out_dials(&node, peer, &wake, start, &mut now, 12).await;
        assert!(restarts.is_empty(), "no mDNS restart with the screen off (#800): {restarts:?}");
        assert_eq!(backoff, BACKOFF_MAX);
        node.shutdown().await;
    }

    #[test]
    fn mdns_cadence_follows_pairing_and_screen_interactive_state() {
        assert_eq!(mdns_cadence(false, true), MDNS_SLOW);
        assert_eq!(mdns_cadence(false, false), MDNS_SCREEN_OFF);
        assert_eq!(mdns_cadence(true, true), MDNS_FAST);
        assert_eq!(mdns_cadence(true, false), MDNS_FAST);
        assert!(MDNS_SCREEN_OFF > MDNS_SLOW);
    }

    #[tokio::test]
    async fn screen_off_does_not_start_mdns_when_lan_discovery_is_disabled() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir, false).await;
        assert!(lock(&node.shared.lan_discovery).is_none());

        node.set_screen_interactive(false);
        assert!(!node.screen_interactive());
        assert!(lock(&node.shared.lan_discovery).is_none());

        node.set_screen_interactive(true);
        assert!(node.screen_interactive());
        assert!(lock(&node.shared.lan_discovery).is_none());
        node.shutdown().await;
    }

    #[tokio::test]
    async fn screen_off_slows_mdns_without_stopping_discovery_and_screen_on_restores_it() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut config = NodeConfig::new(
            dir.path().to_path_buf(),
            DeviceInfo {
                name: "Test".into(),
                kind: DeviceKind::Phone,
                os: "android".into(),
                os_ver: "14".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
            },
            "0.0.0-test",
        );
        config.localsend_port = 0;
        let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();
        let cadence = |node: &Node| lock(&node.shared.lan_discovery).as_ref().map(|(_, c)| *c);
        if cadence(&node).is_none() {
            node.shutdown().await;
            return;
        }

        assert!(node.screen_interactive());
        assert_eq!(cadence(&node), Some(MDNS_SLOW));
        assert_eq!(lookups(&node), 2, "memory + mDNS");

        node.set_screen_interactive(false);
        assert!(!node.screen_interactive());
        assert_eq!(cadence(&node), Some(MDNS_SCREEN_OFF));
        assert_eq!(lookups(&node), 2, "mDNS must stay registered while screen is off");

        let screen_off_token = lock(&node.shared.lan_discovery).as_ref().map(|(c, _)| c.clone()).unwrap();
        node.set_screen_interactive(false);
        assert!(!screen_off_token.is_cancelled(), "redundant screen-off call must not restart mDNS");

        node.set_screen_interactive(true);
        assert!(node.screen_interactive());
        assert!(screen_off_token.is_cancelled(), "screen-on replaces the slow mDNS task");
        assert_eq!(cadence(&node), Some(MDNS_SLOW));
        assert_eq!(lookups(&node), 2);

        // Pairing fast mode overrides screen-off, and closing pairing while still
        // screen-off returns to MDNS_SCREEN_OFF rather than MDNS_SLOW.
        node.set_screen_interactive(false);
        assert_eq!(cadence(&node), Some(MDNS_SCREEN_OFF));
        node.set_discovery_fast(true);
        assert_eq!(cadence(&node), Some(MDNS_FAST));
        node.set_discovery_fast(false);
        assert_eq!(cadence(&node), Some(MDNS_SCREEN_OFF));

        // Toggling USB-only while screen-off resumes mDNS at MDNS_SCREEN_OFF.
        node.set_usb_only(true);
        settled(&node).await;
        assert!(cadence(&node).is_none());
        node.set_usb_only(false);
        settled(&node).await;
        assert_eq!(cadence(&node), Some(MDNS_SCREEN_OFF));

        node.shutdown().await;
    }

    /// Needs the internet: `cargo test -p nectarlink-core --lib -- --ignored away_switch`.
    #[tokio::test]
    #[ignore = "reaches the real relays"]
    async fn away_switch_reaches_a_real_relay_while_running() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir, false).await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert_eq!(relays(&node), 0, "LAN only reaches no relay");

        node.set_away_mode(true);
        let mut connected = false;
        for _ in 0..60 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            connected = relays(&node) > 0;
            if connected {
                break;
            }
        }
        assert!(connected, "turning it on while running reaches a relay");
        node.shutdown().await;
    }

    /// Needs the internet: `cargo test -p nectarlink-core --lib -- --ignored home_relay`.
    #[tokio::test]
    #[ignore = "reaches the real relays"]
    async fn a_phone_on_the_lan_checks_only_its_home_relay() {
        let (phone_dir, pc_dir) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
        let phone = away_phone(&phone_dir).await;
        let pc = node(&pc_dir, false).await;
        let all = relay_urls(&phone);
        assert!(all > 1, "starts with every enabled relay");
        let wait_for = |want: usize| {
            let phone = &phone;
            async move {
                for _ in 0..120 {
                    if relay_urls(phone) == want {
                        return true;
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                false
            }
        };
        // A home relay first, then the PC on the LAN.
        for _ in 0..60 {
            if relays(&phone) > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let home = phone.shared.endpoint.home_relay_status().get().first().map(|r| r.url().clone());
        assert!(home.is_some(), "a home relay was picked");
        let uri = pc.pairing_start_qr().await.unwrap();
        phone.pairing_join(&uri.to_uri()).await.unwrap();

        assert!(wait_for(1).await, "only the home relay is checked while the PC is on the LAN");
        assert_eq!(phone.shared.relay_map.urls::<Vec<_>>().first(), home.as_ref());
        assert!(relays(&phone) > 0, "the home relay stays connected");

        pc.shutdown().await;
        assert!(wait_for(all).await, "every relay again once the PC is gone");
        phone.shutdown().await;
    }

    #[tokio::test]
    async fn a_new_attempt_at_a_transfer_waits_for_the_old_one_to_stop() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir, false).await;
        let shared = node.shared.clone();

        const PEER: DeviceId = DeviceId([0x11; 32]);
        let first = shared.incoming_turn(PEER, "t1").await;
        assert!(!first.stop.is_cancelled());
        let waiting = {
            let shared = shared.clone();
            tokio::spawn(async move { shared.incoming_turn(PEER, "t1").await })
        };

        // The old attempt is told to stop, and the new one doesn't start until it has.
        tokio::time::timeout(Duration::from_secs(5), first.stop.cancelled()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!waiting.is_finished(), "two attempts on one part file");

        // Another transfer isn't held up by it.
        let other =
            tokio::time::timeout(Duration::from_secs(5), shared.incoming_turn(PEER, "t2")).await.unwrap();
        drop(other);

        drop(first);
        let second = tokio::time::timeout(Duration::from_secs(5), waiting).await.unwrap().unwrap();
        assert!(!second.stop.is_cancelled());
        drop(second);
        assert!(lock(&shared.incoming_turns).is_empty(), "nothing left behind");
        node.shutdown().await;
    }

    #[test]
    fn a_long_name_is_cut_to_what_mdns_carries() {
        assert_eq!(lan_name("Bee's PC").map(|d| d.to_string()).as_deref(), Some("Bee's PC"));
        // Two bytes a character: cut on a character boundary, not mid-character.
        let long = "é".repeat(UserData::MAX_LENGTH);
        let cut = lan_name(&long).expect("still a name").to_string();
        assert!(cut.len() <= UserData::MAX_LENGTH);
        assert!(cut.len() >= UserData::MAX_LENGTH - 1);
        assert!(long.starts_with(&cut));
    }

    #[tokio::test]
    async fn the_name_is_on_the_lan_only_while_pairing_is_possible() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut config = NodeConfig::new(
            dir.path().to_path_buf(),
            DeviceInfo {
                name: "Bee's PC".into(),
                kind: DeviceKind::Desktop,
                os: "windows".into(),
                os_ver: "11".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
            },
            "0.0.0-test",
        );
        config.localsend_port = 0;
        let node = Node::start(config, Arc::new(NoopPlatform)).await.unwrap();
        // mDNS can fail to start where there's no multicast (a sandbox).
        if lock(&node.shared.lan_discovery).is_none() {
            node.shutdown().await;
            return;
        }
        let announced = |node: &Node| node.shared.lan_announcement().map(|d| d.to_string());
        assert_eq!(announced(&node), None, "nothing open: no name on the network");

        node.set_discovery_fast(true);
        assert_eq!(announced(&node).as_deref(), Some("Bee's PC"), "a nearby list is open");
        node.set_discovery_fast(false);
        assert_eq!(announced(&node), None, "the nearby list closed");

        node.pairing_start_qr().await.unwrap();
        assert_eq!(announced(&node).as_deref(), Some("Bee's PC"), "a pairing code is shown");
        node.pairing_cancel();
        assert_eq!(announced(&node), None, "the pairing screen closed");

        node.set_usb_only(true);
        settled(&node).await;
        node.set_discovery_fast(true);
        assert_eq!(announced(&node), None, "no LAN discovery: nothing to announce on");
        node.set_discovery_fast(false);
        node.shutdown().await;
    }

    #[tokio::test]
    async fn only_devices_announcing_a_name_are_listed_nearby() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir, false).await;
        let mut events = node.events();
        let mut nearby_events = move || {
            let mut seen = Vec::new();
            while let Ok(event) = events.try_recv() {
                if matches!(event, NodeEvent::Discovered(_) | NodeEvent::DiscoveryExpired(_)) {
                    seen.push(event);
                }
            }
            seen
        };
        let (open, closed) = (DeviceId([3; 32]), DeviceId([4; 32]));

        node.shared.lan_device_seen(closed, None);
        assert!(node.discovered_devices().is_empty(), "a device not open to pairing isn't listed");
        assert!(nearby_events().is_empty(), "nothing about a device that never announced a name");

        node.shared.lan_device_seen(open, Some("Pixel".into()));
        assert_eq!(
            node.discovered_devices(),
            vec![DiscoveredDevice { id: open, name: Some("Pixel".into()) }]
        );
        assert!(matches!(nearby_events().as_slice(), [NodeEvent::Discovered(d)] if d.id == open));

        // Its pairing screen closed: it announces no name any more.
        node.shared.lan_device_seen(open, None);
        assert!(node.discovered_devices().is_empty());
        assert!(matches!(nearby_events().as_slice(), [NodeEvent::DiscoveryExpired(id)] if *id == open));
        node.shutdown().await;
    }
}

#[cfg(test)]
mod seen_on_lan_tests {
    use super::*;
    use iroh::address_lookup::{AddressLookup, EndpointData, EndpointInfo, Item};

    /// A lookup that answers with one fixed item.
    #[derive(Debug)]
    struct Fixed(Item);

    impl AddressLookup for Fixed {
        fn resolve(
            &self,
            _endpoint_id: iroh::EndpointId,
        ) -> Option<n0_future::boxed::BoxStream<std::result::Result<Item, iroh::address_lookup::Error>>>
        {
            Some(Box::pin(n0_future::stream::iter([Ok(self.0.clone())])))
        }
    }

    #[tokio::test]
    async fn a_device_found_while_dialing_counts_as_seen_on_this_network() {
        use n0_future::StreamExt;
        let id = iroh::SecretKey::from_bytes(&[9; 32]).public();
        let addr: SocketAddr = "192.1.1.169:49806".parse().unwrap();
        let data = EndpointData::from_iter([iroh::TransportAddr::Ip(addr)]);
        let item = Item::new(EndpointInfo::from_parts(id, data), "mdns", None);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        let lookup = SeenOnLan {
            inner: Fixed(item),
            seen: Arc::new(move |info: &EndpointInfo| {
                lock(&recorded).push((info.endpoint_id, info.ip_addrs().copied().collect::<Vec<_>>()));
            }),
        };

        let found: Vec<_> = lookup.resolve(id).expect("a stream").collect().await;

        assert_eq!(found.len(), 1, "the dial still gets the address");
        assert_eq!(*lock(&seen), vec![(id, vec![addr])]);
    }

    #[test]
    fn a_sighting_makes_its_addresses_this_networks() {
        let addr: SocketAddr = "192.1.1.169:49806".parse().unwrap();
        let ip = addr.ip();
        // Outside the private ranges: only an mDNS sighting makes it home.
        assert!(!crate::session::is_lan_ip(ip));
        assert!(crate::session::is_lan_peer_ip(ip, &[addr]));
    }

    #[tokio::test]
    async fn closed_mdns_resolver_does_not_swallow_passive_discovery() {
        use n0_future::StreamExt;

        let id_probe_a = iroh::SecretKey::from_bytes(&[10; 32]).public();
        let id_probe_b = iroh::SecretKey::from_bytes(&[20; 32]).public();
        let probe_svc = format!("nlprobe{}", std::process::id());
        let Ok(probe_listener) = MdnsAddressLookup::builder()
            .service_name(probe_svc.clone())
            .advertise(false)
            .discovery_cadence(Duration::from_millis(500))
            .build(id_probe_a)
        else {
            return;
        };
        let Ok(probe_announcer) = MdnsAddressLookup::builder()
            .service_name(probe_svc)
            .advertise(true)
            .discovery_cadence(Duration::from_millis(500))
            .build(id_probe_b)
        else {
            return;
        };
        let mut probe_events = probe_listener.subscribe().await;
        let probe_data =
            EndpointData::from_iter([iroh::TransportAddr::Ip("192.168.1.41:54320".parse().unwrap())]);
        probe_announcer.publish(&probe_data);
        let multicast_works = tokio::time::timeout(Duration::from_secs(2), async {
            while let Some(event) = probe_events.next().await {
                if let DiscoveryEvent::Discovered { endpoint_info, .. } = event
                    && endpoint_info.endpoint_id == id_probe_b
                {
                    return true;
                }
            }
            false
        })
        .await;
        if multicast_works != Ok(true) {
            return;
        }
        drop((probe_events, probe_listener, probe_announcer));

        let id_a = iroh::SecretKey::from_bytes(&[11; 32]).public();
        let id_b = iroh::SecretKey::from_bytes(&[22; 32]).public();
        let service = format!("nltest{}", std::process::id());
        let listener = MdnsAddressLookup::builder()
            .service_name(service.clone())
            .advertise(false)
            .discovery_cadence(Duration::from_secs(30))
            .build(id_a)
            .expect("listener mdns");
        let announcer = MdnsAddressLookup::builder()
            .service_name(service)
            .advertise(true)
            .discovery_cadence(Duration::from_millis(500))
            .build(id_b)
            .expect("announcer mdns");

        let mut events = listener.subscribe().await;
        // Start an explicit resolve (as `Endpoint::connect` does during `dial`)
        // and drop its stream before any mDNS packet arrives (simulating
        // `DIAL_TIMEOUT` expiring before `lookup_duration(MDNS_SLOW)`).
        let mut resolve_stream = listener.resolve(id_b).expect("resolve stream");
        let _ = tokio::time::timeout(Duration::from_millis(50), resolve_stream.next()).await;
        drop(resolve_stream);

        let data = EndpointData::from_iter([iroh::TransportAddr::Ip("192.168.1.42:54321".parse().unwrap())]);
        announcer.publish(&data);

        let found = tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(event) = events.next().await {
                if let DiscoveryEvent::Discovered { endpoint_info, .. } = event
                    && endpoint_info.endpoint_id == id_b
                {
                    return true;
                }
            }
            false
        })
        .await;

        assert_eq!(found, Ok(true), "dead resolve sender swallowed passive mDNS discovery");
    }

    #[test]
    fn sessions_that_keep_ending_early_back_off_and_a_stable_one_resets() {
        // One that lasted: dial again at once.
        assert_eq!(after_session(STABLE_SESSION, Duration::from_secs(64)), None);
        assert_eq!(after_session(Duration::from_secs(3600), BACKOFF_MIN), None);

        // One that died a few minutes in, again and again: the waits grow to the cap.
        let mut backoff = BACKOFF_MIN;
        let mut waits = Vec::new();
        for _ in 0..10 {
            let (wait, next) = after_session(Duration::from_secs(150), backoff).expect("not stable");
            waits.push(wait.as_secs());
            backoff = next;
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 64, 120, 120, 120]);

        // A very short one backs off the same way.
        assert_eq!(
            after_session(Duration::from_secs(2), BACKOFF_MIN),
            Some((BACKOFF_MIN, Duration::from_secs(2)))
        );
    }

    #[test]
    fn a_wake_cuts_a_wait_short_once_per_cooldown() {
        let t0 = std::time::Instant::now();
        let mut last_wake_reset = None;
        assert!(wake_resets(t0, &mut last_wake_reset));
        assert!(!wake_resets(t0 + Duration::from_secs(30), &mut last_wake_reset));
        assert!(!wake_resets(t0 + Duration::from_secs(119), &mut last_wake_reset));
        assert_eq!(last_wake_reset, Some(t0));
        assert!(wake_resets(t0 + WAKE_BACKOFF_RESET_COOLDOWN, &mut last_wake_reset));
    }

    #[test]
    fn next_dial_backoff_resets_at_most_once_per_cooldown_and_doubles_otherwise() {
        let t0 = std::time::Instant::now();
        let mut last_wake_reset = None;

        // Timeouts double up to BACKOFF_MAX without consuming the wake-reset window.
        assert_eq!(next_dial_backoff(BACKOFF_MIN, false, t0, &mut last_wake_reset), Duration::from_secs(2));
        assert_eq!(next_dial_backoff(Duration::from_secs(64), false, t0, &mut last_wake_reset), BACKOFF_MAX);
        assert_eq!(next_dial_backoff(BACKOFF_MAX, false, t0, &mut last_wake_reset), BACKOFF_MAX);
        assert!(last_wake_reset.is_none());

        // First wake resets backoff to BACKOFF_MIN and arms the 2-minute cooldown.
        assert_eq!(next_dial_backoff(BACKOFF_MAX, true, t0, &mut last_wake_reset), BACKOFF_MIN);
        assert_eq!(last_wake_reset, Some(t0));

        // Repeated wakes within the cooldown must not keep resetting backoff.
        let t1 = t0 + Duration::from_secs(1);
        assert_eq!(next_dial_backoff(BACKOFF_MIN, true, t1, &mut last_wake_reset), Duration::from_secs(2));
        let t2 = t0 + Duration::from_secs(119);
        assert_eq!(next_dial_backoff(Duration::from_secs(64), true, t2, &mut last_wake_reset), BACKOFF_MAX);
        assert_eq!(next_dial_backoff(BACKOFF_MAX, true, t2, &mut last_wake_reset), BACKOFF_MAX);
        assert_eq!(last_wake_reset, Some(t0));

        // Once the 2-minute cooldown elapses, the next wake may reset again.
        let t3 = t0 + WAKE_BACKOFF_RESET_COOLDOWN;
        assert_eq!(next_dial_backoff(BACKOFF_MAX, true, t3, &mut last_wake_reset), BACKOFF_MIN);
        assert_eq!(last_wake_reset, Some(t3));
    }

    #[test]
    fn reconnect_turned_on_starts_a_failed_dials_backoff_over_inside_the_cooldown() {
        let t0 = std::time::Instant::now();
        let mut last_wake_reset = Some(t0);
        // Reconnect: back to the minimum, and the cooldown left as it was.
        let after = backoff_after_failed_dial(BACKOFF_MAX, true, true, t0, &mut last_wake_reset);
        assert_eq!(after, BACKOFF_MIN);
        assert_eq!(last_wake_reset, Some(t0), "Reconnect doesn't use up the cooldown");
        // Any other wake inside the cooldown doubles it, as before.
        let t1 = t0 + Duration::from_secs(1);
        let after = backoff_after_failed_dial(Duration::from_secs(4), true, false, t1, &mut last_wake_reset);
        assert_eq!(after, Duration::from_secs(8));
        // No wake, no reset.
        let after = backoff_after_failed_dial(Duration::from_secs(4), false, false, t1, &mut last_wake_reset);
        assert_eq!(after, Duration::from_secs(8));
    }

    fn dial_signals() -> DialSignals {
        DialSignals {
            wake: Default::default(),
            own_change: Default::default(),
            reconnect_on: Default::default(),
        }
    }

    #[tokio::test]
    async fn reconnect_turned_on_ends_the_wait_before_a_redial_inside_the_cooldown() {
        use std::sync::atomic::Ordering::Relaxed;
        let cancel = CancellationToken::new();
        let far = tokio::time::Instant::now() + Duration::from_secs(60);
        let now = std::time::Instant::now();

        // Inside the cooldown, a plain wake (a network change, a sighting)
        // doesn't end the wait.
        let signals = dial_signals();
        let mut last_wake_reset = Some(now);
        signals.wake.notify_one();
        let waited = tokio::time::timeout(
            Duration::from_millis(200),
            wait_before_redial(far, &signals, &mut last_wake_reset, &cancel),
        )
        .await;
        assert!(waited.is_err(), "a plain wake inside the cooldown ended the wait: {waited:?}");
        assert_eq!(last_wake_reset, Some(now));

        // Reconnect turned on does, and starts the backoff over: once.
        signals.reconnect_on.store(true, Relaxed);
        signals.wake.notify_one();
        let waited = tokio::time::timeout(
            Duration::from_secs(5),
            wait_before_redial(far, &signals, &mut last_wake_reset, &cancel),
        )
        .await;
        assert_eq!(waited, Ok(RedialWait::ReconnectOn));
        assert!(!signals.reconnect_on.load(Relaxed), "the Reconnect is spent");
        assert!(signals.own_change.load(Relaxed), "and marks a change on this device");
        assert_eq!(last_wake_reset, Some(now), "Reconnect doesn't use up the cooldown");

        // The flag alone, without its wake, ends nothing: only a wake is acted on.
        signals.reconnect_on.store(true, Relaxed);
        let soon = tokio::time::Instant::now() + Duration::from_millis(50);
        assert_eq!(wait_before_redial(soon, &signals, &mut last_wake_reset, &cancel).await, RedialWait::Over);
        signals.reconnect_on.store(false, Relaxed);

        // Outside the cooldown a plain wake ends it and starts the cooldown.
        let mut last_wake_reset = None;
        signals.wake.notify_one();
        let waited = tokio::time::timeout(
            Duration::from_secs(5),
            wait_before_redial(far, &signals, &mut last_wake_reset, &cancel),
        )
        .await;
        assert_eq!(waited, Ok(RedialWait::Over));
        assert!(last_wake_reset.is_some());

        cancel.cancel();
        assert_eq!(
            wait_before_redial(far, &signals, &mut last_wake_reset, &cancel).await,
            RedialWait::Cancelled
        );
    }

    #[tokio::test]
    async fn set_reconnect_marks_a_reconnect_for_the_supervisor_and_forgets_it_when_turned_off() {
        use std::sync::atomic::Ordering::Relaxed;
        let dir = tempfile::TempDir::new().unwrap();
        let info = DeviceInfo {
            name: "Test".into(),
            kind: DeviceKind::Desktop,
            os: "windows".into(),
            os_ver: "11".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
        };
        let mut config = NodeConfig::new(dir.path().to_path_buf(), info.clone(), "0.0.0-test");
        config.localsend_port = 0;
        let node = Node::start(config, Arc::new(crate::config::NoopPlatform)).await.unwrap();
        let peer = DeviceId([9; 32]);
        node.shared.store.upsert_peer(&peer, &DeviceInfo { name: "Phone".into(), ..info }, 1).unwrap();
        // A supervisor of the test's own, which nothing runs.
        let signals = dial_signals();
        lock(&node.shared.supervisors).insert(
            peer,
            Supervisor {
                wake: signals.wake.clone(),
                own_change: signals.own_change.clone(),
                reconnect_on: signals.reconnect_on.clone(),
                cancel: node.shared.cancel.child_token(),
            },
        );

        node.set_reconnect(peer, false).unwrap();
        assert!(!signals.reconnect_on.load(Relaxed));
        node.set_reconnect(peer, true).unwrap();
        assert!(signals.reconnect_on.load(Relaxed), "Reconnect is marked");
        assert!(signals.own_change.load(Relaxed), "and is a change on this device");
        assert!(
            tokio::time::timeout(Duration::from_secs(1), signals.wake.notified()).await.is_ok(),
            "with a wake"
        );
        // Off again before the supervisor got to it: nothing left to skip a backoff with.
        node.set_reconnect(peer, false).unwrap();
        assert!(!signals.reconnect_on.load(Relaxed), "turning it off forgets it");
        // On while already on changes nothing.
        node.set_reconnect(peer, true).unwrap();
        signals.reconnect_on.store(false, Relaxed);
        node.set_reconnect(peer, true).unwrap();
        assert!(!signals.reconnect_on.load(Relaxed), "on while on marks nothing");
        node.shutdown().await;
    }

    #[tokio::test]
    async fn await_dial_with_wake_preserves_non_usb_wake_on_error_and_interrupts_on_usb() {
        use std::sync::atomic::{AtomicBool, Ordering};

        // 1. Non-USB wake during a pending dial that fails must re-arm `wake`.
        let wake = Arc::new(Notify::new());
        let (tx, rx) = tokio::sync::oneshot::channel::<std::result::Result<(), ()>>();
        let wake_clone = wake.clone();
        let dial_task = tokio::spawn(async move {
            await_dial_with_wake(async move { rx.await.unwrap() }, &wake_clone, || false).await
        });
        tokio::task::yield_now().await;
        wake.notify_one();
        tokio::task::yield_now().await;
        tx.send(Err(())).unwrap();
        assert_eq!(dial_task.await.unwrap(), Some(Err(())));
        assert!(
            tokio::time::timeout(Duration::from_millis(50), wake.notified()).await.is_ok(),
            "wake arriving during a failed dial must not be lost"
        );

        // 2. Non-USB wake during a dial that succeeds must not leave a stale permit.
        let wake = Arc::new(Notify::new());
        let (tx, rx) = tokio::sync::oneshot::channel::<std::result::Result<(), ()>>();
        let wake_clone = wake.clone();
        let dial_task = tokio::spawn(async move {
            await_dial_with_wake(async move { rx.await.unwrap() }, &wake_clone, || false).await
        });
        tokio::task::yield_now().await;
        wake.notify_one();
        tokio::task::yield_now().await;
        tx.send(Ok(())).unwrap();
        assert_eq!(dial_task.await.unwrap(), Some(Ok(())));
        assert!(
            tokio::time::timeout(Duration::from_millis(30), wake.notified()).await.is_err(),
            "successful dial must not re-arm wake"
        );

        // 3. USB becoming ready interrupts the pending non-USB dial immediately.
        let wake = Arc::new(Notify::new());
        let usb = Arc::new(AtomicBool::new(false));
        let wake_clone = wake.clone();
        let usb_clone = usb.clone();
        let dial_task = tokio::spawn(async move {
            await_dial_with_wake(
                std::future::pending::<std::result::Result<(), ()>>(),
                &wake_clone,
                move || usb_clone.load(Ordering::SeqCst),
            )
            .await
        });
        tokio::task::yield_now().await;
        usb.store(true, Ordering::SeqCst);
        wake.notify_one();
        assert_eq!(tokio::time::timeout(Duration::from_secs(1), dial_task).await.unwrap().unwrap(), None);
    }
}

#[cfg(test)]
mod dial_step_tests {
    use super::*;

    /// A peer with no session that this device may dial: reconnecting on,
    /// a network up, no cable, the lower ID, and a fresh backoff.
    fn offline() -> DialView {
        DialView {
            reconnects: true,
            nothing_to_dial: false,
            usb_inbound: false,
            waited_for_usb: false,
            usb_outbound: false,
            higher_id: false,
            backoff_at_min: true,
            own_change: false,
        }
    }

    #[test]
    fn the_lower_id_dials_at_once() {
        assert_eq!(dial_step(offline()), DialStep::Dial);
        assert_eq!(dial_step(DialView { backoff_at_min: false, ..offline() }), DialStep::Dial);
    }

    #[test]
    fn nothing_is_dialed_with_reconnecting_off_or_no_network() {
        assert_eq!(dial_step(DialView { reconnects: false, ..offline() }), DialStep::Idle);
        assert_eq!(dial_step(DialView { nothing_to_dial: true, ..offline() }), DialStep::Idle);
        // Not even through a cable, or as the device that would defer.
        let plugged = DialView { usb_inbound: true, usb_outbound: true, higher_id: true, ..offline() };
        assert_eq!(dial_step(DialView { reconnects: false, ..plugged }), DialStep::Idle);
    }

    #[test]
    fn a_plugged_in_phone_lets_the_pc_dial_first_once_per_plug_in() {
        let plugged = DialView { usb_inbound: true, ..offline() };
        assert_eq!(dial_step(plugged), DialStep::AwaitUsbDial);
        assert_eq!(dial_step(DialView { higher_id: true, ..plugged }), DialStep::AwaitUsbDial);
        // The PC didn't dial in its grace: this phone dials itself.
        assert_eq!(dial_step(DialView { waited_for_usb: true, ..plugged }), DialStep::Dial);
    }

    #[test]
    fn of_two_devices_coming_up_together_the_higher_id_defers() {
        let higher = DialView { higher_id: true, ..offline() };
        assert_eq!(dial_step(higher), DialStep::DeferThenDial);
        // Only on a first dial: after a failed one it dials on its backoff.
        assert_eq!(dial_step(DialView { backoff_at_min: false, ..higher }), DialStep::Dial);
        // A USB tunnel it can dial through is ready: no reason to wait.
        assert_eq!(dial_step(DialView { usb_outbound: true, ..higher }), DialStep::Dial);
    }

    #[test]
    fn the_higher_id_dials_at_once_after_a_change_on_its_own_side() {
        // Its network came back, or Reconnect was turned on: the other device
        // is waiting out its backoff, not dialing.
        let higher = DialView { higher_id: true, own_change: true, ..offline() };
        assert_eq!(dial_step(higher), DialStep::Dial);
        // Still nothing while there's nothing it may dial.
        assert_eq!(dial_step(DialView { nothing_to_dial: true, ..higher }), DialStep::Idle);
        assert_eq!(dial_step(DialView { reconnects: false, ..higher }), DialStep::Idle);
    }

    #[test]
    fn a_session_that_lasted_or_was_replaced_redials_at_once() {
        assert_eq!(session_ended(STABLE_SESSION, Duration::from_secs(64), false), SessionEnded::Redial);
        // Replaced by a newer session: nothing to wait out, however short it was.
        assert_eq!(session_ended(Duration::from_secs(2), Duration::from_secs(8), true), SessionEnded::Redial);
        assert_eq!(session_ended(Duration::from_secs(150), BACKOFF_MIN, true), SessionEnded::Redial);
    }

    #[test]
    fn a_session_that_ended_early_waits_and_forgets_non_lan_paths_only_if_very_short() {
        assert_eq!(
            session_ended(Duration::from_secs(150), Duration::from_secs(8), false),
            SessionEnded::Wait {
                wait: Duration::from_secs(8),
                next: Duration::from_secs(16),
                purge_non_lan: false
            }
        );
        assert_eq!(
            session_ended(SHORT_SESSION, BACKOFF_MIN, false),
            SessionEnded::Wait { wait: BACKOFF_MIN, next: Duration::from_secs(2), purge_non_lan: false }
        );
        assert_eq!(
            session_ended(Duration::from_secs(2), BACKOFF_MAX, false),
            SessionEnded::Wait { wait: BACKOFF_MAX, next: BACKOFF_MAX, purge_non_lan: true }
        );
    }
}

#[cfg(test)]
mod wake_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn a_wake_between_the_check_and_the_wait_is_not_lost() {
        let notify = Notify::new();
        let cancel = CancellationToken::new();
        let checks = AtomicUsize::new(0);
        // The first check fails and the state changes right after it, before the
        // wait starts: exactly the window a wake-up registered after the check
        // would miss, leaving the wait to run into the far deadline.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        let found = tokio::time::timeout(
            Duration::from_secs(5),
            wait_until_notified(&notify, deadline, &cancel, || {
                if checks.fetch_add(1, Ordering::SeqCst) == 0 {
                    notify.notify_waiters();
                    None
                } else {
                    Some("connected")
                }
            }),
        )
        .await
        .expect("the wake-up was lost");
        assert_eq!(found, Some("connected"));
        assert_eq!(checks.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn waiting_gives_up_at_the_deadline_and_on_cancel() {
        let notify = Notify::new();
        let cancel = CancellationToken::new();
        let deadline = tokio::time::Instant::now() + Duration::from_millis(50);
        let found: Option<()> = wait_until_notified(&notify, deadline, &cancel, || None).await;
        assert_eq!(found, None);

        cancel.cancel();
        let far = tokio::time::Instant::now() + Duration::from_secs(60);
        let found: Option<()> =
            tokio::time::timeout(Duration::from_secs(5), wait_until_notified(&notify, far, &cancel, || None))
                .await
                .expect("cancel ends the wait");
        assert_eq!(found, None);
    }

    #[tokio::test]
    async fn a_later_wake_from_another_task_ends_the_wait() {
        let notify = Arc::new(Notify::new());
        let cancel = CancellationToken::new();
        let ready = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (n, r) = (notify.clone(), ready.clone());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            r.store(true, Ordering::SeqCst);
            n.notify_waiters();
        });
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        let found = tokio::time::timeout(
            Duration::from_secs(5),
            wait_until_notified(&notify, deadline, &cancel, || ready.load(Ordering::SeqCst).then_some(())),
        )
        .await
        .expect("the wake-up ends the wait well before the deadline");
        assert_eq!(found, Some(()));
    }
}

/// An incoming transfer whose receive attempt has ended still ends its row
/// on Cancel, whatever the sender knows of it (#1055).
#[cfg(test)]
mod stuck_incoming_tests {
    use super::*;
    use crate::config::NoopPlatform;
    use crate::transfer::{Direction, Transfer, TransferState};
    use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

    async fn node(dir: &tempfile::TempDir) -> Node {
        let mut config = NodeConfig::new(
            dir.path().to_path_buf(),
            DeviceInfo {
                name: "Test".into(),
                kind: DeviceKind::Desktop,
                os: "windows".into(),
                os_ver: "11".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
            },
            "0.0.0-test",
        );
        config.lan_discovery = false;
        config.localsend_port = 0;
        Node::start(config, Arc::new(NoopPlatform)).await.unwrap()
    }

    const SENDER: DeviceId = DeviceId([7; 32]);

    fn shown(id: &str, state: TransferState) -> Transfer {
        Transfer {
            id: id.into(),
            device: SENDER,
            direction: Direction::Incoming,
            names: vec!["movie.bin".into()],
            files: 1,
            total: 100,
            done: 40,
            state,
            recording: false,
            markers: Vec::new(),
            open_on_arrival: false,
            share_on_arrival: false,
        }
    }

    /// What a receive attempt does up to `state`: registers, shows it
    /// running, then ends paused or waiting. Returns the attempt's token.
    fn attempt_ended(node: &Node, id: &str, state: TransferState) -> CancellationToken {
        let shared = &node.shared;
        let cancel = CancellationToken::new();
        let _ = shared.register_transfer_control(id, SENDER, Direction::Incoming, cancel.clone());
        shared.emit(NodeEvent::Transfer(shown(id, TransferState::Running)));
        let t = shown(id, state);
        shared.emit(NodeEvent::Transfer(t.clone()));
        assert!(shared.incoming_attempt_ended(id, SENDER, &t, &cancel));
        cancel
    }

    fn part_dir(node: &Node, id: &str) -> std::path::PathBuf {
        let dir = node.shared.incoming_dir().join(SENDER.to_string()).join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("0.part"), b"partial").unwrap();
        dir
    }

    async fn next_state(events: &mut broadcast::Receiver<NodeEvent>, id: &str) -> Option<TransferState> {
        let wait = async {
            loop {
                match events.recv().await {
                    Ok(NodeEvent::Transfer(t)) if t.id == id => return t.state,
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => panic!("events closed"),
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(2), wait).await.ok()
    }

    fn has_record(node: &Node, id: &str) -> bool {
        lock(&node.shared.transfers).contains_key(id)
    }

    async fn gone(path: &std::path::Path) -> bool {
        for _ in 0..100 {
            if !path.exists() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }

    #[tokio::test]
    async fn paused_then_resumed_with_no_answer_then_cancelled_ends_the_row() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let partial = part_dir(&node, "t1");
        let cancel = attempt_ended(&node, "t1", TransferState::Paused);
        assert!(!lock(&node.shared.transfers)["t1"].running, "the attempt no longer runs");

        let mut events = node.events();
        // The sender doesn't have it any more: nothing answers the resume.
        node.resume_transfer("t1");
        assert!(has_record(&node, "t1"), "resume keeps the record until data arrives");
        assert!(lock(&node.shared.transfers)["t1"].paused_transfer.is_some());

        node.cancel_transfer("t1");
        assert_eq!(next_state(&mut events, "t1").await, Some(TransferState::Cancelled));
        assert!(!has_record(&node, "t1"));
        assert!(cancel.is_cancelled());
        assert!(gone(&partial).await, "what arrived is removed");
        node.shutdown().await;
    }

    #[tokio::test]
    async fn incoming_staging_keeps_original_folder_across_downloads_dir_change_and_custom_target() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let first_dir = dir.path().join("drive-d");
        let second_dir = dir.path().join("drive-e");
        std::fs::create_dir_all(&first_dir).unwrap();
        std::fs::create_dir_all(&second_dir).unwrap();

        node.set_downloads_dir(first_dir.clone());
        let (save1, staging1) = node.shared.prepare_incoming_staging(SENDER, "offer-mid").unwrap();
        assert_eq!(save1, first_dir);
        assert!(staging1.on_destination);
        assert!(staging1.dir.starts_with(first_dir.join(transfer::INCOMING_STAGING_DIR)));
        std::fs::write(staging1.dir.join("0.part"), b"partial").unwrap();

        // User changes save folder mid-transfer; resuming `offer-mid` keeps `first_dir` and its `.part`.
        node.set_downloads_dir(second_dir.clone());
        let (save_resumed, staging_resumed) =
            node.shared.prepare_incoming_staging(SENDER, "offer-mid").unwrap();
        assert_eq!(save_resumed, first_dir);
        assert_eq!(staging_resumed.dir, staging1.dir);
        assert!(staging_resumed.dir.join("0.part").exists());

        // A new transfer uses the new `second_dir`.
        let (save_new, staging_new) = node.shared.prepare_incoming_staging(SENDER, "offer-new").unwrap();
        assert_eq!(save_new, second_dir);
        assert!(staging_new.on_destination);
        assert!(staging_new.dir.starts_with(second_dir.join(transfer::INCOMING_STAGING_DIR)));

        // Custom per-transfer target (Photos > Save to PC) stages on that target's volume.
        let custom_dir = dir.path().join("photos-custom");
        std::fs::create_dir_all(&custom_dir).unwrap();
        node.shared.set_incoming_save_to(SENDER, "offer-photo", custom_dir.clone());
        let (save_photo, staging_photo) =
            node.shared.prepare_incoming_staging(SENDER, "offer-photo").unwrap();
        assert_eq!(save_photo, custom_dir);
        assert!(staging_photo.on_destination);
        assert!(staging_photo.dir.starts_with(custom_dir.join(transfer::INCOMING_STAGING_DIR)));

        // Cancellation cleans up staging in the original folder even after `set_downloads_dir`.
        node.shared.remove_incoming_staging_for(SENDER, "offer-mid").await;
        assert!(!staging1.dir.exists());

        node.shutdown().await;
    }

    #[tokio::test]
    async fn incoming_targets_are_isolated_by_peer_and_wait_for_pending_photo_target() {
        const OTHER_PEER: DeviceId = DeviceId([0x44; 32]);

        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let dir_a = dir.path().join("peer-a");
        let dir_b = dir.path().join("peer-b");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();

        // Peer A gets a custom save folder for `shared-offer`; Peer B cannot claim it.
        node.shared.set_incoming_save_to(SENDER, "shared-offer", dir_a.clone());
        let (save_a, staging_a) = node.shared.prepare_incoming_staging(SENDER, "shared-offer").unwrap();
        assert_eq!(save_a, dir_a);
        std::fs::write(staging_a.dir.join("0.part"), b"peer-a-data").unwrap();

        // Peer B sending cancel or preparing the same offer ID must NOT touch Peer A's staging.
        node.shared.cancel_transfer_from_peer("shared-offer", OTHER_PEER).await;
        assert!(staging_a.dir.join("0.part").exists(), "Peer B cancel must not delete Peer A's staging");

        node.shared.set_incoming_save_to(OTHER_PEER, "shared-offer", dir_b.clone());
        let (save_b, staging_b) = node.shared.prepare_incoming_staging(OTHER_PEER, "shared-offer").unwrap();
        assert_eq!(save_b, dir_b);
        assert_ne!(staging_a.dir, staging_b.dir);
        assert!(staging_a.dir.join("0.part").exists());

        // An early `FILES_OFFER` arriving while `PHOTOS_GET` is in-flight waits for `set_incoming_save_to`.
        let custom_photo = dir.path().join("photo-custom");
        std::fs::create_dir_all(&custom_photo).unwrap();
        let pending_guard = node.shared.begin_pending_photo_fetch(SENDER);
        let shared_rx = node.shared.clone();
        let waiter = tokio::spawn(async move {
            shared_rx.wait_for_pending_photo_target(SENDER, "photo-race").await;
            shared_rx.prepare_incoming_staging(SENDER, "photo-race").unwrap()
        });
        tokio::time::sleep(Duration::from_millis(40)).await;
        node.shared.set_incoming_save_to(SENDER, "photo-race", custom_photo.clone());
        drop(pending_guard);

        let (resolved_save, resolved_staging) = waiter.await.unwrap();
        assert_eq!(resolved_save, custom_photo);
        assert!(resolved_staging.on_destination);
        assert!(resolved_staging.dir.starts_with(custom_photo.join(transfer::INCOMING_STAGING_DIR)));

        node.shutdown().await;
    }

    #[tokio::test]
    async fn remembered_staging_roots_survive_unplugged_drives_and_resume_after_restart() {
        let data_dir = tempfile::TempDir::new().unwrap();
        let custom_dir = data_dir.path().join("backup-volume");
        std::fs::create_dir_all(&custom_dir).unwrap();
        let unplugged_parent = data_dir.path().join("unplugged-volume");
        let unplugged_root = unplugged_parent.join(transfer::INCOMING_STAGING_DIR);

        // First run: stage a custom-folder transfer and persist an unplugged root alongside an invalid entry.
        {
            let first = node(&data_dir).await;
            first.shared.set_incoming_save_to(SENDER, "offer-restart", custom_dir.clone());
            let (save, staging) = first.shared.prepare_incoming_staging(SENDER, "offer-restart").unwrap();
            assert_eq!(save, custom_dir);
            std::fs::write(staging.dir.join("0.part"), b"halfway").unwrap();
            first.shared.remember_staging_root(unplugged_root.clone());

            // Also inject a bogus non-`.nectarlink-incoming` path on disk to verify load validation.
            let roots_path = data_dir.path().join("incoming_roots.json");
            let mut raw: Vec<std::path::PathBuf> =
                serde_json::from_slice(&std::fs::read(&roots_path).unwrap()).unwrap();
            raw.push(data_dir.path().join("not-a-staging-root"));
            std::fs::write(&roots_path, serde_json::to_vec(&raw).unwrap()).unwrap();
            first.shutdown().await;
        }

        // Second run (restart): fresh in-memory maps, loaded only from `incoming_roots.json`.
        let second = node(&data_dir).await;
        // Let startup background root sweeps finish.
        tokio::time::sleep(Duration::from_millis(80)).await;
        {
            let loaded = lock(&second.shared.remembered_staging_roots);
            assert!(
                loaded.contains(&unplugged_root),
                "root on an unplugged drive must not be forgotten on startup"
            );
            assert!(
                !loaded.contains(&data_dir.path().join("not-a-staging-root")),
                "invalid non-.nectarlink-incoming path must be ignored on load"
            );
        }

        // Resuming `offer-restart` after restart finds its partial in `custom_dir` (not `downloads_dir`).
        let (resumed_save, resumed_staging) =
            second.shared.prepare_incoming_staging(SENDER, "offer-restart").unwrap();
        assert_eq!(resumed_save, custom_dir);
        assert!(resumed_staging.on_destination);
        assert_eq!(std::fs::read(resumed_staging.dir.join("0.part")).unwrap(), b"halfway");

        // Cancelling after clearing in-memory targets still finds and removes the partial via remembered roots.
        second.shared.clear_incoming_target(SENDER, "offer-restart");
        second.shared.remove_incoming_staging_for(SENDER, "offer-restart").await;
        assert!(!resumed_staging.dir.exists());

        second.shutdown().await;
    }

    #[tokio::test]
    async fn peer_isolation_covers_incoming_turns_transfer_control_and_photo_quiet_marks() {
        const OTHER_PEER: DeviceId = DeviceId([0x55; 32]);

        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let shared = &node.shared;

        // 1. `incoming_turns` is peer-isolated: Peer B's turn does not cancel Peer A's turn.
        let turn_a = shared.incoming_turn(SENDER, "col-1").await;
        let turn_b = tokio::time::timeout(Duration::from_secs(2), shared.incoming_turn(OTHER_PEER, "col-1"))
            .await
            .expect("different peer should not block on Peer A's turn");
        assert!(!turn_a.stop.is_cancelled(), "Peer B must not cancel Peer A's incoming turn");
        drop(turn_b);
        drop(turn_a);

        // 2. `transfers` rejects a second peer reusing an active incoming offer ID.
        let cancel_a = CancellationToken::new();
        assert!(shared.try_register_incoming_transfer("col-2", SENDER, cancel_a.clone()).is_ok());
        assert!(shared.is_transfer_owned_by_other_peer("col-2", OTHER_PEER));
        assert_eq!(
            shared.try_register_incoming_transfer("col-2", OTHER_PEER, CancellationToken::new()).err(),
            Some(IncomingRegisterError::IdInUse)
        );
        shared.unregister_incoming_transfer("col-2", OTHER_PEER);
        assert!(has_record(&node, "col-2"), "Peer B must not unregister Peer A's transfer");
        shared.unregister_incoming_transfer("col-2", SENDER);
        assert!(!has_record(&node, "col-2"));

        // 3. `PHOTO_TRANSFERS` and `QUIET_TRANSFERS` are peer-isolated.
        transfer::mark_photo_transfer(shared, SENDER, "col-photo");
        assert!(!transfer::take_photo_transfer(OTHER_PEER, "col-photo"));
        assert!(transfer::take_photo_transfer(SENDER, "col-photo"));

        transfer::mark_quiet_transfer(shared, SENDER, "col-quiet");
        assert!(!transfer::take_quiet_transfer(OTHER_PEER, "col-quiet"));
        assert!(transfer::take_quiet_transfer(SENDER, "col-quiet"));

        node.shutdown().await;
    }

    #[tokio::test]
    async fn paused_resume_accept_write_failure_preserves_control_and_cancel_cleans_up() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let partial = part_dir(&node, "t-write-fail");
        let _cancel = attempt_ended(&node, "t-write-fail", TransferState::Paused);
        assert!(!lock(&node.shared.transfers)["t-write-fail"].running);

        // 1. A failed `FILES_ACCEPT` write during resume must leave the prior
        //    `Paused` TransferControl and its `.part` file intact so resume/cancel still work.
        let res = transfer::accept_and_register_incoming(
            &node.shared,
            SENDER,
            "t-write-fail",
            &partial,
            &[7],
            async { Err::<(), ()>(()) },
        )
        .await;
        assert_eq!(res.err(), Some(transfer::AcceptIncomingError::WriteFailed));
        assert!(has_record(&node, "t-write-fail"), "paused control must survive failed ACCEPT write");
        assert!(!lock(&node.shared.transfers)["t-write-fail"].running);
        assert!(partial.join("0.part").exists(), "partial data must stay on disk");

        // Resume still finds the preserved Paused record instead of becoming a no-op.
        node.resume_transfer("t-write-fail");
        assert!(lock(&node.shared.transfers)["t-write-fail"].paused_transfer.is_some());

        // 2. If Cancel lands while `write_frame(ACCEPT)` is in flight and the write
        //    then fails, Cancel emits `Cancelled`, removes the staging dir, and the
        //    failing receive leaves no stuck control entry behind.
        let mut events = node.events();
        let write_started = Arc::new(tokio::sync::Notify::new());
        let release_write = Arc::new(tokio::sync::Notify::new());
        let shared_rx = node.shared.clone();
        let partial_rx = partial.clone();
        let started_tx = write_started.clone();
        let release_rx = release_write.clone();
        let accept_task = tokio::spawn(async move {
            transfer::accept_and_register_incoming(
                &shared_rx,
                SENDER,
                "t-write-fail",
                &partial_rx,
                &[7],
                async move {
                    started_tx.notify_one();
                    release_rx.notified().await;
                    Err::<(), ()>(())
                },
            )
            .await
        });
        write_started.notified().await;

        node.cancel_transfer("t-write-fail");
        assert_eq!(next_state(&mut events, "t-write-fail").await, Some(TransferState::Cancelled));
        assert!(!has_record(&node, "t-write-fail"));
        assert!(gone(&partial).await, "cancel during ACCEPT write must delete partials");

        release_write.notify_one();
        let task_res = accept_task.await.unwrap();
        assert_eq!(task_res.err(), Some(transfer::AcceptIncomingError::WriteFailed));
        assert!(!has_record(&node, "t-write-fail"), "failed ACCEPT write must not leave a stuck row");

        node.shutdown().await;
    }

    #[tokio::test]
    async fn localsend_sentinel_transfer_is_isolated_from_remote_peers() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let shared = &node.shared;

        // LocalSend registers transfers under the `DeviceId([0; 32])` sentinel.
        // No remote peer may hijack, end, or unregister that transfer ID.
        let ls_cancel = CancellationToken::new();
        shared.register_transfer("ls-sentinel-1", ls_cancel.clone());
        assert!(shared.is_transfer_owned_by_other_peer("ls-sentinel-1", SENDER));
        assert_eq!(
            shared.try_register_incoming_transfer("ls-sentinel-1", SENDER, CancellationToken::new()).err(),
            Some(IncomingRegisterError::IdInUse)
        );
        let t = shown("ls-sentinel-1", TransferState::Paused);
        // A remote peer's attempt ending leaves the LocalSend record alone (its
        // return value only tells that attempt whether it was cancelled).
        let _ = shared.incoming_attempt_ended("ls-sentinel-1", SENDER, &t, &CancellationToken::new());
        let _ = shared.incoming_attempt_ended("ls-sentinel-1", SENDER, &t, &ls_cancel);
        shared.unregister_incoming_transfer("ls-sentinel-1", SENDER);
        assert!(
            has_record(&node, "ls-sentinel-1"),
            "remote peer must not remove LocalSend sentinel transfer"
        );

        shared.unregister_transfer("ls-sentinel-1");
        assert!(!has_record(&node, "ls-sentinel-1"));

        node.shutdown().await;
    }

    #[tokio::test]
    async fn prepare_incoming_staging_async_skips_unresponsive_roots_and_resumes_from_remembered_root() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let custom_dir = dir.path().join("custom-share");
        let root = custom_dir.join(transfer::INCOMING_STAGING_DIR);
        let partial_dir = root.join(SENDER.to_string()).join("offer-async-resume");
        std::fs::create_dir_all(&partial_dir).unwrap();
        std::fs::write(partial_dir.join("0.part"), b"saved").unwrap();
        node.shared.remember_staging_root(root.clone());

        // When cooled down as unresponsive, brand-new/unknown probes skip this root
        // and fall back to the default downloads folder without probing it.
        node.shared.mark_staging_root_unresponsive(root.clone());
        let (save_skipped, staging_skipped) =
            node.shared.prepare_incoming_staging_async(SENDER, "offer-async-resume").await.unwrap();
        assert_eq!(save_skipped, node.shared.downloads_dir());
        assert_ne!(staging_skipped.dir, partial_dir);

        // Once cooldown clears (and target isn't cached), async staging resumes from
        // the remembered custom root without holding `remembered_staging_roots` during I/O.
        node.shared.clear_incoming_target(SENDER, "offer-async-resume");
        node.shared.remove_incoming_staging_for(SENDER, "offer-async-resume").await;
        std::fs::create_dir_all(&partial_dir).unwrap();
        std::fs::write(partial_dir.join("0.part"), b"saved").unwrap();
        lock(&node.shared.unresponsive_staging_roots).clear();
        let (save_resumed, staging_resumed) =
            node.shared.prepare_incoming_staging_async(SENDER, "offer-async-resume").await.unwrap();
        assert_eq!(save_resumed, custom_dir);
        assert_eq!(staging_resumed.dir, partial_dir);
        assert!(staging_resumed.on_destination);

        node.shutdown().await;
    }

    #[tokio::test]
    async fn waiting_then_cancelled_here_ends_the_row() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let partial = part_dir(&node, "t2");
        let _ = attempt_ended(&node, "t2", TransferState::Waiting);
        assert!(has_record(&node, "t2"), "a waiting transfer keeps its record");

        let mut events = node.events();
        node.cancel_transfer("t2");
        assert_eq!(next_state(&mut events, "t2").await, Some(TransferState::Cancelled));
        assert!(!has_record(&node, "t2"));
        assert!(gone(&partial).await);
        node.shutdown().await;
    }

    #[tokio::test]
    async fn waiting_then_cancelled_by_the_sender_ends_the_row() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let partial = part_dir(&node, "t3");
        let _ = attempt_ended(&node, "t3", TransferState::Waiting);

        let mut events = node.events();
        node.shared.cancel_transfer_from_peer("t3", SENDER).await;
        assert_eq!(next_state(&mut events, "t3").await, Some(TransferState::Cancelled));
        assert!(!has_record(&node, "t3"));
        assert!(!partial.exists());
        node.shutdown().await;
    }

    #[tokio::test]
    async fn paused_then_cancelled_by_the_sender_ends_the_row() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let partial = part_dir(&node, "t4");
        let _ = attempt_ended(&node, "t4", TransferState::Paused);
        node.resume_transfer("t4");

        let mut events = node.events();
        node.shared.cancel_transfer_from_peer("t4", SENDER).await;
        assert_eq!(next_state(&mut events, "t4").await, Some(TransferState::Cancelled));
        assert!(!has_record(&node, "t4"));
        assert!(!partial.exists());
        node.shutdown().await;
    }

    #[tokio::test]
    async fn a_cancel_for_a_transfer_with_no_record_ends_a_row_still_shown() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        node.shared.emit(NodeEvent::Transfer(shown("t5", TransferState::Waiting)));
        node.shared.emit(NodeEvent::Transfer(shown("t6", TransferState::Waiting)));
        let partial = part_dir(&node, "t5");

        let mut events = node.events();
        node.shared.cancel_transfer_from_peer("t5", SENDER).await;
        assert_eq!(next_state(&mut events, "t5").await, Some(TransferState::Cancelled));
        assert!(!partial.exists());

        node.cancel_transfer("t6");
        assert_eq!(next_state(&mut events, "t6").await, Some(TransferState::Cancelled));
        node.shutdown().await;
    }

    #[tokio::test]
    async fn unpairing_stops_the_usb_helper_started_for_that_phone() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let other = DeviceId([9; 32]);
        let helper = tokio::spawn(std::future::pending::<()>());
        let kept = tokio::spawn(std::future::pending::<()>());
        node.shared.usb_helpers.lock().unwrap().insert(SENDER, ("serial-a".into(), helper));
        node.shared.usb_helpers.lock().unwrap().insert(other, ("serial-b".into(), kept));
        let _ = node.shared.forget_peer(&SENDER).await;
        let (gone, kept) = {
            let helpers = node.shared.usb_helpers.lock().unwrap();
            (!helpers.contains_key(&SENDER), helpers.contains_key(&other))
        };
        assert!(gone, "the unpaired phone's helper is stopped");
        assert!(kept, "another phone's helper keeps running");
        node.shutdown().await;
    }

    #[tokio::test]
    async fn a_cancel_for_an_unknown_transfer_shows_nothing_new() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let partial = part_dir(&node, "t7");
        // Shown as finished already, and from another device.
        node.shared.emit(NodeEvent::Transfer(shown("t8", TransferState::Cancelled)));

        let mut events = node.events();
        node.shared.cancel_transfer_from_peer("t7", SENDER).await;
        assert!(!partial.exists(), "the sender's cancel still removes what arrived");
        node.shared.cancel_transfer_from_peer("t8", SENDER).await;
        node.cancel_transfer("t8");
        node.cancel_transfer("t9");
        assert_eq!(next_state(&mut events, "t7").await, None);
        assert_eq!(next_state(&mut events, "t8").await, None);
        assert_eq!(next_state(&mut events, "t9").await, None);
        node.shutdown().await;
    }

    #[tokio::test]
    async fn old_partials_are_swept_before_the_node_can_receive() {
        // The sweep removes a peer's folder it finds empty. Still running after start, it
        // took one a test had just made, between that and the transfer's own folder.
        let dir = tempfile::TempDir::new().unwrap();
        let left = dir.path().join("incoming").join(SENDER.to_string());
        std::fs::create_dir_all(&left).unwrap();
        let node = node(&dir).await;
        assert!(!left.exists(), "the sweep is done when the node starts");
        node.shutdown().await;
    }

    #[tokio::test]
    async fn a_cancel_while_the_attempt_stops_is_left_to_the_attempt() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let shared = &node.shared;
        let cancel = CancellationToken::new();
        let _ = shared.register_transfer_control("t10", SENDER, Direction::Incoming, cancel.clone());
        shared.emit(NodeEvent::Transfer(shown("t10", TransferState::Running)));

        let mut events = node.events();
        // Still running: the attempt reports it.
        node.cancel_transfer("t10");
        assert_eq!(next_state(&mut events, "t10").await, None);
        assert!(has_record(&node, "t10"));
        // It was already stopping as paused: told to report the cancel instead.
        assert!(!shared.incoming_attempt_ended("t10", SENDER, &shown("t10", TransferState::Paused), &cancel));
        assert!(!has_record(&node, "t10"));
        node.shutdown().await;
    }

    #[tokio::test]
    async fn peer_cancel_removes_queued_outgoing_item_and_sticks_across_restart() {
        let dir = tempfile::TempDir::new().unwrap();
        {
            let node = node(&dir).await;
            let payload = crate::QueuePayload::Files {
                share_on_arrival: false,
                files: vec![crate::QueuedFileSpec {
                    path: dir.path().join("movie.mkv"),
                    uri: None,
                    name: "movie.mkv".into(),
                    folder: None,
                    size: 4096,
                    mtime_ms: 1,
                    staged: false,
                    blake3: None,
                }],
            };
            node.shared
                .store
                .enqueue_send_item("q-cancelled-by-peer", &SENDER, &payload, None, crate::now_unix_ms())
                .unwrap();

            let mut events = node.events();
            node.shared.cancel_transfer_from_peer("q-cancelled-by-peer", SENDER).await;
            assert_eq!(
                next_state(&mut events, "q-cancelled-by-peer").await,
                Some(TransferState::Cancelled),
                "peer cancel on queued outgoing item must report Cancelled"
            );
            assert!(
                node.send_queue(Some(SENDER)).unwrap().is_empty(),
                "peer cancel must delete the queued outgoing item from send_queue"
            );
            assert!(node.shared.is_transfer_cancelled(SENDER, "q-cancelled-by-peer"));
            node.shutdown().await;
        }

        // After restarting the node, the cancel still sticks for both outgoing and incoming.
        let restarted = node(&dir).await;
        assert!(restarted.shared.is_transfer_cancelled(SENDER, "q-cancelled-by-peer"));
        let (cancel, _) =
            restarted.shared.ensure_transfer_control("q-cancelled-by-peer", SENDER, Direction::Outgoing);
        assert!(cancel.is_cancelled(), "ensure_transfer_control must not revive a cancelled transfer");
        let partial = part_dir(&restarted, "q-cancelled-by-peer");
        let res = transfer::accept_and_register_incoming(
            &restarted.shared,
            SENDER,
            "q-cancelled-by-peer",
            &partial,
            &[0],
            async { Ok::<(), ()>(()) },
        )
        .await;
        assert_eq!(res.err(), Some(transfer::AcceptIncomingError::Cancelled));
        restarted.shutdown().await;
    }

    #[tokio::test]
    async fn unseen_peer_cancel_and_offline_local_cancel_block_future_offers_and_queue_notification() {
        const OTHER_PEER: DeviceId = DeviceId([0x66; 32]);

        let dir = tempfile::TempDir::new().unwrap();
        {
            let node = node(&dir).await;

            // 1. A cancel arriving before any offer for that ID still sticks.
            node.shared.cancel_transfer_from_peer("early-cancel", SENDER).await;
            let early_dir = part_dir(&node, "early-cancel");
            let res = transfer::accept_and_register_incoming(
                &node.shared,
                SENDER,
                "early-cancel",
                &early_dir,
                &[0],
                async { Ok::<(), ()>(()) },
            )
            .await;
            assert_eq!(res.err(), Some(transfer::AcceptIncomingError::Cancelled));
            // Peer-isolated: another peer using the same ID is unaffected.
            assert!(
                node.shared
                    .try_register_incoming_transfer("early-cancel", OTHER_PEER, CancellationToken::new())
                    .is_ok()
            );

            // 2. Cancelling an incoming transfer locally while the sender is offline persists
            //    the cancel and queues a pending `files.cancel` notification for reconnect.
            let _ = attempt_ended(&node, "offline-cancel", TransferState::Waiting);
            node.cancel_transfer("offline-cancel");
            assert_eq!(
                node.shared.store.pending_cancel_notifications(&SENDER).unwrap(),
                vec!["offline-cancel".to_owned()]
            );
            node.shutdown().await;
        }

        // After restart, the offline cancel still rejects a resumed offer and still owes `files.cancel`.
        let restarted = node(&dir).await;
        assert_eq!(
            restarted.shared.store.pending_cancel_notifications(&SENDER).unwrap(),
            vec!["offline-cancel".to_owned()]
        );
        let offline_dir = part_dir(&restarted, "offline-cancel");
        let res = transfer::accept_and_register_incoming(
            &restarted.shared,
            SENDER,
            "offline-cancel",
            &offline_dir,
            &[10],
            async { Ok::<(), ()>(()) },
        )
        .await;
        assert_eq!(res.err(), Some(transfer::AcceptIncomingError::Cancelled));
        assert!(gone(&offline_dir).await, "rejecting a cancelled offer removes leftover partials");
        restarted.shutdown().await;
    }
}

/// Editing a clip changes what its Timeline row shows and matches.
#[cfg(test)]
mod clip_edit_tests {
    use super::*;
    use crate::config::NoopPlatform;
    use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

    async fn node(dir: &tempfile::TempDir) -> Node {
        let mut config = NodeConfig::new(
            dir.path().to_path_buf(),
            DeviceInfo {
                name: "Test".into(),
                kind: DeviceKind::Desktop,
                os: "windows".into(),
                os_ver: "11".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
            },
            "0.0.0-test",
        );
        config.lan_discovery = false;
        config.localsend_port = 0;
        Node::start(config, Arc::new(NoopPlatform)).await.unwrap()
    }

    const PHONE: DeviceId = DeviceId([9; 32]);

    fn clip_rows(node: &Node, search: Option<&str>) -> Vec<crate::TimelineEntry> {
        let query = crate::TimelineQuery {
            kind: Some(crate::TimelineKind::Clip),
            search: search.map(str::to_owned),
            ..Default::default()
        };
        node.timeline_page(&query).unwrap().entries
    }

    #[tokio::test]
    async fn an_edited_clip_shows_and_matches_only_its_new_text_in_the_timeline() {
        let dir = tempfile::TempDir::new().unwrap();
        let node = node(&dir).await;
        let (id, evicted) = node
            .shared
            .clipboard_history
            .record_text_with_id("dinner at eight, bring the spare key", "Pixel", true)
            .unwrap();
        node.shared.record_timeline_clip(PHONE, "Pixel", true, "text", id.clone(), evicted);
        assert_eq!(clip_rows(&node, Some("spare")).len(), 1);

        let mut events = node.events();
        node.edit_clipboard_history_text(&id, "dinner at eight").unwrap();

        let rows = clip_rows(&node, None);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].ref_id.as_deref(), Some(id.as_str()));
        assert_eq!(rows[0].title, "dinner at eight");
        assert!(clip_rows(&node, Some("spare")).is_empty());
        assert_eq!(clip_rows(&node, Some("dinner")).len(), 1);

        // Every Timeline view reloads, even one that only listens for Timeline changes.
        let mut timeline_changed = false;
        while let Ok(event) = events.try_recv() {
            timeline_changed |= matches!(event, NodeEvent::TimelineChanged);
        }
        assert!(timeline_changed);

        // A refused edit changes nothing.
        assert!(node.edit_clipboard_history_text(&id, "   ").is_err());
        assert_eq!(clip_rows(&node, None)[0].title, "dinner at eight");
        node.shutdown().await;
    }
}

#[cfg(test)]
mod local_capability_tests {
    use super::*;

    fn local(kind: DeviceKind, extra: &[&str]) -> LocalState {
        LocalState {
            app_version: "0.0.0-test".into(),
            device: DeviceInfo {
                name: "Test".into(),
                kind,
                os: "linux".into(),
                os_ver: "6.12".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
            },
            install_key: None,
            power: PowerLevel::NotApplicable,
            extra_capabilities: extra.iter().map(|c| (*c).to_owned()).collect(),
            battery: None,
            adb: false,
        }
    }

    #[test]
    fn a_server_offers_only_what_it_does() {
        let server = local(DeviceKind::Server, &["clip.write"]);
        let caps = server.capabilities();
        for cap in ["core.ping", "device.ring", "files.transfer", "clip.write"] {
            assert!(caps.iter().any(|c| c == cap), "{cap}");
            assert!(server.offers(cap), "{cap}");
        }
        for cap in [
            "device.battery",
            "link.open",
            "clip.image",
            "media.remote",
            "task.notify",
            crate::notifications::HIDE,
            nectarlink_protocol::messages::chat::CAP,
            nectarlink_protocol::messages::continuity_camera::RECEIVE,
            crate::proximity::CAP,
        ] {
            assert!(!caps.iter().any(|c| c == cap), "{cap}");
            assert!(!server.offers(cap), "{cap}");
        }
        // Every capability listed is one `offers` agrees with, for each kind.
        for kind in [DeviceKind::Phone, DeviceKind::Desktop, DeviceKind::Unknown, DeviceKind::Server] {
            let state = local(kind, &[]);
            for cap in state.capabilities() {
                assert!(state.offers(&cap), "{kind:?} {cap}");
            }
        }
        // A PC keeps everything it had.
        let pc = local(DeviceKind::Desktop, &[]);
        assert!(pc.offers("link.open"));
        assert!(pc.offers(nectarlink_protocol::messages::continuity_camera::RECEIVE));
    }
}

#[cfg(test)]
mod queue_persist_tests {
    use super::*;

    #[tokio::test]
    async fn persist_queue_state_retries_until_store_succeeds() {
        let cancel = CancellationToken::new();
        let mut tries = 0usize;
        let res = persist_queue_state_with_delays(&cancel, "item-1", "complete", &[1, 1, 1], || {
            tries += 1;
            if tries < 3 { Err(Error::Storage("database is locked".into())) } else { Ok(42usize) }
        })
        .await;
        assert_eq!(res.unwrap(), 42);
        assert_eq!(tries, 3);
    }

    #[tokio::test]
    async fn persist_queue_state_returns_err_after_exhausting_retries() {
        let cancel = CancellationToken::new();
        let mut tries = 0usize;
        let res: Result<()> =
            persist_queue_state_with_delays(&cancel, "item-2", "mark_failed", &[1, 1], || {
                tries += 1;
                Err(Error::Storage("disk full".into()))
            })
            .await;
        assert!(res.is_err());
        assert_eq!(tries, 3);
    }

    #[tokio::test]
    async fn persist_queue_state_stops_when_cancelled() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let mut tries = 0usize;
        let res: Result<()> =
            persist_queue_state_with_delays(&cancel, "item-3", "complete", &[60_000], || {
                tries += 1;
                Err(Error::Storage("busy".into()))
            })
            .await;
        assert!(res.is_err());
        assert_eq!(tries, 1);
    }
}

#[cfg(test)]
mod photo_mark_tests {
    use super::*;
    use crate::config::NoopPlatform;
    use crate::transfer::{catch_late_photo_mark, mark_photo_transfer, take_photo_transfer};
    use nectarlink_protocol::messages::{DeviceInfo, DeviceKind};

    async fn node(dir: &tempfile::TempDir) -> Node {
        let mut config = NodeConfig::new(
            dir.path().to_path_buf(),
            DeviceInfo {
                name: "Test".into(),
                kind: DeviceKind::Desktop,
                os: "windows".into(),
                os_ver: "11".into(),
                model: None,
                accent: None,
                screen: None,
                install_id: None,
            },
            "0.0.0-test",
        );
        config.lan_discovery = false;
        config.localsend_port = 0;
        Node::start(config, Arc::new(NoopPlatform)).await.unwrap()
    }

    /// What the receiver writes for a finished transfer it took for a file.
    fn record_file(node: &Node, transfer_id: &str) -> i64 {
        node.shared
            .record_timeline(crate::timeline::NewTimelineEntry {
                kind: crate::TimelineKind::File,
                device_id: DeviceId([7; 32]),
                device_name: "Phone".into(),
                incoming: true,
                timestamp: crate::now_unix(),
                title: "IMG_0001.jpg".into(),
                detail: String::new(),
                target: String::new(),
                size_bytes: 10,
                duration_secs: 0,
                ref_id: Some(transfer_id.into()),
            })
            .unwrap()
    }

    fn kind(node: &Node, row: i64) -> crate::TimelineKind {
        node.shared.store.get_timeline(row).unwrap().unwrap().kind
    }

    #[tokio::test]
    async fn a_photo_marked_before_it_finishes_is_taken_as_a_photo() {
        const PHONE: DeviceId = DeviceId([7; 32]);
        let dir = tempfile::tempdir().unwrap();
        let node = node(&dir).await;
        mark_photo_transfer(&node.shared, PHONE, "photo-before");
        assert!(take_photo_transfer(PHONE, "photo-before"));
        node.shutdown().await;
    }

    #[tokio::test]
    async fn a_photo_marked_after_it_was_recorded_becomes_a_photo() {
        const PHONE: DeviceId = DeviceId([7; 32]);
        let dir = tempfile::tempdir().unwrap();
        let node = node(&dir).await;
        assert!(!take_photo_transfer(PHONE, "photo-after"));
        let row = record_file(&node, "photo-after");
        catch_late_photo_mark(&node.shared, PHONE, "photo-after");
        mark_photo_transfer(&node.shared, PHONE, "photo-after");
        assert_eq!(kind(&node, row), crate::TimelineKind::Photo);
        assert!(!take_photo_transfer(PHONE, "photo-after"), "the mark outlived the entry it changed");
        node.shutdown().await;
    }

    #[tokio::test]
    async fn a_photo_marked_between_choosing_the_kind_and_recording_becomes_a_photo() {
        const PHONE: DeviceId = DeviceId([7; 32]);
        let dir = tempfile::tempdir().unwrap();
        let node = node(&dir).await;
        // The receiver chooses the kind before the mark is there...
        assert!(!take_photo_transfer(PHONE, "photo-between"));
        // ...the mark comes in before the entry does...
        mark_photo_transfer(&node.shared, PHONE, "photo-between");
        // ...and the receiver records a file, then looks again.
        let row = record_file(&node, "photo-between");
        assert_eq!(kind(&node, row), crate::TimelineKind::File);
        catch_late_photo_mark(&node.shared, PHONE, "photo-between");
        assert_eq!(kind(&node, row), crate::TimelineKind::Photo);
        assert!(!take_photo_transfer(PHONE, "photo-between"), "the mark outlived the entry it changed");
        node.shutdown().await;
    }
}
