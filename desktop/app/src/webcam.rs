// SPDX-License-Identifier: GPL-3.0-or-later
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
        Arc, Mutex, OnceLock,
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
use nectarlink_vcam::{
    LOCAL_MAPPING_NAME, MAX_HEIGHT, MAX_WIDTH, SharedFrameMapping, render_placeholder_bgrx,
};

use crate::{
    bridge::{app::describe, native::ffi},
    core_host,
    i18n::tr,
    platform::{
        h264::{Decoder, to_bgrx},
        vcam::{self, VirtualCameraHandle},
    },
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

#[derive(Debug, Default)]
struct State {
    phase: Phase,
    source: Source,
    preferred_phone: Option<DeviceId>,
    /// Selected local video file path for `Source::VideoFile`.
    video_file: Option<String>,
    /// Selected desktop window `(id, title)` for `Source::PcWindow`.
    pc_window: Option<(String, String)>,
    /// Cached list of desktop windows for the Settings picker.
    pc_windows: Vec<WindowEntry>,
    /// Whether `Source::PhoneScreen` started the phone's mirror stream itself
    /// (so stopping webcam sends `mirror.stop`) vs tapping an already-open mirror window.
    owns_mirror: bool,
    /// Stop handle for a running local source worker (video file / PC window).
    local_stop: Option<Arc<StopSignal>>,
    /// Generation counter for local source workers so an old worker cannot clear a newer session.
    local_gen: u64,
    addon_registered: bool,
    addon_busy: bool,
    vcam_handle: Option<VirtualCameraHandle>,
    mapping: Option<Arc<SharedFrameMapping>>,
    /// Whether `mapping` is the camera's own (else this session's fallback).
    mapping_global: bool,
    /// When joining the camera's mapping was last tried.
    global_tried: Option<std::time::Instant>,
}

/// Swaps the running virtual camera. On Windows each camera has its own
/// channel, so a mapping joined for the previous one is let go.
fn replace_camera(s: &mut State, handle: Option<VirtualCameraHandle>) {
    s.vcam_handle = handle;
    #[cfg(windows)]
    if s.mapping_global {
        s.mapping = None;
        s.mapping_global = false;
        s.global_tried = None;
    }
}

/// The channel of the running Windows virtual camera, if any.
#[cfg(windows)]
fn camera_channel() -> Option<CameraChannel> {
    state(|s| s.vcam_handle.as_ref().and_then(|handle| handle.channel().cloned()))
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static MIRROR: AtomicBool = AtomicBool::new(false);
/// Torch on when the webcam starts with the back camera (#353).
static TORCH: AtomicBool = AtomicBool::new(false);
static CAMERA_FRONT: AtomicBool = AtomicBool::new(false);
static HEIGHT: AtomicU32 = AtomicU32::new(720);
/// Whether the phone's camera in use can stream 4K, as its last stream said
/// (offered until a phone says it can't).
static UHD: AtomicBool = AtomicBool::new(true);
static PREVIEW_ACTIVE: AtomicBool = AtomicBool::new(false);
/// Fast gate checked on the mirror decoder's 60 fps hot path: true only while
/// `Source::PhoneScreen` is tapping frames from an open mirror window.
static MIRROR_TAP_ACTIVE: AtomicBool = AtomicBool::new(false);
static NEXT_LOCAL_GEN: AtomicU64 = AtomicU64::new(1);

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

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// Whether the webcam takes an open mirror window's pictures of the phone's screen.
fn taps_mirror(s: &State) -> bool {
    matches!(
        s.phase,
        Phase::Asking { source: Source::PhoneScreen, device: Some(_) }
            | Phase::Streaming { source: Source::PhoneScreen, device: Some(_), .. }
    ) && !s.owns_mirror
}

fn sync_mirror_tap(s: &State) {
    MIRROR_TAP_ACTIVE.store(taps_mirror(s), Ordering::Release);
}

fn normalize_height(h: u32) -> u32 {
    match h {
        2160 => 2160,
        1080 => 1080,
        _ => 720,
    }
}

/// 720, 1080 or 2160 for a picture of `width` × `height`, either way up (an
/// upright phone streams 1080 × 1920 for 1080p).
fn resolution_of(width: u32, height: u32) -> u32 {
    match width.min(height) {
        2000.. => 2160,
        1000.. => 1080,
        _ => 720,
    }
}

/// What the phone is streaming now, chosen here or on the phone (or 1080p
/// when it can't do 4K): the resolution buttons follow it, and the next
/// stream starts with it. Doesn't ask the phone again.
fn follow_stream(width: u32, height: u32) {
    let h = resolution_of(width, height);
    let prev = HEIGHT.swap(h, Ordering::Relaxed);
    #[cfg(not(test))]
    if prev != h {
        save_settings(|s| s.webcam_height = h);
    }
    #[cfg(test)]
    let _ = prev;
}

/// Maps a resolution label (`"720"`, `"1080"`, `"2160"`, `"4k"`, `"4K"`) to
/// `(width, height)` in pixels.
pub fn dimensions(res: &str) -> (u16, u16) {
    match res.trim() {
        "2160" | "4k" | "4K" => (3840, 2160),
        "1080" => (1920, 1080),
        _ => (1280, 720),
    }
}

fn current_target_dims() -> (u32, u32) {
    let (w, h) = dimensions(resolution());
    (u32::from(w), u32::from(h))
}

/// Returns the currently selected vertical resolution as `"720"`, `"1080"`, or `"2160"`.
pub fn resolution() -> &'static str {
    match height() {
        2160 => "2160",
        1080 => "1080",
        _ => "720",
    }
}

/// Sets the webcam resolution from a string token (`"720"`, `"1080"`, or `"2160"`).
/// Unrecognized values are ignored.
#[cfg(test)]
pub fn set_resolution(res: &str) {
    let h = match res.trim() {
        "2160" => 2160,
        "1080" => 1080,
        "720" => 720,
        _ => return,
    };
    set_height(h);
}

/// Initializes webcam preferences and (if registered) the virtual camera session.
pub fn init(settings: &Settings) {
    MIRROR.store(settings.webcam_mirror, Ordering::Relaxed);
    TORCH.store(settings.webcam_torch, Ordering::Relaxed);
    CAMERA_FRONT.store(settings.webcam_camera.trim().eq_ignore_ascii_case("front"), Ordering::Relaxed);
    let h = normalize_height(settings.webcam_height);
    HEIGHT.store(h, Ordering::Relaxed);
    let preferred = settings.webcam_phone.as_deref().and_then(|s| s.parse().ok());
    let saved_source = Source::parse(&settings.webcam_source);
    let saved_file = settings.webcam_file.clone().filter(|p| !p.trim().is_empty());
    #[cfg(target_os = "macos")]
    vcam::set_status_hook(|| core_host::host().hub.changed(Changes::WEBCAM));
    let registered = vcam::is_registered();
    let vcam_handle = if registered {
        match VirtualCameraHandle::start() {
            Ok(handle) => Some(handle),
            Err(e) => {
                tracing::warn!(error = %e, "can't start virtual camera session");
                None
            }
        }
    } else {
        None
    };
    state(|s| {
        s.source = saved_source;
        s.preferred_phone = preferred;
        s.video_file = saved_file;
        s.addon_registered = registered;
        replace_camera(s, vcam_handle);
        sync_mirror_tap(s);
    });
    if registered {
        refresh_idle_frame();
    }
}

/// Stops any local webcam worker and the virtual camera session on app exit.
pub fn shutdown() {
    let stop = state(|s| {
        s.phase = Phase::Idle;
        s.owns_mirror = false;
        sync_mirror_tap(s);
        let stop = s.local_stop.take();
        if let Some(mapping) = &s.mapping {
            mapping.set_idle("");
        }
        s.mapping = None;
        s.vcam_handle = None;
        stop
    });
    if let Some(sig) = stop {
        sig.stop();
    }
}

fn save_settings(update: impl FnOnce(&mut Settings)) {
    if let Err(e) = Settings::update(&core_host::host().data_dir, update) {
        tracing::warn!(error = %e, "can't save webcam settings");
    }
}

/// Currently selected phone (`preferred_phone` if online, otherwise the first
/// online paired phone, falling back to `preferred_phone` if paired or the
/// first paired phone).
pub fn selected_phone() -> Option<DeviceId> {
    let preferred = state(|s| s.preferred_phone);
    core_host::host().hub.read(|app| {
        if let Some(id) = preferred
            && app
                .devices
                .iter()
                .any(|d| d.id == id && matches!(d.link, nectarlink_core::LinkState::Online { .. }))
        {
            return Some(id);
        }
        if let Some(online_id) = app
            .devices
            .iter()
            .find(|d| matches!(d.link, nectarlink_core::LinkState::Online { .. }))
            .map(|d| d.id)
        {
            return Some(online_id);
        }
        if let Some(id) = preferred
            && app.devices.iter().any(|d| d.id == id)
        {
            return Some(id);
        }
        app.devices.first().map(|d| d.id)
    })
}

pub fn set_selected_phone(device: DeviceId) {
    state(|s| s.preferred_phone = Some(device));
    save_settings(|s| s.webcam_phone = Some(device.to_string()));
    refresh_idle_frame();
    core_host::host().hub.changed(Changes::WEBCAM);
}

/// Whether `device` (and this PC) support using the phone's screen as a webcam
/// (`camera.webcam_screen` available in the capability matrix).
pub fn phone_screen_supported_for(device: Option<DeviceId>) -> bool {
    let Some(id) = device else {
        return false;
    };
    core_host::host().hub.read(|app| {
        app.matrices.get(&id).and_then(|m| m.state("camera.webcam_screen")) == Some(FeatureState::Available)
    })
}

pub fn phone_screen_supported() -> bool {
    phone_screen_supported_for(selected_phone())
}

pub fn video_file_supported() -> bool {
    webcam_sources::video_file_supported()
}

pub fn pc_window_supported() -> bool {
    webcam_sources::pc_window_supported()
}

pub fn source_support() -> SourceSupport {
    SourceSupport {
        phone_screen: phone_screen_supported(),
        video_file: video_file_supported(),
        pc_window: pc_window_supported(),
    }
}

/// The saved source preference (before capability gating).
pub fn source() -> Source {
    state(|s| s.source)
}

/// The effective source after gating by what the PC and selected phone support.
pub fn effective_source() -> Source {
    Source::resolve(source(), source_support())
}

/// The source currently streaming/asking, or [`effective_source`] while idle.
pub fn active_source() -> Source {
    match phase() {
        Phase::Asking { source, .. } | Phase::Streaming { source, .. } => source,
        Phase::Idle | Phase::Ended { .. } => effective_source(),
    }
}

/// Changes the selected webcam source. Stops any active stream so two sources
/// never fight over the virtual camera.
pub fn set_source(name: &str) {
    let requested = Source::parse(name);
    #[cfg(not(test))]
    let next = Source::resolve(requested, source_support());
    #[cfg(test)]
    let next = requested;
    let was_running = state(|s| {
        let prev = s.source;
        s.source = next;
        prev != next && matches!(s.phase, Phase::Asking { .. } | Phase::Streaming { .. })
    });
    #[cfg(not(test))]
    {
        if was_running {
            stop();
        }
        if next == Source::PcWindow {
            refresh_pc_windows();
        }
        save_settings(|s| s.webcam_source = next.as_str().to_owned());
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
    }
    #[cfg(test)]
    let _ = was_running;
}

pub fn video_file() -> Option<String> {
    state(|s| s.video_file.clone())
}

pub fn video_file_name() -> String {
    let Some(path) = video_file() else {
        return String::new();
    };
    PathBuf::from(&path).file_name().and_then(|n| n.to_str()).map(str::to_owned).unwrap_or(path)
}

pub fn set_video_file(path: Option<String>) {
    let cleaned = path.map(|p| p.trim().to_owned()).filter(|p| !p.is_empty());
    let restart = state(|s| {
        s.video_file = cleaned.clone();
        matches!(
            s.phase,
            Phase::Asking { source: Source::VideoFile, .. }
                | Phase::Streaming { source: Source::VideoFile, .. }
        )
    });
    #[cfg(not(test))]
    {
        save_settings(|s| s.webcam_file = cleaned);
        if restart {
            stop();
            if video_file().is_some() {
                start(None);
            }
        } else {
            refresh_idle_frame();
            core_host::host().hub.changed(Changes::WEBCAM);
        }
    }
    #[cfg(test)]
    let _ = restart;
}

pub fn pc_window_id() -> String {
    state(|s| s.pc_window.as_ref().map(|(id, _)| id.clone()).unwrap_or_default())
}

pub fn pc_window_title() -> String {
    state(|s| s.pc_window.as_ref().map(|(_, title)| title.clone()).unwrap_or_default())
}

pub fn pc_windows_json() -> String {
    let list = state(|s| s.pc_windows.clone());
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".into())
}

/// Puts a fresh window list in place. The chosen window keeps its place and
/// takes its current title while it's open; none is chosen for the user, so
/// no window streams that they didn't pick. Says whether what Settings shows
/// changed.
fn take_window_list(s: &mut State, list: Vec<WindowEntry>) -> bool {
    let mut changed = s.pc_windows != list;
    if let Some((ref cur_id, ref cur_title)) = s.pc_window
        && let Some(found) = list.iter().find(|w| &w.id == cur_id)
        && &found.title != cur_title
    {
        s.pc_window = Some((found.id.clone(), found.title.clone()));
        changed = true;
    }
    s.pc_windows = list;
    changed
}

/// Lists the open windows again. Settings asks each time its Window row
/// shows and every few seconds while it stays up (#1351), so this only
/// tells it when something changed.
pub fn refresh_pc_windows() {
    let list = webcam_sources::list_pc_windows();
    let changed = state(|s| take_window_list(s, list));
    #[cfg(not(test))]
    {
        if changed {
            core_host::host().hub.changed(Changes::WEBCAM);
        }
    }
    #[cfg(test)]
    let _ = changed;
}

pub fn set_pc_window(id: &str, title: &str) {
    let id = id.trim().to_owned();
    if id.is_empty() {
        return;
    }
    let resolved_title = if title.trim().is_empty() {
        state(|s| s.pc_windows.iter().find(|w| w.id == id).map(|w| w.title.clone()).unwrap_or_default())
    } else {
        title.trim().to_owned()
    };
    let restart = state(|s| {
        let changed = s.pc_window.as_ref().map(|(i, _)| i.as_str()) != Some(id.as_str());
        s.pc_window = Some((id, resolved_title));
        changed
            && matches!(
                s.phase,
                Phase::Asking { source: Source::PcWindow, .. }
                    | Phase::Streaming { source: Source::PcWindow, .. }
            )
    });
    #[cfg(not(test))]
    {
        if restart {
            stop();
            start(None);
        } else {
            refresh_idle_frame();
            core_host::host().hub.changed(Changes::WEBCAM);
        }
    }
    #[cfg(test)]
    let _ = restart;
}

/// Whether clicking Start webcam can start right now for the active source.
pub fn can_start() -> bool {
    match effective_source() {
        Source::Camera | Source::PhoneScreen => selected_phone().is_some(),
        Source::VideoFile => video_file().is_some(),
        Source::PcWindow => !pc_window_id().is_empty(),
    }
}

pub fn height() -> u32 {
    HEIGHT.load(Ordering::Relaxed)
}

/// Whether to offer 4K: the phone's camera in use can stream it, as far as
/// the PC knows.
pub fn uhd() -> bool {
    UHD.load(Ordering::Relaxed)
}

pub fn set_height(h: u32) {
    let h = normalize_height(h);
    let prev = HEIGHT.swap(h, Ordering::Relaxed);
    #[cfg(not(test))]
    {
        save_settings(|s| s.webcam_height = h);
        core_host::host().hub.changed(Changes::WEBCAM);
        if prev != h {
            reconfigure_active_stream();
        }
    }
    #[cfg(test)]
    let _ = prev;
}

pub fn camera() -> &'static str {
    if CAMERA_FRONT.load(Ordering::Relaxed) { "front" } else { "back" }
}

