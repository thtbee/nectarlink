// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_int, c_uchar, c_void};
use std::io::{Error, ErrorKind, Result};
use std::ptr;
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub plane_rows: usize,
    pub nv12: Vec<u8>,
    pub colors: Colors,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Colors {
    pub bt601: bool,
    pub full_range: bool,
}

impl Colors {
    fn coefficients(self) -> (i32, i32, i32, i32, i32) {
        match (self.bt601, self.full_range) {
            (false, false) => (298, 459, -55, -136, 541), // BT.709 limited
            (false, true) => (256, 403, -48, -120, 475),  // BT.709 full
            (true, false) => (298, 409, -100, -208, 516), // BT.601 limited
            (true, true) => (256, 359, -88, -183, 454),   // BT.601 full
        }
    }
}

struct AvCodecApi {
    avcodec_find_decoder_by_name: unsafe extern "C" fn(*const c_char) -> *const c_void,
    avcodec_alloc_context3: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    avcodec_open2: unsafe extern "C" fn(*mut c_void, *const c_void, *mut *mut c_void) -> c_int,
    avcodec_send_packet: unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int,
    avcodec_receive_frame: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int,
    avcodec_flush_buffers: unsafe extern "C" fn(*mut c_void),
    avcodec_free_context: unsafe extern "C" fn(*mut *mut c_void),
    av_packet_alloc: unsafe extern "C" fn() -> *mut c_void,
    av_packet_free: unsafe extern "C" fn(*mut *mut c_void),
    av_new_packet: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    av_packet_unref: unsafe extern "C" fn(*mut c_void),
    av_frame_alloc: unsafe extern "C" fn() -> *mut c_void,
    av_frame_free: unsafe extern "C" fn(*mut *mut c_void),
    av_frame_unref: unsafe extern "C" fn(*mut c_void),
    av_opt_set_int: Option<unsafe extern "C" fn(*mut c_void, *const c_char, i64, c_int) -> c_int>,
}

struct OpenH264Api {
    create_decoder: unsafe extern "C" fn(*mut *mut c_void) -> c_int,
    destroy_decoder: unsafe extern "C" fn(*mut c_void),
}

#[repr(C)]
struct OpenH264BufferInfo {
    buffer_status: c_int,
    in_bs_time_stamp: u64,
    out_yuv_time_stamp: u64,
    width: c_int,
    height: c_int,
    format: c_int,
    y_stride: c_int,
    uv_stride: c_int,
    _reserved: [u8; 24],
}

#[repr(C)]
struct OpenH264Version {
    u_major: u32,
    u_minor: u32,
    u_revision: u32,
    u_reserved: u32,
}

unsafe fn load_sym<T: Copy>(lib: *mut c_void, name: &CStr) -> Option<T> {
    let raw = unsafe { libc::dlsym(lib, name.as_ptr()) };
    if raw.is_null() { None } else { Some(unsafe { std::mem::transmute_copy(&raw) }) }
}

fn supported_ffmpeg_pair(codec: u32, util: u32) -> bool {
    (58..=62).contains(&codec) && util == codec - 2
}

fn avcodec_api() -> Option<&'static AvCodecApi> {
    static API: OnceLock<Option<AvCodecApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let avcodec_candidates = [
            c"libavcodec.so.62",
            c"libavcodec.so.61",
            c"libavcodec.so.60",
            c"libavcodec.so.59",
            c"libavcodec.so.58",
            c"libavcodec.so",
        ];
        for name in avcodec_candidates {
            let avcodec = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if avcodec.is_null() {
                continue;
            }
            if let Some(api) = load_avcodec(avcodec) {
                return Some(api);
            }
            libc::dlclose(avcodec);
        }
        None
    })
    .as_ref()
}

unsafe fn load_avcodec(avcodec: *mut c_void) -> Option<AvCodecApi> {
    // dlsym searches dependencies too. Use the libavutil that this codec loaded.
    unsafe {
        let avutil = avcodec;
        let avutil_version: unsafe extern "C" fn() -> std::ffi::c_uint = load_sym(avutil, c"avutil_version")?;
        let avcodec_version: unsafe extern "C" fn() -> std::ffi::c_uint =
            load_sym(avcodec, c"avcodec_version")?;
        let avutil_major = avutil_version() >> 16;
        let avcodec_major = avcodec_version() >> 16;
        if !supported_ffmpeg_pair(avcodec_major, avutil_major) || !cfg!(target_pointer_width = "64") {
            tracing::warn!(
                avcodec_major,
                avutil_major,
                "unsupported FFmpeg ABI version; skipping avcodec decoder"
            );
            return None;
        }

        Some(AvCodecApi {
            avcodec_find_decoder_by_name: load_sym(avcodec, c"avcodec_find_decoder_by_name")?,
            avcodec_alloc_context3: load_sym(avcodec, c"avcodec_alloc_context3")?,
            avcodec_open2: load_sym(avcodec, c"avcodec_open2")?,
            avcodec_send_packet: load_sym(avcodec, c"avcodec_send_packet")?,
            avcodec_receive_frame: load_sym(avcodec, c"avcodec_receive_frame")?,
            avcodec_flush_buffers: load_sym(avcodec, c"avcodec_flush_buffers")?,
            avcodec_free_context: load_sym(avcodec, c"avcodec_free_context")?,
            av_packet_alloc: load_sym(avcodec, c"av_packet_alloc")?,
            av_packet_free: load_sym(avcodec, c"av_packet_free")?,
            av_new_packet: load_sym(avcodec, c"av_new_packet")?,
            av_packet_unref: load_sym(avcodec, c"av_packet_unref")?,
            av_frame_alloc: load_sym(avutil, c"av_frame_alloc")?,
            av_frame_free: load_sym(avutil, c"av_frame_free")?,
            av_frame_unref: load_sym(avutil, c"av_frame_unref")?,
            av_opt_set_int: load_sym(avutil, c"av_opt_set_int"),
        })
    }
}

