// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What this PC's video hardware can do (HEVC decoding for mirroring, H.264
//! encoding for sharing the screen), found without opening the GPU in the
//! app's own process (#1179).
//!
//! Opening a hardware decoder initializes the GPU driver in-process. NVIDIA's
//! libcuda then keeps `/dev/nvidia*` open until the process ends, even after
//! the decoder is gone, so a hybrid laptop's dGPU can never sleep (RTD3). So
//! the app doesn't probe at startup: it reads the last answer from disk, kept
//! with the drivers it was found with, and only when there is none (or the
//! drivers changed) asks a short-lived copy of itself, a little after
//! startup. Until then it advertises H.264 only; when the answer comes, the
//! capabilities are sent again and phones use HEVC from the next stream.

use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, Stdio},
    sync::{OnceLock, mpsc},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

/// Runs the probe instead of the app; see [`worker_main`].
pub(crate) const ARG: &str = "--probe-video-hardware";
/// The answer, next to the settings.
const CACHE_FILE: &str = "video-hardware.json";
/// Asked again after this long, for driver and library updates the
/// fingerprint can't see (Mesa, FFmpeg).
const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// How long after startup the probe runs, so it doesn't compete with startup.
const PROBE_DELAY: Duration = Duration::from_secs(10);
/// A probe that says nothing in this time is stopped.
const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
/// How long a probe that answered may take to exit on its own.
const EXIT_GRACE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Answer {
    /// Decodes HEVC on the GPU: `mirror.decode.hevc`.
    pub hevc_decode: bool,
    /// Encodes H.264 in hardware: this PC can share its screen without OpenH264.
    pub h264_encode: bool,
}

static KNOWN: OnceLock<Answer> = OnceLock::new();

/// Whether the GPU decodes HEVC, as far as known: false until the answer is in.
pub(crate) fn hevc_decode() -> bool {
    KNOWN.get().is_some_and(|answer| answer.hevc_decode)
}

/// Whether a hardware H.264 encoder works, as far as known: false until the
/// answer is in.
pub(crate) fn h264_encode() -> bool {
    KNOWN.get().is_some_and(|answer| answer.h264_encode)
}

/// The probe's own process: `nectarlink-desktop --probe-video-hardware`
/// prints one line (see [`format_answer`]) and exits. `None` for any other
/// command line.
pub(crate) fn worker_main() -> Option<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(ARG.as_ref()) || args.next().is_some() {
        return None;
    }
    let answer = probe_here();
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{}", format_answer(answer)).and_then(|()| out.flush()).is_err() {
        return Some(ExitCode::FAILURE);
    }
    Some(ExitCode::SUCCESS)
}

/// Opens the hardware here, in this (probe) process.
fn probe_here() -> Answer {
    #[cfg(linux_ffmpeg_video)]
    {
        let hevc_decode = super::h264::Decoder::new_gpu("h265").is_ok_and(|decoder| decoder.on_gpu());
        let h264_encode = super::video_encoder::Encoder::new("h264", 320, 240, 30, 1_000_000).is_ok();
        Answer { hevc_decode, h264_encode }
    }
    #[cfg(not(linux_ffmpeg_video))]
    {
        Answer::default()
    }
}

/// Takes the answer saved by an earlier run, when it still fits these
/// drivers. Reads files only: never opens the GPU. Call before the first
/// capability list so a known answer is in it from the start.
pub(crate) fn load_cached(data_dir: &Path) {
    if !cfg!(linux_ffmpeg_video) {
        let _ = KNOWN.set(Answer::default());
        return;
    }
    let Some(cache) = read_cache(&cache_path(data_dir)) else { return };
    if let Some(answer) = usable(&cache, &fingerprint(), now_secs()) {
        tracing::info!(
            hevc_decode = answer.hevc_decode,
            h264_encode = answer.h264_encode,
            "video hardware known from an earlier run"
        );
        let _ = KNOWN.set(answer);
    }
}

