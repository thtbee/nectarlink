// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(unsafe_code)]

pub(crate) const MAX_PC_SCREEN_EDGE: u32 = 2560;
pub(crate) const MAX_PC_SCREEN_FPS: u32 = 90;

#[cfg(windows)]
use std::mem::{ManuallyDrop, size_of};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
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
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
            DESKTOPHORZRES, DESKTOPVERTRES, DeleteDC, DeleteObject, GetDC, GetDIBits, GetDeviceCaps,
            HALFTONE, ReleaseDC, SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
        },
    },
    Media::MediaFoundation::{
        CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncCommonRateControlMode,
        CODECAPI_AVEncMPVDefaultBPictureCount, CODECAPI_AVEncMPVGOPSize,
        CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVLowLatencyMode, ICodecAPI, IMF2DBuffer,
        IMF2DBuffer2, IMFActivate, IMFAsyncCallback, IMFAsyncCallback_Impl, IMFAsyncResult,
        IMFAttributes, IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaEventGenerator, IMFMediaType,
        IMFSample, IMFShutdown, IMFTransform, MEError, METransformDrainComplete, METransformHaveOutput,
        METransformNeedInput, MF_E_NOTACCEPTING, MF_E_OPERATION_CANCELLED, MF_E_SHUTDOWN,
        MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE, MF_LOW_LATENCY, MF_MT_AVG_BITRATE,
        MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
        MF_MT_MPEG_SEQUENCE_HEADER, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_SA_D3D11_AWARE,
        MF_TRANSFORM_ASYNC, MF_TRANSFORM_ASYNC_UNLOCK, MF2DBuffer_LockFlags_Write, MFCreate2DMediaBuffer,
        MFCreateAlignedMemoryBuffer, MFCreateAttributes, MFCreateDXGIDeviceManager,
        MFCreateDXGISurfaceBuffer, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
        MFCreateTrackedSample, MFMediaType_Video, MFSampleExtension_CleanPoint,
        MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_ADAPTER_LUID, MFT_ENUM_FLAG_ASYNCMFT,
        MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_LOCALMFT, MFT_ENUM_FLAG_SORTANDFILTER,
        MFT_ENUM_FLAG_SYNCMFT, MFT_FRIENDLY_NAME_Attribute, MFT_MESSAGE_COMMAND_DRAIN,
        MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_END_OF_STREAM,
        MFT_MESSAGE_NOTIFY_END_STREAMING, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
        MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES,
        MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFT_REGISTER_TYPE_INFO, MFT_TRANSFORM_CLSID_Attribute,
        MFTEnum2, MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoFormat_NV12,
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
use crate::{core_host, platform};
#[cfg(target_os = "linux")]
use platform::screen_portal::{ScreenPortal, ScreenSource};

struct ActiveSession {
    peer: DeviceId,
    stop: Arc<AtomicBool>,
    force_keyframe: Arc<AtomicBool>,
    /// Play on phone: the phone watches a player, and its input is ignored.
    watching: bool,
    window: Option<String>,
    /// The PC's webcam instead of its screen: view only, as a window is.
    camera: bool,
    video_ready: bool,
    /// The screen shown, when it isn't the main one (#442): taps land there.
    #[cfg(windows)]
    area: Option<RECT>,
    #[cfg(target_os = "linux")]
    input_portal: Option<Arc<platform::input::RemoteDesktopPortal>>,
    #[cfg(target_os = "linux")]
    wayland: Option<WaylandSelection>,
}

static ACTIVE: Mutex<Option<ActiveSession>> = Mutex::new(None);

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
    core_host::node()
        .and_then(|n| n.device_toggles(peer).ok())
        .is_some_and(|toggles| toggles.iter().any(|(k, v)| *k == "remote_input" && *v))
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
    let (resolution, fps) = crate::settings::pc_screen_quality();
    apply_screen_quality(&mut options, resolution, fps);
    #[cfg(target_os = "linux")]
    let use_portal = options.watch.is_none() && !options.camera && pipewire_screen();
    let (previous, stop, force_keyframe) = {
        let mut guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(target_os = "linux")]
        if use_portal {
            if let Some(active) = guard.as_mut().filter(|s| s.peer == peer)
                && let Some(wayland) = active.wayland.as_mut().filter(|s| !s.closing)
            {
                return wayland.replace_with(options);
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
                && let Some(node) = core_host::node()
            {
                node.set_pc_mirror_session_allowed(previous.peer, false);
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
            video_ready: false,
            #[cfg(windows)]
            area: None,
            #[cfg(target_os = "linux")]
            input_portal: None,
            #[cfg(target_os = "linux")]
            wayland: use_portal.then(WaylandSelection::default),
        });
        (previous, stop, force_keyframe)
    };
    if let Some(previous) = previous {
        release_held_input();
        crate::input_share::leave_remote();
        // A separate stop could arrive after switching back to this phone.
        // On Wayland the old worker already closes its video stream.
        #[cfg(target_os = "linux")]
        let send_stop = previous.wayland.is_none();
        #[cfg(windows)]
        let send_stop = true;
        if previous.peer != peer && send_stop {
            notify_stopped(previous.peer, previous.camera);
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
    let stopped = {
        let mut guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().is_some_and(|s| &s.peer == peer)
            && let Some(s) = guard.take()
        {
            s.stop.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    };
    if stopped {
        release_held_input();
        crate::input_share::leave_remote();
        core_host::host().hub.changed(crate::state::Changes::REMOTE);
        core_host::refresh_capabilities();
    }
}

/// Stops `peer`'s view of this PC's screen (or a player), leaving a webcam view alone.
pub fn stop_screen_for(peer: &DeviceId) {
    if take_session(peer, |s| !s.camera) {
        release_held_input();
        crate::input_share::leave_remote();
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

/// Stops any active PC-to-phone mirroring session.
pub fn stop_all() {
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
        release_held_input();
        crate::input_share::leave_remote();
        notify_stopped(peer, camera);
        core_host::host().hub.changed(crate::state::Changes::REMOTE);
        core_host::refresh_capabilities();
    }
}

/// Lets go of whatever the viewer held down: mouse buttons, and the pen.
fn release_held_input() {
    platform::input::release_held_buttons();
    crate::pen_player::release();
}

/// Tells `peer` its view ended here, and ends that view's one-time allow:
/// the webcam's with `camera`, else the screen's.
fn notify_stopped(peer: DeviceId, camera: bool) {
    if let Some(node) = core_host::node() {
        if camera {
            node.set_pc_camera_session_allowed(peer, false);
        } else {
            node.set_pc_mirror_session_allowed(peer, false);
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
        return;
    }
    #[cfg(target_os = "linux")]
    let (input_portal, scoped_pointer);
    {
        let guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(active) = guard.as_ref().filter(|s| {
            s.peer == *peer && !s.watching && s.window.is_none() && !s.camera && s.video_ready
        }) else {
            return;
        };
        #[cfg(target_os = "linux")]
        {
            if active.wayland.as_ref().is_some_and(|s| s.view_only) {
                return;
            }
            scoped_pointer = active.wayland.as_ref().is_some_and(|s| s.multiple_sources)
                && matches!(&input, MirrorInput::Touch { .. } | MirrorInput::Scroll { .. });
            input_portal = active.input_portal.clone();
        }
        // Taps go to the screen this session shows, whatever another
        // session set before it.
        #[cfg(windows)]
        platform::input::set_absolute_area(active.area);
    }
    #[cfg(target_os = "linux")]
    if scoped_pointer {
        if !remote_input_allowed(*peer) {
            return;
        }
        // The phone has this PC's input now, as with any other input.
        let _ = crate::input_share::enter_remote(*peer);
        // A global pointer fallback could act on a different monitor.
        if let Some(portal) = input_portal {
            portal.screencast_pointer(input, || {
                // This input may have waited for an earlier portal call to finish.
                remote_input_allowed(*peer)
                    && ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| {
                        s.input_portal.as_ref().is_some_and(|current| Arc::ptr_eq(current, &portal))
                            && s.wayland.as_ref().is_some_and(|w| w.pending.is_none())
                    })
            });
        }
        return;
    }
    if !remote_input_allowed(*peer) {
        return;
    }
    // Nothing from here reaches Windows' secure desktop (a UAC prompt, the
    // lock screen, #1110): input waits, and carries on once it's gone.
    #[cfg(windows)]
    if !platform::input::desktop_ready() {
        return;
    }
    let _ = crate::input_share::enter_remote(*peer);
    let inject = || match input {
        MirrorInput::Touch { action, x, y, pointer: 0 } => {
            platform::input::mirror_touch(action, x, y);
        }
        // This PC has one pointer, and offers no more (`mirror.touch.multi`).
        MirrorInput::Touch { .. } => {}
        MirrorInput::Scroll { x, y, dx, dy } => {
            platform::input::move_absolute(x, y);
            platform::input::scroll(dx, dy);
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
        MirrorInput::Gamepad { .. } => {}
    };
    #[cfg(windows)]
    inject();
    #[cfg(target_os = "linux")]
    platform::input::with_screencast_input(input_portal, inject);
}

/// Moves the pen tablet for the stylus of the phone viewing this PC's
/// screen (`mirror.pen`, `Platform::mirror_pen`): only while it views the
/// whole screen, not a player or one window.
pub fn handle_pen(peer: &DeviceId, samples: &[nectarlink_core::PenSample]) {
    let viewing = {
        let guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        let active = guard.as_ref().filter(|s| {
            s.peer == *peer && !s.watching && s.window.is_none() && !s.camera && s.video_ready
        });
        // The pen draws on the screen this session shows, whatever
        // another session set before it.
        #[cfg(windows)]
        if let Some(active) = active {
            platform::input::set_absolute_area(active.area);
        }
        active.is_some()
    };
    if !viewing {
        return;
    }
    // Not on Windows' secure desktop, which takes no input from this app
    // (#1110): a pen down is lifted at once, so it isn't left pressed
    // when the desktop comes back.
    #[cfg(windows)]
    if !platform::input::desktop_ready() {
        crate::pen_player::take_away();
        return;
    }
    // A pen that only went away (the phone saying it has one) takes
    // nothing over.
    if samples.iter().any(nectarlink_core::PenSample::is_near) {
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
            crate::bridge::app::request_activation();
        }
        _ => {}
    }
}

/// Computes target encoder dimensions (multiples of 16) fitting within `max_size`.
pub(crate) fn target_dimensions(src_w: u32, src_h: u32, max_size: u32) -> (u32, u32) {
    let max_edge = max_size.clamp(320, MAX_PC_SCREEN_EDGE) as f64;
    let sw = src_w.max(64) as f64;
    let sh = src_h.max(64) as f64;
    let longest = sw.max(sh);
    let scale = if longest > max_edge { max_edge / longest } else { 1.0 };
    let w = (((sw * scale).round() as u32) / 16).max(4) * 16;
    let h = (((sh * scale).round() as u32) / 16).max(4) * 16;
    (w, h)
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
            finish_failed_capture(peer, &stop, &error);
        } else {
            cleanup_session(&stop);
        }
        return;
    }
    #[cfg(target_os = "linux")]
    if options.camera {
        if let Err(error) = run_camera_session(&node, peer, &options, &stop, &force_keyframe) {
            finish_failed_capture(peer, &stop, &error);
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
        Err(error) => finish_failed_capture(peer, &stop, &error),
    }
}

/// One stream to the phone. On Wayland, `portal` is the session the
/// capture runs in; it stays open for the next capture after a switch.
fn capture_once(
    node: &Node,
    peer: DeviceId,
    options: &MirrorStart,
    stop: &Arc<AtomicBool>,
    force_keyframe: &AtomicBool,
    #[cfg(target_os = "linux")] mut portal: Option<&mut ScreenPortal>,
) -> Result<(), CaptureError> {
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
    let mut codec = if node.mirror_codecs(peer).is_ok_and(|codecs| codecs.iter().any(|c| c == "h265")) {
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
    let (mut wayland, wayland_dims) = if let Some(portal) = portal.as_deref_mut() {
        anyhow::ensure!(!portal.is_closed(), "the Wayland portal closed the screen sharing session");
        if wayland_replacement_pending(stop) {
            return Ok(());
        }
        let source = match options.display {
            Some(id) => portal.sources.iter().find(|s| s.id == id),
            None => portal.sources.first(),
        }
        .copied()
        .ok_or_else(|| anyhow::anyhow!("that monitor isn't shared in this Wayland session"))?;
        let (w, h) = source.size.unwrap_or((1920, 1080));
        let dims = target_dimensions(w, h, options.max_size);
        {
            let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(active) = active.as_mut().filter(|s| Arc::ptr_eq(&s.stop, stop)) {
                active.input_portal = portal.input_portal(source);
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
                .map(|target| WaylandScreenCaster::start(runtime, portal, target, dims))
                .transpose()?
        };
        (caster, Some(dims))
    } else {
        (None, None)
    };
    // The PC's webcam instead of its screen, at its own shape.
    #[cfg(target_os = "linux")]
    let (mut camera, camera_dims) = if options.camera {
        let found = platform::pc_camera::find()
            .ok_or_else(|| anyhow::anyhow!("this PC has no webcam to share"))?;
        let dims = target_dimensions(found.width, found.height, options.max_size);
        (Some(platform::pc_camera::CameraCapture::start(&found, dims)?), Some(dims))
    } else {
        (None, None)
    };

    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    if portal.is_some() && wayland_replacement_pending(stop) {
        return Ok(());
    }
    let sender = match runtime.block_on(node.mirror_open(peer)) {
        Ok(sender) => sender,
        Err(error) => {
            tracing::warn!(peer = %peer.short(), %error, "couldn't open PC mirror stream to phone");
            #[cfg(target_os = "linux")]
            if wayland_dims.is_some() {
                return Err(error.into());
            }
            return Ok(());
        }
    };

    // Pin the monitor for the life of the stream, including default requests.
    #[cfg(windows)]
    let selected_display = if chosen_window.is_none() && options.watch.is_none() {
        platform::browser::use_physical_pixels();
        let Some(display) = platform::displays::for_capture(options.display) else {
            sender.close();
            return Err("the selected screen is unavailable");
        };
        Some(display)
    } else {
        None
    };
    #[cfg(windows)]
    let set_area = |area: Option<RECT>| {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = active.as_mut().filter(|s| Arc::ptr_eq(&s.stop, stop)) {
            active.area = area;
        }
    };
    #[cfg(windows)]
    let mut screen_area = selected_display.map(|display| display.rect);
    #[cfg(windows)]
    let screen_size = |area: Option<RECT>| {
        area.map_or_else(primary_screen_dimensions, |r| {
            ((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32)
        })
    };
    #[cfg(windows)]
    let mut screen_dims = screen_size(screen_area);
    #[cfg(windows)]
    set_area(screen_area);
    #[cfg(target_os = "linux")]
    let screen_area: Option<()> = None;

    // Give the phone's PcMirrorView TextureView and MediaCodec a brief moment to
    // mount before sending the initial MirrorConfig and IDR keyframe.
    std::thread::sleep(Duration::from_millis(120));

    // Lowered when the link can't keep up (frames dropped to hold the delay down),
    // raised back once it has been clean for a while.
    let mut bitrate = max_bitrate;
    let frame_interval = Duration::from_micros(1_000_000 / u64::from(fps));
    let dur_hns = (10_000_000 / u64::from(fps)) as i64;

    let mut bgra = Vec::new();
    let mut nv12 = Vec::new();
    #[cfg(windows)]
    let mut stream_dims: Option<(u32, u32)> = None;
    #[cfg(target_os = "linux")]
    let mut stream_dims = wayland_dims.or(camera_dims);
    #[cfg(target_os = "linux")]
    let mut drawn_pointer = DrawnPointer::default();
    let mut encoder: Option<ScreenEncoder> = None;
    // The stream's config goes to the phone with the encoder's first
    // packet, not before: an encoder that fails to start, and the next
    // one tried, don't leave the phone set up for a stream that never comes.
    let mut pending_config: Option<MirrorConfig> = None;
    let started = Instant::now();
    let mut last_reinit = Instant::now() - Duration::from_secs(5);
    let mut last_drop: Option<Instant> = None;
    let mut last_rate_change = Instant::now();
    let mut link_measured = false;
    let mut stats = Stats::default();
    let mut stats_since = Instant::now();
    // Play on phone: the player's picture instead of the screen, and the
    // PC's sound to that phone while it watches. The picture's place comes
    // in physical pixels; so does this thread's capture.
    if options.watch.is_some() {
        platform::browser::use_physical_pixels();
    }
    let watched = options.watch.as_deref().map(crate::play_on_phone::Watched::follow);
    let mut window_capture: Option<platform::window_capture::WindowCapture> = None;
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
    let mut dxgi_capture: Option<DxgiScreenCapture> = None;
    #[cfg(windows)]
    let mut dxgi_retry_after: Option<Instant> = None;
    #[cfg(windows)]
    let mut dxgi_wait_started: Option<Instant> = None;
    #[cfg(windows)]
    let mut gpu_nv12: Option<GpuFrameConverter> = None;
    #[cfg(windows)]
    let mut gpu_pipeline_disabled = false;
    // Windows' secure desktop (#1110): whether it's up, which status the
    // phone has for it (the lock screen or not), and when it was last
    // looked for (`None`: look now, as when duplication was just lost).
    #[cfg(windows)]
    let mut secure_desktop = platform::secure_desktop::Watch::new();
    #[cfg(windows)]
    let mut told_locked: Option<bool> = None;
    #[cfg(windows)]
    let mut desktop_looked: Option<Instant> = None;
    #[cfg(windows)]
    let mut dxgi_lost_at: Option<Instant> = None;
    // Statuses go out in order, one at a time from one task, so "back"
    // never overtakes the prompt it ends, and capture never waits on the
    // phone for them. The task ends with this loop, when `tell_viewer`
    // is dropped.
    #[cfg(windows)]
    let tell_viewer = {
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
        move |code: &'static str| {
            let _ = notices.send(code);
        }
    };
    #[cfg(target_os = "linux")]
    let mut capture_failed = None;
    #[cfg(target_os = "linux")]
    let mut last_video = None;
    #[cfg(windows)]
    let mut window_has_video = false;
    let mut deadline = Instant::now();
    while !stop.load(Ordering::Relaxed) && !sender.is_closed() {
        deadline = frame_deadline(Instant::now(), deadline, frame_interval);
        #[cfg(windows)]
        if chosen_window.is_some() && !window_has_video && started.elapsed() >= Duration::from_secs(12) {
            sender.close();
            return Err("the selected window did not produce video");
        }
        #[cfg(target_os = "linux")]
        if let Some(portal) = portal.as_deref_mut() {
            if portal.is_closed() {
                capture_failed =
                    Some(anyhow::anyhow!("the Wayland portal closed the screen sharing session"));
                break;
            }
            if wayland_replacement_pending(stop) {
                break;
            }
        }

        #[cfg(windows)]
        if let Some(display) = selected_display {
            let Some(area) = display.current_area() else {
                sender.close();
                return Err("the selected screen was disconnected");
            };
            let now = Some(area);
            let dims = screen_size(now);
            if now != screen_area || dims != screen_dims {
                // Refresh the stream config when the selected screen or its dimensions change.
                screen_area = now;
                screen_dims = dims;
                set_area(screen_area);
                dxgi_capture = None;
                dxgi_retry_after = None;
                dxgi_wait_started = None;
                gpu_nv12 = None;
                stream_dims = None;
                encoder = None;
            }
        }

        // Windows' secure desktop (a UAC prompt, Ctrl+Alt+Del, the lock
        // screen) can be neither captured nor controlled from here (#1110).
        // While it's up, nothing goes out: the phone keeps the last picture
        // and says why, instead of a black one, and capture doesn't drop to
        // GDI and another encoder for it. Once the user's own desktop is
        // back, a new duplication and a keyframe pick the picture up again;
        // input carries on through `desktop_ready`, which lets go of
        // anything held from before.
        #[cfg(windows)]
        if chosen_window.is_none() && watched.is_none() {
            if desktop_looked.is_none_or(|at| at.elapsed() >= DESKTOP_LOOK_EVERY) {
                desktop_looked = Some(Instant::now());
                let shown = !platform::input::desktop_ready();
                match secure_desktop.observe(shown) {
                    Some(platform::secure_desktop::Change::Shown) => {
                        tracing::info!(peer = %peer.short(), "Windows shows its secure desktop; sharing waits for it");
                        dxgi_capture = None;
                        dxgi_wait_started = None;
                        gpu_nv12 = None;
                    }
                    Some(platform::secure_desktop::Change::Gone) => {
                        tracing::info!(peer = %peer.short(), "the desktop is back; sharing it again");
                        told_locked = None;
                        tell_viewer(nectarlink_core::MIRROR_NOTICE_PC_DESKTOP_BACK);
                        dxgi_capture = None;
                        dxgi_retry_after = None;
                        dxgi_wait_started = None;
                        gpu_nv12 = None;
                        force_keyframe.store(true, Ordering::SeqCst);
                    }
                    None => {}
                }
                if secure_desktop.shown() {
                    // Asked at each look: Windows can mark the session
                    // locked a moment after the lock screen shows.
                    let locked = platform::unlock::this_session_locked();
                    if told_locked != Some(locked) {
                        told_locked = Some(locked);
                        tell_viewer(if locked {
                            nectarlink_core::MIRROR_NOTICE_PC_LOCKED
                        } else {
                            nectarlink_core::MIRROR_NOTICE_PC_SECURE_SCREEN
                        });
                    }
                }
            }
            if secure_desktop.shown() {
                std::thread::sleep(DESKTOP_LOOK_EVERY);
                continue;
            }
        }

        let place = watched.as_ref().and_then(crate::play_on_phone::Watched::place);
        #[cfg(windows)]
        let place = if let Some(hwnd) = chosen_window {
            if platform::browser::shareable_id(hwnd).as_deref() != options.window.as_deref() {
                sender.close();
                return Err("the selected window closed or was minimized");
            }
            let Some(place) = crate::play_on_phone::Place::whole_window(hwnd) else {
                sender.close();
                return Err("the selected window has no visible bounds");
            };
            Some(place)
        } else {
            place
        };
        if watched.is_some() && place.is_none() && started.elapsed() < FIND_WINDOW {
            // Not found yet: nothing to show.
            std::thread::sleep(frame_interval);
            continue;
        }
        if watched.is_some() && place.is_none() {
            // The player's window can't be found. Not the screen instead:
            // that would show the phone whatever else is on it.
            tracing::info!(peer = %peer.short(), "can't find the player's window; stopping");
            crate::bridge::app::show_message(crate::i18n::tr!(
                "PcMirror",
                "Can't find the player's window. Play the video on this PC again, then turn on Play on phone."
            ));
            break;
        }
        if let Some(place) = place {
            let r = place.on_screen;
            let dims =
                target_dimensions((r.right - r.left) as u32, (r.bottom - r.top) as u32, options.max_size);
            if stream_dims != Some(dims) {
                // A new size (the window moved to full screen, say): a new stream config.
                stream_dims = Some(dims);
                encoder = None;
            }
            // The window's own pixels, whatever is in front of it; the
            // screen there when Windows can't capture the window.
            if window_capture.as_ref().is_none_or(|c| c.window() != place.window()) {
                #[cfg(windows)]
                {
                    gpu_nv12 = None;
                }
                window_capture = platform::window_capture::WindowCapture::new(place.window())
                    .inspect_err(|e| tracing::info!(error = %e, "can't capture window pixels"))
                    .ok();
                #[cfg(windows)]
                if chosen_window.is_some() && window_capture.is_none() {
                    sender.close();
                    return Err("Windows could not capture the selected window");
                }
            }
        }

        #[cfg(windows)]
        if chosen_window.is_none()
            && watched.is_none()
            && !gpu_pipeline_disabled
            && dxgi_capture.is_none()
            && dxgi_retry_after.is_none_or(|at| Instant::now() >= at)
        {
            match DxgiScreenCapture::new(screen_area) {
                Ok(capture) => {
                    dxgi_capture = Some(capture);
                    dxgi_retry_after = None;
                    dxgi_wait_started = None;
                }
                Err(error) => {
                    tracing::debug!(%error, "DXGI desktop duplication unavailable; using GDI fallback");
                    dxgi_retry_after = Some(Instant::now() + Duration::from_secs(3));
                    // Refused on the secure desktop: a look at it first,
                    // which holds sharing instead of falling back.
                    if platform::secure_desktop::may_be_desktop_switch(error.code()) {
                        desktop_looked = None;
                        continue;
                    }
                }
            }
        }

        #[cfg(windows)]
        let gpu_device = if gpu_pipeline_disabled {
            None
        } else if place.is_some() {
            window_capture.as_ref().and_then(|c| c.adapter_luid().map(|luid| (c.device().clone(), luid)))
        } else {
            dxgi_capture.as_ref().map(|c| (c.device().clone(), c.adapter_luid()))
        };

        #[cfg(windows)]
        if let Some(enc) = encoder.as_ref() {
            let mismatch = match (&gpu_device, enc.on_gpu()) {
                (Some((dev, _)), true) => !enc.matches_gpu_device(dev),
                (Some(_), false) => true,
                (None, true) => true,
                (None, false) => false,
            };
            if mismatch {
                encoder = None;
            }
        }

        let (dst_w, dst_h) = match stream_dims {
            Some(dims) => dims,
            None => {
                #[cfg(windows)]
                let (src_w, src_h) = screen_dims;
                #[cfg(target_os = "linux")]
                let (src_w, src_h) = primary_screen_dimensions();
                let dims = target_dimensions(src_w, src_h, options.max_size);
                stream_dims = Some(dims);
                dims
            }
        };

        #[cfg(target_os = "linux")]
        if let (Some(caster), Some(portal)) = (wayland.as_mut(), portal.as_deref()) {
            match caster.capture(runtime, portal, &mut bgra) {
                Ok(true) => {
                    if portal.draws_pointer() {
                        let (w, h) = caster.size;
                        if let Some((cx, cy)) = drawn_pointer.place(x11_pointer(), (w, h), Instant::now())
                        {
                            draw_cursor_pointer(&mut bgra, w, h, cx, cy);
                        }
                    }
                    if last_video.is_none() && encoder.is_some() {
                        force_keyframe.store(true, Ordering::Relaxed);
                    }
                    if last_video.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(12) {
                        capture_failed =
                            Some(anyhow::anyhow!("the video encoder stopped producing frames"));
                        break;
                    }
                }
                Ok(false) => {
                    last_video = None;
                    std::thread::sleep(frame_interval);
                    continue;
                }
                Err(error) => {
                    capture_failed = Some(error);
                    break;
                }
            }
        }
        #[cfg(target_os = "linux")]
        if let Some(camera) = camera.as_mut() {
            match camera.capture(&mut bgra) {
                Ok(true) => {}
                Ok(false) => {
                    std::thread::sleep(frame_interval);
                    continue;
                }
                Err(error) => {
                    capture_failed = Some(error);
                    break;
                }
            }
        }

        // A keyframe on request comes from the running encoder. Rebuilding it (a new
        // stream config plus a full keyframe) is the fallback for encoders that can't.
        let requested_kf = force_keyframe.swap(false, Ordering::SeqCst);
        let keyframe_in_place =
            requested_kf && encoder.as_mut().is_some_and(|enc| enc.request_keyframe());
        #[cfg(linux_gst_nvenc)]
        let keyframe_in_place = keyframe_in_place
            || if requested_kf && nvenc_target.is_some() {
                force_keyframe.store(true, Ordering::Relaxed);
                true
            } else {
                false
            };
        let need_reinit = encoder.is_none()
            || (requested_kf
                && !keyframe_in_place
                && last_reinit.elapsed() >= Duration::from_millis(1400));

        if need_reinit {
            #[cfg(windows)]
            let init_result = if let Some((ref dev, luid)) = gpu_device {
                match new_pc_gpu_encoder_with_fallback(&mut codec, dst_w, dst_h, fps, bitrate, dev, luid)
                {
                    Ok(enc) => Ok(enc),
                    Err(error) => {
                        tracing::info!(%error, "D3D11-aware hardware encoder unavailable; using CPU fallback");
                        gpu_pipeline_disabled = true;
                        gpu_nv12 = None;
                        new_pc_encoder_with_fallback(&mut codec, dst_w, dst_h, fps, bitrate)
                    }
                }
            } else {
                new_pc_encoder_with_fallback(&mut codec, dst_w, dst_h, fps, bitrate)
            };
            #[cfg(all(target_os = "linux", not(linux_gst_nvenc)))]
            let init_result = new_pc_encoder_with_fallback(&mut codec, dst_w, dst_h, fps, bitrate);
            #[cfg(linux_gst_nvenc)]
            let init_result = match nvenc.take() {
                Some(worker) => Ok(worker),
                None => new_pc_encoder_with_fallback(&mut codec, dst_w, dst_h, fps, bitrate),
            };

            match init_result {
                Ok(enc) => {
                    pending_config = Some(MirrorConfig {
                        codec: codec.clone(),
                        width: dst_w,
                        height: dst_h,
                        session: nectarlink_core::MIRROR_SCREEN,
                        // Which screen, so a phone that swiped on can drop it (#826).
                        #[cfg(windows)]
                        display: selected_display.map(platform::displays::Display::id),
                        #[cfg(not(windows))]
                        display: wayland_display,
                    });
                    encoder = Some(enc);
                    last_reinit = Instant::now();
                    stats.rebuilds += 1;
                }
                Err(e) => {
                    tracing::warn!(error = %e, codec, "PC mirror encoder init failed");
                    #[cfg(target_os = "linux")]
                    if wayland.is_some() || camera.is_some() {
                        capture_failed =
                            Some(anyhow::anyhow!("couldn't initialize the video encoder: {e}"));
                    }
                    break;
                }
            }
        }

        #[cfg(windows)]
        let gpu_encode_result = if !gpu_pipeline_disabled
            && encoder.as_ref().is_some_and(ScreenEncoder::on_gpu)
        {
            let mut rebuild_for_cpu = false;
            let mut wait_for_frame = false;
            let mut encoded = None;

            if let Some(place) = place {
                if let Some(capture) = window_capture.as_mut() {
                    if let Some((dev, src_tex)) = capture.latest_texture(place.in_window) {
                        match convert_to_gpu_nv12(&mut gpu_nv12, dev, src_tex, dst_w, dst_h) {
                            Ok(frame) => {
                                let time_us = started.elapsed().as_micros() as u64;
                                let hns = (time_us * 10) as i64;
                                if let Some(enc) = encoder.as_mut() {
                                    encoded =
                                        Some((time_us, encode_gpu_frame(enc, frame, hns, dur_hns, stop)));
                                }
                            }
                            Err(error) => {
                                tracing::info!(%error, "GPU BGRA-to-NV12 unavailable; falling back to CPU pipeline");
                                gpu_pipeline_disabled = true;
                                gpu_nv12 = None;
                                rebuild_for_cpu = true;
                            }
                        }
                    } else {
                        wait_for_frame = true;
                    }
                }
            } else if let Some(dxgi) = dxgi_capture.as_mut() {
                let dev = dxgi.device().clone();
                match dxgi.acquire_texture() {
                    Ok(Some(src_tex)) => {
                        dxgi_wait_started = None;
                        match convert_to_gpu_nv12(&mut gpu_nv12, &dev, src_tex, dst_w, dst_h) {
                            Ok(frame) => {
                                let time_us = started.elapsed().as_micros() as u64;
                                let hns = (time_us * 10) as i64;
                                if let Some(enc) = encoder.as_mut() {
                                    encoded =
                                        Some((time_us, encode_gpu_frame(enc, frame, hns, dur_hns, stop)));
                                }
                            }
                            Err(error) => {
                                tracing::info!(%error, "GPU BGRA-to-NV12 unavailable; falling back to CPU pipeline");
                                gpu_pipeline_disabled = true;
                                gpu_nv12 = None;
                                rebuild_for_cpu = true;
                            }
                        }
                    }
                    Ok(None) => {
                        if dxgi_wait_started.get_or_insert_with(Instant::now).elapsed()
                            >= Duration::from_millis(500)
                        {
                            dxgi_capture = None;
                            dxgi_wait_started = None;
                            dxgi_retry_after = Some(Instant::now() + Duration::from_secs(3));
                            gpu_nv12 = None;
                            rebuild_for_cpu = true;
                        } else {
                            wait_for_frame = true;
                        }
                    }
                    Err(error)
                        if platform::secure_desktop::may_be_desktop_switch(error.code())
                            && dxgi_lost_at.is_none_or(|at| at.elapsed() >= Duration::from_secs(2)) =>
                    {
                        // The desktop switched (Windows' secure desktop,
                        // #1110) or its display mode changed: a look at the
                        // desktop, then a new duplication, not GDI. Lost
                        // again straight away, it falls back as below.
                        tracing::info!(%error, "DXGI screen capture lost; starting it again");
                        dxgi_lost_at = Some(Instant::now());
                        dxgi_capture = None;
                        dxgi_wait_started = None;
                        dxgi_retry_after = None;
                        gpu_nv12 = None;
                        desktop_looked = None;
                        wait_for_frame = true;
                    }
                    Err(error) => {
                        tracing::info!(%error, "DXGI screen capture unavailable; falling back to GDI");
                        // An adapter without rotation support will not recover on retry.
                        gpu_pipeline_disabled |= error.code() == E_NOTIMPL;
                        dxgi_capture = None;
                        dxgi_wait_started = None;
                        dxgi_retry_after = Some(Instant::now() + Duration::from_secs(2));
                        gpu_nv12 = None;
                        rebuild_for_cpu = true;
                    }
                }
            }

            if rebuild_for_cpu {
                encoder = None;
                continue;
            }
            if wait_for_frame {
                if let Some(rem) = deadline.checked_duration_since(Instant::now()) {
                    std::thread::sleep(rem);
                }
                continue;
            }
            encoded
        } else {
            None
        };

        #[cfg(windows)]
        let encode_attempt = if let Some(gpu_result) = gpu_encode_result {
            Some(gpu_result)
        } else {
            let captured = match (place, window_capture.as_mut()) {
                (Some(place), Some(capture)) => capture.capture(place.in_window, dst_w, dst_h, &mut bgra),
                _ if chosen_window.is_some() => false,
                (Some(place), None) => {
                    capture_screen(Some(place.on_screen), dst_w, dst_h, &mut bgra).is_some()
                }
                (None, _) => capture_shown(screen_area, dst_w, dst_h, &mut bgra),
            };
            if captured && let Some(enc) = encoder.as_mut() {
                bgra_to_nv12(&bgra, dst_w as usize, dst_h as usize, &mut nv12);
                let time_us = started.elapsed().as_micros() as u64;
                let hns = (time_us * 10) as i64;
                Some((time_us, enc.encode(&nv12, hns, dur_hns, stop)))
            } else {
                None
            }
        };

        // The NVENC worker captures and encodes on its own.
        #[cfg(linux_gst_nvenc)]
        let worker_encodes = nvenc_target.is_some();
        #[cfg(all(target_os = "linux", not(linux_gst_nvenc)))]
        let worker_encodes = false;
        #[cfg(target_os = "linux")]
        let encode_attempt = if worker_encodes {
            None
        } else {
            let wayland_captured = wayland.is_some() || camera.is_some();
            let captured = wayland_captured
                || match (place, window_capture.as_mut()) {
                    // Stopping cancels a slow `import` grab at once.
                    (Some(place), Some(capture)) => {
                        capture.capture_until(place.in_window, dst_w, dst_h, &mut bgra, || {
                            stop.load(Ordering::Relaxed)
                        })
                    }
                    (Some(place), None) => {
                        capture_screen(Some(place.on_screen), dst_w, dst_h, &mut bgra).is_some()
                    }
                    (None, _) => capture_shown(screen_area, dst_w, dst_h, &mut bgra),
                };
            if captured && let Some(enc) = encoder.as_mut() {
                bgra_to_nv12(&bgra, dst_w as usize, dst_h as usize, &mut nv12);
                let time_us = started.elapsed().as_micros() as u64;
                let hns = (time_us * 10) as i64;
                Some((time_us, enc.encode(&nv12, hns, dur_hns, stop)))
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
        let result = match encoder.as_mut() {
            Some(ScreenEncoder::Nvenc(worker)) => Some(worker.read(started.elapsed().as_micros() as u64)),
            _ => result,
        };
        if let Some(result) = result
            && let Some(enc) = encoder.as_mut()
        {
            match result {
                Ok(packets) => {
                    #[cfg(windows)]
                    if !packets.is_empty() {
                        // A topology change during GDI capture can invalidate its desktop coordinates.
                        if selected_display.is_some_and(|display| display.current_area() != screen_area) {
                            force_keyframe.store(true, Ordering::SeqCst);
                            continue;
                        }
                        window_has_video = true;
                    }
                    #[cfg(target_os = "linux")]
                    if !packets.is_empty() {
                        last_video = Some(Instant::now());
                    }
                    let mut send_failed = false;
                    if !packets.is_empty()
                        && let Some(cfg) = pending_config.take()
                    {
                        if matches!(sender.send(PacketKind::Config, 0, cfg.to_cbor()), MirrorSend::Closed)
                        {
                            break;
                        }
                        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(active) = active.as_mut().filter(|s| Arc::ptr_eq(&s.stop, stop)) {
                            active.video_ready = true;
                        }
                    }
                    for (time_us, is_keyframe, bytes) in packets {
                        let kind = if is_keyframe { PacketKind::Keyframe } else { PacketKind::Frame };
                        let len = bytes.len();
                        match sender.send(kind, time_us, bytes) {
                            MirrorSend::Queued => {
                                stats.frames += 1;
                                stats.bytes += len as u64;
                                if is_keyframe {
                                    stats.keyframes += 1;
                                }
                            }
                            MirrorSend::Dropped => stats.dropped += 1,
                            MirrorSend::NeedKeyframe => {
                                stats.dropped += 1;
                                last_drop = Some(Instant::now());
                                force_keyframe.store(true, Ordering::SeqCst);
                                // The link is slower than the stream: ask for less, at most every
                                // 2 s. A phone that reports what it gets lets this be measured instead.
                                if !link_measured && last_rate_change.elapsed() >= Duration::from_secs(2)
                                {
                                    let lower = (bitrate / 4 * 3).max(MIN_BITRATE);
                                    if lower < bitrate && enc.set_bitrate(lower) {
                                        bitrate = lower;
                                        last_rate_change = Instant::now();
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
                        break;
                    }
                    // Video got ahead of the link, which says how much it carries. Leave
                    // room for sound and keyframes, and at most halve it: one bad moment
                    // on Wi-Fi shouldn't leave the picture blurry for a minute.
                    if let Some(rate) = sender.link_rate() {
                        link_measured = true;
                        last_drop = Some(Instant::now());
                        if last_rate_change.elapsed() >= Duration::from_secs(1) {
                            let room = u32::try_from(rate / 10 * 7).unwrap_or(u32::MAX);
                            let lower = room.max(bitrate / 2).max(MIN_BITRATE);
                            if lower < bitrate && enc.set_bitrate(lower) {
                                bitrate = lower;
                                last_rate_change = Instant::now();
                            }
                        }
                    }
                    // Clean for 10 s: step the bitrate back up toward what the phone asked for.
                    let clean = last_drop.is_none_or(|t| t.elapsed() >= Duration::from_secs(10));
                    if clean
                        && bitrate < max_bitrate
                        && last_rate_change.elapsed() >= Duration::from_secs(10)
                    {
                        let higher = (bitrate / 4 * 5).min(max_bitrate);
                        if enc.set_bitrate(higher) {
                            bitrate = higher;
                            last_rate_change = Instant::now();
                        }
                    }
                }
                Err(e) => {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    #[cfg(windows)]
                    enc.note_failure(&e);
                    #[cfg(linux_gst_nvenc)]
                    if let (Some(target), Some(portal)) = (nvenc_target.take(), portal.as_deref()) {
                        tracing::warn!(error = %e, "NVENC worker failed; using raw Wayland capture");
                        encoder = None;
                        match WaylandScreenCaster::start(runtime, portal, target, (dst_w, dst_h)) {
                            Ok(caster) => {
                                wayland = Some(caster);
                                continue;
                            }
                            Err(error) => {
                                capture_failed = Some(error);
                                break;
                            }
                        }
                    }
                    #[cfg(linux_ffmpeg_video)]
                    if enc.next_encoder(&codec, dst_w, dst_h, fps, bitrate) {
                        tracing::warn!(error = %e, codec, "Video encoding failed; trying another encoder");
                        stats.rebuilds += 1;
                        continue;
                    }
                    #[cfg(windows)]
                    let on_gpu = enc.on_gpu();
                    #[cfg(windows)]
                    if ScreenEncoder::next_encoder(&mut encoder, &codec, dst_w, dst_h, fps, bitrate) {
                        tracing::warn!(error = %e, codec, "Video encoding failed; trying another encoder");
                        stats.rebuilds += 1;
                        continue;
                    }
                    #[cfg(windows)]
                    if on_gpu && codec == "h264" {
                        tracing::warn!(error = %e, "GPU H.264 encoding failed; falling back to CPU pipeline");
                        gpu_pipeline_disabled = true;
                        gpu_nv12 = None;
                        encoder = None;
                        continue;
                    }
                    if codec == "h265" {
                        tracing::warn!(error = %e, "HEVC screen encoding failed; using H.264");
                        codec = "h264".into();
                    } else {
                        tracing::warn!(error = %e, "PC mirror frame encode error; rebuilding the encoder");
                    }
                    encoder = None;
                }
            }
        }

        if stats_since.elapsed() >= Duration::from_secs(10) {
            let secs = stats_since.elapsed().as_secs_f64();
            tracing::info!(
                peer = %peer.short(),
                fps = (stats.frames as f64 / secs * 10.0).round() / 10.0,
                kbps = (stats.bytes as f64 * 8.0 / secs / 1000.0) as u64,
                keyframes = stats.keyframes,
                dropped = stats.dropped,
                rebuilds = stats.rebuilds,
                bitrate,
                "sharing this PC's screen"
            );
            stats = Stats::default();
            stats_since = Instant::now();
        }

        if let Some(rem) = deadline.checked_duration_since(Instant::now()) {
            std::thread::sleep(rem);
        }
    }

    #[cfg(target_os = "linux")]
    {
        if (wayland_dims.is_some() || camera_dims.is_some())
            && sender.is_closed()
            && !stop.load(Ordering::Acquire)
        {
            capture_failed.get_or_insert_with(|| anyhow::anyhow!("the video stream disconnected"));
        }
        if let Some(error) = capture_failed {
            sender.close();
            return Err(error);
        }
    }
    tracing::info!(peer = %peer.short(), "stopped sharing this PC's screen");
    sender.close();
    Ok(())
}

fn finish_failed_capture(peer: DeviceId, stop: &Arc<AtomicBool>, error: &dyn std::fmt::Display) {
    if cleanup_session(stop) && !stop.load(Ordering::Acquire) {
        tracing::warn!(peer = %peer.short(), error = %format_args!("{error:#}"), "PC screen capture failed");
        if let Some(node) = core_host::node() {
            core_host::spawn(async move {
                // A retry can take over while resources from the old attempt close.
                if active_peer() != Some(peer) {
                    let _ = node
                        .mirror_notice(
                            peer,
                            nectarlink_core::MIRROR_SCREEN,
                            nectarlink_core::MIRROR_NOTICE_PC_CAPTURE_FAILED,
                        )
                        .await;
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
/// A restart starts a new one before the old one ends, so the settings
/// from before the first are kept here, and only the newest puts them back.
struct SoundToPhone {
    generation: u64,
}

/// Whether the sound went to the phone, and where, before any of this.
static BEFORE: Mutex<Option<(bool, Option<DeviceId>)>> = Mutex::new(None);
static NEWEST: AtomicU64 = AtomicU64::new(0);

impl SoundToPhone {
    fn start(peer: DeviceId) -> SoundToPhone {
        let generation = NEWEST.fetch_add(1, Ordering::AcqRel) + 1;
        let mut before = BEFORE.lock().unwrap_or_else(|e| e.into_inner());
        if before.is_none() {
            #[cfg(target_os = "linux")]
            crate::pc_mute::hold();
            *before = Some((crate::pc_audio_stream::is_enabled(), crate::pc_audio_stream::target()));
        }
        crate::pc_audio_stream::set_target(Some(peer));
        crate::pc_audio_stream::set_enabled(true);
        SoundToPhone { generation }
    }
}

impl Drop for SoundToPhone {
    fn drop(&mut self) {
        if NEWEST.load(Ordering::Acquire) != self.generation {
            return;
        }
        let Some((was_on, was_target)) = BEFORE.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        crate::pc_audio_stream::set_target(was_target);
        crate::pc_audio_stream::set_enabled(was_on);
        // Unmuted only if this muted them.
        #[cfg(target_os = "linux")]
        crate::pc_mute::release();
    }
}

fn cleanup_session(stop: &Arc<AtomicBool>) -> bool {
    let removed = {
        let mut guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().is_some_and(|s| Arc::ptr_eq(&s.stop, stop)) {
            guard.take().is_some()
        } else {
            false
        }
    };
    if removed {
        #[cfg(windows)]
        platform::input::set_absolute_area(None);
        release_held_input();
        crate::input_share::leave_remote();
        core_host::host().hub.changed(crate::state::Changes::REMOTE);
        core_host::refresh_capabilities();
    }
    removed
}

#[cfg(test)]
mod tests;