fn openh264_api() -> Option<&'static OpenH264Api> {
    static API: OnceLock<Option<OpenH264Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let candidates = [c"libopenh264.so.8", c"libopenh264.so.7", c"libopenh264.so.6", c"libopenh264.so"];
        let mut lib = ptr::null_mut();
        for name in candidates {
            lib = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if !lib.is_null() {
                break;
            }
        }
        if lib.is_null() {
            return None;
        }
        let get_version: unsafe extern "C" fn() -> OpenH264Version = load_sym(lib, c"WelsGetCodecVersion")?;
        let ver = get_version();
        if ver.u_major != 2 {
            tracing::warn!(
                major = ver.u_major,
                minor = ver.u_minor,
                "unsupported OpenH264 ABI version; skipping OpenH264 decoder"
            );
            return None;
        }
        Some(OpenH264Api {
            create_decoder: load_sym(lib, c"WelsCreateDecoder")?,
            destroy_decoder: load_sym(lib, c"WelsDestroyDecoder")?,
        })
    })
    .as_ref()
}

enum Backend {
    #[cfg(linux_ffmpeg_video)]
    Native(super::video_decoder::Decoder, u8),
    AvCodec {
        ctx: *mut c_void,
        pkt: *mut c_void,
        frame: *mut c_void,
    },
    OpenH264 {
        dec: *mut c_void,
    },
}

// SAFETY: Decoder is owned and used exclusively by a single decode worker thread at a time.
unsafe impl Send for Backend {}

impl std::fmt::Debug for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(linux_ffmpeg_video)]
            Backend::Native(..) => f.write_str("Backend::Native"),
            Backend::AvCodec { .. } => f.write_str("Backend::AvCodec"),
            Backend::OpenH264 { .. } => f.write_str("Backend::OpenH264"),
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        match self {
            #[cfg(linux_ffmpeg_video)]
            Backend::Native(..) => {}
            Backend::AvCodec { ctx, pkt, frame } => {
                if let Some(api) = avcodec_api() {
                    unsafe {
                        if !frame.is_null() {
                            (api.av_frame_free)(frame);
                        }
                        if !pkt.is_null() {
                            (api.av_packet_free)(pkt);
                        }
                        if !ctx.is_null() {
                            (api.avcodec_free_context)(ctx);
                        }
                    }
                }
            }
            Backend::OpenH264 { dec } => {
                if let Some(api) = openh264_api()
                    && !dec.is_null()
                {
                    unsafe {
                        let vtable = *(*dec as *const *const usize);
                        let uninitialize: unsafe extern "C" fn(*mut c_void) -> c_int =
                            std::mem::transmute(*vtable.add(1));
                        let _ = uninitialize(*dec);
                        (api.destroy_decoder)(*dec);
                    }
                }
            }
        }
    }
}

#[derive(Debug)]
pub struct Decoder {
    codec_name: &'static str,
    backend: Backend,
    stream_colors: Option<Colors>,
    /// It failed often enough for another device or the processor.
    switch_due: bool,
}

pub(crate) fn ensure_mf_started() -> Result<()> {
    Ok(())
}

fn codec_names(codec: &str) -> (&'static str, &'static CStr) {
    if codec.eq_ignore_ascii_case("hevc") || codec.eq_ignore_ascii_case("h265") {
        ("h265", c"hevc")
    } else if codec.eq_ignore_ascii_case("av1") {
        ("av1", c"av1")
    } else {
        ("h264", c"h264")
    }
}

// Mirror and webcam flush and request a keyframe on errors. Only a picture
// proves recovery: a decoder can accept headers without producing output.
#[cfg(any(linux_ffmpeg_video, test))]
fn should_switch_device<T>(failures: &mut u8, decoded: &Result<Vec<T>>) -> bool {
    match decoded {
        Ok(frames) if !frames.is_empty() => *failures = 0,
        Ok(_) => {}
        Err(_) => {
            *failures += 1;
            if *failures >= 3 {
                *failures = 0;
                return true;
            }
        }
    }
    false
}

impl Decoder {
    pub fn new_for_codec(codec: &str) -> Result<Decoder> {
        ensure_mf_started()?;
        let (codec_name, c_name) = codec_names(codec);

        if let Some(backend) = Self::try_new_avcodec(c_name) {
            return Ok(Decoder { codec_name, backend, stream_colors: None, switch_due: false });
        }

        if codec_name == "h264"
            && let Some(backend) = Self::try_new_openh264()
        {
            return Ok(Decoder { codec_name, backend, stream_colors: None, switch_due: false });
        }

        Err(Error::new(
            ErrorKind::Unsupported,
            format!("no native Linux video decoder available for {codec_name}"),
        ))
    }

    fn try_new_openh264() -> Option<Backend> {
        let api = openh264_api()?;
        unsafe {
            let mut dec: *mut c_void = ptr::null_mut();
            if (api.create_decoder)(&mut dec) != 0 || dec.is_null() {
                return None;
            }
            let vtable = *(dec as *const *const usize);
            let initialize: unsafe extern "C" fn(*mut c_void, *const u8) -> c_int =
                std::mem::transmute(*vtable.add(0));
            let param = [0u8; 64];
            if initialize(dec, param.as_ptr()) != 0 {
                (api.destroy_decoder)(dec);
                return None;
            }
            Some(Backend::OpenH264 { dec })
        }
    }