/// Finds the answer in a probe process when [`load_cached`] had none, saves
/// it, and calls `changed` when it adds something to advertise.
pub(crate) fn probe_if_unknown(data_dir: PathBuf, changed: fn()) {
    if KNOWN.get().is_some() {
        return;
    }
    let spawned = std::thread::Builder::new().name("video-probe".into()).spawn(move || {
        std::thread::sleep(PROBE_DELAY);
        let fingerprint = fingerprint();
        let answer = probe_in_child();
        match answer {
            Some(answer) => {
                tracing::info!(
                    hevc_decode = answer.hevc_decode,
                    h264_encode = answer.h264_encode,
                    "video hardware probed"
                );
                let cache = Cache::new(fingerprint, now_secs(), answer);
                if let Err(error) = write_cache(&cache_path(&data_dir), &cache) {
                    tracing::warn!(%error, "couldn't save the video hardware probe");
                }
            }
            // Not saved: asked again next start.
            None => tracing::warn!("video hardware probe gave no answer; using H.264 only"),
        }
        let answer = answer.unwrap_or_default();
        if KNOWN.set(answer).is_ok() && answer != Answer::default() {
            changed();
        }
    });
    if let Err(error) = spawned {
        tracing::warn!(%error, "couldn't start the video hardware probe");
    }
}

/// Runs `nectarlink-desktop --probe-video-hardware` and reads its line.
fn probe_in_child() -> Option<Answer> {
    let exe = std::env::current_exe().ok()?;
    let mut child = match super::launch_env::for_own_program(&mut Command::new(exe))
        .arg(ARG)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(%error, "couldn't run the video hardware probe");
            return None;
        }
    };
    let Some(stdout) = child.stdout.take() else {
        reap(&mut child, Duration::ZERO);
        return None;
    };
    // The line is read on its own thread so a probe stuck in a driver can be
    // stopped; stopping it ends the read.
    let (sender, receiver) = mpsc::channel();
    let reader = std::thread::Builder::new().name("video-probe-read".into()).spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(stdout).read_line(&mut line);
        let _ = sender.send(line);
    });
    let answer = match reader {
        Ok(_) => receiver.recv_timeout(PROBE_TIMEOUT).ok().and_then(|line| parse_answer(&line)),
        Err(_) => None,
    };
    // A probe that answered gets a moment to tear its decoder down; the
    // answer doesn't wait on that.
    reap(&mut child, if answer.is_some() { EXIT_GRACE } else { Duration::ZERO });
    answer
}

/// Waits up to `grace` for `child` to exit, then stops it.
fn reap(child: &mut Child, grace: Duration) {
    let deadline = Instant::now() + grace;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// The probe's line: `hevc_decode=1 h264_encode=0`.
fn format_answer(answer: Answer) -> String {
    format!("hevc_decode={} h264_encode={}", u8::from(answer.hevc_decode), u8::from(answer.h264_encode))
}

/// Reads [`format_answer`]'s line; `None` unless both values are there.
fn parse_answer(line: &str) -> Option<Answer> {
    let (mut hevc_decode, mut h264_encode) = (None, None);
    for pair in line.split_whitespace() {
        let (key, value) = pair.split_once('=')?;
        let value = match value {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        match key {
            "hevc_decode" => hevc_decode = Some(value),
            "h264_encode" => h264_encode = Some(value),
            _ => {}
        }
    }
    Some(Answer { hevc_decode: hevc_decode?, h264_encode: h264_encode? })
}

/// The saved answer and what it was found with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Cache {
    fingerprint: String,
    /// Seconds since the Unix epoch.
    probed_at: u64,
    hevc_decode: bool,
    h264_encode: bool,
}

impl Cache {
    fn new(fingerprint: String, probed_at: u64, answer: Answer) -> Self {
        Self { fingerprint, probed_at, hevc_decode: answer.hevc_decode, h264_encode: answer.h264_encode }
    }
}

/// The saved answer, when it was found with these drivers, this app, not
/// long ago (and not in the future: a clock set back).
fn usable(cache: &Cache, fingerprint: &str, now: u64) -> Option<Answer> {
    let age = now.checked_sub(cache.probed_at)?;
    (cache.fingerprint == fingerprint && age < MAX_AGE.as_secs())
        .then_some(Answer { hevc_decode: cache.hevc_decode, h264_encode: cache.h264_encode })
}

fn cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join(CACHE_FILE)
}

