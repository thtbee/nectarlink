// SPDX-License-Identifier: MPL-2.0
//! The conversions between the core's types and the records the app gets
//! through UniFFI, pinned before this crate is split into modules: what goes
//! to the core and back comes out the same, every enum variant maps to its
//! namesake, and every core error lands on the variant the app acts on.

use nectarlink_core as core;

use super::*;

/// The app's value, through the core's type and back.
fn round_trip<F, C>(value: F) -> F
where
    F: Clone + From<C>,
    C: From<F>,
{
    F::from(C::from(value))
}

fn assert_round_trips<F, C>(values: impl IntoIterator<Item = F>)
where
    F: Clone + PartialEq + std::fmt::Debug + From<C>,
    C: From<F>,
{
    for value in values {
        assert_eq!(round_trip::<F, C>(value.clone()), value, "{}", std::any::type_name::<F>());
    }
}

fn unexpected() -> uniffi::UnexpectedUniFFICallbackError {
    uniffi::UnexpectedUniFFICallbackError { reason: "boom".into() }
}

// ---- Both ways ----

#[test]
fn enums_round_trip_every_variant() {
    use MediaAction as M;
    assert_round_trips::<_, core::MediaAction>([M::Play, M::Pause, M::Next, M::Previous, M::Seek]);
    use ProximityLevel as P;
    assert_round_trips::<_, core::ProximityLevel>([P::Room, P::Network, P::Desk]);
    use TimelineKind as T;
    assert_round_trips::<_, core::TimelineKind>([
        T::File,
        T::Clip,
        T::Link,
        T::Photo,
        T::Recording,
        T::Session,
        T::Message,
    ]);
    use DeviceKind as D;
    assert_round_trips::<_, core::DeviceKind>([
        D::Phone,
        D::Tablet,
        D::Desktop,
        D::Laptop,
        D::Server,
        D::Unknown,
    ]);
    use PowerLevel as L;
    assert_round_trips::<_, core::PowerLevel>([L::Basic, L::Assist, L::Elevated, L::NotApplicable]);
}

#[test]
fn a_power_level_the_core_doesnt_know_reads_as_basic() {
    assert_eq!(PowerLevel::from(core::PowerLevel::Unknown), PowerLevel::Basic);
}

#[test]
fn media_players_round_trip_with_every_action_by_its_wire_name() {
    let player = MediaPlayer {
        id: "spotify".into(),
        app: "Spotify".into(),
        title: Some("Song".into()),
        artist: Some("Artist".into()),
        album: None,
        playing: true,
        duration: Some(200_000),
        position: Some(12_000),
        actions: vec![
            MediaAction::Play,
            MediaAction::Pause,
            MediaAction::Next,
            MediaAction::Previous,
            MediaAction::Seek,
        ],
        art_key: Some("k1".into()),
        art: Some(vec![1, 2, 3]),
    };
    let on_wire = core::MediaPlayer::from(player.clone());
    assert_eq!(on_wire.actions, ["play", "pause", "next", "previous", "seek"]);
    assert_eq!(MediaPlayer::from(on_wire), player);
    // An action this app doesn't know yet is left out, not an error.
    let mut newer = core::MediaPlayer::from(player.clone());
    newer.actions.push("shuffle".into());
    assert_eq!(MediaPlayer::from(newer).actions, player.actions);
}

#[test]
fn proximity_settings_and_phone_toggles_round_trip() {
    assert_round_trips::<_, core::ProximitySettings>([
        ProximitySettings {
            notify: true,
            control: false,
            clipboard: true,
            level: ProximityLevel::Desk,
            desk_enter: Some(-58),
        },
        ProximitySettings {
            notify: false,
            control: true,
            clipboard: false,
            level: ProximityLevel::Room,
            desk_enter: None,
        },
    ]);
    assert_round_trips::<_, core::PhoneToggles>([
        PhoneToggles {
            dnd: true,
            ringer: "vibrate".into(),
            flashlight: Some(false),
            volume: 7,
            brightness: 128,
            wifi: true,
            bluetooth: false,
            location: Some(true),
            ring_volume: Some(70),
            notification_volume: Some(50),
            alarm_volume: Some(90),
            auto_brightness: Some(true),
        },
        PhoneToggles {
            dnd: false,
            ringer: "normal".into(),
            flashlight: None,
            volume: 0,
            brightness: 255,
            wifi: false,
            bluetooth: true,
            location: None,
            ring_volume: None,
            notification_volume: None,
            alarm_volume: None,
            auto_brightness: None,
        },
    ]);
}

