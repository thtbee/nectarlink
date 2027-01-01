// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

#![allow(unsafe_code)]

pub(crate) const MAX_PC_SCREEN_EDGE: u32 = 2560;
/// The same for a viewer that uses the screen as a monitor (`MirrorStart::monitor`),
/// where the GPU encodes it.
pub(crate) const MAX_MONITOR_EDGE: u32 = nectarlink_core::MIRROR_MONITOR_EDGE;
pub(crate) const MAX_PC_SCREEN_FPS: u32 = 90;

#[cfg(windows)]
use std::mem::{ManuallyDrop, size_of};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
#[cfg(any(windows, target_os = "linux"))]
use std::time::{Duration, Instant};

use nectarlink_core::{DeviceId, KeyMod, MirrorInput, MirrorStart, mirror_keys};
#[cfg(any(windows, target_os = "linux"))]
use nectarlink_core::{MirrorConfig, MirrorSend, Node, PacketKind};
#[cfg(windows)]
use windows::Win32::{
    Foundation::{E_FAIL, E_INVALIDARG, E_NOTIMPL, E_OUTOFMEMORY, ERROR_TIMEOUT, POINT, RECT},
    Graphics::{
        Direct3D11::{D3D11_TEXTURE2D_DESC, ID3D11Device, ID3D11Texture2D},
        Dxgi::{DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, IDXGIDevice},
        Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC, DESKTOPHORZRES,
            DESKTOPVERTRES, DeleteDC, DeleteObject, GetDC, GetDIBits, GetDeviceCaps, HALFTONE, ReleaseDC,
            SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
        },
    },
    Media::MediaFoundation::{
        CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncCommonRateControlMode,
        CODECAPI_AVEncMPVDefaultBPictureCount, CODECAPI_AVEncMPVGOPSize, CODECAPI_AVEncVideoForceKeyFrame,
        CODECAPI_AVLowLatencyMode, ICodecAPI, IMF2DBuffer, IMF2DBuffer2, IMFActivate, IMFAsyncCallback,
        IMFAsyncCallback_Impl, IMFAsyncResult, IMFAttributes, IMFDXGIDeviceManager, IMFMediaBuffer,
        IMFMediaEventGenerator, IMFMediaType, IMFSample, IMFShutdown, IMFTransform, MEError,
        METransformDrainComplete, METransformHaveOutput, METransformNeedInput, MF_E_NOTACCEPTING,
        MF_E_OPERATION_CANCELLED, MF_E_SHUTDOWN, MF_E_TRANSFORM_NEED_MORE_INPUT,
        MF_E_TRANSFORM_STREAM_CHANGE, MF_LOW_LATENCY, MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE,
        MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
        MF_MT_MPEG_SEQUENCE_HEADER, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_SA_D3D11_AWARE,
        MF_TRANSFORM_ASYNC, MF_TRANSFORM_ASYNC_UNLOCK, MF2DBuffer_LockFlags_Write, MFCreate2DMediaBuffer,
        MFCreateAlignedMemoryBuffer, MFCreateAttributes, MFCreateDXGIDeviceManager,
        MFCreateDXGISurfaceBuffer, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
        MFCreateTrackedSample, MFMediaType_Video, MFSampleExtension_CleanPoint, MFT_CATEGORY_VIDEO_ENCODER,
        MFT_ENUM_ADAPTER_LUID, MFT_ENUM_FLAG_ASYNCMFT, MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_LOCALMFT,
        MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT, MFT_FRIENDLY_NAME_Attribute,
        MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
        MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_END_STREAMING,
        MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER,
        MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFT_REGISTER_TYPE_INFO,
        MFT_TRANSFORM_CLSID_Attribute, MFTEnum2, MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoFormat_NV12,
        MFVideoInterlace_Progressive, eAVEncCommonRateControlMode_LowDelayVBR,
    },
    System::{Com::CoTaskMemFree, Variant::VARIANT},
    UI::WindowsAndMessaging::{
        CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetSystemMetrics, SM_CXSCREEN,
        SM_CYSCREEN,
    },
};
#[cfg(windows)]
use windows::core::Interface;

#[cfg(windows)]
use crate::platform::{
    encoder_memory::{self, Adapter, EncoderKey, Skip, Surface},
    encoder_pump::{Event, Pump, Stage, TEARDOWN_DRAIN, TEARDOWN_EVENT, output_wait},
    h264::{ensure_mf_started, video_adapters},
    screen_capture::{DxgiScreenCapture, GpuFrameConverter, PooledFrame, cursor_hotspot},
};
use crate::{core_host, i18n::tr, platform};
#[cfg(target_os = "linux")]
use platform::screen_portal::{ScreenPortal, ScreenSource, Wanted};

struct ActiveSession {
    peer: DeviceId,
    stop: Arc<AtomicBool>,
    force_keyframe: Arc<AtomicBool>,
    /// Play on phone: the phone watches a player, and its input is ignored.
    watching: bool,
    window: Option<String>,
    /// The PC's webcam instead of its screen: view only, as a window is.
    camera: bool,
    /// Another PC uses the screen as a monitor.
    monitor: bool,
    /// Which of the viewer's mirrorings it is, by its number (`MirrorStart::run`).
    run: Option<u64>,
    video_ready: bool,
    /// The screen shown, when it isn't the main one (#442): taps land there.
    #[cfg(windows)]
    area: Option<RECT>,
    #[cfg(target_os = "linux")]
    input_portal: Option<Arc<platform::input::RemoteDesktopPortal>>,
    /// The app's own pointer on the monitor shown, where the portal has no remote control.
    #[cfg(target_os = "linux")]
    output_pointer: Option<Arc<platform::input::OutputPointer>>,
    #[cfg(target_os = "linux")]
    wayland: Option<WaylandSelection>,
}

static ACTIVE: Mutex<Option<ActiveSession>> = Mutex::new(None);

/// Who sees what's shared, and who waits for it. Locked on its own, or inside [`ACTIVE`].
static VIEWERS: Mutex<Viewers> = Mutex::new(Viewers { last: None, waiting: Vec::new() });

/// One device at a time sees this PC. A PC that used the screen as a monitor waits while
/// another does, and only that: it never takes it back by itself.
#[derive(Debug)]
struct Viewers {
    /// Who had it last, and when that was known.
    last: Option<(DeviceId, Instant)>,
    /// PCs whose monitor went to another device, and that may be back after it.
    waiting: Vec<DeviceId>,
}

impl Viewers {
    /// How long a device that left has it to itself: a phone that turns starts its view anew
    /// ([`COMES_BACK`]), and is asked for only every few seconds.
    const LEFT_FOR: Duration = Duration::from_secs(15);

    /// `viewer` has it at `now`. Whether it waited for that.
    fn has_it(&mut self, viewer: DeviceId, now: Instant) -> bool {
        self.last = Some((viewer, now));
        let before = self.waiting.len();
        self.waiting.retain(|waits| *waits != viewer);
        self.waiting.len() != before
    }

    /// Whether another device than `peer` has it, or had it a moment ago.
    fn is_anothers(&self, peer: &DeviceId, now: Instant) -> bool {
        self.last.is_some_and(|(viewer, at)| viewer != *peer && now.duration_since(at) < Self::LEFT_FOR)
    }
}

/// Whether another device than `peer` sees this PC now, or did a moment ago.
pub fn is_anothers(peer: &DeviceId) -> bool {
    let active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    let mut viewers = VIEWERS.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if let Some(viewer) = active.as_ref().map(|s| s.peer) {
        viewers.has_it(viewer, now);
    }
    viewers.is_anothers(peer, now)
}

/// The toasts of [`monitor_waits`], by the PC the monitor is on.
const TOAST_GROUP: &str = "monitor-waits";

/// Says here that the monitor on `pc` waits while `to` looks: windows on it are out of sight.
/// That it comes back only where it surely does: allowed `for_good`, not only for this once.
fn monitor_waits(pc: DeviceId, to: DeviceId, for_good: bool) -> platform::toast::Toast {
    let name = |device| core_host::host().hub.read(|s| s.name_of(&device)).unwrap_or_default();
    platform::toast::Toast {
        device: TOAST_GROUP.into(),
        key: pc.to_string(),
        title: tr!("PcScreenWindow", "The monitor on %1 is off for now", name(pc)),
        body: if for_good {
            tr!(
                "PcScreenWindow",
                "%1 is looking at this PC. The monitor comes back once that's over.",
                name(to)
            )
        } else {
            tr!("App", "%1 is viewing this PC's screen", name(to))
        },
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions: Vec::new(),
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    }
}

/// `to` sees this PC's screen now, which `from` used as a monitor. That one hears why its
/// picture goes and waits, and so does whoever is here.
fn make_way(from: DeviceId, to: DeviceId, send_stop: bool) {
    let Some(node) = core_host::node() else { return };
    VIEWERS.lock().unwrap_or_else(|e| e.into_inner()).waiting.push(from);
    node.pc_view_taken(from);
    let for_good = node
        .device_toggles(from)
        .is_ok_and(|on| on.iter().any(|(name, on)| *name == nectarlink_core::PC_SCREEN_TOGGLE && *on));
    platform::toast::show(monitor_waits(from, to, for_good));
    core_host::spawn(async move {
        let code = nectarlink_core::MIRROR_NOTICE_PC_IN_USE;
        if let Err(e) = node.mirror_notice(from, nectarlink_core::MIRROR_SCREEN, code).await {
            tracing::debug!(peer = %from.short(), error = %e, "couldn't tell a PC why its monitor went");
        }
        if send_stop {
            node.mirror_stop(from, nectarlink_core::MIRROR_SCREEN).await;
        }
    });
}

/// What `nectarlink_core::input_drops` calls a phone's input on this PC's screen.
const DROP_KIND: &str = "screen";
/// ... and its stylus there.
const PEN_DROP_KIND: &str = "pen";

/// Why `peer`'s taps, keys or pen can't go to the screen shared now, as
/// `nectarlink_core::input_drops` logs it (#1631), or `None` when they can.
fn input_refusal(active: Option<&ActiveSession>, peer: &DeviceId) -> Option<&'static str> {
    let Some(active) = active else { return Some("no_share") };
    if active.peer != *peer {
        Some("other_viewer")
    } else if active.watching {
        Some("watching")
    } else if active.window.is_some() {
        Some("window")
    } else if active.camera {
        Some("camera")
    } else if !active.video_ready {
        Some("video_not_ready")
    } else {
        // A window, or a viewer's own monitor: no place on it is known here.
        #[cfg(target_os = "linux")]
        if active.wayland.as_ref().is_some_and(|s| s.view_only) {
            return Some("view_only");
        }
        None
    }
}

fn dropped(peer: &DeviceId, reason: &'static str) {
    nectarlink_core::input_drops::dropped(peer, DROP_KIND, reason);
}

impl ActiveSession {
    #[cfg(target_os = "linux")]
    fn displays_for(&self, peer: &DeviceId) -> &[nectarlink_core::MirrorDisplay] {
        self.wayland
            .as_ref()
            .filter(|_| self.peer == *peer)
            .and_then(|selection| selection.displays.as_deref())
            .unwrap_or(&[])
    }
}

/// How long Play on phone looks for the player's window before streaming
/// the screen instead.
#[cfg(any(windows, target_os = "linux"))]
const FIND_WINDOW: Duration = Duration::from_secs(5);

/// The lowest bitrate the stream backs off to on a slow link (encoders
/// go no lower).
#[cfg(any(windows, target_os = "linux"))]
const MIN_BITRATE: u32 = 500_000;

/// What a sharing session sent in the last stats window.
#[cfg(any(windows, target_os = "linux"))]
#[derive(Default)]
struct Stats {
    frames: u64,
    keyframes: u64,
    bytes: u64,
    dropped: u64,
    rebuilds: u64,
}

/// Returns the device currently viewing this PC's screen, if any.
pub fn active_peer() -> Option<DeviceId> {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|s| s.peer)
}

fn remote_input_allowed(peer: DeviceId) -> bool {
    core_host::node().is_some_and(|node| node.control_allowed(peer))
}

/// Whether what's shared with a phone now is this PC's webcam, not its screen.
pub fn is_camera_active() -> bool {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.camera)
}

/// Whether this PC's screen is currently being shared with a phone.
pub fn is_active() -> bool {
    active_peer().is_some()
}

/// Whether this PC's display session supports screen capture for `mirror.capture`.
///
/// Linux needs an H.264 encoder and either X11 or Wayland capture tools.
pub fn is_capture_available() -> bool {
    #[cfg(windows)]
    {
        true
    }
    #[cfg(target_os = "linux")]
    {
        // A hardware encoder as far as known: opening one here would
        // keep the GPU awake for the whole run (#1179).
        let can_encode = openh264_enc_api().is_some() || crate::platform::video_probe::h264_encode();
        if !can_encode {
            return false;
        }
        // XWayland's root window isn't the desktop: a Wayland session
        // shares the screen through the portal only (#548).
        if wayland_session() {
            // The session bus can start the portal on demand. Its current
            // ownership must not decide whether phones can request capture.
            pipewire_capture_found()
        } else {
            std::env::var_os("DISPLAY").is_some() && x11_api().is_some()
        }
    }
}

