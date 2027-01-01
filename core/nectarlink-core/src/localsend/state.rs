// SPDX-License-Identifier: MPL-2.0

use super::*;

#[derive(Debug, Clone)]
pub(super) struct IncomingFileSpec {
    pub(super) file_id: String,
    pub(super) token: String,
    pub(super) safe_name: String,
    pub(super) folder: Option<String>,
    pub(super) size: u64,
    /// The sender's SHA-256 of the file, when it gave a well-formed one.
    pub(super) sha256: Option<String>,
    pub(super) part_path: PathBuf,
    pub(super) uploaded: bool,
    /// An upload of this file is under way (a second one is refused).
    pub(super) uploading: bool,
    /// Its last upload broke off, or didn't check out.
    pub(super) failed: bool,
}

pub(super) struct UploadSession {
    pub(super) transfer: Transfer,
    pub(super) peer_name: String,
    pub(super) staging_dir: PathBuf,
    /// Where the session's files are saved, as it was when the session began.
    pub(super) downloads_dir: PathBuf,
    pub(super) files: Vec<IncomingFileSpec>,
    pub(super) folder_roots: HashMap<String, PathBuf>,
    pub(super) saved_items: Vec<PathBuf>,
    pub(super) cancel: CancellationToken,
    pub(super) last_progress: Instant,
    /// The last upload request or progress, for expiring idle sessions.
    pub(super) last_activity: Instant,
    /// How the first file that failed did: what the session ends as.
    pub(super) failure: Option<TransferState>,
    /// The sender's address; only it may upload to or cancel the session.
    pub(super) peer_ip: std::net::IpAddr,
}

pub(super) enum UploadLookup {
    NotFound,
    Forbidden,
    Found(usize, PathBuf, u64, Option<String>, CancellationToken, String),
}

/// Compares two upload tokens in time that doesn't depend on where they differ.
pub(super) fn tokens_match(expected: &str, given: &str) -> bool {
    let (a, b) = (expected.as_bytes(), given.as_bytes());
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    diff == 0
}

impl UploadSession {
    pub(super) fn is_from_sender(&self, ip: IpAddr) -> bool {
        self.peer_ip == ip.to_canonical()
    }

    /// Marks a file whose upload failed after `received` bytes. Whether that was the last
    /// one the session waited for.
    pub(super) fn file_failed(&mut self, index: usize, received: u64, state: TransferState) -> bool {
        self.files[index].uploading = false;
        self.files[index].failed = true;
        self.transfer.done = self.transfer.done.saturating_sub(received);
        self.last_activity = Instant::now();
        self.failure.get_or_insert(state);
        self.settled_failure().is_some()
    }

    /// What the session ends as once every file arrived or failed, if any failed.
    pub(super) fn settled_failure(&self) -> Option<TransferState> {
        let settled = self.files.iter().all(|f| f.uploaded || f.failed);
        self.failure.clone().filter(|_| settled && self.files.iter().any(|f| f.failed))
    }

    pub(super) fn claim_upload(&mut self, sender_ip: IpAddr, file_id: &str, token: &str) -> UploadLookup {
        if !self.is_from_sender(sender_ip) {
            return UploadLookup::Forbidden;
        }
        let cancel = self.cancel.clone();
        let transfer_id = self.transfer.id.clone();
        match self.files.iter_mut().enumerate().find(|(_, f)| f.file_id == file_id) {
            None => UploadLookup::NotFound,
            // Two uploads of one file at once would write the same part file.
            Some((_, spec)) if !tokens_match(&spec.token, token) || spec.uploaded || spec.uploading => {
                UploadLookup::Forbidden
            }
            Some((idx, spec)) => {
                self.last_activity = Instant::now();
                spec.uploading = true;
                spec.failed = false;
                UploadLookup::Found(
                    idx,
                    spec.part_path.clone(),
                    spec.size,
                    spec.sha256.clone(),
                    cancel,
                    transfer_id,
                )
            }
        }
    }
}

/// A listed peer, and when it was last heard from.
#[derive(Debug, Clone)]
pub(super) struct KnownPeer {
    pub(super) peer: LocalSendPeer,
    pub(super) seen: Instant,
    /// It showed the certificate its fingerprint names; any other one is only claimed.
    pub(super) proven: bool,
}

impl KnownPeer {
    /// Whether `now`, which claims to be this peer, is at another address or
    /// goes by another name.
    pub(super) fn says_otherwise(&self, now: &LocalSendPeer) -> bool {
        (&self.peer.ip, self.peer.port, &self.peer.alias) != (&now.ip, now.port, &now.alias)
    }
}

/// How many of something each address has open at once (connections, prompts).
#[derive(Debug, Default)]
pub(crate) struct SourceLimit {
    counts: Mutex<HashMap<IpAddr, usize>>,
}

impl SourceLimit {
    /// One more for `ip`, unless it already has `per_source` or all have `total`.
    pub(crate) fn try_take(
        self: &Arc<Self>,
        ip: IpAddr,
        per_source: usize,
        total: usize,
    ) -> Option<SourceSlot> {
        let mut counts = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        let all: usize = counts.values().sum();
        let mine = counts.get(&ip).copied().unwrap_or(0);
        if mine >= per_source || all >= total {
            return None;
        }
        counts.insert(ip, mine + 1);
        Some(SourceSlot { limit: self.clone(), ip })
    }
}

/// Addresses whose requests came to nothing: declined, given up or not answered.
/// Each one shows the user a question, so after a few the next has to wait.
#[derive(Debug, Default)]
pub(crate) struct TurnedDown(Mutex<HashMap<IpAddr, Asked>>);

#[derive(Debug, Clone, Copy)]
struct Asked {
    times: u32,
    not_before: Instant,
}

impl TurnedDown {
    /// This many come to nothing before one has to wait.
    const FREE: u32 = 3;
    const FIRST_WAIT: Duration = Duration::from_secs(30);
    const LONGEST_WAIT: Duration = Duration::from_secs(10 * 60);
    /// An address that kept quiet for this long starts over.
    const FORGOTTEN_AFTER: Duration = Duration::from_secs(10 * 60);

    /// Whether `ip` may ask the user now.
    pub(crate) fn may_ask(&self, ip: IpAddr, now: Instant) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).get(&ip).is_none_or(|a| now >= a.not_before)
    }

    /// A request from `ip` came to nothing.
    pub(crate) fn note(&self, ip: IpAddr, now: Instant) {
        let mut asked = self.0.lock().unwrap_or_else(|e| e.into_inner());
        asked.retain(|_, a| now.saturating_duration_since(a.not_before) < Self::FORGOTTEN_AFTER);
        let entry = asked.entry(ip).or_insert(Asked { times: 0, not_before: now });
        entry.times = entry.times.saturating_add(1);
        let wait = match entry.times.checked_sub(Self::FREE + 1) {
            None => Duration::ZERO,
            Some(more) => Self::FIRST_WAIT.saturating_mul(1 << more.min(5)).min(Self::LONGEST_WAIT),
        };
        entry.not_before = now + wait;
    }

    /// The user said yes to `ip`.
    pub(crate) fn forget(&self, ip: IpAddr) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(&ip);
    }
}

