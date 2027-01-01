// SPDX-License-Identifier: MPL-2.0

use super::*;

/// How long the database is left to others between two steps of [`seal_chats`].
const BETWEEN_SEALS: std::time::Duration = std::time::Duration::from_millis(20);

/// Seals the chats earlier versions kept in plain text, a little at a time. Nothing waits
/// for it: both kinds are read meanwhile, and what's left is the next start's.
fn seal_chats(shared: std::sync::Weak<Shared>) {
    crate::threads::spawn("seal-chats", move || {
        let mut steps = 0u32;
        while let Some(shared) = shared.upgrade().filter(|shared| !shared.cancel.is_cancelled()) {
            match shared.store.seal_chats_step() {
                Ok(true) => steps += 1,
                Ok(false) => {
                    if steps > 0 {
                        tracing::info!(steps, "sealed the chats kept in plain text");
                    }
                    return;
                }
                Err(e) => {
                    tracing::warn!(error = %e, "can't seal the chats yet; the next start tries again");
                    return;
                }
            }
            drop(shared);
            std::thread::sleep(BETWEEN_SEALS);
        }
    });
}

/// Deletes what the user wants gone at each start. One part that can't be deleted doesn't
/// keep the others. Whether all of it went; what's left goes at the next start.
fn start_empty(
    what: crate::StartEmpty,
    store: &Store,
    clips: &crate::clipboard_history::ClipboardHistoryStore,
) -> bool {
    let mut all = true;
    if what.clipboard {
        match clips.start_empty() {
            // The Timeline would show them as clips that aren't there any more.
            Ok(removed) => {
                for id in removed {
                    let _ = store.delete_timeline_by_ref(&id);
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "can't start with an empty clipboard history");
                all = false;
            }
        }
    }
    if let Err(e) = store.start_empty(what) {
        tracing::warn!(error = %e, "can't start with an empty history");
        all = false;
    }
    tracing::info!(?what, all, "started empty, as chosen");
    all
}

