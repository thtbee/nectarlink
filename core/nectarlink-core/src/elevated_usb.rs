// SPDX-License-Identifier: MPL-2.0
//! Elevated over adb (`docs/protocol/elevated-usb.md`).
//!
//! Elevated runs a small helper on the phone as Android's shell user. The
//! phone normally starts it through its own wireless debugging; a phone
//! plugged into a PC with USB debugging allowed (or reached via wireless
//! `adb connect` while keeping its session on Wi-Fi) can instead ask the PC
//! to start it, the way scrcpy starts its server. The PC only runs the app's
//! own helper and the app's own grants (checked in [`ElevatedUsbStart::is_valid`]),
//! and only on the phone that asked, over that phone's own verified adb
//! connection. The helper runs as long as the PC holds its adb shell: until
//! the phone asks again, the adb connection ends, or the node stops.

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use nectarlink_protocol::{
    DeviceId, Envelope, ErrorCode,
    messages::{ElevatedUsbReady, ElevatedUsbStart, elevated, types},
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

use crate::{
    error::{Error, Result},
    node::Shared,
    session::Session,
};

/// How long one grant may take.
const GRANT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the helper may take to say it's listening.
const READY_TIMEOUT: Duration = Duration::from_secs(15);

/// The phone's side: asks `session`'s PC to start this phone's helper and
/// returns the port it listens on.
pub(crate) async fn start(session: &Session, request: ElevatedUsbStart) -> Result<u16> {
    if !request.is_valid() {
        return Err(Error::Protocol("invalid Elevated over USB request".into()));
    }
    let env = Envelope::new(types::ELEVATED_USB_START, &request)?;
    let reply = session.request(env, READY_TIMEOUT + GRANT_TIMEOUT * elevated::MAX_GRANTS as u32).await?;
    let ready: ElevatedUsbReady = reply.expect_body(types::ELEVATED_USB_READY)?;
    Ok(ready.port)
}

/// How the PC reaches a phone through adb to launch its Elevated helper.
enum AdbTarget {
    Usb { serial: String, adb_addr: SocketAddr, bridge_port: u16 },
    Wireless { serial: String, adb_addr: SocketAddr },
}

impl AdbTarget {
    fn serial(&self) -> &str {
        match self {
            Self::Usb { serial, .. } | Self::Wireless { serial, .. } => serial,
        }
    }

    fn adb_addr(&self) -> SocketAddr {
        match self {
            Self::Usb { adb_addr, .. } | Self::Wireless { adb_addr, .. } => *adb_addr,
        }
    }

    fn still_active(&self, shared: &Shared, peer: DeviceId) -> bool {
        if shared.cancel.is_cancelled() {
            return false;
        }
        match self {
            Self::Usb { serial, adb_addr, bridge_port } => shared
                .usb_serials
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&peer)
                .is_some_and(|(s, a, p)| s == serial && *a == *adb_addr && *p == *bridge_port),
            Self::Wireless { serial, adb_addr } => shared
                .wireless_adb_serials
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(serial)
                .is_some_and(|a| *a == *adb_addr),
        }
    }
}

/// Puts wireless adb serials whose IP matches the requesting session's direct
/// IP first so a multi-phone workstation probes the right phone right away.
fn order_wireless_candidates(
    mut candidates: Vec<(String, SocketAddr)>,
    peer_ips: &[IpAddr],
) -> Vec<(String, SocketAddr)> {
    candidates.sort_by_key(|(serial, _)| {
        let matches_ip = serial.parse::<SocketAddr>().is_ok_and(|addr| peer_ips.contains(&addr.ip()));
        !matches_ip
    });
    candidates
}

/// Without adb there's no way to a phone: refused, as by a PC that has it off.
#[cfg(not(feature = "adb"))]
pub(crate) async fn handle(_: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    if env.t != types::ELEVATED_USB_START {
        return Ok(false);
    }
    let refusal = Envelope::error(ErrorCode::Unsupported, "this device doesn't start Elevated over USB");
    session.send(refusal.reply_to(env.id)).await?;
    Ok(true)
}