    fn try_new_avcodec(c_name: &CStr) -> Option<Backend> {
        let api = avcodec_api()?;
        unsafe {
            let codec = (api.avcodec_find_decoder_by_name)(c_name.as_ptr());
            if codec.is_null() {
                return None;
            }
            let mut ctx = (api.avcodec_alloc_context3)(codec);
            if ctx.is_null() {
                return None;
            }
            if let Some(opt_set_int) = api.av_opt_set_int {
                // AV_CODEC_FLAG_LOW_DELAY = 1 << 19; threads = 1 avoids multi-frame buffering delay.
                let _ = opt_set_int(ctx, c"flags".as_ptr(), 1 << 19, 0);
                let _ = opt_set_int(ctx, c"threads".as_ptr(), 1, 0);
            }
            if (api.avcodec_open2)(ctx, codec, ptr::null_mut()) < 0 {
                (api.avcodec_free_context)(&mut ctx);
                return None;
            }
            let mut pkt = (api.av_packet_alloc)();
            let mut frame = (api.av_frame_alloc)();
            if pkt.is_null() || frame.is_null() {
                if !frame.is_null() {
                    (api.av_frame_free)(&mut frame);
                }
                if !pkt.is_null() {
                    (api.av_packet_free)(&mut pkt);
                }
                (api.avcodec_free_context)(&mut ctx);
                return None;
            }
            Some(Backend::AvCodec { ctx, pkt, frame })
        }
    }

    pub fn new_gpu(codec: &str) -> Result<Decoder> {
        #[cfg(linux_ffmpeg_video)]
        match super::video_decoder::Decoder::new(codec) {
            Ok(decoder) => {
                return Ok(Self {
                    codec_name: codec_names(codec).0,
                    backend: Backend::Native(decoder, 0),
                    stream_colors: None,
                    switch_due: false,
                });
            }
            Err(error) => tracing::debug!(%error, codec, "Linux hardware decoder unavailable"),
        }
        Self::new_for_codec(codec)
    }

    pub fn on_gpu(&self) -> bool {
        #[cfg(linux_ffmpeg_video)]
        if let Backend::Native(decoder, _) = &self.backend {
            return decoder.on_gpu();
        }
        false
    }

    /// [`Decoder::on_gpu`] for the log: known as soon as the decoder is made.
    pub fn gpu_known(&self) -> Option<bool> {
        Some(self.on_gpu())
    }

    pub fn codec(&self) -> &str {
        self.codec_name
    }

    pub fn decode(&mut self, data: &[u8], _time_us: u64) -> Result<Vec<Picture>> {
        if data.is_empty() {
            return Ok(Vec::new());
        }
        if self.codec_name == "h264"
            && let Some(colors) = parse_h264_sps_colors(data)
        {
            self.stream_colors = Some(colors);
        }
        let stream_colors = self.stream_colors;
        #[cfg(linux_ffmpeg_video)]
        if let Backend::Native(decoder, failures) = &mut self.backend {
            let decoded = decoder.decode(data);
            if should_switch_device(failures, &decoded) {
                self.switch_due = true;
            }
            return decoded;
        }
        match &mut self.backend {
            #[cfg(linux_ffmpeg_video)]
            Backend::Native(..) => unreachable!("native decoding handled above"),
            Backend::OpenH264 { dec } => Self::decode_openh264(*dec, data, stream_colors),
            Backend::AvCodec { ctx, pkt, frame } => {
                Self::decode_avcodec(*ctx, *pkt, *frame, data, stream_colors)
            }
        }
    }

    /// After an error, goes on to the next device or the processor if it's time
    /// for that; without `cards`, to the processor first. For the caller to do,
    /// since opening a device can take longer than a packet. Whether it did.
    pub fn recover(&mut self, cards: bool) -> bool {
        if !std::mem::take(&mut self.switch_due) {
            return false;
        }
        #[cfg(linux_ffmpeg_video)]
        if let Backend::Native(decoder, _) = &mut self.backend {
            if cards && decoder.on_gpu() && decoder.next_device() {
                return true;
            }
            if let Ok(mut software) = Self::new_for_codec(self.codec_name) {
                software.stream_colors = self.stream_colors;
                *self = software;
                return true;
            }
            // The processor has none here.
            return !cards && decoder.on_gpu() && decoder.next_device();
        }
        let _ = cards;
        false
    }

    fn decode_openh264(dec: *mut c_void, data: &[u8], stream_colors: Option<Colors>) -> Result<Vec<Picture>> {
        let _api =
            openh264_api().ok_or_else(|| Error::new(ErrorKind::Unsupported, "OpenH264 unavailable"))?;
        let mut pictures = Vec::new();
        // OpenH264's DecodeFrameNoDelay processes one NAL or a full access unit; feeding each
        // Annex-B NAL unit in order guarantees SPS, PPS, SEI, and IDR/slice NALs in a single
        // packet are all consumed cleanly.
        for nal in split_annexb_nals(data) {
            unsafe {
                let vtable = *(dec as *const *const usize);
                let decode_frame_no_delay: unsafe extern "C" fn(
                    *mut c_void,
                    *const c_uchar,
                    c_int,
                    *mut *mut c_uchar,
                    *mut OpenH264BufferInfo,
                ) -> c_int = std::mem::transmute(*vtable.add(3));
                let mut dst: [*mut c_uchar; 3] = [ptr::null_mut(); 3];
                let mut info: OpenH264BufferInfo = std::mem::zeroed();
                let rc =
                    decode_frame_no_delay(dec, nal.as_ptr(), nal.len() as c_int, dst.as_mut_ptr(), &mut info);
                if rc != 0 {
                    return Err(Error::new(
                        ErrorKind::InvalidData,
                        format!("OpenH264 decode error 0x{rc:x}"),
                    ));
                }
                if info.buffer_status == 1
                    && info.width > 0
                    && info.height > 0
                    && info.y_stride > 0
                    && info.uv_stride > 0
                    && !dst[0].is_null()
                    && !dst[1].is_null()
                    && !dst[2].is_null()
                    && let Some(pic) = i420_to_nv12_picture(
                        dst[0],
                        dst[1],
                        dst[2],
                        info.width as u32,
                        info.height as u32,
                        info.y_stride as usize,
                        info.uv_stride as usize,
                        info.uv_stride as usize,
                        stream_colors.unwrap_or_default(),
                    )
                {
                    pictures.push(pic);
                }
            }
        }
        Ok(pictures)
    }