impl Node {
    /// Loads or creates the device identity and trust store, starts
    /// networking, and begins reconnecting to paired devices.
    pub async fn start(config: NodeConfig, platform: Arc<dyn Platform>) -> Result<Node> {
        std::fs::create_dir_all(&config.data_dir)?;
        crate::store::keep_private(&config.data_dir);
        let protector = config.key_protector.clone().unwrap_or_else(identity::default_protector);
        let new_key = !identity::has_device_key(&config.data_dir);
        let secret = identity::load_or_create(&config.data_dir, protector.as_ref())?;
        if new_key {
            // Before anything that can fail: the next start has a key already.
            crate::clipboard_history::set_aside_unreadable(&config.data_dir, protector.clone());
        }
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
        let data_key = Arc::new(crate::data_key::DataKey::new(
            &config.data_dir,
            crate::store::QUEUE_KEY_FILE,
            protector.clone(),
        ));
        if let Err(e) = store.seal_queue_with(data_key) {
            tracing::warn!(error = %e, "can't seal the send queue");
        }
        let key = blake3::derive_key("nectarlink deleted chat messages v1", &secret.to_bytes());
        if let Err(e) = store.key_deleted_chats(key) {
            tracing::warn!(error = %e, "can't clear the text of deleted chat messages");
        }
        let _ = store.reset_interrupted_sending();
        let dropped_unheard = store.expire_queue_items(crate::now_unix_ms()).unwrap_or_default();
        let paused_unheard = store.paused_sends().unwrap_or_default();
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
        let start_empty_failed =
            config.start_empty.any() && !start_empty(config.start_empty, &store, &clipboard_history);
        let localsend =
            crate::localsend::LocalSendState::open(&config.data_dir, protector, config.localsend_port)?;
        #[cfg(feature = "test-support")]
        let localsend =
            if config.localsend_ephemeral_port { localsend.with_ephemeral_port() } else { localsend };
        #[cfg(feature = "test-support")]
        let localsend = if config.localsend_multicast { localsend } else { localsend.without_multicast() };

        // Read once here, off the runtime's threads: later callers are given the last
        // reading while the next is under way.
        let local_nets = Arc::<crate::usb_net::LocalNetworks>::default();
        let networks = local_nets.settled().await.ips.clone();
        // A stable port lets paired devices reconnect to the addresses they
        // remember even where local discovery is blocked (guest Wi-Fi, some
        // routers and VPNs). Reuse the last one; take any free port if it's
        // gone, and remember that instead.
        let saved = if config.port == 0 { Ports::load(&config.data_dir) } else { None };
        let first = if config.port == 0 && saved.is_none() {
            config.first_port.map(|port| Ports { v4: port, v6: Some(port) })
        } else {
            None
        };
        let wanted = if config.port != 0 {
            Some(Ports { v4: config.port, v6: Some(config.port) })
        } else {
            saved.or(first)
        };
        #[cfg(feature = "test-support")]
        let pin_first_path =
            config.pin_first_path.then(|| Arc::new(std::sync::atomic::AtomicBool::new(true)));
        let path_choice = crate::path_choice::PathChoice::new(config.usb_only, local_nets.clone());
        let bind = |ports| {
            bind_endpoint(
                &config,
                secret.clone(),
                ports,
                relay_map.clone(),
                proxy,
                &path_choice,
                #[cfg(feature = "test-support")]
                pin_first_path.clone(),
            )
        };
        // Right after a restart the previous process may still be letting go
        // of the ports, so try them for a moment before taking others.
        let mut bound = bind(wanted).await;
        for _ in 0..PORT_RETRIES {
            if bound.is_ok() || wanted.is_none() || first.is_some() {
                break;
            }
            tokio::time::sleep(PORT_RETRY_DELAY).await;
            bound = bind(wanted).await;
        }
        if let (Err(_), Some(first)) = (&bound, first) {
            // Without IPv6 here, the port can still be had for the rest.
            bound = bind(Some(Ports { v6: None, ..first })).await;
        }
        let endpoint = match bound {
            Ok(endpoint) => endpoint,
            Err(e) if config.port == 0 && wanted.is_some() => {
                tracing::info!(error = %e, "wanted ports unavailable; using others");
                bind(None).await?
            }
            Err(e) => return Err(e),
        };
        if config.port == 0
            && let Some(mut bound) = Ports::of(&endpoint.bound_sockets())
        {
            // A start without mobile data doesn't bind IPv6: its port is for the next one.
            bound.v6 = bound.v6.or(saved.and_then(|s| s.v6));
            if Some(bound) != saved {
                bound.save(&config.data_dir);
            }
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
                account: config.account.as_deref().and_then(crate::identity::Account::new),
                computer: config.computer.as_deref().and_then(crate::identity::Computer::new),
                power: config.power,
                extra_capabilities: config.capabilities.clone(),
                battery: None,
                adb: cfg!(feature = "adb") && config.adb_server.is_some(),
                bluetooth_link: false,
            }),
            pairing: PairingState::new(config.pair_other_devices_only),
            cancel: CancellationToken::new(),
            events,
            latest: Mutex::default(),
            sessions: Mutex::new(HashMap::new()),
            registering: Mutex::new(()),
            links: Mutex::new(HashMap::new()),
            supervisors: Mutex::new(HashMap::new()),
            discovered: Mutex::new(HashMap::new()),
            lan_seen: path_choice.hotspots.lan_seen.clone(),
            lan_heard: Mutex::new(HashMap::new()),
            mdns_retried: Mutex::new(std::collections::HashSet::new()),
            networks_seen: Mutex::new(Some(networks)),
            paired_localsend: Mutex::new(HashMap::new()),
            update_hints: Mutex::new(HashMap::new()),
            lan_discovery: Mutex::new(None),
            discovery_fast: std::sync::atomic::AtomicBool::new(false),
            pairing_transport: transport_config(&config.transport, KEEP_ALIVE_INTERVAL, IDLE_TIMEOUT_SHORT),
            screen_interactive: std::sync::atomic::AtomicBool::new(true),
            disconnect_waits: Mutex::default(),
            mdns_switch: Mutex::new(None),
            lan_wanted: std::sync::atomic::AtomicBool::new(false),
            lan_retrying: std::sync::atomic::AtomicBool::new(false),
            incoming_turns: Mutex::new(HashMap::new()),
            dial_failures: Mutex::new(HashMap::new()),
            declined_by_peer: Mutex::new(std::collections::HashSet::new()),
            removed_by_peer: Mutex::new(HashMap::new()),
            handshakes: Mutex::new(HashMap::new()),
            matrices: Mutex::new(HashMap::new()),
            peer_allows: Mutex::new(HashMap::new()),
            bridges: Default::default(),
            iphone_texts: Default::default(),
            doorbell: Default::default(),
            away_mode: std::sync::atomic::AtomicBool::new(config.away_mode),
            usb_only: path_choice.usb_only,
            bluetooth_only: path_choice.bluetooth_only,
            hotspots: path_choice.hotspots,
            local_network: std::sync::atomic::AtomicBool::new(true),
            mdns_addresses: Arc::default(),
            local_nets,
            router_peers: Mutex::new(HashMap::new()),
            relay_settings: Mutex::new(relay_settings),
            relay_map,
            relay_scope: Arc::new(Notify::new()),
            #[cfg(target_os = "linux")]
            relay_connector,
            memory,
            pkarr: Mutex::new(None),
            notifications: Feed::default(),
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
            mirror_runs: Mutex::default(),
            outgoing_mirror_sessions: Mutex::new(HashMap::new()),
            mirror_sends: Mutex::new(HashMap::new()),
            pc_mirror_sessions: Mutex::new(std::collections::HashSet::new()),
            pc_monitors: Arc::default(),
            pc_control_sessions: Mutex::new(std::collections::HashSet::new()),
            pc_views: Mutex::new(HashMap::new()),
            phone_screens: Default::default(),
            pc_camera_sessions: Mutex::new(std::collections::HashSet::new()),
            pc_camera_views: Mutex::new(std::collections::HashSet::new()),
            pointer_guest: Default::default(),
            watch_offers: Mutex::new(HashMap::new()),
            webcam_stops: Mutex::new(HashMap::new()),
            mic_stops: Mutex::new(HashMap::new()),
            diag_asks: crate::diag_ask::State::default(),
            call_audio_stops: Mutex::new(HashMap::new()),
            call_audio_lost: Mutex::new(None),
            call_audio_app: Default::default(),
            call_audio_carried: Mutex::new(HashMap::new()),
            call_audio_tests: Mutex::new(HashMap::new()),
            link_tests: Mutex::new(std::collections::HashSet::new()),
            remote: Mutex::new(Default::default()),
            message_memory: Default::default(),
            pens: Mutex::new(Default::default()),
            secure_desktop: crate::secure_desktop::State::default(),
            unlock_requests: Mutex::new(crate::unlock::Requests::new()),
            unlock_prompts: Mutex::new(HashMap::new()),
            linux_unlock_activity: crate::linux_unlock::Activity::default(),
            wifi_offers: Mutex::new(Default::default()),
            storage: Mutex::new(Default::default()),
            clipboard_history,
            start_empty_failed: std::sync::atomic::AtomicBool::new(start_empty_failed),
            last_clip_suggestion: Mutex::new(None),
            exchanged_pictures: Default::default(),
            outgoing_clips: Default::default(),
            incoming_clips: Default::default(),
            private_clip_lifetime: config.private_clip_lifetime,
            localsend,
            usb_listener_port: std::sync::atomic::AtomicU16::new(0),
            usb_bridge_ports: path_choice.tunnels,
            usb_pending: Mutex::new(HashMap::new()),
            usb_peers: Arc::new(Mutex::new(HashMap::new())),
            bt_bridge_ports: path_choice.bluetooth,
            usb_ended_ports: path_choice.ended,
            cable_only_there: path_choice.cable_only_there,
            go_along: path_choice.go_along,
            bt_listener_port: std::sync::atomic::AtomicU16::new(0),
            usb_serials: Mutex::new(HashMap::new()),
            #[cfg(feature = "adb")]
            adb_server: config.adb_server,
            wireless_adb_serials: Mutex::new(HashMap::new()),
            usb_helpers: Mutex::new(HashMap::new()),
            usb_inbound: Mutex::new(std::collections::HashSet::new()),
            usb_manual_pair: Mutex::new(std::collections::HashSet::new()),
            usb_nonces: crate::usb::UsbNonces::default(),
            usb_adb_ports: Mutex::new(std::collections::HashSet::new()),
            usb_poke: Arc::new(tokio::sync::watch::Sender::new(0)),
            #[cfg(feature = "adb")]
            usb_forwards: Mutex::default(),
            usb_probe_ports: Mutex::default(),
            ignored_greetings: tokio::sync::watch::Sender::new(0),
            queue_notify: Arc::new(Notify::new()),
            offline_clipboard_expiry_ms: std::sync::atomic::AtomicI64::new(
                crate::OfflineClipboardExpiry::DEFAULT_MS,
            ),
            clipboard_expiry: Arc::new(Notify::new()),
            queue_active_peers: Mutex::new(std::collections::HashSet::new()),
            queue_aside: Mutex::default(),
            queue_going_on: Mutex::default(),
            chat_senders: Mutex::new(HashMap::new()),
            chat_keeping: Mutex::new(()),
            queue_coordinator_ticks: std::sync::atomic::AtomicUsize::new(0),
            open_sources: Default::default(),
            data_dir: config.data_dir.clone(),
            downloads_dir: std::sync::RwLock::new(
                config.downloads_dir.clone().unwrap_or_else(|| config.data_dir.join("received")),
            ),
            copied_on_from: config.copied_on_from.clone(),
            picked_dirs: Mutex::new(
                config.downloads_dir.iter().filter(|_| config.downloads_dir_picked).cloned().collect(),
            ),
            incoming_targets: Mutex::new(HashMap::new()),
            pending_photo_fetches: Mutex::new(HashMap::new()),
            photo_reads: Default::default(),
            pending_photo_notify: Arc::new(Notify::new()),
            remembered_staging_roots: Mutex::new(load_remembered_staging_roots(&config.data_dir)),
            unresponsive_staging_roots: Mutex::new(HashMap::new()),
            staging_roots_io_lock: Mutex::new(()),
            prior_downloads_dirs: Mutex::new(Vec::new()),
            transfers: Mutex::new(HashMap::new()),
            cancelled_transfers: Mutex::new(cancelled_transfers),
            begun_anew: Mutex::default(),
            runtime: tokio::runtime::Handle::current(),
            away_switch: tokio::sync::Mutex::new(()),
            sleep: Default::default(),
            send_helpers: Default::default(),
            visits: Default::default(),
            dropped_unheard: Mutex::new(dropped_unheard),
            paused_unheard: Mutex::new(paused_unheard),
            #[cfg(feature = "test-support")]
            pin_first_path,
            #[cfg(feature = "test-support")]
            holds: Default::default(),
            #[cfg(feature = "test-support")]
            session_ends: Default::default(),
        });

        shared.sleep.keep_sockets(&endpoint);
        shared.load_send_helpers()?;
        // Before anything is dialed or accepted.
        shared.load_bluetooth_only();
        if config.asleep {
            shared.sleep.start_asleep();
        }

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
        let saves = cfg!(target_os = "android").then(|| shared.downloads_dir());
        let dest_clean = tokio::task::spawn_blocking(move || {
            transfer::clean_incoming(&dest_for_clean);
            if let Some(saves) = saves {
                crate::storage::clear_save_parts(&saves);
            }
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
        if shared.localsend.enabled() && !config.usb_only && !config.asleep {
            shared.localsend.start(&shared);
        }

        let router = Router::builder(endpoint)
            .accept(ALPN_SESSION, SessionProtocol(Arc::downgrade(&shared)))
            .accept(ALPN_PAIR, PairProtocol(Arc::downgrade(&shared)))
            .accept(nectarlink_protocol::ALPN_SEND, crate::send_helper::SendProtocol(Arc::downgrade(&shared)))
            .accept(nectarlink_protocol::ALPN_VISIT, visit::VisitProtocol(Arc::downgrade(&shared)))
            .incoming_filter(incoming_filter(
                Arc::downgrade(&shared),
                #[cfg(feature = "test-support")]
                config.slow_to_ignore,
            ))
            .spawn();

        if let Some(preferred_port) = config.usb_port {
            crate::usb::start_phone_listener(&shared, preferred_port);
        }
        #[cfg(feature = "adb")]
        if let Some(adb_addr) = config.adb_server {
            crate::usb::start_adb_watcher(&shared, adb_addr);
        }

        for peer in shared.store.list_peers()? {
            // remember_addrs keeps only LAN addresses while away mode is off.
            // The stored list keeps the rest, for when it's turned on again.
            shared.remember_addrs(&peer.id, &peer.last_addrs);
            // Only this device just came up, so it dials without waiting for the other.
            shared.start_supervisor_after(peer.id, true);
        }
        run_queue_coordinator(Arc::downgrade(&shared), shared.cancel.child_token());
        run_clipboard_expiry(
            Arc::downgrade(&shared),
            shared.clipboard_expiry.clone(),
            shared.cancel.child_token(),
        );
        watch_relay_scope(&shared);
        watch_long_sleeps(&shared);
        seal_chats(Arc::downgrade(&shared));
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
        lock(&self.shared.picked_dirs).remove(&dir);
        self.change_downloads_dir(dir);
    }

    /// [`Node::set_downloads_dir`] with a folder the user picked, which is never made
    /// when it's gone ([`NodeConfig::downloads_dir_picked`]).
    pub fn set_picked_downloads_dir(&self, dir: std::path::PathBuf) {
        lock(&self.shared.picked_dirs).insert(dir.clone());
        self.change_downloads_dir(dir);
    }

    fn change_downloads_dir(&self, dir: std::path::PathBuf) {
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

    /// Names this device's own IPv4 addresses on the hotspot and tethering links it shares
    /// (Android), none without one: a device on them is reached there rather than over its
    /// address on the internet (#1919). Call [`Node::network_changed`] after.
    pub fn set_hotspot_addresses(&self, addresses: impl IntoIterator<Item = std::net::Ipv4Addr>) {
        self.shared.hotspots.set_own(addresses.into_iter().collect());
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
            self.shared.close_disallowed(AWAY_OFF, "away mode was turned off");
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
        for session in self.shared.live_sessions() {
            session.settle_ways(&self.shared);
        }
        if enabled {
            self.shared.close_disallowed(USB_ONLY, "USB only was turned on");
            self.shared.recheck_send_helpers();
            self.shared.recheck_visits();
            // A LAN-only server and announcer, which the cable doesn't need.
            self.shared.localsend.stop(&self.shared);
        } else if self.shared.localsend.enabled() {
            self.shared.localsend.start(&self.shared);
        }
        let shared = self.shared.clone();
        self.shared.runtime.spawn(async move {
            // First: the cable may be pulled any moment.
            for session in shared.live_sessions() {
                shared.send_allows(&session).await;
            }
            apply_internet_services(&shared).await;
            if let Ok(peers) = shared.store.list_peers() {
                for peer in peers {
                    shared.remember_addrs(&peer.id, &peer.last_addrs);
                }
            }
            shared.refresh_all_capabilities();
            shared.say_all_bluetooth_only_changed();
            shared.nudge_reconnect();
        });
    }

    /// Stops all sessions and networking. Connected devices are told: that this one quit,
    /// or, for a device that sleeps, that it's asleep ([`Node::suspend`]).
    pub async fn shutdown(&self) {
        self.shared.say_asleep_before_stopping().await;
        self.shared.cancel.cancel();
        // No new sessions from here on: a handshake started before is closed, and
        // later ones are refused (`Shared::begin_handshake`, `register_session`).
        // The router still accepts until it shuts down below, and a device that
        // saw its session close dials again at once when something woke it.
        self.shared.close_all_handshakes();
        self.stop_ringing().await;
        crate::elevated_usb::stop_all(&self.shared);
        self.shared.localsend.stop(&self.shared);
        #[cfg(feature = "adb")]
        crate::usb::remove_forwards(&self.shared).await;
        let sessions: Vec<_> = lock(&self.shared.sessions).drain().map(|(_, s)| s).collect();
        for session in sessions {
            session.close(CLOSE_NORMAL, self.shared.stopping_reason());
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
        let events = self.shared.events.subscribe();
        self.shared.tell_unheard_drops();
        self.shared.tell_unheard_pauses();
        events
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
    /// isn't a device ID or `nonce` isn't one (32 hex digits). The code of a proof this
    /// phone asked `pc` for ([`Node::has_adb_access`]) comes back the same way.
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

    /// Phone: all it answers a PC's probe through adb with: [`Node::allow_usb_pairing`]'s
    /// device ID, and this phone's signature on that PC's ID and `nonce`, which shows the PC
    /// that the answer is this phone's own. Call it only where that may be called.
    pub fn answer_adb_probe(&self, pc: &str, nonce: &str) -> Option<crate::AdbProbeAnswer> {
        let phone = self.allow_usb_pairing(pc, nonce)?;
        let pc: DeviceId = pc.parse().ok()?;
        let signature = crate::usb::sign_probe(&self.shared.secret, &pc, nonce)?;
        Some(crate::AdbProbeAnswer { phone, signature })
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

    /// Says whether the app keeps a Bluetooth link up with paired devices now: its setting is
    /// on and this device's Bluetooth can be used. Other devices are told, and only then can
    /// one be reached over nothing else ([`Node::set_bluetooth_only`]).
    pub async fn set_bluetooth_link(&self, on: bool) {
        {
            let mut local = self.shared.local.write().unwrap_or_else(|e| e.into_inner());
            if local.bluetooth_link == on {
                return;
            }
            local.bluetooth_link = on;
        }
        for session in self.shared.live_sessions() {
            self.shared.send_capabilities(&session, None).await;
        }
        self.shared.say_all_bluetooth_only_changed();
    }

    /// Whether a device is only reached over Bluetooth ([`Node::set_bluetooth_only`]): the
    /// link is kept up for it, whatever the app's own setting says.
    pub fn any_bluetooth_only(&self) -> bool {
        self.shared.bluetooth_only.any()
    }

    /// PC: the paired phones a Bluetooth link would help now, with their
    /// names: offline, reconnecting on, and not on a cable.
    pub fn bluetooth_wanted(&self) -> Vec<(DeviceId, String)> {
        crate::bluetooth::wanted(&self.shared)
    }
}

/// Leaves a connection alone that [`Shared::waits_for_the_cable`].
fn incoming_filter(
    shared: Weak<Shared>,
    #[cfg(feature = "test-support")] slow_to_ignore: Duration,
) -> iroh::protocol::IncomingFilter {
    use iroh::{endpoint::IncomingAddr, protocol::IncomingFilterOutcome};
    Arc::new(move |incoming| {
        let addr = match incoming.remote_addr() {
            IncomingAddr::Ip(addr) => Some(addr),
            _ => None,
        };
        match shared.upgrade() {
            Some(shared) if shared.waits_for_the_cable(addr) => {
                #[cfg(feature = "test-support")]
                std::thread::sleep(slow_to_ignore);
                shared.ignored_greetings.send_modify(|n| *n = n.wrapping_add(1));
                IncomingFilterOutcome::Ignore
            }
            _ => IncomingFilterOutcome::Accept,
        }
    })
}
