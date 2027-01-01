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

#[cfg(feature = "adb")]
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
/// A side that gets frames and has none to send answers with an empty one after
/// this part of the limit. Each device picks its own way to send: with Wi-Fi up
/// too, the phone's packets could take the cable and the PC's the Wi-Fi, and the
/// phone closed the "silent" cable, and the session with it, every minute (#1692).
const TUNNEL_ANSWERS_PER_LIMIT: u32 = 4;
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

/// A fresh nonce for one tunnel (or one [`crate::adb_proof`]), as lowercase hex.
pub(crate) fn new_nonce() -> String {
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

/// What a phone answers a PC's probe through adb.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbProbeAnswer {
    /// Its device ID.
    pub phone: String,
    /// Its signature on the PC's ID and the nonce, as lowercase hex.
    pub signature: String,
}

#[cfg(feature = "adb")]
mod adb;
#[cfg(feature = "adb")]
mod phone;
mod signature;
mod tunnel;
#[cfg(feature = "adb")]
mod workers;

#[cfg(feature = "adb")]
pub(crate) use adb::*;
#[cfg(feature = "adb")]
pub use phone::{AdbLook, AdbPairing, AdbPhone, ForwardOwner, ProvedAdb};
#[cfg(feature = "adb")]
pub(crate) use phone::{connect_again, find_phone, forward_owner, other_way, pair_phone};
pub(crate) use signature::sign_probe;
pub(crate) use tunnel::*;
#[cfg(feature = "adb")]
pub(crate) use workers::*;

#[cfg(all(test, feature = "adb"))]
mod tests;
