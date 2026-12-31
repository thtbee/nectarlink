// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;
    use serde::{Deserialize, Serialize};

    #[test]
    fn a_permission_ask_names_power_a_permission_or_a_switch() {
        for ok in [
            "power",
            "permission:contacts",
            "permission:notification_access",
            "allow:storage",
            "allow:clipboard_receive",
        ] {
            assert!(PermAsk { what: ok.into() }.is_valid(), "{ok:?}");
        }
        for bad in [
            "",
            "Power",
            "permission:",
            "allow:",
            "allow:Storage",
            "allow:a b",
            "open:x",
            "allow:../x",
            &format!("allow:{}", "x".repeat(64)),
        ] {
            assert!(!PermAsk { what: bad.into() }.is_valid(), "{bad:?}");
        }
    }

    #[test]
    fn a_hello_update_without_allows_still_reads_and_old_readers_skip_it() {
        // From a 0.1.6 app: no `allows`.
        let old = HelloUpdate { power: Some(PowerLevel::Assist), ..Default::default() };
        let env = Envelope::new(types::HELLO_UPDATE, &old).unwrap();
        let back: HelloUpdate = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.allows, None);
        // From a 0.1.7 app to a reader that only knows the old fields.
        #[derive(serde::Deserialize)]
        struct OldUpdate {
            #[serde(default)]
            power: Option<PowerLevel>,
        }
        let new = HelloUpdate { allows: Some(vec!["storage".into()]), ..Default::default() };
        let env = Envelope::new(types::HELLO_UPDATE, &new).unwrap();
        let read: OldUpdate = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(read.power, None);
        let back: HelloUpdate = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.allows.as_deref(), Some(&["storage".to_owned()][..]));
    }

    fn info() -> DeviceInfo {
        DeviceInfo {
            name: "Pixel 9".into(),
            kind: DeviceKind::Phone,
            os: "android".into(),
            os_ver: "16".into(),
            model: Some("Google Pixel 9".into()),
            accent: None,
            screen: None,
            install_id: None,
            app: None,
        }
    }

    /// The version in pairing: left out it's not on the wire at all, and 0.1.7,
    /// which doesn't know it, reads the rest.
    #[test]
    fn a_device_says_its_version_only_where_it_is_set_and_older_readers_skip_it() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Info017 {
            name: String,
            kind: DeviceKind,
            os: String,
            os_ver: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            model: Option<String>,
        }
        let old = Info017 {
            name: "Pixel 9".into(),
            kind: DeviceKind::Phone,
            os: "android".into(),
            os_ver: "16".into(),
            model: Some("Google Pixel 9".into()),
        };
        let bytes = |env: Envelope| env.to_cbor();
        assert_eq!(
            bytes(Envelope::new(types::PAIR_ACCEPT, &info()).unwrap()),
            bytes(Envelope::new(types::PAIR_ACCEPT, &old).unwrap()),
            "without a version, the same bytes as before"
        );
        let new = DeviceInfo { app: Some("0.1.9".into()), ..info() };
        let env = Envelope::from_cbor(&bytes(Envelope::new(types::PAIR_ACCEPT, &new).unwrap())).unwrap();
        assert_eq!(env.body::<Info017>().unwrap(), old);
        assert_eq!(env.body::<DeviceInfo>().unwrap().sanitized().app.as_deref(), Some("0.1.9"));
        let env = Envelope::from_cbor(&bytes(Envelope::new(types::PAIR_ACCEPT, &old).unwrap())).unwrap();
        assert_eq!(env.body::<DeviceInfo>().unwrap().sanitized().app, None, "0.1.7 says none");
        // A build that names itself oddly still says that it has one.
        let odd = DeviceInfo { app: Some("\u{202E}\u{7}".into()), ..info() }.sanitized();
        assert_eq!(odd.app.as_deref(), Some(""));
        let long = DeviceInfo { app: Some("9".repeat(500)), ..info() }.sanitized();
        assert_eq!(long.app.map(|v| v.len()), Some(MAX_DEVICE_OS_CHARS));
    }

    #[test]
    fn device_names_are_cleaned_and_capped() {
        assert_eq!(info().sanitized(), info(), "ordinary info is unchanged");

        let mut dev = info();
        // A right-to-left override would show "Pixel\u{202E}gnp.exe" as "Pixelexe.png".
        dev.name = " Pixel\u{202E}gnp.exe\u{0007}\n ".into();
        dev.os_ver = "1".repeat(100);
        dev.model = Some("\u{2066}\u{2069}".into());
        let clean = dev.sanitized();
        assert_eq!(clean.name, "Pixelgnp.exe");
        assert_eq!(clean.os_ver.chars().count(), MAX_DEVICE_OS_CHARS);
        assert_eq!(clean.model, None);

        let long = DeviceInfo { name: "é".repeat(200), ..info() }.sanitized();
        assert_eq!(long.name.chars().count(), MAX_DEVICE_NAME_CHARS);
    }

    #[test]
    fn what_is_said_once_a_pairing_is_confirmed_is_read_leniently() {
        let id = "0123456789abcdef0123456789abcdef";
        let sent = PairConfirmed {
            install_id: Some(id.into()),
            account: Some(id.into()),
            computer: Some(id.into()),
            reads_stored: true,
        };
        let env = Envelope::from_cbor(&Envelope::new(types::PAIR_DONE, &sent).unwrap().to_cbor()).unwrap();
        assert_eq!(PairConfirmed::from_envelope(&env), sent);
        // 0.1.6 and older send these empty.
        for t in [types::PAIR_DONE, types::PAIR_CONFIRM] {
            let empty = Envelope::from_cbor(&Envelope::empty(t).to_cbor()).unwrap();
            assert_eq!(PairConfirmed::from_envelope(&empty), PairConfirmed::default());
        }
        // A malformed ID, or a body that isn't one, says nothing.
        let bad = Envelope::new(
            types::PAIR_DONE,
            &PairConfirmed {
                install_id: Some("NOT-HEX".into()),
                account: Some("NOT-HEX".into()),
                computer: Some("NOT-HEX".into()),
                reads_stored: false,
            },
        )
        .unwrap();
        assert_eq!(PairConfirmed::from_envelope(&bad), PairConfirmed::default());
        let odd = Envelope::new(types::PAIR_DONE, &vec![1u8, 2, 3]).unwrap();
        assert_eq!(PairConfirmed::from_envelope(&odd), PairConfirmed::default());
        // Nothing to say: nothing on the wire but the type, as before.
        let quiet = Envelope::new(types::PAIR_CONFIRM, &PairConfirmed::default()).unwrap();
        let legacy_reader: Empty = Envelope::from_cbor(&quiet.to_cbor()).unwrap().body().unwrap();
        assert_eq!(legacy_reader, Empty {});
    }

    #[test]
    fn screen_shape_and_battery_full_in_round_trip_and_sanitize() {
        let screen = ScreenShape {
            v: 1,
            aspect: 0.45,
            corners: Some(ScreenCorners { tl: 0.088, tr: 0.088, br: 0.088, bl: 0.088 }),
            cutouts: vec![ScreenRect { x: 0.46, y: 0.018, w: 0.08, h: 0.036 }],
            cutout_path: Some("M 0.5 0.018 L 0.54 0.036 L 0.5 0.054 L 0.46 0.036 Z".into()),
        };
        let mut dev = info();
        dev.screen = Some(screen.clone());
        let env = Envelope::new(types::EVENT_DEVICE, &dev).unwrap();
        let back: DeviceInfo = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.clone().sanitized(), dev);

        // Unknown schema version or out-of-range aspect drops screen cleanly.
        assert!(ScreenShape { v: 2, ..screen.clone() }.sanitized().is_none());
        assert!(ScreenShape { aspect: 0.05, ..screen.clone() }.sanitized().is_none());
        assert!(ScreenShape { aspect: f32::NAN, ..screen.clone() }.sanitized().is_none());

        // Malformed SVG path characters or oversized rect coordinates are sanitized.
        let dirty = ScreenShape {
            v: 1,
            aspect: 0.4495,
            corners: Some(ScreenCorners { tl: 0.9, tr: -0.1, br: 0.08, bl: 0.08 }),
            cutouts: vec![
                ScreenRect { x: -0.1, y: 0.02, w: 0.2, h: 0.04 },
                ScreenRect { x: 0.5, y: 0.5, w: 0.0, h: 0.1 },
            ],
            cutout_path: Some("<script>alert(1)</script>".into()),
        }
        .sanitized()
        .unwrap();
        assert_eq!(dirty.corners, Some(ScreenCorners { tl: 0.5, tr: 0.0, br: 0.08, bl: 0.08 }));
        assert_eq!(dirty.cutouts, vec![ScreenRect { x: 0.0, y: 0.02, w: 0.2, h: 0.04 }]);
        assert!(dirty.cutout_path.is_none());

        // Battery with full_in round-trips and sanitizes when not charging or out of range.
        let b = Battery {
            level: 68,
            charging: true,
            plugged: Some("usb".into()),
            full_in: Some(34),
            cell_bars: None,
            cell_type: None,
            wifi_bars: None,
            unplug_at: None,
            plug_in_at: None,
            saver: false,
        };
        let env = Envelope::new(types::EVENT_BATTERY, &b).unwrap();
        let back: Battery = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.sanitized(), b);
        assert_eq!(
            Battery {
                level: 105,
                charging: false,
                plugged: None,
                full_in: Some(25),
                cell_bars: None,
                cell_type: None,
                wifi_bars: None,
                unplug_at: None,
                plug_in_at: None,
                saver: false,
            }
            .sanitized(),
            Battery {
                level: 100,
                charging: false,
                plugged: None,
                full_in: None,
                cell_bars: None,
                cell_type: None,
                wifi_bars: None,
                unplug_at: None,
                plug_in_at: None,
                saver: false,
            }
        );
    }

    #[test]
    fn battery_limits_round_trip_stay_off_the_wire_when_unset_and_are_sanitized() {
        let phone = |unplug_at, plug_in_at| Battery {
            level: 80,
            charging: true,
            plugged: Some("ac".into()),
            full_in: None,
            cell_bars: None,
            cell_type: None,
            wifi_bars: None,
            unplug_at,
            plug_in_at,
            saver: false,
        };
        // A phone with limits on sends them, and they come back as sent.
        let with = phone(Some(80), Some(20));
        let env = Envelope::new(types::EVENT_BATTERY, &with).unwrap();
        let back: Battery = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.sanitized(), with);

        // Without them nothing new goes on the wire, so older PCs see what they always did.
        let without = phone(None, None);
        let env = Envelope::new(types::EVENT_BATTERY, &without).unwrap();
        let wire = format!("{:?}", env.body_value().unwrap());
        assert!(!wire.contains("unplug_at") && !wire.contains("plug_in_at"), "{wire}");

        // An older PC reading a newer phone's report just skips the limits.
        #[derive(Debug, Deserialize, PartialEq)]
        struct OlderPc {
            level: u8,
            charging: bool,
        }
        let env = Envelope::new(types::EVENT_BATTERY, &with).unwrap();
        let old: OlderPc = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(old, OlderPc { level: 80, charging: true });

        // Limits outside what a phone offers aren't limits.
        for (unplug_at, plug_in_at, want) in [
            (Some(50), Some(5), (Some(50), Some(5))),
            (Some(100), Some(50), (Some(100), Some(50))),
            (Some(49), Some(4), (None, None)),
            (Some(101), Some(51), (None, None)),
            (Some(0), Some(0), (None, None)),
        ] {
            let s = phone(unplug_at, plug_in_at).sanitized();
            assert_eq!((s.unplug_at, s.plug_in_at), want, "{unplug_at:?} {plug_in_at:?}");
        }
    }

    #[test]
    fn battery_saver_goes_on_the_wire_only_while_its_on() {
        #[derive(Serialize)]
        struct OlderPhone {
            level: u8,
            charging: bool,
        }
        let env = Envelope::new(types::EVENT_BATTERY, &OlderPhone { level: 30, charging: false }).unwrap();
        let off: Battery = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert!(!off.saver, "a phone that doesn't say isn't saving");
        let wire = format!("{:?}", Envelope::new(types::EVENT_BATTERY, &off).unwrap().body_value().unwrap());
        assert!(!wire.contains("saver"), "{wire}");

        let on = Battery { saver: true, ..off };
        let env = Envelope::new(types::EVENT_BATTERY, &on).unwrap();
        let back: Battery = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.sanitized(), on);
    }

    #[test]
    fn battery_signal_strength_round_trips_sanitizes_and_is_backwards_compatible() {
        let valid = Battery {
            level: 85,
            charging: false,
            plugged: None,
            full_in: None,
            cell_bars: Some(4),
            cell_type: Some("5G".into()),
            wifi_bars: Some(3),
            unplug_at: None,
            plug_in_at: None,
            saver: false,
        };
        let env = Envelope::new(types::EVENT_BATTERY, &valid).unwrap();
        let back: Battery = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.sanitized(), valid);

        // Clamping bars > 4 to 4, stripping control characters, trimming, truncating cell_type to 8 chars.
        let dirty = Battery {
            level: 50,
            charging: false,
            plugged: None,
            full_in: None,
            cell_bars: Some(9),
            cell_type: Some("  5G\n\tUltraWideband  ".into()),
            wifi_bars: Some(255),
            unplug_at: None,
            plug_in_at: None,
            saver: false,
        }
        .sanitized();
        assert_eq!(dirty.cell_bars, Some(4));
        assert_eq!(dirty.cell_type.as_deref(), Some("5GUltraW"));
        assert_eq!(dirty.wifi_bars, Some(4));

        // Blank or control-only cell_type becomes None.
        let empty_type = Battery {
            level: 50,
            charging: false,
            plugged: None,
            full_in: None,
            cell_bars: Some(0),
            cell_type: Some(" \n\0\t ".into()),
            wifi_bars: Some(0),
            unplug_at: None,
            plug_in_at: None,
            saver: false,
        }
        .sanitized();
        assert_eq!(empty_type.cell_bars, Some(0));
        assert_eq!(empty_type.cell_type, None);
        assert_eq!(empty_type.wifi_bars, Some(0));

        // Backwards-compatible decoding when signal fields are omitted on the wire.
        #[derive(Serialize)]
        struct LegacyBattery {
            level: u8,
            charging: bool,
        }
        let legacy_env =
            Envelope::new(types::EVENT_BATTERY, &LegacyBattery { level: 77, charging: false }).unwrap();
        let decoded: Battery = Envelope::from_cbor(&legacy_env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(
            decoded,
            Battery {
                level: 77,
                charging: false,
                plugged: None,
                full_in: None,
                cell_bars: None,
                cell_type: None,
                wifi_bars: None,
                unplug_at: None,
                plug_in_at: None,
                saver: false,
            }
        );
        // None signal fields are omitted on the wire.
        let none_env = Envelope::new(types::EVENT_BATTERY, &decoded).unwrap();
        let debug_b = format!("{:?}", none_env.body_value().unwrap());
        assert!(
            !debug_b.contains("cell_bars")
                && !debug_b.contains("cell_type")
                && !debug_b.contains("wifi_bars")
        );
    }

    #[test]
    fn hello_round_trips() {
        let hello = Hello {
            proto: 0,
            min: 0,
            app: "0.0.1".into(),
            device: info(),
            caps: vec!["core.ping".into(), "device.battery".into()],
            power: PowerLevel::Elevated,
            localsend: Some("ab".repeat(32)),
            account: Some("0123456789abcdef0123456789abcdef".into()),
            computer: Some("fedcba9876543210fedcba9876543210".into()),
        };
        let env = Envelope::new(types::HELLO, &hello).unwrap();
        let back: Hello = Envelope::from_cbor(&env.to_cbor()).unwrap().expect_body(types::HELLO).unwrap();
        assert_eq!(back, hello);
        assert_eq!(back.localsend_fingerprint(), Some("ab".repeat(32).as_str()));
    }

    #[test]
    fn hello_localsend_fingerprint_is_hex_or_nothing() {
        let with = |f: Option<&str>| Hello {
            proto: 0,
            min: 0,
            app: "0.0.1".into(),
            device: info(),
            caps: Vec::new(),
            power: PowerLevel::Basic,
            localsend: f.map(str::to_owned),
            account: None,
            computer: None,
        };
        assert_eq!(
            with(Some("0123456789ABCDEFabcdef")).localsend_fingerprint(),
            Some("0123456789ABCDEFabcdef")
        );
        assert_eq!(with(Some("random")).localsend_fingerprint(), None);
        assert_eq!(with(Some(&"a".repeat(129))).localsend_fingerprint(), None);
        assert_eq!(with(None).localsend_fingerprint(), None);
        // An older device's hello, without the field, still reads.
        let old = Envelope::new(types::HELLO, &with(None)).unwrap();
        let back: Hello = Envelope::from_cbor(&old.to_cbor()).unwrap().expect_body(types::HELLO).unwrap();
        assert_eq!(back.localsend, None);
    }

    #[test]
    fn unknown_enum_values_are_tolerated() {
        #[derive(Serialize)]
        struct Raw<'a> {
            kind: &'a str,
            power: &'a str,
        }
        #[derive(Deserialize)]
        struct Parsed {
            kind: DeviceKind,
            power: PowerLevel,
        }
        let env = Envelope::new("x", &Raw { kind: "watch", power: "root" }).unwrap();
        let parsed: Parsed = env.body().unwrap();
        assert_eq!(parsed.kind, DeviceKind::Unknown);
        assert_eq!(parsed.power.effective(), PowerLevel::Basic);
    }

    #[test]
    fn a_server_round_trips_and_older_apps_read_it_as_unknown() {
        #[derive(Serialize, Deserialize)]
        struct Raw {
            kind: DeviceKind,
        }
        let env = Envelope::new("x", &Raw { kind: DeviceKind::Server }).unwrap();
        let back: Raw = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.kind, DeviceKind::Server);

        // What a 0.1.6 app has: the same enum without `Server`.
        #[allow(dead_code)]
        #[derive(Deserialize, Debug, PartialEq)]
        #[serde(rename_all = "lowercase")]
        enum OldKind {
            Phone,
            Tablet,
            Desktop,
            Laptop,
            #[serde(other)]
            Unknown,
        }
        #[derive(Deserialize)]
        struct Old {
            kind: OldKind,
        }
        let old: Old = env.body().unwrap();
        assert_eq!(old.kind, OldKind::Unknown);
    }

    #[test]
    fn power_level_wire_names() {
        let env = Envelope::new("x", &PowerLevel::NotApplicable).unwrap();
        assert_eq!(env.body_value().unwrap(), Some(ciborium::Value::Text("n/a".into())));
    }
}
