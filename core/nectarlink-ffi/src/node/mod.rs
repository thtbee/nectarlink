// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

mod clipboard_history;
mod comms;
mod files_queue;
mod mirror_media;
mod pairing;
mod remote_deck;
mod sleep;
mod storage;
mod wifi_share;

// ---- The node ----

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, uniffi::Record)]
pub struct NodeOptions {
    /// App-private directory for the identity and database.
    pub data_dir: String,
    pub device: DeviceInfo,
    pub app_version: String,
    pub power: PowerLevel,
    /// Allow connections through relays when away from home.
    pub away_mode: bool,
    /// Connect only through a USB cable.
    #[uniffi(default = false)]
    pub usb_only: bool,
    /// Where received files are put once complete.
    pub downloads_dir: String,
    /// Where the app copies received files on from, once they're complete:
    /// `downloads_dir` when the user doesn't find them there.
    pub copied_on_from: String,
    /// `downloads_dir` is a folder the user picked: when it's gone it isn't made
    /// again, and files go to `copied_on_from`.
    #[uniffi(default = false)]
    pub downloads_dir_picked: bool,
    /// Loopback TCP port (`127.0.0.1:<port>`) for the USB tunnel on Android.
    #[uniffi(default = Some(53319))]
    pub usb_port: Option<u16>,
    /// What this phone offers from the start, on top of the built-in ones; the
    /// same list `update_power` takes later.
    #[uniffi(default = [])]
    pub capabilities: Vec<String>,
    /// Look for PCs with the core's own mDNS. Off on iOS, where the app looks
    /// with Bonjour: a socket for multicast needs Apple's permission there.
    #[uniffi(default = true)]
    pub lan_discovery: bool,
    /// Start asleep, as after `suspend`: for an app iOS started without showing it. The
    /// first `resume` wakes it.
    #[uniffi(default = false)]
    pub asleep: bool,
    /// What to delete first, before anything can read it.
    #[uniffi(default = None)]
    pub start_empty: Option<StartEmpty>,
}

/// What a phone offers without its app saying so. An iPhone offers only what its
/// app lists: it can't show its screen or hand over a photo the way Android does.
fn with_built_in(mut capabilities: Vec<String>) -> Vec<String> {
    if !cfg!(target_os = "ios") && !capabilities.iter().any(|c| c == core::MIRROR_VIEW) {
        capabilities.push(core::MIRROR_VIEW.into());
    }
    capabilities
}

/// What's deleted from this phone as the node starts (#1810). Pinned clips, files and what
/// still waits to be sent stay.
#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct StartEmpty {
    pub clipboard: bool,
    pub transfers: bool,
    pub chats: bool,
    pub timeline: bool,
}

impl From<StartEmpty> for core::StartEmpty {
    fn from(what: StartEmpty) -> Self {
        let StartEmpty { clipboard, transfers, chats, timeline } = what;
        core::StartEmpty { clipboard, transfers, chats, timeline }
    }
}

#[derive(Debug, uniffi::Enum)]
pub enum RelayRegion {
    NorthAmericaEast,
    NorthAmericaWest,
    Europe,
    AsiaPacific,
    Custom,
}

#[derive(Debug, uniffi::Record)]
pub struct RelayServer {
    pub url: String,
    pub provider: String,
    pub region: RelayRegion,
    pub enabled: bool,
}

#[derive(Debug, uniffi::Record)]
pub struct HomeRelay {
    pub url: String,
    pub connected: bool,
    pub failed: bool,
}

#[derive(Debug, uniffi::Record)]
pub struct RelayRoute {
    pub device: String,
    pub url: String,
}

#[derive(Debug, uniffi::Record)]
pub struct RelaySnapshot {
    pub servers: Vec<RelayServer>,
    pub home: Vec<HomeRelay>,
    pub routes: Vec<RelayRoute>,
}

#[derive(Debug, uniffi::Record)]
pub struct RelayProbe {
    pub url: String,
    pub rtt_ms: Option<u32>,
    pub timed_out: bool,
}

#[derive(Debug, uniffi::Enum)]
pub enum RelayEdit {
    Add,
    Enable,
    Disable,
    Remove,
}

