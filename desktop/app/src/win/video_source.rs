// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Videos from the phone on Windows: Media Foundation opens and decodes the
//! file, which it reads through [`FileStream`], and the pictures go to the
//! viewer's `VideoView`. How a picture is turned and HDR are ours
//! (`video_file`, `video_shader`): what Windows does about either isn't said
//! anywhere.

#![allow(unsafe_code)]

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{Sender, channel},
    },
    time::Duration,
};

use nectarlink_desktop_logic::{
    video_colors::{Converter, PictureColors, Planes, fitted},
    video_file::{self, Codec, Look, Problem, Transfer},
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, E_NOTIMPL, E_POINTER},
        Graphics::{
            Direct3D11::{
                D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0, D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
                D3D11_DECODER_PROFILE_HEVC_VLD_MAIN, D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10, ID3D11Device,
                ID3D11VideoDevice,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_NV12, DXGI_FORMAT_P010},
                DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
                DXGI_ERROR_DRIVER_INTERNAL_ERROR,
            },
        },
        Media::MediaFoundation::{
            IMF2DBuffer2, IMFAsyncCallback, IMFAsyncResult, IMFAttributes, IMFByteStream, IMFByteStream_Impl,
            IMFDXGIDeviceManager, IMFMediaType, IMFSample, IMFSourceReader, MF_E_DXGI_DEVICE_NOT_INITIALIZED,
            MF_E_DXGI_NEW_VIDEO_DEVICE, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS,
            MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
            MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE, MF_MT_TRANSFER_FUNCTION,
            MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_YUV_MATRIX, MF_PD_DURATION,
            MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_ALL_STREAMS,
            MF_SOURCE_READER_D3D_MANAGER, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
            MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
            MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
            MF_SOURCE_READERF_ERROR, MF2DBuffer_LockFlags_Read, MFAudioFormat_PCM, MFBYTESTREAM_IS_READABLE,
            MFBYTESTREAM_IS_SEEKABLE, MFBYTESTREAM_SEEK_ORIGIN, MFCreateAsyncResult, MFCreateAttributes,
            MFCreateMediaType, MFCreateSourceReaderFromByteStream, MFInvokeCallback, MFMediaType_Audio,
            MFMediaType_Video, MFNominalRange_0_255, MFVideoArea, MFVideoFormat_NV12, MFVideoFormat_P010,
            MFVideoTransFunc_2084, MFVideoTransFunc_HLG, MFVideoTransferMatrix_BT601, msoBegin,
        },
        Media::{timeBeginPeriod, timeEndPeriod},
        System::{
            Com::StructuredStorage::PROPVARIANT,
            Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState},
        },
    },
    core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref},
};

use super::{
    audio_out,
    gpu_video::GpuVideoPublisher,
    h264::{ensure_mf_started, gpu_device_manager, gpu_surface, video_adapters},
};
use crate::{
    bridge::native::ffi,
    video_player::{
        Control, Facts, Failure, Report,
        engine::{Engine, Outside, Screen, Source, Speaker},
        reader::VideoFile,
    },
};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const SOUND: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

/// How much of a finished read arrived, in its result's attributes.
const READ_BYTES: GUID = GUID::from_u128(0x6e1f_2a54_90c1_4b0e_9b61_5d2f_0c3a_7711);

/// The longest side of a picture drawn by the graphics card, and by the
/// processor.
const MOST_ON_GPU: u32 = 3840;
const MOST_ON_CPU: u32 = 1920;

/// Plays `file` from `from_us` in the views of `stream`.
pub(crate) fn play(
    file: VideoFile,
    stream: String,
    from_us: i64,
    volume: f32,
    report: Box<dyn Fn(Report) + Send>,
) -> std::io::Result<Box<dyn Control>> {
    let outside = Outside {
        speaker: Box::new(|rate, channels| match audio_out::Player::start_own(rate, channels) {
            Ok(player) => Some(Box::new(Speakers(player))),
            Err(e) => {
                tracing::warn!(error = %e, "a video plays without sound");
                None
            }
        }),
        // What the player gathers first, and the sound card's own buffer.
        sound_delay: Duration::from_millis(u64::from(crate::settings::phone_sound_buffer_ms()) + 40),
        has_enough: Box::new({
            let file = file.clone();
            move || file.has_enough()
        }),
        keep_awake: Box::new(|awake| {
            // Pictures at 60 a second are 17 ms apart, and waits end up to 16 ms late without
            // this. Only while it plays; the calls come in pairs.
            // SAFETY: takes a number only.
            unsafe {
                if awake {
                    timeBeginPeriod(1)
                } else {
                    timeEndPeriod(1)
                };
            }
            keep_screen_on(awake);
        }),
        report,
    };
    let engine = Engine::start(
        move || VideoSource::open(file),
        move || Viewer::new(stream),
        outside,
        from_us,
        volume,
    )?;
    Ok(Box::new(engine))
}

/// Keeps the screen and the PC on, or not, for as long as the calling thread runs.
fn keep_screen_on(on: bool) {
    let needs = if on { ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { Default::default() };
    // SAFETY: takes flags only, for the calling thread; it ends with it.
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | needs) };
}

/// What keeps the screen on (`crate::screen_on`), on the thread that calls it.
pub fn screen_keeper(_why: &'static str) -> impl FnMut(bool) {
    keep_screen_on
}

