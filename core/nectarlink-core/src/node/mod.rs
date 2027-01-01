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
        Accepting, ConnectError, ConnectingError, Connection, ConnectionError, PortmapperConfig,
        QuicTransportConfig, VarInt, presets,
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
    store::{Place, Store},
    transfer,
};

mod api;
mod dial;
mod endpoint;
mod lan;
mod queue;
mod shared;
mod sleep;
mod visit;

pub(crate) use dial::closed_as_unpaired;
use dial::*;
pub(crate) use endpoint::NetworkChange;
use endpoint::*;
use lan::*;
pub(crate) use queue::*;
pub use sleep::LanAnnouncement;
pub(crate) use sleep::peer_sleeps;
use sleep::*;
#[cfg(test)]
pub(crate) use visit::visit_takes;
pub(crate) use visit::{LATER, answer as answer_visit, enough as end_visit_soon};
pub use visit::{VISIT_BYTES, Visit};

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
/// The longest wait between redials of an offline device while the phone's
/// screen is off, at most ten minutes with the jitter: each try wakes the
/// Wi-Fi radio. The screen coming on ends the wait, and so does all that ends
/// a shorter one; a PC that comes back also dials the phone itself.
const BACKOFF_MAX_SCREEN_OFF: Duration = Duration::from_secs(500);
/// The per-device setting behind [`Node::set_reconnect`], on unless the user
/// turned it off. Not one of the toggles the apps list.
const RECONNECT_TOGGLE: &str = "reconnect";
/// The per-device setting behind [`Node::set_bluetooth_only`], off unless the user turned it
/// on here or on the other device.
const BLUETOOTH_ONLY_TOGGLE: &str = "bluetooth_only";
/// Whether that was changed here and the other device hasn't heard of it yet.
const BLUETOOTH_ONLY_NEWS: &str = "bluetooth_only.news";
/// How long the device with the higher ID waits before dialing (see `maintain`).
const DEFER_DIAL: Duration = Duration::from_millis(750);
/// How long a phone plugged into a PC waits for the PC to dial through the cable before
/// dialing itself (see [`Shared::usb_tunnel_inbound`]).
const USB_DIAL_GRACE: Duration = Duration::from_secs(6);
/// Broadcast channel capacity for [`NodeEvent`]s: large enough to absorb initial
/// notification snapshots and multi-peer capability/state bursts without lagging
/// UI or FFI subscribers.
const EVENT_CAPACITY: usize = 2048;
/// A quiet path gets a keep-alive this often, as iroh does by itself. The
/// session's heartbeat takes a peer that stays silent for gone within about 18 s.
/// A link to a phone that sleeps rests instead ([`crate::session::REST_KEEP_ALIVE`]).
pub(crate) const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(5);
/// A connection with no traffic for this long is dead. Fixed for the whole
/// connection when it's made, as the shorter of what the two sides say, so it has to
/// allow for a link that rests; versions before 0.1.8 say 15 s, and never rest.
const IDLE_TIMEOUT: Duration = session::REST_IDLE;
/// The same where no heartbeat looks after the connection and it never rests: pairing,
/// and an incoming connection whose handshake stops halfway.
const IDLE_TIMEOUT_SHORT: Duration = Duration::from_secs(15);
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
    capabilities::NOTIFY_CHAT_ID,
    capabilities::CHAT_MESSAGES,
    capabilities::PRESENCE_KNOWS_SLEEP,
    capabilities::LINK_REST,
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
    capabilities::PRESENCE_KNOWS_SLEEP,
    capabilities::LINK_REST,
];

/// Offered by every phone and tablet but an iPhone or iPad, whose app doesn't run
/// while it could tell: proximity awareness (#862), judged by the PC's beacon in
/// either form.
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
    /// The account this app runs in, on a computer.
    pub account: Option<crate::identity::Account>,
    /// The computer this app runs on, by its hardware.
    pub computer: Option<crate::identity::Computer>,
    pub power: PowerLevel,
    pub extra_capabilities: Vec<String>,
    pub battery: Option<Battery>,
    /// Watching adb for USB phones: can start a phone's Elevated helper over USB, and show a
    /// phone that this PC has debugging access to it.
    pub adb: bool,
    /// The app keeps a Bluetooth link up with paired devices ([`Node::set_bluetooth_link`]).
    pub bluetooth_link: bool,
}

