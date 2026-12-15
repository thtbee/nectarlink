// SPDX-License-Identifier: MPL-2.0
//! USB cable transport and USB auto-pairing via ADB port forwarding.
//!
//! When a phone is plugged into a PC over USB with USB debugging enabled:
//! 1. The phone listens on loopback TCP `127.0.0.1:53319` ([`DEFAULT_USB_PORT`]),
//!    or the next free port of [`USB_PORT_COUNT`] when another Android profile
//!    with NectarLink (a work profile, a cloned app) already has it: all
//!    profiles share the phone's loopback.
//! 2. The PC's ADB watcher forwards a local ephemeral TCP port to each of those
//!    phone ports (`adb forward tcp:0 tcp:53319`, ...) and opens a TCP
//!    connection to each one that answers.
//! 3. Both sides exchange a [`UsbHello`] header (`NLQU` magic + length-prefixed
//!    JSON) to learn each other's [`DeviceId`] and display name before any QUIC
//!    packets flow.
//! 4. Each side binds a loopback UDP socket (`127.0.0.1:0`) and bridges UDP
//!    datagrams over the length-prefixed TCP stream to its local iroh QUIC
//!    endpoint, so QUIC sessions (control stream, file transfers, screen
//!    mirroring, audio, camera, clipboard) run unmodified over the USB cable
//!    even when Wi-Fi is off.
//! 5. If the two devices are not paired yet, the PC automatically initiates the
//!    nearby 6-digit SAS code ceremony over the USB tunnel; the phone accepts
//!    the ceremony without requiring manual host mode only on a tunnel adb
//!    opened, and both users must confirm the 6-digit code before any trust
//!    is stored.
//!
//! Any app on the phone can reach the tunnel's loopback port, so the phone can't
//! tell adb from another app by the connection alone. Before it opens a tunnel to
//! a phone it isn't paired with, the PC asks the phone's app through adb (`content
//! query`, see [`probe_command`]) to keep a one-time nonce for this PC, and puts the
//! nonce in its hello. The app's provider answers only the shell (or root), by the
//! caller's UID, which no permission an app can be granted changes; its answer names
//! the phone, so the PC knows which listener is the phone. The phone takes pairing
//! without pairing mode only on a tunnel whose hello carried a nonce it keeps for
//! the PC that hello names ([`UsbNonces`]), and that PC's QUIC identity must match.
//! An app older than the probe takes the nonce from the wake broadcast instead.

use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_protocol::DeviceId;
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
};
use tokio_util::sync::CancellationToken;

use crate::{Error, Result, node::Shared};

/// Default loopback TCP port the Android app listens on for the USB tunnel.
pub const DEFAULT_USB_PORT: u16 = 53319;
/// Loopback ports, from [`DEFAULT_USB_PORT`] on, that a phone may listen on: one per
/// Android profile running NectarLink, since profiles share the phone's loopback.
pub const USB_PORT_COUNT: u16 = 4;

pub use nectarlink_adb::DEFAULT_ADB_ADDR;

const MAGIC: &[u8; 4] = b"NLQU";
const MAX_HELLO_BYTES: usize = 4096;
pub(crate) const HELLO_TIMEOUT: Duration = Duration::from_secs(3);
const ADB_RETRY_DELAY: Duration = Duration::from_secs(2);
/// The longest wait between looks for an adb server while none answers.
/// Starting one pokes the watch at once, so this only bounds how soon one
/// another app starts is found (#1283).
const ADB_RETRY_MAX_DELAY: Duration = Duration::from_secs(16);
/// How often, at most, the adb server is started while adb can't be reached.
const ADB_START_EVERY: Duration = Duration::from_secs(60);
/// How often, at most, a profile port nothing answered on is tried again.
const SPARE_PORT_MAX_DELAY: Duration = Duration::from_secs(30);
/// How long a tunnel may send frames without getting any back before it is
/// treated as dead. A tunnel whose far end stopped answering (a frozen app,
/// a wedged adb) never closes by itself, so without this the worker would sit
/// in it and never open a new one until the cable is replugged.
const TUNNEL_SILENCE_LIMIT: Duration = Duration::from_secs(60);
/// How much a tunnel gathers per write, and reads ahead, between UDP and TCP.
const RELAY_BATCH_BYTES: usize = 256 * 1024;
/// Room for one framed datagram: its 2-byte length and up to 65,535 bytes.
const FRAME_ROOM: usize = 2 + u16::MAX as usize;
const _: () = assert!(RELAY_BATCH_BYTES >= FRAME_ROOM);

/// The phone app's id, and the pieces of it the PC starts through adb. Both
/// ask for `android.permission.DUMP`, so ordinary apps can't start them, but a
/// user can grant DUMP to an app: nothing that decides pairing relies on it.
const PHONE_PACKAGE: &str = "app.nectarlink";
const WAKE_ACTION: &str = "app.nectarlink.action.USB_WAKE";
const WAKE_FOREGROUND_EXTRA: &str = "app.nectarlink.extra.FOREGROUND_START";
const WAKE_RECEIVER: &str = "app.nectarlink.android.service.UsbWakeReceiver";
const WAKE_SERVICE: &str = "app.nectarlink.android.service.ConnectionService";
/// How often, at most, a phone nobody answers on is woken.
const WAKE_EVERY: Duration = Duration::from_secs(15);
/// How long to leave a phone alone after waking it failed (the app isn't installed, say),
/// or after [`WAKES_BEFORE_SLOWING`] wakes that nothing answered.
const WAKE_AFTER_ERROR: Duration = Duration::from_secs(300);
/// Wakes that go through without the app answering before they slow down.
const WAKES_BEFORE_SLOWING: u32 = 4;

/// What the PC asks of a phone's app through adb.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wake {
    /// Start the app's process and its core, so the tunnel's port answers. Runs even
    /// when Android won't let the app start a foreground service.
    Process,
    /// Start the connection service in the foreground, which shows the app is connected.
    Service,
}

impl Wake {
    fn command(self) -> String {
        match self {
            // `-f 32`: also reaches an app that was force-stopped.
            Wake::Process => {
                format!("am broadcast -n {PHONE_PACKAGE}/{WAKE_RECEIVER} -a {WAKE_ACTION} -f 32")
            }
            Wake::Service => {
                format!(
                    "am start-foreground-service -n {PHONE_PACKAGE}/{WAKE_SERVICE} -a {WAKE_ACTION} --ez {WAKE_FOREGROUND_EXTRA} true"
                )
            }
        }
    }
}

/// How a phone's adb serial appears in the log: never the serial itself, which
/// is the phone's network address for wireless debugging and a device
/// identifier on a cable. A short hash still tells one phone's lines apart.
fn shown_serial(serial: &str) -> String {
    if serial.contains(':') {
        return "wireless".to_owned();
    }
    format!("usb-{}", &blake3::hash(serial.as_bytes()).to_hex()[..6])
}

/// The wake broadcast, carrying a nonce the PC's next hello repeats, for a phone app
/// older than the probe ([`probe_command`]). Apps since ignore the extra, since an
/// app the user granted DUMP can send it too.
fn nonce_command(nonce: &str) -> String {
    format!("{} --es {NONCE_EXTRA} {nonce}", Wake::Process.command())
}

/// The wake broadcast's extra holding the nonce.
const NONCE_EXTRA: &str = "nonce";
/// Random bytes in a nonce; it travels as twice as many lowercase hex digits.
const NONCE_BYTES: usize = 16;
/// How long a phone keeps a nonce it was given: a PC sends it right before the hello.
const NONCE_TTL: Duration = Duration::from_secs(120);
/// Nonces a phone keeps at most; the oldest goes first.
const MAX_NONCES: usize = 4;

/// A fresh nonce for one tunnel, as lowercase hex.
fn new_nonce() -> String {
    let bytes: [u8; NONCE_BYTES] = rand::random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn parse_nonce(nonce: &str) -> Option<[u8; NONCE_BYTES]> {
    let digits = nonce.as_bytes();
    if digits.len() != NONCE_BYTES * 2 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut out = [0u8; NONCE_BYTES];
    let nibble = |digit: u8| char::from(digit).to_digit(16).map(|v| v as u8);
    for (byte, [high, low]) in out.iter_mut().zip(digits.as_chunks::<2>().0) {
        *byte = (nibble(*high)? << 4) | nibble(*low)?;
    }
    Some(out)
}

/// The nonces this phone was given through adb, each for one PC and good for one
/// tunnel within [`NONCE_TTL`].
#[derive(Default)]
pub(crate) struct UsbNonces {
    given: Mutex<Vec<([u8; NONCE_BYTES], DeviceId, Instant)>>,
}

impl UsbNonces {
    /// Keeps `nonce` for `pc`, if it is one. Returns whether it was.
    pub(crate) fn allow(&self, pc: DeviceId, nonce: &str, now: Instant) -> bool {
        let Some(nonce) = parse_nonce(nonce) else { return false };
        let mut given = self.given.lock().unwrap_or_else(|e| e.into_inner());
        // Asked again (once per Android user the PC tries): still one tunnel's worth.
        given.retain(|(kept, kept_pc, at)| {
            now.saturating_duration_since(*at) < NONCE_TTL && !(*kept == nonce && *kept_pc == pc)
        });
        if given.len() >= MAX_NONCES {
            given.remove(0);
        }
        given.push((nonce, pc, now));
        true
    }

    /// Whether `nonce` is one this phone was given for `pc` and hasn't used yet. A
    /// match is used up. Another PC's nonce is no use to whoever learned it: the
    /// hello's PC must then prove it holds that PC's key.
    pub(crate) fn take(&self, pc: &DeviceId, nonce: &str, now: Instant) -> bool {
        let Some(nonce) = parse_nonce(nonce) else { return false };
        let mut given = self.given.lock().unwrap_or_else(|e| e.into_inner());
        given.retain(|(_, _, at)| now.saturating_duration_since(*at) < NONCE_TTL);
        // Compared without stopping early, so timing says nothing about how much matched.
        let mut found = None;
        for (i, (kept, kept_pc, _)) in given.iter().enumerate() {
            let diff = kept.iter().zip(&nonce).fold(0u8, |acc, (a, b)| acc | (a ^ b));
            if diff == 0 && kept_pc == pc {
                found = Some(i);
            }
        }
        found.map(|i| given.remove(i)).is_some()
    }
}

/// The phone app's provider that answers [`probe_command`] (`${applicationId}.adbprobe`).
const PROBE_AUTHORITY: &str = "app.nectarlink.adbprobe";
/// The provider's column holding the phone's device ID.
const PROBE_COLUMN: &str = "phone";
/// Enough of `content query`'s output for an answer; an error's stack trace is cut short.
const PROBE_OUTPUT_LIMIT: usize = 1024;
/// Android users probed at most, beyond the default one (work profiles, cloned apps).
const MAX_PROBED_USERS: usize = 8;
/// How long one probe's adb command may take: a phone that is slow to answer is refused.
const PROBE_COMMAND_LIMIT: Duration = Duration::from_secs(5);
/// How long all of one tunnel's probes may take together.
const PROBE_LIMIT: Duration = Duration::from_secs(20);
/// After adb refused a listener, the first wait before asking again; it doubles each time
/// up to [`REFUSED_MAX_DELAY`], so a listener that keeps answering as someone new can't
/// keep this PC asking.
const REFUSED_RETRY_DELAY: Duration = Duration::from_secs(2);
const REFUSED_MAX_DELAY: Duration = Duration::from_secs(60);
/// Probes in a row that got no answer at all (adb slow or failing, the app busy) before
/// the listener is refused for as long as its tunnel runs.
const MAX_UNANSWERED_PROBES: u32 = 3;
/// The first Android `versionCode` with the probe's provider: 0.1.7, its nightlies and
/// canaries (build.gradle.kts: 1.2.3 is 10203999, its nightly N 10203000 + N). An app from
/// this one on that adb shows without the provider is not taken for an older one.
const PROBE_SINCE_VERSION_CODE: u64 = 107_000;

/// Asks adb which package owns [`PROBE_AUTHORITY`]: it lists the authority under the
/// phone's app only when that app declares it, and the app's `versionCode` shows that
/// the package was found at all.
fn owner_command() -> String {
    format!("dumpsys package {PHONE_PACKAGE} | grep -A1 -F -e '[{PROBE_AUTHORITY}]:' -e 'versionCode='")
}

/// Who answers [`probe_command`] on this phone, from [`owner_command`]'s output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProbeOwner {
    /// The phone's app declares the provider: only its answer counts.
    App,
    /// The phone's app is there but is older than the provider. Another app may have
    /// taken the authority, so it isn't asked.
    OlderApp,
    /// No phone app, adb didn't say, or it said something this doesn't read: nothing is
    /// vouched for.
    Unknown,
}

