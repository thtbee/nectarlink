// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

fn screen_request() -> MirrorStart {
    MirrorStart {
        max_size: 1280,
        fps: 30,
        bitrate: 4_000_000,
        audio: false,
        session: nectarlink_core::MIRROR_SCREEN,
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
fn high_rate_deadline_keeps_small_delays_from_adding_up() {
    let due = Instant::now();
    let fast = Duration::from_micros(11_111);
    let normal = Duration::from_micros(16_666);
    let late = due + Duration::from_millis(1);
    assert_eq!(frame_deadline(late, due, fast), due + fast);
    assert_eq!(frame_deadline(late, due, normal), late + normal);
    assert_eq!(frame_deadline(due, late, fast), due + fast);
    let stalled = due + fast * 5;
    assert_eq!(frame_deadline(stalled, due, fast), stalled + fast);
}

#[test]
fn pc_screen_quality_follows_the_phone_until_set() {
    let mut screen = screen_request();
    apply_screen_quality(&mut screen, 0, 0);
    assert_eq!((screen.max_size, screen.fps, screen.bitrate), (1280, 30, 4_000_000));
    apply_screen_quality(&mut screen, 0, 15);
    assert_eq!((screen.max_size, screen.fps, screen.bitrate), (1280, 15, 4_000_000));
    apply_screen_quality(&mut screen, 480, 0);
    assert_eq!((screen.max_size, screen.fps, screen.bitrate), (854, 15, 2_000_000));
    screen.window = Some("123:456:789".into());
    apply_screen_quality(&mut screen, 1080, 60);
    assert_eq!((screen.max_size, screen.fps, screen.bitrate), (1920, 60, 12_000_000));
    apply_screen_quality(&mut screen, 0, 90);
    assert_eq!((screen.max_size, screen.fps, screen.bitrate), (1920, 90, 16_000_000));
    apply_screen_quality(&mut screen, 1440, 90);
    assert_eq!((screen.max_size, screen.fps, screen.bitrate), (2560, 90, 20_000_000));
    apply_screen_quality(&mut screen, 0, 30);
    assert_eq!((screen.max_size, screen.fps, screen.bitrate), (2560, 30, 12_000_000));

    let mut player = MirrorStart { watch: Some("chrome".into()), ..screen_request() };
    apply_screen_quality(&mut player, 1080, 60);
    assert_eq!((player.max_size, player.fps, player.bitrate), (1280, 30, 4_000_000));

    let mut webcam = MirrorStart { camera: true, ..screen_request() };
    apply_screen_quality(&mut webcam, 1080, 60);
    assert_eq!((webcam.max_size, webcam.fps, webcam.bitrate), (1280, 30, 4_000_000));
}

#[test]
fn the_pcs_sound_goes_with_a_player_or_when_the_phone_asks() {
    let screen = screen_request();
    assert!(!sends_sound(&screen), "the screen alone, as before");
    assert!(sends_sound(&MirrorStart { audio: true, ..screen.clone() }), "Sound on phone");
    assert!(sends_sound(&MirrorStart { watch: Some("chrome".into()), ..screen }), "Play on phone");
}

#[cfg(windows)]
#[test]
fn encoder_failures_advance_to_the_next_candidate() {
    ensure_mf_started().unwrap();
    let first = video_encoder_activations(MFVideoFormat_H264, None).unwrap().remove(0);
    let second = video_encoder_activations(MFVideoFormat_H264, None).unwrap().remove(0);
    let third = video_encoder_activations(MFVideoFormat_H264, None).unwrap().remove(0);
    let mut attempts = 0;
    let encoder = try_video_encoders(vec![first, second, third], "h264", Surface::Cpu, |transform| {
        attempts += 1;
        if attempts == 1 {
            return Err(windows::core::Error::from(E_INVALIDARG));
        }
        ScreenEncoder::from_transform("h264", transform, 320, 240, 30, 2_000_000, None)
    })
    .unwrap();
    assert_eq!(attempts, 2);
    assert!(!encoder.info.name.is_empty(), "the candidate's name comes with it");
    let mut encoder = Some(encoder);
    let input = vec![128; 320 * 240 * 3 / 2];
    let stop = AtomicBool::new(false);
    let mut packets = 0;
    for i in 0..8 {
        packets += encoder.as_mut().unwrap().encode(&input, i * 333_333, 333_333, &stop).unwrap().len();
    }
    assert!(packets > 0);
    assert!(ScreenEncoder::next_encoder(&mut encoder, "h264", 320, 240, 30, 2_000_000));
    let mut keys = 0;
    for i in 0..8 {
        keys += encoder
            .as_mut()
            .unwrap()
            .encode(&input, i * 333_333, 333_333, &stop)
            .unwrap()
            .iter()
            .filter(|(keyframe, _)| *keyframe)
            .count();
    }
    assert!(keys > 0, "a replacement encoder starts with a keyframe");
    assert!(!ScreenEncoder::next_encoder(&mut encoder, "h264", 320, 240, 30, 2_000_000));
    assert!(encoder.is_none());
}

/// Fake candidates sharing `log`, each noting when it's activated.
#[cfg(windows)]
fn fake_candidates(
    log: &Arc<Mutex<crate::platform::fake_encoder_mft::FakeLog>>,
    names: &[&'static str],
) -> Vec<Candidate> {
    use crate::platform::fake_encoder_mft::{FakeConfig, FakeEncoder};
    ensure_mf_started().unwrap();
    names
        .iter()
        .map(|&name| {
            let log = Arc::clone(log);
            Candidate {
                source: CandidateSource::Fake(Box::new(move || {
                    log.lock().unwrap().calls.push(format!("activate:{name}"));
                    Ok(FakeEncoder::create_with_log(FakeConfig::default(), Arc::clone(&log)).0)
                })),
                info: CandidateInfo { name: name.into(), ..CandidateInfo::default() },
            }
        })
        .collect()
}

/// Every encoder is shut down when it goes, and a failed one before
/// the next is activated.
#[cfg(windows)]
#[test]
fn encoders_are_shut_down_before_the_next_one_starts() {
    let log = Arc::default();
    let candidates = fake_candidates(&log, &["first", "second"]);
    let encoder = try_video_encoders(candidates, "h264", Surface::Cpu, |transform| {
        ScreenEncoder::from_transform("h264", transform, 320, 240, 30, 2_000_000, None)
    })
    .unwrap();
    assert_eq!(encoder.info.name, "first");
    let mut encoder = Some(encoder);
    assert!(ScreenEncoder::next_encoder(&mut encoder, "h264", 320, 240, 30, 2_000_000));
    assert_eq!(encoder.as_ref().unwrap().info.name, "second");
    drop(encoder);
    let lifetime: Vec<String> = log
        .lock()
        .unwrap()
        .calls
        .iter()
        .filter(|call| call.starts_with("activate") || *call == "shutdown")
        .cloned()
        .collect();
    assert_eq!(lifetime, ["activate:first", "shutdown", "activate:second", "shutdown"]);
}

/// An encoder as MFTEnum2 lists it, never activated.
#[cfg(windows)]
fn listed(name: &'static str, clsid: u128, adapter: Option<u64>) -> Candidate {
    Candidate {
        source: CandidateSource::Fake(Box::new(|| Err(E_FAIL.into()))),
        info: CandidateInfo { clsid: windows::core::GUID::from_u128(clsid), name: name.into(), adapter },
    }
}

/// What a crash in an encoder is matched against: its DLL's file name (#1282).
#[cfg(windows)]
#[test]
fn the_encoder_dll_is_named_by_its_file() {
    let amd = r"C:\Windows\System32\DriverStore\FileRepository\u0398765.inf_amd64_1\B1\amdh264enc64.dll";
    assert_eq!(dll_file_name(amd).as_deref(), Some("amdh264enc64.dll"));
    assert_eq!(dll_file_name(r#""C:\Windows\System32\mfh264enc.dll""#).as_deref(), Some("mfh264enc.dll"));
    assert_eq!(dll_file_name("amdh264enc64.dll").as_deref(), Some("amdh264enc64.dll"));
    assert_eq!(dll_file_name(r"C:\Windows\"), None);
    assert_eq!(dll_file_name("  "), None);
}

#[cfg(windows)]
fn names(candidates: &[Candidate]) -> Vec<&str> {
    candidates.iter().map(|candidate| candidate.info.name.as_str()).collect()
}

#[cfg(windows)]
const INTEL: Adapter =
    Adapter { vendor: 0x8086, device: 0x9a49, subsys: 0x0a1f_1028, driver: [31, 0, 101, 5186] };

/// Encoders that failed on this PC are left out, and one listed
/// twice for the same GPU is tried once.
#[cfg(windows)]
#[test]
fn encoders_that_failed_are_left_out_and_each_is_tried_once() {
    let mut memory = encoder_memory::Memory::load(None, 1);
    let failed =
        encoder_key(&listed("intel", 1, Some(7)).info, "h264", Surface::Gpu, |_| Some(INTEL)).unwrap();
    memory.record_failure(&failed, "output_wait", ERROR_TIMEOUT.to_hresult().0, 20_000, Instant::now());
    let candidates = || {
        vec![
            listed("intel", 1, Some(7)),
            listed("intel again", 1, Some(7)),
            listed("intel on the other GPU", 1, Some(8)),
            listed("nameless", 0, Some(7)),
            listed("nameless too", 0, Some(7)),
            listed("software", 2, None),
        ]
    };
    let now = Instant::now();
    let skip = |key: &EncoderKey| memory.skip(key, 20_000, now);
    // From memory, after the GPU path saw it fail.
    let usable = usable_candidates(candidates(), "h264", Surface::Cpu, |_| Some(INTEL), skip);
    assert_eq!(names(&usable), ["intel on the other GPU", "nameless", "nameless too", "software"]);
    // Another codec is another encoder.
    let usable = usable_candidates(candidates(), "h265", Surface::Gpu, |_| Some(INTEL), skip);
    assert_eq!(names(&usable)[..2], ["intel", "intel on the other GPU"]);
}

/// With every HEVC hardware encoder failed, screen sharing goes for
/// H.264 in hardware rather than HEVC in software.
#[cfg(windows)]
#[test]
fn hevc_that_fails_in_hardware_gives_way_to_h264() {
    let mut memory = encoder_memory::Memory::load(None, 1);
    for codec in ["h265", "h264"] {
        let key = encoder_key(&listed("amd", 3, Some(7)).info, codec, Surface::Gpu, |_| Some(INTEL)).unwrap();
        memory.record_failure(&key, "process_output", MF_E_TRANSFORM_STREAM_CHANGE.0, 20_000, Instant::now());
    }
    let now = Instant::now();
    let skip = |key: &EncoderKey| memory.skip(key, 20_000, now);
    let candidates = || vec![listed("amd", 3, Some(7)), listed("software", 2, None)];
    assert!(usable_candidates(candidates(), "h265", Surface::Cpu, |_| Some(INTEL), skip).is_empty());
    assert!(usable_candidates(candidates(), "h265", Surface::Gpu, |_| Some(INTEL), skip).is_empty());
    let h264 = usable_candidates(candidates(), "h264", Surface::Cpu, |_| Some(INTEL), skip);
    assert_eq!(names(&h264), ["software"], "H.264 keeps its software encoder");

    let with_another_gpu =
        vec![listed("amd", 3, Some(7)), listed("nvidia", 4, Some(9)), listed("software", 2, None)];
    let usable = usable_candidates(with_another_gpu, "h265", Surface::Cpu, |_| Some(INTEL), skip);
    assert_eq!(names(&usable), ["nvidia"]);
}

/// Each GPU is known by its IDs and driver version, as Device Manager
/// shows them (32.0.16.2124 is 32, 0, 16, 2124).
#[cfg(windows)]
#[test]
fn gpus_are_known_by_their_ids_and_driver_version() {
    for adapter in video_adapters().unwrap_or_default() {
        let identity = adapter_identity(adapter.luid).expect("DXGI describes its own adapters");
        assert_ne!(identity.vendor, 0);
        assert_ne!(identity.driver, [0; 4]);
        assert!(identity.driver[0] >= 10, "{:?}", identity.driver);
        assert_eq!(adapter_identity(adapter.luid), Some(identity));
    }
    assert_eq!(adapter_identity(0x903_0001), None);
}

/// What a problem report needs to know of an encoder that worked or
/// failed reaches the log, the GPU's driver version as numbers the
/// log doesn't take for an address.
#[cfg(windows)]
#[test]
fn encoder_logs_say_which_encoder_and_gpu() {
    use nectarlink_core::diag::{RingLayer, RingLog};
    use tracing_subscriber::prelude::*;

    use crate::platform::fake_encoder_mft::FakeConfig;
    let dir = tempfile::tempdir().unwrap();
    let ring = Arc::new(RingLog::open(dir.path(), 1 << 20).unwrap());
    let gpu = video_adapters().unwrap_or_default().first().map(|adapter| adapter.luid);
    let info = CandidateInfo {
        clsid: windows::core::GUID::from_u128(0x966f107c_8ea2_425d_b822_e4a71bef01d7),
        name: "Fake H.264 Encoder MFT".into(),
        adapter: gpu,
    };
    let subscriber = tracing_subscriber::registry().with(RingLayer::new(ring.clone()));
    tracing::subscriber::with_default(subscriber, || {
        let (mut working, _log) = fake_encoder(FakeConfig::default());
        working.info = info.clone();
        assert!(!feed(&mut working, 4).unwrap().is_empty());
        // Other tests reach these lines at the same time with no
        // subscriber, which tracing may remember as nobody listening.
        tracing::callsite::rebuild_interest_cache();
        working.log_ready();
        let (mut silent, _log) = fake_encoder(FakeConfig { depth: u32::MAX, ..FakeConfig::default() });
        silent.info = info.clone();
        let error = feed(&mut silent, 60).unwrap_err();
        tracing::callsite::rebuild_interest_cache();
        silent.log_failure(&error);
    });
    let out = std::fs::read_to_string(&ring.files()[0]).unwrap();
    let ready = out.lines().find(|line| line.contains("video encoder ready")).expect(&out);
    let failed = out.lines().find(|line| line.contains("video encoder failed")).expect(&out);
    for line in [ready, failed] {
        assert!(line.contains("nectarlink_desktop::pc_mirror"), "{line}");
        assert!(!line.contains("<hidden>"), "{line}");
        assert!(line.contains("backend=\"Fake H.264 Encoder MFT\""), "{line}");
        assert!(line.contains("code=966F107C-8EA2-425D-B822-E4A71BEF01D7"), "{line}");
        assert!(line.contains("codec=h264 "), "{line}");
        assert!(line.contains("format=cpu kind=async"), "{line}");
        assert!(!line.contains("subsys="), "it names the PC's model: {line}");
        assert!(line.contains("empty_outputs=0"), "{line}");
        if let Some(identity) = gpu.and_then(adapter_identity) {
            let [a, b, c, d] = identity.driver;
            let numbers = format!(
                "vendor={} gpu_device={} drv_a={a} drv_b={b} drv_c={c} drv_d={d}",
                identity.vendor, identity.device
            );
            assert!(line.contains(&numbers), "{line}");
        }
    }
    assert!(failed.contains("state=output_wait"), "{failed}");
    assert!(failed.contains("started=false"), "{failed}");
    assert!(ready.contains(" ms="), "{ready}");
}

/// A hardware encoder that never answers is skipped for the rest of
/// the run, a stop isn't held against it, and one that works is
/// forgotten.
#[cfg(windows)]
#[test]
fn encoders_that_fail_to_start_are_remembered() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    // An adapter no PC has: remembered for this run only.
    let info = CandidateInfo {
        clsid: windows::core::GUID::from_u128(0x0005_c1e9_0300),
        name: "never answers".into(),
        adapter: Some(0x903_0001),
    };
    let key = encoder_key(&info, "h264", Surface::Cpu, adapter_identity).unwrap();
    let skipped =
        || encoder_memory::with(|memory| memory.skip(&key, encoder_memory::today(), Instant::now()));

    let (mut cancelled, _log) = fake_encoder(FakeConfig { depth: u32::MAX, ..FakeConfig::default() });
    cancelled.info = info.clone();
    let nv12 = vec![128u8; 320 * 240 * 3 / 2];
    let error = cancelled.encode(&nv12, 0, 333_333, &AtomicBool::new(true)).unwrap_err();
    cancelled.note_failure(&error);
    assert_eq!(skipped(), None, "stopping isn't a failure");

    let (mut silent, _log) = fake_encoder(FakeConfig { depth: u32::MAX, ..FakeConfig::default() });
    silent.info = info.clone();
    let error = feed(&mut silent, 60).unwrap_err();
    silent.note_failure(&error);
    assert_eq!(skipped(), Some(Skip::FailedThisRun));

    let (mut working, _log) = fake_encoder(FakeConfig::default());
    working.info = info;
    assert!(!feed(&mut working, 4).unwrap().is_empty());
    assert_eq!(skipped(), None);
}

#[cfg(windows)]
fn fake_encoder(
    config: crate::platform::fake_encoder_mft::FakeConfig,
) -> (ScreenEncoder, Arc<Mutex<crate::platform::fake_encoder_mft::FakeLog>>) {
    ensure_mf_started().unwrap();
    let (transform, log) = crate::platform::fake_encoder_mft::FakeEncoder::create(config);
    let encoder = ScreenEncoder::from_transform("h264", transform, 320, 240, 30, 2_000_000, None).unwrap();
    (encoder, log)
}

/// Feeds `frames` grey frames 33 ms apart, as the capture loop does,
/// and returns what came out.
#[cfg(windows)]
fn feed(encoder: &mut ScreenEncoder, frames: i64) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
    let nv12 = vec![128u8; 320 * 240 * 3 / 2];
    let stop = AtomicBool::new(false);
    let mut packets = Vec::new();
    for i in 0..frames {
        let tick = Instant::now();
        packets.extend(encoder.encode(&nv12, i * 333_333, 333_333, &stop)?);
        if let Some(rest) = Duration::from_millis(33).checked_sub(tick.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    Ok(packets)
}

/// Feeds frames 33 ms apart for `time`, then collects what's still to
/// come.
#[cfg(windows)]
fn feed_for(encoder: &mut ScreenEncoder, time: Duration) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
    let nv12 = vec![128u8; 320 * 240 * 3 / 2];
    let stop = AtomicBool::new(false);
    let mut packets = Vec::new();
    let started = Instant::now();
    let mut tick = 0i64;
    while started.elapsed() < time {
        let at = Instant::now();
        packets.extend(encoder.encode(&nv12, tick * 333_333, 333_333, &stop)?);
        if let Some(rest) = Duration::from_millis(33).checked_sub(at.elapsed()) {
            std::thread::sleep(rest);
        }
        tick += 1;
    }
    let until = Instant::now() + Duration::from_millis(300);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
        packets.extend(encoder.collect(&stop)?);
    }
    Ok(packets)
}

/// Feeds frames 33 ms apart until `inputs` have gone in (on a busy
/// machine the encoder may ask too late for some ticks), then
/// collects what's still to come.
#[cfg(windows)]
fn feed_until(encoder: &mut ScreenEncoder, inputs: u32) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
    let nv12 = vec![128u8; 320 * 240 * 3 / 2];
    let stop = AtomicBool::new(false);
    let mut packets = Vec::new();
    let mut tick = 0i64;
    while encoder.pump.counts().inputs < inputs {
        assert!(
            tick < i64::from(inputs) * 3 + 30,
            "only {} of {inputs} frames went in",
            encoder.pump.counts().inputs
        );
        let started = Instant::now();
        packets.extend(encoder.encode(&nv12, tick * 333_333, 333_333, &stop)?);
        if let Some(rest) = Duration::from_millis(33).checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
        tick += 1;
    }
    let until = Instant::now() + Duration::from_millis(300);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
        packets.extend(encoder.collect(&stop)?);
    }
    Ok(packets)
}

/// #903/#116: an encoder that wants a few frames before its first
/// output (this timed out after 2 s when each frame waited for its
/// output). It gets them, and answers in a few frames.
#[cfg(windows)]
#[test]
fn a_buffering_async_encoder_gets_frames_until_it_answers() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    let (mut encoder, log) = fake_encoder(FakeConfig { depth: 3, ..FakeConfig::default() });
    let started = Instant::now();
    let packets = feed(&mut encoder, 10).unwrap();
    // Ten frames take about 330 ms; one 2 s wait would take longer
    // than this, while a slow runner still fits.
    assert!(started.elapsed() < Duration::from_secs(2), "no timeout on the way");
    assert!(packets.len() >= 6, "{} packets", packets.len());
    assert!(packets[0].0 && has_h264_idr(&packets[0].1), "it starts with a keyframe");
    assert!(packets[1..].iter().all(|(key, _)| !key));
    assert!(encoder.pump.started());
    let log = log.lock().unwrap();
    assert!(log.violations.is_empty(), "{:?}", log.violations);
    assert!(log.inputs >= 8, "{} frames went in", log.inputs);
}

/// #903/#116: an encoder that answers its first output with a stream
/// change (this got E_UNEXPECTED when ProcessOutput was called again
/// at once). The frame comes with the next output event, with the
/// new sequence header in front of it.
#[cfg(windows)]
#[test]
fn a_stream_change_on_an_async_encoder_waits_for_the_next_output_event() {
    use crate::platform::fake_encoder_mft::{FakeConfig, SEQUENCE_HEADER};
    let (mut encoder, log) = fake_encoder(FakeConfig { stream_change: true, ..FakeConfig::default() });
    let packets = feed(&mut encoder, 4).unwrap();
    assert!(!packets.is_empty());
    let (key, first) = &packets[0];
    assert!(*key);
    assert!(first.starts_with(SEQUENCE_HEADER), "the new sequence header leads the keyframe");
    assert!(has_h264_idr(first));
    let log = log.lock().unwrap();
    assert!(log.violations.is_empty(), "{:?}", log.violations);
    assert_eq!(log.stream_changes, 1);
    assert_eq!(encoder.pump.counts().stream_changes, 1);
}

/// Both, with the encoder filling samples the client allocates.
#[cfg(windows)]
#[test]
fn a_buffering_encoder_with_a_stream_change_fills_our_samples() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    let (mut encoder, log) = fake_encoder(FakeConfig {
        depth: 4,
        stream_change: true,
        provides_samples: false,
        ..FakeConfig::default()
    });
    let packets = feed(&mut encoder, 12).unwrap();
    assert!(packets.len() >= 6, "{} packets", packets.len());
    assert!(packets[0].0 && has_h264_sps(&packets[0].1));
    assert!(log.lock().unwrap().violations.is_empty());
}

#[cfg(windows)]
#[test]
fn live_streaming_settings_go_in_before_the_media_types() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    let (_encoder, log) = fake_encoder(FakeConfig::default());
    let calls = log.lock().unwrap().calls.clone();
    let at = |name: &str| calls.iter().position(|c| c == name).unwrap_or(usize::MAX);
    let types = at("SetOutputType");
    assert!(types < at("SetInputType"), "{calls:?}");
    for setting in ["low_latency", "b_frames", "rate_control", "bitrate", "gop"] {
        assert!(at(&format!("codecapi:{setting}")) < types, "{setting} before the types: {calls:?}");
    }
}

