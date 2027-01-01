// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! DirectShow capture source for Windows without MFCreateVirtualCamera.
#![allow(unsafe_code)]

use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr, slice,
    time::{Duration, Instant},
};

use windows::core::{GUID, HRESULT, IUnknown, Interface};

use crate::{LOCAL_MAPPING_NAME, SharedFrameMapping, in_use::CameraBeat, shm::render_idle_bgrx};

pub const CLSID: GUID = GUID::from_u128(0x483a6120_0ace_461f_934a_7b0b625ad889);
pub const CLSID_STR: &str = "{483A6120-0ACE-461F-934A-7B0B625AD889}";
pub const VIDEO_INPUT_CATEGORY: &str = "{860BB310-5D01-11D0-BD3B-00A0C911CE86}";

unsafe extern "C" {
    fn nectarlink_directshow_create(
        clsid: *const GUID,
        reader: *mut c_void,
        destroy: unsafe extern "C" fn(*mut c_void),
        read: unsafe extern "C" fn(*mut c_void, *mut u8, i32, i32),
        filter: *mut *mut c_void,
    ) -> HRESULT;
    fn nectarlink_directshow_busy() -> bool;
    fn nectarlink_directshow_register(clsid: *const GUID, install: bool) -> HRESULT;
}

pub(crate) fn create_filter() -> windows::core::Result<IUnknown> {
    create_filter_with_reader(CaptureReader::default())
}

fn create_filter_with_reader(reader: CaptureReader) -> windows::core::Result<IUnknown> {
    let mut filter = ptr::null_mut();
    let reader = Box::into_raw(Box::new(reader)).cast();
    // The native helper owns the reader from this point. It returns one owned
    // IBaseFilter reference, with IUnknown at its base.
    unsafe {
        nectarlink_directshow_create(&CLSID, reader, destroy_reader, read_rgb24, &mut filter).ok()?;
        Ok(IUnknown::from_raw(filter))
    }
}

pub(crate) fn filter_in_use() -> bool {
    // This reads the DirectShow Base Classes' interlocked object count.
    unsafe { nectarlink_directshow_busy() }
}

/// Updates the system video-input category. The caller manages the class's
/// InprocServer32 registry key separately and must have administrator rights.
pub fn register_filter(install: bool) -> windows::core::Result<()> {
    // The native helper owns its COM initialization and temporary interfaces.
    unsafe { nectarlink_directshow_register(&CLSID, install).ok() }
}

struct CaptureReader {
    mapping: Option<SharedFrameMapping>,
    last_open: Option<Instant>,
    bgrx: Vec<u8>,
    /// The phone's name and whether it's starting, as the idle picture in `bgrx` says.
    idle: Option<(String, bool)>,
    still: StillPicture,
    beat: CameraBeat,
}

/// A picture that stays the same. Usually the phone's camera, or a window or a
/// screen shown as the webcam, just doesn't change. But this camera runs inside
/// the app that uses it, so it outlives NectarLink: when that crashed, its last
/// picture would stay in the meeting for good.
#[derive(Default)]
struct StillPicture {
    /// The picture's time, and since when it's the same.
    since: Option<(u64, Instant)>,
    looked: Option<Instant>,
    left_behind: bool,
}

impl StillPicture {
    /// How long a picture stays the same before anyone looks why.
    const STILL_FOR: Duration = Duration::from_secs(3);
    const LOOK_EVERY: Duration = Duration::from_secs(1);

    /// Whether the picture with the time `timestamp` was left behind; `gone`
    /// says whether the app that made it is.
    fn is_left_behind(&mut self, timestamp: u64, now: Instant, gone: impl FnOnce() -> bool) -> bool {
        let since = match self.since {
            Some((time, since)) if time == timestamp => since,
            _ => {
                *self = Self { since: Some((timestamp, now)), ..Self::default() };
                now
            }
        };
        if now.duration_since(since) >= Self::STILL_FOR
            && self.looked.is_none_or(|at| now.duration_since(at) >= Self::LOOK_EVERY)
        {
            self.looked = Some(now);
            self.left_behind = gone();
        }
        self.left_behind
    }
}

impl Default for CaptureReader {
    fn default() -> Self {
        Self {
            mapping: None,
            last_open: None,
            bgrx: Vec::new(),
            idle: None,
            still: StillPicture::default(),
            beat: CameraBeat::for_session(),
        }
    }
}