/// Reads [`owner_command`]'s output: `[<authority>]:` with `Provider{.. <package>/..}` on
/// the next line, and `versionCode=<n>` for the package. An older app only on positive
/// evidence: its version is below [`PROBE_SINCE_VERSION_CODE`] and the authority isn't
/// mentioned at all, so output in a form this doesn't expect never reads as one.
fn probe_owner(output: &str) -> ProbeOwner {
    let header = format!("[{PROBE_AUTHORITY}]:");
    let provider = format!(" {PHONE_PACKAGE}/");
    let mut lines = output.lines();
    while let Some(line) = lines.next() {
        if line.trim() == header
            && lines
                .next()
                .is_some_and(|next| next.trim_start().starts_with("Provider{") && next.contains(&provider))
        {
            return ProbeOwner::App;
        }
    }
    if output.contains(PROBE_AUTHORITY) {
        return ProbeOwner::Unknown;
    }
    // Every `versionCode=` line must read, and all be older (an updated system app has two).
    let mut versions =
        output.lines().filter_map(|line| line.trim_start().strip_prefix("versionCode=")).peekable();
    if versions.peek().is_none() {
        return ProbeOwner::Unknown;
    }
    let older = versions.all(|rest| {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse::<u64>().is_ok_and(|code| code < PROBE_SINCE_VERSION_CODE)
    });
    if older { ProbeOwner::OlderApp } else { ProbeOwner::Unknown }
}

/// Asks the phone's app, through adb, to keep `nonce` for `pc` and say which device it
/// is. Only the shell or root gets an answer (the provider checks the caller's UID).
/// `user` picks an Android user (a work profile); `None` is `content`'s default.
fn probe_command(user: Option<u32>, pc: &DeviceId, nonce: &str) -> String {
    let user = user.map(|user| format!("--user {user} ")).unwrap_or_default();
    format!("content query {user}--uri content://{PROBE_AUTHORITY}/usb/{pc}/{nonce}")
}

/// The device a probe's answer names: `content query` prints `Row: 0 phone=<id>`. Anything
/// else is no answer: `No result found.`, an error (`Could not find provider`, which the
/// app's own provider also gets while the phone is locked after a restart), or nothing.
fn probe_answer(output: &str) -> Option<DeviceId> {
    let key = format!("{PROBE_COLUMN}=");
    let at = output.find(&key)?;
    let id: String = output[at + key.len()..].chars().take_while(char::is_ascii_alphanumeric).collect();
    id.parse().ok()
}

/// The Android user ids in `pm list users` (`UserInfo{10:Work:1030} running`).
fn parse_users(output: &str) -> Vec<u32> {
    let mut users = Vec::new();
    for rest in output.split("UserInfo{").skip(1) {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(user) = digits.parse()
            && rest[digits.len()..].starts_with(':')
            && !users.contains(&user)
        {
            users.push(user);
        }
    }
    users
}

/// What adb said about the listener that answered a tunnel's hello as `phone`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TunnelProof {
    /// The phone's app keeps the nonce for this PC and is `phone`.
    Vouched,
    /// The phone's app answered as another device: something else answered the hello.
    Refused,
    /// No app answered as any device: the phone is locked, adb failed or was too slow,
    /// or it said something this doesn't read. Worth asking again a few times.
    NoAnswer,
    /// The phone's app is older than the probe: it takes the wake broadcast's nonce.
    Unsupported,
}

/// Probes the phone through `shell` (one adb shell command, its output or `None`): who
/// owns the provider, then the default user, then each other user, until one is `phone`.
/// Only a phone whose app adb shows without the provider, at a version from before it,
/// counts as an older app; nothing else vouches for a listener.
async fn prove_tunnel<F, Fut>(mut shell: F, pc: &DeviceId, nonce: &str, phone: &DeviceId) -> TunnelProof
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = Option<String>>,
{
    match probe_owner(&shell(owner_command()).await.unwrap_or_default()) {
        ProbeOwner::App => {}
        ProbeOwner::OlderApp => return TunnelProof::Unsupported,
        ProbeOwner::Unknown => return TunnelProof::NoAnswer,
    }
    let mut named_another = false;
    let mut users: Vec<Option<u32>> = vec![None];
    let mut listed = false;
    while let Some(user) = users.pop() {
        let output = shell(probe_command(user, pc, nonce)).await.unwrap_or_default();
        match probe_answer(&output) {
            Some(id) if id == *phone => return TunnelProof::Vouched,
            Some(_) => named_another = true,
            None => {}
        }
        if !listed {
            listed = true;
            let output = shell("pm list users".to_owned()).await.unwrap_or_default();
            users = parse_users(&output).into_iter().take(MAX_PROBED_USERS).rev().map(Some).collect();
        }
    }
    if named_another { TunnelProof::Refused } else { TunnelProof::NoAnswer }
}

/// Gives the phone `nonce` through adb. Returns whether `am` says it went through.
async fn send_nonce(adb_addr: SocketAddr, serial: &str, nonce: &str) -> bool {
    match nectarlink_adb::shell_output(adb_addr, serial, &nonce_command(nonce), 1024).await {
        Ok(output) => {
            let ok = wake_went_through(&output);
            tracing::debug!(serial = %shown_serial(serial), ok, "gave a USB phone a tunnel nonce");
            ok
        }
        Err(e) => {
            tracing::debug!(serial = %shown_serial(serial), error = %e, "couldn't give a USB phone a tunnel nonce");
            false
        }
    }
}

/// Whether what `am` printed says it went through.
fn wake_went_through(output: &str) -> bool {
    !output.contains("Error") && !output.contains("Exception")
}

/// Wakes a phone no more often than [`WAKE_EVERY`], and rarely after a failure.
#[derive(Default)]
struct WakeGate {
    next: Option<Instant>,
    /// Wakes in a row that went through but nothing answered after. `am
    /// broadcast` reports success even with no such app on the phone, or one
    /// that ignores the wake (USB only off), so those slow down too.
    unanswered: u32,
}

impl WakeGate {
    fn due(&self, now: Instant) -> bool {
        self.next.is_none_or(|next| now >= next)
    }

    fn note(&mut self, now: Instant, went_through: bool) {
        if went_through {
            self.unanswered += 1;
        }
        let quick = went_through && self.unanswered < WAKES_BEFORE_SLOWING;
        self.next = Some(now + if quick { WAKE_EVERY } else { WAKE_AFTER_ERROR });
    }

    /// The phone answered: the next time nobody does, wake it at once.
    fn answered(&mut self) {
        *self = WakeGate::default();
    }
}

async fn wake_phone(adb_addr: SocketAddr, serial: &str, wake: Wake) -> bool {
    match nectarlink_adb::shell_output(adb_addr, serial, &wake.command(), 1024).await {
        Ok(output) => {
            let ok = wake_went_through(&output);
            tracing::debug!(serial = %shown_serial(serial), ?wake, ok, output = output.trim(), "woke a USB phone's app");
            ok
        }
        Err(e) => {
            tracing::debug!(serial = %shown_serial(serial), ?wake, error = %e, "couldn't wake a USB phone's app");
            false
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UsbHello {
    v: u8,
    id: String,
    name: String,
    /// The phone only connects through the cable: the PC starts its service
    /// while the cable is connected, and wakes it when it isn't running.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    usb_only: bool,
    /// From a PC: the nonce it just gave the phone through adb (see [`UsbNonces`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nonce: Option<String>,
}

/// What the other end's hello said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PeerHello {
    pub id: DeviceId,
    pub name: String,
    pub usb_only: bool,
    pub nonce: Option<String>,
}

pub(crate) async fn write_hello(
    stream: &mut TcpStream,
    id: &DeviceId,
    name: &str,
    usb_only: bool,
    nonce: Option<&str>,
) -> Result<()> {
    let hello = UsbHello {
        v: 1,
        id: id.to_string(),
        name: name.to_owned(),
        usb_only,
        nonce: nonce.map(str::to_owned),
    };
    let payload = serde_json::to_vec(&hello).map_err(|e| Error::Internal(e.to_string()))?;
    if payload.is_empty() || payload.len() > MAX_HELLO_BYTES {
        return Err(Error::Protocol("invalid USB hello length".into()));
    }
    stream.write_all(MAGIC).await.map_err(|e| Error::Network(e.to_string()))?;
    stream
        .write_all(&(payload.len() as u16).to_be_bytes())
        .await
        .map_err(|e| Error::Network(e.to_string()))?;
    stream.write_all(&payload).await.map_err(|e| Error::Network(e.to_string()))?;
    stream.flush().await.map_err(|e| Error::Network(e.to_string()))?;
    Ok(())
}

pub(crate) async fn read_hello(stream: &mut TcpStream) -> Result<PeerHello> {
    let mut magic = [0u8; 4];
    stream.read_exact(&mut magic).await.map_err(|e| Error::Network(e.to_string()))?;
    if &magic != MAGIC {
        return Err(Error::Protocol("invalid USB tunnel magic".into()));
    }
    let mut len_buf = [0u8; 2];
    stream.read_exact(&mut len_buf).await.map_err(|e| Error::Network(e.to_string()))?;
    let len = u16::from_be_bytes(len_buf) as usize;
    if !(1..=MAX_HELLO_BYTES).contains(&len) {
        return Err(Error::Protocol(format!("invalid USB hello size {len}")));
    }
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload).await.map_err(|e| Error::Network(e.to_string()))?;
    parse_hello(&payload)
}

fn parse_hello(payload: &[u8]) -> Result<PeerHello> {
    let hello: UsbHello =
        serde_json::from_slice(payload).map_err(|e| Error::Protocol(format!("invalid USB hello: {e}")))?;
    let id: DeviceId =
        hello.id.parse().map_err(|_| Error::Protocol("invalid DeviceId in USB hello".into()))?;
    let name: String = hello.name.trim().chars().take(64).collect();
    Ok(PeerHello { id, name, usb_only: hello.usb_only, nonce: hello.nonce })
}

/// PC: sends this end's hello (with `nonce`, if the phone was just given one) and
/// reads the phone's.
pub(crate) async fn exchange_hello(
    stream: &mut TcpStream,
    local_id: &DeviceId,
    local_name: &str,
    nonce: Option<&str>,
) -> Result<PeerHello> {
    tokio::time::timeout(HELLO_TIMEOUT, async {
        write_hello(stream, local_id, local_name, false, nonce).await?;
        read_hello(stream).await
    })
    .await
    .map_err(|_| Error::Timeout)?
}

/// Binds the phone's USB tunnel listener: `preferred_port`, or the next free one of
/// [`USB_PORT_COUNT`] (another Android profile with NectarLink holds it; profiles share
/// the loopback). A port outside that range would never be reached by the PC, so there
/// is no listener then. `0` binds any free port (tests).
fn bind_phone_listener(preferred_port: u16) -> Option<std::net::TcpListener> {
    if preferred_port == 0 {
        return std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok();
    }
    let listener = (0..USB_PORT_COUNT).find_map(|offset| {
        let port = preferred_port.checked_add(offset)?;
        std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok()
    });
    if listener.is_none() {
        tracing::warn!(port = preferred_port, "no free USB tunnel port; USB connections are off");
    }
    listener
}

/// Maximum concurrent accepted connections on the phone loopback listener.
const MAX_PHONE_LISTENER_CONNECTIONS: usize = 16;

/// Starts the phone-side loopback TCP listener (`127.0.0.1:<preferred_port>`,
/// falling back to an ephemeral port if busy). Returns the bound TCP port.
pub(crate) fn start_phone_listener(shared: &Arc<Shared>, preferred_port: u16) -> Option<u16> {
    let std_listener = bind_phone_listener(preferred_port)?;
    std_listener.set_nonblocking(true).ok()?;
    let port = std_listener.local_addr().ok()?.port();
    let listener = TcpListener::from_std(std_listener).ok()?;
    shared.usb_listener_port.store(port, Ordering::Relaxed);

    let weak = Arc::downgrade(shared);
    let cancel = shared.cancel.clone();
    let permits = Arc::new(tokio::sync::Semaphore::new(MAX_PHONE_LISTENER_CONNECTIONS));
    tokio::spawn(async move {
        loop {
            let accepted = tokio::select! {
                _ = cancel.cancelled() => return,
                res = listener.accept() => res,
            };
            let (mut stream, peer_addr) = match accepted {
                Ok(pair) => pair,
                Err(e) => {
                    tracing::debug!(error = %e, "USB listener accept failed");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            if !peer_addr.ip().to_canonical().is_loopback() {
                continue;
            }
            let Ok(permit) = Arc::clone(&permits).try_acquire_owned() else {
                tracing::debug!("USB listener at connection limit; dropping excess connection");
                drop(stream);
                continue;
            };
            let _ = stream.set_nodelay(true);
            let Some(node) = weak.upgrade() else { return };
            tokio::spawn(async move {
                let _permit = permit;
                let local_name = node.local.read().unwrap_or_else(|e| e.into_inner()).device.name.clone();
                let Ok(Ok(hello)) = tokio::time::timeout(HELLO_TIMEOUT, read_hello(&mut stream)).await else {
                    return;
                };
                let (pc_id, pc_name) = (hello.id, hello.name);
                if pc_id == node.id {
                    return;
                }
                // Opened by adb, which gave this phone the nonce first; anything else on the
                // phone could have opened it otherwise.
                let from_adb = hello
                    .nonce
                    .as_deref()
                    .is_some_and(|nonce| node.usb_nonces.take(&pc_id, nonce, Instant::now()));
                let Some(iroh_port) = node.bound_v4_port() else { return };
                let Ok(udp) = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await else { return };
                let Ok(bridge_addr) = udp.local_addr() else { return };
                let bridge_port = bridge_addr.port();

                let tunnel_cancel = node.cancel.child_token();
                node.register_usb_bridge_port(bridge_port, pc_id);
                node.on_usb_tunnel_accepted(pc_id, pc_name, bridge_addr, tunnel_cancel.clone(), from_adb);

                if !matches!(
                    tokio::time::timeout(
                        HELLO_TIMEOUT,
                        write_hello(&mut stream, &node.id, &local_name, node.usb_only(), None)
                    )
                    .await,
                    Ok(Ok(()))
                ) {
                    node.unregister_usb_bridge_port(bridge_port);
                    node.on_usb_tunnel_disconnected(pc_id, bridge_addr).await;
                    return;
                }

                let default_target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), iroh_port);
                relay_tcp_udp(stream, udp, default_target, tunnel_cancel).await;

                node.unregister_usb_bridge_port(bridge_port);
                node.on_usb_tunnel_disconnected(pc_id, bridge_addr).await;
            });
        }
    });
    Some(port)
}

/// Connects to a forwarded phone USB tunnel TCP address (`127.0.0.1:<port>`),
/// runs the `NLQU` handshake, spawns the UDP-over-TCP bridge, and triggers
/// session connection (if paired) or USB auto-pairing (if unpaired).
///
/// `nonce` is one the phone was just given through adb, so it may pair over this tunnel.
/// Without one, adb didn't vouch for the listener: this PC doesn't start pairing over the
/// tunnel, and the listener may not pair with it there without pairing mode either.
pub(crate) async fn connect_usb_tunnel(
    shared: &Arc<Shared>,
    forwarded_tcp: SocketAddr,
    nonce: Option<&str>,
) -> Result<DeviceId> {
    let mut stream = tokio::time::timeout(HELLO_TIMEOUT, TcpStream::connect(forwarded_tcp))
        .await
        .map_err(|_| Error::Timeout)?
        .map_err(|e| Error::Network(e.to_string()))?;
    let _ = stream.set_nodelay(true);

    let local_name = shared.local.read().unwrap_or_else(|e| e.into_inner()).device.name.clone();
    let PeerHello { id: phone_id, name: phone_name, .. } =
        exchange_hello(&mut stream, &shared.id, &local_name, nonce).await?;
    if phone_id == shared.id {
        return Err(Error::Protocol("cannot connect USB tunnel to self".into()));
    }
    let iroh_port =
        shared.bound_v4_port().ok_or_else(|| Error::Internal("no local IPv4 QUIC port".into()))?;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.map_err(|e| Error::Network(e.to_string()))?;
    let bridge_addr = udp.local_addr().map_err(|e| Error::Network(e.to_string()))?;
    let bridge_port = bridge_addr.port();

    let tunnel_cancel = shared.cancel.child_token();
    shared.register_usb_bridge_port(bridge_port, phone_id);

    let node = shared.clone();
    let relay_cancel = tunnel_cancel.clone();
    let default_target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), iroh_port);
    tokio::spawn(async move {
        relay_tcp_udp(stream, udp, default_target, relay_cancel).await;
        node.unregister_usb_bridge_port(bridge_port);
        node.on_usb_tunnel_disconnected(phone_id, bridge_addr).await;
    });

    let from_adb = nonce.is_some();
    shared.on_usb_tunnel_connected(
        phone_id,
        phone_name,
        bridge_addr,
        tunnel_cancel,
        from_adb,
        from_adb,
        None,
        None,
    );
    Ok(phone_id)
}