struct Speakers(audio_out::Player);

impl Speaker for Speakers {
    fn play(&self, pcm: Vec<u8>) {
        // With this PC muted for Phone as speaker, the capture leaves out
        // NectarLink's own sound: the video is heard here instead.
        crate::pc_mute::playing_here(&pcm);
        self.0.push(pcm);
    }
}

// ---- The file, as Media Foundation reads one ----

/// A read Media Foundation waits for.
struct Job {
    to: *mut u8,
    len: usize,
    from: u64,
    result: IMFAsyncResult,
    count: IMFAttributes,
}

// SAFETY: the buffer is Media Foundation's and stays until the read is ended,
// after the callback; results and attributes are free-threaded objects.
unsafe impl Send for Job {}

#[windows::core::implement(IMFByteStream)]
struct FileStream {
    file: VideoFile,
    size: u64,
    at: Arc<AtomicU64>,
    /// To the thread that does the reads, which ends with this.
    jobs: Sender<Job>,
}

impl FileStream {
    fn open(file: VideoFile, size: u64) -> std::io::Result<IMFByteStream> {
        let (jobs, waiting) = channel::<Job>();
        let at = Arc::new(AtomicU64::new(0));
        let (reads, place) = (file.clone(), at.clone());
        std::thread::Builder::new().name("video-file".into()).spawn(move || {
            let _ = ensure_mf_started();
            for job in waiting {
                // SAFETY: see `Job`.
                let read = unsafe { read_into(&reads, job.from, job.to, job.len) };
                // SAFETY: plain calls on live objects.
                unsafe {
                    match read {
                        Ok(read) => {
                            place.store(job.from + u64::from(read), Ordering::SeqCst);
                            let _ = job.count.SetUINT32(&READ_BYTES, read);
                        }
                        Err(e) => {
                            let _ = job.result.SetStatus(e.code());
                        }
                    }
                    let _ = MFInvokeCallback(&job.result);
                }
            }
        })?;
        Ok(FileStream { file, size, at, jobs }.into())
    }
}

/// Reads up to `len` bytes at `from` into `to`.
///
/// SAFETY: `to` is writable for `len` bytes.
unsafe fn read_into(file: &VideoFile, from: u64, to: *mut u8, len: usize) -> windows::core::Result<u32> {
    if len == 0 {
        return Ok(0);
    }
    if to.is_null() {
        return Err(E_POINTER.into());
    }
    // SAFETY: the caller's; filled first, as it may be fresh memory.
    let buf = unsafe {
        to.write_bytes(0, len);
        std::slice::from_raw_parts_mut(to, len)
    };
    file.read(from, buf).map(|read| read as u32).map_err(|_| E_FAIL.into())
}

impl IMFByteStream_Impl for FileStream_Impl {
    fn GetCapabilities(&self) -> windows::core::Result<u32> {
        Ok(MFBYTESTREAM_IS_READABLE | MFBYTESTREAM_IS_SEEKABLE)
    }

    fn GetLength(&self) -> windows::core::Result<u64> {
        Ok(self.size)
    }

    fn SetLength(&self, _: u64) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetCurrentPosition(&self) -> windows::core::Result<u64> {
        Ok(self.at.load(Ordering::SeqCst))
    }

    fn SetCurrentPosition(&self, to: u64) -> windows::core::Result<()> {
        self.at.store(to, Ordering::SeqCst);
        Ok(())
    }

    fn IsEndOfStream(&self) -> windows::core::Result<BOOL> {
        Ok((self.at.load(Ordering::SeqCst) >= self.size).into())
    }

    fn Read(&self, to: *mut u8, len: u32, count: *mut u32) -> windows::core::Result<()> {
        let from = self.at.load(Ordering::SeqCst);
        // SAFETY: the caller's buffer and count, as the interface has it.
        unsafe {
            let read = read_into(&self.file, from, to, len as usize)?;
            self.at.store(from + u64::from(read), Ordering::SeqCst);
            if !count.is_null() {
                *count = read;
            }
        }
        Ok(())
    }

    fn BeginRead(
        &self,
        to: *mut u8,
        len: u32,
        callback: Ref<IMFAsyncCallback>,
        state: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        let mut count = None;
        // SAFETY: plain object creation with owned values.
        let (result, count) = unsafe {
            MFCreateAttributes(&mut count, 1)?;
            let count: IMFAttributes = count.ok_or(E_FAIL)?;
            (MFCreateAsyncResult(&count, callback.ok()?, state.as_ref())?, count)
        };
        let from = self.at.load(Ordering::SeqCst);
        self.jobs.send(Job { to, len: len as usize, from, result, count }).map_err(|_| E_FAIL.into())
    }

    fn EndRead(&self, result: Ref<IMFAsyncResult>) -> windows::core::Result<u32> {
        // SAFETY: plain calls on the result this stream made.
        unsafe {
            let result = result.ok()?;
            result.GetStatus()?;
            result.GetObject()?.cast::<IMFAttributes>()?.GetUINT32(&READ_BYTES)
        }
    }

