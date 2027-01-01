// SPDX-License-Identifier: MPL-2.0
//! A PC shows a paired phone that it has debugging access to it over adb
//! (`docs/protocol/elevated-usb.md` §4), when the phone asks.
//!
//! The phone makes a one-time code and sends it to that PC alone, over the PC's own
//! session. The PC hands the code back through this phone's shell, which only a computer
//! the phone's debugging lets in can use: `content query` to the app's provider, the way
//! a USB tunnel's nonce travels ([`crate::usb::UsbNonces`]). The provider answers only the
//! shell or root, by the caller's UID. A code that comes back that way, made out to that
//! PC's own ID, is the proof; what the PC says about itself isn't.

#[cfg(feature = "adb")]
use std::collections::HashSet;
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};

use nectarlink_protocol::{
    Envelope, ErrorCode, capabilities,
    messages::{AdbProve, types},
};

use crate::{error::Result, node::Shared, session::Session};

/// How long a PC looks through the phones its adb lists, and for one it lost.
#[cfg(feature = "adb")]
const LOOK_LIMIT: Duration = Duration::from_secs(30);
/// How long it waits for an adb server that's starting, or a phone that's offline in it only
/// for a moment: adb was just started, or the phone changed networks.
#[cfg(feature = "adb")]
const SETTLE_LIMIT: Duration = Duration::from_secs(3);
/// How long the phone waits for that PC's answer.
const ANSWER_LIMIT: Duration = Duration::from_secs(35);

/// The phone's side: whether `session`'s PC has debugging access to this phone right now.
/// `false` when it doesn't, when it can't show it (an older PC), and while no computer
/// could be reaching this phone through adb at all. `port`: where this phone's Wireless
/// debugging listens, for a PC whose adb lost it.
pub(crate) async fn ask(shared: &Shared, session: &Session, port: Option<u16>) -> Result<bool> {
    let pc = session.peer;
    if !shared.offers(&pc, capabilities::ADB_PROOF).unwrap_or(false)
        || !shared.platform.adb_may_be_connected()
    {
        return Ok(false);
    }
    let nonce = crate::usb::new_nonce();
    let env = Envelope::new(types::ADB_PROVE, &AdbProve { nonce: nonce.clone(), port })?;
    let answer = session.request(env, ANSWER_LIMIT).await?;
    // Only the code that came through the shell counts, whatever the PC answered.
    let proved = shared.usb_nonces.take(&pc, &nonce, Instant::now());
    if !proved {
        let said = answer.expect(types::OK);
        tracing::debug!(peer = %pc.short(), ?said, "a PC didn't show debugging access to this phone");
    }
    Ok(proved && shared.platform.adb_may_be_connected())
}

/// Without adb there's no way to a phone: refused, as by a PC that has it off.
#[cfg(not(feature = "adb"))]
pub(crate) async fn handle(_: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    if env.t != types::ADB_PROVE {
        return Ok(false);
    }
    let refusal = Envelope::error(ErrorCode::Unsupported, "this device doesn't use adb");
    session.send(refusal.reply_to(env.id)).await?;
    Ok(true)
}

/// The PC's side of `adb.prove`.
#[cfg(feature = "adb")]
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    if env.t != types::ADB_PROVE {
        return Ok(false);
    }
    let request: AdbProve = env.body()?;
    let reply = match shared.adb_server {
        _ if !request.is_valid() => Envelope::error(ErrorCode::BadMessage, "invalid adb code"),
        Some(adb_addr) if shared.we_offer(capabilities::ADB_PROOF) => {
            if hand_back(shared, session, adb_addr, &request).await {
                Envelope::empty(types::OK)
            } else {
                Envelope::error(ErrorCode::Unsupported, "this PC's adb doesn't reach this phone")
            }
        }
        _ => Envelope::error(ErrorCode::Unsupported, "this PC doesn't use adb"),
    };
    session.send(reply.reply_to(env.id)).await?;
    Ok(true)
}

