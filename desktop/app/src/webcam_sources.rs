// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Local PC sources for the virtual webcam (#1351):
//! - **Video file**: decodes a local video file and loops it into the virtual
//!   camera (Windows only, Media Foundation `IMFSourceReader`).
//! - **PC window**: captures a chosen desktop window (Windows Graphics Capture
//!   via `win/window_capture.rs`, or X11 via `linux/window_capture.rs`).
//!
//! None of these allocate resources or run threads until started by the user.

#![cfg_attr(windows, allow(unsafe_code))]

#[cfg(windows)]
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
#[cfg(any(windows, target_os = "linux"))]
use std::time::{Duration, Instant};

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
    }
}

/// Sleeps up to `duration`, waking within ~10 ms if `stop` is triggered.
/// Returns `true` when stopped early.
#[cfg(any(windows, target_os = "linux"))]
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

#[cfg(any(windows, test))]
fn video_dimensions(width: u32, height: u32) -> bool {
    (1..=16384).contains(&width)
        && (1..=16384).contains(&height)
        && u64::from(width) * u64::from(height) <= 8192 * 4320
}

/// When a video file's frame stamped `offset` after the pass began (at
/// `origin`) is due; `None` when that is more than 10 s from `now`, as a
/// damaged file's jump in the stamps can be (up to centuries), so it isn't
/// waited for.
#[cfg(any(windows, test))]
fn frame_due(
    origin: std::time::Instant,
    offset: std::time::Duration,
    now: std::time::Instant,
) -> Option<std::time::Instant> {
    const LONGEST_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
    origin.checked_add(offset).filter(|due| due.saturating_duration_since(now) <= LONGEST_WAIT)
}

/// Offset of the lowest addressed row. Padding after the final row need not be present.
#[cfg(any(windows, test))]
fn row_start(len: usize, scan: usize, pitch: i32, row: usize, height: usize) -> Option<usize> {
    let stride = pitch.unsigned_abs() as usize;
    if stride < row || len > isize::MAX as usize {
        return None;
    }
    let span = stride.checked_mul(height.checked_sub(1)?)?;
    let start = if pitch < 0 { scan.checked_sub(span)? } else { scan };
    (start.checked_add(span)?.checked_add(row)? <= len).then_some(start)
}

/// Copies a possibly padded and/or bottom-up RGB32/BGRX image buffer into
/// tightly-packed top-down BGRX bytes (`width * height * 4`).
#[cfg(any(windows, test))]
fn copy_rows(
    len: usize,
    width: u32,
    height: u32,
    stride: i32,
    dst: &mut Vec<u8>,
    mut copy: impl FnMut(usize, &mut [u8]),
) -> bool {
    if !video_dimensions(width, height) {
        return false;
    }
    let h = height as usize;
    let row = width as usize * 4;
    let Some(pitch) = stride.checked_abs() else { return false };
    let size = row * h;
    if row_start(len, 0, pitch, row, h).is_none() || dst.try_reserve(size.saturating_sub(dst.len())).is_err()
    {
        return false;
    }
    dst.resize(size, 0);
    for (y, line) in dst.chunks_exact_mut(row).enumerate() {
        let src_y = if stride < 0 { h - 1 - y } else { y };
        copy(src_y * pitch as usize, line);
    }
    true
}

#[cfg(windows)]
unsafe fn copy_locked(
    base: *const u8,
    len: usize,
    width: u32,
    height: u32,
    pitch: i32,
    dst: &mut Vec<u8>,
) -> bool {
    !base.is_null()
        && copy_rows(len, width, height, pitch, dst, |offset, line| {
            // SAFETY: copy_rows checked every row against the lock. Padding may be uninitialized.
            unsafe { std::ptr::copy_nonoverlapping(base.add(offset), line.as_mut_ptr(), line.len()) };
        })
}

// ============================================================================
// Capability / availability probes
// ============================================================================

