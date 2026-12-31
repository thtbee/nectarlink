// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::messages::*;
    use crate::{DeviceId, ErrorCode};
    use serde::Serialize;

    #[test]
    fn proximity_messages_round_trip_and_older_bodies_still_read() {
        let state = ProximityState {
            state: proximity::AWAY.into(),
            reason: Some(proximity::REASON_NOT_HEARD.into()),
            level: proximity::LEVEL_ROOM.into(),
            gates: ProximityGates { notify: true, control: false, clipboard: true },
            rssi_dbm: None,
        };
        assert!(state.is_valid());
        assert!(!state.is_near());
        let env = crate::Envelope::new(proximity::STATE, &state).unwrap();
        let back: ProximityState = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, state);

        // A body without the optional parts (gates from a phone that knows
        // only some of them) reads with them off.
        #[derive(Serialize)]
        struct Bare<'a> {
            state: &'a str,
            level: &'a str,
        }
        let env = crate::Envelope::new(proximity::STATE, &Bare { state: "near", level: "network" }).unwrap();
        let bare: ProximityState = crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert!(bare.is_near());
        assert_eq!(bare.gates, ProximityGates::default());
        assert_eq!(bare.reason, None);

        // A newer phone's state is kept but never counts as near.
        let newer = ProximityState { state: "nearish".into(), ..bare.clone() };
        assert!(newer.is_valid());
        assert!(!newer.is_near());

        for bad in [
            ProximityState { state: String::new(), ..bare.clone() },
            ProximityState { state: "NEAR".into(), ..bare.clone() },
            ProximityState { level: "x".repeat(25), ..bare.clone() },
            ProximityState { reason: Some("bt off".into()), ..bare.clone() },
            ProximityState { rssi_dbm: Some(-200), ..bare.clone() },
        ] {
            assert!(!bad.is_valid(), "{bad:?}");
        }

        let watch = ProximityWatch { walk_away: true, calibrate: false };
        let env = crate::Envelope::new(proximity::WATCH, &watch).unwrap();
        assert_eq!(
            crate::Envelope::from_cbor(&env.to_cbor()).unwrap().body::<ProximityWatch>().unwrap(),
            watch
        );
        let beacon = PcBeaconState { state: proximity::BEACON_BT_OFF.into() };
        assert!(beacon.is_valid());
        assert!(!PcBeaconState { state: "Bluetooth off".into() }.is_valid());
        assert_eq!(
            proximity::PHONE_AWAY.parse::<ErrorCode>().unwrap(),
            ErrorCode::Other(proximity::PHONE_AWAY.into())
        );
        assert!(MirrorNotice { session: 0, code: proximity::NOTICE_PHONE_AWAY.into(), run: None }.is_valid());
    }

    #[test]
    fn linux_unlock_enrollment_requires_a_non_root_account() {
        let request = LinuxUnlockEnroll {
            pc: DeviceId([1; 32]),
            phone: DeviceId([2; 32]),
            uid: 0,
            user_name: "root".into(),
        };
        assert!(!request.is_valid());
        assert!(LinuxUnlockEnroll { uid: 1000, user_name: "bee".into(), ..request }.is_valid());
    }

    #[test]
    fn linux_unlock_signs_the_fixed_v1_transcript() {
        let challenge = LinuxUnlockChallenge {
            pc: DeviceId([0x11; 32]),
            phone: DeviceId([0xe2; 32]),
            uid: 0x0102_0304,
            nonce: [0xa3; 32],
        };
        let expected = b"nectarlink/linux-unlock/v1\0\
            \x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\
            \x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\x11\
            \xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\
            \xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\xe2\
            \x01\x02\x03\x04\
            \xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\
            \xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3\xa3";
        assert_eq!(challenge.signing_bytes(), expected.as_slice());
        let decoded: LinuxUnlockChallenge =
            crate::Envelope::new(types::LINUX_UNLOCK_SIGN, &challenge).unwrap().body().unwrap();
        assert_eq!(decoded, challenge);
    }

    #[test]
    fn linux_unlock_rejects_a_challenge_with_a_short_nonce() {
        #[derive(Serialize)]
        struct ShortNonce {
            pc: DeviceId,
            phone: DeviceId,
            uid: u32,
            #[serde(with = "serde_bytes")]
            nonce: [u8; 31],
        }
        let short = ShortNonce { pc: DeviceId([1; 32]), phone: DeviceId([2; 32]), uid: 1000, nonce: [3; 31] };
        let envelope = crate::Envelope::new(types::LINUX_UNLOCK_SIGN, &short).unwrap();

        assert!(envelope.body::<LinuxUnlockChallenge>().is_err());
    }
}
