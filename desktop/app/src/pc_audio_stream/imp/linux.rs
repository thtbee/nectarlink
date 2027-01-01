// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use crate::platform::phone_output::{NAME, OwnOutput, Way, default_sink, way};

/// Gives this PC's speakers back when dropped (#1909).
struct Unmute;

impl Drop for Unmute {
    fn drop(&mut self) {
        crate::pc_mute::release();
    }
}

pub(super) fn run_loopback_worker() {
    // However the sound stops going to a phone, a panic included.
    let _unmute = Unmute;
    let mut pick = super::RecorderPick::default();
    // The output someone chose over NectarLink's own, which stays on.
    let mut chosen = None;
    while is_enabled() {
        let run = capture_and_stream_once(super::RECORDERS[pick.current], &mut chosen);
        if run != super::Run::Done {
            // No phone plays it now: this PC's speakers do.
            crate::pc_mute::release();
        }
        if run == super::Run::NoPhone {
            chosen = None;
        }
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
            "Phone as speaker turned off. Install pulseaudio-utils or pipewire-bin, then turn it on again."
        ),
        super::GiveUp::NoSound => tr!(
            "PcAudio",
            "Phone as speaker turned off. Check that PipeWire or PulseAudio is running, then turn it on again."
        ),
    });
}

/// Whether the recorder gives something within `wait`, or has ended. Reading
/// without asking would wait for as long as a sound server that hangs, with
/// this PC muted.
#[cfg(target_os = "linux")]
fn has_more(stdout: &std::process::ChildStdout, wait: Duration) -> bool {
    use std::os::fd::AsRawFd;
    let mut pipe = libc::pollfd { fd: stdout.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid `pollfd`, whose descriptor `stdout` keeps open.
    unsafe { libc::poll(&mut pipe, 1, wait.as_millis() as libc::c_int) > 0 }
}

/// Whether the sound belongs on NectarLink's own output now: the setting says
/// so, and nothing of a phone's has to be heard here.
#[cfg(target_os = "linux")]
fn own_output_wanted() -> bool {
    crate::pc_mute::wanted() && !crate::pc_mute::heard_here() && !crate::speakers::ringing()
}

/// One run of `recorder` on this PC's sound, sent to the phone until it
/// ends, the phone changes or Phone as speaker goes off.
#[cfg(target_os = "linux")]
fn capture_and_stream_once(recorder: &str, chosen: &mut Option<String>) -> super::Run {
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
    let mut sink = default_sink();
    let mute_wanted = crate::pc_mute::wanted();
    let way = if mute_wanted { way(sink.as_deref()) } else { Way::Leave };
    if way != Way::Mute {
        crate::pc_mute::release();
    }
    if sink != *chosen {
        *chosen = None;
    }
    let quiet = own_output_wanted();
    // Put back when this run ends, whichever way.
    let own = match sink.as_deref() {
        Some(speakers) if way == Way::OwnOutput && quiet && chosen.is_none() => OwnOutput::take(speakers),
        _ => None,
    };
    if own.is_some() {
        sink = Some(NAME.to_owned());
    }
    let monitor = format_monitor_source_name(sink.as_deref());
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
    let mut heard = false;
    let mut checked = std::time::Instant::now();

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
            let now = default_sink();
            if format_monitor_source_name(now.as_deref()) != monitor {
                // Headphones that were plugged in get the same treatment as
                // the speakers; an output someone chose is theirs.
                if let (Some(own), Some(now)) = (&own, now)
                    && own.was_chosen(&now)
                {
                    tracing::info!("another output was chosen while a phone plays the sound; it stays on");
                    *chosen = Some(now);
                }
                run = Run::Done;
                break;
            }
        }
        // Mute this PC changed, or a phone's sound has to be heard here.
        if crate::pc_mute::wanted() != mute_wanted
            || (way == Way::OwnOutput && chosen.is_none() && own_output_wanted() != quiet)
        {
            run = Run::Done;
            break;
        }
        let muting = way == Way::Mute && run == Run::Done;
        if checked.elapsed() >= Duration::from_secs(1) {
            checked = std::time::Instant::now();
            // The phone went away: silence wouldn't tell, as none is sent.
            if !online(&peer) {
                run = Run::Done;
                break;
            }
            if muting {
                // Tries again what failed, with an output that wasn't ready.
                crate::pc_mute::hold();
            }
        }
        if muting && crate::pc_mute::heard_here() != heard {
            heard = !heard;
            crate::speakers::set_audible(heard);
        }
        if !has_more(&stdout, Duration::from_millis(200)) {
            continue;
        }
        if stdout.read_exact(&mut raw_buf).is_err() {
            break;
        }
        if run == Run::Failed {
            run = Run::Done;
            // Only now that the phone gets the sound.
            if way == Way::Mute {
                heard = crate::pc_mute::heard_here();
                crate::speakers::set_audible(heard);
                crate::pc_mute::hold();
            }
        }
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
    drop(own);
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
