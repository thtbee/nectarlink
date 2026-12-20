// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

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
    /// Where received files are put once complete (the app then moves them
    /// where the user finds them).
    pub downloads_dir: String,
    /// Loopback TCP port (`127.0.0.1:<port>`) for the USB tunnel on Android.
    #[uniffi(default = Some(53319))]
    pub usb_port: Option<u16>,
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
    let mut events = Vec::with_capacity(devices.len() * 5 + 1 + missed.len());
    for d in devices {
        events.push(Event::LinkChanged { id: d.id.to_string(), link: d.link.into() });
        events.push(Event::WakeInfoChanged { id: d.id.to_string(), can_wake: d.can_wake });
        events.push(Event::ReconnectChanged { id: d.id.to_string(), on: d.reconnect });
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
        config.away_mode = options.away_mode;
        config.usb_only = options.usb_only;
        config.downloads_dir = Some(PathBuf::from(options.downloads_dir));
        config.usb_port = options.usb_port;
        config.key_protector = Some(Arc::new(KeyProtectorAdapter(key_protector)));
        if !config.capabilities.iter().any(|c| c == core::MIRROR_VIEW) {
            config.capabilities.push(core::MIRROR_VIEW.into());
        }
        let node =
            runtime.block_on(Node::start(config, Arc::new(PlatformAdapter(platform, listener.clone()))))?;

        let mut events = node.events();
        let node_for_events = node.clone();
        // The thread runs on its own and ends when `delivery` goes.
        let (delivery, _thread) = spawn_event_delivery(listener).map_err(|e| NectarlinkError::Internal {
            reason: format!("can't start the event thread: {e}"),
        })?;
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
    pub async fn update_power(&self, power: PowerLevel, mut capabilities: Vec<String>) {
        if !capabilities.iter().any(|c| c == core::MIRROR_VIEW) {
            capabilities.push(core::MIRROR_VIEW.into());
        }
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

    /// The IPv4 addresses mDNS should run on: the phone's hotspot or
    /// tethering links and its Wi-Fi or Ethernet while it shares mobile data,
    /// or none for the interface the system picks. Anything that isn't an
    /// IPv4 address is skipped. Call `network_changed` after.
    pub fn set_lan_addresses(&self, addresses: Vec<String>) {
        self.node.set_lan_addresses(addresses.iter().filter_map(|a| a.parse::<std::net::Ipv4Addr>().ok()));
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

    /// Phone: keeps a nonce the PC `pc` sent through adb, so the tunnel that PC
    /// opens next may pair without pairing mode, and returns this phone's device
    /// ID. Call it only for the shell or root (the adb probe provider checks the
    /// caller's UID). `None` when either isn't one.
    pub fn allow_usb_pairing(&self, pc: String, nonce: String) -> Option<String> {
        self.node.allow_usb_pairing(&pc, &nonce)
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

    /// Call when connectivity changes (Android doesn't tell native code).
    pub async fn network_changed(&self) {
        let node = self.node.clone();
        self.run(async move { node.network_changed().await }).await;
    }
}

#[uniffi::export]
impl NectarlinkNode {
    // ---- Pairing ----

    /// Enters pairing mode and returns the link to show as a QR code.
    pub async fn pairing_start_qr(&self) -> Result<String> {
        let node = self.node.clone();
        self.run(async move { Ok(node.pairing_start_qr().await?.to_uri()) }).await
    }

    /// Pairs with the device whose pairing link was scanned.
    pub async fn pairing_join(&self, link: String) -> Result<()> {
        let node = self.node.clone();
        self.run(async move { Ok(node.pairing_join(&link).await?) }).await
    }

    /// Starts nearby pairing with a discovered device in pairing mode; the
    /// code to compare arrives as `Event::PairingCode`.
    pub async fn pairing_start_nearby(&self, peer: String) -> Result<()> {
        let peer = parse_id(&peer)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.pairing_start_nearby(peer).await?) }).await
    }

    /// Answers the code comparison.
    pub fn pairing_confirm(&self, codes_match: bool) -> Result<()> {
        Ok(self.node.pairing_confirm(codes_match)?)
    }

    pub fn pairing_cancel(&self) {
        self.node.pairing_cancel();
    }

    /// Whether a list of nearby devices (pairing) is on screen: the LAN is
    /// then asked who's there often, and rarely otherwise, to save battery.
    pub fn set_discovery_fast(&self, fast: bool) {
        self.node.set_discovery_fast(fast);
    }

    /// Tells the core whether the device screen is interactive (on).
    ///
    /// When `false`, LAN discovery stays alive to answer peer queries, while
    /// periodic mDNS announcements/queries slow down to save battery.
    pub fn set_screen_interactive(&self, interactive: bool) {
        self.node.set_screen_interactive(interactive);
    }

    pub fn discovered_devices(&self) -> Vec<DiscoveredDevice> {
        self.node.discovered_devices().into_iter().map(Into::into).collect()
    }

    // ---- Paired devices ----

    pub fn paired_devices(&self) -> Result<Vec<PairedDevice>> {
        Ok(self.node.paired_devices()?.into_iter().map(Into::into).collect())
    }

    pub async fn unpair(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.unpair(id).await?) }).await
    }

    /// Asks a PC this phone is plugged into over USB to start this phone's
    /// Elevated helper (`docs/protocol/elevated-usb.md`); returns its port.
    pub async fn elevated_usb_start(
        &self,
        pc_id: String,
        apk: String,
        token: String,
        grants: Vec<String>,
    ) -> Result<u16> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.elevated_usb_start(id, apk, token, grants).await?) }).await
    }

    /// Asks paired device `id` for its part of the problem report being
    /// made; with `log`, its user is asked to share its recent log too
    /// (a `ReportLogArrived` event follows). `report_prepare` includes what
    /// came back.
    pub async fn report_ask(&self, id: String, log: bool, just_now: bool) -> ReportPeer {
        let Ok(peer) = parse_id(&id) else { return ReportPeer::Offline };
        let node = self.node.clone();
        let asked = self.run(async move { Ok(node.diag_ask(peer, log, just_now).await?) }).await;
        match asked {
            Ok(part) => {
                let state = match part.log {
                    core::PeerLog::Asking => ReportPeer::Asking,
                    core::PeerLog::Busy => ReportPeer::Busy,
                    core::PeerLog::NotAsked => ReportPeer::Included,
                };
                peer_parts().insert(peer, part);
                state
            }
            Err(NectarlinkError::Unsupported) => ReportPeer::Unsupported,
            Err(_) => ReportPeer::Offline,
        }
    }

    /// This phone's user answered `id`'s request for its log.
    pub async fn report_log_answer(&self, id: String, share: bool) -> Result<()> {
        let peer = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.diag_log_answer(peer, share).await?) }).await
    }

    pub async fn ring(&self, id: String, on: bool) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.ring(id, on).await?) }).await
    }

    pub async fn stop_ringing(&self) -> Result<()> {
        let node = self.node.clone();
        self.run(async move {
            node.stop_ringing().await;
            Ok(())
        })
        .await
    }

    /// Sends a note to device `id` in the chat between them (#698); its note ID.
    pub async fn send_chat(&self, id: String, text: String) -> Result<String> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_chat(id, text).await?) }).await
    }

    /// Changes a note this device sent device `id`.
    pub async fn edit_chat(&self, id: String, note_id: String, text: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.edit_chat(id, note_id, text).await?) }).await
    }

    /// Deletes a note in the chat with device `id`, on both.
    pub async fn delete_chat(&self, id: String, note_id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.delete_chat(id, note_id).await?) }).await
    }

    /// Whether paired device `id` offered `capability` (`chat.messages`, say)
    /// when it last connected: false when its app is too old for it.
    pub fn peer_offers(&self, id: String, capability: String) -> Result<bool> {
        Ok(self.node.peer_offers(parse_id(&id)?, &capability))
    }

    /// Which session paired device `id` is connected through, as a number that
    /// changes with every new session; `None` while it's offline. A link that
    /// changes on the same path can still be a new connection: when the PC's
    /// app restarts and dials again, its new session replaces the old one with
    /// no "offline" between.
    pub fn session_epoch(&self, id: String) -> Result<Option<u64>> {
        Ok(self.node.session_epoch(&parse_id(&id)?))
    }

    /// The Bluetooth beacon frames paired PC `id` may broadcast around now
    /// (`nectarlink_core::beacon`), to look for it. Empty until that PC has
    /// given its beacon secret (an older PC never does).
    pub fn peer_beacon_frames(&self, id: String) -> Result<Vec<Vec<u8>>> {
        Ok(self.node.peer_beacon_frames(parse_id(&id)?).into_iter().map(|f| f.to_vec()).collect())
    }

    /// The beacon UUIDs paired PC `id` may broadcast around now, for a PC
    /// that sends that form (macOS). Empty otherwise.
    pub fn peer_beacon_uuids(&self, id: String) -> Result<Vec<String>> {
        Ok(self.node.peer_beacon_uuids(parse_id(&id)?).iter().map(core::beacon::uuid_string).collect())
    }

    /// This phone's proximity settings for PC `id` (#862).
    pub fn proximity_settings(&self, id: String) -> Result<ProximitySettings> {
        Ok(self.node.proximity_settings(parse_id(&id)?).into())
    }

    /// Changes this phone's proximity settings for PC `id`.
    pub fn set_proximity_settings(&self, id: String, settings: ProximitySettings) -> Result<()> {
        Ok(self.node.set_proximity_settings(parse_id(&id)?, settings.into())?)
    }

    /// Whether this phone can listen for beacons now.
    pub fn set_proximity_radio(&self, radio: ProximityRadio) {
        self.node.set_proximity_radio(match radio {
            ProximityRadio::On => core::ProximityRadio::On,
            ProximityRadio::Off => core::ProximityRadio::Off,
            ProximityRadio::NoPermission => core::ProximityRadio::NoPermission,
        });
    }

    /// "I'm at <PC>" for PC `id`: near for an hour, or cancelled.
    pub fn set_proximity_override(&self, id: String, on: bool) -> Result<()> {
        self.node.set_proximity_override(parse_id(&id)?, on);
        Ok(())
    }

    /// The scanner heard `data` (manufacturer data for company `0xFFFF`, or
    /// a service UUID's 16 bytes) at `rssi_dbm`. Returns the PC's ID if it's
    /// one of this phone's PCs.
    pub fn proximity_heard(&self, data: Vec<u8>, rssi_dbm: i16) -> Option<String> {
        self.node.proximity_heard(&data, rssi_dbm).map(|id| id.to_string())
    }

    /// The PCs to listen for now. Ask again on each `Event::Proximity` and
    /// at every 15-minute window.
    pub fn proximity_scan_targets(&self) -> Vec<ProximityScanTarget> {
        self.node
            .proximity_scan_targets()
            .into_iter()
            .map(|t| ProximityScanTarget {
                pc_id: t.pc.to_string(),
                frames: t.frames.iter().map(|f| f.to_vec()).collect(),
                uuids: t.uuids.iter().map(core::beacon::uuid_string).collect(),
            })
            .collect()
    }

    /// This phone's verdict for PC `id`, once it has one.
    pub fn proximity(&self, id: String) -> Result<Option<ProximityView>> {
        Ok(self.node.proximity(parse_id(&id)?).map(Into::into))
    }

    /// The smoothed reading of PC `id`'s beacon now, for "Measure where I sit".
    pub fn proximity_median(&self, id: String) -> Result<Option<i16>> {
        Ok(self.node.proximity_median(parse_id(&id)?))
    }

    /// Whether automatic clipboard sync with PC `id` is paused because this
    /// phone is away from it.
    pub fn proximity_pauses_clipboard(&self, id: String) -> Result<bool> {
        Ok(self.node.proximity_pauses_clipboard(parse_id(&id)?))
    }

    /// Dismisses a paired phone's or tablet's notification there, after it
    /// was dismissed here (`notify.dismiss`).
    pub async fn dismiss_peer_notification(&self, id: String, key: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.dismiss_notification(id, key).await?) }).await
    }

    pub fn capabilities(&self, id: String) -> Result<Vec<Feature>> {
        Ok(features(&self.node.capabilities(parse_id(&id)?)?))
    }

    pub fn device_toggles(&self, id: String) -> Result<Vec<DeviceToggle>> {
        Ok(self
            .node
            .device_toggles(parse_id(&id)?)?
            .into_iter()
            .map(|(name, enabled)| DeviceToggle { name: name.into(), enabled })
            .collect())
    }

    pub fn set_device_toggle(&self, id: String, name: String, enabled: bool) -> Result<()> {
        Ok(self.node.set_device_toggle(parse_id(&id)?, &name, enabled)?)
    }

    /// Turns reconnecting to a paired device by itself off ("Stop
    /// reconnecting": disconnects and stays disconnected, still paired) or
    /// back on (dials it right away). Kept across restarts.
    pub fn set_reconnect(&self, id: String, on: bool) -> Result<()> {
        Ok(self.node.set_reconnect(parse_id(&id)?, on)?)
    }
}