/// Whether this PC can stream a webcam to a phone viewing it (`mirror.camera`):
/// Linux with a webcam and an H.264 encoder.
pub fn is_camera_available() -> bool {
    #[cfg(windows)]
    {
        false
    }
    #[cfg(target_os = "linux")]
    {
        (openh264_enc_api().is_some() || crate::platform::video_probe::h264_encode())
            && crate::platform::pc_camera::is_available()
    }
}

/// Whether a phone watches one of this PC's players (Play on phone).
pub fn is_watching() -> bool {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.watching)
}

/// Stops a phone watching one of this PC's players. That ends the
/// session: a watching session is the one capture there is.
pub fn stop_watching() {
    let peer =
        ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|s| s.watching).map(|s| s.peer);
    if let Some(peer) = peer {
        stop_for(&peer);
    }
}

fn apply_screen_quality(options: &mut MirrorStart, resolution: i32, fps: i32) {
    // The screen's quality: a player and the webcam keep what the phone asked for.
    if options.watch.is_some() || options.sound_only || options.camera {
        return;
    }
    if fps != 0 {
        options.fps = fps as u32;
    }
    let resolution = match (resolution, fps, options.max_size) {
        (0, 0, _) => return,
        (0, _, 854) => 480,
        (0, _, 1280) => 720,
        (0, _, 1920) => 1080,
        (0, _, 2560) => 1440,
        _ => resolution,
    };
    let (max_size, bitrate) = match resolution {
        480 => (854, 2_000_000),
        720 => (1280, 4_000_000),
        1080 => (1920, 8_000_000),
        1440 => (2560, 12_000_000),
        _ => return,
    };
    options.max_size = max_size;
    options.bitrate = match options.fps {
        0..=30 => bitrate,
        31..=60 => bitrate * 3 / 2,
        _ => (bitrate * 2).min(20_000_000),
    };
}

// At 90 fps a small oversleep on every frame visibly lowers the rate.
// Keep the cadence through normal scheduler jitter, but never try to catch
// up after a stall or an early retry. Lower rates retain their old timing.
fn frame_deadline(now: Instant, previous: Instant, interval: Duration) -> Instant {
    if interval < Duration::from_micros(16_666) && previous <= now && now - previous < interval / 4 {
        previous + interval
    } else {
        now + interval
    }
}

/// Starts or replaces the active PC-to-phone screen mirror stream for `peer`.
pub fn start(peer: DeviceId, mut options: MirrorStart) -> Result<(), String> {
    // Only Linux captures a webcam: anywhere else never the screen in its place.
    #[cfg(not(target_os = "linux"))]
    if options.camera {
        return Err("this PC can't share its webcam".into());
    }
    // Another PC asks for what suits its own window; the limits are for phones.
    if !crate::pc_viewers::is_pc(&peer) {
        let (resolution, fps) = crate::settings::pc_screen_quality();
        apply_screen_quality(&mut options, resolution, fps);
    }
    #[cfg(target_os = "linux")]
    let use_portal = options.watch.is_none() && !options.camera && pipewire_screen();
    #[cfg(target_os = "linux")]
    let opens_dialog = use_portal && options.no_prompt && !shares_without_a_dialog(&options);
    // Another PC waits for its monitor while someone else looks. A phone has to ask again.
    let monitor = options.monitor.is_some() && crate::pc_viewers::is_pc(&peer);
    let (previous, stop, force_keyframe) = {
        let mut guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        // Another device was quicker, since the core asked `is_anothers`.
        if options.no_prompt && guard.as_ref().is_some_and(|s| s.peer != peer) {
            return Err("another device sees this PC's screen now".into());
        }
        // Or this PC's user, who stopped sharing: `stop_all` says so before it takes this lock.
        if options.no_prompt && core_host::node().is_some_and(|node| node.pc_view_is_stopped(peer)) {
            return Err("this PC's user stopped sharing".into());
        }
        #[cfg(target_os = "linux")]
        if use_portal {
            if let Some(active) = guard.as_mut().filter(|s| s.peer == peer)
                && let Some(wayland) =
                    active.wayland.as_mut().filter(|s| !s.closing && s.monitor == options.monitor.is_some())
            {
                let run = options.run;
                wayland.replace_with(options)?;
                active.run = run;
                return Ok(());
            }
            if opens_dialog {
                return Err("the system would ask which screen to share".into());
            }
            // Monitor IDs last for one grant, so one this phone names now is
            // from an earlier sharing: start on the default monitor, as a phone
            // asking for none would, also when it takes over from another phone.
            options.display = None;
        }
        if let Some(previous) = guard.as_ref() {
            previous.stop.store(true, Ordering::Release);
            #[cfg(target_os = "linux")]
            if previous.peer != peer
                && previous.wayland.is_some()
                && !previous.monitor
                && let Some(node) = core_host::node()
            {
                node.pc_view_stopped(previous.peer);
            }
        }
        let stop = Arc::new(AtomicBool::new(false));
        let force_keyframe = Arc::new(AtomicBool::new(false));
        let previous = guard.replace(ActiveSession {
            peer,
            stop: Arc::clone(&stop),
            force_keyframe: Arc::clone(&force_keyframe),
            watching: options.watch.is_some(),
            window: options.window.clone(),
            camera: options.camera,
            monitor,
            run: options.run,
            video_ready: false,
            #[cfg(windows)]
            area: None,
            #[cfg(target_os = "linux")]
            input_portal: None,
            #[cfg(target_os = "linux")]
            output_pointer: None,
            #[cfg(target_os = "linux")]
            wayland: use_portal.then(|| WaylandSelection {
                monitor: options.monitor.is_some(),
                ..WaylandSelection::default()
            }),
        });
        let waited = VIEWERS.lock().unwrap_or_else(|e| e.into_inner()).has_it(peer, Instant::now());
        if waited {
            platform::toast::remove(TOAST_GROUP, &peer.to_string());
        }
        (previous, stop, force_keyframe)
    };
    if let Some(previous) = previous {
        release_held_input(previous.peer);
        let _ = crate::input_share::leave_remote_for(previous.peer);
        // A separate stop could arrive after switching back to this phone.
        // On Wayland the old worker already closes its video stream.
        #[cfg(target_os = "linux")]
        let send_stop = previous.wayland.is_none();
        #[cfg(windows)]
        let send_stop = true;
        if previous.peer != peer && previous.monitor {
            make_way(previous.peer, peer, send_stop);
        } else if previous.peer != peer && send_stop {
            notify_stopped(previous.peer, previous.camera);
        }
        // From the screen to the webcam or back: a one-time allow for what it
        // viewed before ended with that view.
        if previous.peer == peer
            && !previous.watching
            && previous.camera != options.camera
            && let Some(node) = core_host::node()
        {
            if previous.camera {
                node.set_pc_camera_session_allowed(peer, false);
            } else {
                node.set_pc_mirror_session_allowed(peer, false);
            }
        }
    }
    // The core learns which view this is also when this PC's Allow started
    // it, so the phone's stop ends the right one-time allow.
    if let Some(node) = core_host::node() {
        node.set_pc_camera_view(peer, options.camera);
    }
    core_host::host().hub.changed(crate::state::Changes::REMOTE);
    core_host::refresh_capabilities();
    // The pen tablet is made for this screen once the phone says it has a
    // stylus, ahead of the first stroke; `remote_input` may come on later.
    let shows_whole_screen =
        options.watch.is_none() && options.window.is_none() && !options.camera && !options.sound_only;
    if shows_whole_screen && crate::pen_player::is_available() {
        crate::pen_player::prepare();
    }

    let stop_on_failure = Arc::clone(&stop);
    if let Err(e) = std::thread::Builder::new().name("nectarlink-pc-mirror".into()).spawn(move || {
        run_capture_loop(
            peer,
            options,
            stop,
            force_keyframe,
            #[cfg(target_os = "linux")]
            use_portal,
        )
    }) {
        // Not a session that claims to share with nothing behind it.
        tracing::warn!(error = %e, "can't start sharing this PC's screen");
        cleanup_session(&stop_on_failure);
        #[cfg(target_os = "linux")]
        if use_portal {
            return Err(e.to_string());
        }
    }
    Ok(())
}

/// Stops PC-to-phone mirroring if `peer` matches the active viewer.
pub fn stop_for(peer: &DeviceId) {
    stop_if(peer, |_| true);
}

/// `peer` stopped what it asked for with number `run`, and before that: the next one, which may
/// have begun by now, goes on.
pub fn stop_run(peer: &DeviceId, run: u64) {
    stop_if(peer, |s| s.run.is_none_or(|own| own <= run));
}

fn stop_if(peer: &DeviceId, which: impl Fn(&ActiveSession) -> bool) {
    if take_session(peer, which) {
        release_held_input(*peer);
        let _ = crate::input_share::leave_remote_for(*peer);
        core_host::host().hub.changed(crate::state::Changes::REMOTE);
        core_host::refresh_capabilities();
    }
}

/// Stops `peer`'s view of this PC's screen (or a player), leaving a webcam view alone.
pub fn stop_screen_for(peer: &DeviceId) {
    if take_session(peer, |s| !s.camera) {
        release_held_input(*peer);
        let _ = crate::input_share::leave_remote_for(*peer);
        core_host::host().hub.changed(crate::state::Changes::REMOTE);
        core_host::refresh_capabilities();
    }
}

/// Stops `peer`'s view of this PC's webcam, leaving a screen share alone.
pub fn stop_camera_for(peer: &DeviceId) {
    if take_session(peer, |s| s.camera) {
        notify_stopped(*peer, true);
        core_host::host().hub.changed(crate::state::Changes::REMOTE);
        core_host::refresh_capabilities();
    }
}

/// Ends `peer`'s session if it's one `which` picks; whether it did.
fn take_session(peer: &DeviceId, which: impl Fn(&ActiveSession) -> bool) -> bool {
    let mut guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.as_ref().is_some_and(|s| &s.peer == peer && which(s))
        && let Some(s) = guard.take()
    {
        s.stop.store(true, Ordering::SeqCst);
        true
    } else {
        false
    }
}

/// Stops any active PC-to-phone mirroring session. This PC's user wants nobody to see it, so
/// no monitor comes back by itself either, whether it waits for its turn or isn't here yet.
pub fn stop_all() {
    if let Some(node) = core_host::node() {
        node.pc_views_stopped();
    }
    let waiting = std::mem::take(&mut VIEWERS.lock().unwrap_or_else(|e| e.into_inner()).waiting);
    waiting.iter().for_each(|pc| platform::toast::remove(TOAST_GROUP, &pc.to_string()));
    let stopped = {
        let mut guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = guard.take() {
            s.stop.store(true, Ordering::SeqCst);
            Some((s.peer, s.camera))
        } else {
            None
        }
    };
    if let Some((peer, camera)) = stopped {
        release_held_input(peer);
        let _ = crate::input_share::leave_remote_for(peer);
        notify_stopped(peer, camera);
        core_host::host().hub.changed(crate::state::Changes::REMOTE);
        core_host::refresh_capabilities();
    }
}

/// Lets go of whatever `peer` held down: mouse buttons, and the pen.
fn release_held_input(peer: DeviceId) {
    crate::remote::release_mirror_touch_for(peer);
    crate::pen_player::release();
}

/// Tells `peer` its view ended here, and ends that view's one-time allow:
/// the webcam's with `camera`, else the screen's.
fn notify_stopped(peer: DeviceId, camera: bool) {
    if let Some(node) = core_host::node() {
        if camera {
            node.set_pc_camera_session_allowed(peer, false);
        } else {
            // Holds also where the other PC doesn't hear of it, its connection being gone.
            node.pc_view_stopped(peer);
        }
        core_host::spawn(async move {
            node.mirror_stop(peer, nectarlink_core::MIRROR_SCREEN).await;
        });
    }
}

/// Requests an immediate IDR keyframe for `peer`.
pub fn request_keyframe(peer: &DeviceId) {
    let guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = guard.as_ref()
        && &s.peer == peer
    {
        s.force_keyframe.store(true, Ordering::SeqCst);
    }
}