/// One taken from a [`SourceLimit`], given back when dropped.
pub(crate) struct SourceSlot {
    limit: Arc<SourceLimit>,
    ip: IpAddr,
}

impl Drop for SourceSlot {
    fn drop(&mut self) {
        let mut counts = self.limit.counts.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = counts.get_mut(&self.ip) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                counts.remove(&self.ip);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum AnnounceWake {
    Now,
    Reschedule,
}

struct RunningState {
    cancel: CancellationToken,
    announce_tx: tokio::sync::mpsc::UnboundedSender<AnnounceWake>,
}

/// Manages LocalSend discovery, server, and active upload sessions for a [`Node`](crate::Node).
pub(crate) struct LocalSendState {
    data_dir: PathBuf,
    protector: Arc<dyn KeyProtector>,
    configured_port: u16,
    /// Whether it announces and listens on LocalSend's multicast group.
    multicast: bool,
    enabled: AtomicBool,
    receiving: AtomicBool,
    bound_port: Mutex<u16>,
    pub(super) identity: LocalSendIdentity,
    pub(super) server_tls: Arc<ServerConfig>,
    pub(super) client_tls: Arc<ClientConfig>,
    peers: Mutex<HashMap<DeviceId, KnownPeer>>,
    /// Peers being asked whether they still answer, so one isn't asked twice at once.
    checking: Mutex<HashSet<DeviceId>>,
    /// The unencrypted peer the user just agreed to send to, as it was then, and when.
    unencrypted_ok: Mutex<Option<(LocalSendPeer, Instant)>>,
    running: Mutex<Option<RunningState>>,
    pub(super) pending_approvals: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    /// Who has transfers waiting for the user's answer.
    pub(super) approval_sources: Arc<SourceLimit>,
    pub(super) turned_down: TurnedDown,
    register_callbacks: Arc<tokio::sync::Semaphore>,
    callback_limiter: Mutex<RegisterCallbackLimiter>,
    pub(super) sessions: Mutex<HashMap<String, Arc<Mutex<UploadSession>>>>,
}

#[derive(Debug, Default)]
pub(super) struct RegisterCallbackLimiter {
    pub(super) recent_targets: HashMap<(IpAddr, u16), Instant>,
    recent_calls: VecDeque<Instant>,
}

impl RegisterCallbackLimiter {
    pub(super) fn try_allow(&mut self, ip: IpAddr, port: u16, now: Instant) -> bool {
        while self
            .recent_calls
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= REGISTER_CALLBACK_WINDOW)
        {
            self.recent_calls.pop_front();
        }
        if self.recent_calls.len() >= MAX_REGISTER_CALLBACKS_PER_WINDOW {
            return false;
        }
        let key = (ip.to_canonical(), port);
        if self
            .recent_targets
            .get(&key)
            .is_some_and(|last| now.saturating_duration_since(*last) < REGISTER_CALLBACK_COOLDOWN)
        {
            return false;
        }
        if !self.recent_targets.contains_key(&key) && self.recent_targets.len() >= MAX_CALLBACK_TRACKED {
            self.recent_targets
                .retain(|_, last| now.saturating_duration_since(*last) < REGISTER_CALLBACK_COOLDOWN);
            if self.recent_targets.len() >= MAX_CALLBACK_TRACKED
                && let Some(oldest) =
                    self.recent_targets.iter().min_by_key(|(_, last)| **last).map(|(k, _)| *k)
            {
                self.recent_targets.remove(&oldest);
            }
        }
        self.recent_targets.insert(key, now);
        self.recent_calls.push_back(now);
        true
    }

    pub(super) fn clear(&mut self) {
        self.recent_targets.clear();
        self.recent_calls.clear();
    }
}

/// Whether a multicast announce from `ip` asking for callbacks on `port`
/// points to a local peer we should contact.
pub(super) fn is_allowed_callback_target(ip: IpAddr, port: u16, own_nets: &[netdev::ipnet::IpNet]) -> bool {
    if port < MIN_CALLBACK_PORT {
        return false;
    }
    let ip = ip.to_canonical();
    match ip {
        IpAddr::V4(v4) => {
            if v4.is_loopback()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast()
                || v4 == LINK_LOCAL_METADATA_V4
            {
                return false;
            }
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
                return false;
            }
        }
    }
    if own_nets.is_empty() {
        return match ip {
            IpAddr::V4(v4) => v4.is_private(),
            IpAddr::V6(v6) => v6.is_unicast_link_local() || v6.is_unique_local(),
        };
    }
    own_nets.iter().any(|net| match (net, ip) {
        (netdev::ipnet::IpNet::V4(n), IpAddr::V4(v4)) => {
            let min_prefix = if n.addr().is_private() { 8 } else { 16 };
            !n.addr().is_loopback()
                && n.prefix_len() >= min_prefix
                && n.contains(&v4)
                && (n.prefix_len() >= 31 || (v4 != n.network() && v4 != n.broadcast()))
        }
        (netdev::ipnet::IpNet::V6(n), IpAddr::V6(v6)) => {
            !n.addr().is_loopback() && n.prefix_len() >= 48 && n.contains(&v6)
        }
        _ => false,
    })
}

impl std::fmt::Debug for LocalSendState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalSendState")
            .field("enabled", &self.enabled.load(Ordering::Relaxed))
            .field("receiving", &self.receiving.load(Ordering::Relaxed))
            .field("fingerprint", &self.identity.fingerprint)
            .finish_non_exhaustive()
    }
}

