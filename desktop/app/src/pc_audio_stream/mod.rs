// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Phone as Speaker / Headphones for PC Audio (§3.8 P2): captures Windows
//! system audio via WASAPI loopback (`AUDCLNT_STREAMFLAGS_LOOPBACK`), converts
//! 32-bit float stereo samples to 16-bit signed little-endian PCM, and streams
//! them to connected phones over NectarLink's low-latency audio stream.

/// Where the PC's sound goes: only to the phone that asked for it, waiting
/// while it's away (never to another phone, which may be someone else's), or
/// to the first online phone when the PC itself turned the speaker on.
#[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
fn pick_target(
    wanted: Option<nectarlink_core::DeviceId>,
    online: &[nectarlink_core::DeviceId],
) -> Option<nectarlink_core::DeviceId> {
    match wanted {
        Some(phone) => online.contains(&phone).then_some(phone),
        None => online.first().copied(),
    }
}

/// Whether a running capture for `wanted` should stop so the worker can
/// switch to a newly requested target `current` that is currently online.
/// Offline and unknown devices never displace working playback.
#[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
fn should_switch_target(
    wanted: Option<nectarlink_core::DeviceId>,
    current: Option<nectarlink_core::DeviceId>,
    online: &[nectarlink_core::DeviceId],
) -> bool {
    current != wanted && current.is_some_and(|t| online.contains(&t))
}

/// The recorders tried in turn for this PC's sound on Linux: PulseAudio's
/// `parec`, then PipeWire's `pw-record`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const RECORDERS: [&str; 2] = ["parec", "pw-record"];

/// How one run of a recorder for this PC's sound went.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    /// No phone to send it to was connected; nothing was started.
    NoPhone,
    /// It gave sound, or was stopped on purpose.
    Done,
    /// It couldn't be started: it isn't installed.
    Missing,
    /// It started but ended before giving any sound.
    Failed,
}

/// Why Phone as speaker gave up.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GiveUp {
    /// No recorder is installed.
    NotInstalled,
    /// Recorders started, but none gave any sound.
    NoSound,
}

/// Which recorder runs next. One that gets no sound hands over to the next,
/// and once each has had its tries in a row without sound, it's given up
/// on, rather than starting them again forever with nothing said (#1263).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Default)]
struct RecorderPick {
    /// The one to run next, in [`RECORDERS`].
    current: usize,
    /// Runs in a row that got no sound.
    failed: usize,
    /// Whether one of those runs at least started its recorder.
    started: bool,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl RecorderPick {
    /// Runs in a row without sound each recorder gets: a few seconds'
    /// worth, so PipeWire starting up a moment after NectarLink isn't
    /// taken for a PC that can't record.
    const TRIES_EACH: usize = 3;

    /// Notes how a run of the current recorder went; says why to give up
    /// once every recorder has had its tries.
    fn ran(&mut self, run: Run) -> Option<GiveUp> {
        match run {
            Run::NoPhone => None,
            Run::Done => {
                self.failed = 0;
                self.started = false;
                None
            }
            Run::Missing | Run::Failed => {
                self.started |= run == Run::Failed;
                self.failed += 1;
                self.current = (self.current + 1) % RECORDERS.len();
                (self.failed >= Self::TRIES_EACH * RECORDERS.len()).then_some(if self.started {
                    GiveUp::NoSound
                } else {
                    GiveUp::NotInstalled
                })
            }
        }
    }
}

#[cfg(any(windows, test))]
mod mixer;

#[cfg(test)]
mod tests;

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod imp;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod imp {
    #![allow(dead_code)]

    pub fn target() -> Option<nectarlink_core::DeviceId> {
        None
    }

    pub fn speaker_phone() -> Option<nectarlink_core::DeviceId> {
        None
    }

    pub fn set_target(_phone: Option<nectarlink_core::DeviceId>) {}

    pub fn is_enabled() -> bool {
        false
    }

    pub fn speaker_on() -> bool {
        false
    }

    pub fn set_enabled(_enabled: bool) {}

    pub fn set_viewer(_viewer: Option<nectarlink_core::DeviceId>) {}

    pub fn stop() {}

    pub fn set_boost(_on: bool) {}

    pub fn f32_stereo_to_i16le(_samples: &[f32]) -> Vec<u8> {
        Vec::new()
    }
}

pub use imp::*;