/// Hands the phone's nonce back through its shell: over adb's connection to it, or over a new
/// one when adb has none ([`crate::usb::connect_again`]).
#[cfg(feature = "adb")]
async fn hand_back(shared: &Shared, session: &Session, server: SocketAddr, request: &AdbProve) -> bool {
    let phone = session.peer;
    let look = async {
        let began = Instant::now();
        let mut asked = HashSet::new();
        loop {
            let devices = nectarlink_adb::list_devices(server).await;
            let on_its_way = match &devices {
                Ok(devices) => devices.iter().any(|d| is_settling(&d.state)),
                Err(_) => true,
            };
            let devices = devices.unwrap_or_default();
            if hand_to_listed(shared, session, server, &request.nonce, devices, &mut asked).await {
                return true;
            }
            if !on_its_way || began.elapsed() >= SETTLE_LIMIT {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        match crate::usb::connect_again(shared, server, phone, request.port).await {
            Some(found) => {
                let over = Some(found.transport);
                crate::usb::hand_nonce(server, &found.serial, over, &shared.id, &request.nonce, phone).await
            }
            None => false,
        }
    };
    let reached = tokio::time::timeout(LOOK_LIMIT, look).await.unwrap_or(false);
    if reached {
        let _ = shared.store.note_adb_reached(&phone);
    }
    reached
}

/// Whether a device in this state can be online in a moment.
#[cfg(feature = "adb")]
fn is_settling(state: &str) -> bool {
    matches!(state, "offline" | "connecting" | "authorizing")
}

/// Hands `nonce` back through the shell of whichever phone in adb is `session`'s. The one
/// known to be it goes first; another phone's app answers with another ID, and is passed by.
/// `asked`: the connections that had their turn.
#[cfg(feature = "adb")]
async fn hand_to_listed(
    shared: &Shared,
    session: &Session,
    server: SocketAddr,
    nonce: &str,
    mut devices: Vec<nectarlink_adb::AdbDevice>,
    asked: &mut HashSet<(String, Option<u64>)>,
) -> bool {
    let phone = session.peer;
    let known = shared
        .usb_serials
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&phone)
        .map(|(serial, _, _)| serial.clone());
    let ips: Vec<IpAddr> = session.remote_ip_addrs().into_iter().map(|a| a.ip()).collect();
    devices.retain(|d| d.is_online() && nectarlink_adb::is_serial_allowed(&d.serial));
    devices.sort_by_key(|d| place(&d.serial, known.as_deref(), &ips));
    for device in devices {
        let transport = device.transport();
        if asked.insert((device.serial.clone(), transport))
            && crate::usb::hand_nonce(server, &device.serial, transport, &shared.id, nonce, phone).await
        {
            return true;
        }
    }
    false
}

/// Where `serial` comes among adb's devices: the one `known` to be the phone first, then those
/// at one of its addresses. The lowest is asked first.
pub(crate) fn place(serial: &str, known: Option<&str>, ips: &[IpAddr]) -> u8 {
    if known == Some(serial) {
        0
    } else if serial.parse::<SocketAddr>().is_ok_and(|addr| ips.contains(&addr.ip())) {
        1
    } else {
        2
    }
}

#[cfg(all(test, feature = "adb"))]
mod tests {
    use super::*;

    #[test]
    fn the_phone_on_the_cable_is_asked_first_then_the_one_at_its_address() {
        let mut serials = ["other", "192.168.1.99:5555", "192.168.1.40:5555", "PIXEL9"];
        let ip: IpAddr = "192.168.1.40".parse().unwrap();
        serials.sort_by_key(|serial| place(serial, Some("PIXEL9"), &[ip]));
        assert_eq!(serials, ["PIXEL9", "192.168.1.40:5555", "other", "192.168.1.99:5555"]);
        let before = serials;
        serials.sort_by_key(|serial| place(serial, None, &[]));
        assert_eq!(serials, before);
    }
}
