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

/// How long a PC looks through the phones its adb lists.
const LOOK_LIMIT: Duration = Duration::from_secs(20);
/// How long the phone waits for that PC's answer.
const ANSWER_LIMIT: Duration = Duration::from_secs(25);

/// The phone's side: whether `session`'s PC has debugging access to this phone right now.
/// `false` when it doesn't, when it can't show it (an older PC), and while no computer
/// could be reaching this phone through adb at all.
pub(crate) async fn ask(shared: &Shared, session: &Session) -> Result<bool> {
    let pc = session.peer;
    if !shared.offers(&pc, capabilities::ADB_PROOF).unwrap_or(false)
        || !shared.platform.adb_may_be_connected()
    {
        return Ok(false);
    }
    let nonce = crate::usb::new_nonce();
    let env = Envelope::new(types::ADB_PROVE, &AdbProve { nonce: nonce.clone() })?;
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
            if hand_back(shared, session, adb_addr, &request.nonce).await {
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

/// Hands `nonce` back through the shell of whichever phone in adb is `session`'s. The one
/// known to be it goes first; another phone's app answers with another ID, and is passed by.
#[cfg(feature = "adb")]
async fn hand_back(shared: &Shared, session: &Session, adb_addr: SocketAddr, nonce: &str) -> bool {
    let phone = session.peer;
    let known = shared
        .usb_serials
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&phone)
        .map(|(serial, _, _)| serial.clone());
    let ips: Vec<IpAddr> = session.remote_ip_addrs().into_iter().map(|a| a.ip()).collect();
    let look = async {
        let Ok(devices) = nectarlink_adb::list_devices(adb_addr).await else { return false };
        let serials = devices
            .into_iter()
            .filter(|d| d.is_online() && nectarlink_adb::is_serial_allowed(&d.serial))
            .map(|d| d.serial)
            .collect();
        for serial in likely_first(serials, known.as_deref(), &ips) {
            if crate::usb::hand_nonce(adb_addr, &serial, &shared.id, nonce, phone).await {
                return true;
            }
        }
        false
    };
    tokio::time::timeout(LOOK_LIMIT, look).await.unwrap_or(false)
}

/// `serials` with the one `known` to be the phone first, then those at one of its addresses.
#[cfg(feature = "adb")]
pub(crate) fn likely_first(mut serials: Vec<String>, known: Option<&str>, ips: &[IpAddr]) -> Vec<String> {
    serials.sort_by_key(|serial| place(serial, known, ips));
    serials
}

/// Where `serial` comes in that order; the lowest is asked first.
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
        let serials = ["other", "192.168.1.99:5555", "192.168.1.40:5555", "PIXEL9"].map(str::to_owned);
        let ip: IpAddr = "192.168.1.40".parse().unwrap();
        assert_eq!(
            likely_first(serials.to_vec(), Some("PIXEL9"), &[ip]),
            ["PIXEL9", "192.168.1.40:5555", "other", "192.168.1.99:5555"]
        );
        assert_eq!(likely_first(serials.to_vec(), None, &[]), serials);
    }
}