    fn decode_avcodec(
        ctx: *mut c_void,
        pkt: *mut c_void,
        frame: *mut c_void,
        data: &[u8],
        stream_colors: Option<Colors>,
    ) -> Result<Vec<Picture>> {
        let api =
            avcodec_api().ok_or_else(|| Error::new(ErrorKind::Unsupported, "libavcodec unavailable"))?;
        unsafe {
            let alloc_rc = (api.av_new_packet)(pkt, data.len() as c_int);
            if alloc_rc < 0 {
                return Err(Error::new(ErrorKind::OutOfMemory, "av_new_packet failed"));
            }
            // In FFmpeg AVPacket (libavcodec 58..61), `data` pointer is at offset 0x18 and `size` at 0x20.
            let pkt_data_ptr = *(pkt.byte_add(0x18) as *const *mut u8);
            if pkt_data_ptr.is_null() {
                (api.av_packet_unref)(pkt);
                return Err(Error::new(ErrorKind::InvalidData, "null AVPacket buffer"));
            }
            ptr::copy_nonoverlapping(data.as_ptr(), pkt_data_ptr, data.len());
            let send_rc = (api.avcodec_send_packet)(ctx, pkt);
            (api.av_packet_unref)(pkt);
            if send_rc < 0 {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!("avcodec_send_packet failed ({send_rc})"),
                ));
            }

            let mut pictures = Vec::new();
            loop {
                let recv_rc = (api.avcodec_receive_frame)(ctx, frame);
                if recv_rc < 0 {
                    break;
                }
                if let Some(pic) = extract_avframe_picture(frame, stream_colors) {
                    pictures.push(pic);
                }
                (api.av_frame_unref)(frame);
            }
            Ok(pictures)
        }
    }

    pub fn flush(&mut self) {
        match &mut self.backend {
            #[cfg(linux_ffmpeg_video)]
            Backend::Native(decoder, _) => decoder.flush(),
            Backend::AvCodec { ctx, .. } => {
                if let Some(api) = avcodec_api()
                    && !ctx.is_null()
                {
                    unsafe {
                        (api.avcodec_flush_buffers)(*ctx);
                    }
                }
            }
            Backend::OpenH264 { dec } => {
                if openh264_api().is_some() && !dec.is_null() {
                    unsafe {
                        let vtable = *(*dec as *const *const usize);
                        let initialize: unsafe extern "C" fn(*mut c_void, *const u8) -> c_int =
                            std::mem::transmute(*vtable.add(0));
                        let uninitialize: unsafe extern "C" fn(*mut c_void) -> c_int =
                            std::mem::transmute(*vtable.add(1));
                        let _ = uninitialize(*dec);
                        let param = [0u8; 64];
                        let _ = initialize(*dec, param.as_ptr());
                    }
                }
            }
        }
    }
}

/// Split an Annex-B bitstream (`00 00 01` or `00 00 00 01` start codes) into individual
/// NAL units (each retaining its Annex-B start code prefix).
fn split_annexb_nals(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 {
            if data[i + 2] == 1 {
                starts.push(i);
                i += 3;
                continue;
            } else if i + 4 <= data.len() && data[i + 2] == 0 && data[i + 3] == 1 {
                starts.push(i);
                i += 4;
                continue;
            }
        }
        i += 1;
    }
    if starts.len() <= 1 {
        return vec![data];
    }
    let mut nals = Vec::with_capacity(starts.len());
    for idx in 0..starts.len() {
        let start = starts[idx];
        let end = starts.get(idx + 1).copied().unwrap_or(data.len());
        if end > start {
            nals.push(&data[start..end]);
        }
    }
    nals
}

struct BitReader<'a> {
    bytes: &'a [u8],
    bit_pos: usize,
}

impl<'a> BitReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, bit_pos: 0 }
    }

    fn read_bit(&mut self) -> Option<u32> {
        let byte_idx = self.bit_pos / 8;
        if byte_idx >= self.bytes.len() {
            return None;
        }
        let shift = 7 - (self.bit_pos % 8);
        self.bit_pos += 1;
        Some(u32::from((self.bytes[byte_idx] >> shift) & 1))
    }

    fn read_bits(&mut self, count: usize) -> Option<u32> {
        let mut val = 0u32;
        for _ in 0..count {
            val = (val << 1) | self.read_bit()?;
        }
        Some(val)
    }

    fn read_ue(&mut self) -> Option<u32> {
        let mut zeros = 0usize;
        while self.read_bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        if zeros == 0 {
            return Some(0);
        }
        let suffix = self.read_bits(zeros)?;
        ((1u32 << zeros) - 1).checked_add(suffix)
    }

    fn read_se(&mut self) -> Option<i32> {
        let code_num = self.read_ue()?;
        let abs = code_num.div_ceil(2) as i32;
        if code_num % 2 == 1 { Some(abs) } else { Some(-abs) }
    }

    fn skip_scaling_list(&mut self, size: usize) -> Option<()> {
        let mut last_scale = 8i32;
        let mut next_scale = 8i32;
        for _ in 0..size {
            if next_scale != 0 {
                let delta_scale = self.read_se()?;
                next_scale = (last_scale + delta_scale + 256) % 256;
            }
            last_scale = if next_scale == 0 { last_scale } else { next_scale };
        }
        Some(())
    }
}

fn unescape_rbsp(ebsp: &[u8]) -> Vec<u8> {
    let mut rbsp = Vec::with_capacity(ebsp.len());
    let mut i = 0;
    while i < ebsp.len() {
        if i + 2 < ebsp.len() && ebsp[i] == 0 && ebsp[i + 1] == 0 && ebsp[i + 2] == 3 {
            rbsp.push(0);
            rbsp.push(0);
            i += 3;
        } else {
            rbsp.push(ebsp[i]);
            i += 1;
        }
    }
    rbsp
}

