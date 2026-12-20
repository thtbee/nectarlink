// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[derive(Clone)]
pub(super) enum LatestFrame {
    Cpu {
        width: u32,
        height: u32,
        bgrx: Arc<Vec<u8>>,
    },
    #[cfg(windows)]
    Gpu(crate::platform::gpu_video::GpuScreenshotTarget),
}

impl LatestFrame {
    pub(super) fn dimensions(&self) -> (u32, u32) {
        match self {
            LatestFrame::Cpu { width, height, .. } => (*width, *height),
            #[cfg(windows)]
            LatestFrame::Gpu(target) => (target.width, target.height),
        }
    }
}

pub(super) type FrameMap = HashMap<Window, LatestFrame>;

/// Latest displayed frame per window, for instant screenshots.
static FRAMES: Mutex<Option<FrameMap>> = Mutex::new(None);
/// Active MP4 recorders per window.
pub(super) static RECORDERS: Mutex<Option<HashMap<Window, MirrorRecorder>>> = Mutex::new(None);
/// Fast atomic count of active recorders to skip locking RECORDERS on the 60fps packet/audio hot path.
pub(super) static ACTIVE_RECORDERS: AtomicUsize = AtomicUsize::new(0);
/// Latest video stream dimensions per window.
pub(super) static LAST_CONFIG: Mutex<Option<HashMap<Window, (u32, u32)>>> = Mutex::new(None);
/// Latest audio stream format `(rate, channels)` per device.
pub(super) static LAST_AUDIO_CONFIG: Mutex<Option<HashMap<DeviceId, (u32, u8)>>> = Mutex::new(None);
/// Latest Annex-B SPS/PPS bytes per window so mid-stream recordings have parameter sets immediately.
pub(super) static LAST_SPS_PPS: Mutex<Option<HashMap<Window, Vec<u8>>>> = Mutex::new(None);
/// Each window's video codec (H.264 unless its config says H.265), for recordings (#393).
pub(super) static LAST_CODEC: Mutex<Option<HashMap<Window, VideoCodec>>> = Mutex::new(None);

pub(super) fn codec_of(window: &Window) -> VideoCodec {
    LAST_CODEC
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(window).copied())
        .unwrap_or_default()
}

pub(super) fn save_latest_frame(window: Window, width: u32, height: u32, bgrx: Vec<u8>) {
    FRAMES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(window, LatestFrame::Cpu { width, height, bgrx: Arc::new(bgrx) });
}

#[cfg(windows)]
pub(super) fn save_latest_gpu_frame(window: Window, target: crate::platform::gpu_video::GpuScreenshotTarget) {
    FRAMES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(window, LatestFrame::Gpu(target));
}

pub(super) fn clear_window_buffers(window: &Window) {
    if let Some(frames) = FRAMES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        frames.remove(window);
    }
    if let Some(cfg) = LAST_CONFIG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        cfg.remove(window);
    }
    if let Some(sps) = LAST_SPS_PPS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        sps.remove(window);
    }
    if let Some(codecs) = LAST_CODEC.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        codecs.remove(window);
    }
}

pub(super) fn latest_bitmap(window: &Window) -> Option<Bitmap> {
    let frame =
        FRAMES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(window).cloned())?;
    match frame {
        LatestFrame::Cpu { width, height, bgrx } => {
            if width == 0 || height == 0 {
                return None;
            }
            let mut bgra = (*bgrx).clone();
            for px in bgra.as_chunks_mut::<4>().0 {
                px[3] = 0xFF;
            }
            Some(Bitmap { width, height, bgra })
        }
        #[cfg(windows)]
        LatestFrame::Gpu(target) => {
            if target.width == 0 || target.height == 0 {
                return None;
            }
            match target.read_bgra() {
                Ok(bgra) => Some(Bitmap { width: target.width, height: target.height, bgra }),
                Err(error) => {
                    tracing::debug!(%error, "GPU screenshot readback failed");
                    None
                }
            }
        }
    }
}

/// Copies the current mirror frame for `window` to the PC clipboard as PNG.
pub fn screenshot_clipboard(window: Window) {
    let Some(bitmap) = latest_bitmap(&window) else {
        set_notice(window, tr!("Mirror", "Wait for the screen to appear first"));
        show_message(tr!("Mirror", "Wait for the screen to appear first."));
        return;
    };
    let copied = encode_png(&bitmap)
        .map_err(|e| e.to_string())
        .and_then(|png| crate::platform::clipboard::write_image("image/png", &png));
    match copied {
        Ok(()) => {
            set_notice(window, tr!("Mirror", "Screenshot copied to clipboard"));
            show_message(tr!("Mirror", "Screenshot copied to clipboard."));
        }
        Err(e) => {
            tracing::warn!(error = %e, "can't copy mirror screenshot");
            set_notice(window, tr!("Mirror", "Couldn't copy screenshot"));
            show_message(tr!("Mirror", "The screenshot couldn't be copied to the clipboard."));
        }
    }
}

