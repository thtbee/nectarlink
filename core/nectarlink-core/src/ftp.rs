// SPDX-License-Identifier: MPL-2.0
//! Secure LAN FTPS (Explicit TLS) / FTP server for exposing user-selected PC
//! folders to third-party Android file managers (#1362).
//!
//! Security model:
//! - Off by default; runs only while explicitly started and stops on
//!   [`FtpServer::stop`], drop, or idle timeout.
//! - Binds only to local-network IPv4 interfaces (never `0.0.0.0` or public
//!   routable interfaces), and rejects peers outside this host's LAN/tailnet
//!   networks. Optionally restricts connections to paired phones' current IPs.
//! - Per-session random username and high-entropy password generated in memory
//!   (never fixed, never persisted to disk, never logged).
//! - Explicit FTPS (`AUTH TLS` + `PBSZ 0` + `PROT P`) using an ECDSA P-256
//!   certificate and [`crate::tls::provider`] is required by default
//!   (`require_tls = true`). When a [`FtpTlsStore`] is configured, the install's
//!   certificate and private key are stored atomically with private permissions
//!   through [`crate::identity::KeyProtector`] and rotated on "New password" or
//!   device unpair; otherwise an ephemeral in-memory certificate is used. Plain
//!   FTP on the LAN is only permitted when the user explicitly turns
//!   `require_tls` off.
//! - Passive mode only (`PASV`/`EPSV`) over a small firewall-friendly port
//!   range (`53330..=53345`), bound to the exact LAN interface of the control
//!   connection and verifying that the data peer IP matches the control peer.
//!   Active mode (`PORT`/`EPRT`) is refused to prevent FTP bounce / SSRF.
//! - Virtual root `/` lists only the configured shared folders. Each folder is
//!   read-only by default (`writable = false`). Path validation blocks `..`
//!   traversal, backslashes, drive/ADS colons, control characters, Windows
//!   reserved device names, symlinks, and Windows NTFS junctions/reparse
//!   points that escape the shared folder.
//! - Logs connection lifecycle events without file names, folder paths, or
//!   credentials.

use std::{
    collections::{HashMap, VecDeque},
    fmt,
    io::{ErrorKind, SeekFrom},
    net::{IpAddr, Ipv4Addr},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nectarlink_protocol::messages::{is_valid_storage_name, is_valid_storage_path};
use rustls::{HandshakeKind, ServerConfig};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;
use zeroize::{Zeroize, Zeroizing};

use crate::{
    identity::{KeyProtector, write_atomically},
    session::{address_kind, is_on_own_link, is_tailnet_ip},
    tls::{
        SelfSignedCertMaterial, SelfSignedServerTls, build_self_signed_server_tls,
        generate_self_signed_cert_material,
    },
    transfer::{SPACE_MARGIN, free_space, mark_from_elsewhere, storable_name},
    web_share::lan_bind_context_for_interface,
};

/// Default TCP control port for the LAN FTP/FTPS server.
pub const DEFAULT_PORT: u16 = 2121;
/// Default inclusive passive data port range (16 firewall-friendly ports).
pub const DEFAULT_PASSIVE_PORT_START: u16 = 53330;
pub const DEFAULT_PASSIVE_PORT_END: u16 = 53345;
/// Default per-connection control-channel idle timeout.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Default server-wide idle timeout when no authenticated clients are connected.
pub const DEFAULT_SERVER_IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Default maximum single-file upload size (16 GiB).
pub const DEFAULT_MAX_UPLOAD_BYTES: u64 = 16 * 1024 * 1024 * 1024;
/// Default maximum total bytes uploaded in one FTP control session (32 GiB).
pub const DEFAULT_MAX_SESSION_UPLOAD_BYTES: u64 = 32 * 1024 * 1024 * 1024;
/// Default maximum total bytes uploaded across all sessions of one server run (64 GiB).
pub const DEFAULT_MAX_TOTAL_UPLOAD_BYTES: u64 = 64 * 1024 * 1024 * 1024;

/// Maximum concurrent control connections accepted across all interfaces.
const MAX_CONNECTIONS: usize = 16;
/// Maximum concurrent control connections from a single peer IP.
const MAX_CONNECTIONS_PER_IP: usize = 8;
/// Maximum concurrent unauthenticated connections across all peers.
const MAX_PRE_AUTH_CONNECTIONS: usize = 4;
/// Maximum concurrent unauthenticated connections from a single peer IP.
const MAX_PRE_AUTH_PER_IP: usize = 2;
/// Maximum FTP control command line length in bytes (prevents OOM).
const MAX_CMD_LINE: usize = 4096;
/// Total wall-clock deadline before a client must complete authentication.
const PRE_AUTH_TIMEOUT: Duration = Duration::from_secs(30);
/// Maximum commands accepted before a client authenticates.
const MAX_PRE_AUTH_COMMANDS: usize = 32;
/// Maximum total commands processed on a single control connection.
const MAX_COMMANDS_PER_SESSION: usize = 100_000;
/// Maximum consecutive rejected/invalid commands before closing the session.
const MAX_CONSECUTIVE_ERRORS: usize = 20;
/// Timeout for writing a control reply.
const CTRL_WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// Timeout waiting for a client to connect to a passive data listener.
const DATA_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Timeout for a TLS handshake on control or data channel.
const TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Timeout for stalled reads/writes on a data transfer stream.
const DATA_IO_TIMEOUT: Duration = Duration::from_secs(30);
/// Chunk size for file transfers.
const TRANSFER_CHUNK: usize = 128 * 1024;
/// Flush threshold while streaming directory listings on the data channel.
const LIST_FLUSH_THRESHOLD: usize = 64 * 1024;
/// How often free disk space is re-checked during an upload.
const SPACE_CHECK_INTERVAL: u64 = 1024 * 1024;
/// Failed login threshold before a peer IP is temporarily rate-limited.
const MAX_AUTH_FAILURES: usize = 5;
const AUTH_FAILURE_WINDOW: Duration = Duration::from_secs(60);
const MAX_TRACKED_AUTH_IPS: usize = 256;
/// Maximum entries returned in a single directory listing.
const MAX_LIST_ENTRIES: usize = 100_000;
/// Maximum entries returned inline over the control channel for `STAT <path>`.
const MAX_STAT_ENTRIES: usize = 512;
/// Maximum directories scanned per writable share when sweeping orphan staging files at start.
const MAX_SWEEP_DIRS: usize = 256;
/// Maximum directory depth when sweeping orphan staging files at start.
const MAX_SWEEP_DEPTH: usize = 4;

/// Formats a 64-character lowercase hex SHA-256 certificate fingerprint as
/// uppercase colon-separated pairs (`AA:BB:CC:...`) for user verification.
pub fn format_cert_fingerprint(hex_fp: &str) -> String {
    let upper = hex_fp.trim().to_ascii_uppercase();
    if upper.is_empty() {
        return String::new();
    }
    upper.as_bytes().chunks(2).filter_map(|c| std::str::from_utf8(c).ok()).collect::<Vec<_>>().join(":")
}

/// Encrypted on-disk store for this install's long-lived FTPS certificate and
/// private key (rotated explicitly when the user clicks "New password").
pub struct FtpTlsStore {
    pub path: PathBuf,
    pub protector: Arc<dyn KeyProtector>,
}

impl fmt::Debug for FtpTlsStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FtpTlsStore").finish_non_exhaustive()
    }
}

/// Magic header for `ftp-tls.enc`, followed by a 1-byte `KeyProtector::id()`
/// and the protected payload (matching `identity.key`'s framing).
const FTP_TLS_MAGIC: &[u8; 4] = b"NLF1";
/// Regenerate a persisted FTPS certificate when it is within 30 days of expiry.
const CERT_RENEW_LEAD_SECS: u64 = 30 * 86_400;

#[derive(Serialize, Deserialize)]
struct StoredFtpTls {
    cert_der_hex: String,
    key_pkcs8_hex: String,
    #[serde(default)]
    not_after_unix: u64,
    #[serde(default)]
    san_ips: Vec<Ipv4Addr>,
}

impl Drop for StoredFtpTls {
    fn drop(&mut self) {
        self.key_pkcs8_hex.zeroize();
    }
}

/// Callback invoked whenever server status changes.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// Callback returning the current LAN IP addresses of paired phones.
pub type AllowedIps = Arc<dyn Fn() -> Vec<IpAddr> + Send + Sync>;

/// One PC folder exposed as a top-level virtual directory under `/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FtpFolder {
    /// Virtual folder name shown under `/` (sanitized and unique).
    pub name: String,
    /// Local PC directory path.
    pub path: PathBuf,
    /// `false` (default) enforces strict read-only access; `true` allows
    /// uploads, directory creation, rename, and delete inside this folder.
    pub writable: bool,
}

/// Configuration for [`FtpServer::start`].
pub struct FtpConfig {
    pub folders: Vec<FtpFolder>,
    /// TCP control port (`0` lets the OS pick an ephemeral port).
    pub port: u16,
    /// If `port != 0` is already in use, fall back to an ephemeral port.
    pub fallback_ephemeral_port: bool,
    /// Inclusive passive data port range. `(0, 0)` lets the OS pick ephemeral
    /// passive ports (useful for parallel tests).
    pub passive_port_range: (u16, u16),
    /// Require Explicit FTPS (`AUTH TLS` + `PROT P`). Default: `true`.
    pub require_tls: bool,
    /// Only accept connections from IPs returned by `allowed_ips`.
    pub only_paired_ips: bool,
    /// Live provider of paired phones' current IP addresses.
    pub allowed_ips: Option<AllowedIps>,
    /// Per-connection idle timeout.
    pub idle_timeout: Duration,
    /// Optional server-wide idle timeout with zero active connections.
    pub server_idle_timeout: Option<Duration>,
    /// Maximum upload size in bytes for a single file (`STOR`/`APPE`).
    pub max_upload_bytes: u64,
    /// Maximum aggregate upload bytes allowed in a single FTP session.
    pub max_session_upload_bytes: u64,
    /// Maximum aggregate upload bytes allowed across the lifetime of one server run.
    pub max_total_upload_bytes: u64,
    /// Optional persistent encrypted store for the FTPS TLS certificate/key.
    pub tls_store: Option<FtpTlsStore>,
    /// Directories that must never be readable or writable over FTP even if
    /// contained inside a shared parent directory (e.g. NectarLink's `data_dir`).
    pub blocked_paths: Vec<PathBuf>,
    /// Optional network interface name to pin FTP listening and LAN admission
    /// to (honouring desktop `settings::network_interface`). `None` or empty
    /// discovers all local private/link-local interfaces.
    pub network_interface: Option<String>,
    /// Explicit bind addresses (for tests). `None` discovers this host's LAN
    /// IPv4 interfaces automatically and never binds public or loopback IPs.
    pub bind_addresses: Option<Vec<Ipv4Addr>>,
}

impl Default for FtpConfig {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            port: DEFAULT_PORT,
            fallback_ephemeral_port: true,
            passive_port_range: (DEFAULT_PASSIVE_PORT_START, DEFAULT_PASSIVE_PORT_END),
            require_tls: true,
            only_paired_ips: false,
            allowed_ips: None,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            server_idle_timeout: Some(DEFAULT_SERVER_IDLE_TIMEOUT),
            max_upload_bytes: DEFAULT_MAX_UPLOAD_BYTES,
            max_session_upload_bytes: DEFAULT_MAX_SESSION_UPLOAD_BYTES,
            max_total_upload_bytes: DEFAULT_MAX_TOTAL_UPLOAD_BYTES,
            tls_store: None,
            blocked_paths: Vec::new(),
            network_interface: None,
            bind_addresses: None,
        }
    }
}

impl fmt::Debug for FtpConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FtpConfig")
            .field("folders", &self.folders.len())
            .field("port", &self.port)
            .field("passive_port_range", &self.passive_port_range)
            .field("require_tls", &self.require_tls)
            .field("only_paired_ips", &self.only_paired_ips)
            .field("idle_timeout", &self.idle_timeout)
            .field("server_idle_timeout", &self.server_idle_timeout)
            .field("max_upload_bytes", &self.max_upload_bytes)
            .field("max_session_upload_bytes", &self.max_session_upload_bytes)
            .field("max_total_upload_bytes", &self.max_total_upload_bytes)
            .field("tls_store", &self.tls_store.is_some())
            .field("blocked_paths", &self.blocked_paths.len())
            .field("network_interface", &self.network_interface.is_some())
            .finish()
    }
}

/// Why an FTP server stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FtpEnded {
    Stopped,
    IdleTimeout,
}

/// Why [`FtpServer::start`] failed.
#[derive(Debug)]
pub enum FtpStartError {
    /// No local network interface is available.
    NoNetwork,
    Io(std::io::Error),
    Tls(String),
}

impl fmt::Display for FtpStartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoNetwork => f.write_str("no local network"),
            Self::Io(e) => write!(f, "{e}"),
            Self::Tls(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for FtpStartError {}

/// Snapshot of the FTP server state for UI and paired phone display.
/// Its `Debug` implementation redacts credentials and URLs.
#[derive(Clone, PartialEq, Eq)]
pub struct FtpStatus {
    pub running: bool,
    pub ended: Option<FtpEnded>,
    pub addresses: Vec<Ipv4Addr>,
    pub port: u16,
    pub passive_port_range: (u16, u16),
    pub username: String,
    pub password: String,
    pub urls: Vec<String>,
    pub require_tls: bool,
    pub only_paired_ips: bool,
    pub cert_fingerprint: String,
    pub active_connections: usize,
    /// Non-zero when a client's FTPS data connection was rejected for not
    /// reusing the control channel's TLS session (cleared on a successful
    /// resumed data transfer, credential rotation, or disabling TLS).
    pub tls_reuse_rejections: u64,
    pub folders: Vec<FtpFolder>,
}

impl fmt::Debug for FtpStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FtpStatus")
            .field("running", &self.running)
            .field("ended", &self.ended)
            .field("addresses", &self.addresses.len())
            .field("port", &self.port)
            .field("passive_port_range", &self.passive_port_range)
            .field("require_tls", &self.require_tls)
            .field("only_paired_ips", &self.only_paired_ips)
            .field("active_connections", &self.active_connections)
            .field("tls_reuse_rejections", &self.tls_reuse_rejections)
            .field("folders", &self.folders.len())
            .finish()
    }
}

/// A running LAN FTPS/FTP server. Stops cleanly when dropped.
pub struct FtpServer {
    inner: Arc<Inner>,
}

impl fmt::Debug for FtpServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.status(), f)
    }
}

#[derive(Clone)]
struct ResolvedFolder {
    folder: FtpFolder,
    canon_root: Option<PathBuf>,
}

struct DynamicState {
    folders: Vec<ResolvedFolder>,
    folders_gen: u64,
    username: String,
    password: String,
    require_tls: bool,
    only_paired_ips: bool,
    tls_config: Arc<ServerConfig>,
    cert_fingerprint: String,
    tls_rotation_gen: u64,
    ended: Option<FtpEnded>,
    /// Token cancelled when credentials rotate, TLS/paired-IP policy tightens,
    /// or a folder is removed or made read-only, forcing existing sessions to
    /// disconnect immediately.
    session_epoch: CancellationToken,
    last_activity: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthOutcome {
    Ok,
    Failed,
    Blocked,
}

struct AuthTracker {
    failures: HashMap<IpAddr, VecDeque<Instant>>,
}

impl AuthTracker {
    fn new() -> Self {
        Self { failures: HashMap::new() }
    }

    fn is_blocked(&mut self, ip: IpAddr, now: Instant) -> bool {
        let Some(times) = self.failures.get_mut(&ip) else {
            return false;
        };
        while times.front().is_some_and(|t| now.saturating_duration_since(*t) > AUTH_FAILURE_WINDOW) {
            times.pop_front();
        }
        let blocked = times.len() >= MAX_AUTH_FAILURES;
        if times.is_empty() {
            self.failures.remove(&ip);
        }
        blocked
    }

    fn record_failure(&mut self, ip: IpAddr, now: Instant) -> bool {
        if !self.failures.contains_key(&ip) && self.failures.len() >= MAX_TRACKED_AUTH_IPS {
            // Evict expired entries first, then the least-recently-failed non-blocked entry.
            self.failures.retain(|_, q| {
                q.back().is_some_and(|t| now.saturating_duration_since(*t) <= AUTH_FAILURE_WINDOW)
            });
            if self.failures.len() >= MAX_TRACKED_AUTH_IPS {
                let oldest_non_blocked = self
                    .failures
                    .iter()
                    .filter(|(_, q)| q.len() < MAX_AUTH_FAILURES)
                    .min_by_key(|(_, q)| q.back().copied())
                    .map(|(k, _)| *k);
                if let Some(evict) = oldest_non_blocked {
                    self.failures.remove(&evict);
                } else {
                    // Table is full of actively blocked IPs: throttle without dropping any lockout.
                    return true;
                }
            }
        }
        let q = self.failures.entry(ip).or_default();
        while q.front().is_some_and(|t| now.saturating_duration_since(*t) > AUTH_FAILURE_WINDOW) {
            q.pop_front();
        }
        q.push_back(now);
        q.len() >= MAX_AUTH_FAILURES
    }

    fn clear_ip(&mut self, ip: IpAddr) {
        self.failures.remove(&ip);
    }
}

#[derive(Default)]
struct PreAuthSlots {
    total: usize,
    per_ip: HashMap<IpAddr, usize>,
}

struct Inner {
    addresses: Vec<Ipv4Addr>,
    port: u16,
    passive_port_range: (u16, u16),
    network_interface: Option<String>,
    own_nets: Mutex<Vec<netdev::ipnet::IpNet>>,
    allow_loopback_for_tests: bool,
    allowed_ips: Option<AllowedIps>,
    idle_timeout: Duration,
    server_idle_timeout: Option<Duration>,
    max_upload_bytes: u64,
    max_session_upload_bytes: u64,
    max_total_upload_bytes: u64,
    tls_store: Option<Arc<FtpTlsStore>>,
    blocked_dirs: Vec<PathBuf>,
    runtime: tokio::runtime::Handle,
    state: Mutex<DynamicState>,
    auth_tracker: Mutex<AuthTracker>,
    per_ip_conns: Mutex<HashMap<IpAddr, usize>>,
    pre_auth_conns: Mutex<PreAuthSlots>,
    active_connections: AtomicUsize,
    authenticated_connections: AtomicUsize,
    active_uploads: AtomicUsize,
    total_uploaded_bytes: AtomicU64,
    tls_reuse_rejections: AtomicU64,
    stop: CancellationToken,
    notify: Notify,
}

/// Constant-time equality over arbitrary byte slices using SHA-256 digests and
/// `std::hint::black_box`, hiding both byte contents and length.
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    let da = Sha256::digest(a);
    let db = Sha256::digest(b);
    let mut diff = 0u8;
    for (&x, &y) in da.iter().zip(db.iter()) {
        diff |= std::hint::black_box(x ^ y);
    }
    std::hint::black_box(diff) == 0
}

/// Filters candidate IPv4 bind addresses strictly to local RFC1918 private
/// interfaces (and link-local only if no private address exists).
/// Carrier CGNAT / tailnet (`100.64.0.0/10`), public routable addresses,
/// loopback, multicast, unspecified, and broadcast are always excluded.
pub fn filter_lan_bind_addresses(candidates: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
    let mut filtered: Vec<Ipv4Addr> = candidates
        .iter()
        .copied()
        .filter(|ip| {
            !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.is_multicast()
                && !ip.is_broadcast()
                && !is_tailnet_ip(IpAddr::V4(*ip))
                && (ip.is_private() || ip.is_link_local())
        })
        .collect();
    let mut seen = Vec::with_capacity(filtered.len());
    filtered.retain(|ip| {
        if seen.contains(ip) {
            false
        } else {
            seen.push(*ip);
            true
        }
    });
    if filtered.iter().any(|ip| !ip.is_link_local()) {
        filtered.retain(|ip| !ip.is_link_local());
    }
    filtered
}

fn is_local_ftp_net(net: &netdev::ipnet::IpNet) -> bool {
    let addr = net.addr();
    if addr.is_loopback() || addr.is_unspecified() || addr.is_multicast() || is_tailnet_ip(addr) {
        return false;
    }
    match addr {
        IpAddr::V4(v4) => !v4.is_broadcast() && (v4.is_private() || v4.is_link_local()),
        IpAddr::V6(v6) => v6.is_unicast_link_local() || v6.is_unique_local(),
    }
}

/// Filters interface networks so only local private/link-local LAN subnets
/// (never `100.64.0.0/10` / tailnet, loopback, or public routable subnets)
/// are admitted for FTP.
fn filter_ftp_own_nets(nets: Vec<netdev::ipnet::IpNet>) -> Vec<netdev::ipnet::IpNet> {
    nets.into_iter().filter(is_local_ftp_net).collect()
}

/// Whether `peer` is on one of this host's own local LAN interface subnets.
/// Rejects loopback, `100.64.0.0/10` (CGNAT/tailnet), public internet IPs,
/// and routed RFC1918 networks outside this host's attached subnets.
pub(crate) fn is_admitted_ftp_peer(peer: IpAddr, own_nets: &[netdev::ipnet::IpNet]) -> bool {
    let peer = peer.to_canonical();
    if peer.is_loopback() || is_tailnet_ip(peer) {
        return false;
    }
    is_on_own_link(peer, own_nets)
}

fn save_tls_material(store: &FtpTlsStore, mat: &SelfSignedCertMaterial) {
    if let Some(parent) = store.path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if store.protector.id() == 0 {
        tracing::warn!("FTPS TLS private key is stored without platform protection");
    }
    let stored = StoredFtpTls {
        cert_der_hex: data_encoding::HEXLOWER.encode(&mat.cert_der),
        key_pkcs8_hex: data_encoding::HEXLOWER.encode(mat.key_pkcs8.as_slice()),
        not_after_unix: mat.not_after_unix,
        san_ips: mat.san_ips.clone(),
    };
    let Ok(plain) = serde_json::to_vec(&stored).map(Zeroizing::new) else {
        return;
    };
    let Ok(sealed) = store.protector.protect(&plain) else {
        tracing::warn!("can't protect FTPS TLS key for persistence");
        return;
    };
    let mut framed = Vec::with_capacity(FTP_TLS_MAGIC.len() + 1 + sealed.len());
    framed.extend_from_slice(FTP_TLS_MAGIC);
    framed.push(store.protector.id());
    framed.extend_from_slice(&sealed);
    if let Err(e) = write_atomically(&store.path, &framed) {
        tracing::warn!(error = %e, "can't persist FTPS TLS certificate");
    }
}

fn load_stored_tls(store: &FtpTlsStore, required_san_ips: &[Ipv4Addr]) -> Option<SelfSignedServerTls> {
    let raw = std::fs::read(&store.path).ok()?;
    let rest = raw.strip_prefix(FTP_TLS_MAGIC.as_slice())?;
    let (&method, sealed) = rest.split_first()?;
    if method != store.protector.id() {
        return None;
    }
    let plain = Zeroizing::new(store.protector.unprotect(sealed).ok()?);
    let stored: StoredFtpTls = serde_json::from_slice(&plain).ok()?;
    if stored.cert_der_hex.is_empty() || stored.key_pkcs8_hex.is_empty() || stored.not_after_unix == 0 {
        return None;
    }
    let now_secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if now_secs >= 1_577_836_800 && stored.not_after_unix <= now_secs.saturating_add(CERT_RENEW_LEAD_SECS) {
        tracing::info!("persisted FTPS certificate is expired or nearing expiry; regenerating");
        return None;
    }
    if !required_san_ips.iter().all(|ip| stored.san_ips.contains(ip)) {
        tracing::info!("persisted FTPS certificate SANs do not cover current LAN addresses; regenerating");
        return None;
    }
    let cert_der = data_encoding::HEXLOWER.decode(stored.cert_der_hex.as_bytes()).ok()?;
    let key_pkcs8 = Zeroizing::new(data_encoding::HEXLOWER.decode(stored.key_pkcs8_hex.as_bytes()).ok()?);
    if cert_der.is_empty() || key_pkcs8.is_empty() {
        return None;
    }
    build_self_signed_server_tls(cert_der, key_pkcs8).ok()
}

fn load_or_create_tls(
    store: Option<&FtpTlsStore>,
    san_ips: &[Ipv4Addr],
) -> Result<SelfSignedServerTls, FtpStartError> {
    if let Some(store) = store
        && let Some(loaded) = load_stored_tls(store, san_ips)
    {
        return Ok(loaded);
    }
    let mat = generate_self_signed_cert_material("NectarLink FTP", san_ips)
        .map_err(|e| FtpStartError::Tls(e.to_string()))?;
    if let Some(store) = store {
        save_tls_material(store, &mat);
    }
    build_self_signed_server_tls(mat.cert_der, mat.key_pkcs8).map_err(|e| FtpStartError::Tls(e.to_string()))
}

/// Generates a random per-session FTP username (`nl_` + 6 lowercase alphanumeric chars).
pub fn generate_username() -> String {
    const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let mut out = String::from("nl_");
    for _ in 0..6 {
        out.push(ALPHABET[rand::random_range(0..ALPHABET.len())] as char);
    }
    out
}

/// Generates a random per-session 16-character password (~82 bits of entropy)
/// from an unambiguous URL-safe alphanumeric alphabet.
pub fn generate_password() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghjkmnpqrstuvwxyz23456789";
    (0..16).map(|_| ALPHABET[rand::random_range(0..ALPHABET.len())] as char).collect()
}

/// Normalizes and deduplicates the configured virtual folder list.
pub fn sanitize_folders(folders: Vec<FtpFolder>) -> Vec<FtpFolder> {
    let mut out: Vec<FtpFolder> = Vec::with_capacity(folders.len());
    for folder in folders {
        let raw_name = if folder.name.trim().is_empty() {
            folder
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Folder".into())
        } else {
            folder.name.trim().to_owned()
        };
        let mut base = storable_name(&raw_name);
        base.retain(|c| c != '/' && c != '\\' && !c.is_control());
        if base.is_empty() || base == "." || base == ".." || is_reserved_internal_name(&base) {
            base = "Folder".into();
        }
        let mut name = base.clone();
        let mut suffix = 2u32;
        while out.iter().any(|existing| existing.name.eq_ignore_ascii_case(&name)) {
            name = format!("{base} ({suffix})");
            suffix += 1;
        }
        out.push(FtpFolder { name, path: folder.path, writable: folder.writable });
    }
    out
}