#[uniffi::export]
impl NectarlinkNode {
    // ---- Files ----

    /// Sends files to a paired PC; returns the transfer's ID. Progress
    /// arrives as `Event::Transfer`.
    pub async fn send_files(&self, id: String, files: Vec<FileToSend>) -> Result<String> {
        let files = files_to_send(files)?;
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_files(id, files).await?) }).await
    }

    /// Hands off a document to a paired PC and asks the PC to open it with the
    /// default application once it arrives (`docs/protocol/files.md`).
    pub async fn send_handoff_files(&self, id: String, files: Vec<FileToSend>) -> Result<String> {
        let files = files_to_send(files)?;
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_handoff_files(id, files).await?) }).await
    }

    /// Sends files and asks the receiver to show its share chooser on arrival.
    pub async fn send_share_files(&self, id: String, files: Vec<FileToSend>) -> Result<String> {
        let files = files_to_send(files)?;
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_share_files(id, files).await?) }).await
    }

    /// Sends a voice recording and its markers to a paired PC; returns the
    /// transfer's ID. Progress arrives as `Event::Transfer`.
    pub async fn send_recording(
        &self,
        id: String,
        file: FileToSend,
        markers: Vec<RecordingMarker>,
    ) -> Result<String> {
        let file = file_to_send(file)?;
        let id = parse_id(&id)?;
        let markers = markers.into_iter().map(Into::into).collect();
        let node = self.node.clone();
        self.run(async move { Ok(node.send_recording(id, file, markers).await?) }).await
    }

    /// Accepts an incoming transfer waiting for user confirmation (LocalSend).
    pub fn accept_transfer(&self, transfer_id: String) {
        self.node.accept_transfer(&transfer_id);
    }

    /// Pauses an active transfer in either direction, preserving partial files on the receiver.
    pub fn pause_transfer(&self, transfer_id: String) {
        self.node.pause_transfer(&transfer_id);
    }

    /// Resumes a manually paused transfer in either direction.
    pub fn resume_transfer(&self, transfer_id: String) {
        self.node.resume_transfer(&transfer_id);
    }

    /// Cancels a transfer in either direction (or declines a pending incoming
    /// LocalSend transfer).
    pub fn cancel_transfer(&self, transfer_id: String) {
        self.node.cancel_transfer(&transfer_id);
    }

    // ---- Persistent outgoing send queue ----

    /// Lists items in the persistent outgoing send queue (ordered by `seq ASC`),
    /// optionally filtered to a single paired `peer_id`.
    pub fn send_queue(&self, peer_id: Option<String>) -> Result<Vec<FfiQueueItem>> {
        let peer = match peer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => Some(parse_id(id)?),
            None => None,
        };
        Ok(self.node.send_queue(peer)?.into_iter().map(Into::into).collect())
    }

    /// Returns the ID of the most recently queued active (`Waiting` or `Sending`) item for `peer_id`.
    pub fn latest_queued_id_for_peer(&self, peer_id: String) -> Option<String> {
        let peer = parse_id(peer_id.trim()).ok()?;
        self.node.latest_queued_id_for_peer(peer)
    }

    /// Cancels and removes a single item from the outgoing send queue (and cancels
    /// its active file transfer and cleans up staged files if applicable).
    pub fn cancel_queue_item(&self, id: String) -> Result<bool> {
        Ok(self.node.cancel_queue_item(&id)?)
    }

    /// Cancels and removes all active (`Waiting` and `Sending`) items in the outgoing
    /// send queue (optionally filtered to `peer_id`), returning the number of items cancelled.
    pub fn cancel_all_queue_items(&self, peer_id: Option<String>) -> Result<u32> {
        let peer = match peer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => Some(parse_id(id)?),
            None => None,
        };
        Ok(self.node.cancel_all_queue_items(peer)?)
    }

    /// Resets a failed or expired queue item back to `Waiting` so it retries immediately.
    pub fn retry_queue_item(&self, id: String) -> Result<bool> {
        Ok(self.node.retry_queue_item(&id)?)
    }

    /// Resets all failed or expired queue items (optionally filtered to `peer_id`)
    /// back to `Waiting` and returns the number of items reset.
    pub fn retry_all_failed_queue_items(&self, peer_id: Option<String>) -> Result<u32> {
        let peer = match peer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => Some(parse_id(id)?),
            None => None,
        };
        Ok(self.node.retry_all_failed_queue_items(peer)?)
    }

    /// Removes all failed and expired items from the outgoing send queue
    /// (optionally filtered to `peer_id`), cleans up their staged files, and returns
    /// the number of items removed.
    pub fn clear_finished_queue_items(&self, peer_id: Option<String>) -> Result<u32> {
        let peer = match peer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => Some(parse_id(id)?),
            None => None,
        };
        Ok(self.node.clear_finished_queue_items(peer)?)
    }

    /// Marks any `Waiting` queue items whose TTL has elapsed as `Expired` and
    /// returns the number of items expired.
    pub fn expire_stale_queue_items(&self) -> Result<u32> {
        Ok(self.node.expire_stale_queue_items()?)
    }

    // ---- LocalSend compatibility ----

    /// Whether LocalSend v2.1 compatibility is enabled on this phone.
    pub fn localsend_enabled(&self) -> bool {
        self.node.localsend_enabled()
    }

    /// Turns LocalSend v2.1 compatibility on or off (persisted encrypted on disk).
    pub fn set_localsend_enabled(&self, enabled: bool) -> Result<()> {
        Ok(self.node.set_localsend_enabled(enabled)?)
    }

    /// Whether this phone's LocalSend server is actively bound and receiving.
    pub fn localsend_receiving(&self) -> bool {
        self.node.localsend_receiving()
    }

    /// Returns the LocalSend peers currently discovered on the local network.
    pub fn localsend_peers(&self) -> Vec<LocalSendPeer> {
        self.node.localsend_peers().into_iter().map(Into::into).collect()
    }

    /// Broadcasts a fresh LocalSend UDP multicast announcement.
    pub fn refresh_localsend(&self) {
        self.node.refresh_localsend();
    }

    /// Probes `host:port` via the LocalSend v2.1 HTTP/HTTPS API and adds the peer if found.
    pub async fn probe_localsend_peer(&self, host: String, port: u16) -> Result<LocalSendPeer> {
        let node = self.node.clone();
        self.run(async move { Ok(node.probe_localsend_peer(&host, port).await?.into()) }).await
    }
}