/// Injects touch, scroll, key, or text input from a phone viewing the PC screen.
pub fn handle_input(peer: &DeviceId, session: u32, input: MirrorInput) {
    if session != nectarlink_core::MIRROR_SCREEN {
        dropped(peer, "other_session");
        return;
    }
    #[cfg(target_os = "linux")]
    let (input_portal, scoped_pointer, output_pointer);
    {
        let guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        let refused = input_refusal(guard.as_ref(), peer);
        let (Some(active), None) = (guard.as_ref(), refused) else {
            dropped(peer, refused.unwrap_or("no_share"));
            return;
        };
        #[cfg(target_os = "linux")]
        {
            let points = matches!(&input, MirrorInput::Touch { .. } | MirrorInput::Scroll { .. });
            scoped_pointer = active.wayland.as_ref().is_some_and(|s| s.multiple_sources) && points;
            input_portal = active.input_portal.clone();
            output_pointer = active.output_pointer.clone().filter(|_| points);
        }
        // Taps go to the screen this session shows, whatever another
        // session set before it.
        #[cfg(windows)]
        platform::input::set_absolute_area(active.area);
    }
    #[cfg(target_os = "linux")]
    if let Some(pointer) = output_pointer {
        if !remote_input_allowed(*peer) {
            dropped(peer, "remote_input_off");
            return;
        }
        let _ = crate::input_share::enter_remote(*peer);
        pointer.finger(input, || output_still_here(peer, &pointer));
        return;
    }
    #[cfg(target_os = "linux")]
    if scoped_pointer {
        if !remote_input_allowed(*peer) {
            dropped(peer, "remote_input_off");
            return;
        }
        // The phone has this PC's input now, as with any other input.
        let _ = crate::input_share::enter_remote(*peer);
        // A global pointer fallback could act on a different monitor.
        if let Some(portal) = input_portal {
            portal.screencast_pointer(input, || pointer_still_here(peer, &portal));
        }
        return;
    }
    if !remote_input_allowed(*peer) {
        dropped(peer, "remote_input_off");
        return;
    }
    // Nothing from here reaches Windows' secure desktop (a UAC prompt, the
    // lock screen, #1110): input waits, and carries on once it's gone.
    #[cfg(windows)]
    if !platform::input::desktop_ready() {
        dropped(peer, "secure_desktop");
        return;
    }
    crate::pointer_out::bring_back();
    let _ = crate::input_share::enter_remote(*peer);
    #[cfg(windows)]
    platform::hidden_admin::input_comes();
    let inject = || match input {
        MirrorInput::Touch { action, x, y, pointer: 0 } if x.is_finite() && y.is_finite() => {
            crate::remote::handle_mirror_touch(*peer, action, || {
                if !platform::input::mirror_touch(action, x, y) {
                    dropped(peer, "no_pointer");
                }
            });
        }
        // This PC has one pointer, and offers no more (`mirror.touch.multi`).
        MirrorInput::Touch { .. } => {}
        MirrorInput::Scroll { x, y, dx, dy, .. } => {
            if platform::input::move_absolute(x, y) {
                platform::input::scroll(dx, dy);
            } else {
                dropped(peer, "no_pointer");
            }
        }
        MirrorInput::Text { text } => {
            platform::input::type_text(&text);
        }
        MirrorInput::Key { key } => match key.as_str() {
            mirror_keys::BACK => platform::input::press_key("escape", &[]),
            mirror_keys::HOME => platform::input::press_key("a", &[KeyMod::Win]),
            mirror_keys::RECENTS => platform::input::press_key("task_view", &[]),
            mirror_keys::ENTER => platform::input::press_key("enter", &[]),
            mirror_keys::BACKSPACE => platform::input::press_key("backspace", &[]),
            mirror_keys::DELETE => platform::input::press_key("delete", &[]),
            mirror_keys::LEFT => platform::input::press_key("left", &[]),
            mirror_keys::RIGHT => platform::input::press_key("right", &[]),
            mirror_keys::UP => platform::input::press_key("up", &[]),
            mirror_keys::DOWN => platform::input::press_key("down", &[]),
            mirror_keys::TAB => platform::input::press_key("tab", &[]),
            mirror_keys::NOTIFICATIONS => platform::input::press_key("n", &[KeyMod::Win]),
            _ => {}
        },
        // Nor does it offer to take a mouse this way: phones have `remote.*`.
        MirrorInput::Gamepad { .. } | MirrorInput::Mouse { .. } => {}
    };
    #[cfg(windows)]
    inject();
    #[cfg(target_os = "linux")]
    platform::input::with_screencast_input(input_portal, inject);
}

/// Another PC's mouse on the screen it sees here (`Platform::mirror_mouse`).
pub fn handle_mouse(peer: &DeviceId, mouse: nectarlink_core::MirrorMouse) {
    #[cfg(target_os = "linux")]
    let (input_portal, scoped_pointer, output_pointer);
    {
        let guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        let refused = input_refusal(guard.as_ref(), peer);
        let (Some(active), None) = (guard.as_ref(), refused) else {
            dropped(peer, refused.unwrap_or("no_share"));
            return;
        };
        #[cfg(target_os = "linux")]
        {
            scoped_pointer = active.wayland.as_ref().is_some_and(|s| s.multiple_sources);
            input_portal = active.input_portal.clone();
            output_pointer = active.output_pointer.clone();
        }
        // On the screen this session shows, as in `handle_input`.
        #[cfg(windows)]
        platform::input::set_absolute_area(active.area);
    }
    if !remote_input_allowed(*peer) {
        dropped(peer, "remote_input_off");
        return;
    }
    #[cfg(windows)]
    if !platform::input::desktop_ready() {
        dropped(peer, "secure_desktop");
        return;
    }
    crate::pointer_out::bring_back();
    let _ = crate::input_share::enter_remote(*peer);
    #[cfg(windows)]
    platform::hidden_admin::input_comes();
    let inject = || {
        let placed = crate::remote::handle_mirror_mouse(*peer, mouse.buttons, || {
            platform::input::move_absolute(mouse.x, mouse.y)
        });
        if !placed {
            dropped(peer, "no_pointer");
        } else if mouse.dx != 0.0 || mouse.dy != 0.0 {
            platform::input::scroll(mouse.dx, mouse.dy);
        }
    };
    #[cfg(windows)]
    {
        inject();
        crate::remote::handle_side_buttons(*peer, mouse.buttons);
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(pointer) = output_pointer {
            pointer.mouse(mouse, || output_still_here(peer, &pointer));
        } else if scoped_pointer {
            // Several monitors shared: only the portal knows which one this is.
            if let Some(portal) = input_portal.as_ref() {
                portal.screencast_mouse(mouse, || pointer_still_here(peer, portal));
            }
        } else {
            platform::input::with_screencast_input(input_portal.clone(), inject);
        }
        platform::input::with_screencast_input(input_portal, || {
            crate::remote::handle_side_buttons(*peer, mouse.buttons);
        });
    }
}

/// Whether `peer` still controls the monitor `portal` stands for: its input may
/// have waited for an earlier portal call to finish.
#[cfg(target_os = "linux")]
fn pointer_still_here(peer: &DeviceId, portal: &Arc<platform::input::RemoteDesktopPortal>) -> bool {
    remote_input_allowed(*peer)
        && ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| {
            s.input_portal.as_ref().is_some_and(|current| Arc::ptr_eq(current, portal))
                && s.wayland.as_ref().is_some_and(|w| w.pending.is_none())
        })
}

/// The same for the monitor that `pointer` is for.
#[cfg(target_os = "linux")]
fn output_still_here(peer: &DeviceId, pointer: &Arc<platform::input::OutputPointer>) -> bool {
    remote_input_allowed(*peer)
        && ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| {
            s.output_pointer.as_ref().is_some_and(|current| Arc::ptr_eq(current, pointer))
                && s.wayland.as_ref().is_some_and(|w| w.pending.is_none())
        })
}

/// Moves the pen tablet for the stylus of the phone viewing this PC's
/// screen (`mirror.pen`, `Platform::mirror_pen`): only while it views the
/// whole screen, not a player or one window.
pub fn handle_pen(peer: &DeviceId, samples: &[nectarlink_core::PenSample]) {
    let refused = {
        let guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        let refused = input_refusal(guard.as_ref(), peer);
        // The desktop puts a tablet on a screen of its choice, never surely on a new one. A
        // phone sends its stylus there as touches.
        #[cfg(target_os = "linux")]
        let refused = refused.or_else(|| {
            guard.as_ref().and_then(|s| s.wayland.as_ref()).filter(|w| w.monitor).map(|_| "new_screen")
        });
        // The pen draws on the screen this session shows, whatever
        // another session set before it.
        #[cfg(windows)]
        if let (None, Some(active)) = (refused, guard.as_ref()) {
            platform::input::set_absolute_area(active.area);
        }
        refused
    };
    if let Some(reason) = refused {
        nectarlink_core::input_drops::dropped(peer, PEN_DROP_KIND, reason);
        return;
    }
    // Not on Windows' secure desktop, which takes no input from this app
    // (#1110): a pen down is lifted at once, so it isn't left pressed
    // when the desktop comes back.
    #[cfg(windows)]
    if !platform::input::desktop_ready() {
        nectarlink_core::input_drops::dropped(peer, PEN_DROP_KIND, "secure_desktop");
        crate::pen_player::take_away();
        return;
    }
    // A pen that only went away (the phone saying it has one) takes
    // nothing over.
    if samples.iter().any(nectarlink_core::PenSample::is_near) {
        // On the phone's connection itself, which mustn't wait.
        if crate::pointer_out::asked_back() {
            return;
        }
        let _ = crate::input_share::enter_remote(*peer);
    }
    crate::pen_player::follow(samples);
}

pub fn on_event(event: &nectarlink_core::NodeEvent) {
    match event {
        nectarlink_core::NodeEvent::LinkChanged {
            device,
            link: nectarlink_core::LinkState::Offline { .. },
        }
        | nectarlink_core::NodeEvent::DeviceRemoved(device) => {
            stop_for(device);
        }
        nectarlink_core::NodeEvent::PcMirrorRequested { .. } => {
            core_host::host().hub.update(|s| s.apply(event));
        }
        _ => {}
    }
}

/// The size a `src_w` x `src_h` picture is sent at: its own, pixel for pixel, when
/// its longer side is within `max_size`; else scaled down to it. Both sides are
/// even, as the colours of 4:2:0 video need. No coarser than that: a size cut to
/// 16s turned 1080 lines into 1072, and every line of text was drawn anew.
pub(crate) fn target_dimensions(src_w: u32, src_h: u32, max_size: u32) -> (u32, u32) {
    dimensions_within(src_w, src_h, max_size, MAX_PC_SCREEN_EDGE)
}

/// [`target_dimensions`], with the longer side at most `edge` whatever the viewer asks.
fn dimensions_within(src_w: u32, src_h: u32, max_size: u32, edge: u32) -> (u32, u32) {
    let max_edge = max_size.clamp(320, edge) as f64;
    let sw = src_w.max(64) as f64;
    let sh = src_h.max(64) as f64;
    let longest = sw.max(sh);
    let scale = if longest > max_edge { max_edge / longest } else { 1.0 };
    let even = |side: f64| ((side * scale).round() as u32 & !1).max(64);
    (even(sw), even(sh))
}

/// Converts a top-down 32-bit BGRA image (`width * height * 4` bytes) into
/// BT.709 limited-range NV12 (`width * height * 3 / 2` bytes).
pub(crate) fn bgra_to_nv12(bgra: &[u8], width: usize, height: usize, nv12: &mut Vec<u8>) {
    let y_size = width * height;
    let uv_size = y_size / 2;
    nv12.resize(y_size + uv_size, 0);
    let (y_plane, uv_plane) = nv12.split_at_mut(y_size);

    for row in 0..height {
        let src_row = row * width * 4;
        let y_row = row * width;
        for col in 0..width {
            let px = src_row + col * 4;
            let b = i32::from(bgra[px]);
            let g = i32::from(bgra[px + 1]);
            let r = i32::from(bgra[px + 2]);
            let y = ((47 * r + 157 * g + 16 * b + 128) >> 8) + 16;
            y_plane[y_row + col] = y.clamp(16, 235) as u8;
        }
    }

    for row in (0..height).step_by(2) {
        let src0 = row * width * 4;
        let src1 = (row + 1).min(height - 1) * width * 4;
        let uv_row = (row / 2) * width;
        for col in (0..width).step_by(2) {
            let p00 = src0 + col * 4;
            let p01 = src0 + (col + 1).min(width - 1) * 4;
            let p10 = src1 + col * 4;
            let p11 = src1 + (col + 1).min(width - 1) * 4;

            let b = (i32::from(bgra[p00])
                + i32::from(bgra[p01])
                + i32::from(bgra[p10])
                + i32::from(bgra[p11])
                + 2)
                >> 2;
            let g = (i32::from(bgra[p00 + 1])
                + i32::from(bgra[p01 + 1])
                + i32::from(bgra[p10 + 1])
                + i32::from(bgra[p11 + 1])
                + 2)
                >> 2;
            let r = (i32::from(bgra[p00 + 2])
                + i32::from(bgra[p01 + 2])
                + i32::from(bgra[p10 + 2])
                + i32::from(bgra[p11 + 2])
                + 2)
                >> 2;

            let u = ((-26 * r - 87 * g + 112 * b + 128) >> 8) + 128;
            let v = ((112 * r - 102 * g - 10 * b + 128) >> 8) + 128;
            uv_plane[uv_row + col] = u.clamp(16, 240) as u8;
            uv_plane[uv_row + col + 1] = v.clamp(16, 240) as u8;
        }
    }
}

mod still;

#[cfg(windows)]
mod win;

#[cfg(windows)]
pub(crate) use win::*;

#[cfg(any(windows, target_os = "linux"))]
fn has_h264_idr(data: &[u8]) -> bool {
    data.windows(4).any(|w| w[..3] == [0, 0, 1] && (w[3] & 0x1f) == 5)
}

#[cfg(any(windows, target_os = "linux"))]
fn has_h264_sps(data: &[u8]) -> bool {
    data.windows(4).any(|w| w[..3] == [0, 0, 1] && (w[3] & 0x1f) == 7)
}

#[cfg(any(windows, test))]
fn hevc_nal_types(data: &[u8]) -> impl Iterator<Item = u8> + '_ {
    data.windows(4).filter_map(|w| (w[..3] == [0, 0, 1]).then_some((w[3] >> 1) & 0x3f))
}