impl FtpServer {
    /// Starts the FTPS/FTP server on this machine's LAN interfaces.
    pub async fn start(config: FtpConfig, notify: Notify) -> Result<Self, FtpStartError> {
        let network_interface = config.network_interface.filter(|name| !name.is_empty());
        let (addresses, own_nets, allow_loopback_for_tests) = match config.bind_addresses {
            Some(addrs) => {
                if addrs.is_empty() {
                    return Err(FtpStartError::NoNetwork);
                }
                let allow_lo = addrs.iter().all(Ipv4Addr::is_loopback);
                let bound_candidates = if allow_lo {
                    addrs
                } else {
                    let filtered = filter_lan_bind_addresses(&addrs);
                    if filtered.is_empty() {
                        return Err(FtpStartError::NoNetwork);
                    }
                    filtered
                };
                let iface = network_interface.clone();
                let (_, nets) =
                    tokio::task::spawn_blocking(move || lan_bind_context_for_interface(iface.as_deref()))
                        .await
                        .map_err(|e| FtpStartError::Io(std::io::Error::other(e)))?;
                (bound_candidates, filter_ftp_own_nets(nets), allow_lo)
            }
            None => {
                let iface = network_interface.clone();
                let (all_addrs, nets) =
                    tokio::task::spawn_blocking(move || lan_bind_context_for_interface(iface.as_deref()))
                        .await
                        .map_err(|e| FtpStartError::Io(std::io::Error::other(e)))?;
                let lan_addrs = filter_lan_bind_addresses(&all_addrs);
                if lan_addrs.is_empty() {
                    return Err(FtpStartError::NoNetwork);
                }
                (lan_addrs, filter_ftp_own_nets(nets), false)
            }
        };

        let (listeners, port) =
            bind_control_listeners(&addresses, config.port, config.fallback_ephemeral_port).await?;
        let bound_addresses: Vec<Ipv4Addr> = listeners.iter().map(|(ip, _)| *ip).collect();
        let passive_range = normalize_passive_range(config.passive_port_range);

        let tls_store = config.tls_store.map(Arc::new);
        let tls_store_init = tls_store.clone();
        let san_ips = bound_addresses.clone();
        let tls =
            tokio::task::spawn_blocking(move || load_or_create_tls(tls_store_init.as_deref(), &san_ips))
                .await
                .map_err(|e| FtpStartError::Tls(e.to_string()))??;

        let username = generate_username();
        let password = generate_password();
        let folders = sanitize_folders(config.folders);
        let raw_blocked = config.blocked_paths;
        // Canonicalize blocked_dirs independently and fail closed: an error
        // here must never leave the server running with `blocked_dirs = []`.
        let blocked_dirs = tokio::task::spawn_blocking(move || -> std::io::Result<Vec<PathBuf>> {
            let mut blocked = Vec::with_capacity(raw_blocked.len());
            for path in raw_blocked {
                blocked.push(std::fs::canonicalize(&path)?);
            }
            Ok(blocked)
        })
        .await
        .map_err(|e| FtpStartError::Io(std::io::Error::other(e)))?
        .map_err(FtpStartError::Io)?;

        // Pre-canonicalize share roots and sweep orphaned staging files in a
        // separate blocking task so sweep issues can never affect `blocked_dirs`.
        let sweep_folders = folders.clone();
        let sweep_blocked = blocked_dirs.clone();
        let resolved_folders = tokio::task::spawn_blocking(move || {
            let resolved: Vec<ResolvedFolder> = sweep_folders
                .iter()
                .map(|f| ResolvedFolder {
                    folder: f.clone(),
                    canon_root: std::fs::canonicalize(&f.path).ok(),
                })
                .collect();
            sweep_orphan_staging_files(&sweep_folders, &sweep_blocked);
            resolved
        })
        .await
        .unwrap_or_else(|_| {
            folders.into_iter().map(|folder| ResolvedFolder { folder, canon_root: None }).collect()
        });

        let inner = Arc::new(Inner {
            addresses: bound_addresses,
            port,
            passive_port_range: passive_range,
            network_interface,
            own_nets: Mutex::new(own_nets),
            allow_loopback_for_tests,
            allowed_ips: config.allowed_ips,
            idle_timeout: config.idle_timeout,
            server_idle_timeout: config.server_idle_timeout,
            max_upload_bytes: config.max_upload_bytes,
            max_session_upload_bytes: config.max_session_upload_bytes,
            max_total_upload_bytes: config.max_total_upload_bytes,
            tls_store,
            blocked_dirs,
            runtime: tokio::runtime::Handle::current(),
            state: Mutex::new(DynamicState {
                folders: resolved_folders,
                folders_gen: 0,
                username,
                password,
                require_tls: config.require_tls,
                only_paired_ips: config.only_paired_ips,
                tls_config: tls.config,
                cert_fingerprint: tls.fingerprint,
                tls_rotation_gen: 0,
                ended: None,
                session_epoch: CancellationToken::new(),
                last_activity: Instant::now(),
            }),
            auth_tracker: Mutex::new(AuthTracker::new()),
            per_ip_conns: Mutex::new(HashMap::new()),
            pre_auth_conns: Mutex::new(PreAuthSlots::default()),
            active_connections: AtomicUsize::new(0),
            authenticated_connections: AtomicUsize::new(0),
            active_uploads: AtomicUsize::new(0),
            total_uploaded_bytes: AtomicU64::new(0),
            tls_reuse_rejections: AtomicU64::new(0),
            stop: CancellationToken::new(),
            notify,
        });

        let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        for (local_ip, listener) in listeners {
            tokio::spawn(accept_loop(inner.clone(), local_ip, listener, slots.clone()));
        }
        if inner.server_idle_timeout.is_some() {
            tokio::spawn(server_idle_watchdog(inner.clone()));
        }

        tracing::info!(
            port,
            require_tls = config.require_tls,
            only_paired_ips = config.only_paired_ips,
            interfaces = inner.addresses.len(),
            "LAN FTP server started"
        );
        (inner.notify)();
        Ok(Self { inner })
    }

    /// Returns the current server status snapshot.
    pub fn status(&self) -> FtpStatus {
        let state = self.inner.lock_state();
        let scheme = if state.require_tls { "ftpes" } else { "ftp" };
        let urls = self
            .inner
            .addresses
            .iter()
            .map(|ip| format!("{scheme}://{}:{}@{ip}:{}", state.username, state.password, self.inner.port))
            .collect();
        FtpStatus {
            running: state.ended.is_none(),
            ended: state.ended,
            addresses: self.inner.addresses.clone(),
            port: self.inner.port,
            passive_port_range: self.inner.passive_port_range,
            username: state.username.clone(),
            password: state.password.clone(),
            urls,
            require_tls: state.require_tls,
            only_paired_ips: state.only_paired_ips,
            cert_fingerprint: state.cert_fingerprint.clone(),
            active_connections: self.inner.authenticated_connections.load(Ordering::Relaxed),
            tls_reuse_rejections: self.inner.tls_reuse_rejections.load(Ordering::Relaxed),
            folders: state.folders.iter().map(|rf| rf.folder.clone()).collect(),
        }
    }

    /// Replaces the shared folders list live without restarting the listener.
    /// If any previously shared folder was removed, changed path, or downgraded
    /// from writable to read-only, active sessions and in-flight transfers are
    /// cancelled immediately. Any newly added folder roots are canonicalized on
    /// the blocking pool so callers on a UI thread never stall on disk I/O.
    pub fn update_folders(&self, folders: Vec<FtpFolder>) {
        let new_folders = sanitize_folders(folders);
        let (disconnect, folders_gen, pending_paths) = {
            let mut state = self.inner.lock_state();
            let restricted = state.folders.iter().any(|old| {
                !new_folders.iter().any(|new| {
                    new.name == old.folder.name
                        && new.path == old.folder.path
                        && (!old.folder.writable || new.writable)
                })
            });
            let mut resolved = Vec::with_capacity(new_folders.len());
            let mut pending = Vec::new();
            for folder in new_folders {
                let cached = state
                    .folders
                    .iter()
                    .find(|old| old.folder.path == folder.path)
                    .and_then(|old| old.canon_root.clone());
                if cached.is_none() {
                    pending.push(folder.path.clone());
                }
                resolved.push(ResolvedFolder { folder, canon_root: cached });
            }
            state.folders = resolved;
            state.folders_gen = state.folders_gen.wrapping_add(1);
            state.last_activity = Instant::now();
            let tok = if restricted {
                Some(std::mem::replace(&mut state.session_epoch, CancellationToken::new()))
            } else {
                None
            };
            (tok, state.folders_gen, pending)
        };
        if let Some(tok) = disconnect {
            tok.cancel();
        }
        (self.inner.notify)();
        if !pending_paths.is_empty() {
            let inner = self.inner.clone();
            self.inner.runtime.spawn_blocking(move || {
                let resolved: Vec<(PathBuf, Option<PathBuf>)> = pending_paths
                    .into_iter()
                    .map(|p| {
                        let canon = std::fs::canonicalize(&p).ok();
                        (p, canon)
                    })
                    .collect();
                let mut state = inner.lock_state();
                if state.folders_gen != folders_gen || state.ended.is_some() {
                    return;
                }
                for rf in &mut state.folders {
                    if rf.canon_root.is_none()
                        && let Some((_, canon)) = resolved.iter().find(|(p, _)| *p == rf.folder.path)
                    {
                        rf.canon_root = canon.clone();
                    }
                }
            });
        }
    }

    /// Generates fresh per-session credentials and disconnects existing sessions
    /// immediately in memory, then regenerates and persists a fresh FTPS
    /// certificate on the blocking pool so UI/dispatch threads never stall on
    /// key generation, Keychain/DPAPI IPC, or disk I/O.
    pub fn rotate_credentials(&self) {
        let (old_epoch, rot_gen) = {
            let mut state = self.inner.lock_state();
            state.username = generate_username();
            state.password = generate_password();
            state.tls_rotation_gen = state.tls_rotation_gen.wrapping_add(1);
            state.last_activity = Instant::now();
            let epoch = std::mem::replace(&mut state.session_epoch, CancellationToken::new());
            (epoch, state.tls_rotation_gen)
        };
        self.inner.tls_reuse_rejections.store(0, Ordering::Relaxed);
        old_epoch.cancel();
        tracing::info!("LAN FTP credentials rotated");
        (self.inner.notify)();

        let inner = self.inner.clone();
        self.inner.runtime.spawn_blocking(move || {
            if inner.stop.is_cancelled() {
                return;
            }
            let Ok(mat) = generate_self_signed_cert_material("NectarLink FTP", &inner.addresses) else {
                tracing::warn!("can't regenerate FTPS certificate on credential rotation");
                return;
            };
            if let Some(store) = &inner.tls_store {
                save_tls_material(store, &mat);
            }
            let Ok(new_tls) = build_self_signed_server_tls(mat.cert_der, mat.key_pkcs8) else {
                tracing::warn!("can't build regenerated FTPS TLS config");
                return;
            };
            {
                let mut state = inner.lock_state();
                if state.tls_rotation_gen != rot_gen || state.ended.is_some() {
                    return;
                }
                state.tls_config = new_tls.config;
                state.cert_fingerprint = new_tls.fingerprint;
            }
            tracing::info!("LAN FTP TLS certificate rotated");
            (inner.notify)();
        });
    }

    /// Updates whether Explicit FTPS is required. Turning encryption ON
    /// disconnects any existing sessions so no unencrypted session continues.
    pub fn set_require_tls(&self, require_tls: bool) {
        let disconnect = {
            let mut state = self.inner.lock_state();
            let changed = state.require_tls != require_tls;
            state.require_tls = require_tls;
            state.last_activity = Instant::now();
            if changed && require_tls {
                Some(std::mem::replace(&mut state.session_epoch, CancellationToken::new()))
            } else {
                None
            }
        };
        if !require_tls {
            self.inner.tls_reuse_rejections.store(0, Ordering::Relaxed);
        }
        if let Some(tok) = disconnect {
            tok.cancel();
        }
        (self.inner.notify)();
    }

    /// Updates whether connections are restricted to paired phones' current IPs.
    pub fn set_only_paired_ips(&self, only_paired_ips: bool) {
        let disconnect = {
            let mut state = self.inner.lock_state();
            let changed = state.only_paired_ips != only_paired_ips;
            state.only_paired_ips = only_paired_ips;
            state.last_activity = Instant::now();
            if changed && only_paired_ips {
                Some(std::mem::replace(&mut state.session_epoch, CancellationToken::new()))
            } else {
                None
            }
        };
        if let Some(tok) = disconnect {
            tok.cancel();
        }
        (self.inner.notify)();
    }

    /// Stops the server and closes all listeners and active connections.
    pub fn stop(&self) {
        self.inner.end(FtpEnded::Stopped);
    }
}

impl Drop for FtpServer {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Inner {
    fn lock_state(&self) -> std::sync::MutexGuard<'_, DynamicState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn touch_activity(&self) {
        self.lock_state().last_activity = Instant::now();
    }

    fn end(&self, why: FtpEnded) {
        let changed = {
            let mut state = self.lock_state();
            if state.ended.is_none() {
                state.ended = Some(why);
                true
            } else {
                false
            }
        };
        self.stop.cancel();
        if changed {
            tracing::info!(reason = ?why, "LAN FTP server stopped");
            (self.notify)();
        }
    }

    /// Checks whether `peer_ip` is allowed to connect right now.
    fn admits_peer(&self, peer_ip: IpAddr) -> bool {
        let peer = peer_ip.to_canonical();
        let lan_ok = if self.allow_loopback_for_tests && peer.is_loopback() {
            true
        } else {
            let nets = self.own_nets.lock().unwrap_or_else(|e| e.into_inner());
            is_admitted_ftp_peer(peer, &nets)
        };
        if !lan_ok {
            return false;
        }
        let only_paired = self.lock_state().only_paired_ips;
        if !only_paired {
            return true;
        }
        let Some(provider) = &self.allowed_ips else {
            return false;
        };
        provider().into_iter().any(|ip| ip.to_canonical() == peer)
    }

    fn is_auth_blocked(&self, ip: IpAddr) -> bool {
        self.auth_tracker.lock().unwrap_or_else(|e| e.into_inner()).is_blocked(ip, Instant::now())
    }

    fn verify_credentials(&self, user: &str, pass: &str) -> bool {
        let state = self.lock_state();
        let user_ok = ct_eq(user.as_bytes(), state.username.as_bytes());
        let pass_ok = ct_eq(pass.as_bytes(), state.password.as_bytes());
        user_ok & pass_ok
    }

    /// Atomically checks rate limits, verifies credentials, and updates failure
    /// tracking so concurrent connections from one IP cannot race past
    /// [`MAX_AUTH_FAILURES`].
    fn authenticate_peer(&self, ip: IpAddr, user: &str, pass: &str, now: Instant) -> AuthOutcome {
        let mut tracker = self.auth_tracker.lock().unwrap_or_else(|e| e.into_inner());
        if tracker.is_blocked(ip, now) {
            return AuthOutcome::Blocked;
        }
        if self.verify_credentials(user, pass) {
            tracker.clear_ip(ip);
            AuthOutcome::Ok
        } else if tracker.record_failure(ip, now) {
            AuthOutcome::Blocked
        } else {
            AuthOutcome::Failed
        }
    }

    fn snapshot_folders(&self) -> Vec<FtpFolder> {
        self.lock_state().folders.iter().map(|rf| rf.folder.clone()).collect()
    }

    fn is_share_writable(&self, share_name: &str, canon_root: &Path) -> bool {
        let state = self.lock_state();
        state.folders.iter().any(|rf| {
            rf.folder.writable && rf.folder.name == share_name && rf.canon_root.as_deref() == Some(canon_root)
        })
    }

    fn require_tls(&self) -> bool {
        self.lock_state().require_tls
    }

    fn tls_config(&self) -> Arc<ServerConfig> {
        self.lock_state().tls_config.clone()
    }

    fn session_epoch(&self) -> CancellationToken {
        self.lock_state().session_epoch.clone()
    }

    fn acquire_ip_slot(&self, ip: IpAddr) -> bool {
        let mut map = self.per_ip_conns.lock().unwrap_or_else(|e| e.into_inner());
        let count = map.entry(ip).or_insert(0);
        if *count >= MAX_CONNECTIONS_PER_IP {
            return false;
        }
        *count += 1;
        true
    }

    fn release_ip_slot(&self, ip: IpAddr) {
        let mut map = self.per_ip_conns.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = map.get_mut(&ip) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                map.remove(&ip);
            }
        }
    }

    fn acquire_pre_auth_slot(&self, ip: IpAddr) -> bool {
        let mut slots = self.pre_auth_conns.lock().unwrap_or_else(|e| e.into_inner());
        if slots.total >= MAX_PRE_AUTH_CONNECTIONS {
            return false;
        }
        let ip_count = slots.per_ip.get(&ip).copied().unwrap_or(0);
        if ip_count >= MAX_PRE_AUTH_PER_IP {
            return false;
        }
        slots.total += 1;
        *slots.per_ip.entry(ip).or_insert(0) += 1;
        true
    }

    fn release_pre_auth_slot(&self, ip: IpAddr) {
        let mut slots = self.pre_auth_conns.lock().unwrap_or_else(|e| e.into_inner());
        slots.total = slots.total.saturating_sub(1);
        if let Some(count) = slots.per_ip.get_mut(&ip) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                slots.per_ip.remove(&ip);
            }
        }
    }

    fn reserve_upload_bytes(&self, delta: u64) -> bool {
        let mut cur = self.total_uploaded_bytes.load(Ordering::Relaxed);
        loop {
            let next = cur.saturating_add(delta);
            if next > self.max_total_upload_bytes {
                return false;
            }
            match self.total_uploaded_bytes.compare_exchange_weak(
                cur,
                next,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return true,
                Err(actual) => cur = actual,
            }
        }
    }

    fn release_upload_bytes(&self, amount: u64) {
        let mut cur = self.total_uploaded_bytes.load(Ordering::Relaxed);
        loop {
            let next = cur.saturating_sub(amount);
            match self.total_uploaded_bytes.compare_exchange_weak(
                cur,
                next,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return,
                Err(actual) => cur = actual,
            }
        }
    }

    fn upload_space_margin(&self) -> u64 {
        let concurrent = self.active_uploads.load(Ordering::Relaxed).max(1) as u64;
        SPACE_MARGIN.saturating_add(concurrent.saturating_mul(SPACE_CHECK_INTERVAL))
    }

    /// Binds a one-shot passive data listener on `local_ip` using randomized
    /// port selection within the configured passive port range.
    async fn bind_passive(&self, local_ip: Ipv4Addr) -> std::io::Result<(TcpListener, u16)> {
        let (start, end) = self.passive_port_range;
        if start == 0 && end == 0 {
            let listener = TcpListener::bind((local_ip, 0)).await?;
            let port = listener.local_addr()?.port();
            return Ok((listener, port));
        }
        let span = usize::from(end.saturating_sub(start)) + 1;
        let mut last_err = None;
        if span <= 256 {
            let mut offsets: Vec<u16> = (0..span as u16).collect();
            for i in (1..offsets.len()).rev() {
                let j = rand::random_range(0..=i);
                offsets.swap(i, j);
            }
            for off in offsets {
                let port = start + off;
                match TcpListener::bind((local_ip, port)).await {
                    Ok(listener) => return Ok((listener, port)),
                    Err(e) => last_err = Some(e),
                }
            }
        } else {
            let base = rand::random_range(0..span);
            for step in 0..span {
                let port = start + ((base + step) % span) as u16;
                match TcpListener::bind((local_ip, port)).await {
                    Ok(listener) => return Ok((listener, port)),
                    Err(e) => last_err = Some(e),
                }
            }
        }
        Err(last_err
            .unwrap_or_else(|| std::io::Error::new(ErrorKind::AddrInUse, "no passive port available")))
    }
}

fn normalize_passive_range(range: (u16, u16)) -> (u16, u16) {
    if range == (0, 0) {
        return (0, 0);
    }
    let start = range.0.max(1024);
    let end = range.1.max(start);
    (start, end)
}

async fn bind_control_listeners(
    addresses: &[Ipv4Addr],
    requested_port: u16,
    fallback_ephemeral: bool,
) -> Result<(Vec<(Ipv4Addr, TcpListener)>, u16), FtpStartError> {
    match try_bind_each(addresses, requested_port).await {
        Ok(bound) => Ok(bound),
        Err(FtpStartError::Io(e))
            if requested_port != 0 && fallback_ephemeral && e.kind() == ErrorKind::AddrInUse =>
        {
            tracing::info!(port = requested_port, "FTP control port busy, falling back to ephemeral port");
            try_bind_each(addresses, 0).await
        }
        Err(e) => Err(e),
    }
}

async fn try_bind_each(
    addresses: &[Ipv4Addr],
    mut port: u16,
) -> Result<(Vec<(Ipv4Addr, TcpListener)>, u16), FtpStartError> {
    let mut listeners = Vec::new();
    let mut last_err = None;
    for &ip in addresses {
        match TcpListener::bind((ip, port)).await {
            Ok(listener) => {
                if port == 0 {
                    port = listener.local_addr().map_err(FtpStartError::Io)?.port();
                }
                listeners.push((ip, listener));
            }
            Err(e) => {
                tracing::info!(
                    error = %e,
                    kind = address_kind(IpAddr::V4(ip)),
                    "can't bind LAN FTP listener on one address"
                );
                last_err = Some(e);
            }
        }
    }
    match (listeners.is_empty(), last_err) {
        (true, Some(e)) => Err(FtpStartError::Io(e)),
        (true, None) => Err(FtpStartError::NoNetwork),
        (false, _) => Ok((listeners, port)),
    }
}

async fn server_idle_watchdog(inner: Arc<Inner>) {
    let Some(limit) = inner.server_idle_timeout else {
        return;
    };
    let tick = (limit / 6).clamp(Duration::from_millis(50), Duration::from_secs(30));
    let mut last_net_refresh = Instant::now();
    loop {
        tokio::select! {
            _ = inner.stop.cancelled() => return,
            _ = tokio::time::sleep(tick) => {}
        }
        // Refresh local interface subnets periodically so network changes don't leave stale own_nets.
        if !inner.allow_loopback_for_tests && last_net_refresh.elapsed() >= Duration::from_secs(30) {
            last_net_refresh = Instant::now();
            let iface = inner.network_interface.clone();
            if let Ok((_, nets)) =
                tokio::task::spawn_blocking(move || lan_bind_context_for_interface(iface.as_deref())).await
            {
                *inner.own_nets.lock().unwrap_or_else(|e| e.into_inner()) = filter_ftp_own_nets(nets);
            }
        }
        // Only authenticated connections keep the server alive; unauthenticated
        // probes/slowloris sockets must never defeat the idle auto-stop.
        if inner.authenticated_connections.load(Ordering::Relaxed) > 0 {
            inner.touch_activity();
            continue;
        }
        let elapsed = inner.lock_state().last_activity.elapsed();
        if elapsed >= limit {
            inner.end(FtpEnded::IdleTimeout);
            return;
        }
    }
}

struct ConnAuthState {
    authenticated: AtomicBool,
}

impl ConnAuthState {
    fn new() -> Self {
        Self { authenticated: AtomicBool::new(false) }
    }
}

struct ConnGuard {
    inner: Arc<Inner>,
    peer_ip: IpAddr,
    auth: Arc<ConnAuthState>,
}

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.inner.release_ip_slot(self.peer_ip);
        self.inner.active_connections.fetch_sub(1, Ordering::Relaxed);
        if self.auth.authenticated.load(Ordering::Acquire) {
            self.inner.authenticated_connections.fetch_sub(1, Ordering::Relaxed);
            self.inner.touch_activity();
            (self.inner.notify)();
        } else {
            self.inner.release_pre_auth_slot(self.peer_ip);
        }
    }
}

async fn accept_loop(inner: Arc<Inner>, local_ip: Ipv4Addr, listener: TcpListener, slots: Arc<Semaphore>) {
    loop {
        let accepted = tokio::select! {
            _ = inner.stop.cancelled() => return,
            res = listener.accept() => res,
        };
        let (stream, peer) = match accepted {
            Ok(pair) => pair,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let peer_ip = peer.ip().to_canonical();
        if !inner.admits_peer(peer_ip) {
            tracing::info!(kind = address_kind(peer_ip), "rejected FTP connection from disallowed peer");
            drop(stream);
            continue;
        }
        if inner.is_auth_blocked(peer_ip) {
            tracing::info!(kind = address_kind(peer_ip), "rejected FTP connection from rate-limited peer");
            drop(stream);
            continue;
        }
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            tracing::info!(kind = address_kind(peer_ip), "rejected FTP connection: global limit reached");
            drop(stream);
            continue;
        };
        if !inner.acquire_ip_slot(peer_ip) {
            tracing::info!(kind = address_kind(peer_ip), "rejected FTP connection: per-IP limit reached");
            drop(stream);
            continue;
        }
        if !inner.acquire_pre_auth_slot(peer_ip) {
            inner.release_ip_slot(peer_ip);
            tracing::info!(kind = address_kind(peer_ip), "rejected FTP connection: pre-auth limit reached");
            drop(stream);
            continue;
        }
        let _ = stream.set_nodelay(true);
        inner.active_connections.fetch_add(1, Ordering::Relaxed);
        let auth = Arc::new(ConnAuthState::new());
        let guard = ConnGuard { inner: inner.clone(), peer_ip, auth: auth.clone() };
        let epoch = inner.session_epoch();
        let inner_conn = inner.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _guard = guard;
            tracing::info!(kind = address_kind(peer_ip), "FTP client connected");
            tokio::select! {
                _ = inner_conn.stop.cancelled() => {}
                _ = epoch.cancelled() => {}
                _ = handle_connection(inner_conn.clone(), stream, local_ip, peer_ip, auth) => {}
            }
            tracing::info!(kind = address_kind(peer_ip), "FTP client disconnected");
        });
    }
}

// ---- Control & Data stream wrappers ----

enum ControlStream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::server::TlsStream<TcpStream>>),
    Closed,
}

impl ControlStream {
    fn is_tls(&self) -> bool {
        matches!(self, Self::Tls(_))
    }

    async fn read_buf_chunk(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf).await,
            Self::Tls(s) => s.read(buf).await,
            Self::Closed => Err(std::io::Error::from(ErrorKind::BrokenPipe)),
        }
    }

    async fn write_all_bytes(&mut self, data: &[u8]) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => {
                s.write_all(data).await?;
                s.flush().await
            }
            Self::Tls(s) => {
                s.write_all(data).await?;
                s.flush().await
            }
            Self::Closed => Err(std::io::Error::from(ErrorKind::BrokenPipe)),
        }
    }

    async fn shutdown_clean(&mut self) {
        let _ = match self {
            Self::Plain(s) => s.shutdown().await,
            Self::Tls(s) => s.shutdown().await,
            Self::Closed => Ok(()),
        };
    }
}

enum DataStream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::server::TlsStream<TcpStream>>),
}

impl DataStream {
    async fn read_chunk(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf).await,
            Self::Tls(s) => s.read(buf).await,
        }
    }

    async fn write_all_bytes(&mut self, data: &[u8]) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => s.write_all(data).await,
            Self::Tls(s) => s.write_all(data).await,
        }
    }

    async fn finish(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => {
                s.flush().await?;
                s.shutdown().await
            }
            Self::Tls(s) => {
                s.flush().await?;
                s.shutdown().await
            }
        }
    }
}

struct LineReader {
    buf: Vec<u8>,
}

impl LineReader {
    fn new() -> Self {
        Self { buf: Vec::with_capacity(512) }
    }

    fn has_buffered_data(&self) -> bool {
        !self.buf.is_empty()
    }