#[uniffi::export]
impl NectarlinkNode {
    // ---- Clipboard ----

    /// Puts text on a paired PC's clipboard.
    pub async fn send_clipboard(&self, id: String, text: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_clipboard(id, text).await?) }).await
    }

    /// Puts text (and optional HTML and RTF rich text) on a paired PC's
    /// clipboard.
    pub async fn send_clipboard_rich(
        &self,
        id: String,
        text: String,
        html: Option<String>,
        rtf: Option<String>,
    ) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_clipboard_rich(id, text, html, rtf).await?) }).await
    }

    /// Puts a password or the like on a connected PC's clipboard: never recorded
    /// or queued.
    pub async fn send_clipboard_private(&self, id: String, text: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_clipboard_private(id, text).await?) }).await
    }

    /// Puts an image (`image/png` or `image/jpeg`) on a paired PC's
    /// clipboard.
    pub async fn send_clipboard_image(&self, id: String, mime: String, bytes: Vec<u8>) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_clipboard_image(id, mime, bytes).await?) }).await
    }

    /// Sends an automatic image to a connected PC without queueing.
    pub async fn send_clipboard_image_live(&self, id: String, mime: String, bytes: Vec<u8>) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.send_clipboard_image_live(id, mime, bytes).await?) }).await
    }

    /// Whether the local clipboard history is enabled.
    pub fn clipboard_history_enabled(&self) -> bool {
        self.node.clipboard_history_enabled()
    }

    /// Turns the local clipboard history on or off.
    pub fn set_clipboard_history_enabled(&self, enabled: bool) -> Result<()> {
        Ok(self.node.set_clipboard_history_enabled(enabled)?)
    }

    /// Lists the local clipboard history (pinned first, then newest first),
    /// optionally filtered by `query`.
    pub fn clipboard_history(&self, query: Option<String>) -> Vec<ClipboardHistoryEntry> {
        self.node.clipboard_history(query.as_deref()).into_iter().map(Into::into).collect()
    }

    /// Decrypts and returns the image bytes for an image entry in the
    /// clipboard history, or `None` if not found.
    pub fn clipboard_history_image(&self, id: String) -> Option<Vec<u8>> {
        self.node.clipboard_history_image(&id).map(|(_, bytes)| bytes)
    }

    /// Pins or unpins an entry in the clipboard history.
    pub fn pin_clipboard_history(&self, id: String, pinned: bool) -> bool {
        self.node.pin_clipboard_history(&id, pinned)
    }

    /// Deletes one entry from the clipboard history.
    pub fn delete_clipboard_history(&self, id: String) -> bool {
        self.node.delete_clipboard_history(&id)
    }

    /// Clears the entire clipboard history and deletes its encrypted files from disk.
    pub fn clear_clipboard_history(&self) -> Result<()> {
        Ok(self.node.clear_clipboard_history()?)
    }

    /// Copies a clipboard history entry back onto this device's OS clipboard.
    pub fn copy_clipboard_history(&self, id: String) -> Result<()> {
        Ok(self.node.copy_clipboard_history(&id)?)
    }

    /// Sends a clipboard history entry (text or image) again to a paired device.
    pub async fn resend_clipboard_history(&self, clip_id: String, device_id: String) -> Result<()> {
        let peer = parse_id(&device_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.resend_clipboard_history(peer, &clip_id).await?) }).await
    }

    // ---- Timeline ----

    /// Returns the local timeline's retention policy.
    pub fn timeline_retention(&self) -> Result<TimelineRetention> {
        Ok(self.node.timeline_retention()?.into())
    }

    /// Updates the local timeline's retention policy and runs an immediate purge.
    pub fn set_timeline_retention(&self, max_days: u32, max_entries: u32) -> Result<()> {
        Ok(self.node.set_timeline_retention(core::TimelineRetention { max_days, max_entries })?)
    }

    /// Queries a page of the local cross-device timeline (newest first).
    pub fn timeline_page(
        &self,
        kind: Option<TimelineKind>,
        device_id: Option<String>,
        search: Option<String>,
        offset: u32,
        limit: u32,
    ) -> Result<TimelinePage> {
        let device = match device_id {
            Some(ref id) if !id.is_empty() => Some(parse_id(id)?),
            _ => None,
        };
        Ok(self
            .node
            .timeline_page(&core::TimelineQuery {
                kind: kind.map(Into::into),
                device,
                search,
                offset,
                limit,
            })?
            .into())
    }

    /// Deletes one timeline entry by row ID.
    pub fn delete_timeline_entry(&self, id: i64) -> Result<bool> {
        Ok(self.node.delete_timeline_entry(id)?)
    }

    /// Clears all timeline entries.
    pub fn clear_timeline(&self) -> Result<()> {
        let _ = self.node.clear_timeline()?;
        Ok(())
    }

    /// Updates a timeline entry matching `ref_id` (e.g. after publishing an
    /// incoming transfer to `MediaStore`).
    pub fn update_timeline_by_ref(
        &self,
        ref_id: String,
        kind: TimelineKind,
        title: String,
        detail: String,
        target: String,
        size_bytes: u64,
    ) {
        self.node.update_timeline_by_ref(&ref_id, kind.into(), &title, &detail, &target, size_bytes);
    }

    // ---- Data retention & privacy ----

    /// Returns current item/byte counts and retention settings across local history and caches.
    pub fn data_retention_counts(&self) -> DataRetentionCounts {
        self.node.data_retention_counts().into()
    }

    /// Clears all locally cached `MessagingStyle` chat threads and messages.
    pub fn clear_message_cache(&self) -> Result<()> {
        Ok(self.node.clear_message_cache()?)
    }

    /// Clears all file transfer records from the local timeline without deleting downloaded files.
    pub fn clear_received_file_history(&self) -> Result<()> {
        Ok(self.node.clear_received_file_history()?)
    }

    /// Wipes all local history and caches (encrypted clipboard history, timeline, and message cache)
    /// while preserving device identity, paired devices, and per-device feature toggles.
    pub fn clear_all_local_data(&self) -> Result<()> {
        Ok(self.node.clear_all_local_data()?)
    }

    /// The context chip suggestion for the most recently received text clip, if any.
    pub fn last_clip_suggestion(&self) -> Option<ClipSuggestion> {
        self.node.last_clip_suggestion().map(|(_, s)| s.into())
    }
}