    fn Write(&self, _: *const u8, _: u32) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn BeginWrite(
        &self,
        _: *const u8,
        _: u32,
        _: Ref<IMFAsyncCallback>,
        _: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EndWrite(&self, _: Ref<IMFAsyncResult>) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn Seek(&self, origin: MFBYTESTREAM_SEEK_ORIGIN, by: i64, _: u32) -> windows::core::Result<u64> {
        let base = if origin == msoBegin { 0 } else { self.at.load(Ordering::SeqCst) };
        let to = base.checked_add_signed(by).ok_or(E_INVALIDARG)?;
        self.at.store(to, Ordering::SeqCst);
        Ok(to)
    }

    fn Flush(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn Close(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

// ---- What's in it ----

/// The form decoded pictures come in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shape {
    /// The part with the picture in it, and the rows there are in memory.
    width: u32,
    height: u32,
    rows: u32,
    colors: PictureColors,
    /// 10 bits a color (P010), not 8 (NV12).
    wide: bool,
}

/// A decoded picture, in the decoder's own memory.
pub(crate) struct Picture {
    sample: IMFSample,
    shape: Shape,
}

// SAFETY: Media Foundation samples and their buffers are free-threaded, and
// one thread at a time has the picture.
unsafe impl Send for Picture {}

pub(crate) struct VideoSource {
    file: VideoFile,
    reader: IMFSourceReader,
    /// The graphics card it decodes on; `None` on the processor.
    card: Option<IMFDXGIDeviceManager>,
    look: Option<Look>,
    shape: Option<Shape>,
    /// Samples a second and channels, as the decoder gives them.
    sound: Option<(u32, u16)>,
    /// The first piece of it, decoded while it was opened.
    first_sound: Option<(i64, IMFSample)>,
    duration_us: i64,
}

impl VideoSource {
    fn open(file: VideoFile) -> Result<VideoSource, Failure> {
        ensure_mf_started().map_err(|e| {
            tracing::warn!(error = %e, "no media components to play a video with");
            Failure::CantPlay
        })?;
        let size = file.size()?;
        let look = match video_file::look(&mut file.clone()) {
            Ok(look) => look,
            Err(Problem::Io(_)) => return Err(file.failure().unwrap_or(Failure::Closed)),
            // Windows may know the format all the same.
            Err(e) => {
                tracing::debug!(error = %e, "the video says nothing about its pictures");
                None
            }
        };
        // Decoding on a graphics card, the next one, then the processor.
        let cards = video_adapters().unwrap_or_default();
        let managers = cards.iter().filter_map(|card| {
            let look = look?;
            let wide = look.depth > 8;
            let profile = match (look.codec, wide) {
                (Codec::H264, false) => D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
                (Codec::Hevc, false) => D3D11_DECODER_PROFILE_HEVC_VLD_MAIN,
                (Codec::Hevc, true) => D3D11_DECODER_PROFILE_HEVC_VLD_MAIN10,
                (Codec::Av1, _) => D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0,
                _ => return None,
            };
            gpu_device_manager(card, profile, if wide { DXGI_FORMAT_P010 } else { DXGI_FORMAT_NV12 }).ok()
        });
        let mut last = Failure::CantPlay;
        for manager in managers.map(Some).chain([None]) {
            match Self::open_on(&file, size, look, manager.as_ref()) {
                Ok(source) => {
                    tracing::info!(
                        gpu = manager.is_some(),
                        look = ?source.look,
                        shape = ?source.shape,
                        sound = ?source.sound,
                        "playing a phone's video"
                    );
                    file.set_duration(source.duration_us as f64 / 1_000_000.0);
                    return Ok(source);
                }
                Err(Failure::NoDecoder) if look.is_some_and(|look| look.codec == Codec::Hevc) => {
                    last = Failure::NoHevc;
                }
                Err(failure) => last = failure,
            }
            if let Some(failure) = file.failure() {
                return Err(failure);
            }
        }
        Err(last)
    }

    fn open_on(
        file: &VideoFile,
        size: u64,
        look: Option<Look>,
        manager: Option<&IMFDXGIDeviceManager>,
    ) -> Result<VideoSource, Failure> {
        let why = |e: windows::core::Error, failure| {
            tracing::info!(error = %e, gpu = manager.is_some(), "a video can't be opened this way");
            file.failure().unwrap_or(failure)
        };
        let stream = FileStream::open(file.clone(), size).map_err(|_| Failure::CantPlay)?;
        // SAFETY: plain Media Foundation calls with owned values.
        let reader = unsafe {
            (|| {
                let mut options = None;
                MFCreateAttributes(&mut options, 2)?;
                let options: IMFAttributes = options.ok_or(E_FAIL)?;
                if let Some(manager) = manager {
                    options.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, manager)?;
                    options.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
                }
                let reader = MFCreateSourceReaderFromByteStream(&stream, &options)?;
                reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
                windows::core::Result::Ok(reader)
            })()
        }
        .map_err(|e| why(e, Failure::CantPlay))?;
        let mut source = VideoSource {
            file: file.clone(),
            reader,
            card: manager.cloned(),
            look,
            shape: None,
            sound: None,
            first_sound: None,
            duration_us: 0,
        };
        // SAFETY: as above.
        unsafe {
            if source.reader.GetNativeMediaType(VIDEO, 0).is_ok() {
                source.choose_pictures().map_err(|e| why(e, Failure::NoDecoder))?;
            }
            if source.reader.GetNativeMediaType(SOUND, 0).is_ok() {
                source.choose_sound().map_err(|e| why(e, Failure::CantPlay))?;
                // What the decoder says of its sound is certain once some came out.
                source.first_sound = source.next(SOUND)?;
            }
            if source.shape.is_none() && source.sound.is_none() {
                return Err(Failure::CantPlay);
            }
            let length = source
                .reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .and_then(|length| u64::try_from(&length))
                .unwrap_or(0);
            source.duration_us = i64::try_from(length / 10).unwrap_or(i64::MAX);
        }
        Ok(source)
    }

    /// Asks for pictures as they come out of the decoder: 10 bits stay 10.
    ///
    /// SAFETY: Media Foundation runs.
    unsafe fn choose_pictures(&mut self) -> windows::core::Result<()> {
        let wide = self.look.is_some_and(|look| look.depth > 8);
        let choose = |subtype: GUID| unsafe {
            let wanted = MFCreateMediaType()?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
            self.reader.SetCurrentMediaType(VIDEO, None, &wanted)
        };
        if !wide || choose(MFVideoFormat_P010).is_err() {
            choose(MFVideoFormat_NV12)?;
        }
        unsafe {
            self.reader.SetStreamSelection(VIDEO, true)?;
            self.shape = Some(self.read_shape()?);
        }
        Ok(())
    }

    /// SAFETY: Media Foundation runs.
    unsafe fn read_shape(&self) -> windows::core::Result<Shape> {
        unsafe {
            let form: IMFMediaType = self.reader.GetCurrentMediaType(VIDEO)?;
            let size = form.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (coded_width, rows) = ((size >> 32) as u32, size as u32);
            // Decoders pad: 1080 rows come as 1088.
            let mut area = MFVideoArea::default();
            let bytes = std::slice::from_raw_parts_mut(
                std::ptr::from_mut(&mut area).cast::<u8>(),
                size_of::<MFVideoArea>(),
            );
            let cut = form.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None).is_ok();
            let part = |side: i32, whole: u32| match u32::try_from(side) {
                Ok(side) if cut && side > 0 && side <= whole => side,
                _ => whole,
            };
            let (width, height) = (part(area.Area.cx, coded_width), part(area.Area.cy, rows));
            if width == 0 || height == 0 {
                return Err(E_FAIL.into());
            }
            Ok(Shape {
                width,
                height,
                rows,
                colors: self.colors(&form),
                wide: form.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_P010,
            })
        }
    }

    /// The picture's colors: the file's word first, then the decoder's.
    ///
    /// SAFETY: `form` is a live media type.
    unsafe fn colors(&self, form: &IMFMediaType) -> PictureColors {
        let named = self.look.and_then(|look| look.colors);
        let says = |key: &GUID| unsafe { form.GetUINT32(key) }.ok().map(|v| v as i32);
        let transfer = match named {
            Some(colors) if colors.transfer != Transfer::Sdr => colors.transfer,
            _ => match says(&MF_MT_TRANSFER_FUNCTION) {
                Some(v) if v == MFVideoTransFunc_2084.0 => Transfer::Pq,
                Some(v) if v == MFVideoTransFunc_HLG.0 => Transfer::Hlg,
                _ => Transfer::Sdr,
            },
        };
        PictureColors {
            transfer,
            bt601: named.is_some_and(|colors| colors.bt601)
                || says(&MF_MT_YUV_MATRIX) == Some(MFVideoTransferMatrix_BT601.0),
            bt2020: transfer != Transfer::Sdr || named.is_some_and(|colors| colors.bt2020),
            full_range: named.is_some_and(|colors| colors.full_range)
                || says(&MF_MT_VIDEO_NOMINAL_RANGE) == Some(MFNominalRange_0_255.0),
        }
    }

    /// SAFETY: Media Foundation runs.
    unsafe fn choose_sound(&mut self) -> windows::core::Result<()> {
        unsafe {
            let wanted = MFCreateMediaType()?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            wanted.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            self.reader.SetCurrentMediaType(SOUND, None, &wanted)?;
            self.reader.SetStreamSelection(SOUND, true)?;
        }
        self.sound = Some(unsafe { self.read_sound_form()? });
        Ok(())
    }

    /// SAFETY: Media Foundation runs.
    unsafe fn read_sound_form(&self) -> windows::core::Result<(u32, u16)> {
        unsafe {
            let form = self.reader.GetCurrentMediaType(SOUND)?;
            let rate = form.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
            let channels = form.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?;
            match u16::try_from(channels) {
                Ok(channels @ 1..=8) if (8_000..=192_000).contains(&rate) => Ok((rate, channels)),
                _ => Err(E_FAIL.into()),
            }
        }
    }

    /// The next sample of `stream` and its time in microseconds.
    fn next(&mut self, stream: u32) -> Result<Option<(i64, IMFSample)>, Failure> {
        loop {
            let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
            // SAFETY: plain calls; the pointers are to locals that outlive them.
            let read = unsafe {
                self.reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))
            };
            let has = |flag: windows::Win32::Media::MediaFoundation::MF_SOURCE_READER_FLAG| {
                flags & flag.0 as u32 != 0
            };
            if read.is_err() || has(MF_SOURCE_READERF_ERROR) {
                let error = read.err();
                let failure = self.stopped(error.as_ref());
                tracing::warn!(?error, ?failure, "a video stopped decoding");
                return Err(failure);
            }
            if has(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) {
                // SAFETY: Media Foundation runs.
                let read = unsafe {
                    if stream == VIDEO {
                        self.read_shape().map(|shape| self.shape = Some(shape))
                    } else {
                        self.read_sound_form().map(|form| self.sound = Some(form))
                    }
                };
                if let Err(e) = read {
                    tracing::warn!(error = %e, "a video changed into something that can't be shown");
                    return Err(self.stopped(Some(&e)));
                }
            }
            if let Some(sample) = sample {
                return Ok(Some((time / 10, sample)));
            }
            if has(MF_SOURCE_READERF_ENDOFSTREAM) {
                return Ok(None);
            }
        }
    }

    /// Why Media Foundation can't go on, by its error where it gave one.
    fn stopped(&self, error: Option<&windows::core::Error>) -> Failure {
        if let Some(failure) = self.file.failure() {
            return failure;
        }
        // The decoder may put its own error over the card's, so the card is asked too.
        if error.is_some_and(|e| says_card_lost(e.code())) || self.card.as_ref().is_some_and(is_lost) {
            return Failure::CardLost;
        }
        Failure::CantPlay
    }
}

