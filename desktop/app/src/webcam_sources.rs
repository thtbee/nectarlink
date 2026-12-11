// SPDX-License-Identifier: GPL-3.0-or-later
//! Local PC sources for the virtual webcam (#1351):
//! - **Video file**: decodes a local video file and loops it into the virtual
//!   camera (Windows Media Foundation `IMFSourceReader`, or `ffmpeg` on
//!   Linux and macOS when installed).
//! - **PC window**: captures a chosen desktop window (Windows Graphics Capture
//!   via `win/window_capture.rs`, or X11 via `linux/window_capture.rs`).
//! - **PC screen**: captures the primary desktop monitor on Windows via DXGI
//!   Desktop Duplication (`win/screen_capture.rs`).
//!
//! None of these allocate resources or run threads until started by the user.

#![cfg_attr(windows, allow(unsafe_code))]

#[cfg(not(windows))]
use std::ffi::OsString;
#[cfg(any(windows, target_os = "linux", test))]
use std::time::Duration;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
#[cfg(not(windows))]
use std::{path::PathBuf, process::Child, sync::Mutex};

use nectarlink_vcam::{MAX_HEIGHT, MAX_WIDTH};
use serde::Serialize;

/// A selectable desktop window for the PC-window webcam source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WindowEntry {
    pub id: String,
    pub title: String,
}

/// Handle held by `webcam.rs` to stop a running local source immediately.
#[derive(Default)]
pub struct StopSignal {
    stopped: AtomicBool,
    #[cfg(not(windows))]
    child: Mutex<Option<Child>>,
}

impl std::fmt::Debug for StopSignal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StopSignal").field("stopped", &self.stopped.load(Ordering::Relaxed)).finish()
    }
}