#[uniffi::export]
impl NectarlinkNode {
    // ---- Media ----

    /// This phone's media players changed (most relevant first).
    pub async fn media_changed(&self, players: Vec<MediaPlayer>) {
        let node = self.node.clone();
        self.run(async move { node.media_changed(players.into_iter().map(Into::into).collect()).await })
            .await;
    }

    /// Runs a command on a paired device's media player; `position`
    /// (milliseconds) for seeking.
    pub async fn media_command(
        &self,
        id: String,
        player: String,
        action: MediaAction,
        position: Option<u64>,
    ) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.media_command(id, player, action.into(), position).await?) }).await
    }

    // ---- Notifications ----

    /// A notification appeared or changed on this phone.
    pub async fn notification_posted(&self, notification: Notification) {
        let node = self.node.clone();
        self.run(async move { node.notification_posted(notification.into()).await }).await;
    }

    pub async fn notification_removed(&self, key: String) {
        let node = self.node.clone();
        self.run(async move { node.notification_removed(key).await }).await;
    }

    /// Everything this phone shows now (listener connected), or nothing
    /// (access revoked).
    pub async fn notifications_reset(&self, items: Vec<Notification>) {
        let node = self.node.clone();
        self.run(async move { node.notifications_reset(items.into_iter().map(Into::into).collect()).await })
            .await;
    }

    /// This phone's messages changed (in `thread`, or anywhere when null):
    /// PCs that show them catch up.
    pub async fn sms_changed(&self, thread: Option<String>) {
        let node = self.node.clone();
        self.run(async move { node.sms_changed(thread).await }).await;
    }

    /// This phone's call history changed: PCs that show it catch up.
    pub async fn call_log_changed(&self) {
        let node = self.node.clone();
        self.run(async move { node.call_log_changed().await }).await;
    }

    /// This phone's contacts changed: PCs that show them catch up.
    pub async fn contacts_changed(&self) {
        let node = self.node.clone();
        self.run(async move { node.contacts_changed().await }).await;
    }

    /// A call on this phone rang, was answered or ended: tells the PCs that
    /// show calls (and are allowed them), now and when they connect during it.
    pub async fn call_changed(&self, call: Call) -> Result<()> {
        let node = self.node.clone();
        let call = core::CallState {
            id: call.id,
            state: match call.state {
                CallPhase::Ringing => "ringing",
                CallPhase::Active => "active",
                CallPhase::Ended => "ended",
            }
            .into(),
            incoming: call.incoming,
            number: call.number,
            name: call.name,
            photo: call.photo,
            missed: call.missed,
            since: call.since,
            controls: call.controls.map(|c| core::CallControls {
                muted: c.muted,
                speaker: c.speaker,
                held: c.held,
                can_hold: c.can_hold,
            }),
            app: call.app,
            quiet: call.quiet,
            silenced: call.silenced,
        };
        self.run(async move { Ok(node.call_changed(call).await?) }).await
    }

    /// This phone's quick settings state (on startup and whenever any toggle
    /// changes): tells the PCs that show toggles (and are allowed them).
    pub async fn toggles_changed(&self, toggles: PhoneToggles) -> Result<()> {
        let node = self.node.clone();
        let toggles: core::PhoneToggles = toggles.into();
        self.run(async move { Ok(node.toggles_changed(toggles).await?) }).await
    }

    /// This phone's home-screen wallpaper changed, or whether it can be read
    /// (All files access came or went): the PCs that show it get it again,
    /// read through `Platform::phone_wallpaper`.
    pub async fn wallpaper_changed(&self) {
        let node = self.node.clone();
        self.run(async move { node.wallpaper_changed().await }).await;
    }
}