/// The errors Direct3D and Media Foundation have for a graphics card that was reset, hung, or
/// went away, as documented: a new device is needed, and the video itself is fine.
fn says_card_lost(code: HRESULT) -> bool {
    [
        DXGI_ERROR_DEVICE_REMOVED,
        DXGI_ERROR_DEVICE_RESET,
        DXGI_ERROR_DEVICE_HUNG,
        DXGI_ERROR_DRIVER_INTERNAL_ERROR,
        MF_E_DXGI_DEVICE_NOT_INITIALIZED,
        MF_E_DXGI_NEW_VIDEO_DEVICE,
    ]
    .contains(&code)
}

/// Whether the device `card` hands out no longer works.
fn is_lost(card: &IMFDXGIDeviceManager) -> bool {
    // SAFETY: plain calls on live objects; the device is an owned reference, and the handle is
    // given back.
    let state = unsafe {
        card.OpenDeviceHandle().and_then(|handle| {
            let mut device: Option<ID3D11VideoDevice> = None;
            let got =
                card.GetVideoService(handle, &ID3D11VideoDevice::IID, std::ptr::from_mut(&mut device).cast());
            let _ = card.CloseDeviceHandle(handle);
            got?;
            device.ok_or(E_FAIL)?.cast::<ID3D11Device>()?.GetDeviceRemovedReason()
        })
    };
    state.is_err_and(|e| says_card_lost(e.code()))
}

