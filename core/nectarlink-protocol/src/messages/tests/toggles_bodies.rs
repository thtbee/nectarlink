// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;
    use serde::{Deserialize, Serialize};

    #[test]
    fn phone_toggles_location_is_compatible_both_ways() {
        // What an app from before location was shared reads and writes (#746).
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Older {
            dnd: bool,
            ringer: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            flashlight: Option<bool>,
            volume: u8,
            brightness: u8,
            wifi: bool,
            bluetooth: bool,
        }
        let newer = PhoneToggles {
            dnd: true,
            ringer: ringer_modes::VIBRATE.into(),
            flashlight: None,
            volume: 30,
            brightness: 80,
            wifi: false,
            bluetooth: true,
            location: Some(true),
            ring_volume: Some(70),
            notification_volume: Some(50),
            alarm_volume: Some(90),
            auto_brightness: Some(true),
        };
        // An older PC reads a newer phone's state, location left aside.
        let env = Envelope::new(types::PHONE_TOGGLES, &newer).unwrap();
        let old: Older = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(
            (old.dnd, old.ringer.as_str(), old.volume, old.wifi, old.bluetooth),
            (true, "vibrate", 30, false, true)
        );
        // A newer PC reads an older phone's state: location unknown, not off.
        let older = Older {
            dnd: false,
            ringer: ringer_modes::RING.into(),
            flashlight: Some(false),
            volume: 10,
            brightness: 20,
            wifi: true,
            bluetooth: false,
        };
        let env = Envelope::new(types::PHONE_TOGGLES, &older).unwrap();
        let read: PhoneToggles = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(read.location, None);
        // The volumes and automatic brightness (#1447) are unknown too.
        assert_eq!((read.ring_volume, read.notification_volume, read.alarm_volume), (None, None, None));
        assert_eq!(read.auto_brightness, None);
        assert_eq!(read.flashlight, Some(false));
        // And a phone that doesn't share it leaves it off the wire.
        let without = PhoneToggles { location: None, ring_volume: None, auto_brightness: None, ..newer };
        let env = Envelope::new(types::PHONE_TOGGLES, &without).unwrap();
        let wire = format!("{:?}", env.body_value().unwrap());
        assert!(
            !wire.contains("location") && !wire.contains("ring_volume") && !wire.contains("auto_brightness")
        );
        assert!(wire.contains("alarm_volume"));
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PhoneToggles>().unwrap(), without);
    }

    #[test]
    fn phone_toggles_validate_and_round_trip() {
        let state = PhoneToggles {
            dnd: false,
            ringer: ringer_modes::RING.into(),
            flashlight: Some(true),
            volume: 65,
            brightness: 50,
            wifi: true,
            bluetooth: true,
            location: Some(false),
            ring_volume: Some(70),
            notification_volume: Some(50),
            alarm_volume: Some(90),
            auto_brightness: Some(true),
        };
        assert!(state.is_valid());
        let env = Envelope::new(types::PHONE_TOGGLES, &state).unwrap();
        let back: PhoneToggles = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, state);

        // Without flash hardware, `flashlight` is omitted on the wire.
        let no_flash = PhoneToggles { flashlight: None, ..state.clone() };
        let env = Envelope::new(types::PHONE_TOGGLES, &no_flash).unwrap();
        assert!(!format!("{:?}", env.body_value().unwrap()).contains("flashlight"));
        let back: PhoneToggles = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, no_flash);

        // Invalid ringer mode is rejected; out-of-range volume/brightness clamp in sanitized().
        assert!(!PhoneToggles { ringer: "loud".into(), ..state.clone() }.is_valid());
        assert_eq!(PhoneToggles { ringer: "loud".into(), ..state.clone() }.sanitized(), None);
        assert!(!PhoneToggles { volume: 120, ..state.clone() }.is_valid());
        assert!(!PhoneToggles { alarm_volume: Some(101), ..state.clone() }.is_valid());
        let loud = PhoneToggles { volume: 120, brightness: 200, ring_volume: Some(255), ..state };
        let loud = loud.sanitized().unwrap();
        assert_eq!((loud.volume, loud.ring_volume, loud.alarm_volume), (100, Some(100), Some(90)));

        // `phone.toggle.set` validation for every toggle ID and value kind.
        for id in [
            toggle_ids::DND,
            toggle_ids::FLASHLIGHT,
            toggle_ids::WIFI,
            toggle_ids::BLUETOOTH,
            toggle_ids::LOCATION,
            toggle_ids::AUTO_BRIGHTNESS,
        ] {
            let set = PhoneToggleSet { id: id.into(), value: PhoneToggleValue::Bool(true) };
            assert!(set.is_valid(), "{id}");
            let env = Envelope::new(types::PHONE_TOGGLE_SET, &set).unwrap();
            assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PhoneToggleSet>().unwrap(), set);
            assert!(!PhoneToggleSet { id: id.into(), value: PhoneToggleValue::Level(1) }.is_valid());
            assert!(!PhoneToggleSet { id: id.into(), value: PhoneToggleValue::Mode("on".into()) }.is_valid());
        }
        for id in [
            toggle_ids::VOLUME,
            toggle_ids::BRIGHTNESS,
            toggle_ids::RING_VOLUME,
            toggle_ids::NOTIFICATION_VOLUME,
            toggle_ids::ALARM_VOLUME,
        ] {
            for level in [0, 50, 100] {
                let set = PhoneToggleSet { id: id.into(), value: PhoneToggleValue::Level(level) };
                assert!(set.is_valid());
                let env = Envelope::new(types::PHONE_TOGGLE_SET, &set).unwrap();
                assert_eq!(
                    Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PhoneToggleSet>().unwrap(),
                    set
                );
            }
            assert!(!PhoneToggleSet { id: id.into(), value: PhoneToggleValue::Level(101) }.is_valid());
            assert!(!PhoneToggleSet { id: id.into(), value: PhoneToggleValue::Bool(true) }.is_valid());
        }
        for mode in [ringer_modes::RING, ringer_modes::VIBRATE, ringer_modes::SILENT] {
            let set =
                PhoneToggleSet { id: toggle_ids::RINGER.into(), value: PhoneToggleValue::Mode(mode.into()) };
            assert!(set.is_valid());
            let env = Envelope::new(types::PHONE_TOGGLE_SET, &set).unwrap();
            assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PhoneToggleSet>().unwrap(), set);
        }
        assert!(
            !PhoneToggleSet { id: toggle_ids::RINGER.into(), value: PhoneToggleValue::Mode("mute".into()) }
                .is_valid()
        );
        assert!(!PhoneToggleSet { id: "airplane".into(), value: PhoneToggleValue::Bool(true) }.is_valid());
    }
}