#[uniffi::export]
impl NectarlinkNode {
    /// Opens this phone's screen stream to a PC that asked (after the user
    /// agreed).
    pub async fn mirror_open(&self, pc_id: String) -> Result<Arc<MirrorStream>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(Arc::new(MirrorStream(node.mirror_open(id).await?))) }).await
    }

    /// Opens this phone's sound stream to a PC that asked for it with the
    /// screen.
    pub async fn mirror_open_audio(&self, pc_id: String) -> Result<Arc<MirrorStream>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(Arc::new(MirrorStream(node.mirror_open_audio(id).await?))) }).await
    }

    /// The Elevated helper's taps and keys are refused by this phone (Xiaomi,
    /// until USB debugging (Security settings) is on): tells the PC showing
    /// mirroring `session`, so it can say what to turn on.
    pub async fn mirror_input_blocked(&self, pc_id: String, session: u32) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_notice(id, session, core::MIRROR_NOTICE_INPUT_BLOCKED).await.map_err(Into::into)
        })
        .await
    }

    /// This phone lit its own screen, which `pc_id` had turned off while it
    /// mirrors it, on the phone (#1424): tells that PC why, so it shows the
    /// screen on for the rest of this mirroring.
    pub async fn mirror_screen_lit(&self, pc_id: String, why: ScreenLit) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(
            async move { node.mirror_notice(id, core::MIRROR_SCREEN, why.code()).await.map_err(Into::into) },
        )
        .await
    }

    /// Tells a paired PC how loud to play this phone's sound (`0..=100`, #577):
    /// the phone's volume keys while its sound plays there.
    pub async fn mirror_volume(&self, pc_id: String, level: u8) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.mirror_volume(id, level).await?) }).await
    }

    /// Tells a paired PC that mirroring or remote keyboard input on `session` has stopped (`mirror.stop`).
    pub async fn mirror_stop(&self, pc_id: String, session: u32) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_stop(id, session).await;
            Ok(())
        })
        .await
    }

    /// Tells a paired PC that an app window (`session`) ended, and why when
    /// it's worth showing there (`mirror.stop` with `reason`: its app
    /// couldn't start). Over 300 bytes is cut short.
    pub async fn mirror_end(&self, pc_id: String, session: u32, reason: Option<String>) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_end(id, session, reason).await;
            Ok(())
        })
        .await
    }

    /// Asks a paired PC to stream its screen to this phone (`mirror.start`, `session == 0`),
    /// or with `watch`, what that PC player plays, with its sound (Play on phone, after the
    /// PC offered it). With `sound` (Sound on phone), the PC's sound comes with its screen,
    /// from a PC that offers `mirror.capture.sound`; any other sends the screen alone.
    /// With `camera`, the PC's webcam instead of its screen, from a PC that offers
    /// `mirror.camera` (view only, no sound).
    #[allow(clippy::too_many_arguments)]
    pub async fn start_pc_mirror(
        &self,
        pc_id: String,
        max_size: u32,
        fps: u32,
        bitrate: u32,
        watch: Option<String>,
        display: Option<u32>,
        sound: bool,
        window: Option<String>,
        camera: bool,
    ) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        let options = core::MirrorStart {
            max_size,
            fps,
            bitrate,
            audio: !camera && (watch.is_some() || sound),
            session: core::MIRROR_SCREEN,
            app: None,
            stay_awake: false,
            screen_off: false,
            watch,
            sound_only: false,
            display,
            app_user: None,
            window,
            no_prompt: false,
            notification_key: None,
            camera,
        };
        self.run(async move { Ok(node.mirror_start(id, options).await?) }).await
    }

    pub async fn pc_windows(&self, pc_id: String) -> Result<Vec<PcWindow>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            Ok(node
                .mirror_windows(id)
                .await?
                .into_iter()
                .map(|w| PcWindow { id: w.id, title: w.title, preview: w.preview })
                .collect())
        })
        .await
    }

    /// A paired PC's screens, the main one first, to pick the one to view;
    /// empty from a PC that only shares its main one (#442).
    pub async fn pc_displays(&self, pc_id: String, want_previews: bool) -> Result<Vec<PcDisplay>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            Ok(node
                .mirror_displays_with_previews(id, want_previews)
                .await?
                .into_iter()
                .map(|d| PcDisplay {
                    id: d.id,
                    width: d.width,
                    height: d.height,
                    primary: d.primary,
                    preview: d.preview,
                })
                .collect())
        })
        .await
    }

    /// Asks a paired PC for a fresh keyframe on its screen stream (`mirror.keyframe`).
    pub async fn request_pc_mirror_keyframe(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_keyframe(id, core::MIRROR_SCREEN).await;
            Ok(())
        })
        .await
    }

    /// Sends touch, scroll, key, or text input to a paired PC's mirrored screen (`mirror.input`).
    pub async fn send_pc_mirror_input(&self, pc_id: String, input: MirrorInputEvent) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        let input: core::MirrorInput = input.into();
        self.run(async move { Ok(node.mirror_input(id, core::MIRROR_SCREEN, input).await?) }).await
    }

    /// Sends this phone's stylus to a paired PC whose screen it views, as
    /// that PC's pen tablet (`mirror.pen`): `samples` oldest first. Returns
    /// without waiting for the network, so the app can call it for every pen
    /// event as it comes, in order. `Unsupported` for a PC without `mirror.pen`.
    pub fn send_pc_mirror_pen(&self, pc_id: String, samples: Vec<PenSample>) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let samples: Vec<core::PenSample> = samples.into_iter().map(Into::into).collect();
        Ok(self.node.mirror_pen(id, &samples)?)
    }

    /// Preferred webcam codecs accepted by the connected PC, with H.264 as fallback.
    pub fn webcam_codecs(&self, pc_id: String) -> Result<Vec<String>> {
        Ok(self.node.webcam_codecs(parse_id(&pc_id)?)?)
    }

    /// Screen codecs accepted by the connected receiver, with H.264 fallback.
    pub fn mirror_codecs(&self, pc_id: String) -> Result<Vec<String>> {
        Ok(self.node.mirror_codecs(parse_id(&pc_id)?)?)
    }

    /// Opens this phone's camera stream to a paired PC (`docs/protocol/webcam.md`).
    pub async fn webcam_open(&self, pc_id: String) -> Result<Arc<MirrorStream>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(Arc::new(MirrorStream(node.webcam_open(id).await?))) }).await
    }

    /// Opens this phone's microphone stream to a paired PC (`docs/protocol/mic.md`):
    /// a config packet (`mirror_audio_config`) first, then 16-bit PCM.
    pub async fn mic_open(&self, pc_id: String) -> Result<Arc<MirrorStream>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(Arc::new(MirrorStream(node.mic_open(id).await?))) }).await
    }

    /// Opens the call's other party to a paired PC (`call.audio`, `downlink`):
    /// a config packet (`mirror_audio_config(16000, 1)`) first, then 16-bit PCM.
    pub async fn call_audio_open(&self, pc_id: String) -> Result<Arc<MirrorStream>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(Arc::new(MirrorStream(node.call_audio_open(id, false).await?))) }).await
    }

    /// Gives the call's sound back to the phone and tells the PC.
    pub async fn call_audio_stop(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.call_audio_stop(id).await;
            Ok(())
        })
        .await
    }

    /// The phone's system stopped letting it reach the call's sound while the
    /// call went on: the sound is back on the phone, and the PC is told why.
    /// `detail` is what the phone saw of it (which way failed and how), for
    /// both devices' logs.
    pub async fn call_audio_lost(&self, pc_id: String, detail: Option<String>) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.call_audio_lost(id, detail).await;
            Ok(())
        })
        .await
    }

    /// Stops this phone's microphone stream to a paired PC and tells the PC.
    pub async fn mic_stop(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mic_stop(id).await;
            Ok(())
        })
        .await
    }

    /// Stops this phone's webcam stream to a paired PC and tells the PC.
    pub async fn webcam_stop(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.webcam_stop(id).await;
            Ok(())
        })
        .await
    }

    // ---- Continuity Camera ----

    /// Sends a captured photo or scanned document from this phone to a requesting PC.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_camera_capture_result(
        &self,
        pc_id: String,
        request_id: String,
        mode: String,
        file_name: String,
        mime: String,
        width: u32,
        height: u32,
        data: Vec<u8>,
    ) -> Result<()> {
        let peer = parse_id(&pc_id)?;
        let mode = match mode.as_str() {
            "photo" => core::CameraCaptureMode::Photo,
            "scan" => core::CameraCaptureMode::Scan,
            other => {
                return Err(NectarlinkError::Internal { reason: format!("unknown capture mode {other:?}") });
            }
        };
        let meta = core::CameraCaptureResultMeta {
            request_id,
            mode,
            file_name,
            mime,
            size: data.len() as u64,
            width,
            height,
        };
        let node = self.node.clone();
        self.run(async move { Ok(node.send_camera_capture_result(peer, meta, data).await?) }).await
    }

    /// Cancels an in-flight Continuity Camera capture request on either side.
    pub async fn cancel_camera_capture(
        &self,
        peer_id: String,
        request_id: String,
        reason: Option<String>,
    ) -> Result<()> {
        let peer = parse_id(&peer_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.cancel_camera_capture(peer, request_id, reason).await?) }).await
    }

    /// Requests a Continuity Camera capture (`mode` is `"photo"` or `"scan"`) from a paired phone.
    pub async fn request_camera_capture(
        &self,
        peer_id: String,
        request_id: String,
        mode: String,
    ) -> Result<()> {
        let peer = parse_id(&peer_id)?;
        let mode = match mode.as_str() {
            "photo" => core::CameraCaptureMode::Photo,
            "scan" => core::CameraCaptureMode::Scan,
            other => {
                return Err(NectarlinkError::Internal { reason: format!("unknown capture mode {other:?}") });
            }
        };
        let node = self.node.clone();
        self.run(async move { Ok(node.request_camera_capture(peer, request_id, mode).await?) }).await
    }
}