/// Parses H.264 SPS VUI `video_full_range_flag` and `matrix_coefficients` from an Annex-B packet.
fn parse_h264_sps_colors(data: &[u8]) -> Option<Colors> {
    for nal in split_annexb_nals(data) {
        let payload_start = if nal.starts_with(&[0, 0, 0, 1]) {
            4
        } else if nal.starts_with(&[0, 0, 1]) {
            3
        } else {
            continue;
        };
        let payload = nal.get(payload_start..)?;
        if payload.is_empty() || (payload[0] & 0x1f) != 7 {
            continue;
        }
        let rbsp = unescape_rbsp(&payload[1..]);
        if let Some(colors) = parse_sps_rbsp_colors(&rbsp) {
            return Some(colors);
        }
    }
    None
}

fn parse_sps_rbsp_colors(rbsp: &[u8]) -> Option<Colors> {
    let mut br = BitReader::new(rbsp);
    let profile_idc = br.read_bits(8)?;
    let _constraint_flags = br.read_bits(8)?;
    let _level_idc = br.read_bits(8)?;
    let _sps_id = br.read_ue()?;

    if matches!(profile_idc, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135) {
        let chroma_format_idc = br.read_ue()?;
        if chroma_format_idc == 3 {
            let _separate_colour_plane = br.read_bit()?;
        }
        let _bit_depth_luma = br.read_ue()?;
        let _bit_depth_chroma = br.read_ue()?;
        let _qpprime_bypass = br.read_bit()?;
        let seq_scaling_matrix_present = br.read_bit()?;
        if seq_scaling_matrix_present == 1 {
            let count = if chroma_format_idc != 3 { 8 } else { 12 };
            for i in 0..count {
                if br.read_bit()? == 1 {
                    br.skip_scaling_list(if i < 6 { 16 } else { 64 })?;
                }
            }
        }
    }

    let _log2_max_frame_num = br.read_ue()?;
    let pic_order_cnt_type = br.read_ue()?;
    if pic_order_cnt_type == 0 {
        let _log2_max_poc_lsb = br.read_ue()?;
    } else if pic_order_cnt_type == 1 {
        let _delta_pic_order_always_zero = br.read_bit()?;
        let _offset_non_ref = br.read_se()?;
        let _offset_top_to_bottom = br.read_se()?;
        let cycle = br.read_ue()?;
        for _ in 0..cycle {
            let _ = br.read_se()?;
        }
    }
    let _max_num_ref_frames = br.read_ue()?;
    let _gaps_allowed = br.read_bit()?;
    let _pic_width_mbs = br.read_ue()?;
    let _pic_height_map_units = br.read_ue()?;
    let frame_mbs_only = br.read_bit()?;
    if frame_mbs_only == 0 {
        let _mb_adaptive = br.read_bit()?;
    }
    let _direct_8x8 = br.read_bit()?;
    let frame_cropping = br.read_bit()?;
    if frame_cropping == 1 {
        for _ in 0..4 {
            let _ = br.read_ue()?;
        }
    }

    let vui_present = br.read_bit()?;
    let mut colors = Colors::default();
    if vui_present == 1 {
        if br.read_bit()? == 1 && br.read_bits(8)? == 255 {
            let _sar_w = br.read_bits(16)?;
            let _sar_h = br.read_bits(16)?;
        }
        if br.read_bit()? == 1 {
            let _overscan_appropriate = br.read_bit()?;
        }
        if br.read_bit()? == 1 {
            let _video_format = br.read_bits(3)?;
            colors.full_range = br.read_bit()? == 1;
            if br.read_bit()? == 1 {
                let _primaries = br.read_bits(8)?;
                let _trc = br.read_bits(8)?;
                let matrix = br.read_bits(8)?;
                // 5 = ITU-R BT.470-6 System B, G (BT.601 625), 6 = SMPTE 170M (BT.601 525)
                colors.bt601 = matches!(matrix, 5 | 6);
            }
        }
    }
    Some(colors)
}