/// The PC's side of `elevated.usb.start`.
#[cfg(feature = "adb")]
pub(crate) async fn handle(shared: &Arc<Shared>, session: &Arc<Session>, env: &Envelope) -> Result<bool> {
    if env.t != types::ELEVATED_USB_START {
        return Ok(false);
    }
    let peer = session.peer;
    let request: ElevatedUsbStart = env.body()?;
    let usb = shared
        .usb_serials
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&peer)
        .cloned()
        .filter(|(_, _, port)| session.uses_usb_bridge_port(*port));
    let wireless = if usb.is_none() {
        shared
            .wireless_adb_serials
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(s, a)| (s.clone(), *a))
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let refusal = if !request.is_valid() {
        Some(Envelope::error(ErrorCode::BadMessage, "invalid Elevated over USB request"))
    } else if !shared.we_offer(elevated::USB) {
        Some(Envelope::error(ErrorCode::Unsupported, "this PC doesn't start Elevated over USB"))
    } else if usb.is_none() && wireless.is_empty() {
        Some(Envelope::error(ErrorCode::Unsupported, "this phone isn't connected to this PC over USB"))
    } else {
        None
    };
    if let Some(refusal) = refusal {
        session.send(refusal.reply_to(env.id)).await?;
        return Ok(true);
    }
    let peer_ips: Vec<IpAddr> = session.remote_ip_addrs().into_iter().map(|a| a.ip()).collect();
    let target = if let Some((serial, adb_addr, bridge_port)) = usb {
        Some(AdbTarget::Usb { serial, adb_addr, bridge_port })
    } else {
        let ordered = order_wireless_candidates(wireless, &peer_ips);
        let mut matched = None;
        for (serial, adb_addr) in ordered {
            if crate::usb::verify_adb_peer(adb_addr, &serial, &shared.id, peer).await {
                matched = Some(AdbTarget::Wireless { serial, adb_addr });
                break;
            }
        }
        matched
    };
    let reply = match target {
        Some(target) => match launch(shared, peer, target, &request).await {
            Ok(port) => Envelope::new(types::ELEVATED_USB_READY, &ElevatedUsbReady { port })
                .unwrap_or_else(|_| Envelope::error(ErrorCode::Internal, "can't answer")),
            Err(reason) => {
                tracing::info!(peer = %peer.short(), reason, "couldn't start Elevated over adb");
                Envelope::error(ErrorCode::Internal, reason)
            }
        },
        None => {
            tracing::info!(peer = %peer.short(), "no verified wireless adb match for Elevated request");
            Envelope::error(
                ErrorCode::Unsupported,
                "this phone isn't connected to this PC over USB or wireless adb",
            )
        }
    };
    session.send(reply.reply_to(env.id)).await?;
    Ok(true)
}

/// Runs the grants, then starts the helper and keeps its shell open in a task
/// stored for `peer`. Returns the helper's port.
#[cfg(feature = "adb")]
async fn launch(
    shared: &Arc<Shared>,
    peer: DeviceId,
    target: AdbTarget,
    request: &ElevatedUsbStart,
) -> std::result::Result<u16, String> {
    let adb_addr = target.adb_addr();
    let serial = target.serial();
    for grant in &request.grants {
        run_to_end(adb_addr, serial, grant).await?;
    }
    let command = helper_command(&request.apk, &request.token);
    let stream = nectarlink_adb::shell(adb_addr, serial, &command).await.map_err(|e| e.to_string())?;
    let mut output = BufReader::new(stream);
    let mut first = String::new();
    tokio::time::timeout(READY_TIMEOUT, (&mut output).take(4096).read_line(&mut first))
        .await
        .map_err(|_| "the helper didn't start in time".to_owned())?
        .map_err(|e| e.to_string())?;
    let port = parse_ready(&first).ok_or_else(|| format!("the helper said {:?}", first.trim()))?;
    // Holding the shell keeps the helper running; its output is only drained.
    let keep = tokio::spawn(async move {
        let mut sink = [0u8; 1024];
        while matches!(output.read(&mut sink).await, Ok(n) if n > 0) {}
    });
    if !target.still_active(shared, peer) {
        keep.abort();
        return Err("the adb connection ended".into());
    }
    if let Some((_, old)) =
        shared.usb_helpers.lock().unwrap_or_else(|e| e.into_inner()).insert(peer, (serial.to_owned(), keep))
    {
        old.abort();
    }
    Ok(port)
}

