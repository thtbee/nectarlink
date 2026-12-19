// SPDX-License-Identifier: MPL-2.0
//! Clean-room Rust implementation of the LocalSend Protocol v2.1
//! (https://github.com/localsend/protocol, MIT License, Copyright (c)
//! 2022-2024 Tien Do Nam). No Dart code from LocalSend is used.
//!
//! Coexistence (`docs/PLAN.md` §3.6):
//! - Listens on UDP multicast `224.0.0.167:53317` (with `SO_REUSEADDR`) and TCP
//!   port `53317` (configurable via `NodeConfig::localsend_port`).
//! - If TCP port `53317` is already taken by the standalone LocalSend app on the
//!   same PC, NectarLink logs a notice, leaves receiving to LocalSend, and still
//!   discovers and sends files to LocalSend peers on the network.

use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_protocol::{
    DeviceId,
    messages::{DeviceInfo, DeviceKind, files},
};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair},
};
use rustls::{
    ClientConfig, DigitallySignedStruct, ServerConfig, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
    sync::oneshot,
};
use tokio_rustls::{TlsAcceptor, TlsConnector};
use tokio_util::sync::CancellationToken;

use crate::{
    Error, Result, TimelineKind,
    events::NodeEvent,
    identity::KeyProtector,
    node::Shared,
    timeline::NewTimelineEntry,
    transfer::{
        Direction, FileSource, OutgoingFile, Transfer, TransferFailure, TransferState, outgoing_target_path,
        safe_file_name, storable_name, transfer_timeline_title, unique_path,
    },
};

/// Default TCP and UDP port used by the LocalSend protocol.
pub const LOCALSEND_DEFAULT_PORT: u16 = 53317;

/// Default IPv4 multicast group used by the LocalSend protocol.
pub const LOCALSEND_MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);

/// LocalSend protocol version implemented by this module.
pub const LOCALSEND_PROTOCOL_VERSION: &str = "2.1";

const STATE_FILE: &str = "localsend.enc";
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
const IO_TIMEOUT: Duration = Duration::from_secs(30);
const PROGRESS_EVERY: Duration = Duration::from_millis(150);
const UPLOAD_CHUNK: usize = 64 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_JSON_BODY_BYTES: usize = 4 * 1024 * 1024;
/// An accepted upload session with no upload for this long is dropped.
const SESSION_IDLE: Duration = Duration::from_secs(30 * 60);
/// How often an accepted session checks whether it has gone idle.
const SESSION_IDLE_CHECK: Duration = Duration::from_secs(60);
/// Connections served at once; more wait in the OS backlog.
const MAX_CONNECTIONS: usize = 64;
/// Connections one address may have open at once, so one host can't take every slot.
const MAX_CONNECTIONS_PER_SOURCE: usize = 16;
/// The whole request head, and a JSON body, must arrive within this, however
/// slowly the bytes trickle in.
const REQUEST_DEADLINE: Duration = Duration::from_secs(60);
/// Transfers waiting for the user's answer, from one address and in all.
const MAX_PENDING_APPROVALS_PER_SOURCE: usize = 2;
const MAX_PENDING_APPROVALS: usize = 16;
/// Peers listed at most, and at most from one address; the ones seen least
/// recently make room.
const MAX_PEERS: usize = 256;
const MAX_PEERS_PER_SOURCE: usize = 8;
/// Longest alias, model and device type kept for a peer, in characters.
const MAX_PEER_TEXT: usize = 128;
/// How often LocalSend broadcasts a UDP multicast announcement while active
/// (screen on), and while the screen is off on mobile (`Node::set_screen_interactive`).
const ANNOUNCE_INTERVAL: Duration = Duration::from_secs(10);
const ANNOUNCE_SCREEN_OFF: Duration = Duration::from_secs(300);

fn announce_interval(screen_interactive: bool) -> Duration {
    if screen_interactive { ANNOUNCE_INTERVAL } else { ANNOUNCE_SCREEN_OFF }
}

/// Register callbacks to announcing peers in flight at once; announces beyond that get none.
const MAX_REGISTER_CALLBACKS: usize = 8;
/// Lowest port a LocalSend register callback will connect to.
const MIN_CALLBACK_PORT: u16 = 1024;
/// Link-local metadata address, never contacted by a multicast callback.
const LINK_LOCAL_METADATA_V4: Ipv4Addr = Ipv4Addr::new(169, 254, 169, 254);
/// Minimum time between register callbacks to the same `(ip, port)`.
const REGISTER_CALLBACK_COOLDOWN: Duration = Duration::from_secs(3);
/// Sliding window and ceiling for all register callbacks combined.
const REGISTER_CALLBACK_WINDOW: Duration = Duration::from_secs(10);
const MAX_REGISTER_CALLBACKS_PER_WINDOW: usize = 16;
/// Most callback destinations tracked at once; expired and oldest entries make room.
const MAX_CALLBACK_TRACKED: usize = 256;

/// A LocalSend device discovered on the local network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalSendPeer {
    pub id: DeviceId,
    pub alias: String,
    pub device_model: Option<String>,
    pub device_type: String,
    pub fingerprint: String,
    pub ip: String,
    pub port: u16,
    /// `"https"` or `"http"`.
    pub protocol: String,
}