unsafe fn extract_avframe_picture(frame: *const c_void, stream_colors: Option<Colors>) -> Option<Picture> {
    if frame.is_null() {
        return None;
    }
    unsafe {
        let data = ptr::slice_from_raw_parts(frame as *const *const u8, 8).as_ref()?;
        let linesize = ptr::slice_from_raw_parts(frame.byte_add(0x40) as *const c_int, 8).as_ref()?;
        let width = *(frame.byte_add(0x68) as *const c_int);
        let height = *(frame.byte_add(0x6c) as *const c_int);
        let format = *(frame.byte_add(0x74) as *const c_int);
        if width <= 0 || height <= 0 || data[0].is_null() || linesize[0] <= 0 {
            return None;
        }
        let w = width as u32;
        let h = height as u32;
        let even_w = (w as usize) & !1;
        let even_h = (h as usize) & !1;
        if even_w == 0 || even_h == 0 {
            return None;
        }
        let y_stride = linesize[0] as usize;
        if y_stride < even_w {
            return None;
        }
        // AV_PIX_FMT_NV12 = 23
        if format == 23 {
            if data[1].is_null() || linesize[1] <= 0 {
                return None;
            }
            let uv_stride = linesize[1] as usize;
            if uv_stride < even_w {
                return None;
            }
            let mut nv12 = vec![0u8; even_w * even_h + even_w * (even_h / 2)];
            for row in 0..even_h {
                let src = std::slice::from_raw_parts(data[0].add(row * y_stride), even_w);
                nv12[row * even_w..(row + 1) * even_w].copy_from_slice(src);
            }
            let uv_base = even_w * even_h;
            for row in 0..(even_h / 2) {
                let src = std::slice::from_raw_parts(data[1].add(row * uv_stride), even_w);
                nv12[uv_base + row * even_w..uv_base + (row + 1) * even_w].copy_from_slice(src);
            }
            return Some(Picture {
                width: even_w as u32,
                height: even_h as u32,
                stride: even_w,
                plane_rows: even_h,
                nv12,
                colors: stream_colors.unwrap_or_default(),
            });
        }

        // AV_PIX_FMT_YUV420P = 0, AV_PIX_FMT_YUVJ420P = 12. Anything else, such as
        // 10-bit video, would read as garbage.
        if matches!(format, 0 | 12) {
            let uv_cols = even_w / 2;
            if data[1].is_null()
                || data[2].is_null()
                || linesize[1] <= 0
                || linesize[2] <= 0
                || (linesize[1] as usize) < uv_cols
                || (linesize[2] as usize) < uv_cols
            {
                return None;
            }
            let u_stride = linesize[1] as usize;
            let v_stride = linesize[2] as usize;
            let colors = stream_colors.unwrap_or(Colors { bt601: false, full_range: format == 12 });
            return i420_to_nv12_picture(
                data[0], data[1], data[2], w, h, y_stride, u_stride, v_stride, colors,
            );
        }
        None
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn i420_to_nv12_picture(
    y_ptr: *const u8,
    u_ptr: *const u8,
    v_ptr: *const u8,
    width: u32,
    height: u32,
    y_stride: usize,
    u_stride: usize,
    v_stride: usize,
    colors: Colors,
) -> Option<Picture> {
    if y_ptr.is_null() || u_ptr.is_null() || v_ptr.is_null() {
        return None;
    }
    let w = (width as usize) & !1;
    let h = (height as usize) & !1;
    if w == 0 || h == 0 {
        return None;
    }
    let uv_rows = h / 2;
    let uv_cols = w / 2;
    if y_stride < w || u_stride < uv_cols || v_stride < uv_cols {
        return None;
    }
    let mut nv12 = vec![0u8; w * h + w * uv_rows];
    unsafe {
        for row in 0..h {
            let src = std::slice::from_raw_parts(y_ptr.add(row * y_stride), w);
            nv12[row * w..(row + 1) * w].copy_from_slice(src);
        }
        let uv_base = w * h;
        for row in 0..uv_rows {
            let u_row = std::slice::from_raw_parts(u_ptr.add(row * u_stride), uv_cols);
            let v_row = std::slice::from_raw_parts(v_ptr.add(row * v_stride), uv_cols);
            let dst_row = &mut nv12[uv_base + row * w..uv_base + (row + 1) * w];
            for col in 0..uv_cols {
                dst_row[col * 2] = u_row[col];
                dst_row[col * 2 + 1] = v_row[col];
            }
        }
    }
    Some(Picture { width: w as u32, height: h as u32, stride: w, plane_rows: h, nv12, colors })
}

const PARALLEL_FROM_PIXELS: usize = 1920 * 1080;

/// Converts an NV12 picture to top-down 32-bpp BGRX, cropping to `width` x `height`.
pub fn to_bgrx(picture: &Picture, width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width.min(picture.width) as usize, height.min(picture.height) as usize);
    let mut out = vec![0u8; w * h * 4];
    if w == 0 || h == 0 {
        return out;
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    if w * h < PARALLEL_FROM_PIXELS || cores < 2 {
        convert_rows(picture, w, 0, &mut out);
        return out;
    }
    let band = h.div_ceil(cores).next_multiple_of(2);
    std::thread::scope(|scope| {
        for (i, rows) in out.chunks_mut(band * w * 4).enumerate() {
            scope.spawn(move || convert_rows(picture, w, i * band, rows));
        }
    });
    out
}

fn convert_rows(p: &Picture, w: usize, first: usize, out: &mut [u8]) {
    let uv_plane = p.stride * p.plane_rows.max(p.height as usize);
    let (cy, crv, cgu, cgv, cbu) = p.colors.coefficients();
    let y_bias = if p.colors.full_range { 0 } else { 16 };
    for (i, row) in out.chunks_exact_mut(w * 4).enumerate() {
        let y_row = first + i;
        let y_line = &p.nv12[y_row * p.stride..][..w];
        let uv_line = &p.nv12[uv_plane + (y_row / 2) * p.stride..][..w.next_multiple_of(2).min(p.stride)];
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let y = cy * (i32::from(y_line[x]) - y_bias) + 128;
            let u = i32::from(uv_line[x & !1]) - 128;
            let v = i32::from(uv_line[(x & !1) + 1]) - 128;
            px[0] = ((y + cbu * u) >> 8).clamp(0, 255) as u8;
            px[1] = ((y + cgu * u + cgv * v) >> 8).clamp(0, 255) as u8;
            px[2] = ((y + crv * v) >> 8).clamp(0, 255) as u8;
            px[3] = 0xff;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoder_reports_wire_codec_not_ffmpeg_name() {
        for name in ["h265", "hevc", "HEVC"] {
            assert_eq!(codec_names(name), ("h265", c"hevc"));
        }
        assert_eq!(codec_names("h264"), ("h264", c"h264"));
        assert_eq!(codec_names("av1"), ("av1", c"av1"));
    }

    #[test]
    fn decoder_retries_until_three_errors_without_a_picture() {
        let mut failures = 0;
        let error: Result<Vec<()>> = Err(Error::other("bad packet"));
        assert!(!should_switch_device(&mut failures, &error));
        assert!(!should_switch_device(&mut failures, &Ok(vec![()])));
        assert!(!should_switch_device(&mut failures, &error));
        assert!(!should_switch_device(&mut failures, &Ok(Vec::<()>::new())));
        assert!(!should_switch_device(&mut failures, &error));
        assert!(should_switch_device(&mut failures, &error));
        assert!(!should_switch_device(&mut failures, &error));
    }

    #[cfg(linux_ffmpeg_video)]
    #[test]
    fn a_failing_decoder_changes_only_when_its_told_to() {
        let (Ok(mut decoder), Ok(_)) = (Decoder::new_gpu("h264"), Decoder::new_for_codec("h264")) else {
            return;
        };
        if !matches!(decoder.backend, Backend::Native(..)) {
            return;
        }
        assert!(!decoder.recover(false), "nothing failed yet");
        decoder.switch_due = true;
        assert!(matches!(decoder.backend, Backend::Native(..)));
        // The cards are off: not to the next card.
        assert!(decoder.recover(false));
        assert!(!decoder.on_gpu() && !matches!(decoder.backend, Backend::Native(..)));
        assert!(!decoder.recover(false), "once");
    }

    #[test]
    fn software_decoder_requires_matching_ffmpeg_abis() {
        for (codec, util) in [(58, 56), (59, 57), (60, 58), (61, 59), (62, 60)] {
            assert!(supported_ffmpeg_pair(codec, util));
            assert!(!supported_ffmpeg_pair(codec, util + 1));
            assert!(!supported_ffmpeg_pair(codec, util - 1));
        }
        assert!(!supported_ffmpeg_pair(63, 61));
    }

    const SAMPLE_H264_KEYFRAME_64X64: &[u8] = &[
        0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0xc0, 0x0a, 0xd9, 0x04, 0x26, 0xc0, 0x44, 0x00, 0x00, 0x03, 0x00,
        0x04, 0x00, 0x00, 0x03, 0x00, 0xc8, 0x3c, 0x48, 0x99, 0x20, 0x00, 0x00, 0x00, 0x01, 0x68, 0xcb, 0x83,
        0xcb, 0x20, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x0a, 0xf1, 0x18, 0xa0, 0x00, 0x27, 0xa7, 0x1c, 0x00,
        0x04, 0xbe, 0x23, 0x80, 0x00, 0x82, 0xec, 0x9c, 0x9c, 0x9d, 0x75, 0xd7, 0x5d, 0x75, 0xd7, 0x5d, 0x75,
        0xd7, 0x5e,
    ];

    /// Splits an Annex B stream into access units at its access unit
    /// delimiters (a 4-byte start code, then NAL type 9).
    fn access_units(stream: &[u8]) -> Vec<&[u8]> {
        let starts: Vec<usize> =
            (0..stream.len()).filter(|&i| stream[i..].starts_with(&[0, 0, 0, 1, 9])).collect();
        starts
            .iter()
            .enumerate()
            .map(|(n, &s)| &stream[s..*starts.get(n + 1).unwrap_or(&stream.len())])
            .collect()
    }

    fn gpu_matches_software(codec: &str, units: &[&[u8]]) {
        let Ok(mut software) = Decoder::new_for_codec(codec) else { return };
        let Ok(mut gpu) = Decoder::new_gpu(codec) else { return };
        if !gpu.on_gpu() {
            return;
        }
        let mut compared = 0;
        for (i, unit) in units.iter().enumerate() {
            let a = software.decode(unit, i as u64 * 33_333).unwrap();
            let b = gpu.decode(unit, i as u64 * 33_333).unwrap();
            assert_eq!(a.len(), b.len(), "{codec} unit {i}");
            for (a, b) in a.iter().zip(&b) {
                assert_eq!((a.width, a.height), (b.width, b.height));
                compared += 1;
            }
        }
        assert!(compared > 0, "{codec}: no pictures to compare");
    }

    #[test]
    fn to_bgrx_converts_neutral_luma_to_grayscale() {
        let width = 4;
        let height = 2;
        let stride = 4;
        let plane_rows = 2;
        let mut nv12 = vec![128u8; stride * plane_rows];
        nv12.extend(vec![128u8; stride * (plane_rows / 2)]);
        let pic = Picture {
            width: width as u32,
            height: height as u32,
            stride,
            plane_rows,
            nv12,
            colors: Colors { bt601: false, full_range: true },
        };
        let bgrx = to_bgrx(&pic, width as u32, height as u32);
        assert_eq!(bgrx.len(), width * height * 4);
        for px in bgrx.as_chunks::<4>().0 {
            assert_eq!(px[0], 128);
            assert_eq!(px[1], 128);
            assert_eq!(px[2], 128);
            assert_eq!(px[3], 255);
        }
    }

    #[test]
    fn split_annexb_nals_splits_sps_pps_idr() {
        let nals = split_annexb_nals(SAMPLE_H264_KEYFRAME_64X64);
        assert_eq!(nals.len(), 3);
        assert_eq!(nals[0][4] & 0x1f, 7); // SPS
        assert_eq!(nals[1][4] & 0x1f, 8); // PPS
        assert_eq!(nals[2][3] & 0x1f, 5); // IDR
    }

    #[test]
    fn decoder_decodes_real_h264_keyframe_immediately() {
        let mut dec = Decoder::new_for_codec("h264").expect("H.264 decoder should initialize on Linux");
        let pics = dec.decode(SAMPLE_H264_KEYFRAME_64X64, 0).expect("H.264 keyframe should decode");
        assert_eq!(pics.len(), 1, "expected immediate zero-delay decoded frame");
        let pic = &pics[0];
        assert_eq!(pic.width, 64);
        assert_eq!(pic.height, 64);
        let bgrx = to_bgrx(pic, pic.width, pic.height);
        assert_eq!(bgrx.len(), 64 * 64 * 4);
        assert!(bgrx[0] > 180, "expected strong blue channel, got {}", bgrx[0]);
        assert!(bgrx[2] < 50, "expected low red channel, got {}", bgrx[2]);
    }

    #[test]
    fn the_stream_says_which_colors() {
        let units = access_units(include_bytes!("../win/testdata/bt601-full.h264"));
        let mut decoder = Decoder::new_for_codec("h264").unwrap();
        let pictures: Vec<Picture> =
            units.iter().enumerate().flat_map(|(i, u)| decoder.decode(u, i as u64).unwrap()).collect();
        assert_eq!(pictures.last().unwrap().colors, Colors { bt601: true, full_range: true });
    }

    #[test]
    fn colors_convert() {
        let (w, h) = (4usize, 2usize);
        let mut nv12 = vec![0u8; w * h * 3 / 2];
        nv12[..8].copy_from_slice(&[16, 235, 63, 32, 16, 235, 63, 32]);
        nv12[8..12].copy_from_slice(&[128, 128, 102, 240]);
        let picture =
            Picture { width: 4, height: 2, stride: 4, plane_rows: 2, nv12, colors: Colors::default() };
        let out = to_bgrx(&picture, 4, 2);
        assert_eq!(&out[..4], &[0, 0, 0, 255], "black");
        assert_eq!(&out[4..8], &[255, 255, 255, 255], "white");
        let red = &out[8..12];
        assert!(red[2] > 240 && red[1] < 20 && red[0] < 20, "red: {red:?}");
    }

    #[test]
    fn odd_sizes_are_cropped_safely() {
        let picture = Picture {
            width: 6,
            height: 4,
            stride: 8,
            plane_rows: 4,
            nv12: vec![128; 8 * 6],
            colors: Colors::default(),
        };
        assert_eq!(to_bgrx(&picture, 5, 3).len(), 5 * 3 * 4);
        assert_eq!(to_bgrx(&picture, 10, 10).len(), 6 * 4 * 4, "never larger than the picture");
    }

    #[test]
    fn the_gpu_decodes_the_same_h264_pictures_as_software() {
        gpu_matches_software("h264", &access_units(include_bytes!("../win/testdata/testsrc.h264")));
    }

    #[test]
    fn the_gpu_decodes_the_same_h265_pictures_as_software() {
        let stream = include_bytes!("../win/testdata/testsrc.h265");
        let starts: Vec<usize> =
            (0..stream.len()).filter(|&i| stream[i..].starts_with(&[0, 0, 0, 1, 0x46])).collect();
        let units: Vec<&[u8]> = starts
            .iter()
            .enumerate()
            .map(|(k, &at)| &stream[at..starts.get(k + 1).copied().unwrap_or(stream.len())])
            .collect();
        assert_eq!(units.len(), 10);
        gpu_matches_software("h265", &units);
    }

    #[test]
    fn a_stream_decodes_picture_by_picture() {
        let stream = include_bytes!("../win/testdata/testsrc.h264");
        let units = access_units(stream);
        assert_eq!(units.len(), 10);
        let mut decoder = Decoder::new_for_codec("h264").unwrap();
        let mut pictures = Vec::new();
        for (i, unit) in units.iter().enumerate() {
            let got = decoder.decode(unit, i as u64 * 33_333).unwrap();
            assert_eq!(got.len(), 1, "unit {i}");
            pictures.extend(got);
        }
        let first = &pictures[0];
        assert_eq!((first.width, first.height), (320, 240));
        assert_eq!(first.colors, Colors { bt601: false, full_range: false }, "tagged BT.709, limited");
        let bgrx = to_bgrx(first, 320, 240);
        let distinct: std::collections::HashSet<&[u8; 4]> = bgrx.as_chunks::<4>().0.iter().collect();
        assert!(distinct.len() > 50, "{} colors", distinct.len());
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn avframe_rejects_non_positive_strides_and_null_planes() {
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct FakeAvFrame {
            data: [*const u8; 8],
            linesize: [c_int; 8],
            extended_data: *const u8,
            width: c_int,
            height: c_int,
            nb_samples: c_int,
            format: c_int,
        }
        assert_eq!(std::mem::offset_of!(FakeAvFrame, linesize), 0x40);
        assert_eq!(std::mem::offset_of!(FakeAvFrame, width), 0x68);
        assert_eq!(std::mem::offset_of!(FakeAvFrame, height), 0x6c);
        assert_eq!(std::mem::offset_of!(FakeAvFrame, format), 0x74);

        let y = [16u8; 16];
        let uv = [128u8; 16];
        let v = [200u8; 16];
        let base_nv12 = FakeAvFrame {
            data: [
                y.as_ptr(),
                uv.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
            ],
            linesize: [4, 4, 0, 0, 0, 0, 0, 0],
            extended_data: ptr::null(),
            width: 4,
            height: 2,
            nb_samples: 0,
            format: 23,
        };
        let as_ptr = |f: &FakeAvFrame| (f as *const FakeAvFrame).cast::<c_void>();

        unsafe {
            assert!(extract_avframe_picture(ptr::null(), None).is_none());
            assert!(extract_avframe_picture(as_ptr(&base_nv12), None).is_some());

            let neg_y = FakeAvFrame { linesize: [-4, 4, 0, 0, 0, 0, 0, 0], ..base_nv12 };
            assert!(extract_avframe_picture(as_ptr(&neg_y), None).is_none());

            let zero_y = FakeAvFrame { linesize: [0, 4, 0, 0, 0, 0, 0, 0], ..base_nv12 };
            assert!(extract_avframe_picture(as_ptr(&zero_y), None).is_none());

            let short_y = FakeAvFrame { linesize: [2, 4, 0, 0, 0, 0, 0, 0], ..base_nv12 };
            assert!(extract_avframe_picture(as_ptr(&short_y), None).is_none());

            let neg_uv = FakeAvFrame { linesize: [4, -4, 0, 0, 0, 0, 0, 0], ..base_nv12 };
            assert!(extract_avframe_picture(as_ptr(&neg_uv), None).is_none());

            let null_uv = FakeAvFrame {
                data: [
                    y.as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                ],
                ..base_nv12
            };
            assert!(extract_avframe_picture(as_ptr(&null_uv), None).is_none());

            let yuv420 = FakeAvFrame {
                data: [
                    y.as_ptr(),
                    uv.as_ptr(),
                    v.as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                ],
                linesize: [4, 2, 2, 0, 0, 0, 0, 0],
                format: 0,
                ..base_nv12
            };
            assert!(extract_avframe_picture(as_ptr(&yuv420), None).is_some());

            let neg_v = FakeAvFrame { linesize: [4, 2, -2, 0, 0, 0, 0, 0], ..yuv420 };
            assert!(extract_avframe_picture(as_ptr(&neg_v), None).is_none());

            let null_v = FakeAvFrame {
                data: [
                    y.as_ptr(),
                    uv.as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                ],
                ..yuv420
            };
            assert!(extract_avframe_picture(as_ptr(&null_v), None).is_none());
        }
    }
}