async fn wait_retry_or_poke(cancel: &CancellationToken, poke: &tokio::sync::Notify, delay: Duration) -> bool {
    tokio::select! {
        _ = cancel.cancelled() => false,
        _ = poke.notified() => true,
        _ = tokio::time::sleep(delay) => true,
    }
}

/// Starts the PC-side ADB watcher that tracks USB-connected Android devices,
/// sets up `adb forward tcp:0 tcp:53319` (and the other profile ports), and
/// maintains a USB tunnel to each NectarLink profile that answers.
pub(crate) fn start_adb_watcher(shared: &Arc<Shared>, adb_addr: SocketAddr) {
    let weak = Arc::downgrade(shared);
    let cancel = shared.cancel.clone();
    let poke = Arc::clone(&shared.usb_poke);
    tokio::spawn(async move {
        let mut active: HashMap<String, CancellationToken> = HashMap::new();
        let mut started_adb: Option<Instant> = None;
        // Half the first wait, so the first look without a server waits ADB_RETRY_DELAY.
        let mut retry = ADB_RETRY_DELAY / 2;
        let mut said_no_server = false;
        loop {
            if cancel.is_cancelled() {
                break;
            }
            let Some(node) = weak.upgrade() else { break };
            // The loop comes round when adb can't be reached: start its server, now and then
            // at most once a minute, for an adb installed later or a server that went away.
            // A thread, not spawn_blocking, so a slow adb never holds up the runtime's shutdown.
            if started_adb.is_none_or(|at| at.elapsed() >= ADB_START_EVERY) {
                started_adb = Some(Instant::now());
                let poke_thread = Arc::clone(&poke);
                crate::threads::spawn("adb-start", move || {
                    if nectarlink_adb::start_server(adb_addr) && nectarlink_adb::server_answers(adb_addr) {
                        poke_thread.notify_one();
                    }
                });
            }
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            if !said_no_server {
                tracing::debug!("watching adb for USB phones");
            }
            // adb sends its list as soon as a watch starts: one that never
            // came means no adb server answered.
            let mut watched = false;
            let track_cancel = cancel.child_token();
            let track_cancel_task = track_cancel.clone();
            tokio::spawn(async move {
                let _ = nectarlink_adb::track_devices(adb_addr, track_cancel_task, move |devices| {
                    let _ = tx.send(devices);
                })
                .await;
            });
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = node.usb_poke.notified() => {
                        if let Ok(devices) = nectarlink_adb::list_devices(adb_addr).await {
                            reconcile_adb_devices(&node, adb_addr, &devices, &mut active);
                        }
                    }
                    maybe_devices = rx.recv() => {
                        match maybe_devices {
                            Some(devices) => {
                                if said_no_server {
                                    tracing::debug!("an adb server answers; watching it for USB phones");
                                    said_no_server = false;
                                }
                                watched = true;
                                reconcile_adb_devices(&node, adb_addr, &devices, &mut active);
                            }
                            None => break,
                        }
                    }
                }
            }
            track_cancel.cancel();
            clear_wireless_adb(&node);
            drop(node);
            // Without a server, Windows takes about 2 s to refuse each look:
            // looking every 2 s after that filled the log with this pair (#1283).
            if watched {
                tracing::debug!("lost the adb watch; starting it again");
            } else if !said_no_server {
                tracing::debug!("no adb server answers; looking again now and then");
                said_no_server = true;
            }
            retry = next_adb_retry(retry, watched);
            if !wait_retry_or_poke(&cancel, &poke, retry).await {
                break;
            }
        }
        for (_, token) in active.drain() {
            token.cancel();
        }
    });
}

/// How long a phone port's worker waits before trying again, after waiting
/// `previous`. The usual port is kept up; the others usually have nobody
/// listening (one profile), so they're tried less and less often until
/// something answers. While adb itself won't forward (its server is gone,
/// or the phone went offline in it), the usual port backs off too, until a
/// poke says adb is back.
fn next_port_delay(previous: Duration, answered: bool, default_port: bool, forward_failed: bool) -> Duration {
    if forward_failed {
        let most = if default_port { ADB_RETRY_MAX_DELAY } else { SPARE_PORT_MAX_DELAY };
        (previous * 2).clamp(ADB_RETRY_DELAY, most)
    } else if answered || default_port {
        ADB_RETRY_DELAY
    } else {
        (previous * 2).min(SPARE_PORT_MAX_DELAY)
    }
}

/// How long to wait before watching adb again, after waiting `previous`:
/// soon after a watch that worked and ended, and longer each time while no
/// adb server answers at all.
fn next_adb_retry(previous: Duration, watched: bool) -> Duration {
    if watched { ADB_RETRY_DELAY } else { (previous * 2).clamp(ADB_RETRY_DELAY, ADB_RETRY_MAX_DELAY) }
}

fn clear_wireless_adb(shared: &Shared) {
    let removed: Vec<String> = shared
        .wireless_adb_serials
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .drain()
        .map(|(s, _)| s)
        .collect();
    for serial in removed {
        crate::elevated_usb::stop_for_serial(shared, &serial);
    }
}

fn reconcile_adb_devices(
    shared: &Arc<Shared>,
    adb_addr: SocketAddr,
    devices: &[nectarlink_adb::AdbDevice],
    active: &mut HashMap<String, CancellationToken>,
) {
    let online_wireless: std::collections::HashSet<&str> = devices
        .iter()
        .filter(|d| {
            d.is_online()
                && nectarlink_adb::is_serial_allowed(&d.serial)
                && nectarlink_adb::is_network_serial(&d.serial)
        })
        .map(|d| d.serial.as_str())
        .collect();
    let gone_wireless: Vec<String> = {
        let mut wireless = shared.wireless_adb_serials.lock().unwrap_or_else(|e| e.into_inner());
        let mut gone = Vec::new();
        wireless.retain(|serial, _| {
            let keep = online_wireless.contains(serial.as_str());
            if !keep {
                gone.push(serial.clone());
            }
            keep
        });
        for serial in &online_wireless {
            if wireless.insert((*serial).to_owned(), adb_addr).is_none() {
                tracing::info!(serial = %shown_serial(serial), "a wireless adb phone showed up in adb");
            }
        }
        gone
    };
    for serial in gone_wireless {
        tracing::info!(serial = %shown_serial(&serial), "a wireless adb phone is gone from adb");
        crate::elevated_usb::stop_for_serial(shared, &serial);
    }

    for serial in gone_usb_serials(active.keys(), devices) {
        tracing::info!(serial = %shown_serial(&serial), "a USB phone is gone from adb");
        if let Some(token) = active.remove(&serial) {
            token.cancel();
        }
        // The cable is out (or adb lost the phone): a helper started over it went with it.
        crate::elevated_usb::stop_for_serial(shared, &serial);
    }

    for dev in devices {
        if !dev.is_online() || !nectarlink_adb::is_serial_allowed(&dev.serial) {
            if !active.contains_key(&dev.serial) {
                tracing::debug!(serial = %shown_serial(&dev.serial), online = dev.is_online(), "adb lists a device that isn't used");
            }
            continue;
        }
        // Wireless adb isn't a cable: the connection would go through adb's TCP over
        // Wi-Fi, which stutters where a direct one over the same Wi-Fi doesn't.
        if nectarlink_adb::is_network_serial(&dev.serial) {
            continue;
        }
        if active.contains_key(&dev.serial) {
            continue;
        }
        tracing::info!(serial = %shown_serial(&dev.serial), "a USB phone showed up in adb");
        let token = shared.cancel.child_token();
        active.insert(dev.serial.clone(), token.clone());
        let node = shared.clone();
        let serial = dev.serial.clone();
        tokio::spawn(async move {
            run_serial_worker(node, adb_addr, serial, token).await;
        });
    }
}

/// The USB phones being worked on that adb no longer lists as online and allowed.
fn gone_usb_serials<'a>(
    active: impl Iterator<Item = &'a String>,
    devices: &[nectarlink_adb::AdbDevice],
) -> Vec<String> {
    active
        .filter(|serial| {
            !devices.iter().any(|d| {
                d.serial == **serial && d.is_online() && nectarlink_adb::is_serial_allowed(&d.serial)
            })
        })
        .cloned()
        .collect()
}

/// One plugged-in phone: a tunnel per profile port (see [`USB_PORT_COUNT`]).
async fn run_serial_worker(
    shared: Arc<Shared>,
    adb_addr: SocketAddr,
    serial: String,
    cancel: CancellationToken,
) {
    let profiles = Arc::new(Mutex::new(SerialProfiles::default()));
    let mut ports = tokio::task::JoinSet::new();
    for offset in 0..USB_PORT_COUNT {
        ports.spawn(run_port_worker(
            shared.clone(),
            adb_addr,
            serial.clone(),
            DEFAULT_USB_PORT + offset,
            cancel.clone(),
            profiles.clone(),
        ));
    }
    while ports.join_next().await.is_some() {}
}