/// Derives a deterministic NectarLink [`DeviceId`] for a LocalSend peer from its
/// certificate fingerprint (or `ip:port` when encryption is off).
pub fn peer_device_id(fingerprint: &str, ip: &str, port: u16) -> DeviceId {
    let mut hasher = Sha256::new();
    hasher.update(b"nectarlink-localsend:v2:");
    let trimmed = fingerprint.trim();
    if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("random") {
        hasher.update(trimmed.as_bytes());
    } else {
        hasher.update(format!("{ip}:{port}").as_bytes());
    }
    let digest = hasher.finalize();
    let mut bytes = [0u8; 32];
    bytes.copy_from_slice(&digest);
    DeviceId(bytes)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredLocalSendState {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    cert_der_hex: String,
    #[serde(default)]
    key_pkcs8_hex: String,
}

#[derive(Debug, Clone)]
pub(crate) struct LocalSendIdentity {
    pub cert_der: Vec<u8>,
    pub key_pkcs8: Vec<u8>,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MulticastDto {
    alias: String,
    #[serde(default = "default_version")]
    version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_type: Option<String>,
    #[serde(default)]
    fingerprint: String,
    #[serde(default = "default_port")]
    port: u16,
    #[serde(default = "default_protocol")]
    protocol: String,
    #[serde(default)]
    download: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    announce: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    announcement: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InfoDto {
    alias: String,
    #[serde(default = "default_version")]
    version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_type: Option<String>,
    #[serde(default)]
    fingerprint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    protocol: Option<String>,
    #[serde(default)]
    download: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileDto {
    id: String,
    file_name: String,
    size: u64,
    file_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    preview: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrepareUploadRequestDto {
    info: InfoDto,
    files: HashMap<String, FileDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrepareUploadResponseDto {
    session_id: String,
    files: HashMap<String, String>,
}

fn default_version() -> String {
    LOCALSEND_PROTOCOL_VERSION.into()
}

fn default_port() -> u16 {
    LOCALSEND_DEFAULT_PORT
}

fn default_protocol() -> String {
    "https".into()
}

fn device_kind_str(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Phone => "mobile",
        DeviceKind::Tablet => "tablet",
        DeviceKind::Desktop | DeviceKind::Laptop | DeviceKind::Unknown => "desktop",
        DeviceKind::Server => "server",
    }
}

#[derive(Debug, Clone)]
struct IncomingFileSpec {
    file_id: String,
    token: String,
    safe_name: String,
    folder: Option<String>,
    size: u64,
    /// The sender's SHA-256 of the file, when it gave a well-formed one.
    sha256: Option<String>,
    part_path: PathBuf,
    uploaded: bool,
    /// An upload of this file is under way (a second one is refused).
    uploading: bool,
}

struct UploadSession {
    transfer: Transfer,
    peer_name: String,
    staging_dir: PathBuf,
    /// Where the session's files are saved, as it was when the session began.
    downloads_dir: PathBuf,
    files: Vec<IncomingFileSpec>,
    folder_roots: HashMap<String, PathBuf>,
    saved_items: Vec<PathBuf>,
    cancel: CancellationToken,
    last_progress: Instant,
    /// The last upload request or progress, for expiring idle sessions.
    last_activity: Instant,
    /// The sender's address; only it may upload to or cancel the session.
    peer_ip: std::net::IpAddr,
}

enum UploadLookup {
    NotFound,
    Forbidden,
    Found(usize, PathBuf, u64, Option<String>, CancellationToken, String),
}

/// Compares two upload tokens in time that doesn't depend on where they differ.
fn tokens_match(expected: &str, given: &str) -> bool {
    let (a, b) = (expected.as_bytes(), given.as_bytes());
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    diff == 0
}

impl UploadSession {
    fn is_from_sender(&self, ip: IpAddr) -> bool {
        self.peer_ip == ip.to_canonical()
    }

    fn claim_upload(&mut self, sender_ip: IpAddr, file_id: &str, token: &str) -> UploadLookup {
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
struct KnownPeer {
    peer: LocalSendPeer,
    seen: Instant,
}

/// How many of something each address has open at once (connections, prompts).
#[derive(Debug, Default)]
struct SourceLimit {
    counts: Mutex<HashMap<IpAddr, usize>>,
}

impl SourceLimit {
    /// One more for `ip`, unless it already has `per_source` or all have `total`.
    fn try_take(self: &Arc<Self>, ip: IpAddr, per_source: usize, total: usize) -> Option<SourceSlot> {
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

/// One taken from a [`SourceLimit`], given back when dropped.
struct SourceSlot {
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
    enabled: AtomicBool,
    receiving: AtomicBool,
    bound_port: Mutex<u16>,
    identity: LocalSendIdentity,
    server_tls: Arc<ServerConfig>,
    client_tls: Arc<ClientConfig>,
    peers: Mutex<HashMap<DeviceId, KnownPeer>>,
    running: Mutex<Option<RunningState>>,
    pending_approvals: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    /// Who has transfers waiting for the user's answer.
    approval_sources: Arc<SourceLimit>,
    register_callbacks: Arc<tokio::sync::Semaphore>,
    callback_limiter: Mutex<RegisterCallbackLimiter>,
    sessions: Mutex<HashMap<String, Arc<Mutex<UploadSession>>>>,
}

#[derive(Debug, Default)]
struct RegisterCallbackLimiter {
    recent_targets: HashMap<(IpAddr, u16), Instant>,
    recent_calls: VecDeque<Instant>,
}

impl RegisterCallbackLimiter {
    fn try_allow(&mut self, ip: IpAddr, port: u16, now: Instant) -> bool {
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

    fn clear(&mut self) {
        self.recent_targets.clear();
        self.recent_calls.clear();
    }
}

/// Whether a multicast announce from `ip` asking for callbacks on `port`
/// points to a local peer we should contact.
fn is_allowed_callback_target(ip: IpAddr, port: u16, own_nets: &[netdev::ipnet::IpNet]) -> bool {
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
        let mut stored: StoredLocalSendState = match fs::read(&state_path) {
            Ok(sealed) => protector
                .unprotect(&sealed)
                .ok()
                .and_then(|plain| serde_json::from_slice(&plain).ok())
                .unwrap_or_default(),
            Err(_) => StoredLocalSendState::default(),
        };

        let identity = match decode_stored_identity(&stored) {
            Some(id) => id,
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
            running: Mutex::new(None),
            pending_approvals: Mutex::new(HashMap::new()),
            approval_sources: Arc::default(),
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

    pub fn has_peer(&self, id: &DeviceId) -> bool {
        self.peers.lock().unwrap_or_else(|e| e.into_inner()).contains_key(id)
    }

    pub fn peer_name(&self, id: &DeviceId) -> Option<String> {
        self.peers.lock().unwrap_or_else(|e| e.into_inner()).get(id).map(|k| k.peer.alias.clone())
    }

    pub fn upsert_peer(&self, shared: &Shared, peer: LocalSendPeer) -> bool {
        if peer.fingerprint == self.identity.fingerprint || peer.fingerprint.chars().count() > MAX_PEER_TEXT {
            return false;
        }
        let peer = peer.bounded();
        let changed = {
            let mut map = self.peers.lock().unwrap_or_else(|e| e.into_inner());
            if downgrades(map.get(&peer.id).map(|k| &k.peer), &peer) {
                return false;
            }
            let now = Instant::now();
            match map.get_mut(&peer.id) {
                Some(known) => {
                    known.seen = now;
                    let changed = known.peer != peer;
                    known.peer = peer;
                    changed
                }
                None => {
                    make_room_for_peer(&mut map, &peer.ip);
                    map.insert(peer.id, KnownPeer { peer, seen: now });
                    true
                }
            }
        };
        if changed {
            shared.emit(NodeEvent::LocalSendChanged);
        }
        changed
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
        let std_listener = match std::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, configured_port)) {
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
                    let Ok((stream, remote_addr)) = accepted else { continue };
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
        let weak = Arc::downgrade(shared);
        let udp_cancel = cancel.child_token();
        tokio::spawn(async move {
            let udp =
                match bind_multicast_socket(LOCALSEND_DEFAULT_PORT).or_else(|_| bind_multicast_socket(0)) {
                    Ok(sock) => Arc::new(sock),
                    Err(e) => {
                        tracing::warn!(error = %e, "can't bind LocalSend UDP discovery socket");
                        return;
                    }
                };

            let custom_udp = if bound_port != LOCALSEND_DEFAULT_PORT && bound_port != 0 {
                bind_multicast_socket(bound_port).ok().map(Arc::new)
            } else {
                None
            };

            if let Some(s) = weak.upgrade() {
                send_multicast_announcement(&s, &udp, bound_port, receiving).await;
                if configured_port != 0 {
                    let _ = probe_peer(&s, "127.0.0.1", configured_port).await;
                }
                if configured_port != LOCALSEND_DEFAULT_PORT {
                    let _ = probe_peer(&s, "127.0.0.1", LOCALSEND_DEFAULT_PORT).await;
                }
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
                        send_multicast_announcement(&shared, &udp, bound_port, receiving).await;
                        let cadence = announce_interval(shared.screen_interactive());
                        next_announce.as_mut().reset(tokio::time::Instant::now() + cadence);
                    }
                    Some(wake) = announce_rx.recv() => {
                        let Some(shared) = weak.upgrade() else { return };
                        if matches!(wake, AnnounceWake::Now) {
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
    fn sweep_idle_sessions(&self, shared: &Shared) {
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
fn make_room_for_peer(map: &mut HashMap<DeviceId, KnownPeer>, ip: &str) {
    let oldest = |map: &HashMap<DeviceId, KnownPeer>, same_ip: bool| {
        map.iter().filter(|(_, k)| !same_ip || k.peer.ip == ip).min_by_key(|(_, k)| k.seen).map(|(id, _)| *id)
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

/// `text` cut to at most [`MAX_PEER_TEXT`] characters.
fn bounded_text(mut text: String) -> String {
    if let Some((at, _)) = text.char_indices().nth(MAX_PEER_TEXT) {
        text.truncate(at);
    }
    text
}

impl LocalSendPeer {
    /// This peer with its free text cut to a sane length.
    fn bounded(self) -> Self {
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
fn downgrades(known: Option<&LocalSendPeer>, update: &LocalSendPeer) -> bool {
    update.protocol == "http" && known.is_some_and(|known| known.protocol == "https")
}

/// Ends an upload session that's already out of the session map: stops it,
/// removes its staged parts and reports it as `state`. Files it already saved
/// stay, with a timeline entry saying so.
fn end_session(shared: &Shared, session: &Arc<Mutex<UploadSession>>, state: TransferState) {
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
fn watch_session(shared: &Arc<Shared>, session_id: String, session: Arc<Mutex<UploadSession>>) {
    let weak = Arc::downgrade(shared);
    let cancel = session.lock().unwrap_or_else(|e| e.into_inner()).cancel.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(SESSION_IDLE_CHECK) => {
                    let guard = session.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.last_activity.elapsed() >= SESSION_IDLE && !guard.files.iter().any(|f| f.uploading) {
                        break;
                    }
                }
            }
        }
        let Some(shared) = weak.upgrade() else { return };
        let removed = shared.localsend.sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(&session_id);
        if let Some(session) = removed {
            let _ =
                tokio::task::spawn_blocking(move || end_session(&shared, &session, TransferState::Cancelled))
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

fn build_our_info_dto(shared: &Shared) -> InfoDto {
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
    let _ = udp.send_to(&bytes, target).await;
    if bound_port != LOCALSEND_DEFAULT_PORT && bound_port != 0 {
        let custom_target = SocketAddr::V4(SocketAddrV4::new(LOCALSEND_MULTICAST_ADDR, bound_port));
        let _ = udp.send_to(&bytes, custom_target).await;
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
        && is_allowed_callback_target(src_ip, port, &shared.own_networks())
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

async fn send_register_callback(
    shared: &Arc<Shared>,
    ip: &str,
    port: u16,
    protocol: &str,
    fingerprint: &str,
) -> Result<()> {
    let our_port = shared.localsend.bound_port();
    let dto = build_our_multicast_dto(shared, our_port, false);
    let body = serde_json::to_vec(&dto).map_err(|e| Error::Internal(e.to_string()))?;
    let mut stream = connect_peer_stream(shared, ip, port, protocol == "https", Some(fingerprint)).await?;
    write_http_request(
        &mut stream,
        "POST",
        "/api/localsend/v2/register",
        &format!("{ip}:{port}"),
        Some("application/json"),
        &body,
    )
    .await?;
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
        shared.localsend.upsert_peer(shared, peer);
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
        shared.localsend.upsert_peer(shared, peer.clone());
        return Ok(peer);
    }
    Err(Error::Offline)
}

// ---- Server ----

enum ServerStream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::server::TlsStream<TcpStream>>),
}

impl AsyncRead for ServerStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            ServerStream::Plain(s) => std::pin::Pin::new(s).poll_read(cx, buf),
            ServerStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for ServerStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match &mut *self {
            ServerStream::Plain(s) => std::pin::Pin::new(s).poll_write(cx, buf),
            ServerStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_write(cx, buf),
        }
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            ServerStream::Plain(s) => std::pin::Pin::new(s).poll_flush(cx),
            ServerStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_flush(cx),
        }
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            ServerStream::Plain(s) => std::pin::Pin::new(s).poll_shutdown(cx),
            ServerStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_shutdown(cx),
        }
    }
}

async fn handle_incoming_connection(
    shared: Arc<Shared>,
    tcp: TcpStream,
    remote_addr: SocketAddr,
    cancel: CancellationToken,
) {
    let mut first = [0u8; 1];
    let peeked = tokio::time::timeout(Duration::from_secs(5), tcp.peek(&mut first)).await;
    let Ok(Ok(1)) = peeked else { return };

    let mut stream = if first[0] == 0x16 {
        let acceptor = TlsAcceptor::from(shared.localsend.server_tls.clone());
        let Ok(Ok(tls)) = tokio::time::timeout(Duration::from_secs(8), acceptor.accept(tcp)).await else {
            return;
        };
        ServerStream::Tls(Box::new(tls))
    } else {
        ServerStream::Plain(tcp)
    };

    let Ok(Ok(head)) = tokio::time::timeout(REQUEST_DEADLINE, read_http_head(&mut stream)).await else {
        return;
    };
    let (path, query) = match head.target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (head.target.as_str(), ""),
    };

    match (head.method.as_str(), path) {
        ("GET", "/api/localsend/v2/info" | "/api/localsend/v1/info") => {
            let info = build_our_info_dto(&shared);
            let body = serde_json::to_vec(&info).unwrap_or_default();
            let _ = write_http_response(&mut stream, 200, "OK", Some("application/json"), &body).await;
        }
        ("POST", "/api/localsend/v2/register" | "/api/localsend/v1/register") => {
            let Ok(body) = read_request_body(&mut stream, &head).await else { return };
            if let Ok(dto) = serde_json::from_slice::<MulticastDto>(&body)
                && dto.fingerprint != shared.localsend.identity.fingerprint
                && !dto.alias.trim().is_empty()
            {
                let ip = remote_addr.ip().to_string();
                let port = if dto.port == 0 { LOCALSEND_DEFAULT_PORT } else { dto.port };
                let protocol = if dto.protocol.eq_ignore_ascii_case("http") {
                    "http".to_owned()
                } else {
                    "https".to_owned()
                };
                let peer = LocalSendPeer {
                    id: peer_device_id(&dto.fingerprint, &ip, port),
                    alias: dto.alias,
                    device_model: dto.device_model,
                    device_type: dto.device_type.unwrap_or_else(|| "desktop".into()),
                    fingerprint: dto.fingerprint,
                    ip,
                    port,
                    protocol,
                };
                shared.localsend.upsert_peer(&shared, peer);
            }
            let info = build_our_info_dto(&shared);
            let resp_body = serde_json::to_vec(&info).unwrap_or_default();
            let _ = write_http_response(&mut stream, 200, "OK", Some("application/json"), &resp_body).await;
        }
        ("POST", "/api/localsend/v2/prepare-upload" | "/api/localsend/v1/prepare-upload") => {
            handle_prepare_upload(&shared, &mut stream, &head, remote_addr, &cancel).await;
        }
        ("POST", "/api/localsend/v2/upload" | "/api/localsend/v1/upload") => {
            handle_upload(&shared, &mut stream, &head, query, remote_addr).await;
        }
        ("POST", "/api/localsend/v2/cancel" | "/api/localsend/v1/cancel") => {
            handle_cancel(&shared, &mut stream, query, remote_addr).await;
        }
        _ => {
            let _ = write_http_response(&mut stream, 404, "Not Found", None, &[]).await;
        }
    }
}

async fn handle_prepare_upload(
    shared: &Arc<Shared>,
    stream: &mut ServerStream,
    head: &HttpHead,
    remote_addr: SocketAddr,
    conn_cancel: &CancellationToken,
) {
    let Ok(body) = read_request_body(stream, head).await else { return };
    let Ok(req) = serde_json::from_slice::<PrepareUploadRequestDto>(&body) else {
        let _ = write_http_response(stream, 400, "Bad Request", None, &[]).await;
        return;
    };
    if req.files.is_empty() || req.files.len() > files::MAX_FILES {
        let _ = write_http_response(stream, 400, "Bad Request", None, &[]).await;
        return;
    }
    // Each file is uploaded by its id, so two with one id could never both arrive.
    let mut ids = std::collections::HashSet::with_capacity(req.files.len());
    if !req.files.values().all(|f| ids.insert(f.id.as_str())) {
        let _ = write_http_response(stream, 400, "Bad Request", None, &[]).await;
        return;
    }
    shared.localsend.sweep_idle_sessions(shared);
    // Prompts from one address, and in all, are limited: they'd otherwise
    // stack up and each hold a connection for a minute.
    let Some(_waiting) = shared.localsend.approval_sources.try_take(
        remote_addr.ip(),
        MAX_PENDING_APPROVALS_PER_SOURCE,
        MAX_PENDING_APPROVALS,
    ) else {
        let _ = write_http_response(stream, 429, "Too Many Requests", None, &[]).await;
        return;
    };

    let ip = remote_addr.ip().to_string();
    let port = req.info.port.unwrap_or(LOCALSEND_DEFAULT_PORT);
    let protocol = req
        .info
        .protocol
        .as_deref()
        .map(|p| if p.eq_ignore_ascii_case("http") { "http" } else { "https" })
        .unwrap_or("https")
        .to_owned();
    let alias = if req.info.alias.trim().is_empty() { ip.clone() } else { req.info.alias.trim().to_owned() };
    let peer_id = peer_device_id(&req.info.fingerprint, &ip, port);
    let peer = LocalSendPeer {
        id: peer_id,
        alias: alias.clone(),
        device_model: req.info.device_model,
        device_type: req.info.device_type.unwrap_or_else(|| "desktop".into()),
        fingerprint: req.info.fingerprint,
        ip,
        port,
        protocol,
    };
    shared.localsend.upsert_peer(shared, peer);

    let session_id = format!("lss_{}", random_token());
    let transfer_id = format!("ls_{}", random_token());
    // Read once: the files go where they started even if the folder changes meanwhile.
    let downloads_dir = shared.downloads_dir();
    let placeholder_staging_dir =
        downloads_dir.join(crate::transfer::INCOMING_STAGING_DIR).join("localsend").join(&session_id);

    let mut sorted_files: Vec<FileDto> = req.files.into_values().collect();
    sorted_files.sort_by(|a, b| a.file_name.cmp(&b.file_name).then_with(|| a.id.cmp(&b.id)));

    let mut specs = Vec::with_capacity(sorted_files.len());
    let mut tokens = HashMap::with_capacity(sorted_files.len());
    let mut names: Vec<String> = Vec::new();
    let mut total_bytes: u64 = 0;

    for (idx, dto) in sorted_files.into_iter().enumerate() {
        let (folder, safe_name) = split_localsend_file_name(&dto.file_name);
        if let Some(ref f) = folder {
            let top = f.split('/').next().unwrap_or(f);
            if !names.iter().any(|n| n == top) {
                names.push(top.to_owned());
            }
        } else {
            names.push(safe_name.clone());
        }
        total_bytes = total_bytes.saturating_add(dto.size);
        let token = format!("tok_{}", random_token());
        tokens.insert(dto.id.clone(), token.clone());
        specs.push(IncomingFileSpec {
            file_id: dto.id,
            token,
            safe_name,
            folder,
            size: dto.size,
            sha256: dto
                .sha256
                .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                .map(|h| h.to_ascii_lowercase()),
            part_path: placeholder_staging_dir.join(format!("{idx}.part")),
            uploaded: false,
            uploading: false,
        });
    }

    // Before approval (no disk writes yet): verify the destination drive has room.
    let dest_free = {
        let dir = downloads_dir.clone();
        tokio::task::spawn_blocking(move || crate::transfer::free_space(&dir)).await.ok().flatten()
    };
    if !crate::transfer::has_space_for_incoming(dest_free, dest_free, true, total_bytes) {
        let _ = write_http_response(stream, 507, "Insufficient Storage", None, &[]).await;
        return;
    }

    let transfer = Transfer {
        id: transfer_id.clone(),
        device: peer_id,
        direction: Direction::Incoming,
        names,
        files: specs.len(),
        total: total_bytes,
        done: 0,
        state: TransferState::Requested,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    };

    let cancel = CancellationToken::new();
    shared.register_transfer(&transfer_id, cancel.clone());
    let (approval_tx, approval_rx) = oneshot::channel::<bool>();
    shared
        .localsend
        .pending_approvals
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(transfer_id.clone(), approval_tx);

    shared.emit(NodeEvent::Transfer(transfer.clone()));

    let accepted = tokio::select! {
        _ = conn_cancel.cancelled() => false,
        _ = cancel.cancelled() => false,
        _ = tokio::time::sleep(APPROVAL_TIMEOUT) => false,
        res = approval_rx => res.unwrap_or(false),
    };

    shared.localsend.pending_approvals.lock().unwrap_or_else(|e| e.into_inner()).remove(&transfer_id);

    if !accepted {
        shared.unregister_transfer(&transfer_id);
        let mut cancelled = transfer;
        cancelled.state = TransferState::Cancelled;
        shared.emit(NodeEvent::Transfer(cancelled));
        let _ = write_http_response(stream, 403, "Forbidden", None, &[]).await;
        return;
    }

    let staging = {
        let save_to = downloads_dir.clone();
        let fallback = shared.incoming_dir();
        let sid = session_id.clone();
        tokio::task::spawn_blocking(move || {
            crate::transfer::choose_incoming_staging(&save_to, &fallback, "localsend", &sid)
        })
        .await
        .ok()
        .and_then(std::result::Result::ok)
    };
    let Some(staging) = staging else {
        shared.unregister_transfer(&transfer_id);
        let mut failed = transfer;
        failed.state = upload_failed("cannot create staging directory");
        shared.emit(NodeEvent::Transfer(failed));
        let _ = write_http_response(stream, 500, "Internal Server Error", None, &[]).await;
        return;
    };
    let staging_dir = staging.dir;
    if !staging.on_destination {
        let staging_free = {
            let dir = staging_dir.clone();
            tokio::task::spawn_blocking(move || crate::transfer::free_space(&dir)).await.ok().flatten()
        };
        if !crate::transfer::has_space_for_incoming(staging_free, dest_free, false, total_bytes) {
            let dir = staging_dir.clone();
            let _ = tokio::task::spawn_blocking(move || crate::transfer::remove_incoming_staging(&dir)).await;
            shared.unregister_transfer(&transfer_id);
            let mut failed = transfer;
            failed.state = TransferState::Failed(TransferFailure::NoSpace);
            shared.emit(NodeEvent::Transfer(failed));
            let _ = write_http_response(stream, 507, "Insufficient Storage", None, &[]).await;
            return;
        }
    }
    for (idx, spec) in specs.iter_mut().enumerate() {
        spec.part_path = staging_dir.join(format!("{idx}.part"));
    }

    let mut running_transfer = transfer;
    running_transfer.state = TransferState::Running;
    shared.emit(NodeEvent::Transfer(running_transfer.clone()));

    let session = Arc::new(Mutex::new(UploadSession {
        transfer: running_transfer,
        peer_name: alias,
        staging_dir,
        downloads_dir,
        files: specs,
        folder_roots: HashMap::new(),
        saved_items: Vec::new(),
        cancel: cancel.clone(),
        last_progress: Instant::now() - PROGRESS_EVERY,
        last_activity: Instant::now(),
        peer_ip: remote_addr.ip().to_canonical(),
    }));
    shared
        .localsend
        .sessions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(session_id.clone(), session.clone());
    watch_session(shared, session_id.clone(), session);

    let resp = PrepareUploadResponseDto { session_id, files: tokens };
    let resp_body = serde_json::to_vec(&resp).unwrap_or_default();
    let _ = write_http_response(stream, 200, "OK", Some("application/json"), &resp_body).await;
}

async fn handle_upload(
    shared: &Arc<Shared>,
    stream: &mut ServerStream,
    head: &HttpHead,
    query: &str,
    remote_addr: SocketAddr,
) {
    let params = parse_query(query);
    let (Some(session_id), Some(file_id), Some(token)) =
        (params.get("sessionId").cloned(), params.get("fileId").cloned(), params.get("token").cloned())
    else {
        let _ = write_http_response(stream, 400, "Bad Request", None, &[]).await;
        return;
    };

    shared.localsend.sweep_idle_sessions(shared);
    let Some(session_arc) =
        shared.localsend.sessions.lock().unwrap_or_else(|e| e.into_inner()).get(&session_id).cloned()
    else {
        let _ = write_http_response(stream, 404, "Not Found", None, &[]).await;
        return;
    };

    let lookup = session_arc.lock().unwrap_or_else(|e| e.into_inner()).claim_upload(
        remote_addr.ip(),
        &file_id,
        &token,
    );

    let (spec_idx, part_path, expected_size, expected_sha256, cancel, transfer_id) = match lookup {
        UploadLookup::NotFound => {
            let _ = write_http_response(stream, 404, "Not Found", None, &[]).await;
            return;
        }
        UploadLookup::Forbidden => {
            let _ = write_http_response(stream, 403, "Forbidden", None, &[]).await;
            return;
        }
        UploadLookup::Found(idx, p, sz, sha, c, tid) => (idx, p, sz, sha, c, tid),
    };

    let part_for_open = part_path.clone();
    let Ok(Ok(std_out)) =
        tokio::task::spawn_blocking(move || crate::transfer::open_safe_part_file(&part_for_open, true)).await
    else {
        session_arc.lock().unwrap_or_else(|e| e.into_inner()).files[spec_idx].uploading = false;
        let _ = write_http_response(stream, 500, "Internal Server Error", None, &[]).await;
        return;
    };
    let mut out = tokio::fs::File::from_std(std_out);

    let stream_res = stream_body_to_file(stream, head, &mut out, expected_size, &cancel, |delta| {
        let mut guard = session_arc.lock().unwrap_or_else(|e| e.into_inner());
        guard.last_activity = Instant::now();
        guard.transfer.done = guard.transfer.done.saturating_add(delta);
        if guard.last_progress.elapsed() >= PROGRESS_EVERY {
            guard.last_progress = Instant::now();
            shared.emit(NodeEvent::Transfer(guard.transfer.clone()));
        }
    })
    .await;

    // A write that fails late shows up here, before the sender hears it arrived.
    let stream_res = match stream_res {
        Ok(()) => match out.flush().await {
            Ok(()) => Ok(()),
            Err(e) => Err(upload_failed(&format!("can't write: {}", e.kind()))),
        },
        Err(state) => Err(state),
    };
    drop(out);

    let stream_res = match (stream_res, expected_sha256) {
        (Ok(()), Some(expected)) => {
            let path = part_path.clone();
            let actual = tokio::task::spawn_blocking(move || sha256_file_hex(&path)).await;
            if matches!(actual, Ok(Ok(ref h)) if *h == expected) {
                Ok(())
            } else {
                Err(TransferState::Failed(TransferFailure::Integrity))
            }
        }
        (res, _) => res,
    };

    if let Err(err_state) = stream_res {
        // Cancelled or ended meanwhile: whoever took it out of the map ends it.
        let removed = shared.localsend.sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(&session_id);
        if let Some(session) = removed {
            let shared_ref = shared.clone();
            let _ = tokio::task::spawn_blocking(move || end_session(&shared_ref, &session, err_state)).await;
        }
        let _ = write_http_response(stream, 500, "Upload Interrupted", None, &[]).await;
        return;
    }

    // Move completed part file into downloads_dir.
    let finalize_res = finalize_uploaded_file(&session_arc, spec_idx).await;
    if finalize_res.is_err() {
        // Remove the failed regular part file so a retry can create a fresh one safely.
        let part_to_remove = part_path.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(meta) = std::fs::symlink_metadata(&part_to_remove)
                && meta.is_file()
                && !crate::transfer::is_symlink_or_redirect_path(&part_to_remove, &meta)
            {
                let _ = std::fs::remove_file(&part_to_remove);
            }
        })
        .await;
        {
            let mut guard = session_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.files[spec_idx].uploading = false;
            guard.transfer.done = guard.transfer.done.saturating_sub(expected_size);
        }
        let _ = write_http_response(stream, 500, "Internal Server Error", None, &[]).await;
        return;
    }

    // Check if all files in this session are complete. Taking it out of the
    // session map claims its end: a cancel that got there first stays a cancel.
    let finished = {
        let mut sessions = shared.localsend.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let all_uploaded =
            session_arc.lock().unwrap_or_else(|e| e.into_inner()).files.iter().all(|f| f.uploaded);
        let claimed = all_uploaded && sessions.remove(&session_id).is_some();
        drop(sessions);
        let mut guard = session_arc.lock().unwrap_or_else(|e| e.into_inner());
        if claimed {
            let saved = guard.saved_items.clone();
            guard.transfer.done = guard.transfer.total;
            guard.transfer.state = TransferState::Done { saved: saved.clone() };
            Some((
                guard.transfer.clone(),
                guard.peer_name.clone(),
                guard.staging_dir.clone(),
                saved,
                guard.files.len(),
                guard.files.iter().any(|f| f.folder.is_some()),
            ))
        } else {
            None
        }
    };

    if let Some((done_transfer, peer_name, staging_dir, saved, file_count, has_folder)) = finished {
        shared.unregister_transfer(&transfer_id);
        // Lets the session's watcher go; the session is no longer in the map.
        cancel.cancel();
        let dir = staging_dir.clone();
        let _ = tokio::task::spawn_blocking(move || crate::transfer::remove_incoming_staging(&dir)).await;
        let detail = if has_folder {
            match file_count {
                1 => "Folder · 1 file (LocalSend)".into(),
                n => format!("Folder · {n} files (LocalSend)"),
            }
        } else {
            match file_count {
                1 => "File (LocalSend)".into(),
                n => format!("{n} files (LocalSend)"),
            }
        };
        let target = saved.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n");
        let _ = shared.record_timeline(NewTimelineEntry {
            kind: TimelineKind::File,
            device_id: done_transfer.device,
            device_name: peer_name,
            incoming: true,
            timestamp: crate::now_unix(),
            title: transfer_timeline_title(&done_transfer.names),
            detail,
            target,
            size_bytes: done_transfer.total,
            duration_secs: 0,
            ref_id: Some(done_transfer.id.clone()),
        });
        shared.emit(NodeEvent::Transfer(done_transfer));
    }

    let _ = write_http_response(stream, 200, "OK", None, &[]).await;
}

async fn finalize_uploaded_file(
    session_arc: &Arc<Mutex<UploadSession>>,
    spec_idx: usize,
) -> std::io::Result<()> {
    let session_arc = session_arc.clone();
    tokio::task::spawn_blocking(move || {
        // Saves finishing at once, here or elsewhere, could pick the same
        // free name.
        let _saving = crate::transfer::saving();
        let mut guard = session_arc.lock().unwrap_or_else(|e| e.into_inner());
        let downloads_dir = guard.downloads_dir.clone();
        fs::create_dir_all(&downloads_dir)?;
        // Cancelled meanwhile: nothing more is saved. Checked under the same
        // lock that ending the session takes, so it's one or the other.
        if guard.cancel.is_cancelled() {
            return Err(std::io::Error::new(ErrorKind::Interrupted, "the transfer was cancelled"));
        }
        let folder = guard.files[spec_idx].folder.clone();
        let safe_name = guard.files[spec_idx].safe_name.clone();
        let part_path = guard.files[spec_idx].part_path.clone();

        let target_dir = match folder.as_deref() {
            None => downloads_dir.clone(),
            Some(f) => {
                let mut segments = f.split('/').map(storable_name);
                let top = segments.next().unwrap_or_else(|| "Folder".into());
                let mut at = match guard.folder_roots.get(&top) {
                    Some(existing) => existing.clone(),
                    None => {
                        let root = unique_path(&downloads_dir, &top);
                        fs::create_dir_all(&root)?;
                        guard.folder_roots.insert(top, root.clone());
                        guard.saved_items.push(root.clone());
                        root
                    }
                };
                at.extend(segments);
                fs::create_dir_all(&at)?;
                at
            }
        };

        let dest = unique_path(&target_dir, &storable_name(&safe_name));
        // A copy that fails partway (another volume) leaves nothing behind.
        crate::transfer::move_file(&part_path, &dest)?;
        crate::transfer::mark_from_elsewhere(&dest);
        if folder.is_none() {
            guard.saved_items.push(dest);
        }
        guard.files[spec_idx].uploaded = true;
        guard.files[spec_idx].uploading = false;
        Ok(())
    })
    .await
    .map_err(std::io::Error::other)?
}

async fn handle_cancel(
    shared: &Arc<Shared>,
    stream: &mut ServerStream,
    query: &str,
    remote_addr: SocketAddr,
) {
    let params = parse_query(query);
    let removed = params.get("sessionId").and_then(|session_id| {
        let mut sessions = shared.localsend.sessions.lock().unwrap_or_else(|e| e.into_inner());
        // Only the sender cancels its session. Anyone else gets the same
        // answer, so it doesn't learn which sessions exist.
        let from_sender = sessions
            .get(session_id)
            .is_some_and(|s| s.lock().unwrap_or_else(|e| e.into_inner()).is_from_sender(remote_addr.ip()));
        if from_sender { sessions.remove(session_id) } else { None }
    });
    if let Some(session_arc) = removed {
        let shared_ref = shared.clone();
        let _ = tokio::task::spawn_blocking(move || {
            end_session(&shared_ref, &session_arc, TransferState::Cancelled)
        })
        .await;
    }
    let _ = write_http_response(stream, 200, "OK", None, &[]).await;
}

// ---- Client (Outgoing file transfer to a LocalSendPeer) ----

enum OutgoingLocalSendSource {
    Path(PathBuf),
    File(tokio::fs::File),
    Uri(String),
}

struct OutgoingLocalSendFile {
    file_id: String,
    file_name: String,
    folder: Option<String>,
    size: u64,
    source: OutgoingLocalSendSource,
}

pub(crate) async fn send_files(
    shared: &Arc<Shared>,
    peer_id: DeviceId,
    files: Vec<OutgoingFile>,
) -> Result<String> {
    let Some(peer) = shared.localsend.peer(&peer_id) else {
        return Err(Error::NotPaired);
    };
    let mut opened = Vec::with_capacity(files.len());
    let mut source_targets: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut total_bytes: u64 = 0;

    for (idx, file) in files.into_iter().enumerate() {
        let (size, source) = match file.source {
            FileSource::Path(path) => {
                let target = outgoing_target_path(&path, file.folder.as_deref());
                if !source_targets.contains(&target) {
                    source_targets.push(target);
                }
                let path_for_meta = path.clone();
                let size = tokio::task::spawn_blocking(move || -> std::io::Result<u64> {
                    let f = std::fs::File::open(&path_for_meta)?;
                    Ok(f.metadata()?.len())
                })
                .await
                .map_err(|e| Error::Internal(e.to_string()))??;
                (size, OutgoingLocalSendSource::Path(path))
            }
            FileSource::File(handle) => {
                let (handle, size) =
                    tokio::task::spawn_blocking(move || -> std::io::Result<(std::fs::File, u64)> {
                        let len = handle.metadata()?.len();
                        Ok((handle, len))
                    })
                    .await
                    .map_err(|e| Error::Internal(e.to_string()))??;
                (size, OutgoingLocalSendSource::File(tokio::fs::File::from_std(handle)))
            }
            FileSource::Uri(uri) => {
                if file.folder.is_none() && !source_targets.contains(&uri) {
                    source_targets.push(uri.clone());
                }
                let platform = shared.platform.clone();
                let uri_for_meta = uri.clone();
                let size = tokio::task::spawn_blocking(move || -> std::io::Result<u64> {
                    let f = platform
                        .open_uri(&uri_for_meta)
                        .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, e))?;
                    Ok(f.metadata()?.len())
                })
                .await
                .map_err(|e| Error::Internal(e.to_string()))??;
                (size, OutgoingLocalSendSource::Uri(uri))
            }
        };
        let clean_name = safe_file_name(&file.name);
        let wire_name = match file.folder.as_deref() {
            Some(folder) => {
                let top = folder.split('/').next().unwrap_or(folder);
                if !names.iter().any(|n| n == top) {
                    names.push(top.to_owned());
                }
                format!("{folder}/{clean_name}")
            }
            None => {
                names.push(clean_name.clone());
                clean_name.clone()
            }
        };
        total_bytes = total_bytes.saturating_add(size);
        opened.push(OutgoingLocalSendFile {
            file_id: format!("f_{idx}"),
            file_name: wire_name,
            folder: file.folder,
            size,
            source,
        });
    }

    let transfer_id = format!("ls_{}", random_token());
    let transfer = Transfer {
        id: transfer_id.clone(),
        device: peer_id,
        direction: Direction::Outgoing,
        names,
        files: opened.len(),
        total: total_bytes,
        done: 0,
        state: TransferState::Waiting,
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: false,
    };

    let cancel = CancellationToken::new();
    shared.register_transfer(&transfer_id, cancel.clone());
    shared.emit(NodeEvent::Transfer(transfer.clone()));

    let shared_clone = shared.clone();
    tokio::spawn(async move {
        let has_folder = opened.iter().any(|f| f.folder.is_some());
        let file_count = opened.len();
        let tl_target = source_targets.join("\n");
        let outcome = run_outgoing_transfer(&shared_clone, &peer, opened, &transfer, &cancel).await;
        let mut final_transfer = transfer;
        match outcome {
            Ok(()) => {
                final_transfer.done = final_transfer.total;
                final_transfer.state = TransferState::Done { saved: Vec::new() };
                let detail = if has_folder {
                    match file_count {
                        1 => "Folder · 1 file (LocalSend)".into(),
                        n => format!("Folder · {n} files (LocalSend)"),
                    }
                } else {
                    match file_count {
                        1 => "File (LocalSend)".into(),
                        n => format!("{n} files (LocalSend)"),
                    }
                };
                let _ = shared_clone.record_timeline(NewTimelineEntry {
                    kind: TimelineKind::File,
                    device_id: peer.id,
                    device_name: peer.alias.clone(),
                    incoming: false,
                    timestamp: crate::now_unix(),
                    title: transfer_timeline_title(&final_transfer.names),
                    detail,
                    target: tl_target,
                    size_bytes: final_transfer.total,
                    duration_secs: 0,
                    ref_id: Some(final_transfer.id.clone()),
                });
            }
            Err(state) => {
                final_transfer.state = state;
            }
        }
        shared_clone.emit(NodeEvent::Transfer(final_transfer.clone()));
        shared_clone.unregister_transfer(&final_transfer.id);
    });

    Ok(transfer_id)
}

async fn run_outgoing_transfer(
    shared: &Arc<Shared>,
    peer: &LocalSendPeer,
    mut files: Vec<OutgoingLocalSendFile>,
    initial_transfer: &Transfer,
    cancel: &CancellationToken,
) -> std::result::Result<(), TransferState> {
    let use_tls = !peer.protocol.eq_ignore_ascii_case("http");
    let mut files_map = HashMap::with_capacity(files.len());
    for f in &files {
        files_map.insert(
            f.file_id.clone(),
            FileDto {
                id: f.file_id.clone(),
                file_name: f.file_name.clone(),
                size: f.size,
                file_type: guess_mime(&f.file_name).into(),
                sha256: None,
                preview: None,
            },
        );
    }
    let prepare_req = PrepareUploadRequestDto { info: build_our_info_dto(shared), files: files_map };
    let prepare_body = serde_json::to_vec(&prepare_req)
        .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?;

    let mut prep_stream = tokio::select! {
        _ = cancel.cancelled() => return Err(TransferState::Cancelled),
        res = connect_peer_stream(shared, &peer.ip, peer.port, use_tls, Some(&peer.fingerprint)) => {
            res.map_err(|_| TransferState::Failed(TransferFailure::Unreachable))?
        }
    };

    let host_header = format!("{}:{}", peer.ip, peer.port);
    if write_http_request(
        &mut prep_stream,
        "POST",
        "/api/localsend/v2/prepare-upload",
        &host_header,
        Some("application/json"),
        &prepare_body,
    )
    .await
    .is_err()
    {
        return Err(TransferState::Failed(TransferFailure::Unreachable));
    }

    let prep_resp = tokio::select! {
        _ = cancel.cancelled() => return Err(TransferState::Cancelled),
        res = tokio::time::timeout(APPROVAL_TIMEOUT, read_http_response(&mut prep_stream)) => {
            match res {
                Ok(Ok(r)) => r,
                _ => return Err(TransferState::Failed(TransferFailure::Denied)),
            }
        }
    };
    drop(prep_stream);

    if prep_resp.status == 204 {
        return Ok(());
    }
    if prep_resp.status == 403 || prep_resp.status == 401 {
        return Err(TransferState::Failed(TransferFailure::Denied));
    }
    if !(200..300).contains(&prep_resp.status) {
        return Err(TransferState::Failed(TransferFailure::Other(format!(
            "LocalSend prepare-upload status {}",
            prep_resp.status
        ))));
    }

    let prep: PrepareUploadResponseDto = serde_json::from_slice(&prep_resp.body).map_err(|_| {
        TransferState::Failed(TransferFailure::Other("invalid prepare-upload response".into()))
    })?;

    let mut progress_transfer = initial_transfer.clone();
    progress_transfer.state = TransferState::Running;
    shared.emit(NodeEvent::Transfer(progress_transfer.clone()));
    let mut last_emit = Instant::now();

    for f in &mut files {
        let Some(token) = prep.files.get(&f.file_id) else {
            continue;
        };
        let mut up_stream = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = send_cancel_request(shared, peer, use_tls, &prep.session_id).await;
                return Err(TransferState::Cancelled);
            }
            res = connect_peer_stream(shared, &peer.ip, peer.port, use_tls, Some(&peer.fingerprint)) => {
                res.map_err(|_| TransferState::Failed(TransferFailure::Unreachable))?
            }
        };

        let path = format!(
            "/api/localsend/v2/upload?sessionId={}&fileId={}&token={}",
            crate::percent_encode(&prep.session_id),
            crate::percent_encode(&f.file_id),
            crate::percent_encode(token),
        );
        let head = format!(
            "POST {path} HTTP/1.1\r\nHost: {host_header}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            f.size
        );
        if up_stream.write_all(head.as_bytes()).await.is_err() {
            return Err(TransferState::Failed(TransferFailure::Other("upload header write failed".into())));
        }

        let mut opened_path_file;
        let reader: &mut tokio::fs::File = match &mut f.source {
            OutgoingLocalSendSource::Path(path) => {
                opened_path_file = tokio::fs::File::open(path)
                    .await
                    .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?;
                &mut opened_path_file
            }
            OutgoingLocalSendSource::File(file) => file,
            OutgoingLocalSendSource::Uri(uri) => {
                let platform = shared.platform.clone();
                let uri_owned = uri.clone();
                let std_file = tokio::task::spawn_blocking(move || platform.open_uri(&uri_owned))
                    .await
                    .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?
                    .map_err(|e| TransferState::Failed(TransferFailure::Other(e)))?;
                opened_path_file = tokio::fs::File::from_std(std_file);
                &mut opened_path_file
            }
        };
        let mut remaining = f.size;
        let mut buf = vec![0u8; UPLOAD_CHUNK];
        while remaining > 0 {
            let to_read = UPLOAD_CHUNK.min(remaining as usize);
            let n = tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = send_cancel_request(shared, peer, use_tls, &prep.session_id).await;
                    return Err(TransferState::Cancelled);
                }
                r = reader.read(&mut buf[..to_read]) => {
                    r.map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?
                }
            };
            if n == 0 {
                return Err(TransferState::Failed(TransferFailure::Other("file ended early".into())));
            }
            let write_res = tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = send_cancel_request(shared, peer, use_tls, &prep.session_id).await;
                    return Err(TransferState::Cancelled);
                }
                w = up_stream.write_all(&buf[..n]) => w,
            };
            if write_res.is_err() {
                return Err(TransferState::Failed(TransferFailure::Other("upload write failed".into())));
            }
            remaining -= n as u64;
            progress_transfer.done = progress_transfer.done.saturating_add(n as u64);
            if last_emit.elapsed() >= PROGRESS_EVERY {
                last_emit = Instant::now();
                shared.emit(NodeEvent::Transfer(progress_transfer.clone()));
            }
        }
        let _ = up_stream.flush().await;
        let up_resp = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = send_cancel_request(shared, peer, use_tls, &prep.session_id).await;
                return Err(TransferState::Cancelled);
            }
            r = tokio::time::timeout(IO_TIMEOUT, read_http_response(&mut up_stream)) => {
                match r {
                    Ok(Ok(resp)) => resp,
                    _ => return Err(TransferState::Failed(TransferFailure::Other("upload response timed out".into()))),
                }
            }
        };
        if !(200..300).contains(&up_resp.status) {
            return Err(TransferState::Failed(TransferFailure::Other(format!(
                "upload failed with HTTP {}",
                up_resp.status
            ))));
        }
    }

    Ok(())
}

async fn send_cancel_request(shared: &Arc<Shared>, peer: &LocalSendPeer, use_tls: bool, session_id: &str) {
    let Ok(mut stream) =
        connect_peer_stream(shared, &peer.ip, peer.port, use_tls, Some(&peer.fingerprint)).await
    else {
        return;
    };
    let path = format!("/api/localsend/v2/cancel?sessionId={}", crate::percent_encode(session_id));
    let _ = write_http_request(&mut stream, "POST", &path, &format!("{}:{}", peer.ip, peer.port), None, &[])
        .await;
}

enum ClientStream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl ClientStream {
    /// Whether the peer's TLS certificate has this LocalSend fingerprint.
    fn has_fingerprint(&self, expected: &str) -> bool {
        self.peer_fingerprint().is_some_and(|fp| fp.eq_ignore_ascii_case(expected.trim()))
    }

    /// The hex SHA-256 of the peer's TLS certificate (its LocalSend fingerprint).
    fn peer_fingerprint(&self) -> Option<String> {
        match self {
            ClientStream::Plain(_) => None,
            ClientStream::Tls(s) => {
                s.get_ref().1.peer_certificates()?.first().map(|cert| cert_fingerprint(cert.as_ref()))
            }
        }
    }
}

/// A LocalSend fingerprint: the lowercase hex SHA-256 of a certificate's DER bytes.
fn cert_fingerprint(der: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(der))
}

impl AsyncRead for ClientStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            ClientStream::Plain(s) => std::pin::Pin::new(s).poll_read(cx, buf),
            ClientStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for ClientStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match &mut *self {
            ClientStream::Plain(s) => std::pin::Pin::new(s).poll_write(cx, buf),
            ClientStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_write(cx, buf),
        }
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            ClientStream::Plain(s) => std::pin::Pin::new(s).poll_flush(cx),
            ClientStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_flush(cx),
        }
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            ClientStream::Plain(s) => std::pin::Pin::new(s).poll_shutdown(cx),
            ClientStream::Tls(s) => std::pin::Pin::new(&mut **s).poll_shutdown(cx),
        }
    }
}