/// Saves the current mirror frame for `window` to `Downloads\Nectarlink` as a PNG file.
pub fn screenshot_file(window: Window) {
    let Some(bitmap) = latest_bitmap(&window) else {
        set_notice(window, tr!("Mirror", "Wait for the screen to appear first"));
        show_message(tr!("Mirror", "Wait for the screen to appear first."));
        return;
    };
    let png = match encode_png(&bitmap) {
        Ok(png) => png,
        Err(e) => {
            tracing::warn!(error = %e, "can't encode mirror screenshot");
            set_notice(window, tr!("Mirror", "Couldn't save screenshot"));
            show_message(tr!("Mirror", "The screenshot couldn't be saved."));
            return;
        }
    };
    let base_name = local_timestamp_filename("Screenshot", "png");
    // Not a received file: it stays where its messages say.
    let dir = core_host::default_downloads_dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        let subdir = if cfg!(windows) { "Downloads\\Nectarlink" } else { "Downloads/Nectarlink" };
        tracing::warn!(error = %e, path = %subdir, "can't create the folder");
        set_notice(window, tr!("Mirror", "Couldn't save screenshot"));
        show_message(tr!("Mirror", "The screenshot couldn't be saved."));
        return;
    }
    let path = crate::photos::free_path(&dir, &base_name);
    if let Err(e) = std::fs::write(&path, &png) {
        tracing::warn!(error = %e, "can't write mirror screenshot");
        set_notice(window, tr!("Mirror", "Couldn't save screenshot"));
        show_message(tr!("Mirror", "The screenshot couldn't be saved."));
        return;
    }
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or(&base_name).to_owned();
    if let Some(node) = core_host::node() {
        node.record_timeline(
            nectarlink_core::TimelineKind::Photo,
            window.device,
            true,
            file_name.clone(),
            tr!("Mirror", "Mirror screenshot"),
            path.to_string_lossy().into_owned(),
            png.len() as u64,
            0,
            None,
        );
    }
    let device_name =
        core_host::host().hub.read(|s| s.name_of(&window.device)).unwrap_or_else(|| tr!("App", "your phone"));
    let toast_body = if cfg!(windows) {
        tr!("Mirror", "Screenshot from %1, saved in Downloads\\Nectarlink", device_name)
    } else {
        tr!("Mirror", "Screenshot from %1, saved in Downloads/Nectarlink", device_name)
    };
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: path.to_string_lossy().into_owned(),
        title: file_name.clone(),
        body: toast_body,
        attribution: "NectarLink".into(),
        icon: None,
        image: Some(path),
        actions: vec![
            (ACTION_OPEN.into(), tr!("Mirror", "Open")),
            (ACTION_SHOW.into(), tr!("Mirror", "Show in folder")),
        ],
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    });
    set_notice(window, tr!("Mirror", "Saved %1", file_name));
    let saved_msg = if cfg!(windows) {
        tr!("Mirror", "Saved %1 to Downloads\\Nectarlink.", file_name)
    } else {
        tr!("Mirror", "Saved %1 to Downloads/Nectarlink.", file_name)
    };
    show_message(saved_msg);
}

/// Whether `window` is currently recording to an MP4 file.
pub fn is_recording(window: &Window) -> bool {
    ACTIVE_RECORDERS.load(Ordering::Relaxed) > 0
        && RECORDERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|m| m.contains_key(window))
}

/// Unix epoch milliseconds when the active recording for `window` started (`0` if not recording).
pub fn recording_started_ms(window: &Window) -> i64 {
    if ACTIVE_RECORDERS.load(Ordering::Relaxed) == 0 {
        return 0;
    }
    RECORDERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(window))
        .map_or(0, MirrorRecorder::started_epoch_ms)
}