/// What the tunnels to one phone's profiles reached, keyed by phone port.
#[derive(Default)]
struct SerialProfiles {
    paired: HashMap<u16, DeviceId>,
}

impl SerialProfiles {
    /// Whether a profile other than the one on `port` is already paired with this PC.
    /// Then the phone is known here, and a second profile (work, a cloned app) is paired
    /// only by hand, rather than asking each time it's plugged in.
    fn another_is_paired(&self, port: u16) -> bool {
        self.paired.keys().any(|p| *p != port)
    }
}

async fn run_port_worker(
    shared: Arc<Shared>,
    adb_addr: SocketAddr,
    serial: String,
    phone_port: u16,
    cancel: CancellationToken,
    profiles: Arc<Mutex<SerialProfiles>>,
) {
    let mut delay = ADB_RETRY_DELAY;
    let mut wake_gate = WakeGate::default();
    // What adb just said about this port, for the next tunnel's hello.
    let mut pass = TunnelPass::None;
    let mut refused_delay = REFUSED_RETRY_DELAY;
    // Probes in a row that got no answer (see [`pass_after`]).
    let mut unanswered = 0;
    while !cancel.is_cancelled() {
        if !nectarlink_adb::is_serial_allowed(&serial) {
            return;
        }
        let mut answered = false;
        let forward = nectarlink_adb::forward_tcp(adb_addr, &serial, 0, phone_port).await;
        let forward_failed = forward.is_err();
        if let Err(e) = &forward {
            tracing::debug!(serial = %shown_serial(&serial), phone_port, error = %e, "adb wouldn't forward the tunnel port");
        }
        if let Ok(host_port) = forward {
            let forwarded = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), host_port);
            let target = UsbTarget {
                phone_port,
                auto_pair: auto_pairs(&serial),
                profiles: profiles.clone(),
                serial: serial.clone(),
                adb_addr,
            };
            let started = Instant::now();
            let outcome =
                run_forwarded_session(&shared, forwarded, &cancel, target, std::mem::take(&mut pass)).await;
            if outcome == Tunnel::Ended {
                tracing::info!(serial = %shown_serial(&serial), phone_port, secs = started.elapsed().as_secs(), "a USB tunnel ended");
                // A tunnel ran: when the next one is asked about, it gets its tries again.
                unanswered = 0;
            }
            let _ = nectarlink_adb::kill_forward_tcp(adb_addr, &serial, host_port).await;
            answered = outcome != Tunnel::NoAnswer;
            if let Tunnel::NeedsNonce(phone) = outcome {
                // A phone this PC isn't paired with: it takes pairing only on a tunnel adb
                // opened. The next hello carries the nonce whether or not the phone took
                // it, so a phone that didn't gets a tunnel all the same, without pairing.
                let (proof, nonce) = pass_for(adb_addr, &serial, &shared.id, phone).await;
                pass = pass_after(proof, nonce, phone, &mut unanswered);
                wake_gate.answered();
                if matches!(pass, TunnelPass::Nonce { .. }) {
                    refused_delay = REFUSED_RETRY_DELAY;
                    continue;
                }
                // Refused, or no answer yet (then the next tunnel asks again, a few times
                // at most). A listener that answers each hello as someone new would
                // otherwise keep this PC probing: wait longer each time. A poke cuts the
                // wait short only after no answer.
                let poke = proof == TunnelProof::NoAnswer;
                tokio::select! {
                    _ = cancel.cancelled() => return,
                    _ = shared.usb_poke.notified(), if poke => {}
                    _ = tokio::time::sleep(refused_delay) => {}
                }
                refused_delay = (refused_delay * 2).min(REFUSED_MAX_DELAY);
                continue;
            }
        }
        // Nobody on the usual port: the app may not be running (a phone that only
        // connects through the cable stops while it's idle), or too frozen to answer.
        // Also when this app started with the cable already in.
        if answered {
            wake_gate.answered();
        } else if phone_port == DEFAULT_USB_PORT && wake_gate.due(Instant::now()) {
            let went_through = wake_phone(adb_addr, &serial, Wake::Process).await;
            wake_gate.note(Instant::now(), went_through);
            if went_through {
                // Soon enough for the app to have started.
                delay = ADB_RETRY_DELAY;
            }
        }
        delay = next_port_delay(delay, answered, phone_port == DEFAULT_USB_PORT, forward_failed);
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = shared.usb_poke.notified() => delay = ADB_RETRY_DELAY,
            _ = tokio::time::sleep(delay) => {}
        }
    }
}

async fn prove_serial(
    adb_addr: SocketAddr,
    serial: &str,
    pc: &DeviceId,
    nonce: &str,
    phone: DeviceId,
) -> TunnelProof {
    let shell = |command: String| async move {
        let output = nectarlink_adb::shell_output(adb_addr, serial, &command, PROBE_OUTPUT_LIMIT);
        tokio::time::timeout(PROBE_COMMAND_LIMIT, output).await.ok()?.ok()
    };
    tokio::time::timeout(PROBE_LIMIT, prove_tunnel(shell, pc, nonce, &phone)).await.unwrap_or_else(|_| {
        tracing::debug!(serial = %shown_serial(serial), "an adb phone's probe took too long");
        TunnelProof::NoAnswer
    })
}

/// Asks the phone through adb to keep a fresh nonce for `pc`, before a tunnel to the
/// listener that answered as `phone`. Returns what adb said and the nonce, which an older
/// app has been given on the wake broadcast.
async fn pass_for(
    adb_addr: SocketAddr,
    serial: &str,
    pc: &DeviceId,
    phone: DeviceId,
) -> (TunnelProof, String) {
    let nonce = new_nonce();
    let proof = prove_serial(adb_addr, serial, pc, &nonce, phone).await;
    match proof {
        TunnelProof::Vouched => {
            tracing::debug!(serial = %shown_serial(serial), peer = %phone.short(), "a USB phone keeps a tunnel nonce");
        }
        TunnelProof::Refused => {
            tracing::info!(serial = %shown_serial(serial), peer = %phone.short(), "a USB tunnel answered as a device the phone's app isn't; not pairing over it");
        }
        TunnelProof::NoAnswer => {
            tracing::info!(serial = %shown_serial(serial), peer = %phone.short(), "a USB phone's app didn't say which device it is");
        }
        TunnelProof::Unsupported => {
            send_nonce(adb_addr, serial, &nonce).await;
        }
    }
    (proof, nonce)
}

/// Checks via [`prove_tunnel`] that the adb device at `serial` is the paired `phone` running
/// NectarLink's own `adbprobe` provider (strictly `TunnelProof::Vouched`), used before starting
/// Elevated over wireless adb.
pub(crate) async fn verify_adb_peer(
    adb_addr: SocketAddr,
    serial: &str,
    pc: &DeviceId,
    phone: DeviceId,
) -> bool {
    let nonce = new_nonce();
    matches!(prove_serial(adb_addr, serial, pc, &nonce, phone).await, TunnelProof::Vouched)
}

/// What the next tunnel's hello carries after adb said `proof` about the listener that
/// answered as `phone`. `unanswered` counts the probes in a row that got no answer: the
/// next tunnel asks again, until [`MAX_UNANSWERED_PROBES`], then the listener is refused.
fn pass_after(proof: TunnelProof, nonce: String, phone: DeviceId, unanswered: &mut u32) -> TunnelPass {
    match proof {
        TunnelProof::Vouched => {
            *unanswered = 0;
            TunnelPass::Nonce { nonce, phone: Some(phone) }
        }
        TunnelProof::Unsupported => {
            *unanswered = 0;
            TunnelPass::Nonce { nonce, phone: None }
        }
        TunnelProof::Refused => TunnelPass::Refused(phone),
        TunnelProof::NoAnswer => {
            *unanswered += 1;
            if *unanswered >= MAX_UNANSWERED_PROBES { TunnelPass::Refused(phone) } else { TunnelPass::None }
        }
    }
}

/// Whether a tunnel this PC opened with `pass`, whose hello `answered`, counts as one adb
/// opened, so pairing over it needs no pairing mode: unless adb said something other than
/// the phone's app answered it. `None` when adb must be asked first: a device this PC isn't
/// paired with, that `pass` says nothing about. A paired phone's tunnel counts (its keys
/// are checked, and a hello can't claim its ID without them).
fn counts_as_adb(pass: &TunnelPass, answered: &DeviceId, paired: bool) -> Option<bool> {
    let vouched = pass.vouches_for(answered);
    if !paired && vouched.is_none() {
        return None;
    }
    Some(vouched != Some(false))
}

/// The phone port a tunnel goes to, and what it may do once it knows who answered.
struct UsbTarget {
    phone_port: u16,
    auto_pair: bool,
    profiles: Arc<Mutex<SerialProfiles>>,
    /// The phone's adb serial, so its Elevated helper can be started over USB.
    serial: String,
    adb_addr: SocketAddr,
}

/// Whether plugging in this device should start pairing on its own. Android
/// emulators show up in adb like phones, but a developer running one almost
/// never means to pair it, and the prompt would come back on every restart.
/// They can still be paired by hand.
fn auto_pairs(serial: &str) -> bool {
    !serial.trim().starts_with("emulator-")
}

/// How a tunnel to a phone port went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tunnel {
    /// No NectarLink profile answered.
    NoAnswer,
    /// A profile answered, and the tunnel ran until it ended.
    Ended,
    /// A profile this PC isn't paired with answered a hello without a nonce, as this
    /// device: open the tunnel again with one, so the phone can tell adb opened it.
    NeedsNonce(DeviceId),
}

/// What a tunnel's hello carries, from what adb said before it opened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum TunnelPass {
    /// Nothing asked.
    #[default]
    None,
    /// A nonce the phone keeps for this PC; `phone` is the device the probe named, or
    /// `None` for an app older than the probe, given the nonce by the wake broadcast.
    Nonce { nonce: String, phone: Option<DeviceId> },
    /// The probe named another device than this one: a tunnel to it runs, but this PC
    /// doesn't start pairing over it.
    Refused(DeviceId),
}

impl TunnelPass {
    fn nonce(&self) -> Option<&str> {
        match self {
            TunnelPass::Nonce { nonce, .. } => Some(nonce),
            _ => None,
        }
    }

    /// Whether adb vouched for `phone` answering this tunnel: `None` when it wasn't asked
    /// about it yet.
    fn vouches_for(&self, phone: &DeviceId) -> Option<bool> {
        match self {
            TunnelPass::None => None,
            TunnelPass::Nonce { phone: Some(named), .. } => Some(named == phone),
            TunnelPass::Nonce { phone: None, .. } => Some(true),
            TunnelPass::Refused(named) => (named == phone).then_some(false),
        }
    }
}