#[test]
fn mirror_input_round_trips_every_kind() {
    assert_round_trips::<_, core::MirrorInput>([
        MirrorInputEvent::Touch { action: TouchPhase::Down, x: 0.25, y: 0.5, pointer: 0 },
        MirrorInputEvent::Touch { action: TouchPhase::Move, x: 0.5, y: 0.75, pointer: 1 },
        MirrorInputEvent::Touch { action: TouchPhase::Up, x: 1.0, y: 0.0, pointer: 2 },
        MirrorInputEvent::Scroll { x: 0.5, y: 0.5, dx: -1.5, dy: 3.0, page: false },
        MirrorInputEvent::Scroll { x: 0.5, y: 0.5, dx: 0.0, dy: -10.0, page: true },
        MirrorInputEvent::Key { key: "back".into() },
        MirrorInputEvent::Text { text: "héllo".into() },
        MirrorInputEvent::Gamepad { buttons: 0b101, lx: -100, ly: 100, rx: 0, ry: -32768, lt: 0, rt: 255 },
        MirrorInputEvent::Mouse { x: 0.25, y: 0.75, buttons: 2, dx: 0.0, dy: 1.5, away: false },
    ]);
}

#[test]
fn device_info_and_battery_round_trip_when_already_clean() {
    let screen = ScreenShape {
        v: 1,
        aspect: 0.5,
        corners: Some(ScreenCorners { tl: 0.125, tr: 0.125, br: 0.25, bl: 0.25 }),
        cutouts: vec![ScreenRect { x: 0.25, y: 0.0, w: 0.5, h: 0.25 }],
        cutout_path: Some("M 0 0 L 10 0 Z".into()),
    };
    assert_round_trips::<_, core::ScreenRect>([ScreenRect { x: 0.25, y: 0.5, w: 0.5, h: 0.25 }]);
    assert_round_trips::<_, core::ScreenCorners>([ScreenCorners { tl: 0.1, tr: 0.2, br: 0.3, bl: 0.4 }]);
    assert_round_trips::<_, core::ScreenShape>([screen.clone()]);
    assert_round_trips::<_, core::DeviceInfo>([
        DeviceInfo {
            name: "Pixel 9".into(),
            kind: DeviceKind::Phone,
            os: "android".into(),
            os_version: "15".into(),
            model: Some("Pixel 9".into()),
            accent: Some(0x00FF_8800),
            screen: Some(screen),
            install_id: Some("0123456789abcdef0123456789abcdef".into()),
        },
        DeviceInfo {
            name: "Desk".into(),
            kind: DeviceKind::Desktop,
            os: "windows".into(),
            os_version: "11".into(),
            model: None,
            accent: None,
            screen: None,
            install_id: None,
        },
    ]);
    assert_round_trips::<_, core::Battery>([
        Battery {
            level: 80,
            charging: true,
            plugged: Some("usb".into()),
            full_in: Some(45),
            cell_bars: Some(3),
            cell_type: Some("5G".into()),
            wifi_bars: Some(4),
            unplug_at: Some(80),
            plug_in_at: Some(20),
            saver: true,
        },
        Battery {
            level: 5,
            charging: false,
            plugged: None,
            full_in: None,
            cell_bars: None,
            cell_type: None,
            wifi_bars: None,
            unplug_at: None,
            plug_in_at: None,
            saver: false,
        },
    ]);
}