impl LocalSendState {
    pub fn open(data_dir: &Path, protector: Arc<dyn KeyProtector>, configured_port: u16) -> Result<Self> {
        let state_path = data_dir.join(STATE_FILE);
        let mut from_before = false;
        let mut stored: StoredLocalSendState = match fs::read(&state_path) {
            Ok(sealed) => {
                from_before = !protector.is_sealed(&sealed);
                protector
                    .unprotect(&sealed)
                    .ok()
                    .and_then(|plain| serde_json::from_slice(&plain).ok())
                    .unwrap_or_default()
            }
            Err(_) => StoredLocalSendState::default(),
        };

        let identity = match decode_stored_identity(&stored) {
            Some(id) => {
                // Kept before the platform had a key store: sealed now.
                if from_before && let Err(e) = save_stored_state(data_dir, &*protector, &stored) {
                    tracing::warn!(error = %e, "can't seal the LocalSend identity yet");
                }
                id
            }
            None => {
                let id = generate_self_signed_identity()?;
                stored.cert_der_hex = data_encoding::HEXLOWER.encode(&id.cert_der);
                stored.key_pkcs8_hex = data_encoding::HEXLOWER.encode(&id.key_pkcs8);
                if let Err(e) = save_stored_state(data_dir, &*protector, &stored) {
                    // Runs anyway; the next start makes a new identity, which
                    // LocalSend peers see as a new device.
                    tracing::warn!(error = %e, "can't save the LocalSend identity");
                }
                id
            }
        };

        let server_tls = Arc::new(build_server_tls_config(&identity)?);
        let client_tls = Arc::new(build_client_tls_config()?);

        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            protector,
            configured_port: if configured_port == 0 { LOCALSEND_DEFAULT_PORT } else { configured_port },
            multicast: true,
            enabled: AtomicBool::new(stored.enabled),
            receiving: AtomicBool::new(false),
            bound_port: Mutex::new(if configured_port == 0 {
                LOCALSEND_DEFAULT_PORT
            } else {
                configured_port
            }),
            identity,
            server_tls,
            client_tls,
            peers: Mutex::new(HashMap::new()),
            checking: Mutex::new(HashSet::new()),
            unencrypted_ok: Mutex::new(None),
            running: Mutex::new(None),
            pending_approvals: Mutex::new(HashMap::new()),
            approval_sources: Arc::default(),
            turned_down: TurnedDown::default(),
            register_callbacks: Arc::new(tokio::sync::Semaphore::new(MAX_REGISTER_CALLBACKS)),
            callback_limiter: Mutex::new(RegisterCallbackLimiter::default()),
            sessions: Mutex::new(HashMap::new()),
        })
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// This device's LocalSend certificate fingerprint.
    pub(crate) fn fingerprint(&self) -> &str {
        &self.identity.fingerprint
    }

    pub fn receiving(&self) -> bool {
        self.receiving.load(Ordering::Relaxed)
    }

    pub fn bound_port(&self) -> u16 {
        *self.bound_port.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(feature = "test-support")]
    pub fn with_ephemeral_port(mut self) -> Self {
        self.configured_port = 0;
        *self.bound_port.lock().unwrap_or_else(|e| e.into_inner()) = 0;
        self
    }

    #[cfg(feature = "test-support")]
    pub fn without_multicast(mut self) -> Self {
        self.multicast = false;
        self
    }

    /// Turns LocalSend on until this process ends, whatever the saved choice.
    pub fn enable_for_now(&self, shared: &Arc<Shared>) {
        if !self.enabled.swap(true, Ordering::SeqCst) {
            self.start(shared);
            shared.emit(NodeEvent::LocalSendChanged);
        }
    }

    pub fn set_enabled(&self, shared: &Arc<Shared>, enabled: bool) -> Result<()> {
        let stored = StoredLocalSendState {
            enabled,
            cert_der_hex: data_encoding::HEXLOWER.encode(&self.identity.cert_der),
            key_pkcs8_hex: data_encoding::HEXLOWER.encode(&self.identity.key_pkcs8),
        };
        // Saved first, so memory never disagrees with disk.
        save_stored_state(&self.data_dir, &*self.protector, &stored)?;
        let prev = self.enabled.swap(enabled, Ordering::SeqCst);

        if enabled && !prev {
            self.start(shared);
        } else if !enabled && prev {
            self.stop(shared);
        }
        shared.emit(NodeEvent::LocalSendChanged);
        Ok(())
    }

    pub fn peers(&self) -> Vec<LocalSendPeer> {
        let mut list: Vec<LocalSendPeer> =
            self.peers.lock().unwrap_or_else(|e| e.into_inner()).values().map(|k| k.peer.clone()).collect();
        list.sort_by(|a, b| {
            a.alias.cmp(&b.alias).then_with(|| a.ip.cmp(&b.ip)).then_with(|| a.port.cmp(&b.port))
        });
        list
    }

    pub fn peer(&self, id: &DeviceId) -> Option<LocalSendPeer> {
        self.peers.lock().unwrap_or_else(|e| e.into_inner()).get(id).map(|k| k.peer.clone())
    }

    /// The user agreed to send to `id` although it doesn't encrypt: for the next send,
    /// and only to the address it has now.
    pub fn allow_unencrypted(&self, id: &DeviceId) {
        *self.unencrypted_ok.lock().unwrap_or_else(|e| e.into_inner()) =
            self.peer(id).map(|peer| (peer, Instant::now()));
    }

    /// Whether a send to `peer` may go: over HTTPS, or agreed to just now.
    pub(super) fn may_send_to(&self, peer: &LocalSendPeer) -> bool {
        if !peer.protocol.eq_ignore_ascii_case("http") {
            return true;
        }
        let agreed = self.unencrypted_ok.lock().unwrap_or_else(|e| e.into_inner()).take();
        agreed.is_some_and(|(to, at)| {
            at.elapsed() < UNENCRYPTED_OK_FOR && (&to.id, &to.ip, to.port) == (&peer.id, &peer.ip, peer.port)
        })
    }

    pub fn has_peer(&self, id: &DeviceId) -> bool {
        self.peers.lock().unwrap_or_else(|e| e.into_inner()).contains_key(id)
    }

    pub fn peer_name(&self, id: &DeviceId) -> Option<String> {
        self.peers.lock().unwrap_or_else(|e| e.into_inner()).get(id).map(|k| k.peer.alias.clone())
    }

    /// Lists `peer` as it says it is, or brings what's known of it up to date.
    /// One that proved itself before and now says it's elsewhere, or goes by
    /// another name, is asked there first: the list follows once it answers
    /// with its certificate.
    pub(super) fn upsert_peer(&self, shared: &Arc<Shared>, peer: LocalSendPeer) {
        if let Some(peer) = self.list_peer(shared, peer, false) {
            self.ask_moved_peer(shared, peer);
        }
    }

    /// Asks the address `peer` says it has now for its info, over HTTPS and
    /// with its certificate, in the background. As limited as answering
    /// announces: one that can't be asked now is asked at its next word, and
    /// its old address drops off the list once nothing answers there.
    fn ask_moved_peer(&self, shared: &Arc<Shared>, peer: LocalSendPeer) {
        let Ok(ip) = peer.ip.parse::<IpAddr>() else { return };
        if peer.port < MIN_CALLBACK_PORT {
            return;
        }
        let Ok(slot) = self.register_callbacks.clone().try_acquire_owned() else { return };
        if !self.callback_limiter.lock().unwrap_or_else(|e| e.into_inner()).try_allow(
            ip,
            peer.port,
            Instant::now(),
        ) {
            return;
        }
        let shared = shared.clone();
        tokio::spawn(async move {
            let _ = send_register_callback(&shared, &peer.ip, peer.port, "https", &peer.fingerprint).await;
            drop(slot);
        });
    }

    /// Lists `peer`, or brings what's known of it up to date; `proven`, it just
    /// showed the certificate its fingerprint names. Nothing while LocalSend
    /// isn't running: a probe that answers after it was turned off (or stopped
    /// for USB only) must not bring a peer back to the list
    /// [`stop`](Self::stop) cleared. Returns the peer, and changes nothing, when
    /// it proved itself before and must again at the address, or with the name,
    /// it's now said to have.
    fn list_peer(&self, shared: &Shared, peer: LocalSendPeer, proven: bool) -> Option<LocalSendPeer> {
        if peer.fingerprint == self.identity.fingerprint || peer.fingerprint.chars().count() > MAX_PEER_TEXT {
            return None;
        }
        let peer = peer.bounded();
        let changed = {
            let mut map = self.peers.lock().unwrap_or_else(|e| e.into_inner());
            // Checked under the peers lock: `stop` ends the run before it
            // clears the list, so a peer is never added after that.
            if self.running.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
                return None;
            }
            if downgrades(map.get(&peer.id).map(|k| &k.peer), &peer) {
                return None;
            }
            let now = Instant::now();
            match map.get_mut(&peer.id) {
                Some(known) if known.proven && !proven => {
                    if known.says_otherwise(&peer) {
                        return Some(peer);
                    }
                    known.seen = now;
                    false
                }
                Some(known) => {
                    known.seen = now;
                    known.proven |= proven;
                    let changed = known.peer != peer;
                    known.peer = peer;
                    changed
                }
                None => {
                    make_room_for_peer(&mut map, &peer.ip);
                    map.insert(peer.id, KnownPeer { peer, seen: now, proven });
                    true
                }
            }
        };
        if changed {
            shared.emit(NodeEvent::LocalSendChanged);
        }
        None
    }

    /// Asks each peer not heard from for [`PEER_STALE`] whether it still
    /// answers, in the background. The ones that don't drop off the list.
    pub(super) fn check_stale_peers(&self, shared: &Arc<Shared>) {
        let stale =
            stale_peers(&self.peers.lock().unwrap_or_else(|e| e.into_inner()), Instant::now(), PEER_STALE);
        for (id, seen) in stale {
            self.spawn_check(shared, id, seen);
        }
    }

    /// Asks `id` whether it still answers, in the background, and drops it
    /// off the list if it doesn't. For a send that couldn't reach it.
    pub(crate) fn recheck_peer(&self, shared: &Arc<Shared>, id: DeviceId) {
        let seen = self.peers.lock().unwrap_or_else(|e| e.into_inner()).get(&id).map(|k| k.seen);
        if let Some(seen) = seen {
            self.spawn_check(shared, id, seen);
        }
    }

    fn spawn_check(&self, shared: &Arc<Shared>, id: DeviceId, seen: Instant) {
        let _runtime = shared.runtime.enter();
        let shared = shared.clone();
        tokio::spawn(async move { shared.localsend.check_peer(&shared, id, seen).await });
    }

    /// Asks `id`, last heard from at `seen`, for its info, and drops it if
    /// nothing was heard from it since: no answer within [`PEER_CHECK_TIMEOUT`]
    /// (refused, or taken and never answered), or another device answers at
    /// its address. Its answer marks it heard from, so a peer that answers
    /// stays. True if it was dropped.
    pub(super) async fn check_peer(&self, shared: &Arc<Shared>, id: DeviceId, seen: Instant) -> bool {
        let Some(peer) = self.peer(&id) else { return false };
        if !self.enabled() {
            return false;
        }
        let first = self.checking.lock().unwrap_or_else(|e| e.into_inner()).insert(id);
        if !first {
            return false;
        }
        // An answer marks it heard from; no answer in time leaves it as it was.
        if peer.port >= MIN_CALLBACK_PORT {
            let _ = tokio::time::timeout(PEER_CHECK_TIMEOUT, probe_peer(shared, &peer.ip, peer.port)).await;
        }
        self.checking.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        let dropped = drop_if_unheard(&mut self.peers.lock().unwrap_or_else(|e| e.into_inner()), &id, seen);
        if dropped {
            tracing::debug!("a LocalSend peer stopped answering; dropped from the list");
            shared.emit(NodeEvent::LocalSendChanged);
        }
        dropped
    }

    /// Tests only: asks every listed peer whether it still answers, however
    /// recently it was heard from, and waits for the answers.
    #[cfg(feature = "test-support")]
    pub(crate) async fn check_all_peers(&self, shared: &Arc<Shared>) {
        let all = stale_peers(
            &self.peers.lock().unwrap_or_else(|e| e.into_inner()),
            Instant::now(),
            Duration::ZERO,
        );
        for (id, seen) in all {
            self.check_peer(shared, id, seen).await;
        }
    }

    pub fn resolve_transfer_approval(&self, id: &str, accepted: bool) -> bool {
        if let Some(tx) = self.pending_approvals.lock().unwrap_or_else(|e| e.into_inner()).remove(id) {
            let _ = tx.send(accepted);
            true
        } else {
            false
        }
    }

    pub fn refresh(&self, shared: &Arc<Shared>) {
        if !self.enabled() {
            return;
        }
        // Called from apps' UI threads too, outside the runtime.
        let _runtime = shared.runtime.enter();
        if let Some(running) = self.running.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = running.announce_tx.send(AnnounceWake::Now);
        }
        let weak = Arc::downgrade(shared);
        let port = self.configured_port;
        tokio::spawn(async move {
            if let Some(s) = weak.upgrade() {
                if port != 0 {
                    let _ = probe_peer(&s, "127.0.0.1", port).await;
                }
                if port != LOCALSEND_DEFAULT_PORT {
                    let _ = probe_peer(&s, "127.0.0.1", LOCALSEND_DEFAULT_PORT).await;
                }
            }
        });
    }

    pub fn start(&self, shared: &Arc<Shared>) {
        // Called from apps' UI threads too (turning LocalSend on), outside the
        // runtime: its servers and announcer run on the node's.
        let _runtime = shared.runtime.enter();
        let mut guard = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return;
        }
        let cancel = shared.cancel.child_token();
        let (announce_tx, mut announce_rx) = tokio::sync::mpsc::unbounded_channel::<AnnounceWake>();
        let configured_port = self.configured_port;

        // Bind TCP listener synchronously via std::net::TcpListener or inside tokio task.
        let std_listener = match std::net::TcpListener::bind((crate::loopback::any_v4(), configured_port)) {
            Ok(l) => {
                let _ = l.set_nonblocking(true);
                Some(l)
            }
            Err(e) => {
                tracing::info!(
                    port = configured_port,
                    error = %e,
                    "LocalSend TCP port is in use by another app; NectarLink will still discover and send to LocalSend peers"
                );
                None
            }
        };

        let (bound_port, receiving) = match &std_listener {
            Some(l) => (l.local_addr().map(|a| a.port()).unwrap_or(configured_port), true),
            None => (configured_port, false),
        };
        *self.bound_port.lock().unwrap_or_else(|e| e.into_inner()) = bound_port;
        self.receiving.store(receiving, Ordering::SeqCst);

        *guard = Some(RunningState { cancel: cancel.clone(), announce_tx: announce_tx.clone() });
        drop(guard);

        // Spawn TCP server if we acquired the port.
        if let Some(std_listener) = std_listener {
            let weak = Arc::downgrade(shared);
            let tcp_cancel = cancel.child_token();
            tokio::spawn(async move {
                let Ok(listener) = TcpListener::from_std(std_listener) else { return };
                let slots = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
                let sources = Arc::new(SourceLimit::default());
                loop {
                    let slot = tokio::select! {
                        _ = tcp_cancel.cancelled() => return,
                        slot = slots.clone().acquire_owned() => match slot {
                            Ok(slot) => slot,
                            Err(_) => return,
                        },
                    };
                    let accepted = tokio::select! {
                        _ = tcp_cancel.cancelled() => return,
                        res = listener.accept() => res,
                    };
                    let Ok((stream, remote_addr)) = accepted else {
                        // Out of sockets or the like: don't spin while it lasts.
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    };
                    // Closed at once: this address already has its share of the slots.
                    // This computer itself (other LocalSend apps, our own probes) isn't limited.
                    let per_source = if remote_addr.ip().is_loopback() {
                        MAX_CONNECTIONS
                    } else {
                        MAX_CONNECTIONS_PER_SOURCE
                    };
                    let Some(source) = sources.try_take(remote_addr.ip(), per_source, MAX_CONNECTIONS) else {
                        continue;
                    };
                    let Some(shared) = weak.upgrade() else { return };
                    let conn_cancel = tcp_cancel.child_token();
                    tokio::spawn(async move {
                        handle_incoming_connection(shared, stream, remote_addr, conn_cancel).await;
                        drop(source);
                        drop(slot);
                    });
                }
            });
        }

        // Spawn UDP multicast discovery + periodic announcer.
        if !self.multicast || crate::loopback::only() {
            return;
        }
        let weak = Arc::downgrade(shared);
        let udp_cancel = cancel.child_token();
        tokio::spawn(async move {
            let udp = match bind_udp_socket(LOCALSEND_DEFAULT_PORT).or_else(|_| bind_udp_socket(0)) {
                Ok(sock) => Arc::new(sock),
                Err(e) => {
                    tracing::warn!(error = %e, "can't bind LocalSend UDP discovery socket");
                    return;
                }
            };

            let custom_udp = if bound_port != LOCALSEND_DEFAULT_PORT && bound_port != 0 {
                bind_udp_socket(bound_port).ok().map(Arc::new)
            } else {
                None
            };

            let mut joined = Vec::new();
            if let Some(s) = weak.upgrade() {
                follow_networks(&udp, &mut joined, &local_ipv4_addrs(&s));
                if let Some(custom) = &custom_udp {
                    follow_networks(custom, &mut Vec::new(), &local_ipv4_addrs(&s));
                }
                send_multicast_announcement(&s, &udp, bound_port, receiving).await;
                // Probed beside the reads below, not before them: a port that
                // takes seconds to refuse (Windows retries a refused connect for
                // about 2 s) would hold announces in the socket until then, and
                // one read that late marks its sender heard from long after
                // it may have gone.
                // They end when LocalSend stops, not after their timeouts.
                let probe_cancel = udp_cancel.child_token();
                tokio::spawn(async move {
                    tokio::select! {
                        _ = probe_cancel.cancelled() => {}
                        _ = async {
                            if configured_port != 0 {
                                let _ = probe_peer(&s, "127.0.0.1", configured_port).await;
                            }
                            if configured_port != LOCALSEND_DEFAULT_PORT {
                                let _ = probe_peer(&s, "127.0.0.1", LOCALSEND_DEFAULT_PORT).await;
                            }
                        } => {}
                    }
                });
            }

            if let Some(custom) = custom_udp {
                let weak_custom = weak.clone();
                let custom_cancel = udp_cancel.child_token();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    loop {
                        let recv = tokio::select! {
                            _ = custom_cancel.cancelled() => return,
                            r = custom.recv_from(&mut buf) => r,
                        };
                        let Ok((n, src)) = recv else { continue };
                        let Some(shared) = weak_custom.upgrade() else { return };
                        handle_udp_packet(&shared, &buf[..n], src).await;
                    }
                });
            }

            let mut buf = vec![0u8; 8192];
            let initial_cadence =
                weak.upgrade().map_or(ANNOUNCE_INTERVAL, |s| announce_interval(s.screen_interactive()));
            let next_announce = tokio::time::sleep(initial_cadence);
            tokio::pin!(next_announce);
            loop {
                tokio::select! {
                    _ = udp_cancel.cancelled() => return,
                    _ = &mut next_announce => {
                        let Some(shared) = weak.upgrade() else { return };
                        follow_networks(&udp, &mut joined, &local_ipv4_addrs(&shared));
                        send_multicast_announcement(&shared, &udp, bound_port, receiving).await;
                        shared.localsend.check_stale_peers(&shared);
                        let cadence = announce_interval(shared.screen_interactive());
                        next_announce.as_mut().reset(tokio::time::Instant::now() + cadence);
                    }
                    Some(wake) = announce_rx.recv() => {
                        let Some(shared) = weak.upgrade() else { return };
                        if matches!(wake, AnnounceWake::Now) {
                            follow_networks(&udp, &mut joined, &local_ipv4_addrs(&shared));
                            send_multicast_announcement(&shared, &udp, bound_port, receiving).await;
                        }
                        let cadence = announce_interval(shared.screen_interactive());
                        next_announce.as_mut().reset(tokio::time::Instant::now() + cadence);
                    }
                    res = udp.recv_from(&mut buf) => {
                        let Ok((n, src)) = res else { continue };
                        let Some(shared) = weak.upgrade() else { return };
                        handle_udp_packet(&shared, &buf[..n], src).await;
                    }
                }
            }
        });
    }

    /// This device's networks changed: joins the new ones and announces itself there now.
    pub fn network_changed(&self) {
        if let Some(running) = self.running.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = running.announce_tx.send(AnnounceWake::Now);
        }
    }

    /// Updates the periodic multicast announcement cadence when the screen turns on or off.
    pub fn on_screen_interactive_changed(&self, interactive: bool) {
        if let Some(running) = self.running.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let wake = if interactive { AnnounceWake::Now } else { AnnounceWake::Reschedule };
            let _ = running.announce_tx.send(wake);
        }
    }

    pub fn stop(&self, shared: &Shared) {
        if let Some(running) = self.running.lock().unwrap_or_else(|e| e.into_inner()).take() {
            running.cancel.cancel();
        }
        self.receiving.store(false, Ordering::SeqCst);
        self.peers.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.callback_limiter.lock().unwrap_or_else(|e| e.into_inner()).clear();
        for (_, tx) in self.pending_approvals.lock().unwrap_or_else(|e| e.into_inner()).drain() {
            let _ = tx.send(false);
        }
        let sessions: Vec<_> = self.sessions.lock().unwrap_or_else(|e| e.into_inner()).drain().collect();
        for (_, session) in sessions {
            end_session(shared, &session, TransferState::Cancelled);
        }
        shared.emit(NodeEvent::LocalSendChanged);
    }

    /// Ends sessions that have had no upload for [`SESSION_IDLE`].
    pub(super) fn sweep_idle_sessions(&self, shared: &Shared) {
        let idle: Vec<_> = {
            let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let ids: Vec<String> = sessions
                .iter()
                .filter(|(_, s)| {
                    s.lock().unwrap_or_else(|e| e.into_inner()).last_activity.elapsed() >= SESSION_IDLE
                })
                .map(|(id, _)| id.clone())
                .collect();
            ids.into_iter().filter_map(|id| sessions.remove(&id)).collect()
        };
        for session in idle {
            end_session(shared, &session, TransferState::Cancelled);
        }
    }
}

