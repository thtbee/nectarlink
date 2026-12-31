// SPDX-License-Identifier: MPL-2.0

use super::*;

#[cfg(feature = "opus")]
fn opus_config(channels: u8) -> MirrorAudioConfig {
    MirrorAudioConfig { codec: mirror::OPUS.into(), rate: mirror::OPUS_RATE, channels }
}

#[cfg(feature = "opus")]
/// 20 ms of a 440 Hz tone, stereo, encoded the way a phone would send it.
fn opus_tone_packets(count: usize) -> Vec<Vec<u8>> {
    let mut encoder = opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio).unwrap();
    (0..count)
        .map(|n| {
            let pcm: Vec<f32> = (0..960)
                .flat_map(|i| {
                    let t = (n * 960 + i) as f32 / 48_000.0;
                    let v = 0.5 * (2.0 * std::f32::consts::PI * 440.0 * t).sin();
                    [v, v]
                })
                .collect();
            let mut packet = vec![0u8; 1500];
            let len = encoder.encode_float(&pcm, &mut packet).unwrap();
            packet.truncate(len);
            packet
        })
        .collect()
}

/// The PCM bytes of a packet that played.
fn played(decoded: Decoded) -> Vec<u8> {
    match decoded {
        Decoded::Play(pcm) => pcm,
        other => panic!("expected sound, got {other:?}"),
    }
}

#[test]
fn pcm_sound_passes_through_as_it_came() {
    let pcm = MirrorAudioConfig { codec: mirror::PCM.into(), rate: 44_100, channels: 1 };
    let (mut decoder, plays) = SoundDecoder::for_config(&pcm, true).unwrap();
    assert_eq!(plays, pcm);
    assert_eq!(decoder.decode(vec![1, 2, 3, 4]), Decoded::Play(vec![1, 2, 3, 4]));
}

#[test]
fn a_decoder_panic_ends_the_sound_instead_of_unwinding() {
    // The receive loop ends the stream with BadFormat on Broken, so the
    // app's audio_ended and the stream's cleanup still run.
    let mut decoder = SoundDecoder::Panics;
    assert_eq!(decoder.decode(vec![1, 2, 3, 4]), Decoded::Broken);
    assert_eq!(decoder.decode(Vec::new()), Decoded::Broken);
}

#[cfg(feature = "opus")]
#[test]
fn opus_sound_plays_as_pcm_on_a_pc_that_offers_it() {
    let (mut decoder, plays) = SoundDecoder::for_config(&opus_config(2), true).unwrap();
    assert_eq!(plays, MirrorAudioConfig { codec: mirror::PCM.into(), rate: 48_000, channels: 2 });
    let mut loudest = 0i16;
    for packet in opus_tone_packets(10) {
        // Much smaller than the 3,840 bytes of the same 20 ms as PCM.
        assert!(packet.len() < 1_000, "{} bytes", packet.len());
        let pcm = played(decoder.decode(packet));
        assert_eq!(pcm.len(), 960 * 2 * 2);
        let peak = pcm.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b).saturating_abs()).max();
        loudest = loudest.max(peak.unwrap_or(0));
    }
    // The tone comes through at about its level (half of full scale).
    assert!((8_000..=24_000).contains(&loudest), "peak {loudest}");
}

#[cfg(feature = "opus")]
#[test]
fn opus_mono_plays_as_mono() {
    let (_, plays) = SoundDecoder::for_config(&opus_config(1), true).unwrap();
    assert_eq!(plays.channels, 1);
    assert_eq!(plays.rate, 48_000);
}

#[cfg(feature = "opus")]
#[test]
fn opus_is_refused_where_it_isnt_offered() {
    // A PC that doesn't offer mirror.audio.opus ends the stream, as before.
    assert!(SoundDecoder::for_config(&opus_config(2), false).is_none());
    assert!(SoundDecoder::for_config(&MirrorAudioConfig { rate: 44_100, ..opus_config(2) }, true).is_none());
    assert!(
        SoundDecoder::for_config(&MirrorAudioConfig { codec: "aac".into(), ..opus_config(2) }, true)
            .is_none()
    );
}