impl LocalState {
    /// This install's ID as `peer` sees it, if the app gave a secret.
    pub fn install_id_for(&self, peer: &DeviceId) -> Option<String> {
        self.install_key.as_ref().map(|key| key.id_for(peer))
    }

    /// The account this app runs in as `peer` sees it, if the app named one.
    pub fn account_for(&self, peer: &DeviceId) -> Option<String> {
        Some(self.install_key.as_ref()?.account_for(peer, self.account.as_ref()?))
    }

    /// The computer this app runs on as `peer` sees it, if the app named one.
    pub fn computer_for(&self, peer: &DeviceId) -> Option<String> {
        Some(self.install_key.as_ref()?.computer_for(peer, self.computer.as_ref()?))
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
            if is_iphone(&self.device) {
                // Its app is stopped whenever it isn't open (`sleep.rs`).
                caps.push(capabilities::PRESENCE_SLEEPS.to_owned());
            } else {
                // Judges nearness by it, in either form (`crate::proximity`).
                caps.extend(PHONE_PROXIMITY.iter().map(|c| (*c).to_owned()));
            }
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
            caps.push(capabilities::ADB_PROOF.to_owned());
        }
        if self.bluetooth_link {
            caps.push(capabilities::LINK_BLUETOOTH.to_owned());
        }
        caps
    }

    /// Whether this device offers `cap`: `capabilities()` without building the list.
    pub fn offers(&self, cap: &str) -> bool {
        let pc = matches!(self.device.kind, DeviceKind::Desktop | DeviceKind::Laptop | DeviceKind::Unknown);
        let phone = matches!(self.device.kind, DeviceKind::Phone | DeviceKind::Tablet);
        let iphone = is_iphone(&self.device);
        self.base_capabilities().contains(&cap)
            || (cap == capabilities::CAMERA_CONTINUITY && pc)
            || (cap == capabilities::BEACON_ROTATING && phone)
            || (PHONE_PROXIMITY.contains(&cap) && phone && !iphone)
            || (cap == capabilities::PRESENCE_SLEEPS && iphone)
            || (cap == capabilities::PROXIMITY && pc)
            || self.extra_capabilities.iter().any(|c| c == cap)
            || (self.adb && (cap == capabilities::ELEVATED_USB || cap == capabilities::ADB_PROOF))
            || (self.bluetooth_link && cap == capabilities::LINK_BLUETOOTH)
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
    /// Set with a wake when a dial under way can't get through any more: this
    /// device's sockets are other ones now, or the other device moved.
    give_up_dial: Arc<std::sync::atomic::AtomicBool>,
    /// Set when that Reconnect came with a pairing ([`DialSignals::by_pairing`]).
    by_pairing: Arc<std::sync::atomic::AtomicBool>,
    cancel: CancellationToken,
}

impl Supervisor {
    /// Has the reconnect loop look again: with `now` it dials at once if there's no
    /// session, and with `give_up` it leaves the dial under way for that.
    fn restart(&self, now: bool, give_up: bool) {
        use std::sync::atomic::Ordering::Relaxed;
        if now {
            self.own_change.store(true, Relaxed);
            self.reconnect_on.store(true, Relaxed);
        }
        if give_up {
            self.give_up_dial.store(true, Relaxed);
        }
        self.wake.notify_one();
    }
}

/// See [`Node::set_waits_for_disconnect`].
#[derive(Debug, Default, PartialEq, Eq)]
struct DisconnectWaits {
    /// For any device.
    any: bool,
    devices: std::collections::HashSet<DeviceId>,
}