#[test]
fn what_the_app_sends_is_cleaned_on_the_way_in() {
    let wild = Battery {
        level: 150,
        charging: false,
        plugged: Some("toaster".into()),
        full_in: Some(30),
        cell_bars: Some(9),
        cell_type: Some("  5G\n".into()),
        wifi_bars: Some(7),
        unplug_at: None,
        plug_in_at: None,
        saver: false,
    };
    let clean = round_trip::<_, core::Battery>(wild);
    assert_eq!(clean.level, 100);
    assert_eq!(clean.plugged, None);
    assert_eq!(clean.full_in, None, "no time to full while not charging");
    assert_eq!((clean.cell_bars, clean.wifi_bars), (Some(4), Some(4)));
    assert_eq!(clean.cell_type.as_deref(), Some("5G"));

    let info = DeviceInfo {
        name: "Pixel 9".into(),
        kind: DeviceKind::Phone,
        os: "android".into(),
        os_version: "15".into(),
        model: Some(String::new()),
        accent: None,
        screen: Some(ScreenShape { v: 99, aspect: 0.5, corners: None, cutouts: vec![], cutout_path: None }),
        install_id: Some("not-an-install-id".into()),
    };
    let clean = round_trip::<_, core::DeviceInfo>(info);
    assert_eq!(clean.model, None);
    assert_eq!(clean.screen, None, "a screen shape of an unknown version is dropped");
    assert_eq!(clean.install_id, None);
}

#[test]
fn notifications_round_trip_with_live_items_and_conversations() {
    let live = NotificationLive {
        v: 1,
        progress: Some(40),
        max: Some(100),
        indeterminate: false,
        chip: Some("12 min".into()),
        segments: vec![
            LiveSegment { length: 60, color: Some(0xFF00_FF00) },
            LiveSegment { length: 40, color: None },
        ],
        points: vec![
            LivePoint { position: 60, color: Some(0xFFFF_0000) },
            LivePoint { position: 90, color: None },
        ],
        chronometer: false,
        countdown: true,
    };
    let conversation = NotificationConversation {
        v: 1,
        id: None,
        unnamed: false,
        title: "Family".into(),
        group: true,
        avatar: Some(vec![9, 9]),
        messages: vec![
            NotificationChatMessage {
                sender: Some("Sam".into()),
                text: "On my way".into(),
                time: 1_700_000_000_000,
                self_sent: false,
                avatar: Some(vec![1]),
            },
            NotificationChatMessage {
                sender: None,
                text: "See you".into(),
                time: 1_700_000_060_000,
                self_sent: true,
                avatar: None,
            },
        ],
    };
    assert_round_trips::<_, core::LiveSegment>(live.segments.clone());
    assert_round_trips::<_, core::LivePoint>(live.points.clone());
    assert_round_trips::<_, core::NotificationLive>([live.clone()]);
    assert_round_trips::<_, core::NotificationChatMessage>(conversation.messages.clone());
    assert_round_trips::<_, core::NotificationConversation>([conversation.clone()]);
    assert_round_trips::<_, core::Notification>([
        Notification {
            key: "0|com.chat|1|null|10001".into(),
            app: "com.chat".into(),
            app_name: "Chat".into(),
            title: Some("Family".into()),
            text: Some("See you".into()),
            sub: Some("3 new".into()),
            when: 1_700_000_060_000,
            actions: vec![
                NotificationAction { id: "reply".into(), title: "Reply".into(), reply: true },
                NotificationAction { id: "read".into(), title: "Mark as read".into(), reply: false },
            ],
            silent: false,
            sounded: true,
            icon: Some(vec![1, 2]),
            image: Some(vec![3, 4]),
            live: Some(live),
            conversation: Some(conversation),
            ongoing: true,
        },
        Notification {
            key: "k".into(),
            app: "com.mail".into(),
            app_name: "Mail".into(),
            title: None,
            text: None,
            sub: None,
            when: 0,
            actions: vec![],
            silent: true,
            sounded: false,
            icon: None,
            image: None,
            live: None,
            conversation: None,
            ongoing: false,
        },
    ]);
    assert_round_trips::<_, core::TaskNotify>([
        TaskNotify {
            id: "t1".into(),
            title: "cargo build".into(),
            active: true,
            elapsed_ms: 1500,
            exit_code: None,
        },
        TaskNotify {
            id: "t2".into(),
            title: "tests".into(),
            active: false,
            elapsed_ms: 90_000,
            exit_code: Some(1),
        },
    ]);
}

#[test]
fn small_records_round_trip() {
    assert_round_trips::<_, core::SmsAttachment>([SmsAttachment {
        mime: "image/jpeg".into(),
        data: vec![0xFF, 0xD8],
    }]);
    assert_round_trips::<_, core::RecordingMarker>([
        RecordingMarker { at_ms: 1_000, label: Some("Chorus".into()) },
        RecordingMarker { at_ms: 0, label: None },
    ]);
    assert_round_trips::<_, core::diag::send::Outgoing>([OutgoingReport {
        rid: "r1".into(),
        body: "{}".into(),
        proof: "p".into(),
        at: 1_700_000_000,
        reply_key: "k".into(),
    }]);
}

