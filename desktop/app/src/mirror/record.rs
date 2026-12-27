// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::{
    recording::{Format, Outcome, Recording, Stopped, unfinished_name},
    *,
};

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
/// The recordings going on, per window. Held only for a moment: each writes
/// its file on a thread of its own. The number tells a window's recordings apart.
static RECORDINGS: Mutex<Option<HashMap<Window, (u64, Recording)>>> = Mutex::new(None);
static NEXT_RECORDING: AtomicU64 = AtomicU64::new(1);
/// How many there are, to skip the lock for each packet while there are none.
static ACTIVE_RECORDINGS: AtomicUsize = AtomicUsize::new(0);

/// Runs `f` on `window`'s recording, if it's being recorded.
pub(super) fn with_recording<T>(window: &Window, f: impl FnOnce(&mut Recording) -> T) -> Option<T> {
    if ACTIVE_RECORDINGS.load(Ordering::Acquire) == 0 {
        return None;
    }
    RECORDINGS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|m| m.get_mut(window))
        .map(|(_, recording)| f(recording))
}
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
/// Off the caller's thread: reading a picture back and packing it takes a while.
pub fn screenshot_clipboard(window: Window) {
    nectarlink_core::threads::spawn("mirror-screenshot", move || copy_screenshot(window));
}

