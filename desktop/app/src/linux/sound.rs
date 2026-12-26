// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Find-My-PC audible alarm on Linux: loops the sound picked in Settings, or
//! a synthesized two-tone 880 Hz / 1320 Hz RIFF/WAVE alarm, via `paplay`,
//! `pw-play`, `aplay`, or `canberra-gtk-play` until stopped or 60 seconds
//! elapse. A player that fails (no sound server for it, say) makes way for the
//! next one, and a picked sound that no player can play for the alarm.

#![allow(unsafe_code)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

static RINGING: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The player sounding now, with its ring's generation, so a ring's worker
/// only ever waits on or kills its own player, never a newer ring's.
static ACTIVE_CHILD: Mutex<Option<(u64, Child)>> = Mutex::new(None);

type Slot = Mutex<Option<(u64, Child)>>;

const MAX_RING_DURATION: Duration = Duration::from_secs(60);
const RING_PAUSE: Duration = Duration::from_millis(250);

/// Synthesizes a 16-bit mono PCM RIFF/WAVE file alternating between 880 Hz and
/// 1320 Hz every 250 ms for `duration_ms` at `sample_rate`.
pub fn generate_alarm_wav(duration_ms: u32, sample_rate: u32) -> Vec<u8> {
    let sr = sample_rate.max(8_000);
    let total_samples = ((u64::from(duration_ms) * u64::from(sr)) / 1000) as u32;
    let data_bytes = total_samples.saturating_mul(2);
    let riff_size = 36u32.saturating_add(data_bytes);

    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // Mono
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    let segment_samples = (sr / 4).max(1);
    let fade_samples = (sr / 200).max(1); // 5 ms envelope
    let mut phase = 0.0_f32;

    for idx in 0..total_samples {
        let seg = idx / segment_samples;
        let pos_in_seg = idx % segment_samples;
        let freq = if seg.is_multiple_of(2) { 880.0_f32 } else { 1320.0_f32 };
        let env = if pos_in_seg < fade_samples {
            (pos_in_seg as f32) / (fade_samples as f32)
        } else if segment_samples - pos_in_seg <= fade_samples {
            ((segment_samples - pos_in_seg) as f32) / (fade_samples as f32)
        } else {
            1.0
        };

        let sample_f = (phase * 2.0 * std::f32::consts::PI).sin() * 0.65 * env;
        phase = (phase + freq / (sr as f32)).fract();
        let sample_i16 = (sample_f.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&sample_i16.to_le_bytes());
    }

    out
}

/// The programs that can play `sound`, in the order to try them. `alarm` is
/// for the default alarm, which the desktop's own ring can stand in for.
fn players(sound: &Path, alarm: bool) -> Vec<(&'static str, Vec<OsString>)> {
    let file = sound.as_os_str().to_owned();
    let mut ways = vec![("paplay", vec![file.clone()]), ("pw-play", vec![file.clone()])];
    // aplay plays any file it can't read as raw samples, so a compressed
    // sound would come out as noise.
    if is_wav(sound) {
        ways.push(("aplay", vec!["-q".into(), file]));
    }
    if alarm {
        ways.push(("canberra-gtk-play", vec!["-i".into(), "phone-incoming-call".into()]));
    }
    ways
}