// ---- One way ----

#[test]
fn core_enums_map_to_their_namesakes() {
    use nectarlink_core::QueueKind as Q;
    for kind in [
        Q::Files,
        Q::Folder,
        Q::Clipboard,
        Q::ClipboardImage,
        Q::Link,
        Q::HandoffDocument,
        Q::Recording,
        Q::TaskNotify,
        Q::CameraRequest,
    ] {
        assert_eq!(format!("{:?}", FfiQueueKind::from(kind)), format!("{kind:?}"));
    }
    use nectarlink_core::ClipKind as K;
    for kind in [K::WebLink, K::StreetAddress, K::PhoneNumber, K::TrackingNumber, K::Email] {
        assert_eq!(format!("{:?}", ClipKind::from(kind)), format!("{kind:?}"));
    }
    use nectarlink_core::HandoffKind as H;
    for kind in [H::WebLink, H::VideoLink, H::MapLocation] {
        assert_eq!(format!("{:?}", HandoffKind::from(kind)), format!("{kind:?}"));
    }
    assert_eq!(ClipboardItemKind::from(core::ClipboardItemKind::Text), ClipboardItemKind::Text);
    assert_eq!(ClipboardItemKind::from(core::ClipboardItemKind::Image), ClipboardItemKind::Image);
    use nectarlink_core::unlock::PcUnlockRefusal as R;
    for reason in [R::Off, R::Away, R::NotLocked, R::PasswordFirst, R::NotEnrolled, R::NotReady, R::Busy] {
        assert_eq!(format!("{:?}", PcUnlockRefusal::from(reason)), format!("{reason:?}"));
    }
    use MirrorEndReason as E;
    for reason in [
        E::Stopped,
        E::StoppedHere,
        E::StoppedByViewer,
        E::BankingPause,
        E::CaptureEnded,
        E::CaptureFailed,
        E::BadPacket,
        E::Replaced,
    ] {
        assert_eq!(format!("{:?}", core::MirrorEndReason::from(reason)), format!("{reason:?}"));
    }
}

#[test]
fn queue_statuses_and_pairing_failures_keep_their_reasons() {
    assert_eq!(FfiQueueStatus::from(core::QueueStatus::Waiting), FfiQueueStatus::Waiting);
    assert_eq!(FfiQueueStatus::from(core::QueueStatus::Sending), FfiQueueStatus::Sending);
    assert_eq!(
        FfiQueueStatus::from(core::QueueStatus::Failed { why: core::NotSent::Unreachable }),
        FfiQueueStatus::Failed { why: FfiNotSent::Unreachable }
    );
    assert_eq!(
        FfiQueueStatus::from(core::QueueStatus::Expired { why: core::NotSent::ExpiredDay }),
        FfiQueueStatus::Expired { why: FfiNotSent::ExpiredDay }
    );
    use nectarlink_core::PairingFailure as F;
    assert_eq!(PairingFailure::from(F::Rejected), PairingFailure::Rejected);
    assert_eq!(PairingFailure::from(F::Declined), PairingFailure::Declined);
    assert_eq!(PairingFailure::from(F::Cancelled), PairingFailure::Cancelled);
    assert_eq!(PairingFailure::from(F::Expired), PairingFailure::Expired);
    assert_eq!(PairingFailure::from(F::Unreachable), PairingFailure::Unreachable);
    assert_eq!(PairingFailure::from(F::NotPairing), PairingFailure::NotPairing);
    assert_eq!(PairingFailure::from(F::Other("x".into())), PairingFailure::Other { message: "x".into() });
    use nectarlink_core::PairingUnreached as U;
    assert_eq!(PairingUnreached::from(U::NoNetwork), PairingUnreached::NoNetwork);
    assert_eq!(PairingUnreached::from(U::OtherNetwork), PairingUnreached::OtherNetwork);
    assert_eq!(PairingUnreached::from(U::ShutOut), PairingUnreached::ShutOut);
    assert_eq!(PairingUnreached::from(U::NoAnswer), PairingUnreached::NoAnswer);
}