/// Starts or stops MP4 recording for `window`.
pub fn toggle_recording(window: Window) {
    if is_recording(&window) {
        stop_recording(window);
        return;
    }
    if !matches!(phase(&window), Some(Phase::Showing)) {
        set_notice(window, tr!("Mirror", "Wait for the screen to appear first"));
        show_message(tr!("Mirror", "Wait for the screen to appear first."));
        return;
    }
    let base_name = local_timestamp_filename("Mirror", "mp4");
    // Not a received file: it stays where its messages say.
    let dir = core_host::default_downloads_dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        let subdir = if cfg!(windows) { "Downloads\\Nectarlink" } else { "Downloads/Nectarlink" };
        tracing::warn!(error = %e, path = %subdir, "can't create the folder");
        set_notice(window, tr!("Mirror", "Couldn't start recording"));
        show_message(tr!("Mirror", "Couldn't start recording."));
        return;
    }
    let path = crate::photos::free_path(&dir, &base_name);
    let (width, height) = LAST_CONFIG
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&window).copied())
        .or_else(|| {
            FRAMES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .and_then(|m| m.get(&window).map(LatestFrame::dimensions))
        })
        .unwrap_or((0, 0));

    let audio_cfg = if window.session == MIRROR_SCREEN && has_sound(&window.device) {
        LAST_AUDIO_CONFIG
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|m| m.get(&window.device).copied())
            .or(Some((48_000, 2)))
    } else {
        None
    };

    let codec = codec_of(&window);
    if !can_record(codec) {
        tracing::info!(?codec, "this stream's codec can't be recorded here");
        set_notice(window, tr!("Mirror", "Couldn't start recording"));
        show_message(tr!("Mirror", "Couldn't start recording."));
        return;
    }
    let fps = with_frame_rate(OPTIONS, on_relay(&window.device)).fps;
    let mut recorder = MirrorRecorder::new(path, width, height, fps, audio_cfg);
    recorder.set_codec(codec);
    if let Some(sps_pps) =
        LAST_SPS_PPS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&window))
    {
        recorder.set_sps_pps(sps_pps);
    }

    {
        let mut guard = RECORDERS.lock().unwrap_or_else(|e| e.into_inner());
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(window, recorder);
        ACTIVE_RECORDERS.store(map.len(), Ordering::Release);
    }

    set_notice(window, tr!("Mirror", "Recording started"));
    core_host::host().hub.changed(Changes::MIRROR);
    if let Some(node) = core_host::node() {
        core_host::spawn(async move { node.mirror_keyframe(window.device, window.session).await });
    }
}

/// Stops and finalizes any active MP4 recording for `window`.
pub fn stop_recording(window: Window) {
    let recorder = {
        let mut guard = RECORDERS.lock().unwrap_or_else(|e| e.into_inner());
        let rec = guard.as_mut().and_then(|m| m.remove(&window));
        ACTIVE_RECORDERS.store(guard.as_ref().map_or(0, HashMap::len), Ordering::Release);
        rec
    };
    let Some(recorder) = recorder else { return };
    core_host::host().hub.changed(Changes::MIRROR);
    let duration_secs = recorder.started_at().elapsed().as_secs().max(1);

    core_host::spawn(async move {
        let res = tokio::task::spawn_blocking(move || recorder.finish()).await;
        match res {
            Ok(Ok(path)) => {
                let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("Mirror.mp4").to_owned();
                let size_bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
                if let Some(node) = core_host::node() {
                    node.record_timeline(
                        nectarlink_core::TimelineKind::Recording,
                        window.device,
                        true,
                        file_name.clone(),
                        tr!("Mirror", "Mirror recording"),
                        path.to_string_lossy().into_owned(),
                        size_bytes,
                        duration_secs,
                        None,
                    );
                }
                let device_name = core_host::host()
                    .hub
                    .read(|s| s.name_of(&window.device))
                    .unwrap_or_else(|| tr!("App", "your phone"));
                let toast_body = if cfg!(windows) {
                    tr!("Mirror", "Recording from %1, saved in Downloads\\Nectarlink", device_name)
                } else {
                    tr!("Mirror", "Recording from %1, saved in Downloads/Nectarlink", device_name)
                };
                toast::show(Toast {
                    device: TOAST_GROUP.into(),
                    key: path.to_string_lossy().into_owned(),
                    title: file_name.clone(),
                    body: toast_body,
                    attribution: "NectarLink".into(),
                    icon: None,
                    image: None,
                    actions: vec![
                        (ACTION_OPEN.into(), tr!("Mirror", "Open")),
                        (ACTION_SHOW.into(), tr!("Mirror", "Show in folder")),
                    ],
                    reply: None,
                    silent: false,
                    progress: None,
                    call: false,
                    persistent: false,
                });
                set_notice(window, tr!("Mirror", "Saved %1", file_name));
                let saved_msg = if cfg!(windows) {
                    tr!("Mirror", "Saved %1 to Downloads\\Nectarlink.", file_name)
                } else {
                    tr!("Mirror", "Saved %1 to Downloads/Nectarlink.", file_name)
                };
                show_message(saved_msg);
            }
            Ok(Err(msg)) => {
                set_notice(window, msg.clone());
                show_message(msg);
            }
            Err(e) => {
                tracing::warn!(error = %e, "mirror recording finalize panicked");
            }
        }
    });
}