#[cfg(any(windows, test))]
fn has_h265_irap(data: &[u8]) -> bool {
    // BLA, IDR and CRA pictures, and the two IRAP types kept for later.
    hevc_nal_types(data).any(|kind| (16..=23).contains(&kind))
}

#[cfg(any(windows, test))]
fn has_h265_parameters(data: &[u8]) -> bool {
    let mut vps = false;
    let mut sps = false;
    let mut pps = false;
    for kind in hevc_nal_types(data) {
        match kind {
            32 => vps = true,
            33 => sps = true,
            34 => pps = true,
            _ => {}
        }
    }
    vps && sps && pps
}

#[cfg(any(windows, target_os = "linux"))]
fn new_pc_encoder_with_fallback(
    codec: &mut String,
    width: u32,
    height: u32,
    fps: u32,
    bitrate: u32,
) -> Result<ScreenEncoder, String> {
    match new_pc_encoder(codec, width, height, fps, bitrate) {
        Ok(encoder) => Ok(encoder),
        Err(error) if codec == "h265" => {
            tracing::info!(%error, "HEVC screen encoder unavailable; using H.264");
            *codec = "h264".into();
            new_pc_encoder(codec, width, height, fps, bitrate)
        }
        Err(error) => Err(error),
    }
}

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(any(windows, target_os = "linux"))]
fn run_capture_loop(
    peer: DeviceId,
    options: MirrorStart,
    stop: Arc<AtomicBool>,
    force_keyframe: Arc<AtomicBool>,
    #[cfg(target_os = "linux")] pipewire: bool,
) {
    let Some(node) = core_host::node() else {
        cleanup_session(&stop);
        return;
    };
    #[cfg(target_os = "linux")]
    let runtime = &core_host::host().runtime;
    // Dropping a zbus signal stream schedules a Tokio task. Keep the
    // runtime entered through capture and teardown on this thread.
    #[cfg(target_os = "linux")]
    let _runtime_guard = runtime.enter();
    #[cfg(target_os = "linux")]
    if pipewire {
        if let Err(error) = run_wayland_session(runtime, &node, peer, options, &stop, &force_keyframe) {
            let none = has_no_monitor(&error);
            finish_failed_capture(peer, &stop, &error, none);
        } else {
            cleanup_session(&stop);
        }
        return;
    }
    #[cfg(target_os = "linux")]
    if options.camera {
        if let Err(error) = run_camera_session(&node, peer, &options, &stop, &force_keyframe) {
            finish_failed_capture(peer, &stop, &error, false);
        } else {
            cleanup_session(&stop);
        }
        return;
    }
    let result = capture_once(
        &node,
        peer,
        &options,
        &stop,
        &force_keyframe,
        #[cfg(target_os = "linux")]
        None,
    );
    match result {
        Ok(()) => {
            cleanup_session(&stop);
        }
        Err(error) => finish_failed_capture(peer, &stop, &error, has_no_monitor(&error)),
    }
}

/// What a step of the capture loop decided for this frame.
enum FrameStep {
    /// On with this frame.
    Go,
    /// This frame is done: on to the next at once, without the stats and
    /// the wait at the end of a frame.
    Skip,
    /// Stop sharing: out of the loop, to the teardown.
    Stop,
    /// End with this result at once, without the teardown; the step closed
    /// what it had to.
    #[cfg(windows)]
    Finish(Result<(), CaptureError>),
}

/// Ends the frame with `$step` unless it says to go on.
macro_rules! step {
    ($step:expr) => {
        match $step {
            FrameStep::Go => {}
            step => return step,
        }
    };
}

/// One stream to the phone. On Wayland, `portal` is the session the
/// capture runs in; it stays open for the next capture after a switch.
fn capture_once(
    node: &Node,
    peer: DeviceId,
    options: &MirrorStart,
    stop: &Arc<AtomicBool>,
    force_keyframe: &AtomicBool,
    #[cfg(target_os = "linux")] portal: Option<&mut ScreenPortal>,
) -> Result<(), CaptureError> {
    let Some(mut share) = ScreenShare::start(
        node,
        peer,
        options,
        stop,
        force_keyframe,
        #[cfg(target_os = "linux")]
        portal,
    )?
    else {
        return Ok(());
    };
    let mut deadline = Instant::now();
    while !stop.load(Ordering::Relaxed) && !share.sender.is_closed() {
        deadline = frame_deadline(Instant::now(), deadline, share.frame_interval);
        match share.frame(
            #[cfg(windows)]
            deadline,
        ) {
            FrameStep::Go => {}
            FrameStep::Skip => continue,
            FrameStep::Stop => break,
            #[cfg(windows)]
            FrameStep::Finish(result) => return result,
        }
        share.log_stats();
        if let Some(rem) = deadline.checked_duration_since(Instant::now()) {
            std::thread::sleep(rem);
        }
    }
    share.finish()
}

/// A stream of this PC's screen (or a window, a player or the webcam) to
/// one phone: what `capture_once` sets up, and what its loop carries from
/// one frame to the next. The fields are in the reverse of the order they
/// are made in, so they are dropped in the order the function's locals
/// were.
struct ScreenShare<'a> {
    #[cfg(windows)]
    window_has_video: bool,
    #[cfg(target_os = "linux")]
    last_video: Option<Instant>,
    #[cfg(target_os = "linux")]
    capture_failed: Option<CaptureError>,
    /// Statuses for the phone's viewer, sent in order by one task.
    #[cfg(windows)]
    notices: tokio::sync::mpsc::UnboundedSender<&'static str>,
    #[cfg(windows)]
    dxgi_lost_at: Option<Instant>,
    #[cfg(windows)]
    desktop_looked: Option<Instant>,
    #[cfg(windows)]
    told_locked: Option<bool>,
    #[cfg(windows)]
    secure_desktop: platform::secure_desktop::Watch,
    #[cfg(windows)]
    gpu_pipeline_disabled: bool,
    #[cfg(windows)]
    gpu_nv12: Option<GpuFrameConverter>,
    #[cfg(windows)]
    dxgi_wait_started: Option<Instant>,
    #[cfg(windows)]
    dxgi_retry_after: Option<Instant>,
    #[cfg(windows)]
    dxgi_capture: Option<DxgiScreenCapture>,
    _sound: Option<SoundToPhone>,
    window_capture: Option<platform::window_capture::WindowCapture>,
    watched: Option<crate::play_on_phone::Watched>,
    stats_since: Instant,
    stats: Stats,
    link_measured: bool,
    last_rate_change: Instant,
    last_drop: Option<Instant>,
    last_reinit: Instant,
    started: Instant,
    pending_config: Option<MirrorConfig>,
    encoder: Option<ScreenEncoder>,
    #[cfg(target_os = "linux")]
    drawn_pointer: DrawnPointer,
    /// The pictures sent, so one that stays the same goes out less often.
    #[cfg(windows)]
    still: still::Still<u64>,
    #[cfg(target_os = "linux")]
    still: still::Still<(Instant, Option<PointerAt>)>,
    /// A keyframe was asked for, or a new encoder started, and no picture
    /// went out since.
    #[cfg(windows)]
    keyframe_owed: bool,
    stream_dims: Option<(u32, u32)>,
    /// The longer side the GPU may be given: [`MAX_MONITOR_EDGE`] for a
    /// monitor, until its encoder turns that down.
    #[cfg(windows)]
    gpu_edge: u32,
    /// The longer side at most, as the picture is captured now.
    #[cfg(windows)]
    edge: u32,
    /// Tells a viewer that uses the screen as a monitor when it's locked.
    #[cfg(target_os = "linux")]
    lock_watch: Option<LockWatch>,
    nv12: Vec<u8>,
    bgra: Vec<u8>,
    dur_hns: i64,
    frame_interval: Duration,
    bitrate: u32,
    #[cfg(windows)]
    screen_dims: (u32, u32),
    #[cfg(windows)]
    screen_area: Option<RECT>,
    #[cfg(target_os = "linux")]
    screen_area: Option<()>,
    #[cfg(windows)]
    selected_display: Option<platform::displays::Display>,
    /// The virtual monitor has the phone's size for as long as this lives.
    #[cfg(windows)]
    _fitted: Option<platform::extra_monitor::Fitted>,
    sender: nectarlink_core::MirrorStream,
    #[cfg(target_os = "linux")]
    camera_dims: Option<(u32, u32)>,
    #[cfg(target_os = "linux")]
    camera: Option<platform::pc_camera::CameraCapture>,
    #[cfg(target_os = "linux")]
    wayland_dims: Option<(u32, u32)>,
    /// The size a screen made for this view was asked to have.
    #[cfg(linux_gst_nvenc)]
    wayland_asked: Option<(u32, u32)>,
    #[cfg(target_os = "linux")]
    wayland: Option<WaylandScreenCaster>,
    #[cfg(target_os = "linux")]
    wayland_display: Option<u32>,
    #[cfg(linux_gst_nvenc)]
    nvenc: Option<ScreenEncoder>,
    #[cfg(linux_gst_nvenc)]
    nvenc_target: Option<String>,
    codec: String,
    max_bitrate: u32,
    fps: u32,
    #[cfg(windows)]
    chosen_window: Option<windows::Win32::Foundation::HWND>,
    #[cfg(target_os = "linux")]
    runtime: &'static tokio::runtime::Runtime,
    #[cfg(target_os = "linux")]
    portal: Option<&'a mut ScreenPortal>,
    force_keyframe: &'a AtomicBool,
    stop: &'a Arc<AtomicBool>,
    options: &'a MirrorStart,
    peer: DeviceId,
}