#[test]
fn links_say_which_path_they_use() {
    use nectarlink_core::ConnectionPath as P;
    let online = |path| Link::from(LinkState::Online { path, rtt_ms: 12 });
    let flags = |link: Link| match link {
        Link::Online { relayed, usb, bluetooth, usb_network, rtt_ms } => {
            assert_eq!(rtt_ms, 12);
            (relayed, usb, bluetooth, usb_network)
        }
        other => panic!("not online: {other:?}"),
    };
    assert_eq!(flags(online(P::Lan)), (false, false, false, false));
    assert_eq!(flags(online(P::Relay)), (true, false, false, false));
    assert_eq!(flags(online(P::Usb)), (false, true, false, false));
    assert_eq!(flags(online(P::Bluetooth)), (false, false, true, false));
    assert_eq!(flags(online(P::UsbNetwork)), (false, false, false, true));
    assert_eq!(Link::from(LinkState::Connecting), Link::Connecting);
    assert_eq!(
        Link::from(LinkState::Offline { last_seen: Some(1_700_000_000) }),
        Link::Offline { last_seen: Some(1_700_000_000) }
    );
}

#[test]
fn records_for_the_app_keep_every_field() {
    let id = DeviceId([7; 32]);
    let entry = ClipboardHistoryEntry::from(core::ClipboardHistoryEntry {
        id: "c1".into(),
        kind: core::ClipboardItemKind::Image,
        text: String::new(),
        mime: Some("image/png".into()),
        device_name: "Desk".into(),
        device_id: Some(id),
        incoming: true,
        timestamp: 1_700_000_000,
        pinned: true,
    });
    assert_eq!(
        entry,
        ClipboardHistoryEntry {
            id: "c1".into(),
            kind: ClipboardItemKind::Image,
            text: String::new(),
            mime: Some("image/png".into()),
            device_name: "Desk".into(),
            incoming: true,
            timestamp: 1_700_000_000,
            pinned: true,
        }
    );
    let counts = DataRetentionCounts::from(core::DataRetentionCounts {
        clipboard_items: 1,
        clipboard_bytes: 2,
        timeline_items: 3,
        timeline_retention_days: 4,
        chat_threads: 5,
        chat_messages: 6,
        received_file_records: 7,
    });
    assert_eq!(
        counts,
        DataRetentionCounts {
            clipboard_items: 1,
            clipboard_bytes: 2,
            timeline_items: 3,
            timeline_retention_days: 4,
            chat_threads: 5,
            chat_messages: 6,
            received_file_records: 7,
        }
    );
    let peer = LocalSendPeer::from(core::LocalSendPeer {
        id,
        alias: "Nice Mango".into(),
        device_model: Some("Pixel".into()),
        device_type: "mobile".into(),
        fingerprint: "ab12".into(),
        ip: "192.168.1.20".into(),
        port: 53317,
        protocol: "https".into(),
    });
    assert_eq!(peer.id, id.to_string(), "device IDs reach the app as their text form");
    assert_eq!(
        (peer.alias.as_str(), peer.device_model.as_deref(), peer.device_type.as_str()),
        ("Nice Mango", Some("Pixel"), "mobile")
    );
    assert_eq!((peer.ip.as_str(), peer.port, peer.protocol.as_str()), ("192.168.1.20", 53317, "https"));
    assert_eq!(peer.fingerprint, "ab12");
    let timeline = TimelineEntry::from(core::TimelineEntry {
        id: 42,
        kind: core::TimelineKind::File,
        device_id: id,
        device_name: "Desk".into(),
        incoming: false,
        timestamp: 1_700_000_000,
        title: "report.pdf".into(),
        detail: "1 MB".into(),
        target: "C:/report.pdf".into(),
        size_bytes: 1_048_576,
        duration_secs: 0,
        ref_id: Some("t:1".into()),
        clip_available: false,
    });
    assert_eq!(
        timeline,
        TimelineEntry {
            id: 42,
            kind: TimelineKind::File,
            device_id: id.to_string(),
            device_name: "Desk".into(),
            incoming: false,
            timestamp: 1_700_000_000,
            title: "report.pdf".into(),
            detail: "1 MB".into(),
            target: "C:/report.pdf".into(),
            size_bytes: 1_048_576,
            duration_secs: 0,
            ref_id: Some("t:1".into()),
            clip_available: false,
            image_data_url: None,
        }
    );
}