/// Connects to a LocalSend peer. Over HTTPS, with `expected_fingerprint`, the
/// peer's certificate must have that fingerprint: anyone on the network can
/// announce a known device's fingerprint with their own address.
async fn connect_peer_stream(
    shared: &Shared,
    host: &str,
    port: u16,
    use_tls: bool,
    expected_fingerprint: Option<&str>,
) -> Result<ClientStream> {
    let addr = format!("{host}:{port}");
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&addr))
        .await
        .map_err(|_| Error::Offline)?
        .map_err(|_| Error::Offline)?;
    if use_tls {
        let connector = TlsConnector::from(shared.localsend.client_tls.clone());
        let Ok(server_name) = ServerName::try_from("localsend.org") else {
            return Err(Error::Internal("invalid server name".into()));
        };
        let tls = tokio::time::timeout(CONNECT_TIMEOUT, connector.connect(server_name, tcp))
            .await
            .map_err(|_| Error::Offline)?
            .map_err(|_| Error::Offline)?;
        let stream = ClientStream::Tls(Box::new(tls));
        if let Some(expected) = expected_fingerprint
            && !stream.has_fingerprint(expected)
        {
            tracing::warn!(%host, port, "LocalSend peer's certificate doesn't match its fingerprint");
            return Err(Error::Offline);
        }
        Ok(stream)
    } else {
        Ok(ClientStream::Plain(tcp))
    }
}

