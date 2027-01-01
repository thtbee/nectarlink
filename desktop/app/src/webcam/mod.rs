// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Feeds the virtual camera and in-app webcam preview (`VideoView` stream
//! `webcam`) from the chosen source:
//! - **Camera** (`camera`): a paired phone's live H.264/HEVC camera stream.
//! - **Phone screen** (`screen`): a paired phone's screen mirroring stream
//!   (reusing an open mirror window or starting a background screen share),
//!   gated by the `camera.screen` capability on both sides (#1351).
//! - **Video file** (`file`): a local video file decoded and looped on the PC
//!   (Windows).
//! - **PC window** (`pc_window`): an open desktop window (Windows / Linux X11).
//!
//! The transport supports up to 3840×2160 in 8-bit SDR. HDR would require
//! P010 surfaces, BT.2020 color handling, and HDR metadata throughout the pipeline.
//! See `docs/protocol/webcam.md`.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
        mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
    },
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
use nectarlink_core::WebcamPicture;
use nectarlink_core::{
    DeviceId, Error, FeatureState, MIRROR_SCREEN, MirrorConfig, MirrorSink, MirrorStart, NodeEvent,
    WebcamConfig, WebcamSink, WebcamStart,
};
#[cfg(not(windows))]
use nectarlink_vcam::DEFAULT_MAPPING_NAME;
#[cfg(windows)]
use nectarlink_vcam::channel::CameraChannel;
use nectarlink_vcam::{LOCAL_MAPPING_NAME, MAX_HEIGHT, MAX_WIDTH, SharedFrameMapping, render_idle_bgrx};

use crate::{
    bridge::{app::describe, native::ffi},
    core_host,
    i18n::tr,
    platform::{
        h264::to_bgrx,
        vcam::{self, VirtualCameraHandle},
    },
    second_phone,
    settings::Settings,
    state::Changes,
    webcam_sources::{self, StopSignal, WindowEntry},
};

/// Stream key used by `VideoView` in `SettingsPage.qml`, `HomePage.qml`, and `CameraWindow.qml`.
pub const PREVIEW_STREAM: &str = "webcam";

/// Packets waiting for the decoder, at most (~2 seconds at 30 fps).
const BACKLOG: usize = 60;

/// Which input feeds the virtual webcam (#1351).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    #[default]
    Camera,
    PhoneScreen,
    VideoFile,
    PcWindow,
}

/// Which optional webcam sources are currently supported by this PC and the
/// selected phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SourceSupport {
    pub phone_screen: bool,
    pub video_file: bool,
    pub pc_window: bool,
}

impl Source {
    pub fn parse(name: &str) -> Source {
        match name.trim().to_ascii_lowercase().as_str() {
            "screen" | "phone_screen" => Source::PhoneScreen,
            // Video file plays on Windows only; a choice saved elsewhere is the camera.
            "file" | "video_file" if cfg!(windows) => Source::VideoFile,
            "pc_window" => Source::PcWindow,
            // `pc_screen` from test builds, and anything unknown, is the camera.
            _ => Source::Camera,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Source::Camera => "camera",
            Source::PhoneScreen => "screen",
            Source::VideoFile => "file",
            Source::PcWindow => "pc_window",
        }
    }

    /// Whether this source streams from a paired phone.
    pub fn uses_phone(self) -> bool {
        matches!(self, Source::Camera | Source::PhoneScreen)
    }

    /// Resolves `requested` against what is supported right now, falling back
    /// to [`Source::Camera`] when a previously saved source isn't available
    /// (for example an older phone without `camera.screen`).
    pub fn resolve(requested: Source, support: SourceSupport) -> Source {
        match requested {
            Source::Camera => Source::Camera,
            Source::PhoneScreen if support.phone_screen => Source::PhoneScreen,
            Source::VideoFile if support.video_file => Source::VideoFile,
            Source::PcWindow if support.pc_window => Source::PcWindow,
            _ => Source::Camera,
        }
    }