    /// Reads one CRLF/LF-terminated FTP command line up to [`MAX_CMD_LINE`]
    /// before the absolute `deadline`.
    async fn read_line(
        &mut self,
        stream: &mut ControlStream,
        deadline: Instant,
    ) -> Result<Option<String>, LineError> {
        loop {
            if let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
                let mut line = self.buf.drain(..=pos).collect::<Vec<u8>>();
                while line.last().is_some_and(|&b| b == b'\n' || b == b'\r') {
                    line.pop();
                }
                if line.iter().any(|&b| b == 0 || (b < 0x20 && b != b'\t') || b == 0x7F) {
                    return Err(LineError::InvalidControl);
                }
                let text = String::from_utf8(line).map_err(|_| LineError::InvalidUtf8)?;
                return Ok(Some(text));
            }
            if self.buf.len() >= MAX_CMD_LINE {
                return Err(LineError::TooLong);
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return Err(LineError::Timeout);
            };
            let mut chunk = [0u8; 1024];
            let max_read = (MAX_CMD_LINE - self.buf.len()).min(chunk.len());
            let n = tokio::time::timeout(remaining, stream.read_buf_chunk(&mut chunk[..max_read]))
                .await
                .map_err(|_| LineError::Timeout)?
                .map_err(|_| LineError::Io)?;
            if n == 0 {
                return Ok(None);
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }
}

enum LineError {
    Timeout,
    TooLong,
    InvalidUtf8,
    InvalidControl,
    Io,
}

async fn send_reply(stream: &mut ControlStream, code: u16, msg: &str) -> std::io::Result<()> {
    let line = format!("{code} {msg}\r\n");
    tokio::time::timeout(CTRL_WRITE_TIMEOUT, stream.write_all_bytes(line.as_bytes()))
        .await
        .map_err(|_| std::io::Error::new(ErrorKind::TimedOut, "control write timed out"))?
}

async fn send_raw(stream: &mut ControlStream, raw: &str) -> std::io::Result<()> {
    tokio::time::timeout(CTRL_WRITE_TIMEOUT, stream.write_all_bytes(raw.as_bytes()))
        .await
        .map_err(|_| std::io::Error::new(ErrorKind::TimedOut, "control write timed out"))?
}

struct SessionState {
    peer_ip: IpAddr,
    local_ip: Ipv4Addr,
    pending_user: Option<String>,
    authenticated: bool,
    cwd: String,
    pbsz_set: bool,
    data_tls: bool,
    /// Per-control-connection random token embedded in TLS resumption tickets
    /// so FTPS data channels must resume this exact control connection's TLS session.
    control_tls_token: Option<[u8; 16]>,
    /// The `ServerConfig` used when upgrading this control connection via
    /// `AUTH TLS`, kept so data-channel resumption stays consistent even if a
    /// background certificate rotation installs a new `ServerConfig` for future
    /// connections.
    control_tls_config: Option<Arc<ServerConfig>>,
    rest_offset: u64,
    rename_from: Option<String>,
    passive: Option<TcpListener>,
    uploaded_bytes: u64,
}

impl SessionState {
    fn new(local_ip: Ipv4Addr, peer_ip: IpAddr) -> Self {
        Self {
            peer_ip,
            local_ip,
            pending_user: None,
            authenticated: false,
            cwd: "/".to_owned(),
            pbsz_set: false,
            data_tls: false,
            control_tls_token: None,
            control_tls_config: None,
            rest_offset: 0,
            rename_from: None,
            passive: None,
            uploaded_bytes: 0,
        }
    }

    /// Validates that data-channel preconditions (`PROT P` when TLS is required,
    /// and a bound `PASV`/`EPSV` listener) are satisfied before performing
    /// filesystem work or sending `150`.
    fn check_data_ready(&self, inner: &Inner) -> Result<(), (u16, &'static str)> {
        if inner.require_tls() && !self.data_tls {
            return Err((522, "Data connection must use TLS (send PBSZ 0 and PROT P)"));
        }
        if self.data_tls && self.control_tls_token.is_none() {
            return Err((522, "Control channel must use TLS before protected data transfer"));
        }
        if self.passive.is_none() {
            return Err((425, "Use PASV or EPSV first"));
        }
        Ok(())
    }

    async fn open_data_channel(&mut self, inner: &Inner) -> Result<DataStream, (u16, &'static str)> {
        self.check_data_ready(inner)?;
        let Some(listener) = self.passive.take() else {
            return Err((425, "Use PASV or EPSV first"));
        };
        let expected_peer = self.peer_ip.to_canonical();
        let deadline = Instant::now() + DATA_CONNECT_TIMEOUT;
        let mut wrong_peers = 0usize;
        let tcp = loop {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return Err((425, "Data connection timed out"));
            };
            let accepted = match tokio::time::timeout(remaining, listener.accept()).await {
                Ok(Ok(pair)) => pair,
                Ok(Err(_)) => return Err((425, "Data connection failed")),
                Err(_) => return Err((425, "Data connection timed out")),
            };
            let (stream, addr) = accepted;
            if addr.ip().to_canonical() == expected_peer {
                let _ = stream.set_nodelay(true);
                break stream;
            }
            wrong_peers = wrong_peers.saturating_add(1);
            if wrong_peers <= 4 {
                tracing::warn!(
                    kind = address_kind(addr.ip()),
                    "dropped passive data connection from mismatched peer"
                );
            }
            drop(stream);
            // Brief backoff if an unauthorized LAN host floods probes, without
            // aborting the legitimate client's passive listener.
            if wrong_peers >= 8 {
                let pause = Duration::from_millis(25).min(deadline.saturating_duration_since(Instant::now()));
                if !pause.is_zero() {
                    tokio::time::sleep(pause).await;
                }
            }
        };
        drop(listener);
        if self.data_tls {
            let (Some(expected_token), Some(tls_config)) =
                (self.control_tls_token, self.control_tls_config.clone())
            else {
                return Err((425, "Control channel TLS session required"));
            };
            let acceptor = TlsAcceptor::from(tls_config);
            let tls = tokio::time::timeout(
                TLS_HANDSHAKE_TIMEOUT,
                acceptor.accept_with(tcp, |conn| conn.set_resumption_data(&expected_token)),
            )
            .await
            .map_err(|_| (425, "Data TLS handshake timed out"))?
            .map_err(|_| (425, "Data TLS handshake failed"))?;
            let (_, server_conn) = tls.get_ref();
            let resumed = server_conn.handshake_kind() == Some(HandshakeKind::Resumed);
            let token_ok =
                server_conn.received_resumption_data().is_some_and(|data| ct_eq(data, &expected_token));
            if !(resumed && token_ok) {
                tracing::warn!(
                    kind = address_kind(self.peer_ip),
                    resumed,
                    "rejected FTPS data connection without control TLS session reuse"
                );
                let prev = inner.tls_reuse_rejections.fetch_add(1, Ordering::Relaxed);
                if prev == 0 {
                    (inner.notify)();
                }
                return Err((425, "TLS session reuse required for data connection"));
            }
            if inner.tls_reuse_rejections.swap(0, Ordering::Relaxed) > 0 {
                (inner.notify)();
            }
            Ok(DataStream::Tls(Box::new(tls)))
        } else {
            Ok(DataStream::Plain(tcp))
        }
    }
}