/// The samples of a piece of sound, as they are in memory.
fn pcm(sample: &IMFSample) -> windows::core::Result<Vec<i16>> {
    // SAFETY: the buffer is read while it's locked, within its length.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut data, mut length) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut data, None, Some(&mut length))?;
        let samples = if data.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(data, length as usize)
                .as_chunks::<2>()
                .0
                .iter()
                .map(|two| i16::from_le_bytes(*two))
                .collect()
        };
        buffer.Unlock()?;
        Ok(samples)
    }
}

/// More than two channels as left and right, in the order Windows has them: left, right,
/// center from three on (but for four), bass from six on, then those behind. Voices are in the
/// center, so it goes to both; the bass is left out.
fn stereo(samples: Vec<i16>, channels: u16) -> Vec<i16> {
    if channels <= 2 {
        return samples;
    }
    samples
        .chunks_exact(channels.into())
        .flat_map(|frame| {
            [0, 1].map(|side| {
                let behind = match frame.len() {
                    4 => 2,
                    3 | 5 => 3,
                    7 => 5,
                    _ => 4,
                };
                let share = |channel: usize| match channel {
                    0 | 1 => 10 * i32::from(channel == side),
                    _ if channel >= behind => 7 * i32::from((channel - behind) % 2 == side),
                    // The one behind in the middle, with seven.
                    2 | 4 => 7,
                    _ => 0,
                };
                let (sum, shares) = frame.iter().enumerate().fold((0, 0), |(sum, shares), (channel, v)| {
                    (sum + i32::from(*v) * share(channel), shares + share(channel))
                });
                (sum / shares) as i16
            })
        })
        .collect()
}

impl Source for VideoSource {
    type Picture = Picture;

    fn facts(&self) -> Facts {
        Facts {
            duration_us: self.duration_us,
            turns: self.look.map_or(0, |look| look.turns),
            size: self.shape.map(|shape| (shape.width, shape.height)),
            sound: self.sound.map(|(rate, channels)| (rate, channels.min(2))),
        }
    }

    fn picture(&mut self) -> Result<Option<(i64, Picture)>, Failure> {
        let next = self.next(VIDEO)?;
        let shape = self.shape.ok_or(Failure::CantPlay)?;
        Ok(next.map(|(at, sample)| (at, Picture { sample, shape })))
    }

    fn sound(&mut self) -> Result<Option<(i64, Vec<i16>)>, Failure> {
        let next = match self.first_sound.take() {
            Some(first) => Some(first),
            None => self.next(SOUND)?,
        };
        let Some((at, sample)) = next else { return Ok(None) };
        let (_, channels) = self.sound.ok_or(Failure::CantPlay)?;
        let samples = pcm(&sample).map_err(|e| {
            tracing::warn!(error = %e, "a video's sound can't be read");
            Failure::CantPlay
        })?;
        Ok(Some((at, stereo(samples, channels))))
    }