/// Drops the peers seen least recently while `ip` has its most, or the list is full.
/// Ones that only claim who they are go first: anyone can announce any number of them.
pub(super) fn make_room_for_peer(map: &mut HashMap<DeviceId, KnownPeer>, ip: &str) {
    let oldest = |map: &HashMap<DeviceId, KnownPeer>, same_ip: bool| {
        map.iter()
            .filter(|(_, k)| !same_ip || k.peer.ip == ip)
            .min_by_key(|(_, k)| (k.proven, k.seen))
            .map(|(id, _)| *id)
    };
    // This computer itself may run any number of LocalSend apps and profiles.
    let loopback = ip.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    while !loopback && map.values().filter(|k| k.peer.ip == ip).count() >= MAX_PEERS_PER_SOURCE {
        let Some(id) = oldest(map, true) else { break };
        map.remove(&id);
    }
    while map.len() >= MAX_PEERS {
        let Some(id) = oldest(map, false) else { break };
        map.remove(&id);
    }
}

/// The listed peers not heard from for `stale_after` at `now`, with when
/// each was last heard from.
pub(super) fn stale_peers(
    map: &HashMap<DeviceId, KnownPeer>,
    now: Instant,
    stale_after: Duration,
) -> Vec<(DeviceId, Instant)> {
    map.iter()
        .filter(|(_, k)| now.saturating_duration_since(k.seen) >= stale_after)
        .map(|(id, k)| (*id, k.seen))
        .collect()
}