pub fn set_camera(cam: &str) {
    let front = cam.trim().eq_ignore_ascii_case("front");
    let prev = CAMERA_FRONT.swap(front, Ordering::Relaxed);
    #[cfg(not(test))]
    {
        save_settings(|s| s.webcam_camera = camera().to_owned());
        core_host::host().hub.changed(Changes::WEBCAM);
        if prev != front {
            reconfigure_active_stream();
        }
    }
    #[cfg(test)]
    let _ = prev;
}

pub fn mirror() -> bool {
    MIRROR.load(Ordering::Relaxed)
}

pub fn set_mirror(on: bool) {
    MIRROR.store(on, Ordering::Relaxed);
    #[cfg(not(test))]
    {
        save_settings(|s| s.webcam_mirror = on);
        core_host::host().hub.changed(Changes::WEBCAM);
    }
}

pub fn torch() -> bool {
    TORCH.load(Ordering::Relaxed)
}

pub fn set_torch(on: bool) {
    TORCH.store(on, Ordering::Relaxed);
    #[cfg(not(test))]
    {
        save_settings(|s| s.webcam_torch = on);
        core_host::host().hub.changed(Changes::WEBCAM);
    }
}

/// A webcam session just started on `device`: the torch goes on with the
/// back camera, if the user asked for that. Not on a stream that only
/// changed size, so a torch turned off by hand stays off.
fn torch_on_start(device: DeviceId) {
    if !torch() || camera() != "back" {
        return;
    }
    let Some(node) = core_host::node() else { return };
    core_host::spawn(async move {
        let on = nectarlink_core::PhoneToggleValue::Bool(true);
        if let Err(error) = node.set_phone_toggle(device, "flashlight".into(), on).await {
            tracing::info!(%error, "couldn't turn the webcam's torch on");
        }
    });
}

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
        !vcam::installed_in_program_files()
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
    static UPDATED: OnceLock<bool> = OnceLock::new();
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
    if state(|s| !s.mapping_global && s.vcam_handle.as_ref().and_then(|h| h.channel()).is_some())
        && camera_was_updated()
    {
        return tr!("Webcam", "If other apps only show a still image after updating, restart your PC.");
    }
    #[cfg(target_os = "macos")]
    {
        vcam::setup_status()
    }
    #[cfg(not(target_os = "macos"))]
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
        let handle = if registered {
            VirtualCameraHandle::start()
                .inspect_err(|e| tracing::warn!(error = %e, "can't start virtual camera session"))
                .ok()
        } else {
            None
        };
        state(|s| {
            s.addon_busy = false;
            s.addon_registered = registered;
            if handle.is_some() {
                replace_camera(s, handle);
            }
        });
        core_host::refresh_capabilities();
        core_host::host().hub.changed(Changes::WEBCAM);
        // `addon.vcam` is in the capabilities only while it's registered: tell the phones.
        core_host::refresh_capabilities();
    });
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
    core_host::host().hub.changed(Changes::WEBCAM);
    vcam::run_elevated(vcam::UNREGISTER_ARG, |ok| {
        let registered = settle_registration(ok, false);
        state(|s| {
            s.addon_busy = false;
            s.addon_registered = registered;
        });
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

/// Joins the camera's own frame mapping once it exists, trying at most once a
/// second. On Windows that's the running camera's private channel, which its
/// media source creates when an app first opens the camera.
fn join_camera_mapping(s: &mut State) {
    let due = s.global_tried.is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(1));
    if s.mapping_global || !due {
        return;
    }
    s.global_tried = Some(std::time::Instant::now());
    #[cfg(windows)]
    let joined = s
        .vcam_handle
        .as_ref()
        .and_then(|handle| handle.channel())
        .and_then(|channel| SharedFrameMapping::open_existing(&channel.frame_name()).ok());
    #[cfg(not(windows))]
    let joined = SharedFrameMapping::open_or_create(DEFAULT_MAPPING_NAME).ok();
    if let Some(mapping) = joined {
        tracing::debug!("joined the virtual camera's frame mapping");
        s.mapping = Some(Arc::new(mapping));
        s.mapping_global = true;
    }
}

/// The shared mapping to publish frames into: the camera's own as soon as it
/// exists, else this session's.
fn mapping() -> Option<Arc<SharedFrameMapping>> {
    state(|s| {
        join_camera_mapping(s);
        if s.mapping.is_none() {
            s.mapping = SharedFrameMapping::open_or_create(LOCAL_MAPPING_NAME).ok().map(Arc::new);
        }
        s.mapping.clone()
    })
}

/// Updates the camera's own mapping (if a camera client has opened it)
/// without allocating the 33 MB local fallback mapping while idle.
fn idle_mapping() -> Option<Arc<SharedFrameMapping>> {
    state(|s| {
        join_camera_mapping(s);
        s.mapping.clone()
    })
}

/// Updates the shared-memory header and (when Settings is visible) the QML
/// preview `VideoView` with the idle placeholder frame when no stream is active.
fn refresh_idle_frame() {
    let is_streaming = state(|s| matches!(s.phase, Phase::Streaming { .. }));
    if is_streaming {
        return;
    }
    let name = match effective_source() {
        Source::Camera | Source::PhoneScreen => phone_name_for(selected_phone()),
        Source::VideoFile => {
            let file = video_file_name();
            if file.is_empty() { Source::VideoFile.quit_label() } else { file }
        }
        Source::PcWindow => {
            let title = pc_window_title();
            if title.is_empty() { Source::PcWindow.quit_label() } else { title }
        }
    };
    if let Some(mapping) = idle_mapping() {
        mapping.set_idle(&name);
    }
    #[cfg(target_os = "macos")]
    state(|s| {
        if let Some(ref handle) = s.vcam_handle {
            handle.set_idle(&name);
        }
    });
    if PREVIEW_ACTIVE.load(Ordering::Relaxed) {
        let (w, h) = (640u32, 360u32);
        let mut bgrx = vec![0u8; (w * h * 4) as usize];
        render_placeholder_bgrx(&mut bgrx, w, h, &name);
        ffi::video_frame(PREVIEW_STREAM, w, h, &bgrx);
    }
}

/// Each view owns its request so hiding one cannot turn off another visible
/// preview. Window visibility participates in the QML demand expression.
pub fn set_preview_visible(owner: &str, active: bool) {
    let bit = match owner {
        "home" => HOME_PREVIEW,
        "settings" => SETTINGS_PREVIEW,
        "window" => WINDOW_PREVIEW,
        _ => return,
    };
    set_preview_demand(bit, active);
}

fn set_preview_demand(bit: u32, requested: bool) {
    let active = PREVIEW_DEMAND.set(bit, requested);
    let prev = PREVIEW_ACTIVE.swap(active, Ordering::AcqRel);
    if active && !prev {
        refresh_idle_frame();
    } else if !active {
        let is_streaming = state(|s| matches!(s.phase, Phase::Streaming { .. }));
        if !is_streaming {
            ffi::video_clear(PREVIEW_STREAM);
        }
    }
}

/// Releases the idle preview image and any local-only shared mapping when the
/// main window closes to the tray. An open camera window keeps its pictures.
pub fn release_idle_resources() {
    let window_wants = PREVIEW_DEMAND.clear_pages();
    PREVIEW_ACTIVE.store(window_wants, Ordering::Release);
    let is_streaming = state(|s| {
        let streaming = matches!(s.phase, Phase::Streaming { .. });
        if !streaming && !s.mapping_global {
            s.mapping = None;
        }
        streaming
    });
    if !is_streaming && !window_wants {
        ffi::video_clear(PREVIEW_STREAM);
    }
}

fn current_webcam_start() -> WebcamStart {
    let (w_u16, h_u16) = dimensions(resolution());
    let (w, h) = (u32::from(w_u16), u32::from(h_u16));
    let bitrate = match h {
        2160 => 20_000_000,
        1080 => 8_000_000,
        _ => 4_000_000,
    };
    WebcamStart { width: w, height: h, fps: 30, bitrate, camera: camera().to_owned() }
}

fn current_phone_screen_start() -> MirrorStart {
    let (max_size, bitrate) = match height() {
        // Cap at MAX_HEIGHT (2160) so portrait phone screens fit without cropping.
        2160 => (MAX_HEIGHT, 16_000_000),
        1080 => (1920, 8_000_000),
        _ => (1280, 4_000_000),
    };
    MirrorStart {
        max_size,
        fps: 30,
        bitrate,
        audio: false,
        session: MIRROR_SCREEN,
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
    }
}

#[cfg(not(test))]
fn reconfigure_active_stream() {
    let active_camera = state(|s| match s.phase {
        Phase::Streaming { source: Source::Camera, device: Some(device), .. }
        | Phase::Asking { source: Source::Camera, device: Some(device) } => Some(device),
        _ => None,
    });
    if let (Some(device), Some(node)) = (active_camera, core_host::node()) {
        let options = current_webcam_start();
        core_host::spawn(async move {
            let _ = node.webcam_start(device, options).await;
        });
    }
}

thread_local! {
    /// The flipped or scaled copy of the last frame published on this thread,
    /// kept for the next one: a 1080p frame is 8 MB, and a new buffer each
    /// frame means fresh pages faulted in 30 to 60 times a second.
    static PUBLISH_SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Publishes a top-down BGRX frame into the virtual camera shared mapping
/// (scaling down if larger than `MAX_WIDTH × MAX_HEIGHT`, mirroring horizontally
/// if `mirror()` is on) and into the in-app preview `VideoView` when visible.
fn publish_bgrx_frame(label: &str, width: u32, height: u32, time_us: u64, bgrx: &[u8]) {
    PUBLISH_SCRATCH
        .with_borrow_mut(|scratch| publish_bgrx_frame_with(label, width, height, time_us, bgrx, scratch));
}

fn publish_bgrx_frame_with(
    label: &str,
    width: u32,
    height: u32,
    time_us: u64,
    bgrx: &[u8],
    scratch: &mut Vec<u8>,
) {
    if width == 0 || height == 0 || bgrx.len() < (width as usize) * (height as usize) * 4 {
        return;
    }
    let flip = mirror();
    scratch.clear();
    let (out_w, out_h, slice): (u32, u32, &[u8]) = if width > MAX_WIDTH || height > MAX_HEIGHT {
        let (sw, sh) = webcam_sources::scale_bgrx_fit(bgrx, width, height, MAX_WIDTH, MAX_HEIGHT, scratch);
        if sw == 0 || sh == 0 {
            return;
        }
        if flip {
            mirror_bgrx_in_place(scratch, sw, sh);
        }
        (sw, sh, scratch.as_slice())
    } else if flip {
        scratch.extend_from_slice(&bgrx[..(width as usize) * (height as usize) * 4]);
        mirror_bgrx_in_place(scratch, width, height);
        (width, height, scratch.as_slice())
    } else {
        (width, height, &bgrx[..(width as usize) * (height as usize) * 4])
    };

    if let Some(ref map) = mapping() {
        map.write_frame(label, out_w, out_h, time_us, slice, false);
    }
    #[cfg(target_os = "macos")]
    state(|s| {
        if let Some(ref handle) = s.vcam_handle {
            handle.write_frame(label, out_w, out_h, time_us, slice, false, vcam::Picture::Whole);
        }
    });
    if PREVIEW_ACTIVE.load(Ordering::Relaxed) {
        ffi::video_frame(PREVIEW_STREAM, out_w, out_h, slice);
    }
}

/// What the phone was asked for and must be told to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RemoteStop {
    Camera(DeviceId),
    /// The screen share the webcam asked for itself (no mirror window).
    Screen(DeviceId),
}

impl RemoteStop {
    async fn send(self, node: &nectarlink_core::Node) {
        match self {
            RemoteStop::Camera(device) => node.webcam_stop(device).await,
            RemoteStop::Screen(device) => node.mirror_stop(device, MIRROR_SCREEN).await,
        }
    }
}

/// Ends the session in `s` (back to idle) and returns what still has to be
/// stopped: the phone's side and a local source's worker.
fn take_active(s: &mut State) -> (Option<RemoteStop>, Option<Arc<StopSignal>>) {
    let remote = match s.phase {
        Phase::Asking { source: Source::Camera, device: Some(device) }
        | Phase::Streaming { source: Source::Camera, device: Some(device), .. } => {
            Some(RemoteStop::Camera(device))
        }
        Phase::Asking { source: Source::PhoneScreen, device: Some(device) }
        | Phase::Streaming { source: Source::PhoneScreen, device: Some(device), .. }
            if s.owns_mirror =>
        {
            Some(RemoteStop::Screen(device))
        }
        _ => None,
    };
    s.phase = Phase::Idle;
    s.owns_mirror = false;
    sync_mirror_tap(s);
    (remote, s.local_stop.take())
}

/// Tells the phone to stop, on its own (nothing waits for it).
fn spawn_remote_stop(remote: Option<RemoteStop>) {
    if let (Some(remote), Some(node)) = (remote, core_host::node()) {
        core_host::spawn(async move { remote.send(&node).await });
    }
}

/// Starts the webcam using the currently selected source (for phone sources,
/// targeting `device` or [`selected_phone`]). Started for a named phone (its
/// Home card, the camera window, the command palette or the local API) while
/// a PC source is chosen, it uses that phone's camera.
pub fn start(device: Option<DeviceId>) {
    let source = match effective_source() {
        chosen if device.is_some() && !chosen.uses_phone() => Source::Camera,
        chosen => chosen,
    };
    let target = if source.uses_phone() { device.or_else(selected_phone) } else { None };
    // Already running from there: the camera asks again with the current
    // options, as it always did; the phone's screen keeps going.
    let running = target.is_some()
        && state(|s| {
            matches!(
                s.phase,
                Phase::Asking { source: src, device: d } | Phase::Streaming { source: src, device: d, .. }
                    if src == source && d == target
            )
        });
    if running {
        if source == Source::Camera {
            start_phone_camera(target, None);
        }
        return;
    }
    let (remote, local) = state(take_active);
    if let Some(sig) = local {
        sig.stop();
    }
    match source {
        // The phone hears the old stop before the new start.
        Source::Camera => start_phone_camera(target, remote),
        Source::PhoneScreen => start_phone_screen(target, remote),
        Source::VideoFile => {
            spawn_remote_stop(remote);
            // Never chosen off Windows: `Source::resolve` falls back to the camera.
            #[cfg(windows)]
            start_video_file();
        }
        Source::PcWindow => {
            spawn_remote_stop(remote);
            start_pc_window();
        }
    }
}

fn start_phone_camera(device: Option<DeviceId>, before: Option<RemoteStop>) {
    let Some(device) = device else {
        spawn_remote_stop(before);
        return;
    };
    set_selected_phone(device);
    state(|s| {
        s.phase = Phase::Asking { source: Source::Camera, device: Some(device) };
        s.owns_mirror = false;
        sync_mirror_tap(s);
    });
    core_host::host().hub.changed(Changes::WEBCAM);

    let Some(node) = core_host::node() else { return };
    let options = current_webcam_start();
    core_host::spawn(async move {
        if let Some(stop) = before {
            stop.send(&node).await;
        }
        if let Err(e) = node.webcam_start(device, options).await {
            let reason = match e {
                Error::Denied => tr!("Webcam", "Webcam is turned off for this phone."),
                Error::Unsupported if crate::bridge::app::on_bluetooth(device) => {
                    crate::bridge::app::needs_network()
                }
                Error::Unsupported => tr!(
                    "Webcam",
                    "This phone's app doesn't support Webcam yet. Update NectarLink on the phone."
                ),
                Error::Offline | Error::NotPaired => tr!("Webcam", "The phone isn't connected."),
                e => describe(&e),
            };
            state(|s| {
                if matches!(s.phase, Phase::Asking { source: Source::Camera, device: Some(d) } if d == device)
                {
                    s.phase = Phase::Ended { reason };
                    sync_mirror_tap(s);
                }
            });
            refresh_idle_frame();
            core_host::host().hub.changed(Changes::WEBCAM);
        }
    });
}

fn start_phone_screen(device: Option<DeviceId>, before: Option<RemoteStop>) {
    let Some(device) = device else {
        spawn_remote_stop(before);
        return;
    };
    set_selected_phone(device);
    if !phone_screen_supported_for(Some(device)) {
        spawn_remote_stop(before);
        state(|s| {
            s.phase = Phase::Ended {
                reason: tr!(
                    "Webcam",
                    "To use this phone's screen as a webcam, turn on Screen mirroring and Webcam for it."
                ),
            };
            sync_mirror_tap(s);
        });
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
        return;
    }

    // Reuse an already-open mirror window for this phone's screen instead of
    // starting a second stream or prompting the phone again.
    if crate::mirror::is_showing_screen(device) {
        spawn_remote_stop(before);
        state(|s| {
            s.phase = Phase::Asking { source: Source::PhoneScreen, device: Some(device) };
            s.owns_mirror = false;
            sync_mirror_tap(s);
        });
        if let Some((w, h, bgrx)) = crate::mirror::latest_screen_frame(device) {
            feed_mirror_frame(device, w, h, 30, 0, &bgrx);
        } else {
            core_host::host().hub.changed(Changes::WEBCAM);
        }
        return;
    }

    state(|s| {
        s.phase = Phase::Asking { source: Source::PhoneScreen, device: Some(device) };
        s.owns_mirror = true;
        sync_mirror_tap(s);
    });
    core_host::host().hub.changed(Changes::WEBCAM);

    let Some(node) = core_host::node() else { return };
    let options = current_phone_screen_start();
    // The phone's sound on its own shares the same session: it ends first (#893).
    let sound_stop = crate::phone_sound::stop_before_screen(device);
    core_host::spawn(async move {
        if let Some(stop) = before {
            stop.send(&node).await;
        }
        if let Some(stop) = sound_stop {
            stop.await;
        }
        if let Err(e) = node.mirror_start(device, options).await {
            let reason = match e {
                Error::Denied => tr!("Webcam", "Screen mirroring is turned off for this phone."),
                Error::PhoneAway => tr!(
                    "Webcam",
                    "%1 is away from this PC. Bring it closer to use its screen.",
                    phone_name_for(Some(device))
                ),
                Error::Unsupported if crate::bridge::app::on_bluetooth(device) => {
                    crate::bridge::app::needs_network()
                }
                Error::Unsupported => {
                    tr!("Webcam", "This phone can't share its screen. Update NectarLink on the phone.")
                }
                Error::Offline | Error::NotPaired => tr!("Webcam", "The phone isn't connected."),
                e => describe(&e),
            };
            state(|s| {
                if matches!(
                    s.phase,
                    Phase::Asking { source: Source::PhoneScreen, device: Some(d) } if d == device
                ) {
                    s.phase = Phase::Ended { reason };
                    s.owns_mirror = false;
                    sync_mirror_tap(s);
                }
            });
            refresh_idle_frame();
            core_host::host().hub.changed(Changes::WEBCAM);
        }
    });
}

/// Where a local source's worker hands each frame: `(width, height, fps, time_us, bgrx)`.
type FrameSink = Box<dyn FnMut(u32, u32, u32, u64, &[u8])>;

fn start_local_worker<F>(source: Source, label: String, worker: F)
where
    F: FnOnce(Arc<StopSignal>, FrameSink) -> Result<(), String> + Send + 'static,
{
    let stop = StopSignal::new();
    let gen_id = NEXT_LOCAL_GEN.fetch_add(1, Ordering::Relaxed);
    state(|s| {
        s.phase = Phase::Asking { source, device: None };
        s.owns_mirror = false;
        s.local_stop = Some(stop.clone());
        s.local_gen = gen_id;
        sync_mirror_tap(s);
    });
    core_host::host().hub.changed(Changes::WEBCAM);

    let spawned = std::thread::Builder::new().name("webcam-source".into()).spawn(move || {
        let mut last_size = (0u32, 0u32, 0u32);
        let label_for_cb = label.clone();
        let cb: FrameSink = Box::new(move |w: u32, h: u32, fps: u32, time_us: u64, bgrx: &[u8]| {
            if (w, h, fps) != last_size {
                last_size = (w, h, fps);
                let updated = state(|s| {
                    if s.local_gen == gen_id {
                        s.phase = Phase::Streaming { source, device: None, width: w, height: h, fps };
                        true
                    } else {
                        false
                    }
                });
                if updated {
                    core_host::host().hub.changed(Changes::WEBCAM);
                }
            }
            publish_bgrx_frame(&label_for_cb, w, h, time_us, bgrx);
        });
        let result = worker(stop.clone(), cb);
        let stopped_by_user = stop.is_stopped();
        let changed = state(|s| {
            if s.local_gen != gen_id {
                return false;
            }
            s.local_stop = None;
            s.phase = match result {
                Err(reason) if !stopped_by_user => Phase::Ended { reason },
                _ => Phase::Idle,
            };
            sync_mirror_tap(s);
            true
        });
        if changed {
            refresh_idle_frame();
            core_host::host().hub.changed(Changes::WEBCAM);
        }
    });

    if let Err(e) = spawned {
        tracing::error!(error = %e, "couldn't start webcam source thread");
        state(|s| {
            if s.local_gen == gen_id {
                s.local_stop = None;
                s.phase = Phase::Ended { reason: tr!("Webcam", "Couldn't start that webcam source.") };
                sync_mirror_tap(s);
            }
        });
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
    }
}

#[cfg(windows)]
fn start_video_file() {
    let Some(path_str) = video_file() else {
        state(|s| {
            s.phase =
                Phase::Ended { reason: tr!("Webcam", "Choose a video file before starting the webcam.") };
        });
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
        return;
    };
    let path = PathBuf::from(&path_str);
    let label = video_file_name();
    start_local_worker(Source::VideoFile, label, move |stop, mut on_frame| {
        webcam_sources::run_video_file(&path, &stop, current_target_dims, |w, h, fps, ts, bgrx| {
            on_frame(w, h, fps, ts, bgrx);
        })
    });
}

fn start_pc_window() {
    let id = pc_window_id();
    if id.is_empty() {
        state(|s| {
            s.phase = Phase::Ended { reason: tr!("Webcam", "Choose a window before starting the webcam.") };
        });
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
        return;
    }
    let label = pc_window_title();
    start_local_worker(Source::PcWindow, label, move |stop, mut on_frame| {
        webcam_sources::run_pc_window(&id, &stop, current_target_dims, |w, h, fps, ts, bgrx| {
            on_frame(w, h, fps, ts, bgrx);
        })
    });
}

/// Stops the active or pending webcam stream.
pub fn stop() {
    let (remote, local) = state(take_active);
    if let Some(sig) = local {
        sig.stop();
    }
    spawn_remote_stop(remote);
    refresh_idle_frame();
    core_host::host().hub.changed(Changes::WEBCAM);
}

/// The phone's camera stream started: a local source's worker or the
/// webcam's own share of the phone's screen ends, so only one feeds the camera.
fn yield_to_camera(s: &mut State) -> (Option<RemoteStop>, Option<Arc<StopSignal>>) {
    let screen = match s.phase {
        Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
        | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
            if s.owns_mirror =>
        {
            Some(RemoteStop::Screen(d))
        }
        _ => None,
    };
    s.owns_mirror = false;
    (screen, s.local_stop.take())
}

pub fn on_event(event: &NodeEvent) {
    match event {
        NodeEvent::Webcam { device, on: true } => {
            let (screen, local_stop) = state(|s| {
                s.preferred_phone = Some(*device);
                let yielded = yield_to_camera(s);
                if !matches!(
                    s.phase,
                    Phase::Streaming { source: Source::Camera, device: Some(d), .. } if d == *device
                ) {
                    s.phase = Phase::Streaming {
                        source: Source::Camera,
                        device: Some(*device),
                        width: 1280,
                        height: 720,
                        fps: 30,
                    };
                }
                sync_mirror_tap(s);
                yielded
            });
            if let Some(sig) = local_stop {
                sig.stop();
            }
            spawn_remote_stop(screen);
            core_host::host().hub.changed(Changes::WEBCAM);
        }
        NodeEvent::Webcam { device, on: false } => {
            let changed = state(|s| {
                if matches!(
                    s.phase,
                    Phase::Asking { source: Source::Camera, device: Some(d) }
                        | Phase::Streaming { source: Source::Camera, device: Some(d), .. }
                        if d == *device
                ) {
                    s.phase = Phase::Idle;
                    sync_mirror_tap(s);
                    true
                } else {
                    false
                }
            });
            if changed {
                refresh_idle_frame();
                core_host::host().hub.changed(Changes::WEBCAM);
            }
        }
        // The phone stopped sharing its screen, or never started (its user
        // said no). A share the webcam asked for ends with it; one it took
        // from a mirror window ends once that window has (not while the
        // window is asking again, as after a restart).
        NodeEvent::Mirroring { device, session, on: false } if *session == MIRROR_SCREEN => {
            let window_open = crate::mirror::is_showing_screen(*device);
            let changed = state(|s| {
                let ends = matches!(
                    s.phase,
                    Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                        | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                        if d == *device
                ) && (s.owns_mirror || !window_open);
                if ends {
                    s.phase = Phase::Idle;
                    s.owns_mirror = false;
                    sync_mirror_tap(s);
                }
                ends
            });
            if changed {
                refresh_idle_frame();
                core_host::host().hub.changed(Changes::WEBCAM);
            }
        }
        NodeEvent::MirrorEnded { device, session, reason } if *session == MIRROR_SCREEN => {
            let changed = state(|s| {
                if matches!(
                    s.phase,
                    Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                        | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                        if d == *device
                ) {
                    s.phase = match reason.trim() {
                        "" => Phase::Idle,
                        r => Phase::Ended { reason: r.to_owned() },
                    };
                    s.owns_mirror = false;
                    sync_mirror_tap(s);
                    true
                } else {
                    false
                }
            });
            if changed {
                refresh_idle_frame();
                core_host::host().hub.changed(Changes::WEBCAM);
            }
        }
        NodeEvent::LinkChanged { device, link: nectarlink_core::LinkState::Offline { .. } }
        | NodeEvent::DeviceRemoved(device) => {
            let changed = state(|s| {
                if matches!(
                    s.phase,
                    Phase::Asking { device: Some(d), .. } | Phase::Streaming { device: Some(d), .. }
                        if d == *device
                ) {
                    s.phase = Phase::Idle;
                    s.owns_mirror = false;
                    sync_mirror_tap(s);
                    true
                } else {
                    false
                }
            });
            // A removed phone also changes the idle picture's name.
            if changed || matches!(event, NodeEvent::DeviceRemoved(_)) {
                refresh_idle_frame();
                core_host::host().hub.changed(Changes::WEBCAM);
            }
        }
        NodeEvent::DeviceAdded(_) | NodeEvent::PeerInfoChanged { .. } => {
            refresh_idle_frame();
            core_host::host().hub.changed(Changes::WEBCAM);
        }
        _ => {}
    }
}

/// Fast check called by `mirror::decode` to know whether decoded frames of
/// `device`'s screen should also be fed into the virtual camera.
pub fn wants_mirror_frames(device: DeviceId) -> bool {
    if !MIRROR_TAP_ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    state(|s| {
        !s.owns_mirror
            && matches!(
                s.phase,
                Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                    | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                    if d == device
            )
    })
}

/// Receives a decoded BGRX frame from an already-open phone screen mirror
/// window and publishes it to the virtual camera and webcam preview.
pub fn feed_mirror_frame(device: DeviceId, width: u32, height: u32, fps: u32, time_us: u64, bgrx: &[u8]) {
    let changed = state(|s| {
        let active_for_device = matches!(
            s.phase,
            Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                if d == device
        );
        if !active_for_device {
            return None;
        }
        let next = Phase::Streaming { source: Source::PhoneScreen, device: Some(device), width, height, fps };
        let phase_changed = s.phase != next;
        s.phase = next;
        Some(phase_changed)
    });
    let Some(phase_changed) = changed else { return };
    if phase_changed {
        core_host::host().hub.changed(Changes::WEBCAM);
    }
    let phone_name = phone_name_for(Some(device));
    publish_bgrx_frame(&phone_name, width, height, time_us, bgrx);
}

/// Called by `mirror::start` when a mirror window opens for `device`'s
/// screen. True when the webcam was sharing that screen itself: it lets go
/// (the window stops that share and asks again) and takes the window's
/// pictures from then on.
pub fn release_screen(device: DeviceId) -> bool {
    let released = state(|s| {
        let owned = s.owns_mirror
            && matches!(
                s.phase,
                Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                    | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                    if d == device
            );
        if owned {
            s.owns_mirror = false;
            s.phase = Phase::Asking { source: Source::PhoneScreen, device: Some(device) };
            sync_mirror_tap(s);
        }
        owned
    });
    if released {
        core_host::host().hub.changed(Changes::WEBCAM);
    }
    released
}

/// Called when a phone's screen mirror window stream ends; ends a webcam
/// session that was tapping that mirror window, unless the window is asking
/// for the screen again (a restart).
pub fn on_mirror_stream_ended(device: DeviceId) {
    if crate::mirror::is_showing_screen(device) {
        return;
    }
    let changed = state(|s| {
        if !s.owns_mirror
            && matches!(
                s.phase,
                Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                    | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                    if d == device
            )
        {
            s.phase = Phase::Idle;
            sync_mirror_tap(s);
            true
        } else {
            false
        }
    });
    if changed {
        refresh_idle_frame();
        core_host::host().hub.changed(Changes::WEBCAM);
    }
}

/// Returns a [`MirrorSink`] when webcam started a background phone-screen
/// stream (`Source::PhoneScreen` with no open mirror window).
pub fn mirror_sink(device: &DeviceId) -> Option<Arc<dyn MirrorSink>> {
    let wants = state(|s| {
        s.owns_mirror
            && matches!(
                s.phase,
                Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                    | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                    if d == *device
            )
    });
    wants.then(|| Arc::new(PhoneScreenSink::new(*device)) as Arc<dyn MirrorSink>)
}

/// Returns a [`WebcamSink`] for an incoming `"webcam"` stream from `device`.
pub fn sink(device: &DeviceId) -> Option<Arc<dyn WebcamSink>> {
    Some(Arc::new(Sink::new(*device)))
}

enum Item {
    Config(WebcamConfig),
    Packet { keyframe: bool, time_us: u64, data: Vec<u8> },
    Ended,
}

struct Video {
    queue: SyncSender<Item>,
    waiting: Arc<AtomicUsize>,
}

struct Sink {
    device: DeviceId,
    video: OnceLock<Video>,
}

impl Sink {
    fn new(device: DeviceId) -> Self {
        Self { device, video: OnceLock::new() }
    }

    fn keyframe_please(&self) {
        let device = self.device;
        if let Some(node) = core_host::node() {
            core_host::spawn(async move { node.webcam_keyframe(device).await });
        }
    }
}

struct PhoneScreenSink {
    device: DeviceId,
    video: OnceLock<Video>,
}

impl PhoneScreenSink {
    fn new(device: DeviceId) -> Self {
        Self { device, video: OnceLock::new() }
    }

    fn keyframe_please(&self) {
        let device = self.device;
        if let Some(node) = core_host::node() {
            core_host::spawn(async move { node.mirror_keyframe(device, MIRROR_SCREEN).await });
        }
    }
}

impl Video {
    fn start(device: DeviceId, source: Source) -> Self {
        let (queue, items) = sync_channel(BACKLOG);
        let waiting = Arc::new(AtomicUsize::new(0));
        let counter = waiting.clone();
        let started = std::thread::Builder::new()
            .name("webcam-decoder".into())
            .spawn(move || decode(device, source, &items, &counter));
        if let Err(e) = started {
            tracing::error!(error = %e, "can't start the webcam decoder");
        }
        Self { queue, waiting }
    }
}

impl WebcamSink for Sink {
    fn config(&self, config: WebcamConfig) {
        follow_stream(config.width, config.height);
        UHD.store(config.max_height >= 2160, Ordering::Relaxed);
        let starting = state(|s| {
            !matches!(
                s.phase,
                Phase::Streaming { source: Source::Camera, device: Some(device), .. } if device == self.device
            )
        });
        if starting {
            torch_on_start(self.device);
        }
        let (screen, local_stop) = state(|s| {
            s.preferred_phone = Some(self.device);
            let yielded = yield_to_camera(s);
            s.phase = Phase::Streaming {
                source: Source::Camera,
                device: Some(self.device),
                width: config.width,
                height: config.height,
                fps: config.fps,
            };
            sync_mirror_tap(s);
            yielded
        });
        if let Some(sig) = local_stop {
            sig.stop();
        }
        spawn_remote_stop(screen);
        core_host::host().hub.changed(Changes::WEBCAM);
        let video = self.video.get_or_init(|| Video::start(self.device, Source::Camera));
        let _ = video.queue.send(Item::Config(config));
    }

    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>) {
        let Some(video) = self.video.get() else { return };
        // Count before publishing: the receiver may consume immediately.
        video.waiting.fetch_add(1, Ordering::AcqRel);
        match video.queue.try_send(Item::Packet { keyframe, time_us, data }) {
            Ok(()) => {}
            Err(TrySendError::Disconnected(_)) => {
                video.waiting.fetch_sub(1, Ordering::AcqRel);
            }
            Err(TrySendError::Full(_)) => {
                video.waiting.fetch_sub(1, Ordering::AcqRel);
                self.keyframe_please();
            }
        }
    }

    fn ended(&self) {
        if let Some(video) = self.video.get() {
            let _ = video.queue.send(Item::Ended);
        }
    }
}