// ---- Minimal HTTP/1.1 reader/writer ----

struct HttpHead {
    method: String,
    target: String,
    content_length: Option<u64>,
    chunked: bool,
    prefetched_body: Vec<u8>,
}

struct HttpResponse {
    status: u16,
    body: Vec<u8>,
}

async fn read_http_head<S: AsyncRead + Unpin>(stream: &mut S) -> std::io::Result<HttpHead> {
    let mut buf = Vec::with_capacity(2048);
    let mut temp = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err(std::io::Error::new(ErrorKind::InvalidData, "HTTP header too large"));
        }
        let n = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut temp))
            .await
            .map_err(|_| std::io::Error::new(ErrorKind::TimedOut, "HTTP header read timed out"))??;
        if n == 0 {
            return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "EOF reading HTTP header"));
        }
        buf.extend_from_slice(&temp[..n]);
    };

    let prefetched_body = buf.split_off(header_end + 4);
    let header_str = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = header_str.split("\r\n");
    let first_line = lines.next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_uppercase();
    let target = parts.next().unwrap_or("/").to_owned();

    let mut content_length = None;
    let mut chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let k_lower = k.trim().to_ascii_lowercase();
            let v_trim = v.trim();
            if k_lower == "content-length" {
                content_length = v_trim.parse::<u64>().ok();
            } else if k_lower == "transfer-encoding" && v_trim.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
        }
    }

    Ok(HttpHead { method, target, content_length, chunked, prefetched_body })
}