/// An encoder that can allocate its output samples is left to, and
/// one that can't gets buffers with the alignment it asks for.
#[cfg(windows)]
#[test]
fn output_samples_follow_what_the_encoder_says() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    let (mut encoder, log) =
        fake_encoder(FakeConfig { provides_samples: false, can_provide: true, ..FakeConfig::default() });
    assert!(!feed_until(&mut encoder, 3).unwrap().is_empty());
    {
        let log = log.lock().unwrap();
        assert!(log.violations.is_empty(), "{:?}", log.violations);
        assert_eq!(log.client_samples, 0, "it can provide them, so none are passed");
    }

    let (mut encoder, log) =
        fake_encoder(FakeConfig { provides_samples: false, alignment: 64, ..FakeConfig::default() });
    assert!(!feed_until(&mut encoder, 3).unwrap().is_empty());
    let log = log.lock().unwrap();
    assert!(log.violations.is_empty(), "{:?}", log.violations);
    assert!(log.client_samples > 0);
}

/// CPU frames go in as 2D buffers, every row where its pitch says.
#[cfg(windows)]
#[test]
fn cpu_frames_go_in_as_2d_buffers() {
    ensure_mf_started().unwrap();
    let (w, h) = (320usize, 240usize);
    let nv12: Vec<u8> = (0..w * h * 3 / 2).map(|i| (i % 251) as u8).collect();
    // SAFETY: Media Foundation buffer calls on the sample just made; reads stay within its rows.
    unsafe {
        let sample = make_nv12_sample(&nv12, w as u32, h as u32, 0, 333_333).unwrap();
        let buf = sample.GetBufferByIndex(0).unwrap();
        let two_d: IMF2DBuffer = buf.cast().expect("a 2D buffer");
        let mut scanline0 = std::ptr::null_mut();
        let mut pitch = 0i32;
        two_d.Lock2D(&mut scanline0, &mut pitch).unwrap();
        let pitch = pitch as usize;
        assert!(pitch >= w);
        for row in 0..h + h / 2 {
            let got = std::slice::from_raw_parts(scanline0.add(row * pitch), w);
            assert_eq!(got, &nv12[row * w..(row + 1) * w], "row {row}");
        }
        two_d.Unlock2D().unwrap();
        assert!(buf.GetCurrentLength().unwrap() as usize >= w * h * 3 / 2);
    }
}