    fn seek(&mut self, to_us: i64) -> Result<(), Failure> {
        self.first_sound = None;
        // In 100-nanosecond units, by the file's own time.
        let to = PROPVARIANT::from(to_us.saturating_mul(10));
        // SAFETY: plain calls with owned values.
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &to) }.map_err(|e| {
            tracing::warn!(error = %e, "a video can't go to another place");
            self.stopped(Some(&e))
        })
    }
}

// ---- The viewer ----

/// Puts pictures in the `VideoView`s of a stream.
struct Viewer {
    stream: String,
    /// `None` once the graphics card can't hand pictures to the window.
    card: Option<GpuVideoPublisher>,
    converter: Converter,
}

/// Tries for a picture while the window still copies the one before.
const TRIES: usize = 5;

impl Viewer {
    fn new(stream: String) -> Viewer {
        let _ = ensure_mf_started();
        let mut card = GpuVideoPublisher::new();
        card.set_mutex_wait(10);
        Viewer { stream, card: Some(card), converter: Converter::default() }
    }

    /// Whether the picture went from the decoder to the window on the card.
    fn show_on_card(&mut self, picture: &Picture) -> windows::core::Result<bool> {
        let Some(card) = &mut self.card else { return Ok(false) };
        let Some((texture, index)) = gpu_surface(&picture.sample)? else { return Ok(false) };
        let shape = picture.shape;
        let size = (shape.width, shape.height);
        let (width, height) = fitted(size, MOST_ON_GPU);
        for _ in 0..TRIES {
            let published = if shape.wide || shape.colors.transfer != Transfer::Sdr {
                card.publish_shaded((&texture, index), size, (width, height), shape.colors)?
            } else {
                let colors = shape.colors;
                card.publish(&texture, index, size.0, size.1, width, height, colors.bt601, colors.full_range)?
            };
            if let Some(new) = published {
                return Ok(ffi::video_gpu_frame(&self.stream, new.width, new.height, new.epoch, new.handle));
            }
        }
        // The window is busy: the next picture will do.
        Ok(true)
    }
}

impl Screen<Picture> for Viewer {
    fn show(&mut self, picture: &Picture) {
        match self.show_on_card(picture) {
            Ok(true) => return,
            Ok(false) => {}
            Err(e) => tracing::warn!(error = %e, "a video goes through the processor"),
        }
        if self.card.is_some() && gpu_surface(&picture.sample).is_ok_and(|surface| surface.is_some()) {
            self.card = None;
        }
        match on_processor(&mut self.converter, picture) {
            Ok((width, height, rows)) => ffi::video_frame(&self.stream, width, height, &rows),
            Err(e) => tracing::warn!(error = %e, "a picture of a video can't be shown"),
        }
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        ffi::video_clear(&self.stream);
    }
}

/// The picture as rows of BGRX, at the size it's shown.
fn on_processor(converter: &mut Converter, picture: &Picture) -> windows::core::Result<(u32, u32, Vec<u8>)> {
    let shape = picture.shape;
    let (width, height) = fitted((shape.width, shape.height), MOST_ON_CPU);
    let mut convert = |bytes: &[u8], stride: usize, rows: usize| {
        let (luma, chroma) = bytes.split_at_checked(stride.checked_mul(rows)?)?;
        let planes = Planes {
            width: shape.width as usize,
            height: shape.height as usize,
            stride,
            luma,
            chroma,
            wide: shape.wide,
        };
        converter.bgrx(&planes, shape.colors, (width as usize, height as usize))
    };
    // SAFETY: the buffer is read while it's locked, within the length it says.
    let rows = unsafe {
        let buffer = picture.sample.ConvertToContiguousBuffer()?;
        if let Ok(flat) = buffer.cast::<IMF2DBuffer2>() {
            let (mut first, mut start) = (std::ptr::null_mut(), std::ptr::null_mut());
            let (mut pitch, mut length) = (0i32, 0u32);
            flat.Lock2DSize(MF2DBuffer_LockFlags_Read, &mut first, &mut pitch, &mut start, &mut length)?;
            let rows = usize::try_from(pitch).ok().filter(|stride| *stride > 0 && !start.is_null()).and_then(
                |stride| {
                    // Two thirds are brightness, the rest color.
                    let bytes = std::slice::from_raw_parts(start, length as usize);
                    convert(bytes, stride, length as usize / stride * 2 / 3)
                },
            );
            flat.Unlock2D()?;
            rows
        } else {
            let (mut data, mut length) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut data, None, Some(&mut length))?;
            let rows = (!data.is_null()).then_some(()).and_then(|()| {
                let bytes = std::slice::from_raw_parts(data, length as usize);
                let rows = shape.rows as usize;
                // Whole rows without gaps, as wide as the decoder made them.
                convert(bytes, (bytes.len() * 2 / 3).checked_div(rows)?, rows)
            });
            buffer.Unlock()?;
            rows
        }
    };
    rows.map(|rows| (width, height, rows)).ok_or_else(|| E_FAIL.into())
}

#[cfg(test)]
mod tests {
    use std::{sync::atomic::AtomicBool, time::Instant};