#[uniffi::export]
impl NectarlinkNode {
    /// Requests an unlock prompt for an already signed-in, locked Windows session.
    pub async fn unlock_from_phone(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.unlock_from_phone(id).await?) }).await
    }

    /// Locks a paired PC (`sleep`: puts it to sleep instead).
    pub async fn pc_power(&self, id: String, sleep: bool) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        let action = if sleep { core::PowerAction::Sleep } else { core::PowerAction::Lock };
        self.run(async move { Ok(node.pc_power(id, action).await?) }).await
    }

    /// Asks a paired PC to play this phone's sound (#398).
    pub async fn ask_pc_for_phone_sound(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.ask_pc_for_phone_sound(id).await?) }).await
    }

    /// Shuts a paired PC down (only one that offers `pc.power.shutdown`).
    pub async fn pc_shutdown(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.pc_power(id, core::PowerAction::Shutdown).await?) }).await
    }

    /// Restarts a paired PC (only one that offers `pc.power.restart`).
    pub async fn pc_restart(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.pc_power(id, core::PowerAction::Restart).await?) }).await
    }

    /// Turns a paired PC's screens off and nothing else (only one that offers
    /// `pc.power.screen-off`).
    pub async fn pc_screen_off(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.pc_power(id, core::PowerAction::ScreenOff).await?) }).await
    }

    /// Hibernates a paired PC (only one that offers `pc.power.hibernate`).
    pub async fn pc_hibernate(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.pc_power(id, core::PowerAction::Hibernate).await?) }).await
    }

    /// Sends Wake-on-LAN magic packets for a paired PC over UDP to its stored
    /// subnet broadcasts, its last local address and `255.255.255.255` on
    /// ports 9 and 7, repeated a few times over ~2 s. With `network` (the
    /// phone's Wi-Fi or Ethernet `Network.getNetworkHandle()`), each packet
    /// also goes out on that network. `NectarlinkError::Network` when not
    /// one packet went out.
    pub async fn wake(&self, id: String, network: Option<u64>) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.wake_on(id, network).await?) }).await
    }

    /// Opens a web link on a paired PC.
    pub async fn open_link(&self, id: String, url: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.open_link(id, url).await?) }).await
    }

    // ---- Remote input (touchpad, keyboard, presentation) ----

    /// Checks whether a paired PC allows remote mouse/keyboard input from this
    /// phone (`NectarlinkError::Denied` when `remote_input` is off on the PC,
    /// which also triggers a one-time confirmation prompt there).
    pub async fn remote_check(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_check(id).await?) }).await
    }

    /// Moves a paired PC's mouse cursor by `(dx, dy)` logical pixels over
    /// QUIC datagrams (or the `remote/motion` stream fallback).
    pub async fn remote_move(&self, id: String, dx: f32, dy: f32) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_move(id, dx, dy).await?) }).await
    }

    /// Scrolls on a paired PC (`dy` > 0 scrolls down, `dx` > 0 scrolls right,
    /// in wheel notches). When `fast` is true, sends over QUIC datagrams.
    pub async fn remote_scroll(&self, id: String, dx: f32, dy: f32, fast: bool) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move {
            if fast {
                Ok(node.remote_scroll_fast(id, dx, dy).await?)
            } else {
                Ok(node.remote_input(id, core::RemoteInput::Scroll { dx, dy }).await?)
            }
        })
        .await
    }

    /// Presses, releases or clicks a mouse button (`"left"`, `"right"` or
    /// `"middle"`; `action`: `"down"`, `"up"` or `"click"`) on a paired PC.
    pub async fn remote_button(&self, id: String, button: String, action: String) -> Result<()> {
        let id = parse_id(&id)?;
        let button = match button.as_str() {
            "left" => core::MouseButton::Left,
            "right" => core::MouseButton::Right,
            "middle" => core::MouseButton::Middle,
            _ => return Err(NectarlinkError::Internal { reason: format!("invalid mouse button: {button}") }),
        };
        let action = match action.as_str() {
            "down" => core::ButtonAction::Down,
            "up" => core::ButtonAction::Up,
            "click" => core::ButtonAction::Click,
            _ => {
                return Err(NectarlinkError::Internal { reason: format!("invalid button action: {action}") });
            }
        };
        let node = self.node.clone();
        self.run(
            async move { Ok(node.remote_input(id, core::RemoteInput::Button { button, action }).await?) },
        )
        .await
    }

    /// Types Unicode text on a paired PC.
    pub async fn remote_text(&self, id: String, text: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_input(id, core::RemoteInput::Text { text }).await?) }).await
    }

    /// Presses a named key or shortcut (`key`) with optional modifiers
    /// (`"ctrl"`, `"alt"`, `"shift"`, `"win"`) on a paired PC.
    pub async fn remote_key(&self, id: String, key: String, mods: Vec<String>) -> Result<()> {
        let id = parse_id(&id)?;
        let mut parsed_mods = Vec::with_capacity(mods.len());
        for m in mods {
            let km = match m.as_str() {
                "ctrl" => core::KeyMod::Ctrl,
                "alt" => core::KeyMod::Alt,
                "shift" => core::KeyMod::Shift,
                "win" => core::KeyMod::Win,
                _ => return Err(NectarlinkError::Internal { reason: format!("invalid key modifier: {m}") }),
            };
            parsed_mods.push(km);
        }
        let node = self.node.clone();
        self.run(async move {
            Ok(node.remote_input(id, core::RemoteInput::Key { key, mods: parsed_mods }).await?)
        })
        .await
    }

    /// Sends a touchpad gesture to a paired PC that offers `input.gestures`:
    /// `"search"`, `"notifications"`, `"task_view"`, `"show_desktop"`,
    /// `"switcher_next"`, `"switcher_previous"`, `"switcher_done"`,
    /// `"desktop_next"`, `"desktop_previous"`, `"zoom_in"` or `"zoom_out"`.
    pub async fn remote_gesture(&self, id: String, gesture: String) -> Result<()> {
        let id = parse_id(&id)?;
        use core::TouchGesture as G;
        let gesture = match gesture.as_str() {
            "search" => G::Search,
            "notifications" => G::Notifications,
            "task_view" => G::TaskView,
            "show_desktop" => G::ShowDesktop,
            "switcher_next" => G::SwitcherNext,
            "switcher_previous" => G::SwitcherPrevious,
            "switcher_done" => G::SwitcherDone,
            "desktop_next" => G::DesktopNext,
            "desktop_previous" => G::DesktopPrevious,
            "zoom_in" => G::ZoomIn,
            "zoom_out" => G::ZoomOut,
            _ => return Err(NectarlinkError::Internal { reason: format!("invalid gesture: {gesture}") }),
        };
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_input(id, core::RemoteInput::Gesture { gesture }).await?) })
            .await
    }

    /// Steps the screen magnifier of a paired PC that offers
    /// `input.magnifier`: `"in"`, `"out"` or `"off"`. `Unsupported` when that
    /// PC can't zoom right now (a Mac with its zoom shortcuts off).
    pub async fn remote_magnify(&self, id: String, action: String) -> Result<()> {
        let id = parse_id(&id)?;
        let action = match action.as_str() {
            "in" => core::MagnifyAction::In,
            "out" => core::MagnifyAction::Out,
            "off" => core::MagnifyAction::Off,
            _ => {
                return Err(NectarlinkError::Internal {
                    reason: format!("invalid magnifier step: {action}"),
                });
            }
        };
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_input(id, core::RemoteInput::Magnify { action }).await?) }).await
    }

    /// Sends a presentation slide command (`"next"`, `"previous"`, `"start"`,
    /// `"stop"` or `"black"`) to a paired PC.
    pub async fn remote_slide(&self, id: String, action: String) -> Result<()> {
        let id = parse_id(&id)?;
        let action = match action.as_str() {
            "next" => core::SlideAction::Next,
            "previous" | "prev" => core::SlideAction::Previous,
            "start" => core::SlideAction::Start,
            "stop" => core::SlideAction::Stop,
            "black" => core::SlideAction::Black,
            _ => return Err(NectarlinkError::Internal { reason: format!("invalid slide action: {action}") }),
        };
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_input(id, core::RemoteInput::Slide { action }).await?) }).await
    }

    /// Moves or hides the laser pointer overlay on a paired PC (`x`, `y` in
    /// `0.0..=1.0`).
    pub async fn remote_laser(&self, id: String, on: bool, x: f32, y: f32) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_laser(id, on, x, y).await?) }).await
    }

    /// Sends the phone's game controller as it is now to a paired PC
    /// (`input.gamepad`). With `reliable`, it goes on the control stream and
    /// answers whether the PC could plug a controller in
    /// (`NectarlinkError::Unsupported` when its driver is missing); otherwise
    /// in a QUIC datagram, repeated by the caller while the controller is open.
    /// `buttons` uses the XInput bits; sticks run -32768 to 32767, `y` up.
    #[allow(clippy::too_many_arguments)]
    pub async fn remote_pad(
        &self,
        id: String,
        buttons: u16,
        lt: u8,
        rt: u8,
        lx: i16,
        ly: i16,
        rx: i16,
        ry: i16,
        reliable: bool,
    ) -> Result<()> {
        let id = parse_id(&id)?;
        let pad = core::PadState { buttons, lt, rt, lx, ly, rx, ry };
        let node = self.node.clone();
        self.run(async move {
            if reliable {
                Ok(node.remote_input(id, core::RemoteInput::Pad { pad }).await?)
            } else {
                Ok(node.remote_pad(id, pad).await?)
            }
        })
        .await
    }

    /// Unplugs this phone's game controller on a paired PC.
    pub async fn remote_pad_off(&self, id: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.remote_input(id, core::RemoteInput::PadOff).await?) }).await
    }

    // ---- Deck (macro pad) ----

    /// The latest Deck layout reported by a connected PC, if any.
    pub fn deck_layout(&self, id: String) -> Result<Option<DeckLayout>> {
        let id = parse_id(&id)?;
        Ok(self.node.deck_layout(id).map(Into::into))
    }

    /// The latest live Deck state reported by a connected PC, if any.
    pub fn deck_state(&self, id: String) -> Result<Option<DeckState>> {
        let id = parse_id(&id)?;
        Ok(self.node.deck_state(id).map(Into::into))
    }

    /// The picture `image` on a tile of paired PC `id`'s Deck, a PNG, once
    /// this phone has fetched it (a `DeckLayout` event follows when it has).
    pub fn deck_image(&self, id: String, image: String) -> Result<Option<Vec<u8>>> {
        Ok(self.node.deck_image(parse_id(&id)?, &image))
    }

    /// Asks a paired PC to run the action bound to `tile` (`deck.press`).
    pub async fn deck_press(&self, id: String, tile: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.deck_press(id, tile).await?) }).await
    }

    /// Asks a paired PC to set its master volume (`0..=100`) and/or mute state (`pc.audio.set`).
    pub async fn set_pc_audio(&self, id: String, volume: Option<u8>, muted: Option<bool>) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.set_pc_audio(id, volume, muted).await?) }).await
    }

    /// The same for this phone's volume buttons (#643): the PC may press its
    /// own volume keys, so its volume pop-up shows.
    pub async fn set_pc_audio_by_keys(
        &self,
        id: String,
        volume: Option<u8>,
        muted: Option<bool>,
    ) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.set_pc_audio_by_keys(id, volume, muted).await?) }).await
    }

    /// Asks a paired PC to turn its Wi-Fi and/or Bluetooth on or off
    /// (`pc.radio.set`, #636).
    pub async fn set_pc_radio(&self, id: String, wifi: Option<bool>, bluetooth: Option<bool>) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.set_pc_radio(id, wifi, bluetooth).await?) }).await
    }

    /// Asks a paired PC to make one of its audio outputs (by its `id` in
    /// `DeckState.output_devices`) the default (`pc.audio.set { output }`).
    pub async fn set_pc_audio_output(&self, id: String, output: String) -> Result<()> {
        let id = parse_id(&id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.set_pc_audio_output(id, output).await?) }).await
    }

    /// Asks a connected paired peer on the target LAN to broadcast a Wake-on-LAN
    /// magic packet for `mac` (`wake.relay`).
    pub fn wake_via_relay(&self, relay_peer: String, mac: String, broadcast: Option<String>) -> Result<()> {
        let peer_id = parse_id(&relay_peer)?;
        let mac_bytes = core::parse_mac(&mac)
            .ok_or_else(|| NectarlinkError::Internal { reason: "invalid MAC address".into() })?;
        let bcast = match broadcast.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => Some(s.parse::<std::net::Ipv4Addr>().map_err(|_| NectarlinkError::Internal {
                reason: "invalid broadcast IPv4 address".into(),
            })?),
            None => None,
        };
        let node = self.node.clone();
        self.block_on_rt(async move { Ok(node.wake_via_relay(&peer_id, mac_bytes, bcast).await?) })
    }
}