/// Runs one tunnel until it ends. `pass` is what adb said before it opened.
async fn run_forwarded_session(
    shared: &Arc<Shared>,
    forwarded_tcp: SocketAddr,
    cancel: &CancellationToken,
    target: UsbTarget,
    pass: TunnelPass,
) -> Tunnel {
    let stream = tokio::time::timeout(HELLO_TIMEOUT, TcpStream::connect(forwarded_tcp)).await;
    let Ok(Ok(mut stream)) = stream else {
        tracing::debug!(port = target.phone_port, "nothing answered on the forwarded tunnel port");
        return Tunnel::NoAnswer;
    };
    let _ = stream.set_nodelay(true);
    let local_name = shared.local.read().unwrap_or_else(|e| e.into_inner()).device.name.clone();
    let hello = exchange_hello(&mut stream, &shared.id, &local_name, pass.nonce()).await;
    let PeerHello { id: phone_id, name: phone_name, usb_only: phone_usb_only, .. } = match hello {
        Ok(hello) => hello,
        Err(e) => {
            // The port is open (adb listens on it) but the app behind it didn't answer.
            tracing::debug!(port = target.phone_port, error = %e, "the phone didn't answer the tunnel's hello");
            return Tunnel::NoAnswer;
        }
    };
    tracing::info!(peer = %phone_id.short(), port = target.phone_port, "a USB tunnel is up");
    if phone_id == shared.id {
        return Tunnel::Ended;
    }
    let paired = shared.store.is_paired(&phone_id).unwrap_or(false);
    // A paired phone's sessions are checked by their keys, so its tunnel needs no nonce,
    // and the phone isn't woken through adb each time the cable goes in.
    let Some(from_adb) = counts_as_adb(&pass, &phone_id, paired) else {
        return Tunnel::NeedsNonce(phone_id);
    };
    let Some(iroh_port) = shared.bound_v4_port() else { return Tunnel::Ended };
    let Ok(udp) = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await else { return Tunnel::Ended };
    let Ok(bridge_addr) = udp.local_addr() else { return Tunnel::Ended };
    let bridge_port = bridge_addr.port();

    // Unless adb vouched for it, no pairing over the tunnel without pairing mode, from
    // either side.
    let auto_pair = target.auto_pair
        && from_adb
        && !target.profiles.lock().unwrap_or_else(|e| e.into_inner()).another_is_paired(target.phone_port);
    let profiles = target.profiles.clone();
    let phone_port = target.phone_port;
    let on_verified: Box<dyn FnOnce() + Send> = Box::new(move || {
        if paired {
            profiles.lock().unwrap_or_else(|e| e.into_inner()).paired.insert(phone_port, phone_id);
        }
    });

    let tunnel_cancel = cancel.child_token();
    shared.register_usb_bridge_port(bridge_port, phone_id);
    shared.on_usb_tunnel_connected(
        phone_id,
        phone_name,
        bridge_addr,
        tunnel_cancel.clone(),
        auto_pair,
        from_adb,
        Some((target.serial.clone(), target.adb_addr)),
        Some(on_verified),
    );
    if phone_usb_only {
        // Connected: it should run in the foreground, with its notification. Android
        // may refuse the app that, from the background; the shell may ask.
        let (adb_addr, serial) = (target.adb_addr, target.serial.clone());
        tokio::spawn(async move {
            wake_phone(adb_addr, &serial, Wake::Service).await;
        });
    }

    let default_target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), iroh_port);
    relay_tcp_udp(stream, udp, default_target, tunnel_cancel).await;

    target.profiles.lock().unwrap_or_else(|e| e.into_inner()).paired.remove(&target.phone_port);
    shared.unregister_usb_bridge_port(bridge_port);
    shared.on_usb_tunnel_disconnected(phone_id, bridge_addr).await;
    Tunnel::Ended
}

/// Bridges UDP datagrams on `udp` to length-prefixed frames (`u16` big-endian)
/// on `stream`. Pre-initializes the local UDP peer target to `default_target`
/// (`127.0.0.1:<iroh_port>`) and updates it whenever a local UDP datagram
/// arrives.
pub(crate) async fn relay_tcp_udp(
    stream: TcpStream,
    udp: UdpSocket,
    default_target: SocketAddr,
    cancel: CancellationToken,
) {
    relay_until_silent(stream, udp, default_target, cancel, TUNNEL_SILENCE_LIMIT).await;
}