#[cfg(feature = "opus")]
#[test]
fn a_bad_opus_packet_is_skipped_and_the_next_one_plays() {
    let (mut decoder, _) = SoundDecoder::for_config(&opus_config(2), true).unwrap();
    let packets = opus_tone_packets(2);
    assert!(matches!(decoder.decode(packets[0].clone()), Decoded::Play(_)));
    assert_eq!(decoder.decode(Vec::new()), Decoded::Skip);
    // A code 3 packet that claims frames it doesn't carry.
    assert_eq!(decoder.decode(vec![0xFF]), Decoded::Skip);
    assert_eq!(played(decoder.decode(packets[1].clone())).len(), 960 * 2 * 2);
}

#[cfg(feature = "opus")]
#[test]
fn only_mono_and_stereo_opus_plays() {
    assert!(SoundDecoder::for_config(&opus_config(0), true).is_none());
    assert!(SoundDecoder::for_config(&opus_config(3), true).is_none());
}

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn screen_view(audio: bool) -> MirrorStart {
    MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio,
        session: mirror::SCREEN,
        app: None,
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
        monitor: None,
        continue_open: false,
        run: None,
    }
}

#[test]
fn a_pcs_sound_comes_with_its_screen_only_where_it_is_sent() {
    assert!(pc_sound_if_offered(screen_view(true), true).audio);
    assert!(!pc_sound_if_offered(screen_view(true), false).audio, "a PC from before it");
    assert!(!pc_sound_if_offered(screen_view(false), true).audio, "not asked for");
    // One window comes without the whole PC's sound.
    let window = MirrorStart { window: Some("42".into()), ..screen_view(true) };
    assert!(!pc_sound_if_offered(window, true).audio);
    // Play on phone always has its sound; a phone's own sound isn't the PC's.
    let watch = MirrorStart { watch: Some("chrome".into()), ..screen_view(true) };
    assert!(pc_sound_if_offered(watch, false).audio);
    let sound_only = MirrorStart { sound_only: true, ..screen_view(true) };
    assert!(pc_sound_if_offered(sound_only, false).audio);
    let app = MirrorStart { app: Some("com.example".into()), session: 3, ..screen_view(true) };
    assert!(pc_sound_if_offered(app, false).audio);
}

#[test]
fn a_notification_goes_with_its_app_only_to_a_phone_that_opens_it() {
    let app = MirrorStart {
        app: Some("com.example.chat".into()),
        session: 3,
        notification_key: Some("0|com.example.chat|42|null|10123".into()),
        ..screen_view(false)
    };
    assert_eq!(without_unoffered_notification(app.clone(), true), app);
    // A phone from before it opens the app as from its icon.
    let older = without_unoffered_notification(app.clone(), false);
    assert_eq!(older.notification_key, None);
    assert_eq!(MirrorStart { notification_key: app.notification_key.clone(), ..older }, app);
}

#[test]
fn what_an_app_has_open_is_taken_over_only_by_a_phone_that_gives_it_back() {
    let app = MirrorStart {
        app: Some("com.example.chat".into()),
        session: 3,
        continue_open: true,
        ..screen_view(false)
    };
    assert_eq!(without_unoffered_continue(app.clone(), true), app);
    let older = without_unoffered_continue(app.clone(), false);
    assert_eq!(older, MirrorStart { continue_open: false, ..app });
}

#[test]
fn a_monitors_size_is_kept_from_a_pc_that_serves_as_none() {
    let monitor = nectarlink_protocol::messages::MirrorMonitor { width: 1920, height: 1200 };
    let asked = MirrorStart { monitor: Some(monitor), ..screen_view(false) };
    assert!(asked.is_valid());
    assert_eq!(without_unoffered_monitor(asked.clone(), true), asked);
    assert_eq!(without_unoffered_monitor(asked, false), screen_view(false));
}