#[uniffi::export]
impl NectarlinkNode {
    /// This phone's photo library changed: PCs that show it catch up.
    pub async fn photos_changed(&self) {
        let node = self.node.clone();
        self.run(async move { node.photos_changed().await }).await;
    }

    /// A folder on this phone changed (`""` for root): PCs that have it open
    /// in File Explorer refresh it (`storage.changed`, debounced).
    pub async fn storage_changed(&self, path: String) {
        let node = self.node.clone();
        self.run(async move { node.storage_changed(path).await }).await;
    }

    /// Directory paths currently watched by any connected PC (most recently
    /// listed folders).
    pub fn storage_open_folders(&self) -> Vec<String> {
        self.node.storage_open_folders()
    }

    /// A photo or screenshot just appeared on this phone: tells the PCs
    /// that show photos (and are allowed them).
    pub async fn photo_taken(&self, photo: Photo) -> Result<()> {
        let node = self.node.clone();
        let photo = core::Photo {
            id: photo.id,
            name: photo.name,
            size: photo.size,
            taken: photo.taken,
            screenshot: photo.screenshot,
            thumb: photo.thumb,
        };
        self.run(async move { Ok(node.photo_taken(photo).await?) }).await
    }

    /// Play on phone: reads up to `length` bytes (at most 4 MiB) from
    /// `offset` of the video file the PC `peer` offered. Blocks; call off the
    /// main thread (a player's data source does).
    pub fn watch_file_read(
        &self,
        peer: String,
        offset: u64,
        length: u64,
    ) -> Result<WatchFileChunk, NectarlinkError> {
        let peer_id = parse_id(&peer)?;
        let node = self.node.clone();
        let (size, data) =
            self.block_on_rt(async move { node.watch_file_read(peer_id, offset, length).await })?;
        Ok(WatchFileChunk { size, data })
    }

