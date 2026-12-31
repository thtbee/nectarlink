// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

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
pub(super) fn mapping() -> Option<Arc<SharedFrameMapping>> {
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

/// Whether the phone's camera has been asked for, or is about to be.
fn starting() -> bool {
    #[cfg(windows)]
    if auto_start::about_to_start() {
        return true;
    }
    state(|s| matches!(s.phase, Phase::Asking { source: Source::Camera, .. }))
}

/// Updates the shared-memory header and (when Settings is visible) the QML
/// preview `VideoView` with the idle placeholder frame when no stream is active.
pub(super) fn refresh_idle_frame() {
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
    let starting = starting();
    if let Some(mapping) = idle_mapping() {
        mapping.set_starting(starting);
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
        render_idle_bgrx(&mut bgrx, w, h, &name, starting);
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

pub(super) fn current_webcam_start() -> WebcamStart {
    let (w_u16, h_u16) = dimensions(resolution());
    let (w, h) = (u32::from(w_u16), u32::from(h_u16));
    let bitrate = match h {
        2160 => 20_000_000,
        1080 => 8_000_000,
        _ => 4_000_000,
    };
    WebcamStart { width: w, height: h, fps: 30, bitrate, camera: camera().to_owned() }
}

pub(super) fn current_phone_screen_start() -> MirrorStart {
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
        monitor: None,
        continue_open: false,
        run: None,
    }
}

#[cfg(not(test))]
pub(super) fn reconfigure_active_stream() {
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
pub(super) fn publish_bgrx_frame(label: &str, width: u32, height: u32, time_us: u64, bgrx: &[u8]) {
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