impl MirrorSink for PhoneScreenSink {
    fn config(&self, config: MirrorConfig) {
        let wc = WebcamConfig {
            codec: config.codec,
            width: config.width,
            height: config.height,
            camera: "back".into(),
            fps: 30,
            max_height: 2160,
            picture: None,
        };
        // Only while the webcam still wants this share: a format that comes
        // in after it stopped, or let a mirror window have it, starts nothing.
        let wanted = state(|s| {
            let wanted = s.owns_mirror
                && matches!(
                    s.phase,
                    Phase::Asking { source: Source::PhoneScreen, device: Some(d) }
                        | Phase::Streaming { source: Source::PhoneScreen, device: Some(d), .. }
                        if d == self.device
                );
            if wanted {
                s.phase = Phase::Streaming {
                    source: Source::PhoneScreen,
                    device: Some(self.device),
                    width: wc.width,
                    height: wc.height,
                    fps: wc.fps,
                };
                sync_mirror_tap(s);
            }
            wanted
        });
        if !wanted {
            return;
        }
        core_host::host().hub.changed(Changes::WEBCAM);
        let video = self.video.get_or_init(|| Video::start(self.device, Source::PhoneScreen));
        let _ = video.queue.send(Item::Config(wc));
    }

    fn packet(&self, keyframe: bool, time_us: u64, data: Vec<u8>) {
        let Some(video) = self.video.get() else { return };
        video.waiting.fetch_add(1, Ordering::AcqRel);
        match video.queue.try_send(Item::Packet { keyframe, time_us, data }) {
            Ok(()) => {}
            Err(TrySendError::Disconnected(_)) => {
                video.waiting.fetch_sub(1, Ordering::AcqRel);
            }
            Err(TrySendError::Full(_)) => {
                video.waiting.fetch_sub(1, Ordering::AcqRel);
                self.keyframe_please();
            }
        }
    }