    /// Lists entries in a directory on a connected paired device (`storage.list`).
    /// `Denied` from a PC: it doesn't share its folders.
    pub fn list_remote_storage(
        &self,
        peer: String,
        path: String,
    ) -> Result<Vec<RemoteStorageEntry>, NectarlinkError> {
        let peer_id = parse_id(&peer)?;
        let node = self.node.clone();
        let req_path = path.clone();
        let entries = self.block_on_rt(async move { node.list_storage(&peer_id, &req_path).await })?;
        let prefix = path.trim_matches('/');
        Ok(entries
            .into_iter()
            .map(|e| RemoteStorageEntry {
                path: if prefix.is_empty() { e.name.clone() } else { format!("{prefix}/{}", e.name) },
                name: e.name,
                kind: if e.is_dir { "dir".into() } else { "file".into() },
                size: e.size,
                modified: e.modified,
            })
            .collect())
    }

    /// Downloads a remote file from a connected paired device (`storage.read`) in
    /// 128 KiB chunks into `local_dest`.
    pub fn download_remote_storage(&self, peer: String, remote_path: String, local_dest: String) -> bool {
        let Ok(peer_id) = parse_id(&peer) else {
            return false;
        };
        let node = self.node.clone();
        self.block_on_rt(async move {
            use tokio::io::AsyncWriteExt;
            // tokio's file I/O keeps the runtime's two worker threads free.
            if let Some(parent) = std::path::Path::new(&local_dest).parent()
                && !parent.as_os_str().is_empty()
            {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            let Ok(mut f) = tokio::fs::File::create(&local_dest).await else {
                return false;
            };
            let mut offset = 0u64;
            let chunk_len = 128 * 1024u64;
            // Complete only once every byte the peer says the file has is
            // here: a read that comes back short or empty before then (the
            // file shrank, the peer stopped) is a failed download, not a
            // smaller file.
            let complete = loop {
                let Ok((meta, chunk)) =
                    node.storage_read(peer_id, remote_path.clone(), offset, Some(chunk_len)).await
                else {
                    break false;
                };
                if meta.size == 0 {
                    break true;
                }
                if chunk.is_empty() || f.write_all(&chunk).await.is_err() {
                    break false;
                }
                offset += chunk.len() as u64;
                if offset >= meta.size {
                    break true;
                }
            };
            if complete && f.flush().await.is_ok() {
                return true;
            }
            drop(f);
            let _ = tokio::fs::remove_file(&local_dest).await;
            false
        })
    }
}
