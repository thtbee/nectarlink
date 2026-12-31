// SPDX-License-Identifier: MPL-2.0

use super::*;

/// Builds this device's hello for `peer`, a paired device, from the shared local state.
pub(crate) fn local_hello(shared: &Shared, peer: &DeviceId) -> Hello {
    #[allow(unused_mut, reason = "only tests change it")]
    let mut caps = shared.capabilities_for(peer);
    let local = shared.local.read().unwrap_or_else(|e| e.into_inner());
    #[cfg(feature = "test-support")]
    if shared.sleep.says_as_0_1_7.load(Ordering::Relaxed) {
        caps.retain(|c| c != nectarlink_protocol::capabilities::PRESENCE_KNOWS_SLEEP);
    }
    Hello {
        proto: PROTOCOL_VERSION,
        min: MIN_PROTOCOL_VERSION,
        app: local.app_version.clone(),
        device: local.device.clone(),
        caps,
        power: local.power,
        // Public (LocalSend announces it), and only told to paired devices.
        localsend: Some(shared.localsend.fingerprint().to_owned()),
        account: local.account_for(peer),
        computer: local.computer_for(peer),
    }
}

/// Runs the dialer side of the handshake on a fresh connection. `takes` looks at the
/// other device's hello; the session isn't made when it refuses.
pub(crate) async fn handshake_dialer(
    conn: &Connection,
    hello: &Hello,
    takes: impl FnOnce(&Hello) -> Result<()>,
) -> Result<(SendStream, RecvStream, Hello)> {
    let run = async {
        let (mut send, mut recv) = conn.open_bi().await.map_err(crate::error::net)?;
        write_frame(&mut send, &Envelope::new(types::HELLO, hello)?.to_cbor()).await?;
        let remote = read_hello(&mut recv).await?;
        check_versions(conn, &mut send, hello, &remote).await?;
        takes(&remote)?;
        Ok((send, recv, remote))
    };
    tokio::time::timeout(HANDSHAKE_TIMEOUT, run).await.map_err(|_| Error::Timeout)?
}

/// Runs the listener side of the handshake on an accepted connection. When `takes`
/// refuses the other device's hello, this device doesn't greet back, so that one never
/// shows it online.
pub(crate) async fn handshake_listener(
    conn: &Connection,
    hello: &Hello,
    takes: impl FnOnce(&Hello) -> Result<()>,
) -> Result<(SendStream, RecvStream, Hello)> {
    let run = async {
        let (mut send, mut recv) = conn.accept_bi().await.map_err(crate::error::net)?;
        let remote = read_hello(&mut recv).await?;
        check_versions(conn, &mut send, hello, &remote).await?;
        takes(&remote)?;
        write_frame(&mut send, &Envelope::new(types::HELLO, hello)?.to_cbor()).await?;
        Ok((send, recv, remote))
    };
    tokio::time::timeout(HANDSHAKE_TIMEOUT, run).await.map_err(|_| Error::Timeout)?
}

async fn read_hello(recv: &mut RecvStream) -> Result<Hello> {
    let frame = read_frame(recv).await?.ok_or(Error::Offline)?;
    Ok(Envelope::from_cbor(&frame)?.expect_body(types::HELLO)?)
}

async fn check_versions(
    conn: &Connection,
    send: &mut SendStream,
    local: &Hello,
    remote: &Hello,
) -> Result<()> {
    if negotiate_version((local.proto, local.min), (remote.proto, remote.min)).is_some() {
        return Ok(());
    }
    // Tell the peer why before closing; best effort.
    let msg = format!("protocol {} is not compatible with {}", remote.proto, local.proto);
    let _ = write_frame(send, &Envelope::error(ErrorCode::VersionTooOld, msg).to_cbor()).await;
    let side = if remote.proto < local.min { Side::Remote } else { Side::Local };
    conn.close(VarInt::from_u32(ErrorCode::VersionTooOld.close_code()), b"version");
    Err(Error::VersionTooOld { side })
}
