// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;

    fn notification() -> Notification {
        Notification {
            key: "0|com.example|1|null|10123".into(),
            app: "com.example".into(),
            app_name: "Example".into(),
            title: Some("Sam".into()),
            text: Some("Lunch?".into()),
            sub: None,
            when: 1_760_000_000_000,
            actions: vec![NotificationAction { id: "0".into(), title: "Reply".into(), reply: true }],
            silent: false,
            ongoing: false,
            sounded: false,
            lock_screen: Default::default(),
            icon: Some(vec![0x89, b'P', b'N', b'G']),
            image: None,
            live: None,
            conversation: None,
        }
    }

    #[test]
    fn ongoing_is_only_sent_when_set_and_older_phones_read_as_dismissable() {
        let has_field = |env: &Envelope| match env.body_value().unwrap() {
            Some(ciborium::Value::Map(fields)) => fields.iter().any(|(k, _)| k.as_text() == Some("ongoing")),
            _ => false,
        };
        let plain = Envelope::new(types::NOTIFY_POSTED, &notification()).unwrap();
        assert!(!has_field(&plain));
        assert!(!plain.body::<Notification>().unwrap().ongoing);
        let sticky =
            Envelope::new(types::NOTIFY_POSTED, &Notification { ongoing: true, ..notification() }).unwrap();
        assert!(has_field(&sticky));
        assert!(sticky.body::<Notification>().unwrap().ongoing);
    }

    #[test]
    fn notification_sound_is_opt_in_on_the_wire() {
        let silent = Envelope::new(types::NOTIFY_POSTED, &notification()).unwrap();
        let Some(ciborium::Value::Map(fields)) = silent.body_value().unwrap() else {
            panic!("expected a notification map");
        };
        assert!(fields.iter().all(|(key, _)| key.as_text() != Some("sounded")));
        assert!(!silent.body::<Notification>().unwrap().sounded);

        let sounded = Notification { sounded: true, ..notification() };
        let payload = Envelope::new(types::NOTIFY_POSTED, &sounded).unwrap();
        assert_eq!(payload.body::<Notification>().unwrap(), sounded);
    }

    #[test]
    fn the_lock_screen_is_only_named_when_it_hides_something() {
        let sent = |lock_screen| {
            let n = Notification { lock_screen, ..notification() };
            let env = Envelope::new(types::NOTIFY_POSTED, &n).unwrap();
            assert_eq!(env.body::<Notification>().unwrap(), n);
            let Some(ciborium::Value::Map(fields)) = env.body_value().unwrap() else {
                panic!("expected a notification map");
            };
            fields.into_iter().find(|(k, _)| k.as_text() == Some("lock_screen")).map(|(_, v)| v)
        };
        assert_eq!(sent(LockScreen::Shown), None, "as an older phone sends it");
        assert_eq!(sent(LockScreen::Private), Some(ciborium::Value::Text("private".into())));
        assert_eq!(sent(LockScreen::Secret), Some(ciborium::Value::Text("secret".into())));
        // Something newer hides it rather than shows it.
        let newer: LockScreen = ciborium::Value::Text("on_a_watch".into()).deserialized().unwrap();
        assert_eq!(newer, LockScreen::Secret);
    }

    #[test]
    fn notifications_round_trip_with_binary_icons() {
        let n = notification();
        let env = Envelope::new(types::NOTIFY_POSTED, &n).unwrap();
        // The icon travels as a CBOR byte string, not an array of numbers.
        let body_val = env.body_value().unwrap();
        let icon = match &body_val {
            Some(ciborium::Value::Map(fields)) => fields.iter().find(|(k, _)| k.as_text() == Some("icon")),
            _ => None,
        };
        assert!(matches!(icon, Some((_, ciborium::Value::Bytes(_)))));
        let back: Notification = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, n);
    }

    #[test]
    fn sanitizing_enforces_the_limits() {
        let mut n = notification();
        n.title = Some("é".repeat(300));
        n.text = Some("  ".into());
        n.actions = (0..8)
            .map(|i| NotificationAction { id: i.to_string(), title: "Go".into(), reply: false })
            .collect();
        n.actions.push(NotificationAction { id: String::new(), title: "No id".into(), reply: false });
        n.icon = Some(vec![0; notify_limits::ICON_BYTES + 1]);
        n.image = Some(vec![0; notify_limits::IMAGE_BYTES + 1]);
        let n = n.sanitized().unwrap();
        assert_eq!(n.title.unwrap().chars().count(), notify_limits::TITLE_CHARS);
        assert_eq!(n.text, None, "blank text is dropped");
        assert_eq!(n.actions.len(), notify_limits::ACTIONS);
        assert_eq!(n.icon, None);
        assert_eq!(n.image, None);

        let jpeg = |width: u16, height: u16| {
            vec![
                0xff,
                0xd8,
                0xff,
                0xc0,
                0x00,
                0x0b,
                8,
                (height >> 8) as u8,
                height as u8,
                (width >> 8) as u8,
                width as u8,
                1,
                1,
                0x11,
                0,
                0xff,
                0xd9,
            ]
        };
        let mut n = notification();
        n.image = Some(jpeg(512, 512));
        assert!(n.sanitized().unwrap().image.is_some());
        n = notification();
        n.image = Some(jpeg(513, 512));
        assert_eq!(n.sanitized().unwrap().image, None);
        n = notification();
        n.image = Some(vec![0xff, 0xd8]);
        assert_eq!(n.sanitized().unwrap().image, None);
    }

    #[test]
    fn conversation_notifications_are_sanitized_and_hide_content_in_debug() {
        let mut n = notification();
        n.conversation = Some(NotificationConversation {
            v: 1,
            id: None,
            unnamed: false,
            title: "Design Team".into(),
            group: true,
            avatar: Some(vec![0xff, 0xd8]),
            messages: (0..30)
                .map(|i| NotificationChatMessage {
                    sender: Some(format!("Sender {i}")),
                    text: format!("Message {i}"),
                    time: 1_760_000_000_000 + i,
                    self_sent: i % 2 == 0,
                    avatar: Some(vec![0; if i == 29 { notify_limits::AVATAR_BYTES + 1 } else { 4 }]),
                })
                .collect(),
        });
        let shown = format!("{n:?} {:?}", n.conversation);
        assert!(!shown.contains("Design Team") && !shown.contains("Message 29"), "{shown}");
        let clean = n.sanitized().unwrap();
        let conv = clean.conversation.unwrap();
        assert_eq!(conv.messages.len(), notify_limits::CONVERSATION_MESSAGES);
        assert_eq!(conv.messages[0].text, "Message 5", "keeps newest messages");
        assert_eq!(conv.messages[1].sender, None, "self-sent messages drop sender name");
        assert_eq!(conv.messages.last().unwrap().avatar, None, "oversized avatar is dropped");
    }

    #[test]
    fn notifications_without_content_or_key_are_dropped() {
        let mut n = notification();
        n.title = None;
        n.text = Some(" ".into());
        assert_eq!(n.sanitized(), None);
        let mut n = notification();
        n.key = String::new();
        assert_eq!(n.sanitized(), None);
    }

    #[test]
    fn debug_output_hides_content() {
        let shown = format!("{:?}", notification());
        assert!(!shown.contains("Lunch") && !shown.contains("Sam"), "{shown}");
        let action = NotifyAction {
            key: "k".into(),
            action: "0".into(),
            reply: Some("secret".into()),
            chat: None,
            label: None,
        };
        assert!(!format!("{action:?}").contains("secret"));
    }

    #[test]
    fn live_notification_round_trips_and_sanitizes() {
        let live = NotificationLive {
            v: 1,
            progress: Some(72),
            max: Some(100),
            indeterminate: false,
            chip: Some("4 min".into()),
            segments: vec![
                LiveSegment { length: 50, color: Some(0xFF4C_AF50) },
                LiveSegment { length: 50, color: None },
            ],
            points: vec![LivePoint { position: 50, color: Some(0xFFFF_C107) }],
            chronometer: true,
            countdown: true,
        };
        let mut n = notification();
        n.live = Some(live.clone());
        assert!(!format!("{live:?}").contains("4 min"));
        let env = Envelope::new(types::NOTIFY_POSTED, &n).unwrap();
        let back: Notification = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back.sanitized(), Some(n));

        // Unknown schema version or empty live metadata drops cleanly.
        assert!(NotificationLive { v: 2, ..live.clone() }.sanitized().is_none());
        assert!(NotificationLive::default().sanitized().is_none());

        // Indeterminate clears determinate progress/max; progress > max clamps to max.
        let ind = NotificationLive {
            v: 1,
            progress: Some(40),
            max: Some(100),
            indeterminate: true,
            ..Default::default()
        }
        .sanitized()
        .unwrap();
        assert_eq!(ind.progress, None);
        assert_eq!(ind.max, None);
        assert!(ind.indeterminate);

        let clamped = NotificationLive {
            v: 1,
            progress: Some(150),
            max: Some(100),
            chip: Some("  Arriving\nsoon  ".into()),
            segments: vec![LiveSegment { length: 0, color: None }, LiveSegment { length: 100, color: None }],
            countdown: true,
            chronometer: false,
            ..Default::default()
        }
        .sanitized()
        .unwrap();
        assert_eq!(clamped.progress, Some(100));
        assert_eq!(clamped.chip.as_deref(), Some("Arrivingsoon"));
        assert_eq!(clamped.segments, vec![LiveSegment { length: 100, color: None }]);
        assert!(!clamped.countdown);
    }
}
