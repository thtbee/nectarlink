// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;

    #[test]
    fn magic_packet_has_sync_header_and_sixteen_mac_copies() {
        let mac = parse_mac("00-00-5E-00-53-01").unwrap();
        assert_eq!(mac, [0x00, 0x00, 0x5e, 0x00, 0x53, 0x01]);
        assert_eq!(format_mac(&mac), "00:00:5e:00:53:01");
        let pkt = magic_packet(&mac);
        assert_eq!(pkt.len(), 102);
        assert_eq!(&pkt[..6], &[0xff; 6]);
        for i in 0..16 {
            assert_eq!(&pkt[6 + i * 6..12 + i * 6], &mac);
        }
    }

    #[test]
    fn ipv4_broadcast_from_ip_and_prefix() {
        use std::net::Ipv4Addr;
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(192, 168, 1, 42), 24), Some(Ipv4Addr::new(192, 168, 1, 255)));
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(10, 0, 12, 5), 16), Some(Ipv4Addr::new(10, 0, 255, 255)));
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(172, 16, 5, 10), 20), Some(Ipv4Addr::new(172, 16, 15, 255)));
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(192, 168, 10, 1), 30), Some(Ipv4Addr::new(192, 168, 10, 3)));
        // Invalid prefix lengths or non-routable LAN addresses.
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(192, 168, 1, 42), 0), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(192, 168, 1, 42), 31), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(192, 168, 1, 42), 32), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::UNSPECIFIED, 24), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::LOCALHOST, 8), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(169, 254, 10, 20), 16), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::new(224, 0, 0, 1), 24), None);
        assert_eq!(ipv4_broadcast(Ipv4Addr::BROADCAST, 24), None);
    }

    #[test]
    fn wake_info_validates_sanitizes_and_round_trips() {
        let info = PcWakeInfo {
            macs: vec!["00:00:5e:00:53:01".into(), "00:00:5e:00:53:02".into()],
            broadcasts: vec!["192.168.1.255".into()],
        };
        assert!(info.is_valid());
        let debug = format!("{info:?}");
        assert!(!debug.contains("00:5e") && !debug.contains("192.168"), "{debug}");

        let env = Envelope::new(types::PC_WAKE_INFO, &info).unwrap();
        let back: PcWakeInfo = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, info);

        let stored = info.to_storage_string();
        assert_eq!(PcWakeInfo::from_storage_str(&stored), Some(info.clone()));
        assert_eq!(PcWakeInfo::from_storage_str(""), None);

        // Empty wake_info (sent when pc_actions is turned off) is valid on the wire.
        let empty = PcWakeInfo::default();
        assert!(empty.is_valid());
        assert_eq!(empty.to_storage_string(), "");

        // Invalid MACs and broadcast addresses are rejected by is_valid and stripped by sanitized.
        for bad_mac in [
            "",
            "00:00:00:00:00:00",
            "ff:ff:ff:ff:ff:ff",
            "FF-FF-FF-FF-FF-FF",
            "00:00:5e:00:53",
            "00:00:5e:00:53:01:00",
            "00:00:5e:00:53:zz",
        ] {
            assert!(!PcWakeInfo { macs: vec![bad_mac.into()], broadcasts: vec![] }.is_valid(), "{bad_mac}");
        }
        for bad_ip in ["", "0.0.0.0", "127.0.0.1", "169.254.1.255", "224.0.0.251", "not-an-ip"] {
            assert!(
                !PcWakeInfo { macs: vec!["00:00:5e:00:53:01".into()], broadcasts: vec![bad_ip.into()] }
                    .is_valid(),
                "{bad_ip}"
            );
        }

        let messy = PcWakeInfo {
            macs: vec!["00-00-5E-00-53-01".into(), "00:00:5e:00:53:01".into(), "00:00:00:00:00:00".into()],
            broadcasts: vec!["192.168.1.255".into(), "192.168.1.255".into(), "127.0.0.1".into()],
        }
        .sanitized();
        assert_eq!(messy.macs, vec!["00:00:5e:00:53:01"]);
        assert_eq!(messy.broadcasts, vec!["192.168.1.255"]);
    }

    #[test]
    fn wake_relay_and_audio_pcm_cbor_roundtrip() {
        let req =
            WakeRelay { mac: [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff], broadcast: Some("192.168.1.255".into()) };
        let env = crate::Envelope::new(types::WAKE_RELAY, &req).unwrap();
        let decoded: WakeRelay = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(decoded, req);

        let frame = AudioPcmFrame { sample_rate: 48_000, channels: 2, pcm: vec![0x01, 0x02, 0x03, 0x04] };
        let env = crate::Envelope::new(types::AUDIO_PCM, &frame).unwrap();
        let decoded: AudioPcmFrame = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(decoded, frame);
    }
}