#[derive(Debug, uniffi::Enum)]
pub enum RelayEditResult {
    Saved,
    InvalidAddress,
    Duplicate,
    Limit,
    Failed,
}

/// The NectarLink engine. One per app process.
#[derive(uniffi::Object)]
pub struct NectarlinkNode {
    runtime: Runtime,
    node: Node,
}

impl std::fmt::Debug for NectarlinkNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NectarlinkNode").field("node", &self.node).finish_non_exhaustive()
    }
}

impl NectarlinkNode {
    /// Runs `fut` on the node's runtime and waits for it from the caller's
    /// executor.
    async fn run<T: Send + 'static>(&self, fut: impl Future<Output = T> + Send + 'static) -> T {
        match self.runtime.spawn(fut).await {
            Ok(value) => value,
            Err(e) => std::panic::resume_unwind(e.into_panic()),
        }
    }

    /// Runs `fut` on the node's runtime and blocks the calling thread until it finishes.
    fn block_on_rt<T: Send + 'static>(&self, fut: impl Future<Output = T> + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.runtime.spawn(async move {
            let _ = tx.send(fut.await);
        });
        rx.recv().expect("nectarlink-core runtime task panicked")
    }
}

/// Events on their way to the app's listener, in order.
pub(super) enum Delivery {
    One(Box<Event>),
    /// The state of everything after the app fell behind.
    Many(Vec<Event>),
}

/// How many deliveries can wait for a busy listener before the core's own
/// event queue starts to fill (and the app is resynchronized when it lags).
const DELIVERY_QUEUE: usize = 256;

/// Starts the thread that hands events to the app's listener. The app's code
/// (JNI on Android) runs there, never on the core's two async workers, so a
/// slow listener can't hold up connections, and a listener may call back into
/// blocking functions. The thread ends once the sender is dropped and what was
/// queued has been delivered.
pub(super) fn spawn_event_delivery(
    listener: Arc<dyn EventListener>,
) -> std::io::Result<(tokio::sync::mpsc::Sender<Delivery>, std::thread::JoinHandle<()>)> {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Delivery>(DELIVERY_QUEUE);
    let thread = std::thread::Builder::new().name("nectarlink-events".into()).spawn(move || {
        // An exception thrown by the app's listener comes back as a panic here. One
        // bad event must not end this thread, or no event would reach the app again.
        let deliver = |event: Event| {
            let delivered =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| listener.on_event(event)));
            if delivered.is_err() {
                tracing::error!("the app's event listener failed on an event; carrying on");
            }
        };
        while let Some(batch) = rx.blocking_recv() {
            match batch {
                Delivery::One(event) => deliver(*event),
                Delivery::Many(events) => events.into_iter().for_each(deliver),
            }
        }
    })?;
    Ok((tx, thread))
}

/// What an app that fell behind needs to be up to date: every device's state
/// as it is now, then what it missed that only ever comes as events
/// (transfers, rings and pairing). Blocking: it reads the database.
fn resync_events(node: &Node, missed: Vec<NodeEvent>) -> Vec<Event> {
    let devices = node.paired_devices().unwrap_or_else(|e| {
        tracing::warn!(error = %e, "can't read paired devices to resynchronize");
        Vec::new()
    });
    let mut events = Vec::with_capacity(devices.len() * 8 + 1 + missed.len());
    for d in devices {
        events.push(Event::LinkChanged { id: d.id.to_string(), link: d.link.into() });
        events.push(Event::WakeInfoChanged { id: d.id.to_string(), can_wake: d.can_wake });
        events.push(Event::ReconnectChanged { id: d.id.to_string(), on: d.reconnect });
        events.push(Event::BluetoothOnlyChanged {
            id: d.id.to_string(),
            on: d.bluetooth_only,
            there: d.bluetooth_only_there,
            possible: d.can_be_bluetooth_only,
        });
        events.push(Event::RemovedByPeer { id: d.id.to_string(), removed: d.removed_by_peer });
        events.push(Event::TooOldChanged { id: d.id.to_string(), too_old: d.too_old });
        events.push(Event::PeerInfoChanged { id: d.id.to_string(), info: d.info.into() });
        if let Ok(matrix) = node.capabilities(d.id) {
            events.push(Event::Capabilities { id: d.id.to_string(), features: features(&matrix) });
        }
    }
    events.push(Event::QueueChanged);
    events.extend(missed.into_iter().filter_map(Event::from_node));
    events
}