/// One that takes frames and never answers is given up on in under a
/// second, not 2 s a frame.
#[cfg(windows)]
#[test]
fn an_async_encoder_that_never_answers_times_out_once() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    let (mut encoder, log) = fake_encoder(FakeConfig { depth: u32::MAX, ..FakeConfig::default() });
    let started = Instant::now();
    let error = feed(&mut encoder, 60).unwrap_err();
    assert_eq!(error.code(), ERROR_TIMEOUT.to_hresult());
    assert_eq!(encoder.failure, Some(Stage::OutputWait));
    let took = started.elapsed();
    assert!(took >= crate::platform::encoder_pump::START_TIME, "{took:?}");
    // Room for a loaded test machine.
    assert!(took < crate::platform::encoder_pump::START_TIME * 3, "{took:?}");
    assert!(!encoder.pump.started());
    assert!(log.lock().unwrap().violations.is_empty());
}

#[cfg(windows)]
#[test]
fn async_encoding_honors_cancellation() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    let (mut encoder, _log) = fake_encoder(FakeConfig::default());
    let nv12 = vec![128u8; 320 * 240 * 3 / 2];
    let stop = AtomicBool::new(true);
    let error = encoder.encode(&nv12, 0, 333_333, &stop).unwrap_err();
    assert_eq!(error.code(), MF_E_OPERATION_CANCELLED);
}

/// An encoder that holds every texture there is, so no frame can go
/// in: given up on, not waited for forever.
#[cfg(windows)]
#[test]
fn an_encoder_holding_every_frame_is_given_up_on() {
    use crate::platform::{encoder_pump::RUNNING_STALL, fake_encoder_mft::FakeConfig};
    let (mut encoder, _log) = fake_encoder(FakeConfig::default());
    assert!(!feed(&mut encoder, 3).unwrap().is_empty());
    let stop = AtomicBool::new(false);
    let since = Instant::now();
    let mut result = Ok(Vec::new());
    // Each tick finds the pool full.
    while result.is_ok() && since.elapsed() < RUNNING_STALL * 2 {
        result = encoder.collect(&stop);
        std::thread::sleep(Duration::from_millis(33));
    }
    let error = result.expect_err("an encoder that never lets go is rebuilt");
    assert_eq!(error.code(), ERROR_TIMEOUT.to_hresult());
    assert_eq!(encoder.failure, Some(Stage::FramesHeld));
    assert!(since.elapsed() >= RUNNING_STALL, "{:?}", since.elapsed());
}

/// An encoder that skips frames on a still screen gives empty
/// outputs: it's working, not stuck.
#[cfg(windows)]
#[test]
fn empty_outputs_count_as_the_encoder_working() {
    use crate::platform::{
        encoder_pump::{START_GIVE_UP, START_INPUTS, START_TIME},
        fake_encoder_mft::FakeConfig,
    };
    // Empty for longer than an encoder has to start, by the clock
    // however slow the machine, and well short of when one giving
    // only empty outputs is given up on.
    let empty_for = START_TIME + Duration::from_millis(300);
    assert!(empty_for * 2 < START_GIVE_UP);
    let (mut encoder, log) = fake_encoder(FakeConfig { empty_for, ..FakeConfig::default() });
    let packets =
        feed_for(&mut encoder, empty_for + Duration::from_millis(500)).expect("empty outputs are progress");
    assert!(!packets.is_empty());
    assert!(packets[0].0, "the first real output is the keyframe");
    let log = log.lock().unwrap();
    assert!(log.empty_outputs >= START_INPUTS, "{} empty outputs", log.empty_outputs);
    assert!(log.violations.is_empty());
}

/// An encoder that skips every frame of a still screen: asked for a
/// keyframe, which it sends, instead of being rebuilt.
#[cfg(windows)]
#[test]
fn a_still_screen_gets_a_keyframe_asked_for_instead_of_a_rebuild() {
    use crate::platform::{encoder_pump::RUNNING_QUIET, fake_encoder_mft::FakeConfig};
    let still_after = Duration::from_millis(300);
    let (mut encoder, log) =
        fake_encoder(FakeConfig { still_after: Some(still_after), ..FakeConfig::default() });
    let still = still_after + Duration::from_millis(500);
    let mut packets = feed_for(&mut encoder, still).expect("a still screen isn't a stuck encoder");
    // `encoder_pump`'s own tests go through the whole wait on a made-up clock.
    assert_eq!(keyframes_asked(&log), 0, "not asked for before RUNNING_QUIET");
    encoder.pump.age_real_output(RUNNING_QUIET);
    packets.extend(feed_for(&mut encoder, Duration::from_secs(1)).expect("the keyframe comes"));
    assert_eq!(encoder.failure, None);
    let keyframes = packets.iter().filter(|(keyframe, _)| *keyframe).count();
    assert!(keyframes >= 2, "{keyframes} keyframes in {} packets", packets.len());
    assert!(keyframes_asked(&log) >= 1);
    let log = log.lock().unwrap();
    assert!(log.violations.is_empty(), "{:?}", log.violations);
}

/// How often the encoder was asked for a keyframe.
#[cfg(windows)]
fn keyframes_asked(log: &Mutex<crate::platform::fake_encoder_mft::FakeLog>) -> usize {
    log.lock().unwrap().calls.iter().filter(|call| *call == "codecapi:keyframe").count()
}

/// The same, but the keyframe asked for never comes: given up on.
#[cfg(windows)]
#[test]
fn a_still_screen_with_no_keyframe_when_asked_is_given_up_on() {
    use crate::platform::{
        encoder_pump::{QUIET_KEYFRAME_WAIT, RUNNING_QUIET},
        fake_encoder_mft::FakeConfig,
    };
    let still_after = Duration::from_millis(300);
    let (mut encoder, log) = fake_encoder(FakeConfig {
        still_after: Some(still_after),
        ignore_keyframe_requests: true,
        ..FakeConfig::default()
    });
    feed_for(&mut encoder, still_after + Duration::from_millis(500)).expect("not asked for one yet");
    encoder.pump.age_real_output(RUNNING_QUIET);
    // Asked for, and given time: still not given up on.
    feed_for(&mut encoder, Duration::from_millis(500)).expect("it may still send one");
    assert_eq!(keyframes_asked(&log), 1);
    encoder.pump.age_quiet_request(QUIET_KEYFRAME_WAIT);
    let error = feed(&mut encoder, 30).expect_err("given up on");
    let state = format!("{:?}", encoder.pump.counts());
    assert_eq!(error.code(), ERROR_TIMEOUT.to_hresult(), "{state}");
    assert_eq!(encoder.failure, Some(Stage::OutputWait), "{state}");
    assert_eq!(keyframes_asked(&log), 1, "{state}");
    let log = log.lock().unwrap();
    assert!(log.violations.is_empty(), "{:?}", log.violations);
}

