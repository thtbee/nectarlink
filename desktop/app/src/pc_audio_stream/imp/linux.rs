// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

fn resolve_default_monitor_source() -> String {
    // With a limit: a sound server that hangs would hold the capture up.
    let default_sink =
        crate::platform::run_cmd_timeout("pactl", &["get-default-sink"], Duration::from_secs(1))
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    format_monitor_source_name(default_sink.as_deref())
}

pub(super) fn run_loopback_worker() {
    let mut pick = super::RecorderPick::default();
    while is_enabled() {
        let run = capture_and_stream_once(super::RECORDERS[pick.current]);
        let give_up = pick.ran(run);
        if let Some(why) = give_up {
            if is_enabled() {
                give_up_speaker(why);
            }
            break;
        }
        // A recorder that ends by itself may end again at once: never
        // start one after another without a pause. One that didn't work
        // hands over to the next at once, and a round of them that didn't
        // waits a few seconds before the next round.
        let pause = match run {
            super::Run::NoPhone => 0,
            super::Run::Done => 2,
            super::Run::Missing | super::Run::Failed if pick.current != 0 => 0,
            super::Run::Missing | super::Run::Failed => 30,
        };
        for _ in 0..pause {
            if !is_enabled() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// No recorder gave this PC's sound: Phone as speaker goes off where
/// the phone and the PC show it, and the PC says why (#1263).
#[cfg(target_os = "linux")]
fn give_up_speaker(why: super::GiveUp) {
    use crate::i18n::tr;
    tracing::warn!(?why, "no recorder gave this PC's sound; Phone as speaker is off");
    crate::deck::play_on_phone(None);
    crate::bridge::app::show_message(match why {
        super::GiveUp::NotInstalled => tr!(
            "PcAudio",
            "Phone as speaker turned off: it needs parec or pw-record to record this PC's sound. \
                 Install pulseaudio-utils or pipewire-bin, then turn it on again."
        ),
        super::GiveUp::NoSound => tr!(
            "PcAudio",
            "Phone as speaker turned off: this PC's sound couldn't be recorded. Check that PipeWire \
                 or PulseAudio is running, then turn it on again."
        ),
    });
}

/// One run of `recorder` on this PC's sound, sent to the phone until it
/// ends, the phone changes or Phone as speaker goes off.
#[cfg(target_os = "linux")]
fn capture_and_stream_once(recorder: &str) -> super::Run {
    use super::Run;
    use std::io::Read;
    use std::process::{Command, Stdio};

    let Some(node) = core_host::node() else {
        std::thread::sleep(Duration::from_millis(500));
        return Run::NoPhone;
    };
    let peers = online_peers(&node);
    let wanted = target();
    let Some(peer) = super::pick_target(wanted, &peers) else {
        std::thread::sleep(Duration::from_millis(500));
        return Run::NoPhone;
    };
    let mut target_watch = TargetWatch::new(wanted);

    // Read first: a change while the recorder starts is seen below.
    let mut changes = crate::speakers::changes();
    let monitor = resolve_default_monitor_source();
    let rate: u32 = 48_000;
    let channels: usize = 2;

    let spawned = if recorder == "parec" {
        Command::new("parec")
            .args([
                "--raw",
                "--format=float32le",
                "--rate=48000",
                "--channels=2",
                "--latency-msec=10",
                &format!("--device={monitor}"),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
    } else {
        Command::new(recorder)
            .args(pw_record_loopback_args(&monitor))
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
    };
    let mut child = match spawned {
        Ok(child) => child,
        Err(e) => {
            tracing::debug!(recorder, error = %e, "can't start a recorder for this PC's sound");
            return Run::Missing;
        }
    };

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Run::Failed;
    };

    let mut enhancer = SpeakerEnhancer::new(rate);
    let (tx, sent) = send_to(&node, peer);

    // 480 stereo f32 frames = 10 ms = 3840 bytes.
    let frames_per_read = 480usize;
    let mut raw_buf = vec![0u8; frames_per_read * channels * 4];
    let mut floats = vec![0.0_f32; frames_per_read * channels];
    let mut silence_tail_packets: u32 = 0;
    // Until the recorder gives its first sound, its ending counts against it.
    let mut run = Run::Failed;

    while is_enabled() {
        if target_watch.should_switch(&node) {
            run = Run::Done;
            break;
        }
        // One output is recorded: when the sound plays on another one now,
        // record that.
        let now = crate::speakers::changes();
        if now != changes {
            changes = now;
            if resolve_default_monitor_source() != monitor {
                run = Run::Done;
                break;
            }
        }
        if stdout.read_exact(&mut raw_buf).is_err() {
            break;
        }
        run = Run::Done;
        for (dst, &chunk) in floats.iter_mut().zip(raw_buf.as_chunks::<4>().0) {
            *dst = f32::from_le_bytes(chunk);
        }
        let has_signal = floats.iter().any(|&s| s.is_finite() && s.abs() > 1e-5);
        let pcm_bytes = if has_signal {
            silence_tail_packets = 50;
            enhancer.encode_stereo_f32(&floats, channels)
        } else if silence_tail_packets > 0 {
            silence_tail_packets -= 1;
            vec![0u8; frames_per_read * 4]
        } else {
            Vec::new()
        };

        if !pcm_bytes.is_empty()
            && matches!(
                tx.try_send((rate, 2, pcm_bytes)),
                Err(tokio::sync::mpsc::error::TrySendError::Closed(_))
            )
        {
            break;
        }
    }

    let _ = child.kill();
    let _ = child.wait();
    if matches!(sent.why(), Some(nectarlink_core::Error::Denied)) {
        refused(peer);
    }
    if run == Run::Failed && is_enabled() {
        tracing::debug!(recorder, "the recorder for this PC's sound ended before giving any");
        run
    } else {
        Run::Done
    }
}