    /// Human label used by `quit.rs` when streaming from a non-phone source.
    pub fn quit_label(self) -> String {
        match self {
            Source::Camera => tr!("Webcam", "Phone camera"),
            Source::PhoneScreen => tr!("Webcam", "Phone screen"),
            Source::VideoFile => tr!("Webcam", "Video file"),
            Source::PcWindow => tr!("Webcam", "PC window"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Asking {
        source: Source,
        device: Option<DeviceId>,
    },
    Streaming {
        source: Source,
        device: Option<DeviceId>,
        width: u32,
        height: u32,
        fps: u32,
    },
    Ended {
        reason: String,
    },
}

#[cfg(windows)]
mod auto_start;
mod controls;
mod decode;
mod preview;
mod state;
mod stream;

pub use controls::*;
// Only Windows has public decoder items (the HEVC probe).
#[cfg(windows)]
pub use decode::*;
#[cfg(not(windows))]
use decode::*;
pub use preview::*;
pub use state::*;
pub use stream::*;

struct PreviewRequests(AtomicU32);
const HOME_PREVIEW: u32 = 1 << 0;
const SETTINGS_PREVIEW: u32 = 1 << 1;
/// The camera window (Discussion 941), which outlives the main window.
const WINDOW_PREVIEW: u32 = 1 << 2;
impl PreviewRequests {
    fn set(&self, bit: u32, requested: bool) -> bool {
        let mask = if requested {
            self.0.fetch_or(bit, Ordering::AcqRel) | bit
        } else {
            self.0.fetch_and(!bit, Ordering::AcqRel) & !bit
        };
        mask != 0
    }
    /// Drops the main window's pages' requests; returns whether the
    /// camera window still wants pictures.
    fn clear_pages(&self) -> bool {
        self.0.fetch_and(WINDOW_PREVIEW, Ordering::AcqRel) & WINDOW_PREVIEW != 0
    }
}
static PREVIEW_DEMAND: PreviewRequests = PreviewRequests(AtomicU32::new(0));

pub fn phase() -> Phase {
    state(|s| s.phase.clone())
}

pub fn addon_registered() -> bool {
    state(|s| s.addon_registered)
}

pub fn addon_busy() -> bool {
    state(|s| s.addon_busy)
}

/// Whether the add-on can't be set up because this copy of NectarLink isn't
/// in Program Files, the only place it's registered from on Windows.
pub fn addon_needs_program_files() -> bool {
    #[cfg(windows)]
    {
        !vcam::installed_in_safe_folder()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Whether the add-on can't be set up because macOS only installs the camera
/// extension from an app signed with an Apple Developer ID, and this copy isn't.
pub fn addon_needs_signed_app() -> bool {
    #[cfg(target_os = "macos")]
    {
        !vcam::can_install()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Whether macOS is waiting for the user to allow the virtual camera in System Settings.
pub fn addon_needs_approval() -> bool {
    #[cfg(target_os = "macos")]
    {
        vcam::awaiting_approval()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Opens the System Settings page where macOS asks to allow the virtual camera.
pub fn open_approval_settings() {
    #[cfg(target_os = "macos")]
    vcam::open_approval_settings();
}

#[cfg(any(windows, test))]
fn previous_camera_file(name: &str) -> bool {
    name.strip_prefix("nectarlink_vcam.dll.")
        .and_then(|rest| rest.strip_suffix(".old"))
        .is_some_and(|n| n.parse::<u32>().is_ok_and(|n| n > 0))
}

#[cfg(windows)]
fn camera_was_updated() -> bool {
    static UPDATED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *UPDATED.get_or_init(|| {
        std::env::current_exe().ok().and_then(|exe| std::fs::read_dir(exe.parent()?).ok()).is_some_and(
            |entries| entries.flatten().any(|e| previous_camera_file(&e.file_name().to_string_lossy())),
        )
    })
}

/// What the virtual camera set-up is waiting for or why it failed (macOS: the
/// approval prompt, a missing entitlement); empty when there is nothing to say.
pub fn addon_status() -> String {
    // No mapping is normal until another app opens the camera. Offer troubleshooting only.
    #[cfg(windows)]
    if let Some(connected) = state(|s| {
        s.vcam_handle.as_ref().and_then(|h| h.channel())?;
        Some(s.mapping_global)
    }) && crate::camera_demand::may_be_old_camera(
        camera_was_updated(),
        connected,
        auto_start(),
        auto_start::noticed(),
    ) {
        return tr!("Webcam", "If other apps only show a still image after updating, restart your PC.");
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        vcam::setup_status()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        String::new()
    }
}

/// Launches the elevated helper (`--register-vcam`) when the user clicks "Set up".
pub fn setup_addon() {
    if addon_needs_program_files() {
        // The helper would refuse it: don't ask for administrator rights for nothing.
        tracing::warn!("virtual camera: NectarLink isn't installed in Program Files; not asking");
        return;
    }
    if addon_needs_signed_app() {
        // macOS would refuse the request: Settings already says what it needs.
        tracing::warn!("virtual camera: this build isn't signed to install the camera extension; not asking");
        return;
    }
    let already_busy = state(|s| {
        if s.addon_busy {
            return true;
        }
        s.addon_busy = true;
        false
    });
    if already_busy {
        return;
    }
    core_host::host().hub.changed(Changes::WEBCAM);
    vcam::run_elevated(vcam::REGISTER_ARG, |ok| {
        let registered = settle_registration(ok, true);
        let handle = camera_for(registered, VirtualCameraHandle::start);
        state(|s| {
            s.addon_busy = false;
            s.addon_registered = registered;
            if handle.is_some() {
                replace_camera(s, handle);
            }
        });
        #[cfg(windows)]
        auto_start::sync();
        core_host::refresh_capabilities();
        core_host::host().hub.changed(Changes::WEBCAM);
        // `addon.vcam` is in the capabilities only while it's registered: tell the phones.
        core_host::refresh_capabilities();
    });
}

/// The camera that has to run once a set-up or a removal finished: one while it's `registered`,
/// also after a removal its user said no to.
fn camera_for<T>(registered: bool, start: impl FnOnce() -> Result<T, String>) -> Option<T> {
    if !registered {
        return None;
    }
    start().inspect_err(|e| tracing::warn!(error = %e, "can't start virtual camera session")).ok()
}

/// Launches the elevated helper (`--unregister-vcam`) when the user clicks "Remove".
pub fn remove_addon() {
    let already_busy = state(|s| {
        if s.addon_busy {
            return true;
        }
        s.addon_busy = true;
        replace_camera(s, None);
        false
    });
    if already_busy {
        return;
    }
    #[cfg(windows)]
    auto_start::sync();
    core_host::host().hub.changed(Changes::WEBCAM);
    vcam::run_elevated(vcam::UNREGISTER_ARG, |ok| {
        let registered = settle_registration(ok, false);
        // Not removed after all: apps have it again.
        let handle = camera_for(registered, VirtualCameraHandle::start);
        state(|s| {
            s.addon_busy = false;
            s.addon_registered = registered;
            if handle.is_some() {
                replace_camera(s, handle);
            }
        });
        if registered {
            refresh_idle_frame();
        }
        #[cfg(windows)]
        auto_start::sync();
        core_host::refresh_capabilities();
        core_host::host().hub.changed(Changes::WEBCAM);
        core_host::refresh_capabilities();
    });
}

/// Whether the virtual camera is registered once a set-up (`want` true) or
/// removal finished. On macOS the system's list can trail the request by a
/// moment, so when `done` it looks again for up to 5 seconds before it gives up.
fn settle_registration(done: bool, want: bool) -> bool {
    for _ in 0..10 {
        let registered = vcam::is_registered();
        if !done || registered == want {
            return registered;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    vcam::is_registered()
}

fn phone_name_for(device: Option<DeviceId>) -> String {
    let Some(id) = device else { return String::new() };
    core_host::host().hub.read(|s| s.name_of(&id).unwrap_or_default())
}

#[cfg(test)]
mod tests;
