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

mod dial;
mod endpoint;
mod lan;
mod queue;
mod shared;

use dial::*;
use endpoint::*;
use lan::*;
pub(crate) use queue::*;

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

#[cfg(test)]
mod tests;

#[cfg(test)]
mod away_tests;