    use nectarlink_desktop_logic::video_colors::to_rgb;

    use super::*;
    use crate::video_player::{Phase, reader::tests::Phone};

    macro_rules! clip {
        ($name:literal) => {
            include_bytes!(concat!("../video_player/testdata/", $name)).to_vec()
        };
    }

    fn open(bytes: Vec<u8>) -> Result<VideoSource, Failure> {
        VideoSource::open(Phone::with(bytes).file())
    }

    /// Opens a clip in a format Windows may have no decoder for: HEVC's is
    /// an extension from the Store, missing on CI's machines. Without it, the
    /// clip must say so.
    fn open_hevc(name: &str, bytes: Vec<u8>) -> Option<VideoSource> {
        match open(bytes) {
            Ok(source) => Some(source),
            Err(failure) => {
                assert_eq!(failure, Failure::NoHevc, "{name}");
                eprintln!("{name}: this PC has no HEVC decoder");
                None
            }
        }
    }

    fn pictures(source: &mut VideoSource) -> Vec<(i64, Picture)> {
        std::iter::from_fn(|| source.picture().unwrap()).collect()
    }

    /// The color in the middle of a part of a picture, as red, green, blue.
    fn color(rows: &[u8], (width, height): (u32, u32), (x, y): (f32, f32)) -> [u8; 3] {
        let at = (y * height as f32) as usize * width as usize + (x * width as f32) as usize;
        [rows[at * 4 + 2], rows[at * 4 + 1], rows[at * 4]]
    }