/// An encoder that takes requests for a keyframe and never sends one:
/// asked again and again, then given up on so the next one is tried,
/// and not remembered as one that fails to start.
#[cfg(windows)]
#[test]
fn a_keyframe_that_never_comes_is_given_up_on() {
    use crate::platform::{encoder_pump::KEYFRAME_WAIT, fake_encoder_mft::FakeConfig};
    let (mut encoder, log) = fake_encoder(FakeConfig {
        stream_change: true,
        drop_idr_on_change: true,
        ignore_keyframe_requests: true,
        ..FakeConfig::default()
    });
    encoder.info = CandidateInfo {
        clsid: windows::core::GUID::from_u128(0x0005_c1e9_0303),
        name: "no keyframes".into(),
        adapter: Some(0x903_0003),
    };
    let started = Instant::now();
    let error = feed(&mut encoder, 300).expect_err("given up on");
    assert_eq!(encoder.failure, Some(Stage::KeyframeWait));
    assert!(started.elapsed() >= KEYFRAME_WAIT, "{:?}", started.elapsed());
    let asked = log.lock().unwrap().calls.iter().filter(|call| *call == "codecapi:keyframe").count();
    // About six asks in KEYFRAME_WAIT at KEYFRAME_ASK_AGAIN apart; fewer when a
    // busy machine delivers the 33 ms frames late, so only "more than once"
    // is certain.
    assert!(asked >= 3, "asked {asked} times");
    encoder.note_failure(&error);
    let key = encoder.memory_key().unwrap();
    let skipped = encoder_memory::with(|memory| memory.skip(&key, encoder_memory::today(), Instant::now()));
    assert_eq!(skipped, None, "it started: not a failure to start");
}

/// A change of the stream's parameters mid-stream: frames before the
/// next keyframe would need parameters the phone doesn't have, so they
/// wait for it.
#[cfg(windows)]
#[test]
fn frames_after_a_change_of_parameters_wait_for_the_next_keyframe() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    let (mut encoder, log) = fake_encoder(FakeConfig {
        stream_change: true,
        stream_change_at: 4,
        keyframe_after: 2,
        ..FakeConfig::default()
    });
    let packets = feed_until(&mut encoder, 12).unwrap();
    let changed_at = log.lock().unwrap().changed_at.expect("the stream changed");
    let frame = |bytes: &[u8]| u64::from(*bytes.last().unwrap());
    assert!(packets.iter().any(|(key, bytes)| !key && frame(bytes) < changed_at), "frames went out before");
    let after: Vec<_> = packets.iter().filter(|(_, bytes)| frame(bytes) >= changed_at).collect();
    assert!(!after.is_empty());
    assert!(after[0].0, "the first frame after the change is a keyframe");
    assert!(has_h264_sps(&after[0].1), "with the new parameters");
    assert!(log.lock().unwrap().violations.is_empty());
}

/// Intel's encoders ask for several frames at once. Refusing one of
/// them costs that request only.
#[cfg(windows)]
#[test]
fn a_refused_frame_costs_one_request_not_all() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    let (mut encoder, log) =
        fake_encoder(FakeConfig { need_burst: 3, refuse_first: 1, ..FakeConfig::default() });
    // All three requests are in before the first frame.
    let deadline = Instant::now() + Duration::from_secs(1);
    while encoder.pump.counts().need_inputs < 3 && Instant::now() < deadline {
        encoder.poll_events(Duration::from_millis(5)).unwrap();
    }
    assert_eq!(encoder.pump.counts().need_inputs, 3);
    let packets = feed_until(&mut encoder, 9).expect("the other requests still stand");
    assert_eq!(packets.len(), 9);
    let log = log.lock().unwrap();
    assert_eq!(log.refused, 1);
    assert_eq!(log.inputs, 9);
    assert!(log.violations.is_empty(), "{:?}", log.violations);
}

/// An encoder that keeps asking for frames and refuses every one:
/// given up on, though each request is new.
#[cfg(windows)]
#[test]
fn an_encoder_refusing_every_frame_it_asks_for_is_given_up_on() {
    use crate::platform::{encoder_pump::START_TIME, fake_encoder_mft::FakeConfig};
    let (mut encoder, log) =
        fake_encoder(FakeConfig { refuse_first: u32::MAX, ask_after_refusal: true, ..FakeConfig::default() });
    let started = Instant::now();
    let error = feed(&mut encoder, 300).expect_err("a stream with no frames in it");
    assert_eq!(error.code(), ERROR_TIMEOUT.to_hresult());
    assert_eq!(encoder.failure, Some(Stage::InputRefused));
    assert!(started.elapsed() >= START_TIME, "{:?}", started.elapsed());
    let log = log.lock().unwrap();
    assert!(log.refused >= 8, "refused {}", log.refused);
    assert_eq!(log.inputs, 0);
    assert!(log.violations.is_empty(), "{:?}", log.violations);
}

/// Several requests at the start each get a frame.
#[cfg(windows)]
#[test]
fn a_burst_of_requests_at_the_start_is_used() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    let (mut encoder, log) = fake_encoder(FakeConfig { need_burst: 3, depth: 3, ..FakeConfig::default() });
    let packets = feed_until(&mut encoder, 8).unwrap();
    assert_eq!(packets.len(), 6, "3 frames in before the first output");
    assert!(encoder.pump.counts().need_inputs >= 3 + 7);
    assert!(log.lock().unwrap().violations.is_empty());
}

/// An output announced after its frame's tick is collected on a later
/// tick, or by a tick with no frame.
#[cfg(windows)]
#[test]
fn outputs_announced_late_are_collected_later() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    // Later than a tick waits for its frame's output (25 ms at 30 fps).
    let (mut encoder, log) =
        fake_encoder(FakeConfig { output_delay: Duration::from_millis(45), ..FakeConfig::default() });
    let packets = feed_until(&mut encoder, 10).unwrap();
    assert_eq!(packets.len(), 10);
    assert!(log.lock().unwrap().violations.is_empty());
}

/// An encoder going away first finishes the frames its own thread
/// still works on, is shut down only then, and is released here,
/// not on a work queue thread (#1449).
#[cfg(windows)]
#[test]
fn an_encoder_finishes_its_work_before_it_is_shut_down() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    // Each frame is still being worked on after its tick, which waits
    // 25 ms for its output at 30 fps.
    let (mut encoder, log) =
        fake_encoder(FakeConfig { output_delay: Duration::from_millis(45), ..FakeConfig::default() });
    let nv12 = vec![128u8; 320 * 240 * 3 / 2];
    let stop = AtomicBool::new(false);
    let mut tick = 0i64;
    while encoder.pump.counts().inputs < 3 {
        assert!(tick < 40, "only {} frames went in", encoder.pump.counts().inputs);
        encoder.encode(&nv12, tick * 333_333, 333_333, &stop).unwrap();
        tick += 1;
    }
    drop(encoder);
    let log = log.lock().unwrap();
    assert!(log.violations.is_empty(), "{:?}", log.violations);
    let at = |name: &str| log.calls.iter().position(|c| c == name).unwrap_or(usize::MAX);
    assert!(at("end_of_stream") < at("drain"), "{:?}", log.calls);
    assert!(at("drain") < at("drain_complete"), "{:?}", log.calls);
    assert!(at("drain_complete") < at("shutdown"), "{:?}", log.calls);
    assert!(at("shutdown") < at("released"), "{:?}", log.calls);
    assert_eq!(log.released_on, Some(std::thread::current().id()));
}

/// The same when its outputs fail: the frames after the one that failed are
/// still worked on (#1449).
#[cfg(windows)]
#[test]
fn an_encoder_whose_outputs_fail_finishes_its_work_too() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    let (mut encoder, log) = fake_encoder(FakeConfig {
        output_delay: Duration::from_millis(45),
        fail_outputs: true,
        ..FakeConfig::default()
    });
    let nv12 = vec![128u8; 320 * 240 * 3 / 2];
    let stop = AtomicBool::new(false);
    let failed = (0..40).any(|tick| encoder.encode(&nv12, tick * 333_333, 333_333, &stop).is_err());
    assert!(failed, "the first output fails");
    assert!(encoder.pump.counts().inputs >= 2, "with another frame in hand");
    drop(encoder);
    let log = log.lock().unwrap();
    assert!(log.violations.is_empty(), "{:?}", log.violations);
    let at = |name: &str| log.calls.iter().position(|c| c == name).unwrap_or(usize::MAX);
    assert!(at("drain_complete") < at("shutdown"), "{:?}", log.calls);
}

/// An error the encoder reports as an event stops it, at that step.
#[cfg(windows)]
#[test]
fn an_error_event_stops_the_encoder() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    let (mut encoder, _log) = fake_encoder(FakeConfig { error_after: Some(2), ..FakeConfig::default() });
    let error = feed(&mut encoder, 10).unwrap_err();
    assert_eq!(error.code(), windows::Win32::Foundation::E_FAIL);
    assert_eq!(encoder.failure, Some(Stage::Event));
}

/// An encoder whose stream change loses the keyframe it had: a new
/// one is asked for, and only real keyframes are sent as keyframes,
/// so the stream starts with one.
#[cfg(windows)]
#[test]
fn a_keyframe_lost_to_a_stream_change_is_asked_for_again() {
    use crate::platform::fake_encoder_mft::FakeConfig;
    let (mut encoder, log) =
        fake_encoder(FakeConfig { stream_change: true, drop_idr_on_change: true, ..FakeConfig::default() });
    let packets = feed(&mut encoder, 8).unwrap();
    assert!(!packets.is_empty());
    assert!(packets[0].0, "the stream starts with a keyframe");
    for (keyframe, bytes) in &packets {
        assert_eq!(*keyframe, has_h264_idr(bytes), "labelled by what it is");
    }
    assert!(has_h264_sps(&packets[0].1), "with its parameter sets");
    let log = log.lock().unwrap();
    let change = log.calls.iter().position(|call| call == "stream_change").unwrap();
    assert!(log.calls[change..].iter().any(|call| call == "codecapi:keyframe"), "{:?}", log.calls);
    assert!(log.violations.is_empty());
}

