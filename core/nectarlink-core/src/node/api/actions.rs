// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Node {
    // ---- Actions (docs/protocol/actions.md) ----

    /// Locks or sleeps a paired PC.
    pub async fn pc_power(&self, peer: DeviceId, action: crate::PowerAction) -> Result<()> {
        let session = self.connected(&peer)?;
        crate::actions::pc_power(&self.shared, &session, action).await
    }

    /// Sets this PC's Wake-on-LAN adapter addresses (`pc.wake_info`) and sends
    /// them to every connected phone when they changed.
    pub async fn set_wake_info(&self, info: nectarlink_protocol::messages::PcWakeInfo) {
        let prev = self.shared.wake_info.get();
        let clean = self.shared.wake_info.set(info);
        if prev.as_ref() != Some(&clean) {
            for session in self.shared.live_sessions() {
                crate::actions::send_wake_info(&self.shared, &session).await;
            }
        }
    }

    /// Returns the stored Wake-on-LAN addresses for a paired PC, if any.
    pub fn wake_info(&self, peer: DeviceId) -> Result<Option<nectarlink_protocol::messages::PcWakeInfo>> {
        Ok(self.shared.store.get_peer(&peer)?.ok_or(Error::NotPaired)?.wake_info)
    }

    /// Sends Wake-on-LAN magic packets for a paired PC over UDP to its stored
    /// subnet broadcasts and `255.255.255.255` on ports 9 and 7, repeated a
    /// few times over ~2 s.
    pub async fn wake(&self, peer: DeviceId) -> Result<()> {
        self.wake_on(peer, None).await
    }

    /// [`Self::wake`], with each packet also sent on Android network
    /// `network` (`Network.getNetworkHandle()` of the phone's Wi-Fi or
    /// Ethernet), so it reaches the LAN when a VPN or mobile data is the
    /// default network.
    pub async fn wake_on(&self, peer: DeviceId, network: Option<u64>) -> Result<()> {
        crate::actions::wake(
            &self.shared,
            &peer,
            network,
            nectarlink_protocol::messages::wake::DEFAULT_PORTS,
            &[],
            4,
            Duration::from_millis(650),
        )
        .await
    }

    /// Sends Wake-on-LAN magic packets for a paired PC on custom UDP ports and
    /// additional target IPv4 addresses (used by tests).
    pub async fn wake_on_ports(
        &self,
        peer: DeviceId,
        ports: &[u16],
        extra_targets: &[std::net::Ipv4Addr],
    ) -> Result<()> {
        crate::actions::wake(&self.shared, &peer, None, ports, extra_targets, 2, Duration::from_millis(40))
            .await
    }

    /// Asks a connected paired peer on the target LAN to broadcast a Wake-on-LAN
    /// magic packet for `mac` (`wake.relay`).
    pub async fn wake_via_relay(
        &self,
        relay_peer: &DeviceId,
        mac: [u8; 6],
        broadcast: Option<std::net::Ipv4Addr>,
    ) -> Result<()> {
        let session = self.connected(relay_peer)?;
        let env = Envelope::new(
            types::WAKE_RELAY,
            &nectarlink_protocol::messages::WakeRelay { mac, broadcast: broadcast.map(|b| b.to_string()) },
        )?;
        session.request(env, REQUEST_TIMEOUT).await?.expect(types::OK)?;
        Ok(())
    }

    /// Sends a low-latency PCM audio frame (`audio.pcm`) to a connected paired device.
    /// Single sub-MTU frames (`<= 960` bytes) use a zero-HOL-blocking QUIC datagram;
    /// larger frames are sent intact as an `AUDIO_PCM` envelope so frame boundaries
    /// are never fragmented or partially lost.
    pub async fn send_pc_audio_pcm(
        &self,
        peer: &DeviceId,
        sample_rate: u32,
        channels: u8,
        pcm: Vec<u8>,
    ) -> Result<()> {
        if pcm.is_empty() {
            return Ok(());
        }
        if !self.shared.toggle_on(peer, crate::media::TOGGLE) {
            return Err(Error::Denied);
        }
        let session = self.connected(peer)?;
        if pcm.len() <= 960
            && session.conn.max_datagram_size().is_some_and(|max_dgram| 10 + pcm.len() <= max_dgram)
        {
            let mut pkt = Vec::with_capacity(10 + pcm.len());
            pkt.extend_from_slice(b"NLPA");
            pkt.extend_from_slice(&sample_rate.to_le_bytes());
            pkt.push(channels);
            pkt.push(0);
            pkt.extend_from_slice(&pcm);
            if session.send_datagram(bytes::Bytes::from(pkt)).is_ok() {
                return Ok(());
            }
        }
        let env = Envelope::new(
            types::AUDIO_PCM,
            &nectarlink_protocol::messages::AudioPcmFrame { sample_rate, channels, pcm },
        )?;
        session.try_send_realtime(env)
    }

    /// Opens a web link on a paired device, at most once.
    ///
    /// If the device is offline (or the session ends before the request goes
    /// out), the link waits in the send queue and opens once when the device
    /// reconnects. If the request already went out and its answer is lost, the
    /// call fails instead of queueing a second try.
    pub async fn open_link(&self, peer: DeviceId, url: String) -> Result<()> {
        crate::actions::open_link(&self.shared, peer, url).await
    }

    /// Sends an ongoing or completed task notification (`task.notify`) to a
    /// paired device (or to all connected devices that offer `task.notify`
    /// when `peer` is `None`).
    pub async fn task_notify(&self, peer: Option<DeviceId>, task: crate::TaskNotify) -> Result<()> {
        crate::actions::task_notify(&self.shared, peer, task).await
    }
}