#[uniffi::export]
impl NectarlinkNode {
    /// Loads or creates this device's identity and trust store, starts
    /// networking and starts delivering events to `listener`. Blocks for
    /// the (short) startup; call it off the main thread.
    #[uniffi::constructor]
    pub fn start(
        options: NodeOptions,
        platform: Arc<dyn Platform>,
        key_protector: Arc<dyn KeyProtector>,
        listener: Arc<dyn EventListener>,
    ) -> Result<Arc<Self>> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("nectarlink-core")
            .enable_all()
            .build()
            .map_err(|e| NectarlinkError::Internal { reason: e.to_string() })?;
        let mut config =
            NodeConfig::new(PathBuf::from(options.data_dir), options.device.into(), options.app_version);
        config.power = options.power.into();
        config.transport = crate::tuning::transport();
        config.transport.segmentation_offload = !crate::offload::refused();
        config.away_mode = options.away_mode;
        config.usb_only = options.usb_only;
        config.downloads_dir = Some(PathBuf::from(options.downloads_dir));
        config.asleep = options.asleep;
        config.copied_on_from = Some(PathBuf::from(options.copied_on_from));
        config.downloads_dir_picked = options.downloads_dir_picked;
        config.usb_port = options.usb_port;
        config.start_empty = options.start_empty.map(Into::into).unwrap_or_default();
        // Except in Apple's simulator, a build of its own that no phone runs: there the
        // "PC" the tests pair with is on the same Mac, at the same address.
        config.pair_other_devices_only = !cfg!(all(target_os = "ios", target_abi = "sim"));
        config.key_protector = Some(Arc::new(KeyProtectorAdapter(key_protector)));
        config.lan_discovery = options.lan_discovery;
        if cfg!(target_os = "ios") {
            config.capabilities.clear();
        }
        config.capabilities.extend(options.capabilities);
        config.capabilities = with_built_in(config.capabilities);
        let node =
            runtime.block_on(Node::start(config, Arc::new(PlatformAdapter(platform, listener.clone()))))?;

