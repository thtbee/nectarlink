// SPDX-License-Identifier: GPL-3.0-or-later
//! Shares the PC's display with a paired phone over `mirror` / `video` (session 0).
//! Encodes H.264 or HEVC using Media Foundation on Windows and FFmpeg or OpenH264
//! on Linux, and handles remote touch, keyboard, and pointer input.

#[cfg(any(windows, target_os = "linux"))]
mod imp {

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

    #[cfg(target_os = "linux")]
    #[derive(Default)]
    struct WaylandSelection {
        // None until the portal grants access; a grant can have no listable displays.
        displays: Option<Vec<nectarlink_core::MirrorDisplay>>,
        view_only: bool,
        multiple_sources: bool,
        pending: Option<MirrorStart>,
        closing: bool,
    }

    #[cfg(target_os = "linux")]
    impl WaylandSelection {
        fn replace_with(&mut self, mut options: MirrorStart) -> Result<(), String> {
            if let Some(displays) = &self.displays {
                if options.display.is_some_and(|id| !displays.iter().any(|d| d.id == id)) {
                    return Err("that monitor isn't shared in this Wayland session".into());
                }
            } else {
                options.display = None;
            }
            self.pending = Some(options);
            Ok(())
        }

        fn finish_capture(&mut self, failed: bool) -> Option<MirrorStart> {
            let next = self.pending.take().filter(|_| !failed);
            if next.is_none() {
                // Stop accepting requests before releasing the lock and closing the portal.
                self.closing = true;
                self.displays = None;
            }
            next
        }
    }

    #[cfg(target_os = "linux")]
    fn wayland_displays(sources: &[ScreenSource]) -> Vec<nectarlink_core::MirrorDisplay> {
        // The Android button treats the first entry as the initial picture.
        if sources.first().is_none_or(|source| source.size.is_none()) {
            return Vec::new();
        }
        sources
            .iter()
            .filter_map(|source| {
                let (width, height) = source.size?;
                Some(nectarlink_core::MirrorDisplay {
                    id: source.id,
                    width,
                    height,
                    primary: false,
                    preview: Vec::new(),
                })
            })
            .take(nectarlink_protocol::messages::mirror::MAX_DISPLAYS)
            .collect()
    }

    #[cfg(target_os = "linux")]
    pub(crate) const PIPEWIRE_EXACT_TARGET: &str =
        "stream-properties=props,node.dont-fallback=true,node.dont-reconnect=true";

    #[cfg(target_os = "linux")]
    pub fn displays(peer: &DeviceId) -> Vec<nectarlink_core::MirrorDisplay> {
        ACTIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map_or_else(Vec::new, |active| active.displays_for(peer).to_vec())
    }

    /// How long Play on phone looks for the player's window before streaming
    /// the screen instead.
    #[cfg(any(windows, target_os = "linux"))]
    const FIND_WINDOW: Duration = Duration::from_secs(5);

    /// How often sharing the screen looks whether Windows shows its secure
    /// desktop (#1110), and how long it waits between looks while it does.
    #[cfg(windows)]
    const DESKTOP_LOOK_EVERY: Duration = Duration::from_millis(200);

    /// How long a status about the PC's desktop may take to go out to the phone.
    #[cfg(windows)]
    const NOTICE_TIMEOUT: Duration = Duration::from_secs(2);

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
        crate::remote::clear_held_buttons();
        crate::pointer_in::clear_held_buttons();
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