async fn read_http_body<S: AsyncRead + Unpin>(stream: &mut S, head: &HttpHead) -> std::io::Result<Vec<u8>> {
    if head.chunked {
        return read_chunked_vec(stream, &head.prefetched_body, MAX_JSON_BODY_BYTES).await;
    }
    let expected_u64 = head.content_length.unwrap_or(0);
    if expected_u64 > MAX_JSON_BODY_BYTES as u64 {
        return Err(std::io::Error::new(ErrorKind::InvalidData, "HTTP JSON body too large"));
    }
    let expected = expected_u64 as usize;
    let mut out = Vec::with_capacity(expected.min(16 * 1024));
    let take_pre = head.prefetched_body.len().min(expected);
    out.extend_from_slice(&head.prefetched_body[..take_pre]);
    while out.len() < expected {
        let mut chunk = vec![0u8; (expected - out.len()).min(16 * 1024)];
        let n = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut chunk))
            .await
            .map_err(|_| std::io::Error::new(ErrorKind::TimedOut, "HTTP body read timed out"))??;
        if n == 0 {
            return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "unexpected EOF"));
        }
        out.extend_from_slice(&chunk[..n]);
    }
    Ok(out)
}

/// A request's JSON body, which must arrive within [`REQUEST_DEADLINE`].
async fn read_request_body<S: AsyncRead + Unpin>(
    stream: &mut S,
    head: &HttpHead,
) -> std::io::Result<Vec<u8>> {
    tokio::time::timeout(REQUEST_DEADLINE, read_http_body(stream, head))
        .await
        .map_err(|_| std::io::Error::new(ErrorKind::TimedOut, "HTTP request took too long"))?
}

async fn read_chunked_vec<S: AsyncRead + Unpin>(
    stream: &mut S,
    prefetched: &[u8],
    max_bytes: usize,
) -> std::io::Result<Vec<u8>> {
    let mut buf = prefetched.to_vec();
    let mut out = Vec::new();
    loop {
        while find_crlf(&buf).is_none() {
            let mut tmp = [0u8; 4096];
            let n = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut tmp))
                .await
                .map_err(|_| std::io::Error::new(ErrorKind::TimedOut, "chunk header timeout"))??;
            if n == 0 {
                return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "unexpected EOF"));
            }
            buf.extend_from_slice(&tmp[..n]);
            if find_crlf(&buf).is_none() && buf.len() > MAX_CHUNK_LINE {
                return Err(std::io::Error::new(ErrorKind::InvalidData, "chunk size line too long"));
            }
        }
        let Some(line_end) = find_crlf(&buf) else {
            break;
        };
        let size_line = String::from_utf8_lossy(&buf[..line_end]);
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        let chunk_size = usize::from_str_radix(hex_part, 16)
            .map_err(|_| std::io::Error::new(ErrorKind::InvalidData, "invalid chunk size"))?;
        buf.drain(..line_end + 2);
        if chunk_size == 0 {
            break;
        }
        if out.len().saturating_add(chunk_size) > max_bytes {
            return Err(std::io::Error::new(ErrorKind::InvalidData, "chunked body too large"));
        }
        while buf.len() < chunk_size + 2 {
            let mut tmp = [0u8; 8192];
            let n = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut tmp))
                .await
                .map_err(|_| std::io::Error::new(ErrorKind::TimedOut, "chunk data timeout"))??;
            if n == 0 {
                return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "unexpected EOF"));
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        if &buf[chunk_size..chunk_size + 2] != b"\r\n" {
            return Err(std::io::Error::new(ErrorKind::InvalidData, "invalid chunk trailer"));
        }
        out.extend_from_slice(&buf[..chunk_size]);
        buf.drain(..chunk_size + 2);
    }
    Ok(out)
}

fn upload_failed(reason: &str) -> TransferState {
    TransferState::Failed(TransferFailure::Other(reason.into()))
}

/// The lowercase hex SHA-256 of a file.
fn sha256_file_hex(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(data_encoding::HEXLOWER.encode(&hasher.finalize()))
}

async fn stream_body_to_file<S, F>(
    stream: &mut S,
    head: &HttpHead,
    out: &mut tokio::fs::File,
    expected_size: u64,
    cancel: &CancellationToken,
    mut on_progress: F,
) -> std::result::Result<(), TransferState>
where
    S: AsyncRead + Unpin,
    F: FnMut(u64),
{
    // The body must be exactly the size the sender offered and the user
    // accepted: more could fill the disk, less is a broken file.
    if head.chunked {
        let mut buf = head.prefetched_body.clone();
        let mut scratch = Vec::new();
        let mut written: u64 = 0;
        loop {
            while find_crlf(&buf).is_none() {
                let mut tmp = [0u8; 8192];
                let n = tokio::select! {
                    _ = cancel.cancelled() => return Err(TransferState::Cancelled),
                    r = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut tmp)) => {
                        match r {
                            Ok(Ok(n)) => n,
                            _ => return Err(TransferState::Failed(TransferFailure::Other("upload read error".into()))),
                        }
                    }
                };
                if n == 0 {
                    return Err(upload_failed("upload stream ended early"));
                }
                buf.extend_from_slice(&tmp[..n]);
                if find_crlf(&buf).is_none() && buf.len() > MAX_CHUNK_LINE {
                    return Err(upload_failed("chunk size line too long"));
                }
            }
            let Some(line_end) = find_crlf(&buf) else {
                return Err(upload_failed("upload stream ended early"));
            };
            let size_line = String::from_utf8_lossy(&buf[..line_end]).into_owned();
            let hex_part = size_line.split(';').next().unwrap_or("").trim();
            let Ok(chunk_size) = usize::from_str_radix(hex_part, 16) else {
                return Err(TransferState::Failed(TransferFailure::Other("invalid chunk size".into())));
            };
            buf.drain(..line_end + 2);
            if chunk_size == 0 {
                return if written == expected_size {
                    Ok(())
                } else {
                    Err(upload_failed("upload is shorter than offered"))
                };
            }
            if written.saturating_add(chunk_size as u64) > expected_size {
                return Err(upload_failed("upload is larger than offered"));
            }
            written += chunk_size as u64;
            let mut left_in_chunk = chunk_size;
            while left_in_chunk > 0 {
                if !buf.is_empty() {
                    let take = buf.len().min(left_in_chunk);
                    out.write_all(&buf[..take])
                        .await
                        .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?;
                    buf.drain(..take);
                    left_in_chunk -= take;
                    on_progress(take as u64);
                } else {
                    let want = UPLOAD_CHUNK.min(left_in_chunk);
                    if scratch.len() < want {
                        scratch.resize(want, 0u8);
                    }
                    let n = tokio::select! {
                        _ = cancel.cancelled() => return Err(TransferState::Cancelled),
                        r = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut scratch[..want])) => {
                            match r {
                                Ok(Ok(n)) => n,
                                _ => return Err(TransferState::Failed(TransferFailure::Other("upload read error".into()))),
                            }
                        }
                    };
                    if n == 0 {
                        return Err(TransferState::Failed(TransferFailure::Other("unexpected EOF".into())));
                    }
                    out.write_all(&scratch[..n])
                        .await
                        .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?;
                    left_in_chunk -= n;
                    on_progress(n as u64);
                }
            }
            // Consume trailing \r\n after chunk data.
            while buf.len() < 2 {
                let mut tmp = [0u8; 16];
                let n = tokio::select! {
                    _ = cancel.cancelled() => return Err(TransferState::Cancelled),
                    r = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut tmp)) => {
                        match r {
                            Ok(Ok(n)) => n,
                            _ => return Err(TransferState::Failed(TransferFailure::Other("upload read error".into()))),
                        }
                    }
                };
                if n == 0 {
                    return Err(TransferState::Failed(TransferFailure::Other("unexpected EOF".into())));
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            if &buf[..2] != b"\r\n" {
                return Err(TransferState::Failed(TransferFailure::Other("invalid chunk trailer".into())));
            }
            buf.drain(..2);
        }
    } else {
        if head.content_length.is_some_and(|len| len != expected_size) {
            return Err(upload_failed("upload size doesn't match the offer"));
        }
        let mut remaining = expected_size;
        if !head.prefetched_body.is_empty() {
            let take = (head.prefetched_body.len() as u64).min(remaining) as usize;
            out.write_all(&head.prefetched_body[..take])
                .await
                .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?;
            remaining -= take as u64;
            on_progress(take as u64);
        }
        let mut buf = vec![0u8; UPLOAD_CHUNK];
        while remaining > 0 {
            let max_read = UPLOAD_CHUNK.min(remaining as usize);
            let n = tokio::select! {
                _ = cancel.cancelled() => return Err(TransferState::Cancelled),
                r = tokio::time::timeout(IO_TIMEOUT, stream.read(&mut buf[..max_read])) => {
                    match r {
                        Ok(Ok(n)) => n,
                        _ => return Err(TransferState::Failed(TransferFailure::Other("upload stream interrupted".into()))),
                    }
                }
            };
            if n == 0 {
                return Err(TransferState::Failed(TransferFailure::Other(
                    "upload stream ended early".into(),
                )));
            }
            out.write_all(&buf[..n])
                .await
                .map_err(|e| TransferState::Failed(TransferFailure::Other(e.to_string())))?;
            remaining -= n as u64;
            on_progress(n as u64);
        }
        Ok(())
    }
}