fn copy_screenshot(window: Window) {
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

/// Saves the current mirror frame for `window` to `Downloads\Nectarlink` as a PNG file,
/// off the caller's thread.
pub fn screenshot_file(window: Window) {
    nectarlink_core::threads::spawn("mirror-screenshot", move || save_screenshot(window));
}

fn save_screenshot(window: Window) {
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
    with_recording(window, |_| ()).is_some()
}

/// Unix epoch milliseconds when the active recording for `window` started (`0` if not recording).
pub fn recording_started_ms(window: &Window) -> i64 {
    with_recording(window, |r| r.started_epoch_ms()).unwrap_or(0)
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
    let number = NEXT_RECORDING.fetch_add(1, Ordering::Relaxed);
    let drive = dir.clone();
    let recording = Recording::start(
        Format::new(width, height, codec),
        audio_cfg,
        move || crate::platform::free_space(&drive),
        // Another file starts when the phone is turned: "... (2).mp4".
        move |format, audio, sps_pps| {
            let path = crate::photos::free_path(&dir, &unfinished_name(&base_name));
            let mut file = MirrorRecorder::new(path, format.width, format.height, fps, audio);
            file.set_codec(format.codec);
            file.set_sps_pps(sps_pps);
            file
        },
        move |why| recording_stopped(window, number, why),
        move |outcome| recording_over(window, outcome),
    );
    let Some(recording) = recording else {
        set_notice(window, tr!("Mirror", "Couldn't start recording"));
        show_message(tr!("Mirror", "Couldn't start recording."));
        return;
    };

    {
        let mut guard = RECORDINGS.lock().unwrap_or_else(|e| e.into_inner());
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(window, (number, recording));
        ACTIVE_RECORDINGS.store(map.len(), Ordering::Release);
    }

    set_notice(window, tr!("Mirror", "Recording started"));
    core_host::host().hub.changed(Changes::MIRROR);
    if let Some(node) = core_host::node() {
        core_host::spawn(async move { node.mirror_keyframe(window.device, window.session).await });
    }
}

/// Ends the recording of `window`, if there is one: its file is finished on
/// the recording's own thread, which then says where it is.
pub fn stop_recording(window: Window) {
    end_recording(window, |_| true);
}

/// Ends the recording of `window` if `which` says so of its number.
fn end_recording(window: Window, which: impl FnOnce(u64) -> bool) {
    let recording = {
        let mut guard = RECORDINGS.lock().unwrap_or_else(|e| e.into_inner());
        let recording = guard
            .as_mut()
            .filter(|m| m.get(&window).is_some_and(|(number, _)| which(*number)))
            .and_then(|m| m.remove(&window));
        ACTIVE_RECORDINGS.store(guard.as_ref().map_or(0, HashMap::len), Ordering::Release);
        recording
    };
    if recording.is_some() {
        drop(recording);
        core_host::host().hub.changed(Changes::MIRROR);
    }
}

fn why_stopped(why: Stopped) -> String {
    match why {
        Stopped::DriveFull => tr!("Mirror", "The drive is almost full, so the recording stopped."),
        Stopped::CantWrite => tr!("Mirror", "The recording stopped, because its file can't be written."),
    }
}

/// The recording `number` of `window` can't go on: the window stops showing
/// it at once, and says why. The mirroring goes on.
fn recording_stopped(window: Window, number: u64, why: Stopped) {
    // Not one the user started since.
    end_recording(window, |current| current == number);
    let text = why_stopped(why);
    set_notice_for(window, text.clone(), RECORDING_NOTICE_DURATION);
    show_message(text);
}

/// How long the notice of a recording that didn't end as it should stays up.
const RECORDING_NOTICE_DURATION: Duration = Duration::from_secs(8);

/// How long quitting waits for recordings to be saved. An unfinished file may
/// not play, and a long one's sound can take a while.
pub const SAVE_WAIT: Duration = Duration::from_secs(30);

/// Ends every recording and waits, `most` at most, until it's saved. Call when
/// the app quits, while the core still runs.
pub fn finish_recordings(most: Duration) {
    let going_on = std::mem::take(&mut *RECORDINGS.lock().unwrap_or_else(|e| e.into_inner()));
    ACTIVE_RECORDINGS.store(0, Ordering::Release);
    drop(going_on);
    let left = super::recording::wait_for_writers(most);
    if left > 0 {
        tracing::warn!(left, "recordings weren't saved in time at quit");
    }
}

/// A recording of `window` is on disk (or not): says so, on its thread.
fn recording_over(window: Window, outcome: Outcome) {
    let Outcome { files, unfinished, sound, failed, stopped } = outcome;
    // What didn't go as it should, before where the recording is.
    let mut problems: Vec<String> = stopped.map(why_stopped).into_iter().collect();
    for path in &unfinished {
        problems.push(tr!(
            "Mirror",
            "The recording couldn't be finished and may not play. What was recorded is in %1.",
            path.to_string_lossy()
        ));
    }
    if failed && unfinished.is_empty() {
        problems.push(tr!("Mirror", "The recording couldn't be saved."));
    }
    for path in &sound {
        problems.push(tr!(
            "Mirror",
            "The sound couldn't be put in the recording. It's in %1.",
            path.to_string_lossy()
        ));
    }
    let Some(first) = files.first() else {
        if problems.is_empty() {
            problems.push(tr!("Mirror", "Nothing was recorded, because no video arrived."));
        }
        let text = problems.join(" ");
        if let Some(path) = unfinished.first() {
            saved_toast(path, text.clone(), false);
        }
        set_notice_for(window, text.clone(), RECORDING_NOTICE_DURATION);
        show_message(text);
        return;
    };
    let name_of = |path: &Path| path.file_name().and_then(|n| n.to_str()).unwrap_or("Mirror.mp4").to_owned();
    if let Some(node) = core_host::node() {
        for file in &files {
            node.record_timeline(
                nectarlink_core::TimelineKind::Recording,
                window.device,
                true,
                name_of(&file.path),
                tr!("Mirror", "Mirror recording"),
                file.path.to_string_lossy().into_owned(),
                std::fs::metadata(&file.path).map_or(0, |m| m.len()),
                file.secs,
                None,
            );
        }
    }
    let file_name = name_of(&first.path);
    let device_name =
        core_host::host().hub.read(|s| s.name_of(&window.device)).unwrap_or_else(|| tr!("App", "your phone"));
    let count = files.len().to_string();
    let (toast_body, saved_msg) = match (files.len(), cfg!(windows)) {
        (1, true) => (
            tr!("Mirror", "Recording from %1, saved in Downloads\\Nectarlink", device_name),
            tr!("Mirror", "Saved %1 to Downloads\\Nectarlink.", file_name),
        ),
        (1, false) => (
            tr!("Mirror", "Recording from %1, saved in Downloads/Nectarlink", device_name),
            tr!("Mirror", "Saved %1 to Downloads/Nectarlink.", file_name),
        ),
        // One file a picture size: the phone was turned, or the window resized.
        (_, true) => (
            tr!(
                "Mirror",
                "Recording from %1 in %2 files, saved in Downloads\\Nectarlink",
                device_name,
                count
            ),
            tr!("Mirror", "Saved the recording in %1 files to Downloads\\Nectarlink.", count),
        ),
        (_, false) => (
            tr!("Mirror", "Recording from %1 in %2 files, saved in Downloads/Nectarlink", device_name, count),
            tr!("Mirror", "Saved the recording in %1 files to Downloads/Nectarlink.", count),
        ),
    };
    if problems.is_empty() {
        saved_toast(&first.path, toast_body, true);
        set_notice(window, tr!("Mirror", "Saved %1", file_name));
        show_message(saved_msg);
    } else {
        let with = |last: String| {
            let mut all = problems.clone();
            all.push(last);
            all.join(" ")
        };
        saved_toast(&first.path, with(toast_body), true);
        set_notice_for(window, with(saved_msg.clone()), RECORDING_NOTICE_DURATION);
        show_message(with(saved_msg));
    }
}

/// The notification for the recording at `path`, with a button that opens it when it `plays`.
fn saved_toast(path: &Path, body: String, plays: bool) {
    let mut actions = vec![(ACTION_SHOW.into(), tr!("Mirror", "Show in folder"))];
    if plays {
        actions.insert(0, (ACTION_OPEN.into(), tr!("Mirror", "Open")));
    }
    toast::show(Toast {
        device: TOAST_GROUP.into(),
        key: path.to_string_lossy().into_owned(),
        title: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        body,
        attribution: "NectarLink".into(),
        icon: None,
        image: None,
        actions,
        reply: None,
        silent: false,
        progress: None,
        call: false,
        persistent: false,
    });
}