#[test]
fn stop_reasons_are_trimmed_and_cut_at_a_character() {
    assert_eq!(
        cap_reason(
            "  Error: no such activity 
"
        ),
        "Error: no such activity"
    );
    let long = "é".repeat(MirrorStop::MAX_REASON);
    let cut = cap_reason(&long);
    assert!(cut.len() <= MirrorStop::MAX_REASON && cut.len() >= MirrorStop::MAX_REASON - 1);
    assert!(cut.chars().all(|c| c == 'é'));
    assert_eq!(cap_reason("   "), "");
}

#[test]
fn video_is_held_only_once_it_is_too_far_ahead() {
    let t = Instant::now();
    let mut pacer = Pacer::default();
    pacer.written(t, 100);
    assert!(!pacer.hold(t + ms(900)), "nothing's known before the first report");
    assert_eq!(pacer.reported(t + ms(100), 1), None);
    assert_eq!(pacer.round_trip(), ms(100));

    pacer.written(t + ms(1000), 1000);
    assert!(!pacer.hold(t + ms(1000 + 100 + 250)), "a round trip plus what's allowed");
    assert_eq!(pacer.next_check(), Some(t + ms(1000 + 100 + 250)));
    assert!(pacer.hold(t + ms(1000 + 100 + 251)));
    assert_eq!(pacer.next_check(), None, "a report ends this wait");
}

#[test]
fn a_wait_lasts_until_everything_arrived_and_measures_the_link() {
    let t = Instant::now();
    let mut pacer = Pacer::default();
    pacer.written(t, 100);
    pacer.reported(t + ms(100), 1);

    // Two 50 kB packets, on a link that takes 1.3 s over them and 100 ms back.
    pacer.written(t + ms(1000), 50_000);
    pacer.written(t + ms(1001), 50_000);
    assert!(pacer.hold(t + ms(1400)));
    assert_eq!(pacer.reported(t + ms(1600), 1), None);
    assert!(pacer.hold(t + ms(1700)), "half of it hasn't arrived");
    let rate = pacer.reported(t + ms(2400), 1).expect("measured");
    assert_eq!(rate, 100_000 * 8 * 1000 / 1300);
    assert!(!pacer.hold(t + ms(2400)));
    assert_eq!(pacer.round_trip(), ms(100), "still the shortest seen");
}

#[test]
fn a_slower_path_replaces_the_round_trip_it_remembers() {
    let t = Instant::now();
    let mut pacer = Pacer::default();
    pacer.written(t, 100);
    pacer.reported(t + ms(5), 1);
    assert_eq!(pacer.round_trip(), ms(5));
    // Wi-Fi went away: everything takes 300 ms now, through a relay.
    let later = t + TRIP_MEMORY + ms(100);
    pacer.written(later, 100);
    pacer.reported(later + ms(300), 1);
    assert_eq!(pacer.round_trip(), ms(300));
}

#[test]
fn a_queued_keyframe_replaces_what_is_ahead_of_it() {
    let kinds = |kinds: &[PacketKind]| -> Vec<PacketKind> {
        let mut batch: Vec<_> = kinds.iter().map(|k| (*k, 0, Vec::new())).collect();
        skip_to_keyframe(&mut batch);
        batch.into_iter().map(|p| p.0).collect()
    };
    use PacketKind::{Config, Frame, Keyframe};
    assert_eq!(kinds(&[Frame, Frame]), [Frame, Frame], "nothing replaces these");
    assert_eq!(kinds(&[Frame, Keyframe, Frame]), [Keyframe, Frame]);
    assert_eq!(kinds(&[Keyframe, Frame, Keyframe]), [Keyframe], "the last one does");
    assert_eq!(kinds(&[Frame, Config, Frame, Keyframe]), [Config, Keyframe], "format changes stay");
}