        let mut events = node.events();
        let node_for_events = node.clone();
        // The thread runs on its own and ends when `delivery` goes.
        let (delivery, _thread) = spawn_event_delivery(listener).map_err(|e| NectarlinkError::Internal {
            reason: format!("can't start the event thread: {e}"),
        })?;
        if let Err(e) = node.fail_lost_sends() {
            tracing::warn!(error = %e, "can't look for shared files that are gone");
        }
        runtime.spawn(async move {
            // What the app was given, so after a lag it gets only what it missed.
            let mut given = core::Resync::new();
            loop {
                let batch = match events.recv().await {
                    Ok(event) => {
                        given.note(&event);
                        let Some(ev) = Event::from_node(event) else { continue };
                        Delivery::One(Box::new(ev))
                    }
                    Err(RecvError::Lagged(missed)) => {
                        tracing::warn!(missed, "event listener fell behind; resynchronizing state");
                        // Read here, before any later event is passed on, so the app
                        // never gets an event older than the state it was just given.
                        // Off the async workers: the devices come from the database.
                        let missed = given.missed(node_for_events.latest_state());
                        let node = node_for_events.clone();
                        match tokio::task::spawn_blocking(move || resync_events(&node, missed)).await {
                            Ok(events) => Delivery::Many(events),
                            Err(e) => {
                                tracing::warn!(error = %e, "can't read the state to resynchronize");
                                continue;
                            }
                        }
                    }
                    Err(RecvError::Closed) => return,
                };
                // Waits while the app is busy (the broadcast then lags, and the
                // app is brought up to date as above); ends with the app's thread.
                if delivery.send(batch).await.is_err() {
                    return;
                }
            }
        });
        Ok(Arc::new(NectarlinkNode { runtime, node }))
    }

    /// This device's ID (z-base-32).
    pub fn device_id(&self) -> String {
        self.node.device_id().to_string()
    }

    /// Says whether this phone listens for PCs' Bluetooth links now. Only then can it be
    /// reached over nothing else (`set_bluetooth_only`).
    pub fn set_bluetooth_link(&self, on: bool) {
        let node = self.node.clone();
        self.runtime.spawn(async move { node.set_bluetooth_link(on).await });
    }

    /// Whether a PC is only reached over Bluetooth: the link is kept up for it then.
    pub fn any_bluetooth_only(&self) -> bool {
        self.node.any_bluetooth_only()
    }

    /// Opens (once) the loopback port each incoming Bluetooth link is piped
    /// into, and returns it.
    pub fn start_bluetooth_listener(&self) -> Option<u16> {
        self.node.start_bluetooth_listener()
    }

    /// Stops networking and tells connected devices.
    pub async fn shutdown(&self) {
        let node = self.node.clone();
        self.run(async move {
            if tokio::time::timeout(SHUTDOWN_TIMEOUT, node.shutdown()).await.is_err() {
                tracing::warn!("shutdown timed out");
            }
        })
        .await;
    }

    // ---- This device ----

    pub async fn update_battery(&self, battery: Battery) {
        let node = self.node.clone();
        self.run(async move { node.update_battery(battery.into()).await }).await;
    }

    /// Tells paired devices that `version` is out on `channel` (see
    /// `Node::announce_update`).
    pub async fn announce_update(&self, channel: String, version: String) {
        let node = self.node.clone();
        self.run(async move { node.announce_update(channel, version).await }).await;
    }

    pub async fn update_device_info(&self, info: DeviceInfo) {
        let node = self.node.clone();
        self.run(async move { node.update_device_info(info.into()).await }).await;
    }

    /// Updates this phone's Material You seed color (`0xFFRRGGBB` ARGB) and
    /// sends `HelloUpdate` to connected PCs if it changed.
    pub async fn update_accent(&self, accent: Option<u32>) {
        let node = self.node.clone();
        self.run(async move { node.update_accent(accent).await }).await;
    }

    /// Updates this phone's power level and the capabilities it offers on
    /// top of the built-in ones (they depend on permissions and power).
    pub async fn update_power(&self, power: PowerLevel, capabilities: Vec<String>) {
        let capabilities = with_built_in(capabilities);
        let node = self.node.clone();
        self.run(async move { node.update_power(power.into(), capabilities).await }).await;
    }

    /// Whether remote / mobile data connections outside the local Wi-Fi/LAN are allowed.
    pub fn away_mode(&self) -> bool {
        self.node.away_mode()
    }

    /// Whether the phone has Wi-Fi, Ethernet, a VPN or its own hotspot or
    /// tethering (#397): without, and with mobile data off, PCs aren't
    /// dialed until one comes back.
    pub fn set_local_network(&self, available: bool) {
        self.node.set_local_network(available);
    }

    /// Where received files go from now on, as [`NodeOptions::downloads_dir`] and
    /// [`NodeOptions::downloads_dir_picked`]. Transfers already under way keep the
    /// folder they started with.
    pub fn set_downloads_dir(&self, dir: String, picked: bool) {
        let dir = PathBuf::from(dir);
        if picked { self.node.set_picked_downloads_dir(dir) } else { self.node.set_downloads_dir(dir) }
    }

    /// The IPv4 addresses mDNS should run on: the phone's hotspot or
    /// tethering links and its Wi-Fi or Ethernet while it shares mobile data,
    /// or none for the interface the system picks. Anything that isn't an
    /// IPv4 address is skipped. Call `network_changed` after.
    pub fn set_lan_addresses(&self, addresses: Vec<String>) {
        self.node.set_lan_addresses(addresses.iter().filter_map(|a| a.parse::<std::net::Ipv4Addr>().ok()));
    }

    /// The phone's own IPv4 addresses on the hotspot and tethering links it shares, none
    /// without one: a PC on them is reached there first. Anything that isn't an IPv4 address
    /// is skipped. Call `network_changed` after.
    pub fn set_hotspot_addresses(&self, addresses: Vec<String>) {
        self.node
            .set_hotspot_addresses(addresses.iter().filter_map(|a| a.parse::<std::net::Ipv4Addr>().ok()));
    }

    /// Enables or disables connecting over mobile data / non-LAN paths at runtime.
    pub fn set_away_mode(&self, enabled: bool) {
        self.node.set_away_mode(enabled);
    }

    /// Whether only USB connections are allowed.
    pub fn usb_only(&self) -> bool {
        self.node.usb_only()
    }

    /// Allows only connections through a USB cable (no Wi-Fi, mobile data,
    /// relay or local discovery), or all the others again.
    pub fn set_usb_only(&self, enabled: bool) {
        self.node.set_usb_only(enabled);
    }

    pub fn relay_snapshot(&self) -> RelaySnapshot {
        use core::relays::RelayRegion as Region;
        let snapshot = self.node.relay_snapshot();
        RelaySnapshot {
            servers: snapshot
                .servers
                .into_iter()
                .map(|server| RelayServer {
                    url: server.url,
                    provider: server.provider,
                    region: match server.region {
                        Region::NorthAmericaEast => RelayRegion::NorthAmericaEast,
                        Region::NorthAmericaWest => RelayRegion::NorthAmericaWest,
                        Region::Europe => RelayRegion::Europe,
                        Region::AsiaPacific => RelayRegion::AsiaPacific,
                        Region::Custom => RelayRegion::Custom,
                    },
                    enabled: server.enabled,
                })
                .collect(),
            home: snapshot
                .home
                .into_iter()
                .map(|relay| HomeRelay { url: relay.url, connected: relay.connected, failed: relay.failed })
                .collect(),
            routes: snapshot
                .routes
                .into_iter()
                .map(|route| RelayRoute { device: route.device, url: route.url })
                .collect(),
        }
    }

    pub fn edit_relay(&self, url: String, action: RelayEdit) -> RelayEditResult {
        use core::relays::{RelayEdit as Edit, RelayEditError};
        let action = match action {
            RelayEdit::Add => Edit::Add,
            RelayEdit::Enable => Edit::Enable,
            RelayEdit::Disable => Edit::Disable,
            RelayEdit::Remove => Edit::Remove,
        };
        match self.node.edit_relay(&url, action) {
            Ok(()) => RelayEditResult::Saved,
            Err(RelayEditError::InvalidAddress) => RelayEditResult::InvalidAddress,
            Err(RelayEditError::Duplicate) => RelayEditResult::Duplicate,
            Err(RelayEditError::Limit) => RelayEditResult::Limit,
            Err(err) => {
                tracing::warn!(%err, "can't save relay settings");
                RelayEditResult::Failed
            }
        }
    }

    pub async fn check_relays(&self) -> Vec<RelayProbe> {
        let node = self.node.clone();
        self.run(async move { node.check_relays().await })
            .await
            .into_iter()
            .map(|probe| RelayProbe { url: probe.url, rtt_ms: probe.rtt_ms, timed_out: probe.timed_out })
            .collect()
    }

    /// Reconnects to PCs that aren't connected and syncs connected ones.
    pub async fn refresh(&self) {
        let node = self.node.clone();
        self.run(async move { node.refresh().await }).await;
    }

    /// Call when the app is opened with nothing connected: dials every PC that's away now,
    /// without asking one on the cable to pair.
    pub async fn dial_now(&self) {
        let node = self.node.clone();
        self.run(async move { node.dial_now().await }).await;
    }

    /// Call when connectivity changes (Android doesn't tell native code).
    pub async fn network_changed(&self) {
        let node = self.node.clone();
        self.run(async move { node.network_changed().await }).await;
    }
}

#[cfg(feature = "elevated")]
#[uniffi::export]
impl NectarlinkNode {
    /// Phone: keeps a nonce the PC `pc` sent through adb, so the tunnel that PC
    /// opens next may pair without pairing mode, and returns this phone's device
    /// ID with its signature on the two, which shows the PC who answered. Call it
    /// only for the shell or root (the adb probe provider checks the caller's UID).
    /// `None` when either isn't one.
    pub fn answer_adb_probe(&self, pc: String, nonce: String) -> Option<AdbProbeAnswer> {
        let core::AdbProbeAnswer { phone, signature } = self.node.answer_adb_probe(&pc, &nonce)?;
        Some(AdbProbeAnswer { phone, signature })
    }
}