/// HEVC comes from hardware or not at all: H.264 in hardware, then in
/// software, is what follows it.
#[cfg(windows)]
#[test]
fn hevc_is_never_encoded_in_software() {
    let memory = encoder_memory::Memory::load(None, 1);
    let now = Instant::now();
    let skip = |key: &EncoderKey| memory.skip(key, 20_000, now);
    let candidates = || vec![listed("amd", 3, Some(7)), listed("software", 2, None)];
    let hevc = usable_candidates(candidates(), "h265", Surface::Cpu, |_| Some(INTEL), skip);
    assert_eq!(names(&hevc), ["amd"]);
    let h264 = usable_candidates(candidates(), "h264", Surface::Cpu, |_| Some(INTEL), skip);
    assert_eq!(names(&h264), ["amd", "software"]);

    // Nor after a hardware one failed.
    let log = Arc::default();
    let mut fakes = fake_candidates(&log, &["hardware", "software"]);
    fakes[0].info = CandidateInfo {
        clsid: windows::core::GUID::from_u128(0x0005_c1e9_0301),
        name: "hardware".into(),
        adapter: Some(0x903_0002),
    };
    fakes[1].info.clsid = windows::core::GUID::from_u128(0x0005_c1e9_0302);
    let encoder = try_video_encoders(fakes, "h265", Surface::Cpu, |transform| {
        ScreenEncoder::from_transform("h265", transform, 320, 240, 30, 2_000_000, None)
    })
    .unwrap();
    let mut encoder = Some(encoder);
    assert!(!ScreenEncoder::next_encoder(&mut encoder, "h265", 320, 240, 30, 2_000_000));
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_capture_reads_the_stream_through_the_portal_connection() {
    let source = ScreenSource {
        id: 11,
        node_id: 57,
        serial: Some(4_294_967_296),
        size: None,
        made: false,
        output: None,
    };
    let legacy = pipewire_target(source, false);
    assert_eq!(legacy, "path=57");
    let target = pipewire_target(source, true);
    assert_eq!(target, "target-object=4294967296");
    assert!(check_pipewire_target(1, false).is_ok());
    assert!(check_pipewire_target(2, false).is_err());
    assert!(check_pipewire_target(2, true).is_ok());
    let args = pipeline_args(&legacy, 1280, 720, None, WaylandCaptureMode::PipeWire, |_| false);
    assert_eq!(args[1], "pipewiresrc");
    assert!(args.contains(&"fd=3".to_owned()), "the portal's PipeWire connection, as fd 3");
    assert!(args.contains(&"path=57".to_owned()));
    assert!(!args.contains(&PIPEWIRE_EXACT_TARGET.to_owned()));
    assert!(!args.contains(&"on-disconnect=error".to_owned()));
    assert!(args.contains(&"video/x-raw,format=BGRx,width=1280,height=720".to_owned()));
    assert_eq!(args.last().map(String::as_str), Some("fd=1"));
    assert!(!args.iter().any(|a| a.starts_with("gl")));
    assert!(args.windows(3).any(|args| args == ["video/x-raw", "!", "videoconvert"]));

    // Through OpenGL: GPU buffers downloaded as RGBA, then the same tail.
    let gl = pipeline_args(&target, 1280, 720, None, WaylandCaptureMode::OpenGl, |_| true);
    assert!(gl.contains(&target));
    assert!(gl.contains(&PIPEWIRE_EXACT_TARGET.to_owned()));
    assert!(gl.contains(&"on-disconnect=error".to_owned()));
    let at = |name: &str| gl.iter().position(|a| a == name).unwrap_or(usize::MAX);
    assert!(gl.windows(5).any(|args| {
        args == [
            "glcolorscale",
            "!",
            "video/x-raw(memory:GLMemory),format=RGBA,width=1280,height=720",
            "!",
            "gldownload",
        ]
    }));
    assert!(at("glupload") < at("glcolorconvert") && at("glcolorconvert") < at("gldownload"));
    assert!(at("gldownload") < at("videoconvert"));
    assert!(!gl.iter().any(|arg| arg == "video/x-raw"));
    assert!(gl.contains(&"video/x-raw,format=BGRx,width=1280,height=720".to_owned()));

    let retry_gl = pipeline_args(&target, 1280, 720, None, WaylandCaptureMode::LastOpenGl, |_| true);
    assert!(retry_gl.iter().any(|arg| arg == "glupload"));
    assert!(!retry_gl.iter().any(|arg| arg == "glcolorscale"));
}

/// GNOME makes a virtual screen the size its reader asks for. KDE's dialog sets the size, and
/// a monitor the PC has keeps its own.
#[cfg(target_os = "linux")]
#[test]
fn a_new_screen_is_asked_for_at_the_viewers_size_only_where_that_works() {
    let made = ScreenSource { id: 11, node_id: 57, serial: None, size: None, made: true, output: None };
    let kde = ScreenSource { size: Some((1920, 1080)), ..made };
    let size = (2560, 1600);
    assert_eq!(size_to_ask(made, size, "ubuntu:GNOME"), Some(size));
    assert_eq!(size_to_ask(ScreenSource { size: Some((1280, 720)), ..made }, size, "GNOME"), Some(size));
    assert_eq!(size_to_ask(kde, size, "KDE"), None);
    assert_eq!(size_to_ask(made, size, "KDE"), Some(size), "nobody said its size");
    assert_eq!(size_to_ask(ScreenSource { made: false, ..made }, size, "GNOME"), None);

    let asked = |mode| pipeline_args("path=57", 2560, 1600, Some(size), mode, |_| true).join(" ");
    assert!(
        asked(WaylandCaptureMode::PipeWire).contains(" ! video/x-raw,width=2560,height=1600 ! videoconvert ")
    );
    for mode in [WaylandCaptureMode::OpenGl, WaylandCaptureMode::LastOpenGl] {
        assert!(asked(mode).contains(" ! video/x-raw(ANY),width=2560,height=1600 ! glupload "));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_selects_only_current_approved_ids() {
    let a = ScreenSource {
        id: 11,
        node_id: 85,
        serial: None,
        size: Some((2560, 1440)),
        made: false,
        output: None,
    };
    let b = ScreenSource {
        id: 12,
        node_id: 92,
        serial: Some(1024),
        size: Some((1440, 2560)),
        made: false,
        output: None,
    };
    let missing_size =
        ScreenSource { id: 13, node_id: 93, serial: None, size: None, made: false, output: None };
    assert!(wayland_displays(&[missing_size, a, b]).is_empty());
    assert_eq!(wayland_displays(&[a, missing_size]).len(), 1);
    let displays = wayland_displays(&[a, missing_size, b]);
    assert_eq!(displays.iter().map(|d| d.id).collect::<Vec<_>>(), [a.id, b.id]);
    assert_eq!((displays[1].width, displays[1].height), (1440, 2560));

    let request = |display| MirrorStart { display, ..screen_request() };
    let mut selection = WaylandSelection::default();
    selection.replace_with(request(Some(b.id))).unwrap();
    assert_eq!(selection.pending.take().unwrap().display, None, "default before consent");
    selection.displays = Some(Vec::new());
    assert!(selection.replace_with(request(Some(b.id))).is_err(), "an empty grant is still a grant");
    selection.displays = Some(displays);
    assert!(selection.replace_with(request(Some(b.node_id))).is_err(), "not a public ID");
    assert!(selection.replace_with(request(Some(missing_size.id))).is_err(), "not in the list");
    assert!(selection.pending.is_none(), "keep the current picture");
    selection.replace_with(request(Some(a.id))).unwrap();
    assert!(selection.replace_with(request(Some(b.node_id))).is_err());
    assert_eq!(selection.pending.as_ref().unwrap().display, Some(a.id));
    selection.replace_with(request(Some(b.id))).unwrap();
    assert_eq!(selection.finish_capture(false).and_then(|r| r.display), Some(b.id));
    assert!(!selection.closing);
    selection.replace_with(request(None)).unwrap();
    assert!(selection.finish_capture(true).is_none(), "don't reuse a failed portal");
    assert!(selection.closing && selection.displays.is_none(), "don't offer IDs from a closed grant");

    // A monitor's sharing has one screen: an ID the viewer still has from before is no reason
    // to turn it down when it asks for another size or quality.
    let mut monitor =
        WaylandSelection { monitor: true, displays: Some(Vec::new()), ..WaylandSelection::default() };
    monitor.replace_with(request(Some(a.id))).unwrap();
    assert_eq!(monitor.pending.unwrap().display, None);
}

#[cfg(target_os = "linux")]
#[test]
fn only_the_current_viewer_lists_the_wayland_grant() {
    let viewer = DeviceId([1; 32]);
    let other = DeviceId([2; 32]);
    let mut active = ActiveSession {
        peer: viewer,
        stop: Arc::default(),
        force_keyframe: Arc::default(),
        watching: false,
        window: None,
        camera: false,
        monitor: false,
        run: None,
        video_ready: false,
        input_portal: None,
        output_pointer: None,
        wayland: Some(WaylandSelection::default()),
    };
    assert!(active.displays_for(&viewer).is_empty(), "not granted");
    let source = ScreenSource {
        id: 11,
        node_id: 85,
        serial: None,
        size: Some((2560, 1440)),
        made: false,
        output: None,
    };
    active.wayland.as_mut().unwrap().displays = Some(wayland_displays(&[source]));
    assert_eq!(active.displays_for(&viewer).len(), 1);
    assert!(active.displays_for(&other).is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_capture_can_return_to_pipewire_without_looping() {
    use WaylandCaptureMode::{LastOpenGl, OpenGl, PipeWire, RetryPipeWire};

    assert_eq!(PipeWire.fallback(), Some(OpenGl));
    assert_eq!(OpenGl.fallback(), Some(RetryPipeWire));
    assert!(!RetryPipeWire.uses_gl());
    assert_eq!(RetryPipeWire.fallback(), Some(LastOpenGl));
    assert!(LastOpenGl.uses_gl());
    assert_eq!(LastOpenGl.fallback(), None);
}

#[cfg(target_os = "linux")]
#[test]
fn gamescopes_screen_is_never_read_through_opengl() {
    let mut tried = vec![WaylandCaptureMode::PipeWire];
    while let Some(next) = tried.last().unwrap().gamescope_fallback() {
        tried.push(next);
    }
    assert_eq!(tried, [WaylandCaptureMode::PipeWire, WaylandCaptureMode::RetryPipeWire]);
}

/// Gamescope's capture is asked to end first (#1890): one that doesn't is still gone in the end.
#[cfg(target_os = "linux")]
#[test]
fn a_capture_is_asked_to_end_before_it_is_killed() {
    use std::io::Read;
    // Up once it has written a byte: its `trap` is in place then.
    let start = |script: &str| {
        let mut child = std::process::Command::new("sh")
            .args(["-c", script])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdout.as_mut().unwrap().read_exact(&mut [0; 1]).unwrap();
        child
    };
    let mut willing = start("trap 'exit 0' INT; echo; while :; do sleep 0.01; done");
    assert_eq!(end_pipeline(&mut willing, true), PipelineEnd::Asked);
    assert!(willing.wait().unwrap().success(), "it ended by itself");
    assert_eq!(end_pipeline(&mut willing, true), PipelineEnd::Already);

    let mut stuck = start("trap '' INT; echo; exec sleep 30");
    assert_eq!(end_pipeline(&mut stuck, true), PipelineEnd::Killed);
    assert!(stuck.try_wait().unwrap().is_some());

    let mut elsewhere = start("trap 'exit 0' INT; echo; while :; do sleep 0.01; done");
    assert_eq!(end_pipeline(&mut elsewhere, false), PipelineEnd::Killed, "a portal's, as before");
}

#[cfg(target_os = "linux")]
#[test]
fn the_drawn_pointer_shows_while_it_moves() {
    let mut pointer = DrawnPointer::default();
    let start = Instant::now();
    let screen = (1280, 800);
    let dst = (640, 400);
    // Parked since before sharing: not drawn, nor without a pointer.
    assert_eq!(pointer.place(Some(((100, 100), screen)), dst, start), None);
    assert_eq!(pointer.place(None, dst, start), None);
    // Moved: drawn where it is, scaled to the picture.
    assert_eq!(pointer.place(Some(((640, 400), screen)), dst, start), Some((320, 200)));
    let later = start + Duration::from_secs(2);
    assert_eq!(pointer.place(Some(((640, 400), screen)), dst, later), Some((320, 200)));
    // Still for as long as Gamescope waits: hidden, until it moves again.
    let still = start + DrawnPointer::HIDE_AFTER;
    assert_eq!(pointer.place(Some(((640, 400), screen)), dst, still), None);
    assert_eq!(pointer.place(Some(((1279, 799), screen)), dst, still), Some((639, 399)));
}

#[cfg(target_os = "linux")]
#[test]
fn the_drawn_pointer_is_large_enough_for_a_phone() {
    assert_eq!([(2560, 1440), (1920, 1080), (1280, 720), (854, 480)].map(pointer_scale), [4, 3, 2, 1]);
    assert_eq!(pointer_scale((320, 200)), 1);
    // The pixels drawn, as a box from the tip.
    let drawn = |scale| {
        let mut frame = vec![7u8; 100 * 80 * 4];
        draw_cursor_pointer(&mut frame, 100, 80, (5, 6), scale);
        let changed: Vec<_> =
            (0..100 * 80).filter(|i| frame[i * 4] != 7).map(|i| (i % 100, i / 100)).collect();
        let far = |side: fn(&(usize, usize)) -> usize| changed.iter().map(side).max().unwrap() + 1;
        assert!(changed.contains(&(5, 6)), "the tip is where the pointer is");
        (far(|p| p.0) - 5, far(|p| p.1) - 6)
    };
    assert_eq!(drawn(1), (10, 14));
    assert_eq!(drawn(4), (40, 56));
    // Half out of the picture: cut off, not wrapped or out of bounds.
    let mut frame = vec![0u8; 100 * 80 * 4];
    draw_cursor_pointer(&mut frame, 100, 80, (95, 75), 4);
    draw_cursor_pointer(&mut frame, 100, 80, (-10, -10), 4);
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_black_frame_probe_ignores_alpha_and_small_cursor() {
    let mut frame = [0u8; 320 * 240 * 4];
    for pixel in frame.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    frame[..4].fill(255);
    assert!(wayland_frame_is_nearly_black(&frame));

    frame[320 * 4 * 100..320 * 4 * 120].fill(20);
    assert!(!wayland_frame_is_nearly_black(&frame));
}

#[test]
fn computes_target_dimensions_and_nv12() {
    assert_eq!(target_dimensions(1080, 1920, 1280), (720, 1280));
    assert_eq!(target_dimensions(2160, 3840, 1920), (1080, 1920));
    assert_eq!(target_dimensions(3840, 2160, 2560), (2560, 1440));
    assert_eq!(target_dimensions(2160, 3840, u32::MAX), (1440, 2560));
    assert_eq!(target_dimensions(1280, 720, 2560), (1280, 720));
    let (w, h) = target_dimensions(1920, 1080, 1280);
    let bgra = vec![128u8; (w as usize) * (h as usize) * 4];
    let mut nv12 = Vec::new();
    bgra_to_nv12(&bgra, w as usize, h as usize, &mut nv12);
    assert_eq!(nv12.len(), (w as usize) * (h as usize) * 3 / 2);
}

/// Text stays sharp only when each pixel of the screen is one of the video's.
#[test]
fn a_screen_within_the_limit_is_sent_pixel_for_pixel() {
    for screen in [
        (1920, 1080),
        (1080, 1920),
        (1366, 768),
        (1680, 1050),
        (1920, 1200),
        (2256, 1504),
        (2560, 1080),
        (2560, 1440),
        (2560, 1600),
    ] {
        assert_eq!(target_dimensions(screen.0, screen.1, 2560), screen);
    }
    // 4:2:0 video has even sides, so an odd one (a window, mostly) loses a line.
    assert_eq!(target_dimensions(1281, 721, 2560), (1280, 720));
    // Made smaller: in the same shape, never past the limit, odd or not.
    for (w, h) in [(3840, 2160), (3440, 1440), (5120, 1440), (2736, 1824), (1440, 3440)] {
        for max in [854, 960, 1280, 1281, 1920, 2560] {
            let (tw, th) = target_dimensions(w, h, max);
            assert!(tw % 2 == 0 && th % 2 == 0 && tw.max(th) <= max, "{w}x{h} within {max}: {tw}x{th}");
            let (shape, sent) = (f64::from(w) / f64::from(h), f64::from(tw) / f64::from(th));
            assert!((sent / shape - 1.0).abs() < 0.01, "{w}x{h} within {max}: {tw}x{th}");
        }
    }
    // Nothing smaller than an encoder takes.
    assert_eq!(target_dimensions(1, 1, 1280), (64, 64));
    assert_eq!(target_dimensions(4000, 10, 1280), (1280, 64));
}

/// Only a viewer that uses the screen as a monitor gets more than 2560: 0.1.8 asks for 4096
/// at its Sharper quality, for what it knows to be cut to 2560.
#[test]
fn only_a_monitor_gets_a_4k_screen_pixel_for_pixel() {
    let monitor = Some(nectarlink_core::MirrorMonitor { width: 3840, height: 2160 });
    let sharper = MirrorStart { max_size: 4096, ..screen_request() };
    assert_eq!(monitor_edge(&sharper), 2560);
    let asked = MirrorStart { max_size: 3840, monitor, ..screen_request() };
    assert_eq!(monitor_edge(&asked), 3840);
    assert_eq!(dimensions_within(3840, 2160, asked.max_size, monitor_edge(&asked)), (3840, 2160));
    assert_eq!(dimensions_within(3840, 2160, sharper.max_size, monitor_edge(&sharper)), (2560, 1440));
    // Shown on a smaller monitor than its own: made to fit that one, once, here.
    assert_eq!(dimensions_within(3840, 2160, 1920, 3840), (1920, 1080));
    assert_eq!(dimensions_within(5120, 2880, 5120, 3840), (3840, 2160));
}

/// 1080 lines aren't a whole number of the 16-line blocks video is made of: the encoder
/// pads them, and a viewer that crops to the size in the stream's config gets each line back
/// where it was.
#[cfg(any(windows, target_os = "linux"))]
#[test]
fn every_line_of_a_1080_line_screen_comes_out_where_it_was() {
    let (w, h) = target_dimensions(1920, 1080, 1920);
    assert_eq!((w, h), (1920, 1080));
    let mut enc = new_pc_encoder("h264", w, h, 30, 20_000_000).expect("ScreenEncoder");
    let mut dec = crate::platform::h264::Decoder::new_for_codec("h264").expect("H264 Decoder");
    // Bands of 2 lines, the pattern small text breaks up into first. A picture resampled by
    // 1072/1080 has them out of step by half a band after 135 lines, and grey there.
    let dark = |row: usize| row % 4 < 2;
    let mut bgra = vec![255u8; (w as usize) * (h as usize) * 4];
    for (row, line) in bgra.chunks_exact_mut(w as usize * 4).enumerate() {
        for px in line.as_chunks_mut::<4>().0 {
            px[..3].fill(if dark(row) { 20 } else { 235 });
        }
    }
    let mut nv12 = Vec::new();
    bgra_to_nv12(&bgra, w as usize, h as usize, &mut nv12);
    let stop = AtomicBool::new(false);
    let mut last = None;
    for i in 0..12 {
        for (_, data) in enc.encode(&nv12, i * 333_333, 333_333, &stop).expect("encode frame") {
            if let Some(picture) = dec.decode(&data, i as u64 * 33_333).expect("decode packet").pop() {
                last = Some(picture);
            }
        }
    }
    let picture = last.expect("a decoded picture");
    // A decoder may say the padded size; never less than what was sent.
    assert!(picture.width >= w && picture.height >= h, "{}x{}", picture.width, picture.height);
    let shown = crate::platform::h264::to_bgrx(&picture, w, h);
    assert_eq!(shown.len(), bgra.len());
    for (row, line) in shown.chunks_exact(w as usize * 4).enumerate() {
        let middle = line[w as usize / 2 * 4];
        assert!(if dark(row) { middle < 90 } else { middle > 165 }, "line {row} came out at {middle}");
    }
}

#[test]
fn recognizes_hevc_random_access_frames_and_parameter_sets() {
    let headers = [
        0, 0, 0, 1, 0x40, 1, // VPS
        0, 0, 1, 0x42, 1, // SPS
        0, 0, 0, 1, 0x44, 1, // PPS
    ];
    let idr = [0, 0, 1, 0x26, 1]; // IDR_W_RADL, type 19
    assert!(has_h265_parameters(&headers));
    assert!(!has_h265_irap(&headers));
    assert!(has_h265_irap(&idr));
    assert!(has_h265_irap(&[0, 0, 1, 0x2e, 1]), "reserved IRAP, type 23");
    assert!(!has_h265_irap(&[0, 0, 1, 0x30, 1]), "type 24 isn't one");
    assert!(!has_h265_parameters(&idr));
}

#[test]
fn hevc_encoder_round_trips_when_available() {
    let (w, h) = target_dimensions(1280, 720, 1280);
    let mut enc = match ScreenEncoder::new_for_codec("h265", w, h, 30, 2_000_000) {
        Ok(encoder) => encoder,
        Err(error) => {
            eprintln!("HEVC encoder unavailable: {error}");
            return;
        }
    };
    let mut dec = match crate::platform::h264::Decoder::new_for_codec("h265") {
        Ok(decoder) => decoder,
        Err(error) => {
            eprintln!("HEVC decoder unavailable: {error}");
            return;
        }
    };
    let nv12 = vec![128u8; (w as usize) * (h as usize) * 3 / 2];
    let mut produced_packets = 0usize;
    let mut decoded_picture = false;
    let stop = AtomicBool::new(false);
    for i in 0..8 {
        for (keyframe, data) in enc
            .encode(&nv12, i * 333_333, 333_333, &stop)
            .unwrap_or_else(|error| panic!("encode HEVC frame {i}: {error}"))
        {
            produced_packets += 1;
            if keyframe {
                assert!(has_h265_irap(&data), "keyframes must contain an HEVC IRAP NAL");
                assert!(has_h265_parameters(&data), "keyframes must carry VPS, SPS and PPS");
            }
            decoded_picture |= !dec.decode(&data, i as u64 * 33_333).expect("decode packet").is_empty();
        }
    }
    assert!(produced_packets > 0, "encoder must emit H.265 access units");
    assert!(decoded_picture, "decoder must reconstruct an H.265 picture");
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn encodes_nv12_frames_and_decodes_back() {
    let (w, h) = target_dimensions(1920, 1080, 1280);
    assert_eq!((w, h), (1280, 720));

    let mut enc = new_pc_encoder("h264", w, h, 30, 4_000_000).expect("ScreenEncoder");
    let mut dec = crate::platform::h264::Decoder::new_for_codec("h264").expect("H264 Decoder");

    let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
    for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        px[0] = (i % 255) as u8;
        px[1] = ((i / 7) % 255) as u8;
        px[2] = ((i / 13) % 255) as u8;
        px[3] = 255;
    }
    let mut nv12 = Vec::new();
    bgra_to_nv12(&bgra, w as usize, h as usize, &mut nv12);

    let mut decoded_any = false;
    let mut produced_packets = 0usize;
    let stop = AtomicBool::new(false);
    for i in 0..8 {
        let packets = enc.encode(&nv12, i * 333_333, 333_333, &stop).expect("encode frame");
        for (_keyframe, data) in packets {
            produced_packets += 1;
            let pics = dec.decode(&data, (i as u64) * 33_333).expect("decode packet");
            if let Some(pic) = pics.first() {
                assert_eq!(pic.width, w);
                assert_eq!(pic.height, h);
                decoded_any = true;
            }
        }
    }
    assert!(produced_packets > 0, "encoder must emit H.264 access units");
    assert!(decoded_any, "decoder must reconstruct at least one frame from ScreenEncoder");
}

#[cfg(windows)]
#[test]
fn display_thumbnail_rejects_missing_or_moved_monitors() {
    platform::browser::use_physical_pixels();
    let missing = platform::displays::Display {
        monitor: Default::default(),
        rect: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
        primary: false,
    };
    assert!(display_thumbnail(missing).is_empty());
    for display in platform::displays::list() {
        let mut moved = display;
        moved.rect.left += 1;
        assert!(display_thumbnail(moved).is_empty());
    }
}

#[cfg(windows)]
#[test]
#[ignore = "needs an interactive Windows desktop"]
fn display_thumbnails_capture_connected_monitors() {
    platform::browser::use_physical_pixels();
    let displays = platform::displays::list();
    assert!(!displays.is_empty());
    for display in displays {
        let bytes = display_thumbnail(display);
        let bitmap = platform::image::decode(&bytes).expect("a PNG from the connected monitor");
        assert!((1..=144).contains(&bitmap.width));
        assert!((1..=96).contains(&bitmap.height));
        assert!(
            bitmap.width == bitmap.height
                || (bitmap.width < bitmap.height) == (display.width() < display.height())
        );
        eprintln!("{} × {} → {} × {}", display.width(), display.height(), bitmap.width, bitmap.height);
    }
}

/// With a Chromium browser showing a video on a page whose title has
/// `NECTARLINK_TEST_TAB` in it, in view: captures just the video, as
/// Play on phone does.
#[cfg(windows)]
#[test]
#[ignore = "needs a browser tab titled NECTARLINK_TEST_TAB"]
fn captures_a_browsers_video() {
    use crate::platform::browser::{Automation, window_for};
    let wanted = std::env::var("NECTARLINK_TEST_TAB").expect("NECTARLINK_TEST_TAB");
    // SAFETY: COM for this test's thread.
    let _ = unsafe {
        windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED)
    };
    crate::platform::browser::use_physical_pixels();
    let window = window_for("Chrome", &wanted).expect("the test tab's window");
    let rect = Automation::new().unwrap().video_rect(&window).expect("the video");
    let (sw, sh) = ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
    let (w, h) = target_dimensions(sw, sh, 1280);
    let mut bgra = Vec::new();
    assert_eq!(capture_screen(Some(rect), w, h, &mut bgra), Some((sw, sh)));
    let distinct: std::collections::HashSet<&[u8; 4]> = bgra.as_chunks::<4>().0.iter().collect();
    eprintln!("{rect:?} as {w}x{h}: {} colors", distinct.len());
    assert!(distinct.len() > 50, "a moving test pattern, not a blank");
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn keyframes_come_on_request_without_rebuilding_the_encoder() {
    let (w, h) = target_dimensions(1280, 720, 1280);
    #[cfg(windows)]
    let mut enc = new_pc_encoder("h264", w, h, 30, 2_000_000).expect("ScreenEncoder");
    #[cfg(target_os = "linux")]
    let mut enc = ScreenEncoder::OpenH264(OpenH264Encoder::new(w, h, 30, 2_000_000).expect("OpenH264"));
    let mut nv12 = Vec::new();
    bgra_to_nv12(&vec![128u8; (w as usize) * (h as usize) * 4], w as usize, h as usize, &mut nv12);
    let stop = AtomicBool::new(false);

    let mut next = 0i64;
    let mut encode_next = |enc: &mut ScreenEncoder| {
        next += 1;
        enc.encode(&nv12, next * 333_333, 333_333, &stop).expect("encode frame")
    };
    let keyframes = |packets: Vec<(bool, Vec<u8>)>| {
        packets.iter().filter(|(keyframe, data)| *keyframe && has_h264_idr(data)).count()
    };
    // The first frame out is a keyframe. A hardware encoder may send it
    // a frame or two later.
    let first = (0..10).map(|_| encode_next(&mut enc)).find(|packets| !packets.is_empty());
    assert_eq!(first.map(keyframes), Some(1), "the stream starts with a keyframe");
    // The next few (well inside the 2 s GOP) are not.
    let unprompted: usize = (0..5).map(|_| keyframes(encode_next(&mut enc))).sum();
    assert_eq!(unprompted, 0, "no keyframes mid-GOP unprompted");
    assert!(enc.request_keyframe(), "the H.264 encoder takes keyframe requests");
    let requested: usize = (0..4).map(|_| keyframes(encode_next(&mut enc))).sum();
    assert_eq!(requested, 1, "a requested keyframe arrives promptly");
    assert!(enc.set_bitrate(1_000_000), "the bitrate changes in place");
}

/// A D3D11 device on the first hardware adapter, its LUID, and a BGRA
/// texture of `size` filled with one colour. None without a GPU.
#[cfg(windows)]
fn gpu_source(size: (u32, u32)) -> Option<(ID3D11Device, u64, ID3D11Texture2D)> {
    use windows::Win32::Graphics::{
        Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
        Direct3D11::{
            D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA,
            D3D11_USAGE_DEFAULT, D3D11CreateDevice, ID3D11Multithread,
        },
        Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
    };

    let adapter = video_adapters().ok()?.into_iter().next()?;
    let mut device = None;
    // SAFETY: creates a hardware D3D11 device on the first non-software adapter.
    unsafe {
        D3D11CreateDevice(
            &adapter.adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
        .ok()?;
    }
    let device: ID3D11Device = device?;
    if let Ok(mt) = device.cast::<ID3D11Multithread>() {
        // SAFETY: valid D3D11 multithread interface.
        unsafe {
            let _ = mt.SetMultithreadProtected(true);
        }
    }
    let (w, h) = size;
    let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
    for px in bgra.as_chunks_mut::<4>().0.iter_mut() {
        *px = [200, 100, 50, 255];
    }
    let mut src_tex: Option<ID3D11Texture2D> = None;
    // SAFETY: creates a BGRA8 texture initialized from `bgra`.
    unsafe {
        device
            .CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    // As the capture textures are: NVIDIA's video processor
                    // takes nothing else.
                    BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                },
                Some(&D3D11_SUBRESOURCE_DATA {
                    pSysMem: bgra.as_ptr().cast(),
                    SysMemPitch: w * 4,
                    SysMemSlicePitch: bgra.len() as u32,
                }),
                Some(&mut src_tex),
            )
            .ok()?;
    }
    Some((device, adapter.luid, src_tex?))
}

#[cfg(windows)]
#[test]
fn gpu_bgra_to_nv12_and_surface_encoder_round_trip_when_available() {
    let (src_w, src_h) = (640u32, 360u32);
    let Some((device, luid, src_tex)) = gpu_source((src_w, src_h)) else {
        eprintln!("No hardware D3D11 device available");
        return;
    };
    let (dst_w, dst_h) = target_dimensions(src_w, src_h, 1280);
    let Ok(mut converter) = GpuFrameConverter::nv12(&device, (src_w, src_h), (dst_w, dst_h)) else {
        eprintln!("ID3D11VideoProcessor BGRA->NV12 unavailable");
        return;
    };
    let mut enc = match ScreenEncoder::new_gpu("h264", dst_w, dst_h, 30, 2_000_000, &device, luid) {
        Ok(enc) => enc,
        Err(error) => {
            eprintln!("D3D11-aware H.264 encoder unavailable: {error}");
            return;
        }
    };
    let stop = AtomicBool::new(false);
    let mut packets = Vec::new();
    for i in 0..8 {
        let frame = converter.convert_pooled(&src_tex, None).unwrap();
        packets.extend(
            encode_gpu_frame(&mut enc, frame, i * 333_333, 333_333, &stop).expect("encode GPU surface"),
        );
    }
    assert!(!packets.is_empty(), "D3D11-aware encoder must emit H.264 access units");
    assert!(packets[0].0 && has_h264_sps(&packets[0].1), "it starts with a keyframe and its SPS");
    // A frame's release is reported on a Media Foundation thread, so
    // one may still be busy at its turn when frames come this fast.
    let pooled = converter.pooled_frames();
    let min = crate::platform::screen_capture::MIN_POOLED_FRAMES;
    assert!((min..=min + 2).contains(&pooled), "{pooled} textures for an encoder that answers each frame");
}

/// An encoder that keeps reading frames while it takes the next ones:
/// a frame never goes into a texture it holds, the pool grows to 8,
/// and then frames are skipped rather than drawn over held ones.
#[cfg(windows)]
#[test]
fn gpu_frames_held_by_the_encoder_are_not_drawn_over() {
    use crate::platform::fake_encoder_mft::{FakeConfig, FakeEncoder};
    use crate::platform::screen_capture::MAX_POOLED_FRAMES;

    let (w, h) = (320u32, 240u32);
    let Some((device, _, src_tex)) = gpu_source((w, h)) else {
        eprintln!("No hardware D3D11 device available");
        return;
    };
    let Ok(mut converter) = GpuFrameConverter::nv12(&device, (w, h), (w, h)) else {
        eprintln!("ID3D11VideoProcessor BGRA->NV12 unavailable");
        return;
    };
    ensure_mf_started().unwrap();
    let stop = AtomicBool::new(false);

    // Holds the last 3: the pool grows past them and stays there.
    let (transform, log) = FakeEncoder::create(FakeConfig { hold: 3, ..FakeConfig::default() });
    let mut enc = ScreenEncoder::from_transform("h264", transform, w, h, 30, 2_000_000, None).unwrap();
    let mut held: std::collections::VecDeque<usize> = Default::default();
    for i in 0..20 {
        let frame = converter.convert_pooled(&src_tex, None).unwrap().expect("a free texture");
        let raw = frame.texture().as_raw() as usize;
        assert!(!held.contains(&raw), "frame {i} went into a texture the encoder holds");
        assert!(!encode_gpu_frame(&mut enc, Some(frame), i * 333_333, 333_333, &stop).unwrap().is_empty());
        held.push_back(raw);
        if held.len() > 3 {
            held.pop_front();
        }
    }
    assert_eq!(log.lock().unwrap().held, 3);
    let grown = converter.pooled_frames();
    assert!((4..=5).contains(&grown), "{grown} textures for 3 held");
    assert!(grown >= crate::platform::screen_capture::MIN_POOLED_FRAMES);
    drop(enc);

    // Holds more than there may be: frames are skipped, none drawn over.
    let (transform, _log) =
        FakeEncoder::create(FakeConfig { hold: MAX_POOLED_FRAMES + 4, ..FakeConfig::default() });
    let mut enc = ScreenEncoder::from_transform("h264", transform, w, h, 30, 2_000_000, None).unwrap();
    let mut skipped = 0;
    for i in 0..12 {
        let frame = converter.convert_pooled(&src_tex, None).unwrap();
        skipped += usize::from(frame.is_none());
        encode_gpu_frame(&mut enc, frame, i * 333_333, 333_333, &stop).unwrap();
    }
    assert_eq!(converter.pooled_frames(), MAX_POOLED_FRAMES);
    assert_eq!(skipped, 12 - MAX_POOLED_FRAMES);
    // Once the encoder lets go, they're free again (the release is
    // reported on a Media Foundation thread).
    drop(enc);
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut freed = converter.convert_pooled(&src_tex, None).unwrap();
    while freed.is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
        freed = converter.convert_pooled(&src_tex, None).unwrap();
    }
    assert!(freed.is_some());
}

/// An encoder that lets go of a frame's sample and buffer but keeps
/// reading its texture, which the pool can't see: frames still take
/// turns between a few textures, so the next one doesn't go into a
/// texture it reads. (One that keeps the buffer keeps the sample's
/// release back, so the pool sees that.)
#[cfg(windows)]
#[test]
fn frames_take_turns_for_an_encoder_that_lets_go_early() {
    use crate::platform::fake_encoder_mft::{FakeConfig, FakeEncoder};

    let (w, h) = (320u32, 240u32);
    let Some((device, _, src_tex)) = gpu_source((w, h)) else {
        eprintln!("No hardware D3D11 device available");
        return;
    };
    let Ok(mut converter) = GpuFrameConverter::nv12(&device, (w, h), (w, h)) else {
        eprintln!("ID3D11VideoProcessor BGRA->NV12 unavailable");
        return;
    };
    ensure_mf_started().unwrap();
    let stop = AtomicBool::new(false);
    let (transform, log) = FakeEncoder::create(FakeConfig { keep_textures: 3, ..FakeConfig::default() });
    let mut enc = ScreenEncoder::from_transform("h264", transform, w, h, 30, 2_000_000, None).unwrap();
    for i in 0..12 {
        let tick = Instant::now();
        let frame = converter.convert_pooled(&src_tex, None).unwrap().expect("a free texture");
        encode_gpu_frame(&mut enc, Some(frame), i * 333_333, 333_333, &stop).unwrap();
        // A frame's time: its sample's release has been reported by the next.
        if let Some(rest) = Duration::from_millis(33).checked_sub(tick.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    let textures = log.lock().unwrap().input_textures.clone();
    assert!(textures.len() >= 8, "{} frames went in", textures.len());
    for window in textures.windows(4) {
        let mut distinct = window.to_vec();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 4, "a frame went into a texture read 3 frames ago: {textures:x?}");
    }
}

/// The encoder letting go of a tracked sample frees its texture.
#[cfg(windows)]
#[test]
fn a_tracked_sample_frees_its_frame_when_released() {
    ensure_mf_started().unwrap();
    let busy = Arc::new(AtomicBool::new(true));
    // SAFETY: plain Media Foundation sample calls.
    unsafe {
        let tracked = MFCreateTrackedSample().unwrap();
        let sample: IMFSample = tracked.cast().unwrap();
        sample.AddBuffer(&MFCreateMemoryBuffer(16).unwrap()).unwrap();
        let released: IMFAsyncCallback = FrameReleased { busy: Arc::clone(&busy) }.into();
        tracked.SetAllocator(&released, None).unwrap();
        let held_by_encoder = sample.clone();
        drop(sample);
        drop(tracked);
        std::thread::sleep(Duration::from_millis(20));
        assert!(busy.load(Ordering::Acquire), "still held");
        drop(held_by_encoder);
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while busy.load(Ordering::Acquire) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!busy.load(Ordering::Acquire), "free once nothing holds it");
}

#[cfg(target_os = "linux")]
#[test]
fn camera_capture_gate_serializes_restarts_and_skips_superseded_workers() {
    let gate = Arc::new(Mutex::new(()));
    let active = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let max_active = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let first_entered = Arc::new(std::sync::Barrier::new(2));
    let release_first = Arc::new(std::sync::Barrier::new(2));
    let waiters_ready = Arc::new(std::sync::Barrier::new(3));

    let stop1 = Arc::new(AtomicBool::new(false));
    let g1 = Arc::clone(&gate);
    let a1 = Arc::clone(&active);
    let m1 = Arc::clone(&max_active);
    let fe = Arc::clone(&first_entered);
    let rf = Arc::clone(&release_first);
    let s1 = Arc::clone(&stop1);
    let first = std::thread::spawn(move || {
        run_serialized_capture(&g1, &s1, || {
            let cur = a1.fetch_add(1, Ordering::SeqCst) + 1;
            m1.fetch_max(cur, Ordering::SeqCst);
            fe.wait();
            rf.wait();
            a1.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap()
    });

    // Wait until the first worker owns the gate, then start a waiter whose
    // stop flips while blocked on the gate and a live replacement worker.
    first_entered.wait();
    let stop_superseded = Arc::new(AtomicBool::new(false));
    let g_sup = Arc::clone(&gate);
    let s_sup = Arc::clone(&stop_superseded);
    let wr_sup = Arc::clone(&waiters_ready);
    let superseded_ran = Arc::new(AtomicBool::new(false));
    let sr = Arc::clone(&superseded_ran);
    let superseded = std::thread::spawn(move || {
        wr_sup.wait();
        run_serialized_capture(&g_sup, &s_sup, || {
            sr.store(true, Ordering::SeqCst);
            Ok(())
        })
        .unwrap()
    });

    let stop2 = Arc::new(AtomicBool::new(false));
    let g2 = Arc::clone(&gate);
    let a2 = Arc::clone(&active);
    let m2 = Arc::clone(&max_active);
    let wr2 = Arc::clone(&waiters_ready);
    let s2 = Arc::clone(&stop2);
    let second = std::thread::spawn(move || {
        wr2.wait();
        run_serialized_capture(&g2, &s2, || {
            let cur = a2.fetch_add(1, Ordering::SeqCst) + 1;
            m2.fetch_max(cur, Ordering::SeqCst);
            a2.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap()
    });

    waiters_ready.wait();
    std::thread::sleep(Duration::from_millis(20));
    stop_superseded.store(true, Ordering::Release);
    release_first.wait();

    assert_eq!(first.join().unwrap(), Some(()));
    assert_eq!(superseded.join().unwrap(), None);
    assert_eq!(second.join().unwrap(), Some(()));
    assert!(!superseded_ran.load(Ordering::SeqCst));
    assert_eq!(max_active.load(Ordering::SeqCst), 1);
}

#[test]
fn says_why_a_phones_input_is_not_applied() {
    let viewer = DeviceId([1; 32]);
    let other = DeviceId([2; 32]);
    let session = |change: fn(&mut ActiveSession)| {
        let mut active = ActiveSession {
            peer: viewer,
            stop: Arc::default(),
            force_keyframe: Arc::default(),
            watching: false,
            window: None,
            camera: false,
            monitor: false,
            run: None,
            video_ready: true,
            #[cfg(windows)]
            area: None,
            #[cfg(target_os = "linux")]
            input_portal: None,
            #[cfg(target_os = "linux")]
            output_pointer: None,
            #[cfg(target_os = "linux")]
            wayland: None,
        };
        change(&mut active);
        active
    };
    // The whole screen, its video under way: input goes to it (#1631).
    assert_eq!(input_refusal(Some(&session(|_| {})), &viewer), None);
    assert_eq!(input_refusal(None, &viewer), Some("no_share"));
    assert_eq!(input_refusal(Some(&session(|_| {})), &other), Some("other_viewer"));
    assert_eq!(input_refusal(Some(&session(|s| s.watching = true)), &viewer), Some("watching"));
    assert_eq!(input_refusal(Some(&session(|s| s.window = Some("w".into()))), &viewer), Some("window"));
    assert_eq!(input_refusal(Some(&session(|s| s.camera = true)), &viewer), Some("camera"));
    assert_eq!(input_refusal(Some(&session(|s| s.video_ready = false)), &viewer), Some("video_not_ready"));
    #[cfg(target_os = "linux")]
    {
        let shared = |s: &mut ActiveSession| s.wayland = Some(WaylandSelection::default());
        assert_eq!(input_refusal(Some(&session(shared)), &viewer), None);
        // One window, or a viewer's monitor, from the portal: taps, keys and the pen.
        let window = |s: &mut ActiveSession| {
            s.wayland = Some(WaylandSelection { view_only: true, ..WaylandSelection::default() });
        };
        assert_eq!(input_refusal(Some(&session(window)), &viewer), Some("view_only"));
    }
}

/// The laptop asks again every few seconds, and the phone turns meanwhile.
#[test]
fn a_monitor_has_its_turn_only_after_the_other_one_left() {
    let (laptop, phone) = (DeviceId([1; 32]), DeviceId([2; 32]));
    let start = Instant::now();
    let at = |secs| start + Duration::from_secs(secs);
    let mut viewers = Viewers { last: None, waiting: Vec::new() };
    assert!(!viewers.is_anothers(&laptop, at(0)));
    assert!(!viewers.has_it(laptop, at(0)));
    assert!(!viewers.is_anothers(&laptop, at(1)), "it's its own");
    viewers.waiting.push(laptop);
    assert!(!viewers.has_it(phone, at(100)));
    // Gone for a moment, and back.
    assert!(viewers.is_anothers(&laptop, at(110)));
    viewers.has_it(phone, at(111));
    assert!(viewers.is_anothers(&laptop, at(125)));
    assert!(!viewers.is_anothers(&laptop, at(111 + 15)));
    assert!(viewers.has_it(laptop, at(130)), "it had waited");
    assert!(viewers.waiting.is_empty());
    assert!(viewers.is_anothers(&phone, at(131)));
}