#[test]
fn reports_of_more_than_was_sent_are_ignored() {
    let t = Instant::now();
    let mut pacer = Pacer::default();
    pacer.written(t, 100);
    assert_eq!(pacer.reported(t + ms(10), 50), None);
    assert_eq!((pacer.in_flight.len(), pacer.in_flight_bytes), (0, 0));
    assert!(!pacer.hold(t + ms(5000)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_queue_drops_frames_until_a_keyframe() {
    let (queue, mut packets) = mpsc::channel(2);
    let stream = MirrorStream {
        queue,
        closed: Arc::default(),
        stop: Arc::default(),
        ended_here: Arc::default(),
        resyncing: Mutex::new(false),
        audio: false,
        link_rate: Arc::default(),
        run: None,
    };
    let send = |kind| tokio::task::block_in_place(|| stream.send(kind, 0, vec![1]));
    assert_eq!(send(PacketKind::Keyframe), MirrorSend::Queued);
    assert_eq!(send(PacketKind::Frame), MirrorSend::Queued);
    assert_eq!(send(PacketKind::Frame), MirrorSend::NeedKeyframe, "full");
    packets.recv().await;
    // Room again, but the decoder needs a fresh start first.
    assert_eq!(send(PacketKind::Frame), MirrorSend::NeedKeyframe);
    assert_eq!(send(PacketKind::Keyframe), MirrorSend::Queued);
    packets.recv().await;
    assert_eq!(send(PacketKind::Frame), MirrorSend::Queued);
    drop(packets);
    assert_eq!(send(PacketKind::Keyframe), MirrorSend::Closed);
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_drops_only_what_doesnt_fit() {
    let (queue, mut packets) = mpsc::channel(1);
    let stream = MirrorStream {
        queue,
        closed: Arc::default(),
        stop: Arc::default(),
        ended_here: Arc::default(),
        resyncing: Mutex::new(false),
        audio: true,
        link_rate: Arc::default(),
        run: None,
    };
    let send = |kind| tokio::task::block_in_place(|| stream.send(kind, 0, vec![1]));
    assert_eq!(send(PacketKind::Frame), MirrorSend::Queued);
    assert_eq!(send(PacketKind::Frame), MirrorSend::Dropped, "full");
    packets.recv().await;
    // No keyframe to wait for: the next one goes.
    assert_eq!(send(PacketKind::Frame), MirrorSend::Queued);
}

#[tokio::test(flavor = "multi_thread")]
async fn config_packet_wait_does_not_block_resyncing_lock() {
    let (queue, mut packets) = mpsc::channel(1);
    let stream = Arc::new(MirrorStream {
        queue,
        closed: Arc::default(),
        stop: Arc::default(),
        ended_here: Arc::default(),
        resyncing: Mutex::new(false),
        audio: false,
        link_rate: Arc::default(),
        run: None,
    });
    // Fill the 1-slot queue.
    let s1 = stream.clone();
    assert_eq!(
        tokio::task::spawn_blocking(move || s1.send(PacketKind::Keyframe, 0, vec![1])).await.unwrap(),
        MirrorSend::Queued
    );
    // Start a blocking Config send on a background thread while the queue is full.
    let s2 = stream.clone();
    let config_send = tokio::task::spawn_blocking(move || s2.send(PacketKind::Config, 0, vec![2]));
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    // Another caller must still be able to lock `resyncing` and return immediately.
    let s3 = stream.clone();
    let frame_res = tokio::time::timeout(
        std::time::Duration::from_millis(200),
        tokio::task::spawn_blocking(move || s3.send(PacketKind::Frame, 0, vec![3])),
    )
    .await
    .expect("Frame send must not block on resyncing lock")
    .unwrap();
    assert_eq!(frame_res, MirrorSend::NeedKeyframe);
    // Drain the queue so the Config send finishes.
    packets.recv().await;
    assert_eq!(config_send.await.unwrap(), MirrorSend::Queued);
}

#[test]
fn the_first_reason_given_for_closing_is_the_one_kept() {
    let (queue, _packets) = mpsc::channel(1);
    let stream = MirrorStream {
        queue,
        closed: Arc::default(),
        stop: Arc::default(),
        ended_here: Arc::default(),
        resyncing: Mutex::new(false),
        audio: false,
        link_rate: Arc::default(),
        run: None,
    };
    stream.close_because(MirrorEndReason::CaptureEnded);
    // The stop that follows the helper's end mustn't hide it (#1113).
    stream.close_because(MirrorEndReason::StoppedHere);
    stream.close();
    assert!(stream.is_closed());
    assert_eq!(*stream.ended_here.lock().unwrap(), Some(MirrorEndReason::CaptureEnded));
    assert_eq!(stream.send(PacketKind::Frame, 0, vec![1]), MirrorSend::Closed);
}

#[test]
fn a_streams_end_says_which_side_ended_it() {
    // Closed here: what this side said, or a plain stop.
    assert_eq!(SendEnd::Here.describe(Some(MirrorEndReason::CaptureFailed)), ("capture_failed", None));
    assert_eq!(SendEnd::Here.describe(None), ("stopped", None));
    // Ended by the viewer or the link, whatever this side said after.
    assert_eq!(SendEnd::ViewerStopped.describe(Some(MirrorEndReason::StoppedHere)), ("viewer_stopped", None));
    assert_eq!(SendEnd::ViewerLost("timed out".into()).describe(None), ("viewer_lost", Some("timed out")));
    assert_eq!(SendEnd::WriteTimeout.describe(None), ("write_timeout", None));
    assert_eq!(SendEnd::WriteFailed("reset".into()).describe(None), ("write_failed", Some("reset")));
    assert_eq!(SendEnd::Dropped.describe(None), ("dropped", None));
    // And on the side that showed it.
    assert_eq!(ShowEnd::Here.describe(), ("stopped_here", None));
    assert_eq!(ShowEnd::SenderEnded.describe(), ("sender_ended", None));
    assert_eq!(ShowEnd::Failed("closed".into()).describe(), ("stream_failed", Some("closed")));
    assert_eq!(ShowEnd::BadFormat.describe(), ("bad_format", None));
    assert_eq!(ShowEnd::ReportFailed.describe(), ("report_failed", None));
}

#[test]
fn end_reasons_are_distinct_codes_the_log_keeps() {
    let codes: Vec<&str> = [
        MirrorEndReason::Stopped,
        MirrorEndReason::StoppedHere,
        MirrorEndReason::StoppedByViewer,
        MirrorEndReason::BankingPause,
        MirrorEndReason::CaptureEnded,
        MirrorEndReason::CaptureFailed,
        MirrorEndReason::BadPacket,
        MirrorEndReason::Replaced,
    ]
    .iter()
    .map(|r| r.code())
    .collect();
    let unique: std::collections::HashSet<&&str> = codes.iter().collect();
    assert_eq!(unique.len(), codes.len());
    // Plain words: the private log writes them as they are.
    assert!(codes.iter().all(|c| c.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')));
    // The fields these lines use are ones the private log writes out.
    for field in ["peer", "kind", "reason", "error", "session"] {
        assert!(crate::diag::layer::SAFE_FIELDS.contains(&field), "{field}");
    }
}

fn app(pkg: &str, label: &str, icon: usize) -> PhoneApp {
    PhoneApp {
        pkg: pkg.into(),
        label: label.into(),
        icon: (icon > 0).then(|| vec![7; icon]),
        icon_rev: None,
        user_id: None,
        profile_kind: None,
        off: false,
        system: false,
        removed: false,
        no_launcher: false,
    }
}

#[test]
fn the_apps_answer_always_fits_in_a_frame() {
    // As big as an answer gets: every app at the most it may say.
    let label = "\u{1F600}".repeat(100);
    let apps: Vec<PhoneApp> = (0..mirror::MAX_APPS)
        .map(|i| app(&format!("com.{}.a{i}", "x".repeat(240)), &label, mirror::MAX_ICON_BYTES))
        .collect();
    let fitted = fit_apps(apps);
    assert_eq!(fitted.len(), mirror::MAX_APPS, "names stay; icons go");
    let env = Envelope::new(types::MIRROR_APPS, &PhoneApps { apps: fitted.clone() }).unwrap();
    assert!(env.to_cbor().len() <= MAX_FRAME_LEN - APPS_FRAME_MARGIN, "{}", env.to_cbor().len());
    assert!(fitted.iter().any(|a| a.icon.is_some()), "as many icons as fit");
    // The first apps keep theirs; the last ones lose them first.
    let first_without = fitted.iter().position(|a| a.icon.is_none()).unwrap();
    assert!(fitted[first_without..].iter().all(|a| a.icon.is_none()));

    // A usual phone's list goes as it is.
    let usual: Vec<PhoneApp> = (0..120).map(|i| app(&format!("com.example.a{i}"), "App", 4096)).collect();
    assert_eq!(fit_apps(usual.clone()), usual);
}

#[test]
fn only_main_user_apps_can_be_off() {
    let work = |a: PhoneApp| PhoneApp { user_id: Some(10), profile_kind: Some("work".into()), ..a };
    let mut apps = vec![
        PhoneApp { off: true, ..app("com.example.chat", "Chat", 0) },
        work(PhoneApp { off: true, ..app("com.example.chat", "Chat", 0) }),
        work(app("com.example.mail", "Mail", 0)),
    ];
    sanitize_apps(&mut apps);
    let kept: Vec<_> = apps.iter().map(|a| (a.pkg.as_str(), a.user_id, a.off)).collect();
    assert_eq!(kept, [("com.example.chat", None, true), ("com.example.mail", Some(10), false)]);
}

#[test]
fn only_a_well_formed_icon_revision_is_kept() {
    let rev = |pkg: &str, rev: &str| PhoneApp { icon_rev: Some(rev.into()), ..app(pkg, "App", 0) };
    let mut apps =
        vec![rev("com.example.a", "0a1b"), rev("com.example.b", "../0a1b"), rev("com.example.c", "")];
    sanitize_apps(&mut apps);
    let revs: Vec<_> = apps.iter().map(|a| a.icon_rev.as_deref()).collect();
    assert_eq!(revs, [Some("0a1b"), None, None]);

    // The full list has no icons, so no revisions of them either.
    let all = fit_all_apps(vec![rev("com.example.a", "0a1b")]);
    assert_eq!((all.len(), all[0].icon_rev.as_deref()), (1, None));
}

fn icon_key(pkg: &str, user_id: Option<u32>) -> AppIconKey {
    AppIconKey { pkg: pkg.into(), user_id }
}

/// A PNG's header saying it is `side` pixels a side.
fn png_header(side: u32) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend_from_slice(&side.to_be_bytes());
    png.extend_from_slice(&side.to_be_bytes());
    png
}

fn icon(pkg: &str, user_id: Option<u32>, rev: &str, side: u32) -> PhoneAppIcon {
    PhoneAppIcon { pkg: pkg.into(), user_id, rev: Some(rev.into()), png: Some(png_header(side)) }
}

fn blank_icon(pkg: &str, user_id: Option<u32>) -> PhoneAppIcon {
    PhoneAppIcon { pkg: pkg.into(), user_id, rev: None, png: None }
}

#[test]
fn icons_are_asked_for_once_each() {
    let keys = unique_icon_keys(vec![
        icon_key("com.example.b", Some(0)),
        icon_key("com.example.a", None),
        icon_key("com.example.b", None),
        icon_key("com.example.a", Some(10)),
    ]);
    let expected = [
        icon_key("com.example.b", None),
        icon_key("com.example.a", None),
        icon_key("com.example.a", Some(10)),
    ];
    assert_eq!(keys, expected);
}

#[test]
fn a_phone_answers_each_asked_icon_and_no_other() {
    let asked = vec![
        icon_key("com.example.good", None),
        icon_key("com.example.big", None),
        icon_key("com.example.badrev", None),
        icon_key("com.example.gone", None),
        icon_key("com.example.good", Some(10)),
    ];
    let found = vec![
        icon("com.example.unasked", None, "01", 96),
        icon("com.example.good", Some(10), "02", 96),
        icon("com.example.badrev", None, "NOT/HEX", 96),
        icon("com.example.big", None, "03", 97),
        icon("com.example.good", Some(0), "04", 96),
    ];
    let badrev = PhoneAppIcon { rev: None, ..icon("com.example.badrev", None, "", 96) };
    let mut expected = vec![
        icon("com.example.good", None, "04", 96),
        blank_icon("com.example.big", None),
        badrev,
        blank_icon("com.example.gone", None),
        icon("com.example.good", Some(10), "02", 96),
    ];
    assert_eq!(answer_icons(asked.clone(), found.clone(), true), expected);

    // Without profiles, a secondary profile's stays blank even if it's there.
    expected[4] = blank_icon("com.example.good", Some(10));
    assert_eq!(answer_icons(asked, found, false), expected);
}

#[test]
fn a_pc_keeps_only_the_icons_it_asked_for() {
    let asked = [
        icon_key("com.example.good", None),
        icon_key("com.example.big", None),
        icon_key("com.example.no", None),
    ];
    let mut icons = vec![
        icon("com.example.unasked", None, "01", 96),
        icon("com.example.good", None, "02", 48),
        icon("com.example.good", None, "03", 96),
        icon("com.example.big", None, "04", 512),
        icon("com.example.good", Some(10), "05", 96),
    ];
    keep_asked_icons(&asked, &mut icons);
    // `com.example.no` wasn't answered: it isn't made up.
    assert_eq!(icons, [icon("com.example.good", None, "02", 48), blank_icon("com.example.big", None)]);
}

#[test]
fn a_phones_refusals_reach_the_pc_as_themselves() {
    let ok = Envelope::empty(types::OK);
    assert!(AppManageError::from_reply(&ok).is_ok());
    let off = Envelope::error(ErrorCode::Other(app_manage::SWITCH_OFF.into()), "off");
    assert!(matches!(AppManageError::from_reply(&off), Err(AppManageError::SwitchOff)));
    let protected = Envelope::error(ErrorCode::Other(app_manage::PROTECTED.into()), "no");
    assert!(matches!(AppManageError::from_reply(&protected), Err(AppManageError::Protected)));
    let denied = Envelope::error(ErrorCode::Denied, "mirroring is off");
    assert!(matches!(AppManageError::from_reply(&denied), Err(AppManageError::Other(Error::Denied))));
    let unsupported = Envelope::error(ErrorCode::Unsupported, "no");
    assert!(matches!(
        AppManageError::from_reply(&unsupported),
        Err(AppManageError::Other(Error::Unsupported))
    ));
}

#[test]
fn mirror_input_says_why_it_was_not_applied() {
    use phone::input_refusal;
    // On a PC: the phone's taps on its screen (#1631).
    assert_eq!(input_refusal(true, true, true, true, true), None);
    assert_eq!(input_refusal(true, false, true, true, true), Some("screen_not_allowed"));
    assert_eq!(input_refusal(true, true, false, true, true), Some("remote_input_off"));
    assert_eq!(input_refusal(true, true, true, false, true), Some("input_not_offered"));
    assert_eq!(input_refusal(true, true, true, true, false), Some("invalid"));
    // The first gate that refuses is the one named.
    assert_eq!(input_refusal(true, false, false, false, false), Some("screen_not_allowed"));
    // On a phone: a PC's mouse and keys on its screen.
    assert_eq!(input_refusal(false, false, true, true, true), Some("mirroring_off"));
    assert_eq!(input_refusal(false, true, false, true, true), Some("not_near"));
}

/// The viewer says the connection went only when it did, not when the sender stopped.
#[test]
fn a_lost_connection_isnt_the_sender_stopping() {
    use iroh::endpoint::{ConnectionError, ReadError};
    let failed = |e: ReadError| ShowEnd::failed(&std::io::Error::other(e).into()).describe().0;
    assert_eq!(failed(ReadError::ConnectionLost(ConnectionError::TimedOut)), "connection_lost");
    assert_eq!(failed(ReadError::Reset(VarInt::from_u32(mirror::STOPPED))), "stream_failed");
}