/// Whether decoding a local video file is supported on this PC (Windows only).
pub fn video_file_supported() -> bool {
    #[cfg(windows)]
    {
        crate::platform::h264::media_foundation_available()
    }
    #[cfg(not(windows))]
    {
        false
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
// Video file source (Windows Media Foundation)
// ============================================================================

/// Decodes `path` in a loop and invokes `on_frame(width, height, fps, time_us, bgrx)`
/// until `stop` is signaled or an unrecoverable error occurs.
#[cfg(windows)]
pub fn run_video_file(
    path: &Path,
    stop: &StopSignal,
    target_dims: impl Fn() -> (u32, u32),
    mut on_frame: impl FnMut(u32, u32, u32, u64, &[u8]),
) -> Result<(), String> {
    use windows::{
        Win32::{
            Media::MediaFoundation::{
                IMF2DBuffer2, IMFAttributes, IMFMediaType, IMFSample, IMFSourceReader, MF_MT_DEFAULT_STRIDE,
                MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
                MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
                MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
                MF_SOURCE_READERF_ENDOFSTREAM, MF2DBuffer_LockFlags_Read, MFCreateAttributes,
                MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Video, MFVideoFormat_RGB32,
            },
            System::Com::StructuredStorage::PROPVARIANT,
        },
        core::{GUID, HSTRING, Interface},
    };

    if !path.is_file() {
        return Err(crate::i18n::tr!("Webcam", "The selected video file couldn't be found."));
    }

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
        if !video_dimensions(width, height) {
            return Err("unsupported video dimensions".into());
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
            fmt = unsafe { read_format(&reader) }.map_err(|e| {
                tracing::warn!(error = %e, "video format change failed");
                crate::i18n::tr!("Webcam", "Stopped reading the video file.")
            })?;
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
                (reader, fmt) = unsafe { open_reader(path)? };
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
        match frame_due(origin, target_offset, now) {
            Some(due) => {
                if due > now && sleep_interruptible(stop, due - now) {
                    break;
                }
            }
            // A stamp far ahead (a damaged file): shown now, timed from here on.
            None => {
                pass_start = Some(now);
                first_ts_hns = Some(ts_hns);
            }
        }
        if stop.is_stopped() {
            break;
        }

        // SAFETY: buffer is locked, copied immediately, and unlocked before continuing.
        let copied = unsafe {
            let Ok(buffer) = sample.ConvertToContiguousBuffer() else {
                continue;
            };
            if let Ok(two_d) = buffer.cast::<IMF2DBuffer2>() {
                let mut scan0 = std::ptr::null_mut();
                let mut base = std::ptr::null_mut();
                let mut pitch = 0i32;
                let mut len = 0u32;
                if two_d
                    .Lock2DSize(MF2DBuffer_LockFlags_Read, &mut scan0, &mut pitch, &mut base, &mut len)
                    .is_err()
                {
                    continue;
                }
                let offset = (scan0 as usize).checked_sub(base as usize).and_then(|scan| {
                    row_start(len as usize, scan, pitch, fmt.width as usize * 4, fmt.height as usize)
                });
                let copied = !base.is_null()
                    && offset.is_some_and(|start| {
                        copy_locked(
                            base.add(start),
                            len as usize - start,
                            fmt.width,
                            fmt.height,
                            pitch,
                            &mut raw_bgrx,
                        )
                    });
                let _ = two_d.Unlock2D();
                copied
            } else {
                let mut ptr = std::ptr::null_mut();
                let mut len = 0u32;
                if buffer.Lock(&mut ptr, None, Some(&mut len)).is_ok() {
                    let copied =
                        copy_locked(ptr, len as usize, fmt.width, fmt.height, fmt.stride, &mut raw_bgrx);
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
            if capture.capture_until(crop, dst_w, dst_h, &mut bgrx, || stop.is_stopped()) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jump_in_a_video_files_stamps_is_not_waited_for() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(frame_due(now, ms(33), now), Some(now + ms(33)));
        assert_eq!(frame_due(now - ms(500), ms(400), now), Some(now - ms(100)), "late: shown at once");
        assert_eq!(frame_due(now, Duration::from_secs(11), now), None);
        assert_eq!(frame_due(now, Duration::from_micros(i64::MAX as u64 / 10), now), None);
        assert_eq!(frame_due(now, Duration::MAX, now), None);
    }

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

    fn copy_strided_bgrx(src: &[u8], width: u32, height: u32, stride: i32, dst: &mut Vec<u8>) -> bool {
        copy_rows(src.len(), width, height, stride, dst, |offset, line| {
            line.copy_from_slice(&src[offset..offset + line.len()]);
        })
    }

    #[test]
    fn video_rows_must_fit_the_locked_extent_in_both_directions() {
        assert!(video_dimensions(7680, 4320));
        assert!(!video_dimensions(16384, 16384));
        assert!(!video_dimensions(u32::MAX, 1));
        assert_eq!(row_start(24, 4, 12, 8, 2), Some(4));
        assert_eq!(row_start(24, 16, -12, 8, 2), Some(4));
        assert_eq!(row_start(23, 16, -12, 8, 2), None);
        assert_eq!(row_start(24, 11, -12, 8, 2), None);
        assert_eq!(row_start(24, 4, 12, 8, 3), None);
        assert!(!copy_rows(u32::MAX as usize, 1, 2, i32::MIN, &mut Vec::new(), |_, _| panic!()));
        assert_eq!(row_start(24, usize::MAX, 12, 8, 2), None);
        assert!(!copy_strided_bgrx(&[0; 19], 2, 2, -12, &mut Vec::new()));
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
}