impl StopSignal {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        #[cfg(not(windows))]
        if let Some(mut child) = self.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    #[cfg(not(windows))]
    fn set_child(&self, child: Child) -> bool {
        let mut slot = self.child.lock().unwrap_or_else(|e| e.into_inner());
        if self.is_stopped() {
            let mut child = child;
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        *slot = Some(child);
        true
    }

    #[cfg(not(windows))]
    fn clear_child(&self) {
        if let Some(mut child) = self.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Sleeps up to `duration`, waking within ~10 ms if `stop` is triggered.
/// Returns `true` when stopped early.
#[cfg(any(windows, target_os = "linux", test))]
pub fn sleep_interruptible(stop: &StopSignal, duration: Duration) -> bool {
    let deadline = Instant::now() + duration;
    while !stop.is_stopped() {
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        std::thread::sleep((deadline - now).min(Duration::from_millis(10)));
    }
    true
}

/// Computes even dimensions `<= (max_w, max_h)` and `<= (MAX_WIDTH, MAX_HEIGHT)`
/// that preserve `(src_w, src_h)`'s aspect ratio.
pub fn fit_within(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let lim_w = max_w.clamp(2, MAX_WIDTH);
    let lim_h = max_h.clamp(2, MAX_HEIGHT);
    if src_w == 0 || src_h == 0 {
        return (lim_w & !1, lim_h & !1);
    }
    let (w, h) = if src_w <= lim_w && src_h <= lim_h {
        (src_w, src_h)
    } else if u64::from(src_w) * u64::from(lim_h) >= u64::from(src_h) * u64::from(lim_w) {
        let h = ((u64::from(lim_w) * u64::from(src_h)) / u64::from(src_w)) as u32;
        (lim_w, h.max(2))
    } else {
        let w = ((u64::from(lim_h) * u64::from(src_w)) / u64::from(src_h)) as u32;
        (w.max(2), lim_h)
    };
    ((w & !1).max(2), (h & !1).max(2))
}

/// Nearest-neighbor scales a top-down BGRX frame into `dst`, preserving aspect
/// ratio and clamping to `(max_w, max_h)`. Returns the output `(width, height)`.
pub fn scale_bgrx_fit(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    max_w: u32,
    max_h: u32,
    dst: &mut Vec<u8>,
) -> (u32, u32) {
    let (dst_w, dst_h) = fit_within(src_w, src_h, max_w, max_h);
    let needed_src = (src_w as usize).saturating_mul(src_h as usize).saturating_mul(4);
    if src_w == 0 || src_h == 0 || src.len() < needed_src {
        dst.clear();
        return (0, 0);
    }
    let out_len = (dst_w as usize) * (dst_h as usize) * 4;
    if dst_w == src_w && dst_h == src_h {
        dst.resize(out_len, 0);
        dst.copy_from_slice(&src[..out_len]);
        return (dst_w, dst_h);
    }
    dst.resize(out_len, 0);
    let src_row_bytes = (src_w as usize) * 4;
    let dst_row_bytes = (dst_w as usize) * 4;
    for y in 0..dst_h {
        let sy = ((u64::from(y) * u64::from(src_h)) / u64::from(dst_h)) as usize;
        let src_row = &src[sy * src_row_bytes..(sy + 1) * src_row_bytes];
        let dst_row = &mut dst[(y as usize) * dst_row_bytes..(y as usize + 1) * dst_row_bytes];
        for x in 0..dst_w as usize {
            let sx = ((x as u64 * u64::from(src_w)) / u64::from(dst_w)) as usize;
            dst_row[x * 4..x * 4 + 4].copy_from_slice(&src_row[sx * 4..sx * 4 + 4]);
        }
    }
    (dst_w, dst_h)
}

/// Copies a possibly padded and/or bottom-up RGB32/BGRX image buffer into
/// tightly-packed top-down BGRX bytes (`width * height * 4`).
#[cfg(any(windows, test))]
pub fn copy_strided_bgrx(src: &[u8], width: u32, height: u32, stride: i32, dst: &mut Vec<u8>) -> bool {
    let w = width as usize;
    let h = height as usize;
    let row_bytes = w.saturating_mul(4);
    let abs_stride = stride.unsigned_abs() as usize;
    if w == 0 || h == 0 || abs_stride < row_bytes {
        return false;
    }
    let required = abs_stride.saturating_mul(h);
    if src.len() < required {
        return false;
    }
    dst.resize(row_bytes * h, 0);
    let bottom_up = stride < 0;
    for y in 0..h {
        let src_y = if bottom_up { h - 1 - y } else { y };
        let src_off = src_y * abs_stride;
        let dst_off = y * row_bytes;
        dst[dst_off..dst_off + row_bytes].copy_from_slice(&src[src_off..src_off + row_bytes]);
    }
    true
}

// ============================================================================
// Capability / availability probes
// ============================================================================

/// Whether decoding a local video file is supported on this PC.
pub fn video_file_supported() -> bool {
    #[cfg(windows)]
    {
        crate::platform::h264::media_foundation_available()
    }
    #[cfg(not(windows))]
    {
        find_ffmpeg().is_some()
    }
}

/// Whether capturing an individual PC window is supported on this PC.
pub fn pc_window_supported() -> bool {
    #[cfg(windows)]
    {
        true
    }
    #[cfg(target_os = "linux")]
    {
        crate::platform::window_capture::is_available()
    }
    #[cfg(target_os = "macos")]
    {
        false
    }
}

/// Whether capturing the PC's screen is supported on this PC.
pub fn pc_screen_supported() -> bool {
    #[cfg(windows)]
    {
        true
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Lists shareable open desktop windows on platforms that support PC window capture.
pub fn list_pc_windows() -> Vec<WindowEntry> {
    #[cfg(windows)]
    {
        crate::platform::browser::shareable_windows(false)
            .into_iter()
            .map(|w| WindowEntry { id: w.id, title: w.title })
            .collect()
    }
    #[cfg(target_os = "linux")]
    {
        if !crate::platform::window_capture::is_available() {
            return Vec::new();
        }
        crate::platform::browser::windows()
            .into_iter()
            .filter_map(|w| {
                let xid = w.hwnd.0 as usize;
                let title = w.title.trim().chars().filter(|c| !c.is_control()).take(240).collect::<String>();
                if xid == 0 || title.is_empty() {
                    return None;
                }
                Some(WindowEntry { id: format!("{xid:x}"), title })
            })
            .collect()
    }
    #[cfg(target_os = "macos")]
    {
        Vec::new()
    }
}

// ============================================================================
// Video file source (Windows Media Foundation / Unix ffmpeg)
// ============================================================================

/// Decodes `path` in a loop and invokes `on_frame(width, height, fps, time_us, bgrx)`
/// until `stop` is signaled or an unrecoverable error occurs.
pub fn run_video_file(
    path: &Path,
    stop: &StopSignal,
    target_dims: impl Fn() -> (u32, u32),
    on_frame: impl FnMut(u32, u32, u32, u64, &[u8]),
) -> Result<(), String> {
    if !path.is_file() {
        return Err(crate::i18n::tr!("Webcam", "The selected video file couldn't be found."));
    }
    #[cfg(windows)]
    {
        run_video_file_windows(path, stop, target_dims, on_frame)
    }
    #[cfg(not(windows))]
    {
        run_video_file_unix(path, stop, target_dims, on_frame)
    }
}

#[cfg(windows)]
fn run_video_file_windows(
    path: &Path,
    stop: &StopSignal,
    target_dims: impl Fn() -> (u32, u32),
    mut on_frame: impl FnMut(u32, u32, u32, u64, &[u8]),
) -> Result<(), String> {
    use windows::{
        Win32::{
            Media::MediaFoundation::{
                IMF2DBuffer, IMFAttributes, IMFMediaType, IMFSample, IMFSourceReader, MF_MT_DEFAULT_STRIDE,
                MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
                MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
                MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
                MF_SOURCE_READERF_ENDOFSTREAM, MFCreateAttributes, MFCreateMediaType,
                MFCreateSourceReaderFromURL, MFMediaType_Video, MFVideoFormat_RGB32,
            },
            System::Com::StructuredStorage::PROPVARIANT,
        },
        core::{GUID, HSTRING, Interface},
    };

    crate::platform::h264::ensure_mf_started().map_err(|_| {
        crate::i18n::tr!(
            "Webcam",
            "Playing a video file needs Windows' Media Feature Pack. Add it in Settings › System › Optional features."
        )
    })?;

    const VIDEO_STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    const ALL_STREAMS: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;

    struct Format {
        width: u32,
        height: u32,
        stride: i32,
        fps: u32,
    }

    unsafe fn read_format(reader: &IMFSourceReader) -> Result<Format, String> {
        let mt = unsafe { reader.GetCurrentMediaType(VIDEO_STREAM) }
            .map_err(|e| format!("read video format: {e}"))?;
        let size = unsafe { mt.GetUINT64(&MF_MT_FRAME_SIZE) }.unwrap_or(0);
        let width = (size >> 32) as u32;
        let height = size as u32;
        if width == 0 || height == 0 {
            return Err("video file reported zero dimensions".into());
        }
        let stride =
            unsafe { mt.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.map(|v| v as i32).unwrap_or((width * 4) as i32);
        let rate = unsafe { mt.GetUINT64(&MF_MT_FRAME_RATE) }.unwrap_or(0);
        let num = (rate >> 32) as u32;
        let den = rate as u32;
        let fps = if num > 0 && den > 0 { (num / den).clamp(1, 60) } else { 30 };
        Ok(Format { width, height, stride, fps })
    }

    unsafe fn open_reader(path: &Path) -> Result<(IMFSourceReader, Format), String> {
        let mut attrs: Option<IMFAttributes> = None;
        unsafe { MFCreateAttributes(&mut attrs, 1) }.map_err(|e| format!("create MF attributes: {e}"))?;
        let attrs = attrs.ok_or_else(|| "create MF attributes failed".to_owned())?;
        let _ = unsafe { attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1) };

        let reader: IMFSourceReader =
            unsafe { MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), Some(&attrs)) }.map_err(
                |_| {
                    crate::i18n::tr!(
                        "Webcam",
                        "Couldn't open that video file. Try an MP4, MOV, or WMV video."
                    )
                },
            )?;

        let _ = unsafe { reader.SetStreamSelection(ALL_STREAMS, false) };
        unsafe { reader.SetStreamSelection(VIDEO_STREAM, true) }.map_err(|_| {
            crate::i18n::tr!("Webcam", "That file doesn't have a video track this PC can read.")
        })?;

        let req: IMFMediaType =
            unsafe { MFCreateMediaType() }.map_err(|e| format!("create media type: {e}"))?;
        unsafe {
            req.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| format!("set major type: {e}"))?;
            req.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .map_err(|e| format!("set RGB32 subtype: {e}"))?;
            reader
                .SetCurrentMediaType(VIDEO_STREAM, None, &req)
                .map_err(|_| crate::i18n::tr!("Webcam", "This PC can't decode that video file's format."))?;
        }
        let fmt = unsafe { read_format(&reader)? };
        Ok((reader, fmt))
    }

    // SAFETY: Media Foundation is initialized on this thread by `ensure_mf_started`.
    let (mut reader, mut fmt) = unsafe { open_reader(path)? };
    let mut raw_bgrx = Vec::new();
    let mut scaled_bgrx = Vec::new();
    let mut pass_start: Option<Instant> = None;
    let mut first_ts_hns: Option<i64> = None;
    let mut pass_frames: u64 = 0;
    let stream_start = Instant::now();

    while !stop.is_stopped() {
        let mut flags = 0u32;
        let mut ts_hns = 0i64;
        let mut sample: Option<IMFSample> = None;
        // SAFETY: valid out-pointers for `ReadSample`.
        let read_res = unsafe {
            reader.ReadSample(VIDEO_STREAM, 0, None, Some(&mut flags), Some(&mut ts_hns), Some(&mut sample))
        };
        if let Err(e) = read_res {
            tracing::warn!(error = %e, "video file read failed");
            return Err(crate::i18n::tr!("Webcam", "Stopped reading the video file."));
        }
        if flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0 {
            // SAFETY: Media Foundation just updated the stream's media type.
            if let Ok(updated) = unsafe { read_format(&reader) } {
                fmt = updated;
            }
        }
        if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
            if pass_frames == 0 {
                return Err(crate::i18n::tr!("Webcam", "That file didn't produce any video frames."));
            }
            let zero = PROPVARIANT::from(0i64);
            // SAFETY: valid GUID and PROPVARIANT for seeking to the beginning.
            let rewound = unsafe { reader.SetCurrentPosition(&GUID::zeroed(), &zero) }.is_ok();
            if !rewound {
                // SAFETY: Media Foundation is still initialized on this thread.
                match unsafe { open_reader(path) } {
                    Ok((next_reader, next_fmt)) => {
                        reader = next_reader;
                        fmt = next_fmt;
                    }
                    Err(e) => return Err(e),
                }
            }
            pass_start = None;
            first_ts_hns = None;
            pass_frames = 0;
            continue;
        }
        let Some(sample) = sample else {
            continue;
        };

        // Pace frames against wall clock using the sample's presentation timestamp.
        let now = Instant::now();
        let origin = *pass_start.get_or_insert(now);
        let first_ts = *first_ts_hns.get_or_insert(ts_hns);
        let rel_hns = ts_hns.saturating_sub(first_ts);
        let target_offset = if rel_hns > 0 {
            Duration::from_micros((rel_hns / 10) as u64)
        } else {
            Duration::from_micros(pass_frames.saturating_mul(1_000_000 / u64::from(fmt.fps.max(1))))
        };
        let due = origin + target_offset;
        if due > now && sleep_interruptible(stop, due - now) {
            break;
        }
        if stop.is_stopped() {
            break;
        }

        // SAFETY: buffer is locked, copied immediately, and unlocked before continuing.
        let copied = unsafe {
            let Ok(buffer) = sample.ConvertToContiguousBuffer() else {
                continue;
            };
            if let Ok(two_d) = buffer.cast::<IMF2DBuffer>() {
                let mut scan0 = std::ptr::null_mut();
                let mut pitch = 0i32;
                if two_d.Lock2D(&mut scan0, &mut pitch).is_ok() {
                    let copied = if !scan0.is_null() && pitch != 0 {
                        let w = fmt.width as usize;
                        let h = fmt.height as usize;
                        let row_bytes = w * 4;
                        let abs_pitch = pitch.unsigned_abs() as usize;
                        if abs_pitch >= row_bytes {
                            raw_bgrx.resize(row_bytes * h, 0);
                            for y in 0..h {
                                let src_ptr = scan0.offset((y as isize) * (pitch as isize));
                                let src_row = std::slice::from_raw_parts(src_ptr, row_bytes);
                                raw_bgrx[y * row_bytes..(y + 1) * row_bytes].copy_from_slice(src_row);
                            }
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    let _ = two_d.Unlock2D();
                    copied
                } else {
                    false
                }
            } else {
                let mut ptr = std::ptr::null_mut();
                let mut len = 0u32;
                if buffer.Lock(&mut ptr, None, Some(&mut len)).is_ok() {
                    let copied = if !ptr.is_null() && len > 0 {
                        let bytes = std::slice::from_raw_parts(ptr, len as usize);
                        copy_strided_bgrx(bytes, fmt.width, fmt.height, fmt.stride, &mut raw_bgrx)
                    } else {
                        false
                    };
                    let _ = buffer.Unlock();
                    copied
                } else {
                    false
                }
            }
        };
        if !copied {
            continue;
        }

        let (max_w, max_h) = target_dims();
        let (out_w, out_h) = scale_bgrx_fit(&raw_bgrx, fmt.width, fmt.height, max_w, max_h, &mut scaled_bgrx);
        if out_w > 0 && out_h > 0 {
            let time_us = stream_start.elapsed().as_micros() as u64;
            on_frame(out_w, out_h, fmt.fps, time_us, &scaled_bgrx);
            pass_frames = pass_frames.saturating_add(1);
        }
    }
    Ok(())
}

/// Where `ffmpeg` is, looked up once: Settings asks on every refresh.
#[cfg(not(windows))]
fn find_ffmpeg() -> Option<PathBuf> {
    static FOUND: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FOUND.get_or_init(look_for_ffmpeg).clone()
}

#[cfg(not(windows))]
fn look_for_ffmpeg() -> Option<PathBuf> {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("ffmpeg");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for fallback in ["/usr/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/opt/homebrew/bin/ffmpeg"] {
        let candidate = PathBuf::from(fallback);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Builds `ffmpeg` arguments to decode and loop `path` as paced raw BGRA frames.
#[cfg(not(windows))]
pub(crate) fn ffmpeg_video_args(path: &Path, width: u32, height: u32, fps: u32) -> Vec<OsString> {
    let w = (width.clamp(2, MAX_WIDTH)) & !1;
    let h = (height.clamp(2, MAX_HEIGHT)) & !1;
    let fps = fps.clamp(1, 60);
    let safe_path: OsString =
        if path.to_string_lossy().starts_with('-') { Path::new(".").join(path).into() } else { path.into() };
    let filter = format!(
        "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=#101216"
    );
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-re".into(),
        "-stream_loop".into(),
        "-1".into(),
        "-i".into(),
        safe_path,
        "-an".into(),
        "-sn".into(),
        "-dn".into(),
        "-vf".into(),
        filter.into(),
        "-r".into(),
        fps.to_string().into(),
        "-f".into(),
        "rawvideo".into(),
        "-pix_fmt".into(),
        "bgra".into(),
        "pipe:1".into(),
    ]
}

#[cfg(not(windows))]
fn run_video_file_unix(
    path: &Path,
    stop: &StopSignal,
    target_dims: impl Fn() -> (u32, u32),
    mut on_frame: impl FnMut(u32, u32, u32, u64, &[u8]),
) -> Result<(), String> {
    use std::{
        io::Read,
        process::{Command, Stdio},
    };

    let Some(ffmpeg) = find_ffmpeg() else {
        return Err(crate::i18n::tr!("Webcam", "Playing a video file needs ffmpeg installed."));
    };
    let (max_w, max_h) = target_dims();
    let w = (max_w.clamp(2, MAX_WIDTH)) & !1;
    let h = (max_h.clamp(2, MAX_HEIGHT)) & !1;
    let fps = 30u32;

    let mut child = Command::new(&ffmpeg)
        .args(ffmpeg_video_args(path, w, h, fps))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| crate::i18n::tr!("Webcam", "Couldn't start ffmpeg to read that video file."))?;

    let mut stdout =
        child.stdout.take().ok_or_else(|| crate::i18n::tr!("Webcam", "Couldn't read frames from ffmpeg."))?;
    if !stop.set_child(child) {
        return Ok(());
    }

    let frame_bytes = (w as usize) * (h as usize) * 4;
    let mut bgrx = vec![0u8; frame_bytes];
    let started = Instant::now();
    let mut frames = 0u64;

    while !stop.is_stopped() {
        match stdout.read_exact(&mut bgrx) {
            Ok(()) => {
                let time_us = started.elapsed().as_micros() as u64;
                on_frame(w, h, fps, time_us, &bgrx);
                frames = frames.saturating_add(1);
            }
            Err(_) => break,
        }
    }

    stop.clear_child();
    if !stop.is_stopped() && frames == 0 {
        return Err(crate::i18n::tr!("Webcam", "Couldn't decode that video file."));
    }
    Ok(())
}

// ============================================================================
// PC window source (Windows WGC / Linux X11)
// ============================================================================

/// Captures the desktop window identified by `window_id` at 30 fps until `stop`
/// is signaled or the window closes.
pub fn run_pc_window(
    window_id: &str,
    stop: &StopSignal,
    target_dims: impl Fn() -> (u32, u32),
    on_frame: impl FnMut(u32, u32, u32, u64, &[u8]),
) -> Result<(), String> {
    #[cfg(windows)]
    {
        run_pc_window_windows(window_id, stop, target_dims, on_frame)
    }
    #[cfg(target_os = "linux")]
    {
        run_pc_window_linux(window_id, stop, target_dims, on_frame)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (window_id, stop, target_dims, on_frame);
        Err(crate::i18n::tr!("Webcam", "Window capture isn't available on macOS yet."))
    }
}

#[cfg(windows)]
fn run_pc_window_windows(
    window_id: &str,
    stop: &StopSignal,
    target_dims: impl Fn() -> (u32, u32),
    mut on_frame: impl FnMut(u32, u32, u32, u64, &[u8]),
) -> Result<(), String> {
    use windows::Win32::Foundation::RECT;

    let Some(hwnd) = crate::platform::browser::shareable_window(window_id) else {
        return Err(crate::i18n::tr!("Webcam", "That window is no longer open."));
    };
    let mut capture = crate::platform::window_capture::WindowCapture::new(hwnd)
        .map_err(|_| crate::i18n::tr!("Webcam", "Couldn't start capturing that window."))?;

    let mut bgrx = Vec::new();
    let started = Instant::now();
    let frame_period = Duration::from_millis(33);

    while !stop.is_stopped() {
        let tick = Instant::now();
        let Some(rect) = crate::platform::browser::frame_of(hwnd) else {
            return Err(crate::i18n::tr!("Webcam", "The selected window was closed."));
        };
        let win_w = (rect.right - rect.left).max(0) as u32;
        let win_h = (rect.bottom - rect.top).max(0) as u32;
        if win_w >= 2 && win_h >= 2 {
            let (max_w, max_h) = target_dims();
            let (dst_w, dst_h) = fit_within(win_w, win_h, max_w, max_h);
            let crop = RECT { left: 0, top: 0, right: win_w as i32, bottom: win_h as i32 };
            if capture.capture(crop, dst_w, dst_h, &mut bgrx) {
                let time_us = started.elapsed().as_micros() as u64;
                on_frame(dst_w, dst_h, 30, time_us, &bgrx);
            }
        }
        let elapsed = tick.elapsed();
        if elapsed < frame_period && sleep_interruptible(stop, frame_period - elapsed) {
            break;
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn run_pc_window_linux(
    window_id: &str,
    stop: &StopSignal,
    target_dims: impl Fn() -> (u32, u32),
    mut on_frame: impl FnMut(u32, u32, u32, u64, &[u8]),
) -> Result<(), String> {
    use crate::platform::browser::{HWND, RECT};

    let Ok(xid) = usize::from_str_radix(window_id.trim(), 16) else {
        return Err(crate::i18n::tr!("Webcam", "That window is no longer open."));
    };
    let hwnd = HWND(xid as *mut core::ffi::c_void);
    let mut capture = crate::platform::window_capture::WindowCapture::new(hwnd)
        .map_err(|_| crate::i18n::tr!("Webcam", "Couldn't start capturing that window."))?;

    let mut bgrx = Vec::new();
    let started = Instant::now();
    let frame_period = Duration::from_millis(33);

    while !stop.is_stopped() {
        let tick = Instant::now();
        let Some(rect) = crate::platform::browser::frame_of(hwnd) else {
            return Err(crate::i18n::tr!("Webcam", "The selected window was closed."));
        };
        let win_w = (rect.right - rect.left).max(0) as u32;
        let win_h = (rect.bottom - rect.top).max(0) as u32;
        if win_w >= 2 && win_h >= 2 {
            let (max_w, max_h) = target_dims();
            let (dst_w, dst_h) = fit_within(win_w, win_h, max_w, max_h);
            let crop = RECT { left: 0, top: 0, right: win_w as i32, bottom: win_h as i32 };
            if capture.capture(crop, dst_w, dst_h, &mut bgrx) {
                let time_us = started.elapsed().as_micros() as u64;
                on_frame(dst_w, dst_h, 30, time_us, &bgrx);
            }
        }
        let elapsed = tick.elapsed();
        if elapsed < frame_period && sleep_interruptible(stop, frame_period - elapsed) {
            break;
        }
    }
    Ok(())
}

// ============================================================================
// PC screen source (Windows DXGI Desktop Duplication)
// ============================================================================

/// Captures the primary PC monitor at 30 fps until `stop` is signaled.
pub fn run_pc_screen(
    stop: &StopSignal,
    target_dims: impl Fn() -> (u32, u32),
    on_frame: impl FnMut(u32, u32, u32, u64, &[u8]),
) -> Result<(), String> {
    #[cfg(windows)]
    {
        run_pc_screen_windows(stop, target_dims, on_frame)
    }
    #[cfg(not(windows))]
    {
        let _ = (stop, target_dims, on_frame);
        Err(crate::i18n::tr!("Webcam", "PC screen capture for the webcam is available on Windows."))
    }
}

#[cfg(windows)]
fn run_pc_screen_windows(
    stop: &StopSignal,
    target_dims: impl Fn() -> (u32, u32),
    mut on_frame: impl FnMut(u32, u32, u32, u64, &[u8]),
) -> Result<(), String> {
    use windows::Win32::Graphics::{
        Direct3D11::{
            D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
            D3D11_USAGE_STAGING, ID3D11Texture2D,
        },
        Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
    };

    let mut capture = crate::platform::screen_capture::DxgiScreenCapture::new(None)
        .map_err(|_| crate::i18n::tr!("Webcam", "Couldn't start capturing this PC's screen."))?;
    let mut device = capture.device().clone();
    let mut context = capture.context().clone();
    let mut staging: Option<(ID3D11Texture2D, u32, u32)> = None;
    let mut raw_bgrx = Vec::new();
    let mut scaled_bgrx = Vec::new();
    let started = Instant::now();
    let frame_period = Duration::from_millis(33);

    while !stop.is_stopped() {
        let tick = Instant::now();
        let acquired = match capture.acquire_texture() {
            Ok(Some(tex)) => {
                // SAFETY: `tex` is a live D3D11 texture owned by `capture`,
                // and `device`/`context` are COM clones from the same D3D11 device.
                unsafe {
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    tex.GetDesc(&mut desc);
                    let (w, h) = (desc.Width, desc.Height);
                    // Desktop duplication hands out 8-bit BGRA; anything else
                    // would be read as the wrong pixels.
                    if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
                        return Err(crate::i18n::tr!("Webcam", "Couldn't start capturing this PC's screen."));
                    }
                    let need_new = staging.as_ref().is_none_or(|(_, sw, sh)| (*sw, *sh) != (w, h));
                    if need_new {
                        let s_desc = D3D11_TEXTURE2D_DESC {
                            Width: w,
                            Height: h,
                            MipLevels: 1,
                            ArraySize: 1,
                            Format: desc.Format,
                            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                            Usage: D3D11_USAGE_STAGING,
                            BindFlags: 0,
                            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                            MiscFlags: 0,
                        };
                        let mut out = None;
                        device.CreateTexture2D(&s_desc, None, Some(&mut out)).map_err(|e| e.to_string())?;
                        staging = out.map(|t| (t, w, h));
                    }
                    if let Some((ref st, sw, sh)) = staging {
                        context.CopyResource(st, tex);
                        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                        context
                            .Map(st, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                            .map_err(|e| e.to_string())?;
                        let row_bytes = (sw as usize) * 4;
                        let pitch = mapped.RowPitch as usize;
                        if !mapped.pData.is_null() && pitch >= row_bytes {
                            raw_bgrx.resize(row_bytes * (sh as usize), 0);
                            let src =
                                std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * (sh as usize));
                            for y in 0..sh as usize {
                                raw_bgrx[y * row_bytes..(y + 1) * row_bytes]
                                    .copy_from_slice(&src[y * pitch..y * pitch + row_bytes]);
                            }
                            context.Unmap(st, 0);
                            Ok(Some((sw, sh)))
                        } else {
                            context.Unmap(st, 0);
                            Ok(None)
                        }
                    } else {
                        Ok(None)
                    }
                }
            }
            Ok(None) => Ok(None),
            Err(e) => {
                tracing::debug!(error = %e, "DXGI screen capture interrupted; retrying");
                staging = None;
                match crate::platform::screen_capture::DxgiScreenCapture::new(None) {
                    Ok(reopened) => {
                        capture = reopened;
                        device = capture.device().clone();
                        context = capture.context().clone();
                        Ok(None)
                    }
                    Err(_) => Err(crate::i18n::tr!("Webcam", "Screen capture stopped.")),
                }
            }
        };

        match acquired {
            Ok(Some((src_w, src_h))) => {
                let (max_w, max_h) = target_dims();
                let (out_w, out_h) = scale_bgrx_fit(&raw_bgrx, src_w, src_h, max_w, max_h, &mut scaled_bgrx);
                if out_w > 0 && out_h > 0 {
                    let time_us = started.elapsed().as_micros() as u64;
                    on_frame(out_w, out_h, 30, time_us, &scaled_bgrx);
                }
            }
            Ok(None) => {}
            Err(reason) => return Err(reason),
        }

        let elapsed = tick.elapsed();
        if elapsed < frame_period && sleep_interruptible(stop, frame_period - elapsed) {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_within_preserves_aspect_ratio_and_even_dimensions() {
        assert_eq!(fit_within(1920, 1080, 1280, 720), (1280, 720));
        assert_eq!(fit_within(1280, 720, 1920, 1080), (1280, 720));
        // Portrait phone screen fitted inside 1280x720 -> height clamped to 720.
        assert_eq!(fit_within(1080, 2160, 1280, 720), (360, 720));
        // Odd dimensions round down to even.
        assert_eq!(fit_within(1281, 721, 1920, 1080), (1280, 720));
        // Clamped to vcam MAX_WIDTH x MAX_HEIGHT.
        assert_eq!(fit_within(7680, 4320, 7680, 4320), (MAX_WIDTH, MAX_HEIGHT));
    }

    #[test]
    fn copy_strided_bgrx_handles_padding_and_bottom_up_rows() {
        // 2x2 image, 4-byte row padding (stride = 12, row_bytes = 8).
        let top_row = [1, 2, 3, 4, 5, 6, 7, 8];
        let bot_row = [9, 10, 11, 12, 13, 14, 15, 16];
        let mut padded = Vec::new();
        padded.extend_from_slice(&top_row);
        padded.extend_from_slice(&[0xAA; 4]);
        padded.extend_from_slice(&bot_row);
        padded.extend_from_slice(&[0xBB; 4]);

        let mut out = Vec::new();
        assert!(copy_strided_bgrx(&padded, 2, 2, 12, &mut out));
        assert_eq!(&out[..8], &top_row);
        assert_eq!(&out[8..16], &bot_row);

        // Negative stride flips bottom-up DIB rows to top-down.
        assert!(copy_strided_bgrx(&padded, 2, 2, -12, &mut out));
        assert_eq!(&out[..8], &bot_row);
        assert_eq!(&out[8..16], &top_row);
    }

    #[test]
    fn scale_bgrx_fit_downscales_and_copies() {
        let src = vec![0x42u8; 4 * 4 * 4];
        let mut dst = Vec::new();
        assert_eq!(scale_bgrx_fit(&src, 4, 4, 2, 2, &mut dst), (2, 2));
        assert_eq!(dst.len(), 2 * 2 * 4);
        assert!(dst.iter().all(|&b| b == 0x42));
    }

    #[cfg(not(windows))]
    #[test]
    fn ffmpeg_video_args_prefixes_leading_dash_and_loops() {
        let args = ffmpeg_video_args(Path::new("-clip.mp4"), 1280, 720, 30);
        let strings: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(strings.contains(&"-stream_loop".to_owned()));
        assert!(strings.contains(&"-1".to_owned()));
        assert!(strings.contains(&"./-clip.mp4".to_owned()));
        assert!(strings.contains(&"bgra".to_owned()));
    }
}