/// Drops `id` if nothing was heard from it since `seen`. True if it was dropped.
pub(super) fn drop_if_unheard(map: &mut HashMap<DeviceId, KnownPeer>, id: &DeviceId, seen: Instant) -> bool {
    if map.get(id).is_some_and(|k| k.seen <= seen) {
        map.remove(id);
        true
    } else {
        false
    }
}

/// `text` cut to at most [`MAX_PEER_TEXT`] characters.
pub(super) fn bounded_text(mut text: String) -> String {
    if let Some((at, _)) = text.char_indices().nth(MAX_PEER_TEXT) {
        text.truncate(at);
    }
    text
}

impl LocalSendPeer {
    /// This peer with its free text cut to a sane length.
    pub(super) fn bounded(self) -> Self {
        Self {
            alias: bounded_text(self.alias),
            device_model: self.device_model.map(bounded_text),
            device_type: bounded_text(self.device_type),
            ..self
        }
    }
}

/// Whether `update` would move a peer known to speak HTTPS to plain HTTP. An
/// unauthenticated announce claiming its fingerprint mustn't do that.
pub(super) fn downgrades(known: Option<&LocalSendPeer>, update: &LocalSendPeer) -> bool {
    update.protocol == "http" && known.is_some_and(|known| known.protocol == "https")
}