    fn near(got: [u8; 3], want: [u8; 3], off: u8, what: &str) {
        assert!(
            got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= off),
            "{what}: {got:?} for {want:?}"
        );
    }

    /// The quarters of the portrait clips, as they're stored.
    fn quarters(picture: &Picture) {
        let (width, height, rows) = on_processor(&mut Converter::default(), picture).unwrap();
        assert_eq!((width, height), (320, 180));
        let at = |x, y| color(&rows, (width, height), (x, y));
        near(at(0.25, 0.25), [255, 0, 0], 12, "red at the top left");
        near(at(0.75, 0.25), [0, 128, 0], 12, "green at the top right");
        near(at(0.25, 0.75), [0, 0, 255], 12, "blue at the bottom left");
        near(at(0.75, 0.75), [255, 255, 255], 12, "white at the bottom right");
    }

    #[test]
    fn a_portrait_video_plays_and_says_how_its_turned() {
        // The second as an iPhone writes it: QuickTime, with spatial audio and metadata as tracks
        // Windows doesn't know.
        for clip in [clip!("portrait-h264.mp4"), clip!("iphone-h264.mov")] {
            let mut source = open(clip).unwrap();
            let facts = source.facts();
            assert_eq!((facts.turns, facts.size, facts.sound), (1, Some((320, 180)), Some((48_000, 2))));
            assert!((900_000..=1_100_000).contains(&facts.duration_us), "{facts:?}");
            let pictures = pictures(&mut source);
            assert_eq!(pictures.len(), 30);
            // With pictures that lean on later ones, still in the order shown.
            assert!(pictures.windows(2).all(|two| two[0].0 < two[1].0));
            quarters(&pictures[0].1);
            quarters(&pictures[29].1);
            let sound: usize = std::iter::from_fn(|| source.sound().unwrap()).map(|(_, pcm)| pcm.len()).sum();
            assert!((90_000..=102_000).contains(&sound), "about a second of it: {sound}");
        }
    }

    #[test]
    fn a_portrait_hevc_video_plays_where_windows_can() {
        let Some(mut source) = open_hevc("portrait", clip!("portrait-hevc.mp4")) else { return };
        assert_eq!((source.facts().turns, source.facts().size), (1, Some((320, 180))));
        let pictures = pictures(&mut source);
        assert_eq!(pictures.len(), 30);
        quarters(&pictures[0].1);
    }

    #[test]
    fn hdr_shows_as_sdr_where_windows_decodes_it() {
        for (name, bytes, transfer, white) in [
            ("hlg", clip!("hlg-hevc.mp4"), Transfer::Hlg, 721.0),
            ("pq", clip!("pq-hevc.mp4"), Transfer::Pq, 573.0),
            ("iphone", clip!("iphone-hlg.mov"), Transfer::Hlg, 721.0),
        ] {
            let Some(mut source) = open_hevc(name, bytes) else { continue };
            let shape = source.shape.unwrap();
            assert_eq!(
                (shape.colors.transfer, shape.colors.bt2020, shape.wide),
                (transfer, true, true),
                "{name}"
            );
            let (_, picture) = source.picture().unwrap().unwrap();
            let (width, height, rows) = on_processor(&mut Converter::default(), &picture).unwrap();
            for (x, code) in [(0.125, 64.0), (0.375, 397.0), (0.625, white), (0.875, 940.0)] {
                let want = to_rgb(code, 512.0, 512.0, shape.colors).map(|v| (v * 255.0).round() as u8);
                near(color(&rows, (width, height), (x, 0.5)), want, 10, &format!("{name} at {x}"));
            }
        }
    }

    #[test]
    fn it_goes_to_another_place_and_back() {
        let mut source = open(clip!("portrait-h264.mp4")).unwrap();
        for to in [700_000, 0, 400_000] {
            source.seek(to).unwrap();
            let (at, _) = source.picture().unwrap().unwrap();
            assert!(at <= to && to - at < 400_000, "asked for {to}, got {at}");
            let (at, _) = source.sound().unwrap().unwrap();
            assert!(at <= to + 50_000, "sound from {at} for {to}");
        }
        // Also after the end.
        assert!(!pictures(&mut source).is_empty());
        source.seek(0).unwrap();
        assert_eq!(source.picture().unwrap().unwrap().0, 0);
    }

    #[test]
    fn a_file_thats_no_video_or_cut_short_says_so() {
        let whole = clip!("portrait-h264.mp4");
        for bytes in [vec![7; 5000], whole[..whole.len() / 2].to_vec(), whole[..40].to_vec(), Vec::new()] {
            let failure = open(bytes).err().unwrap();
            assert!(matches!(failure, Failure::CantPlay | Failure::NoDecoder), "{failure:?}");
        }
    }

    /// No test can reset a graphics card, so this goes by the errors Windows documents for it.
    #[test]
    fn a_card_that_was_reset_isnt_taken_for_a_broken_video() {
        let phone = Phone::with(clip!("portrait-h264.mp4"));
        let source = VideoSource::open(phone.file()).unwrap();
        let stopped = |code: u32| source.stopped(Some(&HRESULT(code as i32).into()));
        for code in [0x887A_0005, 0x887A_0006, 0x887A_0007, 0x887A_0020, 0x8004_1000, 0x8004_1001] {
            assert_eq!(stopped(code), Failure::CardLost, "{code:#x}");
        }
        // Any other error is the video's, on a card that works or on none.
        assert!(!source.card.as_ref().is_some_and(is_lost));
        assert_eq!(stopped(E_FAIL.0 as u32), Failure::CantPlay);
        assert_eq!(source.stopped(None), Failure::CantPlay);
        // The phone's reason comes first.
        *phone.fails.lock().unwrap() = Some(Failure::Offline);
        phone.bytes.lock().unwrap().clear();
        let gone = phone.file();
        assert_eq!(gone.size(), Err(Failure::Offline));
        let source = VideoSource { file: gone, ..source };
        assert_eq!(source.stopped(Some(&DXGI_ERROR_DEVICE_REMOVED.into())), Failure::Offline);
    }

    #[test]
    fn a_phone_that_went_away_isnt_taken_for_a_broken_file() {
        let phone = Phone::with(clip!("portrait-h264.mp4"));
        *phone.fails.lock().unwrap() = Some(Failure::Away);
        assert_eq!(VideoSource::open(phone.file()).err(), Some(Failure::Away));
    }

    #[test]
    fn closing_ends_a_decoder_that_waits_for_the_phone() {
        let phone = Phone::with(clip!("portrait-h264.mp4"));
        *phone.silent.lock().unwrap() = true;
        let file = phone.file();
        let opening = std::thread::spawn({
            let file = file.clone();
            move || VideoSource::open(file).err()
        });
        std::thread::sleep(Duration::from_millis(100));
        let closed = Instant::now();
        file.close();
        assert_eq!(opening.join().unwrap(), Some(Failure::Closed));
        assert!(closed.elapsed() < Duration::from_secs(5));
    }

    /// The whole way: file, decoder, clock and window, then closed.
    #[test]
    fn a_video_plays_to_its_end() {
        let ended = Arc::new(AtomicBool::new(false));
        let (told, reports) = channel();
        let file = Phone::with(clip!("portrait-h264.mp4")).file();
        let player = play(
            file.clone(),
            "photos-video-test".into(),
            0,
            0.0,
            Box::new({
                let ended = ended.clone();
                move |report| {
                    ended.fetch_or(report.phase == Phase::Ended, Ordering::SeqCst);
                    let _ = told.send(report);
                }
            }),
        )
        .unwrap();
        let until = Instant::now() + Duration::from_secs(60);
        while !ended.load(Ordering::SeqCst) {
            assert!(Instant::now() < until, "it never ended: {:?}", reports.try_iter().last());
            std::thread::sleep(Duration::from_millis(20));
        }
        let phases: Vec<Phase> = reports.try_iter().map(|report| report.phase).collect();
        assert!(phases.contains(&Phase::Playing), "{phases:?}");
        file.close();
        for thread in player.close() {
            thread.join().unwrap();
        }
    }

    #[test]
    fn more_than_two_channels_become_two() {
        assert_eq!(stereo(vec![1, 2, 3, 4], 2), [1, 2, 3, 4]);
        assert_eq!(stereo(vec![5, 6], 1), [5, 6]);
        // Left, right, center, bass, and the two behind.
        assert_eq!(stereo(vec![24, 48, 0, 1000, 0, 0], 6), [10, 20]);
        // The center is heard on both sides, the bass on neither.
        assert_eq!(stereo(vec![0, 0, 240, 1000, 0, 0], 6), [70, 70]);
        assert_eq!(stereo(vec![0, 0, 0, 0, 240, 0], 6), [70, 0]);
        // Four without a center, and the loudest there is.
        assert_eq!(stereo(vec![0, 0, 170, 340], 4), [70, 140]);
        for channels in 3..=8u16 {
            assert_eq!(stereo(vec![i16::MIN; channels.into()], channels), [i16::MIN; 2]);
        }
    }
}
