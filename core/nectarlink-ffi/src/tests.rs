// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn deck_toggle_keeps_its_command_requirement() {
    let tile = DeckTile::from(core::DeckTile {
        id: "lights".into(),
        label: "Lights".into(),
        icon: "bolt".into(),
        color: "amber".into(),
        kind: "toggle".into(),
        image: None,
        needs_commands: true,
    });
    assert!(tile.needs_commands);
}

/// Records what reaches it, and throws (as an app's exception would) on
/// the thread change it's told to.
struct Recorder {
    seen: std::sync::Mutex<Vec<Event>>,
    throw_on: &'static str,
}

impl EventListener for Recorder {
    fn on_event(&self, event: Event) {
        if matches!(&event, Event::SmsChanged { thread: Some(t), .. } if t == self.throw_on) {
            panic!("the app threw");
        }
        self.seen.lock().unwrap().push(event);
    }
}

fn sms(thread: &str) -> Event {
    Event::SmsChanged { id: "pc".into(), thread: Some(thread.into()) }
}

#[test]
fn events_reach_the_app_in_order_on_their_own_thread_and_survive_an_exception() {
    let recorder = Arc::new(Recorder { seen: std::sync::Mutex::default(), throw_on: "boom" });
    let (tx, thread) = spawn_event_delivery(recorder.clone()).unwrap();
    tx.blocking_send(Delivery::One(Box::new(sms("a")))).unwrap();
    tx.blocking_send(Delivery::One(Box::new(sms("boom")))).unwrap();
    tx.blocking_send(Delivery::Many(vec![Event::QueueChanged, sms("b")])).unwrap();
    tx.blocking_send(Delivery::One(Box::new(sms("c")))).unwrap();
    // Dropping the sender ends the thread once everything queued is delivered.
    drop(tx);
    thread.join().unwrap();
    assert_eq!(*recorder.seen.lock().unwrap(), vec![sms("a"), Event::QueueChanged, sms("b"), sms("c")]);
}

#[test]
fn a_screen_view_sink_survives_an_exception_and_still_ends() {
    struct ThrowsOnFrames(std::sync::Mutex<Vec<Event>>);
    impl EventListener for ThrowsOnFrames {
        fn on_event(&self, event: Event) {
            if matches!(event, Event::PcMirrorFrame { .. }) {
                panic!("the app threw");
            }
            self.0.lock().unwrap().push(event);
        }
    }
    let listener = Arc::new(ThrowsOnFrames(std::sync::Mutex::default()));
    let sink = FfiMirrorSink { id: "pc".into(), listener: listener.clone() };
    core::MirrorSink::packet(&sink, true, 1, vec![1, 2, 3]);
    core::MirrorSink::ended(&sink);
    assert_eq!(*listener.0.lock().unwrap(), vec![Event::PcMirrorEnded { id: "pc".into() }]);
}

#[test]
fn sound_configs_name_their_codec() {
    let pcm = core::MirrorAudioConfig::from_cbor(&mirror_audio_config(48_000, 2)).unwrap();
    assert!(pcm.is_valid());
    let opus = core::MirrorAudioConfig::from_cbor(&mirror_opus_config(2)).unwrap();
    assert!(opus.is_opus());
    assert_eq!((opus.rate, opus.channels), (48_000, 2));
}

// Every error a foreign trait returns must take an unexpected exception
// from the app, or UniFFI panics on it (#597, #846).
#[test]
fn an_exception_in_an_app_answer_is_an_error_not_a_panic() {
    fn unexpected<E>() -> std::result::Result<(), E>
    where
        std::result::Result<(), E>: uniffi::LiftReturn<crate::UniFfiTag>,
    {
        <std::result::Result<(), E> as uniffi::LiftReturn<crate::UniFfiTag>>::handle_callback_unexpected_error(
            uniffi::UnexpectedUniFFICallbackError { reason: "boom".into() },
        )
    }
    assert!(matches!(
        unexpected::<NectarlinkError>(),
        Err(NectarlinkError::Internal { reason }) if reason == "boom"
    ));
    assert!(unexpected::<UnlockRefusal>().is_err());
    assert!(unexpected::<NotificationFailure>().is_err());
    assert!(unexpected::<MediaFailure>().is_err());
    assert!(unexpected::<StorageFailure>().is_err());
}