async fn write_http_request<S: AsyncWrite + Unpin>(
    stream: &mut S,
    method: &str,
    path: &str,
    host: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> Result<()> {
    let ct_header = content_type.map(|ct| format!("Content-Type: {ct}\r\n")).unwrap_or_default();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Nectarlink/0.1\r\n{ct_header}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(req.as_bytes()).await.map_err(|_| Error::Offline)?;
    if !body.is_empty() {
        stream.write_all(body).await.map_err(|_| Error::Offline)?;
    }
    stream.flush().await.map_err(|_| Error::Offline)?;
    Ok(())
}

async fn write_http_response<S: AsyncWrite + Unpin>(
    stream: &mut S,
    status: u16,
    reason: &str,
    content_type: Option<&str>,
    body: &[u8],
) -> std::io::Result<()> {
    let ct_header = content_type.map(|ct| format!("Content-Type: {ct}\r\n")).unwrap_or_default();
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\n{ct_header}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    if !body.is_empty() {
        stream.write_all(body).await?;
    }
    stream.flush().await
}

async fn read_http_response<S: AsyncRead + Unpin>(stream: &mut S) -> std::io::Result<HttpResponse> {
    let head = read_http_head(stream).await?;
    // For HTTP responses, `head.target` holds the status code (e.g. "200" in "HTTP/1.1 200 OK").
    let status = head.target.parse::<u16>().unwrap_or(500);
    let body = read_http_body(stream, &head).await?;
    Ok(HttpResponse { status, body })
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

/// Longest chunk-size line accepted (a size in hex, maybe extensions): before an
/// unauthenticated sender could grow it without end, one CRLF-less byte at a time.
const MAX_CHUNK_LINE: usize = 1024;

fn find_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(2).position(|w| w == b"\r\n")
}

fn parse_query(query: &str) -> HashMap<String, String> {
    url::form_urlencoded::parse(query.as_bytes()).into_owned().collect()
}

fn split_localsend_file_name(raw: &str) -> (Option<String>, String) {
    let normalized = raw.replace('\\', "/");
    let parts: Vec<&str> =
        normalized.split('/').map(str::trim).filter(|s| !s.is_empty() && *s != "." && *s != "..").collect();
    match parts.as_slice() {
        [] => (None, "file".into()),
        [single] => (None, safe_file_name(single)),
        [folders @ .., last] => {
            // As deep and as long as the protocol allows (files::MAX_FOLDER_DEPTH).
            let folder = folders
                .iter()
                .take(files::MAX_FOLDER_DEPTH)
                .map(|s| storable_name(&safe_file_name(s)))
                .collect::<Vec<_>>()
                .join("/");
            (Some(folder), safe_file_name(last))
        }
    }
}

fn guess_mime(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".pdf") {
        "application/pdf"
    } else if lower.ends_with(".txt") || lower.ends_with(".md") {
        "text/plain"
    } else if lower.ends_with(".mp4") {
        "video/mp4"
    } else if lower.ends_with(".mp3") {
        "audio/mpeg"
    } else {
        "application/octet-stream"
    }
}

fn random_token() -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..16).map(|_| ALPHABET[rand::random_range(0..ALPHABET.len())] as char).collect()
}

// ---- Multicast UDP socket setup ----

fn bind_multicast_socket(port: u16) -> std::io::Result<UdpSocket> {
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    let _ = sock.set_reuse_address(true);
    let _ = sock.set_broadcast(true);
    let _ = sock.set_multicast_loop_v4(true);
    let _ = sock.set_multicast_ttl_v4(255);
    sock.set_nonblocking(true)?;
    let bind_addr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port);
    sock.bind(&bind_addr.into())?;
    let _ = sock.join_multicast_v4(&LOCALSEND_MULTICAST_ADDR, &Ipv4Addr::UNSPECIFIED);
    for ip in local_ipv4_addrs() {
        let _ = sock.join_multicast_v4(&LOCALSEND_MULTICAST_ADDR, &ip);
    }
    let std_udp: std::net::UdpSocket = sock.into();
    UdpSocket::from_std(std_udp)
}

fn local_ipv4_addrs() -> Vec<Ipv4Addr> {
    let mut out = vec![Ipv4Addr::LOCALHOST];
    if let Ok(sock) = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        && sock.connect((Ipv4Addr::new(8, 8, 8, 8), 80)).is_ok()
        && let Ok(SocketAddr::V4(local)) = sock.local_addr()
        && !out.contains(local.ip())
    {
        out.push(*local.ip());
    }
    out
}

// ---- Self-signed X.509 v3 DER certificate & TLS configuration ----

fn decode_stored_identity(stored: &StoredLocalSendState) -> Option<LocalSendIdentity> {
    if stored.cert_der_hex.is_empty() || stored.key_pkcs8_hex.is_empty() {
        return None;
    }
    let cert_der = data_encoding::HEXLOWER.decode(stored.cert_der_hex.as_bytes()).ok()?;
    let key_pkcs8 = data_encoding::HEXLOWER.decode(stored.key_pkcs8_hex.as_bytes()).ok()?;
    if cert_der.is_empty() || key_pkcs8.is_empty() {
        return None;
    }
    let fingerprint = cert_fingerprint(&cert_der);
    let id = LocalSendIdentity { cert_der, key_pkcs8, fingerprint };
    // Verify the stored key/cert builds a valid rustls ServerConfig.
    build_server_tls_config(&id).ok()?;
    Some(id)
}

fn save_stored_state(
    data_dir: &Path,
    protector: &dyn KeyProtector,
    state: &StoredLocalSendState,
) -> Result<()> {
    fs::create_dir_all(data_dir)?;
    let plain = serde_json::to_vec(state).map_err(|e| Error::Internal(e.to_string()))?;
    let sealed = protector.protect(&plain)?;
    let path = data_dir.join(STATE_FILE);
    let tmp = path.with_extension("enc.tmp");
    fs::write(&tmp, &sealed)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

/// Generates an ECDSA P-256 PKCS#8 keypair and a self-signed X.509 v3 DER certificate
/// (`CN=LocalSend User`) using `ring`, returning the DER bytes and SHA-256 hex fingerprint.
pub(crate) fn generate_self_signed_identity() -> Result<LocalSendIdentity> {
    let rng = SystemRandom::new();
    let pkcs8_doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)
        .map_err(|_| Error::Internal("can't generate LocalSend ECDSA key".into()))?;
    let key_pkcs8 = pkcs8_doc.as_ref().to_vec();
    let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &key_pkcs8, &rng)
        .map_err(|_| Error::Internal("can't parse generated LocalSend ECDSA key".into()))?;

    let mut serial = [0u8; 16];
    rng.fill(&mut serial).map_err(|_| Error::Internal("RNG failure".into()))?;
    serial[0] &= 0x7F;
    if serial[0] == 0 {
        serial[0] = 1;
    }

    // ecdsa-with-SHA256 (1.2.840.10045.4.3.2)
    let sig_alg = der_seq(&[der_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02])]);
    // CN = LocalSend User (2.5.4.3)
    let cn_attr = der_seq(&[der_tlv(0x06, &[0x55, 0x04, 0x03]), der_tlv(0x0C, b"LocalSend User")]);
    let name = der_seq(&[der_tlv(0x31, &cn_attr)]);
    // Validity: 2024-01-01 to 2036-01-01
    let validity = der_seq(&[der_tlv(0x17, b"240101000000Z"), der_tlv(0x17, b"360101000000Z")]);
    // SubjectPublicKeyInfo: id-ecPublicKey (1.2.840.10045.2.1) + prime256v1 (1.2.840.10045.3.1.7)
    let spki_alg = der_seq(&[
        der_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01]),
        der_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07]),
    ]);
    let spki = der_seq(&[spki_alg, der_bit_string(key_pair.public_key().as_ref())]);

    let version = der_tlv(0xA0, &der_tlv(0x02, &[0x02]));
    let tbs =
        der_seq(&[version, der_tlv(0x02, &serial), sig_alg.clone(), name.clone(), validity, name, spki]);

    let signature =
        key_pair.sign(&rng, &tbs).map_err(|_| Error::Internal("can't sign LocalSend certificate".into()))?;
    let cert_der = der_seq(&[tbs, sig_alg, der_bit_string(signature.as_ref())]);
    let fingerprint = cert_fingerprint(&cert_der);

    Ok(LocalSendIdentity { cert_der, key_pkcs8, fingerprint })
}

fn der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let len = body.len();
    let mut out = Vec::with_capacity(4 + len);
    out.push(tag);
    if len < 128 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push((len & 0xFF) as u8);
    }
    out.extend_from_slice(body);
    out
}

fn der_seq(items: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = items.iter().map(Vec::len).sum();
    let mut body = Vec::with_capacity(total);
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x30, &body)
}

fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(1 + bytes.len());
    body.push(0x00); // 0 unused bits
    body.extend_from_slice(bytes);
    der_tlv(0x03, &body)
}

fn build_server_tls_config(identity: &LocalSendIdentity) -> Result<ServerConfig> {
    let provider = crate::tls::provider();
    let cert = CertificateDer::from(identity.cert_der.clone());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key_pkcs8.clone()));
    ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::Internal(e.to_string()))?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .map_err(|e| Error::Internal(e.to_string()))
}