/// A PC's reader of a phone's mirroring: the phone, the session, video or sound.
pub(crate) type MirrorStop = (DeviceId, u32, &'static str);

/// State shared by the node, its sessions and background tasks.
pub(crate) struct Shared {
    pub id: DeviceId,
    secret: iroh::SecretKey,
    pub endpoint: Endpoint,
    /// How a connection made to pair is kept ([`IDLE_TIMEOUT_SHORT`]).
    pub(crate) pairing_transport: QuicTransportConfig,
    pub store: Store,
    pub platform: Arc<dyn Platform>,
    pub local: RwLock<LocalState>,
    pub pairing: PairingState,
    pub cancel: CancellationToken,
    events: broadcast::Sender<NodeEvent>,
    /// What an app that fell behind the events needs again (see [`crate::Resync`]).
    latest: Mutex<crate::resync::LatestState>,
    sessions: Mutex<HashMap<DeviceId, Arc<Session>>>,
    /// Held all through [`Shared::register_session`]: new sessions come in one after another.
    /// Taken before `sessions`, never while holding that.
    registering: Mutex<()>,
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
    /// something away. At first as they were at the start.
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
    /// What waits here for a device to disconnect ([`Node::set_waits_for_disconnect`]).
    disconnect_waits: Mutex<DisconnectWaits>,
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
    /// How many dials in a row a paired device turned away because this one isn't in its
    /// list. From [`REMOVED_AFTER`] on it isn't dialed any more. Not kept across a
    /// restart: the first dials then ask again.
    removed_by_peer: Mutex<HashMap<DeviceId, u32>>,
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
    /// A PC's Bluetooth bridges to its iPhones (`crate::iphone_bridge`).
    pub(crate) bridges: crate::iphone_bridge::Bridges,
    pub(crate) iphone_texts: crate::iphone_texts::State,
    pub(crate) doorbell: crate::doorbell::State,
    pub(crate) away_mode: std::sync::atomic::AtomicBool,
    /// Only USB connections are allowed: nothing is dialed, accepted,
    /// announced or looked up over any network.
    usb_only: Arc<std::sync::atomic::AtomicBool>,
    /// The devices that are only reached over Bluetooth ([`Node::set_bluetooth_only`]).
    pub(crate) bluetooth_only: Arc<crate::path_choice::OverBluetooth>,
    /// This device's own hotspot, and which devices are reached over one.
    pub(crate) hotspots: Arc<crate::hotspot::Hotspots>,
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
    pub(crate) mirror_stops: Mutex<HashMap<MirrorStop, crate::mirror::Reader>>,
    /// Which mirrorings are the newest with each device (`run`).
    pub(crate) mirror_runs: Mutex<crate::mirror::MirrorRuns>,
    /// Active outgoing mirror session IDs requested by peers (`(peer, session)`),
    /// each with the generation token of its newest start so an older stream
    /// closing cannot clear a replacement share.
    pub(crate) outgoing_mirror_sessions: Mutex<HashMap<(DeviceId, u32), u64>>,
    /// The screen and sound streams that are open to each peer now
    /// (`crate::mirror::open`), so this side can end them itself. Unlike a
    /// mirroring that was asked for, one of these always ends, so only they
    /// keep a link from resting (`session/rest.rs`).
    pub(crate) mirror_sends: Mutex<HashMap<DeviceId, Vec<crate::mirror::OpenSend>>>,
    /// Peers granted one-time reverse-mirror consent for the current session.
    pub(crate) pc_mirror_sessions: Mutex<std::collections::HashSet<DeviceId>>,
    /// The PCs that use this one's screen as a monitor, and the ones that lost the
    /// connection to it.
    pub(crate) pc_monitors: Arc<Mutex<crate::mirror::MonitorViews>>,
    /// PCs allowed to use this PC's mouse and keyboard while they view its
    /// screen this once ([`Node::set_pc_control_session_allowed`]).
    pub(crate) pc_control_sessions: Mutex<std::collections::HashSet<DeviceId>>,
    /// The PCs whose screen this PC asked for or shows, each with the number
    /// of its newest ask, so the end of an older view doesn't end a newer one.
    pub(crate) pc_views: Mutex<HashMap<DeviceId, u64>>,
    /// This phone's screen asked for or shown on another one, and the other way round.
    pub(crate) phone_screens: Mutex<crate::phone_screen::PhoneScreens>,
    /// Phones allowed to view this PC's webcam for this connection only.
    pub(crate) pc_camera_sessions: Mutex<std::collections::HashSet<DeviceId>>,
    /// Phones whose view of this PC (session 0) is its webcam, not its screen,
    /// so stopping or revoking one leaves the other alone.
    pub(crate) pc_camera_views: Mutex<std::collections::HashSet<DeviceId>>,
    /// Whose mouse is on this device (`pointer.*`).
    pub(crate) pointer_guest: crate::pointer::Guest,
    /// Play on phone offers this PC made, by phone: the player and when.
    pub(crate) watch_offers: Mutex<HashMap<DeviceId, crate::media::WatchOffer>>,
    /// Stop signals for phone webcam streams arriving here, by phone.
    pub(crate) webcam_stops: Mutex<HashMap<DeviceId, Arc<tokio::sync::Notify>>>,
    /// Problem-report requests in flight, both ways.
    pub(crate) diag_asks: crate::diag_ask::State,
    /// Stop signals for phone microphone streams arriving here, by phone.
    pub(crate) mic_stops: Mutex<HashMap<DeviceId, Arc<tokio::sync::Notify>>>,
    /// Stop signals for a call's sound arriving here, by peer.
    pub(crate) call_audio_stops: Mutex<HashMap<DeviceId, Arc<tokio::sync::Notify>>>,
    /// On a phone: the call whose sound it lost while the call went on, which
    /// stays on the phone from then on (`crate::call_audio`, #1343).
    pub(crate) call_audio_lost: Mutex<Option<String>>,
    /// On a phone: whether the sound it carries, or carried last, is an app's voice
    /// chat. Losing that says nothing about the phone call in progress.
    pub(crate) call_audio_app: std::sync::atomic::AtomicBool,
    /// On a phone: the PCs it agreed to carry a call's sound for, with the call (none for an
    /// app's voice chat).
    pub(crate) call_audio_carried: Mutex<HashMap<DeviceId, Option<String>>>,
    /// Tests of a call's sound under way (no call), by peer, with their stop signals.
    pub(crate) call_audio_tests: Mutex<HashMap<DeviceId, Arc<tokio::sync::Notify>>>,
    /// Peers whose link test stream this device is answering now: one at a
    /// time each (`crate::link_test`).
    pub(crate) link_tests: Mutex<std::collections::HashSet<DeviceId>>,
    /// Per-peer rate limiters and prompt state for remote input.
    pub(crate) remote: Mutex<crate::remote::RemoteState>,
    /// What the requests being handled hold, over all sessions.
    pub(crate) message_memory: crate::session::MessageMemory,
    /// Pens going to PCs and coming in from phones (`crate::pen`).
    pub(crate) pens: Mutex<crate::pen::Pens>,
    /// Phone side: administrator prompts of PCs shown here (`crate::secure_desktop`).
    pub(crate) secure_desktop: crate::secure_desktop::State,
    /// This PC's unlock requests to phones and its record of failures (ADR 0009).
    pub(crate) unlock_requests: Mutex<crate::unlock::Requests>,
    /// Phone side: each PC's declined or unanswered unlock prompts, so a PC can't
    /// keep asking this phone's owner. Kept when it's unpaired: a PC can end the pairing by
    /// itself, and paired again it would ask anew at once.
    pub(crate) unlock_prompts: Mutex<HashMap<DeviceId, crate::unlock::Requests>>,
    pub(crate) linux_unlock_activity: crate::linux_unlock::Activity,
    /// Wi-Fi networks on their way to and from peers (`crate::wifi_share`).
    pub(crate) wifi_offers: Mutex<crate::wifi_share::Offers>,
    /// Per-peer prompt state and open folders for the storage service.
    pub(crate) storage: Mutex<crate::storage::StorageState>,
    /// Encrypted-at-rest history of the last 50 clips exchanged with peers.
    pub(crate) clipboard_history: crate::clipboard_history::ClipboardHistoryStore,
    /// Something the user wants gone at each start is still here
    /// ([`Node::take_start_empty_failed`]).
    pub(crate) start_empty_failed: std::sync::atomic::AtomicBool,
    /// Smart suggestion for the most recently received text clip, if any.
    pub(crate) last_clip_suggestion: Mutex<Option<(DeviceId, crate::ClipSuggestion)>>,
    /// The pictures copied to and from other devices lately, so none goes round.
    pub(crate) exchanged_pictures: Arc<crate::clipboard::Exchanged>,
    /// Which clip is the newest, on the way to each device and here.
    pub(crate) outgoing_clips: crate::clipboard::Outgoing,
    pub(crate) incoming_clips: crate::clipboard::Incoming,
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
    /// PC: the adb server it uses, if any (`NodeConfig::adb_server`).
    #[cfg(feature = "adb")]
    pub(crate) adb_server: Option<SocketAddr>,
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
    /// Phone: the nonces PCs gave it through adb, each for that PC and good once: for a
    /// tunnel, or for a proof this phone asked for ([`crate::adb_proof`]).
    pub(crate) usb_nonces: crate::usb::UsbNonces,
    /// Bridge ports of the USB tunnels adb opened: the ones this PC opened, and the ones
    /// a PC opened into this phone with a nonce it gave for itself first. Pairing over one needs no
    /// pairing mode ([`Shared::may_pair_over_usb`]).
    pub(crate) usb_adb_ports: Mutex<std::collections::HashSet<u16>>,
    /// Counts the pokes that wake the PC-side ADB watcher and every phone port's worker at
    /// once, on `refresh()` or `poke_usb()`: each keeps a receiver, so none takes another's.
    pub(crate) usb_poke: Arc<tokio::sync::watch::Sender<u64>>,
    /// The adb forwards the port workers have open, removed when this node stops: adb's
    /// server keeps them otherwise, until the phone is unplugged.
    #[cfg(feature = "adb")]
    pub(crate) usb_forwards: Mutex<std::collections::HashSet<(SocketAddr, String, u16)>>,
    /// The ports of the tunnel probes that are running ([`Shared::probe_usb_tunnel`]):
    /// besides this node's own port, only they talk to a tunnel.
    pub(crate) usb_probe_ports: Mutex<std::collections::HashSet<u16>>,
    /// The devices whose last word was that USB only is on there ([`USB_ONLY`], or the hello
    /// of their cable), until a session comes up without a cable: when the cable goes, a
    /// session with one isn't taken to the network ([`Shared::leave_tunnel`]).
    pub(crate) cable_only_there: Arc<Mutex<std::collections::HashSet<DeviceId>>>,
    /// The devices that take a session along when the cable goes in or out, as this one does
    /// ([`Shared::leave_tunnel`]): the ones that say in `hello.update` whether USB only is on.
    /// An older one closes its side at once, and must not be left with one that goes on.
    /// For the choice of paths, also before a session said it (`Session::goes_along`).
    pub(crate) go_along: Arc<Mutex<std::collections::HashSet<DeviceId>>>,
    /// Bridge ports of tunnels that ended, while a session may still have a path through one.
    pub(crate) usb_ended_ports: Arc<Mutex<std::collections::HashSet<u16>>>,
    /// Counts the connections ignored for not coming through the cable
    /// ([`Shared::waits_for_the_cable`]): each tunnel then hands over what it has again.
    pub(crate) ignored_greetings: tokio::sync::watch::Sender<u64>,
    /// Wakes the persistent send-queue coordinator when items are enqueued, retried, or sessions change.
    pub(crate) queue_notify: Arc<Notify>,
    /// How long offline clipboard sends wait before expiring (`OfflineClipboardExpiry::to_atomic`, #1300).
    pub(crate) offline_clipboard_expiry_ms: std::sync::atomic::AtomicI64,
    /// Wakes the clipboard history expiry task when a clip is saved or the limits change.
    pub(crate) clipboard_expiry: Arc<Notify>,
    /// Each device and lane whose queue is being worked through now.
    pub(crate) queue_active_peers: Mutex<std::collections::HashSet<(DeviceId, crate::store::QueueLane)>>,
    /// Paused sends, which let the ones after them go ([`LaneTurn`]).
    queue_aside: Mutex<std::collections::HashSet<String>>,
    /// The lanes whose next turn is for sends that were paused and go on, with how many.
    queue_going_on: Mutex<HashMap<(DeviceId, crate::store::QueueLane), usize>>,
    /// The devices whose waiting notes are being sent now, and whether to look for more
    /// once that's done (`crate::chat::send_waiting`).
    pub(crate) chat_senders: Mutex<HashMap<DeviceId, bool>>,
    /// Held while a note that came in is looked for and kept: the same one can come over a
    /// visit that just ends and the session after it.
    pub(crate) chat_keeping: Mutex<()>,
    /// Number of wake-up ticks executed by `run_queue_coordinator`.
    pub(crate) queue_coordinator_ticks: std::sync::atomic::AtomicUsize,
    /// Files being sent straight from what another app opened for this one, by
    /// transfer: they can't be opened again, so what has to wait is copied
    /// first ([`transfer::OpenSources`]).
    pub(crate) open_sources: transfer::OpenSources,
    pub data_dir: std::path::PathBuf,
    /// Where received files go. It can change while the node runs; each
    /// transfer reads it once, so files already coming in keep their folder.
    downloads_dir: std::sync::RwLock<std::path::PathBuf>,
    /// [`NodeConfig::copied_on_from`].
    pub(crate) copied_on_from: Option<std::path::PathBuf>,
    /// The folders of this run that the user picked for received files, never made
    /// when they're gone ([`Shared::folder_to_save_in`]).
    picked_dirs: Mutex<std::collections::HashSet<std::path::PathBuf>>,
    /// Remembered save and staging folders for in-flight or paused incoming
    /// transfers (keyed by `(peer, offer_id)`), plus per-transfer destination overrides.
    pub(crate) incoming_targets: Mutex<HashMap<(DeviceId, String), IncomingTarget>>,
    /// In-flight `PHOTOS_GET` requests that expect a custom `save_to` folder,
    /// counted per peer so an early `FILES_OFFER` waits briefly for `PHOTOS_SENDING`.
    pub(crate) pending_photo_fetches: Mutex<HashMap<DeviceId, usize>>,
    pub(crate) pending_photo_notify: Arc<Notify>,
    /// The `photos/read` streams each PC has open on this phone.
    pub(crate) photo_reads: crate::photos::Reads,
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
    /// Sends that began anew, as their files had changed, and how often
    /// ([`Shared::id_over_there`]).
    begun_anew: Mutex<HashMap<String, u8>>,
    /// The node's runtime, for work started from non-async callers.
    pub(crate) runtime: tokio::runtime::Handle,
    /// One Away mode change at a time.
    away_switch: tokio::sync::Mutex<()>,
    /// Devices that sleep, this one or others (`sleep.rs`).
    pub(crate) sleep: sleep::State,
    /// The keys paired devices' share sheets have.
    pub(crate) send_helpers: crate::send_helper::State,
    /// Short visits of iPhones whose doorbell rang ([`visit`]).
    visits: visit::State,
    /// What ran out of time for a device that sleeps before anyone listened to this
    /// node's events: told to the first who does ([`Node::events`]).
    dropped_unheard: Mutex<Vec<crate::store::ExpiredItem>>,
    /// The sends that were paused when the app ended last, told the same way: with their device
    /// away nothing else would show that they don't just wait.
    paused_unheard: Mutex<Vec<String>>,
    /// Tests only (`test-support`): lets a test unpin a connection that started
    /// pinned to its initial path.
    #[cfg(feature = "test-support")]
    pin_first_path: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Tests only (`test-support`): places a test is stopping this node at.
    #[cfg(feature = "test-support")]
    pub(crate) holds: crate::test_support::Holds,
    /// Tests only (`test-support`): how the last session with each peer ended.
    #[cfg(feature = "test-support")]
    pub(crate) session_ends: crate::test_support::SessionEnds,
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
    /// For an outgoing one: the bytes the receiver said it has as it paused,
    /// until the sending task counts from them.
    pub received: Option<u64>,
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
/// The reason a device with USB only on gives for closing what isn't on the cable. The
/// other device, which has no other word of the switch, then keeps to the cable too.
pub(crate) const USB_ONLY: &[u8] = b"usb only";
/// The reason a device gives for closing what isn't over Bluetooth when it only reaches the
/// other one that way ([`Node::set_bluetooth_only`]).
pub(crate) const BLUETOOTH_ONLY: &[u8] = b"bluetooth only";
/// The reason for closing a session over Bluetooth once both know that other ways are allowed
/// again: the next one looks for them from the start.
const BLUETOOTH_ONLY_OVER: &[u8] = b"bluetooth only is off";
/// A session this old isn't kept over one its own device greets with. A device greets only
/// while it has no session, so the old one is over on its side (its app died without a
/// word). Longer than a dial takes: one that began before the session came up can greet
/// late.
const KEPT_OVER_A_GREETING: Duration = Duration::from_secs(20);
/// The same for a device that sleeps: someone can open its app, close it and open it again
/// in less. Only two greetings that cross are settled as between any two devices.
const KEPT_OVER_A_SLEEPERS_GREETING: Duration = Duration::from_secs(2);
/// This many dials in a row turned away as unpaired mean the other device removed this
/// one. Not the first: just after pairing, one device can dial before the other has
/// stored it.
const REMOVED_AFTER: u32 = 3;
/// The reason a device shutting down gives for a connection it turns away:
/// the same as for the sessions it closes ([`Node::shutdown`]).
const SHUTTING_DOWN: &[u8] = b"shutdown";
/// The reason a device gives for closing a session over the internet as connecting
/// over mobile data is turned off on it.
const AWAY_OFF: &[u8] = b"away mode disabled";
/// The reason a device gives to one it isn't paired with, or not any more.
const UNPAIRED: &[u8] = b"unpaired";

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

/// Finishes the handshake of an incoming connection, which may not take as long as a
/// connection that rests may be silent.
pub(crate) async fn accept_in_time(accepting: Accepting) -> Result<Connection, AcceptError> {
    match tokio::time::timeout(IDLE_TIMEOUT_SHORT, accepting).await {
        Ok(conn) => Ok(conn?),
        Err(_) => Err(AcceptError::from_err(Error::Timeout)),
    }
}

impl ProtocolHandler for SessionProtocol {
    async fn on_accepting(&self, accepting: Accepting) -> Result<Connection, AcceptError> {
        accept_in_time(accepting).await
    }

    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let Some(shared) = self.0.upgrade() else { return Err(AcceptError::from_err(Error::Offline)) };
        let peer = crate::device_id(&conn.remote_id());
        if !shared.verify_usb_connection(&conn).await {
            tracing::debug!(peer = %peer.short(), "refusing session: USB hello identity mismatch");
            conn.close(VarInt::from_u32(ErrorCode::Denied.close_code()), b"usb identity mismatch");
            return Ok(());
        }
        if !shared.store.is_paired(&peer).unwrap_or(false) {
            tracing::debug!(peer = %peer.short(), "refusing session from unpaired device");
            conn.close(VarInt::from_u32(ErrorCode::Unpaired.close_code()), UNPAIRED);
            // Not as an error: iroh's router writes a warning for each, and anyone can
            // cause as many as they like.
            return Ok(());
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
            conn.close(VarInt::from_u32(CLOSE_NORMAL), shared.path_refusal(&peer));
            return Err(AcceptError::from_err(Error::Offline));
        }
        let hello = session::local_hello(&shared, &peer);
        let takes = |remote: &nectarlink_protocol::messages::Hello| shared.takes_hello(&peer, &conn, remote);
        match session::handshake_listener(&conn, &hello, takes).await {
            Ok((send, recv, remote)) => {
                // Asked anew, as the greeting took a while; `register_session` refuses it.
                shared.is_connection_allowed(&conn).await;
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
    async fn on_accepting(&self, accepting: Accepting) -> Result<Connection, AcceptError> {
        accept_in_time(accepting).await
    }

    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let Some(shared) = self.0.upgrade() else { return Err(AcceptError::from_err(Error::Offline)) };
        if !shared.verify_usb_connection(&conn).await {
            tracing::debug!("refusing incoming pairing: USB hello identity mismatch");
            conn.close(VarInt::from_u32(ErrorCode::Denied.close_code()), b"usb identity mismatch");
            return Ok(());
        }
        if !shared.wait_pairing_allowed(&conn).await {
            tracing::debug!("refusing incoming pairing on non-LAN path while away_mode is off");
            conn.close(VarInt::from_u32(CLOSE_NORMAL), shared.network_refusal());
            // Not an error either, as above.
            return Ok(());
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
    /// It turned this device away because it was removed there.
    #[serde(default)]
    pub removed_by_peer: bool,
    /// The peer is this device's router right now: this device is on its
    /// hotspot, so no router in between can be keeping them apart.
    #[serde(default)]
    pub is_router: bool,
    /// It announces itself at an address this device has had a session with it
    /// at: the network let the two through before, so a router keeping devices
    /// apart is unlikely to be why it doesn't answer now.
    #[serde(default)]
    pub reached_here_before: bool,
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