    fn ended(&self) {
        if let Some(video) = self.video.get() {
            let _ = video.queue.send(Item::Ended);
        }
    }
}

fn mirror_bgrx_in_place(bgrx: &mut [u8], width: u32, height: u32) {
    let row_bytes = (width as usize) * 4;
    for y in 0..height as usize {
        let row = &mut bgrx[y * row_bytes..(y + 1) * row_bytes];
        for x in 0..(width as usize) / 2 {
            let l = x * 4;
            let r = (width as usize - 1 - x) * 4;
            for c in 0..4 {
                row.swap(l + c, r + c);
            }
        }
    }
}

#[cfg(windows)]
static HEVC_SUPPORTED: OnceLock<bool> = OnceLock::new();

#[cfg(windows)]
pub fn supports_hevc() -> bool {
    HEVC_SUPPORTED.get().copied().unwrap_or(false)
}

#[cfg(windows)]
pub fn probe_hevc() -> bool {
    *HEVC_SUPPORTED.get_or_init(|| {
        let supported = crate::platform::h264::Decoder::supports_hardware("h265");
        tracing::info!(supported, "HEVC decoder probe");
        supported
    })
}

fn decode(device: DeviceId, source: Source, items: &Receiver<Item>, waiting: &AtomicUsize) {
    let mut decoder = match Decoder::new_gpu("h264") {
        Ok(decoder) => decoder,
        Err(e) => {
            tracing::error!(error = %e, "no H.264 decoder for webcam");
            state(|s| {
                s.phase = Phase::Ended {
                    reason: crate::i18n::tr!("Webcam", "This PC can't decode the phone's camera video."),
                };
                s.owns_mirror = false;
                sync_mirror_tap(s);
            });
            refresh_idle_frame();
            core_host::host().hub.changed(Changes::WEBCAM);
            return;
        }
    };
    tracing::info!(gpu = decoder.gpu_known(), source = source.as_str(), "webcam decoder ready");
    let keyframe_please = || {
        if let Some(node) = core_host::node() {
            core_host::spawn(async move {
                match source {
                    Source::PhoneScreen => node.mirror_keyframe(device, MIRROR_SCREEN).await,
                    _ => node.webcam_keyframe(device).await,
                }
            });
        }
    };
    let phone_name = phone_name_for(Some(device));
    let mut size = (0u32, 0u32);
    // Where the phone put the picture inside its frame, when it fits it between bars.
    #[cfg(target_os = "macos")]
    let mut picture_box: Option<WebcamPicture> = None;
    let mut need_keyframe = true;
    let mut local_mapping = mapping();
    let mut last_mapping_check = Instant::now();
    let mut scaled_buf = Vec::new();
    #[cfg(windows)]
    let mut gpu_publisher = nectarlink_vcam::gpu::GpuPublisher::new();
    #[cfg(windows)]
    gpu_publisher.set_channel(camera_channel());
    #[cfg(windows)]
    let mut last_channel_check = Instant::now();
    #[cfg(windows)]
    let mut shared_transport = false;

    while let Ok(item) = items.recv() {
        match item {
            Item::Config(config) => {
                if decoder.codec() != config.codec {
                    match Decoder::new_gpu(&config.codec) {
                        Ok(next) => {
                            decoder = next;
                            tracing::info!(codec = %config.codec, gpu = decoder.gpu_known(), "webcam decoder changed");
                        }
                        Err(error) => {
                            tracing::error!(codec = %config.codec, %error, "negotiated webcam decoder unavailable");
                            break;
                        }
                    }
                }
                if size != (0, 0) && size != (config.width, config.height) {
                    decoder.flush();
                }
                size = (config.width, config.height);
                #[cfg(target_os = "macos")]
                {
                    picture_box = config.picture;
                }
                need_keyframe = true;
            }
            Item::Packet { keyframe, time_us, data } => {
                let behind = waiting.fetch_sub(1, Ordering::AcqRel) > 1;
                if need_keyframe && !keyframe {
                    continue;
                }
                need_keyframe = false;
                #[cfg(windows)]
                let decoded = decoder.decode_frames(&data, time_us);
                #[cfg(not(windows))]
                let decoded = decoder.decode(&data, time_us);
                let pictures = match decoded {
                    Ok(pictures) => pictures,
                    Err(e) => {
                        tracing::debug!(error = %e, "webcam packet didn't decode");
                        decoder.flush();
                        need_keyframe = true;
                        keyframe_please();
                        continue;
                    }
                };
                if let (Some(picture), false) = (pictures.last(), behind) {
                    let (w, h) = if size.0 > 0 { size } else { (picture.width, picture.height) };
                    let (src_w, src_h) = (w.min(picture.width), h.min(picture.height));
                    if src_w == 0 || src_h == 0 {
                        continue;
                    }
                    let flip = mirror();
                    let fits_vcam = src_w <= MAX_WIDTH && src_h <= MAX_HEIGHT;
                    let preview = PREVIEW_ACTIVE.load(Ordering::Relaxed);
                    #[cfg(not(windows))]
                    let published = false;
                    // Follow the camera if it's set up or removed mid-stream.
                    #[cfg(windows)]
                    if last_channel_check.elapsed() >= Duration::from_secs(1) {
                        gpu_publisher.set_channel(camera_channel());
                        last_channel_check = Instant::now();
                    }
                    #[cfg(windows)]
                    let published = if !flip && fits_vcam {
                        match picture.gpu_surface() {
                            Ok(Some((texture, index))) => match gpu_publisher.publish(
                                &texture,
                                index,
                                &picture.sample,
                                (src_w, src_h),
                                picture.colors.bt601,
                                picture.colors.full_range,
                            ) {
                                Ok(published) => published,
                                Err(error) => {
                                    tracing::warn!(%error,"GPU webcam sharing unavailable; using CPU frames");
                                    gpu_publisher.disable();
                                    false
                                }
                            },
                            _ => false,
                        }
                    } else {
                        false
                    };
                    #[cfg(windows)]
                    if shared_transport != published {
                        tracing::info!(shared_textures = published, "webcam transport changed");
                        shared_transport = published;
                    }
                    if published && !preview {
                        continue;
                    }
                    #[cfg(windows)]
                    let cpu_picture = match decoder.read_frame(picture) {
                        Ok(picture) => picture,
                        Err(error) => {
                            tracing::warn!(%error,"webcam frame readback failed");
                            need_keyframe = true;
                            keyframe_please();
                            continue;
                        }
                    };
                    #[cfg(windows)]
                    let picture = &cpu_picture;
                    let mut bgrx = to_bgrx(picture, w, h);
                    let (out_w, out_h, out_slice): (u32, u32, &[u8]) = if !fits_vcam {
                        let (sw, sh) = webcam_sources::scale_bgrx_fit(
                            &bgrx,
                            src_w,
                            src_h,
                            MAX_WIDTH,
                            MAX_HEIGHT,
                            &mut scaled_buf,
                        );
                        if sw == 0 || sh == 0 {
                            continue;
                        }
                        if flip {
                            mirror_bgrx_in_place(&mut scaled_buf, sw, sh);
                        }
                        (sw, sh, &scaled_buf)
                    } else {
                        if flip {
                            mirror_bgrx_in_place(&mut bgrx, src_w, src_h);
                        }
                        (src_w, src_h, &bgrx)
                    };
                    // Look again each second: the camera's own mapping appears
                    // once an app opens the camera, and a new camera has a new one.
                    if last_mapping_check.elapsed() >= Duration::from_secs(1) {
                        local_mapping = mapping();
                        last_mapping_check = Instant::now();
                    }
                    if !published && let Some(ref map) = local_mapping {
                        // Already flipped in place if `flip` is true, so pass `false` here.
                        map.write_frame(&phone_name, out_w, out_h, time_us, out_slice, false);
                    }
                    #[cfg(target_os = "macos")]
                    if !published {
                        // The frame was mirrored whole, so the picture's box moved with it.
                        // Only the phone's camera is letterboxed by the phone: a
                        // screen is shown whole, and an older phone's camera gets
                        // its bars looked for.
                        let crop = if source != Source::Camera {
                            vcam::Picture::Whole
                        } else {
                            picture_box.filter(|p| fits_vcam && p.fits(out_w, out_h)).map_or(
                                vcam::Picture::FindBars,
                                |p| {
                                    vcam::Picture::Boxed(if flip {
                                        WebcamPicture { x: out_w - p.x - p.width, ..p }
                                    } else {
                                        p
                                    })
                                },
                            )
                        };
                        state(|s| {
                            if let Some(ref handle) = s.vcam_handle {
                                handle.write_frame(
                                    &phone_name,
                                    out_w,
                                    out_h,
                                    time_us,
                                    out_slice,
                                    false,
                                    crop,
                                );
                            }
                        });
                    }
                    // Publish the CPU fallback before deselecting the previous
                    // GPU frame so a transport switch cannot expose an idle gap.
                    #[cfg(windows)]
                    if !published {
                        gpu_publisher.idle();
                    }
                    if preview {
                        ffi::video_frame(PREVIEW_STREAM, out_w, out_h, out_slice);
                    }
                }
            }
            Item::Ended => break,
        }
    }

    #[cfg(windows)]
    drop(gpu_publisher);
    state(|s| {
        // A share of the phone's screen handed to a mirror window goes on
        // with that window's pictures.
        if matches!(
            s.phase,
            Phase::Streaming { source: cur_src, device: Some(d), .. } if cur_src == source && d == device
        ) && (source != Source::PhoneScreen || s.owns_mirror)
        {
            s.phase = Phase::Idle;
            s.owns_mirror = false;
            sync_mirror_tap(s);
        }
    });
    refresh_idle_frame();
    core_host::host().hub.changed(Changes::WEBCAM);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_numbered_camera_copies_indicate_an_update() {
        assert!(previous_camera_file("nectarlink_vcam.dll.12.old"));
        assert!(!previous_camera_file("nectarlink_vcam.dll"));
        assert!(!previous_camera_file("nectarlink_vcam.dll.backup.old"));
        assert!(!previous_camera_file("other.dll.1.old"));
    }

    #[test]
    fn hiding_one_preview_does_not_disable_another_visible_view() {
        let requests = PreviewRequests(AtomicU32::new(0));
        assert!(requests.set(HOME_PREVIEW, true));
        assert!(requests.set(SETTINGS_PREVIEW, true));
        assert!(requests.set(HOME_PREVIEW, false));
        assert!(!requests.set(SETTINGS_PREVIEW, false));
        assert!(requests.set(HOME_PREVIEW, true));
        assert!(!requests.clear_pages());
        assert!(!requests.set(SETTINGS_PREVIEW, false));
    }

    #[test]
    fn the_camera_window_keeps_its_pictures_when_the_main_window_closes() {
        let requests = PreviewRequests(AtomicU32::new(0));
        assert!(requests.set(HOME_PREVIEW, true));
        assert!(requests.set(WINDOW_PREVIEW, true));
        assert!(requests.clear_pages());
        // Home's request went with the main window; the window's stays.
        assert!(!requests.set(WINDOW_PREVIEW, false));
        assert!(requests.set(SETTINGS_PREVIEW, true));
        assert!(requests.set(WINDOW_PREVIEW, true));
        assert!(requests.set(SETTINGS_PREVIEW, false));
        assert!(!requests.set(WINDOW_PREVIEW, false));
    }

    #[test]
    fn maps_720_1080_and_2160_4k_dimensions() {
        assert_eq!(dimensions("720"), (1280, 720));
        assert_eq!(dimensions("1080"), (1920, 1080));
        assert_eq!(dimensions("2160"), (3840, 2160));
        assert_eq!(dimensions("4k"), (3840, 2160));
        assert_eq!(dimensions("4K"), (3840, 2160));
        assert_eq!(dimensions("unknown"), (1280, 720));
    }

    #[test]
    fn the_resolution_comes_from_the_short_side() {
        assert_eq!(resolution_of(1280, 720), 720);
        assert_eq!(resolution_of(1920, 1080), 1080);
        assert_eq!(resolution_of(1080, 1920), 1080);
        assert_eq!(resolution_of(3840, 2160), 2160);
        assert_eq!(resolution_of(2160, 3840), 2160);
        // Encoders round to their block size.
        assert_eq!(resolution_of(1920, 1088), 1080);
    }

    #[test]
    fn selects_and_validates_720_1080_and_2160_resolutions() {
        set_resolution("720");
        assert_eq!(height(), 720);
        assert_eq!(resolution(), "720");

        set_resolution("1080");
        assert_eq!(height(), 1080);
        assert_eq!(resolution(), "1080");

        set_resolution("2160");
        assert_eq!(height(), 2160);
        assert_eq!(resolution(), "2160");

        // Invalid resolution string leaves selection unchanged.
        set_resolution("9999");
        assert_eq!(height(), 2160);
        assert_eq!(resolution(), "2160");

        set_height(720);
        assert_eq!(height(), 720);
    }

    #[test]
    fn source_parse_and_capability_gating() {
        assert_eq!(Source::parse("camera"), Source::Camera);
        assert_eq!(Source::parse("screen"), Source::PhoneScreen);
        assert_eq!(Source::parse("phone_screen"), Source::PhoneScreen);
        let file = if cfg!(windows) { Source::VideoFile } else { Source::Camera };
        assert_eq!(Source::parse("file"), file);
        assert_eq!(Source::parse("video_file"), file);
        assert_eq!(Source::parse("pc_window"), Source::PcWindow);
        // A `pc_screen` saved by a test build loads as the camera.
        assert_eq!(Source::parse("pc_screen"), Source::Camera);
        assert_eq!(Source::parse("bogus"), Source::Camera);

        assert!(Source::Camera.uses_phone());
        assert!(Source::PhoneScreen.uses_phone());
        assert!(!Source::VideoFile.uses_phone());
        assert!(!Source::PcWindow.uses_phone());

        let none = SourceSupport::default();
        assert_eq!(Source::resolve(Source::PhoneScreen, none), Source::Camera);
        assert_eq!(Source::resolve(Source::VideoFile, none), Source::Camera);
        assert_eq!(Source::resolve(Source::PcWindow, none), Source::Camera);

        let all = SourceSupport { phone_screen: true, video_file: true, pc_window: true };
        assert_eq!(Source::resolve(Source::PhoneScreen, all), Source::PhoneScreen);
        assert_eq!(Source::resolve(Source::VideoFile, all), Source::VideoFile);
        assert_eq!(Source::resolve(Source::PcWindow, all), Source::PcWindow);
    }

    fn win(id: &str, title: &str) -> WindowEntry {
        WindowEntry { id: id.into(), title: title.into() }
    }

    #[test]
    fn a_fresh_window_list_replaces_the_old_one_and_says_when_it_changed() {
        let mut s = State::default();
        // Listed before any window was open (NectarLink started at sign-in).
        assert!(!take_window_list(&mut s, Vec::new()));
        assert!(s.pc_windows.is_empty());

        // Windows opened since then show up the next time Settings looks (#1351).
        let open = vec![win("a", "Browser"), win("b", "Editor")];
        assert!(take_window_list(&mut s, open.clone()));
        assert_eq!(s.pc_windows, open);

        // The same windows again: nothing for Settings to redraw.
        assert!(!take_window_list(&mut s, open));

        // A window closed.
        assert!(take_window_list(&mut s, vec![win("b", "Editor")]));
        assert_eq!(s.pc_windows, vec![win("b", "Editor")]);
        // Nothing is chosen for the user.
        assert_eq!(s.pc_window, None);
    }

    #[test]
    fn the_chosen_window_takes_its_new_title_and_stays_chosen_while_closed() {
        let mut s = State { pc_window: Some(("b".into(), "Editor".into())), ..State::default() };
        assert!(take_window_list(&mut s, vec![win("a", "Browser"), win("b", "Editor")]));

        // Only its title changed: the chosen one follows it.
        assert!(take_window_list(&mut s, vec![win("a", "Browser"), win("b", "notes.txt - Editor")]));
        assert_eq!(s.pc_window, Some(("b".into(), "notes.txt - Editor".into())));

        // Closed for now: it stays chosen, so Start says it's gone.
        assert!(take_window_list(&mut s, vec![win("a", "Browser")]));
        assert_eq!(s.pc_window, Some(("b".into(), "notes.txt - Editor".into())));
    }

    #[test]
    fn the_window_list_reaches_settings_as_id_and_title() {
        // SettingsPage reads `pcWindows` as JSON and shows `title`, picking by `id`.
        let json = serde_json::to_string(&[win("1a2b:3c:4d", "Browser \"tab\"")]).unwrap();
        assert_eq!(json, r#"[{"id":"1a2b:3c:4d","title":"Browser \"tab\""}]"#);
    }

    #[test]
    fn phone_screen_start_caps_max_size_at_vcam_height_and_disables_audio() {
        set_height(720);
        let s720 = current_phone_screen_start();
        assert_eq!(s720.max_size, 1280);
        assert!(!s720.audio);
        assert_eq!(s720.session, MIRROR_SCREEN);

        set_height(2160);
        let s4k = current_phone_screen_start();
        assert_eq!(s4k.max_size, MAX_HEIGHT);

        set_height(720);
    }

    fn streaming(source: Source, device: Option<DeviceId>) -> Phase {
        Phase::Streaming { source, device, width: 1280, height: 720, fps: 30 }
    }

    #[test]
    fn stopping_tells_the_phone_only_about_what_the_webcam_asked_for() {
        let phone = DeviceId([3; 32]);

        // Its own share of the phone's screen: the phone stops sharing.
        let mut s = State {
            phase: streaming(Source::PhoneScreen, Some(phone)),
            owns_mirror: true,
            ..State::default()
        };
        assert_eq!(take_active(&mut s).0, Some(RemoteStop::Screen(phone)));
        assert_eq!(s.phase, Phase::Idle);
        assert!(!s.owns_mirror);

        // Pictures taken from an open mirror window: the window goes on.
        let mut s = State {
            phase: Phase::Asking { source: Source::PhoneScreen, device: Some(phone) },
            owns_mirror: false,
            ..State::default()
        };
        assert_eq!(take_active(&mut s).0, None);
        assert_eq!(s.phase, Phase::Idle);

        let mut s = State { phase: streaming(Source::Camera, Some(phone)), ..State::default() };
        assert_eq!(take_active(&mut s).0, Some(RemoteStop::Camera(phone)));

        // A local source: its worker stops, the phone hears nothing.
        let worker = StopSignal::new();
        let mut s = State {
            phase: streaming(Source::VideoFile, None),
            local_stop: Some(worker.clone()),
            ..State::default()
        };
        let (remote, local) = take_active(&mut s);
        assert_eq!(remote, None);
        assert!(local.is_some_and(|l| Arc::ptr_eq(&l, &worker)));
        assert!(s.local_stop.is_none());
    }

    #[test]
    fn the_phone_camera_ends_the_webcams_own_screen_share_and_local_workers() {
        let phone = DeviceId([4; 32]);
        let mut s = State {
            phase: streaming(Source::PhoneScreen, Some(phone)),
            owns_mirror: true,
            ..State::default()
        };
        let (screen, local) = yield_to_camera(&mut s);
        assert_eq!(screen, Some(RemoteStop::Screen(phone)));
        assert!(local.is_none());
        assert!(!s.owns_mirror);

        // A mirror window's share isn't the webcam's to stop.
        let mut s = State {
            phase: streaming(Source::PhoneScreen, Some(phone)),
            owns_mirror: false,
            ..State::default()
        };
        assert_eq!(yield_to_camera(&mut s).0, None);

        let worker = StopSignal::new();
        let mut s =
            State { phase: streaming(Source::PcWindow, None), local_stop: Some(worker), ..State::default() };
        let (screen, local) = yield_to_camera(&mut s);
        assert_eq!(screen, None);
        assert!(local.is_some());
    }

    #[test]
    fn the_mirror_tap_runs_only_while_the_webcam_takes_a_windows_pictures() {
        let phone = DeviceId([5; 32]);
        let mut s = State {
            phase: Phase::Asking { source: Source::PhoneScreen, device: Some(phone) },
            owns_mirror: false,
            ..State::default()
        };
        assert!(taps_mirror(&s));
        s.owns_mirror = true;
        assert!(!taps_mirror(&s));
        s.owns_mirror = false;
        s.phase = streaming(Source::Camera, Some(phone));
        assert!(!taps_mirror(&s));
        s.phase = Phase::Idle;
        assert!(!taps_mirror(&s));
    }
}