/// Ends an upload session that's already out of the session map: stops it,
/// removes its staged parts and reports it as `state`. Files it already saved
/// stay, with a timeline entry saying so.
pub(super) fn end_session(shared: &Shared, session: &Arc<Mutex<UploadSession>>, state: TransferState) {
    let (transfer, staging_dir) = {
        let mut guard = session.lock().unwrap_or_else(|e| e.into_inner());
        guard.cancel.cancel();
        guard.transfer.state = state;
        record_partial_delivery(shared, &guard);
        (guard.transfer.clone(), guard.staging_dir.clone())
    };
    shared.unregister_transfer(&transfer.id);
    crate::transfer::remove_incoming_staging(&staging_dir);
    shared.emit(NodeEvent::Transfer(transfer));
}

/// Watches an accepted session until it ends: cancelled (from the app, or
/// with LocalSend turned off) or idle for [`SESSION_IDLE`], it's ended here,
/// even when no upload is running to notice. Whoever takes a session out of
/// the session map is the one that ends it, so it ends once.
pub(super) fn watch_session(shared: &Arc<Shared>, session_id: String, session: Arc<Mutex<UploadSession>>) {
    let weak = Arc::downgrade(shared);
    let cancel = session.lock().unwrap_or_else(|e| e.into_inner()).cancel.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(SESSION_IDLE_CHECK) => {
                    let guard = session.lock().unwrap_or_else(|e| e.into_inner());
                    // With a file that failed, the sender has most likely gone.
                    let idle = if guard.failure.is_some() { FAILED_SESSION_IDLE } else { SESSION_IDLE };
                    if guard.last_activity.elapsed() >= idle && !guard.files.iter().any(|f| f.uploading) {
                        break;
                    }
                }
            }
        }
        let Some(shared) = weak.upgrade() else { return };
        let removed = shared.localsend.sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(&session_id);
        if let Some(session) = removed {
            let _ = tokio::task::spawn_blocking(move || {
                let failure = {
                    let guard = session.lock().unwrap_or_else(|e| e.into_inner());
                    guard.failure.clone().filter(|_| !guard.cancel.is_cancelled())
                };
                end_session(&shared, &session, failure.unwrap_or(TransferState::Cancelled));
            })
            .await;
        }
    });
}