/// [`relay_tcp_udp`] that also returns once frames have been sent for
/// `silence_limit` without any coming back.
async fn relay_until_silent(
    stream: TcpStream,
    udp: UdpSocket,
    default_target: SocketAddr,
    cancel: CancellationToken,
    silence_limit: Duration,
) {
    let (tcp_read, mut tcp_write) = stream.into_split();
    let udp_recv = Arc::new(udp);
    let udp_send = udp_recv.clone();
    let target = Arc::new(Mutex::new(default_target));
    let target_for_recv = target.clone();
    let watch = Arc::new(SilenceWatch::default());
    let watch_on_send = watch.clone();
    let watch_on_recv = watch.clone();
    // A frame on its way out: it can sit forever on a far end that stopped reading,
    // so an answer that arrives meanwhile restarts the wait instead of ending it.
    let writing = Arc::new(AtomicBool::new(false));
    let writing_on_recv = writing.clone();

    let udp_to_tcp = async move {
        // Datagrams already waiting go out with the first, framed one after
        // another in a single write: one write per batch, where a length and a
        // datagram written apart made two (and two TCP segments, with Nagle off).
        let mut batch = vec![0u8; RELAY_BATCH_BYTES];
        loop {
            let (n, mut from) = match udp_recv.recv_from(&mut batch[2..FRAME_ROOM]).await {
                Ok(got) => got,
                Err(e) if reports_a_closed_port(&e) => continue,
                Err(e) => return Err(e),
            };
            let mut len = 0;
            if n > 0 {
                batch[..2].copy_from_slice(&(n as u16).to_be_bytes());
                len = 2 + n;
            }
            let mut failed = None;
            while batch.len() - len >= FRAME_ROOM {
                match udp_recv.try_recv_from(&mut batch[len + 2..len + FRAME_ROOM]) {
                    Ok((0, _)) => {}
                    Ok((n, at)) => {
                        batch[len..len + 2].copy_from_slice(&(n as u16).to_be_bytes());
                        len += 2 + n;
                        from = at;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(e) if reports_a_closed_port(&e) => {}
                    // Reported after what's gathered goes out, as it would have been.
                    Err(e) => {
                        failed = Some(e);
                        break;
                    }
                }
            }
            if len > 0 {
                *target_for_recv.lock().unwrap_or_else(|e| e.into_inner()) = from;
                writing.store(true, Ordering::Relaxed);
                watch_on_send.sent();
                tcp_write.write_all(&batch[..len]).await?;
                writing.store(false, Ordering::Relaxed);
            }
            if let Some(e) = failed {
                return Err(e);
            }
        }
        #[allow(unreachable_code)]
        Ok::<(), std::io::Error>(())
    };

    let tcp_to_udp = async move {
        // Frames come out of a buffer: two reads per frame were two system calls each.
        let mut tcp_read = tokio::io::BufReader::with_capacity(RELAY_BATCH_BYTES, tcp_read);
        let mut buf = vec![0u8; 65535];
        loop {
            let mut len_buf = [0u8; 2];
            tcp_read.read_exact(&mut len_buf).await?;
            watch_on_recv.answered(writing_on_recv.load(Ordering::Relaxed));
            let len = u16::from_be_bytes(len_buf) as usize;
            if len == 0 {
                continue;
            }
            tcp_read.read_exact(&mut buf[..len]).await?;
            let dest = *target.lock().unwrap_or_else(|e| e.into_inner());
            let _ = udp_send.send_to(&buf[..len], dest).await;
        }
        #[allow(unreachable_code)]
        Ok::<(), std::io::Error>(())
    };

    tokio::select! {
        _ = cancel.cancelled() => {}
        _ = udp_to_tcp => {}
        _ = tcp_to_udp => {}
        () = watch.silent_for(silence_limit) => tracing::info!("USB tunnel stopped answering; closing it"),
    }
}

/// Whether a failed receive on a bridge's UDP socket only reports that an earlier
/// datagram found its port closed: Windows fails the socket's next receive with
/// `WSAECONNRESET` on the ICMP "port unreachable" for an unconnected socket's send.
/// A bridge answers whichever local socket sent last, and the PC's tunnel probe
/// (`Shared::probe_usb_tunnel`) closes its own once it has dialed through, so the
/// phone's last word to the probe can find it closed. The socket itself is fine,
/// and the tunnel must stay up for the dial that comes next.
fn reports_a_closed_port(e: &std::io::Error) -> bool {
    matches!(e.kind(), std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionRefused)
}

/// Since when a tunnel's frames have gone out with nothing coming back, and a
/// wake-up for the watchdog when that starts: it sleeps without a timer while
/// everything sent has been answered, instead of looking every few seconds.
#[derive(Default)]
struct SilenceWatch {
    since: Mutex<Option<Instant>>,
    started: tokio::sync::Notify,
}

impl SilenceWatch {
    fn since(&self) -> std::sync::MutexGuard<'_, Option<Instant>> {
        self.since.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Frames went out: starts the wait for an answer unless one is running.
    fn sent(&self) {
        let mut since = self.since();
        if since.is_none() {
            *since = Some(Instant::now());
            drop(since);
            // A stored permit if the watchdog isn't waiting yet: it looks again.
            self.started.notify_one();
        }
    }

    /// A frame came back. While a frame is still on its way out the wait
    /// starts over (the far end is alive but may not be reading); otherwise
    /// everything sent has been answered.
    fn answered(&self, still_writing: bool) {
        let mut since = self.since();
        let was_waiting = since.is_some();
        *since = still_writing.then(Instant::now);
        drop(since);
        if still_writing && !was_waiting {
            self.started.notify_one();
        }
    }

    /// Returns once frames have gone `limit` without an answer.
    async fn silent_for(&self, limit: Duration) {
        loop {
            let started = self.started.notified();
            tokio::pin!(started);
            started.as_mut().enable();
            let since = *self.since();
            match since {
                None => started.await,
                Some(at) => {
                    let waited = at.elapsed();
                    if waited >= limit {
                        return;
                    }
                    // An answer meanwhile moves `since` on; it's read again after this.
                    tokio::time::sleep(limit - waited).await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_an_adb_server_the_watch_looks_less_and_less_often() {
        let mut wait = ADB_RETRY_DELAY / 2;
        let waits: Vec<u64> = (0..6)
            .map(|_| {
                wait = next_adb_retry(wait, false);
                wait.as_secs()
            })
            .collect();
        assert_eq!(waits, [2, 4, 8, 16, 16, 16]);
        assert_eq!(
            next_adb_retry(ADB_RETRY_MAX_DELAY, true),
            ADB_RETRY_DELAY,
            "soon again after a watch that worked"
        );
    }

    #[test]
    fn a_phone_port_backs_off_while_adb_wont_forward() {
        let mut wait = ADB_RETRY_DELAY;
        let waits: Vec<u64> = (0..6)
            .map(|_| {
                wait = next_port_delay(wait, false, true, true);
                wait.as_secs()
            })
            .collect();
        assert_eq!(waits, [4, 8, 16, 16, 16, 16], "the usual port, with no adb server");
        assert_eq!(
            next_port_delay(wait, false, true, false),
            ADB_RETRY_DELAY,
            "forwarded again: back to 2 s"
        );
        assert_eq!(
            next_port_delay(ADB_RETRY_DELAY, false, true, false),
            ADB_RETRY_DELAY,
            "nobody listening yet"
        );
        assert_eq!(next_port_delay(Duration::from_secs(16), false, false, true), SPARE_PORT_MAX_DELAY);
        assert_eq!(next_port_delay(Duration::from_secs(16), false, false, false), SPARE_PORT_MAX_DELAY);
        assert_eq!(next_port_delay(Duration::from_secs(16), true, false, false), ADB_RETRY_DELAY);
    }

    #[tokio::test]
    async fn the_watchdog_sleeps_while_everything_is_answered_and_wakes_for_new_frames() {
        let watch = Arc::new(SilenceWatch::default());
        // Nothing sent: no timeout, however long.
        assert!(
            tokio::time::timeout(Duration::from_millis(150), watch.silent_for(Duration::from_millis(20)))
                .await
                .is_err()
        );

        // Frames sent while it waits wake it, and it times out after the limit.
        let w = watch.clone();
        let started = Instant::now();
        let watchdog = tokio::spawn(async move { w.silent_for(Duration::from_millis(60)).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        watch.sent();
        tokio::time::timeout(Duration::from_secs(5), watchdog).await.expect("woken by the frame").unwrap();
        assert!(started.elapsed() >= Duration::from_millis(80), "it waited the limit after the frame");
    }

    #[tokio::test]
    async fn frames_sent_before_the_watchdog_looks_still_time_out() {
        let watch = SilenceWatch::default();
        watch.sent();
        tokio::time::timeout(Duration::from_secs(5), watch.silent_for(Duration::from_millis(30)))
            .await
            .expect("a frame sent before the watchdog started is timed too");
    }

    #[tokio::test]
    async fn answers_keep_the_tunnel_open_and_an_answered_tunnel_stays_quiet() {
        let watch = Arc::new(SilenceWatch::default());
        // A limit far above the 30 ms between answers, so a slow runner can't miss one.
        let limit = Duration::from_millis(800);
        let w = watch.clone();
        let mut watchdog = tokio::spawn(async move { w.silent_for(limit).await });
        watch.sent();
        // Answers while a frame is still going out restart the wait each time.
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(30)).await;
            watch.answered(true);
        }
        assert!(!watchdog.is_finished(), "answered within the limit every time");
        // Everything answered: the watchdog has nothing to time.
        watch.answered(false);
        assert!(tokio::time::timeout(limit * 3, &mut watchdog).await.is_err());
        // Sent again and never answered: it ends.
        watch.sent();
        tokio::time::timeout(Duration::from_secs(5), watchdog).await.expect("silence ends it").unwrap();
    }

    #[test]
    fn the_log_never_shows_a_phones_serial() {
        assert_eq!(shown_serial("192.168.1.20:37099"), "wireless");
        assert_eq!(
            shown_serial("adb-R5CT12345-abc._adb-tls-connect._tcp"),
            shown_serial("adb-R5CT12345-abc._adb-tls-connect._tcp")
        );
        let usb = shown_serial("R5CT12345");
        assert!(usb.starts_with("usb-") && !usb.contains("R5CT12345"));
    }

    #[test]
    fn a_phone_is_woken_once_in_a_while_and_rarely_after_it_failed() {
        let t0 = Instant::now();
        let mut gate = WakeGate::default();
        assert!(gate.due(t0), "the first time is at once: the cable may have been in when this started");
        gate.note(t0, true);
        assert!(!gate.due(t0 + WAKE_EVERY - Duration::from_secs(1)));
        assert!(gate.due(t0 + WAKE_EVERY));
        gate.note(t0 + WAKE_EVERY, false);
        assert!(!gate.due(t0 + WAKE_EVERY + WAKE_EVERY * 2), "after an error, not for a good while");
        assert!(gate.due(t0 + WAKE_EVERY + WAKE_AFTER_ERROR));
    }

    #[test]
    fn wakes_nothing_answers_slow_down_until_it_answers() {
        // No app, or one that ignores the wake: `am` still says it went through.
        let t0 = Instant::now();
        let mut gate = WakeGate::default();
        let mut now = t0;
        for _ in 1..WAKES_BEFORE_SLOWING {
            gate.note(now, true);
            now += WAKE_EVERY;
            assert!(gate.due(now), "quick at first");
        }
        gate.note(now, true);
        assert!(!gate.due(now + WAKE_EVERY), "then only once in a while");
        assert!(gate.due(now + WAKE_AFTER_ERROR));
        gate.answered();
        assert!(gate.due(now), "an app that answered is woken at once next time");
    }

    #[test]
    fn waking_names_the_apps_own_protected_components_and_reads_am_errors() {
        let process = Wake::Process.command();
        assert!(
            process
                .starts_with("am broadcast -n app.nectarlink/app.nectarlink.android.service.UsbWakeReceiver")
        );
        assert!(Wake::Service.command().starts_with("am start-foreground-service -n app.nectarlink/"));
        assert!(Wake::Service.command().contains("--ez app.nectarlink.extra.FOREGROUND_START true"));
        // Nothing but letters, digits and the punctuation a shell reads as one word.
        for command in [process, Wake::Service.command()] {
            assert!(command.chars().all(|c| c.is_ascii_alphanumeric() || " ._/=-:".contains(c)), "{command}");
        }
        assert!(wake_went_through("Broadcast completed: result=0\n"));
        assert!(wake_went_through("Starting service: Intent { act=app.nectarlink.action.USB_WAKE }"));
        assert!(!wake_went_through("Error: Not found; no service started."));
        assert!(!wake_went_through("java.lang.SecurityException: Permission Denial"));
    }

    fn hello(usb_only: bool, nonce: Option<&str>) -> UsbHello {
        UsbHello { v: 1, id: "x".into(), name: "n".into(), usb_only, nonce: nonce.map(str::to_owned) }
    }

    #[test]
    fn a_hello_without_the_usb_only_flag_reads_as_off() {
        let old: UsbHello = serde_json::from_str(r#"{"v":1,"id":"x","name":"Pixel"}"#).unwrap();
        assert!(!old.usb_only);
        let off = serde_json::to_string(&hello(false, None)).unwrap();
        assert!(!off.contains("usb_only"), "older apps get what they always got: {off}");
        let on = serde_json::to_string(&hello(true, None)).unwrap();
        assert!(on.contains(r#""usb_only":true"#));
    }

    #[test]
    fn a_hello_reads_with_and_without_a_nonce() {
        let id = DeviceId([7; 32]).to_string();
        let old = parse_hello(format!(r#"{{"v":1,"id":"{id}","name":" Desktop "}}"#).as_bytes()).unwrap();
        assert_eq!(
            old,
            PeerHello { id: DeviceId([7; 32]), name: "Desktop".into(), usb_only: false, nonce: None }
        );
        let nonce = "00112233445566778899aabbccddeeff";
        let new = parse_hello(
            format!(r#"{{"v":1,"id":"{id}","name":"Desktop","nonce":"{nonce}","later":[1,2]}}"#).as_bytes(),
        )
        .unwrap();
        assert_eq!(new.nonce.as_deref(), Some(nonce), "and a field from a later version is ignored");

        let without = serde_json::to_string(&hello(false, None)).unwrap();
        assert!(!without.contains("nonce"), "a hello without one is what it always was: {without}");
        let with = serde_json::to_string(&hello(false, Some(nonce))).unwrap();
        assert!(with.contains(&format!(r#""nonce":"{nonce}""#)), "{with}");
    }

    const PC: DeviceId = DeviceId([1; 32]);
    const OTHER_PC: DeviceId = DeviceId([2; 32]);
    const PHONE: DeviceId = DeviceId([3; 32]);

    #[test]
    fn a_nonce_is_good_once() {
        let nonces = UsbNonces::default();
        let t0 = Instant::now();
        let nonce = new_nonce();
        assert!(nonces.allow(PC, &nonce, t0));
        assert!(!nonces.take(&PC, "ffeeddccbbaa99887766554433221100", t0), "one it wasn't given");
        assert!(nonces.take(&PC, &nonce.to_uppercase(), t0 + Duration::from_secs(1)), "hex in either case");
        assert!(!nonces.take(&PC, &nonce, t0 + Duration::from_secs(1)), "used up");
    }

    #[test]
    fn a_nonce_is_only_good_for_the_pc_it_was_given_for() {
        let nonces = UsbNonces::default();
        let t0 = Instant::now();
        let nonce = new_nonce();
        assert!(nonces.allow(PC, &nonce, t0));
        assert!(!nonces.take(&OTHER_PC, &nonce, t0), "a hello naming another PC");
        assert!(nonces.take(&PC, &nonce, t0), "and it wasn't used up by that");
    }

    #[test]
    fn a_nonce_given_twice_is_still_good_once() {
        // The PC asks each Android user's app in turn; one that answers twice keeps it once.
        let nonces = UsbNonces::default();
        let t0 = Instant::now();
        let nonce = new_nonce();
        assert!(nonces.allow(PC, &nonce, t0));
        assert!(nonces.allow(PC, &nonce, t0 + Duration::from_secs(1)));
        assert!(nonces.take(&PC, &nonce, t0 + Duration::from_secs(2)));
        assert!(!nonces.take(&PC, &nonce, t0 + Duration::from_secs(2)), "used up");
    }

    #[test]
    fn a_nonce_expires() {
        let nonces = UsbNonces::default();
        let t0 = Instant::now();
        let (early, late) = (new_nonce(), new_nonce());
        assert!(nonces.allow(PC, &early, t0));
        assert!(nonces.allow(PC, &late, t0 + Duration::from_secs(60)));
        assert!(!nonces.take(&PC, &early, t0 + NONCE_TTL), "too old");
        assert!(nonces.take(&PC, &late, t0 + NONCE_TTL), "still fresh");
    }

    #[test]
    fn only_a_few_nonces_are_kept() {
        let nonces = UsbNonces::default();
        let t0 = Instant::now();
        let given: Vec<String> = (0..=MAX_NONCES).map(|_| new_nonce()).collect();
        for nonce in &given {
            assert!(nonces.allow(PC, nonce, t0));
        }
        assert!(!nonces.take(&PC, &given[0], t0), "the oldest made room");
        for nonce in &given[1..] {
            assert!(nonces.take(&PC, nonce, t0));
        }
    }

    #[test]
    fn only_a_nonce_shaped_string_is_one() {
        let nonces = UsbNonces::default();
        let t0 = Instant::now();
        for bad in
            ["", "0011", "+0112233445566778899aabbccddeeff", "00112233445566778899aabbccddeefg", "\u{e9}"]
        {
            assert!(!nonces.allow(PC, bad, t0), "{bad:?}");
            assert!(!nonces.take(&PC, bad, t0), "{bad:?}");
        }
        let nonce = new_nonce();
        assert_eq!(nonce.len(), NONCE_BYTES * 2);
        assert!(nonce.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)), "{nonce}");
        assert_ne!(nonce, new_nonce());
    }

    #[test]
    fn an_older_app_gets_the_nonce_on_its_wake_broadcast() {
        let nonce = new_nonce();
        let command = nonce_command(&nonce);
        assert!(command.starts_with(&Wake::Process.command()), "{command}");
        assert!(command.ends_with(&format!(" --es nonce {nonce}")), "{command}");
        assert!(command.chars().all(|c| c.is_ascii_alphanumeric() || " ._/=-:".contains(c)), "{command}");
    }

    #[test]
    fn the_probe_asks_the_apps_provider_for_this_pc() {
        let nonce = new_nonce();
        assert_eq!(
            probe_command(None, &PC, &nonce),
            format!("content query --uri content://app.nectarlink.adbprobe/usb/{PC}/{nonce}")
        );
        let command = probe_command(Some(10), &PC, &nonce);
        assert_eq!(
            command,
            format!("content query --user 10 --uri content://app.nectarlink.adbprobe/usb/{PC}/{nonce}")
        );
        assert!(command.chars().all(|c| c.is_ascii_alphanumeric() || " ._/:-".contains(c)), "{command}");
    }

    /// What `content query` printed on an API 37 emulator for a provider it couldn't find:
    /// no such app or provider, a user without the app, or the app's own provider while the
    /// phone is locked after a restart.
    const NOT_FOUND: &str = "Error while accessing provider:app.nectarlink.adbprobe\njava.lang.IllegalStateException: Could not find provider: app.nectarlink.adbprobe\n\tat com.android.commands.content.Content$Command.execute(Content.java:519)\n\tat com.android.commands.content.Content.main(Content.java:735)\n";

    #[test]
    fn the_probes_answer_reads_from_contents_output() {
        assert_eq!(probe_answer(&format!("Row: 0 phone={PHONE}\n")), Some(PHONE));
        assert_eq!(probe_answer(&format!("Row: 0 phone={PHONE}")), Some(PHONE), "no newline");
        for none in [
            "No result found.\n",
            "Row: 0 phone=NULL\n",
            "Row: 0 phone=ybndrfg8\n",
            NOT_FOUND,
            "",
            "/system/bin/sh: content: not found\n",
        ] {
            assert_eq!(probe_answer(none), None, "{none:?}");
        }
    }

    /// What `owner_command` printed for the app with the provider (a build of it as 0.1.6,
    /// 106999), on API 37, 30, 29 and 26 emulators.
    const OWNED_37: &str = "  [app.nectarlink.adbprobe]:\n    Provider{989daed app.nectarlink/.android.usb.AdbProbeProvider}\n--\n    versionCode=106999 minSdk=26 targetSdk=37\n    minExtensionVersions=[]\n";
    const OWNED_29: &str = "  [app.nectarlink.adbprobe]:\n    Provider{c5f09f5 app.nectarlink/.android.usb.AdbProbeProvider}\n--\n    versionCode=106999 minSdk=26 targetSdk=37\n    versionName=0.1.6\n";
    const OWNED_26: &str = "  [app.nectarlink.adbprobe]:\n    Provider{4c945b3 app.nectarlink/.android.usb.AdbProbeProvider}\n--\n    versionCode=106999 minSdk=26 targetSdk=37\n    versionName=0.1.6\n";
    const OWNED_30: &str = "  [app.nectarlink.adbprobe]:\n    Provider{839dfb3 app.nectarlink/.android.usb.AdbProbeProvider}\n--\n    versionCode=106999 minSdk=26 targetSdk=37\n    versionName=0.1.6\n";
    const OWNED: &str = OWNED_37;
    /// What it printed for the 0.1.6 release, which has no provider, on an API 30 emulator.
    const NOT_OWNED: &str = "    versionCode=106999 minSdk=26 targetSdk=37\n    versionName=0.1.6\n";

    #[test]
    fn the_providers_owner_reads_from_dumpsys() {
        assert_eq!(
            owner_command(),
            "dumpsys package app.nectarlink | grep -A1 -F -e '[app.nectarlink.adbprobe]:' -e 'versionCode='"
        );
        for owned in [OWNED_37, OWNED_30, OWNED_29, OWNED_26] {
            assert_eq!(probe_owner(owned), ProbeOwner::App, "{owned:?}");
            assert_eq!(probe_owner(&owned.replace('\n', "\r\n")), ProbeOwner::App, "CRLF: {owned:?}");
        }
        assert_eq!(probe_owner(NOT_OWNED), ProbeOwner::OlderApp);
        // Another package has the authority: dumpsys lists it only under that package, and
        // never under this one.
        for owner in [" evil.app/", " app.nectarlink.evil/"] {
            let other = OWNED.replace(" app.nectarlink/", owner);
            assert_eq!(probe_owner(&other), ProbeOwner::Unknown, "{owner}");
        }
        // Cut off after the owner: still only the provider's answer vouches.
        let cut = OWNED.split("--").next().unwrap();
        assert_eq!(probe_owner(cut), ProbeOwner::App);
        // No such package, or adb failed.
        for unknown in ["", "Unable to find package: app.nectarlink\n", NOT_FOUND] {
            assert_eq!(probe_owner(unknown), ProbeOwner::Unknown, "{unknown:?}");
        }
    }

    #[test]
    fn output_in_another_form_is_never_taken_for_an_older_app() {
        // The authority without its owner on the next line (grep printed no context, or
        // dumpsys prints the provider differently), or mentioned anywhere else.
        let header_only =
            OWNED.replace("    Provider{989daed app.nectarlink/.android.usb.AdbProbeProvider}\n", "");
        let renamed = OWNED.replace("Provider{", "ParsedProvider{");
        let stray = format!("{NOT_OWNED}  app.nectarlink.adbprobe\n");
        // A version that has the provider, without the authority (grep matched only one
        // pattern, say), or a version that doesn't read.
        let newer = NOT_OWNED.replace("versionCode=106999", "versionCode=107000");
        let much_newer = NOT_OWNED.replace("versionCode=106999", "versionCode=203001999");
        let unreadable = NOT_OWNED.replace("versionCode=106999", "versionCode=?");
        let one_newer = format!("{NOT_OWNED}    versionCode=107001 minSdk=26 targetSdk=37\n");
        for odd in [header_only, renamed, stray, newer, much_newer, unreadable, one_newer] {
            assert_eq!(probe_owner(&odd), ProbeOwner::Unknown, "{odd:?}");
        }
        // The last version without the provider, and much older ones.
        for version in ["106999", "106001", "105999", "1"] {
            let older = NOT_OWNED.replace("106999", version);
            assert_eq!(probe_owner(&older), ProbeOwner::OlderApp, "{version}");
        }
    }

    #[test]
    fn android_users_read_from_pm() {
        let output = "Users:\n\tUserInfo{0:Owner:4c13} running\n\tUserInfo{10:Work:1020}\n\tUserInfo{11:Clone:1000}\n\tUserInfo{10:Work:1020}\n";
        assert_eq!(parse_users(output), vec![0, 10, 11]);
        assert_eq!(parse_users("UserInfo{x:Bad} UserInfo{12} UserInfo{13:Ok:0}"), vec![13]);
        assert!(parse_users("").is_empty());
    }

    /// Runs [`prove_tunnel`] against a phone behind `adb shell` that prints `answers`
    /// (by command prefix), and returns what it said and the commands it was sent.
    fn prove(answers: &[(&str, &str)]) -> (TunnelProof, Vec<String>) {
        let mut asked = Vec::new();
        let shell = |command: String| {
            let out =
                answers.iter().find(|(cmd, _)| command.starts_with(cmd)).map(|(_, out)| (*out).to_owned());
            asked.push(command);
            std::future::ready(out)
        };
        let proof = tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(prove_tunnel(
            shell,
            &PC,
            "00112233445566778899aabbccddeeff",
            &PHONE,
        ));
        (proof, asked)
    }

    const USERS: &str = "Users:\n\tUserInfo{0:Owner:4c13} running\n\tUserInfo{10:Work:1020}\n";

    #[test]
    fn the_phone_that_answers_the_probe_is_vouched_for() {
        let row = format!("Row: 0 phone={PHONE}\n");
        let (proof, asked) = prove(&[("dumpsys", OWNED), ("content query --uri", &row)]);
        assert_eq!(proof, TunnelProof::Vouched);
        assert_eq!(asked.len(), 2, "two commands for a phone with one user: {asked:?}");
    }

    #[test]
    fn a_work_profiles_app_is_found_in_its_user() {
        let row = format!("Row: 0 phone={PHONE}\n");
        let other = format!("Row: 0 phone={OTHER_PC}\n");
        let (proof, asked) = prove(&[
            ("dumpsys", OWNED),
            ("content query --uri", &other),
            ("pm list users", USERS),
            ("content query --user 0 ", &other),
            ("content query --user 10 ", &row),
        ]);
        assert_eq!(proof, TunnelProof::Vouched);
        assert_eq!(asked.len(), 5, "{asked:?}");
    }

    #[test]
    fn a_listener_the_phones_app_isnt_is_refused() {
        // Something else took the tunnel's port: the app answers, as another device.
        let other = format!("Row: 0 phone={OTHER_PC}\n");
        let (proof, _) = prove(&[("dumpsys", OWNED), ("content query", &other), ("pm list users", USERS)]);
        assert_eq!(proof, TunnelProof::Refused);
        // In one user, while another doesn't answer.
        let (proof, _) = prove(&[
            ("dumpsys", OWNED),
            ("content query --uri", &other),
            ("pm list users", USERS),
            ("content query --user 10 ", NOT_FOUND),
        ]);
        assert_eq!(proof, TunnelProof::Refused);
    }

    #[test]
    fn an_app_with_the_probe_that_cant_answer_gives_no_answer_not_an_older_app() {
        // The app answers nothing (its core is down), the phone is locked after a restart
        // (the provider reads as missing), adb fails or prints nothing: never the wake
        // broadcast's nonce, which trusts any listener, and worth asking again.
        for failed in ["No result found.\n", NOT_FOUND, "", "error: closed\n"] {
            let (proof, asked) =
                prove(&[("dumpsys", OWNED), ("content query", failed), ("pm list users", USERS)]);
            assert_eq!(proof, TunnelProof::NoAnswer, "{failed:?}");
            assert_eq!(asked.len(), 5, "the owner, then each user: {asked:?}");
        }
        let (proof, _) = prove(&[("dumpsys", OWNED)]);
        assert_eq!(proof, TunnelProof::NoAnswer, "adb fails after dumpsys");
    }

    #[test]
    fn only_an_app_adb_shows_without_the_probe_is_older() {
        let (proof, asked) = prove(&[("dumpsys", NOT_OWNED)]);
        assert_eq!(proof, TunnelProof::Unsupported);
        assert_eq!(asked.len(), 1, "a provider someone else may own isn't asked: {asked:?}");
        // No app, or adb failing: nothing is vouched for, and no provider is asked.
        for unknown in [Some(""), None] {
            let answers: Vec<(&str, &str)> = unknown.map(|out| ("dumpsys", out)).into_iter().collect();
            let (proof, asked) = prove(&answers);
            assert_eq!(proof, TunnelProof::NoAnswer, "{unknown:?}");
            assert_eq!(asked.len(), 1, "{asked:?}");
        }
    }

    #[test]
    fn only_a_few_users_are_probed() {
        let many: String = (0..20).map(|u| format!("\tUserInfo{{{u}:U:0}}\n")).collect();
        let (proof, asked) = prove(&[("dumpsys", OWNED), ("pm list users", &many)]);
        assert_eq!(proof, TunnelProof::NoAnswer);
        assert_eq!(asked.len(), 3 + MAX_PROBED_USERS, "{asked:?}");
    }

    #[test]
    fn a_listener_with_no_answer_is_asked_about_again_a_few_times() {
        let nonce = || "00112233445566778899aabbccddeeff".to_owned();
        let mut unanswered = 0;
        for _ in 1..MAX_UNANSWERED_PROBES {
            let pass = pass_after(TunnelProof::NoAnswer, nonce(), PHONE, &mut unanswered);
            assert_eq!(pass, TunnelPass::None, "the next tunnel asks again");
        }
        let pass = pass_after(TunnelProof::NoAnswer, nonce(), PHONE, &mut unanswered);
        assert_eq!(pass, TunnelPass::Refused(PHONE), "then it runs without pairing");
        // Answering as another device is final at once; vouching starts the count again.
        let mut unanswered = 0;
        assert_eq!(
            pass_after(TunnelProof::Refused, nonce(), PHONE, &mut unanswered),
            TunnelPass::Refused(PHONE)
        );
        let mut unanswered = MAX_UNANSWERED_PROBES - 1;
        assert_eq!(
            pass_after(TunnelProof::Vouched, nonce(), PHONE, &mut unanswered),
            TunnelPass::Nonce { nonce: nonce(), phone: Some(PHONE) }
        );
        assert_eq!(unanswered, 0);
        let mut unanswered = MAX_UNANSWERED_PROBES - 1;
        assert_eq!(
            pass_after(TunnelProof::Unsupported, nonce(), PHONE, &mut unanswered),
            TunnelPass::Nonce { nonce: nonce(), phone: None }
        );
        assert_eq!(unanswered, 0);
    }

    #[test]
    fn a_tunnel_pairs_only_with_the_phone_adb_vouched_for() {
        let nonce = || "00112233445566778899aabbccddeeff".to_owned();
        assert_eq!(TunnelPass::None.vouches_for(&PHONE), None, "not asked: ask first");
        assert_eq!(TunnelPass::Nonce { nonce: nonce(), phone: Some(PHONE) }.vouches_for(&PHONE), Some(true));
        assert_eq!(
            TunnelPass::Nonce { nonce: nonce(), phone: Some(PHONE) }.vouches_for(&OTHER_PC),
            Some(false),
            "another listener answered this time"
        );
        assert_eq!(
            TunnelPass::Nonce { nonce: nonce(), phone: None }.vouches_for(&PHONE),
            Some(true),
            "an older app"
        );
        assert_eq!(TunnelPass::Refused(PHONE).vouches_for(&PHONE), Some(false));
        assert_eq!(TunnelPass::Refused(PHONE).vouches_for(&OTHER_PC), None, "someone new: ask again");
        assert_eq!(
            TunnelPass::Nonce { nonce: nonce(), phone: None }.nonce(),
            Some("00112233445566778899aabbccddeeff")
        );
        assert_eq!(TunnelPass::Refused(PHONE).nonce(), None);
    }

    #[test]
    fn only_a_tunnel_adb_vouched_for_counts_as_adb() {
        // What the worker's tunnel makes of the pass it opened with, the device that
        // answered its hello, and whether this PC is paired with that device: `None` is
        // "ask adb first".
        let nonce = || "00112233445566778899aabbccddeeff".to_owned();
        let vouched = TunnelPass::Nonce { nonce: nonce(), phone: Some(PHONE) };
        let older = TunnelPass::Nonce { nonce: nonce(), phone: None };
        let cases = [
            (&vouched, PHONE, false, Some(true)),
            (&vouched, OTHER_PC, false, Some(false)),
            (&older, OTHER_PC, false, Some(true)),
            (&TunnelPass::Refused(PHONE), PHONE, false, Some(false)),
            (&TunnelPass::Refused(PHONE), OTHER_PC, false, None),
            (&TunnelPass::None, PHONE, false, None),
            (&TunnelPass::None, PHONE, true, Some(true)),
            (&TunnelPass::Refused(PHONE), PHONE, true, Some(false)),
        ];
        for (pass, answered, paired, adb) in cases {
            assert_eq!(
                counts_as_adb(pass, &answered, paired),
                adb,
                "{pass:?} answered by {answered}, paired {paired}"
            );
        }
    }

    /// Tests that bind real ports run one at a time, or one's probing takes another's port.
    static PORTS: Mutex<()> = Mutex::new(());

    /// A port with the next `USB_PORT_COUNT` ports after it free on loopback right now.
    /// From below the ephemeral ranges, where the other tests' sockets can't take one
    /// between this check and the test's bind.
    fn free_port_range() -> u16 {
        (20_000u16..32_000)
            .step_by(usize::from(USB_PORT_COUNT) + 1)
            .find(|&base| {
                (base..=base + USB_PORT_COUNT)
                    .all(|p| std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, p)).is_ok())
            })
            .expect("a free port range")
    }

    fn port_of(listener: &std::net::TcpListener) -> u16 {
        listener.local_addr().unwrap().port()
    }

    #[test]
    fn a_second_profile_takes_the_next_port() {
        let _ports = PORTS.lock().unwrap_or_else(|e| e.into_inner());
        let base = free_port_range();
        let first = bind_phone_listener(base).expect("the usual port");
        assert_eq!(port_of(&first), base);
        let second = bind_phone_listener(base).expect("the next one");
        assert_eq!(port_of(&second), base + 1);
    }

    #[test]
    fn no_listener_when_every_profile_port_is_taken() {
        let _ports = PORTS.lock().unwrap_or_else(|e| e.into_inner());
        let base = free_port_range();
        let taken: Vec<_> = (0..USB_PORT_COUNT).map(|_| bind_phone_listener(base).expect("free")).collect();
        let mut ports: Vec<u16> = taken.iter().map(port_of).collect();
        ports.sort_unstable();
        assert_eq!(ports, (base..base + USB_PORT_COUNT).collect::<Vec<_>>());
        // A port outside the range would never be reached by the PC: none at all instead.
        assert!(bind_phone_listener(base).is_none());
    }

    #[test]
    fn port_zero_binds_any_free_port() {
        let _ports = PORTS.lock().unwrap_or_else(|e| e.into_inner());
        let listener = bind_phone_listener(0).expect("any port");
        assert_ne!(port_of(&listener), 0);
    }

    #[test]
    fn a_second_profile_is_paired_by_hand_once_one_is_paired() {
        let mut profiles = SerialProfiles::default();
        assert!(!profiles.another_is_paired(DEFAULT_USB_PORT), "nothing paired yet: pairing may start");
        profiles.paired.insert(DEFAULT_USB_PORT, DeviceId([1; 32]));
        assert!(!profiles.another_is_paired(DEFAULT_USB_PORT), "the paired profile itself");
        assert!(profiles.another_is_paired(DEFAULT_USB_PORT + 1), "the work profile next to it");
    }

    #[test]
    fn emulators_are_not_auto_paired() {
        assert!(!auto_pairs("emulator-5554"));
        assert!(!auto_pairs(" emulator-5556 "));
        assert!(auto_pairs("R58M123ABC"));
        assert!(auto_pairs("192.168.1.20:37099"));
        assert!(auto_pairs("adb-R58M123ABC-xyz._adb-tls-connect._tcp"));
    }

    #[test]
    fn a_plugged_in_phone_stays_while_wireless_debugging_shows_up_beside_it() {
        // #1272: Wi-Fi came on and adb also listed the phone over Wireless debugging.
        let active = ["R58M123ABC".to_owned()];
        let devices = nectarlink_adb::parse_devices_l(
            "List of devices attached\n\
             R58M123ABC device product:a24 model:SM_A245F transport_id:1\n\
             adb-R58M123ABC-xyz._adb-tls-connect._tcp device product:a24 model:SM_A245F transport_id:2\n",
        );
        assert!(gone_usb_serials(active.iter(), &devices).is_empty());
        // And when the wireless one goes again.
        let devices = nectarlink_adb::parse_devices_l("R58M123ABC device transport_id:1\n");
        assert!(gone_usb_serials(active.iter(), &devices).is_empty());
    }

    #[test]
    fn a_phone_unplugged_or_offline_is_gone() {
        let active = ["R58M123ABC".to_owned(), "emulator-5554".to_owned()];
        let unplugged = nectarlink_adb::parse_devices_l("emulator-5554 device transport_id:3\n");
        assert_eq!(gone_usb_serials(active.iter(), &unplugged), vec!["R58M123ABC".to_owned()]);
        let offline = nectarlink_adb::parse_devices_l("R58M123ABC offline\nemulator-5554 device\n");
        assert_eq!(gone_usb_serials(active.iter(), &offline), vec!["R58M123ABC".to_owned()]);
        let unauthorized = nectarlink_adb::parse_devices_l("R58M123ABC unauthorized\nemulator-5554 device\n");
        assert_eq!(gone_usb_serials(active.iter(), &unauthorized), vec!["R58M123ABC".to_owned()]);
    }

    /// A connected loopback TCP pair: (the relay's end, the far end).
    async fn tcp_pair() -> (TcpStream, TcpStream) {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let (near, far) = tokio::join!(TcpStream::connect(listener.local_addr().unwrap()), listener.accept());
        (near.unwrap(), far.unwrap().0)
    }

    /// How fast a tunnel carries datagrams each way, and in how many TCP reads
    /// they reach the far end. Opt-in:
    /// `cargo test --release -p nectarlink-core --lib usb::tests::relay_throughput -- --ignored --nocapture`.
    #[ignore = "benchmark"]
    #[tokio::test(flavor = "multi_thread")]
    async fn relay_throughput() {
        use std::sync::atomic::AtomicUsize;
        const DATAGRAMS: usize = 200_000;
        const SIZE: usize = 1400;
        // In flight at most: under the 64 KiB a UDP socket buffers by default on
        // Windows, so none is dropped (QUIC's congestion window does this for real).
        const WINDOW: usize = 32;
        let (near, mut far) = tcp_pair().await;
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let bridge = udp.local_addr().unwrap();
        let relay = tokio::spawn(relay_until_silent(
            near,
            udp,
            SocketAddr::from((Ipv4Addr::LOCALHOST, 9)),
            CancellationToken::new(),
            Duration::from_secs(3600),
        ));

        // UDP into the tunnel.
        let peer = Arc::new(UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap());
        let arrived = Arc::new(AtomicUsize::new(0));
        let start = Instant::now();
        let send = {
            let (peer, arrived) = (peer.clone(), arrived.clone());
            tokio::spawn(async move {
                let datagram = vec![7u8; SIZE];
                for sent in 0..DATAGRAMS {
                    while sent - arrived.load(Ordering::Relaxed) >= WINDOW {
                        tokio::task::yield_now().await;
                    }
                    peer.send_to(&datagram, bridge).await.unwrap();
                }
            })
        };
        let (mut reads, mut bytes) = (0usize, 0usize);
        let mut buf = vec![0u8; 1 << 20];
        while bytes < DATAGRAMS * (SIZE + 2) {
            let n = far.read(&mut buf).await.unwrap();
            assert!(n > 0);
            reads += 1;
            bytes += n;
            arrived.store(bytes / (SIZE + 2), Ordering::Relaxed);
        }
        let up = start.elapsed();
        send.await.unwrap();
        println!(
            "[BENCH] UDP to TCP: {DATAGRAMS} datagrams in {up:?} = {:.0} MiB/s, {:.1} datagrams per TCP read",
            (DATAGRAMS * SIZE) as f64 / up.as_secs_f64() / (1 << 20) as f64,
            DATAGRAMS as f64 / reads as f64,
        );

        // TCP into the tunnel, to the address the datagrams came from.
        let got = Arc::new(AtomicUsize::new(0));
        let start = Instant::now();
        let write = {
            let got = got.clone();
            tokio::spawn(async move {
                let mut frame = Vec::with_capacity(SIZE + 2);
                frame.extend_from_slice(&(SIZE as u16).to_be_bytes());
                frame.extend_from_slice(&[9u8; SIZE]);
                let mut chunk = Vec::new();
                let mut written = 0;
                while written < DATAGRAMS {
                    while written - got.load(Ordering::Relaxed) >= WINDOW / 2 {
                        tokio::task::yield_now().await;
                    }
                    chunk.clear();
                    let n = (WINDOW / 2).min(DATAGRAMS - written);
                    for _ in 0..n {
                        chunk.extend_from_slice(&frame);
                    }
                    far.write_all(&chunk).await.unwrap();
                    written += n;
                }
                far
            })
        };
        let mut buf = vec![0u8; 65536];
        let _ = tokio::time::timeout(Duration::from_secs(30), async {
            while got.load(Ordering::Relaxed) < DATAGRAMS {
                peer.recv_from(&mut buf).await.unwrap();
                got.fetch_add(1, Ordering::Relaxed);
            }
        })
        .await;
        let got = got.load(Ordering::Relaxed);
        let down = start.elapsed();
        println!(
            "[BENCH] TCP to UDP: {got} of {DATAGRAMS} datagrams in {down:?} = {:.0} MiB/s",
            (got * SIZE) as f64 / down.as_secs_f64() / (1 << 20) as f64
        );
        write.abort();
        relay.abort();
    }

    #[tokio::test]
    async fn a_tunnel_whose_far_end_stops_answering_is_closed() {
        let (near, _silent_far_end) = tcp_pair().await;
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let bridge = udp.local_addr().unwrap();
        let relay = tokio::spawn(relay_until_silent(
            near,
            udp,
            SocketAddr::from((Ipv4Addr::LOCALHOST, 9)),
            CancellationToken::new(),
            Duration::from_millis(300),
        ));

        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        sender.send_to(b"ping", bridge).await.unwrap();

        tokio::time::timeout(Duration::from_secs(5), relay)
            .await
            .expect("the silent tunnel should have been closed")
            .unwrap();
    }

    #[tokio::test]
    async fn a_tunnel_stuck_writing_after_its_last_answer_is_closed() {
        let (near, mut far) = tcp_pair().await;
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let bridge = udp.local_addr().unwrap();
        // Answers need somewhere to go: Windows reports a closed port on the socket itself.
        let sink = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let relay = tokio::spawn(relay_until_silent(
            near,
            udp,
            sink.local_addr().unwrap(),
            CancellationToken::new(),
            Duration::from_millis(600),
        ));

        // The far end stops reading, so the relay's writes fill the socket and block.
        // (Under 9 KiB: macOS refuses larger datagrams by default.)
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let frame = vec![0u8; 8 * 1024];
        let flood = tokio::spawn(async move {
            loop {
                let _ = sender.send_to(&frame, bridge).await;
                tokio::task::yield_now().await;
            }
        });
        // It keeps answering while that happens, so the tunnel isn't silent yet. Its
        // last word lands while the relay is stuck in a write.
        for _ in 0..8 {
            far.write_all(&[0, 1, 7]).await.unwrap();
            tokio::time::sleep(Duration::from_millis(200)).await;
        }

        let closed = tokio::time::timeout(Duration::from_secs(5), relay).await;
        flood.abort();
        closed.expect("a tunnel stuck writing should have been closed").unwrap();
    }

    #[tokio::test]
    async fn a_tunnel_that_keeps_answering_stays_open() {
        let (near, mut far) = tcp_pair().await;
        // The far end answers every frame with a frame.
        tokio::spawn(async move {
            let mut len = [0u8; 2];
            while far.read_exact(&mut len).await.is_ok() {
                let mut body = vec![0u8; u16::from_be_bytes(len) as usize];
                if far.read_exact(&mut body).await.is_err() || far.write_all(&[0, 1, 7]).await.is_err() {
                    return;
                }
            }
        });
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let bridge = udp.local_addr().unwrap();
        let mut relay = tokio::spawn(relay_until_silent(
            near,
            udp,
            SocketAddr::from((Ipv4Addr::LOCALHOST, 9)),
            CancellationToken::new(),
            Duration::from_millis(300),
        ));

        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let sending = async {
            for _ in 0..15 {
                sender.send_to(b"ping", bridge).await.unwrap();
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        sending.await;
        assert!(
            tokio::time::timeout(Duration::from_millis(50), &mut relay).await.is_err(),
            "a tunnel that is being answered must not be closed"
        );
        relay.abort();
    }

    /// The PC's tunnel probe dials through the bridge from a socket of its own and closes
    /// it, and the phone's last word to the probe comes back after that. Windows reports
    /// the closed port on the bridge's next receive; the tunnel stays up for the dial that
    /// comes next.
    #[tokio::test]
    async fn a_tunnel_outlives_an_answer_to_a_socket_that_closed() {
        let (near, mut far) = tcp_pair().await;
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let bridge = udp.local_addr().unwrap();
        let mut relay = tokio::spawn(relay_until_silent(
            near,
            udp,
            SocketAddr::from((Ipv4Addr::LOCALHOST, 9)),
            CancellationToken::new(),
            Duration::from_secs(30),
        ));
        async fn read_frame(far: &mut TcpStream) -> Vec<u8> {
            let mut len = [0u8; 2];
            far.read_exact(&mut len).await.unwrap();
            let mut body = vec![0u8; u16::from_be_bytes(len) as usize];
            far.read_exact(&mut body).await.unwrap();
            body
        }

        let probe = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        probe.send_to(b"probe", bridge).await.unwrap();
        assert_eq!(read_frame(&mut far).await, b"probe");
        drop(probe);
        // The answer goes to the probe's port, closed by now.
        far.write_all(&[0, 4]).await.unwrap();
        far.write_all(b"late").await.unwrap();
        // Room for the closed port to be reported, if it is.
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(
            tokio::time::timeout(Duration::from_millis(10), &mut relay).await.is_err(),
            "the tunnel closed over an answer to a socket that had closed"
        );

        let dial = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        dial.send_to(b"dial", bridge).await.unwrap();
        let carried = tokio::time::timeout(Duration::from_secs(5), read_frame(&mut far)).await;
        assert_eq!(carried.expect("the next dial goes through"), b"dial");
        far.write_all(&[0, 2]).await.unwrap();
        far.write_all(b"ok").await.unwrap();
        let mut buf = [0u8; 16];
        let (n, _) = tokio::time::timeout(Duration::from_secs(5), dial.recv_from(&mut buf))
            .await
            .expect("the answer reaches the dial")
            .unwrap();
        assert_eq!(&buf[..n], b"ok");
        relay.abort();
    }

    #[tokio::test]
    async fn usb_poke_wakes_adb_retry_sleep_immediately() {
        let cancel = CancellationToken::new();
        let poke = tokio::sync::Notify::new();
        poke.notify_one();
        let woke = tokio::time::timeout(
            Duration::from_millis(200),
            wait_retry_or_poke(&cancel, &poke, Duration::from_secs(30)),
        )
        .await
        .expect("poke must wake retry sleep without waiting the full delay");
        assert!(woke);

        cancel.cancel();
        assert!(!wait_retry_or_poke(&cancel, &poke, Duration::from_secs(30)).await);
    }
}
