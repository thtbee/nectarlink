// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn outputs_the_phone_cant_play_as_they_are_are_captured_as_48k_stereo() {
    assert!(converts_to_48k_stereo(192_000, 2));
    assert!(converts_to_48k_stereo(176_400, 2));
    assert!(!converts_to_48k_stereo(96_000, 2));
    assert!(!converts_to_48k_stereo(48_000, 1));
    // The voices of 5.1 and 7.1 are in the centre channel.
    assert!(converts_to_48k_stereo(48_000, 6));
    assert!(converts_to_48k_stereo(48_000, 8));
}

#[test]
fn a_phone_that_watched_leaves_phone_as_speaker_as_it_was() {
    let [a, b] = [1, 2].map(|n| nectarlink_core::DeviceId([n; 32]));
    // Turned on while a phone watches: still on afterwards.
    let mut wanted = Wanted::new();
    wanted.viewer = Some(a);
    wanted.set_speaker_phone(None);
    wanted.speaker = true;
    assert_eq!(wanted.phone(), Some(a));
    wanted.viewer = None;
    assert!(wanted.any());
    assert_eq!(wanted.phone(), None, "the first online phone, as the PC asked");
    // Turned off while a phone watches: off afterwards.
    wanted.viewer = Some(a);
    wanted.speaker = false;
    assert!(wanted.any());
    wanted.viewer = None;
    assert!(!wanted.any());
    // The latest ask gets the sound.
    wanted.viewer = Some(a);
    wanted.set_speaker_phone(Some(b));
    assert_eq!(wanted.phone(), Some(b));
}

#[test]
fn a_phone_on_bluetooth_gets_no_sound() {
    use nectarlink_core::{ConnectionPath, LinkState};
    let on = |path| LinkState::Online { path, rtt_ms: 5 };
    for path in [ConnectionPath::Lan, ConnectionPath::Usb, ConnectionPath::UsbNetwork, ConnectionPath::Relay]
    {
        assert!(carries_sound(&on(path)), "{path:?}");
    }
    assert!(!carries_sound(&on(ConnectionPath::Bluetooth)));
    assert!(!carries_sound(&LinkState::Connecting));
    assert!(!carries_sound(&LinkState::Offline { last_seen: None }));
}

#[test]
fn the_sound_goes_as_it_is_unless_boosted() {
    let mut enhancer = SpeakerEnhancer::new(48_000);
    let samples = [0.0f32, 0.5, -0.5, 1.0, 1.5, f32::NAN];
    let decode = |bytes: Vec<u8>| -> Vec<i16> {
        bytes.as_chunks::<2>().0.iter().map(|&c| i16::from_le_bytes(c)).collect()
    };
    assert_eq!(decode(enhancer.encode_f32(false, &samples, 2)), [0, 16384, -16384, 32767, 32767, 32767]);
    assert_ne!(decode(enhancer.encode_f32(true, &samples, 2)), [0, 16384, -16384, 32767, 32767, 32767]);
}

/// Plays a tone too quiet to hear and checks what each capture picks up:
/// everything sees it, the one for Phone as speaker doesn't. Needs a sound
/// device, so it runs by hand: `cargo test -- --ignored own_sound`.
#[cfg(windows)]
#[test]
#[ignore = "plays sound and needs a sound device"]
fn phone_as_speaker_leaves_out_nectarlinks_own_sound() {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    // SAFETY: COM for this test thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };

    // The peak of what a capture has picked up since the last look.
    let drain = |capture: &IAudioCaptureClient, bits: u16| -> f32 {
        let mut loudest = 0f32;
        // SAFETY: draining the capture as the worker does.
        unsafe {
            while capture.GetNextPacketSize().unwrap_or(0) > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                if capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None).is_err() {
                    break;
                }
                if !data.is_null() && flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) == 0 {
                    let n = frames as usize * 2;
                    let peak = if bits == 32 {
                        std::slice::from_raw_parts(data.cast::<f32>(), n)
                            .iter()
                            .fold(0f32, |m, s| m.max(s.abs()))
                    } else {
                        std::slice::from_raw_parts(data.cast::<i16>(), n)
                            .iter()
                            .fold(0f32, |m, s| m.max(f32::from(s.unsigned_abs()) / 32_768.0))
                    };
                    loudest = loudest.max(peak);
                }
                let _ = capture.ReleaseBuffer(frames);
            }
        }
        loudest
    };

    let stream = open_capture(true).expect("a capture");
    assert!(stream.is_process_loopback, "the capture without NectarLink's own sound opened");
    // SAFETY: the whole output, as before this change.
    let (all, all_capture, all_bits) = unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).unwrap();
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).unwrap();
        let mix = client.GetMixFormat().unwrap();
        let bits = (*mix).wBitsPerSample;
        client
            .Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 100_000, 0, mix, None)
            .unwrap();
        let capture: IAudioCaptureClient = client.GetService().unwrap();
        client.Start().unwrap();
        (client, capture, bits)
    };

    let player = crate::platform::audio_out::Player::start(48_000, 2).expect("a sound device");
    // About -50 dB, in 100 ms pieces as the mirror plays them.
    let piece: Vec<u8> = (0..4_800)
        .flat_map(|i| {
            let s = ((i as f32 * 400.0 * std::f32::consts::TAU / 48_000.0).sin() * 100.0) as i16;
            [s.to_le_bytes(), s.to_le_bytes()].concat()
        })
        .collect();
    let (mut without_us, mut everything) = (0f32, 0f32);
    for _ in 0..20 {
        player.push(piece.clone());
        std::thread::sleep(Duration::from_millis(100));
        without_us = without_us.max(drain(&stream.capture, stream.bits_per_sample));
        everything = everything.max(drain(&all_capture, all_bits));
    }
    drop(player);
    // SAFETY: done with them.
    unsafe {
        let _ = stream.client.Stop();
        let _ = all.Stop();
    }
    eprintln!("whole output {everything}, without NectarLink {without_us}");
    assert!(everything > 0.001, "the whole output didn't pick the tone up: {everything}");
    assert!(without_us < everything / 10.0, "own sound got through: {without_us} vs {everything}");
}