fn start_player((program, args): &(&'static str, Vec<OsString>)) -> Option<Child> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

fn is_wav(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
}

/// Kills the player sounding now, whichever ring it belongs to (a stop).
fn kill_active_child() {
    if let Ok(mut guard) = ACTIVE_CHILD.lock()
        && let Some((_, mut child)) = guard.take()
    {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Stores ring `my_gen`'s player if that ring is still the current one, and
/// kills it if not. False when it was killed.
fn store_child(
    slot: &Slot,
    generation: &AtomicU64,
    ringing: &AtomicBool,
    my_gen: u64,
    mut child: Child,
) -> bool {
    let Ok(mut guard) = slot.lock() else {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    };
    // Checked under the lock: a newer ring's player can only be stored after
    // the generation moved on, so this never replaces one.
    if ringing.load(Ordering::SeqCst) && generation.load(Ordering::SeqCst) == my_gen {
        if let Some((_, mut stale)) = guard.replace((my_gen, child)) {
            let _ = stale.kill();
            let _ = stale.wait();
        }
        true
    } else {
        let _ = child.kill();
        let _ = child.wait();
        false
    }
}

/// Kills ring `my_gen`'s player, if it's still the one stored.
fn kill_own_child(slot: &Slot, my_gen: u64) {
    if let Ok(mut guard) = slot.lock()
        && guard.as_ref().is_some_and(|(g, _)| *g == my_gen)
        && let Some((_, mut child)) = guard.take()
    {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Whether ring `my_gen`'s player is done, and if it failed. A player that
/// was stopped or replaced counts as done, not failed.
fn poll_own_child(slot: &Slot, my_gen: u64) -> Option<bool> {
    let Ok(mut guard) = slot.lock() else { return Some(false) };
    let Some((g, child)) = guard.as_mut() else { return Some(false) };
    if *g != my_gen {
        return Some(false);
    }
    let failed = match child.try_wait() {
        Ok(None) => return None,
        Ok(Some(status)) => !status.success(),
        Err(_) => false,
    };
    *guard = None;
    Some(failed)
}

fn alarm_wav_path() -> Option<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let euid = unsafe { libc::geteuid() };
    let dir = if let Some(base) = dirs::runtime_dir().or_else(dirs::cache_dir).filter(|p| p.is_absolute()) {
        base.join("nectarlink")
    } else {
        std::env::temp_dir().join(format!("nectarlink-{euid}"))
    };
    let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir);
    let meta = std::fs::symlink_metadata(&dir).ok()?;
    if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != euid {
        return None;
    }
    Some(dir.join("find-pc-alarm.wav"))
}

pub fn start_ringing() {
    ring_for(MAX_RING_DURATION);
}

/// Writes the synthesized alarm where the players can read it.
fn write_default_alarm(wav_path: &Path) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let wav_bytes = generate_alarm_wav(1000, 48_000);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(wav_path)
    {
        let _ = file.write_all(&wav_bytes);
    }
}

/// Rings with the picked sound (or the alarm) for at most `duration`. A
/// ring already sounding is replaced, so a new one starts its own timer.
pub fn ring_for(duration: Duration) {
    stop_ringing();
    RINGING.store(true, Ordering::SeqCst);
    let my_gen = GENERATION.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
    let _ = thread::Builder::new().name("nectarlink-alarm".into()).spawn(move || {
        let Some(wav_path) = alarm_wav_path() else {
            if GENERATION.load(Ordering::SeqCst) == my_gen {
                RINGING.store(false, Ordering::SeqCst);
            }
            return;
        };
        let mut custom = crate::ring_sound::current();
        if custom.is_none() {
            write_default_alarm(&wav_path);
        }

        let started = Instant::now();
        // The player in use: the first one that hasn't failed.
        let mut way = 0;
        while RINGING.load(Ordering::SeqCst)
            && GENERATION.load(Ordering::SeqCst) == my_gen
            && started.elapsed() < duration
        {
            let sound = custom.clone().unwrap_or_else(|| wav_path.clone());
            let ways = players(&sound, custom.is_none());
            let mut failed = false;
            if let Some(child) = ways.get(way).and_then(start_player) {
                if !store_child(&ACTIVE_CHILD, &GENERATION, &RINGING, my_gen, child) {
                    break;
                }
                loop {
                    if !RINGING.load(Ordering::SeqCst)
                        || GENERATION.load(Ordering::SeqCst) != my_gen
                        || started.elapsed() >= duration
                    {
                        kill_own_child(&ACTIVE_CHILD, my_gen);
                        break;
                    }
                    if let Some(player_failed) = poll_own_child(&ACTIVE_CHILD, my_gen) {
                        failed = player_failed;
                        break;
                    }
                    thread::sleep(Duration::from_millis(40));
                }
            } else {
                failed = true;
            }
            if failed {
                way += 1;
                if way < ways.len() {
                    continue;
                }
                way = 0;
                if custom.take().is_some() {
                    tracing::warn!("the ring sound won't play; ringing with the default");
                    write_default_alarm(&wav_path);
                    continue;
                }
            }

            let step = Duration::from_millis(50);
            let mut waited = Duration::ZERO;
            while waited < RING_PAUSE
                && RINGING.load(Ordering::SeqCst)
                && GENERATION.load(Ordering::SeqCst) == my_gen
            {
                thread::sleep(step);
                waited += step;
            }
        }
        if GENERATION.load(Ordering::SeqCst) == my_gen {
            kill_own_child(&ACTIVE_CHILD, my_gen);
            let _ = std::fs::remove_file(&wav_path);
            RINGING.store(false, Ordering::SeqCst);
        }
    });
}

pub fn stop_ringing() {
    RINGING.store(false, Ordering::SeqCst);
    GENERATION.fetch_add(1, Ordering::SeqCst);
    kill_active_child();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_alarm_wav_produces_valid_riff_header_and_waveform() {
        let wav = generate_alarm_wav(500, 48_000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");

        let expected_samples = 24_000usize;
        let expected_data_bytes = expected_samples * 2;
        assert_eq!(wav.len(), 44 + expected_data_bytes);

        let data_len = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
        assert_eq!(data_len, expected_data_bytes);

        let non_zero = wav[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .any(|s| s.unsigned_abs() > 10_000);
        assert!(non_zero, "synthesized alarm waveform should be audible");
    }

    #[test]
    fn every_player_gets_its_turn_but_only_the_alarm_has_a_stand_in() {
        let names = |sound: &str, alarm| -> Vec<&str> {
            players(Path::new(sound), alarm).iter().map(|(program, _)| *program).collect()
        };
        assert_eq!(
            names("/run/find-pc-alarm.wav", true),
            ["paplay", "pw-play", "aplay", "canberra-gtk-play"]
        );
        assert_eq!(names("/home/me/bell.wav", false), ["paplay", "pw-play", "aplay"]);
        assert_eq!(names("/home/me/bell.ogg", false), ["paplay", "pw-play"]);
        assert_eq!(start_player(&("no-such-player", vec![])).map(|c| c.id()), None);
    }

    #[test]
    fn only_wav_files_go_to_aplay() {
        assert!(is_wav(Path::new("/tmp/find-pc-alarm.wav")));
        assert!(is_wav(Path::new("/home/me/Bell.WAV")));
        assert!(!is_wav(Path::new("/home/me/bell.ogg")));
        assert!(!is_wav(Path::new("/home/me/bell")));
    }

    #[test]
    fn an_older_ring_never_touches_a_newer_rings_player() {
        let slot: Slot = Mutex::new(None);
        let generation = AtomicU64::new(1);
        let ringing = AtomicBool::new(true);
        let sleeper = || Command::new("sleep").arg("30").spawn().expect("sleep runs");

        // Ring 1 plays, then ring 2 replaces it.
        assert!(store_child(&slot, &generation, &ringing, 1, sleeper()));
        generation.store(2, Ordering::SeqCst);
        assert!(store_child(&slot, &generation, &ringing, 2, sleeper()));
        let newer = slot.lock().unwrap().as_ref().map(|(g, c)| (*g, c.id())).unwrap();
        assert_eq!(newer.0, 2);

        // Ring 1's worker, still finishing, can't store, poll, take or kill ring 2's player.
        assert!(!store_child(&slot, &generation, &ringing, 1, sleeper()));
        assert_eq!(poll_own_child(&slot, 1), Some(false));
        kill_own_child(&slot, 1);
        assert_eq!(slot.lock().unwrap().as_ref().map(|(g, c)| (*g, c.id())), Some(newer));
        assert_eq!(poll_own_child(&slot, 2), None, "ring 2 is still playing");

        // Ring 2's own worker stops it.
        kill_own_child(&slot, 2);
        assert!(slot.lock().unwrap().is_none());
    }

    #[test]
    fn a_player_that_ends_is_reported_once() {
        let slot: Slot = Mutex::new(None);
        let generation = AtomicU64::new(5);
        let ringing = AtomicBool::new(true);
        assert!(store_child(&slot, &generation, &ringing, 5, Command::new("false").spawn().unwrap()));
        let failed = loop {
            if let Some(failed) = poll_own_child(&slot, 5) {
                break failed;
            }
            thread::sleep(Duration::from_millis(10));
        };
        assert!(failed, "a player that exits with an error failed");
        assert!(slot.lock().unwrap().is_none());
    }

    #[test]
    #[ignore = "sounds the alarm for a moment"]
    fn start_and_stop_ringing_terminates_cleanly() {
        start_ringing();
        stop_ringing();
        assert!(!RINGING.load(Ordering::SeqCst));
    }
}