/// A timeline entry for the files a session saved before it ended early.
fn record_partial_delivery(shared: &Shared, session: &UploadSession) {
    let saved_files = session.files.iter().filter(|f| f.uploaded).count();
    if saved_files == 0 {
        return;
    }
    let target =
        session.saved_items.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n");
    let _ = shared.record_timeline(NewTimelineEntry {
        kind: TimelineKind::File,
        device_id: session.transfer.device,
        device_name: session.peer_name.clone(),
        incoming: true,
        timestamp: crate::now_unix(),
        title: transfer_timeline_title(&session.transfer.names),
        detail: format!("Partly received · {saved_files} of {} files (LocalSend)", session.files.len()),
        target,
        size_bytes: session.files.iter().filter(|f| f.uploaded).map(|f| f.size).sum(),
        duration_secs: 0,
        ref_id: Some(session.transfer.id.clone()),
    });
}

fn build_our_multicast_dto(shared: &Shared, port: u16, announce: bool) -> MulticastDto {
    let device: DeviceInfo = shared.local.read().unwrap_or_else(|e| e.into_inner()).device.clone();
    MulticastDto {
        alias: device.name,
        version: LOCALSEND_PROTOCOL_VERSION.into(),
        device_model: device.model.or_else(|| Some("NectarLink".into())),
        device_type: Some(device_kind_str(device.kind).into()),
        fingerprint: shared.localsend.identity.fingerprint.clone(),
        port,
        protocol: "https".into(),
        download: false,
        announce: Some(announce),
        announcement: Some(announce),
    }
}

pub(super) fn build_our_info_dto(shared: &Shared) -> InfoDto {
    let device: DeviceInfo = shared.local.read().unwrap_or_else(|e| e.into_inner()).device.clone();
    let port = shared.localsend.bound_port();
    InfoDto {
        alias: device.name,
        version: LOCALSEND_PROTOCOL_VERSION.into(),
        device_model: device.model.or_else(|| Some("NectarLink".into())),
        device_type: Some(device_kind_str(device.kind).into()),
        fingerprint: shared.localsend.identity.fingerprint.clone(),
        port: Some(port),
        protocol: Some("https".into()),
        download: false,
    }
}

async fn send_multicast_announcement(shared: &Shared, udp: &UdpSocket, bound_port: u16, receiving: bool) {
    let dto = build_our_multicast_dto(shared, bound_port, receiving);
    let Ok(bytes) = serde_json::to_vec(&dto) else { return };
    let target = SocketAddr::V4(SocketAddrV4::new(LOCALSEND_MULTICAST_ADDR, LOCALSEND_DEFAULT_PORT));
    let custom = bound_port != LOCALSEND_DEFAULT_PORT && bound_port != 0;
    let custom_target = SocketAddr::V4(SocketAddrV4::new(LOCALSEND_MULTICAST_ADDR, bound_port));
    // Out on each network, not only the one the OS would pick.
    for ip in local_ipv4_addrs(shared) {
        if socket2::SockRef::from(udp).set_multicast_if_v4(&ip).is_err() {
            continue;
        }
        let _ = udp.send_to(&bytes, target).await;
        if custom {
            let _ = udp.send_to(&bytes, custom_target).await;
        }
    }
    if custom {
        let loopback_target = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, bound_port));
        let _ = udp.send_to(&bytes, loopback_target).await;
    }
}

async fn handle_udp_packet(shared: &Arc<Shared>, data: &[u8], src: SocketAddr) {
    let Ok(dto) = serde_json::from_slice::<MulticastDto>(data) else { return };
    if dto.fingerprint == shared.localsend.identity.fingerprint || dto.alias.trim().is_empty() {
        return;
    }
    let src_ip = src.ip().to_canonical();
    let ip = match src_ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => v6.to_string(),
    };
    let port = if dto.port == 0 { LOCALSEND_DEFAULT_PORT } else { dto.port };
    // A datagram's source address is only claimed, and a listed peer gets connections later
    // (whether it's still there): the same places as a callback, and this computer itself.
    let near = is_allowed_callback_target(src_ip, port, &shared.own_networks());
    if !near && !(src_ip.is_loopback() && port >= MIN_CALLBACK_PORT) {
        return;
    }
    let protocol =
        if dto.protocol.eq_ignore_ascii_case("http") { "http".to_owned() } else { "https".to_owned() };
    let peer = LocalSendPeer {
        id: peer_device_id(&dto.fingerprint, &ip, port),
        alias: dto.alias,
        device_model: dto.device_model,
        device_type: dto.device_type.unwrap_or_else(|| "desktop".into()),
        fingerprint: dto.fingerprint,
        ip: ip.clone(),
        port,
        protocol: protocol.clone(),
    };
    let peer_id = peer.id;
    let fingerprint = peer.fingerprint.clone();
    shared.localsend.upsert_peer(shared, peer);

    // Don't call back over HTTP to a peer already known to speak HTTPS.
    if protocol == "http" && shared.localsend.peer(&peer_id).is_some_and(|p| p.protocol == "https") {
        return;
    }

    let is_announce = dto.announce.or(dto.announcement).unwrap_or(false);
    // Only call back to peers on a local interface subnet using an unprivileged
    // port, with per-target and overall rate limits so announce bursts don't
    // open excessive outbound connections.
    if is_announce
        && shared.localsend.receiving()
        && near
        && let Ok(slot) = shared.localsend.register_callbacks.clone().try_acquire_owned()
        && shared.localsend.callback_limiter.lock().unwrap_or_else(|e| e.into_inner()).try_allow(
            src_ip,
            port,
            Instant::now(),
        )
    {
        let shared = shared.clone();
        tokio::spawn(async move {
            let _ = send_register_callback(&shared, &ip, port, &protocol, &fingerprint).await;
            drop(slot);
        });
    }
}