impl CaptureReader {
    fn read_rgb24(&mut self, width: u32, height: u32, output: &mut [u8]) {
        self.beat.frame_taken();
        if self.mapping.is_none()
            && self.last_open.is_none_or(|last| last.elapsed() >= Duration::from_secs(1))
        {
            self.last_open = Some(Instant::now());
            self.mapping = SharedFrameMapping::open_existing(LOCAL_MAPPING_NAME).ok();
        }

        let frame_bytes = (width * height * 4) as usize;
        if self.bgrx.len() != frame_bytes {
            self.bgrx.resize(frame_bytes, 0);
            self.idle = None;
        }
        let live =
            self.mapping.as_ref().and_then(|mapping| mapping.read_live_bgrx(width, height, &mut self.bgrx));
        let left_behind = match (&self.mapping, live) {
            (Some(mapping), Some(timestamp)) => {
                self.still.is_left_behind(timestamp, Instant::now(), || mapping.writer_is_gone())
            }
            _ => false,
        };
        if live.is_some() {
            // It's in `bgrx` now, over any idle picture.
            self.idle = None;
        }
        if live.is_none() || left_behind {
            let idle = self.mapping.as_ref().map(|m| (m.load_phone_name(), m.starting())).unwrap_or_default();
            if self.idle.as_ref() != Some(&idle) {
                render_idle_bgrx(&mut self.bgrx, width, height, &idle.0, idle.1);
                self.idle = Some(idle);
            }
        }

        // DirectShow RGB24 is a bottom-up DIB and each pixel is stored as BGR.
        // Both advertised widths are multiples of four, so rows need no padding.
        let width = width as usize;
        for (src, dst) in self.bgrx.chunks_exact(width * 4).rev().zip(output.chunks_exact_mut(width * 3)) {
            let (pixels, _) = src.as_chunks::<4>();
            let (bgr_pixels, _) = dst.as_chunks_mut::<3>();
            for (&[blue, green, red, _], output_pixel) in pixels.iter().zip(bgr_pixels) {
                *output_pixel = [blue, green, red];
            }
        }
    }
}

// Both callbacks run inside the camera client's process (Zoom, OBS and so on),
// where a panic unwinding out of `extern "C"` would end that app. They catch it
// instead.

unsafe extern "C" fn destroy_reader(reader: *mut c_void) {
    // The pin owns the pointer and destroys it after its streaming thread exits.
    let reader = unsafe { Box::from_raw(reader.cast::<CaptureReader>()) };
    let _ = catch_unwind(AssertUnwindSafe(move || drop(reader)));
}

unsafe extern "C" fn read_rgb24(reader: *mut c_void, output: *mut u8, width: i32, height: i32) {
    // The pin validates the media type and sample size before passing an
    // exclusive reader reference and the allocator's writable sample buffer.
    let len = (width * height * 3) as usize;
    let output = unsafe { slice::from_raw_parts_mut(output, len) };
    let reader = unsafe { &mut *reader.cast::<CaptureReader>() };
    fill_frame(reader, width as u32, height as u32, output);
}

/// Writes the next frame into `output`, or a black one if reading it panics.
fn fill_frame(reader: &mut CaptureReader, width: u32, height: u32, output: &mut [u8]) {
    if !guarded_frame(output, |output| reader.read_rgb24(width, height, output)) {
        // Start over on the next frame rather than trust what was half-updated.
        *reader = CaptureReader::default();
    }
}