#[test]
fn f32_stereo_to_i16le_clamps_and_encodes_little_endian() {
    let samples = [0.0_f32, 1.0, -1.0, 2.5, -3.0, f32::NAN];
    let bytes = f32_stereo_to_i16le(&samples);
    assert_eq!(bytes.len(), samples.len() * 2);
    let decoded: Vec<i16> = bytes.as_chunks::<2>().0.iter().map(|&c| i16::from_le_bytes(c)).collect();
    assert_eq!(decoded, vec![0, 32767, -32767, 32767, -32767, 0]);
}

#[test]
fn format_monitor_source_name_appends_monitor_suffix_or_uses_default() {
    assert_eq!(
        format_monitor_source_name(Some("alsa_output.pci-0000_00_1f.3.analog-stereo\n")),
        "alsa_output.pci-0000_00_1f.3.analog-stereo.monitor"
    );
    assert_eq!(format_monitor_source_name(Some("alsa_output.pci.monitor")), "alsa_output.pci.monitor");
    assert_eq!(format_monitor_source_name(Some("  ")), "@DEFAULT_MONITOR@");
    assert_eq!(format_monitor_source_name(None), "@DEFAULT_MONITOR@");

    let default_pw = pw_record_loopback_args("@DEFAULT_MONITOR@");
    assert!(default_pw.windows(2).any(|w| w == ["-P", "stream.capture.sink=true"]));
    assert!(!default_pw.iter().any(|a| a == "--target"));
    assert_eq!(default_pw.last().map(String::as_str), Some("-"));

    let targeted_pw = pw_record_loopback_args("alsa_output.pci-0000_00_1f.3.analog-stereo.monitor");
    assert!(targeted_pw.windows(2).any(|w| w == ["-P", "stream.capture.sink=true"]));
    assert!(targeted_pw.windows(2).any(|w| w == ["--target", "alsa_output.pci-0000_00_1f.3.analog-stereo"]));
    assert_eq!(targeted_pw.last().map(String::as_str), Some("-"));
}

#[test]
fn speaker_enhancer_encodes_stereo_f32_and_i16_without_clipping() {
    let mut enhancer = SpeakerEnhancer::new(48_000);
    let floats = [0.25_f32, -0.25, 0.95, -0.95, f32::NAN, 0.5];
    let encoded = enhancer.encode_stereo_f32(&floats, 2);
    assert_eq!(encoded.len(), 3 * 4);
    assert!(encoded.iter().any(|&b| b != 0));

    let i16s = [8000i16, -8000, 16000, -16000];
    let encoded_i16 = enhancer.encode_stereo_i16(&i16s, 2);
    assert_eq!(encoded_i16.len(), 2 * 4);
    assert!(encoded_i16.iter().any(|&b| b != 0));
}

#[test]
fn worker_running_guard_clears_latch_on_normal_return_and_unwind() {
    static TEST_LATCH: AtomicBool = AtomicBool::new(false);
    TEST_LATCH.store(true, Ordering::SeqCst);
    {
        let _guard = WorkerRunningGuard(&TEST_LATCH);
        assert!(TEST_LATCH.load(Ordering::SeqCst));
    }
    assert!(!TEST_LATCH.load(Ordering::SeqCst));

    TEST_LATCH.store(true, Ordering::SeqCst);
    let unwound = std::panic::catch_unwind(|| {
        let _guard = WorkerRunningGuard(&TEST_LATCH);
        panic!("simulated worker panic");
    });
    assert!(unwound.is_err());
    assert!(!TEST_LATCH.load(Ordering::SeqCst));
}