/// Asks a peer that made itself known for its info, and lists it. With HTTPS it must
/// show the certificate of `fingerprint`. It learns of this device too, when this
/// device receives.
async fn send_register_callback(
    shared: &Arc<Shared>,
    ip: &str,
    port: u16,
    protocol: &str,
    fingerprint: &str,
) -> Result<()> {
    let mut stream = connect_peer_stream(shared, ip, port, protocol == "https", Some(fingerprint)).await?;
    let host = format!("{ip}:{port}");
    if shared.localsend.receiving() {
        let dto = build_our_multicast_dto(shared, shared.localsend.bound_port(), false);
        let body = serde_json::to_vec(&dto).map_err(|e| Error::Internal(e.to_string()))?;
        let json = Some("application/json");
        write_http_request(&mut stream, "POST", "/api/localsend/v2/register", &host, json, &body).await?;
    } else {
        write_http_request(&mut stream, "GET", "/api/localsend/v2/info", &host, None, &[]).await?;
    }
    let resp = read_http_response(&mut stream).await?;
    if (200..300).contains(&resp.status)
        && let Ok(info) = serde_json::from_slice::<InfoDto>(&resp.body)
        && info.fingerprint != shared.localsend.identity.fingerprint
        && info.fingerprint.eq_ignore_ascii_case(fingerprint)
        && !info.alias.trim().is_empty()
    {
        let peer_port = info.port.unwrap_or(port);
        let peer_proto = info
            .protocol
            .as_deref()
            .map(|p| if p.eq_ignore_ascii_case("http") { "http" } else { "https" })
            .unwrap_or(protocol)
            .to_owned();
        let peer = LocalSendPeer {
            id: peer_device_id(&info.fingerprint, ip, peer_port),
            alias: info.alias,
            device_model: info.device_model,
            device_type: info.device_type.unwrap_or_else(|| "desktop".into()),
            fingerprint: info.fingerprint,
            ip: ip.to_owned(),
            port: peer_port,
            protocol: peer_proto,
        };
        shared.localsend.list_peer(shared, peer, protocol == "https");
    }
    Ok(())
}

/// Probes `host:port` over HTTPS (falling back to HTTP) via `GET /api/localsend/v2/info`
/// (and `POST /api/localsend/v2/register` if we are receiving) and records the peer if found.
pub(crate) async fn probe_peer(shared: &Arc<Shared>, host: &str, port: u16) -> Result<LocalSendPeer> {
    for use_tls in [true, false] {
        let protocol = if use_tls { "https" } else { "http" };
        let Ok(mut stream) = connect_peer_stream(shared, host, port, use_tls, None).await else {
            continue;
        };
        // From here on it has answered over TLS: whatever fails next, it isn't
        // tried again in cleartext.
        let req_res = if shared.localsend.receiving() {
            let dto = build_our_multicast_dto(shared, shared.localsend.bound_port(), false);
            let body = serde_json::to_vec(&dto).unwrap_or_default();
            write_http_request(
                &mut stream,
                "POST",
                "/api/localsend/v2/register",
                &format!("{host}:{port}"),
                Some("application/json"),
                &body,
            )
            .await
        } else {
            write_http_request(
                &mut stream,
                "GET",
                "/api/localsend/v2/info",
                &format!("{host}:{port}"),
                None,
                &[],
            )
            .await
        };
        if req_res.is_err() {
            if use_tls { return Err(Error::Offline) } else { continue }
        }
        let Ok(resp) = read_http_response(&mut stream).await else {
            if use_tls { return Err(Error::Offline) } else { continue }
        };
        if !(200..300).contains(&resp.status) {
            if use_tls { return Err(Error::Offline) } else { continue }
        }
        let Ok(info) = serde_json::from_slice::<InfoDto>(&resp.body) else {
            if use_tls { return Err(Error::Offline) } else { continue }
        };
        if info.fingerprint == shared.localsend.identity.fingerprint || info.alias.trim().is_empty() {
            return Err(Error::NotFound);
        }
        // Over HTTPS the fingerprint it claims must be its certificate's.
        if use_tls && !stream.has_fingerprint(&info.fingerprint) {
            tracing::warn!(%host, port, "LocalSend peer's certificate doesn't match its fingerprint");
            if use_tls { return Err(Error::Offline) } else { continue }
        }
        let peer_port = info.port.unwrap_or(port);
        let peer_proto = info
            .protocol
            .as_deref()
            .map(|p| if p.eq_ignore_ascii_case("http") { "http" } else { "https" })
            .unwrap_or(protocol)
            .to_owned();
        let peer = LocalSendPeer {
            id: peer_device_id(&info.fingerprint, host, peer_port),
            alias: info.alias,
            device_model: info.device_model,
            device_type: info.device_type.unwrap_or_else(|| "desktop".into()),
            fingerprint: info.fingerprint,
            ip: host.to_owned(),
            port: peer_port,
            protocol: peer_proto,
        };
        shared.localsend.list_peer(shared, peer.clone(), use_tls);
        return Ok(peer);
    }
    Err(Error::Offline)
}

// ---- Multicast UDP socket setup ----

fn bind_udp_socket(port: u16) -> std::io::Result<UdpSocket> {
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    let _ = sock.set_reuse_address(true);
    let _ = sock.set_broadcast(true);
    let _ = sock.set_multicast_loop_v4(true);
    let _ = sock.set_multicast_ttl_v4(255);
    sock.set_nonblocking(true)?;
    let bind_addr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port);
    sock.bind(&bind_addr.into())?;
    let _ = sock.join_multicast_v4(&LOCALSEND_MULTICAST_ADDR, &Ipv4Addr::UNSPECIFIED);
    let std_udp: std::net::UdpSocket = sock.into();
    UdpSocket::from_std(std_udp)
}

/// Joins LocalSend's group on `now`, the addresses this device has, for those not in
/// `joined`, and lets the ones it doesn't have any more go: Wi-Fi may come up, or change,
/// long after LocalSend started.
fn follow_networks(udp: &UdpSocket, joined: &mut Vec<Ipv4Addr>, now: &[Ipv4Addr]) {
    let sock = socket2::SockRef::from(udp);
    joined.retain(|ip| {
        let stays = now.contains(ip);
        if !stays {
            let _ = sock.leave_multicast_v4(&LOCALSEND_MULTICAST_ADDR, ip);
        }
        stays
    });
    for ip in now {
        // One that can't be joined yet is tried again with the next announce.
        if !joined.contains(ip) && sock.join_multicast_v4(&LOCALSEND_MULTICAST_ADDR, ip).is_ok() {
            joined.push(*ip);
        }
    }
}

/// This computer itself, and its address on each of its networks. Not a VPN's or mobile
/// data's, where no LocalSend device is.
fn local_ipv4_addrs(shared: &Shared) -> Vec<Ipv4Addr> {
    let mut out = vec![Ipv4Addr::LOCALHOST];
    for net in shared.local_nets.recent().nets.iter().filter(|n| !n.tunnel) {
        if let IpAddr::V4(ip) = net.net.addr()
            && !crate::session::is_tailnet_ip(IpAddr::V4(ip))
            && !out.contains(&ip)
        {
            out.push(ip);
        }
    }
    out
}
