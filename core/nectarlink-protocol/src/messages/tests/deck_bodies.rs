// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;
    use serde::Deserialize;

    #[test]
    fn deck_tile_pictures_are_small_square_pngs_named_by_hex_ids() {
        let png = |w: u32, h: u32, len: usize| {
            let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
            bytes.extend_from_slice(&w.to_be_bytes());
            bytes.extend_from_slice(&h.to_be_bytes());
            bytes.resize(len, 0);
            bytes
        };
        assert!(deck_image::is_valid_png(&png(192, 192, 4000)));
        assert!(deck_image::is_valid_png(&png(256, 128, 4000)));
        assert!(!deck_image::is_valid_png(&png(257, 192, 4000)), "too wide");
        assert!(!deck_image::is_valid_png(&png(0, 192, 4000)));
        assert!(!deck_image::is_valid_png(&png(192, 192, deck_image::MAX_BYTES + 1)), "too big");
        assert!(!deck_image::is_valid_png(b"GIF89a not a png at all, but long enough"));

        assert!(deck_image::is_valid_id("0123456789abcdef0123456789abcdef"));
        assert!(!deck_image::is_valid_id("0123456789ABCDEF0123456789ABCDEF"));
        assert!(!deck_image::is_valid_id("../../etc/passwd0123456789abcdef"));
        assert!(DeckImageGet { id: "0123456789abcdef0123456789abcdef".into() }.is_valid());

        let image = DeckImage { id: "0123456789abcdef0123456789abcdef".into(), png: png(64, 64, 100) };
        let env = Envelope::new(types::DECK_IMAGE_DATA, &image).unwrap();
        let back: DeckImage = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, image);
        assert!(!format!("{image:?}").contains("PNG"), "never prints the picture");
    }

    #[test]
    fn deck_layout_state_and_press_validate_sanitize_and_round_trip() {
        let layout = DeckLayout::default_layout();
        assert!(layout.is_valid());
        assert_eq!(layout.pages.len(), 1);
        assert!(layout.tile("play_pause").is_some());
        assert!(layout.tile("mic_mute").is_some());
        assert!(layout.tile("lock_pc").is_some());
        assert!(layout.tile("screenshot").is_some());
        assert!(layout.tile("show_desktop").is_some());

        // Debug output hides user labels and page names.
        let dbg = format!("{layout:?}");
        assert!(!dbg.contains("Play / pause") && !dbg.contains("Main"), "{dbg}");

        let env = Envelope::new(types::DECK_LAYOUT, &layout).unwrap();
        let back: DeckLayout = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, layout);

        // Duplicate tile IDs across pages are invalid and deduplicated by sanitized().
        let dup_tile = layout.pages[0].tiles[0].clone();
        let with_dup = DeckLayout {
            pages: vec![
                layout.pages[0].clone(),
                DeckPage { id: "page2".into(), name: "Second".into(), tiles: vec![dup_tile] },
            ],
        };
        assert!(!with_dup.is_valid());
        let clean = with_dup.sanitized().unwrap();
        assert!(clean.is_valid());
        assert!(clean.pages[1].tiles.is_empty());

        // Unknown icon/color fall back to the action kind's default in sanitized().
        let fallback = DeckTile {
            id: "cmd1".into(),
            label: "  Build\nnow  ".into(),
            icon: "unknown_icon".into(),
            color: "unknown_color".into(),
            kind: deck_kinds::RUN_COMMAND.into(),
            needs_commands: false,
            image: Some("not-an-image-id".into()),
        }
        .sanitized()
        .unwrap();
        assert_eq!(fallback.image, None, "an image ID that can't be fetched is dropped");
        assert_eq!(fallback.label, "Buildnow");
        assert_eq!(fallback.icon, deck_icons::TERMINAL);
        assert_eq!(fallback.color, deck_colors::CORAL);

        // A phone that doesn't know a kind yet leaves that tile out and keeps the rest.
        let mut newer = layout.clone();
        newer.pages[0].tiles[1].kind = "from_a_newer_pc".into();
        let kept = newer.sanitized().unwrap();
        assert_eq!(kept.pages[0].tiles.len(), layout.pages[0].tiles.len() - 1);
        assert!(kept.is_valid());

        // Empty pages list is rejected.
        assert!(!DeckLayout { pages: vec![] }.is_valid());
        assert_eq!(DeckLayout { pages: vec![] }.sanitized(), None);

        // Live state round-trip and status formatting.
        let state = DeckState {
            playing: true,
            volume: 72,
            muted: false,
            mic_muted: Some(true),
            output_devices: vec![
                AudioOutputDevice {
                    id: "out:speakers".into(),
                    name: "Speakers (Realtek Audio)".into(),
                    is_default: true,
                },
                AudioOutputDevice {
                    id: "out:headphones".into(),
                    name: "Headphones".into(),
                    is_default: false,
                },
            ],
            toggles_on: vec!["mon".into()],
            wifi: None,
            bluetooth: None,
            locked: Some(false),
        };
        assert!(state.is_valid());
        assert_eq!(state.default_output_name(), Some("Speakers (Realtek Audio)"));
        assert!(!format!("{:?}", state.output_devices[0]).contains("Realtek"));
        assert_eq!(state.tile_status(deck_kinds::MEDIA_PLAY_PAUSE).as_deref(), Some("Playing"));
        assert_eq!(state.tile_status(deck_kinds::VOLUME_UP).as_deref(), Some("72%"));
        assert_eq!(state.tile_status(deck_kinds::MIC_MUTE).as_deref(), Some("Muted"));
        assert_eq!(state.tile_status(deck_kinds::LOCK_PC), None);
        let env = Envelope::new(types::DECK_STATE, &state).unwrap();
        let back: DeckState = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, state);

        // Lock state is optional on the wire: older PCs omit it and deserialize as None.
        let locked_state = DeckState { locked: Some(true), ..DeckState::default() };
        let env = Envelope::new(types::DECK_STATE, &locked_state).unwrap();
        let back: DeckState = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.locked, Some(true));
        let omitted = Envelope::new(types::DECK_STATE, &DeckState::default()).unwrap();
        let back_default: DeckState = Envelope::from_cbor(&omitted.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_default.locked, None);

        // PC audio set validation and round-trip.
        let audio_set = PcAudioSet { volume: Some(65), muted: Some(false), output: None, keys: false };
        assert!(audio_set.is_valid());
        let env = Envelope::new(types::PC_AUDIO_SET, &audio_set).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PcAudioSet>().unwrap(), audio_set);
        // The volume buttons' flag goes over the wire, and only when set: a PC
        // from before it reads the same level.
        let from_keys = PcAudioSet { keys: true, ..audio_set.clone() };
        let env = Envelope::new(types::PC_AUDIO_SET, &from_keys).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PcAudioSet>().unwrap(), from_keys);
        #[derive(Deserialize)]
        struct BeforeKeys {
            volume: Option<u8>,
        }
        assert_eq!(
            Envelope::from_cbor(&env.to_cbor()).unwrap().body::<BeforeKeys>().unwrap().volume,
            Some(65)
        );
        let env = Envelope::new(types::PC_AUDIO_SET, &audio_set).unwrap();
        assert!(!env.to_cbor().windows(4).any(|w| w == b"keys"), "left out unless set");
        assert!(!PcAudioSet::default().is_valid());
        assert!(!PcAudioSet { volume: Some(101), ..Default::default() }.is_valid());
        assert!(PcAudioSet { volume: Some(201), ..Default::default() }.is_valid());
        assert!(!PcAudioSet { volume: Some(201), muted: Some(true), ..Default::default() }.is_valid());
        assert!(
            !PcAudioSet { volume: Some(200), output: Some("headphones".into()), ..Default::default() }
                .is_valid()
        );

        // Switching the output: an ID on its own is enough, and goes over the wire.
        let switch =
            PcAudioSet { output: Some("{0.0.0.00000000}.{headphones}".into()), ..Default::default() };
        assert!(switch.is_valid());
        let env = Envelope::new(types::PC_AUDIO_SET, &switch).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PcAudioSet>().unwrap(), switch);
        assert!(!format!("{switch:?}").contains("headphones"), "the device ID stays out of logs");
        for bad in [String::new(), "  ".into(), "a\nb".into(), "x".repeat(deck::MAX_DEVICE_ID_BYTES + 1)] {
            assert!(!PcAudioSet { output: Some(bad), ..Default::default() }.is_valid());
        }

        // One output's own volume or mute (#1731).
        let set = PcOutputSet { id: "{headphones}".into(), volume: Some(30), muted: None };
        assert!(set.is_valid());
        let env = Envelope::new(types::PC_OUTPUT_SET, &set).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PcOutputSet>().unwrap(), set);
        assert!(!format!("{set:?}").contains("headphones"), "the device ID stays out of logs");
        assert!(!PcOutputSet { volume: None, ..set.clone() }.is_valid(), "nothing to change");
        assert!(!PcOutputSet { volume: Some(101), ..set.clone() }.is_valid());
        for bad in [String::new(), "a\nb".into(), "x".repeat(deck::MAX_DEVICE_ID_BYTES + 1)] {
            assert!(!PcOutputSet { id: bad, ..set.clone() }.is_valid());
        }
        let output = |id: &str, volume: Option<u8>| PcOutput {
            id: id.into(),
            name: "Headphones".into(),
            is_default: false,
            volume,
            muted: None,
        };
        let list = PcOutputs {
            outputs: vec![
                output("a", Some(200)),
                output("a", Some(1)),
                output(" ", Some(1)),
                output("b", None),
            ],
        };
        let clean = list.sanitized();
        assert_eq!(clean.outputs, vec![output("a", Some(100)), output("b", None)]);
        assert!(!format!("{clean:?}").contains("Headphones"));
        let many = PcOutputs { outputs: (0..40).map(|i| output(&i.to_string(), None)).collect() };
        assert_eq!(many.sanitized().outputs.len(), deck::MAX_OUTPUT_DEVICES);

        let set = PcBacklightSet { id: "{panel}".into(), brightness: 30 };
        assert!(set.is_valid());
        let env = Envelope::new(types::PC_BACKLIGHT_SET, &set).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PcBacklightSet>().unwrap(), set);
        assert!(!format!("{set:?}").contains("panel"), "the screen's ID stays out of logs");
        assert!(PcBacklightSet { brightness: 0, ..set.clone() }.is_valid());
        assert!(!PcBacklightSet { brightness: 101, ..set.clone() }.is_valid());
        for bad in [String::new(), "a\nb".into(), "x".repeat(deck::MAX_DEVICE_ID_BYTES + 1)] {
            assert!(!PcBacklightSet { id: bad, ..set.clone() }.is_valid());
        }
        let backlight = |id: &str, name: &str, brightness: u8| PcBacklight {
            id: id.into(),
            name: name.into(),
            built_in: false,
            brightness,
        };
        let list = PcBacklights {
            backlights: vec![
                backlight("a", "Dell", 200),
                backlight("a", "Dell", 1),
                backlight(" ", "Dell", 1),
                backlight("b", " ", 5),
            ],
        };
        let env = Envelope::new(types::PC_BACKLIGHTS, &list).unwrap();
        let clean = Envelope::from_cbor(&env.to_cbor()).unwrap().body::<PcBacklights>().unwrap().sanitized();
        assert_eq!(clean.backlights, vec![backlight("a", "Dell", 100), backlight("b", "", 5)]);
        assert!(!format!("{clean:?}").contains("Dell"));
        let many = PcBacklights { backlights: (0..40).map(|i| backlight(&i.to_string(), "", 1)).collect() };
        assert_eq!(many.sanitized().backlights.len(), deck::MAX_BACKLIGHTS);

        // Press validation.
        let press = DeckPress { tile: "play_pause".into() };
        assert!(press.is_valid());
        let env = Envelope::new(types::DECK_PRESS, &press).unwrap();
        assert_eq!(Envelope::from_cbor(&env.to_cbor()).unwrap().body::<DeckPress>().unwrap(), press);
        assert!(!DeckPress { tile: String::new() }.is_valid());
        assert!(!DeckPress { tile: "bad tile!".into() }.is_valid());
    }
}
