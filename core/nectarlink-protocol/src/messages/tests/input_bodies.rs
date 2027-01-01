// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;
    use serde::Serialize;

    #[test]
    fn pointer_moves_stay_within_bounds_at_the_integer_limits() {
        let ok =
            PointerMove { dx: PointerMove::MAX_COUNTS, dy: -PointerMove::MAX_COUNTS, buttons: 7, wheel: 0 };
        assert!(ok.is_valid());
        for (dx, dy) in [(i32::MIN, 0), (0, i32::MIN), (i32::MAX, 0), (PointerMove::MAX_COUNTS + 1, 0)] {
            assert!(!PointerMove { dx, dy, ..ok }.is_valid(), "{dx} {dy}");
        }
    }

    #[test]
    fn the_mouse_goes_whole_and_leaves_with_nothing_held() {
        let at = |buttons, dy, away| MirrorInput::Mouse { x: 0.25, y: 0.5, buttons, dx: 0.0, dy, away };
        for input in [at(0, 0.0, false), at(2, 0.0, false), at(1, -1.5, false), at(0, 0.0, true)] {
            assert!(input.is_valid(), "{input:?}");
            let env = mirror_input_envelope(&input, 7).unwrap();
            let env = Envelope::from_cbor(&env.to_cbor()).unwrap();
            assert_eq!(env.body::<MirrorInput>().unwrap(), input);
            assert_eq!(env.body::<MirrorSession>().unwrap().session, 7);
        }
        // A plain move says no more than where it is.
        let env = Envelope::new(types::MIRROR_INPUT, &at(0, 0.0, false)).unwrap();
        let Some(ciborium::Value::Map(fields)) = env.body_value().unwrap() else {
            panic!("a mouse is a map")
        };
        assert_eq!(fields.iter().filter_map(|(k, _)| k.as_text()).collect::<Vec<_>>(), ["type", "x", "y"]);
        // A button it has no name for, one held while it's gone, or a place off the picture.
        assert!(!at(8, 0.0, false).is_valid());
        assert!(!at(1, 0.0, true).is_valid());
        assert!(!at(0, 1.0, true).is_valid());
        assert!(!at(0, 101.0, false).is_valid());
        assert!(!MirrorInput::Mouse { x: 1.2, y: 0.5, buttons: 0, dx: 0.0, dy: 0.0, away: false }.is_valid());
    }

    #[test]
    fn a_touch_names_its_finger_only_when_it_isnt_the_first() {
        // Finger 0 goes out as it always did, so a 0.1.6 phone reads it the same.
        let first = MirrorInput::Touch { action: TouchAction::Down, x: 0.25, y: 0.75, pointer: 0 };
        let env = Envelope::new(types::MIRROR_INPUT, &first).unwrap();
        let Some(ciborium::Value::Map(fields)) = env.body_value().unwrap() else {
            panic!("a touch is a map")
        };
        assert!(!fields.iter().any(|(k, _)| k.as_text() == Some("pointer")));
        assert_eq!(env.body::<MirrorInput>().unwrap(), first);

        // A body from a PC before #739 has no `pointer`: the first finger.
        let old = ciborium::Value::Map(vec![
            (ciborium::Value::Text("type".into()), ciborium::Value::Text("touch".into())),
            (ciborium::Value::Text("action".into()), ciborium::Value::Text("move".into())),
            (ciborium::Value::Text("x".into()), ciborium::Value::Float(0.5)),
            (ciborium::Value::Text("y".into()), ciborium::Value::Float(0.5)),
        ]);
        let old = Envelope::from_cbor(&Envelope::new(types::MIRROR_INPUT, &old).unwrap().to_cbor()).unwrap();
        assert_eq!(
            old.body::<MirrorInput>().unwrap(),
            MirrorInput::Touch { action: TouchAction::Move, x: 0.5, y: 0.5, pointer: 0 }
        );

        // Another finger says which, and round-trips.
        let third = MirrorInput::Touch { action: TouchAction::Up, x: 0.1, y: 0.9, pointer: 3 };
        let env = Envelope::new(types::MIRROR_INPUT, &third).unwrap();
        let Some(ciborium::Value::Map(fields)) = env.body_value().unwrap() else {
            panic!("a touch is a map")
        };
        assert!(
            fields.iter().any(|(k, v)| k.as_text() == Some("pointer") && v.as_integer() == Some(3.into()))
        );
        assert_eq!(env.body::<MirrorInput>().unwrap(), third);
        assert!(third.is_valid());
        assert_eq!(format!("{third:?}"), "Touch(Up, 3)");
        assert_eq!(format!("{first:?}"), "Touch(Down)");

        // Ten fingers at most.
        let last =
            MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 0.5, pointer: mirror::MAX_POINTER };
        assert!(last.is_valid());
        assert!(!MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 0.5, pointer: 10 }.is_valid());
    }

    /// A page (#1633) is a scroll that says so: a plain one goes as it always
    /// did, and a phone from before pages reads a page as its notches.
    #[test]
    fn a_page_is_a_scroll_older_phones_still_read() {
        let fields = |input: &MirrorInput| {
            let Some(ciborium::Value::Map(fields)) =
                Envelope::new(types::MIRROR_INPUT, input).unwrap().body_value().unwrap()
            else {
                panic!("a scroll is a map")
            };
            fields
        };
        let wheel = MirrorInput::Scroll { x: 0.5, y: 0.25, dx: 0.0, dy: 1.0, page: false };
        let page = MirrorInput::Scroll { x: 0.5, y: 0.25, dx: 0.0, dy: 10.0, page: true };
        assert!(!fields(&wheel).iter().any(|(k, _)| k.as_text() == Some("page")));
        assert!(fields(&page).contains(&("page".into(), true.into())));
        for input in [&wheel, &page] {
            assert!(input.is_valid());
            let env = Envelope::from_cbor(&Envelope::new(types::MIRROR_INPUT, input).unwrap().to_cbor());
            assert_eq!(&env.unwrap().body::<MirrorInput>().unwrap(), input);
        }

        #[derive(serde::Deserialize)]
        #[serde(tag = "type", rename_all = "lowercase")]
        enum BeforePages {
            Scroll { dy: f32 },
        }
        let env = Envelope::new(types::MIRROR_INPUT, &page).unwrap();
        let BeforePages::Scroll { dy } = env.body().unwrap();
        assert_eq!(dy, 10.0);
        assert_eq!((format!("{page:?}"), format!("{wheel:?}")), ("Scroll(page)".into(), "Scroll".into()));
    }

    #[test]
    fn mirror_input_is_checked() {
        let touch = MirrorInput::Touch { action: TouchAction::Down, x: 0.5, y: 1.0, pointer: 0 };
        assert!(touch.is_valid());
        let env = Envelope::new(types::MIRROR_INPUT, &touch).unwrap();
        assert_eq!(env.body::<MirrorInput>().unwrap(), touch);
        assert!(!MirrorInput::Touch { action: TouchAction::Up, x: 1.5, y: 0.0, pointer: 0 }.is_valid());
        assert!(!MirrorInput::Touch { action: TouchAction::Up, x: f32::NAN, y: 0.0, pointer: 0 }.is_valid());
        assert!(MirrorInput::Key { key: "back".into() }.is_valid());
        assert!(!MirrorInput::Key { key: "power".into() }.is_valid());
        for key in [
            mirror_keys::COPY,
            mirror_keys::CUT,
            mirror_keys::SELECT_ALL,
            mirror_keys::LOCK,
            mirror_keys::SEND,
        ] {
            assert!(MirrorInput::Key { key: key.into() }.is_valid());
        }
        assert!(!MirrorInput::Text { text: String::new() }.is_valid());
        assert!(!format!("{:?}", MirrorInput::Text { text: "secret".into() }).contains("secret"));
    }

    #[test]
    fn pointer_messages_round_trip_and_are_checked() {
        let enter = PointerEnter { edge: PointerEdge::Right, y: 0.25, motion: None };
        assert!(enter.is_valid());
        let env = Envelope::new(types::POINTER_ENTER, &enter).unwrap();
        assert_eq!(env.body::<PointerEnter>().unwrap(), enter);
        assert!(!PointerEnter { y: 1.5, ..enter }.is_valid());
        assert!(!PointerEnter { y: f32::NAN, ..enter }.is_valid());

        let screen = PointerScreen { width: 1080, height: 2400, scale: 2.0 };
        assert!(screen.is_valid());
        assert_eq!(
            Envelope::new(types::POINTER_ENTER, &screen).unwrap().body::<PointerScreen>().unwrap(),
            screen
        );
        assert!(!PointerScreen { width: 0, ..screen }.is_valid());
        assert!(!PointerScreen { scale: 0.0, ..screen }.is_valid());
        assert!(!PointerScreen { scale: f32::INFINITY, ..screen }.is_valid());

        let moved = PointerMove { dx: -12, dy: 40, buttons: 1, wheel: -2 };
        assert!(moved.is_valid());
        assert_eq!(Envelope::new(types::POINTER_MOVE, &moved).unwrap().body::<PointerMove>().unwrap(), moved);
        assert!(!PointerMove { dx: PointerMove::MAX_COUNTS + 1, ..moved }.is_valid());
        assert!(!PointerMove { buttons: 8, ..moved }.is_valid());
        // Buttons and wheel can be left out when nothing's held or turned.
        #[derive(Serialize)]
        struct Bare {
            dx: i32,
            dy: i32,
        }
        let bare = Envelope::new(types::POINTER_MOVE, &Bare { dx: 3, dy: 0 }).unwrap();
        assert_eq!(bare.body::<PointerMove>().unwrap(), PointerMove { dx: 3, dy: 0, buttons: 0, wheel: 0 });

        assert!(PointerAt { x: 0.0, y: 2399.0 }.is_valid());
        assert!(!PointerAt { x: -1.0, y: 0.0 }.is_valid());
    }

    #[test]
    fn a_pcs_mouse_on_another_pcs_screen_is_the_whole_mouse() {
        let mouse = MirrorMouse { x: 0.25, y: 1.0, buttons: MirrorMouse::RIGHT, dx: 0.0, dy: -1.5 };
        assert!(mouse.is_valid());
        let env = Envelope::new(types::MIRROR_MOUSE, &mouse).unwrap();
        assert_eq!(env.body::<MirrorMouse>().unwrap(), mouse);
        // Nothing held and nothing turned can be left out.
        #[derive(Serialize)]
        struct Bare {
            x: f32,
            y: f32,
        }
        let bare = Envelope::new(types::MIRROR_MOUSE, &Bare { x: 0.5, y: 0.5 }).unwrap();
        assert_eq!(
            bare.body::<MirrorMouse>().unwrap(),
            MirrorMouse { x: 0.5, y: 0.5, buttons: 0, dx: 0.0, dy: 0.0 }
        );
        assert!(MirrorMouse { buttons: 31, ..mouse }.is_valid());
        assert!(!MirrorMouse { buttons: 32, ..mouse }.is_valid());
        for off in [-0.01, 1.01, f32::NAN, f32::INFINITY] {
            assert!(!MirrorMouse { x: off, ..mouse }.is_valid(), "{off}");
            assert!(!MirrorMouse { y: off, ..mouse }.is_valid(), "{off}");
        }
        assert!(!MirrorMouse { dy: MirrorMouse::MAX_NOTCHES + 1.0, ..mouse }.is_valid());
        assert!(!MirrorMouse { dx: f32::NAN, ..mouse }.is_valid());
    }

    #[test]
    fn the_edges_a_pointer_comes_in_at_go_by_name() {
        for (edge, name, level) in [
            (PointerEdge::Left, "left", false),
            (PointerEdge::Right, "right", false),
            (PointerEdge::Top, "top", true),
            (PointerEdge::Bottom, "bottom", true),
        ] {
            let value = ciborium::Value::serialized(&edge).unwrap();
            assert_eq!(value, ciborium::Value::Text(name.into()));
            assert_eq!(value.deserialized::<PointerEdge>().unwrap(), edge);
            assert_eq!(edge.is_level(), level);
        }
    }

    #[test]
    fn a_key_pressed_by_its_position_says_no_more_than_it_has_to() {
        let text = |s: &str| ciborium::Value::Text(s.into());
        let q = RemoteInput::Press { at: 0x10, mods: vec![], altgr: false, caps: false };
        let env = Envelope::new(types::REMOTE_INPUT, &q).unwrap();
        assert_eq!(
            env.body_value().unwrap().unwrap(),
            ciborium::Value::Map(vec![
                (text("type"), text("press")),
                (text("at"), ciborium::Value::Integer(0x10.into())),
            ])
        );
        assert_eq!(env.body::<RemoteInput>().unwrap(), q);
        let all = RemoteInput::Press { at: 0xE038, mods: vec![KeyMod::Shift], altgr: true, caps: true };
        let env = Envelope::new(types::REMOTE_INPUT, &all).unwrap();
        assert_eq!(env.body::<RemoteInput>().unwrap(), all);
        for press in [&q, &all] {
            assert!(press.is_valid() && press.is_control_allowed() && !press.is_datagram_allowed());
            // What was typed stays out of the log (v0 §11).
            assert_eq!(format!("{press:?}"), "Press");
        }
    }

    #[test]
    fn only_keys_a_language_gives_their_meaning_are_pressed_by_position() {
        let valid = |at, mods: &[KeyMod]| {
            RemoteInput::Press { at, mods: mods.to_vec(), altgr: false, caps: false }.is_valid()
        };
        // Q, the key beside a European left Shift, Space, the number pad, Caps Lock,
        // Hangul, Yen, and the modifiers.
        for at in [0x10, 0x56, 0x39, 0x47, 0x53, 0xE035, 0x3A, 0x72, 0xF2, 0x7D, 0x2A, 0xE038] {
            assert!(valid(at, &[]), "{at:#x}");
        }
        // Esc, Enter, Num Lock, F1, the arrows, Win, Sleep: by name, or not at all.
        for at in [0, 0x01, 0x1C, 0x45, 0x3B, 0xE048, 0xE05B, 0xE05F, 0xE010, 0x80, 0xFFFF] {
            assert!(!valid(at, &[]), "{at:#x}");
        }
        assert!(valid(0x10, &[KeyMod::Ctrl, KeyMod::Alt, KeyMod::Shift]));
        assert!(!valid(0x10, &[KeyMod::Shift, KeyMod::Shift]));

        let digits: Vec<u8> = (0x47..=0x53).filter_map(key_positions::pad_digit).collect();
        assert_eq!(digits, [7, 8, 9, 4, 5, 6, 1, 2, 3, 0]);
        assert_eq!(key_positions::pad_digit(0x4A), None, "minus");
        assert_eq!(key_positions::pad_digit(0x08), None, "the 7 over the letters");
    }

    #[test]
    fn what_is_held_goes_whole_with_its_number() {
        let text = |s: &str| ciborium::Value::Text(s.into());
        let hold = RemoteInput::Hold {
            n: 7,
            keys: vec!["shift".into(), "w".into()],
            buttons: vec![MouseButton::Left],
        };
        let env = Envelope::new(types::REMOTE_INPUT, &hold).unwrap();
        assert_eq!(
            env.body_value().unwrap().unwrap(),
            ciborium::Value::Map(vec![
                (text("type"), text("hold")),
                (text("n"), ciborium::Value::Integer(7.into())),
                (text("keys"), ciborium::Value::Array(vec![text("shift"), text("w")])),
                (text("buttons"), ciborium::Value::Array(vec![text("left")])),
            ])
        );
        assert_eq!(env.body::<RemoteInput>().unwrap(), hold);
        // On the control stream only, and never with its keys in the log (v0 §11).
        assert!(hold.is_valid() && hold.is_control_allowed() && !hold.is_datagram_allowed());
        assert!(RemoteInput::from_datagram(&hold.to_datagram()).is_err());
        assert_eq!(format!("{hold:?}"), "Hold(2 keys, 1 buttons)");
    }

    #[test]
    fn a_hold_has_a_limit_and_outlives_names_from_a_newer_app() {
        let keys = |n: usize| RemoteInput::Hold { n: 1, keys: vec!["a".into(); n], buttons: vec![] };
        assert!(keys(0).is_valid() && keys(8).is_valid());
        assert!(!keys(9).is_valid());
        assert!(!RemoteInput::Hold { n: 1, keys: vec![], buttons: vec![MouseButton::Left; 4] }.is_valid());

        let text = |s: &str| ciborium::Value::Text(s.into());
        let newer = ciborium::Value::Map(vec![
            (text("type"), text("hold")),
            (text("n"), ciborium::Value::Integer(1.into())),
            (text("keys"), ciborium::Value::Array(vec![text("hyper"), text("w")])),
            (text("buttons"), ciborium::Value::Array(vec![text("back"), text("right")])),
        ]);
        let read: RemoteInput = newer.deserialized().unwrap();
        assert!(read.is_valid());
        let RemoteInput::Hold { keys, buttons, .. } = read else { panic!("a hold") };
        assert_eq!(keys.iter().filter_map(|k| held_keys::known(k)).collect::<Vec<_>>(), ["w"]);
        assert_eq!(buttons, [MouseButton::Right]);
    }

    #[test]
    fn the_keys_that_can_be_held() {
        for key in remote_keys::NAMED.iter().chain(remote_keys::NAMED_WITH_HOLD).chain(remote_keys::SIGNS) {
            assert_eq!(held_keys::known(key), Some(*key));
        }
        for key in ["a", "z", "0", "9", "ctrl", "alt", "shift"] {
            assert_eq!(held_keys::known(key), Some(key));
        }
        // A shortcut's name isn't a key, and names are exact.
        for key in ["copy", "lock", "A", "", "+", "f13", "meta"] {
            assert_eq!(held_keys::known(key), None, "{key}");
        }
        for key in ["ctrl", "alt", "shift", "win"] {
            assert!(held_keys::is_modifier(key));
        }
        assert!(!held_keys::is_modifier("w"));
    }

    #[test]
    fn the_keys_that_came_with_hold_are_known_apart() {
        for key in remote_keys::NAMED_WITH_HOLD.iter().chain(remote_keys::SIGNS) {
            assert!(remote_keys::needs_hold(key, &[]) && remote_keys::needs_hold(key, &[KeyMod::Ctrl]));
            assert!(RemoteInput::Key { key: (*key).into(), mods: vec![KeyMod::Ctrl] }.is_valid(), "{key}");
        }
        for key in remote_keys::NAMED.iter().chain(remote_keys::SHORTCUTS) {
            assert!(!remote_keys::needs_hold(key, &[]), "{key}");
        }
        // A letter on its own is new, a shortcut with it isn't.
        for key in ["j", "7"] {
            assert!(
                remote_keys::needs_hold(key, &[]) && !remote_keys::needs_hold(key, &[KeyMod::Ctrl]),
                "{key}"
            );
        }
    }

    #[test]
    fn a_magnifier_step_is_a_plain_control_input() {
        for (action, name) in
            [(MagnifyAction::In, "in"), (MagnifyAction::Out, "out"), (MagnifyAction::Off, "off")]
        {
            let input = RemoteInput::Magnify { action };
            assert!(input.is_valid() && input.is_control_allowed() && !input.is_datagram_allowed());
            let env = Envelope::new(types::REMOTE_INPUT, &input).unwrap();
            let body = env.body_value().unwrap().unwrap();
            assert_eq!(
                body,
                ciborium::Value::Map(vec![
                    (ciborium::Value::Text("type".into()), ciborium::Value::Text("magnify".into())),
                    (ciborium::Value::Text("action".into()), ciborium::Value::Text(name.into())),
                ])
            );
            assert_eq!(env.body::<RemoteInput>().unwrap(), input);
            assert_eq!(format!("{input:?}"), format!("Magnify({action:?})"));
        }
        // An unknown step is refused, as an older PC refuses the whole input.
        let odd = ciborium::Value::Map(vec![
            (ciborium::Value::Text("type".into()), ciborium::Value::Text("magnify".into())),
            (ciborium::Value::Text("action".into()), ciborium::Value::Text("sideways".into())),
        ]);
        assert!(ciborium::Value::deserialized::<RemoteInput>(&odd).is_err());
        for kind in
            [deck_kinds::ZOOM_IN, deck_kinds::ZOOM_OUT, deck_kinds::MAGNIFIER_OFF, deck_kinds::TOUCHPAD]
        {
            assert!(deck_kinds::ALL.contains(&kind));
            assert!(deck_icons::ALL.contains(&deck_kinds::default_icon(kind)));
        }
    }

    #[test]
    fn remote_input_validates_and_round_trips() {
        // Datagram round-trip for move, scroll, and laser.
        let mv = RemoteInput::Move { dx: 12.5, dy: -8.0 };
        assert!(mv.is_valid() && mv.is_datagram_allowed() && !mv.is_control_allowed());
        let dgram = mv.to_datagram();
        assert_eq!(dgram[0], remote::DATAGRAM_TAG);
        assert_eq!(RemoteInput::from_datagram(&dgram).unwrap(), mv);

        let laser = RemoteInput::Laser { on: true, x: 0.25, y: 0.75 };
        assert_eq!(RemoteInput::from_datagram(&laser.to_datagram()).unwrap(), laser);
        let laser_off = RemoteInput::Laser { on: false, x: 0.0, y: 0.0 };
        assert_eq!(RemoteInput::from_datagram(&laser_off.to_datagram()).unwrap(), laser_off);

        // A controller travels both ways; unplugging it only reliably.
        let pad = RemoteInput::Pad {
            pad: PadState {
                buttons: PadState::A | PadState::LB,
                lt: 255,
                rt: 0,
                lx: -32768,
                ly: 32767,
                rx: 5,
                ry: -5,
            },
        };
        assert!(pad.is_valid() && pad.is_datagram_allowed() && pad.is_control_allowed());
        assert_eq!(RemoteInput::from_datagram(&pad.to_datagram()).unwrap(), pad);
        assert!(RemoteInput::from_datagram(&RemoteInput::PadOff.to_datagram()).is_err());
        let env = Envelope::new(types::REMOTE_INPUT, &RemoteInput::PadOff).unwrap();
        assert_eq!(env.body::<RemoteInput>().unwrap(), RemoteInput::PadOff);
        // Bit 0x0800 isn't a button.
        assert!(!RemoteInput::Pad { pad: PadState { buttons: 0x0800, ..PadState::default() } }.is_valid());

        // Button or key in a datagram is rejected.
        let click = RemoteInput::Button { button: MouseButton::Left, action: ButtonAction::Click };
        assert!(click.is_valid() && click.is_control_allowed() && !click.is_datagram_allowed());
        assert!(RemoteInput::from_datagram(&click.to_datagram()).is_err());
        // An empty datagram is malformed, not too large.
        assert!(matches!(
            RemoteInput::from_datagram(&[remote::DATAGRAM_TAG]),
            Err(crate::ProtocolError::BadMessage(_))
        ));
        assert!(matches!(
            RemoteInput::from_datagram(&[remote::DATAGRAM_TAG; remote::MAX_DATAGRAM_BYTES + 2]),
            Err(crate::ProtocolError::FrameTooLarge(_))
        ));

        // Bounds checks.
        assert!(!RemoteInput::Move { dx: 5000.0, dy: 0.0 }.is_valid());
        assert!(!RemoteInput::Move { dx: f32::NAN, dy: 0.0 }.is_valid());
        assert!(!RemoteInput::Scroll { dx: 0.0, dy: 250.0 }.is_valid());
        assert!(!RemoteInput::Laser { on: true, x: 1.2, y: 0.5 }.is_valid());
        assert!(!RemoteInput::Laser { on: true, x: -0.1, y: 0.5 }.is_valid());

        // Text and keys.
        let text = RemoteInput::Text { text: "Hello 🐝 नमस्ते".into() };
        assert!(text.is_valid());
        assert!(!format!("{text:?}").contains("Hello"));
        assert!(!RemoteInput::Text { text: String::new() }.is_valid());
        assert!(!RemoteInput::Text { text: "bad\nnewline".into() }.is_valid());
        assert!(!RemoteInput::Text { text: "x".repeat(remote::MAX_TEXT_BYTES + 1) }.is_valid());

        for k in remote_keys::NAMED {
            assert!(RemoteInput::Key { key: (*k).into(), mods: vec![] }.is_valid(), "{k}");
        }
        for s in remote_keys::SHORTCUTS {
            assert!(RemoteInput::Key { key: (*s).into(), mods: vec![] }.is_valid(), "{s}");
            assert!(!RemoteInput::Key { key: (*s).into(), mods: vec![KeyMod::Ctrl] }.is_valid(), "{s}");
        }
        assert!(RemoteInput::Key { key: "c".into(), mods: vec![KeyMod::Ctrl] }.is_valid());
        assert!(RemoteInput::Key { key: "z".into(), mods: vec![KeyMod::Ctrl, KeyMod::Shift] }.is_valid());
        assert!(RemoteInput::Key { key: "c".into(), mods: vec![] }.is_valid());
        assert!(!RemoteInput::Key { key: "C".into(), mods: vec![] }.is_valid());
        assert!(!RemoteInput::Key { key: "c".into(), mods: vec![KeyMod::Ctrl, KeyMod::Ctrl] }.is_valid());
        assert!(!RemoteInput::Key { key: "f13".into(), mods: vec![] }.is_valid());
        assert!(!RemoteInput::Key { key: "power".into(), mods: vec![] }.is_valid());

        // Slide round-trip on the control stream.
        let slide = RemoteInput::Slide { action: SlideAction::Next };
        let env = Envelope::new(types::REMOTE_INPUT, &slide).unwrap();
        assert_eq!(env.body::<RemoteInput>().unwrap(), slide);
    }

    #[test]
    fn a_rumble_is_both_motors_and_one_left_out_is_still() {
        let rumble = PadRumble { strong: 255, weak: 40 };
        let env = Envelope::new(types::REMOTE_RUMBLE, &rumble).unwrap();
        assert_eq!(env.body::<PadRumble>().unwrap(), rumble);
        let none =
            Envelope::new(types::REMOTE_RUMBLE, &std::collections::BTreeMap::<String, u8>::new()).unwrap();
        assert_eq!(none.body::<PadRumble>().unwrap(), PadRumble::default());
    }

    #[test]
    fn touch_gestures_round_trip_by_name() {
        let input = RemoteInput::Gesture { gesture: TouchGesture::SwitcherNext };
        assert!(input.is_valid());
        assert_eq!(format!("{input:?}"), "Gesture(SwitcherNext)");
        let env = Envelope::new(types::REMOTE_INPUT, &input).unwrap();
        let back: RemoteInput = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, input);
    }

    #[test]
    fn mirror_input_gamepad_round_trips_and_validates() {
        let gp = MirrorInput::Gamepad {
            buttons: 0x1001,
            lx: -12345,
            ly: 23456,
            rx: 0,
            ry: -32768,
            lt: 128,
            rt: 255,
        };
        assert!(gp.is_valid());
        assert_eq!(format!("{gp:?}"), "Gamepad(0x1001)");
        let env = mirror_input_envelope(&gp, mirror::SCREEN).unwrap();
        let back: MirrorInput = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, gp);

        let env_app = mirror_input_envelope(&gp, 2).unwrap();
        let back_app: MirrorInput = Envelope::from_cbor(&env_app.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back_app, gp);
    }
}