/// Runs a short command and waits for it to finish.
#[cfg(feature = "adb")]
async fn run_to_end(adb_addr: SocketAddr, serial: &str, command: &str) -> std::result::Result<(), String> {
    let mut stream = nectarlink_adb::shell(adb_addr, serial, command).await.map_err(|e| e.to_string())?;
    tokio::time::timeout(GRANT_TIMEOUT, tokio::io::copy(&mut stream, &mut tokio::io::sink()))
        .await
        .map_err(|_| format!("{command:?} didn't finish"))?
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// The shell command that starts the helper (both parts already checked).
fn helper_command(apk: &str, token: &str) -> String {
    format!("CLASSPATH={apk} app_process /system/bin {} {token}", elevated::HELPER_CLASS)
}

/// The port from the helper's first line, `ready <port>`.
fn parse_ready(line: &str) -> Option<u16> {
    line.strip_suffix('\n')?.trim().strip_prefix("ready ")?.parse().ok().filter(|p| *p > 0)
}

/// Stops any helper started on `serial` (that adb connection ended).
pub(crate) fn stop_for_serial(shared: &Shared, serial: &str) {
    let mut helpers = shared.usb_helpers.lock().unwrap_or_else(|e| e.into_inner());
    helpers.retain(|_, (s, helper)| {
        if s == serial {
            helper.abort();
            false
        } else {
            true
        }
    });
}

/// Stops the helper started over adb for `peer` (it was unpaired).
pub(crate) fn stop_for_peer(shared: &Shared, peer: &DeviceId) {
    if let Some((_, helper)) = shared.usb_helpers.lock().unwrap_or_else(|e| e.into_inner()).remove(peer) {
        helper.abort();
    }
}

/// Stops every helper started over adb (the node is stopping).
pub(crate) fn stop_all(shared: &Shared) {
    for (_, (_, helper)) in shared.usb_helpers.lock().unwrap_or_else(|e| e.into_inner()).drain() {
        helper.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helper_command_and_its_answer() {
        assert_eq!(
            helper_command("/data/app/~~a==/app.nectarlink-b==/base.apk", "00ff"),
            "CLASSPATH=/data/app/~~a==/app.nectarlink-b==/base.apk app_process /system/bin \
             app.nectarlink.android.elevated.InputServer 00ff"
        );
        assert_eq!(parse_ready("ready 41234\n"), Some(41234));
        assert_eq!(parse_ready("ready 41234"), None);
        assert_eq!(parse_ready("ready 41234\r\n"), Some(41234));
        assert_eq!(parse_ready("ready 0\n"), None);
        assert_eq!(parse_ready("can't listen: denied"), None);
        assert_eq!(parse_ready(""), None);
    }

    #[test]
    fn wireless_candidates_put_matching_session_ip_first() {
        let adb: SocketAddr = "127.0.0.1:5037".parse().unwrap();
        let peer_ip: IpAddr = "192.168.1.40".parse().unwrap();
        let ordered = order_wireless_candidates(
            vec![
                ("192.168.1.99:5555".to_owned(), adb),
                ("adb-phone._adb-tls-connect._tcp".to_owned(), adb),
                ("192.168.1.40:5555".to_owned(), adb),
            ],
            &[peer_ip],
        );
        assert_eq!(ordered[0].0, "192.168.1.40:5555");
    }
}
