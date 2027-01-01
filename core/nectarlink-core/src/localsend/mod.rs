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
    collections::{HashMap, HashSet, VecDeque},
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
        Direction, FileSource, OutgoingFile, Transfer, TransferFailure, TransferState, at_free_name,
        outgoing_target_path, safe_file_name, storable_name, transfer_timeline_title,
    },
};

/// Default TCP and UDP port used by the LocalSend protocol.
pub const LOCALSEND_DEFAULT_PORT: u16 = 53317;

/// Default IPv4 multicast group used by the LocalSend protocol.
pub const LOCALSEND_MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);

/// LocalSend protocol version implemented by this module.
pub const LOCALSEND_PROTOCOL_VERSION: &str = "2.1";

pub(crate) const STATE_FILE: &str = "localsend.enc";
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
const IO_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the end of a chunked body may take once all of its data is here.
const BODY_END_WAIT: Duration = Duration::from_secs(1);
const PROGRESS_EVERY: Duration = Duration::from_millis(150);
const UPLOAD_CHUNK: usize = 64 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_JSON_BODY_BYTES: usize = 4 * 1024 * 1024;
/// An accepted upload session with no upload for this long is dropped.
const SESSION_IDLE: Duration = Duration::from_secs(30 * 60);
/// The same once a file of it failed: the sender most likely left.
const FAILED_SESSION_IDLE: Duration = Duration::from_secs(60);
/// How long an answer to "it doesn't encrypt what you send" holds, while files are picked.
const UNENCRYPTED_OK_FOR: Duration = Duration::from_secs(10 * 60);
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
/// A listed peer not heard from for this long is asked for its info: it stays
/// if it answers and drops off the list if it doesn't. Time alone never drops
/// one, so a peer that is quiet but still reachable stays listed.
const PEER_STALE: Duration = Duration::from_secs(60);
/// The longest a listed peer gets to answer that check. A LocalSend server
/// answers in well under a second; one that takes the connection and says
/// nothing (a port left open by an app that is gone) would otherwise hold the
/// check for the 6 s TLS timeout plus the 30 s read timeout of the HTTP try.
const PEER_CHECK_TIMEOUT: Duration = Duration::from_secs(10);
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

mod client;
mod dto;
mod http;
mod server;
mod state;
mod tls;

pub(crate) use client::*;
use dto::*;
use http::*;
use server::*;
pub(crate) use state::*;
pub(crate) use tls::*;

#[cfg(test)]
mod tests;