    #[cfg(target_os = "linux")]
    pub(crate) fn release_screencast_pointer(peer: &DeviceId) {
        let portal = ACTIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|s| s.peer == *peer && s.wayland.as_ref().is_some_and(|w| w.multiple_sources))
            .and_then(|s| s.input_portal.clone());
        if let Some(portal) = portal {
            portal.reset_screencast_pointer(false);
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
                crate::remote::handle_mirror_touch(*peer, action, || {
                    platform::input::mirror_touch(action, x, y);
                });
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
    fn video_encoder_activations(
        output_subtype: windows::core::GUID,
        adapter: Option<u64>,
    ) -> windows::core::Result<Vec<Candidate>> {
        let input_info =
            MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_NV12 };
        let output_info =
            MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: output_subtype };
        let flags = if adapter.is_some() {
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER
        } else {
            MFT_ENUM_FLAG_SYNCMFT
                | MFT_ENUM_FLAG_ASYNCMFT
                | MFT_ENUM_FLAG_LOCALMFT
                | MFT_ENUM_FLAG_SORTANDFILTER
        };
        let mut activates: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        // SAFETY: MFTEnum2 returns a CoTaskMemAlloc array; take each interface before freeing it.
        unsafe {
            let mut attributes: Option<IMFAttributes> = None;
            if let Some(adapter) = adapter {
                MFCreateAttributes(&mut attributes, 1)?;
                attributes
                    .as_ref()
                    .ok_or_else(|| windows::core::Error::from(E_INVALIDARG))?
                    .SetBlob(&MFT_ENUM_ADAPTER_LUID, &adapter.to_le_bytes())?;
            }
            MFTEnum2(
                MFT_CATEGORY_VIDEO_ENCODER,
                flags,
                Some(&input_info),
                Some(&output_info),
                attributes.as_ref(),
                &mut activates,
                &mut count,
            )?;
            let mut candidates = Vec::new();
            if !activates.is_null() {
                let entries = std::slice::from_raw_parts_mut(activates, count as usize);
                for entry in entries {
                    if let Some(activation) = entry.take() {
                        let info = CandidateInfo {
                            clsid: activation.GetGUID(&MFT_TRANSFORM_CLSID_Attribute).unwrap_or_default(),
                            name: allocated_string(&activation, &MFT_FRIENDLY_NAME_Attribute)
                                .unwrap_or_default(),
                            adapter,
                        };
                        candidates.push(Candidate { source: CandidateSource::Activate(activation), info });
                    }
                }
                CoTaskMemFree(Some(activates.cast()));
            }
            Ok(candidates)
        }
    }

    #[cfg(windows)]
    fn create_video_encoder(
        codec: &str,
        subtype: windows::core::GUID,
        preferred_adapter: Option<u64>,
        configure: impl FnMut(IMFTransform) -> windows::core::Result<ScreenEncoder>,
    ) -> windows::core::Result<ScreenEncoder> {
        let surface = if preferred_adapter.is_some() { Surface::Gpu } else { Surface::Cpu };
        let candidates = video_encoder_candidates(subtype, preferred_adapter)?;
        let candidates = usable_now(candidates, codec, surface);
        if candidates.is_empty() {
            return Err(windows::core::Error::from(E_FAIL));
        }
        try_video_encoders(candidates, codec, surface, configure)
    }

    /// [`usable_candidates`] as the failure memory has it now.
    #[cfg(windows)]
    fn usable_now(candidates: Vec<Candidate>, codec: &str, surface: Surface) -> Vec<Candidate> {
        let (today, now) = (encoder_memory::today(), Instant::now());
        usable_candidates(candidates, codec, surface, adapter_identity, |key| {
            encoder_memory::with(|memory| memory.skip(key, today, now))
        })
    }

    /// The encoders for `subtype`: on `preferred_adapter` only, or on every
    /// GPU and then in software.
    #[cfg(windows)]
    fn video_encoder_candidates(
        subtype: windows::core::GUID,
        preferred_adapter: Option<u64>,
    ) -> windows::core::Result<Vec<Candidate>> {
        let mut candidates = Vec::new();
        if let Some(luid) = preferred_adapter {
            match video_encoder_activations(subtype, Some(luid)) {
                Ok(found) => candidates.extend(found),
                Err(error) => {
                    tracing::debug!(%error, adapter = luid, "GPU encoder enumeration failed")
                }
            }
            return Ok(candidates);
        }
        if let Ok(adapters) = video_adapters() {
            for adapter in adapters {
                match video_encoder_activations(subtype, Some(adapter.luid)) {
                    Ok(found) => candidates.extend(found),
                    Err(error) => {
                        tracing::debug!(%error, adapter = adapter.luid, "GPU encoder enumeration failed")
                    }
                }
            }
        }
        match video_encoder_activations(subtype, None) {
            Ok(found) => candidates.extend(found),
            Err(error) if candidates.is_empty() => return Err(error),
            Err(error) => tracing::debug!(%error, "Software encoder enumeration failed"),
        }
        Ok(candidates)
    }

    /// `candidates` in order, each once (one listed for two GPUs is two),
    /// leaving out the hardware encoders that failed on this PC. HEVC comes
    /// from hardware only: H.264 in hardware, then in software, is better
    /// than HEVC in software.
    #[cfg(windows)]
    fn usable_candidates(
        candidates: Vec<Candidate>,
        codec: &str,
        surface: Surface,
        identity: impl Fn(u64) -> Option<Adapter>,
        skip: impl Fn(&EncoderKey) -> Option<Skip>,
    ) -> Vec<Candidate> {
        let mut seen = std::collections::HashSet::new();
        let mut usable = Vec::new();
        for candidate in candidates {
            let info = &candidate.info;
            if codec == "h265" && info.adapter.is_none() {
                continue;
            }
            if info.clsid != windows::core::GUID::zeroed()
                && !seen.insert((info.clsid.to_u128(), info.adapter))
            {
                continue;
            }
            if let Some(reason) = encoder_key(info, codec, surface, &identity).and_then(|key| skip(&key)) {
                tracing::info!(
                    codec,
                    backend = info.name,
                    reason = reason.as_str(),
                    "skipping a video encoder that failed on this PC"
                );
                continue;
            }
            usable.push(candidate);
        }
        usable
    }

    /// How a hardware encoder is known to the failure memory. None for
    /// software encoders and ones without a class ID.
    #[cfg(windows)]
    fn encoder_key(
        info: &CandidateInfo,
        codec: &str,
        surface: Surface,
        identity: impl Fn(u64) -> Option<Adapter>,
    ) -> Option<EncoderKey> {
        let luid = info.adapter?;
        if info.clsid == windows::core::GUID::zeroed() {
            return None;
        }
        Some(EncoderKey {
            clsid: format!("{:?}", info.clsid),
            codec: codec.to_owned(),
            surface,
            luid,
            adapter: identity(luid),
        })
    }

    /// The GPU with `luid` as it stays across reboots: its IDs and driver
    /// version. None when DXGI can't say.
    #[cfg(windows)]
    fn adapter_identity(luid: u64) -> Option<Adapter> {
        static KNOWN: Mutex<Vec<(u64, Adapter)>> = Mutex::new(Vec::new());
        let known = |known: &Vec<(u64, Adapter)>| {
            known.iter().find(|(id, _)| *id == luid).map(|(_, adapter)| *adapter)
        };
        if let Some(adapter) = known(&KNOWN.lock().unwrap_or_else(|e| e.into_inner())) {
            return Some(adapter);
        }
        let found = video_adapters().ok()?.into_iter().find(|adapter| adapter.luid == luid)?;
        // SAFETY: plain DXGI queries on an owned adapter.
        let (desc, version) = unsafe {
            (found.adapter.GetDesc1().ok()?, found.adapter.CheckInterfaceSupport(&IDXGIDevice::IID).ok()?)
        };
        let version = version as u64;
        let adapter = Adapter {
            vendor: desc.VendorId,
            device: desc.DeviceId,
            subsys: desc.SubSysId,
            driver: [(version >> 48) as u16, (version >> 32) as u16, (version >> 16) as u16, version as u16],
        };
        let mut known_list = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if known(&known_list).is_none() {
            known_list.push((luid, adapter));
        }
        Some(adapter)
    }

    /// Whether `code` says the encoder doesn't work, rather than that the
    /// app stopped it or the GPU went away for a moment.
    #[cfg(windows)]
    fn is_encoder_fault(code: windows::core::HRESULT) -> bool {
        ![
            MF_E_OPERATION_CANCELLED,
            MF_E_SHUTDOWN,
            DXGI_ERROR_DEVICE_REMOVED,
            DXGI_ERROR_DEVICE_RESET,
            DXGI_ERROR_DEVICE_HUNG,
            E_OUTOFMEMORY,
        ]
        .contains(&code)
    }

    /// A string attribute, such as an MFT's friendly name.
    #[cfg(windows)]
    unsafe fn allocated_string(attributes: &IMFAttributes, key: &windows::core::GUID) -> Option<String> {
        let mut value = windows::core::PWSTR::null();
        let mut len = 0u32;
        // SAFETY: the string is allocated by Media Foundation and freed here once copied.
        unsafe {
            attributes.GetAllocatedString(key, &mut value, &mut len).ok()?;
            let text = value.to_string().ok();
            CoTaskMemFree(Some(value.0 as *const _));
            text
        }
    }

    /// An encoder that can be tried, and what it is.
    #[cfg(windows)]
    struct Candidate {
        source: CandidateSource,
        info: CandidateInfo,
    }

    #[cfg(windows)]
    enum CandidateSource {
        Activate(IMFActivate),
        /// A test's own encoder.
        #[cfg(test)]
        Fake(Box<dyn Fn() -> windows::core::Result<IMFTransform>>),
    }

    #[cfg(windows)]
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    struct CandidateInfo {
        /// The MFT's class (`MFT_TRANSFORM_CLSID_Attribute`).
        clsid: windows::core::GUID,
        /// Its friendly name, as the vendor gives it.
        name: String,
        /// The adapter it was listed for: a hardware encoder. None for software.
        adapter: Option<u64>,
    }

    #[cfg(windows)]
    impl Candidate {
        fn activate(&self) -> windows::core::Result<IMFTransform> {
            match &self.source {
                // SAFETY: activates the encoder this candidate stands for.
                CandidateSource::Activate(activation) => unsafe {
                    activation.ActivateObject::<IMFTransform>()
                },
                #[cfg(test)]
                CandidateSource::Fake(make) => make(),
            }
        }

        fn activation(&self) -> Option<IMFActivate> {
            match &self.source {
                CandidateSource::Activate(activation) => Some(activation.clone()),
                #[cfg(test)]
                CandidateSource::Fake(_) => None,
            }
        }
    }

    /// While it lives, the hardware encoder it was made for is noted as in
    /// use, so a crash inside it is known at the next start (#1282).
    #[cfg(windows)]
    struct InUseNote(u64);

    #[cfg(windows)]
    impl Drop for InUseNote {
        fn drop(&mut self) {
            encoder_memory::with(|memory| memory.end_use(self.0));
        }
    }

    /// Notes the hardware encoder `info` stands for as in use, before it's
    /// loaded. None for software encoders.
    #[cfg(windows)]
    fn note_in_use(info: &CandidateInfo, codec: &str, surface: Surface) -> Option<InUseNote> {
        let key = encoder_key(info, codec, surface, adapter_identity)?;
        let dll = encoder_dll(&info.clsid);
        encoder_memory::with(|memory| memory.begin_use(&key, dll)).map(InUseNote)
    }

    /// The file name of the DLL the encoder with `clsid` is registered in.
    #[cfg(windows)]
    fn encoder_dll(clsid: &windows::core::GUID) -> Option<String> {
        let path = platform::reg_string(
            windows::Win32::System::Registry::HKEY_CLASSES_ROOT,
            &format!(r"CLSID\{{{clsid:?}}}\InprocServer32"),
            "",
        )?;
        dll_file_name(&path)
    }

    /// `amdh264enc64.dll` from a registered DLL's path, however it's written.
    #[cfg(windows)]
    fn dll_file_name(path: &str) -> Option<String> {
        let name = path.trim().trim_matches('"').rsplit(['\\', '/']).next()?.trim();
        (!name.is_empty()).then(|| name.to_owned())
    }

    /// Tries `candidates` in order until one configures, and keeps the rest
    /// for if it fails. Each hardware one is noted as in use for `codec` and
    /// `surface` from before it's loaded until it's shut down.
    #[cfg(windows)]
    fn try_video_encoders(
        candidates: Vec<Candidate>,
        codec: &str,
        surface: Surface,
        mut configure: impl FnMut(IMFTransform) -> windows::core::Result<ScreenEncoder>,
    ) -> windows::core::Result<ScreenEncoder> {
        let mut last_error = windows::core::Error::from(E_INVALIDARG);
        let mut candidates = candidates.into_iter();
        while let Some(candidate) = candidates.next() {
            let in_use = note_in_use(&candidate.info, codec, surface);
            let result = candidate.activate().and_then(&mut configure);
            match result {
                Ok(mut encoder) => {
                    encoder.activation = candidate.activation();
                    encoder.info = candidate.info;
                    encoder.alternatives = candidates.collect();
                    encoder.in_use = in_use;
                    return Ok(encoder);
                }
                Err(error) => {
                    tracing::debug!(%error, backend = candidate.info.name, "Video encoder candidate unavailable");
                    last_error = error;
                    if let Some(activation) = candidate.activation() {
                        // SAFETY: this failed candidate will not be used again.
                        let _ = unsafe { activation.ShutdownObject() };
                    }
                }
            }
        }
        Err(last_error)
    }

    #[cfg(windows)]
    #[windows::core::implement(IMFAsyncCallback)]
    struct EncoderEventCallback {
        cookie: u32,
        sender: std::sync::mpsc::Sender<windows::core::Result<u32>>,
    }

    #[cfg(windows)]
    impl IMFAsyncCallback_Impl for EncoderEventCallback_Impl {
        fn GetParameters(&self, _: *mut u32, _: *mut u32) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn Invoke(&self, result: windows::core::Ref<IMFAsyncResult>) -> windows::core::Result<()> {
            // SAFETY: the global interface table marshals the generator into this callback's apartment.
            let event = unsafe {
                global_interface_table().and_then(|table| {
                    let mut raw = std::ptr::null_mut();
                    table.GetInterfaceFromGlobal(
                        self.cookie,
                        &<IMFMediaEventGenerator as windows::core::Interface>::IID,
                        &mut raw,
                    )?;
                    let generator = <IMFMediaEventGenerator as windows::core::Interface>::from_raw(raw);
                    result.ok().and_then(|result| generator.EndGetEvent(result)).and_then(|event| {
                        let kind = event.GetType()?;
                        if kind == MEError.0 as u32 {
                            event.GetStatus()?.ok()?;
                        }
                        Ok(kind)
                    })
                })
            };
            let _ = self.sender.send(event);
            Ok(())
        }
    }

    #[cfg(windows)]
    unsafe fn global_interface_table()
    -> windows::core::Result<windows::Win32::System::Com::IGlobalInterfaceTable> {
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
        const CLSID_STD_GLOBAL_INTERFACE_TABLE: windows::core::GUID =
            windows::core::GUID::from_u128(0x00000323_0000_0000_c000_000000000046);
        unsafe { CoCreateInstance(&CLSID_STD_GLOBAL_INTERFACE_TABLE, None, CLSCTX_INPROC_SERVER) }
    }

    #[cfg(windows)]
    struct EncoderEvents {
        generator: IMFMediaEventGenerator,
        table: windows::Win32::System::Com::IGlobalInterfaceTable,
        cookie: u32,
        callback: IMFAsyncCallback,
        receiver: std::sync::mpsc::Receiver<windows::core::Result<u32>>,
        pending: bool,
    }

    #[cfg(windows)]
    impl EncoderEvents {
        fn new(generator: IMFMediaEventGenerator) -> windows::core::Result<Self> {
            // SAFETY: registers the interface so the callback can retrieve it in its own apartment.
            let table = unsafe { global_interface_table()? };
            let cookie = unsafe {
                table.RegisterInterfaceInGlobal(
                    &generator,
                    &<IMFMediaEventGenerator as windows::core::Interface>::IID,
                )?
            };
            let (sender, receiver) = std::sync::mpsc::channel();
            let callback = EncoderEventCallback { cookie, sender }.into();
            Ok(Self { generator, table, cookie, callback, receiver, pending: false })
        }

        /// Asks for the next event, unless a request is already out.
        fn arm(&mut self) -> windows::core::Result<()> {
            if !self.pending {
                // SAFETY: only one event request is pending at a time.
                unsafe { self.generator.BeginGetEvent(&self.callback, None)? };
                self.pending = true;
            }
            Ok(())
        }

        /// The next event, waiting up to `timeout` for it; with no wait, only
        /// one that has already arrived.
        fn receive(&mut self, timeout: Duration) -> windows::core::Result<Option<u32>> {
            self.arm()?;
            let event = if timeout.is_zero() {
                match self.receiver.try_recv() {
                    Ok(event) => event,
                    Err(std::sync::mpsc::TryRecvError::Empty) => return Ok(None),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => return Err(E_FAIL.into()),
                }
            } else {
                match self.receiver.recv_timeout(timeout) {
                    Ok(event) => event,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return Ok(None),
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Err(E_FAIL.into()),
                }
            };
            self.pending = false;
            let kind = event?;
            // The next request goes out at once, so the events that come
            // between two frames are all here when the next frame is.
            self.arm()?;
            Ok(Some(kind))
        }

        /// Waits up to `timeout` for the request still out to come back, as
        /// it does once the encoder is shut down. Its callback then has left
        /// the encoder and let go of it, so the encoder isn't called from a
        /// work queue thread while it's released here (#1449).
        fn settle(&mut self, timeout: Duration) {
            if self.pending {
                let _ = self.receiver.recv_timeout(timeout);
                self.pending = false;
            }
        }
    }

    #[cfg(windows)]
    impl Drop for EncoderEvents {
        fn drop(&mut self) {
            // SAFETY: this cookie is owned by this registration and is revoked once.
            let _ = unsafe { self.table.RevokeInterfaceFromGlobal(self.cookie) };
        }
    }

    /// Fields drop in order: everything holding the MFT goes before the D3D
    /// device and its manager, so the MFT is released while they're valid.
    #[cfg(windows)]
    pub(crate) struct ScreenEncoder {
        codec: String,
        transform: IMFTransform,
        /// What made it, shut down with it.
        activation: Option<IMFActivate>,
        info: CandidateInfo,
        async_events: Option<EncoderEvents>,
        /// When to feed and drain it, for an asynchronous encoder; counts for both kinds.
        pump: Pump,
        /// The step that failed, once one has.
        failure: Option<Stage>,
        /// The encoder's settings interface, when it has one: keyframes on demand and live
        /// bitrate changes without rebuilding the encoder.
        codec_api: Option<ICodecAPI>,
        width: u32,
        height: u32,
        output: OutputInfo,
        output_sample: Option<IMFSample>,
        seq_header: Vec<u8>,
        alternatives: Vec<Candidate>,
        /// See above.
        d3d_manager: Option<(ID3D11Device, IMFDXGIDeviceManager)>,
        /// Last: the encoder is in use until all of it is released (#1282).
        in_use: Option<InUseNote>,
    }

    #[cfg(windows)]
    impl Drop for ScreenEncoder {
        fn drop(&mut self) {
            // An asynchronous encoder first finishes the frames its own
            // thread works on (#1449).
            if !self.finish_async() {
                tracing::debug!(
                    backend = self.info.name,
                    "video encoder didn't finish its frames before shutdown"
                );
            }
            // SAFETY: flushes, ends streaming and shuts down the MFT once, before
            // its interfaces are released. A hardware encoder keeps its GPU
            // session and the events asked for until it's shut down.
            unsafe {
                let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
                let _ = self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
                if let Ok(shutdown) = self.transform.cast::<IMFShutdown>() {
                    let _ = shutdown.Shutdown();
                }
                if let Some(events) = self.async_events.as_mut() {
                    events.settle(TEARDOWN_EVENT);
                }
                if let Some(activation) = self.activation.take() {
                    let _ = activation.ShutdownObject();
                }
            }
        }
    }

    /// Settings for live streaming, set before the media types: no B-frames
    /// or lookahead to wait on, low-delay rate control, a keyframe every 2 s.
    /// An encoder that doesn't take one keeps its own.
    #[cfg(windows)]
    unsafe fn configure_codec_api(api: &ICodecAPI, fps: u32, bitrate: u32) {
        let rate_control = eAVEncCommonRateControlMode_LowDelayVBR.0 as u32;
        // SAFETY: ICodecAPI::SetValue with valid GUIDs and VARIANTs.
        unsafe {
            let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true));
            let _ = api.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32));
            let _ = api.SetValue(&CODECAPI_AVEncCommonRateControlMode, &VARIANT::from(rate_control));
            let _ = api.SetValue(
                &CODECAPI_AVEncCommonMeanBitRate,
                &VARIANT::from(bitrate.clamp(500_000, 20_000_000)),
            );
            let _ = api.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(fps.max(1) * 2));
        }
    }

    #[cfg(windows)]
    impl ScreenEncoder {
        pub(crate) fn new_for_codec(
            codec: &str,
            width: u32,
            height: u32,
            fps: u32,
            bitrate: u32,
        ) -> windows::core::Result<Self> {
            ensure_mf_started()?;
            let subtype = match codec {
                "h264" => MFVideoFormat_H264,
                "h265" => MFVideoFormat_HEVC,
                _ => return Err(windows::core::Error::from(E_INVALIDARG)),
            };
            create_video_encoder(codec, subtype, None, |transform| {
                Self::from_transform(codec, transform, width, height, fps, bitrate, None)
            })
        }

        pub(crate) fn new_gpu(
            codec: &str,
            width: u32,
            height: u32,
            fps: u32,
            bitrate: u32,
            device: &ID3D11Device,
            adapter_luid: u64,
        ) -> windows::core::Result<Self> {
            ensure_mf_started()?;
            let subtype = match codec {
                "h264" => MFVideoFormat_H264,
                "h265" => MFVideoFormat_HEVC,
                _ => return Err(windows::core::Error::from(E_INVALIDARG)),
            };
            let mut token = 0u32;
            let mut manager: Option<IMFDXGIDeviceManager> = None;
            // SAFETY: creates a DXGI device manager bound to the caller's D3D11 device.
            unsafe {
                MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            }
            let manager = manager.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            // SAFETY: `device` is a live multithread-protected `ID3D11Device` and `token` came from `MFCreateDXGIDeviceManager`.
            unsafe { manager.ResetDevice(device, token)? };
            let gpu = (device.clone(), manager);
            create_video_encoder(codec, subtype, Some(adapter_luid), |transform| {
                Self::from_transform(codec, transform, width, height, fps, bitrate, Some(gpu.clone()))
            })
        }

        pub(crate) fn on_gpu(&self) -> bool {
            self.d3d_manager.is_some()
        }

        pub(crate) fn matches_gpu_device(&self, device: &ID3D11Device) -> bool {
            self.d3d_manager.as_ref().is_some_and(|(d, _)| d.as_raw() == device.as_raw())
        }

        fn from_transform(
            codec: &str,
            transform: IMFTransform,
            width: u32,
            height: u32,
            fps: u32,
            bitrate: u32,
            d3d_manager: Option<(ID3D11Device, IMFDXGIDeviceManager)>,
        ) -> windows::core::Result<Self> {
            // SAFETY: Media Foundation COM calls with valid parameters.
            unsafe {
                let subtype = match codec {
                    "h264" => MFVideoFormat_H264,
                    "h265" => MFVideoFormat_HEVC,
                    _ => return Err(windows::core::Error::from(E_INVALIDARG)),
                };
                let attributes = transform.GetAttributes().ok();
                let is_async = attributes
                    .as_ref()
                    .is_some_and(|attrs| attrs.GetUINT32(&MF_TRANSFORM_ASYNC).is_ok_and(|value| value != 0));
                if is_async {
                    attributes
                        .as_ref()
                        .ok_or_else(|| windows::core::Error::from(E_INVALIDARG))?
                        .SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
                }
                if let Some(attrs) = attributes.as_ref() {
                    let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
                }
                if let Some((_, manager)) = d3d_manager.as_ref() {
                    let aware = attributes
                        .as_ref()
                        .is_some_and(|a| a.GetUINT32(&MF_SA_D3D11_AWARE).is_ok_and(|v| v != 0));
                    if !aware {
                        return Err(windows::core::Error::from(E_FAIL));
                    }
                    transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
                }

                // Hardware encoders size their frame queue (B-frames, lookahead)
                // when the types are set, so the settings go first.
                let codec_api: Option<ICodecAPI> = windows::core::Interface::cast(&transform).ok();
                if let Some(api) = codec_api.as_ref() {
                    configure_codec_api(api, fps, bitrate);
                }

                let out_type: IMFMediaType = MFCreateMediaType()?;
                out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                out_type.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
                if codec == "h264" {
                    let _ = out_type.SetUINT32(
                        &windows::Win32::Media::MediaFoundation::MF_MT_MPEG2_PROFILE,
                        windows::Win32::Media::MediaFoundation::eAVEncH264VProfile_Base.0 as u32,
                    );
                } else {
                    let _ = out_type.SetUINT32(
                        &windows::Win32::Media::MediaFoundation::MF_MT_MPEG2_PROFILE,
                        windows::Win32::Media::MediaFoundation::eAVEncH265VProfile_Main_420_8.0 as u32,
                    );
                }
                out_type.SetUINT32(&MF_MT_AVG_BITRATE, bitrate.clamp(500_000, 20_000_000))?;
                out_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                out_type.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(width) << 32) | u64::from(height))?;
                out_type.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(fps.max(1)) << 32) | 1)?;
                out_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
                transform.SetOutputType(0, Some(&out_type), 0)?;

                let in_type: IMFMediaType = MFCreateMediaType()?;
                in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                in_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
                in_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                in_type.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(width) << 32) | u64::from(height))?;
                in_type.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(fps.max(1)) << 32) | 1)?;
                in_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
                if d3d_manager.is_none() {
                    // Frames from memory come as 2D buffers with rows this long.
                    in_type.SetUINT32(&MF_MT_DEFAULT_STRIDE, width)?;
                }
                transform.SetInputType(0, Some(&in_type), 0)?;

                let seq_header = transform
                    .GetOutputCurrentType(0)
                    .ok()
                    .and_then(|t| sequence_header(&t))
                    .unwrap_or_default();

                let output = OutputInfo::of(&transform)?;
                let output_sample = if output.provides_samples { None } else { Some(output.allocate()?) };

                let async_events = if is_async {
                    let mut events = EncoderEvents::new(windows::core::Interface::cast(&transform)?)?;
                    // Listening before streaming starts, so its first request
                    // for a frame is here by the first frame.
                    events.arm()?;
                    Some(events)
                } else {
                    None
                };
                // Again for encoders that take these only once the types are set.
                // Periodic keyframes allow recovery after packet loss without restarting the encoder.
                if let Some(api) = codec_api.as_ref() {
                    let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true));
                    let _ = api.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(fps.max(1) * 2));
                }

                transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
                transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;

                Ok(Self {
                    codec: codec.to_owned(),
                    transform,
                    d3d_manager,
                    async_events,
                    pump: Pump::default(),
                    failure: None,
                    codec_api,
                    width,
                    height,
                    output,
                    output_sample,
                    seq_header,
                    alternatives: Vec::new(),
                    activation: None,
                    info: CandidateInfo::default(),
                    in_use: None,
                })
            }
        }

        /// Replaces a failed encoder with the next candidate that configures.
        /// The failed one is shut down first: two hardware sessions at once is
        /// more than some GPUs allow. False, with `slot` empty, when none is left.
        fn next_encoder(
            slot: &mut Option<Self>,
            codec: &str,
            width: u32,
            height: u32,
            fps: u32,
            bitrate: u32,
        ) -> bool {
            let Some(mut failed) = slot.take() else {
                return false;
            };
            // What failed since they were listed is left out too.
            let candidates = usable_now(std::mem::take(&mut failed.alternatives), codec, failed.surface());
            let d3d_manager = failed.d3d_manager.clone();
            drop(failed);
            let surface = if d3d_manager.is_some() { Surface::Gpu } else { Surface::Cpu };
            match try_video_encoders(candidates, codec, surface, |transform| {
                Self::from_transform(codec, transform, width, height, fps, bitrate, d3d_manager.clone())
            }) {
                Ok(encoder) => {
                    *slot = Some(encoder);
                    true
                }
                Err(_) => false,
            }
        }

        /// Asks for the next frame to be a keyframe. False when the encoder can't, so the
        /// caller must rebuild it instead.
        pub(crate) fn request_keyframe(&self) -> bool {
            // SAFETY: ICodecAPI::SetValue with a valid GUID and VARIANT.
            self.codec_api.as_ref().is_some_and(|api| {
                unsafe { api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32)) }.is_ok()
            })
        }

        /// Changes the target bitrate in place. False when the encoder can't.
        pub(crate) fn set_bitrate(&self, bitrate: u32) -> bool {
            // SAFETY: ICodecAPI::SetValue with a valid GUID and VARIANT.
            self.codec_api.as_ref().is_some_and(|api| {
                unsafe { api.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &VARIANT::from(bitrate)) }.is_ok()
            })
        }

        /// Feeds one NV12 frame (`width * height * 3 / 2` bytes) and drains encoded
        /// Annex-B H.264 or H.265 access units `(is_keyframe, bytes)`.
        pub(crate) fn encode(
            &mut self,
            nv12: &[u8],
            hns: i64,
            dur_hns: i64,
            stop: &AtomicBool,
        ) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
            let expected = (self.width as usize) * (self.height as usize) * 3 / 2;
            if nv12.len() < expected {
                return Ok(Vec::new());
            }
            // SAFETY: Media Foundation sample creation and MFT ProcessInput/ProcessOutput.
            unsafe {
                let sample = make_nv12_sample(&nv12[..expected], self.width, self.height, hns, dur_hns)?;
                self.encode_sample(&sample, dur_hns, stop)
            }
        }

        /// Feeds one GPU NV12 frame without CPU readback and drains encoded
        /// Annex-B H.264 or H.265 access units `(is_keyframe, bytes)`. The
        /// frame's texture is used again only once the encoder lets go of it.
        pub(crate) fn encode_surface(
            &mut self,
            mut frame: PooledFrame,
            hns: i64,
            dur_hns: i64,
            stop: &AtomicBool,
        ) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
            // SAFETY: wraps the frame's texture in a DXGI surface buffer and submits it to the MFT.
            unsafe {
                let sample = make_dxgi_sample(&mut frame, hns, dur_hns)?;
                self.encode_sample(&sample, dur_hns, stop)
            }
        }

        /// Collects what the encoder has ready without feeding it a frame:
        /// for a tick with no texture free for one.
        pub(crate) fn collect(&mut self, stop: &AtomicBool) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
            if stop.load(Ordering::Relaxed) {
                return Err(MF_E_OPERATION_CANCELLED.into());
            }
            let mut out = Vec::new();
            if self.async_events.is_some() {
                // The frame this tick had no texture: one that holds them all
                // is given up on like one that stopped asking for frames.
                self.pump.no_frame(Instant::now());
                self.poll_events(Duration::ZERO)?;
                // SAFETY: one ProcessOutput per HaveOutput event.
                unsafe { self.serve_outputs(&mut out)? };
                self.check_pump()?;
            }
            Ok(out)
        }

        /// The encoder's class, as logged (`code=`).
        fn clsid_text(&self) -> String {
            format!("{:?}", self.info.clsid)
        }

        fn kind(&self) -> &'static str {
            if self.async_events.is_some() { "async" } else { "sync" }
        }

        /// Logs the encoder's first output: it works. Which encoder and GPU
        /// it is goes as numbers, a driver's version too: as text it reads
        /// like an address, which the log hides.
        fn log_ready(&self) {
            let counts = self.pump.counts();
            let gpu = self.info.adapter.and_then(adapter_identity);
            tracing::info!(
                codec = self.codec,
                backend = self.info.name,
                code = self.clsid_text(),
                format = self.surface().as_str(),
                kind = self.kind(),
                vendor = gpu.map(|gpu| gpu.vendor),
                gpu_device = gpu.map(|gpu| gpu.device),
                drv_a = gpu.map(|gpu| gpu.driver[0]),
                drv_b = gpu.map(|gpu| gpu.driver[1]),
                drv_c = gpu.map(|gpu| gpu.driver[2]),
                drv_d = gpu.map(|gpu| gpu.driver[3]),
                ms = self.pump.time_to_first_output().unwrap_or_default().as_millis() as u64,
                inputs = counts.inputs,
                empty_outputs = counts.empty_outputs,
                stream_changes = counts.stream_changes,
                "video encoder ready"
            );
        }

        fn surface(&self) -> Surface {
            if self.d3d_manager.is_some() { Surface::Gpu } else { Surface::Cpu }
        }

        fn memory_key(&self) -> Option<EncoderKey> {
            encoder_key(&self.info, &self.codec, self.surface(), adapter_identity)
        }

        /// The encoder works: it's no longer one that failed.
        fn remember_success(&self) {
            if let Some(key) = self.memory_key() {
                encoder_memory::with(|memory| memory.record_success(&key));
            }
        }

        /// Logs a failure and, when the encoder failed before its first
        /// frame, remembers it so it isn't tried again for nothing.
        pub(crate) fn note_failure(&self, error: &windows::core::Error) {
            self.log_failure(error);
            let Some(stage) = self.failure else {
                return;
            };
            if self.pump.started() || !is_encoder_fault(error.code()) {
                return;
            }
            if let Some(key) = self.memory_key() {
                let today = encoder_memory::today();
                encoder_memory::with(|memory| {
                    memory.record_failure(&key, stage.as_str(), error.code().0, today, Instant::now())
                });
            }
        }

        /// Logs which step failed and what the encoder had done by then.
        fn log_failure(&self, error: &windows::core::Error) {
            let counts = self.pump.counts();
            let gpu = self.info.adapter.and_then(adapter_identity);
            tracing::warn!(
                codec = self.codec,
                backend = self.info.name,
                code = self.clsid_text(),
                format = self.surface().as_str(),
                kind = self.kind(),
                vendor = gpu.map(|gpu| gpu.vendor),
                gpu_device = gpu.map(|gpu| gpu.device),
                drv_a = gpu.map(|gpu| gpu.driver[0]),
                drv_b = gpu.map(|gpu| gpu.driver[1]),
                drv_c = gpu.map(|gpu| gpu.driver[2]),
                drv_d = gpu.map(|gpu| gpu.driver[3]),
                state = self.failure.map_or("unknown", Stage::as_str),
                error = %error,
                started = self.pump.started(),
                inputs = counts.inputs,
                outputs = counts.outputs,
                empty_outputs = counts.empty_outputs,
                need_inputs = counts.need_inputs,
                have_outputs = counts.have_outputs,
                stream_changes = counts.stream_changes,
                skipped = counts.skipped,
                "video encoder failed"
            );
        }

        fn fail(&mut self, stage: Stage, error: windows::core::Error) -> windows::core::Error {
            self.failure = Some(stage);
            error
        }

        unsafe fn encode_sample(
            &mut self,
            sample: &IMFSample,
            dur_hns: i64,
            stop: &AtomicBool,
        ) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
            let mut out = Vec::new();
            // SAFETY: Media Foundation MFT ProcessInput/ProcessOutput on live COM interfaces.
            unsafe {
                if self.async_events.is_some() {
                    self.encode_async(sample, dur_hns, stop, &mut out)?;
                } else {
                    self.encode_sync(sample, &mut out)?;
                }
            }
            Ok(out)
        }

        /// Feeds `sample` if the encoder asked for a frame, and collects every
        /// output it announced. One call of each per event, never more.
        unsafe fn encode_async(
            &mut self,
            sample: &IMFSample,
            dur_hns: i64,
            stop: &AtomicBool,
            out: &mut Vec<(bool, Vec<u8>)>,
        ) -> windows::core::Result<()> {
            if stop.load(Ordering::Relaxed) {
                return Err(MF_E_OPERATION_CANCELLED.into());
            }
            // One budget for this frame: waiting for the encoder to ask for it,
            // then for its output, so an encoder that answers at once has it
            // out on this tick.
            let deadline = Instant::now() + output_wait(dur_hns);
            // SAFETY: one ProcessInput per NeedInput event, one ProcessOutput per HaveOutput event.
            unsafe {
                self.poll_events(Duration::ZERO)?;
                self.serve_outputs(out)?;
                while !self.pump.wants_input() && self.wait_for_events(deadline, stop)? {
                    self.serve_outputs(out)?;
                }
                let now = Instant::now();
                if self.pump.take_input(now) {
                    match self.transform.ProcessInput(0, sample, 0) {
                        Ok(()) => self.pump.fed(now),
                        Err(e) if e.code() == MF_E_NOTACCEPTING => self.pump.input_refused(now),
                        Err(e) => return Err(self.fail(Stage::ProcessInput, e)),
                    }
                    let before = self.pump.counts().outputs;
                    while self.pump.counts().outputs == before && self.wait_for_events(deadline, stop)? {
                        self.serve_outputs(out)?;
                    }
                }
            }
            self.check_pump()
        }

        /// Fails if the encoder is stuck. One that has given back only empty
        /// outputs for a while (a still screen) is asked for a keyframe
        /// first, and given up on only if that doesn't come either.
        fn check_pump(&mut self) -> windows::core::Result<()> {
            let now = Instant::now();
            if self.pump.quiet_keyframe_due(now) {
                self.request_keyframe();
                self.pump.quiet_keyframe_asked(now);
            }
            if let Err(stage) = self.pump.check(now) {
                return Err(self.fail(stage, ERROR_TIMEOUT.to_hresult().into()));
            }
            Ok(())
        }

        /// Waits a moment for events, until `deadline`. False once it's passed.
        fn wait_for_events(&mut self, deadline: Instant, stop: &AtomicBool) -> windows::core::Result<bool> {
            if stop.load(Ordering::Relaxed) {
                return Err(MF_E_OPERATION_CANCELLED.into());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(false);
            }
            // Short waits, so a stop is noticed.
            self.poll_events(left.min(Duration::from_millis(5)))?;
            Ok(true)
        }

        /// Takes in the encoder's events: the first waiting up to `timeout`,
        /// then all that have already arrived.
        fn poll_events(&mut self, timeout: Duration) -> windows::core::Result<()> {
            let Some(events) = self.async_events.as_mut() else {
                return Ok(());
            };
            let mut wait = timeout;
            loop {
                match events.receive(wait) {
                    Ok(Some(kind)) => self.pump.on_event(if kind == METransformNeedInput.0 as u32 {
                        Event::NeedInput
                    } else if kind == METransformHaveOutput.0 as u32 {
                        Event::HaveOutput
                    } else {
                        Event::Other
                    }),
                    Ok(None) => return Ok(()),
                    Err(error) => {
                        self.failure = Some(Stage::Event);
                        return Err(error);
                    }
                }
                wait = Duration::ZERO;
            }
        }

        /// One `ProcessOutput` for each output event received.
        unsafe fn serve_outputs(&mut self, out: &mut Vec<(bool, Vec<u8>)>) -> windows::core::Result<()> {
            while self.pump.take_output() {
                // SAFETY: allowed by the output event just taken.
                if unsafe { self.process_output(out)? } == OutputStep::StreamChange {
                    // That used up the event: the frame comes with the next one.
                    self.pump.stream_change();
                }
            }
            Ok(())
        }

        /// Lets an asynchronous encoder that's going away finish the frames
        /// it has in hand: the end of the stream, a drain, and each output it
        /// then announces taken, until it says the drain is complete. Its own
        /// work queue thread works on those frames, and shutting it down and
        /// releasing it under that work crashed inside NVIDIA's (#1449).
        /// False if it didn't finish within `TEARDOWN_DRAIN`.
        fn finish_async(&mut self) -> bool {
            if self.async_events.is_none() {
                return true;
            }
            // SAFETY: messages an asynchronous MFT takes at any time; after the
            // first it asks for no more frames.
            let asked = unsafe {
                self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0).is_ok()
                    && self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0).is_ok()
            };
            if !asked {
                return false;
            }
            let deadline = Instant::now() + TEARDOWN_DRAIN;
            let mut discarded = Vec::new();
            loop {
                // SAFETY: one ProcessOutput per HaveOutput event.
                if unsafe { self.serve_outputs(&mut discarded) }.is_err() {
                    return false;
                }
                discarded.clear();
                let Some(events) = self.async_events.as_mut() else {
                    return false;
                };
                match events.receive(deadline.saturating_duration_since(Instant::now())) {
                    Ok(Some(kind)) if kind == METransformDrainComplete.0 as u32 => return true,
                    Ok(Some(kind)) if kind == METransformHaveOutput.0 as u32 => {
                        self.pump.on_event(Event::HaveOutput)
                    }
                    Ok(Some(_)) => {}
                    Ok(None) | Err(_) => return false,
                }
            }
        }

        /// A synchronous encoder (Microsoft's software one): feed, then drain
        /// until it wants more.
        unsafe fn encode_sync(
            &mut self,
            sample: &IMFSample,
            out: &mut Vec<(bool, Vec<u8>)>,
        ) -> windows::core::Result<()> {
            // SAFETY: a synchronous MFT takes ProcessInput and ProcessOutput at any time.
            unsafe {
                let now = Instant::now();
                match self.transform.ProcessInput(0, sample, 0) {
                    Ok(()) => {}
                    Err(e) if e.code() == MF_E_NOTACCEPTING => {
                        self.drain_sync(out)?;
                        if let Err(e) = self.transform.ProcessInput(0, sample, 0) {
                            return Err(self.fail(Stage::ProcessInput, e));
                        }
                    }
                    Err(e) => return Err(self.fail(Stage::ProcessInput, e)),
                }
                self.pump.fed(now);
                self.drain_sync(out)
            }
        }

        unsafe fn drain_sync(&mut self, out: &mut Vec<(bool, Vec<u8>)>) -> windows::core::Result<()> {
            // A synchronous MFT may be asked again after a stream change; the
            // cap is for one that keeps saying it has output and gives none.
            for _ in 0..64 {
                // SAFETY: a synchronous MFT takes ProcessOutput at any time.
                if unsafe { self.process_output(out)? } == OutputStep::NeedMoreInput {
                    return Ok(());
                }
            }
            Ok(())
        }

        /// One `ProcessOutput` call.
        unsafe fn process_output(
            &mut self,
            out: &mut Vec<(bool, Vec<u8>)>,
        ) -> windows::core::Result<OutputStep> {
            // SAFETY: MFT output draining with reused pre-allocated or MFT-provided sample.
            unsafe {
                let allocated = if self.output.provides_samples {
                    None
                } else {
                    let s = match self.output_sample.take() {
                        Some(s) => s,
                        None => self.output.allocate()?,
                    };
                    if let Ok(b) = s.GetBufferByIndex(0) {
                        let _ = b.SetCurrentLength(0);
                    }
                    Some(s)
                };
                let mut data = MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(allocated),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                };
                let mut status = 0u32;
                let res = self.transform.ProcessOutput(0, std::slice::from_mut(&mut data), &mut status);
                let sample = ManuallyDrop::take(&mut data.pSample);
                let _ = ManuallyDrop::take(&mut data.pEvents);

                match res {
                    Ok(()) => {
                        let Some(sample) = sample else {
                            // Nothing this time (a frame skipped on a still
                            // screen): it's still working.
                            self.pump.empty_output(Instant::now());
                            return Ok(OutputStep::Empty);
                        };
                        let packet = self.extract_packet(&sample);
                        if !self.output.provides_samples {
                            self.output_sample = Some(sample);
                        }
                        match packet {
                            Ok(Some((keyframe, bytes))) => {
                                let now = Instant::now();
                                self.pump.output(now);
                                if self.pump.counts().outputs == 1 {
                                    self.log_ready();
                                    self.remember_success();
                                }
                                if keyframe {
                                    self.pump.keyframe_sent();
                                }
                                if self.pump.keyframe_out() {
                                    out.push((keyframe, bytes));
                                } else if self.pump.keyframe_due(now) {
                                    // The phone can't start from this one. Asked
                                    // again until one comes: an encoder may take the
                                    // request and not act on it.
                                    self.request_keyframe();
                                    self.pump.keyframe_asked(now);
                                }
                                Ok(OutputStep::Frame)
                            }
                            Ok(None) => {
                                self.pump.empty_output(Instant::now());
                                Ok(OutputStep::Empty)
                            }
                            Err(e) => Err(self.fail(Stage::ProcessOutput, e)),
                        }
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
                        if !self.output.provides_samples
                            && let Some(s) = sample
                        {
                            self.output_sample = Some(s);
                        }
                        Ok(OutputStep::NeedMoreInput)
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        let header = self.seq_header.clone();
                        if let Err(e) = self.take_new_output_type() {
                            return Err(self.fail(Stage::StreamChange, e));
                        }
                        if self.seq_header != header {
                            // Frames before the next keyframe need parameters
                            // the phone doesn't have yet.
                            self.pump.stream_restarted();
                        }
                        // Some encoders lose the keyframe they had with the old
                        // type, and the phone needs one with the new parameters.
                        self.request_keyframe();
                        self.pump.keyframe_asked(Instant::now());
                        Ok(OutputStep::StreamChange)
                    }
                    Err(e) => {
                        if !self.output.provides_samples
                            && let Some(s) = sample
                        {
                            self.output_sample = Some(s);
                        }
                        Err(self.fail(Stage::ProcessOutput, e))
                    }
                }
            }
        }

        /// The encoded frame in `sample`, with the parameter sets in front of
        /// a keyframe that lacks them. A keyframe is one the encoder marks as
        /// a clean point, or that holds an IDR (for HEVC, IRAP) picture.
        unsafe fn extract_packet(
            &mut self,
            sample: &IMFSample,
        ) -> windows::core::Result<Option<(bool, Vec<u8>)>> {
            // SAFETY: locks the sample's contiguous buffer and unlocks it before returning.
            unsafe {
                let clean = sample.GetUINT32(&MFSampleExtension_CleanPoint).map(|v| v != 0).unwrap_or(false);
                let buf: IMFMediaBuffer = sample.ConvertToContiguousBuffer()?;
                let mut ptr = std::ptr::null_mut();
                let mut len = 0u32;
                buf.Lock(&mut ptr, None, Some(&mut len))?;
                let slice = std::slice::from_raw_parts(ptr, len as usize);
                let is_idr = clean
                    || match self.codec.as_str() {
                        "h265" => has_h265_irap(slice),
                        _ => has_h264_idr(slice),
                    };
                let has_parameters = match self.codec.as_str() {
                    "h265" => has_h265_parameters(slice),
                    _ => has_h264_sps(slice),
                };
                let mut bytes = Vec::new();
                if is_idr && !has_parameters {
                    if self.seq_header.is_empty()
                        && let Ok(cur_out) = self.transform.GetOutputCurrentType(0)
                        && let Some(header) = sequence_header(&cur_out)
                    {
                        self.seq_header = header;
                    }
                    bytes.extend_from_slice(&self.seq_header);
                }
                bytes.extend_from_slice(slice);
                buf.Unlock()?;
                Ok((!bytes.is_empty()).then_some((is_idr, bytes)))
            }
        }

        /// After `MF_E_TRANSFORM_STREAM_CHANGE`: sets the output type the
        /// encoder now offers and reads its new sequence header and stream info.
        unsafe fn take_new_output_type(&mut self) -> windows::core::Result<()> {
            let subtype = match self.codec.as_str() {
                "h265" => MFVideoFormat_HEVC,
                _ => MFVideoFormat_H264,
            };
            // SAFETY: Media Foundation media type negotiation on a live MFT.
            unsafe {
                let mut first = None;
                let mut chosen = None;
                for index in 0..32 {
                    let Ok(offered) = self.transform.GetOutputAvailableType(0, index) else {
                        break;
                    };
                    if offered.GetGUID(&MF_MT_SUBTYPE).is_ok_and(|g| g == subtype) {
                        chosen = Some(offered);
                        break;
                    }
                    first.get_or_insert(offered);
                }
                let new_type = chosen.or(first).ok_or_else(|| windows::core::Error::from(E_FAIL))?;
                self.transform.SetOutputType(0, Some(&new_type), 0)?;
                let header = sequence_header(&new_type).or_else(|| {
                    self.transform.GetOutputCurrentType(0).ok().and_then(|t| sequence_header(&t))
                });
                if let Some(header) = header {
                    self.seq_header = header;
                }
                self.output_sample = None;
                self.output = OutputInfo::of(&self.transform)?;
                Ok(())
            }
        }
    }

    /// What one `ProcessOutput` call gave.
    #[cfg(windows)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum OutputStep {
        Frame,
        /// It succeeded with nothing in it.
        Empty,
        NeedMoreInput,
        StreamChange,
    }

    /// The parameter sets in a media type (`MF_MT_MPEG_SEQUENCE_HEADER`), if any.
    #[cfg(windows)]
    fn sequence_header(media_type: &IMFMediaType) -> Option<Vec<u8>> {
        // SAFETY: reads a blob attribute into a buffer of its size.
        unsafe {
            let len = media_type.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER).ok().filter(|&len| len > 0)?;
            let mut buf = vec![0u8; len as usize];
            media_type.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut buf, None).ok()?;
            Some(buf)
        }
    }

    /// How an encoder hands out its output.
    #[cfg(windows)]
    #[derive(Clone, Copy, Debug)]
    struct OutputInfo {
        /// It allocates the output samples (it must, or it can): pass none.
        provides_samples: bool,
        size: u32,
        /// The buffer alignment it needs, in bytes (0 or 1 for none).
        alignment: u32,
    }

    #[cfg(windows)]
    impl OutputInfo {
        unsafe fn of(transform: &IMFTransform) -> windows::core::Result<Self> {
            // SAFETY: reads the output stream info of a configured MFT.
            let info = unsafe { transform.GetOutputStreamInfo(0)? };
            let provides =
                (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32;
            Ok(Self {
                provides_samples: info.dwFlags & provides != 0,
                size: info.cbSize.max(256 * 1024),
                alignment: info.cbAlignment,
            })
        }

        /// A reusable output sample with one buffer of the size and alignment asked for.
        unsafe fn allocate(&self) -> windows::core::Result<IMFSample> {
            // SAFETY: allocates an IMFSample backed by a single IMFMediaBuffer.
            unsafe {
                let sample: IMFSample = MFCreateSample()?;
                let buffer: IMFMediaBuffer = if self.alignment > 1 {
                    // Takes the alignment minus one (MF_16_BYTE_ALIGNMENT is 15).
                    MFCreateAlignedMemoryBuffer(self.size, self.alignment.next_power_of_two() - 1)?
                } else {
                    MFCreateMemoryBuffer(self.size)?
                };
                sample.AddBuffer(&buffer)?;
                Ok(sample)
            }
        }
    }

    /// An NV12 frame (`width * height * 3 / 2` bytes) as a sample, in a 2D
    /// buffer as video frames should be; a plain buffer if that fails.
    #[cfg(windows)]
    unsafe fn make_nv12_sample(
        nv12: &[u8],
        width: u32,
        height: u32,
        hns: i64,
        dur_hns: i64,
    ) -> windows::core::Result<IMFSample> {
        // SAFETY: Media Foundation buffer calls; copies stay within the locked buffer.
        unsafe {
            let buf = match nv12_2d_buffer(nv12, width, height) {
                Ok(buf) => buf,
                Err(error) => {
                    tracing::debug!(%error, "2D video buffer unavailable; using a plain one");
                    let buf: IMFMediaBuffer = MFCreateMemoryBuffer(nv12.len() as u32)?;
                    let mut dst = std::ptr::null_mut();
                    buf.Lock(&mut dst, None, None)?;
                    std::ptr::copy_nonoverlapping(nv12.as_ptr(), dst, nv12.len());
                    buf.Unlock()?;
                    buf.SetCurrentLength(nv12.len() as u32)?;
                    buf
                }
            };
            let sample: IMFSample = MFCreateSample()?;
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(hns)?;
            sample.SetSampleDuration(dur_hns.max(1))?;
            Ok(sample)
        }
    }

    /// Copies a packed NV12 frame into a new 2D buffer, row by row at the
    /// buffer's own pitch.
    #[cfg(windows)]
    unsafe fn nv12_2d_buffer(nv12: &[u8], width: u32, height: u32) -> windows::core::Result<IMFMediaBuffer> {
        let (w, h) = (width as usize, height as usize);
        if nv12.len() < w * h * 3 / 2 || !h.is_multiple_of(2) {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: the copies are bounds-checked against the locked buffer's length and pitch.
        unsafe {
            let buf = MFCreate2DMediaBuffer(width, height, MFVideoFormat_NV12.data1, false)?;
            let two_d: IMF2DBuffer2 = buf.cast()?;
            let mut scanline0 = std::ptr::null_mut();
            let mut pitch = 0i32;
            let mut start = std::ptr::null_mut();
            let mut len = 0u32;
            two_d.Lock2DSize(MF2DBuffer_LockFlags_Write, &mut scanline0, &mut pitch, &mut start, &mut len)?;
            let fits = usize::try_from(pitch).is_ok_and(|pitch| {
                pitch >= w
                    && scanline0 >= start
                    && (scanline0 as usize - start as usize) + pitch * (h + h / 2) <= len as usize
            });
            if !fits {
                let _ = two_d.Unlock2D();
                return Err(E_FAIL.into());
            }
            let pitch = pitch as usize;
            // The Y plane, then the interleaved UV plane right after it at the same pitch.
            for row in 0..h + h / 2 {
                std::ptr::copy_nonoverlapping(nv12.as_ptr().add(row * w), scanline0.add(row * pitch), w);
            }
            two_d.Unlock2D()?;
            buf.SetCurrentLength(two_d.GetContiguousLength()?)?;
            Ok(buf)
        }
    }

    #[cfg(windows)]
    unsafe fn make_dxgi_sample(
        frame: &mut PooledFrame,
        hns: i64,
        dur_hns: i64,
    ) -> windows::core::Result<IMFSample> {
        // SAFETY: wraps the texture in a DXGI surface buffer and attaches sample timing.
        unsafe {
            let buf: IMFMediaBuffer =
                MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, frame.texture(), 0, false)?;
            if let Ok(two_d) = buf.cast::<IMF2DBuffer>()
                && let Ok(len) = two_d.GetContiguousLength()
            {
                let _ = buf.SetCurrentLength(len);
            }
            // A tracked sample says when the encoder has let go of it, and the
            // texture is free again then. Without one, it's free once this
            // call is done, as before.
            let tracked = MFCreateTrackedSample().ok();
            let sample: IMFSample = match tracked.as_ref() {
                Some(tracked) => tracked.cast()?,
                None => MFCreateSample()?,
            };
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(hns)?;
            sample.SetSampleDuration(dur_hns.max(1))?;
            if let Some(tracked) = tracked
                && let Some(busy) = frame.hand_off()
            {
                let released: IMFAsyncCallback = FrameReleased { busy: Arc::clone(&busy) }.into();
                if tracked.SetAllocator(&released, None).is_err() {
                    busy.store(false, Ordering::Release);
                }
            }
            Ok(sample)
        }
    }

    /// Frees a pooled frame's texture once the encoder has let go of its sample.
    #[cfg(windows)]
    #[windows::core::implement(IMFAsyncCallback)]
    struct FrameReleased {
        busy: Arc<AtomicBool>,
    }

    #[cfg(windows)]
    impl IMFAsyncCallback_Impl for FrameReleased_Impl {
        fn GetParameters(&self, _: *mut u32, _: *mut u32) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn Invoke(&self, _: windows::core::Ref<IMFAsyncResult>) -> windows::core::Result<()> {
            self.busy.store(false, Ordering::Release);
            Ok(())
        }
    }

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

    #[cfg(target_os = "linux")]
    #[repr(C)]
    struct SEncParamBase {
        i_usage_type: std::ffi::c_int, // 0 = CAMERA_VIDEO_REAL_TIME
        i_pic_width: std::ffi::c_int,
        i_pic_height: std::ffi::c_int,
        i_target_bitrate: std::ffi::c_int,
        i_rc_mode: std::ffi::c_int, // 1 = RC_BITRATE_MODE
        f_max_frame_rate: f32,
    }

    #[cfg(target_os = "linux")]
    #[repr(C)]
    struct SSourcePicture {
        i_color_format: std::ffi::c_int, // 23 = videoFormatI420
        i_stride: [std::ffi::c_int; 4],
        p_data: [*mut u8; 4],
        i_pic_width: std::ffi::c_int,
        i_pic_height: std::ffi::c_int,
        ui_time_stamp: i64,
        b_psnr_y: bool,
        b_psnr_u: bool,
        b_psnr_v: bool,
    }

    #[cfg(target_os = "linux")]
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SLayerBSInfoV20 {
        ui_temporal_id: u8,
        ui_spatial_id: u8,
        ui_quality_id: u8,
        e_frame_type: std::ffi::c_int,
        ui_layer_type: u8,
        i_sub_seq_id: std::ffi::c_int,
        i_nal_count: std::ffi::c_int,
        p_nal_length_in_byte: *mut std::ffi::c_int,
        p_bs_buf: *mut u8,
    }

    #[cfg(target_os = "linux")]
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SLayerBSInfo {
        ui_temporal_id: u8,
        ui_spatial_id: u8,
        ui_quality_id: u8,
        e_frame_type: std::ffi::c_int,
        ui_layer_type: u8,
        i_sub_seq_id: std::ffi::c_int,
        i_nal_count: std::ffi::c_int,
        p_nal_length_in_byte: *mut std::ffi::c_int,
        p_bs_buf: *mut u8,
        r_psnr: [f32; 3],
    }

    #[cfg(target_os = "linux")]
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SFrameBSInfoV20 {
        i_layer_num: std::ffi::c_int,
        s_layer_info: [SLayerBSInfoV20; 128],
        e_frame_type: std::ffi::c_int, // 1 = IDR, 2 = I, 3 = P, 4 = Skip
        i_frame_size_in_bytes: std::ffi::c_int,
        ui_time_stamp: i64,
    }

    #[cfg(target_os = "linux")]
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SFrameBSInfo {
        i_layer_num: std::ffi::c_int,
        s_layer_info: [SLayerBSInfo; 128],
        e_frame_type: std::ffi::c_int, // 1 = IDR, 2 = I, 3 = P, 4 = Skip
        i_frame_size_in_bytes: std::ffi::c_int,
        ui_time_stamp: i64,
    }

    /// Upstream OpenH264 2.3+ adds `r_psnr: [f32; 3]` to `SLayerBSInfo`, whereas
    /// Debian/Ubuntu's `libopenh264.so.7` (2.4.1) preserves the 40-byte `so.7`
    /// `SLayerBSInfoV20` layout despite reporting `u_minor == 4`. Zero-initializing
    /// this union before `EncodeFrame` lets us inspect whether `v23.e_frame_type`
    /// (at byte 7176, past the end of `SFrameBSInfoV20`) was populated.
    #[cfg(target_os = "linux")]
    #[repr(C)]
    union FrameBSInfo {
        v20: SFrameBSInfoV20,
        v23: SFrameBSInfo,
    }

    #[cfg(target_os = "linux")]
    #[repr(C)]
    struct SBitrateInfo {
        i_layer: std::ffi::c_int, // 4 = SPATIAL_LAYER_ALL, 0 = SPATIAL_LAYER_0
        i_bitrate: std::ffi::c_int,
    }

    #[cfg(target_os = "linux")]
    #[repr(C)]
    struct OpenH264Version {
        u_major: u32,
        u_minor: u32,
        u_revision: u32,
        u_reserved: u32,
    }

    #[cfg(target_os = "linux")]
    struct OpenH264EncApi {
        minor: u32,
        create_encoder: unsafe extern "C" fn(*mut *mut std::ffi::c_void) -> std::ffi::c_int,
        destroy_encoder: unsafe extern "C" fn(*mut std::ffi::c_void),
    }

    #[cfg(target_os = "linux")]
    unsafe fn dl_sym<T: Copy>(lib: *mut std::ffi::c_void, name: &std::ffi::CStr) -> Option<T> {
        let raw = unsafe { libc::dlsym(lib, name.as_ptr()) };
        if raw.is_null() { None } else { Some(unsafe { std::mem::transmute_copy(&raw) }) }
    }

    #[cfg(target_os = "linux")]
    fn openh264_enc_api() -> Option<&'static OpenH264EncApi> {
        static API: std::sync::OnceLock<Option<OpenH264EncApi>> = std::sync::OnceLock::new();
        API.get_or_init(|| unsafe {
            let candidates =
                [c"libopenh264.so.8", c"libopenh264.so.7", c"libopenh264.so.6", c"libopenh264.so"];
            let mut lib = std::ptr::null_mut();
            for name in candidates {
                lib = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
                if !lib.is_null() {
                    break;
                }
            }
            if lib.is_null() {
                return None;
            }
            let get_version: unsafe extern "C" fn() -> OpenH264Version = dl_sym(lib, c"WelsGetCodecVersion")?;
            let ver = get_version();
            if ver.u_major != 2 {
                tracing::warn!(
                    major = ver.u_major,
                    minor = ver.u_minor,
                    "unsupported OpenH264 ABI version; skipping OpenH264 encoder"
                );
                return None;
            }
            Some(OpenH264EncApi {
                minor: ver.u_minor,
                create_encoder: dl_sym(lib, c"WelsCreateSVCEncoder")?,
                destroy_encoder: dl_sym(lib, c"WelsDestroySVCEncoder")?,
            })
        })
        .as_ref()
    }

    #[cfg(target_os = "linux")]
    pub(crate) struct OpenH264Encoder {
        encoder: *mut std::ffi::c_void,
        width: u32,
        height: u32,
        i420_buf: Vec<u8>,
        seq_header: Vec<u8>,
        sent_first_frame: bool,
    }

    #[cfg(target_os = "linux")]
    impl Drop for OpenH264Encoder {
        fn drop(&mut self) {
            if !self.encoder.is_null() {
                unsafe {
                    let vtable = *(self.encoder as *const *const usize);
                    let uninitialize: unsafe extern "C" fn(*mut std::ffi::c_void) -> std::ffi::c_int =
                        std::mem::transmute(*vtable.add(3));
                    let _ = uninitialize(self.encoder);
                    if let Some(api) = openh264_enc_api() {
                        (api.destroy_encoder)(self.encoder);
                    }
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    impl OpenH264Encoder {
        pub(crate) fn new(width: u32, height: u32, fps: u32, bitrate: u32) -> Result<Self, String> {
            let api = openh264_enc_api().ok_or_else(|| "libopenh264 encoder unavailable".to_owned())?;
            unsafe {
                let mut encoder: *mut std::ffi::c_void = std::ptr::null_mut();
                if (api.create_encoder)(&mut encoder) != 0 || encoder.is_null() {
                    return Err("WelsCreateSVCEncoder failed".to_owned());
                }
                let vtable = *(encoder as *const *const usize);
                let initialize: unsafe extern "C" fn(
                    *mut std::ffi::c_void,
                    *const SEncParamBase,
                ) -> std::ffi::c_int = std::mem::transmute(*vtable.add(0));
                let set_option: unsafe extern "C" fn(
                    *mut std::ffi::c_void,
                    std::ffi::c_int,
                    *mut std::ffi::c_void,
                ) -> std::ffi::c_int = std::mem::transmute(*vtable.add(7));

                let mut trace_level: std::ffi::c_int = 0;
                let _ = set_option(
                    encoder,
                    25, // ENCODER_OPTION_TRACE_LEVEL
                    (&mut trace_level as *mut std::ffi::c_int).cast(),
                );

                let param = SEncParamBase {
                    i_usage_type: 0, // CAMERA_VIDEO_REAL_TIME
                    i_pic_width: width as std::ffi::c_int,
                    i_pic_height: height as std::ffi::c_int,
                    i_target_bitrate: bitrate.clamp(500_000, 20_000_000) as std::ffi::c_int,
                    i_rc_mode: 1, // RC_BITRATE_MODE
                    f_max_frame_rate: fps.max(1) as f32,
                };
                let rc = initialize(encoder, &param);
                if rc != 0 {
                    (api.destroy_encoder)(encoder);
                    return Err(format!("OpenH264 Initialize failed with code {rc}"));
                }

                let mut idr_interval = (fps.max(1) * 2) as std::ffi::c_int;
                let _ = set_option(
                    encoder,
                    1, // ENCODER_OPTION_IDR_INTERVAL
                    (&mut idr_interval as *mut std::ffi::c_int).cast(),
                );

                Ok(Self {
                    encoder,
                    width,
                    height,
                    i420_buf: Vec::new(),
                    seq_header: Vec::new(),
                    sent_first_frame: false,
                })
            }
        }

        pub(crate) fn request_keyframe(&self) -> bool {
            if self.encoder.is_null() {
                return false;
            }
            unsafe {
                let vtable = *(self.encoder as *const *const usize);
                let force_intra_frame: unsafe extern "C" fn(
                    *mut std::ffi::c_void,
                    bool,
                    std::ffi::c_int,
                ) -> std::ffi::c_int = std::mem::transmute(*vtable.add(6));
                force_intra_frame(self.encoder, true, -1) == 0
            }
        }

        pub(crate) fn set_bitrate(&self, bitrate: u32) -> bool {
            if self.encoder.is_null() {
                return false;
            }
            unsafe {
                let vtable = *(self.encoder as *const *const usize);
                let set_option: unsafe extern "C" fn(
                    *mut std::ffi::c_void,
                    std::ffi::c_int,
                    *mut std::ffi::c_void,
                ) -> std::ffi::c_int = std::mem::transmute(*vtable.add(7));
                let target = bitrate.clamp(500_000, 20_000_000) as std::ffi::c_int;
                let mut info_all = SBitrateInfo {
                    i_layer: 4, // SPATIAL_LAYER_ALL
                    i_bitrate: target,
                };
                let mut info_0 = SBitrateInfo {
                    i_layer: 0, // SPATIAL_LAYER_0
                    i_bitrate: target,
                };
                let rc_all = set_option(
                    self.encoder,
                    5, // ENCODER_OPTION_BITRATE
                    (&mut info_all as *mut SBitrateInfo).cast(),
                );
                let rc_0 = set_option(
                    self.encoder,
                    5, // ENCODER_OPTION_BITRATE
                    (&mut info_0 as *mut SBitrateInfo).cast(),
                );
                rc_all == 0 || rc_0 == 0
            }
        }

        pub(crate) fn encode(
            &mut self,
            nv12: &[u8],
            hns: i64,
            _dur_hns: i64,
            stop: &AtomicBool,
        ) -> Result<Vec<(bool, Vec<u8>)>, String> {
            let w = self.width as usize;
            let h = self.height as usize;
            let y_size = w * h;
            let uv_size = y_size / 2;
            let expected = y_size + uv_size;
            if stop.load(Ordering::Relaxed) || nv12.len() < expected || self.encoder.is_null() {
                return Ok(Vec::new());
            }

            let quarter = y_size / 4;
            self.i420_buf.resize(expected, 0);
            self.i420_buf[..y_size].copy_from_slice(&nv12[..y_size]);
            {
                let (y_and_u, v_plane) = self.i420_buf.split_at_mut(y_size + quarter);
                let u_plane = &mut y_and_u[y_size..];
                let src_uv = &nv12[y_size..expected];
                for i in 0..quarter {
                    u_plane[i] = src_uv[i * 2];
                    v_plane[i] = src_uv[i * 2 + 1];
                }
            }

            unsafe {
                let api = openh264_enc_api().ok_or_else(|| "libopenh264 encoder unavailable".to_owned())?;
                let y_ptr = self.i420_buf.as_mut_ptr();
                let u_ptr = y_ptr.add(y_size);
                let v_ptr = y_ptr.add(y_size + quarter);
                let pic = SSourcePicture {
                    i_color_format: 23, // videoFormatI420
                    i_stride: [
                        w as std::ffi::c_int,
                        (w / 2) as std::ffi::c_int,
                        (w / 2) as std::ffi::c_int,
                        0,
                    ],
                    p_data: [y_ptr, u_ptr, v_ptr, std::ptr::null_mut()],
                    i_pic_width: w as std::ffi::c_int,
                    i_pic_height: h as std::ffi::c_int,
                    ui_time_stamp: hns / 10_000,
                    b_psnr_y: false,
                    b_psnr_u: false,
                    b_psnr_v: false,
                };

                let vtable = *(self.encoder as *const *const usize);
                let mut raw = Vec::new();
                let e_frame_type: std::ffi::c_int;

                let mut bs_union: FrameBSInfo = std::mem::zeroed();
                let encode_frame: unsafe extern "C" fn(
                    *mut std::ffi::c_void,
                    *const SSourcePicture,
                    *mut FrameBSInfo,
                ) -> std::ffi::c_int = std::mem::transmute(*vtable.add(4));

                let rc = encode_frame(self.encoder, &pic, &mut bs_union);
                if rc != 0 {
                    return Err(format!("OpenH264 EncodeFrame failed: {rc}"));
                }

                if api.minor >= 3 && bs_union.v23.e_frame_type != 0 {
                    let bs_info = &bs_union.v23;
                    if bs_info.e_frame_type == 4 || bs_info.i_layer_num <= 0 {
                        return Ok(Vec::new());
                    }
                    e_frame_type = bs_info.e_frame_type;
                    let layer_count = (bs_info.i_layer_num as usize).min(bs_info.s_layer_info.len());
                    for layer in bs_info.s_layer_info.iter().take(layer_count) {
                        if layer.p_bs_buf.is_null()
                            || layer.p_nal_length_in_byte.is_null()
                            || layer.i_nal_count <= 0
                        {
                            continue;
                        }
                        let nal_lens = std::slice::from_raw_parts(
                            layer.p_nal_length_in_byte,
                            layer.i_nal_count as usize,
                        );
                        let total_bytes: usize = nal_lens.iter().map(|&n| n.max(0) as usize).sum();
                        if total_bytes == 0 {
                            continue;
                        }
                        let layer_bytes = std::slice::from_raw_parts(layer.p_bs_buf, total_bytes);
                        if layer.ui_layer_type == 0 {
                            self.seq_header.clear();
                            self.seq_header.extend_from_slice(layer_bytes);
                        }
                        raw.extend_from_slice(layer_bytes);
                    }
                } else {
                    let bs_info = &bs_union.v20;
                    if bs_info.e_frame_type == 4 || bs_info.i_layer_num <= 0 {
                        return Ok(Vec::new());
                    }
                    e_frame_type = bs_info.e_frame_type;
                    let layer_count = (bs_info.i_layer_num as usize).min(bs_info.s_layer_info.len());
                    for layer in bs_info.s_layer_info.iter().take(layer_count) {
                        if layer.p_bs_buf.is_null()
                            || layer.p_nal_length_in_byte.is_null()
                            || layer.i_nal_count <= 0
                        {
                            continue;
                        }
                        let nal_lens = std::slice::from_raw_parts(
                            layer.p_nal_length_in_byte,
                            layer.i_nal_count as usize,
                        );
                        let total_bytes: usize = nal_lens.iter().map(|&n| n.max(0) as usize).sum();
                        if total_bytes == 0 {
                            continue;
                        }
                        let layer_bytes = std::slice::from_raw_parts(layer.p_bs_buf, total_bytes);
                        if layer.ui_layer_type == 0 {
                            self.seq_header.clear();
                            self.seq_header.extend_from_slice(layer_bytes);
                        }
                        raw.extend_from_slice(layer_bytes);
                    }
                }

                if raw.is_empty() {
                    return Ok(Vec::new());
                }

                let is_idr = !self.sent_first_frame || e_frame_type == 1 || has_h264_idr(&raw);
                let mut bytes = Vec::new();
                if is_idr && !has_h264_sps(&raw) && !self.seq_header.is_empty() {
                    bytes.extend_from_slice(&self.seq_header);
                }
                bytes.extend_from_slice(&raw);
                self.sent_first_frame = true;
                Ok(vec![(is_idr, bytes)])
            }
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) enum ScreenEncoder {
        OpenH264(OpenH264Encoder),
        #[cfg(linux_ffmpeg_video)]
        Hardware(crate::platform::video_encoder::Encoder),
        #[cfg(linux_gst_nvenc)]
        Nvenc(platform::gst_nvenc::Capture),
    }

    #[cfg(target_os = "linux")]
    impl ScreenEncoder {
        pub(crate) fn new_for_codec(
            codec: &str,
            width: u32,
            height: u32,
            fps: u32,
            bitrate: u32,
        ) -> Result<Self, String> {
            #[cfg(linux_ffmpeg_video)]
            match crate::platform::video_encoder::Encoder::new(codec, width, height, fps, bitrate) {
                Ok(encoder) => return Ok(Self::Hardware(encoder)),
                Err(error) if codec != "h264" => return Err(error),
                Err(error) => tracing::debug!(%error, "Hardware H.264 unavailable; using OpenH264"),
            }
            if codec != "h264" {
                return Err(
                    "HEVC hardware encoding requires FFmpeg development libraries at build time".into()
                );
            }
            OpenH264Encoder::new(width, height, fps, bitrate).map(Self::OpenH264)
        }

        #[cfg(linux_ffmpeg_video)]
        fn next_encoder(&mut self, codec: &str, width: u32, height: u32, fps: u32, bitrate: u32) -> bool {
            if let Self::Hardware(encoder) = self {
                if encoder.next_device() {
                    return true;
                }
                if codec == "h264"
                    && let Ok(software) = OpenH264Encoder::new(width, height, fps, bitrate)
                {
                    *self = Self::OpenH264(software);
                    return true;
                }
            }
            false
        }

        pub(crate) fn request_keyframe(&mut self) -> bool {
            match self {
                Self::OpenH264(encoder) => encoder.request_keyframe(),
                #[cfg(linux_ffmpeg_video)]
                Self::Hardware(encoder) => encoder.request_keyframe(),
                #[cfg(linux_gst_nvenc)]
                Self::Nvenc(capture) => capture.command(0),
            }
        }

        pub(crate) fn set_bitrate(&mut self, bitrate: u32) -> bool {
            match self {
                Self::OpenH264(encoder) => encoder.set_bitrate(bitrate),
                #[cfg(linux_ffmpeg_video)]
                Self::Hardware(encoder) => encoder.set_bitrate(bitrate),
                #[cfg(linux_gst_nvenc)]
                Self::Nvenc(capture) => capture.command(bitrate),
            }
        }

        pub(crate) fn encode(
            &mut self,
            nv12: &[u8],
            hns: i64,
            dur_hns: i64,
            stop: &AtomicBool,
        ) -> Result<Vec<(bool, Vec<u8>)>, String> {
            match self {
                Self::OpenH264(encoder) => encoder.encode(nv12, hns, dur_hns, stop),
                #[cfg(linux_ffmpeg_video)]
                Self::Hardware(encoder) => encoder.encode(nv12, hns, stop),
                #[cfg(linux_gst_nvenc)]
                Self::Nvenc(_) => Err("NVENC worker does not accept CPU frames".into()),
            }
        }
    }

    #[cfg(windows)]
    fn new_pc_encoder(
        codec: &str,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
    ) -> Result<ScreenEncoder, String> {
        ScreenEncoder::new_for_codec(codec, width, height, fps, bitrate).map_err(|error| error.to_string())
    }

    #[cfg(target_os = "linux")]
    fn new_pc_encoder(
        codec: &str,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
    ) -> Result<ScreenEncoder, String> {
        ScreenEncoder::new_for_codec(codec, width, height, fps, bitrate)
    }

    #[cfg(windows)]
    fn new_pc_gpu_encoder_with_fallback(
        codec: &mut String,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
        device: &ID3D11Device,
        adapter_luid: u64,
    ) -> Result<ScreenEncoder, String> {
        match ScreenEncoder::new_gpu(codec, width, height, fps, bitrate, device, adapter_luid) {
            Ok(encoder) => Ok(encoder),
            Err(error) if codec == "h265" => {
                tracing::info!(%error, "HEVC GPU screen encoder unavailable; trying H.264 GPU encoder");
                match ScreenEncoder::new_gpu("h264", width, height, fps, bitrate, device, adapter_luid) {
                    Ok(encoder) => {
                        *codec = "h264".into();
                        Ok(encoder)
                    }
                    Err(h264_error) => Err(h264_error.to_string()),
                }
            }
            Err(error) => Err(error.to_string()),
        }
    }

    /// `src_tex` scaled and converted to NV12 in a texture the encoder
    /// doesn't hold; None while it holds them all.
    #[cfg(windows)]
    fn convert_to_gpu_nv12(
        gpu_nv12: &mut Option<GpuFrameConverter>,
        device: &ID3D11Device,
        src_tex: &ID3D11Texture2D,
        dst_w: u32,
        dst_h: u32,
    ) -> windows::core::Result<Option<PooledFrame>> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: valid D3D11 texture interface.
        unsafe { src_tex.GetDesc(&mut desc) };
        let src_size = (desc.Width, desc.Height);
        let dst_size = (dst_w, dst_h);
        if !gpu_nv12.as_ref().is_some_and(|conv| conv.matches(device, src_size, dst_size)) {
            *gpu_nv12 = Some(GpuFrameConverter::nv12(device, src_size, dst_size)?);
        }
        gpu_nv12.as_mut().ok_or_else(|| windows::core::Error::from(E_FAIL))?.convert_pooled(src_tex, None)
    }

    /// Encodes a GPU frame, or with every texture held by the encoder,
    /// collects what it has ready so it lets go of some.
    #[cfg(windows)]
    fn encode_gpu_frame(
        enc: &mut ScreenEncoder,
        frame: Option<PooledFrame>,
        hns: i64,
        dur_hns: i64,
        stop: &AtomicBool,
    ) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
        match frame {
            Some(frame) => enc.encode_surface(frame, hns, dur_hns, stop),
            None => enc.collect(stop),
        }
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

    #[cfg(windows)]
    fn primary_screen_dimensions() -> (u32, u32) {
        // SAFETY: Win32 GDI device context and system metrics calls with balanced ReleaseDC.
        unsafe {
            let hdc = GetDC(None);
            let pw = if !hdc.is_invalid() { GetDeviceCaps(Some(hdc), DESKTOPHORZRES) } else { 0 };
            let ph = if !hdc.is_invalid() { GetDeviceCaps(Some(hdc), DESKTOPVERTRES) } else { 0 };
            if !hdc.is_invalid() {
                let _ = ReleaseDC(None, hdc);
            }
            (
                if pw > 0 { pw as u32 } else { GetSystemMetrics(SM_CXSCREEN).max(640) as u32 },
                if ph > 0 { ph as u32 } else { GetSystemMetrics(SM_CYSCREEN).max(480) as u32 },
            )
        }
    }

    /// Captures the primary desktop monitor into `bgra` scaled to `(dst_w, dst_h)`,
    /// with the pointer, and returns the current physical screen dimensions
    /// `(src_w, src_h)`. With `region` (physical screen pixels), captures only
    /// that, without the pointer (Play on phone), and returns its size.
    #[cfg(windows)]
    fn capture_screen(
        region: Option<RECT>,
        dst_w: u32,
        dst_h: u32,
        bgra: &mut Vec<u8>,
    ) -> Option<(u32, u32)> {
        capture_rect(region.map(|r| (r, false)), dst_w, dst_h, bgra)
    }

    /// One scaled frame for the source picker, without starting a video stream.
    #[cfg(windows)]
    pub(crate) fn display_thumbnail(display: platform::displays::Display) -> Vec<u8> {
        let scale = (144.0 / f64::from(display.width())).min(96.0 / f64::from(display.height())).min(1.0);
        let width = ((f64::from(display.width()) * scale).round() as u32).max(1);
        let height = ((f64::from(display.height()) * scale).round() as u32).max(1);
        let mut bgra = Vec::new();
        if display.current_area() != Some(display.rect)
            || capture_screen(Some(display.rect), width, height, &mut bgra).is_none()
            || display.current_area() != Some(display.rect)
        {
            return Vec::new();
        }
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        let bitmap = platform::image::Bitmap { width, height, bgra };
        platform::image::encode_png(&bitmap)
            .ok()
            .filter(|bytes| bytes.len() <= nectarlink_protocol::messages::mirror::MAX_PREVIEW_BYTES)
            .unwrap_or_default()
    }

    /// What the phone views: the screen at `area` (another screen than the
    /// main one, #442) or else the main one, with the pointer.
    #[cfg(windows)]
    fn capture_shown(area: Option<RECT>, dst_w: u32, dst_h: u32, bgra: &mut Vec<u8>) -> bool {
        capture_rect(area.map(|a| (a, true)), dst_w, dst_h, bgra).is_some()
    }

    #[cfg(target_os = "linux")]
    fn capture_shown(_area: Option<()>, dst_w: u32, dst_h: u32, bgra: &mut Vec<u8>) -> bool {
        capture_screen(None, dst_w, dst_h, bgra).is_some()
    }

    /// [`capture_screen`], with `region`'s flag saying whether to draw the
    /// pointer there (a whole screen) or not (a player's window).
    #[cfg(windows)]
    fn capture_rect(
        region: Option<(RECT, bool)>,
        dst_w: u32,
        dst_h: u32,
        bgra: &mut Vec<u8>,
    ) -> Option<(u32, u32)> {
        let pointer = region.is_none_or(|(_, pointer)| pointer);
        let region = region.map(|(r, _)| r);
        // SAFETY: Win32 GDI device context and bitmap calls with balanced cleanup.
        unsafe {
            let hdc_screen = GetDC(None);
            if hdc_screen.is_invalid() {
                return None;
            }
            let (src_x, src_y, src_w, src_h) = match region {
                Some(r) => {
                    (r.left, r.top, (r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32)
                }
                None => {
                    let phys_w = GetDeviceCaps(Some(hdc_screen), DESKTOPHORZRES);
                    let phys_h = GetDeviceCaps(Some(hdc_screen), DESKTOPVERTRES);
                    let w = if phys_w > 0 { phys_w } else { GetSystemMetrics(SM_CXSCREEN) }.max(1) as u32;
                    let h = if phys_h > 0 { phys_h } else { GetSystemMetrics(SM_CYSCREEN) }.max(1) as u32;
                    (0, 0, w, h)
                }
            };

            let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
            if hdc_mem.is_invalid() {
                let _ = ReleaseDC(None, hdc_screen);
                return None;
            }
            let hbm = CreateCompatibleBitmap(hdc_screen, dst_w as i32, dst_h as i32);
            if hbm.is_invalid() {
                let _ = DeleteDC(hdc_mem);
                let _ = ReleaseDC(None, hdc_screen);
                return None;
            }
            let old = SelectObject(hdc_mem, hbm.into());
            if old.is_invalid() {
                let _ = DeleteDC(hdc_mem);
                let _ = DeleteObject(hbm.into());
                let _ = ReleaseDC(None, hdc_screen);
                return None;
            }
            let _ = SetStretchBltMode(hdc_mem, HALFTONE);
            let ok = StretchBlt(
                hdc_mem,
                0,
                0,
                dst_w as i32,
                dst_h as i32,
                Some(hdc_screen),
                src_x,
                src_y,
                src_w as i32,
                src_h as i32,
                SRCCOPY,
            )
            .as_bool();

            // Draw the mouse cursor at its scaled position so the phone user sees where they point.
            let mut ci = CURSORINFO {
                cbSize: size_of::<CURSORINFO>() as u32,
                flags: Default::default(),
                hCursor: Default::default(),
                ptScreenPos: POINT::default(),
            };
            if pointer && GetCursorInfo(&mut ci).is_ok() && (ci.flags.0 & CURSOR_SHOWING.0) != 0 {
                // The image's top-left, so its hotspot lands on the pointer's spot.
                let (hx, hy) = cursor_hotspot(ci.hCursor);
                let cx = (((ci.ptScreenPos.x - src_x) as i64) * (dst_w as i64) / (src_w as i64)) as i32 - hx;
                let cy = (((ci.ptScreenPos.y - src_y) as i64) * (dst_h as i64) / (src_h as i64)) as i32 - hy;
                let _ = DrawIconEx(hdc_mem, cx, cy, ci.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
            }

            let needed = (dst_w as usize) * (dst_h as usize) * 4;
            bgra.resize(needed, 0);

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: dst_w as i32,
                    biHeight: -(dst_h as i32), // Top-down DIB.
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    biSizeImage: needed as u32,
                    ..Default::default()
                },
                ..Default::default()
            };

            // GetDIBits requires the captured bitmap to be detached from the drawing DC.
            let detached = SelectObject(hdc_mem, old) == hbm.into();
            let _ = DeleteDC(hdc_mem);
            let lines = if ok && detached {
                GetDIBits(
                    hdc_screen,
                    hbm,
                    0,
                    dst_h,
                    Some(bgra.as_mut_ptr().cast()),
                    &mut bmi,
                    windows::Win32::Graphics::Gdi::DIB_RGB_COLORS,
                )
            } else {
                0
            };
            let _ = DeleteObject(hbm.into());
            let _ = ReleaseDC(None, hdc_screen);

            if lines == dst_h as i32 { Some((src_w, src_h)) } else { None }
        }
    }

    #[cfg(target_os = "linux")]
    #[repr(C)]
    struct XWindowAttributes {
        x: std::ffi::c_int,
        y: std::ffi::c_int,
        width: std::ffi::c_int,
        height: std::ffi::c_int,
        border_width: std::ffi::c_int,
        depth: std::ffi::c_int,
        visual: *mut std::ffi::c_void,
        root: std::ffi::c_ulong,
        class: std::ffi::c_int,
        bit_gravity: std::ffi::c_int,
        win_gravity: std::ffi::c_int,
        backing_store: std::ffi::c_int,
        backing_planes: std::ffi::c_ulong,
        backing_pixel: std::ffi::c_ulong,
        save_under: std::ffi::c_int,
        colormap: std::ffi::c_ulong,
        map_installed: std::ffi::c_int,
        map_state: std::ffi::c_int,
        all_event_masks: std::ffi::c_long,
        your_event_mask: std::ffi::c_long,
        do_not_propagate_mask: std::ffi::c_long,
        override_redirect: std::ffi::c_int,
        screen: *mut std::ffi::c_void,
    }

    #[cfg(target_os = "linux")]
    #[repr(C)]
    struct XImageFuncs {
        create_image: *mut std::ffi::c_void,
        destroy_image: Option<unsafe extern "C" fn(*mut XImage) -> std::ffi::c_int>,
        get_pixel: *mut std::ffi::c_void,
        put_pixel: *mut std::ffi::c_void,
        sub_image: *mut std::ffi::c_void,
        add_pixel: *mut std::ffi::c_void,
    }

    #[cfg(target_os = "linux")]
    #[repr(C)]
    struct XImage {
        width: std::ffi::c_int,
        height: std::ffi::c_int,
        xoffset: std::ffi::c_int,
        format: std::ffi::c_int,
        data: *mut u8,
        byte_order: std::ffi::c_int,
        bitmap_unit: std::ffi::c_int,
        bitmap_bit_order: std::ffi::c_int,
        bitmap_pad: std::ffi::c_int,
        depth: std::ffi::c_int,
        bytes_per_line: std::ffi::c_int,
        bits_per_pixel: std::ffi::c_int,
        red_mask: std::ffi::c_ulong,
        green_mask: std::ffi::c_ulong,
        blue_mask: std::ffi::c_ulong,
        obdata: *mut std::ffi::c_void,
        f: XImageFuncs,
    }

    #[cfg(target_os = "linux")]
    struct X11Api {
        open_display: unsafe extern "C" fn(*const std::ffi::c_char) -> *mut std::ffi::c_void,
        default_root_window: unsafe extern "C" fn(*mut std::ffi::c_void) -> std::ffi::c_ulong,
        get_window_attributes: unsafe extern "C" fn(
            *mut std::ffi::c_void,
            std::ffi::c_ulong,
            *mut XWindowAttributes,
        ) -> std::ffi::c_int,
        get_image: unsafe extern "C" fn(
            *mut std::ffi::c_void,
            std::ffi::c_ulong,
            std::ffi::c_int,
            std::ffi::c_int,
            std::ffi::c_uint,
            std::ffi::c_uint,
            std::ffi::c_ulong,
            std::ffi::c_int,
        ) -> *mut XImage,
        query_pointer: unsafe extern "C" fn(
            *mut std::ffi::c_void,
            std::ffi::c_ulong,
            *mut std::ffi::c_ulong,
            *mut std::ffi::c_ulong,
            *mut std::ffi::c_int,
            *mut std::ffi::c_int,
            *mut std::ffi::c_int,
            *mut std::ffi::c_int,
            *mut std::ffi::c_uint,
        ) -> std::ffi::c_int,
        close_display: unsafe extern "C" fn(*mut std::ffi::c_void) -> std::ffi::c_int,
        free: unsafe extern "C" fn(*mut std::ffi::c_void) -> std::ffi::c_int,
    }

    /// Xlib's own error handler ends the process. A failed capture call
    /// (BadMatch from XGetImage, #548) only fails that frame instead.
    #[cfg(target_os = "linux")]
    unsafe extern "C" fn x11_capture_error(
        _display: *mut std::ffi::c_void,
        event: *mut XErrorEvent,
    ) -> std::ffi::c_int {
        // SAFETY: Xlib passes a valid event for the call.
        let (code, request) = unsafe { ((*event).error_code, (*event).request_code) };
        tracing::warn!(code, request, "X11 error during screen capture");
        0
    }

    #[cfg(target_os = "linux")]
    #[repr(C)]
    struct XErrorEvent {
        kind: std::ffi::c_int,
        display: *mut std::ffi::c_void,
        resourceid: std::ffi::c_ulong,
        serial: std::ffi::c_ulong,
        error_code: u8,
        request_code: u8,
        minor_code: u8,
    }

    #[cfg(target_os = "linux")]
    type XErrorHandler =
        Option<unsafe extern "C" fn(*mut std::ffi::c_void, *mut XErrorEvent) -> std::ffi::c_int>;

    #[cfg(target_os = "linux")]
    fn x11_api() -> Option<&'static X11Api> {
        static API: std::sync::OnceLock<Option<X11Api>> = std::sync::OnceLock::new();
        API.get_or_init(|| unsafe {
            let candidates = [c"libX11.so.6", c"libX11.so"];
            let mut lib = std::ptr::null_mut();
            for name in candidates {
                lib = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
                if !lib.is_null() {
                    break;
                }
            }
            if lib.is_null() {
                return None;
            }
            let set_error_handler: unsafe extern "C" fn(XErrorHandler) -> XErrorHandler =
                dl_sym(lib, c"XSetErrorHandler")?;
            set_error_handler(Some(x11_capture_error));
            Some(X11Api {
                open_display: dl_sym(lib, c"XOpenDisplay")?,
                default_root_window: dl_sym(lib, c"XDefaultRootWindow")?,
                get_window_attributes: dl_sym(lib, c"XGetWindowAttributes")?,
                get_image: dl_sym(lib, c"XGetImage")?,
                query_pointer: dl_sym(lib, c"XQueryPointer")?,
                close_display: dl_sym(lib, c"XCloseDisplay")?,
                free: dl_sym(lib, c"XFree")?,
            })
        })
        .as_ref()
    }

    #[cfg(target_os = "linux")]
    struct ThreadX11Display(*mut std::ffi::c_void);

    #[cfg(target_os = "linux")]
    impl Drop for ThreadX11Display {
        fn drop(&mut self) {
            if !self.0.is_null()
                && let Some(api) = x11_api()
            {
                unsafe {
                    let _ = (api.close_display)(self.0);
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn with_x11_display<R>(f: impl FnOnce(&X11Api, *mut std::ffi::c_void) -> Option<R>) -> Option<R> {
        std::thread_local! {
            static DISPLAY: std::cell::RefCell<Option<ThreadX11Display>> = const { std::cell::RefCell::new(None) };
        }
        let api = x11_api()?;
        DISPLAY.with(|cell| {
            let mut borrow = cell.borrow_mut();
            if borrow.is_none() {
                let dpy = unsafe { (api.open_display)(std::ptr::null()) };
                if !dpy.is_null() {
                    *borrow = Some(ThreadX11Display(dpy));
                }
            }
            let dpy = borrow.as_ref()?.0;
            f(api, dpy)
        })
    }

    #[cfg(target_os = "linux")]
    fn primary_screen_dimensions() -> (u32, u32) {
        with_x11_display(|api, dpy| unsafe {
            let root = (api.default_root_window)(dpy);
            let mut attrs: XWindowAttributes = std::mem::zeroed();
            if (api.get_window_attributes)(dpy, root, &mut attrs) != 0 && attrs.width > 0 && attrs.height > 0
            {
                Some((attrs.width as u32, attrs.height as u32))
            } else {
                None
            }
        })
        .unwrap_or((1920, 1080))
    }

    /// Where X has the pointer, and the size of its screen. In Gamescope's
    /// session Xwayland's pointer follows Gamescope's own.
    #[cfg(target_os = "linux")]
    fn x11_pointer() -> Option<((i32, i32), (u32, u32))> {
        with_x11_display(|api, dpy| unsafe {
            let root = (api.default_root_window)(dpy);
            let mut attrs: XWindowAttributes = std::mem::zeroed();
            if (api.get_window_attributes)(dpy, root, &mut attrs) == 0
                || attrs.width <= 0
                || attrs.height <= 0
            {
                return None;
            }
            let mut root_ret: std::ffi::c_ulong = 0;
            let mut child_ret: std::ffi::c_ulong = 0;
            let mut root_x: std::ffi::c_int = 0;
            let mut root_y: std::ffi::c_int = 0;
            let mut win_x: std::ffi::c_int = 0;
            let mut win_y: std::ffi::c_int = 0;
            let mut mask_ret: std::ffi::c_uint = 0;
            let on_screen = (api.query_pointer)(
                dpy,
                root,
                &mut root_ret,
                &mut child_ret,
                &mut root_x,
                &mut root_y,
                &mut win_x,
                &mut win_y,
                &mut mask_ret,
            ) != 0;
            (on_screen && root_x >= 0 && root_y >= 0)
                .then_some(((root_x, root_y), (attrs.width as u32, attrs.height as u32)))
        })
    }

    /// The pointer drawn into a picture that comes without one (Gamescope's):
    /// shown while it moves, and hidden a while after it stops, as Gamescope
    /// hides its own. A pointer that hasn't moved since sharing began stays
    /// hidden, so a game played with a controller gets no arrow on top.
    #[cfg(target_os = "linux")]
    #[derive(Default)]
    struct DrawnPointer {
        last: Option<(i32, i32)>,
        moved: Option<Instant>,
    }

    #[cfg(target_os = "linux")]
    impl DrawnPointer {
        const HIDE_AFTER: Duration = Duration::from_secs(3);

        /// Where to draw the pointer in a `dst`-sized picture, given where it
        /// is on its screen and that screen's size, if it shows at all.
        fn place(
            &mut self,
            pointer: Option<((i32, i32), (u32, u32))>,
            (dst_w, dst_h): (u32, u32),
            now: Instant,
        ) -> Option<(i32, i32)> {
            let ((x, y), (screen_w, screen_h)) = pointer?;
            if self.last != Some((x, y)) {
                if self.last.is_some() {
                    self.moved = Some(now);
                }
                self.last = Some((x, y));
            }
            self.moved.filter(|&moved| now.saturating_duration_since(moved) < Self::HIDE_AFTER)?;
            let scale = |at: i32, screen: u32, dst: u32| {
                (i64::from(at) * i64::from(dst) / i64::from(screen.max(1))) as i32
            };
            Some((scale(x, screen_w, dst_w), scale(y, screen_h, dst_h)))
        }
    }

    #[cfg(target_os = "linux")]
    fn draw_cursor_pointer(bgra: &mut [u8], dst_w: u32, dst_h: u32, cx: i32, cy: i32) {
        // 12x16 arrow cursor bitmap (1 = black border, 2 = white fill).
        const CURSOR: [[u8; 10]; 14] = [
            [1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            [1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
            [1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
            [1, 2, 2, 1, 0, 0, 0, 0, 0, 0],
            [1, 2, 2, 2, 1, 0, 0, 0, 0, 0],
            [1, 2, 2, 2, 2, 1, 0, 0, 0, 0],
            [1, 2, 2, 2, 2, 2, 1, 0, 0, 0],
            [1, 2, 2, 2, 2, 2, 2, 1, 0, 0],
            [1, 2, 2, 2, 2, 2, 2, 2, 1, 0],
            [1, 2, 2, 2, 2, 1, 1, 1, 1, 1],
            [1, 2, 2, 1, 2, 1, 0, 0, 0, 0],
            [1, 2, 1, 0, 1, 2, 1, 0, 0, 0],
            [1, 1, 0, 0, 1, 2, 1, 0, 0, 0],
            [0, 0, 0, 0, 0, 1, 1, 0, 0, 0],
        ];
        for (dy, row) in CURSOR.iter().enumerate() {
            let py = cy + dy as i32;
            if py < 0 || py >= dst_h as i32 {
                continue;
            }
            for (dx, &cell) in row.iter().enumerate() {
                if cell == 0 {
                    continue;
                }
                let px = cx + dx as i32;
                if px < 0 || px >= dst_w as i32 {
                    continue;
                }
                let idx = ((py as usize) * (dst_w as usize) + (px as usize)) * 4;
                let val = if cell == 2 { 0xFF } else { 0x00 };
                bgra[idx] = val;
                bgra[idx + 1] = val;
                bgra[idx + 2] = val;
                bgra[idx + 3] = 0xFF;
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn has_executable(name: &str) -> bool {
        let Some(path_var) = std::env::var_os("PATH") else {
            return false;
        };
        std::env::split_paths(&path_var).any(|dir| dir.join(name).is_file())
    }

    /// Whether gst-launch and its PipeWire source are installed (gstreamer1.0-tools
    /// and gstreamer1.0-pipewire on Debian and Ubuntu), which Wayland capture uses.
    #[cfg(target_os = "linux")]
    pub(crate) fn pipewire_capture_installed() -> bool {
        has_executable("gst-launch-1.0")
            && platform::run_cmd_timeout(
                "gst-inspect-1.0",
                &["--exists", "pipewiresrc"],
                Duration::from_secs(2),
            )
            .is_some_and(|out| out.status.success())
    }

    /// [`pipewire_capture_installed`], checked once: the capabilities are worked
    /// out on a Tokio worker each time a toggle or session changes, and the
    /// check runs gst-inspect. A mirror request checks again.
    #[cfg(target_os = "linux")]
    fn pipewire_capture_found() -> bool {
        static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *FOUND.get_or_init(pipewire_capture_installed)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn wayland_session() -> bool {
        std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
    }

    /// Whether the screen is shared from PipeWire rather than X11: through the
    /// portal on Wayland, or from Gamescope's own node in its session (Steam's
    /// Game Mode), where the X11 root is black but for the cursor.
    #[cfg(target_os = "linux")]
    fn pipewire_screen() -> bool {
        wayland_session() || platform::gamescope::screen_source().is_some()
    }

    #[cfg(target_os = "linux")]
    type LatestFrame = Arc<Mutex<Option<WaylandFrame>>>;

    #[cfg(target_os = "linux")]
    struct WaylandFrame {
        received: Instant,
        pixels: Vec<u8>,
        black_since: Option<Instant>,
    }

    #[cfg(target_os = "linux")]
    const WAYLAND_BLACK_TIMEOUT: Duration = Duration::from_secs(3);

    #[cfg(target_os = "linux")]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum WaylandCaptureMode {
        PipeWire,
        OpenGl,
        RetryPipeWire,
        LastOpenGl,
    }

    #[cfg(target_os = "linux")]
    impl WaylandCaptureMode {
        fn uses_gl(self) -> bool {
            matches!(self, Self::OpenGl | Self::LastOpenGl)
        }

        fn fallback(self) -> Option<Self> {
            match self {
                Self::PipeWire => Some(Self::OpenGl),
                Self::OpenGl => Some(Self::RetryPipeWire),
                Self::RetryPipeWire => Some(Self::LastOpenGl),
                Self::LastOpenGl => None,
            }
        }
    }

    /// A black desktop can be legitimate. Use this only to trigger one retry,
    /// allowing a few non-black samples for the cursor embedded by the portal.
    #[cfg(target_os = "linux")]
    fn wayland_frame_is_nearly_black(pixels: &[u8]) -> bool {
        const SAMPLE_STRIDE: usize = 257;
        let samples = pixels.as_chunks::<4>().0.iter().step_by(SAMPLE_STRIDE);
        let allowed = samples.len() / 100;
        samples.filter(|pixel| pixel[..3].iter().any(|&value| value > 4)).nth(allowed).is_none()
    }

    #[cfg(target_os = "linux")]
    struct WaylandScreenCaster {
        target: String,
        started: Instant,
        child: std::process::Child,
        latest_frame: LatestFrame,
        /// The frame size the pipeline scales to.
        size: (u32, u32),
        mode: WaylandCaptureMode,
    }

    #[cfg(target_os = "linux")]
    impl Drop for WaylandScreenCaster {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[cfg(target_os = "linux")]
    impl WaylandScreenCaster {
        /// The fd number the portal's PipeWire connection gets in the capture process.
        const REMOTE_FD: i32 = 3;

        /// Starts gst-launch reading the portal's stream and writing
        /// raw BGRx frames of `dst_w` x `dst_h` to its stdout.
        fn spawn_pipeline(
            runtime: &tokio::runtime::Runtime,
            portal: &ScreenPortal,
            target: &str,
            (dst_w, dst_h): (u32, u32),
            mode: WaylandCaptureMode,
        ) -> anyhow::Result<(std::process::Child, LatestFrame)> {
            use std::io::{BufRead, BufReader, Read};
            use std::os::fd::AsRawFd;
            use std::os::unix::process::CommandExt;
            use std::process::{Command, Stdio};

            let remote = runtime.block_on(portal.open_remote())?;
            let raw = remote.as_raw_fd();
            let mut cmd = Command::new("gst-launch-1.0");
            cmd.args(pipeline_args(target, dst_w, dst_h, mode, pipewire_source_property))
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            // SAFETY: runs in the child between fork and exec and only makes
            // async-signal-safe system calls.
            unsafe {
                cmd.pre_exec(move || {
                    let _ = libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                    if raw == Self::REMOTE_FD {
                        // Already in place: only let it survive exec.
                        if libc::fcntl(raw, libc::F_SETFD, 0) < 0 {
                            return Err(std::io::Error::last_os_error());
                        }
                    } else if libc::dup2(raw, Self::REMOTE_FD) < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            let mut child = cmd.spawn()?;
            drop(remote);
            let mut stdout = child.stdout.take().expect("GStreamer stdout is piped");
            let stderr = child.stderr.take().expect("GStreamer stderr is piped");
            let latest_frame = Arc::new(Mutex::new(None));
            let frame_slot = Arc::clone(&latest_frame);
            let frame_bytes = (dst_w as usize) * (dst_h as usize) * 4;
            let started = Instant::now();
            let log_target = target.to_owned();
            let diagnostics =
                std::thread::Builder::new().name("wayland-screencast-log".into()).spawn(move || {
                    for (index, line) in BufReader::new(stderr).lines().map_while(Result::ok).enumerate() {
                        if index < 20 {
                            tracing::warn!(target = %log_target, ?mode, detail = %line, "GStreamer screen capture");
                        }
                    }
                });
            let log_target = target.to_owned();
            let readers = diagnostics.and_then(|_| {
                std::thread::Builder::new().name("wayland-screencast-reader".into()).spawn(move || {
                    let mut buf = vec![0u8; frame_bytes];
                    let mut first_frame = true;
                    let mut black_since = None;
                    while stdout.read_exact(&mut buf).is_ok() {
                        let received = Instant::now();
                        if first_frame {
                            first_frame = false;
                            tracing::info!(
                                target = %log_target,
                                ?mode,
                                elapsed_ms = started.elapsed().as_millis() as u64,
                                "received the first Wayland screen capture frame"
                            );
                        }
                        if mode == WaylandCaptureMode::OpenGl && wayland_frame_is_nearly_black(&buf) {
                            black_since.get_or_insert(received);
                        } else {
                            black_since = None;
                        }
                        for chunk in buf.as_chunks_mut::<4>().0 {
                            chunk[3] = 0xFF;
                        }
                        *frame_slot.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(WaylandFrame { received, pixels: buf.clone(), black_since });
                    }
                })
            });
            if let Err(error) = readers {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.into());
            }

            Ok((child, latest_frame))
        }

        fn start(
            runtime: &tokio::runtime::Runtime,
            portal: &ScreenPortal,
            target: String,
            size: (u32, u32),
        ) -> anyhow::Result<Self> {
            let mode = WaylandCaptureMode::PipeWire;
            let (child, latest_frame) = Self::spawn_pipeline(runtime, portal, &target, size, mode)?;
            Ok(Self { target, started: Instant::now(), child, latest_frame, size, mode })
        }

        fn recover(
            &mut self,
            runtime: &tokio::runtime::Runtime,
            portal: &ScreenPortal,
            reason: &str,
        ) -> anyhow::Result<bool> {
            let Some(next) = self.mode.fallback().filter(|next| !next.uses_gl() || gl_elements_installed())
            else {
                anyhow::bail!("{reason}");
            };
            tracing::warn!(target = %self.target, from = ?self.mode, to = ?next, reason,
                "switching Wayland screen capture pipeline");
            let _ = self.child.kill();
            let _ = self.child.wait();
            let (child, latest_frame) = Self::spawn_pipeline(runtime, portal, &self.target, self.size, next)?;
            self.child = child;
            self.latest_frame = latest_frame;
            self.started = Instant::now();
            self.mode = next;
            Ok(false)
        }

        fn capture(
            &mut self,
            runtime: &tokio::runtime::Runtime,
            portal: &ScreenPortal,
            bgra: &mut Vec<u8>,
        ) -> anyhow::Result<bool> {
            const FRAME_TIMEOUT: Duration = Duration::from_secs(8);
            const TRY_GL_AFTER: Duration = Duration::from_secs(3);
            if let Some(status) = self.child.try_wait()? {
                return self.recover(runtime, portal, &format!("GStreamer capture exited ({status})"));
            }
            let latest = self.latest_frame.lock().unwrap_or_else(|e| e.into_inner());
            let reason = match latest.as_ref() {
                Some(frame) if frame.received.elapsed() >= FRAME_TIMEOUT => {
                    "capture stopped supplying frames"
                }
                Some(frame)
                    if frame.black_since.is_some_and(|at| frame.received - at >= WAYLAND_BLACK_TIMEOUT) =>
                {
                    "OpenGL capture has been nearly black for 3 seconds"
                }
                Some(frame) => {
                    bgra.clear();
                    bgra.extend_from_slice(&frame.pixels);
                    return Ok(true);
                }
                None if self.started.elapsed() >= FRAME_TIMEOUT => "capture supplied no frames",
                None if !self.mode.uses_gl() && self.started.elapsed() >= TRY_GL_AFTER => {
                    drop(latest);
                    if !gl_elements_installed()
                        || self.latest_frame.lock().unwrap_or_else(|e| e.into_inner()).is_some()
                    {
                        return Ok(false);
                    }
                    return self.recover(runtime, portal, "PipeWire capture supplied no frame in 3 seconds");
                }
                None => return Ok(false),
            };
            drop(latest);
            self.recover(runtime, portal, reason)
        }
    }

    /// Whether GStreamer's OpenGL elements are installed (gst-plugins-base's gl).
    #[cfg(target_os = "linux")]
    fn gl_elements_installed() -> bool {
        static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *HAS.get_or_init(|| {
            ["glupload", "glcolorconvert", "gldownload"].iter().all(|element| {
                platform::run_cmd_timeout("gst-inspect-1.0", &["--exists", element], Duration::from_secs(2))
                    .is_some_and(|out| out.status.success())
            })
        })
    }

    #[cfg(target_os = "linux")]
    fn pipewire_source_property(name: &str) -> bool {
        static INSPECT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        INSPECT
            .get_or_init(|| {
                platform::run_cmd_timeout("gst-inspect-1.0", &["pipewiresrc"], Duration::from_secs(2))
                    .filter(|out| out.status.success())
                    .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
                    .unwrap_or_default()
            })
            .lines()
            .any(|line| line.split_whitespace().next() == Some(name))
    }

    #[cfg(target_os = "linux")]
    fn pipewire_target(source: ScreenSource, has_target_object: bool) -> String {
        if let Some(serial) = source.serial.filter(|_| has_target_object) {
            format!("target-object={serial}")
        } else {
            format!("path={}", source.node_id)
        }
    }

    #[cfg(target_os = "linux")]
    fn check_pipewire_target(stream_count: usize, stream_properties: bool) -> anyhow::Result<()> {
        anyhow::ensure!(
            stream_count <= 1 || stream_properties,
            "sharing multiple Wayland streams requires pipewiresrc with stream-properties"
        );
        Ok(())
    }

    /// gst-launch arguments: read the selected stream through the portal's
    /// PipeWire connection (fd 3) and write raw BGRx frames to stdout.
    #[cfg(target_os = "linux")]
    fn pipeline_args(
        target: &str,
        dst_w: u32,
        dst_h: u32,
        mode: WaylandCaptureMode,
        has_property: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        let mut args = vec![
            "-q".to_owned(),
            "pipewiresrc".to_owned(),
            format!("fd={}", WaylandScreenCaster::REMOTE_FD),
            target.to_owned(),
            "do-timestamp=true".to_owned(),
            // Static desktops can go without damage events.
            "keepalive-time=1000".to_owned(),
        ];
        if has_property("stream-properties") {
            args.push(PIPEWIRE_EXACT_TARGET.to_owned());
        }
        if has_property("on-disconnect") {
            args.push("on-disconnect=error".to_owned());
        }
        if mode.uses_gl() {
            args.extend(["!", "glupload", "!", "glcolorconvert"].map(str::to_owned));
            if mode == WaylandCaptureMode::OpenGl {
                // Shrink the texture before reading it back to system memory.
                // LastOpenGl keeps the original path if this fails.
                args.extend(
                    ["!", "video/x-raw(memory:GLMemory),format=RGBA", "!", "glcolorscale"].map(str::to_owned),
                );
                args.push("!".to_owned());
                args.push(format!("video/x-raw(memory:GLMemory),format=RGBA,width={dst_w},height={dst_h}"));
            }
            args.extend(["!", "gldownload", "!", "video/x-raw,format=RGBA"].map(str::to_owned));
        } else {
            // Request system memory from PipeWire. videoconvert also accepts
            // DMA-BUF caps, which would let the two paths select the same buffers.
            args.extend(["!", "video/x-raw"].map(str::to_owned));
        }
        args.extend([
            "!".to_owned(),
            "videoconvert".to_owned(),
            "!".to_owned(),
            "videoscale".to_owned(),
            "!".to_owned(),
            format!("video/x-raw,format=BGRx,width={dst_w},height={dst_h}"),
            "!".to_owned(),
            "fdsink".to_owned(),
            "fd=1".to_owned(),
        ]);
        args
    }

    #[cfg(target_os = "linux")]
    fn capture_screen(
        region: Option<crate::platform::browser::RECT>,
        dst_w: u32,
        dst_h: u32,
        bgra: &mut Vec<u8>,
    ) -> Option<(u32, u32)> {
        with_x11_display(|api, dpy| unsafe {
            let root = (api.default_root_window)(dpy);
            let mut attrs: XWindowAttributes = std::mem::zeroed();
            if (api.get_window_attributes)(dpy, root, &mut attrs) == 0
                || attrs.width <= 0
                || attrs.height <= 0
            {
                return None;
            }
            let full_w = attrs.width;
            let full_h = attrs.height;
            let (src_x, src_y, src_w, src_h) = match region {
                Some(r) => {
                    let x0 = r.left.clamp(0, full_w - 1);
                    let y0 = r.top.clamp(0, full_h - 1);
                    let x1 = r.right.clamp(x0 + 1, full_w);
                    let y1 = r.bottom.clamp(y0 + 1, full_h);
                    (x0, y0, (x1 - x0) as u32, (y1 - y0) as u32)
                }
                None => (0, 0, full_w as u32, full_h as u32),
            };

            let img = (api.get_image)(
                dpy,
                root,
                src_x,
                src_y,
                src_w,
                src_h,
                !0 as std::ffi::c_ulong, // AllPlanes
                2,                       // ZPixmap
            );
            if img.is_null() {
                return None;
            }
            let bytes_per_line = (*img).bytes_per_line.max(0) as usize;
            let bits = (*img).bits_per_pixel;
            let bpp = bits.max(0) as usize / 8;
            let min_stride = (src_w as usize).checked_mul(bpp);
            if (*img).data.is_null()
                || !matches!(bits, 24 | 32)
                || min_stride.is_none_or(|stride| bytes_per_line < stride)
            {
                if let Some(destroy) = (*img).f.destroy_image {
                    let _ = destroy(img);
                } else {
                    if !(*img).data.is_null() {
                        libc::free((*img).data.cast());
                    }
                    let _ = (api.free)(img.cast());
                }
                return None;
            }

            let needed = (dst_w as usize) * (dst_h as usize) * 4;
            bgra.resize(needed, 0);

            for y in 0..dst_h {
                let sy =
                    ((u64::from(y) * u64::from(src_h)) / u64::from(dst_h)).min(u64::from(src_h - 1)) as usize;
                let src_row = (*img).data.add(sy * bytes_per_line);
                let dst_row_offset = (y as usize) * (dst_w as usize) * 4;
                for x in 0..dst_w {
                    let sx = ((u64::from(x) * u64::from(src_w)) / u64::from(dst_w)).min(u64::from(src_w - 1))
                        as usize;
                    let px = src_row.add(sx * bpp);
                    let dst_idx = dst_row_offset + (x as usize) * 4;
                    bgra[dst_idx] = *px;
                    bgra[dst_idx + 1] = *px.add(1);
                    bgra[dst_idx + 2] = *px.add(2);
                    bgra[dst_idx + 3] = 0xFF;
                }
            }

            let mut root_ret: std::ffi::c_ulong = 0;
            let mut child_ret: std::ffi::c_ulong = 0;
            let mut root_x: std::ffi::c_int = 0;
            let mut root_y: std::ffi::c_int = 0;
            let mut win_x: std::ffi::c_int = 0;
            let mut win_y: std::ffi::c_int = 0;
            let mut mask_ret: std::ffi::c_uint = 0;
            if region.is_none()
                && (api.query_pointer)(
                    dpy,
                    root,
                    &mut root_ret,
                    &mut child_ret,
                    &mut root_x,
                    &mut root_y,
                    &mut win_x,
                    &mut win_y,
                    &mut mask_ret,
                ) != 0
                && root_x >= 0
                && root_y >= 0
            {
                let cx = ((root_x as i64) * (dst_w as i64) / (src_w as i64)) as i32;
                let cy = ((root_y as i64) * (dst_h as i64) / (src_h as i64)) as i32;
                draw_cursor_pointer(bgra, dst_w, dst_h, cx, cy);
            }

            if let Some(destroy) = (*img).f.destroy_image {
                let _ = destroy(img);
            } else {
                libc::free((*img).data.cast());
                let _ = (api.free)(img.cast());
            }

            Some((src_w, src_h))
        })
    }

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

    #[cfg(target_os = "linux")]
    fn run_serialized_capture<T>(
        gate: &Mutex<()>,
        stop: &AtomicBool,
        run: impl FnOnce() -> anyhow::Result<T>,
    ) -> anyhow::Result<Option<T>> {
        let _guard = gate.lock().unwrap_or_else(|e| e.into_inner());
        if stop.load(Ordering::Acquire) {
            return Ok(None);
        }
        run().map(Some)
    }

    #[cfg(target_os = "linux")]
    fn run_camera_session(
        node: &Node,
        peer: DeviceId,
        options: &MirrorStart,
        stop: &Arc<AtomicBool>,
        force_keyframe: &AtomicBool,
    ) -> anyhow::Result<()> {
        // A viewer can reconnect or be replaced while the previous webcam
        // worker is still stopping GStreamer. Wait until the old capture has
        // released the V4L2 device before opening it again.
        static CAMERA_CAPTURE: Mutex<()> = Mutex::new(());
        run_serialized_capture(&CAMERA_CAPTURE, stop, || {
            capture_once(node, peer, options, stop, force_keyframe, None)
        })?;
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn run_wayland_session(
        runtime: &tokio::runtime::Runtime,
        node: &Node,
        peer: DeviceId,
        options: MirrorStart,
        stop: &Arc<AtomicBool>,
        force_keyframe: &AtomicBool,
    ) -> anyhow::Result<()> {
        // A viewer can be replaced while its worker is still unwinding. Wait
        // until its capture and portal have closed before opening another.
        static CAPTURE: Mutex<()> = Mutex::new(());
        let _capture = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        anyhow::ensure!(
            pipewire_capture_installed(),
            "sharing the screen on Wayland needs GStreamer's PipeWire plugin (gst-launch-1.0 and pipewiresrc)"
        );
        let mut portal = match platform::gamescope::screen_source() {
            Some(source) => {
                tracing::info!(node = source.node_id, serial = ?source.serial, size = ?source.size,
                    "sharing Gamescope's screen");
                if remote_input_allowed(peer) {
                    platform::input::prepare_gamescope_pointer();
                }
                ScreenPortal::gamescope(source)
            }
            None => runtime.block_on(ScreenPortal::open(
                remote_input_allowed(peer),
                &core_host::host().data_dir,
                || stop.load(Ordering::Acquire),
            ))?,
        };
        let result = share_wayland(node, peer, options, stop, force_keyframe, &mut portal);
        runtime.block_on(portal.close());
        result
    }

    #[cfg(target_os = "linux")]
    fn share_wayland(
        node: &Node,
        peer: DeviceId,
        mut options: MirrorStart,
        stop: &Arc<AtomicBool>,
        force_keyframe: &AtomicBool,
        portal: &mut ScreenPortal,
    ) -> anyhow::Result<()> {
        check_pipewire_target(portal.stream_count, pipewire_source_property("stream-properties"))?;
        {
            let mut guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            let Some(selection) =
                guard.as_mut().filter(|s| Arc::ptr_eq(&s.stop, stop)).and_then(|s| s.wayland.as_mut())
            else {
                return Ok(());
            };
            selection.multiple_sources = portal.sources.len() > 1;
            selection.view_only = portal.view_only;
            selection.displays =
                Some(if portal.view_only { Vec::new() } else { wayland_displays(&portal.sources) });
            if let Some(next) = selection.pending.take() {
                options = next;
            }
        }
        while !stop.load(Ordering::Acquire) {
            let mut result = capture_once(node, peer, &options, stop, force_keyframe, Some(portal));
            if !portal.finish_pointer() && result.is_ok() && !stop.load(Ordering::Acquire) {
                // Don't reuse a portal session that may still have the button held down.
                result = Err(anyhow::anyhow!("couldn't release the Wayland screen sharing pointer"));
            }
            let next = {
                let mut guard = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
                let Some(active) = guard.as_mut().filter(|s| Arc::ptr_eq(&s.stop, stop)) else {
                    return Ok(());
                };
                active.video_ready = false;
                active.input_portal = None;
                active.wayland.as_mut().and_then(|s| s.finish_capture(result.is_err()))
            };
            result?;
            let Some(next) = next else { break };
            if portal.sources.len() == 1 && !portal.view_only {
                platform::input::release_held_buttons();
                crate::remote::clear_held_buttons();
                crate::pointer_in::clear_held_buttons();
            }
            tracing::debug!(peer = %peer.short(), display = ?next.display, "restarting Wayland capture in the same portal session");
            options = next;
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn wayland_replacement_pending(stop: &Arc<AtomicBool>) -> bool {
        ACTIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|s| Arc::ptr_eq(&s.stop, stop))
            .and_then(|s| s.wayland.as_ref())
            .is_some_and(|s| s.pending.is_some())
    }

    /// Why a capture ended early, for the log and the phone's notice.
    #[cfg(target_os = "linux")]
    type CaptureError = anyhow::Error;
    #[cfg(windows)]
    type CaptureError = &'static str;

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
    mod tests {
        use super::*;

        fn screen_request() -> MirrorStart {
            MirrorStart {
                max_size: 1280,
                fps: 30,
                bitrate: 4_000_000,
                audio: false,
                session: nectarlink_core::MIRROR_SCREEN,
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

        #[test]
        fn high_rate_deadline_keeps_small_delays_from_adding_up() {
            let due = Instant::now();
            let fast = Duration::from_micros(11_111);
            let normal = Duration::from_micros(16_666);
            let late = due + Duration::from_millis(1);
            assert_eq!(frame_deadline(late, due, fast), due + fast);
            assert_eq!(frame_deadline(late, due, normal), late + normal);
            assert_eq!(frame_deadline(due, late, fast), due + fast);
            let stalled = due + fast * 5;
            assert_eq!(frame_deadline(stalled, due, fast), stalled + fast);
        }

        #[test]
        fn pc_screen_quality_follows_the_phone_until_set() {
            let mut screen = screen_request();
            apply_screen_quality(&mut screen, 0, 0);
            assert_eq!((screen.max_size, screen.fps, screen.bitrate), (1280, 30, 4_000_000));
            apply_screen_quality(&mut screen, 0, 15);
            assert_eq!((screen.max_size, screen.fps, screen.bitrate), (1280, 15, 4_000_000));
            apply_screen_quality(&mut screen, 480, 0);
            assert_eq!((screen.max_size, screen.fps, screen.bitrate), (854, 15, 2_000_000));
            screen.window = Some("123:456:789".into());
            apply_screen_quality(&mut screen, 1080, 60);
            assert_eq!((screen.max_size, screen.fps, screen.bitrate), (1920, 60, 12_000_000));
            apply_screen_quality(&mut screen, 0, 90);
            assert_eq!((screen.max_size, screen.fps, screen.bitrate), (1920, 90, 16_000_000));
            apply_screen_quality(&mut screen, 1440, 90);
            assert_eq!((screen.max_size, screen.fps, screen.bitrate), (2560, 90, 20_000_000));
            apply_screen_quality(&mut screen, 0, 30);
            assert_eq!((screen.max_size, screen.fps, screen.bitrate), (2560, 30, 12_000_000));

            let mut player = MirrorStart { watch: Some("chrome".into()), ..screen_request() };
            apply_screen_quality(&mut player, 1080, 60);
            assert_eq!((player.max_size, player.fps, player.bitrate), (1280, 30, 4_000_000));

            let mut webcam = MirrorStart { camera: true, ..screen_request() };
            apply_screen_quality(&mut webcam, 1080, 60);
            assert_eq!((webcam.max_size, webcam.fps, webcam.bitrate), (1280, 30, 4_000_000));
        }

        #[test]
        fn the_pcs_sound_goes_with_a_player_or_when_the_phone_asks() {
            let screen = screen_request();
            assert!(!sends_sound(&screen), "the screen alone, as before");
            assert!(sends_sound(&MirrorStart { audio: true, ..screen.clone() }), "Sound on phone");
            assert!(sends_sound(&MirrorStart { watch: Some("chrome".into()), ..screen }), "Play on phone");
        }

        #[cfg(windows)]
        #[test]
        fn encoder_failures_advance_to_the_next_candidate() {
            ensure_mf_started().unwrap();
            let first = video_encoder_activations(MFVideoFormat_H264, None).unwrap().remove(0);
            let second = video_encoder_activations(MFVideoFormat_H264, None).unwrap().remove(0);
            let third = video_encoder_activations(MFVideoFormat_H264, None).unwrap().remove(0);
            let mut attempts = 0;
            let encoder = try_video_encoders(vec![first, second, third], "h264", Surface::Cpu, |transform| {
                attempts += 1;
                if attempts == 1 {
                    return Err(windows::core::Error::from(E_INVALIDARG));
                }
                ScreenEncoder::from_transform("h264", transform, 320, 240, 30, 2_000_000, None)
            })
            .unwrap();
            assert_eq!(attempts, 2);
            assert!(!encoder.info.name.is_empty(), "the candidate's name comes with it");
            let mut encoder = Some(encoder);
            let input = vec![128; 320 * 240 * 3 / 2];
            let stop = AtomicBool::new(false);
            let mut packets = 0;
            for i in 0..8 {
                packets +=
                    encoder.as_mut().unwrap().encode(&input, i * 333_333, 333_333, &stop).unwrap().len();
            }
            assert!(packets > 0);
            assert!(ScreenEncoder::next_encoder(&mut encoder, "h264", 320, 240, 30, 2_000_000));
            let mut keys = 0;
            for i in 0..8 {
                keys += encoder
                    .as_mut()
                    .unwrap()
                    .encode(&input, i * 333_333, 333_333, &stop)
                    .unwrap()
                    .iter()
                    .filter(|(keyframe, _)| *keyframe)
                    .count();
            }
            assert!(keys > 0, "a replacement encoder starts with a keyframe");
            assert!(!ScreenEncoder::next_encoder(&mut encoder, "h264", 320, 240, 30, 2_000_000));
            assert!(encoder.is_none());
        }

        /// Fake candidates sharing `log`, each noting when it's activated.
        #[cfg(windows)]
        fn fake_candidates(
            log: &Arc<Mutex<crate::platform::fake_encoder_mft::FakeLog>>,
            names: &[&'static str],
        ) -> Vec<Candidate> {
            use crate::platform::fake_encoder_mft::{FakeConfig, FakeEncoder};
            ensure_mf_started().unwrap();
            names
                .iter()
                .map(|&name| {
                    let log = Arc::clone(log);
                    Candidate {
                        source: CandidateSource::Fake(Box::new(move || {
                            log.lock().unwrap().calls.push(format!("activate:{name}"));
                            Ok(FakeEncoder::create_with_log(FakeConfig::default(), Arc::clone(&log)).0)
                        })),
                        info: CandidateInfo { name: name.into(), ..CandidateInfo::default() },
                    }
                })
                .collect()
        }

        /// Every encoder is shut down when it goes, and a failed one before
        /// the next is activated.
        #[cfg(windows)]
        #[test]
        fn encoders_are_shut_down_before_the_next_one_starts() {
            let log = Arc::default();
            let candidates = fake_candidates(&log, &["first", "second"]);
            let encoder = try_video_encoders(candidates, "h264", Surface::Cpu, |transform| {
                ScreenEncoder::from_transform("h264", transform, 320, 240, 30, 2_000_000, None)
            })
            .unwrap();
            assert_eq!(encoder.info.name, "first");
            let mut encoder = Some(encoder);
            assert!(ScreenEncoder::next_encoder(&mut encoder, "h264", 320, 240, 30, 2_000_000));
            assert_eq!(encoder.as_ref().unwrap().info.name, "second");
            drop(encoder);
            let lifetime: Vec<String> = log
                .lock()
                .unwrap()
                .calls
                .iter()
                .filter(|call| call.starts_with("activate") || *call == "shutdown")
                .cloned()
                .collect();
            assert_eq!(lifetime, ["activate:first", "shutdown", "activate:second", "shutdown"]);
        }

        /// An encoder as MFTEnum2 lists it, never activated.
        #[cfg(windows)]
        fn listed(name: &'static str, clsid: u128, adapter: Option<u64>) -> Candidate {
            Candidate {
                source: CandidateSource::Fake(Box::new(|| Err(E_FAIL.into()))),
                info: CandidateInfo {
                    clsid: windows::core::GUID::from_u128(clsid),
                    name: name.into(),
                    adapter,
                },
            }
        }

        /// What a crash in an encoder is matched against: its DLL's file name (#1282).
        #[cfg(windows)]
        #[test]
        fn the_encoder_dll_is_named_by_its_file() {
            let amd =
                r"C:\Windows\System32\DriverStore\FileRepository\u0398765.inf_amd64_1\B1\amdh264enc64.dll";
            assert_eq!(dll_file_name(amd).as_deref(), Some("amdh264enc64.dll"));
            assert_eq!(
                dll_file_name(r#""C:\Windows\System32\mfh264enc.dll""#).as_deref(),
                Some("mfh264enc.dll")
            );
            assert_eq!(dll_file_name("amdh264enc64.dll").as_deref(), Some("amdh264enc64.dll"));
            assert_eq!(dll_file_name(r"C:\Windows\"), None);
            assert_eq!(dll_file_name("  "), None);
        }

        #[cfg(windows)]
        fn names(candidates: &[Candidate]) -> Vec<&str> {
            candidates.iter().map(|candidate| candidate.info.name.as_str()).collect()
        }

        #[cfg(windows)]
        const INTEL: Adapter =
            Adapter { vendor: 0x8086, device: 0x9a49, subsys: 0x0a1f_1028, driver: [31, 0, 101, 5186] };

        /// Encoders that failed on this PC are left out, and one listed
        /// twice for the same GPU is tried once.
        #[cfg(windows)]
        #[test]
        fn encoders_that_failed_are_left_out_and_each_is_tried_once() {
            let mut memory = encoder_memory::Memory::load(None, 1);
            let failed =
                encoder_key(&listed("intel", 1, Some(7)).info, "h264", Surface::Gpu, |_| Some(INTEL))
                    .unwrap();
            memory.record_failure(
                &failed,
                "output_wait",
                ERROR_TIMEOUT.to_hresult().0,
                20_000,
                Instant::now(),
            );
            let candidates = || {
                vec![
                    listed("intel", 1, Some(7)),
                    listed("intel again", 1, Some(7)),
                    listed("intel on the other GPU", 1, Some(8)),
                    listed("nameless", 0, Some(7)),
                    listed("nameless too", 0, Some(7)),
                    listed("software", 2, None),
                ]
            };
            let now = Instant::now();
            let skip = |key: &EncoderKey| memory.skip(key, 20_000, now);
            // From memory, after the GPU path saw it fail.
            let usable = usable_candidates(candidates(), "h264", Surface::Cpu, |_| Some(INTEL), skip);
            assert_eq!(names(&usable), ["intel on the other GPU", "nameless", "nameless too", "software"]);
            // Another codec is another encoder.
            let usable = usable_candidates(candidates(), "h265", Surface::Gpu, |_| Some(INTEL), skip);
            assert_eq!(names(&usable)[..2], ["intel", "intel on the other GPU"]);
        }

        /// With every HEVC hardware encoder failed, screen sharing goes for
        /// H.264 in hardware rather than HEVC in software.
        #[cfg(windows)]
        #[test]
        fn hevc_that_fails_in_hardware_gives_way_to_h264() {
            let mut memory = encoder_memory::Memory::load(None, 1);
            for codec in ["h265", "h264"] {
                let key = encoder_key(&listed("amd", 3, Some(7)).info, codec, Surface::Gpu, |_| Some(INTEL))
                    .unwrap();
                memory.record_failure(
                    &key,
                    "process_output",
                    MF_E_TRANSFORM_STREAM_CHANGE.0,
                    20_000,
                    Instant::now(),
                );
            }
            let now = Instant::now();
            let skip = |key: &EncoderKey| memory.skip(key, 20_000, now);
            let candidates = || vec![listed("amd", 3, Some(7)), listed("software", 2, None)];
            assert!(usable_candidates(candidates(), "h265", Surface::Cpu, |_| Some(INTEL), skip).is_empty());
            assert!(usable_candidates(candidates(), "h265", Surface::Gpu, |_| Some(INTEL), skip).is_empty());
            let h264 = usable_candidates(candidates(), "h264", Surface::Cpu, |_| Some(INTEL), skip);
            assert_eq!(names(&h264), ["software"], "H.264 keeps its software encoder");

            let with_another_gpu =
                vec![listed("amd", 3, Some(7)), listed("nvidia", 4, Some(9)), listed("software", 2, None)];
            let usable = usable_candidates(with_another_gpu, "h265", Surface::Cpu, |_| Some(INTEL), skip);
            assert_eq!(names(&usable), ["nvidia"]);
        }

        /// Each GPU is known by its IDs and driver version, as Device Manager
        /// shows them (32.0.16.2124 is 32, 0, 16, 2124).
        #[cfg(windows)]
        #[test]
        fn gpus_are_known_by_their_ids_and_driver_version() {
            for adapter in video_adapters().unwrap_or_default() {
                let identity = adapter_identity(adapter.luid).expect("DXGI describes its own adapters");
                assert_ne!(identity.vendor, 0);
                assert_ne!(identity.driver, [0; 4]);
                assert!(identity.driver[0] >= 10, "{:?}", identity.driver);
                assert_eq!(adapter_identity(adapter.luid), Some(identity));
            }
            assert_eq!(adapter_identity(0x903_0001), None);
        }

        /// What a problem report needs to know of an encoder that worked or
        /// failed reaches the log, the GPU's driver version as numbers the
        /// log doesn't take for an address.
        #[cfg(windows)]
        #[test]
        fn encoder_logs_say_which_encoder_and_gpu() {
            use nectarlink_core::diag::{RingLayer, RingLog};
            use tracing_subscriber::prelude::*;

            use crate::platform::fake_encoder_mft::FakeConfig;
            let dir = tempfile::tempdir().unwrap();
            let ring = Arc::new(RingLog::open(dir.path(), 1 << 20).unwrap());
            let gpu = video_adapters().unwrap_or_default().first().map(|adapter| adapter.luid);
            let info = CandidateInfo {
                clsid: windows::core::GUID::from_u128(0x966f107c_8ea2_425d_b822_e4a71bef01d7),
                name: "Fake H.264 Encoder MFT".into(),
                adapter: gpu,
            };
            let subscriber = tracing_subscriber::registry().with(RingLayer::new(ring.clone()));
            tracing::subscriber::with_default(subscriber, || {
                let (mut working, _log) = fake_encoder(FakeConfig::default());
                working.info = info.clone();
                assert!(!feed(&mut working, 4).unwrap().is_empty());
                // Other tests reach these lines at the same time with no
                // subscriber, which tracing may remember as nobody listening.
                tracing::callsite::rebuild_interest_cache();
                working.log_ready();
                let (mut silent, _log) =
                    fake_encoder(FakeConfig { depth: u32::MAX, ..FakeConfig::default() });
                silent.info = info.clone();
                let error = feed(&mut silent, 60).unwrap_err();
                tracing::callsite::rebuild_interest_cache();
                silent.log_failure(&error);
            });
            let out = std::fs::read_to_string(&ring.files()[0]).unwrap();
            let ready = out.lines().find(|line| line.contains("video encoder ready")).expect(&out);
            let failed = out.lines().find(|line| line.contains("video encoder failed")).expect(&out);
            for line in [ready, failed] {
                assert!(line.contains("nectarlink_desktop::pc_mirror"), "{line}");
                assert!(!line.contains("<hidden>"), "{line}");
                assert!(line.contains("backend=\"Fake H.264 Encoder MFT\""), "{line}");
                assert!(line.contains("code=966F107C-8EA2-425D-B822-E4A71BEF01D7"), "{line}");
                assert!(line.contains("codec=h264 "), "{line}");
                assert!(line.contains("format=cpu kind=async"), "{line}");
                assert!(!line.contains("subsys="), "it names the PC's model: {line}");
                assert!(line.contains("empty_outputs=0"), "{line}");
                if let Some(identity) = gpu.and_then(adapter_identity) {
                    let [a, b, c, d] = identity.driver;
                    let numbers = format!(
                        "vendor={} gpu_device={} drv_a={a} drv_b={b} drv_c={c} drv_d={d}",
                        identity.vendor, identity.device
                    );
                    assert!(line.contains(&numbers), "{line}");
                }
            }
            assert!(failed.contains("state=output_wait"), "{failed}");
            assert!(failed.contains("started=false"), "{failed}");
            assert!(ready.contains(" ms="), "{ready}");
        }

        /// A hardware encoder that never answers is skipped for the rest of
        /// the run, a stop isn't held against it, and one that works is
        /// forgotten.
        #[cfg(windows)]
        #[test]
        fn encoders_that_fail_to_start_are_remembered() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            // An adapter no PC has: remembered for this run only.
            let info = CandidateInfo {
                clsid: windows::core::GUID::from_u128(0x0005_c1e9_0300),
                name: "never answers".into(),
                adapter: Some(0x903_0001),
            };
            let key = encoder_key(&info, "h264", Surface::Cpu, adapter_identity).unwrap();
            let skipped =
                || encoder_memory::with(|memory| memory.skip(&key, encoder_memory::today(), Instant::now()));

            let (mut cancelled, _log) = fake_encoder(FakeConfig { depth: u32::MAX, ..FakeConfig::default() });
            cancelled.info = info.clone();
            let nv12 = vec![128u8; 320 * 240 * 3 / 2];
            let error = cancelled.encode(&nv12, 0, 333_333, &AtomicBool::new(true)).unwrap_err();
            cancelled.note_failure(&error);
            assert_eq!(skipped(), None, "stopping isn't a failure");

            let (mut silent, _log) = fake_encoder(FakeConfig { depth: u32::MAX, ..FakeConfig::default() });
            silent.info = info.clone();
            let error = feed(&mut silent, 60).unwrap_err();
            silent.note_failure(&error);
            assert_eq!(skipped(), Some(Skip::FailedThisRun));

            let (mut working, _log) = fake_encoder(FakeConfig::default());
            working.info = info;
            assert!(!feed(&mut working, 4).unwrap().is_empty());
            assert_eq!(skipped(), None);
        }

        #[cfg(windows)]
        fn fake_encoder(
            config: crate::platform::fake_encoder_mft::FakeConfig,
        ) -> (ScreenEncoder, Arc<Mutex<crate::platform::fake_encoder_mft::FakeLog>>) {
            ensure_mf_started().unwrap();
            let (transform, log) = crate::platform::fake_encoder_mft::FakeEncoder::create(config);
            let encoder =
                ScreenEncoder::from_transform("h264", transform, 320, 240, 30, 2_000_000, None).unwrap();
            (encoder, log)
        }

        /// Feeds `frames` grey frames 33 ms apart, as the capture loop does,
        /// and returns what came out.
        #[cfg(windows)]
        fn feed(encoder: &mut ScreenEncoder, frames: i64) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
            let nv12 = vec![128u8; 320 * 240 * 3 / 2];
            let stop = AtomicBool::new(false);
            let mut packets = Vec::new();
            for i in 0..frames {
                let tick = Instant::now();
                packets.extend(encoder.encode(&nv12, i * 333_333, 333_333, &stop)?);
                if let Some(rest) = Duration::from_millis(33).checked_sub(tick.elapsed()) {
                    std::thread::sleep(rest);
                }
            }
            Ok(packets)
        }

        /// Feeds frames 33 ms apart for `time`, then collects what's still to
        /// come.
        #[cfg(windows)]
        fn feed_for(
            encoder: &mut ScreenEncoder,
            time: Duration,
        ) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
            let nv12 = vec![128u8; 320 * 240 * 3 / 2];
            let stop = AtomicBool::new(false);
            let mut packets = Vec::new();
            let started = Instant::now();
            let mut tick = 0i64;
            while started.elapsed() < time {
                let at = Instant::now();
                packets.extend(encoder.encode(&nv12, tick * 333_333, 333_333, &stop)?);
                if let Some(rest) = Duration::from_millis(33).checked_sub(at.elapsed()) {
                    std::thread::sleep(rest);
                }
                tick += 1;
            }
            let until = Instant::now() + Duration::from_millis(300);
            while Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
                packets.extend(encoder.collect(&stop)?);
            }
            Ok(packets)
        }

        /// Feeds frames 33 ms apart until `inputs` have gone in (on a busy
        /// machine the encoder may ask too late for some ticks), then
        /// collects what's still to come.
        #[cfg(windows)]
        fn feed_until(
            encoder: &mut ScreenEncoder,
            inputs: u32,
        ) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
            let nv12 = vec![128u8; 320 * 240 * 3 / 2];
            let stop = AtomicBool::new(false);
            let mut packets = Vec::new();
            let mut tick = 0i64;
            while encoder.pump.counts().inputs < inputs {
                assert!(
                    tick < i64::from(inputs) * 3 + 30,
                    "only {} of {inputs} frames went in",
                    encoder.pump.counts().inputs
                );
                let started = Instant::now();
                packets.extend(encoder.encode(&nv12, tick * 333_333, 333_333, &stop)?);
                if let Some(rest) = Duration::from_millis(33).checked_sub(started.elapsed()) {
                    std::thread::sleep(rest);
                }
                tick += 1;
            }
            let until = Instant::now() + Duration::from_millis(300);
            while Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
                packets.extend(encoder.collect(&stop)?);
            }
            Ok(packets)
        }

        /// #903/#116: an encoder that wants a few frames before its first
        /// output (this timed out after 2 s when each frame waited for its
        /// output). It gets them, and answers in a few frames.
        #[cfg(windows)]
        #[test]
        fn a_buffering_async_encoder_gets_frames_until_it_answers() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            let (mut encoder, log) = fake_encoder(FakeConfig { depth: 3, ..FakeConfig::default() });
            let started = Instant::now();
            let packets = feed(&mut encoder, 10).unwrap();
            // Ten frames take about 330 ms; one 2 s wait would take longer
            // than this, while a slow runner still fits.
            assert!(started.elapsed() < Duration::from_secs(2), "no timeout on the way");
            assert!(packets.len() >= 6, "{} packets", packets.len());
            assert!(packets[0].0 && has_h264_idr(&packets[0].1), "it starts with a keyframe");
            assert!(packets[1..].iter().all(|(key, _)| !key));
            assert!(encoder.pump.started());
            let log = log.lock().unwrap();
            assert!(log.violations.is_empty(), "{:?}", log.violations);
            assert!(log.inputs >= 8, "{} frames went in", log.inputs);
        }

        /// #903/#116: an encoder that answers its first output with a stream
        /// change (this got E_UNEXPECTED when ProcessOutput was called again
        /// at once). The frame comes with the next output event, with the
        /// new sequence header in front of it.
        #[cfg(windows)]
        #[test]
        fn a_stream_change_on_an_async_encoder_waits_for_the_next_output_event() {
            use crate::platform::fake_encoder_mft::{FakeConfig, SEQUENCE_HEADER};
            let (mut encoder, log) =
                fake_encoder(FakeConfig { stream_change: true, ..FakeConfig::default() });
            let packets = feed(&mut encoder, 4).unwrap();
            assert!(!packets.is_empty());
            let (key, first) = &packets[0];
            assert!(*key);
            assert!(first.starts_with(SEQUENCE_HEADER), "the new sequence header leads the keyframe");
            assert!(has_h264_idr(first));
            let log = log.lock().unwrap();
            assert!(log.violations.is_empty(), "{:?}", log.violations);
            assert_eq!(log.stream_changes, 1);
            assert_eq!(encoder.pump.counts().stream_changes, 1);
        }

        /// Both, with the encoder filling samples the client allocates.
        #[cfg(windows)]
        #[test]
        fn a_buffering_encoder_with_a_stream_change_fills_our_samples() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            let (mut encoder, log) = fake_encoder(FakeConfig {
                depth: 4,
                stream_change: true,
                provides_samples: false,
                ..FakeConfig::default()
            });
            let packets = feed(&mut encoder, 12).unwrap();
            assert!(packets.len() >= 6, "{} packets", packets.len());
            assert!(packets[0].0 && has_h264_sps(&packets[0].1));
            assert!(log.lock().unwrap().violations.is_empty());
        }

        #[cfg(windows)]
        #[test]
        fn live_streaming_settings_go_in_before_the_media_types() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            let (_encoder, log) = fake_encoder(FakeConfig::default());
            let calls = log.lock().unwrap().calls.clone();
            let at = |name: &str| calls.iter().position(|c| c == name).unwrap_or(usize::MAX);
            let types = at("SetOutputType");
            assert!(types < at("SetInputType"), "{calls:?}");
            for setting in ["low_latency", "b_frames", "rate_control", "bitrate", "gop"] {
                assert!(at(&format!("codecapi:{setting}")) < types, "{setting} before the types: {calls:?}");
            }
        }

        /// An encoder that can allocate its output samples is left to, and
        /// one that can't gets buffers with the alignment it asks for.
        #[cfg(windows)]
        #[test]
        fn output_samples_follow_what_the_encoder_says() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            let (mut encoder, log) = fake_encoder(FakeConfig {
                provides_samples: false,
                can_provide: true,
                ..FakeConfig::default()
            });
            assert!(!feed_until(&mut encoder, 3).unwrap().is_empty());
            {
                let log = log.lock().unwrap();
                assert!(log.violations.is_empty(), "{:?}", log.violations);
                assert_eq!(log.client_samples, 0, "it can provide them, so none are passed");
            }

            let (mut encoder, log) =
                fake_encoder(FakeConfig { provides_samples: false, alignment: 64, ..FakeConfig::default() });
            assert!(!feed_until(&mut encoder, 3).unwrap().is_empty());
            let log = log.lock().unwrap();
            assert!(log.violations.is_empty(), "{:?}", log.violations);
            assert!(log.client_samples > 0);
        }

        /// CPU frames go in as 2D buffers, every row where its pitch says.
        #[cfg(windows)]
        #[test]
        fn cpu_frames_go_in_as_2d_buffers() {
            ensure_mf_started().unwrap();
            let (w, h) = (320usize, 240usize);
            let nv12: Vec<u8> = (0..w * h * 3 / 2).map(|i| (i % 251) as u8).collect();
            // SAFETY: Media Foundation buffer calls on the sample just made; reads stay within its rows.
            unsafe {
                let sample = make_nv12_sample(&nv12, w as u32, h as u32, 0, 333_333).unwrap();
                let buf = sample.GetBufferByIndex(0).unwrap();
                let two_d: IMF2DBuffer = buf.cast().expect("a 2D buffer");
                let mut scanline0 = std::ptr::null_mut();
                let mut pitch = 0i32;
                two_d.Lock2D(&mut scanline0, &mut pitch).unwrap();
                let pitch = pitch as usize;
                assert!(pitch >= w);
                for row in 0..h + h / 2 {
                    let got = std::slice::from_raw_parts(scanline0.add(row * pitch), w);
                    assert_eq!(got, &nv12[row * w..(row + 1) * w], "row {row}");
                }
                two_d.Unlock2D().unwrap();
                assert!(buf.GetCurrentLength().unwrap() as usize >= w * h * 3 / 2);
            }
        }

        /// One that takes frames and never answers is given up on in under a
        /// second, not 2 s a frame.
        #[cfg(windows)]
        #[test]
        fn an_async_encoder_that_never_answers_times_out_once() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            let (mut encoder, log) = fake_encoder(FakeConfig { depth: u32::MAX, ..FakeConfig::default() });
            let started = Instant::now();
            let error = feed(&mut encoder, 60).unwrap_err();
            assert_eq!(error.code(), ERROR_TIMEOUT.to_hresult());
            assert_eq!(encoder.failure, Some(Stage::OutputWait));
            let took = started.elapsed();
            assert!(took >= crate::platform::encoder_pump::START_TIME, "{took:?}");
            // Room for a loaded test machine.
            assert!(took < crate::platform::encoder_pump::START_TIME * 3, "{took:?}");
            assert!(!encoder.pump.started());
            assert!(log.lock().unwrap().violations.is_empty());
        }

        #[cfg(windows)]
        #[test]
        fn async_encoding_honors_cancellation() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            let (mut encoder, _log) = fake_encoder(FakeConfig::default());
            let nv12 = vec![128u8; 320 * 240 * 3 / 2];
            let stop = AtomicBool::new(true);
            let error = encoder.encode(&nv12, 0, 333_333, &stop).unwrap_err();
            assert_eq!(error.code(), MF_E_OPERATION_CANCELLED);
        }

        /// An encoder that holds every texture there is, so no frame can go
        /// in: given up on, not waited for forever.
        #[cfg(windows)]
        #[test]
        fn an_encoder_holding_every_frame_is_given_up_on() {
            use crate::platform::{encoder_pump::RUNNING_STALL, fake_encoder_mft::FakeConfig};
            let (mut encoder, _log) = fake_encoder(FakeConfig::default());
            assert!(!feed(&mut encoder, 3).unwrap().is_empty());
            let stop = AtomicBool::new(false);
            let since = Instant::now();
            let mut result = Ok(Vec::new());
            // Each tick finds the pool full.
            while result.is_ok() && since.elapsed() < RUNNING_STALL * 2 {
                result = encoder.collect(&stop);
                std::thread::sleep(Duration::from_millis(33));
            }
            let error = result.expect_err("an encoder that never lets go is rebuilt");
            assert_eq!(error.code(), ERROR_TIMEOUT.to_hresult());
            assert_eq!(encoder.failure, Some(Stage::FramesHeld));
            assert!(since.elapsed() >= RUNNING_STALL, "{:?}", since.elapsed());
        }

        /// An encoder that skips frames on a still screen gives empty
        /// outputs: it's working, not stuck.
        #[cfg(windows)]
        #[test]
        fn empty_outputs_count_as_the_encoder_working() {
            use crate::platform::{
                encoder_pump::{START_GIVE_UP, START_INPUTS, START_TIME},
                fake_encoder_mft::FakeConfig,
            };
            // Empty for longer than an encoder has to start, by the clock
            // however slow the machine, and well short of when one giving
            // only empty outputs is given up on.
            let empty_for = START_TIME + Duration::from_millis(300);
            assert!(empty_for * 2 < START_GIVE_UP);
            let (mut encoder, log) = fake_encoder(FakeConfig { empty_for, ..FakeConfig::default() });
            let packets = feed_for(&mut encoder, empty_for + Duration::from_millis(500))
                .expect("empty outputs are progress");
            assert!(!packets.is_empty());
            assert!(packets[0].0, "the first real output is the keyframe");
            let log = log.lock().unwrap();
            assert!(log.empty_outputs >= START_INPUTS, "{} empty outputs", log.empty_outputs);
            assert!(log.violations.is_empty());
        }

        /// An encoder that skips every frame of a still screen: asked for a
        /// keyframe, which it sends, instead of being rebuilt.
        #[cfg(windows)]
        #[test]
        fn a_still_screen_gets_a_keyframe_asked_for_instead_of_a_rebuild() {
            use crate::platform::{
                encoder_pump::{QUIET_KEYFRAME_WAIT, RUNNING_QUIET},
                fake_encoder_mft::FakeConfig,
            };
            let still_after = Duration::from_millis(500);
            let (mut encoder, log) =
                fake_encoder(FakeConfig { still_after: Some(still_after), ..FakeConfig::default() });
            let time = still_after + RUNNING_QUIET + QUIET_KEYFRAME_WAIT + Duration::from_secs(1);
            let packets = feed_for(&mut encoder, time).expect("a still screen isn't a stuck encoder");
            assert_eq!(encoder.failure, None);
            let keyframes = packets.iter().filter(|(keyframe, _)| *keyframe).count();
            assert!(keyframes >= 2, "{keyframes} keyframes in {} packets", packets.len());
            let log = log.lock().unwrap();
            let asked = log.calls.iter().filter(|call| *call == "codecapi:keyframe").count();
            assert!(asked >= 1, "asked {asked} times");
            assert!(log.violations.is_empty(), "{:?}", log.violations);
        }

        /// The same, but the keyframe asked for never comes: given up on.
        #[cfg(windows)]
        #[test]
        fn a_still_screen_with_no_keyframe_when_asked_is_given_up_on() {
            use crate::platform::{
                encoder_pump::{QUIET_KEYFRAME_WAIT, RUNNING_EMPTY, RUNNING_QUIET},
                fake_encoder_mft::FakeConfig,
            };
            let still_after = Duration::from_millis(500);
            let (mut encoder, log) = fake_encoder(FakeConfig {
                still_after: Some(still_after),
                ignore_keyframe_requests: true,
                ..FakeConfig::default()
            });
            let started = Instant::now();
            let error = feed(&mut encoder, 1000).expect_err("given up on");
            let elapsed = started.elapsed();
            let asked = log.lock().unwrap().calls.iter().filter(|call| *call == "codecapi:keyframe").count();
            let state = format!("after {elapsed:?}, asked {asked}, {:?}", encoder.pump.counts());
            assert_eq!(error.code(), ERROR_TIMEOUT.to_hresult(), "{state}");
            assert_eq!(encoder.failure, Some(Stage::OutputWait), "{state}");
            // From its last real output, which came a frame or so before the
            // screen went still.
            assert!(elapsed >= RUNNING_QUIET + QUIET_KEYFRAME_WAIT, "{state}");
            assert!(elapsed < RUNNING_EMPTY, "the wait after the request, not the longest one: {state}");
            let log = log.lock().unwrap();
            assert_eq!(log.calls.iter().filter(|call| *call == "codecapi:keyframe").count(), 1);
            assert!(log.violations.is_empty(), "{:?}", log.violations);
        }

        /// An encoder that takes requests for a keyframe and never sends one:
        /// asked again and again, then given up on so the next one is tried,
        /// and not remembered as one that fails to start.
        #[cfg(windows)]
        #[test]
        fn a_keyframe_that_never_comes_is_given_up_on() {
            use crate::platform::{encoder_pump::KEYFRAME_WAIT, fake_encoder_mft::FakeConfig};
            let (mut encoder, log) = fake_encoder(FakeConfig {
                stream_change: true,
                drop_idr_on_change: true,
                ignore_keyframe_requests: true,
                ..FakeConfig::default()
            });
            encoder.info = CandidateInfo {
                clsid: windows::core::GUID::from_u128(0x0005_c1e9_0303),
                name: "no keyframes".into(),
                adapter: Some(0x903_0003),
            };
            let started = Instant::now();
            let error = feed(&mut encoder, 300).expect_err("given up on");
            assert_eq!(encoder.failure, Some(Stage::KeyframeWait));
            assert!(started.elapsed() >= KEYFRAME_WAIT, "{:?}", started.elapsed());
            let asked = log.lock().unwrap().calls.iter().filter(|call| *call == "codecapi:keyframe").count();
            // About six asks in KEYFRAME_WAIT at KEYFRAME_ASK_AGAIN apart; fewer when a
            // busy machine delivers the 33 ms frames late, so only "more than once"
            // is certain.
            assert!(asked >= 3, "asked {asked} times");
            encoder.note_failure(&error);
            let key = encoder.memory_key().unwrap();
            let skipped =
                encoder_memory::with(|memory| memory.skip(&key, encoder_memory::today(), Instant::now()));
            assert_eq!(skipped, None, "it started: not a failure to start");
        }

        /// A change of the stream's parameters mid-stream: frames before the
        /// next keyframe would need parameters the phone doesn't have, so they
        /// wait for it.
        #[cfg(windows)]
        #[test]
        fn frames_after_a_change_of_parameters_wait_for_the_next_keyframe() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            let (mut encoder, log) = fake_encoder(FakeConfig {
                stream_change: true,
                stream_change_at: 4,
                keyframe_after: 2,
                ..FakeConfig::default()
            });
            let packets = feed_until(&mut encoder, 12).unwrap();
            let changed_at = log.lock().unwrap().changed_at.expect("the stream changed");
            let frame = |bytes: &[u8]| u64::from(*bytes.last().unwrap());
            assert!(
                packets.iter().any(|(key, bytes)| !key && frame(bytes) < changed_at),
                "frames went out before"
            );
            let after: Vec<_> = packets.iter().filter(|(_, bytes)| frame(bytes) >= changed_at).collect();
            assert!(!after.is_empty());
            assert!(after[0].0, "the first frame after the change is a keyframe");
            assert!(has_h264_sps(&after[0].1), "with the new parameters");
            assert!(log.lock().unwrap().violations.is_empty());
        }

        /// Intel's encoders ask for several frames at once. Refusing one of
        /// them costs that request only.
        #[cfg(windows)]
        #[test]
        fn a_refused_frame_costs_one_request_not_all() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            let (mut encoder, log) =
                fake_encoder(FakeConfig { need_burst: 3, refuse_first: 1, ..FakeConfig::default() });
            // All three requests are in before the first frame.
            let deadline = Instant::now() + Duration::from_secs(1);
            while encoder.pump.counts().need_inputs < 3 && Instant::now() < deadline {
                encoder.poll_events(Duration::from_millis(5)).unwrap();
            }
            assert_eq!(encoder.pump.counts().need_inputs, 3);
            let packets = feed_until(&mut encoder, 9).expect("the other requests still stand");
            assert_eq!(packets.len(), 9);
            let log = log.lock().unwrap();
            assert_eq!(log.refused, 1);
            assert_eq!(log.inputs, 9);
            assert!(log.violations.is_empty(), "{:?}", log.violations);
        }

        /// An encoder that keeps asking for frames and refuses every one:
        /// given up on, though each request is new.
        #[cfg(windows)]
        #[test]
        fn an_encoder_refusing_every_frame_it_asks_for_is_given_up_on() {
            use crate::platform::{encoder_pump::START_TIME, fake_encoder_mft::FakeConfig};
            let (mut encoder, log) = fake_encoder(FakeConfig {
                refuse_first: u32::MAX,
                ask_after_refusal: true,
                ..FakeConfig::default()
            });
            let started = Instant::now();
            let error = feed(&mut encoder, 300).expect_err("a stream with no frames in it");
            assert_eq!(error.code(), ERROR_TIMEOUT.to_hresult());
            assert_eq!(encoder.failure, Some(Stage::InputRefused));
            assert!(started.elapsed() >= START_TIME, "{:?}", started.elapsed());
            let log = log.lock().unwrap();
            assert!(log.refused >= 8, "refused {}", log.refused);
            assert_eq!(log.inputs, 0);
            assert!(log.violations.is_empty(), "{:?}", log.violations);
        }

        /// Several requests at the start each get a frame.
        #[cfg(windows)]
        #[test]
        fn a_burst_of_requests_at_the_start_is_used() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            let (mut encoder, log) =
                fake_encoder(FakeConfig { need_burst: 3, depth: 3, ..FakeConfig::default() });
            let packets = feed_until(&mut encoder, 8).unwrap();
            assert_eq!(packets.len(), 6, "3 frames in before the first output");
            assert!(encoder.pump.counts().need_inputs >= 3 + 7);
            assert!(log.lock().unwrap().violations.is_empty());
        }

        /// An output announced after its frame's tick is collected on a later
        /// tick, or by a tick with no frame.
        #[cfg(windows)]
        #[test]
        fn outputs_announced_late_are_collected_later() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            // Later than a tick waits for its frame's output (25 ms at 30 fps).
            let (mut encoder, log) =
                fake_encoder(FakeConfig { output_delay: Duration::from_millis(45), ..FakeConfig::default() });
            let packets = feed_until(&mut encoder, 10).unwrap();
            assert_eq!(packets.len(), 10);
            assert!(log.lock().unwrap().violations.is_empty());
        }

        /// An encoder going away first finishes the frames its own thread
        /// still works on, is shut down only then, and is released here,
        /// not on a work queue thread (#1449).
        #[cfg(windows)]
        #[test]
        fn an_encoder_finishes_its_work_before_it_is_shut_down() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            // Each frame is still being worked on after its tick, which waits
            // 25 ms for its output at 30 fps.
            let (mut encoder, log) =
                fake_encoder(FakeConfig { output_delay: Duration::from_millis(45), ..FakeConfig::default() });
            let nv12 = vec![128u8; 320 * 240 * 3 / 2];
            let stop = AtomicBool::new(false);
            let mut tick = 0i64;
            while encoder.pump.counts().inputs < 3 {
                assert!(tick < 40, "only {} frames went in", encoder.pump.counts().inputs);
                encoder.encode(&nv12, tick * 333_333, 333_333, &stop).unwrap();
                tick += 1;
            }
            drop(encoder);
            let log = log.lock().unwrap();
            assert!(log.violations.is_empty(), "{:?}", log.violations);
            let at = |name: &str| log.calls.iter().position(|c| c == name).unwrap_or(usize::MAX);
            assert!(at("end_of_stream") < at("drain"), "{:?}", log.calls);
            assert!(at("drain") < at("drain_complete"), "{:?}", log.calls);
            assert!(at("drain_complete") < at("shutdown"), "{:?}", log.calls);
            assert!(at("shutdown") < at("released"), "{:?}", log.calls);
            assert_eq!(log.released_on, Some(std::thread::current().id()));
        }

        /// An error the encoder reports as an event stops it, at that step.
        #[cfg(windows)]
        #[test]
        fn an_error_event_stops_the_encoder() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            let (mut encoder, _log) =
                fake_encoder(FakeConfig { error_after: Some(2), ..FakeConfig::default() });
            let error = feed(&mut encoder, 10).unwrap_err();
            assert_eq!(error.code(), windows::Win32::Foundation::E_FAIL);
            assert_eq!(encoder.failure, Some(Stage::Event));
        }

        /// An encoder whose stream change loses the keyframe it had: a new
        /// one is asked for, and only real keyframes are sent as keyframes,
        /// so the stream starts with one.
        #[cfg(windows)]
        #[test]
        fn a_keyframe_lost_to_a_stream_change_is_asked_for_again() {
            use crate::platform::fake_encoder_mft::FakeConfig;
            let (mut encoder, log) = fake_encoder(FakeConfig {
                stream_change: true,
                drop_idr_on_change: true,
                ..FakeConfig::default()
            });
            let packets = feed(&mut encoder, 8).unwrap();
            assert!(!packets.is_empty());
            assert!(packets[0].0, "the stream starts with a keyframe");
            for (keyframe, bytes) in &packets {
                assert_eq!(*keyframe, has_h264_idr(bytes), "labelled by what it is");
            }
            assert!(has_h264_sps(&packets[0].1), "with its parameter sets");
            let log = log.lock().unwrap();
            let change = log.calls.iter().position(|call| call == "stream_change").unwrap();
            assert!(log.calls[change..].iter().any(|call| call == "codecapi:keyframe"), "{:?}", log.calls);
            assert!(log.violations.is_empty());
        }

        /// HEVC comes from hardware or not at all: H.264 in hardware, then in
        /// software, is what follows it.
        #[cfg(windows)]
        #[test]
        fn hevc_is_never_encoded_in_software() {
            let memory = encoder_memory::Memory::load(None, 1);
            let now = Instant::now();
            let skip = |key: &EncoderKey| memory.skip(key, 20_000, now);
            let candidates = || vec![listed("amd", 3, Some(7)), listed("software", 2, None)];
            let hevc = usable_candidates(candidates(), "h265", Surface::Cpu, |_| Some(INTEL), skip);
            assert_eq!(names(&hevc), ["amd"]);
            let h264 = usable_candidates(candidates(), "h264", Surface::Cpu, |_| Some(INTEL), skip);
            assert_eq!(names(&h264), ["amd", "software"]);

            // Nor after a hardware one failed.
            let log = Arc::default();
            let mut fakes = fake_candidates(&log, &["hardware", "software"]);
            fakes[0].info = CandidateInfo {
                clsid: windows::core::GUID::from_u128(0x0005_c1e9_0301),
                name: "hardware".into(),
                adapter: Some(0x903_0002),
            };
            fakes[1].info.clsid = windows::core::GUID::from_u128(0x0005_c1e9_0302);
            let encoder = try_video_encoders(fakes, "h265", Surface::Cpu, |transform| {
                ScreenEncoder::from_transform("h265", transform, 320, 240, 30, 2_000_000, None)
            })
            .unwrap();
            let mut encoder = Some(encoder);
            assert!(!ScreenEncoder::next_encoder(&mut encoder, "h265", 320, 240, 30, 2_000_000));
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn wayland_capture_reads_the_stream_through_the_portal_connection() {
            let source = ScreenSource { id: 11, node_id: 57, serial: Some(4_294_967_296), size: None };
            let legacy = pipewire_target(source, false);
            assert_eq!(legacy, "path=57");
            let target = pipewire_target(source, true);
            assert_eq!(target, "target-object=4294967296");
            assert!(check_pipewire_target(1, false).is_ok());
            assert!(check_pipewire_target(2, false).is_err());
            assert!(check_pipewire_target(2, true).is_ok());
            let args = pipeline_args(&legacy, 1280, 720, WaylandCaptureMode::PipeWire, |_| false);
            assert_eq!(args[1], "pipewiresrc");
            assert!(args.contains(&"fd=3".to_owned()), "the portal's PipeWire connection, as fd 3");
            assert!(args.contains(&"path=57".to_owned()));
            assert!(!args.contains(&PIPEWIRE_EXACT_TARGET.to_owned()));
            assert!(!args.contains(&"on-disconnect=error".to_owned()));
            assert!(args.contains(&"video/x-raw,format=BGRx,width=1280,height=720".to_owned()));
            assert_eq!(args.last().map(String::as_str), Some("fd=1"));
            assert!(!args.iter().any(|a| a.starts_with("gl")));
            assert!(args.windows(3).any(|args| args == ["video/x-raw", "!", "videoconvert"]));

            // Through OpenGL: GPU buffers downloaded as RGBA, then the same tail.
            let gl = pipeline_args(&target, 1280, 720, WaylandCaptureMode::OpenGl, |_| true);
            assert!(gl.contains(&target));
            assert!(gl.contains(&PIPEWIRE_EXACT_TARGET.to_owned()));
            assert!(gl.contains(&"on-disconnect=error".to_owned()));
            let at = |name: &str| gl.iter().position(|a| a == name).unwrap_or(usize::MAX);
            assert!(gl.windows(5).any(|args| {
                args == [
                    "glcolorscale",
                    "!",
                    "video/x-raw(memory:GLMemory),format=RGBA,width=1280,height=720",
                    "!",
                    "gldownload",
                ]
            }));
            assert!(at("glupload") < at("glcolorconvert") && at("glcolorconvert") < at("gldownload"));
            assert!(at("gldownload") < at("videoconvert"));
            assert!(!gl.iter().any(|arg| arg == "video/x-raw"));
            assert!(gl.contains(&"video/x-raw,format=BGRx,width=1280,height=720".to_owned()));

            let retry_gl = pipeline_args(&target, 1280, 720, WaylandCaptureMode::LastOpenGl, |_| true);
            assert!(retry_gl.iter().any(|arg| arg == "glupload"));
            assert!(!retry_gl.iter().any(|arg| arg == "glcolorscale"));
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn wayland_selects_only_current_approved_ids() {
            let a = ScreenSource { id: 11, node_id: 85, serial: None, size: Some((2560, 1440)) };
            let b = ScreenSource { id: 12, node_id: 92, serial: Some(1024), size: Some((1440, 2560)) };
            let missing_size = ScreenSource { id: 13, node_id: 93, serial: None, size: None };
            assert!(wayland_displays(&[missing_size, a, b]).is_empty());
            assert_eq!(wayland_displays(&[a, missing_size]).len(), 1);
            let displays = wayland_displays(&[a, missing_size, b]);
            assert_eq!(displays.iter().map(|d| d.id).collect::<Vec<_>>(), [a.id, b.id]);
            assert_eq!((displays[1].width, displays[1].height), (1440, 2560));

            let request = |display| MirrorStart { display, ..screen_request() };
            let mut selection = WaylandSelection::default();
            selection.replace_with(request(Some(b.id))).unwrap();
            assert_eq!(selection.pending.take().unwrap().display, None, "default before consent");
            selection.displays = Some(Vec::new());
            assert!(selection.replace_with(request(Some(b.id))).is_err(), "an empty grant is still a grant");
            selection.displays = Some(displays);
            assert!(selection.replace_with(request(Some(b.node_id))).is_err(), "not a public ID");
            assert!(selection.replace_with(request(Some(missing_size.id))).is_err(), "not in the list");
            assert!(selection.pending.is_none(), "keep the current picture");
            selection.replace_with(request(Some(a.id))).unwrap();
            assert!(selection.replace_with(request(Some(b.node_id))).is_err());
            assert_eq!(selection.pending.as_ref().unwrap().display, Some(a.id));
            selection.replace_with(request(Some(b.id))).unwrap();
            assert_eq!(selection.finish_capture(false).and_then(|r| r.display), Some(b.id));
            assert!(!selection.closing);
            selection.replace_with(request(None)).unwrap();
            assert!(selection.finish_capture(true).is_none(), "don't reuse a failed portal");
            assert!(selection.closing && selection.displays.is_none(), "don't offer IDs from a closed grant");
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn only_the_current_viewer_lists_the_wayland_grant() {
            let viewer = DeviceId([1; 32]);
            let other = DeviceId([2; 32]);
            let mut active = ActiveSession {
                peer: viewer,
                stop: Arc::default(),
                force_keyframe: Arc::default(),
                watching: false,
                window: None,
                camera: false,
                video_ready: false,
                input_portal: None,
                wayland: Some(WaylandSelection::default()),
            };
            assert!(active.displays_for(&viewer).is_empty(), "not granted");
            let source = ScreenSource { id: 11, node_id: 85, serial: None, size: Some((2560, 1440)) };
            active.wayland.as_mut().unwrap().displays = Some(wayland_displays(&[source]));
            assert_eq!(active.displays_for(&viewer).len(), 1);
            assert!(active.displays_for(&other).is_empty());
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn wayland_capture_can_return_to_pipewire_without_looping() {
            use WaylandCaptureMode::{LastOpenGl, OpenGl, PipeWire, RetryPipeWire};

            assert_eq!(PipeWire.fallback(), Some(OpenGl));
            assert_eq!(OpenGl.fallback(), Some(RetryPipeWire));
            assert!(!RetryPipeWire.uses_gl());
            assert_eq!(RetryPipeWire.fallback(), Some(LastOpenGl));
            assert!(LastOpenGl.uses_gl());
            assert_eq!(LastOpenGl.fallback(), None);
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn the_drawn_pointer_shows_while_it_moves() {
            let mut pointer = DrawnPointer::default();
            let start = Instant::now();
            let screen = (1280, 800);
            let dst = (640, 400);
            // Parked since before sharing: not drawn, nor without a pointer.
            assert_eq!(pointer.place(Some(((100, 100), screen)), dst, start), None);
            assert_eq!(pointer.place(None, dst, start), None);
            // Moved: drawn where it is, scaled to the picture.
            assert_eq!(pointer.place(Some(((640, 400), screen)), dst, start), Some((320, 200)));
            let later = start + Duration::from_secs(2);
            assert_eq!(pointer.place(Some(((640, 400), screen)), dst, later), Some((320, 200)));
            // Still for as long as Gamescope waits: hidden, until it moves again.
            let still = start + DrawnPointer::HIDE_AFTER;
            assert_eq!(pointer.place(Some(((640, 400), screen)), dst, still), None);
            assert_eq!(pointer.place(Some(((1279, 799), screen)), dst, still), Some((639, 399)));
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn wayland_black_frame_probe_ignores_alpha_and_small_cursor() {
            let mut frame = [0u8; 320 * 240 * 4];
            for pixel in frame.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
            frame[..4].fill(255);
            assert!(wayland_frame_is_nearly_black(&frame));

            frame[320 * 4 * 100..320 * 4 * 120].fill(20);
            assert!(!wayland_frame_is_nearly_black(&frame));
        }

        #[test]
        fn computes_target_dimensions_and_nv12() {
            assert_eq!(target_dimensions(1080, 1920, 1280), (720, 1280));
            assert_eq!(target_dimensions(2160, 3840, 1920), (1072, 1920));
            assert_eq!(target_dimensions(3840, 2160, 2560), (2560, 1440));
            assert_eq!(target_dimensions(2160, 3840, u32::MAX), (1440, 2560));
            assert_eq!(target_dimensions(1280, 720, 2560), (1280, 720));
            let (w, h) = target_dimensions(1920, 1080, 1280);
            assert_eq!(w % 16, 0);
            assert_eq!(h % 16, 0);
            let bgra = vec![128u8; (w as usize) * (h as usize) * 4];
            let mut nv12 = Vec::new();
            bgra_to_nv12(&bgra, w as usize, h as usize, &mut nv12);
            assert_eq!(nv12.len(), (w as usize) * (h as usize) * 3 / 2);
        }

        #[test]
        fn recognizes_hevc_random_access_frames_and_parameter_sets() {
            let headers = [
                0, 0, 0, 1, 0x40, 1, // VPS
                0, 0, 1, 0x42, 1, // SPS
                0, 0, 0, 1, 0x44, 1, // PPS
            ];
            let idr = [0, 0, 1, 0x26, 1]; // IDR_W_RADL, type 19
            assert!(has_h265_parameters(&headers));
            assert!(!has_h265_irap(&headers));
            assert!(has_h265_irap(&idr));
            assert!(has_h265_irap(&[0, 0, 1, 0x2e, 1]), "reserved IRAP, type 23");
            assert!(!has_h265_irap(&[0, 0, 1, 0x30, 1]), "type 24 isn't one");
            assert!(!has_h265_parameters(&idr));
        }

        #[test]
        fn hevc_encoder_round_trips_when_available() {
            let (w, h) = target_dimensions(1280, 720, 1280);
            let mut enc = match ScreenEncoder::new_for_codec("h265", w, h, 30, 2_000_000) {
                Ok(encoder) => encoder,
                Err(error) => {
                    eprintln!("HEVC encoder unavailable: {error}");
                    return;
                }
            };
            let mut dec = match crate::platform::h264::Decoder::new_for_codec("h265") {
                Ok(decoder) => decoder,
                Err(error) => {
                    eprintln!("HEVC decoder unavailable: {error}");
                    return;
                }
            };
            let nv12 = vec![128u8; (w as usize) * (h as usize) * 3 / 2];
            let mut produced_packets = 0usize;
            let mut decoded_picture = false;
            let stop = AtomicBool::new(false);
            for i in 0..8 {
                for (keyframe, data) in enc
                    .encode(&nv12, i * 333_333, 333_333, &stop)
                    .unwrap_or_else(|error| panic!("encode HEVC frame {i}: {error}"))
                {
                    produced_packets += 1;
                    if keyframe {
                        assert!(has_h265_irap(&data), "keyframes must contain an HEVC IRAP NAL");
                        assert!(has_h265_parameters(&data), "keyframes must carry VPS, SPS and PPS");
                    }
                    decoded_picture |=
                        !dec.decode(&data, i as u64 * 33_333).expect("decode packet").is_empty();
                }
            }
            assert!(produced_packets > 0, "encoder must emit H.265 access units");
            assert!(decoded_picture, "decoder must reconstruct an H.265 picture");
        }

        #[cfg(any(windows, target_os = "linux"))]
        #[test]
        fn encodes_nv12_frames_and_decodes_back() {
            let (w, h) = target_dimensions(1920, 1080, 1280);
            assert_eq!(w % 16, 0);
            assert_eq!(h % 16, 0);

            let mut enc = new_pc_encoder("h264", w, h, 30, 4_000_000).expect("ScreenEncoder");
            let mut dec = crate::platform::h264::Decoder::new_for_codec("h264").expect("H264 Decoder");

            let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
            for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                px[0] = (i % 255) as u8;
                px[1] = ((i / 7) % 255) as u8;
                px[2] = ((i / 13) % 255) as u8;
                px[3] = 255;
            }
            let mut nv12 = Vec::new();
            bgra_to_nv12(&bgra, w as usize, h as usize, &mut nv12);

            let mut decoded_any = false;
            let mut produced_packets = 0usize;
            let stop = AtomicBool::new(false);
            for i in 0..8 {
                let packets = enc.encode(&nv12, i * 333_333, 333_333, &stop).expect("encode frame");
                for (_keyframe, data) in packets {
                    produced_packets += 1;
                    let pics = dec.decode(&data, (i as u64) * 33_333).expect("decode packet");
                    if let Some(pic) = pics.first() {
                        assert_eq!(pic.width, w);
                        assert_eq!(pic.height, h);
                        decoded_any = true;
                    }
                }
            }
            assert!(produced_packets > 0, "encoder must emit H.264 access units");
            assert!(decoded_any, "decoder must reconstruct at least one frame from ScreenEncoder");
        }

        #[cfg(windows)]
        #[test]
        fn display_thumbnail_rejects_missing_or_moved_monitors() {
            platform::browser::use_physical_pixels();
            let missing = platform::displays::Display {
                monitor: Default::default(),
                rect: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
                primary: false,
            };
            assert!(display_thumbnail(missing).is_empty());
            for display in platform::displays::list() {
                let mut moved = display;
                moved.rect.left += 1;
                assert!(display_thumbnail(moved).is_empty());
            }
        }

        #[cfg(windows)]
        #[test]
        #[ignore = "needs an interactive Windows desktop"]
        fn display_thumbnails_capture_connected_monitors() {
            platform::browser::use_physical_pixels();
            let displays = platform::displays::list();
            assert!(!displays.is_empty());
            for display in displays {
                let bytes = display_thumbnail(display);
                let bitmap = platform::image::decode(&bytes).expect("a PNG from the connected monitor");
                assert!((1..=144).contains(&bitmap.width));
                assert!((1..=96).contains(&bitmap.height));
                assert!(
                    bitmap.width == bitmap.height
                        || (bitmap.width < bitmap.height) == (display.width() < display.height())
                );
                eprintln!(
                    "{} × {} → {} × {}",
                    display.width(),
                    display.height(),
                    bitmap.width,
                    bitmap.height
                );
            }
        }

        /// With a Chromium browser showing a video on a page whose title has
        /// `NECTARLINK_TEST_TAB` in it, in view: captures just the video, as
        /// Play on phone does.
        #[cfg(windows)]
        #[test]
        #[ignore = "needs a browser tab titled NECTARLINK_TEST_TAB"]
        fn captures_a_browsers_video() {
            use crate::platform::browser::{Automation, window_for};
            let wanted = std::env::var("NECTARLINK_TEST_TAB").expect("NECTARLINK_TEST_TAB");
            // SAFETY: COM for this test's thread.
            let _ = unsafe {
                windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_MULTITHREADED,
                )
            };
            crate::platform::browser::use_physical_pixels();
            let window = window_for("Chrome", &wanted).expect("the test tab's window");
            let rect = Automation::new().unwrap().video_rect(&window).expect("the video");
            let (sw, sh) = ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
            let (w, h) = target_dimensions(sw, sh, 1280);
            let mut bgra = Vec::new();
            assert_eq!(capture_screen(Some(rect), w, h, &mut bgra), Some((sw, sh)));
            let distinct: std::collections::HashSet<&[u8; 4]> = bgra.as_chunks::<4>().0.iter().collect();
            eprintln!("{rect:?} as {w}x{h}: {} colors", distinct.len());
            assert!(distinct.len() > 50, "a moving test pattern, not a blank");
        }

        #[cfg(any(windows, target_os = "linux"))]
        #[test]
        fn keyframes_come_on_request_without_rebuilding_the_encoder() {
            let (w, h) = target_dimensions(1280, 720, 1280);
            #[cfg(windows)]
            let mut enc = new_pc_encoder("h264", w, h, 30, 2_000_000).expect("ScreenEncoder");
            #[cfg(target_os = "linux")]
            let mut enc =
                ScreenEncoder::OpenH264(OpenH264Encoder::new(w, h, 30, 2_000_000).expect("OpenH264"));
            let mut nv12 = Vec::new();
            bgra_to_nv12(&vec![128u8; (w as usize) * (h as usize) * 4], w as usize, h as usize, &mut nv12);
            let stop = AtomicBool::new(false);

            let mut next = 0i64;
            let mut encode_next = |enc: &mut ScreenEncoder| {
                next += 1;
                enc.encode(&nv12, next * 333_333, 333_333, &stop).expect("encode frame")
            };
            let keyframes = |packets: Vec<(bool, Vec<u8>)>| {
                packets.iter().filter(|(keyframe, data)| *keyframe && has_h264_idr(data)).count()
            };
            // The first frame out is a keyframe. A hardware encoder may send it
            // a frame or two later.
            let first = (0..10).map(|_| encode_next(&mut enc)).find(|packets| !packets.is_empty());
            assert_eq!(first.map(keyframes), Some(1), "the stream starts with a keyframe");
            // The next few (well inside the 2 s GOP) are not.
            let unprompted: usize = (0..5).map(|_| keyframes(encode_next(&mut enc))).sum();
            assert_eq!(unprompted, 0, "no keyframes mid-GOP unprompted");
            assert!(enc.request_keyframe(), "the H.264 encoder takes keyframe requests");
            let requested: usize = (0..4).map(|_| keyframes(encode_next(&mut enc))).sum();
            assert_eq!(requested, 1, "a requested keyframe arrives promptly");
            assert!(enc.set_bitrate(1_000_000), "the bitrate changes in place");
        }

        /// A D3D11 device on the first hardware adapter, its LUID, and a BGRA
        /// texture of `size` filled with one colour. None without a GPU.
        #[cfg(windows)]
        fn gpu_source(size: (u32, u32)) -> Option<(ID3D11Device, u64, ID3D11Texture2D)> {
            use windows::Win32::Graphics::{
                Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
                Direct3D11::{
                    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA,
                    D3D11_USAGE_DEFAULT, D3D11CreateDevice, ID3D11Multithread,
                },
                Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
            };

            let adapter = video_adapters().ok()?.into_iter().next()?;
            let mut device = None;
            // SAFETY: creates a hardware D3D11 device on the first non-software adapter.
            unsafe {
                D3D11CreateDevice(
                    &adapter.adapter,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    Default::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    None,
                )
                .ok()?;
            }
            let device: ID3D11Device = device?;
            if let Ok(mt) = device.cast::<ID3D11Multithread>() {
                // SAFETY: valid D3D11 multithread interface.
                unsafe {
                    let _ = mt.SetMultithreadProtected(true);
                }
            }
            let (w, h) = size;
            let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
            for px in bgra.as_chunks_mut::<4>().0.iter_mut() {
                *px = [200, 100, 50, 255];
            }
            let mut src_tex: Option<ID3D11Texture2D> = None;
            // SAFETY: creates a BGRA8 texture initialized from `bgra`.
            unsafe {
                device
                    .CreateTexture2D(
                        &D3D11_TEXTURE2D_DESC {
                            Width: w,
                            Height: h,
                            MipLevels: 1,
                            ArraySize: 1,
                            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                            Usage: D3D11_USAGE_DEFAULT,
                            // As the capture textures are: NVIDIA's video processor
                            // takes nothing else.
                            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                            CPUAccessFlags: 0,
                            MiscFlags: 0,
                        },
                        Some(&D3D11_SUBRESOURCE_DATA {
                            pSysMem: bgra.as_ptr().cast(),
                            SysMemPitch: w * 4,
                            SysMemSlicePitch: bgra.len() as u32,
                        }),
                        Some(&mut src_tex),
                    )
                    .ok()?;
            }
            Some((device, adapter.luid, src_tex?))
        }

        #[cfg(windows)]
        #[test]
        fn gpu_bgra_to_nv12_and_surface_encoder_round_trip_when_available() {
            let (src_w, src_h) = (640u32, 360u32);
            let Some((device, luid, src_tex)) = gpu_source((src_w, src_h)) else {
                eprintln!("No hardware D3D11 device available");
                return;
            };
            let (dst_w, dst_h) = target_dimensions(src_w, src_h, 1280);
            let Ok(mut converter) = GpuFrameConverter::nv12(&device, (src_w, src_h), (dst_w, dst_h)) else {
                eprintln!("ID3D11VideoProcessor BGRA->NV12 unavailable");
                return;
            };
            let mut enc = match ScreenEncoder::new_gpu("h264", dst_w, dst_h, 30, 2_000_000, &device, luid) {
                Ok(enc) => enc,
                Err(error) => {
                    eprintln!("D3D11-aware H.264 encoder unavailable: {error}");
                    return;
                }
            };
            let stop = AtomicBool::new(false);
            let mut packets = Vec::new();
            for i in 0..8 {
                let frame = converter.convert_pooled(&src_tex, None).unwrap();
                packets.extend(
                    encode_gpu_frame(&mut enc, frame, i * 333_333, 333_333, &stop)
                        .expect("encode GPU surface"),
                );
            }
            assert!(!packets.is_empty(), "D3D11-aware encoder must emit H.264 access units");
            assert!(packets[0].0 && has_h264_sps(&packets[0].1), "it starts with a keyframe and its SPS");
            // A frame's release is reported on a Media Foundation thread, so
            // one may still be busy at its turn when frames come this fast.
            let pooled = converter.pooled_frames();
            let min = crate::platform::screen_capture::MIN_POOLED_FRAMES;
            assert!(
                (min..=min + 2).contains(&pooled),
                "{pooled} textures for an encoder that answers each frame"
            );
        }

        /// An encoder that keeps reading frames while it takes the next ones:
        /// a frame never goes into a texture it holds, the pool grows to 8,
        /// and then frames are skipped rather than drawn over held ones.
        #[cfg(windows)]
        #[test]
        fn gpu_frames_held_by_the_encoder_are_not_drawn_over() {
            use crate::platform::fake_encoder_mft::{FakeConfig, FakeEncoder};
            use crate::platform::screen_capture::MAX_POOLED_FRAMES;

            let (w, h) = (320u32, 240u32);
            let Some((device, _, src_tex)) = gpu_source((w, h)) else {
                eprintln!("No hardware D3D11 device available");
                return;
            };
            let Ok(mut converter) = GpuFrameConverter::nv12(&device, (w, h), (w, h)) else {
                eprintln!("ID3D11VideoProcessor BGRA->NV12 unavailable");
                return;
            };
            ensure_mf_started().unwrap();
            let stop = AtomicBool::new(false);

            // Holds the last 3: the pool grows past them and stays there.
            let (transform, log) = FakeEncoder::create(FakeConfig { hold: 3, ..FakeConfig::default() });
            let mut enc =
                ScreenEncoder::from_transform("h264", transform, w, h, 30, 2_000_000, None).unwrap();
            let mut held: std::collections::VecDeque<usize> = Default::default();
            for i in 0..20 {
                let frame = converter.convert_pooled(&src_tex, None).unwrap().expect("a free texture");
                let raw = frame.texture().as_raw() as usize;
                assert!(!held.contains(&raw), "frame {i} went into a texture the encoder holds");
                assert!(
                    !encode_gpu_frame(&mut enc, Some(frame), i * 333_333, 333_333, &stop).unwrap().is_empty()
                );
                held.push_back(raw);
                if held.len() > 3 {
                    held.pop_front();
                }
            }
            assert_eq!(log.lock().unwrap().held, 3);
            let grown = converter.pooled_frames();
            assert!((4..=5).contains(&grown), "{grown} textures for 3 held");
            assert!(grown >= crate::platform::screen_capture::MIN_POOLED_FRAMES);
            drop(enc);

            // Holds more than there may be: frames are skipped, none drawn over.
            let (transform, _log) =
                FakeEncoder::create(FakeConfig { hold: MAX_POOLED_FRAMES + 4, ..FakeConfig::default() });
            let mut enc =
                ScreenEncoder::from_transform("h264", transform, w, h, 30, 2_000_000, None).unwrap();
            let mut skipped = 0;
            for i in 0..12 {
                let frame = converter.convert_pooled(&src_tex, None).unwrap();
                skipped += usize::from(frame.is_none());
                encode_gpu_frame(&mut enc, frame, i * 333_333, 333_333, &stop).unwrap();
            }
            assert_eq!(converter.pooled_frames(), MAX_POOLED_FRAMES);
            assert_eq!(skipped, 12 - MAX_POOLED_FRAMES);
            // Once the encoder lets go, they're free again (the release is
            // reported on a Media Foundation thread).
            drop(enc);
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut freed = converter.convert_pooled(&src_tex, None).unwrap();
            while freed.is_none() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
                freed = converter.convert_pooled(&src_tex, None).unwrap();
            }
            assert!(freed.is_some());
        }

        /// An encoder that lets go of a frame's sample and buffer but keeps
        /// reading its texture, which the pool can't see: frames still take
        /// turns between a few textures, so the next one doesn't go into a
        /// texture it reads. (One that keeps the buffer keeps the sample's
        /// release back, so the pool sees that.)
        #[cfg(windows)]
        #[test]
        fn frames_take_turns_for_an_encoder_that_lets_go_early() {
            use crate::platform::fake_encoder_mft::{FakeConfig, FakeEncoder};

            let (w, h) = (320u32, 240u32);
            let Some((device, _, src_tex)) = gpu_source((w, h)) else {
                eprintln!("No hardware D3D11 device available");
                return;
            };
            let Ok(mut converter) = GpuFrameConverter::nv12(&device, (w, h), (w, h)) else {
                eprintln!("ID3D11VideoProcessor BGRA->NV12 unavailable");
                return;
            };
            ensure_mf_started().unwrap();
            let stop = AtomicBool::new(false);
            let (transform, log) =
                FakeEncoder::create(FakeConfig { keep_textures: 3, ..FakeConfig::default() });
            let mut enc =
                ScreenEncoder::from_transform("h264", transform, w, h, 30, 2_000_000, None).unwrap();
            for i in 0..12 {
                let tick = Instant::now();
                let frame = converter.convert_pooled(&src_tex, None).unwrap().expect("a free texture");
                encode_gpu_frame(&mut enc, Some(frame), i * 333_333, 333_333, &stop).unwrap();
                // A frame's time: its sample's release has been reported by the next.
                if let Some(rest) = Duration::from_millis(33).checked_sub(tick.elapsed()) {
                    std::thread::sleep(rest);
                }
            }
            let textures = log.lock().unwrap().input_textures.clone();
            assert!(textures.len() >= 8, "{} frames went in", textures.len());
            for window in textures.windows(4) {
                let mut distinct = window.to_vec();
                distinct.sort_unstable();
                distinct.dedup();
                assert_eq!(distinct.len(), 4, "a frame went into a texture read 3 frames ago: {textures:x?}");
            }
        }

        /// The encoder letting go of a tracked sample frees its texture.
        #[cfg(windows)]
        #[test]
        fn a_tracked_sample_frees_its_frame_when_released() {
            ensure_mf_started().unwrap();
            let busy = Arc::new(AtomicBool::new(true));
            // SAFETY: plain Media Foundation sample calls.
            unsafe {
                let tracked = MFCreateTrackedSample().unwrap();
                let sample: IMFSample = tracked.cast().unwrap();
                sample.AddBuffer(&MFCreateMemoryBuffer(16).unwrap()).unwrap();
                let released: IMFAsyncCallback = FrameReleased { busy: Arc::clone(&busy) }.into();
                tracked.SetAllocator(&released, None).unwrap();
                let held_by_encoder = sample.clone();
                drop(sample);
                drop(tracked);
                std::thread::sleep(Duration::from_millis(20));
                assert!(busy.load(Ordering::Acquire), "still held");
                drop(held_by_encoder);
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            while busy.load(Ordering::Acquire) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(!busy.load(Ordering::Acquire), "free once nothing holds it");
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn camera_capture_gate_serializes_restarts_and_skips_superseded_workers() {
            let gate = Arc::new(Mutex::new(()));
            let active = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let max_active = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let first_entered = Arc::new(std::sync::Barrier::new(2));
            let release_first = Arc::new(std::sync::Barrier::new(2));
            let waiters_ready = Arc::new(std::sync::Barrier::new(3));

            let stop1 = Arc::new(AtomicBool::new(false));
            let g1 = Arc::clone(&gate);
            let a1 = Arc::clone(&active);
            let m1 = Arc::clone(&max_active);
            let fe = Arc::clone(&first_entered);
            let rf = Arc::clone(&release_first);
            let s1 = Arc::clone(&stop1);
            let first = std::thread::spawn(move || {
                run_serialized_capture(&g1, &s1, || {
                    let cur = a1.fetch_add(1, Ordering::SeqCst) + 1;
                    m1.fetch_max(cur, Ordering::SeqCst);
                    fe.wait();
                    rf.wait();
                    a1.fetch_sub(1, Ordering::SeqCst);
                    Ok(())
                })
                .unwrap()
            });

            // Wait until the first worker owns the gate, then start a waiter whose
            // stop flips while blocked on the gate and a live replacement worker.
            first_entered.wait();
            let stop_superseded = Arc::new(AtomicBool::new(false));
            let g_sup = Arc::clone(&gate);
            let s_sup = Arc::clone(&stop_superseded);
            let wr_sup = Arc::clone(&waiters_ready);
            let superseded_ran = Arc::new(AtomicBool::new(false));
            let sr = Arc::clone(&superseded_ran);
            let superseded = std::thread::spawn(move || {
                wr_sup.wait();
                run_serialized_capture(&g_sup, &s_sup, || {
                    sr.store(true, Ordering::SeqCst);
                    Ok(())
                })
                .unwrap()
            });

            let stop2 = Arc::new(AtomicBool::new(false));
            let g2 = Arc::clone(&gate);
            let a2 = Arc::clone(&active);
            let m2 = Arc::clone(&max_active);
            let wr2 = Arc::clone(&waiters_ready);
            let s2 = Arc::clone(&stop2);
            let second = std::thread::spawn(move || {
                wr2.wait();
                run_serialized_capture(&g2, &s2, || {
                    let cur = a2.fetch_add(1, Ordering::SeqCst) + 1;
                    m2.fetch_max(cur, Ordering::SeqCst);
                    a2.fetch_sub(1, Ordering::SeqCst);
                    Ok(())
                })
                .unwrap()
            });

            waiters_ready.wait();
            std::thread::sleep(Duration::from_millis(20));
            stop_superseded.store(true, Ordering::Release);
            release_first.wait();

            assert_eq!(first.join().unwrap(), Some(()));
            assert_eq!(superseded.join().unwrap(), None);
            assert_eq!(second.join().unwrap(), Some(()));
            assert!(!superseded_ran.load(Ordering::SeqCst));
            assert_eq!(max_active.load(Ordering::SeqCst), 1);
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    #![allow(dead_code)]

    use nectarlink_core::{DeviceId, MirrorInput, MirrorStart, NodeEvent};

    pub fn active_peer() -> Option<DeviceId> {
        None
    }

    pub fn is_active() -> bool {
        false
    }

    pub fn is_camera_active() -> bool {
        false
    }

    pub fn is_watching() -> bool {
        false
    }

    pub fn stop_watching() {}

    pub fn start(_peer: DeviceId, _options: MirrorStart) -> Result<(), String> {
        Ok(())
    }

    pub fn stop_for(_peer: &DeviceId) {}

    pub fn stop_screen_for(_peer: &DeviceId) {}

    pub fn stop_camera_for(_peer: &DeviceId) {}

    pub fn stop_all() {}

    pub fn request_keyframe(_peer: &DeviceId) {}

    pub fn handle_input(_peer: &DeviceId, _session: u32, _input: MirrorInput) {}

    pub fn on_event(_event: &NodeEvent) {}
}

pub use imp::*;