#[test]
fn battery_limits_cross_the_boundary_and_out_of_range_ones_are_dropped() {
    let phone = |unplug_at, plug_in_at| Battery {
        level: 64,
        charging: true,
        plugged: Some("usb".into()),
        full_in: None,
        cell_bars: None,
        cell_type: None,
        wifi_bars: None,
        unplug_at,
        plug_in_at,
        saver: false,
    };
    let b: core::Battery = phone(Some(80), Some(20)).into();
    assert_eq!((b.unplug_at, b.plug_in_at), (Some(80), Some(20)));
    assert_eq!(Battery::from(b), phone(Some(80), Some(20)));
    let odd: core::Battery = phone(Some(30), Some(70)).into();
    assert_eq!((odd.unplug_at, odd.plug_in_at), (None, None));
}

#[test]
fn pc_audio_frame_event_and_remote_storage_entry() {
    let id = DeviceId([7u8; 32]);
    let ev = Event::from_node(NodeEvent::PcAudioFrame {
        device: id,
        sample_rate: 48_000,
        channels: 2,
        pcm: vec![1, 2, 3, 4],
    });
    assert_eq!(
        ev,
        Some(Event::PcAudioFrame {
            device: id.to_string(),
            sample_rate: 48_000,
            channels: 2,
            pcm: vec![1, 2, 3, 4],
        })
    );
    let entry = RemoteStorageEntry {
        name: "photo.jpg".into(),
        path: "DCIM/photo.jpg".into(),
        kind: "file".into(),
        size: 4096,
        modified: 1_700_000_000,
    };
    assert_eq!(entry.kind, "file");
}

#[test]
fn the_pcs_secure_desktop_comes_and_goes_on_its_screen_only() {
    let id = DeviceId([9u8; 32]);
    let notice = |session, code: &str| {
        Event::from_node(NodeEvent::MirrorNotice { device: id, session, code: code.into() })
    };
    let secure = |on, locked| Some(Event::PcMirrorSecureScreen { id: id.to_string(), on, locked });
    assert_eq!(notice(core::MIRROR_SCREEN, core::MIRROR_NOTICE_PC_SECURE_SCREEN), secure(true, false));
    assert_eq!(notice(core::MIRROR_SCREEN, core::MIRROR_NOTICE_PC_LOCKED), secure(true, true));
    assert_eq!(notice(core::MIRROR_SCREEN, core::MIRROR_NOTICE_PC_DESKTOP_BACK), secure(false, false));
    assert_eq!(
        notice(core::MIRROR_SCREEN, core::MIRROR_NOTICE_PC_CAPTURE_FAILED),
        Some(Event::PcMirrorCaptureFailed { id: id.to_string() })
    );
    assert_eq!(
        notice(core::MIRROR_SCREEN, core::MIRROR_NOTICE_PC_NO_MONITOR),
        Some(Event::PcMirrorNoMonitor { id: id.to_string() })
    );
    assert_eq!(
        notice(core::MIRROR_SCREEN, core::MIRROR_NOTICE_PC_REFUSED),
        Some(Event::PcMirrorRefused { id: id.to_string() })
    );
    for (code, camera) in [(core::MIRROR_NOTICE_WEBCAM_IN_USE, true), (core::MIRROR_NOTICE_MIC_IN_USE, false)]
    {
        assert_eq!(
            notice(core::MIRROR_SCREEN, code),
            Some(Event::OtherPhoneInUse { id: id.to_string(), camera })
        );
    }
    // An app window's session, or a code this phone doesn't know, says nothing.
    assert_eq!(notice(3, core::MIRROR_NOTICE_PC_SECURE_SCREEN), None);
    assert_eq!(notice(core::MIRROR_SCREEN, "something_new"), None);
}