fn build_client_tls_config() -> Result<ClientConfig> {
    let provider = crate::tls::provider();
    let verifier = Arc::new(LocalSendCertVerifier(provider.clone()));
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| Error::Internal(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(config)
}

/// Accepts self-signed X.509 certificates presented by LocalSend peers on the LAN
/// while still verifying the TLS 1.2 / 1.3 handshake signature with `ring`.
#[derive(Debug)]
struct LocalSendCertVerifier(pub(super) Arc<CryptoProvider>);

impl ServerCertVerifier for LocalSendCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::PlainKeyProtector;

    #[tokio::test]
    async fn self_signed_cert_completes_tls_handshake_and_matches_fingerprint() {
        let id = generate_self_signed_identity().unwrap();
        assert_eq!(id.fingerprint.len(), 64);

        let server_cfg = Arc::new(build_server_tls_config(&id).unwrap());
        let client_cfg = Arc::new(build_client_tls_config().unwrap());

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();

        let acceptor = TlsAcceptor::from(server_cfg);
        let server_task = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut tls = acceptor.accept(tcp).await.unwrap();
            let mut buf = [0u8; 4];
            tls.read_exact(&mut buf).await.unwrap();
            assert_eq!(&buf, b"ping");
            tls.write_all(b"pong").await.unwrap();
            tls.flush().await.unwrap();
        });

        let tcp = TcpStream::connect(addr).await.unwrap();
        let connector = TlsConnector::from(client_cfg);
        let domain = ServerName::try_from("localsend.org").unwrap();
        let client_tls = connector.connect(domain, tcp).await.unwrap();
        let mut client_tls = ClientStream::Tls(Box::new(client_tls));
        assert_eq!(client_tls.peer_fingerprint().as_deref(), Some(id.fingerprint.as_str()));
        assert!(client_tls.has_fingerprint(&id.fingerprint.to_ascii_uppercase()));
        // Another device's fingerprint, announced from this address, doesn't match.
        assert!(!client_tls.has_fingerprint(&"ab".repeat(32)));
        assert!(!client_tls.has_fingerprint(""));

        client_tls.write_all(b"ping").await.unwrap();
        let mut reply = [0u8; 4];
        client_tls.read_exact(&mut reply).await.unwrap();
        assert_eq!(&reply, b"pong");
        server_task.await.unwrap();
    }

    /// The key exchange a client with `client` gets from our server.
    async fn negotiated_group(client: ClientConfig) -> rustls::NamedGroup {
        let id = generate_self_signed_identity().unwrap();
        let acceptor = TlsAcceptor::from(Arc::new(build_server_tls_config(&id).unwrap()));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut tls = acceptor.accept(tcp).await.unwrap();
            tls.write_all(b"k").await.unwrap();
            tls.flush().await.unwrap();
        });
        let tcp = TcpStream::connect(addr).await.unwrap();
        let mut tls = TlsConnector::from(Arc::new(client))
            .connect(ServerName::try_from("localsend.org").unwrap(), tcp)
            .await
            .unwrap();
        let mut byte = [0u8; 1];
        tls.read_exact(&mut byte).await.unwrap();
        server.await.unwrap();
        tls.get_ref().1.negotiated_key_exchange_group().unwrap().name()
    }

    // Two NectarLinks agree on the hybrid post-quantum key exchange; another
    // LocalSend app without it still connects with a classical one.
    #[tokio::test]
    async fn localsend_prefers_the_hybrid_key_exchange_and_falls_back() {
        assert_eq!(
            negotiated_group(build_client_tls_config().unwrap()).await,
            rustls::NamedGroup::X25519MLKEM768
        );

        let mut classical = rustls::crypto::aws_lc_rs::default_provider();
        classical.kx_groups = vec![rustls::crypto::aws_lc_rs::kx_group::X25519];
        let classical = Arc::new(classical);
        let client = ClientConfig::builder_with_provider(classical.clone())
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(LocalSendCertVerifier(classical)))
            .with_no_client_auth();
        assert_eq!(negotiated_group(client).await, rustls::NamedGroup::X25519);
    }

    #[test]
    fn persists_identity_and_enabled_flag_encrypted_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let state1 =
            LocalSendState::open(dir.path(), Arc::new(PlainKeyProtector), LOCALSEND_DEFAULT_PORT).unwrap();
        assert!(!state1.enabled());
        let fp1 = state1.identity.fingerprint.clone();

        let state2 =
            LocalSendState::open(dir.path(), Arc::new(PlainKeyProtector), LOCALSEND_DEFAULT_PORT).unwrap();
        assert_eq!(state2.identity.fingerprint, fp1);
    }

    #[tokio::test]
    async fn fuzz_localsend_http_parser_and_dtos_10k() {
        let mut seed = 0x7F4A_7C15_9E37_79B9u64;
        let mut next_u64 = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };

        let mut buf = Vec::with_capacity(512);
        for i in 0..10_000usize {
            let len = (next_u64() as usize) % 256;
            buf.clear();
            for _ in 0..len {
                buf.push((next_u64() & 0xFF) as u8);
            }

            // Mix structured HTTP headers, chunked bodies, and JSON payloads with random bytes.
            match i % 6 {
                0 => {
                    let cl = next_u64() % 64;
                    let mut req = format!(
                        "POST /api/localsend/v2/prepare-upload?sessionId=abc&fileId=1 HTTP/1.1\r\nContent-Length: {cl}\r\n\r\n"
                    )
                    .into_bytes();
                    req.extend_from_slice(&buf);
                    buf = req;
                }
                1 => {
                    let chunk_len = buf.len().min(32);
                    let mut req = format!(
                        "POST /api/localsend/v2/upload HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{chunk_len:x};ext=1\r\n"
                    )
                    .into_bytes();
                    req.extend_from_slice(&buf[..chunk_len]);
                    req.extend_from_slice(b"\r\n0\r\n\r\n");
                    buf = req;
                }
                2 => {
                    // Ensure header terminator exists so read_http_head reaches header line parsing.
                    buf.extend_from_slice(b"\r\n\r\n");
                }
                _ => {}
            }

            let mut reader = buf.as_slice();
            if let Ok(head) = read_http_head(&mut reader).await {
                // Only read body if content_length is small or chunked, to keep 10k iterations fast.
                if head.chunked || head.content_length.unwrap_or(0) <= 4096 {
                    let _ = read_http_body(&mut reader, &head).await;
                }
            }

            let mut empty_stream: &[u8] = &[];
            let _ = read_chunked_vec(&mut empty_stream, &buf, 1024).await;

            // Fuzz DTO deserialization and path/query helpers.
            let _ = serde_json::from_slice::<MulticastDto>(&buf);
            let _ = serde_json::from_slice::<InfoDto>(&buf);
            let _ = serde_json::from_slice::<FileDto>(&buf);
            let _ = serde_json::from_slice::<PrepareUploadRequestDto>(&buf);
            let _ = serde_json::from_slice::<PrepareUploadResponseDto>(&buf);
            let _ = serde_json::from_slice::<StoredLocalSendState>(&buf);

            let s = String::from_utf8_lossy(&buf);
            let _ = parse_query(&s);
            let (folder, file_name) = split_localsend_file_name(&s);
            assert!(!file_name.is_empty());
            assert_ne!(file_name, ".");
            assert_ne!(file_name, "..");
            assert!(!file_name.contains('/') && !file_name.contains('\\'));
            if let Some(ref f) = folder {
                assert!(!f.split('/').any(|seg| seg.is_empty() || seg == "." || seg == ".."));
            }
            let _ = guess_mime(&file_name);
            let _ = peer_device_id(&s, "192.168.1.42", 53317);
        }
    }

    fn upload_head(content_length: Option<u64>, chunked: bool) -> HttpHead {
        HttpHead {
            method: "POST".into(),
            target: "/api/localsend/v2/upload".into(),
            content_length,
            chunked,
            prefetched_body: Vec::new(),
        }
    }

    /// Streams `body` for an offer of `offered` bytes; returns the result and what was saved.
    async fn stream_upload(
        head: HttpHead,
        body: &[u8],
        offered: u64,
    ) -> (Result<(), TransferState>, Vec<u8>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("0.part");
        let mut out = tokio::fs::File::create(&path).await.unwrap();
        let mut stream = body;
        let res =
            stream_body_to_file(&mut stream, &head, &mut out, offered, &CancellationToken::new(), |_| {})
                .await;
        out.flush().await.unwrap();
        drop(out);
        (res, std::fs::read(&path).unwrap())
    }

    #[tokio::test]
    async fn upload_must_match_the_offered_size() {
        let (res, saved) = stream_upload(upload_head(Some(5), false), b"hello", 5).await;
        assert!(res.is_ok());
        assert_eq!(saved, b"hello");

        // A Content-Length above (or below) what the user accepted is refused before anything is written.
        let (res, saved) = stream_upload(upload_head(Some(1 << 30), false), b"hello", 5).await;
        assert!(res.is_err());
        assert!(saved.is_empty());
        let (res, _) = stream_upload(upload_head(Some(3), false), b"hel", 5).await;
        assert!(res.is_err());

        // A body that ends early fails.
        let (res, _) = stream_upload(upload_head(None, false), b"hel", 5).await;
        assert!(res.is_err());
    }

    #[tokio::test]
    async fn chunked_upload_stops_each_read_at_the_current_chunk() {
        let mut body = Vec::new();
        let mut expected = Vec::new();
        for (len, byte) in [(UPLOAD_CHUNK * 2 + 1, b'a'), (9500, b'b'), (UPLOAD_CHUNK + 13, b'c')] {
            body.extend_from_slice(format!("{len:x}\r\n").as_bytes());
            body.resize(body.len() + len, byte);
            body.extend_from_slice(b"\r\n");
            expected.resize(expected.len() + len, byte);
        }
        body.extend_from_slice(b"0\r\n\r\n");
        let (result, saved) = stream_upload(upload_head(None, true), &body, expected.len() as u64).await;
        assert!(result.is_ok());
        assert_eq!(saved, expected);
    }

    #[tokio::test]
    async fn chunked_upload_must_match_the_offered_size() {
        let (res, saved) =
            stream_upload(upload_head(None, true), b"3\r\nhel\r\n2\r\nlo\r\n0\r\n\r\n", 5).await;
        assert!(res.is_ok());
        assert_eq!(saved, b"hello");

        // More than offered: refused at the chunk that goes over, before writing it.
        let (res, saved) =
            stream_upload(upload_head(None, true), b"5\r\nhello\r\n4\r\nmore\r\n0\r\n\r\n", 5).await;
        assert!(res.is_err());
        assert_eq!(saved, b"hello");

        // Less than offered, or no final chunk: a broken file, not a finished one.
        let (res, _) = stream_upload(upload_head(None, true), b"3\r\nhel\r\n0\r\n\r\n", 5).await;
        assert!(res.is_err());
        let (res, _) = stream_upload(upload_head(None, true), b"3\r\nhel\r\n", 5).await;
        assert!(res.is_err());

        // Corrupted chunk trailer (not \r\n) is rejected.
        let (res, _) = stream_upload(upload_head(None, true), b"3\r\nhelXX2\r\nlo\r\n0\r\n\r\n", 5).await;
        assert!(res.is_err());
        let mut empty: &[u8] = &[];
        assert!(read_chunked_vec(&mut empty, b"3\r\nhelXX0\r\n\r\n", 64).await.is_err());
        assert!(read_chunked_vec(&mut empty, b"5\r\nhel", 64).await.is_err());
        // A size line that never ends is refused once it's too long, not buffered on.
        let mut endless: &[u8] = &[b'a'; 64 * 1024];
        let err = read_chunked_vec(&mut endless, b"", 1 << 20).await.unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidData);
        assert!(read_http_body(&mut empty, &upload_head(Some(5), false)).await.is_err());
    }

    #[test]
    fn incoming_folders_are_capped_in_depth_and_name_length() {
        let deep = (0..50).map(|i| format!("d{i}")).collect::<Vec<_>>().join("/") + "/f.txt";
        let (folder, name) = split_localsend_file_name(&deep);
        assert_eq!(folder.unwrap().split('/').count(), files::MAX_FOLDER_DEPTH);
        assert_eq!(name, "f.txt");

        let long = format!("{}/f.txt", "x".repeat(400));
        let (folder, _) = split_localsend_file_name(&long);
        assert_eq!(folder.unwrap().len(), files::MAX_NAME_BYTES);
    }

    #[test]
    fn a_known_https_peer_isnt_moved_to_http() {
        let peer = |protocol: &str| LocalSendPeer {
            id: DeviceId([7; 32]),
            alias: "Laptop".into(),
            device_model: None,
            device_type: "desktop".into(),
            fingerprint: "fp".into(),
            ip: "192.168.1.5".into(),
            port: 53317,
            protocol: protocol.into(),
        };
        assert!(downgrades(Some(&peer("https")), &peer("http")));
        assert!(!downgrades(Some(&peer("http")), &peer("https")));
        assert!(!downgrades(Some(&peer("https")), &peer("https")));
        assert!(!downgrades(None, &peer("http")), "a new HTTP-only peer is fine");
    }

    fn listed_peer(n: u8, ip: &str, seen: Instant) -> (DeviceId, KnownPeer) {
        let id = DeviceId([n; 32]);
        let peer = LocalSendPeer {
            id,
            alias: format!("Peer {n}"),
            device_model: None,
            device_type: "desktop".into(),
            fingerprint: format!("fp{n}"),
            ip: ip.into(),
            port: 53317,
            protocol: "https".into(),
        };
        (id, KnownPeer { peer, seen })
    }

    #[test]
    fn one_address_cant_list_more_than_its_share_of_peers() {
        let start = Instant::now();
        let mut map = HashMap::new();
        let (id, known) = listed_peer(200, "192.168.1.9", start);
        map.insert(id, known);
        for n in 0..50u8 {
            make_room_for_peer(&mut map, "192.168.1.66");
            let (id, known) = listed_peer(n, "192.168.1.66", start + Duration::from_millis(n.into()));
            map.insert(id, known);
        }
        let flooding = map.values().filter(|k| k.peer.ip == "192.168.1.66").count();
        assert_eq!(flooding, MAX_PEERS_PER_SOURCE);
        assert!(map.contains_key(&DeviceId([200; 32])), "another host's peer stays");
        assert!(map.contains_key(&DeviceId([49; 32])), "the newest stays");
        assert!(!map.contains_key(&DeviceId([0; 32])), "the oldest made room");
    }

    #[test]
    fn the_peer_list_has_a_ceiling() {
        let start = Instant::now();
        let mut map = HashMap::new();
        for n in 0..=255u8 {
            for m in 0..2u8 {
                let ip = format!("10.0.{m}.{n}");
                make_room_for_peer(&mut map, &ip);
                let mut id = [n; 32];
                id[0] = m;
                let (_, known) =
                    listed_peer(n, &ip, start + Duration::from_millis(u64::from(n) * 2 + u64::from(m)));
                map.insert(DeviceId(id), known);
            }
        }
        assert_eq!(map.len(), MAX_PEERS);
    }

    #[test]
    fn peer_text_is_cut_on_a_character_boundary() {
        let long = "é".repeat(MAX_PEER_TEXT + 10);
        let cut = bounded_text(long);
        assert_eq!(cut.chars().count(), MAX_PEER_TEXT);
        assert_eq!(bounded_text("Laptop".into()), "Laptop");
    }

    #[test]
    fn source_limit_counts_per_address_and_in_all() {
        let limit = Arc::new(SourceLimit::default());
        let a: IpAddr = Ipv4Addr::new(192, 168, 1, 2).into();
        let b: IpAddr = Ipv4Addr::new(192, 168, 1, 3).into();
        let first = limit.try_take(a, 2, 3).unwrap();
        let _second = limit.try_take(a, 2, 3).unwrap();
        assert!(limit.try_take(a, 2, 3).is_none(), "a has its two");
        let _third = limit.try_take(b, 2, 3).unwrap();
        assert!(limit.try_take(b, 2, 3).is_none(), "three in all");
        drop(first);
        assert!(limit.try_take(a, 2, 3).is_some(), "a slot given back can be taken again");
    }

    #[test]
    fn sha256_file_hex_matches_a_known_digest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(
            sha256_file_hex(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn announce_interval_slows_while_screen_is_off() {
        assert_eq!(announce_interval(true), ANNOUNCE_INTERVAL);
        assert_eq!(announce_interval(false), ANNOUNCE_SCREEN_OFF);
        assert!(ANNOUNCE_SCREEN_OFF > ANNOUNCE_INTERVAL);
    }

    #[test]
    fn upload_tokens_match_only_when_equal() {
        assert!(tokens_match("abc123", "abc123"));
        assert!(!tokens_match("abc123", "abc124"));
        assert!(!tokens_match("abc123", "abc12"));
        assert!(!tokens_match("abc123", ""));
        assert!(tokens_match("", ""));
    }

    #[test]
    fn upload_must_come_from_the_session_sender() {
        let sender_v4 = Ipv4Addr::new(192, 168, 1, 20);
        let sender_ip: IpAddr = sender_v4.into();
        let other_ip: IpAddr = Ipv4Addr::new(192, 168, 1, 99).into();
        let mapped_sender_ip: IpAddr = IpAddr::V6(sender_v4.to_ipv6_mapped());
        let initial_activity =
            Instant::now().checked_sub(Duration::from_secs(30)).unwrap_or_else(Instant::now);

        let mut session = UploadSession {
            transfer: Transfer {
                id: "ls_test".into(),
                device: DeviceId([1; 32]),
                direction: Direction::Incoming,
                names: vec!["photo.jpg".into()],
                files: 1,
                total: 12,
                done: 0,
                state: TransferState::Running,
                recording: false,
                markers: Vec::new(),
                open_on_arrival: false,
                share_on_arrival: false,
            },
            peer_name: "Phone".into(),
            staging_dir: PathBuf::from("staging"),
            downloads_dir: PathBuf::from("downloads"),
            files: vec![IncomingFileSpec {
                file_id: "f1".into(),
                token: "tok_expected123456".into(),
                safe_name: "photo.jpg".into(),
                folder: None,
                size: 12,
                sha256: None,
                part_path: PathBuf::from("staging/0.part"),
                uploaded: false,
                uploading: false,
            }],
            folder_roots: HashMap::new(),
            saved_items: Vec::new(),
            cancel: CancellationToken::new(),
            last_progress: initial_activity,
            last_activity: initial_activity,
            peer_ip: sender_ip,
        };

        assert!(session.is_from_sender(sender_ip));
        assert!(session.is_from_sender(mapped_sender_ip));
        assert!(!session.is_from_sender(other_ip));

        // Another address is rejected even with the right file id and token,
        // without marking the file busy or extending the idle timer.
        assert!(matches!(
            session.claim_upload(other_ip, "f1", "tok_expected123456"),
            UploadLookup::Forbidden
        ));
        assert!(matches!(
            session.claim_upload(other_ip, "missing", "tok_expected123456"),
            UploadLookup::Forbidden
        ));
        assert!(!session.files[0].uploading);
        assert_eq!(session.last_activity, initial_activity);

        // The session's sender still needs a matching file id and token.
        assert!(matches!(
            session.claim_upload(sender_ip, "f1", "tok_wrong000000000"),
            UploadLookup::Forbidden
        ));
        assert!(matches!(session.claim_upload(sender_ip, "f1", "short"), UploadLookup::Forbidden));
        assert!(matches!(
            session.claim_upload(sender_ip, "missing", "tok_expected123456"),
            UploadLookup::NotFound
        ));
        assert!(!session.files[0].uploading);

        // The session's sender (including the IPv4-mapped IPv6 form) claims the slot once.
        assert!(matches!(
            session.claim_upload(mapped_sender_ip, "f1", "tok_expected123456"),
            UploadLookup::Found(0, _, 12, None, _, _)
        ));
        assert!(session.files[0].uploading);
        assert!(matches!(
            session.claim_upload(sender_ip, "f1", "tok_expected123456"),
            UploadLookup::Forbidden
        ));

        session.files[0].uploading = false;
        session.files[0].uploaded = true;
        assert!(matches!(
            session.claim_upload(sender_ip, "f1", "tok_expected123456"),
            UploadLookup::Forbidden
        ));
    }

    #[test]
    fn register_callback_only_targets_local_unprivileged_peers() {
        let ip = |s: &str| -> IpAddr { s.parse().unwrap() };
        let net = |s: &str| -> netdev::ipnet::IpNet { s.parse().unwrap() };
        let own = vec![
            net("192.168.1.10/24"),
            net("10.0.0.5/8"),
            net("134.136.22.5/22"),
            net("2401:4900:1c3a:7d10::1/64"),
        ];

        assert!(is_allowed_callback_target(ip("192.168.1.42"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(is_allowed_callback_target(ip("10.5.6.7"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(is_allowed_callback_target(ip("::ffff:192.168.1.42"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(is_allowed_callback_target(ip("134.136.22.88"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(is_allowed_callback_target(ip("2401:4900:1c3a:7d10::2"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(is_allowed_callback_target(ip("192.168.1.42"), MIN_CALLBACK_PORT, &own));

        // Privileged ports are refused.
        assert!(!is_allowed_callback_target(ip("192.168.1.42"), 0, &own));
        assert!(!is_allowed_callback_target(ip("192.168.1.42"), 80, &own));
        assert!(!is_allowed_callback_target(ip("192.168.1.42"), 443, &own));
        assert!(!is_allowed_callback_target(ip("192.168.1.42"), MIN_CALLBACK_PORT - 1, &own));

        // Loopback, unspecified, multicast, broadcast, network, metadata, and off-subnet hosts are refused.
        assert!(!is_allowed_callback_target(ip("127.0.0.1"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(ip("::1"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(ip("0.0.0.0"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(ip("::"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(ip("224.0.0.167"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(ip("ff02::1"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(ip("255.255.255.255"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(ip("192.168.1.255"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(ip("192.168.1.0"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(
            ip("169.254.169.254"),
            LOCALSEND_DEFAULT_PORT,
            &[net("169.254.0.1/16")]
        ));
        assert!(!is_allowed_callback_target(ip("8.8.8.8"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(ip("192.168.2.42"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(ip("134.136.24.88"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(ip("2401:4900:1c3a:7d11::2"), LOCALSEND_DEFAULT_PORT, &own));
        assert!(!is_allowed_callback_target(ip("8.8.8.8"), LOCALSEND_DEFAULT_PORT, &[net("8.0.0.1/8")]));

        // When interface enumeration is empty, private IPv4 and local IPv6 remain allowed.
        assert!(is_allowed_callback_target(ip("192.168.1.42"), LOCALSEND_DEFAULT_PORT, &[]));
        assert!(is_allowed_callback_target(ip("10.1.2.3"), LOCALSEND_DEFAULT_PORT, &[]));
        assert!(is_allowed_callback_target(ip("fe80::1"), LOCALSEND_DEFAULT_PORT, &[]));
        assert!(is_allowed_callback_target(ip("fd00::1"), LOCALSEND_DEFAULT_PORT, &[]));
        assert!(!is_allowed_callback_target(ip("8.8.8.8"), LOCALSEND_DEFAULT_PORT, &[]));
        assert!(!is_allowed_callback_target(ip("127.0.0.1"), LOCALSEND_DEFAULT_PORT, &[]));
        assert!(!is_allowed_callback_target(ip("169.254.169.254"), LOCALSEND_DEFAULT_PORT, &[]));
        assert!(!is_allowed_callback_target(ip("169.254.1.2"), LOCALSEND_DEFAULT_PORT, &[]));
        assert!(!is_allowed_callback_target(ip("2001:4860:4860::8888"), LOCALSEND_DEFAULT_PORT, &[]));
    }

    #[test]
    fn register_callback_limiter_enforces_cooldown_and_window() {
        let start = Instant::now();
        let mut limiter = RegisterCallbackLimiter::default();
        let peer_v4 = Ipv4Addr::new(192, 168, 1, 2);
        let peer_ip: IpAddr = peer_v4.into();
        let mapped_ip: IpAddr = IpAddr::V6(peer_v4.to_ipv6_mapped());

        // Per-destination cooldown blocks rapid repeats (including IPv4-mapped form).
        assert!(limiter.try_allow(peer_ip, LOCALSEND_DEFAULT_PORT, start));
        assert!(!limiter.try_allow(peer_ip, LOCALSEND_DEFAULT_PORT, start + Duration::from_secs(1)));
        assert!(!limiter.try_allow(mapped_ip, LOCALSEND_DEFAULT_PORT, start + Duration::from_secs(2)));
        assert!(limiter.try_allow(peer_ip, LOCALSEND_DEFAULT_PORT, start + REGISTER_CALLBACK_COOLDOWN));

        // Sliding window caps total callbacks across distinct destinations.
        limiter.clear();
        for i in 0..MAX_REGISTER_CALLBACKS_PER_WINDOW {
            let ip: IpAddr = Ipv4Addr::new(192, 168, 1, (10 + i) as u8).into();
            assert!(limiter.try_allow(ip, LOCALSEND_DEFAULT_PORT, start + Duration::from_millis(i as u64)));
        }
        assert!(!limiter.try_allow(
            Ipv4Addr::new(192, 168, 1, 200).into(),
            LOCALSEND_DEFAULT_PORT,
            start + Duration::from_secs(1)
        ));
        assert!(limiter.try_allow(
            Ipv4Addr::new(192, 168, 1, 200).into(),
            LOCALSEND_DEFAULT_PORT,
            start + REGISTER_CALLBACK_WINDOW
        ));

        // Tracked targets stay bounded even across many distinct destinations.
        limiter.clear();
        for i in 0..MAX_CALLBACK_TRACKED {
            let ip: IpAddr = Ipv4Addr::new(10, 0, (i / 256) as u8, (i % 256) as u8).into();
            limiter.recent_targets.insert((ip, LOCALSEND_DEFAULT_PORT), start);
        }
        assert!(limiter.try_allow(Ipv4Addr::new(10, 1, 0, 1).into(), LOCALSEND_DEFAULT_PORT, start));
        assert!(limiter.recent_targets.len() <= MAX_CALLBACK_TRACKED);
    }

    #[tokio::test]
    async fn read_http_body_rejects_oversized_content_length() {
        for oversized in [MAX_JSON_BODY_BYTES as u64 + 1, u32::MAX as u64 + 2, u64::MAX] {
            let head = HttpHead {
                method: "POST".into(),
                target: "/api/localsend/v2/prepare-upload".into(),
                content_length: Some(oversized),
                chunked: false,
                prefetched_body: b"{}".to_vec(),
            };
            let mut stream = tokio::io::empty();
            let err = read_http_body(&mut stream, &head).await.unwrap_err();
            assert_eq!(err.kind(), ErrorKind::InvalidData, "content_length={oversized}");
        }

        let head = HttpHead {
            method: "POST".into(),
            target: "/api/localsend/v2/register".into(),
            content_length: Some(2),
            chunked: false,
            prefetched_body: b"{}".to_vec(),
        };
        let mut stream = tokio::io::empty();
        assert_eq!(read_http_body(&mut stream, &head).await.unwrap(), b"{}");
    }
}