async fn handle_connection(
    inner: Arc<Inner>,
    tcp: TcpStream,
    local_ip: Ipv4Addr,
    peer_ip: IpAddr,
    conn_auth: Arc<ConnAuthState>,
) {
    let mut stream = ControlStream::Plain(tcp);
    let mut reader = LineReader::new();
    let mut sess = SessionState::new(local_ip, peer_ip);
    let pre_auth_deadline = Instant::now() + PRE_AUTH_TIMEOUT.min(inner.idle_timeout);
    let mut pre_auth_cmds = 0usize;
    let mut total_cmds = 0usize;
    let mut consecutive_errors = 0usize;

    if send_reply(&mut stream, 220, "NectarLink FTP ready").await.is_err() {
        return;
    }

    loop {
        let deadline =
            if sess.authenticated { Instant::now() + inner.idle_timeout } else { pre_auth_deadline };
        let line = match reader.read_line(&mut stream, deadline).await {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(LineError::Timeout) => {
                let _ = send_reply(&mut stream, 421, "Connection timed out due to inactivity").await;
                break;
            }
            Err(LineError::TooLong) => {
                let _ = send_reply(&mut stream, 500, "Command line too long").await;
                break;
            }
            Err(LineError::InvalidUtf8) => {
                consecutive_errors += 1;
                if consecutive_errors >= MAX_CONSECUTIVE_ERRORS {
                    let _ = send_reply(&mut stream, 421, "Too many errors").await;
                    break;
                }
                if send_reply(&mut stream, 501, "Invalid UTF-8 command").await.is_err() {
                    break;
                }
                continue;
            }
            Err(LineError::InvalidControl) => {
                consecutive_errors += 1;
                if consecutive_errors >= MAX_CONSECUTIVE_ERRORS {
                    let _ = send_reply(&mut stream, 421, "Too many errors").await;
                    break;
                }
                if send_reply(&mut stream, 501, "Invalid control character").await.is_err() {
                    break;
                }
                continue;
            }
            Err(LineError::Io) => break,
        };

        total_cmds += 1;
        if total_cmds > MAX_COMMANDS_PER_SESSION {
            let _ = send_reply(&mut stream, 421, "Session command limit reached").await;
            break;
        }
        if !sess.authenticated {
            pre_auth_cmds += 1;
            if pre_auth_cmds > MAX_PRE_AUTH_COMMANDS {
                let _ = send_reply(&mut stream, 421, "Too many commands before login").await;
                break;
            }
        } else {
            inner.touch_activity();
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (cmd_raw, arg) = match trimmed.split_once(' ') {
            Some((c, rest)) => (c, rest.trim_start()),
            None => (trimmed, ""),
        };
        let cmd = cmd_raw.to_ascii_uppercase();

        // Any command other than RNTO clears a pending RNFR.
        if cmd != "RNTO" {
            sess.rename_from = None;
        }
        // Any command other than RETR/APPE/STOR/REST clears a pending REST offset.
        if !matches!(cmd.as_str(), "REST" | "RETR" | "STOR" | "APPE") {
            sess.rest_offset = 0;
        }

        match cmd.as_str() {
            "QUIT" => {
                let _ = send_reply(&mut stream, 221, "Goodbye").await;
                break;
            }
            "NOOP" => {
                consecutive_errors = 0;
                if send_reply(&mut stream, 200, "OK").await.is_err() {
                    break;
                }
            }
            "CLNT" => {
                consecutive_errors = 0;
                if send_reply(&mut stream, 200, "Noted").await.is_err() {
                    break;
                }
            }
            "FEAT" => {
                consecutive_errors = 0;
                let feat = "211-Features:\r\n AUTH TLS\r\n PBSZ\r\n PROT\r\n UTF8\r\n SIZE\r\n MDTM\r\n MLST type*;size*;modify*;perm*;\r\n MLSD\r\n REST STREAM\r\n PASV\r\n EPSV\r\n TVFS\r\n211 End\r\n";
                if send_raw(&mut stream, feat).await.is_err() {
                    break;
                }
            }
            "OPTS" => {
                let upper = arg.to_ascii_uppercase();
                if upper == "UTF8 ON" || upper == "UTF8" {
                    consecutive_errors = 0;
                    if send_reply(&mut stream, 200, "UTF8 mode enabled").await.is_err() {
                        break;
                    }
                } else {
                    consecutive_errors += 1;
                    if consecutive_errors >= MAX_CONSECUTIVE_ERRORS {
                        let _ = send_reply(&mut stream, 421, "Too many errors").await;
                        break;
                    }
                    if send_reply(&mut stream, 501, "Unsupported option").await.is_err() {
                        break;
                    }
                }
            }
            "SYST" => {
                consecutive_errors = 0;
                if send_reply(&mut stream, 215, "UNIX Type: L8").await.is_err() {
                    break;
                }
            }
            "AUTH" => {
                if sess.authenticated {
                    if send_reply(&mut stream, 503, "Already logged in").await.is_err() {
                        break;
                    }
                    continue;
                }
                let mech = arg.to_ascii_uppercase();
                if mech != "TLS" && mech != "SSL" {
                    if send_reply(&mut stream, 504, "Unsupported AUTH mechanism").await.is_err() {
                        break;
                    }
                    continue;
                }
                if stream.is_tls() {
                    if send_reply(&mut stream, 534, "Already using TLS").await.is_err() {
                        break;
                    }
                    continue;
                }
                // Refuse pipelined bytes before STARTTLS (prevents CVE-2011-0411 injection).
                if reader.has_buffered_data() {
                    let _ = send_reply(&mut stream, 500, "Pipelined data before AUTH TLS rejected").await;
                    break;
                }
                if send_reply(&mut stream, 234, "Proceed with negotiation").await.is_err() {
                    break;
                }
                let prev_stream = std::mem::replace(&mut stream, ControlStream::Closed);
                let ControlStream::Plain(tcp) = prev_stream else {
                    break;
                };
                let token: [u8; 16] = rand::random();
                let tls_config = inner.tls_config();
                let acceptor = TlsAcceptor::from(tls_config.clone());
                let handshake_timeout =
                    TLS_HANDSHAKE_TIMEOUT.min(pre_auth_deadline.saturating_duration_since(Instant::now()));
                match tokio::time::timeout(
                    handshake_timeout,
                    acceptor.accept_with(tcp, |conn| conn.set_resumption_data(&token)),
                )
                .await
                {
                    Ok(Ok(tls_stream)) => {
                        stream = ControlStream::Tls(Box::new(tls_stream));
                        // Reset pre-TLS state after upgrading.
                        sess.pending_user = None;
                        sess.authenticated = false;
                        sess.pbsz_set = false;
                        sess.data_tls = false;
                        sess.control_tls_token = Some(token);
                        sess.control_tls_config = Some(tls_config);
                        sess.passive = None;
                        tracing::info!(kind = address_kind(peer_ip), "FTP control channel upgraded to TLS");
                    }
                    _ => {
                        tracing::info!(kind = address_kind(peer_ip), "FTP control TLS handshake failed");
                        break;
                    }
                }
            }
            "CCC" => {
                if send_reply(&mut stream, 533, "Clear command channel not allowed").await.is_err() {
                    break;
                }
            }
            "PBSZ" => {
                if !stream.is_tls() {
                    if send_reply(&mut stream, 503, "AUTH TLS required before PBSZ").await.is_err() {
                        break;
                    }
                } else if arg != "0" {
                    if send_reply(&mut stream, 501, "Only PBSZ 0 is supported").await.is_err() {
                        break;
                    }
                } else {
                    sess.pbsz_set = true;
                    if send_reply(&mut stream, 200, "PBSZ=0").await.is_err() {
                        break;
                    }
                }
            }
            "PROT" => {
                if !stream.is_tls() || !sess.pbsz_set {
                    if send_reply(&mut stream, 503, "Send AUTH TLS and PBSZ 0 first").await.is_err() {
                        break;
                    }
                    continue;
                }
                match arg.to_ascii_uppercase().as_str() {
                    "P" => {
                        sess.data_tls = true;
                        if send_reply(&mut stream, 200, "Protection level set to Private").await.is_err() {
                            break;
                        }
                    }
                    "C" => {
                        if inner.require_tls() {
                            if send_reply(&mut stream, 534, "Data channel encryption required").await.is_err()
                            {
                                break;
                            }
                        } else {
                            sess.data_tls = false;
                            if send_reply(&mut stream, 200, "Protection level set to Clear").await.is_err() {
                                break;
                            }
                        }
                    }
                    _ => {
                        if send_reply(&mut stream, 536, "Unsupported protection level").await.is_err() {
                            break;
                        }
                    }
                }
            }
            "USER" => {
                if inner.require_tls() && !stream.is_tls() {
                    if send_reply(
                        &mut stream,
                        534,
                        "Encryption required (connect with explicit FTPS / AUTH TLS)",
                    )
                    .await
                    .is_err()
                    {
                        break;
                    }
                    continue;
                }
                if sess.authenticated {
                    if send_reply(&mut stream, 530, "Already logged in").await.is_err() {
                        break;
                    }
                    continue;
                }
                if arg.is_empty() {
                    if send_reply(&mut stream, 501, "Username required").await.is_err() {
                        break;
                    }
                    continue;
                }
                sess.pending_user = Some(arg.to_owned());
                sess.passive = None;
                sess.rename_from = None;
                sess.rest_offset = 0;
                sess.cwd = "/".to_owned();
                consecutive_errors = 0;
                if send_reply(&mut stream, 331, "Password required").await.is_err() {
                    break;
                }
            }
            "PASS" => {
                if inner.require_tls() && !stream.is_tls() {
                    if send_reply(&mut stream, 534, "Encryption required").await.is_err() {
                        break;
                    }
                    continue;
                }
                if sess.authenticated {
                    if send_reply(&mut stream, 230, "Already logged in").await.is_err() {
                        break;
                    }
                    continue;
                }
                let Some(user) = sess.pending_user.take() else {
                    if send_reply(&mut stream, 503, "Send USER first").await.is_err() {
                        break;
                    }
                    continue;
                };
                let now = Instant::now();
                match inner.authenticate_peer(peer_ip, &user, arg, now) {
                    AuthOutcome::Ok => {
                        sess.authenticated = true;
                        consecutive_errors = 0;
                        if !conn_auth.authenticated.swap(true, Ordering::AcqRel) {
                            inner.release_pre_auth_slot(peer_ip);
                            inner.authenticated_connections.fetch_add(1, Ordering::Relaxed);
                            inner.touch_activity();
                            (inner.notify)();
                        }
                        tracing::info!(
                            kind = address_kind(peer_ip),
                            tls = stream.is_tls(),
                            "FTP client authenticated"
                        );
                        if send_reply(&mut stream, 230, "Login successful").await.is_err() {
                            break;
                        }
                    }
                    AuthOutcome::Blocked => {
                        tracing::warn!(kind = address_kind(peer_ip), "FTP login rate-limited");
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        let _ = send_reply(&mut stream, 421, "Too many failed login attempts").await;
                        break;
                    }
                    AuthOutcome::Failed => {
                        tracing::warn!(kind = address_kind(peer_ip), "FTP authentication failed");
                        // Brief pause slows brute-force attempts without blocking other tasks.
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        if send_reply(&mut stream, 530, "Login incorrect").await.is_err() {
                            break;
                        }
                    }
                }
            }
            // Everything below requires authentication!
            _ if !sess.authenticated => {
                consecutive_errors += 1;
                if consecutive_errors >= MAX_CONSECUTIVE_ERRORS {
                    let _ = send_reply(&mut stream, 421, "Too many errors").await;
                    break;
                }
                if send_reply(&mut stream, 530, "Not logged in").await.is_err() {
                    break;
                }
            }
            "PORT" | "EPRT" => {
                if send_reply(&mut stream, 502, "Active mode disabled; use PASV or EPSV").await.is_err() {
                    break;
                }
            }
            "TYPE" => {
                let first = arg.split_whitespace().next().unwrap_or("").to_ascii_uppercase();
                match first.as_str() {
                    "I" | "A" => {
                        if send_reply(&mut stream, 200, "Type set").await.is_err() {
                            break;
                        }
                    }
                    _ => {
                        if send_reply(&mut stream, 504, "Unsupported TYPE").await.is_err() {
                            break;
                        }
                    }
                }
            }
            "MODE" => {
                if arg.eq_ignore_ascii_case("S") {
                    if send_reply(&mut stream, 200, "Mode set to Stream").await.is_err() {
                        break;
                    }
                } else if send_reply(&mut stream, 504, "Only Stream mode is supported").await.is_err() {
                    break;
                }
            }
            "STRU" => {
                if arg.eq_ignore_ascii_case("F") {
                    if send_reply(&mut stream, 200, "Structure set to File").await.is_err() {
                        break;
                    }
                } else if send_reply(&mut stream, 504, "Only File structure is supported").await.is_err() {
                    break;
                }
            }
            "PWD" | "XPWD" => {
                let escaped = sess.cwd.replace('"', "\"\"");
                if send_reply(&mut stream, 257, &format!("\"{escaped}\" is current directory")).await.is_err()
                {
                    break;
                }
            }
            "CDUP" | "XCUP" => {
                sess.cwd = parent_virtual_path(&sess.cwd);
                if send_reply(&mut stream, 250, "Directory changed").await.is_err() {
                    break;
                }
            }
            "CWD" | "XCWD" => {
                if arg == ".." {
                    sess.cwd = parent_virtual_path(&sess.cwd);
                    if send_reply(&mut stream, 250, "Directory changed").await.is_err() {
                        break;
                    }
                    continue;
                }
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                match resolve_virtual_path(&sess.cwd, arg) {
                    Ok(vpath) => {
                        let check = tokio::task::spawn_blocking(move || {
                            check_existing_dir(&folders, &vpath, &blocked)
                        })
                        .await
                        .unwrap_or(Err(FsError::Io));
                        match check {
                            Ok(norm) => {
                                sess.cwd = norm;
                                if send_reply(&mut stream, 250, "Directory changed").await.is_err() {
                                    break;
                                }
                            }
                            Err(e) => {
                                if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                    }
                }
            }
            "PASV" => match inner.bind_passive(sess.local_ip).await {
                Ok((listener, port)) => {
                    sess.passive = Some(listener);
                    let [a, b, c, d] = sess.local_ip.octets();
                    let p1 = port >> 8;
                    let p2 = port & 0xFF;
                    let msg = format!("Entering Passive Mode ({a},{b},{c},{d},{p1},{p2})");
                    if send_reply(&mut stream, 227, &msg).await.is_err() {
                        break;
                    }
                }
                Err(_) => {
                    if send_reply(&mut stream, 425, "Cannot open passive connection").await.is_err() {
                        break;
                    }
                }
            },
            "EPSV" => match inner.bind_passive(sess.local_ip).await {
                Ok((listener, port)) => {
                    sess.passive = Some(listener);
                    let msg = format!("Entering Extended Passive Mode (|||{port}|)");
                    if send_reply(&mut stream, 229, &msg).await.is_err() {
                        break;
                    }
                }
                Err(_) => {
                    if send_reply(&mut stream, 425, "Cannot open passive connection").await.is_err() {
                        break;
                    }
                }
            },
            "SIZE" => {
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                match resolve_virtual_path(&sess.cwd, arg) {
                    Ok(vpath) => {
                        let res = tokio::task::spawn_blocking(move || stat_entry(&folders, &vpath, &blocked))
                            .await
                            .unwrap_or(Err(FsError::Io));
                        match res {
                            Ok(entry) if !entry.is_dir => {
                                if send_reply(&mut stream, 213, &entry.size.to_string()).await.is_err() {
                                    break;
                                }
                            }
                            Ok(_) => {
                                if send_reply(&mut stream, 550, "Not a regular file").await.is_err() {
                                    break;
                                }
                            }
                            Err(e) => {
                                if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                    }
                }
            }
            "MDTM" => {
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                match resolve_virtual_path(&sess.cwd, arg) {
                    Ok(vpath) => {
                        let res = tokio::task::spawn_blocking(move || stat_entry(&folders, &vpath, &blocked))
                            .await
                            .unwrap_or(Err(FsError::Io));
                        match res {
                            Ok(entry) => {
                                if send_reply(&mut stream, 213, &format_mlsx_time(entry.modified))
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            Err(e) => {
                                if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                    }
                }
            }
            "MLST" => {
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                let target = if arg.is_empty() { sess.cwd.clone() } else { arg.to_owned() };
                match resolve_virtual_path(&sess.cwd, &target) {
                    Ok(vpath) => {
                        let vpath_reply = vpath.clone();
                        let res = tokio::task::spawn_blocking(move || stat_entry(&folders, &vpath, &blocked))
                            .await
                            .unwrap_or(Err(FsError::Io));
                        match res {
                            Ok(entry) => {
                                let fact = format_mlst_line(&entry, &vpath_reply);
                                let reply = format!("250-Listing\r\n {fact}\r\n250 End\r\n");
                                if send_raw(&mut stream, &reply).await.is_err() {
                                    break;
                                }
                            }
                            Err(e) => {
                                if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                    }
                }
            }
            "STAT" => {
                if arg.is_empty() {
                    let reply = "211-NectarLink FTP status\r\n211 End\r\n";
                    if send_raw(&mut stream, reply).await.is_err() {
                        break;
                    }
                } else {
                    let clean_arg = strip_list_flags(arg);
                    let folders = inner.snapshot_folders();
                    let blocked = inner.blocked_dirs.clone();
                    match resolve_virtual_path(&sess.cwd, clean_arg) {
                        Ok(vpath) => {
                            let res = tokio::task::spawn_blocking(move || {
                                list_entries(&folders, &vpath, MAX_STAT_ENTRIES + 1, &blocked)
                            })
                            .await
                            .unwrap_or(Err(FsError::Io));
                            match res {
                                Ok(entries) => {
                                    if entries.len() > MAX_STAT_ENTRIES {
                                        if send_reply(
                                            &mut stream,
                                            550,
                                            "Too many entries for STAT; use LIST or MLSD",
                                        )
                                        .await
                                        .is_err()
                                        {
                                            break;
                                        }
                                        continue;
                                    }
                                    consecutive_errors = 0;
                                    let now = SystemTime::now();
                                    let mut body = String::from("213-Status:\r\n");
                                    for e in &entries {
                                        body.push(' ');
                                        body.push_str(&format_unix_list_line(e, now));
                                        body.push_str("\r\n");
                                    }
                                    body.push_str("213 End\r\n");
                                    if send_raw(&mut stream, &body).await.is_err() {
                                        break;
                                    }
                                }
                                Err(e) => {
                                    if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            }
            "LIST" | "NLST" | "MLSD" => {
                let clean_arg = if cmd == "MLSD" { arg } else { strip_list_flags(arg) };
                let target = if clean_arg.is_empty() { sess.cwd.clone() } else { clean_arg.to_owned() };
                let vpath = match resolve_virtual_path(&sess.cwd, &target) {
                    Ok(v) => v,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                if let Err((code, msg)) = sess.check_data_ready(&inner) {
                    if send_reply(&mut stream, code, msg).await.is_err() {
                        break;
                    }
                    continue;
                }
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                let listed = tokio::task::spawn_blocking(move || {
                    list_entries(&folders, &vpath, MAX_LIST_ENTRIES, &blocked)
                })
                .await
                .unwrap_or(Err(FsError::Io));
                let entries = match listed {
                    Ok(entries) => entries,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                if send_reply(&mut stream, 150, "Opening data connection").await.is_err() {
                    break;
                }
                let mut data = match sess.open_data_channel(&inner).await {
                    Ok(d) => d,
                    Err((code, msg)) => {
                        if send_reply(&mut stream, code, msg).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let now = SystemTime::now();
                let ok = stream_listing_to_data(&entries, cmd.as_str(), now, &mut data, &inner).await;
                if ok {
                    consecutive_errors = 0;
                    if send_reply(&mut stream, 226, "Transfer complete").await.is_err() {
                        break;
                    }
                } else if send_reply(&mut stream, 426, "Transfer aborted").await.is_err() {
                    break;
                }
            }
            "REST" => match arg.parse::<u64>() {
                Ok(off) => {
                    sess.rest_offset = off;
                    if send_reply(&mut stream, 350, "Restart position accepted").await.is_err() {
                        break;
                    }
                }
                Err(_) => {
                    if send_reply(&mut stream, 501, "Invalid restart offset").await.is_err() {
                        break;
                    }
                }
            },
            "RETR" => {
                let offset = std::mem::take(&mut sess.rest_offset);
                let vpath = match resolve_virtual_path(&sess.cwd, arg) {
                    Ok(v) => v,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                let opened = tokio::task::spawn_blocking(move || {
                    open_existing_file_checked(&folders, &vpath, &blocked)
                })
                .await
                .unwrap_or(Err(FsError::Io));
                let std_file = match opened {
                    Ok(f) => f,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                if let Err((code, msg)) = sess.check_data_ready(&inner) {
                    if send_reply(&mut stream, code, msg).await.is_err() {
                        break;
                    }
                    continue;
                }
                let mut file = File::from_std(std_file);
                if offset > 0 && file.seek(SeekFrom::Start(offset)).await.is_err() {
                    if send_reply(&mut stream, 550, "Cannot seek to offset").await.is_err() {
                        break;
                    }
                    continue;
                }
                if send_reply(&mut stream, 150, "Opening data connection").await.is_err() {
                    break;
                }
                let mut data = match sess.open_data_channel(&inner).await {
                    Ok(d) => d,
                    Err((code, msg)) => {
                        if send_reply(&mut stream, code, msg).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let ok = stream_file_to_data(&mut file, &mut data, &inner).await;
                if ok {
                    if send_reply(&mut stream, 226, "Transfer complete").await.is_err() {
                        break;
                    }
                } else if send_reply(&mut stream, 426, "Transfer aborted").await.is_err() {
                    break;
                }
            }
            "STOR" => {
                let offset = std::mem::take(&mut sess.rest_offset);
                if offset > 0 {
                    if send_reply(&mut stream, 504, "Resume upload not supported").await.is_err() {
                        break;
                    }
                    continue;
                }
                let vpath = match resolve_virtual_path(&sess.cwd, arg) {
                    Ok(v) => v,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                let target =
                    tokio::task::spawn_blocking(move || resolve_write_target(&folders, &vpath, &blocked))
                        .await
                        .unwrap_or(Err(FsError::Io));
                let target = match target {
                    Ok(t) => t,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                if let Err((code, msg)) = sess.check_data_ready(&inner) {
                    if send_reply(&mut stream, code, msg).await.is_err() {
                        break;
                    }
                    continue;
                }
                if send_reply(&mut stream, 150, "Opening data connection").await.is_err() {
                    break;
                }
                let mut data = match sess.open_data_channel(&inner).await {
                    Ok(d) => d,
                    Err((code, msg)) => {
                        if send_reply(&mut stream, code, msg).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                match receive_upload_staged(&target, &mut data, &inner, &mut sess.uploaded_bytes).await {
                    Ok(()) => {
                        if send_reply(&mut stream, 226, "Transfer complete").await.is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                    }
                }
            }
            "APPE" => {
                let offset = std::mem::take(&mut sess.rest_offset);
                if offset > 0 {
                    if send_reply(&mut stream, 504, "Restart offset not supported for APPE").await.is_err() {
                        break;
                    }
                    continue;
                }
                let vpath = match resolve_virtual_path(&sess.cwd, arg) {
                    Ok(v) => v,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                let target =
                    tokio::task::spawn_blocking(move || resolve_write_target(&folders, &vpath, &blocked))
                        .await
                        .unwrap_or(Err(FsError::Io));
                let target = match target {
                    Ok(t) => t,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                if let Err((code, msg)) = sess.check_data_ready(&inner) {
                    if send_reply(&mut stream, code, msg).await.is_err() {
                        break;
                    }
                    continue;
                }
                if send_reply(&mut stream, 150, "Opening data connection").await.is_err() {
                    break;
                }
                let mut data = match sess.open_data_channel(&inner).await {
                    Ok(d) => d,
                    Err((code, msg)) => {
                        if send_reply(&mut stream, code, msg).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                match append_upload(&target, &mut data, &inner, &mut sess.uploaded_bytes).await {
                    Ok(()) => {
                        if send_reply(&mut stream, 226, "Transfer complete").await.is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                    }
                }
            }
            "DELE" => {
                let vpath = match resolve_virtual_path(&sess.cwd, arg) {
                    Ok(v) => v,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                let res = tokio::task::spawn_blocking(move || delete_file(&folders, &vpath, &blocked))
                    .await
                    .unwrap_or(Err(FsError::Io));
                match res {
                    Ok(()) => {
                        if send_reply(&mut stream, 250, "File deleted").await.is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                    }
                }
            }
            "MKD" | "XMKD" => {
                let vpath = match resolve_virtual_path(&sess.cwd, arg) {
                    Ok(v) => v,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                let vpath_reply = vpath.clone();
                let res = tokio::task::spawn_blocking(move || make_dir(&folders, &vpath, &blocked))
                    .await
                    .unwrap_or(Err(FsError::Io));
                match res {
                    Ok(()) => {
                        let escaped = vpath_reply.replace('"', "\"\"");
                        if send_reply(&mut stream, 257, &format!("\"{escaped}\" created")).await.is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                    }
                }
            }
            "RMD" | "XRMD" => {
                let vpath = match resolve_virtual_path(&sess.cwd, arg) {
                    Ok(v) => v,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                let res = tokio::task::spawn_blocking(move || remove_dir(&folders, &vpath, &blocked))
                    .await
                    .unwrap_or(Err(FsError::Io));
                match res {
                    Ok(()) => {
                        if send_reply(&mut stream, 250, "Directory removed").await.is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                    }
                }
            }
            "RNFR" => {
                let vpath = match resolve_virtual_path(&sess.cwd, arg) {
                    Ok(v) => v,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                let vpath_check = vpath.clone();
                let res = tokio::task::spawn_blocking(move || {
                    verify_rename_source(&folders, &vpath_check, &blocked)
                })
                .await
                .unwrap_or(Err(FsError::Io));
                match res {
                    Ok(()) => {
                        sess.rename_from = Some(vpath);
                        if send_reply(&mut stream, 350, "Ready for destination name").await.is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                    }
                }
            }
            "RNTO" => {
                let Some(from_vpath) = sess.rename_from.take() else {
                    if send_reply(&mut stream, 503, "Send RNFR first").await.is_err() {
                        break;
                    }
                    continue;
                };
                let to_vpath = match resolve_virtual_path(&sess.cwd, arg) {
                    Ok(v) => v,
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let folders = inner.snapshot_folders();
                let blocked = inner.blocked_dirs.clone();
                let res = tokio::task::spawn_blocking(move || {
                    rename_entry(&folders, &from_vpath, &to_vpath, &blocked)
                })
                .await
                .unwrap_or(Err(FsError::Io));
                match res {
                    Ok(()) => {
                        if send_reply(&mut stream, 250, "Rename successful").await.is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        if send_reply(&mut stream, e.code(), e.msg()).await.is_err() {
                            break;
                        }
                    }
                }
            }
            _ => {
                consecutive_errors += 1;
                if consecutive_errors >= MAX_CONSECUTIVE_ERRORS {
                    let _ = send_reply(&mut stream, 421, "Too many errors").await;
                    break;
                }
                if send_reply(&mut stream, 502, "Command not implemented").await.is_err() {
                    break;
                }
            }
        }
    }

    stream.shutdown_clean().await;
}

async fn stream_listing_to_data(
    entries: &[ListEntry],
    cmd: &str,
    now: SystemTime,
    data: &mut DataStream,
    inner: &Inner,
) -> bool {
    let mut chunk = Vec::with_capacity(LIST_FLUSH_THRESHOLD);
    for e in entries {
        let line = match cmd {
            "NLST" => format!("{}\r\n", e.name),
            "MLSD" => format!("{}\r\n", format_mlsd_line(e)),
            _ => format!("{}\r\n", format_unix_list_line(e, now)),
        };
        chunk.extend_from_slice(line.as_bytes());
        if chunk.len() >= LIST_FLUSH_THRESHOLD {
            inner.touch_activity();
            match tokio::time::timeout(DATA_IO_TIMEOUT, data.write_all_bytes(&chunk)).await {
                Ok(Ok(())) => {}
                _ => return false,
            }
            chunk.clear();
        }
    }
    if !chunk.is_empty() {
        inner.touch_activity();
        match tokio::time::timeout(DATA_IO_TIMEOUT, data.write_all_bytes(&chunk)).await {
            Ok(Ok(())) => {}
            _ => return false,
        }
    }
    tokio::time::timeout(DATA_IO_TIMEOUT, data.finish()).await.is_ok_and(|r| r.is_ok())
}

async fn stream_file_to_data(file: &mut File, data: &mut DataStream, inner: &Inner) -> bool {
    let mut buf = vec![0u8; TRANSFER_CHUNK];
    loop {
        let n = match tokio::time::timeout(DATA_IO_TIMEOUT, file.read(&mut buf)).await {
            Ok(Ok(0)) => break,
            Ok(Ok(n)) => n,
            _ => return false,
        };
        inner.touch_activity();
        match tokio::time::timeout(DATA_IO_TIMEOUT, data.write_all_bytes(&buf[..n])).await {
            Ok(Ok(())) => {}
            _ => return false,
        }
    }
    tokio::time::timeout(DATA_IO_TIMEOUT, data.finish()).await.is_ok_and(|r| r.is_ok())
}

struct WriteTarget {
    share_name: String,
    canon_root: PathBuf,
    canon_parent_rel: String,
    parent: PathBuf,
    file_name: String,
    dest: PathBuf,
}

struct TempCleanup {
    path: PathBuf,
    keep: bool,
}

impl Drop for TempCleanup {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

struct ActiveUploadGuard<'a> {
    inner: &'a Inner,
}

impl Drop for ActiveUploadGuard<'_> {
    fn drop(&mut self) {
        self.inner.active_uploads.fetch_sub(1, Ordering::Relaxed);
    }
}

struct UploadBudgetGuard<'a> {
    inner: &'a Inner,
    reserved: u64,
    committed: bool,
}

impl UploadBudgetGuard<'_> {
    fn reserve(&mut self, delta: u64) -> bool {
        if !self.inner.reserve_upload_bytes(delta) {
            return false;
        }
        self.reserved = self.reserved.saturating_add(delta);
        true
    }

    fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for UploadBudgetGuard<'_> {
    fn drop(&mut self) {
        if !self.committed && self.reserved > 0 {
            self.inner.release_upload_bytes(self.reserved);
        }
    }
}

async fn receive_upload_staged(
    target: &WriteTarget,
    data: &mut DataStream,
    inner: &Inner,
    session_uploaded: &mut u64,
) -> Result<(), FsError> {
    inner.active_uploads.fetch_add(1, Ordering::Relaxed);
    let _active_guard = ActiveUploadGuard { inner };
    let mut budget = UploadBudgetGuard { inner, reserved: 0, committed: false };

    if !has_disk_room(&target.parent, inner.upload_space_margin()).await {
        return Err(FsError::NoSpace);
    }
    let temp_name = format!(".nectarlink-ftp-part-{:016x}", rand::random::<u64>());
    let temp_path = target.parent.join(&temp_name);
    let mut cleanup = TempCleanup { path: temp_path.clone(), keep: false };

    let canon_root_open = target.canon_root.clone();
    let parent_open = target.parent.clone();
    let parent_rel_open = target.canon_parent_rel.clone();
    let temp_path_open = temp_path.clone();
    let temp_name_open = temp_name.clone();
    let blocked_open = inner.blocked_dirs.clone();
    let std_file = tokio::task::spawn_blocking(move || {
        open_staging_file_checked(
            &canon_root_open,
            &parent_open,
            &parent_rel_open,
            &temp_path_open,
            &temp_name_open,
            &blocked_open,
        )
    })
    .await
    .map_err(|_| FsError::Io)??;
    let mut file = File::from_std(std_file);

    let mut buf = vec![0u8; TRANSFER_CHUNK];
    let mut total_written = 0u64;
    let mut since_space_check = 0u64;
    loop {
        let n = match tokio::time::timeout(DATA_IO_TIMEOUT, data.read_chunk(&mut buf)).await {
            Ok(Ok(0)) => break,
            Ok(Ok(n)) => n,
            _ => return Err(FsError::Aborted),
        };
        inner.touch_activity();
        let n_u64 = n as u64;
        total_written = total_written.saturating_add(n_u64);
        if total_written > inner.max_upload_bytes {
            return Err(FsError::TooLarge);
        }
        let next_session = session_uploaded.saturating_add(n_u64);
        if next_session > inner.max_session_upload_bytes {
            return Err(FsError::TooLarge);
        }
        if !budget.reserve(n_u64) {
            return Err(FsError::TooLarge);
        }
        *session_uploaded = next_session;

        since_space_check = since_space_check.saturating_add(n_u64);
        if since_space_check >= SPACE_CHECK_INTERVAL {
            since_space_check = 0;
            if !has_disk_room(&target.parent, inner.upload_space_margin()).await {
                return Err(FsError::NoSpace);
            }
        }
        file.write_all(&buf[..n]).await.map_err(|_| FsError::Io)?;
    }
    file.flush().await.map_err(|_| FsError::Io)?;
    file.sync_all().await.map_err(|_| FsError::Io)?;
    let std_file = file.into_std().await;

    // Re-verify share writability and disk room right before committing.
    if !inner.is_share_writable(&target.share_name, &target.canon_root) {
        drop(std_file);
        return Err(FsError::ReadOnly);
    }
    if !has_disk_room(&target.parent, inner.upload_space_margin()).await {
        drop(std_file);
        return Err(FsError::NoSpace);
    }

    // Mark from elsewhere BEFORE rename (NTFS preserves ADS and macOS preserves
    // quarantine xattr across same-volume rename), then commit atomically under
    // the verified parent directory. On Windows, MoTW and FileRenameInfo happen
    // on the still-open staging handle (held without FILE_SHARE_DELETE) so the
    // file cannot be swapped between write, mark, and commit.
    let canon_root = target.canon_root.clone();
    let parent_rel = target.canon_parent_rel.clone();
    let parent = target.parent.clone();
    let dest = target.dest.clone();
    let dest_name = target.file_name.clone();
    let temp_commit = temp_path.clone();
    let blocked = inner.blocked_dirs.clone();
    tokio::task::spawn_blocking(move || -> Result<(), FsError> {
        #[cfg(windows)]
        {
            let _ = (parent_rel, temp_commit, temp_name, dest);
            win_fs::mark_and_commit_staging_file(std_file, &canon_root, &parent, &dest_name, &blocked)
        }
        #[cfg(not(windows))]
        {
            drop(std_file);
            mark_from_elsewhere(&temp_commit);
            commit_staging_file_checked(
                &canon_root,
                &parent_rel,
                &parent,
                &temp_commit,
                &temp_name,
                &dest,
                &dest_name,
                &blocked,
            )
        }
    })
    .await
    .map_err(|_| FsError::Io)??;

    cleanup.keep = true;
    budget.commit();
    Ok(())
}

async fn append_upload(
    target: &WriteTarget,
    data: &mut DataStream,
    inner: &Inner,
    session_uploaded: &mut u64,
) -> Result<(), FsError> {
    inner.active_uploads.fetch_add(1, Ordering::Relaxed);
    let _active_guard = ActiveUploadGuard { inner };

    if !inner.is_share_writable(&target.share_name, &target.canon_root) {
        return Err(FsError::ReadOnly);
    }
    if !has_disk_room(&target.parent, inner.upload_space_margin()).await {
        return Err(FsError::NoSpace);
    }

    let canon_root = target.canon_root.clone();
    let parent_rel = target.canon_parent_rel.clone();
    let parent = target.parent.clone();
    let dest_check = target.dest.clone();
    let file_name = target.file_name.clone();
    let blocked = inner.blocked_dirs.clone();
    let (std_file, initial_len) = tokio::task::spawn_blocking(move || {
        open_append_file_checked(&canon_root, &parent_rel, &parent, &dest_check, &file_name, &blocked)
    })
    .await
    .map_err(|_| FsError::Io)??;

    if initial_len > inner.max_upload_bytes {
        return Err(FsError::TooLarge);
    }

    let mut file = File::from_std(std_file);

    let mut buf = vec![0u8; TRANSFER_CHUNK];
    let mut total_size = initial_len;
    let mut since_space_check = 0u64;
    loop {
        let n = match tokio::time::timeout(DATA_IO_TIMEOUT, data.read_chunk(&mut buf)).await {
            Ok(Ok(0)) => break,
            Ok(Ok(n)) => n,
            _ => return Err(FsError::Aborted),
        };
        inner.touch_activity();
        if !inner.is_share_writable(&target.share_name, &target.canon_root) {
            return Err(FsError::ReadOnly);
        }
        let n_u64 = n as u64;
        total_size = total_size.saturating_add(n_u64);
        if total_size > inner.max_upload_bytes {
            return Err(FsError::TooLarge);
        }
        let next_session = session_uploaded.saturating_add(n_u64);
        if next_session > inner.max_session_upload_bytes {
            return Err(FsError::TooLarge);
        }
        if !inner.reserve_upload_bytes(n_u64) {
            return Err(FsError::TooLarge);
        }
        *session_uploaded = next_session;

        since_space_check = since_space_check.saturating_add(n_u64);
        if since_space_check >= SPACE_CHECK_INTERVAL {
            since_space_check = 0;
            if !has_disk_room(&target.parent, inner.upload_space_margin()).await {
                return Err(FsError::NoSpace);
            }
        }
        file.write_all(&buf[..n]).await.map_err(|_| FsError::Io)?;
    }
    file.flush().await.map_err(|_| FsError::Io)?;
    let std_file = file.into_std().await;
    let dest_mark = target.dest.clone();
    let canon_root_mark = target.canon_root.clone();
    let blocked_mark = inner.blocked_dirs.clone();
    let _ = tokio::task::spawn_blocking(move || {
        #[cfg(windows)]
        {
            let _ = dest_mark;
            win_fs::mark_append_file_from_elsewhere(std_file, &canon_root_mark, &blocked_mark);
        }
        #[cfg(not(windows))]
        {
            drop(std_file);
            if let Ok(meta) = std::fs::symlink_metadata(&dest_mark)
                && !is_symlink_or_reparse(&meta)
                && meta.file_type().is_file()
                && let Ok(canon) = std::fs::canonicalize(&dest_mark)
                && canon.starts_with(&canon_root_mark)
                && !is_blocked_path(&canon, &blocked_mark)
            {
                mark_from_elsewhere(&dest_mark);
            }
        }
    })
    .await;
    Ok(())
}

async fn has_disk_room(dir: &Path, min_free: u64) -> bool {
    let dir = dir.to_path_buf();
    tokio::task::spawn_blocking(move || free_space(&dir).is_none_or(|avail| avail >= min_free))
        .await
        .unwrap_or(true)
}

// ---- Virtual path validation & filesystem containment ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FsError {
    InvalidPath,
    Traversal,
    NotFound,
    Denied,
    ReadOnly,
    AlreadyExists,
    NoSpace,
    TooLarge,
    Aborted,
    Io,
}

impl FsError {
    fn code(self) -> u16 {
        match self {
            Self::InvalidPath
            | Self::Traversal
            | Self::NotFound
            | Self::Denied
            | Self::ReadOnly
            | Self::AlreadyExists => 550,
            Self::NoSpace | Self::TooLarge => 552,
            Self::Aborted => 426,
            Self::Io => 451,
        }
    }

    fn msg(self) -> &'static str {
        match self {
            Self::InvalidPath => "Invalid path",
            Self::Traversal => "Path traversal not allowed",
            Self::NotFound => "File or directory not found",
            Self::Denied => "Access denied",
            Self::ReadOnly => "Permission denied (read-only)",
            Self::AlreadyExists => "File or directory already exists",
            Self::NoSpace => "Not enough disk space",
            Self::TooLarge => "File exceeds maximum upload size",
            Self::Aborted => "Transfer aborted",
            Self::Io => "Local filesystem error",
        }
    }
}

/// Returns `true` if `meta` represents a symbolic link or (on Windows) an NTFS
/// junction / volume mount point / reparse point.
fn is_symlink_or_reparse(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

/// Returns `true` for NectarLink's internal/staging name prefix (ASCII
/// case-insensitive, blocking `.NECTARLINK*` on Windows/macOS). Operates on raw
/// bytes so multi-byte UTF-8 names can never panic on non-char-boundary slices.
fn is_reserved_internal_name(name: &str) -> bool {
    const PREFIX: &[u8] = b".nectarlink";
    name.as_bytes().get(..PREFIX.len()).is_some_and(|p| p.eq_ignore_ascii_case(PREFIX))
}

/// Returns `true` for orphaned `.nectarlink-ftp-part-<16 hex>` staging files.
fn is_ftp_staging_file(name: &str) -> bool {
    const PREFIX: &[u8] = b".nectarlink-ftp-part-";
    let bytes = name.as_bytes();
    bytes.len() == PREFIX.len() + 16
        && bytes.get(..PREFIX.len()).is_some_and(|p| p.eq_ignore_ascii_case(PREFIX))
        && bytes[PREFIX.len()..].iter().all(u8::is_ascii_hexdigit)
}

fn is_blocked_path(canon: &Path, blocked_dirs: &[PathBuf]) -> bool {
    blocked_dirs.iter().any(|b| canon.starts_with(b))
}

/// Returns `true` if any blocked directory equals or lies inside `canon`,
/// preventing `RNFR`/`RNTO`/`RMD`/`DELE` from moving or removing an ancestor of
/// NectarLink's `data_dir` to bypass `blocked_dirs`.
fn contains_blocked_path(canon: &Path, blocked_dirs: &[PathBuf]) -> bool {
    blocked_dirs.iter().any(|b| b.starts_with(canon))
}

fn touches_blocked_path(canon: &Path, blocked_dirs: &[PathBuf]) -> bool {
    is_blocked_path(canon, blocked_dirs) || contains_blocked_path(canon, blocked_dirs)
}

/// Checks whether any canonical relative component under `canon_root` is a
/// reserved `.nectarlink*` internal name (defeating Windows 8.3 short-name
/// aliases such as `NECTAR~1`).
fn path_has_reserved_component(canon: &Path, canon_root: &Path) -> bool {
    let Ok(rel) = canon.strip_prefix(canon_root) else {
        return true;
    };
    rel.components().any(|c| is_reserved_internal_name(&c.as_os_str().to_string_lossy()))
}

/// Sweeps orphaned `.nectarlink-ftp-part-*` staging files left behind by an
/// earlier crash inside writable shared folders (bounded depth/dirs so large
/// trees never stall startup).
fn sweep_orphan_staging_files(folders: &[FtpFolder], blocked_dirs: &[PathBuf]) {
    for folder in folders {
        if !folder.writable {
            continue;
        }
        let Ok(canon_root) = std::fs::canonicalize(&folder.path) else {
            continue;
        };
        if is_blocked_path(&canon_root, blocked_dirs) {
            continue;
        }
        let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::new();
        queue.push_back((canon_root.clone(), 0));
        let mut visited = 0usize;
        while let Some((dir, depth)) = queue.pop_front() {
            if visited >= MAX_SWEEP_DIRS {
                break;
            }
            visited += 1;
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let path = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&path) else {
                    continue;
                };
                if is_symlink_or_reparse(&meta) {
                    continue;
                }
                if meta.is_file() && is_ftp_staging_file(&name) {
                    let _ = std::fs::remove_file(&path);
                } else if meta.is_dir()
                    && depth < MAX_SWEEP_DEPTH
                    && !is_blocked_path(&path, blocked_dirs)
                    && !is_reserved_internal_name(&name)
                {
                    queue.push_back((path, depth + 1));
                }
            }
        }
    }
}

/// Checks if a single path segment is safe to store on Windows and POSIX:
/// rejects control characters, backslashes, colons (drive prefixes / ADS),
/// reserved Windows device names, NectarLink internal names, and trailing
/// dots/spaces.
fn is_safe_segment(seg: &str) -> bool {
    if !is_valid_storage_name(seg) || is_reserved_internal_name(seg) {
        return false;
    }
    if seg.contains('\\')
        || seg.contains(':')
        || seg.chars().any(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
    {
        return false;
    }
    if seg.ends_with(['.', ' ']) {
        return false;
    }
    let stem = seg.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$")
        || stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")).is_some_and(|rest| {
            let mut chars = rest.chars();
            matches!(chars.next(), Some('0'..='9' | '\u{00B9}' | '\u{00B2}' | '\u{00B3}'))
                && chars.next().is_none()
        });
    !reserved
}

/// Strips common leading `LIST` option flags such as `-a`, `-l`, `-la`, `-al`.
fn strip_list_flags(arg: &str) -> &str {
    let mut rest = arg.trim();
    while rest.starts_with('-') {
        let token = rest.split_whitespace().next().unwrap_or("");
        if let Some(flags) = token.strip_prefix('-')
            && !flags.is_empty()
            && flags.bytes().all(|b| b.is_ascii_alphabetic())
            && let Some(after) = rest.strip_prefix(token)
        {
            rest = after.trim_start();
        } else {
            break;
        }
    }
    rest
}

fn parent_virtual_path(cwd: &str) -> String {
    let trimmed = cwd.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_owned();
    }
    match trimmed.rsplit_once('/') {
        Some(("", _)) | None => "/".to_owned(),
        Some((parent, _)) => parent.to_owned(),
    }
}

/// Resolves an FTP path argument relative to `cwd` into a normalized virtual
/// path starting with `/`. Rejects `..` traversal, backslashes, colons,
/// control characters, reserved internal names, and Windows reserved names.
fn resolve_virtual_path(cwd: &str, raw: &str) -> Result<String, FsError> {
    if raw.contains('\\') || raw.contains(':') || raw.chars().any(char::is_control) {
        return Err(FsError::InvalidPath);
    }
    let combined = if raw.is_empty() {
        cwd.to_owned()
    } else if raw.starts_with('/') {
        raw.to_owned()
    } else if cwd == "/" {
        format!("/{raw}")
    } else {
        format!("{cwd}/{raw}")
    };

    let mut parts = Vec::new();
    for seg in combined.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(FsError::Traversal);
        }
        if !is_safe_segment(seg) {
            return Err(FsError::InvalidPath);
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return Ok("/".to_owned());
    }
    let rel = parts.join("/");
    if !is_valid_storage_path(&rel) {
        return Err(FsError::InvalidPath);
    }
    Ok(format!("/{rel}"))
}

enum VirtualLookup<'a> {
    Root,
    Share { folder: &'a FtpFolder, rel: &'a str },
}

fn lookup_virtual<'a>(folders: &'a [FtpFolder], vpath: &'a str) -> Result<VirtualLookup<'a>, FsError> {
    let trimmed = vpath.trim_start_matches('/');
    if trimmed.is_empty() {
        return Ok(VirtualLookup::Root);
    }
    let (top, rest) = trimmed.split_once('/').unwrap_or((trimmed, ""));
    let folder = folders.iter().find(|f| f.name == top).ok_or(FsError::NotFound)?;
    Ok(VirtualLookup::Share { folder, rel: rest })
}

fn canonical_rel_string(canon: &Path, canon_root: &Path) -> Result<String, FsError> {
    let rel = canon.strip_prefix(canon_root).map_err(|_| FsError::Denied)?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        let std::path::Component::Normal(os) = comp else {
            return Err(FsError::Denied);
        };
        let s = os.to_str().ok_or(FsError::Denied)?;
        parts.push(s);
    }
    Ok(parts.join("/"))
}

/// Resolves an existing path inside `root`, walking every segment and verifying
/// that no symlink or Windows NTFS junction/reparse point escapes `canon_root`,
/// touches any blocked directory, or aliases a reserved internal name.
fn resolve_existing_in_root(
    root: &Path,
    rel: &str,
    blocked_dirs: &[PathBuf],
) -> Result<(PathBuf, PathBuf), FsError> {
    let canon_root = std::fs::canonicalize(root).map_err(|_| FsError::NotFound)?;
    if is_blocked_path(&canon_root, blocked_dirs) {
        return Err(FsError::Denied);
    }
    if rel.is_empty() {
        return Ok((canon_root.clone(), canon_root));
    }
    let mut cur = canon_root.clone();
    for seg in rel.split('/') {
        if is_reserved_internal_name(seg) {
            return Err(FsError::Denied);
        }
        cur.push(seg);
        let meta = std::fs::symlink_metadata(&cur).map_err(|_| FsError::NotFound)?;
        if is_symlink_or_reparse(&meta) {
            let target = std::fs::canonicalize(&cur).map_err(|_| FsError::Denied)?;
            if !target.starts_with(&canon_root)
                || is_blocked_path(&target, blocked_dirs)
                || path_has_reserved_component(&target, &canon_root)
            {
                return Err(FsError::Denied);
            }
        }
    }
    let canon = std::fs::canonicalize(&cur).map_err(|_| FsError::NotFound)?;
    if !canon.starts_with(&canon_root)
        || is_blocked_path(&canon, blocked_dirs)
        || path_has_reserved_component(&canon, &canon_root)
    {
        return Err(FsError::Denied);
    }
    Ok((canon_root, canon))
}

/// Resolves an existing entry without following a symlink/junction on the final
/// segment. All intermediate directories must stay inside `canon_root`.
fn resolve_entry_no_follow_leaf(
    root: &Path,
    rel: &str,
    blocked_dirs: &[PathBuf],
) -> Result<(PathBuf, PathBuf, String, PathBuf, String, std::fs::Metadata), FsError> {
    if rel.is_empty() {
        return Err(FsError::Denied);
    }
    let (parent_rel, leaf) = match rel.rsplit_once('/') {
        Some((p, l)) => (p, l),
        None => ("", rel),
    };
    if is_reserved_internal_name(leaf) {
        return Err(FsError::Denied);
    }
    let (canon_root, parent) = resolve_existing_in_root(root, parent_rel, blocked_dirs)?;
    let canon_parent_rel = canonical_rel_string(&parent, &canon_root)?;
    let entry = parent.join(leaf);
    let meta = std::fs::symlink_metadata(&entry).map_err(|_| FsError::NotFound)?;
    if entry == canon_root {
        return Err(FsError::Denied);
    }
    if !is_symlink_or_reparse(&meta) {
        let canon_entry = std::fs::canonicalize(&entry).map_err(|_| FsError::Denied)?;
        if !canon_entry.starts_with(&canon_root)
            || touches_blocked_path(&canon_entry, blocked_dirs)
            || path_has_reserved_component(&canon_entry, &canon_root)
        {
            return Err(FsError::Denied);
        }
    }
    Ok((canon_root, parent, canon_parent_rel, entry, leaf.to_owned(), meta))
}

// ---- Platform handle-based / no-follow filesystem operations (F4 & F10) ----

#[cfg(unix)]
#[allow(unsafe_code)]
mod unix_fs {
    use std::{
        ffi::CString,
        io::ErrorKind,
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
            unix::{ffi::OsStrExt, fs::MetadataExt},
        },
        path::Path,
    };

    use super::FsError;

    fn map_io_err(err: std::io::Error) -> FsError {
        match err.kind() {
            ErrorKind::NotFound => FsError::NotFound,
            ErrorKind::AlreadyExists => FsError::AlreadyExists,
            ErrorKind::PermissionDenied => FsError::Denied,
            _ => match err.raw_os_error() {
                Some(libc::ELOOP | libc::ENOTDIR | libc::EISDIR | libc::EXDEV | libc::ENXIO) => {
                    FsError::Denied
                }
                _ => FsError::Io,
            },
        }
    }

    fn c_segment(seg: &str) -> Result<CString, FsError> {
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains('/') {
            return Err(FsError::Denied);
        }
        CString::new(seg.as_bytes()).map_err(|_| FsError::InvalidPath)
    }

    /// Opens `canon_root` and walks `rel_dir` segment-by-segment using
    /// `openat(..., O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)` so an intermediate
    /// symlink swap cannot redirect subsequent operations outside `canon_root`.
    pub(super) fn open_dir_chain(canon_root: &Path, rel_dir: &str) -> Result<OwnedFd, FsError> {
        let c_root = CString::new(canon_root.as_os_str().as_bytes()).map_err(|_| FsError::InvalidPath)?;
        // SAFETY: `c_root` is NUL-terminated.
        let root_fd =
            unsafe { libc::open(c_root.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) };
        if root_fd < 0 {
            return Err(map_io_err(std::io::Error::last_os_error()));
        }
        // SAFETY: `root_fd` is a newly opened valid file descriptor.
        let mut cur = unsafe { OwnedFd::from_raw_fd(root_fd) };
        if rel_dir.is_empty() {
            return Ok(cur);
        }
        for seg in rel_dir.split('/') {
            let c_seg = c_segment(seg)?;
            // SAFETY: `cur` is a live directory fd and `c_seg` is NUL-terminated.
            let next_fd = unsafe {
                libc::openat(
                    cur.as_raw_fd(),
                    c_seg.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                )
            };
            if next_fd < 0 {
                return Err(map_io_err(std::io::Error::last_os_error()));
            }
            // SAFETY: `next_fd` is a newly opened valid file descriptor.
            cur = unsafe { OwnedFd::from_raw_fd(next_fd) };
        }
        Ok(cur)
    }

    #[allow(clippy::unnecessary_cast)]
    const S_IFLNK_U32: u32 = libc::S_IFLNK as u32;
    #[allow(clippy::unnecessary_cast)]
    const S_IFDIR_U32: u32 = libc::S_IFDIR as u32;
    #[allow(clippy::unnecessary_cast)]
    const S_IFREG_U32: u32 = libc::S_IFREG as u32;

    #[allow(clippy::unnecessary_cast)]
    fn file_type_bits(st: &libc::stat) -> u32 {
        (st.st_mode as u32) & (libc::S_IFMT as u32)
    }

    #[allow(clippy::unnecessary_cast)]
    fn dev_ino(st: &libc::stat) -> (u64, u64) {
        (st.st_dev as u64, st.st_ino as u64)
    }

    fn fstatat_nofollow(dir_fd: RawFd, name: &str) -> Result<libc::stat, FsError> {
        let c_name = c_segment(name)?;
        // SAFETY: `libc::stat` is plain C data; zeroed is valid before `fstatat` populates it.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: `dir_fd` is a valid directory fd, `c_name` is NUL-terminated, `st` is writable.
        let rc = unsafe { libc::fstatat(dir_fd, c_name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
        if rc != 0 {
            return Err(map_io_err(std::io::Error::last_os_error()));
        }
        Ok(st)
    }

    pub(super) fn open_read_file(
        canon_root: &Path,
        rel_dir: &str,
        leaf: &str,
    ) -> Result<std::fs::File, FsError> {
        let dir = open_dir_chain(canon_root, rel_dir)?;
        let c_leaf = c_segment(leaf)?;
        // Open with O_NOFOLLOW | O_NONBLOCK so neither a symlink nor a FIFO can escape or hang.
        // SAFETY: `dir` is a valid directory fd and `c_leaf` is NUL-terminated.
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                c_leaf.as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(map_io_err(std::io::Error::last_os_error()));
        }
        // SAFETY: `fd` is a newly opened valid file descriptor.
        let file = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
        let meta = file.metadata().map_err(|_| FsError::Denied)?;
        if !meta.file_type().is_file() {
            return Err(FsError::NotFound);
        }
        Ok(file)
    }

    pub(super) fn open_staging_file(
        canon_root: &Path,
        rel_dir: &str,
        temp_name: &str,
    ) -> Result<std::fs::File, FsError> {
        let dir = open_dir_chain(canon_root, rel_dir)?;
        let c_name = c_segment(temp_name)?;
        // SAFETY: `dir` is a valid directory fd, `c_name` is NUL-terminated, mode promoted to c_uint.
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                c_name.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600 as libc::c_uint,
            )
        };
        if fd < 0 {
            return Err(map_io_err(std::io::Error::last_os_error()));
        }
        // SAFETY: `fd` is a newly opened valid file descriptor.
        Ok(std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    pub(super) fn commit_staging_file(
        canon_root: &Path,
        rel_dir: &str,
        temp_name: &str,
        dest_name: &str,
    ) -> Result<(), FsError> {
        let dir = open_dir_chain(canon_root, rel_dir)?;
        if let Ok(st) = fstatat_nofollow(dir.as_raw_fd(), dest_name) {
            let ftype = file_type_bits(&st);
            if ftype != S_IFREG_U32 {
                return Err(FsError::Denied);
            }
        }
        let c_temp = c_segment(temp_name)?;
        let c_dest = c_segment(dest_name)?;
        // SAFETY: `dir` is a valid directory fd and both names are NUL-terminated.
        let rc =
            unsafe { libc::renameat(dir.as_raw_fd(), c_temp.as_ptr(), dir.as_raw_fd(), c_dest.as_ptr()) };
        if rc != 0 {
            return Err(map_io_err(std::io::Error::last_os_error()));
        }
        Ok(())
    }

    pub(super) fn open_append_file(
        canon_root: &Path,
        rel_dir: &str,
        leaf: &str,
    ) -> Result<(std::fs::File, u64), FsError> {
        let dir = open_dir_chain(canon_root, rel_dir)?;
        let c_leaf = c_segment(leaf)?;
        // Pass O_NONBLOCK so a POSIX FIFO returns ENXIO immediately instead of
        // blocking a Tokio blocking-pool worker indefinitely.
        // SAFETY: `dir` is a valid directory fd, `c_leaf` is NUL-terminated, mode promoted to c_uint.
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                c_leaf.as_ptr(),
                libc::O_WRONLY
                    | libc::O_CREAT
                    | libc::O_APPEND
                    | libc::O_NOFOLLOW
                    | libc::O_NONBLOCK
                    | libc::O_CLOEXEC,
                0o600 as libc::c_uint,
            )
        };
        if fd < 0 {
            return Err(map_io_err(std::io::Error::last_os_error()));
        }
        // SAFETY: `fd` is a newly opened valid file descriptor.
        let file = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
        let meta = file.metadata().map_err(|_| FsError::Denied)?;
        // Refuse non-regular files and hardlinks (`nlink > 1`) so APPE cannot
        // modify files linked outside the shared folder in-place.
        if !meta.file_type().is_file() || meta.nlink() > 1 {
            return Err(FsError::Denied);
        }
        Ok((file, meta.len()))
    }

    pub(super) fn make_dir(canon_root: &Path, rel_dir: &str, name: &str) -> Result<(), FsError> {
        let dir = open_dir_chain(canon_root, rel_dir)?;
        let c_name = c_segment(name)?;
        // SAFETY: `dir` is a valid directory fd and `c_name` is NUL-terminated.
        let rc = unsafe { libc::mkdirat(dir.as_raw_fd(), c_name.as_ptr(), 0o755 as libc::mode_t) };
        if rc != 0 {
            return Err(map_io_err(std::io::Error::last_os_error()));
        }
        Ok(())
    }

    pub(super) fn delete_file(canon_root: &Path, rel_dir: &str, leaf: &str) -> Result<(), FsError> {
        let dir = open_dir_chain(canon_root, rel_dir)?;
        let st = fstatat_nofollow(dir.as_raw_fd(), leaf)?;
        let ftype = file_type_bits(&st);
        if ftype != S_IFREG_U32 {
            return Err(FsError::Denied);
        }
        let c_leaf = c_segment(leaf)?;
        // SAFETY: `dir` is a valid directory fd and `c_leaf` is NUL-terminated.
        let rc = unsafe { libc::unlinkat(dir.as_raw_fd(), c_leaf.as_ptr(), 0) };
        if rc != 0 {
            return Err(map_io_err(std::io::Error::last_os_error()));
        }
        Ok(())
    }

    pub(super) fn remove_dir(
        canon_root: &Path,
        rel_dir: &str,
        leaf: &str,
        expected_id: (u64, u64),
    ) -> Result<(), FsError> {
        let dir = open_dir_chain(canon_root, rel_dir)?;
        let st = fstatat_nofollow(dir.as_raw_fd(), leaf)?;
        let ftype = file_type_bits(&st);
        if ftype != S_IFDIR_U32 || dev_ino(&st) != expected_id {
            return Err(FsError::Denied);
        }
        let c_leaf = c_segment(leaf)?;
        // SAFETY: `dir` is a valid directory fd and `c_leaf` is NUL-terminated.
        let rc = unsafe { libc::unlinkat(dir.as_raw_fd(), c_leaf.as_ptr(), libc::AT_REMOVEDIR) };
        if rc != 0 {
            return Err(FsError::Denied);
        }
        Ok(())
    }

    pub(super) fn rename_entry(
        canon_root: &Path,
        src_rel_dir: &str,
        src_leaf: &str,
        expected_src_id: (u64, u64),
        dst_rel_dir: &str,
        dst_leaf: &str,
    ) -> Result<(), FsError> {
        let src_dir = open_dir_chain(canon_root, src_rel_dir)?;
        let src_st = fstatat_nofollow(src_dir.as_raw_fd(), src_leaf)?;
        if file_type_bits(&src_st) == S_IFLNK_U32 || dev_ino(&src_st) != expected_src_id {
            return Err(FsError::Denied);
        }
        let dst_dir = open_dir_chain(canon_root, dst_rel_dir)?;
        if let Ok(dst_st) = fstatat_nofollow(dst_dir.as_raw_fd(), dst_leaf)
            && file_type_bits(&dst_st) == S_IFLNK_U32
        {
            return Err(FsError::Denied);
        }
        let c_src = c_segment(src_leaf)?;
        let c_dst = c_segment(dst_leaf)?;
        // SAFETY: both directory fds are valid and both names are NUL-terminated.
        let rc = unsafe {
            libc::renameat(src_dir.as_raw_fd(), c_src.as_ptr(), dst_dir.as_raw_fd(), c_dst.as_ptr())
        };
        if rc != 0 {
            return Err(map_io_err(std::io::Error::last_os_error()));
        }
        Ok(())
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_fs {
    use std::{
        io::ErrorKind,
        os::windows::{
            ffi::{OsStrExt, OsStringExt},
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
        },
        path::{Path, PathBuf},
    };

    use windows::{
        Win32::{
            Foundation::{
                ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_DIR_NOT_EMPTY, ERROR_FILE_EXISTS,
                ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, HANDLE,
            },
            Storage::FileSystem::{
                BY_HANDLE_FILE_INFORMATION, CREATE_NEW, CreateFileW, DELETE, FILE_APPEND_DATA,
                FILE_CREATION_DISPOSITION, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES, FILE_GENERIC_READ,
                FILE_GENERIC_WRITE, FILE_NAME_NORMALIZED, FILE_READ_ATTRIBUTES, FILE_RENAME_INFO,
                FILE_SHARE_DELETE, FILE_SHARE_MODE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES,
                FileDispositionInfo, FileRenameInfo, GetFileInformationByHandle, GetFinalPathNameByHandleW,
                OPEN_EXISTING, SYNCHRONIZE, SetFileInformationByHandle,
            },
        },
        core::PCWSTR,
    };

    use super::{
        FsError, is_blocked_path, mark_from_elsewhere, path_has_reserved_component, touches_blocked_path,
    };

    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0010;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

    #[derive(Clone, Copy)]
    enum ExpectKind {
        File,
        Dir,
        FileOrDir,
    }

    fn map_win_err(err: windows::core::Error) -> FsError {
        let code = err.code();
        if code == ERROR_FILE_NOT_FOUND.to_hresult() || code == ERROR_PATH_NOT_FOUND.to_hresult() {
            FsError::NotFound
        } else if code == ERROR_FILE_EXISTS.to_hresult() || code == ERROR_ALREADY_EXISTS.to_hresult() {
            FsError::AlreadyExists
        } else if code == ERROR_ACCESS_DENIED.to_hresult() || code == ERROR_DIR_NOT_EMPTY.to_hresult() {
            FsError::Denied
        } else {
            FsError::Io
        }
    }

    fn to_wide_nul(path: &Path) -> Vec<u16> {
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);
        wide
    }

    fn open_handle(
        path: &Path,
        desired_access: u32,
        share_mode: FILE_SHARE_MODE,
        disposition: FILE_CREATION_DISPOSITION,
        flags: FILE_FLAGS_AND_ATTRIBUTES,
    ) -> Result<OwnedHandle, FsError> {
        let wide = to_wide_nul(path);
        // SAFETY: `wide` is NUL-terminated UTF-16 and lives across the call.
        let handle = unsafe {
            CreateFileW(PCWSTR(wide.as_ptr()), desired_access, share_mode, None, disposition, flags, None)
        }
        .map_err(map_win_err)?;
        // SAFETY: `CreateFileW` returned a valid non-invalid handle owned by us.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
    }

    fn query_final_path(handle: HANDLE) -> Result<PathBuf, FsError> {
        // Both FILE_NAME_NORMALIZED and VOLUME_NAME_DOS are 0 (normalized DOS path);
        // GETFINALPATHNAMEBYHANDLE_FLAGS does not implement BitOr in windows 0.101.
        let flags = FILE_NAME_NORMALIZED;
        let mut buf = vec![0u16; 512];
        let len = loop {
            // SAFETY: `handle` is live and `buf` is a writable UTF-16 buffer.
            let n = unsafe { GetFinalPathNameByHandleW(handle, &mut buf, flags) } as usize;
            if n == 0 {
                return Err(FsError::Denied);
            }
            if n < buf.len() {
                break n;
            }
            if n > 32_768 {
                return Err(FsError::Denied);
            }
            buf.resize(n + 1, 0);
        };
        Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf[..len])))
    }

    #[allow(clippy::too_many_arguments)]
    fn verify_handle(
        handle: HANDLE,
        canon_root: &Path,
        expect: ExpectKind,
        check_no_hardlinks: bool,
        check_reserved_name: bool,
        check_ancestor_blocked: bool,
        blocked_dirs: &[PathBuf],
    ) -> Result<(PathBuf, u64), FsError> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: `handle` is live and `info` is writable.
        unsafe { GetFileInformationByHandle(handle, &mut info) }.map_err(|_| FsError::Denied)?;
        if (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return Err(FsError::Denied);
        }
        let is_dir = (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
        match expect {
            ExpectKind::File if is_dir => return Err(FsError::Denied),
            ExpectKind::Dir if !is_dir => return Err(FsError::Denied),
            _ => {}
        }
        if check_no_hardlinks && info.nNumberOfLinks > 1 {
            return Err(FsError::Denied);
        }
        let final_path = query_final_path(handle)?;
        if !final_path.starts_with(canon_root) {
            return Err(FsError::Denied);
        }
        let blocked = if check_ancestor_blocked {
            touches_blocked_path(&final_path, blocked_dirs)
        } else {
            is_blocked_path(&final_path, blocked_dirs)
        };
        if blocked {
            return Err(FsError::Denied);
        }
        if check_reserved_name && path_has_reserved_component(&final_path, canon_root) {
            return Err(FsError::Denied);
        }
        let size = (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow);
        Ok((final_path, size))
    }

    /// Opens and verifies `parent` without `FILE_SHARE_DELETE` so it cannot be
    /// renamed or swapped for an NTFS junction while the returned guard lives.
    fn verify_parent_dir_handle(
        parent: &Path,
        canon_root: &Path,
        blocked_dirs: &[PathBuf],
    ) -> Result<(OwnedHandle, PathBuf), FsError> {
        let handle = open_handle(
            parent,
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0),
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0),
        )?;
        let (final_path, _) = verify_handle(
            HANDLE(handle.as_raw_handle()),
            canon_root,
            ExpectKind::Dir,
            false,
            true,
            false,
            blocked_dirs,
        )?;
        Ok((handle, final_path))
    }

    fn mark_delete_by_handle(handle: HANDLE) -> Result<(), FsError> {
        let disp = FILE_DISPOSITION_INFO { DeleteFile: 1 };
        // SAFETY: `handle` is live with `DELETE` access and `disp` is valid for its size.
        unsafe {
            SetFileInformationByHandle(
                handle,
                FileDispositionInfo,
                std::ptr::from_ref(&disp).cast(),
                std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        }
        .map_err(map_win_err)
    }

    fn rename_by_handle(
        handle: HANDLE,
        dest_full_path: &Path,
        replace_if_exists: bool,
    ) -> Result<(), FsError> {
        let name_wide: Vec<u16> = dest_full_path.as_os_str().encode_wide().collect();
        let name_bytes = u32::try_from(name_wide.len().checked_mul(2).ok_or(FsError::InvalidPath)?)
            .map_err(|_| FsError::InvalidPath)?;
        let header_size = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
        let total_bytes = header_size
            .checked_add((name_wide.len() + 1).checked_mul(2).ok_or(FsError::InvalidPath)?)
            .ok_or(FsError::InvalidPath)?
            .max(std::mem::size_of::<FILE_RENAME_INFO>());
        let qwords = total_bytes.div_ceil(std::mem::size_of::<u64>());
        let mut buf = vec![0u64; qwords];
        let base = buf.as_mut_ptr().cast::<u8>();
        // SAFETY: `buf` is 8-byte aligned (>= align_of::<FILE_RENAME_INFO>()) and has
        // `total_bytes >= size_of::<FILE_RENAME_INFO>()` bytes.
        unsafe {
            let info = base.cast::<FILE_RENAME_INFO>();
            (*info).Anonymous.ReplaceIfExists = u8::from(replace_if_exists);
            (*info).RootDirectory = HANDLE(std::ptr::null_mut());
            (*info).FileNameLength = name_bytes;
            let dst_u16 = base.add(header_size).cast::<u16>();
            std::ptr::copy_nonoverlapping(name_wide.as_ptr(), dst_u16, name_wide.len());
            *dst_u16.add(name_wide.len()) = 0;
        }
        let buf_size = u32::try_from(total_bytes).map_err(|_| FsError::InvalidPath)?;
        // SAFETY: `handle` is live with `DELETE` access and `buf` holds a valid `FILE_RENAME_INFO`.
        unsafe { SetFileInformationByHandle(handle, FileRenameInfo, buf.as_ptr().cast(), buf_size) }
            .map_err(map_win_err)
    }

    pub(super) fn open_read_file(
        canon_root: &Path,
        resolved: &Path,
        blocked_dirs: &[PathBuf],
    ) -> Result<std::fs::File, FsError> {
        let handle = open_handle(
            resolved,
            FILE_GENERIC_READ.0,
            FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
        )
        .map_err(|_| FsError::NotFound)?;
        verify_handle(
            HANDLE(handle.as_raw_handle()),
            canon_root,
            ExpectKind::File,
            false,
            true,
            false,
            blocked_dirs,
        )?;
        Ok(std::fs::File::from(handle))
    }

    pub(super) fn open_staging_file(
        canon_root: &Path,
        parent: &Path,
        temp_name: &str,
        blocked_dirs: &[PathBuf],
    ) -> Result<std::fs::File, FsError> {
        let (_parent_guard, verified_parent) = verify_parent_dir_handle(parent, canon_root, blocked_dirs)?;
        let temp_path = verified_parent.join(temp_name);
        // Open with DELETE access and without FILE_SHARE_DELETE so we can mark
        // MoTW and commit via FileRenameInfo on this exact handle (or delete it
        // immediately by handle if verification fails).
        let handle = open_handle(
            &temp_path,
            FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0 | DELETE.0,
            FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0),
            CREATE_NEW,
            FILE_FLAG_OPEN_REPARSE_POINT,
        )?;
        if verify_handle(
            HANDLE(handle.as_raw_handle()),
            canon_root,
            ExpectKind::File,
            false,
            false,
            false,
            blocked_dirs,
        )
        .is_err()
        {
            let _ = mark_delete_by_handle(HANDLE(handle.as_raw_handle()));
            return Err(FsError::Denied);
        }
        Ok(std::fs::File::from(handle))
    }

    pub(super) fn mark_and_commit_staging_file(
        file: std::fs::File,
        canon_root: &Path,
        parent: &Path,
        dest_name: &str,
        blocked_dirs: &[PathBuf],
    ) -> Result<(), FsError> {
        let handle = HANDLE(file.as_raw_handle());
        let res = (|| -> Result<(), FsError> {
            let (verified_temp, _) =
                verify_handle(handle, canon_root, ExpectKind::File, false, false, false, blocked_dirs)?;
            // Mark :Zone.Identifier while holding `file` without FILE_SHARE_DELETE
            // so the staging file cannot be replaced by a reparse point.
            mark_from_elsewhere(&verified_temp);
            let (_parent_guard, verified_parent) =
                verify_parent_dir_handle(parent, canon_root, blocked_dirs)?;
            let dest_full = verified_parent.join(dest_name);
            if touches_blocked_path(&dest_full, blocked_dirs) {
                return Err(FsError::Denied);
            }
            match open_handle(
                &dest_full,
                FILE_READ_ATTRIBUTES.0,
                FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0),
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0),
            ) {
                Ok(existing_h) => {
                    verify_handle(
                        HANDLE(existing_h.as_raw_handle()),
                        canon_root,
                        ExpectKind::File,
                        false,
                        true,
                        true,
                        blocked_dirs,
                    )?;
                    drop(existing_h);
                }
                Err(FsError::NotFound) => {}
                Err(e) => return Err(e),
            }
            rename_by_handle(handle, &dest_full, true)?;
            verify_handle(handle, canon_root, ExpectKind::File, false, true, false, blocked_dirs)?;
            Ok(())
        })();
        if res.is_err() {
            let _ = mark_delete_by_handle(handle);
        }
        drop(file);
        res
    }

    pub(super) fn open_append_file(
        canon_root: &Path,
        parent: &Path,
        file_name: &str,
        blocked_dirs: &[PathBuf],
    ) -> Result<(std::fs::File, u64), FsError> {
        let (_parent_guard, verified_parent) = verify_parent_dir_handle(parent, canon_root, blocked_dirs)?;
        let dest = verified_parent.join(file_name);
        if touches_blocked_path(&dest, blocked_dirs) {
            return Err(FsError::Denied);
        }
        let access =
            FILE_GENERIC_READ.0 | FILE_APPEND_DATA.0 | FILE_WRITE_ATTRIBUTES.0 | SYNCHRONIZE.0 | DELETE.0;
        let share = FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0);
        let (handle, created_new) =
            match open_handle(&dest, access, share, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT) {
                Ok(h) => (h, false),
                Err(FsError::NotFound) => {
                    match open_handle(&dest, access, share, CREATE_NEW, FILE_FLAG_OPEN_REPARSE_POINT) {
                        Ok(h) => (h, true),
                        Err(FsError::AlreadyExists) => (
                            open_handle(&dest, access, share, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT)?,
                            false,
                        ),
                        Err(e) => return Err(e),
                    }
                }
                Err(e) => return Err(e),
            };
        let verified = verify_handle(
            HANDLE(handle.as_raw_handle()),
            canon_root,
            ExpectKind::File,
            true,
            true,
            false,
            blocked_dirs,
        );
        match verified {
            Ok((_, len)) => Ok((std::fs::File::from(handle), len)),
            Err(e) => {
                if created_new {
                    let _ = mark_delete_by_handle(HANDLE(handle.as_raw_handle()));
                }
                Err(e)
            }
        }
    }

    pub(super) fn mark_append_file_from_elsewhere(
        file: std::fs::File,
        canon_root: &Path,
        blocked_dirs: &[PathBuf],
    ) {
        if let Ok((verified_path, _)) = verify_handle(
            HANDLE(file.as_raw_handle()),
            canon_root,
            ExpectKind::File,
            true,
            true,
            false,
            blocked_dirs,
        ) {
            // `file` is still open without FILE_SHARE_DELETE, so the target
            // cannot be swapped while writing `:Zone.Identifier`.
            mark_from_elsewhere(&verified_path);
        }
        drop(file);
    }

    pub(super) fn delete_file(
        canon_root: &Path,
        entry: &Path,
        blocked_dirs: &[PathBuf],
    ) -> Result<(), FsError> {
        let handle = open_handle(
            entry,
            DELETE.0 | FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0),
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0),
        )?;
        verify_handle(
            HANDLE(handle.as_raw_handle()),
            canon_root,
            ExpectKind::File,
            false,
            true,
            true,
            blocked_dirs,
        )?;
        mark_delete_by_handle(HANDLE(handle.as_raw_handle()))
    }

    pub(super) fn make_dir(
        canon_root: &Path,
        parent: &Path,
        name: &str,
        blocked_dirs: &[PathBuf],
    ) -> Result<(), FsError> {
        let (_parent_guard, verified_parent) = verify_parent_dir_handle(parent, canon_root, blocked_dirs)?;
        let dest = verified_parent.join(name);
        if touches_blocked_path(&dest, blocked_dirs) {
            return Err(FsError::Denied);
        }
        if std::fs::symlink_metadata(&dest).is_ok() {
            return Err(FsError::AlreadyExists);
        }
        std::fs::create_dir(&dest).map_err(|e| {
            if e.kind() == ErrorKind::AlreadyExists { FsError::AlreadyExists } else { FsError::Io }
        })?;
        let handle = open_handle(
            &dest,
            DELETE.0 | FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0),
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0),
        )
        .map_err(|_| {
            let _ = std::fs::remove_dir(&dest);
            FsError::Denied
        })?;
        if verify_handle(
            HANDLE(handle.as_raw_handle()),
            canon_root,
            ExpectKind::Dir,
            false,
            true,
            false,
            blocked_dirs,
        )
        .is_err()
        {
            let _ = mark_delete_by_handle(HANDLE(handle.as_raw_handle()));
            return Err(FsError::Denied);
        }
        Ok(())
    }

    pub(super) fn remove_dir(
        canon_root: &Path,
        entry: &Path,
        blocked_dirs: &[PathBuf],
    ) -> Result<(), FsError> {
        let handle = open_handle(
            entry,
            DELETE.0 | FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0),
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0),
        )?;
        let (final_path, _) = verify_handle(
            HANDLE(handle.as_raw_handle()),
            canon_root,
            ExpectKind::Dir,
            false,
            true,
            true,
            blocked_dirs,
        )?;
        if final_path == canon_root {
            return Err(FsError::Denied);
        }
        mark_delete_by_handle(HANDLE(handle.as_raw_handle())).map_err(|_| FsError::Denied)
    }

    pub(super) fn rename_entry(
        canon_root: &Path,
        src: &Path,
        dst_parent: &Path,
        dst_name: &str,
        blocked_dirs: &[PathBuf],
    ) -> Result<(), FsError> {
        let src_handle = open_handle(
            src,
            DELETE.0 | FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0),
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0),
        )?;
        let (src_final, _) = verify_handle(
            HANDLE(src_handle.as_raw_handle()),
            canon_root,
            ExpectKind::FileOrDir,
            false,
            true,
            true,
            blocked_dirs,
        )?;
        if src_final == canon_root {
            return Err(FsError::Denied);
        }
        let (_dst_parent_guard, verified_dst_parent) =
            verify_parent_dir_handle(dst_parent, canon_root, blocked_dirs)?;
        let dst_full = verified_dst_parent.join(dst_name);
        if touches_blocked_path(&dst_full, blocked_dirs) {
            return Err(FsError::Denied);
        }
        match open_handle(
            &dst_full,
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0),
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0),
        ) {
            Ok(existing_h) => {
                verify_handle(
                    HANDLE(existing_h.as_raw_handle()),
                    canon_root,
                    ExpectKind::FileOrDir,
                    false,
                    true,
                    true,
                    blocked_dirs,
                )?;
                drop(existing_h);
            }
            Err(FsError::NotFound) => {}
            Err(e) => return Err(e),
        }
        rename_by_handle(HANDLE(src_handle.as_raw_handle()), &dst_full, true)?;
        verify_handle(
            HANDLE(src_handle.as_raw_handle()),
            canon_root,
            ExpectKind::FileOrDir,
            false,
            true,
            true,
            blocked_dirs,
        )?;
        Ok(())
    }
}

fn open_existing_file_checked(
    folders: &[FtpFolder],
    vpath: &str,
    blocked_dirs: &[PathBuf],
) -> Result<std::fs::File, FsError> {
    let VirtualLookup::Share { folder, rel } = lookup_virtual(folders, vpath)? else {
        return Err(FsError::Denied);
    };
    if rel.is_empty() {
        return Err(FsError::Denied);
    }
    let (canon_root, resolved) = resolve_existing_in_root(&folder.path, rel, blocked_dirs)?;
    #[cfg(unix)]
    {
        let canon_rel = canonical_rel_string(&resolved, &canon_root)?;
        let (parent_rel, leaf) = match canon_rel.rsplit_once('/') {
            Some((p, l)) => (p, l),
            None => ("", canon_rel.as_str()),
        };
        unix_fs::open_read_file(&canon_root, parent_rel, leaf)
    }
    #[cfg(windows)]
    {
        win_fs::open_read_file(&canon_root, &resolved, blocked_dirs)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let meta = std::fs::metadata(&resolved).map_err(|_| FsError::NotFound)?;
        if !meta.file_type().is_file() {
            return Err(FsError::NotFound);
        }
        std::fs::File::open(&resolved).map_err(|_| FsError::NotFound)
    }
}

fn open_staging_file_checked(
    canon_root: &Path,
    parent: &Path,
    canon_parent_rel: &str,
    temp_path: &Path,
    temp_name: &str,
    blocked_dirs: &[PathBuf],
) -> Result<std::fs::File, FsError> {
    #[cfg(unix)]
    {
        let _ = (parent, temp_path, blocked_dirs);
        unix_fs::open_staging_file(canon_root, canon_parent_rel, temp_name)
    }
    #[cfg(windows)]
    {
        let _ = (canon_parent_rel, temp_path);
        win_fs::open_staging_file(canon_root, parent, temp_name, blocked_dirs)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (canon_root, parent, canon_parent_rel, temp_name, blocked_dirs);
        std::fs::OpenOptions::new().write(true).create_new(true).open(temp_path).map_err(|_| FsError::Io)
    }
}

#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)]
fn commit_staging_file_checked(
    canon_root: &Path,
    canon_parent_rel: &str,
    parent: &Path,
    temp_commit: &Path,
    temp_name: &str,
    dest: &Path,
    dest_name: &str,
    blocked_dirs: &[PathBuf],
) -> Result<(), FsError> {
    #[cfg(unix)]
    {
        let _ = (parent, temp_commit, dest, blocked_dirs);
        unix_fs::commit_staging_file(canon_root, canon_parent_rel, temp_name, dest_name)
    }
    #[cfg(not(unix))]
    {
        let _ = (canon_parent_rel, temp_name, dest_name);
        let canon_parent = std::fs::canonicalize(parent).map_err(|_| FsError::Denied)?;
        if !canon_parent.starts_with(canon_root)
            || is_blocked_path(&canon_parent, blocked_dirs)
            || path_has_reserved_component(&canon_parent, canon_root)
        {
            return Err(FsError::Denied);
        }
        if let Ok(meta) = std::fs::symlink_metadata(dest) {
            if is_symlink_or_reparse(&meta) || !meta.file_type().is_file() {
                return Err(FsError::Denied);
            }
            if let Ok(canon_dest) = std::fs::canonicalize(dest)
                && (!canon_dest.starts_with(canon_root)
                    || touches_blocked_path(&canon_dest, blocked_dirs)
                    || path_has_reserved_component(&canon_dest, canon_root))
            {
                return Err(FsError::Denied);
            }
        }
        std::fs::rename(temp_commit, dest).map_err(|_| FsError::Io)
    }
}

fn open_append_file_checked(
    canon_root: &Path,
    canon_parent_rel: &str,
    parent: &Path,
    dest: &Path,
    file_name: &str,
    blocked_dirs: &[PathBuf],
) -> Result<(std::fs::File, u64), FsError> {
    #[cfg(unix)]
    {
        let _ = (parent, dest, blocked_dirs);
        unix_fs::open_append_file(canon_root, canon_parent_rel, file_name)
    }
    #[cfg(windows)]
    {
        let _ = (canon_parent_rel, dest);
        win_fs::open_append_file(canon_root, parent, file_name, blocked_dirs)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (canon_parent_rel, file_name);
        let canon_parent = std::fs::canonicalize(parent).map_err(|_| FsError::Denied)?;
        if !canon_parent.starts_with(canon_root) || is_blocked_path(&canon_parent, blocked_dirs) {
            return Err(FsError::Denied);
        }
        let file =
            std::fs::OpenOptions::new().create(true).append(true).open(dest).map_err(|_| FsError::Io)?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        Ok((file, len))
    }
}

fn check_existing_dir(
    folders: &[FtpFolder],
    vpath: &str,
    blocked_dirs: &[PathBuf],
) -> Result<String, FsError> {
    match lookup_virtual(folders, vpath)? {
        VirtualLookup::Root => Ok("/".to_owned()),
        VirtualLookup::Share { folder, rel } => {
            let (_, resolved) = resolve_existing_in_root(&folder.path, rel, blocked_dirs)?;
            let meta = std::fs::metadata(&resolved).map_err(|_| FsError::NotFound)?;
            if !meta.is_dir() {
                return Err(FsError::NotFound);
            }
            Ok(vpath.to_owned())
        }
    }
}

fn resolve_write_target(
    folders: &[FtpFolder],
    vpath: &str,
    blocked_dirs: &[PathBuf],
) -> Result<WriteTarget, FsError> {
    let VirtualLookup::Share { folder, rel } = lookup_virtual(folders, vpath)? else {
        return Err(FsError::ReadOnly);
    };
    if !folder.writable {
        return Err(FsError::ReadOnly);
    }
    if rel.is_empty() {
        return Err(FsError::Denied);
    }
    let (parent_rel, name) = match rel.rsplit_once('/') {
        Some((p, n)) => (p, n),
        None => ("", rel),
    };
    if is_reserved_internal_name(name) {
        return Err(FsError::Denied);
    }
    let (canon_root, parent) = resolve_existing_in_root(&folder.path, parent_rel, blocked_dirs)?;
    let parent_meta = std::fs::metadata(&parent).map_err(|_| FsError::NotFound)?;
    if !parent_meta.is_dir() {
        return Err(FsError::NotFound);
    }
    let canon_parent_rel = canonical_rel_string(&parent, &canon_root)?;
    let dest = parent.join(name);
    if touches_blocked_path(&dest, blocked_dirs) {
        return Err(FsError::Denied);
    }
    if let Ok(existing) = std::fs::symlink_metadata(&dest) {
        if is_symlink_or_reparse(&existing) || !existing.file_type().is_file() {
            return Err(FsError::Denied);
        }
        let canon_dest = std::fs::canonicalize(&dest).map_err(|_| FsError::Denied)?;
        if !canon_dest.starts_with(&canon_root)
            || touches_blocked_path(&canon_dest, blocked_dirs)
            || path_has_reserved_component(&canon_dest, &canon_root)
        {
            return Err(FsError::Denied);
        }
    }
    Ok(WriteTarget {
        share_name: folder.name.clone(),
        canon_root,
        canon_parent_rel,
        parent,
        file_name: name.to_owned(),
        dest,
    })
}

fn delete_file(folders: &[FtpFolder], vpath: &str, blocked_dirs: &[PathBuf]) -> Result<(), FsError> {
    let VirtualLookup::Share { folder, rel } = lookup_virtual(folders, vpath)? else {
        return Err(FsError::ReadOnly);
    };
    if !folder.writable {
        return Err(FsError::ReadOnly);
    }
    let (canon_root, _parent, canon_parent_rel, entry, leaf, meta) =
        resolve_entry_no_follow_leaf(&folder.path, rel, blocked_dirs)?;
    if is_symlink_or_reparse(&meta) || !meta.file_type().is_file() {
        return Err(FsError::Denied);
    }
    #[cfg(unix)]
    {
        let _ = entry;
        unix_fs::delete_file(&canon_root, &canon_parent_rel, &leaf)
    }
    #[cfg(windows)]
    {
        let _ = (canon_parent_rel, leaf);
        win_fs::delete_file(&canon_root, &entry, blocked_dirs)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (canon_root, canon_parent_rel, leaf);
        std::fs::remove_file(&entry).map_err(|_| FsError::Io)
    }
}

fn make_dir(folders: &[FtpFolder], vpath: &str, blocked_dirs: &[PathBuf]) -> Result<(), FsError> {
    let VirtualLookup::Share { folder, rel } = lookup_virtual(folders, vpath)? else {
        return Err(FsError::ReadOnly);
    };
    if !folder.writable {
        return Err(FsError::ReadOnly);
    }
    if rel.is_empty() {
        return Err(FsError::AlreadyExists);
    }
    let (parent_rel, name) = match rel.rsplit_once('/') {
        Some((p, n)) => (p, n),
        None => ("", rel),
    };
    if is_reserved_internal_name(name) {
        return Err(FsError::Denied);
    }
    let (canon_root, parent) = resolve_existing_in_root(&folder.path, parent_rel, blocked_dirs)?;
    let canon_parent_rel = canonical_rel_string(&parent, &canon_root)?;
    #[cfg(unix)]
    {
        unix_fs::make_dir(&canon_root, &canon_parent_rel, name)
    }
    #[cfg(windows)]
    {
        let _ = canon_parent_rel;
        win_fs::make_dir(&canon_root, &parent, name, blocked_dirs)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = canon_parent_rel;
        let dest = parent.join(name);
        if touches_blocked_path(&dest, blocked_dirs) {
            return Err(FsError::Denied);
        }
        if std::fs::symlink_metadata(&dest).is_ok() {
            return Err(FsError::AlreadyExists);
        }
        std::fs::create_dir(&dest).map_err(|_| FsError::Io)?;
        let canon = std::fs::canonicalize(&dest).map_err(|_| FsError::Denied)?;
        if !canon.starts_with(&canon_root)
            || is_blocked_path(&canon, blocked_dirs)
            || path_has_reserved_component(&canon, &canon_root)
        {
            let _ = std::fs::remove_dir(&dest);
            return Err(FsError::Denied);
        }
        Ok(())
    }
}

fn remove_dir(folders: &[FtpFolder], vpath: &str, blocked_dirs: &[PathBuf]) -> Result<(), FsError> {
    let VirtualLookup::Share { folder, rel } = lookup_virtual(folders, vpath)? else {
        return Err(FsError::ReadOnly);
    };
    if !folder.writable {
        return Err(FsError::ReadOnly);
    }
    let (canon_root, _parent, canon_parent_rel, entry, leaf, meta) =
        resolve_entry_no_follow_leaf(&folder.path, rel, blocked_dirs)?;
    if is_symlink_or_reparse(&meta) || !meta.is_dir() {
        return Err(FsError::Denied);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = entry;
        unix_fs::remove_dir(&canon_root, &canon_parent_rel, &leaf, (meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        let _ = (canon_parent_rel, leaf);
        win_fs::remove_dir(&canon_root, &entry, blocked_dirs)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (canon_root, canon_parent_rel, leaf);
        std::fs::remove_dir(&entry).map_err(|_| FsError::Denied)
    }
}

fn verify_rename_source(folders: &[FtpFolder], vpath: &str, blocked_dirs: &[PathBuf]) -> Result<(), FsError> {
    let VirtualLookup::Share { folder, rel } = lookup_virtual(folders, vpath)? else {
        return Err(FsError::ReadOnly);
    };
    if !folder.writable {
        return Err(FsError::ReadOnly);
    }
    let (_, _, _, _, _, meta) = resolve_entry_no_follow_leaf(&folder.path, rel, blocked_dirs)?;
    if is_symlink_or_reparse(&meta) {
        return Err(FsError::Denied);
    }
    Ok(())
}

fn rename_entry(
    folders: &[FtpFolder],
    from_vpath: &str,
    to_vpath: &str,
    blocked_dirs: &[PathBuf],
) -> Result<(), FsError> {
    let VirtualLookup::Share { folder: from_folder, rel: from_rel } = lookup_virtual(folders, from_vpath)?
    else {
        return Err(FsError::ReadOnly);
    };
    let VirtualLookup::Share { folder: to_folder, rel: to_rel } = lookup_virtual(folders, to_vpath)? else {
        return Err(FsError::ReadOnly);
    };
    if !from_folder.writable || !to_folder.writable {
        return Err(FsError::ReadOnly);
    }
    // Keep renames within the same shared folder so a rename never crosses
    // share boundaries or moves a shared root itself.
    if from_folder.name != to_folder.name || from_rel.is_empty() || to_rel.is_empty() {
        return Err(FsError::Denied);
    }
    let (canon_root, _src_parent, src_parent_rel, src, src_leaf, src_meta) =
        resolve_entry_no_follow_leaf(&from_folder.path, from_rel, blocked_dirs)?;
    if is_symlink_or_reparse(&src_meta) {
        return Err(FsError::Denied);
    }
    let (dst_parent_rel_raw, dst_name) = match to_rel.rsplit_once('/') {
        Some((p, n)) => (p, n),
        None => ("", to_rel),
    };
    if is_reserved_internal_name(dst_name) {
        return Err(FsError::Denied);
    }
    let (_, dst_parent) = resolve_existing_in_root(&to_folder.path, dst_parent_rel_raw, blocked_dirs)?;
    if !dst_parent.starts_with(&canon_root) {
        return Err(FsError::Denied);
    }
    let dst = dst_parent.join(dst_name);
    if touches_blocked_path(&dst, blocked_dirs) {
        return Err(FsError::Denied);
    }
    if let Ok(existing) = std::fs::symlink_metadata(&dst) {
        if is_symlink_or_reparse(&existing) {
            return Err(FsError::Denied);
        }
        let canon_dst = std::fs::canonicalize(&dst).map_err(|_| FsError::Denied)?;
        if !canon_dst.starts_with(&canon_root)
            || touches_blocked_path(&canon_dst, blocked_dirs)
            || path_has_reserved_component(&canon_dst, &canon_root)
        {
            return Err(FsError::Denied);
        }
    }
    let dst_parent_rel = canonical_rel_string(&dst_parent, &canon_root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = (src, dst);
        unix_fs::rename_entry(
            &canon_root,
            &src_parent_rel,
            &src_leaf,
            (src_meta.dev(), src_meta.ino()),
            &dst_parent_rel,
            dst_name,
        )
    }
    #[cfg(windows)]
    {
        let _ = (src_parent_rel, src_leaf, dst_parent_rel, dst);
        win_fs::rename_entry(&canon_root, &src, &dst_parent, dst_name, blocked_dirs)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (src_parent_rel, src_leaf, dst_parent_rel);
        std::fs::rename(&src, &dst).map_err(|_| FsError::Io)
    }
}

#[derive(Debug, Clone)]
struct ListEntry {
    name: String,
    is_dir: bool,
    size: u64,
    modified: SystemTime,
    writable: bool,
}

fn stat_entry(folders: &[FtpFolder], vpath: &str, blocked_dirs: &[PathBuf]) -> Result<ListEntry, FsError> {
    match lookup_virtual(folders, vpath)? {
        VirtualLookup::Root => Ok(ListEntry {
            name: "/".to_owned(),
            is_dir: true,
            size: 0,
            modified: SystemTime::now(),
            writable: false,
        }),
        VirtualLookup::Share { folder, rel } => {
            let (_, resolved) = resolve_existing_in_root(&folder.path, rel, blocked_dirs)?;
            let md = std::fs::metadata(&resolved).map_err(|_| FsError::NotFound)?;
            let name = if rel.is_empty() {
                folder.name.clone()
            } else {
                rel.rsplit('/').next().unwrap_or(rel).to_owned()
            };
            Ok(ListEntry {
                name,
                is_dir: md.is_dir(),
                size: if md.is_dir() { 0 } else { md.len() },
                modified: md.modified().unwrap_or(UNIX_EPOCH),
                writable: folder.writable,
            })
        }
    }
}

fn list_entries(
    folders: &[FtpFolder],
    vpath: &str,
    max_entries: usize,
    blocked_dirs: &[PathBuf],
) -> Result<Vec<ListEntry>, FsError> {
    match lookup_virtual(folders, vpath)? {
        VirtualLookup::Root => {
            let mut out = Vec::with_capacity(folders.len());
            for folder in folders {
                if out.len() >= max_entries {
                    break;
                }
                if let Ok(canon) = std::fs::canonicalize(&folder.path)
                    && !is_blocked_path(&canon, blocked_dirs)
                    && let Ok(md) = std::fs::metadata(&canon)
                    && md.is_dir()
                {
                    out.push(ListEntry {
                        name: folder.name.clone(),
                        is_dir: true,
                        size: 0,
                        modified: md.modified().unwrap_or(UNIX_EPOCH),
                        writable: folder.writable,
                    });
                }
            }
            Ok(out)
        }
        VirtualLookup::Share { folder, rel } => {
            let (canon_root, resolved) = resolve_existing_in_root(&folder.path, rel, blocked_dirs)?;
            let md = std::fs::metadata(&resolved).map_err(|_| FsError::NotFound)?;
            if md.is_file() {
                let name = rel.rsplit('/').next().unwrap_or(rel).to_owned();
                return Ok(vec![ListEntry {
                    name,
                    is_dir: false,
                    size: md.len(),
                    modified: md.modified().unwrap_or(UNIX_EPOCH),
                    writable: folder.writable,
                }]);
            }
            let read_dir = std::fs::read_dir(&resolved).map_err(|_| FsError::Denied)?;
            let mut keyed: Vec<(ListEntry, String)> = Vec::new();
            for item in read_dir.flatten() {
                if keyed.len() >= max_entries {
                    break;
                }
                let Ok(name) = item.file_name().into_string() else {
                    continue;
                };
                if !is_safe_segment(&name) || is_reserved_internal_name(&name) {
                    continue;
                }
                let item_path = item.path();
                let Ok(lmeta) = std::fs::symlink_metadata(&item_path) else {
                    continue;
                };
                let entry_md = if is_symlink_or_reparse(&lmeta) {
                    let Ok(canon) = std::fs::canonicalize(&item_path) else {
                        continue;
                    };
                    if !canon.starts_with(&canon_root)
                        || is_blocked_path(&canon, blocked_dirs)
                        || path_has_reserved_component(&canon, &canon_root)
                    {
                        continue;
                    }
                    let Ok(target_md) = std::fs::metadata(&canon) else {
                        continue;
                    };
                    target_md
                } else {
                    if !blocked_dirs.is_empty()
                        && let Ok(canon) = std::fs::canonicalize(&item_path)
                        && is_blocked_path(&canon, blocked_dirs)
                    {
                        continue;
                    }
                    lmeta
                };
                if !entry_md.is_dir() && !entry_md.is_file() {
                    continue;
                }
                let sort_key = name.to_lowercase();
                keyed.push((
                    ListEntry {
                        name,
                        is_dir: entry_md.is_dir(),
                        size: if entry_md.is_dir() { 0 } else { entry_md.len() },
                        modified: entry_md.modified().unwrap_or(UNIX_EPOCH),
                        writable: folder.writable,
                    },
                    sort_key,
                ));
            }
            keyed.sort_by(|a, b| {
                b.0.is_dir.cmp(&a.0.is_dir).then_with(|| a.1.cmp(&b.1)).then_with(|| a.0.name.cmp(&b.0.name))
            });
            Ok(keyed.into_iter().map(|(e, _)| e).collect())
        }
    }
}

// ---- Listing & UTC date formatting (zero extra crates) ----

fn unix_secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// Converts Unix timestamp seconds (UTC) into `(year, month 1..=12, day 1..=31, hour, min, sec)`.
fn utc_components(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = (secs % 86_400) as u32;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = i64::from(yoe) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m, d, hour, min, sec)
}

fn format_mlsx_time(t: SystemTime) -> String {
    let (y, m, d, h, min, s) = utc_components(unix_secs(t));
    format!("{y:04}{m:02}{d:02}{h:02}{min:02}{s:02}")
}

fn format_unix_list_line(e: &ListEntry, now: SystemTime) -> String {
    const MONTHS: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let perms = match (e.is_dir, e.writable) {
        (true, true) => "drwxr-xr-x",
        (true, false) => "dr-xr-xr-x",
        (false, true) => "-rw-r--r--",
        (false, false) => "-r--r--r--",
    };
    let (y, m, d, h, min, _) = utc_components(unix_secs(e.modified));
    let month = MONTHS.get((m.saturating_sub(1)) as usize).copied().unwrap_or("Jan");
    let six_months = Duration::from_secs(180 * 86_400);
    let recent = now.duration_since(e.modified).is_ok_and(|age| age < six_months)
        && e.modified.duration_since(now).is_err();
    let date_part =
        if recent { format!("{month} {d:2} {h:02}:{min:02}") } else { format!("{month} {d:2}  {y:04}") };
    format!("{perms} 1 owner group {:>12} {date_part} {}", e.size, e.name)
}

fn format_mlsd_line(e: &ListEntry) -> String {
    let kind = if e.is_dir { "dir" } else { "file" };
    let perm = match (e.is_dir, e.writable) {
        (true, true) => "elcmpdf",
        (true, false) => "el",
        (false, true) => "radfw",
        (false, false) => "r",
    };
    let modify = format_mlsx_time(e.modified);
    if e.is_dir {
        format!("type={kind};modify={modify};perm={perm}; {}", e.name)
    } else {
        format!("type={kind};size={};modify={modify};perm={perm}; {}", e.size, e.name)
    }
}

fn format_mlst_line(e: &ListEntry, vpath: &str) -> String {
    let kind = if e.is_dir { "dir" } else { "file" };
    let perm = match (e.is_dir, e.writable) {
        (true, true) => "elcmpdf",
        (true, false) => "el",
        (false, true) => "radfw",
        (false, false) => "r",
    };
    let modify = format_mlsx_time(e.modified);
    if e.is_dir {
        format!("type={kind};modify={modify};perm={perm}; {vpath}")
    } else {
        format!("type={kind};size={};modify={modify};perm={perm}; {vpath}", e.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{
        ClientConfig, DigitallySignedStruct, SignatureScheme,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
    };
    use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
    use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, BufReader};
    use tokio_rustls::TlsConnector;

    #[derive(Debug)]
    struct AcceptAnyCert(Arc<CryptoProvider>);

    impl ServerCertVerifier for AcceptAnyCert {
        fn verify_server_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.0.signature_verification_algorithms.supported_schemes()
        }
    }

    fn test_tls_connector() -> TlsConnector {
        let provider = crate::tls::provider();
        let cfg = ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAnyCert(provider)))
            .with_no_client_auth();
        TlsConnector::from(Arc::new(cfg))
    }

    async fn read_reply<R: AsyncRead + Unpin>(reader: &mut BufReader<R>) -> String {
        let mut out = String::new();
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        out.push_str(&line);
        if line.len() >= 4 && line.as_bytes()[3] == b'-' {
            let end_prefix = format!("{} ", line.get(..3).unwrap_or(""));
            loop {
                line.clear();
                reader.read_line(&mut line).await.unwrap();
                out.push_str(&line);
                if line.starts_with(&end_prefix) {
                    break;
                }
            }
        }
        out
    }

    async fn send_cmd<S: AsyncRead + AsyncWrite + Unpin>(reader: &mut BufReader<S>, cmd: &str) -> String {
        reader.get_mut().write_all(format!("{cmd}\r\n").as_bytes()).await.unwrap();
        reader.get_mut().flush().await.unwrap();
        read_reply(reader).await
    }

    fn parse_epsv_port(reply: &str) -> u16 {
        let (_, rest) = reply.split_once("(|||").expect("EPSV marker");
        let (port_str, _) = rest.split_once('|').expect("EPSV end");
        port_str.parse().unwrap()
    }

    fn test_config(folders: Vec<FtpFolder>, require_tls: bool) -> FtpConfig {
        FtpConfig {
            folders,
            port: 0,
            fallback_ephemeral_port: true,
            passive_port_range: (0, 0),
            require_tls,
            only_paired_ips: false,
            allowed_ips: None,
            idle_timeout: Duration::from_secs(10),
            server_idle_timeout: None,
            max_upload_bytes: DEFAULT_MAX_UPLOAD_BYTES,
            max_session_upload_bytes: DEFAULT_MAX_SESSION_UPLOAD_BYTES,
            max_total_upload_bytes: DEFAULT_MAX_TOTAL_UPLOAD_BYTES,
            tls_store: None,
            blocked_paths: Vec::new(),
            network_interface: None,
            bind_addresses: Some(vec![Ipv4Addr::LOCALHOST]),
        }
    }

    #[test]
    fn lan_bind_filter_excludes_public_loopback_cgnat_and_multicast_interfaces() {
        let addrs = vec![
            Ipv4Addr::new(127, 0, 0, 1),
            Ipv4Addr::new(8, 8, 8, 8),
            Ipv4Addr::new(203, 0, 113, 5),
            Ipv4Addr::new(192, 168, 1, 20),
            Ipv4Addr::new(10, 0, 0, 5),
            Ipv4Addr::new(100, 64, 10, 2),
            Ipv4Addr::new(100, 127, 255, 1),
            Ipv4Addr::new(169, 254, 1, 2),
            Ipv4Addr::new(224, 0, 0, 167),
            Ipv4Addr::new(0, 0, 0, 0),
            Ipv4Addr::new(255, 255, 255, 255),
        ];
        let filtered = filter_lan_bind_addresses(&addrs);
        assert_eq!(filtered, vec![Ipv4Addr::new(192, 168, 1, 20), Ipv4Addr::new(10, 0, 0, 5)]);

        // Link-local is kept only when no private address exists (CGNAT still excluded).
        assert_eq!(
            filter_lan_bind_addresses(&[
                Ipv4Addr::new(203, 0, 113, 5),
                Ipv4Addr::new(100, 64, 10, 2),
                Ipv4Addr::new(169, 254, 4, 5),
            ]),
            vec![Ipv4Addr::new(169, 254, 4, 5)]
        );
        // Only public/loopback/CGNAT -> empty (refuses to start).
        assert!(
            filter_lan_bind_addresses(&[
                Ipv4Addr::new(127, 0, 0, 1),
                Ipv4Addr::new(1, 1, 1, 1),
                Ipv4Addr::new(100, 64, 1, 1),
            ])
            .is_empty()
        );
    }

    #[test]
    fn random_session_credentials_differ_each_time_and_debug_redacts_secrets() {
        let u1 = generate_username();
        let u2 = generate_username();
        let p1 = generate_password();
        let p2 = generate_password();
        assert!(u1.starts_with("nl_"));
        assert_eq!(p1.len(), 16);
        assert_ne!(p1, p2);
        assert!(u1 != u2 || p1 != p2);

        let status = FtpStatus {
            running: true,
            ended: None,
            addresses: vec![Ipv4Addr::new(192, 168, 1, 5)],
            port: 2121,
            passive_port_range: (DEFAULT_PASSIVE_PORT_START, DEFAULT_PASSIVE_PORT_END),
            username: u1.clone(),
            password: p1.clone(),
            urls: vec![format!("ftpes://{u1}:{p1}@192.168.1.5:2121")],
            require_tls: true,
            only_paired_ips: false,
            cert_fingerprint: "deadbeef".into(),
            active_connections: 0,
            tls_reuse_rejections: 0,
            folders: Vec::new(),
        };
        let dbg = format!("{status:?}");
        assert!(!dbg.contains(&p1), "Debug output must never contain password");
        assert!(!dbg.contains(&u1), "Debug output must never contain username");
    }

    #[tokio::test]
    async fn ftps_requires_tls_and_authenticates_and_transfers_encrypted() {
        let dir = tempfile::tempdir().unwrap();
        let ro = dir.path().join("Docs");
        std::fs::create_dir_all(&ro).unwrap();
        std::fs::write(ro.join("hello.txt"), b"secret-over-ftps").unwrap();

        let server = FtpServer::start(
            test_config(vec![FtpFolder { name: "Docs".into(), path: ro, writable: false }], true),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        let status = server.status();
        assert!(status.running);
        assert!(status.urls[0].starts_with("ftpes://"));

        // Plain USER before AUTH TLS must be rejected when require_tls is true.
        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut plain = BufReader::new(tcp);
        assert!(read_reply(&mut plain).await.starts_with("220 "));
        assert!(send_cmd(&mut plain, &format!("USER {}", status.username)).await.starts_with("534 "));

        // Upgrade with AUTH TLS!
        assert!(send_cmd(&mut plain, "AUTH TLS").await.starts_with("234 "));
        let tcp = plain.into_inner();
        let connector = test_tls_connector();
        let tls =
            connector.connect(ServerName::try_from("localhost").unwrap(), tcp).await.expect("TLS handshake");
        let mut ctrl = BufReader::new(tls);

        // Wrong password fails; right credentials succeed.
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, "PASS wrong-password").await.starts_with("530 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));

        // CCC (clear control channel) is always refused.
        assert!(send_cmd(&mut ctrl, "CCC").await.starts_with("533 "));
        // Active mode (PORT/EPRT) is always refused.
        assert!(send_cmd(&mut ctrl, "PORT 127,0,0,1,20,21").await.starts_with("502 "));
        assert!(send_cmd(&mut ctrl, "EPRT |1|127.0.0.1|5000|").await.starts_with("502 "));

        // Data channel requires PBSZ 0 + PROT P.
        let epsv = send_cmd(&mut ctrl, "EPSV").await;
        assert!(epsv.starts_with("229 "));
        assert!(send_cmd(&mut ctrl, "LIST").await.starts_with("522 "));

        assert!(send_cmd(&mut ctrl, "PBSZ 0").await.starts_with("200 "));
        assert!(send_cmd(&mut ctrl, "PROT C").await.starts_with("534 "));
        assert!(send_cmd(&mut ctrl, "PROT P").await.starts_with("200 "));

        // Download /Docs/hello.txt over encrypted passive data channel.
        let epsv = send_cmd(&mut ctrl, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl.get_mut().write_all(b"RETR /Docs/hello.txt\r\n").await.unwrap();
        ctrl.get_mut().flush().await.unwrap();
        let r150 = read_reply(&mut ctrl).await;
        assert!(r150.starts_with("150 "), "expected 150, got {r150}");

        let data_tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        let mut data_tls =
            connector.connect(ServerName::try_from("localhost").unwrap(), data_tcp).await.expect("data TLS");
        let mut content = Vec::new();
        data_tls.read_to_end(&mut content).await.unwrap();
        assert_eq!(content, b"secret-over-ftps");
        assert!(read_reply(&mut ctrl).await.starts_with("226 "));

        assert!(send_cmd(&mut ctrl, "QUIT").await.starts_with("221 "));
        server.stop();
    }

    #[tokio::test]
    async fn read_only_enforcement_and_writable_folder_operations() {
        let dir = tempfile::tempdir().unwrap();
        let ro_dir = dir.path().join("ReadOnly");
        let rw_dir = dir.path().join("Writable");
        std::fs::create_dir_all(&ro_dir).unwrap();
        std::fs::create_dir_all(&rw_dir).unwrap();
        std::fs::write(ro_dir.join("keep.txt"), b"original").unwrap();

        let server = FtpServer::start(
            test_config(
                vec![
                    FtpFolder { name: "ReadOnly".into(), path: ro_dir.clone(), writable: false },
                    FtpFolder { name: "Writable".into(), path: rw_dir.clone(), writable: true },
                ],
                false,
            ),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));

        // Every mutating command on ReadOnly folder or `/` must fail with 550.
        assert!(send_cmd(&mut ctrl, "MKD /top").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "MKD /ReadOnly/sub").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "DELE /ReadOnly/keep.txt").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "RNFR /ReadOnly/keep.txt").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "STOR /ReadOnly/new.txt").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "APPE /ReadOnly/keep.txt").await.starts_with("550 "));
        assert!(ro_dir.join("keep.txt").exists());
        assert!(!ro_dir.join("new.txt").exists());

        // Writable folder allows MKD, STOR, RNFR/RNTO, DELE, RMD.
        assert!(send_cmd(&mut ctrl, "MKD /Writable/sub").await.starts_with("257 "));
        assert!(rw_dir.join("sub").is_dir());

        let epsv = send_cmd(&mut ctrl, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl.get_mut().write_all(b"STOR /Writable/sub/up.txt\r\n").await.unwrap();
        ctrl.get_mut().flush().await.unwrap();
        assert!(read_reply(&mut ctrl).await.starts_with("150 "));
        let mut data = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        data.write_all(b"uploaded-bytes").await.unwrap();
        data.shutdown().await.unwrap();
        drop(data);
        assert!(read_reply(&mut ctrl).await.starts_with("226 "));
        assert_eq!(std::fs::read(rw_dir.join("sub/up.txt")).unwrap(), b"uploaded-bytes");

        // Rename inside Writable succeeds; rename into ReadOnly fails.
        assert!(send_cmd(&mut ctrl, "RNFR /Writable/sub/up.txt").await.starts_with("350 "));
        assert!(send_cmd(&mut ctrl, "RNTO /ReadOnly/up.txt").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "RNFR /Writable/sub/up.txt").await.starts_with("350 "));
        assert!(send_cmd(&mut ctrl, "RNTO /Writable/sub/renamed.txt").await.starts_with("250 "));
        assert!(rw_dir.join("sub/renamed.txt").exists());

        // Delete file & remove empty directory.
        assert!(send_cmd(&mut ctrl, "DELE /Writable/sub/renamed.txt").await.starts_with("250 "));
        assert!(send_cmd(&mut ctrl, "RMD /Writable/sub").await.starts_with("250 "));
        // Cannot delete the shared root itself!
        assert!(send_cmd(&mut ctrl, "RMD /Writable").await.starts_with("550 "));
        assert!(rw_dir.is_dir());

        server.stop();
    }

    #[tokio::test]
    async fn path_traversal_and_reserved_names_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Shared");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(dir.path().join("outside.txt"), b"top-secret").unwrap();
        std::fs::write(shared.join("ok.txt"), b"ok").unwrap();

        let server = FtpServer::start(
            test_config(vec![FtpFolder { name: "Shared".into(), path: shared, writable: true }], false),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));

        for bad in [
            "RETR /Shared/../outside.txt",
            "RETR /../outside.txt",
            "RETR /Shared/../../Windows/win.ini",
            "RETR /Shared\\ok.txt",
            "RETR C:/Windows/win.ini",
            "RETR /Shared/ok.txt:stream",
            "STOR /Shared/CON.txt",
            "STOR /Shared/NUL",
            "STOR /Shared/COM1",
            "STOR /Shared/trailing.",
            "CWD /Shared/../",
            "MKD /Shared/../evil",
            "DELE /Shared/../outside.txt",
        ] {
            let reply = send_cmd(&mut ctrl, bad).await;
            assert!(reply.starts_with("550 "), "expected 550 for `{bad}`, got `{reply}`");
        }
        // CWD .. and CDUP clamp safely at `/`.
        assert!(send_cmd(&mut ctrl, "CWD /Shared").await.starts_with("250 "));
        assert!(send_cmd(&mut ctrl, "CWD ..").await.starts_with("250 "));
        assert!(send_cmd(&mut ctrl, "PWD").await.contains("\"/\""));
        assert!(send_cmd(&mut ctrl, "CDUP").await.starts_with("250 "));
        assert!(send_cmd(&mut ctrl, "PWD").await.contains("\"/\""));
        assert!(dir.path().join("outside.txt").exists());

        server.stop();
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_ntfs_junction_escape_outside_shared_folder_is_blocked() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Shared");
        let outside = dir.path().join("OutsideSecret");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret.txt"), b"do-not-leak").unwrap();

        let junction = shared.join("escape_junction");
        let status_cmd = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&outside)
            .output()
            .expect("mklink /J");
        assert!(
            status_cmd.status.success(),
            "mklink /J failed: {}",
            String::from_utf8_lossy(&status_cmd.stderr)
        );

        let server = FtpServer::start(
            test_config(
                vec![FtpFolder { name: "Shared".into(), path: shared.clone(), writable: true }],
                false,
            ),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));

        // Reading, listing, changing dir, writing, mkdir, deleting through the junction MUST fail!
        assert!(send_cmd(&mut ctrl, "CWD /Shared/escape_junction").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "RETR /Shared/escape_junction/secret.txt").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "SIZE /Shared/escape_junction/secret.txt").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "STOR /Shared/escape_junction/pwn.txt").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "MKD /Shared/escape_junction/pwn_dir").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "DELE /Shared/escape_junction/secret.txt").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "RMD /Shared/escape_junction").await.starts_with("550 "));

        // Listing /Shared must hide the escaping junction!
        let epsv = send_cmd(&mut ctrl, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl.get_mut().write_all(b"NLST /Shared\r\n").await.unwrap();
        ctrl.get_mut().flush().await.unwrap();
        assert!(read_reply(&mut ctrl).await.starts_with("150 "));
        let mut data = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        let mut listing = String::new();
        data.read_to_string(&mut listing).await.unwrap();
        assert!(!listing.contains("escape_junction"), "escaping junction must not be listed: {listing}");
        assert!(read_reply(&mut ctrl).await.starts_with("226 "));

        assert!(outside.join("secret.txt").exists());
        assert!(!outside.join("pwn.txt").exists());

        server.stop();
        // Clean up junction before tempdir drops.
        let _ = std::fs::remove_dir(&junction);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unix_symlink_escape_outside_shared_folder_is_blocked() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Shared");
        let outside = dir.path().join("OutsideSecret");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret.txt"), b"do-not-leak").unwrap();

        std::os::unix::fs::symlink(&outside, shared.join("escape_dir")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.txt"), shared.join("escape_file.txt")).unwrap();

        let server = FtpServer::start(
            test_config(vec![FtpFolder { name: "Shared".into(), path: shared, writable: true }], false),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));

        assert!(send_cmd(&mut ctrl, "CWD /Shared/escape_dir").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "RETR /Shared/escape_dir/secret.txt").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "RETR /Shared/escape_file.txt").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "STOR /Shared/escape_dir/pwn.txt").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "DELE /Shared/escape_file.txt").await.starts_with("550 "));

        server.stop();
    }

    #[tokio::test]
    async fn only_paired_ips_gates_connections_and_idle_timeout_stops_server() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Shared");
        std::fs::create_dir_all(&shared).unwrap();

        let allowed = Arc::new(Mutex::new(Vec::<IpAddr>::new()));
        let allowed_cb = allowed.clone();
        let cfg = FtpConfig {
            folders: vec![FtpFolder { name: "Shared".into(), path: shared, writable: false }],
            port: 0,
            fallback_ephemeral_port: true,
            passive_port_range: (0, 0),
            require_tls: false,
            only_paired_ips: true,
            allowed_ips: Some(Arc::new(move || allowed_cb.lock().unwrap().clone())),
            idle_timeout: Duration::from_secs(5),
            server_idle_timeout: Some(Duration::from_millis(250)),
            max_upload_bytes: DEFAULT_MAX_UPLOAD_BYTES,
            max_session_upload_bytes: DEFAULT_MAX_SESSION_UPLOAD_BYTES,
            max_total_upload_bytes: DEFAULT_MAX_TOTAL_UPLOAD_BYTES,
            tls_store: None,
            blocked_paths: Vec::new(),
            network_interface: None,
            bind_addresses: Some(vec![Ipv4Addr::LOCALHOST]),
        };

        let server = FtpServer::start(cfg, Arc::new(|| {})).await.unwrap();
        let status = server.status();

        // Localhost not in allowed_ips -> server immediately closes socket without 220 greeting.
        let mut rejected = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut buf = [0u8; 64];
        let n = tokio::time::timeout(Duration::from_secs(2), rejected.read(&mut buf))
            .await
            .expect("read should not hang")
            .unwrap_or(0);
        assert_eq!(n, 0, "unlisted IP must be closed immediately");

        // Add localhost to paired IPs -> greeting arrives!
        allowed.lock().unwrap().push(IpAddr::V4(Ipv4Addr::LOCALHOST));
        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        drop(ctrl);

        // Wait for server idle timeout to stop the server automatically.
        let mut stopped = false;
        for _ in 0..30 {
            if !server.status().running {
                stopped = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(stopped, "server must auto-stop on idle timeout");
        assert_eq!(server.status().ended, Some(FtpEnded::IdleTimeout));
    }

    #[tokio::test]
    async fn brute_force_auth_failures_rate_limit_peer() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Shared");
        std::fs::create_dir_all(&shared).unwrap();

        let server = FtpServer::start(
            test_config(vec![FtpFolder { name: "Shared".into(), path: shared, writable: false }], false),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        for i in 0..MAX_AUTH_FAILURES {
            assert!(send_cmd(&mut ctrl, "USER wrong").await.starts_with("331 "));
            let r = send_cmd(&mut ctrl, "PASS wrong").await;
            if i + 1 < MAX_AUTH_FAILURES {
                assert!(r.starts_with("530 "), "attempt {i}: expected 530, got {r}");
            } else {
                assert!(r.starts_with("421 "), "final attempt: expected 421 lockout, got {r}");
            }
        }
        // F8: Already-blocked IP must be rejected at TCP accept before 220 greeting.
        let mut blocked_tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut buf = [0u8; 32];
        let n = tokio::time::timeout(Duration::from_secs(2), blocked_tcp.read(&mut buf))
            .await
            .expect("blocked peer socket should close immediately")
            .unwrap_or(0);
        assert_eq!(n, 0, "rate-limited peer must be rejected at accept");
        server.stop();
    }

    #[tokio::test]
    async fn interface_binding_refuses_public_and_unspecified_addresses() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Shared");
        std::fs::create_dir_all(&shared).unwrap();

        for disallowed in [
            vec![Ipv4Addr::UNSPECIFIED],
            vec![Ipv4Addr::new(8, 8, 8, 8)],
            vec![Ipv4Addr::new(203, 0, 113, 10), Ipv4Addr::BROADCAST],
        ] {
            let mut cfg = test_config(
                vec![FtpFolder { name: "Shared".into(), path: shared.clone(), writable: false }],
                false,
            );
            cfg.bind_addresses = Some(disallowed);
            let res = FtpServer::start(cfg, Arc::new(|| {})).await;
            assert!(matches!(res, Err(FtpStartError::NoNetwork)));
        }
    }

    #[tokio::test]
    async fn parser_limits_reject_oversized_lines_control_chars_pipelined_tls_and_command_floods() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Shared");
        std::fs::create_dir_all(&shared).unwrap();

        let server = FtpServer::start(
            test_config(vec![FtpFolder { name: "Shared".into(), path: shared, writable: false }], false),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        let status = server.status();

        // 1. Oversized command line (> MAX_CMD_LINE) -> 500 and closes.
        {
            let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
            let mut ctrl = BufReader::new(tcp);
            assert!(read_reply(&mut ctrl).await.starts_with("220 "));
            let long = format!("NOOP {}\r\n", "A".repeat(MAX_CMD_LINE + 64));
            ctrl.get_mut().write_all(long.as_bytes()).await.unwrap();
            ctrl.get_mut().flush().await.unwrap();
            let reply = read_reply(&mut ctrl).await;
            assert!(reply.starts_with("500 "), "expected 500 for oversized line, got {reply}");
        }

        // 2. NUL byte control character -> 501.
        {
            let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
            let mut ctrl = BufReader::new(tcp);
            assert!(read_reply(&mut ctrl).await.starts_with("220 "));
            ctrl.get_mut().write_all(b"NOOP \0bad\r\n").await.unwrap();
            ctrl.get_mut().flush().await.unwrap();
            let reply = read_reply(&mut ctrl).await;
            assert!(reply.starts_with("501 "), "expected 501 for NUL byte, got {reply}");
            let _ = send_cmd(&mut ctrl, "QUIT").await;
        }

        // 3. Pipelined bytes after AUTH TLS -> 500 (CVE-2011-0411 defense).
        {
            let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
            let mut ctrl = BufReader::new(tcp);
            assert!(read_reply(&mut ctrl).await.starts_with("220 "));
            ctrl.get_mut().write_all(b"AUTH TLS\r\nUSER injected\r\n").await.unwrap();
            ctrl.get_mut().flush().await.unwrap();
            let reply = read_reply(&mut ctrl).await;
            assert!(reply.starts_with("500 "), "expected 500 for pipelined AUTH TLS, got {reply}");
        }

        // 4. Pre-auth command flood (> MAX_PRE_AUTH_COMMANDS) -> 421 lockout.
        {
            let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
            let mut ctrl = BufReader::new(tcp);
            assert!(read_reply(&mut ctrl).await.starts_with("220 "));
            for _ in 0..MAX_PRE_AUTH_COMMANDS {
                assert!(send_cmd(&mut ctrl, "NOOP").await.starts_with("200 "));
            }
            let reply = send_cmd(&mut ctrl, "NOOP").await;
            assert!(reply.starts_with("421 "), "expected 421 after pre-auth cap, got {reply}");
        }

        // 5. Consecutive invalid commands after login -> 421.
        {
            let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
            let mut ctrl = BufReader::new(tcp);
            assert!(read_reply(&mut ctrl).await.starts_with("220 "));
            assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
            assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));
            for i in 0..MAX_CONSECUTIVE_ERRORS {
                let r = send_cmd(&mut ctrl, "BOGUSCMD").await;
                if i + 1 < MAX_CONSECUTIVE_ERRORS {
                    assert!(r.starts_with("502 "), "error {i}: expected 502, got {r}");
                } else {
                    assert!(r.starts_with("421 "), "final error: expected 421, got {r}");
                }
            }
        }

        server.stop();
    }

    #[tokio::test]
    async fn upload_size_limit_rejects_oversized_stor_and_appe_and_cleans_staged_file() {
        let dir = tempfile::tempdir().unwrap();
        let rw = dir.path().join("Writable");
        std::fs::create_dir_all(&rw).unwrap();

        let mut cfg =
            test_config(vec![FtpFolder { name: "Writable".into(), path: rw.clone(), writable: true }], false);
        cfg.max_upload_bytes = 1024;
        let server = FtpServer::start(cfg, Arc::new(|| {})).await.unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));

        // Oversized STOR (> 1024 bytes) fails with 552 and removes temp file.
        let epsv = send_cmd(&mut ctrl, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl.get_mut().write_all(b"STOR /Writable/too_big.bin\r\n").await.unwrap();
        ctrl.get_mut().flush().await.unwrap();
        assert!(read_reply(&mut ctrl).await.starts_with("150 "));
        let mut data = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        let _ = data.write_all(&[b'x'; 2048]).await;
        let _ = data.shutdown().await;
        drop(data);
        let reply = read_reply(&mut ctrl).await;
        assert!(reply.starts_with("552 "), "expected 552 for oversized STOR, got {reply}");
        assert!(!rw.join("too_big.bin").exists());
        let leftovers: Vec<_> = std::fs::read_dir(&rw)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(".nectarlink"))
            .collect();
        assert!(leftovers.is_empty(), "staged temp file must be cleaned up");

        // Small STOR (600 bytes) succeeds.
        let epsv = send_cmd(&mut ctrl, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl.get_mut().write_all(b"STOR /Writable/ok.bin\r\n").await.unwrap();
        ctrl.get_mut().flush().await.unwrap();
        assert!(read_reply(&mut ctrl).await.starts_with("150 "));
        let mut data = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        data.write_all(&[b'a'; 600]).await.unwrap();
        data.shutdown().await.unwrap();
        drop(data);
        assert!(read_reply(&mut ctrl).await.starts_with("226 "));

        // APPE pushing total past 1024 bytes fails with 552.
        let epsv = send_cmd(&mut ctrl, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl.get_mut().write_all(b"APPE /Writable/ok.bin\r\n").await.unwrap();
        ctrl.get_mut().flush().await.unwrap();
        assert!(read_reply(&mut ctrl).await.starts_with("150 "));
        let mut data = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        let _ = data.write_all(&[b'b'; 600]).await;
        let _ = data.shutdown().await;
        drop(data);
        let reply = read_reply(&mut ctrl).await;
        assert!(reply.starts_with("552 "), "expected 552 for oversized APPE, got {reply}");

        // REST > 0 + STOR is rejected cleanly with 504 instead of truncating.
        assert!(send_cmd(&mut ctrl, "REST 10").await.starts_with("350 "));
        assert!(send_cmd(&mut ctrl, "STOR /Writable/ok.bin").await.starts_with("504 "));

        // Rotating credentials disconnects existing sessions and rejects old creds
        // immediately without disconnecting newly opened sessions when background
        // certificate regeneration finishes.
        let old_user = status.username.clone();
        let old_pass = status.password.clone();
        server.rotate_credentials();
        let new_status = server.status();
        assert_ne!(old_pass, new_status.password);

        // Old session must be disconnected promptly.
        let mut old_line = String::new();
        let _ = ctrl.get_mut().write_all(b"NOOP\r\n").await;
        let _ = ctrl.get_mut().flush().await;
        let old_n = tokio::time::timeout(Duration::from_secs(2), ctrl.read_line(&mut old_line))
            .await
            .expect("old session should disconnect promptly")
            .unwrap_or(0);
        assert_eq!(old_n, 0, "pre-rotation session must be disconnected, got `{old_line}`");

        let tcp2 = TcpStream::connect((Ipv4Addr::LOCALHOST, new_status.port)).await.unwrap();
        let mut ctrl2 = BufReader::new(tcp2);
        let greet = read_reply(&mut ctrl2).await;
        assert!(greet.starts_with("220 "), "expected 220 greeting, got `{greet}`");
        let user_reply = send_cmd(&mut ctrl2, &format!("USER {old_user}")).await;
        assert!(user_reply.starts_with("331 "), "expected 331 for old user, got `{user_reply}`");
        let pass_reply = send_cmd(&mut ctrl2, &format!("PASS {old_pass}")).await;
        assert!(pass_reply.starts_with("530 "), "expected 530 for old password, got `{pass_reply}`");

        // New credentials work on the same post-rotation connection.
        let new_user_reply = send_cmd(&mut ctrl2, &format!("USER {}", new_status.username)).await;
        assert!(new_user_reply.starts_with("331 "), "expected 331 for new user, got `{new_user_reply}`");
        let new_pass_reply = send_cmd(&mut ctrl2, &format!("PASS {}", new_status.password)).await;
        assert!(new_pass_reply.starts_with("230 "), "expected 230 for new password, got `{new_pass_reply}`");

        server.stop();
    }

    #[tokio::test]
    async fn ftps_data_channel_requires_control_tls_session_reuse() {
        let dir = tempfile::tempdir().unwrap();
        let ro = dir.path().join("Docs");
        std::fs::create_dir_all(&ro).unwrap();
        std::fs::write(ro.join("secret.txt"), b"must-resume-tls").unwrap();

        let server = FtpServer::start(
            test_config(vec![FtpFolder { name: "Docs".into(), path: ro, writable: false }], true),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut plain = BufReader::new(tcp);
        assert!(read_reply(&mut plain).await.starts_with("220 "));
        assert!(send_cmd(&mut plain, "AUTH TLS").await.starts_with("234 "));

        let ctrl_connector = test_tls_connector();
        let tls = ctrl_connector
            .connect(ServerName::try_from("localhost").unwrap(), plain.into_inner())
            .await
            .expect("control TLS");
        let mut ctrl = BufReader::new(tls);
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));
        assert!(send_cmd(&mut ctrl, "PBSZ 0").await.starts_with("200 "));
        assert!(send_cmd(&mut ctrl, "PROT P").await.starts_with("200 "));

        // A second independent TLS client (no control session ticket) from the
        // same IP must be rejected with 425 when racing the passive data port.
        let epsv = send_cmd(&mut ctrl, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl.get_mut().write_all(b"RETR /Docs/secret.txt\r\n").await.unwrap();
        ctrl.get_mut().flush().await.unwrap();
        assert!(read_reply(&mut ctrl).await.starts_with("150 "));

        let rogue_connector = test_tls_connector();
        let rogue_tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        let _ = rogue_connector.connect(ServerName::try_from("localhost").unwrap(), rogue_tcp).await;
        let reply = read_reply(&mut ctrl).await;
        assert!(reply.starts_with("425 "), "expected 425 without TLS session reuse, got {reply}");
        assert_eq!(server.status().tls_reuse_rejections, 1, "reuse rejection must be recorded for UI hint");

        // Resuming the control TLS session with the same connector succeeds and clears the hint.
        let epsv = send_cmd(&mut ctrl, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl.get_mut().write_all(b"RETR /Docs/secret.txt\r\n").await.unwrap();
        ctrl.get_mut().flush().await.unwrap();
        assert!(read_reply(&mut ctrl).await.starts_with("150 "));
        let data_tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        let mut data_tls = ctrl_connector
            .connect(ServerName::try_from("localhost").unwrap(), data_tcp)
            .await
            .expect("resumed data TLS");
        let mut content = Vec::new();
        data_tls.read_to_end(&mut content).await.unwrap();
        assert_eq!(content, b"must-resume-tls");
        assert!(read_reply(&mut ctrl).await.starts_with("226 "));
        assert_eq!(server.status().tls_reuse_rejections, 0, "resumed transfer should clear reuse hint");

        server.stop();
    }

    #[tokio::test]
    async fn tls_certificate_persists_per_install_and_rotates_on_new_password() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Shared");
        std::fs::create_dir_all(&shared).unwrap();
        let cert_path = dir.path().join("ftp-tls.enc");

        let make_cfg = || {
            let mut cfg = test_config(
                vec![FtpFolder { name: "Shared".into(), path: shared.clone(), writable: false }],
                true,
            );
            cfg.tls_store = Some(FtpTlsStore {
                path: cert_path.clone(),
                protector: Arc::new(crate::identity::PlainKeyProtector),
            });
            cfg
        };

        let s1 = FtpServer::start(make_cfg(), Arc::new(|| {})).await.unwrap();
        let fp1 = s1.status().cert_fingerprint;
        assert_eq!(fp1.len(), 64);
        assert_eq!(format_cert_fingerprint(&fp1).split(':').count(), 32);
        s1.stop();

        // Restarting reuses the persisted install certificate.
        let s2 = FtpServer::start(make_cfg(), Arc::new(|| {})).await.unwrap();
        let pass_before = s2.status().password;
        assert_eq!(s2.status().cert_fingerprint, fp1, "cert fingerprint must stay stable across restarts");

        // Rotating credentials ("New password") rotates password immediately and
        // rotates + persists a new cert off-thread (N7).
        s2.rotate_credentials();
        assert_ne!(s2.status().password, pass_before, "password must rotate immediately");
        let mut fp2 = s2.status().cert_fingerprint;
        for _ in 0..200 {
            fp2 = s2.status().cert_fingerprint;
            if fp2 != fp1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(fp2.len(), 64);
        assert_ne!(fp2, fp1, "New password must rotate the FTPS certificate");
        s2.stop();

        let s3 = FtpServer::start(make_cfg(), Arc::new(|| {})).await.unwrap();
        assert_eq!(s3.status().cert_fingerprint, fp2, "rotated cert must persist");
        s3.stop();
    }

    #[tokio::test]
    async fn folder_removal_and_read_only_downgrade_disconnect_active_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let rw = dir.path().join("Writable");
        std::fs::create_dir_all(&rw).unwrap();

        let server = FtpServer::start(
            test_config(vec![FtpFolder { name: "Writable".into(), path: rw.clone(), writable: true }], false),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));

        // Downgrading writable -> read-only cancels existing sessions immediately.
        server.update_folders(vec![FtpFolder { name: "Writable".into(), path: rw.clone(), writable: false }]);
        let mut line = String::new();
        let _ = ctrl.get_mut().write_all(b"NOOP\r\n").await;
        let _ = ctrl.get_mut().flush().await;
        let n = tokio::time::timeout(Duration::from_secs(2), ctrl.read_line(&mut line))
            .await
            .expect("session should disconnect promptly")
            .unwrap_or(0);
        assert_eq!(n, 0, "downgraded session must be disconnected, got `{line}`");

        // Reconnect and verify writes are now refused, then remove folder and confirm disconnect.
        let tcp2 = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl2 = BufReader::new(tcp2);
        assert!(read_reply(&mut ctrl2).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl2, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl2, &format!("PASS {}", status.password)).await.starts_with("230 "));
        assert!(send_cmd(&mut ctrl2, "MKD /Writable/nope").await.starts_with("550 "));

        server.update_folders(Vec::new());
        let mut line2 = String::new();
        let _ = ctrl2.get_mut().write_all(b"NOOP\r\n").await;
        let _ = ctrl2.get_mut().flush().await;
        let n2 = tokio::time::timeout(Duration::from_secs(2), ctrl2.read_line(&mut line2))
            .await
            .expect("session should disconnect on folder removal")
            .unwrap_or(0);
        assert_eq!(n2, 0, "folder removal must disconnect active sessions");

        server.stop();
    }

    #[tokio::test]
    async fn appe_rejects_hardlinked_file() {
        let dir = tempfile::tempdir().unwrap();
        let rw = dir.path().join("Writable");
        let outside = dir.path().join("outside.txt");
        std::fs::create_dir_all(&rw).unwrap();
        std::fs::write(&outside, b"untouched").unwrap();
        if std::fs::hard_link(&outside, rw.join("linked.txt")).is_err() {
            // Skip on filesystems that disallow hard links.
            return;
        }

        let server = FtpServer::start(
            test_config(vec![FtpFolder { name: "Writable".into(), path: rw.clone(), writable: true }], false),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));

        let epsv = send_cmd(&mut ctrl, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl.get_mut().write_all(b"APPE /Writable/linked.txt\r\n").await.unwrap();
        ctrl.get_mut().flush().await.unwrap();
        assert!(read_reply(&mut ctrl).await.starts_with("150 "));
        let mut data = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        let _ = data.write_all(b"-tampered").await;
        let _ = data.shutdown().await;
        drop(data);
        let reply = read_reply(&mut ctrl).await;
        assert!(reply.starts_with("550 "), "APPE on hardlink must fail with 550, got {reply}");
        assert_eq!(std::fs::read(&outside).unwrap(), b"untouched");

        server.stop();
    }

    #[test]
    fn admitted_ftp_peer_rejects_cgnat_public_and_off_subnet_hosts() {
        let lan_net = netdev::ipnet::IpNet::V4(
            netdev::ipnet::Ipv4Net::new(Ipv4Addr::new(192, 168, 1, 10), 24).unwrap(),
        );
        let link_local_net = netdev::ipnet::IpNet::V4(
            netdev::ipnet::Ipv4Net::new(Ipv4Addr::new(169, 254, 1, 10), 16).unwrap(),
        );
        let cgnat_net =
            netdev::ipnet::IpNet::V4(netdev::ipnet::Ipv4Net::new(Ipv4Addr::new(100, 64, 10, 2), 16).unwrap());
        let public_v4_net =
            netdev::ipnet::IpNet::V4(netdev::ipnet::Ipv4Net::new(Ipv4Addr::new(203, 0, 113, 5), 24).unwrap());
        let public_v6_net = netdev::ipnet::IpNet::V6(
            netdev::ipnet::Ipv6Net::new("2001:db8::1".parse().unwrap(), 64).unwrap(),
        );
        let ula_v6_net = netdev::ipnet::IpNet::V6(
            netdev::ipnet::Ipv6Net::new("fd12:3456:789a::1".parse().unwrap(), 64).unwrap(),
        );
        let nets = filter_ftp_own_nets(vec![
            lan_net,
            link_local_net,
            cgnat_net,
            public_v4_net,
            public_v6_net,
            ula_v6_net,
        ]);
        assert!(nets.contains(&lan_net));
        assert!(nets.contains(&link_local_net));
        assert!(nets.contains(&ula_v6_net));
        assert!(!nets.contains(&cgnat_net));
        assert!(!nets.contains(&public_v4_net), "public IPv4 subnets must never be admitted");
        assert!(!nets.contains(&public_v6_net), "public IPv6 subnets must never be admitted");

        assert!(is_admitted_ftp_peer(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 55)), &nets));
        assert!(!is_admitted_ftp_peer(IpAddr::V4(Ipv4Addr::new(192, 168, 2, 55)), &nets));
        assert!(!is_admitted_ftp_peer(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5)), &nets));
        assert!(!is_admitted_ftp_peer(IpAddr::V4(Ipv4Addr::new(100, 64, 10, 9)), &nets));
        assert!(!is_admitted_ftp_peer(IpAddr::V4(Ipv4Addr::new(100, 64, 10, 9)), &[cgnat_net]));
        assert!(!is_admitted_ftp_peer(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 99)), &nets));
        assert!(!is_admitted_ftp_peer(IpAddr::V4(Ipv4Addr::LOCALHOST), &nets));
        assert!(!is_admitted_ftp_peer(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), &nets));
    }

    #[tokio::test]
    async fn pre_auth_cap_and_unauthenticated_slowloris_do_not_defeat_idle_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Shared");
        std::fs::create_dir_all(&shared).unwrap();

        let mut cfg =
            test_config(vec![FtpFolder { name: "Shared".into(), path: shared, writable: false }], false);
        cfg.server_idle_timeout = Some(Duration::from_millis(250));
        cfg.idle_timeout = Duration::from_secs(5);
        let server = FtpServer::start(cfg, Arc::new(|| {})).await.unwrap();
        let status = server.status();

        // Open MAX_PRE_AUTH_PER_IP unauthenticated sockets.
        let mut held = Vec::new();
        for _ in 0..MAX_PRE_AUTH_PER_IP {
            let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
            let mut r = BufReader::new(tcp);
            assert!(read_reply(&mut r).await.starts_with("220 "));
            held.push(r);
        }
        // Next unauthenticated socket from same IP is rejected immediately.
        let mut extra = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut buf = [0u8; 32];
        let n = tokio::time::timeout(Duration::from_secs(2), extra.read(&mut buf))
            .await
            .expect("extra pre-auth socket must close")
            .unwrap_or(0);
        assert_eq!(n, 0, "pre-auth per-IP cap must reject excess unauthenticated sockets");

        // Even while unauthenticated sockets stay open, server idle timeout still fires.
        let mut stopped = false;
        for _ in 0..30 {
            if !server.status().running {
                stopped = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(stopped, "unauthenticated sockets must not keep server idle watchdog alive");
        assert_eq!(server.status().ended, Some(FtpEnded::IdleTimeout));
        drop(held);
    }

    #[tokio::test]
    async fn slowloris_trickle_hits_absolute_pre_auth_deadline() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Shared");
        std::fs::create_dir_all(&shared).unwrap();

        let mut cfg =
            test_config(vec![FtpFolder { name: "Shared".into(), path: shared, writable: false }], false);
        cfg.idle_timeout = Duration::from_millis(300);
        let server = FtpServer::start(cfg, Arc::new(|| {})).await.unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        ctrl.get_mut().write_all(b"NO").await.unwrap();
        ctrl.get_mut().flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(160)).await;
        let _ = ctrl.get_mut().write_all(b"OP").await;
        let _ = ctrl.get_mut().flush().await;
        let reply = tokio::time::timeout(Duration::from_secs(2), read_reply(&mut ctrl))
            .await
            .expect("slowloris must time out");
        assert!(reply.starts_with("421 "), "expected 421 timeout, got `{reply}`");
        server.stop();
    }

    #[test]
    fn auth_tracker_evicts_oldest_non_blocked_and_preserves_active_lockouts() {
        let mut tracker = AuthTracker::new();
        let t0 = Instant::now();
        let attacker = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1));
        for _ in 0..MAX_AUTH_FAILURES {
            tracker.record_failure(attacker, t0);
        }
        assert!(tracker.is_blocked(attacker, t0));

        // Fill remaining slots with 1-failure non-blocked entries.
        let oldest_non_blocked = IpAddr::V4(Ipv4Addr::new(192, 168, 2, 1));
        tracker.record_failure(oldest_non_blocked, t0 + Duration::from_millis(1));
        for i in 2..MAX_TRACKED_AUTH_IPS {
            let ip = IpAddr::V4(Ipv4Addr::new(192, 168, 2 + (i / 250) as u8, (i % 250) as u8));
            tracker.record_failure(ip, t0 + Duration::from_millis(i as u64));
        }

        // Adding another IP evicts `oldest_non_blocked`, NOT `attacker`.
        let newcomer = IpAddr::V4(Ipv4Addr::new(192, 168, 99, 1));
        tracker.record_failure(newcomer, t0 + Duration::from_millis(500));
        assert!(tracker.is_blocked(attacker, t0 + Duration::from_millis(500)));
        assert!(!tracker.failures.contains_key(&oldest_non_blocked));

        // If every slot is actively blocked, a newcomer is throttled without evicting any lockout.
        let mut full_blocked = AuthTracker::new();
        for i in 0..MAX_TRACKED_AUTH_IPS {
            let ip = IpAddr::V4(Ipv4Addr::new(10, 0, (i / 250) as u8, (i % 250) as u8 + 1));
            for _ in 0..MAX_AUTH_FAILURES {
                full_blocked.record_failure(ip, t0);
            }
        }
        let extra = IpAddr::V4(Ipv4Addr::new(10, 99, 99, 99));
        assert!(full_blocked.record_failure(extra, t0));
        assert!(full_blocked.is_blocked(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), t0));
    }

    #[tokio::test]
    async fn staging_guard_blocks_case_variants_on_all_verbs_and_sweeps_orphans_at_start() {
        let dir = tempfile::tempdir().unwrap();
        let rw = dir.path().join("Writable");
        std::fs::create_dir_all(&rw).unwrap();
        let orphan = rw.join(".nectarlink-ftp-part-0123456789abcdef");
        let keep = rw.join("keep.txt");
        std::fs::write(&orphan, b"stale").unwrap();
        std::fs::write(&keep, b"good").unwrap();

        let server = FtpServer::start(
            test_config(vec![FtpFolder { name: "Writable".into(), path: rw.clone(), writable: true }], false),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        assert!(!orphan.exists(), "orphan staging file must be swept on start");
        assert!(keep.exists(), "user files must never be swept");

        let status = server.status();
        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));

        for cmd in [
            "MKD /Writable/.NECTARLINK",
            "STOR /Writable/.NeCtArLiNk-foo",
            "RETR /Writable/.NECTARLINK-ftp-part-0123456789abcdef",
            "DELE /Writable/.NECTARLINK-x",
            "STOR /Writable/CONIN$",
            "STOR /Writable/CONOUT$",
            "STOR /Writable/CLOCK$",
            "STOR /Writable/COM\u{00B9}",
            "STOR /Writable/LPT\u{00B2}.txt",
        ] {
            let reply = send_cmd(&mut ctrl, cmd).await;
            assert!(reply.starts_with("550 "), "expected 550 for `{cmd}`, got `{reply}`");
        }
        assert!(send_cmd(&mut ctrl, "RNFR /Writable/keep.txt").await.starts_with("350 "));
        assert!(send_cmd(&mut ctrl, "RNTO /Writable/.NECTARLINK-hidden").await.starts_with("550 "));

        server.stop();
    }

    #[tokio::test]
    async fn upload_caps_ready_before_150_rest_appe_and_blocked_data_dir() {
        let dir = tempfile::tempdir().unwrap();
        let rw = dir.path().join("Writable");
        let data_dir = rw.join("nectarlink_data");
        let many = rw.join("many");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::create_dir_all(&many).unwrap();
        std::fs::write(data_dir.join("identity.key"), b"private-key").unwrap();
        std::fs::write(rw.join("existing.txt"), b"hello").unwrap();
        for i in 0..=MAX_STAT_ENTRIES {
            std::fs::write(many.join(format!("f{i:04}.txt")), b"x").unwrap();
        }

        let mut cfg =
            test_config(vec![FtpFolder { name: "Writable".into(), path: rw.clone(), writable: true }], false);
        cfg.max_upload_bytes = 600;
        cfg.max_session_upload_bytes = 900;
        cfg.max_total_upload_bytes = 1200;
        cfg.blocked_paths = vec![data_dir.clone()];
        let server = FtpServer::start(cfg, Arc::new(|| {})).await.unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));

        // F11: without PASV/EPSV, commands must return 425 immediately (never 150 first).
        assert!(send_cmd(&mut ctrl, "LIST /Writable").await.starts_with("425 "));
        assert!(send_cmd(&mut ctrl, "RETR /Writable/existing.txt").await.starts_with("425 "));
        assert!(send_cmd(&mut ctrl, "STOR /Writable/a.bin").await.starts_with("425 "));
        assert!(send_cmd(&mut ctrl, "APPE /Writable/existing.txt").await.starts_with("425 "));

        // F14: REST > 0 + APPE must return 504.
        assert!(send_cmd(&mut ctrl, "REST 5").await.starts_with("350 "));
        assert!(send_cmd(&mut ctrl, "APPE /Writable/existing.txt").await.starts_with("504 "));

        // F11: STAT on a directory exceeding MAX_STAT_ENTRIES returns 550.
        assert!(send_cmd(&mut ctrl, "STAT /Writable/many").await.starts_with("550 "));

        // F13: blocked_paths (NectarLink data_dir) is inaccessible and hidden.
        assert!(send_cmd(&mut ctrl, "CWD /Writable/nectarlink_data").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "RETR /Writable/nectarlink_data/identity.key").await.starts_with("550 "));
        assert!(send_cmd(&mut ctrl, "STOR /Writable/nectarlink_data/pwn.txt").await.starts_with("550 "));

        // F11: per-session upload cap (900 bytes): 500 succeeds, second 500 fails with 552.
        let epsv = send_cmd(&mut ctrl, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl.get_mut().write_all(b"STOR /Writable/p1.bin\r\n").await.unwrap();
        ctrl.get_mut().flush().await.unwrap();
        assert!(read_reply(&mut ctrl).await.starts_with("150 "));
        let mut data = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        data.write_all(&[b'a'; 500]).await.unwrap();
        data.shutdown().await.unwrap();
        drop(data);
        assert!(read_reply(&mut ctrl).await.starts_with("226 "));

        let epsv = send_cmd(&mut ctrl, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl.get_mut().write_all(b"STOR /Writable/p2.bin\r\n").await.unwrap();
        ctrl.get_mut().flush().await.unwrap();
        assert!(read_reply(&mut ctrl).await.starts_with("150 "));
        let mut data = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        let _ = data.write_all(&[b'b'; 500]).await;
        let _ = data.shutdown().await;
        drop(data);
        assert!(read_reply(&mut ctrl).await.starts_with("552 "));
        assert!(!rw.join("p2.bin").exists());

        // Second session hits server-wide max_total_upload_bytes (1200): 500 ok (total 1000), 300 fails (552).
        let tcp2 = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl2 = BufReader::new(tcp2);
        assert!(read_reply(&mut ctrl2).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl2, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl2, &format!("PASS {}", status.password)).await.starts_with("230 "));

        let epsv = send_cmd(&mut ctrl2, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl2.get_mut().write_all(b"STOR /Writable/p3.bin\r\n").await.unwrap();
        ctrl2.get_mut().flush().await.unwrap();
        assert!(read_reply(&mut ctrl2).await.starts_with("150 "));
        let mut data = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        data.write_all(&[b'c'; 500]).await.unwrap();
        data.shutdown().await.unwrap();
        drop(data);
        assert!(read_reply(&mut ctrl2).await.starts_with("226 "));

        let epsv = send_cmd(&mut ctrl2, "EPSV").await;
        let data_port = parse_epsv_port(&epsv);
        ctrl2.get_mut().write_all(b"STOR /Writable/p4.bin\r\n").await.unwrap();
        ctrl2.get_mut().flush().await.unwrap();
        assert!(read_reply(&mut ctrl2).await.starts_with("150 "));
        let mut data = TcpStream::connect((Ipv4Addr::LOCALHOST, data_port)).await.unwrap();
        let _ = data.write_all(&[b'd'; 300]).await;
        let _ = data.shutdown().await;
        drop(data);
        assert!(read_reply(&mut ctrl2).await.starts_with("552 "));
        assert!(!rw.join("p4.bin").exists());

        server.stop();
    }

    #[tokio::test]
    async fn non_ascii_names_straddling_byte_boundaries_never_panic_and_blocked_dirs_fail_closed() {
        // N1: real-world CJK/Cyrillic names and names straddling byte 11 and byte 21.
        let straddle_11 = "0123456789我"; // 10 + 3 = 13 bytes; '我' spans bytes 10..13
        let straddle_21_len37 = "01234567890123456789我0123456789abcd"; // 20 + 3 + 14 = 37 bytes; '我' spans 20..23
        assert_eq!(straddle_21_len37.len(), 37);
        for name in ["我的文档", "Документы", "写真フォルダ", straddle_11, straddle_21_len37]
        {
            assert!(!is_reserved_internal_name(name));
            assert!(!is_ftp_staging_file(name));
            assert!(is_safe_segment(name));
        }

        let dir = tempfile::tempdir().unwrap();
        let share = dir.path().join("我的文档");
        let sub = share.join("Документы");
        let jp = share.join("写真フォルダ");
        let blocked = share.join("nectarlink_data");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(&jp).unwrap();
        std::fs::create_dir_all(&blocked).unwrap();
        std::fs::write(share.join(straddle_21_len37), b"utf8-file").unwrap();
        std::fs::write(blocked.join("identity.key"), b"secret").unwrap();

        let sanitized = sanitize_folders(vec![FtpFolder {
            name: "我的文档".into(),
            path: share.clone(),
            writable: true,
        }]);
        assert_eq!(sanitized[0].name, "我的文档");

        // Starting with non-ASCII folders/files must succeed and preserve blocked_dirs.
        let mut cfg = test_config(sanitized, false);
        cfg.blocked_paths = vec![blocked.clone()];
        let server = FtpServer::start(cfg, Arc::new(|| {})).await.unwrap();
        let status = server.status();
        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));
        assert!(send_cmd(&mut ctrl, "CWD /我的文档/Документы").await.starts_with("250 "));
        assert!(send_cmd(&mut ctrl, "CWD /我的文档/写真フォルダ").await.starts_with("250 "));
        assert!(send_cmd(&mut ctrl, "RETR /我的文档/nectarlink_data/identity.key").await.starts_with("550 "));
        server.stop();

        // N1: blocked_paths initialization must fail closed if a configured path cannot be canonicalized.
        let mut bad_cfg =
            test_config(vec![FtpFolder { name: "我的文档".into(), path: share, writable: true }], false);
        bad_cfg.blocked_paths = vec![dir.path().join("does-not-exist-blocked")];
        assert!(matches!(FtpServer::start(bad_cfg, Arc::new(|| {})).await, Err(FtpStartError::Io(_))));
    }

    #[tokio::test]
    async fn ancestor_of_blocked_dir_refuses_rnfr_rnto_rmd_and_dele() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("Home");
        let sub = parent.join("sub");
        let nested = sub.join("nested");
        let blocked = nested.join("nectarlink_data");
        let other = parent.join("other");
        std::fs::create_dir_all(&blocked).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(blocked.join("identity.key"), b"secret-key").unwrap();
        std::fs::write(other.join("ok.txt"), b"fine").unwrap();

        let mut cfg =
            test_config(vec![FtpFolder { name: "Home".into(), path: parent.clone(), writable: true }], false);
        cfg.blocked_paths = vec![blocked.clone()];
        let server = FtpServer::start(cfg, Arc::new(|| {})).await.unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));

        // N2: RNFR, RMD, DELE on any ancestor of `blocked_dirs` or inside it must fail with 550.
        for cmd in [
            "RNFR /Home/sub",
            "RNFR /Home/sub/nested",
            "RNFR /Home/sub/nested/nectarlink_data",
            "RMD /Home/sub",
            "RMD /Home/sub/nested",
            "RMD /Home/sub/nested/nectarlink_data",
            "DELE /Home/sub/nested/nectarlink_data/identity.key",
        ] {
            let reply = send_cmd(&mut ctrl, cmd).await;
            assert!(reply.starts_with("550 "), "expected 550 for `{cmd}`, got `{reply}`");
        }

        // Direct filesystem helper also refuses renaming an ancestor of blocked_dirs.
        let folders = vec![FtpFolder { name: "Home".into(), path: parent.clone(), writable: true }];
        let canon_blocked = vec![std::fs::canonicalize(&blocked).unwrap()];
        assert_eq!(rename_entry(&folders, "/Home/sub", "/Home/sub2", &canon_blocked), Err(FsError::Denied));
        assert_eq!(remove_dir(&folders, "/Home/sub", &canon_blocked), Err(FsError::Denied));

        // Unrelated sibling directories can still be renamed normally.
        assert!(send_cmd(&mut ctrl, "RNFR /Home/other").await.starts_with("350 "));
        assert!(send_cmd(&mut ctrl, "RNTO /Home/other2").await.starts_with("250 "));
        assert!(parent.join("other2").join("ok.txt").exists());
        assert!(blocked.join("identity.key").exists());

        server.stop();
    }

    #[test]
    fn tls_store_uses_private_atomic_framing_and_regenerates_on_expiry_or_san_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ftp-tls.enc");
        let store =
            FtpTlsStore { path: path.clone(), protector: Arc::new(crate::identity::PlainKeyProtector) };

        let ip1 = Ipv4Addr::new(192, 168, 1, 10);
        let ip2 = Ipv4Addr::new(10, 0, 0, 20);
        let tls1 = load_or_create_tls(Some(&store), &[ip1]).unwrap();
        let raw = std::fs::read(&path).unwrap();
        assert!(raw.starts_with(FTP_TLS_MAGIC), "ftp-tls.enc must carry NLF1 framing");
        assert_eq!(raw[FTP_TLS_MAGIC.len()], 0);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "ftp-tls.enc must be 0600 on Unix");
        }

        // Same LAN IP reuses the persisted cert.
        let tls_reused = load_or_create_tls(Some(&store), &[ip1]).unwrap();
        assert_eq!(tls_reused.fingerprint, tls1.fingerprint);

        // New LAN IP not covered by SANs triggers regeneration.
        assert!(load_stored_tls(&store, &[ip2]).is_none());
        let tls_new_ip = load_or_create_tls(Some(&store), &[ip2]).unwrap();
        assert_ne!(tls_new_ip.fingerprint, tls1.fingerprint);

        // Expired persisted cert triggers regeneration.
        let mut mat = generate_self_signed_cert_material("NectarLink FTP", &[ip2]).unwrap();
        mat.not_after_unix = 1_600_000_000; // expired in 2020
        save_tls_material(&store, &mat);
        assert!(load_stored_tls(&store, &[ip2]).is_none());
        let tls_renewed = load_or_create_tls(Some(&store), &[ip2]).unwrap();
        assert_ne!(tls_renewed.fingerprint, mat.fingerprint);
    }

    #[cfg(unix)]
    #[allow(unsafe_code)]
    #[tokio::test]
    async fn unix_appe_on_fifo_rejects_immediately_without_hanging() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let rw = dir.path().join("Writable");
        std::fs::create_dir_all(&rw).unwrap();
        let fifo = rw.join("named.pipe");
        let c_fifo = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
        // SAFETY: `c_fifo` is NUL-terminated.
        let rc = unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) };
        assert_eq!(rc, 0, "mkfifo failed");

        // Direct open_append_file must return immediately (O_NONBLOCK -> ENXIO -> Denied).
        let canon_root = std::fs::canonicalize(&rw).unwrap();
        assert!(matches!(unix_fs::open_append_file(&canon_root, "", "named.pipe"), Err(FsError::Denied)));

        let server = FtpServer::start(
            test_config(vec![FtpFolder { name: "Writable".into(), path: rw, writable: true }], false),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        let status = server.status();
        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));
        let reply =
            tokio::time::timeout(Duration::from_secs(2), send_cmd(&mut ctrl, "APPE /Writable/named.pipe"))
                .await
                .expect("APPE on FIFO must not hang");
        assert!(reply.starts_with("550 "), "APPE on FIFO must return 550, got `{reply}`");
        server.stop();
    }

    #[tokio::test]
    async fn auth_after_login_returns_503_and_keeps_session_authenticated() {
        let dir = tempfile::tempdir().unwrap();
        let ro = dir.path().join("Docs");
        std::fs::create_dir_all(&ro).unwrap();

        let server = FtpServer::start(
            test_config(vec![FtpFolder { name: "Docs".into(), path: ro, writable: false }], false),
            Arc::new(|| {}),
        )
        .await
        .unwrap();
        let status = server.status();

        let tcp = TcpStream::connect((Ipv4Addr::LOCALHOST, status.port)).await.unwrap();
        let mut ctrl = BufReader::new(tcp);
        assert!(read_reply(&mut ctrl).await.starts_with("220 "));
        assert!(send_cmd(&mut ctrl, &format!("USER {}", status.username)).await.starts_with("331 "));
        assert!(send_cmd(&mut ctrl, &format!("PASS {}", status.password)).await.starts_with("230 "));
        assert_eq!(server.status().active_connections, 1);

        // N9: AUTH after login must fail with 503 without dropping authentication state.
        assert!(send_cmd(&mut ctrl, "AUTH TLS").await.starts_with("503 "));
        assert!(send_cmd(&mut ctrl, "NOOP").await.starts_with("200 "));
        assert_eq!(server.status().active_connections, 1);

        server.stop();
    }
}