fn read_cache(path: &Path) -> Option<Cache> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write_cache(path: &Path, cache: &Cache) -> std::io::Result<()> {
    let json = serde_json::to_vec(cache).map_err(std::io::Error::other)?;
    let partial = path.with_extension("json.partial");
    std::fs::write(&partial, json)?;
    std::fs::rename(&partial, path)
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// What the answer depends on, read from files that don't wake a GPU: this
/// app's version, the kernel, NVIDIA's driver version and the GPUs' drivers.
fn fingerprint() -> String {
    let read = |path: &str| std::fs::read_to_string(path).ok().map(|s| s.trim().to_owned());
    fingerprint_of(
        env!("CARGO_PKG_VERSION"),
        read("/proc/sys/kernel/osrelease").as_deref().unwrap_or(""),
        read("/sys/module/nvidia/version").as_deref(),
        &render_drivers(Path::new("/sys/class/drm")),
    )
}

fn fingerprint_of(app: &str, kernel: &str, nvidia: Option<&str>, drivers: &[String]) -> String {
    format!("app={app};kernel={kernel};nvidia={};drm={}", nvidia.unwrap_or("-"), drivers.join(","))
}

/// The graphics cards for a problem report, such as `amdgpu 1002:744c` or
/// `nvidia 10de:2684, driver v570.86.16`. Reads files only, as [`fingerprint`] does.
pub(crate) fn graphics_cards() -> Vec<String> {
    let nvidia = std::fs::read_to_string("/sys/module/nvidia/version").ok();
    cards_under(Path::new("/sys/class/drm"), nvidia.as_deref().map(str::trim))
}

/// NVIDIA's own driver has a version; the others are the kernel's and Mesa's.
fn cards_under(drm_root: &Path, nvidia: Option<&str>) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(drm_root) else { return Vec::new() };
    let mut cards: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("renderD"))
        .filter_map(|entry| {
            let device = entry.path().join("device");
            let target = std::fs::read_link(device.join("driver")).ok()?;
            let driver = target.file_name()?.to_string_lossy().into_owned();
            let id = |file: &str| {
                let text = std::fs::read_to_string(device.join(file)).ok()?;
                Some(text.trim().trim_start_matches("0x").to_owned())
            };
            // A card that isn't on PCI (a Raspberry Pi's) has no IDs.
            let name = match (id("vendor"), id("device")) {
                (Some(vendor), Some(device)) => format!("{driver} {vendor}:{device}"),
                _ => driver.clone(),
            };
            Some(crate::graphics::card(&name, nvidia.filter(|_| driver == "nvidia")))
        })
        .collect();
    cards.sort();
    cards
}