// ---- Errors ----

#[test]
fn every_core_error_maps_to_the_variant_the_app_acts_on() {
    use NectarlinkError as N;
    use nectarlink_core::Error as E;
    let io = std::io::Error::other("disk full");
    let io_text = io.to_string();
    let Err(not_a_link) = core::PairingUri::parse("https://example.com") else {
        panic!("a web address isn't a pairing link");
    };
    let cases = [
        (E::NotPaired, N::NotPaired),
        (E::Offline, N::Offline),
        (E::Denied, N::Denied),
        // The phone being away reads as a denial to the app.
        (E::PhoneAway, N::Denied),
        (E::PointerBusy, N::Denied),
        (E::Declined, N::Declined),
        (E::Cancelled, N::Declined),
        (E::Timeout, N::Timeout),
        (E::VersionTooOld { side: core::Side::Local }, N::VersionTooOld { this_device: true }),
        (E::VersionTooOld { side: core::Side::Remote }, N::VersionTooOld { this_device: false }),
        (E::Unsupported, N::Unsupported),
        (E::AsksFirst, N::Unsupported),
        (E::NotFound, N::NotFound),
        (E::TooLarge, N::TooLarge),
        (
            E::QueueFull(core::QueueFullError {
                kind: core::QueueFullKind::BytesLimit,
                requested: 12_000,
                used: 3_000,
                limit: 10_000,
            }),
            N::QueueFull { kind: QueueFullKind::BytesLimit, requested: 12_000, used: 3_000, limit: 10_000 },
        ),
        (
            E::QueueFull(core::QueueFullError {
                kind: core::QueueFullKind::TooManyItems,
                requested: 1,
                used: 200,
                limit: 200,
            }),
            N::QueueFull { kind: QueueFullKind::TooManyItems, requested: 1, used: 200, limit: 200 },
        ),
        (
            E::QueueFull(core::QueueFullError {
                kind: core::QueueFullKind::ClipboardImageTooLarge,
                requested: 60_000_000,
                used: 0,
                limit: 52_428_800,
            }),
            N::QueueFull {
                kind: QueueFullKind::ClipboardImageTooLarge,
                requested: 60_000_000,
                used: 0,
                limit: 52_428_800,
            },
        ),
        (E::NotPairing, N::NotPairing),
        (E::InvalidPairingLink(not_a_link), N::InvalidPairingLink),
        (E::Network("reset".into()), N::Network { reason: "reset".into() }),
        (E::Storage("locked".into()), N::Storage { reason: "locked".into() }),
        (E::Io(io), N::Storage { reason: io_text }),
        (E::Protocol("bad frame".into()), N::Internal { reason: "bad frame".into() }),
        (E::Internal("oops".into()), N::Internal { reason: "oops".into() }),
        (
            E::PcUnlockRefused(core::unlock::PcUnlockRefusal::NotLocked),
            N::PcUnlockRefused { reason: PcUnlockRefusal::NotLocked },
        ),
    ];
    for (core_error, expected) in cases {
        let shown = core_error.to_string();
        assert_eq!(NectarlinkError::from(core_error), expected, "{shown}");
    }
}

#[test]
fn the_apps_failures_map_to_the_cores_errors() {
    use UnlockRefusal as U;
    use nectarlink_core::unlock::KeyRefusal as K;
    for (refusal, expected) in [
        (U::Declined, K::Declined),
        (U::Unsupported, K::Unsupported),
        (U::KeyGone, K::KeyGone),
        (U::Dismissed, K::Dismissed),
    ] {
        assert_eq!(K::from(refusal), expected);
    }
    use nectarlink_core::NotificationError as NE;
    assert_eq!(NE::from(NotificationFailure::NotFound), NE::NotFound);
    assert_eq!(NE::from(NotificationFailure::Unsupported), NE::Unsupported);
    assert_eq!(NE::from(NotificationFailure::Failed { reason: "r".into() }), NE::Failed("r".into()));
    use nectarlink_core::MediaError as ME;
    assert_eq!(ME::from(MediaFailure::NotFound), ME::NotFound);
    assert_eq!(ME::from(MediaFailure::Unsupported), ME::Unsupported);
    assert_eq!(ME::from(MediaFailure::Failed { reason: "r".into() }), ME::Failed("r".into()));
    use nectarlink_core::StorageError as SE;
    assert_eq!(SE::from(StorageFailure::NotFound), SE::NotFound);
    assert_eq!(SE::from(StorageFailure::Denied), SE::Denied);
    assert_eq!(SE::from(StorageFailure::Invalid { reason: "..".into() }), SE::Invalid("..".into()));
    assert_eq!(SE::from(StorageFailure::NoSpace), SE::NoSpace);
    assert_eq!(SE::from(StorageFailure::Unsupported), SE::Unsupported);
    assert_eq!(SE::from(StorageFailure::Failed { reason: "r".into() }), SE::Failed("r".into()));
}