/// Runs `read` on `output`; if it panics, blacks `output` out and returns false.
fn guarded_frame(output: &mut [u8], read: impl FnOnce(&mut [u8])) -> bool {
    let ok = catch_unwind(AssertUnwindSafe(|| read(&mut *output))).is_ok();
    if !ok {
        output.fill(0);
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::in_use::{CameraWatch, Woke};
    use windows::{
        Win32::{
            Foundation::S_OK,
            Media::{
                DirectShow::{
                    IAMStreamConfig, IBaseFilter, ICaptureGraphBuilder2, IGraphBuilder, IMediaControl,
                    VIDEO_STREAM_CONFIG_CAPS,
                },
                MediaFoundation::{
                    AM_MEDIA_TYPE, CLSID_CaptureGraphBuilder2, CLSID_FilterGraph, MEDIASUBTYPE_Avi,
                    MEDIATYPE_Video, PIN_CATEGORY_CAPTURE, VIDEOINFOHEADER,
                },
            },
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
                CoUninitialize,
            },
        },
        core::{HSTRING, w},
    };

    #[test]
    fn a_still_picture_goes_only_once_its_app_is_gone() {
        let mut still = StillPicture::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(!still.is_left_behind(7, at(0), || true), "it only just came");
        assert!(!still.is_left_behind(7, at(2_900), || true));
        // A window that doesn't change, with the app running.
        assert!(!still.is_left_behind(7, at(3_000), || false));
        assert!(!still.is_left_behind(7, at(3_500), || panic!("looked a moment ago")));
        assert!(still.is_left_behind(7, at(4_000), || true));
        assert!(still.is_left_behind(7, at(4_500), || panic!("looked a moment ago")), "it stays away");
        // The app is back with a new picture.
        assert!(!still.is_left_behind(8, at(4_600), || true));
    }

    #[test]
    fn a_panicking_read_writes_a_black_frame() {
        let mut output = vec![0x7f; 8 * 4 * 3];
        let ok = guarded_frame(&mut output, |output| {
            output[0] = 0xff;
            panic!("reading the frame failed");
        });
        assert!(!ok);
        assert!(output.iter().all(|&b| b == 0));

        // A read that works leaves its frame alone.
        let ok = guarded_frame(&mut output, |output| output.fill(0x42));
        assert!(ok);
        assert!(output.iter().all(|&b| b == 0x42));
    }

    #[test]
    fn a_client_may_ask_for_another_frame_rate() {
        // Chromium-based apps (Chrome, Edge, Discord, Teams) ask for the lower of
        // the page's frame rate and the one offered, as 10^7 / fps in a float,
        // and give up on the camera when the pin refuses it.
        let chromium = |fps: f32| (10_000_000.0 / fps) as i64;
        assert_eq!(chromium(10_000_000.0 / 333_333.0), 333_333);

        let source: IBaseFilter =
            create_filter_with_reader(CaptureReader::default()).unwrap().cast().unwrap();
        unsafe {
            let mut pins = [None];
            source.EnumPins().unwrap().Next(&mut pins, None).ok().unwrap();
            let pin = pins[0].take().unwrap();
            let config: IAMStreamConfig = pin.cast().unwrap();
            let mut media: *mut AM_MEDIA_TYPE = ptr::null_mut();
            let mut caps = VIDEO_STREAM_CONFIG_CAPS::default();
            config.GetStreamCaps(0, &mut media, (&raw mut caps).cast()).unwrap();
            let video = (*media).pbFormat.cast::<VIDEOINFOHEADER>();
            let asked = [30.0, 29.97, 24.0, 15.0].map(chromium);
            for interval in asked.into_iter().chain([333_332, 0]) {
                (*video).AvgTimePerFrame = interval;
                assert_eq!(pin.QueryAccept(media), S_OK, "{interval}");
                assert!(config.SetFormat(media).is_ok(), "{interval}");
            }
            (*video).AvgTimePerFrame = -1;
            assert!(config.SetFormat(media).is_err());
            assert!(config.SetFormat(ptr::null()).is_ok());
            CoTaskMemFree(Some((*media).pbFormat.cast_const().cast()));
            CoTaskMemFree(Some(media.cast_const().cast()));
        }
    }

    #[test]
    fn directshow_graph_captures_frames_from_shared_memory() {
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe { CoUninitialize() };
            }
        }
        struct Output(std::path::PathBuf);
        impl Drop for Output {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        let process = std::process::id();
        let name = format!(r"Local\NectarLinkDirectShowTest_{process}");
        let publisher = SharedFrameMapping::open_or_create(&name).unwrap();
        let reader = CaptureReader {
            mapping: Some(SharedFrameMapping::open_existing(&name).unwrap()),
            // Not this session's own event: a running NectarLink would hear it.
            beat: CameraBeat::named(format!("{name}_InUse")),
            ..CaptureReader::default()
        };
        let (width, height) = (1280, 720);
        let top = [29, 47, 123, 255];
        let bottom = [91, 157, 213, 255];
        let mut frame = top.repeat((width * height / 2) as usize);
        frame.extend(bottom.repeat((width * height / 2) as usize));
        publisher.write_frame("Test phone", width, height, 1, &frame, false);
        let watch = CameraWatch::named(&format!("{name}_InUse"), None).unwrap();

        let output = Output(std::env::temp_dir().join(format!("nectarlink-directshow-{process}.avi")));
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            let _apartment = Apartment;
            let source: IBaseFilter = create_filter_with_reader(reader).unwrap().cast().unwrap();
            let graph: IGraphBuilder =
                CoCreateInstance(&CLSID_FilterGraph, None, CLSCTX_INPROC_SERVER).unwrap();
            let capture: ICaptureGraphBuilder2 =
                CoCreateInstance(&CLSID_CaptureGraphBuilder2, None, CLSCTX_INPROC_SERVER).unwrap();
            capture.SetFiltergraph(&graph).unwrap();
            graph.AddFilter(&source, w!("NectarLink Webcam Test")).unwrap();
            // Added and asked what it offers, as when an app lists the cameras.
            assert_eq!(watch.wait(Some(Duration::ZERO)), Woke::Look);
            let path = HSTRING::from(output.0.as_os_str());
            let mut mux = None;
            capture.SetOutputFileName(&MEDIASUBTYPE_Avi, &path, &mut mux, None).unwrap();
            capture
                .RenderStream(
                    Some(&PIN_CATEGORY_CAPTURE),
                    &MEDIATYPE_Video,
                    &source,
                    None::<&IBaseFilter>,
                    &mux.unwrap(),
                )
                .unwrap();
            let control: IMediaControl = graph.cast().unwrap();
            control.Run().unwrap();
            let timeout = Instant::now() + Duration::from_secs(5);
            while Instant::now() < timeout {
                if std::fs::metadata(&output.0).is_ok_and(|info| info.len() >= (width * height * 3) as u64) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            control.Stop().unwrap();
        }
        assert_eq!(watch.wait(Some(Duration::ZERO)), Woke::InUse);
        let avi = std::fs::read(&output.0).unwrap();
        assert_eq!(&avi[..4], b"RIFF");
        let pixels = bottom[..3].repeat(8);
        let frame_start = avi.windows(pixels.len()).position(|chunk| chunk == pixels).unwrap();
        let top_row = frame_start + (width * (height - 1) * 3) as usize;
        assert_eq!(&avi[top_row..top_row + 3], &top[..3]);
    }
}