/// The kernel driver of each render node (`renderD128` → `i915`), sorted.
/// Reads symlinks only.
fn render_drivers(drm_root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(drm_root) else { return Vec::new() };
    let mut drivers: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("renderD"))
        .filter_map(|entry| {
            let target = std::fs::read_link(entry.path().join("device/driver")).ok()?;
            Some(target.file_name()?.to_string_lossy().into_owned())
        })
        .collect();
    drivers.sort();
    drivers
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn cache(fingerprint: &str, probed_at: u64, hevc_decode: bool) -> Cache {
        Cache::new(fingerprint.into(), probed_at, Answer { hevc_decode, h264_encode: true })
    }

    #[test]
    fn the_probe_line_round_trips() {
        for hevc_decode in [false, true] {
            for h264_encode in [false, true] {
                let answer = Answer { hevc_decode, h264_encode };
                assert_eq!(parse_answer(&format_answer(answer)), Some(answer));
            }
        }
        assert_eq!(
            parse_answer("h264_encode=0 hevc_decode=1\n"),
            Some(Answer { hevc_decode: true, h264_encode: false }),
            "any order, with the newline"
        );
    }

    #[test]
    fn a_partial_or_garbled_line_is_no_answer() {
        assert_eq!(parse_answer(""), None, "the probe died before it answered");
        assert_eq!(parse_answer("hevc_decode=1"), None);
        assert_eq!(parse_answer("hevc_decode=yes h264_encode=0"), None);
        assert_eq!(parse_answer("hevc_decode h264_encode=0"), None);
        assert_eq!(
            parse_answer("hevc_decode=0 h264_encode=1 later=1"),
            Some(Answer { hevc_decode: false, h264_encode: true }),
            "a newer probe's extra values are left alone"
        );
    }

    #[test]
    fn a_saved_answer_is_used_for_the_same_drivers_only() {
        let saved = cache("app=1;kernel=6.18;nvidia=620.85.02;drm=i915,nvidia", NOW - 60, true);
        assert_eq!(
            usable(&saved, "app=1;kernel=6.18;nvidia=620.85.02;drm=i915,nvidia", NOW),
            Some(Answer { hevc_decode: true, h264_encode: true })
        );
        assert_eq!(
            usable(&saved, "app=1;kernel=6.18;nvidia=625.10;drm=i915,nvidia", NOW),
            None,
            "a driver update asks again"
        );
        assert_eq!(usable(&saved, "app=2;kernel=6.18;nvidia=620.85.02;drm=i915,nvidia", NOW), None);
    }

    #[test]
    fn an_old_or_future_answer_is_asked_again() {
        let fingerprint = "app=1;kernel=6.18;nvidia=-;drm=amdgpu";
        let max = MAX_AGE.as_secs();
        assert!(usable(&cache(fingerprint, NOW - max + 1, false), fingerprint, NOW).is_some());
        assert_eq!(usable(&cache(fingerprint, NOW - max, false), fingerprint, NOW), None, "too old");
        assert_eq!(usable(&cache(fingerprint, NOW + 10, false), fingerprint, NOW), None, "clock set back");
    }

    #[test]
    fn the_cache_file_round_trips_and_a_broken_one_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = cache_path(dir.path());
        assert_eq!(read_cache(&path), None, "nothing saved yet");
        let saved = cache("app=1;kernel=6.18;nvidia=-;drm=i915", NOW, true);
        write_cache(&path, &saved).unwrap();
        assert_eq!(read_cache(&path), Some(saved));
        assert!(!path.with_extension("json.partial").exists());
        std::fs::write(&path, b"{not json").unwrap();
        assert_eq!(read_cache(&path), None);
    }

    #[test]
    fn the_fingerprint_names_each_part() {
        assert_eq!(
            fingerprint_of("0.1.7", "6.18.2-arch1-1", Some("620.85.02"), &["i915".into(), "nvidia".into()]),
            "app=0.1.7;kernel=6.18.2-arch1-1;nvidia=620.85.02;drm=i915,nvidia"
        );
        assert_eq!(fingerprint_of("0.1.7", "6.18", None, &[]), "app=0.1.7;kernel=6.18;nvidia=-;drm=");
    }

    #[test]
    fn render_drivers_come_from_the_render_nodes_symlinks() {
        let root = tempfile::tempdir().unwrap();
        let link = |node: &str, driver: &str| {
            let device = root.path().join(node).join("device");
            std::fs::create_dir_all(&device).unwrap();
            std::os::unix::fs::symlink(format!("../../../bus/pci/drivers/{driver}"), device.join("driver"))
                .unwrap();
        };
        link("renderD129", "nvidia");
        link("renderD128", "i915");
        // A display connector, not a render node.
        link("card1", "nvidia-drm");
        assert_eq!(render_drivers(root.path()), ["i915", "nvidia"]);
        assert!(render_drivers(&root.path().join("missing")).is_empty());

        // For a report, with the card's IDs where it has them.
        let nvidia = root.path().join("renderD129/device");
        std::fs::write(nvidia.join("vendor"), "0x10de\n").unwrap();
        std::fs::write(nvidia.join("device"), "0x2684\n").unwrap();
        assert_eq!(
            cards_under(root.path(), Some("570.86.16")),
            ["i915", "nvidia 10de:2684, driver v570.86.16"]
        );
        assert!(cards_under(&root.path().join("missing"), None).is_empty());
    }
}