#[test]
fn an_exception_in_the_app_maps_to_a_safe_failure() {
    assert_eq!(NectarlinkError::from(unexpected()), NectarlinkError::Internal { reason: "boom".into() });
    // Declined, so nothing the phone keeps is undone.
    assert_eq!(UnlockRefusal::from(unexpected()), UnlockRefusal::Declined);
    assert_eq!(
        NotificationFailure::from(unexpected()),
        NotificationFailure::Failed { reason: "boom".into() }
    );
    assert_eq!(MediaFailure::from(unexpected()), MediaFailure::Failed { reason: "boom".into() });
    assert_eq!(StorageFailure::from(unexpected()), StorageFailure::Failed { reason: "boom".into() });
    assert_eq!(ReadFailure::from(unexpected()), ReadFailure::Failed { reason: "boom".into() });
}

#[test]
fn a_backup_row_from_the_phone_keeps_every_column_address_and_part() {
    let map = |pairs: &[(&str, &str)]| -> std::collections::HashMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    };
    let row = BackupRow {
        id: 12,
        cols: map(&[("date", "1700000000"), ("msg_box", "1")]),
        addrs: vec![map(&[("address", "+15550100"), ("type", "137")])],
        parts: vec![BackupPartRow { id: 3, cols: map(&[("ct", "image/png"), ("_data", "/x")]) }],
    };
    let core = backup_row_to_core(row);
    assert_eq!(core.id, 12);
    assert_eq!(core.cols.keys().map(String::as_str).collect::<Vec<_>>(), vec!["date", "msg_box"]);
    assert_eq!(core.addrs[0].get("type").map(String::as_str), Some("137"));
    assert_eq!(core.parts[0].id, 3);
    assert_eq!(core.parts[0].cols.get("ct").map(String::as_str), Some("image/png"));
    assert!(core.is_valid());
}

#[test]
fn secure_desktop_input_converts_only_what_a_consent_prompt_takes() {
    assert_eq!(
        SecureDesktopInputEvent::Key { key: "enter".into() }.try_into_core().unwrap(),
        core::SdInput::Key { key: "enter".into() }
    );
    assert_eq!(
        SecureDesktopInputEvent::Button { button: "left".into(), action: "click".into() }
            .try_into_core()
            .unwrap(),
        core::SdInput::Button { button: core::MouseButton::Left, action: core::ButtonAction::Click }
    );
    assert!(SecureDesktopInputEvent::Key { key: "win".into() }.try_into_core().is_err());
    assert!(SecureDesktopInputEvent::Key { key: "y".into() }.try_into_core().is_err());
    assert!(
        SecureDesktopInputEvent::Button { button: "side".into(), action: "click".into() }
            .try_into_core()
            .is_err()
    );
    assert!(SecureDesktopInputEvent::MoveAbs { x: 2.0, y: 0.5 }.try_into_core().is_err());
    assert_eq!(
        SecureDesktopInputEvent::Tap { x: 0.2, y: 0.4, button: "left".into() }.try_into_core().unwrap(),
        core::SdInput::Tap { x: 0.2, y: 0.4, button: core::MouseButton::Left }
    );
    assert!(SecureDesktopInputEvent::Tap { x: 0.2, y: 0.4, button: "side".into() }.try_into_core().is_err());
    assert!(SecureDesktopInputEvent::ScrollAt { x: 0.2, y: 4.0, dx: 0.0, dy: 1.0 }.try_into_core().is_err());
}