impl<'a> ScreenShare<'a> {
    /// Setup: picks the codec and the screen, window, player or webcam, and
    /// opens the stream to the phone. `None`: nothing to share after all
    /// (stopped, replaced, or the phone couldn't be reached).
    fn start(
        node: &Node,
        peer: DeviceId,
        options: &'a MirrorStart,
        stop: &'a Arc<AtomicBool>,
        force_keyframe: &'a AtomicBool,
        #[cfg(target_os = "linux")] mut portal: Option<&'a mut ScreenPortal>,
    ) -> Result<Option<Self>, CaptureError> {
        let runtime = &core_host::host().runtime;
        #[cfg(windows)]
        let chosen_window = if let Some(id) = options.window.as_deref() {
            platform::browser::use_physical_pixels();
            let Some(hwnd) = platform::browser::shareable_window(id) else {
                return Err("the selected window is unavailable");
            };
            Some(hwnd)
        } else {
            None
        };
        let fps = options.fps.clamp(10, if options.watch.is_some() { 60 } else { MAX_PC_SCREEN_FPS });
        let max_bitrate = options.bitrate.clamp(500_000, 20_000_000);
        let codec = if node.mirror_codecs(peer).is_ok_and(|codecs| codecs.iter().any(|c| c == "h265")) {
            "h265".to_owned()
        } else {
            "h264".to_owned()
        };
        #[cfg(linux_gst_nvenc)]
        let (mut nvenc_target, mut nvenc) = (None, None);
        // The monitor a phone switched to, so its viewer can drop a picture of
        // the one it swiped past (#826). `start` keeps only an ID from the
        // current grant; without one there's none to name.
        #[cfg(target_os = "linux")]
        let wayland_display = options.display.filter(|_| portal.is_some());
        #[cfg(target_os = "linux")]
        let (wayland, wayland_dims, wayland_asked) = if let Some(portal) = portal.as_deref_mut() {
            anyhow::ensure!(!portal.is_closed(), "the Wayland portal closed the screen sharing session");
            if wayland_replacement_pending(stop) {
                return Ok(None);
            }
            let source = match options.display {
                Some(id) => portal.sources.iter().find(|s| s.id == id),
                None => portal.sources.first(),
            }
            .copied()
            .ok_or_else(|| anyhow::anyhow!("that monitor isn't shared in this Wayland session"))?;
            // One made for a phone has the phone's shape, also after it turned.
            let fitted = options.monitor.filter(|_| portal.own_output).and_then(|monitor| {
                platform::hyprland_output::fit(phone_monitor_size(monitor, options.max_size))
            });
            let source = ScreenSource { size: fitted.or(source.size), ..source };
            // Only NVIDIA's worker keeps the picture on the GPU: any other way it's
            // copied and converted here, which past 2560 is too slow for a monitor.
            #[cfg(linux_gst_nvenc)]
            let on_gpu = codec == "h265" && platform::gst_nvenc::enabled();
            #[cfg(not(linux_gst_nvenc))]
            let on_gpu = false;
            let edge = if on_gpu { monitor_edge(options) } else { MAX_PC_SCREEN_EDGE };
            // A screen made for the viewer's monitor is as large as that, or as
            // the largest picture this PC sends.
            let ask_size = options
                .monitor
                .map(|monitor| dimensions_within(monitor.width, monitor.height, options.max_size, edge))
                .and_then(|size| {
                    size_to_ask(source, size, &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
                });
            let (w, h) = ask_size.or(source.size).unwrap_or((1920, 1080));
            let dims = dimensions_within(w, h, options.max_size, edge);
            {
                let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(active) = active.as_mut().filter(|s| Arc::ptr_eq(&s.stop, stop)) {
                    // A screen made at the size asked for has that one: the portal doesn't say it.
                    let sized = ScreenSource { size: ask_size.or(source.size), ..source };
                    active.input_portal = portal.input_portal(sized);
                    active.output_pointer = source.output.and_then(platform::input::OutputPointer::on);
                }
            }
            let target = pipewire_target(source, pipewire_source_property("target-object"));
            let caster = {
                let raw_target = Some(target);
                #[cfg(linux_gst_nvenc)]
                let mut raw_target = raw_target;
                #[cfg(linux_gst_nvenc)]
                if let Some(target) = raw_target.as_deref()
                    && codec == "h265"
                    && platform::gst_nvenc::enabled()
                {
                    let worker = runtime.block_on(portal.open_remote()).and_then(|remote| {
                        Ok(platform::gst_nvenc::Capture::start(
                            remote,
                            target,
                            pipewire_source_property("stream-properties"),
                            dims,
                            fps,
                            max_bitrate,
                            ask_size.is_some(),
                        )?)
                    });
                    match worker {
                        Ok(worker) => {
                            nvenc = Some(ScreenEncoder::Nvenc(worker));
                            nvenc_target = raw_target.take();
                        }
                        Err(error) => {
                            tracing::info!(%error, "NVENC worker unavailable; using raw Wayland capture")
                        }
                    }
                }
                raw_target
                    .map(|target| WaylandScreenCaster::start(runtime, portal, target, dims, ask_size))
                    .transpose()?
            };
            (caster, Some(dims), ask_size)
        } else {
            (None, None, None)
        };
        // Only a capture that takes over from the worker asks again.
        #[cfg(all(target_os = "linux", not(linux_gst_nvenc)))]
        let _ = wayland_asked;
        // The PC's webcam instead of its screen, at its own shape.
        #[cfg(target_os = "linux")]
        let (camera, camera_dims) = if options.camera {
            let found = platform::pc_camera::find()
                .ok_or_else(|| anyhow::anyhow!("this PC has no webcam to share"))?;
            let dims = target_dimensions(found.width, found.height, options.max_size);
            (Some(platform::pc_camera::CameraCapture::start(&found, dims)?), Some(dims))
        } else {
            (None, None)
        };

        if stop.load(Ordering::Acquire) {
            return Ok(None);
        }
        #[cfg(target_os = "linux")]
        if portal.is_some() && wayland_replacement_pending(stop) {
            return Ok(None);
        }
        let sender = match runtime.block_on(node.mirror_open_run(
            peer,
            nectarlink_core::MIRROR_SCREEN,
            false,
            options.run,
        )) {
            Ok(sender) => sender,
            Err(error) => {
                tracing::warn!(peer = %peer.short(), %error, "couldn't open PC mirror stream to phone");
                #[cfg(target_os = "linux")]
                if wayland_dims.is_some() {
                    return Err(error.into());
                }
                return Ok(None);
            }
        };

        // Pin the monitor for the life of the stream, including default requests.
        #[cfg(windows)]
        let mut fitted = None;
        #[cfg(windows)]
        let selected_display = if chosen_window.is_none() && options.watch.is_none() {
            platform::browser::use_physical_pixels();
            let phones = options.monitor.filter(|_| !crate::pc_viewers::is_pc(&peer));
            let display = if let Some(monitor) = phones {
                let size =
                    dimensions_within(monitor.width, monitor.height, options.max_size, monitor_edge(options));
                platform::extra_monitor::for_a_phone(size, stop).map(|(display, fit)| {
                    fitted = fit;
                    display
                })
            } else {
                platform::extra_monitor::for_capture(options.display, stop)
            };
            let Some(display) = display else {
                sender.close();
                // While Windows is locked it can't tell, nor bring one back.
                let none =
                    phones.is_some() && !stop.load(Ordering::Acquire) && platform::input::desktop_ready();
                return Err(if none { NO_VIRTUAL_MONITOR } else { "the selected screen is unavailable" });
            };
            if options.monitor.is_some() {
                platform::extra_monitor::used(display);
            }
            Some(display)
        } else {
            None
        };
        #[cfg(windows)]
        let screen_area = selected_display.map(|display| display.rect);
        #[cfg(windows)]
        let screen_dims = screen_size(screen_area);
        #[cfg(windows)]
        set_area(stop, screen_area);
        #[cfg(target_os = "linux")]
        let screen_area: Option<()> = None;

        // Give the phone's PcMirrorView TextureView and MediaCodec a brief moment to
        // mount before sending the initial MirrorConfig and IDR keyframe.
        std::thread::sleep(Duration::from_millis(120));

        // Lowered when the link can't keep up (frames dropped to hold the delay down),
        // raised back once it has been clean for a while.
        let bitrate = max_bitrate;
        let frame_interval = Duration::from_micros(1_000_000 / u64::from(fps));
        let dur_hns = (10_000_000 / u64::from(fps)) as i64;

        let bgra = Vec::new();
        let nv12 = Vec::new();
        #[cfg(windows)]
        let stream_dims: Option<(u32, u32)> = None;
        #[cfg(target_os = "linux")]
        let stream_dims = wayland_dims.or(camera_dims);
        #[cfg(target_os = "linux")]
        let drawn_pointer = DrawnPointer::default();
        let encoder: Option<ScreenEncoder> = None;
        // The stream's config goes to the phone with the encoder's first
        // packet, not before: an encoder that fails to start, and the next
        // one tried, don't leave the phone set up for a stream that never comes.
        let pending_config: Option<MirrorConfig> = None;
        let started = Instant::now();
        let last_reinit = Instant::now() - Duration::from_secs(5);
        let last_drop: Option<Instant> = None;
        let last_rate_change = Instant::now();
        let link_measured = false;
        let stats = Stats::default();
        let stats_since = Instant::now();
        // Play on phone: the player's picture instead of the screen, and the
        // PC's sound to that phone while it watches. The picture's place comes
        // in physical pixels; so does this thread's capture.
        if options.watch.is_some() {
            platform::browser::use_physical_pixels();
        }
        let watched = options.watch.as_deref().map(crate::play_on_phone::Watched::follow);
        let window_capture: Option<platform::window_capture::WindowCapture> = None;
        // Sound on phone: the PC's sound with its screen, as Play on phone sends it.
        let with_sound = sends_sound(options);
        let _sound = with_sound.then(|| SoundToPhone::start(peer));
        if watched.is_some() {
            tracing::info!(peer = %peer.short(), fps, bitrate, "streaming a player to the phone");
        } else if options.camera {
            tracing::info!(peer = %peer.short(), fps, bitrate, "streaming this PC's webcam");
        } else {
            tracing::info!(peer = %peer.short(), fps, bitrate, with_sound, "sharing this PC's screen");
        }

        #[cfg(windows)]
        let dxgi_capture: Option<DxgiScreenCapture> = None;
        #[cfg(windows)]
        let dxgi_retry_after: Option<Instant> = None;
        #[cfg(windows)]
        let dxgi_wait_started: Option<Instant> = None;
        #[cfg(windows)]
        let gpu_nv12: Option<GpuFrameConverter> = None;
        #[cfg(windows)]
        let gpu_pipeline_disabled = false;
        // Windows' secure desktop (#1110): whether it's up, which status the
        // phone has for it (the lock screen or not), and when it was last
        // looked for (`None`: look now, as when duplication was just lost).
        #[cfg(windows)]
        let secure_desktop = platform::secure_desktop::Watch::new();
        #[cfg(windows)]
        let told_locked: Option<bool> = None;
        #[cfg(windows)]
        let desktop_looked: Option<Instant> = None;
        #[cfg(windows)]
        let dxgi_lost_at: Option<Instant> = None;
        // Statuses go out in order, one at a time from one task, so "back"
        // never overtakes the prompt it ends, and capture never waits on the
        // phone for them. The task ends with the sharing, when `notices`
        // is dropped.
        #[cfg(windows)]
        let notices = {
            let (notices, mut queued) = tokio::sync::mpsc::unbounded_channel::<&'static str>();
            let node = node.clone();
            runtime.spawn(async move {
                while let Some(code) = queued.recv().await {
                    let sent = tokio::time::timeout(
                        NOTICE_TIMEOUT,
                        node.mirror_notice(peer, nectarlink_core::MIRROR_SCREEN, code),
                    )
                    .await;
                    if !matches!(sent, Ok(Ok(()))) {
                        tracing::debug!(peer = %peer.short(), code, "couldn't tell the phone about the PC's desktop");
                    }
                }
            });
            notices
        };
        #[cfg(target_os = "linux")]
        let capture_failed = None;
        #[cfg(target_os = "linux")]
        let last_video = None;
        #[cfg(windows)]
        let window_has_video = false;
        Ok(Some(Self {
            #[cfg(windows)]
            window_has_video,
            #[cfg(target_os = "linux")]
            last_video,
            #[cfg(target_os = "linux")]
            capture_failed,
            #[cfg(windows)]
            notices,
            #[cfg(windows)]
            dxgi_lost_at,
            #[cfg(windows)]
            desktop_looked,
            #[cfg(windows)]
            told_locked,
            #[cfg(windows)]
            secure_desktop,
            #[cfg(windows)]
            gpu_pipeline_disabled,
            #[cfg(windows)]
            gpu_nv12,
            #[cfg(windows)]
            dxgi_wait_started,
            #[cfg(windows)]
            dxgi_retry_after,
            #[cfg(windows)]
            dxgi_capture,
            _sound,
            window_capture,
            watched,
            stats_since,
            stats,
            link_measured,
            last_rate_change,
            last_drop,
            last_reinit,
            started,
            pending_config,
            encoder,
            #[cfg(target_os = "linux")]
            drawn_pointer,
            still: still::Still::new(),
            #[cfg(windows)]
            keyframe_owed: false,
            stream_dims,
            #[cfg(windows)]
            gpu_edge: monitor_edge(options),
            #[cfg(windows)]
            edge: monitor_edge(options),
            #[cfg(target_os = "linux")]
            lock_watch: None,
            nv12,
            bgra,
            dur_hns,
            frame_interval,
            bitrate,
            #[cfg(windows)]
            screen_dims,
            screen_area,
            #[cfg(windows)]
            selected_display,
            #[cfg(windows)]
            _fitted: fitted,
            sender,
            #[cfg(target_os = "linux")]
            camera_dims,
            #[cfg(target_os = "linux")]
            camera,
            #[cfg(target_os = "linux")]
            wayland_dims,
            #[cfg(linux_gst_nvenc)]
            wayland_asked,
            #[cfg(target_os = "linux")]
            wayland,
            #[cfg(target_os = "linux")]
            wayland_display,
            #[cfg(linux_gst_nvenc)]
            nvenc,
            #[cfg(linux_gst_nvenc)]
            nvenc_target,
            codec,
            max_bitrate,
            fps,
            #[cfg(windows)]
            chosen_window,
            #[cfg(target_os = "linux")]
            runtime,
            #[cfg(target_os = "linux")]
            portal,
            force_keyframe,
            stop,
            options,
            peer,
        }))
    }

    /// One frame: each step in turn, until one says otherwise. Captures,
    /// encodes and sends what it got.
    fn frame(&mut self, #[cfg(windows)] deadline: Instant) -> FrameStep {
        step!(self.check_still_wanted());
        #[cfg(windows)]
        step!(self.follow_selected_display());
        #[cfg(windows)]
        step!(self.wait_out_secure_desktop());
        let place = match self.find_place() {
            Ok(place) => place,
            Err(step) => return step,
        };
        #[cfg(windows)]
        step!(self.start_duplication());
        #[cfg(windows)]
        let gpu_device = self.gpu_device(place);
        #[cfg(windows)]
        self.fit_pipeline(gpu_device.is_some());
        let (dst_w, dst_h) = self.stream_size();
        #[cfg(target_os = "linux")]
        step!(self.capture_wayland_or_camera());
        #[cfg(windows)]
        step!(self.ensure_encoder(dst_w, dst_h, &gpu_device));
        #[cfg(target_os = "linux")]
        step!(self.ensure_encoder(dst_w, dst_h));
        #[cfg(windows)]
        let gpu_encode_result = match self.encode_on_gpu(place, dst_w, dst_h, deadline) {
            Ok(result) => result,
            Err(step) => return step,
        };

        #[cfg(windows)]
        let encode_attempt = if let Some(gpu_result) = gpu_encode_result {
            Some(gpu_result)
        } else {
            let captured = match (place, self.window_capture.as_mut()) {
                (Some(place), Some(capture)) => {
                    capture.capture(place.in_window, dst_w, dst_h, &mut self.bgra)
                }
                _ if self.chosen_window.is_some() => false,
                (Some(place), None) => {
                    capture_screen(Some(place.on_screen), dst_w, dst_h, &mut self.bgra).is_some()
                }
                (None, _) => capture_shown(self.screen_area, dst_w, dst_h, &mut self.bgra),
            };
            if captured && let Some(enc) = self.encoder.as_mut() {
                bgra_to_nv12(&self.bgra, dst_w as usize, dst_h as usize, &mut self.nv12);
                let time_us = self.started.elapsed().as_micros() as u64;
                let hns = (time_us * 10) as i64;
                Some((time_us, enc.encode(&self.nv12, hns, self.dur_hns, self.stop)))
            } else {
                None
            }
        };

        // The NVENC worker captures and encodes on its own.
        #[cfg(linux_gst_nvenc)]
        let worker_encodes = self.nvenc_target.is_some();
        #[cfg(all(target_os = "linux", not(linux_gst_nvenc)))]
        let worker_encodes = false;
        #[cfg(target_os = "linux")]
        let encode_attempt = if worker_encodes {
            None
        } else {
            let wayland_captured = self.wayland.is_some() || self.camera.is_some();
            let captured = wayland_captured
                || match (place, self.window_capture.as_mut()) {
                    // Stopping cancels a slow `import` grab at once.
                    (Some(place), Some(capture)) => {
                        capture.capture_until(place.in_window, dst_w, dst_h, &mut self.bgra, || {
                            self.stop.load(Ordering::Relaxed)
                        })
                    }
                    (Some(place), None) => {
                        capture_screen(Some(place.on_screen), dst_w, dst_h, &mut self.bgra).is_some()
                    }
                    (None, _) => capture_shown(self.screen_area, dst_w, dst_h, &mut self.bgra),
                };
            if captured && let Some(enc) = self.encoder.as_mut() {
                bgra_to_nv12(&self.bgra, dst_w as usize, dst_h as usize, &mut self.nv12);
                let time_us = self.started.elapsed().as_micros() as u64;
                let hns = (time_us * 10) as i64;
                Some((time_us, enc.encode(&self.nv12, hns, self.dur_hns, self.stop)))
            } else {
                None
            }
        };

        let result = encode_attempt.map(|(time_us, result)| {
            result.map(|packets| {
                packets.into_iter().map(|(key, bytes)| (time_us, key, bytes)).collect::<Vec<_>>()
            })
        });
        #[cfg(linux_gst_nvenc)]
        let result = match self.encoder.as_mut() {
            Some(ScreenEncoder::Nvenc(worker)) => {
                Some(worker.read(self.started.elapsed().as_micros() as u64))
            }
            _ => result,
        };
        self.publish(result, dst_w, dst_h)
    }

    /// Stops when a chosen window never showed, or the Wayland session
    /// ended or is being replaced.
    fn check_still_wanted(&mut self) -> FrameStep {
        #[cfg(windows)]
        if self.chosen_window.is_some()
            && !self.window_has_video
            && self.started.elapsed() >= Duration::from_secs(12)
        {
            self.sender.close();
            return FrameStep::Finish(Err("the selected window did not produce video"));
        }
        #[cfg(target_os = "linux")]
        if let Some(portal) = self.portal.as_deref_mut() {
            if portal.is_closed() {
                self.capture_failed =
                    Some(anyhow::anyhow!("the Wayland portal closed the screen sharing session"));
                return FrameStep::Stop;
            }
            if wayland_replacement_pending(self.stop) {
                return FrameStep::Stop;
            }
        }
        FrameStep::Go
    }

    /// Reconfigure: follows the chosen screen. A new place or size gets a new
    /// duplication, encoder and stream config.
    #[cfg(windows)]
    fn follow_selected_display(&mut self) -> FrameStep {
        if let Some(display) = self.selected_display {
            let Some(area) = display.current_area() else {
                self.sender.close();
                return FrameStep::Finish(Err("the selected screen was disconnected"));
            };
            let now = Some(area);
            let dims = screen_size(now);
            if now != self.screen_area || dims != self.screen_dims {
                // Refresh the stream config when the selected screen or its dimensions change.
                self.screen_area = now;
                self.screen_dims = dims;
                set_area(self.stop, self.screen_area);
                self.dxgi_capture = None;
                self.dxgi_retry_after = None;
                self.dxgi_wait_started = None;
                self.gpu_nv12 = None;
                self.stream_dims = None;
                self.encoder = None;
            }
        }
        FrameStep::Go
    }

    // Windows' secure desktop (a UAC prompt, Ctrl+Alt+Del, the lock
    // screen) can be neither captured nor controlled from here (#1110).
    // While it's up, nothing goes out: the phone keeps the last picture
    // and says why, instead of a black one, and capture doesn't drop to
    // GDI and another encoder for it. Once the user's own desktop is
    // back, a new duplication and a keyframe pick the picture up again;
    // input carries on through `desktop_ready`, which lets go of
    // anything held from before.
    /// Holds the sharing while Windows shows its secure desktop.
    #[cfg(windows)]
    fn wait_out_secure_desktop(&mut self) -> FrameStep {
        if self.chosen_window.is_none() && self.watched.is_none() {
            if self.desktop_looked.is_none_or(|at| at.elapsed() >= DESKTOP_LOOK_EVERY) {
                self.desktop_looked = Some(Instant::now());
                let shown = !platform::input::desktop_ready();
                match self.secure_desktop.observe(shown) {
                    Some(platform::secure_desktop::Change::Shown) => {
                        tracing::info!(peer = %self.peer.short(), "Windows shows its secure desktop; sharing waits for it");
                        self.dxgi_capture = None;
                        self.dxgi_wait_started = None;
                        self.gpu_nv12 = None;
                        let _ = crate::remote::show_prompt_on(&self.peer);
                    }
                    Some(platform::secure_desktop::Change::Gone) => {
                        tracing::info!(peer = %self.peer.short(), "the desktop is back; sharing it again");
                        self.told_locked = None;
                        platform::secure_desktop_service::relay::desktop_is_back();
                        self.tell_viewer(nectarlink_core::MIRROR_NOTICE_PC_DESKTOP_BACK);
                        self.dxgi_capture = None;
                        self.dxgi_retry_after = None;
                        self.dxgi_wait_started = None;
                        self.gpu_nv12 = None;
                        self.force_keyframe.store(true, Ordering::SeqCst);
                    }
                    None => {}
                }
                // While the phone sees the prompt itself, it needs no notice.
                // It gets one as soon as that ends with the prompt still up.
                let sees_prompt = platform::secure_desktop_service::relay::is_active_for(&self.peer);
                if self.secure_desktop.shown() && !sees_prompt {
                    // Asked at each look: Windows can mark the session
                    // locked a moment after the lock screen shows.
                    let locked = platform::unlock::this_session_locked();
                    if self.told_locked != Some(locked) {
                        self.told_locked = Some(locked);
                        self.tell_viewer(if locked {
                            nectarlink_core::MIRROR_NOTICE_PC_LOCKED
                        } else {
                            nectarlink_core::MIRROR_NOTICE_PC_SECURE_SCREEN
                        });
                    }
                }
            }
            if self.secure_desktop.shown() {
                std::thread::sleep(DESKTOP_LOOK_EVERY);
                return FrameStep::Skip;
            }
        }
        FrameStep::Go
    }

    /// Sends the phone a status about the PC's desktop.
    #[cfg(windows)]
    fn tell_viewer(&self, code: &'static str) {
        let _ = self.notices.send(code);
    }

    /// Where the picture comes from this frame: a player's or a chosen
    /// window's place, or `None` for the screen. Follows a window that moved
    /// or changed size.
    fn find_place(&mut self) -> Result<Option<crate::play_on_phone::Place>, FrameStep> {
        use crate::play_on_phone::{Look, Watched};
        let place = match self.watched.as_ref().map(Watched::look) {
            Some(Look::At(place)) => Some(place),
            // Another tab is over the player: the phone keeps its last picture.
            Some(Look::Held) => {
                std::thread::sleep(self.frame_interval);
                return Err(FrameStep::Skip);
            }
            Some(Look::Unknown) | None => None,
        };
        #[cfg(windows)]
        let place = if let Some(hwnd) = self.chosen_window {
            if platform::browser::shareable_id(hwnd).as_deref() != self.options.window.as_deref() {
                self.sender.close();
                return Err(FrameStep::Finish(Err("the selected window closed or was minimized")));
            }
            let Some(place) = crate::play_on_phone::Place::whole_window(hwnd) else {
                self.sender.close();
                return Err(FrameStep::Finish(Err("the selected window has no visible bounds")));
            };
            Some(place)
        } else {
            place
        };
        if self.watched.is_some() && place.is_none() && self.started.elapsed() < FIND_WINDOW {
            // Not found yet: nothing to show.
            std::thread::sleep(self.frame_interval);
            return Err(FrameStep::Skip);
        }
        if self.watched.is_some() && place.is_none() {
            // The player's window can't be found. Not the screen instead:
            // that would show the phone whatever else is on it.
            tracing::info!(peer = %self.peer.short(), "can't find the player's window; stopping");
            crate::bridge::app::show_message(crate::i18n::tr!(
                "PcMirror",
                "Can't find the player's window. Play the video on this PC again, then turn on Play on phone."
            ));
            return Err(FrameStep::Stop);
        }
        if let Some(place) = place {
            let r = place.on_screen;
            let dims = target_dimensions(
                (r.right - r.left) as u32,
                (r.bottom - r.top) as u32,
                self.options.max_size,
            );
            if self.stream_dims != Some(dims) {
                // A new size (the window moved to full screen, say): a new stream config.
                self.stream_dims = Some(dims);
                self.encoder = None;
            }
            // The window's own pixels, whatever is in front of it; the
            // screen there when Windows can't capture the window.
            if self.window_capture.as_ref().is_none_or(|c| c.window() != place.window()) {
                #[cfg(windows)]
                {
                    self.gpu_nv12 = None;
                }
                self.window_capture = platform::window_capture::WindowCapture::new(place.window())
                    .inspect_err(|e| tracing::info!(error = %e, "can't capture window pixels"))
                    .ok();
                #[cfg(windows)]
                if self.chosen_window.is_some() && self.window_capture.is_none() {
                    self.sender.close();
                    return Err(FrameStep::Finish(Err("Windows could not capture the selected window")));
                }
            }
        }
        Ok(place)
    }

    /// Starts DXGI desktop duplication when the screen is shared and it isn't
    /// running, at most every few seconds.
    #[cfg(windows)]
    fn start_duplication(&mut self) -> FrameStep {
        if self.chosen_window.is_none()
            && self.watched.is_none()
            && !self.gpu_pipeline_disabled
            && self.dxgi_capture.is_none()
            && self.dxgi_retry_after.is_none_or(|at| Instant::now() >= at)
        {
            match DxgiScreenCapture::new(self.screen_area) {
                Ok(capture) => {
                    self.dxgi_capture = Some(capture);
                    self.dxgi_retry_after = None;
                    self.dxgi_wait_started = None;
                }
                Err(error) => {
                    tracing::debug!(%error, "DXGI desktop duplication unavailable; using GDI fallback");
                    self.dxgi_retry_after = Some(Instant::now() + Duration::from_secs(3));
                    // Refused on the secure desktop: a look at it first,
                    // which holds sharing instead of falling back.
                    if platform::secure_desktop::may_be_desktop_switch(error.code()) {
                        self.desktop_looked = None;
                        return FrameStep::Skip;
                    }
                }
            }
        }
        FrameStep::Go
    }

    /// The GPU the picture is on, when it can stay there; an encoder on
    /// another GPU, or on the CPU when it could be on the GPU, is dropped.
    #[cfg(windows)]
    fn gpu_device(&mut self, place: Option<crate::play_on_phone::Place>) -> Option<(ID3D11Device, u64)> {
        let gpu_device = if self.gpu_pipeline_disabled {
            None
        } else if place.is_some() {
            self.window_capture.as_ref().and_then(|c| c.adapter_luid().map(|luid| (c.device().clone(), luid)))
        } else {
            self.dxgi_capture.as_ref().map(|c| (c.device().clone(), c.adapter_luid()))
        };
        if let Some(enc) = self.encoder.as_ref() {
            let mismatch = match (&gpu_device, enc.on_gpu()) {
                (Some((dev, _)), true) => !enc.matches_gpu_device(dev),
                (Some(_), false) => true,
                (None, true) => true,
                (None, false) => false,
            };
            if mismatch {
                self.encoder = None;
            }
        }
        gpu_device
    }

    /// Follows the picture onto the GPU or off it: through the processor, a
    /// monitor's gets no larger than any other screen's.
    #[cfg(windows)]
    fn fit_pipeline(&mut self, on_gpu: bool) {
        let edge = if on_gpu { self.gpu_edge } else { MAX_PC_SCREEN_EDGE };
        if self.edge == edge {
            return;
        }
        self.edge = edge;
        // Players and windows keep their own size (`find_place`), and never get here:
        // only a whole screen can be a monitor.
        let (w, h) = self.screen_dims;
        let dims = dimensions_within(w, h, self.options.max_size, edge);
        if self.stream_dims.is_some_and(|now| now != dims) {
            self.new_size();
        }
    }

    /// The GPU's encoder turned the picture down: a smaller one, if it was larger
    /// than any screen but a monitor gets. False when that wasn't it.
    #[cfg(windows)]
    fn give_gpu_less(&mut self) -> bool {
        let large = self.stream_dims.is_some_and(|(w, h)| w.max(h) > MAX_PC_SCREEN_EDGE);
        if !large || self.gpu_edge <= MAX_PC_SCREEN_EDGE {
            return false;
        }
        tracing::info!("the GPU doesn't encode a picture this large; sending a smaller one");
        self.gpu_edge = MAX_PC_SCREEN_EDGE;
        self.edge = MAX_PC_SCREEN_EDGE;
        self.new_size();
        true
    }

    /// The next frame works out the stream's size again, with an encoder and a
    /// stream config of its own.
    #[cfg(windows)]
    fn new_size(&mut self) {
        self.stream_dims = None;
        self.encoder = None;
        self.gpu_nv12 = None;
    }

    /// The size the stream is encoded at.
    fn stream_size(&mut self) -> (u32, u32) {
        match self.stream_dims {
            Some(dims) => dims,
            None => {
                #[cfg(windows)]
                let (src_w, src_h) = self.screen_dims;
                #[cfg(target_os = "linux")]
                let (src_w, src_h) = primary_screen_dimensions();
                #[cfg(windows)]
                let dims = dimensions_within(src_w, src_h, self.options.max_size, self.edge);
                #[cfg(target_os = "linux")]
                let dims = target_dimensions(src_w, src_h, self.options.max_size);
                self.stream_dims = Some(dims);
                dims
            }
        }
    }

    /// Capture step on Wayland and for the webcam: the next picture, if any.
    #[cfg(target_os = "linux")]
    fn capture_wayland_or_camera(&mut self) -> FrameStep {
        if let (Some(caster), Some(portal)) = (self.wayland.as_mut(), self.portal.as_deref()) {
            // Nothing changed on the screen, and the phone has it: not copied,
            // converted and encoded again just yet.
            if let Some(received) = caster.latest_at() {
                let pointer = portal.draws_pointer().then(gamescope_pointer).flatten();
                let wanted = self.encoder.is_none() || self.force_keyframe.load(Ordering::Relaxed);
                if !self.still.send((received, pointer), wanted, Instant::now()) {
                    std::thread::sleep(self.frame_interval);
                    return FrameStep::Skip;
                }
            }
            match caster.capture(self.runtime, portal, &mut self.bgra) {
                Ok(true) => {
                    if portal.draws_pointer() {
                        let (w, h) = caster.size;
                        if let Some(at) =
                            self.drawn_pointer.place(gamescope_pointer(), (w, h), Instant::now())
                        {
                            draw_cursor_pointer(&mut self.bgra, w, h, at, pointer_scale((w, h)));
                        }
                    }
                    if self.last_video.is_none() && self.encoder.is_some() {
                        self.force_keyframe.store(true, Ordering::Relaxed);
                    }
                    if self.last_video.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(12) {
                        self.capture_failed =
                            Some(anyhow::anyhow!("the video encoder stopped producing frames"));
                        return FrameStep::Stop;
                    }
                }
                Ok(false) => {
                    self.last_video = None;
                    std::thread::sleep(self.frame_interval);
                    return FrameStep::Skip;
                }
                Err(error) => {
                    self.capture_failed = Some(error);
                    return FrameStep::Stop;
                }
            }
        }
        #[cfg(target_os = "linux")]
        if let Some(camera) = self.camera.as_mut() {
            match camera.capture(&mut self.bgra) {
                Ok(true) => {}
                Ok(false) => {
                    std::thread::sleep(self.frame_interval);
                    return FrameStep::Skip;
                }
                Err(error) => {
                    self.capture_failed = Some(error);
                    return FrameStep::Stop;
                }
            }
        }
        FrameStep::Go
    }

    /// Makes a keyframe on request, or (re)starts the encoder when there is
    /// none or it can't make one; a new encoder sends a new stream config.
    fn ensure_encoder(
        &mut self,
        dst_w: u32,
        dst_h: u32,
        #[cfg(windows)] gpu_device: &Option<(ID3D11Device, u64)>,
    ) -> FrameStep {
        // A keyframe on request comes from the running encoder. Rebuilding it (a new
        // stream config plus a full keyframe) is the fallback for encoders that can't.
        let requested_kf = self.force_keyframe.swap(false, Ordering::SeqCst);
        let keyframe_in_place =
            requested_kf && self.encoder.as_mut().is_some_and(|enc| enc.request_keyframe());
        #[cfg(linux_gst_nvenc)]
        let keyframe_in_place = keyframe_in_place
            || if requested_kf && self.nvenc_target.is_some() {
                self.force_keyframe.store(true, Ordering::Relaxed);
                true
            } else {
                false
            };
        let need_reinit = self.encoder.is_none()
            || (requested_kf
                && !keyframe_in_place
                && self.last_reinit.elapsed() >= Duration::from_millis(1400));

        #[cfg(windows)]
        {
            self.keyframe_owed |= requested_kf || need_reinit;
        }
        if need_reinit {
            #[cfg(windows)]
            let init_result = if let Some((ref dev, luid)) = *gpu_device {
                match new_pc_gpu_encoder_with_fallback(
                    &mut self.codec,
                    dst_w,
                    dst_h,
                    self.fps,
                    self.bitrate,
                    dev,
                    luid,
                ) {
                    Ok(enc) => Ok(enc),
                    Err(_) if self.give_gpu_less() => return FrameStep::Skip,
                    Err(error) => {
                        tracing::info!(%error, "D3D11-aware hardware encoder unavailable; using CPU fallback");
                        self.gpu_pipeline_disabled = true;
                        self.gpu_nv12 = None;
                        new_pc_encoder_with_fallback(&mut self.codec, dst_w, dst_h, self.fps, self.bitrate)
                    }
                }
            } else {
                new_pc_encoder_with_fallback(&mut self.codec, dst_w, dst_h, self.fps, self.bitrate)
            };
            #[cfg(all(target_os = "linux", not(linux_gst_nvenc)))]
            let init_result =
                new_pc_encoder_with_fallback(&mut self.codec, dst_w, dst_h, self.fps, self.bitrate);
            #[cfg(linux_gst_nvenc)]
            let init_result = match self.nvenc.take() {
                Some(worker) => Ok(worker),
                None => new_pc_encoder_with_fallback(&mut self.codec, dst_w, dst_h, self.fps, self.bitrate),
            };

            match init_result {
                Ok(enc) => {
                    self.pending_config = Some(MirrorConfig {
                        codec: self.codec.clone(),
                        width: dst_w,
                        height: dst_h,
                        session: nectarlink_core::MIRROR_SCREEN,
                        // Which screen, so a phone that swiped on can drop it (#826).
                        #[cfg(windows)]
                        display: self.selected_display.map(platform::extra_monitor::id_of),
                        #[cfg(not(windows))]
                        display: self.wayland_display,
                    });
                    self.encoder = Some(enc);
                    self.last_reinit = Instant::now();
                    self.stats.rebuilds += 1;
                }
                Err(e) => {
                    tracing::warn!(error = %e, codec = self.codec.as_str(), "PC mirror encoder init failed");
                    #[cfg(target_os = "linux")]
                    if self.wayland.is_some() || self.camera.is_some() {
                        self.capture_failed =
                            Some(anyhow::anyhow!("couldn't initialize the video encoder: {e}"));
                    }
                    return FrameStep::Stop;
                }
            }
        }
        FrameStep::Go
    }

    /// Encode step on the GPU: the picture stays on it from capture to
    /// encoder. `None`: nothing encoded this way (the CPU path runs next).
    #[cfg(windows)]
    fn encode_on_gpu(
        &mut self,
        place: Option<crate::play_on_phone::Place>,
        dst_w: u32,
        dst_h: u32,
        deadline: Instant,
    ) -> Result<Option<GpuEncoded>, FrameStep> {
        Ok(if !self.gpu_pipeline_disabled && self.encoder.as_ref().is_some_and(ScreenEncoder::on_gpu) {
            let mut rebuild_for_cpu = false;
            let mut wait_for_frame = false;
            let mut encoded = None;

            if let Some(place) = place {
                if let Some(capture) = self.window_capture.as_mut() {
                    if let Some((dev, src_tex)) = capture.latest_texture(place.in_window) {
                        match convert_to_gpu_nv12(&mut self.gpu_nv12, dev, src_tex, dst_w, dst_h) {
                            Ok(frame) => {
                                let time_us = self.started.elapsed().as_micros() as u64;
                                let hns = (time_us * 10) as i64;
                                if let Some(enc) = self.encoder.as_mut() {
                                    encoded = Some((
                                        time_us,
                                        encode_gpu_frame(enc, frame, hns, self.dur_hns, self.stop),
                                    ));
                                }
                            }
                            Err(error) => {
                                tracing::info!(%error, "GPU BGRA-to-NV12 unavailable; falling back to CPU pipeline");
                                self.gpu_pipeline_disabled = true;
                                self.gpu_nv12 = None;
                                rebuild_for_cpu = true;
                            }
                        }
                    } else {
                        wait_for_frame = true;
                    }
                }
            } else if let Some(dxgi) = self.dxgi_capture.as_mut() {
                let dev = dxgi.device().clone();
                match dxgi.acquire_texture() {
                    // Nothing changed on the screen, and the phone has it.
                    Ok(Some(picture))
                        if !self.still.send(picture.number, self.keyframe_owed, Instant::now()) =>
                    {
                        self.dxgi_wait_started = None;
                        wait_for_frame = true;
                    }
                    Ok(Some(picture)) => {
                        self.dxgi_wait_started = None;
                        self.keyframe_owed = false;
                        match convert_to_gpu_nv12(&mut self.gpu_nv12, &dev, picture.texture, dst_w, dst_h) {
                            Ok(frame) => {
                                let time_us = self.started.elapsed().as_micros() as u64;
                                let hns = (time_us * 10) as i64;
                                if let Some(enc) = self.encoder.as_mut() {
                                    encoded = Some((
                                        time_us,
                                        encode_gpu_frame(enc, frame, hns, self.dur_hns, self.stop),
                                    ));
                                }
                            }
                            Err(error) => {
                                tracing::info!(%error, "GPU BGRA-to-NV12 unavailable; falling back to CPU pipeline");
                                self.gpu_pipeline_disabled = true;
                                self.gpu_nv12 = None;
                                rebuild_for_cpu = true;
                            }
                        }
                    }
                    Ok(None) => {
                        if self.dxgi_wait_started.get_or_insert_with(Instant::now).elapsed()
                            >= Duration::from_millis(500)
                        {
                            self.dxgi_capture = None;
                            self.dxgi_wait_started = None;
                            self.dxgi_retry_after = Some(Instant::now() + Duration::from_secs(3));
                            self.gpu_nv12 = None;
                            rebuild_for_cpu = true;
                        } else {
                            wait_for_frame = true;
                        }
                    }
                    Err(error)
                        if platform::secure_desktop::may_be_desktop_switch(error.code())
                            && self.dxgi_lost_at.is_none_or(|at| at.elapsed() >= Duration::from_secs(2)) =>
                    {
                        // The desktop switched (Windows' secure desktop,
                        // #1110) or its display mode changed: a look at the
                        // desktop, then a new duplication, not GDI. Lost
                        // again straight away, it falls back as below.
                        tracing::info!(%error, "DXGI screen capture lost; starting it again");
                        self.dxgi_lost_at = Some(Instant::now());
                        self.dxgi_capture = None;
                        self.dxgi_wait_started = None;
                        self.dxgi_retry_after = None;
                        self.gpu_nv12 = None;
                        self.desktop_looked = None;
                        wait_for_frame = true;
                    }
                    Err(error) => {
                        tracing::info!(%error, "DXGI screen capture unavailable; falling back to GDI");
                        // An adapter without rotation support will not recover on retry.
                        self.gpu_pipeline_disabled |= error.code() == E_NOTIMPL;
                        self.dxgi_capture = None;
                        self.dxgi_wait_started = None;
                        self.dxgi_retry_after = Some(Instant::now() + Duration::from_secs(2));
                        self.gpu_nv12 = None;
                        rebuild_for_cpu = true;
                    }
                }
            }

            if rebuild_for_cpu {
                self.encoder = None;
                return Err(FrameStep::Skip);
            }
            if wait_for_frame {
                if let Some(rem) = deadline.checked_duration_since(Instant::now()) {
                    std::thread::sleep(rem);
                }
                return Err(FrameStep::Skip);
            }
            encoded
        } else {
            None
        })
    }

    /// Publish step: sends what the encoder made, adapts the bitrate to the
    /// link, and handles a failed encode (another encoder, H.264, or a rebuild).
    /// `dst_w` and `dst_h` are the stream's size, for another encoder.
    #[cfg_attr(not(any(windows, linux_ffmpeg_video, linux_gst_nvenc)), allow(unused_variables))]
    fn publish(&mut self, result: Option<Encoded>, dst_w: u32, dst_h: u32) -> FrameStep {
        if let Some(result) = result
            && let Some(enc) = self.encoder.as_mut()
        {
            match result {
                Ok(packets) => {
                    #[cfg(windows)]
                    if !packets.is_empty() {
                        // A topology change during GDI capture can invalidate its desktop coordinates.
                        if self
                            .selected_display
                            .is_some_and(|display| display.current_area() != self.screen_area)
                        {
                            self.force_keyframe.store(true, Ordering::SeqCst);
                            return FrameStep::Skip;
                        }
                        self.window_has_video = true;
                    }
                    #[cfg(target_os = "linux")]
                    if !packets.is_empty() {
                        self.last_video = Some(Instant::now());
                    }
                    let mut send_failed = false;
                    if !packets.is_empty()
                        && let Some(cfg) = self.pending_config.take()
                    {
                        if matches!(
                            self.sender.send(PacketKind::Config, 0, cfg.to_cbor()),
                            MirrorSend::Closed
                        ) {
                            return FrameStep::Stop;
                        }
                        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(active) = active.as_mut().filter(|s| Arc::ptr_eq(&s.stop, self.stop)) {
                            active.video_ready = true;
                        }
                        drop(active);
                        #[cfg(target_os = "linux")]
                        if self.options.monitor.is_some() && crate::pc_viewers::is_pc(&self.peer) {
                            let (peer, runtime) = (self.peer, self.runtime);
                            self.lock_watch.get_or_insert_with(|| LockWatch::start(runtime, peer));
                        }
                    }
                    for (time_us, is_keyframe, bytes) in packets {
                        let kind = if is_keyframe { PacketKind::Keyframe } else { PacketKind::Frame };
                        let len = bytes.len();
                        match self.sender.send(kind, time_us, bytes) {
                            MirrorSend::Queued => {
                                self.stats.frames += 1;
                                self.stats.bytes += len as u64;
                                if is_keyframe {
                                    self.stats.keyframes += 1;
                                }
                            }
                            MirrorSend::Dropped => self.stats.dropped += 1,
                            MirrorSend::NeedKeyframe => {
                                self.stats.dropped += 1;
                                self.last_drop = Some(Instant::now());
                                self.force_keyframe.store(true, Ordering::SeqCst);
                                // The link is slower than the stream: ask for less, at most every
                                // 2 s. A phone that reports what it gets lets this be measured instead.
                                if !self.link_measured
                                    && self.last_rate_change.elapsed() >= Duration::from_secs(2)
                                {
                                    let lower = (self.bitrate / 4 * 3).max(MIN_BITRATE);
                                    if lower < self.bitrate && enc.set_bitrate(lower) {
                                        self.bitrate = lower;
                                        self.last_rate_change = Instant::now();
                                    }
                                }
                            }
                            MirrorSend::Closed => {
                                send_failed = true;
                                break;
                            }
                        }
                    }
                    if send_failed {
                        return FrameStep::Stop;
                    }
                    // Video got ahead of the link, which says how much it carries. Leave
                    // room for sound and keyframes, and at most halve it: one bad moment
                    // on Wi-Fi shouldn't leave the picture blurry for a minute.
                    if let Some(rate) = self.sender.link_rate() {
                        self.link_measured = true;
                        self.last_drop = Some(Instant::now());
                        if self.last_rate_change.elapsed() >= Duration::from_secs(1) {
                            let room = u32::try_from(rate / 10 * 7).unwrap_or(u32::MAX);
                            let lower = room.max(self.bitrate / 2).max(MIN_BITRATE);
                            if lower < self.bitrate && enc.set_bitrate(lower) {
                                self.bitrate = lower;
                                self.last_rate_change = Instant::now();
                            }
                        }
                    }
                    // Clean for 10 s: step the bitrate back up toward what the phone asked for.
                    let clean = self.last_drop.is_none_or(|t| t.elapsed() >= Duration::from_secs(10));
                    if clean
                        && self.bitrate < self.max_bitrate
                        && self.last_rate_change.elapsed() >= Duration::from_secs(10)
                    {
                        let higher = (self.bitrate / 4 * 5).min(self.max_bitrate);
                        if enc.set_bitrate(higher) {
                            self.bitrate = higher;
                            self.last_rate_change = Instant::now();
                        }
                    }
                }
                Err(e) => {
                    if self.stop.load(Ordering::Relaxed) {
                        return FrameStep::Stop;
                    }
                    #[cfg(windows)]
                    enc.note_failure(&e);
                    #[cfg(linux_gst_nvenc)]
                    if let (Some(target), Some(portal)) = (self.nvenc_target.take(), self.portal.as_deref()) {
                        tracing::warn!(error = %e, "NVENC worker failed; using raw Wayland capture");
                        self.encoder = None;
                        let asked = self.wayland_asked;
                        match WaylandScreenCaster::start(self.runtime, portal, target, (dst_w, dst_h), asked)
                        {
                            Ok(caster) => {
                                self.wayland = Some(caster);
                                return FrameStep::Skip;
                            }
                            Err(error) => {
                                self.capture_failed = Some(error);
                                return FrameStep::Stop;
                            }
                        }
                    }
                    #[cfg(linux_ffmpeg_video)]
                    if enc.next_encoder(&self.codec, dst_w, dst_h, self.fps, self.bitrate) {
                        tracing::warn!(error = %e, codec = self.codec.as_str(), "Video encoding failed; trying another encoder");
                        self.stats.rebuilds += 1;
                        return FrameStep::Skip;
                    }
                    #[cfg(windows)]
                    let on_gpu = enc.on_gpu();
                    #[cfg(windows)]
                    if ScreenEncoder::next_encoder(
                        &mut self.encoder,
                        &self.codec,
                        dst_w,
                        dst_h,
                        self.fps,
                        self.bitrate,
                    ) {
                        tracing::warn!(error = %e, codec = self.codec.as_str(), "Video encoding failed; trying another encoder");
                        self.stats.rebuilds += 1;
                        return FrameStep::Skip;
                    }
                    #[cfg(windows)]
                    if on_gpu && self.codec == "h264" && self.give_gpu_less() {
                        return FrameStep::Skip;
                    }
                    #[cfg(windows)]
                    if on_gpu && self.codec == "h264" {
                        tracing::warn!(error = %e, "GPU H.264 encoding failed; falling back to CPU pipeline");
                        self.gpu_pipeline_disabled = true;
                        self.gpu_nv12 = None;
                        self.encoder = None;
                        return FrameStep::Skip;
                    }
                    if self.codec == "h265" {
                        tracing::warn!(error = %e, "HEVC screen encoding failed; using H.264");
                        self.codec = "h264".into();
                    } else {
                        tracing::warn!(error = %e, "PC mirror frame encode error; rebuilding the encoder");
                    }
                    self.encoder = None;
                }
            }
        }
        FrameStep::Go
    }

    /// Logs what went out every 10 seconds.
    fn log_stats(&mut self) {
        if self.stats_since.elapsed() >= Duration::from_secs(10) {
            let secs = self.stats_since.elapsed().as_secs_f64();
            tracing::info!(
                peer = %self.peer.short(),
                fps = (self.stats.frames as f64 / secs * 10.0).round() / 10.0,
                kbps = (self.stats.bytes as f64 * 8.0 / secs / 1000.0) as u64,
                keyframes = self.stats.keyframes,
                dropped = self.stats.dropped,
                rebuilds = self.stats.rebuilds,
                bitrate = self.bitrate,
                "sharing this PC's screen"
            );
            self.stats = Stats::default();
            self.stats_since = Instant::now();
        }
    }

    /// Teardown: on Linux, a stream that dropped out from under Wayland or
    /// the webcam is a failure; then the stream to the phone is closed.
    fn finish(self) -> Result<(), CaptureError> {
        #[cfg(target_os = "linux")]
        {
            let mut capture_failed = self.capture_failed;
            if (self.wayland_dims.is_some() || self.camera_dims.is_some())
                && self.sender.is_closed()
                && !self.stop.load(Ordering::Acquire)
            {
                capture_failed.get_or_insert_with(|| anyhow::anyhow!("the video stream disconnected"));
            }
            if let Some(error) = capture_failed {
                self.sender.close();
                return Err(error);
            }
        }
        tracing::info!(peer = %self.peer.short(), "stopped sharing this PC's screen");
        self.sender.close();
        Ok(())
    }
}

/// The longer side a viewer's request may get, where the GPU encodes it.
fn monitor_edge(options: &MirrorStart) -> u32 {
    if options.monitor.is_some() { MAX_MONITOR_EDGE } else { MAX_PC_SCREEN_EDGE }
}

/// The size of a monitor made for a phone: as large as the picture it gets.
#[cfg(target_os = "linux")]
fn phone_monitor_size(monitor: nectarlink_core::MirrorMonitor, max_size: u32) -> (u32, u32) {
    dimensions_within(monitor.width, monitor.height, max_size, MAX_PC_SCREEN_EDGE)
}

/// What a failed encode reports.
#[cfg(windows)]
type EncodeError = windows::core::Error;
#[cfg(target_os = "linux")]
type EncodeError = String;

/// A picture encoded on the GPU: its time, and the encoder's packets (each
/// a keyframe or not, and its bytes).
#[cfg(windows)]
type GpuEncoded = (u64, windows::core::Result<Vec<(bool, Vec<u8>)>>);

/// A frame's packets for the phone (each with its time, whether it's a
/// keyframe, and its bytes), or why the encoder failed.
type Encoded = Result<Vec<(u64, bool, Vec<u8>)>, EncodeError>;

/// Notes the screen area shown, so taps land there.
#[cfg(windows)]
fn set_area(stop: &Arc<AtomicBool>, area: Option<RECT>) {
    let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(active) = active.as_mut().filter(|s| Arc::ptr_eq(&s.stop, stop)) {
        active.area = area;
    }
}

/// The size of the screen area shown, or of the main screen.
#[cfg(windows)]
fn screen_size(area: Option<RECT>) -> (u32, u32) {
    area.map_or_else(primary_screen_dimensions, |r| {
        ((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32)
    })
}

/// `no_monitor`: a phone wanted to be a monitor, and there's no screen for that.
fn finish_failed_capture(
    peer: DeviceId,
    stop: &Arc<AtomicBool>,
    error: &dyn std::fmt::Display,
    no_monitor: bool,
) {
    let code = if no_monitor {
        nectarlink_core::MIRROR_NOTICE_PC_NO_MONITOR
    } else {
        nectarlink_core::MIRROR_NOTICE_PC_CAPTURE_FAILED
    };
    let run = {
        let active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        active.as_ref().filter(|s| Arc::ptr_eq(&s.stop, stop)).and_then(|s| s.run)
    };
    if cleanup_session(stop) && !stop.load(Ordering::Acquire) {
        tracing::warn!(peer = %peer.short(), error = %format_args!("{error:#}"), "PC screen capture failed");
        if let Some(node) = core_host::node() {
            core_host::spawn(async move {
                // A retry can take over while resources from the old attempt close.
                if active_peer() != Some(peer) {
                    let _ = node.mirror_notice_run(peer, nectarlink_core::MIRROR_SCREEN, code, run).await;
                }
            });
        }
    }
}

/// Whether a sharing sends the PC's sound to the phone: always while it
/// watches a player (Play on phone), and with the screen when the phone
/// asked for it (Sound on phone).
pub(crate) fn sends_sound(options: &MirrorStart) -> bool {
    options.watch.is_some() || options.audio
}

/// The PC's sound going to a phone that watches one of its players, or
/// views the screen with Sound on phone (as Phone speaker sends it), for
/// as long as this lives; then as before. The PC's speakers go quiet
/// meanwhile if the user wants (#1082): on Windows the sound to the phone
/// mutes them, as for Phone speaker (`pc_audio_stream`); on Linux, this.
/// A restart starts a new one before the old one ends, so only the newest ends it.
struct SoundToPhone {
    generation: u64,
}

/// Counts them; held while one starts or ends, so an old one's end can't come
/// in between.
static NEWEST: Mutex<u64> = Mutex::new(0);

impl SoundToPhone {
    fn start(peer: DeviceId) -> SoundToPhone {
        let mut newest = NEWEST.lock().unwrap_or_else(|e| e.into_inner());
        *newest += 1;
        #[cfg(target_os = "linux")]
        crate::pc_mute::hold();
        crate::pc_audio_stream::set_viewer(Some(peer));
        SoundToPhone { generation: *newest }
    }
}

impl Drop for SoundToPhone {
    fn drop(&mut self) {
        let newest = NEWEST.lock().unwrap_or_else(|e| e.into_inner());
        if *newest != self.generation {
            return;
        }
        crate::pc_audio_stream::set_viewer(None);
        // Unmuted only if this muted them.
        #[cfg(target_os = "linux")]
        crate::pc_mute::release();
    }
}

/// How long a phone whose view just ended may come back to it on a one-time
/// allow: a phone that turns starts its view anew.
const COMES_BACK: Duration = Duration::from_secs(10);

/// A one-time allow ends with its view, also when the phone only closed the
/// stream and never said it stopped.
fn end_one_time_allow_later(peer: DeviceId, camera: bool) {
    core_host::spawn(async move {
        tokio::time::sleep(COMES_BACK).await;
        let viewing = ACTIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|s| s.peer == peer && s.camera == camera && !s.watching);
        if viewing {
            return;
        }
        let Some(node) = core_host::node() else { return };
        if camera {
            node.set_pc_camera_session_allowed(peer, false);
        } else {
            node.pc_view_over(peer);
        }
    });
}

fn cleanup_session(stop: &Arc<AtomicBool>) -> bool {
    let removed = {
        let mut guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().is_some_and(|s| Arc::ptr_eq(&s.stop, stop)) {
            guard.take().map(|s| (s.peer, s.camera, s.watching))
        } else {
            None
        }
    };
    if let Some((peer, camera, watching)) = removed {
        if !watching {
            end_one_time_allow_later(peer, camera);
        }
        #[cfg(windows)]
        platform::input::set_absolute_area(None);
        release_held_input(peer);
        let _ = crate::input_share::leave_remote_for(peer);
        core_host::host().hub.changed(crate::state::Changes::REMOTE);
        core_host::refresh_capabilities();
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests;

#[cfg(all(test, windows))]
mod monitor_trial;
